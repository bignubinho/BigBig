//! Environment-variable feature flags for GPU CPU-overhead optimizations.
//! Every optimization defaults to ON; set `<FLAG>=0` or `<FLAG>=off` to
//! disable it for A/B testing without rebuilding.

use std::sync::OnceLock;

/// Every flag this module reads, by name: the warm manifest's test checks
/// each one is runtime-only (or explicitly excluded there), so a new flag
/// cannot silently start cooling the manifest on every A/B toggle.
pub(crate) const FLAGS: &[&str] = &[
    "CLANCY_RECORD_PRIORITY",
    "CLANCY_SECONDARY_BIAS",
    "CLANCY_FAST_HEAP_TABLES",
    "CLANCY_OPT_COPY_BATCH",
    "CLANCY_OPT_VIEW_MIRROR",
    "CLANCY_OPT_LIST_REUSE",
    "CLANCY_OPT_RELEASE_HELD",
    "CLANCY_FED_MAPPED",
    "CLANCY_FED_GPU_UPLOAD",
    "CLANCY_GEOMETRY_WHOLE",
    "CLANCY_POOL_NATIVE",
    "CLANCY_HEAP_COALESCE",
    "CLANCY_OPT_FENCE_WAIT",
    "CLANCY_BUFOBJ_MAPPED",
    "CLANCY_OPT_SKIP_UNTOUCHED_LISTS",
    "CLANCY_UPLOAD_ARENA_SHARED",
    "CLANCY_UPLOAD_ARENA_AHEAD",
    "CLANCY_GPU_DETILE",
    "CLANCY_UPLOAD_HEAP_RETAIN",
    "CLANCY_HEAP_GROW_ONE",
    "CLANCY_FILLED_LEVELS",
    "CLANCY_EARLY_TEXTURES",
    "CLANCY_MIPS_READ_POOL",
];

#[inline]
pub(crate) fn env_bool(cell: &OnceLock<bool>, var: &str, label: &str) -> bool {
    *cell.get_or_init(|| {
        let on = flag_on(std::env::var_os(var).as_deref());
        tracing::info!(on, "perf: {label} ({var})");
        on
    })
}

/// Whether a flag's value leaves its optimization on: unset, or anything but
/// `0` / `off`. The value is trimmed first: `set CLANCY_OPT_COPY_BATCH=0 ` in a
/// `.cmd` keeps the space, and the switch must still turn the path off.
fn flag_on(value: Option<&std::ffi::OsStr>) -> bool {
    value
        .and_then(|v| v.to_str())
        .map(str::trim)
        .is_none_or(|v| v != "0" && !v.eq_ignore_ascii_case("off"))
}

/// The title's threads that record command lists run at least at the
/// priority of its highest job threads (`CLANCY_RECORD_PRIORITY`, on by
/// default, `0` turns it off; `crate::list` `raise_recording_thread`). On the console the
/// title keeps them on cores of their own; here they share the host's
/// cores with the job threads, which the title runs a step higher and
/// which then take the processor from them while a frame's recording
/// waits. Never lowers a priority.
#[inline]
pub(crate) fn record_priority() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "CLANCY_RECORD_PRIORITY", "the title's recording threads run as high as its job threads")
}

/// The sampler's secondary LOD bias (the upscaler's, word 12 of the
/// console description) summed into the host bias
/// (`CLANCY_SECONDARY_BIAS`, on by default, `0` turns it off for A/B).
/// The title writes it so an upscaled frame samples the mip it asked
/// for; dropping it samples ~1.58 mip coarser at FSR Quality, which
/// is the blurry ground. Ported from the larp 4.7 / vodka-rdna
/// launchers, where it is default ON.
#[inline]
pub(crate) fn secondary_bias() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "CLANCY_SECONDARY_BIAS", "sampler secondary (upscaler) LOD bias summed")
}

#[inline]
pub(crate) fn fast_heap_tables() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "CLANCY_FAST_HEAP_TABLES", "fast heap table cache")
}

#[inline]
pub(crate) fn opt_copy_batch() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "CLANCY_OPT_COPY_BATCH", "copy-upload batching & coalescing")
}

#[inline]
pub(crate) fn opt_view_mirror() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "CLANCY_OPT_VIEW_MIRROR", "descriptor view mirror fast path")
}

#[inline]
pub(crate) fn opt_list_reuse() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "CLANCY_OPT_LIST_REUSE", "command-list reset/recycle fast path")
}

#[inline]
pub(crate) fn opt_release_held() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(
        &ON,
        "CLANCY_OPT_RELEASE_HELD",
        "non-blocking release_held + bounded COM reaper",
    )
}

