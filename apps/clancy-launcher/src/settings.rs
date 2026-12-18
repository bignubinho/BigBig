//! `launcher.ini`: the launcher's choices, as `launcher.ps1` kept them (the same keys, defaults,
//! order and format, so that an update keeps every choice). A line `key = value`; unknown keys
//! are dropped, a key missing takes its default.

use std::path::Path;

/// `prompts_version` of a file written since the button icons' default became `auto` (1.7.4):
/// the icons follow the last device used. A file without it had `xbox` as the default, written
/// out whether chosen or not; it is read as `auto` once.
pub const PROMPTS_VERSION: &str = "2";

/// Every key with its default, in the order they are written.
pub const DEFAULTS: &[(&str, &str)] = &[
    ("ui_language", ""),
    ("game_dir", ""),
    ("console", "series-x"),
    ("language", "auto"),
    ("skip_intro", "off"),
    ("window_mode", "borderless"),
    ("monitor", "primary"),
    ("resolution", "default"),
    ("screen_size", "on"),
    ("frame_rate", "60"),
    ("vsync", "off"),
    ("even_pacing", "off"),
    ("hdr", "off"),
    ("exposure", "0"),
    ("upscaler", "fsr native"),
    ("fsr_version", "newest"),
    ("sharpening", "default"),
    ("frame_generation", "off"),
    ("fg_backend", "ngx"),
    ("texture_detail", "full"),
    // V4.02 image options (Clancy 1.9.4 switches, reimplemented):
    // both off by default, cost said on the Quality page.
    ("anisotropy_16x", "off"),
    ("amd_texture_distance", "off"),
    ("stream_budget", "default"),
    ("texture_upgrades", "default"),
    ("crowd_density", "100%"),
    ("traffic_density", "100%"),
    ("input", "auto"),
    ("mouse_sens", "1.0"),
    ("invert_y", "off"),
    ("prompts", "auto"),
    ("prompts_version", PROMPTS_VERSION),
    ("ds_triggers", "off"),
    ("sdl_pads", "off"),
    ("first_person", "off"),
    ("perf_panel", "off"),
    ("audio_lock", "auto"),
    ("weather_fix", "off"),
    ("cache_dir", ""),
    ("cache_old_seen", "0"),
    ("rt_omm", "on"),
    ("quality_ultra", "off"),
    ("metrics", "off"),
    ("pipeline_wait", "off"),
    ("priority", "off"),
    ("mmcss", "off"),
    ("mods", "on"),
    ("store_ultimate", "off"),
    ("store_vice_city", "off"),
    ("store_owned", ""),
    ("extra", ""),
    ("reco_version", ""),
    ("driver_dismissed", ""),
    ("shaders_seen", ""),
    ("rebar_seen", ""),
    ("save_backup", "on"),
    ("memory_check", "on"),
    ("close_on_play", "on"),
    ("last_tab", "game"),
    ("profile", ""),
    ("nv_heap", "ask"),
    ("nv_heap_crash", "0"),
    ("saves_import", "ask"),
    ("crash_seen", "0"),
    // V3.22 (Victory/Bogdy launcher ideas, reimplemented): checking for an
    // update on open can be turned off (installing was and stays a click
    // after a question, never silent), and a small crash minidump is
    // opt-in, off until asked for (`services::set_minidump`).
    ("check_updates", "on"),
    ("crash_minidump", "off"),
    // V4.06 A/B cells (opt-in, off by default, cost said on the
    // Advanced page): each switch sets exactly the engine flag(s)
    // named in `play::environment`; absent while off, so turning
    // one off writes no `=0` anywhere and `extra` still wins.
    ("drain_visible_extra", "off"),
    ("diag_counters", "off"),
    ("detile_joblist", "off"),
    ("detile_joblist_group", "off"),
    ("heap_kernel_shadow", "off"),
    // V4.10 heap K1 emission (opt-in, off by default): the C++
    // kernel emits candidates/spans; shadow compare + Rust
    // fallback stay. Activated for Diego after deploy, always
    // with this switch to turn it off.
    ("heap_kernel_emit", "off"),
    // V4.08 Ryzen/paging/bindless cells (opt-in, off by default):
    // choices default `off` = absent from the environment (the
    // engine/preset value stands); toggles as the V4.06 cells.
    ("ryzen_thin", "off"),
    ("thin_priority_demand", "off"),
    ("ryzen_ds", "off"),
    ("ryzen_early", "off"),
    ("cores_reserve1", "off"),
    ("pipeline_inworld_1", "off"),
    ("recording_6", "off"),
    ("paging_heartbeat_stats", "off"),
    ("kept_trim_outside", "off"),
    ("hosted_retry", "off"),
    // V4.09 descriptor/CopyBatch/C++ cells (opt-in, off by
    // default): two behaviour toggles for engines that already
    // exist OFF, three shadow counters.
    ("dynamic_chunk", "off"),
    ("async_compute", "off"),
    ("remake_stats", "off"),
    ("copy_flush_stats", "off"),
    ("root_stats", "off"),
    // V4.11 roadmap cells (opt-in, off by default in code;
    // activated on Diego's install with the switch to turn
    // off): detile floor of 2, heap K2 shadow + probe, warm
    // compute prebind (Jaxe piece, reimplemented).
    ("detile_joblist_small", "off"),
    ("heap_k2_shadow", "off"),
    ("pipeline_prebind_compute", "off"),
    // V4.12 CPUxGPU cells (off by default in code; activated on
    // Diego's install with the switch to turn off): GPU time by
    // render phase (diagnostic), exact F16 shader narrowing,
    // detile job-list record via groupshared, heap hold without
    // the double clone.
    ("gpu_card_times", "off"),
    ("shader_f16_native", "off"),
    ("detile_joblist_lds", "off"),
    ("heap_hold_move", "off"),
    // V4.13 exact cells (off by default in code; the first
    // six activated on Diego's install with the switch to
    // turn off) and the shader-identity toggles, which stay
    // OFF until the F16/card-times bracket closes: they
    // retranslate on the first open.
    ("heap_resolve_no_clone", "off"),
    ("heap_checksum_once", "off"),
    ("wide_left_atomic", "off"),
    ("card_compare_tree", "off"),
    ("card_fetch_one_barrier", "off"),
    ("card_state_hoist", "off"),
    ("shader_opt_scan", "off"),
    ("shader_licm_probe", "off"),
    // V4.14 upstream 1.9.6/1.9.7 cells. Recording order and
    // the AMD lens-prepass skip are on by default in the
    // engine (and here, so the switch can turn them off);
    // boost, the raised stream pool and XMA SIMD are off by
    // default in code and activated on Diego's install with
    // the switch to turn off.
    ("recording_order", "on"),
    ("recording_boost", "off"),
    ("lens_prepass_skip", "on"),
    ("stream_pool_12g", "off"),
    ("xma_simd", "off"),
    // V4.14 Hybrid UM shadow counter: log only, off by
    // default in code, activated on Diego's install.
    ("hybrid_um_shadow", "off"),
    // V4.16 big pack cells: off by default in code; the safe
    // ones activated on Diego's install with the switch to
    // turn off. Denoiser/quality groups stay off until he
    // chooses them (visible image cost).
    ("barrier_batch", "off"),
    ("slab_reuse", "off"),
    ("async_log", "off"),
    ("heap_compare_sample", "off"),
    ("card_before_lazy", "off"),
    ("send_early_out", "off"),
    ("pipeline_inworld_4", "off"),
    ("drain_carry", "off"),
    ("fsr_fg_proxy", "off"),
    ("recording_time_sample", "off"),
    ("vram_governor_enforce", "off"),
    ("denoiser_raw", "off"),
    ("quality_shadows", "off"),
    ("quality_rt", "off"),
    ("quality_reflection", "off"),
    // V4.17 RT cells, off by default in code: rt_reduced
    // (settings-only low) is activated on Diego's install
    // with the switch to turn off; rt_no_hits is a
    // diagnostic that breaks the picture on purpose and
    // is never activated for him.
    ("rt_reduced", "off"),
    ("rt_no_hits", "off"),
    // V4.18 ranking pack cells: off by default in code;
    // the safe ones activated on Diego's install with
    // the switch to turn off. compiler_guard defaults on
    // (the engine default on AMD; off writes the =0).
    // zlib_store and no_shader_replace are diagnostics,
    // never activated for him. mip_bias is a picker.
    ("thin_empty_skip", "off"),
    ("dispatch_clamp", "off"),
    ("made_ready", "off"),
    ("mips_visible_prio", "off"),
    ("mips_expected_boost", "off"),
    ("mips_take_unlocked", "off"),
    ("reaper_batch", "off"),
    ("pace_precise", "off"),
    ("card_compare_merge_runs", "off"),
    ("antiflash_count", "off"),
    ("compiler_guard", "on"),
    ("mip_bias", "off"),
    ("zlib_store", "off"),
    ("no_shader_replace", "off"),
    // V4.19 GPT six-front audit cells: off by default in
    // code; the safe ones activated on Diego's install
    // with the switch to turn off. texture_distance_
    // high_mat is settings-only (0.5 -> 1); the DS cells
    // are engine flags that already existed without a
    // switch; queue/cull are counters only.
    ("texture_distance_high_mat", "off"),
    ("ds_yield", "off"),
    ("inflate_libdeflate", "off"),
    ("ds_tex_prio", "off"),
    ("landing_prio", "off"),
    // V4.32 DirectStorage read priority (the Clancy 1.9.9
    // piece, audited selective: the engine already runs its
    // readers at normal priority since V3.6, so this switch
    // only makes that effective value visible and reversible
    // in the launcher -- on writes normal, off writes below,
    // the old starved queue, for A/B; extra keeps last word).
    ("ds_priority", "on"),
    ("queue_why_stats", "off"),
    ("cull_suspect_stats", "off"),
    // V4.21 three-mission cells: off by default in code;
    // the safe counters/switches activated on Diego's
    // install with the switch to turn off. async_saves
    // and pipeline_cache_carry stay OFF on his install
    // (save/frame correlation + kill-test, and the carry
    // device gate, are pending). kept_mips is a picker;
    // 2048 is today's effective value from the preset.
    ("tex_time_to_visible", "off"),
    ("heap_hold_vec_shadow", "off"),
    ("queue_ram_stats", "off"),
    ("fast_bcpack", "off"),
    ("async_saves", "off"),
    ("kept_mips", "off"),
    ("pipeline_reuse_diag", "off"),
    ("pipeline_cache_carry", "off"),
    // V4.22 own-technology cells: off by default in code;
    // the safe counters/index/switches activated on
    // Diego's install with the switch to turn off.
    // route_warm stays OFF and pressure_governor ships
    // shadow there (declared exceptions: protection and
    // shed behaviour wait for their counters to be read).
    ("session_report", "off"),
    ("route_index", "off"),
    ("route_warm", "off"),
    ("pressure_governor", "off"),
    ("pass_submit_census", "off"),
    ("detile_bytes", "off"),
    ("submit_coalesce", "off"),
    ("submit_ahead", "off"),
    // V4.23 Mandy 2.1.0 audit cells: shader_census counts
    // only and ds_cache_gb bounds the decoded-result store
    // (both off by default in code, activated on Diego's
    // install with the switch to turn off). audio_decode
    // defaults ON in code like the engine (decoder threads
    // at high priority since 1.7); off writes the =0.
    ("shader_census", "off"),
    ("audio_decode", "on"),
    ("ds_cache_gb", "off"),
    // V4.24 downtown-CPU cells: the heap bulk hold in a
    // plain list (shadow-proved, fallback total) and two
    // reason counters. Off by default in code, activated
    // on Diego's install with the switch to turn off.
    ("heap_batch_resolve", "off"),
    ("dropped_reason_stats", "off"),
    ("join_wait_stats", "off"),
    // V4.25 Jaxe-audit cells: barrier dedup only when
    // consumed, sampled route eviction with real
    // recency, the footprint cache widened (it already
    // existed) and the DS store key reserved before the
    // copy -- activated on Diego's install with the
    // switch to turn off. The three counters (empty
    // lists, FSR barriers, TLAS reuse) are diagnostic:
    // off in the playing combo, on in the measurement
    // profile. All off by default in code; no preset
    // sets them, extra keeps the last word.
    ("barrier_dedup_conditional", "off"),
    ("route_lru_sampled", "off"),
    ("tex_footprint_cache", "off"),
    ("ds_store_reserve", "off"),
    ("empty_list_stats", "off"),
    ("fsr_barrier_stats", "off"),
    ("tlas_reuse_stats", "off"),
    // T1-sombra heap delta journal + descriptor census: counting
    // only, diagnostic CPU cost. Declared exception to "activated
    // to test": off in the playing combo (it would perturb the
    // measurement it feeds), on as "So contar" for the measurement
    // session. No enforce value exists in this stage.
    ("heap_delta", "off"),
    // V4.33 DRED diagnostic switch: off for playing (declared
    // diagnostic exception), on only for a crash-diagnosis
    // session. Off writes no flag, keeping after-crash auto.
    ("dred_diag", "off"),
    // V4.26 AMD tab: Anti-Lag 2 as a launcher switch (written to the
    // title file at each Play, like vsync) and the external AMDNR suite
    // (AMDNR by 3zwr1, downloaded only from the AMD tab, never shipped):
    // the switch, its generated-frames multiplier and its neural preset.
    // All off/default in code, activated on Diego's install with the
    // switch to turn off; no preset sets them, extra keeps the last word
    // on the variables.
    ("antilag2", "off"),
    ("amd_neural", "off"),
    ("amd_neural_fg", "off"),
    ("amd_neural_preset", "quality"),
    // V4.27 Jaxe parity: the neural runtime apart from the suite switch
    // (off = generated frames only, auto = the suite chooses, mochi =
    // the runtime this install already used), custom passes/scale over
    // the preset, the FSR frame pacing picker, and the Detail cards
    // (object detail distance and the post effects, real title keys).
    // All off/default in code; no preset sets them.
    ("amd_neural_runtime", "mochi"),
    ("amd_neural_passes", "preset"),
    ("amd_neural_scale", "preset"),
    ("fsr_fg_pacing", "auto"),
    ("detail_lod", "default"),
    ("detail_post", "default"),
    // V4.28 Bogdy 2.6.0 idea, reimplemented in our own code:
    // after a graphics-card/driver stop (the crash log the
    // launcher already reads), the next 3 starts keep the
    // known risky switches off. Off by default in code,
    // activated on Diego's install with the switch to turn
    // off; no preset sets it. The two hidden keys are the
    // guarded starts left and the crash already handled, so
    // an old crash never re-arms and a profile never carries
    // another PC's guard state.
    ("gpu_crash_guard", "off"),
    ("gpu_guard_left", "0"),
    ("gpu_guard_crash", "0"),
    // V4.30 Bogdy 2.6.0 ideas, reimplemented in our own code.
    // All three default ON in code (the night barrier is the
    // engine's AMD default, off writes the =0; kept_lru2 was
    // already on in Diego's extra, now a switch of its own, off
    // writes the =0; the other-program VRAM warning only reads
    // and banners, it blocks nothing). No preset sets them;
    // extra keeps the last word on the variables, the guard
    // excepted as documented.
    ("night_window_barrier", "on"),
    ("kept_lru2", "on"),
    ("vram_other_warn", "on"),
    // Native Frame Warp on any card (idea reimplemented from Jaxe;
    // see NOTICE) and Dynamic MFG for the external suite's XeFG mode.
    // All off/default in code; no preset sets them. The warp values are
    // written to the title file and seeded by variable at Play, then
    // stay live in F10; Dynamic MFG only reaches the suite ini.
    ("frame_warp", "off"),
    ("frame_warp_with_fg", "off"),
    ("frame_warp_edge", "inpaint"),
    ("frame_warp_smoothing", "35"),
    ("frame_warp_pad_dps", "200"),
    ("frame_warp_overscan", "4"),
    ("frame_warp_strength", "100"),
    ("frame_warp_max_deg", "6"),
    ("frame_warp_fov", "70"),
    ("amd_neural_dynamic_mfg", "off"),
    ("amd_neural_mfg_target", "auto"),
    // V4.35: the stream minute log as a switch (the engine flag
    // already existed; off by default in code, activated on
    // Diego's install with the switch to turn off, now also
    // sampling the title's starved/pressure/reserve in release),
    // the Draw Packet census (counting only, diagnostic cost,
    // declared exception: off for playing, count-only for its
    // measurement session; no enforce exists), and the last
    // session card on Play (idea of the Bogdy Launcher 2.1.0,
    // reimplemented; on by default in code, switch to hide,
    // plus the hidden stamp of the session dismissed with x).
    ("stream_log", "off"),
    ("draw_packets", "off"),
    // V4.40 P0-3 preparing-fine judge: bind/descriptor spans,
    // counters only, diagnostic cost, declared exception: off
    // for playing, on alone for its measurement session (never
    // with diag_counters: rdtsc a bind would contaminate the
    // submit_split). No enforce exists.
    ("draw_times", "off"),
    ("show_last_session", "on"),
    ("last_session_dismissed", ""),
];

