//! The host's two queues. The title has one graphics queue and four
//! compute queues, ordered against each other only by its own fences (its
//! value waits and bottom-of-pipe writes, and its queue fences). Its
//! graphics queue's submissions run on host queue [`GRAPHICS`], those of
//! its compute queues on [`COMPUTE`], one host queue for the four, in the
//! order they are submitted.
//!
//! The copies into buffers in the card's memory that a title event says
//! are final and that no list still to run depends on as they were (the
//! fed graphics heap, buffer objects, taken buffers, the pieces' bytes)
//! go to the copy queue (`crate::host::Host::copy_send`, `pieces_send`);
//! every submission's
//! queue goes behind its fence, and neither host queue waits for the other
//! on their account. Everything else of the layer's own that goes to the
//! card ahead of a submission's lists (the readback objects' bytes,
//! textures, the sends to copies in the card's memory, the card copies
//! between host copies) goes to [`GRAPHICS`],
//! whichever queue the lists run on: those sends are numbered and ordered
//! on one queue (`crate::shadow`'s notes on the relay, `QUEUE_ORDER` in `crate::host`),
//! and the relay's fetch of card copies' pieces is ordered among them
//! there. A submission's lists run on its own host queue with their
//! preludes (the fills on the card), the copies behind them and the compare
//! of copies in the card's memory.
//!
//! The two queues are ordered against each other by host fence waits
//! (`ID3D12CommandQueue::Wait` on the other queue's fence, at a value
//! already signalled), each placed by `crate::host::Host::order`, only
//! where something asks ([`WHY_TITLE`] to [`WHY_FETCH`]), the same way
//! round for both queues where the reason is what both lists touch:
//! - a value wait of the title's that a flight's bottom-of-pipe write
//!   meets;
//! - a title list with a wait for earlier work: behind everything sent to
//!   the other queue before it;
//! - a texture or a range of a host copy both touch, one writing it, or
//!   what the layer's copies on the card, its compare or its fills read
//!   and the other writes, or two compares;
//! - a texture a submission does not write that the layer's copy of a
//!   texture read back takes to the copy layout and back: behind a flight
//!   of the other queue that names it, and, as a flight may read it
//!   through a view picked from a heap (not tracked), behind every flight
//!   of the other queue unless the newest names it (`crate::host`
//!   `untold`);
//! - the other way round, a flight of the other queue whose copy back
//!   takes a texture to the copy layout and back, which the submission
//!   does not name and may reach through a view picked from a heap: behind
//!   the whole flight, where the title's waits put the submission behind a
//!   mark inside it (the copy back follows the flight's marks) or the
//!   flight does not write the texture (`crate::host` `bracketed`). The
//!   layout changes the title's barriers state order nothing here: they
//!   stand where they stand on the console (`crate::barriers`), and the
//!   title orders them by its fences;
//! - the layer's sends to the graphics queue: one goes behind every
//!   compute flight the card may still run (what their shaders read
//!   through views picked from a heap is not tracked); compute lists go
//!   behind every send before them (the graphics queue's fence is
//!   signalled behind a submission's sends), so a compute submission with
//!   sends of its own goes behind everything sent to the graphics queue
//!   before it;
//! - the relay's fetch of card copies' pieces (on the graphics queue,
//!   behind every compute flight sent before it): compute lists sent after
//!   it go behind it, so that it never reads a piece a later flight is
//!   writing.
//!
//! Settles and the title's fence waits order the queues on the CPU: what
//! they wait for has run.

use windows::Win32::Graphics::Direct3D12::{
    D3D12_COMMAND_LIST_TYPE, D3D12_COMMAND_LIST_TYPE_COMPUTE, D3D12_COMMAND_LIST_TYPE_DIRECT,
};

/// The host queue of the title's graphics queue, of the layer's own sends,
/// presents and synchronous submissions.
pub(crate) const GRAPHICS: usize = 0;
/// The host queue of the title's compute queues.
pub(crate) const COMPUTE: usize = 1;

/// The type of host queue [`COMPUTE`]. By default a second direct queue
/// takes the host lists as they are made (all direct) and every resource
/// state the layer moves textures to.
///
/// `CLANCY_ASYNC_COMPUTE=1` (or `on`) instead runs the title's compute
/// queues on a true D3D12 `D3D12_COMMAND_LIST_TYPE_COMPUTE` queue, with
/// compute-typed allocators/lists and sanitized compute barriers, so the
/// compute work the title already submits can overlap graphics on the
/// card (ported from the vodka launcher, where it is on by default;
/// here it stays off until measured). Disabled when
/// `CLANCY_ONE_QUEUE=1`. The waits between the queues are fence waits,
/// which a compute queue takes as they are.
fn parse_async_compute(value: Option<&str>) -> bool {
    value.is_some_and(|value| {
        let value = value.trim();
        value == "1" || value.eq_ignore_ascii_case("on")
    })
}

pub(crate) fn async_compute() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = !one()
            && parse_async_compute(std::env::var("CLANCY_ASYNC_COMPUTE").ok().as_deref());
        if on {
            tracing::info!("host queues: true async compute queue enabled (CLANCY_ASYNC_COMPUTE=1)");
        }
        on
    })
}

/// The D3D12 command queue type for host queue [`COMPUTE`].
pub(crate) fn compute_type() -> D3D12_COMMAND_LIST_TYPE {
    if async_compute() {
        D3D12_COMMAND_LIST_TYPE_COMPUTE
    } else {
        D3D12_COMMAND_LIST_TYPE_DIRECT
    }
}

/// The `crate::allocators` kind for a list submitted to `compute_queue`.
pub(crate) fn allocator_kind(compute_queue: bool) -> usize {
    if compute_queue && async_compute() {
        crate::allocators::COMPUTE
    } else {
        crate::allocators::DIRECT
    }
}

/// The title's queue kind (`D3D12_COMMAND_LIST_TYPE`: 2 compute) as the
/// host queue its submissions run on.
pub(crate) fn for_kind(kind: u32) -> usize {
    if kind == 2 && !one() { COMPUTE } else { GRAPHICS }
}

/// `CLANCY_ONE_QUEUE=1`: the title's compute queues' submissions run on
/// the graphics host queue too, in the order they are submitted, to tell
/// whether a fault needs the two queues.
fn parse_one_queue(value: Option<&str>) -> bool {
    value.is_some_and(|value| value.trim() == "1")
}

fn one() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse_one_queue(std::env::var("CLANCY_ONE_QUEUE").ok().as_deref());
        if on {
            tracing::info!("host queues: one (CLANCY_ONE_QUEUE=1); the title's compute queues' submissions run on the graphics host queue");
        }
        on
    })
}

