//! V4.22 route index (`CLANCY_ROUTE_INDEX=1`, opt-in,
//! runtime-only) and route protection (`CLANCY_ROUTE_WARM=1`,
//! opt-in, ships OFF on Diego's install until the counter shows
//! the route fits): a local list of the kept-texture names the
//! player's route actually reuses, remembered between sessions.
//!
//! Only our own metadata is kept: the stable kept name
//! (path hash, index, first level -- never a file name, never a
//! byte of a texture), how many sessions saw it kept, hits and
//! bytes. The file lives under `CLANCY_CACHE_DIR/route/`, named
//! by the hash of the save container when the launch names one
//! (`CLANCY_ROUTE_SAVE_HASH`, a hash only, never the name or a
//! blob), else `global`. Nothing here reads game content, and
//! no texture is ever requested that the title did not ask for:
//! warm is protection order inside the kept store, not prefetch.
//!
//! Index on, warm off: texture behaviour is identical; the
//! index only records and counts (`route index v1`, once a
//! minute: entries, route MB present in kept, kept hits that
//! were route vs not, discards). Warm on: a route name enters
//! the protected kept segment at release, up to half the kept
//! limit in route-protected bytes; past that budget the plain
//! rule stands, and pressure drops protected entries by the
//! existing segment rule -- route is a preference, never a pin.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

pub(crate) fn index_on() -> bool {
    crate::perf_flags::route_index()
}

pub(crate) fn warm_on() -> bool {
    crate::perf_flags::route_warm()
}

/// V4.25 (`CLANCY_ROUTE_LRU_SAMPLED`): sampled eviction
/// and real recency, below. Off is the old path.
fn sampled_on() -> bool {
    crate::perf_flags::route_lru_sampled()
}

/// Entries sampled per eviction with the cell on: the
/// least recently used of the sample goes, instead of a
/// full 8,192-entry scan under the route and mips mutexes
/// (16,262 evictions in ~64 s of the V4.24 session).
const EVICT_SAMPLE: usize = 32;

/// The key to evict from `entries`, sampled: the least
/// recently used among `EVICT_SAMPLE` entries starting at
/// `cursor` (wrapping), which then advances past the
/// sample so the next eviction looks elsewhere. Pure, so
/// the bound is testable: at most `EVICT_SAMPLE`
/// comparisons however full the index is.
fn sampled_victim(
    entries: &HashMap<(u32, u32, u32), Entry>,
    cursor: &mut usize,
) -> Option<(u32, u32, u32)> {
    if entries.is_empty() {
        return None;
    }
    let start = *cursor % entries.len();
    let victim = entries
        .iter()
        .cycle()
        .skip(start)
        .take(EVICT_SAMPLE.min(entries.len()))
        .min_by_key(|(_, e)| e.last)
        .map(|(&k, _)| k);
    *cursor = start + EVICT_SAMPLE;
    victim
}

/// Most names remembered; past it the least recently used go.
const MOST_ENTRIES: usize = 8192;
/// Most bytes the index file may hold (a line is ~48 bytes, so
/// the entry cap binds first; this is the hard stop).
const MOST_FILE_BYTES: usize = 1 << 20;

#[derive(Clone, Copy)]
struct Entry {
    sessions: u32,
    hits: u64,
    bytes: u64,
    last: u64,
}

struct Index {
    entries: HashMap<(u32, u32, u32), Entry>,
    /// Where the next sampled eviction starts (V4.25).
    evict_cursor: usize,
    /// Names loaded from disk: the route as the last sessions
    /// left it. Hits and protection judge against this set, so
    /// a name first seen this session is not route yet.
    loaded: std::collections::HashSet<(u32, u32, u32)>,
    tick: u64,
    dirty: bool,
    discards: u64,
    path: Option<std::path::PathBuf>,
}

static INDEX: OnceLock<Mutex<Index>> = OnceLock::new();
static HITS_ROUTE: AtomicU64 = AtomicU64::new(0);
static HITS_OTHER: AtomicU64 = AtomicU64::new(0);
static ROUTE_KEPT_BYTES: AtomicU64 = AtomicU64::new(0);
static SECONDS: AtomicU64 = AtomicU64::new(0);

fn index_path() -> Option<std::path::PathBuf> {
    let dir = std::env::var_os("CLANCY_CACHE_DIR")?;
    let save = std::env::var("CLANCY_ROUTE_SAVE_HASH").unwrap_or_default();
    let save: String = save.chars().filter(|c| c.is_ascii_alphanumeric()).take(32).collect();
    let name = if save.is_empty() { "global".to_owned() } else { format!("save-{save}") };
    Some(std::path::Path::new(&dir).join("route").join(format!("route-{name}.txt")))
}

