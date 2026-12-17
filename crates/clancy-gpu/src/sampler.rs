//! Samplers as the host describes them, from the console's sampler
//! description (`CreateSamplerX`), which names the hardware's sampler
//! fields. (Immediate samplers in shader code come decoded with the
//! translation.)

use windows::Win32::Graphics::Direct3D12::*;

/// The fields both forms share.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fields {
    /// Point 0, bilinear 1, anisotropic point 2, anisotropic bilinear 3.
    mag: u32,
    min: u32,
    /// None 0, point 1, linear 2.
    mip: u32,
    /// Plain 0, minimum 1, maximum 2.
    mode: u32,
    /// Host address modes.
    address: [u32; 3],
    anisotropy: u32,
    /// Host comparison function.
    compare: u32,
    min_lod: f32,
    max_lod: f32,
    bias: f32,
    border: [f32; 4],
}

impl Fields {
    fn host(&self, point_mips: bool) -> D3D12_SAMPLER_DESC {
        let linear = |f: u32| u32::from(f == 1 || f == 3);
        // The console's point sampling is anisotropic point on both axes:
        // at 1x that is one point tap. The host's anisotropic filter would
        // blend the texels beside it and take linear mips, so it is made a
        // point filter with the sampler's own mip filter.
        let point_1x = self.mag == 2 && self.min == 2 && self.anisotropy <= 1;
        let aniso = !point_1x && (self.mag >= 2 || self.min >= 2);
        // The console compares when the instruction says so, with the
        // sampler's function; the host needs a comparison sampler for that.
        // A sampler given a real test (less ... greater-or-equal) is one;
        // never, always and none are plain samplers.
        const LESS: u32 = 2;
        const GREATER_EQUAL: u32 = 7;
        let compares = (LESS..=GREATER_EQUAL).contains(&self.compare);
        let reduction = match self.mode {
            1 => 2,
            2 => 3,
            _ => u32::from(compares),
        };
        let filter = if aniso {
            // Anisotropic with point mips where the host has
            // them and the title asks point (or none).
            if point_mips && self.mip != 2 { 0x54 } else { 0x55 }
        } else {
            linear(self.min) << 4 | linear(self.mag) << 2 | u32::from(self.mip == 2)
        };
        D3D12_SAMPLER_DESC {
            Filter: D3D12_FILTER((reduction << 7 | filter) as i32),
            AddressU: D3D12_TEXTURE_ADDRESS_MODE(self.address[0] as i32),
            AddressV: D3D12_TEXTURE_ADDRESS_MODE(self.address[1] as i32),
            AddressW: D3D12_TEXTURE_ADDRESS_MODE(self.address[2] as i32),
            MipLODBias: self.bias,
            MaxAnisotropy: if aniso {
                raised(
                    self.anisotropy.clamp(1, 16),
                    true,
                    crate::perf_flags::anisotropy_floor(),
                )
            } else {
                1
            },
            ComparisonFunc: D3D12_COMPARISON_FUNC(self.compare.max(1) as i32),
            BorderColor: self.border,
            MinLOD: self.min_lod,
            // Without a mip filter the console samples mip 0 only.
            MaxLOD: if self.mip == 0 {
                self.min_lod
            } else {
                self.max_lod
            },
        }
    }
}

/// The level a sampler filters at on the host: the title's `level`,
/// raised to `floor` (`CLANCY_ANISOTROPY`) when the sampler is
/// anisotropic (its filter says so and its level is over 1), and never
/// lowered. Without a floor the title's level stands, as before.
pub(crate) fn raised(level: u32, anisotropic: bool, floor: Option<u32>) -> u32 {
    match floor {
        Some(n) if anisotropic && level > 1 => level.max(n).min(16),
        _ => level,
    }
}

/// The console's sampler description (27 words): flags, magnification,
/// minification, mip and depth filters, filter mode, three address modes,
/// minimum and maximum LOD, LOD bias, secondary bias, anisotropy, its bias
/// and threshold, comparison, border color, then tuning words.
pub(crate) fn console(words: &[u32; 27]) -> D3D12_SAMPLER_DESC {
    console_point(words, false)
}

/// [`console`] with the host's point-mip support said.
fn console_point(words: &[u32; 27], point_mips: bool) -> D3D12_SAMPLER_DESC {
    let f = |i: usize| f32::from_bits(words[i]);
    Fields {
        mag: words[1],
        min: words[2],
        mip: words[3],
        mode: words[5],
        address: [words[6], words[7], words[8]],
        min_lod: f(9),
        max_lod: f(10),
        bias: title_bias(words, crate::perf_flags::secondary_bias()),
        anisotropy: words[13],
        compare: words[16],
        border: [f(17), f(18), f(19), f(20)],
    }
    .host(point_mips)
}

/// The host LOD bias the title asks for: its own bias (word 11) plus,
/// when `secondary` is on, the secondary bias (word 12) the title
/// writes for the upscaler. Without the secondary term an upscaled
/// frame samples a coarser mip than the title asked for.
fn title_bias(words: &[u32; 27], secondary: bool) -> f32 {
    level_bias(
        f32::from_bits(words[11]),
        secondary.then(|| f32::from_bits(words[12])),
    )
}

/// The host bias: the primary sanitized, the secondary held to its
/// hardware field (LOD_BIAS_SEC, [-2, 31/16]), the sum in the D3D12
/// `MipLODBias` clamp ([-16, 15.99]); a non-finite term reads as 0
/// (the 4.7's `level_bias`). A garbage word 12 used to reach the host
/// descriptor raw: an absurd bias, or an invalid sampler, with no log.
/// The normal case is untouched (-1.585 is inside the field).
fn level_bias(primary: f32, secondary: Option<f32>) -> f32 {
    let p = if primary.is_finite() { primary } else { 0.0 };
    let s = secondary.map_or(0.0, |v| {
        if v.is_finite() { v.clamp(-2.0, 31.0 / 16.0) } else { 0.0 }
    });
    (p + s).clamp(-16.0, 15.99)
}

