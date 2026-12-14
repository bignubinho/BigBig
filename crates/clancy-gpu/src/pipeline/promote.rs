//! Promoted table bindings (`CLANCY_PROMOTE_BINDINGS`, default off,
//! `clancy_shader::emit::promote_bindings`): a fixed buffer CBV/SRV entry
//! of a view table bound as a root descriptor, instead of through the
//! table's list (`SLOT_TABLES`) and `ResourceDescriptorHeap[]`.
//!
//! What is here: the 64-DWORD root-signature budget counted before
//! anything is serialized, the deterministic decision of what promotes
//! under it, the root parameters `super::host` emits for what the
//! decision admits, and the binding a stage carries to the draw
//! (`crate::draw` resolves its host address there, zeros when it cannot).
//! A translation now declares candidates
//! (`clancy_shader::emit::PromotedCandidate`: fixed constant-view table
//! entries, capped per stage, registers fixed in
//! [`PROMOTE_SPACE`]), and with the flag on the admitted ones are
//! emitted and bound. What is not here yet: the shader reading the root
//! descriptor in place of the heap handle. The DXIL still reads through
//! the table's list and the view heap, so the emitted descriptors are
//! unused, and a candidate the budget drops is the legacy ABI whole --
//! partial promotion is safe precisely, and only, while that holds.
//! The step that makes the shader read a promoted descriptor must
//! first close the gap between the per-pipeline decision and the
//! per-shader translation (a cap the measured legacy cost proves fits,
//! or a legacy variant to fall back to), and settle what a read past
//! the view's end and a misaligned constant address do there, where
//! the heap form and the resolver's zeros differ. Until then nothing
//! here claims the promotion is active, let alone faster.
//!
//! Rules the decision keeps, whatever declares the candidates:
//!
//! * The flag off promotes nothing: the legacy ABI, byte for byte, so
//!   caches, the warm manifest and an A/B stay clean.
//! * A candidate that does not fit the budget falls back to the legacy
//!   ABI of that pipeline, never to no pipeline: serialization refusing
//!   an over-budget root signature is the failure this counting exists
//!   to move earlier and make partial.
//! * Promotion is partial and deterministic: candidates in a stable
//!   order (stage, table, entry), each admitted while the total stays
//!   under the budget less a margin, so the ABI is a pure function of
//!   the pipeline, not of creation order or global state.
//! * Only a buffer CBV or SRV at a fixed entry is a candidate. A
//!   texture has no root descriptor in D3D12, a sampler is static or
//!   heap, and a promoted UAV would lose the size bound its one-view
//!   table imposes on the shader's writes.

/// The D3D12 root-signature size limit, in DWORDs: root constants cost
/// their count, a root descriptor 2, a descriptor table 1, a static
/// sampler 0.
pub(crate) const ROOT_SIGNATURE_DWORD_BUDGET: u32 = 64;

/// DWORDs kept free under [`ROOT_SIGNATURE_DWORD_BUDGET`] when promoting:
/// the limit is a cliff (serialization refuses the whole signature), and
/// a stage variant (the quad mask pixel stage) is laid out by the same
/// counting, so the margin is headroom, not slack to spend later.
pub(crate) const PROMOTE_MARGIN_DWORDS: u32 = 4;

/// What one promoted binding adds: a root descriptor. It returns nothing
/// while the table lists stay for the stage's other entries; the lists'
/// own DWORD comes back only when every entry a stage reads through
/// them is promoted, which no candidate list can promise yet.
pub(crate) const PROMOTED_DESCRIPTOR_DWORDS: u32 = 2;

/// The register space a promoted binding declares in
/// (`clancy_shader::emit::PROMOTE_SPACE`).
pub(crate) const PROMOTE_SPACE: u32 = clancy_shader::emit::PROMOTE_SPACE;

/// The furthest table entry a candidate may name
/// (`clancy_shader::emit::PROMOTE_ENTRY_MOST`): a candidate past it is
/// refused, not resolved.
pub(crate) const PROMOTE_ENTRY_MOST: u32 = clancy_shader::emit::PROMOTE_ENTRY_MOST;

