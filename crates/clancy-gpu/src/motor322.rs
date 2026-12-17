//! BIGBIG V3.22 motor cells (impl322-motor): 8 GB-class residence
//! saving under pressure only, a deferred-pipeline cell, empty-heap
//! trim under pressure, and counters for quad-mask variants,
//! ExecuteIndirect drop reasons and dynamic-descriptor owners.
//! Every piece is opt-in OFF and runtime-only; with the flags off the
//! hooks are one OnceLock load and no behaviour changes. No gain is
//! claimed: each cell is judged by the A/B ladder (same route, no
//! Frame Generation, texture checkpoints), never by these counters.

use std::sync::atomic::{AtomicI64, AtomicU64, Ordering::Relaxed};

/// Cards at or under this budget are the 8 GB class the saving form
/// is for. A 16 GB card never activates it, flag or not: thinning
/// kept textures there without proven paging is the blurry-texture
/// failure the plan rejects.
pub(crate) const SAVING_MAX_BUDGET: u64 = 10 << 30;
/// Kept-mip ceiling while the saving form is active (the Bogdy
/// 8 GB form: kept 1024 MB, target 88%, best-fit texture heap).
pub(crate) const SAVING_KEPT_CAP: u64 = 1024 << 20;

/// What the VRAM-saving form decided for one kept-limit look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct VramSaving {
    pub(crate) limit: u64,
    pub(crate) active: bool,
    /// 0 off, 1 no budget, 2 card too big, 3 no pressure, 4 active.
    pub(crate) reason: usize,
}

/// The residence budget in its 8 GB form, pure: only with the flag
/// on, only on an 8 GB-class card, and only under pressure (use at
/// or past `target_pct`% of the budget, 88 by default) does the
/// kept ceiling fall to [`SAVING_KEPT_CAP`]. A lower explicit cap
/// already in `limit` stays lower; no pressure, no change at all,
/// so the form cannot degrade texture on a card that is coping.
pub(crate) fn vram_saving_limit(
    limit: u64,
    budget: u64,
    used: u64,
    enabled: bool,
    target_pct: u64,
) -> VramSaving {
    let inactive = |reason| VramSaving { limit, active: false, reason };
    if !enabled {
        return inactive(0);
    }
    if budget == 0 {
        return inactive(1);
    }
    if budget > SAVING_MAX_BUDGET {
        return inactive(2);
    }
    let pct = target_pct.clamp(50, 95);
    if u128::from(used) * 100 < u128::from(budget) * u128::from(pct) {
        return inactive(3);
    }
    VramSaving { limit: limit.min(SAVING_KEPT_CAP), active: true, reason: 4 }
}

/// Whether the saving form's pressure holds right now (for the
/// best-fit heap choice): flag on, 8 GB class, use past the target.
pub(crate) fn vram_saving_pressure() -> bool {
    if !crate::perf_flags::vram_saving() {
        return false;
    }
    crate::cardmem::figures().is_some_and(|f| {
        vram_saving_limit(u64::MAX, f.budget, f.used, true, crate::perf_flags::vram_saving_target_pct())
            .active
    })
}

/// True best-fit over free pieces `(heap, at, bytes)`: the smallest
/// piece that holds `len`, ties by heap then offset, so the choice
/// is deterministic. The standing choice is the fullest heap's
/// first fitting piece; under saving pressure the tightest piece
/// anywhere wins, leaving whole spaces for whole textures. Pure.
pub(crate) fn best_fit_piece(
    pieces: impl Iterator<Item = (usize, u64, u64)>,
    len: u64,
) -> Option<(usize, u64, u64)> {
    pieces
        .filter(|&(_, _, n)| n >= len)
        .min_by_key(|&(heap, at, n)| (n, heap, at))
}

/// Whether an empty card heap's spare may go now, pure: only under
/// card pressure, and either it has been empty long enough (the
/// standing rule) or the trim cell is on, which waives the idle
/// wait under pressure. Never without pressure: a spare released
/// and remade every frame is churn, not saving.
pub(crate) fn trim_empty_due(enabled: bool, pressure: bool, idle_long_enough: bool) -> bool {
    pressure && (enabled || idle_long_enough)
}

