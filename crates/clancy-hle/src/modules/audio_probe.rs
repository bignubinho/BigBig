//! `CLANCY_AUDIO_PROBE=1`: counters only, for measuring what the audio
//! paths cost on this processor before anyone moves work between
//! threads. Off (the default) nothing here runs: no clock is read on a
//! hot path, no counter moves, and behaviour is exactly as before.
//!
//! What it counts, all opt-in:
//! - APU (`super::apu`, the Opus/conversion decoder, already on four
//!   threads of ours by default): commands enqueued and executed, the
//!   enqueue-to-finish latency and the time inside `execute` (mean/max,
//!   microseconds), the deepest in-flight count seen, and how often the
//!   title polled and got `PENDING_RESULTS`.
//! - XMA (`super::audio`): decoder pump passes and their duration,
//!   voices active on the first round, and wake calls.
//! - DSP (`super::dsp`, the convolution still computed on the
//!   submitting thread): submits, how many actually convolved, and
//!   microseconds per convolution (mean/max) -- the number that decides
//!   whether an async DSP is worth designing at all.
//!
//! One summary line every five seconds while on, cumulative since the
//! start (diff two lines for a window). No thread, priority, queue or
//! ordering changes: this module only observes.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Whether the probe is on (`CLANCY_AUDIO_PROBE=1`, read once).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = parse(std::env::var("CLANCY_AUDIO_PROBE").ok().as_deref());
        if on {
            tracing::info!(
                "audio probe: counters only, no behaviour change (CLANCY_AUDIO_PROBE)"
            );
        }
        on
    })
}

fn parse(raw: Option<&str>) -> bool {
    raw.is_some_and(|v| v.trim() == "1")
}

/// A count with a mean and a max, in microseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Agg {
    count: u64,
    total_us: u64,
    max_us: u64,
}

impl Agg {
    #[cfg(test)]
    fn add(&mut self, us: u64) {
        self.count += 1;
        self.total_us += us;
        self.max_us = self.max_us.max(us);
    }

    fn mean_us(&self) -> u64 {
        self.total_us.checked_div(self.count).unwrap_or(0)
    }
}

struct Counter {
    count: AtomicU64,
    total_us: AtomicU64,
    max_us: AtomicU64,
}

impl Counter {
    const fn new() -> Self {
        Self {
            count: AtomicU64::new(0),
            total_us: AtomicU64::new(0),
            max_us: AtomicU64::new(0),
        }
    }

    fn add(&self, us: u64) {
        self.count.fetch_add(1, Ordering::Relaxed);
        self.total_us.fetch_add(us, Ordering::Relaxed);
        self.max_us.fetch_max(us, Ordering::Relaxed);
    }

    fn snapshot(&self) -> Agg {
        Agg {
            count: self.count.load(Ordering::Relaxed),
            total_us: self.total_us.load(Ordering::Relaxed),
            max_us: self.max_us.load(Ordering::Relaxed),
        }
    }
}

static APU_ENQUEUED: AtomicU64 = AtomicU64::new(0);
static APU_QUEUE_MAX: AtomicU64 = AtomicU64::new(0);
static APU_PENDING_POLLS: AtomicU64 = AtomicU64::new(0);
static APU_LATENCY: Counter = Counter::new();
static APU_EXECUTE: Counter = Counter::new();
static XMA_PUMP: Counter = Counter::new();
static XMA_ACTIVE_MAX: AtomicU64 = AtomicU64::new(0);
static XMA_WAKES: AtomicU64 = AtomicU64::new(0);
static DSP_SUBMITS: AtomicU64 = AtomicU64::new(0);
static DSP_CONVOLVE: Counter = Counter::new();

pub(crate) fn apu_enqueued(in_flight: u64) {
    APU_ENQUEUED.fetch_add(1, Ordering::Relaxed);
    APU_QUEUE_MAX.fetch_max(in_flight, Ordering::Relaxed);
}

