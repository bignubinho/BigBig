//! Native A/B comparator for `logs\metrics-*.csv` runs.
//!
//! Reads the CSV columns by header name (`frame_ms`, `draws`, `vram_used_mb`,
//! optional `waitable_wait_ms`), filters gameplay frames (`draws >= 2000`), and
//! computes native average FPS, 1% / 0.1% lows, median/P95/P99/max frame time,
//! peak VRAM and average draw count.

use std::path::{Path, PathBuf};

/// Minimum host draws per present to count a row as active world gameplay
/// (menus, cutscenes and load screens sit well below this threshold).
pub const MIN_GAMEPLAY_DRAWS: u64 = 2000;

/// Aggregated native performance statistics for a single `metrics-*.csv` file.
#[derive(Clone, Debug, PartialEq)]
pub struct RunSummary {
    pub file_name: String,
    pub frames: usize,
    pub avg_fps: f64,
    pub low1_fps: f64,
    pub low01_fps: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub vram_max_mb: u64,
    pub avg_draws: f64,
    pub avg_waitable_ms: Option<f64>,
}

/// Differences `B - A` between two runs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Delta {
    pub avg_fps: f64,
    pub low1_fps: f64,
    pub low01_fps: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub vram_max_mb: i64,
    pub avg_draws: f64,
}

/// Lists `metrics-*.csv` files inside `logs_dir`, newest file name first.
pub fn list_csvs(logs_dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(logs_dir)
        .map(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    if !p.is_file() {
                        return false;
                    }
                    let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                        return false;
                    };
                    let lower = name.to_ascii_lowercase();
                    lower.starts_with("metrics-") && lower.ends_with(".csv")
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    files
}

/// Reads and summarizes a `metrics-*.csv` file from disk.
pub fn summarize_csv(path: &Path) -> Result<RunSummary, String> {
    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("metrics.csv")
        .to_owned();
    let content = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    summarize_str(&file_name, &content)
}

/// Parses CSV text and computes gameplay performance metrics.
pub fn summarize_str(file_name: &str, content: &str) -> Result<RunSummary, String> {
    let mut lines = content.lines().filter(|l| !l.trim().is_empty());
    let Some(header) = lines.next() else {
        return Err("empty CSV".to_owned());
    };
    let cols: Vec<&str> = header.split(',').map(str::trim).collect();
    let col = |name: &str| cols.iter().position(|&c| c == name);
    let idx_frame_ms = col("frame_ms").ok_or_else(|| "missing frame_ms column".to_owned())?;
    let idx_draws = col("draws").ok_or_else(|| "missing draws column".to_owned())?;
    let idx_vram = col("vram_used_mb").ok_or_else(|| "missing vram_used_mb column".to_owned())?;
    let idx_waitable = col("waitable_wait_ms");

    let mut frame_ms_vals: Vec<f64> = Vec::new();
    let mut sum_draws: u128 = 0;
    let mut vram_max_mb: u64 = 0;
    let mut waitable_sum: f64 = 0.0;
    let mut waitable_count: usize = 0;

    for line in lines {
        let fields: Vec<&str> = line.split(',').collect();
        let Some(draws) = fields.get(idx_draws).and_then(|s| s.trim().parse::<u64>().ok()) else {
            continue;
        };
        if draws < MIN_GAMEPLAY_DRAWS {
            continue;
        }
        let Some(fms) = fields.get(idx_frame_ms).and_then(|s| s.trim().parse::<f64>().ok()) else {
            continue;
        };
        if !fms.is_finite() || fms <= 0.0 {
            continue;
        }
        frame_ms_vals.push(fms);
        sum_draws += u128::from(draws);
        if let Some(vram) = fields.get(idx_vram).and_then(|s| s.trim().parse::<u64>().ok()) {
            vram_max_mb = vram_max_mb.max(vram);
        }
        if let Some(iw) = idx_waitable
            && let Some(w) = fields.get(iw).and_then(|s| s.trim().parse::<f64>().ok())
            && w.is_finite()
            && w >= 0.0
        {
            waitable_sum += w;
            waitable_count += 1;
        }
    }

    let frames = frame_ms_vals.len();
    if frames == 0 {
        return Err("no gameplay frames (draws >= 2000)".to_owned());
    }

    let mean_ms: f64 = frame_ms_vals.iter().sum::<f64>() / frames as f64;
    frame_ms_vals.sort_by(|a, b| a.total_cmp(b));

    let p50_ms = percentile_sorted(&frame_ms_vals, 50.0);
    let p95_ms = percentile_sorted(&frame_ms_vals, 95.0);
    let p99_ms = percentile_sorted(&frame_ms_vals, 99.0);
    let max_ms = *frame_ms_vals.last().unwrap_or(&0.0);

    let low1_ms = worst_tail_mean(&frame_ms_vals, 0.01);
    let low01_ms = worst_tail_mean(&frame_ms_vals, 0.001);

    Ok(RunSummary {
        file_name: file_name.to_owned(),
        frames,
        avg_fps: 1000.0 / mean_ms,
        low1_fps: 1000.0 / low1_ms,
        low01_fps: 1000.0 / low01_ms,
        p50_ms,
        p95_ms,
        p99_ms,
        max_ms,
        vram_max_mb,
        avg_draws: sum_draws as f64 / frames as f64,
        avg_waitable_ms: (waitable_count > 0).then(|| waitable_sum / waitable_count as f64),
    })
}

