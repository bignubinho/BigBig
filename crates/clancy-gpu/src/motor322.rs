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

/// One submission done (`crate::texevents::prep_submission`): every
/// 1,000, the cells' counters are said and begun again. Off (every
/// flag): one load each and nothing counted, no clock, no snapshot.
pub(crate) fn window_tick() {
    let vram = crate::perf_flags::vram_saving();
    let quad = crate::perf_flags::quad_mask_stats();
    let indirect = crate::perf_flags::indirect_stats();
    let census = crate::perf_flags::descriptor_census();
    if !vram && !quad && !indirect && !census && !crate::perf_flags::pipeline_defer()
        && !crate::perf_flags::heap_trim_empty()
    {
        return;
    }
    static SUBMISSIONS: AtomicU64 = AtomicU64::new(0);
    let n = SUBMISSIONS.fetch_add(1, Relaxed) + 1;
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
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn census_unknown_closes_or_says_so() {
        // 131072 ring, all free but the fixed slot and the directory.
        assert_eq!(census_unknown(1025, 1, 1024, 0), 0);
        assert_eq!(census_unknown(2000, 1, 1024, 16), 959);
        assert_eq!(census_unknown(100, 1, 200, 0), -101);
    }
}
