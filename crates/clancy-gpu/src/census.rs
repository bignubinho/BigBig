//! V4.22 pass/submit census (`CLANCY_PASS_SUBMIT_CENSUS=1`, opt-in,
//! runtime-only): shadow counters for work that might be redundant
//! and for how submissions are batched, before any behaviour is
//! built on them. Counting only: one relaxed atomic behind the
//! flag at each site, no recording, order or wait changes. The
//! one behaviour beside it (exact texture-barrier dedup inside a
//! call) lives in `crate::barriers` behind `CLANCY_BARRIER_BATCH`
//! and is only counted here.
//!
//! Lines, on the frame report cadence (the same second as
//! `queue why v1` / `queue ram v1`), per frame:
//! - `pass census v1`: zero-work dispatch/draw/indexed/mesh
//!   recorded, barrier calls and entries, exact texture-barrier
//!   duplicates seen (shadow: what dedup would remove) and
//!   removed, barrier calls with no draw/dispatch recorded on
//!   the same thread since the previous barrier call (copies and
//!   clears are not tracked, so this overcounts by design and
//!   says so in its name).
//! - `submit census v1`: `ExecuteCommandLists` by site (every
//!   site in `host.rs`; executes owned by other modules, e.g.
//!   detile/DLSS/RT, are outside it, hence `exec_total_host`),
//!   `card_before` dirty/copies/both/neither submissions (the
//!   merge shadow), adjacent submit-ahead `Lists` pairs with no
//!   `Call` between (the fusion shadow), copy-queue runs and
//!   their submissions, and the derived coalesce saving
//!   (`coalesced_saved` lists a frame the merged flush did not
//!   send one call each; `n/a`, never a measured zero, when no
//!   flush ran).
//! - `lock census v1` (V4.38, P0-1): wait and hold of the
//!   submission lock (`submitted`) by caller. Hold is measured
//!   until the guard drops in the caller, so the join after
//!   `Host::submit` returns is inside it, not undercounted.
//!   Averages and bucket tails only: an aggregated window has
//!   no honest P95, and the line does not claim one.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub(crate) fn on() -> bool {
    crate::perf_flags::pass_submit_census()
}

static ZERO: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
pub(crate) const ZERO_DISPATCH: usize = 0;
pub(crate) const ZERO_DRAW: usize = 1;
pub(crate) const ZERO_INDEXED: usize = 2;
pub(crate) const ZERO_MESH: usize = 3;

/// A recorded dispatch/draw/indexed/mesh with a zero dimension:
/// it executes nothing on the card, but bind/prepare already ran.
/// Counted, never skipped here.
pub(crate) fn zero_work(kind: usize) {
    if on() {
        ZERO[kind].fetch_add(1, Relaxed);
    }
    note_work();
}

static BARRIER_CALLS: AtomicU64 = AtomicU64::new(0);
static BARRIER_GLOBALS: AtomicU64 = AtomicU64::new(0);
static BARRIER_TEXTURES: AtomicU64 = AtomicU64::new(0);
static BARRIER_DUP_SHADOW: AtomicU64 = AtomicU64::new(0);
static BARRIER_DEDUPED: AtomicU64 = AtomicU64::new(0);
static BARRIER_CONSEC: AtomicU64 = AtomicU64::new(0);

thread_local! {
    /// Whether a barrier call was the last census event on this
    /// thread (no draw/dispatch since): the consecutive shadow.
    static LAST_WAS_BARRIER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A draw/dispatch was recorded on this thread.
pub(crate) fn note_work() {
    if on() {
        LAST_WAS_BARRIER.with(|c| c.set(false));
    }
}

/// One `Barrier` call of `globals` + `textures` entries, of which
/// `dup_shadow` texture entries are exact repeats of an earlier
/// entry in the same call (what dedup would remove) and
/// `deduped` were actually removed by the batch path.
pub(crate) fn barrier_call(globals: usize, textures: usize, dup_shadow: usize, deduped: usize) {
    if !on() {
        return;
    }
    BARRIER_CALLS.fetch_add(1, Relaxed);
    BARRIER_GLOBALS.fetch_add(globals as u64, Relaxed);
    BARRIER_TEXTURES.fetch_add(textures as u64, Relaxed);
    BARRIER_DUP_SHADOW.fetch_add(dup_shadow as u64, Relaxed);
    BARRIER_DEDUPED.fetch_add(deduped as u64, Relaxed);
    LAST_WAS_BARRIER.with(|c| {
        if c.replace(true) {
            BARRIER_CONSEC.fetch_add(1, Relaxed);
        }
    });
}

static CARD_BEFORE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// A `card_before` submission: dirty only, copies only, both
/// (two Executes today, one if merged), or neither.
pub(crate) fn card_before(dirty: bool, copies: bool) {
    if on() {
        let at = match (dirty, copies) {
            (true, false) => 0,
            (false, true) => 1,
            (true, true) => 2,
            (false, false) => 3,
        };
        CARD_BEFORE[at].fetch_add(1, Relaxed);
    }
}

pub(crate) const EXEC_PRESEND_FLUSH: usize = 0;
pub(crate) const EXEC_PRESEND_SINGLE: usize = 1;
pub(crate) const EXEC_CARD_DIRTY: usize = 2;
pub(crate) const EXEC_CARD_COPIES: usize = 3;
pub(crate) const EXEC_SEND_GROUPS: usize = 4;
pub(crate) const EXEC_COPY_RUNS: usize = 5;
pub(crate) const EXEC_COPY_OTHER: usize = 6;
pub(crate) const EXEC_LAYER_OTHER: usize = 7;
pub(crate) const EXEC_SEND_LISTS: usize = 8;
static EXECS: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
static EXEC_LISTS: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];

