//! `CLANCY_HEAP_PROBE=1` (opt-in, default off, runtime-only): the split of
//! the heap-buffer pass (`draw::State::heap_buffers`) and of what its
//! refreshes cost at submission, said in the log every 256 normal passes
//! as two `heap_probe v1 kind=pass|submit` key=value lines.
//!
//! Design: `hlslcpp2-probe-design.md`. No clock per item: phase marks in
//! the pass only, and the per-copy update time is the one `Batch::update`
//! already reads. No atomic per copy on the pass thread (locals summed
//! once a pass); wide-flush jobs write sharded counters (job index % 8).
//! Off: one `OnceLock` load per pass/submission and predictable branches.
//! A complete (`all`) pass is counted apart and kept out of the phase
//! averages/histograms: the decision is about the steady regime.
//! Detile is deliberately not counted here (separate front).

use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const WINDOW: u64 = 256;
const PHASE_EDGES: [u64; 7] = [100, 250, 500, 1000, 2000, 4000, 8000];
const PREP_EDGES: [u64; 11] = [
    500, 1000, 2000, 3000, 4000, 5000, 6500, 8000, 10000, 13000, 16000,
];

/// Bucket of `us` under `edges`: first edge above it, else the last bucket.
fn bucket(us: u64, edges: &[u64]) -> usize {
    edges.iter().position(|&e| us < e).unwrap_or(edges.len())
}

/// Which origin class a gathered copy's plain refreshes came from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Class {
    HeapWatched = 0,
    HeapUnwatched = 1,
    Mixed = 2,
    Other = 3,
    Exact = 4,
}

const CLASSES: usize = 5;
/// Per class: copies, dirty (copied > 0), span bytes, copied bytes, update us.
const COPY_FIELDS: usize = 5;
const SHARDS: usize = 8;

pub(crate) fn classify(heap_members: u32, other_members: u32, unwatched: bool) -> Class {
    match (heap_members > 0, other_members > 0) {
        (true, true) => Class::Mixed,
        (true, false) if unwatched => Class::HeapUnwatched,
        (true, false) => Class::HeapWatched,
        _ => Class::Other,
    }
}

/// One normal (or complete) pass, measured by the caller.
#[derive(Default, Clone, Copy)]
pub(crate) struct PassSample {
    pub all: bool,
    pub frame: u64,
    pub collect_us: u64,
    pub bywatch_us: u64,
    pub resolve_us: u64,
    pub spans_us: u64,
    pub refresh_us: u64,
    pub other_us: u64,
    pub total_us: u64,
    pub bywatch_keys: u64,
    pub bywatch_hit_keys: u64,
    pub changes_raw: u64,
    pub changes_joined: u64,
    pub named: u64,
    pub why: [u64; 5],
    pub resolve_changed: u64,
    pub views: u64,
    pub slots_total: u64,
    pub copies: u64,
    pub spans_rebuild: u64,
    pub skip_unwatched: u64,
    pub owned: u64,
    pub owned_first: u64,
    pub defer: u64,
    pub defer_dup: u64,
    pub bytes_defer: u64,
    pub bytes_owned: u64,
    /// Resolve split (V4.13, probe only): nanoseconds summed
    /// over the named slots, mirror / found / update / queue.
    pub resolve_mirror_ns: u64,
    pub resolve_found_ns: u64,
    pub resolve_update_ns: u64,
    pub resolve_queue_ns: u64,
    /// V4.19 phase marks (probe only): HEAP_PICKS lock wait
    /// at pass entry, Rust snapshot vs kernel flush/emit
    /// inside spans, refresh loop vs bulk hold inside
    /// refresh, and final vector capacities (alloc proxy).
    pub lock_us: u64,
    pub spans_snapshot_us: u64,
    pub spans_kernel_us: u64,
    pub refresh_loop_us: u64,
    pub hold_bulk_us: u64,
    pub holds_capacity: u64,
    pub slots_capacity: u64,
    /// V4.21: wait for the whole-pass lock at entry, before
    /// `started` -- contention that used to hide outside
    /// `picked_ms` and the probe alike.
    pub whole_pass_lock_us: u64,
}

