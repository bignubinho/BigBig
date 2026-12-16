//! Upload-queue latency counters and the velocity-adaptive mip
//! drain (`CLANCY_UPLOAD_LATENCY_STATS`, `CLANCY_MIPS_SPEED_PREFETCH`,
//! both opt-in OFF, vodkafps-c).
//!
//! Audit fact this answers: mip uploads already have a separate
//! D3D12 copy queue (`CLANCY_MIPS_COPY_QUEUE`, lone uploads over a
//! 1 MiB aggregate gate), but the graphics queue is put behind the
//! copies in the same submission (`Host::behind_copies` before
//! phase C), so routing parallelises the copy engine, it does not
//! make a texture arrive a frame earlier. What was missing is the
//! number: how long a routed drain's fence actually takes, how
//! much eligible work the byte gate / partitioning leaves on the
//! graphics list, and whether either correlates with camera speed.
//!
//! Latency here is an upper bound by construction: a routed drain
//! stamps the copy-fence value the graphics queue waits for, and
//! the next drains poll `GetCompletedValue`; the recorded latency
//! is send-to-first-poll-that-saw-it-done, so it includes up to
//! one submission interval of polling granularity and any earlier
//! copy-queue work signalled under the same fence value. It is a
//! comparison number between A/B sides, not a GPU timestamp.
//!
//! Speed is the title camera's world position delta
//! (`crate::dlssfg::latest_camera`, matrix row 3) between drains,
//! EMA-smoothed with enter/exit hysteresis. The world unit is not
//! calibrated here: the stats line reports the observed speed
//! distribution so the thresholds below can be judged against a
//! driven route before anyone trusts them. There is no spatial
//! prefetch: a queued mip op carries handle/frame/bytes, no world
//! position, so "prefetch by velocity" can only mean draining
//! earlier and routing more while fast (the host lowers the copy
//! gate and doubles a set drain budget), never choosing textures
//! ahead of the car. That choice needs positions the queue does
//! not have; inventing them from handles would be guessing.
//!
//! Off (both flags): the host never calls in, no clock is read, no
//! camera is sampled. Stats alone change no behaviour; they are
//! meant to ride on both sides of the prefetch A/B.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// The copy-queue byte gate while fast under
/// `CLANCY_MIPS_SPEED_PREFETCH`: a quarter of the usual 1 MiB
/// (`crate::host::MIPS_COPY_MIN_BYTES`), so smaller routed drains
/// leave the graphics list while the camera is moving fast. The
/// fence and the two extra graphics lists are the fixed cost this
/// spends more often; the latency counters are the judge.
pub(crate) const FAST_GATE_BYTES: u64 = 256 << 10;

/// EMA speed (world units/s, uncalibrated) at or above which the
/// drain counts as fast, and below which it stops counting fast.
/// The gap is hysteresis: a speed hovering at one threshold must
/// not flip the gate and budget every drain.
const FAST_ENTER: f32 = 12.0;
const FAST_EXIT: f32 = 8.0;
/// A sampled speed above this is a camera cut/teleport, not
/// motion: discarded and counted, never fed to the EMA.
const TELEPORT_SPEED: f32 = 250.0;
/// Pending routed drains kept for latency polling; past it the
/// oldest is dropped and counted (a backlog that large is itself
/// the finding, and the counters must not grow without bound).
const PENDING_CAP: usize = 512;
/// Latency histogram edges in microseconds; one bucket past the
/// last edge.
const LATENCY_EDGES_US: [u64; 7] = [500, 1_000, 2_000, 4_000, 8_000, 16_000, 32_000];

pub(crate) fn stats_on() -> bool {
    crate::perf_flags::upload_latency_stats()
}

pub(crate) fn prefetch_on() -> bool {
    crate::perf_flags::mips_speed_prefetch()
}

/// The byte gate for one drain: the fast gate only while fast
/// under the prefetch flag, the caller's base gate otherwise.
pub(crate) fn gate_bytes(base: u64, fast: bool, prefetch: bool) -> u64 {
    if fast && prefetch { FAST_GATE_BYTES.min(base) } else { base }
}

fn latency_bucket(us: u64) -> usize {
    LATENCY_EDGES_US.iter().position(|&edge| us < edge).unwrap_or(LATENCY_EDGES_US.len())
}

