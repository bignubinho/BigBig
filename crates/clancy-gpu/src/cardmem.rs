//! The card's memory as one budget for the whole layer: what the system
//! allows, what the layer aims to stay under, and what each pool may be
//! asked to give up for it.
//!
//! The system accounts a budget of the card's own memory to the process and
//! does not refuse what goes past it: it moves the excess to the PC's
//! memory, the card then reads it from there, and frames take seconds until
//! the device is removed (two release runs on a card with a budget of
//! 7.1 GB, as a Series S: 11.8 and 13.6 GB in use at the removal). Nothing
//! of the title's sizes itself by the host's card (its budgets are constants
//! by console), so the bound is the layer's to keep. `crate::hostmem` is
//! the account of what each pool holds; this module is what is done with it.
//!
//! **The figures.** The system's budget and use ([`figures`]) are asked once
//! a frame and held: every reader in a frame goes by the same figures, and
//! a copy made on a title thread costs no call into the system. The launch
//! may name a lower budget (`clancy run --card-budget`, [`ask`]): for a
//! card other programs share, and for a run on a large card that is to
//! behave as a small one.
//!
//! **The target** is the budget less a margin ([`Figures::target`]): the
//! system's budget moves by hundreds of MB while a title runs, and what no
//! pool names (the runtime's and the driver's own) grows with it. The layer
//! aims to keep the use at or under the target.
//!
//! **The classes.** A pool is of one class ([`Class`]), which says what is
//! done with it when the use nears the target, in this order:
//! - a cache is dropped (the kept mip textures, `crate::mips` `Store::trim`;
//!   free space of the layer's heaps);
//! - what can be placed in the PC's memory instead is placed there
//!   ([`may_place`], asked when a copy is made);
//! - the title's own demand is left to the title, which bounds it by its
//!   stream budget: that budget stepped down while the world ran had the
//!   title retry refused loads tens of thousands of times a frame and shed
//!   slowly, so nothing here moves it; the player can ask for coarser
//!   streamed textures (the texture detail, [`ask_texture_drop`]), which the
//!   title then streams by its own level choice;
//! - the rest is required and is never refused.
//!
//! What was given up is counted in every build and said with the account's
//! line ([`line`]).

use std::sync::{Mutex, OnceLock};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use crate::hostmem::Pool;

/// What may be done with a pool's memory when the use nears the target
/// (module comment), in the order it is done.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(usize)]
pub(crate) enum Class {
    /// Held to save work, made again from what the title or the layer still
    /// has: dropped first.
    Cache = 0,
    /// On the card for speed, with a variant in the PC's memory.
    Placeable,
    /// What the title streams, bounded by its own stream budget.
    TitleDemand,
    /// What the title's frame cannot do without.
    Required,
}

/// Every class, in [`Class`]'s order, with its name in the line.
pub(crate) const CLASSES: [(Class, &str); 4] = [
    (Class::Cache, "cache"),
    (Class::Placeable, "placeable"),
    (Class::TitleDemand, "the title's streaming"),
    (Class::Required, "required"),
];

/// The class of `pool`'s memory on the card. The streamed textures are two
/// classes in one pool: the kept ones are a cache, counted apart by the
/// caller (`crate::mips::kept_bytes`).
pub(crate) fn class(pool: Pool) -> Class {
    match pool {
        Pool::Streamed | Pool::Geometry => Class::TitleDemand,
        Pool::Copies | Pool::Bind => Class::Placeable,
        Pool::Textures
        | Pool::FedHeap
        | Pool::RayTracing
        | Pool::FrameGen
        | Pool::Sharpen
        | Pool::Upload
        | Pool::ReadBack
        | Pool::Diagnostics
        | Pool::AliasPool => Class::Required,
    }
}

/// The budget the launch asked for, in bytes; 0: the system's.
static ASKED: AtomicU64 = AtomicU64::new(0);

/// The launch names a budget of the card's memory (`clancy run
/// --card-budget`), in bytes: it takes the place of the system's where it
/// is lower. Call before the title runs.
pub fn ask(budget: Option<u64>) {
    ASKED.store(budget.unwrap_or(0), Relaxed);
    if let Some(b) = budget {
        tracing::info!("card memory: budget {} MB (--card-budget); the lower of it and the system's holds", b >> 20);
    }
}

/// The budget the launch named ([`ask`]), in bytes; 0 for none.
pub(crate) fn asked() -> u64 {
    ASKED.load(Relaxed)
}

/// The card's memory as the layer goes by it, in bytes.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Figures {
    /// The budget: the system's, or the launch's where that is lower.
    pub(crate) budget: u64,
    /// The system's own budget.
    pub(crate) system: u64,
    /// The card's own memory in use, by the system's count.
    pub(crate) used: u64,
    /// The PC's memory shared with the card in use: where what does
    /// not fit on the card spills (MEM-01).
    pub(crate) shared: u64,
}

/// V3.5 (MEM-01) VRAM pressure zone: 0 green (<85% of budget),
/// 1 yellow (85-92%), 2 orange (92-97%), 3 red (>97%).
/// V3.6 (Neon P1): spill to shared memory past 512 MB only counts
/// as red when local use is also at least 90% of budget. On
/// Windows 11 the normal non-local upload/staging footprint alone
/// is 525-1,286 MB, so the old rule sat in zone 3 permanently --
/// even in the menu with 12 GB free -- and an enforce governor
/// would have shed kept textures for nothing.
/// Pure, so the thresholds are unit-tested, not tuned by feel.
pub(crate) fn pressure_zone(used: u64, budget: u64, shared: u64) -> u8 {
    if budget == 0 {
        return 0;
    }
    let pct = used.saturating_mul(100) / budget;
    if shared > 512 << 20 && pct >= 90 {
        return 3;
    }
    match pct {
        0..=84 => 0,
        85..=91 => 1,
        92..=96 => 2,
        _ => 3,
    }
}

// ---------------------------------------------------------------------------
// V4.22 pressure governor (`CLANCY_PRESSURE_GOVERNOR=shadow|enforce`):
// one pure decision over the pressure actuators that used to each
// read pressure their own way (kept governor, pressure trim, shadow
// idle, upload-heap trim). The plan is computed at the kept trim
// look (`crate::mips`), published in atomics, and read by the 1 s
// sweeps. Shadow: computed and logged, zero new shed. Enforce:
// level 1 only (upload/shadow idle follow the plan); kept shed at
// levels 2-3 is planned with the old governor's exact numbers but
// not acted on yet, and the old governor is held to shadow while
// this enforces, so shed never doubles. Off: nothing here runs.

