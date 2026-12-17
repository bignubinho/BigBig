//! V4.24 dropped-draw reason census
//! (`CLANCY_DROPPED_REASON_STATS=1`, opt-in, runtime-only):
//! why draws/dispatches that were recorded did not run on
//! the host, by reason and by pipeline signature, one
//! `dropped reason v1` line a minute. Counting only: no
//! draw is saved or dropped differently here.
//!
//! Before this, the reason by signature existed only behind
//! the `diagnostics` feature (`pipeline::missing`), so the
//! shipped build logged 38-43 dropped a frame downtown with
//! no cause. The reasons are the real states of the code:
//! skipped on purpose, the console structure builder, still
//! being made, refused, a shader that does not translate,
//! no pipeline set, wrong kind, bind/input/rectangle
//! failure, and `unknown` for anything unmapped -- the
//! counts always reconcile with the dropped total.
//!
//! Cost while on: two relaxed atomics and one short table
//! walk per dropped draw (tens a frame), the signature
//! label built only when a table entry is first inserted.
//! The table is capped; overflow and the tail past the top
//! signatures are counted as `other`, never dropped from
//! the count.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;

/// Why a recorded draw/dispatch did not run. The order is
/// the line's field order; `Unknown` is mandatory so the
/// reasons always sum to the total.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Reason {
    Skipped = 0,
    Builder = 1,
    BeingMade = 2,
    Refused = 3,
    Untranslated = 4,
    NoPipeline = 5,
    KindMismatch = 6,
    BindFailed = 7,
    InputFailed = 8,
    Rectangles = 9,
    Unknown = 10,
}

pub(crate) const REASONS: usize = 11;
const NAMES: [&str; REASONS] = [
    "skipped",
    "builder",
    "being_made",
    "refused",
    "untranslated",
    "no_pipeline",
    "kind_mismatch",
    "bind_failed",
    "input_failed",
    "rectangles",
    "unknown",
];

/// Signature entries kept; past this, `other` counts them.
const TABLE_CAP: usize = 64;
/// Signatures named in the line; the rest join `other`.
const TOP: usize = 8;

static COUNTS: [AtomicU64; REASONS] = [const { AtomicU64::new(0) }; REASONS];
static TOTAL: AtomicU64 = AtomicU64::new(0);
static OTHER: AtomicU64 = AtomicU64::new(0);

struct Entry {
    reason: usize,
    pipeline: usize,
    label: String,
    count: u64,
}

static TABLE: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

pub(crate) fn on() -> bool {
    crate::perf_flags::dropped_reason_stats()
}

/// One dropped draw/dispatch of `pipeline` for `reason`.
/// `label` is only called when the signature is new to the
/// table, so the hot path builds no string.
pub(crate) fn note(reason: Reason, pipeline: usize, label: impl FnOnce() -> String) {
    if !on() {
        return;
    }
    COUNTS[reason as usize].fetch_add(1, Relaxed);
    TOTAL.fetch_add(1, Relaxed);
    let mut table = TABLE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = table
        .iter_mut()
        .find(|e| e.reason == reason as usize && e.pipeline == pipeline)
    {
        entry.count += 1;
    } else if table.len() < TABLE_CAP {
        table.push(Entry { reason: reason as usize, pipeline, label: label(), count: 1 });
    } else {
        OTHER.fetch_add(1, Relaxed);
    }
}

/// The minute line, pure: reasons, the reconciliation
/// against `total`, the top signatures and `other`
/// (table overflow plus the tail past the top).
pub(crate) fn format_line(
    counts: [u64; REASONS],
    total: u64,
    mut entries: Vec<(usize, String, u64)>,
    overflow: u64,
) -> String {
    entries.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.1.cmp(&b.1)));
    let tail: u64 = entries.iter().skip(TOP).map(|e| e.2).sum();
    let top: Vec<String> = entries
        .iter()
        .take(TOP)
        .map(|(reason, label, count)| format!("{}:{label}={count}", NAMES[*reason]))
        .collect();
    let named: Vec<String> = NAMES
        .iter()
        .zip(counts.iter())
        .map(|(name, count)| format!("{name}={count}"))
        .collect();
    format!(
        "dropped reason v1 (CLANCY_DROPPED_REASON_STATS) total={total} {} diff={} other={} top=[{}]",
        named.join(" "),
        total as i64 - counts.iter().sum::<u64>() as i64,
        overflow + tail,
        top.join(";")
    )
}

/// Takes the minute's counts and formats the line.
pub(crate) fn take_line() -> String {
    let counts: [u64; REASONS] =
        std::array::from_fn(|i| COUNTS[i].swap(0, Relaxed));
    let total = TOTAL.swap(0, Relaxed);
    let overflow = OTHER.swap(0, Relaxed);
    let entries = {
        let mut table = TABLE.lock().unwrap_or_else(|e| e.into_inner());
        std::mem::take(&mut *table)
            .into_iter()
            .map(|e| (e.reason, e.label, e.count))
            .collect()
    };
    format_line(counts, total, entries, overflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_reconciles_and_caps_the_top() {
        let mut counts = [0u64; REASONS];
        counts[Reason::Builder as usize] = 40;
        counts[Reason::Unknown as usize] = 3;
        let entries: Vec<(usize, String, u64)> = (0..12)
            .map(|i| (Reason::Builder as usize, format!("sig{i}"), 12 - i as u64))
            .collect();
        let line = format_line(counts, 43, entries, 5);
        assert!(line.starts_with("dropped reason v1 (CLANCY_DROPPED_REASON_STATS) total=43 "), "{line}");
        assert!(line.contains("builder=40"), "{line}");
        assert!(line.contains("unknown=3"), "{line}");
        assert!(line.contains("diff=0"), "{line}");
        // Overflow 5 plus the tail past the top 8 (4+3+2+1).
        assert!(line.contains("other=15"), "{line}");
        assert!(line.contains("builder:sig0=12"), "{line}");
        assert!(!line.contains("sig8"), "{line}");
    }

    #[test]
    fn unknown_is_always_named_even_at_zero() {
        let line = format_line([0; REASONS], 0, Vec::new(), 0);
        assert!(line.contains("unknown=0"), "{line}");
        assert!(line.contains("diff=0"), "{line}");
        assert!(line.contains("other=0"), "{line}");
    }
}
