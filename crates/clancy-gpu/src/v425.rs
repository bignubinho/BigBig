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
//! `tex footprint v1`. Diagnostic cells: off in the playing
//! combo, on in the measurement profile.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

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
    #[test]
    fn lines_are_named_and_carry_their_flag() {
        // Flags are off in the test process: no line, and
        // the counters stay put for a later minute.
        assert!(super::take_lines().is_empty());
    }
}
