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
/// saves and folders stay untouched). Applying one MERGES into the player's
/// `extra`: flags the preset manages take the preset's value, every other
/// manual flag is preserved (see [`preset_diff`]); only the known-harmful
/// `CLANCY_D3D12_DRED=0`, a dead `CLANCY_MIPS_VISIBLE_PRIO` without
/// `CLANCY_MIPS_DRAIN=1`, smallest-first `CLANCY_DRAIN_PRIO` and
/// `CLANCY_ZLIB_STORE` (V3.7: its random reads of the 45 GB store
/// queued geometry/animation behind 0.6-2.3 s waits; the store stays
/// for BCPack) and `CLANCY_KEPT_AUTO` (V3.8: the kept cap is a real
/// ceiling now, auto no longer raises it, and the presets manage
/// `CLANCY_VRAM_GOVERNOR=shadow` so pressure is measured before
/// anyone enforces) are removed, and the diff says so before applying.
pub struct EnginePreset {
    pub id: &'static str,
    pub label_key: &'static str,
    pub note_key: &'static str,
    pub needs_prepare: bool,
    /// Not proven one factor at a time in an A/B: labelled experimental in
    /// the UI, never presented as a measured gain.
    pub experimental: bool,
    pub priority: &'static str,
    pub texture_upgrades: &'static str,
    pub extra: &'static str,
}

/// The baseline every preset builds on. V3.6 (Neon camada1): drain
/// 12 MiB/4 ms with deadline instead of smallest-first
/// (`CLANCY_DRAIN_PRIO` pushed large first copies behind small
/// refills), 6 normal-priority DirectStorage workers with a 200 ms
/// age ceiling, 4 early-texture threads. Async-compute names stay
/// absent until an A/B confirms them; no preset guesses them.
pub const BASELINE_EXTRA: &str = "CLANCY_DEFER_LISTS=1;CLANCY_FILLED_LEVELS=1;CLANCY_EARLY_TEXTURES=1;CLANCY_EARLY_AT_CREATION=1;CLANCY_EARLY_THREADS=4;CLANCY_GPU_DETILE=1;CLANCY_DETILE_WIDE=1;CLANCY_DETILE_SMALL=1;CLANCY_DETILE_TILE8=1;CLANCY_UPLOAD_ARENA_SHARED=1;CLANCY_UPLOAD_ARENA_AHEAD=1;CLANCY_UPLOAD_HEAP_RETAIN=1;CLANCY_HEAP_GROW_ONE=1;CLANCY_GEOMETRY_WHOLE=1;CLANCY_POOL_NATIVE=1;CLANCY_ANISOTROPY=16;CLANCY_DRAIN_CAP_MB=12;CLANCY_DRAIN_BUDGET_MS=4;CLANCY_DRAIN_DEADLINE=1;CLANCY_JOINWAKE=1;CLANCY_KEPT_MIPS_MB=2048;CLANCY_FAST_BCPACK=1;CLANCY_MIPS_PARTITION=1;CLANCY_MIPS_READ_POOL=1;CLANCY_DSTORAGE_WORKERS=6;CLANCY_DSTORAGE_PRIORITY=normal;CLANCY_DS_AGE_BOOST_MS=200;CLANCY_VRAM_GOVERNOR=shadow";

/// Baseline plus the coherent drain set: `MIPS_VISIBLE_PRIO` and
/// `MIPS_EXPECTED_BOOST` only act under `MIPS_DRAIN=1` (alone they
/// were dead buttons; since V3.6 they also see HELD first copies),
/// and `DETILE_SMALL` / `MIPS_READ_POOL` are already in the baseline.
const STREAMING_EXTRA: &str = concat!(
    "CLANCY_DEFER_LISTS=1;CLANCY_FILLED_LEVELS=1;CLANCY_EARLY_TEXTURES=1;CLANCY_EARLY_AT_CREATION=1;CLANCY_EARLY_THREADS=4;CLANCY_GPU_DETILE=1;CLANCY_DETILE_WIDE=1;CLANCY_DETILE_SMALL=1;CLANCY_DETILE_TILE8=1;CLANCY_UPLOAD_ARENA_SHARED=1;CLANCY_UPLOAD_ARENA_AHEAD=1;CLANCY_UPLOAD_HEAP_RETAIN=1;CLANCY_HEAP_GROW_ONE=1;CLANCY_GEOMETRY_WHOLE=1;CLANCY_POOL_NATIVE=1;CLANCY_ANISOTROPY=16;CLANCY_DRAIN_CAP_MB=12;CLANCY_DRAIN_BUDGET_MS=4;CLANCY_DRAIN_DEADLINE=1;CLANCY_JOINWAKE=1;CLANCY_KEPT_MIPS_MB=2048;CLANCY_FAST_BCPACK=1;CLANCY_MIPS_PARTITION=1;CLANCY_MIPS_READ_POOL=1;CLANCY_DSTORAGE_WORKERS=6;CLANCY_DSTORAGE_PRIORITY=normal;CLANCY_DS_AGE_BOOST_MS=200;CLANCY_VRAM_GOVERNOR=shadow",
    ";CLANCY_MIPS_DRAIN=1;CLANCY_MIPS_VISIBLE_PRIO=1;CLANCY_MIPS_EXPECTED_BOOST=1"
);

