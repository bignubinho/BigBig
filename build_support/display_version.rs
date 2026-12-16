// The BIGBIG display version, shared by the two build scripts that
// stamp it (`apps/clancy/build.rs`, `crates/clancy-gpu/build.rs`):
// `BIGBIG_DISPLAY_VERSION` at build time, else the first token of
// `CLANCY_RELEASE_VERSION`, else the repo's `BIGBIG_VERSION` file.
// The workspace/Cargo version is the upstream base and must not
// become the visible BIGBIG name. One copy only: the two scripts
// used to duplicate this, fallback included, and drifted.
//
// Included with `include!` from both build scripts (build scripts
// share no crate); paths are relative to each including script,
// both two levels under the repo root.

/// The fallback when no source names a valid version: the current
/// release, updated at each version bump (it was a stale `V2.1` in
/// both copies before this file existed).
const FALLBACK: &str = "V3.18";

fn valid_display_version(v: &str) -> Option<String> {
    let v = v.trim().split_whitespace().next().unwrap_or_default();
    let rest = v.strip_prefix('V')?;
    let mut parts = rest.split('.');
    let major = parts.next().filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))?;
    let minor = parts.next().filter(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))?;
    parts.next().is_none().then(|| format!("V{major}.{minor}"))
}

fn display_version() {
    println!("cargo:rerun-if-env-changed=BIGBIG_DISPLAY_VERSION");
    println!("cargo:rerun-if-env-changed=CLANCY_RELEASE_VERSION");
    println!("cargo:rerun-if-changed=../../BIGBIG_VERSION");
    println!("cargo:rerun-if-changed=../../build_support/display_version.rs");
    let version = std::env::var("BIGBIG_DISPLAY_VERSION").ok().and_then(|v| valid_display_version(&v))
        .or_else(|| std::env::var("CLANCY_RELEASE_VERSION").ok().and_then(|v| valid_display_version(&v)))
        .or_else(|| std::fs::read_to_string("../../BIGBIG_VERSION").ok().and_then(|v| valid_display_version(&v)))
        .unwrap_or_else(|| FALLBACK.to_owned());
    println!("cargo:rustc-env=BIGBIG_DISPLAY_VERSION_BUILT={version}");
}
