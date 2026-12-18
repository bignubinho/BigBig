//! The one frame-generation picker (Jaxe replica): a pure translation
//! between the single choice on screen and the three launcher keys
//! behind it (`frame_generation`, `amd_neural`, `amd_neural_fg`).
//! No settings, no files, no UI here, so the table is unit-tested.
//!
//! Reading: the suite multiplier wins when the suite is on, exactly
//! like `play::effective_frame_generation` -- the picker and the
//! summary can never disagree with what PLAY will run. Writing a
//! native choice turns the suite multiplier off but leaves the
//! neural image switch as it is (neural image without suite frames
//! is a real choice); writing a suite choice turns the suite on and
//! leaves `xess 2x` as the native base, the proven fallback when
//! staging is refused.

/// One entry of the unified picker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FgPick {
    Off,
    /// A native generator by its `frame_generation` value
    /// (`fsr 2x`, `mvfg 3x`, `dlss 2x`, `xess 2x`, or a value this
    /// build does not offer, kept as it is).
    Native(String),
    /// XeSS through the external suite (`amd_neural_fg` = `Nx`):
    /// 2x-4x via OptiScaler, 5x-6x via AMD-NR on screen.
    SuiteXe(u8),
    /// FSR 2x through the suite (`amd_neural_fg` = `fsr2x`).
    SuiteFsr2,
}

impl FgPick {
    /// Whether this entry needs the external suite downloaded.
    pub fn needs_suite(&self) -> bool {
        matches!(self, FgPick::SuiteXe(_) | FgPick::SuiteFsr2)
    }
}

/// The picker entry the three keys currently mean.
pub fn current(frame_generation: &str, amd_neural_on: bool, amd_neural_fg: &str) -> FgPick {
    if amd_neural_on {
        let fg = amd_neural_fg.trim().to_ascii_lowercase();
        if fg == "fsr2x" {
            return FgPick::SuiteFsr2;
        }
        if let Some(n) = fg.strip_suffix('x').and_then(|n| n.parse::<u8>().ok())
            && (2..=6).contains(&n)
        {
            return FgPick::SuiteXe(n);
        }
    }
    let native = frame_generation.trim().to_ascii_lowercase();
    if native.is_empty() || native == "off" {
        FgPick::Off
    } else {
        FgPick::Native(native)
    }
}

/// The three keys a picker entry writes:
/// (`frame_generation`, `amd_neural` on, `amd_neural_fg`).
/// `amd_neural_on` is the switch as it stands, kept for native and
/// off entries so the neural image choice is never silently undone.
pub fn apply(pick: &FgPick, amd_neural_on: bool) -> (String, bool, String) {
    match pick {
        FgPick::Off => ("off".to_owned(), amd_neural_on, "off".to_owned()),
        FgPick::Native(value) => (value.clone(), amd_neural_on, "off".to_owned()),
        FgPick::SuiteXe(n) => ("xess 2x".to_owned(), true, format!("{n}x")),
        FgPick::SuiteFsr2 => ("xess 2x".to_owned(), true, "fsr2x".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suite_multiplier_wins_the_reading_like_play() {
        // The lying-summary case: ini xess 2x + neural 6x is 6x.
        assert_eq!(current("xess 2x", true, "6x"), FgPick::SuiteXe(6));
        assert_eq!(current("xess 2x", true, "3x"), FgPick::SuiteXe(3));
        assert_eq!(current("fsr 2x", true, "fsr2x"), FgPick::SuiteFsr2);
        // Suite off: the multiplier key means nothing.
        assert_eq!(current("xess 2x", false, "6x"), FgPick::Native("xess 2x".into()));
        // Suite on, multiplier off: the native choice stands.
        assert_eq!(current("mvfg 3x", true, "off"), FgPick::Native("mvfg 3x".into()));
        assert_eq!(current("off", true, "off"), FgPick::Off);
        assert_eq!(current("", false, ""), FgPick::Off);
        // An unknown native value is kept, never reset in silence.
        assert_eq!(current("xess 4x", false, "off"), FgPick::Native("xess 4x".into()));
    }

    #[test]
    fn writing_is_coherent_and_round_trips() {
        // Native: multiplier off, neural image switch kept.
        assert_eq!(
            apply(&FgPick::Native("fsr 2x".into()), true),
            ("fsr 2x".to_owned(), true, "off".to_owned())
        );
        assert_eq!(
            apply(&FgPick::Native("dlss 4x".into()), false),
            ("dlss 4x".to_owned(), false, "off".to_owned())
        );
        // Off: both generators off, neural image kept.
        assert_eq!(apply(&FgPick::Off, true), ("off".to_owned(), true, "off".to_owned()));
        // Suite: suite on, xess 2x native base as the fallback.
        assert_eq!(
            apply(&FgPick::SuiteXe(5), false),
            ("xess 2x".to_owned(), true, "5x".to_owned())
        );
        assert_eq!(
            apply(&FgPick::SuiteFsr2, false),
            ("xess 2x".to_owned(), true, "fsr2x".to_owned())
        );
        // Every entry reads back as itself after writing.
        for pick in [
            FgPick::Off,
            FgPick::Native("fsr 2x".into()),
            FgPick::Native("mvfg 2x".into()),
            FgPick::Native("xess 2x".into()),
            FgPick::SuiteXe(2),
            FgPick::SuiteXe(3),
            FgPick::SuiteXe(4),
            FgPick::SuiteXe(5),
            FgPick::SuiteXe(6),
            FgPick::SuiteFsr2,
        ] {
            let (fg, neural, suite_fg) = apply(&pick, false);
            assert_eq!(current(&fg, neural, &suite_fg), pick, "{pick:?}");
        }
        assert!(FgPick::SuiteXe(3).needs_suite());
        assert!(FgPick::SuiteFsr2.needs_suite());
        assert!(!FgPick::Native("xess 2x".into()).needs_suite());
        assert!(!FgPick::Off.needs_suite());
    }
}
