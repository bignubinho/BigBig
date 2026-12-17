//! The submit path's zones in the profiler (builds that are its client,
//! `clancy_tracy::ON`; nothing otherwise): the title's queue calls and
//! present, the frame event wait, the layer's places around a submission
//! ([`enter`]), the stages of a submission one after another inside it
//! ([`submission`], [`to`]), and the waits and host calls inside those
//! ([`within`], [`host`]).
//!
//! A place entered is a zone until its guard goes; a stage is a zone from
//! its [`to`] until the next one or the end of the place it is in. A place
//! entered inside a stage is a zone inside the stage's, its own stages end
//! with it, and the stage goes on after it: zones end in the order they
//! began.
//! A reader of the trace finds the frames by "the title's present".

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use clancy_tracy::Zone;

/// Time a submission's stages in any build (`CLANCY_SUBMIT_TIMES=1`, or
/// `CLANCY_PREP_TIMES=1` which implies it: one flag for the whole
/// preparing picture): each stage's wall time on the submitting thread,
/// summed, said in the log every [`TIMES_EVERY`] submissions as an average
/// a submission. Off, one load of a flag a stage change.
fn timing() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("CLANCY_SUBMIT_TIMES").is_ok_and(|v| v.trim() == "1")
            || crate::perf_flags::prep_times()
    })
}

const PLACES: usize = Place::FrameWait as usize + 1;
const TIMES_EVERY: u64 = 1000;
/// Microseconds summed by stage, and the submissions timed.
static SUMS: [AtomicU64; PLACES] = [const { AtomicU64::new(0) }; PLACES];
static TIMED: AtomicU64 = AtomicU64::new(0);

/// Split line (V4.13, counting only, same flag and cadence
/// as the averages): per stage a histogram on the preparing
/// edges and the maximum, plus the window population
/// (lists, steps by kind where the probe counted them, ask
/// ranges). Averages alone gave the cold preparing tail no
/// owner; this says which stage has the tail and how much
/// work the window carried. Off with the timing flag: the
/// clocks that already exist plus relaxed atomics.

const SPLIT_EDGES: [u64; 11] = [
    500, 1000, 2000, 3000, 4000, 5000, 6500, 8000, 10000, 13000, 16000,
];

static SPLIT_HIST: [[AtomicU64; 12]; PLACES] =
    [const { [const { AtomicU64::new(0) }; 12] }; PLACES];

static SPLIT_MAX: [AtomicU64; PLACES] = [const { AtomicU64::new(0) }; PLACES];

/// Population sums: lists, ask ranges, then steps by kind
/// (the probe's seven), and the maxima of lists/ask ranges.

static POP_SUMS: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];

static POP_MAX: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn split_bucket(us: u64) -> usize {
    SPLIT_EDGES.iter().position(|&e| us < e).unwrap_or(SPLIT_EDGES.len())
}

/// One submission's population, where the host already
/// knows it. No-op with the timing flag off.

pub(crate) fn population(lists: usize, steps: [u64; 7], ask_ranges: usize) {
    if !timing() {
        return;
    }
    POP_SUMS[0].fetch_add(lists as u64, Ordering::Relaxed);
    POP_SUMS[1].fetch_add(ask_ranges as u64, Ordering::Relaxed);
    for (i, v) in steps.into_iter().enumerate() {
        if v != 0 {
            POP_SUMS[2 + i].fetch_add(v, Ordering::Relaxed);
        }
    }
    POP_MAX[0].fetch_max(lists as u64, Ordering::Relaxed);
    POP_MAX[1].fetch_max(ask_ranges as u64, Ordering::Relaxed);
}


/// The stage being timed on this thread and when it began.
fn add(place: Place, since: Instant) {
    let us = since.elapsed().as_micros() as u64;
    SUMS[place as usize].fetch_add(us, Ordering::Relaxed);
    SPLIT_HIST[place as usize][split_bucket(us)].fetch_add(1, Ordering::Relaxed);
    SPLIT_MAX[place as usize].fetch_max(us, Ordering::Relaxed);
}