/// Whether a not-yet-made pipeline's ask may defer instead of
/// waiting, pure: only the opt-in cell, never a lasting pipeline
/// (its writes persist), never the culling chain (a dropped link
/// leaves indirect draws with stale counts), never a quad variant
/// (it already skips to its base pipeline), and only the first ask
/// (`already_dropped`): the next ask waits in full, so one pipeline
/// can cost at most one frame's draw, never vanish for good.
pub(crate) fn pipeline_defer_due(
    enabled: bool,
    lasting: bool,
    cull: bool,
    quad_variant: bool,
    already_dropped: bool,
) -> bool {
    enabled && !lasting && !cull && !quad_variant && !already_dropped
}

/// Who took dynamic descriptor slots (the census owners). The ring's
/// other tenants are named at the snapshot: the fixed heap-view
/// slot(s) and the per-thread chunk remainders; whatever is left is
/// `unknown`, which must read 0 for the census to close.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DescOwner {
    RootUav = 0,
    ListSingles = 1,
    MemoryDirectory = 2,
}

/// Why an ExecuteIndirect did or did not run. `Ran` and `MaskedOut`
/// (ran as nothing, by the title's own mask) are the non-drops;
/// every other variant is a fail-closed drop with its reason, so a
/// missing element can be named instead of guessed. Stride-12
/// dispatch/mesh records are counted apart: stride 12 is their
/// normal record, not an anomaly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Indirect {
    Ran = 0,
    MaskedOut = 1,
    SignatureLayout = 2,
    ArgsNotBuffer = 3,
    CountNotBuffer = 4,
    MultiArgSignature = 5,
    SkippedPipeline = 6,
    BuilderPipeline = 7,
    NoHostPipeline = 8,
    KindMismatch = 9,
    ArgsOutside = 10,
    CountOutside = 11,
    NoHostSignature = 12,
    NotBounded = 13,
    PrepareFailed = 14,
    MeshIndirectDropped = 15,
    Stride12Dispatch = 16,
    Stride12Mesh = 17,
}

/// One dynamic ring's snapshot for the census
/// (`descriptor::host::HostHeap::dynamic_census`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct DescCensus {
    pub(crate) dynamic: u32,
    pub(crate) used: u32,
    pub(crate) free: u32,
    pub(crate) largest_run: u32,
    pub(crate) fixed: u32,
    pub(crate) chunk_remainder: u32,
}

const INDIRECT_NAMES: [&str; 18] = [
    "ran",
    "masked-out",
    "signature-layout",
    "args-not-buffer",
    "count-not-buffer",
    "multi-arg-signature",
    "skipped-pipeline",
    "builder-pipeline",
    "no-host-pipeline",
    "kind-mismatch",
    "args-outside-buffers",
    "count-outside-buffers",
    "no-host-signature",
    "not-bounded",
    "prepare-failed",
    "mesh-indirect-dropped",
    "stride12-dispatch",
    "stride12-mesh",
];

static VRAM_REASONS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];
static BEST_FIT_TAKES: AtomicU64 = AtomicU64::new(0);
static HEAP_TRIMS: AtomicU64 = AtomicU64::new(0);
static PIPELINE_DEFERRED: AtomicU64 = AtomicU64::new(0);
/// Quad-mask: variants asked for first time, made, made with a pixel
/// stage, kept resident, not kept (commit guard), asks that skipped
/// to the base pipeline while the variant was being made.
static QUAD: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
static INDIRECT: [AtomicU64; 18] = [const { AtomicU64::new(0) }; 18];
/// Descriptor census: slots taken and refused per owner in the
/// window, and the live slots per owner (never swapped: the census
/// closes against the ring snapshot).
static DESC_TAKEN: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static DESC_REFUSED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static DESC_LIVE: [AtomicI64; 3] = [const { AtomicI64::new(0) }; 3];

pub(crate) fn note_vram_saving(decision: VramSaving) {
    if crate::perf_flags::vram_saving() {
        VRAM_REASONS[decision.reason].fetch_add(1, Relaxed);
    }
}

pub(crate) fn note_best_fit_take() {
    BEST_FIT_TAKES.fetch_add(1, Relaxed);
}

pub(crate) fn note_heap_trim() {
    HEAP_TRIMS.fetch_add(1, Relaxed);
}

pub(crate) fn note_pipeline_deferred() {
    PIPELINE_DEFERRED.fetch_add(1, Relaxed);
}

pub(crate) fn note_quad_asked() {
    if crate::perf_flags::quad_mask_stats() {
        QUAD[0].fetch_add(1, Relaxed);
    }
}

