//! GPU detiling of addressable, non-XOR streamed block-compressed mips.

use clancy_formats::texture::{Dimension, Layout, Swizzle};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::OnceLock;
use std::sync::{Arc, Mutex};
use windows::core::s;
use windows::Win32::Graphics::Direct3D12::*;

use crate::hostmem::Pool;

const SHADER: &str = r#"
cbuffer Params : register(b0) {
    uint width, height, row_pitch, bpe;
    uint block_w_log2, block_h_log2, blocks_per_row, block_bytes;
    uint x0, x1, x2, x3, x4, x5, x6, x7;
    uint y0, y1, y2, y3, y4, y5, y6, y7;
    uint tail_x, tail_y;
};
ByteAddressBuffer tiled : register(t0);
RWByteAddressBuffer out_bytes : register(u0);
[numthreads(64, 1, 1)]
void main(uint3 id : SV_DispatchThreadID) {
    uint x = id.x, y = id.y;
    if (x >= width || y >= height) return;
    // In the mip tail the source is the whole tail block and the mip
    // starts at (tail_x, tail_y) inside it; elsewhere both are 0 and
    // the source starts at the mip's first block.
    uint sx = x + tail_x, sy = y + tail_y;
    uint src = (((sy >> block_h_log2) * blocks_per_row) + (sx >> block_w_log2)) * block_bytes;
    src |= ((sx & 1) != 0 ? x0 : 0) | ((sx & 2) != 0 ? x1 : 0);
    src |= ((sx & 4) != 0 ? x2 : 0) | ((sx & 8) != 0 ? x3 : 0);
    src |= ((sx & 16) != 0 ? x4 : 0) | ((sx & 32) != 0 ? x5 : 0);
    src |= ((sx & 64) != 0 ? x6 : 0) | ((sx & 128) != 0 ? x7 : 0);
    src |= ((sy & 1) != 0 ? y0 : 0) | ((sy & 2) != 0 ? y1 : 0);
    src |= ((sy & 4) != 0 ? y2 : 0) | ((sy & 8) != 0 ? y3 : 0);
    src |= ((sy & 16) != 0 ? y4 : 0) | ((sy & 32) != 0 ? y5 : 0);
    src |= ((sy & 64) != 0 ? y6 : 0) | ((sy & 128) != 0 ? y7 : 0);
    uint dst = y * row_pitch + x * bpe;
    if (bpe == 8) out_bytes.Store2(dst, tiled.Load2(src));
    else out_bytes.Store4(dst, tiled.Load4(src));
}
"#;

struct Pass {
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
    /// The pipeline was compiled from the 8x8 shader
    /// (`CLANCY_DETILE_TILE8`): the dispatch must divide by 8 on
    /// both axes to match. Kept in the pass, made once, so shader
    /// and dispatch are chosen together and never read apart.
    tile8: bool,
}

/// The detile shader, 64x1 as always or 8x8 with
/// `CLANCY_DETILE_TILE8`: the same source with only the workgroup
/// shape changed, so the two can never drift apart in the detiling
/// itself. The guard in the shader already discards past both
/// edges, which the 8x8 dispatch's rounding on the height needs.
fn detile_shader(tile8: bool) -> std::borrow::Cow<'static, str> {
    if tile8 {
        std::borrow::Cow::Owned(
            SHADER.replace("[numthreads(64, 1, 1)]", "[numthreads(8, 8, 1)]"),
        )
    } else {
        std::borrow::Cow::Borrowed(SHADER)
    }
}

/// The workgroups a detile dispatch of a `width` by `height` mip
/// (in elements) records: 64x1 groups a row at a time as always, or
/// 8x8 tiles rounded up on both axes with `CLANCY_DETILE_TILE8`.
/// Either way 64 threads a group and every element covered once;
/// the shader's edge guard discards the rounding.
fn dispatch_groups(width: u32, height: u32, tile8: bool) -> (u32, u32) {
    if tile8 {
        (width.div_ceil(8), height.div_ceil(8))
    } else {
        (width.div_ceil(64), height)
    }
}

static PASS: OnceLock<Option<Pass>> = OnceLock::new();

/// A scratch buffer is reused only after every command holding it finishes.
const SCRATCH_BYTES: u64 = 8 * 1024 * 1024;
const WIDE_SCRATCH_BYTES: u64 = 16 * 1024 * 1024;
// A burst of high-detail textures used to allocate an unlimited number of
// default-heap buffers on storage workers, then release them on the next
// burst. Driver work there can block command recording for hundreds of ms.
// Keep a small reusable pool. Overflow is detiled on the requesting CPU
// worker, which already has the complete source data.
const SCRATCH_ARENAS: usize = 2;
const WIDE_SCRATCH_ARENAS: usize = 8;

/// The scratch pool's shape: arena size, arena count, and how many
/// arenas may be created at once. Narrow is the pool as it always was
/// (2 x 8 MiB, one creation at a time, so a caller arriving during a
/// creation falls back to the CPU). Wide (`CLANCY_DETILE_WIDE`) is
/// 8 x 16 MiB created concurrently: the measured `no-scratch` refusals
/// were the large eligible mips lost to a burst pinning both arenas,
/// and to the one-creation-at-a-time warm-up.
#[derive(Clone, Copy)]
struct ScratchConfig {
    arena_bytes: u64,
    arenas: usize,
    max_creating: usize,
}

const NARROW_SCRATCH: ScratchConfig = ScratchConfig {
    arena_bytes: SCRATCH_BYTES,
    arenas: SCRATCH_ARENAS,
    max_creating: 1,
};
const WIDE_SCRATCH: ScratchConfig = ScratchConfig {
    arena_bytes: WIDE_SCRATCH_BYTES,
    arenas: WIDE_SCRATCH_ARENAS,
    max_creating: WIDE_SCRATCH_ARENAS,
};

fn scratch_config(wide: bool) -> ScratchConfig {
    if wide { WIDE_SCRATCH } else { NARROW_SCRATCH }
}

/// Whether wide eligibility is on (`CLANCY_DETILE_WIDE`, opt-in).
fn wide() -> bool {
    crate::perf_flags::detile_wide()
}

/// Whether the small floor is on (`CLANCY_DETILE_SMALL`, opt-in;
/// inert without wide, see [`min_bytes`]).
fn small() -> bool {
    crate::perf_flags::detile_small()
}

/// The small-mip floor in element bytes: 64 KiB narrow, 16 KiB wide,
/// 4 KiB wide+small. Small without wide is the narrow floor, so the
/// flag alone changes nothing.
fn min_bytes(wide: bool, small: bool) -> u64 {
    match (wide, small) {
        (true, true) => 4 * 1024,
        (true, false) => 16 * 1024,
        (false, _) => 64 * 1024,
    }
}

/// How many times a run of `dispatches` detile dispatches sets the
/// compute root signature and pipeline: once a dispatch as before, or
/// once for the run with `CLANCY_DETILE_BATCH_STATE`. An empty run
/// sets nothing either way.
fn state_sets(batch: bool, dispatches: usize) -> usize {
    match (batch, dispatches) {
        (_, 0) => 0,
        (true, _) => 1,
        (false, n) => n,
    }
}

pub(crate) struct Scratch<T> {
    buffer: T,
    /// This arena's size, so a reservation never runs past the buffer
    /// it was handed even if the pool's shape ever changed mid-run.
    bytes: u64,
    used: AtomicU64,
}

struct ScratchPool<T> {
    arenas: Vec<Arc<Scratch<T>>>,
    creating: usize,
}

impl<T> ScratchPool<T> {
    const fn new() -> Self {
        Self {
            arenas: Vec::new(),
            creating: 0,
        }
    }
}

impl<T> Default for ScratchPool<T> {
    fn default() -> Self {
        Self::new()
    }
}

static SCRATCH: Mutex<ScratchPool<ID3D12Resource>> = Mutex::new(ScratchPool::new());

/// Locks a scratch pool, recovering from poison by invalidating the entire pool
/// and forcing clean recreation. A panic while the lock was held can leave
/// `creating` counting a creation that will never finish (the increment and
/// the decrement both happen under this lock), and arenas in a partially
/// created state. On poison we discard the entire pool state so no corrupted
/// arenas or counters persist.
fn lock_scratch<T>(scratch: &Mutex<ScratchPool<T>>) -> std::sync::MutexGuard<'_, ScratchPool<T>> {
    match scratch.lock() {
        Ok(pool) => pool,
        Err(poisoned) => {
            static SAID: std::sync::Once = std::sync::Once::new();
            SAID.call_once(|| {
                tracing::warn!(
                    "GPU detile scratch pool lock was poisoned by a panic; discarding pool and forcing clean recreation"
                );
            });
            // Discard the poisoned pool entirely — its arenas and creating
            // counter may be in an inconsistent state. Return a fresh pool.
            let mut pool = poisoned.into_inner();
            *pool = ScratchPool::new();
            // Clear the poison flag itself: without this every later
            // lock re-enters this branch and discards the fresh pool
            // again, so the scratch never retains an arena after the
            // first panic (impl322-e). The state above is already the
            // clean replacement, so clearing is sound here.
            scratch.clear_poison();
            pool
        }
    }
}

fn output_buffer(
    bytes: u64,
    config: ScratchConfig,
    make: impl FnOnce(u64) -> Option<ID3D12Resource>,
) -> Option<(ID3D12Resource, u64, Arc<Scratch<ID3D12Resource>>)> {
    output_buffer_in(&SCRATCH, bytes, config, make)
}

fn output_buffer_in<T: Clone>(
    scratch: &Mutex<ScratchPool<T>>,
    bytes: u64,
    config: ScratchConfig,
    make: impl FnOnce(u64) -> Option<T>,
) -> Option<(T, u64, Arc<Scratch<T>>)> {
    let len = bytes.checked_next_multiple_of(512)?;
    if len == 0 || len > config.arena_bytes {
        return None;
    }
    let mut pool = lock_scratch(scratch);
    for arena in &pool.arenas {
        // The pool is the only owner once all submitted work has retired.
        // Only this lock can hand out a new reservation on an idle arena.
        let at = if Arc::strong_count(arena) == 1 {
            0
        } else {
            arena.used.load(Ordering::Relaxed)
        };
        if at + len <= arena.bytes {
            arena.used.store(at + len, Ordering::Relaxed);
            return Some((arena.buffer.clone(), at, arena.clone()));
        }
    }
    if pool.creating >= config.max_creating
        || pool.arenas.len() + pool.creating >= config.arenas
    {
        return None;
    }
    pool.creating += 1;
    drop(pool);
    let buffer = make(config.arena_bytes);
    let mut pool = lock_scratch(scratch);
    pool.creating = pool.creating.saturating_sub(1);
    let arena = Arc::new(Scratch {
        buffer: buffer?,
        bytes: config.arena_bytes,
        used: AtomicU64::new(len),
    });
    pool.arenas.push(arena.clone());
    Some((arena.buffer.clone(), 0, arena))
}

fn pass() -> Option<&'static Pass> {
    PASS.get_or_init(|| {
        let made = make_pass();
        if let Err(e) = &made {
            tracing::warn!(error = %e, "GPU mip detile unavailable; using CPU detile");
        }
        made.ok()
    })
    .as_ref()
}

fn make_pass() -> windows::core::Result<Pass> {
    let host = crate::host::host().ok_or_else(windows::core::Error::empty)?;
    make_pass_for(&host.device)
}

fn make_pass_for(device: &ID3D12Device) -> windows::core::Result<Pass> {
    let params = [
        crate::host::root_param_constants(0, 26),
        crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
        crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
    ];
    let root = crate::host::root_signature_from_params(device, &params)?;
    let tile8 = crate::perf_flags::detile_tile8();
    let shader = detile_shader(tile8);
    if tile8 && !shader.contains("[numthreads(8, 8, 1)]") {
        // The 64x1 shape the replace looks for is gone from the
        // source: no pass (CPU detile) rather than an 8x8 dispatch
        // over a 64x1 shader, which would leave most of every mip
        // unwritten.
        return Err(windows::core::Error::empty());
    }
    // SAFETY: the descriptions and compiled bytes live through their calls.
    unsafe {
        let code = crate::host::compile(&*shader, s!("main"), s!("cs_5_1"))?;
        // The desc's root signature is a `ManuallyDrop<Option<..>>`:
        // hand it a clone (one AddRef) and drop that clone by hand
        // after the call (one Release), instead of a `transmute_copy`
        // of the pointer. A bare clone left in the `ManuallyDrop`
        // would leak the reference; the manual drop balances it.
        let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            CS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: code.as_ptr().cast(),
                BytecodeLength: code.len(),
            },
            ..Default::default()
        };
        let pipeline = device.CreateComputePipelineState(&desc);
        std::mem::ManuallyDrop::drop(&mut desc.pRootSignature);
        let pipeline = pipeline?;
        Ok(Pass { root, pipeline, tile8 })
    }
}

/// Whether GPU detiling is on (`CLANCY_GPU_DETILE=1` or `on`, opt-in;
/// in the vodka launcher it is on by default, with a kill-switch). Off,
/// every mip stays on the CPU detile path. The switch is runtime-only
/// and never enters a shader-cache key (the shader here is an internal
/// FXC `cs_5_1` helper, not a title pipeline).
pub(crate) fn enabled() -> bool {
    crate::perf_flags::gpu_detile()
}

/// The source upload and scratch output must live until the mip send finishes.
///
/// Lifetime, end to end (audited V3.3): a reservation's segment is
/// held by this value's `_scratch` Arc, so `output_buffer_in` never
/// hands the same segment out twice while a `Prepared` (or a clone)
/// lives -- an arena is only rewound to offset 0 when the pool is
/// its sole owner. When the send records the op, `Host::mips_send`'s
/// `gpu_batch` clones `raw` into its `buffers` and
/// `(output, scratch_hold())` into its `gpu_holds`, which the caller
/// retains through the submission, so the dispatch and the copy read
/// live resources even if every `Prepared` is dropped right after
/// recording. No fence wait in `Drop` is needed: reuse of a segment
/// is ordered after the submission that used it on the same queue,
/// and the Arc hold is what keeps the segment out of circulation
/// until then.
#[derive(Clone)]
pub(crate) struct Prepared {
    pub raw: ID3D12Resource,
    pub raw_at: u64,
    pub output: ID3D12Resource,
    output_at: u64,
    _scratch: Arc<Scratch<ID3D12Resource>>,
    pub footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    params: [u32; 26],
    /// The source and footprint extents, for the job-list
    /// planner's arena-offset bounds check (`CLANCY_DETILE_JOBLIST`).
    source_bytes: u64,
    output_bytes: u64,
}

impl Prepared {
    pub(crate) fn scratch_hold(&self) -> Arc<Scratch<ID3D12Resource>> {
        self._scratch.clone()
    }
}

impl Drop for Prepared {
    fn drop(&mut self) {
        // The scratch arena lifetime is managed by `gpu_holds` in
        // `Host::mips_send`, which retains a clone of `_scratch` via
        // `scratch_hold()` until the submission retires (after GPU
        // completion on the same queue). This `Drop` does nothing;
        // releasing `_scratch` here is safe because `gpu_holds` holds
        // the last strong reference until the GPU work is done.
    }
}

// SAFETY: All fields are `Send` (COM interfaces and `Arc<Scratch<T>>` where
// `Scratch<T>` contains only `Send` types). The `_scratch` Arc's lifetime
// is bounded by the submission via `gpu_holds` + `retire`, not by this
// value's thread affinity. Moving `Prepared` across threads is safe as
// long as it reaches `gpu_batch` before being dropped, which the call
// graph guarantees (prepare -> Op -> queue -> gpu_batch -> gpu_holds).
unsafe impl Send for Prepared {}

/// One GPU detile attempt, for the refusal counters: declined attempts
/// are counted by reason, prepared ones as prepared, and the totals are
/// said in the log every 1,000 attempts (`CLANCY_DETILE_STATS`, and
/// only while GPU detile is on: with it off every mip would count as
/// refused and say nothing). Off, one OnceLock load.
pub(crate) fn prepare(
    layout: &Layout,
    mip: u32,
    source: &[u8],
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    output_bytes: u64,
) -> Option<Prepared> {
    prepare_floor(layout, mip, source, footprint, output_bytes, None)
}

/// [`prepare`] for one piece of a small-mip lot
/// (`CLANCY_DETILE_BATCH_SMALL`, V3 Sprint 1): the small floor is
/// lifted for this piece only, and only where
/// [`batch_small_bytes`] says the floor was its sole refusal, so a
/// structural refusal can never ride the lot onto the GPU. The lot
/// gate itself (count and aggregate bytes) is the caller's
/// (`crate::mips::detile`); a failed preparation falls back to the
/// CPU detile there, piece by piece, as a declined [`prepare`] does.
pub(crate) fn prepare_batch_small(
    layout: &Layout,
    mip: u32,
    source: &[u8],
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    output_bytes: u64,
) -> Option<Prepared> {
    if batch_small_bytes(layout, mip).is_none() {
        return None;
    }
    prepare_floor(layout, mip, source, footprint, output_bytes, Some(0))
}

