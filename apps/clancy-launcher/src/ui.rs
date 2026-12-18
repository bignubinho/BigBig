//! The BIGBIG window, Jaxe-style shell in BIGBIG colours: a left sidebar
//! (Jogar, Graficos, Detalhe, Geracao de quadros, Neural, Frame Warp,
//! Controles, Mods, Sistema, Ferramentas, Novidades, Correcoes, Avancado),
//! a right inspector that is always visible (state, effective summary, what
//! this section does) and one bottom bar with the single PLAY. The views
//! sit on the ten functional pages underneath (a view is a page plus a
//! section kept inside `last_tab`), so page ids, Ctrl+1..9 and `--page`
//! never renumber.
//! and the work behind them (the downloads, the installs) on threads of their own so
//! that the window is never held. The eight functional pages underneath keep their ids,
//! shortcuts and settings; only their grouping and presentation are reorganised. The
//! header checks the BIGBIG repository's releases on open (never the upstream Clancy).
//! The look is a starting-grid cockpit: three graphite surfaces, one dominant
//! solid-pink PLAY in a wide dock whose state seal answers "ready or what is
//! missing" in seconds, and neon with a fixed meaning (pink = action/selection,
//! orange = LivePix/alert, blue = information/ready). The crash dialog speaks
//! human first and keeps the technical detail folded away.
//! The Inicio area opens with a This PC readiness block (card, screen, RAM and the
//! commit limit, with the memory fix, the logs zip and the A/B comparator one click
//! away), every area carries a search over the options (the F10 catalogue included
//! once it is loaded), and the choices changed since the window opened are listed
//! with a restore, so nothing is changed blind.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Align, Align2, Color32, CornerRadius, FontFamily, FontId, Layout, Rect, RichText, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::paths::{self, Ask, GameExe, Kind, Root};
use crate::settings::Settings;
use crate::system::{self, Hardware, RES_SIZES};
use crate::texts::{Lang, fmt, text};
use crate::services::Progress;
use crate::{ab_compare, amdneural, cachesize, deps, donors, fgpick, mods, optiscaler, options, play, preflight, profiles, services, update};

mod ui_colors {
    use eframe::egui::Color32;
    // Three graphite surfaces and neon with a fixed meaning: pink
    // #FF3D7F is action/selection (PLAY, active tab, switch, slider,
    // focus), orange #FF8A3D is LivePix and warm alert (something
    // missing, last crash), blue #3DA9FF is information/ready. The
    // gradient lives only in the brand mark; PLAY is solid pink.
    pub const BASE: Color32 = Color32::from_rgb(16, 19, 24); // #101318
    pub const SIDE: Color32 = Color32::from_rgb(23, 28, 36); // #171C24
    pub const PAGE: Color32 = Color32::from_rgb(16, 19, 24);
    pub const CARD: Color32 = Color32::from_rgb(23, 28, 36);
    pub const ELEVATED: Color32 = Color32::from_rgb(31, 38, 50); // #1F2632
    pub const BORDER: Color32 = Color32::from_rgb(46, 56, 71); // #2E3847
    pub const BORDER_STRONG: Color32 = Color32::from_rgb(61, 74, 94);
    pub const FIELD: Color32 = Color32::from_rgb(31, 38, 50);
    pub const FIELD_HOVER: Color32 = Color32::from_rgb(39, 47, 62);
    pub const FIELD_DOWN: Color32 = Color32::from_rgb(23, 28, 36);
    pub const FIELD_OFF: Color32 = Color32::from_rgb(23, 28, 36);
    pub const TEXT: Color32 = Color32::from_rgb(242, 245, 249); // #F2F5F9
    pub const SUB: Color32 = Color32::from_rgb(184, 194, 209); // #B8C2D1
    pub const DIM: Color32 = Color32::from_rgb(147, 161, 181); // #93A1B5, the muted floor
    pub const WHITE: Color32 = Color32::from_rgb(255, 255, 255);
    pub const ACCENT: Color32 = Color32::from_rgb(255, 61, 127); // #FF3D7F
    // Filled pink under white text is one step darker than the neon:
    // white on #FF3D7F is 3.37:1 (large text only), so a normal-size
    // primary label would fail WCAG AA 4.5:1. The neon stays for
    // borders, icons, focus and selection, where it clears 4.5:1 on
    // the canvas; these fills clear 4.5:1 under white in every state.
    pub const ACCENT_FILL: Color32 = Color32::from_rgb(214, 51, 108); // #D6336C, 4.62:1
    pub const ACCENT_FILL_HOVER: Color32 = Color32::from_rgb(220, 46, 107); // #DC2E6B, 4.52:1
    pub const ACCENT_FILL_DOWN: Color32 = Color32::from_rgb(194, 37, 92); // #C2255C, 5.66:1
    pub const PINK_SOFT: Color32 = ACCENT;
    pub const NEON_PINK: Color32 = PINK_SOFT;
    pub const NEON_ORANGE: Color32 = Color32::from_rgb(255, 138, 61); // #FF8A3D
    pub const NEON_BLUE: Color32 = Color32::from_rgb(61, 169, 255); // #3DA9FF
    pub const NAV_SEL: Color32 = Color32::from_rgb(74, 30, 51); // pink tint
    pub const NAV_HOVER: Color32 = Color32::from_rgb(31, 38, 50);
    pub const FOCUS: Color32 = NEON_PINK;
    pub const GOOD: Color32 = NEON_BLUE;
    pub const WARN: Color32 = NEON_ORANGE;
    pub const BAD: Color32 = NEON_ORANGE;
    pub const OFF: Color32 = Color32::from_rgb(31, 38, 50);
    pub const SELECTION: Color32 = Color32::from_rgb(74, 30, 51);
    pub const BLUE_TINT: Color32 = Color32::from_rgb(22, 40, 61);
    pub const ORANGE_TINT: Color32 = Color32::from_rgb(56, 36, 22);
    // Gradient stops for the brand mark only: pink to orange to blue,
    // bridged through violet so orange never muddies into blue.
    pub const GRAD_PINK: Color32 = Color32::from_rgb(255, 61, 127);
    pub const GRAD_ORANGE: Color32 = Color32::from_rgb(255, 138, 61);
    pub const GRAD_VIOLET: Color32 = Color32::from_rgb(124, 77, 255);
    pub const GRAD_BLUE: Color32 = Color32::from_rgb(61, 169, 255);
    // V4.05 PLAY gradient, orange to pink (the reference pattern, our
    // colours): white 22px semibold on #E85D26 is 3.49:1 and on
    // #D81B6A is 4.90:1, both over the 3:1 large-text floor.
    pub const PLAY_GRAD_A: Color32 = Color32::from_rgb(232, 93, 38); // #E85D26
    pub const PLAY_GRAD_B: Color32 = Color32::from_rgb(216, 27, 106); // #D81B6A
    // Nav pills carry normal-size text, so their gradient is one step
    // darker: white on #BE4A18 is 5.02:1, on #C2185B 5.87:1 (AA).
    pub const NAV_GRAD_A: Color32 = Color32::from_rgb(190, 74, 24); // #BE4A18
    pub const NAV_GRAD_B: Color32 = Color32::from_rgb(194, 24, 91); // #C2185B
    pub const CYAN: Color32 = Color32::from_rgb(56, 189, 248); // #38BDF8, ready/active edge
}
use ui_colors as c;

/// Motion with a job (ui-animation): state feedback only, never decoration.
/// Routine UI stays under 300ms; hover is instant (high frequency), the
/// switch knob and the tab indicator travel briefly so the eye can follow
/// the state change. Press feedback is immediate (fill change at 0ms).
mod motion {
    /// Switch knob travel / tab indicator settle.
    pub const STATE: f32 = 0.16;
    /// Ease-out cubic: fast start, soft landing (never ease-in for UI,
    /// which lags the user's action and reads as sluggish).
    pub fn ease_out(t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }
    /// Windows' own "animate controls" switch (SPI_GETCLIENTAREAANIMATION):
    /// off means the user asked for reduced motion, so state changes land
    /// instantly instead of travelling. Read once; the launcher is short
    /// lived and the setting changes in Windows, not here.
    pub fn reduced() -> bool {
        use std::sync::OnceLock;
        static REDUCED: OnceLock<bool> = OnceLock::new();
        *REDUCED.get_or_init(|| {
            #[cfg(windows)]
            {
                use windows_sys::Win32::UI::WindowsAndMessaging::{
                    SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
                };
                let mut enabled: i32 = 1;
                let ok = unsafe {
                    SystemParametersInfoW(
                        SPI_GETCLIENTAREAANIMATION,
                        0,
                        &mut enabled as *mut i32 as *mut core::ffi::c_void,
                        0,
                    )
                };
                ok != 0 && enabled == 0
            }
            #[cfg(not(windows))]
            {
                false
            }
        })
    }
    /// Duration for a state travel, honouring reduced motion.
    pub fn state_secs() -> f32 {
        if reduced() { 0.0 } else { STATE }
    }
    /// V4.05 entrance: one orchestrated stagger on open (hero, then
    /// Quality cards 40ms apart, then the readiness strip), 260ms
    /// each, ease-out, never blocking input -- hit rects are final
    /// from frame 0, only paint travels. Reduced motion lands at 1.
    pub const ENTER: f32 = 0.26;
    pub const STAGGER: f32 = 0.04;
    pub fn enter_t(elapsed: f32, delay: f32, reduced_motion: bool) -> f32 {
        if reduced_motion {
            return 1.0;
        }
        ease_out((elapsed - delay) / ENTER)
    }
}

/// Point sizes of `launcher.ps1` as pixels at 96 DPI (egui scales by the screen's own).
fn pt(points: f32) -> f32 {
    points * 96.0 / 72.0
}
/// Segoe UI Semibold at `px` pixels: headings, nav, buttons.
fn semi(px: f32) -> FontId {
    FontId::new(px, FontFamily::Name("semibold".into()))
}
fn body() -> FontId {
    FontId::new(14.0, FontFamily::Proportional)
}
fn title_font() -> FontId {
    semi(15.0)
}
fn desc() -> FontId {
    FontId::new(13.5, FontFamily::Proportional)
}
fn small() -> FontId {
    FontId::new(12.5, FontFamily::Proportional)
}
fn strong() -> FontId {
    semi(13.5)
}
fn icon(points: f32) -> FontId {
    FontId::new(pt(points), FontFamily::Name("icons".into()))
}

/// The nine functional pages underneath the areas: id, text key, glyph. Their ids are
/// what `last_tab` stores and Ctrl+1..9 reaches, so they never change with the layout.
/// V4.26: the AMD page joins at the end (index 8), so no existing index moves.
const PAGES: [(&str, &str, char); 10] = [
    ("game", "tab_game", '\u{E7FC}'),
    ("display", "tab_display", '\u{E7F4}'),
    ("quality", "tab_quality", '\u{E91B}'),
    ("controls", "tab_controls", '\u{E962}'),
    ("options", "tab_options", '\u{E713}'),
    ("advanced", "tab_advanced", '\u{E9E9}'),
    ("mods", "tab_mods", '\u{EA86}'),
    ("tools", "tab_tools", '\u{E90F}'),
    ("amd", "tab_amd", '\u{E950}'),
    // V4.27: Fixes/Changelog/switch guide under Suporte (no new pill).
    ("fixes", "tab_fixes", '\u{E90F}'),
];

/// The sidebar views (Jaxe order, BIGBIG words): id, label key, description
/// key, glyph, functional page, section inside that page. A view never
/// renumbers a page: `last_tab` keeps the page id and gains `:section`
/// only where a page carries two views (quality = Detalhe/Geracao,
/// game = Jogar/Sistema, fixes = Correcoes/Novidades/Frame Warp).
const SIDEBAR: [(&str, &str, &str, char, usize, &str); 13] = [
    ("play", "nav_play", "nav_play_desc", '\u{E7FC}', 0, ""),
    ("graphics", "nav_graphics", "nav_graphics_desc", '\u{E7F4}', 1, ""),
    ("detail", "grp_detail", "nav_detail_desc", '\u{E91B}', 2, ""),
    ("fg", "grp_fg_tools", "nav_fg_desc", '\u{E916}', 2, "fg"),
    ("neural", "nav_neural", "nav_neural_desc", '\u{E950}', 8, ""),
    ("warp", "nav_warp", "nav_warp_desc", '\u{E7C1}', 9, "warp"),
    ("controls", "area_drive", "area_drive_desc", '\u{E962}', 3, ""),
    ("mods", "tab_mods", "area_workshop_desc", '\u{EA86}', 6, ""),
    ("system", "nav_system", "nav_system_desc", '\u{E713}', 0, "system"),
    ("tools", "tab_tools", "nav_tools_desc", '\u{E90F}', 7, ""),
    ("news", "grp_changelog", "nav_news_desc", '\u{E8F1}', 9, "news"),
    ("fixes", "tab_fixes", "nav_fixes_desc", '\u{E90F}', 9, ""),
    ("advanced", "tab_advanced", "area_advanced_desc", '\u{E9E9}', 5, ""),
];

/// The section Ctrl+1..9 and `--page` land on for a page: its first
/// sidebar view, so the old shortcuts keep their meaning.
fn default_section(page: usize) -> &'static str {
    // Page 9's first sidebar row is Frame Warp, but an old
    // `last_tab = fixes` (and `--page 9`) means Correcoes.
    if page == 9 {
        return "";
    }
    SIDEBAR.iter().find(|v| v.4 == page).map_or("", |v| v.5)
}

/// Whether `section` is a real view of `page`.
fn valid_section(page: usize, section: &str) -> bool {
    SIDEBAR.iter().any(|v| v.4 == page && v.5 == section)
}

/// The sidebar row a (page, section) pair shows as active.
fn view_of(page: usize, section: &str) -> usize {
    if page == 4 {
        // F10 options ride in the Controles view (Ctrl+5 lands there).
        return SIDEBAR.iter().position(|v| v.0 == "controls").unwrap_or(0);
    }
    SIDEBAR
        .iter()
        .position(|v| v.4 == page && v.5 == section)
        .unwrap_or_else(|| SIDEBAR.iter().position(|v| v.4 == page).unwrap_or(0))
}

/// `last_tab` as stored: the page id, plus `:section` when the view is
/// not the page's first. Old values (`display`, `amd`) parse unchanged.
fn last_tab_value(page: usize, section: &str) -> String {
    if section.is_empty() {
        PAGES[page].0.to_owned()
    } else {
        format!("{}:{section}", PAGES[page].0)
    }
}

fn parse_last_tab(value: &str) -> (usize, &'static str) {
    let (id, section) = value.split_once(':').unwrap_or((value, ""));
    let page = PAGES.iter().position(|p| p.0 == id).unwrap_or(0);
    let section = SIDEBAR
        .iter()
        .find(|v| v.4 == page && v.5 == section)
        .map_or_else(|| default_section(page), |v| v.5);
    (page, section)
}

/// The options the search can find: title text key, functional page and
/// section (the sidebar view) each one lives on. The F10 catalogue's own
/// options join these at run time once the catalogue is loaded (the
/// Controles view); a result only ever navigates, it changes nothing.
const SEARCH_INDEX: &[(&str, usize, &str)] = &[
    ("reco", 0, ""), ("t_prepare", 0, ""), ("game_folder", 0, ""), ("console", 0, ""),
    ("game_language", 0, "system"), ("prompts", 0, "system"), ("skip_intro", 0, "system"), ("window", 1, ""),
    ("monitor", 1, ""), ("resolution", 1, ""), ("screen", 1, ""), ("rate", 1, ""),
    ("vsync", 1, ""), ("pacing", 2, "fg"), ("hdr", 1, ""), ("upscaler", 1, ""),
    ("fsr_version", 1, ""), ("sharpening", 1, ""), ("framegen", 2, "fg"), ("fg_backend", 2, "fg"), ("amd_dynamic_mfg", 2, "fg"), ("amd_mfg_target", 2, "fg"),
    ("texture", 2, ""), ("budget", 2, ""), ("upgrades", 2, ""), ("dens_crowd", 2, ""),
    ("dens_traffic", 2, ""), ("ultra", 2, ""), ("input", 3, ""), ("first_person", 3, ""),
    ("sens", 3, ""), ("invert", 3, ""), ("triggers", 3, ""), ("sdl", 3, ""),
    ("tab_options", 3, ""), ("perf", 5, ""), ("metrics", 5, ""), ("audio_lock", 5, ""),
    ("weather", 5, ""), ("rt_omm", 5, ""), ("wait", 5, ""), ("prio", 5, ""),
    ("mmcss", 5, ""), ("extra_title", 5, ""), ("cell_drain_extra", 5, ""), ("cell_diag", 5, ""),
    ("cell_detile_joblist", 5, ""), ("cell_detile_group", 5, ""), ("cell_heap_kernel", 5, ""), ("cell_heap_kernel_emit", 5, ""),
    ("cell_detile_small", 5, ""), ("cell_heap_k2", 5, ""), ("cell_prebind_compute", 5, ""), ("cell_gpu_times", 5, ""),
    ("cell_f16_native", 5, ""), ("cell_detile_lds", 5, ""), ("cell_heap_hold_move", 5, ""), ("cell_heap_resolve_no_clone", 5, ""),
    ("cell_heap_checksum_once", 5, ""), ("cell_wide_left_atomic", 5, ""), ("cell_card_compare_tree", 5, ""), ("cell_card_fetch_one_barrier", 5, ""),
    ("cell_card_state_hoist", 5, ""), ("cell_shader_opt_scan", 5, ""), ("cell_shader_licm_probe", 5, ""), ("cell_recording_order", 5, ""),
    ("cell_recording_boost", 5, ""), ("cell_stream_pool_12g", 5, ""), ("cell_xma_simd", 5, ""), ("cell_hybrid_um_shadow", 5, ""),
    ("cell_barrier_batch", 5, ""), ("cell_slab_reuse", 5, ""), ("cell_async_log", 5, ""), ("cell_heap_compare_sample", 5, ""),
    ("cell_card_before_lazy", 5, ""), ("cell_send_early_out", 5, ""), ("cell_pipeline4", 5, ""), ("cell_drain_carry", 5, ""),
    ("cell_recording_time_sample", 5, ""), ("cell_vram_governor_enforce", 5, ""), ("cell_denoiser_raw", 5, ""), ("cell_quality_shadows", 2, ""),
    ("cell_quality_rt", 2, ""), ("cell_quality_reflection", 2, ""), ("cell_rt_no_hits", 5, ""), ("cell_thin_empty_skip", 5, ""),
    ("cell_dispatch_clamp", 5, ""), ("cell_made_ready", 5, ""), ("cell_mips_visible_prio", 5, ""), ("cell_mips_expected_boost", 5, ""),
    ("cell_mips_take_unlocked", 5, ""), ("cell_reaper_batch", 5, ""), ("cell_pace_precise", 5, ""), ("cell_card_compare_merge_runs", 5, ""),
    ("cell_antiflash_count", 5, ""), ("cell_compiler_guard", 5, ""), ("cell_mip_bias", 5, ""), ("cell_zlib_store", 5, ""),
    ("cell_no_shader_replace", 5, ""), ("cell_texture_distance_high_mat", 5, ""), ("cell_ds_yield", 5, ""), ("cell_inflate_libdeflate", 5, ""),
    ("cell_ds_tex_prio", 5, ""), ("cell_landing_prio", 5, ""), ("cell_ds_priority", 5, ""), ("cell_dred_diag", 5, ""), ("cell_queue_why_stats", 5, ""), ("cell_cull_suspect_stats", 5, ""),
    ("cell_tex_time_to_visible", 5, ""), ("cell_heap_hold_vec_shadow", 5, ""), ("cell_queue_ram_stats", 5, ""), ("cell_fast_bcpack", 5, ""),
    ("cell_async_saves", 5, ""), ("cell_kept_mips", 5, ""), ("cell_pipeline_reuse_diag", 5, ""), ("cell_pipeline_cache_carry", 5, ""),
    ("cell_session_report", 5, ""), ("cell_route_index", 5, ""), ("cell_route_warm", 5, ""), ("cell_pressure_governor", 5, ""),
    ("cell_pass_submit_census", 5, ""), ("cell_detile_bytes", 5, ""), ("cell_submit_coalesce", 5, ""), ("cell_submit_ahead", 5, ""),
    ("cell_shader_census", 5, ""), ("cell_audio_decode", 5, ""), ("cell_ds_cache_gb", 5, ""), ("cell_heap_batch_resolve", 5, ""),
    ("cell_dropped_reason_stats", 5, ""), ("cell_join_wait_stats", 5, ""), ("cell_barrier_dedup_conditional", 5, ""), ("cell_route_lru_sampled", 5, ""),
    ("cell_tex_footprint_cache", 5, ""), ("cell_ds_store_reserve", 5, ""), ("cell_empty_list_stats", 5, ""), ("cell_fsr_barrier_stats", 5, ""),
    ("cell_tlas_reuse_stats", 5, ""), ("cell_heap_delta", 5, ""), ("cell_gpu_crash_guard", 5, ""), ("amd_neural", 8, ""), ("amd_neural_fg", 2, "fg"),
    ("cell_stream_log", 5, ""), ("cell_draw_packets", 5, ""), ("cell_draw_times", 5, ""), ("cell_show_last_session", 5, ""),
    ("cell_night_window_barrier", 5, ""), ("cell_kept_lru2", 5, ""), ("cell_vram_other_warn", 5, ""),
    ("amd_neural_preset", 8, ""), ("amd_neural_runtime", 8, ""), ("amd_neural_passes", 8, ""), ("amd_neural_scale", 8, ""),
    ("amd_weights", 8, ""), ("fsr_fg_pacing", 2, "fg"), ("detail_lod", 2, ""), ("detail_post", 2, ""),
    ("tab_fixes", 9, ""), ("grp_changelog", 9, "news"), ("grp_switches", 9, "news"), ("grp_export", 9, "news"),
    ("amd_suite", 8, ""), ("amd_antilag", 2, "fg"), ("aniso16", 2, ""), ("amd_texdist", 2, ""),
    ("cell_lens_prepass_skip", 2, ""), ("cell_fsr_fg_proxy", 2, "fg"), ("cell_rt_reduced", 2, ""), ("mods_load", 6, ""),
    ("store_ultimate", 6, ""), ("store_vice_city", 6, ""), ("spotify_title", 6, ""), ("os_title", 2, "fg"),
    ("t_ab", 7, ""), ("t_zip", 7, ""), ("t_logs", 7, ""), ("t_cache", 7, ""),
    ("save_backup", 7, ""), ("mem_check", 9, ""), ("preset_title", 0, ""), ("t_update", 7, ""),
    ("donate", 7, ""), ("t_reset", 0, "system"), ("t_preflight", 7, ""), ("nav_warp", 9, "warp"),
    ("warp_on", 9, "warp"), ("warp_edge", 9, "warp"), ("nav_system", 0, "system"), ("nav_neural", 8, ""),
    ("amd_get_missing", 8, ""), ("fg_suite_missing", 2, "fg"), ("grp_profiles", 0, ""), ("check_updates", 0, "system"),
];

/// A label or query folded for searching: lower case, accents dropped, so
/// `grafico` finds "Grafico" with its accent and `textura` the texture options.
fn search_fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        for c in c.to_lowercase() {
            out.push_str(match c {
                '\u{e0}'..='\u{e5}' => "a",
                '\u{e8}'..='\u{eb}' => "e",
                '\u{ec}'..='\u{ef}' => "i",
                '\u{f2}'..='\u{f6}' => "o",
                '\u{f9}'..='\u{fc}' => "u",
                '\u{e7}' => "c",
                '\u{f1}' => "n",
                '\u{fd}' | '\u{ff}' => "y",
                '\u{df}' => "ss",
                _ => {
                    out.push(c);
                    continue;
                }
            });
        }
    }
    out
}

/// The entries (label, page) a query matches, in index order; an empty query
/// matches nothing (the search shows no list until something is typed).
fn search_filter(entries: &[(String, usize, &'static str)], query: &str) -> Vec<usize> {
    let q = search_fold(query.trim());
    if q.is_empty() {
        return Vec::new();
    }
    entries
        .iter()
        .enumerate()
        .filter(|(_, (label, _, _))| search_fold(label).contains(&q))
        .map(|(i, _)| i)
        .collect()
}

/// The system fonts the launcher draws with (Segoe UI and Segoe's icons), egui's own
/// where one is missing; with `cjk`, Windows' Chinese fonts (Microsoft YaHei, JhengHei) behind
/// them, for the Chinese texts (Segoe UI has no Han characters). Loaded only then: 20 MB and more.
pub fn fonts(ctx: &egui::Context, cjk: bool) {
    let mut defs = egui::FontDefinitions::default();
    let dir = std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into())).join("Fonts");
    let mut load = |name: &str, files: &[&str]| -> bool {
        for f in files {
            if let Ok(bytes) = std::fs::read(dir.join(f)) {
                defs.font_data.insert(name.to_owned(), Arc::new(egui::FontData::from_owned(bytes)));
                return true;
            }
        }
        false
    };
    let ui = load("segoe", &["segoeui.ttf"]);
    let semi = load("segoe-semibold", &["seguisb.ttf"]);
    let icons = load("icons", &["SegoeIcons.ttf", "segmdl2.ttf"]);
    let mut fallback: Vec<String> = defs.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    if cjk {
        for (name, files) in [("jhenghei", ["msjh.ttc", "msjh.ttf"]), ("yahei", ["msyh.ttc", "msyh.ttf"])] {
            if load(name, &files) {
                fallback.insert(0, name.to_owned());
            }
        }
    }
    let with = |first: &[&str]| -> Vec<String> { first.iter().map(|s| (*s).to_owned()).chain(fallback.iter().cloned()).collect() };
    if ui {
        defs.families.insert(FontFamily::Proportional, with(&["segoe"]));
    }
    let semibold = if semi { with(&["segoe-semibold", "segoe"]) } else { with(&["segoe"]) };
    defs.families.insert(FontFamily::Name("semibold".into()), semibold);
    defs.families.insert(FontFamily::Name("icons".into()), if icons { with(&["icons"]) } else { fallback.clone() });
    ctx.set_fonts(defs);
}

/// The dark style: the window's colours on egui's widgets (text fields, lists, scroll bars).
pub fn style(ctx: &egui::Context) {
    ctx.global_style_mut(|s| {
        let v = &mut s.visuals;
        *v = egui::Visuals::dark();
        v.panel_fill = c::PAGE;
        v.window_fill = c::ELEVATED;
        v.faint_bg_color = c::CARD;
        v.extreme_bg_color = c::BASE;
        v.override_text_color = Some(c::TEXT);
        v.hyperlink_color = c::NEON_BLUE;
        v.warn_fg_color = c::WARN;
        v.error_fg_color = c::BAD;
        v.selection.bg_fill = c::SELECTION;
        v.selection.stroke = Stroke::new(1.0, c::NEON_PINK);
        v.widgets.noninteractive.bg_fill = c::CARD;
        v.widgets.noninteractive.weak_bg_fill = c::CARD;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, c::BORDER);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, c::TEXT);
        v.widgets.noninteractive.corner_radius = CornerRadius::same(10);
        v.widgets.inactive.weak_bg_fill = c::FIELD;
        v.widgets.inactive.bg_fill = c::FIELD;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, c::BORDER);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, c::TEXT);
        v.widgets.inactive.corner_radius = CornerRadius::same(10);
        v.widgets.hovered.weak_bg_fill = c::FIELD_HOVER;
        v.widgets.hovered.bg_fill = c::FIELD_HOVER;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, c::BORDER_STRONG);
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, c::TEXT);
        v.widgets.hovered.corner_radius = CornerRadius::same(10);
        v.widgets.active.weak_bg_fill = c::FIELD_DOWN;
        v.widgets.active.bg_fill = c::FIELD_DOWN;
        v.widgets.active.bg_stroke = Stroke::new(1.5, c::FOCUS);
        v.widgets.active.fg_stroke = Stroke::new(1.0, c::TEXT);
        v.widgets.active.corner_radius = CornerRadius::same(10);
        v.widgets.open.weak_bg_fill = c::FIELD;
        v.widgets.open.bg_fill = c::FIELD;
        v.widgets.open.bg_stroke = Stroke::new(1.5, c::FOCUS);
        v.widgets.open.fg_stroke = Stroke::new(1.0, c::TEXT);
        v.widgets.open.corner_radius = CornerRadius::same(10);
        s.spacing.item_spacing = vec2(8.0, 8.0);
        s.spacing.button_padding = vec2(16.0, 8.0);
        s.spacing.interact_size = vec2(40.0, 38.0);
        s.text_styles.insert(egui::TextStyle::Heading, semi(20.0));
        s.text_styles.insert(egui::TextStyle::Body, body());
        s.text_styles.insert(egui::TextStyle::Button, semi(14.0));
        s.text_styles.insert(egui::TextStyle::Small, small());
    });
}

/// The window's title bar dark, its caption the header's colour (Windows 10 20H1 and later).
fn dark_title_bar() {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumThreadWindows, IsWindowVisible};
    unsafe extern "system" fn each(hwnd: HWND, _: LPARAM) -> windows_sys::core::BOOL {
        // SAFETY: a window of this thread; attributes of four bytes.
        unsafe {
            if IsWindowVisible(hwnd) != 0 {
                let on: u32 = 1;
                if DwmSetWindowAttribute(hwnd, 20, (&raw const on).cast(), 4) != 0 {
                    DwmSetWindowAttribute(hwnd, 19, (&raw const on).cast(), 4);
                }
                let caption: u32 = 0x0018_1310; // BASE #101318 in BGR
                DwmSetWindowAttribute(hwnd, 35, (&raw const caption).cast(), 4);
            }
        }
        1
    }
    // SAFETY: the windows of this thread, each given to `each`.
    unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(each), 0) };
}

enum Work {
    Deps(Vec<deps::Set>),
    /// "Preparar shaders": the listed pipelines made without the game
    /// (`play::prepare_pipelines`), cancellable from its card.
    Prepare,
    /// The shader cache's contents moved from the first folder into the second.
    MoveCache(PathBuf, PathBuf),
    /// OptiScaler (or MFG Unlocker) installed in `bin`; NVIDIA Streamline fetched first (`true`).
    OptiScaler(optiscaler::Part, bool),
    /// External AMDNR packages downloaded into `amdnr\` (the AMD tab's
    /// buttons only, never at Play): suite/mochi/launcher ids.
    AmdNeural(Vec<String>),
}

struct Task {
    work: Work,
    progress: Progress,
    done: Receiver<Result<Vec<String>, String>>,
}

/// What an answer leads to.
enum Then {
    Nothing,
    /// The DLLs of a new folder.
    Deps(Vec<deps::Set>),
    /// The saves of a folder beside, copied in (`Some`) or declined.
    Saves(Option<PathBuf>),
    /// The saves of a folder chosen on the Tools page (a [`play::saves_source`]) put in place
    /// of these, which are backed up first.
    ImportSaves(PathBuf),
    /// The last crash, reported (its crash and its time as shown).
    Report(services::Crash, String),
    /// The suggestion's changes, applied.
    Reco(Vec<(&'static str, String)>),
    /// PLAY again from its check number `n` (see [`App::play`]).
    Play(u8),
    /// This folder's game left running (`pids`), ended; then PLAY goes on.
    EndGame(Vec<u32>),
    /// This folder's running game (`pids`) ended, from the End game button.
    EndOnly(Vec<u32>),
    /// NVIDIA's shader heap: its file shown (true) or declined; then PLAY goes on.
    NvHeap(bool),
    /// The shader cache's folder emptied.
    /// The cache folder to clear, and the folders it must never be
    /// (the install/home and the game folder): `services::clear_cache`
    /// revalidates both at deletion time.
    ClearCache(PathBuf, Vec<PathBuf>),
    /// The pipeline folders of other drivers or cards removed (the cache folder, and the
    /// folders the measurement named; `cachesize::remove_old` revalidates each path).
    RemoveOld(PathBuf, Vec<PathBuf>),
    /// Removing them declined at this size (MiB): not offered again before they grow 2 GB more.
    DeclineOld(u64),
    /// The driver's own shader caches emptied (AMD DxcCache/DxCache, NVIDIA DXCache).
    ClearDriver(Vec<PathBuf>),
    /// The shader cache's contents moved to the folder just chosen.
    MoveCache(PathBuf, PathBuf),
    Reset,
    /// Windows' Performance Options opened (its Advanced tab has the page file).
    VirtualMemory,
    /// OptiScaler (or MFG Unlocker) downloaded and installed (the Mods page).
    OptiScaler(optiscaler::Part),
    /// External AMDNR packages downloaded (the AMD tab, asked first).
    AmdNeural(Vec<String>),
    /// The author's program opened, at the player's click only and
    /// after its pinned hash is checked again (never by us alone).
    OpenAuthorLauncher,
    /// The exported settings file beside the launcher, imported.
    ImportSettings,
    /// A newer BIGBIG release, downloaded and installed over this folder.
    Update(update::Release),
    /// The kept previous version, restored over this folder (one click
    /// back; the version left is kept in its place).
    Rollback,
    /// A previewed preflight snapshot, written as previewed.
    PreflightSave(preflight::Snapshot),
    /// A configuration profile saved over one of the same name.
    SaveProfile(String),
    /// A configuration profile applied (the game closed, checked again).
    ApplyProfile(String),
    /// A built-in V3 engine preset applied (the game closed, checked again).
    ApplyPreset(String),
    /// A V4.04 image preset applied (the game closed, checked again).
    ApplyImagePreset(String),
    /// The last preset application undone from its backup.
    UndoPreset(PathBuf),
    /// A configuration profile deleted.
    DeleteProfile(String),
    /// The choices as the window opened, put back (the session diff's restore).
    RestoreSession,
}

/// What the update thread answers: a check (and whether Diego asked for it, so
/// its result is said out loud; the check on open is silent unless there is a
/// newer release, which the header button then offers), or an install.
enum UpdMsg {
    Checked(Result<Option<update::Release>, String>, bool),
    Applied(Result<String, String>),
    /// The versions catalog, asked for from the update card.
    Catalog(Result<Vec<update::Release>, String>),
    /// A rollback finished: the version restored.
    RolledBack(Result<String, String>),
}

/// Slow file work off the window's thread (the logs' zip, clearing the
/// shader cache): the window used to freeze until it finished.
enum BgMsg {
    Zip(bool),
    /// The cache clear finished: whether it ran (a refused folder
    /// deleted nothing and is said, not silently "cleared").
    Cleared(bool),
    /// A preflight collected and redacted, for the preview question:
    /// nothing is written until the player says yes to this text.
    PreflightPreview(Result<preflight::Snapshot, String>),
}

/// A shader-cache cleanup off the window's thread (Suporte/Apoio): deleting gigabytes of
/// small files must not freeze the window.
enum CleanMsg {
    /// Old pipeline folders removed: MiB they held, and how many stayed (refused or in use).
    OldRemoved(u64, usize),
    /// The driver's caches emptied: how many folders were refused or kept entries in use.
    DriverCleared(usize),
}

/// A question or a note, shown in the launcher's own window. Not Windows' message box:
/// called inside a frame, its box never showed (it waits for an idle queue the window's paint
/// never leaves) while it held the window, so that nothing took a click.
struct Dialog {
    text: String,
    kind: Kind,
    ask: Ask,
    yes: Then,
    no: Then,
    /// A human title over the text (the crash dialog); none for plain notes.
    title: Option<String>,
    /// Technical detail kept folded away under the human text.
    detail: Option<String>,
    /// Button words that name the action, instead of a bare Yes/No.
    yes_label: Option<String>,
    no_label: Option<String>,
}

pub struct App {
    root: Root,
    lang: Lang,
    s: Settings,
    saved: Settings,
    /// The choices as the window opened (after the F10 sync): the session
    /// diff is measured against these, and its restore puts them back.
    session_start: Settings,
    /// The option search typed in the hero (every area).
    search: String,
    /// The switch-guide filter typed on the Fixes page.
    switch_query: String,
    /// The A/B comparator asked for from Inicio: scroll to it in Suporte/Apoio.
    goto_ab: bool,
    /// The memory warning as last judged, and the language it was judged in
    /// (the registry and the drives are not read every frame).
    mem_cache: Option<(Lang, Option<(String, bool)>)>,
    has_nvidia: bool,
    has_intel_mfg: bool,
    hw: Option<Hardware>,
    hw_rx: Option<Receiver<Hardware>>,
    page: usize,
    /// The section inside `page` the sidebar view shows (see SIDEBAR);
    /// persisted inside `last_tab`, never a key of its own.
    section: &'static str,
    /// AMD suite status as last read (sidebar badges + inspector do
    /// not touch the disk every frame); refreshed every few seconds.
    amd_cache: Option<(std::time::Instant, amdneural::Status)>,
    /// V4.34 display-only IO caches (2 s, `system::io_cache_fresh`):
    /// the ready state inspector/bar/hero paint, keyed by the game
    /// folder, and the Graphics page's backend files + settings.ini
    /// warnings, keyed by the choices' fingerprint. PLAY and
    /// Prepare re-read fresh; nothing that starts the game rides
    /// on these.
    ok_cache: Option<(std::time::Instant, String, bool)>,
    gfx_cache: Option<(std::time::Instant, u64, bool, bool, bool, Vec<String>)>,
    /// When the window opened: the V4.05 entrance stagger clock (once
    /// per session, never re-run on returning to Inicio).
    opened_at: std::time::Instant,
    /// Smoothed hero parallax (-1..1 per axis), lerped toward the
    /// pointer so layers drift instead of jumping.
    hero_par: (f32, f32),
    /// When the view last changed: the short crossfade clock.
    area_changed_at: std::time::Instant,
    /// Layout bucket (view, narrow, short): crossing it resets the
    /// scroll to the top, so shrinking the window never leaves the
    /// hero title cut off under the top bar.
    scroll_bucket: (usize, bool, bool),
    frames: u32,
    task: Option<Task>,
    cache_mb: Option<u64>,
    reco_pending_first: bool,
    lang_arg: Option<String>,
    /// The questions and notes waiting, the first one shown.
    dialogs: VecDeque<Dialog>,
    /// The folder picker's answer, while it is open (on a thread of its own).
    /// A folder dialog's answer, and the setting it is for (`game_dir`, `cache_dir`).
    folder_rx: Option<(Receiver<Option<PathBuf>>, &'static str)>,
    /// When the power state was last read, and why Windows holds the PC back (`power_r_*`).
    power: (Option<std::time::Instant>, Option<&'static str>),
    /// When another program's card memory was last read, and the
    /// one over 1 GiB as `(program, GB)` (V4.29; read at most
    /// every 30 s, never every frame).
    vram_other: (Option<std::time::Instant>, Option<(String, String)>),
    /// The Mods page's list, read when the page is shown (again after a change or Refresh).
    mods_view: Option<ModsView>,
    /// The Game options page: what it shows, and the catalogue being asked for.
    opts: OptionsView,
    /// When this folder's running game was last looked for, and its processes (PLAY becomes
    /// End game while it runs).
    running: (Option<std::time::Instant>, Vec<u32>),
    /// Windows' GPU timeout as last read (`None` inside: not set, 2 s), and the answer of the
    /// Administrator run that changes it, while it runs (on a thread of its own).
    tdr: (Option<Option<u32>>, Option<Receiver<Option<u32>>>),
    /// The BIGBIG update: its thread's answer, a newer release waiting, and
    /// whether a check or an install is running.
    upd_rx: Option<Receiver<UpdMsg>>,
    upd: Option<update::Release>,
    /// The versions catalog as last fetched (`None`: not asked yet).
    upd_catalog: Option<Vec<update::Release>>,
    /// The kept previous version a rollback would restore, as last read.
    upd_previous: Option<String>,
    upd_busy: bool,
    /// Busy installing (not just checking): the header says so.
    upd_installing: bool,
    /// The install is swapping files (not just downloading): closing
    /// the window then would kill the swap midway, so it is refused
    /// until it ends. Set by the install thread's progress.
    upd_swapping: Arc<std::sync::atomic::AtomicBool>,
    /// The refused close was already explained once this install.
    upd_close_warned: bool,
    /// "Preparar shaders" asked to stop: its process is ended.
    prepare_cancel: Arc<std::sync::atomic::AtomicBool>,
    /// V4.21 prepare ETA samples (when, made, of).
    prepare_samples: Vec<(std::time::Instant, u64, u64)>,
    /// The refused close during a preparation was already explained
    /// once this run of it.
    prepare_close_warned: bool,
    /// The refused close during another task (deps, a cache move,
    /// OptiScaler) was already explained once this run of it.
    task_close_warned: bool,
    bg_rx: Option<Receiver<BgMsg>>,
    /// Whether `logs\preflight-latest.txt` is there to keep as the baseline.
    preflight_latest: bool,
    /// The top supporters (Suporte/Apoio), read once at start; empty while
    /// loading, when the list is not published yet, or when the network
    /// fails -- the section then simply says nobody to show yet.
    donors: Vec<donors::Donor>,
    donors_rx: Option<Receiver<Vec<donors::Donor>>>,
    /// The shader caches' sizes (Suporte/Apoio), and the threads measuring and cleaning them.
    cache_sizes: Option<cachesize::Sizes>,
    cache_sizes_rx: Option<Receiver<cachesize::Sizes>>,
    cache_clean_rx: Option<Receiver<CleanMsg>>,
    /// Removing the old pipeline folders was offered this session.
    old_offered: bool,
    /// The profile name being typed (Suporte/Apoio), and the saved
    /// profiles as last listed (`None`: list again, after a change).
    profile_name: String,
    profiles: Option<Vec<String>>,
    /// The backup of the last preset applied this session: the Undo
    /// button beside the presets restores it (never a dead button: it
    /// only shows while a backup exists).
    last_preset_backup: Option<PathBuf>,
    /// Native A/B metrics comparator state (`logs\metrics-*.csv`, Suporte/Apoio).
    ab_files: Vec<PathBuf>,
    ab_a: Option<usize>,
    ab_b: Option<usize>,
    ab_res_a: Option<Result<ab_compare::RunSummary, String>>,
    ab_res_b: Option<Result<ab_compare::RunSummary, String>>,
    ab_loaded: bool,
    /// V4.35 last-session card data: read once when the window
    /// opens and once when the game closes (running -> closed),
    /// never per frame.
    last_session: Option<ab_compare::LastSession>,
}

/// The Game options page's state: F10's catalogue (asked of `clancy.exe` once a language) and
/// the values of its files (read again every second, as F10 may change them while the game runs).
#[derive(Default)]
struct OptionsView {
    /// The catalogue of a language: `None` when `clancy.exe` gave none.
    cat: Option<(Lang, Option<options::Catalog>)>,
    rx: Option<(Lang, Receiver<Option<options::Catalog>>)>,
    files: Option<options::Files>,
    values: options::Values,
    read: Option<std::time::Instant>,
    tab: usize,
    error: Option<String>,
}

/// What the Mods page shows of the mods folders.
#[derive(Clone, Default)]
struct ModsView {
    dirs: Vec<PathBuf>,
    list: Vec<mods::Mod>,
    /// The mods the last game's `play.log` says did not load.
    failures: Vec<mods::Failure>,
    /// OptiScaler in `bin`, as the launcher installed it.
    opti: optiscaler::State,
    /// The optional SpotifyRadio mod as detected (loader, mod, config, source).
    radio: mods::RadioState,
}

impl App {
    pub fn new(root: Root, lang_arg: Option<String>, page_arg: Option<usize>) -> App {
        let first_open = !root.ini().is_file();
        let s = Settings::load(&root.ini());
        let lang = Self::lang_of(lang_arg.as_deref().unwrap_or(s.get("ui_language")));
        // `--page 0..9` opens that page's first view; otherwise the
        // stored page + section (old `last_tab` values still parse).
        let (page, section) = match page_arg.filter(|&p| p < PAGES.len()) {
            Some(page) => (page, default_section(page)),
            None => parse_last_tab(s.get("last_tab")),
        };
        let layer = root.layer.clone();
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let _ = tx.send(system::hardware(layer.as_ref()));
        });
        // The update check on open, silent: a newer BIGBIG turns the header
        // button into the install offer, nothing pops up by itself -- and
        // installing is always a click after a question, never silent.
        // `check_updates` off means not even the check runs on open; the
        // header button still checks when the player asks.
        let (upd_tx, upd_rx) = channel();
        let check_on_open = s.on("check_updates");
        if check_on_open {
            let current = root.display_version.clone();
            std::thread::spawn(move || {
                let _ = upd_tx.send(UpdMsg::Checked(update::check(&current).map_err(|e| format!("{e:#}")), false));
            });
        }
        // The top supporters, beside the update check: any failure is an
        // empty list, never an error shown to the player.
        let (donors_tx, donors_rx) = channel();
        std::thread::spawn(move || {
            let _ = donors_tx.send(donors::fetch().unwrap_or_default());
        });
        let preflight_latest = root.layer.as_ref().is_some_and(|l| preflight::latest_path(&l.home).is_file());
        let mut app = App {
            saved: s.clone(),
            session_start: s.clone(),
            search: String::new(),
            switch_query: String::new(),
            goto_ab: false,
            mem_cache: None,
            s,
            lang,
            has_nvidia: system::has_nvidia(),
            has_intel_mfg: system::has_intel_mfg(),
            hw: None,
            hw_rx: Some(rx),
            page,
            section,
            amd_cache: None,
            ok_cache: None,
            gfx_cache: None,
            opened_at: std::time::Instant::now(),
            hero_par: (0.0, 0.0),
            area_changed_at: std::time::Instant::now(),
            scroll_bucket: (usize::MAX, false, false),
            frames: 0,
            task: None,
            cache_mb: None,
            reco_pending_first: first_open,
            lang_arg,
            dialogs: VecDeque::new(),
            folder_rx: None,
            power: (None, None),
            vram_other: (None, None),
            mods_view: None,
            opts: OptionsView::default(),
            running: (None, Vec::new()),
            tdr: (None, None),
            upd_rx: check_on_open.then_some(upd_rx),
            upd: None,
            upd_catalog: None,
            upd_previous: update::previous(&root).map(|p| p.version),
            upd_busy: check_on_open,
            upd_installing: false,
            upd_swapping: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            upd_close_warned: false,
            prepare_cancel: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            prepare_samples: Vec::new(),
            prepare_close_warned: false,
            task_close_warned: false,
            bg_rx: None,
            preflight_latest,
            donors: Vec::new(),
            donors_rx: Some(donors_rx),
            cache_sizes: None,
            cache_sizes_rx: None,
            cache_clean_rx: None,
            old_offered: false,
            profile_name: String::new(),
            profiles: None,
            last_preset_backup: None,
            ab_files: Vec::new(),
            ab_a: None,
            ab_b: None,
            ab_res_a: None,
            ab_res_b: None,
            ab_loaded: false,
            last_session: root
                .layer
                .as_ref()
                .and_then(|l| ab_compare::last_session(&l.home.join("logs"))),
            root,
        };
        // V4.03 persistence: launcher.ini is the source of truth on
        // open. The F10 sync used to overwrite the saved choices
        // with whatever settings.ini held (the game rewrites it), so
        // choices had to be re-set at every opening. Play still
        // writes the launcher choices to the title INIs.
        // The session baseline is what the window opened showing.
        app.session_start = app.s.clone();
        app
    }

    /// The launcher's choices that F10 changed since the last Play ([`play::f10_changes`]), taken
    /// where the launcher's pages offer the value, so that they show what the game will use.
    #[allow(dead_code)] // kept for a future opt-in sync; not run on open (V4.03)
    fn take_f10_changes(&mut self) {
        let Some(layer) = self.root.layer.clone() else { return };
        let dlss = self.has_nvidia && play::has_dlss(Some(&layer));
        for (key, value) in play::f10_changes_of(&layer, self.s.get("game_dir"), dlss) {
            let (values, _) = self.choices(key);
            // The frame-rate cap is a slider (15..=240), not only its chips.
            let offered = if key == "frame_rate" {
                value.parse::<u32>().is_ok_and(|r| play::RATE_RANGE.contains(&r))
            } else if values.is_empty() {
                value == "on" || value == "off"
            } else {
                values.contains(&value)
            };
            if offered {
                self.s.set(key, value);
            }
        }
    }

    /// Whether the launcher speaks Chinese, so that the fonts carry Han characters.
    pub fn chinese(&self) -> bool {
        matches!(self.lang, Lang::ZhCn | Lang::ZhTw)
    }

    fn lang_of(code: &str) -> Lang {
        Lang::from_code(code).unwrap_or_else(|| {
            use windows_sys::Win32::Globalization::GetUserDefaultUILanguage;
            // SAFETY: a plain query.
            Lang::from_windows(unsafe { GetUserDefaultUILanguage() })
        })
    }

    fn t(&self, key: &str) -> &'static str {
        text(self.lang, key)
    }

    /// Go to a sidebar view (page + section), crossfade clock armed.
    fn go_view(&mut self, page: usize, section: &'static str) {
        if self.page != page || self.section != section {
            self.area_changed_at = std::time::Instant::now();
        }
        self.page = page;
        self.section = if valid_section(page, section) { section } else { default_section(page) };
    }

    /// Whether this is a known non-AMD card (the AMD controls stay
    /// visible but disabled there, as before).
    fn known_non_amd(&self) -> bool {
        self.hw
            .as_ref()
            .map(|h| h.gpu.to_ascii_uppercase())
            .is_some_and(|n| !n.contains("AMD") && !n.contains("RADEON"))
    }

    /// The AMD suite status, cached a few seconds: badges, inspector
    /// and the FG chip read it without touching the disk per frame.
    fn amd_status(&mut self) -> Option<amdneural::Status> {
        let layer = self.root.layer.clone()?;
        if self.amd_cache.as_ref().is_none_or(|(at, _)| at.elapsed() > std::time::Duration::from_secs(3)) {
            self.amd_cache = Some((std::time::Instant::now(), amdneural::status_bin(&layer.home, &layer.bin)));
        }
        self.amd_cache.as_ref().map(|(_, st)| st.clone())
    }

    /// The effective frame generation as words: the suite multiplier
    /// when the suite is on AND downloaded, else what will really
    /// run. V4.34: without the suite the summaries showed "XeSS 6x
    /// (AMD-NR)" over a game that starts at the native 2x base;
    /// now they show the fallback with the missing suite named.
    fn fg_effective_label(&mut self) -> String {
        let pick = fgpick::current(
            self.s.get("frame_generation"),
            self.s.on("amd_neural"),
            self.s.get("amd_neural_fg"),
        );
        let suite_present = self.amd_status().is_some_and(|st| st.present);
        let effective = fgpick::effective(&pick, suite_present, self.s.get("frame_generation"));
        let label = match effective {
            fgpick::FgPick::Off => self.t("v_off_f").to_owned(),
            fgpick::FgPick::Native(v) => self.label_of("frame_generation", &v),
            fgpick::FgPick::SuiteXe(n) if n >= 5 => format!("XeSS {n}\u{d7} (AMD-NR)"),
            fgpick::FgPick::SuiteXe(n) => format!("XeSS {n}\u{d7} (OptiScaler)"),
            fgpick::FgPick::SuiteFsr2 => format!("FSR 2\u{d7} ({})", self.t("fg_suite_word")),
        };
        if pick.needs_suite() && !suite_present {
            format!("{label} \u{b7} {}", self.t("fg_suite_missing"))
        } else {
            label
        }
    }

    /// Neural in one line for the inspector: off, on and ready, or
    /// on with what is missing named.
    fn neural_summary(&mut self) -> String {
        if !self.s.on("amd_neural") {
            return self.t("off").to_owned();
        }
        match self.amd_status() {
            Some(st) if st.present && st.weights => self.t("amd_ready").to_owned(),
            Some(st) if !st.present => format!("{} \u{b7} {}", self.t("on"), self.t("fg_suite_missing")),
            Some(_) => format!("{} \u{b7} {}", self.t("on"), self.t("amd_weights_no")),
            None => self.t("on").to_owned(),
        }
    }

    /// An internal variable's simple display name for the
    /// override banners: the card title where the variable
    /// has a card, else the name without its prefix. The
    /// banner still says the values and who wins; only the
    /// jargon goes. Extra keeps the last word exactly as
    /// before -- this changes display, never the environment.
    fn flag_display(&self, name: &str) -> String {
        let key = match name {
            "CLANCY_ANISOTROPY" => Some("aniso16"),
            "CLANCY_AMD_TEXTURE_DISTANCE" => Some("amd_texdist"),
            "CLANCY_SHADER_OPT" => Some("cell_shader_opt_scan"),
            "CLANCY_DSTORAGE_WORKERS" => Some("cell_ryzen_ds"),
            "CLANCY_EARLY_THREADS" => Some("cell_ryzen_early"),
            "CLANCY_HEAP_RESOLVE_NO_CLONE" => Some("cell_heap_resolve_no_clone"),
            "CLANCY_HEAP_CHECKSUM_ONCE" => Some("cell_heap_checksum_once"),
            "CLANCY_WIDE_LEFT_ATOMIC" => Some("cell_wide_left_atomic"),
            "CLANCY_CARD_COMPARE_TREE" => Some("cell_card_compare_tree"),
            "CLANCY_CARD_FETCH_ONE_BARRIER" => Some("cell_card_fetch_one_barrier"),
            "CLANCY_CARD_STATE_HOIST" => Some("cell_card_state_hoist"),
            "CLANCY_CARD_TIMES" => Some("cell_gpu_times"),
            "CLANCY_F16_NATIVE" => Some("cell_f16_native"),
            "CLANCY_DETILE_JOBLIST_LDS" => Some("cell_detile_lds"),
            "CLANCY_HEAP_HOLD_MOVE" => Some("cell_heap_hold_move"),
            "CLANCY_HEAP_KERNEL_EMIT" => Some("cell_heap_kernel_emit"),
            "CLANCY_HEAP_KERNEL_SHADOW" => Some("cell_heap_kernel"),
            "CLANCY_HEAP_K2_SHADOW" => Some("cell_heap_k2"),
            "CLANCY_DETILE_JOBLIST" => Some("cell_detile_joblist"),
            "CLANCY_DETILE_JOBLIST_GROUP" => Some("cell_detile_group"),
            "CLANCY_DETILE_JOBLIST_SMALL" => Some("cell_detile_small"),
            "CLANCY_ASYNC_COMPUTE" => Some("cell_async_compute"),
            "CLANCY_DYNAMIC_CHUNK" => Some("cell_dynamic_chunk"),
            "CLANCY_SUBRENDER_ORDER" => Some("cell_recording_order"),
            "CLANCY_SUBRENDER_BOOST" => Some("cell_recording_boost"),
            "CLANCY_AMD_SKIP_LENS_PREPASS" => Some("cell_lens_prepass_skip"),
            "CLANCY_STREAM_POOL_12G" => Some("cell_stream_pool_12g"),
            "CLANCY_XMA_SIMD" => Some("cell_xma_simd"),
            "CLANCY_HYBRID_UM_SHADOW" => Some("cell_hybrid_um_shadow"),
            "CLANCY_BARRIER_BATCH" => Some("cell_barrier_batch"),
            "CLANCY_SLAB_REUSE" => Some("cell_slab_reuse"),
            "CLANCY_LOG_ASYNC" => Some("cell_async_log"),
            "CLANCY_HEAP_COMPARE_EVERY" => Some("cell_heap_compare_sample"),
            "CLANCY_CARD_BEFORE_LAZY" => Some("cell_card_before_lazy"),
            "CLANCY_SEND_EARLY_OUT" => Some("cell_send_early_out"),
            "CLANCY_IN_WORLD_PIPELINE_WORKERS" => Some("cell_pipeline4"),
            "CLANCY_DRAIN_CARRY" => Some("cell_drain_carry"),
            "CLANCY_FSR_FG_PROXY" => Some("cell_fsr_fg_proxy"),
            "CLANCY_SUBRENDER_TIME_SAMPLE" => Some("cell_recording_time_sample"),
            "CLANCY_VRAM_GOVERNOR" => Some("cell_vram_governor_enforce"),
            "CLANCY_TITLE_DENOISERS" => Some("cell_denoiser_raw"),
            "CLANCY_RT_NO_HITS" => Some("cell_rt_no_hits"),
            "CLANCY_THIN_EMPTY_SKIP" => Some("cell_thin_empty_skip"),
            "CLANCY_DISPATCH_CLAMP" => Some("cell_dispatch_clamp"),
            "CLANCY_OPT_MADE_READY" => Some("cell_made_ready"),
            "CLANCY_MIPS_VISIBLE_PRIO" => Some("cell_mips_visible_prio"),
            "CLANCY_MIPS_EXPECTED_BOOST" => Some("cell_mips_expected_boost"),
            "CLANCY_MIPS_TAKE_UNLOCKED" => Some("cell_mips_take_unlocked"),
            "CLANCY_REAPER_BATCH" => Some("cell_reaper_batch"),
            "CLANCY_PACE_PRECISE" => Some("cell_pace_precise"),
            "CLANCY_CARD_COMPARE_MERGE_RUNS" => Some("cell_card_compare_merge_runs"),
            "CLANCY_KEEP_SHOWN_STATS" => Some("cell_antiflash_count"),
            "CLANCY_COMPILER_GUARD" => Some("cell_compiler_guard"),
            "CLANCY_MIP_BIAS" => Some("cell_mip_bias"),
            "CLANCY_ZLIB_STORE" => Some("cell_zlib_store"),
            "CLANCY_DS_YIELD" => Some("cell_ds_yield"),
            "CLANCY_INFLATE" => Some("cell_inflate_libdeflate"),
            "CLANCY_DS_TEX_PRIO" => Some("cell_ds_tex_prio"),
            "CLANCY_LANDING_PRIO" => Some("cell_landing_prio"),
            "CLANCY_DSTORAGE_PRIORITY" => Some("cell_ds_priority"),
            "CLANCY_D3D12_DRED" => Some("cell_dred_diag"),
            "CLANCY_QUEUE_WHY_STATS" => Some("cell_queue_why_stats"),
            "CLANCY_CULL_SUSPECT_STATS" => Some("cell_cull_suspect_stats"),
            "CLANCY_KEPT_MIPS_MB" => Some("cell_kept_mips"),
            "CLANCY_PIPELINE_CACHE_CARRY" => Some("cell_pipeline_cache_carry"),
            "CLANCY_PRESSURE_GOVERNOR" => Some("cell_pressure_governor"),
            "CLANCY_SUBMIT_AHEAD" => Some("cell_submit_ahead"),
            "CLANCY_OPT_SUBMIT_COALESCE" => Some("cell_submit_coalesce"),
            "CLANCY_DETILE_STATS" => Some("cell_detile_bytes"),
            "CLANCY_PASS_SUBMIT_CENSUS" => Some("cell_pass_submit_census"),
            "CLANCY_ROUTE_WARM" => Some("cell_route_warm"),
            "CLANCY_ROUTE_INDEX" => Some("cell_route_index"),
            "CLANCY_SESSION_REPORT" => Some("cell_session_report"),
            "CLANCY_PIPELINE_REUSE_DIAG" => Some("cell_pipeline_reuse_diag"),
            "CLANCY_ASYNC_SAVES" => Some("cell_async_saves"),
            "CLANCY_FAST_BCPACK" => Some("cell_fast_bcpack"),
            "CLANCY_QUEUE_RAM_STATS" => Some("cell_queue_ram_stats"),
            "CLANCY_HEAP_HOLD_VEC_SHADOW" => Some("cell_heap_hold_vec_shadow"),
            "CLANCY_TEX_TTV" => Some("cell_tex_time_to_visible"),
            "CLANCY_SHADER_CENSUS" => Some("cell_shader_census"),
            "CLANCY_AUDIO_DECODE_THREAD" => Some("cell_audio_decode"),
            "CLANCY_GPU_CRASH_GUARD" => Some("cell_gpu_crash_guard"),
            "CLANCY_NIGHT_WINDOW_BARRIER" => Some("cell_night_window_barrier"),
            "CLANCY_KEPT_LRU2" => Some("cell_kept_lru2"),
            "CLANCY_DSTORAGE_CACHE_GB" => Some("cell_ds_cache_gb"),
            "CLANCY_HEAP_BATCH_RESOLVE" => Some("cell_heap_batch_resolve"),
            "CLANCY_DROPPED_REASON_STATS" => Some("cell_dropped_reason_stats"),
            "CLANCY_JOIN_WAIT_STATS" => Some("cell_join_wait_stats"),
            "CLANCY_BARRIER_DEDUP_CONDITIONAL" => Some("cell_barrier_dedup_conditional"),
            "CLANCY_ROUTE_LRU_SAMPLED" => Some("cell_route_lru_sampled"),
            "CLANCY_TEX_FOOTPRINT_CACHE" => Some("cell_tex_footprint_cache"),
            "CLANCY_DS_STORE_RESERVE" => Some("cell_ds_store_reserve"),
            "CLANCY_EMPTY_LIST_STATS" => Some("cell_empty_list_stats"),
            "CLANCY_FSR_BARRIER_STATS" => Some("cell_fsr_barrier_stats"),
            "CLANCY_TLAS_REUSE_STATS" => Some("cell_tlas_reuse_stats"),
            "CLANCY_HEAP_DELTA" => Some("cell_heap_delta"),
            "CLANCY_STREAM_LOG" => Some("cell_stream_log"),
            "CLANCY_DRAW_PACKETS" => Some("cell_draw_packets"),
            "CLANCY_DRAW_TIMES" => Some("cell_draw_times"),
            "CLANCY_AMD_NEURAL" => Some("amd_neural"),
            "CLANCY_XESS_FG" => Some("amd_neural_fg"),
            "CLANCY_XESS_FG_UNCAPPED" => Some("amd_neural_fg"),
            "CLANCY_NR_SHOWN" => Some("amd_neural"),
            "CLANCY_NR_PROXY" => Some("amd_neural"),
            _ => None,
        };
        match key {
            Some(key) => self.t(key).to_owned(),
            None => name
                .strip_prefix("CLANCY_")
                .unwrap_or(name)
                .to_ascii_lowercase()
                .replace('_', " "),
        }
    }

    /// Entrance progress (0..1) for an element delayed by `delay`
    /// seconds in the opening stagger; 1 under reduced motion.
    fn enter(&self, delay: f32) -> f32 {
        motion::enter_t(self.opened_at.elapsed().as_secs_f32(), delay, motion::reduced())
    }

    /// The choices kept in `launcher.ini`. One that cannot be written (a folder Windows'
    /// Controlled folder access or OneDrive guards, a read-only file) is said once a session:
    /// before, the choices were lost at the next start with nothing said.
    fn save_choices(&mut self) {
        static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        let ini = self.root.ini();
        match self.s.save(&ini) {
            Ok(()) => self.saved = self.s.clone(),
            Err(e) => {
                // Stay dirty: the next frame retries instead of the
                // choice being silently lost at the next start. The
                // warning is still said once a session.
                if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
                    self.say(fmt(self.t("m_choices_not_saved"), &[&ini.display().to_string(), &e.to_string()]), Kind::Warning);
                }
            }
        }
    }

    /// A note (OK) shown after the ones before it.
    fn say(&mut self, text: impl Into<String>, kind: Kind) {
        self.say_then(text, kind, Then::Nothing);
    }

    fn say_then(&mut self, text: impl Into<String>, kind: Kind, then: Then) {
        self.dialogs.push_back(Dialog {
            text: text.into(), kind, ask: Ask::Ok, yes: then, no: Then::Nothing,
            title: None, detail: None, yes_label: None, no_label: None,
        });
    }

    /// A question: `yes` follows a Yes, nothing a No.
    fn ask(&mut self, text: impl Into<String>, kind: Kind, yes: Then) {
        self.ask_or(text, kind, yes, Then::Nothing);
    }

    fn ask_or(&mut self, text: impl Into<String>, kind: Kind, yes: Then, no: Then) {
        self.dialogs.push_back(Dialog {
            text: text.into(), kind, ask: Ask::YesNo, yes, no,
            title: None, detail: None, yes_label: None, no_label: None,
        });
    }

    /// The first dialog waiting, over the window (which takes nothing else meanwhile); what
    /// its answer leads to once answered. Enter is Yes (OK), Escape No, as Windows' box had.
    fn show_dialog(&mut self, ctx: &egui::Context) -> Option<Then> {
        let d = self.dialogs.front()?;
        let (yes_label, no_label) = match d.ask {
            Ask::Ok => (d.yes_label.clone().unwrap_or_else(|| self.t("b_ok").to_owned()), None),
            Ask::YesNo => (
                d.yes_label.clone().unwrap_or_else(|| self.t("b_yes").to_owned()),
                Some(d.no_label.clone().unwrap_or_else(|| self.t("b_no").to_owned())),
            ),
        };
        let detail_label = self.t("crash_detail").to_owned();
        let (mark, color) = match d.kind {
            Kind::Info => ("i", c::NEON_BLUE),
            Kind::Question => ("?", c::NEON_BLUE),
            Kind::Warning => ("!", c::NEON_ORANGE),
            Kind::Error => ("!", c::NEON_ORANGE),
        };
        let mut answer = None;
        let frame = egui::Frame::new().fill(c::ELEVATED).stroke(Stroke::new(1.0, c::BORDER_STRONG)).corner_radius(CornerRadius::same(14)).inner_margin(egui::Margin::same(24));
        let shown = egui::Modal::new(egui::Id::unique("dialog")).frame(frame).backdrop_color(Color32::from_black_alpha(170)).show(ctx, |ui| {
            let w = (ctx.content_rect().width() - 140.0).clamp(320.0, 600.0);
            ui.set_width(w);
            if let Some(title) = &d.title {
                ui.horizontal_top(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 16.0, c::ORANGE_TINT);
                    ui.painter().circle_stroke(r.center(), 16.0, Stroke::new(1.5, c::NEON_ORANGE));
                    paint_text(ui, r.center(), Align2::CENTER_CENTER, mark, semi(19.0), color);
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.add(egui::Label::new(RichText::new(title).font(semi(20.0)).color(c::TEXT)).wrap());
                        ui.add_space(8.0);
                        ui.add(egui::Label::new(RichText::new(&d.text).font(body()).color(c::SUB)).wrap());
                    });
                });
            } else {
                ui.horizontal_top(|ui| {
                    ui.label(RichText::new(mark).font(semi(22.0)).color(color));
                    ui.add_space(12.0);
                    ui.add(egui::Label::new(RichText::new(&d.text).font(body()).color(c::TEXT)).wrap());
                });
            }
            if let Some(detail) = &d.detail {
                ui.add_space(14.0);
                egui::CollapsingHeader::new(RichText::new(&detail_label).font(strong()).color(c::SUB))
                    .default_open(false)
                    .show(ui, |ui| {
                        egui::Frame::new().fill(c::BASE).stroke(Stroke::new(1.0, c::BORDER)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::same(14)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(egui::Label::new(RichText::new(detail).font(small()).color(c::SUB)).wrap());
                        });
                    });
            }
            ui.add_space(20.0);
            // As tall as the buttons (a layout of its own would take the height left).
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 44.0), Layout::right_to_left(Align::Center), |ui| {
                if let Some(no) = &no_label
                    && button(ui, no, false, 150.0, 44.0).clicked()
                {
                    answer = Some(false);
                }
                ui.add_space(10.0);
                if button(ui, &yes_label, true, 200.0, 44.0).clicked() {
                    answer = Some(true);
                }
            });
        });
        if answer.is_none() {
            // Enter answers Yes only when nothing inside the dialog holds
            // keyboard focus: with focus on "Not now" or the technical
            // detail header, Enter belongs to that control, not to Yes.
            let enter = ctx.memory(|m| m.focused().is_none())
                && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter));
            if enter {
                answer = Some(true);
            } else if shown.should_close() && !shown.backdrop_response.clicked() {
                // Escape (a click beside the box does not answer it).
                answer = Some(d.ask == Ask::Ok);
            }
        }
        let yes = answer?;
        let d = self.dialogs.pop_front()?;
        Some(if yes { d.yes } else { d.no })
    }

    /// The header's update button (and the Oficina card's): with a newer
    /// release waiting it asks and installs; otherwise it checks now and
    /// says the result. One button for verificar e atualizar, tudo junto.
    fn update_click(&mut self) {
        // Never beside a task writing in `bin\` or the cache folder
        // (deps, OptiScaler, a cache move, preparing shaders): an
        // install swapping executables under it is a mixed folder.
        if !can_update(self.upd_busy, self.task.is_some()) {
            return;
        }
        if let Some(rel) = self.upd.clone() {
            let text = fmt(self.t("upd_install_ask"), &[&rel.tag, &self.root.display_version]);
            self.ask(text, Kind::Info, Then::Update(rel));
            return;
        }
        self.upd_busy = true;
        let (tx, rx) = channel();
        self.upd_rx = Some(rx);
        let current = self.root.display_version.clone();
        std::thread::spawn(move || {
            let _ = tx.send(UpdMsg::Checked(update::check(&current).map_err(|e| format!("{e:#}")), true));
        });
    }

    /// What an answer leads to.
    fn run(&mut self, then: Then, ctx: &egui::Context) {
        match then {
            Then::Nothing => {}
            Then::Deps(sets) => self.start_task(Work::Deps(sets)),
            Then::Saves(None) => self.s.set("saves_import", "declined"),
            Then::Saves(Some(folder)) => self.import_saves(&folder),
            Then::ImportSaves(from) => self.replace_saves(&from),
            Then::Report(crash, when) => self.report(ctx, &crash, &when),
            Then::Reco(changes) => {
                for (k, v) in changes {
                    self.s.set(k, v);
                }
            }
            Then::Play(n) => self.play(ctx, n),
            Then::EndGame(pids) => {
                let left = paths::end_processes(&pids);
                if left.is_empty() {
                    self.play(ctx, 4);
                } else {
                    self.say(self.t("m_running_stuck").to_owned(), Kind::Error);
                }
            }
            Then::EndOnly(pids) => {
                if !paths::end_processes(&pids).is_empty() {
                    self.say(self.t("m_end_stuck").to_owned(), Kind::Error);
                }
                self.running = (None, Vec::new());
            }
            Then::NvHeap(show) => {
                if show {
                    let cmd = self.root.dir.join("nvidia-shader-heap.cmd");
                    if cmd.is_file() {
                        paths::show_in_folder(&cmd);
                    } else {
                        paths::open(&self.root.dir.display().to_string());
                    }
                } else {
                    self.s.set("nv_heap", "declined");
                }
                self.play(ctx, 5);
            }
            Then::ClearCache(dir, protected) => {
                if self.bg_rx.is_none() {
                    let (tx, rx) = channel();
                    std::thread::spawn(move || {
                        let ran = services::clear_cache(&dir, &protected);
                        let _ = tx.send(BgMsg::Cleared(ran));
                    });
                    self.bg_rx = Some(rx);
                }
            }
            Then::RemoveOld(cache, dirs) => {
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else if self.cache_clean_rx.is_none() {
                    let freed = self.cache_sizes.as_ref().map_or(0, |z| z.old_mb);
                    let (tx, rx) = channel();
                    std::thread::spawn(move || {
                        let stayed = cachesize::remove_old(&cache, &dirs);
                        let _ = tx.send(CleanMsg::OldRemoved(freed, stayed));
                    });
                    self.cache_clean_rx = Some(rx);
                }
            }
            Then::DeclineOld(mb) => self.s.set("cache_old_seen", mb.to_string()),
            Then::ClearDriver(dirs) => {
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else if self.cache_clean_rx.is_none() {
                    let (tx, rx) = channel();
                    std::thread::spawn(move || {
                        let stayed = cachesize::clear_driver(&dirs);
                        let _ = tx.send(CleanMsg::DriverCleared(stayed));
                    });
                    self.cache_clean_rx = Some(rx);
                }
            }
            Then::MoveCache(from, to) => {
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else {
                    self.start_task(Work::MoveCache(from, to));
                }
            }
            Then::Reset => {
                let dir = self.s.get("game_dir").to_owned();
                self.s.reset(&dir);
            }
            Then::SaveProfile(name) => self.save_profile_now(&name),
            Then::ApplyProfile(name) => {
                // Rechecked here, not only at the click: the dialog's Yes
                // can arrive after the game was started.
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else {
                    let identity_before = profiles::shader_identity(self.s.get("extra"));
                    match profiles::apply(&self.root.ini(), &mut self.s, &name, &paths::stamp_now()) {
                        Ok(backup) => {
                            let done = fmt(self.t("m_profile_done"), &[&name]);
                            // A profile that moves the shader-cache identity
                            // must not cold-start in silence.
                            let warn = if identity_before != profiles::shader_identity(self.s.get("extra")) {
                                format!("\n\n{}", self.t("m_preset_identity"))
                            } else {
                                String::new()
                            };
                            self.say(format!("{done} ({}){warn}", backup.display()), Kind::Info);
                        }
                        Err(e) => self.say(fmt(self.t("m_profile_failed"), &[&e.to_string()]), Kind::Warning),
                    }
                }
            }
            Then::ApplyPreset(id) => {
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else {
                    match profiles::apply_preset(&self.root.ini(), &mut self.s, &id, &paths::stamp_now()) {
                        Ok((backup, preset, diff)) => {
                            let name = self.t(preset.label_key).to_owned();
                            let prepare = preset.needs_prepare || diff.identity_changed;
                            let key = if prepare { "m_preset_done_prepare" } else { "m_profile_done" };
                            let done = fmt(self.t(key), &[&name]);
                            let warn = if diff.identity_changed {
                                format!("\n\n{}", self.t("m_preset_identity"))
                            } else {
                                String::new()
                            };
                            self.last_preset_backup = Some(backup.clone());
                            self.say(format!("{done} ({}){warn}", backup.display()), Kind::Info);
                        }
                        Err(e) => self.say(fmt(self.t("m_profile_failed"), &[&e.to_string()]), Kind::Warning),
                    }
                }
            }
            Then::ApplyImagePreset(id) => {
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else {
                    let before = self.quality_switches();
                    match profiles::apply_image_preset(&self.root.ini(), &mut self.s, &id, &paths::stamp_now()) {
                        Ok((backup, preset)) => {
                            self.quality_switches_off(&before);
                            let name = self.t(preset.label_key).to_owned();
                            let done = fmt(self.t("m_profile_done"), &[&name]);
                            self.last_preset_backup = Some(backup.clone());
                            self.say(format!("{done} ({})", backup.display()), Kind::Info);
                        }
                        Err(e) => self.say(fmt(self.t("m_profile_failed"), &[&e.to_string()]), Kind::Warning),
                    }
                }
            }
            Then::UndoPreset(backup) => {
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else {
                    let before = self.quality_switches();
                    match profiles::restore_backup(&self.root.ini(), &mut self.s, &backup, &paths::stamp_now()) {
                        Ok(safety) => {
                            self.quality_switches_off(&before);
                            // The undo is itself undoable from its safety backup.
                            self.last_preset_backup = Some(safety);
                            self.say(self.t("m_preset_undone").to_owned(), Kind::Info);
                        }
                        Err(e) => self.say(fmt(self.t("m_profile_failed"), &[&e.to_string()]), Kind::Warning),
                    }
                }
            }
            Then::DeleteProfile(name) => match profiles::delete(&self.root.ini(), &mut self.s, &name) {
                Ok(_) => self.profiles = None,
                Err(e) => self.say(fmt(self.t("m_profile_failed"), &[&e.to_string()]), Kind::Warning),
            },
            Then::Update(rel) => {
                // Rechecked here, not only at the click: a dialog's Yes
                // can arrive after a task started. `upd_busy` may
                // already be the check's, so installing is the guard.
                if !can_install_update(self.upd_installing, self.task.is_some()) {
                    return;
                }
                self.upd_busy = true;
                self.upd_installing = true;
                self.upd_close_warned = false;
                self.upd_swapping.store(false, std::sync::atomic::Ordering::Relaxed);
                let (tx, rx) = channel();
                self.upd_rx = Some(rx);
                let root = self.root.clone();
                let swapping = self.upd_swapping.clone();
                std::thread::spawn(move || {
                    let progress = move |step: &str| {
                        swapping.store(step == "installing", std::sync::atomic::Ordering::Relaxed);
                    };
                    let _ = tx.send(UpdMsg::Applied(update::apply(&root, &rel, &progress).map_err(|e| format!("{e:#}"))));
                });
            }
            Then::Rollback => {
                // The same guards as an install: never beside a task,
                // and the game closed (its exe is swapped).
                if !can_install_update(self.upd_installing, self.task.is_some()) {
                    return;
                }
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                    return;
                }
                self.upd_busy = true;
                self.upd_installing = true;
                self.upd_swapping.store(true, std::sync::atomic::Ordering::Relaxed);
                let (tx, rx) = channel();
                self.upd_rx = Some(rx);
                let root = self.root.clone();
                std::thread::spawn(move || {
                    let _ = tx.send(UpdMsg::RolledBack(update::rollback(&root).map_err(|e| format!("{e:#}"))));
                });
            }
            Then::PreflightSave(snap) => {
                // The previewed snapshot, written byte for byte as
                // previewed; the comparison with the baseline follows.
                match preflight::save(&self.root, &self.s, &snap) {
                    Ok(report) => {
                        self.preflight_latest = true;
                        let mut text = fmt(self.t("m_preflight_done"), &[&report.path.display().to_string()]);
                        match &report.diff {
                            None => text = format!("{text}\n\n{}", self.t("m_preflight_no_base")),
                            Some(d) if d.is_empty() => text = format!("{text}\n\n{}", self.t("m_preflight_same")),
                            Some(d) => {
                                let shown = d.iter().take(10).cloned().collect::<Vec<_>>().join("\n");
                                let more = if d.len() > 10 { "\n..." } else { "" };
                                let head = fmt(self.t("m_preflight_diff"), &[&d.len().to_string(), &format!("{shown}{more}")]);
                                text = format!("{text}\n\n{head}");
                            }
                        }
                        if report.metrics_off {
                            text = format!("{text}\n\n{}", self.t("m_preflight_no_metrics"));
                        }
                        self.say(text, Kind::Info);
                    }
                    Err(e) => self.say(fmt(self.t("m_preflight_failed"), &[&e]), Kind::Warning),
                }
            }
            Then::RestoreSession => {
                // Back to the choices as opened; the page shown and the
                // launcher's language stay where they are.
                let tab = self.s.get("last_tab").to_owned();
                let lang_code = self.s.get("ui_language").to_owned();
                self.s = self.session_start.clone();
                self.s.set("last_tab", tab.as_str());
                self.s.set("ui_language", lang_code.as_str());
            }
            Then::VirtualMemory => {
                let _ = std::process::Command::new("SystemPropertiesPerformance.exe").spawn();
            }
            Then::OptiScaler(part) => {
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else {
                    // OptiScaler takes DLSS frame generation's inputs through Streamline: fetched with it.
                    let streamline = part == optiscaler::Part::OptiScaler && !play::has_streamline(self.root.layer.as_ref());
                    self.start_task(Work::OptiScaler(part, streamline));
                }
            }
            Then::AmdNeural(packages) => {
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else {
                    self.start_task(Work::AmdNeural(packages));
                }
            }
            Then::OpenAuthorLauncher => {
                if let Some(layer) = &self.root.layer {
                    if amdneural::verify_author_launcher(&layer.home) {
                        paths::open(&amdneural::author_launcher_path(&layer.home).display().to_string());
                    } else {
                        self.say(self.t("amd_author_bad_hash").to_owned(), Kind::Warning);
                    }
                }
            }
            Then::ImportSettings => {
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else if let Some(layer) = &self.root.layer {
                    let path = layer.home.join("bigbig-settings.ini");
                    match profiles::import_from(
                        &self.root.ini(),
                        &mut self.s,
                        &path,
                        &paths::stamp_now(),
                    ) {
                        Ok(backup) => self.say(
                            fmt(self.t("m_settings_import_done"), &[&backup.display().to_string()]),
                            Kind::Info,
                        ),
                        Err(e) => self.say(
                            fmt(self.t("m_settings_import_failed"), &[&e.to_string()]),
                            Kind::Warning,
                        ),
                    }
                }
            }
        }
    }

    fn num(&self, v: &str) -> String {
        if self.lang.decimal_comma() { v.replace('.', ",") } else { v.to_owned() }
    }

    fn game_state(&self) -> GameExe {
        paths::game_exe(self.s.get("game_dir"))
    }

    /// The ready state read fresh from disk (Agility file + game
    /// exe): Prepare and PLAY decide on this, never on the cache.
    fn ok_fresh(&self) -> bool {
        let layer = self.root.layer.as_ref();
        layer.is_some() && play::has_agility(layer) && self.game_state() == GameExe::Ok
    }

    /// The ready state for painting (inspector, bar, hero, cover):
    /// cached 2 s per game folder, so a 30 fps hero is not ~90
    /// stats a second (V4.34). A changed folder re-reads at once.
    fn ok(&mut self) -> bool {
        let dir = self.s.get("game_dir").to_owned();
        if let Some((at, cached_dir, ok)) = &self.ok_cache
            && *cached_dir == dir
            && system::io_cache_fresh(at.elapsed())
        {
            return *ok;
        }
        let ok = self.ok_fresh();
        self.ok_cache = Some((std::time::Instant::now(), dir, ok));
        ok
    }

    /// The Graphics page's disk answers in one cached read (V4.34):
    /// FSR/DLSS files present, the denoiser warning and the F10
    /// divergence -- the last two each read `settings.ini` whole,
    /// per frame, before. Keyed by the choices' fingerprint (a
    /// changed choice re-reads at once) and fresh for 2 s (an F10
    /// change shows within that window).
    fn gfx_io(&mut self) -> (bool, bool, bool, Vec<String>) {
        let fingerprint = self.s.fingerprint();
        if let Some((at, cached, fsr, dlss, warn, divergence)) = &self.gfx_cache
            && *cached == fingerprint
            && system::io_cache_fresh(at.elapsed())
        {
            return (*fsr, *dlss, *warn, divergence.clone());
        }
        let layer = self.root.layer.as_ref();
        let fsr = play::has_fsr(layer);
        let dlss = play::has_dlss(layer);
        let (warn, divergence) = match layer {
            Some(layer) => (
                play::denoiser_warning(&self.s, layer),
                play::settings_divergence(&self.s, layer),
            ),
            None => (false, Vec::new()),
        };
        self.gfx_cache = Some((
            std::time::Instant::now(),
            fingerprint,
            fsr,
            dlss,
            warn,
            divergence.clone(),
        ));
        (fsr, dlss, warn, divergence)
    }

    /// The work of the first frames: the window's title bar, the saves of a folder beside,
    /// the last crash.
    fn first_frames(&mut self, ctx: &egui::Context) {
        self.frames += 1;
        if self.frames == 2 {
            dark_title_bar();
            services::tidy(&self.root);
        }
        if self.frames != 3 {
            return;
        }
        self.offer_deps();
        self.offer_saves();
        self.offer_crash();
        ctx.request_repaint();
    }

    /// No Agility SDK in this folder (a new one): the DLLs from their sources, all at once.
    fn offer_deps(&mut self) {
        let layer = self.root.layer.as_ref();
        if layer.is_none() || play::has_agility(layer) {
            return;
        }
        let mut sets = vec![deps::Set::Agility];
        if !play::has_fsr(layer) {
            sets.push(deps::Set::Fsr);
        }
        if self.has_nvidia && !play::has_dlss(layer) {
            sets.push(deps::Set::Dlss);
        }
        self.ask(self.t("m_deps_first"), Kind::Question, Then::Deps(sets));
    }

    fn offer_saves(&mut self) {
        if self.s.get("saves_import") != "ask" {
            return;
        }
        let Some((folder, count, newest)) = services::other_saves(&self.root) else { return };
        let ask = fmt(self.t("m_saves_found"), &[&folder.display().to_string(), &count.to_string(), &paths::local_time(newest)]);
        self.ask_or(ask, Kind::Question, Then::Saves(Some(folder)), Then::Saves(None));
    }

    fn import_saves(&mut self, folder: &std::path::Path) {
        if let Some(info) = paths::game_running_info() {
            self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
            return;
        }
        let Some(layer) = self.root.layer.clone() else { return };
        let code = services::robocopy(&folder.join("data"), &layer.home.join("data"), &["/E"]);
        if code >= 8 {
            self.say(fmt(self.t("m_saves_failed"), &[&format!("robocopy {code}")]), Kind::Warning);
            return;
        }
        self.s.set("saves_import", "done");
        self.say(self.t("m_saves_copied"), Kind::Info);
    }

    /// The title's data folder of this install (`data\<title>`), from the game folder chosen.
    fn title_data(&mut self) -> Option<(paths::Layer, PathBuf)> {
        let layer = self.root.layer.clone()?;
        let Some(id) = paths::title_id(self.s.get("game_dir")) else {
            self.say(self.t("opt_no_game"), Kind::Warning);
            return None;
        };
        let data = layer.home.join("data").join(id);
        Some((layer, data))
    }

    /// A folder chosen to import saves from: where its saves are, and the question.
    fn import_picked(&mut self, picked: &std::path::Path) {
        let Some((_, data)) = self.title_data() else { return };
        let id = data.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let found = play::saves_source(picked, &id).map(|from| {
            let (n, newest) = services::files_in(&from.join("saves"));
            (from, n, newest)
        });
        let Some((from, n, newest)) = found.filter(|f| f.1 > 0) else {
            self.say(fmt(self.t("m_import_none"), &[&picked.display().to_string()]), Kind::Warning);
            return;
        };
        if paths::nested(&from, &data) {
            self.say(self.t("m_import_same"), Kind::Warning);
            return;
        }
        let when = newest.map_or_else(String::new, |t| {
            paths::local_time(t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64))
        });
        let ask = fmt(self.t("m_import_ask"), &[&from.display().to_string(), &n.to_string(), &when]);
        self.ask(ask, Kind::Question, Then::ImportSaves(from));
    }

    /// The saves of `from` in place of these, which go to the backups first.
    fn replace_saves(&mut self, from: &std::path::Path) {
        if let Some(info) = paths::game_running_info() {
            self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
            return;
        }
        let Some((layer, data)) = self.title_data() else { return };
        let backups = layer.home.join("backups");
        match play::replace_saves(from, &data, &backups, &paths::stamp_now()) {
            Ok(kept) => {
                let mut text = self.t("m_settings_import_done").to_owned();
                if let Some(kept) = kept {
                    text = format!("{text}\n\n{}", fmt(self.t("m_import_kept"), &[&kept.display().to_string()]));
                }
                self.say(text, Kind::Info);
            }
            Err(e) => {
                let text = fmt(self.t("m_settings_import_failed"), &[&e.to_string(), &backups.display().to_string()]);
                self.say(text, Kind::Warning);
            }
        }
    }

    fn offer_crash(&mut self) {
        let Some(crash) = services::last_crash(self.root.layer.as_ref()) else { return };
        if self.s.get("crash_seen").parse::<i64>().unwrap_or(0) >= crash.when {
            return;
        }
        // V4.28: a card/driver stop arms the guard for the
        // next 3 starts, judged before `crash_seen` moves so
        // this crash counts as new exactly once.
        self.gpu_guard_arm(&crash);
        // Kept at once: a launcher closed by force or by a crash would ask about it again.
        self.s.set("crash_seen", crash.when.to_string());
        self.save_choices();
        let mut what = crash.what.clone();
        if what.chars().count() > 600 {
            what = what.chars().take(600).collect::<String>() + "...";
        }
        let when = paths::local_time(crash.when);
        // Human first: what probably happened and what the button does.
        // The driver-level text stays folded under "technical detail".
        let lower = what.to_lowercase();
        let human = if lower.contains("device removed") || lower.contains("device lost") {
            fmt(self.t("crash_when_gpu"), &[&when])
        } else {
            fmt(self.t("crash_when"), &[&when])
        };
        let text = format!("{human}\n{}", self.t("crash_note"));
        self.dialogs.push_back(Dialog {
            text,
            kind: Kind::Warning,
            ask: Ask::YesNo,
            yes: Then::Report(crash, when),
            no: Then::Nothing,
            title: Some(self.t("crash_title").to_owned()),
            detail: Some(what),
            yes_label: Some(self.t("crash_yes").to_owned()),
            no_label: Some(self.t("crash_no").to_owned()),
        });
    }

    /// Arm the graphics-card guard from the newest crash, if
    /// it is a card/driver stop the guard has not handled and
    /// the player was not already told about. The state is
    /// kept in `launcher.ini` at once, like `crash_seen`.
    fn gpu_guard_arm(&mut self, crash: &services::Crash) {
        if !self.s.on("gpu_crash_guard") {
            return;
        }
        let handled = self.s.get("gpu_guard_crash").parse::<i64>().unwrap_or(0);
        let seen = self.s.get("crash_seen").parse::<i64>().unwrap_or(0);
        let (left, handled) = play::gpu_guard_arm(
            play::gpu_guard_left(&self.s),
            handled,
            crash.when,
            services::is_gpu_crash(&crash.what),
            seen,
        );
        if left != play::gpu_guard_left(&self.s) || handled.to_string() != self.s.get("gpu_guard_crash") {
            self.s.set("gpu_guard_left", left.to_string());
            self.s.set("gpu_guard_crash", handled.to_string());
            self.save_choices();
        }
    }

    /// One guarded start spent: called only after the game
    /// actually started, so a failed start costs nothing.
    fn gpu_guard_consume(&mut self) {
        if play::gpu_guard_active(&self.s) {
            self.s.set("gpu_guard_left", (play::gpu_guard_left(&self.s) - 1).to_string());
            self.save_choices();
        }
    }

    fn report(&mut self, ctx: &egui::Context, crash: &services::Crash, when: &str) {
        let Some(layer) = self.root.layer.clone() else { return };
        let zip = services::log_zip(&layer);
        let hw = self.hw.clone().unwrap_or_else(|| system::hardware(Some(&layer)));
        // Local only: the zip is shown in Explorer and the report text is
        // copied; no browser opens and no upstream issue is filed.
        let text = services::report_text(crash, &self.root.version, &hw.gpu, hw.vram_gb, hw.ram_gb, when, zip.as_deref());
        ctx.copy_text(text);
        if zip.is_none() {
            self.say(self.t("m_no_zip"), Kind::Warning);
        } else {
            self.say(self.t("m_crash_copied"), Kind::Info);
        }
    }

    /// The suggestion against the choices now; applied if the player says so. `first`: the
    /// folder's first open (asked once, and only when something would change).
    /// Offers the suggestion for this PC: `first` at the first start and when the suggestion
    /// changed since the one this launcher's settings saw (`again`), asked from the Game page
    /// otherwise. Only the first and the asked one say when nothing would change.
    fn recommend(&mut self, first: bool, again: bool) {
        let Some(hw) = self.hw.clone() else { return };
        let mut lines = Vec::new();
        let mut changes = Vec::new();
        for (key, want) in system::recommendation(&hw) {
            let now = self.s.get(key).to_owned();
            if now != want {
                let name = match key {
                    "resolution" => self.t("resolution"),
                    "upscaler" => self.t("upscaler"),
                    "frame_rate" => self.t("rate"),
                    "console" => self.t("console"),
                    "stream_budget" => self.t("budget"),
                    "frame_generation" => self.t("framegen"),
                    "texture_upgrades" => self.t("upgrades"),
                    _ => self.t("texture"),
                };
                lines.push(format!("{name}: {}  ->  {}", self.label_of(key, &now), self.label_of(key, &want)));
                changes.push((key, want));
            }
        }
        // V4.27: the reasons written, beside the changes.
        for key in system::recommendation_reasons(&hw) {
            lines.push(self.t(key).to_owned());
        }
        let pc = format!("{}, {:.0} GB", hw.gpu, hw.vram_gb);
        if changes.is_empty() {
            if !first && !again {
                self.say(fmt(self.t("m_reco_same"), &[&pc]), Kind::Info);
            }
            return;
        }
        let key = if again {
            "m_reco_new"
        } else if first {
            "m_reco_first"
        } else {
            "m_reco"
        };
        self.ask(fmt(self.t(key), &[&pc, &lines.join("\n")]), Kind::Question, Then::Reco(changes));
    }

    /// The label a picker shows for `value` of `key`.
    fn label_of(&self, key: &str, value: &str) -> String {
        let (values, labels) = self.choices(key);
        if let Some(i) = values.iter().position(|v| v == value) {
            return labels[i].clone();
        }
        // Toggle keys have no picker choices: say on/off in the
        // player's language, never the raw ini word (the preset
        // diff names rt_reduced/quality_* this way).
        match value {
            "on" => self.t("v_on").to_owned(),
            "off" => self.t("v_off").to_owned(),
            other => other.to_owned(),
        }
    }

    /// A picker's values and labels.
    fn choices(&self, key: &str) -> (Vec<String>, Vec<String>) {
        let t = |k| self.t(k).to_owned();
        let pairs: Vec<(String, String)> = match key {
            "console" => vec![("series-x".into(), t("v_series_x")), ("series-s".into(), t("v_series_s"))],
            "language" => [
                ("auto", t("v_lang_auto")),
                ("en", "English".into()),
                ("pt-BR", "Português (Brasil)".into()),
                ("es", "Español".into()),
                ("de", "Deutsch".into()),
                ("fr", "Français".into()),
                ("pl", "Polski".into()),
                ("tr", "Türkçe".into()),
                ("zh-CN", "中文 (简体)".into()),
                ("zh-TW", "中文 (繁體)".into()),
            ]
            .into_iter()
            .map(|(v, l)| (v.to_owned(), l))
            .collect(),
            "prompts" => vec![("auto".into(), t("v_prompts_auto")), ("xbox".into(), t("v_xbox")), ("playstation".into(), t("v_playstation")), ("nintendo".into(), t("v_nintendo")), ("keys".into(), t("v_keys"))],
            "window_mode" => vec![("borderless".into(), t("v_borderless")), ("fullscreen".into(), t("v_fullscreen")), ("windowed".into(), t("v_windowed"))],
            // The monitors of the desktop: the primary first (Windows' own choice), then each by
            // its number, size and name.
            "monitor" => {
                let all = system::displays();
                let mut v = vec![("primary".to_owned(), t("v_mon_primary"))];
                for (i, d) in all.iter().enumerate() {
                    let mut label = fmt(&t("v_mon_n"), &[&(i + 1).to_string(), &d.width.to_string(), &d.height.to_string(), &d.hz.to_string()]);
                    if !d.name.is_empty() {
                        label = format!("{label}, {}", d.name);
                    }
                    if d.primary {
                        label = format!("{label} ({})", t("v_mon_is_primary"));
                    }
                    v.push((d.device.clone(), label));
                }
                v
            }
            "resolution" => {
                // On a monitor that is not 16:9 (ultrawide), the sizes of its own shape come
                // first, as full screen; the others keep their shape with black bars.
                let aspect = |s: &str| {
                    let (w, h) = s.split_once('x').unwrap_or(("16", "9"));
                    w.parse::<f64>().unwrap_or(16.0) / h.parse::<f64>().unwrap_or(9.0).max(1.0)
                };
                let screen = self
                    .hw
                    .as_ref()
                    .filter(|h| h.screen_w > 0 && h.screen_h > 0)
                    .map(|h| f64::from(h.screen_w) / f64::from(h.screen_h))
                    .filter(|a| (a - 16.0 / 9.0).abs() > 0.05);
                let mut sizes: Vec<&str> = RES_SIZES.to_vec();
                if let Some(a) = screen {
                    sizes.sort_by_key(|s| (aspect(s) - a).abs() >= 0.05);
                }
                // The monitor's own size, whatever it is (2560x1600, 5120x2160), where the game
                // takes it: always full screen.
                let monitor = system::monitor_resolution(self.s.get("monitor"))
                    .map(|m| ("monitor".to_owned(), fmt(&t("v_res_monitor"), &[&m.replace('x', " × ")])));
                std::iter::once(("default".to_owned(), t("v_res_default")))
                    .chain(monitor)
                    .chain(sizes.into_iter().map(|s| {
                        let shape = match s {
                            "3840x2160" => " (4K)",
                            "5120x2160" | "3840x1600" | "3440x1440" | "2560x1080" => " (21:9)",
                            "5120x1440" | "3840x1080" => " (32:9)",
                            _ => "",
                        };
                        let fit = match screen {
                            Some(a) if (aspect(s) - a).abs() < 0.05 => format!(", {}", t("v_res_full")),
                            Some(_) => format!(", {}", t("v_res_bars")),
                            None => String::new(),
                        };
                        (s.to_owned(), format!("{}{shape}{fit}", s.replace('x', " × ")))
                    }))
                    .collect()
            }
            "frame_rate" => ["30", "40", "60"].iter().map(|v| ((*v).to_owned(), format!("{v} FPS"))).collect(),
            "upscaler" => {
                let mut v = Vec::new();
                if self.has_nvidia {
                    for m in ["native", "ultra quality", "quality", "balanced", "performance", "ultra performance"] {
                        let key = format!("v_dlss_{}", m.replace(' ', "_"));
                        v.push((format!("dlss {m}"), self.t(&key).to_owned()));
                    }
                }
                for m in ["native", "ultra quality", "quality", "balanced", "performance", "ultra performance"] {
                    let key = format!("v_fsr_{}", m.replace(' ', "_"));
                    v.push((format!("fsr {m}"), self.t(&key).to_owned()));
                }
                v.push(("game taa".into(), t("v_game_taa")));
                v.push(("game taa native".into(), t("v_game_taa_native")));
                v
            }
            "fsr_version" => vec![("newest".into(), t("v_newest")), ("3.1".into(), "FSR 3.1".into())],
            "sharpening" => {
                let mut v = vec![("default".to_owned(), t("v_sharp_default")), ("off".to_owned(), t("v_off_f"))];
                for x in ["0.2", "0.4", "0.6", "0.8"] {
                    v.push((x.to_owned(), self.num(x)));
                }
                v.push(("1".to_owned(), format!("1 ({})", t("v_max"))));
                v
            }
            "fg_backend" => vec![("ngx".into(), t("v_fg_clancy")), ("streamline".into(), "NVIDIA Streamline".into())],
            "frame_generation" => {
                let mut v = vec![
                    ("off".to_owned(), t("v_off_f")),
                    ("fsr 2x".to_owned(), "FSR 2×".to_owned()),
                    ("mvfg 2x".to_owned(), "MVFG 2×".to_owned()),
                    ("mvfg 3x".to_owned(), "MVFG 3×".to_owned()),
                    ("mvfg 4x".to_owned(), "MVFG 4×".to_owned()),
                ];
                // On RTX 40 and 50 cards NVIDIA's own frame generation is the recommended one (it
                // runs on their hardware); Intel XeSS on every other card (1.7.2).
                let rtx = self.hw.as_ref().and_then(|h| system::rtx_series(&h.gpu)).unwrap_or(0);
                let dlss_first = self.has_nvidia && rtx >= 4;
                if self.has_nvidia {
                    // 3x and 4x: NVIDIA's multi frame generation, RTX 50 cards' own (the driver's
                    // DLSSG.MultiFrameCountMax; the layer keeps to it on any other card).
                    let most: &[&str] = if rtx >= 5 { &["2", "3", "4"] } else { &["2"] };
                    let note = if dlss_first { format!(" ({})", t("v_recommended")) } else { String::new() };
                    for &n in most {
                        v.push((format!("dlss {n}x"), format!("DLSS {n}×{note}")));
                    }
                }
                if play::has_xess(self.root.layer.as_ref()) {
                    // 3x and 4x are Intel's on its own cards only; elsewhere the library gives 2x.
                    let most: &[&str] = if self.has_intel_mfg { &["2", "3", "4"] } else { &["2"] };
                    // The recommended frame generation but on RTX 40 and 50 cards (the user, 1.7.1-1.7.2).
                    let note = if dlss_first { String::new() } else { format!(" ({})", t("v_recommended")) };
                    for &n in most {
                        v.push((format!("xess {n}x"), format!("Intel XeSS {n}×{note}")));
                    }
                }
                v
            }
            "texture_detail" => vec![("full".into(), t("v_full")), ("1 level down".into(), t("v_1down")), ("2 levels down".into(), t("v_2down"))],
            "crowd_density" | "traffic_density" => ["25%", "50%", "75%", "100%"].iter().map(|v| ((*v).to_owned(), (*v).to_owned())).collect(),
            "stream_budget" => std::iter::once(("default".to_owned(), t("v_default")))
                .chain(["3977", "3500", "3000", "2800", "2500", "2200"].iter().map(|v| ((*v).to_owned(), format!("{v} MB"))))
                .collect(),
            "texture_upgrades" => std::iter::once(("default".to_owned(), t("v_upgrades_default")))
                .chain(["10", "20", "40"].iter().map(|v| ((*v).to_owned(), (*v).to_owned())))
                .collect(),
            "input" => vec![("auto".into(), t("v_auto")), ("mnk".into(), t("v_mnk")), ("pad".into(), t("v_pad"))],
            "mouse_sens" => ["0.5", "0.75", "1.0", "1.25", "1.5", "2.0"]
                .iter()
                .map(|v| ((*v).to_owned(), if *v == "1.0" { format!("{} ({})", self.num(v), t("v_sens_default")) } else { self.num(v) }))
                .collect(),
            "audio_lock" => vec![("auto".into(), t("v_auto")), ("on".into(), t("v_on")), ("off".into(), t("v_off"))],
            "pipeline_wait" => vec![("off".into(), t("v_off_f")), ("4".into(), "4 ms".into()), ("8".into(), "8 ms".into()), ("16".into(), "16 ms".into())],
            // V4.08 stepped cells: `off` = the engine/preset value.
            // V4.31: the Bogdy counts are reachable -- thin
            // translators fixed at 6 (already the engine
            // default on 12 threads; fixing it makes the A/B
            // explicit) and DirectStorage up to 12 workers.
            // Off stays the default and writes nothing.
            "ryzen_thin" => vec![("off".into(), t("v_off_f")), ("4".into(), "4".into()), ("5".into(), "5".into()), ("6".into(), "6".into())],
            "ryzen_ds" => vec![("off".into(), t("v_off_f")), ("3".into(), "3".into()), ("4".into(), "4".into()), ("6".into(), "6".into()), ("8".into(), "8".into()), ("12".into(), "12".into())],
            // V4.23 texture sharpness: original / sharper /
            // very sharp (the engine values stay in the ini).
            "mip_bias" => vec![
                ("off".into(), t("v_sharp_original")),
                ("auto-soft".into(), t("v_sharp_sharper")),
                ("auto".into(), t("v_sharp_very")),
            ],
            "ds_cache_gb" => vec![
                ("off".into(), t("v_off_f")),
                ("8".into(), "8 GB".into()),
                ("16".into(), "16 GB".into()),
                ("32".into(), "32 GB".into()),
                ("64".into(), "64 GB".into()),
            ],
            "kept_mips" => vec![
                ("off".into(), t("v_off_f")),
                ("2048".into(), "2048 MB".into()),
                ("1536".into(), "1536 MB".into()),
                ("1024".into(), "1024 MB".into()),
            ],
            "ryzen_early" => vec![("off".into(), t("v_off_f")), ("2".into(), "2".into()), ("3".into(), "3".into())],
            "pressure_governor" => vec![
                ("off".into(), t("v_off_f")),
                ("shadow".into(), t("v_shadow")),
                ("enforce".into(), t("v_enforce")),
            ],
            // T1-sombra heap delta: no "Ligado" until an enforce
            // exists and is approved; counting only.
            "heap_delta" => vec![
                ("off".into(), t("v_off_f")),
                ("shadow".into(), t("v_count_only")),
            ],
            // V4.35 Draw Packet census: no "Ligado" until an
            // ExecuteIndirect enforce exists and is approved;
            // counting only.
            "draw_packets" => vec![
                ("off".into(), t("v_off_f")),
                ("shadow".into(), t("v_count_only")),
            ],
            // V4.26/V4.27 AMD Neural externo: runtime, multiplier
            // (2x-6x and FSR-FG 2x), preset and custom passes/scale.
            "amd_neural_runtime" => vec![
                ("off".into(), t("v_amd_runtime_off")),
                ("auto".into(), t("v_auto")),
                ("mochi".into(), "Mochi".into()),
            ],
            // Dynamic MFG: the suite adjusts the multiplier to
            // hold this total frame rate (generated frames count).
            "amd_neural_mfg_target" => vec![
                ("auto".into(), t("v_auto")),
                ("60".into(), "60 FPS".into()),
                ("90".into(), "90 FPS".into()),
                ("120".into(), "120 FPS".into()),
                ("144".into(), "144 FPS".into()),
                ("165".into(), "165 FPS".into()),
                ("180".into(), "180 FPS".into()),
                ("240".into(), "240 FPS".into()),
            ],
            "amd_neural_fg" => vec![
                ("off".into(), t("v_off_f")),
                ("2x".into(), "2\u{d7}".into()),
                ("3x".into(), "3\u{d7}".into()),
                ("4x".into(), "4\u{d7}".into()),
                ("5x".into(), "5\u{d7}".into()),
                ("6x".into(), "6\u{d7}".into()),
                ("fsr2x".into(), "FSR 2\u{d7}".into()),
            ],
            "amd_neural_preset" => vec![
                ("quality".into(), t("v_amd_preset_quality")),
                ("balanced".into(), t("v_amd_preset_balanced")),
                ("lowlatency".into(), t("v_amd_preset_lowlatency")),
            ],
            "amd_neural_passes" => vec![
                ("preset".into(), t("v_amd_from_preset")),
                ("1".into(), "1".into()),
                ("2".into(), "2".into()),
                ("3".into(), "3".into()),
            ],
            "amd_neural_scale" => vec![
                ("preset".into(), t("v_amd_from_preset")),
                ("1.0".into(), "100%".into()),
                ("0.85".into(), "85%".into()),
                ("0.75".into(), "75%".into()),
                ("0.67".into(), "67%".into()),
                ("0.50".into(), "50%".into()),
            ],
            "fsr_fg_pacing" => vec![
                ("auto".into(), t("v_auto")),
                ("amd".into(), t("v_pacing_amd")),
                ("own".into(), t("v_pacing_own")),
            ],
            "detail_lod" => vec![
                ("default".into(), t("v_default")),
                ("0.5".into(), "0.5".into()),
                ("0.75".into(), "0.75".into()),
                ("1".into(), "1".into()),
                ("1.5".into(), "1.5".into()),
                ("2".into(), "2".into()),
            ],
            "detail_post" => vec![
                ("default".into(), t("v_default")),
                ("off".into(), t("v_off_f")),
                ("on".into(), t("v_on")),
            ],
            // Frame Warp (contract with the engine front; defaults
            // live in settings.rs, written by that front). The
            // recommended value is marked in the label.
            "frame_warp_edge" => vec![
                ("inpaint".into(), format!("{} ({})", t("warp_edge_inpaint"), t("v_recommended"))),
                ("stretch".into(), t("warp_edge_stretch")),
                ("mirror".into(), t("warp_edge_mirror")),
                ("fade".into(), t("warp_edge_fade")),
                ("black".into(), t("warp_edge_black")),
            ],
            "frame_warp_smoothing" => ["0", "20", "35", "50", "70"]
                .iter()
                .map(|v| ((*v).to_owned(), if *v == "35" { format!("{v}% ({})", t("v_recommended")) } else { format!("{v}%") }))
                .collect(),
            "frame_warp_pad_dps" => ["100", "150", "200", "250", "300"]
                .iter()
                .map(|v| ((*v).to_owned(), if *v == "200" { format!("{v} ({})", t("v_recommended")) } else { (*v).to_owned() }))
                .collect(),
            "frame_warp_overscan" => ["0", "2", "4", "6", "8"]
                .iter()
                .map(|v| ((*v).to_owned(), if *v == "4" { format!("{v}% ({})", t("v_recommended")) } else { format!("{v}%") }))
                .collect(),
            "frame_warp_strength" => ["50", "75", "100", "125"]
                .iter()
                .map(|v| ((*v).to_owned(), if *v == "100" { format!("{v}% ({})", t("v_recommended")) } else { format!("{v}%") }))
                .collect(),
            "frame_warp_max_deg" => ["2", "4", "6", "10", "15"]
                .iter()
                .map(|v| ((*v).to_owned(), if *v == "6" { format!("{v}\u{b0} ({})", t("v_recommended")) } else { format!("{v}\u{b0}") }))
                .collect(),
            "frame_warp_fov" => ["60", "70", "80", "90"]
                .iter()
                .map(|v| ((*v).to_owned(), if *v == "70" { format!("{v}\u{b0} ({})", t("v_recommended")) } else { format!("{v}\u{b0}") }))
                .collect(),
            _ => Vec::new(),
        };
        pairs.into_iter().unzip()
    }

    // ---- PLAY ----

    /// PLAY from its check `from` on: 0 the game's file, 1 the memory, 2 the Agility SDK, 3
    /// a game already running, 4 NVIDIA's shader heap, 5 the start. A question stops it; its
    /// Yes goes on from the next check.
    fn play(&mut self, ctx: &egui::Context, from: u8) {
        // Guarded here too, not only at the button and Enter: a
        // dialog's continuation reaches Play without either. Never
        // during an update install (the swap), nor beside any task
        // writing in `bin\` or the cache (deps, OptiScaler, a cache
        // move, preparing shaders): the game would start over files
        // half-written, or make pipelines beside the preparation.
        if play_blocked(self.upd_installing, self.task.is_some(), self.cache_clean_rx.is_some()) {
            return;
        }
        let Some(layer) = self.root.layer.clone() else { return };
        if from == 0 {
            match self.game_state() {
                GameExe::Ok => {}
                other => {
                    self.go_view(0, "");
                    let msg = match other {
                        GameExe::Empty(n) => fmt(self.t("m_game_empty"), &[&paths::format_bytes(n)]),
                        GameExe::Cloud => self.t("m_game_cloud").to_owned(),
                        _ => self.t("m_folder").to_owned(),
                    };
                    self.say(msg, Kind::Warning);
                    return;
                }
            }
        }
        if from <= 1
            && self.s.on("memory_check")
            && let Some((w, block)) = system::memory_check(self.lang)
        {
            // Under 32 GB the game runs out of memory for sure: not started; Windows' page file
            // settings offered (Tools, Memory check turns the check off).
            if block {
                self.ask(w, Kind::Error, Then::VirtualMemory);
            } else {
                self.ask(w, Kind::Warning, Then::Play(2));
            }
            return;
        }
        if from <= 2 && !play::has_agility(Some(&layer)) {
            self.go_view(0, "");
            self.ask(self.t("m_agility"), Kind::Warning, Then::Play(3));
            return;
        }
        if from <= 3 {
            let here = paths::game_processes_of(&layer.exe);
            if !here.is_empty() {
                let pids = here.iter().map(u32::to_string).collect::<Vec<_>>().join(", ");
                let msg = format!("{} (PID {} — {})", self.t("m_running_here"), pids, layer.exe.display());
                self.ask(msg, Kind::Warning, Then::EndGame(here));
                return;
            }
            if let Some(info) = paths::game_running_info() {
                self.ask(format!("{} {}", self.t("m_running"), info.describe()), Kind::Warning, Then::Play(4));
                return;
            }
        }
        if from <= 4 && self.nv_heap(&layer) {
            return;
        }
        // The first start of a version that translates many shaders again (`clancy.exe
        // shader-key`, the translator's version the shader cache keys on): said once.
        if from <= 5
            && let Some(key) = play::shader_key(&layer)
            && self.s.get("shaders_seen") != key.version
        {
            let notice = play::shaders_notice(self.s.get("shaders_seen"), &key);
            self.s.set("shaders_seen", &key.version);
            if notice {
                self.say_then(self.t("m_shaders"), Kind::Info, Then::Play(6));
                return;
            }
        }
        // Resizable BAR off: said once (the Status panel keeps it); the game starts all the same.
        // Only when the card's own BAR is off: on with no way to map it is no BIOS matter.
        if from <= 6
            && self.hw.as_ref().is_some_and(|h| h.rebar == Some(false) && h.bar == Some(false) && !h.bar_none)
            && self.s.get("rebar_seen").is_empty()
        {
            self.s.set("rebar_seen", "1");
            self.say_then(fmt(self.t("m_rebar"), &[self.t("rebar_tip")]), Kind::Info, Then::Play(7));
            return;
        }
        // A card/driver stop while the launcher sat open arms
        // the guard for this start too (the crash dialog arms
        // it at open; this covers the rest).
        if let Some(crash) = services::last_crash(Some(&layer)) {
            self.gpu_guard_arm(&crash);
        }
        self.save_choices();
        match play::start(&self.s, &layer) {
            // Choices that did not reach the game are said, and the launcher stays to say it.
            Ok(unwritten) if !unwritten.is_empty() => {
                self.gpu_guard_consume();
                self.say(fmt(self.t("m_game_not_written"), &[&unwritten.join(", ")]), Kind::Warning);
            }
            Ok(_) => {
                self.gpu_guard_consume();
                if self.s.on("close_on_play") {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            Err(e) => {
                self.say(fmt(self.t("m_failed"), &[&e.to_string()]), Kind::Error);
            }
        }
    }

    /// NVIDIA's shader heap for `clancy.exe`: asked about while it is under 1 GB (and once more
    /// after a crash with the card stopped, where it was declined). Once set it is read again
    /// at each start: installing or changing the NVIDIA driver drops the profile, and the heap
    /// is back at 512 MB with nothing said before the game. Never blocks the start: true when
    /// it asks, the start going on from either answer.
    fn nv_heap(&mut self, layer: &crate::paths::Layer) -> bool {
        let mut again = false;
        if self.s.get("nv_heap") == "declined"
            && let Some(crash) = services::last_crash(Some(layer))
            && services::is_gpu_crash(&crash.what)
            && self.s.get("nv_heap_crash").parse::<i64>().unwrap_or(0) < crash.when
        {
            self.s.set("nv_heap_crash", crash.when.to_string());
            again = true;
        }
        let lost = self.s.get("nv_heap") == "done";
        if (self.s.get("nv_heap") != "ask" && !lost && !again) || !self.has_nvidia {
            return false;
        }
        let Some(mb) = services::nv_heap_mb(layer) else { return false };
        if mb >= 1024 {
            self.s.set("nv_heap", "done");
            return false;
        }
        // Set before and gone now: asked as at first ("No" declines it, as there).
        self.s.set("nv_heap", "ask");
        let first = if again {
            "m_nv_heap_crash"
        } else if lost {
            "m_nv_heap_lost"
        } else {
            ""
        };
        let ask = if first.is_empty() { self.t("m_nv_heap").to_owned() } else { format!("{}\n\n{}", self.t(first), self.t("m_nv_heap")) };
        self.ask_or(ask, Kind::Info, Then::NvHeap(true), Then::NvHeap(false));
        true
    }

    // ---- background work ----

    fn start_task(&mut self, work: Work) {
        if self.task.is_some() {
            return;
        }
        let Some(layer) = self.root.layer.clone() else { return };
        self.task_close_warned = false;
        let progress: Progress = Arc::new(Mutex::new(String::new()));
        let (tx, rx) = channel();
        let p = progress.clone();
        // Said after a download that never reached its server (a network or provider blocking it).
        let blocked = self.t("m_net_blocked").to_owned();
        let told = move |e: anyhow::Error| if clancy_net::unreachable(&e) { format!("{e:#}\n\n{blocked}") } else { format!("{e:#}") };
        match &work {
            Work::Prepare => {
                let s = self.s.clone();
                let cancel = self.prepare_cancel.clone();
                cancel.store(false, std::sync::atomic::Ordering::Relaxed);
                self.prepare_close_warned = false;
                std::thread::spawn(move || {
                    let _ = tx.send(play::prepare_pipelines(&s, &layer, &p, &cancel));
                });
            }
            Work::Deps(sets) => {
                let sets = sets.clone();
                std::thread::spawn(move || {
                    let mut lines = Vec::new();
                    for set in sets {
                        match deps::install(&layer.bin, set, &p) {
                            Ok(mut done) => lines.append(&mut done),
                            Err(e) => {
                                let _ = tx.send(Err(format!("{}{}", lines.iter().map(|l| format!("{l}
")).collect::<String>(), told(e))));
                                return;
                            }
                        }
                    }
                    let _ = tx.send(Ok(lines));
                });
            }
            Work::MoveCache(from, to) => {
                let (from, to) = (from.clone(), to.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(paths::move_cache(&from, &to, &p).map(|()| Vec::new()).map_err(|e| e.to_string()));
                });
            }
            Work::AmdNeural(packages) => {
                let packages = packages.clone();
                std::thread::spawn(move || {
                    let ids: Vec<&str> = packages.iter().map(String::as_str).collect();
                    let _ = tx.send(amdneural::download_packages(&layer.home, &p, &ids).map_err(told));
                });
            }
            Work::OptiScaler(part, streamline) => {
                let (part, streamline) = (*part, *streamline);
                std::thread::spawn(move || {
                    let mut lines = Vec::new();
                    if streamline {
                        match deps::install(&layer.bin, deps::Set::Streamline, &p) {
                            Ok(mut done) => lines.append(&mut done),
                            Err(e) => {
                                let _ = tx.send(Err(told(e)));
                                return;
                            }
                        }
                    }
                    let result = optiscaler::install(&layer.bin, part, &p).map(|mut done| {
                        lines.append(&mut done);
                        lines
                    });
                    let _ = tx.send(result.map_err(told));
                });
            }
        }
        self.task = Some(Task { work, progress, done: rx });
    }

    /// "Preparar shaders" from its card: the listed pipelines made
    /// without opening the game. Never beside the game itself, an
    /// update install, or another task.
    fn prepare_click(&mut self) {
        if self.task.is_some() || self.upd_installing {
            return;
        }
        if let Some(info) = paths::game_running_info() {
            self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
            return;
        }
        if !self.ok_fresh() {
            self.say(self.t("m_folder"), Kind::Warning);
            return;
        }
        self.save_choices();
        self.start_task(Work::Prepare);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        // The shader caches' sizes, measured once on a thread of their own (again after a
        // cleanup); with old pipeline folders past 3 GB, their removal is offered once a
        // session, and again only after 2 GB more when declined (`cache_old_seen`).
        if self.cache_sizes.is_none()
            && self.cache_sizes_rx.is_none()
            && self.cache_clean_rx.is_none()
            && let Some(layer) = &self.root.layer
        {
            let cache = paths::cache_dir(&layer.home, self.s.get("cache_dir"));
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let _ = tx.send(cachesize::measure(&cache));
            });
            self.cache_sizes_rx = Some(rx);
        }
        if let Some(rx) = &self.cache_sizes_rx
            && let Ok(sizes) = rx.try_recv()
        {
            self.cache_sizes_rx = None;
            let seen = self.s.get("cache_old_seen").parse::<u64>().unwrap_or(0);
            if !self.old_offered
                && sizes.old_mb >= 3072
                && sizes.old_mb >= seen.saturating_add(2048)
                && paths::game_running_info().is_none()
            {
                self.old_offered = true;
                let text = fmt(
                    self.t("m_cache_old_offer"),
                    &[&cachesize::gb(sizes.old_mb, self.lang.decimal_comma())],
                );
                let cache = self
                    .root
                    .layer
                    .as_ref()
                    .map(|l| paths::cache_dir(&l.home, self.s.get("cache_dir")));
                if let Some(cache) = cache {
                    self.ask_or(text, Kind::Question, Then::RemoveOld(cache, sizes.old.clone()), Then::DeclineOld(sizes.old_mb));
                }
            }
            self.cache_sizes = Some(sizes);
            ctx.request_repaint();
        }
        if let Some(rx) = &self.cache_clean_rx
            && let Ok(msg) = rx.try_recv()
        {
            self.cache_clean_rx = None;
            self.cache_mb = None;
            self.cache_sizes = None;
            match msg {
                CleanMsg::OldRemoved(freed, 0) => {
                    let text = fmt(
                        self.t("m_cache_old_removed"),
                        &[&cachesize::gb(freed, self.lang.decimal_comma())],
                    );
                    self.say(text, Kind::Info);
                }
                CleanMsg::OldRemoved(_, _) => self.say(self.t("m_cache_in_use").to_owned(), Kind::Warning),
                CleanMsg::DriverCleared(0) => self.say(self.t("m_driver_cleared").to_owned(), Kind::Info),
                CleanMsg::DriverCleared(_) => self.say(self.t("m_cache_in_use").to_owned(), Kind::Warning),
            }
            ctx.request_repaint();
        }
        if let Some(rx) = &self.donors_rx
            && let Ok(list) = rx.try_recv()
        {
            self.donors = list;
            self.donors_rx = None;
        }
        if let Some(rx) = &self.bg_rx
            && let Ok(msg) = rx.try_recv()
        {
            self.bg_rx = None;
            match msg {
                BgMsg::Zip(true) => {}
                BgMsg::Zip(false) => self.say(self.t("m_no_zip"), Kind::Warning),
                BgMsg::Cleared(ran) => {
                    self.cache_mb = None;
                    self.cache_sizes = None;
                    if !ran {
                        self.say(self.t("m_cache_in_use").to_owned(), Kind::Warning);
                    }
                }
                BgMsg::PreflightPreview(Ok(snap)) => {
                    // The redacted report, previewed before it is
                    // written anywhere: the first lines as they will
                    // land in the file, and how many there are. No is
                    // a real answer: nothing is saved.
                    let rendered = snap.render();
                    let total = rendered.lines().count();
                    let shown: Vec<&str> = rendered.lines().take(40).collect();
                    let mut text = fmt(self.t("m_preflight_preview"), &[&total.to_string()]);
                    text.push_str("\n\n");
                    text.push_str(&shown.join("\n"));
                    if total > shown.len() {
                        text.push_str("\n...");
                    }
                    self.ask(text, Kind::Question, Then::PreflightSave(snap));
                }
                BgMsg::PreflightPreview(Err(e)) => self.say(fmt(self.t("m_preflight_failed"), &[&e]), Kind::Warning),
            }
        }
        if let Some(rx) = &self.upd_rx
            && let Ok(msg) = rx.try_recv()
        {
            self.upd_rx = None;
            self.upd_busy = false;
            self.upd_installing = false;
            self.upd_swapping.store(false, std::sync::atomic::Ordering::Relaxed);
            self.upd_close_warned = false;
            match msg {
                UpdMsg::Checked(Ok(Some(rel)), manual) => {
                    if manual {
                        self.say(fmt(self.t("upd_available"), &[&rel.tag]), Kind::Info);
                    }
                    self.upd = Some(rel);
                }
                UpdMsg::Checked(Ok(None), manual) => {
                    if manual {
                        self.say(self.t("upd_uptodate"), Kind::Info);
                    }
                }
                UpdMsg::Checked(Err(e), manual) => {
                    if manual {
                        self.say(fmt(self.t("upd_failed"), &[&e]), Kind::Warning);
                    }
                }
                UpdMsg::Applied(Ok(tag)) => {
                    self.upd = None;
                    self.upd_previous = update::previous(&self.root).map(|p| p.version);
                    self.say(fmt(self.t("upd_done"), &[&tag]), Kind::Info);
                }
                UpdMsg::Applied(Err(e)) => self.say(fmt(self.t("upd_failed"), &[&e]), Kind::Warning),
                UpdMsg::Catalog(Ok(releases)) => self.upd_catalog = Some(releases),
                UpdMsg::Catalog(Err(e)) => self.say(fmt(self.t("upd_failed"), &[&e]), Kind::Warning),
                UpdMsg::RolledBack(Ok(version)) => {
                    self.upd_previous = update::previous(&self.root).map(|p| p.version);
                    // The profile choices were restored with the
                    // binaries: the screen reads them back.
                    self.s = crate::settings::Settings::load(&self.root.ini());
                    self.saved = self.s.clone();
                    self.say(fmt(self.t("upd_rollback_done"), &[&version]), Kind::Info);
                }
                UpdMsg::RolledBack(Err(e)) => self.say(fmt(self.t("upd_rollback_failed"), &[&e]), Kind::Warning),
            }
        }
        if let Some(rx) = &self.hw_rx
            && let Ok(hw) = rx.try_recv()
        {
            self.hw = Some(hw);
            self.hw_rx = None;
            if self.reco_pending_first {
                self.reco_pending_first = false;
                self.s.set("reco_version", system::RECO_VERSION);
                self.recommend(true, false);
            } else if self.s.get("reco_version") != system::RECO_VERSION {
                // A launcher updated past a change of the suggestion: offered once again.
                self.s.set("reco_version", system::RECO_VERSION);
                self.recommend(false, true);
            }
        }
        let finished = self.task.as_ref().and_then(|t| t.done.try_recv().ok());
        if let Some(result) = finished {
            let task = self.task.take();
            match (task.map(|t| t.work), result) {
                (Some(Work::Prepare), Ok(lines)) => {
                    self.cache_mb = None;
                    self.cache_sizes = None;
                    let made = lines.first().map_or("0", String::as_str);
                    // Nothing listed yet (no earlier start): said as
                    // such, not as "0 pipelines ready".
                    if made == "0" {
                        self.say(self.t("m_prepare_none").to_owned(), Kind::Info);
                    } else {
                        self.say(fmt(self.t("m_prepare_done"), &[made]), Kind::Info);
                    }
                }
                (Some(Work::Prepare), Err(e)) if e == play::PREPARE_CANCELLED => {
                    self.cache_mb = None;
                    self.cache_sizes = None;
                    self.say(self.t("m_prepare_cancelled").to_owned(), Kind::Info);
                }
                (Some(Work::Prepare), Err(e)) => {
                    self.say(fmt(self.t("m_prepare_failed"), &[&e]), Kind::Warning);
                }
                (Some(Work::Deps(_)), Err(e)) => {
                    self.say(e, Kind::Warning);
                }
                (Some(Work::MoveCache(_, to)), Ok(_)) => {
                    self.cache_mb = None;
                    self.cache_sizes = None;
                    self.say(fmt(self.t("m_cache_moved"), &[&to.display().to_string()]), Kind::Info);
                }
                (Some(Work::MoveCache(..)), Err(e)) => {
                    self.cache_mb = None;
                    self.cache_sizes = None;
                    self.say(fmt(self.t("m_cache_move_bad"), &[&e]), Kind::Warning);
                }
                (Some(Work::OptiScaler(part, _)), result) => {
                    self.mods_view = None;
                    match (part, result) {
                        (optiscaler::Part::OptiScaler, Ok(_)) => self.say(fmt(self.t("m_os_done"), &[optiscaler::VERSION]), Kind::Info),
                        (optiscaler::Part::Unlocker, Ok(_)) => self.say(fmt(self.t("m_mfg_done"), &[optiscaler::UNLOCKER_VERSION]), Kind::Info),
                        (_, Err(e)) => self.say(fmt(self.t("m_os_failed"), &[&e]), Kind::Warning),
                    }
                }
                (Some(Work::AmdNeural(_)), Ok(_)) => {
                    self.say(fmt(self.t("m_amdneural_done"), &[amdneural::SUITE_VERSION]), Kind::Info);
                }
                (Some(Work::AmdNeural(_)), Err(e)) => {
                    self.say(fmt(self.t("m_amdneural_failed"), &[&e]), Kind::Warning);
                }
                (Some(Work::Deps(_)), Ok(lines)) => {
                    self.say(fmt(self.t("m_deps_done"), &[&lines.join("
")]), Kind::Info);
                }
                _ => {}
            }
        }
        if let Some((rx, key)) = &self.folder_rx
            && let Ok(picked) = rx.try_recv()
        {
            let key = *key;
            self.folder_rx = None;
            match (picked, key) {
                (Some(p), "cache_dir") => self.cache_folder_chosen(p),
                (Some(p), "import") => self.import_picked(&p),
                (Some(p), _) => self.s.set("game_dir", p.display().to_string().trim_end_matches('\\')),
                (None, _) => {}
            }
        }
        if let Some(rx) = &self.tdr.1
            && let Ok(code) = rx.try_recv()
        {
            self.tdr = (Some(paths::tdr_delay()), None);
            match code {
                Some(0) => self.say(self.t("m_tdr_done"), Kind::Info),
                Some(_) => self.say(self.t("m_tdr_failed"), Kind::Error),
                // The Administrator question declined: nothing changed, nothing to say.
                None => {}
            }
        }
        // This folder's game, looked for once a second (a process list each
        // frame would cost). While it runs, look rarely: the repaint and
        // the process snapshot are a once-a-second spike on the same cores
        // the game is using, and all they drive is the Play button's
        // running state (back to "play" within 5 s of the game closing,
        // against 1 s before -- the only visible change).
        let poll = game_poll_secs(!self.running.1.is_empty());
        if let Some(layer) = &self.root.layer
            && self.running.0.is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(poll))
        {
            let was_running = !self.running.1.is_empty();
            self.running = (Some(std::time::Instant::now()), paths::game_processes_of(&layer.exe));
            // V4.35: the game just closed -- re-read the last
            // session once for its card (never per frame).
            if was_running && self.running.1.is_empty() {
                self.last_session = ab_compare::last_session(&layer.home.join("logs"));
                self.upd_previous = update::previous(&self.root).map(|p| p.version);
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(poll));
        if self.task.is_some() || self.hw_rx.is_some() || self.folder_rx.is_some() || self.tdr.1.is_some() || self.upd_rx.is_some() || self.donors_rx.is_some() || self.bg_rx.is_some() || self.cache_sizes_rx.is_some() || self.cache_clean_rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
    }

    fn keys(&mut self, ctx: &egui::Context) -> bool {
        let mut play = false;
        ctx.input(|i| {
            if i.modifiers.ctrl && !i.modifiers.alt {
                let keys = [egui::Key::Num1, egui::Key::Num2, egui::Key::Num3, egui::Key::Num4, egui::Key::Num5, egui::Key::Num6, egui::Key::Num7, egui::Key::Num8, egui::Key::Num9];
                for (n, k) in keys.iter().enumerate() {
                    if i.key_pressed(*k) {
                        // Ctrl+1..9: the page, on its first view.
                        self.page = n;
                        self.section = default_section(n);
                        self.area_changed_at = std::time::Instant::now();
                    }
                }
                if i.key_pressed(egui::Key::PageDown) {
                    let v = SIDEBAR[(view_of(self.page, self.section) + 1) % SIDEBAR.len()];
                    self.page = v.4;
                    self.section = v.5;
                    self.area_changed_at = std::time::Instant::now();
                }
                if i.key_pressed(egui::Key::PageUp) {
                    let v = SIDEBAR[(view_of(self.page, self.section) + SIDEBAR.len() - 1) % SIDEBAR.len()];
                    self.page = v.4;
                    self.section = v.5;
                    self.area_changed_at = std::time::Instant::now();
                }
            } else if i.key_pressed(egui::Key::Enter) && !i.modifiers.any() {
                play = true;
            }
        });
        play && ctx.memory(|m| m.focused().is_none()) && !self.upd_busy && !egui::Popup::is_any_open(ctx) && self.task.is_none() && self.cache_clean_rx.is_none() && self.dialogs.is_empty() && self.folder_rx.is_none()
    }
}

// ---- widgets ----

/// Diego's footer signature, kept exact and discreet in the dock.
const FOOTER_PHRASE: &str = "Projeto de BigNubinho";

/// Whether the update button may act: no update work running and no
/// task writing in the folder beside it.
fn can_update(upd_busy: bool, task: bool) -> bool {
    !upd_busy && !task
}

/// Whether an install may start from a dialog's Yes: not already
/// installing, and no task writing in the folder (`upd_busy` may
/// already be the check's, so it is not the guard here).
fn can_install_update(upd_installing: bool, task: bool) -> bool {
    !upd_installing && !task
}

/// Whether PLAY is refused where it stands: during an update install,
/// beside any task writing in the folder, or while clearing caches ([`App::play`]).
fn play_blocked(upd_installing: bool, task: bool, cleaning: bool) -> bool {
    upd_installing || task || cleaning
}

/// Whether closing the window is refused: while the update is
/// swapping files (never during its download), beside any task, or
/// while cache clearing is deleting files in the background.
fn close_blocked(swapping: bool, task: Option<&Work>, cleaning: bool, requested: bool) -> bool {
    requested && (swapping || task.is_some() || cleaning)
}

/// The prepare card's status line: the phase, and once a total exists
/// the real count with its percent (`Compiling pipelines: 12 / 340
/// (3%)`). At a zero total the phase alone, with an ellipsis -- never
/// `0 / 0` and never a made-up percent.
fn prepare_status_line(phase: &str, report: play::PrepareProgress) -> String {
    match report.percent() {
        Some(percent) => format!("{phase}: {} / {} ({percent}%)", report.made, report.of),
        None => format!("{phase}…"),
    }
}

/// The header over centre + inspector: view title left, language
/// right. One fixed row; navigation lives in the sidebar.
fn chrome_height(_window_width: f32) -> f32 {
    60.0
}

/// The left sidebar: full labels at the usual window, narrower
/// toward the minimum, icons only (with tooltips) below 900.
fn sidebar_width(window_width: f32) -> f32 {
    if window_width >= 1100.0 { 228.0 } else if window_width >= 900.0 { 184.0 } else { 64.0 }
}

/// The right inspector, always visible: summary rows read without
/// truncation at the usual window, compact toward the minimum.
fn inspector_width(window_width: f32) -> f32 {
    if window_width >= 1100.0 { 320.0 } else if window_width >= 980.0 { 272.0 } else { 232.0 }
}

/// The bottom bar with INICIAR COM + the one PLAY.
fn playbar_height() -> f32 {
    76.0
}

/// Centre column width: window less sidebar, inspector and margins.
fn content_width_for(window_width: f32) -> f32 {
    (window_width - sidebar_width(window_width) - inspector_width(window_width) - 48.0).max(320.0)
}

/// Jogar hero metrics in the narrower centre column (no PLAY in the
/// hero any more; the bottom bar owns it).
fn inicio_hero_h(content_w: f32) -> f32 {
    if content_w >= 1100.0 { 300.0 } else if content_w >= 760.0 { 248.0 } else { 216.0 }
}
const INICIO_CARD_H: f32 = 172.0;
fn inicio_card_cols(content_w: f32, count: usize) -> usize {
    if content_w >= 980.0 {
        count.max(1)
    } else if content_w >= 560.0 {
        3.min(count.max(1))
    } else {
        2.min(count.max(1))
    }
}
fn inicio_first_screen_h(window_w: f32, window_h: f32) -> f32 {
    let _ = window_h;
    let content_w = content_width_for(window_w);
    let cols = inicio_card_cols(content_w, 5).max(1);
    let rows = 5usize.div_ceil(cols) as f32;
    chrome_height(window_w)
        + playbar_height()
        + inicio_hero_h(content_w)
        + 16.0
        + 54.0
        + 8.0
        + rows * INICIO_CARD_H
        + (rows - 1.0) * 14.0
        + 14.0
        + 120.0
}

/// `text` cut with an ellipsis until it measures at most `max_width` in
/// `font`, so a long translation can never paint over its neighbour (the
/// header subtitle reached the update button at the 760 minimum).
fn fit_label(ui: &egui::Ui, text: &str, font: FontId, max_width: f32) -> String {
    let width = |s: &str| ui.fonts_mut(|f| f.layout_no_wrap(s.to_owned(), font.clone(), c::TEXT).size().x);
    if width(text) <= max_width {
        return text.to_owned();
    }
    let mut cut: Vec<char> = text.chars().collect();
    while cut.len() > 4 {
        cut.pop();
        let candidate: String = cut.iter().collect::<String>().trim_end().to_owned() + "…";
        if width(&candidate) <= max_width {
            return candidate;
        }
    }
    "…".to_owned()
}

fn paint_text(ui: &egui::Ui, pos: egui::Pos2, anchor: Align2, s: &str, font: FontId, color: Color32) -> Rect {
    ui.painter().text(pos, anchor, s, font, color)
}

/// One colour partway to another (`t` from 0 to 1).
fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let ch = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    Color32::from_rgba_unmultiplied(ch(a.r(), b.r()), ch(a.g(), b.g()), ch(a.b(), b.b()), ch(a.a(), b.a()))
}

/// A plain hairline divider, left to right.
fn neon_hline(p: &egui::Painter, x0: f32, x1: f32, y: f32, width: f32) {
    p.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(width, c::BORDER));
}

/// A plain hairline divider, top to bottom.
fn neon_vline(p: &egui::Painter, x: f32, y0: f32, y1: f32, width: f32) {
    p.line_segment([pos2(x, y0), pos2(x, y1)], Stroke::new(width, c::BORDER));
}

/// The fill ramp under white text: pink to orange to blue at a darker stop,
/// bridged through violet so orange never muddies into blue.
fn grad(t: f32) -> Color32 {
    if t < 0.38 {
        mix(c::GRAD_PINK, c::GRAD_ORANGE, t / 0.38)
    } else if t < 0.68 {
        mix(c::GRAD_ORANGE, c::GRAD_VIOLET, (t - 0.38) / 0.30)
    } else {
        mix(c::GRAD_VIOLET, c::GRAD_BLUE, (t - 0.68) / 0.32)
    }
}

fn alpha(color: Color32, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), a)
}

/// A rounded rect filled with the pink-to-blue gradient, left to right.
fn gradient_fill(p: &egui::Painter, rect: Rect, radius: f32) {
    let steps = 24;
    let mut mesh = egui::Mesh::default();
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = rect.left() + rect.width() * t;
        let edge = (x - rect.left()).min(rect.right() - x);
        let inset = if edge < radius {
            radius - (radius * radius - (radius - edge) * (radius - edge)).sqrt()
        } else {
            0.0
        };
        mesh.colored_vertex(pos2(x, rect.top() + inset), grad(t));
        mesh.colored_vertex(pos2(x, rect.bottom() - inset), grad(t));
    }
    for i in 0..steps {
        let a = (i * 2) as u32;
        mesh.add_triangle(a, a + 1, a + 2);
        mesh.add_triangle(a + 1, a + 3, a + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// A rounded rect filled with a two-stop gradient, left to right,
/// with an overall alpha (nav pill crossfade, PLAY, active seal).
fn gradient_fill_colors(p: &egui::Painter, rect: Rect, radius: f32, a: Color32, b: Color32, alpha_mul: f32) {
    let steps = 24;
    let mut mesh = egui::Mesh::default();
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let x = rect.left() + rect.width() * t;
        let edge = (x - rect.left()).min(rect.right() - x);
        let inset = if edge < radius {
            radius - (radius * radius - (radius - edge) * (radius - edge)).sqrt()
        } else {
            0.0
        };
        let col = alpha(mix(a, b, t), (255.0 * alpha_mul.clamp(0.0, 1.0)) as u8);
        mesh.colored_vertex(pos2(x, rect.top() + inset), col);
        mesh.colored_vertex(pos2(x, rect.bottom() - inset), col);
    }
    for i in 0..steps {
        let v = (i * 2) as u32;
        mesh.add_triangle(v, v + 1, v + 2);
        mesh.add_triangle(v + 1, v + 3, v + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// A rounded rect filled with a two-stop gradient, top to bottom
/// (card surfaces: one step of depth, never a flat square).
fn gradient_fill_v(p: &egui::Painter, rect: Rect, radius: f32, a: Color32, b: Color32) {
    let steps = 16;
    let mut mesh = egui::Mesh::default();
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let y = rect.top() + rect.height() * t;
        let edge = (y - rect.top()).min(rect.bottom() - y);
        let inset = if edge < radius {
            radius - (radius * radius - (radius - edge) * (radius - edge)).sqrt()
        } else {
            0.0
        };
        let col = mix(a, b, t);
        mesh.colored_vertex(pos2(rect.left() + inset, y), col);
        mesh.colored_vertex(pos2(rect.right() - inset, y), col);
    }
    for i in 0..steps {
        let v = (i * 2) as u32;
        mesh.add_triangle(v, v + 1, v + 2);
        mesh.add_triangle(v + 1, v + 3, v + 2);
    }
    p.add(egui::Shape::mesh(mesh));
}

/// Mask a painted rect's corners back to the page colour so layered
/// art (the hero) reads as a rounded surface, not a pasted photo.
fn corner_mask(p: &egui::Painter, rect: Rect, radius: f32, bg: Color32) {
    for (cx, cy, sx, sy) in [
        (rect.left() + radius, rect.top() + radius, -1.0f32, -1.0f32),
        (rect.right() - radius, rect.top() + radius, 1.0, -1.0),
        (rect.left() + radius, rect.bottom() - radius, -1.0, 1.0),
        (rect.right() - radius, rect.bottom() - radius, 1.0, 1.0),
    ] {
        let mut pts = vec![pos2(cx + sx * radius, cy + sy * radius)];
        for i in 0..=8 {
            let t = i as f32 / 8.0;
            let ang = t * std::f32::consts::FRAC_PI_2;
            pts.push(pos2(cx + sx * radius * ang.cos(), cy + sy * radius * ang.sin()));
        }
        p.add(egui::Shape::convex_polygon(pts, bg, Stroke::NONE));
    }
}

/// Deterministic 0..1 hash for the hero art: the same skyline every
/// opening (identity), only the motion changes.
fn hash01(n: u32) -> f32 {
    let mut x = n.wrapping_mul(2654435761);
    x ^= x >> 15;
    x = x.wrapping_mul(2246822519);
    x ^= x >> 13;
    (x % 10000) as f32 / 10000.0
}

/// A section heading inside an area: the title and a hairline to the edge.
/// Podium colours for the top supporters: gold, silver, bronze.
fn medal_color(rank: usize) -> Color32 {
    match rank {
        0 => Color32::from_rgb(255, 194, 75),
        1 => Color32::from_rgb(203, 213, 225),
        2 => Color32::from_rgb(217, 138, 84),
        _ => c::DIM,
    }
}

/// A small trophy (cup, handles, stem, base) centred at `center`, drawn
/// with shapes only: no emoji, no image asset, legible at dock size.
fn paint_trophy(p: &egui::Painter, center: egui::Pos2, color: Color32) {
    let (cx, cy) = (center.x, center.y);
    // Handles behind the cup.
    p.circle_stroke(pos2(cx - 7.0, cy - 4.0), 3.5, Stroke::new(1.6, color));
    p.circle_stroke(pos2(cx + 7.0, cy - 4.0), 3.5, Stroke::new(1.6, color));
    // Cup: wide rim tapering to the stem.
    p.add(egui::Shape::convex_polygon(
        vec![
            pos2(cx - 6.0, cy - 8.0),
            pos2(cx + 6.0, cy - 8.0),
            pos2(cx + 3.5, cy + 1.0),
            pos2(cx - 3.5, cy + 1.0),
        ],
        color,
        Stroke::NONE,
    ));
    p.rect_filled(Rect::from_min_size(pos2(cx - 1.5, cy + 1.0), vec2(3.0, 4.0)), CornerRadius::ZERO, color);
    p.rect_filled(Rect::from_min_size(pos2(cx - 5.0, cy + 5.0), vec2(10.0, 2.5)), CornerRadius::same(1), color);
}

/// Height of the dock's top-supporters block for `count` rows (title plus
/// one row each), and whether it fits between the summary rows ending at
/// `rows_end` and the phrase pinned at `height - 176`. At the minimum
/// window it does not fit and the dock simply omits it (the full list is
/// in Suporte/Apoio); it never overlaps the summary or the phrase.
fn top3_height(count: usize) -> f32 {
    28.0 + 24.0 * count.min(3) as f32
}
fn top3_fits(rows_end: f32, height: f32, count: usize) -> bool {
    // The inspector pins LivePix + phrase at its foot (about 118px);
    // the top-3 block only shows with clear room above them.
    count > 0 && rows_end + top3_height(count) + 10.0 <= height - 128.0
}

fn head(ui: &mut egui::Ui, s: &str, first: bool) {
    if !first {
        ui.add_space(18.0);
    }
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 30.0), Sense::hover());
    // A short pink tick marks the section; the hairline stays graphite.
    ui.painter().rect_filled(
        Rect::from_min_size(pos2(r.left(), r.center().y - 8.0), vec2(3.0, 16.0)),
        CornerRadius::same(2),
        c::NEON_PINK,
    );
    let title = paint_text(ui, pos2(r.left() + 12.0, r.center().y), Align2::LEFT_CENTER, s, semi(16.0), c::TEXT);
    neon_hline(ui.painter(), title.right() + 14.0, r.right(), r.center().y, 1.0);
    ui.add_space(8.0);
}

/// One option card: a quiet graphite surface with a hairline border, the
/// title and what the option does at full width, the control below them
/// wrapping onto its own lines. Stacked on purpose: a side-by-side row let
/// a wide control (the FPS slider with its chips) squeeze the title into
/// one letter per line. Nothing here can be squeezed below the content
/// width, at any window size or language. Neon stays where it means
/// something: the control itself, never the card shell.
fn card(ui: &mut egui::Ui, title: &str, note: &str, enabled: bool, control: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(c::CARD)
        .stroke(Stroke::new(1.0, c::BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let size = if title.chars().count() > 52 { 14.0 } else { 15.0 };
            ui.add(egui::Label::new(RichText::new(title).font(semi(size)).color(if enabled { c::TEXT } else { c::DIM })).wrap());
            if !note.is_empty() {
                ui.add_space(3.0);
                ui.add(egui::Label::new(RichText::new(note).font(desc()).color(if enabled { c::SUB } else { c::DIM })).wrap());
            }
            ui.add_space(11.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                ui.add_enabled_ui(enabled, control);
            });
        });
    ui.add_space(12.0);
}

/// The switch pill itself (44 x 24, round knob), shared by `toggle` and the
/// footer's close-on-play switch. The knob travels for 160ms ease-out so
/// the eye follows the state; the fill and the On/Off word answer at once,
/// and reduced motion (Windows animation off) lands it instantly.
fn switch_pill(ui: &egui::Ui, id: egui::Id, sw: Rect, on: bool, hover: bool, down: bool, enabled: bool) {
    let p = ui.painter();
    let radius = CornerRadius::same(12);
    if !enabled {
        p.rect_filled(sw, radius, c::FIELD_OFF);
        p.rect_stroke(sw, radius, Stroke::new(1.0, c::BORDER), StrokeKind::Inside);
    } else if on {
        p.rect_filled(sw, radius, if down { c::ACCENT_FILL_DOWN } else if hover { c::ACCENT_FILL_HOVER } else { c::ACCENT });
        p.rect_stroke(sw, radius, Stroke::new(1.0, c::ACCENT), StrokeKind::Inside);
    } else {
        p.rect_filled(sw, radius, if down { c::FIELD_DOWN } else if hover { c::FIELD_HOVER } else { c::FIELD });
        p.rect_stroke(sw, radius, Stroke::new(1.0, c::BORDER_STRONG), StrokeKind::Inside);
    }
    let knob = if !enabled {
        c::DIM
    } else if on {
        c::WHITE
    } else if hover {
        c::TEXT
    } else {
        c::SUB
    };
    let t = motion::ease_out(ui.ctx().animate_bool_with_time(id.with("knob"), on, motion::state_secs()));
    let cx = sw.left() + 12.0 + t * (sw.width() - 24.0);
    p.circle_filled(pos2(cx, sw.center().y), 9.0, knob);
}

/// Where a value sits on a slider, 0..1 (pure, so the mapping is testable).
fn slider_fraction(value: f32, min: f32, max: f32) -> f32 {
    if max <= min { 0.0 } else { ((value - min) / (max - min)).clamp(0.0, 1.0) }
}

/// BIGBIG's own slider: a quiet track, pink fill to the knob. Drag,
/// click or focus it and use the arrow keys; the value snaps to `step`.
fn neon_slider(ui: &mut egui::Ui, value: &mut f32, min: f32, max: f32, step: f32, width: f32) -> egui::Response {
    let enabled = ui.is_enabled();
    let (rect, mut resp) = ui.allocate_exact_size(vec2(width, 36.0), Sense::click_and_drag());
    let rail = Rect::from_min_size(pos2(rect.left() + 10.0, rect.center().y - 3.0), vec2((rect.width() - 20.0).max(40.0), 6.0));
    let snap = |v: f32| {
        let v = v.clamp(min, max);
        if step > 0.0 { ((v - min) / step).round() * step + min } else { v }.clamp(min, max)
    };
    let before = *value;
    if enabled && (resp.dragged() || resp.clicked())
        && let Some(pos) = resp.interact_pointer_pos()
    {
        *value = snap(min + slider_fraction(pos.x, rail.left(), rail.right()) * (max - min));
    }
    if enabled && resp.has_focus() {
        let delta = ui.input(|i| {
            let mut d = 0.0;
            if i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::ArrowUp) { d += step; }
            if i.key_pressed(egui::Key::ArrowLeft) || i.key_pressed(egui::Key::ArrowDown) { d -= step; }
            d
        });
        if ui.input(|i| i.key_pressed(egui::Key::Home)) {
            *value = min;
        } else if ui.input(|i| i.key_pressed(egui::Key::End)) {
            *value = max;
        } else if delta != 0.0 {
            *value = snap(*value + delta);
        }
    }
    if *value != before {
        resp.mark_changed();
    }
    let p = ui.painter();
    p.rect_filled(rail, CornerRadius::same(3), if enabled { c::FIELD } else { c::FIELD_OFF });
    let kx = rail.left() + rail.width() * slider_fraction(*value, min, max);
    if enabled && kx > rail.left() {
        let fill = Rect::from_min_max(rail.min, pos2(kx, rail.bottom()));
        p.rect_filled(fill, CornerRadius::same(3), c::ACCENT);
    }
    p.circle_filled(pos2(kx, rail.center().y), 9.0, if enabled { c::WHITE } else { c::DIM });
    p.circle_stroke(pos2(kx, rail.center().y), 9.0, Stroke::new(2.0, if enabled { c::NEON_PINK } else { c::BORDER }));
    if resp.has_focus() {
        p.rect_stroke(rect.shrink(1.0), CornerRadius::same(8), Stroke::new(1.5, c::FOCUS), StrokeKind::Inside);
    }
    resp
}

/// An on/off switch (44 x 24) with "On"/"Off" beside it; true when it changed.
fn toggle(ui: &mut egui::Ui, value: &mut bool, on: &str, off: &str) -> bool {
    let enabled = ui.is_enabled();
    let word = if *value { on } else { off };
    let word_w = ui.fonts_mut(|f| f.layout_no_wrap(on.to_owned(), body(), c::TEXT).size().x.max(f.layout_no_wrap(off.to_owned(), body(), c::TEXT).size().x));
    let (rect, resp) = ui.allocate_exact_size(vec2(44.0 + 12.0 + word_w + 4.0, 36.0), Sense::click());
    let mut changed = false;
    if resp.clicked() {
        *value = !*value;
        changed = true;
    }
    let sw = Rect::from_min_size(pos2(rect.right() - 44.0, rect.center().y - 12.0), vec2(44.0, 24.0));
    switch_pill(ui, resp.id, sw, *value, resp.hovered(), resp.is_pointer_button_down_on(), enabled);
    let color = if !enabled {
        c::DIM
    } else if *value {
        c::TEXT
    } else {
        c::SUB
    };
    paint_text(ui, pos2(sw.left() - 12.0, rect.center().y), Align2::RIGHT_CENTER, word, body(), color);
    if resp.has_focus() {
        ui.painter().rect_stroke(rect.shrink(1.0), CornerRadius::same(8), Stroke::new(1.5, c::FOCUS), StrokeKind::Inside);
    }
    changed
}

/// A list of choices (250 wide); true when it changed.
fn picker(ui: &mut egui::Ui, id: &str, values: &[String], labels: &[String], current: &mut String, width: f32) -> bool {
    let index = values.iter().position(|v| v == current).unwrap_or(0);
    let shown = labels.get(index).cloned().unwrap_or_default();
    let mut picked = index;
    egui::ComboBox::from_id_salt(id).width(width).height(400.0).selected_text(RichText::new(shown).font(body())).show_ui(ui, |ui| {
        for (i, l) in labels.iter().enumerate() {
            ui.selectable_value(&mut picked, i, RichText::new(l).font(body()));
        }
    });
    if (picked != index || values.get(index) != Some(current)) && picked < values.len() {
        *current = values[picked].clone();
        return true;
    }
    false
}

/// A button: solid pink (`primary`, the action colour) or the fields'
/// colours, with hover, pressed and keyboard-focus states.
fn button(ui: &mut egui::Ui, s: &str, primary: bool, min_width: f32, height: f32) -> egui::Response {
    let enabled = ui.is_enabled();
    let (fill, stroke, color) = if primary {
        (if enabled { c::ACCENT_FILL } else { c::OFF }, Stroke::NONE, if enabled { c::WHITE } else { c::DIM })
    } else {
        (
            if enabled { c::FIELD } else { c::FIELD_OFF },
            Stroke::new(1.0, if enabled { c::BORDER_STRONG } else { c::BORDER }),
            if enabled { c::TEXT } else { c::DIM },
        )
    };
    let b = egui::Button::new(RichText::new(s).color(color).font(semi(if primary { 14.5 } else { 14.0 })))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(10))
        .min_size(vec2(min_width, height));
    let r = ui.add(b);
    if enabled && r.is_pointer_button_down_on() {
        ui.painter().rect_filled(r.rect, CornerRadius::same(10), Color32::from_black_alpha(36));
    } else if enabled && r.hovered() {
        let veil = if primary { Color32::from_black_alpha(18) } else { Color32::from_white_alpha(12) };
        ui.painter().rect_filled(r.rect, CornerRadius::same(10), veil);
    }
    if r.has_focus() {
        let ring = if primary { c::WHITE } else { c::FOCUS };
        ui.painter().rect_stroke(r.rect.shrink(2.0), CornerRadius::same(8), Stroke::new(1.5, ring), StrokeKind::Inside);
    }
    r
}

/// The LivePix button in Suporte/Apoio: orange tint and border, the same
/// meaning orange carries in the dock (support/alert), never the pink of
/// a primary action.
fn donate_button(ui: &mut egui::Ui) -> egui::Response {
    let b = egui::Button::new(RichText::new("LivePix").color(c::TEXT).font(semi(14.0)))
        .fill(c::ORANGE_TINT)
        .stroke(Stroke::new(1.0, c::NEON_ORANGE))
        .corner_radius(CornerRadius::same(10))
        .min_size(vec2(160.0, 38.0));
    let r = ui.add(b);
    if r.is_pointer_button_down_on() {
        ui.painter().rect_filled(r.rect, CornerRadius::same(10), Color32::from_black_alpha(36));
    } else if r.hovered() {
        ui.painter().rect_filled(r.rect, CornerRadius::same(10), Color32::from_white_alpha(14));
    }
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect.shrink(2.0), CornerRadius::same(8), Stroke::new(1.5, c::FOCUS), StrokeKind::Inside);
    }
    r
}

/// A selectable chip (presets, rate, the options tabs): the selected one is
/// an elevated fill with a pink border, the rest plain secondary buttons.
fn chip_button(ui: &mut egui::Ui, s: &str, selected: bool, min_width: f32, height: f32) -> egui::Response {
    let enabled = ui.is_enabled();
    let (fill, stroke, color) = if !enabled {
        (c::FIELD_OFF, Stroke::new(1.0, c::BORDER), c::DIM)
    } else if selected {
        (c::NAV_SEL, Stroke::new(1.5, c::NEON_PINK), c::TEXT)
    } else {
        (c::FIELD, Stroke::new(1.0, c::BORDER), c::SUB)
    };
    let b = egui::Button::new(RichText::new(s).color(color).font(semi(13.5)))
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(10))
        .min_size(vec2(min_width, height));
    let r = ui.add(b);
    if enabled && !selected && r.hovered() {
        ui.painter().rect_filled(r.rect, CornerRadius::same(8), Color32::from_white_alpha(10));
    }
    if r.has_focus() {
        ui.painter().rect_stroke(r.rect.shrink(2.0), CornerRadius::same(6), Stroke::new(1.5, c::FOCUS), StrokeKind::Inside);
    }
    r
}

/// An information bar (`warn`: the warning's colour and glyph).
fn banner(ui: &mut egui::Ui, s: &str, warn: bool) {
    egui::Frame::new()
        .fill(c::ELEVATED)
        .stroke(Stroke::new(1.0, if warn { c::NEON_ORANGE } else { c::BORDER }))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin { left: 40, right: 16, top: 13, bottom: 13 })
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add(egui::Label::new(RichText::new(s).font(desc()).color(c::SUB)).wrap());
            let r = ui.min_rect();
            paint_text(
                ui,
                pos2(r.left() - 19.0, r.center().y),
                Align2::CENTER_CENTER,
                if warn { "\u{E7BA}" } else { "\u{E946}" },
                icon(10.5),
                if warn { c::NEON_ORANGE } else { c::NEON_BLUE },
            );
        });
    ui.add_space(10.0);
}

/// V4.03 readiness chips: three states, and only what already blocks
/// PLAY blocks (no game folder, game already running). A warning
/// chip never blocks. Pure, for the tests.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ChipState {
    Ok,
    Warn,
    Blocked,
}

/// The chip states in row order: game, profile/extra, update,
/// shaders, running. Every input is a real state the launcher
/// already holds; a chip with no real source does not exist.
fn chip_states(
    game_ok: bool,
    game_running: bool,
    extra_overrides: usize,
    update_available: bool,
    shaders_seen_current: bool,
) -> [ChipState; 5] {
    [
        if game_ok { ChipState::Ok } else { ChipState::Blocked },
        if extra_overrides > 0 { ChipState::Warn } else { ChipState::Ok },
        if update_available { ChipState::Warn } else { ChipState::Ok },
        if shaders_seen_current { ChipState::Ok } else { ChipState::Warn },
        if game_running { ChipState::Blocked } else { ChipState::Ok },
    ]
}

fn chips_block_play(states: &[ChipState; 5]) -> bool {
    states.iter().any(|s| *s == ChipState::Blocked)
}

/// What the profile marker says, for the preset cards' seal and the
/// Quality summary: an active engine preset, a named profile, or
/// custom (the marker was cleared by editing a profile key, the
/// V4.00 behaviour -- not duplicated here).
#[derive(Clone, Debug, PartialEq, Eq)]
enum PresetSummary {
    Active(String),
    Named(String),
    Custom,
}

fn preset_summary(profile: &str) -> PresetSummary {
    if let Some(id) = profile.strip_prefix(profiles::PRESET_PREFIX) {
        PresetSummary::Active(id.to_owned())
    } else if profile.is_empty() {
        PresetSummary::Custom
    } else {
        PresetSummary::Named(profile.to_owned())
    }
}

/// The preset suggested for this machine, by VRAM only: the streaming
/// preset on an 11 GB+ card, the baseline below it. Never the
/// experimental turbo, and never a degraded picture: no engine
/// preset lowers texture detail or the upscaler (their contract in
/// `profiles`), so the 16 GB suggestion cannot be the massinha
/// config. A suggestion label only; nothing is applied by itself.
fn suggested_preset(vram_gb: Option<f64>) -> &'static str {
    match vram_gb {
        Some(gb) if gb >= 11.0 => "streaming16",
        _ => "default",
    }
}

/// V4.34 minidump rollback: a changed switch whose Windows Error
/// Reporting arm/disarm failed goes back to the value it had, so
/// the screen never claims a dump Windows was not told to write
/// (or hides one still armed). Pure.
fn minidump_rollback(was: bool, now: bool, armed_ok: bool) -> Option<&'static str> {
    if now != was && !armed_ok {
        Some(if was { "on" } else { "off" })
    } else {
        None
    }
}

impl App {
    fn toggle_card(&mut self, ui: &mut egui::Ui, key: &str, title: &str, note: &str, enabled: bool) {
        let (on, off) = (self.t("on"), self.t("off"));
        let mut v = self.s.on(key);
        card(ui, self.t(title), if note.is_empty() { "" } else { self.t(note) }, enabled, |ui| {
            if toggle(ui, &mut v, on, off) {}
        });
        self.s.set(key, if v { "on" } else { "off" });
    }

    /// The one crash-minidump card (V4.34): Fixes and Advanced both
    /// render this, so both arm/disarm Windows Error Reporting at
    /// once and both roll the switch back on failure. Before, the
    /// Fixes copy was a plain toggle: the ini changed and Windows
    /// was never told, in either direction.
    fn minidump_card(&mut self, ui: &mut egui::Ui) {
        let was = self.s.on("crash_minidump");
        self.toggle_card(ui, "crash_minidump", "crash_minidump", "crash_minidump_note", true);
        let now = self.s.on("crash_minidump");
        if now != was {
            let armed = match &self.root.layer {
                Some(layer) => services::set_minidump(now, layer),
                None => Err(std::io::Error::new(std::io::ErrorKind::NotFound, self.t("m_no_layer"))),
            };
            if let Err(e) = armed {
                if let Some(back) = minidump_rollback(was, now, false) {
                    self.s.set("crash_minidump", back);
                }
                self.say(fmt(self.t("m_minidump_failed"), &[&e.to_string()]), Kind::Warning);
            }
        }
    }

    fn picker_card(&mut self, ui: &mut egui::Ui, key: &str, title: &str, note: &str, enabled: bool) -> bool {
        let (mut values, mut labels) = self.choices(key);
        // A saved value this picker does not offer (a profile/F10
        // value, a backend whose files are absent) is kept and
        // shown, never silently reset to the first choice.
        let saved_value = self.s.get(key).to_owned();
        if !values.is_empty() && !values.contains(&saved_value) {
            values.push(saved_value.clone());
            labels.push(saved_value);
        }
        let mut cur = self.s.get(key).to_owned();
        let mut changed = false;
        card(ui, self.t(title), if note.is_empty() { "" } else { self.t(note) }, enabled, |ui| {
            changed = picker(ui, key, &values, &labels, &mut cur, 300.0);
        });
        if changed {
            self.s.set(key, cur);
        }
        changed
    }

    /// A discrete choice as one of BIGBIG's sliders: the same values and labels a
    /// picker would offer, in rail order, with the chosen label beside the knob.
    fn slider_card(&mut self, ui: &mut egui::Ui, key: &str, title: &str, note: &str, enabled: bool) -> bool {
        let (mut values, mut labels) = self.choices(key);
        if key == "stream_budget" {
            // Rail order is ascending MB with Automatic first, whatever the picker order was.
            let mut pairs: Vec<(String, String)> = values.into_iter().zip(labels).collect();
            pairs.sort_by_key(|(v, _)| v.parse::<u32>().unwrap_or(0));
            (values, labels) = pairs.into_iter().unzip();
        }
        if values.is_empty() {
            return false;
        }
        let cur = self.s.get(key).to_owned();
        let mut index = values.iter().position(|v| *v == cur).unwrap_or(0) as f32;
        let shown = labels.get(index as usize).cloned().unwrap_or_default();
        card(ui, self.t(title), if note.is_empty() { "" } else { self.t(note) }, enabled, |ui| {
            ui.label(RichText::new(shown).font(strong()).color(c::TEXT));
            neon_slider(ui, &mut index, 0.0, (values.len() - 1) as f32, 1.0, 210.0);
        });
        let picked = (index.round() as usize).min(values.len() - 1);
        // An unknown saved value stands until the slider is moved:
        // visiting the page must not reset it to the first step.
        let known = values.contains(&cur);
        let changed = known && values[picked] != cur;
        if changed {
            self.s.set(key, values[picked].clone());
        }
        changed
    }

    fn header(&mut self, ui: &mut egui::Ui) {
        // Header over centre + inspector: the view title, how much
        // changed this session, and the language. Navigation and the
        // update button live in the sidebar; PLAY in the bottom bar.
        let rect = ui.max_rect();
        let cy = rect.center().y;
        let view = SIDEBAR[view_of(self.page, self.section)];
        paint_text(ui, pos2(rect.left() + 24.0, cy), Align2::LEFT_CENTER, self.t(view.1), semi(24.0), c::TEXT);
        let changed = self.s.diff(&self.session_start).len();
        if changed > 0 {
            let chip = fmt(self.t("session_chip"), &[&changed.to_string()]);
            let w = ui.fonts_mut(|f| f.layout_no_wrap(chip.clone(), strong(), c::TEXT).size().x) + 24.0;
            let title_w = ui.fonts_mut(|f| f.layout_no_wrap(self.t(view.1).to_owned(), semi(24.0), c::TEXT).size().x);
            let pill = Rect::from_min_size(pos2(rect.left() + 24.0 + title_w + 16.0, cy - 14.0), vec2(w, 28.0));
            if pill.right() < rect.right() - 180.0 {
                ui.painter().rect_filled(pill, CornerRadius::same(14), c::ELEVATED);
                ui.painter().rect_stroke(pill, CornerRadius::same(14), Stroke::new(1.0, c::BORDER), StrokeKind::Inside);
                paint_text(ui, pill.center(), Align2::CENTER_CENTER, &chip, strong(), c::SUB);
            }
        }
        // Language, pinned right (same behaviour as before).
        let lang_w = 142.0;
        let mut lang_value = self.lang.code().to_owned();
        let langs: Vec<String> = Lang::ALL.iter().map(|l| l.code().to_owned()).collect();
        let names: Vec<String> = Lang::ALL.iter().map(|l| l.name().to_owned()).collect();
        let lang_rect = Rect::from_min_size(pos2(rect.right() - 24.0 - lang_w, cy - 19.0), vec2(lang_w, 38.0));
        let mut changed_lang = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(lang_rect), |ui| {
            changed_lang = picker(ui, "ui_language", &langs, &names, &mut lang_value, 132.0);
        })
        .response
        .on_hover_text(self.t("lang_tip"));
        if changed_lang {
            self.s.set("ui_language", lang_value.as_str());
            self.lang = App::lang_of(&lang_value);
            if matches!(self.lang, Lang::ZhCn | Lang::ZhTw) {
                fonts(ui.ctx(), true);
            }
            self.lang_arg = None;
        }
        gradient_fill_colors(
            ui.painter(),
            Rect::from_min_max(pos2(rect.left(), rect.bottom() - 2.0), pos2(rect.right(), rect.bottom())),
            0.0,
            alpha(c::PLAY_GRAD_A, 160),
            alpha(c::PLAY_GRAD_B, 160),
            1.0,
        );
    }

    /// Badge for a sidebar row: `!` where something the choice needs
    /// is missing, a count where fixes are applied. Nothing when all
    /// is well -- a badge that always shows says nothing.
    fn sidebar_badge(&mut self, view_id: &str) -> Option<(String, bool)> {
        match view_id {
            "neural" if self.s.on("amd_neural") => {
                let st = self.amd_status();
                match st {
                    Some(st) if st.present && st.weights => None,
                    _ => Some(("!".to_owned(), true)),
                }
            }
            "fg" => {
                let pick = fgpick::current(self.s.get("frame_generation"), self.s.on("amd_neural"), self.s.get("amd_neural_fg"));
                if pick.needs_suite() && !self.amd_status().is_some_and(|st| st.present) {
                    Some(("!".to_owned(), true))
                } else {
                    None
                }
            }
            "fixes" => {
                let n = ["weather_fix", "rt_omm", "compiler_guard", "crash_minidump", "memory_check"]
                    .iter()
                    .filter(|k| self.s.on(k))
                    .count();
                (n > 0).then(|| (n.to_string(), false))
            }
            _ => None,
        }
    }

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        // Jaxe-style left sidebar in BIGBIG colours: brand, search,
        // the thirteen views, version + update pinned at the foot.
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, CornerRadius::ZERO, c::SIDE);
        neon_vline(ui.painter(), rect.right() - 0.5, rect.top(), rect.bottom(), 1.0);
        let compact = rect.width() < 100.0;
        let mark = Rect::from_min_size(
            pos2(if compact { rect.center().x - 18.0 } else { rect.left() + 16.0 }, rect.top() + 14.0),
            vec2(36.0, 36.0),
        );
        gradient_fill(ui.painter(), mark, 10.0);
        paint_text(ui, mark.center(), Align2::CENTER_CENTER, "B", semi(20.0), c::WHITE);
        if !compact {
            paint_text(ui, pos2(mark.right() + 12.0, mark.center().y - 10.0), Align2::LEFT_CENTER, "BIGBIG", semi(20.0), c::TEXT);
            let sub = fit_label(ui, &self.root.display_version.clone(), small(), rect.width() - 92.0);
            paint_text(ui, pos2(mark.right() + 12.0, mark.center().y + 12.0), Align2::LEFT_CENTER, &sub, small(), c::SUB);
        }
        // Footer: version + update, always in reach.
        let foot_h = if compact { 64.0 } else { 96.0 };
        let foot = Rect::from_min_max(pos2(rect.left(), rect.bottom() - foot_h), rect.max);
        neon_hline(ui.painter(), foot.left() + 12.0, foot.right() - 12.0, foot.top(), 1.0);
        let upd_label = if self.upd_installing {
            format!("{}…", fmt(self.t("upd_install"), &[self.upd.as_ref().map_or("", |r| r.tag.as_str())]))
        } else if self.upd_busy {
            self.t("upd_checking").to_owned()
        } else if let Some(rel) = &self.upd {
            fmt(self.t("upd_install"), &[&rel.tag])
        } else {
            self.t("upd_check").to_owned()
        };
        if !compact {
            let version = fit_label(ui, &format!("{} {}", self.t("nav_version"), self.root.display_version), small(), rect.width() - 32.0);
            paint_text(ui, pos2(rect.left() + 16.0, foot.top() + 16.0), Align2::LEFT_CENTER, &version, small(), c::SUB);
        }
        let upd_rect = Rect::from_min_size(
            pos2(rect.left() + 12.0, foot.bottom() - 50.0),
            vec2(rect.width() - 24.0, 38.0),
        );
        let upd_resp = ui
            .interact(upd_rect, ui.scope_id().with("bigbig_update"), Sense::click())
            .on_hover_text(if compact { upd_label.clone() } else { self.t("upd_check_tip").to_owned() });
        {
            let p = ui.painter();
            let fill = if self.upd.is_some() {
                if upd_resp.is_pointer_button_down_on() { c::ACCENT_FILL_DOWN } else if upd_resp.hovered() { c::ACCENT_FILL_HOVER } else { c::ACCENT_FILL }
            } else if upd_resp.is_pointer_button_down_on() {
                c::FIELD_DOWN
            } else if upd_resp.hovered() {
                c::FIELD_HOVER
            } else {
                c::FIELD
            };
            p.rect_filled(upd_rect, CornerRadius::same(10), fill);
            p.rect_stroke(upd_rect, CornerRadius::same(10), Stroke::new(1.0, if self.upd.is_some() { c::ACCENT } else { c::BORDER }), StrokeKind::Inside);
            if compact {
                paint_text(ui, upd_rect.center(), Align2::CENTER_CENTER, "\u{E895}", icon(11.0), if self.upd.is_some() { c::WHITE } else { c::TEXT });
            } else {
                let label = fit_label(ui, &upd_label, semi(13.5), upd_rect.width() - 16.0);
                paint_text(ui, upd_rect.center(), Align2::CENTER_CENTER, &label, semi(13.5), if self.upd.is_some() { c::WHITE } else { c::TEXT });
            }
            if upd_resp.has_focus() {
                p.rect_stroke(upd_rect.shrink(1.0), CornerRadius::same(9), Stroke::new(1.5, c::FOCUS), StrokeKind::Inside);
            }
        }
        if upd_resp.clicked() {
            self.update_click();
        }
        // Search + views, scrolling between brand and footer.
        let badges: Vec<Option<(String, bool)>> = SIDEBAR.iter().map(|v| self.sidebar_badge(v.0)).collect();
        let active = view_of(self.page, self.section);
        let mid = Rect::from_min_max(pos2(rect.left() + 12.0, rect.top() + 64.0), pos2(rect.right() - 12.0, foot.top() - 8.0));
        let mut go: Option<(usize, &'static str)> = None;
        ui.scope_builder(egui::UiBuilder::new().max_rect(mid), |ui| {
            egui::ScrollArea::vertical().id_salt("sidebar_nav").auto_shrink([false, false]).show(ui, |ui| {
                ui.set_width(mid.width());
                if !compact {
                    self.option_search(ui, mid.width());
                    ui.add_space(10.0);
                }
                for (n, view) in SIDEBAR.iter().enumerate() {
                    let (row, resp) = ui.allocate_exact_size(vec2(mid.width(), 40.0), Sense::click());
                    let tip = if view.5 == default_section(view.4) && view.4 < 9 {
                        format!("{}\n{}", self.t(view.1), fmt(self.t("nav_tip"), &[&format!("Ctrl+{}", view.4 + 1)]))
                    } else {
                        format!("{}\n{}", self.t(view.1), self.t(view.2))
                    };
                    let resp = resp.on_hover_text(tip);
                    if resp.clicked() {
                        go = Some((view.4, view.5));
                    }
                    let sel = active == n;
                    let t = motion::ease_out(ui.ctx().animate_bool_with_time(resp.id.with("sel"), sel, motion::state_secs()));
                    let p = ui.painter();
                    let surface = if resp.is_pointer_button_down_on() { row.shrink(1.0) } else { row };
                    if t < 1.0 {
                        let base = if resp.hovered() { c::FIELD_HOVER } else { alpha(c::FIELD, 120) };
                        p.rect_filled(surface, CornerRadius::same(10), base);
                    }
                    if t > 0.0 {
                        gradient_fill_colors(p, surface, 10.0, c::NAV_GRAD_A, c::NAV_GRAD_B, t);
                    }
                    if resp.has_focus() {
                        p.rect_stroke(row.shrink(1.0), CornerRadius::same(9), Stroke::new(1.5, c::CYAN), StrokeKind::Inside);
                    }
                    let color = if sel || resp.hovered() { c::WHITE } else { c::SUB };
                    let glyph = view.3.to_string();
                    if compact {
                        paint_text(ui, row.center(), Align2::CENTER_CENTER, &glyph, icon(12.0), color);
                    } else {
                        paint_text(ui, pos2(row.left() + 20.0, row.center().y), Align2::CENTER_CENTER, &glyph, icon(11.0), color);
                        let label = fit_label(ui, self.t(view.1), semi(14.0), row.width() - 84.0);
                        paint_text(ui, pos2(row.left() + 42.0, row.center().y), Align2::LEFT_CENTER, &label, semi(14.0), color);
                    }
                    if let Some((badge, warn)) = &badges[n] {
                        let bc = if *warn { c::NEON_ORANGE } else { c::NEON_BLUE };
                        let center = pos2(row.right() - if compact { 10.0 } else { 18.0 }, row.center().y);
                        p.circle_filled(center, 10.0, if *warn { c::ORANGE_TINT } else { c::BLUE_TINT });
                        p.circle_stroke(center, 10.0, Stroke::new(1.0, bc));
                        paint_text(ui, center, Align2::CENTER_CENTER, badge, semi(11.0), bc);
                    }
                    ui.add_space(2.0);
                }
            });
        });
        if let Some((page, section)) = go {
            self.go_view(page, section);
        }
    }

    fn inspector(&mut self, ui: &mut egui::Ui) {
        // The right inspector, always visible: ready or what is
        // missing, the effective summary (generation included), what
        // this section does, close-on-play, top supporters, LivePix.
        // PLAY itself lives only in the bottom bar.
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, CornerRadius::ZERO, c::SIDE);
        neon_vline(ui.painter(), rect.left() + 0.5, rect.top(), rect.bottom(), 1.0);
        let x = rect.left() + 20.0;
        let w = rect.width() - 40.0;
        let compact = rect.height() < 560.0;
        let mut y = rect.top() + if compact { 10.0 } else { 18.0 };
        paint_text(ui, pos2(x, y), Align2::LEFT_CENTER, self.t("dock"), semi(12.0), c::SUB);
        y += if compact { 12.0 } else { 18.0 };
        let ok = self.ok();
        let updating = self.upd_installing || self.upd_busy;
        let (label, hint, state_color, tint) = if updating {
            (self.t("dock_updating"), self.t("dock_updating_hint"), c::NEON_BLUE, c::BLUE_TINT)
        } else if ok {
            (self.t("ready"), self.t("dock_ready_hint"), c::NEON_BLUE, c::BLUE_TINT)
        } else {
            (self.t("dock_missing"), self.t("dock_missing_hint"), c::NEON_ORANGE, c::ORANGE_TINT)
        };
        let seal_h = if compact { 50.0 } else { 64.0 };
        let pill = Rect::from_min_size(pos2(x, y), vec2(w, seal_h));
        let resp = ui.interact(pill, ui.scope_id().with("inspector_ready"), if ok || updating { Sense::hover() } else { Sense::click() });
        let p = ui.painter();
        p.rect_filled(pill, CornerRadius::same(12), tint);
        p.rect_stroke(pill, CornerRadius::same(12), Stroke::new(1.5, state_color), StrokeKind::Inside);
        p.circle_filled(pos2(x + 20.0, pill.center().y), 9.0, alpha(state_color, 48));
        p.circle_filled(pos2(x + 20.0, pill.center().y), 5.5, state_color);
        let text_w = w - 52.0 - if ok || updating { 0.0 } else { 22.0 };
        let label = fit_label(ui, label, semi(16.0), text_w);
        paint_text(ui, pos2(x + 38.0, pill.top() + if compact { 8.0 } else { 12.0 }), Align2::LEFT_TOP, &label, semi(16.0), c::TEXT);
        let hint = fit_label(ui, hint, small(), text_w);
        paint_text(ui, pos2(x + 38.0, pill.bottom() - if compact { 8.0 } else { 12.0 }), Align2::LEFT_BOTTOM, &hint, small(), c::SUB);
        if !ok && !updating {
            paint_text(ui, pos2(pill.right() - 16.0, pill.center().y), Align2::CENTER_CENTER, "\u{203a}", semi(22.0), c::NEON_ORANGE);
        }
        if resp.has_focus() {
            p.rect_stroke(pill.shrink(2.0), CornerRadius::same(10), Stroke::new(1.5, c::FOCUS), StrokeKind::Inside);
        }
        if !ok && !updating && resp.on_hover_text(self.t("missing_tip")).clicked() {
            self.go_view(0, "");
        }
        y = pill.bottom() + if compact { 10.0 } else { 16.0 };
        let neural = self.neural_summary();
        let summary = [
            (self.t("console").to_owned(), self.label_of("console", self.s.get("console"))),
            (self.t("upscaler").to_owned(), self.label_of("upscaler", self.s.get("upscaler"))),
            (self.t("framegen").to_owned(), self.fg_effective_label()),
            (self.t("nav_neural").to_owned(), neural),
            (self.t("texture").to_owned(), self.label_of("texture_detail", self.s.get("texture_detail"))),
        ];
        for (name, value) in summary {
            // No stripping the suffix: "XeSS 6x (OptiScaler)" is the
            // truth the summary used to hide.
            let short = &value;
            let name_fit = fit_label(ui, &name, small(), w * 0.44);
            paint_text(ui, pos2(x, y + 9.0), Align2::LEFT_CENTER, &name_fit, small(), c::SUB);
            let short = fit_label(ui, short, strong(), w * 0.54);
            paint_text(ui, pos2(x + w, y + 9.0), Align2::RIGHT_CENTER, &short, strong(), c::TEXT);
            y += if compact { 20.0 } else { 24.0 };
            ui.painter().line_segment([pos2(x, y), pos2(x + w, y)], Stroke::new(1.0, c::BORDER));
            y += 4.0;
        }
        // What this section does, in simple words.
        y += 6.0;
        paint_text(ui, pos2(x, y), Align2::LEFT_CENTER, self.t("inspector_about"), semi(12.0), c::SUB);
        y += 10.0;
        let view = SIDEBAR[view_of(self.page, self.section)];
        let about_h = if compact { 52.0 } else { 72.0 };
        let about_rect = Rect::from_min_size(pos2(x, y), vec2(w, about_h));
        ui.scope_builder(egui::UiBuilder::new().max_rect(about_rect), |ui| {
            ui.add(egui::Label::new(RichText::new(self.t(view.2)).font(desc()).color(c::SUB)).wrap());
        });
        y += about_h + 4.0;
        // Close-on-play.
        let mut close = self.s.on("close_on_play");
        let cap = self.t("close_on_play");
        let close_h = if compact { 44.0 } else { 64.0 };
        let tr = Rect::from_min_size(pos2(x, y), vec2(w, close_h));
        let resp = ui.interact(tr, ui.scope_id().with("close_on_play"), Sense::click());
        if resp.clicked() {
            close = !close;
        }
        let sw = Rect::from_min_size(pos2(x, y + 2.0), vec2(44.0, 24.0));
        switch_pill(ui, resp.id, sw, close, resp.hovered(), resp.is_pointer_button_down_on(), true);
        paint_text(ui, pos2(sw.right() + 12.0, y + 14.0), Align2::LEFT_CENTER, if close { self.t("on") } else { self.t("off") }, body(), c::TEXT);
        let cap_rect = Rect::from_min_size(pos2(x, y + 32.0), vec2(w, close_h - 32.0));
        ui.scope_builder(egui::UiBuilder::new().max_rect(cap_rect), |ui| {
            ui.add(egui::Label::new(RichText::new(cap).font(small()).color(c::SUB)).wrap());
        });
        if resp.has_focus() {
            ui.painter().rect_stroke(tr.shrink(1.0), CornerRadius::same(10), Stroke::new(1.5, c::FOCUS), StrokeKind::Inside);
        }
        self.s.set("close_on_play", if close { "on" } else { "off" });
        let rows_end = y + close_h;
        if top3_fits(rows_end - rect.top(), rect.height(), self.donors.len()) {
            let count = self.donors.len().min(3);
            let top = rect.bottom() - 128.0 - top3_height(count);
            paint_text(ui, pos2(x, top + 9.0), Align2::LEFT_CENTER, self.t("donors_top"), semi(12.0), c::SUB);
            for (rank, d) in self.donors.iter().take(3).enumerate() {
                let cy = top + 32.0 + 24.0 * rank as f32;
                paint_trophy(ui.painter(), pos2(x + 9.0, cy), medal_color(rank));
                let value = donors::reais(d.cents);
                let value_w = ui.fonts_mut(|f| f.layout_no_wrap(value.clone(), strong(), c::TEXT).size().x);
                let name = fit_label(ui, &format!("{}. {}", rank + 1, d.name), strong(), (w - 30.0 - value_w - 10.0).max(30.0));
                paint_text(ui, pos2(x + 24.0, cy), Align2::LEFT_CENTER, &name, strong(), c::TEXT);
                paint_text(ui, pos2(x + w, cy), Align2::RIGHT_CENTER, &value, strong(), medal_color(rank));
            }
        }
        // Phrase + LivePix pinned at the inspector foot.
        paint_text(ui, pos2(x, rect.bottom() - 72.0), Align2::LEFT_CENTER, FOOTER_PHRASE, small(), c::SUB);
        if !paths::DONATE_URL.is_empty() {
            let donate_rect = Rect::from_min_size(pos2(x, rect.bottom() - 58.0), vec2(w, 44.0));
            let resp = ui.interact(donate_rect, ui.scope_id().with("donate_livepix"), Sense::click());
            let p = ui.painter();
            let fill = if resp.is_pointer_button_down_on() { c::FIELD_DOWN } else if resp.hovered() { c::ELEVATED } else { c::ORANGE_TINT };
            p.rect_filled(donate_rect, CornerRadius::same(12), fill);
            p.rect_stroke(donate_rect, CornerRadius::same(12), Stroke::new(1.5, c::NEON_ORANGE), StrokeKind::Inside);
            let cx = donate_rect.left() + 24.0;
            let cy = donate_rect.center().y;
            p.add(egui::Shape::convex_polygon(
                vec![pos2(cx, cy - 10.0), pos2(cx + 10.0, cy), pos2(cx, cy + 10.0), pos2(cx - 10.0, cy)],
                c::NEON_ORANGE,
                Stroke::NONE,
            ));
            p.circle_filled(pos2(cx, cy), 3.5, fill);
            let label = format!("{} \u{b7} LivePix", self.t("donate"));
            let label = fit_label(ui, &label, semi(14.0), w - 56.0);
            paint_text(ui, pos2(cx + 20.0, cy), Align2::LEFT_CENTER, &label, semi(14.0), c::TEXT);
            if resp.has_focus() {
                p.rect_stroke(donate_rect.expand(2.0), CornerRadius::same(14), Stroke::new(1.5, c::FOCUS), StrokeKind::Inside);
            }
            if resp.on_hover_text(self.t("donate_tip")).clicked() {
                paths::open(paths::DONATE_URL);
            }
        }
    }

    fn playbar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // The bottom bar: INICIAR COM + one-line effective summary +
        // the single PLAY of the whole window.
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, CornerRadius::ZERO, c::SIDE);
        neon_hline(ui.painter(), rect.left(), rect.right(), rect.top() + 0.5, 1.0);
        let ok = self.ok();
        let ending = !self.running.1.is_empty();
        let play_w = if rect.width() >= 900.0 { 260.0 } else { 190.0 };
        let play_rect = Rect::from_min_size(pos2(rect.right() - 20.0 - play_w, rect.center().y - 28.0), vec2(play_w, 56.0));
        let x = rect.left() + 24.0;
        let state_color = if ok && !ending { c::CYAN } else { c::NEON_ORANGE };
        ui.painter().circle_filled(pos2(x + 7.0, rect.center().y - 14.0), 9.0, alpha(state_color, 48));
        ui.painter().circle_filled(pos2(x + 7.0, rect.center().y - 14.0), 5.0, state_color);
        paint_text(ui, pos2(x + 26.0, rect.center().y - 14.0), Align2::LEFT_CENTER, self.t("launch_with"), semi(12.0), c::SUB);
        let neural = self.neural_summary();
        let summary = format!(
            "{} \u{b7} {} \u{b7} {} \u{b7} {} \u{b7} {} {}",
            self.label_of("console", self.s.get("console")),
            self.label_of("upscaler", self.s.get("upscaler")),
            self.fg_effective_label(),
            self.label_of("texture_detail", self.s.get("texture_detail")),
            self.t("nav_neural"),
            neural,
        );
        let summary = fit_label(ui, &summary, strong(), (play_rect.left() - x - 24.0).max(80.0));
        paint_text(ui, pos2(x + 26.0, rect.center().y + 12.0), Align2::LEFT_CENTER, &summary, strong(), c::TEXT);
        let play_label = if ending { self.t("end_game") } else { self.t("play") };
        let tw = ui.fonts_mut(|f| f.layout_no_wrap(play_label.to_owned(), semi(22.0), c::TEXT).size().x);
        let enabled = (ending || ok) && self.root.layer.is_some() && self.task.is_none() && !self.upd_installing && self.cache_clean_rx.is_none();
        let mut clicked = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(play_rect), |ui| {
            ui.add_enabled_ui(enabled, |ui| {
                let (r, resp) = ui.allocate_exact_size(play_rect.size(), Sense::click());
                let on = ui.is_enabled();
                let down = resp.is_pointer_button_down_on();
                if on && !ending {
                    let surface = if down { r.shrink(1.5) } else { r };
                    gradient_fill_colors(ui.painter(), surface, 14.0, c::PLAY_GRAD_A, c::PLAY_GRAD_B, 1.0);
                    if resp.hovered() && !down {
                        ui.painter().rect_filled(surface, CornerRadius::same(14), Color32::from_white_alpha(16));
                    }
                } else {
                    let fill = if !on { c::OFF } else if down { c::FIELD_DOWN } else if resp.hovered() { c::FIELD_HOVER } else { c::FIELD };
                    ui.painter().rect_filled(r, CornerRadius::same(12), fill);
                    ui.painter().rect_stroke(r, CornerRadius::same(12), Stroke::new(1.0, if ending && on { c::NEON_ORANGE } else { c::BORDER }), StrokeKind::Inside);
                }
                if resp.has_focus() {
                    ui.painter().rect_stroke(r.expand(2.0), CornerRadius::same(14), Stroke::new(1.5, c::FOCUS), StrokeKind::Inside);
                }
                let left = r.center().x - (16.0 + 12.0 + tw) / 2.0;
                let cy = r.center().y;
                let color = if !on { c::DIM } else if ending { c::NEON_ORANGE } else { c::WHITE };
                if ending {
                    ui.painter().rect_filled(Rect::from_center_size(pos2(left + 8.0, cy), vec2(14.0, 14.0)), CornerRadius::same(2), color);
                } else {
                    ui.painter().add(egui::Shape::convex_polygon(vec![pos2(left, cy - 8.0), pos2(left + 16.0, cy), pos2(left, cy + 8.0)], color, Stroke::NONE));
                }
                paint_text(ui, pos2(left + 28.0, cy), Align2::LEFT_CENTER, play_label, semi(22.0), color);
                clicked = resp.on_hover_text(self.t(if ending { "end_game_tip" } else { "play_tip" })).clicked();
            });
        });
        if clicked && ending {
            self.ask(self.t("m_end_game"), Kind::Question, Then::EndOnly(self.running.1.clone()));
        } else if clicked {
            self.play(ctx, 0);
        }
    }

    /// The option search (top of the sidebar): type, pick a result,
    /// land on its view. It only navigates; the F10 catalogue's
    /// options join once it is loaded.
    fn option_search(&mut self, ui: &mut egui::Ui, width: f32) {
        let hint = self.t(if width < 340.0 { "search_hint_short" } else { "search_hint" }).to_owned();
        let mut query = self.search.clone();
        ui.add_sized(
            vec2(width, 40.0),
            egui::TextEdit::singleline(&mut query)
                .font(body())
                .hint_text(RichText::new(hint).font(body()).color(c::SUB))
                .align(Align2::LEFT_CENTER)
                .margin(vec2(14.0, 9.0)),
        );
        self.search = query;
        if self.search.trim().is_empty() {
            return;
        }
        let mut entries: Vec<(String, usize, &'static str)> =
            SEARCH_INDEX.iter().map(|(key, page, section)| (self.t(key).to_owned(), *page, *section)).collect();
        if let Some((_, Some(cat))) = &self.opts.cat {
            for tab in &cat.tabs {
                for section in &tab.sections {
                    for opt in &section.opts {
                        entries.push((opt.name.clone(), 3, ""));
                    }
                }
            }
        }
        let hits = search_filter(&entries, &self.search);
        let mut go: Option<(usize, &'static str)> = None;
        ui.add_space(6.0);
        if hits.is_empty() {
            ui.label(RichText::new(self.t("search_none")).font(desc()).color(c::SUB));
        }
        for i in hits.into_iter().take(8) {
            let (label, page, section) = &entries[i];
            let view_label = self.t(SIDEBAR[view_of(*page, section)].1);
            let text = if width < 280.0 {
                label.clone()
            } else {
                format!("{label}   \u{b7}   {view_label}")
            };
            let r = ui.add_sized(
                vec2(width, 36.0),
                egui::Button::new(RichText::new(text).font(body()).color(c::TEXT))
                    .fill(c::FIELD)
                    .stroke(Stroke::new(1.0, c::BORDER))
                    .corner_radius(CornerRadius::same(8)),
            );
            if r.clicked() {
                go = Some((*page, section));
            }
            ui.add_space(4.0);
        }
        if let Some((page, section)) = go {
            self.go_view(page, section);
            self.search.clear();
        }
    }

    /// Jogar hero: our own layered sunset -- violet/pink sky,
    /// a big sun, a hazy far skyline, a near skyline with lit
    /// windows and varied roofs, water with the sun's reflection --
    /// painted with the Painter, no image asset and no borrowed art
    /// (the larp-more-better pattern is the layout: big hero, nav
    /// pills, equal Quality cards; the art and identity are ours).
    /// Two-line title, one dominant gradient PLAY (Inicio has no
    /// dock, so PLAY exists once on this screen), readiness and
    /// autosave said on the veil, close-on-play and LivePix discreet
    /// at the edges. Parallax is a few px per layer, stars twinkle
    /// slowly, repaint is capped near 30fps and only while Inicio is
    /// focused; reduced motion stills all of it.
    fn inicio_hero(&mut self, ui: &mut egui::Ui) {
        let width = ui.available_width();
        let height = inicio_hero_h(width);
        let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let enter = self.enter(0.0);
        let reduced = motion::reduced();
        let elapsed = self.opened_at.elapsed().as_secs_f32();
        // Parallax target from the pointer, smoothed in state.
        let pointer = ui.input(|i| i.pointer.hover_pos());
        let target = if reduced {
            (0.0, 0.0)
        } else if let Some(pos) = pointer.filter(|p| rect.contains(*p)) {
            (
                ((pos.x - rect.center().x) / (width / 2.0)).clamp(-1.0, 1.0),
                ((pos.y - rect.center().y) / (height / 2.0)).clamp(-1.0, 1.0),
            )
        } else {
            (0.0, 0.0)
        };
        self.hero_par.0 += (target.0 - self.hero_par.0) * 0.12;
        self.hero_par.1 += (target.1 - self.hero_par.1) * 0.12;
        let (par_x, par_y) = self.hero_par;
        let focused = ui.ctx().input(|i| i.viewport().focused.unwrap_or(true));
        if !reduced && focused {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(33));
        }
        let p = ui.painter_at(rect);
        let horizon = rect.top() + height * 0.74;
        // Sky: graphite-blue through violet and magenta to orange.
        let sky = [
            (0.0, Color32::from_rgb(20, 27, 51)),
            (0.38, Color32::from_rgb(59, 42, 107)),
            (0.62, Color32::from_rgb(142, 42, 110)),
            (0.82, Color32::from_rgb(214, 69, 112)),
            (1.0, Color32::from_rgb(255, 138, 76)),
        ];
        let steps = 36;
        for i in 0..steps {
            let t0 = i as f32 / steps as f32;
            let t1 = (i + 1) as f32 / steps as f32;
            let col = |t: f32| {
                for w in sky.windows(2) {
                    if t <= w[1].0 {
                        return mix(w[0].1, w[1].1, (t - w[0].0) / (w[1].0 - w[0].0));
                    }
                }
                sky[4].1
            };
            let y0 = rect.top() + (horizon - rect.top()) * t0;
            let y1 = rect.top() + (horizon - rect.top()) * t1 + 1.0;
            p.rect_filled(Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.right(), y1)), CornerRadius::ZERO, col(t0));
        }
        // Stars, upper sky only, slow twinkle (still under reduced motion).
        for i in 0..110u32 {
            let fx = hash01(i * 3 + 11);
            let fy = hash01(i * 7 + 5);
            if fx < 0.42 && fy > 0.35 {
                continue; // keep the title zone clean
            }
            let tw = if reduced { 0.75 } else { 0.65 + 0.35 * (elapsed * (0.7 + hash01(i) * 0.9) + i as f32).sin() };
            let a = ((50.0 + hash01(i * 13) * 130.0) * tw) as u8;
            p.circle_filled(
                pos2(rect.left() + width * fx - par_x * 1.0, rect.top() + height * 0.42 * fy - par_y * 0.5),
                if i % 9 == 0 { 1.7 } else { 1.0 },
                alpha(if i % 5 == 0 { c::CYAN } else { c::WHITE }, a),
            );
        }
        // Thin cloud bands on the art side.
        for i in 0..5u32 {
            let cw = width * (0.16 + hash01(i * 17 + 3) * 0.20);
            let cx = rect.left() + width * (0.52 + hash01(i * 19 + 7) * 0.40) - par_x * 2.0;
            let cyy = rect.top() + height * (0.10 + i as f32 * 0.075);
            p.rect_filled(
                Rect::from_min_size(pos2(cx, cyy), vec2(cw, 5.0 + hash01(i * 23) * 5.0)),
                CornerRadius::same(5),
                alpha(if i % 2 == 0 { c::GRAD_PINK } else { c::GRAD_VIOLET }, 42),
            );
        }
        // The big sun, base near the horizon, halo breathing slowly.
        let sun_c = pos2(rect.left() + width * 0.755 - par_x * 2.0, horizon - height * 0.225 - par_y * 1.0);
        let sun_r = height * 0.30;
        let breathe = if reduced { 1.0 } else { 1.0 + 0.04 * (elapsed * 1.05).sin() };
        for (r_mul, a) in [(2.6f32, 7u8), (2.15, 11), (1.8, 16), (1.52, 22), (1.3, 30), (1.14, 40)] {
            p.circle_filled(sun_c, sun_r * r_mul * breathe, alpha(c::NEON_ORANGE, a));
        }
        let sun_steps = 24;
        for i in 0..sun_steps {
            let t0 = i as f32 / sun_steps as f32;
            let y0 = sun_c.y - sun_r + 2.0 * sun_r * t0;
            let y1 = sun_c.y - sun_r + 2.0 * sun_r * ((i + 1) as f32 / sun_steps as f32) + 1.0;
            let dy = (y0 - sun_c.y).abs().min(sun_r);
            let half = (sun_r * sun_r - dy * dy).max(0.0).sqrt();
            let col = mix(Color32::from_rgb(255, 209, 102), Color32::from_rgb(255, 94, 58), t0);
            p.rect_filled(Rect::from_min_max(pos2(sun_c.x - half, y0), pos2(sun_c.x + half, y1)), CornerRadius::ZERO, col);
        }
        // Three contained cuts in the sun's lower third.
        for (i, gap) in [0.42f32, 0.62, 0.82].iter().enumerate() {
            let y = sun_c.y + sun_r * gap;
            let half = (sun_r * sun_r - (y - sun_c.y).powi(2)).max(0.0).sqrt();
            p.rect_filled(
                Rect::from_min_max(pos2(sun_c.x - half, y), pos2(sun_c.x + half, y + 2.5 + i as f32 * 2.2)),
                CornerRadius::ZERO,
                alpha(Color32::from_rgb(142, 42, 110), 190),
            );
        }
        // Far skyline: violet, hazy, low -- the depth layer.
        let far_ink = Color32::from_rgb(98, 70, 142);
        let mut fx = rect.left() - 30.0 - par_x * 4.0;
        let mut fi = 0u32;
        while fx < rect.right() + 30.0 {
            let bw = 34.0 + hash01(fi * 31 + 2) * 58.0;
            let bh = 30.0 + hash01(fi * 37 + 9).powf(1.3) * 66.0;
            p.rect_filled(
                Rect::from_min_max(pos2(fx, horizon - bh), pos2(fx + bw, horizon + 2.0)),
                CornerRadius::ZERO,
                alpha(far_ink, 190),
            );
            fx += bw + 3.0 + hash01(fi * 41) * 14.0;
            fi += 1;
        }
        // Horizon haze over the far layer's base.
        for i in 0..8 {
            let t = i as f32 / 8.0;
            p.rect_filled(
                Rect::from_min_max(
                    pos2(rect.left(), horizon - 34.0 + 34.0 * t),
                    pos2(rect.right(), horizon - 34.0 + 34.0 * (t + 0.125) + 1.0),
                ),
                CornerRadius::ZERO,
                alpha(Color32::from_rgb(255, 205, 190), (26.0 * t) as u8),
            );
        }
        // Near skyline: varied widths/heights/roofs, lit windows.
        // Buildings near the sun's axis stay low so the disc is never
        // cut through its centre.
        let ink = Color32::from_rgb(11, 15, 28);
        let mut bx = rect.left() - 24.0 - par_x * 7.0;
        let mut bi = 0u32;
        while bx < rect.right() + 24.0 {
            let bw = 40.0 + hash01(bi * 43 + 4) * 78.0;
            let mut bh = 34.0 + hash01(bi * 47 + 8).powf(1.45) * 152.0;
            let centre_dist = ((bx + bw / 2.0) - sun_c.x).abs();
            if centre_dist < sun_r * 1.15 {
                bh = bh.min(height * 0.30);
            }
            let top = horizon - bh;
            let body = mix(ink, Color32::from_rgb(38, 30, 66), hash01(bi * 97 + 3) * 0.55);
            p.rect_filled(Rect::from_min_max(pos2(bx, top), pos2(bx + bw, horizon + 2.0)), CornerRadius::ZERO, alpha(body, 250));
            // Roof variety: stepped top, water tank, antenna.
            match bi % 4 {
                0 => {
                    p.rect_filled(
                        Rect::from_min_max(pos2(bx + bw * 0.22, top - 9.0), pos2(bx + bw * 0.78, top)),
                        CornerRadius::ZERO,
                        alpha(ink, 248),
                    );
                }
                1 => {
                    p.rect_filled(
                        Rect::from_min_max(pos2(bx + bw * 0.62, top - 13.0), pos2(bx + bw * 0.62 + 13.0, top)),
                        CornerRadius::ZERO,
                        alpha(ink, 248),
                    );
                }
                2 => {
                    let ax = bx + bw * 0.5;
                    p.line_segment([pos2(ax, top), pos2(ax, top - 22.0)], Stroke::new(1.6, alpha(ink, 248)));
                    let blink = reduced || (elapsed * 0.5 + bi as f32).fract() < 0.72;
                    if blink {
                        p.circle_filled(pos2(ax, top - 24.0), 2.4, alpha(c::NEON_PINK, 220));
                    }
                }
                _ => {}
            }
            // Windows: a real grid, about a third lit, amber with a
            // few cold cyan, denser toward the horizon.
            let cols = ((bw - 14.0) / 13.0).max(1.0) as u32;
            let rows = ((bh - 16.0) / 16.0).max(1.0) as u32;
            for cx_i in 0..cols {
                for ry_i in 0..rows {
                    let h = hash01(bi * 1009 + cx_i * 131 + ry_i * 17 + 6);
                    let depth = ry_i as f32 / rows.max(1) as f32;
                    if h < 0.36 + depth * 0.22 {
                        let wx = bx + 8.0 + cx_i as f32 * 13.0;
                        let wy = top + 9.0 + ry_i as f32 * 16.0;
                        let flicker = if reduced { 1.0 } else { 0.88 + 0.12 * (elapsed * 0.6 + h * 40.0).sin() };
                        let a = ((120.0 + h * 300.0).min(235.0) * flicker) as u8;
                        p.rect_filled(
                            Rect::from_min_size(pos2(wx, wy), vec2(5.0, 7.0)),
                            CornerRadius::same(1),
                            alpha(if h < 0.035 { c::CYAN } else { Color32::from_rgb(255, 196, 107) }, a),
                        );
                    }
                }
            }
            bx += bw + 4.0 + hash01(bi * 53 + 1) * 16.0;
            bi += 1;
        }
        // Water: dark blue bands, the sun's broken reflection and
        // short window glints, drifting a few px.
        let water_top = horizon;
        for i in 0..10 {
            let t = i as f32 / 10.0;
            let y0 = water_top + (rect.bottom() - water_top) * t;
            let y1 = water_top + (rect.bottom() - water_top) * (t + 0.1) + 1.0;
            p.rect_filled(
                Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.right(), y1)),
                CornerRadius::ZERO,
                mix(Color32::from_rgb(24, 28, 52), Color32::from_rgb(8, 11, 22), t),
            );
        }
        let drift = if reduced { 0.0 } else { (elapsed * 0.8).sin() * 3.0 };
        for i in 0..30u32 {
            let t = i as f32 / 30.0;
            let y = water_top + 5.0 + t * (rect.bottom() - water_top - 12.0);
            let len = sun_r * (0.5 + t * 1.15) * (0.55 + hash01(i * 59 + 3) * 0.75);
            let off = (hash01(i * 61 + 7) - 0.5) * sun_r * 0.9 + drift * (0.4 + t) - par_x * 5.0;
            let a = (185.0 * (1.0 - t * 0.66) * (0.55 + hash01(i * 67) * 0.45)) as u8;
            p.rect_filled(
                Rect::from_min_size(pos2(sun_c.x - len / 2.0 + off, y), vec2(len, 2.6)),
                CornerRadius::same(1),
                alpha(if i % 3 == 0 { c::GRAD_PINK } else { Color32::from_rgb(255, 140, 66) }, a),
            );
        }
        for i in 0..36u32 {
            let gx = rect.left() + hash01(i * 71 + 2) * width - par_x * 5.0;
            let gy = water_top + 6.0 + hash01(i * 73 + 4) * (rect.bottom() - water_top - 14.0);
            p.rect_filled(
                Rect::from_min_size(pos2(gx, gy), vec2(6.0 + hash01(i * 79) * 9.0, 2.0)),
                CornerRadius::same(1),
                alpha(Color32::from_rgb(255, 196, 107), 44),
            );
        }
        // Graphite veil on the text side + a soft floor under PLAY.
        for i in 0..20 {
            let t = i as f32 / 20.0;
            let x0 = rect.left() + width * 0.60 * t;
            let x1 = rect.left() + width * 0.60 * (t + 1.0 / 20.0) + 1.0;
            p.rect_filled(
                Rect::from_min_max(pos2(x0, rect.top()), pos2(x1, rect.bottom())),
                CornerRadius::ZERO,
                alpha(c::BASE, (196.0 * (1.0 - t).powf(1.35)) as u8),
            );
        }
        for i in 0..8 {
            let t = i as f32 / 8.0;
            let y0 = rect.bottom() - height * 0.30 * (1.0 - t);
            p.rect_filled(
                Rect::from_min_max(pos2(rect.left(), y0), pos2(rect.left() + width * 0.58, y0 + height * 0.30 / 8.0 + 1.0)),
                CornerRadius::ZERO,
                alpha(c::BASE, (70.0 * t) as u8),
            );
        }
        corner_mask(&p, rect, 18.0, c::PAGE);
        p.rect_stroke(rect, CornerRadius::same(18), Stroke::new(1.0, alpha(c::WHITE, 26)), StrokeKind::Inside);
        // Text on the veil: eyebrow, two-line title, subtitle, state.
        let x = rect.left() + 36.0;
        let title_size = if width >= 1100.0 { 62.0 } else if width >= 900.0 { 54.0 } else { 44.0 };
        let version = self.root.display_version.clone();
        paint_text(ui, pos2(x, rect.top() + 30.0), Align2::LEFT_CENTER, &format!("BIGBIG \u{b7} {version}"), semi(12.5), c::NEON_ORANGE);
        let line1_y = rect.top() + 30.0 + title_size * 0.62;
        paint_text(ui, pos2(x + 2.0, line1_y + 3.0), Align2::LEFT_CENTER, "BIGBIG", semi(title_size), alpha(Color32::BLACK, 110));
        paint_text(ui, pos2(x, line1_y), Align2::LEFT_CENTER, "BIGBIG", semi(title_size), c::WHITE);
        let line2_y = line1_y + title_size * 0.98;
        paint_text(ui, pos2(x + 2.0, line2_y + 3.0), Align2::LEFT_CENTER, "Launcher", semi(title_size), alpha(Color32::BLACK, 110));
        paint_text(ui, pos2(x, line2_y), Align2::LEFT_CENTER, "Launcher", semi(title_size), mix(c::GRAD_PINK, c::WHITE, 0.18));
        let sub_y = line2_y + title_size * 0.66;
        let sub = fit_label(ui, self.t("hero_sub"), body(), (width * 0.52).max(260.0));
        paint_text(ui, pos2(x, sub_y), Align2::LEFT_CENTER, &sub, body(), c::TEXT);
        let ok = self.ok();
        let ending = !self.running.1.is_empty();
        // One status line only: ready or missing, plus the
        // effective generation (XeSS 6x included). Console and
        // upscaler already live in the inspector and bottom bar.
        let ready_line = if ending {
            self.t("chip_running").to_owned()
        } else if ok {
            format!("{} \u{b7} {}", self.t("ready"), self.fg_effective_label())
        } else {
            self.t("dock_missing").to_owned()
        };
        let ready_line = fit_label(ui, &ready_line, strong(), (width * 0.52).max(260.0));
        let pulse = if reduced { 1.0 } else { 0.78 + 0.22 * (elapsed * 2.6).sin() };
        p.circle_filled(pos2(x + 5.0, sub_y + 26.0), 8.0, alpha(if ok && !ending { c::CYAN } else { c::NEON_ORANGE }, (70.0 * pulse) as u8));
        p.circle_filled(pos2(x + 5.0, sub_y + 26.0), 4.5, if ok && !ending { c::CYAN } else { c::NEON_ORANGE });
        paint_text(ui, pos2(x + 18.0, sub_y + 26.0), Align2::LEFT_CENTER, &ready_line, strong(), c::TEXT);
        // Autosave, discreet pill top right.
        let saving = self.s != self.saved;
        let save_label = self.t(if saving { "hero_saving" } else { "hero_saved" }).to_owned();
        let save_w = ui.fonts_mut(|f| f.layout_no_wrap(save_label.clone(), strong(), c::TEXT).size().x) + 42.0;
        let pill = Rect::from_min_size(pos2(rect.right() - save_w - 18.0, rect.top() + 16.0), vec2(save_w, 32.0));
        p.rect_filled(pill, CornerRadius::same(16), alpha(c::BASE, 190));
        p.rect_stroke(pill, CornerRadius::same(16), Stroke::new(1.0, alpha(if saving { c::NEON_ORANGE } else { c::CYAN }, 170)), StrokeKind::Inside);
        p.circle_filled(pos2(pill.left() + 16.0, pill.center().y), 4.5, if saving { c::NEON_ORANGE } else { c::CYAN });
        paint_text(ui, pos2(pill.left() + 28.0, pill.center().y), Align2::LEFT_CENTER, &save_label, strong(), c::TEXT);
        // Entrance fade (paint only; PLAY was clickable from frame 0).
        if enter < 1.0 {
            p.rect_filled(rect, CornerRadius::same(18), alpha(c::PAGE, (255.0 * (1.0 - enter)) as u8));
            ui.ctx().request_repaint();
        }
    }

    /// The quality switches whose off transition must also put
    /// the title's `settings.ini` keys back to `default` (the
    /// same cleanup their toggles do): snapshot before a preset
    /// apply/undo, compared after by [`Self::quality_switches_off`].
    fn quality_switches(&self) -> [(&'static str, bool); 5] {
        [
            ("quality_shadows", self.s.on("quality_shadows")),
            ("quality_rt", self.s.on("quality_rt")),
            ("quality_reflection", self.s.on("quality_reflection")),
            ("quality_ultra", self.s.on("quality_ultra")),
            ("rt_reduced", self.s.on("rt_reduced")),
        ]
    }

    /// After a preset apply/undo: every quality switch that went
    /// on -> off gets its title-file cleanup, so a `high`/`low`/
    /// `ultra` written earlier does not survive the card that
    /// turned it off. On transitions need nothing here: Play
    /// writes them at each start.
    fn quality_switches_off(&self, before: &[(&'static str, bool); 5]) {
        let Some(layer) = &self.root.layer else { return };
        for (key, was) in before {
            if !was || self.s.on(key) {
                continue;
            }
            let done = match *key {
                "quality_ultra" => play::ultra_off(layer, self.s.get("game_dir")),
                "rt_reduced" => play::rt_reduced_off(layer, self.s.get("game_dir")),
                other => play::quality_group_off(layer, self.s.get("game_dir"), other),
            };
            if let Err(e) = done {
                eprintln!("preset: {key} not put back: {e}");
            }
        }
    }

    /// Ask before applying an image preset, diff first: exactly the
    /// keys that change, the card's own cost note, backup and undo.
    fn ask_image_preset(&mut self, id: &str) {
        if let Some(info) = paths::game_running_info() {
            self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
        } else if let Some(preset) = profiles::find_image_preset(id) {
            let label = self.t(preset.label_key).to_owned();
            let diff = profiles::image_preset_diff(&self.s, preset);
            if diff.is_empty() {
                self.say(fmt(self.t("m_img_already"), &[&label]), Kind::Info);
                return;
            }
            let key_label = |key: &'static str| -> &'static str { match key {
                "texture_detail" => "texture",
                "anisotropy_16x" => "aniso16",
                "amd_texture_distance" => "amd_texdist",
                // V4.31 light combo keys, named in plain words
                // in the diff, never as raw ini keys.
                "crowd_density" => "dens_crowd",
                "traffic_density" => "dens_traffic",
                "rt_reduced" => "cell_rt_reduced",
                "quality_shadows" => "cell_quality_shadows",
                "quality_rt" => "cell_quality_rt",
                "quality_reflection" => "cell_quality_reflection",
                "quality_ultra" => "ultra",
                // V4.36 weekend combo keys, plain words in the diff.
                "frame_generation" => "framegen",
                "ryzen_ds" => "cell_ryzen_ds",
                "ryzen_thin" => "cell_ryzen_thin",
                "stream_log" => "cell_stream_log",
                "draw_packets" => "cell_draw_packets",
                "draw_times" => "cell_draw_times",
                "heap_delta" => "cell_heap_delta",
                other => other,
            } };
            let mut ask = fmt(self.t("m_img_apply_ask"), &[&label]);
            ask.push_str("\n\n");
            for (key, before, after) in &diff {
                ask.push_str(&format!(
                    "~ {}: {} -> {}\n",
                    self.t(key_label(key)),
                    self.label_of(key, before),
                    self.label_of(key, after)
                ));
            }
            ask.push('\n');
            ask.push_str(self.t(preset.note_key));
            self.ask(ask, Kind::Question, Then::ApplyImagePreset(id.to_owned()));
        }
    }

    /// V4.05 Quality cards on Inicio: Fim de semana jogavel
    /// (id `performance`) / Balanced
    /// (Series S) / Detail (Series X) / PS5 Pro (AMD) diagnostic /
    /// Max (Cinematic) as five equal cards in one row at the usual
    /// window, internal render and GPU cost on the card, ATIVO
    /// derived from the current values (cyan edge, pink glow). The
    /// PS5 Pro (AMD) cell only shows where FSR is the path, is never
    /// a default and never suggested; applying is the diff dialog
    /// above, with backup/undo; nothing applies by opening the page.
    fn image_preset_cards(&mut self, ui: &mut egui::Ui) {
        let row_w = ui.available_width();
        // Section header: title + note (search lives in the sidebar).
        let (head_rect, _) = ui.allocate_exact_size(vec2(row_w, 54.0), Sense::hover());
        paint_text(ui, pos2(head_rect.left(), head_rect.top() + 15.0), Align2::LEFT_CENTER, self.t("quality_title"), semi(20.0), c::TEXT);
        let note_full = self.t("quality_note");
        let note_src = if row_w < 980.0 { note_full.split(" \u{b7} ").next().unwrap_or(note_full) } else { note_full };
        let note = fit_label(ui, note_src, small(), row_w.max(200.0));
        paint_text(ui, pos2(head_rect.left(), head_rect.top() + 40.0), Align2::LEFT_CENTER, &note, small(), c::SUB);
        ui.add_space(8.0);
        let fsr = play::has_fsr(self.root.layer.as_ref());
        let (active_label, apply_label, cost_label, axis_ref, rec_label) = (
            self.t("preset_active").to_owned(),
            self.t("preset_apply").to_owned(),
            self.t("img_cost").to_owned(),
            self.t("img_axis_ref").to_owned(),
            self.t("cover_recommended").to_owned(),
        );
        // Suggested for this card by VRAM (the same bands the
        // recommendation explains): detail on 11 GB+, balanced in
        // the middle, performance below 9 GB. A label only.
        let recommended_id = match self.hw.as_ref().map(|h| h.vram_gb) {
            Some(gb) if gb >= 11.0 => "detail",
            Some(gb) if gb < 9.0 => "performance",
            _ => "balanced",
        };
        // Display order: weekend, Balanced, Detail, PS5 Pro, Max.
        let order = ["performance", "balanced", "detail", "ps5pro_amd", "max"];
        let meta = |id: &str| -> (&'static str, &'static str, usize, Color32) {
            match id {
                "performance" => ("50%", "~1280\u{d7}720", 2, c::NEON_BLUE),
                "balanced" => ("67%", "~1707\u{d7}960", 3, c::CYAN),
                "detail" => ("100%", "2560\u{d7}1440", 4, c::NEON_PINK),
                "ps5pro_amd" => ("58.8%", "~1506\u{d7}847", 3, c::NEON_ORANGE),
                _ => ("100%", "2560\u{d7}1440", 5, c::GRAD_VIOLET),
            }
        };
        struct CardData {
            id: &'static str,
            label: String,
            tag: String,
            short: String,
            active: bool,
            recommended: bool,
        }
        let cards: Vec<CardData> = order
            .iter()
            .filter_map(|id| profiles::find_image_preset(id))
            .filter(|preset| preset.id != "ps5pro_amd" || !self.has_nvidia)
            .map(|preset| CardData {
                id: preset.id,
                label: self.t(preset.label_key).to_owned(),
                tag: self.t(&format!("{}_tag", preset.label_key)).to_owned(),
                short: self.t(&format!("{}_short", preset.label_key)).to_owned(),
                active: profiles::image_preset_active(&self.s, preset),
                recommended: preset.id == recommended_id,
            })
            .collect();
        let cols = inicio_card_cols(row_w, cards.len());
        let gap = 14.0;
        let card_w = (row_w - gap * (cols - 1) as f32) / cols as f32;
        let mut act: Option<String> = None;
        for (row_i, chunk) in cards.chunks(cols).enumerate() {
            let (row_rect, _) = ui.allocate_exact_size(vec2(row_w, INICIO_CARD_H), Sense::hover());
            for (col_i, card) in chunk.iter().enumerate() {
                let idx = row_i * cols + col_i;
                let enter = self.enter(0.10 + idx as f32 * motion::STAGGER);
                let base = Rect::from_min_size(
                    pos2(row_rect.left() + col_i as f32 * (card_w + gap), row_rect.top()),
                    vec2(card_w, INICIO_CARD_H),
                );
                let hover_resp = ui.interact(base, ui.scope_id().with(("img_card", card.id)), Sense::hover());
                let hover_t = motion::ease_out(ui.ctx().animate_bool_with_time(
                    hover_resp.id.with("hover"),
                    hover_resp.hovered() && !motion::reduced(),
                    0.12,
                ));
                let lift = -3.0 * hover_t + (1.0 - enter) * 14.0;
                let rect = base.translate(vec2(0.0, lift));
                let (pct, axis, cost, accent) = meta(card.id);
                let p = ui.painter_at(base.expand(8.0));
                // Shadow, then the surface (one step of vertical depth).
                p.rect_filled(rect.translate(vec2(0.0, 5.0 + 3.0 * hover_t)), CornerRadius::same(16), alpha(Color32::BLACK, if card.active { 120 } else { 80 }));
                gradient_fill_v(&p, rect, 16.0, mix(c::ELEVATED, accent, if card.active { 0.16 } else { 0.05 }), c::CARD);
                if card.active {
                    p.rect_stroke(rect.expand(2.0), CornerRadius::same(18), Stroke::new(2.0, alpha(c::NEON_PINK, 130)), StrokeKind::Inside);
                    p.rect_stroke(rect, CornerRadius::same(16), Stroke::new(2.0, c::CYAN), StrokeKind::Inside);
                } else {
                    let border = mix(c::BORDER, accent, 0.25 + 0.55 * hover_t);
                    p.rect_stroke(rect, CornerRadius::same(16), Stroke::new(1.0 + hover_t * 0.5, border), StrokeKind::Inside);
                }
                // Accent tick at the top, in the card's own colour.
                p.rect_filled(
                    Rect::from_min_size(pos2(rect.left() + 16.0, rect.top() + 12.0), vec2(26.0, 4.0)),
                    CornerRadius::same(2),
                    accent,
                );
                let ix = rect.left() + 16.0;
                let iw = rect.width() - 32.0;
                let name = fit_label(ui, &card.label, semi(17.0), iw - if card.active { 74.0 } else { 0.0 });
                paint_text(ui, pos2(ix, rect.top() + 30.0), Align2::LEFT_CENTER, &name, semi(17.0), c::TEXT);
                if card.active {
                    let pill_w = ui.fonts_mut(|f| f.layout_no_wrap(active_label.clone(), semi(11.0), c::TEXT).size().x) + 22.0;
                    let pill = Rect::from_min_size(pos2(rect.right() - pill_w - 14.0, rect.top() + 18.0), vec2(pill_w, 24.0));
                    gradient_fill_colors(&p, pill, 12.0, c::PLAY_GRAD_A, c::PLAY_GRAD_B, 1.0);
                    paint_text(ui, pill.center(), Align2::CENTER_CENTER, &active_label, semi(11.0), c::WHITE);
                }
                let rec_w = if card.recommended {
                    ui.fonts_mut(|f| f.layout_no_wrap(rec_label.clone(), semi(12.0), c::TEXT).size().x) + 10.0
                } else {
                    0.0
                };
                let tag = fit_label(ui, &card.tag, semi(12.0), (iw - rec_w).max(40.0));
                paint_text(ui, pos2(ix, rect.top() + 48.0), Align2::LEFT_CENTER, &tag, semi(12.0), accent);
                if card.recommended {
                    let tag_w = ui.fonts_mut(|f| f.layout_no_wrap(tag.clone(), semi(12.0), c::TEXT).size().x);
                    paint_text(ui, pos2(ix + tag_w + 10.0, rect.top() + 48.0), Align2::LEFT_CENTER, &rec_label, semi(12.0), c::CYAN);
                }
                // Internal render: the comparable number.
                let pct_rect = paint_text(ui, pos2(ix, rect.top() + 72.0), Align2::LEFT_CENTER, pct, semi(26.0), c::WHITE);
                paint_text(
                    ui,
                    pos2(pct_rect.right() + 8.0, rect.top() + 78.0),
                    Align2::LEFT_CENTER,
                    &format!("{axis} {axis_ref}"),
                    small(),
                    c::SUB,
                );
                // Two-line short note, clipped to its slot so every
                // card keeps the same anatomy.
                let galley = ui.fonts_mut(|f| f.layout(card.short.clone(), small(), c::SUB, iw));
                p.with_clip_rect(Rect::from_min_size(pos2(ix, rect.top() + 88.0), vec2(iw, 26.0)))
                    .galley(pos2(ix, rect.top() + 88.0), galley, c::SUB);
                // GPU cost segments, above the button.
                paint_text(ui, pos2(ix, rect.top() + 120.0), Align2::LEFT_CENTER, &cost_label, small(), c::DIM);
                let seg_w = 24.0;
                let seg_total = seg_w * 5.0 + 4.0 * 4.0;
                for s_i in 0..5 {
                    let sx = rect.right() - 16.0 - seg_total + s_i as f32 * (seg_w + 4.0);
                    p.rect_filled(
                        Rect::from_min_size(pos2(sx, rect.top() + 117.0), vec2(seg_w, 6.0)),
                        CornerRadius::same(3),
                        if s_i < cost { accent } else { c::FIELD },
                    );
                }
                // Apply, full inner width; the active card says so.
                let btn = Rect::from_min_size(pos2(ix, rect.bottom() - 44.0), vec2(iw, 34.0));
                let btn_hit = Rect::from_min_size(pos2(base.left() + 16.0, base.bottom() - 44.0), vec2(iw, 34.0));
                let enabled = fsr && !card.active;
                let bresp = ui.interact(btn_hit, ui.scope_id().with(("img_apply", card.id)), Sense::click());
                let bdown = enabled && bresp.is_pointer_button_down_on();
                let bsurface = if bdown { btn.shrink(1.0) } else { btn };
                if card.active {
                    p.rect_filled(bsurface, CornerRadius::same(11), alpha(c::NEON_PINK, 42));
                    p.rect_stroke(bsurface, CornerRadius::same(11), Stroke::new(1.0, alpha(c::CYAN, 190)), StrokeKind::Inside);
                    paint_text(ui, bsurface.center(), Align2::CENTER_CENTER, &active_label, semi(13.5), c::TEXT);
                } else {
                    let fill = if !enabled {
                        c::FIELD_OFF
                    } else if bdown {
                        c::FIELD_DOWN
                    } else if bresp.hovered() {
                        c::FIELD_HOVER
                    } else {
                        c::FIELD
                    };
                    p.rect_filled(bsurface, CornerRadius::same(11), fill);
                    p.rect_stroke(
                        bsurface,
                        CornerRadius::same(11),
                        Stroke::new(1.0, if enabled && bresp.hovered() { accent } else { c::BORDER_STRONG }),
                        StrokeKind::Inside,
                    );
                    paint_text(ui, bsurface.center(), Align2::CENTER_CENTER, &apply_label, semi(13.5), if enabled { c::TEXT } else { c::DIM });
                }
                if bresp.has_focus() {
                    p.rect_stroke(btn.expand(2.0), CornerRadius::same(13), Stroke::new(1.5, c::CYAN), StrokeKind::Inside);
                }
                if enter < 1.0 {
                    p.rect_filled(base, CornerRadius::same(16), alpha(c::PAGE, (255.0 * (1.0 - enter)) as u8));
                    ui.ctx().request_repaint();
                }
                if enabled && bresp.clicked() {
                    act = Some(card.id.to_owned());
                }
            }
            if row_i + 1 < cards.len().div_ceil(cols) {
                ui.add_space(gap);
            }
        }
        if let Some(id) = act {
            self.ask_image_preset(&id);
        }
    }

    fn view_content(&mut self, ui: &mut egui::Ui) {
        match (self.page, self.section) {
            (0, "system") => self.page_system(ui),
            (0, _) => {
                self.inicio_hero(ui);
                self.page_game(ui);
            }
            (1, _) => {
                self.page_display(ui);
                ui.add_space(18.0);
                self.quality_upscale(ui);
            }
            (2, "fg") => self.page_fg(ui),
            (2, _) => self.quality_detail(ui),
            (8, _) => self.page_amd(ui),
            (9, "warp") => self.page_warp(ui),
            (9, "news") => self.news_block(ui),
            (9, _) => self.fixes_block(ui),
            (3, _) | (4, _) => {
                self.page_controls(ui);
                ui.add_space(18.0);
                head(ui, self.t("tab_options"), false);
                self.page_options(ui);
            }
            (6, _) => self.page_mods(ui),
            (5, _) => self.page_advanced(ui),
            _ => self.page_tools(ui),
        }
    }

    // ---- pages ----


    /// The logs' zip on its thread (Suporte/Apoio and the This PC block share
    /// it): the result is said when it ends, the window never freezes.
    fn start_log_zip(&mut self) {
        if let Some(l) = self.root.layer.clone()
            && self.bg_rx.is_none()
        {
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let _ = tx.send(BgMsg::Zip(services::log_zip(&l).is_some()));
            });
            self.bg_rx = Some(rx);
        }
    }

    /// "Este PC": the card, screen, RAM and commit limit as read, whether the
    /// PC is ready, and the three support actions that used to hide in
    /// Suporte/Apoio (memory fix when memory is short, logs zip, A/B
    /// comparator). Nothing here changes a setting by itself.
    fn this_pc(&mut self, ui: &mut egui::Ui) {
        if self.mem_cache.as_ref().is_none_or(|(lang, _)| *lang != self.lang) {
            self.mem_cache = Some((self.lang, system::memory_check(self.lang)));
        }
        let mem_warn = self.mem_cache.as_ref().and_then(|(_, w)| w.clone());
        let (ram, commit) = system::memory();
        let gb = |b: u64| (b as f64 / f64::from(1u32 << 30)).round() as u64;
        let ready = self.ok() && mem_warn.as_ref().is_none_or(|(_, block)| !*block);
        let mut rows: Vec<(&str, String)> = Vec::new();
        match &self.hw {
            Some(hw) => {
                rows.push(("pc_gpu", format!("{} \u{b7} {:.0} GB", hw.gpu, hw.vram_gb)));
                rows.push(("pc_screen", format!("{}x{} \u{b7} {} Hz", hw.screen_w, hw.screen_h, hw.hz)));
                if let Some(d) = &hw.driver {
                    rows.push(("st_driver", format!("{} \u{b7} {}", d.version, d.month_year())));
                }
            }
            None => rows.push(("pc_gpu", self.t("pc_wait").to_owned())),
        }
        if ram > 0 {
            rows.push(("pc_ram", format!("{} GB", gb(ram))));
            rows.push(("pc_commit", format!("{} GB", gb(commit))));
        }
        let (title, note, state, state_color) = (
            self.t("pc_title").to_owned(),
            self.t("pc_note").to_owned(),
            self.t(if ready { "pc_ready" } else { "pc_attention" }).to_owned(),
            if ready { c::NEON_BLUE } else { c::NEON_ORANGE },
        );
        let labels: Vec<String> = rows.iter().map(|(k, _)| self.t(k).to_owned()).collect();
        let (zip_label, bench_label, fix_label) = (
            self.t("b_zip").to_owned(),
            self.t("b_bench_go").to_owned(),
            self.t("pc_fix_memory").to_owned(),
        );
        let can_zip = self.root.layer.is_some() && self.bg_rx.is_none();
        let mut act = "";
        egui::Frame::new()
            .fill(c::CARD)
            .stroke(Stroke::new(1.0, c::BORDER))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&title).font(semi(17.0)).color(c::TEXT));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(&state).font(strong()).color(state_color));
                    });
                });
                ui.add_space(3.0);
                ui.add(egui::Label::new(RichText::new(&note).font(desc()).color(c::SUB)).wrap());
                ui.add_space(10.0);
                for ((_, value), label) in rows.iter().zip(&labels) {
                    ui.horizontal(|ui| {
                        ui.set_min_height(28.0);
                        ui.allocate_ui_with_layout(vec2(250.0, 28.0), Layout::left_to_right(Align::Center), |ui| {
                            ui.set_min_width(250.0);
                            ui.add(egui::Label::new(RichText::new(label).font(body()).color(c::SUB)).wrap());
                        });
                        ui.add(egui::Label::new(RichText::new(value).font(strong()).color(c::TEXT)).truncate());
                    });
                }
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                    ui.add_enabled_ui(can_zip, |ui| {
                        if button(ui, &zip_label, false, 150.0, 38.0).clicked() {
                            act = "zip";
                        }
                    });
                    if button(ui, &bench_label, false, 190.0, 38.0).clicked() {
                        act = "bench";
                    }
                    if mem_warn.is_some() && button(ui, &fix_label, true, 190.0, 38.0).clicked() {
                        act = "memory";
                    }
                });
            });
        ui.add_space(14.0);
        match act {
            "zip" => self.start_log_zip(),
            "bench" => {
                self.go_view(7, "");
                self.goto_ab = true;
            }
            "memory" => {
                if let Some((w, _)) = mem_warn {
                    self.ask(w, Kind::Warning, Then::VirtualMemory);
                }
            }
            _ => {}
        }
    }

    /// The choices changed since the window opened, before -> after, with a
    /// restore. The choices save as they change, so this is the honest form
    /// of "unsaved changes": what this session changed, said plainly.
    fn session_card(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("session_title"), false);
        let diff = self.s.diff(&self.session_start);
        if diff.is_empty() {
            banner(ui, self.t("session_none"), false);
            return;
        }
        let name_of = |key: &str| -> String {
            let title = match key {
                "frame_generation" => "framegen",
                "texture_detail" => "texture",
                "stream_budget" => "budget",
                "texture_upgrades" => "upgrades",
                "crowd_density" => "dens_crowd",
                "traffic_density" => "dens_traffic",
                "frame_rate" => "rate",
                "window_mode" => "window",
                "screen_size" => "screen",
                "even_pacing" => "pacing",
                "mouse_sens" => "sens",
                "invert_y" => "invert",
                "ds_triggers" => "triggers",
                "sdl_pads" => "sdl",
                "perf_panel" => "perf",
                "weather_fix" => "weather",
                "anisotropy_16x" => "aniso16",
                "amd_texture_distance" => "amd_texdist",
                "antilag2" => "amd_antilag",
                "amd_neural" => "amd_neural",
                "amd_neural_fg" => "amd_neural_fg",
                "amd_neural_dynamic_mfg" => "amd_dynamic_mfg",
                "amd_neural_mfg_target" => "amd_mfg_target",
                "amd_neural_preset" => "amd_neural_preset",
                "amd_neural_runtime" => "amd_neural_runtime",
                "amd_neural_passes" => "amd_neural_passes",
                "amd_neural_scale" => "amd_neural_scale",
                "fsr_fg_pacing" => "fsr_fg_pacing",
                "detail_lod" => "detail_lod",
                "detail_post" => "detail_post",
                "drain_visible_extra" => "cell_drain_extra",
                "diag_counters" => "cell_diag",
                "detile_joblist" => "cell_detile_joblist",
                "detile_joblist_group" => "cell_detile_group",
                "heap_kernel_shadow" => "cell_heap_kernel",
                "heap_kernel_emit" => "cell_heap_kernel_emit",
                "ryzen_thin" => "cell_ryzen_thin",
                "thin_priority_demand" => "cell_thin_demand",
                "ryzen_ds" => "cell_ryzen_ds",
                "ryzen_early" => "cell_ryzen_early",
                "cores_reserve1" => "cell_cores_reserve1",
                "pipeline_inworld_1" => "cell_pipeline1",
                "recording_6" => "cell_recording6",
                "paging_heartbeat_stats" => "cell_paging_hb",
                "kept_trim_outside" => "cell_kept_trim",
                "hosted_retry" => "cell_hosted_retry",
                "dynamic_chunk" => "cell_dynamic_chunk",
                "async_compute" => "cell_async_compute",
                "remake_stats" => "cell_remake_stats",
                "copy_flush_stats" => "cell_copy_flush_stats",
                "root_stats" => "cell_root_stats",
                "detile_joblist_small" => "cell_detile_small",
                "heap_k2_shadow" => "cell_heap_k2",
                "pipeline_prebind_compute" => "cell_prebind_compute",
                "gpu_card_times" => "cell_gpu_times",
                "shader_f16_native" => "cell_f16_native",
                "detile_joblist_lds" => "cell_detile_lds",
                "heap_hold_move" => "cell_heap_hold_move",
                "heap_resolve_no_clone" => "cell_heap_resolve_no_clone",
                "heap_checksum_once" => "cell_heap_checksum_once",
                "wide_left_atomic" => "cell_wide_left_atomic",
                "card_compare_tree" => "cell_card_compare_tree",
                "card_fetch_one_barrier" => "cell_card_fetch_one_barrier",
                "card_state_hoist" => "cell_card_state_hoist",
                "shader_opt_scan" => "cell_shader_opt_scan",
                "shader_licm_probe" => "cell_shader_licm_probe",
                "recording_order" => "cell_recording_order",
                "recording_boost" => "cell_recording_boost",
                "lens_prepass_skip" => "cell_lens_prepass_skip",
                "stream_pool_12g" => "cell_stream_pool_12g",
                "xma_simd" => "cell_xma_simd",
                "hybrid_um_shadow" => "cell_hybrid_um_shadow",
                "barrier_batch" => "cell_barrier_batch",
                "slab_reuse" => "cell_slab_reuse",
                "async_log" => "cell_async_log",
                "heap_compare_sample" => "cell_heap_compare_sample",
                "card_before_lazy" => "cell_card_before_lazy",
                "send_early_out" => "cell_send_early_out",
                "pipeline_inworld_4" => "cell_pipeline4",
                "drain_carry" => "cell_drain_carry",
                "fsr_fg_proxy" => "cell_fsr_fg_proxy",
                "recording_time_sample" => "cell_recording_time_sample",
                "vram_governor_enforce" => "cell_vram_governor_enforce",
                "denoiser_raw" => "cell_denoiser_raw",
                "quality_shadows" => "cell_quality_shadows",
                "quality_rt" => "cell_quality_rt",
                "quality_reflection" => "cell_quality_reflection",
                "rt_reduced" => "cell_rt_reduced",
                "rt_no_hits" => "cell_rt_no_hits",
                "thin_empty_skip" => "cell_thin_empty_skip",
                "dispatch_clamp" => "cell_dispatch_clamp",
                "made_ready" => "cell_made_ready",
                "mips_visible_prio" => "cell_mips_visible_prio",
                "mips_expected_boost" => "cell_mips_expected_boost",
                "mips_take_unlocked" => "cell_mips_take_unlocked",
                "reaper_batch" => "cell_reaper_batch",
                "pace_precise" => "cell_pace_precise",
                "card_compare_merge_runs" => "cell_card_compare_merge_runs",
                "antiflash_count" => "cell_antiflash_count",
                "compiler_guard" => "cell_compiler_guard",
                "mip_bias" => "cell_mip_bias",
                "zlib_store" => "cell_zlib_store",
                "no_shader_replace" => "cell_no_shader_replace",
                "texture_distance_high_mat" => "cell_texture_distance_high_mat",
                "ds_yield" => "cell_ds_yield",
                "inflate_libdeflate" => "cell_inflate_libdeflate",
                "ds_tex_prio" => "cell_ds_tex_prio",
                "landing_prio" => "cell_landing_prio",
                "ds_priority" => "cell_ds_priority",
                "dred_diag" => "cell_dred_diag",
                "queue_why_stats" => "cell_queue_why_stats",
                "cull_suspect_stats" => "cell_cull_suspect_stats",
                "kept_mips" => "cell_kept_mips",
                "pipeline_cache_carry" => "cell_pipeline_cache_carry",
                "pressure_governor" => "cell_pressure_governor",
                "submit_ahead" => "cell_submit_ahead",
                "submit_coalesce" => "cell_submit_coalesce",
                "detile_bytes" => "cell_detile_bytes",
                "pass_submit_census" => "cell_pass_submit_census",
                "route_warm" => "cell_route_warm",
                "route_index" => "cell_route_index",
                "session_report" => "cell_session_report",
                "ds_cache_gb" => "cell_ds_cache_gb",
                "audio_decode" => "cell_audio_decode",
                "gpu_crash_guard" => "cell_gpu_crash_guard",
                "night_window_barrier" => "cell_night_window_barrier",
                "kept_lru2" => "cell_kept_lru2",
                "vram_other_warn" => "cell_vram_other_warn",
                "shader_census" => "cell_shader_census",
                "join_wait_stats" => "cell_join_wait_stats",
                "dropped_reason_stats" => "cell_dropped_reason_stats",
                "heap_batch_resolve" => "cell_heap_batch_resolve",
                "barrier_dedup_conditional" => "cell_barrier_dedup_conditional",
                "route_lru_sampled" => "cell_route_lru_sampled",
                "tex_footprint_cache" => "cell_tex_footprint_cache",
                "ds_store_reserve" => "cell_ds_store_reserve",
                "empty_list_stats" => "cell_empty_list_stats",
                "fsr_barrier_stats" => "cell_fsr_barrier_stats",
                "tlas_reuse_stats" => "cell_tlas_reuse_stats",
                "heap_delta" => "cell_heap_delta",
                "stream_log" => "cell_stream_log",
                "draw_packets" => "cell_draw_packets",
                "draw_times" => "cell_draw_times",
                "show_last_session" => "cell_show_last_session",
                "pipeline_reuse_diag" => "cell_pipeline_reuse_diag",
                "async_saves" => "cell_async_saves",
                "fast_bcpack" => "cell_fast_bcpack",
                "queue_ram_stats" => "cell_queue_ram_stats",
                "heap_hold_vec_shadow" => "cell_heap_hold_vec_shadow",
                "tex_time_to_visible" => "cell_tex_time_to_visible",
                "pipeline_wait" => "wait",
                "priority" => "prio",
                "mods" => "mods_load",
                "memory_check" => "mem_check",
                "language" => "game_language",
                "extra" => "extra_title",
                other => other,
            };
            let t = self.t(title);
            if t == title { key.to_owned() } else { t.to_owned() }
        };
        let lines: Vec<String> = diff
            .iter()
            .take(14)
            .map(|(key, before, after)| {
                format!("{}: {} \u{2192} {}", name_of(key), self.label_of(key, before), self.label_of(key, after))
            })
            .collect();
        let more = diff.len().saturating_sub(lines.len());
        let restore_label = self.t("session_restore").to_owned();
        let mut restore = false;
        egui::Frame::new()
            .fill(c::CARD)
            .stroke(Stroke::new(1.0, c::BORDER))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                for line in &lines {
                    ui.add(egui::Label::new(RichText::new(line).font(body()).color(c::SUB)).wrap());
                    ui.add_space(2.0);
                }
                if more > 0 {
                    ui.label(RichText::new(format!("+{more}")).font(body()).color(c::DIM));
                }
                ui.add_space(8.0);
                if button(ui, &restore_label, false, 210.0, 38.0).clicked() {
                    restore = true;
                }
            });
        ui.add_space(10.0);
        if restore {
            self.ask(self.t("session_ask").to_owned(), Kind::Question, Then::RestoreSession);
        }
    }

    /// Ask before applying an engine preset, with the diff shown
    /// first (what joins, changes, is kept, is removed, and the
    /// cache-epoch warning). Shared by the Suporte/Apoio chips and
    /// the Inicio preset cards: one path, one diff, one undo.
    fn ask_preset(&mut self, id: &str) {
        if let Some(info) = paths::game_running_info() {
            self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
        } else if let Some(preset) = profiles::find_preset(id) {
            let diff = profiles::preset_diff(&self.s, preset);
            let label = self.t(preset.label_key).to_owned();
            let prepare = preset.needs_prepare || diff.identity_changed;
            let mut ask = fmt(
                self.t(if prepare { "m_preset_apply_prepare_ask" } else { "m_preset_apply_ask" }),
                &[&label],
            );
            ask.push_str("\n\n");
            ask.push_str(&self.preset_diff_text(&diff));
            if diff.identity_changed {
                ask.push_str("\n\n");
                ask.push_str(self.t("m_preset_identity"));
            }
            self.ask(ask, Kind::Question, Then::ApplyPreset(id.to_owned()));
        }
    }

    /// V4.03 Inicio preset cards: the existing engine presets as
    /// comparable cards in BIGBIG's palette. The active one carries
    /// a pink border and an ATIVO seal (never colour alone); a
    /// custom configuration seals as personalizado and no card is
    /// active. Applying is the same diff dialog as Suporte/Apoio,
    /// with the same undo. Nothing is applied by opening the page.
    fn preset_cards(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("grp_presets_home"), false);
        let note_w = ui.available_width();
        ui.scope_builder(egui::UiBuilder::new().max_rect(Rect::from_min_size(ui.cursor().min, vec2(note_w, 200.0))), |ui| {
            ui.add(egui::Label::new(RichText::new(self.t("preset_home_note")).font(desc()).color(c::SUB)).wrap());
        });
        ui.add_space(8.0);
        let summary = preset_summary(self.s.get("profile"));
        let suggested = suggested_preset(self.hw.as_ref().map(|h| h.vram_gb));
        let (active_label, custom_label, suggested_label, apply_label, undo_label) = (
            self.t("preset_active").to_owned(),
            self.t("preset_custom").to_owned(),
            self.t("preset_suggested").to_owned(),
            self.t("preset_apply").to_owned(),
            self.t("b_preset_undo").to_owned(),
        );
        let cards: Vec<(&'static str, String, String, bool, bool)> = profiles::ENGINE_PRESETS
            .iter()
            .map(|preset| {
                (
                    preset.id,
                    self.t(preset.label_key).to_owned(),
                    self.t(preset.note_key).to_owned(),
                    summary == PresetSummary::Active(preset.id.to_owned()),
                    preset.id == suggested,
                )
            })
            .collect();
        let can_undo = self.last_preset_backup.as_ref().is_some_and(|b| b.is_file());
        let mut act: Option<String> = None;
        let mut undo = false;
        let row_w = ui.available_width();
        let cols = if row_w >= 640.0 { 3usize } else { 2usize };
        let card_w = (row_w - 10.0 * (cols - 1) as f32) / cols as f32;
        for chunk in cards.chunks(cols) {
          ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(10.0, 10.0);
            for (id, label, note, active, is_suggested) in chunk {
                let w = card_w;
                egui::Frame::new()
                    .fill(c::CARD)
                    .stroke(Stroke::new(if *active { 1.5 } else { 1.0 }, if *active { c::ACCENT } else { c::BORDER }))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(w - 24.0);
                        ui.vertical(|ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.label(RichText::new(label).font(strong()).color(c::TEXT));
                                if *active {
                                    ui.label(RichText::new(&active_label).font(strong()).color(c::ACCENT));
                                }
                                if *is_suggested {
                                    ui.label(RichText::new(&suggested_label).font(desc()).color(c::NEON_BLUE));
                                }
                            });
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(RichText::new(note).font(desc()).color(c::SUB)).wrap());
                            ui.add_space(8.0);
                            if button(ui, &apply_label, *active, 110.0, 34.0).clicked() {
                                act = Some((*id).to_owned());
                            }
                        });
                    });
            }
          });
          ui.add_space(10.0);
        }
        ui.horizontal_wrapped(|ui| {
            if summary == PresetSummary::Custom {
                ui.label(RichText::new(&custom_label).font(strong()).color(c::NEON_ORANGE));
            }
            if can_undo && button(ui, &undo_label, false, 150.0, 32.0).clicked() {
                undo = true;
            }
        });
        ui.add_space(8.0);
        if let Some(id) = act {
            self.ask_preset(&id);
        }
        if undo {
            if let Some(info) = paths::game_running_info() {
                self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
            } else if let Some(backup) = self.last_preset_backup.clone() {
                let ask = fmt(self.t("m_preset_undo_ask"), &[&backup.display().to_string()]);
                self.ask(ask, Kind::Question, Then::UndoPreset(backup));
            }
        }
    }

    /// V4.05 readiness strip on Inicio: five equal cells in one
    /// surface (game, profile/extra, update, shaders, running),
    /// real state or no cell; only the already-blocking states
    /// block, warnings never do. Toward the minimum it wraps 3+2
    /// with the same cell width, never unequal pills.
    fn readiness_chips(&mut self, ui: &mut egui::Ui) {
        let game_ok = self.game_state() == GameExe::Ok;
        let running = !self.running.1.is_empty();
        let overrides = self
            .root
            .layer
            .as_ref()
            .map(|layer| play::extra_overrides(&self.s, layer).len())
            .unwrap_or(0);
        let update = self.upd.as_ref().map(|rel| rel.tag.clone());
        let shaders_current = self.s.get("shaders_seen") == self.root.display_version;
        let states = chip_states(game_ok, running, overrides, update.is_some(), shaders_current);
        let profile_text = match preset_summary(self.s.get("profile")) {
            PresetSummary::Active(id) => {
                let label = profiles::find_preset(&id).map(|p| self.t(p.label_key)).unwrap_or(&id);
                fmt(self.t("chip_profile_named"), &[label])
            }
            PresetSummary::Named(name) => fmt(self.t("chip_profile_named"), &[&name]),
            PresetSummary::Custom => self.t("chip_profile_custom").to_owned(),
        };
        let chips: Vec<(ChipState, String)> = vec![
            (states[0], self.t(if game_ok { "chip_game_ok" } else { "chip_game_missing" }).to_owned()),
            (
                states[1],
                if overrides > 0 {
                    fmt(self.t("chip_extra"), &[&overrides.to_string()])
                } else {
                    profile_text
                },
            ),
            (
                states[2],
                match &update {
                    Some(tag) => fmt(self.t("chip_update"), &[tag]),
                    None => self.t("chip_update_none").to_owned(),
                },
            ),
            (states[3], self.t(if shaders_current { "chip_shaders_ok" } else { "chip_shaders_first" }).to_owned()),
            (states[4], self.t(if running { "chip_running" } else { "chip_not_running" }).to_owned()),
        ];
        let row_w = ui.available_width();
        let cols = if row_w >= 980.0 { 5usize } else { 3usize };
        let gap = 12.0;
        let cell_w = (row_w - gap * (cols - 1) as f32) / cols as f32;
        let enter = self.enter(0.34);
        for (row_i, chunk) in chips.chunks(cols).enumerate() {
            let (row_rect, _) = ui.allocate_exact_size(vec2(row_w, 58.0), Sense::hover());
            let lift = (1.0 - enter) * 10.0;
            let p = ui.painter_at(row_rect.expand(4.0));
            for (col_i, (state, text)) in chunk.iter().enumerate() {
                let cell = Rect::from_min_size(
                    pos2(row_rect.left() + col_i as f32 * (cell_w + gap), row_rect.top() + lift),
                    vec2(cell_w, 58.0),
                );
                let color = match state {
                    ChipState::Ok => c::CYAN,
                    ChipState::Warn | ChipState::Blocked => c::WARN,
                };
                gradient_fill_v(&p, cell, 14.0, c::ELEVATED, c::CARD);
                p.rect_stroke(
                    cell,
                    CornerRadius::same(14),
                    Stroke::new(1.0, if *state == ChipState::Blocked { c::NEON_ORANGE } else { c::BORDER }),
                    StrokeKind::Inside,
                );
                p.circle_filled(pos2(cell.left() + 20.0, cell.center().y), 8.0, alpha(color, 52));
                p.circle_filled(pos2(cell.left() + 20.0, cell.center().y), 4.5, color);
                let (title, detail) = match text.split_once(": ") {
                    Some((a, b)) => (a.to_owned(), b.to_owned()),
                    None => (text.clone(), String::new()),
                };
                let text_w = cell_w - 48.0;
                let title = fit_label(ui, &title, semi(13.5), text_w);
                if detail.is_empty() {
                    paint_text(ui, pos2(cell.left() + 38.0, cell.center().y), Align2::LEFT_CENTER, &title, semi(13.5), c::TEXT);
                } else {
                    paint_text(ui, pos2(cell.left() + 38.0, cell.center().y - 11.0), Align2::LEFT_CENTER, &title, semi(13.5), c::TEXT);
                    let detail = fit_label(ui, &detail, small(), text_w);
                    paint_text(ui, pos2(cell.left() + 38.0, cell.center().y + 12.0), Align2::LEFT_CENTER, &detail, small(), c::SUB);
                }
            }
            if enter < 1.0 {
                p.rect_filled(row_rect, CornerRadius::same(14), alpha(c::PAGE, (255.0 * (1.0 - enter)) as u8));
                ui.ctx().request_repaint();
            }
            if row_i + 1 < chips.len().div_ceil(cols) {
                ui.add_space(gap);
            }
        }
    }

    /// V4.35 last-session card (idea of the Bogdy Launcher
    /// 2.1.0's post-session summary + one-click rollback,
    /// reimplemented): collapsed on Play, base FPS in the title,
    /// frame generation named as a mode and never multiplied in,
    /// delta only when nothing recorded diverged, x dismisses
    /// this session, the Advanced switch hides the card for
    /// good, and the rollback button reuses the update page's
    /// exact flow. Data is read once on open / on game close.
    fn last_session_card(&mut self, ui: &mut egui::Ui) {
        if !self.s.on("show_last_session") {
            return;
        }
        let Some(last) = self.last_session.clone() else { return };
        if self.s.get("last_session_dismissed") == last.stamp {
            return;
        }
        let title = match &last.summary {
            Some(s) => fmt(
                self.t("last_session_title_fps"),
                &[&format!("{:.1}", s.avg_fps)],
            ),
            None => self.t("last_session_title").to_owned(),
        };
        let (mut dismiss, mut rollback) = (false, false);
        egui::CollapsingHeader::new(RichText::new(title).font(strong()).color(c::TEXT))
            .default_open(false)
            .show(ui, |ui| {
                ui.add(egui::Label::new(
                    RichText::new(self.t("last_session_note")).font(desc()).color(c::SUB),
                ).wrap());
                ui.add_space(6.0);
                match &last.summary {
                    Some(s) => {
                        ui.label(RichText::new(fmt(
                            self.t("last_session_line"),
                            &[
                                &format!("{:.1}", s.avg_fps),
                                &format!("{:.1}", s.low1_fps),
                                &format!("{:.1}", s.p95_ms),
                                &s.frames.to_string(),
                            ],
                        )).font(body()).color(c::TEXT));
                    }
                    None => {
                        ui.label(RichText::new(self.t("last_session_short")).font(body()).color(c::TEXT));
                    }
                }
                match &last.context {
                    Some(ctx) => {
                        ui.label(RichText::new(fmt(
                            self.t("last_session_context"),
                            &[&ctx.version, &ctx.resolution, &ctx.upscaler, &ctx.frame_generation, &ctx.vsync],
                        )).font(desc()).color(c::SUB));
                    }
                    None => {
                        ui.label(RichText::new(self.t("last_session_no_context")).font(desc()).color(c::SUB));
                    }
                }
                if let Some(d) = &last.delta {
                    ui.label(RichText::new(fmt(
                        self.t("last_session_delta"),
                        &[&format!("{:+.1}", d.avg_fps), &format!("{:+.1}", d.low1_fps)],
                    )).font(body()).color(c::TEXT));
                } else if !last.diverged.is_empty() {
                    let shown = last.diverged.iter().take(3).cloned().collect::<Vec<_>>().join("; ");
                    let more = last.diverged.len().saturating_sub(3);
                    let shown = if more > 0 { format!("{shown}; +{more}") } else { shown };
                    ui.add(egui::Label::new(RichText::new(fmt(
                        self.t("last_session_diverged"),
                        &[&shown],
                    )).font(desc()).color(c::SUB)).wrap());
                }
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| {
                    if let Some(prev) = self.upd_previous.clone()
                        && self.running.1.is_empty()
                        && button(ui, &fmt(self.t("upd_rollback"), &[&prev]), false, 220.0, 32.0).clicked()
                    {
                        rollback = true;
                    }
                    if button(ui, self.t("last_session_dismiss"), false, 160.0, 32.0).clicked() {
                        dismiss = true;
                    }
                });
            });
        ui.add_space(10.0);
        if dismiss {
            self.s.set("last_session_dismissed", last.stamp.as_str());
        }
        if rollback && let Some(prev) = self.upd_previous.clone() {
            let text = fmt(self.t("upd_rollback_ask"), &[&prev, &self.root.display_version]);
            self.ask(text, Kind::Question, Then::Rollback);
        }
    }

    fn page_game(&mut self, ui: &mut egui::Ui) {
        // V4.05 launch order: Quality cards, readiness strip, then
        // the engine presets, This PC and the rest below the fold in
        // a centred column (forms do not stretch to hero width).
        // Clean cover: image presets, then console + engine
        // settings. Everything else is folded into "Mais opcoes"
        // in page_game_rest; nothing was removed.
        ui.add_space(16.0);
        self.image_preset_cards(ui);
        ui.add_space(18.0);
        let avail = ui.available_width();
        let col_w = avail.min(980.0);
        let inset = ((avail - col_w) / 2.0).max(0.0);
        ui.horizontal(|ui| {
            ui.add_space(inset);
            ui.vertical(|ui| {
                ui.set_width(col_w);
                ui.set_max_width(col_w);
                self.page_game_rest(ui);
            });
        });
    }

    fn page_game_rest(&mut self, ui: &mut egui::Ui) {
        self.last_session_card(ui);
        self.picker_card(ui, "console", "console", "console_note", true);
        self.preset_cards(ui);
        // A driver of the card older than half a year: said, with the maker's page, until the
        // player dismisses it for that driver (a laptop maker's driver may be all there is).
        if let Some(d) = self.hw.as_ref().and_then(|h| h.driver.clone())
            && d.age_days() > system::DRIVER_OLD_DAYS
            && self.s.get("driver_dismissed") != d.version
        {
            let note = fmt(self.t("drv_old_note"), &[&d.month_year(), &d.version]);
            let (mut open, mut dismiss) = (false, false);
            card(ui, self.t("drv_old"), &note, true, |ui| {
                open = button(ui, self.t("b_driver"), false, 120.0, 32.0).clicked();
                dismiss = button(ui, self.t("b_driver_dismiss"), false, 120.0, 32.0).clicked();
            });
            if open {
                paths::open(d.page);
            }
            if dismiss {
                self.s.set("driver_dismissed", d.version.as_str());
            }
        }
        // Windows holding the PC below its speed (battery saver, the battery, a saving plan or
        // power mode): said while it lasts, read again every few seconds.
        if self.power.0.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(5)) {
            self.power = (Some(std::time::Instant::now()), system::power_limit());
        }
        if let Some(why) = self.power.1 {
            banner(ui, &fmt(self.t("power_note"), &[self.t(why)]), true);
        }
        // V4.29: another program holding over 1 GiB of the card,
        // named with its GB; a warning only, Play is never
        // blocked. Read at most every 30 s (a PDH query and a
        // process snapshot), and not at all with the switch off.
        if self.s.on("vram_other_warn") {
            if self.vram_other.0.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(30)) {
                self.vram_other = (Some(std::time::Instant::now()), system::other_vram_hog());
            }
            if let Some((name, gb)) = &self.vram_other.1 {
                banner(ui, &fmt(self.t("vram_other_note"), &[name, gb]), true);
            }
        }
        // Folded away, not removed: Este PC, game folder,
        // recommendation, prepare shaders, saved profiles,
        // readiness chips, status and session. It opens by
        // itself when something is missing or shaders are
        // preparing, so nobody gets stuck looking for it.
        let cover_force_open = !self.ok()
            || matches!(self.task.as_ref().map(|t| &t.work), Some(Work::Prepare));
        ui.add_space(6.0);
        egui::CollapsingHeader::new(RichText::new(self.t("cover_more")).font(strong()).color(c::TEXT))
            .open(if cover_force_open { Some(true) } else { None })
            .show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(self.t("cover_more_note")).font(desc()).color(c::SUB)).wrap());
                ui.add_space(10.0);
                self.readiness_chips(ui);
                ui.add_space(14.0);
            self.this_pc(ui);
            head(ui, self.t("grp_game"), true);
            // The game folder: a field and Browse.
            let mut dir = self.s.get("game_dir").to_owned();
            let mut browse = false;
            let mut dir_focused = false;
            egui::Frame::new().fill(c::CARD).stroke(Stroke::new(1.0, c::BORDER)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(18, 14)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(self.t("game_folder")).font(title_font()));
                ui.add_space(4.0);
                ui.label(RichText::new(self.t("browse_desc")).font(desc()).color(c::SUB));
                ui.add_space(10.0);
                ui.horizontal_wrapped(|ui| {
                    let bw = ui.fonts_mut(|f| f.layout_no_wrap(self.t("browse").to_owned(), body(), c::TEXT).size().x) + 36.0;
                    dir_focused = ui
                        .add_sized(vec2((ui.available_width() - bw - 10.0).max(200.0), 36.0), egui::TextEdit::singleline(&mut dir).font(body()).align(Align2::LEFT_CENTER).margin(vec2(10.0, 6.0)))
                        .has_focus();
                    browse = button(ui, self.t("browse"), false, bw, 36.0).clicked();
                });
            });
            ui.add_space(10.0);
            if browse && self.folder_rx.is_none() {
                let (tx, rx) = channel();
                let (title, start) = (self.t("browse_desc"), dir.clone());
                std::thread::spawn(move || {
                    let _ = tx.send(paths::pick_folder(title, &start, false));
                });
                self.folder_rx = Some((rx, "game_dir"));
            }
            // As typed while the field has focus (trimming the trailing
            // backslash each frame made "D:\\Games" impossible to type).
            self.s.set("game_dir", if dir_focused { dir.as_str() } else { dir.trim_end_matches('\\') });
            // The suggestion for this PC.
            let note = match &self.hw {
                Some(hw) => fmt(
                    self.t("reco_note"),
                    &[&hw.gpu, &format!("{:.0}", hw.vram_gb), &hw.screen_w.to_string(), &hw.screen_h.to_string(), &hw.hz.to_string(), &format!("{:.0}", hw.ram_gb)],
                ),
                None => self.t("reco_wait").to_owned(),
            };
            let mut reco = false;
            let has_hw = self.hw.is_some();
            card(ui, self.t("reco"), &note, true, |ui| {
                ui.add_enabled_ui(has_hw, |ui| reco = button(ui, self.t("b_reco"), false, 120.0, 32.0).clicked());
            });
            if reco {
                self.recommend(false, false);
            }
            // "Preparar shaders": make the pipelines earlier runs listed
            // now, without opening the game, so the next start skips the
            // compiling bar. On the card itself: the phase, the real
            // made / total count with its percent and bar (a spinner
            // while the total is still 0), and cancel.
            {
                let preparing = matches!(self.task.as_ref().map(|t| &t.work), Some(Work::Prepare));
                if !preparing && !self.prepare_samples.is_empty() {
                    self.prepare_samples.clear();
                }
                let report = if preparing {
                    self.task
                        .as_ref()
                        .and_then(|t| t.progress.lock().ok().and_then(|p| play::PrepareProgress::decode(&p)))
                        .unwrap_or(play::PrepareProgress { phase: play::PreparePhase::Starting, made: 0, of: 0, loaded: 0, skipped: 0, made_without: 0, reason_code: 0 })
                } else {
                    play::PrepareProgress { phase: play::PreparePhase::Starting, made: 0, of: 0, loaded: 0, skipped: 0, made_without: 0, reason_code: 0 }
                };
                let cancelling = preparing && self.prepare_cancel.load(std::sync::atomic::Ordering::Relaxed);
                let mut note = self.t("t_prepare_note").to_owned();
                if preparing {
                    let phase = self.t(match report.phase {
                        play::PreparePhase::Starting => "prepare_phase_starting",
                        play::PreparePhase::Compiling => "prepare_phase_compiling",
                        play::PreparePhase::Saving => "prepare_phase_saving",
                        play::PreparePhase::Done => "prepare_phase_saving",
                    });
                    // V4.21: ETA from this run's samples (stable
                    // total only) and, at done, the reuse summary
                    // with the manifest reason in plain words.
                    if self.prepare_samples.last().map(|&(_, m, o)| (m, o))
                        != Some((report.made, report.of))
                    {
                        self.prepare_samples
                            .push((std::time::Instant::now(), report.made, report.of));
                    }
                    let base = self.prepare_samples.first().map(|&(at, _, _)| at);
                    let samples: Vec<(f64, u64, u64)> = self
                        .prepare_samples
                        .iter()
                        .map(|&(at, m, o)| {
                            (base.map_or(0.0, |b| at.duration_since(b).as_secs_f64()), m, o)
                        })
                        .collect();
                    let eta = play::prepare_eta_s(&samples);
                    let eta_text = eta.map_or_else(String::new, |s| {
                        if s >= 90 {
                            fmt(self.t("prepare_eta_min"), &[&(s.div_ceil(60)).to_string()])
                        } else {
                            fmt(self.t("prepare_eta_s"), &[&s.to_string()])
                        }
                    });
                    let summary = if report.phase == play::PreparePhase::Done
                        && (report.loaded + report.skipped + report.made_without) > 0
                    {
                        let reason = self.t(match report.reason_code {
                            1 => "prepare_reason_loaded",
                            2 => "prepare_reason_stale",
                            3 => "prepare_reason_new_driver",
                            4 => "prepare_reason_absent",
                            5 => "prepare_reason_blobs_off",
                            _ => "prepare_reason_other",
                        });
                        format!(
                            "\n{} ({reason})",
                            fmt(
                                self.t("prepare_summary"),
                                &[
                                    &report.loaded.to_string(),
                                    &report.skipped.to_string(),
                                    &report.made_without.to_string(),
                                ],
                            )
                        )
                    } else {
                        String::new()
                    };
                    note = format!(
                        "{note}\n{}{eta_text}{summary}",
                        prepare_status_line(phase, report)
                    );
                }
                let can = self.ok() && self.task.is_none() && !self.upd_installing && self.cache_clean_rx.is_none() && self.running.1.is_empty();
                let (mut start, mut cancel) = (false, false);
                let (prepare_label, busy_label, cancel_label) = (
                    self.t("b_prepare").to_owned(),
                    self.t(if cancelling { "b_prepare_cancelling" } else { "b_prepare_busy" }).to_owned(),
                    self.t("b_prepare_cancel").to_owned(),
                );
                card(ui, self.t("t_prepare"), &note, true, |ui| {
                    if preparing {
                        ui.vertical(|ui| {
                            match (report.fraction(), report.percent()) {
                                (Some(fill), Some(percent)) => {
                                    ui.add(egui::ProgressBar::new(fill).desired_width(320.0).text(format!("{percent}%")));
                                }
                                _ => {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                    });
                                }
                            }
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                                // The busy label is a state, not a button.
                                ui.add_enabled_ui(false, |ui| {
                                    let _ = button(ui, &busy_label, true, 190.0, 32.0);
                                });
                                ui.add_enabled_ui(!cancelling, |ui| {
                                    cancel = button(ui, &cancel_label, false, 120.0, 32.0).clicked();
                                });
                            });
                        });
                    } else {
                        ui.add_enabled_ui(can, |ui| {
                            start = button(ui, &prepare_label, true, 190.0, 32.0).clicked();
                        });
                    }
                });
                if start {
                    self.prepare_click();
                }
                if cancel {
                    self.prepare_cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }

            // Saved profiles/slots live on Jogar now (same card, same files).
            let bw = ["b_profile_save", "b_profile_delete", "b_preset_undo"]
                .iter()
                .map(|k| ui.fonts_mut(|f| f.layout_no_wrap(self.t(k).to_owned(), body(), c::TEXT).size().x) + 36.0)
                .fold(120.0, f32::max);
            self.profiles_card(ui, bw);
            head(ui, self.t("grp_status"), false);
            self.status(ui);
            self.session_card(ui);
            });
        ui.add_space(10.0);
    }

    /// Sistema: game language/prompts/intro (from Jogar), update
    /// check on open and reset to defaults (from Ferramentas). The
    /// launcher language itself stays in the header picker.
    fn page_system(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("grp_game"), true);
        self.picker_card(ui, "language", "game_language", "game_language_note", true);
        self.picker_card(ui, "prompts", "prompts", "prompts_note", true);
        self.toggle_card(ui, "skip_intro", "skip_intro", "skip_intro_note", true);
        head(ui, self.t("grp_launcher"), false);
        self.toggle_card(ui, "check_updates", "check_updates", "check_updates_note", true);
        let bw = ui.fonts_mut(|f| f.layout_no_wrap(self.t("b_reset").to_owned(), body(), c::TEXT).size().x) + 36.0;
        let mut reset = false;
        card(ui, self.t("t_reset"), self.t("t_reset_note"), true, |ui| {
            reset = button(ui, self.t("b_reset"), false, bw.max(120.0), 32.0).clicked();
        });
        if reset {
            self.ask(self.t("m_reset"), Kind::Question, Then::Reset);
        }
    }

    fn status(&mut self, ui: &mut egui::Ui) {
        let layer = self.root.layer.clone();
        let l = layer.as_ref();
        if self.cache_mb.is_none() && let Some(layer) = l {
            self.cache_mb = Some(paths::folder_mb(&paths::cache_dir(&layer.home, self.s.get("cache_dir"))));
        }
        #[derive(Clone, Copy, PartialEq)]
        enum Dot {
            Good,
            Warn,
            Bad,
        }
        let mut rows: Vec<(&str, Dot, String, String, Option<deps::Set>)> = Vec::new();
        let found = self.t("found").to_owned();
        match l {
            Some(layer) => rows.push(("st_layer", Dot::Good, found.clone(), layer.exe.display().to_string(), None)),
            None => rows.push(("st_layer", Dot::Bad, self.t("not_found").to_owned(), String::new(), None)),
        }
        if play::has_agility(l) {
            rows.push(("st_agility", Dot::Good, found.clone(), l.map(|l| l.bin.join("D3D12").join("D3D12Core.dll").display().to_string()).unwrap_or_default(), None));
        } else {
            rows.push(("st_agility", Dot::Bad, self.t("agility_missing").to_owned(), String::new(), Some(deps::Set::Agility)));
        }
        if play::has_fsr(l) {
            rows.push(("st_fsr", Dot::Good, found.clone(), l.map(|l| l.bin.join("fsr").display().to_string()).unwrap_or_default(), None));
        } else {
            rows.push(("st_fsr", Dot::Warn, self.t("fsr_missing").to_owned(), String::new(), Some(deps::Set::Fsr)));
        }
        if self.has_nvidia {
            if play::has_dlss(l) {
                rows.push(("st_dlss", Dot::Good, found.clone(), l.map(|l| l.bin.join("dlss").display().to_string()).unwrap_or_default(), None));
            } else {
                rows.push(("st_dlss", Dot::Warn, self.t("dlss_missing").to_owned(), String::new(), Some(deps::Set::Dlss)));
            }
        }
        if play::has_xess(l) {
            rows.push(("st_xess", Dot::Good, found.clone(), l.map(|l| l.bin.join("xess").display().to_string()).unwrap_or_default(), None));
        } else {
            rows.push(("st_xess", Dot::Warn, self.t("xess_missing").to_owned(), String::new(), Some(deps::Set::Xess)));
        }
        // Streamline: NVIDIA cards only (DLSS frame generation's other backend, OptiScaler's way in).
        if self.has_nvidia {
            if play::has_streamline(l) {
                rows.push(("st_streamline", Dot::Good, found.clone(), l.map(|l| l.bin.join("streamline").display().to_string()).unwrap_or_default(), None));
            } else {
                rows.push(("st_streamline", Dot::Warn, self.t("streamline_missing").to_owned(), String::new(), Some(deps::Set::Streamline)));
            }
        }
        if self.s.on("sdl_pads") {
            if play::has_sdl(l) {
                rows.push(("st_sdl", Dot::Good, found.clone(), l.map(|l| l.bin.join("sdl").display().to_string()).unwrap_or_default(), None));
            } else {
                rows.push(("st_sdl", Dot::Warn, self.t("sdl_missing").to_owned(), String::new(), Some(deps::Set::Sdl)));
            }
        }
        // Resizable BAR: the game's buffers written straight into the card's memory (1.7.1);
        // without it each frame takes longer to prepare.
        // Off in use but on in the card (or unknown): this Windows or driver gives no way to map
        // it, not the BIOS (1.7.5: the card was said off when it was on).
        match self.hw.as_ref().map(|h| (h.rebar, h.bar)) {
            // A card with no Resizable BAR at all: nothing to turn on, said plainly.
            _ if self.hw.as_ref().is_some_and(|h| h.bar_none) => {
                rows.push(("st_rebar", Dot::Warn, self.t("rebar_none").to_owned(), self.t("rebar_none_tip").to_owned(), None))
            }
            Some((Some(true), _)) => rows.push(("st_rebar", Dot::Good, self.t("rebar_on").to_owned(), self.t("rebar_tip").to_owned(), None)),
            Some((Some(false), Some(false))) => rows.push(("st_rebar", Dot::Warn, self.t("rebar_off").to_owned(), self.t("rebar_tip").to_owned(), None)),
            Some((Some(false), _)) => rows.push(("st_rebar", Dot::Warn, self.t("rebar_unused").to_owned(), self.t("rebar_unused_tip").to_owned(), None)),
            _ => {}
        }
        if let Some(d) = self.hw.as_ref().and_then(|h| h.driver.clone()) {
            let old = d.age_days() > system::DRIVER_OLD_DAYS;
            let text = fmt(self.t(if old { "drv_state_old" } else { "drv_state" }), &[&d.month_year(), &d.version]);
            rows.push(("st_driver", if old { Dot::Warn } else { Dot::Good }, text, d.page.to_owned(), None));
        }
        let dir = self.s.get("game_dir").trim().to_owned();
        let game = match self.game_state() {
            GameExe::Ok => (Dot::Good, self.t("game_ok").to_owned()),
            GameExe::Empty(n) => (Dot::Bad, fmt(self.t("game_empty"), &[&paths::format_bytes(n)])),
            GameExe::Cloud => (Dot::Bad, self.t("game_cloud").to_owned()),
            GameExe::Missing => (Dot::Bad, if dir.is_empty() { self.t("game_none") } else { self.t("game_wrong") }.to_owned()),
        };
        rows.push(("st_game", game.0, game.1, dir, None));
        match (l, self.cache_mb) {
            (Some(layer), Some(mb)) => rows.push((
                "st_cache",
                Dot::Good,
                if mb == 0 { self.t("cache_empty").to_owned() } else { fmt(self.t("cache_mb"), &[&mb.to_string()]) },
                paths::cache_dir(&layer.home, self.s.get("cache_dir")).display().to_string(),
                None,
            )),
            _ => rows.push(("st_cache", Dot::Bad, "-".to_owned(), String::new(), None)),
        }
        let busy = self.task.is_some();
        let mut get: Option<deps::Set> = None;
        egui::Frame::new().fill(c::CARD).stroke(Stroke::new(1.0, c::BORDER)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(16, 12)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let name_w = rows.iter().map(|r| ui.fonts_mut(|f| f.layout_no_wrap(self.t(r.0).to_owned(), body(), c::TEXT).size().x)).fold(0.0, f32::max) + 24.0;
            for (n, (key, dot, value, tip, set)) in rows.iter().enumerate() {
                if n > 0 {
                    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
                    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, c::BORDER));
                }
                ui.horizontal(|ui| {
                    ui.set_min_height(34.0);
                    let (r, _) = ui.allocate_exact_size(vec2(16.0, 34.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 5.0, match dot {
                        Dot::Good => c::GOOD,
                        Dot::Warn => c::WARN,
                        Dot::Bad => c::BAD,
                    });
                    let w = name_w.min(ui.available_width() * 0.45);
                    ui.allocate_ui_with_layout(vec2(w, 34.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.set_min_width(w);
                        ui.add(egui::Label::new(RichText::new(self.t(key)).font(body())).truncate());
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if let Some(set) = set {
                            let url = match set {
                                deps::Set::Agility => paths::AGILITY_PAGE,
                                deps::Set::Fsr => paths::FSR_PAGE,
                                deps::Set::Dlss => paths::DLSS_PAGE,
                                deps::Set::Xess => paths::XESS_PAGE,
                                deps::Set::Sdl => paths::SDL_PAGE,
                                deps::Set::Streamline => paths::STREAMLINE_PAGE,
                            };
                            let r = ui.add_enabled_ui(!busy && self.root.layer.is_some(), |ui| button(ui, self.t("get_it"), false, 60.0, 28.0)).inner;
                            if r.on_hover_text(format!("{}\n{url}", self.t("get_it_tip"))).clicked() {
                                get = Some(*set);
                            }
                        }
                        let resp = ui.add(egui::Label::new(RichText::new(value).font(body()).color(c::TEXT)).truncate());
                        if !tip.is_empty() {
                            resp.on_hover_text(tip);
                        }
                    });
                });
            }
        });
        ui.add_space(10.0);
        if let Some(task) = &self.task
            && let Work::Deps(_) = task.work
        {
            let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
            banner(ui, &format!("… {p}"), false);
        }
        if let Some(set) = get {
            self.start_task(Work::Deps(vec![set]));
        }
    }

    fn page_display(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("grp_window"), true);
        self.picker_card(ui, "window_mode", "window", "window_note", true);
        if system::displays().len() > 1 || self.s.get("monitor") != "primary" {
            self.picker_card(ui, "monitor", "monitor", "monitor_note", true);
        }
        self.picker_card(ui, "resolution", "resolution", "resolution_note", true);
        self.toggle_card(ui, "screen_size", "screen", "screen_note", true);
        head(ui, self.t("grp_frame"), false);
        // The cap: any whole number of frames a second, typed, dragged or stepped one by one.
        let mut rate = play::frame_rate(self.s.get("frame_rate"));
        card(ui, self.t("rate"), self.t("rate_note"), true, |ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let mut slider = rate as f32;
                    neon_slider(ui, &mut slider, *play::RATE_RANGE.start() as f32, *play::RATE_RANGE.end() as f32, 1.0, 190.0);
                    rate = slider.round() as u32;
                    ui.add_sized(vec2(82.0, 32.0), egui::DragValue::new(&mut rate).range(play::RATE_RANGE).speed(0.25).suffix(" FPS"));
                });
                ui.horizontal(|ui| {
                    for v in [30, 40, 60, 120, 240] {
                        if chip_button(ui, &v.to_string(), rate == v, 42.0, 32.0).clicked() {
                            rate = v;
                        }
                    }
                });
            });
        });
        let rate = rate.clamp(*play::RATE_RANGE.start(), *play::RATE_RANGE.end());
        self.s.set("frame_rate", rate.to_string());
        self.toggle_card(ui, "vsync", "vsync", "vsync_note", true);
        self.toggle_card(ui, "hdr", "hdr", "hdr_note", true);
        let mut tenths = (self.s.get("exposure").parse::<f64>().unwrap_or(0.0) * 10.0).round() as i32;
        let lang = self.lang;
        card(ui, self.t("exposure"), self.t("exposure_note"), true, |ui| {
            let v = f64::from(tenths) / 10.0;
            let mut shown = if tenths == 0 { "0.0".to_owned() } else { format!("{v:+.1}") };
            if lang.decimal_comma() {
                shown = shown.replace('.', ",");
            }
            ui.label(RichText::new(shown).font(strong()).color(c::TEXT));
            let mut slider = tenths as f32;
            let r = neon_slider(ui, &mut slider, -20.0, 20.0, 1.0, 210.0);
            tenths = slider.round() as i32;
            if r.double_clicked() {
                tenths = 0;
            }
        });
        let v = f64::from(tenths) / 10.0;
        self.s.set("exposure", if tenths == 0 { "0".to_owned() } else { format!("{v:.1}") });
        banner(ui, self.t("live_note"), false);
    }

    /// Graficos, second half: upscaler choices (the frame-generation
    /// picker itself lives on its own page now).
    fn quality_upscale(&mut self, ui: &mut egui::Ui) {
        // The same preset truth as Jogar, at the top of Graficos --
        // active preset, named profile, or custom.
        let summary = match preset_summary(self.s.get("profile")) {
            PresetSummary::Active(id) => {
                let label = profiles::find_preset(&id).map(|p| self.t(p.label_key)).unwrap_or(&id);
                fmt(self.t("preset_summary"), &[label])
            }
            PresetSummary::Named(name) => fmt(self.t("preset_summary"), &[&name]),
            PresetSummary::Custom => self.t("preset_summary_custom").to_owned(),
        };
        banner(ui, &summary, false);
        let (fsr, dlss, denoiser_warn, divergence) = self.gfx_io();
        // Title left, presets right; in the minimum window's column they
        // stack instead of painting over each other.
        let narrow = ui.available_width() < 560.0;
        if narrow {
            ui.label(RichText::new(self.t("grp_aa")).font(semi(17.0)).color(c::TEXT));
            ui.add_space(6.0);
        }
        ui.horizontal_wrapped(|ui| {
            if !narrow {
                ui.label(RichText::new(self.t("grp_aa")).font(semi(17.0)).color(c::TEXT));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                for (key, value, label) in [("pre_fps", "fsr performance", "v_fsr_performance"), ("pre_balanced", "fsr quality", "v_fsr_quality"), ("pre_best", "fsr native", "v_fsr_native")] {
                    let sel = self.s.get("upscaler") == value && self.s.get("fsr_version") == "newest" && self.s.get("sharpening") == "default";
                    let r = ui.add_enabled_ui(fsr, |ui| chip_button(ui, self.t(key), sel, 60.0, 32.0));
                    if r.inner.on_hover_text(fmt(self.t("pre_tip"), &[self.t(label)])).clicked() {
                        self.s.set("upscaler", value);
                        self.s.set("fsr_version", "newest");
                        self.s.set("sharpening", "default");
                    }
                }
                ui.label(RichText::new(self.t("presets")).font(desc()).color(c::SUB));
            });
        });
        ui.add_space(4.0);
        self.picker_card(ui, "upscaler", "upscaler", "upscaler_note", true);
        let uses_fsr = fsr && self.s.get("upscaler") != "game taa";
        // Clancy's upscaler at PLAY (`play::menu_choices`): DLSS where its DLL is here, else the
        // same mode by FSR; FSR where its DLLs are. Frame generation needs one of them: its inputs
        // come with the upscaler's dispatch. DLSS alone is enough (1.7.7: it asked for FSR).
        let chosen = self.s.get("upscaler").to_owned();
        let upscaled = if chosen.starts_with("dlss ") { dlss || fsr } else { chosen.starts_with("fsr ") && fsr };
        self.picker_card(ui, "fsr_version", "fsr_version", "fsr_version_note", uses_fsr);
        self.slider_card(ui, "sharpening", "sharpening", "sharpening_note", upscaled);
        let up = self.s.get("upscaler");
        if !fsr && !dlss {
            banner(ui, self.t("no_upscaler"), true);
        } else if !upscaled && up != "game taa" {
            banner(ui, self.t("no_fsr"), true);
        } else if up.ends_with(" native") && self.s.get("console") == "series-s" {
            // The Series S profile has no room for native size at boot: PLAY makes it quality.
            banner(ui, self.t("native_series_s"), true);
        } else if !up.ends_with(" native") && up != "game taa" {
            banner(ui, self.t("upscaling_note"), false);
        }
        // Reflection/GI denoiser turned down or off with no
        // DLSS Ray Reconstruction replacing it: said out
        // loud, never restored in silence. Restoring is a
        // decision with a cost (F10 / preset), not ours.
        if denoiser_warn {
            banner(ui, self.t("denoiser_off_warn"), true);
        }
        // The game's menu (F10) changed the upscaler, vsync
        // or frame generation away from the launcher's
        // choices: said out loud with both values, never
        // overwritten in silence (the audited case was FSR
        // Quality in the launcher, Ultra Quality in F10 --
        // a third more pixels with the card already full).
        if !divergence.is_empty() {
            banner(
                ui,
                &fmt(self.t("settings_divergence_warn"), &[&divergence.join(", ")]),
                true,
            );
        }
        // V4.21: name it when the preset extra keeps the
        // VRAM governor in shadow over the enforce cell
        // (effective stays shadow; enforce is a later step).
        if play::governor_shadow_wins(&self.s) {
            banner(ui, self.t("banner_governor_shadow"), true);
        }
        // V4.22: name submit/pressure divergence the same way.
        if play::submit_extra_wins(&self.s) {
            banner(ui, self.t("banner_submit_extra"), true);
        }
        if play::pressure_holds_governor(&self.s) {
            banner(ui, self.t("banner_pressure_governor"), true);
        }
    }

    /// Detalhe: texture/memory, population, detail and ultra, plus
    /// the AMD image/RT cards that used to sit on the AMD page --
    /// same keys, each rendered once.
    fn quality_detail(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("grp_memory"), true);
        self.picker_card(ui, "texture_detail", "texture", "texture_note", true);
        // V4.02 image options (Clancy 1.9.4 switches): off by default,
        // the measured cost in the note, and where `extra` (a preset)
        // already sets the variable the page says so -- the switch is
        // never silently not the truth.
        // V4.26: the AMD image switches (AF 16x, distant texture) moved
        // to the AMD tab, same keys; the extra-override banner below
        // stays here where the preset chips are.
        let mut image_extra: Vec<String> = Vec::new();
        for (name, screen) in [
            ("CLANCY_ANISOTROPY", if self.s.on("anisotropy_16x") { "16" } else { "off" }),
            ("CLANCY_AMD_TEXTURE_DISTANCE", if self.s.on("amd_texture_distance") { "1" } else { "off" }),
        ] {
            if let Some(v) = play::extra_value(&self.s, name)
                && v != screen
            {
                image_extra.push(format!("{}: {screen} -> {v}", self.flag_display(name)));
            }
        }
        if !image_extra.is_empty() {
            banner(ui, &fmt(self.t("extra_override"), &[&image_extra.join(", ")]), true);
        }
        self.slider_card(ui, "stream_budget", "budget", "budget_note", true);
        // Card memory, information only (no switch): the saving of the
        // 8 GB class is visible where it applies and plainly off on a
        // 16 GB card, where an economy preset would only blur textures.
        if let Some(hw) = &self.hw
            && let Some(small) = play::vram_saving_small_card(Some(hw.vram_gb))
        {
            let budget = if self.s.get("stream_budget") == "default" {
                self.t("v_default").to_owned()
            } else {
                format!("{} MB", self.s.get("stream_budget"))
            };
            let state = self.t(if small { "mem_saving_small" } else { "mem_saving_off" });
            let text = fmt(self.t("mem_info"), &[&format!("{:.0}", hw.vram_gb), &budget, state]);
            banner(ui, &text, false);
        }
        if play::pool_native_inert(&self.s, self.hw.as_ref().map(|h| h.vram_gb)) {
            banner(ui, self.t("pool_native_inert"), true);
        }
        self.slider_card(ui, "texture_upgrades", "upgrades", "upgrades_note", true);
        head(ui, self.t("grp_population"), false);
        self.slider_card(ui, "crowd_density", "dens_crowd", "dens_crowd_note", true);
        self.slider_card(ui, "traffic_density", "dens_traffic", "dens_traffic_note", true);
        // V4.27 Detail (paridade Jaxe): LOD e pos pelas chaves reais do
        // titulo, sombras/RT/reflexo+GI pelos grupos que ja existiam
        // (movidos do Avancado, mesmas chaves, sem duplicar). Default
        // nao escreve nada: nenhuma qualidade baixa escondida.
        head(ui, self.t("grp_detail"), false);
        self.picker_card(ui, "detail_lod", "detail_lod", "detail_lod_note", true);
        self.picker_card(ui, "detail_post", "detail_post", "detail_post_note", true);
        for key in ["quality_shadows", "quality_rt", "quality_reflection"] {
            let was = self.s.on(key);
            let (title, note) = match key {
                "quality_shadows" => ("cell_quality_shadows", "cell_quality_shadows_note"),
                "quality_rt" => ("cell_quality_rt", "cell_quality_rt_note"),
                _ => ("cell_quality_reflection", "cell_quality_reflection_note"),
            };
            self.toggle_card(ui, key, title, note, true);
            if was && !self.s.on(key) && let Some(layer) = &self.root.layer
                && let Err(e) = play::quality_group_off(layer, self.s.get("game_dir"), key)
            {
                eprintln!("quality group not put back: {e}");
            }
        }
        head(ui, self.t("grp_ultra"), false);
        let was_ultra = self.s.on("quality_ultra");
        self.toggle_card(ui, "quality_ultra", "ultra", "ultra_note", true);
        if was_ultra
            && !self.s.on("quality_ultra")
            && let Some(layer) = &self.root.layer
            && let Err(e) = play::ultra_off(layer, self.s.get("game_dir"))
        {
            eprintln!("ultra quality not put back: {e}");
        }
        let amd = !self.known_non_amd();
        head(ui, self.t("grp_amd_image"), false);
        self.toggle_card(ui, "anisotropy_16x", "aniso16", "aniso16_note", amd);
        let gpu = self.hw.as_ref().map(|h| (h.gpu.as_str(), h.vram_gb));
        if play::amd_texture_distance_visible(gpu) {
            self.toggle_card(ui, "amd_texture_distance", "amd_texdist", "amd_texdist_note", amd);
        }
        self.toggle_card(ui, "lens_prepass_skip", "cell_lens_prepass_skip", "cell_lens_prepass_skip_note", amd);
        head(ui, self.t("grp_amd_rt"), false);
        let was_rt_reduced = self.s.on("rt_reduced");
        self.toggle_card(ui, "rt_reduced", "cell_rt_reduced", "cell_rt_reduced_note", amd);
        if was_rt_reduced && !self.s.on("rt_reduced") && let Some(layer) = &self.root.layer
            && let Err(e) = play::rt_reduced_off(layer, self.s.get("game_dir"))
        {
            eprintln!("reduced ray tracing not put back: {e}");
        }
    }


    /// Geracao de quadros: ONE picker, always visible, writing the
    /// three keys coherently through `fgpick` (the same truth PLAY
    /// runs). Suite entries never hide: a chip says whether the
    /// suite is downloaded. Below: latency/pacing and the
    /// OptiScaler installation status (status, not a selection).
    fn page_fg(&mut self, ui: &mut egui::Ui) {
        let amd = !self.known_non_amd();
        let suite_ready = self.amd_status().is_some_and(|st| st.present);
        let current = fgpick::current(self.s.get("frame_generation"), self.s.on("amd_neural"), self.s.get("amd_neural_fg"));
        // Entries for this card: MVFG any card, DLSS by NVIDIA
        // generation, XeSS 2x native, then the suite entries.
        let mut entries: Vec<(fgpick::FgPick, String)> = vec![
            (fgpick::FgPick::Off, self.t("v_off_f").to_owned()),
            (fgpick::FgPick::Native("fsr 2x".into()), "FSR 2\u{d7}".to_owned()),
            (fgpick::FgPick::Native("mvfg 2x".into()), "MVFG 2\u{d7}".to_owned()),
            (fgpick::FgPick::Native("mvfg 3x".into()), "MVFG 3\u{d7}".to_owned()),
            (fgpick::FgPick::Native("mvfg 4x".into()), "MVFG 4\u{d7}".to_owned()),
        ];
        if self.has_nvidia {
            let rtx = self.hw.as_ref().and_then(|h| system::rtx_series(&h.gpu)).unwrap_or(0);
            let most: &[u8] = if rtx >= 5 { &[2, 3, 4] } else { &[2] };
            for n in most {
                entries.push((fgpick::FgPick::Native(format!("dlss {n}x")), format!("DLSS {n}\u{d7}")));
            }
        }
        entries.push((fgpick::FgPick::Native("xess 2x".into()), "XeSS 2\u{d7}".to_owned()));
        entries.push((fgpick::FgPick::SuiteXe(3), "XeSS 3\u{d7} (OptiScaler)".to_owned()));
        entries.push((fgpick::FgPick::SuiteXe(4), "XeSS 4\u{d7} (OptiScaler)".to_owned()));
        entries.push((fgpick::FgPick::SuiteXe(5), "XeSS 5\u{d7} (AMD-NR)".to_owned()));
        entries.push((fgpick::FgPick::SuiteXe(6), "XeSS 6\u{d7} (AMD-NR)".to_owned()));
        entries.push((
            fgpick::FgPick::SuiteFsr2,
            format!("FSR 2\u{d7} ({})", self.t("fg_suite_word")),
        ));
        // A current value this list does not offer (suite 2x, an
        // Intel-native 3x) is shown as its own entry, never hidden
        // or silently reset.
        if !entries.iter().any(|(pick, _)| *pick == current) {
            let label = match &current {
                fgpick::FgPick::Native(v) => self.label_of("frame_generation", v),
                fgpick::FgPick::SuiteXe(n) => format!("XeSS {n}\u{d7} (OptiScaler)"),
                _ => self.fg_effective_label(),
            };
            entries.push((current.clone(), label));
        }
        let fsr = play::has_fsr(self.root.layer.as_ref());
        let dlss = play::has_dlss(self.root.layer.as_ref());
        let chosen = self.s.get("upscaler").to_owned();
        let upscaled = if chosen.starts_with("dlss ") { dlss || fsr } else { chosen.starts_with("fsr ") && fsr };
        head(ui, self.t("grp_fg_tools"), true);
        let (suite_chip, suite_ok) = if suite_ready {
            (format!("\u{2713} {}", self.t("fg_suite_ready")), true)
        } else {
            (format!("\u{2717} {}", self.t("fg_suite_missing")), false)
        };
        let mut picked: Option<fgpick::FgPick> = None;
        card(ui, self.t("framegen"), self.t("fg_pick_note"), true, |ui| {
            ui.vertical(|ui| {
                for (pick, label) in &entries {
                    ui.horizontal_wrapped(|ui| {
                        let enabled = upscaled && (!pick.needs_suite() || amd);
                        let r = ui.add_enabled_ui(enabled, |ui| chip_button(ui, label, *pick == current, 300.0, 36.0));
                        if r.inner.clicked() {
                            picked = Some(pick.clone());
                        }
                        if pick.needs_suite() {
                            let color = if suite_ok { c::NEON_BLUE } else { c::NEON_ORANGE };
                            egui::Frame::new()
                                .fill(if suite_ok { c::BLUE_TINT } else { c::ORANGE_TINT })
                                .stroke(Stroke::new(1.0, color))
                                .corner_radius(CornerRadius::same(12))
                                .inner_margin(egui::Margin::symmetric(10, 5))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(&suite_chip).font(strong()).color(color));
                                });
                        }
                    });
                    ui.add_space(4.0);
                }
            });
        });
        if let Some(pick) = picked {
            let (fg, neural, suite_fg) = fgpick::apply(&pick, self.s.on("amd_neural"));
            self.s.set("frame_generation", fg);
            self.s.set("amd_neural", if neural { "on" } else { "off" });
            self.s.set("amd_neural_fg", suite_fg);
            self.amd_cache = None;
        }
        if !upscaled {
            banner(ui, self.t(if !fsr && !dlss { "no_upscaler" } else { "no_fsr" }), true);
        }
        if self.has_nvidia {
            let usable = play::streamline_usable(&self.s, self.root.layer.as_ref());
            self.picker_card(ui, "fg_backend", "fg_backend", "fg_backend_note", usable);
        }
        if play::fg_backend_streamline_off(
            &self.s,
            self.has_nvidia,
            play::streamline_usable(&self.s, self.root.layer.as_ref()),
        ) {
            banner(ui, self.t("fg_streamline_off"), true);
        }
        // Dynamic MFG (suite): the suite adjusts the multiplier
        // to hold the chosen total. Only the suite XeSS route
        // reads it; without the suite it does nothing, and the
        // note says so plainly.
        self.toggle_card(ui, "amd_neural_dynamic_mfg", "amd_dynamic_mfg", "amd_dynamic_mfg_note", amd);
        let dyn_on = self.s.on("amd_neural_dynamic_mfg");
        self.picker_card(ui, "amd_neural_mfg_target", "amd_mfg_target", "amd_mfg_target_note", amd && dyn_on);
        head(ui, self.t("grp_amd_latency"), false);
        banner(ui, self.t("fg_pacing_note"), false);
        self.toggle_card(ui, "antilag2", "amd_antilag", "amd_antilag_note", amd);
        self.picker_card(ui, "fsr_fg_pacing", "fsr_fg_pacing", "fsr_fg_pacing_note", amd);
        self.toggle_card(ui, "fsr_fg_proxy", "cell_fsr_fg_proxy", "cell_fsr_fg_proxy_note", amd);
        self.toggle_card(ui, "even_pacing", "pacing", "pacing_note", true);
        if play::even_pacing_paused(&self.s) {
            banner(ui, self.t("pacing_xess_warn"), true);
        }
        // OptiScaler of Mods: installation status here, never a
        // pretend selection -- the AMD 3x-6x route is the picker
        // above; this is the NVIDIA route.
        banner(ui, self.t("fg_opti_note"), false);
        if let Some(layer) = self.root.layer.clone() {
            let view = self.mods_view_cached(&layer);
            self.optiscaler_cards(ui, &layer, &view.opti);
        } else {
            banner(ui, self.t("m_no_layer"), true);
        }
    }

    /// Neural (AMD), clean: status chips first (downloaded or
    /// missing, impossible to miss), ONE contextual main button,
    /// small secondary buttons, the three main controls and the
    /// fine tuning folded away. No wall of text.
    fn page_amd(&mut self, ui: &mut egui::Ui) {
        let amd = !self.known_non_amd();
        if !amd {
            banner(ui, self.t("amd_not_amd"), true);
        }
        head(ui, self.t("grp_amd_neural"), true);
        let st = self.amd_status();
        let dir = self
            .root
            .layer
            .as_ref()
            .map(|layer| amdneural::suite_dir(&layer.home).display().to_string())
            .unwrap_or_default();
        // Status chips: Suite / Mochi / XeSS / author program /
        // weights / helper in the game.
        let chip = |ui: &mut egui::Ui, name: String, ok: bool, yes: &str, no: &str| {
            let color = if ok { c::NEON_BLUE } else { c::NEON_ORANGE };
            egui::Frame::new()
                .fill(if ok { c::BLUE_TINT } else { c::ORANGE_TINT })
                .stroke(Stroke::new(1.0, color))
                .corner_radius(CornerRadius::same(12))
                .inner_margin(egui::Margin::symmetric(12, 7))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(format!("{} {name}: {}", if ok { "\u{2713}" } else { "\u{2717}" }, if ok { yes } else { no }))
                            .font(strong())
                            .color(color),
                    );
                });
        };
        let (yes, no) = (self.t("pkg_downloaded"), self.t("pkg_missing"));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let suite_name = match st.as_ref().and_then(|s| s.version.clone()) {
                Some(v) => format!("{} {v}", self.t("amd_pkg_suite")),
                None => self.t("amd_pkg_suite").to_owned(),
            };
            chip(ui, suite_name, st.as_ref().is_some_and(|s| s.present), yes, no);
            chip(ui, "Mochi".to_owned(), st.as_ref().is_some_and(|s| s.mochi), yes, no);
            chip(ui, "XeSS".to_owned(), st.as_ref().is_some_and(|s| s.xess), yes, no);
            chip(ui, self.t("amd_pkg_author").to_owned(), st.as_ref().is_some_and(|s| s.author_launcher), yes, no);
            chip(
                ui,
                self.t("amd_weights").to_owned(),
                st.as_ref().is_some_and(|s| s.weights),
                self.t("amd_weights_yes"),
                self.t("amd_weights_no"),
            );
            chip(
                ui,
                self.t("amd_pkg_proxy").to_owned(),
                st.as_ref().is_some_and(|s| s.staged),
                self.t("amd_helper_ready"),
                self.t("amd_helper_next"),
            );
        });
        ui.add_space(12.0);
        let busy = self.task.is_some();
        let missing: Vec<String> = match &st {
            Some(st) => {
                let mut m = Vec::new();
                if !st.present {
                    m.push("suite".to_owned());
                }
                if !st.mochi {
                    m.push("mochi".to_owned());
                }
                if !st.author_launcher {
                    m.push("launcher".to_owned());
                }
                m
            }
            None => vec!["suite".into(), "mochi".into(), "launcher".into()],
        };
        let weights_missing = !st.as_ref().is_some_and(|s| s.weights);
        let author_present = st.as_ref().is_some_and(|s| s.author_launcher);
        let mut get: Option<Vec<String>> = None;
        let mut open_author = false;
        let mut open_folder = false;
        let (get_missing, get_suite, get_mochi, get_author, open_author_label, open_folder_label, ready_label) = (
            self.t("amd_get_missing").to_owned(),
            self.t("amd_pkg_get_suite").to_owned(),
            self.t("amd_pkg_get_mochi").to_owned(),
            self.t("amd_pkg_get_author").to_owned(),
            self.t("amd_author_open").to_owned(),
            self.t("amd_folder_open").to_owned(),
            self.t("amd_ready").to_owned(),
        );
        card(ui, self.t("amd_suite"), self.t("amd_neural_short"), amd && !busy && self.root.layer.is_some(), |ui| {
            ui.vertical(|ui| {
                // The one main button: the next step, named.
                if !missing.is_empty() {
                    if button(ui, &get_missing, true, 280.0, 42.0).clicked() {
                        get = Some(missing.clone());
                    }
                } else if weights_missing {
                    if button(ui, &open_author_label, true, 320.0, 42.0).clicked() {
                        open_author = true;
                    }
                } else {
                    ui.label(RichText::new(format!("\u{2713} {ready_label}")).font(semi(16.0)).color(c::NEON_BLUE));
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    if button(ui, &get_suite, false, 0.0, 32.0).clicked() {
                        get = Some(vec!["suite".into()]);
                    }
                    if button(ui, &get_mochi, false, 0.0, 32.0).clicked() {
                        get = Some(vec!["mochi".into()]);
                    }
                    if button(ui, &get_author, false, 0.0, 32.0).clicked() {
                        get = Some(vec!["launcher".into()]);
                    }
                    if author_present && !missing.is_empty() && !weights_missing && button(ui, &open_author_label, false, 0.0, 32.0).clicked() {
                        open_author = true;
                    }
                    if button(ui, &open_folder_label, false, 0.0, 32.0).clicked() {
                        open_folder = true;
                    }
                });
            });
        });
        if let Some(task) = &self.task
            && let Work::AmdNeural(_) = task.work
        {
            let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
            banner(ui, &format!("\u{2026} {p}"), false);
        }
        if open_folder && let Some(layer) = &self.root.layer {
            let folder = amdneural::suite_dir(&layer.home);
            let _ = std::fs::create_dir_all(&folder);
            paths::open(&folder.display().to_string());
        }
        if open_author {
            // Third-party execution only here: his click, a dialog
            // saying what it is, pinned hash rechecked in the Then.
            self.ask(self.t("m_amd_author_open").to_owned(), Kind::Question, Then::OpenAuthorLauncher);
        }
        if let Some(packages) = get {
            if let Some(info) = paths::game_running_info() {
                self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
            } else if let Some(layer) = &self.root.layer {
                let dir = amdneural::suite_dir(&layer.home).display().to_string();
                let bytes: u64 = amdneural::ASSETS
                    .iter()
                    .filter(|a| packages.iter().any(|id| id == a.id))
                    .map(|a| a.bytes)
                    .sum();
                let mb = (bytes >> 20).to_string();
                let ask = fmt(self.t("m_amdneural_get"), &[amdneural::SUITE_VERSION, &mb, &dir, amdneural::PAGE]);
                self.ask(ask, Kind::Question, Then::AmdNeural(packages));
            }
        }
        // Weights step by step only while they are missing.
        if weights_missing {
            banner(ui, self.t("amd_weights_steps"), false);
        }
        if self.s.on("amd_neural") && self.s.get("amd_neural_runtime") != "off" && st.as_ref().is_some_and(|s| s.present && !s.weights) {
            banner(ui, self.t("amd_weights_warn"), true);
        }
        self.toggle_card(ui, "amd_neural", "amd_neural", "amd_neural_note", amd);
        let neural_on = self.s.on("amd_neural");
        self.picker_card(ui, "amd_neural_runtime", "amd_neural_runtime", "amd_neural_runtime_note", amd && neural_on);
        self.picker_card(ui, "amd_neural_preset", "amd_neural_preset", "amd_neural_preset_note", amd && neural_on);
        egui::CollapsingHeader::new(RichText::new(self.t("amd_fine_tuning")).font(strong()).color(c::TEXT))
            .default_open(false)
            .show(ui, |ui| {
                self.picker_card(ui, "amd_neural_passes", "amd_neural_passes", "amd_neural_passes_note", amd && neural_on);
                self.picker_card(ui, "amd_neural_scale", "amd_neural_scale", "amd_neural_scale_note", amd && neural_on);
            });
        ui.add_space(12.0);
        // The long explanation, folded: licence, antivirus, weights.
        let state = match &st {
            Some(st) => match (&st.version, st.present) {
                (Some(v), true) => fmt(self.t("amd_suite_state_on"), &[v, &dir]),
                (None, true) => fmt(self.t("amd_suite_state_present"), &[&dir]),
                _ => fmt(self.t("amd_suite_state_none"), &[&dir]),
            },
            None => self.t("m_no_layer").to_owned(),
        };
        let details = format!("{state}\n\n{}\n\n{}", self.t("amd_suite_note"), self.t("amd_neural_note"));
        egui::CollapsingHeader::new(RichText::new(self.t("amd_details")).font(strong()).color(c::TEXT))
            .default_open(false)
            .show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(details).font(desc()).color(c::SUB)).wrap());
            });
    }

    /// Frame Warp: shows the camera turn a frame earlier. It is
    /// not FPS, and it pauses with frame generation unless the
    /// second switch says otherwise. Keys per the engine contract.
    fn page_warp(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("nav_warp"), true);
        banner(ui, self.t("warp_note"), false);
        self.toggle_card(ui, "frame_warp", "warp_on", "warp_on_note", true);
        self.toggle_card(ui, "frame_warp_with_fg", "warp_with_fg", "warp_with_fg_note", true);
        head(ui, self.t("warp_grp_edges"), false);
        self.picker_card(ui, "frame_warp_edge", "warp_edge", "warp_edge_note", true);
        self.picker_card(ui, "frame_warp_smoothing", "warp_smoothing", "warp_smoothing_note", true);
        self.picker_card(ui, "frame_warp_pad_dps", "warp_pad", "warp_pad_note", true);
        self.picker_card(ui, "frame_warp_overscan", "warp_overscan", "warp_overscan_note", true);
        self.picker_card(ui, "frame_warp_strength", "warp_strength", "warp_strength_note", true);
        self.picker_card(ui, "frame_warp_max_deg", "warp_max_deg", "warp_max_deg_note", true);
        self.picker_card(ui, "frame_warp_fov", "warp_fov", "warp_fov_note", true);
    }

    /// V4.27 Fixes (paridade Jaxe): os fixes que ja existiam espalhados,
    /// agrupados com interruptores reais (mesmas chaves), o changelog
    /// embutido, o guia pesquisavel de switches e exportar/importar
    /// configuracoes. Frame Warp nativo AMD fica fora nomeado: o motor
    /// so tem o warp Reflex NVIDIA (precisa da DLL do usuario); um
    /// passe de present proprio com fonte de mouse e trabalho de motor
    /// grande, nao um botao.
    fn fixes_block(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("tab_fixes"), true);
        banner(ui, self.t("fixes_note"), false);
        self.toggle_card(ui, "weather_fix", "weather", "weather_note", true);
        self.toggle_card(ui, "rt_omm", "rt_omm", "rt_omm_note", true);
        self.toggle_card(ui, "compiler_guard", "cell_compiler_guard", "cell_compiler_guard_note", true);
        self.minidump_card(ui);
        self.toggle_card(ui, "memory_check", "mem_check", "mem_check_note", true);
    }

    /// Novidades: changelog, switch guide and export/import.
    fn news_block(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("grp_changelog"), true);
        let changelog = if self.lang.code() == "pt" {
            include_str!("../../../CHANGELOG.md")
        } else {
            include_str!("../../../CHANGELOG.en.md")
        };
        // A versao mais nova primeiro: ate o segundo titulo de versao.
        let mut shown = String::new();
        let mut versions = 0;
        for line in changelog.lines() {
            if line.starts_with("## ") {
                versions += 1;
                if versions > 2 {
                    break;
                }
            }
            shown.push_str(line);
            shown.push('\n');
            if shown.len() > 9000 {
                break;
            }
        }
        egui::CollapsingHeader::new(RichText::new(self.t("grp_changelog")).font(strong()).color(c::TEXT))
            .default_open(false)
            .show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(shown).font(small()).color(c::SUB)).wrap());
            });
        ui.add_space(12.0);

        head(ui, self.t("grp_switches"), false);
        banner(ui, self.t("switches_note"), false);
        let mut query = self.switch_query.clone();
        ui.add_sized(
            vec2(320.0, 36.0),
            egui::TextEdit::singleline(&mut query)
                .hint_text(self.t("switches_hint"))
                .font(body())
                .align(Align2::LEFT_CENTER)
                .margin(vec2(10.0, 6.0)),
        );
        self.switch_query = query;
        ui.add_space(8.0);
        let needle = search_fold(self.switch_query.trim());
        let doc = include_str!("../../../docs/environment-variables.md");
        let mut shown_rows = 0;
        for line in doc.lines() {
            if shown_rows >= 40 {
                break;
            }
            let Some(start) = line.find("`CLANCY_") else { continue };
            let Some(end) = line[start + 1..].find('`') else { continue };
            let name = &line[start + 1..start + 1 + end];
            // Descricao: ultima coluna da tabela, se houver.
            let desc_text = line.rsplit('|').nth(1).map(str::trim).unwrap_or("");
            if !needle.is_empty()
                && !search_fold(name).contains(&needle)
                && !search_fold(desc_text).contains(&needle)
            {
                continue;
            }
            shown_rows += 1;
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(name).font(strong()).color(c::TEXT));
                if !desc_text.is_empty() {
                    let short: String = desc_text.chars().take(110).collect();
                    ui.label(RichText::new(short).font(desc()).color(c::SUB));
                }
            });
            ui.add_space(4.0);
        }
        if shown_rows == 0 {
            banner(ui, self.t("switches_none"), false);
        }
        let mut go_advanced = false;
        card(ui, self.t("switches_open"), self.t("switches_open_note"), true, |ui| {
            if button(ui, self.t("switches_open"), true, 220.0, 38.0).clicked() {
                go_advanced = true;
            }
        });
        if go_advanced {
            self.go_view(5, "");
        }

        head(ui, self.t("grp_export"), false);
        let mut export = false;
        let mut import = false;
        let (export_label, import_label) = (self.t("b_export").to_owned(), self.t("b_import_settings").to_owned());
        card(ui, self.t("grp_export"), self.t("export_note"), self.root.layer.is_some(), |ui| {
            if button(ui, &export_label, true, 220.0, 38.0).clicked() {
                export = true;
            }
            if button(ui, &import_label, false, 220.0, 38.0).clicked() {
                import = true;
            }
        });
        if export && let Some(layer) = &self.root.layer {
            let path = layer.home.join("bigbig-settings.ini");
            match profiles::export_to(&path, &self.s) {
                Ok(()) => {
                    self.say(fmt(self.t("m_export_done"), &[&path.display().to_string()]), Kind::Info);
                    paths::show_in_folder(&path);
                }
                Err(e) => self.say(fmt(self.t("m_export_failed"), &[&e.to_string()]), Kind::Warning),
            }
        }
        if import {
            self.ask(self.t("m_settings_import_ask").to_owned(), Kind::Question, Then::ImportSettings);
        }
    }

    fn page_controls(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("grp_input"), true);
        self.picker_card(ui, "input", "input", "input_note", true);
        self.toggle_card(ui, "first_person", "first_person", "first_person_note", true);
        head(ui, self.t("grp_mouse"), false);
        self.slider_card(ui, "mouse_sens", "sens", "", true);
        self.toggle_card(ui, "invert_y", "invert", "invert_note", true);
        head(ui, self.t("grp_pad"), false);
        // Under SDL the DualSense's trigger effects and light bar are not sent: the switch is off there.
        let sdl = self.s.on("sdl_pads");
        self.toggle_card(ui, "ds_triggers", "triggers", if sdl { "triggers_sdl" } else { "triggers_note" }, !sdl);
        let was = self.s.on("sdl_pads");
        self.toggle_card(ui, "sdl_pads", "sdl", "sdl_note", true);
        // Turned on with SDL3 not here: fetched at once (as the status row's Get would).
        if !was && self.s.on("sdl_pads") && !play::has_sdl(self.root.layer.as_ref()) && self.task.is_none() && self.root.layer.is_some() {
            self.start_task(Work::Deps(vec![deps::Set::Sdl]));
        }
        if let Some(task) = &self.task
            && let Work::Deps(_) = task.work
        {
            let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
            banner(ui, &format!("… {p}"), false);
        }
        banner(ui, self.t("pad_note"), false);
    }

    /// GAME OPTIONS: the options of the menu over the game (F10) that the other pages do not
    /// choose, by F10's tabs; a change written to F10's file at once ([`options`]).
    fn page_options(&mut self, ui: &mut egui::Ui) {
        let Some(layer) = self.root.layer.clone() else {
            banner(ui, self.t("opt_no_layer"), true);
            return;
        };
        let lang = self.lang;
        let (unavailable, not_written, next_start) = (self.t("opt_unavailable"), self.t("opt_not_written"), self.t("opt_next_start"));
        let o = &mut self.opts;
        if let Some((l, rx)) = &o.rx
            && let Ok(cat) = rx.try_recv()
        {
            o.cat = Some((*l, cat));
            o.rx = None;
            o.read = None;
        }
        if o.cat.as_ref().is_none_or(|(l, _)| *l != lang) && o.rx.as_ref().is_none_or(|(l, _)| *l != lang) {
            let (tx, rx) = channel();
            let code = lang.code();
            let asked = layer.clone();
            std::thread::spawn(move || {
                let _ = tx.send(options::load(&asked, code));
            });
            o.rx = Some((lang, rx));
        }
        let cat = match &o.cat {
            Some((l, Some(cat))) if *l == lang => cat.clone(),
            Some((l, None)) if *l == lang => {
                banner(ui, unavailable, true);
                return;
            }
            _ => {
                ui.label(RichText::new("…").font(body()).color(c::SUB));
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
        };
        let Some(files) = options::Files::of(&layer, self.s.get("game_dir")) else {
            banner(ui, self.t("opt_no_game"), true);
            return;
        };
        let o = &mut self.opts;
        if o.files.as_ref() != Some(&files) || o.read.is_none_or(|t| t.elapsed().as_secs_f32() >= 1.0) {
            o.values = options::Values::read(&cat, &files);
            o.files = Some(files.clone());
            o.read = Some(std::time::Instant::now());
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(1));
        o.tab = o.tab.min(cat.tabs.len().saturating_sub(1));
        banner(ui, self.t("opt_intro"), false);
        // F10's tabs, as buttons that wrap.
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            for (n, tab) in cat.tabs.iter().enumerate() {
                let sel = self.opts.tab == n;
                if chip_button(ui, &tab.name, sel, 0.0, 32.0).clicked() {
                    self.opts.tab = n;
                }
            }
        });
        ui.add_space(6.0);
        let tab = &cat.tabs[self.opts.tab];
        if tab.untested() {
            banner(ui, self.t("opt_untested"), true);
        }
        if let Some(e) = &self.opts.error {
            banner(ui, e, true);
        }
        let managed = options::managed(&self.s);
        let mut first = true;
        let mut shown: Vec<&options::Opt> = Vec::new();
        for section in &tab.sections {
            let opts: Vec<&options::Opt> = section.opts.iter().filter(|o| !managed.contains(&o.key.as_str())).collect();
            if opts.is_empty() {
                continue;
            }
            head(ui, &section.title, first);
            first = false;
            for opt in opts {
                let values: Vec<String> = opt.values.iter().map(|v| v.0.clone()).collect();
                let labels: Vec<String> = opt.values.iter().map(|v| v.1.clone()).collect();
                let mut cur = self.opts.values.get(opt).to_owned();
                let note = if opt.when == options::When::Start { format!("{} {next_start}", opt.help) } else { opt.help.clone() };
                let mut changed = false;
                card(ui, &opt.name, &note, true, |ui| {
                    changed = picker(ui, &format!("opt_{}", opt.key), &values, &labels, &mut cur, 300.0);
                });
                if changed {
                    let o = &mut self.opts;
                    o.error = options::write(&files, &mut o.values, opt, &cur).err().map(|e| format!("{not_written}: {e}"));
                }
                shown.push(opt);
            }
        }
        if shown.is_empty() {
            banner(ui, self.t("opt_all_elsewhere"), false);
            return;
        }
        ui.add_space(8.0);
        if button(ui, self.t("opt_reset"), false, 0.0, 30.0).on_hover_text(self.t("opt_reset_tip")).clicked() {
            let o = &mut self.opts;
            o.error = None;
            for opt in shown {
                if o.values.get(opt) != opt.default
                    && let Err(e) = options::write(&files, &mut o.values, opt, &opt.default)
                {
                    o.error = Some(format!("{not_written}: {e}"));
                }
            }
        }
    }

    fn page_advanced(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("grp_debug"), true);
        self.toggle_card(ui, "perf_panel", "perf", "perf_note", true);
        self.toggle_card(ui, "metrics", "metrics", "metrics_note", true);
        // The crash minidump opt-in: the same card Fixes renders
        // (arm/disarm + rollback in one place, V4.34).
        self.minidump_card(ui);
        head(ui, self.t("grp_audio"), false);
        self.picker_card(ui, "audio_lock", "audio_lock", "audio_lock_note", true);
        head(ui, self.t("grp_weather"), false);
        self.toggle_card(ui, "weather_fix", "weather", "weather_note", true);
        head(ui, self.t("grp_rt"), false);
        self.toggle_card(ui, "rt_omm", "rt_omm", "rt_omm_note", true);
        head(ui, self.t("grp_pipelines"), false);
        self.slider_card(ui, "pipeline_wait", "wait", "wait_note", true);
        head(ui, self.t("grp_cpu"), false);
        self.toggle_card(ui, "priority", "prio", "prio_note", true);
        self.toggle_card(ui, "mmcss", "mmcss", "mmcss_note", true);
        // V4.06 A/B cells: opt-in, off by default, cost in each
        // note, one factor at a time. Where `extra` sets the same
        // flag to another value the banner under the extra field
        // lists it (extra_overrides), so a switch is never
        // silently not the truth. The group switch is disabled
        // until the job-list switch is on: alone it would be a
        // dead button (the engine flag is inert without it).
        head(ui, self.t("grp_cells"), false);
        self.toggle_card(ui, "drain_visible_extra", "cell_drain_extra", "cell_drain_extra_note", true);
        self.toggle_card(ui, "diag_counters", "cell_diag", "cell_diag_note", true);
        self.toggle_card(ui, "detile_joblist", "cell_detile_joblist", "cell_detile_joblist_note", true);
        let joblist_on = self.s.on("detile_joblist");
        self.toggle_card(ui, "detile_joblist_group", "cell_detile_group", "cell_detile_group_note", joblist_on);
        self.toggle_card(ui, "heap_kernel_shadow", "cell_heap_kernel", "cell_heap_kernel_note", true);
        // K1 emission needs the shadow kernel: disabled until
        // the shadow switch is on, never a dead button.
        let shadow_on = self.s.on("heap_kernel_shadow");
        self.toggle_card(ui, "heap_kernel_emit", "cell_heap_kernel_emit", "cell_heap_kernel_emit_note", shadow_on);
        // V4.08 Ryzen/paging/bindless cells, same rules: off by
        // default, cost in each note, one factor at a time.
        self.picker_card(ui, "ryzen_thin", "cell_ryzen_thin", "cell_ryzen_thin_note", true);
        self.toggle_card(ui, "thin_priority_demand", "cell_thin_demand", "cell_thin_demand_note", true);
        self.picker_card(ui, "ryzen_ds", "cell_ryzen_ds", "cell_ryzen_ds_note", true);
        self.picker_card(ui, "ryzen_early", "cell_ryzen_early", "cell_ryzen_early_note", true);
        self.toggle_card(ui, "cores_reserve1", "cell_cores_reserve1", "cell_cores_reserve1_note", true);
        self.toggle_card(ui, "pipeline_inworld_1", "cell_pipeline1", "cell_pipeline1_note", true);
        self.toggle_card(ui, "recording_6", "cell_recording6", "cell_recording6_note", true);
        self.toggle_card(ui, "paging_heartbeat_stats", "cell_paging_hb", "cell_paging_hb_note", true);
        self.toggle_card(ui, "kept_trim_outside", "cell_kept_trim", "cell_kept_trim_note", true);
        self.toggle_card(ui, "hosted_retry", "cell_hosted_retry", "cell_hosted_retry_note", true);
        // V4.09 descriptor/CopyBatch cells, same rules.
        self.toggle_card(ui, "dynamic_chunk", "cell_dynamic_chunk", "cell_dynamic_chunk_note", true);
        self.toggle_card(ui, "async_compute", "cell_async_compute", "cell_async_compute_note", true);
        self.toggle_card(ui, "remake_stats", "cell_remake_stats", "cell_remake_stats_note", true);
        self.toggle_card(ui, "copy_flush_stats", "cell_copy_flush_stats", "cell_copy_flush_stats_note", true);
        self.toggle_card(ui, "root_stats", "cell_root_stats", "cell_root_stats_note", true);
        // V4.11 roadmap cells, same rules. The small-segment
        // switch needs the job list, like the group switch.
        self.toggle_card(ui, "detile_joblist_small", "cell_detile_small", "cell_detile_small_note", joblist_on);
        self.toggle_card(ui, "heap_k2_shadow", "cell_heap_k2", "cell_heap_k2_note", true);
        self.toggle_card(ui, "pipeline_prebind_compute", "cell_prebind_compute", "cell_prebind_compute_note", true);
        // V4.12 CPUxGPU cells, same rules. LDS needs the job
        // list and hold-move needs kernel emission: disabled
        // until then, never a dead button.
        self.toggle_card(ui, "gpu_card_times", "cell_gpu_times", "cell_gpu_times_note", true);
        self.toggle_card(ui, "shader_f16_native", "cell_f16_native", "cell_f16_native_note", true);
        self.toggle_card(ui, "detile_joblist_lds", "cell_detile_lds", "cell_detile_lds_note", joblist_on);
        let emit_on = self.s.on("heap_kernel_emit");
        self.toggle_card(ui, "heap_hold_move", "cell_heap_hold_move", "cell_heap_hold_move_note", emit_on);
        // V4.13 exact cells, same rules. The two heap cells
        // need kernel emission; SCAN/LICM stay off (they
        // retranslate and the F16 bracket is open) -- their
        // notes say so, and nothing enables them by default.
        self.toggle_card(ui, "heap_resolve_no_clone", "cell_heap_resolve_no_clone", "cell_heap_resolve_no_clone_note", emit_on);
        self.toggle_card(ui, "heap_checksum_once", "cell_heap_checksum_once", "cell_heap_checksum_once_note", emit_on);
        self.toggle_card(ui, "wide_left_atomic", "cell_wide_left_atomic", "cell_wide_left_atomic_note", true);
        self.toggle_card(ui, "card_compare_tree", "cell_card_compare_tree", "cell_card_compare_tree_note", true);
        self.toggle_card(ui, "card_fetch_one_barrier", "cell_card_fetch_one_barrier", "cell_card_fetch_one_barrier_note", true);
        self.toggle_card(ui, "card_state_hoist", "cell_card_state_hoist", "cell_card_state_hoist_note", true);
        self.toggle_card(ui, "shader_opt_scan", "cell_shader_opt_scan", "cell_shader_opt_scan_note", true);
        self.toggle_card(ui, "shader_licm_probe", "cell_shader_licm_probe", "cell_shader_licm_probe_note", true);
        // V4.14 upstream cells, same rules. Order and lens
        // skip start on (engine default); boost needs order.
        self.toggle_card(ui, "recording_order", "cell_recording_order", "cell_recording_order_note", true);
        let order_on = self.s.on("recording_order");
        self.toggle_card(ui, "recording_boost", "cell_recording_boost", "cell_recording_boost_note", order_on);
        // V4.26: lens_prepass_skip moved to the AMD tab, same key.
        self.toggle_card(ui, "stream_pool_12g", "cell_stream_pool_12g", "cell_stream_pool_12g_note", true);
        self.toggle_card(ui, "xma_simd", "cell_xma_simd", "cell_xma_simd_note", true);
        self.toggle_card(ui, "hybrid_um_shadow", "cell_hybrid_um_shadow", "cell_hybrid_um_shadow_note", true);
        // V4.16 big pack cells, same rules. Heap compare
        // sampling needs kernel emission; quality groups put
        // their high keys back to default when turned off.
        self.toggle_card(ui, "barrier_batch", "cell_barrier_batch", "cell_barrier_batch_note", true);
        self.toggle_card(ui, "slab_reuse", "cell_slab_reuse", "cell_slab_reuse_note", true);
        self.toggle_card(ui, "async_log", "cell_async_log", "cell_async_log_note", true);
        self.toggle_card(ui, "heap_compare_sample", "cell_heap_compare_sample", "cell_heap_compare_sample_note", emit_on);
        self.toggle_card(ui, "card_before_lazy", "cell_card_before_lazy", "cell_card_before_lazy_note", true);
        self.toggle_card(ui, "send_early_out", "cell_send_early_out", "cell_send_early_out_note", true);
        self.toggle_card(ui, "pipeline_inworld_4", "cell_pipeline4", "cell_pipeline4_note", true);
        if play::pipeline_workers_conflict(&self.s) {
            banner(ui, self.t("banner_pipeline_conflict"), true);
        }
        self.toggle_card(ui, "drain_carry", "cell_drain_carry", "cell_drain_carry_note", true);
        // V4.26: fsr_fg_proxy moved to the AMD tab, same key.
        self.toggle_card(ui, "recording_time_sample", "cell_recording_time_sample", "cell_recording_time_sample_note", true);
        self.toggle_card(ui, "vram_governor_enforce", "cell_vram_governor_enforce", "cell_vram_governor_enforce_note", true);
        if play::governor_shadow_wins(&self.s) {
            banner(ui, self.t("banner_governor_shadow"), true);
        }
        self.toggle_card(ui, "denoiser_raw", "cell_denoiser_raw", "cell_denoiser_raw_note", true);
        // V4.27: quality_shadows/rt/reflection moved to Grafico >
        // Detail, same keys and same put-back; not duplicated here.
        // V4.17 RT cells: the no-hits diagnostic is a plain variable
        // switch, off by default, picture broken on purpose. V4.26:
        // rt_reduced moved to the AMD tab, same key and same put-back.
        self.toggle_card(ui, "rt_no_hits", "cell_rt_no_hits", "cell_rt_no_hits_note", true);
        self.toggle_card(ui, "thin_empty_skip", "cell_thin_empty_skip", "cell_thin_empty_skip_note", true);
        self.toggle_card(ui, "dispatch_clamp", "cell_dispatch_clamp", "cell_dispatch_clamp_note", true);
        self.toggle_card(ui, "made_ready", "cell_made_ready", "cell_made_ready_note", true);
        self.toggle_card(ui, "mips_visible_prio", "cell_mips_visible_prio", "cell_mips_visible_prio_note", true);
        self.toggle_card(ui, "mips_expected_boost", "cell_mips_expected_boost", "cell_mips_expected_boost_note", true);
        self.toggle_card(ui, "mips_take_unlocked", "cell_mips_take_unlocked", "cell_mips_take_unlocked_note", true);
        self.toggle_card(ui, "reaper_batch", "cell_reaper_batch", "cell_reaper_batch_note", true);
        self.toggle_card(ui, "pace_precise", "cell_pace_precise", "cell_pace_precise_note", true);
        self.toggle_card(ui, "card_compare_merge_runs", "cell_card_compare_merge_runs", "cell_card_compare_merge_runs_note", true);
        self.toggle_card(ui, "antiflash_count", "cell_antiflash_count", "cell_antiflash_count_note", true);
        self.toggle_card(ui, "compiler_guard", "cell_compiler_guard", "cell_compiler_guard_note", true);
        self.picker_card(ui, "mip_bias", "cell_mip_bias", "cell_mip_bias_note", true);
        self.toggle_card(ui, "zlib_store", "cell_zlib_store", "cell_zlib_store_note", true);
        self.toggle_card(ui, "no_shader_replace", "cell_no_shader_replace", "cell_no_shader_replace_note", true);
        // V4.19 GPT six-front audit cells: high-material
        // distance puts its 1 back to 0.5 when turned off;
        // the rest are plain variable switches.
        let was_texture_distance_high_mat = self.s.on("texture_distance_high_mat");
        self.toggle_card(ui, "texture_distance_high_mat", "cell_texture_distance_high_mat", "cell_texture_distance_high_mat_note", true);
        if was_texture_distance_high_mat && !self.s.on("texture_distance_high_mat") && let Some(layer) = &self.root.layer
            && let Err(e) = play::texture_distance_high_mat_off(layer, self.s.get("game_dir"))
        {
            eprintln!("high-material distance not put back: {e}");
        }
        self.toggle_card(ui, "ds_yield", "cell_ds_yield", "cell_ds_yield_note", true);
        self.toggle_card(ui, "inflate_libdeflate", "cell_inflate_libdeflate", "cell_inflate_libdeflate_note", true);
        self.toggle_card(ui, "ds_tex_prio", "cell_ds_tex_prio", "cell_ds_tex_prio_note", true);
        self.toggle_card(ui, "landing_prio", "cell_landing_prio", "cell_landing_prio_note", true);
        self.toggle_card(ui, "ds_priority", "cell_ds_priority", "cell_ds_priority_note", true);
        self.toggle_card(ui, "queue_why_stats", "cell_queue_why_stats", "cell_queue_why_stats_note", true);
        self.toggle_card(ui, "cull_suspect_stats", "cell_cull_suspect_stats", "cell_cull_suspect_stats_note", true);
        // V4.21 three-mission cells. heap_hold_vec_shadow
        // needs the heap kernel emit switch (disabled
        // without it, never a dead button). async_saves and
        // pipeline_cache_carry ship off on Diego's install
        // (declared exceptions in their notes).
        self.toggle_card(ui, "tex_time_to_visible", "cell_tex_time_to_visible", "cell_tex_time_to_visible_note", true);
        self.toggle_card(ui, "heap_hold_vec_shadow", "cell_heap_hold_vec_shadow", "cell_heap_hold_vec_shadow_note", emit_on);
        self.toggle_card(ui, "queue_ram_stats", "cell_queue_ram_stats", "cell_queue_ram_stats_note", true);
        self.toggle_card(ui, "fast_bcpack", "cell_fast_bcpack", "cell_fast_bcpack_note", true);
        self.toggle_card(ui, "async_saves", "cell_async_saves", "cell_async_saves_note", true);
        self.picker_card(ui, "kept_mips", "cell_kept_mips", "cell_kept_mips_note", true);
        self.toggle_card(ui, "pipeline_reuse_diag", "cell_pipeline_reuse_diag", "cell_pipeline_reuse_diag_note", true);
        self.toggle_card(ui, "pipeline_cache_carry", "cell_pipeline_cache_carry", "cell_pipeline_cache_carry_note", true);
        // V4.22 own-technology cells. route_warm ships off
        // and pressure_governor shadow on Diego's install
        // (declared exceptions in their notes); route_warm
        // needs the route index (disabled without it).
        self.toggle_card(ui, "session_report", "cell_session_report", "cell_session_report_note", true);
        self.toggle_card(ui, "route_index", "cell_route_index", "cell_route_index_note", true);
        self.toggle_card(ui, "route_warm", "cell_route_warm", "cell_route_warm_note", self.s.on("route_index"));
        self.picker_card(ui, "pressure_governor", "cell_pressure_governor", "cell_pressure_governor_note", true);
        self.toggle_card(ui, "pass_submit_census", "cell_pass_submit_census", "cell_pass_submit_census_note", true);
        self.toggle_card(ui, "detile_bytes", "cell_detile_bytes", "cell_detile_bytes_note", true);
        self.toggle_card(ui, "submit_coalesce", "cell_submit_coalesce", "cell_submit_coalesce_note", true);
        self.toggle_card(ui, "submit_ahead", "cell_submit_ahead", "cell_submit_ahead_note", true);
        // V4.23 Mandy 2.1.0 audit cells: counter and store
        // bound activated on Diego's install, audio decode
        // on like the engine; all with the switch to turn
        // off. Texture sharpness lives in the mip_bias
        // picker above (original/sharper/very sharp).
        self.toggle_card(ui, "shader_census", "cell_shader_census", "cell_shader_census_note", true);
        self.toggle_card(ui, "audio_decode", "cell_audio_decode", "cell_audio_decode_note", true);
        self.picker_card(ui, "ds_cache_gb", "cell_ds_cache_gb", "cell_ds_cache_gb_note", true);
        if play::zlib_cache_conflict(&self.s) {
            banner(ui, self.t("banner_zlib_cache_conflict"), true);
        }
        // V4.24 downtown-CPU cells: heap bulk in a plain
        // list (needs the heap kernel emit switch, like
        // its shadow) and two reason counters; activated
        // on Diego's install, all with the switch to turn
        // off. Heavy diagnostics stay out of the playing
        // combo (measurement profile instead).
        self.toggle_card(ui, "heap_batch_resolve", "cell_heap_batch_resolve", "cell_heap_batch_resolve_note", emit_on);
        self.toggle_card(ui, "dropped_reason_stats", "cell_dropped_reason_stats", "cell_dropped_reason_stats_note", true);
        self.toggle_card(ui, "join_wait_stats", "cell_join_wait_stats", "cell_join_wait_stats_note", true);
        // V4.25 Jaxe-audit cells: the four cuts activated
        // on Diego's install, the three counters
        // diagnostic (off in the playing combo, on in the
        // measurement profile); all with the switch to
        // turn off. No OptiScaler/AMD-NR/Frame Warp.
        self.toggle_card(ui, "barrier_dedup_conditional", "cell_barrier_dedup_conditional", "cell_barrier_dedup_conditional_note", true);
        self.toggle_card(ui, "route_lru_sampled", "cell_route_lru_sampled", "cell_route_lru_sampled_note", true);
        self.toggle_card(ui, "tex_footprint_cache", "cell_tex_footprint_cache", "cell_tex_footprint_cache_note", true);
        self.toggle_card(ui, "ds_store_reserve", "cell_ds_store_reserve", "cell_ds_store_reserve_note", true);
        self.toggle_card(ui, "empty_list_stats", "cell_empty_list_stats", "cell_empty_list_stats_note", true);
        self.toggle_card(ui, "fsr_barrier_stats", "cell_fsr_barrier_stats", "cell_fsr_barrier_stats_note", true);
        self.toggle_card(ui, "tlas_reuse_stats", "cell_tlas_reuse_stats", "cell_tlas_reuse_stats_note", true);
        // T1-sombra heap delta journal + descriptor census: counts
        // only, diagnostic cost, off for playing (declared
        // exception), count-only for the measurement session.
        self.picker_card(ui, "heap_delta", "cell_heap_delta", "cell_heap_delta_note", true);
        // V4.33 DRED diagnostic: off for playing, on only to
        // diagnose a device-removed crash (declared exception).
        self.toggle_card(ui, "dred_diag", "cell_dred_diag", "cell_dred_diag_note", true);
        // V4.35: the stream minute log as a switch (activated on
        // Diego's install, switch to turn off), the Draw Packet
        // census (counting only, diagnostic, off for playing)
        // and the last-session card switch.
        self.toggle_card(ui, "stream_log", "cell_stream_log", "cell_stream_log_note", true);
        self.picker_card(ui, "draw_packets", "cell_draw_packets", "cell_draw_packets_note", true);
        // V4.40 P0-3: bind/descriptor span judge, counters only,
        // diagnostic, off for playing, its own cell (never in
        // the same session as the diagnostic counters).
        self.toggle_card(ui, "draw_times", "cell_draw_times", "cell_draw_times_note", true);
        self.toggle_card(ui, "show_last_session", "cell_show_last_session", "cell_show_last_session_note", true);
        // V4.28 graphics-card guard: turning it off cancels a
        // running guard at once; while armed the banner counts
        // the guarded starts left, so the hold-down below is
        // never a silent surprise.
        let guard_was = self.s.on("gpu_crash_guard");
        self.toggle_card(ui, "gpu_crash_guard", "cell_gpu_crash_guard", "cell_gpu_crash_guard_note", true);
        if guard_was && !self.s.on("gpu_crash_guard") {
            self.s.set("gpu_guard_left", "0");
        }
        if play::gpu_guard_active(&self.s) {
            banner(ui, &fmt(self.t("gpu_guard_active"), &[&play::gpu_guard_left(&self.s).to_string()]), true);
        }
        // V4.29 Bogdy 2.6.0 ideas, our own code: the night
        // window barrier (AMD only, on by default), kept
        // textures by use as a switch of its own, and the
        // other-program card-memory warning. All on by default
        // with the switch to turn off; no preset sets them.
        self.toggle_card(ui, "night_window_barrier", "cell_night_window_barrier", "cell_night_window_barrier_note", true);
        self.toggle_card(ui, "kept_lru2", "cell_kept_lru2", "cell_kept_lru2_note", true);
        self.toggle_card(ui, "vram_other_warn", "cell_vram_other_warn", "cell_vram_other_warn_note", true);
        head(ui, self.t("grp_extra"), false);
        let mut extra = self.s.get("extra").to_owned();
        let mut extra_focused = false;
        egui::Frame::new().fill(c::CARD).stroke(Stroke::new(1.0, c::BORDER)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(18, 14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(self.t("extra_title")).font(title_font()));
            ui.add(egui::Label::new(RichText::new(self.t("extra")).font(desc()).color(c::SUB)).wrap());
            ui.add_space(6.0);
            extra_focused = ui
                .add_sized(vec2(ui.available_width(), 36.0), egui::TextEdit::singleline(&mut extra).font(body()).align(Align2::LEFT_CENTER).margin(vec2(10.0, 6.0)))
                .has_focus();
        });
        self.s.set("extra", if extra_focused { extra.as_str() } else { extra.trim() });
        // What extra wins over the screen, listed where it is typed:
        // the last word stays extra's (the A/B mechanism), the silence
        // about it does not.
        if let Some(layer) = &self.root.layer {
            let overrides = play::extra_overrides(&self.s, layer);
            if !overrides.is_empty() {
                let list = overrides
                    .iter()
                    .map(|(name, screen, extra)| {
                        format!("{}: {screen} -> {extra}", self.flag_display(name))
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                banner(ui, &fmt(self.t("extra_override"), &[&list]), true);
            }
            // A V4.08 cell stepping down a preset value: said
            // in the same place, in the direction it happens.
            let cells = play::cell_overrides(&self.s);
            if !cells.is_empty() {
                let list = cells
                    .iter()
                    .map(|(name, preset, cell)| {
                        format!("{}: {preset} -> {cell}", self.flag_display(name))
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                banner(ui, &fmt(self.t("cell_override"), &[&list]), true);
            }
        }
        if play::pool_native_inert(&self.s, self.hw.as_ref().map(|h| h.vram_gb)) {
            banner(ui, self.t("pool_native_inert"), true);
        }
    }

    /// Where the shader cache lives: Clancy's own `cache` folder by default, or one chosen (another
    /// drive with room, a faster one). Typed or picked; Default goes back to Clancy's folder.
    fn cache_folder_card(&mut self, ui: &mut egui::Ui, bw: f32) {
        let Some(layer) = self.root.layer.clone() else { return };
        let mut dir = paths::cache_dir(&layer.home, self.s.get("cache_dir")).display().to_string();
        let (mut browse, mut default, mut typed) = (false, false, None);
        egui::Frame::new().fill(c::CARD).stroke(Stroke::new(1.0, c::BORDER)).corner_radius(CornerRadius::same(10)).inner_margin(egui::Margin::symmetric(18, 14)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(self.t("cache_folder")).font(title_font()));
            ui.add(egui::Label::new(RichText::new(self.t("cache_folder_note")).font(desc()).color(c::SUB)).wrap());
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let field = (ui.available_width() - 2.0 * bw - 20.0).max(180.0);
                let edit = ui.add_sized(vec2(field, 36.0), egui::TextEdit::singleline(&mut dir).font(body()).align(Align2::LEFT_CENTER).margin(vec2(10.0, 6.0)));
                browse = button(ui, self.t("browse"), false, bw, 36.0).clicked();
                default = button(ui, self.t("b_default"), false, bw, 36.0).clicked();
                // A typed folder counts when the field is left: no moving, as a typed path may be
                // half written.
                if edit.lost_focus() && !dir.trim().is_empty() {
                    typed = Some(PathBuf::from(dir.trim().trim_end_matches('\\')));
                }
            });
        });
        ui.add_space(4.0);
        if let Some(t) = typed
            && t != paths::cache_dir(&layer.home, self.s.get("cache_dir"))
        {
            self.cache_folder_chosen(t);
        }
        if browse && self.folder_rx.is_none() {
            let (tx, rx) = channel();
            let (title, start) = (self.t("cache_folder_note").to_owned(), dir.clone());
            std::thread::spawn(move || {
                let _ = tx.send(paths::pick_folder(&title, &start, true));
            });
            self.folder_rx = Some((rx, "cache_dir"));
        }
        if default {
            self.cache_folder_chosen(layer.home.join("cache"));
        }
    }

    /// A new folder for the shader cache: kept, and what the old one holds offered to move there
    /// (a cache left behind means every shader compiled again).
    fn cache_folder_chosen(&mut self, to: PathBuf) {
        let Some(layer) = self.root.layer.clone() else { return };
        let from = paths::cache_dir(&layer.home, self.s.get("cache_dir"));
        if paths::nested(&from, &to) && from != to {
            self.say(self.t("m_cache_nested"), Kind::Warning);
            return;
        }
        if to == layer.home.join("cache") {
            self.s.set("cache_dir", "");
        } else {
            self.s.set("cache_dir", to.display().to_string().trim_end_matches('\\'));
        }
        self.cache_mb = None;
        self.cache_sizes = None;
        let mb = paths::folder_mb(&from);
        if from != to && mb > 0 {
            let ask = fmt(self.t("m_cache_move"), &[&mb.to_string(), &to.display().to_string()]);
            self.ask(ask, Kind::Question, Then::MoveCache(from, to));
        }
    }

    /// The mods `clancy.exe` loads from its mods folders, each with its switch (a mod turned off
    /// is renamed to `.off`), the switch for all of them, and the folder.
    /// The store content switches (Jogo e Mod): Ultimate Edition, Vice City
    /// Pack and additional Store IDs, all off/empty by default. They only
    /// declare offline what the player owns (`CLANCY_OWNED` at PLAY).
    fn store_cards(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("grp_store"), true);
        self.toggle_card(ui, "store_ultimate", "store_ultimate", "store_ultimate_note", true);
        self.toggle_card(ui, "store_vice_city", "store_vice_city", "store_vice_city_note", true);
        let mut owned = self.s.get("store_owned").to_owned();
        let (title, note, hint) = (self.t("store_owned_title"), self.t("store_owned_note"), self.t("store_owned_hint"));
        let mut focused = false;
        card(ui, title, note, true, |ui| {
            let edit = egui::TextEdit::singleline(&mut owned).hint_text(hint).font(body()).margin(vec2(10.0, 6.0));
            focused = ui.add_sized(vec2(ui.available_width(), 36.0), edit).has_focus();
        });
        self.s.set("store_owned", if focused { owned.as_str() } else { owned.trim() });
    }

    /// The mods folders as last read (Mods and the FG page's
    /// OptiScaler status share the cache; leaving both re-reads).
    fn mods_view_cached(&mut self, layer: &paths::Layer) -> ModsView {
        match &self.mods_view {
            Some(v) => v.clone(),
            None => {
                let dirs = mods::dirs(layer);
                let list = mods::list(&dirs);
                let log = std::fs::read(layer.home.join("logs").join("play.log")).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
                let radio = mods::radio_state_of(layer, &dirs);
                let v = ModsView { failures: mods::failures(&log), dirs, list, opti: optiscaler::state(&layer.bin), radio };
                self.mods_view = Some(v.clone());
                v
            }
        }
    }

    fn page_mods(&mut self, ui: &mut egui::Ui) {
        self.store_cards(ui);
        let Some(layer) = self.root.layer.clone() else {
            banner(ui, self.t("m_no_layer"), true);
            return;
        };
        let view = self.mods_view_cached(&layer);
        self.spotify_card(ui, &layer, &view.radio);
        head(ui, self.t("grp_mods"), false);
        self.toggle_card(ui, "mods", "mods_load", "mods_load_note", true);
        let keys = ["b_open", "b_refresh"];
        let bw = keys.iter().map(|k| ui.fonts_mut(|f| f.layout_no_wrap(self.t(k).to_owned(), body(), c::TEXT).size().x) + 36.0).fold(100.0, f32::max);
        let folders: Vec<String> = view.dirs.iter().map(|d| d.display().to_string()).collect();
        let note = fmt(self.t("mods_folders_note"), &[&folders.join("\n")]);
        let mut act = "";
        card(ui, self.t("mods_folders"), &note, true, |ui| {
            if button(ui, self.t("b_open"), false, bw, 32.0).clicked() {
                act = "open";
            }
            if button(ui, self.t("b_refresh"), false, bw, 32.0).clicked() {
                act = "refresh";
            }
        });
        banner(ui, self.t("mods_trust"), true);
        if view.list.is_empty() {
            banner(ui, self.t("mods_none"), false);
        }
        let (on_word, off_word) = (self.t("on"), self.t("off"));
        let mut flip: Option<(usize, bool)> = None;
        for (i, m) in view.list.iter().enumerate() {
            let kb = paths::thousands(m.size.div_ceil(1024), self.lang.thousands());
            let mut note = format!("{}  ·  {kb} KB", m.dir.display());
            if let Some(t) = m.modified {
                note = format!("{note}  ·  {}", paths::local_time(t));
            }
            if let Some(first) = &m.shadowed_by {
                note = format!("{note}\n{}", fmt(self.t("mod_shadowed"), &[&first.display().to_string()]));
            } else if let Some(f) = mods::failure_of(m, &view.failures) {
                note = format!("{note}\n{}", fmt(self.t("mod_failed"), &[&f.code.to_string()]));
            }
            let mut on = m.on;
            card(ui, &m.name, &note, true, |ui| {
                if toggle(ui, &mut on, on_word, off_word) {
                    flip = Some((i, on));
                }
            });
        }
        match act {
            "open" => {
                let dir = mods::main_dir(&layer);
                let _ = std::fs::create_dir_all(&dir);
                paths::open(&dir.display().to_string());
            }
            "refresh" => self.mods_view = None,
            _ => {}
        }
        if let Some((i, on)) = flip
            && let Some(m) = view.list.get(i)
        {
            if let Some(info) = paths::game_running_info() {
                self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
            } else if let Err(e) = mods::set_on(m, on) {
                self.say(fmt(self.t("m_mod_rename"), &[&m.path().display().to_string(), &e.to_string()]), Kind::Warning);
            }
            self.mods_view = None;
        }
    }

    /// The optional Spotify radio (a third-party mod, not in BIGBIG and not tested on it):
    /// what was detected of its loader, mod, config and desktop source, said in the note,
    /// with the configuration opened where it is there and the project's page and the mods
    /// folder always reachable. No installer is bundled or downloaded, and a button that
    /// cannot work yet is disabled with the reason in the note, never a dead click.
    fn spotify_card(&mut self, ui: &mut egui::Ui, layer: &paths::Layer, radio: &mods::RadioState) {
        head(ui, self.t("grp_radio"), false);
        let mut note = self.t("spotify_note").to_owned();
        match &radio.loader {
            Some(name) => note = format!("{note}\nLoader: {name}"),
            None => note = format!("{note}\n{}", self.t("spotify_no_loader")),
        }
        match &radio.radio_mod {
            Some(name) => {
                let word = self.t(if radio.mod_on { "on" } else { "off" });
                note = format!("{note}\nSpotifyRadio: {name} ({word})");
            }
            None => note = format!("{note}\n{}", self.t("spotify_no_mod")),
        }
        if radio.loader.is_some() && radio.mod_on && radio.source.is_some() {
            note = format!("{note}\n{}", self.t("spotify_ready"));
        } else if radio.radio_mod.is_some() && radio.source.is_none() {
            note = format!("{note}\n{}", self.t("spotify_no_source"));
        }
        if !self.s.on("mods") {
            note = format!("{note}\n{}", self.t("spotify_mods_off"));
        }
        note = format!("{note}\n{}", self.t("spotify_steps"));
        let keys = ["b_spotify_config", "b_spotify_page", "b_spotify_vise", "b_spotify_vicehook", "b_spotify_ytm", "b_open"];
        let bw = keys.iter().map(|k| ui.fonts_mut(|f| f.layout_no_wrap(self.t(k).to_owned(), body(), c::TEXT).size().x) + 36.0).fold(120.0, f32::max);
        let (config_label, page_label, open_label) = (self.t("b_spotify_config"), self.t("b_spotify_page"), self.t("b_open"));
        let (vise_label, vicehook_label, ytm_label) = (self.t("b_spotify_vise"), self.t("b_spotify_vicehook"), self.t("b_spotify_ytm"));
        let has_config = radio.config.is_some();
        let mut act = "";
        card(ui, self.t("spotify_title"), &note, true, |ui| {
            ui.add_enabled_ui(has_config, |ui| {
                if button(ui, config_label, false, bw, 32.0).clicked() {
                    act = "config";
                }
            });
            if button(ui, page_label, false, bw, 32.0).clicked() {
                act = "page";
            }
            if button(ui, vise_label, false, bw, 32.0).clicked() {
                act = "vise";
            }
            if button(ui, vicehook_label, false, bw, 32.0).clicked() {
                act = "vicehook";
            }
            if button(ui, ytm_label, false, bw, 32.0).clicked() {
                act = "ytm";
            }
            if button(ui, open_label, false, bw, 32.0).clicked() {
                act = "folder";
            }
        });
        match act {
            "config" => {
                if let Some(path) = &radio.config {
                    paths::open(&path.display().to_string());
                }
            }
            "page" => paths::open(paths::SPOTIFY_RADIO_PAGE),
            "vise" => paths::open(paths::VISE_PAGE),
            "vicehook" => paths::open(paths::VICEHOOK_PAGE),
            "ytm" => paths::open(paths::YTMDESKTOP_PAGE),
            "folder" => {
                let dir = mods::main_dir(layer);
                let _ = std::fs::create_dir_all(&dir);
                paths::open(&dir.display().to_string());
            }
            _ => {}
        }
    }

    /// OptiScaler for frame generation on RTX 20 and 30 cards, and MFG Unlocker with it: each a
    /// switch that downloads and installs it into `bin` (asked first), or removes what the
    /// launcher installed. Off on a card that is not NVIDIA's (Streamline is NVIDIA's), unless
    /// installed: it can always be turned off.
    fn optiscaler_cards(&mut self, ui: &mut egui::Ui, layer: &paths::Layer, st: &optiscaler::State) {
        use optiscaler::Part;
        head(ui, self.t("grp_opti_status"), false);
        let busy = self.task.is_some();
        let (on_word, off_word) = (self.t("on"), self.t("off"));
        let installed = st.manifest.optiscaler.is_some();
        let mut state = match &st.manifest.optiscaler {
            Some(v) if st.changed.is_empty() => fmt(self.t("os_state_on"), &[v]),
            Some(v) => fmt(self.t("os_state_changed"), &[v, &st.changed.join(", ")]),
            None if !st.foreign.is_empty() => fmt(self.t("os_state_foreign"), &[&st.foreign.join(", ")]),
            None => self.t("os_state_none").to_owned(),
        };
        if installed && !play::has_streamline(Some(layer)) {
            state = format!("{state}. {}", self.t("os_no_streamline"));
        }
        let note = format!("{}\n{state}", self.t(if self.has_nvidia { "os_note" } else { "os_note_other" }));
        let mut os_on = installed;
        let mut click: Option<(Part, bool)> = None;
        card(ui, self.t("os_title"), &note, (self.has_nvidia || installed) && !busy, |ui| {
            if toggle(ui, &mut os_on, on_word, off_word) {
                click = Some((Part::OptiScaler, os_on));
            }
        });
        let unlocker = st.manifest.unlocker.is_some();
        let mfg_state = match &st.manifest.unlocker {
            Some(v) => fmt(self.t("mfg_state_on"), &[v]),
            None if !st.foreign_unlocker.is_empty() => self.t("mfg_state_foreign").to_owned(),
            None => self.t("os_state_none").to_owned(),
        };
        let mfg_note = format!("{}\n{mfg_state}", fmt(self.t("mfg_note"), &[optiscaler::UNLOCKER_VERSION]));
        let mut mfg_on = unlocker;
        card(ui, self.t("mfg_title"), &mfg_note, (installed || unlocker) && !busy, |ui| {
            if toggle(ui, &mut mfg_on, on_word, off_word) {
                click = Some((Part::Unlocker, mfg_on));
            }
        });
        if let Some(task) = &self.task
            && let Work::OptiScaler(..) = task.work
        {
            let p = task.progress.lock().map(|p| p.clone()).unwrap_or_default();
            banner(ui, &format!("… {p}"), false);
        }
        let Some((part, on)) = click else { return };
        if let Some(info) = paths::game_running_info() {
            self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
            return;
        }
        let bin = layer.bin.display().to_string();
        let foreign = match part {
            Part::OptiScaler => &st.foreign,
            Part::Unlocker => &st.foreign_unlocker,
        };
        if on && !foreign.is_empty() {
            self.say(fmt(self.t("m_os_foreign"), &[&foreign.join(", "), &bin]), Kind::Warning);
        } else if on {
            let ask = match part {
                Part::OptiScaler => fmt(self.t("m_os_get"), &[optiscaler::VERSION, &(optiscaler::SIZE >> 20).to_string(), &bin, optiscaler::PAGE]),
                Part::Unlocker => fmt(self.t("m_mfg_get"), &[optiscaler::UNLOCKER_VERSION, &(optiscaler::UNLOCKER_SIZE >> 20).max(1).to_string(), &bin, optiscaler::UNLOCKER_PAGE]),
            };
            self.ask(ask, Kind::Question, Then::OptiScaler(part));
        } else {
            match optiscaler::remove(&layer.bin, part) {
                Ok(r) => {
                    let removed = if r.removed.is_empty() { "-".to_owned() } else { r.removed.join(", ") };
                    let mut text = fmt(self.t("m_os_removed"), &[&bin, &removed]);
                    if !r.kept.is_empty() {
                        text = format!("{text}\n\n{}", fmt(self.t("m_os_kept"), &[&r.kept.join(", ")]));
                    }
                    self.say(text, Kind::Info);
                }
                Err(e) => self.say(fmt(self.t("m_os_failed"), &[&format!("{e:#}")]), Kind::Warning),
            }
            self.mods_view = None;
        }
    }

    /// Windows' GPU timeout: how long a card may take before Windows resets it (the run then
    /// ends with a device removal), read from the registry; raised to 10 s, or back to Windows'
    /// own, by `clancy.exe tdr` run as Administrator.
    fn tdr_card(&mut self, ui: &mut egui::Ui, bw: f32) {
        let now = *self.tdr.0.get_or_insert_with(paths::tdr_delay);
        let note = fmt(self.t("t_tdr_note"), &[&now.unwrap_or(2).to_string()]);
        let busy = self.tdr.1.is_some();
        let mut run: Option<&'static str> = None;
        card(ui, self.t("t_tdr"), &note, true, |ui| {
            ui.add_enabled_ui(!busy && now.is_none_or(|s| s < 10), |ui| {
                if button(ui, self.t("b_tdr_raise"), false, bw, 32.0).clicked() {
                    run = Some("tdr --delay 10");
                }
            });
            if now.is_some() {
                ui.add_enabled_ui(!busy, |ui| {
                    if button(ui, self.t("b_tdr_reset"), false, bw, 32.0).clicked() {
                        run = Some("tdr --reset");
                    }
                });
            }
        });
        if let (Some(args), Some(layer)) = (run, &self.root.layer) {
            let exe = layer.exe.clone();
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let _ = tx.send(paths::run_elevated(&exe, args));
            });
            self.tdr.1 = Some(rx);
        } else if run.is_some() {
            self.say(self.t("m_no_layer"), Kind::Warning);
        }
    }

    /// Suporte/Apoio's head: the LivePix button and the top supporters.
    /// The list comes from the repo's `donors` branch (see `donors.rs`);
    /// while it loads, is unpublished or the network fails, the section
    /// says discreetly that there is nobody to show yet -- no error, and
    /// never an invented name.
    fn support_section(&mut self, ui: &mut egui::Ui) {
        head(ui, self.t("grp_support"), true);
        let mut open = false;
        card(ui, self.t("donate"), self.t("donate_tip"), true, |ui| {
            open = donate_button(ui).clicked();
        });
        if open {
            paths::open(paths::DONATE_URL);
        }
        head(ui, self.t("donors_top"), false);
        if self.donors.is_empty() {
            ui.add(egui::Label::new(RichText::new(self.t("donors_none")).font(desc()).color(c::SUB)).wrap());
            ui.add_space(4.0);
        } else {
            let donors = self.donors.clone();
            for (n, d) in donors.iter().enumerate() {
                // One card per supporter: trophy and medal colour for the
                // podium, rank and name, value at the right, message under.
                egui::Frame::new()
                    .fill(c::CARD)
                    .stroke(Stroke::new(1.0, if n < 3 { medal_color(n) } else { c::BORDER }))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(egui::Margin { left: 12, right: 12, top: 9, bottom: 9 })
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::hover());
                            if n < 3 {
                                paint_trophy(ui.painter(), r.center(), medal_color(n));
                            } else {
                                paint_text(ui, r.center(), Align2::CENTER_CENTER, &format!("{}", n + 1), semi(13.0), c::DIM);
                            }
                            ui.vertical(|ui| {
                                ui.add(egui::Label::new(
                                    RichText::new(format!("{}. {}", n + 1, d.name)).font(strong()).color(c::TEXT),
                                ).wrap());
                                if !d.message.is_empty() {
                                    ui.add(egui::Label::new(RichText::new(&d.message).font(desc()).color(c::SUB)).wrap());
                                }
                            });
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(donors::reais(d.cents)).font(semi(13.0)).color(medal_color(n)));
                            });
                        });
                    });
                ui.add_space(6.0);
            }
        }
        ui.add(egui::Label::new(RichText::new(self.t("donors_note")).font(small()).color(c::DIM)).wrap());
        ui.add_space(8.0);
    }
    /// Saves the current choices as profile `name` and marks it active
    /// (the choices on screen are that profile now).
    fn save_profile_now(&mut self, name: &str) {
        match profiles::save(&self.root.ini(), &self.s, name) {
            Ok(()) => {
                self.s.set("profile", name.trim());
                self.profiles = None;
                self.say(fmt(self.t("m_profile_done"), &[name.trim()]), Kind::Info);
            }
            Err(e) => self.say(fmt(self.t("m_profile_failed"), &[&e.to_string()]), Kind::Warning),
        }
    }

    /// Configuration profiles (Suporte/Apoio): the saved ones as chips
    /// (click applies, after asking; the game must be closed), a name
    /// field and Save, and a Delete beside each chip. What a profile
    /// carries is `crate::profiles`' whitelist; applying backs
    /// `launcher.ini` up and takes effect at the next game start.
    /// A preset diff as dialog lines: `+` joins, `~` changes, `=` is a
    /// manual flag kept, `-` is removed (only the two known-harmful/dead
    /// cases), each with its count so a long list stays readable.
    fn preset_diff_text(&self, diff: &profiles::PresetDiff) -> String {
        let names = |items: &[String]| items.join(", ");
        let added: Vec<String> = diff.added.iter().map(|(n, v)| format!("{n}={v}")).collect();
        let changed: Vec<String> = diff
            .changed
            .iter()
            .map(|(n, a, b)| format!("{n}: {a} -> {b}"))
            .chain(diff.settings_changed.iter().map(|(n, a, b)| format!("{n}: {a} -> {b}")))
            .collect();
        let preserved: Vec<String> = diff
            .preserved
            .iter()
            .map(|(n, v)| if v.is_empty() { n.clone() } else { format!("{n}={v}") })
            .collect();
        let removed: Vec<String> = diff.removed.iter().map(|(n, v)| format!("{n}={v}")).collect();
        fmt(
            self.t("m_preset_diff"),
            &[
                &format!("{} ({})", names(&added), added.len()),
                &format!("{} ({})", names(&changed), changed.len()),
                &format!("{} ({})", names(&preserved), preserved.len()),
                &format!("{} ({})", names(&removed), removed.len()),
            ],
        )
    }

    fn profiles_card(&mut self, ui: &mut egui::Ui, bw: f32) {
        if self.profiles.is_none() {
            self.profiles = Some(profiles::list(&self.root.ini()));
        }
        let names = self.profiles.clone().unwrap_or_default();
        let active = self.s.get("profile").to_owned();
        let (title, note, none, save_label, delete_label, presets_title, undo_label) = (
            self.t("grp_profiles"),
            self.t("profile_note"),
            self.t("profile_none"),
            self.t("b_profile_save"),
            self.t("b_profile_delete"),
            self.t("preset_title"),
            self.t("b_preset_undo"),
        );
        let can_undo = self.last_preset_backup.as_ref().is_some_and(|b| b.is_file());
        let preset_labels: Vec<(&'static str, String, String)> = profiles::ENGINE_PRESETS
            .iter()
            .map(|p| (p.id, self.t(p.label_key).to_owned(), self.t(p.note_key).to_owned()))
            .collect();
        let active_preset = active.strip_prefix(profiles::PRESET_PREFIX).unwrap_or("");
        let mut name_field = self.profile_name.clone();
        let mut act: Option<(&str, String)> = None;
        card(ui, title, note, true, |ui| {
            ui.vertical(|ui| {
                ui.label(RichText::new(presets_title).font(strong()).color(c::SUB));
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    for (id, label, tip) in &preset_labels {
                        if chip_button(ui, label, *id == active_preset, 120.0, 32.0).on_hover_text(tip).clicked() {
                            act = Some(("preset", (*id).to_owned()));
                        }
                    }
                    if can_undo && button(ui, undo_label, false, bw, 32.0).clicked() {
                        act = Some(("undo", String::new()));
                    }
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                    if names.is_empty() {
                        ui.label(RichText::new(none).font(body()).color(c::SUB));
                    }
                    for name in &names {
                        if chip_button(ui, name, *name == active, 90.0, 32.0).clicked() {
                            act = Some(("apply", name.clone()));
                        }
                        if button(ui, delete_label, false, bw, 32.0).clicked() {
                            act = Some(("delete", name.clone()));
                        }
                    }
                    ui.add_sized(
                        vec2(220.0, 36.0),
                        egui::TextEdit::singleline(&mut name_field).hint_text("FPS / Quality").font(body()).align(Align2::LEFT_CENTER).margin(vec2(10.0, 6.0)),
                    );
                    if button(ui, save_label, true, bw, 36.0).clicked() {
                        act = Some(("save", name_field.trim().to_owned()));
                    }
                });
            });
        });
        self.profile_name = name_field;
        match act {
            Some(("preset", id)) => self.ask_preset(&id),
            Some(("undo", _)) => {
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else if let Some(backup) = self.last_preset_backup.clone() {
                    let ask = fmt(self.t("m_preset_undo_ask"), &[&backup.display().to_string()]);
                    self.ask(ask, Kind::Question, Then::UndoPreset(backup));
                }
            }
            Some(("save", name)) => {
                if !profiles::valid_name(&name) {
                    self.say(self.t("m_profile_bad_name").to_owned(), Kind::Warning);
                } else if names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
                    let ask = fmt(self.t("m_profile_overwrite_ask"), &[&name]);
                    self.ask(ask, Kind::Question, Then::SaveProfile(name));
                } else {
                    self.save_profile_now(&name);
                }
            }
            Some(("apply", name)) => {
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else {
                    let ask = fmt(self.t("m_profile_apply_ask"), &[&name]);
                    self.ask(ask, Kind::Question, Then::ApplyProfile(name));
                }
            }
            Some(("delete", name)) => {
                let ask = fmt(self.t("m_profile_delete_ask"), &[&name]);
                self.ask(ask, Kind::Question, Then::DeleteProfile(name));
            }
            _ => {}
        }
    }

    fn reload_ab_files(&mut self) {
        self.ab_files = self
            .root
            .layer
            .as_ref()
            .map(|l| ab_compare::list_csvs(&l.home.join("logs")))
            .unwrap_or_default();
        self.ab_loaded = true;
        if self.ab_files.len() >= 2 {
            self.ab_a = Some(1);
            self.ab_b = Some(0);
        } else if self.ab_files.len() == 1 {
            self.ab_a = Some(0);
            self.ab_b = Some(0);
        } else {
            self.ab_a = None;
            self.ab_b = None;
        }
        self.ab_res_a = self.ab_a.and_then(|i| self.ab_files.get(i)).map(|p| ab_compare::summarize_csv(p));
        self.ab_res_b = self.ab_b.and_then(|i| self.ab_files.get(i)).map(|p| ab_compare::summarize_csv(p));
    }

    fn ab_compare_card(&mut self, ui: &mut egui::Ui, bw: f32) {
        if !self.ab_loaded {
            self.reload_ab_files();
        }
        let (title, note, refresh_label, label_a, label_b, empty_msg) = (
            self.t("t_ab"),
            self.t("t_ab_note"),
            self.t("b_ab_refresh"),
            self.t("ab_base"),
            self.t("ab_variant"),
            self.t("ab_empty"),
        );
        let col_metric = self.t("ab_col_metric");
        let col_delta = self.t("ab_col_delta");
        let m_frames = self.t("ab_m_frames");
        let m_fps = self.t("ab_m_fps");
        let m_low1 = self.t("ab_m_low1");
        let m_low01 = self.t("ab_m_low01");
        let m_p50 = self.t("ab_m_p50");
        let m_p95 = self.t("ab_m_p95");
        let m_p99 = self.t("ab_m_p99");
        let m_max = self.t("ab_m_max");
        let m_vram = self.t("ab_m_vram");
        let m_draws = self.t("ab_m_draws");

        let mut refresh = false;
        let mut pick_a = self.ab_a;
        let mut pick_b = self.ab_b;
        let file_name_of = |p: &PathBuf| -> String {
            p.file_name().and_then(|n| n.to_str()).unwrap_or("?").to_owned()
        };

        card(ui, title, note, true, |ui| {
            ui.vertical(|ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                    if button(ui, refresh_label, false, bw, 32.0).clicked() {
                        refresh = true;
                    }
                    if !self.ab_files.is_empty() {
                        ui.label(RichText::new(label_a).font(body()).color(c::SUB));
                        let sel_a = pick_a.and_then(|i| self.ab_files.get(i)).map(file_name_of).unwrap_or_else(|| "—".into());
                        egui::ComboBox::from_id_salt("ab_pick_a")
                            .width(210.0)
                            .selected_text(RichText::new(sel_a).font(body()))
                            .show_ui(ui, |ui| {
                                for (i, p) in self.ab_files.iter().enumerate() {
                                    ui.selectable_value(&mut pick_a, Some(i), file_name_of(p));
                                }
                            });
                        ui.label(RichText::new(label_b).font(body()).color(c::SUB));
                        let sel_b = pick_b.and_then(|i| self.ab_files.get(i)).map(file_name_of).unwrap_or_else(|| "—".into());
                        egui::ComboBox::from_id_salt("ab_pick_b")
                            .width(210.0)
                            .selected_text(RichText::new(sel_b).font(body()))
                            .show_ui(ui, |ui| {
                                for (i, p) in self.ab_files.iter().enumerate() {
                                    ui.selectable_value(&mut pick_b, Some(i), file_name_of(p));
                                }
                            });
                    }
                });
                ui.add_space(6.0);
                if self.ab_files.is_empty() {
                    ui.label(RichText::new(empty_msg).font(body()).color(c::SUB));
                } else {
                    match (&self.ab_res_a, &self.ab_res_b) {
                        (Some(Ok(a)), Some(Ok(b))) => {
                            let d = ab_compare::compare(a, b);
                            // V4.22: warn where the two sessions
                            // differ in what the comparison
                            // depends on (build/driver/FG/cells);
                            // never blocks the comparison.
                            let sib_a = pick_a.and_then(|i| self.ab_files.get(i)).and_then(|p| ab_compare::session_sibling(p));
                            let sib_b = pick_b.and_then(|i| self.ab_files.get(i)).and_then(|p| ab_compare::session_sibling(p));
                            let divergence = match (&sib_a, &sib_b) {
                                (Some(x), Some(y)) => ab_compare::session_divergence(x, y),
                                _ => Vec::new(),
                            };
                            let no_sibling = sib_a.is_none() || sib_b.is_none();
                            let delta_color = |val: f64, higher_is_better: bool| {
                                if val.abs() < 0.05 {
                                    c::SUB
                                } else if (val > 0.0) == higher_is_better {
                                    c::GOOD
                                } else {
                                    c::BAD
                                }
                            };
                            egui::Grid::new("ab_compare_grid").num_columns(4).spacing([18.0, 4.0]).show(ui, |ui| {
                                ui.label(RichText::new(col_metric).font(strong()).color(c::SUB));
                                ui.label(RichText::new(label_a).font(strong()).color(c::SUB));
                                ui.label(RichText::new(label_b).font(strong()).color(c::SUB));
                                ui.label(RichText::new(col_delta).font(strong()).color(c::SUB));
                                ui.end_row();

                                let rows: [(&str, String, String, String, Color32); 10] = [
                                    (m_frames, format!("{}", a.frames), format!("{}", b.frames), format!("{:+}", b.frames as isize - a.frames as isize), c::SUB),
                                    (m_fps, format!("{:.2}", a.avg_fps), format!("{:.2}", b.avg_fps), format!("{:+.2}", d.avg_fps), delta_color(d.avg_fps, true)),
                                    (m_low1, format!("{:.2}", a.low1_fps), format!("{:.2}", b.low1_fps), format!("{:+.2}", d.low1_fps), delta_color(d.low1_fps, true)),
                                    (m_low01, format!("{:.2}", a.low01_fps), format!("{:.2}", b.low01_fps), format!("{:+.2}", d.low01_fps), delta_color(d.low01_fps, true)),
                                    (m_p50, format!("{:.2}", a.p50_ms), format!("{:.2}", b.p50_ms), format!("{:+.2}", d.p50_ms), delta_color(d.p50_ms, false)),
                                    (m_p95, format!("{:.2}", a.p95_ms), format!("{:.2}", b.p95_ms), format!("{:+.2}", d.p95_ms), delta_color(d.p95_ms, false)),
                                    (m_p99, format!("{:.2}", a.p99_ms), format!("{:.2}", b.p99_ms), format!("{:+.2}", d.p99_ms), delta_color(d.p99_ms, false)),
                                    (m_max, format!("{:.2}", a.max_ms), format!("{:.2}", b.max_ms), format!("{:+.2}", d.max_ms), delta_color(d.max_ms, false)),
                                    (m_vram, format!("{}", a.vram_max_mb), format!("{}", b.vram_max_mb), format!("{:+}", d.vram_max_mb), c::SUB),
                                    (m_draws, format!("{:.0}", a.avg_draws), format!("{:.0}", b.avg_draws), format!("{:+.0}", d.avg_draws), c::SUB),
                                ];
                                for (name, va, vb, vd, dc) in rows {
                                    ui.label(RichText::new(name).font(body()).color(c::TEXT));
                                    ui.label(RichText::new(va).font(body()).color(c::SUB));
                                    ui.label(RichText::new(vb).font(body()).color(c::TEXT));
                                    ui.label(RichText::new(vd).font(strong()).color(dc));
                                    ui.end_row();
                                }
                            });
                            if no_sibling {
                                ui.label(RichText::new(self.t("ab_no_session")).font(body()).color(c::SUB));
                            } else if !divergence.is_empty() {
                                ui.label(RichText::new(self.t("ab_divergence")).font(strong()).color(c::BAD));
                                for line in divergence.iter().take(12) {
                                    ui.label(RichText::new(line).font(body()).color(c::SUB));
                                }
                            }
                        }
                        (Some(Err(e)), _) | (_, Some(Err(e))) => {
                            ui.label(RichText::new(e).font(body()).color(c::BAD));
                        }
                        _ => {}
                    }
                }
            });
        });

        if refresh {
            self.reload_ab_files();
        } else {
            if pick_a != self.ab_a {
                self.ab_a = pick_a;
                self.ab_res_a = pick_a.and_then(|i| self.ab_files.get(i)).map(|p| ab_compare::summarize_csv(p));
            }
            if pick_b != self.ab_b {
                self.ab_b = pick_b;
                self.ab_res_b = pick_b.and_then(|i| self.ab_files.get(i)).map(|p| ab_compare::summarize_csv(p));
            }
        }
    }

    fn page_tools(&mut self, ui: &mut egui::Ui) {
        let keys = ["b_open", "b_zip", "b_clear", "b_clear_old", "b_reset", "b_check", "b_import", "b_tdr_raise", "b_tdr_reset", "b_notes", "upd_check", "b_preflight", "b_preflight_busy", "b_preflight_base", "b_ab_refresh"];
        let bw = keys.iter().map(|k| ui.fonts_mut(|f| f.layout_no_wrap(self.t(k).to_owned(), body(), c::TEXT).size().x) + 36.0).fold(120.0, f32::max);
        let layer = self.root.layer.clone();
        self.support_section(ui);
        head(ui, self.t("grp_files"), false);
        self.toggle_card(ui, "save_backup", "save_backup", "save_backup_note", true);
        head(ui, self.t("grp_measure"), false);
        let mut act = "";
        {
            // One click: flags, config, hashes, driver, page file and the shader manifest
            // into logs\preflight-latest.txt, compared with the baseline. Nothing is changed;
            // while it (or the logs' zip) runs, the button says so instead of taking a click.
            let busy = self.bg_rx.is_some();
            let mut note = self.t("t_preflight_note").to_owned();
            if !self.preflight_latest {
                note = format!("{note}\n{}", self.t("m_preflight_no_base"));
            }
            let run_label = self.t(if busy { "b_preflight_busy" } else { "b_preflight" });
            let (base_label, open_label) = (self.t("b_preflight_base"), self.t("b_open"));
            let has_latest = self.preflight_latest;
            card(ui, self.t("t_preflight"), &note, true, |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    if button(ui, run_label, true, bw, 32.0).clicked() {
                        act = "preflight";
                    }
                });
                ui.add_enabled_ui(!busy && has_latest, |ui| {
                    if button(ui, base_label, false, bw, 32.0).clicked() {
                        act = "preflight_base";
                    }
                });
                if button(ui, open_label, false, bw, 32.0).clicked() {
                    act = "logs";
                }
            });
        }
        card(ui, self.t("t_logs"), self.t("t_logs_note"), true, |ui| {
            if button(ui, self.t("b_open"), false, bw, 32.0).clicked() {
                act = "logs";
            }
        });
        if self.goto_ab {
            // Asked for from Inicio: land on the comparator, not the area's top.
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
            ui.scroll_to_rect(r, Some(Align::TOP));
            self.goto_ab = false;
        }
        self.ab_compare_card(ui, bw);
        card(ui, self.t("t_zip"), self.t("t_zip_note"), true, |ui| {
            if button(ui, self.t("b_zip"), false, bw, 32.0).clicked() {
                act = "zip";
            }
        });
        card(ui, self.t("t_saves"), self.t("t_saves_note"), true, |ui| {
            if button(ui, self.t("b_open"), false, bw, 32.0).clicked() {
                act = "saves";
            }
            if button(ui, self.t("b_import"), false, bw, 32.0).clicked() {
                act = "import";
            }
        });
        // The shader caches, separated: this version's, the old drivers'/cards' pipeline
        // folders (only those go with "Delete old"), and the driver's own caches.
        head(ui, self.t("grp_cache"), false);
        let comma = self.lang.decimal_comma();
        let sizes = self.cache_sizes.clone();
        let cleaning = self.cache_clean_rx.is_some();
        let note = match &sizes {
            None => self.t("cache_measuring").to_owned(),
            Some(z) => fmt(
                self.t("t_cache_sizes"),
                &[
                    &cachesize::gb(z.total_mb, comma),
                    &cachesize::gb(z.total_mb.saturating_sub(z.old_mb), comma),
                    &cachesize::gb(z.old_mb, comma),
                ],
            ),
        };
        card(ui, self.t("t_cache"), &format!("{note}. {}", self.t("t_cache_note")), true, |ui| {
            ui.add_enabled_ui(!cleaning, |ui| {
                if button(ui, self.t("b_clear"), false, bw, 32.0).clicked() {
                    act = "cache";
                }
            });
            let old = !cleaning && sizes.as_ref().is_some_and(|z| !z.old.is_empty());
            if ui.add_enabled_ui(old, |ui| button(ui, self.t("b_clear_old"), false, bw, 32.0)).inner.clicked() {
                act = "cache_old";
            }
        });
        if let Some(z) = &sizes
            && !z.drivers.is_empty()
        {
            // Those under 100 MB are not named (they are emptied with the others).
            let big: Vec<_> = z.drivers.iter().filter(|(_, _, mb)| *mb >= 100).collect();
            let shown = if big.is_empty() { z.drivers.iter().collect() } else { big };
            let list = shown
                .iter()
                .map(|(name, _, mb)| format!("{name} {} GB", cachesize::gb(*mb, comma)))
                .collect::<Vec<_>>()
                .join(" \u{b7} ");
            card(ui, self.t("t_driver_cache"), &format!("{list}. {}", self.t("t_driver_cache_note")), true, |ui| {
                ui.add_enabled_ui(!cleaning, |ui| {
                    if button(ui, self.t("b_clear"), false, bw, 32.0).clicked() {
                        act = "driver_cache";
                    }
                });
            });
        }
        self.cache_folder_card(ui, bw);
        self.tdr_card(ui, bw);
        head(ui, self.t("grp_launcher"), false);
        card(ui, self.t("t_upstream"), self.t("t_upstream_note"), true, |ui| {
            if button(ui, self.t("b_open"), false, bw, 32.0).clicked() {
                act = "page";
            }
        });
        let upd_label = if self.upd_installing {
            format!("{}…", fmt(self.t("upd_install"), &[self.upd.as_ref().map_or("", |r| r.tag.as_str())]))
        } else if self.upd_busy {
            self.t("upd_checking").to_owned()
        } else if let Some(rel) = &self.upd {
            fmt(self.t("upd_install"), &[&rel.tag])
        } else {
            self.t("upd_check").to_owned()
        };
        let catalog = self.upd_catalog.clone();
        let previous = self.upd_previous.clone();
        let mut catalog_pick: Option<update::Release> = None;
        card(ui, self.t("t_update"), self.t("upd_manual_note"), true, |ui| {
            if button(ui, &upd_label, self.upd.is_some(), bw, 32.0).clicked() {
                act = "updcheck";
            }
            if button(ui, self.t("upd_versions"), false, bw, 32.0).clicked() {
                act = "updversions";
            }
            if let Some(prev) = &previous
                && button(ui, &fmt(self.t("upd_rollback"), &[prev]), false, bw, 32.0).clicked()
            {
                act = "updrollback";
            }
            if button(ui, self.t("b_notes"), false, bw, 32.0).clicked() {
                act = "updnotes";
            }
            // The catalog as fetched: each published version with its
            // zip's SHA-256 (the first digits; the install verifies
            // the whole hash), installable only by its own click and
            // the question that follows. A release without its pair
            // is listed without an install, never a dead button.
            if let Some(releases) = &catalog {
                ui.add_space(6.0);
                for rel in releases {
                    ui.horizontal_wrapped(|ui| {
                        let hash = rel
                            .hash
                            .as_deref()
                            .map(|h| format!("SHA-256 {}...", &h[..12.min(h.len())]))
                            .unwrap_or_else(|| self.t("upd_no_hash").to_owned());
                        let current = if rel.tag == self.root.display_version { " *" } else { "" };
                        ui.label(RichText::new(format!("{}{current}  {hash}", rel.tag)).font(body()).color(c::TEXT));
                        if rel.zip.is_some() && rel.sha256.is_some() && rel.tag != self.root.display_version
                            && button(ui, &fmt(self.t("upd_install"), &[&rel.tag]), false, bw, 32.0).clicked()
                        {
                            catalog_pick = Some(rel.clone());
                        }
                    });
                }
            }
        });
        if let Some(rel) = catalog_pick {
            let text = fmt(self.t("upd_install_ask"), &[&rel.tag, &self.root.display_version]);
            self.ask(text, Kind::Info, Then::Update(rel));
        }
        if matches!(act, "logs" | "saves" | "import" | "zip" | "cache" | "cache_old" | "driver_cache" | "preflight" | "preflight_base") && layer.is_none() {
            self.say(self.t("m_no_layer"), Kind::Warning);
            return;
        }
        match act {
            "updcheck" => self.update_click(),
            "updversions" => {
                if can_update(self.upd_busy, self.task.is_some()) {
                    self.upd_busy = true;
                    let (tx, rx) = channel();
                    self.upd_rx = Some(rx);
                    std::thread::spawn(move || {
                        let _ = tx.send(UpdMsg::Catalog(update::catalog().map_err(|e| format!("{e:#}"))));
                    });
                }
            }
            "updrollback" => {
                if let Some(prev) = self.upd_previous.clone() {
                    let text = fmt(self.t("upd_rollback_ask"), &[&prev, &self.root.display_version]);
                    self.ask(text, Kind::Question, Then::Rollback);
                }
            }
            "updnotes" => paths::open(self.upd.as_ref().map_or(update::UPDATE_PAGE, |r| r.page.as_str())),
            "logs" | "saves" => {
                if let Some(l) = layer {
                    let d = l.home.join(if act == "logs" { "logs" } else { "data" });
                    let _ = std::fs::create_dir_all(&d);
                    paths::open(&d.display().to_string());
                }
            }
            "preflight" => {
                if self.bg_rx.is_none() {
                    let (root, s, hw, lang) = (self.root.clone(), self.s.clone(), self.hw.clone(), self.lang);
                    let (tx, rx) = channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(BgMsg::PreflightPreview(preflight::preview(&root, &s, hw.as_ref(), lang)));
                    });
                    self.bg_rx = Some(rx);
                }
            }
            "preflight_base" => {
                if let Some(l) = layer {
                    match preflight::use_baseline(&l.home) {
                        Ok(path) => self.say(fmt(self.t("m_preflight_base_done"), &[&path.display().to_string()]), Kind::Info),
                        Err(e) => self.say(fmt(self.t("m_preflight_failed"), &[&e]), Kind::Warning),
                    }
                }
            }
            "zip" => self.start_log_zip(),
            "cache" => {
                if let Some(l) = layer {
                    if let Some(info) = paths::game_running_info() {
                        self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                    } else {
                        let dir = paths::cache_dir(&l.home, self.s.get("cache_dir"));
                        // The exact folder is named in the question:
                        // `cache_dir` is free text, and "delete the
                        // cache" must never be a surprise folder.
                        let ask = format!(
                            "{}\n{}",
                            fmt(self.t("m_clear"), &[&paths::folder_mb(&dir).to_string()]),
                            dir.display()
                        );
                        let mut protected = vec![l.home.clone(), self.root.dir.clone()];
                        let game_dir = self.s.get("game_dir").trim();
                        if !game_dir.is_empty() {
                            protected.push(PathBuf::from(game_dir));
                        }
                        self.ask(ask, Kind::Question, Then::ClearCache(dir, protected));
                    }
                }
            }
            "cache_old" => {
                if let (Some(l), Some(z)) = (layer, &self.cache_sizes) {
                    if let Some(info) = paths::game_running_info() {
                        self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                    } else {
                        let cache = paths::cache_dir(&l.home, self.s.get("cache_dir"));
                        let ask = fmt(
                            self.t("m_cache_old_ask"),
                            &[&cachesize::gb(z.old_mb, self.lang.decimal_comma())],
                        );
                        self.ask(ask, Kind::Question, Then::RemoveOld(cache, z.old.clone()));
                    }
                }
            }
            "driver_cache" => {
                if let Some(z) = &self.cache_sizes {
                    if let Some(info) = paths::game_running_info() {
                        self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                    } else {
                        let total: u64 = z.drivers.iter().map(|(_, _, mb)| mb).sum();
                        let ask = fmt(
                            self.t("m_driver_ask"),
                            &[&cachesize::gb(total, self.lang.decimal_comma())],
                        );
                        let dirs = z.drivers.iter().map(|(_, d, _)| d.clone()).collect();
                        self.ask(ask, Kind::Question, Then::ClearDriver(dirs));
                    }
                }
            }
            "import" => {
                // A backup is the likeliest pick: the dialog opens on the backups folder.
                if let Some(info) = paths::game_running_info() {
                    self.say(format!("{} {}", self.t("m_close_game"), info.describe()), Kind::Warning);
                } else if let Some((layer, _)) = self.title_data()
                    && self.folder_rx.is_none()
                {
                    let backups = layer.home.join("backups");
                    let start = if backups.is_dir() { backups } else { self.root.dir.clone() };
                    let (tx, rx) = channel();
                    let (title, start) = (self.t("import_pick").to_owned(), start.display().to_string());
                    std::thread::spawn(move || {
                        let _ = tx.send(paths::pick_folder(&title, &start, false));
                    });
                    self.folder_rx = Some((rx, "import"));
                }
            }
            "page" => paths::open(paths::REPO_URL),
            _ => {}
        }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // Closing during the update's file swap would kill it midway
        // and leave a mixed install: refused, and said once. Only the
        // swap blocks closing -- a stuck download never traps the
        // player in the window. Closing during "Preparar shaders"
        // would leave its process compiling with no window, beside
        // the next start's own making: refused too, and the
        // preparation is cancelled instead, so closing again once it
        // has stopped goes through.
        let cleaning = self.cache_clean_rx.is_some();
        let preparing = matches!(self.task.as_ref().map(|t| &t.work), Some(Work::Prepare));
        if close_blocked(
            self.upd_swapping.load(std::sync::atomic::Ordering::Relaxed),
            self.task.as_ref().map(|t| &t.work),
            cleaning,
            ctx.input(|i| i.viewport().close_requested()),
        ) {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if preparing {
                self.prepare_cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                if !self.prepare_close_warned {
                    self.prepare_close_warned = true;
                    self.say(self.t("m_prepare_close").to_owned(), Kind::Warning);
                }
            } else if self.task.is_some() || cleaning {
                // Deps, a cache move, OptiScaler or cache cleanup: wait out.
                if !self.task_close_warned {
                    self.task_close_warned = true;
                    self.say(self.t("m_task_close").to_owned(), Kind::Warning);
                }
            } else if !self.upd_close_warned {
                self.upd_close_warned = true;
                self.say(self.t("upd_installing_wait").to_owned(), Kind::Warning);
            }
        }
        self.first_frames(&ctx);
        self.poll(&ctx);
        let enter = self.keys(&ctx);
        let win = ctx.content_rect();
        // Jaxe shell: sidebar full height, bottom PLAY bar, right
        // inspector always, header over the centre, centre scrolls
        // per view.
        egui::Panel::left("sidebar").exact_size(sidebar_width(win.width())).resizable(false).frame(egui::Frame::new().fill(c::SIDE)).show(ui, |ui| self.sidebar(ui));
        egui::Panel::bottom("playbar").exact_size(playbar_height()).resizable(false).frame(egui::Frame::new().fill(c::SIDE)).show(ui, |ui| self.playbar(ui, &ctx));
        egui::Panel::right("inspector").exact_size(inspector_width(win.width())).resizable(false).frame(egui::Frame::new().fill(c::SIDE)).show(ui, |ui| self.inspector(ui));
        egui::Panel::top("header").exact_size(chrome_height(win.width())).frame(egui::Frame::new().fill(c::BASE)).show(ui, |ui| self.header(ui));
        egui::CentralPanel::default().frame(egui::Frame::new().fill(c::PAGE)).show(ui, |ui| {
            let view = view_of(self.page, self.section);
            let bucket = (view, win.width() < 1024.0, win.height() < 640.0);
            let reset_scroll = bucket != self.scroll_bucket;
            self.scroll_bucket = bucket;
            let mut scroll = egui::ScrollArea::vertical().id_salt(("view", view)).auto_shrink([false, false]);
            if reset_scroll {
                scroll = scroll.vertical_scroll_offset(0.0);
            }
            scroll.show(ui, |ui| {
                egui::Frame::new().inner_margin(egui::Margin { left: 24, right: 24, top: 16, bottom: 20 }).show(ui, |ui| {
                    let content_w = content_width_for(win.width());
                    ui.set_width(content_w);
                    ui.set_max_width(content_w);
                    self.view_content(ui);
                });
            });
        });
        // View crossfade: paint only, input already landed; reduced
        // motion switches instantly.
        if !motion::reduced() {
            let t = self.area_changed_at.elapsed().as_secs_f32() / 0.14;
            if t < 1.0 && self.opened_at.elapsed().as_secs_f32() > 0.8 {
                let fade_rect = Rect::from_min_max(
                    pos2(win.left() + sidebar_width(win.width()), win.top() + chrome_height(win.width())),
                    pos2(win.right() - inspector_width(win.width()), win.bottom() - playbar_height()),
                );
                ui.painter().rect_filled(fade_rect, CornerRadius::ZERO, alpha(c::PAGE, (120.0 * (1.0 - motion::ease_out(t))) as u8));
                ctx.request_repaint();
            }
        }
        self.s.set("last_tab", last_tab_value(self.page, self.section));
        // The mods folders read again when Mods/FG is next shown.
        if !matches!((self.page, self.section), (6, _) | (2, "fg")) {
            self.mods_view = None;
        }
        if enter && self.root.layer.is_some() {
            self.play(&ctx, 0);
        }
        if let Some(then) = self.show_dialog(&ctx) {
            self.run(then, &ctx);
            ctx.request_repaint();
        }
        if self.s != self.saved {
            self.save_choices();
        }
    }
}

/// The window's icon: a deep blue-black rounded square with a neon-pink B,
/// a neon-orange lightning bolt and a thin neon-blue edge.
pub fn window_icon() -> egui::IconData {
    let n = 64usize;
    let mut rgba = vec![0u8; n * n * 4];
    let bolt: [(f32, f32); 7] = [
        (44.0, 6.0), (58.0, 6.0), (47.0, 27.0), (57.0, 27.0),
        (35.0, 58.0), (41.0, 35.0), (33.0, 35.0),
    ];
    let in_bolt = |x: f32, y: f32| {
        let mut inside = false;
        let mut j = bolt.len() - 1;
        for i in 0..bolt.len() {
            let (xi, yi) = bolt[i];
            let (xj, yj) = bolt[j];
            if (yi > y) != (yj > y) && x < (xj - xi) * (y - yi) / (yj - yi) + xi {
                inside = !inside;
            }
            j = i;
        }
        inside
    };
    let in_b = |x: f32, y: f32| {
        let bar = (13.0..23.0).contains(&x) && (15.0..50.0).contains(&y);
        let bowl = |cy: f32, r: f32| {
            let dx = (x - 32.0).max(0.0);
            (13.0..=32.0 + r).contains(&x)
                && (dx * dx + (y - cy) * (y - cy)).sqrt() <= r
                && (y - cy).abs() <= r
        };
        let hole = |cy: f32, r: f32| {
            let dx = (x - 31.0).max(0.0);
            x >= 23.0 && (dx * dx + (y - cy) * (y - cy)).sqrt() <= r && (y - cy).abs() <= r
        };
        (bar || bowl(23.0, 8.5) || bowl(41.5, 9.5)) && !hole(23.0, 3.6) && !hole(41.5, 4.4)
    };
    for y in 0..n {
        for x in 0..n {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            if !(4.0..60.0).contains(&fx) || !(4.0..60.0).contains(&fy) {
                continue;
            }
            // Rounded corners (radius 12).
            let (cx, cy) = (fx.clamp(16.0, 48.0), fy.clamp(16.0, 48.0));
            if (fx - cx) * (fx - cx) + (fy - cy) * (fy - cy) > 144.0 {
                continue;
            }
            let (cr, cg, cb) = if in_b(fx, fy) {
                (255, 46, 154)
            } else if in_bolt(fx, fy) {
                (255, 122, 26)
            } else if fx < 6.0 || fx > 58.0 || fy < 6.0 || fy > 58.0 {
                (0, 183, 255)
            } else {
                (5, 8, 20)
            };
            let i = (y * n + x) * 4;
            rgba[i..i + 4].copy_from_slice(&[cr, cg, cb, 255]);
        }
    }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}

#[cfg(test)]
mod ui_tests {
    use super::*;

    #[test]
    fn search_folds_accents_and_only_navigates_to_real_pages() {
        let entries: Vec<(String, usize, &'static str)> = vec![
            ("Gr\u{e1}fico".into(), 1, ""),
            ("Detalhe de textura".into(), 2, ""),
            ("Comparador A/B".into(), 7, ""),
        ];
        assert_eq!(search_filter(&entries, "grafico"), vec![0]);
        assert_eq!(search_filter(&entries, "TEXTURA"), vec![1]);
        assert_eq!(search_filter(&entries, "  "), Vec::<usize>::new());
        assert_eq!(search_filter(&entries, "xyz"), Vec::<usize>::new());
        // Every indexed option names a real text and a real view, once.
        let mut seen = std::collections::HashSet::new();
        for (key, page, section) in SEARCH_INDEX {
            assert!(*page < PAGES.len(), "{key}: page {page}");
            assert!(valid_section(*page, section), "{key}: view {page}:{section}");
            assert_ne!(text(Lang::En, key), *key, "{key}: no English text");
            assert!(seen.insert(*key), "{key}: indexed twice");
        }
    }

    #[test]
    fn v434_minidump_rollback_and_io_cache_ttl() {
        // A failed arm/disarm puts the switch back, both ways; a
        // success or an untouched switch changes nothing.
        assert_eq!(minidump_rollback(false, true, false), Some("off"));
        assert_eq!(minidump_rollback(true, false, false), Some("on"));
        assert_eq!(minidump_rollback(false, true, true), None);
        assert_eq!(minidump_rollback(true, true, false), None);
        assert_eq!(minidump_rollback(false, false, false), None);
        // Display IO cache: fresh inside 2 s, stale past it.
        assert!(system::io_cache_fresh(std::time::Duration::ZERO));
        assert!(system::io_cache_fresh(std::time::Duration::from_secs(2)));
        assert!(!system::io_cache_fresh(std::time::Duration::from_millis(2001)));
    }

    #[test]
    fn footer_phrase_is_exact() {
        assert_eq!(FOOTER_PHRASE, "Projeto de BigNubinho");
        assert_eq!(paths::DONATE_URL, "https://livepix.gg/bignubinho");
    }

    #[test]
    fn update_and_close_guards_hold_their_table() {
        assert!(can_update(false, false));
        assert!(!can_update(true, false));
        assert!(!can_update(false, true));
        assert!(!can_update(true, true));
        assert!(can_install_update(false, false));
        assert!(!can_install_update(true, false));
        assert!(!can_install_update(false, true));
        // PLAY beside an install, any task, or cache cleanup: refused; alone: allowed.
        assert!(!play_blocked(false, false, false));
        assert!(play_blocked(true, false, false));
        assert!(play_blocked(false, true, false));
        assert!(play_blocked(false, false, true));
        assert!(play_blocked(true, true, true));
        // Closing: the swap, every task, and cache cleanup block it; no
        // request, or nothing running, never does.
        let tasks = [
            Work::Deps(Vec::new()),
            Work::Prepare,
            Work::MoveCache(PathBuf::from("a"), PathBuf::from("b")),
            Work::OptiScaler(optiscaler::Part::OptiScaler, true),
        ];
        for task in &tasks {
            assert!(close_blocked(false, Some(task), false, true));
            assert!(!close_blocked(false, Some(task), false, false));
        }
        assert!(close_blocked(false, None, true, true));
        assert!(!close_blocked(false, None, true, false));
        assert!(close_blocked(true, None, false, true));
        assert!(!close_blocked(true, None, false, false));
        assert!(!close_blocked(false, None, false, true));
    }

    #[test]
    fn prepare_status_line_shows_the_real_count_or_the_phase_alone() {
        let at = |made, of| play::PrepareProgress { phase: play::PreparePhase::Compiling, made, of, loaded: 0, skipped: 0, made_without: 0, reason_code: 0 };
        assert_eq!(prepare_status_line("Compiling pipelines", at(12, 340)), "Compiling pipelines: 12 / 340 (3%)");
        assert_eq!(prepare_status_line("Compiling pipelines", at(340, 340)), "Compiling pipelines: 340 / 340 (100%)");
        // A zero total: no 0 / 0, no made-up percent.
        assert_eq!(prepare_status_line("Starting the preparation", at(0, 0)), "Starting the preparation…");
    }

    #[test]
    fn chrome_and_dock_fit_default_and_minimum() {
        // Jaxe shell metrics: header 60, playbar 76, sidebar and
        // inspector always visible, centre keeps room for the widest
        // control row (picker 300 + card margins) at both sizes.
        assert_eq!(chrome_height(1280.0), 60.0);
        assert_eq!(chrome_height(760.0), 60.0);
        assert_eq!(playbar_height(), 76.0);
        assert_eq!(sidebar_width(1280.0), 228.0);
        assert_eq!(sidebar_width(940.0), 184.0);
        assert_eq!(sidebar_width(760.0), 64.0);
        assert_eq!(inspector_width(1280.0), 320.0);
        assert_eq!(inspector_width(1024.0), 272.0);
        assert_eq!(inspector_width(760.0), 232.0);
        assert_eq!(content_width_for(1280.0), 684.0);
        assert!(content_width_for(760.0) >= 400.0, "{}", content_width_for(760.0));
    }

    #[test]
    fn inicio_first_screen_is_whole_at_1280x800() {
        // Hero + Quality header + preset cards + readiness in the
        // centre column between sidebar and inspector; the cards
        // wrap to two rows there and the page scrolls -- what must
        // hold is readable card width and a hero that fits its text.
        assert_eq!(inicio_hero_h(content_width_for(1280.0)), 216.0);
        assert_eq!(inicio_card_cols(content_width_for(1280.0), 5), 3);
        assert_eq!(inicio_card_cols(1232.0, 5), 5);
        assert_eq!(inicio_card_cols(560.0, 5), 3);
        assert_eq!(inicio_card_cols(480.0, 5), 2);
        let content_w = content_width_for(1280.0);
        let card_w: f32 = (content_w - 14.0 * 2.0) / 3.0;
        assert!(card_w >= 200.0, "card {card_w}");
        let ratio = card_w / INICIO_CARD_H;
        assert!((1.0..1.45).contains(&ratio), "ratio {ratio}");
        // First screen accounting stays honest about the shell.
        assert!(inicio_first_screen_h(1280.0, 800.0) > 800.0 - chrome_height(1280.0) - playbar_height());
    }

    #[test]
    fn dock_compact_rows_end_above_the_pinned_phrase() {
        // Inspector at the minimum window: 540 - header - playbar.
        let height = 540.0 - chrome_height(760.0) - playbar_height();
        // Title/seal/5 summary rows/about/close end above the phrase
        // pinned at height-72; LivePix below it, no overlap.
        let rows_end = 10.0 + 12.0 + 50.0 + 10.0 + 5.0 * (20.0 + 4.0) + 6.0 + 10.0 + 52.0 + 4.0 + 44.0;
        assert!(rows_end <= height - 72.0 + 44.0, "rows {rows_end} vs height {height}");
        assert!(!top3_fits(rows_end, height, 3), "top 3 omitted at the minimum");
        // Usual window: room for the top 3 above LivePix/phrase.
        let height = 800.0 - chrome_height(1280.0) - playbar_height();
        let rows_end = 18.0 + 18.0 + 64.0 + 16.0 + 5.0 * (24.0 + 4.0) + 6.0 + 10.0 + 72.0 + 4.0 + 64.0;
        assert!(top3_fits(rows_end, height, 3), "top 3 fits the usual inspector");
        assert!(!top3_fits(rows_end, height, 0), "no donors, no block");
        assert_eq!(top3_height(1), 52.0);
        assert_eq!(top3_height(9), top3_height(3));
    }

    #[test]
    fn readiness_chips_block_only_what_already_blocks() {
        // All good: nothing blocks.
        let ok = chip_states(true, false, 0, false, true);
        assert!(!chips_block_play(&ok));
        // Warnings (extra, update, first shaders) never block.
        let warn = chip_states(true, false, 3, true, false);
        assert_eq!(warn[1], ChipState::Warn);
        assert!(!chips_block_play(&warn));
        // No game folder and game running block, as today.
        assert!(chips_block_play(&chip_states(false, false, 0, false, true)));
        assert!(chips_block_play(&chip_states(true, true, 0, false, true)));
    }

    #[test]
    fn preset_summary_and_suggestion_are_honest() {
        assert_eq!(preset_summary("@preset:streaming16"), PresetSummary::Active("streaming16".into()));
        assert_eq!(preset_summary("V402"), PresetSummary::Named("V402".into()));
        assert_eq!(preset_summary(""), PresetSummary::Custom);
        // 16 GB class: streaming suggestion, never turbo/experimental,
        // and no preset lowers texture/upscaler (no massinha config).
        assert_eq!(suggested_preset(Some(16.0)), "streaming16");
        assert_eq!(suggested_preset(Some(8.0)), "default");
        assert_eq!(suggested_preset(None), "default");
        for preset in profiles::ENGINE_PRESETS {
            assert!(!preset.extra.contains("TEXTURE_DETAIL"), "{}", preset.id);
            assert!(!preset.extra.contains("UPSCALER"), "{}", preset.id);
            if preset.id == suggested_preset(Some(16.0)) {
                assert!(!preset.experimental);
            }
        }
    }

    #[test]
    fn sidebar_reaches_every_page_and_view_is_valid() {
        assert_eq!(SIDEBAR.len(), 13);
        // Every functional page is reachable; page 4 (F10 options)
        // rides in the Controles view, the rest have their own row.
        for page in 0..PAGES.len() {
            if page == 4 {
                continue;
            }
            assert!(SIDEBAR.iter().any(|v| v.4 == page), "page {page} unreachable");
        }
        // No duplicated view, labels/descriptions are real texts.
        let mut seen = std::collections::HashSet::new();
        for view in SIDEBAR {
            assert!(seen.insert((view.4, view.5)), "view {} duplicated", view.0);
            assert_ne!(text(Lang::En, view.1), view.1, "{}: label", view.0);
            assert_ne!(text(Lang::En, view.2), view.2, "{}: desc", view.0);
            assert_eq!(view_of(view.4, view.5), SIDEBAR.iter().position(|v| v.0 == view.0).unwrap());
        }
        // Ctrl+1..9 / --page land on each page's first view.
        assert_eq!(default_section(0), "");
        assert_eq!(default_section(2), "");
        assert_eq!(default_section(9), "");
        // last_tab round-trips, and old values still parse.
        for view in SIDEBAR {
            assert_eq!(parse_last_tab(&last_tab_value(view.4, view.5)), (view.4, view.5), "{}", view.0);
        }
        assert_eq!(parse_last_tab("display"), (1, ""));
        assert_eq!(parse_last_tab("amd"), (8, ""));
        assert_eq!(parse_last_tab("quality:fg"), (2, "fg"));
        assert_eq!(parse_last_tab("quality:bogus"), (2, ""));
        assert_eq!(parse_last_tab(""), (0, ""));
    }

    #[test]
    fn slider_fraction_clamps_to_the_rail() {
        assert_eq!(slider_fraction(15.0, 15.0, 240.0), 0.0);
        assert_eq!(slider_fraction(240.0, 15.0, 240.0), 1.0);
        assert_eq!(slider_fraction(999.0, 15.0, 240.0), 1.0);
        assert!((slider_fraction(127.5, 15.0, 240.0) - 0.5).abs() < 0.001);
    }

    #[test]
    fn palette_keeps_neon_pink_orange_and_blue_distinct_and_legible() {
        assert_ne!(c::NEON_PINK, c::NEON_ORANGE);
        assert_ne!(c::NEON_ORANGE, c::NEON_BLUE);
        assert_ne!(c::NEON_PINK, c::NEON_BLUE);
        // Neon with a fixed meaning: pink action, orange alert, blue ready.
        assert_eq!(c::NEON_PINK, Color32::from_rgb(255, 61, 127));
        assert_eq!(c::NEON_ORANGE, Color32::from_rgb(255, 138, 61));
        assert_eq!(c::NEON_BLUE, Color32::from_rgb(61, 169, 255));
        assert_eq!(c::FOCUS, c::NEON_PINK);
        assert_eq!(c::GOOD, c::NEON_BLUE);
        assert_eq!(c::BAD, c::NEON_ORANGE);
        fn luminance(color: Color32) -> f32 {
            let lin = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * lin(color.r()) + 0.7152 * lin(color.g()) + 0.0722 * lin(color.b())
        }
        fn contrast(a: Color32, b: Color32) -> f32 {
            let (hi, lo) = (luminance(a).max(luminance(b)), luminance(a).min(luminance(b)));
            (hi + 0.05) / (lo + 0.05)
        }
        // Body text clears WCAG 4.5:1 on all three graphite surfaces.
        for fg in [c::TEXT, c::SUB, c::DIM] {
            for bg in [c::BASE, c::CARD, c::ELEVATED] {
                assert!(contrast(fg, bg) >= 4.5, "text {fg:?} on {bg:?} is {:.2}:1", contrast(fg, bg));
            }
        }
        assert!(contrast(c::TEXT, c::NAV_SEL) >= 4.5, "tab label on the pink tint");
        // The bright neons clear 4.5:1 as icons and borders on the canvas.
        for neon in [c::NEON_PINK, c::NEON_ORANGE, c::NEON_BLUE] {
            assert!(contrast(neon, c::BASE) >= 4.5, "neon {neon:?} on BASE is {:.2}:1", contrast(neon, c::BASE));
        }
        // Filled pink under white text (PLAY, primary and update
        // buttons) clears the normal-text 4.5:1 floor in every state,
        // not just the 3:1 large-text floor PLAY alone would need.
        for fill in [c::ACCENT_FILL, c::ACCENT_FILL_HOVER, c::ACCENT_FILL_DOWN] {
            assert!(contrast(c::WHITE, fill) >= 4.5, "white on filled pink {fill:?} is {:.2}:1", contrast(c::WHITE, fill));
        }
        // V4.05 gradients: PLAY is large text (3:1 floor), nav pills
        // are normal text (4.5:1 floor), at both stops.
        for stop in [c::PLAY_GRAD_A, c::PLAY_GRAD_B] {
            assert!(contrast(c::WHITE, stop) >= 3.0, "white on PLAY gradient {stop:?} is {:.2}:1", contrast(c::WHITE, stop));
        }
        for stop in [c::NAV_GRAD_A, c::NAV_GRAD_B] {
            assert!(contrast(c::WHITE, stop) >= 4.5, "white on nav gradient {stop:?} is {:.2}:1", contrast(c::WHITE, stop));
        }
    }
}

#[cfg(test)]
mod motion_tests {
    use super::motion;

    #[test]
    fn ease_out_lands_soft_and_never_overshoots() {
        assert_eq!(motion::ease_out(0.0), 0.0);
        assert_eq!(motion::ease_out(1.0), 1.0);
        // Fast start (ease-out, not ease-in): past halfway by mid-time.
        assert!(motion::ease_out(0.5) > 0.8);
        let mut prev = 0.0;
        for i in 0..=20 {
            let v = motion::ease_out(i as f32 / 20.0);
            assert!((0.0..=1.0).contains(&v) && v >= prev);
            prev = v;
        }
        // Routine UI travel stays under the 300ms ceiling.
        assert!(motion::STATE < 0.3);
        // Entrance stagger: delayed elements wait, all land by
        // delay+ENTER, reduced motion is instant.
        assert_eq!(motion::enter_t(0.0, 0.1, false), 0.0);
        assert_eq!(motion::enter_t(0.1 + motion::ENTER, 0.1, false), 1.0);
        assert_eq!(motion::enter_t(0.0, 0.34, true), 1.0);
        assert!(motion::ENTER + 0.34 < 0.65);
    }
}

/// How often the launcher looks for this folder's game and repaints for
/// it: every second while it is not running, every five while it is.
fn game_poll_secs(running: bool) -> u64 {
    if running { 5 } else { 1 }
}

#[cfg(test)]
mod game_poll_tests {
    #[test]
    fn game_poll_is_rare_while_the_game_runs() {
        assert_eq!(super::game_poll_secs(false), 1);
        assert_eq!(super::game_poll_secs(true), 5);
    }
}
