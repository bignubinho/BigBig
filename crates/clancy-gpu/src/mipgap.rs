//! Mip gap, bytes in flight and the DirectX dump probe (gptuse F2-F4,
//! design in `clancy-audit/gptuse-a-design.md`): all opt-in, off by
//! default, runtime-only in the warm manifest, counters only -- no
//! order, cap, copy or pipeline changes with any of it on.
//!
//! `CLANCY_MIP_GAP=1`: the title's wanted levels against the levels its
//! slot shows (`min(requested, resident)`), as episodes per texinfo
//! (series T) with the visible subset marked when a drain's visible
//! set names the handle (series V, F4). An episode opens when the
//! deficit appears, closes sharp when the shown levels reach the
//! wanted ones, and is censored -- counted apart, never as zero --
//! when the wanted count falls to the shown one (`wanted_down`), rises
//! past the old target (`wanted_up`, a new episode opens), or the slot
//! is freed. `CLANCY_MIP_GAP_TOP=<n>` also says the top-n contents by
//! deficit-time each window, for the manual car/terrain/person map:
//! the code has no semantic class, only the content (path hash +
//! index) and a size proxy, labelled `proxy_*`, never a vehicle.
//!
//! `CLANCY_BYTES_FLIGHT=1`: one photo of accepted-but-not-shown bytes
//! by stage, each byte in one stage only; stages nobody fed say `n/a`,
//! never a measured zero. The store writer is a separate column (work
//! repeated, not texture on its way to the screen) and kept textures
//! are not bytes in flight.
//!
//! Both say one line every 1,000 submissions, on the cadence
//! `CLANCY_TEX_AGE` already uses. Off: one OnceLock load per call, no
//! clock read, no lock, no allocation.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// Whether the mip-gap episodes are counted (`CLANCY_MIP_GAP=1`).
pub fn on() -> bool {
    crate::perf_flags::mip_gap()
}

/// Whether the bytes-in-flight photo is taken (`CLANCY_BYTES_FLIGHT=1`).
pub fn bytes_on() -> bool {
    crate::perf_flags::bytes_flight()
}

