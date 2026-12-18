//! Native Frame Warp on any card (idea reimplemented from Jaxe's Frame
//! Warp, GPL-3.0, credited in NOTICE; no Jaxe code copied): when a frame
//! is presented, the scene plane is turned by the look movement the title
//! has not read yet (`clancy_hle::mousehook::subframe_look_delta`, mouse
//! counts bridged across the tick and the pad's measured turn rate), so a
//! turn shows about a frame sooner. It is a rotation-only lookup in the
//! present pass (`crate::planes`): no depth, no third-party DLL, and the
//! interface does not turn (a separate interface plane is drawn over it
//! unturned; with one plane the hudless capture masks the interface).
//!
//! The field of view is assumed, not read from the title
//! (`CLANCY_FRAME_WARP_FOV`, vertical degrees, 70 by default): a narrower
//! real one (aiming) makes the warp smaller than the turn, never larger
//! or the wrong way. This is turn latency, not frames: no FPS is claimed.
//!
//! Settings are live atomics, set from the F10 menu / settings file
//! (`clancy_hle::settings`) and seeded once from the environment the
//! launcher writes at Play (`CLANCY_FRAME_WARP*`, `extra` last): a value
//! the environment gave stands at the start, and a later F10 change
//! overrides it live and persists in the file. With frame generation
//! running the warp pauses unless `with_fg` is on, in which case the
//! picture generation reads is drawn turned first (the kept picture in
//! `crate::dlssfg`, the drawn back buffer tagged in the host present for
//! XeSS); Streamline generation and the NVIDIA Reflex warp
//! (`crate::latewarp`) always pause it, by name in the status.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, Once, OnceLock};
use std::time::{Duration, Instant};

/// One live setting of the warp, as the F10 menu and the launcher name it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Param {
    On,
    WithFg,
    Edge,
    Smoothing,
    PadDps,
    Overscan,
    Strength,
    MaxDeg,
    Fov,
}

impl Param {
    /// The environment variable the launcher seeds it from at Play.
    pub fn env_name(self) -> &'static str {
        match self {
            Param::On => "CLANCY_FRAME_WARP",
            Param::WithFg => "CLANCY_FRAME_WARP_WITH_FG",
            Param::Edge => "CLANCY_FRAME_WARP_EDGE",
            Param::Smoothing => "CLANCY_FRAME_WARP_SMOOTH",
            Param::PadDps => "CLANCY_FRAME_WARP_PAD_DPS",
            Param::Overscan => "CLANCY_FRAME_WARP_OVERSCAN",
            Param::Strength => "CLANCY_FRAME_WARP_STRENGTH",
            Param::MaxDeg => "CLANCY_FRAME_WARP_MAX_DEG",
            Param::Fov => "CLANCY_FRAME_WARP_FOV",
        }
    }

    /// The value with nothing set anywhere (the launcher contract's
    /// defaults; the warp itself starts off).
    pub fn default_value(self) -> f64 {
        match self {
            Param::On | Param::WithFg => 0.0,
            Param::Edge => EDGE_INPAINT as f64,
            Param::Smoothing => 35.0,
            Param::PadDps => 200.0,
            Param::Overscan => 4.0,
            Param::Strength => 100.0,
            Param::MaxDeg => 6.0,
            Param::Fov => 70.0,
        }
    }

    pub const ALL: [Param; 9] = [
        Param::On,
        Param::WithFg,
        Param::Edge,
        Param::Smoothing,
        Param::PadDps,
        Param::Overscan,
        Param::Strength,
        Param::MaxDeg,
        Param::Fov,
    ];
}

/// Edge fill modes, as the shader numbers them.
pub const EDGE_STRETCH: u32 = 0;
pub const EDGE_MIRROR: u32 = 1;
pub const EDGE_BLACK: u32 = 2;
pub const EDGE_FADE: u32 = 3;
pub const EDGE_INPAINT: u32 = 4;

/// The edge mode a word names; none for a word that names none.
pub fn edge_of(word: &str) -> Option<u32> {
    match word.trim().to_ascii_lowercase().as_str() {
        "stretch" | "0" => Some(EDGE_STRETCH),
        "mirror" | "1" => Some(EDGE_MIRROR),
        "black" | "2" => Some(EDGE_BLACK),
        "fade" | "3" => Some(EDGE_FADE),
        "inpaint" | "4" => Some(EDGE_INPAINT),
        _ => None,
    }
}