/// One index line: `path index first sessions hits bytes`.
/// Anything else is a discard, never an error.
fn parse_line(line: &str) -> Option<((u32, u32, u32), Entry)> {
    let mut f = line.split_whitespace();
    let path = u32::from_str_radix(f.next()?, 16).ok()?;
    let index: u32 = f.next()?.parse().ok()?;
    let first: u32 = f.next()?.parse().ok()?;
    let sessions: u32 = f.next()?.parse().ok()?;
    let hits: u64 = f.next()?.parse().ok()?;
    let bytes: u64 = f.next()?.parse().ok()?;
    Some(((path, index, first), Entry { sessions, hits, bytes, last: 0 }))
}

fn render(entries: &HashMap<(u32, u32, u32), Entry>) -> String {
    let mut rows: Vec<_> = entries.iter().collect();
    if sampled_on() {
        // Oldest first, so a reload can restore recency
        // from line order (V4.25); the line format is the
        // same, only the order changes.
        rows.sort_by_key(|(k, e)| (e.last, **k));
    } else {
        rows.sort_by_key(|(k, _)| **k);
    }
    let mut out = String::from("# bigbig route index v1: path index first sessions hits bytes\n");
    for ((path, index, first), e) in rows {
        out.push_str(&format!("{path:08x} {index} {first} {} {} {}\n", e.sessions, e.hits, e.bytes));
    }
    out
}

/// The index, loaded once. A missing/corrupt/oversized file is
/// an empty index plus counted discards, never a failure.
fn index() -> &'static Mutex<Index> {
    INDEX.get_or_init(|| {
        let path = index_path();
        let mut entries = HashMap::new();
        let mut discards = 0u64;
        if let Some(p) = &path
            && let Ok(text) = std::fs::read_to_string(p)
        {
            if text.len() > MOST_FILE_BYTES {
                discards += 1;
            } else {
                // V4.25: with the cell on, line order is
                // recency (render writes oldest first), so
                // loaded entries keep distinct `last` values
                // instead of all tying at 0 and evicting
                // arbitrarily. Off keeps the old tie.
                let mut loaded_tick = 0u64;
                for line in text.lines() {
                    let line = line.trim();
                    if line.is_empty() || line.starts_with('#') {
                        continue;
                    }
                    match parse_line(line) {
                        Some((k, mut e)) if entries.len() < MOST_ENTRIES => {
                            e.sessions = e.sessions.saturating_add(1);
                            if sampled_on() {
                                loaded_tick += 1;
                                e.last = loaded_tick;
                            }
                            entries.insert(k, e);
                        }
                        _ => discards += 1,
                    }
                }
            }
        }
        let loaded = entries.keys().copied().collect();
        let tick = entries.values().map(|e| e.last).max().unwrap_or(0);
        Mutex::new(Index { entries, evict_cursor: 0, loaded, tick, dirty: false, discards, path })
    })
}

/// Whether `name` was in the loaded route (protection and hit
/// judging). False with the index off, so warm alone does
/// nothing without the index that feeds it.
pub(crate) fn is_route(name: (u32, u32, u32)) -> bool {
    index_on() && index().lock().map(|i| i.loaded.contains(&name)).unwrap_or(false)
}

/// A texture was kept at release: remember the name and bytes.
pub(crate) fn note_kept(name: (u32, u32, u32), bytes: u64) {
    if !index_on() {
        return;
    }
    if let Ok(mut i) = index().lock() {
        i.tick += 1;
        let tick = i.tick;
        if i.loaded.contains(&name) {
            ROUTE_KEPT_BYTES.fetch_add(bytes, Relaxed);
        }
        match i.entries.get_mut(&name) {
            Some(e) => {
                e.bytes = bytes;
                e.last = tick;
            }
            None => {
                if i.entries.len() >= MOST_ENTRIES {
                    // Least recently used goes, counted. With
                    // the V4.25 cell on, the least recent of a
                    // rotating sample goes instead of scanning
                    // all 8,192 under both mutexes; which entry
                    // leaves is the only change, and with
                    // route_warm off nothing visual follows it.
                    let old = if sampled_on() {
                        let mut cursor = i.evict_cursor;
                        let victim = sampled_victim(&i.entries, &mut cursor);
                        i.evict_cursor = cursor;
                        victim
                    } else {
                        i.entries.iter().min_by_key(|(_, e)| e.last).map(|(&k, _)| k)
                    };
                    if let Some(old) = old {
                        i.entries.remove(&old);
                        i.discards += 1;
                    }
                }
                i.entries.insert(name, Entry { sessions: 1, hits: 0, bytes, last: tick });
            }
        }
        i.dirty = true;
    }
}

/// A kept texture was found again (a hit), or left kept without
/// one (`kept_bytes_delta` signed by the caller through
/// [`note_left_kept`]).
pub(crate) fn note_hit(name: (u32, u32, u32), bytes: u64) {
    if !index_on() {
        return;
    }
    let route = is_route(name);
    if route {
        HITS_ROUTE.fetch_add(1, Relaxed);
        let _ = ROUTE_KEPT_BYTES.try_update(Relaxed, Relaxed, |v| Some(v.saturating_sub(bytes)));
    } else {
        HITS_OTHER.fetch_add(1, Relaxed);
    }
    if let Ok(mut i) = index().lock() {
        // V4.25: a hit is use, so it refreshes recency
        // (the old index never did: "LRU" in name only).
        let tick = if sampled_on() {
            i.tick += 1;
            Some(i.tick)
        } else {
            None
        };
        if let Some(e) = i.entries.get_mut(&name) {
            e.hits += 1;
            if let Some(tick) = tick {
                e.last = tick;
            }
            i.dirty = true;
        }
    }
}