/// Camera-speed tracker: position samples in, EMA speed and the
/// hysteresis fast state out. Pure over `(position, elapsed)` so
/// the cut/teleport/stopped cases are unit-tested without a title.
#[derive(Default)]
struct SpeedTracker {
    prev: Option<([f32; 3], Duration)>,
    ema: Option<f32>,
    fast: bool,
    teleports: u64,
}

impl SpeedTracker {
    /// One position sample at `at` (any monotonic clock). Returns
    /// the sampled speed where one was measured.
    fn sample(&mut self, pos: [f32; 3], at: Duration) -> Option<f32> {
        if !pos.iter().all(|v| v.is_finite()) {
            self.prev = None;
            return None;
        }
        let Some((prev_pos, prev_at)) = self.prev else {
            self.prev = Some((pos, at));
            return None;
        };
        let dt = at.saturating_sub(prev_at);
        if dt < Duration::from_millis(2) {
            // Same simulation frame sampled twice: keep the older
            // stamp so the next move is measured over the whole
            // interval, not a near-zero one.
            return None;
        }
        if dt > Duration::from_millis(500) {
            // A pause, a load, a menu: no speed across it.
            self.prev = Some((pos, at));
            return None;
        }
        let dist = (0..3).map(|i| (pos[i] - prev_pos[i]).powi(2)).sum::<f32>().sqrt();
        if dist == 0.0 && dt <= Duration::from_millis(50) {
            // Not moved yet this frame; wait for the move (above)
            // unless it stays stopped long enough to be a stop
            // (then zero-speed samples decay the EMA out of fast).
            return None;
        }
        self.prev = Some((pos, at));
        let speed = dist / dt.as_secs_f32();
        if !speed.is_finite() || speed > TELEPORT_SPEED {
            self.teleports += 1;
            self.ema = None;
            self.fast = false;
            return None;
        }
        let ema = self.ema.map_or(speed, |e| e * 0.8 + speed * 0.2);
        self.ema = Some(ema);
        self.fast = if self.fast { ema >= FAST_EXIT } else { ema >= FAST_ENTER };
        Some(speed)
    }
}

struct Pending {
    fence: u64,
    sent: Instant,
    bytes: u64,
}

#[derive(Default)]
struct State {
    epoch: Option<Instant>,
    tracker: SpeedTracker,
    pending: VecDeque<Pending>,
    last_report: Option<Instant>,
    // Window counters, reset by each report line.
    speed_samples: u64,
    speed_sum: f64,
    speed_max: f32,
    no_camera: u64,
    fast_drains: u64,
    drains: u64,
    routed_drains: u64,
    routed_uploads: u64,
    routed_bytes: u64,
    fast_only_drains: u64,
    fast_only_bytes: u64,
    below_gate_drains: u64,
    below_gate_bytes: u64,
    partitioned_drains: u64,
    partitioned_bytes: u64,
    budget_scaled: u64,
    latency_n: u64,
    latency_sum_us: u64,
    latency_max_us: u64,
    latency_hist: [u64; LATENCY_EDGES_US.len() + 1],
    pending_dropped: u64,
    backlog_peak: u64,
    backlog_bytes_peak: u64,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    f(guard.get_or_insert_with(State::default))
}

impl State {
    fn resolve(&mut self, completed_fence: u64, now: Instant) {
        while let Some(front) = self.pending.front() {
            if front.fence > completed_fence {
                break;
            }
            let done = self.pending.pop_front().expect("front checked");
            let us = now.saturating_duration_since(done.sent).as_micros() as u64;
            self.latency_n += 1;
            self.latency_sum_us += us;
            self.latency_max_us = self.latency_max_us.max(us);
            self.latency_hist[latency_bucket(us)] += 1;
        }
    }