#[cfg(test)]
mod tests {
    use super::{console_point as console, raised, title_bias, *};

    fn words(primary: f32, secondary: f32) -> [u32; 27] {
        let mut w = [0u32; 27];
        w[11] = primary.to_bits();
        w[12] = secondary.to_bits();
        w
    }

    #[test]
    fn secondary_bias_sums_into_the_host_bias() {
        let w = words(0.0, -1.585);
        assert_eq!(title_bias(&w, true), -1.585);
        assert_eq!(title_bias(&w, false), 0.0);
    }

    #[test]
    fn the_secondary_is_held_to_its_hardware_field() {
        assert_eq!(title_bias(&words(0.0, 10.0), true), 31.0 / 16.0);
        assert_eq!(title_bias(&words(0.0, -10.0), true), -2.0);
    }

    #[test]
    fn non_finite_terms_read_as_zero() {
        for bad in [f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            assert_eq!(title_bias(&words(bad, -1.0), true), -1.0, "primary {bad}");
            assert_eq!(title_bias(&words(-0.5, bad), true), -0.5, "secondary {bad}");
            assert_eq!(title_bias(&words(bad, bad), true), 0.0, "both {bad}");
        }
    }

    #[test]
    fn the_sum_is_held_to_the_d3d12_clamp() {
        assert_eq!(title_bias(&words(100.0, 0.0), true), 15.99);
        assert_eq!(title_bias(&words(-100.0, 0.0), true), -16.0);
        // The primary is sanitized/clamped with the secondary off too.
        assert_eq!(title_bias(&words(100.0, -1.585), false), 15.99);
        assert_eq!(title_bias(&words(f32::NAN, -1.585), false), 0.0);
    }

    #[test]
    fn primary_and_secondary_add_up() {
        let w = words(-0.5, -1.585);
        assert!((title_bias(&w, true) - -2.085).abs() < 1e-6);
        assert_eq!(title_bias(&w, false), -0.5);
    }

    #[test]
    fn anisotropic_point_at_1x_is_a_point_filter_with_its_own_mips() {
        let mut w = [0u32; 27];
        (w[1], w[2], w[3], w[13]) = (2, 2, 1, 1);
        w[10] = 12.0f32.to_bits();
        let d = console(&w, true);
        assert_eq!((d.Filter, d.MaxAnisotropy, d.MinLOD, d.MaxLOD), (D3D12_FILTER_MIN_MAG_MIP_POINT, 1, 0.0, 12.0));
        w[3] = 2;
        assert_eq!(console(&w, false).Filter, D3D12_FILTER_MIN_MAG_POINT_MIP_LINEAR);
        // An anisotropy of 0 is 1x too.
        w[13] = 0;
        assert_eq!(console(&w, true).Filter, D3D12_FILTER_MIN_MAG_POINT_MIP_LINEAR);
        // It keeps its comparison and its reduction.
        (w[3], w[13], w[16]) = (1, 1, 4);
        assert_eq!(console(&w, true).Filter, D3D12_FILTER_COMPARISON_MIN_MAG_MIP_POINT);
        (w[16], w[5]) = (0, 1);
        assert_eq!(console(&w, true).Filter, D3D12_FILTER_MINIMUM_MIN_MAG_MIP_POINT);
        w[5] = 2;
        assert_eq!(console(&w, true).Filter, D3D12_FILTER_MAXIMUM_MIN_MAG_MIP_POINT);
        // Past 1x, or with bilinear on one axis, it stays anisotropic.
        (w[5], w[13]) = (0, 2);
        assert_eq!(console(&w, true).Filter.0, 0x54);
        (w[1], w[13]) = (3, 1);
        assert_eq!(console(&w, true).Filter.0, 0x54);
    }

    #[test]
    fn anisotropic_point_mips_where_the_host_has_them() {
        let mut w = [0u32; 27];
        (w[1], w[2], w[13]) = (3, 3, 8);
        for (mip, has, filter) in
            [(1, true, 0x54), (1, false, 0x55), (2, true, 0x55), (2, false, 0x55), (0, true, 0x54), (0, false, 0x55)]
        {
            w[3] = mip;
            assert_eq!(console(&w, has).Filter.0, filter, "mip filter {mip}, point mips on the host {has}");
        }
        w[3] = 1;
        w[16] = 4; // comparison
        assert_eq!((console(&w, true).Filter.0, console(&w, false).Filter.0), (0xd4, 0xd5));
        (w[16], w[5]) = (0, 2); // maximum
        assert_eq!((console(&w, true).Filter.0, console(&w, false).Filter.0), (0x1d4, 0x1d5));
        w[5] = 1; // minimum
        assert_eq!((console(&w, true).Filter.0, console(&w, false).Filter.0), (0x154, 0x155));
    }

    #[test]
    fn only_anisotropic_samplers_are_raised_and_never_lowered() {
        // No floor (the default): the title's level, as before.
        assert_eq!(raised(4, true, None), 4);
        assert_eq!(raised(4, true, Some(16)), 16);
        assert_eq!(raised(2, true, Some(8)), 8);
        // A floor under the title's level never lowers it.
        assert_eq!(raised(16, true, Some(8)), 16);
        // Anisotropic in name only (level 1) and plain samplers stand.
        assert_eq!(raised(1, true, Some(16)), 1);
        assert_eq!(raised(4, false, Some(16)), 4);
    }
}
