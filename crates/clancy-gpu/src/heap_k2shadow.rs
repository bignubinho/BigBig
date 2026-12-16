//! `CLANCY_HEAP_K2_SHADOW=1` (opt-in, default off, runtime-only): the
//! K2 skip-by-version shadow. It classifies every refresh the layer
//! emits -- owned holds in the heap pass and elsewhere, plain and exact
//! updates at submission -- into exactly one class, and for the one
//! class a future skip could take (`clean_would_skip`) it runs the
//! false-skip oracle against what the real update then copied. It
//! skips nothing, holds nothing extra, asks the write-watch journal
//! nothing new (`crate::watch::asked` reads the standing asking only,
//! never the kernel), and changes no order: with the flag on, the only
//! new work is classification, counters and the decide clock, whose
//! cost is itself counted (`decide_us`) so the perturbation is declared
//! in the same line that reports the population.
//!
//! Why a shadow and not the skip: the 15/12 probe found the heap
//! pass's refreshes 100% owned (6,120/6,120, defer 0), and an owned
//! copy has nothing a version skip may drop -- its hold is the whole
//! refresh. Whether any skippable population exists elsewhere (bind
//! refreshes, driving instead of idle) and what its update time is
//! worth is what this measures, per origin, before any skip is
//! designed. Design and proof table: `cppnext-a-k2.md` in the audit
//! folder. A single `false_skip` in a real route fails the proof: the
//! classification said clean and the update still copied bytes.
//!
//! Off: one `OnceLock` load per pass/submission/owned use and
//! predictable branches; no clock, no atomic, no lock is added to any
//! path. On: sharded relaxed atomics per copy (wide-flush jobs by job
//! index, as the heap probe), one line per origin every 256 normal
//! heap passes; a complete (`all`) pass is counted apart. Averages
//! are per pass; `false_skip` is the window's integer total, never an
//! average -- one case must not dilute into 256 passes.

use std::sync::atomic::{AtomicU64, Ordering};

pub(crate) const WINDOW: u64 = 256;

/// Where a refresh was scheduled from. `Mixed` is a gathered copy with
/// plain refreshes from both the heap pass and elsewhere; its bytes
/// and time are reported as their own line, never apportioned.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Origin {
    Heap = 0,
    Other = 1,
    Mixed = 2,
}

pub(crate) fn origin(heap_members: u32, other_members: u32) -> Origin {
    match (heap_members > 0, other_members > 0) {
        (true, true) => Origin::Mixed,
        (true, false) => Origin::Heap,
        _ => Origin::Other,
    }
}

/// An owned copy's kind: plain (hold only), a buffer object's copy
/// (open-lock note per list) or the fed heap (feed check per list).
/// None of the three is skippable by version; they are counted apart
/// because the hold population is the residual target if K2 dies.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum OwnedKind {
    Plain,
    Bufobj,
    Fed,
}

/// The span against the copy's last fully eligible update.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SpanState {
    /// Same span as the last eligible update.
    Same,
    /// A different span.
    Changed,
    /// No eligible update is remembered (first sight, or the last
    /// update was ineligible and cleared the latch).
    Unknown,
}

/// What the shadow knows of one refresh before the real update runs.
/// Gathered by `Shadow::k2shadow_facts`; pure data so the
/// classification is testable without a copy.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Facts {
    pub owned: Option<OwnedKind>,
    pub unwatched: bool,
    pub exact: bool,
    /// Shader writes pending over the span (`pending` ranges).
    pub pending: bool,
    /// Final ranges touch the span.
    pub finals: bool,
    /// A pieces/taken/card copy: rules of their own, unproven here.
    pub pieces_taken: bool,
    /// An exact range for the same copy rides the same gathering.
    pub intervening: bool,
    /// Some page of the span was never copied whole (stamp 0).
    pub never: bool,
    pub span: SpanState,
    /// The standing journal asking covers the span, so dirtiness is
    /// known without asking the kernel. `None`: unproven, never clean.
    pub journal_dirty: Option<bool>,
}