/// The session sibling of a metrics CSV
/// (`metrics-<stamp>.session.txt`, V4.22), parsed with the
/// preflight snapshot reader. `None`: no sibling (an older
/// CSV) -- said as such, never invented.
pub fn session_sibling(csv: &Path) -> Option<crate::preflight::Snapshot> {
    let name = csv.file_name()?.to_str()?;
    let stem = name.strip_suffix(".csv")?;
    let path = csv.with_file_name(format!("{stem}.session.txt"));
    let text = std::fs::read_to_string(path).ok()?;
    Some(crate::preflight::Snapshot::parse(&text))
}

/// Where two sessions differ in what a comparison depends
/// on: build, driver, resolution, console, upscaler, FG,
/// vsync and the effective flags. `na` and the stamp never
/// count as a difference. Pure over the two snapshots;
/// the comparison is warned, never blocked.
pub fn session_divergence(
    a: &crate::preflight::Snapshot,
    b: &crate::preflight::Snapshot,
) -> Vec<String> {
    let mut out = Vec::new();
    let keys = [
        "meta.display_version",
        "hw.driver_version",
        "session.console",
        "session.resolution",
        "session.upscaler",
        "session.upscaler_mode",
        "session.frame_generation",
        "session.vsync",
        "session.texture_upgrades",
        "session.rt_reduced",
    ];
    for key in keys {
        let (va, vb) = (a.get(key), b.get(key));
        if va != vb && va != Some("na") && vb != Some("na") {
            out.push(format!(
                "{key}: {} -> {}",
                va.unwrap_or("(none)"),
                vb.unwrap_or("(none)")
            ));
        }
    }
    let flags = |s: &crate::preflight::Snapshot| {
        s.lines
            .iter()
            .filter(|(k, _)| k.starts_with("flags.CLANCY_"))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect::<std::collections::BTreeMap<_, _>>()
    };
    let (fa, fb) = (flags(a), flags(b));
    let mut names: Vec<_> = fa.keys().chain(fb.keys()).collect();
    names.sort();
    names.dedup();
    for name in names {
        // The metrics path and cache folder differ by stamp/
        // install, not by measurement: never a divergence.
        if matches!(name.as_str(), "flags.CLANCY_METRICS" | "flags.CLANCY_CACHE_DIR" | "flags.CLANCY_DATA_DIR" | "flags.CLANCY_GAME_DIR") {
            continue;
        }
        let (va, vb) = (fa.get(name), fb.get(name));
        if va != vb {
            out.push(format!(
                "{name}: {} -> {}",
                va.map_or("(off)", String::as_str),
                vb.map_or("(off)", String::as_str)
            ));
        }
    }
    out
}

