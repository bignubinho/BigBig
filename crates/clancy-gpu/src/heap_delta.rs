//! `CLANCY_HEAP_DELTA=shadow` (opt-in, default off, runtime-only): the
//! T1-sombra Heap Delta Journal + descriptor-persist census. It counts
//! only. It skips no refresh, writes no descriptor heap, changes no
//! order and holds no resource: with the flag off the pass pays one
//! `OnceLock` load and a predictable branch, and nothing here is
//! allocated. `on`/`enforce` do not exist in this stage: they coerce
//! to `shadow` and say so once, so a hand-edited ini can never turn a
//! counting shadow into behaviour. Any critical divergence latches
//! the shadow off for the process (the pass never depends on it).
//!
//! What it judges, and from which independent sources (the
//! doispropria revision's anti-tautology rule):
//!
//! * Dirty side: the slots the pass's event logs named -- the title
//!   wrote the slot (`HostHeap::buffer_changes`), a release ended its
//!   view (`descriptor::ended_in`), or the host copies of its memory
//!   changed (`descriptor::stage::changes_in`). The journal only
//!   records that naming; it does not produce it.
//! * Refreshed side: the slots whose `Picks` record actually changed
//!   when the pass resolved them (`Picks::update`), a different
//!   mechanism from the event logs, plus the copies the refresh loop
//!   really held/refreshed. A changed slot no event named is
//!   `div_missing_dirty`, the fatal class for a future skip.
//! * Identity: `(heap_id, entry_id, generation)`. `heap_id` is a
//!   monotonic id minted at `HostHeap` creation (never a pointer,
//!   never reused); `entry_id` is the title slot index, stable for
//!   the heap's life; `generation` packs the view-table entry and
//!   its generation read from the descriptor record itself
//!   (`descriptor::entry_generation_at`), not from the journal. A
//!   generation that moved on a slot no event named is
//!   `div_identity` (ABA / resource swap without naming).
//!
//! Honest limit of this stage: in a normal pass only named slots are
//! resolved, so `div_missing_dirty` is structurally zero there; it
//! can only fire on a pass that resolves unnamed slots (the
//! diagnostics sweep, a future sampled resolve). The same holds for
//! `div_identity` in a release build: without the diagnostics sweep
//! the notes cover exactly the named slots, so a generation that
//! moved unnamed cannot be seen either. Zero of either divergence
//! in a release session is evidence of nothing and never authorises
//! an enforce stage; that still needs an independent resolve source
//! (sampled resolve or the diagnostics sweep). A complete (`all`)
//! pass -- a heap's first, or after the event logs overflowed --
//! resets the baseline and is counted apart, never judged, because
//! its naming is incomplete by construction. The mass numbers this
//! stage exists for are `dirty_ratio` (changed / named),
//! `would_skip_copies` (copies refreshed although no changed slot
//! reads them: an upper bound, unwatched copies must refresh every
//! frame), `extra_dirty / named`, the census reuse/overflow below
//! and the phase split. Session protocol: run this shadow alone --
//! `heap_delta` counting only, with `CLANCY_HEAP_KERNEL_EMIT`,
//! `CLANCY_HEAP_K2_SHADOW` and `CLANCY_HEAP_PROBE` off (kernel
//! emission would feed the named set from the kernel's output, not
//! the event logs, blinding the journal to slots the kernel omits).
//! Counters are cumulative for the session and reported every
//! [`WINDOW`] passes: differentiate consecutive lines, and read
//! `dirty_ratio` as cumulative, not per-window.
//!
//! Descriptor census: a simulated persistent ring of fixed capacity
//! ([`RING_CAP`] positions) fed the changed slots' `DescKey`s. Fixed
//! capacity is the point: reuse cannot be inflated by allocating
//! more. The key is content, not just slot identity: heap, slot,
//! generation, host copy and the range read in it, so a copy that
//! moved (or a range that changed) under the same entry+generation
//! allocs instead of counting a reuse a real persistent descriptor
//! could not take. Notes with `generation == 0` (no view record)
//! have no content identity at all: they stay out of the census,
//! counted apart as `excluded_no_generation`, never as reuse. The
//! same key noted again is a reuse even in flight (same content:
//! reading it while the GPU reads it is the point of persistence; a
//! moved generation is a different key). A new key
//! takes a free or retired position; a ring with none counts
//! `would_overflow` -- the fallback allocation a real allocator
//! would pay, charged against reuse -- instead of rewriting a live
//! position. `would_rewrite_inflight` is the invariant that the
//! allocator never does that rewrite: it must stay zero, and the
//! pressure gate that can actually fail is overflow against the
//! fixed capacity. Allocation pops a free list rebuilt once per
//! pass in `retire_frame` (one ring scan per pass, trivial), so a
//! full ring counts overflow in O(1) per note instead of scanning
//! the whole ring per note in exactly the dense regime the session
//! measures; `ring_scan_steps` counts the pops so the cost stays
//! auditable. Retirement is fed as `frame - RETIRE_LAG_FRAMES`: an
//! assumed in-flight window, published in the line as
//! `retire_lag_assumed` only -- it is a premise, not a measurement,
//! and no measured-lag field is published until a real fence lag
//! feeds it. No real descriptor heap is touched.
//!
//! Concurrency: the journal and census live behind one mutex taken
//! once per pass, after `HeapPass::finish`, outside `WHOLE_PASS` and
//! `HEAP_PICKS`. The pass collects plain tuples while it runs (only
//! in shadow) and hands them over; no lock or atomic is added to the
//! resolve/refresh loops, and no mutation can arrive during the
//! comparison for this heap because passes are serialised by
//! `WHOLE_PASS` and the event logs are snapshotted at pass start
//! (`seq`/`ended`): a mutation during the pass names its slot at the
//! next pass, exactly as the real pass sees it. Heap destruction
//! (`forget_heap`) takes the same mutex once and drops the heap's
//! entries; a recycled heap address gets a fresh `heap_id`, so stale
//! state cannot alias.
//!
//! Phases: in shadow the pass's existing probe marks
//! (collect/resolve/spans/refresh) are read even without
//! `CLANCY_HEAP_PROBE`, and averaged/maxed here with
//! `shadow_compare` timed apart, outside `picked_ms`. The old
//! `picked_ms` lines keep their exact meaning.

