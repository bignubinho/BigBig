//! Where things are (the launcher's folder, the layer, the game), and the small system services
//! the launcher uses: whether the game runs, opening a folder or a page, message boxes, the
//! folder picker, local times.

use std::path::{Path, PathBuf};

/// The upstream Clancy repo this fork is based on (credit only: BIGBIG
/// donations and issues do not go there).
pub const REPO_URL: &str = "https://github.com/ka1qux/clancy-larp";

/// LivePix support page for BIGBIG, shown as the dock's support button
/// above PLAY. Never put a Pix key here; this is only the public page URL.
pub const DONATE_URL: &str = "https://livepix.gg/bignubinho";
pub const AGILITY_PAGE: &str = "https://www.nuget.org/packages/Microsoft.Direct3D.D3D12/1.620.2";
pub const FSR_PAGE: &str = "https://github.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/tree/main/Kits/FidelityFX/signedbin";
pub const DLSS_PAGE: &str = "https://github.com/NVIDIA/DLSS";
pub const STREAMLINE_PAGE: &str = "https://github.com/NVIDIA-RTX/Streamline/releases/tag/v2.14.16";
pub const SDL_PAGE: &str = "https://github.com/libsdl-org/SDL/releases/tag/release-3.4.22";
pub const XESS_PAGE: &str = "https://github.com/intel/xess/releases/tag/v3.0.2";
/// The third-party SpotifyRadio mod's releases (Jogo e Mod's optional radio card): the
/// launcher only points there, it bundles no installer and downloads nothing.
pub const SPOTIFY_RADIO_PAGE: &str = "https://github.com/alexguale0508/LARP-SpotifyRadio/releases";
/// Official releases of the loaders the radio mod needs (VISE, MIT; ViceHook, MIT)
/// and of YTMDesktop (GPL-3.0), the YouTube Music desktop source. The card only
/// points at the official pages: nothing is bundled or downloaded by BIGBIG, and
/// each installer runs with the game closed, with its own backup/restore.
pub const VISE_PAGE: &str = "https://github.com/letilav0/VISE/releases";
pub const VICEHOOK_PAGE: &str = "https://github.com/0x000NULL/vicehook/releases";
pub const YTMDESKTOP_PAGE: &str = "https://github.com/ytmdesktop/ytmdesktop/releases";
pub const GAME_EXE: &str = "game_scarlett_master.exe";
/// The launcher's own file name in a packaged folder (not `clancy.exe`: a process of that name
/// is the game to [`game_running`]).
pub const LAUNCHER_EXE: &str = "BIGBIG.exe";

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn wide_path(p: &Path) -> Vec<u16> {
    use std::os::windows::ffi::OsStrExt;
    p.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
}

/// The layer: `clancy.exe`, the folder its DLLs go to (`bin`), the replacement shaders of a
/// build tree, and the folder of its data, cache and logs.
#[derive(Clone, Debug)]
pub struct Layer {
    pub exe: PathBuf,
    pub bin: PathBuf,
    pub replace: Option<PathBuf>,
    pub home: PathBuf,
}

/// The launcher's folder and what is found from it.
#[derive(Clone, Debug)]
pub struct Root {
    pub dir: PathBuf,
    pub layer: Option<Layer>,
    /// A release folder (`bin\clancy.exe` beside the launcher): updates are offered.
    pub packaged: bool,
    pub version: String,
    /// The BIGBIG version shown in the header (`V2.1`), without the git
    /// describe that `VERSION` may carry after it for traceability.
    pub display_version: String,
}

/// The visible BIGBIG version from a `VERSION` line: its first token, with
/// one leading `v` removed only when the token is not already `V<major>.<minor>`.
pub fn display_version_of(version: &str) -> String {
    let first = version.trim().split_whitespace().next().unwrap_or_default();
    if first.starts_with('V') && first[1..].chars().next().is_some_and(|c| c.is_ascii_digit()) {
        first.to_owned()
    } else {
        first.trim_start_matches('v').to_owned()
    }
}

impl Root {
    pub fn find() -> Root {
        let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
        Root::at(&dir)
    }

