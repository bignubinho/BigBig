//! Environment-variable feature flags for GPU CPU-overhead optimizations.
//! Some default on (set `<FLAG>=0` to disable for an A/B), the rest are
//! opt-in (`<FLAG>=1` turns them on until measured). Every flag is read
//! by the one parser, `clancy_core::switch::flag`: `1`/`on`/`true`/`yes`
//! on, `0`/`off`/`false`/`no` off, unset/empty/typo the flag's default
//! (a typo warns and never flips the flag).

use std::sync::OnceLock;

/// Every flag this module reads, by name: the warm manifest's test checks
/// each one is runtime-only (or explicitly excluded there), so a new flag
/// cannot silently start cooling the manifest on every A/B toggle.
pub(crate) const FLAGS: &[&str] = &[
    "CLANCY_RECORD_PRIORITY",
    "CLANCY_SECONDARY_BIAS",
    "CLANCY_MIP_BIAS",
    "CLANCY_ANISOTROPY",
    "CLANCY_AMD_TEXTURE_DISTANCE",
    "CLANCY_RT_HOLD_FRAMES",
    "CLANCY_FAST_HEAP_TABLES",
    "CLANCY_OPT_COPY_BATCH",
    "CLANCY_OPT_VIEW_MIRROR",
    "CLANCY_OPT_LIST_REUSE",
    "CLANCY_OPT_RELEASE_HELD",
    "CLANCY_FED_MAPPED",
    "CLANCY_FED_GPU_UPLOAD",
    "CLANCY_GEOMETRY_WHOLE",
    "CLANCY_POOL_NATIVE",
    "CLANCY_HEAP_COALESCE",
    "CLANCY_OPT_FENCE_WAIT",
    "CLANCY_BUFOBJ_MAPPED",
    "CLANCY_OPT_SKIP_UNTOUCHED_LISTS",
    "CLANCY_OPT_MADE_READY",
    "CLANCY_OPT_SUBMIT_COALESCE",
    "CLANCY_UPLOAD_ARENA_SHARED",
    "CLANCY_UPLOAD_ARENA_AHEAD",
    "CLANCY_GPU_DETILE",
    "CLANCY_DETILE_WIDE",
    "CLANCY_DETILE_SMALL",
    "CLANCY_DETILE_BATCH_STATE",
    "CLANCY_DETILE_TILE8",
    "CLANCY_DETILE_JOBLIST",
    "CLANCY_DETILE_JOBLIST_GROUP",
    "CLANCY_DETILE_JOBLIST_SMALL",
    "CLANCY_DETILE_JOBLIST_LDS",
    "CLANCY_UPLOAD_HEAP_RETAIN",
    "CLANCY_HEAP_GROW_ONE",
    "CLANCY_FILLED_LEVELS",
    "CLANCY_EARLY_TEXTURES",
    "CLANCY_EARLY_AT_CREATION",
    "CLANCY_EARLY_THREADS",
    "CLANCY_EARLY_MOST",
    "CLANCY_MIPS_READ_POOL",
    "CLANCY_MIPS_PARTITION",
    "CLANCY_MIPS_DRAIN",
    "CLANCY_KEPT_LRU2",
    "CLANCY_KEPT_AUTO",
    "CLANCY_DETILE_BATCH_SMALL",
    "CLANCY_MIPS_COPY_QUEUE",
    "CLANCY_UPLOAD_LATENCY_STATS",
    "CLANCY_MIPS_SPEED_PREFETCH",
    "CLANCY_MIPS_VISIBLE_PRIO",
    "CLANCY_MIPS_EXPECTED_BOOST",
    "CLANCY_COPY_TRIM",
    "CLANCY_PREP_TIMES",
    "CLANCY_DRAIN_CAP_MB",
    "CLANCY_DRAIN_CAP_ADAPTIVE",
    "CLANCY_UPLOAD_HEAP_TTL_MS",
    "CLANCY_DYNAMIC_RECLAIM",
    "CLANCY_DRAIN_PRIO",
    "CLANCY_DRAIN_BUDGET_MS",
    "CLANCY_DETILE_STATS",
    "CLANCY_HEAP_PROBE",
    "CLANCY_HEAP_KERNEL",
    "CLANCY_HEAP_KERNEL_EMIT",
    "CLANCY_HEAP_K2_SHADOW",
    "CLANCY_HEAP_HOLD_MOVE",
    "CLANCY_CARD_PASSES_LOG",
    // V4.13 exact cells + kernel counters line: all opt-in,
    // all runtime-only.
    "CLANCY_HEAP_RESOLVE_NO_CLONE",
    "CLANCY_HEAP_CHECKSUM_ONCE",
    "CLANCY_WIDE_LEFT_ATOMIC",
    "CLANCY_CARD_COMPARE_TREE",
    "CLANCY_CARD_FETCH_ONE_BARRIER",
    "CLANCY_CARD_STATE_HOIST",
    "CLANCY_HEAP_KERNEL_COUNTERS",
    // Clancy 1.9.2 piece (upstream f3a455a053), opt-in here.
    "CLANCY_MESH_WARM",
    "CLANCY_TEX_AGE",
    "CLANCY_DRAIN_DEADLINE",
    "CLANCY_DETILE_CACHE",
    "CLANCY_BLOB_FSYNC",
    "CLANCY_THIN_DEMAND",
    "CLANCY_THIN_WAIT_STATS",
    "CLANCY_VIEW_LOG",
    "CLANCY_INDIRECT_PARTS",
    "CLANCY_COPY_SLAB",
    "CLANCY_WAITABLE_SWAPCHAIN",
    "CLANCY_WAITABLE_LATENCY",
    "CLANCY_DRAIN_HOL_FIX",
    "CLANCY_VRAM_GOVERNOR",
    // V3.8 fixtex: texture priority end to end, hosted retry and the
    // per-frame drain allowance. All opt-in, all runtime-only: an A/B
    // toggle never cools the warm manifest.
    "CLANCY_DS_TEX_PRIO",
    "CLANCY_LANDING_PRIO",
    "CLANCY_TEXEVENTS_PRIO",
    "CLANCY_HOSTED_RETRY",
    "CLANCY_DRAIN_CARRY",
    "CLANCY_MIPS_TAKE_UNLOCKED",
    "CLANCY_DRAIN_CAP_ADAPTIVE_HYST",
    // gptuse F2-F5 + dump probe: instrumentation and the drain chunk
    // A/B knob; all opt-in/default-current, all runtime-only.
    "CLANCY_MIP_GAP",
    "CLANCY_MIP_GAP_TOP",
    "CLANCY_BYTES_FLIGHT",
    "CLANCY_DRAIN_STATS",
    "CLANCY_MIPS_BUDGET_CHUNK_GROUPS",
    "CLANCY_DUMP_PROBE",
    // vodkafps frente A: wait/miss/bind/owned counters, opt-in.
    "CLANCY_VODKA_STATS",
    // vodkafps-b: the Vodka v0.7.6/RDNA pre.4 pieces left over, all
    // opt-in OFF, all runtime-only (an A/B never cools the manifest).
    "CLANCY_THIN_STREAM_YIELD",
    "CLANCY_DS_YIELD",
    "CLANCY_HEAP_BURST_STATS",
    "CLANCY_WARM_VRAM_CAP",
    "CLANCY_SPARSE_CHECK",
    // impl322-motor V3.22 cells, all opt-in OFF, all runtime-only.
    "CLANCY_VRAM_SAVING",
    "CLANCY_VRAM_SAVING_TARGET_PCT",
    "CLANCY_PIPELINE_DEFER",
    "CLANCY_HEAP_TRIM_EMPTY",
    "CLANCY_QUAD_MASK_STATS",
    "CLANCY_INDIRECT_STATS",
    "CLANCY_DESCRIPTOR_CENSUS",
    // Bogdy/LARP audit counters (V4.00): counting only, runtime-only.
    "CLANCY_BOGDY_AUDIT_STATS",
    // V4.07 diagnostic counters: logging only, runtime-only.
    "CLANCY_DXGI_BUDGET_LOG",
    "CLANCY_FLAG_DUMP",
    // V4.08 paging/kept cells: opt-in OFF, runtime-only.
    "CLANCY_PAGING_HEARTBEAT",
    "CLANCY_KEPT_TRIM_OUTSIDE",
    // V4.09 shadow counters: counting only, runtime-only.
    "CLANCY_REMAKE_STATS",
    "CLANCY_COPY_FLUSH_STATS",
    "CLANCY_ROOT_STATS",
    // V4.14 Hybrid UM shadow counter: counting only,
    // runtime-only. V4.15: its sampling step likewise.
    "CLANCY_HYBRID_UM_SHADOW",
    "CLANCY_HYBRID_UM_SHADOW_EVERY",
    // V4.16 big pack cells: opt-in, runtime-only.
    "CLANCY_HEAP_COMPARE_EVERY",
    "CLANCY_CARD_BEFORE_LAZY",
    "CLANCY_SEND_EARLY_OUT",
    // V4.18 ranking pack (Vodka/Funk/OceanDrive/Tequila/
    // Mothercore/Dagorhir audit): opt-in, runtime-only.
    "CLANCY_THIN_EMPTY_SKIP",
    "CLANCY_DISPATCH_CLAMP",
    "CLANCY_PACE_PRECISE",
    "CLANCY_CARD_COMPARE_MERGE_RUNS",
    "CLANCY_REAPER_BATCH",
    "CLANCY_KEEP_SHOWN_STATS",
    // V4.19 GPT audit counters: counting only, runtime-only.
    "CLANCY_QUEUE_WHY_STATS",
    "CLANCY_CULL_SUSPECT_STATS",
    // V4.21 three-front cells: counters/shadow only,
    // opt-in, runtime-only.
    "CLANCY_TEX_TTV",
    "CLANCY_HEAP_HOLD_VEC_SHADOW",
    "CLANCY_QUEUE_RAM_STATS",
    "CLANCY_PIPELINE_REUSE_DIAG",
    "CLANCY_PIPELINE_CACHE_CARRY",
    // V4.22 own-technology cells: counters, a shadow plan,
    // a local route index and honest switches; opt-in,
    // runtime-only. Route warm and pressure enforce ship
    // off/shadow on Diego's install (declared exceptions).
    "CLANCY_SESSION_REPORT",
    "CLANCY_ROUTE_INDEX",
    "CLANCY_ROUTE_WARM",
    "CLANCY_PRESSURE_GOVERNOR",
    "CLANCY_PASS_SUBMIT_CENSUS",
    // V4.23 Mandy-audit cells: a counter and honest
    // switches, all runtime-only.
    "CLANCY_SHADER_CENSUS",
    // V4.24 downtown-CPU cells: the heap bulk hold in a
    // plain list (shadow-proved) and two counters; all
    // runtime-only, toggling never cools the manifest.
    "CLANCY_HEAP_BATCH_RESOLVE",
    "CLANCY_DROPPED_REASON_STATS",
    "CLANCY_JOIN_WAIT_STATS",
    // V4.25 Jaxe-audit cells: two algorithmic cuts, a
    // widened footprint cache and three counters; all
    // runtime-only, toggling never cools the manifest.
    // (CLANCY_DS_STORE_RESERVE is read in clancy-hle.)
    "CLANCY_BARRIER_DEDUP_CONDITIONAL",
    "CLANCY_ROUTE_LRU_SAMPLED",
    "CLANCY_TEX_FOOTPRINT_CACHE",
    "CLANCY_EMPTY_LIST_STATS",
    "CLANCY_FSR_BARRIER_STATS",
    "CLANCY_TLAS_REUSE_STATS",
    "CLANCY_HEAP_DELTA",
    "CLANCY_DRAW_PACKETS",
    "CLANCY_STREAM_LOG",
    // V4.29 Bogdy 2.6.0 ideas, our own code: the night window
    // barrier (on by default on AMD, =0 off) is runtime-only, so
    // its A/B never cools the manifest.
    "CLANCY_NIGHT_WINDOW_BARRIER",
];

fn format_flag_log(var: &str, label: &str) -> String {
    let mut clean = label.trim();
    if let Some(rest) = clean.strip_prefix("perf:") {
        clean = rest.trim();
    }
    let suffix = format!("({var})");
    if let Some(rest) = clean.strip_suffix(&suffix) {
        clean = rest.trim();
    }
    format!("perf: {clean} ({var})")
}

/// V4.18 ranking pack flags, all opt-in (`=1` on), all
/// runtime-only: an A/B toggle never cools the manifest.
macro_rules! v418_flag {
    ($name:ident, $var:literal, $doc:literal) => {
        #[doc = $doc]
        #[inline]
        pub(crate) fn $name() -> bool {
            static ON: OnceLock<bool> = OnceLock::new();
            env_flag(&ON, $var, concat!("perf: ", $doc, " (", $var, ")"), false)
        }
    };
}
v418_flag!(thin_empty_skip, "CLANCY_THIN_EMPTY_SKIP", "skip deferred lists that only set state");
v418_flag!(dispatch_clamp, "CLANCY_DISPATCH_CLAMP", "clamp direct dispatch dimensions to 65535");
v418_flag!(pace_precise, "CLANCY_PACE_PRECISE", "precise hybrid sleep for frame pacing waits");
v418_flag!(card_compare_merge_runs, "CLANCY_CARD_COMPARE_MERGE_RUNS", "merge overlapping card-compare hash runs");
v418_flag!(reaper_batch, "CLANCY_REAPER_BATCH", "hand retired objects to the reaper in batches of 64");
v418_flag!(keep_shown_stats, "CLANCY_KEEP_SHOWN_STATS", "count refused views shown as null (anti-flash sizing)");
v418_flag!(queue_why_stats, "CLANCY_QUEUE_WHY_STATS", "count host queue waits by reason");
v418_flag!(cull_suspect_stats, "CLANCY_CULL_SUSPECT_STATS", "count culling suspects outside the chain");

/// V4.29 night window barrier (`CLANCY_NIGHT_WINDOW_BARRIER`,
/// Bogdy 2.6.0 idea, our own code): a global barrier recorded
/// right after the lit-window emissives cull dispatch, ordering
/// its writes before the shading that reads them, against the
/// night window flicker on AMD. The variable alone is on by
/// default (`=0`/`off` disables it, the field rollback); the
/// AMD gate is at the dispatch (`crate::draw`), so on another
/// card this reads on and records nothing -- the counter line
/// (`night barrier v1`) is the proof either way. Runtime-only.
#[inline]
pub(crate) fn night_window_barrier() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_NIGHT_WINDOW_BARRIER", "order the lit-window cull writes before the shading that reads them (AMD)", true)
}
// V4.21 three-front flags, same rules: opt-in (=1 on),
// runtime-only, counters/shadow only except carry
// (off on Diego's install until its device gate).
v418_flag!(tex_ttv, "CLANCY_TEX_TTV", "count texture time-to-visible by stage");
v418_flag!(heap_hold_vec_shadow, "CLANCY_HEAP_HOLD_VEC_SHADOW", "shadow-compare heap holds kept in a plain list");
v418_flag!(queue_ram_stats, "CLANCY_QUEUE_RAM_STATS", "count queue and memory pressure in one line");
v418_flag!(pipeline_reuse_diag, "CLANCY_PIPELINE_REUSE_DIAG", "count pipeline cache reuse and misses by reason");
v418_flag!(pipeline_cache_carry, "CLANCY_PIPELINE_CACHE_CARRY", "carry the pipeline cache across a driver folder change");
// V4.22 own-technology flags, same rules: opt-in (=1 on),
// runtime-only. session_report/route_index/pass_submit_census
// count or record metadata only; route_warm changes kept
// protection order and ships OFF on Diego's install until
// the route counter shows the route fits (declared
// exception). detile_bytes reuses CLANCY_DETILE_STATS;
// submit_coalesce/submit_ahead reuse their existing flags.
v418_flag!(session_report, "CLANCY_SESSION_REPORT", "summarize the session beside the metrics csv");
v418_flag!(route_index, "CLANCY_ROUTE_INDEX", "remember kept texture names of the route between sessions");
v418_flag!(route_warm, "CLANCY_ROUTE_WARM", "protect route textures in the kept store");
v418_flag!(pass_submit_census, "CLANCY_PASS_SUBMIT_CENSUS", "count zero-work passes and submission batching in shadow");
// V4.40 P0-3 preparing-fine judge, same rules: opt-in (=1
// on), runtime-only, counters only; its own cell, never
// riding diag_counters (rdtsc a bind would contaminate the
// submit_split it must be compared against).
v418_flag!(draw_times, "CLANCY_DRAW_TIMES", "time bind/descriptor spans inside preparing (counters only)");
// V4.23 Mandy 2.1.0 audit: their headline is a lighter
// shader translation with zero hand replacements left;
// ours still replaces a hand-written set, so the count
// (replaced/refused/untranslated) is logged a minute
// before any translation behaviour is touched.
v418_flag!(shader_census, "CLANCY_SHADER_CENSUS", "count replaced, refused and untranslated shader programs");
// V4.24 downtown is CPU-starved (GPU 65% busy, heap
// picked_ms peaks 70-81 ms): the bulk plain-owned hold
// the V4.21 shadow proved (divergences=0, 256 compares,
// subset bulk_only) goes to a plain list instead of the
// hash map, with total fallback; dropped draws and join
// waits get reason counters before any behaviour.
v418_flag!(heap_batch_resolve, "CLANCY_HEAP_BATCH_RESOLVE", "hold bulk plain-owned heap copies in a plain list");
v418_flag!(dropped_reason_stats, "CLANCY_DROPPED_REASON_STATS", "count dropped draws by reason and signature");
v418_flag!(join_wait_stats, "CLANCY_JOIN_WAIT_STATS", "count join waits by pool cause");
// V4.25 Jaxe 18.2 audit + the cheap defects of the second
// V4.24 audit: barrier dedup computed only when census or
// batch consumes it (hashed, not O(n^2)), route eviction
// sampled with real recency (the full 8,192 scan ran under
// two mutexes), the mips footprint cache widened 32 -> 128
// with a hit counter (it already existed; no duplicate),
// and three counting-only cells (empty lists, FSR barrier
// moves, TLAS table re-uploads) whose behaviour pieces
// stay unbuilt until the numbers show the mass. The DS
// store key reservation is read in clancy-hle. No
// OptiScaler/MFGUnlocker/AMD-NR is embedded (Intel licence
// and redistribution) and no Frame Warp in this version.
v418_flag!(barrier_dedup_conditional, "CLANCY_BARRIER_DEDUP_CONDITIONAL", "compute barrier dedup only when census or batch uses it");
v418_flag!(route_lru_sampled, "CLANCY_ROUTE_LRU_SAMPLED", "sample route eviction and refresh recency on hits");
v418_flag!(tex_footprint_cache, "CLANCY_TEX_FOOTPRINT_CACHE", "keep 128 texture footprint answers a thread and count hits");
v418_flag!(empty_list_stats, "CLANCY_EMPTY_LIST_STATS", "count empty title lists at submit by guard");
v418_flag!(fsr_barrier_stats, "CLANCY_FSR_BARRIER_STATS", "count FSR dispatch barrier moves");
v418_flag!(tlas_reuse_stats, "CLANCY_TLAS_REUSE_STATS", "count TLAS table uploads repeated in one batch");

