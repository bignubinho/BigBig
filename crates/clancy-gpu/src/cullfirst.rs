//! The title's culling on the card never runs without its pipelines
//! (`CLANCY_CULL_FIRST`, on; `=0` or `=off` disables it). Ported from the
//! vodka launcher's `cullfirst` (itself from DILIH's `DILIH_CULL_FIRST`).
//!
//! Each frame the title builds a depth pyramid (`CS_InitDepthPyramid3x3`,
//! `CS_DepthPyramid2`/`4`, `PS_DownsampleMinDepth`), resets its counts
//! (`CS_InitBatchCullDispatchArgs`, `CS_BatchCullInitArgs`,
//! `CS_InitTotalCulledMeshlets`, `CS_ClearCulledMeshletOffsets`,
//! `CS_AllocBatchCSCullOutput`) and culls (`CS_BatchCullMeshlets` and its
//! forms, `CS_Prop_`/`Tree_`/`Grass_`/`Slod_`/`Simple_BatchCull`,
//! `CS_Visibility`, `CS_CullMaskPass`) into the counts its indirect mesh
//! dispatches read. One of them dropped leaves those draws with another
//! frame's counts: trees and objects flicker in and out. So a pipeline with
//! one of these programs is waited for however long it takes to make, and
//! `CLANCY_SKIP_PIPELINES` does not skip it. The lit-window emissives
//! cull (`CS_DistanceWindowEmissivesCulling`) is in the chain too: its
//! writes are what later passes read to light the windows, so a dropped
//! or skipped dispatch leaves them flickering on stale counts (the
//! larp-amd amd-4.7.4 window-flicker class). As a compute dispatch it
//! already counted as lasting; the chain adds the full wait however
//! long and the `CLANCY_SKIP_PIPELINES` exemption.

use std::sync::OnceLock;

/// The program name a shader container carries (`group:Name_hash`, ending
/// in `_Wrapped` in the container), as DILIH reads it.
pub(crate) fn program_name(container: &[u8]) -> Option<&str> {
    const END: &[u8] = b"_Wrapped";
    let at = container.windows(END.len()).position(|w| w == END)?;
    let start = container[..at]
        .iter()
        .rposition(|&b| !(b.is_ascii_alphanumeric() || b == b'_' || b == b':'))
        .map_or(0, |i| i + 1);
    (at - start >= 4).then(|| std::str::from_utf8(&container[start..at]).ok()).flatten()
}

/// A program name without its group (`group:`) and its hash suffix (`_445ed429`).
fn bare(name: &str) -> &str {
    let name = name.rsplit(':').next().unwrap_or(name);
    match name.rsplit_once('_') {
        Some((head, tail)) if tail.len() == 8 && tail.bytes().all(|b| b.is_ascii_hexdigit()) => head,
        _ => name,
    }
}

/// Whether the program named `name` builds the depth pyramid, resets the
/// culling's counts or culls (DILIH's `Role::chain`).
pub(crate) fn in_chain(name: &str) -> bool {
    in_chain_with(name, extra_on())
}

/// [`in_chain`] with the opt-in extension decided by the caller (the
/// pure form the tests pin): `extra` adds the two culls the chain
/// missed (`CS_CullWaterPatchesUsingCalmingInfo`,
/// `CS_RayBudgeting_Cull_RayBinning`) -- a dropped dispatch of either
/// leaves the water/ray counts stale for a frame or more, the same
/// flicker class the window cull was added for. Opt-in
/// (`CLANCY_CULL_FIRST_EXTRA=1`, off) because the full wait can cost
/// a hitch: A/B one factor at a time before any default.
fn in_chain_with(name: &str, extra: bool) -> bool {
    let n = bare(name);
    let has = |s: &str| n.contains(s);
    has("DepthPyramid")
        || has("DownsampleMinDepth")
        || has("HiZ")
        || has("Hiz")
        || has("BatchCull")
        || has("CullMeshlets")
        || has("CulledMeshlet")
        || has("BatchCSCull")
        || has("BatchNoCull")
        || has("CullMaskPass")
        || has("WindowEmissivesCulling")
        || n == "CS_Visibility"
        || (extra && (has("CullWaterPatches") || has("RayBudgeting_Cull")))
}

