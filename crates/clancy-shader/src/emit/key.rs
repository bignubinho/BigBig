//! What the shader cache keys a translation on in place of the translator's sources, where a
//! release checked that its translations are what it says (clancy-gpu `shader_cache`).
//!
//! The release tool (`clancy shader-manifest`) translates every shader container of the game
//! (the corpus) once for each host profile it can stand in for, compares each program's output
//! with what the last run made (`translation/<profile>.digests`, kept in the repository, not in
//! the executable), and writes the manifest ([`MANIFEST`]) this crate embeds:
//!
//! - the digest of the translator's sources it translated with ([`sources_digest`]);
//! - the host profiles it translated for, each by its settings ([`host_settings`],
//!   [`host_signature`]);
//! - the programs of the corpus, each with the epoch at which its output (its translation or its
//!   quad mask variant) last changed in any profile, 0 for a program unchanged since the
//!   baseline (the run the manifest's series began with).
//!
//! The cache keys a program on its epoch only where the manifest is for this build's very
//! sources, names this host's settings among its profiles and lists the program; anywhere else
//! it keys on the sources' text as before, so a change no run checked never serves an old
//! translation.
//!
//! Every setting a translation reads that differs between hosts or runs must be in
//! [`host_settings`]: a host whose settings match a profile's is served what that profile was
//! checked for, so a setting missing there lets a host the tool did not stand in for share keys
//! with one it did.

use std::fmt::Write as _;
use std::sync::OnceLock;

/// The manifest as the release tool last wrote it.
pub const MANIFEST: &str = include_str!("../../translation/manifest.txt");

/// The manifest's own encoding, raised when [`Manifest::render`] changes: a manifest of another
/// format verifies nothing.
pub const MANIFEST_FORMAT: u32 = 1;

/// The digest (hex) of every source of this crate the translation can run through: the core
/// sources, the scoped ones and the auxiliary ones (`omm.rs` decides a ray flag), with CRLF read
/// as LF so a checkout's line ends do not count. Broader than what the source-text key takes:
/// an edit anywhere here needs a new run of the release tool before the manifest holds again.
pub fn sources_digest() -> &'static str {
    static DIGEST: OnceLock<String> = OnceLock::new();
    DIGEST.get_or_init(|| {
        let mut hash = blake3::Hasher::new();
        hash.update(b"clancy-shader sources\0");
        for list in [crate::sources(), crate::scoped_sources(), crate::aux_sources()] {
            hash.update(&(list.len() as u64).to_le_bytes());
            for source in list {
                let text = source.replace("\r\n", "\n");
                hash.update(&(text.len() as u64).to_le_bytes());
                hash.update(text.as_bytes());
            }
        }
        hash.finalize().to_hex().to_string()
    })
}

/// The host facts a switch's default follows, for
/// [`canonical_switch_value_for`]: the GPU vendor and generation the device
/// told the translator, Wine, and the widest wave.
#[derive(Clone, Copy)]
struct HostDefaults {
    amd: bool,
    rdna2: bool,
    wine: bool,
    max_wave: u32,
}

/// Canonical cache-key value of a translation switch (`SWITCHES` /
/// `LATER_SWITCHES`, and `CLANCY_HOST_FLOAT` / `CLANCY_NO_LIVE_QUADS`, whose
/// resolved forms are settings of their own in [`host_settings`]).
///
/// `None` is the unset identity: a value that resolves to this host's
/// default -- an explicit off where off is the default, an explicit on
/// where the host defaults on (AMD fences, Windows loop exits, the five
/// `CLANCY_NO_LIVE_QUADS` programs on AMD), a synonym of the default, or a
/// value the switch's parser reads as the default -- keys exactly as unset
/// does, so writing it in a profile never cools a kept translation or a
/// warm blob. A value that changes the translation keys by its resolved
/// form, one spelling per choice (`graphics` and `1`, `0.001` and `1e-3`,
/// a hash list in any order). Where off is not the host's default it keys
/// as `"0"`, never as unset: the warm manifest's identity takes the
/// switches by this value alone, so merging it with unset would serve the
/// default form's blobs for the off form.
///
/// Read after the host device is made, as [`host_settings`] is: the
/// defaults above are the device's.
pub fn canonical_switch_value(name: &str, raw: Option<&std::ffi::OsStr>) -> Option<String> {
    canonical_switch_value_for(
        name,
        raw,
        HostDefaults {
            amd: super::lower::host_is_amd(),
            rdna2: super::lower::host_rdna2(),
            wine: super::on_wine(),
            max_wave: super::lower::host_max_wave(),
        },
    )
}

