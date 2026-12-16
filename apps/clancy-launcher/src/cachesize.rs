//! The shader caches' sizes on the Support page, measured on a thread of their own (tens of
//! thousands of files): BIGBIG's cache folder, the part of it no run uses any more, and the
//! graphics driver's own shader caches. Ported from Clancy 1.8.6 (`e358df3`, ka1qux), with
//! the removal paths revalidated here before anything is deleted.
//!
//! Compiled pipelines are kept per card and driver (`cache\pipelines\blobs-windows-v1-<card>-
//! <driver>-<mode>`, `clancy_gpu` `pipeline::blobs`): after a driver update the old driver's
//! folder is never read again, and a few of them pile up gigabytes. The folder written last is
//! the one in use; the others are what "old versions" counts and removes.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The driver's shader caches, by vendor folder and cache folder under `%LOCALAPPDATA%`.
const DRIVER_CACHES: [(&str, [&str; 2]); 3] = [
    ("AMD DxcCache", ["AMD", "DxcCache"]),
    ("AMD DxCache", ["AMD", "DxCache"]),
    ("NVIDIA DXCache", ["NVIDIA", "DXCache"]),
];

/// What [`measure`] found.
#[derive(Clone, Debug, Default)]
pub struct Sizes {
    /// The whole cache folder, in MiB.
    pub total_mb: u64,
    /// The pipeline folders of other drivers or cards, and their MiB together.
    pub old: Vec<PathBuf>,
    pub old_mb: u64,
    /// The driver's shader caches found: name, folder, MiB.
    pub drivers: Vec<(&'static str, PathBuf, u64)>,
}

fn bytes(dir: &Path) -> u64 {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .map(|e| match e.file_type() {
            // A link is never followed: its target is not this cache's to count (or delete).
            Ok(t) if t.is_dir() && !t.is_symlink() => bytes(&e.path()),
            Ok(_) => e.metadata().map_or(0, |m| m.len()),
            Err(_) => 0,
        })
        .sum()
}

fn mb(b: u64) -> u64 {
    (b + (1 << 19)) >> 20
}

/// The pipeline folders of `cache` other than the one written last (by each folder's own time,
/// which moves when a file is added to it). Links are not pipeline folders here.
pub fn old_blob_dirs(cache: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(cache.join("pipelines")) else { return Vec::new() };
    let mut dirs: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_dir() && !t.is_symlink())
                && e.file_name().to_string_lossy().starts_with("blobs")
        })
        .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH), e.path()))
        .collect();
    dirs.sort();
    dirs.pop();
    dirs.into_iter().map(|(_, p)| p).collect()
}

/// The driver's shader caches under `%LOCALAPPDATA%` that are there.
pub fn driver_caches() -> Vec<(&'static str, PathBuf)> {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else { return Vec::new() };
    driver_caches_in(&local)
}

fn driver_caches_in(local: &Path) -> Vec<(&'static str, PathBuf)> {
    DRIVER_CACHES
        .into_iter()
        .map(|(name, [a, b])| (name, local.join(a).join(b)))
        .filter(|(_, p)| {
            std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
        })
        .collect()
}

/// The sizes of the cache folder `cache` and of the driver's caches.
pub fn measure(cache: &Path) -> Sizes {
    measure_with(cache, driver_caches())
}

fn measure_with(cache: &Path, drivers: Vec<(&'static str, PathBuf)>) -> Sizes {
    let old = old_blob_dirs(cache);
    let old_mb = mb(old.iter().map(|d| bytes(d)).sum());
    let drivers = drivers.into_iter().map(|(name, dir)| {
        let size = mb(bytes(&dir));
        (name, dir, size)
    });
    Sizes { total_mb: mb(bytes(cache)), old, old_mb, drivers: drivers.collect() }
}

/// Removes the old pipeline folders `dirs` of `cache`; how many stayed (refused or in use).
///
/// Nothing is trusted from the measurement: at removal time each folder must still be an old
/// `blobs*` folder directly under `cache\pipelines` (canonical paths, no link), and still not
/// the one written last -- so a folder that became current, or any path outside the cache,
/// is refused rather than deleted.
pub fn remove_old(cache: &Path, dirs: &[PathBuf]) -> usize {
    let Ok(pipelines) = std::fs::canonicalize(cache.join("pipelines")) else { return dirs.len() };
    let still_old: Vec<PathBuf> = old_blob_dirs(cache)
        .iter()
        .filter_map(|d| std::fs::canonicalize(d).ok())
        .collect();
    dirs.iter()
        .filter(|d| {
            let ok = d.file_name().is_some_and(|n| n.to_string_lossy().starts_with("blobs"))
                && std::fs::symlink_metadata(d).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
                && std::fs::canonicalize(d).is_ok_and(|c| {
                    c.parent() == Some(pipelines.as_path()) && still_old.contains(&c)
                });
            !ok || std::fs::remove_dir_all(d).is_err()
        })
        .count()
}

/// Empties the driver's shader caches `dirs`, keeping what is in use; how many folders were
/// refused or had entries that stayed. Only the known AMD/NVIDIA folders directly under
/// `%LOCALAPPDATA%` (canonical paths, no link) are ever emptied.
pub fn clear_driver(dirs: &[PathBuf]) -> usize {
    let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) else { return dirs.len() };
    clear_driver_in(&local, dirs)
}

