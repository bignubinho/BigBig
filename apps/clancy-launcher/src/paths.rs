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
/// The game's file name in a packaged folder (`bin\BigBig.exe`).
pub const GAME_LAYER_EXE: &str = "BigBig.exe";
/// The internal build names (Cargo `[[bin]]`): distinct on NTFS, unlike
/// `BIGBIG.exe`/`BigBig.exe`, which are one file in a flat folder. The
/// package step renames them to the packaged names above.
pub const BUILD_LAUNCHER_EXE: &str = "bigbig-launcher.exe";
pub const BUILD_GAME_EXE: &str = "bigbig-game.exe";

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
        let own = std::env::current_exe().ok();
        let dir = own.as_ref().and_then(|e| e.parent().map(Path::to_path_buf)).unwrap_or_else(|| PathBuf::from("."));
        Root::at_own(&dir, own.as_deref())
    }

    pub fn at(dir: &Path) -> Root {
        Root::at_own(dir, None)
    }

    /// The layer beside a launcher in `dir`, where `own` is the launcher's
    /// own file. A packaged folder has `bin\BigBig.exe`; a build tree has
    /// the internal names side by side (`bigbig-launcher.exe` +
    /// `bigbig-game.exe` in `target\release`). A flat legacy `BigBig.exe`
    /// beside the launcher is the game only where it is not the launcher
    /// itself: on NTFS `BIGBIG.exe` and `BigBig.exe` are the same file, so
    /// a stale flat exe must never be mistaken for (or run as) the game.
    pub fn at_own(dir: &Path, own: Option<&Path>) -> Root {
        let packaged_exe = dir.join("bin").join(GAME_LAYER_EXE);
        let build_exe = dir.join(BUILD_GAME_EXE);
        let flat_exe = dir.join(GAME_LAYER_EXE);
        let flat_is_own = own.is_some_and(|own| same_image(own, &flat_exe));
        let (layer, packaged) = if packaged_exe.is_file() {
            (Some(Layer { exe: packaged_exe, bin: dir.join("bin"), replace: None, home: dir.to_path_buf() }), true)
        } else if build_exe.is_file() || (flat_exe.is_file() && !flat_is_own) {
            // A build tree: the launcher beside the game in target\release.
            let exe = if build_exe.is_file() { build_exe } else { flat_exe };
            let target = dir.parent().unwrap_or(dir);
            let replace = target.join("shader-replace");
            (
                Some(Layer {
                    exe,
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

/// A Windows message box, for a `--play` failure with no console to print
/// to (a shortcut): the error is seen, never swallowed by the GUI subsystem.
pub fn message_box(title: &str, text: &str, error: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_ICONINFORMATION, MB_OK, MessageBoxW};
    let kind = if error { MB_ICONERROR } else { MB_ICONINFORMATION };
    // SAFETY: two terminated wide strings, no owner window.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide(title).as_ptr(), MB_OK | kind);
    }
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

/// A `BigBig.exe` process the launcher found running, for messages that
/// must say which process they mean (a bare "the game is open" cannot be
/// told apart from a helper child, a second launcher in another folder,
/// or a process whose image cannot be read).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProcInfo {
    pub pid: u32,
    /// The process's program, `None` where it could not be read.
    pub image: Option<PathBuf>,
}

impl ProcInfo {
    /// A technical suffix for a translated message (no new i18n keys):
    /// `(PID 1234 — D:\...\bin\BigBig.exe)`, or the unreadable form.
    pub fn describe(&self) -> String {
        match &self.image {
            Some(image) => format!("(PID {} — {})", self.pid, image.display()),
            None => format!("(PID {} — imagem ilegível / image unreadable)", self.pid),
        }
    }
}

/// What a `BigBig.exe`-named process is, as [`classify`] decides it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ProcKind {
    /// This very process.
    Own,
    /// A helper child this launcher spawned and registered
    /// ([`register_helper`], e.g. `prepare-pipelines`): same image as
    /// the game, but ours, so it never counts as the game.
    Helper,
    /// The launcher's own file (`me`): a second launcher open.
    Launcher,
    /// This folder's game (`layer`).
    GameHere,
    /// A `BigBig.exe` somewhere else (another install, or the game of a
    /// folder this launcher does not know): counts as the game.
    OtherBigBig,
    /// Its program could not be read: counts as the game (the safe side
    /// for an update, whose exe swap must not run under a live game).
    Unreadable,
    /// Not a `BigBig.exe` at all any more (the pid was recycled between
    /// the snapshot and the open), or already gone: never counts, and
    /// is never ended.
    Ignored,
}

/// A process's program as read back from Windows.
#[derive(Clone, Debug, PartialEq, Eq)]
enum ProcImage {
    Image(PathBuf),
    Unreadable,
    Gone,
}

/// Whether two paths name the same file, as Windows sees it: the
/// verbatim prefix `canonicalize` adds (`\\?\`, `\\?\UNC\`) stripped,
/// separators unified, case ignored. Plain `Path` equality called the
/// same launcher file a different program whenever one side had
/// canonicalized and the other had fallen back to the raw path.
fn same_image(a: &Path, b: &Path) -> bool {
    fn norm(p: &Path) -> String {
        let s = p.to_string_lossy().replace('/', "\\");
        let s = if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            format!(r"\\{rest}")
        } else if let Some(rest) = s.strip_prefix(r"\\?\") {
            rest.to_owned()
        } else {
            s
        };
        s.trim_end_matches('\\').to_ascii_lowercase()
    }
    norm(a) == norm(b)
}

/// The one classifier both detectors share. `me` is this launcher's own
/// file, `layer` this folder's game exe where the caller knows it
/// (`game_running` does not need it: `GameHere` and `OtherBigBig` both
/// count). In a flat build tree `me` and `layer` are the same file and
/// a second launcher is indistinguishable from the game; the game
/// wins there (the safe side), only our own pid is exempt.
fn classify(
    pid: u32,
    own_pid: u32,
    helper: bool,
    command: Option<&str>,
    image: &ProcImage,
    me: Option<&Path>,
    layer: Option<&Path>,
) -> ProcKind {
    if pid == own_pid {
        return ProcKind::Own;
    }
    if helper {
        return ProcKind::Helper;
    }
    match image {
        ProcImage::Gone => ProcKind::Ignored,
        ProcImage::Unreadable => ProcKind::Unreadable,
        ProcImage::Image(image) => {
            let named = image.file_name().is_some_and(|n| {
                let n = n.to_string_lossy();
                n.eq_ignore_ascii_case(GAME_LAYER_EXE) || n.eq_ignore_ascii_case(BUILD_GAME_EXE)
            });
            if !named {
                // The pid was recycled: whatever runs there now is not
                // ours to count or to end.
                ProcKind::Ignored
            } else if command.is_some() && !is_game_command_line(command) {
                // A known command line that is not `run`: an orphaned
                // helper (`prepare-pipelines` of an earlier launcher) or
                // another copy's launcher. Neither is the game running.
                ProcKind::Helper
            } else if layer.is_some_and(|layer| same_image(image, layer)) {
                ProcKind::GameHere
            } else if me.is_some_and(|me| same_image(image, me)) {
                ProcKind::Launcher
            } else {
                ProcKind::OtherBigBig
            }
        }
    }
}

/// Helper children this launcher spawned (`prepare-pipelines`): their
/// image is the game's, so without this registry the detectors called
/// our own child "the game is open" for as long as it ran — and for
/// good if it was orphaned by a crash, with no window to show for it.
/// An orphan of an earlier launcher is not registered here and still
/// counts, but the message now names its pid and path.
static HELPER_PIDS: std::sync::Mutex<Option<std::collections::HashSet<u32>>> =
    std::sync::Mutex::new(None);

/// Registers `pid` as our helper until the guard is dropped.
pub fn register_helper(pid: u32) -> HelperGuard {
    let mut helpers = HELPER_PIDS.lock().unwrap_or_else(|e| e.into_inner());
    helpers.get_or_insert_with(Default::default).insert(pid);
    HelperGuard(pid)
}

/// See [`register_helper`].
pub struct HelperGuard(u32);

impl Drop for HelperGuard {
    fn drop(&mut self) {
        let mut helpers = HELPER_PIDS.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(helpers) = helpers.as_mut() {
            helpers.remove(&self.0);
        }
    }
}

/// Whether a `BigBig.exe` process is the game. This launcher's own
/// file (`me`) never is. Otherwise a known command line decides:
/// `run ...` is the game; no subcommand (another copy's launcher) and
/// the helpers (`prepare-pipelines`, `shader-key`,
/// `settings-catalog`) are not. An unreadable command line counts as
/// the game (the safe side for an update).
#[cfg(test)]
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

fn is_helper(pid: u32) -> bool {
    HELPER_PIDS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|helpers| helpers.contains(&pid))
}

