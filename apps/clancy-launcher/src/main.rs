//! The BIGBIG launcher (`BIGBIG.exe`): what `launcher.ps1` did, as a native window with
//! no script behind it.
//!
//! Arguments: `--lang en|pt` (the launcher's language, over `launcher.ini`); `--page 0..7` (the
//! page it opens on); `--dry-run` (no window: prints what PLAY would write and start, to the
//! console it was started from); `--update` (no window: checks the BIGBIG repository's
//! releases and says whether a newer BIGBIG is out; never the upstream Clancy); `--get-deps` (no window:
//! the DLLs a new folder is offered, fetched and checked).
#![windows_subsystem = "windows"]

mod ab_compare;
mod cachesize;
mod deps;
mod donors;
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
        std::process::exit(play_now(&root));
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
            .with_inner_size([940.0, 720.0])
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

/// `--play`: starts the game immediately using `launcher.ini` (for automation/shortcuts);
/// 0 on launch, non-zero if layer is missing, game folder is invalid, or game already runs.
fn play_now(root: &paths::Root) -> i32 {
    let Some(layer) = &root.layer else {
        eprintln!("BigBig.exe not found");
        return 1;
    };
    let s = settings::Settings::load(&root.ini());
    if paths::game_exe(s.get("game_dir")) != paths::GameExe::Ok {
        eprintln!("game folder not set or invalid in {}", root.ini().display());
        return 1;
    }
    if paths::game_running_info().is_some() {
        eprintln!("game is already running");
        return 1;
    }
    match play::start(&s, layer) {
        Ok(_) => 0,
        Err(e) => {
            eprintln!("failed to start game: {e:#}");
            1
        }
    }
}
