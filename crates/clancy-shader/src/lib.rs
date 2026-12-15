//! Xbox Series shaders to host shaders.
//!
//! An Xbox Series shader is a standard DXBC container ([`dxbc`]). Its `DXIL`
//! part ([`dxil`]) may carry Xbox additions around the LLVM bitcode: an
//! `XDAT` table before it indexing blobs after it, among them `xbop`
//! (compiler options) and the zlib-compressed GFX10 code. The bitcode may use
//! console-only intrinsics, so the GFX10 code is translated in general.

pub mod bvh;
pub mod dxbc;
pub mod dxil;
pub mod emit;
pub mod gfx10;
pub mod io;
pub mod ir;
pub mod native;
pub mod resource;
pub mod spill;
pub mod structure;

pub use dxbc::{Container, FourCC, Part};
pub use dxil::{DxilProgram, ShaderKind, XboxExtras};
pub use native::{
    HwStage, NativeProgram, ResourceType, RootParam, RootType, UsedResource, native_programs,
};

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum ShaderError {
    #[error("not a DXBC container")]
    NotDxbc,
    #[error("malformed shader: {0}")]
    Malformed(&'static str),
    #[error("GFX10 code at {offset:#x}: {reason}")]
    Isa { offset: usize, reason: &'static str },
    /// Valid code the translator cannot handle yet: an opcode name or a construct.
    #[error("GFX10 code at {offset:#x}: {what} is not supported")]
    Unsupported { offset: usize, what: &'static str },
}

/// Subsystem sources included per-program via [`emit::rules_for`] rather than
/// hashing them into every shader's global key (`emit/rayquery.rs` and
/// `emit/sites/plan.rs` for inline ray-query sites, `emit/alike.rs` for
/// `by_hash::ALIKE`, `emit/own_bits.rs` for wave64 CS > 32 threads on wave32
/// hosts, `emit/bitcode/pairs.rs` for `Rule::LanePairs`, `emit/intersect.rs`
/// for BVH ray-intersection opcodes, `emit/lower/perm.rs` for `v_perm_b32` /
/// `v_movrel*`, and `emit/counted.rs` for shaders with backward branches).
pub(crate) const SCOPED_ALIKE: &str = include_str!("emit/alike.rs");
pub(crate) const SCOPED_OWN_BITS: &str = include_str!("emit/own_bits.rs");
pub(crate) const SCOPED_RAYQUERY: &str = include_str!("emit/rayquery.rs");
pub(crate) const SCOPED_SITES_PLAN: &str = include_str!("emit/sites/plan.rs");
pub(crate) const SCOPED_PAIRS: &str = include_str!("emit/bitcode/pairs.rs");
pub(crate) const SCOPED_INTERSECT: &str = include_str!("emit/intersect.rs");
pub(crate) const SCOPED_PERM: &str = include_str!("emit/lower/perm.rs");
pub(crate) const SCOPED_COUNTED: &str = include_str!("emit/counted.rs");

/// The translator's core sources, by which translations kept on disk tell
/// whether this translator made them (`clancy-gpu` `shader_cache`): a
/// rebuild that changed no file here keeps them (the fork clancy-amd,
/// 4436f8f1).
///
/// Excluded here (all verified in `tests/sources.rs`):
/// - Data files of rules by hash (`emit/by_hash/*.rs`, `emit/sites/table.rs`):
///   keyed per program via [`emit::rules_for`].
/// - Scoped subsystem implementations ([`scoped_sources`]): keyed per matching
///   program inside [`emit::rules_for`].
/// - Auxiliary/test/non-translator sources ([`aux_sources`]): never executed
///   by [`emit::translate`] or [`emit::translate_quad_masked`].
pub fn sources() -> &'static [&'static str] {
    &[
        include_str!("bvh.rs"),
        include_str!("dxbc.rs"),
        include_str!("dxil.rs"),
        include_str!("emit/bitcode.rs"),
        include_str!("emit/bitcode/opt.rs"),
        include_str!("emit/by_hash.rs"),
        include_str!("emit/container.rs"),
        include_str!("emit/f16native.rs"),
        include_str!("emit/halves.rs"),
        include_str!("emit/key.rs"),
        include_str!("emit/lower.rs"),
        include_str!("emit/made.rs"),
        include_str!("emit/mod.rs"),
        include_str!("emit/sampler.rs"),
        include_str!("emit/shader.rs"),
        include_str!("emit/sites.rs"),
        include_str!("emit/threading.rs"),
        include_str!("emit/wave.rs"),
        include_str!("gfx10/fields.rs"),
        include_str!("gfx10/mod.rs"),
        include_str!("gfx10/opcodes.rs"),
        include_str!("gfx10/sp3.rs"),
        include_str!("io.rs"),
        include_str!("ir.rs"),
        include_str!("lib.rs"),
        include_str!("native.rs"),
        include_str!("resource.rs"),
        include_str!("spill.rs"),
        include_str!("structure.rs"),
    ]
}

/// Optional translation subsystems hashed per-program in [`emit::rules_for`]
/// rather than globally in [`sources`].
pub fn scoped_sources() -> &'static [&'static str] {
    &[
        SCOPED_ALIKE,
        SCOPED_OWN_BITS,
        SCOPED_RAYQUERY,
        SCOPED_SITES_PLAN,
        SCOPED_PAIRS,
        SCOPED_INTERSECT,
        SCOPED_PERM,
        SCOPED_COUNTED,
    ]
}

/// The data files of the rules by hash (`emit/by_hash/*.rs` and
/// `emit/sites/table.rs`), for identities that skip the per-program
/// keys ([`emit::rules_for`]) and so must hash them whole: the warm
/// manifest in `clancy-gpu`, which passes a pipeline over without
/// describing it. Every file [`sources`] excludes as a data entry.
pub fn rule_sources() -> &'static [&'static str] {
    &[
        include_str!("emit/by_hash/alike.rs"),
        include_str!("emit/by_hash/batched_lane_reads.rs"),
        include_str!("emit/by_hash/bounded_scalar_reads.rs"),
        include_str!("emit/by_hash/chosen_samplers.rs"),
        include_str!("emit/by_hash/code.rs"),
        include_str!("emit/by_hash/counted_views.rs"),
        include_str!("emit/by_hash/defrag_scan.rs"),
        include_str!("emit/by_hash/exchanged_adds.rs"),
        include_str!("emit/by_hash/fog_tile_bounds.rs"),
        include_str!("emit/by_hash/half_wave_lds.rs"),
        include_str!("emit/by_hash/idle_lds_reads.rs"),
        include_str!("emit/by_hash/ordered_views.rs"),
        include_str!("emit/by_hash/own_barriers.rs"),
        include_str!("emit/by_hash/rounded_point_samples.rs"),
        include_str!("emit/by_hash/rules.rs"),
        include_str!("emit/by_hash/stripped_gone.rs"),
        include_str!("emit/by_hash/whole.rs"),
        include_str!("emit/sites/table.rs"),
    ]
}