/// The other host queue.
pub(crate) const fn other(queue: usize) -> usize {
    1 - queue
}

/// A host queue's name for the log.
pub(crate) fn name(queue: usize) -> &'static str {
    if queue == COMPUTE { "compute" } else { "graphics" }
}

/// Why a host queue was told to wait for the other ([`waited`]): a value
/// wait of the title's met by a flight's bottom-of-pipe write.
pub(crate) const WHY_TITLE: usize = 0;
/// Its lists, or the layer's work in them (copies on the card, the
/// compare of copies in the card's memory, fills on the card), touch a
/// texture or a range of a host copy that a flight of the other queue
/// touches, one of the two writing it (a texture: or taking it to a copy
/// layout and back for a copy back).
pub(crate) const WHY_SHARED: usize = 1;
/// The layer's sends to the graphics queue: there, a send ahead of its
/// lists (readback objects' bytes and textures up, card copies, the
/// relay's fetch, tile mappings) touching what a compute
/// flight names; on
/// the compute queue, the lists behind the sends before them. (The copy
/// queue's are not waits for the other queue.)
pub(crate) const WHY_SEND: usize = 2;
/// A send on the graphics queue, or a texture a submission does not write
/// that the layer takes to a copy layout and back, where the layer cannot
/// tell whether a flight of the other queue
/// reads it (views picked from a heap by a computed index are not
/// tracked): behind every flight of the other queue. Or a texture a flight
/// of the other queue takes to a copy layout and back that the
/// submission may reach so: behind that flight.
pub(crate) const WHY_UNTOLD: usize = 3;
/// A title list with a wait for earlier work (its setup lists, run before
/// a list that reuses a transient page another queue released): behind
/// everything submitted before it on the other host queue.
pub(crate) const WHY_SETUP: usize = 4;
/// On the compute queue: behind the relay's fetch of card copies' pieces
/// on the graphics queue (a wait on the relay's own fence).
pub(crate) const WHY_FETCH: usize = 5;
/// The reasons counted.
const WHYS: usize = 6;

/// V4.19 (`CLANCY_QUEUE_WHY_STATS=1`, opt-in, runtime-only):
/// waits inserted per queue x reason, untold textures and
/// untold sends by kind, counted in the release build too.
/// The diagnostics build already counted these behind its
/// feature, which is not the playing build and cools the
/// caches when used to measure; this is counting only, no
/// ordering change. Off: one OnceLock load per wait.
static WHY_COUNTS: [[std::sync::atomic::AtomicU64; WHYS]; 2] =
    [const { [const { std::sync::atomic::AtomicU64::new(0) }; WHYS] }; 2];
static WHY_UNTOLD_COUNTS: [[std::sync::atomic::AtomicU64; 2]; 2] =
    [const { [const { std::sync::atomic::AtomicU64::new(0) }; 2] }; 2];
static WHY_SENDS: [std::sync::atomic::AtomicU64; 6] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 6];

fn why_stats_on() -> bool {
    crate::perf_flags::queue_why_stats()
}

/// The V4.19 counter's line, per frame, on the report
/// cadence; nothing while the flag is off.
pub(crate) fn why_stats_line(frames: f64) {
    if !why_stats_on() || frames <= 0.0 {
        return;
    }
    use std::sync::atomic::Ordering::Relaxed;
    let c = WHY_COUNTS.each_ref().map(|q| q.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames));
    let u = WHY_UNTOLD_COUNTS.each_ref().map(|q| q.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames));
    let s = WHY_SENDS.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames);
    tracing::info!(
        "queue why v1 per_frame graphics title={:.2} shared={:.2} send={:.2} untold={:.2} setup={:.2} fetch={:.2} untold_textures={:.1}/{:.1} compute title={:.2} shared={:.2} send={:.2} untold={:.2} setup={:.2} fetch={:.2} untold_textures={:.1}/{:.1} untold_sends readback={:.2} event_textures={:.2} mip_handles={:.2} object_textures={:.2} copies={:.2} tiles={:.2}",
        c[GRAPHICS][WHY_TITLE], c[GRAPHICS][WHY_SHARED], c[GRAPHICS][WHY_SEND],
        c[GRAPHICS][WHY_UNTOLD], c[GRAPHICS][WHY_SETUP], c[GRAPHICS][WHY_FETCH],
        u[GRAPHICS][0], u[GRAPHICS][1],
        c[COMPUTE][WHY_TITLE], c[COMPUTE][WHY_SHARED], c[COMPUTE][WHY_SEND],
        c[COMPUTE][WHY_UNTOLD], c[COMPUTE][WHY_SETUP], c[COMPUTE][WHY_FETCH],
        u[COMPUTE][0], u[COMPUTE][1],
        s[SEND_READBACK], s[SEND_EVENT_TEXTURES], s[SEND_MIP_HANDLES],
        s[SEND_OBJECT_TEXTURES], s[SEND_COPIES], s[SEND_TILES],
    );
}

// ---- V4.21 queue/RAM counter (`CLANCY_QUEUE_RAM_STATS=1`) ----
// One `queue ram v1` line on the report cadence beside
// `queue why v1`: pager admission/refusal with streak,
// governor/kept, DS landing/yields without the heavy diag
// package, staged/shadow/upload idle bytes, and DXGI
// used/budget/shared on the same line so it crosses with
// mip-gap of the same minute. Counting only: every site is
// one relaxed atomic behind the flag, no behaviour, order,
// cap or wait changes. A gauge nobody fed says `na`, never
// a measured zero. DS notes come from `clancy_hle`, so the
// note functions are `pub` (like `crate::mipgap`).
pub fn ram_on() -> bool {
    crate::perf_flags::queue_ram_stats()
}

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