/// [`canonical_switch_value`] for a host of these defaults.
fn canonical_switch_value_for(
    name: &str,
    raw: Option<&std::ffi::OsStr>,
    host: HostDefaults,
) -> Option<String> {
    let text = raw.map(|v| v.to_string_lossy());
    let value = text.as_deref();
    let trimmed = value.map(str::trim);
    // A `1`/`0` switch whose other values leave the default (`windows_switch`
    // and kin): keyed only where the resolved form is not the default.
    let one_zero = |default: bool| {
        let resolved = match trimmed {
            Some("1") => true,
            Some("0") => false,
            _ => default,
        };
        (resolved != default).then(|| u8::from(resolved).to_string())
    };
    // An on-words switch, off by default.
    let on_words = |words: &[&str]| {
        trimmed
            .is_some_and(|v| words.contains(&v.to_ascii_lowercase().as_str()))
            .then(|| "1".to_owned())
    };
    // A switch only the exact value `1` turns on, off by default.
    let exact_one = || (value == Some("1")).then(|| "1".to_owned());
    match name {
        "CLANCY_AMD_WIDEN" => (trimmed == Some("1")).then(|| "1".to_owned()),
        "CLANCY_BVH_FENCES" => one_zero(host.amd),
        "CLANCY_CLAMP_HDR" | "CLANCY_MEMORY_40BIT" | "CLANCY_MESH_EDGE_FLAGS" => exact_one(),
        "CLANCY_COHERENT_VIEWS" => (trimmed == Some("1")).then(|| "1".to_owned()),
        "CLANCY_DEFER_DISCARDS" | "CLANCY_PROMOTE_BINDINGS" | "CLANCY_RT_NO_HITS" => {
            on_words(&["1", "true", "on"])
        }
        "CLANCY_F16_NATIVE" => (super::f16native::parse(value).0
            == super::f16native::F16Native::Live)
            .then(|| "1".to_owned()),
        "CLANCY_FAST_FP" => value
            .is_some_and(super::lower::parse_fast_fp)
            .then(|| "1".to_owned()),
        "CLANCY_HEAP_FIRST_LANE" => one_zero(host.amd && !host.wine),
        "CLANCY_HEAP_NONUNIFORM" => {
            let forced = super::lower::HEAP_NONUNIFORM_RDNA2;
            let default: Vec<u64> = if host.amd && host.rdna2 {
                forced.to_vec()
            } else {
                Vec::new()
            };
            let mut resolved =
                super::lower::parse_heap_nonuniform(value.unwrap_or_default(), default.clone(), forced);
            resolved.sort_unstable();
            resolved.dedup();
            let mut default = default;
            default.sort_unstable();
            default.dedup();
            (resolved != default).then(|| {
                if resolved.is_empty() {
                    "off".to_owned()
                } else {
                    resolved.iter().map(|h| format!("{h:016x}")).collect::<Vec<_>>().join(",")
                }
            })
        }
        "CLANCY_HOST_FLOAT" => {
            let bits = match trimmed {
                Some("0") => 0,
                Some(v) if v.eq_ignore_ascii_case("off") => 0,
                Some("1") => 0b111,
                Some(v) if v.eq_ignore_ascii_case("on") => 0b111,
                Some(v) => v.parse::<u32>().map_or(0, |b| b & 0b111),
                None => 0,
            };
            (bits != 0).then(|| bits.to_string())
        }
        "CLANCY_HOST_WAVE" => match trimmed.and_then(|v| v.parse::<u32>().ok()) {
            Some(wave) if wave != 0 && wave != host.max_wave => Some(wave.to_string()),
            _ => None,
        },
        "CLANCY_JOIN_EDGES" | "CLANCY_LOOP_EXIT" => one_zero(!host.wine),
        "CLANCY_LOOP_REPORT" => {
            // Any set value but the literal `0` enables it (diagnostics).
            value.is_some_and(|v| v.trim() != "0").then(|| "1".to_owned())
        }
        "CLANCY_MESH_COUNTS" => trimmed
            .is_some_and(|v| v.eq_ignore_ascii_case("exact"))
            .then(|| "exact".to_owned()),
        "CLANCY_NO_LIVE_QUADS" => {
            let amd_windows = host.amd && !host.wine;
            let resolved = super::read_no_live_quads(value).0.key(amd_windows);
            let default = super::NoLiveQuads::ByHost.key(amd_windows);
            (resolved != default).then(|| resolved.unwrap_or_else(|| "0".to_owned()))
        }
        "CLANCY_QUAD_LIVE" => one_zero(true),
        "CLANCY_RT_TMIN" => {
            let t = super::lower::rayquery::parse_rt_tmin(value);
            (t != 0.0).then(|| format!("{:08x}", t.to_bits()))
        }
        "CLANCY_SHADER_LOOP_LIMIT" => {
            let limit = super::parse_loop_limit(value);
            (limit != super::DEFAULT_LOOP_LIMIT).then(|| limit.to_string())
        }
        "CLANCY_SHADER_OPT" => {
            let mask = super::parse_shader_opt(value);
            (mask != super::bitcode::opt::ALL).then(|| mask.to_string())
        }
        "CLANCY_WAVE32_PROGRAMS" => {
            let value = trimmed.unwrap_or_default();
            if value.starts_with('@') {
                // A file of hashes: the caches key the value, not the file.
                return Some(value.to_owned());
            }
            let mut named = super::parse_named(value);
            named.sort_unstable();
            named.dedup();
            (!named.is_empty())
                .then(|| named.iter().map(|h| format!("{h:016x}")).collect::<Vec<_>>().join(","))
        }
        _ => text.map(|v| v.into_owned()),
    }
}