/// The title's graphics heap fed straight into card memory the CPU maps
/// (`CLANCY_FED_MAPPED`, on unless `0` / `off`): where the host has
/// CPU-visible card heaps (`GPUUploadHeapSupported`, a large BAR), the fed
/// heap's card buffer lies in one, and an announcement's bytes go from
/// title memory into it at once (`crate::heapfeed`), with no copy on the
/// copy queue and no host queue waiting for one. Elsewhere the copies stay.
/// Measured on an RX 7800 XT, the first two minutes in the world, three
/// runs without and two with, same scene: median the same (29.7-29.95 ms
/// against 29.55-29.77), P95 37.3-39.2 against 36.6 ms, P99 45.7-53.6
/// against 43.3-44.4 ms, frames over 50 ms 15-23 against 14; preparing
/// 2.4 against 1.4 ms a frame; working set 0.4 GB less, card memory
/// 70 MB more; captures the same.
#[inline]
pub(crate) fn fed_mapped() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        // CLANCY_FED_GPU_UPLOAD is the larp 4.7 name for the same mechanism.
        let asked = std::env::var_os("CLANCY_FED_MAPPED")
            .or_else(|| std::env::var_os("CLANCY_FED_GPU_UPLOAD"));
        let on = flag_on(asked.as_deref());
        tracing::info!(on, "perf: the fed graphics heap in card memory the CPU maps (CLANCY_FED_MAPPED / CLANCY_FED_GPU_UPLOAD)");
        on
    })
}

/// Opt-in (`CLANCY_GEOMETRY_WHOLE=1`, from larp 4.7): streamed geometry's
/// buffers committed whole rather than mapped tile by tile, where the card
/// has room. A mapping is an operation on the graphics queue that the copy
/// queue then waits for, so a piece taken or given back stalls both queues
/// while the title streams a new part of the map in.
#[inline]
pub(crate) fn geometry_whole() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("CLANCY_GEOMETRY_WHOLE")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true"));
        tracing::info!(on, "perf: streamed geometry committed whole (CLANCY_GEOMETRY_WHOLE)");
        on
    })
}

/// Opt-in (`CLANCY_POOL_NATIVE=1`, the vodka/rdna semantics): the stream
/// budget scales only the title's category budgets, and its total pool
/// budget stays native (`crate::pager` `lower_budget`). The pool also
/// admits loads the category fit cannot thin (geometry, material and LOD
/// the title must have); a lowered pool refuses those dry while driving,
/// where no loan runs, and they retry behind the geometry already in.
/// The categories still hold mip admission to the asked target.
#[inline]
pub(crate) fn pool_native() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("CLANCY_POOL_NATIVE")
            .is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on") || v.eq_ignore_ascii_case("true"));
        tracing::info!(on, "perf: native total pool, categories only scaled (CLANCY_POOL_NATIVE)");
        on
    })
}

/// The card memory budget, in bytes, from which [`geometry_whole`] is worth
/// it. larp 4.7 uses 16 GiB of adapter memory; the RX 9070's DXGI budget is
/// ~15.4 GB on a 16 GB card, so the budget gate is 15 GiB.
pub(crate) const GEOMETRY_WHOLE_BUDGET: u64 = 15 << 30;

/// Fed-heap staging copy coalescing (`CLANCY_HEAP_COALESCE`, from larp 4.7):
/// on as the fork already coalesced contiguous arena copies; `=0` turns it
/// off for A/B.
#[inline]
pub(crate) fn heap_coalesce() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "CLANCY_HEAP_COALESCE", "fed graphics heap staging copy coalescing")
}

/// Whether to install the title's native fence wait detour on supported builds.
pub fn opt_fence_wait() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    env_bool(&ON, "CLANCY_OPT_FENCE_WAIT", "title fence wait")
}

/// Buffer objects' and taken buffers' copies in card memory the CPU maps,
/// written at the title's events (`CLANCY_BUFOBJ_MAPPED`, on unless `0` /
/// `off`; `crate::shadow` `upload_mapped_for`): no upload memory, no copy
/// on the copy queue, no host queue waiting for one. Where the host has no
/// such memory the copies stay. Measured on an RX 7800 XT, the first two
/// minutes in the world (10/12): the card idle behind the copy queue 0.33
/// -> 0.003 ms a frame, preparing 1.65 -> 1.22 ms a frame; at 1280x720 fps
/// 37.70-38.22 against 38.66-39.83, P99 41.6-42.3 against 37.9-39.9; at
/// 2560x1440 median 34.1-34.9 against 33.5-33.6 ms; debug layer clean,
/// captures the same; ~700 MB of card memory.
#[inline]
pub(crate) fn bufobj_mapped() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = flag_on(std::env::var_os("CLANCY_BUFOBJ_MAPPED").as_deref());
        tracing::info!(
            on,
            "perf: buffer objects' and taken buffers' copies in card memory the CPU maps (CLANCY_BUFOBJ_MAPPED)"
        );
        on
    })
}

