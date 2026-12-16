//! Wait / pipeline-miss / redundant-bind / owned-copy counters
//! (`CLANCY_VODKA_STATS=1`, opt-in, default off, runtime-only;
//! vodkafps frente A). Counters only: nothing waits, binds, compiles
//! or copies differently with it on, so it can ride on both sides of
//! an A/B as constant instrumentation. One line every 1,000
//! submissions on the cadence `CLANCY_DRAIN_STATS` already uses, with
//! the title frames elapsed in the window beside it, so every rate
//! has a per-frame denominator (frames 0 in a window: per-frame
//! figures say `n/a`, never a measured zero).
//!
//! What it answers:
//! - Fence/readback waits: every blocking wait for the card through
//!   `host::wait_card`, by its caller's label (the relay, a mip level
//!   read back, the relay's fetch of card copies, a submission waited
//!   for at once), plus the synchronous submission's run-and-wait and
//!   the title's own blocking fence wait (`SetEventOnCompletion` with
//!   a null event: already reached, settle time, blocked time). Calls
//!   per frame, milliseconds per frame, the longest, and how many
//!   passed 1 ms / 16 ms. Waits outside these funnels (the card
//!   clock's watcher threads, the waitable swap chain, detile/DLSS
//!   test-style waits) are not counted and are not claimed.
//! - Pipeline miss, synchronous against asynchronous: every
//!   `pipeline::make::ready` ask, split into already made (hit),
//!   already refused, and not made at entry (miss). A miss the asking
//!   thread waited for is synchronous (got it, or dropped after the
//!   wait budget / still not made); a miss it did not wait for (the
//!   quad-variant background path) is asynchronous. The synchronous
//!   wait's own microseconds are summed; a miss that ends refused is
//!   its own class, never folded into dropped.
//! - Redundant bind: every `draw::State::bind`, and for descriptor
//!   heaps, root signature and pipeline state whether the bind sent
//!   the `Set*` call or found the same one already set and sent
//!   nothing (the same bind repeated). Root arguments' same/set
//!   counts already exist under diagnostics/`CLANCY_CARD_TIMES`
//!   (`crate::tablefill`) and are not duplicated here.
//! - Owned copies read against unread: asks of an owned copy
//!   (`Shadow::owned_use`, plus the repeat-use note and the heap
//!   pass's bulk hold) by kind and first-hold against repeat, bytes
//!   asked; and, for the plain owned population (the one
//!   `OWNED_LIVE` counts: not a buffer object's copy, not the fed
//!   heap, not pieces), copies created in the window and copies
//!   dropped in the window split by whether any ask ever read them
//!   (`Shadow::vodka_read`, one atomic bool, set only with the flag
//!   on). Dropped is the denominator that exists: a copy still alive
//!   at the window's end is neither read nor unread yet, so the
//!   unread share is of dropped copies, said as such. A copy only
//!   ever declared written (`gpu_writes`) counts unread, as it was.
//!
//! Off: one `OnceLock` load at each hook (per bind, per pipeline
//! ask, per owned ask, per wait); no clock of its own is read with
//! the flag off (the waits reuse clocks they already keep, the
//! pipeline miss and title fence start one only with it on), no
//! lock, no allocation. On: relaxed atomics per event, so the
//! perturbation is real on the bind/ask paths and the numbers are
//! for comparing shapes, not for timing a frame to the microsecond.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Whether the counters run (`CLANCY_VODKA_STATS=1`).
pub(crate) fn on() -> bool {
    crate::perf_flags::vodka_stats()
}

/// A blocking wait for the card, by who waited.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum WaitKind {
    Relay = 0,
    MipReadback = 1,
    RelayFetch = 2,
    SubmissionAtOnce = 3,
    SyncSubmission = 4,
    TitleFence = 5,
    Other = 6,
}

const WAIT_KINDS: usize = 7;
const WAIT_NAMES: [&str; WAIT_KINDS] = [
    "relay",
    "mip-readback",
    "relay-fetch",
    "submission-at-once",
    "sync-submission-run+wait",
    "title-fence-block",
    "other-card-wait",
];

/// `host::wait_card`'s label to its kind. Pure, for the test: a new
/// label lands in `Other`, counted, never silently dropped.
pub(crate) fn wait_kind_of(what: &str) -> WaitKind {
    match what {
        "the relay" => WaitKind::Relay,
        "a mip level read back" => WaitKind::MipReadback,
        "the relay's fetch" => WaitKind::RelayFetch,
        "a submission waited for at once" => WaitKind::SubmissionAtOnce,
        _ => WaitKind::Other,
    }
}

