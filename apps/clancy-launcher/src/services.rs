//! The launcher's other services: the last crash and its local report text, the logs' zip, the
//! saves of a Clancy folder beside this one, the shader cache, NVIDIA's shader heap.

use std::path::{Path, PathBuf};

use crate::paths::{LAUNCHER_EXE, Layer, Root};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A background task's progress line, written by its thread and read by
/// the window (downloads, installs, the cache move).
pub type Progress = std::sync::Arc<std::sync::Mutex<String>>;

fn old_path(exe: &Path) -> PathBuf {
    let mut s = exe.as_os_str().to_owned();
    s.push(".old");
    PathBuf::from(s)
}

/// At the start: what an old update left (the previous launcher renamed)
/// and what the PowerShell launcher's folders kept after updates (they
/// only add files), which antivirus programs flag. Kept after the
/// upstream update itself was removed (BIGBIG updates by fork deploy):
/// folders updated by the old mechanism still carry the leftovers.
pub fn tidy(root: &Root) {
    // Every file an update swaps (`update::apply`'s list), not just the
    // launcher: a `.old` beside a file that is there is the previous
    // version, done with; a `.old` whose file is missing is an update that
    // died between the rename and the copy, and the `.old` is the only
    // copy there is -- it goes back in place, never deleted. (If the file
    // was deleted on purpose, this restores it: recovery, said here.)
    // A build tree is not packaged: its `VERSION` is the repository's and
    // is never touched, only the launcher beside the layer is tidied.
    let mut files = vec![root.dir.join(LAUNCHER_EXE)];
    if root.packaged {
        files.push(root.dir.join("bin").join("BigBig.exe"));
        for name in ["VERSION", "BIGBIG_VERSION", "LICENSE", "NOTICE"] {
            files.push(root.dir.join(name));
        }
    }
    for dst in files {
        let old = old_path(&dst);
        if dst.is_file() {
            let _ = std::fs::remove_file(&old);
        } else if old.is_file() {
            if let Some(parent) = dst.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::rename(&old, &dst);
        }
    }
    let me = root.dir.join(LAUNCHER_EXE);
    if root.packaged && me.is_file() {
        for leftover in ["launcher.ps1", "install-deps.ps1", "install-deps.cmd"] {
            let _ = std::fs::remove_file(root.dir.join(leftover));
        }
    }
}

/// The newest crash `crashes.log` holds (`unix time <n>, process <pid>` and the next line), if
/// it is under three days old.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Crash {
    pub when: i64,
    pub what: String,
}

pub fn last_crash(layer: Option<&Layer>) -> Option<Crash> {
    let data = layer?.home.join("data");
    let mut best: Option<Crash> = None;
    for title in std::fs::read_dir(&data).ok()?.flatten() {
        let Ok(text) = std::fs::read_to_string(title.path().join("crashes.log")) else { continue };
        if let Some(c) = newest_in(&text)
            && best.as_ref().is_none_or(|b| c.when > b.when)
        {
            best = Some(c);
        }
    }
    let best = best?;
    (crate::paths::unix_now() - best.when <= 3 * 24 * 3600).then_some(best)
}

fn newest_in(text: &str) -> Option<Crash> {
    let lines: Vec<&str> = text.lines().collect();
    for i in (0..lines.len()).rev() {
        if let Some(rest) = lines[i].strip_prefix("unix time ")
            && let Some((n, _)) = rest.split_once(',')
            && let Ok(when) = n.trim().parse::<i64>()
        {
            return Some(Crash { when, what: lines.get(i + 1).map_or(String::new(), |l| l.trim().to_owned()) });
        }
    }
    None
}