/// Off by default (`CLANCY_OPT_SKIP_UNTOUCHED_LISTS=1` turns it on): on the
/// standard script on an RX 7800 XT, the first two minutes in the world ran at
/// 39.1 to 40.6 ms a frame with it and 35.5 to 36.4 ms without, in the same
/// scene (6,200 to 6,900 draws a frame); 1.3.2 ran at 36.0 to 38.4 ms there.
#[inline]
pub(crate) fn opt_skip_untouched_lists() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = opt_in_asked(std::env::var_os("CLANCY_OPT_SKIP_UNTOUCHED_LISTS").as_deref());
        tracing::info!(on, "perf: skip submitting untouched title command lists (CLANCY_OPT_SKIP_UNTOUCHED_LISTS)");
        on
    })
}

/// An opt-in flag's value: on only with `1` or `on` (trimmed, any case);
/// unset or anything else leaves the optimization off.
fn opt_in_asked(value: Option<&std::ffi::OsStr>) -> bool {
    value.and_then(|v| v.to_str()).map(str::trim).is_some_and(|v| v == "1" || v.eq_ignore_ascii_case("on"))
}

/// Texture events' upload arenas (`crate::texevents`), opt-in
/// (`CLANCY_UPLOAD_ARENA_SHARED=1` or `on`; ported from the vodka
/// launcher, where it is on by default — here off until measured):
/// one thread makes the next arena while the others short of room wait
/// for it (bounded), and arenas made and not needed are kept as spares
/// for the next cut short of room. Off: every thread short of room
/// makes an arena of its own and all but one are let go, as before.
#[inline]
pub(crate) fn upload_arena_shared() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = opt_in_asked(std::env::var_os("CLANCY_UPLOAD_ARENA_SHARED").as_deref());
        tracing::info!(on, "perf: shared texture upload arenas (CLANCY_UPLOAD_ARENA_SHARED)");
        on
    })
}

/// Refill spare upload arenas in the background once a quarter of the
/// arena is used (`crate::texevents` `make_ahead`), opt-in
/// (`CLANCY_UPLOAD_ARENA_AHEAD=1` or `on`). Inert without
/// [`upload_arena_shared`]: spares are only kept and taken there.
#[inline]
pub(crate) fn upload_arena_ahead() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = opt_in_asked(std::env::var_os("CLANCY_UPLOAD_ARENA_AHEAD").as_deref());
        tracing::info!(on, "perf: background texture upload arena refill (CLANCY_UPLOAD_ARENA_AHEAD)");
        on
    })
}

/// GPU detiling of streamed BC mips (`crate::detile_gpu`), opt-in
/// (`CLANCY_GPU_DETILE=1` or `on`; ported from the vodka launcher,
/// where it is on by default — here off until measured): an eligible
/// mip's raw tiled bytes are detiled by a compute pass into a scratch
/// arena instead of by the CPU worker, and the drain copies from
/// there. Every refusal (flag off, ineligible layout, no pass, no
/// scratch room) falls back to the CPU detile.
#[inline]
pub(crate) fn gpu_detile() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = opt_in_asked(std::env::var_os("CLANCY_GPU_DETILE").as_deref());
        tracing::info!(on, "perf: GPU detile of streamed mips (CLANCY_GPU_DETILE)");
        on
    })
}

/// Bounded upload heap reserve (`crate::heaps`), opt-in
/// (`CLANCY_UPLOAD_HEAP_RETAIN=1` or `on`; ported from the vodka
/// launcher, where it is on by default — here off until measured):
/// empty upload heaps are kept across bursts up to a byte cap, trimmed
/// once a second under memory pressure or after idle time. Off: one
/// spare per kind, as before.
#[inline]
pub(crate) fn upload_heap_retain() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = opt_in_asked(std::env::var_os("CLANCY_UPLOAD_HEAP_RETAIN").as_deref());
        tracing::info!(on, "perf: bounded upload heap reserve (CLANCY_UPLOAD_HEAP_RETAIN)");
        on
    })
}