/// `CLANCY_CULL_FIRST_EXTRA` (opt-in, off): the two extra culls of
/// [`in_chain_with`] join the chain. Runtime-only in the manifest.
fn extra_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = clancy_core::switch::flag("CLANCY_CULL_FIRST_EXTRA", false);
        tracing::info!(on, "culling: the water/ray-binning culls join the chain (CLANCY_CULL_FIRST_EXTRA)");
        on
    })
}

/// Whether a program outside the chain still looks like a cull (its
/// name says `Cull`, `Visibility` or `Window`): the hole in the
/// chain's name list, made visible instead of silent. The known
/// consumers (`CS_WindowEmissives`) are suspects by this rule on
/// purpose -- one log line a name, and the reader judges.
fn suspect(name: &str) -> bool {
    let n = bare(name);
    !in_chain_with(name, true)
        && (n.contains("Cull") || n.contains("Visibility") || n.contains("Window"))
}

/// V4.19 (`CLANCY_CULL_SUSPECT_STATS=1`, opt-in,
/// runtime-only): suspect pipeline descriptions counted
/// per name (bounded: 64 names), a summary line every
/// 512 suspect descriptions. Counting only: no program
/// joins the chain from this. If a producer suspect is
/// described often and flickers, a named flag is the
/// next step, judged one name at a time.
fn note_suspect_stats(name: &str) {
    if !crate::perf_flags::cull_suspect_stats() {
        return;
    }
    static COUNTS: std::sync::LazyLock<std::sync::Mutex<(u64, std::collections::HashMap<String, u64>)>> =
        std::sync::LazyLock::new(|| std::sync::Mutex::new((0, std::collections::HashMap::new())));
    if let Ok(mut counts) = COUNTS.lock() {
        counts.0 += 1;
        if counts.1.len() < 64 || counts.1.contains_key(name) {
            *counts.1.entry(name.to_owned()).or_default() += 1;
        }
        if counts.0 % 512 == 0 {
            let mut top: Vec<(&String, &u64)> = counts.1.iter().collect();
            top.sort_by(|a, b| b.1.cmp(a.1));
            let shown: Vec<String> = top.iter().take(8).map(|(n, c)| format!("{n}={c}")).collect();
            tracing::info!(
                total = counts.0,
                names = counts.1.len(),
                top = %shown.join(" "),
                "cull suspect v1: descriptions of cull-shaped programs outside the chain"
            );
        }
    }
}

/// A suspect name said once a session (bounded: the first 64 names).
fn note_suspect(name: &str) {
    static SAID: std::sync::LazyLock<std::sync::Mutex<std::collections::HashSet<String>>> =
        std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashSet::new()));
    if let Ok(mut said) = SAID.lock()
        && said.len() < 64
        && said.insert(name.to_owned())
    {
        tracing::warn!(
            program = name,
            "culling: a program that looks like a cull is outside the cull-first chain;              if its dispatch drops, its counts stay stale (CLANCY_CULL_FIRST)"
        );
    }
}

/// Whether a `stage` shader with `container` is part of the culling chain
/// (compute and pixel programs only, as DILIH).
pub(crate) fn of_container(stage: &str, container: &[u8]) -> bool {
    if !matches!(stage, "compute" | "pixel") {
        return false;
    }
    let Some(name) = program_name(container) else { return false };
    if in_chain(name) {
        return true;
    }
    if suspect(name) {
        note_suspect(name);
        note_suspect_stats(name);
    }
    false
}

/// Whether `name` is the lit-window emissives cull itself
/// (`CS_DistanceWindowEmissivesCulling`), the producer whose writes
/// the window passes read. The consumer (`CS_WindowEmissives`) and
/// the distant-window pixel programs are not it. Pure.
pub(crate) fn is_window_cull_name(name: &str) -> bool {
    bare(name).contains("WindowEmissivesCulling")
}

/// Whether a `stage` shader with `container` is the lit-window
/// emissives cull compute program (V4.29 night window barrier,
/// Bogdy 2.6.0 idea, our own code). Deliberately NOT gated by
/// [`on`]: the barrier has its own switch
/// (`CLANCY_NIGHT_WINDOW_BARRIER`), so turning the cull-first chain
/// off must not silently turn the ordering off, nor the reverse.
pub(crate) fn is_window_cull(stage: &str, container: &[u8]) -> bool {
    stage == "compute"
        && program_name(container).is_some_and(is_window_cull_name)
}