/// The crash report as plain text to copy and keep/send by hand. BIGBIG
/// is a public fork with its own repo: nothing opens an issue on the
/// upstream repo, and the text says so, so a fork crash is not filed
/// there by mistake.
pub fn report_text(crash: &Crash, version: &str, gpu: &str, vram_gb: f64, ram_gb: f64, when: &str, zip: Option<&Path>) -> String {
    let zip_name = zip.and_then(|z| z.file_name()).map_or_else(|| "from the logs folder".to_owned(), |n| n.to_string_lossy().into_owned());
    // The crash line can carry a path with the user name in it: the
    // report is made to be pasted somewhere, so it goes through the
    // same redaction as the preflight snapshot.
    let what = crate::preflight::redact_own(&crash.what);
    format!(
        "**BIGBIG** {version}\n**GPU** {gpu} ({:.0} GB)\n**RAM** {:.0} GB\n**When** {when}\n\n```\n{what}\n```\n\nWhat was happening in the game: \n\n(Logs zip: {zip_name}.)\n\n(BIGBIG is a public fork of Clancy with its own repository: do not send this to the upstream repo without reproducing it on the official Clancy. / O BIGBIG e um fork publico do Clancy com repositorio proprio: nao envie isto ao repo upstream sem reproduzir no Clancy oficial.)\n",
        vram_gb.round(),
        ram_gb.round()
    )
}

/// How many crash minidumps Windows keeps for the game (its own
/// rotation, `DumpCount`): the newest few, never a folder of them.
pub const MINIDUMPS_KEPT: u32 = 5;

/// Where the opt-in crash minidumps land: `logs\dumps` beside the logs.
pub fn dumps_dir(layer: &Layer) -> PathBuf {
    layer.home.join("logs").join("dumps")
}

/// The Windows Error Reporting values the minidump opt-in arms, as
/// (name, text-or-number): a mini dump (stacks and modules, not the
/// whole heap), the folder, and the rotation count.
pub fn minidump_plan(folder: &Path) -> [(&'static str, MinidumpValue); 3] {
    [
        ("DumpFolder", MinidumpValue::Text(folder.display().to_string())),
        ("DumpType", MinidumpValue::Number(1)),
        ("DumpCount", MinidumpValue::Number(MINIDUMPS_KEPT)),
    ]
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MinidumpValue {
    Text(String),
    Number(u32),
}

/// The per-user WER key for one executable's local dumps. Per user,
/// so arming it needs no administrator and touches no other program.
fn minidump_key(exe_name: &str) -> String {
    format!(r"Software\Microsoft\Windows\Windows Error Reporting\LocalDumps\{exe_name}")
}

/// The crash minidump opt-in, armed or disarmed for the game's exe:
/// Windows itself writes a small dump into `logs\dumps` when the game
/// crashes, so it works even where the engine's own crash path never
/// runs, and nothing is sent anywhere. Off removes our key whole.
/// This is the Victory/Bogdy opt-in idea, reimplemented; the setting
/// (`crash_minidump`) is off until the player turns it on.
pub fn set_minidump(on: bool, layer: &Layer) -> std::io::Result<()> {
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_EXPAND_SZ, RegCloseKey, RegCreateKeyExW,
        RegDeleteTreeW, RegSetValueExW,
    };
    let exe_name = layer
        .exe
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "BigBig.exe".to_owned());
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let key = wide(&minidump_key(&exe_name));
    if !on {
        // SAFETY: a terminated key name under the current user.
        let status = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, key.as_ptr()) };
        // Already gone is disarmed, not a failure.
        return if status == 0 || status == 2 { Ok(()) } else { Err(std::io::Error::from_raw_os_error(status as i32)) };
    }
    let folder = dumps_dir(layer);
    std::fs::create_dir_all(&folder)?;
    let mut handle: HKEY = std::ptr::null_mut();
    // SAFETY: terminated key name; the handle is closed below.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_WRITE,
            std::ptr::null(),
            &mut handle,
            std::ptr::null_mut(),
        )
    };
    if status != 0 {
        return Err(std::io::Error::from_raw_os_error(status as i32));
    }
    let mut result = Ok(());
    for (name, value) in minidump_plan(&folder) {
        let name_w = wide(name);
        // SAFETY: terminated name; the data is the value's own bytes.
        let status = unsafe {
            match &value {
                MinidumpValue::Text(text) => {
                    let data = wide(text);
                    RegSetValueExW(handle, name_w.as_ptr(), 0, REG_EXPAND_SZ, data.as_ptr().cast(), (data.len() * 2) as u32)
                }
                MinidumpValue::Number(n) => {
                    RegSetValueExW(handle, name_w.as_ptr(), 0, REG_DWORD, std::ptr::from_ref(n).cast(), 4)
                }
            }
        };
        if status != 0 {
            result = Err(std::io::Error::from_raw_os_error(status as i32));
            break;
        }
    }
    // SAFETY: the handle RegCreateKeyExW gave.
    unsafe { RegCloseKey(handle) };
    result
}