/// A setting's value as its environment variable gives it; none when the
/// variable is absent or holds no value the setting takes (the default
/// then stands, never a clamped surprise).
pub fn parse_env_value(param: Param, text: Option<&str>) -> Option<f64> {
    let text = text?.trim();
    if text.is_empty() {
        return None;
    }
    let number = |range: std::ops::RangeInclusive<f64>| {
        text.trim_end_matches('%')
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && range.contains(v))
    };
    match param {
        Param::On | Param::WithFg => match text.to_ascii_lowercase().as_str() {
            "1" | "on" | "true" | "yes" => Some(1.0),
            "0" | "off" | "false" | "no" => Some(0.0),
            _ => None,
        },
        Param::Edge => edge_of(text).map(f64::from),
        Param::Smoothing => number(0.0..=90.0),
        Param::PadDps => {
            if text.eq_ignore_ascii_case("off") {
                Some(0.0)
            } else {
                number(0.0..=720.0)
            }
        }
        Param::Overscan => number(0.0..=15.0),
        Param::Strength => number(10.0..=150.0),
        Param::MaxDeg => number(0.5..=20.0),
        Param::Fov => number(20.0..=120.0),
    }
}

static ON: AtomicBool = AtomicBool::new(false);
static WITH_FG: AtomicBool = AtomicBool::new(false);
static EDGE: AtomicU32 = AtomicU32::new(EDGE_INPAINT);
static SMOOTHING: AtomicU32 = AtomicU32::new(35.0f32.to_bits());
static PAD_DPS: AtomicU32 = AtomicU32::new(200.0f32.to_bits());
static OVERSCAN: AtomicU32 = AtomicU32::new(4.0f32.to_bits());
static STRENGTH: AtomicU32 = AtomicU32::new(100.0f32.to_bits());
static MAX_DEG: AtomicU32 = AtomicU32::new(6.0f32.to_bits());
static FOV: AtomicU32 = AtomicU32::new(70.0f32.to_bits());

fn bits(cell: &AtomicU32) -> f32 {
    f32::from_bits(cell.load(Ordering::Relaxed))
}

/// Seeds the atomics from the environment, once, before any setter or
/// reader: what the launcher (or `extra`, last) asked for at Play.
fn ensure_env_init() {
    static INIT: Once = Once::new();
    INIT.call_once(|| {
        for param in Param::ALL {
            let text = std::env::var(param.env_name()).ok();
            if let Some(value) = parse_env_value(param, text.as_deref()) {
                store(param, value);
            }
        }
        if ON.load(Ordering::Relaxed) {
            tracing::info!(
                with_fg = WITH_FG.load(Ordering::Relaxed),
                edge = EDGE.load(Ordering::Relaxed),
                smoothing = bits(&SMOOTHING),
                pad_dps = bits(&PAD_DPS),
                overscan = bits(&OVERSCAN),
                strength = bits(&STRENGTH),
                max_deg = bits(&MAX_DEG),
                fov = bits(&FOV),
                "frame warp: on from the environment (native present-pass turn, any card)"
            );
        }
    });
}

fn store(param: Param, value: f64) {
    let v = value as f32;
    match param {
        Param::On => ON.store(value >= 0.5, Ordering::Release),
        Param::WithFg => WITH_FG.store(value >= 0.5, Ordering::Release),
        Param::Edge => EDGE.store((value.round() as u32).min(EDGE_INPAINT), Ordering::Release),
        Param::Smoothing => SMOOTHING.store(v.clamp(0.0, 90.0).to_bits(), Ordering::Release),
        Param::PadDps => PAD_DPS.store(v.clamp(0.0, 720.0).to_bits(), Ordering::Release),
        Param::Overscan => OVERSCAN.store(v.clamp(0.0, 15.0).to_bits(), Ordering::Release),
        Param::Strength => STRENGTH.store(v.clamp(10.0, 150.0).to_bits(), Ordering::Release),
        Param::MaxDeg => MAX_DEG.store(v.clamp(0.5, 20.0).to_bits(), Ordering::Release),
        Param::Fov => FOV.store(v.clamp(20.0, 120.0).to_bits(), Ordering::Release),
    }
}

