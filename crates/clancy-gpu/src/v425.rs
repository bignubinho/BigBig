//! V4.25 Jaxe-audit counters (`CLANCY_EMPTY_LIST_STATS`,
//! `CLANCY_FSR_BARRIER_STATS`, `CLANCY_TLAS_REUSE_STATS`,
//! `CLANCY_TEX_FOOTPRINT_CACHE`; opt-in, runtime-only):
//! counting only, before any behaviour is built on them.
//! The Jaxe pieces behind them (skip empty lists, group FSR
//! barriers, reuse a TLAS table upload in one batch) stay
//! unbuilt until these numbers show the mass; the footprint
//! cache already existed in `crate::mips` (32 answers a
//! thread), so its cell only widens it to 128 and counts
//! hits/misses/evictions instead of duplicating it.
//!
//! Lines, once a minute on the present clock
//! (`crate::metrics`), only while their flag is on:
//! `empty list v1`, `fsr barrier v1`, `tlas reuse v1`,
//! `tlas build v1`, `tex footprint v1`. Diagnostic cells:
//! off in the playing
//! combo, on in the measurement profile.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

macro_rules! counters {
    ($($name:ident),+ $(,)?) => {
        $(static $name: AtomicU64 = AtomicU64::new(0);)+
    };
}

// Empty title lists at submit: lists seen, the ones the
// existing skip guard would leave out (title list, nothing
// deferred, skippable after steps), and why the rest stay.
counters!(
    EMPTY_SEEN,
    EMPTY_SKIPPABLE,
    EMPTY_DEFERRED,
    EMPTY_BARRIER_OR_QUERY,
    EMPTY_OWN_OR_CAPTURE,
    EMPTY_RELEASED
);

/// One title list at submit, classified by the caller with
/// the same guards the existing skip uses. Counting only:
/// the list is submitted exactly as before.
pub(crate) fn empty_list(skippable: bool, deferred: bool, own_or_capture: bool, released: bool) {
    if !crate::perf_flags::empty_list_stats() {
        return;
    }
    EMPTY_SEEN.fetch_add(1, Relaxed);
    if released {
        EMPTY_RELEASED.fetch_add(1, Relaxed);
    } else if own_or_capture {
        EMPTY_OWN_OR_CAPTURE.fetch_add(1, Relaxed);
    } else if deferred {
        EMPTY_DEFERRED.fetch_add(1, Relaxed);
    } else if skippable {
        EMPTY_SKIPPABLE.fetch_add(1, Relaxed);
    } else {
        EMPTY_BARRIER_OR_QUERY.fetch_add(1, Relaxed);
    }
}

// FSR dispatch transitions: dispatches, resources moved in
// and back out (one `title_transition` call each today),
// dispatches that moved at least one, the most moved in one
// dispatch, and moved entries naming a resource already
// moved in the same dispatch (a grouping would still have
// to keep those apart).
counters!(FSR_DISPATCHES, FSR_MOVED_IN, FSR_MOVED_OUT, FSR_WITH_MOVES, FSR_MAX_MOVED, FSR_DUP_RESOURCE);

/// One FSR dispatch's moved resources (`moved` title
/// resource addresses, in slot order). Counting only.
pub(crate) fn fsr_dispatch(moved: &[usize]) {
    if !crate::perf_flags::fsr_barrier_stats() {
        return;
    }
    FSR_DISPATCHES.fetch_add(1, Relaxed);
    FSR_MOVED_IN.fetch_add(moved.len() as u64, Relaxed);
    FSR_MOVED_OUT.fetch_add(moved.len() as u64, Relaxed);
    if !moved.is_empty() {
        FSR_WITH_MOVES.fetch_add(1, Relaxed);
    }
    FSR_MAX_MOVED.fetch_max(moved.len() as u64, Relaxed);
    let dups = moved
        .iter()
        .enumerate()
        .filter(|(i, r)| moved[..*i].contains(r))
        .count();
    FSR_DUP_RESOURCE.fetch_add(dups as u64, Relaxed);
}

// TLAS instance-table uploads: top-level jobs that uploaded
// the live table (+ offsets), bytes copied to upload memory,
// and the share whose snapshot was already uploaded earlier
// in the same batch (what a same-batch reuse would save).
counters!(TLAS_UPLOADS, TLAS_BYTES, TLAS_REPEAT_UPLOADS, TLAS_REPEAT_BYTES, TLAS_BATCHES);

/// One batch of top-level jobs is starting (the reuse
/// window). Counting only.
pub(crate) fn tlas_batch() {
    if crate::perf_flags::tlas_reuse_stats() {
        TLAS_BATCHES.fetch_add(1, Relaxed);
    }
}