/// Every setting the translation reads that can differ between hosts or runs, as it comes out
/// here and now, one `name=value` per setting separated by spaces: the host's GPU as the device
/// told the translator (wave size, vendor, RDNA 2, view heap limits), the system (Wine), the
/// build (diagnostics), what follows from those, and every switch a translation reads
/// ([`crate::SWITCHES`], as the environment gives it; a value is written with `{:?}` so spaces
/// in it cannot run into the next setting). Read after the host device is made.
pub fn host_settings() -> String {
    use super::lower;
    let mut out = String::new();
    let mut put = |name: &str, value: &dyn std::fmt::Display| {
        if !out.is_empty() {
            out.push(' ');
        }
        let _ = write!(out, "{name}={value}");
    };
    let flag = |on: bool| u8::from(on);
    put("diagnostics", &flag(cfg!(feature = "diagnostics")));
    // Only 32 and 64 select forms (`host_uses_wave32`, `host_runs_wave64`): every other width
    // translates alike.
    let wave = match lower::host_max_wave() {
        32 => "32",
        64 => "64",
        _ => "other",
    };
    put("wave", &wave);
    put("wave32", &flag(lower::host_uses_wave32()));
    put("amd", &flag(lower::host_is_amd()));
    put("rdna2", &flag(lower::host_rdna2()));
    put("nvidia", &flag(lower::host_nvidia()));
    put("wine", &flag(super::on_wine()));
    put("float", &lower::host_float_bits());
    put("view_heap", &super::view_heap_limit());
    put("view_title", &super::view_title_limit());
    put("single_return", &flag(super::single_return()));
    put("bvh_fences", &flag(lower::bvh_fences_enabled()));
    put("heap_first_lane", &flag(lower::heap_first_lane()));
    put("quad_live", &flag(lower::quad_live_on()));
    put("coherent_views", &flag(lower::coherent_views_enabled()));
    put("loop_exit", &flag(super::loop_exit()));
    put("join_edges", &flag(super::join_edges()));
    let nonuniform: Vec<String> = lower::heap_nonuniform_programs().iter().map(|h| format!("{h:016x}")).collect();
    put("heap_nonuniform", &nonuniform.join(","));
    put("no_live_quads", &super::no_live_quads_key().unwrap_or_default());
    put("rt_omm", &flag(super::rt_omm()));
    put("shader_opt", &super::shader_opt());
    put("loop_limit", &super::loop_limit());
    for name in crate::SWITCHES {
        match canonical_switch_value(name, std::env::var_os(name).as_deref()) {
            Some(value) => put(name, &format!("{value:?}")),
            None => put(name, &"-"),
        }
    }
    for name in crate::LATER_SWITCHES {
        if let Some(value) = canonical_switch_value(name, std::env::var_os(name).as_deref()) {
            put(name, &format!("{value:?}"));
        }
    }
    // The promoted-read form (`super::PROMOTE_READ_VERSION`): only
    // where the switch asks for promotion, so the instrument step's
    // kept translations (same switch, DXIL through the heap) are never
    // served for a translation that reads the root descriptor, and
    // unset the settings are byte for byte what they were.
    if super::promote_bindings_requested() {
        put("promote_read", &super::PROMOTE_READ_VERSION);
    }
    out
}

