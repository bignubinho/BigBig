//! The warm manifest: for each title pipeline made in an earlier run of the
//! same build, the name of its blob on disk (`super::blobs::name`), so that a
//! start after the first passes over a pipeline made only for its blob
//! (`super::make`, `Pending::make`) without translating its shaders or
//! describing its host pipeline (`HostPipeline::new`) to learn that name.
//!
//! A blob's name is a hash of the host description, which follows from the
//! title pipeline's key only for one build of everything between them: the
//! sources between them (translator, its rules by hash, root signatures,
//! the host's description of the state), the translation's settings
//! ([`translation_settings`]), the
//! shader replacements, the driver, the static samplers' places
//! (`super::samplers`), the host's D3D12 runtime and the environment's
//! switches. The file holds a hash of all of them ([`Parts`]); a file of
//! another identity is not read, and the next save writes it anew. A name
//! with this run's own sampler places is never kept ([`note`]). A pipeline
//! passed over by the manifest still has its blob checked on disk
//! (`super::blobs::on_disk`), so a missing or deleted blob is made as before.
//!
//! The file, `warm-manifest-v1.bin` beside the blobs: [`MAGIC`], the
//! identity (32 bytes), then records of 32 bytes: the title pipeline's key
//! and its blob's name, 16 bytes each (both are 32 hex digits). A torn last
//! record is ignored; of two records of one key the later wins. It is written
//! whole, to a temporary name renamed over it, by whoever saves the list of
//! creations (`super::blobs::save_created`), when something changed.
//!
//! `CLANCY_WARM_MANIFEST` (read as `clancy_core::switch::word_in` reads a word):
//! unset, empty, `1`, `on`, `true` or `yes` on; `0`, `off`, `false` or `no`
//! off; `verify` makes each pipeline the manifest would pass over anyway and
//! warns of an entry whose name differs. Any other value warns and is on. Off
//! with the blobs off (`CLANCY_PIPELINE_BLOBS=0`) or kept in process.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

const FILE: &str = "warm-manifest-v1.bin";
const MAGIC: &[u8; 8] = b"VICMAN01";
/// The first of the identity's parts: a change of the format or of what a
/// name follows from changes it.
const VERSION: &[u8] = b"warm-manifest-v1";
const IDENTITY: usize = 32;
const HEADER: usize = MAGIC.len() + IDENTITY;
const RECORD: usize = 32;
/// [`load`]'s word for a manifest of another identity.
const STALE: &str = "another build's, replaced at the next save";