    pub fn at(dir: &Path) -> Root {
        let packaged_exe = dir.join("bin").join("BigBig.exe");
        let (layer, packaged) = if packaged_exe.is_file() {
            (Some(Layer { exe: packaged_exe, bin: dir.join("bin"), replace: None, home: dir.to_path_buf() }), true)
        } else if dir.join("BigBig.exe").is_file() {
            // A build tree: the launcher beside clancy.exe in target\release.
            let target = dir.parent().unwrap_or(dir);
            let replace = target.join("shader-replace");
            (
                Some(Layer {
                    exe: dir.join("BigBig.exe"),
                    bin: dir.to_path_buf(),
                    replace: replace.is_dir().then_some(replace),
                    home: target.join("play"),
                }),
                false,
            )
        } else {
            (None, false)
        };
        let version = [dir.join("VERSION"), dir.join("..").join("..").join("VERSION"), dir.join("..").join("VERSION")]
            .iter()
            .find_map(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| t.lines().next().map(|l| l.trim().to_owned()))
            .filter(|v| !v.is_empty())
            .unwrap_or_else(|| "0.0.0".to_owned());
        let display_version = display_version_of(&version);
        Root { dir: dir.to_path_buf(), layer, packaged, version, display_version }
    }

    pub fn ini(&self) -> PathBuf {
        self.dir.join("launcher.ini")
    }
}

/// What the game folder holds of the game's executable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameExe {
    Ok,
    /// Under 1 MB: a placeholder.
    Empty(u64),
    /// Only in the cloud (OneDrive and the like): not on this PC.
    Cloud,
    Missing,
}

pub fn game_exe(dir: &str) -> GameExe {
    use windows_sys::Win32::Storage::FileSystem::{GetFileAttributesW, INVALID_FILE_ATTRIBUTES};
    let dir = dir.trim();
    if dir.is_empty() {
        return GameExe::Missing;
    }
    let exe = Path::new(dir).join(GAME_EXE);
    let Ok(meta) = std::fs::metadata(&exe) else { return GameExe::Missing };
    if !meta.is_file() {
        return GameExe::Missing;
    }
    // SAFETY: a terminated path.
    let attributes = unsafe { GetFileAttributesW(wide_path(&exe).as_ptr()) };
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x40000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
    if attributes != INVALID_FILE_ATTRIBUTES && attributes & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0 {
        return GameExe::Cloud;
    }
    if meta.len() < 1 << 20 {
        return GameExe::Empty(meta.len());
    }
    GameExe::Ok
}

/// `"N bytes"` under 1 KB, else `"N KB"` with thousands separators.
pub fn format_bytes(n: u64) -> String {
    if n < 1024 { format!("{n} bytes") } else { format!("{} KB", thousands(n / 1024, ',')) }
}

pub fn thousands(n: u64, sep: char) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(sep);
        }
        out.push(c);
    }
    out
}

/// The title id in the game folder's `MicrosoftGame.config` (8 hex digits, upper case).
pub fn title_id(game_dir: &str) -> Option<String> {
    let text = std::fs::read_to_string(Path::new(game_dir.trim()).join("MicrosoftGame.config")).ok()?;
    let at = text.find("<TitleId>")? + "<TitleId>".len();
    let end = text[at..].find("</TitleId>")? + at;
    let id = text[at..end].trim();
    (id.len() == 8 && id.bytes().all(|b| b.is_ascii_hexdigit())).then(|| id.to_ascii_uppercase())
}

/// The size of a folder's files, in MB (rounded).
pub fn folder_mb(dir: &Path) -> u64 {
    fn walk(d: &Path) -> u64 {
        let Ok(entries) = std::fs::read_dir(d) else { return 0 };
        entries
            .flatten()
            .map(|e| match e.file_type() {
                Ok(t) if t.is_dir() => walk(&e.path()),
                Ok(_) => e.metadata().map_or(0, |m| m.len()),
                Err(_) => 0,
            })
            .sum()
    }
    (walk(dir) + (1 << 19)) >> 20
}