fn prepare_floor(
    layout: &Layout,
    mip: u32,
    source: &[u8],
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    output_bytes: u64,
    floor: Option<u64>,
) -> Option<Prepared> {
    if !enabled() {
        return None;
    }
    let bytes = source.len() as u64;
    match prepare_on(layout, mip, source, footprint, output_bytes, floor) {
        Ok(prepared) => {
            note(None, bytes, output_bytes);
            Some(prepared)
        }
        Err(reason) => {
            note(Some(reason), bytes, 0);
            None
        }
    }
}

/// [`prepare`] with GPU detile on: the same declines, in the same
/// order, each with its reason for the counters. Every refusal falls
/// back to the CPU detile in the caller, as before.
fn prepare_on(
    layout: &Layout,
    mip: u32,
    source: &[u8],
    mut footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    output_bytes: u64,
    floor: Option<u64>,
) -> Result<Prepared, Refusal> {
    let config = scratch_config(wide());
    if let Some(reason) =
        refusal_floor(layout, mip, wide(), floor.unwrap_or_else(|| min_bytes(wide(), small())))
    {
        return Err(reason);
    }
    if pass().is_none() {
        return Err(Refusal::NoPass);
    }
    if source.len() > u32::MAX as usize {
        return Err(Refusal::SourceTooBig);
    }
    let host = crate::host::host().ok_or(Refusal::NoHost)?;
    let params = parameters(layout, mip, footprint.Footprint.RowPitch).ok_or(Refusal::Params)?;
    let (output, output_at, scratch) =
        output_buffer(output_bytes, config, |size| {
            host.uav_buffer(Pool::Streamed, size)
        })
        .ok_or(if output_bytes == 0 || output_bytes > config.arena_bytes {
            Refusal::OutputTooBig
        } else {
            Refusal::NoScratch
        })?;
    let (raw, raw_at, data) =
        crate::texevents::upload_memory(source.len() as u64).ok_or(Refusal::NoUpload)?;
    // SAFETY: upload_memory maps at least source.len() writable bytes at data.
    unsafe { std::ptr::copy_nonoverlapping(source.as_ptr(), data, source.len()) };
    footprint.Offset = output_at;
    Ok(Prepared {
        raw,
        raw_at,
        output,
        output_at,
        _scratch: scratch,
        footprint,
        params,
        source_bytes: source.len() as u64,
        output_bytes,
    })
}

/// The shader constants for `mip`. The caller (`prepare_on`) has
/// already passed `refusal`; this only computes addresses, so the
/// tests can check every tail mip, including the small ones the
/// `Small` floor keeps on the CPU. Outside the tail the source starts
/// at the mip's first block and `tail_x`/`tail_y` are 0; in the tail
/// the source is the whole tail block (`crate::mips::place` gives it
/// `layout.alignment` bytes from the slice's start) and the mip starts
/// at (`tail_x`, `tail_y`) inside it, as `Layout::offset` shifts the
/// position by the same origin.
fn parameters(layout: &Layout, mip: u32, row_pitch: u32) -> Option<[u32; 26]> {
    let m = layout.mips.get(mip as usize)?;
    let tail = m.tail;
    let mut params = [0u32; 26];
    params[..8].copy_from_slice(&[
        m.width,
        m.height,
        row_pitch,
        layout.desc.element_bytes,
        layout.block[0].trailing_zeros(),
        layout.block[1].trailing_zeros(),
        m.pitch / layout.block[0],
        layout.alignment.try_into().ok()?,
    ]);
    params[24] = tail.map_or(0, |t| t.x);
    params[25] = tail.map_or(0, |t| t.y);
    // The bit patterns are the block-local axis offsets the shader
    // ORs for sx = x + tail_x. In the tail, offset(x, 0) - offset(0, 0)
    // is not that pattern (the origin's bits are already in the base,
    // and x + tail_x carries), so probe a clone with the tail taken
    // off and the mip widened to the whole block: its offset(1 << bit,
    // 0) is the pattern itself. Every in-block bit is filled there,
    // including bits only tail_x/tail_y set. Outside the tail the
    // probing is as before, bits past the mip's size left 0 (x and y
    // never set them).
    let stripped;
    let probe = if tail.is_some() {
        let mut l = layout.clone();
        l.mips[mip as usize].tail = None;
        l.mips[mip as usize].offset = 0;
        l.mips[mip as usize].width = l.block[0];
        l.mips[mip as usize].height = l.block[1];
        stripped = l;
        &stripped
    } else {
        layout
    };
    let base = probe.offset(mip, 0, 0, 0).ok()?;
    for bit in 0..8 {
        let at = 1 << bit;
        if at < probe.block[0] && (tail.is_some() || at < m.width) {
            params[8 + bit] = (probe.offset(mip, at, 0, 0).ok()? - base).try_into().ok()?;
        }
        if at < probe.block[1] && (tail.is_some() || at < m.height) {
            params[16 + bit] = (probe.offset(mip, 0, at, 0).ok()? - base).try_into().ok()?;
        }
    }
    Some(params)
}

/// Records one dispatch and leaves its output ready for CopyTextureRegion.
/// prepare() established the pipeline and valid resource sizes first.
///
/// # Safety
///
/// The caller must provide an open graphics command list and keep `prepared`'s
/// resources alive until the GPU finishes executing the submission.
// SAFETY: caller supplies an open list and keeps prepared resources alive through execution.
pub(crate) unsafe fn record(list: &ID3D12GraphicsCommandList, prepared: &Prepared) {
    let Some(pass) = pass() else { return };
    // SAFETY: the caller owns an open list and live resources.
    unsafe { record_with(pass, list, prepared) };
}

/// Records one dispatch only, with no barriers: the caller moves
/// `prepared.output` COMMON -> UNORDERED_ACCESS before a run of these
/// and UNORDERED_ACCESS -> COPY_SOURCE after it, so a run of
/// `Op::GpuUpload` costs three barrier calls however long it is
/// (`Host::mips_send`).
///
/// # Safety
/// As [`record`]: an open graphics command list, `prepared`'s
/// resources alive until the GPU finishes, and its output already in
/// the unordered-access state.
// SAFETY: caller supplies an open list, a UAV-state output, and keeps
// prepared resources alive through execution.
pub(crate) unsafe fn record_dispatch(list: &ID3D12GraphicsCommandList, prepared: &Prepared) {
    let Some(pass) = pass() else { return };
    // SAFETY: as this function's contract above.
    unsafe { dispatch_with(pass, list, prepared) };
}

/// Records a run of dispatches (a `Host::mips_send` GpuUpload run,
/// barriers already recorded by the caller as for
/// [`record_dispatch`]). With `CLANCY_DETILE_BATCH_STATE` the root
/// signature and pipeline are set once for the run
/// ([`state_sets`]): nothing between the dispatches changes either,
/// each still binds its own constants and views, and the list is
/// left in the same compute state the per-dispatch sets left it. An
/// empty run records and sets nothing. Off, each dispatch records
/// exactly as [`record_dispatch`] did.
///
/// With `CLANCY_DETILE_JOBLIST`, each maximal segment of the run
/// sharing one source upload arena and one scratch arena records
/// as one job-list dispatch ([`JOBLIST_SHADER`]) where it has at
/// least [`JOBLIST_MIN_JOBS`] pieces and every piece plans; the
/// job tables are returned for the caller to hold through the
/// submission, like the raw uploads. With
/// `CLANCY_DETILE_JOBLIST_GROUP`, segments sharing one arena pair
/// but separated by another pair form one job list first (the
/// caller's contract lets every dispatch precede the first copy:
/// footprints never overlap and copy order is kept); a group that
/// cannot form one falls back to its own segments. A segment that
/// cannot form a
/// job list records per piece exactly as above, so the fallback is
/// the current path, piece by piece. The copies after the run read
/// the same scratch segments either way: the kernel writes each
/// piece's footprint at its own offset with the per-piece
/// addressing.
///
/// # Safety
/// As [`record_dispatch`], for every prepared mip in the run.
pub(crate) unsafe fn record_dispatches<'a>(
    list: &ID3D12GraphicsCommandList,
    run: impl IntoIterator<Item = &'a Prepared>,
) -> Vec<ID3D12Resource> {
    let run: Vec<&Prepared> = run.into_iter().collect();
    if run.is_empty() {
        return Vec::new();
    }
    let Some(pass) = pass() else {
        // The per-piece pass itself is unavailable: nothing records
        // (as before), but with the job list on that must not be
        // silent -- it would mask the gate entirely.
        if crate::perf_flags::detile_joblist() {
            note_joblist_no_perpiece_pass(run.len());
        }
        return Vec::new();
    };
    // SAFETY: the caller's contract above.
    unsafe {
        if !crate::perf_flags::detile_joblist() {
            if crate::perf_flags::detile_batch_state() {
                set_state(pass, list);
                for prepared in run {
                    dispatch_bound(list, prepared, pass.tile8);
                }
            } else {
                for prepared in run {
                    dispatch_with(pass, list, prepared);
                }
            }
            return Vec::new();
        }
        use windows::core::Interface;
        let keys: Vec<(usize, usize)> = run
            .iter()
            .map(|p| (p.raw.as_raw() as usize, p.output.as_raw() as usize))
            .collect();
        let units = joblist_units(&keys, crate::perf_flags::detile_joblist_group());
        let mut holds = Vec::new();
        for unit in &units {
            let segments = unit_segments(unit);
            if segments.len() > 1 {
                // Grouped unit (`CLANCY_DETILE_JOBLIST_GROUP`): one
                // job list over every piece sharing this arena
                // pair, wherever it sat in the run. A decline is
                // counted by reason and falls through to the
                // unit's own segments below, so grouping never
                // captures less than the ungrouped path -- at worst
                // it paid one extra plan (and one failed table
                // allocation) before the same segment attempts.
                let pieces: Vec<&Prepared> = unit.iter().map(|&i| run[i]).collect();
                // SAFETY: the caller's contract above; every piece
                // of a unit shares one arena pair by construction.
                match try_joblist(list, &pieces) {
                    Ok((table, jobs, dispatches)) => {
                        note_joblist_group(segments.len(), pieces.len(), Ok(()));
                        note_joblist_segment(pieces.len(), pieces.iter().map(|p| p.output_bytes).sum(), pieces.iter().map(|p| p.output_bytes).max().unwrap_or(0), Ok((jobs, dispatches)));
                        holds.push(table);
                        continue;
                    }
                    Err(reason) => {
                        note_joblist_group(segments.len(), pieces.len(), Err(reason));
                    }
                }
            }
            for segment in segments {
                let pieces: Vec<&Prepared> = segment.iter().map(|&i| run[i]).collect();
                // SAFETY: the caller's contract above.
                record_unit(list, pass, &pieces, &mut holds);
            }
        }
        holds
    }
}

/// One job-list attempt over pieces sharing one arena pair: the
/// same attempts in the same order as the old short-circuit chain,
/// each decline named for the fallback counters -- too_small is
/// expected and harmless, no_pass is grave, plan_declined is arena
/// addressing, no_table is upload memory. On `Ok` the dispatch is
/// recorded and the job table is returned for the caller to hold
/// through the submission; on `Err` nothing was recorded.
///
/// # Safety
/// As [`record_dispatch`], for every piece, and every piece shares
/// `pieces[0]`'s source and scratch arenas (the units
/// [`joblist_units`] builds guarantee it; a wrong arena would bind
/// one piece's offsets into another piece's buffers).
unsafe fn try_joblist(
    list: &ID3D12GraphicsCommandList,
    pieces: &[&Prepared],
) -> Result<(ID3D12Resource, usize, usize), JoblistFallback> {
    if pieces.len() < joblist_min(crate::perf_flags::detile_joblist_small()) {
        return Err(JoblistFallback::TooSmall);
    }
    let Some(job_pass) = joblist_pass() else {
        return Err(JoblistFallback::NoPass);
    };
    let Some((plans, total_groups)) = plan_jobs(pieces.iter().copied(), job_pass.tile8) else {
        return Err(JoblistFallback::PlanDeclined);
    };
    let bytes = (plans.len() * JOB_WORDS * 4) as u64;
    let Some((table, table_at, data)) = crate::texevents::upload_memory(bytes) else {
        return Err(JoblistFallback::NoTable);
    };
    // SAFETY: upload_memory maps at least `bytes` writable bytes at
    // `data`, and the plans' words are exactly `bytes` of job
    // records; the caller's contract covers the dispatch.
    unsafe {
        for (i, plan) in plans.iter().enumerate() {
            std::ptr::copy_nonoverlapping(
                plan.words.as_ptr().cast::<u8>(),
                data.add(i * JOB_WORDS * 4),
                JOB_WORDS * 4,
            );
        }
        record_joblist(
            list,
            job_pass,
            &pieces[0].raw,
            &pieces[0].output,
            &table,
            table_at,
            plans.len(),
            total_groups,
        );
    }
    Ok((table, plans.len(), joblist_chunks(total_groups).len()))
}

/// One maximal segment: its job list, or per piece exactly as the
/// ungrouped path records it, counted either way.
///
/// # Safety
/// As [`try_joblist`], with `pass` the per-piece pass.
unsafe fn record_unit(
    list: &ID3D12GraphicsCommandList,
    pass: &Pass,
    pieces: &[&Prepared],
    holds: &mut Vec<ID3D12Resource>,
) {
    // SAFETY: the caller's contract above.
    match unsafe { try_joblist(list, pieces) } {
        Ok((table, jobs, dispatches)) => {
            note_joblist_segment(pieces.len(), pieces.iter().map(|p| p.output_bytes).sum(), pieces.iter().map(|p| p.output_bytes).max().unwrap_or(0), Ok((jobs, dispatches)));
            holds.push(table);
        }
        Err(reason) => {
            note_joblist_segment(pieces.len(), pieces.iter().map(|p| p.output_bytes).sum(), pieces.iter().map(|p| p.output_bytes).max().unwrap_or(0), Err(reason));
            // SAFETY: the caller's contract above.
            unsafe {
                if crate::perf_flags::detile_batch_state() {
                    set_state(pass, list);
                    for prepared in pieces {
                        dispatch_bound(list, prepared, pass.tile8);
                    }
                } else {
                    for prepared in pieces {
                        dispatch_with(pass, list, prepared);
                    }
                }
            }
        }
    }
}

// SAFETY: caller supplies an open list.
unsafe fn set_state(pass: &Pass, list: &ID3D12GraphicsCommandList) {
    // SAFETY: the list is open.
    unsafe {
        list.SetComputeRootSignature(&pass.root);
        list.SetPipelineState(&pass.pipeline);
    }
}

// SAFETY: caller supplies an open list and keeps prepared resources alive through execution.
unsafe fn dispatch_with(pass: &Pass, list: &ID3D12GraphicsCommandList, prepared: &Prepared) {
    // SAFETY: the list is open, the resources live through the submission, and
    // prepare established row, source, and output bounds.
    unsafe {
        set_state(pass, list);
        dispatch_bound(list, prepared, pass.tile8);
    }
}

/// One dispatch with the root signature and pipeline already set
/// ([`set_state`]): its constants, views and size only.
///
/// # Safety
/// As [`dispatch_with`], with the pass's state set on the list and
/// nothing since that changed it.
// SAFETY: caller supplies an open list, the pass's state set, and keeps
// prepared resources alive through execution.
unsafe fn dispatch_bound(list: &ID3D12GraphicsCommandList, prepared: &Prepared, tile8: bool) {
    // SAFETY: the list is open, the resources live through the submission, and
    // prepare established row, source, and output bounds.
    unsafe {
        list.SetComputeRoot32BitConstants(0, 26, prepared.params.as_ptr().cast(), 0);
        list.SetComputeRootShaderResourceView(
            1,
            prepared.raw.GetGPUVirtualAddress() + prepared.raw_at,
        );
        list.SetComputeRootUnorderedAccessView(
            2,
            prepared.output.GetGPUVirtualAddress() + prepared.output_at,
        );
        let (groups_x, groups_y) =
            dispatch_groups(prepared.params[0], prepared.params[1], tile8);
        list.Dispatch(groups_x, groups_y, 1);
    }
}