/// One table upload of `bytes`; `repeat` when the same
/// snapshot already went up in this batch. Counting only.
pub(crate) fn tlas_upload(bytes: u64, repeat: bool) {
    if !crate::perf_flags::tlas_reuse_stats() {
        return;
    }
    TLAS_UPLOADS.fetch_add(1, Relaxed);
    TLAS_BYTES.fetch_add(bytes, Relaxed);
    if repeat {
        TLAS_REPEAT_UPLOADS.fetch_add(1, Relaxed);
        TLAS_REPEAT_BYTES.fetch_add(bytes, Relaxed);
    }
}

// TLAS/BLAS build judge (P0-2): every recorded structure
// classified rehydrate x top/bottom x build/update -- the
// top-level refit (`TopUpdate`) the old debug counter folds
// into tops -- with units (instances on top, geometries
// below), destination/scratch bytes, and the host CPU that
// recorded the batch, split preparation vs the build loop
// itself. Counting only, behind the same reuse-stats flag;
// off, no clock is read and no counter moves.

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TlasClass {
    TopBuild,
    TopUpdate,
    BottomBuild,
    BottomUpdate,
    RehydrateTop,
    RehydrateBottom,
}

const TLAS_CLASSES: [TlasClass; 6] = [
    TlasClass::TopBuild,
    TlasClass::TopUpdate,
    TlasClass::BottomBuild,
    TlasClass::BottomUpdate,
    TlasClass::RehydrateTop,
    TlasClass::RehydrateBottom,
];