/// What one pressure look feeds the plan. All of it already
/// measured elsewhere; pinned bytes never count as promised shed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PlanInputs {
    pub(crate) zone: u8,
    pub(crate) streak: u32,
    pub(crate) kept: u64,
    pub(crate) limit: u64,
    pub(crate) pinned: u64,
    pub(crate) releasable: u64,
    pub(crate) upload_idle: u64,
    pub(crate) shadow_held: u64,
    pub(crate) pager_streak: u64,
    pub(crate) prev_level: u8,
    pub(crate) low_streak: u32,
    pub(crate) frames_since_shed: u64,
}

/// The plan for one look: level 0-3, the window's total shed
/// budget and its split in reread-cost order (upload idle first,
/// shadow idle second, kept releasable last), the pinned bytes
/// left out of the promise, and the exit-hysteresis streak.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PressurePlan {
    pub(crate) level: u8,
    pub(crate) budget: u64,
    pub(crate) upload: u64,
    pub(crate) shadow: u64,
    pub(crate) kept_shed: u64,
    pub(crate) pinned_skipped: u64,
    pub(crate) low_streak: u32,
}

/// The level a look asks for before hysteresis: level 1 in the
/// orange zone held two looks (upload/shadow only), level 2 in
/// the red zone or orange with the pager refusing in a streak,
/// level 3 in a persistent red zone. Pure.
fn plan_desired(zone: u8, streak: u32, pager_streak: u64) -> u8 {
    if streak < 2 {
        return 0;
    }
    match zone {
        3 if streak >= 6 => 3,
        3 => 2,
        2 if pager_streak >= 8 => 2,
        2 => 1,
        _ => 0,
    }
}

/// One look's plan. Pure, unit-tested: levels, budget, order,
/// pinned out, the old governor's kept numbers at levels 2-3
/// (75% of the limit, 128 MiB a look; 50%, 256 MiB), slow exit
/// (five looks at zone <= 1 step down one level), and the global
/// cooldown (30 frames after a planned shed the amounts are
/// zero, so the actuators cannot all fire together).
pub(crate) fn pressure_plan(i: PlanInputs) -> PressurePlan {
    let desired = plan_desired(i.zone, i.streak, i.pager_streak);
    let (level, low_streak) = if desired >= i.prev_level {
        (desired, 0)
    } else if i.zone <= 1 {
        let low = i.low_streak + 1;
        if low >= 5 {
            (i.prev_level.saturating_sub(1).max(desired), 0)
        } else {
            (i.prev_level, low)
        }
    } else {
        (i.prev_level, 0)
    };
    let mut plan = PressurePlan {
        level,
        budget: 0,
        upload: 0,
        shadow: 0,
        kept_shed: 0,
        pinned_skipped: 0,
        low_streak,
    };
    if level == 0 || i.frames_since_shed < 30 {
        return plan;
    }
    plan.budget = match level {
        1 => 256 << 20,
        2 => 384 << 20,
        _ => 512 << 20,
    };
    let mut left = plan.budget;
    plan.upload = i.upload_idle.min(left);
    left -= plan.upload;
    plan.shadow = i.shadow_held.min(left);
    left -= plan.shadow;
    if level >= 2 && i.limit > 0 {
        let (target, cap) = if level == 2 {
            (i.limit / 4 * 3, 128 << 20)
        } else {
            (i.limit / 2, 256 << 20)
        };
        let want = i.kept.saturating_sub(target).min(cap);
        plan.kept_shed = want.min(i.releasable).min(left);
        plan.pinned_skipped = i.pinned.min(want.saturating_sub(plan.kept_shed));
    }
    plan
}

/// The published plan: mode, level, budget, upload, shadow,
/// kept, pinned skipped (bytes). Read by the sweeps and the
/// `queue ram v1` line; written at the trim look.
static PLAN: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
/// Plan state across looks: zone streak, level, low streak,
/// frame of the last planned shed.
static PLAN_STATE: Mutex<[u64; 4]> = Mutex::new([0; 4]);

/// One pressure look at the trim: updates the streak, computes
/// and publishes the plan, and returns the level transition
/// `(from, to)` where it changed. Nothing with the mode off
/// (the caller gates); shadow plans shed nothing new.
#[allow(clippy::too_many_arguments)]
pub(crate) fn pressure_look(
    zone: u8,
    kept: u64,
    limit: u64,
    pinned: u64,
    releasable: u64,
    upload_idle: u64,
    shadow_held: u64,
    pager_streak: u64,
    frame: u64,
) -> Option<(u8, u8)> {
    let mode = crate::perf_flags::pressure_governor();
    if mode == 0 {
        return None;
    }
    let mut state = PLAN_STATE.lock().unwrap_or_else(|e| e.into_inner());
    state[0] = if zone >= 2 { state[0] + 1 } else { 0 };
    let plan = pressure_plan(PlanInputs {
        zone,
        streak: state[0] as u32,
        kept,
        limit,
        pinned,
        releasable,
        upload_idle,
        shadow_held,
        pager_streak,
        prev_level: state[1] as u8,
        low_streak: state[2] as u32,
        frames_since_shed: frame.saturating_sub(state[3]),
    });
    let from = state[1] as u8;
    state[1] = u64::from(plan.level);
    state[2] = u64::from(plan.low_streak);
    if plan.budget > 0 && (plan.upload + plan.shadow + plan.kept_shed) > 0 {
        state[3] = frame;
    }
    drop(state);
    for (at, v) in [
        u64::from(mode),
        u64::from(plan.level),
        plan.budget,
        plan.upload,
        plan.shadow,
        plan.kept_shed,
        plan.pinned_skipped,
    ]
    .into_iter()
    .enumerate()
    {
        PLAN[at].store(v, Relaxed);
    }
    (from != plan.level).then_some((from, plan.level))
}

/// The published plan for the counter line: mode, level, and
/// budget/upload/shadow/kept/pinned-skipped bytes.
pub(crate) fn plan_fields() -> [u64; 7] {
    PLAN.each_ref().map(|c| c.load(Relaxed))
}

/// Whether the plan enforces at level 1 or past it: the only
/// acting form for now (upload/shadow idle follow the plan).
pub(crate) fn plan_enforce_level1() -> bool {
    PLAN[0].load(Relaxed) == 2 && PLAN[1].load(Relaxed) >= 1
}

#[cfg(test)]
mod pressure_plan_tests {
    use super::{PlanInputs, pressure_plan};