/// A kept texture left the store without a hit (dropped or
/// superseded): the route-in-kept gauge follows.
pub(crate) fn note_left_kept(name: (u32, u32, u32), bytes: u64) {
    if index_on() && is_route(name) {
        let _ = ROUTE_KEPT_BYTES.try_update(Relaxed, Relaxed, |v| Some(v.saturating_sub(bytes)));
    }
}

/// Whether a route name may enter the protected segment now:
/// warm on, route name, and route-protected bytes plus this
/// texture within half the kept limit. Pure budget rule.
pub(crate) fn protection_fits(route_protected_bytes: u64, bytes: u64, limit: u64) -> bool {
    limit > 0 && route_protected_bytes.saturating_add(bytes) <= limit / 2
}

/// Write the index atomically (tmp + rename) where it changed.
/// Called on the minute cadence, never per texture.
fn save() {
    let Ok(mut i) = index().lock() else { return };
    if !i.dirty {
        return;
    }
    let Some(path) = i.path.clone() else { return };
    let text = render(&i.entries);
    if text.len() > MOST_FILE_BYTES {
        i.discards += 1;
        return;
    }
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = path.with_extension("tmp");
    if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, &path).is_ok() {
        i.dirty = false;
    }
}

/// Once a second from the frame report: every minute, save and
/// say the `route index v1` line. Nothing with the index off.
pub(crate) fn second() {
    if !index_on() {
        return;
    }
    if SECONDS.fetch_add(1, Relaxed) + 1 < 60 {
        return;
    }
    SECONDS.store(0, Relaxed);
    save();
    let (entries, discards) = index()
        .lock()
        .map(|i| (i.entries.len(), i.discards))
        .unwrap_or((0, 0));
    tracing::info!(
        "route index v1 (CLANCY_ROUTE_INDEX) entries={} route_kept_mb={:.1} \
         hits_route={} hits_other={} discards={} warm={}",
        entries,
        ROUTE_KEPT_BYTES.load(Relaxed) as f64 / 1_048_576.0,
        HITS_ROUTE.swap(0, Relaxed),
        HITS_OTHER.swap(0, Relaxed),
        discards,
        warm_on(),
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_round_trips_and_garbage_is_a_discard() {
        let mut entries = HashMap::new();
        entries.insert((0xdead_beef, 3, 1), Entry { sessions: 2, hits: 7, bytes: 4096, last: 0 });
        let text = render(&entries);
        let line = text.lines().nth(1).unwrap();
        let (k, e) = parse_line(line).unwrap();
        assert_eq!(k, (0xdead_beef, 3, 1));
        assert_eq!((e.sessions, e.hits, e.bytes), (2, 7, 4096));
        assert!(parse_line("not a line").is_none());
        assert!(parse_line("zzzz 1 2 3 4 5").is_none());
        // No file name, no asset bytes: hashes and counts only.
        assert!(!text.contains(".dds") && !text.contains('\\'));
    }

    #[test]
    fn sampled_eviction_takes_the_oldest_of_the_sample_and_rotates() {
        let mut entries = HashMap::new();
        for n in 0..100u32 {
            entries.insert(
                (n, 0, 0),
                Entry { sessions: 1, hits: 0, bytes: 1, last: u64::from(100 - n) },
            );
        }
        // Hash order is arbitrary, so judge the rule, not
        // the key: the victim is the oldest of the first
        // EVICT_SAMPLE in iteration order, and the cursor
        // advances past the sample.
        let expect = entries
            .iter()
            .take(EVICT_SAMPLE)
            .min_by_key(|(_, e)| e.last)
            .map(|(&k, _)| k);
        let mut cursor = 0usize;
        assert_eq!(sampled_victim(&entries, &mut cursor), expect);
        assert_eq!(cursor, EVICT_SAMPLE);
        // A fresh hit (large `last`) is never the sample's
        // oldest while any older entry is sampled.
        let victim = sampled_victim(&entries, &mut cursor).unwrap();
        assert!(entries[&victim].last < 100);
        // Empty and tiny indexes stay exact.
        let mut cursor = 7usize;
        assert_eq!(sampled_victim(&HashMap::new(), &mut cursor), None);
        let mut one = HashMap::new();
        one.insert((9, 9, 9), Entry { sessions: 1, hits: 0, bytes: 1, last: 5 });
        assert_eq!(sampled_victim(&one, &mut cursor), Some((9, 9, 9)));
    }

    #[test]
    fn protection_budget_is_half_the_limit() {
        assert!(protection_fits(0, 512, 2048));
        assert!(protection_fits(512, 512, 2048));
        assert!(!protection_fits(513, 512, 2048));
        assert!(!protection_fits(0, 1, 0));
    }
}