/// [`host_settings`] as the manifest names a profile by: 32 hex digits of its digest.
pub fn host_signature() -> String {
    signature_of(&host_settings())
}

/// The signature of a settings text ([`host_signature`]).
pub fn signature_of(settings: &str) -> String {
    let mut hash = blake3::Hasher::new();
    hash.update(b"clancy-shader host settings\0");
    hash.update(settings.as_bytes());
    hash.finalize().to_hex()[..32].to_owned()
}

/// The number a program is known by in the manifest, the logs and the rules by hash: the first
/// 8 bytes of the BLAKE3 of its container, big-endian (`by_hash::hash`, 16 hex digits).
pub fn program_hash(container: &[u8]) -> u64 {
    let h = blake3::hash(container);
    u64::from_be_bytes(h.as_bytes()[..8].try_into().expect("8 bytes"))
}

/// What [`MANIFEST`] says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    /// [`sources_digest`] of the build it was made with.
    pub sources: String,
    /// What the manifest's series began with (the sources digest of its first run): in the key,
    /// so a series begun again never meets the entries of an earlier one under the same epochs.
    pub baseline: String,
    /// The newest epoch: raised by a run that found a program's output changed.
    pub epoch: u32,
    pub profiles: Vec<Profile>,
    /// Every program of the corpus and its epoch, by hash, in order.
    pub programs: Vec<(u64, u32)>,
}

/// One host profile the release tool translated the corpus for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    /// [`host_signature`] there.
    pub signature: String,
    /// [`host_settings`] there, for people reading the manifest.
    pub settings: String,
}

impl Manifest {
    /// Reads a manifest's text. `#` comments are passed over; a line it does not know, a
    /// program line it cannot read or another format makes the whole manifest verify nothing
    /// (the default), so a damaged one keys every program on the sources.
    pub fn parse(text: &str) -> Manifest {
        Self::read(text).unwrap_or_default()
    }

