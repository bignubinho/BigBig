//! Configuration profiles: named sets of the launcher's page choices (and
//! `extra`, where the BIGBIG flags live), kept as `profiles\<name>.ini`
//! beside `launcher.ini`, in the same `key = value` format.
//!
//! A profile holds only [`crate::settings::PROFILE_KEYS`]: never the game
//! or cache folder, the launcher language, hidden markers or a typed store
//! id, so applying one cannot move the install or leak a path into a file
//! meant to be shared. Applying backs the current `launcher.ini` up first
//! (`launcher.ini.bak-perfil-<stamp>`, the deploy scripts' pattern) and
//! takes effect at the next game start; the UI refuses it while the game
//! runs. The active profile's name is the `profile` key of `launcher.ini`.

use std::path::{Path, PathBuf};

use crate::settings::{PROFILE_KEYS, Settings};

/// The longest profile name (a file name, typed by the player).
const MAX_NAME: usize = 40;

/// Whether `name` can be a profile's file name: no separator or Windows
/// reserved character/name, no leading/trailing dot or space, bounded.
/// The name is the player's text; it never goes through i18n.
pub fn valid_name(name: &str) -> bool {
    let name = name.trim();
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return false;
    }
    if name.starts_with('.') || name.ends_with('.') || name.ends_with(' ') {
        return false;
    }
    if name.chars().any(|c| c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')) {
        return false;
    }
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    !matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        && !(stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem[3..].chars().all(|c| c.is_ascii_digit()))
}

/// Built-in V3 engine presets that tune runtime/streaming flags without ever
/// lowering graphics quality (`texture_detail`, `upscaler`, `resolution`,
/// saves and folders stay untouched).
pub struct EnginePreset {
    pub id: &'static str,
    pub label_key: &'static str,
    pub note_key: &'static str,
    pub needs_prepare: bool,
    pub priority: &'static str,
    pub texture_upgrades: &'static str,
    pub extra: &'static str,
}

/// Marker stored in `Settings` `profile` when one of [`ENGINE_PRESETS`] is applied.
pub const PRESET_PREFIX: &str = "@preset:";

pub const ENGINE_PRESETS: &[EnginePreset] = &[
    EnginePreset {
        id: "default",
        label_key: "preset_default",
        note_key: "preset_default_note",
        needs_prepare: false,
        priority: "on",
        texture_upgrades: "20",
        extra: "",
    },
    EnginePreset {
        id: "streaming16",
        label_key: "preset_streaming",
        note_key: "preset_streaming_note",
        needs_prepare: false,
        priority: "on",
        texture_upgrades: "40",
        extra: "CLANCY_KEPT_MIPS_MB=2048;CLANCY_FAST_BCPACK=1;CLANCY_EARLY_AT_CREATION=1;CLANCY_EARLY_THREADS=4;CLANCY_DETILE_TILE8=1;CLANCY_DETILE_WIDE=1;CLANCY_MIPS_PARTITION=1;CLANCY_DSTORAGE_PRIORITY=normal;CLANCY_MIP_BIAS=auto-soft;CLANCY_KEPT_LRU2=1",
    },
    EnginePreset {
        id: "turbo_rdna4",
        label_key: "preset_turbo",
        note_key: "preset_turbo_note",
        needs_prepare: true,
        priority: "on",
        texture_upgrades: "40",
        extra: "CLANCY_POOL_ZEROS=0;CLANCY_KEPT_MIPS_MB=2048;CLANCY_FAST_BCPACK=1;CLANCY_EARLY_AT_CREATION=1;CLANCY_EARLY_THREADS=4;CLANCY_DETILE_TILE8=1;CLANCY_DETILE_WIDE=1;CLANCY_MIPS_PARTITION=1;CLANCY_DSTORAGE_PRIORITY=normal;CLANCY_MIP_BIAS=auto-soft;CLANCY_KEPT_LRU2=1;CLANCY_OPT_MADE_READY=1;CLANCY_OPT_SUBMIT_COALESCE=1;CLANCY_SUBMIT_AHEAD=1;CLANCY_ALLOCATOR=mimalloc;CLANCY_HOST_FLOAT=1;CLANCY_FAST_FP=graphics;CLANCY_SHADER_OPT=31999",
    },
];

pub fn find_preset(id: &str) -> Option<&'static EnginePreset> {
    ENGINE_PRESETS.iter().find(|p| p.id == id)
}

/// The `profiles` folder beside `launcher.ini`.
pub fn dir(ini: &Path) -> PathBuf {
    ini.parent().map_or_else(|| PathBuf::from("profiles"), |p| p.join("profiles"))
}

fn path_for(ini: &Path, name: &str) -> Option<PathBuf> {
    valid_name(name).then(|| dir(ini).join(format!("{}.ini", name.trim())))
}

/// The profiles saved beside `launcher.ini`, by name.
pub fn list(ini: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir(ini))
        .map(|entries| {
            entries
                .flatten()
                .filter_map(|e| {
                    let path = e.path();
                    let stem = path.file_stem()?.to_str()?.to_owned();
                    (path.is_file() && path.extension().is_some_and(|x| x.eq_ignore_ascii_case("ini")) && valid_name(&stem)).then_some(stem)
                })
                .collect()
        })
        .unwrap_or_default();
    names.sort_by_key(|n| n.to_lowercase());
    names
}