/// One heap creation per kind at a time (`crate::heaps`), opt-in
/// (`CLANCY_HEAP_GROW_ONE=1` or `on`; ported from the vodka launcher,
/// where it is on by default — here off until measured): misses of a
/// kind serialize and recheck for room, and upload heaps are made ahead
/// in the background when room runs low. Off: two takes short of room
/// can make a heap each, as before.
#[inline]
pub(crate) fn heap_grow_one() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = opt_in_asked(std::env::var_os("CLANCY_HEAP_GROW_ONE").as_deref());
        tracing::info!(on, "perf: one heap creation per kind at a time, upload heaps ahead (CLANCY_HEAP_GROW_ONE)");
        on
    })
}

/// Views start at the first level with bytes (`crate::texevents`),
/// opt-in (`CLANCY_FILLED_LEVELS=1` or `on`; ported from the vodka
/// launcher, where it is on by default — here off until Diego's visual
/// A/B): a placed texture whose finer levels were not there shows from
/// the first level whose bytes were, its slots remade when that level
/// changes, and its memory re-read as levels arrive. Anti-pop-in/black.
#[inline]
pub(crate) fn filled_levels() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = opt_in_asked(std::env::var_os("CLANCY_FILLED_LEVELS").as_deref());
        tracing::info!(on, "perf: views start at the first level whose bytes are there (CLANCY_FILLED_LEVELS)");
        on
    })
}

/// Host textures made ahead of the drain (`crate::mips`,
/// `crate::texevents` `Early`), opt-in (`CLANCY_EARLY_TEXTURES=1` or
/// `on`; ported from the vodka launcher, where it is on by default —
/// here off until measured): a dedicated thread makes queued mip
/// textures early, bounded by undrained count, so the drain does not
/// pay creation inline.
#[inline]
pub(crate) fn early_textures() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = opt_in_asked(std::env::var_os("CLANCY_EARLY_TEXTURES").as_deref());
        tracing::info!(on, "perf: host textures made ahead of the drain (CLANCY_EARLY_TEXTURES)");
        on
    })
}

/// Mip read buffers from a pool of reused blocks (`crate::mips`
/// `Memory::for_read`), opt-in (`CLANCY_MIPS_READ_POOL=1` or `on`;
/// ported from larp 4.7 `LARP_MIPS_READ_POOL`, where it is on by
/// default -- here off until measured): a read's transient buffer
/// takes a power-of-two block an earlier buffer gave back instead of
/// allocating and zeroing megabytes on the read's thread (14 ms in
/// one frame of a 4.7 trace, under the handles' lock). Reused blocks
/// are not cleared: the storage queue writes every byte of a
/// request's destination, those its decode does not reach as zeros
/// (`clancy_hle` dstorage `into_destination`), and a buffer is read
/// only once every byte of it has landed from requests that did not
/// fail. Off: zeroed bytes of their own, freed at the end, as before.
#[inline]
pub(crate) fn mips_read_pool() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = opt_in_asked(std::env::var_os("CLANCY_MIPS_READ_POOL").as_deref());
        tracing::info!(on, "perf: pooled mip read buffers (CLANCY_MIPS_READ_POOL)");
        on
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn skipping_untouched_lists_is_off_unless_asked() {
        use super::opt_in_asked;
        use std::ffi::OsStr;
        assert!(!opt_in_asked(None));
        for v in ["", "0", "off", "yes", "2", "true"] {
            assert!(!opt_in_asked(Some(OsStr::new(v))), "{v:?}");
        }
        for v in ["1", " on ", "ON"] {
            assert!(opt_in_asked(Some(OsStr::new(v))), "{v:?}");
        }
    }

    #[test]
    fn the_mip_read_pool_is_off_unless_asked() {
        use super::opt_in_asked;
        use std::ffi::OsStr;
        assert!(!opt_in_asked(None));
        for v in ["", "0", "off", "yes", "2", "true"] {
            assert!(!opt_in_asked(Some(OsStr::new(v))), "{v:?}");
        }
        for v in ["1", " on ", "ON"] {
            assert!(opt_in_asked(Some(OsStr::new(v))), "{v:?}");
        }
    }

    use super::flag_on;
    use std::ffi::OsStr;

    #[test]
    fn unset_or_other_values_leave_the_optimization_on() {
        assert!(flag_on(None));
        assert!(flag_on(Some(OsStr::new("1"))));
        assert!(flag_on(Some(OsStr::new("on"))));
        assert!(flag_on(Some(OsStr::new(""))));
    }

    #[test]
    fn zero_or_off_turn_it_off_even_with_spaces() {
        for v in ["0", "off", "OFF", "Off", "0 ", " 0", "off ", "\t0\r\n"] {
            assert!(
                !flag_on(Some(OsStr::new(v))),
                "{v:?} should turn the flag off"
            );
        }
    }
}
