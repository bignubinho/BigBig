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
/// V4.21: `CLANCY_TEX_TTV=1` alone also turns the episodes on
/// (the stages live on the same episode; the mip-gap line then
/// comes out too, declared in the cell note) -- a TTV switch
/// that counted nothing alone would be a dead button.
pub fn on() -> bool {
    crate::perf_flags::mip_gap() || crate::perf_flags::tex_ttv()
}

/// Whether the time-to-visible stages are stamped
/// (`CLANCY_TEX_TTV=1`, V4.21): decode/detile/admitted/
/// recorded/resident/first-draw deltas of visible episodes,
/// counted apart in the `tex ttv v1` line. Counters only.
pub fn ttv_on() -> bool {
    crate::perf_flags::tex_ttv()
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
    /// V4.21 TTV stamps, ms on `clock()`: decode, detile,
    /// admitted, first draw. Missing is `n/a`, never zero.
    stage_ms: [Option<u64>; 4],
    layer_ms: Option<u64>,
    buffers: u32,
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
    /// Content -> open texinfos, so a stage stamp by handle is
    /// O(1) instead of a scan of every open episode.
    by_content_open: HashMap<(u32, u32), Vec<u64>>,
    /// V4.21 TTV window aggregates over visible episodes closed
    /// sharp: per delta count/sum/buckets/`na` (a missing stamp
    /// is counted apart, never as zero), plus the censored and
    /// no-draw counts. Delta order: request->decode,
    /// decode->detile, detile->admitted, admitted->recorded,
    /// recorded->resident, request->first_draw,
    /// resident->first_draw (only when the draw came after
    /// resident; a draw before sharp is `draw_before_sharp`).
    pub ttv_count: [u64; TTV_DELTAS],
    pub ttv_sum_ms: [u64; TTV_DELTAS],
    pub ttv_buckets: [[u64; BUCKETS]; TTV_DELTAS],
    pub ttv_na: [u64; TTV_DELTAS],
    pub ttv_closed_visible: u64,
    pub ttv_closed_no_draw: u64,
    pub ttv_draw_before_sharp: u64,
    pub ttv_censored_visible: u64,
    pub ttv_admitted_requeued: u64,
    pub ttv_buffers: u64,
}

const TTV_DELTAS: usize = 7;
const TTV_NAMES: [&str; TTV_DELTAS] = [
    "request_decode", "decode_detile", "detile_admitted",
    "admitted_recorded", "recorded_resident",
    "request_first_draw", "resident_first_draw",
];
/// Stage stamp kinds (`stage_ms` order).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TtvStage {
    Decode = 0,
    Detile = 1,
    Admitted = 2,
    FirstDraw = 3,
}

const HANDLES_CAP: usize = 65_536;
const CONTENT_CAP: usize = 65_536;

impl Tracker {
    fn index_add(&mut self, path: u32, index: u32, texinfo: u64) {
        let v = self.by_content_open.entry((path, index)).or_default();
        if !v.contains(&texinfo) {
            v.push(texinfo);
        }
    }