fn bad_name(name: &str) -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, format!("invalid profile name: {name:?}"))
}

/// Writes `settings`' profile keys as profile `name` (atomically, beside
/// and renamed over, as `Settings::save` does).
pub fn save(ini: &Path, settings: &Settings, name: &str) -> std::io::Result<()> {
    let path = path_for(ini, name).ok_or_else(|| bad_name(name))?;
    std::fs::create_dir_all(dir(ini))?;
    let mut text = String::from("; BIGBIG launcher profile (the page choices and extra; no folders)\r\n");
    for key in PROFILE_KEYS {
        text.push_str(key);
        text.push_str(" = ");
        text.push_str(settings.get(key));
        text.push_str("\r\n");
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(".tmp");
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, &path)
}

fn backup_ini(ini: &Path, stamp: &str) -> std::io::Result<PathBuf> {
    let mut backup = ini.as_os_str().to_owned();
    backup.push(format!(".bak-perfil-{stamp}"));
    let mut backup = PathBuf::from(backup);
    let mut n = 2;
    while backup.exists() {
        let mut next = ini.as_os_str().to_owned();
        next.push(format!(".bak-perfil-{stamp}-{n}"));
        backup = PathBuf::from(next);
        n += 1;
    }
    if ini.is_file() {
        std::fs::copy(ini, &backup)?;
    }
    Ok(backup)
}

/// Applies built-in engine preset `preset_id` over `settings` after backing up
/// `launcher.ini`. Only runtime tuning keys (`priority`, `texture_upgrades`,
/// `extra`, `profile`) change; visual quality (`texture_detail`), folders,
/// language and saves remain untouched.
pub fn apply_preset(
    ini: &Path,
    settings: &mut Settings,
    preset_id: &str,
    stamp: &str,
) -> std::io::Result<(PathBuf, &'static EnginePreset)> {
    let preset = find_preset(preset_id).ok_or_else(|| bad_name(preset_id))?;
    let backup = backup_ini(ini, stamp)?;
    let mut next = settings.clone();
    next.set("priority", preset.priority);
    next.set("texture_upgrades", preset.texture_upgrades);
    next.set("extra", preset.extra);
    next.set("profile", &format!("{PRESET_PREFIX}{}", preset.id));
    next.save(ini)?;
    *settings = next;
    Ok((backup, preset))
}

/// Applies profile `name` over `settings`: the current `launcher.ini` is
/// copied to `launcher.ini.bak-perfil-<stamp>` first (its path returned),
/// only the profile keys change, `profile` names the active one, and the
/// result is saved. A profile of an older version reads as `Settings`
/// always reads: a missing key takes its default, an unknown one drops.
pub fn apply(ini: &Path, settings: &mut Settings, name: &str, stamp: &str) -> std::io::Result<PathBuf> {
    let path = path_for(ini, name).ok_or_else(|| bad_name(name))?;
    let profile = Settings::load(&path);
    if !path.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("no profile {name:?}")));
    }
    let backup = backup_ini(ini, stamp)?;
    let mut next = settings.clone();
    for key in PROFILE_KEYS {
        next.set(key, profile.get(key));
    }
    next.set("profile", name.trim());
    next.save(ini)?;
    *settings = next;
    Ok(backup)
}

