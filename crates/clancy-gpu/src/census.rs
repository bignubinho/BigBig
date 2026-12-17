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
//! - `submit census v1`: `ExecuteCommandLists` by site,
//!   `card_before` dirty/copies/both/neither submissions (the
//!   merge shadow), adjacent submit-ahead `Lists` pairs with no
//!   `Call` between (the fusion shadow), copy-queue runs and
//!   their submissions (one submission a run on AMD today).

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
static EXECS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static EXEC_LISTS: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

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

/// One overlapping copy run recorded on the copy queue.
pub(crate) fn copy_run() {
    if on() {
        COPY_RUNS.fetch_add(1, Relaxed);
    }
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
    let exec = |site: usize| {
        (
            EXECS[site].swap(0, Relaxed) as f64 / frames,
            EXEC_LISTS[site].swap(0, Relaxed) as f64 / frames,
        )
    };
    let (pf, pfl) = exec(EXEC_PRESEND_FLUSH);
    let (ps, _) = exec(EXEC_PRESEND_SINGLE);
    let (cd, _) = exec(EXEC_CARD_DIRTY);
    let (cc, _) = exec(EXEC_CARD_COPIES);
    let (sg, sgl) = exec(EXEC_SEND_GROUPS);
    let (cr, _) = exec(EXEC_COPY_RUNS);
    let (co, _) = exec(EXEC_COPY_OTHER);
    let (lo, _) = exec(EXEC_LAYER_OTHER);
    tracing::info!(
        "submit census v1 (CLANCY_PASS_SUBMIT_CENSUS) per_frame exec_presend_flush={pf:.2}/{pfl:.2}lists \
         exec_presend_single={ps:.2} exec_card_dirty={cd:.2} exec_card_copies={cc:.2} \
         exec_send_groups={sg:.2}/{sgl:.2}lists exec_copy_runs={cr:.2} exec_copy_other={co:.2} \
         exec_layer_other={lo:.2} card_before_dirty_only={:.2} card_before_copies_only={:.2} \
         card_before_both={:.2} card_before_neither={:.2} ahead_lists={:.2} ahead_calls={:.2} \
         ahead_adjacent_pairs={:.2} copy_runs={:.2}",
        per(&CARD_BEFORE[0]),
        per(&CARD_BEFORE[1]),
        per(&CARD_BEFORE[2]),
        per(&CARD_BEFORE[3]),
        per(&AHEAD_LISTS),
        per(&AHEAD_CALLS),
        per(&AHEAD_PAIRS),
        per(&COPY_RUNS),
    );
}
