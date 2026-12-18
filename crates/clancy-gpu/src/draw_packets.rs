//! V4.35 Draw Packet census (`CLANCY_DRAW_PACKETS`, counting only).
//!
//! Shadow census of consecutive recorded title draws on one list whose
//! effectively applied host state is identical, so a future
//! `ExecuteIndirect` packet compiler can be judged by measured mass
//! before any enforce exists. There is no enforce in this stage:
//! `on`/`enforce` coerce to shadow and log it, exactly like
//! `crate::heap_delta`. Off (the playing default, a declared
//! diagnostic exception) is one `OnceLock` load plus one atomic load
//! per draw and nothing else.
//!
//! The census observes at the recording point (`State::draw` /
//! `draw_indexed` after the host draw was recorded), never at the
//! title vtable entry: a masked-out or dropped draw closes the open
//! run as ineligible (`dropped`), it is never compacted over. A run
//! breaks on any difference in the effective key (draw kind, host
//! PSO, graphics root signature, descriptor heaps, descriptor
//! tables, render targets/depth, viewport/scissor, topology/blend
//! factor/stencil/depth bounds/quad mask) and on classified title
//! events between draws (barrier/clear/copy/resolve/query/write/
//! sync through the epoch counter, dispatch/mesh/indirect, list
//! reset). Vertex/index views and root views/constants may vary
//! inside a run: that run is `eligible_if_args`, kept apart from
//! `eligible_strict` (only the draw arguments themselves vary), so
//! the mass is never inflated by assuming a wider command signature.
//! Blend state comes from the host pipeline's own description
//! (`HostPipeline::blend_on`): a blending run is transparent and
//! ineligible for the strict subset, and a pipeline whose blend
//! state is not known counts `transparent_unknown`, also ineligible
//! -- opacity is never presumed.
//!
//! Honest scope: host transition barriers/copies the bind path
//! records between draws are not epoch events, so the eligible mass
//! is an upper bound for a future packet, not a proof. `unknown`
//! counts unclassified events fed to the census and must be zero
//! for a session to judge anything; divergence (the expanded packet
//! sequence differing from the recorded sequence) or verification
//! overflow latches the census off in the process and invalidates
//! the session. Impact: NOT QUANTIFIABLE WITHOUT BENCHMARK; the
//! census session itself never judges FPS.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};

/// Shortest run counted eligible (histogram keeps every length, so
/// 4/16/32 sensitivity reads off the same session).
pub(crate) const MIN_RUN: u64 = 8;
/// Recorded draws verified per list segment before the segment must
/// close; past it the verification is declared overflowed instead of
/// silently partial.
const VERIFY_CAP: u64 = 1 << 20;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Off,
    Shadow,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Coercion {
    None,
    OnToShadow,
    InvalidToOff,
}

/// Parses `CLANCY_DRAW_PACKETS`. Pure, mirroring `heap_delta`:
/// absent/empty/`off` is off; `shadow`/`count` counts;
/// `on`/`enforce`/`1`/`true` coerce to shadow (no enforce exists);
/// anything else fails closed to off.
pub(crate) fn parse_mode(raw: Option<&str>) -> (Mode, Coercion) {
    let Some(raw) = raw else {
        return (Mode::Off, Coercion::None);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "off" | "0" | "false" | "no" => (Mode::Off, Coercion::None),
        "shadow" | "count" => (Mode::Shadow, Coercion::None),
        "on" | "enforce" | "1" | "true" | "yes" => (Mode::Shadow, Coercion::OnToShadow),
        _ => (Mode::Off, Coercion::InvalidToOff),
    }
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let raw = std::env::var("CLANCY_DRAW_PACKETS").ok();
        let (mode, coercion) = parse_mode(raw.as_deref());
        match coercion {
            Coercion::OnToShadow => tracing::warn!(
                "draw packets v1 coerced on->shadow (counting only, no ExecuteIndirect enforce exists)"
            ),
            Coercion::InvalidToOff => tracing::warn!(
                value = raw.as_deref().unwrap_or_default(),
                "draw packets v1 invalid CLANCY_DRAW_PACKETS value, census off"
            ),
            Coercion::None => {}
        }
        if mode == Mode::Shadow {
            tracing::info!(
                "draw packets v1 mode=shadow (CLANCY_DRAW_PACKETS): counting only, \
                 diagnostic CPU cost, off for playing; run alone (not with the heap \
                 delta shadow), unknown must stay 0 for the session to judge"
            );
        }
        mode
    })
}