/// Whether a process named `BigBig.exe` (the game) runs. The launcher
/// itself is `BIGBIG.exe` in the folder above the game's, so the names
/// collide on Windows, and the game's own helpers (`prepare-pipelines`,
/// `shader-key`, `settings-catalog`) are the same `bin\BigBig.exe` as
/// the game: neither a second launcher (this file or another copy's)
/// nor a helper is the game running. They are told apart by the
/// command line -- only `run` is the game ([`is_game_image`]). One
/// whose program and command line cannot be read counts as the game
/// (the safe side for an update).
pub fn game_running() -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    let me = std::env::current_exe().ok();
    let me = me.as_ref().map(|p| p.canonicalize().unwrap_or_else(|_| p.clone()));
    // SAFETY: a snapshot of our own, walked with a sized entry; each
    // process opened for a query only and closed; all handles closed.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more && !found {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            if entry.th32ProcessID != std::process::id()
                && String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case("BigBig.exe")
            {
                let mut image = None;
                let mut command = None;
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
                if !h.is_null() {
                    let mut buf = [0u16; 1024];
                    let mut n = buf.len() as u32;
                    if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) != 0 {
                        let path = PathBuf::from(String::from_utf16_lossy(&buf[..n as usize]));
                        image = Some(path.canonicalize().unwrap_or(path));
                    }
                    // SAFETY: a process opened for a query, not yet closed.
                    command = unsafe { command_line_of(h) };
                    CloseHandle(h);
                }
                found = is_game_image(image.as_deref(), me.as_deref(), command.as_deref());
            }
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
        found
    }
}

/// Whether a `BigBig.exe` process is the game. This launcher's own
/// file (`me`) never is. Otherwise a known command line decides:
/// `run ...` is the game; no subcommand (another copy's launcher) and
/// the helpers (`prepare-pipelines`, `shader-key`,
/// `settings-catalog`) are not. An unreadable command line counts as
/// the game (the safe side for an update).
fn is_game_image(image: Option<&Path>, me: Option<&Path>, command_line: Option<&str>) -> bool {
    if let (Some(image), Some(me)) = (image, me) && image == me {
        return false;
    }
    is_game_command_line(command_line)
}

/// Whether a command line is the game's (`run ...`); an unreadable
/// one counts as the game.
fn is_game_command_line(command_line: Option<&str>) -> bool {
    match command_line {
        Some(line) => first_argument(line) == Some("run"),
        None => true,
    }
}

/// The first argument after the program in a command line, quoted
/// program or not (`"C:\BIGBIG\bin\BigBig.exe" run ...`).
fn first_argument(command_line: &str) -> Option<&str> {
    let s = command_line.trim_start();
    let rest = if let Some(quoted) = s.strip_prefix('"') {
        &quoted[quoted.find('"')? + 1..]
    } else {
        match s.find(char::is_whitespace) {
            Some(at) => &s[at..],
            None => return None,
        }
    };
    rest.split_whitespace().next()
}

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationProcess(
        process: *mut std::ffi::c_void,
        class: i32,
        info: *mut std::ffi::c_void,
        length: u32,
        returned: *mut u32,
    ) -> i32;
}

/// A process's command line (`ProcessCommandLineInformation`, the
/// query a limited-information handle allows), or `None` where it
/// cannot be read.
///
/// # Safety
/// `process` is a live process handle opened for a query.
unsafe fn command_line_of(process: *mut std::ffi::c_void) -> Option<String> {
    const PROCESS_COMMAND_LINE_INFORMATION: i32 = 60;
    let mut needed = 0u32;
    // SAFETY: the caller's handle; a null buffer only asks the size.
    unsafe {
        NtQueryInformationProcess(process, PROCESS_COMMAND_LINE_INFORMATION, std::ptr::null_mut(), 0, &mut needed);
    }
    if needed > 1 << 16 {
        return None;
    }
    // No size given back: a fixed room a command line fits in, and
    // the second call's own answer decides.
    let room = if needed == 0 { 8192 } else { needed };
    let mut buf = vec![0u16; (room as usize).div_ceil(2)];
    let mut returned = 0u32;
    // SAFETY: the caller's handle; `buf` holds `room` bytes.
    let status = unsafe {
        NtQueryInformationProcess(process, PROCESS_COMMAND_LINE_INFORMATION, buf.as_mut_ptr().cast(), room, &mut returned)
    };
    if status < 0 || buf.len() < size_of::<usize>() {
        return None;
    }
    // A UNICODE_STRING at the buffer's start: its length in bytes,
    // then (after the padding a pointer needs) where the text is.
    let length = buf[0] as usize;
    // SAFETY: `buf` is at least a pointer wide past the length, and
    // the pointer read is only used inside the checks below.
    let buffer = unsafe {
        std::ptr::read_unaligned(buf.as_ptr().cast::<u8>().add(size_of::<usize>()).cast::<*const u16>())
    };
    let base = buf.as_ptr() as usize;
    let at = buffer as usize;
    if length % 2 != 0 || at < base || at + length > base + buf.len() * 2 {
        return None;
    }
    // SAFETY: the text lies inside `buf`, `length` bytes of it.
    let chars = unsafe { std::slice::from_raw_parts(buffer, length / 2) };
    Some(String::from_utf16_lossy(chars))
}

