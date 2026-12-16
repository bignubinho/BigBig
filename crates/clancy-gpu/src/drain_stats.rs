//! Drain controller counters (`CLANCY_DRAIN_STATS=1`, opt-in, cppnext
//! R0): the adaptive cap and the two drains, aggregated, said in one
//! line every 1,000 submissions on the cadence `CLANCY_TEX_AGE` /
//! `CLANCY_MIP_GAP` already use. Counters only: no cap, order, copy
//! or pipeline changes with it on, so it can ride on both sides of an
//! A/B as constant instrumentation. Off: one OnceLock load per drain
//! or sample, no clock read of its own (the clocks it reads are the
//! ones the drains already keep), no lock, no allocation.
//!
//! What it answers, with a denominator beside every mean: whether
//! the EMA lives against the 4 ms threshold (sample histogram at the
//! controller's own 1/2/4 ms edges, EMA min/max/last), whether the
//! effective cap oscillates (drains by half/base/double/none level,
//! transitions up/down, direct half<->double jumps, longest dwell in
//! samples; window and session totals, the session ones never
//! reset), and which drain the cap is limiting (per drain: cap
//! histogram, bytes taken/read, deferrals by cap against budget,
//! mip groups G histogram, overshoot and head-oversize). A stage
//! nobody fed says `n/a`, never a measured zero.
//!
//! Deliberately not here (cppnext scope): the `read_late` wait
//! inside the EMA sample and the `OPS` lock hold/wait. Both need
//! timestamps inside paths this cell does not touch; they are their
//! own instrumentation cell if the numbers here ask for them.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::Duration;

/// Whether the drain counters run (`CLANCY_DRAIN_STATS=1`).
pub(crate) fn on() -> bool {
    crate::perf_flags::drain_stats()
}

const MIB: u64 = 1 << 20;

// Window slots. Min slots start at u64::MAX and are reset to it.
const EMA_SAMPLES: usize = 0;
const EMA_HIST: usize = 1; // 4: <1, 1-2, 2-4, >4 ms
const EMA_SAMPLE_SUM_US: usize = 5;
const EMA_SAMPLE_MAX_US: usize = 6;
const EMA_N: usize = 7;
const EMA_MIN: usize = 8;
const EMA_MAX: usize = 9;
const EMA_LAST: usize = 10;
const EMA_NO_ADAPTIVE: usize = 11;
const CAP_LEVEL: usize = 12; // 4: half, base, double, none
const CAP_TRANSITIONS: usize = 16;
const CAP_UP: usize = 17;
const CAP_DOWN: usize = 18;
const CAP_JUMPS: usize = 19;
const CAP_DWELL_MAX: usize = 20;
const TEX_DRAINS: usize = 21;
const TEX_EMPTY: usize = 22;
const TEX_SNAPSHOT: usize = 23;
const TEX_TAKEN_DRAINS: usize = 24;
const TEX_UPLOADS_TAKEN: usize = 25;
const TEX_READ_BYTES: usize = 26;
const TEX_READ_US: usize = 27;
const TEX_READ_MAX_US: usize = 28;
const TEX_DEFERRED_CAP: usize = 29;
const TEX_DEFERRED_BUDGET: usize = 30;
const TEX_CAP_HIST: usize = 31; // 5: none, <=6, <=12, <=16, >16 MiB
const TEX_CAP_MIN: usize = 36;
const TEX_CAP_MAX: usize = 37;
const MIPS_DRAINS: usize = 38;
const MIPS_EMPTY: usize = 39;
const MIPS_GROUPS: usize = 40;
const MIPS_GROUPS_MAX: usize = 41;
const MIPS_GROUPS_HIST: usize = 42; // 6: 1, 2-4, 5-16, 17-64, 65-256, >256
const MIPS_TAKEN_GROUPS: usize = 48;
const MIPS_TAKEN_BYTES: usize = 49;
const MIPS_DEFERRED_GROUPS: usize = 50;
const MIPS_DEFERRED_BYTES: usize = 51;
const MIPS_BUDGET_GROUPS: usize = 52;
const MIPS_BUDGET_BYTES: usize = 53;
const MIPS_OVERSHOOT_DRAINS: usize = 54;
const MIPS_OVERSHOOT_BYTES: usize = 55;
const MIPS_HEAD_OVERSIZE: usize = 56;
const MIPS_SELECT_US: usize = 57;
const MIPS_SELECT_MAX_US: usize = 58;
const MIPS_CAP_HIST: usize = 59; // 5, as TEX_CAP_HIST
const MIPS_CAP_MIN: usize = 64;
const MIPS_CAP_MAX: usize = 65;
const SLOTS: usize = 66;