static RAM_PAGER_REQUESTED: AtomicU64 = AtomicU64::new(0);
static RAM_PAGER_ADMITTED: AtomicU64 = AtomicU64::new(0);
static RAM_PAGER_ADMITTED_N: AtomicU64 = AtomicU64::new(0);
static RAM_PAGER_REFUSED_BUDGET: AtomicU64 = AtomicU64::new(0);
static RAM_PAGER_REFUSED_ROOM: AtomicU64 = AtomicU64::new(0);
static RAM_PAGER_REFUSED_BUDGET_BYTES: AtomicU64 = AtomicU64::new(0);
static RAM_PAGER_REFUSED_ROOM_BYTES: AtomicU64 = AtomicU64::new(0);
static RAM_PAGER_STREAK: AtomicU64 = AtomicU64::new(0);
static RAM_PAGER_STREAK_MAX: AtomicU64 = AtomicU64::new(0);
static RAM_GOV_ZONE: AtomicU64 = AtomicU64::new(u64::MAX);
static RAM_GOV_STREAK: AtomicU64 = AtomicU64::new(0);
static RAM_GOV_WOULD_SHED: AtomicU64 = AtomicU64::new(0);
static RAM_GOV_SHED: AtomicU64 = AtomicU64::new(0);
static RAM_KEPT_BYTES: AtomicU64 = AtomicU64::new(u64::MAX);
static RAM_KEPT_LIMIT: AtomicU64 = AtomicU64::new(0);
static RAM_KEPT_PINNED: AtomicU64 = AtomicU64::new(0);
static RAM_KEPT_RELEASABLE: AtomicU64 = AtomicU64::new(0);
static RAM_KEPT_TRIM_CAPPED: AtomicU64 = AtomicU64::new(0);
static RAM_LANDING_QUEUED: AtomicU64 = AtomicU64::new(u64::MAX);
static RAM_LANDING_QUEUED_PEAK: AtomicU64 = AtomicU64::new(0);
static RAM_LANDING_FULL: [AtomicU64; 3] =
    [const { AtomicU64::new(0) }; 3];
static RAM_DS_YIELDS: AtomicU64 = AtomicU64::new(0);
static RAM_STAGED_LET_GO: AtomicU64 = AtomicU64::new(0);
static RAM_STAGED_LET_GO_BYTES: AtomicU64 = AtomicU64::new(0);
static RAM_STAGED_NO_SIZE: AtomicU64 = AtomicU64::new(0);
static RAM_SHADOW_WINDOWS: AtomicU64 = AtomicU64::new(u64::MAX);
static RAM_SHADOW_HELD_BYTES: AtomicU64 = AtomicU64::new(0);
static RAM_UPLOAD_IDLE_BYTES: AtomicU64 = AtomicU64::new(u64::MAX);

/// A pager hand-out admitted (`bytes` counted by the pool).
/// Resets the refusal streak: streak is consecutive refusals
/// with no admission between, what tells a strangled pool
/// from sparse normal refusals. Races between streaming
/// threads can blur the streak by an admission or two;
/// declared, it is a counter, not a lock.
pub fn ram_pager_admitted(bytes: u64) {
    if !ram_on() {
        return;
    }
    RAM_PAGER_REQUESTED.fetch_add(bytes, Relaxed);
    RAM_PAGER_ADMITTED.fetch_add(bytes, Relaxed);
    RAM_PAGER_ADMITTED_N.fetch_add(1, Relaxed);
    RAM_PAGER_STREAK.store(0, Relaxed);
}

/// A pager hand-out refused: `budget` true for the budget,
/// false for room. Requested counts it too, so admitted +
/// refused bytes reconcile against requested.
pub fn ram_pager_refused(bytes: u64, budget: bool) {
    if !ram_on() {
        return;
    }
    RAM_PAGER_REQUESTED.fetch_add(bytes, Relaxed);
    if budget {
        RAM_PAGER_REFUSED_BUDGET.fetch_add(1, Relaxed);
        RAM_PAGER_REFUSED_BUDGET_BYTES.fetch_add(bytes, Relaxed);
    } else {
        RAM_PAGER_REFUSED_ROOM.fetch_add(1, Relaxed);
        RAM_PAGER_REFUSED_ROOM_BYTES.fetch_add(bytes, Relaxed);
    }
    let streak = RAM_PAGER_STREAK.fetch_add(1, Relaxed) + 1;
    RAM_PAGER_STREAK_MAX.fetch_max(streak, Relaxed);
}

/// Governor/kept state at a pressure look: zone, streak,
/// what shadow would shed (accumulated), what enforce shed,
/// kept bytes/limit, last trim pinned vs releasable, capped
/// looks. Gauges overwrite; would/shed/capped accumulate
/// over the window.
#[allow(clippy::too_many_arguments)]
pub fn ram_governor(
    zone: u8,
    streak: u32,
    would_shed: u64,
    shed: u64,
    kept_bytes: u64,
    kept_limit: u64,
    pinned: u64,
    releasable: u64,
    trim_capped: u64,
) {
    if !ram_on() {
        return;
    }
    // `u8::MAX`: a trim site with no zone of its own; the
    // last pressure look's zone/streak stand.
    if zone != u8::MAX {
        RAM_GOV_ZONE.store(u64::from(zone), Relaxed);
        RAM_GOV_STREAK.store(u64::from(streak), Relaxed);
    }
    RAM_GOV_WOULD_SHED.fetch_add(would_shed, Relaxed);
    RAM_GOV_SHED.fetch_add(shed, Relaxed);
    RAM_KEPT_BYTES.store(kept_bytes, Relaxed);
    RAM_KEPT_LIMIT.store(kept_limit, Relaxed);
    kept_clock_sample(kept_bytes, kept_limit);
    if pinned > 0 || releasable > 0 {
        RAM_KEPT_PINNED.store(pinned, Relaxed);
        RAM_KEPT_RELEASABLE.store(releasable, Relaxed);
    }
    RAM_KEPT_TRIM_CAPPED.fetch_add(trim_capped, Relaxed);
}

// Kept-mips time-at-ceiling (P0-2): integrates the
// kept/limit gauge `ram_governor` already receives at every
// look into time buckets by ratio, so "kept at the ceiling"
// becomes a share of the dense stretch instead of a
// once-a-minute photo. Counting only, behind the same
// queue-ram flag (the caller is already gated, so off the
// integrator is never called). The interval since the last
// sample is attributed to the previous ratio; a stretch
// with no fresh sample (pause, loading, governor off, empty
// store) is `gap`, never time at or below the ceiling, and
// no limit at all is its own bucket, never headroom.

/// A sample gap longer than this is not attributed to any
/// ratio bucket.
const KEPT_GAP_MS: u64 = 1_000;

struct KeptClock {
    last_ms: Option<u64>,
    last_kept: u64,
    last_limit: u64,
    buckets_ms: [u64; 5],
    gap_ms: u64,
    no_limit_ms: u64,
    episode_ms: u64,
    episode_max_ms: u64,
    episodes: u64,
    samples: u64,
}

impl KeptClock {
    const fn new() -> Self {
        Self {
            last_ms: None,
            last_kept: 0,
            last_limit: 0,
            buckets_ms: [0; 5],
            gap_ms: 0,
            no_limit_ms: 0,
            episode_ms: 0,
            episode_max_ms: 0,
            episodes: 0,
            samples: 0,
        }
    }