impl TlasClass {
    pub(crate) fn classify(rehydrate: bool, top: bool, updating: bool) -> Self {
        match (rehydrate, top, updating) {
            (true, true, _) => Self::RehydrateTop,
            (true, false, _) => Self::RehydrateBottom,
            (false, true, true) => Self::TopUpdate,
            (false, true, false) => Self::TopBuild,
            (false, false, true) => Self::BottomUpdate,
            (false, false, false) => Self::BottomBuild,
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    fn name(self) -> &'static str {
        match self {
            Self::TopBuild => "top_build",
            Self::TopUpdate => "top_update",
            Self::BottomBuild => "bottom_build",
            Self::BottomUpdate => "bottom_update",
            Self::RehydrateTop => "rehydrate_top",
            Self::RehydrateBottom => "rehydrate_bottom",
        }
    }
}

struct TlasClassCounters {
    n: AtomicU64,
    units: AtomicU64,
    units_max: AtomicU64,
    dest_bytes: AtomicU64,
    scratch_bytes: AtomicU64,
}

impl TlasClassCounters {
    const fn new() -> Self {
        Self {
            n: AtomicU64::new(0),
            units: AtomicU64::new(0),
            units_max: AtomicU64::new(0),
            dest_bytes: AtomicU64::new(0),
            scratch_bytes: AtomicU64::new(0),
        }
    }
}

static TLAS_CLASS: [TlasClassCounters; 6] = [const { TlasClassCounters::new() }; 6];
counters!(
    TLAS_RECORD_CALLS,
    TLAS_JOBS_IN,
    TLAS_RECORD_CPU_US,
    TLAS_RECORD_CPU_US_MAX,
    TLAS_BUILD_LOOPS,
    TLAS_BUILD_LOOP_US,
    TLAS_BUILD_LOOP_US_MAX
);

/// One recorded structure of `class`: `units` instances on
/// top, geometries below; `dest`/`scratch` the bytes the
/// build writes/uses. Counting only.
pub(crate) fn tlas_recorded(class: TlasClass, units: u32, dest: u64, scratch: u64) {
    if !crate::perf_flags::tlas_reuse_stats() {
        return;
    }
    let c = &TLAS_CLASS[class.index()];
    c.n.fetch_add(1, Relaxed);
    c.units.fetch_add(u64::from(units), Relaxed);
    c.units_max.fetch_max(u64::from(units), Relaxed);
    c.dest_bytes.fetch_add(dest, Relaxed);
    c.scratch_bytes.fetch_add(scratch, Relaxed);
}

fn tlas_clock(on: bool) -> Option<Instant> {
    on.then(Instant::now)
}

/// Host CPU of one `record_jobs` call, preparation and build
/// loop together, on drop -- every return path of the call
/// is covered without touching any of them. `None` (and no
/// clock read) while the flag is off.
pub(crate) struct TlasRecordGuard(Option<Instant>);

pub(crate) fn tlas_record_guard(jobs_in: usize) -> TlasRecordGuard {
    let on = crate::perf_flags::tlas_reuse_stats();
    if on {
        TLAS_RECORD_CALLS.fetch_add(1, Relaxed);
        TLAS_JOBS_IN.fetch_add(jobs_in as u64, Relaxed);
    }
    TlasRecordGuard(tlas_clock(on))
}

impl Drop for TlasRecordGuard {
    fn drop(&mut self) {
        if let Some(t0) = self.0.take() {
            let us = u64::try_from(t0.elapsed().as_micros()).unwrap_or(u64::MAX);
            TLAS_RECORD_CPU_US.fetch_add(us, Relaxed);
            TLAS_RECORD_CPU_US_MAX.fetch_max(us, Relaxed);
        }
    }
}

/// Host CPU of the loop that records the builds themselves,
/// apart from the preparation before it.
pub(crate) fn tlas_build_loop_us(us: u64) {
    TLAS_BUILD_LOOPS.fetch_add(1, Relaxed);
    TLAS_BUILD_LOOP_US.fetch_add(us, Relaxed);
    TLAS_BUILD_LOOP_US_MAX.fetch_max(us, Relaxed);
}

#[derive(Clone, Copy)]
struct TlasRow {
    name: &'static str,
    n: u64,
    units: u64,
    units_max: u64,
    dest_bytes: u64,
    scratch_bytes: u64,
}

/// The `tlas build v1` line. The window is the minute, said
/// in the line (`window=minute`): CPU here is per minute,
/// never sold as ms/frame -- the same minute's frames are
/// in the frame report of the same log. `skipped` is the
/// derived remainder (jobs in minus recorded: refused
/// before their desc was pushed), never negative.
#[allow(clippy::too_many_arguments)]
fn tlas_build_line(
    rows: &[TlasRow; 6],
    record_calls: u64,
    jobs_in: u64,
    record_cpu_us: u64,
    record_cpu_us_max: u64,
    build_loops: u64,
    build_loop_us: u64,
    build_loop_us_max: u64,
) -> String {
    let recorded: u64 = rows.iter().map(|r| r.n).sum();
    let skipped = jobs_in.saturating_sub(recorded);
    let mut line = format!(
        "tlas build v1 (CLANCY_TLAS_REUSE_STATS) window=minute record_calls={} \
         jobs_in={} recorded={} skipped={} record_cpu_ms={:.3} \
         record_cpu_max_ms={:.3} build_loops={} build_loop_cpu_ms={:.3} \
         build_loop_cpu_max_ms={:.3}",
        record_calls,
        jobs_in,
        recorded,
        skipped,
        record_cpu_us as f64 / 1_000.0,
        record_cpu_us_max as f64 / 1_000.0,
        build_loops,
        build_loop_us as f64 / 1_000.0,
        build_loop_us_max as f64 / 1_000.0,
    );
    for r in rows {
        line.push_str(&format!(
            " {}_n={} {}_units={} {}_units_max={} {}_dest_mb={:.3} {}_scratch_mb={:.3}",
            r.name,
            r.n,
            r.name,
            r.units,
            r.name,
            r.units_max,
            r.name,
            r.dest_bytes as f64 / 1_048_576.0,
            r.name,
            r.scratch_bytes as f64 / 1_048_576.0,
        ));
    }
    line
}

// Texture footprint cache (crate::mips): hits, misses
// (a direct GetCopyableFootprints) and evictions while the
// widened cache is on.
counters!(FOOTPRINT_HITS, FOOTPRINT_MISSES, FOOTPRINT_EVICTIONS);

pub(crate) fn footprint_hit() {
    FOOTPRINT_HITS.fetch_add(1, Relaxed);
}

pub(crate) fn footprint_miss() {
    FOOTPRINT_MISSES.fetch_add(1, Relaxed);
}

pub(crate) fn footprint_eviction() {
    FOOTPRINT_EVICTIONS.fetch_add(1, Relaxed);
}

fn take(a: &AtomicU64) -> u64 {
    a.swap(0, Relaxed)
}

/// The four lines, each only while its flag is on; counters
/// are taken (reset) as their line is made.
pub(crate) fn take_lines() -> Vec<String> {
    let mut lines = Vec::new();
    if crate::perf_flags::empty_list_stats() {
        lines.push(format!(
            "empty list v1 (CLANCY_EMPTY_LIST_STATS) seen={} skippable={} deferred={} \
             barrier_or_query={} own_or_capture={} released={}",
            take(&EMPTY_SEEN),
            take(&EMPTY_SKIPPABLE),
            take(&EMPTY_DEFERRED),
            take(&EMPTY_BARRIER_OR_QUERY),
            take(&EMPTY_OWN_OR_CAPTURE),
            take(&EMPTY_RELEASED),
        ));
    }
    if crate::perf_flags::fsr_barrier_stats() {
        lines.push(format!(
            "fsr barrier v1 (CLANCY_FSR_BARRIER_STATS) dispatches={} moved_in={} moved_out={} \
             with_moves={} max_moved={} dup_resource={}",
            take(&FSR_DISPATCHES),
            take(&FSR_MOVED_IN),
            take(&FSR_MOVED_OUT),
            take(&FSR_WITH_MOVES),
            take(&FSR_MAX_MOVED),
            take(&FSR_DUP_RESOURCE),
        ));
    }
    if crate::perf_flags::tlas_reuse_stats() {
        lines.push(format!(
            "tlas reuse v1 (CLANCY_TLAS_REUSE_STATS) batches={} uploads={} bytes={} \
             repeat_uploads={} repeat_bytes={}",
            take(&TLAS_BATCHES),
            take(&TLAS_UPLOADS),
            take(&TLAS_BYTES),
            take(&TLAS_REPEAT_UPLOADS),
            take(&TLAS_REPEAT_BYTES),
        ));
        let rows = TLAS_CLASSES.map(|class| {
            let c = &TLAS_CLASS[class.index()];
            TlasRow {
                name: class.name(),
                n: take(&c.n),
                units: take(&c.units),
                units_max: take(&c.units_max),
                dest_bytes: take(&c.dest_bytes),
                scratch_bytes: take(&c.scratch_bytes),
            }
        });
        lines.push(tlas_build_line(
            &rows,
            take(&TLAS_RECORD_CALLS),
            take(&TLAS_JOBS_IN),
            take(&TLAS_RECORD_CPU_US),
            take(&TLAS_RECORD_CPU_US_MAX),
            take(&TLAS_BUILD_LOOPS),
            take(&TLAS_BUILD_LOOP_US),
            take(&TLAS_BUILD_LOOP_US_MAX),
        ));
    }
    if crate::perf_flags::tex_footprint_cache() {
        lines.push(format!(
            "tex footprint v1 (CLANCY_TEX_FOOTPRINT_CACHE) hits={} misses={} evictions={} kept=128",
            take(&FOOTPRINT_HITS),
            take(&FOOTPRINT_MISSES),
            take(&FOOTPRINT_EVICTIONS),
        ));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::{TlasClass, TlasRow, tlas_build_line, tlas_clock};

    #[test]
    fn lines_are_named_and_carry_their_flag() {
        // Flags are off in the test process: no line, and
        // the counters stay put for a later minute.
        assert!(super::take_lines().is_empty());
    }

    #[test]
    fn classify_covers_every_combination() {
        // The refit of a TLAS is its own class, not a top.
        let cases = [
            (false, true, true, TlasClass::TopUpdate),
            (false, true, false, TlasClass::TopBuild),
            (false, false, true, TlasClass::BottomUpdate),
            (false, false, false, TlasClass::BottomBuild),
            (true, true, true, TlasClass::RehydrateTop),
            (true, true, false, TlasClass::RehydrateTop),
            (true, false, true, TlasClass::RehydrateBottom),
            (true, false, false, TlasClass::RehydrateBottom),
        ];
        for (rehydrate, top, updating, want) in cases {
            assert_eq!(TlasClass::classify(rehydrate, top, updating), want);
        }
    }

    fn zero_rows() -> [TlasRow; 6] {
        super::TLAS_CLASSES.map(|class| TlasRow {
            name: class.name(),
            n: 0,
            units: 0,
            units_max: 0,
            dest_bytes: 0,
            scratch_bytes: 0,
        })
    }

    #[test]
    fn build_line_with_zero_classes_is_plain_zeros() {
        let line = tlas_build_line(&zero_rows(), 0, 0, 0, 0, 0, 0, 0);
        assert!(line.contains("window=minute"), "{line}");
        assert!(line.contains("top_update_n=0"), "{line}");
        assert!(line.contains("skipped=0"), "{line}");
        assert!(!line.contains("NaN"), "{line}");
    }

    #[test]
    fn build_line_derives_skipped_and_never_negative() {
        let mut rows = zero_rows();
        rows[0].n = 3;
        rows[0].units = 900;
        rows[0].units_max = 500;
        rows[1].n = 7;
        let line = tlas_build_line(&rows, 4, 12, 1_500, 900, 4, 250, 100);
        assert!(line.contains("recorded=10"), "{line}");
        assert!(line.contains("skipped=2"), "{line}");
        assert!(line.contains("record_cpu_ms=1.500"), "{line}");
        assert!(line.contains("top_build_units_max=500"), "{line}");
        // More recorded than jobs in (a window edge) clamps.
        let line = tlas_build_line(&rows, 4, 5, 0, 0, 0, 0, 0);
        assert!(line.contains("skipped=0"), "{line}");
    }

    #[test]
    fn clock_is_only_read_when_on() {
        assert!(tlas_clock(false).is_none());
        assert!(tlas_clock(true).is_some());
    }
}