fn clock() -> u64 {
    static START: OnceLock<Instant> = OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Why an episode ended without sharpening.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Censor {
    WantedDown = 0,
    WantedUp = 1,
    SlotFreed = 2,
    Reused = 3,
}

const CENSORS: usize = 4;
const CENSOR_NAMES: [&str; CENSORS] = ["wanted_down", "wanted_up", "slot_freed", "reused"];
/// Time-to-sharp buckets, ms: to 16, 33, 50, 100, 250, 500, 1000,
/// 2500, over. The tail is what driving at speed feels.
const BUCKETS: usize = 9;

fn bucket(ms: u64) -> usize {
    match ms {
        0..=16 => 0,
        17..=33 => 1,
        34..=50 => 2,
        51..=100 => 3,
        101..=250 => 4,
        251..=500 => 5,
        501..=1000 => 6,
        1001..=2500 => 7,
        _ => 8,
    }
}

/// Size proxy buckets (never a semantic class): by the full texture's
/// bytes the caller passes.
pub fn proxy_of(size_bytes: u64) -> u8 {
    match size_bytes {
        0 => 0,               // proxy_unknown
        1..=65_536 => 1,      // proxy_small (to 64 KiB)
        65_537..=1_048_576 => 2, // proxy_medium (to 1 MiB)
        _ => 3,               // proxy_large
    }
}

const PROXIES: usize = 4;
const PROXY_NAMES: [&str; PROXIES] = ["proxy_unknown", "proxy_small", "proxy_medium", "proxy_large"];

#[derive(Clone, Copy)]
struct Episode {
    path: u32,
    index: u32,
    proxy: u8,
    wanted: u32,
    shown: u32,
    deficit_bytes: u64,
    visible: bool,
    layer_done: bool,
    started_ms: u64,
    last_ms: u64,
}

/// The episode machine, pure over synthetic events so it is tested
/// without the game. Keyed by texinfo; a content change under one
/// texinfo censors the old episode as reused (ABA guard).
#[derive(Default)]
pub struct Tracker {
    open: HashMap<u64, Episode>,
    /// Handle -> content, for the visible/layer join (F4). Bounded:
    /// cleared whole past the cap rather than growing without bound.
    handles: HashMap<u64, (u32, u32)>,
    pub opened: u64,
    pub opened_drop: u64,
    pub closed: u64,
    pub closed_visible: u64,
    pub censored: [u64; CENSORS],
    pub sharp_buckets: [u64; BUCKETS],
    pub sharp_visible_buckets: [u64; BUCKETS],
    pub layer_buckets: [u64; BUCKETS],
    pub sharp_sum_ms: u64,
    pub sharp_max_ms: u64,
    /// Deficit integrated over time: levels*ms and bytes*ms, and
    /// placeholder (shown 0, wanted > 0) ms. Accumulated between
    /// observations of the same texinfo, so a texture nobody asks
    /// about again contributes only to its last observation --
    /// declared in the line, not interpolated.
    pub deficit_level_ms: u64,
    pub deficit_byte_ms: u64,
    pub placeholder_ms: u64,
    pub proxy_deficit_level_ms: [u64; PROXIES],
    /// Cumulative deficit level-ms by content, for the top-n dump.
    pub by_content: HashMap<(u32, u32), u64>,
}

const HANDLES_CAP: usize = 65_536;
const CONTENT_CAP: usize = 65_536;

impl Tracker {
    fn integrate(&mut self, ep: &Episode, now_ms: u64) {
        let dt = now_ms.saturating_sub(ep.last_ms);
        if dt == 0 {
            return;
        }
        let deficit = u64::from(ep.wanted.saturating_sub(ep.shown));
        if deficit == 0 {
            return;
        }
        let level_ms = deficit.saturating_mul(dt);
        self.deficit_level_ms = self.deficit_level_ms.saturating_add(level_ms);
        self.deficit_byte_ms = self
            .deficit_byte_ms
            .saturating_add(ep.deficit_bytes.saturating_mul(dt));
        if ep.shown == 0 {
            self.placeholder_ms = self.placeholder_ms.saturating_add(dt);
        }
        let p = (ep.proxy as usize).min(PROXIES - 1);
        self.proxy_deficit_level_ms[p] =
            self.proxy_deficit_level_ms[p].saturating_add(level_ms);
        if self.by_content.len() < CONTENT_CAP || self.by_content.contains_key(&(ep.path, ep.index))
        {
            let e = self.by_content.entry((ep.path, ep.index)).or_insert(0);
            *e = e.saturating_add(level_ms);
        }
    }

    fn close_sharp(&mut self, ep: &Episode, now_ms: u64) {
        let ms = now_ms.saturating_sub(ep.started_ms);
        self.closed += 1;
        self.sharp_buckets[bucket(ms)] += 1;
        if ep.visible {
            self.closed_visible += 1;
            self.sharp_visible_buckets[bucket(ms)] += 1;
        }
        self.sharp_sum_ms = self.sharp_sum_ms.saturating_add(ms);
        self.sharp_max_ms = self.sharp_max_ms.max(ms);
    }

    /// One observation of a texinfo: wanted vs shown levels now.
    #[allow(clippy::too_many_arguments)]
    pub fn observe(
        &mut self,
        now_ms: u64,
        texinfo: u64,
        path: u32,
        index: u32,
        wanted: u32,
        shown: u32,
        deficit_bytes: u64,
        proxy: u8,
        born_drop: bool,
    ) {
        let deficit = wanted.saturating_sub(shown);
        match self.open.remove(&texinfo) {
            None => {
                if deficit > 0 {
                    self.opened += 1;
                    if born_drop {
                        self.opened_drop += 1;
                    }
                    self.open.insert(
                        texinfo,
                        Episode {
                            path,
                            index,
                            proxy,
                            wanted,
                            shown,
                            deficit_bytes,
                            visible: false,
                            layer_done: false,
                            started_ms: now_ms,
                            last_ms: now_ms,
                        },
                    );
                }
            }
            Some(mut ep) => {
                self.integrate(&ep, now_ms);
                if ep.path != path || ep.index != index {
                    // Slot/texinfo reused for another content: the old
                    // episode never sharpened.
                    self.censored[Censor::Reused as usize] += 1;
                    if deficit > 0 {
                        self.opened += 1;
                        if born_drop {
                            self.opened_drop += 1;
                        }
                        self.open.insert(
                            texinfo,
                            Episode {
                                path,
                                index,
                                proxy,
                                wanted,
                                shown,
                                deficit_bytes,
                                    visible: false,
                                layer_done: false,
                                started_ms: now_ms,
                                last_ms: now_ms,
                            },
                        );
                    }
                    return;
                }
                if deficit == 0 {
                    if wanted < ep.wanted && shown <= ep.shown {
                        // It sharpened because the title gave up.
                        self.censored[Censor::WantedDown as usize] += 1;
                    } else {
                        self.close_sharp(&ep, now_ms);
                    }
                    return;
                }
                if wanted > ep.wanted {
                    // A moving target: censor the old episode, open a
                    // new one at the new target.
                    self.censored[Censor::WantedUp as usize] += 1;
                    self.opened += 1;
                    ep = Episode {
                        path,
                        index,
                        proxy,
                        wanted,
                        shown,
                        deficit_bytes,
                        visible: ep.visible,
                        layer_done: false,
                        started_ms: now_ms,
                        last_ms: now_ms,
                    };
                    self.open.insert(texinfo, ep);
                    return;
                }
                ep.wanted = wanted;
                ep.shown = shown;
                ep.deficit_bytes = deficit_bytes;
                ep.proxy = proxy;
                ep.last_ms = now_ms;
                self.open.insert(texinfo, ep);
            }
        }
    }

    pub fn censor(&mut self, now_ms: u64, texinfo: u64, why: Censor) {
        if let Some(ep) = self.open.remove(&texinfo) {
            self.integrate(&ep, now_ms);
            self.censored[why as usize] += 1;
        }
    }

    pub fn note_handle(&mut self, handle: u64, path: u32, index: u32) {
        if self.handles.len() >= HANDLES_CAP {
            self.handles.clear();
        }
        self.handles.insert(handle, (path, index));
    }

    /// A drain's visible set named these handles: their open episodes
    /// join series V.
    pub fn mark_visible(&mut self, handles: &[u64]) {
        if handles.is_empty() || self.open.is_empty() {
            return;
        }
        let contents: std::collections::HashSet<(u32, u32)> = handles
            .iter()
            .filter_map(|h| self.handles.get(h).copied())
            .collect();
        if contents.is_empty() {
            return;
        }
        for ep in self.open.values_mut() {
            if contents.contains(&(ep.path, ep.index)) {
                ep.visible = true;
            }
        }
    }

    /// The layer recorded a group for this handle (its copy is on its
    /// way to the card): `t_layer_sharp` for the open episode of its
    /// content, apart from the title's own sharp time.
    pub fn note_layer_recorded(&mut self, now_ms: u64, handle: u64) {
        let Some(content) = self.handles.get(&handle).copied() else {
            return;
        };
        for ep in self.open.values_mut() {
            if (ep.path, ep.index) == content && !ep.layer_done {
                ep.layer_done = true;
                let ms = now_ms.saturating_sub(ep.started_ms);
                self.layer_buckets[bucket(ms)] += 1;
            }
        }
    }

    /// The top-n contents by cumulative deficit level-ms.
    pub fn top(&self, n: usize) -> Vec<((u32, u32), u64)> {
        let mut all: Vec<((u32, u32), u64)> =
            self.by_content.iter().map(|(&k, &v)| (k, v)).collect();
        all.sort_by_key(|&(_, v)| std::cmp::Reverse(v));
        all.truncate(n);
        all
    }

    pub fn open_count(&self) -> usize {
        self.open.len()
    }

    pub fn open_visible(&self) -> usize {
        self.open.values().filter(|e| e.visible).count()
    }

    pub fn open_deficit_bytes(&self) -> u64 {
        self.open.values().map(|e| e.deficit_bytes).sum()
    }

    fn line(&self, top_n: usize, skipped: u64) -> String {
        use std::fmt::Write;
        let mean = if self.closed > 0 {
            self.sharp_sum_ms as f64 / self.closed as f64
        } else {
            0.0
        };
        let mut s = format!(
            "mip gap (CLANCY_MIP_GAP), 1000 submissions: open {} (visible {}), deficit {:.2} MiB; \
             opened {} (by drop {}), closed sharp {} (visible {}), censored",
            self.open_count(),
            self.open_visible(),
            self.open_deficit_bytes() as f64 / 1_048_576.0,
            self.opened,
            self.opened_drop,
            self.closed,
            self.closed_visible,
        );
        for (i, name) in CENSOR_NAMES.iter().enumerate() {
            let _ = write!(s, " {name} {}", self.censored[i]);
        }
        let _ = write!(
            s,
            "; time-to-sharp ms mean {mean:.0} max {} buckets 16/33/50/100/250/500/1000/2500/> {:?} \
             visible {:?} layer {:?}; deficit {} level-ms {:.0} MiB-ms placeholder {} ms (to last observation); proxy level-ms",
            self.sharp_max_ms,
            self.sharp_buckets,
            self.sharp_visible_buckets,
            self.layer_buckets,
            self.deficit_level_ms,
            self.deficit_byte_ms as f64 / 1_048_576.0,
            self.placeholder_ms,
        );
        for (i, name) in PROXY_NAMES.iter().enumerate() {
            let _ = write!(s, " {name} {}", self.proxy_deficit_level_ms[i]);
        }
        if skipped > 0 {
            let _ = write!(s, "; skipped {skipped} (lock busy)");
        }
        if top_n > 0 {
            let _ = write!(s, "; top{top_n} content path/index=level-ms");
            for ((path, index), v) in self.top(top_n) {
                let _ = write!(s, " {path:#010x}/{index}={v}");
            }
        }
        s
    }
}

static TRACKER: Mutex<Option<Tracker>> = Mutex::new(None);
/// Observations skipped because the tracker lock was busy.
static SKIPPED: AtomicU64 = AtomicU64::new(0);

/// Runs `f` on the tracker without ever blocking the caller: the
/// residency update runs under the title's lock, so a busy tracker
/// skips the observation (counted) instead of adding a wait there.
fn with_tracker(f: impl FnOnce(&mut Tracker)) {
    if !on() {
        return;
    }
    match TRACKER.try_lock() {
        Ok(mut guard) => f(guard.get_or_insert_with(Tracker::default)),
        Err(_) => {
            SKIPPED.fetch_add(1, Relaxed);
        }
    }
}

/// One texinfo observed by the front end (`apps/clancy` residency
/// update / swap-in / release): wanted against shown levels.
#[allow(clippy::too_many_arguments)]
pub fn observe(
    texinfo: u64,
    path: u32,
    index: u32,
    wanted: u32,
    shown: u32,
    deficit_bytes: u64,
    size_bytes: u64,
    born_drop: bool,
) {
    if !on() {
        return;
    }
    let now = clock();
    with_tracker(|t| {
        t.observe(
            now,
            texinfo,
            path,
            index,
            wanted,
            shown,
            deficit_bytes,
            proxy_of(size_bytes),
            born_drop,
        )
    });
}

/// The slot was freed: its episode, if any, is censored.
pub fn slot_freed(texinfo: u64) {
    if !on() {
        return;
    }
    let now = clock();
    with_tracker(|t| t.censor(now, texinfo, Censor::SlotFreed));
}

/// A handle was handed out for this content (the visible/layer join).
pub fn note_handle(handle: u64, path: u32, index: u32) {
    if !on() {
        return;
    }
    with_tracker(|t| t.note_handle(handle, path, index));
}

/// A drain's visible set (series V join).
pub fn mark_visible(handles: &[u64]) {
    if !on() {
        return;
    }
    with_tracker(|t| t.mark_visible(handles));
}

/// The layer recorded a group for this handle (`t_layer_sharp`).
pub fn note_layer_recorded(handle: u64) {
    if !on() {
        return;
    }
    let now = clock();
    with_tracker(|t| t.note_layer_recorded(now, handle));
}

// ---- Bytes in flight (F3) ----

/// A stage of accepted-but-not-shown bytes. Each byte counts in one
/// stage; the store writer is reported apart, outside the total.
#[derive(Clone, Copy)]
#[repr(usize)]
pub enum Stage {
    /// DirectStorage waiting to start (destination bytes).
    DsQueued,
    /// DirectStorage running (destination bytes).
    DsRunning,
    /// Landing queue (executed, detile not landed).
    Landing,
    /// Mip ops queued for the drain (what waits after a take).
    MipQueue,
    /// Texture-events uploads queued.
    TexQueue,
    /// Store writer pending (apart: not on its way to the screen).
    StoreWriter,
}

const STAGES: usize = 6;
const STAGE_NAMES: [&str; STAGES] = [
    "ds_queued",
    "ds_running",
    "landing",
    "mip_queue",
    "tex_queue",
    "store_writer(apart)",
];
/// Gauges: bytes, items, fed-ever flag, peak bytes in the window.
static GAUGES: [[AtomicU64; 4]; STAGES] = [const { [const { AtomicU64::new(0) }; 4] }; STAGES];
/// The last drain chunk recorded: groups, bytes, largest group.
static CHUNK: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// A subsystem's current stage size. No-op with the flag off.
pub fn set_stage(stage: Stage, bytes: u64, items: u64) {
    if !bytes_on() {
        return;
    }
    let g = &GAUGES[stage as usize];
    g[0].store(bytes, Relaxed);
    g[1].store(items, Relaxed);
    g[2].store(1, Relaxed);
    g[3].fetch_max(bytes, Relaxed);
}

/// The drain chunk just recorded (the A/B piece size, F5).
pub fn note_chunk(groups: u64, bytes: u64, largest_group_bytes: u64) {
    if !bytes_on() {
        return;
    }
    CHUNK[0].store(groups, Relaxed);
    CHUNK[1].store(bytes, Relaxed);
    CHUNK[2].store(largest_group_bytes, Relaxed);
}

/// The photo: total of the fed stages on their way to the screen
/// (store writer excluded), and the line. Pure over a snapshot so
/// the no-double-count rule is unit-tested.
fn flight_line(snapshot: &[[u64; 4]; STAGES], chunk: [u64; 3], deficit_bytes: Option<u64>) -> String {
    use std::fmt::Write;
    let mut total = 0u64;
    let mut s = String::from("bytes in flight (CLANCY_BYTES_FLIGHT), 1000 submissions:");
    for (i, name) in STAGE_NAMES.iter().enumerate() {
        let [bytes, items, fed, peak] = snapshot[i];
        if fed == 0 {
            let _ = write!(s, " {name} n/a;");
            continue;
        }
        if i != Stage::StoreWriter as usize {
            total = total.saturating_add(bytes);
        }
        let _ = write!(
            s,
            " {name} {:.2} MiB ({} items, peak {:.2});",
            bytes as f64 / 1_048_576.0,
            items,
            peak as f64 / 1_048_576.0
        );
    }
    let _ = write!(
        s,
        " total on its way {:.2} MiB; last drain chunk {} groups {:.2} MiB largest group {:.2} MiB",
        total as f64 / 1_048_576.0,
        chunk[0],
        chunk[1] as f64 / 1_048_576.0,
        chunk[2] as f64 / 1_048_576.0,
    );
    if let Some(d) = deficit_bytes {
        let _ = write!(s, "; mip deficit {:.2} MiB", d as f64 / 1_048_576.0);
    }
    s
}

/// One submission done: every 1,000, the mip-gap and bytes-in-flight
/// lines. Called from the texture drain's submission cadence; a
/// no-op with both flags off.
pub fn window_tick() {
    if !on() && !bytes_on() {
        return;
    }
    static SUBMISSIONS: AtomicU64 = AtomicU64::new(0);
    let n = SUBMISSIONS.fetch_add(1, Relaxed) + 1;
    if !n.is_multiple_of(1000) {
        return;
    }
    let mut deficit = None;
    if on() {
        let top_n = crate::perf_flags::mip_gap_top();
        if let Ok(mut guard) = TRACKER.try_lock() {
            if let Some(t) = guard.as_ref() {
                deficit = Some(t.open_deficit_bytes());
                tracing::info!("{}", t.line(top_n, SKIPPED.swap(0, Relaxed)));
            }
            // Window counters restart; open episodes and the
            // cumulative top-n carry over.
            if let Some(t) = guard.as_mut() {
                t.opened = 0;
                t.opened_drop = 0;
                t.closed = 0;
                t.closed_visible = 0;
                t.censored = [0; CENSORS];
                t.sharp_buckets = [0; BUCKETS];
                t.sharp_visible_buckets = [0; BUCKETS];
                t.layer_buckets = [0; BUCKETS];
                t.sharp_sum_ms = 0;
                t.sharp_max_ms = 0;
                t.deficit_level_ms = 0;
                t.deficit_byte_ms = 0;
                t.placeholder_ms = 0;
                t.proxy_deficit_level_ms = [0; PROXIES];
            }
        }
    }
    if bytes_on() {
        let snapshot = GAUGES.each_ref().map(|g| {
            [
                g[0].load(Relaxed),
                g[1].load(Relaxed),
                g[2].load(Relaxed),
                g[3].swap(0, Relaxed),
            ]
        });
        let chunk = CHUNK.each_ref().map(|c| c.load(Relaxed));
        tracing::info!("{}", flight_line(&snapshot, chunk, deficit));
    }
}

// ---- DirectX dump probe decoding (frente B) ----

/// `D3D12_DUMP_FILE_DRIVER_OPTIONS` mask as words (spec
/// D3D12GpuDumps v0.03): 0x1 no, 0x2 medium, 0x4 high overhead,
/// 0x8 no data, 0x10 shader registers, 0x20 resources, 0x40 markers.
pub fn dump_options_text(mask: u32) -> String {
    const NAMES: [(u32, &str); 7] = [
        (0x1, "no_overhead"),
        (0x2, "medium_overhead"),
        (0x4, "high_overhead"),
        (0x8, "no_data"),
        (0x10, "shader_registers"),
        (0x20, "resources"),
        (0x40, "event_markers"),
    ];
    let mut parts: Vec<&str> = NAMES
        .iter()
        .filter(|(bit, _)| mask & bit != 0)
        .map(|(_, name)| *name)
        .collect();
    let unknown = mask & !0x7f;
    if parts.is_empty() && unknown == 0 {
        return "none".into();
    }
    let mut s = parts.join("|");
    if unknown != 0 {
        if !s.is_empty() {
            s.push('|');
        }
        s.push_str(&format!("unknown_{unknown:#x}"));
    }
    let _ = &mut parts;
    s
}

/// `D3D12_DUMP_FILE_DRIVER_TIER` as a word.
pub fn dump_tier_text(tier: i32) -> &'static str {
    match tier {
        0 => "not_supported",
        1 => "tier_1(medium/high overhead)",
        2 => "tier_2(no overhead + options)",
        _ => "unknown",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_episode_opens_sharpens_and_is_timed() {
        let mut t = Tracker::default();
        t.observe(0, 10, 1, 2, 4, 2, 1_000_000, 3, false);
        assert_eq!(t.open_count(), 1);
        t.observe(100, 10, 1, 2, 4, 3, 250_000, 3, false);
        t.observe(300, 10, 1, 2, 4, 4, 0, 3, false);
        assert_eq!(t.open_count(), 0);
        assert_eq!(t.closed, 1);
        assert_eq!(t.sharp_max_ms, 300);
        assert_eq!(t.sharp_buckets[bucket(300)], 1);
        // Deficit integrated: 2 levels x 100 ms + 1 x 200 ms.
        assert_eq!(t.deficit_level_ms, 400);
        assert_eq!(t.top(1), vec![((1, 2), 400)]);
    }

    #[test]
    fn giving_up_is_censored_not_sharp() {
        let mut t = Tracker::default();
        t.observe(0, 10, 1, 2, 4, 2, 10, 2, false);
        t.observe(50, 10, 1, 2, 2, 2, 0, 2, false);
        assert_eq!(t.closed, 0);
        assert_eq!(t.censored[Censor::WantedDown as usize], 1);
    }

    #[test]
    fn a_rising_target_censors_and_reopens() {
        let mut t = Tracker::default();
        t.observe(0, 10, 1, 2, 3, 2, 10, 2, false);
        t.observe(50, 10, 1, 2, 5, 2, 10, 2, false);
        assert_eq!(t.censored[Censor::WantedUp as usize], 1);
        assert_eq!(t.opened, 2);
        assert_eq!(t.open_count(), 1);
        t.censor(80, 10, Censor::SlotFreed);
        assert_eq!(t.censored[Censor::SlotFreed as usize], 1);
        assert_eq!(t.open_count(), 0);
    }

    #[test]
    fn reuse_and_drop_and_placeholder_are_counted_apart() {
        let mut t = Tracker::default();
        t.observe(0, 10, 1, 2, 4, 0, 10, 3, true);
        assert_eq!(t.opened_drop, 1);
        t.observe(40, 10, 9, 9, 4, 0, 10, 3, false);
        assert_eq!(t.censored[Censor::Reused as usize], 1);
        assert_eq!(t.placeholder_ms, 40);
        assert_eq!(t.open_count(), 1);
    }

    #[test]
    fn visible_and_layer_join_by_content() {
        let mut t = Tracker::default();
        t.observe(0, 10, 7, 8, 4, 2, 10, 3, false);
        t.note_handle(100, 7, 8);
        t.mark_visible(&[100]);
        assert_eq!(t.open_visible(), 1);
        t.note_layer_recorded(120, 100);
        assert_eq!(t.layer_buckets[bucket(120)], 1);
        // Once only.
        t.note_layer_recorded(200, 100);
        assert_eq!(t.layer_buckets.iter().sum::<u64>(), 1);
        t.observe(300, 10, 7, 8, 4, 4, 0, 3, false);
        assert_eq!(t.closed_visible, 1);
    }

    #[test]
    fn bytes_flight_total_excludes_store_and_unfed_is_na() {
        let mut snap = [[0u64; 4]; STAGES];
        snap[Stage::DsQueued as usize] = [1 << 20, 3, 1, 2 << 20];
        snap[Stage::MipQueue as usize] = [2 << 20, 5, 1, 2 << 20];
        snap[Stage::StoreWriter as usize] = [9 << 20, 1, 1, 9 << 20];
        let line = flight_line(&snap, [4, 1 << 20, 1 << 19], Some(3 << 20));
        assert!(line.contains("total on its way 3.00 MiB"), "{line}");
        assert!(line.contains("landing n/a"), "{line}");
        assert!(line.contains("store_writer(apart) 9.00 MiB"), "{line}");
        assert!(line.contains("mip deficit 3.00 MiB"), "{line}");
    }

    #[test]
    fn dump_mask_and_tier_decode() {
        assert_eq!(dump_options_text(0), "none");
        assert_eq!(
            dump_options_text(0x2 | 0x4 | 0x40),
            "medium_overhead|high_overhead|event_markers"
        );
        assert!(dump_options_text(0x80).contains("unknown_0x80"));
        assert_eq!(dump_tier_text(0), "not_supported");
        assert!(dump_tier_text(1).starts_with("tier_1"));
    }

    #[test]
    fn proxy_buckets_are_size_only() {
        assert_eq!(proxy_of(0), 0);
        assert_eq!(proxy_of(1024), 1);
        assert_eq!(proxy_of(500_000), 2);
        assert_eq!(proxy_of(50_000_000), 3);
    }
}