    fn inputs(zone: u8, streak: u32) -> PlanInputs {
        PlanInputs {
            zone,
            streak,
            kept: 2048 << 20,
            limit: 2048 << 20,
            pinned: 0,
            releasable: 2048 << 20,
            upload_idle: 64 << 20,
            shadow_held: 64 << 20,
            pager_streak: 0,
            prev_level: 0,
            low_streak: 0,
            frames_since_shed: 100,
        }
    }

    #[test]
    fn levels_need_zone_and_streak() {
        assert_eq!(pressure_plan(inputs(1, 9)).level, 0);
        assert_eq!(pressure_plan(inputs(2, 1)).level, 0);
        assert_eq!(pressure_plan(inputs(2, 2)).level, 1);
        assert_eq!(pressure_plan(inputs(3, 2)).level, 2);
        assert_eq!(pressure_plan(inputs(3, 6)).level, 3);
        let mut i = inputs(2, 2);
        i.pager_streak = 8;
        assert_eq!(pressure_plan(i).level, 2);
    }

    #[test]
    fn order_is_upload_shadow_kept_and_pinned_is_out() {
        // Level 1 never touches kept.
        let p = pressure_plan(inputs(2, 2));
        assert_eq!((p.upload, p.shadow, p.kept_shed), (64 << 20, 64 << 20, 0));
        // Level 2: the old governor's numbers (75% of 2048,
        // 128 MiB cap), releasable only.
        let mut i = inputs(3, 2);
        i.releasable = 32 << 20;
        i.pinned = 512 << 20;
        let p = pressure_plan(i);
        assert_eq!(p.kept_shed, 32 << 20);
        assert_eq!(p.pinned_skipped, 96 << 20);
        // Level 3 cap is 256 MiB toward 50%.
        let p = pressure_plan(inputs(3, 6));
        assert_eq!(p.kept_shed, 256 << 20);
        // Budget bounds the whole window.
        let mut i = inputs(3, 6);
        i.upload_idle = 1 << 30;
        i.shadow_held = 1 << 30;
        let p = pressure_plan(i);
        assert!(p.upload + p.shadow + p.kept_shed <= p.budget);
        assert_eq!(p.kept_shed, 0, "upload/shadow spent the budget first");
    }

    #[test]
    fn exit_is_slow_and_cooldown_zeroes_amounts() {
        let mut i = inputs(1, 0);
        i.prev_level = 2;
        for low in 0..4 {
            i.low_streak = low;
            assert_eq!(pressure_plan(i).level, 2);
        }
        i.low_streak = 4;
        assert_eq!(pressure_plan(i).level, 1);
        let mut i = inputs(3, 6);
        i.frames_since_shed = 29;
        let p = pressure_plan(i);
        assert_eq!(p.level, 3);
        assert_eq!((p.budget, p.upload, p.shadow, p.kept_shed), (0, 0, 0, 0));
    }
}

// ---------------------------------------------------------------------------
// The minute's streaming figures (`CLANCY_STREAM_LOG=1`, opt-in, off by
// default): the session watch's minute line (`crate::sessionwatch`) ends
// with them, so one line tells whether textures wait for the pool's
// budget, for card-memory pressure or for storage. Adapted from Clancy
// 1.9.2 (784fefa) to this tree's counters: refusals split budget/room
// (`crate::pager`), pressure as this tree's zone ([`pressure_zone`],
// 0..=3, not upstream's level), no elastic budget range. Off, nothing
// here is counted and no clock is kept for it: the callers gate on
// [`stream_log`] first, so the default log and cost are unchanged. The
// refusals' own INFO line and the admission line stay as they are; this
// adds no line of its own, only the end of the minute's.

/// Whether the minute's streaming figures are on (`CLANCY_STREAM_LOG=1`),
/// read once. A typo reads as off (the switch parser's flag rule).
pub fn stream_log() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| clancy_core::switch::flag("CLANCY_STREAM_LOG", false))
}

/// V4.35 stage 0 of the stream-pool-calm question (Clancy 1.9.9
/// item 51b, idea only): the title's own stream-pressure state,
/// sampled in release on the same minute line. Until now
/// `g_mem_stream_starved`/`g_mem_stream_pressure`/
/// `g_mem_stream_pressure_reserve` were read only by the
/// diagnostics build (`texevents::mips`), so no playing session
/// could say whether pressure stays high after a memory peak --
/// the number that decides whether a calm exists at all. This
/// only reads three title globals once a frame while
/// [`stream_log`] is on; nothing is written, no behaviour changes.
/// Addresses are registered before the title runs
/// (`stream_title_hooked`, from the same hash table the
/// diagnostics counts use); without them the line says so.
static STREAM_TITLE: OnceLock<(usize, usize, usize)> = OnceLock::new();
/// Sampled frames, of them starved, of them under pressure, and
/// the reserve last read (bytes).
static STREAM_SAMPLE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// The sample totals at the last minute's line.
static STREAM_SEEN: Mutex<[u64; 3]> = Mutex::new([0; 3]);

/// The title's stream-pressure globals are at these absolute
/// addresses (`starved`/`pressure` bytes, `reserve` u64 bytes).
pub fn stream_title_hooked(starved: usize, pressure: usize, reserve: usize) {
    let _ = STREAM_TITLE.set((starved, pressure, reserve));
}

/// Once a frame while [`stream_log`] is on (the texture events'
/// first drain of the frame): sample the title's bytes. Off or
/// unregistered, nothing is read.
pub(crate) fn stream_sample_frame() {
    let Some(&(starved, pressure, reserve)) = STREAM_TITLE.get() else {
        return;
    };
    // SAFETY: the title's globals, registered from the table for
    // this exact image before the title ran.
    let (starved, pressure, reserve) = unsafe {
        (
            std::ptr::read_volatile(starved as *const u8),
            std::ptr::read_volatile(pressure as *const u8),
            std::ptr::read_volatile(reserve as *const u64),
        )
    };
    STREAM_SAMPLE[0].fetch_add(1, Relaxed);
    STREAM_SAMPLE[1].fetch_add(u64::from(starved != 0), Relaxed);
    STREAM_SAMPLE[2].fetch_add(u64::from(pressure != 0), Relaxed);
    STREAM_SAMPLE[3].store(reserve, Relaxed);
}