/// Crate source files outside shader translation (`emit::translate` /
/// `emit::translate_quad_masked`): offline tests, host D3D12 test runner,
/// DXIL validator wrapper, and the synthetic geometry shader `rect_list_gs`.
pub fn aux_sources() -> &'static [&'static str] {
    &[
        include_str!("emit/buffer_tests.rs"),
        include_str!("emit/host.rs"),
        include_str!("emit/omm.rs"),
        include_str!("emit/omm_bake.rs"),
        include_str!("emit/rect.rs"),
        include_str!("emit/validator.rs"),
    ]
}

/// The switches the translation of a shader reads (`CLANCY_...`): part of
/// what a kept translation was made with.
pub const SWITCHES: &[&str] = &[
    "CLANCY_AMD_WIDEN",
    "CLANCY_BVH_FENCES",
    "CLANCY_COHERENT_VIEWS",
    "CLANCY_DEFER_DISCARDS",
    "CLANCY_HEAP_FIRST_LANE",
    "CLANCY_HEAP_NONUNIFORM",
    "CLANCY_HOST_WAVE",
    "CLANCY_JOIN_EDGES",
    "CLANCY_LOOP_EXIT",
    "CLANCY_LOOP_REPORT",
    "CLANCY_MESH_COUNTS",
    "CLANCY_MESH_EDGE_FLAGS",
    "CLANCY_QUAD_LIVE",
    "CLANCY_SHADER_LOOP_LIMIT",
    "CLANCY_SHADER_OPT",
    "CLANCY_WAVE32_PROGRAMS",
];

/// Switches of the translation added since the 1.7.6 manifest: part of what a kept translation
/// was made with only when set, so that, unset (their default), the host's settings and with them
/// every player's kept translations stay as they were.
pub const LATER_SWITCHES: &[&str] = &[
    "CLANCY_CLAMP_HDR",
    "CLANCY_F16_NATIVE",
    "CLANCY_FAST_FP",
    "CLANCY_MEMORY_40BIT",
    "CLANCY_PROMOTE_BINDINGS",
    "CLANCY_RT_NO_HITS",
    "CLANCY_RT_TMIN",
];