    fn read(text: &str) -> Option<Manifest> {
        let mut m = Manifest::default();
        let mut format = None;
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            let mut words = line.split(' ');
            match words.next()? {
                "format" => format = words.next()?.parse::<u32>().ok(),
                "sources" => m.sources = words.next()?.to_owned(),
                "baseline" => m.baseline = words.next()?.to_owned(),
                "epoch" => m.epoch = words.next()?.parse().ok()?,
                "profile" => {
                    let name = words.next()?.to_owned();
                    let signature = words.next()?.to_owned();
                    let settings = words.collect::<Vec<_>>().join(" ");
                    m.profiles.push(Profile { name, signature, settings });
                }
                // The programs' count, for people reading the manifest; checked below.
                "programs" => {
                    let n: usize = words.next()?.parse().ok()?;
                    m.programs.reserve(n.min(1 << 20));
                }
                hash => {
                    if hash.len() != 16 {
                        return None;
                    }
                    let program = u64::from_str_radix(hash, 16).ok()?;
                    let epoch = match words.next() {
                        Some(e) => e.parse().ok()?,
                        None => 0,
                    };
                    m.programs.push((program, epoch));
                }
            }
        }
        if format != Some(MANIFEST_FORMAT) {
            return None;
        }
        // In order and each once, so a lookup can search.
        if !m.programs.windows(2).all(|w| w[0].0 < w[1].0) {
            return None;
        }
        Some(m)
    }

    /// The manifest's text ([`Manifest::parse`] reads it back): one program a line, its epoch
    /// after it where it is not 0.
    pub fn render(&self) -> String {
        let mut out = String::from(
            "# The shader cache's translation manifest (clancy-shader emit::key). Written by\n\
             # `clancy shader-manifest` (docs/shader-cache.md), never by hand: a damaged one keys every\n\
             # program on the translator's sources again.\n",
        );
        let _ = writeln!(out, "format {MANIFEST_FORMAT}");
        let _ = writeln!(out, "sources {}", self.sources);
        let _ = writeln!(out, "baseline {}", self.baseline);
        let _ = writeln!(out, "epoch {}", self.epoch);
        for p in &self.profiles {
            let _ = writeln!(out, "profile {} {} {}", p.name, p.signature, p.settings);
        }
        let _ = writeln!(out, "programs {}", self.programs.len());
        for &(program, epoch) in &self.programs {
            if epoch == 0 {
                let _ = writeln!(out, "{program:016x}");
            } else {
                let _ = writeln!(out, "{program:016x} {epoch}");
            }
        }
        out
    }

    /// The epoch of `program`, if the manifest lists it.
    pub fn epoch_of(&self, program: u64) -> Option<u32> {
        let i = self.programs.binary_search_by_key(&program, |&(p, _)| p).ok()?;
        Some(self.programs[i].1)
    }

    /// The programs listed at each epoch above 0, in order.
    pub fn changed(&self) -> Vec<(u32, usize)> {
        let mut by_epoch = std::collections::BTreeMap::new();
        for &(_, epoch) in &self.programs {
            if epoch > 0 {
                *by_epoch.entry(epoch).or_insert(0) += 1;
            }
        }
        by_epoch.into_iter().collect()
    }

    /// Whether this manifest holds for a build with the sources digest `sources` on a host of
    /// the signature `signature`: made for those sources, and that host among its profiles.
    pub fn holds_for(&self, sources: &str, signature: &str) -> bool {
        !self.sources.is_empty()
            && !self.baseline.is_empty()
            && self.sources == sources
            && self.profiles.iter().any(|p| p.signature == signature)
    }
}

/// [`MANIFEST`], read once.
pub fn manifest() -> &'static Manifest {
    static READ: OnceLock<Manifest> = OnceLock::new();
    READ.get_or_init(|| Manifest::parse(MANIFEST))
}

/// Whether the embedded manifest was made with this build's sources (whatever the host).
pub fn manifest_is_current() -> bool {
    let m = manifest();
    !m.baseline.is_empty() && m.sources == sources_digest()
}

#[cfg(test)]
mod tests {
    use std::ffi::OsStr;

    use super::{HostDefaults, canonical_switch_value, canonical_switch_value_for};

    #[test]
    fn canonical_switch_value_unifies_defaults_off_and_synonyms() {
        assert_eq!(canonical_switch_value("CLANCY_SHADER_OPT", None), None);
        assert_eq!(canonical_switch_value("CLANCY_SHADER_OPT", Some(OsStr::new("10495"))), None);
        assert_eq!(canonical_switch_value("CLANCY_SHADER_OPT", Some(OsStr::new("0x28ff"))), None);
        assert_eq!(canonical_switch_value("CLANCY_SHADER_OPT", Some(OsStr::new("0x7cff"))).as_deref(), Some("31999"));
        assert_eq!(canonical_switch_value("CLANCY_SHADER_OPT", Some(OsStr::new("31999"))).as_deref(), Some("31999"));

        for off in ["0", "off", "false", ""] {
            assert_eq!(canonical_switch_value("CLANCY_FAST_FP", Some(OsStr::new(off))), None, "{off:?}");
            assert_eq!(canonical_switch_value("CLANCY_PROMOTE_BINDINGS", Some(OsStr::new(off))), None, "{off:?}");
            assert_eq!(canonical_switch_value("CLANCY_F16_NATIVE", Some(OsStr::new(off))), None, "{off:?}");
        }
        assert_eq!(canonical_switch_value("CLANCY_FAST_FP", Some(OsStr::new("graphics"))).as_deref(), Some("1"));
        assert_eq!(canonical_switch_value("CLANCY_FAST_FP", Some(OsStr::new("1"))).as_deref(), Some("1"));
        assert_eq!(canonical_switch_value("CLANCY_PROMOTE_BINDINGS", Some(OsStr::new("on"))).as_deref(), Some("1"));
        assert_eq!(canonical_switch_value("CLANCY_F16_NATIVE", Some(OsStr::new("report"))), None);
        assert_eq!(canonical_switch_value("CLANCY_F16_NATIVE", Some(OsStr::new("1"))).as_deref(), Some("1"));
    }