static COUNTS: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
/// Session totals that survive the window reset, so a transition
/// rate is never read off one window alone: transitions, jumps.
static SESSION: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// The cap level the last sample stood at (0 half, 1 base, 2 double,
/// 3 none; u64::MAX = no sample yet) and how many samples in a row
/// have stood there. Both survive the window reset: dwell is a run,
/// not a window property.
static LAST_LEVEL: AtomicU64 = AtomicU64::new(u64::MAX);
static DWELL: AtomicU64 = AtomicU64::new(0);

fn add(slot: usize, n: u64) {
    COUNTS[slot].fetch_add(n, Relaxed);
}

fn add_min(slot: usize, n: u64) {
    // Min slots start at 0 in the array; the first real value must
    // win over that, so 0 means "none yet" here (a cap or EMA of 0
    // is the no-cap/no-sample state and is never fed as a value).
    let mut cur = COUNTS[slot].load(Relaxed);
    loop {
        let next = if cur == 0 { n } else { cur.min(n) };
        if next == cur {
            return;
        }
        match COUNTS[slot].compare_exchange_weak(cur, next, Relaxed, Relaxed) {
            Ok(_) => return,
            Err(seen) => cur = seen,
        }
    }
}

/// The EMA sample histogram bucket at the controller's thresholds:
/// under 1 ms doubles the cap, over 4 ms halves it.
fn sample_bucket(us: u64) -> usize {
    match us {
        0..1_000 => 0,
        1_000..2_000 => 1,
        2_000..=4_000 => 2,
        _ => 3,
    }
}

/// The effective cap's level against its base: 0 half, 1 base,
/// 2 double, 3 none (no base or no cap).
fn cap_level(cap: u64, base: u64) -> usize {
    if cap == 0 || base == 0 {
        3
    } else if cap < base {
        0
    } else if cap > base {
        2
    } else {
        1
    }
}

/// A drain's cap histogram bucket: none, then MiB edges at the
/// levels a 12 MiB base makes (6/12/16), so the profile's levels
/// land in separate buckets without hard-coding the base.
fn cap_bucket(cap: Option<u64>) -> usize {
    match cap {
        None | Some(0) => 0,
        Some(cap) if cap <= 6 * MIB => 1,
        Some(cap) if cap <= 12 * MIB => 2,
        Some(cap) if cap <= 16 * MIB => 3,
        Some(_) => 4,
    }
}

/// The mip drain's group-count bucket: G is what prices selection
/// work, so its histogram, not only its mean.
fn groups_bucket(groups: usize) -> usize {
    match groups {
        0 | 1 => 0,
        2..=4 => 1,
        5..=16 => 2,
        17..=64 => 3,
        65..=256 => 4,
        _ => 5,
    }
}

/// One cap-level step: (is a transition, direction +1/-1/0,
/// is a direct half<->double jump). Entering or leaving `none`
/// (level 3) is a transition with no direction: the controller was
/// switched, not moved by the EMA.
fn transition(prev: u64, cur: usize) -> (bool, i64, bool) {
    if prev == u64::MAX || prev == cur as u64 {
        return (false, 0, false);
    }
    let jump = (prev == 0 && cur == 2) || (prev == 2 && cur == 0);
    let dir = if prev <= 2 && cur <= 2 {
        (cur as i64 - prev as i64).signum()
    } else {
        0
    };
    (true, dir, jump)
}