// Pass aggregates, by index.
const P_PASSES: usize = 0;
const P_ALL_PASSES: usize = 1;
const P_ALL_US: usize = 2;
const P_COLLECT: usize = 3;
const P_BYWATCH: usize = 4;
const P_RESOLVE: usize = 5;
const P_SPANS: usize = 6;
const P_REFRESH: usize = 7;
const P_OTHER: usize = 8;
const P_TOTAL: usize = 9;
const P_BYWATCH_KEYS: usize = 10;
const P_BYWATCH_HIT: usize = 11;
const P_CHANGES_RAW: usize = 12;
const P_CHANGES_JOINED: usize = 13;
const P_NAMED: usize = 14;
const P_WHY: usize = 15; // 5
const P_RESOLVE_CHANGED: usize = 20;
const P_VIEWS: usize = 21;
const P_SLOTS_TOTAL: usize = 22;
const P_COPIES: usize = 23;
const P_SPANS_REBUILD: usize = 24;
const P_SKIP: usize = 25;
const P_OWNED: usize = 26;
const P_OWNED_FIRST: usize = 27;
const P_DEFER: usize = 28;
const P_DEFER_DUP: usize = 29;
const P_BYTES_DEFER: usize = 30;
const P_BYTES_OWNED: usize = 31;
const P_FRAME_LAST: usize = 32;
const P_RESOLVE_MIRROR_NS: usize = 33; // 4: mirror, found, update, queue
const P_LOCK: usize = 37;
const P_SPANS_SNAPSHOT: usize = 38;
const P_SPANS_KERNEL: usize = 39;
const P_REFRESH_LOOP: usize = 40;
const P_HOLD_BULK: usize = 41;
const P_HOLDS_CAP: usize = 42;
const P_SLOTS_CAP: usize = 43;
const P_WHOLE_LOCK: usize = 44;
const P_WHOLE_LOCK_MAX: usize = 45;
const P_N: usize = 46;

static PASS: [AtomicU64; P_N] = [const { AtomicU64::new(0) }; P_N];
/// Phase histograms: collect, bywatch, resolve, spans, refresh, total.
static HIST: [[AtomicU64; 8]; 6] = [const { [const { AtomicU64::new(0) }; 8] }; 6];

// Submission aggregates, by index.
const S_SUBMISSIONS: usize = 0;
const S_PREP_US: usize = 1;
const S_STEPS: usize = 2; // 7: refresh_heap, refresh_other, exact, copy, fill, run_host, gpu_write
const S_FLUSHES: usize = 9;
const S_WIDE_FLUSHES: usize = 10;
const S_WIDE_JOBS: usize = 11;
const S_FLUSH_WALL_US: usize = 12;
/// V4.21: the `copies_held` key walk in `Touch::of`, the
/// second hash pass at submission, outside `picked_ms`.
const S_TOUCH_US: usize = 13;
const S_TOUCH_LISTS: usize = 14;
const S_N: usize = 15;

static SUBMIT: [AtomicU64; S_N] = [const { AtomicU64::new(0) }; S_N];
static PREP_HIST: [AtomicU64; 12] = [const { AtomicU64::new(0) }; 12];
static COPY: [[AtomicU64; CLASSES * COPY_FIELDS]; SHARDS] =
    [const { [const { AtomicU64::new(0) }; CLASSES * COPY_FIELDS] }; SHARDS];

fn add(at: &AtomicU64, v: u64) {
    if v != 0 {
        at.fetch_add(v, Ordering::Relaxed);
    }
}

/// One gathered copy updated at submission. `shard` spreads wide jobs.
pub(crate) fn record_copy(
    shard: usize,
    class: Class,
    span_bytes: u64,
    copied_bytes: u64,
    update_us: u64,
) {
    let base = class as usize * COPY_FIELDS;
    let row = &COPY[shard % SHARDS];
    row[base].fetch_add(1, Ordering::Relaxed);
    if copied_bytes > 0 {
        row[base + 1].fetch_add(1, Ordering::Relaxed);
    }
    add(&row[base + 2], span_bytes);
    add(&row[base + 3], copied_bytes);
    add(&row[base + 4], update_us);
}

/// Steps of one submission, by kind (see `S_STEPS`).
pub(crate) fn record_steps(steps: [u64; 7]) {
    for (i, v) in steps.into_iter().enumerate() {
        add(&SUBMIT[S_STEPS + i], v);
    }
}