/// Sets one setting live (the F10 menu / settings file); `None` is the
/// default. A change here overrides the environment's seed for the run.
pub fn set(param: Param, value: Option<f64>) {
    ensure_env_init();
    store(param, value.unwrap_or_else(|| param.default_value()));
    if param == Param::On && !ON.load(Ordering::Relaxed) {
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *SMOOTHED.lock().unwrap_or_else(|e| e.into_inner()) = (0.0, 0.0);
    }
}

/// Whether the environment gave this setting a value at Play: the
/// settings file's value then stands aside at load (the environment,
/// `extra` last, wins the start), while the F10 row stays editable.
pub fn env_overrides(param: Param) -> bool {
    parse_env_value(param, std::env::var(param.env_name()).ok().as_deref()).is_some()
}

pub fn on() -> bool {
    ensure_env_init();
    ON.load(Ordering::Acquire)
}

pub fn with_fg() -> bool {
    ensure_env_init();
    WITH_FG.load(Ordering::Acquire)
}

/// The pending look movement the title has not read yet:
/// `(dHeading, dPitch, kind)` in the title's sign (heading grows to the
/// left), kind 1 mouse / 2 pad, as `mousehook::subframe_look_delta`
/// gives it. Registered by the mouse hook when it is placed.
static INPUT_SOURCE: OnceLock<fn() -> Option<(f32, f32, u8)>> = OnceLock::new();
/// Whether that source exists at all (the hook is in): told apart from
/// "no movement now", so the status can say "no input".
static INPUT_PRESENT: OnceLock<fn() -> bool> = OnceLock::new();

pub fn set_input_source(source: fn() -> Option<(f32, f32, u8)>, present: fn() -> bool) {
    let _ = INPUT_SOURCE.set(source);
    let _ = INPUT_PRESENT.set(present);
}

fn has_input() -> bool {
    INPUT_PRESENT.get().is_some_and(|present| present())
}

/// Why the warp is not turning now, by name for the F10/F9 status.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pause {
    None,
    /// Frame generation runs and `with_fg` is off.
    Generation,
    /// Streamline generates: its swap chain is not a path the warp can
    /// turn before generation, even with `with_fg`.
    Streamline,
    /// The NVIDIA Reflex warp is active: never two warps on one frame.
    Latewarp,
}

fn pause_for(with_fg: bool, generated_each: u32, xess_presents: bool, streamline: bool, latewarp: bool) -> Pause {
    if latewarp {
        Pause::Latewarp
    } else if streamline {
        Pause::Streamline
    } else if !with_fg && (generated_each != 0 || xess_presents) {
        Pause::Generation
    } else {
        Pause::None
    }
}

pub(crate) fn paused() -> Pause {
    if !on() {
        return Pause::None;
    }
    pause_for(
        with_fg(),
        crate::dlssfg::generated_each(),
        crate::xefg::presents(),
        crate::slfg::live() && crate::dlssfg::asked_count() != 0,
        crate::latewarp::active(),
    )
}

/// Whether this present should turn the scene: on, not paused, and an
/// input source exists. Checked after the generation switch so an F10
/// change takes effect on this frame.
pub(crate) fn wanted() -> bool {
    on() && paused() == Pause::None && has_input()
}

/// The title's pending delta in the warp's sign: yaw grows to the right
/// (`-dHeading`), pitch up is already pitch up. The pad's measured turn
/// is scaled by `pad_dps` against the 200 reference (0: no pad warp);
/// the mouse is exact and unscaled.
fn adapt(d_heading: f32, d_pitch: f32, kind: u8, pad_dps: f32) -> (f32, f32) {
    if kind == 2 {
        if pad_dps <= 0.0 {
            return (0.0, 0.0);
        }
        let scale = pad_dps / 200.0;
        (-d_heading * scale, d_pitch * scale)
    } else {
        (-d_heading, d_pitch)
    }
}