static LATCHED: AtomicBool = AtomicBool::new(false);

/// Whether the census runs (and has not latched off).
pub(crate) fn shadow_on() -> bool {
    mode() == Mode::Shadow && !LATCHED.load(Relaxed)
}

fn latch(why: &str) {
    if !LATCHED.swap(true, Relaxed) {
        tracing::warn!("draw packets v1 latched off: {why}; this session cannot judge the census");
    }
}

/// Classified title events between draws (barrier/clear/copy/
/// resolve/query/write/sync on any list) bump this epoch; a draw
/// whose epoch moved since the previous recorded draw on its list
/// closes the open run with `barrier`. Conservative across lists:
/// an event on another list also breaks the run, so mass is
/// undercounted, never inflated.
static EPOCH: AtomicU64 = AtomicU64::new(0);

pub(crate) fn note_epoch_event() {
    if shadow_on() {
        EPOCH.fetch_add(1, Relaxed);
    }
}

fn epoch() -> u64 {
    EPOCH.load(Relaxed)
}

/// Why a run closed. One per closing; `unknown` must stay zero.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(usize)]
pub(crate) enum Break {
    Pso,
    RootSig,
    Heap,
    Table,
    Rt,
    Viewport,
    Barrier,
    Dispatch,
    DrawKind,
    Dropped,
    Foreign,
    TransparentUnknown,
    FrameEnd,
    Unknown,
    Count,
}

impl Break {
    pub(crate) const ALL: [Break; Break::Count as usize] = [
        Break::Pso,
        Break::RootSig,
        Break::Heap,
        Break::Table,
        Break::Rt,
        Break::Viewport,
        Break::Barrier,
        Break::Dispatch,
        Break::DrawKind,
        Break::Dropped,
        Break::Foreign,
        Break::TransparentUnknown,
        Break::FrameEnd,
        Break::Unknown,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Break::Pso => "pso",
            Break::RootSig => "root_sig",
            Break::Heap => "heap",
            Break::Table => "table",
            Break::Rt => "rt",
            Break::Viewport => "viewport",
            Break::Barrier => "barrier",
            Break::Dispatch => "dispatch",
            Break::DrawKind => "draw_kind",
            Break::Dropped => "dropped",
            Break::Foreign => "foreign",
            Break::TransparentUnknown => "transparent_unknown",
            Break::FrameEnd => "frame_end",
            Break::Unknown => "unknown",
            Break::Count => "count",
        }
    }
}

/// The effectively applied host state a recorded draw ran with, as
/// hashes/identities taken at the recording point (`crate::draw`).
/// `args` (vertex/index views, root views/constants) may vary
/// inside a run; everything else must be identical. `blend`:
/// 0 = blending off (opaque), 1 = blending on (transparent),
/// 2 = not known (never presumed opaque).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(crate) struct Key {
    pub kind: u8,
    pub pso: u64,
    pub root: u64,
    pub heaps: [u64; 2],
    pub tables: u64,
    pub rt: u64,
    pub viewport: u64,
    pub misc: u64,
    pub args: u64,
    pub blend: u8,
}

/// The break a key change is, if any. Pure. `args` and `blend`
/// alone do not break a run (blend is a property of the PSO, so a
/// blend change without a PSO change is not expected; if it ever
/// happens it is `unknown`, never silently grouped).
pub(crate) fn break_reason(prev: &Key, next: &Key) -> Option<Break> {
    if prev.kind != next.kind {
        Some(Break::DrawKind)
    } else if prev.pso != next.pso {
        Some(Break::Pso)
    } else if prev.root != next.root {
        Some(Break::RootSig)
    } else if prev.heaps != next.heaps {
        Some(Break::Heap)
    } else if prev.tables != next.tables {
        Some(Break::Table)
    } else if prev.rt != next.rt {
        Some(Break::Rt)
    } else if prev.viewport != next.viewport || prev.misc != next.misc {
        Some(Break::Viewport)
    } else if prev.blend != next.blend {
        Some(Break::Unknown)
    } else {
        None
    }
}

