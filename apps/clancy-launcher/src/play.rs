//! PLAY: the choices as the game's own files take them (`settings.ini`, `menu_style.ini` in the
//! title's data folder), the environment `clancy.exe` is started with, and the start.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

use crate::paths::{GAME_EXE, Layer};
use crate::settings::Settings;
use crate::system::{self, RES_SIZES};

/// Known offline store durable IDs offered as direct toggles in the launcher
/// (the same IDs the upstream Clancy 1.8.6 launcher uses).
pub const STORE_ID_ULTIMATE_EDITION: &str = "9PN4LLBR8RCH";
pub const STORE_ID_VICE_CITY_PACK: &str = "9PLVSSH8849X";

/// The `CLANCY_OWNED` value for the Jogo e Mod store switches: the fixed
/// pack IDs whose switch is on, then the extra IDs typed in, comma
/// separated, trimmed, empties and duplicates dropped. `None` when nothing
/// is on or typed (the default), so the variable stays absent and the game
/// behaves exactly as before the switches existed.
pub fn owned_env(s: &Settings) -> Option<String> {
    let mut owned: Vec<String> = Vec::new();
    if s.on("store_ultimate") {
        owned.push(STORE_ID_ULTIMATE_EDITION.to_owned());
    }
    if s.on("store_vice_city") {
        owned.push(STORE_ID_VICE_CITY_PACK.to_owned());
    }
    // Store IDs are upper-case as the store writes them; one typed in
    // lower case is the same ID, not a different (unowned) one.
    for id in s
        .get("store_owned")
        .split(',')
        .map(|id| id.trim().to_ascii_uppercase())
        .filter(|id| !id.is_empty())
    {
        if !owned.contains(&id) {
            owned.push(id);
        }
    }
    (!owned.is_empty()).then(|| owned.join(","))
}

/// V4.27 Detail post effects: the real title keys the Detail card
/// writes together (motion blur, vignette, film grain, lens flares).
pub const DETAIL_POST_KEYS: [&str; 4] =
    ["motion_blur", "vignette", "film_grain", "lens_flares"];

/// V4.27 FG synchronization: with the external suite on and its FG
/// picker set, that picker is the one truth (named on the AMD tab);
/// the main frame-generation picker stands only while the suite FG
/// is off. Returns the effective `frame_generation` choice.
pub fn effective_frame_generation(s: &Settings) -> String {
    if s.on("amd_neural") {
        match crate::amdneural::fg_mode(s.get("amd_neural_fg")) {
            crate::amdneural::FgMode::Xe(n) => return format!("xess {n}x"),
            crate::amdneural::FgMode::Fsr2 => return "fsr 2x".to_owned(),
            crate::amdneural::FgMode::Off => {}
        }
    }
    s.get("frame_generation").to_owned()
}

/// The neural config the Play reconciles, from the AMD tab choices.
pub fn neural_config(s: &Settings) -> crate::amdneural::NrConfig {
    crate::amdneural::NrConfig {
        runtime: s.get("amd_neural_runtime").to_owned(),
        fg: crate::amdneural::fg_mode(s.get("amd_neural_fg")),
        preset: s.get("amd_neural_preset").to_owned(),
        passes: s.get("amd_neural_passes").to_owned(),
        scale: s.get("amd_neural_scale").to_owned(),
        dynamic_mfg: s.on("amd_neural_dynamic_mfg"),
        mfg_target: s.get("amd_neural_mfg_target").to_owned(),
        upscaler_fsr: s.get("upscaler").starts_with("fsr "),
    }
}

/// Whether the AMD driver swapchain paces FSR frame generation
/// (V4.27 pacing picker): `amd` always, `own` never (the layer's own
/// pacer), `auto` follows the older `fsr_fg_proxy` switch.
pub fn fsr_fg_proxy_effective(s: &Settings) -> bool {
    effective_frame_generation(s).eq_ignore_ascii_case("fsr 2x")
        && match s.get("fsr_fg_pacing") {
            "amd" => true,
            "own" => false,
            _ => s.on("fsr_fg_proxy"),
        }
}

pub fn has_fsr(layer: Option<&Layer>) -> bool {
    layer.is_some_and(|l| l.bin.join("fsr").join("amd_fidelityfx_loader_dx12.dll").is_file())
}

pub fn has_dlss(layer: Option<&Layer>) -> bool {
    layer.is_some_and(|l| l.bin.join("dlss").join("nvngx_dlss.dll").is_file())
}

/// Whether the Streamline backend can be picked: its files here, and DLSS's frame generation
/// asked for (Streamline makes DLSS's frames, no one else's).
pub fn streamline_usable(s: &Settings, layer: Option<&Layer>) -> bool {
    has_streamline(layer)
        && s.get("frame_generation").get(..5).is_some_and(|p| p.eq_ignore_ascii_case("dlss "))
}

/// The `fg_backend` a Play writes: Streamline only where it can run (an
/// NVIDIA card, its files here, DLSS frame generation asked for) and was
/// chosen; anything else (an ini from an NVIDIA PC read on AMD, a value
/// edited by hand) writes `ngx`, as the picker's hiding on AMD intends.
fn fg_backend_choice(has_nvidia: bool, usable: bool, asked: &str) -> &'static str {
    if has_nvidia && usable && asked.eq_ignore_ascii_case("streamline") {
        "streamline"
    } else {
        "ngx"
    }
}

/// Whether the screen asks for Streamline where it cannot run (an AMD
/// card, its files missing, or no DLSS frame generation): the picker is
/// hidden there, so without this the ini's `streamline` would silently
/// mean `ngx` in the game -- or worse, a stale `streamline` left in
/// `menu_style.ini` would be read by the game as asked for. The Quality
/// page shows this as a warning; [`write_title_inis`] forces the file
/// back to the effective value.
pub fn fg_backend_streamline_off(s: &Settings, has_nvidia: bool, usable: bool) -> bool {
    s.get("fg_backend").eq_ignore_ascii_case("streamline")
        && fg_backend_choice(has_nvidia, usable, s.get("fg_backend")) == "ngx"
}

/// Whether `CLANCY_POOL_NATIVE` in `extra` is inert on this card: the
/// engine only scales the pool inside its budget lowering, which needs
/// a numeric `stream_budget` (or the automatic budget of a card under
/// 10 GiB). On a 16 GB card with the default budget the flag is on in
/// the log and does nothing -- the presets ship it, so the launcher
/// says so instead of letting it look active. `vram_gb` unknown counts
/// as inert only with the default budget, which is the audited case.
pub fn pool_native_inert(s: &Settings, vram_gb: Option<f64>) -> bool {
    let (vars, _) = parse_extra(s.get("extra"));
    let asked = vars
        .iter()
        .rev()
        .find(|(n, _)| n == "CLANCY_POOL_NATIVE")
        .is_some_and(|(_, v)| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"));
    asked && stream_budget(s.get("stream_budget")).is_none() && vram_gb.is_none_or(|gb| gb >= 10.0)
}

/// Whether the title's reflection/GI denoisers are turned
/// down or off while no DLSS Ray Reconstruction replaces
/// them: the hidden-quality case the Quality page warns
/// about. `settings` is settings.ini's text (where F10 and
/// old presets put `title_denoisers`/`dlss_rr`); `extra`
/// may override either by variable, as everywhere. Nothing
/// is restored here -- restoring is the player's visible
/// decision, with its cost; this only says it out loud.
/// Pure.
pub fn denoiser_off_without_rr(upscaler: &str, settings: &str, extra: &str) -> bool {
    let extra_of = |name: &str| {
        let (vars, _) = parse_extra(extra);
        vars.iter()
            .rev()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.trim().to_ascii_lowercase())
    };
    let denoisers = extra_of("CLANCY_TITLE_DENOISERS")
        .or_else(|| {
            crate::options::value_in(settings, "title_denoisers")
                .map(|v| v.trim().to_ascii_lowercase())
        })
        .unwrap_or_else(|| "on".to_owned());
    let turned_down = matches!(
        denoisers.as_str(),
        "off" | "3" | "reflections" | "1" | "reflections raw" | "2"
    );
    if !turned_down {
        return false;
    }
    let rr = extra_of("CLANCY_DLSS_RR")
        .or_else(|| {
            crate::options::value_in(settings, "dlss_rr")
                .map(|v| v.trim().to_ascii_lowercase())
        })
        .unwrap_or_else(|| "off".to_owned());
    let rr_on = matches!(rr.as_str(), "on" | "1" | "true" | "yes")
        && upscaler.trim().to_ascii_lowercase().starts_with("dlss");
    !rr_on
}

/// [`denoiser_off_without_rr`] for `game_dir`'s title in
/// `layer`'s data folder, with the launcher's own choices.
pub fn denoiser_warning(s: &Settings, layer: &Layer) -> bool {
    let Some(id) = crate::paths::title_id(s.get("game_dir")) else {
        return false;
    };
    let settings = crate::options::read_text(
        &layer.home.join("data").join(id).join("settings.ini"),
    );
    denoiser_off_without_rr(s.get("upscaler"), &settings, s.get("extra"))
}

/// Where `settings.ini` now differs from what the launcher's
/// choices write ([`menu_choices`]) on the keys a change in
/// the game's menu (F10) can silently make heavier or
/// different: upscaler and its mode, vsync, frame generation
/// and its generator. Each entry names the launcher's value
/// and the file's. Nothing is overwritten here or by the
/// warning that shows this: making the two agree is the
/// player's visible decision (change the launcher to match
/// an intended F10 change, or change it back in F10). A key
/// the file has no line for is not a divergence. Pure.
pub fn settings_divergence_from(file: &Values, settings: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (key, value) in file {
        let label = match *key {
            "upscaler" => "upscaler",
            "upscaler_mode" => "upscaler mode",
            "vsync" => "vsync",
            "frame_generation" => "frame generation",
            "frame_generator" => "frame generator",
            "exposure" => "exposure",
            "upscaler_sharpening" => "sharpening",
            "texture_detail" => "texture detail",
            "crowd_density" => "crowd density",
            "traffic_density" => "traffic density",
            "directional_shadow_quality" => "sun shadow quality",
            "local_shadow_quality" => "light shadow quality",
            "rt_directional_shadows" => "ray-traced sun shadows",
            "rt_local_shadows" => "ray-traced light shadows",
            "bvh_quality" => "ray-tracing structure quality",
            "reflection_quality" => "reflection quality",
            "mirror_quality" => "mirror quality",
            "global_illumination_quality" => "ambient light quality",
            "texture_distance_high_mat" => "high-detail material texture distance",
            "texture_upgrades_a_frame" => "texture upgrades a frame",
            _ => continue,
        };
        if let Some(is) = crate::options::value_in(settings, key) {
            let is = is.trim();
            if !is.eq_ignore_ascii_case(value.trim()) {
                out.push(format!("{label} launcher={value} F10={is}"));
            }
        }
    }
    out
}

/// [`settings_divergence_from`] for `game_dir`'s title in
/// `layer`'s data folder, with the launcher's own choices.
pub fn settings_divergence(s: &Settings, layer: &Layer) -> Vec<String> {
    let Some(id) = crate::paths::title_id(s.get("game_dir")) else {
        return Vec::new();
    };
    let settings = crate::options::read_text(
        &layer.home.join("data").join(id).join("settings.ini"),
    );
    if settings.is_empty() {
        return Vec::new();
    }
    settings_divergence_from(&menu_choices(s, Some(layer)).0, &settings)
}

/// The card-memory saving state the Quality page reports (information
/// only, no switch): cards of the 8 GB class get the automatic budget
/// and the saving that comes with it; a 16 GB card gets neither, and
/// the page says that plainly instead of offering an economy preset
/// that would blur textures. `None`: the card is not known yet.
pub fn vram_saving_small_card(vram_gb: Option<f64>) -> Option<bool> {
    vram_gb.filter(|gb| *gb > 0.0).map(|gb| gb < 10.0)
}

/// Where `extra` wins over the screen: each variable `extra` sets that
/// the choices already set to a different value, as (name, the screen's
/// value, extra's value), in extra's order, last piece of a name only.
/// `extra` keeping the last word is the A/B mechanism and stays; what
/// changes is that it is no longer silent -- the Advanced page lists
/// these, so "selected" and "running" can be compared at a glance.
/// The last value `extra` sets for `name`, if any (the A/B mechanism's
/// word, for the Quality page to name where it differs from a switch).
/// V4.21 governor honesty: the cell asks for enforce but
/// the preset extra writes `CLANCY_VRAM_GOVERNOR=shadow`,
/// and extra is the last word -- so the effective mode is
/// shadow. Named in a banner instead of silently not
/// enforcing (enforce effective is a later, measured step;
/// this changes nothing effective). Pure.
pub fn governor_shadow_wins(s: &Settings) -> bool {
    s.get("vram_governor_enforce") == "on"
        && extra_value(s, "CLANCY_VRAM_GOVERNOR").as_deref() == Some("shadow")
}

/// V4.22 submit honesty: a submit cell and the extra
/// disagree, and extra is the last word -- named in a
/// banner instead of the switch looking like the truth
/// (the governor pattern). Pure.
pub fn submit_extra_wins(s: &Settings) -> bool {
    [("submit_coalesce", "CLANCY_OPT_SUBMIT_COALESCE"), ("submit_ahead", "CLANCY_SUBMIT_AHEAD")]
        .iter()
        .any(|(key, flag)| match extra_value(s, flag).as_deref() {
            Some("1") => !s.on(key),
            Some("0") => s.on(key),
            _ => false,
        })
}

/// V4.22 pressure honesty: the pressure governor enforces
/// (level 1) while the old VRAM governor cell asks to
/// enforce too -- the old one is held to shadow so shed
/// never doubles. Named, never silent. Pure.
pub fn pressure_holds_governor(s: &Settings) -> bool {
    s.get("pressure_governor") == "enforce" && s.get("vram_governor_enforce") == "on"
}

/// V4.34 even-pacing honesty: the pacer stands down only under a
/// native XeSS factor (2x-4x, Intel's swapchain paces). A suite
/// multiplier (5x/6x) or FSR keeps `CLANCY_EVEN_PACING` -- the
/// banner and the environment read this one predicate, so the
/// screen cannot say "paused" over a pacer that was emitted.
/// Pure.
pub fn even_pacing_paused(s: &Settings) -> bool {
    s.on("even_pacing") && xess_factor(&effective_frame_generation(s)).is_some()
}

/// V4.34 named conflict: both pipeline-worker cells on write the
/// same variable and the later one (4) wins in `environment`; the
/// 1 switch then does nothing. Named in a banner, precedence
/// unchanged. Pure.
pub fn pipeline_workers_conflict(s: &Settings) -> bool {
    s.on("pipeline_inworld_1") && s.on("pipeline_inworld_4")
}

/// V4.34 named conflict: `zlib_store` forces
/// `CLANCY_DSTORAGE_CACHE_GB=32` after the cache-size picker, so a
/// picker value other than 32 is not what runs. Named in a banner,
/// precedence unchanged. Pure.
pub fn zlib_cache_conflict(s: &Settings) -> bool {
    s.on("zlib_store") && matches!(s.get("ds_cache_gb"), "8" | "16" | "64")
}

pub fn extra_value(s: &Settings, name: &str) -> Option<String> {
    let (vars, _) = parse_extra(s.get("extra"));
    vars.iter().rev().find(|(n, _)| n.eq_ignore_ascii_case(name)).map(|(_, v)| v.clone())
}

/// Whether the AMD distant-texture switch is shown: an AMD card of
/// 11 GB or more, or a card not known yet (Clancy 1.9.4's rule). On a
/// card it cannot serve it is hidden, never a dead switch. `gpu` is
/// the detected name and VRAM in GB.
pub fn amd_texture_distance_visible(gpu: Option<(&str, f64)>) -> bool {
    match gpu {
        None => true,
        Some((name, vram_gb)) => {
            let n = name.to_ascii_uppercase();
            (n.contains("AMD") || n.contains("RADEON")) && vram_gb >= 11.0
        }
    }
}

pub fn extra_overrides(s: &Settings, layer: &Layer) -> Vec<(String, String, String)> {
    let mut screen = s.clone();
    screen.set("extra", "");
    let base = environment(&screen, layer, true, "0");
    let (vars, _) = parse_extra(s.get("extra"));
    let mut out: Vec<(String, String, String)> = Vec::new();
    // A preset value a V4.08 cell steps down is not extra
    // winning: cell_overrides lists that direction instead.
    let cell_wins: Vec<String> = cell_overrides(s).into_iter().map(|(n, _, _)| n).collect();
    for (name, value) in vars {
        if cell_wins.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            continue;
        }
        // The shader mask composes with the SCAN/LICM
        // toggles instead of extra winning or losing whole:
        // cell_overrides names the composition, so it is not
        // listed here as extra winning.
        if name.eq_ignore_ascii_case("CLANCY_SHADER_OPT")
            && (s.on("shader_opt_scan") || s.on("shader_licm_probe"))
        {
            continue;
        }
        // The night window barrier writes nothing while on
        // (the engine's AMD default), so an extra =0 against
        // the on switch is named here instead of passing in
        // silence; off already writes its =0 into the base.
        if name.eq_ignore_ascii_case("CLANCY_NIGHT_WINDOW_BARRIER")
            && s.on("night_window_barrier")
            && matches!(value.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no")
        {
            out.retain(|(n, _, _)| n != &name);
            out.push((name, "on".to_owned(), value));
            continue;
        }
        if let Some((_, was)) = base.iter().find(|(n, _)| n.eq_ignore_ascii_case(&name))
            && was != &value
        {
            out.retain(|(n, _, _)| n != &name);
            out.push((name, was.clone(), value));
        }
    }
    out
}

/// A native-size upscaler choice as Series S made quality (+0x2219650: no room at boot).
pub fn upscaler_for_console(upscaler: &str, series_s: bool) -> String {
    match upscaler.strip_suffix(" native") {
        Some(by) if series_s => format!("{by} quality"),
        _ => upscaler.to_owned(),
    }
}

/// NVIDIA Streamline in `bin\streamline` ([`crate::deps::Set::Streamline`]).
pub fn has_streamline(layer: Option<&Layer>) -> bool {
    layer.is_some_and(|l| l.bin.join("streamline").join("sl.interposer.dll").is_file())
}

/// SDL3 for other pads, in `bin\sdl` ([`crate::deps::Set::Sdl`]).
pub fn has_sdl(layer: Option<&Layer>) -> bool {
    layer.is_some_and(|l| l.bin.join("sdl").join("SDL3.dll").is_file())
}

pub fn has_xess(layer: Option<&Layer>) -> bool {
    layer.is_some_and(|l| l.bin.join("xess").join("libxess_fg.dll").is_file() && l.bin.join("xess").join("libxell.dll").is_file())
}

/// Intel's frame generation's multiplier for a choice of the picker (`xess 2x` to `4x`).
fn xess_factor(choice: &str) -> Option<&'static str> {
    match choice {
        "xess 2x" => Some("2"),
        "xess 3x" => Some("3"),
        "xess 4x" => Some("4"),
        _ => None,
    }
}

pub fn has_agility(layer: Option<&Layer>) -> bool {
    layer.is_some_and(|l| l.bin.join("D3D12").join("D3D12Core.dll").is_file())
}

/// An ordered list of `key = value` choices.
pub type Values = Vec<(&'static str, String)>;

/// The output size a resolution choice stands for: `monitor` the screen's own (if the game
/// takes it), `default` none, else the size itself.
pub fn resolution_of(choice: &str, monitor: &str) -> Option<String> {
    match choice {
        "default" | "" => None,
        "monitor" => system::monitor_resolution(monitor),
        size => Some(size.to_owned()),
    }
}

/// `CLANCY_RESOLUTION` for a size the game's own list does not have (the monitor's own,
/// 2560x1600 or 5120x2160): the layer takes any even size in its bounds.
pub fn resolution_variable(choice: &str, monitor: &str) -> Option<String> {
    resolution_of(choice, monitor).filter(|r| !RES_SIZES.contains(&r.as_str()))
}

fn mode_of(upscaler: &str, prefix: &str) -> Option<&'static str> {
    let mode = upscaler.strip_prefix(prefix)?;
    // Every mode the picker offers: the two ultra ones (1.6.4) fell to "off", the upscaler
    // and with it the frame generation's inputs gone.
    ["native", "ultra quality", "quality", "balanced", "performance", "ultra performance"].into_iter().find(|m| *m == mode)
}

fn frame_generation(file: &mut Values, choice: &str) {
    let (generator, factor) = match choice {
        "dlss 2x" => ("dlss", "2x"),
        "dlss 3x" => ("dlss", "3x"),
        "dlss 4x" => ("dlss", "4x"),
        "fsr 2x" => ("fsr", "2x"),
        "mvfg 2x" => ("mvfg", "2x"),
        "mvfg 3x" => ("mvfg", "3x"),
        "mvfg 4x" => ("mvfg", "4x"),
        _ => {
            // XeSS runs by variable and off runs nothing: the
            // file's generator goes back to default so a stale
            // FSR/DLSS generator does not sit there looking
            // active (V4.16; `default` is the settings file's
            // own word for the title's value).
            file.push(("frame_generator", "default".into()));
            file.push(("frame_generation", "off".into()));
            return;
        }
    };
    file.push(("frame_generator", generator.into()));
    file.push(("frame_generation", factor.into()));
}

/// The menu's exposure steps; the slider's value goes to the nearest (the first of two as near).
fn exposure(value: &str) -> String {
    const STEPS: [f64; 13] = [-2.0, -1.5, -1.0, -0.75, -0.5, -0.25, 0.0, 0.25, 0.5, 0.75, 1.0, 1.5, 2.0];
    let v: f64 = value.trim().parse().unwrap_or(0.0);
    let mut near = STEPS[0];
    for s in STEPS {
        if (s - v).abs() < (near - v).abs() {
            near = s;
        }
    }
    if near == 0.0 {
        return "default".into();
    }
    // `+0.0#;-0.0#`: one decimal at least, two at most, the sign always.
    let two = format!("{:.2}", near.abs());
    let shown = if two.ends_with('0') { format!("{:.1}", near.abs()) } else { two };
    format!("{}{shown}", if near < 0.0 { '-' } else { '+' })
}

/// What `settings.ini` (`file`) and `menu_style.ini` (`menu`) of the title's data take.
pub fn menu_choices(s: &Settings, layer: Option<&Layer>) -> (Values, Values) {
    let mut file: Values = Vec::new();
    let mut menu: Values = Vec::new();
    file.push(("language", if s.get("language") == "auto" { "default".into() } else { s.get("language").into() }));
    // A size the game's list has goes to its file; another (the monitor's own) goes by variable
    // only ([`resolution_variable`]), the file left at the game's own.
    let res = resolution_of(s.get("resolution"), s.get("monitor")).filter(|r| RES_SIZES.contains(&r.as_str()));
    file.push(("resolution", res.unwrap_or_else(|| "default".into())));
    // The menu's own steps go to the file (F10 can change them); any other rate is a variable.
    let rate = frame_rate(s.get("frame_rate"));
    file.push(("frame_rate", if RATE_STEPS.contains(&rate) { rate.to_string() } else { "default".into() }));
    // A DLSS choice with no DLSS here (the DLL not fetched, or another card now): the same mode by FSR.
    let mut up = upscaler_for_console(s.get("upscaler"), s.get("console") == "series-s");
    if let Some(mode) = mode_of(&up, "dlss ")
        && !has_dlss(layer)
    {
        up = format!("fsr {mode}");
    }
    if let Some(mode) = mode_of(&up, "dlss ") {
        file.push(("upscaler", "dlss".into()));
        file.push(("upscaler_mode", mode.into()));
        file.push(("upscaler_sharpening", s.get("sharpening").into()));
        frame_generation(&mut file, &effective_frame_generation(s));
    } else if let Some(mode) = mode_of(&up, "fsr ")
        && has_fsr(layer)
    {
        file.push(("upscaler", "fsr".into()));
        file.push(("upscaler_mode", mode.into()));
        file.push(("upscaler_sharpening", s.get("sharpening").into()));
        frame_generation(&mut file, &effective_frame_generation(s));
    } else {
        file.push(("upscaler", "off".into()));
        file.push(("frame_generation", "off".into()));
        // Game TAA native (V4.11, Jaxe piece): the title's own
        // TAA at full render scale (scaling_mode 1/1) instead
        // of its 2/3 default. Plain game TAA writes the 2/3
        // back, so switching away restores the title default.
        // Cost: full native render, FPS/VRAM; an image option,
        // never a preset default.
        file.push(("scaling_mode", if up == "game taa native" { "1/1".into() } else { "2/3".into() }));
    }
    file.push(("exposure", exposure(s.get("exposure"))));
    file.push(("texture_detail", s.get("texture_detail").into()));
    file.push(("texture_upgrades_a_frame", s.get("texture_upgrades").into()));
    // V4.19 high-detail material texture distance
    // (settings-only, off by default in code, activated
    // on Diego's install): the file sits at 0.5, half
    // the scale; on writes 1, the top of the title's
    // list, so high-detail materials stay sharp from
    // farther. Outside the ultra block on purpose:
    // ultra does not cover this key, so ultra must not
    // suppress the 1 and leave the 0.5. Off writes
    // nothing; turning off puts a 1 back to 0.5 once
    // (ui.rs calls texture_distance_high_mat_off; a 1
    // set by hand in F10 goes back too, another value
    // set by hand stays). No variable carries this
    // file key, so `extra` has no word here. Cost:
    // more high-detail texture asked from farther,
    // streaming/VRAM; judge by eye + mip-gap.
    if s.on("texture_distance_high_mat") {
        file.push(("texture_distance_high_mat", "1".into()));
    }
    // Population density (25% to 100%, live in F10 too): the launcher's
    // sliders are the choice, written like the other menu choices; a
    // change made in F10 stays until a slider moves (to_write).
    file.push(("crowd_density", s.get("crowd_density").into()));
    file.push(("traffic_density", s.get("traffic_density").into()));
    file.push(("first_person", s.get("first_person").into()));
    // V-Sync: the F10 menu's own switch (each present waits for the screen's refresh).
    file.push(("vsync", s.get("vsync").into()));
    // V4.26 AMD Anti-Lag 2 (the AMD tab's switch): written on/off at
    // every Play, the same store F10 edits, so there is one truth and
    // turning it off restores off. The engine turns it off by itself
    // while frame generation runs; no variable carries it, so `extra`
    // has no word here.
    file.push(("antilag2", if s.on("antilag2") { "on" } else { "off" }.into()));
    // Native Frame Warp (any card): all nine launcher values written
    // at each Play, the same store F10 edits live, so the rows show
    // the launcher's truth at the start and a change in F10 then
    // stands for the run. Switches are normalised on/off.
    file.push(("frame_warp", if s.on("frame_warp") { "on" } else { "off" }.into()));
    file.push((
        "frame_warp_with_fg",
        if s.on("frame_warp_with_fg") { "on" } else { "off" }.into(),
    ));
    for key in [
        "frame_warp_edge",
        "frame_warp_smoothing",
        "frame_warp_pad_dps",
        "frame_warp_overscan",
        "frame_warp_strength",
        "frame_warp_max_deg",
        "frame_warp_fov",
    ] {
        file.push((key, s.get(key).into()));
    }
    // V4.27 Detail cards (real title keys, the same store F10 edits):
    // at `default` nothing is written, so the title/F10 value stands
    // and no quality is lowered in hiding; a chosen value is written
    // at each Play and hidden from GAME OPTIONS while it stands
    // (`options::managed`).
    if matches!(s.get("detail_lod"), "0.5" | "0.75" | "1" | "1.5" | "2") {
        file.push(("object_detail_distance", s.get("detail_lod").into()));
    }
    if matches!(s.get("detail_post"), "off" | "on") {
        for key in DETAIL_POST_KEYS {
            file.push((key, s.get("detail_post").into()));
        }
    }
    // V4.16 quality groups (visible image decision, off by
    // default): on raises only that group to high; ultra
    // above it in write_title_inis still wins, so the groups
    // are not written while ultra is on. Turning a group off
    // puts its high keys back to default once (ui.rs calls
    // quality_group_off, like ultra_off).
    if !s.on("quality_ultra") {
        for (key, group) in QUALITY_GROUPS {
            if s.on(key) {
                for &k in *group {
                    file.push((k, "high".into()));
                }
            }
        }
        // V4.17 reduced ray tracing (settings-only, off by
        // default in code, activated on Diego's install;
        // V4.32 completed the floor: RT shadows, BVH and
        // mirror join ambient light, reflection and light
        // shadows at `low`, the floor of their scale -- RT
        // at minimum, never off, the scale has no off).
        // Ultra above
        // wins (not written while ultra is on, like the
        // quality groups) and a quality group covering a
        // key wins over the low for that key, so the file
        // never carries both words for one key. Turning it
        // off puts its `low` keys back to `default` once
        // (ui.rs calls rt_reduced_off, like quality_group_off;
        // a `low` set by hand in F10 goes back too, and the
        // divergence warning names these keys while they
        // differ). No variable carries these file keys, so
        // `extra` has no word here.
        if s.on("rt_reduced") {
            for &k in RT_REDUCED_KEYS {
                let covered = QUALITY_GROUPS
                    .iter()
                    .any(|(key, group)| s.on(key) && group.contains(&k));
                if !covered {
                    file.push((k, "low".into()));
                }
            }
        }
    }
    if s.get("window_mode") != "fullscreen" {
        menu.push(("display_mode", s.get("window_mode").into()));
    }
    menu.push(("output", if s.on("hdr") { "1" } else { "0" }.into()));
    menu.push(("prompts", s.get("prompts").into()));
    menu.push(("controls", s.get("input").into()));
    menu.push(("ds_triggers", if s.on("ds_triggers") { "1" } else { "0" }.into()));
    menu.push(("perf_overlay", if s.on("perf_panel") { "1" } else { "0" }.into()));
    // Streamline only where it can run: an NVIDIA card, its files here and
    // DLSS's frame generation asked for (the picker is hidden without one,
    // but an ini can still ask).
    menu.push((
        "fg_backend",
        fg_backend_choice(system::has_nvidia(), streamline_usable(s, layer), s.get("fg_backend")).into(),
    ));
    (file, menu)
}

/// The title's quality options that have an `ultra` level (settings.ini's [untested] page), as
/// the launcher's experimental ultra quality sets them.
pub const ULTRA_KEYS: &[&str] = &[
    "directional_shadow_quality", "global_illumination_quality", "lighting_quality", "local_shadow_quality",
    "mirror_quality", "particle_quality", "reflection_quality", "subsurface_scatter_quality", "tessellation",
    "volumetrics_quality", "water_quality", "alpha_transmission", "bvh_quality", "decal_quality",
    "deepsurface_quality", "fur_display_quality", "hair_gpu_memory_budget", "hair_simulation_quality",
    "texture_streaming_quality", "people_texture_limit", "people_props_texture_limit", "pom_quality",
    "rt_directional_shadows", "rt_local_shadows", "shadow_alpha_shadow_quality", "shadow_grass_shadows",
    "shadow_soft_shadows", "tree_quality", "imposter_quality", "vehicle_texture_limit",
    "volumetrics_lighting_quality", "water_lighting_quality", "water_simulation_quality",
    "water_surface_wave_sim_quality", "water_tessellation_quality", "weapon_texture_limit", "timecycle_quality",
];