/// Flushes of one submission: all, wide, wide jobs, wide wall us.
pub(crate) fn record_flushes(flushes: u64, wide: u64, wide_jobs: u64, wide_wall_us: u64) {
    add(&SUBMIT[S_FLUSHES], flushes);
    add(&SUBMIT[S_WIDE_FLUSHES], wide);
    add(&SUBMIT[S_WIDE_JOBS], wide_jobs);
    add(&SUBMIT[S_FLUSH_WALL_US], wide_wall_us);
}

/// One submission's preparing microseconds (histogram + sum + count).
pub(crate) fn record_preparing(us: u64) {
    SUBMIT[S_SUBMISSIONS].fetch_add(1, Ordering::Relaxed);
    add(&SUBMIT[S_PREP_US], us);
    PREP_HIST[bucket(us, &PREP_EDGES)].fetch_add(1, Ordering::Relaxed);
}

/// One heap pass. Every [`WINDOW`] normal passes, the two lines are said
/// and the window's counters (pass, submission, copies) begin again.
/// Submission counters may skew by the submissions in flight between the
/// two threads; over 256 passes that is noise, declared in the design.
pub(crate) fn record_pass(s: &PassSample) {
    if s.all {
        PASS[P_ALL_PASSES].fetch_add(1, Ordering::Relaxed);
        add(&PASS[P_ALL_US], s.total_us);
        return;
    }
    PASS[P_WHOLE_LOCK_MAX].fetch_max(s.whole_pass_lock_us, Ordering::Relaxed);
    let pairs: [(usize, u64); 36] = [
        (P_COLLECT, s.collect_us),
        (P_BYWATCH, s.bywatch_us),
        (P_RESOLVE, s.resolve_us),
        (P_SPANS, s.spans_us),
        (P_REFRESH, s.refresh_us),
        (P_OTHER, s.other_us),
        (P_TOTAL, s.total_us),
        (P_BYWATCH_KEYS, s.bywatch_keys),
        (P_BYWATCH_HIT, s.bywatch_hit_keys),
        (P_CHANGES_RAW, s.changes_raw),
        (P_CHANGES_JOINED, s.changes_joined),
        (P_NAMED, s.named),
        (P_RESOLVE_CHANGED, s.resolve_changed),
        (P_VIEWS, s.views),
        (P_SLOTS_TOTAL, s.slots_total),
        (P_COPIES, s.copies),
        (P_SPANS_REBUILD, s.spans_rebuild),
        (P_SKIP, s.skip_unwatched),
        (P_OWNED, s.owned),
        (P_OWNED_FIRST, s.owned_first),
        (P_DEFER, s.defer),
        (P_DEFER_DUP, s.defer_dup),
        (P_BYTES_DEFER, s.bytes_defer),
        (P_BYTES_OWNED, s.bytes_owned),
        (P_RESOLVE_MIRROR_NS, s.resolve_mirror_ns),
        (P_RESOLVE_MIRROR_NS + 1, s.resolve_found_ns),
        (P_RESOLVE_MIRROR_NS + 2, s.resolve_update_ns),
        (P_RESOLVE_MIRROR_NS + 3, s.resolve_queue_ns),
        (P_LOCK, s.lock_us),
        (P_SPANS_SNAPSHOT, s.spans_snapshot_us),
        (P_SPANS_KERNEL, s.spans_kernel_us),
        (P_REFRESH_LOOP, s.refresh_loop_us),
        (P_HOLD_BULK, s.hold_bulk_us),
        (P_HOLDS_CAP, s.holds_capacity),
        (P_SLOTS_CAP, s.slots_capacity),
        (P_WHOLE_LOCK, s.whole_pass_lock_us),
    ];
    for (i, v) in pairs {
        add(&PASS[i], v);
    }
    for (i, v) in s.why.into_iter().enumerate() {
        add(&PASS[P_WHY + i], v);
    }
    PASS[P_FRAME_LAST].store(s.frame, Ordering::Relaxed);
    for (phase, us) in [
        s.collect_us,
        s.bywatch_us,
        s.resolve_us,
        s.spans_us,
        s.refresh_us,
        s.total_us,
    ]
    .into_iter()
    .enumerate()
    {
        HIST[phase][bucket(us, &PHASE_EDGES)].fetch_add(1, Ordering::Relaxed);
    }
    let passes = PASS[P_PASSES].fetch_add(1, Ordering::Relaxed) + 1;
    if passes >= WINDOW {
        report();
    }
}