/// The logs' zip (`clancy.exe zip-logs`), the newest in `logs`; shown in Explorer.
pub fn log_zip(layer: &Layer) -> Option<PathBuf> {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new(&layer.exe)
        .arg("zip-logs")
        .current_dir(&layer.home)
        .env("CLANCY_DATA_DIR", layer.home.join("data"))
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    let zip = std::fs::read_dir(layer.home.join("logs"))
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x.eq_ignore_ascii_case("zip")))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())?
        .path();
    crate::paths::show_in_folder(&zip);
    Some(zip)
}

fn walk_files(d: &Path, n: &mut usize, newest: &mut Option<std::time::SystemTime>) {
    let Ok(entries) = std::fs::read_dir(d) else { return };
    for e in entries.flatten() {
        match e.file_type() {
            Ok(t) if t.is_dir() => walk_files(&e.path(), n, newest),
            Ok(_) => {
                *n += 1;
                if let Ok(m) = e.metadata().and_then(|m| m.modified())
                    && newest.is_none_or(|x| m > x)
                {
                    *newest = Some(m);
                }
            }
            Err(_) => {}
        }
    }
}

/// The files under `dir`, at any depth, and the newest one's time.
pub fn files_in(dir: &Path) -> (usize, Option<std::time::SystemTime>) {
    let (mut n, mut newest) = (0, None);
    walk_files(dir, &mut n, &mut newest);
    (n, newest)
}

/// The save files under `data\<title>\saves`, and the newest one's time.
fn saves_in(data: &Path) -> (usize, Option<std::time::SystemTime>) {
    let (mut n, mut newest) = (0, None);
    let Ok(titles) = std::fs::read_dir(data) else { return (0, None) };
    for t in titles.flatten() {
        walk_files(&t.path().join("saves"), &mut n, &mut newest);
    }
    (n, newest)
}

/// A Clancy folder beside this one with saves, when this one has none: (folder, files, newest).
pub fn other_saves(root: &Root) -> Option<(PathBuf, usize, i64)> {
    let layer = root.layer.as_ref()?;
    if !root.packaged || saves_in(&layer.home.join("data")).0 > 0 {
        return None;
    }
    let parent = root.dir.parent()?;
    let mut best: Option<(PathBuf, usize, std::time::SystemTime)> = None;
    for e in std::fs::read_dir(parent).ok()?.flatten() {
        let p = e.path();
        // A BIGBIG folder beside this one (its game is bin\\BigBig.exe),
        // or an old Clancy one (bin\\clancy.exe).
        if p == root.dir
            || !(p.join("bin").join("BigBig.exe").is_file() || p.join("bin").join("clancy.exe").is_file())
        {
            continue;
        }
        let (n, newest) = saves_in(&p.join("data"));
        if let Some(t) = newest
            && n > 0
            && best.as_ref().is_none_or(|b| t > b.2)
        {
            best = Some((p, n, t));
        }
    }
    let (p, n, t) = best?;
    let unix = t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    Some((p, n, unix))
}