/// Streaming plus the unproven V3 pile, kept only as a labelled experiment.
/// No `CLANCY_D3D12_DRED=0` (the next crash keeps its diagnosis), no
/// workers/async guess. `SHADER_OPT`/`FAST_FP`/`HOST_FLOAT` change the
/// shader-cache identity: applying it needs "Preparar shaders" first.
const TURBO_EXTRA: &str = concat!(
    "CLANCY_DEFER_LISTS=1;CLANCY_FILLED_LEVELS=1;CLANCY_EARLY_TEXTURES=1;CLANCY_EARLY_AT_CREATION=1;CLANCY_EARLY_THREADS=4;CLANCY_GPU_DETILE=1;CLANCY_DETILE_WIDE=1;CLANCY_DETILE_SMALL=1;CLANCY_DETILE_TILE8=1;CLANCY_UPLOAD_ARENA_SHARED=1;CLANCY_UPLOAD_ARENA_AHEAD=1;CLANCY_UPLOAD_HEAP_RETAIN=1;CLANCY_HEAP_GROW_ONE=1;CLANCY_GEOMETRY_WHOLE=1;CLANCY_POOL_NATIVE=1;CLANCY_ANISOTROPY=16;CLANCY_DRAIN_CAP_MB=12;CLANCY_DRAIN_BUDGET_MS=4;CLANCY_DRAIN_DEADLINE=1;CLANCY_JOINWAKE=1;CLANCY_KEPT_MIPS_MB=2048;CLANCY_FAST_BCPACK=1;CLANCY_MIPS_PARTITION=1;CLANCY_MIPS_READ_POOL=1;CLANCY_DSTORAGE_WORKERS=6;CLANCY_DSTORAGE_PRIORITY=normal;CLANCY_DS_AGE_BOOST_MS=200;CLANCY_VRAM_GOVERNOR=shadow",
    ";CLANCY_MIPS_DRAIN=1;CLANCY_MIPS_VISIBLE_PRIO=1;CLANCY_MIPS_EXPECTED_BOOST=1",
    ";CLANCY_DETILE_BATCH_STATE=1;CLANCY_DETILE_BATCH_SMALL=1;CLANCY_POOL_ZEROS=0;CLANCY_MIP_BIAS=auto-soft;CLANCY_OPT_MADE_READY=1;CLANCY_OPT_SUBMIT_COALESCE=1;CLANCY_SUBMIT_AHEAD=1;CLANCY_ALLOCATOR=mimalloc;CLANCY_HOST_FLOAT=1;CLANCY_FAST_FP=graphics;CLANCY_SHADER_OPT=31999"
);

/// `extra` keys that change the shader/pipeline cache identity (the
/// translator's SWITCHES + LATER_SWITCHES, host-float/no-live-quads and the
/// static sampler's anisotropy): a preset or profile that changes any of
/// them makes the next start retranslate, so the UI warns and points at
/// "Preparar shaders" instead of a surprise cold start.
pub const SHADER_IDENTITY_KEYS: &[&str] = &[
    "CLANCY_AMD_WIDEN", "CLANCY_ANISOTROPY", "CLANCY_BVH_FENCES", "CLANCY_CLAMP_HDR",
    "CLANCY_COHERENT_VIEWS", "CLANCY_DEFER_DISCARDS", "CLANCY_F16_NATIVE", "CLANCY_FAST_FP",
    "CLANCY_HEAP_FIRST_LANE", "CLANCY_HEAP_NONUNIFORM", "CLANCY_HOST_FLOAT", "CLANCY_HOST_WAVE",
    "CLANCY_JOIN_EDGES", "CLANCY_LOOP_EXIT", "CLANCY_LOOP_REPORT", "CLANCY_MEMORY_40BIT",
    "CLANCY_MESH_COUNTS", "CLANCY_MESH_EDGE_FLAGS", "CLANCY_NO_LIVE_QUADS", "CLANCY_PROMOTE_BINDINGS",
    "CLANCY_QUAD_LIVE", "CLANCY_RT_NO_HITS", "CLANCY_RT_TMIN", "CLANCY_SHADER_LOOP_LIMIT", "CLANCY_SHADER_OPT",
    "CLANCY_WAVE32_PROGRAMS",
];

/// The shader-identity part of an `extra`, normalized (last value wins,
/// absent stays absent), for before/after comparison.
pub fn shader_identity(extra: &str) -> Vec<(String, String)> {
    let (vars, _) = crate::play::parse_extra(extra);
    SHADER_IDENTITY_KEYS
        .iter()
        .filter_map(|key| vars.iter().rev().find(|(n, _)| n == key).map(|(_, v)| ((*key).to_owned(), v.clone())))
        .collect()
}

/// What applying a preset would do, computed before anything is written:
/// the UI shows it and only then asks. Manual flags the preset does not
/// manage are `preserved`, never silently dropped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PresetDiff {
    pub added: Vec<(String, String)>,
    pub changed: Vec<(String, String, String)>,
    pub preserved: Vec<(String, String)>,
    pub removed: Vec<(String, String)>,
    /// Non-`extra` choices the preset sets (`priority`, `texture_upgrades`,
    /// `metrics`): (key, before, after), only where they differ.
    pub settings_changed: Vec<(String, String, String)>,
    pub identity_changed: bool,
    pub merged_extra: String,
}

fn last_wins(vars: &[(String, String)]) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for (name, value) in vars {
        if let Some(slot) = out.iter_mut().find(|(n, _)| n == name) {
            slot.1 = value.clone();
        } else {
            out.push((name.clone(), value.clone()));
        }
    }
    out
}