/// The minute's title-pressure sample: (sampled frames, starved
/// frames, pressure frames, reserve bytes last read); `None`
/// where the addresses were never registered for this build.
fn stream_title_minute() -> Option<(u64, u64, u64, u64)> {
    STREAM_TITLE.get()?;
    let now = [
        STREAM_SAMPLE[0].load(Relaxed),
        STREAM_SAMPLE[1].load(Relaxed),
        STREAM_SAMPLE[2].load(Relaxed),
    ];
    let mut seen = STREAM_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let d = [
        now[0].saturating_sub(seen[0]),
        now[1].saturating_sub(seen[1]),
        now[2].saturating_sub(seen[2]),
    ];
    *seen = now;
    Some((d[0], d[1], d[2], STREAM_SAMPLE[3].load(Relaxed)))
}

/// DirectStorage requests done since the start, of them failed, the
/// nanoseconds from Submit to done of the timed ones, and how many were
/// timed ([`storage_request_done`]).
static STORAGE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// The title's texture upgrades a frame as its settings block holds it,
/// and whether it is the player's choice (bit 32); [`UPGRADES_UNREAD`]
/// before the first apply the gate let through.
static UPGRADES: AtomicU64 = AtomicU64::new(UPGRADES_UNREAD);
const UPGRADES_UNREAD: u64 = u64::MAX;
/// The totals at the last minute's line: refused for budget, for room,
/// storage done, failed, ns, timed.
static MINUTE_SEEN: Mutex<[u64; 6]> = Mutex::new([0; 6]);

/// A DirectStorage request ended, `ok` or not, `latency` after its
/// Submit where a stamp was kept (`clancy_hle` dstorage, on the worker
/// that publishes its completion; only called with [`stream_log`] on).
pub fn storage_request_done(latency: Option<Duration>, ok: bool) {
    STORAGE[0].fetch_add(1, Relaxed);
    if !ok {
        STORAGE[1].fetch_add(1, Relaxed);
    }
    if let Some(latency) = latency {
        STORAGE[2].fetch_add(
            u64::try_from(latency.as_nanos()).unwrap_or(u64::MAX),
            Relaxed,
        );
        STORAGE[3].fetch_add(1, Relaxed);
    }
}

/// The title's texture upgrades a frame as its settings apply puts it in
/// the block (`clancy_hle` settings; only called with [`stream_log`]
/// on): `value`, the player's choice where `asked`, else the title's own.
pub fn texture_upgrades_setting(value: u32, asked: bool) {
    UPGRADES.store(u64::from(value) | (u64::from(asked) << 32), Relaxed);
}

/// One minute of streaming, for its line ([`StreamMinute::text`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct StreamMinute {
    pub(crate) pool: Option<crate::pager::PoolMinute>,
    /// Hand-outs refused in the minute, for the budget and for room.
    pub(crate) refused: [u64; 2],
    /// This tree's card-memory pressure zone ([`pressure_zone`], 0..=3);
    /// `None` where the system reports no figures.
    pub(crate) zone: Option<u8>,
    /// DirectStorage requests done in the minute, failed of them, and
    /// their mean time from Submit to done in ms (timed ones).
    pub(crate) storage: [u64; 2],
    pub(crate) storage_ms: f64,
    /// The texture upgrades a frame, and whether the player chose it.
    pub(crate) upgrades: Option<(u32, bool)>,
    /// The title's stream pressure this minute (V4.35 stage 0):
    /// sampled frames, starved frames, pressure frames, reserve
    /// bytes last read; `None` where unregistered for this build.
    pub(crate) title: Option<(u64, u64, u64, u64)>,
}

impl StreamMinute {
    pub(crate) fn text(&self) -> String {
        let mb = |b: u64| b >> 20;
        let pool = self.pool.map_or_else(
            || "pool not open".to_owned(),
            |p| format!("pool {} of {} MB ({})", mb(p.used), mb(p.budget), p.from),
        );
        let zone = self
            .zone
            .map_or_else(|| "n/a (no card figures)".to_owned(), |z| format!("{z} of 3"));
        let failed = if self.storage[1] > 0 {
            format!(" ({} failed)", self.storage[1])
        } else {
            String::new()
        };
        let upgrades = match self.upgrades {
            None => "not read".to_owned(),
            Some((v, true)) => format!("{v} (asked)"),
            Some((v, false)) => format!("{v} (the title's)"),
        };
        let title = match self.title {
            None => "title pressure not registered for this build".to_owned(),
            Some((frames, starved, pressure, reserve)) => format!(
                "title starved {starved} of {frames} sampled frames, pressure {pressure} \
                 frames, reserve {} MB",
                mb(reserve)
            ),
        };
        format!(
            "streaming: {pool}, {} refused this minute ({} for the budget, {} for room), \
             pressure zone {zone}, DirectStorage {} requests done{failed} at {:.1} ms mean \
             from submit, texture upgrades a frame {upgrades}, {title}",
            self.refused[0].saturating_add(self.refused[1]),
            self.refused[0],
            self.refused[1],
            self.storage[0],
            self.storage_ms
        )
    }
}

/// The minute since the last call, for the session watch's minute line.
/// Only called with [`stream_log`] on; the first call counts from the
/// start of the run.
pub(crate) fn stream_minute() -> String {
    let pool = crate::pager::pool_minute();
    let now = [
        pool.map_or(0, |p| p.refused_budget),
        pool.map_or(0, |p| p.refused_room),
        STORAGE[0].load(Relaxed),
        STORAGE[1].load(Relaxed),
        STORAGE[2].load(Relaxed),
        STORAGE[3].load(Relaxed),
    ];
    let mut seen = MINUTE_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    let d: Vec<u64> = now
        .iter()
        .zip(seen.iter())
        .map(|(n, s)| n.saturating_sub(*s))
        .collect();
    *seen = now;
    drop(seen);
    let upgrades = UPGRADES.load(Relaxed);
    StreamMinute {
        pool,
        refused: [d[0], d[1]],
        zone: figures().map(|f| pressure_zone(f.used, f.budget, f.shared)),
        storage: [d[2], d[3]],
        storage_ms: if d[5] == 0 {
            0.0
        } else {
            d[4] as f64 / d[5] as f64 / 1e6
        },
        upgrades: (upgrades != UPGRADES_UNREAD)
            .then_some((upgrades as u32, upgrades >> 32 != 0)),
        title: stream_title_minute(),
    }
    .text()
}

impl Figures {
    /// What the layer aims to stay under: the budget less a sixteenth of
    /// it, at least [`MARGIN_LEAST`].
    pub(crate) fn target(&self) -> u64 {
        self.budget.saturating_sub((self.budget / 16).max(MARGIN_LEAST))
    }