/// Variables of these names change nothing a blob's name follows from:
/// runtime knobs, scripted input (a path that a test harness gives each
/// run), logging and this switch itself.
const RUNTIME_ONLY: &[&str] = &[
    "CLANCY_PRELOAD",
    "CLANCY_KEEP_GRAPHICS_PIPELINES",
    "CLANCY_KEEP_DRAWN_PIPELINES",
    // Clancy 1.9.2 drawn list: how many drawn pipelines are kept resident,
    // never a pipeline's description.
    "CLANCY_DRAWN_CAP",
    "CLANCY_DRAWN_UNCAPPED_AUTO",
    "CLANCY_WARM_VRAM_CAP",
    // The D16 depth-bias scaling (pipeline/host.rs): the blob name carries
    // it (host_changes), the warm manifest does not.
    "CLANCY_D16_BIAS",
    // Feeding the title watchdog during a long card wait (host.rs):
    // runtime only, no pipeline.
    "CLANCY_CARD_WAIT_WATCHDOG",
    // V4.02: image distance and the RT hold change no pipeline
    // description; an A/B toggle keeps the warm manifest.
    "CLANCY_AMD_TEXTURE_DISTANCE",
    "CLANCY_RT_HOLD_FRAMES",
    "CLANCY_KEEP_WORLD_LOAD",
    "CLANCY_QUAD_PREWARM",
    "CLANCY_QUAD_VARIANT_WAIT",
    "CLANCY_PIPELINE_WAIT_MS",
    "CLANCY_PIPELINE_WAIT_REPEAT",
    "CLANCY_PIPELINE_HOLD_PRIORITY",
    // Whether a kept mesh pipeline is used once on its worker before
    // publishing (upstream 1.9.2 f3a455a053, opt-in here): when the
    // driver finishes it, never a pipeline's description.
    "CLANCY_MESH_WARM",
    "CLANCY_PIPELINE_BLOBS_MEMORY_MB",
    "CLANCY_WORKER_STACK_MB",
    "CLANCY_LOG",
    "CLANCY_LOG_ASYNC",
    "CLANCY_CARD_TIMES",
    "CLANCY_TRACY_FINE",
    "CLANCY_TRACY_WAIT",
    "CLANCY_INPUT_SCRIPT",
    "CLANCY_WARM_MANIFEST",
    // The title's recording-thread count (`apps/clancy` `subrender`): it does
    // not reach a pipeline's description, so a live A/B of it keeps the manifest.
    "CLANCY_SUBRENDER_WORKERS",
    // The order the recording threads take the title's render phases in, and
    // the priority of its two longest (`apps/clancy` `phase_order`): when a
    // phase is recorded, not how a pipeline is made.
    "CLANCY_SUBRENDER_ORDER",
    "CLANCY_SUBRENDER_BOOST",
    // Whether the XMA decoders' inverse transform runs with AVX2
    // (`clancy_formats`' `xma`): the same samples, no pipeline.
    "CLANCY_XMA_SIMD",
    // Whether a commit Windows refuses for its limit is asked again
    // (`clancy_hle` xmem): the title's memory, not how a pipeline is made.
    "CLANCY_COMMIT_RETRY",
    // Whether the streamed pool budget is raised on a big card
    // (`crate::pager`): which loads are admitted, not a pipeline.
    "CLANCY_STREAM_POOL_12G",
    // The input mapping and button prompts, and the mouse and driving knobs
    // with them: the play launchers set different values of the first four
    // (mnk/pad, keys/xbox/playstation) and of the last two between them, and
    // all of them are read in `clancy_hle`'s input module (`gameinput`) or in
    // the host's window - none reaches a pipeline's description or a
    // translation's settings. Leaving them in the identity threw the warm
    // manifest away every time a run switched between launchers (say
    // keyboard/mouse to a pad), and the whole description of the drawn
    // pipelines was then made again: a minute or more of worker time, on
    // every change of controller.
    "CLANCY_CONTROLS",
    "CLANCY_PROMPTS",
    "CLANCY_MOUSE_CAMERA",
    "CLANCY_KEYBOARD_DRIVING",
    "CLANCY_VEHICLE_AUTO_CENTER",
    // BIGBIG's submission/CPU switches: they change where and when lists run,
    // not a pipeline's host description, so an A/B keeps the manifest.
    "CLANCY_ASYNC_COMPUTE",
    "CLANCY_DEFER_LISTS",
    "CLANCY_THIN_DEMAND",
    "CLANCY_THIN_WAIT_STATS",
    "CLANCY_THIN_PRIORITY",
    "CLANCY_VIEW_LOG",
    // vodkafps-b: yields, burst counters and the sparse check change
    // where/when work runs or only count it, never a description.
    "CLANCY_THIN_STREAM_YIELD",
    "CLANCY_HEAP_BURST_STATS",
    "CLANCY_SPARSE_CHECK",
    // V2.24 thin knobs: who translates and in what hand-over size, never
    // a pipeline's description. The legacy `LARP_THIN_*` names never
    // entered the identity (only `CLANCY_`/`VKD3D_` are hashed); listed
    // so the whole family is named in one place.
    "CLANCY_THIN_THREADS",
    "CLANCY_THIN_CHUNK",
    "LARP_THIN_THREADS",
    "LARP_THIN_PRIORITY",
    "LARP_THIN_CORES",
    "LARP_THIN_EARLY_PRIORITY",
    "LARP_THIN_TRACE_MS",
    "LARP_THIN_LARGEST_FIRST",
    // V2.24: how many early-maker threads, and the per-thread texture_at
    // lookup cache (default on): where bytes wait / how a lookup is
    // answered, never a description, so an A/B keeps the manifest.
    "CLANCY_EARLY_THREADS",
    "CLANCY_EARLY_MOST",
    "CLANCY_TEXTURE_AT_CACHE",
    "CLANCY_JOINWAKE",
    "CLANCY_JOINWAKE_MS",
    "CLANCY_GEOMETRY_WHOLE",
    "CLANCY_HEAP_COALESCE",
    "CLANCY_SUBMIT_AHEAD",
    "CLANCY_HITCH",
    "CLANCY_CULL_FIRST",
    "CLANCY_CULL_FIRST_EXTRA",
    "CLANCY_QUEUE_WHY_STATS",
    "CLANCY_CULL_SUSPECT_STATS",
    // V4.29: the night window barrier orders a dispatch, it
    // changes no pipeline description.
    "CLANCY_NIGHT_WINDOW_BARRIER",
    // V4.21 three-front cells: counters, a shadow and
    // the cache carry change no pipeline description;
    // toggling one never cools the manifest.
    "CLANCY_TEX_TTV",
    "CLANCY_HEAP_HOLD_VEC_SHADOW",
    "CLANCY_QUEUE_RAM_STATS",
    "CLANCY_PIPELINE_REUSE_DIAG",
    "CLANCY_PIPELINE_CACHE_CARRY",
    // V4.22 own-technology cells: counters, a shadow plan,
    // a route index and honest switches change no pipeline
    // description; toggling one never cools the manifest.
    "CLANCY_SESSION_REPORT",
    "CLANCY_ROUTE_INDEX",
    "CLANCY_ROUTE_WARM",
    "CLANCY_PRESSURE_GOVERNOR",
    "CLANCY_PASS_SUBMIT_CENSUS",
    // V4.23 Mandy-audit counter: logging only, never a
    // pipeline description.
    "CLANCY_SHADER_CENSUS",
    // V4.24 downtown-CPU cells: a hold list and two
    // counters change no pipeline description.
    "CLANCY_HEAP_BATCH_RESOLVE",
    "CLANCY_DROPPED_REASON_STATS",
    "CLANCY_JOIN_WAIT_STATS",
    // V4.25 Jaxe-audit cells: recording/index/cache cuts
    // and counters change no pipeline description.
    "CLANCY_BARRIER_DEDUP_CONDITIONAL",
    "CLANCY_ROUTE_LRU_SAMPLED",
    "CLANCY_TEX_FOOTPRINT_CACHE",
    "CLANCY_DS_STORE_RESERVE",
    "CLANCY_EMPTY_LIST_STATS",
    "CLANCY_FSR_BARRIER_STATS",
    "CLANCY_TLAS_REUSE_STATS",
    "CLANCY_HEAP_DELTA",
    "CLANCY_DRAW_PACKETS",
    "CLANCY_POOL_ZEROS",
    // BIGBIG streaming/texture admission (the launcher's `extra`): they
    // change where bytes wait and which thread detiles them, never a
    // pipeline's host description, so toggling one for an A/B keeps the
    // warm manifest instead of paying a redescription on the first run.
    "CLANCY_FILLED_LEVELS",
    "CLANCY_EARLY_TEXTURES",
    "CLANCY_EARLY_AT_CREATION",
    "CLANCY_GPU_DETILE",
    "CLANCY_DETILE_WIDE",
    "CLANCY_DETILE_SMALL",
    "CLANCY_DETILE_BATCH_STATE",
    "CLANCY_DETILE_TILE8",
    "CLANCY_DETILE_JOBLIST",
    "CLANCY_DETILE_JOBLIST_GROUP",
    "CLANCY_DETILE_JOBLIST_SMALL",
    "CLANCY_DETILE_JOBLIST_LDS",
    "CLANCY_UPLOAD_ARENA_SHARED",
    "CLANCY_UPLOAD_ARENA_AHEAD",
    "CLANCY_UPLOAD_HEAP_RETAIN",
    // V3.3: the adaptive drain cap and the retained-heap idle TTL
    // change when bytes move and how long an empty heap waits,
    // never a pipeline description.
    "CLANCY_DRAIN_CAP_ADAPTIVE",
    "CLANCY_UPLOAD_HEAP_TTL_MS",
    "CLANCY_HEAP_GROW_ONE",
    "CLANCY_POOL_NATIVE",
    "CLANCY_MIPS_READ_POOL",
    "CLANCY_MIPS_PARTITION",
    "CLANCY_MIPS_DRAIN",
    // V3 Sprint 1: eviction policy, which thread detiles a small mip,
    // and a count-only copy-queue partition; never a description.
    "CLANCY_KEPT_LRU2",
    "CLANCY_KEPT_AUTO",
    "CLANCY_DETILE_BATCH_SMALL",
    "CLANCY_MIPS_COPY_QUEUE",
    "CLANCY_UPLOAD_LATENCY_STATS",
    "CLANCY_MIPS_SPEED_PREFETCH",
    "CLANCY_MIPS_VISIBLE_PRIO",
    "CLANCY_MIPS_EXPECTED_BOOST",
    "CLANCY_COPY_TRIM",
    "CLANCY_DS_AGE_BOOST_MS",
    // Threads, priority and queues: where and when work runs.
    "CLANCY_PIPELINE_HOLD",
    "CLANCY_PIPELINE_WORKERS",
    "CLANCY_IN_WORLD_PIPELINE_WORKERS",
    "CLANCY_PIPELINE_BACKGROUND_THREADS",
    "CLANCY_PIPELINES_ALL",
    "CLANCY_RECORD_PRIORITY",
    "CLANCY_MMCSS",
    "CLANCY_PRIORITY",
    // Clancy 1.9.2 title priority cap (clancy_hle placement): how high the
    // title's own threads may run, never a pipeline's description.
    "CLANCY_TITLE_PRIORITY_CAP",
    "CLANCY_CORES",
    "CLANCY_ECOQOS",
    "CLANCY_HELPER_PRIORITY",
    "CLANCY_XMA_WORKERS",
    "CLANCY_DSTORAGE_WORKERS",
    "CLANCY_WAIT_SPIN_US",
    "CLANCY_DYNAMIC_CHUNK",
    "CLANCY_DYNAMIC_RECLAIM",
    "CLANCY_DRAIN_HOL_FIX",
    "CLANCY_VRAM_GOVERNOR",
    // V3.8 fixtex: where texture bytes wait and in what order they
    // land; never a pipeline description.
    "CLANCY_DS_TEX_PRIO",
    "CLANCY_LANDING_PRIO",
    "CLANCY_DS_YIELD",
    "CLANCY_TEXEVENTS_PRIO",
    "CLANCY_HOSTED_RETRY",
    "CLANCY_DRAIN_CARRY",
    "CLANCY_DESCRIPTOR_STRIPES",
    "CLANCY_COPY_MEMO",
    "CLANCY_DEFER_CACHED_COMPUTE",
    "CLANCY_ONE_QUEUE",
    "CLANCY_EVEN_PACING",
    // Swap-chain presentation (V3 Sprint 4): buffer count, tearing and
    // the opt-in waitable swap chain change how presents queue, never a
    // pipeline's description, so an A/B of them keeps the manifest.
    // CLANCY_SWAP_BUFFERS/CLANCY_NO_TEARING were missing here, so
    // toggling either cooled it for nothing.
    "CLANCY_SWAP_BUFFERS",
    "CLANCY_NO_TEARING",
    "CLANCY_WAITABLE_SWAPCHAIN",
    "CLANCY_WAITABLE_LATENCY",
    // Launcher runtime/diagnostic knobs that never alter PSO descriptions:
    "CLANCY_D3D12_DRED",
    "CLANCY_ALLOCATOR",
    "CLANCY_FG_BACKEND",
    "CLANCY_UPSCALER_SCALE",
    // The launcher's title/post settings: resolution, texture detail,
    // HDR output, the upscaler and frame generation change what the
    // title asks for (a different ask is a different title pipeline
    // key) and how finished frames are presented or generated, never
    // how a given title pipeline is described on the host. In the
    // identity, changing FSR mode, resolution or texture detail in
    // the launcher cooled the whole warm manifest (~88k pipelines
    // redescribed) for nothing. Not CLANCY_NO_MODS (a mod DLL can
    // replace shaders in process), CLANCY_SHADER_REPLACE (the
    // replacements are a description input, hashed in `Parts`),
    // CLANCY_GAME_DIR (the title itself) or CLANCY_RT_OMM (it sets a
    // ray-tracing pipeline flag, `translation_settings`): those stay.
    "CLANCY_RESOLUTION",
    "CLANCY_TEXTURE_DETAIL",
    "CLANCY_HDR",
    "CLANCY_HDR_PAPER_WHITE",
    "CLANCY_HDR_MAX_NITS",
    "CLANCY_UPSCALER",
    "CLANCY_FRAME_GENERATION",
    "CLANCY_FRAME_GENERATOR",
    // The perf_flags optimizations (default-on and opt-in alike): upload,
    // copy, mirror, list and residency paths, not descriptions. Not
    // CLANCY_SECONDARY_BIAS or CLANCY_ANISOTROPY: they sum into a sampler
    // descriptor / raise a static sampler's level in a root signature,
    // so they stay in the identity (and a changed blob's name takes the
    // anisotropy tag, `super::samplers::places`). CLANCY_MIP_BIAS is the
    // exception that proves the line: it only offsets the dynamic sampler
    // descriptors the title makes at runtime (`descriptor::host`), never a
    // static sampler in a root signature, so no blob's name follows from
    // it and an A/B toggle keeps the warm manifest.
    "CLANCY_MIP_BIAS",
    "CLANCY_FAST_HEAP_TABLES",
    "CLANCY_OPT_COPY_BATCH",
    // Clancy 1.9.2 copy-queue barrier (host.rs): how copy runs are ordered
    // on the copy queue, never a pipeline's description.
    "CLANCY_COPY_ENHANCED_BARRIER",
    "CLANCY_OPT_VIEW_MIRROR",
    "CLANCY_OPT_LIST_REUSE",
    "CLANCY_OPT_RELEASE_HELD",
    "CLANCY_OPT_FENCE_WAIT",
    "CLANCY_OPT_SKIP_UNTOUCHED_LISTS",
    "CLANCY_OPT_MADE_READY",
    "CLANCY_OPT_SUBMIT_COALESCE",
    "CLANCY_FED_MAPPED",
    "CLANCY_FED_GPU_UPLOAD",
    "CLANCY_BUFOBJ_MAPPED",
    "CLANCY_PACK_COPIES",
    "CLANCY_SPARE_TRIM",
    // Clancy 1.8.6 parity (fdd6c9d/a0f12ef): how many parts an indirect
    // dispatch runs in, never a pipeline's description.
    "CLANCY_INDIRECT_PARTS",
    // Clancy 1.8.6 parity (270aaa6): where owned host copies are placed,
    // never a pipeline's description.
    "CLANCY_COPY_SLAB",
    "CLANCY_RESIDENCY_PRIORITY",
    "CLANCY_STREAM_LOAN",
    // Clancy 1.9.2 pager yield: scheduling of a refused hand-out, never a
    // pipeline's description.
    "CLANCY_PAGER_YIELD",
    "CLANCY_STREAM_LOAN_PAST_ROOM",
    // Memory sizes: heap and pool budgets, not descriptions.
    "CLANCY_HEAP_MB",
    "CLANCY_TEXHEAP_MB",
    "CLANCY_TEXHEAP_SIZED",
    "CLANCY_TILE_HEAPS",
    "CLANCY_KEPT_MIPS_MB",
    "CLANCY_SHADER_SAVE",
    "CLANCY_HOST_RAM_FLOOR_MB",
    "CLANCY_ALIAS_SHARE",
    "CLANCY_ALIAS_SHARE_MIN",
    "CLANCY_ALIAS_REUSE",
    "CLANCY_ALIAS_INIT",
    "CLANCY_ALIAS_WHOLE",
    "CLANCY_ALIAS_OWN",
    // Measurement and logging (CLANCY_METRICS carries a timestamped path
    // from the launcher, so in the identity it changed every start), and
    // the two knobs reserved for the preparing instrumentation/drain cap.
    "CLANCY_METRICS",
    "CLANCY_SUBMIT_TIMES",
    "CLANCY_DRAW_TIMES",
    "CLANCY_RECORD_STATS",
    "CLANCY_PERF_OVERLAY",
    "CLANCY_GPU_TIMING",
    "CLANCY_SESSION_WATCH",
    "CLANCY_PREP_TIMES",
    "CLANCY_DRAIN_CAP_MB",
    "CLANCY_DRAIN_PRIO",
    "CLANCY_DRAIN_BUDGET_MS",
    "CLANCY_DETILE_STATS",
    "CLANCY_HEAP_PROBE",
    "CLANCY_HEAP_KERNEL",
    "CLANCY_HEAP_KERNEL_EMIT",
    "CLANCY_HEAP_K2_SHADOW",
    "CLANCY_HEAP_HOLD_MOVE",
    "CLANCY_CARD_PASSES_LOG",
    "CLANCY_HYBRID_UM_SHADOW",
    "CLANCY_HYBRID_UM_SHADOW_EVERY",
    "CLANCY_HEAP_RESOLVE_NO_CLONE",
    "CLANCY_HEAP_CHECKSUM_ONCE",
    "CLANCY_WIDE_LEFT_ATOMIC",
    "CLANCY_CARD_COMPARE_TREE",
    "CLANCY_CARD_FETCH_ONE_BARRIER",
    "CLANCY_CARD_STATE_HOIST",
    "CLANCY_HEAP_KERNEL_COUNTERS",
    // How the storage workers inflate zlib (clancy_hle dstorage): the
    // same bytes either way, never a pipeline description.
    "CLANCY_INFLATE",
    // The minute line's streaming figures: logging only.
    "CLANCY_STREAM_LOG",
    "CLANCY_TEX_AGE",
    // gptuse F2-F5 + dump probe + PIX markers: instrumentation, the
    // drain chunk A/B knob and marker forwarding; none reaches a
    // pipeline's description (CLANCY_PIX itself stays out: capturing
    // keeps compiled pipelines apart).
    "CLANCY_MIP_GAP",
    "CLANCY_MIP_GAP_TOP",
    "CLANCY_BYTES_FLIGHT",
    "CLANCY_DRAIN_STATS",
    // vodkafps frente A counters: logging only.
    "CLANCY_VODKA_STATS",
    // impl322-motor V3.22 cells: residence/trim/defer and counters,
    // never a pipeline description.
    "CLANCY_VRAM_SAVING",
    "CLANCY_VRAM_SAVING_TARGET_PCT",
    "CLANCY_PIPELINE_DEFER",
    "CLANCY_HEAP_TRIM_EMPTY",
    "CLANCY_QUAD_MASK_STATS",
    "CLANCY_INDIRECT_STATS",
    "CLANCY_DESCRIPTOR_CENSUS",
    // Bogdy/LARP audit counters: logging only.
    "CLANCY_BOGDY_AUDIT_STATS",
    // V4.07 diagnostic counters: logging only.
    "CLANCY_DXGI_BUDGET_LOG",
    "CLANCY_FLAG_DUMP",
    // V4.08 paging/kept cells: residence/wait, no pipeline.
    "CLANCY_PAGING_HEARTBEAT",
    "CLANCY_KEPT_TRIM_OUTSIDE",
    // V4.09 shadow counters: logging only.
    "CLANCY_REMAKE_STATS",
    "CLANCY_COPY_FLUSH_STATS",
    "CLANCY_ROOT_STATS",
    "CLANCY_DIRECT_SLAB",
    "CLANCY_SENDPREP_SPLIT",
    "CLANCY_PIPELINE_PREBIND",
    "CLANCY_VRAM_GUARD",
    "CLANCY_SHADER_COMPILE_STATS",
    "CLANCY_MIPS_BUDGET_CHUNK_GROUPS",
    "CLANCY_DUMP_PROBE",
    "CLANCY_PIX_MARKERS",
    "CLANCY_DRAIN_DEADLINE",
    "CLANCY_MIPS_TAKE_UNLOCKED",
    "CLANCY_DRAIN_CAP_ADAPTIVE_HYST",
    "CLANCY_DRAIN_VISIBLE_EXTRA_MB",
    "CLANCY_DETILE_CACHE",
    "CLANCY_BLOB_FSYNC",
    // Population density (title getters, no pipeline) and the zlib
    // decoded-result store (where bytes wait, not a description).
    "CLANCY_CROWD_DENSITY",
    "CLANCY_TRAFFIC_DENSITY",
    "CLANCY_ZLIB_STORE",
    // V2.20: where streamed bytes are decoded and whether DirectStorage
    // counters run, never a pipeline's host description.
    "CLANCY_FAST_BCPACK",
    "CLANCY_DSTORAGE_PRIORITY",
    "CLANCY_DSTORAGE_LANDED_WORKERS",
    "CLANCY_DS_STATS",
    // V2.21: DirectStorage staging/store sizes and the two equality
    // checks change where bytes wait and whether they are compared,
    // never a pipeline's host description; in the identity, toggling
    // one for an A/B threw the warm manifest away.
    "CLANCY_DSTORAGE_CACHE_CHECK",
    "CLANCY_DSTORAGE_STAGING_MB",
    "CLANCY_DSTORAGE_SIDE_BY_SIDE",
    "CLANCY_DSTORAGE_FILE_READS",
    "CLANCY_DSTORAGE_CACHE_GB",
    "CLANCY_KEPT_CHECK",
    // Launcher runtime knobs (Neon audit H6): pacing, input, post and
    // store answers reach no pipeline description, so changing mouse
    // sensitivity, FPS cap or exposure must not throw the warm manifest
    // of ~83k pipelines away.
    "CLANCY_FRAME_RATE",
    "CLANCY_MOUSE_SENS",
    "CLANCY_EXPOSURE",
    "CLANCY_SHARPENING",
    "CLANCY_WEATHER_FIX",
    "CLANCY_OWNED",
    "CLANCY_ANTILAG2",
    "CLANCY_AUDIO_LOCK",
    "CLANCY_AUDIO_PROBE",
    // Whether the title's game saves are written on a thread of ours
    // (`clancy_hle`'s `xgamesave`, upstream 1.9.2 bc439701f8, opt-in
    // here): no pipeline.
    "CLANCY_ASYNC_SAVES",
    "CLANCY_RESIDENCY_PROBE",
    "CLANCY_TEXHEAP_PROBE",
    "CLANCY_FIRST_PERSON",
    "CLANCY_SKIP_INTRO",
    "CLANCY_DLSS_PRESET",
    "CLANCY_VSYNC",
    "CLANCY_TRAINER",
    // Window, monitor, frame generation, the upscaler's version, language,
    // input and capture: the launcher sets them and none reaches a
    // pipeline's description, so changing one must not cool the manifest.
    "CLANCY_DISPLAY_MODE",
    "CLANCY_DISPLAY_SIZE",
    "CLANCY_MONITOR",
    "CLANCY_XESS_FG",
    "CLANCY_FSR_VERSION",
    "CLANCY_LANGUAGE",
    "CLANCY_DS_TRIGGERS",
    "CLANCY_MOUSE_INVERT_Y",
    "CLANCY_CAPTURE_FRAMES",
    "CLANCY_PHOTOS",
    "CLANCY_OPTION_SCRIPT",
    "CLANCY_SLFG_CAMERA",
    "CLANCY_HEAP_AHEAD",
    "CLANCY_DRIVER_CACHE_TRIM",
    "CLANCY_DEFER_WORKERS",
    "CLANCY_FSR_FG_HOLD_FRAMES",
    "CLANCY_PIECES_COPY_ORDER",
    "CLANCY_RT_COUNTS",
    "CLANCY_RT_NO_UPDATE",
    "CLANCY_RT_FAST_BUILD",
    "CLANCY_GUARD_RT_DISPATCH",
    "CLANCY_PLACE_AT_RESET",
    "CLANCY_COMMIT_GROWTH",
    "CLANCY_BUFOBJ_WRITE_EARLY",
    "CLANCY_RT_GATHER_BARRIER",
    "CLANCY_SHADOW_WAIT",
    "CLANCY_ALLOCATOR_RESETS",
    "CLANCY_FSR_MASKS",
    "CLANCY_TEST_REMOVE_DEVICE",
    "CLANCY_ASYNC_LOG",
    "CLANCY_SLAB_REUSE",
    "CLANCY_SMALL_HEAPS",
    "CLANCY_BARRIER_BATCH",
    // V4.16 big pack: when work runs / how it is counted,
    // never a pipeline description.
    "CLANCY_HEAP_COMPARE_EVERY",
    "CLANCY_CARD_BEFORE_LAZY",
    "CLANCY_SEND_EARLY_OUT",
    "CLANCY_SUBRENDER_TIME_SAMPLE",
    "CLANCY_FSR_FG_PROXY",
    // V4.18 ranking pack: when work runs / how it is
    // counted, never a pipeline description. Not
    // CLANCY_SHADER_REPLACE (a description input) -- the
    // no-replace diagnostic retranslates on purpose.
    "CLANCY_THIN_EMPTY_SKIP",
    "CLANCY_DISPATCH_CLAMP",
    "CLANCY_PACE_PRECISE",
    "CLANCY_CARD_COMPARE_MERGE_RUNS",
    "CLANCY_REAPER_BATCH",
    "CLANCY_KEEP_SHOWN_STATS",
    "CLANCY_COMPILER_GUARD",
];
/// Nor do those with these prefixes.
const RUNTIME_ONLY_PREFIXES: [&str; 2] = ["CLANCY_PRELOAD_", "CLANCY_LOG_"];
/// Nor do these folders and files, which say where clancy keeps or finds
/// things outside the title's pipelines: its data, the blobs' folder (which
/// is in the identity as the folder itself), captures, the input script,
/// controls, and the upscaler, frame generation and pad libraries. Moving
/// one, or only quoting it differently, changed the hash and kept no
/// manifest before (the paths themselves are still read by their own code,
/// with its own rules). Not
/// `CLANCY_SHADER_REPLACE`, whose replacements a description is made from, nor
/// `CLANCY_GAME_DIR`, the title itself.
const PLACES: [&str; 12] = [
    "CLANCY_DATA_DIR",
    "CLANCY_CACHE_DIR",
    "CLANCY_CAPTURE",
    "CLANCY_INPUT_SCRIPT",
    "CLANCY_CONTROLS_INI",
    "CLANCY_DLSS_PATH",
    "CLANCY_FSR_PATH",
    "CLANCY_DITTOSR_PATH",
    "CLANCY_STREAMLINE_DIR",
    "CLANCY_SDL_PATH",
    "CLANCY_MFG_UNLOCKER_DLL",
    "CLANCY_XESS_PATH",
];