/// One `Touch::of` walk of `copies_held` keys (V4.21, probe
/// only; the caller gates on the flag and its clock).
pub(crate) fn record_touch(us: u64, lists: u64) {
    add(&SUBMIT[S_TOUCH_US], us);
    add(&SUBMIT[S_TOUCH_LISTS], lists);
}

// ---- V4.21 heap hold-vec shadow (`CLANCY_HEAP_HOLD_VEC_SHADOW`) ----
// Sampled 1/64 bulk holds also append their Arcs to a plain
// list on the Deferred; at submission the list's pointer set
// must be a subset of the authoritative map (the map also
// holds individual `hold_copy` holds the bulk never saw, so
// subset -- not equality -- is the honest equivalence for
// the bulk path). A divergence disables the shadow for the
// process and is logged at once; behaviour never changes.
static SHADOW_DISABLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static SHADOW_BULKS: AtomicU64 = AtomicU64::new(0);
static SHADOW_COMPARES: AtomicU64 = AtomicU64::new(0);
static SHADOW_DIVERGENCES: AtomicU64 = AtomicU64::new(0);
static SHADOW_HOLDS: AtomicU64 = AtomicU64::new(0);
static SHADOW_DUP: AtomicU64 = AtomicU64::new(0);

pub(crate) fn hold_vec_shadow_on() -> bool {
    crate::perf_flags::heap_hold_vec_shadow()
        && crate::perf_flags::heap_kernel_emit()
        && !SHADOW_DISABLED.load(Ordering::Relaxed)
}

/// Whether this bulk hold is the sampled one (1/64). The
/// caller only asks with the shadow on.
pub(crate) fn hold_vec_shadow_sample() -> bool {
    SHADOW_BULKS.fetch_add(1, Ordering::Relaxed).is_multiple_of(64)
}

/// The sampled list against the map at submission: `holds`
/// appends, `unique` distinct pointers, `missing` of them not
/// in the map. Pure decision, counted here.
pub(crate) fn hold_vec_shadow_compare(holds: u64, unique: u64, missing: u64) {
    let compares = SHADOW_COMPARES.fetch_add(1, Ordering::Relaxed) + 1;
    add(&SHADOW_HOLDS, holds);
    add(&SHADOW_DUP, holds.saturating_sub(unique));
    if missing > 0 {
        let divergences = SHADOW_DIVERGENCES.fetch_add(1, Ordering::Relaxed) + 1;
        SHADOW_DISABLED.store(true, Ordering::Relaxed);
        tracing::warn!(
            compares,
            divergences,
            missing,
            "heap hold vec shadow: divergence, shadow disabled for the process \
             (CLANCY_HEAP_HOLD_VEC_SHADOW); the map stays authoritative"
        );
        return;
    }
    if compares.is_multiple_of(256) {
        tracing::info!(
            "heap hold vec shadow (CLANCY_HEAP_HOLD_VEC_SHADOW): sampled_bulks={} \
             compares={} divergences={} disabled={} shadow_holds_avg={:.0} \
             dup_avg={:.0} subset=bulk_only",
            SHADOW_BULKS.load(Ordering::Relaxed),
            compares,
            SHADOW_DIVERGENCES.load(Ordering::Relaxed),
            SHADOW_DISABLED.load(Ordering::Relaxed),
            SHADOW_HOLDS.load(Ordering::Relaxed) as f64 / compares as f64,
            SHADOW_DUP.load(Ordering::Relaxed) as f64 / compares as f64,
        );
    }
}

// ---- V4.24 heap batch resolve (`CLANCY_HEAP_BATCH_RESOLVE`) ----
// The K3 step the shadow above proved: the bulk plain-owned
// hold appends its Arcs to a plain list on the Deferred
// instead of one hash-map entry per copy in the heap pass
// (the downtown `picked_ms` peak). Same lifetime, same set
// counted at submission (`Touch` inserts the list's
// pointers beside the map's keys); individual `hold_copy`
// holds and everything with side effects stay on the map.
// Any divergence the sampled shadow sees (against map and
// list together) disables the batch for the process and
// every later bulk falls back to the map, counted. An
// oversized bulk also falls back, counted. Off, or after a
// divergence: exactly today's path.
static BATCH_DISABLED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static BATCH_PASSES: AtomicU64 = AtomicU64::new(0);
static BATCH_BULKS: AtomicU64 = AtomicU64::new(0);
static BATCH_ITEMS: AtomicU64 = AtomicU64::new(0);
static BATCH_FALLBACKS: AtomicU64 = AtomicU64::new(0);
static BATCH_FALLBACK_ITEMS: AtomicU64 = AtomicU64::new(0);
static BATCH_DIVERGENCES: AtomicU64 = AtomicU64::new(0);
static BATCH_PICKED_US: AtomicU64 = AtomicU64::new(0);

