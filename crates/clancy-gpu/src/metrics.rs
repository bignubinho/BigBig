//! Measuring aid, in every build (nothing without the variable):
//! `CLANCY_METRICS=<csv>` gets one line per present, for comparing runs and the phases of `CLANCY_AB` offline:
//!
//! - `frame`, `time_ms` (since the first line), `frame_ms` (since the last);
//! - `draws`: draws run on the host since the last present (the world is
//!   on screen from the first frame of 500 or more);
//! - `ram_commit_mb`, `ram_working_set_mb`: the process's private committed
//!   memory and working set;
//! - `vram_used_mb`, `vram_budget_mb`, `shared_used_mb`: the card's own
//!   memory this process uses and the budget the system gives it, and the
//!   PC's memory shared with the card in use (where what does not fit on
//!   the card goes), read every [`VRAM_EVERY`] presents;
//! - `ab`: the `CLANCY_AB` switches on (a bit each);
//! - `card_<pool>_mb`, `card_free_mb`, `pc_layer_mb`: the layer's own account
//!   (`crate::hostmem`) read with the card's memory: what each pool holds on
//!   the card, the free space of the layer's heaps there, and all the layer
//!   holds in the PC's memory; of the free space, the streamed textures'
//!   heaps' (`card_streamed_free_mb`), and the count of `crate::heaps`'
//!   heaps (`layer_heaps`, 128 MB each); then those heaps by kind (`heaps_card`, the
//!   buffers a frame makes and lets go, and `heaps_tiles`, reserved buffers' tiles), each
//!   with its free MB;
//! - `page_faults`: the process's page faults since the last line (soft
//!   ones included: first touches of fresh memory, write-watch and guard
//!   faults);
//! - `waitable_wait_ms`: how long this present waited on the waitable
//!   swap chain's frame-latency object (`CLANCY_WAITABLE_SWAPCHAIN`),
//!   0 where it is off, the last column. So an A/B can tell "waited
//!   less" from "worked less" (`tools/metrics-ab`).

use std::io::Write;
use std::sync::{Mutex, OnceLock};

/// Presents between two readings of the card's memory (a system call each).
const VRAM_EVERY: u64 = 15;

struct Out {
    file: std::io::BufWriter<std::fs::File>,
    start: std::time::Instant,
    last_ms: f64,
    drawn: u64,
    vram: [u64; 3],
    pools: Vec<u64>,
    lines: u64,
    /// The process's page-fault count at the last reading.
    faults: u64,
    /// Page faults since the last line (read with the card's memory).
    faulted: u64,
    /// Private commit and working set at the last reading, MB.
    ram_mb: [u64; 2],
    /// Cumulative preparing / on-GPU microseconds at the last line.
    submission_us: [u64; 2],
}

/// The account's columns: a pool's name as in the code, lower case.
fn pool_columns() -> String {
    crate::hostmem::POOLS
        .iter()
        .map(|p| format!(",card_{}_mb", format!("{p:?}").to_ascii_lowercase()))
        .collect::<String>()
        + ",card_free_mb,pc_layer_mb,card_streamed_free_mb,layer_heaps,pipes_kept,pipes_used_9000f"
        + ",heaps_card,heaps_card_free_mb,heaps_tiles,heaps_tiles_free_mb"
}

/// The account's figures in MB, in [`pool_columns`]'s order.
fn pool_figures() -> Vec<u64> {
    use crate::hostmem::{POOLS, Place};
    let a = crate::hostmem::now();
    let mut v: Vec<u64> = POOLS.iter().map(|&p| a.pools[p as usize][Place::Card as usize] >> 20).collect();
    v.push(a.free[Place::Card as usize] >> 20);
    v.push(a.total(Place::Pc) >> 20);
    // Of the free space: the streamed textures' heaps' (D3D12 Memory
    // Allocator's); the rest is in the layer's heaps, held by count.
    v.push(a.streamed_free >> 20);
    v.push(crate::heaps::counts()[3]);
    // Graphics pipelines kept, and those drawn with in the last 9,000
    // frames (some 4 to 6 minutes): counted every 40th reading only (a walk
    // over every pipeline), the last count repeated between.
    static PIPES: std::sync::Mutex<([u64; 2], u32)> = std::sync::Mutex::new(([0, 0], 0));
    let mut pipes = PIPES.lock().unwrap_or_else(|e| e.into_inner());
    if pipes.1.is_multiple_of(40) {
        pipes.0 = crate::pipeline::use_counts(9000);
    }
    pipes.1 += 1;
    v.extend(pipes.0);
    // The layer's card heaps by kind: the buffers a frame makes and lets go,
    // and the reserved buffers' tiles; each as heaps held and free MB.
    for (heaps, free) in crate::heaps::card_kinds() {
        v.push(heaps);
        v.push(free >> 20);
    }
    v
}

