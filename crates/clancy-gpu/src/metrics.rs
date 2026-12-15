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