use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

/// Ring positions of the simulated persistent descriptor heap.
/// Fixed and declared: the census cannot inflate reuse by growing.
pub(crate) const RING_CAP: usize = 16_384;
/// Assumed frames in flight before a ring position may be rewritten.
/// Published in the census line; calibrate in the measurement
/// session against the real retirement lag.
pub(crate) const RETIRE_LAG_FRAMES: u64 = 3;
/// Passes per report window (the pass is once a frame).
const WINDOW: u64 = 256;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Mode {
    Off,
    Shadow,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Coercion {
    None,
    /// `on`/`enforce` asked for behaviour this stage does not have.
    OnToShadow,
    /// Unrecognised value: fail closed.
    InvalidToOff,
}

/// Parses `CLANCY_HEAP_DELTA`. Pure. Absent/empty/`off` is off;
/// `shadow`/`count` counts; `on`/`enforce`/`1`/`true` coerce to
/// shadow (there is no enforce to turn on); anything else is off.
pub(crate) fn parse_mode(raw: Option<&str>) -> (Mode, Coercion) {
    let Some(raw) = raw else {
        return (Mode::Off, Coercion::None);
    };
    match raw.trim().to_ascii_lowercase().as_str() {
        "" | "off" | "0" | "false" | "no" => (Mode::Off, Coercion::None),
        "shadow" | "count" => (Mode::Shadow, Coercion::None),
        "on" | "enforce" | "1" | "true" | "yes" => (Mode::Shadow, Coercion::OnToShadow),
        _ => (Mode::Off, Coercion::InvalidToOff),
    }
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        let raw = std::env::var("CLANCY_HEAP_DELTA").ok();
        let (mode, coercion) = parse_mode(raw.as_deref());
        match coercion {
            Coercion::OnToShadow => tracing::warn!(
                "heap delta v1 coerced on->shadow (stage1: counting only, no enforce exists)"
            ),
            Coercion::InvalidToOff => tracing::warn!(
                value = raw.as_deref().unwrap_or_default(),
                "heap delta v1 invalid CLANCY_HEAP_DELTA value, shadow off"
            ),
            Coercion::None => {}
        }
        if mode == Mode::Shadow {
            tracing::info!(
                "heap delta v1 mode=shadow (CLANCY_HEAP_DELTA): counting only, \
                 diagnostic CPU cost, off for playing; run alone (kernel emit, \
                 k2 shadow and heap probe off), counters cumulative per session, \
                 div_missing_dirty/div_identity structurally zero in release"
            );
        }
        mode
    })
}

/// Whether the shadow runs (and has not latched off). One `OnceLock`
/// load plus one atomic load; off, nothing else in this module runs.
pub(crate) fn shadow_on() -> bool {
    mode() == Mode::Shadow && !LATCHED.load(std::sync::atomic::Ordering::Relaxed)
}

static LATCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// One slot's identity in the journal: heap (monotonic id), title
/// slot (stable entry), and the descriptor record's generation,
/// carried beside the key so a moved generation is visible.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct SlotKey {
    pub heap_id: u64,
    pub entry_id: u32,
}

/// A descriptor's identity for the persist census: which heap, which
/// slot, which generation of which table entry it shows, and the
/// host copy + range it reads. Two notes with the same key are the
/// same descriptor content; a moved generation, a moved copy or a
/// changed range is a different descriptor, never a reuse (a real
/// persistent descriptor would have to be rewritten for the new
/// address) and never a rewrite of the old position.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct DescKey {
    pub heap_id: u64,
    pub entry_id: u32,
    pub generation: u64,
    pub copy_id: u64,
    pub copy_from: u64,
    pub copy_to: u64,
}

/// Packs a view-table `(entry, generation)` into one generation
/// word; no entry is 0. Pure.
pub(crate) fn pack_generation(entry: Option<(u32, u32)>) -> u64 {
    match entry {
        Some((entry, generation)) => (u64::from(entry) << 32) | u64::from(generation),
        None => 0,
    }
}

/// One resolved slot as the pass hands it over: identity, the
/// generation read from the descriptor record, whether the `Picks`
/// record changed, and the host copy + range it now reads (copy 0:
/// none). The copy/range ride along so the census key is content.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SlotNote {
    pub entry_id: u32,
    pub generation: u64,
    pub changed: bool,
    pub copy_id: u64,
    pub copy_from: u64,
    pub copy_to: u64,
}

/// One pass as the journal judges it. `named` is the event-named set
/// (deduped by the pass); in a normal pass `notes` covers exactly
/// the named slots, in an `all` pass every slot and `named` is the
/// incomplete naming, counted apart and never judged.
pub(crate) struct PassFeed<'a> {
    pub heap_id: u64,
    pub frame: u64,
    pub all: bool,
    pub named: &'a [u32],
    pub notes: &'a [SlotNote],
    /// Copies the refresh loop held/refreshed this pass.
    pub copies_refreshed: u64,
    /// Phase microseconds: collect, resolve, spans, refresh, total.
    pub phases_us: [u64; 5],
}

#[derive(Default, Clone, Copy, Debug)]
struct Entry {
    generation: u64,
    /// Epoch of the pass whose event logs named this slot.
    dirty_epoch: u64,
    /// Epoch of the pass that last saw a changed note for this slot:
    /// the independent stamp `extra_dirty`/`reconcile_diff` count
    /// from, so neither is defined from the other side's totals.
    changed_epoch: u64,
    /// Epoch of the pass that already counted this slot in the
    /// extra-dirty recount (named lists may repeat a slot).
    counted_epoch: u64,
}