pub(crate) fn note_quad_made(stage: bool) {
    if crate::perf_flags::quad_mask_stats() {
        QUAD[1].fetch_add(1, Relaxed);
        if stage {
            QUAD[2].fetch_add(1, Relaxed);
        }
    }
}

pub(crate) fn note_quad_kept(kept: bool) {
    if crate::perf_flags::quad_mask_stats() {
        QUAD[if kept { 3 } else { 4 }].fetch_add(1, Relaxed);
    }
}

pub(crate) fn note_quad_skipped() {
    if crate::perf_flags::quad_mask_stats() {
        QUAD[5].fetch_add(1, Relaxed);
    }
}

pub(crate) fn note_indirect(what: Indirect) {
    if crate::perf_flags::indirect_stats() {
        INDIRECT[what as usize].fetch_add(1, Relaxed);
    }
}

pub(crate) fn note_desc_taken(owner: DescOwner, n: u32) {
    if crate::perf_flags::descriptor_census() {
        DESC_TAKEN[owner as usize].fetch_add(u64::from(n), Relaxed);
        DESC_LIVE[owner as usize].fetch_add(i64::from(n), Relaxed);
    }
}

pub(crate) fn note_desc_refused(owner: DescOwner, n: u32) {
    if crate::perf_flags::descriptor_census() {
        DESC_REFUSED[owner as usize].fetch_add(u64::from(n), Relaxed);
    }
}

pub(crate) fn note_desc_released(owner: DescOwner, n: u32) {
    if crate::perf_flags::descriptor_census() {
        DESC_LIVE[owner as usize].fetch_sub(i64::from(n), Relaxed);
    }
}

/// The census arithmetic, pure: `unknown` is what the ring holds
/// that no named owner accounts for. It must be 0 (with the census
/// on from the start); a negative value means a release was counted
/// for a take the census never saw, and is said as it stands.
pub(crate) fn census_unknown(used: i64, fixed: i64, owners_live: i64, chunk_remainder: i64) -> i64 {
    used - fixed - owners_live - chunk_remainder
}


// ---- Bogdy/LARP audit (V4.00): counters for the pieces with no
// proven equivalent yet. Ideas reimplemented from the audit, no
// code copied; every piece stays a counter until an A/B on the
// frozen route proves it. Equivalents already standing and NOT
// recounted: heapfeed mapped-direct (GPU_UPLOAD fed heap),
// governor pressure zones + VRAM saving (VRAM guard form),
// submit coalesce/ahead (sendprep's overlap, unsplit), mesh
// warm (prebind form for mesh), descriptor census + caller=,
// thin/subrender/DS/early threads, wave32/shader-opt/fast-fp.

/// Geometric place-slab size in u32 words for refill number
/// `refills` (0-based), pure: 256 words doubling to a 2048 cap,
/// always a multiple of 4. The audit's slab reserves scratch
/// words in geometric slabs instead of exact sizes; here it only
/// sizes what a slab would have covered.
pub(crate) fn place_slab_words(refills: u32) -> usize {
    (256usize << refills.min(3)).min(2048)
}

/// Whether a submission is a sendprep split candidate, pure:
/// at least two lists and a preparation weight past the floor
/// (512 on a 12-thread-or-smaller CPU, 256 above it -- the
/// audit's anti-oversplit floors, kept as the counter's ruler).
pub(crate) fn sendprep_candidate(lists: usize, weight: u64, logical: usize) -> bool {
    let floor = if logical <= 12 { 512 } else { 256 };
    lists >= 2 && weight >= floor
}

/// Whether an AMD VRAM guard would enter now, pure: AMD card,
/// a real budget, and use at or past `pct`% of it (88 in the
/// audit). The standing governor already zones pressure at
/// 85/92/97 and the saving form trims kept mips under its own
/// flag; this only counts how often the guard line is crossed
/// on a big card, where neither trims by default.
pub(crate) fn vram_guard_would_enter(amd: bool, used: u64, budget: u64, pct: u64) -> bool {
    amd && budget > 0
        && u128::from(used) * 100 >= u128::from(budget) * u128::from(pct.clamp(50, 99))
}

