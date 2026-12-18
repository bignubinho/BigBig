//! The BIGBIG launcher (`BIGBIG.exe`): what `launcher.ps1` did, as a native window with
//! no script behind it.
//!
//! Arguments: `--lang en|pt` (the launcher's language, over `launcher.ini`); `--page 0..9` (the
//! page it opens on, on that page's first sidebar view); `--dry-run` (no window: prints what PLAY would write and start, to the
//! console it was started from); `--update` (no window: checks the BIGBIG repository's
//! releases and says whether a newer BIGBIG is out; never the upstream Clancy); `--get-deps` (no window:
//! the DLLs a new folder is offered, fetched and checked); `--play` (no window: starts the game
//! from `launcher.ini`, respecting the same blocking guards as the PLAY button; `--play-force`
//! with it overrides only the two ask-first guards, never a hard block).
#![windows_subsystem = "windows"]

mod ab_compare;
mod amdneural;
mod cachesize;
mod deps;
mod donors;
mod fgpick;
mod mods;
mod optiscaler;
mod options;
mod paths;
mod play;
mod preflight;
mod profiles;
mod services;
mod settings;
mod system;
mod texts;
mod ui;
mod update;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let lang = args.iter().position(|a| a == "--lang").and_then(|i| args.get(i + 1)).cloned();
    let page = args.iter().position(|a| a == "--page").and_then(|i| args.get(i + 1)).and_then(|p| p.parse::<usize>().ok());
    let root = paths::Root::find();
    if args.iter().any(|a| a == "--dry-run") {
        std::process::exit(dry_run(&root));
    }
    if args.iter().any(|a| a == "--update") {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        // SAFETY: the parent's console, if it has one.
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
        match update::check(&root.display_version) {
            Ok(Some(rel)) => println!("BIGBIG {} disponivel (atual {}): {}", rel.tag, root.display_version, rel.page),
            Ok(None) => println!("BIGBIG {} ja e a versao mais nova publicada", root.display_version),
            Err(e) => {
                println!("BIGBIG: nao deu para verificar atualizacao: {e:#}");
                std::process::exit(2);
            }
        }
        std::process::exit(0);
    }
    if args.iter().any(|a| a == "--get-deps") {
        std::process::exit(get_deps(&root));
    }
    if args.iter().any(|a| a == "--play") {
        let force = args.iter().any(|a| a == "--play-force");
        std::process::exit(play_now(&root, force));
    }
    // A crash of the launcher itself leaves a line beside the exe, so a
    // window that vanished can be reported instead of guessed at.
    let crash_log = root.dir.join("launcher-crash.log");
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&crash_log) {
            let _ = writeln!(f, "{} BIGBIG launcher panic: {info}", paths::stamp_now());
        }
        default_hook(info);
    }));
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1280.0, 800.0])
            .with_min_inner_size([760.0, 540.0])
            .with_title("BIGBIG")
            .with_icon(std::sync::Arc::new(ui::window_icon())),
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "BIGBIG",
        options,
        Box::new(move |cc| {
            let app = ui::App::new(root, lang, page);
            ui::fonts(&cc.egui_ctx, app.chinese());
            ui::style(&cc.egui_ctx);
            Ok(Box::new(app))
        }),
    )
}

/// `--dry-run`: the files and the environment PLAY would write and the command it would start,
/// printed to the console this was started from; 1 when there is no layer or no game folder.
fn dry_run(root: &paths::Root) -> i32 {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: the parent's console, if it has one.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    let s = settings::Settings::load(&root.ini());
    let Some(layer) = &root.layer else {
        println!("BigBig.exe not found (bin\\BigBig.exe, or BigBig.exe beside the launcher)");
        return 1;
    };
    if paths::game_exe(s.get("game_dir")) != paths::GameExe::Ok {
        println!("game folder not set or wrong in {}", root.ini().display());
        return 1;
    }
    if let Some(id) = paths::title_id(s.get("game_dir")) {
        let (file, menu) = play::menu_choices(&s, Some(layer));
        let data = layer.home.join("data").join(&id);
        for (name, values) in [("settings.ini", &file), ("menu_style.ini", &menu)] {
            for (k, v) in values {
                println!("{}: {k} = {v}", data.join(name).display());
            }
        }
    }
    let id = paths::title_id(s.get("game_dir"));
    for (k, v) in play::environment(&s, layer, id.is_some(), &paths::stamp_now()) {
        println!("{k}={v}");
    }
    println!("{} {}", layer.exe.display(), play::arguments(&s).join(" "));
    println!("log: {}", layer.home.join("logs").join("play.log").display());
    0
}