#[derive(Default, Debug)]
pub(crate) struct Counters {
    pub frames: u64,
    pub all_passes: u64,
    pub loser_frames: u64,
    pub heaps_forgotten: u64,
    pub first_seen: u64,
    pub named: u64,
    pub changed: u64,
    pub dirty_matched: u64,
    pub extra_dirty: u64,
    pub div_missing_dirty: u64,
    pub div_identity: u64,
    pub div_generation_wrap: u64,
    /// Copies refreshed in judged (non-`all`) passes: the same
    /// regime `would_skip_copies` is counted in, so their ratio is
    /// one regime, not two.
    pub copies_refreshed: u64,
    /// Copies refreshed in `all` baseline passes, counted apart and
    /// never in the skip ratio (no skip is judged there).
    pub copies_refreshed_all: u64,
    pub would_skip_copies: u64,
    /// Changed notes repeating a slot already changed this pass.
    pub duplicate_notes: u64,
    pub reconcile_diff: u64,
}

impl Counters {
    pub fn divergences(&self) -> u64 {
        self.div_missing_dirty + self.div_identity + self.div_generation_wrap
    }
}

#[derive(Default, Debug)]
struct Phases {
    passes: u64,
    sum_us: [u64; 6],
    max_us: [u64; 6],
}

impl Phases {
    fn record(&mut self, phases_us: [u64; 5], compare_us: u64) {
        self.passes += 1;
        let values = [
            phases_us[0],
            phases_us[1],
            phases_us[2],
            phases_us[3],
            compare_us,
            phases_us[4],
        ];
        for (sum, max, value) in self
            .sum_us
            .iter_mut()
            .zip(self.max_us.iter_mut())
            .zip(values)
            .map(|((sum, max), value)| (sum, max, value))
        {
            *sum += value;
            *max = (*max).max(value);
        }
    }

    fn avg_ms(&self, at: usize) -> f64 {
        if self.passes == 0 {
            0.0
        } else {
            self.sum_us[at] as f64 / self.passes as f64 / 1e3
        }
    }

    fn max_ms(&self, at: usize) -> f64 {
        self.max_us[at] as f64 / 1e3
    }
}

/// The simulated persistent descriptor ring. Pure logic, fixed
/// capacity, no real heap.
pub(crate) struct PersistCensus {
    ring: Vec<Option<(DescKey, u64)>>,
    placed: HashMap<DescKey, usize>,
    /// Positions free or retired at the last `retire_frame`,
    /// popped by allocation. Rebuilt once per pass (one ring scan);
    /// a popped position is rechecked, because a reuse since the
    /// rebuild may have made it live again.
    free_list: Vec<usize>,
    retired: u64,
    pub noted: u64,
    pub would_reuse: u64,
    pub would_alloc: u64,
    pub would_overflow: u64,
    pub would_rewrite_inflight: u64,
    /// Changed notes kept out of the census for `generation == 0`
    /// (no view record, no content identity): never reuse, never
    /// alloc, visible so the exclusion itself is measured.
    pub excluded_no_generation: u64,
    pub high_water: usize,
    /// Free-list pops in `note`: the per-note cost evidence. A full
    /// ring overflows without scanning, so this stays ~1 per alloc.
    pub scan_steps: u64,
}

impl PersistCensus {
    pub fn new(capacity: usize) -> Self {
        Self {
            ring: vec![None; capacity],
            placed: HashMap::new(),
            free_list: (0..capacity).rev().collect(),
            retired: 0,
            noted: 0,
            would_reuse: 0,
            would_alloc: 0,
            would_overflow: 0,
            would_rewrite_inflight: 0,
            excluded_no_generation: 0,
            high_water: 0,
            scan_steps: 0,
        }
    }

    /// Frames up to `frame` have retired: their ring positions may
    /// be rewritten. Called once per pass; rebuilds the free list
    /// with one ring scan so `note` never scans per note. The lag
    /// (`now - frame`) is the caller's assumption, published as
    /// `retire_lag_assumed`, never republished as a measurement.
    pub fn retire_frame(&mut self, frame: u64, now: u64) {
        self.retired = self.retired.max(frame);
        self.free_list.clear();
        for (at, slot) in self.ring.iter().enumerate() {
            let free = match slot {
                None => true,
                Some((_, placed_frame)) => !self.inflight(*placed_frame, now),
            };
            if free {
                self.free_list.push(at);
            }
        }
    }

    fn inflight(&self, frame: u64, now: u64) -> bool {
        frame < now && frame > self.retired
    }

    /// One descriptor the pass (re)made. The same key already
    /// placed is a reuse (identical content, in flight or not); a
    /// new key takes the next free/retired position or counts
    /// overflow -- never a rewrite of a live position, which is
    /// what `would_rewrite_inflight` invariants at zero.
    pub fn note(&mut self, key: DescKey, frame: u64) {
        self.noted += 1;
        if key.generation == 0 {
            // No view record: no content identity to reuse or alloc.
            self.excluded_no_generation += 1;
            return;
        }
        if let Some(&at) = self.placed.get(&key) {
            self.would_reuse += 1;
            self.ring[at] = Some((key, frame));
            return;
        }
        // Pop free/retired positions only: O(1) amortised per note,
        // overflow included. A position a reuse made live again
        // since the rebuild is discarded, never rewritten.
        while let Some(at) = self.free_list.pop() {
            self.scan_steps += 1;
            let free = match self.ring[at] {
                None => true,
                Some((_, placed_frame)) => !self.inflight(placed_frame, frame),
            };
            if free {
                if let Some((old, _)) = self.ring[at].take() {
                    self.placed.remove(&old);
                }
                self.ring[at] = Some((key, frame));
                self.placed.insert(key, at);
                self.would_alloc += 1;
                self.high_water = self.high_water.max(self.placed.len());
                return;
            }
        }
        self.would_overflow += 1;
    }