/// One command finished: `latency_us` from enqueue to finish when it ran
/// on a decoder thread (`None` inline), `execute_us` inside `execute`.
pub(crate) fn apu_finished(latency_us: Option<u64>, execute_us: u64) {
    if let Some(us) = latency_us {
        APU_LATENCY.add(us);
    }
    APU_EXECUTE.add(execute_us);
    maybe_log();
}

pub(crate) fn apu_pending_poll() {
    APU_PENDING_POLLS.fetch_add(1, Ordering::Relaxed);
}

pub(crate) fn xma_pump(us: u64, active: u32) {
    XMA_PUMP.add(us);
    XMA_ACTIVE_MAX.fetch_max(u64::from(active), Ordering::Relaxed);
    maybe_log();
}

pub(crate) fn xma_wake() {
    XMA_WAKES.fetch_add(1, Ordering::Relaxed);
}

/// One DSP submit: `convolve_us` when a convolution actually ran.
pub(crate) fn dsp_submit(convolve_us: Option<u64>) {
    DSP_SUBMITS.fetch_add(1, Ordering::Relaxed);
    if let Some(us) = convolve_us {
        DSP_CONVOLVE.add(us);
    }
    maybe_log();
}

fn summary() -> String {
    let latency = APU_LATENCY.snapshot();
    let execute = APU_EXECUTE.snapshot();
    let pump = XMA_PUMP.snapshot();
    let convolve = DSP_CONVOLVE.snapshot();
    format!(
        "audio probe (cumulative): apu enqueued {} executed {} latency mean {} us max {} us, \
         execute mean {} us max {} us, in-flight max {}, pending polls {}; \
         xma pump passes {} mean {} us max {} us, active max {}, wakes {}; \
         dsp submits {} convolved {} mean {} us max {} us",
        APU_ENQUEUED.load(Ordering::Relaxed),
        execute.count,
        latency.mean_us(),
        latency.max_us,
        execute.mean_us(),
        execute.max_us,
        APU_QUEUE_MAX.load(Ordering::Relaxed),
        APU_PENDING_POLLS.load(Ordering::Relaxed),
        pump.count,
        pump.mean_us(),
        pump.max_us,
        XMA_ACTIVE_MAX.load(Ordering::Relaxed),
        XMA_WAKES.load(Ordering::Relaxed),
        DSP_SUBMITS.load(Ordering::Relaxed),
        convolve.count,
        convolve.mean_us(),
        convolve.max_us,
    )
}

fn maybe_log() {
    static LAST: OnceLock<Mutex<Option<Instant>>> = OnceLock::new();
    let last = LAST.get_or_init(|| Mutex::new(None));
    let now = Instant::now();
    let due = {
        let mut last = last.lock().unwrap_or_else(|e| e.into_inner());
        match *last {
            Some(at) if now.duration_since(at) < Duration::from_secs(5) => false,
            _ => {
                *last = Some(now);
                true
            }
        }
    };
    if due {
        tracing::info!("{}", summary());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_turns_the_probe_on() {
        assert!(parse(Some("1")));
        assert!(parse(Some(" 1 ")));
        for off in [None, Some(""), Some("0"), Some("true"), Some("11")] {
            assert!(!parse(off), "{off:?}");
        }
    }

    #[test]
    fn the_aggregation_keeps_count_mean_and_max() {
        let mut agg = Agg::default();
        assert_eq!(agg.mean_us(), 0);
        for us in [10, 30, 20] {
            agg.add(us);
        }
        assert_eq!((agg.count, agg.total_us, agg.max_us), (3, 60, 30));
        assert_eq!(agg.mean_us(), 20);
    }

    #[test]
    fn a_counter_snapshots_what_was_added() {
        let counter = Counter::new();
        counter.add(5);
        counter.add(15);
        let snap = counter.snapshot();
        assert_eq!((snap.count, snap.total_us, snap.max_us, snap.mean_us()), (2, 20, 15, 10));
    }
}
