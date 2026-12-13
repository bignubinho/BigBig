//! The BIGBIG version Diego sees. This is deliberately separate from the
//! workspace/Cargo version, which names the upstream base (`1.8.3`) and is
//! only internal traceability.

/// `V<major>.<minor>`, stamped by `build.rs` from the deploy environment or
/// the repo's `BIGBIG_VERSION` file.
pub(crate) const DISPLAY_VERSION: &str = env!("BIGBIG_DISPLAY_VERSION_BUILT");

/// The label used by the F9 panels and the window caption.
pub(crate) const LABEL: &str = concat!("BIGBIG ", env!("BIGBIG_DISPLAY_VERSION_BUILT"));

#[cfg(test)]
mod tests {
    #[test]
    fn the_visible_version_is_bigbigs_not_the_upstream_base() {
        assert!(super::DISPLAY_VERSION.starts_with('V'));
        assert_ne!(super::DISPLAY_VERSION, env!("CARGO_PKG_VERSION"));
        assert_eq!(super::LABEL, format!("BIGBIG {}", super::DISPLAY_VERSION));
        assert!(!super::LABEL.contains("1.8.3"));
    }
}
