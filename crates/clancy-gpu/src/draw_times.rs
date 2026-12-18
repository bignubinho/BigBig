//! V4.40 P0-3 preparing-fine judge (`CLANCY_DRAW_TIMES=1`, opt-in,
//! runtime-only): the bind/descriptor spans inside preparing,
//! counted in release behind their own cell, off for playing.
//! This is the release subset of the diagnostics build's
//! `drawstat` (`crate::descriptor::host::drawstat`, which stays
//! untouched and comparable): tables, entries looked at / made,
//! heap-lock waits, readable asks and list binds, with processor
//! ticks a span. Counting only: no order, wait or recording
//! changes, no enforce. Off, a site pays one flag load and no
//! clock is read; the playing path is bit for bit.
//!
//! The spans are nested by construction (tables contains list,
//! made, lock and readable time): the line declares
//! `nested=declared` and the outer span is the mass, the inner
//! ones only name the owner -- never sum them as disjoint.
//! Counts join the totals every 256 table binds a thread and on
//! the report line for the reporting thread; a remainder under
//! 256 on a recording thread carries to the next window, it is
//! not lost. Milliseconds come from a tick calibration against
//! wall time since the first flush (the `drawstat` technique):
//! with the cell on, two tick reads a span perturb the very
//! preparing being measured, so the ms read as a ceiling, to be
//! compared against a baseline without the cell on the same
//! route. Its session runs alone: never with `diag_counters`
//! (the rdtsc would contaminate `submit_split`), never with the
//! heap/draw shadows or the lock census.

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Instant;

pub(crate) fn on() -> bool {
    crate::perf_flags::draw_times()
}

/// Binds of a stage's tables (sampler tables and, inside it,
/// list binds), and ticks in them.
pub(crate) const TABLES: usize = 0;
pub(crate) const TABLES_T: usize = 1;
/// Entries looked at in the title's slots for a draw, those
/// made anew, buffer views among them, ticks making.
pub(crate) const LOOKED: usize = 2;
pub(crate) const MADE: usize = 3;
pub(crate) const MADE_BUFFERS: usize = 4;
pub(crate) const MADE_T: usize = 5;
/// Times the descriptor heap's stripe lock was held by another
/// thread on a draw, ticks blocked.
pub(crate) const LOCK_WAITS: usize = 6;
pub(crate) const LOCK_T: usize = 7;
/// Asks that a view's memory be readable, ticks.
pub(crate) const READABLE: usize = 8;
pub(crate) const READABLE_T: usize = 9;
/// Stage binds through lists and their ticks; binds dropped;
/// view tables bound at those binds.
pub(crate) const LIST_BINDS: usize = 10;
pub(crate) const LIST_T: usize = 11;
pub(crate) const LIST_DROPPED: usize = 12;
pub(crate) const LIST_TABLES: usize = 13;
const N: usize = 14;

static TOTAL: [AtomicU64; N] = [const { AtomicU64::new(0) }; N];
thread_local! {
    static LOCAL: [Cell<u64>; N] = const { [const { Cell::new(0) }; N] };
}
/// A moment to calibrate ticks against wall time.
static BASE: OnceLock<(Instant, u64)> = OnceLock::new();

/// The processor's tick count.
fn ticks() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        // SAFETY: reads the time stamp counter.
        #[allow(unused_unsafe)]
        unsafe {
            core::arch::x86_64::_rdtsc()
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        0
    }
}

fn add_local(what: usize, n: u64) {
    LOCAL.with(|l| l[what].set(l[what].get() + n));
}

/// Count `n` of `what`; nothing while the cell is off.
pub(crate) fn add(what: usize, n: u64) {
    if on() {
        add_local(what, n);
    }
}

/// The start tick of a span, or none while off: the clock is
/// only read behind the flag. Pure decision, tested.
fn span_start(enabled: bool, clock: impl FnOnce() -> u64) -> Option<u64> {
    enabled.then(clock)
}

/// A span of the thread's time: counted once and its ticks
/// added when dropped. Inert (no clock read at either end)
/// while the cell is off.
pub(crate) struct Span {
    count: usize,
    time: usize,
    start: Option<u64>,
}

pub(crate) fn span(count: usize, time: usize) -> Span {
    Span {
        count,
        time,
        start: span_start(on(), ticks),
    }
}

impl Drop for Span {
    fn drop(&mut self) {
        if let Some(start) = self.start {
            add_local(self.count, 1);
            add_local(self.time, ticks().wrapping_sub(start));
            if self.count == TABLES && LOCAL.with(|l| l[TABLES].get()) >= 256 {
                flush();
            }
        }
    }
}

/// This thread's counts, taken (the remainder under a flush
/// threshold is kept by the caller, never dropped here).
fn take_local() -> [u64; N] {
    LOCAL.with(|l| std::array::from_fn(|i| l[i].replace(0)))
}

/// The thread's counts into the totals.
fn flush() {
    BASE.get_or_init(|| (Instant::now(), ticks()));
    for (n, total) in take_local().into_iter().zip(&TOTAL) {
        if n != 0 {
            total.fetch_add(n, Relaxed);
        }
    }
}

/// Milliseconds a tick, calibrated: wall milliseconds over the
/// ticks they spanned. Zero ticks calibrate to zero (no ms is
/// claimed), never a division by zero. Pure.
fn ms_per_tick(wall_ms: f64, ticks: u64) -> f64 {
    if ticks == 0 || wall_ms <= 0.0 {
        0.0
    } else {
        wall_ms / ticks as f64
    }
}