/// The keys a Reset puts back to their defaults: every choice of the pages (the game folder is
/// kept by the caller); the language of the launcher and the hidden keys are not touched.
pub const RESET_KEEPS: &[&str] = &[
    "ui_language",
    "game_dir",
    // The cache folder and the Advanced extra variables are the player's
    // own setup (the BIGBIG flags live in `extra`): a Reset of the pages'
    // choices must not silently throw them away.
    "cache_dir",
    "extra",
    "last_tab",
    "profile",
    "nv_heap",
    "nv_heap_crash",
    "saves_import",
    "crash_seen",
    "gpu_guard_left",
    "gpu_guard_crash",
    // The update check and the minidump opt-in are the player's standing
    // choices (the minidump one is armed in the registry): a Reset of the
    // pages must not silently re-arm or disarm either.
    "check_updates",
    "crash_minidump",
    "prompts_version",
    "cache_old_seen",
    "last_session_dismissed",
];

/// The keys a configuration profile (`crate::profiles`) carries: the
/// choices of the pages and `extra`, where the BIGBIG flags live. Every
/// other key is in [`PROFILE_NEVER`]; the test below holds every
/// [`DEFAULTS`] key in exactly one of the two, so a key added later
/// breaks the suite until it is classified instead of leaking into (or
/// silently missing from) every profile.
pub const PROFILE_KEYS: &[&str] = &[
    "console", "language", "skip_intro", "window_mode", "monitor", "resolution", "screen_size",
    "frame_rate", "vsync", "even_pacing", "hdr", "exposure", "upscaler", "fsr_version",
    "sharpening", "frame_generation", "fg_backend", "texture_detail", "anisotropy_16x",
    "amd_texture_distance", "stream_budget",
    "texture_upgrades", "crowd_density", "traffic_density", "input", "mouse_sens", "invert_y",
    "prompts", "ds_triggers", "sdl_pads", "first_person", "perf_panel", "audio_lock",
    "weather_fix", "rt_omm", "quality_ultra", "metrics", "pipeline_wait", "priority", "mmcss",
    "mods", "store_ultimate", "store_vice_city", "extra", "save_backup", "memory_check",
    "close_on_play", "drain_visible_extra", "diag_counters", "detile_joblist",
    "detile_joblist_group", "heap_kernel_shadow", "heap_kernel_emit", "ryzen_thin",
    "thin_priority_demand",
    "ryzen_ds", "ryzen_early", "cores_reserve1", "pipeline_inworld_1", "recording_6",
    "paging_heartbeat_stats", "kept_trim_outside", "hosted_retry", "dynamic_chunk",
    "async_compute", "remake_stats", "copy_flush_stats", "root_stats",
    "detile_joblist_small", "heap_k2_shadow", "pipeline_prebind_compute",
    "gpu_card_times", "shader_f16_native", "detile_joblist_lds", "heap_hold_move",
    "heap_resolve_no_clone", "heap_checksum_once", "wide_left_atomic",
    "card_compare_tree", "card_fetch_one_barrier", "card_state_hoist",
    "shader_opt_scan", "shader_licm_probe",
    "recording_order", "recording_boost", "lens_prepass_skip",
    "stream_pool_12g", "xma_simd", "hybrid_um_shadow",
    "barrier_batch", "slab_reuse", "async_log", "heap_compare_sample", "card_before_lazy", "send_early_out", "pipeline_inworld_4", "drain_carry",
    "fsr_fg_proxy", "recording_time_sample", "vram_governor_enforce", "denoiser_raw", "quality_shadows", "quality_rt", "quality_reflection",
    "rt_reduced", "rt_no_hits",
    "thin_empty_skip", "dispatch_clamp", "made_ready", "mips_visible_prio", "mips_expected_boost", "mips_take_unlocked", "reaper_batch",
    "pace_precise", "card_compare_merge_runs", "antiflash_count", "compiler_guard", "mip_bias", "zlib_store", "no_shader_replace",
    "texture_distance_high_mat", "ds_yield", "inflate_libdeflate", "ds_tex_prio", "landing_prio", "ds_priority", "dred_diag", "queue_why_stats", "cull_suspect_stats",
    "tex_time_to_visible", "heap_hold_vec_shadow", "queue_ram_stats", "fast_bcpack",
    "async_saves", "kept_mips", "pipeline_reuse_diag", "pipeline_cache_carry",
    "session_report", "route_index", "route_warm", "pressure_governor",
    "pass_submit_census", "detile_bytes", "submit_coalesce", "submit_ahead",
    "shader_census", "audio_decode", "ds_cache_gb",
    "heap_batch_resolve", "dropped_reason_stats", "join_wait_stats",
    "barrier_dedup_conditional", "route_lru_sampled", "tex_footprint_cache",
    "ds_store_reserve", "empty_list_stats", "fsr_barrier_stats", "tlas_reuse_stats",
    "heap_delta",
    "antilag2", "amd_neural", "amd_neural_fg", "amd_neural_preset", "amd_neural_runtime",
    "amd_neural_passes", "amd_neural_scale", "fsr_fg_pacing", "detail_lod", "detail_post",
    "gpu_crash_guard", "night_window_barrier", "kept_lru2", "vram_other_warn",
    "frame_warp", "frame_warp_with_fg", "frame_warp_edge",
    "frame_warp_smoothing", "frame_warp_pad_dps", "frame_warp_overscan",
    "frame_warp_strength", "frame_warp_max_deg", "frame_warp_fov",
    "amd_neural_dynamic_mfg", "amd_neural_mfg_target",
    "stream_log", "draw_packets", "draw_times", "show_last_session",
];