/// One `ExecuteCommandLists` of `lists` lists at a named site.
pub(crate) fn execute(site: usize, lists: usize) {
    if on() {
        EXECS[site].fetch_add(1, Relaxed);
        EXEC_LISTS[site].fetch_add(lists as u64, Relaxed);
    }
}

static AHEAD_PAIRS: AtomicU64 = AtomicU64::new(0);
static AHEAD_LISTS: AtomicU64 = AtomicU64::new(0);
static AHEAD_CALLS: AtomicU64 = AtomicU64::new(0);
static AHEAD_LAST_LISTS: AtomicU64 = AtomicU64::new(0);

/// A submit-ahead enqueue: `lists` true for a title submission,
/// false for a Signal/Wait call. Adjacent Lists with no Call
/// between are the fusion shadow (counted, never fused here:
/// fence semantics are not a call-count question).
pub(crate) fn ahead_push(lists: bool) {
    if !on() {
        return;
    }
    if lists {
        AHEAD_LISTS.fetch_add(1, Relaxed);
        if AHEAD_LAST_LISTS.swap(1, Relaxed) == 1 {
            AHEAD_PAIRS.fetch_add(1, Relaxed);
        }
    } else {
        AHEAD_CALLS.fetch_add(1, Relaxed);
        AHEAD_LAST_LISTS.store(0, Relaxed);
    }
}

static COPY_RUNS: AtomicU64 = AtomicU64::new(0);

/// `runs` overlapping copy runs recorded on the copy queue
/// (one submission for all of them on the barrier path, one a
/// run on the fallback; the runs are the same either way).
pub(crate) fn copy_runs(runs: usize) {
    if on() {
        COPY_RUNS.fetch_add(runs as u64, Relaxed);
    }
}

/// Lists the merged pre-send flush saved sending one call
/// each: flush lists minus flush calls, never negative.
fn coalesced_saved(flush_lists: u64, flush_calls: u64) -> u64 {
    flush_lists.saturating_sub(flush_calls)
}

/// `saved / flush_lists`; `None` (printed `n/a`) when no
/// flush ran, so no saving is claimed from no data.
fn coalesce_ratio(flush_lists: u64, flush_calls: u64) -> Option<f64> {
    (flush_lists > 0).then(|| coalesced_saved(flush_lists, flush_calls) as f64 / flush_lists as f64)
}

// ---- the submission lock, by caller (P0-1) ----

pub(crate) const LOCK_SUBMIT_LATE: usize = 0;
pub(crate) const LOCK_SUBMIT_OWN: usize = 1;
pub(crate) const LOCK_SUBMIT_SYNC: usize = 2;
pub(crate) const LOCK_SETTLE_NOW: usize = 3;
pub(crate) const LOCK_SETTLE_TRY_HIT: usize = 4;
pub(crate) const LOCK_SETTLE_TRY_MISS: usize = 5;
const LOCK_CALLERS: [&str; 6] = [
    "submit_late",
    "submit_own",
    "submit_sync",
    "settle_now",
    "settle_try_hit",
    "settle_try_miss",
];