/// Whether a made pipeline is a worker-prebind candidate, pure:
/// made on a worker, not while the title holds the input (the
/// mesh-warm conditions), and not a mesh pipeline (those already
/// have `CLANCY_MESH_WARM`). Graphics/compute prebind is the
/// unproven piece; this counts its population.
pub(crate) fn prebind_candidate(mesh: bool, worker: bool, holding: bool) -> bool {
    !mesh && worker && !holding
}

static BOGDY: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

/// One scratch-words reservation (`HostList::scratch_view`):
/// counted, and whether one geometric slab (2048 words) would
/// have covered it whole.
pub(crate) fn note_bogdy_scratch(len: u64) {
    if crate::perf_flags::bogdy_audit_stats() {
        BOGDY[0].fetch_add(1, Relaxed);
        BOGDY[1].fetch_add(len, Relaxed);
        if len <= (place_slab_words(3) as u64) * 4 {
            BOGDY[2].fetch_add(1, Relaxed);
        }
    }
}

/// One late submission of `lists` lists (`Host::execute_late`):
/// weight is counted as lists alone (the preparation weight the
/// audit splits on is not measured here, so the candidate count
/// is an upper bound said as such in the line).
pub(crate) fn note_bogdy_submission(lists: usize) {
    if crate::perf_flags::bogdy_audit_stats() {
        BOGDY[3].fetch_add(1, Relaxed);
        let logical = std::thread::available_parallelism().map_or(12, |n| n.get());
        if sendprep_candidate(lists, (lists as u64) * 64, logical) {
            BOGDY[4].fetch_add(1, Relaxed);
            BOGDY[5].fetch_add(lists as u64, Relaxed);
        }
    }
}

/// One pipeline made on a worker (`pipeline::make`): counted
/// when it is a prebind candidate the mesh warm does not cover.
pub(crate) fn note_bogdy_prebind(mesh: bool, worker: bool, holding: bool) {
    if crate::perf_flags::bogdy_audit_stats() && prebind_candidate(mesh, worker, holding) {
        BOGDY[6].fetch_add(1, Relaxed);
    }
}

/// One submission done (`crate::texevents::prep_submission`): every
/// 1,000, the cells' counters are said and begun again. Off (every
/// flag): one load each and nothing counted, no clock, no snapshot.
/// Staged/event-view nulls by why (V4.08 counter): 1 no entry,
/// 2 another description, 3 no memory, 4 refused by the host,
/// 5 made but not yet filled, 9 creation view. Counted only
/// while the descriptor census runs; counter only, no retry
/// by age until this condemns.
static STAGED_NULL: [AtomicU64; 10] = [const { AtomicU64::new(0) }; 10];
const STAGED_NULL_NAMES: [&str; 10] = [
    "", "no entry", "another description", "no memory (address 0)",
    "refused by the host", "made, its texture not yet copied", "", "", "",
    "a mip handle's view before its texture (its creation view)",
];

/// Repeat age of staged nulls (V4.11 counter): the same slot
/// born null for the same reason again, aged in submissions
/// since its first null. Slot-keyed, not texture identity (a
/// slot can be reused), so it bounds the phenomenon instead of
/// naming a texture: repeats past 30,000 submissions are the
/// old-null mass a retry-by-age cell would need to condemn.
/// Bounded map, cleared when full; census-gated, counter only.
static STAGED_NULL_AGE: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static SUBMISSIONS_TOTAL: AtomicU64 = AtomicU64::new(0);

/// Age bucket of a repeat: 0 first sight, 1 repeat within
/// 30,000 submissions, 2 repeat older than that. Pure.
pub(crate) fn staged_null_age_bucket(first: Option<u64>, now: u64) -> usize {
    match first {
        None => 0,
        Some(at) if now.saturating_sub(at) > 30_000 => 2,
        Some(_) => 1,
    }
}

pub(crate) fn note_staged_null(why: u8) {
    note_staged_null_at(why, 0);
}

pub(crate) fn note_staged_null_at(why: u8, slot: u64) {
    if why == 0 || !crate::perf_flags::descriptor_census() {
        return;
    }
    STAGED_NULL[usize::from(why).min(9)].fetch_add(1, Relaxed);
    if slot == 0 {
        return;
    }
    use std::collections::HashMap;
    use std::sync::Mutex;
    static FIRST: Mutex<Option<HashMap<(u64, u8), u64>>> = Mutex::new(None);
    let now = SUBMISSIONS_TOTAL.load(Relaxed);
    let mut guard = FIRST.lock().unwrap_or_else(|e| e.into_inner());
    let map = guard.get_or_insert_with(HashMap::new);
    if map.len() >= 4096 {
        map.clear();
    }
    let first = map.get(&(slot, why)).copied();
    let bucket = staged_null_age_bucket(first, now);
    STAGED_NULL_AGE[bucket].fetch_add(1, Relaxed);
    map.entry((slot, why)).or_insert(now);
}