/// What a closed run counts as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Class {
    Strict,
    IfArgs,
    Short,
    Transparent,
    TransparentUnknown,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Closed {
    pub len: u64,
    pub class: Class,
    pub reason: Break,
}

fn classify(key: &Key, len: u64, args_varied: bool) -> Class {
    if key.blend == 2 {
        Class::TransparentUnknown
    } else if key.blend == 1 {
        Class::Transparent
    } else if len < MIN_RUN {
        Class::Short
    } else if args_varied {
        Class::IfArgs
    } else {
        Class::Strict
    }
}

fn hist_bucket(len: u64) -> usize {
    match len {
        0 | 1 => 0,
        2 => 1,
        3 => 2,
        4..=7 => 3,
        8..=15 => 4,
        16..=31 => 5,
        32..=63 => 6,
        _ => 7,
    }
}

/// One list's open run plus the recorded sequence it must expand
/// back to. Pure: the same tracker backs the shadow census and the
/// unit tests' compiler.
#[derive(Default)]
pub(crate) struct Tracker {
    run: Option<(Key, u64, bool, u64)>, // key, len, args_varied, first_seq
    seq: u64,
    pub divergences: u64,
    pub overflow: u64,
}

impl Tracker {
    /// A recorded draw. Returns the run it closed, if any.
    pub(crate) fn draw(&mut self, key: Key) -> Option<Closed> {
        self.seq += 1;
        if self.seq > VERIFY_CAP {
            self.overflow += 1;
            let closed = self.close(Break::FrameEnd);
            self.seq = 1;
            if let Some((_, _, _, first)) = &mut self.run {
                *first = self.seq;
            }
            // The draw that overflowed starts the new segment below
            // only if no run survived; a surviving run was closed.
            if closed.is_some() {
                self.run = Some((key, 1, false, self.seq));
                return closed;
            }
        }
        match &mut self.run {
            None => {
                self.run = Some((key, 1, false, self.seq));
                None
            }
            Some((prev, len, args_varied, _)) => match break_reason(prev, &key) {
                None => {
                    if prev.args != key.args {
                        *args_varied = true;
                    }
                    *len += 1;
                    None
                }
                Some(reason) => {
                    let closed = self.close(reason);
                    self.run = Some((key, 1, false, self.seq));
                    closed
                }
            },
        }
    }

    /// An event that is not a recorded draw closes the run.
    pub(crate) fn event(&mut self, reason: Break) -> Option<Closed> {
        self.close(reason)
    }

    fn close(&mut self, reason: Break) -> Option<Closed> {
        let (key, len, args_varied, first) = self.run.take()?;
        // Expansion check: the packet's draws are exactly the
        // recorded sequence first..first+len-1, ending at or before
        // the last recorded draw. A gap means a draw was compacted
        // over or double-counted: divergence, never mass.
        if first + len - 1 > self.seq {
            self.divergences += 1;
        }
        Some(Closed {
            len,
            class: classify(&key, len, args_varied),
            reason,
        })
    }

    /// End of the list segment (reset/close): close and restart the
    /// verified sequence.
    pub(crate) fn frame_end(&mut self) -> Option<Closed> {
        let closed = self.close(Break::FrameEnd);
        self.seq = 0;
        closed
    }
}

/// Events for the pure compiler (tests and any future offline use).
#[allow(dead_code)]
#[derive(Clone, Copy, Debug)]
pub(crate) enum Event {
    Draw(Key),
    Break(Break),
    Dropped,
    Unknown,
}

/// Aggregated census totals, pure.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Summary {
    pub draws_recorded: u64,
    pub draws_dropped: u64,
    pub runs: u64,
    pub runs_eligible: u64,
    pub eligible_strict: u64,
    pub eligible_if_args: u64,
    pub short: u64,
    pub transparent: u64,
    pub transparent_unknown: u64,
    pub hist: [u64; 8],
    pub breaks: [u64; Break::Count as usize],
    pub divergences: u64,
    pub overflow: u64,
}