    /// The free space the streamed textures' heaps are held at while the
    /// use is near the target (`crate::mips` `Store::trim`): what the
    /// textures of the next frames take with no heap made. A sixteenth of
    /// the budget, between [`RESERVE_LEAST`] and [`RESERVE_MOST`].
    pub(crate) fn reserve(&self) -> u64 {
        (self.budget / 16).clamp(RESERVE_LEAST, RESERVE_MOST)
    }
}

/// The least margin between the budget and the target.
const MARGIN_LEAST: u64 = 256 << 20;
/// The bounds of [`Figures::reserve`].
const RESERVE_LEAST: u64 = 256 << 20;
const RESERVE_MOST: u64 = 1 << 30;

/// How long figures are held when no frame begins (a load).
const HELD: Duration = Duration::from_millis(50);

/// The last look at the system: the frame and the time of it, what it
/// gave, and the bytes of the streamed textures' heaps then.
struct Look {
    frame: u64,
    at: Option<Instant>,
    figures: Option<Figures>,
    heaps: u64,
}

static LOOK: Mutex<Look> = Mutex::new(Look { frame: 0, at: None, figures: None, heaps: 0 });

/// The card's room under the target at the last look, with the count of
/// looks it is from, in one word ([`room`]): the count in the high 32 bits,
/// the room in the low 32 in [`ROOM_UNIT`]s, [`NO_FIGURES`] where the system
/// reports none. One word, so a reader never pairs one look's count with
/// another look's room: two words, however ordered, let a reader take the
/// count of one look and the room of the next. Before a look: count 0, no
/// figures.
static ROOM_LOOK: AtomicU64 = AtomicU64::new(NO_FIGURES as u64);
/// The room's unit in [`ROOM_LOOK`]: the pager's own (it counts its use in
/// 64 KiB). A room is rounded down to it, never up past what the look gave.
const ROOM_UNIT: u64 = 64 << 10;
const NO_FIGURES: u32 = u32::MAX;

/// A look that gave `room` (`None`: no figures), published in `word` in one
/// store with the next count of looks (wrapping at 32 bits; a count is only
/// compared with another for change).
fn publish_room(word: &AtomicU64, room: Option<u64>) {
    let units = room.map_or(NO_FIGURES, |r| (r / ROOM_UNIT).min(u64::from(NO_FIGURES - 1)) as u32);
    let _ = word.try_update(std::sync::atomic::Ordering::Release, Relaxed, |w| {
        Some(((w >> 32).wrapping_add(1) & 0xFFFF_FFFF) << 32 | u64::from(units))
    });
}

/// The count of looks and the room (`None`: no figures) in `word`, both of
/// one look ([`publish_room`]).
fn read_room(word: &AtomicU64) -> (u64, Option<u64>) {
    let w = word.load(std::sync::atomic::Ordering::Acquire);
    let units = w as u32;
    (w >> 32, (units != NO_FIGURES).then(|| u64::from(units) * ROOM_UNIT))
}

/// The card's room under the target as of the last look ([`ROOM_LOOK`]),
/// `None` where the system reports no figures, with the count of looks it
/// is from: without a look, for a caller under a lock of the title's, which
/// a look (this module's lock, the system's figures, the heaps' count)
/// must not be taken under (`crate::pager`'s loan). The room is the card's
/// free memory under the target past everything on it now, whoever's.
pub(crate) fn room() -> (u64, Option<u64>) {
    read_room(&ROOM_LOOK)
}

/// A look at the card that gave `room` (`None`: no figures), for tests.
#[cfg(test)]
pub(crate) fn set_room(room: Option<u64>) {
    publish_room(&ROOM_LOOK, room);
}

/// The figures of this frame and the streamed textures' heaps' bytes at the
/// look that gave them; the system is asked at the first call of a frame
/// (and after [`HELD`] where none begins). `None`: the system reports none,
/// or no host is made yet (the frame line's telemetry asks too, and must
/// not make one).
fn look() -> (Option<Figures>, u64) {
    // Before the look is kept: a later caller with a host gets its own.
    let Some(host) = crate::host::host_if_initialized() else {
        return (None, 0);
    };
    let frame = crate::frame::current();
    let mut l = LOOK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if l.at.is_some_and(|at| l.frame == frame && at.elapsed() < HELD) {
        return (l.figures, l.heaps);
    }
    let asked = ASKED.load(Relaxed);
    l.figures = host.video_memory().map(|[system, used, _, shared]| Figures {
        budget: if asked == 0 { system } else { system.min(asked) },
        system,
        used,
        shared,
    });
    l.heaps = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps);
    publish_room(&ROOM_LOOK, l.figures.map(|f| f.target().saturating_sub(f.used)));
    PLACED_SINCE.store(0, Relaxed);
    (l.frame, l.at) = (frame, Some(Instant::now()));
    add(LOOKS, 1);
    if l.figures.is_some_and(|f| f.used > f.target()) {
        add(LOOKS_OVER, 1);
    }
    (l.figures, l.heaps)
}

/// The card's memory as the layer goes by it this frame; `None`: the
/// system reports no figures.
pub(crate) fn figures() -> Option<Figures> {
    look().0
}

/// The texture detail the player asked for (`clancy_game` `settings.rs`
/// `Target::TextureDetail`): how many levels below the title's choice every
/// streamed texture is asked for, 0 to 2. The title's own band choice is
/// replaced whole by one that takes this many bands off its answer
/// (`apps/clancy` `hooks.rs` `stream_band`); the title then drops the
/// levels through its own jobs and sets its own views. Textures loaded
/// whole with their resource have no bands and keep every level.
static TEXTURE_DROP: AtomicU64 = AtomicU64::new(0);

/// Whether the title's band choice is the layer's (`stream_band` placed).
static TEXTURE_DROP_PLACED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The player's texture detail: `levels` below the title's choice.
pub fn ask_texture_drop(levels: u32) {
    let levels = levels.min(MOST_TEXTURE_DROP);
    if TEXTURE_DROP.swap(u64::from(levels), Relaxed) != u64::from(levels) {
        tracing::info!("card memory: streamed textures {levels} levels below the title's choice");
    }
}

/// The most levels [`ask_texture_drop`] takes: the bands are four, and the
/// coarsest stays.
const MOST_TEXTURE_DROP: u32 = 2;

/// The levels below the title's choice; read at every band the title
/// chooses.
pub fn texture_drop() -> u32 {
    TEXTURE_DROP.load(Relaxed) as u32
}

/// The title's band choice is the layer's: [`ask_texture_drop`] reaches it.
pub fn texture_drop_placed() {
    TEXTURE_DROP_PLACED.store(true, Relaxed);
}