/// `CLANCY_WARM_MANIFEST`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Off,
    On,
    Verify,
}

/// The words `CLANCY_WARM_MANIFEST` takes.
const WORDS: [&str; 9] = ["0", "off", "false", "no", "1", "on", "true", "yes", "verify"];

/// `CLANCY_WARM_MANIFEST`'s mode: on unless an off word or `verify`; a value
/// that is none of [`WORDS`] warns (`clancy_core::switch::word_in`) and is on.
fn parse_mode(value: Option<&OsStr>) -> Mode {
    match clancy_core::switch::word_in("CLANCY_WARM_MANIFEST", value, &WORDS) {
        Some("0" | "off" | "false" | "no") => Mode::Off,
        Some("verify") => Mode::Verify,
        _ => Mode::On,
    }
}

/// What `Pending::make` does with a pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Warm {
    /// Describes and makes it as without a manifest (`blobs::unless_on_disk`).
    Normal,
    /// Passes it over: its blob is on disk under the name the manifest has.
    Skip,
    /// Describes it as without a manifest and checks the name against it.
    Verify,
}

/// What `Pending::make` does with a pipeline made only for its blob
/// (`warming`), given whether the manifest has a name for it (`listed`) and
/// whether a blob of that name is on disk.
pub(crate) fn warm_decision(mode: Mode, warming: bool, listed: bool, on_disk: bool) -> Warm {
    if !warming || !listed || !on_disk {
        return Warm::Normal;
    }
    match mode {
        Mode::Off => Warm::Normal,
        Mode::On => Warm::Skip,
        Mode::Verify => Warm::Verify,
    }
}

/// Pipelines passed over by the manifest, and entries `verify` found wrong.
pub(crate) static SKIPPED: AtomicU64 = AtomicU64::new(0);
pub(crate) static MISMATCHED: AtomicU64 = AtomicU64::new(0);

type Entries = HashMap<[u8; 16], [u8; 16]>;

struct Loaded {
    mode: Mode,
    path: PathBuf,
    identity: [u8; IDENTITY],
    state: Mutex<State>,
    /// V4.21: the blobs folder and this run's sidecar text
    /// (part hashes, env name->value-hash; never values).
    dir: PathBuf,
    sidecar: String,
}

struct State {
    entries: Entries,
    /// Changed since the file was read or written.
    dirty: bool,
}

static MANIFEST: OnceLock<Loaded> = OnceLock::new();
/// V4.21: why the manifest loaded or not, exact
/// (`reason=` in the log and `pipeline reuse v1`).
static REASON: OnceLock<String> = OnceLock::new();
static CARRIED: AtomicU64 = AtomicU64::new(0);
static ENTRIES_LOADED: AtomicU64 = AtomicU64::new(0);
/// The previous driver folder a proven carry may import
/// blobs from (`CLANCY_PIPELINE_CACHE_CARRY`, off on
/// Diego's install until its device gate). Set only when
/// the sidecar diff proves description/translation did
/// not change; the driver still validates every blob.
static CARRY_DIR: OnceLock<Option<PathBuf>> = OnceLock::new();

pub(crate) fn reason() -> &'static str {
    REASON.get().map_or("not_loaded", String::as_str)
}

/// Short reason for the overlay hint.
pub(crate) fn reason_short() -> &'static str {
    let r = reason();
    if r.starts_with("absent_new_driver_dir") {
        "new driver folder"
    } else if r.starts_with("stale") {
        "settings changed"
    } else if r == "loaded" {
        "cache"
    } else {
        ""
    }
}