/// The keys a profile never carries: folders, the launcher's language,
/// hidden markers and a typed store id. Applying a profile must not move
/// the install, and a profile file is meant to be shareable.
pub const PROFILE_NEVER: &[&str] = &[
    "ui_language", "game_dir", "prompts_version", "cache_dir", "cache_old_seen", "store_owned",
    "reco_version", "driver_dismissed", "shaders_seen", "rebar_seen", "last_tab", "profile",
    "nv_heap", "nv_heap_crash", "saves_import", "crash_seen", "check_updates", "crash_minidump",
    "gpu_guard_left", "gpu_guard_crash", "last_session_dismissed",
];

/// Keys whose value is a choice of the pages, written lower-case by the
/// launcher: a hand-edited ini's `ON`/`Streamline`/`DLSS 2x` reads as the
/// choice it names. Not here: paths (`game_dir`, `cache_dir`), `extra`,
/// `store_owned`, `language`/`ui_language` (`pt-BR`) and `monitor` (a
/// device name), whose case is kept as written.
const CHOICE_KEYS: &[&str] = &[
    "console", "skip_intro", "window_mode", "resolution", "screen_size", "frame_rate", "vsync",
    "even_pacing", "hdr", "exposure", "upscaler", "fsr_version", "sharpening", "frame_generation",
    "fg_backend", "texture_detail", "anisotropy_16x", "amd_texture_distance", "stream_budget",
    "texture_upgrades", "crowd_density",
    "traffic_density", "input", "mouse_sens", "invert_y", "prompts", "ds_triggers", "sdl_pads",
    "first_person", "perf_panel", "audio_lock", "weather_fix", "rt_omm", "quality_ultra",
    "metrics", "pipeline_wait", "priority", "mmcss", "mods", "store_ultimate", "store_vice_city",
    "save_backup", "memory_check", "close_on_play", "last_tab", "nv_heap", "saves_import",
    "check_updates", "crash_minidump", "drain_visible_extra", "diag_counters",
    "detile_joblist", "detile_joblist_group", "heap_kernel_shadow", "heap_kernel_emit",
    "ryzen_thin",
    "thin_priority_demand", "ryzen_ds", "ryzen_early", "cores_reserve1",
    "pipeline_inworld_1", "recording_6", "paging_heartbeat_stats", "kept_trim_outside",
    "hosted_retry", "dynamic_chunk", "async_compute", "remake_stats", "copy_flush_stats",
    "root_stats", "detile_joblist_small", "heap_k2_shadow",
    "pipeline_prebind_compute", "gpu_card_times", "shader_f16_native",
    "detile_joblist_lds", "heap_hold_move", "heap_resolve_no_clone",
    "heap_checksum_once", "wide_left_atomic", "card_compare_tree",
    "card_fetch_one_barrier", "card_state_hoist", "shader_opt_scan",
    "shader_licm_probe", "recording_order", "recording_boost",
    "lens_prepass_skip", "stream_pool_12g", "xma_simd",
    "hybrid_um_shadow",
    "barrier_batch", "slab_reuse", "async_log", "heap_compare_sample", "card_before_lazy", "send_early_out", "pipeline_inworld_4", "drain_carry",
    "fsr_fg_proxy", "recording_time_sample", "vram_governor_enforce", "denoiser_raw", "quality_shadows", "quality_rt", "quality_reflection",
    "rt_reduced", "rt_no_hits",
    "thin_empty_skip", "dispatch_clamp", "made_ready", "mips_visible_prio", "mips_expected_boost", "mips_take_unlocked", "reaper_batch",
    "pace_precise", "card_compare_merge_runs", "antiflash_count", "compiler_guard", "mip_bias", "zlib_store", "no_shader_replace",
    "texture_distance_high_mat", "ds_yield", "inflate_libdeflate", "ds_tex_prio", "landing_prio", "ds_priority", "dred_diag", "queue_why_stats", "cull_suspect_stats",
    "tex_time_to_visible", "heap_hold_vec_shadow", "queue_ram_stats", "fast_bcpack",
    "async_saves", "kept_mips", "pipeline_reuse_diag", "pipeline_cache_carry",
    "session_report", "route_index", "route_warm", "pressure_governor",
    "pass_submit_census", "detile_bytes", "submit_coalesce", "submit_ahead",
    "shader_census", "audio_decode", "ds_cache_gb",
    "heap_batch_resolve", "dropped_reason_stats", "join_wait_stats",
    "barrier_dedup_conditional", "route_lru_sampled", "tex_footprint_cache",
    "ds_store_reserve", "empty_list_stats", "fsr_barrier_stats", "tlas_reuse_stats",
    "heap_delta",
    "antilag2", "amd_neural", "amd_neural_fg", "amd_neural_preset", "amd_neural_runtime",
    "amd_neural_passes", "amd_neural_scale", "fsr_fg_pacing", "detail_lod", "detail_post",
    "gpu_crash_guard", "night_window_barrier", "kept_lru2", "vram_other_warn",
    "frame_warp", "frame_warp_with_fg", "frame_warp_edge",
    "frame_warp_smoothing", "frame_warp_pad_dps", "frame_warp_overscan",
    "frame_warp_strength", "frame_warp_max_deg", "frame_warp_fov",
    "amd_neural_dynamic_mfg", "amd_neural_mfg_target",
    "stream_log", "draw_packets", "draw_times", "show_last_session",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    values: Vec<(&'static str, String)>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { values: DEFAULTS.iter().map(|&(k, v)| (k, v.to_owned())).collect() }
    }
}