static LOCK_ACQ: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
static LOCK_WAIT_US: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
static LOCK_WAIT_MAX: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
static LOCK_HOLD_US: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
static LOCK_HOLD_MAX: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
static LOCK_WAIT_BUCKETS: [[AtomicU64; 6]; 6] = [const { [const { AtomicU64::new(0) }; 6] }; 6];
static LOCK_HOLD_BUCKETS: [[AtomicU64; 6]; 6] = [const { [const { AtomicU64::new(0) }; 6] }; 6];

/// Bucket of a wait/hold in microseconds:
/// `<10, 10-50, 50-200, 200-1000, 1-4 ms, >4 ms`.
fn lock_bucket(us: u64) -> usize {
    match us {
        0..10 => 0,
        10..50 => 1,
        50..200 => 2,
        200..1_000 => 3,
        1_000..4_000 => 4,
        _ => 5,
    }
}

fn lock_wait(caller: usize, wait_us: u64) {
    LOCK_ACQ[caller].fetch_add(1, Relaxed);
    LOCK_WAIT_US[caller].fetch_add(wait_us, Relaxed);
    LOCK_WAIT_MAX[caller].fetch_max(wait_us, Relaxed);
    LOCK_WAIT_BUCKETS[caller][lock_bucket(wait_us)].fetch_add(1, Relaxed);
}

fn lock_hold(caller: usize, hold_us: u64) {
    LOCK_HOLD_US[caller].fetch_add(hold_us, Relaxed);
    LOCK_HOLD_MAX[caller].fetch_max(hold_us, Relaxed);
    LOCK_HOLD_BUCKETS[caller][lock_bucket(hold_us)].fetch_add(1, Relaxed);
}

/// A `try_lock` that found the submission lock busy: counted
/// as an acquisition of the miss caller, with no wait/hold.
pub(crate) fn lock_try_miss() {
    if on() {
        LOCK_ACQ[LOCK_SETTLE_TRY_MISS].fetch_add(1, Relaxed);
    }
}

/// The clock for a lock wait, or `None` with the census off
/// (then no clock is read anywhere on the path).
pub(crate) fn lock_timer() -> Option<std::time::Instant> {
    on().then(std::time::Instant::now)
}

/// The submission lock's guard, timed by caller: wait from
/// `wait_started` (taken just before locking) to here, hold
/// from here to `Drop` -- which for `Host::submit` is in its
/// caller, after the join, where the lock actually goes.
/// With the census off `wait_started` is `None` and this is
/// only the guard.
pub(crate) struct SubmittedGuard<'a> {
    guard: std::sync::MutexGuard<'a, [u64; 2]>,
    caller: usize,
    since: Option<std::time::Instant>,
}

impl<'a> SubmittedGuard<'a> {
    pub(crate) fn new(
        guard: std::sync::MutexGuard<'a, [u64; 2]>,
        caller: usize,
        wait_started: Option<std::time::Instant>,
    ) -> Self {
        let since = wait_started.map(|started| {
            lock_wait(caller, started.elapsed().as_micros() as u64);
            std::time::Instant::now()
        });
        Self { guard, caller, since }
    }
}

impl std::ops::Deref for SubmittedGuard<'_> {
    type Target = [u64; 2];
    fn deref(&self) -> &[u64; 2] {
        &self.guard
    }
}

impl std::ops::DerefMut for SubmittedGuard<'_> {
    fn deref_mut(&mut self) -> &mut [u64; 2] {
        &mut self.guard
    }
}

impl Drop for SubmittedGuard<'_> {
    fn drop(&mut self) {
        if let Some(since) = self.since {
            lock_hold(self.caller, since.elapsed().as_micros() as u64);
        }
    }
}

/// One caller's drained lock counters, for the pure line.
struct LockRow {
    name: &'static str,
    acq: u64,
    wait_us: u64,
    wait_max: u64,
    hold_us: u64,
    hold_max: u64,
    wait_buckets: [u64; 6],
    hold_buckets: [u64; 6],
}

/// The `lock census v1` line: per caller acquisitions,
/// wait/hold ms a frame and average/max us, and the bucket
/// tails (`wait_b`/`hold_b`, `<10/10-50/50-200/200-1000/
/// 1-4ms/>4ms`). A caller with no acquisitions prints
/// `avg_us=n/a`, never a measured zero.
fn lock_line(rows: &[LockRow], frames: f64) -> String {
    let avg = |total: u64, acq: u64| {
        if acq == 0 {
            "n/a".to_owned()
        } else {
            format!("{:.1}", total as f64 / acq as f64)
        }
    };
    let buckets = |b: &[u64; 6]| b.iter().map(u64::to_string).collect::<Vec<_>>().join("/");
    let mut line = "lock census v1 (CLANCY_PASS_SUBMIT_CENSUS) per_frame".to_owned();
    for row in rows {
        line += &format!(
            " {}[acq={} wait_ms_f={:.3} hold_ms_f={:.3} wait_avg_us={} hold_avg_us={} \
             wait_max_us={} hold_max_us={} wait_b={} hold_b={}]",
            row.name,
            row.acq,
            row.wait_us as f64 / 1_000.0 / frames,
            row.hold_us as f64 / 1_000.0 / frames,
            avg(row.wait_us, row.acq),
            avg(row.hold_us, row.acq),
            row.wait_max,
            row.hold_max,
            buckets(&row.wait_buckets),
            buckets(&row.hold_buckets),
        );
    }
    line
}