/// Each dispatch dimension clamped to the host limit of
/// 65,535 groups (V4.18, Tequila audit): only ever changes
/// a dispatch that is invalid on the host today. Pure.
pub(crate) fn dispatch_clamp_dims(dims: [u32; 3]) -> [u32; 3] {
    dims.map(|d| d.min(65_535))
}

/// Sorted ranges with overlapping or touching ones merged
/// (V4.18, OceanDrive audit): the same set of bytes, fewer
/// runs. Pure.
pub(crate) fn merge_ranges(ranges: &[(usize, usize)]) -> Vec<(usize, usize)> {
    let mut sorted = ranges.to_vec();
    sorted.sort_unstable();
    let mut out: Vec<(usize, usize)> = Vec::with_capacity(sorted.len());
    for (from, to) in sorted {
        match out.last_mut() {
            Some(last) if from <= last.1 => last.1 = last.1.max(to),
            _ => out.push((from, to)),
        }
    }
    out
}

#[cfg(test)]
mod v418_tests {
    use super::{dispatch_clamp_dims, merge_ranges};

    #[test]
    fn dispatch_clamp_only_touches_invalid_dimensions() {
        assert_eq!(dispatch_clamp_dims([0, 1, 65_535]), [0, 1, 65_535]);
        assert_eq!(dispatch_clamp_dims([65_536, u32::MAX, 7]), [65_535, 65_535, 7]);
    }

    #[test]
    fn merge_ranges_keeps_the_same_bytes() {
        assert_eq!(merge_ranges(&[]), []);
        assert_eq!(merge_ranges(&[(10, 20), (0, 5)]), [(0, 5), (10, 20)]);
        assert_eq!(merge_ranges(&[(0, 10), (5, 12), (12, 15), (30, 31)]), [(0, 15), (30, 31)]);
        assert_eq!(merge_ranges(&[(0, 100), (10, 20)]), [(0, 100)]);
    }
}

#[inline]
pub(crate) fn env_flag(cell: &OnceLock<bool>, var: &str, label: &str, default: bool) -> bool {
    *cell.get_or_init(|| {
        let on = clancy_core::switch::flag(var, default);
        let msg = format_flag_log(var, label);
        tracing::info!(on, "{msg}");
        on
    })
}

/// V3.5 (STR-01): a capped drain releases the mirrors/remakes/unbind
/// whose texture was not deferred, instead of holding every slot
/// behind one deferred upload. On by default (a bug fix);
/// `CLANCY_DRAIN_HOL_FIX=0` is the field rollback.
#[inline]
pub(crate) fn drain_hol_fix() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DRAIN_HOL_FIX", "per-texture drain release (STR-01)", true)
}

/// V3.5 (MEM-01): VRAM pressure governor mode: 0 off, 1 shadow
/// (default: log the zone, act on nothing), 2 enforce (opt-in A/B:
/// shed kept textures proportionally in the orange/red zones).
/// V3.8 parse correction: `=1` used to mean enforce while the log
/// said "1 shadow" -- whoever set `=1` wanting shadow got enforce.
/// Now `1`/`shadow` is shadow and only `2`/`enforce` (or the legacy
/// on-words, warned) enforce. The active config's `=shadow` is
/// unchanged either way.
#[inline]
pub(crate) fn vram_governor() -> u8 {
    static MODE: OnceLock<u8> = OnceLock::new();
    *MODE.get_or_init(|| {
        let value = std::env::var("CLANCY_VRAM_GOVERNOR").ok();
        let (mode, legacy) = parse_vram_governor(value.as_deref());
        if legacy {
            tracing::warn!(
                "perf: CLANCY_VRAM_GOVERNOR on-word means enforce (legacy); write shadow or enforce"
            );
        }
        tracing::info!(mode, "perf: VRAM governor (CLANCY_VRAM_GOVERNOR: 0 off, 1 shadow, 2 enforce)");
        mode
    })
}

/// `CLANCY_VRAM_GOVERNOR`'s value: (mode, legacy on-word). Pure.
fn parse_vram_governor(value: Option<&str>) -> (u8, bool) {
    match value.map(str::trim) {
        Some("0" | "off" | "false" | "no") => (0, false),
        Some("shadow" | "1") => (1, false),
        Some("enforce" | "2") => (2, false),
        Some("on" | "true" | "yes") => (2, true),
        _ => (1, false),
    }
}

/// V4.22 pressure governor mode (`CLANCY_PRESSURE_GOVERNOR`):
/// 0 off, 1 shadow (the plan is computed and logged, zero new
/// shed), 2 enforce (level 1 only for now: upload/shadow idle
/// follow the plan; kept shed stays the old governor's, which
/// is held to shadow while this enforces so shed never
/// doubles). Ships shadow on Diego's install (declared
/// diagnostic exception); off by default in code.
#[inline]
pub(crate) fn pressure_governor() -> u8 {
    static MODE: OnceLock<u8> = OnceLock::new();
    *MODE.get_or_init(|| {
        let value = std::env::var("CLANCY_PRESSURE_GOVERNOR").ok();
        let mode = parse_pressure_governor(value.as_deref());
        tracing::info!(mode, "perf: pressure governor (CLANCY_PRESSURE_GOVERNOR: 0 off, 1 shadow, 2 enforce level 1)");
        mode
    })
}

/// `CLANCY_PRESSURE_GOVERNOR`'s value. Pure: only the named
/// modes act; `1` is shadow, never enforce by accident.
fn parse_pressure_governor(value: Option<&str>) -> u8 {
    match value.map(str::trim) {
        Some("shadow" | "1") => 1,
        Some("enforce" | "2") => 2,
        _ => 0,
    }
}

/// Texture urgency in the events drain (`CLANCY_TEXEVENTS_PRIO=1`,
/// opt-in, V3.8 fixtex B): the waiting uploads order by tier --
/// visible first copy, visible refill, invisible first copy, rest
/// (32+ frames escalates to the top) -- with `ready` stamped at
/// creation instead of read late at the drain, and the FIFO head
/// forced only after 4 bypasses or 32 frames. Needs a cap or budget
/// to matter, like the deadline order it replaces when set. Off:
/// the drain as before. Runtime-only in the warm manifest.
#[inline]
pub(crate) fn texevents_prio() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_TEXEVENTS_PRIO", "perf: texevents drain by visible urgency tier (CLANCY_TEXEVENTS_PRIO)", false)
}

/// Hosted texture creation retry (`CLANCY_HOSTED_RETRY=1`, opt-in,
/// V3.8 fixtex B): a failed allocation is no longer cached as a
/// permanent `None` (the placeholder that never cured); it retries
/// with frame backoff up to 6 attempts, and a mip group whose
/// texture is in failed-not-exhausted state is deferred whole
/// instead of recording without its bytes. Off: the permanent
/// `None` exactly as before. Runtime-only in the warm manifest.
#[inline]
pub(crate) fn hosted_retry() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HOSTED_RETRY", "perf: hosted texture retry with backoff + group deferral (CLANCY_HOSTED_RETRY)", false)
}

/// Per-frame drain allowance (`CLANCY_DRAIN_CARRY=1`, opt-in, V3.8
/// fixtex B): the two drains share one allowance per frame --
/// twice the drain cap and twice the drain budget, the nominal
/// total of one submission today -- instead of each drain spending
/// the full cap/budget at every submission of the frame. What the
/// mip drain does not use, the events drain uses in the same
/// submission; what is left carries to the frame's next submission.
/// Progress is always allowed (first group/upload), overshoot is
/// debt forgiven at the next frame. Off: caps per drain per
/// submission, exactly as before. Runtime-only in the manifest.
#[inline]
pub(crate) fn drain_carry() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DRAIN_CARRY", "perf: per-frame drain allowance shared by both drains (CLANCY_DRAIN_CARRY)", false)
}

/// The shared per-frame allowance (`CLANCY_DRAIN_CARRY`). `None`
/// bytes/time: no cap/budget configured, nothing to share.
#[derive(Clone, Copy)]
struct Allowance {
    frame: u64,
    bytes_left: Option<u64>,
    time_left: Option<std::time::Duration>,
    submissions: u32,
}

impl Allowance {
    const fn new() -> Allowance {
        Allowance { frame: u64::MAX, bytes_left: None, time_left: None, submissions: 0 }
    }

    /// A submission of `frame` begins: refill on a frame change
    /// (debt from overshoot is forgiven here, never spirals).
    fn begin(&mut self, frame: u64, cap: u64, budget: std::time::Duration) {
        if self.frame != frame {
            self.frame = frame;
            self.bytes_left = (cap > 0).then(|| cap.saturating_mul(2));
            self.time_left = (!budget.is_zero()).then(|| budget * 2);
            self.submissions = 0;
        }
        self.submissions += 1;
    }

    /// Debit what a drain actually spent; returns the overshoot
    /// bytes past the allowance (progress/oversize), counted.
    fn debit(&mut self, bytes: u64, elapsed: std::time::Duration) -> u64 {
        let mut debt = 0;
        if let Some(left) = &mut self.bytes_left {
            debt = bytes.saturating_sub(*left);
            *left = left.saturating_sub(bytes);
        }
        if let Some(left) = &mut self.time_left {
            *left = left.saturating_sub(elapsed);
        }
        debt
    }
}

static ALLOWANCE: std::sync::Mutex<Allowance> = std::sync::Mutex::new(Allowance::new());
/// Carry counters for the TEX_AGE line: refills (frames), drains
/// that ran progress-only, overshoot debt bytes.
static CARRY_COUNTS: [std::sync::atomic::AtomicU64; 3] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 3];

/// A `texture_send` of `frame` begins (`CLANCY_DRAIN_CARRY`): refill
/// the allowance if the frame turned. No-op with the flag off.
pub(crate) fn carry_begin(frame: u64) {
    if !drain_carry() {
        return;
    }
    let mut a = ALLOWANCE.lock().unwrap_or_else(|e| e.into_inner());
    let before = a.frame;
    a.begin(frame, drain_cap_effective(), drain_budget());
    if a.frame != before {
        CARRY_COUNTS[0].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}

/// The byte cap a drain takes under now: `None` uncapped (flag off
/// or no cap configured), `Some(0)` progress-only, else the bytes
/// left of this frame's allowance.
pub(crate) fn carry_cap() -> Option<u64> {
    if !drain_carry() {
        return None;
    }
    let a = ALLOWANCE.lock().unwrap_or_else(|e| e.into_inner());
    if a.bytes_left == Some(0) {
        CARRY_COUNTS[1].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    a.bytes_left
}

/// The time budget a drain takes under now, as [`carry_cap`].
pub(crate) fn carry_budget() -> Option<std::time::Duration> {
    if !drain_carry() {
        return None;
    }
    ALLOWANCE.lock().unwrap_or_else(|e| e.into_inner()).time_left
}

/// Debit a drain's real spend from the allowance.
pub(crate) fn carry_debit(bytes: u64, elapsed: std::time::Duration) {
    if !drain_carry() {
        return;
    }
    let debt = ALLOWANCE.lock().unwrap_or_else(|e| e.into_inner()).debit(bytes, elapsed);
    if debt > 0 {
        CARRY_COUNTS[2].fetch_add(debt, std::sync::atomic::Ordering::Relaxed);
    }
}

/// (frames refilled, progress-only drains, debt bytes) since the
/// last call, for the TEX_AGE line.
pub(crate) fn carry_report_take() -> (u64, u64, u64) {
    use std::sync::atomic::Ordering::Relaxed;
    (
        CARRY_COUNTS[0].swap(0, Relaxed),
        CARRY_COUNTS[1].swap(0, Relaxed),
        CARRY_COUNTS[2].swap(0, Relaxed),
    )
}

/// Owned host copies placed together in 16 MiB heaps (`crate::ownedslab`)
/// rather than each committed on its own (`CLANCY_COPY_SLAB`, on by default,
/// `=0` commits each). The heaps keep room for copies to come, so off can
/// leave more of a small card's memory free; a switch to try where the card
/// runs short. Ported from Clancy 1.8.6 (270aaa6).
#[inline]
pub(crate) fn copy_slab() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_COPY_SLAB", "owned host copies placed together in shared heaps", true)
}

/// An indirect dispatch the host runs in parts goes in as many parts of
/// 65,535 groups in x as the output size needs, up to eight (524,280
/// groups), in place of two (131,070) (`CLANCY_INDIRECT_PARTS`, on by
/// default, `=0` for two; `crate::indirect` `parts`). The title's final gather of indirect light asks 8 groups
/// for each 16x16 tile of its render size: 115,200 at 2560x1440, 154,800
/// at 3440x1440, 259,200 at 3840x2160. Past two parts the clamp ran 65,535
/// of them, and the tiles past those kept what they showed before.
/// Ported from Clancy 1.8.6 (fdd6c9d, refined by a0f12ef).
#[inline]
pub(crate) fn indirect_parts() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_INDIRECT_PARTS", "an indirect dispatch in parts: as many as the output size needs, up to eight", true)
}

/// The title's threads that record command lists run at least at the
/// priority of its highest job threads (`CLANCY_RECORD_PRIORITY`, on by
/// default, `0` turns it off; `crate::list` `raise_recording_thread`). On the console the
/// title keeps them on cores of their own; here they share the host's
/// cores with the job threads, which the title runs a step higher and
/// which then take the processor from them while a frame's recording
/// waits. Never lowers a priority.
#[inline]
pub(crate) fn record_priority() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_RECORD_PRIORITY", "the title's recording threads run as high as its job threads", true)
}

/// The sampler's secondary LOD bias (the upscaler's, word 12 of the
/// console description) summed into the host bias
/// (`CLANCY_SECONDARY_BIAS`, on by default, `0` turns it off for A/B).
/// The title writes it so an upscaled frame samples the mip it asked
/// for; dropping it samples ~1.58 mip coarser at FSR Quality, which
/// is the blurry ground. Ported from the larp 4.7 / vodka-rdna
/// launchers, where it is default ON.
#[inline]
pub(crate) fn secondary_bias() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_SECONDARY_BIAS", "sampler secondary (upscaler) LOD bias summed", true)
}

/// The anisotropy floor (`CLANCY_ANISOTROPY=<2..16>`, opt-in; unset, `0`
/// or `off` keeps the title's levels, as before): samplers the title made
/// anisotropic filter at this level at least (the console build asks for
/// 2x to 8x, never 16x), so ground and road textures stay sharp at flat
/// angles. Only a sampler already anisotropic with a level over 1 is
/// raised, and never lowered (`crate::sampler::raised`): point, bilinear,
/// shadow and reduction samplers stay as the title made them. Ported from
/// the vodka-rdna / larp 4.7 launchers, where 16x is the AMD default;
/// here it stays opt-in until Diego's A/B (`CLANCY_ANISOTROPY=16` in the
/// launcher's `extra`, rollback is taking it out). It changes sampler
/// descriptions and static-sampler root signatures, so unlike the other
/// perf flags it is not runtime-only: it stays in the warm manifest's
/// identity and in a changed blob's name (`pipeline::samplers`).
pub(crate) fn anisotropy_floor() -> Option<u32> {
    static FLOOR: OnceLock<Option<u32>> = OnceLock::new();
    *FLOOR.get_or_init(|| {
        let text = std::env::var("CLANCY_ANISOTROPY").ok();
        let floor = parse_anisotropy_floor(text.as_deref());
        match (floor, text.as_deref()) {
            (Some(n), _) => {
                tracing::info!(
                    "samplers: anisotropic ones filter at {n}x at least (CLANCY_ANISOTROPY)"
                )
            }
            (None, Some(v))
                if !matches!(v.trim().to_ascii_lowercase().as_str(), "" | "0" | "off") =>
            {
                tracing::warn!(
                    value = v,
                    "CLANCY_ANISOTROPY is no level from 2 to 16; the title's levels stand"
                )
            }
            _ => {}
        }
        floor
    })
}

/// `CLANCY_ANISOTROPY`'s value: a level from 2 to 16 (`16`, ` 8x `),
/// else none (the title's levels). A typo never raises a sampler.
fn parse_anisotropy_floor(text: Option<&str>) -> Option<u32> {
    let n: u32 = text?.trim().trim_end_matches(['x', 'X']).parse().ok()?;
    (2..=16).contains(&n).then_some(n)
}

#[inline]
pub(crate) fn fast_heap_tables() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_FAST_HEAP_TABLES", "fast heap table cache", true)
}

#[inline]
pub(crate) fn opt_copy_batch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_OPT_COPY_BATCH", "copy-upload batching & coalescing", true)
}

#[inline]
pub(crate) fn opt_view_mirror() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_OPT_VIEW_MIRROR", "descriptor view mirror fast path", true)
}

#[inline]
pub(crate) fn opt_list_reuse() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_OPT_LIST_REUSE", "command-list reset/recycle fast path", true)
}

#[inline]
pub(crate) fn opt_release_held() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(
        &ON,
        "CLANCY_OPT_RELEASE_HELD",
        "non-blocking release_held + bounded COM reaper",
        true,
    )
}