// Per kind: calls, microseconds, longest, over 1 ms, over 16 ms.
static WAITS: [[AtomicU64; 5]; WAIT_KINDS] = [const { [const { AtomicU64::new(0) }; 5] }; WAIT_KINDS];
/// Title fence waits that found the value already reached, and the
/// settle time of the ones that blocked (calls, microseconds).
static TITLE_FENCE_ALREADY: AtomicU64 = AtomicU64::new(0);
static TITLE_FENCE_SETTLE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

pub(crate) fn note_wait(kind: WaitKind, us: u64) {
    if !on() {
        return;
    }
    let w = &WAITS[kind as usize];
    w[0].fetch_add(1, Relaxed);
    w[1].fetch_add(us, Relaxed);
    w[2].fetch_max(us, Relaxed);
    if us > 1_000 {
        w[3].fetch_add(1, Relaxed);
    }
    if us > 16_000 {
        w[4].fetch_add(1, Relaxed);
    }
}

pub(crate) fn note_wait_label(what: &'static str, us: u64) {
    note_wait(wait_kind_of(what), us);
}

/// The title's blocking fence wait: already reached, or it settled
/// for `settle_us` and then blocked for `blocked_us`.
pub(crate) fn note_title_fence(already: bool, settle_us: u64, blocked_us: u64) {
    if !on() {
        return;
    }
    if already {
        TITLE_FENCE_ALREADY.fetch_add(1, Relaxed);
        return;
    }
    TITLE_FENCE_SETTLE[0].fetch_add(1, Relaxed);
    TITLE_FENCE_SETTLE[1].fetch_add(settle_us, Relaxed);
    note_wait(WaitKind::TitleFence, blocked_us);
}

/// What a pipeline ask found at entry (`pipeline::make::ready`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PipeEntry {
    Ready,
    Refused,
    Miss,
}

/// How a pipeline ask ended.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum PipeOutcome {
    Hit = 0,
    Refused = 1,
    MissSyncGot = 2,
    MissSyncDropped = 3,
    MissAsyncSkip = 4,
    MissRefused = 5,
}

/// The outcome of an ask: what it found, whether it skipped the wait
/// (the background path), and what stands at the end. Pure.
pub(crate) fn classify_pipe(entry: PipeEntry, async_skip: bool, got: bool, refused: bool) -> PipeOutcome {
    match entry {
        PipeEntry::Ready => PipeOutcome::Hit,
        PipeEntry::Refused => PipeOutcome::Refused,
        PipeEntry::Miss if async_skip => PipeOutcome::MissAsyncSkip,
        PipeEntry::Miss if got => PipeOutcome::MissSyncGot,
        PipeEntry::Miss if refused => PipeOutcome::MissRefused,
        PipeEntry::Miss => PipeOutcome::MissSyncDropped,
    }
}

// Asks, then PipeOutcome's classes, then synchronous-wait us / max.
static PIPE: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];

pub(crate) fn note_pipe(outcome: PipeOutcome, sync_us: Option<u64>) {
    if !on() {
        return;
    }
    PIPE[0].fetch_add(1, Relaxed);
    PIPE[1 + outcome as usize].fetch_add(1, Relaxed);
    // The asynchronous skip never waited: its near-zero clock is
    // not synchronous wait time and must not dilute the mean.
    let sync = matches!(outcome, PipeOutcome::MissSyncGot | PipeOutcome::MissSyncDropped | PipeOutcome::MissRefused);
    if let Some(us) = sync_us.filter(|_| sync) {
        PIPE[7].fetch_add(us, Relaxed);
        PIPE[8].fetch_max(us, Relaxed);
    }
}

/// One part of a bind that may repeat what the list already has.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum BindPart {
    Heaps = 0,
    Root = 1,
    Pso = 2,
}

// Binds, then per part: sent, same (sent nothing).
static BIND: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

pub(crate) fn note_bind_call() {
    if on() {
        BIND[0].fetch_add(1, Relaxed);
    }
}

/// `set`: the `Set*` call was sent; else the same bind was already
/// standing and nothing was sent (the redundant bind, avoided).
pub(crate) fn note_bind(part: BindPart, set: bool) {
    if on() {
        BIND[1 + 2 * part as usize + usize::from(!set)].fetch_add(1, Relaxed);
    }
}