/// The two census lines, per frame, on the report cadence;
/// nothing while the flag is off.
pub(crate) fn lines(frames: f64) {
    if !on() || frames <= 0.0 {
        return;
    }
    let per = |c: &AtomicU64| c.swap(0, Relaxed) as f64 / frames;
    tracing::info!(
        "pass census v1 (CLANCY_PASS_SUBMIT_CENSUS) per_frame zero_dispatch={:.2} \
         zero_draw={:.2} zero_indexed={:.2} zero_mesh={:.2} barrier_calls={:.2} \
         barrier_global_entries={:.2} barrier_texture_entries={:.2} \
         barrier_dup_shadow={:.2} barrier_deduped={:.2} \
         barrier_consec_no_draw_dispatch={:.2}",
        per(&ZERO[ZERO_DISPATCH]),
        per(&ZERO[ZERO_DRAW]),
        per(&ZERO[ZERO_INDEXED]),
        per(&ZERO[ZERO_MESH]),
        per(&BARRIER_CALLS),
        per(&BARRIER_GLOBALS),
        per(&BARRIER_TEXTURES),
        per(&BARRIER_DUP_SHADOW),
        per(&BARRIER_DEDUPED),
        per(&BARRIER_CONSEC),
    );
    let exec = |site: usize| (EXECS[site].swap(0, Relaxed), EXEC_LISTS[site].swap(0, Relaxed));
    let sites: Vec<(u64, u64)> = (0..EXECS.len()).map(exec).collect();
    let per_frame = |n: u64| n as f64 / frames;
    let (pf, pfl) = sites[EXEC_PRESEND_FLUSH];
    let ratio = coalesce_ratio(pfl, pf).map_or_else(|| "n/a".to_owned(), |r| format!("{r:.3}"));
    let total_calls: u64 = sites.iter().map(|s| s.0).sum();
    let total_lists: u64 = sites.iter().map(|s| s.1).sum();
    let lists_per_exec = if total_calls == 0 {
        "n/a".to_owned()
    } else {
        format!("{:.2}", total_lists as f64 / total_calls as f64)
    };
    tracing::info!(
        "submit census v1 (CLANCY_PASS_SUBMIT_CENSUS) per_frame exec_presend_flush={:.2}/{:.2}lists \
         exec_presend_single={:.2} exec_card_dirty={:.2} exec_card_copies={:.2} \
         exec_send_groups={:.2}/{:.2}lists exec_send_lists={:.2}/{:.2}lists exec_copy_runs={:.2} \
         exec_copy_other={:.2} exec_layer_other={:.2} exec_total_host={:.2} lists_per_exec={} \
         coalesced_saved={:.2} coalesce_ratio={} card_before_dirty_only={:.2} \
         card_before_copies_only={:.2} card_before_both={:.2} card_before_neither={:.2} \
         ahead_lists={:.2} ahead_calls={:.2} ahead_adjacent_pairs={:.2} copy_runs={:.2}",
        per_frame(pf),
        per_frame(pfl),
        per_frame(sites[EXEC_PRESEND_SINGLE].0),
        per_frame(sites[EXEC_CARD_DIRTY].0),
        per_frame(sites[EXEC_CARD_COPIES].0),
        per_frame(sites[EXEC_SEND_GROUPS].0),
        per_frame(sites[EXEC_SEND_GROUPS].1),
        per_frame(sites[EXEC_SEND_LISTS].0),
        per_frame(sites[EXEC_SEND_LISTS].1),
        per_frame(sites[EXEC_COPY_RUNS].0),
        per_frame(sites[EXEC_COPY_OTHER].0),
        per_frame(sites[EXEC_LAYER_OTHER].0),
        per_frame(total_calls),
        lists_per_exec,
        per_frame(coalesced_saved(pfl, pf)),
        ratio,
        per(&CARD_BEFORE[0]),
        per(&CARD_BEFORE[1]),
        per(&CARD_BEFORE[2]),
        per(&CARD_BEFORE[3]),
        per(&AHEAD_LISTS),
        per(&AHEAD_CALLS),
        per(&AHEAD_PAIRS),
        per(&COPY_RUNS),
    );
    let rows: Vec<LockRow> = (0..LOCK_CALLERS.len())
        .map(|caller| LockRow {
            name: LOCK_CALLERS[caller],
            acq: LOCK_ACQ[caller].swap(0, Relaxed),
            wait_us: LOCK_WAIT_US[caller].swap(0, Relaxed),
            wait_max: LOCK_WAIT_MAX[caller].swap(0, Relaxed),
            hold_us: LOCK_HOLD_US[caller].swap(0, Relaxed),
            hold_max: LOCK_HOLD_MAX[caller].swap(0, Relaxed),
            wait_buckets: std::array::from_fn(|b| LOCK_WAIT_BUCKETS[caller][b].swap(0, Relaxed)),
            hold_buckets: std::array::from_fn(|b| LOCK_HOLD_BUCKETS[caller][b].swap(0, Relaxed)),
        })
        .collect();
    tracing::info!("{}", lock_line(&rows, frames));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_buckets_at_the_edges() {
        for (us, bucket) in [
            (0, 0), (9, 0), (10, 1), (49, 1), (50, 2), (199, 2), (200, 3), (999, 3),
            (1_000, 4), (3_999, 4), (4_000, 5), (60_000, 5),
        ] {
            assert_eq!(lock_bucket(us), bucket, "{us} us");
        }
    }

    #[test]
    fn coalesce_arithmetic_and_no_flush() {
        assert_eq!(coalesced_saved(10, 3), 7);
        assert_eq!(coalesced_saved(3, 3), 0);
        assert_eq!(coalesced_saved(0, 0), 0);
        assert_eq!(coalesced_saved(2, 5), 0, "never negative");
        assert_eq!(coalesce_ratio(0, 0), None, "no flush is n/a, not zero");
        assert_eq!(coalesce_ratio(10, 3), Some(0.7));
        assert_eq!(coalesce_ratio(4, 4), Some(0.0));
    }

    #[test]
    fn lock_line_zero_caller_is_na_not_zero() {
        let row = LockRow {
            name: "submit_late",
            acq: 0,
            wait_us: 0,
            wait_max: 0,
            hold_us: 0,
            hold_max: 0,
            wait_buckets: [0; 6],
            hold_buckets: [0; 6],
        };
        let line = lock_line(&[row], 60.0);
        assert!(line.contains("submit_late[acq=0"), "{line}");
        assert!(line.contains("wait_avg_us=n/a"), "{line}");
        assert!(line.contains("hold_avg_us=n/a"), "{line}");
    }

    #[test]
    fn lock_line_known_values() {
        let row = LockRow {
            name: "settle_now",
            acq: 4,
            wait_us: 2_000,
            wait_max: 1_500,
            hold_us: 8_000,
            hold_max: 5_000,
            wait_buckets: [1, 1, 1, 0, 1, 0],
            hold_buckets: [0, 0, 1, 1, 1, 1],
        };
        let line = lock_line(&[row], 2.0);
        assert!(line.contains("wait_ms_f=1.000"), "{line}");
        assert!(line.contains("hold_ms_f=4.000"), "{line}");
        assert!(line.contains("wait_avg_us=500.0"), "{line}");
        assert!(line.contains("hold_avg_us=2000.0"), "{line}");
        assert!(line.contains("wait_b=1/1/1/0/1/0"), "{line}");
        assert!(line.contains("hold_b=0/0/1/1/1/1"), "{line}");
    }

    #[test]
    fn submitted_guard_derefs_and_drops() {
        let lock = std::sync::Mutex::new([1u64, 2]);
        {
            let mut guard = SubmittedGuard::new(
                lock.lock().unwrap(),
                LOCK_SUBMIT_SYNC,
                Some(std::time::Instant::now()),
            );
            assert_eq!(*guard, [1, 2]);
            guard[0] = 7;
            assert_eq!(guard[0], 7);
        }
        assert_eq!(*lock.lock().unwrap(), [7, 2], "released on drop");
        // Census off: no timer, no recording, still the guard.
        let guard = SubmittedGuard::new(lock.lock().unwrap(), LOCK_SUBMIT_SYNC, None);
        assert_eq!(*guard, [7, 2]);
    }
}