/// Job-list detile (`CLANCY_DETILE_JOBLIST`): one dispatch for a
/// segment of a `Host::mips_send` run whose pieces share one source
/// upload arena and one scratch arena, instead of one dispatch per
/// piece. Each job record is the piece's 26 per-piece parameters
/// plus its source and destination offsets inside the shared
/// arenas and its workgroup range, so the kernel below computes
/// exactly the addresses [`SHADER`] computes per piece and writes
/// the same bytes; only the recording changes (one dispatch, one
/// set of root views and a job table, against 26 root constants,
/// two root views and a dispatch per piece). A segment that cannot
/// form a job list records per piece, as before.
const JOBLIST_SHADER: &str = r#"
cbuffer JobParams : register(b0) {
    uint job_count, group_offset, tile8_flag, pad;
};
ByteAddressBuffer tiled : register(t0);
ByteAddressBuffer jobs : register(t1);
RWByteAddressBuffer out_bytes : register(u0);
// One job record is 32 words: the 26 per-piece parameters of the
// single-mip shader, then src_off, dst_off, group_prefix,
// groups_x, groups_y and a pad word.
[numthreads(64, 1, 1)]
void main(uint3 gid : SV_GroupID, uint3 tid : SV_GroupThreadID) {
    uint group = group_offset + gid.x;
    // The job whose group range holds `group`: the largest job
    // with group_prefix <= group (prefixes are increasing and the
    // first is 0).
    uint lo = 0, hi = job_count;
    while (lo + 1 < hi) {
        uint mid = (lo + hi) / 2;
        if (jobs.Load(mid * 128 + 112) <= group) lo = mid;
        else hi = mid;
    }
    uint base = lo * 128;
    uint width = jobs.Load(base);
    uint height = jobs.Load(base + 4);
    uint row_pitch = jobs.Load(base + 8);
    uint bpe = jobs.Load(base + 12);
    uint local = group - jobs.Load(base + 112);
    uint groups_x = jobs.Load(base + 116);
    uint gx = local % groups_x, gy = local / groups_x;
    uint x = gx * (tile8_flag != 0 ? 8 : 64) + tid.x;
    uint y = gy * (tile8_flag != 0 ? 8 : 1) + tid.y;
    if (x >= width || y >= height) return;
    uint sx = x + jobs.Load(base + 96), sy = y + jobs.Load(base + 100);
    // The arena offset is added after the OR patterns below: it is
    // not block-aligned in general, so OR-ing patterns onto it
    // would corrupt the address where their bits overlap.
    uint src = (((sy >> jobs.Load(base + 20)) * jobs.Load(base + 24))
        + (sx >> jobs.Load(base + 16))) * jobs.Load(base + 28);
    src |= ((sx & 1) != 0 ? jobs.Load(base + 32) : 0)
        | ((sx & 2) != 0 ? jobs.Load(base + 36) : 0);
    src |= ((sx & 4) != 0 ? jobs.Load(base + 40) : 0)
        | ((sx & 8) != 0 ? jobs.Load(base + 44) : 0);
    src |= ((sx & 16) != 0 ? jobs.Load(base + 48) : 0)
        | ((sx & 32) != 0 ? jobs.Load(base + 52) : 0);
    src |= ((sx & 64) != 0 ? jobs.Load(base + 56) : 0)
        | ((sx & 128) != 0 ? jobs.Load(base + 60) : 0);
    src |= ((sy & 1) != 0 ? jobs.Load(base + 64) : 0)
        | ((sy & 2) != 0 ? jobs.Load(base + 68) : 0);
    src |= ((sy & 4) != 0 ? jobs.Load(base + 72) : 0)
        | ((sy & 8) != 0 ? jobs.Load(base + 76) : 0);
    src |= ((sy & 16) != 0 ? jobs.Load(base + 80) : 0)
        | ((sy & 32) != 0 ? jobs.Load(base + 84) : 0);
    src |= ((sy & 64) != 0 ? jobs.Load(base + 88) : 0)
        | ((sy & 128) != 0 ? jobs.Load(base + 92) : 0);
    src += jobs.Load(base + 104);
    uint dst = jobs.Load(base + 108) + y * row_pitch + x * bpe;
    if (bpe == 8) out_bytes.Store2(dst, tiled.Load2(src));
    else out_bytes.Store4(dst, tiled.Load4(src));
}
"#;


/// The job-list kernel with the record loaded once per workgroup
/// into groupshared (`CLANCY_DETILE_JOBLIST_LDS`): thread 0 runs
/// the same binary search, threads 0-31 load one word of the
/// 32-word record each, both barriers sit before any return (the
/// edge guard stays after them), and the body below is the
/// JOBLIST_SHADER body reading `job[...]` instead of repeating
/// ~22 uniform `jobs.Load`s in all 64 threads.
const JOBLIST_SHADER_LDS: &str = r#"
cbuffer JobParams : register(b0) {
    uint job_count, group_offset, tile8_flag, pad;
};
ByteAddressBuffer tiled : register(t0);
ByteAddressBuffer jobs : register(t1);
RWByteAddressBuffer out_bytes : register(u0);
groupshared uint job[32];
groupshared uint job_base;
[numthreads(64, 1, 1)]
void main(uint3 gid : SV_GroupID, uint3 tid : SV_GroupThreadID, uint flat : SV_GroupIndex) {
    uint group = group_offset + gid.x;
    if (flat == 0) {
        uint lo = 0, hi = job_count;
        while (lo + 1 < hi) {
            uint mid = (lo + hi) / 2;
            if (jobs.Load(mid * 128 + 112) <= group) lo = mid;
            else hi = mid;
        }
        job_base = lo * 128;
    }
    GroupMemoryBarrierWithGroupSync();
    if (flat < 32) job[flat] = jobs.Load(job_base + flat * 4);
    GroupMemoryBarrierWithGroupSync();
    uint width = job[0];
    uint height = job[1];
    uint row_pitch = job[2];
    uint bpe = job[3];
    uint local = group - job[28];
    uint groups_x = job[29];
    uint gx = local % groups_x, gy = local / groups_x;
    uint x = gx * (tile8_flag != 0 ? 8 : 64) + tid.x;
    uint y = gy * (tile8_flag != 0 ? 8 : 1) + tid.y;
    if (x >= width || y >= height) return;
    uint sx = x + job[24], sy = y + job[25];
    uint src = (((sy >> job[5]) * job[6]) + (sx >> job[4])) * job[7];
    src |= ((sx & 1) != 0 ? job[8] : 0) | ((sx & 2) != 0 ? job[9] : 0);
    src |= ((sx & 4) != 0 ? job[10] : 0) | ((sx & 8) != 0 ? job[11] : 0);
    src |= ((sx & 16) != 0 ? job[12] : 0) | ((sx & 32) != 0 ? job[13] : 0);
    src |= ((sx & 64) != 0 ? job[14] : 0) | ((sx & 128) != 0 ? job[15] : 0);
    src |= ((sy & 1) != 0 ? job[16] : 0) | ((sy & 2) != 0 ? job[17] : 0);
    src |= ((sy & 4) != 0 ? job[18] : 0) | ((sy & 8) != 0 ? job[19] : 0);
    src |= ((sy & 16) != 0 ? job[20] : 0) | ((sy & 32) != 0 ? job[21] : 0);
    src |= ((sy & 64) != 0 ? job[22] : 0) | ((sy & 128) != 0 ? job[23] : 0);
    src += job[26];
    uint dst = job[27] + y * row_pitch + x * bpe;
    if (bpe == 8) out_bytes.Store2(dst, tiled.Load2(src));
    else out_bytes.Store4(dst, tiled.Load4(src));
}
"#;

/// Words in one job record (128 bytes).
const JOB_WORDS: usize = 32;
/// The smallest segment recorded as a job list: below this the job
/// table's allocation and copy are not worth one dispatch saved,
/// and the segment records per piece as before.
const JOBLIST_MIN_JOBS: usize = 4;
/// The job-list floor with the small-segment cell
/// (`CLANCY_DETILE_JOBLIST_SMALL`): 2 pieces, never 1 (a table
/// for one piece saves no dispatch). Pure.
fn joblist_min(small: bool) -> usize {
    if small { 2 } else { JOBLIST_MIN_JOBS }
}
/// D3D12's dispatch limit on one axis: a job list with more
/// workgroups records as consecutive dispatches over group ranges.
const JOBLIST_MAX_GROUPS_X: u32 = 65_535;

static JOBLIST_PASS: OnceLock<Option<Pass>> = OnceLock::new();
static JOBLIST_DISPATCHES: AtomicU64 = AtomicU64::new(0);
static JOBLIST_JOBS: AtomicU64 = AtomicU64::new(0);
static JOBLIST_FALLBACK_SEGMENTS: AtomicU64 = AtomicU64::new(0);
/// Fallback accounting (cppnext frente B): totals are the
/// denominator the fallback count was missing, and the reason
/// split separates the expected (too_small) from the grave
/// (no_pass). Said on the first segment and every 1,000 segments
/// processed, success or not -- a run where everything falls back
/// is exactly the run that must log.
static JOBLIST_SEGMENTS: AtomicU64 = AtomicU64::new(0);
static JOBLIST_PIECES: AtomicU64 = AtomicU64::new(0);
static JOBLIST_SUCCESS_SEGMENTS: AtomicU64 = AtomicU64::new(0);
static JOBLIST_FALLBACK_PIECES: AtomicU64 = AtomicU64::new(0);
static JOBLIST_FALLBACK_BY_REASON: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static JOBLIST_FALLBACK_PIECES_BY_REASON: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// `too_small` segments by size (1, 2, 3 pieces): separates what
/// the floor of 4 refused into what the small cell captures
/// (2-3) and what stays per piece either way (1).
static JOBLIST_TOO_SMALL_SIZES: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// V4.22 detile bytes (behind `CLANCY_DETILE_STATS`, the
/// detile_bytes cell): output bytes by path -- job-list,
/// fallback, singleton fallback -- and the largest fallback
/// piece, so a singleton of 8 MiB no longer weighs the same
/// as one of 4 KiB in the line. Counters only.
static JOBLIST_BYTES: AtomicU64 = AtomicU64::new(0);
static JOBLIST_FALLBACK_BYTES: AtomicU64 = AtomicU64::new(0);
static JOBLIST_SINGLETON_BYTES: AtomicU64 = AtomicU64::new(0);
static JOBLIST_FALLBACK_LARGEST: AtomicU64 = AtomicU64::new(0);
static JOBLIST_NO_PERPIECE_RUNS: AtomicU64 = AtomicU64::new(0);
static JOBLIST_NO_PERPIECE_PIECES: AtomicU64 = AtomicU64::new(0);
/// Grouping accounting (`CLANCY_DETILE_JOBLIST_GROUP`): attempts are
/// units spanning more than one maximal segment; a success says how
/// many source segments it merged (merged = source - 1 dispatches
/// and tables saved, before chunking) and how many pieces it
/// captured -- including pieces of too-small segments that only
/// reach the floor grouped. A decline is counted by the same
/// reasons and then falls back to the unit's own segments, whose
/// outcomes the segment counters above still record, so the two
/// readings never double-count a piece.
static JOBLIST_GROUP_ATTEMPTS: AtomicU64 = AtomicU64::new(0);
static JOBLIST_GROUP_SUCCESS: AtomicU64 = AtomicU64::new(0);
static JOBLIST_GROUP_SOURCE_SEGMENTS: AtomicU64 = AtomicU64::new(0);
static JOBLIST_GROUP_MERGED_SEGMENTS: AtomicU64 = AtomicU64::new(0);
static JOBLIST_GROUP_PIECES: AtomicU64 = AtomicU64::new(0);
static JOBLIST_GROUP_FALLBACK_BY_REASON: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// Why a segment recorded per piece instead of as a job list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum JoblistFallback {
    TooSmall,
    NoPass,
    PlanDeclined,
    NoTable,
}

impl JoblistFallback {
    fn index(self) -> usize {
        match self {
            Self::TooSmall => 0,
            Self::NoPass => 1,
            Self::PlanDeclined => 2,
            Self::NoTable => 3,
        }
    }
}

/// Whether the segment total just reached is a reporting point:
/// the first segment, then every 1,000 processed.
fn joblist_log_due(total_segments: u64) -> bool {
    total_segments == 1 || (total_segments > 0 && total_segments.is_multiple_of(1000))
}

fn joblist_log_line() {
    let by_reason = |counts: &[AtomicU64; 4]| {
        [
            counts[0].load(Ordering::Relaxed),
            counts[1].load(Ordering::Relaxed),
            counts[2].load(Ordering::Relaxed),
            counts[3].load(Ordering::Relaxed),
        ]
    };
    tracing::info!(
        "gpu detile job list (CLANCY_DETILE_JOBLIST): {} segments ({} pieces),          {} job-list segments, {} dispatches for {} jobs,          {} fallback segments ({} pieces) by reason too_small/no_pass/plan_declined/no_table          segments {:?} pieces {:?}, too_small sizes 1/2/3 {:?}, no per-piece pass {} runs ({} pieces),          group (CLANCY_DETILE_JOBLIST_GROUP): {} attempts, {} grouped          ({} source segments, {} merged, {} pieces),          group fallback by reason {:?}, bytes job-list {:.2} MiB fallback {:.2} MiB singleton {:.2} MiB largest fallback piece {:.2} MiB",
        JOBLIST_SEGMENTS.load(Ordering::Relaxed),
        JOBLIST_PIECES.load(Ordering::Relaxed),
        JOBLIST_SUCCESS_SEGMENTS.load(Ordering::Relaxed),
        JOBLIST_DISPATCHES.load(Ordering::Relaxed),
        JOBLIST_JOBS.load(Ordering::Relaxed),
        JOBLIST_FALLBACK_SEGMENTS.load(Ordering::Relaxed),
        JOBLIST_FALLBACK_PIECES.load(Ordering::Relaxed),
        by_reason(&JOBLIST_FALLBACK_BY_REASON),
        by_reason(&JOBLIST_FALLBACK_PIECES_BY_REASON),
        [
            JOBLIST_TOO_SMALL_SIZES[0].load(Ordering::Relaxed),
            JOBLIST_TOO_SMALL_SIZES[1].load(Ordering::Relaxed),
            JOBLIST_TOO_SMALL_SIZES[2].load(Ordering::Relaxed),
        ],
        JOBLIST_NO_PERPIECE_RUNS.load(Ordering::Relaxed),
        JOBLIST_NO_PERPIECE_PIECES.load(Ordering::Relaxed),
        JOBLIST_GROUP_ATTEMPTS.load(Ordering::Relaxed),
        JOBLIST_GROUP_SUCCESS.load(Ordering::Relaxed),
        JOBLIST_GROUP_SOURCE_SEGMENTS.load(Ordering::Relaxed),
        JOBLIST_GROUP_MERGED_SEGMENTS.load(Ordering::Relaxed),
        JOBLIST_GROUP_PIECES.load(Ordering::Relaxed),
        by_reason(&JOBLIST_GROUP_FALLBACK_BY_REASON),
        JOBLIST_BYTES.load(Ordering::Relaxed) as f64 / 1_048_576.0,
        JOBLIST_FALLBACK_BYTES.load(Ordering::Relaxed) as f64 / 1_048_576.0,
        JOBLIST_SINGLETON_BYTES.load(Ordering::Relaxed) as f64 / 1_048_576.0,
        JOBLIST_FALLBACK_LARGEST.load(Ordering::Relaxed) as f64 / 1_048_576.0,
    );
}

/// One segment processed: `Ok((jobs, dispatches))` recorded as a
/// job list, `Err(reason)` recorded per piece.
fn note_joblist_segment(
    pieces: usize,
    bytes: u64,
    largest: u64,
    outcome: Result<(usize, usize), JoblistFallback>,
) {
    JOBLIST_PIECES.fetch_add(pieces as u64, Ordering::Relaxed);
    if crate::perf_flags::detile_stats() {
        match outcome {
            Ok(_) => {
                JOBLIST_BYTES.fetch_add(bytes, Ordering::Relaxed);
            }
            Err(_) => {
                JOBLIST_FALLBACK_BYTES.fetch_add(bytes, Ordering::Relaxed);
                if pieces == 1 {
                    JOBLIST_SINGLETON_BYTES.fetch_add(bytes, Ordering::Relaxed);
                }
                JOBLIST_FALLBACK_LARGEST.fetch_max(largest, Ordering::Relaxed);
            }
        }
    }
    match outcome {
        Ok((jobs, dispatches)) => {
            JOBLIST_SUCCESS_SEGMENTS.fetch_add(1, Ordering::Relaxed);
            JOBLIST_JOBS.fetch_add(jobs as u64, Ordering::Relaxed);
            JOBLIST_DISPATCHES.fetch_add(dispatches as u64, Ordering::Relaxed);
        }
        Err(reason) => {
            JOBLIST_FALLBACK_SEGMENTS.fetch_add(1, Ordering::Relaxed);
            JOBLIST_FALLBACK_PIECES.fetch_add(pieces as u64, Ordering::Relaxed);
            JOBLIST_FALLBACK_BY_REASON[reason.index()].fetch_add(1, Ordering::Relaxed);
            JOBLIST_FALLBACK_PIECES_BY_REASON[reason.index()]
                .fetch_add(pieces as u64, Ordering::Relaxed);
            if reason == JoblistFallback::TooSmall && (1..=3).contains(&pieces) {
                JOBLIST_TOO_SMALL_SIZES[pieces - 1].fetch_add(1, Ordering::Relaxed);
            }
        }
    }
    let total = JOBLIST_SEGMENTS.fetch_add(1, Ordering::Relaxed) + 1;
    if joblist_log_due(total) {
        joblist_log_line();
    }
}