pub(crate) fn carried() -> u64 {
    CARRIED.load(Ordering::Relaxed)
}

pub(crate) fn entries_loaded() -> u64 {
    ENTRIES_LOADED.load(Ordering::Relaxed)
}

pub(crate) fn carry_dir() -> Option<PathBuf> {
    CARRY_DIR.get().cloned().flatten()
}

fn diag_on() -> bool {
    crate::perf_flags::pipeline_reuse_diag()
}

fn carry_on() -> bool {
    crate::perf_flags::pipeline_cache_carry()
}
/// One save at a time, in the order their contents were taken.
static FLUSHING: Mutex<()> = Mutex::new(());

fn state(loaded: &Loaded) -> std::sync::MutexGuard<'_, State> {
    loaded.state.lock().unwrap_or_else(|e| e.into_inner())
}

/// Reads the manifest of this build, if it is on (`make::listed`, before
/// the listed pipelines are queued; until then every pipeline is made as
/// without one). Hashes the translator's and description's sources
/// ([`translator_identity`]), on the calling thread.
pub(crate) fn load() {
    if MANIFEST.get().is_some() {
        return;
    }
    let mode = parse_mode(std::env::var_os("CLANCY_WARM_MANIFEST").as_deref());
    if mode == Mode::Off {
        tracing::info!("pipeline warm manifest: off (CLANCY_WARM_MANIFEST)");
        return;
    }
    let Some(dir) = super::blobs::entries_dir() else {
        // V4.21: the reason is always said (a cold start with
        // no line was the 16:32 rebuild's blind spot).
        let _ = REASON.set("blobs_off".to_owned());
        tracing::info!("pipeline warm manifest: off, reason=blobs_off, the pipelines' blobs are not kept on disk");
        return;
    };
    let dir = dir.to_path_buf();
    let began = std::time::Instant::now();
    let parts = parts_now(&dir);
    let identity = parts.identity();
    let sidecar = sidecar_encode(&parts, &dir);
    let path = dir.join(FILE);
    let raw = std::fs::read(&path);
    let (mut entries, found) = match &raw {
        Ok(bytes) => match decode(bytes, &identity) {
            Some(entries) => (entries, "this build's"),
            None => (Entries::new(), STALE),
        },
        Err(e) if e.kind() == io::ErrorKind::NotFound => (Entries::new(), "none"),
        Err(e) => {
            tracing::warn!(error = %e, path = %path.display(), "pipeline warm manifest: not read, written anew");
            (Entries::new(), "unreadable")
        }
    };
    // V4.21: name the exact reason, and -- only with the carry
    // cell on and a sidecar diff proving nothing but the
    // folder/modules changed -- import the previous entries
    // as candidates. A candidate only ever skips warming
    // when its blob is on disk; a draw redescribes, recalculates
    // the name and the driver validates the blob, so a wrong
    // candidate costs a hitch and a correction, never a wrong
    // picture. Shader/blob identity is never relaxed.
    let mut reason_text = "loaded".to_owned();
    let mut dirty = false;
    if entries.is_empty() && found != "this build's" {
        let previous = previous_dir(&dir);
        let (sidecar_dir, source) = if found == STALE {
            (Some(dir.clone()), raw.as_ref().ok().and_then(|b| decode_any(b)))
        } else if found == "none" {
            match &previous {
                Some(prev) => (
                    Some(prev.clone()),
                    std::fs::read(prev.join(FILE)).ok().and_then(|b| decode_any(&b)),
                ),
                None => (None, None),
            }
        } else {
            (None, None)
        };
        let diff = sidecar_dir.as_ref().and_then(|d| {
            std::fs::read_to_string(d.join(SIDECAR))
                .ok()
                .and_then(|text| sidecar_decode(&text))
                .map(|old| diff_parts(&old, &parts))
        });
        reason_text = match (found, &previous, &diff) {
            (STALE, _, Some(diff)) => format!("stale_parts={}", diff.join(",")),
            (STALE, _, None) => "stale_no_sidecar".to_owned(),
            ("none", Some(prev), Some(diff)) => format!(
                "absent_new_driver_dir previous={} stale_parts={}",
                prev.file_name().map_or_default(|n| n.to_string_lossy().into_owned()),
                diff.join(",")
            ),
            ("none", Some(prev), None) => format!(
                "absent_new_driver_dir previous={} no_sidecar",
                prev.file_name().map_or_default(|n| n.to_string_lossy().into_owned())
            ),
            ("none", None, _) => "absent".to_owned(),
            (other, _, _) => other.to_owned(),
        };
        if carry_on() {
            match (&diff, source) {
                (Some(diff), Some(source)) if carry_allowed(diff) && !source.is_empty() => {
                    CARRIED.store(source.len() as u64, Ordering::Relaxed);
                    entries = source;
                    dirty = true;
                    if found == "none" {
                        let _ = CARRY_DIR.set(previous.clone());
                    }
                    reason_text = format!("{reason_text} carried={}", entries.len());
                }
                _ => {
                    reason_text = format!("{reason_text} carry_refused");
                }
            }
        }
    }
    let _ = REASON.set(reason_text.clone());
    let count = entries.len();
    ENTRIES_LOADED.store(count as u64, Ordering::Relaxed);
    let loaded = Loaded {
        mode,
        path: path.clone(),
        identity,
        state: Mutex::new(State { entries, dirty }),
        dir: dir.clone(),
        sidecar: sidecar.clone(),
    };
    if MANIFEST.set(loaded).is_err() {
        return;
    }
    // The sidecar + last-identity index, only with the diag
    // or carry cell on: without them behaviour is today's
    // (plus the reason line). Written at load, not only at a
    // dirty flush, or a warm start would never leave one.
    if diag_on() || carry_on() {
        write_sidecar(&dir, &sidecar);
    }
    let ms = began.elapsed().as_millis() as u64;
    if count > 0 {
        tracing::info!(entries = count, ?mode, ms, reason = %reason(), "pipeline warm manifest: loaded, pipelines with a blob on disk are passed over undescribed");
    } else if found == STALE {
        // Every pipeline is then described again (a minute or more): say
        // so where a release build's log shows it.
        tracing::info!(
            ?mode,
            ms,
            reason = %reason(),
            "pipeline warm manifest: made under another build, driver or another setting a pipeline depends on; not used, written anew"
        );
    } else {
        // V4.19: info, not debug: a cold start with no
        // manifest is exactly the session whose log must
        // say so (the 16:32 cold rebuild had no line).
        tracing::info!(file = found, ?mode, ms, path = %path.display(), reason = %reason(), "pipeline warm manifest: no entries, written anew");
    }
}

/// The mode of a loaded manifest; [`Mode::Off`] without one.
pub(crate) fn mode() -> Mode {
    MANIFEST.get().map_or(Mode::Off, |loaded| loaded.mode)
}

/// The blob's name the manifest has for the title pipeline with `key`.
pub(crate) fn expected(key: &str) -> Option<String> {
    let loaded = MANIFEST.get()?;
    let key = hex16(key)?;
    let name = *state(loaded).entries.get(&key)?;
    Some(to_hex(&name))
}

/// The title pipeline with `key` was made, loaded or passed over under the
/// blob's name `name` (`blobs::take_last_name`). A key or name that is not
/// 32 lower-case hex digits is not kept. A name that holds this run's own
/// static sampler places (`run_own`, `super::samplers::take_run_own`) is not
/// kept either, and drops the key's entry: a later run never reads that blob,
/// and would pass the pipeline over for an older one of another name.
pub(crate) fn note(key: &str, name: Option<String>, run_own: bool) {
    let Some(loaded) = MANIFEST.get() else { return };
    let mut state = state(loaded);
    if described_into(&mut state.entries, key, name.as_deref(), run_own) {
        state.dirty = true;
    }
}

/// [`note`] in `entries`; whether that changed them.
fn described_into(entries: &mut Entries, key: &str, name: Option<&str>, run_own: bool) -> bool {
    if run_own {
        return hex16(key).is_some_and(|key| entries.remove(&key).is_some());
    }
    name.is_some_and(|name| note_into(entries, key, name))
}

/// Puts `key`'s `name` in `entries`; whether that changed them.
fn note_into(entries: &mut Entries, key: &str, name: &str) -> bool {
    let (Some(key), Some(name)) = (hex16(key), hex16(name)) else { return false };
    entries.insert(key, name) != Some(name)
}

/// Drops the entry of the title pipeline with `key`.
pub(crate) fn forget(key: &str) {
    let (Some(loaded), Some(key)) = (MANIFEST.get(), hex16(key)) else { return };
    let mut state = state(loaded);
    if state.entries.remove(&key).is_some() {
        state.dirty = true;
    }
}

/// `verify`: whether the name the pipeline with `key` was described under
/// (`actual`) is the one the manifest has; a mismatch is counted and said.
pub(crate) fn verified(key: &str, expected: &str, actual: Option<&str>) -> bool {
    if actual == Some(expected) {
        return true;
    }
    let n = MISMATCHED.fetch_add(1, Ordering::Relaxed);
    if n < 16 {
        tracing::warn!(
            pipeline = key,
            expected,
            actual = actual.unwrap_or("none"),
            "pipeline warm manifest: an entry names another blob than the pipeline's (CLANCY_WARM_MANIFEST=verify), it is replaced"
        );
    }
    false
}

/// Writes the manifest if it changed (`blobs::save_created`): the number of
/// entries written, `None` without a manifest or a change. A failed write
/// is tried again at the next save.
pub(crate) fn flush() -> Option<io::Result<usize>> {
    let loaded = MANIFEST.get()?;
    let _one = FLUSHING.lock().unwrap_or_else(|e| e.into_inner());
    let entries: Vec<([u8; 16], [u8; 16])> = {
        let mut state = state(loaded);
        if !state.dirty {
            return None;
        }
        state.dirty = false;
        state.entries.iter().map(|(k, v)| (*k, *v)).collect()
    };
    if diag_on() || carry_on() {
        write_sidecar(&loaded.dir, &loaded.sidecar);
    }
    let count = entries.len();
    let bytes = encode(&loaded.identity, entries);
    match write_whole(&loaded.path, &bytes) {
        Ok(()) => {
            tracing::debug!(
                entries = count,
                skipped = SKIPPED.load(Ordering::Relaxed),
                mismatched = MISMATCHED.load(Ordering::Relaxed),
                "pipeline warm manifest: written"
            );
            Some(Ok(count))
        }
        Err(e) => {
            state(loaded).dirty = true;
            Some(Err(e))
        }
    }
}

/// The file's entries, if it is a manifest of `identity`.
fn decode(bytes: &[u8], identity: &[u8; IDENTITY]) -> Option<Entries> {
    if bytes.len() < HEADER || &bytes[..MAGIC.len()] != MAGIC || bytes[MAGIC.len()..HEADER] != identity[..] {
        return None;
    }
    let mut entries = Entries::new();
    // `chunks_exact` leaves a torn last record out.
    for record in bytes[HEADER..].chunks_exact(RECORD) {
        let (key, name) = record.split_at(16);
        if let (Ok(key), Ok(name)) = (key.try_into(), name.try_into()) {
            entries.insert(key, name);
        }
    }
    Some(entries)
}