    /// Every switch a translation reads: unset and the explicit spelling of
    /// this host's default (the test host is not AMD, not RDNA 2, not Wine)
    /// share the unset cache identity, and a value that changes the
    /// translation does not. The host-dependent spellings are pinned for
    /// AMD/Wine hosts in `canonical_switch_value_follows_the_host_default`.
    #[test]
    fn canonical_switch_value_covers_every_switch() {
        // (name, explicit default spellings, a spelling that changes it)
        let cases: &[(&str, &[&str], &str)] = &[
            ("CLANCY_AMD_WIDEN", &["0", "off", ""], "1"),
            ("CLANCY_BVH_FENCES", &["0", "junk"], "1"),
            ("CLANCY_COHERENT_VIEWS", &["0", "junk"], "1"),
            ("CLANCY_DEFER_DISCARDS", &["0", "off", "false"], "1"),
            ("CLANCY_HEAP_FIRST_LANE", &["0", "junk"], "1"),
            ("CLANCY_HEAP_NONUNIFORM", &["", "default", "off", "0", "none", "junk"], "on"),
            ("CLANCY_HOST_WAVE", &["", "junk", "0"], "32"),
            ("CLANCY_JOIN_EDGES", &["1", "junk"], "0"),
            ("CLANCY_LOOP_EXIT", &["1", "junk"], "0"),
            ("CLANCY_LOOP_REPORT", &["0", " 0 "], "1"),
            ("CLANCY_MESH_COUNTS", &["0", "off", ""], "exact"),
            ("CLANCY_MESH_EDGE_FLAGS", &["0", "off", ""], "1"),
            ("CLANCY_QUAD_LIVE", &["1", "junk"], "0"),
            ("CLANCY_SHADER_LOOP_LIMIT", &["0", "junk", "1048576", "0x100000"], "1024"),
            ("CLANCY_SHADER_OPT", &["10495"], "0"),
            ("CLANCY_WAVE32_PROGRAMS", &["", "junk", "12345"], "191ecaed66eea3b1"),
            ("CLANCY_CLAMP_HDR", &["0", "off", ""], "1"),
            ("CLANCY_F16_NATIVE", &["0", "report"], "1"),
            ("CLANCY_FAST_FP", &["0", "off"], "1"),
            ("CLANCY_MEMORY_40BIT", &["0", "off", ""], "1"),
            ("CLANCY_PROMOTE_BINDINGS", &["0", "off"], "1"),
            ("CLANCY_RT_TMIN", &["0", "-0", "-1", "junk", "inf", "NaN"], "0.001"),
            ("CLANCY_RT_NO_HITS", &["0", "off", "false", ""], "1"),
            // Not in SWITCHES/LATER_SWITCHES, but part of the identity
            // (`float=` / `no_live_quads=` in host_settings, blob env):
            ("CLANCY_HOST_FLOAT", &["0", "off", "junk", "8"], "1"),
            ("CLANCY_NO_LIVE_QUADS", &["0", "off", "none", "junk"], "reports"),
        ];
        for (name, defaults, changed) in cases {
            assert_eq!(canonical_switch_value(name, None), None, "{name} unset");
            for value in *defaults {
                assert_eq!(
                    canonical_switch_value(name, Some(OsStr::new(value))),
                    None,
                    "{name}={value:?} is this host's default"
                );
            }
            assert!(
                canonical_switch_value(name, Some(OsStr::new(changed))).is_some(),
                "{name}={changed:?} changes the translation"
            );
        }
        // Synonyms of a changed value share one identity.
        for (name, a, b) in [
            ("CLANCY_DEFER_DISCARDS", "1", "true"),
            ("CLANCY_HOST_FLOAT", "1", "on"),
            ("CLANCY_HOST_FLOAT", "7", "on"),
            ("CLANCY_RT_TMIN", "0.001", "1e-3"),
            ("CLANCY_WAVE32_PROGRAMS", "191ecaed66eea3b1,00000000000000ff", "00000000000000FF 191ecaed66eea3b1,191ecaed66eea3b1"),
            ("CLANCY_HEAP_NONUNIFORM", "on", "3e28ebd6128bd351"),
            ("CLANCY_NO_LIVE_QUADS", "reports", "c10e7d95d8266d2a,b37565055f2f7d3b,59b1ba494f18c894,43fc2af1f70920f1,35dff73759428365"),
        ] {
            assert_eq!(
                canonical_switch_value(name, Some(OsStr::new(a))),
                canonical_switch_value(name, Some(OsStr::new(b))),
                "{name}: {a:?} vs {b:?}"
            );
        }
    }