/// The title's graphics heap fed straight into card memory the CPU maps
/// (`CLANCY_FED_MAPPED`, on unless `0` / `off`): where the host has
/// CPU-visible card heaps (`GPUUploadHeapSupported`, a large BAR), the fed
/// heap's card buffer lies in one, and an announcement's bytes go from
/// title memory into it at once (`crate::heapfeed`), with no copy on the
/// copy queue and no host queue waiting for one. Elsewhere the copies stay.
/// Measured on an RX 7800 XT, the first two minutes in the world, three
/// runs without and two with, same scene: median the same (29.7-29.95 ms
/// against 29.55-29.77), P95 37.3-39.2 against 36.6 ms, P99 45.7-53.6
/// against 43.3-44.4 ms, frames over 50 ms 15-23 against 14; preparing
/// 2.4 against 1.4 ms a frame; working set 0.4 GB less, card memory
/// 70 MB more; captures the same.
#[inline]
pub(crate) fn fed_mapped() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        // CLANCY_FED_GPU_UPLOAD is the larp 4.7 name for the same mechanism.
        // Both set and disagreeing used to ignore the alias in silence.
        let asked = std::env::var_os("CLANCY_FED_MAPPED");
        let alias = std::env::var_os("CLANCY_FED_GPU_UPLOAD");
        if let (Some(a), Some(b)) = (&asked, &alias)
            && clancy_core::switch::flag_in("CLANCY_FED_MAPPED", Some(a), true)
                != clancy_core::switch::flag_in("CLANCY_FED_GPU_UPLOAD", Some(b), true)
        {
            tracing::warn!("CLANCY_FED_MAPPED and CLANCY_FED_GPU_UPLOAD disagree; CLANCY_FED_MAPPED wins");
        }
        let on = match (&asked, &alias) {
            (Some(_), _) => clancy_core::switch::flag_in("CLANCY_FED_MAPPED", asked.as_deref(), true),
            (None, Some(_)) => clancy_core::switch::flag_in("CLANCY_FED_GPU_UPLOAD", alias.as_deref(), true),
            (None, None) => true,
        };
        tracing::info!(on, "perf: the fed graphics heap in card memory the CPU maps (CLANCY_FED_MAPPED / CLANCY_FED_GPU_UPLOAD)");
        on
    })
}

/// Opt-in (`CLANCY_GEOMETRY_WHOLE=1`, from larp 4.7): streamed geometry's
/// buffers committed whole rather than mapped tile by tile, where the card
/// has room. A mapping is an operation on the graphics queue that the copy
/// queue then waits for, so a piece taken or given back stalls both queues
/// while the title streams a new part of the map in.
#[inline]
pub(crate) fn geometry_whole() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_GEOMETRY_WHOLE", "streamed geometry committed whole (CLANCY_GEOMETRY_WHOLE)", false)
}

/// Opt-in (`CLANCY_POOL_NATIVE=1`, the vodka/rdna semantics): the stream
/// budget scales only the title's category budgets, and its total pool
/// budget stays native (`crate::pager` `lower_budget`). The pool also
/// admits loads the category fit cannot thin (geometry, material and LOD
/// the title must have); a lowered pool refuses those dry while driving,
/// where no loan runs, and they retry behind the geometry already in.
/// The categories still hold mip admission to the asked target.
#[inline]
pub(crate) fn pool_native() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_POOL_NATIVE", "native total pool, categories only scaled (CLANCY_POOL_NATIVE)", false)
}

/// The DXGI budget, in bytes, from which [`geometry_whole`] is worth
/// it when the adapter reports no dedicated memory. V3.6: the gate
/// is the adapter's dedicated memory (12 GiB+, latched once in
/// `crate::sparse`); the volatile budget fell below this in the
/// world on the RX 9070 and silently disarmed the flag mid-session.
pub(crate) const GEOMETRY_WHOLE_BUDGET: u64 = 15 << 30;

/// Fed-heap staging copy coalescing (`CLANCY_HEAP_COALESCE`, from larp 4.7):
/// on as the fork already coalesced contiguous arena copies; `=0` turns it
/// off for A/B.
#[inline]
pub(crate) fn heap_coalesce() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HEAP_COALESCE", "fed graphics heap staging copy coalescing", true)
}

/// Whether to install the title's native fence wait detour on supported builds.
pub fn opt_fence_wait() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_OPT_FENCE_WAIT", "title fence wait", true)
}

/// Buffer objects' and taken buffers' copies in card memory the CPU maps,
/// written at the title's events (`CLANCY_BUFOBJ_MAPPED`, on unless `0` /
/// `off`; `crate::shadow` `upload_mapped_for`): no upload memory, no copy
/// on the copy queue, no host queue waiting for one. Where the host has no
/// such memory the copies stay. Measured on an RX 7800 XT, the first two
/// minutes in the world (10/12): the card idle behind the copy queue 0.33
/// -> 0.003 ms a frame, preparing 1.65 -> 1.22 ms a frame; at 1280x720 fps
/// 37.70-38.22 against 38.66-39.83, P99 41.6-42.3 against 37.9-39.9; at
/// 2560x1440 median 34.1-34.9 against 33.5-33.6 ms; debug layer clean,
/// captures the same; ~700 MB of card memory.
#[inline]
pub(crate) fn bufobj_mapped() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(
        &ON,
        "CLANCY_BUFOBJ_MAPPED",
        "buffer objects' and taken buffers' copies in card memory the CPU maps (CLANCY_BUFOBJ_MAPPED)",
        true,
    )
}

/// Off by default (`CLANCY_OPT_SKIP_UNTOUCHED_LISTS=1` turns it on): on the
/// standard script on an RX 7800 XT, the first two minutes in the world ran at
/// 39.1 to 40.6 ms a frame with it and 35.5 to 36.4 ms without, in the same
/// scene (6,200 to 6,900 draws a frame); 1.3.2 ran at 36.0 to 38.4 ms there.
#[inline]
pub(crate) fn opt_skip_untouched_lists() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_OPT_SKIP_UNTOUCHED_LISTS", "perf: skip submitting untouched title command lists (CLANCY_OPT_SKIP_UNTOUCHED_LISTS)", false)
}

/// Off by default (`CLANCY_OPT_MADE_READY=1` turns it on): a draw that
/// reads a title slot whose host slot was already made from the record
/// it still holds answers from the heap's lock-free `made_ready` key
/// (`descriptor::host::HostHeap::make_from`) instead of taking the
/// slot's stripe lock. Every slot mutation zeroes the key with a
/// release store before it touches the slot, and the key is published
/// with a release store only once the slot is fully made, so a hit
/// linearizes before any mutation that follows it. Off, the array is
/// not even allocated and the locked path is the only one.
#[inline]
pub(crate) fn opt_made_ready() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_OPT_MADE_READY", "perf: lock-free made-slot check for draws (CLANCY_OPT_MADE_READY)", false)
}

/// Off by default (`CLANCY_OPT_SUBMIT_COALESCE=1` turns it on): the
/// submission's graphics-queue pre-sends (texture-object uploads, alias
/// pool initialisations, mip and texture-event uploads, readback bytes
/// up) are recorded as ever, in the same order, but their closed lists
/// go to the queue in one `ExecuteCommandLists` call just before the
/// copy fence is signalled, instead of one call each. Nothing else
/// moves: the tile mappings, the card copies, the sends signal and the
/// title's lists keep their places behind them, and the card clock is
/// signalled once behind the merged call. Off, each pre-send executes
/// where it always did.
#[inline]
pub(crate) fn opt_submit_coalesce() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_OPT_SUBMIT_COALESCE", "perf: graphics pre-sends in one ExecuteCommandLists (CLANCY_OPT_SUBMIT_COALESCE)", false)
}

/// Texture events' upload arenas (`crate::texevents`), opt-in
/// (`CLANCY_UPLOAD_ARENA_SHARED=1` or `on`; ported from the vodka
/// launcher, where it is on by default — here off until measured):
/// one thread makes the next arena while the others short of room wait
/// for it (bounded), and arenas made and not needed are kept as spares
/// for the next cut short of room. Off: every thread short of room
/// makes an arena of its own and all but one are let go, as before.
#[inline]
pub(crate) fn upload_arena_shared() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_UPLOAD_ARENA_SHARED", "perf: shared texture upload arenas (CLANCY_UPLOAD_ARENA_SHARED)", false)
}

/// Refill spare upload arenas in the background once a quarter of the
/// arena is used (`crate::texevents` `make_ahead`), opt-in
/// (`CLANCY_UPLOAD_ARENA_AHEAD=1` or `on`). Inert without
/// [`upload_arena_shared`]: spares are only kept and taken there.
#[inline]
pub(crate) fn upload_arena_ahead() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_UPLOAD_ARENA_AHEAD", "perf: background texture upload arena refill (CLANCY_UPLOAD_ARENA_AHEAD)", false)
}

/// GPU detiling of streamed BC mips (`crate::detile_gpu`), opt-in
/// (`CLANCY_GPU_DETILE=1` or `on`; ported from the vodka launcher,
/// where it is on by default — here off until measured): an eligible
/// mip's raw tiled bytes are detiled by a compute pass into a scratch
/// arena instead of by the CPU worker, and the drain copies from
/// there. Every refusal (flag off, ineligible layout, no pass, no
/// scratch room) falls back to the CPU detile.
#[inline]
pub(crate) fn gpu_detile() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_GPU_DETILE", "perf: GPU detile of streamed mips (CLANCY_GPU_DETILE)", false)
}

/// Wide GPU detile eligibility (`CLANCY_DETILE_WIDE=1`, opt-in; inert
/// without [`gpu_detile`]): the scratch pool grows from 2 arenas of
/// 8 MiB, created one at a time, to 4 of 16 MiB created concurrently,
/// 2D array mips are eligible (the caller already hands over one
/// slice's source), and the small-mip floor drops from 64 KiB to
/// 16 KiB (`crate::detile_gpu`). Tail, XOR, linear and every other
/// refusal still fall back to the CPU detile, as does any wide
/// refusal. Off: the narrow eligibility and pool, exactly as before.
/// Runtime-only in the warm manifest, like `CLANCY_GPU_DETILE`:
/// toggling it for an A/B does not cool the manifest.
#[inline]
pub(crate) fn detile_wide() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DETILE_WIDE", "perf: wide GPU detile eligibility (CLANCY_DETILE_WIDE)", false)
}

/// Small GPU detile floor (`CLANCY_DETILE_SMALL=1`, opt-in; inert
/// without [`detile_wide`]): the wide small-mip floor drops from
/// 16 KiB to 4 KiB (`crate::detile_gpu`), so the mips the V2.11 log
/// counted refused `small` (15.3% of attempts, 803 MiB) detile on the
/// GPU instead of a CPU worker. Whether a dispatch that small beats
/// the CPU detile it replaces is the A/B: preparing/P95 and the
/// `small` refusal count, same route. Off: the 16 KiB wide floor,
/// exactly as before. Runtime-only in the warm manifest, like
/// `CLANCY_DETILE_WIDE`: toggling it does not cool the manifest.
#[inline]
pub(crate) fn detile_small() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DETILE_SMALL", "perf: small GPU detile floor 4 KiB with wide (CLANCY_DETILE_SMALL)", false)
}

/// Batched detile dispatch state (`CLANCY_DETILE_BATCH_STATE=1`,
/// opt-in; inert without [`gpu_detile`]): a run of GPU detile
/// dispatches in `Host::mips_send` sets the compute root signature
/// and pipeline once for the run instead of once per dispatch
/// (`crate::detile_gpu::record_dispatches`). Nothing between the
/// dispatches of a run changes either, and the list is left in the
/// same state as the per-dispatch sets left it, so the recorded work
/// is the same with fewer recording calls. Off: per dispatch, as
/// before. Runtime-only in the warm manifest, like
/// `CLANCY_GPU_DETILE`: toggling it does not cool the manifest.
#[inline]
pub(crate) fn detile_batch_state() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DETILE_BATCH_STATE", "perf: detile dispatch state once a run (CLANCY_DETILE_BATCH_STATE)", false)
}

/// 8x8 GPU detile workgroups (`CLANCY_DETILE_TILE8=1`, opt-in; inert
/// without [`gpu_detile`]): the detile compute shader runs
/// `[numthreads(8, 8, 1)]` with a `div_ceil` dispatch on both axes
/// instead of `[numthreads(64, 1, 1)]` one workgroup row at a time
/// (`crate::detile_gpu`), for 2D locality in the tiled source and no
/// wasted threads on narrow mips. The choice is made once, when the
/// detile pass is created, and the dispatch follows the pass, so the
/// shader and its dispatch can never disagree. Off: the 64x1 shader
/// and dispatch, exactly as before. Runtime-only in the warm
/// manifest, like `CLANCY_GPU_DETILE`: toggling it does not cool the
/// manifest.
#[inline]
pub(crate) fn detile_tile8() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DETILE_TILE8", "perf: GPU detile 8x8 workgroups (CLANCY_DETILE_TILE8)", false)
}

/// Job-list GPU detile (`CLANCY_DETILE_JOBLIST=1`, opt-in; inert
/// without [`gpu_detile`]): a run of GPU detile dispatches in
/// `Host::mips_send` whose pieces share one source upload arena and
/// one scratch arena records as one compute dispatch over a job
/// table instead of one dispatch (26 root constants and two root
/// views) per piece (`crate::detile_gpu::record_dispatches`). The
/// addressing inside each job is the per-piece shader's, so the
/// bytes written are the same; a segment that cannot form a job
/// list (too few pieces, split arenas, no table room) records per
/// piece exactly as before. Off: per piece, as before.
/// Runtime-only in the warm manifest, like `CLANCY_GPU_DETILE`:
/// toggling it does not cool the manifest.
#[inline]
pub(crate) fn detile_joblist() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DETILE_JOBLIST", "perf: GPU detile job-list dispatch per run segment (CLANCY_DETILE_JOBLIST)", false)
}

/// Grouped job-list detile (`CLANCY_DETILE_JOBLIST_GROUP=1`, opt-in;
/// inert without [`detile_joblist`]): segments of one run that share
/// the same source/scratch arena pair but are separated by another
/// arena pair record as one job list instead of one per segment
/// (`crate::detile_gpu::record_dispatches`), so an arena rolling
/// A-B-A costs two dispatches, not three, and two too-small A
/// segments can together reach the job-list floor. The caller's
/// contract already allows every dispatch of a run to precede the
/// first copy (footprints never overlap, copy order is kept), so
/// only the dispatch order inside the run changes; each job record
/// is the per-piece addressing unchanged. A group that cannot form
/// a job list falls back to its own segments, then per piece,
/// exactly as without grouping. Off: maximal consecutive segments,
/// as before. Runtime-only in the warm manifest, like
/// `CLANCY_DETILE_JOBLIST`.
#[inline]
pub(crate) fn detile_joblist_group() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DETILE_JOBLIST_GROUP", "perf: GPU detile job-list grouping across arena rolls (CLANCY_DETILE_JOBLIST_GROUP)", false)
}

/// Small-segment job-list detile (`CLANCY_DETILE_JOBLIST_SMALL=1`,
/// opt-in; inert without [`detile_joblist`]): the job-list floor
/// drops from 4 pieces to 2, so segments of 2-3 pieces record as
/// one dispatch over a job table instead of per piece. The log of
/// 17/12 had 44% of segments falling back `too_small` at the
/// floor of 4; a segment of 1 still records per piece (a table
/// for one piece saves no dispatch). Same kernel, table and
/// lifetime as segments of 4+; only the minimum changes, and the
/// fallback counters gain a 1/2/3-piece histogram so the capture
/// is proved in the log. Cost: one job table per small segment.
/// Off: floor of 4, as before. Runtime-only in the warm manifest.
#[inline]
pub(crate) fn detile_joblist_small() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DETILE_JOBLIST_SMALL", "perf: GPU detile job-list floor of 2 pieces (CLANCY_DETILE_JOBLIST_SMALL)", false)
}

/// Job-list record via groupshared (`CLANCY_DETILE_JOBLIST_LDS=1`,
/// opt-in; inert without [`detile_joblist`]): the job-list kernel
/// loads its 32-word job record once per workgroup into LDS
/// (thread 0 finds the job, threads 0-31 load one word each, two
/// barriers before any return) instead of every one of the 64
/// threads repeating the same binary search and ~22 uniform
/// `jobs.Load`s to move one element. Same dispatch, table and
/// bytes written; the device gate runs the LDS source byte for
/// byte against the CPU detile. If the AMD driver already
/// scalarizes the uniform loads this can be neutral -- the
/// toggle/A/B decides. Off: the current shader, exactly.
/// Runtime-only in the warm manifest.
#[inline]
pub(crate) fn detile_joblist_lds() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DETILE_JOBLIST_LDS", "perf: GPU detile job-list record via groupshared (CLANCY_DETILE_JOBLIST_LDS)", false)
}

/// Bounded upload heap reserve (`crate::heaps`), opt-in
/// (`CLANCY_UPLOAD_HEAP_RETAIN=1` or `on`; ported from the vodka
/// launcher, where it is on by default — here off until measured):
/// empty upload heaps are kept across bursts up to a byte cap, trimmed
/// once a second under memory pressure or after idle time. Off: one
/// spare per kind, as before.
#[inline]
pub(crate) fn upload_heap_retain() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_UPLOAD_HEAP_RETAIN", "perf: bounded upload heap reserve (CLANCY_UPLOAD_HEAP_RETAIN)", false)
}

/// One heap creation per kind at a time (`crate::heaps`), opt-in
/// (`CLANCY_HEAP_GROW_ONE=1` or `on`; ported from the vodka launcher,
/// where it is on by default — here off until measured): misses of a
/// kind serialize and recheck for room, and upload heaps are made ahead
/// in the background when room runs low. Off: two takes short of room
/// can make a heap each, as before.
#[inline]
pub(crate) fn heap_grow_one() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HEAP_GROW_ONE", "perf: one heap creation per kind at a time, upload heaps ahead (CLANCY_HEAP_GROW_ONE)", false)
}

/// Views start at the first level with bytes (`crate::texevents`),
/// opt-in (`CLANCY_FILLED_LEVELS=1` or `on`; ported from the vodka
/// launcher, where it is on by default — here off until Diego's visual
/// A/B): a placed texture whose finer levels were not there shows from
/// the first level whose bytes were, its slots remade when that level
/// changes, and its memory re-read as levels arrive. Anti-pop-in/black.
#[inline]
pub(crate) fn filled_levels() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_FILLED_LEVELS", "perf: views start at the first level whose bytes are there (CLANCY_FILLED_LEVELS)", false)
}