/// The process ids of the running `clancy.exe` processes whose program is `exe` (this folder's
/// game): a session that did not close keeps its files open, and a second game started over it
/// fails (the files in use).
pub fn game_processes_of(exe: &Path) -> Vec<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    let want = exe.canonicalize().unwrap_or_else(|_| exe.to_path_buf());
    let mut found = Vec::new();
    // SAFETY: a snapshot of our own, walked with a sized entry; each process opened for a query
    // only and closed; all handles closed at the end.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            if String::from_utf16_lossy(&entry.szExeFile[..len]).eq_ignore_ascii_case("BigBig.exe") {
                let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
                if !h.is_null() {
                    let mut buf = [0u16; 1024];
                    let mut n = buf.len() as u32;
                    if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) != 0 {
                        let path = PathBuf::from(String::from_utf16_lossy(&buf[..n as usize]));
                        // This folder's game, not its prepare/shader
                        // helper of the same file: only `run` counts.
                        // SAFETY: a process opened for a query, not yet closed.
                        let command = unsafe { command_line_of(h) };
                        if path.canonicalize().unwrap_or(path) == want && is_game_command_line(command.as_deref()) {
                            found.push(entry.th32ProcessID);
                        }
                    }
                    CloseHandle(h);
                }
            }
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
    }
    found
}

/// Ends the processes `pids` and waits (up to 5 s each) until they are gone; the ones that could
/// not be ended.
pub fn end_processes(pids: &[u32]) -> Vec<u32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject};
    let mut left = Vec::new();
    for &pid in pids {
        // SAFETY: a process opened to end it and wait for it, closed after.
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, 0, pid);
            if h.is_null() {
                left.push(pid);
                continue;
            }
            let ended = TerminateProcess(h, 1) != 0 && WaitForSingleObject(h, 5000) == 0;
            CloseHandle(h);
            if !ended {
                left.push(pid);
            }
        }
    }
    left
}

/// Windows' GPU timeout, `TdrDelay` (seconds), as the registry has it now: `None` where it is not
/// set (Windows' default, 2 s). Read with no rights needed; Windows uses a change after a restart.
pub fn tdr_delay() -> Option<u32> {
    use windows_sys::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD, RegGetValueW};
    let (key, name) = (wide(r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers"), wide("TdrDelay"));
    let mut value = 0u32;
    let mut size = size_of::<u32>() as u32;
    // SAFETY: terminated strings; a DWORD's room, its size given.
    let status = unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, key.as_ptr(), name.as_ptr(), RRF_RT_REG_DWORD, std::ptr::null_mut(), (&raw mut value).cast(), &mut size)
    };
    (status == 0).then_some(value)
}

/// Runs `exe` with `args` as Administrator (Windows asks the user), with no window, and waits for
/// it: its exit code, or `None` where it did not run (the question declined, or no program).
pub fn run_elevated(exe: &Path, args: &str) -> Option<u32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
    use windows_sys::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
    let (verb, file, params) = (wide("runas"), wide(&exe.display().to_string()), wide(args));
    let dir = exe.parent().map(|d| wide(&d.display().to_string()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: verb.as_ptr(),
        lpFile: file.as_ptr(),
        lpParameters: params.as_ptr(),
        lpDirectory: dir.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
        nShow: SW_HIDE,
        ..Default::default()
    };
    // SAFETY: a sized structure of terminated strings that outlive the call; the process handle
    // it gives is waited on and closed.
    unsafe {
        if ShellExecuteExW(&mut info) == 0 || info.hProcess.is_null() {
            return None;
        }
        WaitForSingleObject(info.hProcess, INFINITE);
        let mut code = 1u32;
        GetExitCodeProcess(info.hProcess, &mut code);
        CloseHandle(info.hProcess);
        Some(code)
    }
}