/// One events-drain sample for the adaptive cap, as
/// `perf_flags::note_drain_sample` took it: the sample always
/// counts; the EMA and the cap it prices count only where the
/// adaptive controller is on (`ema` is `None` with it off, and the
/// sample is then said apart, never as an EMA of zero).
pub(crate) fn note_sample(elapsed: Duration, ema_ms_x1000: Option<u64>, cap: u64, base: u64) {
    if !on() {
        return;
    }
    let us = elapsed.as_micros() as u64;
    add(EMA_SAMPLES, 1);
    add(EMA_HIST + sample_bucket(us), 1);
    add(EMA_SAMPLE_SUM_US, us);
    COUNTS[EMA_SAMPLE_MAX_US].fetch_max(us, Relaxed);
    let Some(ema) = ema_ms_x1000 else {
        add(EMA_NO_ADAPTIVE, 1);
        return;
    };
    add(EMA_N, 1);
    if ema > 0 {
        add_min(EMA_MIN, ema);
        COUNTS[EMA_MAX].fetch_max(ema, Relaxed);
        COUNTS[EMA_LAST].store(ema, Relaxed);
    }
    let level = cap_level(cap, base);
    add(CAP_LEVEL + level, 1);
    let prev = LAST_LEVEL.swap(level as u64, Relaxed);
    let (moved, dir, jump) = transition(prev, level);
    if moved {
        add(CAP_TRANSITIONS, 1);
        SESSION[0].fetch_add(1, Relaxed);
        if dir > 0 {
            add(CAP_UP, 1);
        } else if dir < 0 {
            add(CAP_DOWN, 1);
        }
        if jump {
            add(CAP_JUMPS, 1);
            SESSION[1].fetch_add(1, Relaxed);
        }
        DWELL.store(1, Relaxed);
    } else {
        let dwell = DWELL.fetch_add(1, Relaxed) + 1;
        COUNTS[CAP_DWELL_MAX].fetch_max(dwell, Relaxed);
    }
}

/// One texture-events drain starting: the cap it takes under and
/// the snapshot it saw, empty drains included (they are the
/// denominator the taken drains are read against).
pub(crate) fn note_tex_take(cap: Option<u64>, snapshot_uploads: usize) {
    if !on() {
        return;
    }
    add(TEX_DRAINS, 1);
    if snapshot_uploads == 0 {
        add(TEX_EMPTY, 1);
    }
    add(TEX_SNAPSHOT, snapshot_uploads as u64);
    add(TEX_CAP_HIST + cap_bucket(cap), 1);
    if let Some(cap) = cap.filter(|&cap| cap > 0) {
        add_min(TEX_CAP_MIN, cap);
        COUNTS[TEX_CAP_MAX].fetch_max(cap, Relaxed);
    }
}

/// One texture-events drain done. `deferred_cap`/`deferred_budget`
/// are first-pass deferral events (the drain's own counted pass, as
/// `CLANCY_TEX_AGE` counts them), not a census of what waits.
pub(crate) fn note_tex_done(
    read_bytes: u64,
    elapsed: Duration,
    uploads_taken: usize,
    deferred_cap: u64,
    deferred_budget: u64,
) {
    if !on() {
        return;
    }
    if uploads_taken > 0 {
        add(TEX_TAKEN_DRAINS, 1);
        add(TEX_UPLOADS_TAKEN, uploads_taken as u64);
    }
    add(TEX_READ_BYTES, read_bytes);
    let us = elapsed.as_micros() as u64;
    add(TEX_READ_US, us);
    COUNTS[TEX_READ_MAX_US].fetch_max(us, Relaxed);
    add(TEX_DEFERRED_CAP, deferred_cap);
    add(TEX_DEFERRED_BUDGET, deferred_budget);
}

/// One mip drain that found nothing queued.
pub(crate) fn note_mips_empty() {
    if on() {
        add(MIPS_EMPTY, 1);
    }
}

/// One bounded mip drain's selection, from `mips::take_from`: the
/// cap it selected under (the events drain's controller prices it
/// too), groups seen/taken/deferred, overshoot past the cap, a
/// head group larger than the cap, and the selection's own time.
#[allow(clippy::too_many_arguments)]
pub(crate) fn note_mips_drain(
    cap: Option<u64>,
    groups: usize,
    taken_groups: usize,
    taken_bytes: u64,
    deferred_groups: usize,
    deferred_bytes: u64,
    overshoot: u64,
    head_oversize: bool,
    select_us: u64,
) {
    if !on() {
        return;
    }
    add(MIPS_DRAINS, 1);
    add(MIPS_GROUPS, groups as u64);
    COUNTS[MIPS_GROUPS_MAX].fetch_max(groups as u64, Relaxed);
    add(MIPS_GROUPS_HIST + groups_bucket(groups), 1);
    add(MIPS_TAKEN_GROUPS, taken_groups as u64);
    add(MIPS_TAKEN_BYTES, taken_bytes);
    add(MIPS_DEFERRED_GROUPS, deferred_groups as u64);
    add(MIPS_DEFERRED_BYTES, deferred_bytes);
    if overshoot > 0 {
        add(MIPS_OVERSHOOT_DRAINS, 1);
        add(MIPS_OVERSHOOT_BYTES, overshoot);
    }
    if head_oversize {
        add(MIPS_HEAD_OVERSIZE, 1);
    }
    add(MIPS_SELECT_US, select_us);
    COUNTS[MIPS_SELECT_MAX_US].fetch_max(select_us, Relaxed);
    add(MIPS_CAP_HIST + cap_bucket(cap), 1);
    if let Some(cap) = cap.filter(|&cap| cap > 0) {
        add_min(MIPS_CAP_MIN, cap);
        COUNTS[MIPS_CAP_MAX].fetch_max(cap, Relaxed);
    }
}