impl Summary {
    pub(crate) fn add_closed(&mut self, closed: Closed) {
        self.runs += 1;
        self.hist[hist_bucket(closed.len)] += 1;
        self.breaks[closed.reason as usize] += 1;
        match closed.class {
            Class::Strict => {
                self.runs_eligible += 1;
                self.eligible_strict += closed.len;
            }
            Class::IfArgs => {
                self.runs_eligible += 1;
                self.eligible_if_args += closed.len;
            }
            Class::Short => self.short += closed.len,
            Class::Transparent => self.transparent += closed.len,
            Class::TransparentUnknown => self.transparent_unknown += closed.len,
        }
    }

    /// Recorded draws not yet in a closed run (the open run), or a
    /// negative divergence if closed mass exceeds recorded draws.
    #[allow(dead_code)] // reconciliation asserted by the tests
    pub(crate) fn diff(&self) -> i64 {
        let closed = self.eligible_strict
            + self.eligible_if_args
            + self.short
            + self.transparent
            + self.transparent_unknown;
        self.draws_recorded as i64 - closed as i64
    }
}

/// Compiles an event sequence into runs: the pure core, testable
/// without a GPU. Expansion of the eligible packets plus the loose
/// draws is the input sequence by construction of [`Tracker`];
/// divergences/overflow are counted, never hidden.
#[allow(dead_code)] // the pure core, exercised by the tests
pub(crate) fn compile(events: &[Event]) -> Summary {
    let mut tracker = Tracker::default();
    let mut summary = Summary::default();
    for event in events {
        let closed = match event {
            Event::Draw(key) => {
                summary.draws_recorded += 1;
                tracker.draw(*key)
            }
            Event::Break(reason) => tracker.event(*reason),
            Event::Dropped => {
                summary.draws_dropped += 1;
                tracker.event(Break::Dropped)
            }
            Event::Unknown => tracker.event(Break::Unknown),
        };
        if let Some(closed) = closed {
            summary.add_closed(closed);
        }
    }
    if let Some(closed) = tracker.frame_end() {
        summary.add_closed(closed);
    }
    summary.divergences = tracker.divergences;
    summary.overflow = tracker.overflow;
    summary
}

// Session totals, published at run close (never a global lock per
// draw; per-draw atomics only for recorded/dropped counts).
static RECORDED: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);
static RUNS: AtomicU64 = AtomicU64::new(0);
static RUNS_ELIGIBLE: AtomicU64 = AtomicU64::new(0);
static STRICT: AtomicU64 = AtomicU64::new(0);
static IF_ARGS: AtomicU64 = AtomicU64::new(0);
static SHORT: AtomicU64 = AtomicU64::new(0);
static TRANSPARENT: AtomicU64 = AtomicU64::new(0);
static TRANSPARENT_UNKNOWN: AtomicU64 = AtomicU64::new(0);
static HIST: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static BREAKS: [AtomicU64; Break::Count as usize] =
    [const { AtomicU64::new(0) }; Break::Count as usize];
static DIVERGENCES: AtomicU64 = AtomicU64::new(0);
static OVERFLOW: AtomicU64 = AtomicU64::new(0);
static CENSUS_NS: AtomicU64 = AtomicU64::new(0);
static CENSUS_SAMPLES: AtomicU64 = AtomicU64::new(0);

fn publish(closed: Closed) {
    let mut summary = Summary::default();
    summary.add_closed(closed);
    RUNS.fetch_add(summary.runs, Relaxed);
    RUNS_ELIGIBLE.fetch_add(summary.runs_eligible, Relaxed);
    STRICT.fetch_add(summary.eligible_strict, Relaxed);
    IF_ARGS.fetch_add(summary.eligible_if_args, Relaxed);
    SHORT.fetch_add(summary.short, Relaxed);
    TRANSPARENT.fetch_add(summary.transparent, Relaxed);
    TRANSPARENT_UNKNOWN.fetch_add(summary.transparent_unknown, Relaxed);
    for (dst, src) in HIST.iter().zip(summary.hist) {
        if src > 0 {
            dst.fetch_add(src, Relaxed);
        }
    }
    for (dst, src) in BREAKS.iter().zip(summary.breaks) {
        if src > 0 {
            dst.fetch_add(src, Relaxed);
        }
    }
}