/// The texture detail's line for the menu: empty when it takes effect.
pub fn texture_drop_status() -> String {
    if TEXTURE_DROP_PLACED.load(Relaxed) {
        String::new()
    } else {
        clancy_core::i18n::text("status.texture_drop_inactive").to_owned()
    }
}

/// Whether the streamed textures' heaps may grow by `bytes`: the use, with
/// what those heaps grew by since the frame's look, stays at or under the
/// target. With no figures, they may.
pub(crate) fn may_grow(bytes: u64) -> bool {
    let (Some(f), at_look) = look() else { return true };
    let grown = crate::texheap::bytes().map_or(0, |[heaps, _]| heaps.saturating_sub(at_look));
    f.used + grown + bytes <= f.target()
}

/// Whether a copy of title memory of `bytes` may be made in the card's
/// memory instead of the PC's (`crate::shadow`): with it the use stays
/// under four fifths of the budget. Copies are made as the world loads,
/// before its textures and targets are on the card: the fifth is theirs.
/// With no figures, it may. What was allowed since the frame's look is
/// counted with the use: a load makes many copies between two looks.
pub(crate) fn may_place(bytes: u64) -> bool {
    let Some(f) = figures() else { return true };
    reserve_placement(&PLACED_SINCE, f.used, f.budget / 10 * 8, bytes)
}

fn reserve_placement(placed: &AtomicU64, used: u64, limit: u64, bytes: u64) -> bool {
    placed.try_update(Relaxed, Relaxed, |current| {
        let next = current.checked_add(bytes)?;
        (next <= limit.checked_sub(used)?).then_some(next)
    }).is_ok()
}

/// Whether the host copies of the title's alias pool share memory as the
/// title's resources share pages (`crate::poolheap`), as on the console:
/// on every card. Sharing saves memory and nothing else (the same
/// resources, the same barriers between those the title has share): with a
/// host copy each a 16 GB card held 11.9 GB in the world at native and
/// went past its budget when the title made its targets again; shared,
/// 9.9 GB at the same place (b2t1, share1). `CLANCY_ALIAS_SHARE=0` gives
/// each its own memory.
///
/// Off by default on every card (the user, 08/12): shared members left the water's edge dotted
/// on some cards even where the title shares all of their pages (an RX 9070 XT: gone only with
/// no sharing, and smoother, the player said; an RTX 3060 12 GB and an RTX 5060 8 GB had the
/// dots too). Against the sharing cards of 10 GB or more had (`CLANCY_ALIAS_SHARE_MIN=1`) it
/// costs nothing: the members' own memory came to the pool's 2.2 GB (4453 MB of textures and
/// copies against 4473 with the pool, same total card memory, frame times the same within
/// noise; sh-off/sh-on, RX 7800 XT, 1440p). Against 8 GB cards' (`0`: any page shared) about
/// 1.1 GB more at 1440p native, less with an upscaler; they went past their budget even shared
/// (1.5.1): `CLANCY_ALIAS_SHARE=1` turns sharing back on.
pub(crate) fn share_pool() -> bool {
    sharing() != Sharing::Apart
}

/// How the alias pool's members get card memory (`CLANCY_ALIAS_SHARE`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sharing {
    /// `0`: each its own memory.
    Apart,
    /// `1`: shared as the title shares pages (`crate::poolheap`).
    Shared,
    /// Unset: each its own where that fits ([`apart_fits`]), shared where it does not, chosen
    /// at each layout (the title's targets made, and made again).
    Auto,
}

pub(crate) fn sharing() -> Sharing {
    static WAY: std::sync::LazyLock<Sharing> =
        std::sync::LazyLock::new(|| sharing_asked(std::env::var("CLANCY_ALIAS_SHARE").ok().as_deref()));
    *WAY
}

fn sharing_asked(var: Option<&str>) -> Sharing {
    match var.map(str::trim) {
        None => Sharing::Auto,
        Some("0") => Sharing::Apart,
        Some(_) => Sharing::Shared,
    }
}

/// The room [`apart_fits`] leaves past the members, the use and the stream: what the world
/// loads after the targets (its geometry, ray tracing structures, copies of title memory).
pub(crate) const APART_SLACK: u64 = 3 << 29;

/// Whether `bytes` more of card memory (the members' own, unshared) fit: the use now, them,
/// what the title may still stream ([`crate::pager::stream_left`]) and [`APART_SLACK`] under
/// the layer's target. No figures: they do not (shared, the safe side).
pub(crate) fn apart_fits(bytes: u64) -> bool {
    figures().is_some_and(|f| fits_apart(f, bytes, crate::pager::stream_left().unwrap_or(0)))
}

fn fits_apart(f: Figures, bytes: u64, stream_left: u64) -> bool {
    f.used.saturating_add(bytes).saturating_add(stream_left).saturating_add(APART_SLACK) <= f.target()
}

#[test]
fn sharing_is_chosen_unless_asked_for() {
    assert_eq!(sharing_asked(None), Sharing::Auto);
    assert_eq!(sharing_asked(Some("0")), Sharing::Apart);
    assert_eq!(sharing_asked(Some(" 1 ")), Sharing::Shared);
}

#[test]
fn members_go_apart_only_where_the_stream_and_the_slack_still_fit() {
    const GB: u64 = 1 << 30;
    // A 16 GB card early on: 2 GB used, 2.2 GB of members, 6 GB to stream.
    let big = Figures { budget: 15 * GB, system: 15 * GB, used: 2 * GB, shared: 0 };
    assert!(fits_apart(big, 2 * GB + GB / 5, 6 * GB));
    // An 8 GB card at 1440p: 1 GB used, 2.2 GB of members, 2.4 GB to stream.
    let small = Figures { budget: 7 * GB + GB / 5, system: 7 * GB + GB / 5, used: GB, shared: 0 };
    assert!(!fits_apart(small, 2 * GB + GB / 5, 2 * GB + 2 * GB / 5));
    // The same card with an upscaler: 0.6 GB of members.
    assert!(fits_apart(small, 3 * GB / 5, 2 * GB + 2 * GB / 5));
}