/// An owned copy's kind, as the K2 shadow names them.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum OwnedKind {
    Plain = 0,
    Bufobj = 1,
    Fed = 2,
}

// Asks and first holds per kind; bytes asked (bulk holds ask no
// bytes here: their spans are not the hold's to name, so bulk asks
// and bulk first holds stand apart); plain copies created, dropped
// read, dropped unread, and the dropped ones' bytes each way.
static OWNED_ASKS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static OWNED_FIRST: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static OWNED_BYTES_ASKED: AtomicU64 = AtomicU64::new(0);
static OWNED_BULK: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static OWNED_LIFE: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

pub(crate) fn note_owned_ask(kind: OwnedKind, first: bool, bytes: u64) {
    if !on() {
        return;
    }
    OWNED_ASKS[kind as usize].fetch_add(1, Relaxed);
    if first {
        OWNED_FIRST[kind as usize].fetch_add(1, Relaxed);
    }
    OWNED_BYTES_ASKED.fetch_add(bytes, Relaxed);
}

/// The heap pass's bulk hold of plain owned copies: asks, and how
/// many were the list's first hold.
pub(crate) fn note_owned_bulk(asks: u64, first: u64) {
    if !on() {
        return;
    }
    OWNED_BULK[0].fetch_add(asks, Relaxed);
    OWNED_BULK[1].fetch_add(first, Relaxed);
    OWNED_ASKS[OwnedKind::Plain as usize].fetch_add(asks, Relaxed);
    OWNED_FIRST[OwnedKind::Plain as usize].fetch_add(first, Relaxed);
}

/// A plain owned copy was created (`bytes`: its card buffer's size).
pub(crate) fn note_owned_created(bytes: u64) {
    if on() {
        OWNED_LIFE[0].fetch_add(1, Relaxed);
        OWNED_LIFE[5].fetch_add(bytes, Relaxed);
    }
}

/// A plain owned copy was dropped: whether any ask ever read it, and
/// its title-memory length.
pub(crate) fn note_owned_dropped(read: bool, bytes: u64) {
    if !on() {
        return;
    }
    OWNED_LIFE[if read { 1 } else { 2 }].fetch_add(1, Relaxed);
    OWNED_LIFE[if read { 3 } else { 4 }].fetch_add(bytes, Relaxed);
}

fn per_frame(n: u64, frames: u64) -> f64 {
    if frames == 0 { 0.0 } else { n as f64 / frames as f64 }
}

fn share(part: u64, whole: u64) -> f64 {
    if whole == 0 { 0.0 } else { 100.0 * part as f64 / whole as f64 }
}