/// This launcher's own file, canonicalized where it can be.
fn own_image() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()
        .map(|p| p.canonicalize().unwrap_or(p))
}

/// The program of process `pid`. `ERROR_INVALID_PARAMETER` (87) is a
/// process that is already gone (it died between the snapshot and the
/// open); anything else unreadable keeps the safe side. The image
/// buffer grows once instead of failing on a path over 1023 units.
fn image_of(pid: u32) -> ProcImage {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    const GONE: u32 = 87; // ERROR_INVALID_PARAMETER
    const TOO_SMALL: u32 = 122; // ERROR_INSUFFICIENT_BUFFER
    // SAFETY: a process opened for a query only, closed on every path;
    // the error read before the close that would overwrite it.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return if GetLastError() == GONE {
                ProcImage::Gone
            } else {
                ProcImage::Unreadable
            };
        }
        let mut image = ProcImage::Unreadable;
        for size in [1024usize, 32768] {
            let mut buf = vec![0u16; size];
            let mut n = size as u32;
            if QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut n) != 0 {
                let path = PathBuf::from(String::from_utf16_lossy(&buf[..n as usize]));
                image = ProcImage::Image(path.canonicalize().unwrap_or(path));
                break;
            }
            match GetLastError() {
                GONE => {
                    image = ProcImage::Gone;
                    break;
                }
                TOO_SMALL => continue,
                _ => break,
            }
        }
        CloseHandle(h);
        image
    }
}

