//! BIGBIG V4.01 Bogdy/LARP remaining cells. Every piece opt-in OFF,
//! runtime-only; equivalents already present (heapfeed mapped-direct,
//! scratch chunks, submit coalesce/ahead, mesh warm, governor,
//! wave32/shader-opt, 87 AMD replace shaders) are not duplicated.
//! No gain claimed: A/B same route, no Frame Generation.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
pub(crate) const SLAB_MAX: u64 = 48 << 10;
/// Geometric slab class for a small scratch reservation, pure:
/// 256 B doubling to 48 KiB; above that no slab (standing chunk).
pub(crate) fn slab_class(len: u64) -> Option<u64> {
    if len == 0 || len > SLAB_MAX { return None; }
    let mut c = 256u64;
    while c < len { c = (c * 2).min(SLAB_MAX); }
    Some(c)
}
pub(crate) fn slab_alloc(len: u64, enabled: bool) -> u64 {
    let exact = len.max(1).next_multiple_of(256);
    if enabled { slab_class(len).unwrap_or(exact).max(exact) } else { exact }
}
static SLAB_HITS: AtomicU64 = AtomicU64::new(0);
static SLAB_WASTE: AtomicU64 = AtomicU64::new(0);
pub(crate) fn note_slab(len: u64, alloc: u64) {
    if alloc > len { SLAB_WASTE.fetch_add(alloc - len, Relaxed); }
    let n = SLAB_HITS.fetch_add(1, Relaxed) + 1;
    if n % 10000 == 0 { tracing::info!(hits=n, waste=SLAB_WASTE.load(Relaxed), "impl401 direct slab (CLANCY_DIRECT_SLAB)"); }
}
static FED_DIRECT: AtomicU64 = AtomicU64::new(0);
static FED_STAGING: AtomicU64 = AtomicU64::new(0);
pub(crate) fn note_fed(direct: bool) {
    let n = if direct { FED_DIRECT.fetch_add(1, Relaxed) + 1 } else { FED_STAGING.fetch_add(1, Relaxed) + 1 };
    if crate::perf_flags::bogdy_audit_stats() && n % 100 == 0 {
        tracing::info!(direct=FED_DIRECT.load(Relaxed), staging=FED_STAGING.load(Relaxed), "impl401 heap direct ratio");
    }
}
/// Sendprep split decision, pure: only proven-disjoint groups may
/// split; texture/drain, settle/relay, flush/signals, descriptor
/// publication and small/heap/pieces are always vetoed (front B).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SendGroup { PoolInit, Object, Texture, SmallHeap, Pieces, Flush }
pub(crate) fn sendprep_may_split(enabled: bool, group: SendGroup, disjoint_proven: bool, coalesce: bool, submit_ahead: bool) -> bool {
    enabled && coalesce && !submit_ahead && disjoint_proven
        && matches!(group, SendGroup::PoolInit | SendGroup::Object)
}
/// VRAM guard hysteresis, pure: enter >=90% twice, target 88,
/// exit <=85% five looks; band holds. Shadow first, always.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Guard { pub inside: bool, pub hot: u8, pub cool: u8 }
impl Guard {
    pub(crate) const fn new() -> Self { Self { inside: false, hot: 0, cool: 0 } }
    pub(crate) fn look(&mut self, pct: u64) -> bool {
        if self.inside {
            if pct <= 85 { self.cool = self.cool.saturating_add(1); if self.cool >= 5 { self.inside = false; self.cool = 0; self.hot = 0; } }
            else { self.cool = 0; }
        } else if pct >= 90 {
            self.hot = self.hot.saturating_add(1);
            if self.hot >= 2 { self.inside = true; self.hot = 0; }
        } else { self.hot = 0; }
        self.inside
    }
    pub(crate) fn shed_due(&self, pct: u64) -> bool { self.inside && pct > 88 }
}
/// Prebind wanted, pure: worker-made, not holding, not mesh
/// (mesh warm owns mesh), kind selected by the flag word.
pub(crate) fn prebind_wanted(word: &str, mesh: bool, compute: bool, worker: bool, holding: bool) -> bool {
    if mesh || !worker || holding { return false; }
    match word { "graphics" => !compute, "compute" => compute, "all" => true, _ => false }
}
pub(crate) fn note_vram_guard(used: u64, budget: u64) {
    let word = crate::perf_flags::vram_guard();
    if word == "off" || budget == 0 { return; }
    static G: std::sync::Mutex<Guard> = std::sync::Mutex::new(Guard::new());
    let pct = used.saturating_mul(100) / budget;
    let mut g = G.lock().unwrap_or_else(|e| e.into_inner());
    let was = g.inside; let inside = g.look(pct);
    if inside != was { tracing::info!(pct, inside, word, "impl401 VRAM guard hysteresis 90/88/85"); }
}
static COMPILE_SEEN: AtomicU64 = AtomicU64::new(0);
pub(crate) fn note_compile() {
    if crate::perf_flags::shader_compile_stats() {
        let n = COMPILE_SEEN.fetch_add(1, Relaxed) + 1;
        if n % 1000 == 0 { tracing::info!(made=n, "impl401 shader compile stats (dedup candidate count)"); }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn slab_classes_bounded() {
        assert_eq!(slab_class(1), Some(256));
        assert_eq!(slab_class(257), Some(512));
        assert_eq!(slab_class(48 << 10), Some(48 << 10));
        assert_eq!(slab_class((48 << 10) + 1), None);
        assert_eq!(slab_alloc(300, false), 512);
        assert_eq!(slab_alloc(300, true), 512);
        assert_eq!(slab_alloc(70000, true), 70144);
    }
    #[test] fn sendprep_vetoes() {
        assert!(sendprep_may_split(true, SendGroup::PoolInit, true, true, false));
        assert!(!sendprep_may_split(true, SendGroup::Texture, true, true, false));
        assert!(!sendprep_may_split(true, SendGroup::PoolInit, false, true, false));
        assert!(!sendprep_may_split(true, SendGroup::PoolInit, true, true, true));
        assert!(!sendprep_may_split(false, SendGroup::PoolInit, true, true, false));
    }
    #[test] fn guard_hysteresis() {
        let mut g = Guard::new();
        assert!(!g.look(95)); assert!(g.look(91)); assert!(g.shed_due(89)); assert!(!g.shed_due(88));
        for _ in 0..4 { assert!(g.look(80)); } assert!(!g.look(80));
    }
    #[test] fn prebind_matrix() {
        assert!(prebind_wanted("graphics", false, false, true, false));
        assert!(!prebind_wanted("graphics", false, true, true, false));
        assert!(prebind_wanted("all", false, true, true, false));
        assert!(!prebind_wanted("all", true, false, true, false));
        assert!(!prebind_wanted("off", false, false, true, false));
    }
}