    /// One gauge look at `now_ms` (injected, so the
    /// integrator is testable without a clock).
    fn sample(&mut self, now_ms: u64, kept: u64, limit: u64) {
        self.samples += 1;
        if let Some(last) = self.last_ms {
            let dt = now_ms.saturating_sub(last);
            if dt > KEPT_GAP_MS {
                self.gap_ms += dt;
                self.episode_ms = 0;
            } else if dt > 0 {
                self.attribute(dt);
            }
        }
        self.last_ms = Some(now_ms);
        self.last_kept = kept;
        self.last_limit = limit;
    }

    /// Attribute `dt` to the previous sample's ratio:
    /// buckets <50 / 50-80 / 80-95 / 95-100 / >=100 percent
    /// of the limit. An episode is a continuous stretch at
    /// >=95 percent.
    fn attribute(&mut self, dt: u64) {
        if self.last_limit == 0 {
            self.no_limit_ms += dt;
            self.episode_ms = 0;
            return;
        }
        let kept100 = u128::from(self.last_kept) * 100;
        let limit = u128::from(self.last_limit);
        let bucket = if kept100 < limit * 50 {
            0
        } else if kept100 < limit * 80 {
            1
        } else if kept100 < limit * 95 {
            2
        } else if kept100 < limit * 100 {
            3
        } else {
            4
        };
        self.buckets_ms[bucket] += dt;
        if bucket >= 3 {
            if self.episode_ms == 0 {
                self.episodes += 1;
            }
            self.episode_ms += dt;
            self.episode_max_ms = self.episode_max_ms.max(self.episode_ms);
        } else {
            self.episode_ms = 0;
        }
    }

    /// Take the window's figures and restart them. An open
    /// episode and the last sample carry across the window,
    /// so an episode spanning the turn keeps counting (its
    /// carried length seeds the next window's maximum).
    fn take_window(&mut self) -> KeptWindow {
        let window = KeptWindow {
            buckets_ms: self.buckets_ms,
            gap_ms: self.gap_ms,
            no_limit_ms: self.no_limit_ms,
            episode_max_ms: self.episode_max_ms,
            episodes: self.episodes,
            samples: self.samples,
        };
        self.buckets_ms = [0; 5];
        self.gap_ms = 0;
        self.no_limit_ms = 0;
        self.episode_max_ms = self.episode_ms;
        self.episodes = 0;
        self.samples = 0;
        window
    }
}

struct KeptWindow {
    buckets_ms: [u64; 5],
    gap_ms: u64,
    no_limit_ms: u64,
    episode_max_ms: u64,
    episodes: u64,
    samples: u64,
}

/// The kept-ceiling fields for the `queue ram v1` line.
/// Percentages are over sampled time (the buckets), with
/// `gap` published beside them: a large gap makes the
/// percentage worth little, and that stays visible. No
/// attributed time at all says `na`, never a measured zero.
fn kept_ceiling_text(window: &KeptWindow) -> String {
    let sampled: u64 = window.buckets_ms.iter().sum();
    if window.samples == 0 || (sampled == 0 && window.gap_ms == 0 && window.no_limit_ms == 0) {
        return "kept_ceiling_pct=na kept_95_pct=na kept_sampled_s=na \
                kept_gap_s=na kept_no_limit_s=na kept_episodes=na \
                kept_episode_max_s=na kept_bucket_ms=na"
            .to_owned();
    }
    let pct = |part: u64| {
        if sampled == 0 {
            "na".to_owned()
        } else {
            format!("{:.1}", part as f64 * 100.0 / sampled as f64)
        }
    };
    format!(
        "kept_ceiling_pct={} kept_95_pct={} kept_sampled_s={:.1} \
         kept_gap_s={:.1} kept_no_limit_s={:.1} kept_episodes={} \
         kept_episode_max_s={:.1} kept_bucket_ms={}/{}/{}/{}/{}",
        pct(window.buckets_ms[4]),
        pct(window.buckets_ms[3] + window.buckets_ms[4]),
        sampled as f64 / 1_000.0,
        window.gap_ms as f64 / 1_000.0,
        window.no_limit_ms as f64 / 1_000.0,
        window.episodes,
        window.episode_max_ms as f64 / 1_000.0,
        window.buckets_ms[0],
        window.buckets_ms[1],
        window.buckets_ms[2],
        window.buckets_ms[3],
        window.buckets_ms[4],
    )
}

static KEPT_CLOCK: std::sync::Mutex<KeptClock> = std::sync::Mutex::new(KeptClock::new());
static KEPT_CLOCK_BASE: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

fn kept_clock_sample(kept: u64, limit: u64) {
    let base = *KEPT_CLOCK_BASE.get_or_init(std::time::Instant::now);
    let now_ms = u64::try_from(base.elapsed().as_millis()).unwrap_or(u64::MAX);
    let mut clock = KEPT_CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    clock.sample(now_ms, kept, limit);
}

fn kept_clock_take_text() -> String {
    let mut clock = KEPT_CLOCK.lock().unwrap_or_else(|e| e.into_inner());
    kept_ceiling_text(&clock.take_window())
}

/// DS landing queue bytes now (peak kept for the window).
pub fn ram_landing_queued(bytes: u64) {
    if !ram_on() {
        return;
    }
    RAM_LANDING_QUEUED.store(bytes, Relaxed);
    RAM_LANDING_QUEUED_PEAK.fetch_max(bytes, Relaxed);
}

/// A landing that went inline because the queue was full,
/// by urgency tier (0 first copy, 1 refill, 2 other).
pub fn ram_landing_full(tier: u8) {
    if ram_on() {
        RAM_LANDING_FULL[(tier as usize).min(2)].fetch_add(1, Relaxed);
    }
}

/// A DS worker yield executed (`CLANCY_DS_YIELD`).
pub fn ram_ds_yield() {
    if ram_on() {
        RAM_DS_YIELDS.fetch_add(1, Relaxed);
    }
}

/// Staged views let go by the sweep: count, the bytes of
/// those with a known range, and how many had no size
/// (counted apart, never as zero bytes).
pub fn ram_staged_let_go(count: u64, bytes: u64, no_size: u64) {
    if !ram_on() || count == 0 {
        return;
    }
    RAM_STAGED_LET_GO.fetch_add(count, Relaxed);
    RAM_STAGED_LET_GO_BYTES.fetch_add(bytes, Relaxed);
    RAM_STAGED_NO_SIZE.fetch_add(no_size, Relaxed);
}