/// One submission done: every 1,000, the window's line and the
/// counters begun again. Called from the texture drain's submission
/// cadence beside `drain_stats::window_tick`; a no-op with the flag
/// off.
pub(crate) fn window_tick() {
    if !on() {
        return;
    }
    static SUBMISSIONS: AtomicU64 = AtomicU64::new(0);
    static LAST_FRAME: AtomicU64 = AtomicU64::new(0);
    let n = SUBMISSIONS.fetch_add(1, Relaxed) + 1;
    if !n.is_multiple_of(1000) {
        return;
    }
    let frame = crate::frame::current();
    let frames = frame.saturating_sub(LAST_FRAME.swap(frame, Relaxed));
    let waits: [[u64; 5]; WAIT_KINDS] =
        std::array::from_fn(|k| std::array::from_fn(|i| WAITS[k][i].swap(0, Relaxed)));
    let already = TITLE_FENCE_ALREADY.swap(0, Relaxed);
    let settle = [TITLE_FENCE_SETTLE[0].swap(0, Relaxed), TITLE_FENCE_SETTLE[1].swap(0, Relaxed)];
    let pipe: [u64; 9] = std::array::from_fn(|i| PIPE[i].swap(0, Relaxed));
    let bind: [u64; 7] = std::array::from_fn(|i| BIND[i].swap(0, Relaxed));
    let asks: [u64; 3] = std::array::from_fn(|i| OWNED_ASKS[i].swap(0, Relaxed));
    let first: [u64; 3] = std::array::from_fn(|i| OWNED_FIRST[i].swap(0, Relaxed));
    let bytes_asked = OWNED_BYTES_ASKED.swap(0, Relaxed);
    let bulk = [OWNED_BULK[0].swap(0, Relaxed), OWNED_BULK[1].swap(0, Relaxed)];
    let life: [u64; 6] = std::array::from_fn(|i| OWNED_LIFE[i].swap(0, Relaxed));
    let pf = |n: u64| per_frame(n, frames);
    let wait_line: Vec<String> = waits
        .iter()
        .zip(WAIT_NAMES)
        .map(|(w, name)| {
            format!(
                "{name} {:.2}/f {:.3} ms/f max {:.2} ms >1ms {} >16ms {}",
                pf(w[0]),
                pf(w[1]) / 1e3,
                w[2] as f64 / 1e3,
                w[3],
                w[4]
            )
        })
        .collect();
    let same = |part: usize| share(bind[2 + 2 * part], bind[1 + 2 * part] + bind[2 + 2 * part]);
    let dropped = life[1] + life[2];
    tracing::info!(
        "vodka stats (CLANCY_VODKA_STATS), 1000 submissions, {frames} frames{}: \
         waits per frame [{}]; title fence already-reached {:.2}/f, settle {:.3} ms/f over {} blocked; \
         pipeline asks {:.1}/f hit {:.1}% refused {} miss-sync-got {} miss-sync-dropped {} \
         miss-async-skip {} miss-refused {} sync-wait {:.3} ms/f max {:.2} ms; \
         binds {:.1}/f heaps set {} same {:.1}% root set {} same {:.1}% pso set {} same {:.1}%; \
         owned asks {:.1}/f (plain {} bufobj {} fed {}, first {} repeat {}, bulk {} first {}), \
         asked {:.2} MiB/f; plain owned created {} ({:.2} MiB) dropped {} read {} unread {} ({:.1}% of dropped) \
         dropped bytes read {:.2} MiB unread {:.2} MiB",
        if frames == 0 { " (per-frame n/a)" } else { "" },
        wait_line.join("; "),
        pf(already),
        pf(settle[1]) / 1e3,
        settle[0],
        pf(pipe[0]),
        share(pipe[1], pipe[0]),
        pipe[2],
        pipe[3],
        pipe[4],
        pipe[5],
        pipe[6],
        pf(pipe[7]) / 1e3,
        pipe[8] as f64 / 1e3,
        pf(bind[0]),
        bind[1],
        same(0),
        bind[3],
        same(1),
        bind[5],
        same(2),
        pf(asks.iter().sum()),
        asks[0],
        asks[1],
        asks[2],
        first.iter().sum::<u64>(),
        asks.iter().sum::<u64>() - first.iter().sum::<u64>(),
        bulk[0],
        bulk[1],
        pf(bytes_asked) / 1048576.0,
        life[0],
        life[5] as f64 / 1048576.0,
        dropped,
        life[1],
        life[2],
        share(life[2], dropped),
        life[3] as f64 / 1048576.0,
        life[4] as f64 / 1048576.0,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wait_labels_land_in_their_kinds_and_new_ones_in_other() {
        assert_eq!(wait_kind_of("the relay"), WaitKind::Relay);
        assert_eq!(wait_kind_of("a mip level read back"), WaitKind::MipReadback);
        assert_eq!(wait_kind_of("the relay's fetch"), WaitKind::RelayFetch);
        assert_eq!(wait_kind_of("a submission waited for at once"), WaitKind::SubmissionAtOnce);
        assert_eq!(wait_kind_of("something new"), WaitKind::Other);
    }

    #[test]
    fn pipe_outcomes_separate_sync_async_and_refused() {
        use PipeEntry::*;
        use PipeOutcome::*;
        assert_eq!(classify_pipe(Ready, false, true, false), Hit);
        assert_eq!(classify_pipe(PipeEntry::Refused, false, false, true), PipeOutcome::Refused);
        assert_eq!(classify_pipe(Miss, false, true, false), MissSyncGot);
        assert_eq!(classify_pipe(Miss, false, false, false), MissSyncDropped);
        assert_eq!(classify_pipe(Miss, true, false, false), MissAsyncSkip);
        // A skipped miss that a worker finished meanwhile is still
        // the asynchronous path: nobody waited for it.
        assert_eq!(classify_pipe(Miss, true, true, false), MissAsyncSkip);
        assert_eq!(classify_pipe(Miss, false, false, true), MissRefused);
    }

    #[test]
    fn per_frame_and_share_have_no_measured_zero() {
        assert_eq!(per_frame(10, 0), 0.0);
        assert_eq!(per_frame(10, 4), 2.5);
        assert_eq!(share(1, 0), 0.0);
        assert_eq!(share(1, 4), 25.0);
    }
}