/// The merge of `preset` into `settings`' current `extra`, as a diff.
/// Preset values win for the keys it manages; manual keys survive in their
/// original order after them; rejected pieces (not `CLANCY_NAME=value`)
/// survive verbatim too, so nothing the player typed is destroyed.
pub fn preset_diff(settings: &Settings, preset: &EnginePreset) -> PresetDiff {
    let (manual, rejected) = crate::play::parse_extra(settings.get("extra"));
    let manual = last_wins(&manual);
    let (managed, _) = crate::play::parse_extra(preset.extra);
    let managed = last_wins(&managed);
    let mut diff = PresetDiff::default();
    let mut merged: Vec<(String, String)> = Vec::new();
    for (name, value) in &managed {
        match manual.iter().find(|(n, _)| n == name) {
            None => diff.added.push((name.clone(), value.clone())),
            Some((_, before)) if before != value => {
                diff.changed.push((name.clone(), before.clone(), value.clone()));
            }
            Some(_) => {}
        }
        merged.push((name.clone(), value.clone()));
    }
    for (name, value) in &manual {
        if managed.iter().any(|(n, _)| n == name) {
            continue;
        }
        // The removals, all named in the diff and undoable from the
        // backup: DRED off (crash diagnosis), a visible-prio with no
        // drain to act in (a dead flag the preset must not bless),
        // V3.6's drain-prio (smallest-first starved large first
        // copies; deadline+boost replace it), V3.7's zlib-store
        // (measured 0.6-2.3 s DirectStorage queues; BCPack keeps the
        // store) and V3.8's kept-auto (the cap is the ceiling now;
        // the preset's governor shadow watches pressure instead).
        // Merely dropping any from the preset text would preserve a
        // manual copy, so all are named here.
        let drain_on = merged.iter().any(|(n, v)| n == "CLANCY_MIPS_DRAIN" && v == "1")
            || manual.iter().any(|(n, v)| n == "CLANCY_MIPS_DRAIN" && v == "1");
        if (name == "CLANCY_D3D12_DRED" && value == "0")
            || (name == "CLANCY_MIPS_VISIBLE_PRIO" && !drain_on)
            || name == "CLANCY_DRAIN_PRIO"
            || name == "CLANCY_ZLIB_STORE"
            || name == "CLANCY_KEPT_AUTO"
        {
            diff.removed.push((name.clone(), value.clone()));
            continue;
        }
        diff.preserved.push((name.clone(), value.clone()));
        merged.push((name.clone(), value.clone()));
    }
    let mut pieces: Vec<String> = merged.iter().map(|(n, v)| format!("{n}={v}")).collect();
    for piece in &rejected {
        diff.preserved.push((piece.clone(), String::new()));
        pieces.push(piece.clone());
    }
    diff.merged_extra = pieces.join(";");
    diff.identity_changed =
        shader_identity(settings.get("extra")) != shader_identity(&diff.merged_extra);
    for (key, after) in [
        ("priority", preset.priority),
        ("texture_upgrades", preset.texture_upgrades),
        // Metrics on in every preset: without the CSV no A/B is provable.
        ("metrics", "on"),
    ] {
        let before = settings.get(key);
        if before != after {
            diff.settings_changed.push((key.to_owned(), before.to_owned(), after.to_owned()));
        }
    }
    diff
}

/// Marker stored in `Settings` `profile` when one of [`ENGINE_PRESETS`] is applied.
pub const PRESET_PREFIX: &str = "@preset:";

pub const ENGINE_PRESETS: &[EnginePreset] = &[
    EnginePreset {
        id: "default",
        label_key: "preset_default",
        note_key: "preset_default_note",
        needs_prepare: false,
        experimental: false,
        priority: "on",
        texture_upgrades: "10",
        extra: BASELINE_EXTRA,
    },
    EnginePreset {
        id: "streaming16",
        label_key: "preset_streaming",
        note_key: "preset_streaming_note",
        needs_prepare: false,
        experimental: false,
        priority: "on",
        texture_upgrades: "10",
        extra: STREAMING_EXTRA,
    },
    EnginePreset {
        id: "turbo_rdna4",
        label_key: "preset_turbo",
        note_key: "preset_turbo_note",
        needs_prepare: true,
        experimental: true,
        priority: "on",
        texture_upgrades: "10",
        extra: TURBO_EXTRA,
    },
];

pub fn find_preset(id: &str) -> Option<&'static EnginePreset> {
    ENGINE_PRESETS.iter().find(|p| p.id == id)
}

/// V4.04 image presets: the comparable Inicio cards (Fim de semana
/// jogavel, the old Performance card with its id kept /
/// Balanced / PS5 Pro (AMD) / Detail / Max), a separate type from
/// [`ENGINE_PRESETS`] on purpose -- an engine preset never lowers
/// visual quality, an image preset is the player's explicit choice
/// of internal render scale, said on the card with its cost. Every
/// card keeps `texture_detail = full` (a lower render with lower
/// texture is the massinha), and only the weekend card touches
/// frame generation (XeSS 2x, said on the card); none touches
/// output resolution, `extra`, folders or saves. V4.31: the
/// Performance card is also the light combo the Bogdy session
/// analysis named (config, not engine magic): reduced ray
/// tracing on, the quality groups and ultra off (they would
/// otherwise win over the low keys), crowd/traffic at 50% (the
/// title's steps are 25/50/75/100; Bogdy ran 60%) and vsync off.
/// V4.33: the card sets the two reader cells back to 4/4.
/// V4.32 set 12/6 and Diego's car-route session regressed
/// (preparing/picked/join up, GPU waiting on CPU); 12/6 stay
/// manual pickers in Advanced for A/B, never the card default.
/// V4.36: the card is renamed Fim de semana jogavel / Playable
/// weekend (same id `performance`, so seals and profiles keep
/// working) and is the whole playing combo: it also sets XeSS 2x
/// frame generation, `stream_log` on and the two count-only
/// diagnostics (`draw_packets`, `heap_delta`) off. V4.37: FSR
/// Balanced (~58% per axis) is the visual floor -- Diego rejected
/// FSR Performance as too ugly to play. Other cards do
/// not move those four keys back; Undo restores the exact
/// previous ini, byte for byte.
/// so applying the card is the whole effective combo, named
/// in the apply diff -- before, the card left them at 4/4 and
/// the session ran a different configuration than the card
/// promised. Other cards do not move the cells back (they are
/// engine readers, not picture); the pickers and Undo remain.
/// Every other card writes the inverse of the light-only keys
/// (`rt_reduced` off, density back to 100%), so returning is one
/// click on another card; the quality groups/ultra are not
/// raised back by a card (that would invent quality nobody
/// asked for) -- the backup/undo restores the exact choices.
/// No card sets `rt_no_hits`; only the weekend card sets a
/// diagnostic cell, and only to off. The PS5 Pro (AMD)
/// card is a diagnostic pixel cell -- FSR Balanced, ~58% per axis,
/// ~1506x847 inside 1440p -- with no Ray Reconstruction and no
/// equivalence promise; it is never a default and never suggested
/// (`suggested_preset`/`recommendation` do not know it exists).
/// "Active" is derived by comparing the current values, so editing
/// any of them afterwards unseals the card with no extra state.
pub struct ImagePreset {
    pub id: &'static str,
    pub label_key: &'static str,
    pub note_key: &'static str,
    pub settings: &'static [(&'static str, &'static str)],
}