/// Host-copy windows retained/held bytes (sampled).
pub fn ram_shadow_windows(windows: u64, held_bytes: u64) {
    if !ram_on() {
        return;
    }
    RAM_SHADOW_WINDOWS.store(windows, Relaxed);
    RAM_SHADOW_HELD_BYTES.store(held_bytes, Relaxed);
}

/// Empty upload-heap bytes retained (sampled once a second).
pub fn ram_upload_idle(bytes: u64) {
    if ram_on() {
        RAM_UPLOAD_IDLE_BYTES.store(bytes, Relaxed);
    }
}

/// The last trim look's pinned/releasable kept bytes, the
/// sampled upload-idle and shadow-held bytes, and the pager
/// refusal streak: the pressure plan's inputs (V4.22),
/// read from the gauges this counter already keeps. Zero
/// where nobody fed the gauge yet, never invented.
pub(crate) fn ram_plan_inputs() -> [u64; 5] {
    let gauge = |c: &AtomicU64| match c.load(Relaxed) {
        u64::MAX => 0,
        v => v,
    };
    [
        RAM_KEPT_PINNED.load(Relaxed),
        RAM_KEPT_RELEASABLE.load(Relaxed),
        gauge(&RAM_UPLOAD_IDLE_BYTES),
        RAM_SHADOW_HELD_BYTES.load(Relaxed),
        RAM_PAGER_STREAK.load(Relaxed),
    ]
}

fn ram_mb(bytes: u64) -> f64 {
    bytes as f64 / 1_048_576.0
}

fn ram_gauge(bytes: u64) -> String {
    if bytes == u64::MAX {
        "na".to_owned()
    } else {
        format!("{:.1}", ram_mb(bytes))
    }
}

/// The `queue ram v1` line, on the report cadence; nothing
/// while the flag is off. Window counters restart; gauges
/// and the streak carry.
pub(crate) fn ram_stats_line() {
    // V4.22: the pressure plan's fields ride at the end of
    // this line, so the line also comes out with only the
    // plan on (its other gauges then say na/0, as fed).
    if !ram_on() && crate::perf_flags::pressure_governor() == 0 {
        return;
    }
    let pool = crate::pager::pool_minute();
    let figures = crate::cardmem::figures();
    let (resident, pool_budget) = match pool {
        Some(p) => (format!("{:.1}", ram_mb(p.used)), format!("{:.1}", ram_mb(p.budget))),
        None => ("na".to_owned(), "na".to_owned()),
    };
    let (used, budget, shared) = match figures {
        Some(f) => (
            format!("{:.1}", ram_mb(f.used)),
            format!("{:.1}", ram_mb(f.budget)),
            format!("{:.1}", ram_mb(f.shared)),
        ),
        None => ("na".to_owned(), "na".to_owned(), "na".to_owned()),
    };
    let zone = RAM_GOV_ZONE.load(Relaxed);
    let zone = if zone == u64::MAX { "na".to_owned() } else { zone.to_string() };
    tracing::info!(
        "queue ram v1 (CLANCY_QUEUE_RAM_STATS) pager_requested_mb={:.1} \
         pager_admitted_mb={:.1} pager_admitted_n={} \
         pager_refused_budget={} pager_refused_budget_mb={:.1} \
         pager_refused_room={} pager_refused_room_mb={:.1} \
         pager_streak={} pager_streak_max={} resident_mb={} pool_budget_mb={} \
         governor_zone={} governor_streak={} would_shed_mb={:.1} shed_mb={:.1} \
         kept_mb={} kept_limit_mb={:.1} kept_pinned_mb={:.1} \
         kept_releasable_mb={:.1} kept_trim_capped={} \
         landing_queued_mb={} landing_queued_peak_mb={:.1} \
         landing_inline_full={}/{}/{} ds_yields={} \
         staged_let_go={} staged_let_go_mb={:.1} staged_no_size={} \
         shadow_windows={} shadow_held_mb={:.1} upload_idle_mb={} \
         dxgi_used_mb={} dxgi_budget_mb={} dxgi_shared_mb={} {} {}",
        ram_mb(RAM_PAGER_REQUESTED.swap(0, Relaxed)),
        ram_mb(RAM_PAGER_ADMITTED.swap(0, Relaxed)),
        RAM_PAGER_ADMITTED_N.swap(0, Relaxed),
        RAM_PAGER_REFUSED_BUDGET.swap(0, Relaxed),
        ram_mb(RAM_PAGER_REFUSED_BUDGET_BYTES.swap(0, Relaxed)),
        RAM_PAGER_REFUSED_ROOM.swap(0, Relaxed),
        ram_mb(RAM_PAGER_REFUSED_ROOM_BYTES.swap(0, Relaxed)),
        RAM_PAGER_STREAK.load(Relaxed),
        RAM_PAGER_STREAK_MAX.swap(0, Relaxed),
        resident,
        pool_budget,
        zone,
        RAM_GOV_STREAK.load(Relaxed),
        ram_mb(RAM_GOV_WOULD_SHED.swap(0, Relaxed)),
        ram_mb(RAM_GOV_SHED.swap(0, Relaxed)),
        ram_gauge(RAM_KEPT_BYTES.load(Relaxed)),
        ram_mb(RAM_KEPT_LIMIT.load(Relaxed)),
        ram_mb(RAM_KEPT_PINNED.load(Relaxed)),
        ram_mb(RAM_KEPT_RELEASABLE.load(Relaxed)),
        RAM_KEPT_TRIM_CAPPED.swap(0, Relaxed),
        ram_gauge(RAM_LANDING_QUEUED.load(Relaxed)),
        ram_mb(RAM_LANDING_QUEUED_PEAK.swap(0, Relaxed)),
        RAM_LANDING_FULL[0].swap(0, Relaxed),
        RAM_LANDING_FULL[1].swap(0, Relaxed),
        RAM_LANDING_FULL[2].swap(0, Relaxed),
        RAM_DS_YIELDS.swap(0, Relaxed),
        RAM_STAGED_LET_GO.swap(0, Relaxed),
        ram_mb(RAM_STAGED_LET_GO_BYTES.swap(0, Relaxed)),
        RAM_STAGED_NO_SIZE.swap(0, Relaxed),
        ram_gauge(RAM_SHADOW_WINDOWS.load(Relaxed)),
        ram_mb(RAM_SHADOW_HELD_BYTES.load(Relaxed)),
        ram_gauge(RAM_UPLOAD_IDLE_BYTES.load(Relaxed)),
        used,
        budget,
        shared,
        kept_clock_take_text(),
        plan_text(),
    );
}