impl Settings {
    pub fn get(&self, key: &str) -> &str {
        self.values.iter().find(|(k, _)| *k == key).map_or("", |(_, v)| v.as_str())
    }

    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        let changed = self.get(key) != value;
        if let Some(slot) = self.values.iter_mut().find(|(k, _)| *k == key) {
            slot.1 = value;
        }
        // The profile chip names the profile the choices on screen are.
        // Editing a choice a profile carries after applying one used to
        // leave the chip lit over a different configuration (the screen
        // said V320, the game ran something else): a real change to a
        // profile key clears the marker. Applying/saving a profile sets
        // the marker last, so those stay correct; writing the same value
        // (the pages do that every frame) clears nothing, and keys no
        // profile carries (navigation, folders, markers) never clear it.
        if changed && PROFILE_KEYS.contains(&key) && !self.get("profile").is_empty() {
            if let Some(slot) = self.values.iter_mut().find(|(k, _)| *k == "profile") {
                slot.1.clear();
            }
        }
    }

    /// A cheap fingerprint of every choice (FNV-1a over key=value):
    /// the Graphics page caches its settings.ini warnings under it,
    /// so a changed choice re-reads at once and an unchanged frame
    /// touches no disk (V4.34).
    pub fn fingerprint(&self) -> u64 {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for (key, value) in &self.values {
            for byte in key.bytes().chain([b'=']).chain(value.bytes()).chain([0]) {
                hash ^= u64::from(byte);
                hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
            }
        }
        hash
    }

    pub fn on(&self, key: &str) -> bool {
        self.get(key).trim().eq_ignore_ascii_case("on")
    }

    /// What changed since `other` (the choices as the launcher opened, for the
    /// session-changes list): key, before, after, in file order. Navigation and
    /// the hidden markers are not choices, so they never show as a change.
    pub fn diff(&self, other: &Settings) -> Vec<(&'static str, String, String)> {
        const SKIP: &[&str] = &[
            "last_tab", "prompts_version", "cache_old_seen", "reco_version",
            "driver_dismissed", "shaders_seen", "rebar_seen", "nv_heap_crash", "crash_seen",
        ];
        self.values
            .iter()
            .filter(|(k, v)| !SKIP.contains(k) && other.get(k) != v.as_str())
            .map(|(k, v)| (*k, other.get(k).to_owned(), v.clone()))
            .collect()
    }

    /// The defaults with every line of `text` that names a known key (`key = value`).
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        let mut prompts_version = None;
        // The profile marker is applied after every other line: a file
        // edited by hand may name it before the choices it stands for,
        // and `set` clearing it on a profile-key change must not eat a
        // marker that was only written early.
        let mut profile = None;
        for line in text.lines() {
            let line = line.trim_start_matches('\u{feff}');
            let Some((key, value)) = line.split_once('=') else { continue };
            // A hand-edited key's case (and a digit in it) is not a reason
            // to drop the line in silence: keys are lower-case as written.
            let key = key.trim().to_ascii_lowercase();
            if key.is_empty()
                || !key.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
            {
                continue;
            }
            let value = value.trim();
            if key == "prompts_version" {
                prompts_version = Some(value);
            }
            if key == "profile" {
                profile = Some(value.to_owned());
                continue;
            }
            if CHOICE_KEYS.contains(&key.as_str()) {
                s.set(&key, value.to_ascii_lowercase());
            } else {
                s.set(&key, value);
            }
        }
        if let Some(profile) = profile {
            s.set("profile", profile);
        }
        // Written before 1.7.4 (see [`PROMPTS_VERSION`]): `xbox`, the old default, becomes `auto`.
        if prompts_version != Some(PROMPTS_VERSION) {
            if s.get("prompts") == "xbox" {
                s.set("prompts", "auto");
            }
            s.set("prompts_version", PROMPTS_VERSION);
        }
        s
    }

    pub fn load(path: &Path) -> Settings {
        // UTF-16 too (an ini saved by Notepad): read as UTF-8 it failed
        // whole, every choice fell back to its default, and the next save
        // wrote those defaults over the player's choices.
        Settings::parse(&crate::options::read_text(path))
    }

    pub fn text(&self) -> String {
        let mut out = String::from("; Clancy launcher settings (written by the Clancy launcher)\r\n");
        for (k, v) in &self.values {
            out.push_str(k);
            out.push_str(" = ");
            out.push_str(v);
            out.push_str("\r\n");
        }
        out
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        // Written beside and renamed over: a crash or a power cut mid-write
        // leaves the old choices whole, never a truncated ini.
        // The pid in the temporary's name: two launchers open at once
        // must not write the same `.tmp` under each other.
        let mut tmp = path.as_os_str().to_owned();
        tmp.push(format!(".tmp-{}", std::process::id()));
        let tmp = std::path::PathBuf::from(tmp);
        {
            use std::io::Write;
            let mut f = std::fs::File::create(&tmp)?;
            f.write_all(self.text().as_bytes())?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, path)
    }

    /// The choices back to their defaults, but the game folder (`game_dir`) and what
    /// [`RESET_KEEPS`] names.
    pub fn reset(&mut self, game_dir: &str) {
        for (k, v) in DEFAULTS {
            if !RESET_KEEPS.contains(k) {
                self.set(k, *v);
            }
        }
        self.set("game_dir", game_dir);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_keys_are_read_unknown_ones_dropped_and_missing_ones_defaulted() {
        let s = Settings::parse("; comment\r\ngame_dir = D:\\Games\\x \r\nupscaler=dlss quality\nbogus = 1\nKEY = 2\n");
        assert_eq!(s.get("game_dir"), "D:\\Games\\x");
        assert_eq!(s.get("upscaler"), "dlss quality");
        assert_eq!(s.get("console"), "series-x");
        assert_eq!(s.get("bogus"), "");
        let back = Settings::parse(&s.text());
        assert_eq!(back, s);
    }

    #[test]
    fn a_hand_edited_ini_reads_its_keys_and_choices_in_any_case() {
        let s = Settings::parse(
            "FG_BACKEND = Streamline\r\nStore_Ultimate = ON\r\nFRAME_GENERATION = DLSS 2x\r\n\
             game_dir = D:\\Games\\X\r\nstore_owned = 9pn4llbr8rch\r\n",
        );
        assert_eq!(s.get("fg_backend"), "streamline");
        assert!(s.on("store_ultimate"));
        assert_eq!(s.get("frame_generation"), "dlss 2x");
        // Case that means something is kept: a path, a typed store ID.
        assert_eq!(s.get("game_dir"), "D:\\Games\\X");
        assert_eq!(s.get("store_owned"), "9pn4llbr8rch");
    }

    #[test]
    fn a_file_from_before_auto_icons_reads_xbox_as_auto_once() {
        // Before 1.7.4: `xbox` was the default and always written.
        let old = Settings::parse("prompts = xbox\r\n");
        assert_eq!(old.get("prompts"), "auto");
        assert_eq!(old.get("prompts_version"), PROMPTS_VERSION);
        // Another choice of then is kept.
        assert_eq!(Settings::parse("prompts = playstation\r\n").get("prompts"), "playstation");
        // Xbox chosen since: kept.
        let mut s = Settings::default();
        assert_eq!(s.get("prompts"), "auto");
        s.set("prompts", "xbox");
        assert_eq!(Settings::parse(&s.text()).get("prompts"), "xbox");
    }

    #[test]
    fn v434_prompts_version_persists_and_xbox_survives_restarts() {
        // Regression lock (V4.34 audit): `prompts_version` lives in
        // DEFAULTS as the PROMPTS_VERSION constant, so it is written
        // on every save and an Xbox choice is never re-read as the
        // pre-1.7.4 default. Parse -> save -> parse, twice.
        assert!(DEFAULTS.contains(&("prompts_version", PROMPTS_VERSION)));
        let mut s = Settings::parse("prompts = xbox\r\nprompts_version = 2\r\n");
        assert_eq!(s.get("prompts"), "xbox");
        for _ in 0..2 {
            let text = s.text();
            assert!(text.contains("prompts_version = 2\r\n"), "{text}");
            s = Settings::parse(&text);
            assert_eq!(s.get("prompts"), "xbox");
            assert_eq!(s.get("prompts_version"), "2");
        }
        // A pre-version file converts once, then the written version
        // keeps a later Xbox choice.
        let mut old = Settings::parse("prompts = xbox\r\n");
        assert_eq!(old.get("prompts"), "auto");
        old.set("prompts", "xbox");
        assert_eq!(Settings::parse(&old.text()).get("prompts"), "xbox");
        // Fingerprint: same choices, same value; one change differs.
        let a = Settings::default();
        let mut b = Settings::default();
        assert_eq!(a.fingerprint(), b.fingerprint());
        b.set("vsync", "on");
        assert_ne!(a.fingerprint(), b.fingerprint());
    }

    #[test]
    fn saving_replaces_the_file_and_leaves_no_temp() {
        let dir = std::env::temp_dir().join(format!("clancy-launcher-settings-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ini = dir.join("launcher.ini");
        let mut s = Settings::default();
        s.set("upscaler", "fsr quality");
        s.save(&ini).unwrap();
        s.set("upscaler", "dlss quality");
        s.save(&ini).unwrap();
        assert_eq!(Settings::load(&ini).get("upscaler"), "dlss quality");
        assert!(!dir.join("launcher.ini.tmp").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reset_keeps_the_folder_and_the_hidden_keys() {
        let mut s = Settings::default();
        s.set("upscaler", "game taa");
        s.set("crash_seen", "42");
        s.set("ui_language", "pt");
        // The player's own setup survives: cache folder and extra flags.
        s.set("cache_dir", "D:\\cache");
        s.set("extra", "CLANCY_FILLED_LEVELS=1;CLANCY_POOL_NATIVE=1");
        // Page tuning still resets (and the dialog now says so).
        s.set("stream_budget", "small");
        s.set("texture_upgrades", "off");
        s.reset("C:\\g");
        assert_eq!(s.get("upscaler"), "fsr native");
        assert_eq!(s.get("crash_seen"), "42");
        assert_eq!(s.get("ui_language"), "pt");
        assert_eq!(s.get("game_dir"), "C:\\g");
        assert_eq!(s.get("cache_dir"), "D:\\cache");
        assert_eq!(s.get("extra"), "CLANCY_FILLED_LEVELS=1;CLANCY_POOL_NATIVE=1");
        assert_eq!(s.get("stream_budget"), "default");
        assert_eq!(s.get("texture_upgrades"), "default");
    }

    #[test]
    fn diff_names_the_changed_choices_and_skips_navigation_and_markers() {
        let before = Settings::default();
        let mut now = before.clone();
        now.set("upscaler", "xess quality");
        now.set("last_tab", "tools");
        now.set("crash_seen", "1");
        assert_eq!(
            now.diff(&before),
            vec![("upscaler", "fsr native".to_owned(), "xess quality".to_owned())]
        );
        assert!(before.diff(&before).is_empty());
    }

    #[test]
    fn no_key_is_listed_twice_anywhere() {
        // V4.32: a duplicated neural block in DEFAULTS wrote
        // six keys twice into launcher.ini on every save.
        for (name, keys) in [
            ("PROFILE_KEYS", PROFILE_KEYS),
            ("PROFILE_NEVER", PROFILE_NEVER),
            ("CHOICE_KEYS", CHOICE_KEYS),
            ("RESET_KEEPS", RESET_KEEPS),
        ] {
            let mut seen = std::collections::HashSet::new();
            for key in keys {
                assert!(seen.insert(key), "{name} lists {key} twice");
            }
        }
        let mut seen = std::collections::HashSet::new();
        for (key, _) in DEFAULTS {
            assert!(seen.insert(key), "DEFAULTS lists {key} twice");
        }
        let text = Settings::default().text();
        for key in ["amd_neural_runtime", "amd_neural_passes", "amd_neural_scale", "fsr_fg_pacing", "detail_lod", "detail_post"] {
            assert_eq!(text.matches(&format!("{key} = ")).count(), 1, "{key} written once");
        }
    }

    #[test]
    fn every_key_is_classified_for_profiles() {
        for (key, _) in DEFAULTS {
            let in_profile = PROFILE_KEYS.contains(key);
            let never = PROFILE_NEVER.contains(key);
            assert!(in_profile ^ never, "{key} must be in exactly one of PROFILE_KEYS/PROFILE_NEVER");
        }
        assert!(PROFILE_KEYS.contains(&"extra"), "the BIGBIG flags live in extra");
        for key in ["game_dir", "cache_dir", "ui_language", "last_tab", "profile"] {
            assert!(PROFILE_NEVER.contains(&key), "{key} must never ride a profile");
        }
        // Reset keeps the marker key itself; the choices it puts back
        // clear the marker through `set` when they actually change.
        assert!(RESET_KEEPS.contains(&"profile"));
    }

    #[test]
    fn editing_a_profile_choice_clears_the_chip_and_nothing_else_does() {
        let mut s = Settings::default();
        s.set("profile", "V320");
        // The same value written again (the pages do it every frame).
        s.set("texture_detail", "full");
        assert_eq!(s.get("profile"), "V320");
        // Keys no profile carries never clear it.
        s.set("last_tab", "tools");
        s.set("game_dir", "D:\\Games");
        s.set("check_updates", "off");
        assert_eq!(s.get("profile"), "V320");
        // A real change to a carried choice: the chip no longer names
        // what is on screen, so it goes.
        s.set("texture_detail", "1 level down");
        assert_eq!(s.get("profile"), "");
        // Applying a profile sets the keys first and the marker last.
        s.set("texture_detail", "full");
        s.set("profile", "@preset:baseline");
        s.set("extra", "CLANCY_POOL_NATIVE=1");
        assert_eq!(s.get("profile"), "", "extra is a profile key too");
        // A hand-edited file naming the marker before its choices keeps
        // it, and the round trip preserves it.
        let parsed = Settings::parse("profile = V320\r\ntexture_detail = full\r\n");
        assert_eq!(parsed.get("profile"), "V320");
        assert_eq!(Settings::parse(&parsed.text()).get("profile"), "V320");
        // Reset putting choices back clears a stale marker too.
        let mut r = Settings::default();
        r.set("upscaler", "fsr quality");
        r.set("profile", "V320");
        r.reset("C:\\g");
        assert_eq!(r.get("profile"), "");
    }

    #[test]
    fn frame_warp_and_dynamic_mfg_defaults_are_the_contract() {
        let s = Settings::default();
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
            ("amd_neural_dynamic_mfg", "off"),
            ("amd_neural_mfg_target", "auto"),
        ] {
            assert_eq!(s.get(key), want, "{key}");
            assert!(PROFILE_KEYS.contains(&key), "{key} rides profiles");
            assert!(CHOICE_KEYS.contains(&key), "{key} is a page choice");
            assert!(!PROFILE_NEVER.contains(&key), "{key}");
        }
    }

    #[test]
    fn update_check_and_minidump_defaults_are_the_safe_ones() {
        let s = Settings::default();
        assert!(s.on("check_updates"), "checking on open, as before");
        assert!(!s.on("crash_minidump"), "minidump is opt-in");
        for key in ["check_updates", "crash_minidump"] {
            assert!(PROFILE_NEVER.contains(&key), "{key} must not ride a shared profile");
            assert!(RESET_KEEPS.contains(&key), "{key} survives a Reset");
        }
    }
}