fn out() -> Option<&'static Mutex<Out>> {
    static OUT: OnceLock<Option<Mutex<Out>>> = OnceLock::new();
    OUT.get_or_init(|| {
        let path = std::env::var_os("CLANCY_METRICS")?;
        let mut file = std::io::BufWriter::new(std::fs::File::create(&path).ok()?);
        writeln!(
            file,
            "frame,time_ms,frame_ms,draws,ram_commit_mb,ram_working_set_mb,vram_used_mb,vram_budget_mb,shared_used_mb,ab{},page_faults,waitable_wait_ms,preparing_us,on_gpu_us,gpu_busy_pct",
            pool_columns()
        )
        .ok()?;
        tracing::info!(path = %std::path::Path::new(&path).display(), "metrics: a line per present");
        Some(Mutex::new(Out {
            file,
            start: std::time::Instant::now(),
            last_ms: 0.0,
            drawn: crate::draw::drawn(),
            vram: [0; 3],
            pools: vec![0; crate::hostmem::POOLS.len() + 10],
            lines: 0,
            faults: 0,
            faulted: 0,
            ram_mb: [0; 2],
            submission_us: crate::host::submission_total_us(),
        }))
    })
    .as_ref()
}

/// The title's present `frame` was counted.
pub(crate) fn presented(frame: u64) {
    session_presented();
    census_presented();
    v424_presented();
    v425_presented();
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let Some(out) = out() else {
        return;
    };
    let drawn = crate::draw::drawn();
    let mut o = out.lock().unwrap_or_else(|e| e.into_inner());
    // V3.5 (TEL-01): the process-memory syscall ran at every present;
    // it is read with the card's memory, every VRAM_EVERY presents,
    // and the last reading repeats between (page_faults then counts
    // the whole interval on the reading line, 0 between).
    if o.lines.is_multiple_of(VRAM_EVERY) {
        let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        // SAFETY: a valid out structure of the size given.
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
        o.ram_mb = [c.PagefileUsage as u64 >> 20, c.WorkingSetSize as u64 >> 20];
        let faults = u64::from(c.PageFaultCount);
        o.faulted = faults.saturating_sub(o.faults);
        o.faults = faults;
        if let Some([budget, used, _, shared]) = crate::host::host().and_then(|h| h.video_memory()) {
            o.vram = [used, budget, shared];
            o.pools = pool_figures();
        }
    } else {
        o.faulted = 0;
    }
    o.lines += 1;
    let now = o.start.elapsed().as_secs_f64() * 1000.0;
    let dt = now - o.last_ms;
    o.last_ms = now;
    let draws = drawn.saturating_sub(o.drawn);
    o.drawn = drawn;
    let mb = |b: u64| b >> 20;
    let [used, budget, shared] = o.vram.map(mb);
    let ab = crate::ab::bits();
    let pools: String = o.pools.iter().map(|v| format!(",{v}")).collect();
    let faulted = o.faulted;
    let ram_mb = o.ram_mb;
    let total = crate::host::submission_total_us();
    let preparing_us = total[0].saturating_sub(o.submission_us[0]);
    let on_gpu_us = total[1].saturating_sub(o.submission_us[1]);
    o.submission_us = total;
    // On-GPU time over the frame's wall time, capped: an attribution
    // aid for A/Bs, not a hardware busy counter (that is RGP's).
    let gpu_busy_pct = if dt > 0.0 { (on_gpu_us as f64 / (dt * 10.0)).min(100.0) } else { 0.0 };
    let _ = writeln!(
        o.file,
        "{frame},{now:.3},{dt:.3},{draws},{},{},{used},{budget},{shared},{ab}{pools},{faulted},{:.3},{preparing_us},{on_gpu_us},{gpu_busy_pct:.1}",
        ram_mb[0],
        ram_mb[1],
        crate::host::waitable_last_wait_us() as f64 / 1000.0,
    );
    // Whole lines on disk now and then: a run is often ended by force.
    if o.lines.is_multiple_of(60) {
        let _ = o.file.flush();
    }
}