/// Smoothing that only calms a turn that grows in the same sense: when
/// the pending turn shrinks (the title has applied it to the picture)
/// the warp follows at once, or it would turn again by what is already
/// in the picture and sway back.
fn smooth_turn(previous: f32, next: f32, keep: f32) -> f32 {
    if next.abs() > previous.abs() && (previous == 0.0 || next.signum() == previous.signum()) {
        previous * keep + next * (1.0 - keep)
    } else {
        next
    }
}

/// The rotation of the turned camera against the drawn one, rows of
/// `Ry(yaw) * Rx(pitch)` in camera space (+x right, +y up, looking -z).
fn rotation(yaw_right: f32, pitch_up: f32) -> [[f32; 3]; 3] {
    let (sy, cy) = yaw_right.sin_cos();
    let (sp, cp) = pitch_up.sin_cos();
    [
        [cy, sy * sp, -sy * cp],
        [0.0, cp, -sp],
        [sy, -cy * sp, cy * cp],
    ]
}

/// Where the screen point `uv` of the turned camera was in the drawn
/// picture (the shader's `warped`, kept here pure for the tests).
fn warped_uv(uv: [f32; 2], yaw: f32, pitch: f32, tx: f32, ty: f32) -> [f32; 2] {
    let r = rotation(yaw, pitch);
    let d = [(uv[0] * 2.0 - 1.0) * tx, (1.0 - uv[1] * 2.0) * ty, -1.0];
    let o = [
        r[0][0] * d[0] + r[0][1] * d[1] + r[0][2] * d[2],
        r[1][0] * d[0] + r[1][1] * d[1] + r[1][2] * d[2],
        r[2][0] * d[0] + r[2][1] * d[1] + r[2][2] * d[2],
    ];
    let nz = (-o[2]).max(1e-3);
    [(o[0] / nz / tx + 1.0) * 0.5, (1.0 - o[1] / nz / ty) * 0.5]
}

/// The largest yaw/pitch within `(yaw, pitch)` that keep the overscan
/// zoom's corners inside the drawn picture, so no uncovered strip
/// shows while a margin exists. With no overscan there is no margin
/// and the edge fill covers the strip instead.
fn clamp_to_overscan(yaw: f32, pitch: f32, tx: f32, ty: f32, overscan: f32) -> (f32, f32) {
    if overscan <= 0.0 {
        return (yaw, pitch);
    }
    let zoom = 1.0 / (1.0 + overscan);
    let cover = |t: f32| (t.atan() - (t * zoom).atan()).max(0.0);
    let (mut yaw, mut pitch) = (yaw.clamp(-cover(tx), cover(tx)), pitch.clamp(-cover(ty), cover(ty)));
    if yaw != 0.0 && pitch != 0.0 {
        // Yaw and pitch together push the leading diagonal corner a
        // little past the single-axis bound: shrink both until every
        // zoomed corner stays inside.
        let fits = |y: f32, p: f32| {
            [-1.0f32, 1.0].iter().all(|&sx| {
                [-1.0f32, 1.0].iter().all(|&sy| {
                    let uv = warped_uv(
                        [0.5 + sx * 0.5 * zoom, 0.5 + sy * 0.5 * zoom],
                        y,
                        p,
                        tx,
                        ty,
                    );
                    (0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1])
                })
            })
        };
        if !fits(yaw, pitch) {
            let (mut lo, mut hi) = (0.0f32, 1.0f32);
            for _ in 0..12 {
                let mid = 0.5 * (lo + hi);
                if fits(yaw * mid, pitch * mid) {
                    lo = mid;
                } else {
                    hi = mid;
                }
            }
            yaw *= lo;
            pitch *= lo;
        }
    }
    (yaw, pitch)
}

/// The shader constants of one turn: three rotation rows in `float4`s
/// (w: the half-FOV tangents, then 1.0 = on), then the overscan zoom,
/// the edge mode, the hudless flag (set per draw by `planes`) and the
/// sharp-lookup flag (always on: the turn must not soften the picture).
fn shader_constants(yaw: f32, pitch: f32, tx: f32, ty: f32, overscan: f32, edge: u32) -> [u32; 16] {
    let r = rotation(yaw, pitch);
    let w = [tx, ty, 1.0];
    let mut out = [0u32; 16];
    for (i, row) in r.iter().enumerate() {
        out[i * 4] = row[0].to_bits();
        out[i * 4 + 1] = row[1].to_bits();
        out[i * 4 + 2] = row[2].to_bits();
        out[i * 4 + 3] = w[i].to_bits();
    }
    out[12] = (1.0 / (1.0 + overscan)).to_bits();
    out[13] = (edge as f32).to_bits();
    out[15] = 1.0f32.to_bits();
    out
}