/// One submission timed: every [`TIMES_EVERY`], the averages said and the sums begun again.
fn submission_timed() {
    let n = TIMED.fetch_add(1, Ordering::Relaxed) + 1;
    if !n.is_multiple_of(TIMES_EVERY) {
        return;
    }
    let sums: Vec<u64> = SUMS.iter().map(|s| s.swap(0, Ordering::Relaxed)).collect();
    let all: u64 = sums.iter().sum();
    let mut by: Vec<(usize, u64)> = sums.iter().copied().enumerate().filter(|&(_, us)| us > 0).collect();
    by.sort_by_key(|&(_, us)| std::cmp::Reverse(us));
    let parts = by
        .iter()
        .map(|&(i, us)| format!("{} {:.0} us", NAMES[i], us as f64 / TIMES_EVERY as f64))
        .collect::<Vec<_>>()
        .join(", ");
    tracing::info!(
        "submission stages (CLANCY_SUBMIT_TIMES), average of {TIMES_EVERY} submissions: {:.0} us in all; {parts}",
        all as f64 / TIMES_EVERY as f64
    );
    // The split line: histogram, maximum and population for
    // the same window, stages in the averages' order.
    let stages: Vec<(&str, f64, u64, [u64; 12])> = by
        .iter()
        .map(|&(i, us)| {
            (
                NAMES[i],
                us as f64 / TIMES_EVERY as f64,
                SPLIT_MAX[i].swap(0, Ordering::Relaxed),
                std::array::from_fn(|b| SPLIT_HIST[i][b].swap(0, Ordering::Relaxed)),
            )
        })
        .collect();
    // Stages with no time this window still reset, so a
    // later window never inherits their counts.
    for i in 0..PLACES {
        if !by.iter().any(|&(j, _)| j == i) {
            SPLIT_MAX[i].swap(0, Ordering::Relaxed);
            for b in 0..12 {
                SPLIT_HIST[i][b].swap(0, Ordering::Relaxed);
            }
        }
    }
    let pop_sums: [u64; 9] = std::array::from_fn(|i| POP_SUMS[i].swap(0, Ordering::Relaxed));
    let pop_max: [u64; 2] = std::array::from_fn(|i| POP_MAX[i].swap(0, Ordering::Relaxed));
    tracing::info!("{}", split_line(TIMES_EVERY, &stages, &pop_sums, &pop_max));
}

/// The `submit_split v1` line, pure: per stage average,
/// maximum and histogram (edges [`SPLIT_EDGES`]), then the
/// window population a submission.
fn split_line(
    window: u64,
    stages: &[(&str, f64, u64, [u64; 12])],
    pop_sums: &[u64; 9],
    pop_max: &[u64; 2],
) -> String {
    let n = window.max(1) as f64;
    let parts = stages
        .iter()
        .map(|(name, avg, max, hist)| {
            let hist = hist.iter().map(u64::to_string).collect::<Vec<_>>().join(",");
            format!("{name} avg={avg:.0} max={max} hist={hist}")
        })
        .collect::<Vec<_>>()
        .join("; ");
    let steps = pop_sums[2..]
        .iter()
        .map(|v| format!("{:.1}", *v as f64 / n))
        .collect::<Vec<_>>()
        .join("/");
    format!(
        "submit_split v1 window={window} lists={:.1} lists_max={} ask_ranges={:.1} \
         ask_max={} steps={steps}; {parts}",
        pop_sums[0] as f64 / n,
        pop_max[0],
        pop_sums[1] as f64 / n,
        pop_max[1],
    )
}

/// The stages' names for the timing line, by `Place as usize`.
const NAMES: [&str; PLACES] = [
    "lock", "plan", "late_blocked", "sweep", "make_waiting", "write-watch asking", "steps", "preludes",
    "flushes", "snapshots", "pieces_send", "texture_send", "small_send", "card_before", "execute",
    "after the send", "waited-for", "queue", "join", "most", "land", "release", "present", "signal",
    "wait", "frame wait",
];