/// `robocopy from to` with the flags given and no listing; the exit code (8 or more is failure).
pub fn robocopy(from: &Path, to: &Path, flags: &[&str]) -> i32 {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("robocopy")
        .arg(from)
        .arg(to)
        .args(flags)
        .args(["/NFL", "/NDL", "/NJH", "/NJS", "/NP", "/R:2", "/W:1"])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map_or(16, |s| s.code().unwrap_or(16))
}

/// Every file and folder in the shader cache's folder deleted; `false`
/// where the folder is refused and nothing is deleted. `cache_dir` is
/// free text in `launcher.ini`, so the folder is revalidated here, at
/// deletion time, the way `cachesize` revalidates its own removals: a
/// link, a drive root, a `data` folder, a protected folder itself
/// (`protected`: the install/home and the game folder) or anything
/// inside a protected `data`, and any ancestor of a protected folder
/// are all refused. A link *inside* the cache is removed as a link,
/// never followed into its target.
pub fn clear_cache(dir: &Path, protected: &[PathBuf]) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(dir) else { return false };
    if !meta.is_dir() || meta.file_type().is_symlink() {
        return false;
    }
    let Ok(canon) = std::fs::canonicalize(dir) else { return false };
    if canon.parent().is_none() {
        return false;
    }
    if canon.file_name().is_some_and(|n| n.eq_ignore_ascii_case("data")) {
        return false;
    }
    for keep in protected {
        let Ok(keep) = std::fs::canonicalize(keep) else { continue };
        let data = keep.join("data");
        if canon == keep || keep.starts_with(&canon) || canon == data || canon.starts_with(&data) {
            return false;
        }
    }
    if let Ok(entries) = std::fs::read_dir(&canon) {
        for e in entries.flatten() {
            let p = e.path();
            let kind = e.file_type().ok();
            let _ = if kind.is_some_and(|t| t.is_dir() && !t.is_symlink()) {
                std::fs::remove_dir_all(&p)
            } else if kind.is_some_and(|t| t.is_symlink()) {
                // A junction refuses `remove_file`; `remove_dir`
                // takes the link itself, never the target's contents.
                std::fs::remove_dir(&p).or_else(|_| std::fs::remove_file(&p))
            } else {
                std::fs::remove_file(&p)
            };
        }
    }
    true
}

/// NVIDIA's shader heap for `clancy.exe` in MiB as `clancy.exe nv-profile` reads it (512, the
/// driver's, where no profile sets it); `None` where it cannot be asked.
pub fn nv_heap_mb(layer: &Layer) -> Option<u32> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new(&layer.exe).arg("nv-profile").creation_flags(CREATE_NO_WINDOW).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mb = text
        .split("shader heap ")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .and_then(|n| n.parse::<u32>().ok())
        .unwrap_or(512);
    Some(mb)
}