/// One real frame's turn, sampled once and shared by every draw of it.
#[derive(Clone, Copy)]
pub(crate) struct Sample {
    pub(crate) constants: [u32; 16],
    sampled: Instant,
    degrees: f32,
}

impl Sample {
    pub(crate) fn degrees(&self) -> f32 {
        self.degrees
    }
}

static SMOOTHED: Mutex<(f32, f32)> = Mutex::new((0.0, 0.0));

/// Samples the pending turn for a picture of `size`; none when the warp
/// is not wanted now. The overscan zoom is kept at rest too, so the
/// picture does not change size when the input stops.
pub(crate) fn sample(size: [u32; 2]) -> Option<Sample> {
    if size.contains(&0) || !wanted() {
        return None;
    }
    let sampled = Instant::now();
    let (yaw, pitch) = match INPUT_SOURCE.get().and_then(|source| source()) {
        Some((dh, dp, kind)) if dh.is_finite() && dp.is_finite() => adapt(dh, dp, kind, bits(&PAD_DPS)),
        _ => (0.0, 0.0),
    };
    let keep = bits(&SMOOTHING) / 100.0;
    let (yaw, pitch) = {
        let mut smoothed = SMOOTHED.lock().unwrap_or_else(|e| e.into_inner());
        let next = (smooth_turn(smoothed.0, yaw, keep), smooth_turn(smoothed.1, pitch, keep));
        *smoothed = next;
        next
    };
    let strength = bits(&STRENGTH) / 100.0;
    let max = bits(&MAX_DEG).to_radians();
    let (yaw, pitch) = ((yaw * strength).clamp(-max, max), (pitch * strength).clamp(-max, max));
    let ty = (bits(&FOV).to_radians() * 0.5).tan();
    let tx = ty * size[0] as f32 / size[1] as f32;
    let overscan = bits(&OVERSCAN) / 100.0;
    let (yaw, pitch) = clamp_to_overscan(yaw, pitch, tx, ty, overscan);
    Some(Sample {
        constants: shader_constants(yaw, pitch, tx, ty, overscan, EDGE.load(Ordering::Relaxed)),
        sampled,
        degrees: yaw.hypot(pitch).to_degrees(),
    })
}

/// The last presented turn: its size, when it was sampled and when the
/// present that showed it was made.
static LAST: Mutex<Option<(f32, Instant, Instant)>> = Mutex::new(None);

/// Records a successfully presented real frame's turn for the status.
pub(crate) fn presented(sample: Option<Sample>) {
    if on() {
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) =
            sample.map(|s| (s.degrees, s.sampled, Instant::now()));
    }
}

fn last_turn(last: Option<(f32, Instant, Instant)>, now: Instant) -> Option<(f32, f32)> {
    let (degrees, sampled, at) = last?;
    if degrees <= 0.0 || now.saturating_duration_since(at) >= Duration::from_millis(500) {
        return None;
    }
    let ms = at.saturating_duration_since(sampled).as_secs_f32() * 1000.0;
    (ms < 500.0).then_some((degrees, ms))
}