    pub fn reuse_ratio(&self) -> f64 {
        // Excluded no-generation notes are in none of the three:
        // they neither inflate nor deflate the ratio.
        let total = self.would_reuse + self.would_alloc + self.would_overflow;
        if total == 0 {
            0.0
        } else {
            self.would_reuse as f64 / total as f64
        }
    }
}

/// The journal + census state. Pure apart from the report line, so
/// the divergence/dedup/reconciliation/capacity rules are unit
/// tested without a GPU.
pub(crate) struct Shadow {
    entries: HashMap<SlotKey, Entry>,
    epochs: HashMap<u64, u64>,
    winner_frames: HashMap<u64, u64>,
    pub counters: Counters,
    pub census: PersistCensus,
    phases: Phases,
    pub latched: bool,
    window_passes: u64,
}

impl Default for Shadow {
    fn default() -> Self {
        Self::new(RING_CAP)
    }
}

impl Shadow {
    pub fn new(ring_capacity: usize) -> Self {
        Self {
            entries: HashMap::new(),
            epochs: HashMap::new(),
            winner_frames: HashMap::new(),
            counters: Counters::default(),
            census: PersistCensus::new(ring_capacity),
            phases: Phases::default(),
            latched: false,
            window_passes: 0,
        }
    }

    pub fn record_loser(&mut self, _heap_id: u64) {
        self.counters.loser_frames += 1;
    }

    pub fn forget_heap(&mut self, heap_id: u64) {
        let before = self.entries.len();
        self.entries.retain(|key, _| key.heap_id != heap_id);
        self.epochs.remove(&heap_id);
        self.winner_frames.remove(&heap_id);
        if self.entries.len() != before {
            self.counters.heaps_forgotten += 1;
        }
    }

    /// Judges one pass. Returns the first divergence's
    /// `(heap_id, entry_id, generation)` when this pass latched.
    pub fn observe_pass(&mut self, feed: &PassFeed<'_>) -> Option<(u64, u32, u64)> {
        let counters = &mut self.counters;
        counters.frames += 1;
        *self.winner_frames.entry(feed.heap_id).or_default() += 1;
        self.census
            .retire_frame(feed.frame.saturating_sub(RETIRE_LAG_FRAMES), feed.frame);

        if feed.all {
            // Baseline reset: record every slot's generation, judge
            // nothing (the naming is incomplete by construction).
            counters.all_passes += 1;
            // Baseline copies apart: no skip is judged in an `all`
            // pass, so they never enter the skip ratio's denominator.
            counters.copies_refreshed_all += feed.copies_refreshed;
            for note in feed.notes {
                let key = SlotKey {
                    heap_id: feed.heap_id,
                    entry_id: note.entry_id,
                };
                if self
                    .entries
                    .insert(
                        key,
                        Entry {
                            generation: note.generation,
                            ..Entry::default()
                        },
                    )
                    .is_none()
                {
                    counters.first_seen += 1;
                }
            }
            return None;
        }

        // Dirty set for this heap this pass, deduped by epoch stamp
        // (no per-frame hash set of slots: the stamp is the dedup).
        let epoch = {
            let epoch = self.epochs.entry(feed.heap_id).or_default();
            *epoch = epoch.wrapping_add(1);
            if *epoch == 0 {
                *epoch = 1;
            }
            *epoch
        };
        let mut dirty: u64 = 0;
        for &entry_id in feed.named {
            let key = SlotKey {
                heap_id: feed.heap_id,
                entry_id,
            };
            let entry = self.entries.entry(key).or_insert_with(|| {
                counters.first_seen += 1;
                Entry::default()
            });
            if entry.dirty_epoch != epoch {
                entry.dirty_epoch = epoch;
                dirty += 1;
            }
        }
        counters.named += dirty;

        let mut changed: u64 = 0;
        let mut matched: u64 = 0;
        let mut missing: u64 = 0;
        let mut changed_copies: HashSet<u64> = HashSet::new();
        let mut first_divergence = None;
        for note in feed.notes {
            let key = SlotKey {
                heap_id: feed.heap_id,
                entry_id: note.entry_id,
            };
            let known = self.entries.get(&key).copied();
            let is_dirty = known.is_some_and(|entry| entry.dirty_epoch == epoch);
            if note.generation == u64::MAX {
                counters.div_generation_wrap += 1;
                first_divergence.get_or_insert((feed.heap_id, note.entry_id, note.generation));
            }
            match known {
                None => {
                    counters.first_seen += 1;
                }
                Some(entry) if entry.generation != note.generation && !is_dirty => {
                    // The descriptor record moved and no event named
                    // the slot: a skip would have kept the old view.
                    counters.div_identity += 1;
                    first_divergence.get_or_insert((feed.heap_id, note.entry_id, note.generation));
                }
                _ => {}
            }
            let already_changed = known.is_some_and(|entry| entry.changed_epoch == epoch);
            if note.changed {
                changed += 1;
                if already_changed {
                    // A second changed note for one slot in one pass:
                    // counted, never double-judged, and it breaks the
                    // reconciliation below instead of hiding in it.
                    counters.duplicate_notes += 1;
                } else {
                    if is_dirty {
                        matched += 1;
                    } else {
                        missing += 1;
                        counters.div_missing_dirty += 1;
                        first_divergence
                            .get_or_insert((feed.heap_id, note.entry_id, note.generation));
                    }
                    if note.copy_id != 0 {
                        changed_copies.insert(note.copy_id);
                    }
                    self.census.note(
                        DescKey {
                            heap_id: feed.heap_id,
                            entry_id: note.entry_id,
                            generation: note.generation,
                            copy_id: note.copy_id,
                            copy_from: note.copy_from,
                            copy_to: note.copy_to,
                        },
                        feed.frame,
                    );
                }
            }
            self.entries.insert(
                key,
                Entry {
                    generation: note.generation,
                    dirty_epoch: if is_dirty { epoch } else { 0 },
                    changed_epoch: if note.changed || already_changed {
                        epoch
                    } else {
                        known.map_or(0, |entry| entry.changed_epoch)
                    },
                    counted_epoch: known.map_or(0, |entry| entry.counted_epoch),
                },
            );
        }
        counters.changed += changed;
        counters.dirty_matched += matched;
        // Extra dirty counted independently: recount the named set
        // and take the slots no changed note stamped this epoch.
        // Neither side is defined from the other's total, so the
        // reconciliation can fail -- a duplicate changed note breaks
        // the first equation, a lost stamp the second.
        let mut extra: u64 = 0;
        for &entry_id in feed.named {
            let key = SlotKey {
                heap_id: feed.heap_id,
                entry_id,
            };
            if let Some(entry) = self.entries.get_mut(&key)
                && entry.counted_epoch != epoch
            {
                entry.counted_epoch = epoch;
                if entry.dirty_epoch == epoch && entry.changed_epoch != epoch {
                    extra += 1;
                }
            }
        }
        counters.extra_dirty += extra;
        // Reconciliation, both equations, every pass:
        // changed = matched + missing (+ duplicates, which fail it);
        // dirty = matched + extra.
        let diff = (changed as i64 - matched as i64 - missing as i64).unsigned_abs()
            + (dirty as i64 - matched as i64 - extra as i64).unsigned_abs();
        counters.reconcile_diff += diff;
        // Same regime both sides: judged passes only (`all` copies
        // went to `copies_refreshed_all` above).
        counters.copies_refreshed += feed.copies_refreshed;
        counters.would_skip_copies += feed
            .copies_refreshed
            .saturating_sub(changed_copies.len() as u64);

        if self.census.would_rewrite_inflight > 0 && first_divergence.is_none() {
            first_divergence = Some((feed.heap_id, 0, 0));
        }
        if (counters.divergences() > 0 || self.census.would_rewrite_inflight > 0) && !self.latched {
            self.latched = true;
            return first_divergence;
        }
        None
    }