/// A place or stage that has a zone.
#[derive(Clone, Copy)]
pub(crate) enum Place {
    // `Host::submit`, stage by stage.
    /// Waiting for the submission lock.
    Lock,
    /// `plan_card_order`.
    Plan,
    /// `late_blocked` and the settle or wait it asks for.
    Blocked,
    /// The sweep, with the settle made for it.
    Sweep,
    /// `make_waiting`, `shadow::preparing`.
    Begin,
    /// The one write-watch asking, its rechecks and the settles they ask for.
    AskOnce,
    /// `run_deferred` of each list (with its planned fills' wait).
    Steps,
    /// `prelude` of each list.
    Preludes,
    /// `Batch::flush`.
    Flush,
    /// `ask_once_end`, `take_snapshots`, the settle for card results.
    Snapshots,
    PiecesSend,
    TextureSend,
    SmallSend,
    CardBefore,
    /// The host's `ExecuteCommandLists` of the lists, its `Signal`, the
    /// card clock's signal.
    Execute,
    /// After the send: the ranges the flight declares, until the return.
    After,
    /// A submission that is waited for: from its execute to the return.
    Sync,
    // Outside `Host::submit`.
    /// The title's `ExecuteCommandLists`, outside what is below.
    Queue,
    /// `execute_late` around its submission: joining the line of flights.
    Join,
    /// `execute_late` after the join: the settle or wait it asks for
    /// (fewer than 256 lists in the air; bottom-of-pipe writes).
    Most,
    /// `land`: landed flights' lists reset and kept.
    Land,
    /// `queue::release_held`, outside the submissions it makes.
    Release,
    /// The title's present, outside the above.
    Present,
    /// The title's queue `Signal`.
    Signal,
    /// The title's queue `Wait`.
    Wait,
    /// The frame event wait (`frame::wait`, sleeping to the tick).
    FrameWait,
}

/// A wait or host call inside a place ([`within`]).
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// Waiting for flights to land, or for the card.
    Landings,
    /// Waiting for the submission lock outside a submission.
    Lock,
    /// A host call of the layer's own: list resets and closes,
    /// `ExecuteCommandLists`, `UpdateTileMappings`, signals.
    Host,
}

thread_local! {
    /// The zone of the stage this thread is in.
    static STAGE: RefCell<Option<Zone>> = const { RefCell::new(None) };
    /// With [`timing`]: the stage of the submission this thread is in, and since when.
    static TIMED_STAGE: Cell<Option<(Place, Instant)>> = const { Cell::new(None) };
}

fn of(place: Place) -> Zone {
    use clancy_tracy::location as at;
    if !clancy_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match place {
        Place::Lock => at!("submit: the submission lock"),
        Place::Plan => at!("submit: plan_card_order"),
        Place::Blocked => at!("submit: late_blocked"),
        Place::Sweep => at!("submit: sweep"),
        Place::Begin => at!("submit: make_waiting"),
        Place::AskOnce => at!("submit: the write-watch asking"),
        Place::Steps => at!("submit: steps (copies, refreshes, fills)"),
        Place::Preludes => at!("submit: preludes"),
        Place::Flush => at!("submit: flushes"),
        Place::Snapshots => at!("submit: snapshots"),
        Place::PiecesSend => at!("submit: pieces_send"),
        Place::TextureSend => at!("submit: texture_send"),
        Place::SmallSend => at!("submit: small_send"),
        Place::CardBefore => at!("submit: card_before"),
        Place::Execute => at!("submit: execute and signal"),
        Place::After => at!("submit: after the send"),
        Place::Sync => at!("submit: waited-for submission"),
        Place::Queue => at!("the title's ExecuteCommandLists"),
        Place::Join => at!("execute_late: join the line"),
        Place::Most => at!("execute_late: the wait under 256 lists"),
        Place::Land => at!("land: lists reset"),
        Place::Release => at!("release_held"),
        Place::Present => at!("the title's present"),
        Place::Signal => at!("the title's queue Signal"),
        Place::Wait => at!("the title's queue Wait"),
        Place::FrameWait => at!("frame event wait"),
    })
}

/// A place's zone and the stage it interrupts, until the guard goes.
#[must_use]
pub(crate) struct Opened {
    zone: Option<Zone>,
    outer: Option<Zone>,
    /// A submission whose stages are timed ([`timing`]).
    timed: bool,
    /// A submission ([`submission`]), whose drop ends the hitch stage
    /// timing; a nested place ([`enter`]) must not truncate the outer
    /// submission's stage attribution.
    submission: bool,
}