/// The ultra quality switch as settings.ini lines: on, every option of [`ULTRA_KEYS`] at `ultra`;
/// off, back to `default` (the title's own) only those that `current` (the file now) has at
/// `ultra`, so that an option set by hand in F10 to another level stays as it is.
fn ultra_values(on: bool, current: &str) -> Values {
    let at_ultra = |k: &str| {
        current.lines().rev().find_map(|l| {
            let (key, value) = l.split_once('=')?;
            key.trim().eq_ignore_ascii_case(k).then(|| value.trim().eq_ignore_ascii_case("ultra"))
        }) == Some(true)
    };
    ULTRA_KEYS
        .iter()
        .filter(|k| on || at_ultra(k))
        .map(|&k| (k, if on { "ultra" } else { "default" }.to_owned()))
        .collect()
}

/// The launcher's record, in the title's data folder, of the values it last wrote to
/// `settings.ini` and `menu_style.ini` at a Play ([`to_write`]).
const WRITTEN: &str = "launcher_written.ini";

/// Of `values` (for the file `name`, `settings` or `menu`), those to write at a Play: each that
/// differs from what the launcher wrote at the last one (`before`, [`WRITTEN`]'s text), or that
/// the file (`now`, its text) has no line for. A value the launcher's pages did not change is
/// left as the file has it, so that a change made in F10 since stays.
#[allow(dead_code)] // V4.03: Play writes every choice; kept for its tests
fn to_write(name: &str, values: &Values, before: &str, now: &str) -> Values {
    values
        .iter()
        .filter(|(k, v)| {
            crate::options::value_in(before, &format!("{name}.{k}")).as_deref() != Some(v.as_str())
                || crate::options::value_in(now, k).is_none()
        })
        .cloned()
        .collect()
}

/// What `controls.ini` takes of the launcher's choices: the mouse's sensitivity and its Y axis,
/// as F10's values have them (`1`, not `1.0`).
pub fn controls_choices(s: &Settings) -> Values {
    let sens = match s.get("mouse_sens") {
        "1.0" => "1",
        "2.0" => "2",
        v => v,
    };
    vec![("sensitivity", sens.to_owned()), ("invert_y", if s.on("invert_y") { "1" } else { "0" }.to_owned())]
}

/// [`WRITTEN`]'s text for the values of a Play.
fn written_text(file: &Values, menu: &Values, controls: &Values) -> String {
    let mut out = String::from("; What the Clancy launcher last wrote to settings.ini, menu_style.ini and controls.ini (it writes a\r\n; value again only when its pages change it, so that a change made in F10 stays).\r\n");
    for (name, values) in [("settings", file), ("menu", menu), ("controls", controls)] {
        for (k, v) in values {
            out.push_str(&format!("{name}.{k} = {v}\r\n"));
        }
    }
    out
}

/// `key`'s value in the file (`now`) where F10 changed it since the launcher wrote it at the last
/// Play (as [`WRITTEN`]'s text, `before`, has it).
fn changed_in_f10(name: &str, key: &str, before: &str, now: &str) -> Option<String> {
    let was = crate::options::value_in(before, &format!("{name}.{key}"))?;
    let is = crate::options::value_in(now, key)?;
    (!is.eq_ignore_ascii_case(&was)).then_some(is)
}