    fn report_line(&self) -> String {
        let c = &self.counters;
        let dirty_ratio = if c.named == 0 {
            "-".to_owned()
        } else {
            format!("{:.3}", c.changed as f64 / c.named as f64)
        };
        let winner_frames: u64 = self.winner_frames.values().sum();
        format!(
            "heap delta v1 mode=shadow frames={} all_passes={} winner_frames={} \
             pass_loser_frames={} heaps={} heaps_forgotten={} first_seen={} \
             named={} changed={} dirty_ratio={} dirty_matched={} extra_dirty={} \
             divergences={} div_missing_dirty={} div_identity={} \
             div_generation_wrap={} reconcile_diff={} duplicate_notes={} \
             copies_refreshed={} copies_refreshed_all={} \
             would_skip_copies={} latched={}",
            c.frames,
            c.all_passes,
            winner_frames,
            c.loser_frames,
            self.winner_frames.len(),
            c.heaps_forgotten,
            c.first_seen,
            c.named,
            c.changed,
            dirty_ratio,
            c.dirty_matched,
            c.extra_dirty,
            c.divergences(),
            c.div_missing_dirty,
            c.div_identity,
            c.div_generation_wrap,
            c.reconcile_diff,
            c.duplicate_notes,
            c.copies_refreshed,
            c.copies_refreshed_all,
            c.would_skip_copies,
            u8::from(self.latched),
        )
    }

    fn census_line(&self) -> String {
        let census = &self.census;
        format!(
            "descriptor persist v1 mode=shadow noted={} would_reuse={} \
             would_alloc={} would_overflow={} would_rewrite_inflight={} \
             excluded_no_generation={} reuse_ratio={:.3} ring_cap={} \
             ring_high_water={} ring_scan_steps={} \
             retire_lag_assumed={} latched={}",
            census.noted,
            census.would_reuse,
            census.would_alloc,
            census.would_overflow,
            census.would_rewrite_inflight,
            census.excluded_no_generation,
            census.reuse_ratio(),
            census.ring.len(),
            census.high_water,
            census.scan_steps,
            RETIRE_LAG_FRAMES,
            u8::from(self.latched),
        )
    }

    fn phases_line(&self) -> String {
        let p = &self.phases;
        let unaccounted =
            (p.avg_ms(5) - p.avg_ms(0) - p.avg_ms(1) - p.avg_ms(2) - p.avg_ms(3)).max(0.0);
        format!(
            "heap phases v1 passes={} picked_ms_total={:.3} picked_ms_max={:.3} \
             collect={:.3} resolve={:.3} spans={:.3} refresh={:.3} \
             refresh_max={:.3} shadow_compare={:.3} shadow_compare_max={:.3} \
             unaccounted={:.3}",
            p.passes,
            p.avg_ms(5),
            p.max_ms(5),
            p.avg_ms(0),
            p.avg_ms(1),
            p.avg_ms(2),
            p.avg_ms(3),
            p.max_ms(3),
            p.avg_ms(4),
            p.max_ms(4),
            unaccounted,
        )
    }
}

fn state() -> &'static Mutex<Shadow> {
    static STATE: OnceLock<Mutex<Shadow>> = OnceLock::new();
    STATE.get_or_init(|| Mutex::new(Shadow::default()))
}

/// A heap lost the once-per-frame gate to another heap/list.
pub(crate) fn record_loser(heap_id: u64) {
    if shadow_on() {
        state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .record_loser(heap_id);
    }
}