/// Computes `B - A` deltas between a baseline `a` and variant `b`.
pub fn compare(a: &RunSummary, b: &RunSummary) -> Delta {
    Delta {
        avg_fps: b.avg_fps - a.avg_fps,
        low1_fps: b.low1_fps - a.low1_fps,
        low01_fps: b.low01_fps - a.low01_fps,
        p50_ms: b.p50_ms - a.p50_ms,
        p95_ms: b.p95_ms - a.p95_ms,
        p99_ms: b.p99_ms - a.p99_ms,
        max_ms: b.max_ms - a.max_ms,
        vram_max_mb: b.vram_max_mb as i64 - a.vram_max_mb as i64,
        avg_draws: b.avg_draws - a.avg_draws,
    }
}

fn percentile_sorted(sorted: &[f64], pct: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let idx = ((pct / 100.0) * (sorted.len().saturating_sub(1)) as f64).round() as usize;
    sorted[idx.min(sorted.len() - 1)]
}

fn worst_tail_mean(sorted: &[f64], fraction: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let count = ((sorted.len() as f64) * fraction).ceil() as usize;
    let count = count.clamp(1, sorted.len());
    let tail = &sorted[sorted.len() - count..];
    tail.iter().sum::<f64>() / count as f64
}


/// Gameplay frames a session needs before the last-session card
/// shows a number (about 20 s at 30 FPS): below it the card says
/// the session was too short, never a number from a handful of
/// frames.
pub const LAST_SESSION_MIN_FRAMES: usize = 600;

/// The recorded context of a session (its sibling), for the
/// last-session card. Every field is as recorded; a missing
/// sibling is `None` whole, never invented field by field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionContext {
    pub version: String,
    pub resolution: String,
    pub upscaler: String,
    pub frame_generation: String,
    pub vsync: String,
}

/// V4.35 last session (idea of the Bogdy Launcher 2.1.0's
/// post-session summary, reimplemented): the newest metrics CSV
/// summarized once, its recorded context, and -- only when the
/// previous session recorded the same context -- the delta
/// against it. The headline FPS is the base rate; frame
/// generation is a mode in the context, never multiplied in.
/// A free session, not a benchmark.
#[derive(Clone, Debug, PartialEq)]
pub struct LastSession {
    /// The CSV stamp (`metrics-<stamp>.csv`), the dismissal key.
    pub stamp: String,
    /// `None`: too short / no gameplay frames to judge.
    pub summary: Option<RunSummary>,
    pub context: Option<SessionContext>,
    /// Present only with no divergence from the previous session.
    pub delta: Option<Delta>,
    /// Why no delta: the recorded differences, named (empty when
    /// there is no previous session to compare at all).
    pub diverged: Vec<String>,
}

fn stamp_of(csv: &Path) -> String {
    csv.file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_prefix("metrics-"))
        .and_then(|n| n.strip_suffix(".csv"))
        .unwrap_or_default()
        .to_owned()
}

fn context_of(snap: &crate::preflight::Snapshot) -> SessionContext {
    let get = |k: &str| snap.get(k).unwrap_or("").to_owned();
    let mode = get("session.upscaler_mode");
    let upscaler = if mode.is_empty() {
        get("session.upscaler")
    } else {
        format!("{} {mode}", get("session.upscaler"))
    };
    SessionContext {
        version: get("meta.display_version"),
        resolution: get("session.resolution"),
        upscaler,
        frame_generation: get("session.frame_generation"),
        vsync: get("session.vsync"),
    }
}