// ---------------------------------------------------------------------------
// V4.22 session report (`CLANCY_SESSION_REPORT=1`, opt-in,
// runtime-only): one `session report v1` line a minute and a
// final one on a clean exit, beside the CSV the launcher already
// writes (the CSV itself is unchanged; the launcher writes the
// `metrics-<stamp>.session.txt` sibling with build/driver/
// resolution/upscaler/FG/cells). Gameplay frames only (the A/B
// comparator's `draws >= 2000` filter, so the numbers agree),
// frame times in 0.1 ms buckets to 100 ms plus overflow (a long
// session is not a vector of every frame; the bucket error is
// declared in the line). Counting only: one bucket increment a
// present behind the flag. FG is what the environment asked for
// (XeSS factor / frame-generation choice); FG switched inside
// the title is not visible here and the sibling says the same.

struct Session {
    start: std::time::Instant,
    last_ms: f64,
    drawn: u64,
    buckets: [u64; 1001],
    frames: u64,
    over_50ms: u64,
    draws_sum: u64,
    vram: [u64; 3],
    vram_peak_used: u64,
    last_emit_ms: f64,
    presents: u64,
}

static SESSION: Mutex<Option<Session>> = Mutex::new(None);

/// Percentile frame ms from the buckets (bucket midpoint;
/// overflow reads as 100.0, counted apart in the line). Pure.
fn session_percentile(buckets: &[u64; 1001], frames: u64, pct: f64) -> f64 {
    if frames == 0 {
        return 0.0;
    }
    let rank = ((pct / 100.0) * frames as f64).ceil().max(1.0) as u64;
    let mut seen = 0u64;
    for (at, &n) in buckets.iter().enumerate() {
        seen += n;
        if seen >= rank {
            return if at >= 1000 { 100.0 } else { (at as f64 + 0.5) / 10.0 };
        }
    }
    100.0
}

/// Mean frame ms of the worst `fraction` of frames, from the
/// buckets (overflow at 100.0). Pure.
fn session_tail_mean(buckets: &[u64; 1001], frames: u64, fraction: f64) -> f64 {
    if frames == 0 {
        return 0.0;
    }
    let want = ((frames as f64) * fraction).ceil().max(1.0) as u64;
    let (mut taken, mut sum) = (0u64, 0.0f64);
    for (at, &n) in buckets.iter().enumerate().rev() {
        if taken >= want {
            break;
        }
        let take = n.min(want - taken);
        let ms = if at >= 1000 { 100.0 } else { (at as f64 + 0.5) / 10.0 };
        sum += ms * take as f64;
        taken += take;
    }
    if taken == 0 { 0.0 } else { sum / taken as f64 }
}

fn session_fg() -> String {
    if let Ok(f) = std::env::var("CLANCY_XESS_FG") {
        return format!("xess:{f}");
    }
    match std::env::var("CLANCY_FRAME_GENERATION") {
        Ok(v) if !v.trim().is_empty() && v.trim() != "off" => v.trim().to_owned(),
        _ => "off".to_owned(),
    }
}

fn session_line(s: &Session, final_line: bool) -> String {
    let mb = |b: u64| b >> 20;
    let low1_ms = session_tail_mean(&s.buckets, s.frames, 0.01);
    format!(
        "session report v1 (CLANCY_SESSION_REPORT) final={} frames_gameplay={} \
         median_ms={:.2} p95_ms={:.2} p99_ms={:.2} low1_fps={:.1} over_50ms={} \
         overflow_100ms={} draws_avg={:.0} vram_used_mb={} vram_budget_mb={} \
         shared_mb={} vram_peak_used_mb={} fg_env={} bucket_ms=0.1",
        u8::from(final_line),
        s.frames,
        session_percentile(&s.buckets, s.frames, 50.0),
        session_percentile(&s.buckets, s.frames, 95.0),
        session_percentile(&s.buckets, s.frames, 99.0),
        if low1_ms > 0.0 { 1000.0 / low1_ms } else { 0.0 },
        s.over_50ms,
        s.buckets[1000],
        if s.frames > 0 { s.draws_sum as f64 / s.frames as f64 } else { 0.0 },
        mb(s.vram[0]),
        mb(s.vram[1]),
        mb(s.vram[2]),
        mb(s.vram_peak_used),
        session_fg(),
    )
}