/// Opens `target` (a page's address, a folder) the way Explorer would.
pub fn open(target: &str) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let (verb, what) = (wide("open"), wide(target));
    // SAFETY: terminated strings.
    unsafe { ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), what.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL) };
}

/// An Explorer window with `file` selected.
pub fn show_in_folder(file: &Path) {
    let _ = std::process::Command::new("explorer.exe").arg(format!("/select,{}", file.display())).spawn();
}

/// The buttons of a message box.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Ok,
    YesNo,
}

/// The mark of a dialog (shown in the launcher's window).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Info,
    Question,
    Warning,
    Error,
}

/// The folder the user picks (Windows' folder dialog), starting at `start` if it exists.
/// The shader cache's folder: the one chosen in the launcher (Tools), else `cache` in Clancy's.
pub fn cache_dir(home: &Path, chosen: &str) -> PathBuf {
    let chosen = chosen.trim().trim_end_matches('\\');
    if chosen.is_empty() { home.join("cache") } else { PathBuf::from(chosen) }
}

/// Moves the cache's contents from `from` into `to` (made if missing): each entry renamed, or
/// copied and then deleted when it is on another drive. `progress` gets the megabytes done.
pub fn move_cache(from: &Path, to: &Path, progress: &crate::services::Progress) -> std::io::Result<()> {
    fn copy_tree(from: &Path, to: &Path, done: &mut u64, progress: &crate::services::Progress) -> std::io::Result<()> {
        std::fs::create_dir_all(to)?;
        for e in std::fs::read_dir(from)? {
            let e = e?;
            let (src, dst) = (e.path(), to.join(e.file_name()));
            if e.file_type()?.is_dir() {
                copy_tree(&src, &dst, done, progress)?;
            } else {
                *done += std::fs::copy(&src, &dst)?;
                if let Ok(mut p) = progress.lock() {
                    *p = format!("{} MB", *done >> 20);
                }
            }
        }
        Ok(())
    }
    std::fs::create_dir_all(to)?;
    let mut done = 0u64;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if dst.exists() {
            // Already there (a cache folder chosen again): folders merge
            // and a file of the same name is the same shader, so the move
            // still completes instead of silently leaving the old behind.
            if e.file_type()?.is_dir() && dst.is_dir() {
                move_cache(&src, &dst, progress)?;
                let _ = std::fs::remove_dir(&src);
            } else if !e.file_type()?.is_dir() {
                std::fs::remove_file(&src)?;
            }
            continue;
        }
        if std::fs::rename(&src, &dst).is_err() {
            // Another drive: copied whole, then the original deleted.
            if e.file_type()?.is_dir() {
                copy_tree(&src, &dst, &mut done, progress)?;
                std::fs::remove_dir_all(&src)?;
            } else {
                done += std::fs::copy(&src, &dst)?;
                std::fs::remove_file(&src)?;
            }
        }
    }
    Ok(())
}

/// Whether one folder is the other or inside it (a cache moved into itself).
pub fn nested(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().to_lowercase().trim_end_matches('\\').replace('/', "\\") + "\\";
    let (a, b) = (norm(a), norm(b));
    a.starts_with(&b) || b.starts_with(&a)
}