/// Whether `what` says the card stopped (device removed, a list that did not reset).
pub fn is_gpu_crash(what: &str) -> bool {
    let w = what.to_ascii_lowercase();
    w.contains("device removed") || w.contains("did not reset") || ["0x887a0005", "0x887a0006", "0x887a0007"].iter().any(|c| w.contains(c))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_crash_of_a_log() {
        let text = "unix time 100, process 1\nclancy: old\nunix time 200, process 2\nclancy: host GPU failure: device removed\n";
        assert_eq!(newest_in(text), Some(Crash { when: 200, what: "clancy: host GPU failure: device removed".into() }));
        assert!(is_gpu_crash("clancy: host GPU failure: device removed after 1 submissions"));
        assert!(is_gpu_crash("A instância (0x887A0005)"));
        assert!(!is_gpu_crash("clancy: unhandled exception 0xc0000005"));
    }

    #[test]
    fn tidy_restores_a_missing_file_from_its_old_and_clears_the_rest() {
        let dir = std::env::temp_dir().join(format!("bigbig-tidy-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let root = Root {
            dir: dir.clone(),
            layer: None,
            packaged: true,
            version: "V2.22".into(),
            display_version: "V2.22".into(),
        };
        // An update died mid-swap: the launcher is only its `.old`.
        std::fs::write(dir.join("BIGBIG.exe.old"), "launcher").unwrap();
        // The game is there, its `.old` is done with.
        std::fs::write(dir.join("bin").join("BigBig.exe"), "game").unwrap();
        std::fs::write(dir.join("bin").join("BigBig.exe.old"), "older game").unwrap();
        std::fs::write(dir.join("VERSION"), "V2.22").unwrap();
        std::fs::write(dir.join("VERSION.old"), "V2.21").unwrap();
        tidy(&root);
        assert_eq!(std::fs::read_to_string(dir.join("BIGBIG.exe")).unwrap(), "launcher");
        assert!(!dir.join("BIGBIG.exe.old").exists());
        assert_eq!(std::fs::read_to_string(dir.join("bin").join("BigBig.exe")).unwrap(), "game");
        assert!(!dir.join("bin").join("BigBig.exe.old").exists());
        assert!(!dir.join("VERSION.old").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_cache_refuses_root_data_and_protected_and_never_follows_a_link() {
        let dir = std::env::temp_dir().join(format!("bigbig-clearcache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let home = dir.join("home");
        let cache = home.join("cache");
        let data = home.join("data");
        let game = dir.join("game");
        for d in [&cache, &data, &game] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(cache.join("blob"), "x").unwrap();
        std::fs::write(data.join("save"), "keep").unwrap();
        std::fs::write(game.join("game.exe"), "keep").unwrap();
        let protected = vec![home.clone(), game.clone()];
        // A drive root, the data folder, a protected folder and an
        // ancestor of one are all refused, untouched.
        let root = Path::new("C:\\");
        assert!(!clear_cache(root, &protected));
        assert!(!clear_cache(&data, &protected));
        assert!(!clear_cache(&home, &protected));
        assert!(!clear_cache(&game, &protected));
        assert!(!clear_cache(&dir, &protected));
        assert!(data.join("save").is_file() && game.join("game.exe").is_file());
        // A junction inside the cache is removed as a link: its target
        // (outside the cache) keeps its files. Junctions need no
        // privilege; where even that fails, only this part is skipped.
        let outside = dir.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("keep"), "keep").unwrap();
        let link = cache.join("link");
        let made = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .is_ok_and(|o| o.status.success());
        assert!(clear_cache(&cache, &protected));
        assert!(!cache.join("blob").exists());
        assert!(outside.join("keep").is_file(), "the link target was followed");
        if made {
            assert!(!link.exists(), "the link itself stayed");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_minidump_plan_is_a_small_rotated_dump_in_the_logs() {
        let folder = Path::new(r"D:\BigBig\logs\dumps");
        let plan = minidump_plan(folder);
        assert_eq!(plan[0], ("DumpFolder", MinidumpValue::Text(r"D:\BigBig\logs\dumps".to_owned())));
        // 1 is WER's mini dump, never a full heap dump.
        assert_eq!(plan[1], ("DumpType", MinidumpValue::Number(1)));
        assert_eq!(plan[2], ("DumpCount", MinidumpValue::Number(MINIDUMPS_KEPT)));
        assert_eq!(
            minidump_key("BigBig.exe"),
            r"Software\Microsoft\Windows\Windows Error Reporting\LocalDumps\BigBig.exe"
        );
    }

    #[test]
    fn the_report_is_local_text_named_bigbig() {
        let c = Crash { when: 0, what: "clancy: unhandled exception 0x80000003".into() };
        let text = report_text(&c, "V2.5", "AMD Radeon RX 9070", 15.9, 47.8, "13/12/2026 19:00", Some(Path::new("C:\\x\\clancy-logs-1.zip")));
        assert!(text.contains("**BIGBIG** V2.5"), "{text}");
        assert!(text.contains("**GPU** AMD Radeon RX 9070 (16 GB)"), "{text}");
        assert!(text.contains("clancy-logs-1.zip"), "{text}");
        assert!(text.contains("public fork"), "{text}");
        assert!(!text.contains("github.com"), "{text}");
    }
}