fn staged_null_age_take() -> [u64; 3] {
    [
        STAGED_NULL_AGE[0].swap(0, Relaxed),
        STAGED_NULL_AGE[1].swap(0, Relaxed),
        STAGED_NULL_AGE[2].swap(0, Relaxed),
    ]
}

fn staged_null_take() -> Vec<(&'static str, u64)> {
    (1..10)
        .map(|i| (STAGED_NULL_NAMES[i], STAGED_NULL[i].swap(0, Relaxed)))
        .filter(|&(_, n)| n > 0)
        .collect()
}

/// Remake shadow counts (V4.09): total, unchanged, away, null,
/// changed, unchanged us, total us. Counter only.
static REMAKE: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];

/// Which remake class a slot is: 1 unchanged (same record key,
/// view present), 2 away (held view of another texture), 3
/// null (no view), 4 changed. Pure; `away` is the caller's
/// REMADE_AWAY judgement.
pub(crate) fn remake_class(prev_made: u64, current: u64, away: bool) -> usize {
    if away {
        2
    } else if current == 0 {
        3
    } else if prev_made == current {
        1
    } else {
        4
    }
}

thread_local! {
    /// Class of the remake this thread is making, for its time.
    static REMAKE_CLASS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub(crate) fn note_remake(prev_made: u64, current: u64, away: bool) -> usize {
    let class = remake_class(prev_made, current, away);
    REMAKE_CLASS.set(class);
    if crate::perf_flags::remake_stats() {
        REMAKE[0].fetch_add(1, Relaxed);
        REMAKE[class].fetch_add(1, Relaxed);
    }
    class
}

pub(crate) fn note_remake_us(us: u64) {
    if crate::perf_flags::remake_stats() {
        REMAKE[6].fetch_add(us, Relaxed);
        if REMAKE_CLASS.get() == 1 {
            REMAKE[5].fetch_add(us, Relaxed);
        }
    }
    REMAKE_CLASS.set(0);
}

/// Copy-flush shadow counts (V4.09): sends, runs, multi-run
/// sends, runs in multi-run sends, bytes, submissions today
/// for multi-run sends without the barrier. Counter only.
static COPY_FLUSH: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

pub(crate) fn note_copy_flush(runs: u64, bytes: u64, barriers_on: bool) {
    if !crate::perf_flags::copy_flush_stats() {
        return;
    }
    COPY_FLUSH[0].fetch_add(1, Relaxed);
    COPY_FLUSH[1].fetch_add(runs, Relaxed);
    COPY_FLUSH[4].fetch_add(bytes, Relaxed);
    if runs > 1 {
        COPY_FLUSH[2].fetch_add(1, Relaxed);
        COPY_FLUSH[3].fetch_add(runs, Relaxed);
        if !barriers_on {
            COPY_FLUSH[5].fetch_add(runs, Relaxed);
        }
    }
}

pub(crate) fn window_tick() {
    let vram = crate::perf_flags::vram_saving();
    let quad = crate::perf_flags::quad_mask_stats();
    let indirect = crate::perf_flags::indirect_stats();
    let census = crate::perf_flags::descriptor_census();
    let bogdy = crate::perf_flags::bogdy_audit_stats();
    let heartbeat = crate::perf_flags::paging_heartbeat();
    let remake = crate::perf_flags::remake_stats();
    let copy_flush = crate::perf_flags::copy_flush_stats();
    let root = crate::perf_flags::root_stats();
    if !vram && !quad && !indirect && !census && !bogdy && !heartbeat && !remake && !copy_flush && !root
        && !crate::perf_flags::pipeline_defer()
        && !crate::perf_flags::heap_trim_empty()
    {
        return;
    }
    static SUBMISSIONS: AtomicU64 = AtomicU64::new(0);
    let n = SUBMISSIONS.fetch_add(1, Relaxed) + 1;
    SUBMISSIONS_TOTAL.store(n, Relaxed);
    if !n.is_multiple_of(1000) {
        return;
    }
    if vram || crate::perf_flags::heap_trim_empty() {
        let r: Vec<u64> = VRAM_REASONS.iter().map(|c| c.swap(0, Relaxed)).collect();
        tracing::info!(
            "motor322 vram saving (CLANCY_VRAM_SAVING, target {}%): looks no-budget {}, card-too-big {}, \
             no-pressure {}, active {}; best-fit takes {}; empty-heap trims {} (CLANCY_HEAP_TRIM_EMPTY)",
            crate::perf_flags::vram_saving_target_pct(),
            r[1],
            r[2],
            r[3],
            r[4],
            BEST_FIT_TAKES.swap(0, Relaxed),
            HEAP_TRIMS.swap(0, Relaxed),
        );
    }
    if crate::perf_flags::pipeline_defer() {
        tracing::info!(
            "motor322 pipeline defer (CLANCY_PIPELINE_DEFER): {} first asks deferred instead of waiting \
             (next ask waits in full; lasting/cull/quad never defer)",
            PIPELINE_DEFERRED.swap(0, Relaxed),
        );
    }
    if quad {
        let q: Vec<u64> = QUAD.iter().map(|c| c.swap(0, Relaxed)).collect();
        tracing::info!(
            "motor322 quad-mask (CLANCY_QUAD_MASK_STATS): variants asked {}, made {} ({} with a pixel stage), \
             kept resident {}, not kept {}, asks skipped to the base pipeline {}",
            q[0], q[1], q[2], q[3], q[4], q[5],
        );
    }
    if indirect {
        let counts: Vec<String> = INDIRECT
            .iter()
            .enumerate()
            .map(|(i, c)| (i, c.swap(0, Relaxed)))
            .filter(|&(_, n)| n > 0)
            .map(|(i, n)| format!("{} {n}", INDIRECT_NAMES[i]))
            .collect();
        tracing::info!(
            "motor322 execute-indirect (CLANCY_INDIRECT_STATS), 1000 submissions: {}",
            if counts.is_empty() { "none".to_owned() } else { counts.join(", ") },
        );
    }
    if bogdy {
        let b: Vec<u64> = BOGDY.iter().map(|c| c.swap(0, Relaxed)).collect();
        let guard = crate::cardmem::figures().map_or((0, 0), |f| {
            let amd = crate::host::host().is_some_and(|h| h.is_amd());
            (u64::from(vram_guard_would_enter(amd, f.used, f.budget, 88)), f.budget >> 20)
        });
        tracing::info!(
            "bogdy400 audit (CLANCY_BOGDY_AUDIT_STATS), 1000 submissions: scratch reservations {} \
             ({} bytes, {} inside one 2048-word slab); late submissions {}, sendprep candidates {} \
             ({} lists, upper bound: weight counted as lists only); worker prebind candidates {} \
             (mesh warm already covers mesh); AMD VRAM guard at 88% would-enter {} (budget {} MB)",
            b[0], b[1], b[2], b[3], b[4], b[5], b[6], guard.0, guard.1,
        );
    }
    if remake {
        let r: Vec<u64> = REMAKE.iter().map(|c| c.swap(0, Relaxed)).collect();
        tracing::info!(
            "motor322 remake shadow (CLANCY_REMAKE_STATS), 1000 submissions: remakes {} unchanged {} away {} null {} changed {}; unchanged {} us of {} us total (counter only, nothing skipped)",
            r[0], r[1], r[2], r[3], r[4], r[5], r[6],
        );
    }
    if copy_flush {
        let c: Vec<u64> = COPY_FLUSH.iter().map(|x| x.swap(0, Relaxed)).collect();
        tracing::info!(
            "motor322 copy flush shadow (CLANCY_COPY_FLUSH_STATS), 1000 submissions: sends {} runs {} multi-run sends {} runs in them {} bytes {}; submissions today for multi-run sends without the barrier {} (counter only, nothing joined, no enhanced barrier)",
            c[0], c[1], c[2], c[3], c[4], c[5],
        );
    }
    if root {
        let r = crate::pipeline::promote::root_stats_take();
        tracing::info!(
            "motor322 root shadow (CLANCY_ROOT_STATS), 1000 submissions: pipelines {} legacy dwords under32 {} 32-47 {} 48-55 {} 56-59 {} 60-63 {} 64+ {}; candidates {} promoted {} dropped {} (counter only, nothing promoted or reordered by this)",
            r[0], r[1], r[2], r[3], r[4], r[5], r[6], r[7], r[8], r[9],
        );
    }
    if heartbeat {
        let h = crate::texevents::paging_heartbeat_take();
        tracing::info!(
            "motor322 paging heartbeat (CLANCY_PAGING_HEARTBEAT), 1000 submissions: drain waits on the texture thread under 50 ms {}, 50-200 {}, 200-1000 {}, over 1000 {}; total {} ms, max {} ms (counter only, nothing released)",
            h[0], h[1], h[2], h[3], h[4], h[5],
        );
    }
    if census {
        let taken: Vec<u64> = DESC_TAKEN.iter().map(|c| c.swap(0, Relaxed)).collect();
        let refused: Vec<u64> = DESC_REFUSED.iter().map(|c| c.swap(0, Relaxed)).collect();
        let live: Vec<i64> = DESC_LIVE.iter().map(|c| c.load(Relaxed)).collect();
        // Owners are counted across heaps, so the rings are summed
        // before closing the census (usually one view heap).
        let snaps = crate::descriptor::dynamic_census();
        let snap = DescCensus {
            dynamic: snaps.iter().map(|s| s.dynamic).sum(),
            used: snaps.iter().map(|s| s.used).sum(),
            free: snaps.iter().map(|s| s.free).sum(),
            largest_run: snaps.iter().map(|s| s.largest_run).max().unwrap_or(0),
            fixed: snaps.iter().map(|s| s.fixed).sum(),
            chunk_remainder: snaps.iter().map(|s| s.chunk_remainder).sum(),
        };
        {
            let unknown = census_unknown(
                i64::from(snap.used),
                i64::from(snap.fixed),
                live.iter().sum(),
                i64::from(snap.chunk_remainder),
            );
            tracing::info!(
                "motor322 descriptor census (CLANCY_DESCRIPTOR_CENSUS): ring {} used {} free {} largest-run {}; \
                 owners live root-uav {} list-singles {} memory-directory {}, fixed {}, chunk-remainder {}, \
                 unknown {unknown} (must be 0); taken root-uav {} list-singles {} directory {}, \
                 refused root-uav {} list-singles {} directory {}",
                snap.dynamic,
                snap.used,
                snap.free,
                snap.largest_run,
                live[0],
                live[1],
                live[2],
                snap.fixed,
                snap.chunk_remainder,
                taken[0],
                taken[1],
                taken[2],
                refused[0],
                refused[1],
                refused[2],
            );
            // V4.08 staged-null counter: event views born null
            // by reason since the last line. Counter only; a
            // retry-by-age cell exists only if this condemns.
            let staged = staged_null_take();
            let age = staged_null_age_take();
            tracing::info!(
                "motor322 staged-null (CLANCY_DESCRIPTOR_CENSUS), 1000 submissions: {}; slot repeat age first/young/over-30000-submissions {}/{}/{} (counter only, no retry)",
                if staged.is_empty() {
                    "none".to_owned()
                } else {
                    staged.iter().map(|(why, n)| format!("{why} {n}")).collect::<Vec<_>>().join(", ")
                },
                age[0], age[1], age[2],
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[test]
    fn staged_null_age_buckets_are_exact() {
        assert_eq!(staged_null_age_bucket(None, 50_000), 0);
        assert_eq!(staged_null_age_bucket(Some(1_000), 31_000), 1);
        assert_eq!(staged_null_age_bucket(Some(1_000), 31_001), 2);
        assert_eq!(staged_null_age_bucket(Some(9_000), 1_000), 1);
    }

    #[test]
    fn remake_class_matrix_is_exact() {
        assert_eq!(remake_class(7, 7, false), 1);
        assert_eq!(remake_class(7, 7, true), 2);
        assert_eq!(remake_class(7, 0, false), 3);
        assert_eq!(remake_class(0, 0, false), 3);
        assert_eq!(remake_class(7, 8, false), 4);
        assert_eq!(remake_class(0, 8, false), 4);
    }

    #[test]
    fn vram_saving_only_on_8gb_class_under_pressure() {
        let gb = 1u64 << 30;
        // Off: nothing changes, whatever the card.
        assert_eq!(vram_saving_limit(2048 << 20, 8 * gb, 8 * gb, false, 88).limit, 2048 << 20);
        // 16 GB class: inactive even at full use.
        let big = vram_saving_limit(2048 << 20, 16 * gb, 16 * gb, true, 88);
        assert!(!big.active && big.reason == 2 && big.limit == 2048 << 20);
        // 8 GB, no pressure (80% < 88%): inactive, limit untouched.
        let calm = vram_saving_limit(2048 << 20, 8 * gb, 8 * gb / 5 * 4, true, 88);
        assert!(!calm.active && calm.reason == 3 && calm.limit == 2048 << 20);
        // 8 GB at 90% (past the 88% target): active, kept ceiling is the 1024 MiB form.
        let hot = vram_saving_limit(2048 << 20, 8 * gb, 8 * gb * 9 / 10, true, 88);
        assert!(hot.active && hot.limit == SAVING_KEPT_CAP);
        // A lower explicit cap stays lower; keep-nothing stays nothing.
        assert_eq!(vram_saving_limit(512 << 20, 8 * gb, 8 * gb, true, 88).limit, 512 << 20);
        assert_eq!(vram_saving_limit(0, 8 * gb, 8 * gb, true, 88).limit, 0);
        // No budget reported: inactive, never a guess.
        assert_eq!(vram_saving_limit(2048 << 20, 0, 0, true, 88).reason, 1);
    }

    #[test]
    fn best_fit_picks_the_tightest_piece_deterministically() {
        let pieces = [(0usize, 0u64, 4096u64), (0, 8192, 1024), (1, 0, 2048), (1, 4096, 512)];
        assert_eq!(best_fit_piece(pieces.into_iter(), 1000), Some((0, 8192, 1024)));
        assert_eq!(best_fit_piece(pieces.into_iter(), 4096), Some((0, 0, 4096)));
        assert_eq!(best_fit_piece(pieces.into_iter(), 8192), None);
        // Tie: lower heap, then lower offset.
        let tied = [(2usize, 0u64, 1024u64), (1, 4096, 1024), (1, 0, 1024)];
        assert_eq!(best_fit_piece(tied.into_iter(), 1), Some((1, 0, 1024)));
    }

    #[test]
    fn trim_empty_needs_pressure_and_defer_never_touches_lasting() {
        assert!(trim_empty_due(true, true, false));
        assert!(trim_empty_due(false, true, true));
        assert!(!trim_empty_due(true, false, true));
        assert!(!trim_empty_due(false, true, false));
        assert!(pipeline_defer_due(true, false, false, false, false));
        assert!(!pipeline_defer_due(false, false, false, false, false));
        assert!(!pipeline_defer_due(true, true, false, false, false));
        assert!(!pipeline_defer_due(true, false, true, false, false));
        assert!(!pipeline_defer_due(true, false, false, true, false));
        assert!(!pipeline_defer_due(true, false, false, false, true));
    }

    #[test]
    fn bogdy_audit_decisions_are_pure_and_bounded() {
        assert_eq!(place_slab_words(0), 256);
        assert_eq!(place_slab_words(1), 512);
        assert_eq!(place_slab_words(3), 2048);
        assert_eq!(place_slab_words(99), 2048);
        // Sendprep: two lists and the floor, by CPU size.
        assert!(!sendprep_candidate(1, 9999, 12));
        assert!(!sendprep_candidate(8, 511, 12));
        assert!(sendprep_candidate(8, 512, 12));
        assert!(sendprep_candidate(4, 256, 16));
        assert!(!sendprep_candidate(4, 255, 16));
        // VRAM guard: AMD only, real budget, 88% line.
        assert!(vram_guard_would_enter(true, 88, 100, 88));
        assert!(!vram_guard_would_enter(true, 87, 100, 88));
        assert!(!vram_guard_would_enter(false, 100, 100, 88));
        assert!(!vram_guard_would_enter(true, 100, 0, 88));
        // Prebind: worker-made, not holding, mesh already covered.
        assert!(prebind_candidate(false, true, false));
        assert!(!prebind_candidate(true, true, false));
        assert!(!prebind_candidate(false, false, false));
        assert!(!prebind_candidate(false, true, true));
    }

    #[test]
    fn census_unknown_closes_or_says_so() {
        // 131072 ring, all free but the fixed slot and the directory.
        assert_eq!(census_unknown(1025, 1, 1024, 0), 0);
        assert_eq!(census_unknown(2000, 1, 1024, 16), 959);
        assert_eq!(census_unknown(100, 1, 200, 0), -101);
    }
}