/// Host textures made ahead of the drain (`crate::mips`,
/// `crate::texevents` `Early`), opt-in (`CLANCY_EARLY_TEXTURES=1` or
/// `on`; ported from the vodka launcher, where it is on by default —
/// here off until measured): a dedicated thread makes queued mip
/// textures early, bounded by undrained count, so the drain does not
/// pay creation inline.
#[inline]
pub(crate) fn early_textures() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_EARLY_TEXTURES", "perf: host textures made ahead of the drain (CLANCY_EARLY_TEXTURES)", false)
}

/// Host textures given to the early makers at creation
/// (`CLANCY_EARLY_AT_CREATION=1`, opt-in; inert without
/// [`early_textures`]): a change's or loaded texture's `Hosted` is
/// queued for early making when it is created, before its reads land
/// and detile, and the exchange/loaded queues give theirs too
/// (`crate::mips`), instead of only when an upload is queued after
/// the detile. The drain then finds the texture made instead of
/// paying its creation inline. Bounded by the same undrained cap;
/// the cost it can add is placed-heap pressure earlier in a burst.
/// Off: early making only from the upload queue, as before.
/// Runtime-only in the warm manifest, like `CLANCY_EARLY_TEXTURES`.
#[inline]
pub(crate) fn early_at_creation() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_EARLY_AT_CREATION", "perf: host textures made ahead from creation (CLANCY_EARLY_AT_CREATION)", false)
}

/// `CLANCY_EARLY_THREADS=<1..8>`: how many dedicated threads make host
/// textures ahead of the drain (`crate::mips`), for an A/B on another
/// CPU. Unset is the 2 of before; inert without [`early_textures`].
/// Runtime-only in the warm manifest.
pub(crate) fn early_threads() -> u64 {
    static N: OnceLock<u64> = OnceLock::new();
    *N.get_or_init(|| {
        let n = parse_early_threads(std::env::var("CLANCY_EARLY_THREADS").ok().as_deref());
        tracing::info!(n, "perf: early texture maker threads (CLANCY_EARLY_THREADS)");
        n
    })
}

fn parse_early_threads(raw: Option<&str>) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(2, |n| n.clamp(1, 8))
}

/// `CLANCY_EARLY_MOST=<512..8192>`: how many host textures made early may
/// wait undrained before the makers hold back (`crate::mips`), for an A/B
/// without recompiling. Unset is 4096 with [`early_at_creation`] on --
/// queueing from creation fills the old 2048 cap in a burst and the rest
/// falls back to the drain (held back 1024 times in the 14/12/2026
/// session) -- and the 2048 of before without it; a value outside the
/// range is clamped, junk reads as unset. Inert without
/// [`early_textures`]; rollback is `CLANCY_EARLY_MOST=2048`. A higher cap
/// makes placed textures further ahead of the drain, so it can trade a
/// creation hitch for placed-heap/VRAM pressure earlier in a burst.
/// Runtime-only in the warm manifest, like the rest of the early family:
/// where bytes wait, never a description.
pub(crate) fn early_most() -> u64 {
    static N: OnceLock<u64> = OnceLock::new();
    *N.get_or_init(|| {
        let n = parse_early_most(
            std::env::var("CLANCY_EARLY_MOST").ok().as_deref(),
            early_at_creation(),
        );
        tracing::info!(n, "perf: early textures undrained cap (CLANCY_EARLY_MOST)");
        n
    })
}

fn parse_early_most(raw: Option<&str>, at_creation: bool) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(if at_creation { 4096 } else { 2048 }, |n| n.clamp(512, 8192))
}

/// Partitioned mip-handle drain recording (`CLANCY_MIPS_PARTITION=1`,
/// opt-in): `Host::mips_send` records a drain's queued ops grouped
/// by kind -- GPU uploads, uploads, card copies, shows -- stable
/// within a kind, instead of in queue order, so the GPU uploads form
/// one batched run and each phase's barriers go in one call. A pure
/// safety check on the ops' writes and reads keeps the queue order
/// whenever grouping could change what a copy reads or which write
/// wins. Off: queue order, exactly as before. Runtime-only in the
/// warm manifest: toggling it for an A/B does not cool the manifest.
#[inline]
pub(crate) fn mips_partition() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_MIPS_PARTITION", "perf: mip drain recorded in kind phases (CLANCY_MIPS_PARTITION)", false)
}

/// Bounded mip-handle drain (`CLANCY_MIPS_DRAIN=1`, opt-in): the mip
/// handles' queue (`crate::mips::take`) is drained under the same
/// knobs as the texture events' drain -- `CLANCY_DRAIN_CAP_MB`,
/// `CLANCY_DRAIN_BUDGET_MS`, `CLANCY_DRAIN_DEADLINE`,
/// `CLANCY_DRAIN_PRIO` and `CLANCY_TEX_AGE` -- in whole groups per
/// handle (a change's uploads, copies and shows are never split),
/// the rest waiting for the next submission instead of one drain
/// recording everything queued. The knobs are shared with the
/// events' drain, which runs after this one in the same submission,
/// so a cap or budget can be spent up to twice a submission until
/// calibrated. Off: everything queued is taken, as before, and the
/// queue carries no metadata. Runtime-only in the warm manifest.
#[inline]
pub(crate) fn mips_drain() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_MIPS_DRAIN", "perf: mip drain under the drain cap/budget/deadline (CLANCY_MIPS_DRAIN)", false)
}

/// Two-segment kept-mip eviction (`CLANCY_KEPT_LRU2=1`, opt-in, V3
/// Sprint 1): a kept texture with proven reuse (a kept hit) or a long
/// shown spell enters the protected segment and is dropped only after
/// the probation segment, or once protected passes three quarters of
/// the kept limit (`crate::mips` Store). "Visible" is a proxy (reuse +
/// shown frames), not frustum visibility. Off: the plain
/// least-recently-kept order, exactly as before. Runtime-only in the
/// warm manifest: toggling it for an A/B does not cool the manifest.
#[inline]
pub(crate) fn kept_lru2() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_KEPT_LRU2", "perf: kept mip textures in two LRU segments (CLANCY_KEPT_LRU2)", false)
}

/// Kept-mip ceiling raised for a 16 GiB-class card
/// (`CLANCY_KEPT_AUTO=1`, opt-in): a floor of a quarter of the
/// card-memory target, clamped to 3072..4096 MiB, over the
/// target-derived ceiling (`crate::mips` `kept_limit_with_auto`).
/// V3.8: it no longer overrides an explicit `CLANCY_KEPT_MIPS_MB`
/// cap -- the cap is a real ceiling, and a bigger kept cache is
/// asked for by writing the bigger cap. With a cap set this flag
/// does nothing. Runtime-only in the warm manifest.
#[inline]
pub(crate) fn kept_auto() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_KEPT_AUTO", "perf: kept mip ceiling raised on a 16 GiB-class card (CLANCY_KEPT_AUTO)", false)
}

/// Small-mip GPU detile in an aggregated lot (`CLANCY_DETILE_BATCH_SMALL=1`,
/// opt-in, V3 Sprint 1; inert without [`gpu_detile`]): pieces refused
/// only by the small floor detile on the GPU with the floor lifted,
/// but only when one `detile` call's such pieces form a lot of at
/// least four pieces and at least the current floor in aggregate
/// (`crate::mips::detile`, `crate::detile_gpu::prepare_batch_small`).
/// Every other refusal, and any failed preparation, falls back to the
/// CPU detile piece by piece as before. Off: the floor as before.
/// Runtime-only in the warm manifest.
#[inline]
pub(crate) fn detile_batch_small() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DETILE_BATCH_SMALL", "perf: small GPU detile mips in an aggregated lot (CLANCY_DETILE_BATCH_SMALL)", false)
}

/// Mip uploads on the copy queue (`CLANCY_MIPS_COPY_QUEUE=1`, opt-in):
/// a drain's uploads whose texture no other op of the drain touches
/// (`crate::host::copy_queue_candidates`, the whole-drain form of
/// the per-chunk count) route to the copy queue in three phases --
/// graphics to COMMON, copies, graphics COMMON to rest -- where
/// their aggregate footprint reaches the byte gate
/// (`crate::host::MIPS_COPY_MIN_BYTES`). Below the gate, and under
/// `CLANCY_MIPS_PARTITION`, they record on the graphics list exactly
/// as before; the eligible counts are kept either way. The
/// collected pre-sends (`CLANCY_OPT_SUBMIT_COALESCE`) are flushed
/// explicitly before the graphics-to-copy signal and collecting
/// resumes after it. Off: the graphics list, exactly as before.
/// Runtime-only in the warm manifest.
#[inline]
pub(crate) fn mips_copy_queue() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_MIPS_COPY_QUEUE", "perf: mip uploads on the copy queue over the byte gate (CLANCY_MIPS_COPY_QUEUE)", false)
}

/// Upload-queue latency counters (`CLANCY_UPLOAD_LATENCY_STATS=1`,
/// opt-in, vodkafps-c): routed mip drains stamp the copy-fence
/// value the graphics queue waits for and later drains poll it, so
/// the log can say the routed fence latency (an upper bound,
/// polled per drain), the eligible work the byte gate or
/// partitioning left on the graphics list, the copy backlog, and
/// the camera-speed distribution the speed thresholds are judged
/// against (`crate::uploadqueue`). Counters only: no routing,
/// order, budget or pipeline change with it on, so it can ride on
/// both sides of an A/B. Off: the host never samples the camera
/// or reads a clock for it. Runtime-only in the warm manifest.
#[inline]
pub(crate) fn upload_latency_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_UPLOAD_LATENCY_STATS", "perf: upload copy-queue latency counters (CLANCY_UPLOAD_LATENCY_STATS)", false)
}

/// Velocity-adaptive mip drain (`CLANCY_MIPS_SPEED_PREFETCH=1`,
/// opt-in, vodkafps-c): while the title camera's EMA speed counts
/// as fast (`crate::uploadqueue`, hysteresis, uncalibrated world
/// units), the copy-queue byte gate drops to a quarter
/// (`crate::uploadqueue::FAST_GATE_BYTES`, inert without
/// `CLANCY_MIPS_COPY_QUEUE`) and a set drain budget
/// (`CLANCY_MIPS_DRAIN` + `CLANCY_DRAIN_BUDGET_MS`) doubles, so
/// queued uploads record earlier and more of them leave the
/// graphics list while moving fast. It is not spatial prefetch:
/// queued mip ops carry no world position to choose by. Off: the
/// gate and budget are exactly as before. Runtime-only.
#[inline]
pub(crate) fn mips_speed_prefetch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_MIPS_SPEED_PREFETCH", "perf: velocity-adaptive mip drain gate/budget (CLANCY_MIPS_SPEED_PREFETCH)", false)
}

/// Visible mip groups prioritized in bounded drain (`CLANCY_MIPS_VISIBLE_PRIO=1`,
/// opt-in): under `CLANCY_MIPS_DRAIN`, groups whose handle currently has at least
/// one live slot in the descriptor registry (`crate::texevents::visible_handles`)
/// go ahead of invisible refills/shrinks while keeping FIFO head progress
/// (anti-starvation). Runtime-only in the warm manifest.
#[inline]
pub(crate) fn mips_visible_prio() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_MIPS_VISIBLE_PRIO", "visible mip groups prioritized in bounded drain", false)
}

/// Expected-texture boost (`CLANCY_MIPS_EXPECTED_BOOST=1`, opt-in,
/// V3.4, after the Mangrove/VIr idea): under `CLANCY_MIPS_DRAIN`,
/// mip groups are tiered -- visible placeholder first, then visible
/// refill, then invisible first copy, then the rest -- with slot
/// count and a 32-frame age escalation breaking ties, and the order
/// applies even without a cap/budget (recording order), where
/// `CLANCY_MIPS_VISIBLE_PRIO` alone is inert. Head-of-queue
/// anti-starvation and per-handle order stay. Runtime-only.
#[inline]
pub(crate) fn mips_expected_boost() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_MIPS_EXPECTED_BOOST", "perf: expected-texture boost tiers in mip drain (CLANCY_MIPS_EXPECTED_BOOST)", false)
}

/// Partial-overlap copy trim (`CLANCY_COPY_TRIM=1`, opt-in, V3.4,
/// after the larp-amd-enhanced `copy_trim` idea): copy-queue copies
/// are planned as disjoint segments, each destination byte written
/// once by the last copy covering it, so partially overlapping
/// copies collapse into one run instead of extra runs/barriers with
/// dead bytes. Fail-closed to the old planner on empty/overflowing
/// spans, source==destination aliasing or segment explosion.
/// Runtime-only in the warm manifest.
#[inline]
pub(crate) fn copy_trim() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_COPY_TRIM", "perf: partial-overlap copy trim on the copy queue (CLANCY_COPY_TRIM)", false)
}

/// Mip read buffers from a pool of reused blocks (`crate::mips`
/// `Memory::for_read`), opt-in (`CLANCY_MIPS_READ_POOL=1` or `on`;
/// ported from larp 4.7 `LARP_MIPS_READ_POOL`, where it is on by
/// default -- here off until measured): a read's transient buffer
/// takes a power-of-two block an earlier buffer gave back instead of
/// allocating and zeroing megabytes on the read's thread (14 ms in
/// one frame of a 4.7 trace, under the handles' lock). Reused blocks
/// are not cleared: the storage queue writes every byte of a
/// request's destination, those its decode does not reach as zeros
/// (`clancy_hle` dstorage `into_destination`), and a buffer is read
/// only once every byte of it has landed from requests that did not
/// fail. Off: zeroed bytes of their own, freed at the end, as before.
#[inline]
pub(crate) fn mips_read_pool() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_MIPS_READ_POOL", "perf: pooled mip read buffers (CLANCY_MIPS_READ_POOL)", false)
}

/// Release instrumentation of the preparing/drain (`CLANCY_PREP_TIMES=1`,
/// opt-in): counters in `crate::texevents` (uploads/bytes read by the
/// texture thread against the drain, take time, queue depth, the
/// texture_send parts) said in the log every 1,000 submissions, and the
/// submit stages timed as with `CLANCY_SUBMIT_TIMES`. Off: one OnceLock
/// load per event/submission, no clock read. It is in the manifest's
/// runtime-only list, so toggling it does not cool the warm manifest.
#[inline]
pub(crate) fn prep_times() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_PREP_TIMES", "perf: preparing/drain instrumentation (CLANCY_PREP_TIMES)", false)
        || heap_probe()
}

/// Heap-buffer pass split probe (`CLANCY_HEAP_PROBE=1`, opt-in, default
/// off): `crate::heap_probe` counts collect/by_watch/resolve/spans/refresh
/// and what the pass's refreshes cost at submission, said every 256
/// passes. It also turns the preparing instrumentation on (above), so one
/// flag gives the whole picture. Runtime-only in the warm manifest, like
/// `CLANCY_PREP_TIMES`: toggling it does not cool the manifest. Off: one
/// OnceLock load per pass/submission, no clock read.
#[inline]
pub(crate) fn heap_probe() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HEAP_PROBE", "perf: heap-buffer pass split probe (CLANCY_HEAP_PROBE)", false)
}

/// Heap-buffer C++ kernel shadow (`CLANCY_HEAP_KERNEL=1`, opt-in,
/// default off): `crate::heap_kernel` mirrors `draw::Picks` per heap
/// (K0: compare only, emission stays Rust). Runtime-only, like the
/// probe. Off: the kernel is never constructed.
#[inline]
pub(crate) fn heap_kernel() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HEAP_KERNEL", "perf: heap-buffer kernel shadow (CLANCY_HEAP_KERNEL)", false)
}

/// Kernel emission (`CLANCY_HEAP_KERNEL_EMIT=1`, opt-in, default off,
/// needs `CLANCY_HEAP_KERNEL=1`): K1 -- candidates from the kernel's
/// watch-interval index and refreshes from its bulk spans, with the
/// Rust `Picks` shadow as same-pass fallback on any divergence.
#[inline]
pub(crate) fn heap_kernel_emit() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HEAP_KERNEL_EMIT", "perf: heap-buffer kernel emission (CLANCY_HEAP_KERNEL_EMIT)", false)
}

/// K2 skip-by-version shadow (`CLANCY_HEAP_K2_SHADOW=1`, opt-in,
/// default off): `crate::heap_k2shadow` classifies every refresh
/// dirty/clean/ineligible and oracles the would-skip class against
/// the real update, skipping nothing. Runtime-only, like the probe.
/// Off: one OnceLock load per pass/submission/owned use, no clock.
#[inline]
pub(crate) fn heap_k2_shadow() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HEAP_K2_SHADOW", "perf: heap K2 dirty/clean shadow (CLANCY_HEAP_K2_SHADOW)", false)
}

/// Hold without the double clone (`CLANCY_HEAP_HOLD_MOVE=1`,
/// opt-in; inert without kernel emission): the K1 pass drains
/// the kernel spans by value, so a plain-owned copy's `Arc`
/// moves into the hold set instead of being cloned a second
/// time (~5.9k clones + decrements a pass in the 17/12 log),
/// and kernel candidates skip the sort/dedup the kernel
/// already did. Same hold set, order and refreshes; judged by
/// the probe's refresh_us and picked_ms on the same route.
/// Off: clone + sort, as before. Runtime-only.
#[inline]
pub(crate) fn heap_hold_move() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HEAP_HOLD_MOVE", "perf: heap hold moves spans, no double clone (CLANCY_HEAP_HOLD_MOVE)", false)
}

/// Card-passes line at info (`CLANCY_CARD_PASSES_LOG=1`,
/// opt-in, counting only): the hash/compare passes over copies
/// in the card's memory, today a debug line, said at info so
/// the diagnostic set can judge the CARD_FETCH dispatch volume
/// before any redesign. Runtime-only.
#[inline]
pub(crate) fn card_passes_log() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_CARD_PASSES_LOG", "perf: card hash/compare passes line at info (CLANCY_CARD_PASSES_LOG)", false)
}

