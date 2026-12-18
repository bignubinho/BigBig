//! The measurement preflight (Suporte/Apoio, one click): a plain-text snapshot of everything a
//! frame-time measurement depends on -- the effective `CLANCY_*` flags (the `extra` pieces the
//! launcher rejects among them), the launcher and game config, the executables' SHA-256, the
//! driver and hardware as already read, the page files, the shader manifest and cache, the
//! dependency folders and the mods -- written to `logs\preflight-latest.txt` and compared with
//! `logs\preflight-baseline.txt` where one was kept. It changes no setting and starts nothing:
//! with the game running it does not ask `BigBig.exe` for the shader key either (a second process
//! of the game beside the measurement), it says so in the snapshot instead. A piece that cannot
//! be read becomes an `error:` line, never a failed preflight; only writing the file can fail.
//! The file is local and technical English (as the crash report is); the user's profile folder
//! is redacted from every path, so it can be attached to a report only if the player wants to.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::paths::{self, Root};
use crate::settings::{DEFAULTS, Settings};
use crate::system::{self, Hardware};
use crate::texts::Lang;
use crate::{mods, options, play};

/// A snapshot: ordered `section.key = value` lines, one value a line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub lines: Vec<(String, String)>,
}

impl Snapshot {
    fn push(&mut self, key: impl Into<String>, value: impl Into<String>) {
        let value = value.into().replace(['\r', '\n'], " ");
        self.lines.push((key.into(), value.trim().to_owned()));
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.lines.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// The file's text: a header, then `key = value` a line.
    pub fn render(&self) -> String {
        let mut out = String::from(
            "# BIGBIG measurement preflight (local file; attach only if you want to share it)\r\n\
             # key = value, one a line; compared with preflight-baseline.txt\r\n",
        );
        for (k, v) in &self.lines {
            out.push_str(&format!("{k} = {v}\r\n"));
        }
        out
    }

    /// A snapshot back from its text; comment and blank lines passed over.
    pub fn parse(text: &str) -> Snapshot {
        let mut snap = Snapshot::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((k, v)) = line.split_once(" = ").or_else(|| line.split_once('=')) {
                snap.push(k.trim().to_owned(), v.trim().to_owned());
            }
        }
        snap
    }
}

/// What a finished preflight says back: where it was written, how it differs from the baseline
/// (`None`: no baseline kept yet), and whether metrics are off (state compared, not fps).
pub struct Report {
    pub path: PathBuf,
    pub diff: Option<Vec<String>>,
    pub metrics_off: bool,
}

pub fn latest_path(home: &Path) -> PathBuf {
    home.join("logs").join("preflight-latest.txt")
}

pub fn baseline_path(home: &Path) -> PathBuf {
    home.join("logs").join("preflight-baseline.txt")
}

/// The latest preflight kept as the baseline the next ones compare with.
pub fn use_baseline(home: &Path) -> Result<PathBuf, String> {
    let (latest, baseline) = (latest_path(home), baseline_path(home));
    std::fs::copy(&latest, &baseline).map_err(|e| format!("{}: {e}", latest.display()))?;
    Ok(baseline)
}

/// `text` with the profile folder (`C:\Users\<name>`, either slash, any case) replaced by
/// `%USERPROFILE%`, so a snapshot carries no user name.
pub fn redact_profile(text: &str, profile: &str) -> String {
    let mut out = text.to_owned();
    for needle in [profile.to_owned(), profile.replace('\\', "/")] {
        if needle.is_empty() {
            continue;
        }
        loop {
            let lower = out.to_ascii_lowercase();
            let Some(at) = lower.find(&needle.to_ascii_lowercase()) else { break };
            out.replace_range(at..at + needle.len(), "%USERPROFILE%");
        }
    }
    out
}

/// `text` with every `Users\<name>` / `Users/<name>` segment's name
/// replaced, whoever the name is: a log line can carry another
/// account's folder, a path copied from somewhere else, or the name in
/// a form `USERPROFILE` does not match.
fn redact_users_segment(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let lower = text.to_ascii_lowercase();
    let mut at = 0;
    while at < text.len() {
        let rest = &lower[at..];
        let hit = ["users\\", "users/"].iter().filter_map(|n| rest.find(n).map(|i| (i, n.len()))).min();
        let Some((i, n)) = hit else {
            out.push_str(&text[at..]);
            break;
        };
        let name_at = at + i + n;
        let name_len = text[name_at..]
            .find(['\\', '/', ' ', '\t', '"', '\'', ',', ';', ')', ']'])
            .unwrap_or(text.len() - name_at);
        if name_len == 0 {
            out.push_str(&text[at..name_at]);
            at = name_at;
            continue;
        }
        out.push_str(&text[at..name_at]);
        out.push_str("<redacted>");
        at = name_at + name_len;
    }
    out
}

