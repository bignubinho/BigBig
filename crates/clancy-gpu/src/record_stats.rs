//! Relate write-watch calls and copy input to the existing copy queue report.
//! Ported from the LarpCity parent (`record_stats`), adapted: only active
//! with `CLANCY_RECORD_STATS=1` or `CLANCY_CARD_TIMES`. Counters sample
//! concurrent work, so a batch can start in one window and reach the queue
//! in the next.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub(crate) fn enabled() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("CLANCY_RECORD_STATS").is_ok_and(|v| {
            matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on")
        })
    }) || crate::cardzones::times()
}

#[derive(Default)]
struct Counts {
    watches: AtomicU64,
    requested: AtomicU64,
}

static COUNTS: Counts = Counts {
    watches: AtomicU64::new(0),
    requested: AtomicU64::new(0),
};

pub(crate) fn watch() {
    if enabled() {
        COUNTS.watches.fetch_add(1, Relaxed);
    }
}

pub(crate) fn requested(count: usize) {
    if enabled() {
        COUNTS.requested.fetch_add(count as u64, Relaxed);
    }
}

impl Counts {
    fn take(&self, classes: &[u64]) -> [u64; 4] {
        let mut commands = 0;
        let mut bytes = 0;
        for pair in classes.chunks_exact(2) {
            commands += pair[0];
            bytes += pair[1];
        }
        [
            self.watches.swap(0, Relaxed),
            self.requested.swap(0, Relaxed),
            commands,
            bytes,
        ]
    }
}

pub(crate) fn report(frames: f64, classes: &[u64]) {
    if !enabled() {
        return;
    }
    let [watch_calls, requested_copies, copy_commands, copied_bytes] = COUNTS.take(classes);
    tracing::info!(
        frames,
        watch_calls,
        requested_copies,
        copy_commands,
        copied_bytes,
        "record stats: copy queue window totals (CLANCY_RECORD_STATS)"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_count_all_classes_and_reset_only_the_window() {
        let counts = Counts::default();
        counts.watches.fetch_add(2, Relaxed);
        counts.requested.fetch_add(12, Relaxed);
        assert_eq!(counts.take(&[2, 80, 0, 0, 3, 120, 1, 44]), [2, 12, 6, 244]);
        assert_eq!(counts.take(&[0, 0]), [0; 4]);
        assert_eq!(counts.take(&[1, 64]), [0, 0, 1, 64]);
    }
}