/// The `draw times v1` line, per frame. No binds in the window
/// is `na` in every field, never a measured zero; with binds,
/// a zero inside is a measured zero. Spans are nested (see the
/// module note) and say so. Pure.
fn draw_times_line(v: &[u64; N], frames: f64, per_tick: f64) -> String {
    let head = "draw times v1 (CLANCY_DRAW_TIMES) per_frame nested=declared";
    if frames <= 0.0 || v[TABLES] + v[LIST_BINDS] == 0 {
        return format!(
            "{head} tables=na tables_ms=na looked=na made=na made_buffers=na \
             made_ms=na lock_waits=na lock_ms=na readable=na readable_ms=na \
             list_binds=na list_ms=na list_tables=na list_dropped=na"
        );
    }
    let n = |i: usize| v[i] as f64 / frames;
    let ms = |i: usize| v[i] as f64 * per_tick / frames;
    format!(
        "{head} tables={:.1} tables_ms={:.3} looked={:.1} made={:.1} \
         made_buffers={:.1} made_ms={:.3} lock_waits={:.1} lock_ms={:.3} \
         readable={:.1} readable_ms={:.3} list_binds={:.1} list_ms={:.3} \
         list_tables={:.1} list_dropped={:.1}",
        n(TABLES),
        ms(TABLES_T),
        n(LOOKED),
        n(MADE),
        n(MADE_BUFFERS),
        ms(MADE_T),
        n(LOCK_WAITS),
        ms(LOCK_T),
        n(READABLE),
        ms(READABLE_T),
        n(LIST_BINDS),
        ms(LIST_T),
        n(LIST_TABLES),
        n(LIST_DROPPED),
    )
}

/// The line, per frame, on the frame-report cadence; nothing
/// while the flag is off.
pub(crate) fn line(frames: f64) {
    if !on() || frames <= 0.0 {
        return;
    }
    flush();
    let v: [u64; N] = std::array::from_fn(|i| TOTAL[i].swap(0, Relaxed));
    let per_tick = BASE.get().map_or(0.0, |(at, t)| {
        ms_per_tick(at.elapsed().as_secs_f64() * 1e3, ticks().wrapping_sub(*t))
    });
    tracing::info!("{}", draw_times_line(&v, frames, per_tick));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calibration_and_tick_conversion() {
        // 3 GHz ticks: 1 s of wall over 3e9 ticks.
        let per = ms_per_tick(1_000.0, 3_000_000_000);
        assert!((per - 1.0 / 3_000_000.0).abs() < 1e-15);
        // 3e6 ticks at that rate are 1 ms.
        assert!((3_000_000.0 * per - 1.0).abs() < 1e-9);
        assert_eq!(ms_per_tick(1_000.0, 0), 0.0);
        assert_eq!(ms_per_tick(0.0, 10), 0.0);
    }

    #[test]
    fn zero_binds_is_na_never_a_measured_zero() {
        let line = draw_times_line(&[0; N], 60.0, 1e-6);
        assert!(line.contains("tables=na"), "{line}");
        assert!(line.contains("list_ms=na"), "{line}");
        assert!(!line.contains("=0"), "{line}");
        let line = draw_times_line(&[0; N], 0.0, 1e-6);
        assert!(line.contains("tables=na"), "{line}");
    }

    #[test]
    fn line_known_values_per_frame() {
        let mut v = [0u64; N];
        v[TABLES] = 6_000;
        v[TABLES_T] = 30_000_000;
        v[LOOKED] = 12_000;
        v[MADE] = 600;
        v[MADE_BUFFERS] = 60;
        v[MADE_T] = 6_000_000;
        v[LOCK_WAITS] = 60;
        v[LOCK_T] = 3_000_000;
        v[READABLE] = 9_000;
        v[READABLE_T] = 12_000_000;
        v[LIST_BINDS] = 5_400;
        v[LIST_T] = 27_000_000;
        v[LIST_DROPPED] = 6;
        v[LIST_TABLES] = 10_800;
        // 60 frames, 1e-6 ms a tick: tables 100/frame, 0.500 ms.
        let line = draw_times_line(&v, 60.0, 1e-6);
        for want in [
            "draw times v1",
            "nested=declared",
            "tables=100.0",
            "tables_ms=0.500",
            "looked=200.0",
            "made=10.0",
            "made_buffers=1.0",
            "made_ms=0.100",
            "lock_waits=1.0",
            "lock_ms=0.050",
            "readable=150.0",
            "readable_ms=0.200",
            "list_binds=90.0",
            "list_ms=0.450",
            "list_tables=180.0",
            "list_dropped=0.1",
        ] {
            assert!(line.contains(want), "{want} in {line}");
        }
    }

    #[test]
    fn local_flush_keeps_the_remainder() {
        // Under the 256-bind flush threshold nothing is lost:
        // taking the local counts yields all of them, and a
        // second take is empty (no double count).
        let _ = take_local();
        add_local(TABLES, 3);
        add_local(LOOKED, 5);
        add_local(TABLES_T, 123);
        let v = take_local();
        assert_eq!(v[TABLES], 3);
        assert_eq!(v[LOOKED], 5);
        assert_eq!(v[TABLES_T], 123);
        assert_eq!(take_local(), [0; N]);
    }

    #[test]
    fn span_without_the_flag_reads_no_clock() {
        let reads = Cell::new(0u64);
        let start = span_start(false, || {
            reads.set(reads.get() + 1);
            42
        });
        assert_eq!(start, None);
        assert_eq!(reads.get(), 0);
        let start = span_start(true, || {
            reads.set(reads.get() + 1);
            42
        });
        assert_eq!(start, Some(42));
        assert_eq!(reads.get(), 1);
    }
}