/// What the F9 panel's FRAME WARP line says; none while off.
pub(crate) enum Panel {
    Paused(&'static str),
    NoInput,
    Idle,
    Turn { degrees: f32, ms: f32 },
}

pub(crate) fn panel_status() -> Option<Panel> {
    if !on() {
        return None;
    }
    Some(match paused() {
        Pause::Generation => Panel::Paused("paused (frame gen)"),
        Pause::Streamline => Panel::Paused("paused (Streamline gen)"),
        Pause::Latewarp => Panel::Paused("paused (Reflex warp on)"),
        Pause::None if !has_input() => Panel::NoInput,
        Pause::None => match last_turn(*LAST.lock().unwrap_or_else(|e| e.into_inner()), Instant::now()) {
            Some((degrees, ms)) => Panel::Turn { degrees, ms },
            None => Panel::Idle,
        },
    })
}

/// The F10 row's status: empty while off (the choice says it), else why
/// it is not turning, or the last turn it showed.
pub fn status() -> String {
    match panel_status() {
        None => String::new(),
        Some(Panel::Paused(why)) => why.to_owned(),
        Some(Panel::NoInput) => "no input (mouse hook not in)".to_owned(),
        Some(Panel::Idle) => "on".to_owned(),
        Some(Panel::Turn { degrees, ms }) => format!("on, {degrees:.2} deg, {ms:.1} ms to present"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sign_adapter_turns_right_and_up() {
        // Mouse right: heading falls (title sign), yaw right grows.
        assert_eq!(adapt(-0.02, 0.0, 1, 200.0), (0.02, 0.0));
        // Mouse up: pitch up already.
        assert_eq!(adapt(0.0, 0.01, 1, 200.0), (0.0, 0.01));
        // The pad scales against the 200 reference; 0 is no pad warp.
        assert_eq!(adapt(-0.02, 0.01, 2, 200.0), (0.02, 0.01));
        assert_eq!(adapt(-0.02, 0.01, 2, 100.0), (0.01, 0.005));
        assert_eq!(adapt(-0.02, 0.01, 2, 0.0), (0.0, 0.0));
        // The mouse is exact whatever the pad setting says.
        assert_eq!(adapt(-0.02, 0.01, 1, 0.0), (0.02, 0.01));
    }

    #[test]
    fn a_right_turn_shows_what_was_right_of_centre() {
        let (tx, ty) = (1.24, 0.70);
        // Turning right by 3 degrees: the centre of the turned picture
        // reads the drawn picture right of its centre.
        let uv = warped_uv([0.5, 0.5], 3.0f32.to_radians(), 0.0, tx, ty);
        assert!(uv[0] > 0.5 && (uv[1] - 0.5).abs() < 1e-6, "{uv:?}");
        // Pitch up reads above the centre (smaller v).
        let uv = warped_uv([0.5, 0.5], 0.0, 3.0f32.to_radians(), tx, ty);
        assert!(uv[1] < 0.5 && (uv[0] - 0.5).abs() < 1e-6, "{uv:?}");
        // No turn is the identity.
        assert_eq!(warped_uv([0.25, 0.75], 0.0, 0.0, tx, ty), [0.25, 0.75]);
    }

    #[test]
    fn the_overscan_clamp_keeps_every_corner_inside() {
        let (tx, ty) = (1.24, 0.70);
        let (yaw, pitch) = clamp_to_overscan(0.10, 0.08, tx, ty, 0.04);
        assert!(yaw > 0.0 && yaw < 0.10 && pitch > 0.0 && pitch < 0.08, "{yaw} {pitch}");
        let zoom = 1.0 / 1.04;
        for sx in [-1.0f32, 1.0] {
            for sy in [-1.0f32, 1.0] {
                let uv = warped_uv([0.5 + sx * 0.5 * zoom, 0.5 + sy * 0.5 * zoom], yaw, pitch, tx, ty);
                assert!((0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1]), "{uv:?}");
            }
        }
        // No overscan: no clamp, the edge fill covers the strip.
        assert_eq!(clamp_to_overscan(0.10, -0.08, tx, ty, 0.0), (0.10, -0.08));
        // A small turn inside the margin stands.
        assert_eq!(clamp_to_overscan(0.01, 0.0, tx, ty, 0.04), (0.01, 0.0));
    }

    #[test]
    fn smoothing_calms_growth_and_releases_at_once() {
        // Growing in the same sense keeps part of the last turn.
        assert!((smooth_turn(0.01, 0.02, 0.35) - 0.0165).abs() < 1e-6);
        // Shrinking (the title applied it) follows at once.
        assert_eq!(smooth_turn(0.02, 0.01, 0.35), 0.01);
        assert_eq!(smooth_turn(0.02, 0.0, 0.35), 0.0);
        // Reversing follows at once; from rest it is calmed.
        assert_eq!(smooth_turn(0.02, -0.03, 0.35), -0.03);
        assert!((smooth_turn(0.0, 0.02, 0.35) - 0.013).abs() < 1e-6);
        assert_eq!(smooth_turn(0.01, 0.02, 0.0), 0.02);
    }

    #[test]
    fn generation_pauses_by_name_and_with_fg_turns() {
        assert_eq!(pause_for(false, 0, false, false, false), Pause::None);
        assert_eq!(pause_for(false, 1, false, false, false), Pause::Generation);
        assert_eq!(pause_for(false, 0, true, false, false), Pause::Generation);
        assert_eq!(pause_for(true, 1, true, false, false), Pause::None);
        // Streamline and the Reflex warp pause even with_fg.
        assert_eq!(pause_for(true, 0, false, true, false), Pause::Streamline);
        assert_eq!(pause_for(true, 0, false, false, true), Pause::Latewarp);
    }

    #[test]
    fn the_environment_parses_the_contract_and_refuses_junk() {
        assert_eq!(parse_env_value(Param::On, Some("1")), Some(1.0));
        assert_eq!(parse_env_value(Param::On, Some("off")), Some(0.0));
        assert_eq!(parse_env_value(Param::On, Some("maybe")), None);
        assert_eq!(parse_env_value(Param::Edge, Some("inpaint")), Some(4.0));
        assert_eq!(parse_env_value(Param::Edge, Some("mirror")), Some(1.0));
        assert_eq!(parse_env_value(Param::Edge, Some("plaid")), None);
        assert_eq!(parse_env_value(Param::Smoothing, Some("35")), Some(35.0));
        assert_eq!(parse_env_value(Param::Smoothing, Some("95")), None);
        assert_eq!(parse_env_value(Param::PadDps, Some("off")), Some(0.0));
        assert_eq!(parse_env_value(Param::PadDps, Some("200")), Some(200.0));
        assert_eq!(parse_env_value(Param::Overscan, Some("4%")), Some(4.0));
        assert_eq!(parse_env_value(Param::Strength, Some("100")), Some(100.0));
        assert_eq!(parse_env_value(Param::MaxDeg, Some("6")), Some(6.0));
        assert_eq!(parse_env_value(Param::Fov, Some("70")), Some(70.0));
        assert_eq!(parse_env_value(Param::Fov, Some("500")), None);
        assert_eq!(parse_env_value(Param::Fov, None), None);
        // The contract defaults.
        assert_eq!(Param::On.default_value(), 0.0);
        assert_eq!(Param::Edge.default_value(), EDGE_INPAINT as f64);
        assert_eq!(Param::PadDps.default_value(), 200.0);
    }

    #[test]
    fn the_constants_carry_the_turn_and_the_zoom() {
        let c = shader_constants(0.0, 0.0, 1.24, 0.70, 0.04, EDGE_INPAINT);
        assert_eq!(f32::from_bits(c[0]), 1.0);
        assert_eq!(f32::from_bits(c[3]), 1.24);
        assert_eq!(f32::from_bits(c[7]), 0.70);
        assert_eq!(f32::from_bits(c[11]), 1.0);
        assert!((f32::from_bits(c[12]) - 1.0 / 1.04).abs() < 1e-6);
        assert_eq!(f32::from_bits(c[13]), EDGE_INPAINT as f32);
        assert_eq!(c[14], 0, "the hudless flag is set per draw");
        assert_eq!(f32::from_bits(c[15]), 1.0, "sharp lookup always");
    }

    #[test]
    fn only_a_recent_nonzero_turn_is_timed() {
        let sampled = Instant::now();
        let at = sampled + Duration::from_millis(8);
        let (degrees, ms) = last_turn(Some((1.25, sampled, at)), at).expect("a turn");
        assert_eq!(degrees, 1.25);
        assert!((ms - 8.0).abs() < 0.5, "{ms}");
        assert_eq!(last_turn(Some((0.0, sampled, at)), at), None);
        assert_eq!(last_turn(Some((1.25, sampled, at)), at + Duration::from_millis(600)), None);
        assert_eq!(last_turn(None, at), None);
    }
}