/// Whether the small host copies are packed into heaps they share
/// (`crate::copyheaps`): on every AMD card, and on any card whose budget is under
/// [`SHARE_UNDER`] ([`packs_on`]). A committed buffer of 64 KiB takes 256 KiB on
/// AMD's driver (about 430 MB more on an RX 6600 XT, upstream's measure), whatever
/// the card's size: on AMD by the user's choice (08/12), against this tree's rule of
/// no vendor-only paths; on another driver four copies in a heap of 256 KiB take what
/// four committed would. `CLANCY_PACK_COPIES=1` or `0` says it for the run, whatever the card.
pub(crate) fn pack_copies() -> bool {
    static ASKED: std::sync::LazyLock<Option<bool>> =
        std::sync::LazyLock::new(|| match std::env::var("CLANCY_PACK_COPIES").as_deref() {
            Ok("1") => Some(true),
            Ok("0") => Some(false),
            _ => None,
        });
    // By the first figures there are, and then for the run, as
    // [`share_pool`].
    static BY_CARD: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    ASKED.unwrap_or_else(|| match BY_CARD.get() {
        Some(&pack) => pack,
        None => figures().is_some_and(|f| {
            *BY_CARD.get_or_init(|| packs_on(crate::host::host().is_some_and(|h| h.is_amd()), f.budget))
        }),
    })
}

/// [`pack_copies`]' rule by the card: an AMD card's, or a budget under [`SHARE_UNDER`].
fn packs_on(amd: bool, budget: u64) -> bool {
    amd || budget < SHARE_UNDER
}

#[test]
fn copies_are_packed_on_amd_cards_and_on_any_card_under_ten_gb() {
    assert!(packs_on(true, 15 << 30));
    assert!(packs_on(true, 7_365 << 20));
    assert!(packs_on(false, 7_365 << 20));
    assert!(!packs_on(false, 15 << 30));
}

/// The budget under which the alias pool's host copies share memory
/// ([`share_pool`]): as a Series S, with a host copy each, the layer held
/// 9.4 to 9.7 GB on the card. (The system's budget is under the card's
/// size: a card of 10 GB has about 9.)
const SHARE_UNDER: u64 = 10 << 30;

/// The bytes [`may_place`] allowed since the last look at the system.
static PLACED_SINCE: AtomicU64 = AtomicU64::new(0);

// What was given up and what went past the target, since the last line.
const LOOKS: usize = 0;
const LOOKS_OVER: usize = 1;
/// Kept textures dropped for the target, and their bytes.
pub(crate) const KEPT_DROPPED: usize = 2;
pub(crate) const KEPT_DROPPED_BYTES: usize = 3;
/// Textures placed in a heap made past the target (no room in the heaps
/// there were), and textures larger than a heap, given one of their own.
pub(crate) const PAST_TARGET: usize = 4;
pub(crate) const OWN_HEAP: usize = 5;
/// Streamed textures placed; those of them placed on 4 KiB, and the bytes
/// that took less than the default alignment would have
/// (`crate::texheap`).
pub(crate) const PLACED: usize = 6;
pub(crate) const PLACED_SMALL: usize = 7;
pub(crate) const PLACED_SMALL_SAVED: usize = 8;
/// V3.8: kept textures dropped while still pinned by another owner
/// (registry/HELD/slot/linger): their bytes were NOT freed by the
/// drop, however the old accounting counted them.
pub(crate) const KEPT_DROPPED_PINNED: usize = 9;
pub(crate) const KEPT_DROPPED_PINNED_BYTES: usize = 10;
/// V3.8: pressure/governor trim looks that hit their per-look work
/// bound with work still to do (the rest goes next frame).
pub(crate) const KEPT_TRIM_CAPPED: usize = 11;
const COUNTS: usize = 12;

static COUNT: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

/// Counts `n` of `what` (one of the constants above).
pub(crate) fn add(what: usize, n: u64) {
    COUNT[what].fetch_add(n, Relaxed);
}

/// The budget's part of the account's line (`crate::hostmem` `line`), with
/// `kept` bytes of kept textures and the account `a`; the counts are since
/// the last call.
pub(crate) fn line(a: &crate::hostmem::Account, kept: u64) -> String {
    let c: [u64; COUNTS] = std::array::from_fn(|i| COUNT[i].swap(0, Relaxed));
    let mb = |b: u64| b >> 20;
    let Some(f) = figures() else {
        return "; the card's budget: the system reports no figures, so nothing is bounded".to_owned();
    };
    let mut by = [0u64; CLASSES.len()];
    for (pool, bytes) in a.largest(crate::hostmem::Place::Card) {
        by[class(pool) as usize] += bytes;
    }
    // The kept textures are the streamed pool's cache; the heaps' free
    // space is nobody's.
    let kept = kept.min(by[Class::TitleDemand as usize]);
    by[Class::TitleDemand as usize] -= kept;
    by[Class::Cache as usize] += kept + a.free[crate::hostmem::Place::Card as usize];
    let named: u64 = by.iter().sum();
    by[Class::Required as usize] += f.used.saturating_sub(named);
    let classes = CLASSES.iter().map(|&(class, name)| format!("{name} {}", mb(by[class as usize]))).collect::<Vec<_>>().join(", ");
    let heaps = crate::texheap::blocks().map_or(String::new(), |[blocks, pooled, all]| {
        format!(
            "; the streamed textures' heaps: {blocks} ({} MB, of up to {} MB each), {} MB in heaps of one texture",
            mb(pooled),
            mb(crate::texheap::block()),
            mb(all.saturating_sub(pooled))
        )
    });
    format!(
        "; the card's budget: target {} of a budget of {}{}, the use {} it by {}; by class: {classes} (what no pool names \
         is with the required){heaps}; since the last line: {} of {} looks over the target, {} kept textures dropped for \
         it ({} MB), {} textures placed in a heap made past it, {} given a heap of their own; of {} streamed textures \
         placed {} on 4 KiB, {} MB less than at 64 KiB; kept dropped while pinned {} ({} MB not freed), \
         trim looks capped {}",
        mb(f.target()),
        mb(f.budget),
        if f.budget < f.system { " (--card-budget)" } else { "" },
        if f.used > f.target() { "over" } else { "under" },
        mb(f.used.abs_diff(f.target())),
        c[LOOKS_OVER],
        c[LOOKS],
        c[KEPT_DROPPED],
        mb(c[KEPT_DROPPED_BYTES]),
        c[PAST_TARGET],
        c[OWN_HEAP],
        c[PLACED],
        c[PLACED_SMALL],
        mb(c[PLACED_SMALL_SAVED]),
        c[KEPT_DROPPED_PINNED],
        mb(c[KEPT_DROPPED_PINNED_BYTES]),
        c[KEPT_TRIM_CAPPED],
    )
}