/// Mip groups a drain's time budget gave back, apart from the
/// cap-deferred groups the selection itself left.
pub(crate) fn note_mips_budget_deferred(groups: u64, bytes: u64) {
    if on() {
        add(MIPS_BUDGET_GROUPS, groups);
        add(MIPS_BUDGET_BYTES, bytes);
    }
}

fn mib(bytes: u64) -> f64 {
    bytes as f64 / MIB as f64
}

fn mean(sum: u64, n: u64) -> f64 {
    if n == 0 { 0.0 } else { sum as f64 / n as f64 }
}

/// One submission done: every 1,000, the window's line and the
/// counters begun again (session transition totals and the dwell
/// run carry over). Called from the texture drain's submission
/// cadence beside `mipgap::window_tick`; a no-op with the flag off.
pub(crate) fn window_tick() {
    if !on() {
        return;
    }
    static SUBMISSIONS: AtomicU64 = AtomicU64::new(0);
    let n = SUBMISSIONS.fetch_add(1, Relaxed) + 1;
    if !n.is_multiple_of(1000) {
        return;
    }
    let c: [u64; SLOTS] = std::array::from_fn(|i| COUNTS[i].swap(0, Relaxed));
    let session = [SESSION[0].load(Relaxed), SESSION[1].load(Relaxed)];
    let ema = if c[EMA_N] == 0 {
        "ema n/a (adaptive off or no sample)".to_string()
    } else {
        format!(
            "ema min {:.2} max {:.2} last {:.2} ms over {} samples; \
             cap levels half/base/double/none {:?}, transitions {} (session {}), \
             up {} down {} jumps {} (session {}), dwell max {} samples",
            c[EMA_MIN] as f64 / 1000.0,
            c[EMA_MAX] as f64 / 1000.0,
            c[EMA_LAST] as f64 / 1000.0,
            c[EMA_N],
            &c[CAP_LEVEL..CAP_LEVEL + 4],
            c[CAP_TRANSITIONS],
            session[0],
            c[CAP_UP],
            c[CAP_DOWN],
            c[CAP_JUMPS],
            session[1],
            c[CAP_DWELL_MAX],
        )
    };
    let cap_range = |min: u64, max: u64| {
        if max == 0 {
            "cap n/a".to_string()
        } else {
            format!("cap {:.2}..{:.2} MiB", mib(min), mib(max))
        }
    };
    tracing::info!(
        "drain stats (CLANCY_DRAIN_STATS), 1000 submissions: \
         ema samples {} hist <1/1-2/2-4/>4ms {:?} mean {:.0} us max {} us, \
         samples without adaptive {}; {ema}; \
         tex drains {} (empty {}, taken {}), snapshot {:.1} uploads/drain, \
         taken {:.1} uploads/drain, read {:.2} MiB/drain mean {:.0} us max {} us, \
         deferred events first-pass cap {} budget {}, \
         cap hist none/<=6/<=12/<=16/>16MiB {:?} {}; \
         mips drains {} (empty {}), groups mean {:.1} max {} hist 1/2-4/5-16/17-64/65-256/>256 {:?}, \
         taken {} groups {:.2} MiB, deferred cap {} groups {:.2} MiB, \
         deferred budget {} groups {:.2} MiB, overshoot {} drains {:.2} MiB, \
         head oversize {}, select mean {:.0} us max {} us, \
         cap hist none/<=6/<=12/<=16/>16MiB {:?} {}",
        c[EMA_SAMPLES],
        &c[EMA_HIST..EMA_HIST + 4],
        mean(c[EMA_SAMPLE_SUM_US], c[EMA_SAMPLES]),
        c[EMA_SAMPLE_MAX_US],
        c[EMA_NO_ADAPTIVE],
        c[TEX_DRAINS],
        c[TEX_EMPTY],
        c[TEX_TAKEN_DRAINS],
        mean(c[TEX_SNAPSHOT], c[TEX_DRAINS]),
        mean(c[TEX_UPLOADS_TAKEN], c[TEX_TAKEN_DRAINS]),
        mib(c[TEX_READ_BYTES]) / c[TEX_DRAINS].max(1) as f64,
        mean(c[TEX_READ_US], c[TEX_DRAINS]),
        c[TEX_READ_MAX_US],
        c[TEX_DEFERRED_CAP],
        c[TEX_DEFERRED_BUDGET],
        &c[TEX_CAP_HIST..TEX_CAP_HIST + 5],
        cap_range(c[TEX_CAP_MIN], c[TEX_CAP_MAX]),
        c[MIPS_DRAINS],
        c[MIPS_EMPTY],
        mean(c[MIPS_GROUPS], c[MIPS_DRAINS]),
        c[MIPS_GROUPS_MAX],
        &c[MIPS_GROUPS_HIST..MIPS_GROUPS_HIST + 6],
        c[MIPS_TAKEN_GROUPS],
        mib(c[MIPS_TAKEN_BYTES]),
        c[MIPS_DEFERRED_GROUPS],
        mib(c[MIPS_DEFERRED_BYTES]),
        c[MIPS_BUDGET_GROUPS],
        mib(c[MIPS_BUDGET_BYTES]),
        c[MIPS_OVERSHOOT_DRAINS],
        mib(c[MIPS_OVERSHOOT_BYTES]),
        c[MIPS_HEAD_OVERSIZE],
        mean(c[MIPS_SELECT_US], c[MIPS_DRAINS]),
        c[MIPS_SELECT_MAX_US],
        &c[MIPS_CAP_HIST..MIPS_CAP_HIST + 5],
        cap_range(c[MIPS_CAP_MIN], c[MIPS_CAP_MAX]),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_buckets_are_the_controller_thresholds() {
        assert_eq!(sample_bucket(0), 0);
        assert_eq!(sample_bucket(999), 0);
        assert_eq!(sample_bucket(1_000), 1);
        assert_eq!(sample_bucket(1_999), 1);
        assert_eq!(sample_bucket(2_000), 2);
        // 4 ms exactly still keeps the base (adaptive_cap halves
        // only over 4 ms), so it is the middle bucket, not slow.
        assert_eq!(sample_bucket(4_000), 2);
        assert_eq!(sample_bucket(4_001), 3);
    }

    #[test]
    fn cap_levels_and_buckets_separate_the_profile_levels() {
        let base = 12 * MIB;
        assert_eq!(cap_level(6 * MIB, base), 0);
        assert_eq!(cap_level(12 * MIB, base), 1);
        assert_eq!(cap_level(16 * MIB, base), 2);
        assert_eq!(cap_level(0, base), 3);
        assert_eq!(cap_level(12 * MIB, 0), 3);
        assert_eq!(cap_bucket(None), 0);
        assert_eq!(cap_bucket(Some(0)), 0);
        assert_eq!(cap_bucket(Some(6 * MIB)), 1);
        assert_eq!(cap_bucket(Some(12 * MIB)), 2);
        assert_eq!(cap_bucket(Some(16 * MIB)), 3);
        assert_eq!(cap_bucket(Some(17 * MIB)), 4);
    }

    #[test]
    fn groups_buckets_cover_the_edges() {
        assert_eq!(groups_bucket(1), 0);
        assert_eq!(groups_bucket(4), 1);
        assert_eq!(groups_bucket(5), 2);
        assert_eq!(groups_bucket(16), 2);
        assert_eq!(groups_bucket(64), 3);
        assert_eq!(groups_bucket(256), 4);
        assert_eq!(groups_bucket(257), 5);
    }

    #[test]
    fn transitions_name_direction_and_direct_jumps() {
        assert_eq!(transition(u64::MAX, 1), (false, 0, false));
        assert_eq!(transition(1, 1), (false, 0, false));
        assert_eq!(transition(1, 2), (true, 1, false));
        assert_eq!(transition(2, 1), (true, -1, false));
        assert_eq!(transition(2, 0), (true, -1, true));
        assert_eq!(transition(0, 2), (true, 1, true));
        // Into or out of none: a switch, no direction, no jump.
        assert_eq!(transition(1, 3), (true, 0, false));
        assert_eq!(transition(3, 0), (true, 0, false));
    }
}