/// A whole run recorded nothing because the per-piece pass is
/// unavailable, with the job list on: counted and said at once,
/// then on the segment cadence.
fn note_joblist_no_perpiece_pass(pieces: usize) {
    let runs = JOBLIST_NO_PERPIECE_RUNS.fetch_add(1, Ordering::Relaxed) + 1;
    JOBLIST_NO_PERPIECE_PIECES.fetch_add(pieces as u64, Ordering::Relaxed);
    if runs == 1 || runs.is_multiple_of(1000) {
        joblist_log_line();
    }
}

/// One grouped unit attempted (`CLANCY_DETILE_JOBLIST_GROUP`):
/// `Ok` recorded as one job list over `source_segments` maximal
/// segments, `Err(reason)` declined and fell back to those
/// segments (counted there, not here, beyond the reason).
fn note_joblist_group(
    source_segments: usize,
    pieces: usize,
    outcome: Result<(), JoblistFallback>,
) {
    JOBLIST_GROUP_ATTEMPTS.fetch_add(1, Ordering::Relaxed);
    match outcome {
        Ok(()) => {
            JOBLIST_GROUP_SUCCESS.fetch_add(1, Ordering::Relaxed);
            JOBLIST_GROUP_SOURCE_SEGMENTS.fetch_add(source_segments as u64, Ordering::Relaxed);
            JOBLIST_GROUP_MERGED_SEGMENTS
                .fetch_add(source_segments.saturating_sub(1) as u64, Ordering::Relaxed);
            JOBLIST_GROUP_PIECES.fetch_add(pieces as u64, Ordering::Relaxed);
        }
        Err(reason) => {
            JOBLIST_GROUP_FALLBACK_BY_REASON[reason.index()].fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The job-list shader in the pass's workgroup shape, as
/// [`detile_shader`] does for the per-piece shader.
fn joblist_shader(tile8: bool) -> std::borrow::Cow<'static, str> {
    joblist_shader_for(tile8, crate::perf_flags::detile_joblist_lds())
}

/// The job-list source for a workgroup shape and record path:
/// `lds` picks the groupshared record load, off is the current
/// shader exactly. Pure, so the selection is unit-tested.
fn joblist_shader_for(tile8: bool, lds: bool) -> std::borrow::Cow<'static, str> {
    let source = if lds { JOBLIST_SHADER_LDS } else { JOBLIST_SHADER };
    if tile8 {
        std::borrow::Cow::Owned(
            source.replace("[numthreads(64, 1, 1)]", "[numthreads(8, 8, 1)]"),
        )
    } else {
        std::borrow::Cow::Borrowed(source)
    }
}

fn joblist_pass() -> Option<&'static Pass> {
    JOBLIST_PASS
        .get_or_init(|| {
            let made = crate::host::host()
                .ok_or_else(windows::core::Error::empty)
                .and_then(|host| make_joblist_pass_for(&host.device));
            if let Err(e) = &made {
                tracing::warn!(
                    error = %e,
                    "GPU mip detile job list unavailable; recording per piece"
                );
            }
            made.ok()
        })
        .as_ref()
}

fn make_joblist_pass_for(device: &ID3D12Device) -> windows::core::Result<Pass> {
    let params = [
        crate::host::root_param_constants(0, 4),
        crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 0),
        crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_SRV, 1),
        crate::host::root_param_descriptor(D3D12_ROOT_PARAMETER_TYPE_UAV, 0),
    ];
    let root = crate::host::root_signature_from_params(device, &params)?;
    let tile8 = crate::perf_flags::detile_tile8();
    let shader = joblist_shader(tile8);
    if tile8 && !shader.contains("[numthreads(8, 8, 1)]") {
        return Err(windows::core::Error::empty());
    }
    // SAFETY: as `make_pass_for`: the descriptions and compiled
    // bytes live through their calls, and the root signature clone
    // in the desc is dropped by hand to balance its AddRef.
    unsafe {
        let code = crate::host::compile(&*shader, s!("main"), s!("cs_5_1"))?;
        let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::ManuallyDrop::new(Some(root.clone())),
            CS: D3D12_SHADER_BYTECODE {
                pShaderBytecode: code.as_ptr().cast(),
                BytecodeLength: code.len(),
            },
            ..Default::default()
        };
        let pipeline = device.CreateComputePipelineState(&desc);
        std::mem::ManuallyDrop::drop(&mut desc.pRootSignature);
        let pipeline = pipeline?;
        Ok(Pass { root, pipeline, tile8 })
    }
}

/// One planned job: its record and its workgroup count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct JobPlan {
    words: [u32; JOB_WORDS],
    groups: u32,
}

/// Plans one job at workgroup prefix `group_prefix`, or declines
/// where a shader `uint` address could overflow: the kernel adds
/// the arena offsets to the per-piece addresses, so the whole
/// source and footprint must fit below 2^32 inside their arenas
/// (the per-piece path binds the arena at the piece's offset and
/// needs no such bound). Declining records per piece.
fn plan_job(
    params: [u32; 26],
    raw_at: u64,
    source_bytes: u64,
    output_at: u64,
    output_bytes: u64,
    tile8: bool,
    group_prefix: u32,
) -> Option<JobPlan> {
    if raw_at.checked_add(source_bytes)? > u64::from(u32::MAX)
        || output_at.checked_add(output_bytes)? > u64::from(u32::MAX)
    {
        return None;
    }
    let (groups_x, groups_y) = dispatch_groups(params[0], params[1], tile8);
    let groups = groups_x.checked_mul(groups_y)?;
    group_prefix.checked_add(groups)?;
    let mut words = [0u32; JOB_WORDS];
    words[..26].copy_from_slice(&params);
    words[26] = u32::try_from(raw_at).ok()?;
    words[27] = u32::try_from(output_at).ok()?;
    words[28] = group_prefix;
    words[29] = groups_x;
    words[30] = groups_y;
    Some(JobPlan { words, groups })
}

/// Plans a whole segment: every piece's job in order and the total
/// workgroups. Any piece declining declines the segment, which
/// then records per piece exactly as before.
fn plan_jobs<'a>(
    pieces: impl IntoIterator<Item = &'a Prepared>,
    tile8: bool,
) -> Option<(Vec<JobPlan>, u32)> {
    let mut plans = Vec::new();
    let mut total = 0u32;
    for piece in pieces {
        let plan = plan_job(
            piece.params,
            piece.raw_at,
            piece.source_bytes,
            piece.output_at,
            piece.output_bytes,
            tile8,
            total,
        )?;
        total = total.checked_add(plan.groups)?;
        plans.push(plan);
    }
    if plans.is_empty() || total == 0 {
        return None;
    }
    Some((plans, total))
}

/// The job holding workgroup `group`, by the kernel's binary
/// search over group prefixes. The CPU mirror the tests check the
/// mapping with; the kernel does the same search on the GPU.
#[cfg(test)]
fn job_for_group(plans: &[JobPlan], group: u32) -> Option<usize> {
    if plans.is_empty() || group >= plans.last()?.words[28] + plans.last()?.groups {
        return None;
    }
    let (mut lo, mut hi) = (0usize, plans.len());
    while lo + 1 < hi {
        let mid = (lo + hi) / 2;
        if plans[mid].words[28] <= group {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    Some(lo)
}

/// The consecutive segments of a run sharing one (source, scratch)
/// arena pair, as index ranges: a job list binds one source and
/// one scratch buffer, so an arena rolling over mid-run starts a
/// new segment (and a new dispatch), never a wrong binding.
fn segment_bounds(keys: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut bounds = Vec::new();
    let mut start = 0;
    for at in 1..=keys.len() {
        if at == keys.len() || keys[at] != keys[start] {
            if start < at {
                bounds.push((start, at));
            }
            start = at;
        }
    }
    bounds
}

/// The units a run records as, as piece indices: ungrouped, the
/// maximal consecutive segments ([`segment_bounds`]); grouped
/// (`CLANCY_DETILE_JOBLIST_GROUP`), every piece sharing one
/// (source, scratch) arena pair in one unit however the pairs
/// interleave (A-B-A is one A unit and one B unit), units in
/// first-occurrence order and indices increasing inside a unit, so
/// each piece is in exactly one unit and a unit's pieces keep run
/// order. Arena pairs in a run are few, so the linear search is
/// cheaper than hashing the pair.
fn joblist_units(keys: &[(usize, usize)], group: bool) -> Vec<Vec<usize>> {
    if !group {
        return segment_bounds(keys)
            .into_iter()
            .map(|(start, end)| (start..end).collect())
            .collect();
    }
    let mut units: Vec<((usize, usize), Vec<usize>)> = Vec::new();
    for (at, &key) in keys.iter().enumerate() {
        match units.iter_mut().find(|(held, _)| *held == key) {
            Some((_, indices)) => indices.push(at),
            None => units.push((key, vec![at])),
        }
    }
    units.into_iter().map(|(_, indices)| indices).collect()
}

/// A unit's own maximal segments, as index slices: the runs of
/// consecutive indices inside it (inside one unit the arena pair
/// is constant, so index-consecutive is segment-consecutive). One
/// slice is an ordinary segment; more is a grouped unit, and these
/// are its fallback attempts, in run order.
fn unit_segments(unit: &[usize]) -> Vec<&[usize]> {
    let mut segments = Vec::new();
    let mut start = 0;
    for at in 1..=unit.len() {
        if at == unit.len() || unit[at] != unit[at - 1] + 1 {
            if start < at {
                segments.push(&unit[start..at]);
            }
            start = at;
        }
    }
    segments
}

/// The dispatch chunks of `total_groups` workgroups under
/// D3D12's per-axis limit, as (group offset, groups) pairs.
fn joblist_chunks(total_groups: u32) -> Vec<(u32, u32)> {
    let mut chunks = Vec::new();
    let mut offset = 0;
    while offset < total_groups {
        let count = (total_groups - offset).min(JOBLIST_MAX_GROUPS_X);
        chunks.push((offset, count));
        offset += count;
    }
    chunks
}

/// Records one job-list segment: the job table is already written
/// in upload memory at `table_at`, the segment's pieces share
/// `raw` and `output`, and their offsets inside both are in the
/// job records, so both bind at their base.
///
/// # Safety
/// As [`record_dispatch`], for every piece of the segment, with
/// the table and both arenas live until the GPU finishes.
unsafe fn record_joblist(
    list: &ID3D12GraphicsCommandList,
    pass: &Pass,
    raw: &ID3D12Resource,
    output: &ID3D12Resource,
    table: &ID3D12Resource,
    table_at: u64,
    jobs: usize,
    total_groups: u32,
) {
    // SAFETY: the caller's contract above.
    unsafe {
        set_state(pass, list);
        list.SetComputeRootShaderResourceView(1, raw.GetGPUVirtualAddress());
        list.SetComputeRootShaderResourceView(
            2,
            table.GetGPUVirtualAddress() + table_at,
        );
        list.SetComputeRootUnorderedAccessView(3, output.GetGPUVirtualAddress());
        for (offset, count) in joblist_chunks(total_groups) {
            let constants = [jobs as u32, offset, u32::from(pass.tile8), 0];
            list.SetComputeRoot32BitConstants(0, 4, constants.as_ptr().cast(), 0);
            list.Dispatch(count, 1, 1);
        }
    }
}

// SAFETY: caller supplies an open list and keeps prepared resources alive through execution.
unsafe fn record_with(pass: &Pass, list: &ID3D12GraphicsCommandList, prepared: &Prepared) {
    // SAFETY: the list is open, the resources live through the submission, and
    // prepare established row, source, and output bounds.
    unsafe {
        list.ResourceBarrier(&[crate::host::transition(
            &prepared.output,
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
        )]);
        dispatch_with(pass, list, prepared);
        list.ResourceBarrier(&[crate::host::transition(
            &prepared.output,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        )]);
    }
}

/// Why a mip stayed on the CPU detile (`CLANCY_DETILE_STATS` counts
/// these): the layout reasons of [`refusal`], then the attempt's own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refusal {
    MissingMip,
    Not2d,
    Depth,
    Thick,
    Samples,
    Block,
    ElementBytes,
    Linear,
    Xor,
    NotAddressable,
    Tail,
    Small,
    SmallPitch,
    NoPass,
    SourceTooBig,
    NoHost,
    Params,
    OutputTooBig,
    NoScratch,
    NoUpload,
}

impl Refusal {
    const ALL: [Refusal; 20] = [
        Refusal::MissingMip,
        Refusal::Not2d,
        Refusal::Depth,
        Refusal::Thick,
        Refusal::Samples,
        Refusal::Block,
        Refusal::ElementBytes,
        Refusal::Linear,
        Refusal::Xor,
        Refusal::NotAddressable,
        Refusal::Tail,
        Refusal::Small,
        Refusal::SmallPitch,
        Refusal::NoPass,
        Refusal::SourceTooBig,
        Refusal::NoHost,
        Refusal::Params,
        Refusal::OutputTooBig,
        Refusal::NoScratch,
        Refusal::NoUpload,
    ];

    fn label(self) -> &'static str {
        match self {
            Refusal::MissingMip => "missing-mip",
            Refusal::Not2d => "not-2d",
            Refusal::Depth => "depth",
            Refusal::Thick => "thick",
            Refusal::Samples => "samples",
            Refusal::Block => "block",
            Refusal::ElementBytes => "element-bytes",
            Refusal::Linear => "linear",
            Refusal::Xor => "xor",
            Refusal::NotAddressable => "not-addressable",
            Refusal::Tail => "tail",
            Refusal::Small => "small",
            Refusal::SmallPitch => "small-pitch",
            Refusal::NoPass => "no-pass",
            Refusal::SourceTooBig => "source-too-big",
            Refusal::NoHost => "no-host",
            Refusal::Params => "params",
            Refusal::OutputTooBig => "output-too-big",
            Refusal::NoScratch => "no-scratch",
            Refusal::NoUpload => "no-upload",
        }
    }
}

/// The refusal counters: attempts, prepared (with the source and
/// output bytes prepared, so the share of bytes reaching the GPU is
/// known and not only the share of attempts), and per reason a count
/// and the source bytes declined for it (a reason with many small
/// mips and one with few large ones ask for different widenings).
struct Stats {
    attempts: AtomicU64,
    prepared: AtomicU64,
    prepared_source_bytes: AtomicU64,
    prepared_output_bytes: AtomicU64,
    counts: [AtomicU64; Refusal::ALL.len()],
    bytes: [AtomicU64; Refusal::ALL.len()],
}

static STATS: Stats = Stats {
    attempts: AtomicU64::new(0),
    prepared: AtomicU64::new(0),
    prepared_source_bytes: AtomicU64::new(0),
    prepared_output_bytes: AtomicU64::new(0),
    counts: [const { AtomicU64::new(0) }; Refusal::ALL.len()],
    bytes: [const { AtomicU64::new(0) }; Refusal::ALL.len()],
};

/// Counts one attempt (`None`: prepared, with its source and output
/// bytes) and, every 1,000 attempts, says the running totals. No-op
/// without `CLANCY_DETILE_STATS`.
fn note(reason: Option<Refusal>, source_bytes: u64, output_bytes: u64) {
    if !crate::perf_flags::detile_stats() {
        return;
    }
    match reason {
        None => {
            STATS.prepared.fetch_add(1, Ordering::Relaxed);
            STATS
                .prepared_source_bytes
                .fetch_add(source_bytes, Ordering::Relaxed);
            STATS
                .prepared_output_bytes
                .fetch_add(output_bytes, Ordering::Relaxed);
        }
        Some(reason) => {
            let at = reason as usize;
            STATS.counts[at].fetch_add(1, Ordering::Relaxed);
            STATS.bytes[at].fetch_add(source_bytes, Ordering::Relaxed);
        }
    }
    let attempts = STATS.attempts.fetch_add(1, Ordering::Relaxed) + 1;
    if attempts.is_multiple_of(1_000) {
        let counts: Vec<u64> = STATS
            .counts
            .iter()
            .map(|c| c.load(Ordering::Relaxed))
            .collect();
        let bytes: Vec<u64> = STATS
            .bytes
            .iter()
            .map(|c| c.load(Ordering::Relaxed))
            .collect();
        tracing::info!(
            "{}",
            summary(
                attempts,
                STATS.prepared.load(Ordering::Relaxed),
                STATS.prepared_source_bytes.load(Ordering::Relaxed),
                STATS.prepared_output_bytes.load(Ordering::Relaxed),
                &counts,
                &bytes,
            )
        );
    }
}