/// `CLANCY_CULL_FIRST` (on by default; `0` / `off` disables it).
pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = clancy_core::switch::flag("CLANCY_CULL_FIRST", true);
        tracing::info!(on, "culling: the title's culling chain waits for its pipelines and is never skipped (CLANCY_CULL_FIRST)");
        on
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_read_from_the_container() {
        assert_eq!(
            program_name(b"\0\x01billboard_nobump:CS_RaytracingResolve_a56bfb9c_Wrapped\0"),
            Some("billboard_nobump:CS_RaytracingResolve_a56bfb9c")
        );
        assert_eq!(program_name(b"nothing here"), None);
    }

    #[test]
    fn the_chain_is_known_by_name() {
        for n in [
            "g:CS_InitDepthPyramid3x3_0123abcd",
            "CS_DepthPyramid4",
            "PS_DownsampleMinDepth",
            "CS_InitBatchCullDispatchArgs",
            "CS_BatchCullInitArgs",
            "CS_InitTotalCulledMeshlets",
            "CS_ClearCulledMeshletOffsets",
            "CS_AllocBatchCSCullOutput",
            "x:CS_BatchCullMeshlets_Prev_deadbeef",
            "CS_Tree_BatchCull",
            "CS_Visibility",
            "CS_CullMaskPass",
            "CS_DistanceWindowEmissivesCulling_0123abcd",
        ] {
            assert!(in_chain(n), "{n}");
        }
        for n in ["CS_LodBlend", "CS_RaytracingResolve", "PS_Visibility2", "CS_Tonemap_0123abcd", "CS_WindowEmissives"] {
            assert!(!in_chain(n), "{n}");
        }
        assert!(of_container("compute", b"a:CS_Tree_BatchCull_0123abcd_Wrapped"));
        assert!(!of_container("vertex", b"a:CS_Tree_BatchCull_0123abcd_Wrapped"));
    }

    #[test]
    fn the_extra_culls_join_only_when_asked_and_suspects_are_named() {
        for n in ["CS_CullWaterPatchesUsingCalmingInfo", "g:CS_RayBudgeting_Cull_RayBinning_0123abcd"] {
            assert!(!in_chain_with(n, false), "{n} joined without the flag");
            assert!(in_chain_with(n, true), "{n} did not join with the flag");
            // Covered by the extension, so not a suspect either way.
            assert!(!suspect(n), "{n}");
        }
        // Outside the chain but cull-shaped: named once, never waited.
        for n in ["CS_WindowEmissives", "PS_Visibility2", "CS_SomeNewCullPass"] {
            assert!(suspect(n), "{n}");
            assert!(!in_chain_with(n, true), "{n}");
        }
        for n in ["CS_Tonemap", "CS_BatchCullMeshlets", "CS_Visibility"] {
            assert!(!suspect(n), "{n}");
        }
    }

    #[test]
    fn the_window_cull_is_known_by_name_alone() {
        // V4.29: the producer only, by name, compute only; the
        // consumers that read its writes are not it.
        assert!(is_window_cull_name("CS_DistanceWindowEmissivesCulling_0123abcd"));
        assert!(is_window_cull_name("g:CS_DistanceWindowEmissivesCulling_0123abcd"));
        for n in ["CS_WindowEmissives", "PS_DistantWindowEmissives", "PS_DistantWindowEmissivesDeferred", "CS_BatchCullMeshlets"] {
            assert!(!is_window_cull_name(n), "{n}");
        }
        assert!(is_window_cull("compute", b"a:CS_DistanceWindowEmissivesCulling_0123abcd_Wrapped"));
        assert!(!is_window_cull("pixel", b"a:CS_DistanceWindowEmissivesCulling_0123abcd_Wrapped"));
        assert!(!is_window_cull("compute", b"a:CS_WindowEmissives_0123abcd_Wrapped"));
        assert!(!is_window_cull("compute", b"nothing here"));
    }
}