    /// Where the default follows the host, the explicit spelling of that
    /// host's default is unset and the opposite spelling is not: merging
    /// the opposite with unset would serve the default form's warm blobs
    /// for a different translation.
    #[test]
    fn canonical_switch_value_follows_the_host_default() {
        let amd = HostDefaults { amd: true, rdna2: false, wine: false, max_wave: 64 };
        let amd_rdna2 = HostDefaults { rdna2: true, ..amd };
        let amd_wine = HostDefaults { wine: true, ..amd };
        let nvidia = HostDefaults { amd: false, rdna2: false, wine: false, max_wave: 32 };
        let wine = HostDefaults { wine: true, ..nvidia };
        let canon = |host, name, value| canonical_switch_value_for(name, Some(OsStr::new(value)), host);
        // AMD defaults on: `1` is unset, `0` is a different translation.
        for name in ["CLANCY_BVH_FENCES", "CLANCY_HEAP_FIRST_LANE"] {
            assert_eq!(canon(amd, name, "1"), None, "{name} on AMD");
            assert_eq!(canon(amd, name, "0").as_deref(), Some("0"), "{name} off on AMD");
            assert_eq!(canon(nvidia, name, "0"), None, "{name} on NVIDIA");
            assert_eq!(canon(nvidia, name, "1").as_deref(), Some("1"), "{name} on NVIDIA");
        }
        // Heap first lane defaults off under Wine even on AMD.
        assert_eq!(canon(amd_wine, "CLANCY_HEAP_FIRST_LANE", "0"), None);
        assert_eq!(canon(amd_wine, "CLANCY_HEAP_FIRST_LANE", "1").as_deref(), Some("1"));
        // Windows defaults on, Wine off.
        for name in ["CLANCY_LOOP_EXIT", "CLANCY_JOIN_EDGES"] {
            assert_eq!(canon(amd, name, "1"), None, "{name} on Windows");
            assert_eq!(canon(amd, name, "0").as_deref(), Some("0"), "{name} off on Windows");
            assert_eq!(canon(wine, name, "0"), None, "{name} under Wine");
            assert_eq!(canon(wine, name, "1").as_deref(), Some("1"), "{name} under Wine");
        }
        // The five no-live-quads programs are the AMD/Windows default.
        assert_eq!(canon(amd, "CLANCY_NO_LIVE_QUADS", "reports"), None);
        assert_eq!(canon(amd, "CLANCY_NO_LIVE_QUADS", "0").as_deref(), Some("0"));
        assert_eq!(canon(amd, "CLANCY_NO_LIVE_QUADS", "junk"), None);
        assert_eq!(canon(amd_wine, "CLANCY_NO_LIVE_QUADS", "0"), None);
        assert!(canon(amd_wine, "CLANCY_NO_LIVE_QUADS", "reports").is_some());
        assert_eq!(canon(nvidia, "CLANCY_NO_LIVE_QUADS", "0"), None);
        // RDNA 2's heap-nonuniform list is its default; off is not.
        assert_eq!(canon(amd_rdna2, "CLANCY_HEAP_NONUNIFORM", "on"), None);
        assert_eq!(canon(amd_rdna2, "CLANCY_HEAP_NONUNIFORM", "3e28ebd6128bd351"), None);
        assert_eq!(canon(amd_rdna2, "CLANCY_HEAP_NONUNIFORM", "off").as_deref(), Some("off"));
        assert_eq!(canon(amd, "CLANCY_HEAP_NONUNIFORM", "off"), None);
        assert!(canon(amd, "CLANCY_HEAP_NONUNIFORM", "on").is_some());
        // The device's own wave width spelled out is unset.
        assert_eq!(canon(amd, "CLANCY_HOST_WAVE", "64"), None);
        assert_eq!(canon(amd, "CLANCY_HOST_WAVE", "32").as_deref(), Some("32"));
        assert_eq!(canon(nvidia, "CLANCY_HOST_WAVE", "32"), None);
    }
}