/// One refresh's class, in precedence order (first match wins in
/// [`classify`]). Only `CleanWouldSkip` is a population a future
/// submission-side skip could take.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Class {
    OwnedPlain = 0,
    OwnedBufobj = 1,
    OwnedFed = 2,
    Unwatched = 3,
    Exact = 4,
    IneligPending = 5,
    IneligFinals = 6,
    IneligPiecesTaken = 7,
    IneligIntervening = 8,
    DirtyNever = 9,
    DirtySpan = 10,
    IneligNoJournal = 11,
    DirtyJournal = 12,
    CleanWouldSkip = 13,
}

const ORIGINS: usize = 3;
const CLASSES: usize = 14;
const SHARDS: usize = 8;
// Per origin extras: clean span bytes, clean update us, decide us,
// false-skip, false-dirty, hold bulk copies, hold new, hold dup,
// hold bulk us.
const EXTRA: usize = 9;
const E_CLEAN_SPAN: usize = 0;
const E_CLEAN_US: usize = 1;
const E_DECIDE_US: usize = 2;
const E_FALSE_SKIP: usize = 3;
const E_FALSE_DIRTY: usize = 4;
const E_HOLD_BULK: usize = 5;
const E_HOLD_NEW: usize = 6;
const E_HOLD_DUP: usize = 7;
const E_HOLD_US: usize = 8;

static COUNTS: [[AtomicU64; ORIGINS * CLASSES]; SHARDS] =
    [const { [const { AtomicU64::new(0) }; ORIGINS * CLASSES] }; SHARDS];
static EXTRAS: [[AtomicU64; ORIGINS * EXTRA]; SHARDS] =
    [const { [const { AtomicU64::new(0) }; ORIGINS * EXTRA] }; SHARDS];
static PASSES: AtomicU64 = AtomicU64::new(0);
static ALL_PASSES: AtomicU64 = AtomicU64::new(0);
static FALSE_SKIP_LOGGED: AtomicU64 = AtomicU64::new(0);

/// The class of one refresh. Conservative at every step: anything
/// unproven is ineligible or dirty, never clean. `CleanWouldSkip`
/// needs a non-owned, watched, plain refresh with no pending shader
/// writes, no finals, no pieces/taken/card shape, no exact range
/// riding along, every page copied whole before, the same span as
/// the last eligible update, and a standing journal asking that
/// covers the span and reports no page written after its stamp --
/// exactly the pages `copy_stale` would find stale, read from the
/// same journal and stamps it uses.
pub(crate) fn classify(f: &Facts) -> Class {
    if let Some(kind) = f.owned {
        return match kind {
            OwnedKind::Plain => Class::OwnedPlain,
            OwnedKind::Bufobj => Class::OwnedBufobj,
            OwnedKind::Fed => Class::OwnedFed,
        };
    }
    if f.unwatched {
        return Class::Unwatched;
    }
    if f.exact {
        return Class::Exact;
    }
    if f.pending {
        return Class::IneligPending;
    }
    if f.finals {
        return Class::IneligFinals;
    }
    if f.pieces_taken {
        return Class::IneligPiecesTaken;
    }
    if f.intervening {
        return Class::IneligIntervening;
    }
    if f.never {
        return Class::DirtyNever;
    }
    if f.span != SpanState::Same {
        return Class::DirtySpan;
    }
    match f.journal_dirty {
        None => Class::IneligNoJournal,
        Some(true) => Class::DirtyJournal,
        Some(false) => Class::CleanWouldSkip,
    }
}

/// The oracle, against the bytes the real update copied:
/// `(false_skip, false_dirty)`. A false skip is the proof failing --
/// classified clean, still copied. A false dirty is only lost
/// opportunity: classified dirty, copied nothing.
pub(crate) fn oracle(class: Class, copied: u64) -> (bool, bool) {
    let dirty = matches!(
        class,
        Class::DirtyNever | Class::DirtySpan | Class::DirtyJournal
    );
    (
        class == Class::CleanWouldSkip && copied > 0,
        dirty && copied == 0,
    )
}

fn add(at: &AtomicU64, v: u64) {
    if v != 0 {
        at.fetch_add(v, Ordering::Relaxed);
    }
}