/// Hybrid UM shadow counter (`CLANCY_HYBRID_UM_SHADOW=1`,
/// opt-in, default off, counting only): at a sampled
/// readback object's landing (V4.15: 1 in every
/// [`hybrid_um_shadow_every`], 16 by default -- the dense
/// area measured 0.5 ms/frame average and 6.4 ms/frame at
/// the peak for a question already answered, all of it
/// inside the alive lock), `crate::copyback::readbacks`
/// classifies the incoming ranges in 256-byte chunks
/// against title memory (unchanged/changed ranges and
/// bytes) and times the ownership verification (alive +
/// `seq` stable), then writes every range exactly as
/// before -- nothing is skipped, reused or reordered. It
/// measures whether a Hybrid-UM-style
/// send-only-changed-ranges piece could ever pay here.
/// The log line declares the sampling; its per-frame
/// figures are the sampled landings' own (the verification
/// cost is what was actually paid), not extrapolated.
/// Runtime-only. Off: one OnceLock load per landing, no
/// clock, no compare.
#[inline]
pub(crate) fn hybrid_um_shadow() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HYBRID_UM_SHADOW", "perf: Hybrid UM readback shadow counter, log only (CLANCY_HYBRID_UM_SHADOW)", false)
}

/// The Hybrid UM shadow's sampling step
/// (`CLANCY_HYBRID_UM_SHADOW_EVERY`, default 16, clamped
/// 1..=1024; 1 classifies every landing, as V4.14 did).
/// Behind the same switch: the launcher sets only
/// `CLANCY_HYBRID_UM_SHADOW`, `extra` may override the step
/// (last word). Runtime-only.
#[inline]
pub(crate) fn hybrid_um_shadow_every() -> u64 {
    static EVERY: OnceLock<u64> = OnceLock::new();
    *EVERY.get_or_init(|| {
        let every = parse_hybrid_every(
            std::env::var("CLANCY_HYBRID_UM_SHADOW_EVERY").ok().as_deref(),
        );
        tracing::info!(
            every,
            "perf: Hybrid UM shadow sampling, 1 in every {every} landings (CLANCY_HYBRID_UM_SHADOW_EVERY)"
        );
        every
    })
}

/// `CLANCY_HYBRID_UM_SHADOW_EVERY`'s value. Pure.
fn parse_hybrid_every(value: Option<&str>) -> u64 {
    value
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&n| (1..=1024).contains(&n))
        .unwrap_or(16)
}

/// Resolve without the unchanged-slot clone
/// (`CLANCY_HEAP_RESOLVE_NO_CLONE=1`, opt-in; inert without the
/// kernel): the tuple queued to the C++ kernel is cloned only
/// for a slot that changed, not for every named slot. Same
/// queued set and order; judged by the probe's resolve split
/// and picked_ms. Off: clone first, as before. Runtime-only.
#[inline]
pub(crate) fn heap_resolve_no_clone() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HEAP_RESOLVE_NO_CLONE", "perf: heap resolve clones only changed slots (CLANCY_HEAP_RESOLVE_NO_CLONE)", false)
}

/// Span checksum computed once (`CLANCY_HEAP_CHECKSUM_ONCE=1`,
/// opt-in; inert without the kernel): the Rust checksum is
/// cached inside the published-spans snapshot and the kernel
/// checksum is fused into its emit loop. The compare still
/// runs every pass; judged by spans_us and divergence 0.
/// Off: two checksum passes a pass, as before. Runtime-only.
#[inline]
pub(crate) fn heap_checksum_once() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HEAP_CHECKSUM_ONCE", "perf: heap span checksum once (CLANCY_HEAP_CHECKSUM_ONCE)", false)
}

/// Heap span compare sampled
/// (`CLANCY_HEAP_COMPARE_EVERY=<n>`, opt-in; 1/absent = every
/// pass): with kernel emission on, the Rust snapshot and both
/// checksums are built only 1 pass in every n and the kernel
/// spans are trusted between samples. A divergence is then
/// detected up to n-1 passes late; the sampled pass still
/// falls back that same pass and disables the kernel.
/// Runtime-only.
#[inline]
pub(crate) fn heap_compare_every() -> u64 {
    static EVERY: OnceLock<u64> = OnceLock::new();
    *EVERY.get_or_init(|| {
        let value = std::env::var("CLANCY_HEAP_COMPARE_EVERY").ok();
        let every = parse_heap_compare_every(value.as_deref());
        tracing::info!(every, "perf: heap span compare every {every} passes (CLANCY_HEAP_COMPARE_EVERY)");
        every
    })
}

/// `CLANCY_HEAP_COMPARE_EVERY`'s value. Pure.
fn parse_heap_compare_every(value: Option<&str>) -> u64 {
    value
        .and_then(|v| v.trim().parse::<u64>().ok())
        .filter(|&n| (1..=1024).contains(&n))
        .unwrap_or(1)
}

/// Card-before flight names built lazily
/// (`CLANCY_CARD_BEFORE_LAZY=1`, opt-in): the named set of
/// compute flights in the air is built only where dirty or
/// card copies actually need the touches answer, not on
/// every submission. Same order and touches. Runtime-only.
#[inline]
pub(crate) fn card_before_lazy() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_CARD_BEFORE_LAZY", "perf: card-before flight names only when needed (CLANCY_CARD_BEFORE_LAZY)", false)
}

/// Small/heap send early-out (`CLANCY_SEND_EARLY_OUT=1`,
/// opt-in): with no pieces, no owned sends and no heap
/// copies queued, return before partitioning the owned
/// list. Same sends. Runtime-only.
#[inline]
pub(crate) fn send_early_out() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_SEND_EARLY_OUT", "perf: small/heap send leaves early when empty (CLANCY_SEND_EARLY_OUT)", false)
}

/// Wide pool without the per-job wrapper
/// (`CLANCY_WIDE_LEFT_ATOMIC=1`, opt-in): a batch's remaining
/// count is an atomic the job's runner decrements, so no
/// wrapper allocation and no mutex per finished job. Same
/// jobs, same order; judged by the flush wall and preparing.
/// Off: the wrapper closure, as before. Runtime-only.
#[inline]
pub(crate) fn wide_left_atomic() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_WIDE_LEFT_ATOMIC", "perf: wide pool atomic left count (CLANCY_WIDE_LEFT_ATOMIC)", false)
}

/// Card compare hash reduced in a tree
/// (`CLANCY_CARD_COMPARE_TREE=1`, opt-in): the 64 threads sum
/// their partial hashes in shared memory by strides instead
/// of thread 0 summing serially. Same hash bits (uint sum is
/// associative); judged by the compare layer in card-times.
/// Off: the serial sum, as before. Runtime-only.
#[inline]
pub(crate) fn card_compare_tree() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_CARD_COMPARE_TREE", "perf: card compare tree reduction (CLANCY_CARD_COMPARE_TREE)", false)
}

/// Card fetch with one group barrier a piece
/// (`CLANCY_CARD_FETCH_ONE_BARRIER=1`, opt-in): the ticket
/// alternates two shared slots by iteration parity, so one
/// barrier a piece suffices. Same tickets, table and bytes;
/// judged by the fetch layer in card-times. Off: two
/// barriers, as before. Runtime-only.
#[inline]
pub(crate) fn card_fetch_one_barrier() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_CARD_FETCH_ONE_BARRIER", "perf: card fetch one barrier (CLANCY_CARD_FETCH_ONE_BARRIER)", false)
}

/// Card send-up state set once (`CLANCY_CARD_STATE_HOIST=1`,
/// opt-in): root signature and pipeline state are set on the
/// first qualifying copy of the send-up list and reused.
/// Same dispatches and order; judged by the card_before
/// stage. Off: state per copy, as before. Runtime-only.
#[inline]
pub(crate) fn card_state_hoist() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_CARD_STATE_HOIST", "perf: card send-up state hoisted (CLANCY_CARD_STATE_HOIST)", false)
}

/// Kernel C++ counters in the log
/// (`CLANCY_HEAP_KERNEL_COUNTERS=1`, opt-in, counting only):
/// per-kernel deltas of pending scanned, rebuilds, stale
/// skipped, allocations and watch pending, said on the
/// 1,000-compare line. The heap probe implies it in the
/// pass. Runtime-only.
#[inline]
pub(crate) fn heap_kernel_counters() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HEAP_KERNEL_COUNTERS", "perf: heap kernel counters in log (CLANCY_HEAP_KERNEL_COUNTERS)", false)
}

/// Mesh pipeline warm-up (`CLANCY_MESH_WARM=1`, opt-in, default off;
/// upstream Clancy 1.9.2 f3a455a053 has it on by default, here it stays
/// off until measured): a mesh pipeline a compilation worker makes in
/// play and keeps is recorded once on that worker, before it is
/// published, into a command list of its own that is closed and never
/// executed (`pipeline::make::warm_mesh`), so the driver finishes the
/// part of the compile it leaves to a pipeline's first use there and
/// not inside the title's first `DispatchMesh` with it. Runtime-only
/// in the warm manifest. Off: no list is opened and nothing changes.
#[inline]
pub(crate) fn mesh_warm() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_MESH_WARM", "perf: mesh pipeline used once on its worker (CLANCY_MESH_WARM)", false)
}

/// GPU detile refusal counters (`CLANCY_DETILE_STATS=1`, opt-in):
/// `crate::detile_gpu` counts, by reason, the mips it declines (small,
/// XOR, tail, no scratch, ...) and says the totals in the log every
/// 1,000 attempts, so widening its eligibility is measured instead of
/// guessed. Only counted while `CLANCY_GPU_DETILE` is on. Off: one
/// OnceLock load per attempt. Runtime-only in the warm manifest, like
/// `CLANCY_PREP_TIMES`: toggling it does not cool the manifest.
#[inline]
pub(crate) fn detile_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DETILE_STATS", "perf: GPU detile refusal counters (CLANCY_DETILE_STATS)", false)
}

/// Placeholder age in release (`CLANCY_TEX_AGE=1`, opt-in):
/// `crate::texevents::take` counts, by age in frames and by class
/// (first copy, whose placeholder is on screen, against a refill of a
/// texture already ready), the uploads a drain sends, their bytes,
/// mean/max age, and the oldest upload a capped drain deferred; said
/// in the log every 1,000 submissions, like `CLANCY_PREP_TIMES`. It
/// only counts: no order, cap or copy changes with it on, so the
/// deadline A/B (`CLANCY_DRAIN_DEADLINE`) is read against it. Off:
/// one OnceLock load a drain. Runtime-only in the warm manifest, like
/// `CLANCY_PREP_TIMES`: toggling it does not cool the manifest.
#[inline]
pub(crate) fn tex_age() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_TEX_AGE", "perf: placeholder age counters (CLANCY_TEX_AGE)", false)
}

/// Mip wanted-vs-shown episodes (`CLANCY_MIP_GAP=1`, opt-in, gptuse
/// F2/F4): `crate::mipgap` counts deficit episodes and time-to-sharp
/// (series T, visible subset series V), said every 1,000 submissions.
/// Counters only. Off: one OnceLock load per observation, no clock.
/// Runtime-only in the warm manifest.
#[inline]
pub(crate) fn mip_gap() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_MIP_GAP", "perf: mip wanted-vs-shown episodes (CLANCY_MIP_GAP)", false)
}

/// Top-n contents by deficit-time in the mip-gap line
/// (`CLANCY_MIP_GAP_TOP=<0..64>`, default 0 = no top; only with
/// `CLANCY_MIP_GAP=1`): for the manual car/terrain/person map, since
/// the code has no semantic class. An invalid value warns and is 0,
/// never a surprise dump. Runtime-only.
pub(crate) fn mip_gap_top() -> usize {
    static TOP: OnceLock<usize> = OnceLock::new();
    *TOP.get_or_init(|| {
        let raw = std::env::var("CLANCY_MIP_GAP_TOP").ok();
        let top = parse_mip_gap_top(raw.as_deref());
        if raw.as_deref().is_some_and(|v| !v.trim().is_empty()) && top == 0 && raw.as_deref().map(str::trim) != Some("0") {
            tracing::warn!(value = ?raw, "perf: CLANCY_MIP_GAP_TOP invalid, using 0");
        }
        tracing::info!(top, "perf: mip-gap top contents (CLANCY_MIP_GAP_TOP)");
        top
    })
}

fn parse_mip_gap_top(value: Option<&str>) -> usize {
    match value.map(str::trim) {
        None | Some("") => 0,
        Some(v) => v.parse::<usize>().ok().filter(|&n| n <= 64).unwrap_or(0),
    }
}

/// Bytes in flight by stage (`CLANCY_BYTES_FLIGHT=1`, opt-in, gptuse
/// F3): `crate::mipgap`'s photo every 1,000 submissions. Counters
/// only. Runtime-only in the warm manifest.
#[inline]
pub(crate) fn bytes_flight() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_BYTES_FLIGHT", "perf: bytes in flight by stage (CLANCY_BYTES_FLIGHT)", false)
}

/// Drain controller counters (`CLANCY_DRAIN_STATS=1`, opt-in,
/// cppnext R0): `crate::drain_stats` aggregates the adaptive cap's
/// EMA samples and cap levels (transitions, direct jumps, dwell)
/// and both drains under their caps, said every 1,000 submissions.
/// Counters only, so it rides on both sides of a drain A/B as
/// constant instrumentation; it is what makes the hysteresis and
/// EMA-sample cells decidable instead of opinable. Off: one
/// OnceLock load per drain/sample. Runtime-only in the manifest.
#[inline]
pub(crate) fn drain_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DRAIN_STATS", "perf: drain cap/EMA counters (CLANCY_DRAIN_STATS)", false)
}

/// Wait / pipeline-miss / redundant-bind / owned-copy counters
/// (`CLANCY_VODKA_STATS=1`, opt-in, vodkafps frente A):
/// `crate::vodka_stats` aggregates blocking fence/readback waits
/// per frame, synchronous against asynchronous pipeline misses,
/// binds that sent a `Set*` call against the same bind repeated,
/// and owned copies read against unread, said every 1,000
/// submissions. Counters only, so it rides on both sides of an A/B
/// as constant instrumentation. Off: one OnceLock load per hook.
/// Runtime-only in the manifest.
#[inline]
pub(crate) fn vodka_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_VODKA_STATS", "perf: wait/miss/bind/owned counters (CLANCY_VODKA_STATS)", false)
}

/// Handle groups recorded between two drain-budget checks
/// (`CLANCY_MIPS_BUDGET_CHUNK_GROUPS=<1..16>`, default 16 = the
/// behaviour there was, gptuse F5): an A/B factor, not
/// instrumentation. An invalid value warns and keeps 16, and the
/// effective value is logged (a cell whose flag never took is not a
/// cell). Runtime-only in the warm manifest.
pub(crate) fn mips_budget_chunk_groups() -> usize {
    static CHUNK: OnceLock<usize> = OnceLock::new();
    *CHUNK.get_or_init(|| {
        let raw = std::env::var("CLANCY_MIPS_BUDGET_CHUNK_GROUPS").ok();
        let chunk = parse_chunk_groups(raw.as_deref());
        if raw.as_deref().is_some_and(|v| !v.trim().is_empty()) && parse_chunk_groups_strict(raw.as_deref()).is_none() {
            tracing::warn!(value = ?raw, "perf: CLANCY_MIPS_BUDGET_CHUNK_GROUPS invalid, using 16");
        }
        tracing::info!(chunk, "perf: mip drain budget chunk groups (CLANCY_MIPS_BUDGET_CHUNK_GROUPS)");
        chunk
    })
}

fn parse_chunk_groups_strict(value: Option<&str>) -> Option<usize> {
    value?.trim().parse::<usize>().ok().filter(|&n| (1..=16).contains(&n))
}

fn parse_chunk_groups(value: Option<&str>) -> usize {
    parse_chunk_groups_strict(value).unwrap_or(16)
}

/// DirectX Dump Files probe (`CLANCY_DUMP_PROBE=1`, opt-in, gptuse
/// frente B): at device creation, `CheckFeatureSupport` for
/// `D3D12_FEATURE_DUMP_FILE` (71) is asked and the answer logged
/// (OS support, driver tier, options mask). Probe only: no overhead
/// is configured, nothing retained, no tool installed. Runtime-only.
#[inline]
pub(crate) fn dump_probe() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DUMP_PROBE", "perf: DirectX dump feature probe (CLANCY_DUMP_PROBE)", false)
}

#[cfg(test)]
mod gptuse_flag_tests {
    use super::*;

    #[test]
    fn chunk_groups_default_16_and_invalid_keeps_16() {
        assert_eq!(parse_chunk_groups(None), 16);
        assert_eq!(parse_chunk_groups(Some("")), 16);
        assert_eq!(parse_chunk_groups(Some("1")), 1);
        assert_eq!(parse_chunk_groups(Some(" 4 ")), 4);
        assert_eq!(parse_chunk_groups(Some("16")), 16);
        assert_eq!(parse_chunk_groups(Some("0")), 16);
        assert_eq!(parse_chunk_groups(Some("17")), 16);
        assert_eq!(parse_chunk_groups(Some("garbage")), 16);
    }

    #[test]
    fn mip_gap_top_defaults_off_and_caps_at_64() {
        assert_eq!(parse_mip_gap_top(None), 0);
        assert_eq!(parse_mip_gap_top(Some("8")), 8);
        assert_eq!(parse_mip_gap_top(Some("64")), 64);
        assert_eq!(parse_mip_gap_top(Some("65")), 0);
        assert_eq!(parse_mip_gap_top(Some("x")), 0);
    }
}

/// Detile-cache gate, count only (`CLANCY_DETILE_CACHE=1`, opt-in):
/// `crate::mips` counts the CPU-detiled small/tail pieces a
/// persistent detile cache would serve -- repetitions of the same
/// source bytes and geometry (the would-be cache key, hashed), the
/// CPU detile microseconds those pieces cost, and the hashing
/// microseconds the key itself costs -- and says the totals in the
/// log every 1,000 such pieces. There is no cache and no disk yet:
/// this is the measurement that decides whether one is built
/// (repetitions under 30% of the gate bytes, or detile cheaper than
/// hashing, kills it). `cpu`/`hashes` pieces are excluded, as a
/// cache would exclude them. Off: one OnceLock load a detile batch.
/// Runtime-only in the warm manifest: toggling it does not cool it.
#[inline]
pub(crate) fn detile_cache() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DETILE_CACHE", "perf: detile cache gate counters, count only (CLANCY_DETILE_CACHE)", false)
}