/// One identifier (a user name, a PC name) replaced wherever it stands
/// as its own word, any case. Short or generic names are left alone:
/// redacting `pc` or `user` would mangle the report for nothing.
fn redact_word(text: &str, word: &str) -> String {
    let word = word.trim();
    if word.len() < 3 || ["user", "users", "admin", "default", "public"].contains(&word.to_ascii_lowercase().as_str()) {
        return text.to_owned();
    }
    let lower = text.to_ascii_lowercase();
    let needle = word.to_ascii_lowercase();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    while let Some(i) = lower[at..].find(&needle) {
        let (start, end) = (at + i, at + i + needle.len());
        let before_ok = start == 0 || !text[..start].chars().last().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        let after_ok = end >= text.len() || !text[end..].chars().next().is_some_and(|c| c.is_ascii_alphanumeric() || c == '_');
        out.push_str(&text[at..start]);
        out.push_str(if before_ok && after_ok { "<redacted>" } else { &text[start..end] });
        at = end;
    }
    out.push_str(&text[at..]);
    out
}

/// A report text made shareable: the profile folder, any
/// `Users\<name>` segment, the user name and the PC name taken out.
/// This is the one redaction every report the launcher makes goes
/// through (the preflight snapshot and the crash report alike), and
/// the preview the player sees is this text, byte for byte.
pub fn redact(text: &str, profile: &str, user: &str, computer: &str) -> String {
    let out = redact_profile(text, profile);
    let out = redact_users_segment(&out);
    let out = redact_word(&out, user);
    redact_word(&out, computer)
}

/// [`redact`] with this PC's own identifiers from the environment.
pub fn redact_own(text: &str) -> String {
    redact(
        text,
        &std::env::var("USERPROFILE").unwrap_or_default(),
        &std::env::var("USERNAME").unwrap_or_default(),
        &std::env::var("COMPUTERNAME").unwrap_or_default(),
    )
}

fn yes_no(on: bool) -> &'static str {
    if on { "yes" } else { "no" }
}

fn opt_yes_no(value: Option<bool>) -> &'static str {
    match value {
        Some(true) => "yes",
        Some(false) => "no",
        None => "unknown",
    }
}

/// One file's presence, size and SHA-256 (never its contents), or why not.
fn file_lines(snap: &mut Snapshot, prefix: &str, path: &Path, red: &dyn Fn(&str) -> String) {
    snap.push(format!("{prefix}.path"), red(&path.display().to_string()));
    match std::fs::metadata(path) {
        Ok(meta) if meta.is_file() => {
            snap.push(format!("{prefix}.present"), "yes");
            snap.push(format!("{prefix}.size"), meta.len().to_string());
            match clancy_net::sha256_file(path) {
                Ok(hash) => snap.push(format!("{prefix}.sha256"), hash),
                Err(e) => snap.push(format!("{prefix}.sha256"), format!("error: {e:#}")),
            }
        }
        Ok(_) => snap.push(format!("{prefix}.present"), "error: not a file"),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => snap.push(format!("{prefix}.present"), "no"),
        Err(e) => snap.push(format!("{prefix}.present"), format!("error: {e}")),
    }
}

/// A folder's top entries: how many, and the first names (sorted).
fn top_names(dir: &Path) -> (usize, String) {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    names.sort();
    let count = names.len();
    names.truncate(50);
    (count, names.join(","))
}