pub fn pick_folder(title: &str, start: &str, new_folder: bool) -> Option<PathBuf> {
    use windows_sys::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree};
    use windows_sys::Win32::UI::Shell::{
        BIF_NEWDIALOGSTYLE, BIF_NONEWFOLDERBUTTON, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW,
    };
    unsafe extern "system" fn callback(hwnd: windows_sys::Win32::Foundation::HWND, msg: u32, _l: isize, data: isize) -> i32 {
        const BFFM_INITIALIZED: u32 = 1;
        const BFFM_SETSELECTIONW: u32 = 0x0400 + 103;
        if msg == BFFM_INITIALIZED && data != 0 {
            // SAFETY: the dialog's window and the start path `pick_folder` keeps alive.
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW(hwnd, BFFM_SETSELECTIONW, 1, data) };
        }
        0
    }
    let title = wide(title);
    let start_w = wide(start.trim());
    let has_start = !start.trim().is_empty() && Path::new(start.trim()).is_dir();
    // SAFETY: COM for this thread (already so where the window's library made it); a dialog
    // with terminated strings that live through it; the list it returns freed once.
    unsafe {
        CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED as u32);
        let info = BROWSEINFOW {
            // No owner: it runs on a thread of its own, the launcher's window going on.
            hwndOwner: std::ptr::null_mut(),
            pidlRoot: std::ptr::null_mut(),
            pszDisplayName: std::ptr::null_mut(),
            lpszTitle: title.as_ptr(),
            ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | if new_folder { 0 } else { BIF_NONEWFOLDERBUTTON },
            lpfn: Some(callback),
            lParam: if has_start { start_w.as_ptr() as isize } else { 0 },
            iImage: 0,
        };
        let list = SHBrowseForFolderW(&info);
        if list.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let ok = SHGetPathFromIDListW(list, buf.as_mut_ptr()) != 0;
        CoTaskMemFree(list as *const _);
        if !ok {
            return None;
        }
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let path = String::from_utf16_lossy(&buf[..len]);
        Some(PathBuf::from(path.trim_end_matches('\\')))
    }
}

/// A Unix time as the user's short date and time (as .NET's `g` format gives it).
pub fn local_time(unix: i64) -> String {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::Globalization::{DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let ticks = (unix.max(0) as u64 + 11_644_473_600) * 10_000_000;
    let ft = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: sized structures; the user's locale by a null name.
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc) == 0 || SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) == 0 {
            return unix.to_string();
        }
        let mut date = [0u16; 64];
        let mut time = [0u16; 64];
        let nd = GetDateFormatEx(std::ptr::null(), DATE_SHORTDATE, &local, std::ptr::null(), date.as_mut_ptr(), 64, std::ptr::null());
        let nt = GetTimeFormatEx(std::ptr::null(), TIME_NOSECONDS, &local, std::ptr::null(), time.as_mut_ptr(), 64);
        if nd <= 1 || nt <= 1 {
            return unix.to_string();
        }
        format!("{} {}", String::from_utf16_lossy(&date[..nd as usize - 1]), String::from_utf16_lossy(&time[..nt as usize - 1]))
    }
}