#[cfg(test)]
mod tests {
    #[test]
    fn pressure_zones_at_their_thresholds() {
        assert_eq!(super::pressure_zone(84, 100, 0), 0);
        assert_eq!(super::pressure_zone(85, 100, 0), 1);
        assert_eq!(super::pressure_zone(92, 100, 0), 2);
        assert_eq!(super::pressure_zone(97, 100, 0), 3);
        // Spill past 512 MB is red whatever the local count says.
        // V3.6: shared spill alone is not red (normal Windows
        // non-local footprint); spill plus a nearly full card is.
        assert_eq!(super::pressure_zone(50, 100, 600 << 20), 0);
        assert_eq!(super::pressure_zone(2702, 15419, 1200 << 20), 0);
        assert_eq!(super::pressure_zone(13200, 13700, 2500 << 20), 3);
        assert_eq!(super::pressure_zone(90, 100, 600 << 20), 3);
        assert_eq!(super::pressure_zone(89, 100, 600 << 20), 1);
        assert_eq!(super::pressure_zone(50, 100, 512 << 20), 0);
        assert_eq!(super::pressure_zone(0, 0, 0), 0);
    }

    use super::*;
    use std::sync::atomic::AtomicBool;

    #[test]
    fn a_look_is_read_with_its_own_room() {
        let word = AtomicU64::new(NO_FIGURES as u64);
        assert_eq!(read_room(&word), (0, None));
        publish_room(&word, Some(300 << 20));
        assert_eq!(read_room(&word), (1, Some(300 << 20)));
        // Rounded down to the pager's 64 KiB, never up past what was seen.
        publish_room(&word, Some((1 << 20) + 1));
        assert_eq!(read_room(&word), (2, Some(1 << 20)));
        publish_room(&word, None);
        assert_eq!(read_room(&word), (3, None));
        // More room than the word holds: the most it holds, still a room.
        publish_room(&word, Some(u64::MAX));
        assert_eq!(read_room(&word), (4, Some(u64::from(NO_FIGURES - 1) * ROOM_UNIT)));
        // The count wraps at 32 bits.
        word.store((0xFFFF_FFFF << 32) | u64::from(NO_FIGURES), Relaxed);
        publish_room(&word, Some(ROOM_UNIT));
        assert_eq!(read_room(&word), (0, Some(ROOM_UNIT)));
    }

    /// The room of the look with `count`, for the race test: a function of
    /// the count, so a read that pairs one look's count with another's room
    /// shows.
    fn room_of(count: u64) -> u64 {
        (count % 4093 + 1) * ROOM_UNIT
    }

    /// Review on #2203: a reader must never take one look's count with
    /// another look's room. A writer publishes looks whose room is a
    /// function of their count while readers on other threads check every
    /// read against it; one word leaves no state between a look's room and
    /// its count for a reader to fall into.
    #[test]
    fn a_reader_never_pairs_one_looks_count_with_anothers_room() {
        static WORD: AtomicU64 = AtomicU64::new(NO_FIGURES as u64);
        static DONE: AtomicBool = AtomicBool::new(false);
        let readers: Vec<_> = (0..3)
            .map(|_| {
                std::thread::spawn(|| {
                    let (mut reads, mut last) = (0u64, 0u64);
                    while !DONE.load(Relaxed) {
                        let (count, room) = read_room(&WORD);
                        if count == 0 {
                            assert_eq!(room, None, "before the first look");
                        } else {
                            assert_eq!(room, Some(room_of(count)), "look {count} read with another look's room");
                        }
                        assert!(count >= last, "a look read before one already read");
                        last = count;
                        reads += 1;
                    }
                    reads
                })
            })
            .collect();
        for count in 1..=200_000 {
            publish_room(&WORD, Some(room_of(count)));
        }
        DONE.store(true, Relaxed);
        let reads: u64 = readers.into_iter().map(|r| r.join().expect("a reader held")).sum();
        assert!(reads > 0);
        assert_eq!(read_room(&WORD), (200_000, Some(room_of(200_000))));
    }
}

#[cfg(test)]
mod placement_budget_tests {
    use super::*;

    #[test]
    fn only_one_racing_request_can_take_the_last_bytes() {
        let placed = AtomicU64::new(0);
        let barrier = std::sync::Barrier::new(8);
        let winners = std::thread::scope(|s| {
            let workers: Vec<_> = (0..8).map(|_| s.spawn(|| {
                barrier.wait();
                reserve_placement(&placed, 16, 24, 8)
            })).collect();
            workers.into_iter().map(|w| usize::from(w.join().unwrap())).sum::<usize>()
        });
        assert_eq!(winners, 1);
        assert_eq!(placed.load(Relaxed), 8);
        assert!(!reserve_placement(&placed, 25, 24, 0));
        assert!(!reserve_placement(&placed, 0, u64::MAX, u64::MAX));
        assert_eq!(placed.load(Relaxed), 8);
    }
}

#[cfg(test)]
mod stream_minute_tests {
    use super::*;

    #[test]
    fn the_minutes_streaming_figures_are_one_line() {
        let pool = crate::pager::PoolMinute {
            used: 2999 << 20,
            budget: 3064 << 20,
            from: "automatic for this card's memory",
            refused_budget: 0,
            refused_room: 0,
        };
        let m = StreamMinute {
            pool: Some(pool),
            refused: [13_072_300, 5],
            zone: Some(2),
            storage: [51_234, 0],
            storage_ms: 3.42,
            upgrades: Some((5, false)),
            title: Some((1800, 12, 300, 512 << 20)),
        };
        let line = m.text();
        assert_eq!(
            line,
            "streaming: pool 2999 of 3064 MB (automatic for this card's memory), \
             13072305 refused this minute (13072300 for the budget, 5 for room), \
             pressure zone 2 of 3, DirectStorage 51234 requests done at 3.4 ms mean \
             from submit, texture upgrades a frame 5 (the title's), title starved 12 of \
             1800 sampled frames, pressure 300 frames, reserve 512 MB"
        );
        assert!(!line.contains('\n'));
        let m = StreamMinute {
            pool: None,
            refused: [0, 0],
            zone: None,
            storage: [10, 2],
            upgrades: None,
            ..m
        };
        let line = m.text();
        assert!(line.starts_with("streaming: pool not open, "), "{line}");
        assert!(line.contains("0 refused this minute"), "{line}");
        assert!(line.contains("pressure zone n/a (no card figures)"), "{line}");
        assert!(line.contains("10 requests done (2 failed)"), "{line}");
        assert!(line.contains("texture upgrades a frame not read"), "{line}");
        let m = StreamMinute { upgrades: Some((20, true)), title: None, ..m };
        assert!(m.text().ends_with(
            "texture upgrades a frame 20 (asked), title pressure not registered for this build"
        ));
    }
}