/// One owned hold (`Shadow::owned_use`), by origin and kind; `first`
/// is the list's first hold of the copy (new) against a repeat (dup).
pub(crate) fn record_owned(origin: Origin, kind: OwnedKind, first: bool) {
    let class = match kind {
        OwnedKind::Plain => Class::OwnedPlain,
        OwnedKind::Bufobj => Class::OwnedBufobj,
        OwnedKind::Fed => Class::OwnedFed,
    };
    COUNTS[0][origin as usize * CLASSES + class as usize].fetch_add(1, Ordering::Relaxed);
    let extra = &EXTRAS[0][origin as usize * EXTRA..];
    add(&extra[E_HOLD_BULK], 1);
    add(&extra[if first { E_HOLD_NEW } else { E_HOLD_DUP }], 1);
}

/// The heap pass's bulk hold of plain owned copies (K1 emission):
/// `total` copies held under one lock, `first` of them new to the
/// list, in `us`. Counted as heap-origin plain owned, with the bulk
/// fields saying how the hold was paid for.
pub(crate) fn record_hold_bulk(total: u64, first: u64, us: u64) {
    let o = Origin::Heap as usize;
    add(&COUNTS[0][o * CLASSES + Class::OwnedPlain as usize], total);
    let extra = &EXTRAS[0][o * EXTRA..];
    add(&extra[E_HOLD_BULK], total);
    add(&extra[E_HOLD_NEW], first);
    add(&extra[E_HOLD_DUP], total.saturating_sub(first));
    add(&extra[E_HOLD_US], us);
}

/// One plain or exact update at submission, classified before it ran
/// and judged by the oracle after: `span_bytes` asked about,
/// `copied` bytes the real update copied, `update_us` its clock (the
/// one `Batch::update` already reads), `decide_us` the shadow's own
/// classification time. `shard` spreads wide-flush jobs. The clean
/// class's span and update time are the cost a skip would save --
/// measured here without skipping.
#[allow(clippy::too_many_arguments)]
pub(crate) fn record_update(
    shard: usize,
    origin: Origin,
    class: Class,
    span_bytes: u64,
    copied: u64,
    update_us: u64,
    decide_us: u64,
    shadow_id: u64,
    from: usize,
    to: usize,
) {
    let row = &COUNTS[shard % SHARDS];
    row[origin as usize * CLASSES + class as usize].fetch_add(1, Ordering::Relaxed);
    let extra = &EXTRAS[shard % SHARDS][origin as usize * EXTRA..];
    add(&extra[E_DECIDE_US], decide_us);
    if class == Class::CleanWouldSkip {
        add(&extra[E_CLEAN_SPAN], span_bytes);
        add(&extra[E_CLEAN_US], update_us);
    }
    let (false_skip, false_dirty) = oracle(class, copied);
    if false_dirty {
        extra[E_FALSE_DIRTY].fetch_add(1, Ordering::Relaxed);
    }
    if false_skip {
        extra[E_FALSE_SKIP].fetch_add(1, Ordering::Relaxed);
        // The first few, named: one case fails the proof and the
        // route log must say which copy and span it was.
        if FALSE_SKIP_LOGGED.fetch_add(1, Ordering::Relaxed) < 8 {
            tracing::warn!(
                shadow_id,
                from = format_args!("{from:#x}"),
                to = format_args!("{to:#x}"),
                copied,
                "heap_k2shadow: FALSE SKIP -- classified clean_would_skip, update still copied"
            );
        }
    }
}

/// One heap pass. Every [`WINDOW`] normal passes the three origin
/// lines are said and the window begins again. Submission counters
/// may skew by the submissions in flight; over 256 passes that is
/// noise, as with the heap probe.
pub(crate) fn record_pass(all: bool) {
    if all {
        ALL_PASSES.fetch_add(1, Ordering::Relaxed);
        return;
    }
    if PASSES.fetch_add(1, Ordering::Relaxed) + 1 >= WINDOW {
        report();
    }
}

fn take<const N: usize>(cells: &[AtomicU64; N]) -> [u64; N] {
    std::array::from_fn(|i| cells[i].swap(0, Ordering::Relaxed))
}

fn report() {
    let passes = PASSES.swap(0, Ordering::Relaxed).max(1);
    let all_passes = ALL_PASSES.swap(0, Ordering::Relaxed);
    let mut counts = [0u64; ORIGINS * CLASSES];
    let mut extras = [0u64; ORIGINS * EXTRA];
    for shard in 0..SHARDS {
        for (i, v) in take(&COUNTS[shard]).into_iter().enumerate() {
            counts[i] += v;
        }
        for (i, v) in take(&EXTRAS[shard]).into_iter().enumerate() {
            extras[i] += v;
        }
    }
    for origin in [Origin::Heap, Origin::Other, Origin::Mixed] {
        tracing::info!(
            "{}",
            format_line(origin, &counts, &extras, passes, all_passes)
        );
    }
}