/// Seconds since 1970 now.
pub fn unix_now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// The local time now as `yyyyMMdd-HHmmss` (a metrics file's name).
pub fn stamp_now() -> String {
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    // SAFETY: a sized structure.
    unsafe { GetLocalTime(&mut t) };
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_header_version_is_bigbigs_without_the_describe() {
        assert_eq!(display_version_of("V2.1 (v1.8.3-29-gee09c07)"), "V2.1");
        assert_eq!(display_version_of("V2.1"), "V2.1");
        assert_eq!(display_version_of("v1.8.3"), "1.8.3");
    }
    #[test]
    fn bytes_and_thousands() {
        assert_eq!(format_bytes(512), "512 bytes");
        assert_eq!(format_bytes(5 * 1024 * 1024), "5,120 KB");
        assert_eq!(thousands(1234567, '.'), "1.234.567");
    }

    #[test]
    fn the_game_folder_states() {
        let dir = std::env::temp_dir().join(format!("clancy-launcher-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let d = dir.to_string_lossy().to_string();
        assert_eq!(game_exe(""), GameExe::Missing);
        assert_eq!(game_exe(&d), GameExe::Missing);
        std::fs::write(dir.join(GAME_EXE), b"tiny").unwrap();
        assert_eq!(game_exe(&d), GameExe::Empty(4));
        std::fs::write(dir.join("MicrosoftGame.config"), "<Game><TitleId> 7952987a </TitleId></Game>").unwrap();
        assert_eq!(title_id(&d).as_deref(), Some("7952987A"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod cache_folder_tests {
    use super::*;

    #[test]
    fn the_cache_folder_is_clancys_unless_one_is_chosen() {
        let home = Path::new("C:\\Clancy");
        assert_eq!(cache_dir(home, ""), PathBuf::from("C:\\Clancy\\cache"));
        assert_eq!(cache_dir(home, "  D:\\Shaders\\ "), PathBuf::from("D:\\Shaders"));
    }

    #[test]
    fn a_folder_inside_the_other_is_refused() {
        assert!(nested(Path::new("C:\\Clancy\\cache"), Path::new("C:\\Clancy\\cache\\new")));
        assert!(nested(Path::new("D:\\X"), Path::new("d:\\x\\")));
        assert!(!nested(Path::new("C:\\Clancy\\cache"), Path::new("C:\\Clancy\\cache2")));
        assert!(!nested(Path::new("C:\\Clancy\\cache"), Path::new("D:\\Shaders")));
    }

    #[test]
    fn a_cache_moves_whole() {
        let base = std::env::temp_dir().join(format!("clancy-move-{}", std::process::id()));
        let (from, to) = (base.join("a"), base.join("b"));
        std::fs::create_dir_all(from.join("sub")).unwrap();
        std::fs::write(from.join("x.bin"), b"12345").unwrap();
        std::fs::write(from.join("sub").join("y.bin"), b"67").unwrap();
        let progress: crate::services::Progress = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        move_cache(&from, &to, &progress).unwrap();
        assert_eq!(std::fs::read(to.join("x.bin")).unwrap(), b"12345");
        assert_eq!(std::fs::read(to.join("sub").join("y.bin")).unwrap(), b"67");
        assert!(!from.join("x.bin").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_cache_move_merges_into_what_is_already_there() {
        let base = std::env::temp_dir().join(format!("clancy-move-merge-{}", std::process::id()));
        let (from, to) = (base.join("a"), base.join("b"));
        std::fs::create_dir_all(from.join("sub")).unwrap();
        std::fs::create_dir_all(to.join("sub")).unwrap();
        std::fs::write(from.join("sub").join("new.bin"), b"new").unwrap();
        std::fs::write(from.join("sub").join("same.bin"), b"same").unwrap();
        std::fs::write(to.join("sub").join("same.bin"), b"same").unwrap();
        std::fs::write(to.join("sub").join("kept.bin"), b"kept").unwrap();
        let progress: crate::services::Progress = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
        move_cache(&from, &to, &progress).unwrap();
        assert_eq!(std::fs::read(to.join("sub").join("new.bin")).unwrap(), b"new");
        assert_eq!(std::fs::read(to.join("sub").join("kept.bin")).unwrap(), b"kept");
        assert!(!from.join("sub").exists(), "nothing left behind");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn a_second_launcher_is_not_the_game_running() {
        let me = Path::new(r"C:\BIGBIG\BIGBIG.exe");
        let game = Path::new(r"C:\BIGBIG\bin\BigBig.exe");
        assert!(!is_game_image(Some(me), Some(me), None));
        assert!(is_game_image(Some(game), Some(me), None), "unreadable counts as the game");
        assert!(is_game_image(None, Some(me), None), "unreadable counts as the game");
        // The game itself, quoted program with spaces and all.
        assert!(is_game_image(Some(game), Some(me), Some(r#""C:\BIGBIG\bin\BigBig.exe" run "D:\Game\game.exe" --execute"#)));
        assert!(is_game_image(Some(game), Some(me), Some(r"C:\BIGBIG\bin\BigBig.exe run D:\Game\game.exe")));
        // Its helpers of the same file are not the game running: a
        // preparation left going must not say the game is open.
        for helper in ["prepare-pipelines", "shader-key", "settings-catalog"] {
            let line = format!(r#""C:\BIGBIG\bin\BigBig.exe" {helper} "D:\Game\game.exe""#);
            assert!(!is_game_image(Some(game), Some(me), Some(&line)), "{helper}");
        }
        // Another copy's launcher (a different folder, no subcommand).
        let other = Path::new(r"D:\Downloads\BIGBIG\BIGBIG.exe");
        assert!(!is_game_image(Some(other), Some(me), Some(r#""D:\Downloads\BIGBIG\BIGBIG.exe""#)));
        assert!(!is_game_image(Some(other), Some(me), Some(r"D:\Downloads\BIGBIG\BIGBIG.exe --lang pt")));
    }
}