/// The counters' log line: attempts, prepared, refused, then each
/// reason that refused anything, with its count and declined MiB,
/// then the prepared source/output MiB once anything prepared.
fn summary(
    attempts: u64,
    prepared: u64,
    prepared_source_bytes: u64,
    prepared_output_bytes: u64,
    counts: &[u64],
    bytes: &[u64],
) -> String {
    let mut line = format!(
        "gpu detile (CLANCY_DETILE_STATS): attempts {attempts}, prepared {prepared}, refused {}",
        attempts.saturating_sub(prepared)
    );
    for (reason, (&count, &bytes)) in Refusal::ALL.iter().zip(counts.iter().zip(bytes)) {
        if count > 0 {
            line.push_str(&format!(
                "; {} {count} ({:.2} MiB)",
                reason.label(),
                bytes as f64 / (1024.0 * 1024.0)
            ));
        }
    }
    for (at, label) in PRE_GATE_LABELS.iter().enumerate() {
        let count = PRE_GATE[at].load(Ordering::Relaxed);
        if count > 0 {
            line.push_str(&format!(
                "; pre-gate {label} {count} ({:.2} MiB)",
                PRE_GATE_BYTES[at].load(Ordering::Relaxed) as f64 / (1024.0 * 1024.0)
            ));
        }
    }
    if prepared_source_bytes > 0 || prepared_output_bytes > 0 {
        line.push_str(&format!(
            "; prepared-bytes source {:.2} MiB, output {:.2} MiB",
            prepared_source_bytes as f64 / (1024.0 * 1024.0),
            prepared_output_bytes as f64 / (1024.0 * 1024.0)
        ));
    }
    line
}

/// V4.22 pre-prepare gates (behind `CLANCY_DETILE_STATS`):
/// pieces that never reach `prepare`, by reason with bytes
/// -- loaded whole, cpu-read, hashes, footprint mismatch,
/// out of range. Closes GPU-vs-CPU coverage in bytes.
static PRE_GATE: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static PRE_GATE_BYTES: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
const PRE_GATE_LABELS: [&str; 5] =
    ["loaded", "cpu-read", "hashes", "footprint-mismatch", "out-of-range"];

pub(crate) fn note_pre_gate(reason: usize, bytes: u64) {
    if crate::perf_flags::detile_stats() && reason < 5 {
        PRE_GATE[reason].fetch_add(1, Ordering::Relaxed);
        PRE_GATE_BYTES[reason].fetch_add(bytes, Ordering::Relaxed);
    }
}

/// The small-mip floor in force now ([`min_bytes`] of the wide/small
/// flags): the aggregate a small-mip lot must reach
/// (`CLANCY_DETILE_BATCH_SMALL`).
pub(crate) fn floor_bytes() -> u64 {
    min_bytes(wide(), small())
}

/// A mip refused only by the small floor, with its element bytes:
/// the lot candidate of `CLANCY_DETILE_BATCH_SMALL` (V3 Sprint 1).
/// None where the mip is eligible already, missing, or refused for
/// any structural reason at a zero floor.
pub(crate) fn batch_small_bytes(layout: &Layout, mip: u32) -> Option<u64> {
    batch_small_bytes_at(layout, mip, wide(), floor_bytes())
}

fn batch_small_bytes_at(layout: &Layout, mip: u32, wide: bool, floor: u64) -> Option<u64> {
    if !matches!(
        refusal_floor(layout, mip, wide, floor),
        Some(Refusal::Small | Refusal::SmallPitch)
    ) {
        return None;
    }
    if refusal_floor(layout, mip, wide, 0).is_some() {
        return None;
    }
    let m = layout.mips.get(mip as usize)?;
    Some(u64::from(m.width) * u64::from(m.height) * u64::from(layout.desc.element_bytes))
}

/// Only layouts whose addresses the format library can calculate are eligible.
/// The caller retains the CPU detile path for every other layout.
pub(crate) fn supports(layout: &Layout, mip: u32) -> bool {
    refusal_floor(layout, mip, wide(), min_bytes(wide(), small())).is_none()
}

/// Why `supports` declines a mip, in its checks' order; none when the
/// mip is eligible. The same conditions, named for the counters.
/// Wide (`CLANCY_DETILE_WIDE`) widens two of them and no others: a 2D
/// array's mip is eligible (the dimension check above already kept
/// 3D out, `thick` still refuses, and the caller hands over one
/// slice's source with slice-0 parameters), and the small floor
/// drops from 64 KiB to 16 KiB. A tail mip is eligible in both
/// modes, subject to the same floors: its origin inside the tail
/// block is in the shader (`tail_x`/`tail_y`), and the checks above
/// have already kept out 3D, thick, linear and XOR layouts, so what
/// reaches the tail check is a 2D non-XOR tail. Only a tail the
/// shader cannot address still refuses.
fn refusal(layout: &Layout, mip: u32, wide: bool) -> Option<Refusal> {
    refusal_floor(layout, mip, wide, min_bytes(wide, false))
}

/// [`refusal`] at an explicit small-mip floor (`floor_bytes`, from
/// [`min_bytes`]): the wide+small floor is the only caller that
/// differs from the wide one.
fn refusal_floor(
    layout: &Layout,
    mip: u32,
    wide: bool,
    floor_bytes: u64,
) -> Option<Refusal> {
    let d = &layout.desc;
    let Some(m) = layout.mips.get(mip as usize) else {
        return Some(Refusal::MissingMip);
    };
    let reason = if d.dimension != Dimension::Tex2d {
        Refusal::Not2d
    } else if d.depth != 1 && !wide {
        Refusal::Depth
    } else if layout.thick {
        Refusal::Thick
    } else if d.samples != 1 {
        Refusal::Samples
    } else if d.block != 4 {
        Refusal::Block
    } else if !matches!(d.element_bytes, 8 | 16) {
        Refusal::ElementBytes
    } else if d.swizzle == Swizzle::LINEAR {
        Refusal::Linear
    } else if d.swizzle.xor() {
        Refusal::Xor
    } else if !layout.addressable() {
        Refusal::NotAddressable
    } else if m.tail.is_some_and(|t| {
        t.z != 0
            || t.x + m.width > layout.block[0]
            || t.y + m.height > layout.block[1]
            || t.x + m.width > 256
            || t.y + m.height > 256
    }) {
        // A tail outside the one block the shader addresses (or past
        // its eight pattern bits): no layout the format library makes
        // today, kept on the CPU if one ever appears.
        Refusal::Tail
    } else if u64::from(m.width) * u64::from(m.height) * u64::from(d.element_bytes) < floor_bytes {
        Refusal::Small
    } else if u64::from(m.pitch) * u64::from(m.rows) * u64::from(d.element_bytes) < floor_bytes {
        Refusal::SmallPitch
    } else {
        return None;
    };
    Some(reason)
}

#[cfg(test)]
mod tests {
    use super::*;
    use clancy_formats::texture::Desc;

    #[test]
    fn scratch_pool_bounds_bursts_and_reuses_only_retired_space() {
        let pool = Mutex::new(ScratchPool::new());
        let make = |size| pool.try_lock().ok().map(|_| size);
        let reserve = |size| output_buffer_in(&pool, size, NARROW_SCRATCH, make);
        let first = reserve(1).unwrap();
        let rest = reserve(SCRATCH_BYTES - 512).unwrap();
        assert_eq!(rest.1, 512);
        assert!(Arc::ptr_eq(&first.2, &rest.2));
        let second = reserve(SCRATCH_BYTES).unwrap();
        assert!(!Arc::ptr_eq(&first.2, &second.2));
        drop(first);
        assert!(reserve(512).is_none());
        drop(rest);
        let reused =
            output_buffer_in(&pool, 512, NARROW_SCRATCH, |_| panic!("should reuse")).unwrap();
        assert_eq!(reused.1, 0);
        assert!(!Arc::ptr_eq(&second.2, &reused.2));
        assert!(reserve(SCRATCH_BYTES + 1).is_none());
        assert!(reserve(u64::MAX).is_none());
    }