fn avg(total: u64, n: u64) -> f64 {
    total as f64 / n.max(1) as f64
}

fn format_line(
    origin: Origin,
    counts: &[u64; ORIGINS * CLASSES],
    extras: &[u64; ORIGINS * EXTRA],
    passes: u64,
    all_passes: u64,
) -> String {
    let o = origin as usize;
    let c = |class: Class| counts[o * CLASSES + class as usize];
    let e = |field: usize| extras[o * EXTRA + field];
    let copies: u64 = (0..CLASSES).map(|i| counts[o * CLASSES + i]).sum();
    let name = match origin {
        Origin::Heap => "heap",
        Origin::Other => "other",
        Origin::Mixed => "mixed",
    };
    format!(
        "heap_k2shadow v1 window={} all_passes={} origin={} copies={:.1} \
         owned_plain={:.1} owned_bufobj={:.1} owned_fed={:.1} unwatched={:.1} exact={:.1} \
         inelig_pending={:.1} inelig_finals={:.1} inelig_pieces_taken={:.1} \
         inelig_intervening={:.1} dirty_never={:.1} dirty_span={:.1} \
         inelig_nojournal={:.1} dirty_journal={:.1} clean_would_skip={:.1} \
         false_skip={} false_dirty={:.1} clean_span_mb={:.2} clean_update_us={:.1} \
         decide_us={:.1} hold_bulk={:.1} hold_new={:.1} hold_dup={:.1} hold_us={:.1}",
        passes,
        all_passes,
        name,
        avg(copies, passes),
        avg(c(Class::OwnedPlain), passes),
        avg(c(Class::OwnedBufobj), passes),
        avg(c(Class::OwnedFed), passes),
        avg(c(Class::Unwatched), passes),
        avg(c(Class::Exact), passes),
        avg(c(Class::IneligPending), passes),
        avg(c(Class::IneligFinals), passes),
        avg(c(Class::IneligPiecesTaken), passes),
        avg(c(Class::IneligIntervening), passes),
        avg(c(Class::DirtyNever), passes),
        avg(c(Class::DirtySpan), passes),
        avg(c(Class::IneligNoJournal), passes),
        avg(c(Class::DirtyJournal), passes),
        avg(c(Class::CleanWouldSkip), passes),
        e(E_FALSE_SKIP),
        avg(e(E_FALSE_DIRTY), passes),
        avg(e(E_CLEAN_SPAN), passes) / 1_048_576.0,
        avg(e(E_CLEAN_US), passes),
        avg(e(E_DECIDE_US), passes),
        avg(e(E_HOLD_BULK), passes),
        avg(e(E_HOLD_NEW), passes),
        avg(e(E_HOLD_DUP), passes),
        avg(e(E_HOLD_US), passes),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one clean shape; each test spoils one fact at a time.
    fn clean() -> Facts {
        Facts {
            owned: None,
            unwatched: false,
            exact: false,
            pending: false,
            finals: false,
            pieces_taken: false,
            intervening: false,
            never: false,
            span: SpanState::Same,
            journal_dirty: Some(false),
        }
    }

    #[test]
    fn only_the_fully_proven_shape_is_clean() {
        assert_eq!(classify(&clean()), Class::CleanWouldSkip);
        let cases: [(Facts, Class); 13] = [
            (
                Facts {
                    owned: Some(OwnedKind::Plain),
                    ..clean()
                },
                Class::OwnedPlain,
            ),
            (
                Facts {
                    owned: Some(OwnedKind::Bufobj),
                    ..clean()
                },
                Class::OwnedBufobj,
            ),
            (
                Facts {
                    owned: Some(OwnedKind::Fed),
                    ..clean()
                },
                Class::OwnedFed,
            ),
            (
                Facts {
                    unwatched: true,
                    ..clean()
                },
                Class::Unwatched,
            ),
            (
                Facts {
                    exact: true,
                    ..clean()
                },
                Class::Exact,
            ),
            (
                Facts {
                    pending: true,
                    ..clean()
                },
                Class::IneligPending,
            ),
            (
                Facts {
                    finals: true,
                    ..clean()
                },
                Class::IneligFinals,
            ),
            (
                Facts {
                    pieces_taken: true,
                    ..clean()
                },
                Class::IneligPiecesTaken,
            ),
            (
                Facts {
                    intervening: true,
                    ..clean()
                },
                Class::IneligIntervening,
            ),
            (
                Facts {
                    never: true,
                    ..clean()
                },
                Class::DirtyNever,
            ),
            (
                Facts {
                    span: SpanState::Changed,
                    ..clean()
                },
                Class::DirtySpan,
            ),
            (
                Facts {
                    journal_dirty: None,
                    ..clean()
                },
                Class::IneligNoJournal,
            ),
            (
                Facts {
                    journal_dirty: Some(true),
                    ..clean()
                },
                Class::DirtyJournal,
            ),
        ];
        for (facts, want) in cases {
            assert_eq!(classify(&facts), want, "{facts:?}");
        }
        // Unknown span (first sight / latch cleared) is dirty, and
        // precedence holds: owned beats everything, never beats a
        // clean journal, pending beats dirty.
        assert_eq!(
            classify(&Facts {
                span: SpanState::Unknown,
                ..clean()
            }),
            Class::DirtySpan
        );
        assert_eq!(
            classify(&Facts {
                owned: Some(OwnedKind::Plain),
                pending: true,
                never: true,
                ..clean()
            }),
            Class::OwnedPlain
        );
        assert_eq!(
            classify(&Facts {
                pending: true,
                never: true,
                ..clean()
            }),
            Class::IneligPending
        );
    }

    #[test]
    fn oracle_names_false_skip_and_false_dirty() {
        assert_eq!(oracle(Class::CleanWouldSkip, 4096), (true, false));
        assert_eq!(oracle(Class::CleanWouldSkip, 0), (false, false));
        assert_eq!(oracle(Class::DirtyJournal, 0), (false, true));
        assert_eq!(oracle(Class::DirtyNever, 0), (false, true));
        assert_eq!(oracle(Class::DirtySpan, 8192), (false, false));
        // Ineligible and owned classes are neither: the oracle only
        // judges the classes a skip decision would have used.
        assert_eq!(oracle(Class::IneligPending, 0), (false, false));
        assert_eq!(oracle(Class::OwnedPlain, 0), (false, false));
        assert_eq!(oracle(Class::Unwatched, 65536), (false, false));
    }

    #[test]
    fn origin_separates_heap_other_and_mixed() {
        assert_eq!(origin(3, 0), Origin::Heap);
        assert_eq!(origin(0, 2), Origin::Other);
        assert_eq!(origin(1, 1), Origin::Mixed);
        assert_eq!(origin(0, 0), Origin::Other);
    }

    #[test]
    fn line_is_key_value_with_integer_false_skip() {
        let mut counts = [0u64; ORIGINS * CLASSES];
        let mut extras = [0u64; ORIGINS * EXTRA];
        // Heap origin over 256 passes: the probe's scene, owned only.
        counts[Class::OwnedPlain as usize] = 256 * 6120;
        extras[E_HOLD_BULK] = 256 * 6120;
        extras[E_HOLD_NEW] = 256 * 6120;
        let line = format_line(Origin::Heap, &counts, &extras, 256, 0);
        assert!(
            line.starts_with("heap_k2shadow v1 window=256 all_passes=0 origin=heap "),
            "{line}"
        );
        assert!(line.contains("copies=6120.0"), "{line}");
        assert!(line.contains("owned_plain=6120.0"), "{line}");
        assert!(line.contains("clean_would_skip=0.0"), "{line}");
        assert!(line.contains("false_skip=0 "), "{line}");
        assert!(line.contains("hold_new=6120.0"), "{line}");
        assert!(line.contains("hold_dup=0.0"), "{line}");
        // One false skip in the window stays "1", never 0.0.
        extras[E_FALSE_SKIP] = 1;
        let line = format_line(Origin::Heap, &counts, &extras, 256, 0);
        assert!(line.contains("false_skip=1 "), "{line}");
    }
}