/// `--get-deps`: the Agility SDK, FSR and (with an NVIDIA card) DLSS into the layer's `bin`, as
/// a new folder is offered them; 0 when every one is in place.
fn get_deps(root: &paths::Root) -> i32 {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: the parent's console, if it has one.
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    let Some(layer) = &root.layer else {
        println!("BigBig.exe not found");
        return 1;
    };
    let mut sets = vec![deps::Set::Agility, deps::Set::Fsr];
    if system::has_nvidia() {
        sets.push(deps::Set::Dlss);
    }
    let progress: services::Progress = std::sync::Arc::new(std::sync::Mutex::new(String::new()));
    let mut failed = 0;
    for set in sets {
        match deps::install(&layer.bin, set, &progress) {
            Ok(lines) => lines.iter().for_each(|l| println!("{l}")),
            Err(e) => {
                failed += 1;
                println!("{set:?}: FAILED - {e:#}");
            }
        }
    }
    i32::from(failed > 0)
}

/// Why `--play` refuses, in the PLAY button's own check order. The hard
/// blocks (no layer, no game folder, memory under the floor, the game
/// already running) are never overridden; the ask-first guards (memory
/// warning, Agility SDK missing) need an explicit `--play-force`, the CLI
/// spelling of answering Yes in the window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PlayBlock {
    NoLayer,
    GameFolder,
    MemoryBlock,
    MemoryWarning,
    AgilityMissing,
    AlreadyRunning,
}

impl PlayBlock {
    fn code(self) -> i32 {
        match self {
            PlayBlock::NoLayer => 10,
            PlayBlock::GameFolder => 11,
            PlayBlock::MemoryBlock => 12,
            PlayBlock::MemoryWarning => 13,
            PlayBlock::AgilityMissing => 14,
            PlayBlock::AlreadyRunning => 15,
        }
    }
}

#[derive(Clone, Copy, Default)]
struct PlayFacts {
    layer: bool,
    game_ok: bool,
    /// `Some(true)`: under the memory floor (hard block); `Some(false)`:
    /// the warning PLAY asks about; `None`: fine or check off.
    memory: Option<bool>,
    agility: bool,
    running: bool,
    force: bool,
}

fn play_block(f: PlayFacts) -> Option<PlayBlock> {
    if !f.layer {
        return Some(PlayBlock::NoLayer);
    }
    if !f.game_ok {
        return Some(PlayBlock::GameFolder);
    }
    match f.memory {
        Some(true) => return Some(PlayBlock::MemoryBlock),
        Some(false) if !f.force => return Some(PlayBlock::MemoryWarning),
        _ => {}
    }
    if !f.agility && !f.force {
        return Some(PlayBlock::AgilityMissing);
    }
    if f.running {
        return Some(PlayBlock::AlreadyRunning);
    }
    None
}

/// A `--play` line said where it can be seen: the parent console where
/// there is one, `logs\launcher-play.log` always, and a message box for
/// an error with no console (a shortcut) instead of silence.
fn play_say(root: &paths::Root, console: bool, error: bool, msg: &str) {
    if error {
        eprintln!("BIGBIG --play: {msg}");
    } else {
        println!("BIGBIG --play: {msg}");
    }
    let home = root.layer.as_ref().map_or_else(|| root.dir.clone(), |l| l.home.clone());
    let logs = home.join("logs");
    if std::fs::create_dir_all(&logs).is_ok() {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(logs.join("launcher-play.log")) {
            let _ = writeln!(f, "{} {}", paths::stamp_now(), msg);
        }
    }
    if error && !console {
        paths::message_box("BIGBIG", msg, true);
    }
}