/// Largest bulk, and largest list total, the plain list
/// takes; past either, the map (today's path) holds it.
pub(crate) const BATCH_MAX_BULK: usize = 32_768;
pub(crate) const BATCH_MAX_TOTAL: usize = 65_536;

/// Whether this bulk may go to the plain list. Pure.
pub(crate) fn batch_decide(enabled: bool, bulk: usize, already: usize) -> bool {
    enabled && bulk <= BATCH_MAX_BULK && already.saturating_add(bulk) <= BATCH_MAX_TOTAL
}

pub(crate) fn heap_batch_on() -> bool {
    crate::perf_flags::heap_batch_resolve()
        && crate::perf_flags::heap_kernel_emit()
        && !BATCH_DISABLED.load(Ordering::Relaxed)
}

/// One bulk held in the plain list.
pub(crate) fn batch_held(items: u64) {
    BATCH_BULKS.fetch_add(1, Ordering::Relaxed);
    add(&BATCH_ITEMS, items);
}

/// One bulk that fell back to the map (oversized, or the
/// batch disabled by a divergence).
pub(crate) fn batch_fallback(items: u64) {
    BATCH_FALLBACKS.fetch_add(1, Ordering::Relaxed);
    add(&BATCH_FALLBACK_ITEMS, items);
}

/// The sampled shadow found a bulk pointer in neither the
/// map nor the plain list: the batch is disabled for the
/// process, later bulks fall back to the map. What the
/// list already holds stays held (same lifetime).
pub(crate) fn batch_divergence(missing: u64) {
    let divergences = BATCH_DIVERGENCES.fetch_add(1, Ordering::Relaxed) + 1;
    BATCH_DISABLED.store(true, Ordering::Relaxed);
    tracing::warn!(
        divergences,
        missing,
        "heap batch v1: divergence, batch disabled for the process \
         (CLANCY_HEAP_BATCH_RESOLVE); later bulks fall back to the map"
    );
}

/// One heap pass's `picked_ms` share, while the batch is
/// on, for the minute line beside the bulk counts.
pub(crate) fn batch_pass(picked_us: u64) {
    BATCH_PASSES.fetch_add(1, Ordering::Relaxed);
    add(&BATCH_PICKED_US, picked_us);
}

/// The minute line, pure.
pub(crate) fn batch_line(
    passes: u64,
    bulks: u64,
    items: u64,
    fallbacks: u64,
    fallback_items: u64,
    divergences: u64,
    picked_us: u64,
    disabled: bool,
) -> String {
    format!(
        "heap batch v1 (CLANCY_HEAP_BATCH_RESOLVE) passes={passes} bulk={bulks} \
         items={items} fallback={fallbacks} fallback_items={fallback_items} \
         divergences={divergences} disabled={disabled} picked_ms={:.2}",
        picked_us as f64 / passes.max(1) as f64 / 1e3
    )
}

/// Takes the minute's batch counts and formats the line.
pub(crate) fn batch_take_line() -> String {
    batch_line(
        BATCH_PASSES.swap(0, Ordering::Relaxed),
        BATCH_BULKS.swap(0, Ordering::Relaxed),
        BATCH_ITEMS.swap(0, Ordering::Relaxed),
        BATCH_FALLBACKS.swap(0, Ordering::Relaxed),
        BATCH_FALLBACK_ITEMS.swap(0, Ordering::Relaxed),
        BATCH_DIVERGENCES.load(Ordering::Relaxed),
        BATCH_PICKED_US.swap(0, Ordering::Relaxed),
        BATCH_DISABLED.load(Ordering::Relaxed),
    )
}

fn take<const N: usize>(cells: &[AtomicU64; N]) -> [u64; N] {
    std::array::from_fn(|i| cells[i].swap(0, Ordering::Relaxed))
}