/// Entries of a manifest file whatever its identity (V4.21
/// carry candidates only; the magic still must hold, a torn
/// last record is left out as in [`decode`]).
fn decode_any(bytes: &[u8]) -> Option<Entries> {
    if bytes.len() < HEADER || &bytes[..MAGIC.len()] != MAGIC {
        return None;
    }
    let mut entries = Entries::new();
    for record in bytes[HEADER..].chunks_exact(RECORD) {
        let (key, name) = record.split_at(16);
        if let (Ok(key), Ok(name)) = (key.try_into(), name.try_into()) {
            entries.insert(key, name);
        }
    }
    Some(entries)
}

/// The sidecar beside the manifest (V4.21): part hashes and
/// env name -> value-hash, so a rejection can name the exact
/// part/variable that changed, never a value.
const SIDECAR: &str = "warm-manifest-v1.parts";

fn hash16(bytes: &[u8]) -> [u8; 16] {
    let hash = blake3::hash(bytes);
    let mut out = [0u8; 16];
    out.copy_from_slice(&hash.as_bytes()[..16]);
    out
}

impl Parts {
    /// (name, hash) per identity part, in a stable order.
    fn part_hashes(&self) -> Vec<(&'static str, [u8; 16])> {
        let mut driver = vec![u8::from(self.driver.is_some())];
        driver.extend_from_slice(&self.driver.unwrap_or(0).to_le_bytes());
        driver.push(u8::from(self.blackwell));
        let mut modules = Vec::new();
        for module in &self.modules {
            modules.extend_from_slice(&(module.len() as u64).to_le_bytes());
            modules.extend_from_slice(module);
        }
        vec![
            ("dir", hash16(&self.dir)),
            ("description", hash16(&self.description)),
            ("translation", hash16(&self.translation)),
            ("diagnostics", hash16(&[u8::from(self.diagnostics)])),
            ("replacements", hash16(&self.replacements)),
            ("driver", hash16(&driver)),
            ("samplers", hash16(&self.samplers)),
            ("modules", hash16(&modules)),
        ]
    }

    fn env_hashes(&self) -> Vec<(String, [u8; 16])> {
        self.env
            .iter()
            .map(|(name, value)| {
                (
                    String::from_utf8_lossy(name).to_ascii_uppercase(),
                    hash16(value),
                )
            })
            .collect()
    }
}

fn sidecar_encode(parts: &Parts, dir: &Path) -> String {
    use std::fmt::Write;
    let mut s = String::from("warm-manifest-parts v1\n");
    let _ = writeln!(
        s,
        "dir_name {}",
        dir.file_name().map_or_default(|n| n.to_string_lossy().into_owned())
    );
    for (name, hash) in parts.part_hashes() {
        let _ = writeln!(s, "part {name} {}", to_hex(&hash));
    }
    for (name, hash) in parts.env_hashes() {
        let _ = writeln!(s, "env {name} {}", to_hex(&hash));
    }
    s
}

/// (parts, env) name->hex from a sidecar; `None` if it is not
/// one (absent/corrupt = today's behaviour).
fn sidecar_decode(text: &str) -> Option<(Vec<(String, String)>, Vec<(String, String)>)> {
    let mut lines = text.lines();
    if lines.next()? != "warm-manifest-parts v1" {
        return None;
    }
    let (mut parts, mut env) = (Vec::new(), Vec::new());
    for line in lines {
        let mut fields = line.split_whitespace();
        match (fields.next(), fields.next(), fields.next()) {
            (Some("part"), Some(name), Some(hash)) => {
                parts.push((name.to_owned(), hash.to_owned()))
            }
            (Some("env"), Some(name), Some(hash)) => {
                env.push((name.to_owned(), hash.to_owned()))
            }
            (Some("dir_name"), Some(_), None) => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then_some((parts, env))
}

/// What changed between a sidecar and now: part names, and
/// `env:NAME` for variables added, removed or changed.
fn diff_parts(
    old: &(Vec<(String, String)>, Vec<(String, String)>),
    parts: &Parts,
)-> Vec<String> {
    let mut diff = Vec::new();
    for (name, hash) in parts.part_hashes() {
        let now = to_hex(&hash);
        if old.0.iter().find(|(n, _)| n == name).map(|(_, h)| h) != Some(&now) {
            diff.push(name.to_owned());
        }
    }
    let now_env = parts.env_hashes();
    for (name, hash) in &now_env {
        let now = to_hex(hash);
        if old.1.iter().find(|(n, _)| n == name).map(|(_, h)| h) != Some(&now) {
            diff.push(format!("env:{name}"));
        }
    }
    for (name, _) in &old.1 {
        if !now_env.iter().any(|(n, _)| n == name) {
            diff.push(format!("env:{name}"));
        }
    }
    diff
}

/// A carry is proven only when nothing but the folder and
/// the runtime modules changed (or a variable that is
/// runtime-only now left the identity). Description,
/// translation, replacements, samplers or a description
/// variable: no carry, redescribe as today. Pure.
fn carry_allowed(diff: &[String]) -> bool {
    diff.iter().all(|part| {
        part == "dir"
            || part == "modules"
            || part
                .strip_prefix("env:")
                .is_some_and(|name| RUNTIME_ONLY.contains(&name))
    })
}

/// The folder the last-identity index names, if it is a
/// sibling blobs folder other than `dir`. The index holds a
/// bare folder name; anything with a separator is refused.
fn previous_dir(dir: &Path) -> Option<PathBuf> {
    let parent = dir.parent()?;
    let name = std::fs::read_to_string(parent.join("last-identity")).ok()?;
    let name = name.trim();
    if !name.starts_with("blobs") || name.contains(['/', '\\']) || name.contains("..") {
        return None;
    }
    let prev = parent.join(name);
    (prev != dir && prev.is_dir()).then_some(prev)
}

fn write_sidecar(dir: &Path, sidecar: &str) {
    let _ = write_whole(&dir.join(SIDECAR), sidecar.as_bytes());
    if let (Some(parent), Some(name)) = (dir.parent(), dir.file_name()) {
        let _ = write_whole(
            &parent.join("last-identity"),
            name.to_string_lossy().as_bytes(),
        );
    }
}

/// The file of `entries` (in sorted order, so that one content is one file).
fn encode(identity: &[u8; IDENTITY], mut entries: Vec<([u8; 16], [u8; 16])>) -> Vec<u8> {
    entries.sort_unstable();
    let mut bytes = Vec::with_capacity(HEADER + entries.len() * RECORD);
    bytes.extend_from_slice(MAGIC);
    bytes.extend_from_slice(identity);
    for (key, name) in entries {
        bytes.extend_from_slice(&key);
        bytes.extend_from_slice(&name);
    }
    bytes
}

/// Writes `bytes` to a temporary name beside `path`, renamed over it when
/// whole: the file under `path` is always a whole one.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let tmp = path.with_file_name(format!(
        "{}.{}.tmp",
        path.file_name().map_or_default(|n| n.to_string_lossy().into_owned()),
        std::process::id()
    ));
    let written = File::create(&tmp)
        .and_then(|mut file| {
            file.write_all(bytes)?;
            file.sync_data()
        })
        .and_then(|()| std::fs::rename(&tmp, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    written
}

/// 32 lower-case hex digits as 16 bytes; `None` for anything else.
fn hex16(text: &str) -> Option<[u8; 16]> {
    let digits = text.as_bytes();
    if digits.len() != 32 {
        return None;
    }
    let nibble = |c: u8| match c {
        b'0'..=b'9' => Some(c - b'0'),
        b'a'..=b'f' => Some(c - b'a' + 10),
        _ => None,
    };
    let mut bytes = [0u8; 16];
    for (byte, pair) in bytes.iter_mut().zip(digits.chunks_exact(2)) {
        *byte = (nibble(pair[0])? << 4) | nibble(pair[1])?;
    }
    Some(bytes)
}

fn to_hex(bytes: &[u8; 16]) -> String {
    use std::fmt::Write;
    bytes.iter().fold(String::with_capacity(32), |mut text, b| {
        let _ = write!(text, "{b:02x}");
        text
    })
}

/// What a blob's name follows from, beyond the title pipeline's key.
#[derive(Clone)]
struct Parts {
    /// The blobs' folder (adapter, driver and PIX mode, or vkd3d-proton's host).
    dir: Vec<u8>,
    /// The translator's, rules' and host description's sources and the
    /// description's epoch ([`translator_identity`]): what a blob's name
    /// follows from. Not the whole executable: a BIGBIG build that changes
    /// only submission, UI or CPU paths outside those sources keeps the
    /// manifest, so the next start stays warm.
    description: [u8; 32],
    /// The translation's settings ([`translation_settings`]); its sources
    /// are in [`Parts::description`].
    translation: [u8; 32],
    diagnostics: bool,
    /// The shader replacements (`crate::shader_replace::identity`).
    replacements: [u8; 32],
    /// The NVIDIA driver's version and whether the GPU is a Blackwell
    /// (they choose a replacement's variant).
    driver: Option<u32>,
    blackwell: bool,
    /// What the static samplers' places in a name are this run
    /// (`super::samplers::identity`): the list's, as many of them as were
    /// placed, or unordered.
    samplers: Vec<u8>,
    /// The loaded D3D12 runtime's modules: path, size and time.
    modules: [Vec<u8>; 2],
    /// The `CLANCY_` and `VKD3D_` variables that may change a description.
    env: Vec<(Vec<u8>, Vec<u8>)>,
}

impl Parts {
    fn identity(&self) -> [u8; IDENTITY] {
        let mut hash = blake3::Hasher::new();
        let mut part = |bytes: &[u8]| {
            hash.update(&(bytes.len() as u64).to_le_bytes());
            hash.update(bytes);
        };
        part(VERSION);
        part(&self.dir);
        part(&self.description);
        part(&self.translation);
        part(&[u8::from(self.diagnostics)]);
        part(&self.replacements);
        let mut driver = vec![u8::from(self.driver.is_some())];
        driver.extend_from_slice(&self.driver.unwrap_or(0).to_le_bytes());
        driver.push(u8::from(self.blackwell));
        part(&driver);
        part(&self.samplers);
        for module in &self.modules {
            part(module);
        }
        part(&(self.env.len() as u64).to_le_bytes());
        for (key, value) in &self.env {
            part(key);
            part(value);
        }
        *hash.finalize().as_bytes()
    }
}

/// Bump when what a blob's name follows from changes outside the hashed
/// sources ([`DESCRIPTION_SOURCES`], the translator's and rules'): a
/// manifest of an older epoch is then refused and written anew.
/// 2: the description's and rules' sources are in the hash, so a change
/// to them no longer needs this bump to be seen.
const DESCRIPTION_EPOCH: u32 = 2;

/// The sources whose change changes the host description or a blob's name
/// without changing the translator's core sources: the description's
/// making (`host`, `samplers`, `make`, `blobs`, `pipeline` itself) and
/// the descriptor host it reads. Any edit to one of them, runtime-only
/// or not, cools the manifest once: the price of not depending on a
/// manual epoch bump being remembered.
const DESCRIPTION_SOURCES: &[(&str, &str)] = &[
    ("pipeline/host.rs", include_str!("host.rs")),
    ("pipeline/promote.rs", include_str!("promote.rs")),
    ("pipeline/samplers.rs", include_str!("samplers.rs")),
    ("sampler.rs", include_str!("../sampler.rs")),
    ("pipeline/make.rs", include_str!("make.rs")),
    ("pipeline/blobs.rs", include_str!("blobs.rs")),
    ("pipeline.rs", include_str!("../pipeline.rs")),
    ("descriptor/host.rs", include_str!("../descriptor/host.rs")),
];

/// The BLAKE3 of `epoch` and of each labelled group of sources, line
/// ends made LF first (a CRLF checkout builds the same code and must
/// keep the same identity, as the shader cache's `build` hashes them).
fn identity_of(epoch: u32, groups: &[(&str, &[&str])]) -> [u8; 32] {
    let mut hash = blake3::Hasher::new();
    hash.update(b"bigbig translator identity\0");
    hash.update(&epoch.to_le_bytes());
    for (label, sources) in groups {
        hash.update(&(label.len() as u64).to_le_bytes());
        hash.update(label.as_bytes());
        hash.update(&(sources.len() as u64).to_le_bytes());
        for source in *sources {
            let source = crate::shader_cache::lf_line_ends(source);
            hash.update(&(source.len() as u64).to_le_bytes());
            hash.update(source.as_bytes());
        }
    }
    *hash.finalize().as_bytes()
}

/// What identifies the translator and the description's making: every
/// source a blob's name follows from. The translator's core sources
/// alone (as before) left the rules by hash, the scoped subsystems and
/// the whole host description outside, so a change to any of them
/// accepted another description's blobs in silence.
fn translator_identity() -> [u8; 32] {
    let description: Vec<&str> = DESCRIPTION_SOURCES.iter().map(|(_, source)| *source).collect();
    identity_of(
        DESCRIPTION_EPOCH,
        &[
            ("translator", clancy_shader::sources()),
            ("scoped", clancy_shader::scoped_sources()),
            ("rules", clancy_shader::rule_sources()),
            ("description", &description),
        ],
    )
}

fn parts_now(dir: &Path) -> Parts {
    let description = translator_identity();
    // Before `translation_settings`/`blob_env`: making the host tells the
    // translator the device's vendor/generation/wave (`set_host_amd` and
    // kin), which the canonical switch defaults follow.
    let host = crate::host::host();
    let parts = Parts {
        dir: dir.as_os_str().as_encoded_bytes().to_vec(),
        description,
        translation: translation_settings(),
        diagnostics: cfg!(feature = "diagnostics"),
        replacements: crate::shader_replace::identity(),
        driver: host.and_then(|h| h.nvidia_driver_version()),
        blackwell: host.is_some_and(|h| h.is_nvidia_blackwell()),
        // After the host is made: its device primes the samplers.
        samplers: super::samplers::identity(),
        modules: [module("d3d12.dll"), module("D3D12Core.dll")],
        env: blob_env(std::env::vars_os()),
    };
    parts
}

/// The settings a translation runs with, as the shader cache's identity
/// takes them in: `build` in `crate::shader_cache` hashes the translator's
/// sources (`clancy_shader::sources`), its own source,
/// the loop limit (`clancy_shader::emit::loop_limit`), the view heap's null
/// slot (`view_heap_limit`) and the end of the title's slots there
/// (`view_title_limit`), whether the host runs waves of 32
/// (`host_uses_wave32`), the host's float lowering mode
/// (`host_float_bits`), whether the host is NVIDIA's (`host_nvidia`), every switch a translation reads
/// (`clancy_shader::SWITCHES`) and the clean-up passes (`shader_opt`). This
/// hashes the same settings, by the same accessors, the switches by name
/// whatever their prefix, so none is left to [`blob_env`]; the sources are
/// in [`Parts::description`]. Not `build`'s hash itself: that file is
/// left as it is.
/// An input added to `build` is to be added here.
fn translation_settings() -> [u8; 32] {
    translation_settings_for(clancy_shader::emit::host_float_bits())
}

/// [`translation_settings`], with the host's float bits given so a test can
/// prove they change the identity.
fn translation_settings_for(float_bits: u32) -> [u8; 32] {
    let mut hash = blake3::Hasher::new();
    hash.update(&clancy_shader::emit::loop_limit().to_le_bytes());
    // The view heap's limits follow from the host's regions, known once
    // they are probed (as the shader cache's identity probes them).
    crate::descriptor::host::probe_view_limit();
    hash.update(&clancy_shader::emit::view_heap_limit().to_le_bytes());
    hash.update(&clancy_shader::emit::view_title_limit().to_le_bytes());
    hash.update(&[u8::from(clancy_shader::emit::host_uses_wave32())]);
    // `CLANCY_HOST_FLOAT`: the shader cache hashes it, so a warm entry made
    // under another mode must not be reused.
    hash.update(&float_bits.to_le_bytes());
    hash.update(&[u8::from(clancy_shader::emit::host_nvidia())]);
    // Functions returning from one block (under Wine), as the shader cache hashes it.
    hash.update(&[u8::from(clancy_shader::emit::single_return())]);
    hash.update(&clancy_shader::emit::shader_opt().to_le_bytes());
    hash.update(&(clancy_shader::SWITCHES.len() as u64).to_le_bytes());
    for name in clancy_shader::SWITCHES {
        hash.update(&(name.len() as u64).to_le_bytes());
        hash.update(name.as_bytes());
        match clancy_shader::emit::key::canonical_switch_value(name, std::env::var_os(name).as_deref()) {
            Some(value) => {
                let value = value.as_bytes();
                hash.update(&[1]);
                hash.update(&(value.len() as u64).to_le_bytes());
                hash.update(value);
            }
            None => {
                hash.update(&[0]);
            }
        }
    }
    // The later switches only when meaningfully enabled, as the shader cache keys on them.
    for name in clancy_shader::LATER_SWITCHES {
        if let Some(value) = clancy_shader::emit::key::canonical_switch_value(name, std::env::var_os(name).as_deref()) {
            let value = value.as_bytes();
            hash.update(&(name.len() as u64).to_le_bytes());
            hash.update(name.as_bytes());
            hash.update(&(value.len() as u64).to_le_bytes());
            hash.update(value);
        }
    }
    if clancy_shader::emit::rt_omm() {
        hash.update(b"CLANCY_RT_OMM=1\0");
    }
    *hash.finalize().as_bytes()
}

/// The loaded module `name`: its path, size and modification time, or that
/// it is not loaded.
fn module(name: &str) -> Vec<u8> {
    use std::os::windows::ffi::OsStringExt;
    use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
    const ROOM: usize = 32_768;
    let mut out = name.as_bytes().to_vec();
    let wide: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
    // SAFETY: a terminated name; no reference is taken.
    let handle = unsafe { GetModuleHandleW(wide.as_ptr()) };
    if handle.is_null() {
        out.extend_from_slice(b": not loaded");
        return out;
    }
    let mut path = vec![0u16; ROOM];
    // SAFETY: a module's handle and a buffer of the length given.
    let length = unsafe { GetModuleFileNameW(handle, path.as_mut_ptr(), ROOM as u32) } as usize;
    // The whole buffer: a path cut short.
    let Some(path) = path.get(..length).filter(|p| !p.is_empty() && p.len() < ROOM) else {
        out.extend_from_slice(b": no path");
        return out;
    };
    let path = PathBuf::from(OsString::from_wide(path));
    out.extend_from_slice(b": ");
    out.extend_from_slice(path.as_os_str().as_encoded_bytes());
    match std::fs::metadata(&path) {
        Ok(meta) => {
            out.extend_from_slice(&meta.len().to_le_bytes());
            let time = meta.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok());
            out.extend_from_slice(&time.map_or(0, |t| t.as_nanos()).to_le_bytes());
        }
        Err(e) => out.extend_from_slice(format!(" unreadable {:?}", e.kind()).as_bytes()),
    }
    out
}