/// The kind of a promoted binding: a root descriptor D3D12 has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum CandidateKind {
    Cbv,
    Srv,
}

/// What a table entry holds, as far as promotion cares: only a buffer
/// constant or shader resource view can become a root descriptor.
#[allow(dead_code)] // named by the shader side, the next step
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EntryKind {
    BufferCbv,
    BufferSrv,
    BufferUav,
    Texture,
    Sampler,
}

/// The promoted kind of an entry, if it has one: unordered access keeps
/// its bounds, textures and samplers have no root descriptor to take.
#[allow(dead_code)] // named by the shader side, the next step
pub(crate) fn eligible(kind: EntryKind) -> Option<CandidateKind> {
    match kind {
        EntryKind::BufferCbv => Some(CandidateKind::Cbv),
        EntryKind::BufferSrv => Some(CandidateKind::Srv),
        EntryKind::BufferUav | EntryKind::Texture | EntryKind::Sampler => None,
    }
}

/// One table entry a translation asks to promote: the stage's index in
/// the pipeline, the title root parameter of its table, the fixed entry
/// in it, and the register in [`PROMOTE_SPACE`] the shader declares it
/// at. A computed entry is no candidate: the entry is fixed in the code
/// or the binding stays through the heap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Candidate {
    pub(crate) stage: u8,
    pub(crate) table_slot: u8,
    pub(crate) entry: u32,
    pub(crate) kind: CandidateKind,
    pub(crate) register: u32,
}

/// The candidates one stage's translation declares, as [`Candidate`]s
/// of stage `stage` in the pipeline: the mapping is the whole of it,
/// the declaration (eligibility, cap, registers) is the translator's
/// (`clancy_shader::emit::select_promoted_candidates`).
pub(crate) fn candidates_of(
    stage: u8,
    declared: &[clancy_shader::emit::PromotedCandidate],
) -> Vec<Candidate> {
    use clancy_shader::emit::PromotedKind;
    declared
        .iter()
        .map(|c| Candidate {
            stage,
            table_slot: c.table_slot,
            entry: c.entry,
            kind: match c.kind {
                PromotedKind::Cbv => CandidateKind::Cbv,
                PromotedKind::Srv => CandidateKind::Srv,
            },
            register: c.register,
        })
        .collect()
}

/// A candidate the budget admitted, with the root parameter the host
/// root signature gives it: what a stage carries to the draw.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PromotedBinding {
    pub(crate) candidate: Candidate,
    pub(crate) param: u32,
}

/// The legacy bindings of one stage, counted for [`StageCost::dwords`]:
/// as `super::host` lays them out, tabled parameters and
/// root-descriptor UAVs told apart because they cost differently.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct StageCost {
    pub(crate) user_data_dwords: u32,
    pub(crate) root_cbvs: u32,
    pub(crate) root_srvs: u32,
    /// Of `root_srvs`, the ones laid out as a one-view table (the table
    /// lists): 1 DWORD each, not 2.
    pub(crate) tabled_srvs: u32,
    pub(crate) root_uavs: u32,
    /// Of `root_uavs`, the ones laid out as a root descriptor (the fault
    /// notes, the ray tracing counts, positions): 2 DWORDs each, not 1.
    pub(crate) root_descriptor_uavs: u32,
}

impl StageCost {
    /// This stage's share of the root signature, in DWORDs. The same
    /// binding in two stages costs twice: parameters are per stage,
    /// visibility included.
    pub(crate) fn dwords(&self) -> u32 {
        self.user_data_dwords
            .saturating_add(2 * self.root_cbvs)
            .saturating_add(2 * self.root_srvs)
            .saturating_sub(self.tabled_srvs)
            .saturating_add(self.root_uavs)
            .saturating_add(self.root_descriptor_uavs)
    }
}