/// Reads the newest session in `logs_dir` (and the one before it,
/// for the delta) exactly once; the caller caches it and re-reads
/// only when the game closes. `None`: no metrics CSV at all.
pub fn last_session(logs_dir: &Path) -> Option<LastSession> {
    let files = list_csvs(logs_dir);
    let newest = files.first()?;
    let summary = summarize_csv(newest)
        .ok()
        .filter(|s| s.frames >= LAST_SESSION_MIN_FRAMES);
    let sibling = session_sibling(newest);
    let context = sibling.as_ref().map(context_of);
    let (mut delta, mut diverged) = (None, Vec::new());
    if let (Some(now), Some(snap), Some(prev_csv)) = (&summary, &sibling, files.get(1))
        && let Some(prev_snap) = session_sibling(prev_csv)
    {
        diverged = session_divergence(&prev_snap, snap);
        if diverged.is_empty()
            && let Ok(prev) = summarize_csv(prev_csv)
            && prev.frames >= LAST_SESSION_MIN_FRAMES
        {
            delta = Some(compare(&prev, now));
        }
    }
    Some(LastSession { stamp: stamp_of(newest), summary, context, delta, diverged })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_csv(base_ms: f64, spike_ms: f64, vram_mb: u64) -> String {
        let mut out = String::from("frame,time_ms,frame_ms,draws,vram_used_mb,waitable_wait_ms\n");
        // Menu / loading rows (draws < 2000) must be ignored.
        out.push_str("1,500.0,500.0,0,400,0.0\n");
        out.push_str("2,620.0,120.0,1500,800,0.0\n");
        for i in 0..198 {
            out.push_str(&format!("{},{:.3},{:.3},10500,{},0.500\n", i + 3, (i + 3) as f64 * base_ms, base_ms, vram_mb));
        }
        // Two worst frames (1% tail of 200 = 2 frames; 0.1% tail = 1 frame).
        out.push_str(&format!("201,9000.0,{:.3},10500,{},1.000\n", spike_ms, vram_mb + 200));
        out.push_str(&format!("202,9100.0,{:.3},10500,{},1.500\n", spike_ms + 20.0, vram_mb + 100));
        out
    }

    #[test]
    fn filters_gameplay_and_computes_metrics_and_deltas() {
        let a = summarize_str("metrics-a.csv", &synthetic_csv(40.0, 80.0, 9000)).unwrap();
        let b = summarize_str("metrics-b.csv", &synthetic_csv(32.0, 60.0, 9500)).unwrap();
        assert_eq!(a.frames, 200);
        assert_eq!(b.frames, 200);
        // Mean for A = (198*40 + 80 + 100) / 200 = 40.5 ms -> ~24.691 FPS.
        assert!((a.avg_fps - (1000.0 / 40.5)).abs() < 0.01);
        // 1% low for A = 1000 / mean(80, 100) = 1000 / 90 = 11.111 FPS.
        assert!((a.low1_fps - (1000.0 / 90.0)).abs() < 0.01);
        // 0.1% low for A = 1000 / 100 = 10.0 FPS.
        assert!((a.low01_fps - 10.0).abs() < 0.01);
        assert!((a.p50_ms - 40.0).abs() < 0.01);
        assert!((a.max_ms - 100.0).abs() < 0.01);
        assert_eq!(a.vram_max_mb, 9200);
        assert!((a.avg_draws - 10500.0).abs() < 0.01);
        assert!(a.avg_waitable_ms.is_some());

        let d = compare(&a, &b);
        assert!(d.avg_fps > 5.0);
        assert!(d.low1_fps > 2.0);
        assert!(d.p99_ms < 0.0);
        assert_eq!(d.vram_max_mb, 500);
    }

    #[test]
    fn session_divergence_names_fg_and_flags_not_stamp_or_na() {
        let a = crate::preflight::Snapshot::parse(
            "session.stamp = 1\nmeta.display_version = V4.22\nhw.driver_version = na\n\
             session.frame_generation = xess 2x\nsession.resolution = 2560x1440\n\
             flags.CLANCY_METRICS = logs\\metrics-1.csv\nflags.CLANCY_ROUTE_INDEX = 1\n",
        );
        let b = crate::preflight::Snapshot::parse(
            "session.stamp = 2\nmeta.display_version = V4.22\nhw.driver_version = 25.1\n\
             session.frame_generation = off\nsession.resolution = 2560x1440\n\
             flags.CLANCY_METRICS = logs\\metrics-2.csv\n",
        );
        let d = session_divergence(&a, &b);
        assert_eq!(d.len(), 2, "{d:?}");
        assert!(d.iter().any(|l| l.contains("frame_generation")), "{d:?}");
        assert!(d.iter().any(|l| l.contains("CLANCY_ROUTE_INDEX")), "{d:?}");
        assert!(session_divergence(&a, &a).is_empty());
    }

    #[test]
    fn rejects_empty_or_menu_only_csvs() {
        assert!(summarize_str("empty.csv", "").is_err());
        assert!(summarize_str("menu.csv", "frame,frame_ms,draws,vram_used_mb\n1,16.0,500,1000\n").is_err());
    }

    #[test]
    fn lists_only_metrics_csv_files_newest_first() {
        let dir = std::env::temp_dir().join(format!("bigbig-ab-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("metrics-20261213-100000.csv"), "").unwrap();
        std::fs::write(dir.join("metrics-20261214-120000.csv"), "").unwrap();
        std::fs::write(dir.join("play.log"), "").unwrap();
        std::fs::create_dir_all(dir.join("metrics-20261215-000000.csv")).unwrap();

        let list = list_csvs(&dir);
        let names: Vec<&str> = list.iter().filter_map(|p| p.file_name().and_then(|n| n.to_str())).collect();
        assert_eq!(names, vec!["metrics-20261214-120000.csv", "metrics-20261213-100000.csv"]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn write_session(dir: &Path, stamp: &str, ms: f64, frames: usize, sibling: Option<&str>) {
        let mut csv = String::from("frame_ms,draws,vram_used_mb\n");
        for _ in 0..frames {
            csv.push_str(&format!("{ms},4000,10000\n"));
        }
        std::fs::write(dir.join(format!("metrics-{stamp}.csv")), csv).unwrap();
        if let Some(sibling) = sibling {
            std::fs::write(dir.join(format!("metrics-{stamp}.session.txt")), sibling).unwrap();
        }
    }

    const SIBLING: &str = "meta.display_version = V4.35\nsession.resolution = monitor\n\
        session.upscaler = fsr\nsession.upscaler_mode = balanced\n\
        session.frame_generation = xess 2x\nsession.vsync = off\n";

    #[test]
    fn last_session_base_fps_never_multiplies_frame_generation() {
        let dir = std::env::temp_dir().join(format!("bigbig-last-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        write_session(&dir, "20261218-120000", 40.0, 900, Some(SIBLING));
        write_session(&dir, "20261218-110000", 50.0, 900, Some(SIBLING));
        let last = last_session(&dir).expect("a session");
        assert_eq!(last.stamp, "20261218-120000");
        let s = last.summary.expect("long enough");
        // 40 ms base is 25 FPS even with XeSS 2x recorded: the
        // mode is named in the context, never multiplied in.
        assert!((s.avg_fps - 25.0).abs() < 0.01, "{}", s.avg_fps);
        let ctx = last.context.expect("sibling recorded");
        assert_eq!(ctx.frame_generation, "xess 2x");
        assert_eq!(ctx.version, "V4.35");
        let delta = last.delta.expect("same context compares");
        assert!((delta.avg_fps - 5.0).abs() < 0.01, "{}", delta.avg_fps);
        assert!(last.diverged.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn last_session_divergence_suppresses_the_delta_and_names_it() {
        let dir = std::env::temp_dir().join(format!("bigbig-lastdiv-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let changed = SIBLING.replace("balanced", "performance");
        write_session(&dir, "20261218-120000", 40.0, 900, Some(&changed));
        write_session(&dir, "20261218-110000", 50.0, 900, Some(SIBLING));
        let last = last_session(&dir).expect("a session");
        assert!(last.delta.is_none());
        assert!(
            last.diverged.iter().any(|d| d.contains("upscaler_mode")),
            "{:?}",
            last.diverged
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn last_session_short_or_contextless_says_so_without_a_number() {
        let dir = std::env::temp_dir().join(format!("bigbig-lastshort-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        assert!(last_session(&dir).is_none(), "no CSV, no card");
        write_session(&dir, "20261218-120000", 40.0, 100, None);
        let last = last_session(&dir).expect("a session");
        assert!(last.summary.is_none(), "100 frames is too short to judge");
        assert!(last.context.is_none(), "no sibling, no invented context");
        assert!(last.delta.is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
