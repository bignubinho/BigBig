//! `CLANCY_HEAP_KERNEL=1` (opt-in, default off, runtime-only): the C++
//! heap-buffer kernel (`heapkernel/heap_kernel.cpp`, K0/K1 of
//! `hlslcpp2-kernel-design.md`) shadowing `draw::Picks` per host heap.
//!
//! K0 (kernel flag alone): the kernel receives the same resolved updates
//! as `Picks`, answers the candidate query and emits spans; the pass
//! still collects and refreshes through Rust and only compares
//! (candidate set, span count + order-independent checksum). A
//! divergence disables the kernel for the process and logs once.
//! K1 (`CLANCY_HEAP_KERNEL_EMIT=1` too): candidates come from the
//! kernel's watch-interval index (no `by_watch` scan) and refreshes
//! iterate its bulk-emitted spans, with plain owned copies held under
//! one list lock. `Picks` stays synchronized in shadow, so any kernel
//! error or checksum mismatch falls back to the Rust spans that same
//! pass and disables the kernel; turning the flags off is the rollback.
//!
//! Lifetime: the kernel never sees a `Shadow*`. This module's registry
//! maps `Shadow::id` (unique, never reused) to a dense copy index and
//! hands the kernel `(gen << 32) | copy_idx` handles; an index is
//! retired only when no slot reads it, and reuse bumps the generation,
//! so a stale handle is rejected instead of resolving to another copy.
//! Emitted spans clone the `Arc<Shadow>` back out before the
//! `HEAP_PICKS` lock is dropped, exactly as `published_spans` does.
//! The kernel is only touched under that lock (one per heap, dropped
//! with the heap's `Picks` by `forget_heap`).

use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use crate::shadow::Shadow;