/// `--play`: starts the game immediately using `launcher.ini` (automation/
/// shortcuts), with the PLAY button's guards. Exit 0 on launch; 10-15 for
/// the guards above, 16 when the start itself fails. Every refusal is
/// printed, logged and, with no console, boxed.
fn play_now(root: &paths::Root, force: bool) -> i32 {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
    // SAFETY: the parent's console, if it has one.
    let console = unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } != 0;
    let s = settings::Settings::load(&root.ini());
    let lang = texts::Lang::from_code(s.get("ui_language")).unwrap_or(texts::Lang::Pt);
    let memory = if s.on("memory_check") {
        system::memory_check(lang).map(|(_, block)| block)
    } else {
        None
    };
    let running = paths::game_running_info();
    let facts = PlayFacts {
        layer: root.layer.is_some(),
        game_ok: paths::game_exe(s.get("game_dir")) == paths::GameExe::Ok,
        memory,
        agility: play::has_agility(root.layer.as_ref()),
        running: running.is_some(),
        force,
    };
    if let Some(block) = play_block(facts) {
        let msg = match block {
            PlayBlock::NoLayer => "BigBig.exe not found (bin\\BigBig.exe, or bigbig-game.exe beside the launcher in a build tree)".to_owned(),
            PlayBlock::GameFolder => format!("game folder not set or invalid in {}", root.ini().display()),
            PlayBlock::MemoryBlock => "not enough reachable memory (RAM + page file under the floor PLAY requires); fix the page file or turn the memory check off in Tools".to_owned(),
            PlayBlock::MemoryWarning => "reachable memory is under 40 GB; PLAY asks first in the window, --play needs --play-force to go on".to_owned(),
            PlayBlock::AgilityMissing => "the Agility SDK (bin\\D3D12\\D3D12Core.dll) is missing; install it from the launcher or pass --play-force".to_owned(),
            PlayBlock::AlreadyRunning => format!(
                "the game is already running {}",
                running.map_or_else(String::new, |i| i.describe())
            ),
        };
        play_say(root, console, true, &msg);
        return block.code();
    }
    let layer = root.layer.as_ref().expect("layer checked above");
    // Rejected extra pieces and a shader-epoch change are said, not silent.
    let (_, rejected) = play::parse_extra(s.get("extra"));
    for piece in &rejected {
        play_say(root, console, false, &format!("extra ignored: {piece:?} (want CLANCY_NAME=value)"));
    }
    if let Some(key) = play::shader_key(layer)
        && s.get("shaders_seen") != key.version
        && play::shaders_notice(s.get("shaders_seen"), &key)
    {
        play_say(
            root,
            console,
            false,
            "shader-cache identity changed (epoch): this start retranslates shaders; run Preparar shaders in the launcher first to avoid a cold start",
        );
    }
    match play::start(&s, layer) {
        Ok(unwritten) => {
            if !unwritten.is_empty() {
                play_say(root, console, false, &format!("choices not written to the game: {}", unwritten.join(", ")));
            }
            play_say(root, console, false, "game started");
            0
        }
        Err(e) => {
            play_say(root, console, true, &format!("failed to start game: {e:#}"));
            16
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok() -> PlayFacts {
        PlayFacts { layer: true, game_ok: true, memory: None, agility: true, running: false, force: false }
    }

    #[test]
    fn play_guards_match_the_button_and_force_only_overrides_asks() {
        assert_eq!(play_block(ok()), None);
        assert_eq!(play_block(PlayFacts { layer: false, ..ok() }), Some(PlayBlock::NoLayer));
        assert_eq!(play_block(PlayFacts { game_ok: false, ..ok() }), Some(PlayBlock::GameFolder));
        // Hard memory block: force never overrides it.
        assert_eq!(
            play_block(PlayFacts { memory: Some(true), force: true, ..ok() }),
            Some(PlayBlock::MemoryBlock)
        );
        // Ask-first guards: refused without force, allowed with it.
        assert_eq!(play_block(PlayFacts { memory: Some(false), ..ok() }), Some(PlayBlock::MemoryWarning));
        assert_eq!(play_block(PlayFacts { memory: Some(false), force: true, ..ok() }), None);
        assert_eq!(play_block(PlayFacts { agility: false, ..ok() }), Some(PlayBlock::AgilityMissing));
        assert_eq!(play_block(PlayFacts { agility: false, force: true, ..ok() }), None);
        // Already running: hard block even with force.
        assert_eq!(
            play_block(PlayFacts { running: true, force: true, ..ok() }),
            Some(PlayBlock::AlreadyRunning)
        );
        // Order is the button's: game folder before memory before running.
        assert_eq!(
            play_block(PlayFacts { game_ok: false, memory: Some(true), running: true, ..ok() }),
            Some(PlayBlock::GameFolder)
        );
        let codes = [
            PlayBlock::NoLayer,
            PlayBlock::GameFolder,
            PlayBlock::MemoryBlock,
            PlayBlock::MemoryWarning,
            PlayBlock::AgilityMissing,
            PlayBlock::AlreadyRunning,
        ]
        .map(PlayBlock::code);
        assert!(codes.iter().all(|c| *c != 0));
        let mut sorted = codes;
        sorted.sort_unstable();
        assert!(sorted.windows(2).all(|w| w[0] != w[1]), "exit codes are distinct");
    }
}