/// Whether the variable `key` may change what a pipeline is described as.
fn affects_blobs(key: &OsStr) -> bool {
    let key = key.to_string_lossy().to_ascii_uppercase();
    (key.starts_with("CLANCY_") || key.starts_with("VKD3D_"))
        && !RUNTIME_ONLY.contains(&key.as_str())
        && !PLACES.contains(&key.as_str())
        && !RUNTIME_ONLY_PREFIXES.iter().any(|prefix| key.starts_with(prefix))
}

/// Those of `vars` that [`affects_blobs`], normalized for switches whose
/// default/off/`report`/synonym values emit identical blobs, sorted by name and value.
/// Every `CLANCY_*` goes through the translator's canonical switch value:
/// a known switch at this host's default drops out (writing it in a
/// profile never cools the warm manifest), a known switch off its
/// default keys by its resolved form, and an unknown name keeps its raw
/// value. Read after the host device is made ([`identity_now`] takes
/// `crate::host::host()` first, which tells the translator the vendor,
/// generation and wave), as the canonical defaults are the device's.
fn normalize_blob_env_value(key: &str, value: &OsStr) -> Option<Vec<u8>> {
    if key.starts_with("CLANCY_") {
        clancy_shader::emit::key::canonical_switch_value(key, Some(value)).map(|s| s.into_bytes())
    } else {
        Some(value.as_encoded_bytes().to_vec())
    }
}