    fn index_remove(&mut self, path: u32, index: u32, texinfo: u64) {
        if let Some(v) = self.by_content_open.get_mut(&(path, index)) {
            v.retain(|&t| t != texinfo);
            if v.is_empty() {
                self.by_content_open.remove(&(path, index));
            }
        }
    }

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
        if ep.visible {
            self.ttv_closed_visible += 1;
            self.ttv_buffers = self.ttv_buffers.saturating_add(u64::from(ep.buffers));
            let [decode, detile, admitted, first_draw] = ep.stage_ms;
            let deltas: [Option<u64>; TTV_DELTAS] = [
                decode.map(|t| t.saturating_sub(ep.started_ms)),
                match (decode, detile) {
                    (Some(a), Some(b)) => Some(b.saturating_sub(a)),
                    _ => None,
                },
                match (detile, admitted) {
                    (Some(a), Some(b)) => Some(b.saturating_sub(a)),
                    _ => None,
                },
                match (admitted, ep.layer_ms) {
                    (Some(a), Some(b)) => Some(b.saturating_sub(a)),
                    _ => None,
                },
                ep.layer_ms.map(|t| now_ms.saturating_sub(t)),
                first_draw.map(|t| t.saturating_sub(ep.started_ms)),
                first_draw.and_then(|t| t.checked_sub(now_ms)),
            ];
            for (i, delta) in deltas.into_iter().enumerate() {
                match delta {
                    Some(ms) => {
                        self.ttv_count[i] += 1;
                        self.ttv_sum_ms[i] = self.ttv_sum_ms[i].saturating_add(ms);
                        self.ttv_buckets[i][bucket(ms)] += 1;
                    }
                    None => self.ttv_na[i] += 1,
                }
            }
            match first_draw {
                None => self.ttv_closed_no_draw += 1,
                Some(t) if t < now_ms => self.ttv_draw_before_sharp += 1,
                Some(_) => {}
            }
        }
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
        let existing = self.open.remove(&texinfo);
        if let Some(ep) = &existing {
            self.index_remove(ep.path, ep.index, texinfo);
        }
        match existing {
            None => {
                if deficit > 0 {
                    self.opened += 1;
                    if born_drop {
                        self.opened_drop += 1;
                    }
                    self.index_add(path, index, texinfo);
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
                            stage_ms: [None; 4],
                            layer_ms: None,
                            buffers: 0,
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
                    if ep.visible {
                        self.ttv_censored_visible += 1;
                    }
                    if deficit > 0 {
                        self.opened += 1;
                        if born_drop {
                            self.opened_drop += 1;
                        }
                        self.index_add(path, index, texinfo);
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
                                stage_ms: [None; 4],
                                layer_ms: None,
                                buffers: 0,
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
                        if ep.visible {
                            self.ttv_censored_visible += 1;
                        }
                    } else {
                        self.close_sharp(&ep, now_ms);
                    }
                    return;
                }
                if wanted > ep.wanted {
                    // A moving target: censor the old episode, open a
                    // new one at the new target.
                    self.censored[Censor::WantedUp as usize] += 1;
                    if ep.visible {
                        self.ttv_censored_visible += 1;
                    }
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
                        stage_ms: [None; 4],
                        layer_ms: None,
                        buffers: 0,
                        started_ms: now_ms,
                        last_ms: now_ms,
                    };
                    self.index_add(path, index, texinfo);
                    self.open.insert(texinfo, ep);
                    return;
                }
                ep.wanted = wanted;
                ep.shown = shown;
                ep.deficit_bytes = deficit_bytes;
                ep.proxy = proxy;
                ep.last_ms = now_ms;
                self.index_add(ep.path, ep.index, texinfo);
                self.open.insert(texinfo, ep);
            }
        }
    }

    pub fn censor(&mut self, now_ms: u64, texinfo: u64, why: Censor) {
        if let Some(ep) = self.open.remove(&texinfo) {
            self.index_remove(ep.path, ep.index, texinfo);
            self.integrate(&ep, now_ms);
            self.censored[why as usize] += 1;
            if ep.visible {
                self.ttv_censored_visible += 1;
            }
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
        let texinfos = self.by_content_open.get(&content).cloned().unwrap_or_default();
        for texinfo in texinfos {
            if let Some(ep) = self.open.get_mut(&texinfo)
                && !ep.layer_done
            {
                ep.layer_done = true;
                ep.layer_ms = Some(now_ms);
                let ms = now_ms.saturating_sub(ep.started_ms);
                self.layer_buckets[bucket(ms)] += 1;
            }
        }
    }

    /// A TTV stage stamp for the open episodes of `handle`'s
    /// content (V4.21). Decode/detile are last-wins (sharp needs
    /// every buffer; buffers counted), admitted/first-draw
    /// first-wins. No open episode: nothing (the stamp is not
    /// kept for a future episode of the same content).
    pub fn note_stage(&mut self, now_ms: u64, handle: u64, stage: TtvStage) {
        let Some(content) = self.handles.get(&handle).copied() else {
            return;
        };
        let texinfos = self.by_content_open.get(&content).cloned().unwrap_or_default();
        for texinfo in texinfos {
            if let Some(ep) = self.open.get_mut(&texinfo) {
                match stage {
                    TtvStage::Decode => {
                        ep.stage_ms[0] = Some(now_ms);
                        ep.buffers = ep.buffers.saturating_add(1);
                    }
                    TtvStage::Detile => ep.stage_ms[1] = Some(now_ms),
                    TtvStage::Admitted => {
                        if ep.stage_ms[2].is_none() {
                            ep.stage_ms[2] = Some(now_ms);
                        }
                    }
                    TtvStage::FirstDraw => {
                        if ep.stage_ms[3].is_none() {
                            ep.stage_ms[3] = Some(now_ms);
                        }
                    }
                }
            }
        }
    }

    /// An admitted group was given back by the drain budget
    /// (V4.21): counted, and the admitted stamp is cleared so
    /// the admission that records is the one that stands --
    /// otherwise `detile_admitted` would flatter the drain.
    pub fn note_admitted_requeued(&mut self, handle: u64) {
        let Some(content) = self.handles.get(&handle).copied() else {
            return;
        };
        let texinfos = self.by_content_open.get(&content).cloned().unwrap_or_default();
        let mut any = false;
        for texinfo in texinfos {
            if let Some(ep) = self.open.get_mut(&texinfo)
                && ep.stage_ms[2].take().is_some()
            {
                any = true;
            }
        }
        if any {
            self.ttv_admitted_requeued += 1;
        }
    }

    /// The `tex ttv v1` line: visible episodes closed sharp in
    /// the window, per-delta count/mean/buckets/`na`. The delta
    /// means do not promise to sum to the total (the `na`
    /// populations differ); the counts say so. `decode` is
    /// bytes landed ready to detile (the DS split stays the
    /// DS_STATS aggregate), `first_draw` is bind-for-draw, not
    /// a pixel on screen -- both declared in the line.
    fn ttv_line(&self, skipped: u64) -> String {
        use std::fmt::Write;
        let mut s = format!(
            "tex ttv v1 (CLANCY_TEX_TTV), 1000 submissions: closed_visible={} \
             closed_no_draw={} draw_before_sharp={} censored_visible={} \
             admitted_requeued={} buffers={} skipped={}",
            self.ttv_closed_visible,
            self.ttv_closed_no_draw,
            self.ttv_draw_before_sharp,
            self.ttv_censored_visible,
            self.ttv_admitted_requeued,
            self.ttv_buffers,
            skipped,
        );
        for i in 0..TTV_DELTAS {
            let mean = if self.ttv_count[i] > 0 {
                self.ttv_sum_ms[i] as f64 / self.ttv_count[i] as f64
            } else {
                0.0
            };
            let _ = write!(
                s,
                " {}_n={} {}_mean_ms={mean:.0} {}_na={} {}_buckets={:?}",
                TTV_NAMES[i], self.ttv_count[i],
                TTV_NAMES[i], TTV_NAMES[i], self.ttv_na[i],
                TTV_NAMES[i], self.ttv_buckets[i],
            );
        }
        s.push_str(" decode=landed_ready_to_detile first_draw=bind_for_draw_not_pixel");
        s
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
    if ttv_on() {
        bloom_set(handle);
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

/// Lock-free bloom of handles handed out while TTV is on, so
/// the draw bind path pays one atomic load, not a tracker
/// lookup, for the overwhelming majority of binds. A false
/// positive only costs the lookup; bits are cleared when the
/// tracker empties (a handle handed out before that and drawn
/// after may miss its first-draw stamp: counted `na`,
/// declared, never a wait).
static TTV_BLOOM: [AtomicU64; 128] = [const { AtomicU64::new(0) }; 128];

fn bloom_bit(handle: u64) -> (usize, u64) {
    let h = handle.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
    ((h % (128 * 64)) as usize / 64, 1u64 << (h % 64))
}

fn bloom_set(handle: u64) {
    let (at, bit) = bloom_bit(handle);
    TTV_BLOOM[at].fetch_or(bit, Relaxed);
}

fn bloom_contains(handle: u64) -> bool {
    let (at, bit) = bloom_bit(handle);
    TTV_BLOOM[at].load(Relaxed) & bit != 0
}

fn bloom_clear() {
    for cell in &TTV_BLOOM {
        cell.store(0, Relaxed);
    }
}

/// A TTV stage stamp by handle (V4.21). Try-lock like every
/// tracker note: a busy tracker skips (counted), never waits
/// on landing, the drain or a draw.
pub fn note_stage(handle: u64, stage: TtvStage) {
    if !ttv_on() {
        return;
    }
    if stage == TtvStage::FirstDraw && !bloom_contains(handle) {
        return;
    }
    let now = clock();
    with_tracker(|t| t.note_stage(now, handle, stage));
}

/// An admitted group given back by the drain budget (V4.21).
pub fn note_admitted_requeued(handle: u64) {
    if !ttv_on() {
        return;
    }
    with_tracker(|t| t.note_admitted_requeued(handle));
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
                let skipped = SKIPPED.swap(0, Relaxed);
                tracing::info!("{}", t.line(top_n, skipped));
                if ttv_on() {
                    tracing::info!("{}", t.ttv_line(skipped));
                }
                if t.open_count() == 0 {
                    bloom_clear();
                }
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
                t.ttv_count = [0; TTV_DELTAS];
                t.ttv_sum_ms = [0; TTV_DELTAS];
                t.ttv_buckets = [[0; BUCKETS]; TTV_DELTAS];
                t.ttv_na = [0; TTV_DELTAS];
                t.ttv_closed_visible = 0;
                t.ttv_closed_no_draw = 0;
                t.ttv_draw_before_sharp = 0;
                t.ttv_censored_visible = 0;
                t.ttv_admitted_requeued = 0;
                t.ttv_buffers = 0;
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
    fn ttv_stages_decompose_a_visible_episode() {
        let mut t = Tracker::default();
        t.observe(0, 10, 7, 8, 4, 2, 10, 3, false);
        t.note_handle(100, 7, 8);
        t.mark_visible(&[100]);
        t.note_stage(40, 100, TtvStage::Decode);
        t.note_stage(55, 100, TtvStage::Decode); // last wins, 2 buffers
        t.note_stage(70, 100, TtvStage::Detile);
        t.note_stage(90, 100, TtvStage::Admitted);
        t.note_admitted_requeued(100); // stamp cleared, counted
        t.note_stage(120, 100, TtvStage::Admitted);
        t.note_stage(130, 100, TtvStage::Admitted); // first wins
        t.note_layer_recorded(150, 100);
        t.note_stage(180, 100, TtvStage::FirstDraw);
        t.observe(200, 10, 7, 8, 4, 4, 0, 3, false);
        assert_eq!(t.ttv_closed_visible, 1);
        assert_eq!(t.ttv_buffers, 2);
        assert_eq!(t.ttv_admitted_requeued, 1);
        // 55, 15, 50, 30, 50, 180; draw before resident: na apart.
        assert_eq!(t.ttv_sum_ms, [55, 15, 50, 30, 50, 180, 0]);
        assert_eq!(t.ttv_count, [1, 1, 1, 1, 1, 1, 0]);
        assert_eq!(t.ttv_na, [0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(t.ttv_draw_before_sharp, 1);
        assert_eq!(t.ttv_closed_no_draw, 0);
        let line = t.ttv_line(3);
        assert!(line.starts_with("tex ttv v1 (CLANCY_TEX_TTV)"), "{line}");
        assert!(line.contains("request_decode_mean_ms=55"), "{line}");
        assert!(line.contains("skipped=3"), "{line}");
        // Index cleaned on close: no stale content entry.
        assert!(t.by_content_open.is_empty());
    }

    #[test]
    fn ttv_missing_stamps_are_na_never_zero_and_reuse_does_not_inherit() {
        let mut t = Tracker::default();
        t.observe(0, 10, 7, 8, 4, 2, 10, 3, false);
        t.note_handle(100, 7, 8);
        t.mark_visible(&[100]);
        t.observe(300, 10, 7, 8, 4, 4, 0, 3, false);
        assert_eq!(t.ttv_count, [0; TTV_DELTAS]);
        assert_eq!(t.ttv_na, [1; TTV_DELTAS]);
        assert_eq!(t.ttv_closed_no_draw, 1);
        // Reused texinfo, another content: old stamps do not carry.
        t.observe(400, 10, 7, 8, 4, 2, 10, 3, false);
        t.note_stage(450, 100, TtvStage::Decode);
        t.observe(500, 10, 9, 9, 4, 2, 10, 3, false);
        assert_eq!(t.censored[Censor::Reused as usize], 1);
        t.note_handle(101, 9, 9);
        t.mark_visible(&[101]);
        t.observe(900, 10, 9, 9, 4, 4, 0, 3, false);
        assert_eq!(t.ttv_count[0], 0, "decode stamp inherited across reuse");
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