pub const IMAGE_PRESETS: &[ImagePreset] = &[
    ImagePreset {
        id: "performance",
        label_key: "img_weekend",
        note_key: "img_weekend_note",
        settings: &[
            ("upscaler", "fsr balanced"),
            ("fsr_version", "newest"),
            ("sharpening", "default"),
            ("texture_detail", "full"),
            ("vsync", "off"),
            ("rt_reduced", "on"),
            ("quality_shadows", "off"),
            ("quality_rt", "off"),
            ("quality_reflection", "off"),
            ("quality_ultra", "off"),
            ("crowd_density", "50%"),
            ("traffic_density", "50%"),
            ("ryzen_ds", "4"),
            ("ryzen_thin", "4"),
            ("frame_generation", "xess 2x"),
            ("stream_log", "on"),
            ("draw_packets", "off"),
            ("heap_delta", "off"),
        ],
    },
    ImagePreset {
        id: "balanced",
        label_key: "img_balanced",
        note_key: "img_balanced_note",
        settings: &[
            ("upscaler", "fsr quality"),
            ("fsr_version", "newest"),
            ("sharpening", "default"),
            ("texture_detail", "full"),
            ("vsync", "off"),
            ("rt_reduced", "off"),
            ("crowd_density", "100%"),
            ("traffic_density", "100%"),
        ],
    },
    ImagePreset {
        id: "ps5pro_amd",
        label_key: "img_ps5pro",
        note_key: "img_ps5pro_note",
        settings: &[
            ("upscaler", "fsr balanced"),
            ("fsr_version", "newest"),
            ("sharpening", "default"),
            ("texture_detail", "full"),
            ("vsync", "off"),
            ("rt_reduced", "off"),
            ("crowd_density", "100%"),
            ("traffic_density", "100%"),
        ],
    },
    ImagePreset {
        id: "detail",
        label_key: "img_detail",
        note_key: "img_detail_note",
        settings: &[
            ("upscaler", "fsr native"),
            ("fsr_version", "newest"),
            ("sharpening", "default"),
            ("texture_detail", "full"),
            ("vsync", "off"),
            ("rt_reduced", "off"),
            ("crowd_density", "100%"),
            ("traffic_density", "100%"),
        ],
    },
    ImagePreset {
        id: "max",
        label_key: "img_max",
        note_key: "img_max_note",
        settings: &[
            ("upscaler", "fsr native"),
            ("fsr_version", "newest"),
            ("sharpening", "default"),
            ("texture_detail", "full"),
            ("anisotropy_16x", "on"),
            ("amd_texture_distance", "on"),
            ("vsync", "off"),
            ("rt_reduced", "off"),
            ("crowd_density", "100%"),
            ("traffic_density", "100%"),
        ],
    },
];

pub fn find_image_preset(id: &str) -> Option<&'static ImagePreset> {
    IMAGE_PRESETS.iter().find(|p| p.id == id)
}

/// Whether every value of `preset` is already the current choice:
/// the card's ATIVO seal, derived, never stored.
pub fn image_preset_active(settings: &Settings, preset: &ImagePreset) -> bool {
    preset.settings.iter().all(|(key, value)| settings.get(key) == *value)
}

/// What applying `preset` would change: (key, before, after), only
/// where they differ -- exactly the keys the apply writes.
pub fn image_preset_diff(settings: &Settings, preset: &ImagePreset) -> Vec<(&'static str, String, &'static str)> {
    preset
        .settings
        .iter()
        .filter(|(key, value)| settings.get(key) != *value)
        .map(|(key, value)| (*key, settings.get(key).to_owned(), *value))
        .collect()
}