fn clear_driver_in(local: &Path, dirs: &[PathBuf]) -> usize {
    let known: Vec<PathBuf> = DRIVER_CACHES
        .into_iter()
        .filter_map(|(_, [a, b])| std::fs::canonicalize(local.join(a).join(b)).ok())
        .collect();
    dirs.iter()
        .filter(|d| {
            let ok = std::fs::symlink_metadata(d).is_ok_and(|m| m.is_dir() && !m.file_type().is_symlink())
                && std::fs::canonicalize(d).is_ok_and(|c| known.contains(&c));
            !ok || empty(d) > 0
        })
        .count()
}

/// Empties `dir`, keeping what is in use; how many entries stayed. A link inside is removed
/// as a link, never followed into its target.
fn empty(dir: &Path) -> usize {
    let Ok(entries) = std::fs::read_dir(dir) else { return 0 };
    entries
        .flatten()
        .filter(|e| {
            let p = e.path();
            let kind = e.file_type().ok();
            if kind.is_some_and(|t| t.is_dir() && !t.is_symlink()) {
                std::fs::remove_dir_all(&p).is_err()
            } else if kind.is_some_and(|t| t.is_symlink()) {
                // A junction: `remove_dir` takes the link itself.
                std::fs::remove_dir(&p).or_else(|_| std::fs::remove_file(&p)).is_err()
            } else {
                std::fs::remove_file(&p).is_err()
            }
        })
        .count()
}

/// MiB as gigabytes with one decimal, in the text's own decimal mark (`,` or `.`).
pub fn gb(mb: u64, comma: bool) -> String {
    let s = format!("{:.1}", mb as f64 / 1024.0);
    if comma { s.replace('.', ",") } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pipeline_folder_written_last_is_kept_and_the_others_are_old() {
        // A fake cache and a fake %LOCALAPPDATA%: the real ones are never touched.
        let d = std::env::temp_dir().join(format!("bigbig-cachesize-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let cache = d.join("cache");
        let p = cache.join("pipelines");
        for name in ["blobs-windows-v1-a-0001-plain", "blobs-windows-v1-a-0002-plain"] {
            std::fs::create_dir_all(p.join(name)).unwrap();
            std::fs::write(p.join(name).join("x"), vec![0u8; 1 << 20]).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
        std::fs::write(p.join("drawn-pipelines.txt"), b"x").unwrap();
        let local = d.join("local");
        let dxc = local.join("AMD").join("DxcCache");
        std::fs::create_dir_all(&dxc).unwrap();
        std::fs::write(dxc.join("y"), vec![0u8; 1 << 20]).unwrap();
        let outside = d.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("z"), b"keep").unwrap();

        let old = old_blob_dirs(&cache);
        assert_eq!(old, vec![p.join("blobs-windows-v1-a-0001-plain")]);
        let s = measure_with(&cache, driver_caches_in(&local));
        assert_eq!((s.total_mb, s.old_mb), (2, 1));
        assert_eq!(s.drivers.len(), 1);
        assert_eq!(s.drivers[0].2, 1);

        // The current folder and a folder outside the cache are refused, untouched.
        let current = p.join("blobs-windows-v1-a-0002-plain");
        assert_eq!(remove_old(&cache, &[current.clone(), outside.clone()]), 2);
        assert!(current.join("x").is_file() && outside.join("z").is_file());
        // Only the old one goes.
        assert_eq!(remove_old(&cache, &old), 0);
        assert_eq!(measure_with(&cache, Vec::new()).total_mb, 1);
        assert!(current.join("x").is_file());

        // The known driver folder is emptied; anything else is refused, untouched.
        assert_eq!(clear_driver_in(&local, &[outside.clone()]), 1);
        assert!(outside.join("z").is_file());
        assert_eq!(clear_driver_in(&local, &[dxc.clone()]), 0);
        assert!(dxc.is_dir() && std::fs::read_dir(&dxc).unwrap().next().is_none());

        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(gb(13_824, true), "13,5");
        assert_eq!(gb(512, false), "0.5");
    }
}