    fn report(&mut self, now: Instant) {
        let Some(last) = self.last_report else {
            self.last_report = Some(now);
            return;
        };
        if now.saturating_duration_since(last) < Duration::from_secs(5) {
            return;
        }
        self.last_report = Some(now);
        if !stats_on() {
            return;
        }
        let mb = |b: u64| b as f64 / 1e6;
        let avg_speed = if self.speed_samples > 0 {
            self.speed_sum / self.speed_samples as f64
        } else {
            0.0
        };
        let avg_latency_ms = if self.latency_n > 0 {
            self.latency_sum_us as f64 / self.latency_n as f64 / 1e3
        } else {
            0.0
        };
        tracing::info!(
            "upload queue (CLANCY_UPLOAD_LATENCY_STATS): drains {} (fast {}, budget scaled {}), \
             camera speed samples {} avg {:.1} max {:.1} ema {:.1} world-units/s (uncalibrated), \
             no-camera {}, teleports (session) {}; routed {} drains, {} uploads, {:.2} MB (only-by-fast-gate {} \
             drains, {:.2} MB); eligible left on graphics: below gate {} drains {:.2} MB, \
             partitioned {} drains {:.2} MB; routed fence latency resolved {} avg {:.2} ms max {:.2} ms \
             hist[<0.5,1,2,4,8,16,32,32+ms]={:?} (upper bound, polled per drain); backlog now {} \
             drains, peak {} drains {:.2} MB, dropped {}",
            self.drains,
            self.fast_drains,
            self.budget_scaled,
            self.speed_samples,
            avg_speed,
            self.speed_max,
            self.tracker.ema.unwrap_or(0.0),
            self.no_camera,
            self.tracker.teleports,
            self.routed_drains,
            self.routed_uploads,
            mb(self.routed_bytes),
            self.fast_only_drains,
            mb(self.fast_only_bytes),
            self.below_gate_drains,
            mb(self.below_gate_bytes),
            self.partitioned_drains,
            mb(self.partitioned_bytes),
            self.latency_n,
            avg_latency_ms,
            self.latency_max_us as f64 / 1e3,
            self.latency_hist,
            self.pending.len(),
            self.backlog_peak,
            mb(self.backlog_bytes_peak),
            self.pending_dropped,
        );
        // Reset the window; the tracker, EMA and pending queue are
        // state, not window counters.
        let tracker = std::mem::take(&mut self.tracker);
        let pending = std::mem::take(&mut self.pending);
        let epoch = self.epoch;
        let last_report = self.last_report;
        *self = State { epoch, tracker, pending, last_report, ..State::default() };
    }
}

/// One mip drain is starting: resolve routed latencies against the
/// copy fence's completed value, sample the camera, and say
/// whether the drain counts as fast. The host calls this only
/// with a flag on; with stats alone the answer changes nothing.
pub(crate) fn sample_drain(completed_fence: u64) -> bool {
    let now = Instant::now();
    let camera = crate::dlssfg::latest_camera();
    with_state(|s| {
        let epoch = *s.epoch.get_or_insert(now);
        s.resolve(completed_fence, now);
        s.drains += 1;
        match camera {
            Some(cam) => {
                let pos = [cam.matrix[3][0], cam.matrix[3][1], cam.matrix[3][2]];
                if let Some(speed) = s.tracker.sample(pos, now.saturating_duration_since(epoch)) {
                    s.speed_samples += 1;
                    s.speed_sum += f64::from(speed);
                    s.speed_max = s.speed_max.max(speed);
                }
            }
            None => s.no_camera += 1,
        }
        if s.tracker.fast {
            s.fast_drains += 1;
        }
        let fast = s.tracker.fast;
        s.report(now);
        fast
    })
}

/// A routed drain went to the copy queue and the graphics queue
/// waits for `fence` behind it (`Host::behind_copies`).
pub(crate) fn note_routed(fence: u64, uploads: u64, bytes: u64) {
    if !stats_on() {
        return;
    }
    with_state(|s| {
        s.routed_drains += 1;
        s.routed_uploads += uploads;
        s.routed_bytes += bytes;
        if s.pending.len() >= PENDING_CAP {
            s.pending.pop_front();
            s.pending_dropped += 1;
        }
        s.pending.push_back(Pending { fence, sent: Instant::now(), bytes });
        let backlog_bytes: u64 = s.pending.iter().map(|p| p.bytes).sum();
        s.backlog_peak = s.backlog_peak.max(s.pending.len() as u64);
        s.backlog_bytes_peak = s.backlog_bytes_peak.max(backlog_bytes);
    });
}

/// Eligible uploads stayed on the graphics list under the byte gate.
pub(crate) fn note_below_gate(bytes: u64) {
    if stats_on() {
        with_state(|s| {
            s.below_gate_drains += 1;
            s.below_gate_bytes += bytes;
        });
    }
}

/// Eligible uploads could not route: partitioned recording fails
/// closed to the graphics list (`CLANCY_MIPS_PARTITION`).
pub(crate) fn note_partitioned(bytes: u64) {
    if stats_on() {
        with_state(|s| {
            s.partitioned_drains += 1;
            s.partitioned_bytes += bytes;
        });
    }
}