/// The snapshot of this folder, these choices and this hardware (`hw` as the window already read
/// it; `None` while it is still being read, said as pending rather than read again here).
pub fn collect(root: &Root, s: &Settings, hw: Option<&Hardware>, lang: Lang) -> Snapshot {
    let red = |text: &str| redact_own(text);
    let stamp = paths::stamp_now();
    let running = paths::game_running();
    let mut snap = Snapshot::default();
    snap.push("meta.version", root.version.clone());
    snap.push("meta.display_version", root.display_version.clone());
    snap.push("meta.generated", stamp.clone());
    snap.push("meta.game_running", yes_no(running));
    snap.push("meta.folder", red(&root.dir.display().to_string()));

    // The launcher's choices whole, as `launcher.ini` keeps them.
    for (key, _) in DEFAULTS {
        snap.push(format!("config.launcher.{key}"), red(s.get(key)));
    }

    if let Some(layer) = &root.layer {
        // The flags PLAY would start with, the command line, and the `extra` pieces it would
        // reject (until now only an `eprintln` nobody sees).
        let files_written = paths::title_id(s.get("game_dir")).is_some();
        let mut env = play::environment(s, layer, files_written, &stamp);
        env.sort();
        for (name, value) in env {
            snap.push(format!("flags.{name}"), red(&value));
        }
        snap.push("flags.arguments", red(&play::arguments(s).join(" ")));
        let (_, rejected) = play::parse_extra(s.get("extra"));
        snap.push("flags.extra_rejected_count", rejected.len().to_string());
        for (i, piece) in rejected.iter().enumerate() {
            snap.push(format!("flags.extra_rejected.{i}"), red(piece));
        }

        // The game's config files by hash: a change in F10 shows, the contents stay out.
        match options::Files::of(layer, s.get("game_dir")) {
            Some(files) => {
                file_lines(&mut snap, "config.file.settings_ini", &files.settings, &red);
                file_lines(&mut snap, "config.file.menu_style_ini", &files.menu, &red);
                file_lines(&mut snap, "config.file.controls_ini", &files.controls, &red);
                if let Some(data) = files.settings.parent() {
                    file_lines(&mut snap, "config.file.launcher_written_ini", &data.join("launcher_written.ini"), &red);
                }
            }
            None => {
                snap.push("config.files", "error: no title id (game folder not set or wrong)");
                file_lines(&mut snap, "config.file.controls_ini", &options::controls_path(layer), &red);
            }
        }

        file_lines(&mut snap, "hash.game_exe", &layer.exe, &red);

        // The shader manifest: asked of `BigBig.exe` only with the game closed.
        snap.push("manifest.shaders_seen", if s.get("shaders_seen").is_empty() { "(empty)" } else { s.get("shaders_seen") });
        if running {
            snap.push("manifest.shader_key", "not queried (game running)");
        } else {
            match play::shader_key(layer) {
                Some(key) => {
                    snap.push("manifest.shader_key", key.version);
                    snap.push("manifest.programs", key.programs.to_string());
                    let changed: Vec<String> = key.changed.iter().map(|(epoch, n)| format!("{epoch}:{n}")).collect();
                    snap.push("manifest.changed", if changed.is_empty() { "(none)".to_owned() } else { changed.join(" ") });
                }
                None => snap.push("manifest.shader_key", "error: shader-key gave nothing"),
            }
        }
        let cache = paths::cache_dir(&layer.home, s.get("cache_dir"));
        snap.push("cache.dir", red(&cache.display().to_string()));
        snap.push("cache.mb", paths::folder_mb(&cache).to_string());
        for part in ["pipelines", "images", "shaders", "dstorage"] {
            let (count, names) = top_names(&cache.join(part));
            snap.push(format!("cache.{part}_entries"), count.to_string());
            snap.push(format!("cache.{part}_names"), names);
        }

        for (name, has) in [
            ("agility", play::has_agility(Some(layer))),
            ("fsr", play::has_fsr(Some(layer))),
            ("dlss", play::has_dlss(Some(layer))),
            ("xess", play::has_xess(Some(layer))),
            ("streamline", play::has_streamline(Some(layer))),
            ("sdl", play::has_sdl(Some(layer))),
        ] {
            snap.push(format!("deps.{name}"), yes_no(has));
        }

        let list = mods::list(&mods::dirs(layer));
        snap.push("mods.count", list.len().to_string());
        for (i, m) in list.iter().enumerate() {
            let shadowed = if m.shadowed_by.is_some() { ", shadowed" } else { "" };
            snap.push(format!("mods.{i}"), red(&format!("{} ({}{shadowed}) in {}", m.name, if m.on { "on" } else { "off" }, m.dir.display())));
        }
    } else {
        snap.push("meta.layer", "error: BigBig.exe not found");
    }

    // The launcher-reflecting warnings, in the snapshot too: what the
    // screen shows is what a report shows.
    if play::pool_native_inert(s, hw.map(|h| h.vram_gb)) {
        snap.push("warn.pool_native", "inert: CLANCY_POOL_NATIVE=1 with the default stream budget on a card of 10 GB or more");
    }
    if s.get("fg_backend").eq_ignore_ascii_case("streamline") && !system::has_nvidia() {
        snap.push("warn.fg_backend", "streamline asked where it cannot run (no NVIDIA card); ngx is written");
    }
    if let Some(layer) = &root.layer {
        for (name, screen, extra) in play::extra_overrides(s, layer) {
            snap.push(format!("warn.extra_override.{name}"), red(&format!("screen {screen} -> extra {extra}")));
        }
        // Crash minidumps kept (opt-in): named, never attached by the
        // launcher itself.
        let dumps = layer.home.join("logs").join("dumps");
        let (count, names) = top_names(&dumps);
        snap.push("crash.minidump_opt_in", yes_no(s.on("crash_minidump")));
        snap.push("crash.dumps_count", count.to_string());
        if count > 0 {
            snap.push("crash.dumps_names", red(&names));
        }
    }

    let launcher = std::env::current_exe().unwrap_or_else(|_| root.dir.join(paths::LAUNCHER_EXE));
    file_lines(&mut snap, "hash.launcher_exe", &launcher, &red);

    match hw {
        Some(hw) => {
            snap.push("hw.gpu", hw.gpu.clone());
            snap.push("hw.vram_gb", format!("{:.1}", hw.vram_gb));
            snap.push("hw.screen", format!("{}x{}@{}", hw.screen_w, hw.screen_h, hw.hz));
            snap.push("hw.ram_gb", format!("{:.1}", hw.ram_gb));
            snap.push("hw.rebar", opt_yes_no(hw.rebar));
            snap.push("hw.bar", opt_yes_no(hw.bar));
            snap.push("hw.bar_none", yes_no(hw.bar_none));
            match &hw.driver {
                Some(driver) => {
                    snap.push("hw.driver_version", driver.version.clone());
                    snap.push("hw.driver_date", format!("{:04}-{:02}-{:02}", driver.date.0, driver.date.1, driver.date.2));
                    snap.push("hw.driver_age_days", driver.age_days().to_string());
                }
                None => snap.push("hw.driver_version", "unknown"),
            }
        }
        None => snap.push("hw.status", "pending (hardware still being read)"),
    }
    snap.push("system.power_limit", system::power_limit().unwrap_or("none"));
    // V4.29: another program over 1 GiB of dedicated card memory,
    // as the banner says it; the switch off is said too, so a
    // snapshot never hides that nobody looked.
    if s.on("vram_other_warn") {
        match system::other_vram_hog() {
            Some((name, gb)) => snap.push("warn.vram_other", format!("{name} holds {gb} GB of dedicated card memory (over 1 GB); closing it may help, Play is not blocked")),
            None => snap.push("system.vram_other", "none read over 1 GB"),
        }
    } else {
        snap.push("system.vram_other", "not read (vram_other_warn off)");
    }
    snap.push("system.tdr_delay", paths::tdr_delay().map_or_else(|| "default".to_owned(), |s| s.to_string()));

    let (ram, limit) = system::memory();
    snap.push("pagefile.ram_bytes", ram.to_string());
    snap.push("pagefile.commit_limit_bytes", limit.to_string());
    snap.push("pagefile.commit_limit_gb", format!("{:.2}", limit as f64 / f64::from(1u32 << 30)));
    let entries = system::page_files();
    if entries.is_empty() {
        snap.push("pagefile.entries", "none read");
    }
    for (i, entry) in entries.iter().enumerate() {
        snap.push(format!("pagefile.entry.{i}"), red(entry));
    }
    let verdict = match system::memory_check(lang) {
        None => "ok",
        Some((_, true)) => "block (under 40 GB reachable)",
        Some((_, false)) => "warning (under 40 GB reachable)",
    };
    snap.push("pagefile.verdict", verdict);
    snap
}