/// V4.22 pressure-plan fields for the end of the `queue ram
/// v1` line: `plan_mode=off` alone while off; in shadow the
/// amounts are `plan_would_*` (nothing was shed by the plan),
/// in enforce `plan_*` (level 1 acts on upload/shadow idle;
/// kept is planned, not shed, until its own step).
fn plan_text() -> String {
    let [mode, level, budget, upload, shadow, kept, pinned] = crate::cardmem::plan_fields();
    if mode == 0 {
        return "plan_mode=off".to_owned();
    }
    let (name, would) = if mode == 1 { ("shadow", "would_") } else { ("enforce", "") };
    format!(
        "plan_mode={name} plan_level={level} plan_budget_mb={:.1} \
         plan_{would}upload_mb={:.1} plan_{would}shadow_mb={:.1} \
         plan_{would}kept_mb={:.1} plan_pinned_skipped_mb={:.1}",
        ram_mb(budget),
        ram_mb(upload),
        ram_mb(shadow),
        ram_mb(kept),
        ram_mb(pinned),
    )
}

/// Diagnostics, since the last report, per host queue: the title's
/// submissions prepared for it, the `ExecuteCommandLists` of their lists,
/// of them those sent with work of the other queue the card may still run
/// that the queue was not told to wait for, the waits for the other queue
/// it was told by reason.
#[cfg(feature = "diagnostics")]
static COUNTS: [[std::sync::atomic::AtomicU64; 3 + WHYS]; 2] =
    [const { [const { std::sync::atomic::AtomicU64::new(0) }; 3 + WHYS] }; 2];
/// Diagnostics, since the last report, per host queue: of the submissions
/// that were told to wait for [`WHY_UNTOLD`] by them, the textures
/// `crate::host`'s `untold` found in the submissions, and those its
/// `bracketed` found in the other queue's flights.
#[cfg(feature = "diagnostics")]
static UNTOLD: [[std::sync::atomic::AtomicU64; 2]; 2] = [const { [const { std::sync::atomic::AtomicU64::new(0) }; 2] }; 2];
/// Diagnostics, since the last report: the graphics queue's waits for
/// [`WHY_UNTOLD`] asked by a send of the layer's, by the send's kind (the
/// `SEND_` places).
#[cfg(feature = "diagnostics")]
static UNTOLD_SENDS: [std::sync::atomic::AtomicU64; 6] = [const { std::sync::atomic::AtomicU64::new(0) }; 6];

/// The kinds of the layer's sends to the graphics queue that go behind the
/// compute flights (`crate::host::Host::graphics_send`): the readback
/// objects' bytes, the texture events' uploads, the mip handles' copies,
/// the uploads into title texture objects, the sends to copies in the
/// card's memory with the card copies between host copies, and the tile
/// mappings of reserved buffers taken out (`crate::sparse`).
pub(crate) const SEND_READBACK: usize = 0;
pub(crate) const SEND_EVENT_TEXTURES: usize = 1;
pub(crate) const SEND_MIP_HANDLES: usize = 2;
pub(crate) const SEND_OBJECT_TEXTURES: usize = 3;
pub(crate) const SEND_COPIES: usize = 4;
pub(crate) const SEND_TILES: usize = 5;

/// Diagnostics, since the last report, per host queue: of its
/// submissions against the flights of the other queue the card may still
/// run that the title's waits leave unordered, the pairs where one writes
/// a texture the other touches, a range of a host copy the other touches,
/// and the pairs that both name a copy of memory the GPU owns or a buffer
/// object.
#[cfg(feature = "diagnostics")]
static UNORDERED: [[std::sync::atomic::AtomicU64; 3]; 2] = [const { [const { std::sync::atomic::AtomicU64::new(0) }; 3] }; 2];
/// Diagnostics, since the last report: settles that waited for compute
/// flights.
#[cfg(feature = "diagnostics")]
static SETTLED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Diagnostics, since the last report, per host queue: title lists
/// submitted again with no reset since their last submission; of them,
/// those with a wait for earlier work; and those whose first submission
/// did work besides (not run again).
#[cfg(feature = "diagnostics")]
static REPEATS: [[std::sync::atomic::AtomicU64; 3]; 2] = [const { [const { std::sync::atomic::AtomicU64::new(0) }; 3] }; 2];