/// The command line of process `pid`, where it can be read.
fn command_of(pid: u32) -> Option<String> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: a process opened for a query only and closed.
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let command = command_line_of(h);
        CloseHandle(h);
        command
    }
}

/// The pids of every process named `BigBig.exe` (the game and the
/// launcher collide on that name: `BIGBIG.exe` above `bin\BigBig.exe`).
fn bigbig_pids() -> Vec<u32> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
        TH32CS_SNAPPROCESS,
    };
    let mut pids = Vec::new();
    // SAFETY: a snapshot of our own, walked with a sized entry and closed.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return pids;
        }
        let mut entry =
            PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if name.eq_ignore_ascii_case(GAME_LAYER_EXE) || name.eq_ignore_ascii_case(BUILD_GAME_EXE) {

                pids.push(entry.th32ProcessID);
            }
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
    }
    pids
}

/// The first process that counts as the game running, named: not this
/// launcher, not a registered helper, not a second launcher of this
/// very file. One whose program cannot be read counts (the safe side
/// for an update); one already gone, or recycled into another program,
/// does not.
pub fn game_running_info() -> Option<ProcInfo> {
    let me = own_image();
    let own = std::process::id();
    for pid in bigbig_pids() {
        let image = image_of(pid);
        let command = command_of(pid);
        let kind = classify(pid, own, is_helper(pid), command.as_deref(), &image, me.as_deref(), None);
        if matches!(kind, ProcKind::GameHere | ProcKind::OtherBigBig | ProcKind::Unreadable) {
            return Some(ProcInfo {
                pid,
                image: match image {
                    ProcImage::Image(path) => Some(path),
                    _ => None,
                },
            });
        }
    }
    None
}