/// A value as the diff compares it: a metrics file's stamp is not a change of state.
fn normalized(value: &str) -> String {
    if let Some(at) = value.find("metrics-")
        && let Some(end) = value[at..].find(".csv")
    {
        return format!("{}metrics-<stamp>.csv{}", &value[..at], &value[at + end + 4..]);
    }
    value.to_owned()
}

/// How `actual` differs from `baseline`, a line a change, by key. Volatile lines (when it was
/// generated, the cache's size, the driver's age in days, whether the game happened to be
/// running, a metrics file's stamp) are not differences; neither is the shader manifest where
/// one side could not ask it because the game was running.
pub fn diff(baseline: &Snapshot, actual: &Snapshot) -> Vec<String> {
    const VOLATILE: [&str; 5] = ["meta.generated", "meta.game_running", "cache.mb", "hw.driver_age_days", "flags.extra_rejected_count"];
    let manifest_unasked = [baseline, actual]
        .iter()
        .any(|s| s.get("manifest.shader_key").is_some_and(|v| v.starts_with("not queried")));
    let map = |s: &Snapshot| -> BTreeMap<String, String> {
        s.lines
            .iter()
            .filter(|(k, _)| !VOLATILE.contains(&k.as_str()))
            .filter(|(k, _)| !(manifest_unasked && k.starts_with("manifest.")))
            .map(|(k, v)| (k.clone(), normalized(v)))
            .collect()
    };
    let (before, now) = (map(baseline), map(actual));
    let mut out = Vec::new();
    for (key, old) in &before {
        match now.get(key) {
            Some(new) if new != old => out.push(format!("{key}: {old} -> {new}")),
            Some(_) => {}
            None => out.push(format!("{key}: {old} -> (removed)")),
        }
    }
    for (key, new) in &now {
        if !before.contains_key(key) {
            out.push(format!("{key}: (added) {new}"));
        }
    }
    out.sort();
    out
}