/// Pipeline blob durability (`CLANCY_BLOB_FSYNC=1`, opt-in): the
/// blob writer `sync_data`s an entry's temporary file before
/// renaming it over its name (`crate::pipeline::blobs`), as the
/// warm manifest and the created list already do, so a power loss
/// cannot publish a short entry under a whole name. Without it a
/// short entry is still caught on read (header length and hash),
/// recompiled and replaced; what the flag buys is not paying that
/// recompile after a crash, at a sync per entry on the writer
/// thread, inside the write time the blobs already count. Off:
/// the write as before. Runtime-only in the warm manifest:
/// toggling it does not cool the manifest it protects.
#[inline]
pub(crate) fn blob_fsync() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_BLOB_FSYNC", "perf: sync_data pipeline blobs before rename", false)
}

/// Demand-driven thin-list scheduling (`CLANCY_THIN_DEMAND=1`, opt-in):
/// while a submission is blocked, the translator threads prefer the
/// recordings it waits on over next-frame background lists, swapping
/// jobs only at chunk boundaries and never raising a translator above
/// the title's job threads (`crate::list::thin`). A bypass bound keeps
/// the oldest background list from starving. Off: plain FIFO, as
/// before (the legacy `LARP_THIN_EARLY_PRIORITY` still works alone,
/// unbounded). Runtime-only in the warm manifest: an A/B does not
/// cool it.
#[inline]
pub(crate) fn thin_demand() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_THIN_DEMAND", "perf: demand-driven thin-list scheduling (CLANCY_THIN_DEMAND)", false)
}

/// Thin-list wait counters (`CLANCY_THIN_WAIT_STATS=1`, opt-in,
/// counters only; mined from Vodka v0.7.6's `thin_wait_ms`): how
/// long a submission sleeps on the condvar waiting for its lists to
/// be translated, how much it translates inline instead, and the
/// external waits of `Recording::wait`, summed and said at info
/// level every few seconds (`crate::list::thin`). The pipeline-make
/// wait already has its counter (`copystat::C::PipelineWaitUs`, the
/// recording line's "waiting for pipelines"); this is the thin half
/// that had none outside `LARP_THIN_TRACE_MS`'s per-submission
/// lines. Off: no clock is read on those paths. Inert without
/// `CLANCY_DEFER_LISTS`. Runtime-only in the warm manifest.
#[inline]
pub(crate) fn thin_wait_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_THIN_WAIT_STATS", "perf: thin-list wait counters (CLANCY_THIN_WAIT_STATS)", false)
}

/// Translator stream yield (`CLANCY_THIN_STREAM_YIELD=1`, opt-in;
/// Vodka v0.7.6's `THIN_STREAM_YIELD`): a translator working a
/// background recording nobody waits on yields its core every
/// `WORKER_QUANTUM` chunks, so the title's streaming threads and the
/// DirectStorage workers are not queued behind next-frame lists on a
/// 6c/12t part. Never while a submission is draining, never on a
/// required recording, never with a waiter on it, and never on the
/// submitting thread translating inline (`crate::list::thin`). Off:
/// no yield, exactly as before. Inert without `CLANCY_DEFER_LISTS`.
/// Runtime-only in the warm manifest.
#[inline]
pub(crate) fn thin_stream_yield() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_THIN_STREAM_YIELD", "perf: translator stream yield (CLANCY_THIN_STREAM_YIELD)", false)
}

/// Heap-pass burst counters (`CLANCY_HEAP_BURST_STATS=1`, opt-in,
/// counters only; the measurement half of Vodka RDNA pre.4's parallel
/// heap-pass view remaking): how many slots a pass looks at, bucketed
/// at the 64-view line pre.4 starts helpers at (and at 1,024/8,192),
/// with the pass time, said every 256 passes (`crate::draw`). The
/// parallel pass itself is NOT ported: `Picks` is one mutable map
/// under one lock for the whole pass, coupled to the heap kernel and
/// the device-removed check, so helpers would race it; this counter
/// is the judge of whether a burst ever pays for that redesign. Off:
/// nothing counted. Runtime-only in the warm manifest.
#[inline]
pub(crate) fn heap_burst_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HEAP_BURST_STATS", "perf: heap-pass burst counters (CLANCY_HEAP_BURST_STATS)", false)
}

/// Warm preload cap scaled by VRAM (`CLANCY_WARM_VRAM_CAP=1`,
/// opt-in; Vodka RDNA main's warm preload cap by VRAM): the drawn
/// pipelines kept resident are capped by a VRAM budget (a 32nd of the
/// card at the measured ~70 KiB a pipeline) instead of the fixed
/// 6,000, clamped 1,500..=12,000 (`crate::pipeline::created`). An
/// explicit `CLANCY_DRAWN_CAP` and the roomy-PC uncapped lift still
/// win; an unknown card keeps 6,000. Off: the fixed cap, exactly as
/// before. Runtime-only in the warm manifest.
#[inline]
pub(crate) fn warm_vram_cap() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_WARM_VRAM_CAP", "perf: warm preload cap by VRAM (CLANCY_WARM_VRAM_CAP)", false)
}

/// Sparse tile-mapping check (`CLANCY_SPARSE_CHECK=1`, opt-in,
/// diagnostic only; Vodka RDNA pre.3's sparse check for an RX 9070 XT
/// hang): every `UpdateTileMappings` batch is validated before it is
/// sent (no zero-tile op, no overlapping tile range on one resource,
/// no range past `u32`) and the registry's invariants are counted
/// (a chunk past its buffer, a live mapped chunk with no user and no
/// idle stamp, a to-map entry gone or already mapped). Violations
/// are warned and counted; nothing is altered, dropped or reordered,
/// so a clean run says the mappings were well-formed and a dirty one
/// names the send. Off: no check, no cost per submit. Runtime-only
/// in the warm manifest.
#[inline]
pub(crate) fn sparse_check() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_SPARSE_CHECK", "perf: sparse tile-mapping check (CLANCY_SPARSE_CHECK)", false)
}

/// Host-copy change log kept for the heap pass (`CLANCY_VIEW_LOG=<n>`,
/// opt-in; Vodka RDNA v1.4.1-pre.4 raised its view change log from
/// 4,096 to 32,768 entries so a burst no longer falls back to
/// scanning every slot): entries kept in `descriptor::stage`'s log
/// before the oldest goes and an asker is told it does not have them
/// all (the heap pass then looks at every slot). Unset is exactly
/// the 4,096 there were; a value clamps to 4,096..=32,768. The
/// readers scan only since their stamp, so a longer log costs
/// memory (24 bytes an entry) and the fallback it avoids, not a
/// longer scan. Runtime-only in the warm manifest.
pub(crate) fn view_log_cap() -> usize {
    static CAP: OnceLock<usize> = OnceLock::new();
    *CAP.get_or_init(|| {
        let cap = parse_view_log_cap(std::env::var("CLANCY_VIEW_LOG").ok().as_deref());
        tracing::info!(cap, "perf: host-copy change log entries kept (CLANCY_VIEW_LOG)");
        cap
    })
}

/// `CLANCY_VIEW_LOG`'s value: unset or not a number is 4,096, a
/// number clamps to 4,096..=32,768. Pure.
fn parse_view_log_cap(value: Option<&str>) -> usize {
    value
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map_or(4096, |n| n.clamp(4096, 32_768))
}

/// The drain's byte budget a submission (`CLANCY_DRAIN_CAP_MB=<n>`,
/// opt-in, 0/absent/garbage = no cap): how many bytes of waiting uploads
/// `crate::texevents::take` reads and detiles on the submitting thread
/// before the rest wait for the next submission. Uploads the texture
/// thread already read always go; mirrors/remakes/unbind wait with the
/// deferred uploads (a mirror made before its texture's copy would show
/// it in the copy state). At least one waiting upload is read a drain,
/// however large, so a big texture always gets in. In the manifest's
/// runtime-only list: an A/B does not cool the warm manifest.
pub(crate) fn drain_cap_bytes() -> u64 {
    static CAP: OnceLock<u64> = OnceLock::new();
    *CAP.get_or_init(|| {
        let cap = parse_drain_cap_mb(std::env::var("CLANCY_DRAIN_CAP_MB").ok().as_deref());
        tracing::info!(cap_bytes = cap, "perf: drain byte cap (CLANCY_DRAIN_CAP_MB, 0 = no cap)");
        cap
    })
}

/// Adaptive drain cap (`CLANCY_DRAIN_CAP_ADAPTIVE=1`, opt-in, V3.3):
/// with a `CLANCY_DRAIN_CAP_MB` base set, the effective cap follows
/// how long the events drain actually takes (an EMA of its read
/// time, fed by `crate::texevents::take`): a drain that finishes
/// fast may take twice the base (placeholders end sooner), one that
/// runs long takes half (the hitch is bounded first), clamped to
/// 1..=16 MiB. Without a base cap there is nothing to adapt and the
/// drain stays uncapped, exactly as before. Runtime-only in the
/// manifest, like the cap itself: an A/B does not cool it. The gain
/// is NOT QUANTIFIABLE WITHOUT BENCHMARK: A/B it one factor at a
/// time against the fixed cap on the same route.
pub(crate) fn drain_cap_adaptive() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DRAIN_CAP_ADAPTIVE", "perf: adaptive drain byte cap (CLANCY_DRAIN_CAP_ADAPTIVE)", false)
}

/// The events drain's read time, EMA in thousandths of a millisecond
/// (0 = no sample yet), for [`drain_cap_adaptive`].
static DRAIN_EMA_MS_X1000: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// One events-drain sample for the adaptive cap: only drains that
/// read something count, and only with the flag on.
pub(crate) fn note_drain_sample(elapsed: std::time::Duration, read_bytes: u64) {
    if read_bytes == 0 {
        return;
    }
    if !drain_cap_adaptive() {
        // The sample still counts for CLANCY_DRAIN_STATS (said
        // apart, with no EMA); the controller itself is untouched.
        if drain_stats() {
            crate::drain_stats::note_sample(elapsed, None, drain_cap_bytes(), drain_cap_bytes());
        }
        return;
    }
    if drain_cap_adaptive_hyst() {
        // One level per sample toward the EMA's target (see
        // [`drain_cap_adaptive_hyst`]): the level the next drains
        // take under, moved here where samples arrive.
        let ema = DRAIN_EMA_MS_X1000.load(std::sync::atomic::Ordering::Relaxed);
        let _ = DRAIN_CAP_LEVEL.try_update(
            std::sync::atomic::Ordering::Relaxed,
            std::sync::atomic::Ordering::Relaxed,
            |level| Some(adaptive_level_step(level, ema)),
        );
    }
    let sample = (elapsed.as_secs_f64() * 1_000_000.0) as u64;
    let _ = DRAIN_EMA_MS_X1000.try_update(
        std::sync::atomic::Ordering::Relaxed,
        std::sync::atomic::Ordering::Relaxed,
        |ema| Some(if ema == 0 { sample } else { ema - ema / 4 + sample / 4 }),
    );
    if drain_stats() {
        crate::drain_stats::note_sample(
            elapsed,
            Some(DRAIN_EMA_MS_X1000.load(std::sync::atomic::Ordering::Relaxed)),
            drain_cap_effective(),
            drain_cap_bytes(),
        );
    }
}

/// The adaptive cap for a base cap and a drain EMA: fast drains
/// (under 1 ms) double it, slow ones (over 4 ms) halve it, clamped
/// to 1..=16 MiB; no sample or a middle EMA keeps the base.
fn adaptive_cap(base: u64, ema_ms_x1000: u64) -> u64 {
    const MIB: u64 = 1 << 20;
    if base == 0 || ema_ms_x1000 == 0 {
        return base;
    }
    if ema_ms_x1000 < 1_000 {
        base.saturating_mul(2).min(16 * MIB).max(base)
    } else if ema_ms_x1000 > 4_000 {
        (base / 2).max(MIB).min(base)
    } else {
        base
    }
}

/// The cap a drain takes under right now: the fixed
/// `CLANCY_DRAIN_CAP_MB` base, adapted when
/// `CLANCY_DRAIN_CAP_ADAPTIVE` is on.
pub(crate) fn drain_cap_effective() -> u64 {
    let base = drain_cap_bytes();
    if base == 0 || !drain_cap_adaptive() {
        return base;
    }
    if drain_cap_adaptive_hyst() {
        return adaptive_cap_level(base, DRAIN_CAP_LEVEL.load(std::sync::atomic::Ordering::Relaxed));
    }
    adaptive_cap(base, DRAIN_EMA_MS_X1000.load(std::sync::atomic::Ordering::Relaxed))
}

/// Extra drain allowance for visible mip groups only
/// (`CLANCY_DRAIN_VISIBLE_EXTRA_MB=<n>`, opt-in, 0/absent/garbage =
/// off, clamped to 64 MiB): in `crate::mips::take` a group whose
/// handle a live descriptor slot shows may be taken past the drain
/// cap, up to this many extra bytes a drain (one group may overshoot
/// the extra, as the head may overshoot the cap). Invisible groups
/// stay cap-bound exactly as before, and with the flag off selection
/// is byte-for-byte the old one. Measured V4.03 session 16/12/2026
/// (10 min driving): uploads once taken landed in at most 1 frame
/// and flips averaged 0.42 frames, but the 12 MiB cap deferred
/// 13,358 group-events (1,097 of them visible) before upload -- the
/// queue before the copy, not the copy, is where the placeholder
/// waits. Runtime-only in the manifest, like the cap itself. The
/// gain is NOT QUANTIFIABLE WITHOUT BENCHMARK: A/B it one factor at
/// a time on the same route, reading the deferred-visible count in
/// the TEX_AGE stages line and the 1% low.
pub(crate) fn drain_visible_extra_bytes() -> u64 {
    static EXTRA: OnceLock<u64> = OnceLock::new();
    *EXTRA.get_or_init(|| {
        let extra =
            parse_drain_visible_extra_mb(std::env::var("CLANCY_DRAIN_VISIBLE_EXTRA_MB").ok().as_deref());
        tracing::info!(
            extra_bytes = extra,
            "perf: extra drain allowance for visible mip groups (CLANCY_DRAIN_VISIBLE_EXTRA_MB, 0 = off)"
        );
        extra
    })
}

/// `CLANCY_DRAIN_VISIBLE_EXTRA_MB`'s value: absent/garbage/0 is off,
/// a number clamps to at most 64 MiB. Pure.
fn parse_drain_visible_extra_mb(value: Option<&str>) -> u64 {
    const MIB: u64 = 1 << 20;
    value
        .and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(0, |n| n.min(64) * MIB)
}

/// Mip drain selection outside the queue lock
/// (`CLANCY_MIPS_TAKE_UNLOCKED=1`, opt-in, default off): `mips::take`
/// swaps the queued ops out under a short lock, groups/selects/
/// partitions them with no lock held, and merges what waits ahead of
/// whatever arrived meanwhile -- the same taken groups, the same
/// deferred order, the same frames as the locked drain, but a
/// producer queueing meanwhile (a landing, an exchange) no longer
/// waits behind the whole selection. Off: the selection runs under
/// the queue lock exactly as before. Runtime-only in the manifest.
/// The gain is NOT QUANTIFIABLE WITHOUT BENCHMARK: A/B it one factor
/// at a time on the same route, reading preparing p95 and TEX_AGE.
#[inline]
pub(crate) fn mips_take_unlocked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_MIPS_TAKE_UNLOCKED", "perf: mip drain selection outside the queue lock (CLANCY_MIPS_TAKE_UNLOCKED)", false)
}

/// Adaptive drain cap hysteresis (`CLANCY_DRAIN_CAP_ADAPTIVE_HYST=1`,
/// opt-in, default off; needs `CLANCY_DRAIN_CAP_ADAPTIVE`): the
/// adaptive cap has three levels (half / base / double, clamped as
/// [`adaptive_cap`]) and moves at most one level per drain sample
/// toward the EMA's target, instead of jumping half<->double the
/// sample the EMA crosses a threshold. The fixed thresholds
/// (1 ms / 4 ms) with a 4 ms budget put the EMA near the slow edge,
/// so the un-hysteresised cap can alternate 6<->16 MiB (base 12)
/// between submissions and the preparing time with it. Off: the cap
/// follows the EMA at once, exactly as before. Runtime-only in the
/// manifest. NOT QUANTIFIABLE WITHOUT BENCHMARK: A/B against plain
/// adaptive on the same route (preparing p95, TEX_AGE first-copy).
#[inline]
pub(crate) fn drain_cap_adaptive_hyst() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DRAIN_CAP_ADAPTIVE_HYST", "perf: adaptive drain cap hysteresis, one level per sample (CLANCY_DRAIN_CAP_ADAPTIVE_HYST)", false)
}

/// The hysteresis level (0 half, 1 base, 2 double) the adaptive cap
/// stands at; starts at the base.
static DRAIN_CAP_LEVEL: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(1);

/// The level an EMA asks for: fast drains double, slow ones halve,
/// no sample or a middle EMA keeps the base -- [`adaptive_cap`]'s
/// thresholds, as a level.
fn adaptive_level_target(ema_ms_x1000: u64) -> u8 {
    if ema_ms_x1000 == 0 {
        1
    } else if ema_ms_x1000 < 1_000 {
        2
    } else if ema_ms_x1000 > 4_000 {
        0
    } else {
        1
    }
}

/// One hysteresis step: at most one level toward the EMA's target.
fn adaptive_level_step(level: u8, ema_ms_x1000: u64) -> u8 {
    let level = level.min(2);
    match adaptive_level_target(ema_ms_x1000).cmp(&level) {
        std::cmp::Ordering::Greater => level + 1,
        std::cmp::Ordering::Less => level - 1,
        std::cmp::Ordering::Equal => level,
    }
}

/// The cap at a hysteresis level: [`adaptive_cap`]'s clamps, by level
/// instead of by EMA. Level 1 is the base itself.
fn adaptive_cap_level(base: u64, level: u8) -> u64 {
    const MIB: u64 = 1 << 20;
    match level {
        0 => (base / 2).max(MIB).min(base),
        2 => base.saturating_mul(2).min(16 * MIB).max(base),
        _ => base,
    }
}

/// Dynamic descriptor slot reclaim (`CLANCY_DYNAMIC_RECLAIM`, on by
/// default, `=0` turns it off, V3.4): on the first refused take of a
/// frame, the flights in the air are settled so finished lists give
/// their slots back and the take is retried once, before the draw or
/// dispatch is dropped fail-closed. A crash correction, not a perf
/// knob: the opt-out exists for an A/B of the settle's hitch on the
/// interior-to-world return. Runtime-only in the manifest.
pub(crate) fn dynamic_reclaim() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DYNAMIC_RECLAIM", "dynamic descriptor slots: reclaim finished lists and retry once before refusing (CLANCY_DYNAMIC_RECLAIM)", true)
}