/// The launcher's choices F10 changed since the last Play, as the launcher keeps them: from
/// [`WRITTEN`]'s text (`before`), `settings.ini`'s and `menu_style.ini`'s (`settings`, `menu`);
/// `dlss`, whether a DLSS choice can be kept. Nothing before a Play of a launcher that keeps the
/// record (who changed what is not known then).
pub fn f10_changes(before: &str, settings: &str, menu: &str, controls: &str, dlss: bool) -> Vec<(&'static str, String)> {
    let mut out: Vec<(&'static str, String)> = Vec::new();
    match changed_in_f10("controls", "sensitivity", before, controls).as_deref() {
        Some("1") => out.push(("mouse_sens", "1.0".into())),
        Some("2") => out.push(("mouse_sens", "2.0".into())),
        Some(v) => out.push(("mouse_sens", v.to_owned())),
        None => {}
    }
    match changed_in_f10("controls", "invert_y", before, controls).as_deref() {
        Some("1") => out.push(("invert_y", "on".into())),
        Some("0") => out.push(("invert_y", "off".into())),
        _ => {}
    }
    let st = |k: &str| changed_in_f10("settings", k, before, settings);
    let mn = |k: &str| changed_in_f10("menu", k, before, menu);
    let now = |k: &str| crate::options::value_in(settings, k);
    for (file_key, key) in [
        ("vsync", "vsync"),
        ("first_person", "first_person"),
        ("texture_detail", "texture_detail"),
        ("texture_upgrades_a_frame", "texture_upgrades"),
        ("upscaler_sharpening", "sharpening"),
        ("crowd_density", "crowd_density"),
        ("traffic_density", "traffic_density"),
    ] {
        if let Some(v) = st(file_key) {
            out.push((key, v));
        }
    }
    if let Some(v) = st("language") {
        out.push(("language", if v == "default" { "auto".into() } else { v }));
    }
    // Any cap the launcher's slider takes (15..=240): F10's 120/240 steps
    // used to be dropped here and the old cap came back at the next Play.
    if let Some(v) = st("frame_rate").filter(|v| v.parse::<u32>().is_ok_and(|r| RATE_RANGE.contains(&r))) {
        out.push(("frame_rate", v));
    }
    const MODES: [&str; 6] = ["native", "ultra quality", "quality", "balanced", "performance", "ultra performance"];
    if st("upscaler").is_some() || st("upscaler_mode").is_some() || st("scaling_mode").is_some() {
        match (now("upscaler").as_deref(), now("upscaler_mode")) {
            (Some("off"), _) => out.push(("upscaler", if now("scaling_mode").as_deref() == Some("1/1") { "game taa native".into() } else { "game taa".into() })),
            (Some(by @ ("fsr" | "dlss")), Some(mode)) if (by == "fsr" || dlss) && MODES.contains(&mode.as_str()) => {
                out.push(("upscaler", format!("{by} {mode}")));
            }
            _ => {}
        }
    }
    if st("frame_generation").is_some() || st("frame_generator").is_some() {
        match (now("frame_generation").as_deref(), now("frame_generator")) {
            (Some("off"), _) => out.push(("frame_generation", "off".into())),
            (Some(factor), Some(by)) => {
                let choice = format!("{by} {factor}");
                if ["dlss 2x", "dlss 3x", "dlss 4x", "fsr 2x", "mvfg 2x", "mvfg 3x", "mvfg 4x", "xess 2x", "xess 3x", "xess 4x"].contains(&choice.as_str())
                    && (by != "dlss" || dlss)
                {
                    out.push(("frame_generation", choice));
                }
            }
            _ => {}
        }
    }
    for (file_key, key) in [("prompts", "prompts"), ("controls", "input")] {
        if let Some(v) = mn(file_key) {
            out.push((key, v));
        }
    }
    // Only the two backends the picker offers come back from F10; a strange
    // value there does not enter the launcher's ini to be written again.
    if let Some(v) = mn("fg_backend") {
        let v = v.trim().to_ascii_lowercase();
        if v == "ngx" || v == "streamline" {
            out.push(("fg_backend", v));
        }
    }
    for (file_key, key) in [("ds_triggers", "ds_triggers"), ("perf_overlay", "perf_panel"), ("output", "hdr")] {
        match mn(file_key).as_deref() {
            Some("1") => out.push((key, "on".into())),
            Some("0") => out.push((key, "off".into())),
            _ => {}
        }
    }
    out
}

/// [`f10_changes`] for `game_dir`'s title in `layer`'s data folder.
pub fn f10_changes_of(layer: &Layer, game_dir: &str, dlss: bool) -> Vec<(&'static str, String)> {
    let Some(id) = crate::paths::title_id(game_dir) else { return Vec::new() };
    let data = layer.home.join("data").join(id);
    let read = |name: &str| crate::options::read_text(&data.join(name));
    let controls = crate::options::read_text(&crate::options::controls_path(layer));
    f10_changes(&read(WRITTEN), &read("settings.ini"), &read("menu_style.ini"), &controls, dlss)
}

/// The ultra quality switch turned off: the options it put at `ultra` back to the title's own,
/// in the `settings.ini` of `game_dir`'s title (nothing where its id is not known).
pub fn ultra_off(layer: &Layer, game_dir: &str) -> std::io::Result<()> {
    let Some(id) = crate::paths::title_id(game_dir) else { return Ok(()) };
    let ini = layer.home.join("data").join(id).join("settings.ini");
    let now = match std::fs::read(&ini) {
        Ok(b) => crate::options::decode(&b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let back = ultra_values(false, &now);
    if back.is_empty() { Ok(()) } else { set_ini_values(&ini, &back) }
}

/// V4.16 quality groups: the launcher switch and the
/// settings.ini keys it raises to `high` while on.
pub const QUALITY_GROUPS: &[(&str, &[&str])] = &[
    ("quality_shadows", &["directional_shadow_quality", "local_shadow_quality"]),
    ("quality_rt", &["rt_directional_shadows", "rt_local_shadows", "bvh_quality"]),
    ("quality_reflection", &["reflection_quality", "mirror_quality", "global_illumination_quality"]),
];

/// V4.17 reduced ray tracing, completed in V4.32: the
/// settings.ini keys the `rt_reduced` switch puts at `low`
/// while on -- ambient light, reflection and light shadows
/// plus the ray-traced shadows, the BVH structure and the
/// mirror, so the minimum no longer depends on what the
/// file happened to carry. This is ray tracing at its
/// floor, never off: the title's scale has no `off`, and
/// the switch's text says so. Turning it off puts these
/// `low` keys back to `default` (a hand-set `low` in F10
/// goes back too, declared in the text).
pub const RT_REDUCED_KEYS: &[&str] = &[
    "global_illumination_quality", "reflection_quality", "local_shadow_quality",
    "rt_directional_shadows", "rt_local_shadows", "bvh_quality", "mirror_quality",
];

/// `keys` that sit at `from` in the title's `settings.ini`
/// back to the title's own (`default`), once, like
/// [`ultra_off`]. A key set by hand to another level stays.
fn keys_back_to_default(
    layer: &Layer,
    game_dir: &str,
    keys: &[&'static str],
    from: &str,
) -> std::io::Result<()> {
    keys_back_to(layer, game_dir, keys, from, "default")
}

/// [`keys_back_to_default`] to a named value instead of the
/// title's own: the V4.19 high-material distance returns to
/// the 0.5 this install started from, not to an unknown
/// title default that would silently move the A/B baseline.
fn keys_back_to(
    layer: &Layer,
    game_dir: &str,
    keys: &[&'static str],
    from: &str,
    to: &str,
) -> std::io::Result<()> {
    let Some(id) = crate::paths::title_id(game_dir) else { return Ok(()) };
    let ini = layer.home.join("data").join(id).join("settings.ini");
    let now = match std::fs::read(&ini) {
        Ok(b) => crate::options::decode(&b),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let back: Values = keys
        .iter()
        .filter(|k| {
            now.lines().rev().find_map(|l| {
                let (name, value) = l.split_once('=')?;
                name.trim().eq_ignore_ascii_case(k).then(|| value.trim().eq_ignore_ascii_case(from))
            }) == Some(true)
        })
        .map(|&k| (k, to.to_owned()))
        .collect();
    if back.is_empty() { Ok(()) } else { set_ini_values(&ini, &back) }
}

/// A quality group turned off: its keys that sit at `high`
/// back to the title's own (`default`), once.
pub fn quality_group_off(layer: &Layer, game_dir: &str, key: &str) -> std::io::Result<()> {
    let Some((_, group)) = QUALITY_GROUPS.iter().find(|(k, _)| *k == key) else { return Ok(()) };
    keys_back_to_default(layer, game_dir, group, "high")
}

/// Reduced ray tracing turned off: its keys that sit at
/// `low` back to the title's own (`default`), once. A
/// `low` set by hand in F10 goes back too (declared in the
/// switch's text); another level set by hand stays.
pub fn rt_reduced_off(layer: &Layer, game_dir: &str) -> std::io::Result<()> {
    keys_back_to_default(layer, game_dir, RT_REDUCED_KEYS, "low")
}

/// High-detail material distance turned off: a `1` in the
/// file back to the 0.5 it started from, once. A `1` set by
/// hand in F10 goes back too (declared in the switch's
/// text); another value set by hand stays.
pub fn texture_distance_high_mat_off(layer: &Layer, game_dir: &str) -> std::io::Result<()> {
    keys_back_to(layer, game_dir, &["texture_distance_high_mat"], "1", "0.5")
}

/// The translator's version the shader cache keys on, as `clancy.exe shader-key` says it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ShaderKey {
    /// `manifest <baseline>.<epoch>` (the release check's manifest), or `sources <digest>`
    /// (every program keyed on the translator's sources): what the launcher keeps of the last
    /// start (`shaders_seen`).
    pub version: String,
    /// The programs of the release check's corpus.
    pub programs: usize,
    /// The programs whose output changed at each epoch.
    pub changed: Vec<(u32, usize)>,
}

/// What `layer`'s `clancy.exe shader-key` says; `None` where it cannot be asked (an older
/// executable).
pub fn shader_key(layer: &Layer) -> Option<ShaderKey> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new(&layer.exe).arg("shader-key").creation_flags(0x0800_0000).output().ok()?;
    if !out.status.success() {
        return None;
    }
    parse_shader_key(&String::from_utf8_lossy(&out.stdout))
}

/// `clancy.exe shader-key`'s lines (other lines, the D3D12 runtime's among them, passed over).
fn parse_shader_key(text: &str) -> Option<ShaderKey> {
    let mut key = ShaderKey::default();
    for line in text.lines().map(str::trim) {
        if let Some(version) = line.strip_prefix("key ") {
            key.version = version.to_owned();
        } else if let Some(n) = line.strip_prefix("programs ") {
            key.programs = n.parse().ok()?;
        } else if let Some(list) = line.strip_prefix("changed") {
            for pair in list.split_whitespace() {
                let (epoch, n) = pair.split_once(':')?;
                key.changed.push((epoch.parse().ok()?, n.parse().ok()?));
            }
        }
    }
    (!key.version.is_empty()).then_some(key)
}

/// Whether the start after `seen` (the version of the last start, `shaders_seen`; empty before
/// the first) translates enough shaders again to say so: every one where the cache keys on the
/// sources or the manifest's series is another, else those whose output changed at an epoch
/// after the one seen, said where they are at least a twentieth of the corpus (some of the
/// game's ~26,000 programs translated again take seconds, not minutes). A host the release
/// check did not translate for (`clancy shader-manifest`'s profiles) translates everything
/// again whenever the sources change, which this cannot tell.
pub fn shaders_notice(seen: &str, now: &ShaderKey) -> bool {
    if seen == now.version {
        return false;
    }
    let manifest = |v: &str| v.strip_prefix("manifest ")?.split_once('.').map(|(b, e)| (b.to_owned(), e.to_owned()));
    let (Some((base, _)), Some((seen_base, seen_epoch))) = (manifest(&now.version), manifest(seen)) else {
        return true;
    };
    let Ok(seen_epoch) = seen_epoch.parse::<u32>() else { return true };
    if base != seen_base {
        return true;
    }
    let changed: usize = now.changed.iter().filter(|(e, _)| *e > seen_epoch).map(|(_, n)| n).sum();
    changed * 20 >= now.programs.max(1)
}

/// Backups of the saves kept, the newest.
const SAVE_BACKUPS: usize = 5;

/// The title's saves (`data\<title>\saves` and `storage`) copied into
/// `backups\saves-<stamp>` before a start; the oldest beyond [`SAVE_BACKUPS`] removed.
/// Nothing when there are no saves yet. The saves are small (a few MB).
pub fn backup_saves(data: &Path, backups: &Path, stamp: &str) -> std::io::Result<Option<PathBuf>> {
    let to = copy_saves(data, backups, stamp)?;
    if to.is_some() {
        prune_backups(backups)?;
    }
    Ok(to)
}

/// The title's saves (`saves` and `storage` of `data`) copied into `backups\saves-<stamp>`;
/// nothing when there are none.
fn copy_saves(data: &Path, backups: &Path, stamp: &str) -> std::io::Result<Option<PathBuf>> {
    let parts: Vec<&str> = SAVE_PARTS.into_iter().filter(|p| data.join(p).is_dir()).collect();
    if parts.is_empty() {
        return Ok(None);
    }
    let to = backups.join(format!("saves-{stamp}"));
    for p in &parts {
        copy_tree(&data.join(p), &to.join(p))?;
    }
    Ok(Some(to))
}

/// The backups of the saves beyond [`SAVE_BACKUPS`], the oldest, removed.
fn prune_backups(backups: &Path) -> std::io::Result<()> {
    let mut kept: Vec<PathBuf> = std::fs::read_dir(backups)?
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| p.is_dir() && p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("saves-")))
        .collect();
    kept.sort();
    while kept.len() > SAVE_BACKUPS {
        let _ = std::fs::remove_dir_all(kept.remove(0));
    }
    Ok(())
}

/// What of a title's data folder is its saves: the saves themselves and its persistent local
/// storage.
const SAVE_PARTS: [&str; 2] = ["saves", "storage"];

/// The folder holding the title's saves (its `saves` folder in it) that a folder picked to
/// import from stands for: a backup (`backups\saves-<stamp>`), a title's data folder, another
/// install (Clancy or a fork: `data\<title>`), its `data` folder, or the `saves` folder itself.
pub fn saves_source(picked: &Path, title: &str) -> Option<PathBuf> {
    let base = match picked.file_name() {
        Some(n) if n.eq_ignore_ascii_case("saves") => picked.parent()?,
        _ => picked,
    };
    [base.to_path_buf(), base.join(title), base.join("data").join(title)].into_iter().find(|c| c.join("saves").is_dir())
}

/// The saves of `from` (a [`saves_source`]) put in place of the title's in `data`, after those
/// are copied into `backups\saves-<stamp>`. Each part goes in whole, copied beside and then
/// renamed over: a merge could keep a container's newer version (the highest wins,
/// `xgamesave`) over the one imported. A part `from` lacks stays as it is. The backups beyond
/// [`SAVE_BACKUPS`] are pruned after the import, since `from` may be one of them. The backup
/// made, if there were saves to keep.
pub fn replace_saves(from: &Path, data: &Path, backups: &Path, stamp: &str) -> std::io::Result<Option<PathBuf>> {
    let kept = copy_saves(data, backups, stamp)?;
    for p in SAVE_PARTS {
        let source = from.join(p);
        if !source.is_dir() {
            continue;
        }
        let new = data.join(format!("{p}.import"));
        if new.exists() {
            std::fs::remove_dir_all(&new)?;
        }
        copy_tree(&source, &new)?;
        let to = data.join(p);
        if to.exists() {
            std::fs::remove_dir_all(&to)?;
        }
        std::fs::rename(&new, &to)?;
    }
    if kept.is_some() {
        prune_backups(backups)?;
    }
    Ok(kept)
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let e = e?;
        let path = e.path();
        if path.is_dir() {
            copy_tree(&path, &to.join(e.file_name()))?;
        } else {
            std::fs::copy(&path, to.join(e.file_name()))?;
        }
    }
    Ok(())
}

/// The frame-rate caps the title's menu (F10) and `settings.ini` take.
const RATE_STEPS: [u32; 5] = [30, 40, 60, 120, 240];
/// The frame-rate caps the launcher offers: any whole number between.
pub const RATE_RANGE: std::ops::RangeInclusive<u32> = 15..=240;

/// The frame-rate cap a settings value asks for, within [`RATE_RANGE`]; 60 for anything else.
pub fn frame_rate(value: &str) -> u32 {
    value.trim().parse::<u32>().ok().filter(|r| RATE_RANGE.contains(r)).unwrap_or(60)
}

/// `values` set in the ini file at `path`, every other line kept: the last line of a key
/// replaced (case ignored), a key with none appended. UTF-8 with no byte-order mark. A file
/// that would not change is not written (one made read-only by hand stays as it is).
pub fn set_ini_values(path: &Path, values: &Values) -> std::io::Result<()> {
    if values.is_empty() {
        return Ok(());
    }
    // Read as the F10 side reads it (UTF-16 by BOM too); a file that is
    // there but cannot be read is left as it is, never replaced by only
    // the launcher's keys.
    let old = match std::fs::read(path) {
        Ok(b) => Some(crate::options::decode(&b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e),
    };
    let mut lines: Vec<String> = old.as_deref().map(|t| t.lines().map(str::to_owned).collect()).unwrap_or_default();
    for (k, v) in values {
        let line = format!("{k} = {v}");
        // Split on '=' instead of slicing at the key's byte length: a
        // line whose key carries a multi-byte character (`Configuracao`
        // with a cedilla) used to slice inside it and panic on PLAY.
        let at = lines.iter().rposition(|l| {
            l.trim_start()
                .split_once('=')
                .is_some_and(|(key, _)| key.trim().eq_ignore_ascii_case(k))
        });
        match at {
            Some(i) => lines[i] = line,
            None => lines.push(line),
        }
    }
    let mut text = lines.join("\r\n");
    text.push_str("\r\n");
    if old.as_deref() == Some(text.as_str()) {
        return Ok(());
    }
    crate::options::write_atomically(path, &text)
}

/// The environment `clancy.exe` starts with, in order (a later name replaces an earlier one, the
/// case of names ignored).
/// The `extra` setting as (variables, rejected pieces). Separators are
/// `;` and whitespace (space, tab, newline), so both the `;`-joined and
/// the space-joined spellings parse; spaces around `=` are allowed. A
/// piece is `CLANCY_NAME=value` (the name in any case, normalized to
/// upper case); the value may be double-quoted to hold spaces or `;`.
/// Anything else is rejected whole and returned, so the caller can say
/// it instead of dropping it in silence. Duplicates are all returned;
/// applying them in order makes the last one win.
pub(crate) fn parse_extra(extra: &str) -> (Vec<(String, String)>, Vec<String>) {
    let chars: Vec<char> = extra.chars().collect();
    let mut vars = Vec::new();
    let mut rejected = Vec::new();
    let mut i = 0;
    let sep = |c: char| c == ';' || c.is_whitespace();
    while i < chars.len() {
        while i < chars.len() && sep(chars[i]) {
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        let start = i;
        while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
            i += 1;
        }
        let name: String = chars[start..i].iter().collect();
        let mut j = i;
        while j < chars.len() && chars[j].is_whitespace() {
            j += 1;
        }
        if name.is_empty() || j >= chars.len() || chars[j] != '=' {
            // Not NAME=value: reject up to the next separator.
            while i < chars.len() && !sep(chars[i]) {
                i += 1;
            }
            rejected.push(chars[start..i].iter().collect());
            continue;
        }
        i = j + 1;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        // `CLANCY_A= CLANCY_B=1`: A's value is empty, B is its own piece.
        let value = if i < chars.len() && chars[i] == '"' {
            i += 1;
            let from = i;
            while i < chars.len() && chars[i] != '"' {
                i += 1;
            }
            if i >= chars.len() {
                rejected.push(chars[start..i].iter().collect());
                continue;
            }
            let value: String = chars[from..i].iter().collect();
            i += 1;
            if i < chars.len() && !sep(chars[i]) {
                while i < chars.len() && !sep(chars[i]) {
                    i += 1;
                }
                rejected.push(chars[start..i].iter().collect());
                continue;
            }
            value
        } else if looks_like_variable(&chars, i) {
            String::new()
        } else {
            let from = i;
            while i < chars.len() && !sep(chars[i]) {
                i += 1;
            }
            chars[from..i].iter().collect()
        };
        let ok = name.len() > 7
            && name[..7].eq_ignore_ascii_case("CLANCY_")
            && name[7..].bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
        if ok {
            vars.push((name.to_ascii_uppercase(), value));
        } else {
            rejected.push(format!("{name}={value}"));
        }
    }
    (vars, rejected)
}

/// Whether `chars[from..]` starts another `CLANCY_NAME=` piece (so the
/// value before it is empty, not that piece's text).
fn looks_like_variable(chars: &[char], from: usize) -> bool {
    let mut i = from;
    while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
        i += 1;
    }
    let name: String = chars[from..i].iter().collect();
    while i < chars.len() && chars[i].is_whitespace() {
        i += 1;
    }
    name.len() > 7
        && name[..7].eq_ignore_ascii_case("CLANCY_")
        && i < chars.len()
        && chars[i] == '='
}

pub fn environment(s: &Settings, layer: &Layer, files_written: bool, stamp: &str) -> Vec<(String, String)> {
    let mut e: Vec<(String, String)> = Vec::new();
    let set = |e: &mut Vec<(String, String)>, k: &str, v: String| {
        e.retain(|(n, _)| !n.eq_ignore_ascii_case(k));
        e.push((k.to_owned(), v));
    };
    let bin = &layer.bin;
    set(&mut e, "CLANCY_GAME_DIR", s.get("game_dir").trim().to_owned());
    set(&mut e, "CLANCY_DATA_DIR", layer.home.join("data").display().to_string());
    set(&mut e, "CLANCY_CACHE_DIR", crate::paths::cache_dir(&layer.home, s.get("cache_dir")).display().to_string());
    if let Some(r) = &layer.replace {
        set(&mut e, "CLANCY_SHADER_REPLACE", r.display().to_string());
    }
    if s.on("skip_intro") {
        set(&mut e, "CLANCY_SKIP_INTRO", "1".into());
    }
    if s.get("window_mode") == "fullscreen" {
        set(&mut e, "CLANCY_DISPLAY_MODE", "fullscreen".into());
    }
    if s.on("screen_size") {
        set(&mut e, "CLANCY_DISPLAY_SIZE", "host".into());
    }
    if has_dlss(Some(layer)) {
        set(&mut e, "CLANCY_DLSS_PATH", bin.join("dlss").display().to_string());
    }
    // Intel's frame generation is a swap chain of its own, asked for by variable; the game's
    // own frame generation stays off with it (`frame_generation`'s `_` arm).
    if let Some(factor) = xess_factor(&effective_frame_generation(s))
        && !(s.on("amd_neural")
            && crate::amdneural::fg_mode(s.get("amd_neural_fg")) != crate::amdneural::FgMode::Off)
        && has_xess(Some(layer))
    {
        set(&mut e, "CLANCY_XESS_FG", factor.into());
        set(&mut e, "CLANCY_XESS_PATH", bin.join("xess").display().to_string());
    }
    if let Some(size) = resolution_variable(s.get("resolution"), s.get("monitor")) {
        set(&mut e, "CLANCY_RESOLUTION", size);
    }
    // The monitor the game is shown on, where it is not the primary (`clancy_gpu` `monitor`).
    if s.get("monitor") != "primary" && !s.get("monitor").is_empty() {
        set(&mut e, "CLANCY_MONITOR", s.get("monitor").into());
    }
    if has_fsr(Some(layer)) {
        set(&mut e, "CLANCY_FSR_PATH", bin.join("fsr").display().to_string());
        if s.get("fsr_version") == "3.1" {
            set(&mut e, "CLANCY_FSR_VERSION", "3".into());
        }
    }
    if !files_written {
        // No title id to find the game's files by: the choices as variables.
        // (`texture_upgrades_a_frame` has no variable in the engine --
        // its setting there is `env: None` -- so that one choice cannot
        // be passed this way; no invented `CLANCY_` name is set for it.)
        let (file, menu) = menu_choices(s, Some(layer));
        let names = [
            ("language", "CLANCY_LANGUAGE"),
            ("resolution", "CLANCY_RESOLUTION"),
            ("upscaler", "CLANCY_UPSCALER"),
            ("frame_rate", "CLANCY_FRAME_RATE"),
            ("output", "CLANCY_HDR"),
            ("upscaler_sharpening", "CLANCY_SHARPENING"),
            ("exposure", "CLANCY_EXPOSURE"),
            ("frame_generation", "CLANCY_FRAME_GENERATION"),
            ("frame_generator", "CLANCY_FRAME_GENERATOR"),
            ("texture_detail", "CLANCY_TEXTURE_DETAIL"),
            ("vsync", "CLANCY_VSYNC"),
            ("crowd_density", "CLANCY_CROWD_DENSITY"),
            ("traffic_density", "CLANCY_TRAFFIC_DENSITY"),
            ("first_person", "CLANCY_FIRST_PERSON"),
            ("display_mode", "CLANCY_DISPLAY_MODE"),
            ("prompts", "CLANCY_PROMPTS"),
            ("controls", "CLANCY_CONTROLS"),
            ("ds_triggers", "CLANCY_DS_TRIGGERS"),
            ("perf_overlay", "CLANCY_PERF_OVERLAY"),
            ("fg_backend", "CLANCY_FG_BACKEND"),
        ];
        for (k, v) in file.iter().chain(menu.iter()) {
            if *k == "upscaler_mode" {
                let scale = match v.as_str() {
                    "native" => "1",
                    "quality" => "0.667",
                    "balanced" => "0.58",
                    "performance" => "0.5",
                    "ultra quality" => "0.77",
                    "ultra performance" => "0.333",
                    _ => continue,
                };
                set(&mut e, "CLANCY_UPSCALER_SCALE", scale.into());
                continue;
            }
            if v != "default"
                && let Some((_, name)) = names.iter().find(|(n, _)| n == k)
            {
                set(&mut e, name, v.clone());
            }
        }
    }
    // With the game's files written, the mouse is in controls.ini ([`controls_choices`]).
    if !files_written && s.get("mouse_sens") != "1.0" {
        set(&mut e, "CLANCY_MOUSE_SENS", s.get("mouse_sens").into());
    }
    if !files_written && s.on("invert_y") {
        set(&mut e, "CLANCY_MOUSE_INVERT_Y", "1".into());
    }
    match s.get("audio_lock") {
        "on" => set(&mut e, "CLANCY_AUDIO_LOCK", "1".into()),
        "off" => set(&mut e, "CLANCY_AUDIO_LOCK", "0".into()),
        _ => {}
    }
    // The weather fix (experimental, off by default): asked for here, else F10 and settings.ini decide.
    if s.on("weather_fix") {
        set(&mut e, "CLANCY_WEATHER_FIX", "1".into());
    }
    // Opacity micromaps: on by default where the card has ray tracing tier 1.2 (the layer checks
    // it and leaves them off below it); the switch turned off asks them off.
    if !s.on("rt_omm") {
        set(&mut e, "CLANCY_RT_OMM", "0".into());
    }
    // A cap between the menu's steps (45, 50, 75...): the variable takes any whole number.
    let rate = frame_rate(s.get("frame_rate"));
    if !RATE_STEPS.contains(&rate) {
        set(&mut e, "CLANCY_FRAME_RATE", rate.to_string());
    }
    // Nintendo and other pads through SDL3 (its own folder, so that it is read only when asked
    // for: with it the DualSense's trigger effects and light bar are not sent).
    if s.on("sdl_pads") && has_sdl(Some(layer)) {
        set(&mut e, "CLANCY_SDL_PATH", bin.join("sdl").display().to_string());
    }
    // Even pacing is the layer's own pacer: under XeSS frame
    // generation (Intel's swapchain paces) it stands down, and the
    // Display page says so where the switch is (V4.27).
    if s.on("even_pacing") && !even_pacing_paused(s) {
        set(&mut e, "CLANCY_EVEN_PACING", "1".into());
    }
    if s.on("metrics") {
        set(&mut e, "CLANCY_METRICS", layer.home.join("logs").join(format!("metrics-{stamp}.csv")).display().to_string());
    }
    // The process above the desktop's other programs, and its presenting thread in Windows'
    // Games task (Advanced; off until measured).
    if s.on("priority") {
        set(&mut e, "CLANCY_PRIORITY", "above_normal".into());
    }
    if s.on("mmcss") {
        set(&mut e, "CLANCY_MMCSS", "1".into());
    }
    if s.get("pipeline_wait") != "off" {
        set(&mut e, "CLANCY_PIPELINE_WAIT_MS", s.get("pipeline_wait").into());
    }
    // The Mods page's switch: no mod of the mods folders loaded (`clancy.exe`'s `load_mods`).
    if !s.on("mods") {
        set(&mut e, "CLANCY_NO_MODS", "1".into());
    }
    // The Jogo e Mod store switches (off by default): content the player
    // owns, declared offline; absent when nothing is chosen.
    if let Some(owned) = owned_env(s) {
        set(&mut e, "CLANCY_OWNED", owned);
    }
    // The crash minidump opt-in (off by default): the variable is the
    // contract with the engine and the record in the launch line; the
    // dump itself is armed per user in Windows Error Reporting by
    // `services::set_minidump`, so it works even where the engine's own
    // crash path never runs. Absent while off, as every opt-in here.
    if s.on("crash_minidump") {
        set(&mut e, "CLANCY_CRASH_MINIDUMP", "1".into());
    }
    // V4.02 image options, off by default: absent while off, so an A/B
    // toggle writes no `=0` anywhere. `extra` below still wins (the
    // presets ship CLANCY_ANISOTROPY=16 there) and the Quality page
    // names that instead of letting the switch look like the truth.
    if s.on("anisotropy_16x") {
        set(&mut e, "CLANCY_ANISOTROPY", "16".into());
    }
    if s.on("amd_texture_distance") {
        set(&mut e, "CLANCY_AMD_TEXTURE_DISTANCE", "1".into());
    }
    // V4.06 A/B cells, off by default: absent while off, so an A/B
    // toggle writes no `=0` anywhere. `extra` below still wins and
    // the Advanced page lists the override instead of letting the
    // switch look like the truth. No preset sets these switches or
    // flags, so applying a preset never reapplies over a choice
    // made here (a manual flag in `extra` is preserved by the
    // preset merge, as every unmanaged flag is).
    if s.on("drain_visible_extra") {
        // Visible mip groups may pass the drain cap on a 12 MiB
        // extra allowance a drain (V4.04); invisible groups stay
        // cap-bound. Cost: upload peaks, possible submit hitch.
        set(&mut e, "CLANCY_DRAIN_VISIBLE_EXTRA_MB", "12".into());
    }
    if s.on("diag_counters") {
        // Counters only, no behaviour change (V4.07 extends the
        // V4.06 set with the two judges it lacked): mip
        // wanted-vs-shown, descriptor census, drain cap/EMA,
        // DirectStorage queue/inflight/wait/fallback counters and
        // texture age/deferred-visible, plus the DXGI budget line
        // at info on the existing memory-line cadence and a
        // one-time alphabetical dump of effective flags so the
        // diff between A/B legs is only the cell. Cost: log
        // volume (DS report every ~5 s, ~150 dump lines once),
        // tiny CPU; identical on both sides of an A/B.
        set(&mut e, "CLANCY_MIP_GAP", "1".into());
        set(&mut e, "CLANCY_DESCRIPTOR_CENSUS", "1".into());
        set(&mut e, "CLANCY_DRAIN_STATS", "1".into());
        set(&mut e, "CLANCY_DS_STATS", "1".into());
        set(&mut e, "CLANCY_TEX_AGE", "1".into());
        set(&mut e, "CLANCY_DXGI_BUDGET_LOG", "1".into());
        set(&mut e, "CLANCY_FLAG_DUMP", "1".into());
        // V4.11 orphan counters join the diagnostic set (log
        // only): detile refusals, wait/miss/bind/owned and
        // ExecuteIndirect drop reasons.
        set(&mut e, "CLANCY_DETILE_STATS", "1".into());
        set(&mut e, "CLANCY_VODKA_STATS", "1".into());
        set(&mut e, "CLANCY_INDIRECT_STATS", "1".into());
        // V4.12: hash/compare passes over copies at info (the
        // CARD_FETCH volume judge), counting only.
        set(&mut e, "CLANCY_CARD_PASSES_LOG", "1".into());
        // V4.13: kernel C++ counter deltas on the compare
        // line, counting only.
        set(&mut e, "CLANCY_HEAP_KERNEL_COUNTERS", "1".into());
        // V4.15: the preparing split by stage (submitzones'
        // existing submission-stage averages + submit_split
        // histogram/population every 1,000 submissions),
        // counting only. Without it the preparing tail had
        // no named owner in a diagnostic session's log.
        set(&mut e, "CLANCY_SUBMIT_TIMES", "1".into());
    }
    if s.on("detile_joblist") {
        // One GPU detile dispatch per run segment (job list)
        // instead of one per piece; inert without GPU detile,
        // which the presets ship. Fallback stays per piece.
        set(&mut e, "CLANCY_DETILE_JOBLIST", "1".into());
    }
    if s.on("detile_joblist_group") {
        // Group job-list segments across arena rolls; inert
        // without the job-list switch above (the page says so
        // and disables this switch until that one is on).
        set(&mut e, "CLANCY_DETILE_JOBLIST_GROUP", "1".into());
    }
    // V4.08 Ryzen oversubscription cells, off by default: a
    // choice of `off` writes nothing (engine/preset stands).
    // `ryzen_ds`/`ryzen_early` name flags the presets ship in
    // `extra` (6 / 4): the cell wins over that preset value
    // only, visibly (cell_overrides); a different manual value
    // in `extra` still has the last word, as everywhere here.
    if s.get("ryzen_thin") != "off" {
        set(&mut e, "CLANCY_THIN_THREADS", s.get("ryzen_thin").into());
    }
    if s.on("thin_priority_demand") {
        set(&mut e, "CLANCY_THIN_PRIORITY", "demand".into());
    }
    if s.get("ryzen_ds") != "off" {
        set(&mut e, "CLANCY_DSTORAGE_WORKERS", s.get("ryzen_ds").into());
    }
    if s.get("ryzen_early") != "off" {
        set(&mut e, "CLANCY_EARLY_THREADS", s.get("ryzen_early").into());
    }
    if s.on("cores_reserve1") {
        set(&mut e, "CLANCY_CORES", "reserve1".into());
    }
    if s.on("pipeline_inworld_1") {
        set(&mut e, "CLANCY_IN_WORLD_PIPELINE_WORKERS", "1".into());
    }
    if s.on("recording_6") {
        // 5 -> 6 recording threads; the engine then turns the
        // title's async compute off (track slots). Declared in
        // the note; last cell of the ladder, not a free step.
        set(&mut e, "CLANCY_SUBRENDER_WORKERS", "6".into());
    }
    if s.on("paging_heartbeat_stats") {
        // Counter only: the two unbounded waits wake every
        // 50 ms and count how long they waited; nothing is
        // released or shed by this switch.
        set(&mut e, "CLANCY_PAGING_HEARTBEAT", "1".into());
    }
    if s.on("kept_trim_outside") {
        set(&mut e, "CLANCY_KEPT_TRIM_OUTSIDE", "1".into());
    }
    if s.on("hosted_retry") {
        set(&mut e, "CLANCY_HOSTED_RETRY", "1".into());
    }
    // V4.09 descriptor/CopyBatch cells, off by default.
    if s.on("dynamic_chunk") {
        // Descriptor allocation in 1024-slot chunks per
        // recording thread: less heap-lock wait, but chunk
        // remainders retain live slots (census names them).
        set(&mut e, "CLANCY_DYNAMIC_CHUNK", "1024".into());
    }
    if s.on("async_compute") {
        // The title's compute queues on a true compute queue.
        // Late cell: a full GPU can regress; judge lows.
        set(&mut e, "CLANCY_ASYNC_COMPUTE", "1".into());
    }
    if s.on("remake_stats") {
        set(&mut e, "CLANCY_REMAKE_STATS", "1".into());
    }
    if s.on("copy_flush_stats") {
        set(&mut e, "CLANCY_COPY_FLUSH_STATS", "1".into());
    }
    if s.on("root_stats") {
        set(&mut e, "CLANCY_ROOT_STATS", "1".into());
    }
    // V4.22 own-technology cells: counters, a local route
    // index, a shadow pressure plan and honest switches,
    // off by default in code, the safe ones activated on
    // Diego's install with the switch to turn off; extra
    // keeps the last word and no preset sets them.
    // route_warm stays OFF there and pressure_governor
    // ships shadow (declared exceptions). detile_bytes
    // writes only CLANCY_DETILE_STATS (diag_counters also
    // writes it; either on counts). submit_coalesce and
    // submit_ahead were already on via the preset extra;
    // the cells make them honest, effective unchanged.
    if s.on("session_report") {
        set(&mut e, "CLANCY_SESSION_REPORT", "1".into());
    }
    if s.on("route_index") {
        set(&mut e, "CLANCY_ROUTE_INDEX", "1".into());
    }
    if s.on("route_warm") {
        set(&mut e, "CLANCY_ROUTE_WARM", "1".into());
    }
    if s.on("pass_submit_census") {
        set(&mut e, "CLANCY_PASS_SUBMIT_CENSUS", "1".into());
    }
    if s.on("detile_bytes") {
        set(&mut e, "CLANCY_DETILE_STATS", "1".into());
    }
    if s.on("submit_coalesce") {
        set(&mut e, "CLANCY_OPT_SUBMIT_COALESCE", "1".into());
    }
    if s.on("submit_ahead") {
        set(&mut e, "CLANCY_SUBMIT_AHEAD", "1".into());
    }
    if matches!(s.get("pressure_governor"), "shadow" | "enforce") {
        set(&mut e, "CLANCY_PRESSURE_GOVERNOR", s.get("pressure_governor").into());
    }
    // V4.23 Mandy 2.1.0 audit cells: a shader counter, an
    // honest switch for the audio decoder threads (on in
    // the engine since 1.7, so off writes the =0) and the
    // decoded-result store bound in GB (the store always
    // leaves 10 GB free on its drive). Extra last word,
    // no preset sets them.
    if s.on("shader_census") {
        set(&mut e, "CLANCY_SHADER_CENSUS", "1".into());
    }
    if !s.on("audio_decode") {
        set(&mut e, "CLANCY_AUDIO_DECODE_THREAD", "0".into());
    }
    if matches!(s.get("ds_cache_gb"), "8" | "16" | "32" | "64") {
        set(&mut e, "CLANCY_DSTORAGE_CACHE_GB", s.get("ds_cache_gb").into());
    }
    // V4.24 downtown-CPU cells: heap bulk hold in a plain
    // list (the shadow proved it, fallback to the map on
    // any divergence) and dropped/join reason counters.
    // Extra last word, no preset sets them.
    if s.on("heap_batch_resolve") {
        set(&mut e, "CLANCY_HEAP_BATCH_RESOLVE", "1".into());
    }
    if s.on("dropped_reason_stats") {
        set(&mut e, "CLANCY_DROPPED_REASON_STATS", "1".into());
    }
    if s.on("join_wait_stats") {
        set(&mut e, "CLANCY_JOIN_WAIT_STATS", "1".into());
    }
    // V4.25 Jaxe-audit cells: two algorithmic cuts, a
    // widened footprint cache, the DS store key reserved
    // before the copy, and three diagnostic counters
    // (off in the playing combo). Extra last word, no
    // preset sets them.
    if s.on("barrier_dedup_conditional") {
        set(&mut e, "CLANCY_BARRIER_DEDUP_CONDITIONAL", "1".into());
    }
    if s.on("route_lru_sampled") {
        set(&mut e, "CLANCY_ROUTE_LRU_SAMPLED", "1".into());
    }
    if s.on("tex_footprint_cache") {
        set(&mut e, "CLANCY_TEX_FOOTPRINT_CACHE", "1".into());
    }
    if s.on("ds_store_reserve") {
        set(&mut e, "CLANCY_DS_STORE_RESERVE", "1".into());
    }
    if s.on("empty_list_stats") {
        set(&mut e, "CLANCY_EMPTY_LIST_STATS", "1".into());
    }
    if s.on("fsr_barrier_stats") {
        set(&mut e, "CLANCY_FSR_BARRIER_STATS", "1".into());
    }
    if s.on("tlas_reuse_stats") {
        set(&mut e, "CLANCY_TLAS_REUSE_STATS", "1".into());
    }
    // T1-sombra heap delta: the picker offers off / count-only; a
    // hand-edited "on" is passed through and the engine coerces it
    // to shadow and logs it (no enforce exists yet). Extra last
    // word, no preset sets it.
    match s.get("heap_delta") {
        "shadow" => set(&mut e, "CLANCY_HEAP_DELTA", "shadow".into()),
        "on" => set(&mut e, "CLANCY_HEAP_DELTA", "on".into()),
        _ => {}
    }
    // V4.35: the stream minute log (now with the title's
    // starved/pressure/reserve sampled in release) and the Draw
    // Packet census picker (off / count-only; a hand-edited "on"
    // passes through and the engine coerces it to shadow and
    // logs it -- no ExecuteIndirect enforce exists). Extra last
    // word, no preset sets them.
    if s.on("stream_log") {
        set(&mut e, "CLANCY_STREAM_LOG", "1".into());
    }
    match s.get("draw_packets") {
        "shadow" => set(&mut e, "CLANCY_DRAW_PACKETS", "shadow".into()),
        "on" => set(&mut e, "CLANCY_DRAW_PACKETS", "on".into()),
        _ => {}
    }
    // V4.40 P0-3 preparing-fine judge: bind/descriptor spans,
    // counters only, diagnostic, off for playing; its own cell,
    // never riding diag_counters. Extra last word, no preset.
    if s.on("draw_times") {
        set(&mut e, "CLANCY_DRAW_TIMES", "1".into());
    }
    if s.on("heap_kernel_shadow") || s.on("heap_kernel_emit") {
        // C++ heap-buffer kernel K0: shadow-compare, Rust stays
        // synchronized. Cost: extra CPU per heap pass; it proves
        // divergence zero (counter line every 1,000 passes).
        set(&mut e, "CLANCY_HEAP_KERNEL", "1".into());
    }
    if s.on("detile_joblist_small") {
        // Job-list floor 4 -> 2 pieces (V4.11); inert without
        // the job-list switch (the page disables it until then).
        set(&mut e, "CLANCY_DETILE_JOBLIST_SMALL", "1".into());
    }
    if s.on("heap_k2_shadow") {
        // K2 dirty/clean shadow + heap pass probe (V4.11):
        // counters only, nothing is skipped; the false-skip
        // oracle and the pass split decide the next heap cell.
        // Cost: instrumentation CPU, said in the note.
        set(&mut e, "CLANCY_HEAP_K2_SHADOW", "1".into());
        set(&mut e, "CLANCY_HEAP_PROBE", "1".into());
    }
    if s.on("pipeline_prebind_compute") {
        // Warm compute (V4.11, Jaxe piece reimplemented):
        // compute pipelines bind-warmed on the worker that made
        // them, never executed, counted in the log; judged by
        // pipeline waits/hitches, not by the count alone.
        set(&mut e, "CLANCY_PIPELINE_PREBIND", "compute".into());
    }
    // V4.12 CPUxGPU cells, off by default in code.
    if s.on("gpu_card_times") {
        // GPU time summed by render phase/pipeline/upscaler and
        // between lists (cardzones): the instrument that says
        // where the frame's GPU ms go. Diagnostic: timestamps
        // perturb the measurement, so it rides both sides of an
        // A/B or neither; cost said in the note.
        set(&mut e, "CLANCY_CARD_TIMES", "1".into());
    }
    if s.on("shader_f16_native") {
        // Exact f32->f16 narrowing in the shader translator
        // (same bits for every input, fewer ops than the
        // emulation). Shader identity: the first open
        // retranslates; the note says so and points at
        // Prepare shaders. A visual difference is a defect.
        set(&mut e, "CLANCY_F16_NATIVE", "1".into());
    }
    if s.on("detile_joblist_lds") {
        // Job-list record loaded once per workgroup into
        // groupshared; inert without the job-list switch (the
        // page disables it until then). Same bytes written.
        set(&mut e, "CLANCY_DETILE_JOBLIST_LDS", "1".into());
    }
    if s.on("heap_hold_move") {
        // K1 hold without the double Arc clone + kernel
        // candidates skip the redundant sort; inert without
        // kernel emission (the page disables it until then).
        set(&mut e, "CLANCY_HEAP_HOLD_MOVE", "1".into());
    }
    // V4.13 exact cells, off by default in code. Each is
    // semantically identical (same set/order/bytes), with
    // its own switch for its own A/B; extra keeps the last
    // word and no preset sets them.
    if s.on("heap_resolve_no_clone") {
        set(&mut e, "CLANCY_HEAP_RESOLVE_NO_CLONE", "1".into());
    }
    if s.on("heap_checksum_once") {
        set(&mut e, "CLANCY_HEAP_CHECKSUM_ONCE", "1".into());
    }
    if s.on("wide_left_atomic") {
        set(&mut e, "CLANCY_WIDE_LEFT_ATOMIC", "1".into());
    }
    if s.on("card_compare_tree") {
        set(&mut e, "CLANCY_CARD_COMPARE_TREE", "1".into());
    }
    if s.on("card_fetch_one_barrier") {
        set(&mut e, "CLANCY_CARD_FETCH_ONE_BARRIER", "1".into());
    }
    if s.on("card_state_hoist") {
        set(&mut e, "CLANCY_CARD_STATE_HOIST", "1".into());
    }
    // V4.14 upstream 1.9.6/1.9.7 cells. Order and lens skip
    // are on by default in the engine, so off here must say
    // so in the environment; extra keeps the last word and
    // no preset sets them.
    set(&mut e, "CLANCY_SUBRENDER_ORDER", if s.on("recording_order") { "1" } else { "0" }.into());
    if s.on("recording_boost") {
        // V4.15: highest, not time_critical. The top step
        // can invert against a normal-priority lock holder
        // (the descriptor ring) and preempt sound/input on
        // few cores; one step below keeps the two longest
        // phases ahead of normal work. Extra can still ask
        // for time_critical by hand (last word).
        set(&mut e, "CLANCY_SUBRENDER_BOOST", "highest".into());
    }
    set(&mut e, "CLANCY_AMD_SKIP_LENS_PREPASS", if s.on("lens_prepass_skip") { "1" } else { "0" }.into());
    if s.on("stream_pool_12g") {
        set(&mut e, "CLANCY_STREAM_POOL_12G", "1".into());
    }
    if s.on("xma_simd") {
        set(&mut e, "CLANCY_XMA_SIMD", "1".into());
    }
    if s.on("hybrid_um_shadow") {
        // Log only, sampled (V4.15: 1 in every 16 landings
        // by default, declared in the log line;
        // CLANCY_HYBRID_UM_SHADOW_EVERY in extra overrides):
        // counts readback bytes, unchanged/changed 256B
        // chunks and the ownership-verification cost at the
        // sampled landings; writes everything as before.
        set(&mut e, "CLANCY_HYBRID_UM_SHADOW", "1".into());
    }
    // V4.16 big pack cells, off by default in code; extra
    // keeps the last word and no preset sets them. The safe
    // ones are activated on Diego's install to test, with
    // the switch to turn off; denoiser/quality stay his
    // visible choice.
    if s.on("barrier_batch") {
        set(&mut e, "CLANCY_BARRIER_BATCH", "1".into());
    }
    if s.on("slab_reuse") {
        set(&mut e, "CLANCY_SLAB_REUSE", "1".into());
    }
    if s.on("async_log") {
        set(&mut e, "CLANCY_LOG_ASYNC", "1".into());
    }
    if s.on("heap_compare_sample") {
        set(&mut e, "CLANCY_HEAP_COMPARE_EVERY", "16".into());
    }
    if s.on("card_before_lazy") {
        set(&mut e, "CLANCY_CARD_BEFORE_LAZY", "1".into());
    }
    if s.on("send_early_out") {
        set(&mut e, "CLANCY_SEND_EARLY_OUT", "1".into());
    }
    if s.on("pipeline_inworld_4") {
        set(&mut e, "CLANCY_IN_WORLD_PIPELINE_WORKERS", "4".into());
    }
    if s.on("drain_carry") {
        set(&mut e, "CLANCY_DRAIN_CARRY", "1".into());
    }
    if fsr_fg_proxy_effective(s) {
        // Only with FSR generation chosen: under XeSS the
        // AMD proxy must not take the swap chain.
        set(&mut e, "CLANCY_FSR_FG_PROXY", "1".into());
    }
    if s.on("recording_time_sample") {
        set(&mut e, "CLANCY_SUBRENDER_TIME_SAMPLE", "4".into());
    }
    if s.on("vram_governor_enforce") {
        set(&mut e, "CLANCY_VRAM_GOVERNOR", "enforce".into());
    }
    if s.on("denoiser_raw") {
        // Partial cleanup by variable only: off writes
        // nothing, so the file's value (today off) stands.
        set(&mut e, "CLANCY_TITLE_DENOISERS", "reflections raw".into());
    }
    // V4.18 ranking pack cells (Vodka/Funk/OceanDrive/
    // Tequila/Mothercore/Dagorhir audit): off by default
    // in code, the safe ones activated on Diego's install
    // with the switch to turn off; extra keeps the last
    // word and no preset sets them. zlib_store (hitch
    // history) and no_shader_replace (retranslates, may
    // break the picture) are diagnostics, never activated
    // for him. compiler_guard only writes when off, so
    // the engine's AMD default stands while on.
    if s.on("thin_empty_skip") {
        set(&mut e, "CLANCY_THIN_EMPTY_SKIP", "1".into());
    }
    if s.on("dispatch_clamp") {
        set(&mut e, "CLANCY_DISPATCH_CLAMP", "1".into());
    }
    if s.on("made_ready") {
        set(&mut e, "CLANCY_OPT_MADE_READY", "1".into());
    }
    if s.on("mips_visible_prio") {
        set(&mut e, "CLANCY_MIPS_VISIBLE_PRIO", "1".into());
    }
    if s.on("mips_expected_boost") {
        set(&mut e, "CLANCY_MIPS_EXPECTED_BOOST", "1".into());
    }
    if s.on("mips_take_unlocked") {
        set(&mut e, "CLANCY_MIPS_TAKE_UNLOCKED", "1".into());
    }
    if s.on("reaper_batch") {
        set(&mut e, "CLANCY_REAPER_BATCH", "1".into());
    }
    if s.on("pace_precise") {
        set(&mut e, "CLANCY_PACE_PRECISE", "1".into());
    }
    if s.on("card_compare_merge_runs") {
        set(&mut e, "CLANCY_CARD_COMPARE_MERGE_RUNS", "1".into());
    }
    if s.on("antiflash_count") {
        set(&mut e, "CLANCY_KEEP_SHOWN_STATS", "1".into());
    }
    if !s.on("compiler_guard") {
        set(&mut e, "CLANCY_COMPILER_GUARD", "0".into());
    }
    // V4.29 Bogdy 2.6.0 ideas, our own code. The night window
    // barrier is on by default in the engine on AMD, so only
    // off writes (the compiler_guard precedent); extra keeps
    // the last word and extra_overrides names it. kept_lru2
    // writes both ways: on is the cell's =1 (it left the preset
    // extra, so the switch is the one source), off is an
    // explicit =0 an extra =1 then visibly overrides.
    if !s.on("night_window_barrier") {
        set(&mut e, "CLANCY_NIGHT_WINDOW_BARRIER", "0".into());
    }
    set(&mut e, "CLANCY_KEPT_LRU2", if s.on("kept_lru2") { "1" } else { "0" }.into());
    // V4.23 texture sharpness, three levels (Mandy 2.1.0):
    // off = original, auto-soft = sharper (the level Diego
    // already runs), auto = very sharp. Plain auto sums
    // the upscaler bias a second time with the secondary
    // bias on -- named in the cell note, never silent, and
    // extra keeps the last word.
    if matches!(s.get("mip_bias"), "auto-soft" | "auto") {
        set(&mut e, "CLANCY_MIP_BIAS", s.get("mip_bias").into());
    }
    if s.on("zlib_store") {
        set(&mut e, "CLANCY_ZLIB_STORE", "1".into());
        set(&mut e, "CLANCY_DSTORAGE_CACHE_GB", "32".into());
    }
    if s.on("no_shader_replace") {
        set(&mut e, "CLANCY_SHADER_REPLACE", "0".into());
    }
    // V4.19 GPT six-front audit cells: engine flags that
    // already existed without a switch, off by default in
    // code, the safe ones activated on Diego's install
    // with the switch to turn off; extra keeps the last
    // word and no preset sets them. ds_yield cedes the
    // core every 4 finished reads; inflate_libdeflate is
    // the whole-buffer decoder (a refused stream falls
    // back to streaming); ds_tex_prio/landing_prio put
    // first texture copies ahead in the read/landing
    // queues inside their anti-starvation guards;
    // queue_why_stats/cull_suspect_stats only count.
    if s.on("ds_yield") {
        set(&mut e, "CLANCY_DS_YIELD", "1".into());
    }
    if s.on("inflate_libdeflate") {
        set(&mut e, "CLANCY_INFLATE", "libdeflate".into());
    }
    if s.on("ds_tex_prio") {
        set(&mut e, "CLANCY_DS_TEX_PRIO", "1".into());
    }
    if s.on("landing_prio") {
        set(&mut e, "CLANCY_LANDING_PRIO", "1".into());
    }
    // V4.32 DirectStorage read priority: the engine default
    // is already normal (V3.6; the Clancy 1.9.9 piece audited
    // selective and found equivalent here), so on writes the
    // same normal the presets ship and off writes below --
    // the old queue behind the title's threads -- for A/B.
    // A manual extra value keeps the last word, named by the
    // override banner like every other cell.
    set(
        &mut e,
        "CLANCY_DSTORAGE_PRIORITY",
        if s.on("ds_priority") { "normal" } else { "below" }.into(),
    );
    // V4.33 DRED diagnostic: off for playing (breadcrumbs/page
    // faults can perturb the baseline; Diego's V4.32 session ran
    // CLANCY_D3D12_DRED=1 from extra). On writes =1 for a
    // diagnostic session; off writes nothing, so the engine's
    // after-crash auto-enable still names a repeated failure.
    // A manual extra value keeps the last word, named.
    if s.on("dred_diag") {
        set(&mut e, "CLANCY_D3D12_DRED", "1".into());
    }
    if s.on("queue_why_stats") {
        set(&mut e, "CLANCY_QUEUE_WHY_STATS", "1".into());
    }
    if s.on("cull_suspect_stats") {
        set(&mut e, "CLANCY_CULL_SUSPECT_STATS", "1".into());
    }
    if s.on("rt_no_hits") {
        // V4.17 diagnostic only, off by default and never
        // activated on Diego's install: every ray misses,
        // so ray-traced shadow, ambient light and reflection
        // come out wrong on purpose -- it measures the trace
        // ceiling, it is not a way to play. The flag is part
        // of the shader cache key, so the first start with
        // it (and the first back without it) retranslates
        // shaders. Extra keeps the last word, as everywhere.
        set(&mut e, "CLANCY_RT_NO_HITS", "1".into());
    }
    // V4.21 three-mission cells: counters and honest
    // switches, off by default in code, the safe ones
    // activated on Diego's install with the switch to
    // turn off; extra keeps the last word and no preset
    // sets them. async_saves and pipeline_cache_carry
    // stay OFF on his install (declared exceptions:
    // save/frame correlation + kill-test pending; carry
    // needs its device gate and his ok). fast_bcpack
    // was already on via the preset extra; the cell makes
    // it honest. kept_mips below is the picker.
    if s.on("tex_time_to_visible") {
        set(&mut e, "CLANCY_TEX_TTV", "1".into());
    }
    if s.on("heap_hold_vec_shadow") {
        set(&mut e, "CLANCY_HEAP_HOLD_VEC_SHADOW", "1".into());
    }
    if s.on("queue_ram_stats") {
        set(&mut e, "CLANCY_QUEUE_RAM_STATS", "1".into());
    }
    if s.on("fast_bcpack") {
        set(&mut e, "CLANCY_FAST_BCPACK", "1".into());
    }
    if s.on("async_saves") {
        set(&mut e, "CLANCY_ASYNC_SAVES", "1".into());
    }
    if s.on("pipeline_reuse_diag") {
        set(&mut e, "CLANCY_PIPELINE_REUSE_DIAG", "1".into());
    }
    if s.on("pipeline_cache_carry") {
        set(&mut e, "CLANCY_PIPELINE_CACHE_CARRY", "1".into());
    }
    if matches!(s.get("kept_mips"), "2048" | "1536" | "1024") {
        set(&mut e, "CLANCY_KEPT_MIPS_MB", s.get("kept_mips").into());
    }
    // V4.26 AMD Neural externo (suite AMDNR by 3zwr1, staged as the
    // winmm.dll proxy by `amdneural::reconcile` at Play): the switch
    // asks the engine for the XeSS multiplier the picker chose (the
    // proxy is what can raise it past 2x on this card; the log's
    // effective multiplier is the truth) and names the external suite
    // in CLANCY_AMD_NEURAL. Off, or multiplier off, writes neither
    // (the base XeSS choice above stands). Before `extra`, as every
    // cell: extra keeps the last word. No preset sets these.
    // V4.27: the multiplier is emitted only with the proxy actually
    // staged (`amdneural::is_staged`, the manifest truth after the
    // reconcile in `start`): a refused staging falls back to the base
    // choice instead of asking the engine for 6x it would clamp to 2x
    // in silence. Past 2x the engine is told uncapped, so it asks the
    // proxy for the full count instead of the card's reported cap.
    if s.on("amd_neural") && crate::amdneural::is_staged(bin) {
        let cfg = neural_config(s);
        set(&mut e, "CLANCY_AMD_NEURAL", "1".into());
        set(&mut e, "CLANCY_NR_SHOWN", cfg.shown_label());
        set(&mut e, "CLANCY_NR_PROXY", bin.join("winmm.dll").display().to_string());
        if let crate::amdneural::FgMode::Xe(n) = cfg.fg {
            set(&mut e, "CLANCY_XESS_FG", n.to_string());
            if n >= 3 {
                set(&mut e, "CLANCY_XESS_FG_UNCAPPED", "1".into());
            }
            if has_xess(Some(layer)) {
                set(&mut e, "CLANCY_XESS_PATH", bin.join("xess").display().to_string());
            }
        }
    }
    // Native Frame Warp seed, only while the launcher switch is on:
    // the engine starts from these values (they are also written to
    // the title file above), `extra` below keeps the last word, and
    // F10 can still change every row live for the run. Off writes
    // nothing, so the file/F10 truth stands.
    if s.on("frame_warp") {
        set(&mut e, "CLANCY_FRAME_WARP", "1".into());
        if s.on("frame_warp_with_fg") {
            set(&mut e, "CLANCY_FRAME_WARP_WITH_FG", "1".into());
        }
        for (name, key) in [
            ("CLANCY_FRAME_WARP_EDGE", "frame_warp_edge"),
            ("CLANCY_FRAME_WARP_SMOOTH", "frame_warp_smoothing"),
            ("CLANCY_FRAME_WARP_PAD_DPS", "frame_warp_pad_dps"),
            ("CLANCY_FRAME_WARP_OVERSCAN", "frame_warp_overscan"),
            ("CLANCY_FRAME_WARP_STRENGTH", "frame_warp_strength"),
            ("CLANCY_FRAME_WARP_MAX_DEG", "frame_warp_max_deg"),
            ("CLANCY_FRAME_WARP_FOV", "frame_warp_fov"),
        ] {
            set(&mut e, name, s.get(key).into());
        }
    }
    if s.on("heap_kernel_emit") {
        // K1 emission: candidates from the kernel watch index
        // (no by_watch scan), refresh from its bulk spans, plain
        // owned copies held under one lock. Every pass still
        // span-compares against Rust first; a divergence falls
        // back that same pass and disables the kernel. Implies
        // the shadow switch above; extra keeps the last word.
        set(&mut e, "CLANCY_HEAP_KERNEL_EMIT", "1".into());
    }
    // The extra variables last, so they replace earlier ones; a piece
    // that is not CLANCY_NAME=value is said, not silently dropped (the
    // V2.0 bug: space-separated extras parsed as one garbage variable
    // and no flag ever turned on).
    let (vars, rejected) = parse_extra(s.get("extra"));
    for piece in &rejected {
        eprintln!("launcher.ini extra: ignored {piece:?} (want CLANCY_NAME=value, separated by ; or space)");
    }
    for (name, value) in vars {
        set(&mut e, &name, value);
    }
    // The two preset-shipped flags a V4.08 cell may step down:
    // the cell wins over the preset's own value (6 / 4) and
    // only that value; any other manual `extra` value stands.
    for (flag, key, preset) in [
        ("CLANCY_DSTORAGE_WORKERS", "ryzen_ds", "6"),
        ("CLANCY_EARLY_THREADS", "ryzen_early", "4"),
        // V4.21: a kept_mips step (1536/1024) beats only
        // the preset's own 2048, never a user extra value;
        // 2048 itself equals the preset, nothing to step.
        ("CLANCY_KEPT_MIPS_MB", "kept_mips", "2048"),
    ] {
        let cell = s.get(key);
        let extra = extra_value(s, flag);
        if preset_cell_wins(cell, extra.as_deref(), preset) {
            set(&mut e, flag, cell.into());
        }
    }
    // V4.32: ds_priority off (below) beats only the
    // preset's shipped normal in extra; a different manual
    // extra value keeps the last word.
    if !s.on("ds_priority")
        && extra_value(s, "CLANCY_DSTORAGE_PRIORITY").as_deref() == Some("normal")
    {
        set(&mut e, "CLANCY_DSTORAGE_PRIORITY", "below".into());
    }
    // Shader-identity toggles (V4.13, OFF until the
    // F16/card-times bracket closes): SCAN and the LICM
    // probe are bits of the shader-optimization mask, and
    // the presets ship that mask in `extra`
    // (CLANCY_SHADER_OPT=31999), so a plain env set before
    // extra would be silently annulled. The toggles compose
    // instead: final mask = the mask extra (or the preset
    // base) already chose, with their bits added. This is
    // the one documented exception to "extra wins", and
    // cell_overrides names it on the page. Extra keeps the
    // last word on every other bit.
    if s.on("shader_opt_scan") || s.on("shader_licm_probe") {
        let current = e
            .iter()
            .rev()
            .find(|(n, _)| n == "CLANCY_SHADER_OPT")
            .map(|(_, v)| v.as_str());
        let mask = shader_opt_mask(current, s.on("shader_opt_scan"), s.on("shader_licm_probe"));
        set(&mut e, "CLANCY_SHADER_OPT", mask.to_string());
    }
    // V4.28 graphics-card guard (Bogdy 2.6.0 idea, our own
    // code): for the guarded starts after a card/driver stop
    // the known risky switches stay off, even where a cell
    // or `extra` turned them on. This is the second documented
    // exception to "extra wins", and it is never silent: the
    // Advanced page banner counts the starts left,
    // cell_overrides names every switch it holds down, and
    // the marker below lands in the session report and the
    // flag dump. Picture quality, texture detail and frame
    // generation are not touched -- the guard holds down
    // switches, it does not lower the picture in secret.
    if gpu_guard_active(s) {
        set(&mut e, "CLANCY_GPU_CRASH_GUARD", gpu_guard_left(s).to_string());
        for &(flag, _) in GPU_GUARD_FORCED {
            set(&mut e, flag, "0".into());
        }
    }
    e
}

/// Guarded starts after a graphics-card/driver stop (V4.28).
pub const GPU_GUARD_BOOTS: u8 = 3;

/// The switches the guard holds off, as (variable, launcher
/// key): the three loading-crash suspects (group detile,
/// async compute, dynamic chunks), the heavy or
/// picture-breaking diagnostics (card times, native F16,
/// the no-hits test) and, since V4.29, slab reuse (the Bogdy
/// 2.6.0 guard holds its copy-slab reuse off the same way;
/// ours is the GPU-owned copy class, and holding it off is
/// the safe place-without-reuse path). Nothing that decides
/// how the picture looks is in this list.
pub const GPU_GUARD_FORCED: &[(&str, &str)] = &[
    ("CLANCY_DETILE_JOBLIST_GROUP", "detile_joblist_group"),
    ("CLANCY_ASYNC_COMPUTE", "async_compute"),
    ("CLANCY_DYNAMIC_CHUNK", "dynamic_chunk"),
    ("CLANCY_CARD_TIMES", "gpu_card_times"),
    ("CLANCY_F16_NATIVE", "shader_f16_native"),
    ("CLANCY_RT_NO_HITS", "rt_no_hits"),
    ("CLANCY_SLAB_REUSE", "slab_reuse"),
];

/// Guarded starts still to run, as kept in `launcher.ini`
/// (a hand-edited value is clamped to the guard's own range).
pub fn gpu_guard_left(s: &Settings) -> u8 {
    s.get("gpu_guard_left").trim().parse::<i64>().unwrap_or(0).clamp(0, GPU_GUARD_BOOTS as i64) as u8
}

/// Whether this start runs guarded: the switch on and starts
/// left. Turning the switch off cancels at once, whatever
/// the counter says.
pub fn gpu_guard_active(s: &Settings) -> bool {
    s.on("gpu_crash_guard") && gpu_guard_left(s) > 0
}

/// The guard state after seeing the newest crash: a card/
/// driver stop newer than both the crash already handled and
/// the one the player was already told about arms the guard
/// for [`GPU_GUARD_BOOTS`] starts; anything else (an old
/// crash, a plain crash, no crash) leaves the state as it
/// was, so an old log never re-arms. Pure: (starts left,
/// crash handled) in, the same pair out.
pub fn gpu_guard_arm(left: u8, handled: i64, crash_when: i64, gpu_crash: bool, seen: i64) -> (u8, i64) {
    if gpu_crash && crash_when > handled && crash_when > seen {
        (GPU_GUARD_BOOTS, crash_when)
    } else {
        (left, handled)
    }
}

/// The shader-optimization mask with the SCAN (32768) and
/// LICM-probe (65536) bits composed in. `current` is the
/// mask already chosen (extra's word, decimal or `0x` hex
/// as the engine reads it); absent, the preset base 31999
/// stands -- never the engine default 10495, which would
/// silently drop the preset's passes. An unreadable value
/// composes from the engine's own fallback mask (10495),
/// matching what the engine would have used. Pure.
pub fn shader_opt_mask(current: Option<&str>, scan: bool, licm: bool) -> u32 {
    let base = match current {
        None => 31999,
        Some(v) => {
            let v = v.trim();
            let parsed = match v.strip_prefix("0x") {
                Some(hex) => u32::from_str_radix(hex, 16).ok(),
                None => v.parse().ok(),
            };
            parsed.unwrap_or(10495)
        }
    };
    base | if scan { 32768 } else { 0 } | if licm { 65536 } else { 0 }
}

/// Whether a stepped cell (`off|4|3` style) wins over `extra`:
/// only when the cell is set and `extra` holds exactly the
/// preset's shipped value (or nothing). A different manual
/// value keeps the last word. Pure.
pub fn preset_cell_wins(cell: &str, extra: Option<&str>, preset: &str) -> bool {
    cell != "off" && extra.is_none_or(|v| v == preset)
}

/// Where a V4.08 cell wins over a preset value in `extra`, as
/// (name, preset value, cell value): listed on the Advanced
/// page beside the extra overrides, so the win is never silent.
pub fn cell_overrides(s: &Settings) -> Vec<(String, String, String)> {
    let mut out = Vec::new();
    for (flag, key, preset) in [
        ("CLANCY_DSTORAGE_WORKERS", "ryzen_ds", "6"),
        ("CLANCY_EARLY_THREADS", "ryzen_early", "4"),
        ("CLANCY_KEPT_MIPS_MB", "kept_mips", "2048"),
    ] {
        let cell = s.get(key);
        if cell != "off" && cell != preset && extra_value(s, flag).as_deref() == Some(preset) {
            out.push((flag.to_owned(), preset.to_owned(), cell.to_owned()));
        }
    }
    // V4.32: ds_priority off beating the preset's normal is
    // named the same way (the cell reads off, the variable
    // it wins as is below).
    if !s.on("ds_priority") && extra_value(s, "CLANCY_DSTORAGE_PRIORITY").as_deref() == Some("normal") {
        out.push(("CLANCY_DSTORAGE_PRIORITY".to_owned(), "normal".to_owned(), "below".to_owned()));
    }
    // The SCAN/LICM composition over the mask in extra (or
    // the preset base): said in the same place, in the
    // direction it happens, never silent.
    if s.on("shader_opt_scan") || s.on("shader_licm_probe") {
        let extra = extra_value(s, "CLANCY_SHADER_OPT");
        let composed = shader_opt_mask(
            extra.as_deref(),
            s.on("shader_opt_scan"),
            s.on("shader_licm_probe"),
        );
        let base = extra.unwrap_or_else(|| "31999".to_owned());
        if base != composed.to_string() {
            out.push(("CLANCY_SHADER_OPT".to_owned(), base, composed.to_string()));
        }
    }
    // The graphics-card guard holding a risky switch down
    // against its cell or its manual value: named in the
    // same place, in the direction it happens.
    if gpu_guard_active(s) {
        for &(flag, key) in GPU_GUARD_FORCED {
            let extra = extra_value(s, flag);
            let was = match &extra {
                Some(v) if v != "0" && !v.eq_ignore_ascii_case("off") => Some(v.clone()),
                _ if s.on(key) => Some("1".to_owned()),
                _ => None,
            };
            if let Some(was) = was {
                out.push((flag.to_owned(), was, "0".to_owned()));
            }
        }
    }
    out
}

/// The game's command line after `clancy.exe`.
pub fn arguments(s: &Settings) -> Vec<String> {
    let mut a = vec![
        "run".to_owned(),
        Path::new(s.get("game_dir").trim()).join(GAME_EXE).display().to_string(),
        "--execute".to_owned(),
        "--console".to_owned(),
        s.get("console").to_owned(),
    ];
    if let Some(mb) = stream_budget(s.get("stream_budget")) {
        a.push("--stream-budget".to_owned());
        a.push(mb.to_string());
    }
    a
}

/// The stream budget a settings value asks for: any number of megabytes from 2000 to 16000 (the
/// picker's 2000, 2500 and 3000, or one typed into the settings file, as 2800 in #129, which was
/// dropped before); `default` and anything else leave the automatic budget. Lower budgets are not
/// passed: they starve the title's scripted prestreams into its own stop (0x80000003 at
/// +0x2279daa, #95, #17 at 1500).
fn stream_budget(value: &str) -> Option<u32> {
    value.trim().parse::<u32>().ok().filter(|mb| (2000..=16000).contains(mb))
}

/// The title's INIs written as a Play writes them (`settings.ini`,
/// `menu_style.ini`, `controls.ini`, and the record of what was
/// written): only what the launcher's pages changed since the last
/// write, so a change made in F10 stays. Ok: the files that could not
/// be written, each with why (none: all were). Shared by a Play
/// ([`start`]) and "Preparar shaders" ([`prepare_pipelines`]), so the
/// preparation makes pipelines for the choices the next start reads,
/// not for whatever the files happened to hold.
fn write_title_inis(s: &Settings, layer: &Layer, id: &str) -> anyhow::Result<Vec<String>> {
    let mut unwritten = Vec::new();
    let (file, menu) = menu_choices(s, Some(layer));
    let data = layer.home.join("data").join(id);
    let ini = data.join("settings.ini");
    let mut file = file;
    // Ultra only while the switch is on: turned off, [`ultra_off`] put the options back once,
    // so that a level chosen on the Game options page (or in F10) stays.
    if s.on("quality_ultra") {
        file.extend(ultra_values(true, ""));
    }
    // Only what the launcher's pages changed since the last Play (or what the file lacks):
    // a change made in F10 since then stays.
    let menu_ini = data.join("menu_style.ini");
    let kept = data.join(WRITTEN);
    let before = crate::options::read_text(&kept);
    let read = |p: &Path| crate::options::read_text(p);
    // The mouse as F10 keeps it, in controls.ini (a variable would fix F10's rows).
    let controls_ini = crate::options::controls_path(layer);
    let controls = controls_choices(s);
    // A file that cannot be written (made read-only by hand, #569) does not stop the Play: the
    // game takes it as it is, and the record is left as it was, so the next Play tries again.
    // `fg_backend` is forced where the file disagrees with the effective
    // choice and that choice is `ngx`: a stale `streamline` in
    // `menu_style.ini` (an ini from an NVIDIA PC, an F10 pick, a hand
    // edit) otherwise survives `to_write` -- the launcher last wrote
    // `ngx`, its pages did not change it, so nothing was written and
    // the game read `streamline` on an AMD card and went looking for
    // `sl.interposer.dll`. An F10 change to a value that can run here
    // still stays; only the impossible one is put back.
    let menu_text = read(&menu_ini);
    // V4.03 persistence: every launcher choice is written at Play.
    // Writing only what changed since the last Play let a value the
    // game rewrote in settings.ini win over the saved choice.
    let mut menu_write = menu.clone();
    let _ = &before;
    if let Some((_, effective)) = menu.iter().find(|(k, _)| *k == "fg_backend")
        && effective == "ngx"
        && crate::options::value_in(&menu_text, "fg_backend").is_some_and(|v| !v.eq_ignore_ascii_case("ngx"))
        && !menu_write.iter().any(|(k, _)| *k == "fg_backend")
    {
        menu_write.push(("fg_backend", effective.clone()));
    }
    let wrote = [
        ("settings.ini", set_ini_values(&ini, &file)),
        ("menu_style.ini", set_ini_values(&menu_ini, &menu_write)),
        (
            "controls.ini",
            crate::options::set_values(&controls_ini, &controls),
        ),
    ];
    for (name, r) in wrote {
        if let Err(e) = r {
            eprintln!("{name} not written, the game takes it as it is: {e}");
            unwritten.push(format!("{name} ({e})"));
        }
    }
    if unwritten.is_empty() {
        std::fs::write(&kept, written_text(&file, &menu, &controls))?;
    }
    Ok(unwritten)
}

/// Writes the game's files (where the title id is known) and starts `clancy.exe` with the
/// environment, its output into `logs\play.log` and `logs\play-out.log`, no console window.
/// Starts the game with the choices `s`. Ok: the game's settings files that could not be
/// written, each with why (none: all were); the game starts with those as they were.
pub fn start(s: &Settings, layer: &Layer) -> anyhow::Result<Vec<String>> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut unwritten = Vec::new();
    for d in ["data", "cache", "logs"] {
        std::fs::create_dir_all(layer.home.join(d))?;
    }
    let id = crate::paths::title_id(s.get("game_dir"));
    if let Some(id) = &id {
        // The saves as they are before this start (a save cut short, a script gone wrong).
        if s.on("save_backup")
            && let Err(e) = backup_saves(&layer.home.join("data").join(id), &layer.home.join("backups"), &crate::paths::stamp_now())
        {
            eprintln!("saves not backed up: {e}");
        }
        unwritten = write_title_inis(s, layer, id)?;
    }
    // V4.26 AMD Neural staging reconcile: after the title inis, before
    // the spawn, every Play (on or off), so a proxy left by a closed
    // launcher is put right. It never blocks the Play and never
    // downloads: a refusal/failure is named in the unwritten list the
    // launcher shows, and the game opens without the proxy.
    let neural_cfg = neural_config(s);
    let rec = crate::amdneural::reconcile(&layer.home, &layer.bin, s.on("amd_neural"), &neural_cfg);
    for warning in rec.warnings {
        eprintln!("{warning}");
        unwritten.push(warning);
    }
    // Weights missing with the runtime on: the neural is inert (the
    // suite overlay says "No neural runtime found"), said here with
    // the one step that fixes it; frame generation still runs.
    if rec.staged
        && neural_cfg.runtime_on()
        && !crate::amdneural::weights_present(&layer.home, Some(&layer.bin))
    {
        let warning = "amdneural: neural weights not generated yet, so the neural picture does                        nothing (frame generation still runs); open the author's program on the                        AMD tab once and let it prepare the weights from your nvngx_dlssnr.dll"
            .to_owned();
        eprintln!("{warning}");
        unwritten.push(warning);
    }
    let stamp = crate::paths::stamp_now();
    let env = environment(s, layer, id.is_some(), &stamp);
    // V4.22 session report: the sibling beside the metrics
    // CSV, same stamp, written before the spawn so the
    // session is comparable from its first frame. A write
    // failure never blocks the start.
    // V4.35: the sibling also feeds the last-session card, so it
    // is written whenever either consumer is on; the engine's
    // CLANCY_SESSION_REPORT stays behind session_report alone.
    if (s.on("session_report") || s.on("show_last_session"))
        && let Err(e) = write_session_sibling(s, layer, &env, &stamp)
    {
        eprintln!("session report sibling not written: {e}");
    }
    let logs = layer.home.join("logs");
    // The previous session's logs are the crash's evidence: rotate
    // them aside before truncating, so a spawn that then fails (or a
    // crash on this start) never erases the last word of the run
    // before. Old metrics/logs are pruned, bounded, at the same time.
    rotate_play_logs(&logs);
    prune_logs(&logs);
    let err = std::fs::File::create(logs.join("play.log"))?;
    let out = std::fs::File::create(logs.join("play-out.log"))?;
    let mut cmd = std::process::Command::new(&layer.exe);
    cmd.args(arguments(s)).current_dir(&layer.home).stdout(out).stderr(err).creation_flags(CREATE_NO_WINDOW);
    // The launcher's own CLANCY_* variables are not passed on: only what it sets.
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("CLANCY_") {
            cmd.env_remove(&k);
        }
    }
    for (k, v) in &env {
        cmd.env(k, v);
    }
    cmd.spawn()?;
    Ok(unwritten)
}