/// The snapshot collected and redacted, not yet written: the preview
/// the player reads (and can refuse) before anything is saved. What
/// [`save`] writes is this snapshot's render, byte for byte.
pub fn preview(root: &Root, s: &Settings, hw: Option<&Hardware>, lang: Lang) -> Result<Snapshot, String> {
    if root.layer.is_none() {
        return Err("BigBig.exe not found".to_owned());
    }
    Ok(collect(root, s, hw, lang))
}

/// A previewed snapshot written to `logs\preflight-latest.txt` and
/// compared with the baseline where one is kept. No setting is changed.
pub fn save(root: &Root, s: &Settings, snap: &Snapshot) -> Result<Report, String> {
    let Some(layer) = &root.layer else {
        return Err("BigBig.exe not found".to_owned());
    };
    let path = latest_path(&layer.home);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    std::fs::write(&path, snap.render()).map_err(|e| format!("{}: {e}", path.display()))?;
    let diff = std::fs::read_to_string(baseline_path(&layer.home))
        .ok()
        .map(|text| diff(&Snapshot::parse(&text), snap));
    Ok(Report { path, diff, metrics_off: !s.on("metrics") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_snapshot_round_trips_through_its_text() {
        let mut snap = Snapshot::default();
        snap.push("meta.version", "V2.19 (v1.8.3-109-gc4885dd)");
        snap.push("flags.CLANCY_EXTRA", "a = b");
        snap.push("config.launcher.extra", "");
        assert_eq!(Snapshot::parse(&snap.render()), snap);
    }

    #[test]
    fn the_diff_ignores_the_volatile_and_names_what_changed() {
        let before = Snapshot::parse(
            "meta.generated = 20261214-100000\nmeta.game_running = no\ncache.mb = 100\n\
             hw.driver_version = 26.11.2\nhw.driver_age_days = 10\nflags.CLANCY_A = 1\n\
             flags.CLANCY_METRICS = D:\\BigBig\\logs\\metrics-20261214-100000.csv\n\
             hash.game_exe.sha256 = aaa\nmanifest.shader_key = manifest 7.3\n",
        );
        let now = Snapshot::parse(
            "meta.generated = 20261214-110000\nmeta.game_running = yes\ncache.mb = 240\n\
             hw.driver_version = 26.12.1\nhw.driver_age_days = 11\nflags.CLANCY_A = 0\n\
             flags.CLANCY_METRICS = D:\\BigBig\\logs\\metrics-20261214-110000.csv\n\
             hash.game_exe.sha256 = bbb\nmanifest.shader_key = not queried (game running)\n\
             flags.CLANCY_NEW = 1\n",
        );
        assert_eq!(
            diff(&before, &now),
            [
                "flags.CLANCY_A: 1 -> 0",
                "flags.CLANCY_NEW: (added) 1",
                "hash.game_exe.sha256: aaa -> bbb",
                "hw.driver_version: 26.11.2 -> 26.12.1",
            ]
        );
        assert!(diff(&before, &before).is_empty());
    }

    #[test]
    fn the_profile_folder_is_redacted_either_slash_any_case() {
        assert_eq!(
            redact_profile(r"C:\Users\Alguem\AppData\Local\clancy\mods and c:/users/alguem/x", r"C:\Users\alguem"),
            r"%USERPROFILE%\AppData\Local\clancy\mods and %USERPROFILE%/x"
        );
        assert_eq!(redact_profile(r"D:\Jogos\BigBig", ""), r"D:\Jogos\BigBig");
    }

    #[test]
    fn a_rejected_extra_piece_is_in_the_snapshot() {
        let dir = std::env::temp_dir().join(format!("clancy-launcher-preflight-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let root = Root {
            dir: dir.clone(),
            layer: Some(paths::Layer { exe: dir.join("bin").join("BigBig.exe"), bin: dir.join("bin"), replace: None, home: dir.clone() }),
            packaged: true,
            version: "V2.19".to_owned(),
            display_version: "V2.19".to_owned(),
        };
        let mut s = Settings::default();
        s.set("extra", "CLANCY_OK=1 bogus; FOO=2");
        let snap = collect(&root, &s, None, Lang::En);
        assert_eq!(snap.get("flags.CLANCY_OK"), Some("1"));
        assert_eq!(snap.get("flags.extra_rejected_count"), Some("2"));
        assert_eq!(snap.get("flags.extra_rejected.0"), Some("bogus"));
        assert_eq!(snap.get("flags.extra_rejected.1"), Some("FOO=2"));
        assert_eq!(snap.get("hw.status"), Some("pending (hardware still being read)"));
        assert_eq!(snap.get("hash.game_exe.present"), Some("no"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_report_carries_no_user_or_pc_name_in_any_form() {
        let text = "C:\\Users\\dih_t\\AppData and c:/users/DIH_T/x and \\\\PC-DIEGO\\share\\dih_t\\f                     and user dih_t on PC-DIEGO, another C:\\Users\\maria\\y, kept: dih_t2 and D:\\Jogos";
        let out = redact(text, r"C:\Users\dih_t", "dih_t", "PC-DIEGO");
        for leak in ["dih_t\\", "DIH_T", "PC-DIEGO", "maria", "user dih_t"] {
            assert!(!out.contains(leak), "{leak} leaked: {out}");
        }
        assert!(out.contains("%USERPROFILE%"), "{out}");
        assert!(out.contains(r"Users\<redacted>"), "{out}");
        // A longer identifier that merely starts with the name is not
        // the name, and an ordinary path stays readable.
        assert!(out.contains("dih_t2"), "{out}");
        assert!(out.contains(r"D:\Jogos"), "{out}");
        // Generic names are not redacted into mush.
        assert_eq!(redact_word("the user profile", "user"), "the user profile");
    }

    #[test]
    fn the_preview_is_the_file_byte_for_byte() {
        let dir = std::env::temp_dir().join(format!("clancy-launcher-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let root = Root {
            dir: dir.clone(),
            layer: Some(paths::Layer { exe: dir.join("bin").join("BigBig.exe"), bin: dir.join("bin"), replace: None, home: dir.clone() }),
            packaged: true,
            version: "V3.22".to_owned(),
            display_version: "V3.22".to_owned(),
        };
        let mut s = Settings::default();
        s.set("extra", "CLANCY_POOL_NATIVE=1;CLANCY_AUDIO_LOCK=1");
        s.set("audio_lock", "off");
        let snap = preview(&root, &s, None, Lang::En).unwrap();
        // The reflecting warnings ride the report.
        assert!(snap.get("warn.pool_native").is_some_and(|v| v.starts_with("inert")), "{:?}", snap.lines);
        assert_eq!(snap.get("warn.extra_override.CLANCY_AUDIO_LOCK"), Some("screen 0 -> extra 1"));
        assert_eq!(snap.get("crash.minidump_opt_in"), Some("no"));
        let report = save(&root, &s, &snap).unwrap();
        assert_eq!(std::fs::read_to_string(&report.path).unwrap(), snap.render());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