/// In `place` until the guard goes.
pub(crate) fn enter(place: Place) -> Opened {
    if !clancy_tracy::ON {
        return Opened { zone: None, outer: None, timed: false, submission: false };
    }
    let zone = of(place);
    let outer = STAGE.with(|s| s.take());
    Opened { zone: Some(zone), outer, timed: false, submission: false }
}

/// `Host::submit` until the guard goes: its first stage is the lock.
pub(crate) fn submission() -> Opened {
    crate::hitch::stage(Place::Lock as usize);
    let timed = timing();
    if timed {
        TIMED_STAGE.with(|t| t.set(Some((Place::Lock, Instant::now()))));
    }
    if !clancy_tracy::ON {
        return Opened { zone: None, outer: None, timed, submission: true };
    }
    let zone = clancy_tracy::zone!("submission");
    let outer = STAGE.with(|s| s.replace(Some(of(Place::Lock))));
    Opened { zone: Some(zone), outer, timed, submission: true }
}

impl Drop for Opened {
    fn drop(&mut self) {
        if self.submission {
            crate::hitch::stage_end();
        }
        if self.timed {
            if let Some((place, since)) = TIMED_STAGE.with(|t| t.take()) {
                add(place, since);
            }
            submission_timed();
        }
        if !clancy_tracy::ON {
            return;
        }
        // Its last stage, then itself, then the stage it interrupted
        // goes on: zones end in the order they began.
        let _ = STAGE.with(|s| s.take());
        let _ = self.zone.take();
        let outer = self.outer.take();
        STAGE.with(|s| *s.borrow_mut() = outer);
    }
}

/// The next stage of a submission (or the next part of a place).
pub(crate) fn to(place: Place) {
    crate::hitch::stage(place as usize);
    if timing() {
        TIMED_STAGE.with(|t| {
            if let Some((was, since)) = t.get() {
                add(was, since);
                t.set(Some((place, Instant::now())));
            }
        });
    }
    if !clancy_tracy::ON {
        return;
    }
    let _ = STAGE.with(|s| s.take());
    let next = of(place);
    STAGE.with(|s| *s.borrow_mut() = Some(next));
}

/// A wait or host call, a zone until it goes.
pub(crate) fn within(kind: Kind) -> Zone {
    use clancy_tracy::location as at;
    if !clancy_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match kind {
        Kind::Landings => at!("wait: landings or the card"),
        Kind::Lock => at!("wait: the submission lock"),
        Kind::Host => at!("host call"),
    })
}

/// `f`, a host call of the layer's own ([`Kind::Host`]).
pub(crate) fn host<R>(f: impl FnOnce() -> R) -> R {
    let _host = within(Kind::Host);
    f()
}

#[cfg(test)]
mod split_tests {
    use super::*;

    #[test]
    fn split_buckets_are_first_edge_above() {
        assert_eq!(split_bucket(0), 0);
        assert_eq!(split_bucket(499), 0);
        assert_eq!(split_bucket(500), 1);
        assert_eq!(split_bucket(15_999), 10);
        assert_eq!(split_bucket(16_000), 11);
        assert_eq!(split_bucket(u64::MAX), 11);
    }

    #[test]
    fn split_line_names_stages_histogram_and_population() {
        let mut hist = [0u64; 12];
        hist[0] = 900;
        hist[11] = 100;
        let stages = [("steps", 1200.0, 20_000, hist), ("flushes", 300.0, 900, [0; 12])];
        let pop = [2000, 5000, 1000, 2000, 0, 0, 0, 0, 0];
        let line = split_line(1000, &stages, &pop, &[4, 9]);
        assert!(line.starts_with("submit_split v1 window=1000 "), "{line}");
        assert!(line.contains("lists=2.0 lists_max=4"), "{line}");
        assert!(line.contains("ask_ranges=5.0 ask_max=9"), "{line}");
        assert!(line.contains("steps=1.0/2.0/0.0"), "{line}");
        assert!(line.contains("steps avg=1200 max=20000 hist=900,0"), "{line}");
        // Histogram counts sum to the window for a stage
        // seen every submission.
        assert_eq!(hist.iter().sum::<u64>(), 1000);
    }
}