/// V4.22 session sibling (`metrics-<stamp>.session.txt`):
/// what a frame-time comparison depends on, in the
/// preflight snapshot format (`key = value`, same keys
/// where they overlap) without the preflight's heavy
/// collect at launch (no exe hashing, no adapter child
/// process): build, console, resolution, upscaler, FG
/// effective with its factor, vsync, texture upgrades,
/// the effective flags sorted (extra last word already
/// resolved) and the named overrides. GPU/driver are
/// `na` here by design -- the preflight and the engine
/// log carry them; a comparison skips `na`, never
/// invents. Profile paths are redacted as the preflight
/// redacts them. The CSV is unchanged.
pub fn write_session_sibling(
    s: &Settings,
    layer: &Layer,
    env: &[(String, String)],
    stamp: &str,
) -> std::io::Result<std::path::PathBuf> {
    let root = crate::paths::Root::find();
    let fg = match xess_factor(s.get("frame_generation")) {
        Some(factor) if has_xess(Some(layer)) => format!("xess {factor}x"),
        _ => s.get("frame_generation").to_owned(),
    };
    let mut lines: Vec<(String, String)> = vec![
        ("session.version".into(), "1".into()),
        ("session.stamp".into(), stamp.to_owned()),
        ("meta.version".into(), root.version.clone()),
        ("meta.display_version".into(), root.display_version.clone()),
        ("hw.gpu".into(), "na".into()),
        ("hw.driver_version".into(), "na".into()),
        ("session.console".into(), s.get("console").to_owned()),
        ("session.resolution".into(), s.get("resolution").to_owned()),
        ("session.upscaler".into(), s.get("upscaler").to_owned()),
        ("session.upscaler_mode".into(), s.get("upscaler_mode").to_owned()),
        ("session.frame_generation".into(), fg),
        ("session.vsync".into(), s.get("vsync").to_owned()),
        ("session.texture_upgrades".into(), s.get("texture_upgrades").to_owned()),
        ("session.rt_reduced".into(), s.get("rt_reduced").to_owned()),
        ("session.gpu_crash_guard".into(), if gpu_guard_active(s) { gpu_guard_left(s).to_string() } else { "off".into() }),
    ];
    let mut flags: Vec<_> = env.iter().collect();
    flags.sort();
    for (name, value) in flags {
        lines.push((format!("flags.{name}"), value.clone()));
    }
    for (name, screen, extra) in extra_overrides(s, layer) {
        lines.push((format!("warn.extra_override.{name}"), format!("screen {screen} -> extra {extra}")));
    }
    for (name, preset, cell) in cell_overrides(s) {
        lines.push((format!("warn.cell_override.{name}"), format!("preset {preset} -> cell {cell}")));
    }
    let snap = crate::preflight::Snapshot { lines };
    let text = crate::preflight::redact_profile(
        &snap.render(),
        &std::env::var("USERPROFILE").unwrap_or_default(),
    );
    let logs = layer.home.join("logs");
    std::fs::create_dir_all(&logs)?;
    let path = logs.join(format!("metrics-{stamp}.session.txt"));
    std::fs::write(&path, text)?;
    Ok(path)
}

/// How many `metrics-<stamp>.csv` a start keeps (the newest, by the
/// stamp in the name): one a session, so this is the last twenty
/// sessions' numbers, not an ever-growing folder (460 MB in three
/// days was measured before this prune existed).
const METRICS_KEPT: usize = 20;
/// How many other `*.log` files a start keeps (the newest by time),
/// the play logs and their rotations aside.
const LOGS_KEPT: usize = 20;

/// `play.log`/`play-out.log` moved to `play.previous.log`/
/// `play-out.previous.log` (replacing the rotation before), so the
/// truncation for this start cannot erase the previous session.
fn rotate_play_logs(logs: &Path) {
    for (now, previous) in [("play.log", "play.previous.log"), ("play-out.log", "play-out.previous.log")] {
        let from = logs.join(now);
        if from.is_file() {
            let _ = std::fs::rename(&from, logs.join(previous));
        }
    }
}

/// The bounded prune of `logs`: metrics CSVs beyond [`METRICS_KEPT`]
/// and other logs beyond [`LOGS_KEPT`], oldest first. Only regular
/// files directly in `logs` are ever removed -- never a folder, a
/// link, the play logs or their rotations, and nothing outside the
/// two name shapes. A file in use simply stays.
fn prune_logs(logs: &Path) {
    let Ok(entries) = std::fs::read_dir(logs) else { return };
    let mut metrics: Vec<PathBuf> = Vec::new();
    let mut others: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    for e in entries.flatten() {
        let Ok(t) = e.file_type() else { continue };
        if !t.is_file() || t.is_symlink() {
            continue;
        }
        let name = e.file_name().to_string_lossy().into_owned();
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("metrics-")
            && (lower.ends_with(".csv") || lower.ends_with(".session.txt"))
        {
            metrics.push(e.path());
        } else if lower.ends_with(".log")
            && !matches!(
                lower.as_str(),
                "play.log" | "play-out.log" | "play.previous.log" | "play-out.previous.log"
            )
        {
            let when = e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::SystemTime::UNIX_EPOCH);
            others.push((when, e.path()));
        }
    }
    metrics.sort();
    while metrics.len() > METRICS_KEPT {
        let _ = std::fs::remove_file(metrics.remove(0));
    }
    others.sort();
    while others.len() > LOGS_KEPT {
        let _ = std::fs::remove_file(others.remove(0).1);
    }
}

/// `prepare_pipelines` was cancelled from the window: the answer the
/// window tells apart from a failure.
pub const PREPARE_CANCELLED: &str = "cancelled";

/// Which step of "Preparar shaders" the child is on, as it says on
/// stdout (`phase=`): starting (its caches opening, the list not read
/// yet), compiling (the listed queue draining), saving (the pipeline
/// cache written as at a run's end), done.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PreparePhase {
    Starting,
    Compiling,
    Saving,
    Done,
}

impl PreparePhase {
    fn as_str(self) -> &'static str {
        match self {
            PreparePhase::Starting => "starting",
            PreparePhase::Compiling => "compiling",
            PreparePhase::Saving => "saving",
            PreparePhase::Done => "done",
        }
    }

    fn parse(s: &str) -> Option<PreparePhase> {
        match s {
            "starting" => Some(PreparePhase::Starting),
            "compiling" => Some(PreparePhase::Compiling),
            "saving" => Some(PreparePhase::Saving),
            "done" => Some(PreparePhase::Done),
            _ => None,
        }
    }
}

/// One progress report of `clancy.exe prepare-pipelines`: `made` of the
/// `of` pipelines queued so far are finished (made or passed over as
/// already on disk). Both are the child's own counters, never an
/// estimate; `of` grows while the list is still being read, and is 0
/// until the first pipeline is queued, when no percent exists yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PrepareProgress {
    pub phase: PreparePhase,
    pub made: u64,
    pub of: u64,
    /// V4.21 done-line summary (0/0/0/0 until done): blobs
    /// loaded, pipelines skipped on disk, made without a
    /// blob, and the manifest reason code (0 unknown, 1
    /// loaded, 2 stale, 3 absent_new_driver_dir, 4 absent,
    /// 5 blobs_off, 6 other).
    pub loaded: u64,
    pub skipped: u64,
    pub made_without: u64,
    pub reason_code: u8,
}

impl PrepareProgress {
    /// Whole percent made, or `None` while the total is still 0 (the
    /// window then shows the phase alone, never a made-up 0%).
    /// Clamped: a count past its total still reads 100, never more.
    pub fn percent(&self) -> Option<u32> {
        (self.of > 0).then(|| (self.made.min(self.of) * 100 / self.of) as u32)
    }

    /// The bar's fill, 0..1, or `None` while the total is still 0.
    pub fn fraction(&self) -> Option<f32> {
        (self.of > 0).then(|| self.made.min(self.of) as f32 / self.of as f32)
    }

    /// How the report rides the task's progress string (the other
    /// tasks write plain text there; the window tells this apart by
    /// the prefix and decodes it back).
    fn encode(&self) -> String {
        format!(
            "prepare:{}:{}:{}:{}:{}:{}:{}",
            self.phase.as_str(),
            self.made,
            self.of,
            self.loaded,
            self.skipped,
            self.made_without,
            self.reason_code
        )
    }

    pub fn decode(s: &str) -> Option<PrepareProgress> {
        let mut fields = s.strip_prefix("prepare:")?.split(':');
        let phase = PreparePhase::parse(fields.next()?)?;
        let made = fields.next()?.parse().ok()?;
        let of = fields.next()?.parse().ok()?;
        // Older strings carry no summary: zeros, not a failure.
        let num = |f: Option<&str>| f.and_then(|v| v.parse().ok()).unwrap_or(0);
        let loaded = num(fields.next());
        let skipped = num(fields.next());
        let made_without = num(fields.next());
        let reason_code = num(fields.next()) as u8;
        fields.next().is_none().then_some(PrepareProgress {
            phase,
            made,
            of,
            loaded,
            skipped,
            made_without,
            reason_code,
        })
    }
}

/// One progress line of `clancy.exe prepare-pipelines`
/// (`prepare-pipelines phase=<step> made=<n> of=<m>`, or
/// `... done made=<n>`; an older child's lines have no `phase=`, and
/// the step is then read off the counts). Other lines (the runtime's
/// own) are none, as is a line whose phase is not one of ours.
fn parse_prepare_line(line: &str) -> Option<PrepareProgress> {
    let rest = line.trim().strip_prefix("prepare-pipelines ")?;
    let (done, rest) = match rest.strip_prefix("done ") {
        Some(rest) => (true, rest),
        None => (false, rest),
    };
    let (mut made, mut of, mut phase) = (None, None, None);
    let (mut loaded, mut skipped, mut made_without, mut reason_code) = (0, 0, 0, 0u8);
    for field in rest.split_whitespace() {
        if let Some(n) = field.strip_prefix("made=") {
            made = n.parse().ok();
        } else if let Some(n) = field.strip_prefix("of=") {
            of = n.parse().ok();
        } else if let Some(step) = field.strip_prefix("phase=") {
            phase = Some(PreparePhase::parse(step)?);
        } else if let Some(n) = field.strip_prefix("loaded=") {
            loaded = n.parse().unwrap_or(0);
        } else if let Some(n) = field.strip_prefix("skipped=") {
            skipped = n.parse().unwrap_or(0);
        } else if let Some(n) = field.strip_prefix("made_without=") {
            made_without = n.parse().unwrap_or(0);
        } else if let Some(word) = field.strip_prefix("reason=") {
            reason_code = match word {
                "loaded" => 1,
                "stale" => 2,
                "absent_new_driver_dir" => 3,
                "absent" => 4,
                "blobs_off" => 5,
                _ => 6,
            };
        }
    }
    let made = made?;
    let of = if done { made } else { of? };
    let phase = if done {
        PreparePhase::Done
    } else {
        phase.unwrap_or(if of == 0 { PreparePhase::Starting } else { PreparePhase::Compiling })
    };
    Some(PrepareProgress { phase, made, of, loaded, skipped, made_without, reason_code })
}

/// V4.21 prepare ETA from made/of samples (seconds, made,
/// of): only over a stable total with a measured rate over
/// at least 2 s; a growing total or no progress says none,
/// never an invented number. Pure.
pub fn prepare_eta_s(samples: &[(f64, u64, u64)]) -> Option<u64> {
    let &(last_t, last_made, last_of) = samples.last()?;
    if last_of == 0 || last_made >= last_of {
        return None;
    }
    let &(first_t, first_made, _) = samples
        .iter()
        .find(|&&(_, made, of)| of == last_of && made < last_made)?;
    let span = last_t - first_t;
    if span < 2.0 {
        return None;
    }
    let rate = (last_made - first_made) as f64 / span;
    (rate > 0.0).then(|| ((last_of - last_made) as f64 / rate).ceil() as u64)
}