/// A title list is submitted to host queue `queue` again with no reset
/// since; whether it holds a wait for earlier work, and whether its first
/// submission did other work (diagnostics).
pub(crate) fn repeated(queue: usize, syncs: bool, worked: bool) {
    #[cfg(feature = "diagnostics")]
    for (i, on) in [true, syncs, worked].into_iter().enumerate() {
        if on {
            REPEATS[queue][i].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        }
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = (queue, syncs, worked);
}

#[cfg(feature = "diagnostics")]
fn count(queue: usize, at: usize) {
    COUNTS[queue][at].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// A submission is prepared for host queue `queue` (diagnostics).
pub(crate) fn submitted(queue: usize) {
    #[cfg(feature = "diagnostics")]
    count(queue, 0);
    #[cfg(not(feature = "diagnostics"))]
    let _ = queue;
}

/// A submission's lists went to host queue `queue`; `beside`: the other
/// queue had work the card may still run that this one was not told to
/// wait for (diagnostics).
pub(crate) fn sent(queue: usize, beside: bool) {
    #[cfg(feature = "diagnostics")]
    {
        count(queue, 1);
        if beside {
            count(queue, 2);
        }
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = (queue, beside);
}

/// Host queue `queue` was told to wait for the other, for `why`
/// (diagnostics).
pub(crate) fn waited(queue: usize, why: usize) {
    #[cfg(feature = "diagnostics")]
    count(queue, 3 + why);
    if why_stats_on() && why < WHYS {
        WHY_COUNTS[queue][why].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The textures `crate::host`'s `untold` and `bracketed` found for a
/// submission to host queue `queue`; `waited`: the queue was told to wait
/// for [`WHY_UNTOLD`] by them (diagnostics).
pub(crate) fn untold_textures(queue: usize, found: [u32; 2], waited: bool) {
    #[cfg(feature = "diagnostics")]
    if waited {
        for (c, n) in UNTOLD[queue].iter().zip(found) {
            c.fetch_add(u64::from(n), std::sync::atomic::Ordering::Relaxed);
        }
    }
    if waited && why_stats_on() {
        for (c, n) in WHY_UNTOLD_COUNTS[queue].iter().zip(found) {
            c.fetch_add(u64::from(n), std::sync::atomic::Ordering::Relaxed);
        }
    }
}

/// The graphics queue was told to wait for [`WHY_UNTOLD`] by a send of the
/// layer's of `kind` (a `SEND_` place; diagnostics).
pub(crate) fn untold_send(kind: usize) {
    #[cfg(feature = "diagnostics")]
    UNTOLD_SENDS[kind].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if why_stats_on() && kind < WHY_SENDS.len() {
        WHY_SENDS[kind].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// A settle waited while compute flights were in the air (diagnostics).
pub(crate) fn settled() {
    #[cfg(feature = "diagnostics")]
    SETTLED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

/// Pairs of a submission to host queue `queue` and flights of the other
/// queue that the title's waits leave unordered: one writing a texture the
/// other touches, one writing a range of a host copy the other touches,
/// both naming a copy of memory the GPU owns or a buffer object
/// (diagnostics).
pub(crate) fn unordered(queue: usize, pairs: [u64; 3]) {
    #[cfg(feature = "diagnostics")]
    for (c, n) in UNORDERED[queue].iter().zip(pairs) {
        c.fetch_add(n, std::sync::atomic::Ordering::Relaxed);
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = (queue, pairs);
}

/// Kinds of the title's bottom-of-pipe writes ([`write`]): a value of 32
/// or 64 bits, the GPU clock, the system clock.
pub(crate) const WRITE_VALUE32: usize = 0;
pub(crate) const WRITE_VALUE64: usize = 1;
pub(crate) const WRITE_GPU_CLOCK: usize = 2;
pub(crate) const WRITE_SYSTEM_CLOCK: usize = 3;
/// What became of a value write ([`write`]): at memory a value wait has
/// named; of those, the host list ended at it, the write joined to the
/// host list before (nothing recorded between), left to its flight's end
/// for want of a host list.
pub(crate) const WRITE_WAITED: usize = 4;
pub(crate) const WRITE_ENDED: usize = 5;
pub(crate) const WRITE_JOINED: usize = 6;
pub(crate) const WRITE_NO_LIST: usize = 7;

/// Diagnostics, since the last report: the title's bottom-of-pipe writes by
/// kind and what became of them (the `WRITE_` places); per host queue, the
/// groups its submissions were sent in beyond one each (each an
/// `ExecuteCommandLists` and a fence signal: a list ending at a value
/// write); waits for memory values met by a flight's write at a mark
/// before the flight's end, and at its end.
#[cfg(feature = "diagnostics")]
static WRITES: [std::sync::atomic::AtomicU64; 12] = [const { std::sync::atomic::AtomicU64::new(0) }; 12];

/// A bottom-of-pipe write of the title's, or what became of one (a
/// `WRITE_` place; diagnostics).
pub(crate) fn write(what: usize) {
    #[cfg(feature = "diagnostics")]
    WRITES[what].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "diagnostics"))]
    let _ = what;
}

/// A submission to host queue `queue` was sent in one more group
/// (diagnostics).
pub(crate) fn marked(queue: usize) {
    #[cfg(feature = "diagnostics")]
    WRITES[8 + queue].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "diagnostics"))]
    let _ = queue;
}

/// A wait for a memory value was met by the write of a flight in the air;
/// `early`: from a mark before the flight's end (diagnostics).
pub(crate) fn met_at(early: bool) {
    #[cfg(feature = "diagnostics")]
    WRITES[if early { 10 } else { 11 }].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(feature = "diagnostics"))]
    let _ = early;
}

/// The diagnostics report's line of the bottom-of-pipe writes, per frame.
#[cfg(feature = "diagnostics")]
fn writes_line(frames: f64) {
    use std::sync::atomic::Ordering::Relaxed;
    let w = WRITES.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames);
    tracing::debug!(
        "  bottom-of-pipe writes of the title per frame: values of 32 bits {:.1}, of 64 bits {:.1}, the GPU clock \
         {:.1}, the system clock {:.1}; of the values, {:.1} at memory a value wait has named: their host list \
         ended there {:.1}, joined to the host list before with nothing between {:.1}, left to their flight's end \
         for want of a host list {:.1}; groups the submissions were sent in beyond one each (an \
         ExecuteCommandLists and a fence signal each): graphics {:.1}, compute {:.1}; waits for memory values met \
         by a flight's write: from a mark before the flight's end {:.1}, from its end {:.1}",
        w[WRITE_VALUE32],
        w[WRITE_VALUE64],
        w[WRITE_GPU_CLOCK],
        w[WRITE_SYSTEM_CLOCK],
        w[WRITE_WAITED],
        w[WRITE_ENDED],
        w[WRITE_JOINED],
        w[WRITE_NO_LIST],
        w[8 + GRAPHICS],
        w[8 + COMPUTE],
        w[10],
        w[11],
    );
}