/// One present for the session report: same clock and draws
/// counter as the CSV, no second timer.
fn session_presented() {
    if !crate::perf_flags::session_report() {
        return;
    }
    let drawn = crate::draw::drawn();
    let mut guard = SESSION.lock().unwrap_or_else(|e| e.into_inner());
    let s = guard.get_or_insert_with(|| Session {
        start: std::time::Instant::now(),
        last_ms: 0.0,
        drawn,
        buckets: [0; 1001],
        frames: 0,
        over_50ms: 0,
        draws_sum: 0,
        vram: [0; 3],
        vram_peak_used: 0,
        last_emit_ms: 0.0,
        presents: 0,
    });
    let now = s.start.elapsed().as_secs_f64() * 1000.0;
    let dt = now - s.last_ms;
    s.last_ms = now;
    let draws = drawn.saturating_sub(s.drawn);
    s.drawn = drawn;
    s.presents += 1;
    if draws >= 2000 && dt > 0.0 {
        let at = ((dt * 10.0) as usize).min(1000);
        s.buckets[at] += 1;
        s.frames += 1;
        s.draws_sum += draws;
        if dt > 50.0 {
            s.over_50ms += 1;
        }
    }
    if s.presents.is_multiple_of(60)
        && let Some([budget, used, _, shared]) =
            crate::host::host_if_initialized().and_then(|h| h.video_memory())
    {
        s.vram = [used, budget, shared];
        s.vram_peak_used = s.vram_peak_used.max(used);
    }
    if now - s.last_emit_ms >= 60_000.0 {
        s.last_emit_ms = now;
        tracing::info!("{}", session_line(s, false));
    }
}

/// V4.23 shader census: one `shader census v1` line a
/// minute while `CLANCY_SHADER_CENSUS=1`, on the same
/// present clock as the session report. Counting only.
fn census_presented() {
    if !crate::perf_flags::shader_census() {
        return;
    }
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let now = std::time::Instant::now();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let due = last.is_none_or(|at| now.duration_since(at).as_secs() >= 60);
    if due {
        *last = Some(now);
        tracing::info!(
            "{}",
            crate::shader_replace::census_line(
                crate::shader_replace::counts(),
                crate::shader_replace::without_translation_count(),
            )
        );
    }
}

/// V4.24 downtown counters: one `dropped reason v1` and
/// one `heap batch v1` line a minute while their flags are
/// on, on the same present clock as the shader census.
/// Counting only.
fn v424_presented() {
    if !crate::perf_flags::dropped_reason_stats()
        && !crate::perf_flags::heap_batch_resolve()
    {
        return;
    }
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let now = std::time::Instant::now();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let due = last.is_none_or(|at| now.duration_since(at).as_secs() >= 60);
    if due {
        *last = Some(now);
        if crate::perf_flags::dropped_reason_stats() {
            tracing::info!("{}", crate::dropped::take_line());
        }
        if crate::perf_flags::heap_batch_resolve() {
            tracing::info!("{}", crate::heap_probe::batch_take_line());
        }
    }
}

/// V4.25 Jaxe-audit counters: one line a minute each
/// while their flags are on, on the same present clock as
/// the shader census. Counting only; the three diagnostic
/// cells ship off in the playing combo (measurement
/// profile), the footprint line rides its widened cache.
fn v425_presented() {
    if !crate::perf_flags::empty_list_stats()
        && !crate::perf_flags::fsr_barrier_stats()
        && !crate::perf_flags::tlas_reuse_stats()
        && !crate::perf_flags::tex_footprint_cache()
    {
        return;
    }
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let now = std::time::Instant::now();
    let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
    let due = last.is_none_or(|at| now.duration_since(at).as_secs() >= 60);
    if due {
        *last = Some(now);
        for line in crate::v425::take_lines() {
            tracing::info!("{line}");
        }
    }
}

/// The final session line on a clean exit (the run command's
/// return). A crash/kill leaves the last minute line instead,
/// declared in the cell note.
pub fn session_final() {
    if !crate::perf_flags::session_report() {
        return;
    }
    if let Ok(guard) = SESSION.lock()
        && let Some(s) = guard.as_ref()
        && s.frames > 0
    {
        tracing::info!("{}", session_line(s, true));
    }
}

#[cfg(test)]
mod session_tests {
    use super::{session_percentile, session_tail_mean};

    #[test]
    fn buckets_give_the_comparator_numbers() {
        // 90 frames at 40.0 ms, 10 at 80.0 ms.
        let mut buckets = [0u64; 1001];
        buckets[400] = 90;
        buckets[800] = 10;
        assert!((session_percentile(&buckets, 100, 50.0) - 40.05).abs() < 0.001);
        assert!((session_percentile(&buckets, 100, 95.0) - 80.05).abs() < 0.001);
        assert!((session_tail_mean(&buckets, 100, 0.01) - 80.05).abs() < 0.001);
        assert_eq!(session_percentile(&buckets, 0, 50.0), 0.0);
    }
}