/// Applies image preset `preset_id` after backing up `launcher.ini`
/// (the same backup/undo as engine presets): only the preset's own
/// keys are written, through `Settings`, so the Play write and the
/// F10 read the same source. A real change to a profile key clears
/// the engine-preset marker, honestly: the seal becomes custom.
pub fn apply_image_preset(
    ini: &Path,
    settings: &mut Settings,
    preset_id: &str,
    stamp: &str,
) -> std::io::Result<(PathBuf, &'static ImagePreset)> {
    let preset = find_image_preset(preset_id).ok_or_else(|| bad_name(preset_id))?;
    let backup = backup_ini(ini, stamp)?;
    let mut next = settings.clone();
    for (key, value) in preset.settings {
        next.set(key, *value);
    }
    next.save(ini)?;
    *settings = next;
    Ok((backup, preset))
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
    tmp.push(format!(".tmp-{}", std::process::id()));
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
/// `launcher.ini`: the preset MERGES into `extra` ([`preset_diff`]), so manual
/// flags survive; `priority`, `texture_upgrades` and `metrics=on` are set.
/// Visual quality (`texture_detail`), folders, language and saves remain
/// untouched. Returns the backup (for [`restore_backup`]), the preset and
/// the diff that was applied.
pub fn apply_preset(
    ini: &Path,
    settings: &mut Settings,
    preset_id: &str,
    stamp: &str,
) -> std::io::Result<(PathBuf, &'static EnginePreset, PresetDiff)> {
    let preset = find_preset(preset_id).ok_or_else(|| bad_name(preset_id))?;
    let diff = preset_diff(settings, preset);
    let backup = backup_ini(ini, stamp)?;
    let mut next = settings.clone();
    next.set("priority", preset.priority);
    next.set("texture_upgrades", preset.texture_upgrades);
    next.set("metrics", "on");
    next.set("extra", diff.merged_extra.clone());
    next.set("profile", &format!("{PRESET_PREFIX}{}", preset.id));
    next.save(ini)?;
    *settings = next;
    Ok((backup, preset, diff))
}

/// Undoes a preset/profile application: `backup` (a
/// `launcher.ini.bak-perfil-<stamp>` beside `ini`, as [`backup_ini`] made
/// it) is put back byte for byte, after the current `ini` is itself backed
/// up (returned, so the undo can be undone). A backup from another folder
/// or with another name is refused: this only ever restores our own.
pub fn restore_backup(
    ini: &Path,
    settings: &mut Settings,
    backup: &Path,
    stamp: &str,
) -> std::io::Result<PathBuf> {
    let name = backup.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if backup.parent() != ini.parent() || !name.starts_with("launcher.ini.bak-perfil-") || !backup.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("not a launcher backup beside the ini: {}", backup.display()),
        ));
    }
    let safety = backup_ini(ini, stamp)?;
    let bytes = std::fs::read(backup)?;
    let mut tmp = ini.as_os_str().to_owned();
    tmp.push(format!(".tmp-{}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, bytes)?;
    std::fs::rename(&tmp, ini)?;
    *settings = Settings::load(ini);
    Ok(safety)
}

/// Applies profile `name` over `settings`: the current `launcher.ini` is
/// copied to `launcher.ini.bak-perfil-<stamp>` first (its path returned),
/// only the profile keys change, `profile` names the active one, and the
/// result is saved. A profile of an older version reads as `Settings`
/// always reads: a missing key takes its default, an unknown one drops.
pub fn apply(ini: &Path, settings: &mut Settings, name: &str, stamp: &str) -> std::io::Result<PathBuf> {
    let path = path_for(ini, name).ok_or_else(|| bad_name(name))?;
    if !path.is_file() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, format!("no profile {name:?}")));
    }
    // An empty, unreadable or unknown-keys-only profile must not read
    // as "every default" and silently reset the choices (and `extra`)
    // over the player's: refuse it by name, before any backup or
    // write, so nothing changes at all.
    let bytes = std::fs::read(&path)?;
    let text = crate::options::decode(&bytes);
    let known = text.lines().any(|line| {
        let line = line.trim_start_matches('\u{feff}');
        line.split_once('=').is_some_and(|(key, _)| {
            PROFILE_KEYS.contains(&key.trim().to_ascii_lowercase().as_str())
        })
    });
    if !known {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            format!("profile {name:?} is empty or holds no known key; nothing was changed"),
        ));
    }
    let profile = Settings::parse(&text);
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

/// V4.27 export: the profile keys (the page choices and `extra`,
/// no folders, no language) written to `path` as a shareable
/// settings file, atomically beside and renamed over.
pub fn export_to(path: &Path, settings: &Settings) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut text = String::from("; BIGBIG exported settings (the page choices and extra; no folders)\r\n");
    for key in PROFILE_KEYS {
        text.push_str(key);
        text.push_str(" = ");
        text.push_str(settings.get(key));
        text.push_str("\r\n");
    }
    let mut tmp = path.as_os_str().to_owned();
    tmp.push(format!(".tmp-{}", std::process::id()));
    let tmp = PathBuf::from(tmp);
    std::fs::write(&tmp, text)?;
    std::fs::rename(&tmp, path)
}