/// How long an empty retained upload heap may sit idle before the
/// sweep lets it go (`CLANCY_UPLOAD_HEAP_TTL_MS=<n>`, V3.3): the
/// retain already had a fixed 10 s idle trim under
/// `CLANCY_UPLOAD_HEAP_RETAIN` (plus an immediate trim under memory
/// pressure); this only makes that TTL tunable for an A/B. Absent,
/// garbage or 0 keeps the 10 s default; capped at 10 minutes so a
/// typo cannot pin the reserve for a session. Runtime-only.
pub(crate) fn upload_heap_ttl_ms() -> u64 {
    static TTL: OnceLock<u64> = OnceLock::new();
    *TTL.get_or_init(|| {
        let ttl = parse_upload_heap_ttl_ms(std::env::var("CLANCY_UPLOAD_HEAP_TTL_MS").ok().as_deref());
        tracing::info!(ttl_ms = ttl, "perf: retained upload heap idle TTL (CLANCY_UPLOAD_HEAP_TTL_MS)");
        ttl
    })
}

/// `CLANCY_UPLOAD_HEAP_TTL_MS`'s value: whole milliseconds in
/// 1..=600_000, else the 10 s default.
fn parse_upload_heap_ttl_ms(value: Option<&str>) -> u64 {
    value
        .map(str::trim)
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&ms| (1..=600_000).contains(&ms))
        .unwrap_or(10_000)
}

/// `CLANCY_DRAIN_CAP_MB`'s value in bytes: a whole number of MiB, else 0.
fn parse_drain_cap_mb(value: Option<&str>) -> u64 {
    value
        .map(str::trim)
        .and_then(|v| v.parse::<u64>().ok())
        .map_or(0, |mb| mb.saturating_mul(1 << 20))
}

/// Drain priority (`CLANCY_DRAIN_PRIO=1`, opt-in): under a drain cap
/// (`CLANCY_DRAIN_CAP_MB`), `crate::texevents::take` reads the waiting
/// uploads smallest first instead of FIFO, so more textures complete
/// inside the byte budget and the large ones are the deferred ones.
/// Uploads already being read go first and the FIFO head always goes
/// next, so no upload starves behind newer small ones. Without a cap
/// the drain reads everything and order changes nothing, so this only
/// takes effect with `CLANCY_DRAIN_CAP_MB` set. Off: the FIFO drain,
/// exactly as before. Runtime-only in the warm manifest, like the cap:
/// toggling it for an A/B does not cool the manifest.
#[inline]
pub(crate) fn drain_prio() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DRAIN_PRIO", "perf: drain priority smallest first (CLANCY_DRAIN_PRIO)", false)
}

/// Drain deadline order (`CLANCY_DRAIN_DEADLINE=1`, opt-in): under a
/// drain cap or time budget, `crate::texevents::take` reads the
/// waiting uploads earliest-deadline first instead of smallest first
/// (`CLANCY_DRAIN_PRIO`, which it replaces when both are set): a
/// first copy, whose placeholder is on screen, is due at its event
/// frame; a refill of a texture already ready is due 16 frames
/// later, so under streaming pressure the placeholder ends before
/// the refill, size breaking ties. Uploads already being read go
/// first (FIFO) and the FIFO head waiting always goes next, as under
/// PRIO, so nothing starves. Without a cap or budget the drain reads
/// everything and order changes nothing, so this only takes effect
/// with `CLANCY_DRAIN_CAP_MB` or `CLANCY_DRAIN_BUDGET_MS` set. Off:
/// the drain as before. Runtime-only in the warm manifest, like the
/// cap: toggling it for an A/B does not cool the manifest. Read it
/// against `CLANCY_TEX_AGE`.
#[inline]
pub(crate) fn drain_deadline() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DRAIN_DEADLINE", "perf: drain deadline order, first copy before refill (CLANCY_DRAIN_DEADLINE)", false)
}

/// The drain's time budget a submission (`CLANCY_DRAIN_BUDGET_MS=`,
/// opt-in, 0/absent/garbage = no budget): how long `texevents::take`
/// may spend reading and detiling waiting uploads on the submitting
/// thread before the rest wait for the next submission. The byte cap
/// bounds bytes; this bounds the hitch itself when small uploads are
/// many. At least one waiting upload is read a drain, however long
/// it takes, so the queue always moves. Runtime-only in the manifest.
pub(crate) fn drain_budget() -> std::time::Duration {
    static BUDGET: OnceLock<std::time::Duration> = OnceLock::new();
    *BUDGET.get_or_init(|| {
        let budget = parse_drain_budget_ms(std::env::var("CLANCY_DRAIN_BUDGET_MS").ok().as_deref());
        tracing::info!(budget_ms = budget.as_secs_f64() * 1000.0, "perf: drain time budget (CLANCY_DRAIN_BUDGET_MS, 0 = no budget)");
        budget
    })
}

/// `CLANCY_DRAIN_BUDGET_MS`'s value: milliseconds, decimals allowed
/// (`2`, `0.5`), capped at 50 ms so a typo cannot stall a frame
/// budget into a freeze; anything else is no budget.
fn parse_drain_budget_ms(value: Option<&str>) -> std::time::Duration {
    value
        .map(str::trim)
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|ms| ms.is_finite() && *ms > 0.0)
        .map_or(std::time::Duration::ZERO, |ms| {
            std::time::Duration::from_secs_f64((ms.min(50.0)) / 1000.0)
        })
}

/// A waitable swap chain (`CLANCY_WAITABLE_SWAPCHAIN=1`, opt-in, OFF by
/// default): the swap chain is made with
/// `DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT` and our present
/// waits on its frame-latency object before taking the next back buffer,
/// so the DXGI queue's depth is bounded by
/// [`waitable_latency`] instead of by however many presents pile up.
/// Only where no frame-generation proxy owns the swap chain (Streamline,
/// XeSS, FSR: they pace their own presents; `crate::host` gates it).
/// Not yet measured: it stays off until an A/B on the same route, no
/// frame generation, shows a gain (see `tools/metrics-ab`); rollback is
/// taking it out of the launcher's `extra`. Runtime-only in the warm
/// manifest, so toggling it does not cool the manifest.
#[inline]
pub(crate) fn waitable_swapchain() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_WAITABLE_SWAPCHAIN", "waitable swap chain (frame-latency wait before the present's copy)", false)
}

/// How many frames may queue in the waitable swap chain
/// (`CLANCY_WAITABLE_LATENCY=<1..4>`, default 1, only with
/// [`waitable_swapchain`]): `IDXGISwapChain2::SetMaximumFrameLatency`.
/// 1 is the conservative start; with 3 buffers and frame generation the
/// best depth may differ, which is what an A/B would show.
pub(crate) fn waitable_latency() -> u32 {
    static LATENCY: OnceLock<u32> = OnceLock::new();
    *LATENCY.get_or_init(|| {
        let text = std::env::var("CLANCY_WAITABLE_LATENCY").ok();
        let latency = parse_waitable_latency(text.as_deref());
        if let Some(v) = text.as_deref().filter(|v| !v.trim().is_empty())
            && v.trim() != "1"
            && latency == 1
        {
            tracing::warn!(value = v, "CLANCY_WAITABLE_LATENCY is not 1 to 4; 1 is used");
        }
        tracing::info!(latency, "perf: waitable swap chain maximum frame latency (CLANCY_WAITABLE_LATENCY)");
        latency
    })
}

/// `CLANCY_WAITABLE_LATENCY`'s value: 1 to 4, else the default 1 (a typo
/// never deepens the queue).
fn parse_waitable_latency(text: Option<&str>) -> u32 {
    text.map(str::trim)
        .and_then(|v| v.parse::<u32>().ok())
        .filter(|n| (1..=4).contains(n))
        .unwrap_or(1)
}


/// 8 GB-class VRAM saving form (`CLANCY_VRAM_SAVING=1`, opt-in,
/// impl322-motor): on a card whose budget is at most 10 GiB and
/// only while use is at or past the target percent of the budget
/// (`CLANCY_VRAM_SAVING_TARGET_PCT`, 88 by default), the kept-mip
/// ceiling falls to 1024 MiB and placed-buffer heap pieces are
/// chosen true best-fit (`crate::motor322`). No pressure or a
/// bigger card (the RX 9070 16 GB included): inactive, logged by
/// reason, nothing changes. Off: exactly as before. Runtime-only.
#[inline]
pub(crate) fn vram_saving() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_VRAM_SAVING", "perf: 8GB-class VRAM saving under pressure (CLANCY_VRAM_SAVING)", false)
}

/// `CLANCY_VRAM_SAVING_TARGET_PCT=<50..95>`: the budget percent at
/// which the saving form engages; 88 by default, junk reads as 88.
pub(crate) fn vram_saving_target_pct() -> u64 {
    static PCT: OnceLock<u64> = OnceLock::new();
    *PCT.get_or_init(|| {
        let pct = parse_vram_saving_target_pct(
            std::env::var("CLANCY_VRAM_SAVING_TARGET_PCT").ok().as_deref(),
        );
        tracing::info!(pct, "perf: VRAM saving target percent (CLANCY_VRAM_SAVING_TARGET_PCT)");
        pct
    })
}

fn parse_vram_saving_target_pct(raw: Option<&str>) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok())
        .map_or(88, |n| n.clamp(50, 95))
}

/// Deferred-pipeline cell (`CLANCY_PIPELINE_DEFER=1`, opt-in,
/// impl322-motor): the first ask for a not-yet-made, non-lasting,
/// non-cull, non-quad pipeline defers instead of waiting (the draw
/// is dropped that frame, the workers keep making it); the next
/// ask waits in full, so a pipeline costs at most one frame.
/// Lasting and culling pipelines never defer. Off: the standing
/// wait. Runtime-only.
#[inline]
pub(crate) fn pipeline_defer() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_PIPELINE_DEFER", "perf: defer first ask for an unmade pipeline (CLANCY_PIPELINE_DEFER)", false)
}

/// Empty-heap trim cell (`CLANCY_HEAP_TRIM_EMPTY=1`, opt-in,
/// impl322-motor): under card pressure (use at the layer target)
/// an empty card heap's spare is released at the once-a-second
/// sweep without the standing 5 s idle wait (`crate::heaps`
/// `trim_idle_card_spare`). Without pressure nothing is trimmed;
/// `CLANCY_SPARE_TRIM=0` still disables the sweep entirely.
/// Runtime-only.
#[inline]
pub(crate) fn heap_trim_empty() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_HEAP_TRIM_EMPTY", "perf: trim empty card heap spare under pressure (CLANCY_HEAP_TRIM_EMPTY)", false)
}

/// Quad-mask variant counters (`CLANCY_QUAD_MASK_STATS=1`, opt-in,
/// impl322-motor): variants asked/made/kept/not-kept and asks that
/// skipped to the base pipeline, in every build (the diagnostics
/// quad report needs the diagnostics feature). Counters only.
/// Runtime-only.
#[inline]
pub(crate) fn quad_mask_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_QUAD_MASK_STATS", "perf: quad-mask variant counters (CLANCY_QUAD_MASK_STATS)", false)
}

/// ExecuteIndirect reason counters (`CLANCY_INDIRECT_STATS=1`,
/// opt-in, impl322-motor): ran/masked-out and every fail-closed
/// drop by reason, stride-12 dispatch/mesh apart. Counters only:
/// nothing runs or drops differently. Runtime-only.
#[inline]
pub(crate) fn indirect_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_INDIRECT_STATS", "perf: ExecuteIndirect reason counters (CLANCY_INDIRECT_STATS)", false)
}

/// Dynamic-descriptor owner census (`CLANCY_DESCRIPTOR_CENSUS=1`,
/// opt-in, impl322-motor): live slots by owner (root UAV, list
/// singles, memory directory) against the ring snapshot (fixed,
/// chunk remainder, unknown must be 0). Counters only; the ring
/// is neither widened nor pruned. Runtime-only.
#[inline]
pub(crate) fn descriptor_census() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DESCRIPTOR_CENSUS", "perf: dynamic descriptor owner census (CLANCY_DESCRIPTOR_CENSUS)", false)
}

/// Bogdy/LARP audit counters (`CLANCY_BOGDY_AUDIT_STATS=1`, opt-in,
/// V4.00): how often the pieces the Bogdy/LARP source audit named
/// would even apply here -- a geometric place-slab for scratch
/// words, splitting a large submission sendprep-style, prebinding
/// a made pipeline on its worker, and an AMD VRAM guard entering
/// at 88% of budget. The equivalents that already exist (heapfeed
/// mapped direct, governor zones, submit coalesce/ahead, mesh
/// warm, descriptor census) are not recounted. Counters only:
/// nothing is slabbed, split, prebound or trimmed differently.
/// Runtime-only.
#[inline]
pub(crate) fn bogdy_audit_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_BOGDY_AUDIT_STATS", "perf: Bogdy/LARP audit counters (CLANCY_BOGDY_AUDIT_STATS)", false)
}


/// Direct slab cell (`CLANCY_DIRECT_SLAB=1`, opt-in OFF, V4.01):
/// small scratch reservations take a geometric class (256 B..48 KiB)
/// inside the standing GPU_UPLOAD scratch chunks; lifetime/fence
/// unchanged, no new pool. Runtime-only.
#[inline]
pub(crate) fn direct_slab() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DIRECT_SLAB", "perf: direct slab scratch classes (CLANCY_DIRECT_SLAB)", false)
}
/// Sendprep split cell (`CLANCY_SENDPREP_SPLIT=1`, opt-in OFF):
/// decision/counters only until disjointness is proven per group;
/// texture/flush/descriptor publication always vetoed. Runtime-only.
#[inline]
pub(crate) fn sendprep_split() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_SENDPREP_SPLIT", "perf: sendprep split candidates (CLANCY_SENDPREP_SPLIT)", false)
}
/// Pipeline prebind word (`CLANCY_PIPELINE_PREBIND=graphics|compute|all`,
/// opt-in OFF): bind-only warm on the worker, never executed.
pub(crate) fn pipeline_prebind() -> &'static str {
    static W: OnceLock<&'static str> = OnceLock::new();
    *W.get_or_init(|| match std::env::var("CLANCY_PIPELINE_PREBIND").ok().as_deref().map(str::trim) {
        Some("graphics") => "graphics", Some("compute") => "compute", Some("all") => "all", _ => "off",
    })
}
/// VRAM guard word (`CLANCY_VRAM_GUARD=shadow|enforce`, opt-in OFF):
/// AMD hysteresis enter 90 / target 88 / exit 85; shadow logs only.
pub(crate) fn vram_guard() -> &'static str {
    static W: OnceLock<&'static str> = OnceLock::new();
    *W.get_or_init(|| match std::env::var("CLANCY_VRAM_GUARD").ok().as_deref().map(str::trim) {
        Some("shadow") => "shadow", Some("enforce") => "enforce", _ => "off",
    })
}
/// Shader compile counters (`CLANCY_SHADER_COMPILE_STATS=1`, OFF).
#[inline]
pub(crate) fn shader_compile_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_SHADER_COMPILE_STATS", "perf: shader compile counters (CLANCY_SHADER_COMPILE_STATS)", false)
}

/// DXGI budget line at info (`CLANCY_DXGI_BUDGET_LOG=1`, opt-in OFF,
/// V4.07): promotes the existing `log_video_memory` debug line to
/// info on the cadence that already queries it. No new poll, no
/// shed, no budget-change registration. Runtime-only.
#[inline]
pub(crate) fn dxgi_budget_log() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_DXGI_BUDGET_LOG", "perf: DXGI budget line at info (CLANCY_DXGI_BUDGET_LOG)", false)
}

/// One budget group as `used/budget MB (pct%)`, or `n/a` when the
/// system gave no budget (never a measured-looking 0%). Pure.
pub(crate) fn budget_group_text(used: u64, budget: u64) -> String {
    if budget == 0 {
        return format!("{} MB in use, budget n/a", used >> 20);
    }
    format!("{} / {} MB ({}%)", used >> 20, budget >> 20, used.saturating_mul(100) / budget)
}

/// The whole DXGI budget line for both groups. Pure; `own`/`shared`
/// are [budget, used, available_for_reservation, reserved] bytes.
pub(crate) fn budget_line(when: &str, own: [u64; 4], shared: [u64; 4]) -> String {
    format!(
        "video memory as the system counts it, {when}: the card's own: {}, {} MB could still be reserved, {} MB reserved; the PC's shared with the card: {}, {} MB could still be reserved, {} MB reserved",
        budget_group_text(own[1], own[0]),
        own[2] >> 20,
        own[3] >> 20,
        budget_group_text(shared[1], shared[0]),
        shared[2] >> 20,
        shared[3] >> 20,
    )
}

/// Paging heartbeat counter (`CLANCY_PAGING_HEARTBEAT=1`,
/// opt-in OFF, V4.08): the two unbounded waits (drain vs the
/// texture thread here, a full DirectStorage queue in the HLE)
/// wake every 50 ms and count the wait. Counter only, no
/// release/shed. Runtime-only.
#[inline]
pub(crate) fn paging_heartbeat() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_PAGING_HEARTBEAT", "perf: paging heartbeat counter (CLANCY_PAGING_HEARTBEAT)", false)
}

/// Kept trim outside the MIPS lock (`CLANCY_KEPT_TRIM_OUTSIDE=1`,
/// opt-in OFF, V4.08): the dropped kept texture's release runs
/// after the lock falls, and `trim_to_limit` gains the pressure
/// trim's per-look cap. Off: the drop under the lock, as
/// before. Runtime-only.
#[inline]
pub(crate) fn kept_trim_outside() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_KEPT_TRIM_OUTSIDE", "perf: kept trim outside the MIPS lock (CLANCY_KEPT_TRIM_OUTSIDE)", false)
}

/// Remake shadow counter (`CLANCY_REMAKE_STATS=1`, opt-in OFF,
/// V4.09): descriptor remakes by unchanged/away/null/changed
/// plus their time. Counter only; no skip. Runtime-only.
#[inline]
pub(crate) fn remake_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_REMAKE_STATS", "perf: descriptor remake shadow counter (CLANCY_REMAKE_STATS)", false)
}