/// The diagnostics report's line, per frame.
#[cfg(feature = "diagnostics")]
pub(crate) fn line(frames: f64) {
    writes_line(frames);
    use std::sync::atomic::Ordering::Relaxed;
    let c = COUNTS.each_ref().map(|q| q.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames));
    let u = UNORDERED.each_ref().map(|q| q.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames));
    let settled = SETTLED.swap(0, Relaxed) as f64 / frames;
    let r = REPEATS.each_ref().map(|q| q.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames));
    let (g, k) = (&c[GRAPHICS], &c[COMPUTE]);
    let why = |q: &[f64; 3 + WHYS], why: usize| q[3 + why];
    let t = UNTOLD.each_ref().map(|q| q.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames));
    let sends = UNTOLD_SENDS.each_ref().map(|c| c.swap(0, Relaxed) as f64 / frames);
    let untold = |q: usize| {
        format!(
            "{:.1} textures of the submissions told to wait by theirs, taken to a copy layout for a copy back and not \
             written, {:.1} of the flights they were told to wait for, taken to a copy layout for a copy back behind \
             the flight and not named by the submission",
            t[q][0], t[q][1]
        )
    };
    let (untold_g, untold_k) = (untold(GRAPHICS), untold(COMPUTE));
    tracing::debug!(
        "  host queues per frame: graphics {:.1} submissions prepared, {:.1} sent with their lists, {:.1} of them \
         with compute work on the card they were not told to wait for; {:.1} waits for compute flights (the title's \
         value waits {:.1}, a texture or range both touch {:.1}, a send touching what a flight names {:.1}, could \
         not tell {:.1} ({untold_g}; of the waits, asked by the layer's sends: {:.1} readback objects' bytes, {:.1} \
         the texture events' uploads, {:.1} the mip handles' copies, {:.1} uploads into texture objects, {:.1} sends \
         to copies in the card's memory and card copies, {:.1} tile mappings taken out), a title list's wait for \
         earlier work {:.1}); {settled:.1} settles with compute flights in the air; compute {:.1} prepared, {:.1} \
         sent, {:.1} of them with graphics work on the card they were not told to wait for; {:.1} waits for the \
         graphics queue, each by what asked the furthest (the title's value waits {:.1}, the sends ahead of them \
         {:.1}, a texture or range both touch {:.1}, could not tell {:.1} ({untold_k}), a title list's wait for earlier work {:.1}, the relay's fetch of card \
         copies' pieces {:.1}); title lists submitted again with no reset since: graphics {:.1} ({:.1} with a wait \
         for earlier work, {:.1} whose first submission did other work, not run again), compute {:.1} ({:.1}, \
         {:.1}); pairs the title's waits leave unordered, one writing what the other touches (0 if the title's \
         fences order all it shares between its queues; the layer orders those it sees): a graphics submission \
         against compute flights {:.1} by textures, {:.1} by ranges of host copies, a compute submission against \
         graphics flights {:.1}, {:.1}; such pairs that both name a copy of memory the GPU owns or a buffer object \
         (reads and writes not told apart; the layer does nothing to those in a list and leaves them to the \
         title's fences): {:.1}, {:.1}",
        g[0],
        g[1],
        g[2],
        g[3..].iter().sum::<f64>(),
        why(g, WHY_TITLE),
        why(g, WHY_SHARED),
        why(g, WHY_SEND),
        why(g, WHY_UNTOLD),
        sends[SEND_READBACK],
        sends[SEND_EVENT_TEXTURES],
        sends[SEND_MIP_HANDLES],
        sends[SEND_OBJECT_TEXTURES],
        sends[SEND_COPIES],
        sends[SEND_TILES],
        why(g, WHY_SETUP),
        k[0],
        k[1],
        k[2],
        k[3..].iter().sum::<f64>(),
        why(k, WHY_TITLE),
        why(k, WHY_SEND),
        why(k, WHY_SHARED),
        why(k, WHY_UNTOLD),
        why(k, WHY_SETUP),
        why(k, WHY_FETCH),
        r[GRAPHICS][0],
        r[GRAPHICS][1],
        r[GRAPHICS][2],
        r[COMPUTE][0],
        r[COMPUTE][1],
        r[COMPUTE][2],
        u[GRAPHICS][0],
        u[GRAPHICS][1],
        u[COMPUTE][0],
        u[COMPUTE][1],
        u[GRAPHICS][2],
        u[COMPUTE][2],
    );
}

#[cfg(test)]
mod tests {
    use super::{KeptClock, kept_ceiling_text, parse_async_compute, parse_one_queue};

    #[test]
    fn one_queue_flag_trims_environment_whitespace() {
        assert!(parse_one_queue(Some("1")));
        assert!(parse_one_queue(Some(" 1 \r\n")));
        assert!(!parse_one_queue(None));
        assert!(!parse_one_queue(Some("0 ")));
        assert!(!parse_one_queue(Some("true")));
    }

    #[test]
    fn async_compute_flag_is_off_unless_asked() {
        assert!(parse_async_compute(Some("1")));
        assert!(parse_async_compute(Some(" on ")));
        assert!(parse_async_compute(Some("ON")));
        assert!(!parse_async_compute(None));
        assert!(!parse_async_compute(Some("0")));
        assert!(!parse_async_compute(Some("off")));
        assert!(!parse_async_compute(Some("true")));
    }

    #[test]
    fn kept_at_the_ceiling_for_a_minute_is_all_ceiling() {
        let mut clock = KeptClock::new();
        for step in 0..=120 {
            clock.sample(step * 500, 100, 100);
        }
        let window = clock.take_window();
        assert_eq!(window.buckets_ms, [0, 0, 0, 0, 60_000]);
        assert_eq!(window.episodes, 1);
        assert_eq!(window.episode_max_ms, 60_000);
        let text = kept_ceiling_text(&window);
        assert!(text.contains("kept_ceiling_pct=100.0"), "{text}");
        assert!(text.contains("kept_95_pct=100.0"), "{text}");
    }

    #[test]
    fn kept_half_at_ceiling_half_at_half() {
        let mut clock = KeptClock::new();
        clock.sample(0, 100, 100);
        clock.sample(1_000, 50, 100);
        clock.sample(2_000, 50, 100);
        let window = clock.take_window();
        // Exactly 50 percent is the 50-80 bucket, not <50.
        assert_eq!(window.buckets_ms, [0, 1_000, 0, 0, 1_000]);
        let text = kept_ceiling_text(&window);
        assert!(text.contains("kept_ceiling_pct=50.0"), "{text}");
        assert!(text.contains("kept_sampled_s=2.0"), "{text}");
    }

    #[test]
    fn kept_gap_is_not_time_anywhere_and_closes_the_episode() {
        let mut clock = KeptClock::new();
        clock.sample(0, 100, 100);
        clock.sample(500, 100, 100);
        clock.sample(5_000, 100, 100);
        clock.sample(5_500, 100, 100);
        let window = clock.take_window();
        assert_eq!(window.gap_ms, 4_500);
        assert_eq!(window.buckets_ms[4], 1_000);
        assert_eq!(window.episodes, 2);
    }

    #[test]
    fn kept_without_a_limit_is_not_headroom() {
        let mut clock = KeptClock::new();
        clock.sample(0, 10, 0);
        clock.sample(1_000, 10, 0);
        let window = clock.take_window();
        assert_eq!(window.no_limit_ms, 1_000);
        assert_eq!(window.buckets_ms, [0; 5]);
        let text = kept_ceiling_text(&window);
        assert!(text.contains("kept_ceiling_pct=na"), "{text}");
        assert!(text.contains("kept_no_limit_s=1.0"), "{text}");
    }

    #[test]
    fn kept_episode_crossing_the_window_keeps_counting() {
        let mut clock = KeptClock::new();
        clock.sample(0, 100, 100);
        clock.sample(1_000, 100, 100);
        let first = clock.take_window();
        assert_eq!(first.episode_max_ms, 1_000);
        assert_eq!(first.episodes, 1);
        clock.sample(2_000, 100, 100);
        let second = clock.take_window();
        assert_eq!(second.episode_max_ms, 2_000);
        assert_eq!(second.episodes, 0);
    }

    #[test]
    fn kept_repeated_samples_at_one_instant_add_no_time() {
        let mut clock = KeptClock::new();
        clock.sample(100, 100, 100);
        clock.sample(100, 100, 100);
        clock.sample(100, 100, 100);
        let window = clock.take_window();
        assert_eq!(window.buckets_ms, [0; 5]);
        let text = kept_ceiling_text(&window);
        assert!(text.contains("kept_ceiling_pct=na"), "{text}");
    }
}