const UPDATE_VALID: u32 = 1;
const UPDATE_HAS_ENTRY: u32 = 2;
const UPDATE_HAS_COPY: u32 = 4;
const STATUS_OK: i32 = 0;
const STATUS_CAPACITY: i32 = 2;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Update {
    slot: u32,
    flags: u32,
    entry: u32,
    reserved: u32,
    watch_lo: u64,
    watch_hi: u64,
    copy_handle: u64,
    from: u64,
    to: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Range {
    lo: u64,
    hi: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
struct Span {
    copy_handle: u64,
    from: u64,
    to: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
pub(crate) struct Counters {
    struct_size: u32,
    reserved: u32,
    pub queries: u64,
    pub candidates: u64,
    pub named_added: u64,
    pub ended_added: u64,
    pub watch_added: u64,
    pub index_nodes: u64,
    pub pending_scanned: u64,
    pub stale_skipped: u64,
    pub rebuilds: u64,
    pub applies: u64,
    pub apply_changed: u64,
    pub emits: u64,
    pub spans_emitted: u64,
    pub alloc_events: u64,
    pub slots_live: u64,
    pub copies_live: u64,
    pub watch_index: u64,
    pub watch_pending: u64,
}

unsafe extern "C" {
    fn heap_kernel_abi_version() -> u32;
    fn heap_kernel_update_size() -> u32;
    fn heap_kernel_span_size() -> u32;
    fn heap_kernel_counters_size() -> u32;
    fn heap_kernel_create() -> *mut c_void;
    fn heap_kernel_destroy(kernel: *mut c_void);
    fn heap_kernel_query(
        kernel: *mut c_void,
        named: *const u32,
        named_len: u32,
        ended: *const u32,
        ended_len: u32,
        changes: *const Range,
        changes_len: u32,
        all_known: u32,
        out: *mut u32,
        out_cap: u32,
        out_len: *mut u32,
    ) -> i32;
    fn heap_kernel_apply(kernel: *mut c_void, updates: *const Update, len: u32) -> i32;
    fn heap_kernel_emit(
        kernel: *mut c_void,
        out: *mut Span,
        out_cap: u32,
        out_len: *mut u32,
    ) -> i32;
    fn heap_kernel_counters(kernel: *mut c_void, out: *mut Counters) -> i32;
}

/// Process-wide kill switch: one divergence/error and every heap falls
/// back to Rust for the rest of the run (the shadow `Picks` is always
/// synchronized, so the fallback needs no complete pass).
static DISABLED: AtomicBool = AtomicBool::new(false);
static DIVERGENCES: AtomicU64 = AtomicU64::new(0);
// Divergence-counter evidence (V4.10): how many passes actually
// compared, so a clean log line proves the gate ran instead of
// merely never having fired. Candidate compares happen in K0
// (shadow); span compares happen every kernel pass in K0 and K1
// (count + checksum, before any K1 span is used), and `emit`
// counts the passes whose refresh really came from the kernel.
static CANDIDATE_COMPARES: AtomicU64 = AtomicU64::new(0);
static SPAN_COMPARES: AtomicU64 = AtomicU64::new(0);
static EMIT_PASSES: AtomicU64 = AtomicU64::new(0);
/// Kernel C++ counter deltas since the last 1,000-compare
/// line (V4.13, counting only): pending scanned, rebuilds,
/// stale skipped, alloc events, watch pending. Each kernel
/// reports its own delta ([`ShadowKernel::counters_delta`]),
/// so several heaps sum without going backwards.
static KERNEL_DELTAS: [AtomicU64; 5] = [const { AtomicU64::new(0) }; 5];

/// One kernel's counter delta since its last report.
pub(crate) fn record_kernel_deltas(deltas: [u64; 5]) {
    for (at, v) in KERNEL_DELTAS.iter().zip(deltas) {
        if v != 0 {
            at.fetch_add(v, Ordering::Relaxed);
        }
    }
}

/// One K0 candidate-set comparison against the Rust collect.
pub(crate) fn record_candidate_compare() {
    CANDIDATE_COMPARES.fetch_add(1, Ordering::Relaxed);
}

/// One span comparison (every kernel pass); `emit` when the K1
/// spans matched and are the ones this pass refreshes from.
/// Logs the counters every 1,000 span compares: divergences 0
/// with compares climbing is the gate evidence; a divergence
/// disables the kernel and is also said at once by
/// [`disable_kernel`].
pub(crate) fn record_span_compare(emit: bool) {
    if emit {
        EMIT_PASSES.fetch_add(1, Ordering::Relaxed);
    }
    let spans = SPAN_COMPARES.fetch_add(1, Ordering::Relaxed) + 1;
    if spans % 1000 == 0 {
        tracing::info!(
            "{}",
            stats_line(
                CANDIDATE_COMPARES.load(Ordering::Relaxed),
                spans,
                EMIT_PASSES.load(Ordering::Relaxed),
                DIVERGENCES.load(Ordering::Relaxed),
                kernel_disabled(),
                std::array::from_fn(|i| KERNEL_DELTAS[i].swap(0, Ordering::Relaxed)),
            )
        );
    }
}

/// The periodic counter line, pure so the wording is testable.
fn stats_line(
    candidates: u64,
    spans: u64,
    emit: u64,
    divergences: u64,
    disabled: bool,
    deltas: [u64; 5],
) -> String {
    format!(
        "heap kernel (CLANCY_HEAP_KERNEL): candidate compares {candidates}, \
         span compares {spans}, emit passes {emit}, divergences {divergences}, \
         disabled {disabled}, kernel_delta pending_scanned={} rebuilds={} \
         stale_skipped={} alloc_events={} watch_pending={}",
        deltas[0], deltas[1], deltas[2], deltas[3], deltas[4]
    )
}

pub(crate) fn kernel_disabled() -> bool {
    DISABLED.load(Ordering::Relaxed)
}

pub(crate) fn disable_kernel(why: &str) {
    DIVERGENCES.fetch_add(1, Ordering::Relaxed);
    if !DISABLED.swap(true, Ordering::Relaxed) {
        tracing::error!(
            why,
            "heap kernel: disabled for this process, heap-buffer pass back on the Rust path"
        );
    }
}

/// Order-independent span checksum (count is compared separately): the
/// Rust spans are in hash order, the kernel's in copy order, so the
/// comparison must not care about order. Splitmix-style mixing of
/// `(shadow id, from, to)`, summed.
pub(crate) fn span_checksum_one(id: u64, from: u64, to: u64) -> u64 {
    let mut x = id
        ^ from.wrapping_mul(0x9e37_79b9_7f4a_7c15)
        ^ to.wrapping_mul(0xc2b2_ae3d_27d4_eb4f);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

pub(crate) fn spans_checksum<'a>(spans: impl Iterator<Item = (u64, u64, u64)> + 'a) -> u64 {
    spans.fold(0u64, |sum, (id, from, to)| {
        sum.wrapping_add(span_checksum_one(id, from, to))
    })
}

/// The five logged kernel counters of `now` less `before`
/// (saturating: a counter that went backwards reports 0,
/// never a wrapped delta). Pure.
fn counter_deltas(before: &Counters, now: &Counters) -> [u64; 5] {
    [
        now.pending_scanned.saturating_sub(before.pending_scanned),
        now.rebuilds.saturating_sub(before.rebuilds),
        now.stale_skipped.saturating_sub(before.stale_skipped),
        now.alloc_events.saturating_sub(before.alloc_events),
        now.watch_pending.saturating_sub(before.watch_pending),
    ]
}

/// The raw FFI kernel. Only touched under `HEAP_PICKS` (see module
/// docs), which is what makes the `Send` below sound: the pointer never
/// escapes this module and every call happens with that lock held, the
/// same discipline `Picks` itself lives under.
struct RawKernel {
    ptr: *mut c_void,
}

// SAFETY: see the type docs; all access is serialized by HEAP_PICKS.
unsafe impl Send for RawKernel {}

impl RawKernel {
    fn new() -> Option<Self> {
        // SAFETY: plain FFI queries with no pointer arguments.
        let (abi, update, span, counters) = unsafe {
            (
                heap_kernel_abi_version(),
                heap_kernel_update_size(),
                heap_kernel_span_size(),
                heap_kernel_counters_size(),
            )
        };
        if abi != 1
            || update as usize != std::mem::size_of::<Update>()
            || span as usize != std::mem::size_of::<Span>()
            || counters as usize != std::mem::size_of::<Counters>()
        {
            disable_kernel("abi/size handshake mismatch");
            return None;
        }
        // SAFETY: create returns an owned kernel or null.
        let ptr = unsafe { heap_kernel_create() };
        (!ptr.is_null()).then_some(Self { ptr })
    }

    fn apply(&mut self, updates: &[Update]) -> Result<(), i32> {
        // SAFETY: `updates` is a live slice for the call; the kernel
        // copies what it keeps and retains no pointer into it.
        let status = unsafe {
            heap_kernel_apply(self.ptr, updates.as_ptr(), updates.len() as u32)
        };
        (status == STATUS_OK).then_some(()).ok_or(status)
    }

    /// Candidates into `out` (capacity retained), growing and repeating
    /// once on the kernel's capacity answer.
    fn query(
        &mut self,
        named: &[u32],
        ended: &[u32],
        changes: &[Range],
        all_known: bool,
        out: &mut Vec<u32>,
    ) -> Result<(), i32> {
        for _ in 0..2 {
            let mut out_len = 0u32;
            // SAFETY: all slices are live for the call; `out`'s spare
            // capacity is the kernel's write buffer, and its length is
            // only set from the kernel's own `out_len` on success.
            let status = unsafe {
                heap_kernel_query(
                    self.ptr,
                    named.as_ptr(),
                    named.len() as u32,
                    ended.as_ptr(),
                    ended.len() as u32,
                    changes.as_ptr(),
                    changes.len() as u32,
                    u32::from(all_known),
                    out.as_mut_ptr(),
                    out.capacity() as u32,
                    &mut out_len,
                )
            };
            match status {
                STATUS_OK => {
                    // SAFETY: the kernel wrote `out_len` initialized
                    // u32s into the spare capacity.
                    unsafe { out.set_len(out_len as usize) };
                    return Ok(());
                }
                STATUS_CAPACITY => out.reserve((out_len as usize).saturating_sub(out.len())),
                other => return Err(other),
            }
        }
        Err(STATUS_CAPACITY)
    }

    fn emit(&mut self, out: &mut Vec<Span>) -> Result<(), i32> {
        for _ in 0..2 {
            let mut out_len = 0u32;
            // SAFETY: as `query`; `Span` is POD and the kernel writes
            // `out_len` of them on success.
            let status = unsafe {
                heap_kernel_emit(self.ptr, out.as_mut_ptr(), out.capacity() as u32, &mut out_len)
            };
            match status {
                STATUS_OK => {
                    // SAFETY: see above.
                    unsafe { out.set_len(out_len as usize) };
                    return Ok(());
                }
                STATUS_CAPACITY => out.reserve((out_len as usize).saturating_sub(out.len())),
                other => return Err(other),
            }
        }
        Err(STATUS_CAPACITY)
    }

    fn counters(&mut self) -> Counters {
        let mut counters = Counters::default();
        // SAFETY: `counters` is a live repr(C) mirror of the layout.
        unsafe { heap_kernel_counters(self.ptr, &mut counters) };
        counters
    }
}

impl Drop for RawKernel {
    fn drop(&mut self) {
        // SAFETY: the pointer came from `heap_kernel_create` and this
        // is its only owner.
        unsafe { heap_kernel_destroy(self.ptr) };
    }
}

struct RegEntry {
    shadow: Arc<Shadow>,
    id: u64,
    slot_refs: u32,
}

/// One heap's kernel plus the copy registry and retained scratch.
/// Scratch vectors are taken out for the refresh loop (which runs after
/// `HEAP_PICKS` is dropped) and restored after, so a pass allocates
/// nothing once capacities are warm.
pub(crate) struct ShadowKernel {
    raw: RawKernel,
    entries: Vec<Option<RegEntry>>,
    gens: Vec<u32>,
    free: Vec<u32>,
    by_id: HashMap<u64, u32>,
    slot_copy: HashMap<u32, u64>,
    queued: Vec<Update>,
    raw_spans: Vec<Span>,
    candidates: Vec<u32>,
    spans: Vec<(Arc<Shadow>, u64, u64)>,
    holds: Vec<Arc<Shadow>>,
    changes: Vec<Range>,
    /// Checksum of the last [`Self::emit`] when it was asked
    /// to fuse it (`CLANCY_HEAP_CHECKSUM_ONCE`); meaningless
    /// otherwise.
    spans_checksum: u64,
    /// The counters at the last [`Self::counters_delta`]
    /// report (the first report only sets the baseline).
    last_counters: Option<Counters>,
}

impl ShadowKernel {
    pub(crate) fn new() -> Option<Self> {
        Some(Self {
            raw: RawKernel::new()?,
            entries: Vec::new(),
            gens: Vec::new(),
            free: Vec::new(),
            by_id: HashMap::new(),
            slot_copy: HashMap::new(),
            queued: Vec::new(),
            raw_spans: Vec::new(),
            candidates: Vec::new(),
            spans: Vec::new(),
            holds: Vec::new(),
            changes: Vec::new(),
            spans_checksum: 0,
            last_counters: None,
        })
    }

    fn register(&mut self, shadow: &Arc<Shadow>) -> u64 {
        let id = shadow.id();
        if let Some(&idx) = self.by_id.get(&id) {
            return (u64::from(self.gens[idx as usize]) << 32) | u64::from(idx);
        }
        let idx = match self.free.pop() {
            Some(idx) => idx,
            None => {
                self.entries.push(None);
                self.gens.push(0);
                (self.entries.len() - 1) as u32
            }
        };
        self.entries[idx as usize] =
            Some(RegEntry { shadow: shadow.clone(), id, slot_refs: 0 });
        self.by_id.insert(id, idx);
        (u64::from(self.gens[idx as usize]) << 32) | u64::from(idx)
    }

    fn release_handle(&mut self, handle: u64) {
        let idx = handle as u32;
        let Some(entry) = &mut self.entries[idx as usize] else { return };
        entry.slot_refs = entry.slot_refs.saturating_sub(1);
        if entry.slot_refs == 0 {
            let id = entry.id;
            self.entries[idx as usize] = None;
            self.by_id.remove(&id);
            self.gens[idx as usize] = self.gens[idx as usize].wrapping_add(1);
            self.free.push(idx);
        }
    }

    /// Queues one resolved slot that changed (the caller queues only
    /// changes; the kernel also same-skips). `picked` mirrors
    /// `draw::Picked`: entry, watch, and the copy range if any.
    pub(crate) fn queue(
        &mut self,
        slot: u32,
        picked: Option<(Option<u32>, (u64, u64), Option<(Arc<Shadow>, u64, u64)>)>,
    ) {
        let (flags, entry, watch, handle, from, to) = match &picked {
            None => (0, 0, (0, 0), 0, 0, 0),
            Some((entry, watch, copy)) => {
                let mut flags = UPDATE_VALID;
                if entry.is_some() {
                    flags |= UPDATE_HAS_ENTRY;
                }
                let (handle, from, to) = match copy {
                    Some((shadow, from, to)) => {
                        flags |= UPDATE_HAS_COPY;
                        (self.register(shadow), *from, *to)
                    }
                    None => (0, 0, 0),
                };
                (flags, entry.unwrap_or(0), *watch, handle, from, to)
            }
        };
        let new_handle = (flags & UPDATE_HAS_COPY != 0).then_some(handle);
        let old_handle = self.slot_copy.get(&slot).copied();
        if old_handle != new_handle {
            if let Some(old) = old_handle {
                self.release_handle(old);
            }
            match new_handle {
                Some(handle) => {
                    if let Some(entry) = &mut self.entries[handle as u32 as usize] {
                        entry.slot_refs += 1;
                    }
                    self.slot_copy.insert(slot, handle);
                }
                None => {
                    self.slot_copy.remove(&slot);
                }
            }
        }
        self.queued.push(Update {
            slot,
            flags,
            entry,
            reserved: 0,
            watch_lo: watch.0,
            watch_hi: watch.1,
            copy_handle: handle,
            from,
            to,
        });
    }

    pub(crate) fn flush(&mut self) -> Result<(), i32> {
        let result = self.raw.apply(&self.queued);
        self.queued.clear();
        result
    }

    /// Candidate slots for a normal pass, sorted and deduplicated, in
    /// the retained scratch. Returns how many each source added
    /// (named, ended, watch) for the pass's `why` accounting.
    pub(crate) fn query(
        &mut self,
        named: &[u32],
        ended: &[u32],
        changes: &[(u64, u64)],
    ) -> Result<(u64, u64, u64), i32> {
        self.changes.clear();
        self.changes.extend(changes.iter().map(|&(lo, hi)| Range { lo, hi }));
        let before = self.raw.counters();
        let changes = std::mem::take(&mut self.changes);
        let result = self.raw.query(named, ended, &changes, false, &mut self.candidates);
        self.changes = changes;
        result?;
        let after = self.raw.counters();
        Ok((
            after.named_added - before.named_added,
            after.ended_added - before.ended_added,
            after.watch_added - before.watch_added,
        ))
    }

    pub(crate) fn take_candidates(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.candidates)
    }

    pub(crate) fn restore_candidates(&mut self, mut candidates: Vec<u32>) {
        candidates.clear();
        if candidates.capacity() > self.candidates.capacity() {
            self.candidates = candidates;
        }
    }

    /// Emits every live copy's span, resolving handles back to
    /// `Arc<Shadow>` clones. A handle that does not resolve (stale
    /// generation, retired copy) is an error: the caller falls back.
    /// `fuse_checksum` (`CLANCY_HEAP_CHECKSUM_ONCE`): the
    /// spans' checksum is mixed in this same loop, which
    /// already touches every span to clone its `Arc`, and
    /// kept for [`Self::spans_checksum`]. Off, no mix here
    /// and the caller checksums in its own pass, as before.
    pub(crate) fn emit(&mut self, fuse_checksum: bool) -> Result<(), i32> {
        self.raw.emit(&mut self.raw_spans)?;
        self.spans.clear();
        let mut checksum = 0u64;
        for span in &self.raw_spans {
            let idx = span.copy_handle as u32 as usize;
            let generation = (span.copy_handle >> 32) as u32;
            let Some(Some(entry)) = self.entries.get(idx) else {
                return Err(-1);
            };
            if self.gens[idx] != generation {
                return Err(-1);
            }
            if fuse_checksum {
                checksum = checksum
                    .wrapping_add(span_checksum_one(entry.id, span.from, span.to));
            }
            self.spans.push((entry.shadow.clone(), span.from, span.to));
        }
        self.spans_checksum = checksum;
        Ok(())
    }

    /// The checksum fused by the last [`Self::emit`] that
    /// was asked for it; equal to `spans_checksum` over
    /// [`Self::spans`] by construction (same mix, same set).
    pub(crate) fn spans_checksum(&self) -> u64 {
        self.spans_checksum
    }

    /// This kernel's logged-counter delta since the last
    /// report (counting only). The first report is all
    /// zeros: it only sets the baseline, so a kernel made
    /// mid-window never dumps its whole history as a delta.
    pub(crate) fn counters_delta(&mut self) -> [u64; 5] {
        let now = self.raw.counters();
        let deltas = self
            .last_counters
            .as_ref()
            .map_or([0; 5], |before| counter_deltas(before, &now));
        self.last_counters = Some(now);
        deltas
    }

    pub(crate) fn spans(&self) -> &[(Arc<Shadow>, u64, u64)] {
        &self.spans
    }

    pub(crate) fn take_spans(&mut self) -> Vec<(Arc<Shadow>, u64, u64)> {
        std::mem::take(&mut self.spans)
    }

    pub(crate) fn restore_spans(&mut self, mut spans: Vec<(Arc<Shadow>, u64, u64)>) {
        spans.clear();
        if spans.capacity() > self.spans.capacity() {
            self.spans = spans;
        }
    }

    pub(crate) fn take_holds(&mut self) -> Vec<Arc<Shadow>> {
        std::mem::take(&mut self.holds)
    }

    pub(crate) fn restore_holds(&mut self, mut holds: Vec<Arc<Shadow>>) {
        holds.clear();
        if holds.capacity() > self.holds.capacity() {
            self.holds = holds;
        }
    }

    pub(crate) fn counters(&mut self) -> Counters {
        self.raw.counters()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    fn update(
        slot: u32,
        entry: Option<u32>,
        watch: (u64, u64),
        copy: Option<(u64, u64, u64)>,
    ) -> Update {
        let mut flags = UPDATE_VALID;
        if entry.is_some() {
            flags |= UPDATE_HAS_ENTRY;
        }
        if copy.is_some() {
            flags |= UPDATE_HAS_COPY;
        }
        let (copy_handle, from, to) = copy.unwrap_or((0, 0, 0));
        Update {
            slot,
            flags,
            entry: entry.unwrap_or(0),
            reserved: 0,
            watch_lo: watch.0,
            watch_hi: watch.1,
            copy_handle,
            from,
            to,
        }
    }

    fn remove(slot: u32) -> Update {
        Update { slot, ..Default::default() }
    }

    #[derive(Clone, Copy, PartialEq, Debug)]
    struct Model {
        entry: Option<u32>,
        watch: (u64, u64),
        copy: Option<(u64, u64, u64)>,
    }

    fn model_candidates(
        model: &BTreeMap<u32, Model>,
        named: &[u32],
        ended: &[u32],
        changes: &[(u64, u64)],
    ) -> Vec<u32> {
        let mut out: Vec<u32> = named.to_vec();
        for (&slot, picked) in model {
            if picked.entry.is_some_and(|e| ended.contains(&e)) {
                out.push(slot);
            }
            if changes.iter().any(|&(lo, hi)| picked.watch.0 < hi && lo < picked.watch.1) {
                out.push(slot);
            }
        }
        out.sort_unstable();
        out.dedup();
        out
    }

    fn model_spans(model: &BTreeMap<u32, Model>) -> Vec<Span> {
        let mut by_copy: BTreeMap<u64, (u64, u64)> = BTreeMap::new();
        for picked in model.values() {
            if let Some((handle, from, to)) = picked.copy {
                by_copy
                    .entry(handle)
                    .and_modify(|(f, t)| {
                        *f = (*f).min(from);
                        *t = (*t).max(to);
                    })
                    .or_insert((from, to));
            }
        }
        // Kernel order is copy_idx, then gen in the handle.
        let mut spans: Vec<Span> = by_copy
            .into_iter()
            .map(|(copy_handle, (from, to))| Span { copy_handle, from, to })
            .collect();
        spans.sort_by_key(|s| (s.copy_handle as u32, s.copy_handle));
        spans
    }

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: u64) -> u64 {
            self.next() % n
        }
    }

    #[test]
    fn fused_checksum_mix_equals_the_pass_checksum() {
        // The emit loop adds span_checksum_one per span; the
        // old pass folds the same mix. Same set, any order.
        let spans = [(7u64, 0u64, 4096u64), (9, 128, 8192), (7, 4096, 8192), (1, 0, 64)];
        let fused = spans.iter().fold(0u64, |sum, &(id, from, to)| {
            sum.wrapping_add(span_checksum_one(id, from, to))
        });
        assert_eq!(fused, spans_checksum(spans.iter().copied()));
        let mut reversed = spans;
        reversed.reverse();
        assert_eq!(fused, spans_checksum(reversed.iter().copied()));
        assert_eq!(spans_checksum(std::iter::empty()), 0);
    }

    #[test]
    fn counter_deltas_saturate_and_name_the_five() {
        let before = Counters {
            pending_scanned: 100,
            rebuilds: 3,
            stale_skipped: 9,
            alloc_events: 40,
            watch_pending: 7,
            ..Default::default()
        };
        let now = Counters {
            pending_scanned: 160,
            rebuilds: 3,
            stale_skipped: 4,
            alloc_events: 41,
            watch_pending: 7,
            ..Default::default()
        };
        assert_eq!(counter_deltas(&before, &now), [60, 0, 0, 1, 0]);
    }

    #[test]
    fn abi_sizes_match() {
        assert!(RawKernel::new().is_some());
    }

    #[test]
    fn deterministic_cases_match_model() {
        let mut kernel = RawKernel::new().unwrap();
        let mut model: BTreeMap<u32, Model> = BTreeMap::new();
        let mut out: Vec<u32> = Vec::new();
        let mut spans: Vec<Span> = Vec::new();
        let apply = |kernel: &mut RawKernel,
                     model: &mut BTreeMap<u32, Model>,
                     batch: Vec<(u32, Option<Model>)>| {
            let updates: Vec<Update> = batch
                .iter()
                .map(|&(slot, picked)| match picked {
                    Some(p) => update(slot, p.entry, p.watch, p.copy),
                    None => remove(slot),
                })
                .collect();
            kernel.apply(&updates).unwrap();
            for (slot, picked) in batch {
                match picked {
                    Some(p) => {
                        model.insert(slot, p);
                    }
                    None => {
                        model.remove(&slot);
                    }
                }
            }
        };
        // First pass: copies, a slot without a copy, no entry.
        apply(
            &mut kernel,
            &mut model,
            vec![
                (0, Some(Model { entry: Some(10), watch: (100, 500), copy: Some((1, 100, 500)) })),
                (1, Some(Model { entry: Some(11), watch: (200, 400), copy: Some((1, 200, 400)) })),
                (2, Some(Model { entry: None, watch: (0, 64), copy: Some((2, 0, 64)) })),
                (3, Some(Model { entry: Some(12), watch: (1000, 2000), copy: None })),
            ],
        );
        kernel.emit(&mut spans).unwrap();
        assert_eq!(spans, model_spans(&model));
        // Watch touching the change border [lo, hi) does not meet it;
        // an ended entry and an unknown named slot do name theirs.
        let changes = [Range { lo: 500, hi: 600 }];
        kernel.query(&[99, 99], &[11], &changes, false, &mut out).unwrap();
        assert_eq!(out, model_candidates(&model, &[99, 99], &[11], &[(500, 600)]));
        assert_eq!(out, vec![1, 99]);
        // Span shrinks, a copy disappears, a slot swaps copy.
        apply(
            &mut kernel,
            &mut model,
            vec![
                (0, Some(Model { entry: Some(10), watch: (100, 300), copy: Some((1, 100, 300)) })),
                (2, None),
                (3, Some(Model { entry: Some(12), watch: (1000, 2000), copy: Some((1, 150, 250)) })),
            ],
        );
        kernel.emit(&mut spans).unwrap();
        assert_eq!(spans, model_spans(&model));
        // All-known query and a quiet pass.
        kernel.query(&[], &[], &[], true, &mut out).unwrap();
        assert_eq!(out, vec![0, 1, 3]);
        kernel.query(&[], &[], &[], false, &mut out).unwrap();
        assert!(out.is_empty());
        // Removing an unknown slot is a no-op; identical updates skip.
        let before = kernel.counters();
        kernel.apply(&[remove(77)]).unwrap();
        apply(
            &mut kernel,
            &mut model,
            vec![(0, Some(Model { entry: Some(10), watch: (100, 300), copy: Some((1, 100, 300)) }))],
        );
        assert_eq!(kernel.counters().apply_changed, before.apply_changed);
    }

    #[test]
    fn stale_generation_is_rejected_and_reuse_works() {
        let mut kernel = RawKernel::new().unwrap();
        let gen0 = 5u64; // copy_idx 5, gen 0
        let gen1 = (1u64 << 32) | 5;
        kernel
            .apply(&[update(0, None, (0, 100), Some((gen0, 0, 100)))])
            .unwrap();
        // Another generation of a live copy index: invalid.
        assert!(kernel
            .apply(&[update(1, None, (0, 100), Some((gen1, 0, 100)))])
            .is_err());
        // Retire it, then the new generation is adopted.
        kernel.apply(&[remove(0)]).unwrap();
        kernel
            .apply(&[update(1, None, (0, 100), Some((gen1, 10, 90)))])
            .unwrap();
        let mut spans = Vec::new();
        kernel.emit(&mut spans).unwrap();
        assert_eq!(spans, vec![Span { copy_handle: gen1, from: 10, to: 90 }]);
    }

    #[test]
    fn fuzz_differential_against_model() {
        for seed in 1..=8u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
            let mut kernel = RawKernel::new().unwrap();
            let mut model: BTreeMap<u32, Model> = BTreeMap::new();
            let mut out: Vec<u32> = Vec::new();
            let mut spans: Vec<Span> = Vec::new();
            for frame in 0..160 {
                // Mutations: invalidate, swap copy, move watch/entry.
                let mut batch = Vec::new();
                for _ in 0..rng.below(24) {
                    let slot = rng.below(300) as u32;
                    if rng.below(8) == 0 {
                        batch.push((slot, None));
                        continue;
                    }
                    let base = rng.below(40) * 4096;
                    let watch = (base, base + 512 + rng.below(8192));
                    let copy = (rng.below(6) != 0).then(|| {
                        let handle = rng.below(40);
                        let from = handle * 65536 + rng.below(8192);
                        (handle, from, from + 256 + rng.below(8192))
                    });
                    let entry = (rng.below(5) != 0).then(|| rng.below(60) as u32);
                    batch.push((slot, Some(Model { entry, watch, copy })));
                }
                let updates: Vec<Update> = batch
                    .iter()
                    .map(|&(slot, picked)| match picked {
                        Some(p) => update(slot, p.entry, p.watch, p.copy),
                        None => remove(slot),
                    })
                    .collect();
                kernel.apply(&updates).unwrap();
                for (slot, picked) in batch {
                    match picked {
                        Some(p) => {
                            model.insert(slot, p);
                        }
                        None => {
                            model.remove(&slot);
                        }
                    }
                }
                let named: Vec<u32> =
                    (0..rng.below(40)).map(|_| rng.below(320) as u32).collect();
                let ended: Vec<u32> =
                    (0..rng.below(6)).map(|_| rng.below(60) as u32).collect();
                let mut changes: Vec<(u64, u64)> = (0..rng.below(5))
                    .map(|_| {
                        let lo = rng.below(40) * 4096 + rng.below(2048);
                        (lo, lo + 1 + rng.below(8192))
                    })
                    .collect();
                changes.sort_unstable();
                // Join like the caller does.
                let mut joined: Vec<(u64, u64)> = Vec::new();
                for range in changes {
                    match joined.last_mut() {
                        Some(last) if range.0 <= last.1 => last.1 = last.1.max(range.1),
                        _ => joined.push(range),
                    }
                }
                let ranges: Vec<Range> =
                    joined.iter().map(|&(lo, hi)| Range { lo, hi }).collect();
                kernel.query(&named, &ended, &ranges, false, &mut out).unwrap();
                assert_eq!(
                    out,
                    model_candidates(&model, &named, &ended, &joined),
                    "seed {seed} frame {frame} candidates"
                );
                kernel.emit(&mut spans).unwrap();
                assert_eq!(spans, model_spans(&model), "seed {seed} frame {frame} spans");
            }
            let counters = kernel.counters();
            assert_eq!(counters.slots_live, model.len() as u64);
        }
    }

    /// Probe-scale offline bench (15/12 numbers): 78,676 views, 6,120
    /// copies, ~74,588 watch keys, 841 named, 419 changed, ~0.7 watch
    /// hits. Prints query+apply+emit vs a simulated `by_watch` scan.
    /// Ignored: run explicitly with `--ignored --nocapture`.
    #[test]
    #[ignore]
    fn bench_probe_scale() {
        const SLOTS: u32 = 78_676;
        const COPIES: u64 = 6_120;
        let mut kernel = RawKernel::new().unwrap();
        let build: Vec<Update> = (0..SLOTS)
            .map(|slot| {
                let copy = u64::from(slot) % COPIES;
                let base = copy * (1 << 20) + u64::from(slot / COPIES as u32) * 4096;
                update(
                    slot,
                    Some(slot % 60_000),
                    (u64::from(slot) * 4096, u64::from(slot) * 4096 + 2048),
                    Some((copy, base, base + 8192)),
                )
            })
            .collect();
        for chunk in build.chunks(8192) {
            kernel.apply(chunk).unwrap();
        }
        let mut rng = Rng(0x1234_5678_9abc_def1);
        let mut out: Vec<u32> = Vec::new();
        let mut spans: Vec<Span> = Vec::new();
        // Warm: first query rebuilds the watch index, capacities settle.
        kernel.query(&[1, 2, 3], &[], &[Range { lo: 0, hi: 4096 }], false, &mut out).unwrap();
        kernel.emit(&mut spans).unwrap();
        assert_eq!(spans.len() as u64, COPIES);
        let alloc_before = kernel.counters().alloc_events;
        let mut times = Vec::new();
        for pass in 0..200u64 {
            let named: Vec<u32> = (0..841).map(|_| rng.below(u64::from(SLOTS)) as u32).collect();
            let ended: Vec<u32> = (0..8).map(|_| rng.below(60_000) as u32).collect();
            let at = rng.below(u64::from(SLOTS)) * 4096;
            let changes = [Range { lo: at, hi: at + 1024 }];
            let changed: Vec<Update> = (0..419)
                .map(|i| {
                    let slot = ((pass * 419 + i) % u64::from(SLOTS)) as u32;
                    let copy = u64::from(slot) % COPIES;
                    let base = copy * (1 << 20) + u64::from(slot / COPIES as u32) * 4096;
                    // Entry toggles; watch and copy stay (the cheap
                    // changed shape). Every 8th pass watches move too.
                    let watch_lo = u64::from(slot) * 4096 + if pass % 8 == 7 { 64 } else { 0 };
                    update(
                        slot,
                        Some((slot + pass as u32) % 60_000),
                        (watch_lo, watch_lo + 2048),
                        Some((copy, base, base + 8192)),
                    )
                })
                .collect();
            let started = std::time::Instant::now();
            kernel.query(&named, &ended, &changes, false, &mut out).unwrap();
            kernel.apply(&changed).unwrap();
            kernel.emit(&mut spans).unwrap();
            times.push(started.elapsed().as_micros() as u64);
        }
        times.sort_unstable();
        let counters = kernel.counters();
        // Simulated current collect: scan every watch key, binary-search
        // meets() per key (the 1,434 us bywatch phase's shape).
        let mut keys: Vec<(u64, u64)> =
            (0..74_588u64).map(|i| (i * 4096, i * 4096 + 2048)).collect();
        // Hash-map iteration order is not sorted order; shuffle so the
        // scan touches keys the way `by_watch` iteration would.
        for i in (1..keys.len()).rev() {
            let j = rng.below(i as u64 + 1) as usize;
            keys.swap(i, j);
        }
        let joined = [(123_456_789u64, 123_457_813u64)];
        let started = std::time::Instant::now();
        let mut hits = 0u64;
        for _ in 0..200 {
            for &watch in &keys {
                let k = joined.partition_point(|r| r.1 <= watch.0);
                if joined.get(k).is_some_and(|r| r.0 < watch.1) {
                    hits += std::hint::black_box(watch.0);
                }
            }
        }
        let scan_us = started.elapsed().as_micros() as u64 / 200;
        eprintln!(
            "bench_probe_scale: kernel query+apply+emit median {} us p95 {} us; \
             by_watch scan sim {} us/pass (hits {hits}); candidates/pass ~{}; \
             rebuilds {} alloc_events delta {} index_nodes {} pending_scanned {}",
            times[times.len() / 2],
            times[times.len() * 95 / 100],
            scan_us,
            counters.candidates / counters.queries.max(1),
            counters.rebuilds,
            counters.alloc_events - alloc_before,
            counters.index_nodes,
            counters.pending_scanned,
        );
    }

    #[test]
    fn stats_line_names_compares_emit_and_divergences() {
        // The gate evidence line: compares climbing with
        // divergences 0 is a clean shadow/emit run; the counts
        // must all be named, never a bare "ok".
        let line = stats_line(1200, 3000, 2500, 0, false, [11, 2, 3, 4, 5]);
        assert!(line.contains("candidate compares 1200"), "{line}");
        assert!(line.contains("span compares 3000"), "{line}");
        assert!(line.contains("emit passes 2500"), "{line}");
        assert!(line.contains("divergences 0"), "{line}");
        assert!(line.contains("disabled false"), "{line}");
        assert!(line.contains("kernel_delta pending_scanned=11"), "{line}");
        assert!(line.contains("rebuilds=2"), "{line}");
        assert!(line.contains("watch_pending=5"), "{line}");
        let bad = stats_line(10, 10, 0, 1, true, [0; 5]);
        assert!(bad.contains("divergences 1"), "{bad}");
        assert!(bad.contains("disabled true"), "{bad}");
    }
}