/// V4.27 import: an exported settings file applied over `settings`
/// like a profile (backup of `launcher.ini` first, only profile
/// keys change, an empty/unknown file refused by name before any
/// write). Returns the backup path.
pub fn import_from(
    ini: &Path,
    settings: &mut Settings,
    path: &Path,
    stamp: &str,
) -> std::io::Result<PathBuf> {
    if !path.is_file() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("no exported settings file at {}", path.display()),
        ));
    }
    let bytes = std::fs::read(path)?;
    let text = crate::options::decode(&bytes);
    let known = text.lines().any(|line| {
        let line = line.trim_start_matches('\u{feff}');
        line.split_once('=').is_some_and(|(key, _)| {
            PROFILE_KEYS.contains(&key.trim().to_ascii_lowercase().as_str())
        })
    });
    if !known {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "the exported settings file is empty or holds no known key; nothing was changed",
        ));
    }
    let imported = Settings::parse(&text);
    let backup = backup_ini(ini, stamp)?;
    let mut next = settings.clone();
    for key in PROFILE_KEYS {
        next.set(key, imported.get(key));
    }
    next.set("profile", "");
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
    fn an_empty_or_unknown_profile_is_refused_and_changes_nothing() {
        let ini = scratch("refused");
        let mut current = Settings::default();
        current.set("extra", "CLANCY_GPU_DETILE=1");
        current.set("upscaler", "dlss quality");
        current.save(&ini).unwrap();
        let before = std::fs::read(&ini).unwrap();
        std::fs::create_dir_all(dir(&ini)).unwrap();
        for (name, text) in [
            ("Empty", ""),
            ("Garbage", "this is not an ini at all\r\n"),
            ("Unknown", "bogus = 1\r\ngame_dir = D:\\Games\\x\r\n"),
        ] {
            std::fs::write(dir(&ini).join(format!("{name}.ini")), text).unwrap();
            let err = apply(&ini, &mut current, name, "20261216-120000").unwrap_err();
            assert_eq!(err.kind(), std::io::ErrorKind::InvalidData, "{name}");
            // No reset: `extra` and the choices stand, the ini is
            // byte-identical and no backup was made for a refusal.
            assert_eq!(current.get("extra"), "CLANCY_GPU_DETILE=1", "{name}");
            assert_eq!(current.get("upscaler"), "dlss quality", "{name}");
            assert_eq!(std::fs::read(&ini).unwrap(), before, "{name}");
        }
        let backups = std::fs::read_dir(ini.parent().unwrap())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains("bak-perfil"))
            .count();
        assert_eq!(backups, 0);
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
    fn engine_presets_are_aligned_and_have_no_dead_or_harmful_flag() {
        let count = |extra: &str| crate::play::parse_extra(extra).0.len();
        assert_eq!(count(BASELINE_EXTRA), 28, "V3.8 baseline: governor shadow managed");
        for preset in ENGINE_PRESETS {
            assert!(!preset.extra.contains("CLANCY_D3D12_DRED"), "{}", preset.id);
            assert!(preset.extra.contains("CLANCY_EARLY_THREADS=4"), "{}: V3.6 camada1", preset.id);
            assert!(!preset.extra.contains("CLANCY_DRAIN_PRIO"), "{}: smallest-first removed V3.6", preset.id);
            assert!(!preset.extra.contains("CLANCY_ZLIB_STORE"), "{}: zlib store queued reads V3.7", preset.id);
            assert!(!preset.extra.contains("CLANCY_KEPT_AUTO"), "{}: kept cap is the ceiling V3.8", preset.id);
            assert!(preset.extra.contains("CLANCY_VRAM_GOVERNOR=shadow"), "{}: governor shadow V3.8", preset.id);
            assert!(preset.extra.contains("CLANCY_JOINWAKE=1"), "{}: joinwake measured V3.7", preset.id);
            assert!(preset.extra.contains("CLANCY_DRAIN_CAP_MB=12"), "{}", preset.id);
            if !preset.experimental {
                assert!(!preset.extra.contains("CLANCY_DETILE_BATCH"), "{}: detile batch unmeasured", preset.id);
            }
            assert!(!preset.extra.contains("CLANCY_ASYNC_COMPUTE"), "{}", preset.id);
            assert!(!preset.extra.contains("CLANCY_SUBRENDER_WORKERS"), "{}", preset.id);
            // No dead button: visible-prio only ever with its drain.
            if preset.extra.contains("CLANCY_MIPS_VISIBLE_PRIO") {
                assert!(preset.extra.contains("CLANCY_MIPS_DRAIN=1"), "{}", preset.id);
            }
            // Every preset carries the baseline, detile-small/read-pool in it.
            for flag in ["CLANCY_DETILE_SMALL=1", "CLANCY_MIPS_READ_POOL=1", "CLANCY_DEFER_LISTS=1"] {
                assert!(preset.extra.contains(flag), "{} lacks {flag}", preset.id);
            }
        }
        let streaming = find_preset("streaming16").unwrap();
        assert_eq!(count(streaming.extra), 31, "baseline + drain/visible/boost, nothing else");
        assert!(!streaming.experimental && !streaming.needs_prepare);
        let turbo = find_preset("turbo_rdna4").unwrap();
        assert!(turbo.experimental && turbo.needs_prepare, "turbo is labelled experimental");
        assert!(turbo.extra.contains("CLANCY_SHADER_OPT=31999"));
        let default = find_preset("default").unwrap();
        assert_eq!(default.extra, BASELINE_EXTRA);
    }

    #[test]
    fn a_preset_merges_and_never_destroys_manual_flags() {
        let ini = scratch("merge");
        let mut s = Settings::default();
        // A hand-tuned extra: a manual flag, a managed key with another
        // value, DRED off, a dead visible-prio and a rejected piece.
        s.set(
            "extra",
            "CLANCY_MY_TUNING=7;CLANCY_KEPT_MIPS_MB=1024;CLANCY_D3D12_DRED=0;CLANCY_MIPS_VISIBLE_PRIO=1;CLANCY_ZLIB_STORE=1;CLANCY_KEPT_AUTO=1;CLANCY_JOINWAKE=report;bogus",
        );
        s.set("texture_detail", "full");
        s.set("metrics", "off");
        s.save(&ini).unwrap();

        // "Padrao" (default) must not zero the manual tuning.
        let diff = preset_diff(&s, find_preset("default").unwrap());
        assert!(diff.preserved.contains(&("CLANCY_MY_TUNING".into(), "7".into())));
        assert!(diff.preserved.iter().any(|(n, _)| n == "bogus"), "rejected piece preserved");
        assert!(diff.changed.contains(&("CLANCY_KEPT_MIPS_MB".into(), "1024".into(), "2048".into())));
        assert!(diff.removed.contains(&("CLANCY_D3D12_DRED".into(), "0".into())));
        assert!(diff.removed.contains(&("CLANCY_MIPS_VISIBLE_PRIO".into(), "1".into())));
        assert!(diff.removed.contains(&("CLANCY_ZLIB_STORE".into(), "1".into())), "V3.7 removal named");
        assert!(diff.removed.contains(&("CLANCY_KEPT_AUTO".into(), "1".into())), "V3.8 removal named");
        assert!(!diff.merged_extra.contains("CLANCY_KEPT_AUTO"));
        assert!(diff.merged_extra.contains("CLANCY_VRAM_GOVERNOR=shadow"));
        assert!(diff.changed.contains(&("CLANCY_JOINWAKE".into(), "report".into(), "1".into())));
        assert!(diff.settings_changed.contains(&("metrics".into(), "off".into(), "on".into())));
        assert!(diff.identity_changed, "ANISOTROPY=16 joins the identity");

        let (backup, preset, applied) = apply_preset(&ini, &mut s, "default", "20261214-231000").unwrap();
        assert_eq!(applied, diff);
        assert_eq!(preset.id, "default");
        assert!(s.get("extra").contains("CLANCY_MY_TUNING=7"), "manual flag survived: {}", s.get("extra"));
        assert!(s.get("extra").contains("bogus"));
        assert!(!s.get("extra").contains("DRED"));
        assert_eq!(s.get("metrics"), "on");
        assert_eq!(s.get("texture_detail"), "full");
        assert_eq!(s.get("profile"), "@preset:default");

        // Undo restores the exact previous ini, and is itself undoable.
        let safety = restore_backup(&ini, &mut s, &backup, "20261214-231100").unwrap();
        assert!(safety.is_file());
        assert!(s.get("extra").contains("CLANCY_D3D12_DRED=0"), "undo brought the manual extra back");
        assert_eq!(s.get("metrics"), "off");
        // A foreign path is refused.
        assert!(restore_backup(&ini, &mut s, Path::new("C:\\evil\\launcher.ini.bak-perfil-x"), "20261214-231200").is_err());
        let _ = std::fs::remove_dir_all(ini.parent().unwrap());
    }

    #[test]
    fn shader_identity_change_is_detected_for_the_prepare_warning() {
        let mut s = Settings::default();
        s.set("extra", BASELINE_EXTRA);
        // Baseline -> streaming: no identity key moves, no cold surprise.
        assert!(!preset_diff(&s, find_preset("streaming16").unwrap()).identity_changed);
        // Baseline -> turbo: SHADER_OPT/FAST_FP/HOST_FLOAT move the epoch.
        assert!(preset_diff(&s, find_preset("turbo_rdna4").unwrap()).identity_changed);
        // A manual identity flag preserved by the merge is not a change.
        s.set("extra", &format!("{BASELINE_EXTRA};CLANCY_SHADER_OPT=31999"));
        assert!(!preset_diff(&s, find_preset("default").unwrap()).identity_changed);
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
        let (backup, preset, diff) = apply_preset(&ini, &mut s, "turbo_rdna4", "20261214-230000").unwrap();
        assert!(backup.is_file());
        assert!(preset.needs_prepare && diff.identity_changed);
        assert!(s.get("extra").contains("CLANCY_SHADER_OPT=31999"));
        assert_eq!(s.get("texture_detail"), "full");
        assert_eq!(s.get("texture_upgrades"), "10", "V3.6: 40 flooded the DirectStorage workers");
        assert_eq!(s.get("priority"), "on");
        assert_eq!(s.get("metrics"), "on");
        assert_eq!(s.get("game_dir"), "D:\\Games\\x");
        assert_eq!(s.get("cache_dir"), "D:\\cache");
        assert_eq!(s.get("ui_language"), "pt");
        assert_eq!(s.get("profile"), "@preset:turbo_rdna4");
        let _ = std::fs::remove_dir_all(ini.parent().unwrap());
    }

    #[test]
    fn image_presets_never_lower_texture_and_only_weekend_touches_fg() {
        for preset in IMAGE_PRESETS {
            let get = |k: &str| preset.settings.iter().find(|(key, _)| *key == k).map(|(_, v)| *v);
            assert_eq!(get("texture_detail"), Some("full"), "{}", preset.id);
            assert_eq!(get("vsync"), Some("off"), "{}", preset.id);
            for forbidden in ["resolution", "extra", "game_dir", "console"] {
                assert_eq!(get(forbidden), None, "{} touches {forbidden}", preset.id);
            }
            // V4.36: only the weekend card sets frame generation,
            // and only to XeSS 2x for playing.
            assert_eq!(
                get("frame_generation"),
                if preset.id == "performance" { Some("xess 2x") } else { None },
                "{} frame generation",
                preset.id
            );
        }
        // The PS5 Pro (AMD) cell is FSR Balanced and nothing else
        // claims it; no card is the default configuration either
        // (defaults are fsr native + vsync off, so Detail/Max would
        // read active on a fresh install only if every other value
        // also matched -- sharpening/fsr_version defaults do, so
        // Detail sealing on a fresh install is the truth, not a
        // suggestion; the diagnostic cell never seals by default).
        let ps5 = find_image_preset("ps5pro_amd").unwrap();
        assert!(ps5.settings.contains(&("upscaler", "fsr balanced")));
        assert!(!image_preset_active(&Settings::default(), ps5));
        assert!(!image_preset_active(&Settings::default(), find_image_preset("performance").unwrap()));
        // V4.31 light combo (+V4.33 readers back to 4/4 after
        // the V4.32 12/6 session regressed): Performance is
        // the only card that lightens RT/density and sets the
        // reader cells 4/4, every other card writes the
        // inverse of the picture keys and leaves the readers,
        // and no card sets the no-hits diagnostic.
        let perf = find_image_preset("performance").unwrap();
        for pair in [
            ("rt_reduced", "on"), ("quality_shadows", "off"), ("quality_rt", "off"),
            ("quality_reflection", "off"), ("quality_ultra", "off"),
            ("crowd_density", "50%"), ("traffic_density", "50%"),
            ("ryzen_ds", "4"), ("ryzen_thin", "4"),
            ("frame_generation", "xess 2x"), ("stream_log", "on"),
            ("draw_packets", "off"), ("heap_delta", "off"),
        ] {
            assert!(perf.settings.contains(&pair), "performance misses {pair:?}");
        }
        for preset in IMAGE_PRESETS {
            for (key, _) in preset.settings {
                assert!(
                    !["rt_no_hits", "cores_reserve1", "ds_priority", "dred_diag", "show_last_session"].contains(key),
                    "{} sets cell {key}", preset.id
                );
                // V4.36: only the weekend card touches the stream
                // log and the count-only diagnostics, log on and
                // diagnostics off, never the reverse.
                if ["stream_log", "draw_packets", "heap_delta"].contains(key) {
                    assert_eq!(preset.id, "performance", "{} sets cell {key}", preset.id);
                }
                if preset.id != "performance" {
                    assert!(
                        !["ryzen_ds", "ryzen_thin"].contains(key),
                        "{} moves the reader cells", preset.id
                    );
                }
            }
            if preset.id != "performance" {
                for pair in [("rt_reduced", "off"), ("crowd_density", "100%"), ("traffic_density", "100%")] {
                    assert!(preset.settings.contains(&pair), "{} misses inverse {pair:?}", preset.id);
                }
            }
        }
    }

    #[test]
    fn image_preset_active_is_derived_and_apply_preserves_the_rest() {
        let ini = scratch("image-preset");
        let mut s = Settings::default();
        s.set("frame_generation", "xess 2x");
        s.set("resolution", "2560x1440");
        s.set("extra", "CLANCY_FOO=1");
        s.set("profile", "@preset:streaming16");
        s.save(&ini).unwrap();
        let ps5 = find_image_preset("ps5pro_amd").unwrap();
        assert!(!image_preset_active(&s, ps5));
        let diff = image_preset_diff(&s, ps5);
        assert!(diff.iter().any(|(k, _, v)| *k == "upscaler" && *v == "fsr balanced"));
        assert!(diff.iter().all(|(k, _, _)| ps5.settings.iter().any(|(key, _)| key == k)));
        let (backup, _) = apply_image_preset(&ini, &mut s, "ps5pro_amd", "20261216-233000").unwrap();
        assert!(backup.is_file());
        assert!(image_preset_active(&s, ps5));
        assert_eq!(s.get("texture_detail"), "full");
        assert_eq!(s.get("frame_generation"), "xess 2x", "FG is the player's, never the card's");
        assert_eq!(s.get("resolution"), "2560x1440");
        assert_eq!(s.get("extra"), "CLANCY_FOO=1");
        assert_eq!(s.get("profile"), "", "editing image keys unseals the engine preset honestly");
        // Editing one value afterwards unseals the card, no state to clear.
        s.set("upscaler", "fsr quality");
        assert!(!image_preset_active(&s, ps5));
        assert!(image_preset_active(&s, find_image_preset("balanced").unwrap()));
        // V4.36 weekend card: the whole playing combo in one
        // apply, and Undo restores the exact previous choices.
        s.set("frame_generation", "off");
        s.set("stream_log", "off");
        s.set("draw_packets", "shadow");
        s.set("heap_delta", "shadow");
        s.save(&ini).unwrap();
        let (backup, _) = apply_image_preset(&ini, &mut s, "performance", "20261218-130000").unwrap();
        assert!(backup.is_file());
        assert!(image_preset_active(&s, find_image_preset("performance").unwrap()));
        assert_eq!(s.get("upscaler"), "fsr balanced");
        assert_eq!(s.get("crowd_density"), "50%");
        assert_eq!(s.get("traffic_density"), "50%");
        assert_eq!(s.get("rt_reduced"), "on");
        assert_eq!(s.get("ryzen_ds"), "4");
        assert_eq!(s.get("ryzen_thin"), "4");
        assert_eq!(s.get("frame_generation"), "xess 2x");
        assert_eq!(s.get("stream_log"), "on");
        assert_eq!(s.get("draw_packets"), "off");
        assert_eq!(s.get("heap_delta"), "off");
        restore_backup(&ini, &mut s, &backup, "20261218-130100").unwrap();
        assert_eq!(s.get("upscaler"), "fsr quality", "undo is exact");
        assert_eq!(s.get("frame_generation"), "off", "undo is exact");
        assert_eq!(s.get("stream_log"), "off", "undo is exact");
        assert_eq!(s.get("draw_packets"), "shadow", "undo is exact");
        assert_eq!(s.get("heap_delta"), "shadow", "undo is exact");
        let _ = std::fs::remove_dir_all(ini.parent().unwrap());
    }

    #[test]
    fn export_import_round_trip_keeps_folders_out() {
        let ini = scratch("export-import");
        let mut s = Settings::default();
        s.set("game_dir", "D:\\Games\\Title");
        s.set("amd_neural", "on");
        s.set("amd_neural_fg", "6x");
        let path = ini.parent().unwrap().join("bigbig-settings.ini");
        export_to(&path, &s).unwrap();
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("amd_neural_fg = 6x"), "{text}");
        assert!(!text.contains("game_dir"), "folders never export: {text}");
        let mut other = Settings::default();
        other.set("game_dir", "E:\\Other");
        let backup = import_from(&ini, &mut other, &path, "20261217-220000").unwrap();
        assert_eq!(other.get("amd_neural_fg"), "6x");
        assert_eq!(other.get("game_dir"), "E:\\Other", "import never moves the install");
        assert!(backup.parent() == ini.parent());
        // Arquivo vazio/desconhecido: recusado sem mudar nada.
        std::fs::write(&path, "nada = 1\r\n").unwrap();
        assert!(import_from(&ini, &mut other, &path, "20261217-220001").is_err());
        assert_eq!(other.get("amd_neural_fg"), "6x");
        let _ = std::fs::remove_dir_all(ini.parent().unwrap());
    }
}