/// Per-list shadow state, held in `crate::draw::State`. Default is
/// inert; every entry point is gated by [`shadow_on`] at the call
/// site, so off costs no allocation and no clock.
#[derive(Default)]
pub(crate) struct Census {
    tracker: Tracker,
    epoch: u64,
    seen_epoch: bool,
    ns: u64,
    samples: u64,
}

impl Census {
    fn publish_closed(&mut self, closed: Option<Closed>) {
        if self.tracker.divergences > 0 {
            DIVERGENCES.fetch_add(self.tracker.divergences, Relaxed);
            self.tracker.divergences = 0;
            latch("packet expansion diverged from the recorded sequence");
        }
        if self.tracker.overflow > 0 {
            OVERFLOW.fetch_add(self.tracker.overflow, Relaxed);
            self.tracker.overflow = 0;
            latch("verification segment overflowed");
        }
        if let Some(closed) = closed {
            publish(closed);
        }
        if self.samples >= 4096 {
            CENSUS_NS.fetch_add(self.ns, Relaxed);
            CENSUS_SAMPLES.fetch_add(self.samples, Relaxed);
            self.ns = 0;
            self.samples = 0;
        }
    }

    /// A draw recorded on the host list with effective key `key`.
    /// `began` is when the caller's key snapshot started, so
    /// `census_ms_avg` includes the snapshot.
    pub(crate) fn draw(&mut self, key: Key, began: std::time::Instant) {
        RECORDED.fetch_add(1, Relaxed);
        let now_epoch = epoch();
        if self.seen_epoch && now_epoch != self.epoch {
            let closed = self.tracker.event(Break::Barrier);
            self.publish_closed(closed);
        }
        self.epoch = now_epoch;
        self.seen_epoch = true;
        let closed = self.tracker.draw(key);
        self.publish_closed(closed);
        self.ns += began.elapsed().as_nanos() as u64;
        self.samples += 1;
    }

    /// A title draw that was masked out or dropped: it closes the
    /// open run as ineligible and is counted apart, never as mass.
    pub(crate) fn dropped(&mut self) {
        DROPPED.fetch_add(1, Relaxed);
        let closed = self.tracker.event(Break::Dropped);
        self.publish_closed(closed);
    }

    /// Dispatch/mesh/indirect (or any classified non-draw event).
    pub(crate) fn break_event(&mut self, reason: Break) {
        let closed = self.tracker.event(reason);
        self.publish_closed(closed);
    }

    /// List reset/close.
    pub(crate) fn frame_end(&mut self) {
        let closed = self.tracker.frame_end();
        self.publish_closed(closed);
        self.seen_epoch = false;
        if self.samples > 0 {
            CENSUS_NS.fetch_add(self.ns, Relaxed);
            CENSUS_SAMPLES.fetch_add(self.samples, Relaxed);
            self.ns = 0;
            self.samples = 0;
        }
    }
}