/// A whole pipeline's legacy cost: every stage it lays out, the quad
/// mask variant's pixel stage included when there is one.
pub(crate) fn pipeline_dwords(stages: &[StageCost]) -> u32 {
    stages.iter().fold(0u32, |sum, stage| sum.saturating_add(stage.dwords()))
}

/// What [`decide`] made of a pipeline's candidates.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Decision {
    /// The candidates admitted, in the stable order they were admitted
    /// in. Empty is the legacy ABI.
    pub(crate) promoted: Vec<Candidate>,
    /// Candidates refused: over the budget, past the entry bound, or a
    /// register another admitted candidate of the stage already took.
    pub(crate) dropped: usize,
    /// The root signature's total cost with the admitted promotions.
    pub(crate) total_dwords: u32,
    /// Nothing promoted: the pipeline keeps its legacy ABI whole.
    pub(crate) legacy: bool,
}

/// Decides what promotes in a pipeline whose legacy root signature
/// costs `legacy_dwords`: the flag off, nothing; the flag on, the
/// candidates in stable order while each fits under the budget less
/// [`PROMOTE_MARGIN_DWORDS`]. A legacy cost already at or over that cap
/// promotes nothing and is no error here: the legacy ABI is what the
/// pipeline had, and an over-budget legacy signature is refused where
/// it always was, at serialization, with the count now logged first.
pub(crate) fn decide(enabled: bool, legacy_dwords: u32, candidates: &[Candidate]) -> Decision {
    let mut ordered: Vec<Candidate> = candidates.to_vec();
    ordered.sort_unstable();
    ordered.dedup();
    if !enabled {
        return Decision {
            promoted: Vec::new(),
            dropped: ordered.len(),
            total_dwords: legacy_dwords,
            legacy: true,
        };
    }
    let cap = ROOT_SIGNATURE_DWORD_BUDGET - PROMOTE_MARGIN_DWORDS;
    let mut promoted: Vec<Candidate> = Vec::new();
    let mut dropped = 0usize;
    let mut total = legacy_dwords;
    for candidate in ordered {
        let register_taken = promoted.iter().any(|p: &Candidate| {
            p.stage == candidate.stage && p.kind == candidate.kind && p.register == candidate.register
        });
        if candidate.entry >= PROMOTE_ENTRY_MOST
            || register_taken
            || total.saturating_add(PROMOTED_DESCRIPTOR_DWORDS) > cap
        {
            dropped += 1;
            continue;
        }
        total += PROMOTED_DESCRIPTOR_DWORDS;
        promoted.push(candidate);
    }
    Decision { legacy: promoted.is_empty(), promoted, dropped, total_dwords: total }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn candidate(stage: u8, table_slot: u8, entry: u32, register: u32) -> Candidate {
        Candidate { stage, table_slot, entry, kind: CandidateKind::Srv, register }
    }

    #[test]
    fn stage_cost_counts_each_parameter_kind() {
        // User data alone.
        assert_eq!(StageCost { user_data_dwords: 16, ..Default::default() }.dwords(), 16);
        // Root descriptors at 2, the table lists at 1.
        let stage = StageCost {
            user_data_dwords: 8,
            root_cbvs: 2,
            root_srvs: 3,
            tabled_srvs: 1,
            root_uavs: 2,
            root_descriptor_uavs: 1,
        };
        assert_eq!(stage.dwords(), 8 + 4 + 5 + 3);
        // The same bindings in vertex and pixel cost twice, and a quad
        // variant's pixel stage is a third share.
        assert_eq!(pipeline_dwords(&[stage, stage]), 2 * stage.dwords());
        assert_eq!(pipeline_dwords(&[stage, stage, stage]), 3 * stage.dwords());
        assert_eq!(pipeline_dwords(&[]), 0);
    }

    #[test]
    fn only_buffer_cbv_and_srv_entries_are_eligible() {
        assert_eq!(eligible(EntryKind::BufferCbv), Some(CandidateKind::Cbv));
        assert_eq!(eligible(EntryKind::BufferSrv), Some(CandidateKind::Srv));
        assert_eq!(eligible(EntryKind::BufferUav), None);
        assert_eq!(eligible(EntryKind::Texture), None);
        assert_eq!(eligible(EntryKind::Sampler), None);
    }

    #[test]
    fn flag_off_is_the_legacy_abi() {
        let candidates = [candidate(0, 1, 0, 0), candidate(0, 1, 1, 1)];
        let decision = decide(false, 20, &candidates);
        assert!(decision.legacy);
        assert!(decision.promoted.is_empty());
        assert_eq!(decision.total_dwords, 20);
        assert_eq!(decision.dropped, 2);
    }

    #[test]
    fn promotion_stops_at_the_budget_less_the_margin() {
        // Legacy 56: two promotions reach the cap of 60, a third is
        // refused and the pipeline keeps the rest of its legacy ABI.
        let candidates = [candidate(0, 1, 0, 0), candidate(0, 1, 1, 1), candidate(0, 1, 2, 2)];
        let decision = decide(true, 56, &candidates);
        assert_eq!(decision.promoted.len(), 2);
        assert_eq!(decision.dropped, 1);
        assert_eq!(decision.total_dwords, 60);
        assert!(!decision.legacy);
        // Legacy at the cap, and legacy over the whole budget: nothing
        // promotes, nothing errors, the legacy ABI stands.
        for legacy in [60, 64, 65, 200] {
            let decision = decide(true, legacy, &candidates);
            assert!(decision.legacy, "{legacy}");
            assert_eq!(decision.total_dwords, legacy);
            assert_eq!(decision.dropped, 3);
        }
    }

    #[test]
    fn promotion_is_partial_and_deterministic() {
        // Given out of order and duplicated, the admitted set is the
        // stable order's first fits, the same however they arrived.
        let a = candidate(0, 2, 5, 0);
        let b = candidate(0, 1, 9, 1);
        let c = candidate(1, 1, 0, 0);
        let forward = decide(true, 58, &[a, b, c]);
        let shuffled = decide(true, 58, &[c, a, b, a]);
        assert_eq!(forward, shuffled);
        assert_eq!(forward.promoted, vec![b]);
        assert_eq!(forward.dropped, 2);
    }


    #[test]
    fn declared_candidates_decide_within_the_budget() {
        use clancy_shader::emit::{PromotedCandidate, PromotedKind};
        let declared = [
            PromotedCandidate { table_slot: 2, entry: 0, kind: PromotedKind::Srv, register: 0 },
            PromotedCandidate { table_slot: 5, entry: 3, kind: PromotedKind::Srv, register: 1 },
        ];
        let candidates = candidates_of(1, &declared);
        assert_eq!(candidates, vec![candidate(1, 2, 0, 0), candidate(1, 5, 3, 1)]);
        // Legacy 56: both constant candidates promote, to the cap.
        let decision = decide(true, 56, &candidates);
        assert_eq!(decision.promoted, candidates);
        assert_eq!(decision.total_dwords, 60);
        assert_eq!(decision.dropped, 0);
        // Legacy 58: one promotes, the other stays on the legacy ABI.
        let decision = decide(true, 58, &candidates);
        assert_eq!(decision.promoted.len(), 1);
        assert_eq!(decision.dropped, 1);
        // The flag off: the legacy ABI whole, whatever was declared.
        let decision = decide(false, 56, &candidates);
        assert!(decision.legacy && decision.promoted.is_empty());
        assert_eq!(decision.total_dwords, 56);
    }

    #[test]
    fn a_taken_register_and_a_far_entry_are_refused() {
        let first = candidate(0, 1, 0, 0);
        let same_register = candidate(0, 2, 0, 0);
        let far = candidate(0, 1, PROMOTE_ENTRY_MOST, 1);
        let other_kind = Candidate { kind: CandidateKind::Cbv, ..same_register };
        let decision = decide(true, 0, &[first, same_register, far, other_kind]);
        // The CBV at register 0 is another register file than the SRV's.
        assert_eq!(decision.promoted, vec![first, other_kind]);
        assert_eq!(decision.dropped, 2);
    }
}