/// Copy-flush shadow counter (`CLANCY_COPY_FLUSH_STATS=1`,
/// opt-in OFF, V4.09): copy-queue sends/runs/submissions.
/// Counter only; no single-flush, no enhanced barrier.
/// Runtime-only.
#[inline]
pub(crate) fn copy_flush_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_COPY_FLUSH_STATS", "perf: copy flush shadow counter (CLANCY_COPY_FLUSH_STATS)", false)
}

/// Root-signature shadow counter (`CLANCY_ROOT_STATS=1`,
/// opt-in OFF, V4.09): DWORD distribution and promoted/
/// refused per pipeline. Counter only; no promote/reorder
/// change. Runtime-only.
#[inline]
pub(crate) fn root_stats() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_ROOT_STATS", "perf: root signature shadow counter (CLANCY_ROOT_STATS)", false)
}

/// Effective-flag dump (`CLANCY_FLAG_DUMP=1`, opt-in OFF, V4.07):
/// one info line per known flag at startup, alphabetical, raw
/// value or `absent`, so the diff between A/B legs is only the
/// cell. Read-only; runtime-only.
#[inline]
pub(crate) fn flag_dump() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_flag(&ON, "CLANCY_FLAG_DUMP", "perf: effective flag dump (CLANCY_FLAG_DUMP)", false)
}

/// Flags read outside this module (HLE/DirectStorage, placement,
/// title workers) that the dump also names. Values are read raw
/// from the environment; absence is said, never guessed.
const FLAG_DUMP_EXTRA: &[&str] = &[
    "CLANCY_ASYNC_COMPUTE",
    "CLANCY_CORES",
    "CLANCY_DS_STATS",
    "CLANCY_DSTORAGE_LANDED_WORKERS",
    "CLANCY_DSTORAGE_PRIORITY",
    "CLANCY_DSTORAGE_WORKERS",
    "CLANCY_INFLATE",
    "CLANCY_DYNAMIC_CHUNK",
    "CLANCY_IN_WORLD_PIPELINE_WORKERS",
    "CLANCY_SUBRENDER_WORKERS",
    "CLANCY_THIN_PRIORITY",
    "CLANCY_THIN_THREADS",
];

/// Every flag the dump names: this module's plus the extras,
/// alphabetical, no duplicates. Pure.
pub(crate) fn flag_dump_names() -> Vec<&'static str> {
    let mut names: Vec<&'static str> = FLAGS.iter().chain(FLAG_DUMP_EXTRA).copied().collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// One dump line: `flag dump: NAME=value`, `=absent` when unset,
/// `=empty` when set blank (a typo/blank keeps the default, and
/// the dump must not hide that). Pure.
pub(crate) fn flag_dump_line(name: &str, value: Option<&str>) -> String {
    match value {
        None => format!("flag dump: {name}=absent"),
        Some(v) if v.trim().is_empty() => format!("flag dump: {name}=empty"),
        Some(v) => format!("flag dump: {name}={}", v.trim()),
    }
}

/// Says the dump once, if asked. Called at host-device creation,
/// beside the card line.
pub(crate) fn dump_flags_if_asked() {
    if !flag_dump() {
        return;
    }
    for name in flag_dump_names() {
        let value = std::env::var(name).ok();
        tracing::info!("{}", flag_dump_line(name, value.as_deref()));
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn budget_line_says_na_without_a_budget_never_zero_percent() {
        let mib = 1u64 << 20;
        assert_eq!(super::budget_group_text(512 * mib, 0), "512 MB in use, budget n/a");
        assert_eq!(super::budget_group_text(8 * 1024 * mib, 16 * 1024 * mib), "8192 / 16384 MB (50%)");
        let line = super::budget_line("with the memory line", [16 * 1024 * mib, 8 * 1024 * mib, 1024 * mib, 0], [0, 256 * mib, 0, 0]);
        assert!(line.contains("8192 / 16384 MB (50%)"), "{line}");
        assert!(line.contains("budget n/a"), "{line}");
        assert!(!line.contains("(0%)"), "{line}");
    }

    #[test]
    fn flag_dump_is_alphabetical_deduped_and_says_absent() {
        let names = super::flag_dump_names();
        let mut sorted = names.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(names, sorted);
        for want in ["CLANCY_DS_STATS", "CLANCY_TEX_AGE", "CLANCY_FLAG_DUMP", "CLANCY_DXGI_BUDGET_LOG"] {
            assert!(names.contains(&want), "{want} missing from the dump");
        }
        assert_eq!(super::flag_dump_line("CLANCY_X", None), "flag dump: CLANCY_X=absent");
        assert_eq!(super::flag_dump_line("CLANCY_X", Some("  ")), "flag dump: CLANCY_X=empty");
        assert_eq!(super::flag_dump_line("CLANCY_X", Some(" 1 ")), "flag dump: CLANCY_X=1");
        assert_eq!(super::flag_dump_line("CLANCY_X", Some("lixo")), "flag dump: CLANCY_X=lixo");
    }

    #[test]
    fn early_most_defaults_by_at_creation_and_clamps() {
        assert_eq!(super::parse_early_most(None, false), 2048);
        assert_eq!(super::parse_early_most(None, true), 4096);
        assert_eq!(super::parse_early_most(Some("junk"), false), 2048);
        assert_eq!(super::parse_early_most(Some("junk"), true), 4096);
        assert_eq!(super::parse_early_most(Some(" 2048 "), true), 2048);
        assert_eq!(super::parse_early_most(Some("512"), false), 512);
        assert_eq!(super::parse_early_most(Some("8192"), false), 8192);
        assert_eq!(super::parse_early_most(Some("0"), true), 512);
        assert_eq!(super::parse_early_most(Some("65536"), false), 8192);
    }

    #[test]
    fn early_threads_defaults_to_two_and_clamps() {
        assert_eq!(super::parse_early_threads(None), 2);
        assert_eq!(super::parse_early_threads(Some("junk")), 2);
        assert_eq!(super::parse_early_threads(Some("4")), 4);
        assert_eq!(super::parse_early_threads(Some("0")), 1);
        assert_eq!(super::parse_early_threads(Some("64")), 8);
    }

    use clancy_core::switch::flag_in;
    use std::ffi::OsStr;

    /// The opt-in flags (filled, early, arenas, detile, ...): off unless
    /// asked with an on word. `true`/`yes` ask now too (they did not
    /// before), and a trailing space from a `.cmd` still asks.
    #[test]
    fn opt_in_flags_are_off_unless_asked() {
        assert!(!flag_in("CLANCY_TEST", None, false));
        for v in ["", "0", "off", "false", "no", "2", "garbage"] {
            assert!(!flag_in("CLANCY_TEST", Some(OsStr::new(v)), false), "{v:?}");
        }
        for v in ["1", "1 ", " on ", "ON", "true", "yes"] {
            assert!(flag_in("CLANCY_TEST", Some(OsStr::new(v)), false), "{v:?}");
        }
    }

    #[test]
    fn drain_visible_extra_parses_off_and_clamps() {
        const MIB: u64 = 1 << 20;
        assert_eq!(super::parse_drain_visible_extra_mb(None), 0);
        assert_eq!(super::parse_drain_visible_extra_mb(Some("0")), 0);
        assert_eq!(super::parse_drain_visible_extra_mb(Some("lixo")), 0);
        assert_eq!(super::parse_drain_visible_extra_mb(Some(" 12 ")), 12 * MIB);
        assert_eq!(super::parse_drain_visible_extra_mb(Some("999")), 64 * MIB);
    }

    #[test]
    fn adaptive_drain_cap_follows_drain_time_within_clamps() {
        const MIB: u64 = 1 << 20;
        // No base cap: nothing to adapt, still uncapped.
        assert_eq!(super::adaptive_cap(0, 100), 0);
        // No sample yet: the base stands.
        assert_eq!(super::adaptive_cap(4 * MIB, 0), 4 * MIB);
        // Fast drain: double, clamped at 16 MiB, never below base.
        assert_eq!(super::adaptive_cap(4 * MIB, 500), 8 * MIB);
        assert_eq!(super::adaptive_cap(12 * MIB, 500), 16 * MIB);
        assert_eq!(super::adaptive_cap(32 * MIB, 500), 32 * MIB);
        // Slow drain: half, clamped at 1 MiB, never above base.
        assert_eq!(super::adaptive_cap(4 * MIB, 9_000), 2 * MIB);
        assert_eq!(super::adaptive_cap(MIB, 9_000), MIB);
        // Middle EMA: the base stands.
        assert_eq!(super::adaptive_cap(4 * MIB, 2_000), 4 * MIB);
    }

    #[test]
    fn adaptive_hysteresis_moves_one_level_per_sample() {
        const MIB: u64 = 1 << 20;
        // Targets are adaptive_cap's thresholds, as levels.
        assert_eq!(super::adaptive_level_target(0), 1);
        assert_eq!(super::adaptive_level_target(500), 2);
        assert_eq!(super::adaptive_level_target(2_000), 1);
        assert_eq!(super::adaptive_level_target(9_000), 0);
        // Half -> double takes two samples, through the base; a
        // sample at the standing level's target holds it.
        assert_eq!(super::adaptive_level_step(0, 500), 1);
        assert_eq!(super::adaptive_level_step(1, 500), 2);
        assert_eq!(super::adaptive_level_step(2, 500), 2);
        assert_eq!(super::adaptive_level_step(2, 9_000), 1);
        assert_eq!(super::adaptive_level_step(1, 9_000), 0);
        assert_eq!(super::adaptive_level_step(0, 9_000), 0);
        assert_eq!(super::adaptive_level_step(0, 2_000), 1);
        assert_eq!(super::adaptive_level_step(2, 0), 1);
        // Alternating fast/slow samples walk around the base, never
        // jump half<->double in one step.
        let mut level = 1u8;
        for ema in [500, 9_000, 500, 9_000, 500, 9_000] {
            let next = super::adaptive_level_step(level, ema);
            assert!(next.abs_diff(level) <= 1);
            level = next;
        }
        // Levels price out with adaptive_cap's clamps (base 12 MiB,
        // the live config: 6 / 12 / 16).
        assert_eq!(super::adaptive_cap_level(12 * MIB, 0), 6 * MIB);
        assert_eq!(super::adaptive_cap_level(12 * MIB, 1), 12 * MIB);
        assert_eq!(super::adaptive_cap_level(12 * MIB, 2), 16 * MIB);
        assert_eq!(super::adaptive_cap_level(32 * MIB, 2), 32 * MIB);
        assert_eq!(super::adaptive_cap_level(MIB, 0), MIB);
        // A level the EMA holds steady prices the same as the plain
        // adaptive cap at that EMA: hysteresis only bounds the rate.
        for (ema, level) in [(500, 2), (2_000, 1), (9_000, 0)] {
            assert_eq!(
                super::adaptive_cap_level(12 * MIB, level),
                super::adaptive_cap(12 * MIB, ema)
            );
        }
    }

    #[test]
    fn upload_heap_ttl_parses_or_keeps_the_10s_default() {
        assert_eq!(super::parse_upload_heap_ttl_ms(None), 10_000);
        assert_eq!(super::parse_upload_heap_ttl_ms(Some("30000")), 30_000);
        assert_eq!(super::parse_upload_heap_ttl_ms(Some(" 5000 ")), 5_000);
        for bad in ["0", "-1", "abc", "600001", ""] {
            assert_eq!(super::parse_upload_heap_ttl_ms(Some(bad)), 10_000, "{bad:?}");
        }
    }

    #[test]
    fn drain_cap_mb_parses_to_bytes_or_no_cap() {
        assert_eq!(super::parse_drain_cap_mb(None), 0);
        for v in ["", "0", "off", "garbage", "-4", "4.5"] {
            assert_eq!(super::parse_drain_cap_mb(Some(v)), 0, "{v:?}");
        }
        assert_eq!(super::parse_drain_cap_mb(Some("4")), 4 << 20);
        assert_eq!(super::parse_drain_cap_mb(Some(" 8 ")), 8 << 20);
    }

    #[test]
    fn drain_budget_ms_parses_or_no_budget() {
        use std::time::Duration;
        assert_eq!(super::parse_drain_budget_ms(None), Duration::ZERO);
        for v in ["", "0", "-1", "off", "garbage", "NaN", "inf"] {
            assert_eq!(super::parse_drain_budget_ms(Some(v)), Duration::ZERO, "{v:?}");
        }
        assert_eq!(super::parse_drain_budget_ms(Some("2")), Duration::from_millis(2));
        assert_eq!(super::parse_drain_budget_ms(Some(" 0.5 ")), Duration::from_micros(500));
        assert_eq!(super::parse_drain_budget_ms(Some("999")), Duration::from_millis(50));
    }

    #[test]
    fn anisotropy_floor_reads_a_level_from_2_to_16_or_nothing() {
        assert_eq!(super::parse_anisotropy_floor(None), None);
        assert_eq!(super::parse_anisotropy_floor(Some("16")), Some(16));
        assert_eq!(super::parse_anisotropy_floor(Some(" 8x ")), Some(8));
        assert_eq!(super::parse_anisotropy_floor(Some("2")), Some(2));
        for bad in ["", "0", "1", "17", "on", "off", "-4", "garbage"] {
            assert_eq!(super::parse_anisotropy_floor(Some(bad)), None, "{bad:?}");
        }
    }

    /// The default-on flags: on unless turned off with an off word.
    /// `false`/`no` turn them off now (they did not before); a typo
    /// leaves them on instead of silently flipping either way.
    #[test]
    fn default_on_flags_are_on_unless_turned_off() {
        assert!(flag_in("CLANCY_TEST", None, true));
        for v in ["", "1", "on", "true", "garbage"] {
            assert!(flag_in("CLANCY_TEST", Some(OsStr::new(v)), true), "{v:?}");
        }
        for v in ["0", "0 ", "off", "OFF", "false", "no", "\t0\r\n"] {
            assert!(!flag_in("CLANCY_TEST", Some(OsStr::new(v)), true), "{v:?}");
        }
    }

    #[test]
    fn waitable_latency_reads_1_to_4_or_the_default() {
        assert_eq!(super::parse_waitable_latency(None), 1);
        assert_eq!(super::parse_waitable_latency(Some("1")), 1);
        assert_eq!(super::parse_waitable_latency(Some(" 3 ")), 3);
        assert_eq!(super::parse_waitable_latency(Some("4")), 4);
        for bad in ["", "0", "5", "-1", "on", "garbage"] {
            assert_eq!(super::parse_waitable_latency(Some(bad)), 1, "{bad:?}");
        }
    }

    #[test]
    fn vram_governor_parse_says_what_the_log_says() {
        use super::parse_vram_governor;
        assert_eq!(parse_vram_governor(Some("0")), (0, false));
        assert_eq!(parse_vram_governor(Some("off")), (0, false));
        // V3.8 correction: 1 is shadow, as the log always said.
        assert_eq!(parse_vram_governor(Some("1")), (1, false));
        assert_eq!(parse_vram_governor(Some("shadow")), (1, false));
        assert_eq!(parse_vram_governor(Some("enforce")), (2, false));
        assert_eq!(parse_vram_governor(Some("2")), (2, false));
        assert_eq!(parse_vram_governor(Some("on")), (2, true));
        assert_eq!(parse_vram_governor(None), (1, false));
        assert_eq!(parse_vram_governor(Some("junk")), (1, false));
    }

    #[test]
    fn drain_allowance_refills_per_frame_and_forgives_debt() {
        use super::Allowance;
        use std::time::Duration;
        let mut a = Allowance::new();
        a.begin(10, 12 << 20, Duration::from_millis(4));
        assert_eq!(a.bytes_left, Some(24 << 20));
        assert_eq!(a.time_left, Some(Duration::from_millis(8)));
        // Mips spend 5, events spend the rest of the same submission.
        assert_eq!(a.debit(5 << 20, Duration::from_millis(2)), 0);
        assert_eq!(a.bytes_left, Some(19 << 20));
        // Next submission, same frame: no refill, carry stands.
        a.begin(10, 12 << 20, Duration::from_millis(4));
        assert_eq!(a.bytes_left, Some(19 << 20));
        assert_eq!(a.submissions, 2);
        // Overshoot is debt, counted, and the allowance floors at 0
        // (progress-only), never negative.
        assert_eq!(a.debit(25 << 20, Duration::from_millis(99)), 6 << 20);
        assert_eq!(a.bytes_left, Some(0));
        assert_eq!(a.time_left, Some(Duration::ZERO));
        // Next frame refills whole: debt does not spiral.
        a.begin(11, 12 << 20, Duration::from_millis(4));
        assert_eq!(a.bytes_left, Some(24 << 20));
        // No cap/budget configured: nothing to share.
        let mut b = Allowance::new();
        b.begin(1, 0, Duration::ZERO);
        assert_eq!(b.bytes_left, None);
        assert_eq!(b.time_left, None);
        assert_eq!(b.debit(1 << 30, Duration::from_secs(1)), 0);
    }

    #[test]
    fn hybrid_shadow_sampling_step_defaults_to_sixteen() {
        assert_eq!(super::parse_hybrid_every(None), 16);
        assert_eq!(super::parse_hybrid_every(Some("1")), 1);
        assert_eq!(super::parse_hybrid_every(Some(" 64 ")), 64);
        assert_eq!(super::parse_hybrid_every(Some("0")), 16);
        assert_eq!(super::parse_hybrid_every(Some("2048")), 16);
        assert_eq!(super::parse_hybrid_every(Some("all")), 16);
    }

    #[test]
    fn format_flag_log_deduplicates_prefix_and_var() {
        assert_eq!(
            super::format_flag_log("CLANCY_FOO", "fast path"),
            "perf: fast path (CLANCY_FOO)"
        );
        assert_eq!(
            super::format_flag_log("CLANCY_FOO", "perf: fast path"),
            "perf: fast path (CLANCY_FOO)"
        );
        assert_eq!(
            super::format_flag_log("CLANCY_FOO", "fast path (CLANCY_FOO)"),
            "perf: fast path (CLANCY_FOO)"
        );
        assert_eq!(
            super::format_flag_log("CLANCY_FOO", "perf: fast path (CLANCY_FOO)"),
            "perf: fast path (CLANCY_FOO)"
        );
    }
}