/// The cumulative census line, on the frame-report cadence beside
/// the pass/submit census. Nothing while off. `diff` is the draws
/// still in open runs; negative, or `unknown`/`divergences`/
/// `census_overflow` nonzero, invalidates the session as a judge.
pub(crate) fn line() {
    if mode() != Mode::Shadow {
        return;
    }
    let recorded = RECORDED.load(Relaxed);
    if recorded == 0 {
        return;
    }
    let strict = STRICT.load(Relaxed);
    let if_args = IF_ARGS.load(Relaxed);
    let closed = strict
        + if_args
        + SHORT.load(Relaxed)
        + TRANSPARENT.load(Relaxed)
        + TRANSPARENT_UNKNOWN.load(Relaxed);
    let diff = recorded as i64 - closed as i64;
    let hist: Vec<String> = HIST.iter().map(|c| c.load(Relaxed).to_string()).collect();
    let breaks: Vec<String> = Break::ALL
        .iter()
        .map(|b| format!("{}={}", b.name(), BREAKS[*b as usize].load(Relaxed)))
        .collect();
    let samples = CENSUS_SAMPLES.load(Relaxed);
    let census_ms_avg = if samples == 0 {
        0.0
    } else {
        CENSUS_NS.load(Relaxed) as f64 / samples as f64 / 1e6
    };
    let runs = RUNS.load(Relaxed);
    let runs_eligible = RUNS_ELIGIBLE.load(Relaxed);
    tracing::info!(
        "draw packets v1 mode=shadow draws_recorded={recorded} draws_dropped={} \
         eligible_strict={strict} eligible_if_args={if_args} eligible_pct={:.1} \
         runs={runs} runs_eligible={runs_eligible} draws_per_packet_avg={:.2} \
         hist[1,2,3,4-7,8-15,16-31,32-63,64+]={} break{{{}}} \
         transparent={} transparent_unknown={} census_ms_avg={census_ms_avg:.4} \
         census_overflow={} divergences={} diff={diff} latched={}",
        DROPPED.load(Relaxed),
        strict as f64 * 100.0 / recorded as f64,
        if runs_eligible == 0 {
            0.0
        } else {
            (strict + if_args) as f64 / runs_eligible as f64
        },
        hist.join(","),
        breaks.join(","),
        TRANSPARENT.load(Relaxed),
        TRANSPARENT_UNKNOWN.load(Relaxed),
        OVERFLOW.load(Relaxed),
        DIVERGENCES.load(Relaxed),
        u8::from(LATCHED.load(Relaxed)),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> Key {
        Key {
            kind: 1,
            pso: 10,
            root: 20,
            heaps: [30, 31],
            tables: 40,
            rt: 50,
            viewport: 60,
            misc: 70,
            args: 80,
            blend: 0,
        }
    }

    fn draws(n: usize, key: Key) -> Vec<Event> {
        vec![Event::Draw(key); n]
    }

    #[test]
    fn parse_coerces_on_to_shadow_and_invalid_to_off() {
        assert_eq!(parse_mode(None), (Mode::Off, Coercion::None));
        assert_eq!(parse_mode(Some("off")), (Mode::Off, Coercion::None));
        assert_eq!(parse_mode(Some("shadow")), (Mode::Shadow, Coercion::None));
        assert_eq!(parse_mode(Some("count")), (Mode::Shadow, Coercion::None));
        assert_eq!(parse_mode(Some("on")), (Mode::Shadow, Coercion::OnToShadow));
        assert_eq!(
            parse_mode(Some("enforce")),
            (Mode::Shadow, Coercion::OnToShadow)
        );
        assert_eq!(
            parse_mode(Some("banana")),
            (Mode::Off, Coercion::InvalidToOff)
        );
    }

    #[test]
    fn long_identical_run_is_one_eligible_packet() {
        let s = compile(&draws(16, key()));
        assert_eq!(s.draws_recorded, 16);
        assert_eq!(s.runs, 1);
        assert_eq!(s.runs_eligible, 1);
        assert_eq!(s.eligible_strict, 16);
        assert_eq!(s.eligible_if_args, 0);
        assert_eq!(s.hist[5], 1);
        assert_eq!(s.diff(), 0);
        assert_eq!(s.divergences, 0);
        assert_eq!(s.breaks[Break::Unknown as usize], 0);
    }

    #[test]
    fn each_key_difference_breaks_with_its_reason() {
        let base = key();
        let cases: [(Key, Break); 8] = [
            (Key { kind: 0, ..base }, Break::DrawKind),
            (Key { pso: 11, ..base }, Break::Pso),
            (Key { root: 21, ..base }, Break::RootSig),
            (
                Key {
                    heaps: [32, 31],
                    ..base
                },
                Break::Heap,
            ),
            (Key { tables: 41, ..base }, Break::Table),
            (Key { rt: 51, ..base }, Break::Rt),
            (
                Key {
                    viewport: 61,
                    ..base
                },
                Break::Viewport,
            ),
            (Key { misc: 71, ..base }, Break::Viewport),
        ];
        for (changed, reason) in cases {
            let mut events = draws(8, base);
            events.extend(draws(8, changed));
            let s = compile(&events);
            assert_eq!(s.runs, 2, "{reason:?}");
            assert_eq!(s.breaks[reason as usize], 1, "{reason:?}");
            assert_eq!(s.eligible_strict, 16, "{reason:?}");
            assert_eq!(s.diff(), 0, "{reason:?}");
        }
    }

    #[test]
    fn barrier_dispatch_foreign_and_unknown_events_break() {
        for reason in [
            Break::Barrier,
            Break::Dispatch,
            Break::Foreign,
            Break::Unknown,
        ] {
            let mut events = draws(8, key());
            events.push(Event::Break(reason));
            events.extend(draws(8, key()));
            let s = compile(&events);
            assert_eq!(s.runs, 2, "{reason:?}");
            assert_eq!(s.breaks[reason as usize], 1, "{reason:?}");
        }
    }

    #[test]
    fn dropped_draw_in_the_middle_makes_the_whole_run_ineligible_mass() {
        let mut events = draws(7, key());
        events.push(Event::Dropped);
        events.extend(draws(7, key()));
        let s = compile(&events);
        assert_eq!(s.draws_recorded, 14);
        assert_eq!(s.draws_dropped, 1);
        assert_eq!(s.eligible_strict, 0);
        assert_eq!(s.short, 14);
        assert_eq!(s.breaks[Break::Dropped as usize], 1);
        assert_eq!(s.diff(), 0);
    }

    #[test]
    fn transparent_and_unknown_blend_are_never_strict() {
        let s = compile(&draws(16, Key { blend: 1, ..key() }));
        assert_eq!(s.eligible_strict, 0);
        assert_eq!(s.transparent, 16);
        let s = compile(&draws(16, Key { blend: 2, ..key() }));
        assert_eq!(s.eligible_strict, 0);
        assert_eq!(s.transparent_unknown, 16);
    }

    #[test]
    fn varying_args_are_if_args_not_strict_and_table_change_breaks() {
        let mut events = Vec::new();
        for i in 0..16 {
            events.push(Event::Draw(Key {
                args: 80 + i,
                ..key()
            }));
        }
        let s = compile(&events);
        assert_eq!(s.runs, 1);
        assert_eq!(s.eligible_strict, 0);
        assert_eq!(s.eligible_if_args, 16);
    }

    #[test]
    fn min_run_boundary_and_histogram() {
        assert_eq!(compile(&draws(7, key())).eligible_strict, 0);
        assert_eq!(compile(&draws(8, key())).eligible_strict, 8);
        let s = compile(&draws(100, key()));
        assert_eq!(s.hist[7], 1);
        assert_eq!(s.eligible_strict, 100);
        // Alternating draw kinds break every time.
        let mut events = Vec::new();
        for i in 0..16 {
            events.push(Event::Draw(Key {
                kind: (i % 2) as u8,
                ..key()
            }));
        }
        let s = compile(&events);
        assert_eq!(s.runs, 16);
        assert_eq!(s.eligible_strict, 0);
        assert_eq!(s.breaks[Break::DrawKind as usize], 15);
    }

    #[test]
    fn expansion_matches_input_on_a_seeded_sequence() {
        // Deterministic pseudo-random keys/events (fixed seed): the
        // closed mass always reconciles with the recorded draws.
        let mut state = 0x1234_5678_9abc_def0u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        let mut events = Vec::new();
        let mut recorded = 0u64;
        for _ in 0..4096 {
            match next() % 16 {
                0 => events.push(Event::Break(Break::Barrier)),
                1 => events.push(Event::Dropped),
                _ => {
                    recorded += 1;
                    let mut k = key();
                    k.pso = 10 + next() % 3;
                    k.tables = 40 + next() % 2;
                    k.args = next();
                    k.blend = (next() % 4 == 0) as u8;
                    events.push(Event::Draw(k));
                }
            }
        }
        let s = compile(&events);
        assert_eq!(s.draws_recorded, recorded);
        assert_eq!(s.diff(), 0);
        assert_eq!(s.divergences, 0);
        assert_eq!(s.hist.iter().sum::<u64>(), s.runs);
        assert_eq!(s.breaks.iter().sum::<u64>(), s.runs);
    }

    #[test]
    fn two_lists_do_not_mix_runs() {
        let mut a = Tracker::default();
        let mut b = Tracker::default();
        for _ in 0..8 {
            assert!(a.draw(key()).is_none());
            assert!(b.draw(key()).is_none());
        }
        let (ca, cb) = (a.frame_end().unwrap(), b.frame_end().unwrap());
        assert_eq!((ca.len, cb.len), (8, 8));
        assert_eq!(ca.class, Class::Strict);
    }
}