    #[test]
    fn scratch_pool_recovers_from_poison_discarding_pool_and_clearing_poison() {
        let pool = Mutex::new(ScratchPool::<u64>::new());
        // Retain one arena first, so the discard is observable.
        let kept = output_buffer_in(&pool, 512, NARROW_SCRATCH, Some).unwrap();
        // Poison the lock the way a panic under it would, leaving a
        // creating count no finished creation will ever decrement.
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let mut held = pool.lock().unwrap();
            held.creating = 7;
            panic!("poison the scratch pool");
        }));
        assert!(pool.is_poisoned());
        // The next reservation recovers instead of refusing forever:
        // the whole pool (arenas + creating) is discarded and the
        // poison flag is cleared, not just worked around.
        let made = output_buffer_in(&pool, 512, NARROW_SCRATCH, Some).unwrap();
        assert_eq!(made.1, 0);
        assert!(!Arc::ptr_eq(&kept.2, &made.2));
        assert!(!pool.is_poisoned(), "clear_poison must run on recovery");
        assert_eq!(lock_scratch(&pool).creating, 0);
        // And the fresh pool retains: a later reservation reuses the
        // arena made after recovery instead of discarding it again.
        drop(made);
        let reused =
            output_buffer_in(&pool, 512, NARROW_SCRATCH, |_| panic!("should reuse")).unwrap();
        assert_eq!(reused.1, 0);
        assert!(!pool.is_poisoned());
    }

    #[test]
    fn scratch_allocation_is_unlocked_and_failure_allows_retry() {
        let pool = Mutex::new(ScratchPool::<u64>::new());
        assert!(output_buffer_in(&pool, 512, NARROW_SCRATCH, |_| {
            assert!(output_buffer_in(&pool, 512, NARROW_SCRATCH, |_| {
                panic!("concurrent allocation")
            })
            .is_none());
            None
        })
        .is_none());
        assert!(output_buffer_in(&pool, 512, NARROW_SCRATCH, Some).is_some());
    }

    #[test]
    fn wide_scratch_pool_is_eight_16mib_arenas_created_concurrently() {
        // The shapes themselves: narrow is the pool as it always was.
        assert_eq!(scratch_config(false).arena_bytes, 8 * 1024 * 1024);
        assert_eq!(scratch_config(false).arenas, 2);
        assert_eq!(scratch_config(false).max_creating, 1);
        assert_eq!(scratch_config(true).arena_bytes, 16 * 1024 * 1024);
        assert_eq!(scratch_config(true).arenas, 8);
        assert_eq!(scratch_config(true).max_creating, 8);

        // Eight whole wide arenas can be in flight at once; the ninth
        // reservation falls back, and a retired arena is reused whole.
        let pool = Mutex::new(ScratchPool::<u64>::new());
        let reserve = |size| output_buffer_in(&pool, size, WIDE_SCRATCH, Some);
        let held: Vec<_> = (0..8)
            .map(|_| reserve(WIDE_SCRATCH_BYTES).unwrap())
            .collect();
        for (i, a) in held.iter().enumerate() {
            for b in &held[i + 1..] {
                assert!(!Arc::ptr_eq(&a.2, &b.2));
            }
            assert_eq!(a.1, 0);
        }
        assert!(reserve(512).is_none());
        assert!(reserve(WIDE_SCRATCH_BYTES + 1).is_none());
        drop(held);
        let reused = output_buffer_in(&pool, 512, WIDE_SCRATCH, |_| panic!("should reuse"))
            .unwrap();
        assert_eq!(reused.1, 0);

        // Creation is concurrent in wide mode: a caller arriving while
        // another arena is being made creates its own instead of
        // falling back (the narrow pool above refuses that caller).
        let pool = Mutex::new(ScratchPool::<u64>::new());
        let outer = output_buffer_in(&pool, 512, WIDE_SCRATCH, |size| {
            assert!(
                output_buffer_in(&pool, 512, WIDE_SCRATCH, Some).is_some(),
                "concurrent wide creation"
            );
            Some(size)
        });
        assert!(outer.is_some());
    }

    fn layout(
        swizzle: Swizzle,
        dimension: Dimension,
        width: u32,
        height: u32,
        depth: u32,
    ) -> Layout {
        layout_with(swizzle, dimension, width, height, depth, 16, 1)
    }

    fn layout_with(
        swizzle: Swizzle,
        dimension: Dimension,
        width: u32,
        height: u32,
        depth: u32,
        element_bytes: u32,
        mips: u32,
    ) -> Layout {
        Layout::new(&Desc {
            dimension,
            width,
            height,
            depth,
            mips,
            element_bytes,
            block: 4,
            samples: 1,
            swizzle,
        })
        .expect("valid test layout")
    }

    #[test]
    fn supports_only_addressable_large_2d_bc_mips() {
        use Dimension::{Tex2d, Tex3d};
        assert!(supports(&layout(Swizzle::SW_64KB_S, Tex2d, 512, 512, 1), 0));
        for (swizzle, dimension, width, depth, mip) in [
            (Swizzle::SW_64KB_S_X, Tex2d, 512, 1, 0),
            (Swizzle::LINEAR, Tex2d, 512, 1, 0),
            (Swizzle::SW_64KB_S, Tex3d, 512, 8, 0),
            (Swizzle::SW_64KB_S, Tex2d, 64, 1, 0),
            (Swizzle::SW_64KB_S, Tex2d, 512, 1, 1),
        ] {
            assert!(!supports(
                &layout(swizzle, dimension, width, width, depth),
                mip
            ));
        }
    }

    #[test]
    fn refusals_name_the_reason_supports_declines() {
        use Dimension::{Tex2d, Tex3d};
        // Eligible: no reason.
        assert_eq!(
            refusal(&layout(Swizzle::SW_64KB_S, Tex2d, 512, 512, 1), 0, false),
            None
        );
        for (swizzle, dimension, width, depth, mip, reason) in [
            (Swizzle::SW_64KB_S_X, Tex2d, 512, 1, 0, Refusal::Xor),
            (Swizzle::LINEAR, Tex2d, 512, 1, 0, Refusal::Linear),
            (Swizzle::SW_64KB_S, Tex3d, 512, 8, 0, Refusal::Not2d),
            (Swizzle::SW_64KB_S, Tex2d, 64, 1, 0, Refusal::Small),
        ] {
            assert_eq!(
                refusal(&layout(swizzle, dimension, width, width, depth), mip, false),
                Some(reason),
                "{reason:?}"
            );
        }
        // A mip the layout does not have.
        assert_eq!(
            refusal(&layout(Swizzle::SW_64KB_S, Tex2d, 512, 512, 1), 9, false),
            Some(Refusal::MissingMip)
        );
        // Every reason is listed once, in discriminant order (the
        // counters index by it), with its own label.
        for (i, reason) in Refusal::ALL.iter().enumerate() {
            assert_eq!(*reason as usize, i);
        }
        let labels: std::collections::HashSet<_> = Refusal::ALL.iter().map(|r| r.label()).collect();
        assert_eq!(labels.len(), Refusal::ALL.len());
    }

    #[test]
    fn wide_refusal_accepts_2d_arrays_and_16kib_mips_only() {
        use Dimension::{Tex2d, Tex3d};
        // A 2D array: depth refuses narrow, is eligible wide, and its
        // slice-0 addresses are the single-slice layout's (the shader
        // parameters are relative to slice 0).
        let array = layout(Swizzle::SW_64KB_S, Tex2d, 512, 512, 4);
        assert_eq!(refusal(&array, 0, false), Some(Refusal::Depth));
        assert_eq!(refusal(&array, 0, true), None);
        let single = layout(Swizzle::SW_64KB_S, Tex2d, 512, 512, 1);
        for (x, y) in [(0, 0), (1, 0), (0, 1), (37, 91), (127, 127)] {
            assert_eq!(
                array.offset(0, x, y, 0).unwrap(),
                single.offset(0, x, y, 0).unwrap(),
                "slice 0 ({x},{y})"
            );
        }
        // The floor: 128x128 texels at 16 B an element is 16 KiB of
        // elements, small narrow and eligible wide; half that is
        // small in both modes.
        let floor = layout(Swizzle::SW_64KB_S, Tex2d, 128, 128, 1);
        assert_eq!(refusal(&floor, 0, false), Some(Refusal::Small));
        assert_eq!(refusal(&floor, 0, true), None);
        let under = layout(Swizzle::SW_64KB_S, Tex2d, 64, 128, 1);
        assert_eq!(refusal(&under, 0, true), Some(Refusal::Small));
        // Nothing else widens: 3D and XOR still refuse wide. A tail
        // mip is eligible wide (the shader takes its origin); narrow
        // it is the small floor that refuses it, not the tail: the
        // first tail mip here is 32x32 elements at 16 B, 16 KiB.
        assert_eq!(
            refusal(&layout(Swizzle::SW_64KB_S, Tex3d, 512, 512, 8), 0, true),
            Some(Refusal::Not2d)
        );
        assert_eq!(
            refusal(&layout(Swizzle::SW_64KB_S_X, Tex2d, 512, 512, 1), 0, true),
            Some(Refusal::Xor)
        );
        let chained = layout_with(Swizzle::SW_64KB_S, Tex2d, 512, 512, 1, 16, 10);
        let tail_mip = (0..chained.desc.mips)
            .find(|&mip| chained.mips[mip as usize].tail.is_some())
            .expect("a tail mip in a full chain");
        assert_eq!(refusal(&chained, tail_mip, true), None);
        assert_eq!(refusal(&chained, tail_mip, false), Some(Refusal::Small));
    }

    #[test]
    fn small_floor_widens_wide_only_and_keeps_a_floor() {
        use Dimension::Tex2d;
        // The floors themselves: narrow 64 KiB, wide 16 KiB, wide+small
        // 4 KiB; small without wide changes nothing (inert, as documented).
        assert_eq!(min_bytes(false, false), 64 * 1024);
        assert_eq!(min_bytes(true, false), 16 * 1024);
        assert_eq!(min_bytes(true, true), 4 * 1024);
        assert_eq!(min_bytes(false, true), 64 * 1024);
        // 64x128 at 16 B an element is 8 KiB of elements: small wide,
        // eligible wide+small. Half again (32x64, 2 KiB) stays small
        // even wide+small: the floor drops, it does not vanish.
        let under = layout(Swizzle::SW_64KB_S, Tex2d, 64, 128, 1);
        assert_eq!(
            refusal_floor(&under, 0, true, min_bytes(true, false)),
            Some(Refusal::Small)
        );
        assert_eq!(refusal_floor(&under, 0, true, min_bytes(true, true)), None);
        let tiny = layout(Swizzle::SW_64KB_S, Tex2d, 32, 64, 1);
        assert_eq!(
            refusal_floor(&tiny, 0, true, min_bytes(true, true)),
            Some(Refusal::Small)
        );
        // Nothing else widens: XOR still refuses at the small floor.
        assert_eq!(
            refusal_floor(
                &layout(Swizzle::SW_64KB_S_X, Tex2d, 64, 128, 1),
                0,
                true,
                min_bytes(true, true)
            ),
            Some(Refusal::Xor)
        );
    }

    #[test]
    fn a_batch_small_candidate_is_refused_by_the_floor_alone() {
        use Dimension::Tex2d;
        // 64x128 at 16 B an element is 8 KiB of elements: small at the
        // narrow and wide floors, a lot candidate with those bytes.
        let small = layout(Swizzle::SW_64KB_S, Tex2d, 64, 128, 1);
        assert_eq!(batch_small_bytes_at(&small, 0, false, min_bytes(false, false)), Some(8 * 1024));
        assert_eq!(batch_small_bytes_at(&small, 0, true, min_bytes(true, false)), Some(8 * 1024));
        // At the wide+small floor it is eligible already, not a candidate.
        assert_eq!(batch_small_bytes_at(&small, 0, true, min_bytes(true, true)), None);
        // Eligible at the floor, structurally refused, and missing: none.
        let big = layout(Swizzle::SW_64KB_S, Tex2d, 512, 512, 1);
        assert_eq!(batch_small_bytes_at(&big, 0, false, min_bytes(false, false)), None);
        assert_eq!(batch_small_bytes_at(&big, 9, false, min_bytes(false, false)), None);
        let xor = layout(Swizzle::SW_64KB_S_X, Tex2d, 64, 128, 1);
        assert_eq!(batch_small_bytes_at(&xor, 0, false, min_bytes(false, false)), None);
    }

    #[test]
    fn batch_state_sets_once_a_run_and_never_for_an_empty_run() {
        // Off: the root signature and pipeline are set per dispatch, as
        // before. On: once for the whole run. An empty run sets nothing
        // either way, so a run with no destination leaves the list's
        // compute state exactly as it found it.
        assert_eq!(state_sets(false, 3), 3);
        assert_eq!(state_sets(true, 3), 1);
        assert_eq!(state_sets(true, 1), 1);
        assert_eq!(state_sets(false, 0), 0);
        assert_eq!(state_sets(true, 0), 0);
    }

    #[test]
    fn dispatch_groups_cover_the_mip_in_both_shapes() {
        // (width, height, 64x1 groups, 8x8 groups)
        for (width, height, wide, tile) in [
            (1, 1, (1, 1), (1, 1)),
            (8, 8, (1, 8), (1, 1)),
            (9, 7, (1, 7), (2, 1)),
            (64, 64, (1, 64), (8, 8)),
            (65, 1, (2, 1), (9, 1)),
            (1, 65, (1, 65), (1, 9)),
            (1024, 4, (16, 4), (128, 1)),
            (32, 1024, (1, 1024), (4, 128)),
        ] {
            assert_eq!(dispatch_groups(width, height, false), wide, "{width}x{height} 64x1");
            assert_eq!(dispatch_groups(width, height, true), tile, "{width}x{height} 8x8");
        }
        // Every size is covered, and by no group more than needed:
        // the shader's guard discards only the last group's excess.
        for width in [1, 7, 8, 9, 63, 64, 65, 255, 256, 1024] {
            for height in [1, 7, 8, 9, 63, 64, 65, 255, 256, 1024] {
                let (gx, gy) = dispatch_groups(width, height, true);
                assert!(gx * 8 >= width && (gx - 1) * 8 < width, "{width}x{height} tile x");
                assert!(gy * 8 >= height && (gy - 1) * 8 < height, "{width}x{height} tile y");
                let (gx, gy) = dispatch_groups(width, height, false);
                assert!(gx * 64 >= width && (gx - 1) * 64 < width, "{width}x{height} wide x");
                assert_eq!(gy, height, "{width}x{height} wide y");
            }
        }
    }

    #[test]
    fn the_tile8_shader_is_the_same_source_with_an_8x8_shape() {
        assert!(detile_shader(false).contains("[numthreads(64, 1, 1)]"));
        let tile = detile_shader(true);
        assert!(tile.contains("[numthreads(8, 8, 1)]"));
        assert!(!tile.contains("[numthreads(64, 1, 1)]"));
        // Nothing else moved: putting the shape back gives the
        // shader as it was, byte for byte.
        assert_eq!(
            tile.replace("[numthreads(8, 8, 1)]", "[numthreads(64, 1, 1)]"),
            SHADER
        );
    }

    #[test]
    fn the_summary_says_attempts_prepared_and_each_reason() {
        let mut counts = [0u64; Refusal::ALL.len()];
        let mut bytes = [0u64; Refusal::ALL.len()];
        counts[Refusal::Small as usize] = 30;
        bytes[Refusal::Small as usize] = 3 * 1024 * 1024;
        counts[Refusal::NoScratch as usize] = 2;
        bytes[Refusal::NoScratch as usize] = 512 * 1024;
        assert_eq!(
            summary(
                1000,
                968,
                100 * 1024 * 1024,
                90 * 1024 * 1024,
                &counts,
                &bytes
            ),
            "gpu detile (CLANCY_DETILE_STATS): attempts 1000, prepared 968, \
             refused 32; small 30 (3.00 MiB); no-scratch 2 (0.50 MiB); \
             prepared-bytes source 100.00 MiB, output 90.00 MiB"
        );
        assert_eq!(
            summary(
                0,
                0,
                0,
                0,
                &[0; Refusal::ALL.len()],
                &[0; Refusal::ALL.len()]
            ),
            "gpu detile (CLANCY_DETILE_STATS): attempts 0, prepared 0, refused 0"
        );
    }

    #[test]
    fn prepare_falls_back_without_touching_a_device_for_ineligible_mips() {
        // LINEAR and XOR-swizzled layouts are CPU-detiled: prepare must
        // decline before it needs a pass, a scratch buffer or an upload.
        for swizzle in [Swizzle::LINEAR, Swizzle::SW_64KB_S_X] {
            let layout = layout(swizzle, Dimension::Tex2d, 512, 512, 1);
            let source = vec![0u8; 1024];
            let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
            assert!(prepare(&layout, 0, &source, footprint, 1024).is_none());
        }
        // A mip the layout does not have declines the same way.
        let layout = layout(Swizzle::SW_64KB_S, Dimension::Tex2d, 512, 512, 1);
        let source = vec![0u8; 1024];
        let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        assert!(prepare(&layout, 9, &source, footprint, 1024).is_none());
    }

    #[test]
    fn shader_addresses_match_layout_across_swizzles_and_mips() {
        for swizzle in [
            Swizzle::SW_256B_S,
            Swizzle::SW_256B_D,
            Swizzle::SW_4KB_S,
            Swizzle::SW_4KB_D,
            Swizzle::SW_64KB_S,
            Swizzle::SW_64KB_D,
        ] {
            for bpe in [8, 16] {
                let layout = layout_with(swizzle, Dimension::Tex2d, 2048, 1536, 1, bpe, 4);
                for mip in 0..layout.desc.mips {
                    if !supports(&layout, mip) {
                        continue;
                    }
                    let m = &layout.mips[mip as usize];
                    let p = parameters(&layout, mip, 0).expect("shader parameters");
                    let base = layout.offset(mip, 0, 0, 0).expect("base");
                    for y in 0..m.height {
                        for x in 0..m.width {
                            let mut offset = ((y >> p[5]) * p[6] + (x >> p[4])) * p[7];
                            for bit in 0..8 {
                                if x & (1 << bit) != 0 {
                                    offset |= p[8 + bit]
                                }
                                if y & (1 << bit) != 0 {
                                    offset |= p[16 + bit]
                                }
                            }
                            assert_eq!(
                                u64::from(offset),
                                layout.offset(mip, x, y, 0).unwrap() - base,
                                "swizzle {:?} {bpe}B mip {mip} ({x},{y})",
                                swizzle
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn tail_shader_addresses_match_layout() {
        for swizzle in [
            Swizzle::SW_4KB_S,
            Swizzle::SW_4KB_D,
            Swizzle::SW_64KB_S,
            Swizzle::SW_64KB_D,
        ] {
            for bpe in [8, 16] {
                let layout = layout_with(swizzle, Dimension::Tex2d, 512, 512, 1, bpe, 10);
                assert!(
                    layout.mips.iter().any(|m| m.tail.is_some()),
                    "a tail in the chain: swizzle {:?} {bpe}B",
                    swizzle
                );
                for mip in 0..layout.desc.mips {
                    let m = &layout.mips[mip as usize];
                    let Some(tail) = m.tail else { continue };
                    let p = parameters(&layout, mip, 0).expect("shader parameters");
                    assert_eq!((p[24], p[25]), (tail.x, tail.y), "tail origin, mip {mip}");
                    for y in 0..m.height {
                        for x in 0..m.width {
                            let (sx, sy) = (x + p[24], y + p[25]);
                            let mut offset = ((sy >> p[5]) * p[6] + (sx >> p[4])) * p[7];
                            for bit in 0..8 {
                                if sx & (1 << bit) != 0 {
                                    offset |= p[8 + bit]
                                }
                                if sy & (1 << bit) != 0 {
                                    offset |= p[16 + bit]
                                }
                            }
                            assert_eq!(
                                u64::from(offset),
                                layout.offset(mip, x, y, 0).unwrap(),
                                "swizzle {:?} {bpe}B tail mip {mip} ({x},{y})",
                                swizzle
                            );
                        }
                    }
                }
            }
        }
    }


    /// A job plan built the way `record_dispatches` builds one,
    /// from a layout's parameters at nonzero arena offsets.
    fn planned_job(
        layout: &Layout,
        mip: u32,
        row_pitch: u32,
        raw_at: u64,
        output_at: u64,
        tile8: bool,
        group_prefix: u32,
    ) -> JobPlan {
        let params = parameters(layout, mip, row_pitch).expect("parameters");
        plan_job(
            params,
            raw_at,
            layout.size,
            output_at,
            u64::from(row_pitch) * u64::from(layout.mips[mip as usize].height),
            tile8,
            group_prefix,
        )
        .expect("job plans")
    }

    #[test]
    fn joblist_addressing_matches_layout_for_every_element_and_format() {
        // bpe 8 is BC1/BC4, bpe 16 is BC3/BC5/BC6H/BC7: the detile
        // is a permutation of elements, so the element size is the
        // whole format dependence, in the job list as per piece.
        for tile8 in [false, true] {
            for swizzle in [
                Swizzle::SW_256B_S,
                Swizzle::SW_256B_D,
                Swizzle::SW_4KB_S,
                Swizzle::SW_4KB_D,
                Swizzle::SW_64KB_S,
                Swizzle::SW_64KB_D,
            ] {
                for bpe in [8, 16] {
                    let layout =
                        layout_with(swizzle, Dimension::Tex2d, 512, 512, 1, bpe, 10);
                    // One job list mixing this layout's eligible
                    // mip chain, tail included, at staggered
                    // offsets. A mip refused for a structural
                    // reason (not the size floor) never reaches
                    // the shader, per piece or job list, so it is
                    // not planned here either.
                    let mut plans = Vec::new();
                    let mut planned_mips = Vec::new();
                    let mut total = 0;
                    for mip in 0..layout.desc.mips {
                        if refusal_floor(&layout, mip, true, 0).is_some() {
                            continue;
                        }
                        planned_mips.push(mip);
                        let m = &layout.mips[mip as usize];
                        let row_pitch =
                            (m.width * bpe).next_multiple_of(256);
                        let plan = planned_job(
                            &layout,
                            mip,
                            row_pitch,
                            4096 + u64::from(mip) * 65_536,
                            512 + u64::from(mip) * 131_072,
                            tile8,
                            total,
                        );
                        total += plan.groups;
                        plans.push(plan);
                    }
                    assert!(!plans.is_empty(), "an eligible mip: {:?} {bpe}B", swizzle);
                    for (&mip, plan) in planned_mips.iter().zip(&plans) {
                        let m = &layout.mips[mip as usize];
                        let w = &plan.words;
                        let base = if m.tail.is_some() {
                            0
                        } else {
                            layout.offset(mip, 0, 0, 0).expect("base")
                        };
                        for y in 0..m.height {
                            for x in 0..m.width {
                                // The workgroup and thread the
                                // kernel assigns this element to,
                                // and the job its search finds.
                                let (gx, gy) = if tile8 {
                                    (x / 8, y / 8)
                                } else {
                                    (x / 64, y)
                                };
                                let group = w[28] + gy * w[29] + gx;
                                assert_eq!(
                                    job_for_group(&plans, group).map(|j| planned_mips[j]),
                                    Some(mip),
                                    "group {group} job, mip {mip} tile8 {tile8}"
                                );
                                let local = group - w[28];
                                let (lgx, lgy) = (local % w[29], local / w[29]);
                                let (kx, ky) = if tile8 {
                                    (lgx * 8 + x % 8, lgy * 8 + y % 8)
                                } else {
                                    (lgx * 64 + x % 64, lgy)
                                };
                                assert_eq!((kx, ky), (x, y));
                                // The kernel's source address from
                                // the job record alone.
                                let (sx, sy) = (x + w[24], y + w[25]);
                                let mut src =
                                    (((sy >> w[5]) * w[6]) + (sx >> w[4])) * w[7];
                                for bit in 0..8 {
                                    if sx & (1 << bit) != 0 {
                                        src |= w[8 + bit];
                                    }
                                    if sy & (1 << bit) != 0 {
                                        src |= w[16 + bit];
                                    }
                                }
                                src += w[26];
                                assert_eq!(
                                    u64::from(src),
                                    u64::from(w[26])
                                        + layout.offset(mip, x, y, 0).unwrap()
                                        - base,
                                    "swizzle {:?} {bpe}B mip {mip} ({x},{y}) tile8 {tile8}",
                                    swizzle
                                );
                                assert_eq!(
                                    w[27] + y * w[2] + x * w[3],
                                    w[27] + y * w[2] + x * bpe,
                                    "destination, mip {mip} ({x},{y})"
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn joblist_segments_chunks_and_overflow_decline_to_per_piece() {
        // Arena rolls split segments; equal neighbours merge.
        assert_eq!(
            segment_bounds(&[(1, 9), (1, 9), (2, 9), (2, 8), (2, 8), (1, 9)]),
            vec![(0, 2), (2, 3), (3, 5), (5, 6)]
        );
        assert!(segment_bounds(&[]).is_empty());
        // Dispatch chunks respect the per-axis limit and cover all.
        assert_eq!(joblist_chunks(0), Vec::new());
        assert_eq!(joblist_chunks(1), vec![(0, 1)]);
        assert_eq!(
            joblist_chunks(65_535 + 65_535 + 7),
            vec![(0, 65_535), (65_535, 65_535), (131_070, 7)]
        );
        // A job whose arena offsets would overflow a shader uint
        // declines, so its segment records per piece.
        let layout = layout_with(Swizzle::SW_64KB_S, Dimension::Tex2d, 512, 512, 1, 16, 1);
        let params = parameters(&layout, 0, 8192).expect("parameters");
        assert!(plan_job(params, u64::from(u32::MAX) - 8, 16, 0, 16, false, 0).is_none());
        assert!(plan_job(params, 0, 16, u64::from(u32::MAX) - 8, 16, false, 0).is_none());
        assert!(plan_job(params, 4096, 16, 512, 16, false, 0).is_some());
        // The shader is the same source in both workgroup shapes.
        assert!(joblist_shader(false).contains("[numthreads(64, 1, 1)]"));
        assert!(joblist_shader(true).contains("[numthreads(8, 8, 1)]"));
    }

    #[test]
    fn joblist_fallback_reasons_and_log_cadence() {
        // Every reason has its own counter slot, in log order.
        let reasons = [
            JoblistFallback::TooSmall,
            JoblistFallback::NoPass,
            JoblistFallback::PlanDeclined,
            JoblistFallback::NoTable,
        ];
        for (i, reason) in reasons.iter().enumerate() {
            assert_eq!(reason.index(), i);
        }
        // The first segment logs (a fully-falling-back run is not
        // silent), then every 1,000 processed, success or not.
        assert!(joblist_log_due(1));
        assert!(!joblist_log_due(2));
        assert!(!joblist_log_due(999));
        assert!(joblist_log_due(1000));
        assert!(!joblist_log_due(1001));
        assert!(joblist_log_due(2000));
        assert!(!joblist_log_due(0));
        // The small-segment cell lowers the floor to 2, never 1.
        assert_eq!(joblist_min(false), 4);
        assert_eq!(joblist_min(true), 2);
        // LDS record path: source selection is exact, both shapes.
        assert!(joblist_shader_for(false, false).contains("[numthreads(64, 1, 1)]"));
        assert!(!joblist_shader_for(false, false).contains("groupshared"));
        assert!(joblist_shader_for(true, false).contains("[numthreads(8, 8, 1)]"));
        assert!(joblist_shader_for(false, true).contains("groupshared uint job[32]"));
        assert!(joblist_shader_for(true, true).contains("[numthreads(8, 8, 1)]"));
        assert!(joblist_shader_for(true, true).contains("GroupMemoryBarrierWithGroupSync"));
    }

    #[test]
    fn joblist_group_units_merge_nonconsecutive_same_arena() {
        // A-B-A-C-B-A: ungrouped, six maximal segments (the old
        // units, index for index); grouped, one unit per arena
        // pair in first-occurrence order, indices increasing, each
        // piece in exactly one unit.
        let keys = [(1, 9), (2, 9), (1, 9), (3, 9), (2, 9), (1, 9)];
        assert_eq!(
            joblist_units(&keys, false),
            vec![vec![0], vec![1], vec![2], vec![3], vec![4], vec![5]]
        );
        let units = joblist_units(&keys, true);
        assert_eq!(units, vec![vec![0, 2, 5], vec![1, 4], vec![3]]);
        let mut seen: Vec<usize> = units.iter().flatten().copied().collect();
        seen.sort_unstable();
        assert_eq!(seen, (0..keys.len()).collect::<Vec<_>>());
        // Same source, different scratch (or the reverse) is a
        // different pair and never merges: the job list binds one
        // of each.
        assert_eq!(
            joblist_units(&[(1, 9), (1, 8), (1, 9), (2, 9)], true),
            vec![vec![0, 2], vec![1], vec![3]]
        );
        assert!(joblist_units(&[], true).is_empty());
        assert!(joblist_units(&[], false).is_empty());
        // A unit's fallback segments are its consecutive runs, in
        // run order; a plain segment is its own only fallback.
        assert_eq!(
            unit_segments(&[0, 1, 4, 5, 6, 9]),
            vec![&[0, 1][..], &[4, 5, 6][..], &[9][..]]
        );
        assert_eq!(unit_segments(&[3, 4, 5]), vec![&[3, 4, 5][..]]);
        assert!(unit_segments(&[]).is_empty());
        // Two too-small A segments around a B segment reach the
        // floor only grouped -- the capture grouping exists for.
        let keys = [(1, 9), (1, 9), (2, 9), (2, 9), (2, 9), (2, 9), (1, 9), (1, 9)];
        let units = joblist_units(&keys, true);
        assert_eq!(units, vec![vec![0, 1, 6, 7], vec![2, 3, 4, 5]]);
        assert!(units.iter().all(|unit| unit.len() >= JOBLIST_MIN_JOBS));
        assert!(
            segment_bounds(&keys)
                .iter()
                .filter(|(start, end)| end - start < JOBLIST_MIN_JOBS)
                .count()
                == 2
        );
    }

    #[test]
    fn joblist_grouped_order_keeps_every_job_record() {
        // Grouping only reorders jobs in the table: each piece's
        // record is identical grouped or segmented except its
        // group prefix, and the prefixes still partition the total
        // workgroups, so the kernel's search finds the same piece
        // for every workgroup and writes the same bytes (the
        // addressing itself is proven per element above).
        let layout = layout_with(Swizzle::SW_64KB_S, Dimension::Tex2d, 512, 512, 1, 16, 1);
        let row_pitch = (512 * 16u32).next_multiple_of(256);
        // Pieces 0,2,4 share arena A and 1,3 arena B in run order;
        // grouped A records as [0, 2, 4] in one table.
        let offsets = [
            (4096u64, 512u64),
            (8192, 1024),
            (65_536, 131_072),
            (4096, 512),
            (131_072, 262_144),
        ];
        let mut segmented = Vec::new();
        let mut total = 0;
        for &(raw_at, output_at) in &offsets {
            let plan = planned_job(&layout, 0, row_pitch, raw_at, output_at, false, total);
            total += plan.groups;
            segmented.push(plan);
        }
        let grouped_order = [0usize, 2, 4];
        let mut grouped = Vec::new();
        let mut grouped_total = 0;
        for &piece in &grouped_order {
            let (raw_at, output_at) = offsets[piece];
            let plan = planned_job(&layout, 0, row_pitch, raw_at, output_at, false, grouped_total);
            grouped_total += plan.groups;
            grouped.push(plan);
        }
        for (plan, &piece) in grouped.iter().zip(&grouped_order) {
            assert_eq!(plan.groups, segmented[piece].groups);
            assert_eq!(plan.words[..28], segmented[piece].words[..28]);
            assert_eq!(plan.words[29..], segmented[piece].words[29..]);
        }
        assert_eq!(
            grouped_total,
            grouped_order.iter().map(|&piece| segmented[piece].groups).sum::<u32>()
        );
        for group in 0..grouped_total {
            let job = job_for_group(&grouped, group).expect("job for group");
            let prefix = grouped[job].words[28];
            assert!(prefix <= group && group < prefix + grouped[job].groups);
        }
        assert_eq!(job_for_group(&grouped, grouped_total), None);
    }

    #[test]
    fn joblist_cpu_model_writes_the_cpu_detile_bytes() {
        // The kernel mirrored on the CPU over one shared source and
        // scratch arena: four jobs mixing element sizes and
        // swizzles, guard bytes between segments untouched, each
        // footprint byte-identical to the CPU detile.
        let specs = [
            (Swizzle::SW_64KB_S, 2048, 2048, 8),  // BC1/BC4 element
            (Swizzle::SW_64KB_D, 1024, 2048, 16), // BC3/BC5/BC6H/BC7
            (Swizzle::SW_4KB_S, 512, 512, 16),
            (Swizzle::SW_256B_S, 2048, 512, 8),
        ];
        let mut source_arena = vec![0xABu8; 16 << 20];
        let mut output_arena = vec![0xCDu8; 16 << 20];
        let mut plans = Vec::new();
        let mut expected = Vec::new();
        let (mut raw_at, mut output_at, mut total) = (16u64, 512u64, 0u32);
        for (i, (swizzle, width, height, bpe)) in specs.into_iter().enumerate() {
            let layout = layout_with(swizzle, Dimension::Tex2d, width, height, 1, bpe, 1);
            assert_eq!(
                refusal_floor(&layout, 0, true, 0),
                None,
                "spec {i} is GPU-eligible modulo the floor"
            );
            let m = &layout.mips[0];
            let row_pitch = (m.width * bpe).next_multiple_of(256);
            let mut tiled = vec![0u8; layout.size as usize];
            let mut seed = 0x1234_5678u32 ^ (i as u32).wrapping_mul(0x9e37_79b9);
            for byte in &mut tiled {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                *byte = seed as u8;
            }
            source_arena[raw_at as usize..raw_at as usize + tiled.len()]
                .copy_from_slice(&tiled);
            let row_bytes = (m.width * bpe) as usize;
            let mut want = vec![0u8; row_bytes * m.height as usize];
            layout
                .detile(&tiled, 0, 0, &mut want, row_bytes, 0)
                .expect("CPU detile");
            expected.push((output_at, row_pitch, row_bytes, m.height, want));
            let plan = planned_job(&layout, 0, row_pitch, raw_at, output_at, false, total);
            total += plan.groups;
            plans.push(plan);
            raw_at += (tiled.len() as u64).next_multiple_of(16) + 16;
            output_at += (u64::from(row_pitch) * u64::from(m.height))
                .next_multiple_of(512)
                + 512;
        }
        // Every workgroup and thread, as the kernel runs them.
        for group in 0..total {
            let job = job_for_group(&plans, group).expect("job for group");
            let w = &plans[job].words;
            let local = group - w[28];
            let (gx, gy) = (local % w[29], local / w[29]);
            for tid in 0..64u32 {
                let (x, y) = (gx * 64 + tid, gy);
                if x >= w[0] || y >= w[1] {
                    continue;
                }
                let (sx, sy) = (x + w[24], y + w[25]);
                let mut src = (((sy >> w[5]) * w[6]) + (sx >> w[4])) * w[7];
                for bit in 0..8 {
                    if sx & (1 << bit) != 0 {
                        src |= w[8 + bit];
                    }
                    if sy & (1 << bit) != 0 {
                        src |= w[16 + bit];
                    }
                }
                let dst = (w[27] + y * w[2] + x * w[3]) as usize;
                let src = (src + w[26]) as usize;
                output_arena[dst..dst + w[3] as usize]
                    .copy_from_slice(&source_arena[src..src + w[3] as usize]);
            }
        }
        for (at, row_pitch, row_bytes, rows, want) in expected {
            for row in 0..rows as usize {
                let start = at as usize + row * row_pitch as usize;
                assert_eq!(
                    &output_arena[start..start + row_bytes],
                    &want[row * row_bytes..(row + 1) * row_bytes],
                    "footprint row {row} at {at}"
                );
            }
        }
        assert_eq!(output_arena[0], 0xCD, "guard before first segment");
        assert_eq!(source_arena[0], 0xAB, "source arena untouched");
    }

    #[test]
    #[ignore = "synthetic CPU bench; run explicitly with --ignored --nocapture"]
    fn joblist_plan_bench() {
        // Recording-side cost the job list adds (planning and the
        // table copy) against the per-piece recording it replaces
        // (26 constants and two views a piece, not measurable
        // without a command list): plan cost per job at segment
        // sizes a drain run makes.
        let layout = layout_with(Swizzle::SW_64KB_S, Dimension::Tex2d, 256, 256, 1, 16, 1);
        let params = parameters(&layout, 0, 4096).expect("parameters");
        for jobs in [1usize, 4, 16, 64, 256] {
            let rounds = 20_000 / jobs.max(1);
            let began = std::time::Instant::now();
            let mut sink = 0u32;
            for _ in 0..rounds {
                let mut total = 0u32;
                let mut table = Vec::with_capacity(jobs);
                for i in 0..jobs {
                    let plan = plan_job(
                        params,
                        4096 + (i as u64) * 65_536,
                        65_536,
                        512 + (i as u64) * 131_072,
                        131_072,
                        false,
                        total,
                    )
                    .expect("plan");
                    total += plan.groups;
                    table.push(plan);
                }
                sink = sink.wrapping_add(total + table.len() as u32);
            }
            let ns = began.elapsed().as_nanos() as f64 / (rounds * jobs) as f64;
            println!("joblist plan: {jobs} jobs/segment, {ns:.1} ns/job (sink {sink})");
        }
    }

    #[test]
    #[ignore = "requires a D3D12 device"]
    fn gpu_matches_cpu_detile_byte_for_byte() {
        use windows::core::Interface;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Dxgi::Common::{
            DXGI_FORMAT_BC1_UNORM, DXGI_FORMAT_BC3_UNORM, DXGI_FORMAT_BC4_UNORM,
            DXGI_FORMAT_BC5_UNORM, DXGI_FORMAT_BC6H_UF16, DXGI_FORMAT_BC7_UNORM, DXGI_SAMPLE_DESC,
        };
        use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};

        // SAFETY: the device, queue, buffers and list live until the fence completes.
        unsafe {
            let mut debug = None;
            D3D12GetDebugInterface(&mut debug).expect("D3D12 debug layer");
            let debug: ID3D12Debug = debug.expect("D3D12 debug layer");
            debug.EnableDebugLayer();
            let mut device = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device).expect("D3D12 device");
            let device: ID3D12Device = device.expect("D3D12 device");
            let messages: ID3D12InfoQueue = device.cast().expect("debug messages");
            messages.ClearStoredMessages();
            let pass = make_pass_for(&device).expect("detile shader");
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    ..Default::default()
                })
                .expect("queue");

            fn resource(
                device: &ID3D12Device,
                heap_type: D3D12_HEAP_TYPE,
                desc: &D3D12_RESOURCE_DESC,
                state: D3D12_RESOURCE_STATES,
            ) -> ID3D12Resource {
                let heap = D3D12_HEAP_PROPERTIES {
                    Type: heap_type,
                    ..Default::default()
                };
                let mut out = None;
                // SAFETY: heap and resource descriptions are valid and out holds the returned COM pointer.
                unsafe {
                    device.CreateCommittedResource(
                        &heap,
                        D3D12_HEAP_FLAG_NONE,
                        desc,
                        state,
                        None,
                        &mut out,
                    )
                }
                .expect("resource");
                out.expect("created resource")
            }

            fn buffer(
                device: &ID3D12Device,
                heap_type: D3D12_HEAP_TYPE,
                size: u64,
                flags: D3D12_RESOURCE_FLAGS,
                state: D3D12_RESOURCE_STATES,
            ) -> ID3D12Resource {
                let desc = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: size,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    Flags: flags,
                    ..Default::default()
                };
                resource(device, heap_type, &desc, state)
            }

            fn copy_location(
                resource: &ID3D12Resource,
                footprint: Option<D3D12_PLACED_SUBRESOURCE_FOOTPRINT>,
            ) -> D3D12_TEXTURE_COPY_LOCATION {
                let (kind, location) = match footprint {
                    Some(footprint) => (
                        D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                        D3D12_TEXTURE_COPY_LOCATION_0 {
                            PlacedFootprint: footprint,
                        },
                    ),
                    None => (
                        D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                        D3D12_TEXTURE_COPY_LOCATION_0 {
                            SubresourceIndex: 0,
                        },
                    ),
                };
                D3D12_TEXTURE_COPY_LOCATION {
                    // SAFETY: the union borrows this live COM resource through command recording.
                    pResource: unsafe { std::mem::transmute_copy(resource) },
                    Type: kind,
                    Anonymous: location,
                }
            }

            for (width, height, bpe, swizzle, format, mip, mips) in [
                (512, 512, 8, Swizzle::SW_256B_S, DXGI_FORMAT_BC1_UNORM, 0, 1),
                (512, 512, 16, Swizzle::SW_256B_D, DXGI_FORMAT_BC3_UNORM, 0, 1),
                (512, 512, 8, Swizzle::SW_64KB_S, DXGI_FORMAT_BC4_UNORM, 0, 1),
                (512, 512, 16, Swizzle::SW_64KB_S, DXGI_FORMAT_BC5_UNORM, 0, 1),
                (1024, 1024, 8, Swizzle::SW_64KB_D, DXGI_FORMAT_BC1_UNORM, 0, 1),
                (1024, 1024, 16, Swizzle::SW_64KB_S, DXGI_FORMAT_BC7_UNORM, 0, 1),
                (384, 256, 16, Swizzle::SW_4KB_S, DXGI_FORMAT_BC6H_UF16, 0, 1),
                (512, 512, 8, Swizzle::SW_4KB_D, DXGI_FORMAT_BC4_UNORM, 0, 1),
                // A tail mip (mip 2 of the chain, in the tail block at
                // the slice's start, which the raw buffer holds whole).
                (512, 512, 16, Swizzle::SW_64KB_S, DXGI_FORMAT_BC7_UNORM, 2, 10),
            ] {
                let layout = layout_with(swizzle, Dimension::Tex2d, width, height, 1, bpe, mips);
                assert_eq!(refusal(&layout, mip, true), None);
                let m = &layout.mips[mip as usize];
                let row_bytes = m.width as usize * bpe as usize;
                let row_pitch = row_bytes.next_multiple_of(256);
                let output_bytes = row_pitch * m.height as usize;
                let texture_desc = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: (width >> mip) as u64,
                    Height: height >> mip,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
                    ..Default::default()
                };
                let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
                device.GetCopyableFootprints(
                    &texture_desc,
                    0,
                    1,
                    0,
                    Some(&mut footprint),
                    None,
                    None,
                    None,
                );
                assert_eq!(footprint.Footprint.RowPitch as usize, row_pitch);
                let texture = resource(
                    &device,
                    D3D12_HEAP_TYPE_DEFAULT,
                    &texture_desc,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                );
                let raw = buffer(
                    &device,
                    D3D12_HEAP_TYPE_UPLOAD,
                    layout.size,
                    D3D12_RESOURCE_FLAG_NONE,
                    D3D12_RESOURCE_STATE_GENERIC_READ,
                );
                let make_output = |size| {
                    Some(buffer(
                        &device,
                        D3D12_HEAP_TYPE_DEFAULT,
                        size,
                        D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
                        D3D12_RESOURCE_STATE_COMMON,
                    ))
                };
                let _dummy = output_buffer(512, NARROW_SCRATCH, make_output)
                    .expect("scratch reservation");
                let (output, output_at, scratch) =
                    output_buffer(output_bytes as u64, NARROW_SCRATCH, make_output)
                        .expect("scratch output");
                assert_ne!(output_at, 0, "test a nonzero scratch offset");
                assert!(Arc::ptr_eq(&_dummy.2, &scratch));
                let readback = buffer(
                    &device,
                    D3D12_HEAP_TYPE_READBACK,
                    output_bytes as u64,
                    D3D12_RESOURCE_FLAG_NONE,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                );
                let mut tiled = vec![0u8; layout.size as usize];
                let mut seed = 0x9e37_79b9u32;
                for byte in &mut tiled {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    *byte = seed as u8;
                }
                let mut ptr = std::ptr::null_mut();
                raw.Map(0, None, Some(&mut ptr)).expect("map upload");
                std::ptr::copy_nonoverlapping(tiled.as_ptr(), ptr.cast::<u8>(), tiled.len());
                raw.Unmap(0, None);
                let prepared = Prepared {
                    raw,
                    raw_at: 0,
                    output,
                    output_at,
                    _scratch: scratch,
                    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                        Offset: output_at,
                        ..footprint
                    },
                    params: parameters(&layout, mip, row_pitch as u32).expect("parameters"),
                    source_bytes: tiled.len() as u64,
                    output_bytes: output_bytes as u64,
                };
                let alloc: ID3D12CommandAllocator = device
                    .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                    .expect("allocator");
                let list: ID3D12GraphicsCommandList = device
                    .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None)
                    .expect("list");
                let texture_location = copy_location(&texture, None);
                let output_location = copy_location(&prepared.output, Some(prepared.footprint));
                let readback_location = copy_location(&readback, Some(footprint));
                record_with(&pass, &list, &prepared);
                list.CopyTextureRegion(&texture_location, 0, 0, 0, &output_location, None);
                list.ResourceBarrier(&[crate::host::transition(
                    &prepared.output,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                    D3D12_RESOURCE_STATE_COMMON,
                )]);
                list.ResourceBarrier(&[crate::host::transition(
                    &texture,
                    D3D12_RESOURCE_STATE_COPY_DEST,
                    D3D12_RESOURCE_STATE_COPY_SOURCE,
                )]);
                list.CopyTextureRegion(&readback_location, 0, 0, 0, &texture_location, None);
                list.Close().expect("close");
                queue.ExecuteCommandLists(&[Some(list.cast().expect("command list"))]);
                let fence: ID3D12Fence =
                    device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
                let event = CreateEventW(None, false, false, None).expect("event");
                queue.Signal(&fence, 1).expect("signal");
                fence.SetEventOnCompletion(1, event).expect("fence event");
                WaitForSingleObject(event, INFINITE);
                let _ = CloseHandle(event);

                let mut expected = vec![0u8; row_bytes * m.height as usize];
                layout
                    .detile(&tiled, mip, 0, &mut expected, row_bytes, 0)
                    .expect("CPU detile");
                let mut ptr = std::ptr::null_mut();
                readback.Map(0, None, Some(&mut ptr)).expect("map readback");
                let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), output_bytes);
                for y in 0..m.height as usize {
                    assert_eq!(
                        &bytes[y * row_pitch..y * row_pitch + row_bytes],
                        &expected[y * row_bytes..(y + 1) * row_bytes],
                        "{width}x{height} {bpe}B swizzle {:?}, row {y}",
                        swizzle
                    );
                }
                readback.Unmap(0, None);
                let mut errors = Vec::new();
                for i in 0..messages.GetNumStoredMessages() {
                    let mut size = 0;
                    if messages.GetMessage(i, None, &mut size).is_err() || size == 0 {
                        continue;
                    }
                    let mut storage = vec![0u64; size.div_ceil(8)];
                    let message = storage.as_mut_ptr().cast::<D3D12_MESSAGE>();
                    if messages.GetMessage(i, Some(message), &mut size).is_ok()
                        && (*message).Severity.0 <= D3D12_MESSAGE_SEVERITY_ERROR.0
                    {
                        let text = std::slice::from_raw_parts(
                            (*message).pDescription,
                            (*message).DescriptionByteLength,
                        );
                        errors.push(String::from_utf8_lossy(text).into_owned());
                    }
                }
                assert!(
                    errors.is_empty(),
                    "D3D12 debug errors for {width}x{height} {bpe}B {:?}: {errors:?}",
                    swizzle
                );
                messages.ClearStoredMessages();
            }
        }
    }

    /// The job-list gate (cppnext frente B): the kernel that has
    /// never run on a device, byte for byte against the CPU detile,
    /// over shared arenas. Two segments: a realistic one (>=
    /// JOBLIST_MIN_JOBS jobs mixing element sizes and swizzles, a
    /// tail mip included, arena offsets nonzero and not
    /// block-aligned -- the OR-then-offset regression), and a chunk
    /// segment whose workgroups pass the 65,535 dispatch limit, so
    /// the second dispatch's group offset is exercised too. Guard
    /// bytes between footprints must survive untouched.
    ///
    /// Run explicitly, game/launcher closed, twice in separate
    /// processes (the pass shape is an env OnceLock):
    ///   CLANCY_DETILE_TILE8=0 cargo test -p clancy-gpu --lib gpu_joblist -- --ignored --nocapture
    ///   CLANCY_DETILE_TILE8=1 cargo test -p clancy-gpu --lib gpu_joblist -- --ignored --nocapture
    /// The shape the A/B will use is the shape that must pass.
    #[test]
    #[ignore = "requires a D3D12 device"]
    fn gpu_joblist_matches_cpu_detile_byte_for_byte() {
        use windows::core::Interface;
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
        use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject, INFINITE};

        struct Spec {
            layout: Layout,
            mip: u32,
            row_pitch: u32,
            row_bytes: usize,
            rows: u32,
            tiled: Vec<u8>,
            expected: Vec<u8>,
        }
        fn spec(swizzle: Swizzle, width: u32, height: u32, bpe: u32, mip: u32, mips: u32, seed: u32) -> Spec {
            let layout = layout_with(swizzle, Dimension::Tex2d, width, height, 1, bpe, mips);
            assert_eq!(refusal_floor(&layout, mip, true, 0), None, "spec is GPU-eligible modulo the floor");
            let m = &layout.mips[mip as usize];
            let row_bytes = m.width as usize * bpe as usize;
            let row_pitch = row_bytes.next_multiple_of(256) as u32;
            let mut tiled = vec![0u8; layout.size as usize];
            let mut seed = seed;
            for byte in &mut tiled {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                *byte = seed as u8;
            }
            let mut expected = vec![0u8; row_bytes * m.height as usize];
            layout.detile(&tiled, mip, 0, &mut expected, row_bytes, 0).expect("CPU detile");
            let rows = m.height;
            Spec { layout, mip, row_pitch, row_bytes, rows, tiled, expected }
        }

        // SAFETY: the device, queue, buffers and list live until the fence completes.
        unsafe {
            let mut debug = None;
            D3D12GetDebugInterface(&mut debug).expect("D3D12 debug layer");
            let debug: ID3D12Debug = debug.expect("D3D12 debug layer");
            debug.EnableDebugLayer();
            let mut device = None;
            D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device).expect("D3D12 device");
            let device: ID3D12Device = device.expect("D3D12 device");
            let messages: ID3D12InfoQueue = device.cast().expect("debug messages");
            messages.ClearStoredMessages();
            // Direct, not via the flag/host: the gate tests the
            // kernel, not the flag plumbing. tile8 follows the env
            // the process was started with (see the doc above).
            let pass = make_joblist_pass_for(&device).expect("job-list shader");
            let queue: ID3D12CommandQueue = device
                .CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                    Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                    ..Default::default()
                })
                .expect("queue");

            fn buffer(
                device: &ID3D12Device,
                heap_type: D3D12_HEAP_TYPE,
                size: u64,
                flags: D3D12_RESOURCE_FLAGS,
                state: D3D12_RESOURCE_STATES,
            ) -> ID3D12Resource {
                let heap = D3D12_HEAP_PROPERTIES { Type: heap_type, ..Default::default() };
                let desc = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: size,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    Flags: flags,
                    ..Default::default()
                };
                let mut out = None;
                // SAFETY: heap and resource descriptions are valid and out holds the returned COM pointer.
                unsafe {
                    device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut out)
                }
                .expect("resource");
                out.expect("created resource")
            }
            fn fill(resource: &ID3D12Resource, bytes: &[u8], at: usize) {
                let mut ptr = std::ptr::null_mut();
                // SAFETY: upload/readback buffers, mapped whole; the
                // caller keeps the resource alive and unmaps after.
                unsafe {
                    resource.Map(0, None, Some(&mut ptr)).expect("map");
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr.cast::<u8>().add(at), bytes.len());
                    resource.Unmap(0, None);
                }
            }

            // One segment over one shared source arena and one
            // shared scratch arena, exactly as record_dispatches
            // records it, then the whole scratch read back: every
            // footprint byte-identical to the CPU detile, guard
            // bytes between footprints intact.
            let run_segment = |specs: &[Spec], label: &str| {
                assert!(specs.len() >= JOBLIST_MIN_JOBS, "{label}: a real segment");
                // Nonzero, non-block-aligned starts: an offset that
                // is a multiple of the block would not catch the
                // OR-then-offset bug this gate exists for.
                let (mut raw_at, mut output_at) = (4096u64 + 16, 4096u64 + 512);
                let mut places = Vec::new();
                for s in specs {
                    places.push((raw_at, output_at));
                    raw_at += (s.tiled.len() as u64).next_multiple_of(16) + 16;
                    output_at += (u64::from(s.row_pitch) * u64::from(s.rows)).next_multiple_of(512) + 512;
                }
                let (raw_bytes, output_bytes) = (raw_at + 4096, output_at + 4096);
                let raw = buffer(&device, D3D12_HEAP_TYPE_UPLOAD, raw_bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
                let output = buffer(&device, D3D12_HEAP_TYPE_DEFAULT, output_bytes, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COMMON);
                // Guard sentinel in the source arena; the scratch
                // guard is proven by pre-filling through a copy
                // below (a DEFAULT heap cannot be mapped).
                fill(&raw, &vec![0xABu8; raw_bytes as usize], 0);
                for (s, &(at, _)) in specs.iter().zip(&places) {
                    fill(&raw, &s.tiled, at as usize);
                }
                let scratch_hold = Arc::new(Scratch {
                    buffer: output.clone(),
                    bytes: output_bytes,
                    used: AtomicU64::new(output_bytes),
                });
                let prepared: Vec<Prepared> = specs
                    .iter()
                    .zip(&places)
                    .map(|(s, &(raw_at, output_at))| Prepared {
                        raw: raw.clone(),
                        raw_at,
                        output: output.clone(),
                        output_at,
                        _scratch: scratch_hold.clone(),
                        footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(),
                        params: parameters(&s.layout, s.mip, s.row_pitch).expect("parameters"),
                        source_bytes: s.tiled.len() as u64,
                        output_bytes: u64::from(s.row_pitch) * u64::from(s.rows),
                    })
                    .collect();
                let (plans, total_groups) =
                    plan_jobs(prepared.iter(), pass.tile8).expect("segment plans");
                assert_eq!(plans.len(), specs.len(), "{label}: every piece planned");
                // Job table in an upload buffer at a nonzero offset,
                // held until the fence, as production holds it.
                let table_at = 272u64;
                let table = buffer(
                    &device,
                    D3D12_HEAP_TYPE_UPLOAD,
                    table_at + (plans.len() * JOB_WORDS * 4) as u64,
                    D3D12_RESOURCE_FLAG_NONE,
                    D3D12_RESOURCE_STATE_GENERIC_READ,
                );
                let mut table_bytes = Vec::with_capacity(plans.len() * JOB_WORDS * 4);
                for plan in &plans {
                    for word in plan.words {
                        table_bytes.extend_from_slice(&word.to_le_bytes());
                    }
                }
                fill(&table, &table_bytes, table_at as usize);
                // Scratch guard: an upload buffer of sentinel copied
                // over the whole scratch before the dispatch, so any
                // byte the kernel writes outside a footprint shows.
                let guard = buffer(&device, D3D12_HEAP_TYPE_UPLOAD, output_bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_GENERIC_READ);
                fill(&guard, &vec![0xCDu8; output_bytes as usize], 0);
                let readback = buffer(&device, D3D12_HEAP_TYPE_READBACK, output_bytes, D3D12_RESOURCE_FLAG_NONE, D3D12_RESOURCE_STATE_COPY_DEST);
                let alloc: ID3D12CommandAllocator = device
                    .CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)
                    .expect("allocator");
                let list: ID3D12GraphicsCommandList = device
                    .CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None)
                    .expect("list");
                list.ResourceBarrier(&[crate::host::transition(&output, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_DEST)]);
                list.CopyBufferRegion(&output, 0, &guard, 0, output_bytes);
                list.ResourceBarrier(&[crate::host::transition(&output, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_UNORDERED_ACCESS)]);
                record_joblist(&list, &pass, &raw, &output, &table, table_at, plans.len(), total_groups);
                list.ResourceBarrier(&[crate::host::transition(&output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                list.CopyBufferRegion(&readback, 0, &output, 0, output_bytes);
                list.Close().expect("close");
                queue.ExecuteCommandLists(&[Some(list.cast().expect("command list"))]);
                let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).expect("fence");
                let event = CreateEventW(None, false, false, None).expect("event");
                queue.Signal(&fence, 1).expect("signal");
                fence.SetEventOnCompletion(1, event).expect("fence event");
                WaitForSingleObject(event, INFINITE);
                let _ = CloseHandle(event);
                let mut ptr = std::ptr::null_mut();
                readback.Map(0, None, Some(&mut ptr)).expect("map readback");
                let bytes = std::slice::from_raw_parts(ptr.cast::<u8>(), output_bytes as usize);
                let mut in_footprint = vec![false; output_bytes as usize];
                for (i, (s, &(_, at))) in specs.iter().zip(&places).enumerate() {
                    for y in 0..s.rows as usize {
                        let start = at as usize + y * s.row_pitch as usize;
                        assert_eq!(
                            &bytes[start..start + s.row_bytes],
                            &s.expected[y * s.row_bytes..(y + 1) * s.row_bytes],
                            "{label} job {i} row {y} tile8 {}",
                            pass.tile8
                        );
                        in_footprint[start..start + s.row_pitch as usize].fill(true);
                    }
                }
                for (at, &byte) in bytes.iter().enumerate() {
                    if !in_footprint[at] {
                        assert_eq!(byte, 0xCD, "{label}: guard byte at {at} overwritten");
                    }
                }
                readback.Unmap(0, None);
                let mut errors = Vec::new();
                for i in 0..messages.GetNumStoredMessages() {
                    let mut size = 0;
                    if messages.GetMessage(i, None, &mut size).is_err() || size == 0 {
                        continue;
                    }
                    let mut storage = vec![0u64; size.div_ceil(8)];
                    let message = storage.as_mut_ptr().cast::<D3D12_MESSAGE>();
                    if messages.GetMessage(i, Some(message), &mut size).is_ok()
                        && (*message).Severity.0 <= D3D12_MESSAGE_SEVERITY_ERROR.0
                    {
                        let text = std::slice::from_raw_parts(
                            (*message).pDescription,
                            (*message).DescriptionByteLength,
                        );
                        errors.push(String::from_utf8_lossy(text).into_owned());
                    }
                }
                assert!(errors.is_empty(), "{label}: D3D12 debug errors: {errors:?}");
                messages.ClearStoredMessages();
                println!("{label}: {} jobs, {total_groups} groups, tile8 {} byte-for-byte", specs.len(), pass.tile8);
            };

            // Realistic segment: mixed bpe/swizzles and a tail mip.
            let specs = vec![
                spec(Swizzle::SW_64KB_S, 2048, 2048, 8, 0, 1, 0x1111_2222),
                spec(Swizzle::SW_64KB_D, 1024, 2048, 16, 0, 1, 0x3333_4444),
                spec(Swizzle::SW_4KB_S, 512, 512, 16, 0, 1, 0x5555_6666),
                spec(Swizzle::SW_256B_S, 2048, 512, 8, 0, 1, 0x7777_8888),
                spec(Swizzle::SW_64KB_S, 512, 512, 16, 2, 10, 0x9999_aaaa),
            ];
            run_segment(&specs, "joblist segment");
            // Chunk segment: 17 x 512x512 is 4,096 groups a job in
            // either shape, past the 65,535 dispatch limit, so the
            // jobs on both sides of the chunk boundary are checked.
            let chunk: Vec<Spec> = (0..17)
                .map(|i| spec(Swizzle::SW_64KB_S, 512, 512, 16, 0, 1, 0xabcd_0000 + i))
                .collect();
            run_segment(&chunk, "joblist chunk");
        }
    }
}