/// Whether a process that counts as the game runs ([`game_running_info`]).
pub fn game_running() -> bool {
    game_running_info().is_some()
}

/// The process ids of the running game processes whose program is `exe`
/// (this folder's game): a session that did not close keeps its files
/// open, and a second game started over it fails (the files in use).
/// This launcher itself and its registered helpers never count, even
/// where they share the game's file (a flat build tree).
pub fn game_processes_of(exe: &Path) -> Vec<u32> {
    let me = own_image();
    let own = std::process::id();
    bigbig_pids()
        .into_iter()
        .filter(|&pid| {
            let command = command_of(pid);
            classify(pid, own, is_helper(pid), command.as_deref(), &image_of(pid), me.as_deref(), Some(exe))
                == ProcKind::GameHere
        })
        .collect()
}

/// Ends the processes `pids` and waits (up to 5 s each) until they are
/// gone; the ones that could not be ended. Each pid is revalidated
/// first: one whose program is no longer a `BigBig.exe` other than this
/// launcher (recycled while the dialog waited, already gone, or now
/// unreadable) is left alone and reported, never terminated blind.
pub fn end_processes(pids: &[u32]) -> Vec<u32> {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
        WaitForSingleObject,
    };
    let me = own_image();
    let own = std::process::id();
    let mut left = Vec::new();
    for &pid in pids {
        let command = command_of(pid);
        let kind = classify(pid, own, is_helper(pid), command.as_deref(), &image_of(pid), me.as_deref(), None);
        if !matches!(kind, ProcKind::GameHere | ProcKind::OtherBigBig) {
            left.push(pid);
            continue;
        }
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
        // The classifier table (V2.24): who counts as the game, who does
        // not, and who is never ended. Pure: literal paths, no processes.
        let me = Path::new(r"D:\canct\BigBig\BIGBIG.exe");
        let layer = Path::new(r"D:\canct\BigBig\bin\BigBig.exe");
        let img = |p: &str| ProcImage::Image(PathBuf::from(p));
        let kind = |pid, helper, image: &ProcImage, me, layer| {
            classify(pid, 100, helper, None, image, me, layer)
        };
        // This process, even where it shares the game's file (flat tree).
        assert_eq!(kind(100, false, &img(r"D:\canct\BigBig\bin\BigBig.exe"), Some(me), Some(layer)), ProcKind::Own);
        // Our registered prepare-pipelines child: the game's image, not the game.
        assert_eq!(kind(101, true, &img(r"D:\canct\BigBig\bin\BigBig.exe"), Some(me), Some(layer)), ProcKind::Helper);
        // A second launcher of this very file, verbatim prefix and case aside.
        assert_eq!(kind(102, false, &img(r"\\?\d:\CANCT\bigbig\bigbig.exe"), Some(me), Some(layer)), ProcKind::Launcher);
        // A launcher (or game) of another folder counts as the game.
        assert_eq!(kind(103, false, &img(r"C:\Users\x\Downloads\BIGBIG.exe"), Some(me), Some(layer)), ProcKind::OtherBigBig);
        // This folder's game.
        assert_eq!(kind(104, false, &img(r"D:\canct\BigBig\bin\BigBig.exe"), Some(me), Some(layer)), ProcKind::GameHere);
        // Unreadable keeps the safe side; gone and recycled never count.
        assert_eq!(kind(105, false, &ProcImage::Unreadable, Some(me), Some(layer)), ProcKind::Unreadable);
        assert_eq!(kind(106, false, &ProcImage::Gone, Some(me), Some(layer)), ProcKind::Ignored);
        assert_eq!(kind(107, false, &img(r"C:\Windows\explorer.exe"), Some(me), Some(layer)), ProcKind::Ignored);
        // No `me` to compare against: the game's image still counts.
        assert_eq!(kind(108, false, &img(r"D:\canct\BigBig\bin\BigBig.exe"), None, Some(layer)), ProcKind::GameHere);
        assert_eq!(kind(109, false, &img(r"D:\elsewhere\BigBig.exe"), None, None), ProcKind::OtherBigBig);
        // An orphaned helper of an earlier launcher: known command line,
        // not `run`, so it never says the game is open.
        assert_eq!(
            classify(110, 100, false, Some(r#""D:\canct\BigBig\bin\BigBig.exe" prepare-pipelines"#), &img(r"D:\canct\BigBig\bin\BigBig.exe"), Some(me), Some(layer)),
            ProcKind::Helper
        );
        // The game itself by command line still counts.
        assert_eq!(
            classify(111, 100, false, Some(r#""D:\canct\BigBig\bin\BigBig.exe" run "D:\Game\game.exe""#), &img(r"D:\canct\BigBig\bin\BigBig.exe"), Some(me), Some(layer)),
            ProcKind::GameHere
        );
    }

    #[test]
    fn same_image_ignores_case_and_the_verbatim_prefix() {
        assert!(same_image(
            Path::new(r"\\?\D:\canct\BigBig\BIGBIG.exe"),
            Path::new(r"d:\CANCT\bigbig\bigbig.exe")
        ));
        assert!(!same_image(
            Path::new(r"\\?\D:\canct\BigBig\BIGBIG.exe"),
            Path::new(r"D:\canct\BigBig\bin\BigBig.exe")
        ));
        assert!(same_image(
            Path::new(r"\\?\UNC\server\share\BigBig.exe"),
            Path::new(r"\\server\share\bigbig.exe")
        ));
    }

    #[test]
    fn a_helper_command_line_is_not_the_game_running() {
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
    #[test]
    fn the_layer_is_found_packaged_or_in_a_build_tree_never_as_the_launcher_itself() {
        let base = std::env::temp_dir().join(format!("clancy-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        // Build tree: internal names side by side (the V3.1 rename).
        let build = base.join("release");
        std::fs::create_dir_all(&build).unwrap();
        std::fs::write(build.join(BUILD_LAUNCHER_EXE), b"launcher").unwrap();
        std::fs::write(build.join(BUILD_GAME_EXE), b"game").unwrap();
        let root = Root::at_own(&build, Some(&build.join(BUILD_LAUNCHER_EXE)));
        assert!(!root.packaged);
        assert_eq!(root.layer.unwrap().exe, build.join(BUILD_GAME_EXE));
        // Only the launcher, under the packaged name: no layer, never itself.
        let flat = base.join("flat");
        std::fs::create_dir_all(&flat).unwrap();
        std::fs::write(flat.join(LAUNCHER_EXE), b"launcher").unwrap();
        let root = Root::at_own(&flat, Some(&flat.join(LAUNCHER_EXE)));
        assert!(root.layer.is_none(), "a stale flat BIGBIG.exe is not the game");
        // Packaged: bin\BigBig.exe wins even beside a build exe.
        std::fs::create_dir_all(flat.join("bin")).unwrap();
        std::fs::write(flat.join("bin").join(GAME_LAYER_EXE), b"game").unwrap();
        std::fs::write(flat.join(BUILD_GAME_EXE), b"stale").unwrap();
        let root = Root::at_own(&flat, Some(&flat.join(LAUNCHER_EXE)));
        assert!(root.packaged);
        assert_eq!(root.layer.unwrap().exe, flat.join("bin").join(GAME_LAYER_EXE));
        let _ = std::fs::remove_dir_all(&base);
    }

}