fn blob_env(vars: impl Iterator<Item = (OsString, OsString)>) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut env: Vec<_> = vars
        .filter(|(key, _)| affects_blobs(key))
        .filter_map(|(key, value)| {
            let upper = key.to_string_lossy().to_ascii_uppercase();
            normalize_blob_env_value(&upper, &value)
                .map(|v| (key.as_encoded_bytes().to_vec(), v))
        })
        .collect();
    env.sort();
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts() -> Parts {
        Parts {
            dir: b"C:/cache/pipelines/blobs-windows-v1-x".to_vec(),
            description: [1; 32],
            translation: [2; 32],
            diagnostics: false,
            replacements: [3; 32],
            driver: Some(61664),
            blackwell: false,
            samplers: b"title places".to_vec(),
            modules: [b"d3d12.dll: C:/w/d3d12.dll".to_vec(), b"D3D12Core.dll: not loaded".to_vec()],
            env: vec![(b"CLANCY_X".to_vec(), b"1".to_vec())],
        }
    }

    #[test]
    fn a_host_float_mode_changes_the_translation_identity() {
        // `shader_cache::build` hashes the same bits; a warm entry made under
        // one mode must not be reused under another.
        assert_ne!(translation_settings_for(0), translation_settings_for(1));
        assert_ne!(translation_settings_for(1), translation_settings_for(0b111));
        assert_eq!(translation_settings_for(0b101), translation_settings_for(0b101));
    }

    #[test]
    fn the_source_identity_ignores_line_ends_and_sees_every_group() {
        let groups: &[(&str, &[&str])] = &[("translator", &["a\nb\n"]), ("description", &["x"])];
        let base = identity_of(2, groups);
        assert_eq!(base, identity_of(2, groups), "deterministic");
        // A CRLF checkout of the same sources is the same identity.
        let crlf: &[(&str, &[&str])] = &[("translator", &["a\r\nb\r\n"]), ("description", &["x"])];
        assert_eq!(base, identity_of(2, crlf));
        // One byte in a description source, the epoch, a group's label
        // or the groups' order: another identity each.
        let changed: &[(&str, &[&str])] = &[("translator", &["a\nb\n"]), ("description", &["y"])];
        assert_ne!(base, identity_of(2, changed));
        assert_ne!(base, identity_of(3, groups));
        let relabelled: &[(&str, &[&str])] = &[("translator", &["a\nb\n"]), ("rules", &["x"])];
        assert_ne!(base, identity_of(2, relabelled));
        let reordered: &[(&str, &[&str])] = &[("description", &["x"]), ("translator", &["a\nb\n"])];
        assert_ne!(base, identity_of(2, reordered));
    }

    #[test]
    fn every_part_changes_the_identity() {
        type Flip = fn(&mut Parts);
        let flips: [(&str, Flip); 15] = [
            ("dir", |p| p.dir.push(b'2')),
            ("description", |p| p.description[31] ^= 1),
            ("translation settings", |p| p.translation[0] ^= 1),
            ("diagnostics", |p| p.diagnostics = true),
            ("replacements", |p| p.replacements[5] ^= 1),
            ("driver version", |p| p.driver = Some(61665)),
            ("driver unknown", |p| p.driver = None),
            ("blackwell", |p| p.blackwell = true),
            // The static samplers' places: part of the list, or no order kept.
            ("samplers in part", |p| {
                p.samplers.extend(25u32.to_le_bytes())
            }),
            ("samplers unordered", |p| p.samplers = b"unordered".to_vec()),
            ("d3d12", |p| p.modules[0].push(b'!')),
            ("d3d12core", |p| p.modules[1] = b"D3D12Core.dll: C:/w/D3D12Core.dll".to_vec()),
            ("env value", |p| p.env[0].1 = b"2".to_vec()),
            ("env added", |p| p.env.push((b"VKD3D_CONFIG".to_vec(), b"fault".to_vec()))),
            // Length prefixes: moving a byte between parts is a change.
            ("env split", |p| p.env[0] = (b"CLANCY_X1".to_vec(), Vec::new())),
        ];
        let base = parts().identity();
        assert_eq!(base, parts().identity(), "deterministic");
        let mut seen = std::collections::HashSet::from([base]);
        for (name, flip) in flips {
            let mut p = parts();
            flip(&mut p);
            assert!(seen.insert(p.identity()), "{name} did not change the identity");
        }
    }

    #[test]
    fn the_environment_leaves_out_runtime_knobs() {
        let vars = [
            "CLANCY_PRELOAD", "CLANCY_PRELOAD_FLUSH_S", "CLANCY_KEEP_GRAPHICS_PIPELINES", "CLANCY_KEEP_DRAWN_PIPELINES",
            "CLANCY_KEEP_WORLD_LOAD", "CLANCY_QUAD_PREWARM", "CLANCY_QUAD_VARIANT_WAIT", "CLANCY_PIPELINE_BLOBS_MEMORY_MB",
            "CLANCY_PIPELINE_WAIT_MS", "CLANCY_PIPELINE_HOLD_PRIORITY", "CLANCY_WORKER_STACK_MB", "CLANCY_LOG",
            "CLANCY_LOG_FILE", "CLANCY_CARD_TIMES", "CLANCY_INPUT_SCRIPT", "CLANCY_WARM_MANIFEST",
            "CLANCY_SUBRENDER_WORKERS", "clancy_log", "PATH", "CLANCYX",
            "CLANCY_SHADER_REPLACE", "VKD3D_CONFIG", "CLANCY_PRELOADX", "Clancy_Pipeline_Blobs",
        ];
        let env = blob_env(vars.iter().rev().map(|k| (OsString::from(k), OsString::from("v"))));
        let names: Vec<&[u8]> = env.iter().map(|(k, _)| k.as_slice()).collect();
        assert_eq!(names, [&b"CLANCY_PRELOADX"[..], b"CLANCY_SHADER_REPLACE", b"Clancy_Pipeline_Blobs", b"VKD3D_CONFIG"]);
    }

    #[test]
    fn changing_runtime_knobs_reuses_the_warm_manifest() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for (key, value) in [
            ("CLANCY_TRACY_FINE", "1"),
            ("CLANCY_TRACY_WAIT", "10"),
            ("CLANCY_SUBRENDER_WORKERS", "6"),
            ("CLANCY_FILLED_LEVELS", "1"),
            ("CLANCY_FILLED_LEVELS", "0"),
            ("CLANCY_EARLY_TEXTURES", "1"),
            ("CLANCY_GPU_DETILE", "1"),
            ("CLANCY_UPLOAD_ARENA_SHARED", "1"),
            ("CLANCY_UPLOAD_ARENA_AHEAD", "1"),
            ("CLANCY_UPLOAD_HEAP_RETAIN", "1"),
            ("CLANCY_HEAP_GROW_ONE", "1"),
            ("CLANCY_POOL_NATIVE", "1"),
            ("CLANCY_MIPS_READ_POOL", "1"),
            ("CLANCY_MIPS_READ_POOL", "0"),
            ("CLANCY_PIPELINES_ALL", "1"),
            ("CLANCY_METRICS", "C:/runs/2026-12-13/metrics.csv"),
            // Window/monitor/frame-gen/upscaler-version/language/input/
            // capture and the XeSS folder: no pipeline description.
            ("CLANCY_DISPLAY_MODE", "fullscreen"),
            ("CLANCY_DISPLAY_SIZE", "host"),
            ("CLANCY_MONITOR", "2"),
            ("CLANCY_XESS_FG", "2"),
            ("CLANCY_FSR_VERSION", "3"),
            ("CLANCY_LANGUAGE", "pt-BR"),
            ("CLANCY_DS_TRIGGERS", "1"),
            ("CLANCY_MOUSE_INVERT_Y", "1"),
            ("CLANCY_CAPTURE_FRAMES", "1"),
            ("CLANCY_XESS_PATH", "C:/BIGBIG/bin/xess"),
            ("CLANCY_D3D12_DRED", "0"),
            ("CLANCY_ALLOCATOR", "mimalloc"),
            ("CLANCY_FG_BACKEND", "ngx"),
            ("CLANCY_UPSCALER_SCALE", "1"),
            ("CLANCY_FAST_FP", "0"),
            ("CLANCY_PROMOTE_BINDINGS", "0"),
            ("CLANCY_F16_NATIVE", "report"),
            ("CLANCY_SHADER_OPT", "10495"),
            // Every other translation switch at its default, explicit:
            // the canonical value drops it from the blob env, so writing
            // it in a profile never cools the warm manifest.
            ("CLANCY_AMD_WIDEN", "0"),
            ("CLANCY_CLAMP_HDR", "0"),
            ("CLANCY_COHERENT_VIEWS", "0"),
            ("CLANCY_DEFER_DISCARDS", "off"),
            ("CLANCY_HOST_FLOAT", "off"),
            ("CLANCY_LOOP_REPORT", "0"),
            ("CLANCY_MEMORY_40BIT", "0"),
            ("CLANCY_MESH_COUNTS", "off"),
            ("CLANCY_MESH_EDGE_FLAGS", "0"),
            ("CLANCY_QUAD_LIVE", "1"),
            ("CLANCY_RT_NO_HITS", "0"),
            ("CLANCY_RT_TMIN", "0"),
            ("CLANCY_SHADER_LOOP_LIMIT", "1048576"),
        ] {
            let mut recording = base.clone();
            recording.env.extend(blob_env([(OsString::from(key), OsString::from(value))].into_iter()));
            let entries = decode(&bytes, &recording.identity())
                .unwrap_or_else(|| panic!("{key} invalidated the manifest"));
            assert_eq!(entries.get(&name(1)), Some(&name(2)));
        }
        // Synonyms of one choice key alike, and an unknown name keeps
        // its raw value.
        let env_of = |key: &str, value: &str| {
            blob_env([(OsString::from(key), OsString::from(value))].into_iter())
        };
        assert_eq!(env_of("CLANCY_FAST_FP", "graphics"), env_of("CLANCY_FAST_FP", "1"));
        assert_eq!(env_of("CLANCY_HOST_FLOAT", "on"), env_of("CLANCY_HOST_FLOAT", "7"));
        assert_eq!(
            env_of("CLANCY_PRELOADX", "1"),
            vec![(b"CLANCY_PRELOADX".to_vec(), b"1".to_vec())]
        );
    }

    /// The launchers' input mapping and button prompts (and the mouse and
    /// driving knobs they also set) are read only by `clancy_hle`'s input
    /// module and the host's window, so switching launcher - keyboard/mouse
    /// to a pad, keys to xbox prompts - keeps the warm manifest, where it
    /// used to throw it away and describe every drawn pipeline again.
    #[test]
    fn input_mapping_and_prompts_keep_the_warm_manifest() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for (key, value) in [
            ("CLANCY_CONTROLS", "mnk"),
            ("CLANCY_CONTROLS", "pad"),
            ("CLANCY_PROMPTS", "keys"),
            ("CLANCY_PROMPTS", "xbox"),
            ("CLANCY_PROMPTS", "playstation"),
            ("CLANCY_MOUSE_CAMERA", "direct"),
            ("CLANCY_KEYBOARD_DRIVING", "1"),
            ("CLANCY_VEHICLE_AUTO_CENTER", "0"),
        ] {
            let mut recording = base.clone();
            recording.env.extend(blob_env([(OsString::from(key), OsString::from(value))].into_iter()));
            let entries = decode(&bytes, &recording.identity())
                .unwrap_or_else(|| panic!("{key}={value} invalidated the manifest"));
            assert_eq!(entries.get(&name(1)), Some(&name(2)));
        }
        // A description input still changes the identity.
        let mut changed = base.clone();
        changed.env.extend(blob_env(
            [("CLANCY_SHADER_REPLACE", "1")].into_iter().map(|(k, v)| (OsString::from(k), OsString::from(v))),
        ));
        assert!(decode(&bytes, &changed.identity()).is_none());
    }

    /// A test harness gives each run its own script file; the path is no input
    /// of a blob's name, so a run with another path still reads the manifest.
    /// Only that name is left out: a longer one still changes the identity.
    #[test]
    fn changing_the_input_script_reuses_the_warm_manifest() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        for key in ["CLANCY_INPUT_SCRIPT", "Clancy_Input_Script"] {
            for path in ["C:/runs/a/input.route", "C:/runs/b/input.route", ""] {
                let mut scripted = base.clone();
                scripted.env.extend(blob_env([(OsString::from(key), OsString::from(path))].into_iter()));
                let entries = decode(&bytes, &scripted.identity())
                    .unwrap_or_else(|| panic!("{key}={path:?} invalidated the manifest"));
                assert_eq!(entries.get(&name(1)), Some(&name(2)));
            }
        }
        let mut longer = base.clone();
        longer
            .env
            .extend(blob_env([(OsString::from("CLANCY_INPUT_SCRIPT_2"), OsString::from("x"))].into_iter()));
        assert!(decode(&bytes, &longer.identity()).is_none(), "a longer name changes the identity");
    }

    /// Every perf flag is runtime-only, except the ones named here on
    /// purpose: CLANCY_SECONDARY_BIAS sums into a sampler descriptor and
    /// CLANCY_ANISOTROPY raises a static sampler's level in a root
    /// signature, so both stay in the identity. CLANCY_MIP_BIAS offsets
    /// only dynamic sampler descriptors, so it is runtime-only like the
    /// rest (and this test holds it there). The other
    /// exclusions are translation/title inputs: fast float and host float
    /// change translation, mods can replace shaders, skipping pipelines is
    /// kept conservative, the shader replacements and the game folder are
    /// what descriptions are made from, and opacity micromaps set a
    /// ray-tracing pipeline flag.
    #[test]
    fn perf_flags_are_runtime_only_except_the_named_exclusions() {
        const EXCLUDED: &[&str] = &["CLANCY_SECONDARY_BIAS", "CLANCY_ANISOTROPY"];
        for flag in crate::perf_flags::FLAGS.iter().copied() {
            if EXCLUDED.contains(&flag) {
                assert!(affects_blobs(OsStr::new(flag)), "{flag} must stay in the identity");
                assert!(!RUNTIME_ONLY.contains(&flag), "{flag} is listed as runtime-only");
            } else {
                assert!(!affects_blobs(OsStr::new(flag)), "{flag} cools the warm manifest");
            }
        }
        for input in [
            "CLANCY_FAST_FP",
            "CLANCY_PROMOTE_BINDINGS",
            "CLANCY_HOST_FLOAT",
            "CLANCY_NO_MODS",
            "CLANCY_SKIP_PIPELINES",
            "CLANCY_SHADER_REPLACE",
            "CLANCY_GAME_DIR",
            "CLANCY_RT_OMM",
        ] {
            assert!(affects_blobs(OsStr::new(input)), "{input} is left out of the identity");
            assert!(!RUNTIME_ONLY.contains(&input), "{input} is listed as runtime-only");
        }
        // No name is listed twice (a duplicate would hide a missing one).
        let mut seen = std::collections::HashSet::new();
        for knob in RUNTIME_ONLY.iter().copied() {
            assert!(seen.insert(knob), "{knob} is listed twice");
        }
    }

    /// The launcher's title/post settings (resolution, texture detail,
    /// HDR output, upscaler and frame generation): they change what the
    /// title asks for and how frames are presented, never how a given
    /// title pipeline is described on the host, so toggling one must
    /// keep the warm manifest instead of cooling ~88k pipelines.
    #[test]
    fn launcher_title_and_post_settings_keep_the_warm_manifest() {
        for knob in [
            "CLANCY_RESOLUTION",
            "CLANCY_TEXTURE_DETAIL",
            "CLANCY_HDR",
            "CLANCY_HDR_PAPER_WHITE",
            "CLANCY_HDR_MAX_NITS",
            "CLANCY_UPSCALER",
            "CLANCY_FRAME_GENERATION",
            "CLANCY_FRAME_GENERATOR",
            "CLANCY_D3D12_DRED",
            "CLANCY_ALLOCATOR",
            "CLANCY_FG_BACKEND",
        ] {
            assert!(!affects_blobs(OsStr::new(knob)), "{knob} cools the warm manifest");
        }
    }

    /// No runtime knob, by name or prefix, leaves out of the identity a
    /// variable a blob's name follows from: the translator's switches, the
    /// shader replacements, or the blobs' own switch.
    #[test]
    fn runtime_knobs_never_name_a_description_input() {
        let inputs = clancy_shader::SWITCHES
            .iter()
            .chain(clancy_shader::LATER_SWITCHES)
            .copied()
            .chain(["CLANCY_SHADER_REPLACE", "CLANCY_PIPELINE_BLOBS"]);
        for input in inputs {
            assert!(affects_blobs(OsStr::new(input)), "{input} is left out of the identity");
            assert!(!RUNTIME_ONLY.contains(&input), "{input} is listed as runtime-only");
        }
        for knob in RUNTIME_ONLY.iter().copied() {
            assert!(!affects_blobs(OsStr::new(knob)), "{knob}");
        }
        for place in PLACES {
            assert!(!affects_blobs(OsStr::new(place)), "{place}");
        }
        // Whole names only: a longer name that starts with one still counts.
        assert!(affects_blobs(OsStr::new("CLANCY_INPUT_SCRIPT_2")));
        assert!(affects_blobs(OsStr::new("CLANCY_CAPTURE_WORLD")));
    }

    /// A run with its data, captures and input script somewhere else (as a
    /// test harness or a second install does) keeps the manifest.
    #[test]
    fn moving_clancys_own_folders_reuses_the_warm_manifest() {
        let base = parts();
        let bytes = encode(&base.identity(), vec![(name(1), name(2))]);
        let mut moved = base.clone();
        moved.env.extend(blob_env(
            [
                ("CLANCY_DATA_DIR", "D:\\runs\\a\\data"),
                ("CLANCY_CAPTURE", "\"D:\\runs\\a\\cap\""),
                ("CLANCY_INPUT_SCRIPT", "0:A;3:A"),
                ("CLANCY_DLSS_PATH", "D:\\dlss"),
            ]
            .into_iter()
            .map(|(k, v)| (OsString::from(k), OsString::from(v))),
        ));
        let entries = decode(&bytes, &moved.identity()).expect("a folder invalidated the manifest");
        assert_eq!(entries.get(&name(1)), Some(&name(2)));
        // A shader replacement folder still does.
        let mut replaced = base.clone();
        replaced.env.extend(blob_env([(OsString::from("CLANCY_SHADER_REPLACE"), OsString::from("D:\\r"))].into_iter()));
        assert!(decode(&bytes, &replaced.identity()).is_none());
    }

    fn name(n: u8) -> [u8; 16] {
        [n; 16]
    }

    #[test]
    fn the_file_round_trips_and_reads_safely() {
        let identity = [7u8; IDENTITY];
        let entries = vec![(name(1), name(2)), (name(3), name(4)), (name(5), name(6))];
        let bytes = encode(&identity, entries.clone());
        assert_eq!(bytes.len(), HEADER + 3 * RECORD);
        let expected: Entries = entries.iter().copied().collect();
        assert_eq!(decode(&bytes, &identity), Some(expected.clone()));
        // Sorted: one content is one file.
        assert_eq!(bytes, encode(&identity, entries.iter().rev().copied().collect()));

        // A torn last record is left out.
        let mut torn = bytes.clone();
        torn.extend_from_slice(&[9; RECORD - 1]);
        assert_eq!(decode(&torn, &identity), Some(expected.clone()));

        // Another build's, another format's, or no manifest at all.
        assert_eq!(decode(&bytes, &[8u8; IDENTITY]), None);
        let mut magic = bytes.clone();
        magic[0] ^= 1;
        assert_eq!(decode(&magic, &identity), None);
        assert_eq!(decode(&bytes[..HEADER - 1], &identity), None);
        assert_eq!(decode(&bytes[..HEADER], &identity), Some(Entries::new()));

        // Of two records of one key, the later wins.
        let mut twice = bytes.clone();
        twice.extend_from_slice(&name(3));
        twice.extend_from_slice(&name(9));
        assert_eq!(decode(&twice, &identity).unwrap().get(&name(3)), Some(&name(9)));

        // Written whole and read back.
        let nonce = std::time::UNIX_EPOCH.elapsed().unwrap_or_default().as_nanos();
        let dir = std::env::temp_dir().join(format!("clancy-manifest-test-{}-{nonce}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(FILE);
        write_whole(&path, &bytes).unwrap();
        write_whole(&path, &twice).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), twice);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temporary file left");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_32_hex_digit_keys_and_names_are_kept() {
        let key = "0123456789abcdef0123456789abcdef";
        let name = "fedcba9876543210fedcba9876543210";
        assert_eq!(hex16(key).map(|b| to_hex(&b)).as_deref(), Some(key));
        let mut entries = Entries::new();
        assert!(note_into(&mut entries, key, name));
        assert!(!note_into(&mut entries, key, name), "the same entry is no change");
        for bad in [
            "",
            "abc",
            "0123456789abcdef0123456789abcde",
            "0123456789abcdef0123456789abcdef0",
            "0123456789ABCDEF0123456789abcdef",
            "0123456789abcdef0123456789abcdeg",
            "0123456789abcdef0123456789abcdé",
        ] {
            assert_eq!(hex16(bad), None, "{bad:?}");
            assert!(!note_into(&mut entries, bad, name));
            assert!(!note_into(&mut entries, key, bad));
        }
        assert_eq!(entries.len(), 1);
        assert_eq!(entries.get(&hex16(key).unwrap()).map(to_hex).as_deref(), Some(name));
    }

    /// A name with this run's own static sampler places (`super::samplers`)
    /// is never kept: the next run would find this run's blob on disk under
    /// it and pass over a pipeline whose name by then is another.
    #[test]
    fn a_name_of_this_runs_own_is_never_kept_and_drops_the_entry() {
        let key = "0123456789abcdef0123456789abcdef";
        let name = "fedcba9876543210fedcba9876543210";
        let later = "00112233445566778899aabbccddeeff";
        let mut entries = Entries::new();
        assert!(!described_into(&mut entries, key, Some(name), true), "nothing to drop");
        assert!(entries.is_empty());
        assert!(described_into(&mut entries, key, Some(name), false));
        assert!(!described_into(&mut entries, key, None, false), "no name leaves the entry");
        assert_eq!(entries.get(&hex16(key).unwrap()).map(to_hex).as_deref(), Some(name));
        // Described again under this run's own name: the older entry goes.
        assert!(described_into(&mut entries, key, Some(later), true));
        assert!(entries.is_empty());
        assert!(!described_into(&mut entries, key, None, true));
        assert!(!described_into(&mut entries, "not a key", Some(name), true));
    }

    #[test]
    fn the_decision_passes_over_only_a_listed_blob_only_pipeline_on_disk() {
        for mode in [Mode::Off, Mode::On, Mode::Verify] {
            for warming in [false, true] {
                for listed in [false, true] {
                    for on_disk in [false, true] {
                        let expected = match (mode, warming && listed && on_disk) {
                            (Mode::On, true) => Warm::Skip,
                            (Mode::Verify, true) => Warm::Verify,
                            _ => Warm::Normal,
                        };
                        assert_eq!(
                            warm_decision(mode, warming, listed, on_disk),
                            expected,
                            "{mode:?} warming={warming} listed={listed} on_disk={on_disk}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn sidecar_diff_names_parts_and_env_and_carry_is_proven_only() {
        let mut p = parts();
        let text = sidecar_encode(&p, Path::new("cache/pipelines/blobs-x"));
        let old = sidecar_decode(&text).expect("sidecar decodes");
        assert!(diff_parts(&old, &p).is_empty());
        assert!(carry_allowed(&[]));
        assert!(carry_allowed(&["dir".into(), "modules".into()]));
        assert!(carry_allowed(&["env:CLANCY_TEX_TTV".into()]));
        assert!(!carry_allowed(&["translation".into()]));
        assert!(!carry_allowed(&["description".into()]));
        assert!(!carry_allowed(&["env:CLANCY_SHADER_OPT".into()]));
        p.translation = [9; 32];
        p.env.push((b"CLANCY_NEW".to_vec(), b"1".to_vec()));
        let diff = diff_parts(&old, &p);
        assert!(diff.contains(&"translation".to_owned()), "{diff:?}");
        assert!(diff.contains(&"env:CLANCY_NEW".to_owned()), "{diff:?}");
        assert!(!carry_allowed(&diff));
        assert!(sidecar_decode("junk").is_none());
        assert!(sidecar_decode("warm-manifest-parts v1\npart x").is_none());
    }

    #[test]
    fn the_switch_reads_off_verify_and_on() {
        let mode = |value: Option<&str>| parse_mode(value.map(OsStr::new));
        for off in ["0", "off", "OFF", " false ", "no", "No", "0\r"] {
            assert_eq!(mode(Some(off)), Mode::Off, "{off:?}");
        }
        assert_eq!(mode(Some("verify")), Mode::Verify);
        assert_eq!(mode(Some(" Verify")), Mode::Verify);
        for on in [None, Some("1"), Some(""), Some(" "), Some("on"), Some("TRUE"), Some("yes")] {
            assert_eq!(mode(on), Mode::On, "{on:?}");
        }
        // Not one of the words: warned of, and on.
        for bogus in ["2", "disabled", "verify-all", "\"0\""] {
            assert_eq!(mode(Some(bogus)), Mode::On, "{bogus:?}");
        }
    }
}