/// Deletes profile `name`; the active marker is cleared when it named it
/// (the caller persists `settings`, as every choice change is persisted).
/// True when the marker was cleared.
pub fn delete(ini: &Path, settings: &mut Settings, name: &str) -> std::io::Result<bool> {
    let path = path_for(ini, name).ok_or_else(|| bad_name(name))?;
    std::fs::remove_file(&path)?;
    if settings.get("profile") == name.trim() {
        settings.set("profile", "");
        return Ok(true);
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("clancy-launcher-profiles-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("launcher.ini")
    }

    #[test]
    fn names_that_could_escape_the_folder_are_refused() {
        for name in ["", " ", "..", ".hidden", "a/b", "a\\b", "a:b", "a*b", "CON", "com1", "name.", "x".repeat(41).as_str()] {
            assert!(!valid_name(name), "{name:?}");
        }
        for name in ["FPS", "Qualidade alta", "A/B waitable on", "perfil-2"] {
            // "A/B ..." has a separator: refused on purpose, said in the UI.
            assert_eq!(valid_name(name), !name.contains('/'), "{name:?}");
        }
    }

    #[test]
    fn round_trip_keeps_only_the_whitelist() {
        let ini = scratch("roundtrip");
        let mut s = Settings::default();
        s.set("upscaler", "dlss quality");
        s.set("extra", "CLANCY_WAITABLE_SWAPCHAIN=1");
        s.set("game_dir", "D:\\Games\\x");
        s.set("cache_dir", "D:\\cache");
        s.set("ui_language", "pt");
        s.save(&ini).unwrap();
        save(&ini, &s, "FPS").unwrap();
        let text = std::fs::read_to_string(dir(&ini).join("FPS.ini")).unwrap();
        assert!(text.contains("extra = CLANCY_WAITABLE_SWAPCHAIN=1"));
        assert!(!text.contains("game_dir"), "a path leaked into the profile:\n{text}");
        assert!(!text.contains("cache_dir"));
        assert!(!text.contains("ui_language"));
        assert_eq!(list(&ini), vec!["FPS".to_owned()]);

        let mut current = Settings::default();
        current.set("game_dir", "E:\\other");
        current.set("cache_dir", "E:\\cache2");
        current.set("ui_language", "en");
        let backup = apply(&ini, &mut current, "FPS", "20261214-193000").unwrap();
        assert!(backup.is_file(), "the dated backup was not made");
        assert_eq!(current.get("upscaler"), "dlss quality");
        assert_eq!(current.get("extra"), "CLANCY_WAITABLE_SWAPCHAIN=1");
        assert_eq!(current.get("game_dir"), "E:\\other");
        assert_eq!(current.get("cache_dir"), "E:\\cache2");
        assert_eq!(current.get("ui_language"), "en");
        assert_eq!(current.get("profile"), "FPS");
        // The marker round-trips through launcher.ini (not dropped).
        assert_eq!(Settings::load(&ini).get("profile"), "FPS");
        let _ = std::fs::remove_dir_all(ini.parent().unwrap());
    }

    #[test]
    fn an_old_profile_defaults_missing_and_drops_unknown() {
        let ini = scratch("old");
        std::fs::create_dir_all(dir(&ini)).unwrap();
        std::fs::write(dir(&ini).join("velho.ini"), "upscaler = fsr quality\r\nbogus = 1\r\ngame_dir = D:\\evil\r\n").unwrap();
        let mut current = Settings::default();
        current.set("game_dir", "D:\\mine");
        apply(&ini, &mut current, "velho", "20261214-193100").unwrap();
        assert_eq!(current.get("upscaler"), "fsr quality");
        assert_eq!(current.get("console"), "series-x");
        assert_eq!(current.get("game_dir"), "D:\\mine", "a hand-edited profile moved the game folder");
        let _ = std::fs::remove_dir_all(ini.parent().unwrap());
    }

    #[test]
    fn a_folder_named_like_a_profile_is_not_listed() {
        let ini = scratch("folder");
        std::fs::create_dir_all(dir(&ini).join("pasta.ini")).unwrap();
        save(&ini, &Settings::default(), "FPS").unwrap();
        assert_eq!(list(&ini), vec!["FPS".to_owned()], "a folder is not a profile chip");
        let _ = std::fs::remove_dir_all(ini.parent().unwrap());
    }

    #[test]
    fn deleting_the_active_profile_clears_the_marker() {
        let ini = scratch("delete");
        let mut s = Settings::default();
        save(&ini, &s, "FPS").unwrap();
        s.set("profile", "FPS");
        assert!(delete(&ini, &mut s, "FPS").unwrap());
        assert_eq!(s.get("profile"), "");
        assert!(list(&ini).is_empty());
        assert!(delete(&ini, &mut s, "../FPS").is_err());
        let _ = std::fs::remove_dir_all(ini.parent().unwrap());
    }

    #[test]
    fn engine_presets_preserve_quality_and_folders() {
        let ini = scratch("preset");
        let mut s = Settings::default();
        s.set("texture_detail", "full");
        s.set("game_dir", "D:\\Games\\x");
        s.set("cache_dir", "D:\\cache");
        s.set("ui_language", "pt");
        s.save(&ini).unwrap();

        for preset in ENGINE_PRESETS {
            assert!(!preset.extra.contains("CLANCY_MIPS_READ_POOL"), "{}", preset.id);
            assert!(!preset.extra.contains("CLANCY_DETILE_SMALL"), "{}", preset.id);
            assert!(!preset.extra.contains("CLANCY_D3D12_DRED=0"), "{}", preset.id);
            if preset.extra.contains("CLANCY_MIPS_VISIBLE_PRIO") {
                assert!(preset.extra.contains("CLANCY_MIPS_DRAIN=1"), "{}", preset.id);
            }
        }

        let (backup, preset) = apply_preset(&ini, &mut s, "turbo_rdna4", "20261214-230000").unwrap();
        assert!(backup.is_file());
        assert!(preset.needs_prepare);
        assert!(s.get("extra").contains("CLANCY_SHADER_OPT=31999"));
        assert_eq!(s.get("texture_detail"), "full");
        assert_eq!(s.get("texture_upgrades"), "40");
        assert_eq!(s.get("priority"), "on");
        assert_eq!(s.get("game_dir"), "D:\\Games\\x");
        assert_eq!(s.get("cache_dir"), "D:\\cache");
        assert_eq!(s.get("ui_language"), "pt");
        assert_eq!(s.get("profile"), "@preset:turbo_rdna4");

        let _ = std::fs::remove_dir_all(ini.parent().unwrap());
    }
}