fn report() {
    let pass = take(&PASS);
    let hist: [[u64; 8]; 6] = std::array::from_fn(|p| take(&HIST[p]));
    let submit = take(&SUBMIT);
    let prep_hist = take(&PREP_HIST);
    let mut copy = [0u64; CLASSES * COPY_FIELDS];
    for shard in &COPY {
        for (i, v) in take(shard).into_iter().enumerate() {
            copy[i] += v;
        }
    }
    tracing::info!("{}", format_pass(&pass, &hist));
    tracing::info!(
        "{}",
        format_submit(&submit, &prep_hist, &copy, pass[P_PASSES].max(1))
    );
}

fn avg(total: u64, n: u64) -> f64 {
    total as f64 / n.max(1) as f64
}

fn hist_str(hist: &[u64]) -> String {
    hist.iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

fn format_pass(p: &[u64; P_N], hist: &[[u64; 8]; 6]) -> String {
    let n = p[P_PASSES].max(1);
    format!(
        "heap_probe v1 kind=pass window={} frame_last={} all_passes={} all_us={} \
         named={:.1} why={}/{}/{}/{}/{} views={:.0} slots={:.0} copies={:.1} \
         collect_us={:.1} bywatch_us={:.1} bywatch_keys={:.0} bywatch_hit_keys={:.1} \
         changes_raw={:.1} changes_joined={:.1} resolve_us={:.1} resolve_changed={:.1} \
         resolve_mirror_ns={:.0} resolve_found_ns={:.0} resolve_update_ns={:.0} \
         resolve_queue_ns={:.0} \
         spans_us={:.1} spans_rebuild={:.2} refresh_us={:.1} other_us={:.1} total_us={:.1} \
         hist_collect={} hist_bywatch={} hist_resolve={} hist_spans={} hist_refresh={} hist_total={} \
         skip_unwatched={:.1} owned={:.1} owned_first={:.1} defer={:.1} defer_dup={:.1} \
         bytes_defer_mb={:.2} bytes_owned_mb={:.2} \
         lock_us={:.1} spans_snapshot_us={:.1} spans_kernel_us={:.1} \
         refresh_loop_us={:.1} hold_bulk_us={:.1} holds_cap={:.0} slots_cap={:.0} \
         whole_pass_lock_us={:.1} whole_pass_lock_max_us={}",
        p[P_PASSES],
        p[P_FRAME_LAST],
        p[P_ALL_PASSES],
        p[P_ALL_US],
        avg(p[P_NAMED], n),
        p[P_WHY],
        p[P_WHY + 1],
        p[P_WHY + 2],
        p[P_WHY + 3],
        p[P_WHY + 4],
        avg(p[P_VIEWS], n),
        avg(p[P_SLOTS_TOTAL], n),
        avg(p[P_COPIES], n),
        avg(p[P_COLLECT], n),
        avg(p[P_BYWATCH], n),
        avg(p[P_BYWATCH_KEYS], n),
        avg(p[P_BYWATCH_HIT], n),
        avg(p[P_CHANGES_RAW], n),
        avg(p[P_CHANGES_JOINED], n),
        avg(p[P_RESOLVE], n),
        avg(p[P_RESOLVE_CHANGED], n),
        avg(p[P_RESOLVE_MIRROR_NS], p[P_NAMED].max(1)),
        avg(p[P_RESOLVE_MIRROR_NS + 1], p[P_NAMED].max(1)),
        avg(p[P_RESOLVE_MIRROR_NS + 2], p[P_NAMED].max(1)),
        avg(p[P_RESOLVE_MIRROR_NS + 3], p[P_NAMED].max(1)),
        avg(p[P_SPANS], n),
        avg(p[P_SPANS_REBUILD], n),
        avg(p[P_REFRESH], n),
        avg(p[P_OTHER], n),
        avg(p[P_TOTAL], n),
        hist_str(&hist[0]),
        hist_str(&hist[1]),
        hist_str(&hist[2]),
        hist_str(&hist[3]),
        hist_str(&hist[4]),
        hist_str(&hist[5]),
        avg(p[P_SKIP], n),
        avg(p[P_OWNED], n),
        avg(p[P_OWNED_FIRST], n),
        avg(p[P_DEFER], n),
        avg(p[P_DEFER_DUP], n),
        avg(p[P_BYTES_DEFER], n) / 1_048_576.0,
        avg(p[P_BYTES_OWNED], n) / 1_048_576.0,
        avg(p[P_LOCK], n),
        avg(p[P_SPANS_SNAPSHOT], n),
        avg(p[P_SPANS_KERNEL], n),
        avg(p[P_REFRESH_LOOP], n),
        avg(p[P_HOLD_BULK], n),
        avg(p[P_HOLDS_CAP], n),
        avg(p[P_SLOTS_CAP], n),
        avg(p[P_WHOLE_LOCK], n),
        p[P_WHOLE_LOCK_MAX],
    )
}

fn format_submit(
    s: &[u64; S_N],
    prep_hist: &[u64; 12],
    copy: &[u64; CLASSES * COPY_FIELDS],
    passes: u64,
) -> String {
    let n = passes.max(1);
    let f = |class: Class, field: usize| copy[class as usize * COPY_FIELDS + field];
    let heap_copies = f(Class::HeapWatched, 0) + f(Class::HeapUnwatched, 0);
    let heap_span = f(Class::HeapWatched, 2) + f(Class::HeapUnwatched, 2);
    let heap_copied = f(Class::HeapWatched, 3) + f(Class::HeapUnwatched, 3);
    let heap_us = f(Class::HeapWatched, 4) + f(Class::HeapUnwatched, 4);
    format!(
        "heap_probe v1 kind=submit window_passes={} submissions={:.1} prep_us={:.1} prep_hist={} \
         steps_refresh_heap={:.1} steps_refresh_other={:.1} steps_exact={:.1} steps_copy={:.1} \
         steps_fill={:.1} steps_run_host={:.1} steps_gpu_write={:.1} \
         heap_only={:.1} heap_watched_dirty={:.1} heap_watched_clean={:.1} heap_unwatched={:.1} \
         heap_unwatched_dirty={:.1} heap_span_mb={:.2} heap_copied_mb={:.3} heap_update_us={:.1} \
         mixed={:.1} mixed_dirty={:.1} mixed_span_mb={:.2} mixed_copied_mb={:.3} mixed_update_us={:.1} \
         other_only={:.1} other_dirty={:.1} other_span_mb={:.2} other_copied_mb={:.3} other_update_us={:.1} \
         exact={:.1} exact_dirty={:.1} exact_span_mb={:.2} exact_copied_mb={:.3} exact_update_us={:.1} \
         flushes={:.2} wide_flushes={:.2} wide_jobs={:.1} wide_wall_us={:.1} \
         touch_us={:.1} touch_lists={:.1}",
        passes,
        avg(s[S_SUBMISSIONS], n),
        avg(s[S_PREP_US], s[S_SUBMISSIONS].max(1)),
        hist_str(prep_hist),
        avg(s[S_STEPS], n),
        avg(s[S_STEPS + 1], n),
        avg(s[S_STEPS + 2], n),
        avg(s[S_STEPS + 3], n),
        avg(s[S_STEPS + 4], n),
        avg(s[S_STEPS + 5], n),
        avg(s[S_STEPS + 6], n),
        avg(heap_copies, n),
        avg(f(Class::HeapWatched, 1), n),
        avg(
            f(Class::HeapWatched, 0).saturating_sub(f(Class::HeapWatched, 1)),
            n
        ),
        avg(f(Class::HeapUnwatched, 0), n),
        avg(f(Class::HeapUnwatched, 1), n),
        avg(heap_span, n) / 1_048_576.0,
        avg(heap_copied, n) / 1_048_576.0,
        avg(heap_us, n),
        avg(f(Class::Mixed, 0), n),
        avg(f(Class::Mixed, 1), n),
        avg(f(Class::Mixed, 2), n) / 1_048_576.0,
        avg(f(Class::Mixed, 3), n) / 1_048_576.0,
        avg(f(Class::Mixed, 4), n),
        avg(f(Class::Other, 0), n),
        avg(f(Class::Other, 1), n),
        avg(f(Class::Other, 2), n) / 1_048_576.0,
        avg(f(Class::Other, 3), n) / 1_048_576.0,
        avg(f(Class::Other, 4), n),
        avg(f(Class::Exact, 0), n),
        avg(f(Class::Exact, 1), n),
        avg(f(Class::Exact, 2), n) / 1_048_576.0,
        avg(f(Class::Exact, 3), n) / 1_048_576.0,
        avg(f(Class::Exact, 4), n),
        avg(s[S_FLUSHES], n),
        avg(s[S_WIDE_FLUSHES], n),
        avg(s[S_WIDE_JOBS], n),
        avg(s[S_FLUSH_WALL_US], n),
        avg(s[S_TOUCH_US], s[S_TOUCH_LISTS].max(1)),
        avg(s[S_TOUCH_LISTS], n),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn buckets_are_first_edge_above() {
        assert_eq!(bucket(0, &PHASE_EDGES), 0);
        assert_eq!(bucket(99, &PHASE_EDGES), 0);
        assert_eq!(bucket(100, &PHASE_EDGES), 1);
        assert_eq!(bucket(7999, &PHASE_EDGES), 6);
        assert_eq!(bucket(8000, &PHASE_EDGES), 7);
        assert_eq!(bucket(u64::MAX, &PREP_EDGES), 11);
        assert_eq!(bucket(499, &PREP_EDGES), 0);
        assert_eq!(bucket(500, &PREP_EDGES), 1);
    }

    #[test]
    fn batch_decide_falls_back_past_the_limits() {
        assert!(batch_decide(true, 3_448, 0));
        assert!(batch_decide(true, BATCH_MAX_BULK, BATCH_MAX_TOTAL - BATCH_MAX_BULK));
        assert!(!batch_decide(true, BATCH_MAX_BULK + 1, 0), "oversized bulk");
        assert!(!batch_decide(true, 1, BATCH_MAX_TOTAL), "list full");
        assert!(!batch_decide(false, 1, 0), "disabled");
        assert!(!batch_decide(true, usize::MAX, usize::MAX), "no overflow");
    }

    #[test]
    fn batch_line_names_passes_bulk_fallback_and_picked() {
        let line = batch_line(600, 590, 2_000_000, 2, 70_000, 0, 600 * 6_730, false);
        assert!(line.starts_with("heap batch v1 (CLANCY_HEAP_BATCH_RESOLVE) passes=600 bulk=590 "), "{line}");
        assert!(line.contains("fallback=2"), "{line}");
        assert!(line.contains("divergences=0"), "{line}");
        assert!(line.contains("picked_ms=6.73"), "{line}");
    }

    #[test]
    fn classification_separates_origin_and_unwatched() {
        assert_eq!(classify(3, 0, false), Class::HeapWatched);
        assert_eq!(classify(3, 0, true), Class::HeapUnwatched);
        assert_eq!(classify(1, 1, false), Class::Mixed);
        assert_eq!(classify(1, 1, true), Class::Mixed);
        assert_eq!(classify(0, 2, false), Class::Other);
        assert_eq!(classify(0, 0, false), Class::Other);
    }

    #[test]
    fn lines_are_key_value_with_averages() {
        let mut p = [0u64; P_N];
        p[P_PASSES] = 256;
        p[P_TOTAL] = 256 * 4000;
        p[P_COLLECT] = 256 * 800;
        p[P_BYWATCH_KEYS] = 256 * 24000;
        p[P_COPIES] = 256 * 6192;
        let hist = [[0u64; 8]; 6];
        let line = format_pass(&p, &hist);
        assert!(
            line.starts_with("heap_probe v1 kind=pass window=256 "),
            "{line}"
        );
        assert!(line.contains("total_us=4000.0"), "{line}");
        assert!(line.contains("collect_us=800.0"), "{line}");
        assert!(line.contains("bywatch_keys=24000"), "{line}");
        assert!(line.contains("copies=6192.0"), "{line}");
        assert!(line.contains("hist_total=0,0,0,0,0,0,0,0"), "{line}");
        assert!(line.contains("resolve_mirror_ns=0"), "{line}");
        assert!(line.contains("resolve_queue_ns=0"), "{line}");

        let mut s = [0u64; S_N];
        s[S_SUBMISSIONS] = 512;
        s[S_PREP_US] = 512 * 3000;
        let mut copy = [0u64; CLASSES * COPY_FIELDS];
        // HeapWatched: 2560 copies, 256 dirty over 256 passes.
        copy[0] = 2560;
        copy[1] = 256;
        let line = format_submit(&s, &[0; 12], &copy, 256);
        assert!(
            line.starts_with("heap_probe v1 kind=submit window_passes=256 "),
            "{line}"
        );
        assert!(line.contains("submissions=2.0"), "{line}");
        assert!(line.contains("prep_us=3000.0"), "{line}");
        assert!(line.contains("heap_watched_dirty=1.0"), "{line}");
        assert!(line.contains("heap_watched_clean=9.0"), "{line}");
        assert!(line.contains("prep_hist=0,0,0,0,0,0,0,0,0,0,0,0"), "{line}");
        assert!(line.contains("touch_us=0.0"), "{line}");
    }
}