/// A drain routed only because the fast gate is lower than the
/// base gate: the prefetch flag's marginal routed work.
pub(crate) fn note_fast_only_routed(bytes: u64) {
    if stats_on() {
        with_state(|s| {
            s.fast_only_drains += 1;
            s.fast_only_bytes += bytes;
        });
    }
}

/// A set drain budget was doubled for a fast drain.
pub(crate) fn note_budget_scaled() {
    if stats_on() {
        with_state(|s| s.budget_scaled += 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(ms: u64) -> Duration {
        Duration::from_millis(ms)
    }

    #[test]
    fn speed_is_distance_over_time_and_ema_smooths_it() {
        let mut t = SpeedTracker::default();
        assert_eq!(t.sample([0.0, 0.0, 0.0], at(0)), None, "first sample only stamps");
        // 3-4-5 triangle: 5 units in 100 ms = 50 units/s.
        assert_eq!(t.sample([3.0, 4.0, 0.0], at(100)), Some(50.0));
        assert!(t.fast, "50 is over the enter threshold");
        assert_eq!(t.sample([3.0, 4.0, 0.0], at(140)), None, "unmoved frame waits");
        // Stopped well past a frame from the stamp: a real zero.
        assert_eq!(t.sample([3.0, 4.0, 0.0], at(500)), Some(0.0));
    }

    #[test]
    fn fast_has_hysteresis() {
        let mut t = SpeedTracker::default();
        t.sample([0.0, 0.0, 0.0], at(0));
        // 1 unit per 100 ms = 10 units/s: under enter, never fast.
        for i in 1..=10 {
            t.sample([i as f32, 0.0, 0.0], at(i * 100));
        }
        assert!(!t.fast, "10 units/s never enters fast");
        // 2 units per 100 ms = 20: EMA crosses enter.
        let mut x = 10.0f32;
        for i in 11..=20 {
            x += 2.0;
            t.sample([x, 0.0, 0.0], at(i * 100));
        }
        assert!(t.fast, "20 units/s enters fast");
        // Back to 10: above exit, stays fast (no gate flapping).
        for i in 21..=40 {
            x += 1.0;
            t.sample([x, 0.0, 0.0], at(i * 100));
        }
        assert!(t.fast, "10 units/s is above the exit threshold");
        // Stopped: EMA decays under exit.
        for i in 41..=60 {
            t.sample([x, 0.0, 0.0], at(i * 100 + 300));
        }
        assert!(!t.fast, "stopped leaves fast");
    }

    #[test]
    fn teleports_and_pauses_are_not_speed() {
        let mut t = SpeedTracker::default();
        t.sample([0.0, 0.0, 0.0], at(0));
        assert_eq!(t.sample([1000.0, 0.0, 0.0], at(100)), None, "a cut is discarded");
        assert_eq!(t.teleports, 1);
        assert!(!t.fast);
        assert_eq!(t.sample([1001.0, 0.0, 0.0], at(5000)), None, "a pause measures nothing");
        assert_eq!(t.sample([f32::NAN, 0.0, 0.0], at(5100)), None, "non-finite resets");
        assert_eq!(t.sample([0.0, 0.0, 0.0], at(5200)), None, "and restamps");
    }

    #[test]
    fn the_fast_gate_needs_both_fast_and_the_flag() {
        let base = 1 << 20;
        assert_eq!(gate_bytes(base, false, true), base);
        assert_eq!(gate_bytes(base, true, false), base);
        assert_eq!(gate_bytes(base, true, true), FAST_GATE_BYTES);
        assert_eq!(gate_bytes(1 << 10, true, true), 1 << 10, "never above the base");
    }

    #[test]
    fn latency_resolves_in_fence_order_into_the_histogram() {
        let mut s = State::default();
        let t0 = Instant::now();
        for fence in 1..=3 {
            s.pending.push_back(Pending { fence, sent: t0, bytes: 10 });
        }
        s.resolve(2, t0 + Duration::from_micros(1500));
        assert_eq!(s.latency_n, 2, "only reached fences resolve");
        assert_eq!(s.pending.len(), 1);
        assert_eq!(s.latency_hist[2], 2, "1.5 ms lands in the 1-2 ms bucket");
        assert_eq!(s.latency_max_us, 1500);
        s.resolve(3, t0 + Duration::from_millis(40));
        assert_eq!(s.latency_hist[7], 1, "40 ms lands past the last edge");
        assert!(s.pending.is_empty());
    }
}