/// "Preparar shaders": `clancy.exe prepare-pipelines` with the very
/// environment and console a Play would start with, so what it makes
/// is what the next start needs. Its progress reports go to `progress`
/// encoded ([`PrepareProgress::encode`]); `cancel` ends the process
/// (blobs already written stay). Ok: the count made, as one line for
/// the window's message. A child that ends without its `done` line is
/// a failure even on a clean exit, never a silent 0.
pub fn prepare_pipelines(
    s: &Settings,
    layer: &Layer,
    progress: &crate::services::Progress,
    cancel: &AtomicBool,
) -> Result<Vec<String>, String> {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    if let Ok(mut p) = progress.lock() {
        *p = PrepareProgress {
            phase: PreparePhase::Starting,
            made: 0,
            of: 0,
            loaded: 0,
            skipped: 0,
            made_without: 0,
            reason_code: 0,
        }
        .encode();
    }
    for d in ["data", "cache", "logs"] {
        std::fs::create_dir_all(layer.home.join(d)).map_err(|e| e.to_string())?;
    }
    let id = crate::paths::title_id(s.get("game_dir"));
    if let Some(id) = &id {
        // The title's INIs first, as a Play writes them: the child
        // reads the choices the next start will read, not stale ones.
        // A file that cannot be written stops the preparation rather
        // than making pipelines for choices that are not the player's.
        let unwritten = write_title_inis(s, layer, id).map_err(|e| format!("{e:#}"))?;
        if !unwritten.is_empty() {
            return Err(format!("the game's settings files could not be written first: {}", unwritten.join(", ")));
        }
    }
    let env = environment(s, layer, id.is_some(), &crate::paths::stamp_now());
    let log = layer.home.join("logs").join("prepare.log");
    let err = std::fs::File::create(&log).map_err(|e| e.to_string())?;
    let mut cmd = std::process::Command::new(&layer.exe);
    cmd.arg("prepare-pipelines")
        .arg(Path::new(s.get("game_dir").trim()).join(GAME_EXE))
        .arg("--console")
        .arg(s.get("console"))
        .current_dir(&layer.home)
        .stdout(std::process::Stdio::piped())
        .stderr(err)
        .creation_flags(CREATE_NO_WINDOW);
    // As a Play: only the variables the launcher sets are passed on.
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("CLANCY_") {
            cmd.env_remove(&k);
        }
    }
    for (k, v) in &env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    // Our own child wears the game's image: registered, so the
    // "game is open" detectors never call it the game (V2.24).
    let _helper = crate::paths::register_helper(child.id());
    let made = std::sync::Arc::new(std::sync::Mutex::new(0u64));
    let saw_done = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let reader = child.stdout.take().map(|out| {
        let (progress, made, saw_done) = (progress.clone(), made.clone(), saw_done.clone());
        std::thread::spawn(move || {
            for line in BufReader::new(out).lines().map_while(Result::ok) {
                if let Some(report) = parse_prepare_line(&line) {
                    if report.phase == PreparePhase::Done {
                        saw_done.store(true, Ordering::Relaxed);
                    }
                    if let Ok(mut m) = made.lock() {
                        *m = report.made;
                    }
                    if let Ok(mut p) = progress.lock() {
                        *p = report.encode();
                    }
                }
            }
        })
    });
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if cancel.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    let _ = child.wait();
                    if let Some(reader) = reader {
                        let _ = reader.join();
                    }
                    return Err(PREPARE_CANCELLED.to_owned());
                }
                std::thread::sleep(std::time::Duration::from_millis(200));
            }
            Err(e) => return Err(e.to_string()),
        }
    };
    if let Some(reader) = reader {
        let _ = reader.join();
    }
    // Cancel clicked while the child was finishing on its own: the
    // click wins over the clean exit it raced with.
    if cancel.load(Ordering::Relaxed) {
        return Err(PREPARE_CANCELLED.to_owned());
    }
    if status.success() && saw_done.load(Ordering::Relaxed) {
        let made = made.lock().map(|m| *m).unwrap_or(0);
        Ok(vec![made.to_string()])
    } else if status.success() {
        Err(format!("{status} without finishing (logs\\prepare.log)"))
    } else {
        Err(format!("{status} (logs\\prepare.log)"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_logs_rotate_and_the_prune_keeps_the_newest_bounded() {
        let dir = std::env::temp_dir().join(format!("bigbig-prune-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let logs = dir.join("logs");
        std::fs::create_dir_all(&logs).unwrap();
        std::fs::write(logs.join("play.log"), "last crash").unwrap();
        std::fs::write(logs.join("play-out.log"), "out").unwrap();
        rotate_play_logs(&logs);
        assert_eq!(std::fs::read_to_string(logs.join("play.previous.log")).unwrap(), "last crash");
        assert!(!logs.join("play.log").exists());
        for i in 0..25 {
            std::fs::write(logs.join(format!("metrics-202612{i:02}-120000.csv")), "x").unwrap();
        }
        for i in 0..25 {
            std::fs::write(logs.join(format!("old-{i:02}.log")), "x").unwrap();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        std::fs::write(logs.join("keep.txt"), "x").unwrap();
        std::fs::create_dir_all(logs.join("metrics-folder.csv")).unwrap();
        prune_logs(&logs);
        let names: Vec<String> = std::fs::read_dir(&logs).unwrap().flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names.iter().filter(|n| n.starts_with("metrics-") && n.ends_with(".csv") && !n.contains("folder")).count(), METRICS_KEPT);
        assert!(!logs.join("metrics-20261200-120000.csv").exists(), "oldest metric stayed");
        assert!(logs.join("metrics-20261224-120000.csv").is_file(), "newest metric went");
        assert_eq!(names.iter().filter(|n| n.starts_with("old-")).count(), LOGS_KEPT);
        assert!(logs.join("play.previous.log").is_file());
        assert!(logs.join("keep.txt").is_file());
        assert!(logs.join("metrics-folder.csv").is_dir(), "a folder was pruned");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn prepare_progress_lines_are_read_and_others_passed_over() {
        let compiling = PrepareProgress { phase: PreparePhase::Compiling, made: 12, of: 340, loaded: 0, skipped: 0, made_without: 0, reason_code: 0 };
        assert_eq!(parse_prepare_line("prepare-pipelines phase=compiling made=12 of=340"), Some(compiling));
        // An older child's lines, without `phase=`: the step is read off the counts.
        assert_eq!(parse_prepare_line("prepare-pipelines made=12 of=340"), Some(compiling));
        assert_eq!(
            parse_prepare_line("prepare-pipelines made=0 of=0"),
            Some(PrepareProgress { phase: PreparePhase::Starting, made: 0, of: 0, loaded: 0, skipped: 0, made_without: 0, reason_code: 0 })
        );
        assert_eq!(
            parse_prepare_line("prepare-pipelines phase=saving made=340 of=340"),
            Some(PrepareProgress { phase: PreparePhase::Saving, made: 340, of: 340, loaded: 0, skipped: 0, made_without: 0, reason_code: 0 })
        );
        assert_eq!(
            parse_prepare_line("prepare-pipelines done made=340"),
            Some(PrepareProgress { phase: PreparePhase::Done, made: 340, of: 340, loaded: 0, skipped: 0, made_without: 0, reason_code: 0 })
        );
        assert_eq!(parse_prepare_line("D3D12 runtime: asking Windows"), None);
        assert_eq!(parse_prepare_line("prepare-pipelines made=x of=3"), None);
        assert_eq!(parse_prepare_line("prepare-pipelines phase=guessing made=1 of=3"), None);
        assert_eq!(parse_prepare_line("prepare-pipelines made=1"), None);
    }

    #[test]
    fn prepare_percent_is_the_real_count_and_none_at_a_zero_total() {
        let at = |made, of| PrepareProgress { phase: PreparePhase::Compiling, made, of, loaded: 0, skipped: 0, made_without: 0, reason_code: 0 };
        // No total yet: no percent and no fill, never a made-up 0%.
        assert_eq!(at(0, 0).percent(), None);
        assert_eq!(at(0, 0).fraction(), None);
        assert_eq!(at(0, 340).percent(), Some(0));
        assert_eq!(at(170, 340).percent(), Some(50));
        assert_eq!(at(339, 340).percent(), Some(99));
        assert_eq!(at(340, 340).percent(), Some(100));
        // A count past its total clamps instead of reading over 100.
        assert_eq!(at(400, 340).percent(), Some(100));
        assert_eq!(at(400, 340).fraction(), Some(1.0));
    }

    #[test]
    fn prepare_progress_rides_the_progress_string_and_back() {
        for phase in [PreparePhase::Starting, PreparePhase::Compiling, PreparePhase::Saving, PreparePhase::Done] {
            let report = PrepareProgress { phase, made: 12, of: 340, loaded: 0, skipped: 0, made_without: 0, reason_code: 0 };
            assert_eq!(PrepareProgress::decode(&report.encode()), Some(report));
        }
        // Another task's plain text is not a report.
        assert_eq!(PrepareProgress::decode("12 / 340"), None);
        assert_eq!(PrepareProgress::decode("prepare:guessing:1:3"), None);
        assert_eq!(PrepareProgress::decode("prepare:compiling:1"), None);
    }

    #[test]
    fn the_shader_notice_follows_the_programs_translated_again() {
        let out = "D3D12 runtime: asking Windows for SDK version 616\nkey manifest 0123abcd.3\nprograms 1000\nchanged 1:400 2:10 3:60\n";
        let now = parse_shader_key(out).expect("read");
        assert_eq!(now.version, "manifest 0123abcd.3");
        assert_eq!((now.programs, now.changed.clone()), (1000, vec![(1, 400), (2, 10), (3, 60)]));
        // The first start, and the first after a launcher of the constant (1.7.5 and before).
        assert!(shaders_notice("", &now));
        assert!(shaders_notice("1.7.3", &now));
        // Seen already.
        assert!(!shaders_notice("manifest 0123abcd.3", &now));
        // From epoch 2: 60 of 1,000 changed (a twentieth is 50).
        assert!(shaders_notice("manifest 0123abcd.2", &now));
        // From epoch 2 with only 10 at epoch 3: too few to say.
        let few = ShaderKey { changed: vec![(1, 400), (3, 10)], ..now.clone() };
        assert!(!shaders_notice("manifest 0123abcd.2", &few));
        // Another series: everything again.
        assert!(shaders_notice("manifest ffffffff.3", &few));
        // Keyed on the sources: each other build translates everything again.
        let sources = parse_shader_key("key sources 290cb6fb8c87a80d\n").expect("read");
        assert!(shaders_notice("manifest 0123abcd.3", &sources));
        assert!(!shaders_notice("sources 290cb6fb8c87a80d", &sources));
        // No key line: nothing known.
        assert_eq!(parse_shader_key("D3D12 runtime\n"), None);
    }

    #[test]
    fn a_play_writes_only_what_the_launcher_changed_or_the_file_lacks() {
        let file: Values = vec![("upscaler", "fsr".into()), ("vsync", "off".into()), ("exposure", "default".into())];
        let menu: Values = vec![("prompts", "auto".into())];
        // The first Play: everything.
        assert_eq!(to_write("settings", &file, "", ""), file);
        let before = written_text(&file, &menu, &Vec::new());
        // F10 changed vsync since: kept; the launcher changed the upscaler: written.
        let now = "[picture]\r\nupscaler = fsr\r\nvsync = on\r\nexposure = default\r\n";
        let mut next = file.clone();
        next[0].1 = "dlss".into();
        assert_eq!(to_write("settings", &next, &before, now), vec![("upscaler", "dlss".to_owned())]);
        // A line gone from the file: written again.
        assert_eq!(to_write("settings", &file, &before, "vsync = on\r\n"), vec![("upscaler", "fsr".to_owned()), ("exposure", "default".to_owned())]);
        // The menu's file apart from the settings file.
        assert!(to_write("menu", &menu, &before, "prompts = xbox\r\n").is_empty());
        assert_eq!(to_write("menu", &menu, "", "prompts = xbox\r\n"), menu);
    }

    #[test]
    fn what_f10_changed_since_the_last_play_comes_back_to_the_launcher() {
        let file: Values = vec![
            ("upscaler", "fsr".into()),
            ("upscaler_mode", "native".into()),
            ("frame_generation", "off".into()),
            ("vsync", "off".into()),
            ("language", "default".into()),
        ];
        let menu: Values = vec![("prompts", "auto".into()), ("output", "0".into())];
        let before = written_text(&file, &menu, &Vec::new());
        let same = "upscaler = fsr\nupscaler_mode = native\nframe_generation = off\nvsync = off\nlanguage = default\n";
        // Nothing changed; and no record: nothing known.
        assert!(f10_changes(&before, same, "prompts = auto\noutput = 0\n", "", true).is_empty());
        assert!(f10_changes("", "vsync = on\n", "", "", true).is_empty());
        // F10 changed these since.
        let settings = "upscaler = dlss\nupscaler_mode = quality\nframe_generation = 2x\nframe_generator = dlss\nvsync = on\nlanguage = pt-BR\n";
        let got = f10_changes(&before, settings, "prompts = playstation\noutput = 1\n", "", true);
        for want in [
            ("vsync", "on"),
            ("language", "pt-BR"),
            ("upscaler", "dlss quality"),
            ("frame_generation", "dlss 2x"),
            ("prompts", "playstation"),
            ("hdr", "on"),
        ] {
            assert!(got.contains(&(want.0, want.1.to_owned())), "{want:?} in {got:?}");
        }
        // No DLSS here: a DLSS choice is not taken.
        let got = f10_changes(&before, settings, "", "", false);
        assert!(!got.iter().any(|(k, _)| *k == "upscaler" || *k == "frame_generation"), "{got:?}");
        // The upscaler off: the game's TAA.
        let got = f10_changes(&before, &same.replace("upscaler = fsr", "upscaler = off"), "", "", true);
        assert_eq!(got, vec![("upscaler", "game taa".to_owned())]);
        // The mouse, from controls.ini.
        let mut s = Settings::default();
        s.set("mouse_sens", "2.0");
        let controls = controls_choices(&s);
        assert_eq!(controls, vec![("sensitivity", "2".to_owned()), ("invert_y", "0".to_owned())]);
        let before = written_text(&file, &menu, &controls);
        let got = f10_changes(&before, "", "", "; keys\r\nsensitivity = 0.75\r\ninvert_y = 1\r\n", true);
        assert_eq!(got, vec![("mouse_sens", "0.75".to_owned()), ("invert_y", "on".to_owned())]);
        // Density, a 120 cap and XeSS frame generation changed in F10 come
        // back too (they used to be dropped and reverted at the next Play).
        let file: Values = vec![
            ("crowd_density", "100%".into()),
            ("traffic_density", "100%".into()),
            ("frame_rate", "60".into()),
            ("frame_generation", "off".into()),
        ];
        let before = written_text(&file, &Vec::new(), &Vec::new());
        let settings = "crowd_density = 50%\ntraffic_density = 75%\nframe_rate = 120\nframe_generation = 2x\nframe_generator = xess\n";
        let got = f10_changes(&before, settings, "", "", true);
        for want in [
            ("crowd_density", "50%"),
            ("traffic_density", "75%"),
            ("frame_rate", "120"),
            ("frame_generation", "xess 2x"),
        ] {
            assert!(got.contains(&(want.0, want.1.to_owned())), "{want:?} in {got:?}");
        }
    }

    #[test]
    fn a_stream_budget_is_any_number_from_2000_to_16000() {
        assert_eq!(super::stream_budget("2800"), Some(2800));
        assert_eq!(super::stream_budget(" 3000 "), Some(3000));
        assert_eq!(super::stream_budget("2000"), Some(2000));
        assert_eq!(super::stream_budget("1500"), None);
        assert_eq!(super::stream_budget("default"), None);
        assert_eq!(super::stream_budget("20000"), None);
    }
    use std::path::PathBuf;

    fn layer_in(dir: &Path, fsr: bool, dlss: bool) -> Layer {
        let bin = dir.join("bin");
        if fsr {
            std::fs::create_dir_all(bin.join("fsr")).unwrap();
            std::fs::write(bin.join("fsr").join("amd_fidelityfx_loader_dx12.dll"), b"x").unwrap();
        }
        if dlss {
            std::fs::create_dir_all(bin.join("dlss")).unwrap();
            std::fs::write(bin.join("dlss").join("nvngx_dlss.dll"), b"x").unwrap();
        }
        Layer { exe: bin.join("clancy.exe"), bin, replace: None, home: dir.to_path_buf() }
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("clancy-play-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_size_off_the_games_list_goes_by_variable_only() {
        assert_eq!(resolution_of("default", "primary"), None);
        assert_eq!(resolution_variable("2560x1440", "primary"), None);
        assert_eq!(resolution_variable("2560x1600", "primary").as_deref(), Some("2560x1600"));
        assert!(system::fits_output(5120, 2160) && !system::fits_output(1024, 768) && !system::fits_output(2561, 1440));
    }

    #[test]
    fn the_ultra_upscaler_modes_keep_the_upscaler_on() {
        for by in ["dlss", "fsr"] {
            for mode in ["native", "ultra quality", "quality", "balanced", "performance", "ultra performance"] {
                assert_eq!(mode_of(&format!("{by} {mode}"), &format!("{by} ")), Some(mode), "{by} {mode}");
            }
        }
        assert_eq!(mode_of("fsr nonsense", "fsr "), None);
    }

    #[test]
    fn ultra_quality_sets_every_option_and_takes_back_only_its_own() {
        let on = ultra_values(true, "");
        assert_eq!(on.len(), ULTRA_KEYS.len());
        assert!(on.iter().all(|(_, v)| v == "ultra"));
        let now = "[untested]\r\ntree_quality = ultra\r\nwater_quality = high\r\nmirror_quality = default\r\n";
        assert_eq!(ultra_values(false, now), vec![("tree_quality", "default".to_owned())]);
        assert!(ultra_values(false, "").is_empty());
    }

    #[test]
    fn saves_are_imported_whole_after_the_ones_here_are_backed_up() {
        let d = std::env::temp_dir().join(format!("clancy-import-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let write = |p: PathBuf, text: &str| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        // Another install, and the saves here (a container's newer version than the import's).
        let other = d.join("other");
        write(other.join("data").join("7952987A").join("saves").join("c").join("v1").join("0"), "theirs");
        write(other.join("data").join("7952987A").join("storage").join("s"), "their storage");
        let data = d.join("home").join("data").join("7952987A");
        write(data.join("saves").join("c").join("v2").join("0"), "ours");
        write(data.join("storage").join("s"), "our storage");
        write(data.join("settings.ini"), "kept");
        // Found from the install, its data folder, the title's folder and its saves folder.
        let from = other.join("data").join("7952987A");
        for picked in [other.clone(), other.join("data"), from.clone(), from.join("saves")] {
            assert_eq!(saves_source(&picked, "7952987A").as_deref(), Some(from.as_path()), "{picked:?}");
        }
        assert_eq!(saves_source(&d, "7952987A"), None);
        let backups = d.join("home").join("backups");
        let kept = replace_saves(&from, &data, &backups, "1").unwrap().unwrap();
        // The import whole: our newer version gone, theirs alone; the settings untouched.
        assert!(!data.join("saves").join("c").join("v2").exists());
        assert_eq!(std::fs::read_to_string(data.join("saves").join("c").join("v1").join("0")).unwrap(), "theirs");
        assert_eq!(std::fs::read_to_string(data.join("storage").join("s")).unwrap(), "their storage");
        assert_eq!(std::fs::read_to_string(data.join("settings.ini")).unwrap(), "kept");
        assert!(!data.join("saves.import").exists());
        // Ours backed up, and found again there to go back to.
        assert_eq!(std::fs::read_to_string(kept.join("saves").join("c").join("v2").join("0")).unwrap(), "ours");
        assert_eq!(saves_source(&kept, "7952987A").as_deref(), Some(kept.as_path()));
        replace_saves(&kept, &data, &backups, "2").unwrap();
        assert_eq!(std::fs::read_to_string(data.join("saves").join("c").join("v2").join("0")).unwrap(), "ours");
        assert!(!data.join("saves").join("c").join("v1").exists());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn saves_are_backed_up_and_only_the_newest_five_kept() {
        let d = scratch("backup");
        let data = d.join("data");
        std::fs::create_dir_all(data.join("saves").join("a")).unwrap();
        std::fs::write(data.join("saves").join("a").join("x.bin"), b"save").unwrap();
        let backups = d.join("backups");
        assert_eq!(backup_saves(&d.join("none"), &backups, "0").unwrap(), None);
        for i in 0..7 {
            let to = backup_saves(&data, &backups, &format!("2026121{i}")).unwrap().unwrap();
            assert_eq!(std::fs::read(to.join("saves").join("a").join("x.bin")).unwrap(), b"save");
        }
        let left: Vec<_> = std::fs::read_dir(&backups).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left.len(), 5);
        assert!(!left.contains(&"saves-20261210".to_owned()) && left.contains(&"saves-20261216".to_owned()));
    }

    #[test]
    fn native_upscaling_as_series_s_is_quality() {
        assert_eq!(upscaler_for_console("fsr native", true), "fsr quality");
        assert_eq!(upscaler_for_console("dlss native", true), "dlss quality");
        assert_eq!(upscaler_for_console("fsr native", false), "fsr native");
        assert_eq!(upscaler_for_console("dlss balanced", true), "dlss balanced");
        assert_eq!(upscaler_for_console("game taa", true), "game taa");
    }

    #[test]
    fn a_frame_rate_between_the_menu_steps_is_a_variable() {
        assert_eq!(frame_rate("45"), 45);
        assert_eq!(frame_rate(" 60 "), 60);
        assert_eq!(frame_rate("15"), 15);
        assert_eq!(frame_rate("14"), 60);
        assert_eq!(frame_rate("241"), 60);
        assert_eq!(frame_rate("x"), 60);
        let mut s = Settings::default();
        s.set("frame_rate", "45");
        assert!(menu_choices(&s, None).0.contains(&("frame_rate", "default".to_owned())));
        s.set("frame_rate", "40");
        assert!(menu_choices(&s, None).0.contains(&("frame_rate", "40".to_owned())));
    }

    #[test]
    fn exposure_goes_to_the_nearest_menu_step() {
        assert_eq!(exposure("0"), "default");
        assert_eq!(exposure("0.1"), "default");
        assert_eq!(exposure("0.3"), "+0.25");
        assert_eq!(exposure("1.2"), "+1.0");
        assert_eq!(exposure("-2.0"), "-2.0");
        assert_eq!(exposure("0.6"), "+0.5");
    }

    #[test]
    fn dlss_without_its_dll_is_the_same_fsr_mode_and_no_fsr_is_off() {
        let d = scratch("dlss");
        let mut s = Settings::default();
        s.set("upscaler", "dlss quality");
        s.set("frame_generation", "mvfg 3x");
        let (file, _) = menu_choices(&s, Some(&layer_in(&d, true, false)));
        let get = |k: &str| file.iter().find(|(n, _)| *n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("upscaler"), Some("fsr"));
        assert_eq!(get("upscaler_mode"), Some("quality"));
        assert_eq!(get("frame_generator"), Some("mvfg"));
        assert_eq!(get("frame_generation"), Some("3x"));
        let d2 = scratch("nofsr");
        let (file, menu) = menu_choices(&s, Some(&layer_in(&d2, false, false)));
        assert!(file.contains(&("upscaler", "off".into())));
        assert!(file.contains(&("frame_generation", "off".into())));
        assert!(menu.contains(&("display_mode", "borderless".into())));
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_dir_all(&d2);
    }

    #[test]
    fn ini_values_replace_the_last_line_of_a_key_and_keep_the_rest() {
        let d = scratch("ini");
        let p = d.join("x").join("settings.ini");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, "keep = 1\nResolution = a\nresolution = b\n").unwrap();
        set_ini_values(&p, &vec![("resolution", "2560x1440".into()), ("hdr", "1".into())]).unwrap();
        let t = std::fs::read_to_string(&p).unwrap();
        assert_eq!(t, "keep = 1\r\nResolution = a\r\nresolution = 2560x1440\r\nhdr = 1\r\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn ini_values_keep_a_line_whose_key_carries_a_multi_byte_character() {
        // Slicing at the key's byte length used to land inside the
        // cedilla and panic; the line is kept and the key still set.
        let d = scratch("ini-accent");
        let p = d.join("settings.ini");
        std::fs::write(&p, "Configura\u{e7}\u{e3}o = x\nframe_rate = 60\n").unwrap();
        set_ini_values(&p, &vec![("frame_rate", "120".into())]).unwrap();
        let t = std::fs::read_to_string(&p).unwrap();
        assert_eq!(t, "Configura\u{e7}\u{e3}o = x\r\nframe_rate = 120\r\n");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_read_only_ini_that_would_not_change_is_not_written() {
        let d = scratch("readonly");
        let p = d.join("settings.ini");
        std::fs::write(&p, "pom_quality = ultra\r\nvsync = 1\r\n").unwrap();
        let mut perm = std::fs::metadata(&p).unwrap().permissions();
        perm.set_readonly(true);
        std::fs::set_permissions(&p, perm.clone()).unwrap();
        // Nothing to write, or the same values: no write, so no error.
        assert!(set_ini_values(&p, &Vec::new()).is_ok());
        assert!(set_ini_values(&p, &vec![("vsync", "1".into())]).is_ok());
        assert!(crate::options::set_values(&p, &[("vsync", "1".into())]).is_ok());
        // A change: the write is refused, and the file is as it was.
        assert!(set_ini_values(&p, &vec![("vsync", "0".into())]).is_err());
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "pom_quality = ultra\r\nvsync = 1\r\n");
        #[allow(clippy::permissions_set_readonly_false)]
        perm.set_readonly(false);
        std::fs::set_permissions(&p, perm).unwrap();
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn intel_frame_generation_is_asked_for_by_variable_once_got() {
        let d = scratch("xess");
        let mut s = Settings::default();
        s.set("frame_generation", "xess 3x");
        // Not got: nothing asked of the layer, and the game's own frame generation is off.
        let e = environment(&s, &layer_in(&d, true, false), true, "20260101-000000");
        assert!(!e.iter().any(|(n, _)| n == "CLANCY_XESS_FG"));
        let mut file = Values::new();
        frame_generation(&mut file, s.get("frame_generation"));
        assert_eq!(
            file,
            vec![
                ("frame_generator", "default".to_owned()),
                ("frame_generation", "off".to_owned())
            ]
        );
        // Got: its multiplier and its folder.
        let xess = d.join("bin").join("xess");
        std::fs::create_dir_all(&xess).unwrap();
        std::fs::write(xess.join("libxess_fg.dll"), b"x").unwrap();
        std::fs::write(xess.join("libxell.dll"), b"x").unwrap();
        let e = environment(&s, &layer_in(&d, true, false), true, "20260101-000000");
        let get = |k: &str| e.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_XESS_FG"), Some("3"));
        assert_eq!(get("CLANCY_XESS_PATH"), Some(xess.display().to_string().as_str()));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_weather_fix_is_asked_for_only_when_turned_on() {
        let d = scratch("weather");
        let mut s = Settings::default();
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        assert!(!e.iter().any(|(n, _)| n == "CLANCY_WEATHER_FIX"));
        s.set("weather_fix", "on");
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        assert!(e.iter().any(|(n, v)| n == "CLANCY_WEATHER_FIX" && v == "1"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn priority_and_the_games_task_are_asked_for_only_when_turned_on() {
        let d = scratch("priority");
        let mut s = Settings::default();
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        assert!(!e.iter().any(|(n, _)| n == "CLANCY_PRIORITY" || n == "CLANCY_MMCSS"));
        s.set("priority", "on");
        s.set("mmcss", "on");
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        assert!(e.iter().any(|(n, v)| n == "CLANCY_PRIORITY" && v == "above_normal"));
        assert!(e.iter().any(|(n, v)| n == "CLANCY_MMCSS" && v == "1"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn mods_are_kept_out_only_when_the_switch_is_off() {
        let d = scratch("mods");
        let mut s = Settings::default();
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        assert!(!e.iter().any(|(n, _)| n == "CLANCY_NO_MODS"));
        s.set("mods", "off");
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        assert!(e.iter().any(|(n, v)| n == "CLANCY_NO_MODS" && v == "1"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_removed_pipelines_all_key_in_an_old_ini_asks_for_nothing() {
        // The toggle was dead (the flag changed nothing) and was removed:
        // an old ini still naming it is dropped at parse, and no variable
        // reaches the game.
        let d = scratch("pipelines-all");
        let s = Settings::parse("pipelines_all = on\r\n");
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        assert!(!e.iter().any(|(n, _)| n == "CLANCY_PIPELINES_ALL"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn store_owned_combines_toggles_and_extra_ids_without_duplicates() {
        // Nothing on, nothing typed: no CLANCY_OWNED at all (the default).
        let mut s = Settings::default();
        assert_eq!(owned_env(&s), None);
        s.set("store_owned", "  , ,");
        assert_eq!(owned_env(&s), None);
        // Ultimate Edition alone, then Vice City Pack alone.
        s.set("store_owned", "");
        s.set("store_ultimate", "on");
        assert_eq!(owned_env(&s).as_deref(), Some(STORE_ID_ULTIMATE_EDITION));
        s.set("store_ultimate", "off");
        s.set("store_vice_city", "on");
        assert_eq!(owned_env(&s).as_deref(), Some(STORE_ID_VICE_CITY_PACK));
        // Both, plus extras with spaces and duplicates of everything.
        s.set("store_ultimate", "on");
        s.set(
            "store_owned",
            " 9PN4LLBR8RCH , 9NBLGGH4R2V6 , 9PLVSSH8849X , 9NBLGGH4R2V6 , 9P1234567890 , ",
        );
        assert_eq!(
            owned_env(&s).as_deref(),
            Some("9PN4LLBR8RCH,9PLVSSH8849X,9NBLGGH4R2V6,9P1234567890")
        );
        // Extras alone, switches off.
        s.set("store_ultimate", "off");
        s.set("store_vice_city", "off");
        s.set("store_owned", " 9NBLGGH4R2V6 , 9P1234567890 , ");
        assert_eq!(owned_env(&s).as_deref(), Some("9NBLGGH4R2V6,9P1234567890"));
        // Typed in lower case: the same IDs, upper-case as the store writes
        // them, and a duplicate of a switch's ID in any case is one ID.
        s.set("store_ultimate", "on");
        s.set("store_owned", "9pn4llbr8rch, 9nblggh4r2v6");
        assert_eq!(
            owned_env(&s).as_deref(),
            Some("9PN4LLBR8RCH,9NBLGGH4R2V6")
        );
        s.set("store_ultimate", "off");
        s.set("store_owned", " 9NBLGGH4R2V6 , 9P1234567890 , ");
        // And the environment carries it (extra variables may still override).
        let d = scratch("owned");
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        assert!(e.iter().any(|(n, v)| n == "CLANCY_OWNED" && v == "9NBLGGH4R2V6,9P1234567890"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn streamline_is_written_only_on_an_nvidia_card_that_can_run_it() {
        assert_eq!(fg_backend_choice(true, true, "streamline"), "streamline");
        assert_eq!(fg_backend_choice(true, true, "Streamline"), "streamline");
        // An ini from an NVIDIA PC, read on AMD: ngx, as the hidden picker intends.
        assert_eq!(fg_backend_choice(false, true, "streamline"), "ngx");
        assert_eq!(fg_backend_choice(true, false, "streamline"), "ngx");
        assert_eq!(fg_backend_choice(true, true, "ngx"), "ngx");
        assert_eq!(fg_backend_choice(true, true, "bogus"), "ngx");
    }

    #[test]
    fn without_files_the_choices_go_by_the_engines_own_variables() {
        let d = scratch("env-nofiles");
        let mut s = Settings::default();
        s.set("vsync", "on");
        s.set("crowd_density", "50%");
        s.set("traffic_density", "75%");
        s.set("texture_upgrades", "5");
        s.set("fg_backend", "ngx");
        // No title files written: vsync, the densities and the FG
        // backend go by the variables the engine really reads.
        let e = environment(&s, &layer_in(&d, false, false), false, "20260101-000000");
        let get = |k: &str| e.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_VSYNC"), Some("on"));
        assert_eq!(get("CLANCY_CROWD_DENSITY"), Some("50%"));
        assert_eq!(get("CLANCY_TRAFFIC_DENSITY"), Some("75%"));
        assert_eq!(get("CLANCY_FG_BACKEND"), Some("ngx"));
        // Texture upgrades has no engine variable: none is invented.
        assert!(!e.iter().any(|(n, _)| n.contains("TEXTURE_UPGRADES")), "{e:?}");
        // With the files written, the INIs carry them and no variable
        // overrides what F10 may change.
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        for name in ["CLANCY_VSYNC", "CLANCY_CROWD_DENSITY", "CLANCY_TRAFFIC_DENSITY", "CLANCY_FG_BACKEND"] {
            assert!(!e.iter().any(|(n, _)| n == name), "{name}");
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_title_inis_are_written_as_a_play_writes_them() {
        // The helper prepare_pipelines shares with start: the files
        // land in the title's data folder before any child reads them.
        let d = scratch("title-inis");
        let mut s = Settings::default();
        s.set("vsync", "on");
        s.set("crowd_density", "50%");
        let layer = layer_in(&d, false, false);
        let unwritten = write_title_inis(&s, &layer, "7952987A").unwrap();
        assert!(unwritten.is_empty(), "{unwritten:?}");
        let data = d.join("data").join("7952987A");
        let settings = std::fs::read_to_string(data.join("settings.ini")).unwrap();
        assert!(settings.contains("vsync = on"), "{settings}");
        assert!(settings.contains("crowd_density = 50%"), "{settings}");
        assert!(data.join("menu_style.ini").is_file());
        assert!(data.join(WRITTEN).is_file());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn only_the_two_fg_backends_come_back_from_f10() {
        let file: Values = Vec::new();
        let menu: Values = vec![("fg_backend", "ngx".into())];
        let before = written_text(&file, &menu, &Vec::new());
        assert_eq!(
            f10_changes(&before, "", "fg_backend = Streamline\n", "", true),
            vec![("fg_backend", "streamline".to_owned())]
        );
        assert!(f10_changes(&before, "", "fg_backend = bogus\n", "", true).is_empty());
    }

    #[test]
    fn extra_variables_come_last_and_replace_earlier_ones() {
        let d = scratch("env");
        let mut s = Settings::default();
        s.set("game_dir", "D:\\G");
        s.set("audio_lock", "off");
        s.set("extra", "clancy_audio_lock=1; CLANCY_X = y ;bad=1; CLANCY_=z");
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        let get = |k: &str| e.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_GAME_DIR"), Some("D:\\G"));
        assert_eq!(get("CLANCY_AUDIO_LOCK"), Some("1"));
        assert_eq!(get("CLANCY_X"), Some("y"));
        assert_eq!(e.iter().filter(|(n, _)| n.eq_ignore_ascii_case("CLANCY_AUDIO_LOCK")).count(), 1);
        assert!(get("BAD").is_none() && get("CLANCY_").is_none());
        // Space-separated extras parse as separate variables (V2.1 fix).
        s.set("extra", "CLANCY_A=1 CLANCY_B=report");
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        let get = |k: &str| e.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_A"), Some("1"));
        assert_eq!(get("CLANCY_B"), Some("report"));
        // Tab/newline separators and a lower-case name with spaces parse too.
        s.set("extra", "clancy_a=1\tCLANCY_B=2\nclancy_c = 3");
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        let get = |k: &str| e.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_A"), Some("1"));
        assert_eq!(get("CLANCY_B"), Some("2"));
        assert_eq!(get("CLANCY_C"), Some("3"));
        // A quoted value keeps its spaces and semicolons whole.
        let (vars, rejected) = parse_extra("CLANCY_A=\"x y;z\" CLANCY_B=2");
        assert_eq!(vars, [("CLANCY_A".to_owned(), "x y;z".to_owned()), ("CLANCY_B".to_owned(), "2".to_owned())]);
        assert!(rejected.is_empty(), "{rejected:?}");
        // An invalid piece is rejected and said, not dropped in silence;
        // the valid ones around it still parse.
        let (vars, rejected) = parse_extra("CLANCY_A=1 bogus CLANCY_B=2 bad=3");
        assert_eq!(vars.len(), 2);
        assert_eq!(rejected, ["bogus", "bad=3"]);
        // A duplicate: the last occurrence wins.
        s.set("extra", "CLANCY_A=1;CLANCY_A=2");
        let e = environment(&s, &layer_in(&d, false, false), true, "20260101-000000");
        let get = |k: &str| e.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_A"), Some("2"));
        assert_eq!(e.iter().filter(|(n, _)| n == "CLANCY_A").count(), 1);
        let a = arguments(&s);
        assert_eq!(a[0], "run");
        assert_eq!(a[3..5], ["--console".to_owned(), "series-x".to_owned()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn pool_native_is_said_inert_where_it_cannot_act() {
        let mut s = Settings::default();
        s.set("extra", "CLANCY_POOL_NATIVE=1");
        // 16 GB, default budget: the audited inert case.
        assert!(pool_native_inert(&s, Some(16.0)));
        assert!(pool_native_inert(&s, None));
        // A numeric budget gives it a target; an 8 GB card's automatic
        // budget does too. Neither is inert.
        s.set("stream_budget", "2800");
        assert!(!pool_native_inert(&s, Some(16.0)));
        s.set("stream_budget", "default");
        assert!(!pool_native_inert(&s, Some(8.0)));
        // Off, or absent: nothing to say. The last piece wins.
        s.set("extra", "CLANCY_POOL_NATIVE=1;CLANCY_POOL_NATIVE=0");
        assert!(!pool_native_inert(&s, Some(16.0)));
        s.set("extra", "");
        assert!(!pool_native_inert(&s, Some(16.0)));
        // The memory line's state: saving on the 8 GB class, off at 16.
        assert_eq!(vram_saving_small_card(Some(8.0)), Some(true));
        assert_eq!(vram_saving_small_card(Some(16.0)), Some(false));
        assert_eq!(vram_saving_small_card(Some(0.0)), None);
        assert_eq!(vram_saving_small_card(None), None);
    }

    #[test]
    fn extra_winning_over_the_screen_is_listed_not_silent() {
        let d = scratch("extra-diff");
        let mut s = Settings::default();
        s.set("audio_lock", "off");
        s.set("priority", "on");
        // AUDIO_LOCK replaces the screen's 0; PRIORITY restates it;
        // POOL_NATIVE is extra-only. Only the real override is listed.
        s.set("extra", "CLANCY_AUDIO_LOCK=1;CLANCY_PRIORITY=above_normal;CLANCY_POOL_NATIVE=1");
        assert_eq!(
            extra_overrides(&s, &layer_in(&d, false, false)),
            vec![("CLANCY_AUDIO_LOCK".to_owned(), "0".to_owned(), "1".to_owned())]
        );
        s.set("extra", "");
        assert!(extra_overrides(&s, &layer_in(&d, false, false)).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn image_switches_are_off_by_default_and_extra_still_wins() {
        let d = scratch("image-switches");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        assert!(!s.on("anisotropy_16x") && !s.on("amd_texture_distance"));
        let env = environment(&s, &layer, true, "0");
        assert!(!env.iter().any(|(n, _)| n == "CLANCY_ANISOTROPY"));
        assert!(!env.iter().any(|(n, _)| n == "CLANCY_AMD_TEXTURE_DISTANCE"));
        s.set("anisotropy_16x", "on");
        s.set("amd_texture_distance", "on");
        let env = environment(&s, &layer, true, "0");
        assert!(env.iter().any(|(n, v)| n == "CLANCY_ANISOTROPY" && v == "16"));
        assert!(env.iter().any(|(n, v)| n == "CLANCY_AMD_TEXTURE_DISTANCE" && v == "1"));
        // extra keeps the last word, and the override is listed.
        s.set("extra", "CLANCY_ANISOTROPY=8");
        let env = environment(&s, &layer, true, "0");
        assert!(env.iter().any(|(n, v)| n == "CLANCY_ANISOTROPY" && v == "8"));
        assert_eq!(extra_value(&s, "CLANCY_ANISOTROPY").as_deref(), Some("8"));
        assert!(extra_overrides(&s, &layer)
            .iter()
            .any(|(n, was, now)| n == "CLANCY_ANISOTROPY" && was == "16" && now == "8"));
        // Visibility: AMD 11 GB+ or unknown only.
        assert!(amd_texture_distance_visible(None));
        assert!(amd_texture_distance_visible(Some(("AMD Radeon RX 9070", 16.0))));
        assert!(!amd_texture_distance_visible(Some(("AMD Radeon RX 7600", 8.0))));
        assert!(!amd_texture_distance_visible(Some(("NVIDIA GeForce RTX 4070", 12.0))));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn ab_cells_are_off_by_default_and_extra_still_wins() {
        // V4.06: the five A/B cell switches. Off: no flag reaches
        // the environment at all. On: exactly the real engine
        // flags. `extra` keeps the last word and the override is
        // listed. No engine/image preset sets a cell switch or
        // flag, so a preset never reapplies over a cell choice.
        let d = scratch("ab-cells");
        let layer = layer_in(&d, false, false);
        let keys = [
            "drain_visible_extra",
            "diag_counters",
            "detile_joblist",
            "detile_joblist_group",
            "heap_kernel_shadow",
        ];
        let flags = [
            "CLANCY_DRAIN_VISIBLE_EXTRA_MB",
            "CLANCY_MIP_GAP",
            "CLANCY_DESCRIPTOR_CENSUS",
            "CLANCY_DRAIN_STATS",
            "CLANCY_DS_STATS",
            "CLANCY_TEX_AGE",
            "CLANCY_DXGI_BUDGET_LOG",
            "CLANCY_FLAG_DUMP",
            "CLANCY_SUBMIT_TIMES",
            "CLANCY_DETILE_JOBLIST",
            "CLANCY_DETILE_JOBLIST_GROUP",
            "CLANCY_HEAP_KERNEL",
        ];
        let mut s = Settings::default();
        for key in keys {
            assert!(!s.on(key), "{key} must be off by default");
        }
        let env = environment(&s, &layer, true, "0");
        for flag in flags {
            assert!(!env.iter().any(|(n, _)| n == flag), "{flag} leaked while off");
        }
        for key in keys {
            s.set(key, "on");
        }
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_DRAIN_VISIBLE_EXTRA_MB"), Some("12"));
        assert_eq!(get("CLANCY_MIP_GAP"), Some("1"));
        assert_eq!(get("CLANCY_DESCRIPTOR_CENSUS"), Some("1"));
        assert_eq!(get("CLANCY_DRAIN_STATS"), Some("1"));
        assert_eq!(get("CLANCY_DS_STATS"), Some("1"));
        assert_eq!(get("CLANCY_TEX_AGE"), Some("1"));
        assert_eq!(get("CLANCY_DXGI_BUDGET_LOG"), Some("1"));
        assert_eq!(get("CLANCY_FLAG_DUMP"), Some("1"));
        assert_eq!(get("CLANCY_SUBMIT_TIMES"), Some("1"));
        assert_eq!(get("CLANCY_DETILE_JOBLIST"), Some("1"));
        assert_eq!(get("CLANCY_DETILE_JOBLIST_GROUP"), Some("1"));
        assert_eq!(get("CLANCY_HEAP_KERNEL"), Some("1"));
        // Emission is its own cell (V4.10): shadow alone never
        // sets it.
        assert_eq!(get("CLANCY_HEAP_KERNEL_EMIT"), None);
        // extra keeps the last word, and the override is listed.
        s.set("extra", "CLANCY_DRAIN_VISIBLE_EXTRA_MB=0;CLANCY_MIP_GAP=0;CLANCY_DS_STATS=0");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_DRAIN_VISIBLE_EXTRA_MB"), Some("0"));
        assert_eq!(get("CLANCY_MIP_GAP"), Some("0"));
        assert_eq!(get("CLANCY_DS_STATS"), Some("0"));
        let overrides = extra_overrides(&s, &layer);
        assert!(overrides.iter().any(|(n, was, now)| {
            n == "CLANCY_DRAIN_VISIBLE_EXTRA_MB" && was == "12" && now == "0"
        }));
        assert!(overrides
            .iter()
            .any(|(n, was, now)| n == "CLANCY_MIP_GAP" && was == "1" && now == "0"));
        // Presets never touch the cells: no switch in an image
        // preset, no flag in an engine preset's extra (so the
        // merge preserves a manual flag and a switch choice).
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert!(!keys.contains(key), "{} sets cell {key}", preset.id);
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            for flag in flags {
                assert!(!preset.extra.contains(flag), "{} ships {flag}", preset.id);
            }
        }
        // Option -> profile -> environment: the switches ride a
        // saved profile and land in the environment PLAY builds.
        let ini = d.join("launcher.ini");
        s.set("extra", "");
        crate::profiles::save(&ini, &s, "CELLS").unwrap();
        let mut now = Settings::default();
        crate::profiles::apply(&ini, &mut now, "CELLS", "20261217-010000").unwrap();
        for key in keys {
            assert!(now.on(key), "{key} did not ride the profile");
        }
        let env = environment(&now, &layer, true, "20261217-010000");
        assert!(env
            .iter()
            .any(|(n, v)| n == "CLANCY_DRAIN_VISIBLE_EXTRA_MB" && v == "12"));
        assert!(env.iter().any(|(n, v)| n == "CLANCY_HEAP_KERNEL" && v == "1"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn heap_kernel_emit_is_off_by_default_and_extra_still_wins() {
        // V4.10 K1: off by default and nothing reaches the
        // environment; on, it sets EMIT and implies the shadow
        // kernel flag; extra keeps the last word (the rollback
        // Diego can also flip in the launcher); no preset sets
        // the switch or ships the flag.
        let d = scratch("heap-k1");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        assert!(!s.on("heap_kernel_emit"), "K1 must be off by default");
        let env = environment(&s, &layer, true, "0");
        assert!(!env.iter().any(|(n, _)| n == "CLANCY_HEAP_KERNEL_EMIT"));
        assert!(!env.iter().any(|(n, _)| n == "CLANCY_HEAP_KERNEL"));
        s.set("heap_kernel_emit", "on");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_HEAP_KERNEL_EMIT"), Some("1"));
        assert_eq!(get("CLANCY_HEAP_KERNEL"), Some("1"), "emit implies shadow");
        s.set("extra", "CLANCY_HEAP_KERNEL_EMIT=0");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_HEAP_KERNEL_EMIT"), Some("0"), "extra wins");
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert_ne!(*key, "heap_kernel_emit", "{} sets K1", preset.id);
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            assert!(!preset.extra.contains("CLANCY_HEAP_KERNEL"), "{} ships K1", preset.id);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn roadmap411_cells_are_off_by_default_and_extra_still_wins() {
        // V4.11: detile floor 2, heap K2 shadow + probe and warm
        // compute prebind. Off by default, nothing reaches the
        // environment; on, exactly their flags; extra keeps the
        // last word; no preset sets a switch or ships a flag.
        // Game TAA native writes scaling_mode 1/1, plain game
        // TAA writes the title 2/3 back.
        let d = scratch("roadmap411");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        for key in ["detile_joblist_small", "heap_k2_shadow", "pipeline_prebind_compute"] {
            assert!(!s.on(key), "{key} must be off by default");
        }
        let flags = [
            "CLANCY_DETILE_JOBLIST_SMALL", "CLANCY_HEAP_K2_SHADOW",
            "CLANCY_HEAP_PROBE", "CLANCY_PIPELINE_PREBIND",
        ];
        let env = environment(&s, &layer, true, "0");
        for flag in flags {
            assert!(!env.iter().any(|(n, _)| n == flag), "{flag} leaked while off");
        }
        s.set("detile_joblist_small", "on");
        s.set("heap_k2_shadow", "on");
        s.set("pipeline_prebind_compute", "on");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_DETILE_JOBLIST_SMALL"), Some("1"));
        assert_eq!(get("CLANCY_HEAP_K2_SHADOW"), Some("1"));
        assert_eq!(get("CLANCY_HEAP_PROBE"), Some("1"));
        assert_eq!(get("CLANCY_PIPELINE_PREBIND"), Some("compute"));
        s.set("extra", "CLANCY_DETILE_JOBLIST_SMALL=0;CLANCY_PIPELINE_PREBIND=off");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_DETILE_JOBLIST_SMALL"), Some("0"), "extra wins");
        assert_eq!(get("CLANCY_PIPELINE_PREBIND"), Some("off"), "extra wins");
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert!(
                    !["detile_joblist_small", "heap_k2_shadow", "pipeline_prebind_compute"].contains(key),
                    "{} sets a V4.11 cell", preset.id
                );
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            for flag in flags {
                assert!(!preset.extra.contains(flag), "{} ships {flag}", preset.id);
            }
        }
        let mut s = Settings::default();
        s.set("upscaler", "game taa native");
        let (file, _) = menu_choices(&s, None);
        assert!(file.iter().any(|(k, v)| *k == "upscaler" && v == "off"));
        assert!(file.iter().any(|(k, v)| *k == "scaling_mode" && v == "1/1"));
        s.set("upscaler", "game taa");
        let (file, _) = menu_choices(&s, None);
        assert!(file.iter().any(|(k, v)| *k == "scaling_mode" && v == "2/3"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn cpugpu412_cells_are_off_by_default_and_extra_still_wins() {
        // V4.12: GPU phase times, exact F16, detile LDS record
        // and heap hold-move. Off by default, nothing reaches
        // the environment; on, exactly their flags (diag also
        // gains the card-passes line); extra keeps the last
        // word; no preset sets a switch or ships a flag.
        let d = scratch("cpugpu412");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        for key in ["gpu_card_times", "shader_f16_native", "detile_joblist_lds", "heap_hold_move"] {
            assert!(!s.on(key), "{key} must be off by default");
        }
        let flags = [
            "CLANCY_CARD_TIMES", "CLANCY_F16_NATIVE",
            "CLANCY_DETILE_JOBLIST_LDS", "CLANCY_HEAP_HOLD_MOVE",
            "CLANCY_CARD_PASSES_LOG",
        ];
        let env = environment(&s, &layer, true, "0");
        for flag in flags {
            assert!(!env.iter().any(|(n, _)| n == flag), "{flag} leaked while off");
        }
        s.set("gpu_card_times", "on");
        s.set("shader_f16_native", "on");
        s.set("detile_joblist_lds", "on");
        s.set("heap_hold_move", "on");
        s.set("diag_counters", "on");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        for flag in flags {
            assert_eq!(get(flag), Some("1"), "{flag}");
        }
        s.set("extra", "CLANCY_F16_NATIVE=0;CLANCY_CARD_TIMES=0");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_F16_NATIVE"), Some("0"), "extra wins");
        assert_eq!(get("CLANCY_CARD_TIMES"), Some("0"), "extra wins");
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert!(
                    !["gpu_card_times", "shader_f16_native", "detile_joblist_lds", "heap_hold_move"].contains(key),
                    "{} sets a V4.12 cell", preset.id
                );
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            for flag in flags {
                assert!(!preset.extra.contains(flag), "{} ships {flag}", preset.id);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn settings_divergence_names_f10_changes_and_nothing_else() {
        // V4.15: the audited case -- launcher FSR Quality +
        // XeSS (settings frame generation off) + vsync off,
        // F10 left Ultra Quality + FSR 2x + vsync on.
        let file: Values = vec![
            ("upscaler", "fsr".into()),
            ("upscaler_mode", "quality".into()),
            ("frame_generation", "off".into()),
            ("vsync", "off".into()),
            ("exposure", "+1.0".into()),
        ];
        let settings = "upscaler = fsr\nupscaler_mode = ultra quality\n                        frame_generation = 2x\nframe_generator = fsr\n                        vsync = on\nexposure = +1.5\n";
        assert_eq!(
            settings_divergence_from(&file, settings),
            [
                "upscaler mode launcher=quality F10=ultra quality",
                "frame generation launcher=off F10=2x",
                "vsync launcher=off F10=on",
                "exposure launcher=+1.0 F10=+1.5",
            ]
        );
        // Agreement (case aside) and missing lines: no warning.
        let same = "upscaler = FSR\nupscaler_mode = quality\nvsync = off\n";
        assert!(settings_divergence_from(&file, same).is_empty());
        assert!(settings_divergence_from(&file, "").is_empty());
    }

    #[test]
    fn upstream414_cells_defaults_extra_and_presets() {
        // V4.14: order + lens skip on by default (engine
        // default too, off says 0); boost/pool/XMA off by
        // default, on sets exactly their flags; extra wins;
        // no preset sets a switch or ships a flag.
        let d = scratch("upstream414");
        let layer = layer_in(&d, false, false);
        let keys = ["recording_order", "recording_boost", "lens_prepass_skip", "stream_pool_12g", "xma_simd", "hybrid_um_shadow"];
        let flags = ["CLANCY_SUBRENDER_ORDER", "CLANCY_SUBRENDER_BOOST", "CLANCY_AMD_SKIP_LENS_PREPASS", "CLANCY_STREAM_POOL_12G", "CLANCY_XMA_SIMD", "CLANCY_HYBRID_UM_SHADOW"];
        let mut s = Settings::default();
        assert!(s.on("recording_order") && s.on("lens_prepass_skip"));
        for key in ["recording_boost", "stream_pool_12g", "xma_simd", "hybrid_um_shadow"] {
            assert!(!s.on(key), "{key} must be off by default");
        }
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_SUBRENDER_ORDER"), Some("1"));
        assert_eq!(get("CLANCY_AMD_SKIP_LENS_PREPASS"), Some("1"));
        for flag in ["CLANCY_SUBRENDER_BOOST", "CLANCY_STREAM_POOL_12G", "CLANCY_XMA_SIMD", "CLANCY_HYBRID_UM_SHADOW"] {
            assert_eq!(get(flag), None, "{flag} leaked while off");
        }
        s.set("recording_order", "off");
        s.set("lens_prepass_skip", "off");
        s.set("recording_boost", "on");
        s.set("stream_pool_12g", "on");
        s.set("xma_simd", "on");
        s.set("hybrid_um_shadow", "on");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_SUBRENDER_ORDER"), Some("0"));
        assert_eq!(get("CLANCY_AMD_SKIP_LENS_PREPASS"), Some("0"));
        assert_eq!(get("CLANCY_SUBRENDER_BOOST"), Some("highest"));
        assert_eq!(get("CLANCY_STREAM_POOL_12G"), Some("1"));
        assert_eq!(get("CLANCY_XMA_SIMD"), Some("1"));
        assert_eq!(get("CLANCY_HYBRID_UM_SHADOW"), Some("1"));
        s.set("extra", "CLANCY_SUBRENDER_ORDER=1;CLANCY_STREAM_POOL_12G=0");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_SUBRENDER_ORDER"), Some("1"), "extra wins");
        assert_eq!(get("CLANCY_STREAM_POOL_12G"), Some("0"), "extra wins");
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert!(!keys.contains(key), "{} sets a V4.14 cell", preset.id);
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            for flag in flags {
                assert!(!preset.extra.contains(flag), "{} ships {flag}", preset.id);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }


    #[test]
    fn bigpack416_cells_defaults_extra_quality_and_presets() {
        // V4.16: fifteen cells off by default; on sets exactly
        // their flags (FSR proxy only under FSR generation);
        // extra wins; quality groups write high only while on
        // and not under ultra; no preset sets a switch or
        // ships a flag.
        let d = scratch("bigpack416");
        let layer = layer_in(&d, false, false);
        let keys = [
            "barrier_batch", "slab_reuse", "async_log", "heap_compare_sample",
            "card_before_lazy", "send_early_out", "pipeline_inworld_4", "drain_carry",
            "fsr_fg_proxy", "recording_time_sample", "vram_governor_enforce",
            "denoiser_raw", "quality_shadows", "quality_rt", "quality_reflection",
        ];
        let flags = [
            "CLANCY_BARRIER_BATCH", "CLANCY_SLAB_REUSE", "CLANCY_LOG_ASYNC",
            "CLANCY_HEAP_COMPARE_EVERY", "CLANCY_CARD_BEFORE_LAZY", "CLANCY_SEND_EARLY_OUT",
            "CLANCY_IN_WORLD_PIPELINE_WORKERS", "CLANCY_DRAIN_CARRY", "CLANCY_FSR_FG_PROXY",
            "CLANCY_SUBRENDER_TIME_SAMPLE", "CLANCY_VRAM_GOVERNOR", "CLANCY_TITLE_DENOISERS",
        ];
        let mut s = Settings::default();
        for key in keys {
            assert!(!s.on(key), "{key} must be off by default");
        }
        let env = environment(&s, &layer, true, "0");
        for flag in flags {
            assert!(!env.iter().any(|(n, _)| n == flag), "{flag} leaked while off");
        }
        for key in keys {
            s.set(key, "on");
        }
        // XeSS chosen: the FSR proxy must not take the chain.
        s.set("frame_generation", "xess 2x");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_BARRIER_BATCH"), Some("1"));
        assert_eq!(get("CLANCY_SLAB_REUSE"), Some("1"));
        assert_eq!(get("CLANCY_LOG_ASYNC"), Some("1"));
        assert_eq!(get("CLANCY_HEAP_COMPARE_EVERY"), Some("16"));
        assert_eq!(get("CLANCY_CARD_BEFORE_LAZY"), Some("1"));
        assert_eq!(get("CLANCY_SEND_EARLY_OUT"), Some("1"));
        assert_eq!(get("CLANCY_IN_WORLD_PIPELINE_WORKERS"), Some("4"));
        assert_eq!(get("CLANCY_DRAIN_CARRY"), Some("1"));
        assert_eq!(get("CLANCY_FSR_FG_PROXY"), None, "proxy under XeSS");
        assert_eq!(get("CLANCY_SUBRENDER_TIME_SAMPLE"), Some("4"));
        assert_eq!(get("CLANCY_VRAM_GOVERNOR"), Some("enforce"));
        assert_eq!(get("CLANCY_TITLE_DENOISERS"), Some("reflections raw"));
        s.set("frame_generation", "fsr 2x");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_FSR_FG_PROXY"), Some("1"));
        s.set("extra", "CLANCY_BARRIER_BATCH=0;CLANCY_VRAM_GOVERNOR=shadow");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_BARRIER_BATCH"), Some("0"), "extra wins");
        assert_eq!(get("CLANCY_VRAM_GOVERNOR"), Some("shadow"), "extra wins");
        // Quality groups in the file choices.
        let (file, _) = menu_choices(&s, Some(&layer));
        for k in [
            "directional_shadow_quality", "local_shadow_quality", "rt_directional_shadows",
            "rt_local_shadows", "bvh_quality", "reflection_quality", "mirror_quality",
            "global_illumination_quality",
        ] {
            assert!(file.contains(&(k, "high".to_owned())), "{k} high while on");
        }
        s.set("quality_ultra", "on");
        let (file, _) = menu_choices(&s, Some(&layer));
        assert!(!file.iter().any(|(k, _)| *k == "directional_shadow_quality"), "ultra wins");
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, value) in preset.settings {
                // V4.31 exception, declared: the Performance
                // light combo turns the quality groups off
                // (never on, never another V4.16 cell).
                let light_off = preset.id == "performance"
                    && ["quality_shadows", "quality_rt", "quality_reflection"].contains(key)
                    && *value == "off";
                assert!(light_off || !keys.contains(key), "{} sets a V4.16 cell", preset.id);
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            for flag in flags {
                // The governor ships as shadow in presets by
                // design; the enforce cell steps it up only
                // where extra does not hold shadow (extra
                // keeps the last word, asserted above).
                if flag == "CLANCY_VRAM_GOVERNOR" {
                    assert!(preset.extra.contains("CLANCY_VRAM_GOVERNOR=shadow"), "{} governor", preset.id);
                    continue;
                }
                assert!(!preset.extra.contains(flag), "{} ships {flag}", preset.id);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn v418_ranking_cells_defaults_env_extra_and_presets() {
        // V4.18 ranking pack: safe cells off by default in
        // code (compiler_guard on, the engine AMD default;
        // mip_bias picker off), on writes exactly its flag,
        // diagnostics off and exact, extra keeps last word,
        // no preset sets a switch or ships a flag.
        let d = scratch("v418");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        let toggles = [
            "thin_empty_skip", "dispatch_clamp", "made_ready",
            "mips_visible_prio", "mips_expected_boost",
            "mips_take_unlocked", "reaper_batch", "pace_precise",
            "card_compare_merge_runs", "antiflash_count",
            "zlib_store", "no_shader_replace",
        ];
        for key in toggles {
            assert!(!s.on(key), "{key} must be off by default");
        }
        assert!(s.on("compiler_guard"), "compiler guard on by default");
        assert_eq!(s.get("mip_bias"), "off");
        let env = environment(&s, &layer, true, "0");
        let get = |e: &Vec<(String, String)>, k: &str| {
            e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        for flag in [
            "CLANCY_THIN_EMPTY_SKIP", "CLANCY_DISPATCH_CLAMP",
            "CLANCY_OPT_MADE_READY", "CLANCY_MIPS_VISIBLE_PRIO",
            "CLANCY_MIPS_EXPECTED_BOOST", "CLANCY_MIPS_TAKE_UNLOCKED",
            "CLANCY_REAPER_BATCH", "CLANCY_PACE_PRECISE",
            "CLANCY_CARD_COMPARE_MERGE_RUNS", "CLANCY_KEEP_SHOWN_STATS",
            "CLANCY_COMPILER_GUARD", "CLANCY_MIP_BIAS",
            "CLANCY_ZLIB_STORE",
        ] {
            assert_eq!(get(&env, flag), None, "{flag} leaked while off");
        }
        assert_ne!(get(&env, "CLANCY_SHADER_REPLACE").as_deref(), Some("0"));
        for key in toggles {
            s.set(key, "on");
        }
        s.set("compiler_guard", "off");
        s.set("mip_bias", "auto-soft");
        let env = environment(&s, &layer, true, "0");
        for (flag, want) in [
            ("CLANCY_THIN_EMPTY_SKIP", "1"),
            ("CLANCY_DISPATCH_CLAMP", "1"),
            ("CLANCY_OPT_MADE_READY", "1"),
            ("CLANCY_MIPS_VISIBLE_PRIO", "1"),
            ("CLANCY_MIPS_EXPECTED_BOOST", "1"),
            ("CLANCY_MIPS_TAKE_UNLOCKED", "1"),
            ("CLANCY_REAPER_BATCH", "1"),
            ("CLANCY_PACE_PRECISE", "1"),
            ("CLANCY_CARD_COMPARE_MERGE_RUNS", "1"),
            ("CLANCY_KEEP_SHOWN_STATS", "1"),
            ("CLANCY_COMPILER_GUARD", "0"),
            ("CLANCY_MIP_BIAS", "auto-soft"),
            ("CLANCY_ZLIB_STORE", "1"),
            ("CLANCY_DSTORAGE_CACHE_GB", "32"),
            ("CLANCY_SHADER_REPLACE", "0"),
        ] {
            assert_eq!(get(&env, flag).as_deref(), Some(want), "{flag}");
        }
        s.set("extra", "CLANCY_THIN_EMPTY_SKIP=0;CLANCY_MIP_BIAS=off");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_THIN_EMPTY_SKIP").as_deref(), Some("0"), "extra wins");
        assert_eq!(get(&env, "CLANCY_MIP_BIAS").as_deref(), Some("off"), "extra wins");
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert!(
                    !toggles.contains(key) && *key != "compiler_guard" && *key != "mip_bias",
                    "{} sets a V4.18 cell",
                    preset.id
                );
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            for flag in ["CLANCY_THIN_EMPTY_SKIP", "CLANCY_PACE_PRECISE", "CLANCY_ZLIB_STORE"] {
                assert!(!preset.extra.contains(flag), "{} ships {flag}", preset.id);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn rtoff417_cells_defaults_extra_ultra_quality_and_presets() {
        // V4.17: rt_reduced (settings-only low) and rt_no_hits
        // (diagnostic variable) off by default in code; on,
        // exactly low on the three file keys / CLANCY_RT_NO_HITS=1;
        // extra wins over the diagnostic; ultra and a covering
        // quality group win over the low; turning rt_reduced off
        // puts its low keys back to default and leaves a hand-set
        // level; no preset sets a switch or ships the flag.
        let d = scratch("rtoff417");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        for key in ["rt_reduced", "rt_no_hits"] {
            assert!(!s.on(key), "{key} must be off by default");
        }
        let env = environment(&s, &layer, true, "0");
        assert!(!env.iter().any(|(n, _)| n == "CLANCY_RT_NO_HITS"), "no-hits leaked while off");
        let (file, _) = menu_choices(&s, Some(&layer));
        for k in RT_REDUCED_KEYS {
            assert!(!file.iter().any(|(n, _)| *n == *k), "{k} written while rt_reduced off");
        }
        // Diagnostic on: exactly its flag; extra keeps the last word.
        s.set("rt_no_hits", "on");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_RT_NO_HITS"), Some("1"));
        s.set("extra", "CLANCY_RT_NO_HITS=0");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_RT_NO_HITS"), Some("0"), "extra wins");
        s.set("extra", "");
        // Reduced on: low on exactly its floor keys, once each.
        s.set("rt_reduced", "on");
        let (file, _) = menu_choices(&s, Some(&layer));
        for k in RT_REDUCED_KEYS {
            let values: Vec<&str> = file.iter().filter(|(n, _)| *n == *k).map(|(_, v)| v.as_str()).collect();
            assert_eq!(values, ["low"], "{k} while rt_reduced on");
        }
        // A covering quality group wins over the low for its keys:
        // high once, no low beside it; the uncovered key stays low.
        s.set("quality_reflection", "on");
        let (file, _) = menu_choices(&s, Some(&layer));
        for k in ["global_illumination_quality", "reflection_quality"] {
            let values: Vec<&str> = file.iter().filter(|(n, _)| *n == k).map(|(_, v)| v.as_str()).collect();
            assert_eq!(values, ["high"], "{k} quality group wins");
        }
        let values: Vec<&str> = file
            .iter()
            .filter(|(n, _)| *n == "local_shadow_quality")
            .map(|(_, v)| v.as_str())
            .collect();
        assert_eq!(values, ["low"], "local shadow still reduced");
        s.set("quality_reflection", "off");
        // Ultra wins: the reduced keys are not written at all
        // (write_title_inis puts ultra over them).
        s.set("quality_ultra", "on");
        let (file, _) = menu_choices(&s, Some(&layer));
        for k in RT_REDUCED_KEYS {
            assert!(!file.iter().any(|(n, _)| *n == *k), "{k} written under ultra");
        }
        s.set("quality_ultra", "off");
        // Turning rt_reduced off: low back to default, a level set
        // by hand stays, keys outside the switch untouched.
        let game = d.join("game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("MicrosoftGame.config"), "<TitleId>7952987A</TitleId>").unwrap();
        let data = d.join("data").join("7952987A");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(
            data.join("settings.ini"),
            "global_illumination_quality = low\r\nreflection_quality = high\r\nlocal_shadow_quality = low\r\nmirror_quality = low\r\nbvh_quality = low\r\n",
        )
        .unwrap();
        rt_reduced_off(&layer, game.to_str().unwrap()).unwrap();
        let now = std::fs::read_to_string(data.join("settings.ini")).unwrap();
        assert!(now.contains("global_illumination_quality = default"), "{now}");
        assert!(now.contains("reflection_quality = high"), "hand-set level stays: {now}");
        assert!(now.contains("local_shadow_quality = default"), "{now}");
        assert!(now.contains("mirror_quality = default"), "mirror is in the floor now: {now}");
        assert!(now.contains("bvh_quality = default"), "BVH is in the floor now: {now}");
        // V4.31: Performance sets rt_reduced on (the light
        // combo, said on the card), every other card sets it
        // off; rt_no_hits stays in no preset, ever.
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, value) in preset.settings {
                assert_ne!(*key, "rt_no_hits", "{} sets no-hits", preset.id);
                if *key == "rt_reduced" {
                    assert_eq!(*value, if preset.id == "performance" { "on" } else { "off" }, "{}", preset.id);
                }
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            assert!(!preset.extra.contains("CLANCY_RT_NO_HITS"), "{} ships no-hits", preset.id);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn heap_delta_picker_defaults_off_and_extra_wins() {
        // T1-sombra: off by default (diagnostic exception), the
        // picker writes only shadow, a hand-edited on passes
        // through for the engine to coerce, extra keeps the last
        // word; only the V4.36 weekend card sets it, and only off.
        let d = scratch("heapdelta");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        assert_eq!(s.get("heap_delta"), "off");
        let get = |e: &Vec<(String, String)>| {
            e.iter()
                .find(|(n, _)| n == "CLANCY_HEAP_DELTA")
                .map(|(_, v)| v.clone())
        };
        assert_eq!(get(&environment(&s, &layer, true, "0")), None);
        s.set("heap_delta", "shadow");
        assert_eq!(
            get(&environment(&s, &layer, true, "0")).as_deref(),
            Some("shadow")
        );
        s.set("heap_delta", "on");
        assert_eq!(
            get(&environment(&s, &layer, true, "0")).as_deref(),
            Some("on"),
            "engine coerces on to shadow and logs it"
        );
        s.set("extra", "CLANCY_HEAP_DELTA=off");
        assert_eq!(
            get(&environment(&s, &layer, true, "0")).as_deref(),
            Some("off"),
            "extra wins"
        );
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, value) in preset.settings {
                if *key == "heap_delta" {
                    assert_eq!(preset.id, "performance", "{} sets heap_delta", preset.id);
                    assert_eq!(*value, "off", "weekend heap_delta is off for playing");
                }
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            assert!(
                !preset.extra.contains("CLANCY_HEAP_DELTA"),
                "{} ships heap delta",
                preset.id
            );
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn v440_draw_times_cell_default_env_and_extra_wins() {
        // V4.40: draw_times off by default in code (diagnostic
        // exception); on writes exactly CLANCY_DRAW_TIMES=1;
        // extra keeps the last word.
        let d = scratch("v440");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        assert!(!s.on("draw_times"), "draw_times must be off by default");
        let get = |e: &Vec<(String, String)>, k: &str| {
            e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_DRAW_TIMES"), None, "leaked while off");
        s.set("draw_times", "on");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_DRAW_TIMES").as_deref(), Some("1"));
        s.set("extra", "CLANCY_DRAW_TIMES=0");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_DRAW_TIMES").as_deref(), Some("0"), "extra wins");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn v435_cells_defaults_env_and_extra_wins() {
        // V4.35: stream_log and draw_packets off by default in
        // code (the census is a declared diagnostic exception),
        // show_last_session on; on/shadow write exactly their
        // flag, a hand-edited draw_packets=on passes through for
        // the engine to coerce, extra keeps the last word; only
        // the V4.36 weekend card sets stream_log (on) and
        // draw_packets (off), and no preset sets show_last_session.
        let d = scratch("v435");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        assert_eq!(s.get("stream_log"), "off");
        assert_eq!(s.get("draw_packets"), "off");
        assert_eq!(s.get("show_last_session"), "on");
        let get = |e: &Vec<(String, String)>, k: &str| {
            e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_STREAM_LOG"), None);
        assert_eq!(get(&env, "CLANCY_DRAW_PACKETS"), None);
        s.set("stream_log", "on");
        s.set("draw_packets", "shadow");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_STREAM_LOG").as_deref(), Some("1"));
        assert_eq!(get(&env, "CLANCY_DRAW_PACKETS").as_deref(), Some("shadow"));
        s.set("draw_packets", "on");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(
            get(&env, "CLANCY_DRAW_PACKETS").as_deref(),
            Some("on"),
            "engine coerces on to shadow and logs it"
        );
        s.set("extra", "CLANCY_STREAM_LOG=0;CLANCY_DRAW_PACKETS=off");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_STREAM_LOG").as_deref(), Some("0"), "extra wins");
        assert_eq!(get(&env, "CLANCY_DRAW_PACKETS").as_deref(), Some("off"), "extra wins");
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, value) in preset.settings {
                assert_ne!(*key, "show_last_session", "{} sets {key}", preset.id);
                if *key == "stream_log" || *key == "draw_packets" {
                    assert_eq!(preset.id, "performance", "{} sets {key}", preset.id);
                    assert_eq!(
                        *value,
                        if *key == "stream_log" { "on" } else { "off" },
                        "weekend {key}"
                    );
                }
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            assert!(
                !preset.extra.contains("CLANCY_STREAM_LOG")
                    && !preset.extra.contains("CLANCY_DRAW_PACKETS"),
                "{} ships a V4.35 flag",
                preset.id
            );
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn ds_priority_defaults_on_below_beats_preset_extra_wins() {
        // V4.32: on by default (the engine/preset normal),
        // off writes below and beats only the preset's
        // shipped normal; a manual extra keeps last word;
        // no preset sets the switch.
        let d = scratch("dspriority");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        assert!(s.on("ds_priority"));
        let get = |e: &Vec<(String, String)>| {
            e.iter().find(|(n, _)| n == "CLANCY_DSTORAGE_PRIORITY").map(|(_, v)| v.clone())
        };
        assert_eq!(get(&environment(&s, &layer, true, "0")).as_deref(), Some("normal"));
        s.set("ds_priority", "off");
        s.set("extra", "CLANCY_DSTORAGE_PRIORITY=normal");
        assert_eq!(get(&environment(&s, &layer, true, "0")).as_deref(), Some("below"), "off beats preset normal");
        assert!(cell_overrides(&s).iter().any(|(n, a, b)| n == "CLANCY_DSTORAGE_PRIORITY" && a == "normal" && b == "below"));
        s.set("extra", "CLANCY_DSTORAGE_PRIORITY=above");
        assert_eq!(get(&environment(&s, &layer, true, "0")).as_deref(), Some("above"), "manual extra wins");
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert_ne!(*key, "ds_priority", "{} sets ds_priority", preset.id);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn v424_downtown_cells_defaults_env_and_extra() {
        // V4.24: three toggles off by default in code; on
        // writes exactly its flag; extra keeps the last word.
        let d = scratch("v424");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        let cells = [
            ("heap_batch_resolve", "CLANCY_HEAP_BATCH_RESOLVE"),
            ("dropped_reason_stats", "CLANCY_DROPPED_REASON_STATS"),
            ("join_wait_stats", "CLANCY_JOIN_WAIT_STATS"),
        ];
        for (key, _) in cells {
            assert!(!s.on(key), "{key} must be off by default");
        }
        let get = |e: &Vec<(String, String)>, k: &str| {
            e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        let env = environment(&s, &layer, true, "0");
        for (_, flag) in cells {
            assert_eq!(get(&env, flag), None, "{flag} leaked while off");
        }
        for (key, _) in cells {
            s.set(key, "on");
        }
        let env = environment(&s, &layer, true, "0");
        for (_, flag) in cells {
            assert_eq!(get(&env, flag).as_deref(), Some("1"), "{flag}");
        }
        s.set("extra", "CLANCY_HEAP_BATCH_RESOLVE=0;CLANCY_JOIN_WAIT_STATS=0");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_HEAP_BATCH_RESOLVE").as_deref(), Some("0"), "extra wins");
        assert_eq!(get(&env, "CLANCY_JOIN_WAIT_STATS").as_deref(), Some("0"), "extra wins");
        assert_eq!(get(&env, "CLANCY_DROPPED_REASON_STATS").as_deref(), Some("1"));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn v425_jaxe_cells_defaults_env_and_extra() {
        // V4.25: seven toggles off by default in code; on
        // writes exactly its flag; extra keeps the last
        // word; no preset sets them.
        let d = scratch("v425");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        let cells = [
            ("barrier_dedup_conditional", "CLANCY_BARRIER_DEDUP_CONDITIONAL"),
            ("route_lru_sampled", "CLANCY_ROUTE_LRU_SAMPLED"),
            ("tex_footprint_cache", "CLANCY_TEX_FOOTPRINT_CACHE"),
            ("ds_store_reserve", "CLANCY_DS_STORE_RESERVE"),
            ("empty_list_stats", "CLANCY_EMPTY_LIST_STATS"),
            ("fsr_barrier_stats", "CLANCY_FSR_BARRIER_STATS"),
            ("tlas_reuse_stats", "CLANCY_TLAS_REUSE_STATS"),
        ];
        for (key, _) in cells {
            assert!(!s.on(key), "{key} must be off by default");
        }
        let get = |e: &Vec<(String, String)>, k: &str| {
            e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        let env = environment(&s, &layer, true, "0");
        for (_, flag) in cells {
            assert_eq!(get(&env, flag), None, "{flag} leaked while off");
        }
        for (key, _) in cells {
            s.set(key, "on");
        }
        let env = environment(&s, &layer, true, "0");
        for (_, flag) in cells {
            assert_eq!(get(&env, flag).as_deref(), Some("1"), "{flag}");
        }
        s.set("extra", "CLANCY_BARRIER_DEDUP_CONDITIONAL=0;CLANCY_DS_STORE_RESERVE=0");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_BARRIER_DEDUP_CONDITIONAL").as_deref(), Some("0"), "extra wins");
        assert_eq!(get(&env, "CLANCY_DS_STORE_RESERVE").as_deref(), Some("0"), "extra wins");
        assert_eq!(get(&env, "CLANCY_ROUTE_LRU_SAMPLED").as_deref(), Some("1"));
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert!(
                    !cells.iter().any(|(k, _)| k == key),
                    "{} sets a V4.25 cell",
                    preset.id
                );
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            for (_, flag) in cells {
                assert!(!preset.extra.contains(flag), "{} ships {flag}", preset.id);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn v428_gpu_crash_guard_arms_forces_and_expires() {
        // V4.28 (Bogdy 2.6.0 idea, our own code): off by
        // default; a new card/driver stop arms 3 guarded
        // starts, an old or plain crash never does; while
        // armed the risky switches stay off against cell and
        // extra alike, named in cell_overrides; quality and
        // frame generation are untouched; no preset sets it.
        let d = scratch("v428");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        assert!(!s.on("gpu_crash_guard"), "off by default in code");
        assert_eq!(gpu_guard_left(&s), 0);
        assert!(!gpu_guard_active(&s));
        // Arming: new GPU crash arms, everything else does not.
        assert_eq!(gpu_guard_arm(0, 100, 200, true, 100), (3, 200));
        assert_eq!(gpu_guard_arm(0, 200, 200, true, 100), (0, 200), "already handled");
        assert_eq!(gpu_guard_arm(0, 100, 200, true, 200), (0, 100), "already told about");
        assert_eq!(gpu_guard_arm(0, 100, 200, false, 100), (0, 100), "not a card stop");
        assert_eq!(gpu_guard_arm(1, 200, 300, true, 200), (3, 300), "a new stop re-arms");
        let get = |e: &Vec<(String, String)>, k: &str| {
            e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        // Risky switches on by cell and by extra, guard armed.
        s.set("gpu_crash_guard", "on");
        s.set("gpu_guard_left", "3");
        s.set("async_compute", "on");
        s.set("gpu_card_times", "on");
        s.set("slab_reuse", "on");
        s.set("extra", "CLANCY_DYNAMIC_CHUNK=1024;CLANCY_F16_NATIVE=1;CLANCY_RT_NO_HITS=1;CLANCY_DETILE_JOBLIST_GROUP=1;CLANCY_SLAB_REUSE=1");
        assert!(gpu_guard_active(&s));
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_GPU_CRASH_GUARD").as_deref(), Some("3"));
        for &(flag, _) in GPU_GUARD_FORCED {
            assert_eq!(get(&env, flag).as_deref(), Some("0"), "{flag} held off");
        }
        let named: Vec<_> = cell_overrides(&s).into_iter().map(|(n, _, now)| (n, now)).collect();
        for &(flag, _) in GPU_GUARD_FORCED {
            assert!(named.contains(&(flag.to_owned(), "0".to_owned())), "{flag} named");
        }
        // Switch off cancels at once; counter spent expires.
        s.set("gpu_crash_guard", "off");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_GPU_CRASH_GUARD"), None);
        assert_eq!(get(&env, "CLANCY_ASYNC_COMPUTE").as_deref(), Some("1"), "cell stands again");
        s.set("gpu_crash_guard", "on");
        s.set("gpu_guard_left", "0");
        assert!(!gpu_guard_active(&s));
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_GPU_CRASH_GUARD"), None);
        // A hand-edited counter is clamped, never trusted raw.
        s.set("gpu_guard_left", "99");
        assert_eq!(gpu_guard_left(&s), 3);
        for preset in crate::profiles::ENGINE_PRESETS {
            assert!(!preset.extra.contains("CLANCY_GPU_CRASH_GUARD"), "{} ships the guard", preset.id);
            assert!(!preset.extra.contains("gpu_crash_guard"), "{} sets the guard", preset.id);
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn v429_bogdy_cells_defaults_env_extra_guard_and_presets() {
        // V4.29 (Bogdy 2.6.0 ideas, our own code): the night
        // window barrier, kept_lru2 and the other-program VRAM
        // warning default on in code; the barrier writes only
        // its =0 (engine AMD default), kept writes both ways
        // (it left the preset extra, the switch is the source),
        // the warning writes no variable; extra keeps the last
        // word and is named where it beats the on switch; slab
        // reuse joined the guard's forced list; no preset sets
        // a cell or ships a flag.
        let d = scratch("v429");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        for key in ["night_window_barrier", "kept_lru2", "vram_other_warn"] {
            assert!(s.on(key), "{key} must be on by default");
        }
        let get = |e: &Vec<(String, String)>, k: &str| {
            e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_NIGHT_WINDOW_BARRIER"), None, "on writes nothing");
        assert_eq!(get(&env, "CLANCY_KEPT_LRU2").as_deref(), Some("1"));
        s.set("night_window_barrier", "off");
        s.set("kept_lru2", "off");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_NIGHT_WINDOW_BARRIER").as_deref(), Some("0"));
        assert_eq!(get(&env, "CLANCY_KEPT_LRU2").as_deref(), Some("0"));
        s.set("night_window_barrier", "on");
        s.set("kept_lru2", "on");
        s.set("extra", "CLANCY_NIGHT_WINDOW_BARRIER=0;CLANCY_KEPT_LRU2=0");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_NIGHT_WINDOW_BARRIER").as_deref(), Some("0"), "extra wins");
        assert_eq!(get(&env, "CLANCY_KEPT_LRU2").as_deref(), Some("0"), "extra wins");
        let named: Vec<_> = extra_overrides(&s, &layer).into_iter().map(|(n, _, now)| (n, now)).collect();
        assert!(named.contains(&("CLANCY_NIGHT_WINDOW_BARRIER".to_owned(), "0".to_owned())), "night override named");
        assert!(named.contains(&("CLANCY_KEPT_LRU2".to_owned(), "0".to_owned())), "kept override named");
        assert!(GPU_GUARD_FORCED.contains(&("CLANCY_SLAB_REUSE", "slab_reuse")), "slab held by the guard");
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert!(
                    !["night_window_barrier", "kept_lru2", "vram_other_warn"].contains(key),
                    "{} sets a V4.29 cell",
                    preset.id
                );
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            for flag in ["CLANCY_NIGHT_WINDOW_BARRIER", "CLANCY_KEPT_LRU2"] {
                assert!(!preset.extra.contains(flag), "{} ships {flag}", preset.id);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn v423_mandy_cells_defaults_env_and_sharpness() {
        // V4.23: shader_census/ds_cache_gb off by default in
        // code, audio_decode on like the engine (off writes
        // the =0); sharpness levels write exactly their
        // value; extra keeps the last word.
        let d = scratch("v423");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        assert!(!s.on("shader_census"));
        assert!(s.on("audio_decode"), "engine default is on");
        assert_eq!(s.get("ds_cache_gb"), "off");
        assert_eq!(s.get("mip_bias"), "off");
        let get = |e: &Vec<(String, String)>, k: &str| {
            e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_SHADER_CENSUS"), None);
        assert_eq!(get(&env, "CLANCY_AUDIO_DECODE_THREAD"), None);
        assert_eq!(get(&env, "CLANCY_DSTORAGE_CACHE_GB"), None);
        assert_eq!(get(&env, "CLANCY_MIP_BIAS"), None);
        s.set("shader_census", "on");
        s.set("audio_decode", "off");
        s.set("ds_cache_gb", "64");
        s.set("mip_bias", "auto");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_SHADER_CENSUS").as_deref(), Some("1"));
        assert_eq!(get(&env, "CLANCY_AUDIO_DECODE_THREAD").as_deref(), Some("0"));
        assert_eq!(get(&env, "CLANCY_DSTORAGE_CACHE_GB").as_deref(), Some("64"));
        assert_eq!(get(&env, "CLANCY_MIP_BIAS").as_deref(), Some("auto"));
        s.set("mip_bias", "auto-soft");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_MIP_BIAS").as_deref(), Some("auto-soft"));
        s.set("extra", "CLANCY_SHADER_CENSUS=0;CLANCY_DSTORAGE_CACHE_GB=8");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_SHADER_CENSUS").as_deref(), Some("0"), "extra wins");
        assert_eq!(get(&env, "CLANCY_DSTORAGE_CACHE_GB").as_deref(), Some("8"), "extra wins");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn v422_cells_defaults_env_extra_and_banners() {
        // V4.22: seven toggles + pressure picker off by
        // default in code; on writes exactly its flag;
        // extra keeps the last word; submit/pressure
        // divergence is named, never silent.
        let d = scratch("v422");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        let cells = [
            ("session_report", "CLANCY_SESSION_REPORT"),
            ("route_index", "CLANCY_ROUTE_INDEX"),
            ("route_warm", "CLANCY_ROUTE_WARM"),
            ("pass_submit_census", "CLANCY_PASS_SUBMIT_CENSUS"),
            ("detile_bytes", "CLANCY_DETILE_STATS"),
            ("submit_coalesce", "CLANCY_OPT_SUBMIT_COALESCE"),
            ("submit_ahead", "CLANCY_SUBMIT_AHEAD"),
        ];
        for (key, _) in cells {
            assert!(!s.on(key), "{key} must be off by default");
        }
        assert_eq!(s.get("pressure_governor"), "off");
        let get = |e: &Vec<(String, String)>, k: &str| {
            e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        let env = environment(&s, &layer, true, "0");
        for (_, flag) in cells {
            assert_eq!(get(&env, flag), None, "{flag} leaked while off");
        }
        assert_eq!(get(&env, "CLANCY_PRESSURE_GOVERNOR"), None);
        for (key, flag) in cells {
            s.set(key, "on");
            let env = environment(&s, &layer, true, "0");
            assert_eq!(get(&env, flag).as_deref(), Some("1"), "{flag}");
            s.set("extra", &format!("{flag}=0"));
            let env = environment(&s, &layer, true, "0");
            assert_eq!(get(&env, flag).as_deref(), Some("0"), "extra wins {flag}");
            s.set("extra", "");
            s.set(key, "off");
        }
        s.set("pressure_governor", "shadow");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_PRESSURE_GOVERNOR").as_deref(), Some("shadow"));
        s.set("extra", "CLANCY_PRESSURE_GOVERNOR=off");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_PRESSURE_GOVERNOR").as_deref(), Some("off"));
        s.set("extra", "");
        s.set("pressure_governor", "enforce");
        s.set("vram_governor_enforce", "on");
        assert!(pressure_holds_governor(&s));
        s.set("pressure_governor", "shadow");
        assert!(!pressure_holds_governor(&s));
        assert!(!submit_extra_wins(&s));
        s.set("extra", "CLANCY_SUBMIT_AHEAD=1");
        assert!(submit_extra_wins(&s), "extra on over cell off is named");
        s.set("submit_ahead", "on");
        assert!(!submit_extra_wins(&s));
        s.set("extra", "CLANCY_SUBMIT_AHEAD=0");
        assert!(submit_extra_wins(&s), "extra off over cell on is named");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn v421_cells_defaults_env_extra_stepdown_and_governor() {
        // V4.21: seven toggles + kept_mips picker off by
        // default in code; on writes exactly its flag;
        // extra keeps the last word; kept_mips steps down
        // only over the preset 2048 (named); the governor
        // shadow-over-enforce case is named, not silent.
        let d = scratch("v421");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        let cells = [
            ("tex_time_to_visible", "CLANCY_TEX_TTV"),
            ("heap_hold_vec_shadow", "CLANCY_HEAP_HOLD_VEC_SHADOW"),
            ("queue_ram_stats", "CLANCY_QUEUE_RAM_STATS"),
            ("fast_bcpack", "CLANCY_FAST_BCPACK"),
            ("async_saves", "CLANCY_ASYNC_SAVES"),
            ("pipeline_reuse_diag", "CLANCY_PIPELINE_REUSE_DIAG"),
            ("pipeline_cache_carry", "CLANCY_PIPELINE_CACHE_CARRY"),
        ];
        for (key, _) in cells {
            assert!(!s.on(key), "{key} must be off by default");
        }
        assert_eq!(s.get("kept_mips"), "off");
        let get = |e: &Vec<(String, String)>, k: &str| {
            e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        let env = environment(&s, &layer, true, "0");
        for (_, flag) in cells {
            assert_eq!(get(&env, flag), None, "{flag} leaked while off");
        }
        assert_eq!(get(&env, "CLANCY_KEPT_MIPS_MB"), None);
        for (key, flag) in cells {
            s.set(key, "on");
            let env = environment(&s, &layer, true, "0");
            assert_eq!(get(&env, flag).as_deref(), Some("1"), "{flag}");
            s.set("extra", &format!("{flag}=0"));
            let env = environment(&s, &layer, true, "0");
            assert_eq!(get(&env, flag).as_deref(), Some("0"), "extra wins {flag}");
            s.set("extra", "");
            s.set(key, "off");
        }
        s.set("kept_mips", "1536");
        s.set("extra", "CLANCY_KEPT_MIPS_MB=2048");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_KEPT_MIPS_MB").as_deref(), Some("1536"));
        assert!(!cell_overrides(&s).is_empty(), "step-down is named");
        s.set("extra", "CLANCY_KEPT_MIPS_MB=3072");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(
            get(&env, "CLANCY_KEPT_MIPS_MB").as_deref(),
            Some("3072"),
            "a user extra value is never stepped down"
        );
        s.set("kept_mips", "off");
        s.set("vram_governor_enforce", "on");
        s.set("extra", "CLANCY_VRAM_GOVERNOR=shadow");
        assert!(governor_shadow_wins(&s));
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_VRAM_GOVERNOR").as_deref(), Some("shadow"));
        s.set("extra", "");
        assert!(!governor_shadow_wins(&s));
        assert_eq!(prepare_eta_s(&[(0.0, 0, 100), (10.0, 50, 100)]), Some(10));
        assert_eq!(prepare_eta_s(&[(0.0, 0, 100), (10.0, 50, 200)]), None);
        assert_eq!(prepare_eta_s(&[(0.0, 50, 100), (10.0, 50, 100)]), None);
        assert_eq!(prepare_eta_s(&[]), None);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn v434_honesty_and_named_conflicts_match_the_environment() {
        let d = scratch("v434");
        let layer = layer_in(&d, false, false);
        let get = |e: &Vec<(String, String)>, k: &str| {
            e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        let mut s = Settings::default();
        // Even pacing: paused only under a native XeSS factor; the
        // banner predicate and the emitted variable always agree.
        s.set("even_pacing", "on");
        for (fg, neural, suite_fg, paused) in [
            ("xess 2x", "off", "off", true),
            ("fsr 2x", "off", "off", false),
            ("off", "off", "off", false),
            ("xess 2x", "on", "6x", false),
            ("xess 2x", "on", "3x", true),
        ] {
            s.set("frame_generation", fg);
            s.set("amd_neural", neural);
            s.set("amd_neural_fg", suite_fg);
            assert_eq!(even_pacing_paused(&s), paused, "{fg}/{suite_fg}");
            let e = environment(&s, &layer, true, "0");
            assert_eq!(
                get(&e, "CLANCY_EVEN_PACING").as_deref(),
                if paused { None } else { Some("1") },
                "{fg}/{suite_fg}"
            );
        }
        s.set("even_pacing", "off");
        s.set("frame_generation", "xess 2x");
        s.set("amd_neural", "off");
        s.set("amd_neural_fg", "off");
        assert!(!even_pacing_paused(&s));
        // Pipeline conflict: both on -> 4 is what runs, named.
        assert!(!pipeline_workers_conflict(&s));
        s.set("pipeline_inworld_1", "on");
        assert!(!pipeline_workers_conflict(&s));
        s.set("pipeline_inworld_4", "on");
        assert!(pipeline_workers_conflict(&s));
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_IN_WORLD_PIPELINE_WORKERS").as_deref(), Some("4"));
        // Zlib conflict: the store forces 32 over the picker.
        assert!(!zlib_cache_conflict(&s));
        s.set("ds_cache_gb", "64");
        assert!(!zlib_cache_conflict(&s));
        s.set("zlib_store", "on");
        assert!(zlib_cache_conflict(&s));
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_DSTORAGE_CACHE_GB").as_deref(), Some("32"));
        s.set("ds_cache_gb", "32");
        assert!(!zlib_cache_conflict(&s), "32 is what the store forces");
        s.set("ds_cache_gb", "off");
        assert!(!zlib_cache_conflict(&s));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn v419_gpt_cells_defaults_env_settings_extra_and_presets() {
        // V4.19 GPT six-front audit: seven cells off by
        // default in code; the six variable cells write
        // exactly their flag, extra keeps the last word;
        // high-material distance writes 1 (also under
        // ultra, which does not cover the key), off writes
        // nothing, turning off puts 1 back to 0.5 and
        // leaves a hand-set value; divergence names both
        // texture keys; managed() follows the switch; no
        // preset sets a switch or ships a flag.
        let d = scratch("v419");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        let toggles = [
            "texture_distance_high_mat", "ds_yield",
            "inflate_libdeflate", "ds_tex_prio", "landing_prio",
            "queue_why_stats", "cull_suspect_stats",
        ];
        for key in toggles {
            assert!(!s.on(key), "{key} must be off by default");
        }
        let env = environment(&s, &layer, true, "0");
        for flag in [
            "CLANCY_DS_YIELD", "CLANCY_INFLATE", "CLANCY_DS_TEX_PRIO",
            "CLANCY_LANDING_PRIO", "CLANCY_QUEUE_WHY_STATS",
            "CLANCY_CULL_SUSPECT_STATS",
        ] {
            assert!(!env.iter().any(|(n, _)| n == flag), "{flag} leaked while off");
        }
        let (file, _) = menu_choices(&s, Some(&layer));
        assert!(
            !file.iter().any(|(n, _)| *n == "texture_distance_high_mat"),
            "high_mat written while off"
        );
        assert!(!crate::options::managed(&s).contains(&"texture_distance_high_mat"));
        for key in toggles {
            s.set(key, "on");
        }
        let env = environment(&s, &layer, true, "0");
        let get = |e: &Vec<(String, String)>, k: &str| {
            e.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
        };
        for (flag, want) in [
            ("CLANCY_DS_YIELD", "1"),
            ("CLANCY_INFLATE", "libdeflate"),
            ("CLANCY_DS_TEX_PRIO", "1"),
            ("CLANCY_LANDING_PRIO", "1"),
            ("CLANCY_QUEUE_WHY_STATS", "1"),
            ("CLANCY_CULL_SUSPECT_STATS", "1"),
        ] {
            assert_eq!(get(&env, flag).as_deref(), Some(want), "{flag}");
        }
        let (file, _) = menu_choices(&s, Some(&layer));
        let values: Vec<&str> = file
            .iter()
            .filter(|(n, _)| *n == "texture_distance_high_mat")
            .map(|(_, v)| v.as_str())
            .collect();
        assert_eq!(values, ["1"], "high_mat on");
        assert!(crate::options::managed(&s).contains(&"texture_distance_high_mat"));
        // Ultra does not cover the key: the 1 still writes.
        s.set("quality_ultra", "on");
        let (file, _) = menu_choices(&s, Some(&layer));
        assert!(
            file.iter().any(|(n, v)| *n == "texture_distance_high_mat" && v == "1"),
            "high_mat suppressed under ultra"
        );
        s.set("quality_ultra", "off");
        // Extra keeps the last word on the variable cells.
        s.set("extra", "CLANCY_DS_YIELD=0;CLANCY_INFLATE=zlib");
        let env = environment(&s, &layer, true, "0");
        assert_eq!(get(&env, "CLANCY_DS_YIELD").as_deref(), Some("0"), "extra wins");
        assert_eq!(get(&env, "CLANCY_INFLATE").as_deref(), Some("zlib"), "extra wins");
        s.set("extra", "");
        // Divergence names the texture keys.
        let (file, _) = menu_choices(&s, Some(&layer));
        let div = settings_divergence_from(
            &file,
            "texture_distance_high_mat = 0.5\ntexture_upgrades_a_frame = 10\n",
        );
        assert!(div.iter().any(|l| l.contains("high-detail material")), "{div:?}");
        assert!(div.iter().any(|l| l.contains("texture upgrades")), "{div:?}");
        // Turning high_mat off: 1 back to 0.5, hand-set stays.
        let game = d.join("game");
        std::fs::create_dir_all(&game).unwrap();
        std::fs::write(game.join("MicrosoftGame.config"), "<TitleId>7952987A</TitleId>").unwrap();
        let data = d.join("data").join("7952987A");
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(
            data.join("settings.ini"),
            "texture_distance_high_mat = 1\r\ntexture_distance_all = 2\r\n",
        )
        .unwrap();
        texture_distance_high_mat_off(&layer, game.to_str().unwrap()).unwrap();
        let now = std::fs::read_to_string(data.join("settings.ini")).unwrap();
        assert!(now.contains("texture_distance_high_mat = 0.5"), "{now}");
        assert!(now.contains("texture_distance_all = 2"), "outside the switch: {now}");
        std::fs::write(data.join("settings.ini"), "texture_distance_high_mat = 0.375\n").unwrap();
        texture_distance_high_mat_off(&layer, game.to_str().unwrap()).unwrap();
        let now = std::fs::read_to_string(data.join("settings.ini")).unwrap();
        assert!(now.contains("0.375"), "hand-set value stays: {now}");
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert!(!toggles.contains(key), "{} sets a V4.19 cell", preset.id);
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            for flag in [
                "CLANCY_DS_YIELD", "CLANCY_INFLATE", "CLANCY_DS_TEX_PRIO",
                "CLANCY_LANDING_PRIO", "CLANCY_QUEUE_WHY_STATS",
                "CLANCY_CULL_SUSPECT_STATS",
            ] {
                assert!(!preset.extra.contains(flag), "{} ships {flag}", preset.id);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn exact413_cells_off_by_default_scan_composes_denoiser_warns() {
        // V4.13: six exact cells + SCAN/LICM toggles. Off by
        // default; on, exactly their flags; extra wins on the
        // exact cells and composes on the shader mask; no
        // preset sets a switch or ships a flag (the mask in
        // preset extra is the composition base, by design).
        let d = scratch("exact413");
        let layer = layer_in(&d, false, false);
        let keys = [
            "heap_resolve_no_clone", "heap_checksum_once", "wide_left_atomic",
            "card_compare_tree", "card_fetch_one_barrier", "card_state_hoist",
            "shader_opt_scan", "shader_licm_probe",
        ];
        let flags = [
            "CLANCY_HEAP_RESOLVE_NO_CLONE", "CLANCY_HEAP_CHECKSUM_ONCE",
            "CLANCY_WIDE_LEFT_ATOMIC", "CLANCY_CARD_COMPARE_TREE",
            "CLANCY_CARD_FETCH_ONE_BARRIER", "CLANCY_CARD_STATE_HOIST",
            "CLANCY_HEAP_KERNEL_COUNTERS",
        ];
        let mut s = Settings::default();
        for key in keys {
            assert!(!s.on(key), "{key} must be off by default");
        }
        let env = environment(&s, &layer, true, "0");
        for flag in flags {
            assert!(!env.iter().any(|(n, _)| n == flag), "{flag} leaked while off");
        }
        assert!(!env.iter().any(|(n, _)| n == "CLANCY_SHADER_OPT"), "mask leaked while off");
        for key in keys {
            s.set(key, "on");
        }
        s.set("diag_counters", "on");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        for flag in flags {
            assert_eq!(get(flag), Some("1"), "{flag}");
        }
        // No extra: preset base 31999 + SCAN + LICM.
        assert_eq!(get("CLANCY_SHADER_OPT"), Some("130303"));
        // Extra 31999 (Diego's) composes, never annuls.
        s.set("shader_licm_probe", "off");
        s.set("extra", "CLANCY_SHADER_OPT=31999;CLANCY_WIDE_LEFT_ATOMIC=0");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_SHADER_OPT"), Some("64767"), "SCAN composes over extra");
        assert_eq!(get("CLANCY_WIDE_LEFT_ATOMIC"), Some("0"), "extra wins");
        assert!(cell_overrides(&s).iter().any(|(n, was, now)| {
            n == "CLANCY_SHADER_OPT" && was == "31999" && now == "64767"
        }), "composition is named");
        assert!(!extra_overrides(&s, &layer).iter().any(|(n, _, _)| n == "CLANCY_SHADER_OPT"));
        // Toggle off: extra keeps the whole word.
        s.set("shader_opt_scan", "off");
        s.set("extra", "CLANCY_SHADER_OPT=64767");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_SHADER_OPT"), Some("64767"));
        // Pure mask composition, hex and junk included.
        assert_eq!(shader_opt_mask(Some("31999"), true, false), 64767);
        assert_eq!(shader_opt_mask(Some("64767"), false, false), 64767);
        assert_eq!(shader_opt_mask(None, true, false), 64767);
        assert_eq!(shader_opt_mask(None, true, true), 130303);
        assert_eq!(shader_opt_mask(Some("0x7cff"), true, false), 31999 | 32768);
        assert_eq!(shader_opt_mask(Some("junk"), true, false), 10495 | 32768);
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert!(!keys.contains(key), "{} sets a V4.13 cell", preset.id);
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            for flag in flags {
                assert!(!preset.extra.contains(flag), "{} ships {flag}", preset.id);
            }
        }
        // Denoiser warning: off without RR warns, RR or on
        // does not, extra overrides settings.ini.
        assert!(denoiser_off_without_rr("fsr quality", "title_denoisers = off\n", ""));
        assert!(denoiser_off_without_rr("fsr quality", "", "CLANCY_TITLE_DENOISERS=off"));
        assert!(!denoiser_off_without_rr("fsr quality", "title_denoisers = on\n", ""));
        assert!(!denoiser_off_without_rr("fsr quality", "", ""));
        assert!(!denoiser_off_without_rr(
            "dlss quality",
            "title_denoisers = off\ndlss_rr = on\n",
            ""
        ));
        assert!(denoiser_off_without_rr(
            "fsr quality",
            "title_denoisers = off\ndlss_rr = on\n",
            ""
        ));
        assert!(!denoiser_off_without_rr(
            "fsr quality",
            "title_denoisers = off\n",
            "CLANCY_TITLE_DENOISERS=on"
        ));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn ryzen_cells_are_off_by_default_and_preset_win_is_visible() {
        // V4.08: stepped choices + toggles, all off by default;
        // off writes nothing. On: exactly the engine flags.
        // ryzen_ds/ryzen_early win over the preset's shipped
        // extra value only, visibly; a different manual extra
        // value still has the last word. No preset sets a cell
        // switch, and no engine preset ships the non-preset
        // cell flags.
        let d = scratch("ryzen-cells");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        for key in ["ryzen_thin", "ryzen_ds", "ryzen_early"] {
            assert_eq!(s.get(key), "off", "{key} must default off");
        }
        for key in [
            "thin_priority_demand", "cores_reserve1", "pipeline_inworld_1",
            "recording_6", "paging_heartbeat_stats", "kept_trim_outside", "hosted_retry",
        ] {
            assert!(!s.on(key), "{key} must be off by default");
        }
        let flags = [
            "CLANCY_THIN_THREADS", "CLANCY_THIN_PRIORITY", "CLANCY_DSTORAGE_WORKERS",
            "CLANCY_EARLY_THREADS", "CLANCY_CORES", "CLANCY_IN_WORLD_PIPELINE_WORKERS",
            "CLANCY_SUBRENDER_WORKERS", "CLANCY_PAGING_HEARTBEAT",
            "CLANCY_KEPT_TRIM_OUTSIDE", "CLANCY_HOSTED_RETRY",
        ];
        let env = environment(&s, &layer, true, "0");
        for flag in flags {
            assert!(!env.iter().any(|(n, _)| n == flag), "{flag} leaked while off");
        }
        s.set("ryzen_thin", "4");
        s.set("thin_priority_demand", "on");
        s.set("ryzen_ds", "4");
        s.set("ryzen_early", "2");
        s.set("cores_reserve1", "on");
        s.set("pipeline_inworld_1", "on");
        s.set("recording_6", "on");
        s.set("paging_heartbeat_stats", "on");
        s.set("kept_trim_outside", "on");
        s.set("hosted_retry", "on");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_THIN_THREADS"), Some("4"));
        assert_eq!(get("CLANCY_THIN_PRIORITY"), Some("demand"));
        assert_eq!(get("CLANCY_DSTORAGE_WORKERS"), Some("4"));
        assert_eq!(get("CLANCY_EARLY_THREADS"), Some("2"));
        assert_eq!(get("CLANCY_CORES"), Some("reserve1"));
        assert_eq!(get("CLANCY_IN_WORLD_PIPELINE_WORKERS"), Some("1"));
        assert_eq!(get("CLANCY_SUBRENDER_WORKERS"), Some("6"));
        assert_eq!(get("CLANCY_PAGING_HEARTBEAT"), Some("1"));
        assert_eq!(get("CLANCY_KEPT_TRIM_OUTSIDE"), Some("1"));
        assert_eq!(get("CLANCY_HOSTED_RETRY"), Some("1"));
        // Preset extra values (6 / 4): the cell wins, visibly,
        // and extra_overrides does not claim the opposite.
        s.set("extra", "CLANCY_DSTORAGE_WORKERS=6;CLANCY_EARLY_THREADS=4");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_DSTORAGE_WORKERS"), Some("4"));
        assert_eq!(get("CLANCY_EARLY_THREADS"), Some("2"));
        let cells = cell_overrides(&s);
        assert!(cells.iter().any(|(n, was, now)| n == "CLANCY_DSTORAGE_WORKERS" && was == "6" && now == "4"));
        assert!(cells.iter().any(|(n, was, now)| n == "CLANCY_EARLY_THREADS" && was == "4" && now == "2"));
        assert!(!extra_overrides(&s, &layer).iter().any(|(n, _, _)| {
            n == "CLANCY_DSTORAGE_WORKERS" || n == "CLANCY_EARLY_THREADS"
        }));
        // A different manual value keeps the last word.
        s.set("extra", "CLANCY_DSTORAGE_WORKERS=5;CLANCY_EARLY_THREADS=3;CLANCY_THIN_THREADS=8");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_DSTORAGE_WORKERS"), Some("5"));
        assert_eq!(get("CLANCY_EARLY_THREADS"), Some("3"));
        assert_eq!(get("CLANCY_THIN_THREADS"), Some("8"));
        assert!(cell_overrides(&s).is_empty());
        // V4.31: the pickers reach Bogdy's counts -- DS up to
        // 12 workers, thin translators fixed at 6. The DS cell
        // at 12 still wins only over the preset's shipped 6,
        // visibly; a manual extra value keeps the last word.
        s.set("ryzen_ds", "12");
        s.set("ryzen_thin", "6");
        s.set("extra", "CLANCY_DSTORAGE_WORKERS=6");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_DSTORAGE_WORKERS"), Some("12"));
        assert_eq!(get("CLANCY_THIN_THREADS"), Some("6"));
        assert!(cell_overrides(&s).iter().any(|(n, was, now)| {
            n == "CLANCY_DSTORAGE_WORKERS" && was == "6" && now == "12"
        }));
        s.set("extra", "CLANCY_DSTORAGE_WORKERS=5");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_DSTORAGE_WORKERS"), Some("5"), "manual extra wins over 12");
        // Pure decision.
        assert!(preset_cell_wins("4", Some("6"), "6"));
        assert!(preset_cell_wins("4", None, "6"));
        assert!(!preset_cell_wins("4", Some("5"), "6"));
        assert!(!preset_cell_wins("off", Some("6"), "6"));
        // Image cards never set a cell switch, except V4.33:
        // Performance sets exactly the reader cells 4/4 (the
        // whole effective combo); engine presets ship only
        // the two preset values the cells may step down.
        let keys = [
            "ryzen_thin", "thin_priority_demand", "ryzen_ds", "ryzen_early",
            "cores_reserve1", "pipeline_inworld_1", "recording_6",
            "paging_heartbeat_stats", "kept_trim_outside", "hosted_retry",
        ];
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, value) in preset.settings {
                if preset.id == "performance" && ["ryzen_ds", "ryzen_thin"].contains(key) {
                    assert_eq!(*value, "4");
                    continue;
                }
                assert!(!keys.contains(key), "{} sets cell {key}", preset.id);
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            for flag in flags {
                if flag == "CLANCY_DSTORAGE_WORKERS" || flag == "CLANCY_EARLY_THREADS" {
                    continue;
                }
                assert!(!preset.extra.contains(flag), "{} ships {flag}", preset.id);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn descriptor_cells_are_off_by_default_and_extra_still_wins() {
        // V4.09: dynamic chunk + async compute toggles and the
        // three shadow counters, all off by default; off
        // writes nothing, on writes exactly the engine flags,
        // extra keeps the last word, no preset sets a switch
        // or ships a flag. K1 emission is its own cell and is
        // not set by any of these.
        let d = scratch("descriptor-cells");
        let layer = layer_in(&d, false, false);
        let keys = ["dynamic_chunk", "async_compute", "remake_stats", "copy_flush_stats", "root_stats"];
        let flags = [
            "CLANCY_DYNAMIC_CHUNK", "CLANCY_ASYNC_COMPUTE", "CLANCY_REMAKE_STATS",
            "CLANCY_COPY_FLUSH_STATS", "CLANCY_ROOT_STATS",
        ];
        let mut s = Settings::default();
        for key in keys {
            assert!(!s.on(key), "{key} must be off by default");
        }
        let env = environment(&s, &layer, true, "0");
        for flag in flags {
            assert!(!env.iter().any(|(n, _)| n == flag), "{flag} leaked while off");
        }
        for key in keys {
            s.set(key, "on");
        }
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_DYNAMIC_CHUNK"), Some("1024"));
        assert_eq!(get("CLANCY_ASYNC_COMPUTE"), Some("1"));
        assert_eq!(get("CLANCY_REMAKE_STATS"), Some("1"));
        assert_eq!(get("CLANCY_COPY_FLUSH_STATS"), Some("1"));
        assert_eq!(get("CLANCY_ROOT_STATS"), Some("1"));
        assert_eq!(get("CLANCY_HEAP_KERNEL_EMIT"), None);
        assert_eq!(get("CLANCY_COPY_ENHANCED_BARRIER"), None);
        s.set("extra", "CLANCY_DYNAMIC_CHUNK=256;CLANCY_ASYNC_COMPUTE=0");
        let env = environment(&s, &layer, true, "0");
        let get = |k: &str| env.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_DYNAMIC_CHUNK"), Some("256"));
        assert_eq!(get("CLANCY_ASYNC_COMPUTE"), Some("0"));
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert!(!keys.contains(key), "{} sets cell {key}", preset.id);
            }
        }
        for preset in crate::profiles::ENGINE_PRESETS {
            for flag in flags {
                assert!(!preset.extra.contains(flag), "{} ships {flag}", preset.id);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_stale_streamline_in_the_menu_file_is_put_back_on_amd() {
        let d = scratch("fg-stale");
        let layer = layer_in(&d, false, false);
        let mut s = Settings::default();
        s.set("fg_backend", "streamline");
        // The warning the Quality page shows (no NVIDIA here in the
        // test's terms: asked streamline, effective ngx).
        assert!(fg_backend_streamline_off(&s, false, true));
        assert!(!fg_backend_streamline_off(&s, true, true));
        // First write, then the file is hand-edited to streamline while
        // the launcher's record already says ngx: the next write must
        // force ngx back instead of leaving the impossible value.
        s.set("fg_backend", "ngx");
        write_title_inis(&s, &layer, "7952987A").unwrap();
        let menu_ini = d.join("data").join("7952987A").join("menu_style.ini");
        let text = std::fs::read_to_string(&menu_ini).unwrap();
        assert!(text.contains("fg_backend = ngx"), "{text}");
        std::fs::write(&menu_ini, text.replace("fg_backend = ngx", "fg_backend = streamline")).unwrap();
        write_title_inis(&s, &layer, "7952987A").unwrap();
        let text = std::fs::read_to_string(&menu_ini).unwrap();
        assert!(text.contains("fg_backend = ngx"), "stale streamline survived: {text}");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn an_option_rides_a_profile_into_the_environment() {
        // The whole chain, one option of each kind: a page switch
        // (priority), an extra flag and the minidump opt-in's neighbour
        // (check_updates must NOT ride). Save, change everything, apply,
        // and the environment PLAY builds must show the profile's.
        let d = scratch("option-profile-env");
        let ini = d.join("launcher.ini");
        let mut s = Settings::default();
        s.set("priority", "on");
        s.set("audio_lock", "off");
        s.set("extra", "CLANCY_POOL_NATIVE=1;CLANCY_KEPT_MIPS_MB=2048");
        s.set("check_updates", "off");
        crate::profiles::save(&ini, &s, "CHAIN").unwrap();
        let mut now = Settings::default();
        crate::profiles::apply(&ini, &mut now, "CHAIN", "20261216-200000").unwrap();
        assert_eq!(now.get("profile"), "CHAIN");
        assert_eq!(now.get("check_updates"), "on", "a launcher choice rode the profile");
        let e = environment(&now, &layer_in(&d, false, false), true, "20261216-200000");
        let get = |k: &str| e.iter().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(get("CLANCY_PRIORITY"), Some("above_normal"));
        assert_eq!(get("CLANCY_AUDIO_LOCK"), Some("0"));
        assert_eq!(get("CLANCY_KEPT_MIPS_MB"), Some("2048"));
        // The minidump opt-in: absent off, present on, and extra can
        // still override it (the diff list would say so).
        assert_eq!(get("CLANCY_CRASH_MINIDUMP"), None);
        now.set("crash_minidump", "on");
        assert_eq!(now.get("profile"), "CHAIN", "a non-profile key cleared the chip");
        let e = environment(&now, &layer_in(&d, false, false), true, "20261216-200000");
        assert!(e.iter().any(|(n, v)| n == "CLANCY_CRASH_MINIDUMP" && v == "1"));
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn amd_tab_antilag2_and_neural_env_extra_wins_no_preset() {
        // V4.26: antilag2 written on/off always (one truth with F10);
        // amd_neural on + multiplier emits CLANCY_AMD_NEURAL and
        // CLANCY_XESS_FG, extra keeps the last word, off emits neither,
        // and no preset (engine or image) turns any of them on.
        let mut s = Settings::default();
        let (file, _) = menu_choices(&s, None);
        assert_eq!(
            file.iter().filter(|(n, _)| *n == "antilag2").map(|(_, v)| v.as_str()).collect::<Vec<_>>(),
            ["off"]
        );
        s.set("antilag2", "on");
        let (file, _) = menu_choices(&s, None);
        assert_eq!(
            file.iter().filter(|(n, _)| *n == "antilag2").map(|(_, v)| v.as_str()).collect::<Vec<_>>(),
            ["on"]
        );
        assert!(crate::options::managed(&s).contains(&"antilag2"));
        let d = scratch("amd-tab");
        let layer = layer_in(&d, false, false);
        let get = |e: &[(String, String)], name: &str| {
            e.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone())
        };
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_AMD_NEURAL"), None);
        s.set("amd_neural", "on");
        s.set("amd_neural_fg", "4x");
        // V4.27: sem proxy staged, nenhum multiplicador silencioso.
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_AMD_NEURAL"), None, "staging recusado: sem env");
        assert_eq!(get(&e, "CLANCY_XESS_FG"), None);
        // Proxy staged (manifesto + winmm): multiplicador + uncapped.
        std::fs::create_dir_all(&layer.bin).unwrap(); std::fs::write(layer.bin.join("winmm.dll"), b"proxy").unwrap();
        std::fs::write(
            layer.bin.join(crate::amdneural::MANIFEST),
            format!("file = {} 5 winmm.dll\r\n", "A".repeat(64)),
        )
        .unwrap();
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_AMD_NEURAL").as_deref(), Some("1"));
        assert_eq!(get(&e, "CLANCY_XESS_FG").as_deref(), Some("4"));
        assert_eq!(get(&e, "CLANCY_XESS_FG_UNCAPPED").as_deref(), Some("1"));
        assert_eq!(get(&e, "CLANCY_NR_SHOWN").as_deref(), Some("MOCHI X4"));
        s.set("amd_neural_fg", "6x");
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_XESS_FG").as_deref(), Some("6"));
        s.set("amd_neural_fg", "2x");
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_XESS_FG").as_deref(), Some("2"));
        assert_eq!(get(&e, "CLANCY_XESS_FG_UNCAPPED"), None, "2x nao precisa uncapped");
        s.set("extra", "CLANCY_XESS_FG=2;CLANCY_AMD_NEURAL=0");
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_XESS_FG").as_deref(), Some("2"), "extra wins");
        assert_eq!(get(&e, "CLANCY_AMD_NEURAL").as_deref(), Some("0"), "extra wins");
        s.set("extra", "");
        s.set("amd_neural_fg", "off");
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_AMD_NEURAL").as_deref(), Some("1"));
        assert_eq!(get(&e, "CLANCY_XESS_FG"), None, "multiplier off: base choice stands");
        // Sincronia FG: o picker da suite vence o principal.
        s.set("frame_generation", "xess 2x");
        s.set("amd_neural_fg", "fsr2x");
        assert_eq!(effective_frame_generation(&s), "fsr 2x");
        s.set("upscaler", "fsr quality");
        std::fs::create_dir_all(layer.bin.join("fsr")).unwrap();
        std::fs::write(layer.bin.join("fsr").join("amd_fidelityfx_loader_dx12.dll"), b"x").unwrap();
        let (file, _) = menu_choices(&s, Some(&layer));
        assert!(file.contains(&("frame_generator", "fsr".into())), "{file:?}");
        s.set("amd_neural_fg", "off");
        assert_eq!(effective_frame_generation(&s), "xess 2x");
        // Pacing FSR: amd liga o proxy, own desliga, auto segue o switch.
        s.set("frame_generation", "fsr 2x");
        s.set("amd_neural", "off");
        s.set("fsr_fg_pacing", "amd");
        assert!(fsr_fg_proxy_effective(&s));
        s.set("fsr_fg_pacing", "own");
        s.set("fsr_fg_proxy", "on");
        assert!(!fsr_fg_proxy_effective(&s));
        s.set("fsr_fg_pacing", "auto");
        assert!(fsr_fg_proxy_effective(&s));
        // Even pacing pausa sob XeSS, vale sem ele.
        s.set("even_pacing", "on");
        s.set("frame_generation", "xess 2x");
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_EVEN_PACING"), None, "XeSS paces itself");
        s.set("frame_generation", "fsr 2x");
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_EVEN_PACING").as_deref(), Some("1"));
        // Detalhe: default nao escreve; escolhido escreve a chave real
        // e some do F10 enquanto vale.
        let (file, _) = menu_choices(&s, None);
        assert!(!file.iter().any(|(k, _)| *k == "object_detail_distance"));
        s.set("detail_lod", "1.5");
        s.set("detail_post", "off");
        let (file, _) = menu_choices(&s, None);
        assert!(file.contains(&("object_detail_distance", "1.5".into())), "{file:?}");
        for key in DETAIL_POST_KEYS {
            assert!(file.contains(&(key, "off".into())), "{key} in {file:?}");
        }
        let managed = crate::options::managed(&s);
        assert!(managed.contains(&"object_detail_distance"));
        assert!(managed.contains(&"motion_blur"));
        for preset in crate::profiles::ENGINE_PRESETS {
            for flag in ["CLANCY_AMD_NEURAL", "CLANCY_XESS_FG", "CLANCY_ANTILAG2", "CLANCY_FRAME_WARP"] {
                assert!(!preset.extra.contains(flag), "{} sets {flag}", preset.id);
            }
        }
        let _ = std::fs::remove_dir_all(&d);
        for preset in crate::profiles::IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert!(
                    !["antilag2", "amd_neural", "amd_neural_fg", "amd_neural_preset",
                      "amd_neural_runtime", "amd_neural_passes", "amd_neural_scale",
                      "fsr_fg_pacing", "detail_lod", "detail_post",
                      "frame_warp", "frame_warp_with_fg", "frame_warp_edge",
                      "frame_warp_smoothing", "frame_warp_pad_dps", "frame_warp_overscan",
                      "frame_warp_strength", "frame_warp_max_deg", "frame_warp_fov",
                      "amd_neural_dynamic_mfg", "amd_neural_mfg_target"].contains(key),
                    "{} sets {key}",
                    preset.id
                );
            }
        }
    }

    #[test]
    fn frame_warp_file_env_managed_and_dynamic_mfg_config() {
        let mut s = Settings::default();
        let (file, _) = menu_choices(&s, None);
        for (key, want) in [
            ("frame_warp", "off"),
            ("frame_warp_with_fg", "off"),
            ("frame_warp_edge", "inpaint"),
            ("frame_warp_smoothing", "35"),
            ("frame_warp_pad_dps", "200"),
            ("frame_warp_overscan", "4"),
            ("frame_warp_strength", "100"),
            ("frame_warp_max_deg", "6"),
            ("frame_warp_fov", "70"),
        ] {
            assert_eq!(
                file.iter().filter(|(n, _)| *n == key).map(|(_, v)| v.as_str()).collect::<Vec<_>>(),
                [want],
                "{key} written once at Play"
            );
            assert!(crate::options::managed(&s).contains(&key), "{key} hidden from GAME OPTIONS");
        }
        let d = scratch("frame-warp");
        let layer = layer_in(&d, false, false);
        let get = |e: &[(String, String)], name: &str| {
            e.iter().find(|(n, _)| n == name).map(|(_, v)| v.clone())
        };
        // Off: no seed variables at all.
        let e = environment(&s, &layer, true, "0");
        for name in [
            "CLANCY_FRAME_WARP", "CLANCY_FRAME_WARP_WITH_FG", "CLANCY_FRAME_WARP_EDGE",
            "CLANCY_FRAME_WARP_SMOOTH", "CLANCY_FRAME_WARP_PAD_DPS",
            "CLANCY_FRAME_WARP_OVERSCAN", "CLANCY_FRAME_WARP_STRENGTH",
            "CLANCY_FRAME_WARP_MAX_DEG", "CLANCY_FRAME_WARP_FOV",
        ] {
            assert_eq!(get(&e, name), None, "{name} while off");
        }
        // On: the contract seed; with_fg only when its switch is on.
        s.set("frame_warp", "on");
        s.set("frame_warp_edge", "mirror");
        s.set("frame_warp_smoothing", "50");
        s.set("frame_warp_pad_dps", "off");
        s.set("frame_warp_overscan", "6");
        s.set("frame_warp_strength", "90");
        s.set("frame_warp_max_deg", "10");
        s.set("frame_warp_fov", "75");
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_FRAME_WARP").as_deref(), Some("1"));
        assert_eq!(get(&e, "CLANCY_FRAME_WARP_WITH_FG"), None);
        assert_eq!(get(&e, "CLANCY_FRAME_WARP_EDGE").as_deref(), Some("mirror"));
        assert_eq!(get(&e, "CLANCY_FRAME_WARP_SMOOTH").as_deref(), Some("50"));
        assert_eq!(get(&e, "CLANCY_FRAME_WARP_PAD_DPS").as_deref(), Some("off"));
        assert_eq!(get(&e, "CLANCY_FRAME_WARP_OVERSCAN").as_deref(), Some("6"));
        assert_eq!(get(&e, "CLANCY_FRAME_WARP_STRENGTH").as_deref(), Some("90"));
        assert_eq!(get(&e, "CLANCY_FRAME_WARP_MAX_DEG").as_deref(), Some("10"));
        assert_eq!(get(&e, "CLANCY_FRAME_WARP_FOV").as_deref(), Some("75"));
        s.set("frame_warp_with_fg", "on");
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_FRAME_WARP_WITH_FG").as_deref(), Some("1"));
        // Extra keeps the last word over the seed.
        s.set("extra", "CLANCY_FRAME_WARP=0;CLANCY_FRAME_WARP_FOV=60");
        let e = environment(&s, &layer, true, "0");
        assert_eq!(get(&e, "CLANCY_FRAME_WARP").as_deref(), Some("0"), "extra wins");
        assert_eq!(get(&e, "CLANCY_FRAME_WARP_FOV").as_deref(), Some("60"), "extra wins");
        // Dynamic MFG reaches the neural config the Play reconciles.
        assert!(!neural_config(&s).dynamic_mfg);
        assert_eq!(neural_config(&s).mfg_target, "auto");
        s.set("amd_neural_dynamic_mfg", "on");
        s.set("amd_neural_mfg_target", "165");
        assert!(neural_config(&s).dynamic_mfg);
        assert_eq!(neural_config(&s).mfg_target, "165");
        let _ = std::fs::remove_dir_all(&d);
    }

}