/// The heap was destroyed: drop its journal entries so a recycled
/// address (fresh `heap_id`) cannot alias stale state.
pub(crate) fn forget_heap(heap_id: u64) {
    if mode() == Mode::Shadow {
        state()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .forget_heap(heap_id);
    }
}

/// Judges one finished pass and, every [`WINDOW`] passes, says the
/// three lines. Called after `HeapPass::finish`, outside every pass
/// lock; the comparison clock is its own phase, never in
/// `picked_ms`.
pub(crate) fn record_pass(feed: &PassFeed<'_>) {
    if !shadow_on() {
        return;
    }
    let began = std::time::Instant::now();
    let mut shadow = state().lock().unwrap_or_else(|e| e.into_inner());
    let divergence = shadow.observe_pass(feed);
    let compare_us = began.elapsed().as_micros() as u64;
    shadow.phases.record(feed.phases_us, compare_us);
    shadow.window_passes += 1;
    if let Some((heap_id, entry_id, generation)) = divergence {
        LATCHED.store(true, std::sync::atomic::Ordering::Relaxed);
        tracing::warn!(
            heap_id,
            entry_id,
            generation,
            "heap delta v1 divergence, shadow latched off for the process \
             (counting only; the pass is unchanged)"
        );
        tracing::info!("{}", shadow.report_line());
        tracing::info!("{}", shadow.census_line());
        tracing::info!("{}", shadow.phases_line());
        return;
    }
    if shadow.window_passes >= WINDOW {
        shadow.window_passes = 0;
        tracing::info!("{}", shadow.report_line());
        tracing::info!("{}", shadow.census_line());
        tracing::info!("{}", shadow.phases_line());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(entry_id: u32, generation: u64, changed: bool) -> SlotNote {
        SlotNote {
            entry_id,
            generation,
            changed,
            copy_id: 0,
            copy_from: 0,
            copy_to: 0,
        }
    }

    fn note_copy(
        entry_id: u32,
        generation: u64,
        copy_id: u64,
        copy_from: u64,
        copy_to: u64,
    ) -> SlotNote {
        SlotNote {
            entry_id,
            generation,
            changed: true,
            copy_id,
            copy_from,
            copy_to,
        }
    }

    fn feed<'a>(heap_id: u64, frame: u64, named: &'a [u32], notes: &'a [SlotNote]) -> PassFeed<'a> {
        PassFeed {
            heap_id,
            frame,
            all: false,
            named,
            notes,
            copies_refreshed: 0,
            phases_us: [0; 5],
        }
    }

    #[test]
    fn parse_mode_coerces_on_and_fails_closed() {
        assert_eq!(parse_mode(None), (Mode::Off, Coercion::None));
        assert_eq!(parse_mode(Some("")), (Mode::Off, Coercion::None));
        assert_eq!(parse_mode(Some("off")), (Mode::Off, Coercion::None));
        assert_eq!(parse_mode(Some(" Shadow ")), (Mode::Shadow, Coercion::None));
        assert_eq!(parse_mode(Some("count")), (Mode::Shadow, Coercion::None));
        assert_eq!(parse_mode(Some("on")), (Mode::Shadow, Coercion::OnToShadow));
        assert_eq!(
            parse_mode(Some("ENFORCE")),
            (Mode::Shadow, Coercion::OnToShadow)
        );
        assert_eq!(
            parse_mode(Some("banana")),
            (Mode::Off, Coercion::InvalidToOff)
        );
    }

    #[test]
    fn dedup_by_epoch_and_reconciliation_close() {
        let mut shadow = Shadow::new(16);
        // Slot 7 named three times in one pass: one dirty entry.
        let named = [7, 7, 7, 9];
        let notes = [note(7, 10, true), note(9, 20, false)];
        assert_eq!(shadow.observe_pass(&feed(1, 1, &named, &notes)), None);
        let c = &shadow.counters;
        assert_eq!(c.named, 2);
        assert_eq!(c.changed, 1);
        assert_eq!(c.dirty_matched, 1);
        assert_eq!(c.extra_dirty, 1);
        assert_eq!(c.reconcile_diff, 0);
        assert_eq!(c.divergences(), 0);
        // Next pass, nothing named, nothing resolved: no residue.
        assert_eq!(shadow.observe_pass(&feed(1, 2, &[], &[])), None);
        assert_eq!(shadow.counters.named, 2);
        assert_eq!(shadow.counters.reconcile_diff, 0);
    }

    #[test]
    fn changed_without_naming_is_missing_dirty_and_latches() {
        let mut shadow = Shadow::new(16);
        let named = [1];
        let notes = [note(1, 5, false), note(2, 6, true)];
        let divergence = shadow.observe_pass(&feed(3, 1, &named, &notes));
        assert_eq!(divergence, Some((3, 2, 6)));
        assert!(shadow.latched);
        assert_eq!(shadow.counters.div_missing_dirty, 1);
        assert_eq!(shadow.counters.reconcile_diff, 0);
    }

    #[test]
    fn generation_moved_without_naming_is_identity_divergence() {
        let mut shadow = Shadow::new(16);
        // Baseline pass names slot 4 at generation 10.
        assert_eq!(
            shadow.observe_pass(&feed(1, 1, &[4], &[note(4, 10, true)])),
            None
        );
        // Resolved again unnamed (sweep shape) at generation 11,
        // record unchanged in Picks: identity moved silently.
        let divergence = shadow.observe_pass(&feed(1, 2, &[], &[note(4, 11, false)]));
        assert_eq!(divergence, Some((1, 4, 11)));
        assert_eq!(shadow.counters.div_identity, 1);
        // The same move named by an event is ordinary, not a fault.
        let mut shadow = Shadow::new(16);
        assert_eq!(
            shadow.observe_pass(&feed(1, 1, &[4], &[note(4, 10, true)])),
            None
        );
        assert_eq!(
            shadow.observe_pass(&feed(1, 2, &[4], &[note(4, 11, true)])),
            None
        );
        assert_eq!(shadow.counters.divergences(), 0);
    }

    #[test]
    fn all_pass_resets_baseline_without_judging() {
        let mut shadow = Shadow::new(16);
        let notes = [note(1, 10, true), note(2, 20, true)];
        let mut all = feed(1, 1, &[], &notes);
        all.all = true;
        all.copies_refreshed = 50;
        assert_eq!(shadow.observe_pass(&all), None);
        assert_eq!(shadow.counters.all_passes, 1);
        assert_eq!(shadow.counters.divergences(), 0);
        assert_eq!(shadow.counters.first_seen, 2);
        // Denominator regime: baseline copies apart, never in the
        // skip ratio (no skip is judged in an `all` pass).
        assert_eq!(shadow.counters.copies_refreshed, 0);
        assert_eq!(shadow.counters.copies_refreshed_all, 50);
        assert_eq!(shadow.counters.would_skip_copies, 0);
        // A later unnamed resolve at the baseline generation is clean.
        assert_eq!(
            shadow.observe_pass(&feed(1, 2, &[], &[note(1, 10, false)])),
            None
        );
    }

    #[test]
    fn multi_heap_dirty_does_not_leak_and_forget_clears() {
        let mut shadow = Shadow::new(16);
        // Heap 1 names slot 5; heap 2 resolves slot 5 changed
        // unnamed: heap 1's dirty must not cover heap 2.
        assert_eq!(
            shadow.observe_pass(&feed(1, 1, &[5], &[note(5, 1, false)])),
            None
        );
        let divergence = shadow.observe_pass(&feed(2, 1, &[], &[note(5, 1, true)]));
        assert_eq!(divergence, Some((2, 5, 1)));
        shadow.forget_heap(1);
        assert_eq!(shadow.counters.heaps_forgotten, 1);
        assert!(shadow.entries.keys().all(|key| key.heap_id != 1));
        shadow.record_loser(2);
        shadow.record_loser(2);
        assert_eq!(shadow.counters.loser_frames, 2);
    }

    #[test]
    fn generation_wrap_is_named_never_silent() {
        let mut shadow = Shadow::new(16);
        let divergence = shadow.observe_pass(&feed(1, 1, &[1], &[note(1, u64::MAX, true)]));
        assert_eq!(divergence, Some((1, 1, u64::MAX)));
        assert_eq!(shadow.counters.div_generation_wrap, 1);
    }

    #[test]
    fn would_skip_copies_counts_refreshed_without_changed_slot() {
        let mut shadow = Shadow::new(16);
        let mut changed = note(1, 10, true);
        changed.copy_id = 42;
        let notes = [changed];
        let mut feed = feed(1, 1, &[1], &notes);
        feed.copies_refreshed = 100;
        assert_eq!(shadow.observe_pass(&feed), None);
        assert_eq!(shadow.counters.would_skip_copies, 99);
    }

    #[test]
    fn census_capacity_is_fixed_and_overflow_is_counted() {
        let mut census = PersistCensus::new(4);
        let key = |entry_id| DescKey {
            heap_id: 1,
            entry_id,
            generation: 1,
            copy_id: 7,
            copy_from: 0,
            copy_to: 64,
        };
        for entry_id in 0..4 {
            census.note(key(entry_id), 10);
        }
        assert_eq!(census.would_alloc, 4);
        assert_eq!(census.high_water, 4);
        // Ring full of in-flight positions: overflow, never rewrite.
        census.note(key(99), 11);
        assert_eq!(census.would_overflow, 1);
        assert_eq!(census.would_rewrite_inflight, 0);
        // After retirement the next note reuses a position by alloc.
        census.retire_frame(10, 14);
        census.note(key(99), 14);
        assert_eq!(census.would_alloc, 5);
        assert!(census.reuse_ratio() < 1.0);
    }

    #[test]
    fn census_same_key_reuses_in_flight_and_never_rewrites() {
        let mut census = PersistCensus::new(8);
        let key = DescKey {
            heap_id: 1,
            entry_id: 7,
            generation: 3,
            copy_id: 7,
            copy_from: 0,
            copy_to: 64,
        };
        census.note(key, 10);
        census.note(key, 10);
        assert_eq!(census.would_reuse, 1, "same frame is a reuse");
        census.note(key, 11);
        assert_eq!(census.would_reuse, 2, "same content reuses in flight");
        assert_eq!(census.would_rewrite_inflight, 0);
        // A moved generation is a different descriptor: it allocs a
        // new position instead of rewriting the live one.
        census.note(
            DescKey {
                generation: 4,
                ..key
            },
            12,
        );
        assert_eq!(census.would_alloc, 2);
        assert_eq!(census.would_rewrite_inflight, 0);
    }

    #[test]
    fn report_lines_carry_reconciliation_and_capacity() {
        let mut shadow = Shadow::new(16);
        assert_eq!(
            shadow.observe_pass(&feed(1, 1, &[1], &[note(1, 10, true)])),
            None
        );
        let line = shadow.report_line();
        assert!(line.starts_with("heap delta v1 mode=shadow "), "{line}");
        assert!(line.contains("dirty_matched=1"), "{line}");
        assert!(line.contains("reconcile_diff=0"), "{line}");
        assert!(line.contains("divergences=0"), "{line}");
        let census = shadow.census_line();
        assert!(census.contains("would_rewrite_inflight=0"), "{census}");
        assert!(census.contains("ring_cap=16"), "{census}");
        assert!(census.contains("retire_lag_assumed=3"), "{census}");
        assert!(!census.contains("retire_lag_max"), "{census}");
        assert!(line.contains("duplicate_notes=0"), "{line}");
        shadow.phases.record([100, 200, 50, 300, 700], 40);
        let phases = shadow.phases_line();
        assert!(phases.contains("picked_ms_total=0.700"), "{phases}");
        assert!(phases.contains("shadow_compare=0.040"), "{phases}");
    }

    #[test]
    fn census_moved_copy_or_range_allocs_never_reuses() {
        let mut shadow = Shadow::new(16);
        // Same slot, same generation, same copy/range: reuse.
        assert_eq!(
            shadow.observe_pass(&feed(1, 1, &[4], &[note_copy(4, 10, 42, 0, 64)])),
            None
        );
        assert_eq!(
            shadow.observe_pass(&feed(1, 2, &[4], &[note_copy(4, 10, 42, 0, 64)])),
            None
        );
        assert_eq!(shadow.census.would_reuse, 1);
        // Copy moved under the same entry+generation: a real
        // persistent descriptor would be rewritten, so alloc.
        assert_eq!(
            shadow.observe_pass(&feed(1, 3, &[4], &[note_copy(4, 10, 43, 0, 64)])),
            None
        );
        assert_eq!(shadow.census.would_reuse, 1, "moved copy is not reuse");
        assert_eq!(shadow.census.would_alloc, 2);
        // Same copy, another range: also alloc, never reuse.
        assert_eq!(
            shadow.observe_pass(&feed(1, 4, &[4], &[note_copy(4, 10, 43, 64, 128)])),
            None
        );
        assert_eq!(shadow.census.would_reuse, 1, "moved range is not reuse");
        assert_eq!(shadow.census.would_alloc, 3);
    }

    #[test]
    fn census_generation_zero_is_excluded_never_reuse() {
        let mut shadow = Shadow::new(16);
        // No view record (generation 0) changing every pass, even
        // with a copy: outside the census, counted apart.
        for frame in 1..=3 {
            assert_eq!(
                shadow.observe_pass(&feed(
                    1,
                    frame,
                    &[9],
                    &[note_copy(9, 0, 100 + frame, 0, 64)],
                )),
                None
            );
        }
        assert_eq!(shadow.census.excluded_no_generation, 3);
        assert_eq!(shadow.census.would_reuse, 0);
        assert_eq!(shadow.census.would_alloc, 0);
        assert_eq!(shadow.census.reuse_ratio(), 0.0);
    }

    #[test]
    fn reconcile_duplicate_note_fails_and_absent_note_counts_extra() {
        // Duplicate changed note for one named slot: reconciliation
        // must fail, not absorb it by construction.
        let mut shadow = Shadow::new(16);
        let notes = [note(7, 10, true), note(7, 10, true)];
        assert_eq!(shadow.observe_pass(&feed(1, 1, &[7], &notes)), None);
        assert_eq!(shadow.counters.duplicate_notes, 1);
        assert_eq!(shadow.counters.dirty_matched, 1);
        assert_eq!(shadow.counters.extra_dirty, 0);
        assert_eq!(shadow.counters.reconcile_diff, 1);
        // Census judged the slot once, not twice.
        assert_eq!(shadow.census.noted, 1);
        // Named slot with no note at all: extra counted by the
        // independent recount, equations still close.
        let mut shadow = Shadow::new(16);
        assert_eq!(
            shadow.observe_pass(&feed(1, 1, &[7, 8], &[note(7, 10, true)])),
            None
        );
        assert_eq!(shadow.counters.named, 2);
        assert_eq!(shadow.counters.dirty_matched, 1);
        assert_eq!(shadow.counters.extra_dirty, 1);
        assert_eq!(shadow.counters.reconcile_diff, 0);
    }

    #[test]
    fn census_full_ring_overflow_is_constant_per_note() {
        // Fill the ring in flight, then flood new keys: overflow
        // must not scan the ring per note (the dense-session hitch).
        let mut census = PersistCensus::new(1_024);
        let key = |entry_id| DescKey {
            heap_id: 1,
            entry_id,
            generation: 1,
            copy_id: 7,
            copy_from: 0,
            copy_to: 64,
        };
        for entry_id in 0..1_024 {
            census.note(key(entry_id), 10);
        }
        assert_eq!(census.would_alloc, 1_024);
        let steps_before = census.scan_steps;
        for entry_id in 1_024..101_024 {
            census.note(key(entry_id), 11);
        }
        assert_eq!(census.would_overflow, 100_000);
        assert_eq!(census.would_rewrite_inflight, 0);
        assert!(
            census.scan_steps - steps_before <= 1_024,
            "overflow scanned {} steps for 100k notes",
            census.scan_steps - steps_before
        );
        // After retirement the free list refills once and allocs
        // resume, still without a per-note scan.
        census.retire_frame(10, 14);
        census.note(key(200_000), 14);
        assert_eq!(census.would_alloc, 1_025);
    }

    #[test]
    fn skip_ratio_denominator_excludes_all_passes() {
        let mut shadow = Shadow::new(16);
        let notes = [note(1, 10, true)];
        let mut all = feed(1, 1, &[], &notes);
        all.all = true;
        all.copies_refreshed = 1_000;
        assert_eq!(shadow.observe_pass(&all), None);
        let judged_notes = [note_copy(1, 10, 42, 0, 64)];
        let mut judged = feed(1, 2, &[1], &judged_notes);
        judged.copies_refreshed = 100;
        assert_eq!(shadow.observe_pass(&judged), None);
        // 100 judged copies, 1 read by the changed slot: skip 99 of
        // 100, uncontaminated by the 1,000 baseline copies.
        assert_eq!(shadow.counters.copies_refreshed, 100);
        assert_eq!(shadow.counters.copies_refreshed_all, 1_000);
        assert_eq!(shadow.counters.would_skip_copies, 99);
    }
}
