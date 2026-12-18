//! Textures driven by the title's events: placed views, and texture
//! objects the title fills. Textures the host writes hold what the host
//! wrote (`crate::texture`), but for a lock of the title's that writes one
//! ([`lock_written`]).
//!
//! A texture the title places in memory and views with device method 0x230
//! changes only at an event of the title's: the view's creation
//! (`tex_init_loaded_q`, `tex_create`), its rewrite with another first
//! level, and the release of its memory (a placed chunk's release, the
//! pager's unmap). Here:
//!
//! - At a 0x230 call with a texture view ([`placed`]) the host texture
//!   holding exactly the levels the view shows is described (a registry
//!   entry by start address), or the entry's own is to be filled again for
//!   the same description and first level, and its upload is queued in
//!   event order. After the call the texture is made by the first that
//!   needs it ([`Hosted`]), and the levels' bytes are read from the address
//!   the view names and detiled into upload memory, by the layer's texture
//!   thread or by the drain that reaches the upload first ([`Late`]): the
//!   title keeps the memory a view names as it is until it releases it.
//! - A submission puts the queued copies on the host queue ahead of its
//!   lists (`Host::texture_send`, [`take`]), then makes the slots the events
//!   wrote. A slot that shows the same texture at other levels keeps
//!   showing it until every list that can read the slot is ordered after
//!   the new texture's copy ([`hold`], on every path that makes a slot).
//! - Every host view of such a record ([`lookup`]) is the entry's texture,
//!   found by address and description; no title memory is read for it.
//! - A release takes the entries starting in the range out, and the slots
//!   showing their textures are made null at the next drain. Releases: a
//!   placed chunk's, the pager's unmap, and a mip handle's release.
//!
//! A view of memory where a texture object lies (one the title created at
//! that address, or one the host writes) is not the registry's ([`takes`]):
//! its texture is the one `crate::resource::texture_at` makes for it, filled
//! at that object's events (below), or brought from the texture the host
//! writes there (`crate::texture::alias`).
//!
//! Streamed mip levels are held under handles (`crate::mips`), not in title
//! memory. A handle's shown texture is an entry of the registry keyed by
//! the handle (no address is a handle): [`lookup`], [`hold`] and [`linger`]
//! serve its views as any entry's; a texture given to a handle
//! before any drain sent its copies waits behind the entry until one does
//! ([`handle_shows`]). Its uploads and card copies
//! are `crate::mips`' own; no title memory is read for it. One host texture
//! may be the entry of several handles at once, or leave the registry and
//! come back under another handle (`crate::mips`, the kept textures): its
//! drain state (`ready`, `sent`) is the texture's and stays true, as nothing
//! writes it once a handle has shown it; `left` is the registry's, true
//! when the last entry holding it has left.
//!
//! Texture objects the title fills (resource objects: created at an
//! address, committed or in a heap, with no target, depth or unordered
//! flag) take their contents from the title's events too
//! (`crate::resource` `evented`), and so do the textures made for views
//! the title places at the memory of its own object there. A host copy of
//! such a texture is filled whole from its memory when it is made
//! ([`object_made`]: at its first use; when it has both a statement and a
//! slot of the view heap waiting for it, whichever comes second, [`feed`]
//! and `crate::descriptor` `WAITING`; the memory holds what the texture's
//! last event left, the initial data its creation tiled in for the first),
//! and again at each event:
//! the last Unmap of the Maps open on it after a lock that may have
//! written ([`object_unmapped`], the lock's mode left by the detour on
//! `tex_unlock`), and the video write-back. Video planes are texture
//! objects the decoder writes through pointers it keeps, with no lock: at
//! the player's write-back of a decoded set ([`video_written`], a detour on
//! `tex_bink_writeback_frame_planes`) each present plane is read whole at
//! its window-B address. Every such upload goes into the host copies of
//! the textures the title fills at the address (the title's own object and
//! the textures placed views of its memory show), ahead of the next
//! submission's lists (`Host::object_send`,
//! [`take_objects`]); from it a host copy is fed ([`serves`]). Until its
//! first event a host copy holds zeros.
//!
//! A texture whose contents are the host's (a target or unordered access
//! flag, or written by a host copy or resolve) is not filled from title
//! memory, with one exception: the title's lock that writes it. The last
//! Unmap of a lock whose mode may write (as `tex_unlock` states it) says the
//! texture's memory holds its contents then, whoever wrote it before; the
//! memory goes up whole into the texture's own host copy as for a texture
//! the title fills, and a host copy made after it is filled from it
//! ([`lock_written`]). The texture stays the host's otherwise.
//!
//! The registry's host textures are made in the copy state and leave each
//! drain in their resting state ([`Hosted::rest`]: shader read; for a
//! loaded handle's, shader read and copy source). No barrier of the title's
//! is passed to them and no list moves them, but for a loaded handle's
//! texture under a resource object of the title's (`crate::resource`
//! `at_handle`): a list moves that one for a use its resting state does
//! not hold, and back before it closes (`HostList::own_use`).
//!
//! The queue's lock protects the queue: upload memory is made with no lock
//! held and installed under the lock afterwards, what was decided before
//! decided again there ([`upload_then`]).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;

use crate::descriptor::View;

const BUFFER: u32 = 1;
/// The most upload bytes that wait for a submission; past it an event's
/// bytes are read and detiled at the drain instead.
const BOUND: u64 = 256 << 20;

/// Release counters for the drain (`CLANCY_PREP_TIMES`, default off; the
/// diagnostics counters below are no-ops in a release build, which is the
/// build whose preparing is measured). Counted only with the flag on, per
/// upload/drain/submission -- never per draw -- and said/reset by
/// [`prep_submission`] every 1,000 submissions. Slots: bytes read by the
/// texture thread, bytes read by a drain, uploads deferred to a drain,
/// read microseconds (thread, drain), drains, uploads/mirrors/remakes/
/// unbind taken, take microseconds, queue uploads/bytes at take entry
/// (summed, and the window's maxima in [`PREP_MAX`]), copies recorded,
/// then the `texture_send` parts in microseconds (mips, take+drain, due
/// mirrors, lingered) and `object_send`/`pool_init_send` microseconds.
static PREP: [AtomicU64; 22] = [const { AtomicU64::new(0) }; 22];
static PREP_MAX: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static PREP_SUBMISSIONS: AtomicU64 = AtomicU64::new(0);
pub(crate) const PREP_MIPS_US: usize = 16;
pub(crate) const PREP_TAKE_DRAIN_US: usize = 17;
pub(crate) const PREP_DUE_US: usize = 18;
pub(crate) const PREP_LINGERED_US: usize = 19;
pub(crate) const PREP_OBJECT_US: usize = 20;
pub(crate) const PREP_POOL_INIT_US: usize = 21;

#[inline]
fn prep(i: usize, n: u64) {
    if crate::perf_flags::prep_times() {
        PREP[i].fetch_add(n, Relaxed);
    }
}

/// One `texture_send` part timed by the caller (`CLANCY_PREP_TIMES`).
#[inline]
pub(crate) fn prep_us(i: usize, began: Option<std::time::Instant>) {
    if let Some(began) = began {
        PREP[i].fetch_add(began.elapsed().as_micros() as u64, Relaxed);
    }
}

/// The clock for a timed part, read only with the flag on.
#[inline]
pub(crate) fn prep_clock() -> Option<std::time::Instant> {
    crate::perf_flags::prep_times().then(std::time::Instant::now)
}

/// One submission's `texture_send` done: every 1,000, the window's
/// averages a submission are said and the counters begun again. The
/// makers are read beside them (`MADE_BY` counts in every build).
pub(crate) fn prep_submission() {
    tex_age_submission();
    crate::mipgap::window_tick();
    crate::drain_stats::window_tick();
    crate::vodka_stats::window_tick();
    crate::motor322::window_tick();
    if !crate::perf_flags::prep_times() {
        return;
    }
    let n = PREP_SUBMISSIONS.fetch_add(1, Relaxed) + 1;
    if !n.is_multiple_of(1000) {
        return;
    }
    let c: Vec<u64> = PREP.iter().map(|s| s.swap(0, Relaxed)).collect();
    let max = PREP_MAX.each_ref().map(|s| s.swap(0, Relaxed));
    let made = MADE_BY.each_ref().map(|s| s.load(Relaxed));
    let per = |i: usize| c[i] as f64 / 1000.0;
    tracing::info!(
        "preparing/drain (CLANCY_PREP_TIMES), average of 1000 submissions:          texture_send mips {:.0} us, take+drain {:.0} us, due {:.0} us, lingered {:.0} us;          object_send {:.0} us, pool_init_send {:.0} us;          drains {:.2}, take {:.0} us, uploads taken {:.1}, mirrors {:.1}, remakes {:.1}, unbind {:.1}, copies {:.1};          queue at take {:.1} uploads / {:.2} MiB (max {} / {:.2} MiB);          bytes read thread {:.2} MiB ({:.0} us) against drain {:.2} MiB ({:.0} us), deferred {:.1} uploads;          host textures made by thread/drain/slot so far {}/{}/{}",
        per(PREP_MIPS_US),
        per(PREP_TAKE_DRAIN_US),
        per(PREP_DUE_US),
        per(PREP_LINGERED_US),
        per(PREP_OBJECT_US),
        per(PREP_POOL_INIT_US),
        per(5),
        per(10),
        per(6),
        per(7),
        per(8),
        per(9),
        per(15),
        per(11),
        per(12) / 1048576.0,
        max[0],
        max[1] as f64 / 1048576.0,
        per(0) / 1048576.0,
        per(3),
        per(1) / 1048576.0,
        per(4),
        per(2),
        made[0],
        made[1],
        made[2],
    );
}

/// Placeholder-age counters (`CLANCY_TEX_AGE`, default off): per class
/// (0 first copy -- the placeholder is what the screen shows until it
/// lands; 1 refill of a texture already ready) and age bucket
/// ([`age_bucket`]), how many uploads a drain sent and their bytes,
/// with the class's age sum and max beside them, and the oldest age a
/// capped drain left deferred. Counted only with the flag on, per
/// upload a drain sends -- never per draw -- and said/reset by
/// [`tex_age_submission`] every 1,000 submissions.
static TEX_AGE_COUNTS: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];
static TEX_AGE_BYTES: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];
static TEX_AGE_SUM: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static TEX_AGE_MAX: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static TEX_AGE_DEFERRED_MAX: AtomicU64 = AtomicU64::new(0);
static TEX_AGE_SUBMISSIONS: AtomicU64 = AtomicU64::new(0);
// Event ingress counters for the 1,000-submission texture-age window.
static TEX_AGE_EVENTS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
const AGE_CREATED: usize = 0;
const AGE_MAPPED: usize = 1;
const AGE_UNMAPPED: usize = 2;
const AGE_UNMAP_WRITTEN: usize = 3;
const AGE_UNMAP_EVENTED: usize = 4;
const AGE_VIDEO_WRITEBACK: usize = 5;
const AGE_FEED_UPLOADS: usize = 6;

#[inline]
fn age_event(index: usize, amount: u64) {
    if crate::perf_flags::tex_age() {
        TEX_AGE_EVENTS[index].fetch_add(amount, Relaxed);
    }
}
/// V3.8 (fixtex A2) stage-age counters, same flag and window: where
/// the placeholder's age is spent, decomposed. Submissions per
/// observed frame (a frame with no `texture_send` is invisible, so
/// the histogram says "(obs)"), drain emptiness, deferrals by
/// reason (cap against budget, per class first-copy/refill) for
/// both drains, overshoot of the atomic group past the cap, HELD
/// slot-submissions by reason, flips, and the age in submissions
/// beside the age in frames. All append-only after the line's
/// original fields.
static SUBS_FRAME_HIST: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
static SUBS_FRAME_OBS: AtomicU64 = AtomicU64::new(0);
static SUBS_FRAME_TOTAL: AtomicU64 = AtomicU64::new(0);
static SUBS_FRAME_MAX: AtomicU64 = AtomicU64::new(0);
static SUBS_FRAME_STATE: Mutex<(u64, u64)> = Mutex::new((u64::MAX, 0));
/// Empty drains: [mips, texevents].
static DRAIN_EMPTY: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// Mips drain taken/deferred: groups and bytes by class
/// (0 first copy, 1 refill), visible subset of the cap-deferred,
/// budget-deferred (given back after recording ran out), cap
/// overshoot, a head group alone past the cap, open (no `Shows`)
/// groups deferred.
static MIPS_TAKEN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MIPS_TAKEN_BYTES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MIPS_DEFERRED_CAP: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MIPS_DEFERRED_CAP_BYTES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MIPS_DEFERRED_VIS: AtomicU64 = AtomicU64::new(0);
static MIPS_DEFERRED_BUDGET: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MIPS_DEFERRED_BUDGET_BYTES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MIPS_OVERSHOOT: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static MIPS_HEAD_OVERSIZE: AtomicU64 = AtomicU64::new(0);
static MIPS_OPEN_DEFERRED: AtomicU64 = AtomicU64::new(0);
/// Texevents drain deferral events by reason and class (the same
/// upload may count at consecutive drains; the census below is the
/// unique snapshot), deferred census, reads the drain itself did
/// (the 256 MiB bound handing work back to preparing), bound
/// returns from the texture thread, ready reclassifications the
/// creation stamp would have avoided, head bypasses under
/// `CLANCY_TEXEVENTS_PRIO`, uploads dropped on an unmade texture.
static TEX_DEFERRED_CAP: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static TEX_DEFERRED_BUDGET: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static TEX_DEFERRED_CENSUS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static TEX_READ_IN_DRAIN: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static TEX_BOUND_RETURNS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static TEX_RECLASSIFIED: AtomicU64 = AtomicU64::new(0);
static TEX_HEAD_BYPASSES: AtomicU64 = AtomicU64::new(0);
static TEX_UNMADE_DROPPED: AtomicU64 = AtomicU64::new(0);
static TEX_UNMADE_DEFERRED: AtomicU64 = AtomicU64::new(0);
/// Age in submissions, by class and the frame buckets' scale.
static SUBS_LAG: [[AtomicU64; 8]; 2] =
    [const { [const { AtomicU64::new(0) }; 8] }; 2];
/// HELD by reason ([`HeldWhy`]): slot-submissions per reason, the
/// most held at once, oldest unsent age in frames, worst
/// waiting-finished lag in submissions, slot-submissions whose
/// texture allocation failed, flips (count, frame sum, buckets,
/// sent-to-flip sum/count), holds given up by reason.
static HELD_SLOT_SUBS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static HELD_NOW_MAX: AtomicU64 = AtomicU64::new(0);
static HELD_OLDEST_UNSENT: AtomicU64 = AtomicU64::new(0);
static HELD_WAIT_LAG_MAX: AtomicU64 = AtomicU64::new(0);
static HELD_NO_TEXTURE: AtomicU64 = AtomicU64::new(0);
static FLIP_AGE: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];
static FLIP_SUM: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static FLIP_SENT_SUM: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static HELD_GIVEN_UP_WHY: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// Why a held slot has not flipped yet (V3.8): due (its copy runs
/// before every reader, or it left), unsent (no drain sent its copy
/// yet -- the placeholder's real wait), waiting-finished (sent, but
/// an earlier submission has not finished).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum HeldWhy {
    Due = 0,
    Unsent = 1,
    WaitingFinished = 2,
}

fn held_why(left: bool, sent: u64, finished: u64) -> HeldWhy {
    if left || (sent != 0 && finished + 1 >= sent) {
        HeldWhy::Due
    } else if sent == 0 {
        HeldWhy::Unsent
    } else {
        HeldWhy::WaitingFinished
    }
}

/// The submissions-per-frame bucket: 1, 2, 3, 4, 5-8, 9-16, 17+.
fn subs_frame_bucket(n: u64) -> usize {
    match n {
        0 | 1 => 0,
        2 => 1,
        3 => 2,
        4 => 3,
        5..=8 => 4,
        9..=16 => 5,
        _ => 6,
    }
}

/// One drain found nothing to take (`CLANCY_TEX_AGE`): 0 mips,
/// 1 texevents.
pub(crate) fn tex_age_drain_empty(which: usize) {
    if crate::perf_flags::tex_age() {
        DRAIN_EMPTY[which].fetch_add(1, Relaxed);
    }
}

/// What a mip drain took and deferred (`CLANCY_TEX_AGE`, from
/// `crate::mips::take`): taken groups/bytes and cap-deferred
/// groups/bytes by class, the visible subset of the deferred
/// (`vis_known` false without visible/expected boost: the line
/// says n/a rather than a measured zero), cap overshoot and head
/// oversize, open groups deferred.
#[allow(clippy::too_many_arguments)]
pub(crate) fn tex_age_mips_drain(
    taken: [u64; 2],
    taken_bytes: [u64; 2],
    deferred: [u64; 2],
    deferred_bytes: [u64; 2],
    deferred_vis: u64,
    overshoot: u64,
    head_oversize: bool,
    open_deferred: u64,
) {
    for c in 0..2 {
        MIPS_TAKEN[c].fetch_add(taken[c], Relaxed);
        MIPS_TAKEN_BYTES[c].fetch_add(taken_bytes[c], Relaxed);
        MIPS_DEFERRED_CAP[c].fetch_add(deferred[c], Relaxed);
        MIPS_DEFERRED_CAP_BYTES[c].fetch_add(deferred_bytes[c], Relaxed);
    }
    MIPS_DEFERRED_VIS.fetch_add(deferred_vis, Relaxed);
    if overshoot > 0 {
        MIPS_OVERSHOOT[0].fetch_add(1, Relaxed);
        MIPS_OVERSHOOT[1].fetch_add(overshoot, Relaxed);
    }
    if head_oversize {
        MIPS_HEAD_OVERSIZE.fetch_add(1, Relaxed);
    }
    MIPS_OPEN_DEFERRED.fetch_add(open_deferred, Relaxed);
}

/// Mip groups deferred whole on a failed texture
/// (`CLANCY_HOSTED_RETRY`), counted in the TEX_AGE line.
pub(crate) fn note_unmade_deferred(groups: u64) {
    if crate::perf_flags::tex_age() {
        TEX_UNMADE_DEFERRED.fetch_add(groups, Relaxed);
    }
}

/// Groups a mip drain's budget gave back (`CLANCY_TEX_AGE`), by
/// class and bytes: budget deferral, apart from cap deferral.
pub(crate) fn tex_age_mips_budget_deferred(groups: [u64; 2], bytes: [u64; 2]) {
    for c in 0..2 {
        MIPS_DEFERRED_BUDGET[c].fetch_add(groups[c], Relaxed);
        MIPS_DEFERRED_BUDGET_BYTES[c].fetch_add(bytes[c], Relaxed);
    }
}

/// The bucket an upload age in frames falls in: 0, 1, 2, 3-4, 5-8,
/// 9-16, 17-32, over 32. The tail is what a placeholder deadline has
/// to move, so it is split finer than the body.
fn age_bucket(age: u64) -> usize {
    match age {
        0 => 0,
        1 => 1,
        2 => 2,
        3..=4 => 3,
        5..=8 => 4,
        9..=16 => 5,
        17..=32 => 6,
        _ => 7,
    }
}

/// One upload a drain sends, counted by class and age
/// (`CLANCY_TEX_AGE`): `ready` is the hosted texture's state before
/// this copy, so not ready is the first copy ending a placeholder.
/// One upload a drain sends, with the age in submissions beside the age in
/// frames (`subs_lag`: submissions started since the upload queued;
/// none when it was not stamped).
pub(crate) fn tex_age_record_subs(age: u64, ready: bool, bytes: u64, subs_lag: Option<u64>) {
    let class = ready as usize;
    let at = class * 8 + age_bucket(age);
    TEX_AGE_COUNTS[at].fetch_add(1, Relaxed);
    TEX_AGE_BYTES[at].fetch_add(bytes, Relaxed);
    TEX_AGE_SUM[class].fetch_add(age, Relaxed);
    TEX_AGE_MAX[class].fetch_max(age, Relaxed);
    if let Some(lag) = subs_lag {
        SUBS_LAG[class][age_bucket(lag)].fetch_add(1, Relaxed);
    }
}

/// The oldest age a drain left deferred (`CLANCY_TEX_AGE`), for the
/// mip handles' drain (`crate::mips`, `CLANCY_MIPS_DRAIN`) beside
/// this module's own: the same counter [`tex_age_submission`] says
/// and resets, so both drains' deferrals are read together.
pub(crate) fn tex_age_deferred(age: u64) {
    if age > 0 {
        TEX_AGE_DEFERRED_MAX.fetch_max(age, Relaxed);
    }
}

/// One submission done (`CLANCY_TEX_AGE`): every 1,000, the window's
/// ages by class and bucket are said and the counters begun again.
/// Called from [`prep_submission`], the submission cadence the
/// preparing counters already use; a no-op with the flag off.
fn tex_age_submission() {
    if !crate::perf_flags::tex_age() {
        return;
    }
    // Submissions per observed frame: a frame with no texture_send
    // never appears here (censored), hence "(obs)" in the line.
    {
        let frame = crate::frame::current();
        let mut state = SUBS_FRAME_STATE.lock().unwrap_or_else(|e| e.into_inner());
        if state.0 != frame {
            if state.1 > 0 {
                SUBS_FRAME_HIST[subs_frame_bucket(state.1)].fetch_add(1, Relaxed);
                SUBS_FRAME_OBS.fetch_add(1, Relaxed);
                SUBS_FRAME_TOTAL.fetch_add(state.1, Relaxed);
                SUBS_FRAME_MAX.fetch_max(state.1, Relaxed);
            }
            *state = (frame, 0);
        }
        state.1 += 1;
    }
    let n = TEX_AGE_SUBMISSIONS.fetch_add(1, Relaxed) + 1;
    if !n.is_multiple_of(1000) {
        return;
    }
    let counts: Vec<u64> = TEX_AGE_COUNTS.iter().map(|s| s.swap(0, Relaxed)).collect();
    let bytes: Vec<u64> = TEX_AGE_BYTES.iter().map(|s| s.swap(0, Relaxed)).collect();
    let sum = TEX_AGE_SUM.each_ref().map(|s| s.swap(0, Relaxed));
    let max = TEX_AGE_MAX.each_ref().map(|s| s.swap(0, Relaxed));
    let deferred = TEX_AGE_DEFERRED_MAX.swap(0, Relaxed);
    let class = |c: usize| {
        let total: u64 = counts[c * 8..c * 8 + 8].iter().sum();
        let mib: u64 = bytes[c * 8..c * 8 + 8].iter().sum();
        let mean = if total > 0 { sum[c] as f64 / total as f64 } else { 0.0 };
        (total, mean, mib as f64 / 1048576.0)
    };
    let (first, first_mean, first_mib) = class(0);
    let (refill, refill_mean, refill_mib) = class(1);
    tracing::info!(
        "texture age (CLANCY_TEX_AGE), 1000 submissions: first copy {first} uploads, mean {first_mean:.1} frames, max {}, {:.2} MiB, buckets 0/1/2/3-4/5-8/9-16/17-32/>32 {:?}; refill {refill} uploads, mean {refill_mean:.1} frames, max {}, {:.2} MiB, buckets {:?}; oldest deferred {deferred} frames",
        max[0],
        first_mib,
        &counts[0..8],
        max[1],
        refill_mib,
        &counts[8..16],
    );
    // V3.8 stage decomposition, appended after the original fields.
    let take2 = |a: &[AtomicU64; 2]| a.each_ref().map(|s| s.swap(0, Relaxed));
    let mib = |b: u64| b as f64 / 1048576.0;
    let subs_hist: Vec<u64> = SUBS_FRAME_HIST.iter().map(|s| s.swap(0, Relaxed)).collect();
    let frames_obs = SUBS_FRAME_OBS.swap(0, Relaxed);
    let subs_total = SUBS_FRAME_TOTAL.swap(0, Relaxed);
    let subs_max = SUBS_FRAME_MAX.swap(0, Relaxed);
    let drain_empty = take2(&DRAIN_EMPTY);
    let age_events = TEX_AGE_EVENTS.each_ref().map(|s| s.swap(0, Relaxed));
    let (mt, mtb) = (take2(&MIPS_TAKEN), take2(&MIPS_TAKEN_BYTES));
    let (mdc, mdcb) = (take2(&MIPS_DEFERRED_CAP), take2(&MIPS_DEFERRED_CAP_BYTES));
    let (mdb, mdbb) = (take2(&MIPS_DEFERRED_BUDGET), take2(&MIPS_DEFERRED_BUDGET_BYTES));
    let overshoot = take2(&MIPS_OVERSHOOT);
    let (tdc, tdb) = (take2(&TEX_DEFERRED_CAP), take2(&TEX_DEFERRED_BUDGET));
    let census = take2(&TEX_DEFERRED_CENSUS);
    let read_drain = take2(&TEX_READ_IN_DRAIN);
    let bound = take2(&TEX_BOUND_RETURNS);
    let subs_lag: Vec<Vec<u64>> = SUBS_LAG
        .iter()
        .map(|row| row.iter().map(|s| s.swap(0, Relaxed)).collect())
        .collect();
    let held_subs: Vec<u64> = HELD_SLOT_SUBS.iter().map(|s| s.swap(0, Relaxed)).collect();
    let flip_buckets: Vec<u64> = FLIP_AGE.iter().map(|s| s.swap(0, Relaxed)).collect();
    let flip = take2(&FLIP_SUM);
    let flip_sent = take2(&FLIP_SENT_SUM);
    let given_up: Vec<u64> = HELD_GIVEN_UP_WHY.iter().map(|s| s.swap(0, Relaxed)).collect();
    let (carry_frames, carry_progress, carry_debt) = crate::perf_flags::carry_report_take();
    let (retry_attempts, retry_suppressed, retry_ok, retry_exhausted) = hosted_retry_counts_take();
    tracing::info!(
        "texture age stages: subs/frame(obs) mean {:.2} max {subs_max} buckets 1/2/3/4/5-8/9-16/17+ {subs_hist:?} over {frames_obs} frames; \
         drain empty mips {} texevents {}; mips taken first/refill {}/{} groups {:.2}/{:.2} MiB, deferred cap {}/{} groups {:.2}/{:.2} MiB (visible {}), \
         deferred budget {}/{} groups {:.2}/{:.2} MiB, overshoot {} drains {:.2} MiB, head oversize {}, open deferred {}; \
         texevents deferred events cap {}/{} budget {}/{} (first/refill), census {} uploads {:.2} MiB, read in drain {} uploads {:.2} MiB, \
         bound returns {} uploads {:.2} MiB, reclassified {}, head bypasses {}, unmade dropped {} deferred {}; \
         subs lag buckets first {subs_lag0:?} refill {subs_lag1:?}; \
         held now max {}, slot-subs due/unsent/waiting-fin {held_subs:?}, oldest unsent {} frames, waiting-fin lag max {} subs, no-texture {}; \
         flips {} mean {:.1} frames buckets {flip_buckets:?}, sent-to-flip mean {:.1} frames ({} stamped), given up due/unsent/waiting-fin {given_up:?}; \
         drain carry frames {carry_frames} progress-only {carry_progress} debt {:.2} MiB; hosted retry attempts {retry_attempts} suppressed {retry_suppressed} ok {retry_ok} exhausted {retry_exhausted}; title texture ingress create/map/unmap/write/evented/video/feed {age_events:?}",
        if frames_obs > 0 { subs_total as f64 / frames_obs as f64 } else { 0.0 },
        drain_empty[0],
        drain_empty[1],
        mt[0], mt[1], mib(mtb[0]), mib(mtb[1]),
        mdc[0], mdc[1], mib(mdcb[0]), mib(mdcb[1]),
        MIPS_DEFERRED_VIS.swap(0, Relaxed),
        mdb[0], mdb[1], mib(mdbb[0]), mib(mdbb[1]),
        overshoot[0], mib(overshoot[1]),
        MIPS_HEAD_OVERSIZE.swap(0, Relaxed),
        MIPS_OPEN_DEFERRED.swap(0, Relaxed),
        tdc[0], tdc[1], tdb[0], tdb[1],
        census[0], mib(census[1]),
        read_drain[0], mib(read_drain[1]),
        bound[0], mib(bound[1]),
        TEX_RECLASSIFIED.swap(0, Relaxed),
        TEX_HEAD_BYPASSES.swap(0, Relaxed),
        TEX_UNMADE_DROPPED.swap(0, Relaxed),
        TEX_UNMADE_DEFERRED.swap(0, Relaxed),
        HELD_NOW_MAX.swap(0, Relaxed),
        HELD_OLDEST_UNSENT.swap(0, Relaxed),
        HELD_WAIT_LAG_MAX.swap(0, Relaxed),
        HELD_NO_TEXTURE.swap(0, Relaxed),
        flip[0],
        if flip[0] > 0 { flip[1] as f64 / flip[0] as f64 } else { 0.0 },
        if flip_sent[0] > 0 { flip_sent[1] as f64 / flip_sent[0] as f64 } else { 0.0 },
        flip_sent[0],
        mib(carry_debt),
        subs_lag0 = subs_lag[0],
        subs_lag1 = subs_lag[1],
    );
}

/// Upload memory is cut from buffers of this size; a request over
/// [`OWN_UPLOAD`] gets a buffer of its own.
const ARENA: u64 = 32 << 20;
const OWN_UPLOAD: u64 = 8 << 20;
/// `D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT`.
const PLACEMENT: u64 = 512;
/// The host's shader-read state for textures.
const SHADER_READ: D3D12_RESOURCE_STATES =
    D3D12_RESOURCE_STATES(D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE.0 | D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE.0);

/// The address a placed view's description names (words 10 and 11).
fn address(desc: &[u32; 16]) -> u64 {
    u64::from(desc[10]) | u64::from(desc[11]) << 32
}

/// Whether `view` is the registry's: a shader view of a texture placed in
/// memory where no texture object lies, or of a mip handle
/// (`crate::mips`).
pub(crate) fn takes(view: &View) -> bool {
    matches!(view, View::Placed(false, r, d) if r[0] != BUFFER
        && (crate::mips::is_handle(address(d)) || crate::resource::object_at(address(d)).is_none()))
}

/// How the levels of a texture of one description, from one first level,
/// go from title memory to the host.
pub(crate) struct Shape {
    /// The console layout of the full description, plane 0.
    layout: clancy_formats::texture::Layout,
    /// The title level that is the host texture's level 0.
    base: u32,
    /// The first title level uploaded: the view's first level, or 0 where
    /// the layout does not put the levels from it at the start.
    held: u32,
    /// The host texture's levels.
    levels: u32,
    /// The bytes from the address that hold the uploaded levels: what the
    /// detiling is handed (the whole layout where the levels are one run
    /// per slice).
    size: usize,
    /// The pieces of those bytes read from title memory, (offset, length):
    /// one run from 0. The rest of the `size` bytes is not read.
    runs: Vec<(u64, u64)>,
    /// The bytes of the levels shown: the entry's range.
    len: u64,
    /// The host texture's description (the title's from `base` on).
    desc: [u32; 14],
    footprints: OnceLock<Option<Footprints>>,
}

/// The uploaded subresources as the host lays them out for a copy (offsets
/// from the upload memory's start), and their bytes.
struct Footprints {
    parts: Vec<crate::texture::Part>,
    subresources: Vec<u32>,
    total: u64,
}

impl Shape {
    /// The console layout of the full description.
    pub(crate) fn layout(&self) -> &clancy_formats::texture::Layout {
        &self.layout
    }

    /// The title level that is the host texture's level 0, and the first
    /// title level it holds.
    pub(crate) fn levels(&self) -> (u32, u32) {
        (self.base, self.held)
    }

    /// The footprints, worked out from the description of its host
    /// textures (`host`, [`Hosted`]'s).
    fn footprints(&self, host: &D3D12_RESOURCE_DESC) -> Option<&Footprints> {
        self.footprints.get_or_init(|| footprints(host, self.held - self.base, self.base)).as_ref()
    }

    /// Whether the levels it shows, at `start`, meet `[from, to)`.
    fn meets(&self, start: u64, from: u64, to: u64) -> bool {
        if self.runs.len() > 1 {
            self.runs.iter().any(|&(at, len)| start + at < to && start + at + len > from)
        } else {
            start < to && start + self.len.max(1) > from
        }
    }
}

/// The footprints of the subresources from `first` on of a texture with
/// the host description `d`, for title levels from `base` on: of one slice
/// (or a 3D texture) every subresource from `first`; of several slices the
/// levels from `first` of each slice.
fn footprints(d: &D3D12_RESOURCE_DESC, first: u32, base: u32) -> Option<Footprints> {
    let host = crate::host::host()?;
    let mips = u32::from(d.MipLevels).max(1);
    let three_d = d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
    let slices = if three_d { 1 } else { u32::from(d.DepthOrArraySize).max(1) };
    let subresources = mips * slices;
    // The ranges of subresources copied, each (first, count).
    let ranges: Vec<(u32, u32)> = if first == 0 || slices == 1 {
        let first = first.min(subresources - 1);
        vec![(first, subresources - first)]
    } else {
        let first = first.min(mips - 1);
        (0..slices).map(|s| (s * mips + first, mips - first)).collect()
    };
    let mut parts = Vec::with_capacity(subresources as usize);
    let mut subs = Vec::with_capacity(subresources as usize);
    let mut total = 0u64;
    for (start, count) in ranges {
        // (A next range starts on the placement alignment; the first at 0.)
        total = total.next_multiple_of(PLACEMENT);
        let mut footprints = vec![D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(); count as usize];
        let mut rows = vec![0u32; count as usize];
        let mut bytes = 0;
        // SAFETY: outputs for `count` subresources.
        unsafe {
            host.device.GetCopyableFootprints(
                d,
                start,
                count,
                0,
                Some(footprints.as_mut_ptr()),
                Some(rows.as_mut_ptr()),
                None,
                Some(&mut bytes),
            );
        }
        for (i, (mut footprint, rows)) in footprints.into_iter().zip(rows).enumerate() {
            footprint.Offset += total;
            let sub = start + i as u32;
            let (mip, slice) = if three_d { (sub, 0) } else { (sub % mips, sub / mips) };
            parts.push(crate::texture::Part { mip: base + mip, slice, footprint, rows });
            subs.push(sub);
        }
        total += bytes;
    }
    Some(Footprints { parts, subresources: subs, total })
}

/// The pieces of a texture's memory laid out as `layout` that hold its
/// levels from `first` on, (offset, length), smallest level first in each
/// slice: one run from 0 for one slice (`Layout::bytes_from`), one run per
/// slice for several (slice s at s times the slice's size, its levels from
/// `first` a prefix of it: `tex_mip_commit_levels_q` 0x1443C4850 reads and
/// maps them so per slice). `None` where the layout's slices are not the
/// title's (3D, thick blocks, several samples) and `first` is not 0.
fn runs(layout: &clancy_formats::texture::Layout, first: u32) -> Option<Vec<(u64, u64)>> {
    let d = &layout.desc;
    if first == 0 || first >= d.mips {
        return Some(vec![(0, layout.size)]);
    }
    if layout.slices == 1 {
        return Some(vec![(0, layout.bytes_from(first))]);
    }
    if layout.thick || d.dimension == clancy_formats::texture::Dimension::Tex3d || d.samples != 1 {
        return None;
    }
    let end = layout.mips[first as usize..]
        .iter()
        .map(|m| match m.tail {
            Some(_) => layout.alignment,
            None => m.offset + u64::from(m.pitch) * u64::from(m.rows) * u64::from(d.element_bytes),
        })
        .max()
        .unwrap_or(layout.slice_size)
        .min(layout.slice_size);
    Some((0..u64::from(layout.slices)).map(|s| (s * layout.slice_size, end)).collect())
}

/// The textures the title placed in `[base, base + len)`, for the line of
/// the allocator whose arena that is (the textures of resources' chunks:
/// a mip texture is at a handle, not an address): how many, the bytes their
/// levels take there, and the bytes of the 4 KiB pages that lie wholly
/// inside them, textures that touch taken as one run.
pub(crate) fn placed_in(base: u64, len: u64) -> (u64, u64, u64) {
    fn pages((start, end): (u64, u64)) -> u64 {
        (end & !0xFFF).saturating_sub((start + 0xFFF) & !0xFFF)
    }
    with_registry(|r| {
        let (mut textures, mut bytes, mut whole) = (0u64, 0u64, 0u64);
        let mut run: Option<(u64, u64)> = None;
        for (&at, e) in r.entries.range(base..base.saturating_add(len)) {
            let end = at + e.shape.size as u64;
            textures += 1;
            bytes += e.shape.size as u64;
            run = match run {
                Some((start, reached)) if at <= reached => Some((start, reached.max(end))),
                Some(closed) => {
                    whole += pages(closed);
                    Some((at, end))
                }
                None => Some((at, end)),
            };
        }
        whole += run.map_or(0, pages);
        (textures, bytes, whole)
    })
}

/// The shape of a mip handle's texture of description `key` that holds the
/// levels from `first` on (`crate::mips`).
pub(crate) fn handle_shape(key: &[u32; 14], first: u32) -> Option<Arc<Shape>> {
    shape(key, first, true)
}

/// Several textures' runs at one address as one list: sorted, joined where
/// they meet.
fn union(mut all: Vec<(u64, u64)>) -> Vec<(u64, u64)> {
    all.sort_unstable();
    let mut out: Vec<(u64, u64)> = Vec::with_capacity(all.len());
    for (at, len) in all {
        match out.last_mut() {
            Some((a, l)) if *a + *l >= at => *l = (*l).max(at + len - *a),
            _ => out.push((at, len)),
        }
    }
    out
}

/// The hash of the runs of `bytes`: of all of them as one when they are a
/// single run from 0.
fn hash_runs(bytes: &[u8], runs: &[(u64, u64)]) -> blake3::Hash {
    if let [(0, len)] = runs {
        return blake3::hash(&bytes[..*len as usize]);
    }
    let mut h = blake3::Hasher::new();
    for &(at, len) in runs {
        h.update(&bytes[at as usize..(at + len) as usize]);
    }
    h.finalize()
}

/// Whether the host takes block-compressed textures whose top level is no
/// multiple of the block.
fn unaligned_blocks() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let Some(host) = crate::host::host() else { return false };
        let mut o = D3D12_FEATURE_DATA_D3D12_OPTIONS8::default();
        // SAFETY: a plain query into a struct of its size.
        let asked = unsafe {
            host.device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS8, (&raw mut o).cast(), size_of_val(&o) as u32)
        };
        let on = asked.is_ok() && o.UnalignedBlockTexturesSupported.as_bool();
        tracing::debug!(
            unaligned_blocks = on,
            "texture events: block-compressed host textures that start at a level smaller than the block{}",
            if on { " are made with that level on top" } else { " keep the title's top level" }
        );
        on
    })
}

/// Shapes by description key, first level shown and whether the texture is
/// a mip handle's (`crate::mips`); `None`: the layout library does not know
/// the description.
static SHAPES: Mutex<BTreeMap<([u32; 14], u32, bool), Option<Arc<Shape>>>> = Mutex::new(BTreeMap::new());

fn shape(key: &[u32; 14], first: u32, handle: bool) -> Option<Arc<Shape>> {
    if let Some(s) = SHAPES.lock().unwrap_or_else(|e| e.into_inner()).get(&(*key, first, handle)) {
        return s.clone();
    }
    let made = make_shape(key, first, handle).map(Arc::new);
    SHAPES.lock().unwrap_or_else(|e| e.into_inner()).insert((*key, first, handle), made.clone());
    made
}

/// The shape of a texture of description `key` whose view shows the levels
/// from `first` on. A placed texture holds them where the layout puts them
/// at the start of its memory (else all levels); a mip handle's texture
/// (`handle`) holds them always, of every slice: its levels come from the
/// handle's reads and card copies, not from title memory.
fn make_shape(key: &[u32; 14], first: u32, handle: bool) -> Option<Shape> {
    let layout = crate::resource::placed_layout(key)?;
    let mips = layout.desc.mips;
    if layout.desc.swizzle.xor() || mips == 0 {
        return None;
    }
    let shown = first > 0 && first < mips;
    let held = if shown && (layout.bytes_from(first) < layout.size || handle) { first } else { 0 };
    let block = layout.desc.block.max(1);
    let top = |n: u32| (n >> held).max(1);
    let unaligned = block > 1 && (top(layout.desc.width) % block != 0 || top(layout.desc.height) % block != 0);
    let base = if held > 0 && unaligned && !unaligned_blocks() { 0 } else { held };
    let size = layout.bytes_from(held);
    let (size, runs) = (size as usize, vec![(0, size)]);
    let len = crate::resource::placed_bytes_from(key, first).unwrap_or(size as u64);
    Some(Shape {
        base,
        held,
        levels: mips - base,
        size,
        runs,
        len,
        desc: crate::resource::placed_desc_from(key, base, mips),
        footprints: OnceLock::new(),
        layout,
    })
}

/// How an event found the registry: no entry at its address, the same
/// description with another first level, another description, the same
/// description and first level.
const NEW: usize = 0;
const LEVELS: usize = 1;
const OTHER: usize = 2;
const AGAIN: usize = 3;
/// The kind of a host texture made for a mip handle (`crate::mips`), in
/// [`Hosted`]'s counts (no event's kind is [`AGAIN`]).
const MIP_HANDLE: usize = 3;

/// A host texture of the registry.
///
/// The event that makes it only describes it. The texture itself is made
/// by the first that needs it ([`Hosted::texture`]): the texture thread,
/// handed the event's upload at once, before it reads the bytes; or, if
/// they come first, the drain that sends the upload or a bind or copy that
/// makes a slot showing it. Nothing of the title's call needs it: the call
/// writes a record, and the levels' footprints follow from the
/// description. Placing a texture in a heap in the title's call took 3.5
/// ms of a 20 ms stretch of the title's serial thread where many views
/// were written (a kernel trace).
pub(crate) struct Hosted {
    /// The host's description of it.
    desc: D3D12_RESOURCE_DESC,
    /// The title's description it is made from ([`Shape`]'s).
    title: [u32; 14],
    /// The texture and its bytes on the card, once made. A failed
    /// making is not stored here (V3.8): it lives in `fail`, so
    /// `CLANCY_HOSTED_RETRY` can retry instead of the old permanent
    /// cached `None` that left the placeholder up for good.
    made: OnceLock<(ID3D12Resource, u64)>,
    /// Allocation failures so far and when the next attempt may run
    /// ([`MakeFail`]); exhausted is the old permanent `None`.
    fail: Mutex<MakeFail>,
    /// Serializes who makes it, as `get_or_init` did.
    make_lock: Mutex<()>,
    /// The frame its first copy was sent (`CLANCY_TEX_AGE` stamp for
    /// sent-to-flip; 0 = not stamped).
    sent_frame: AtomicU64,
    /// The kind of event that made it (not [`AGAIN`]), or [`MIP_HANDLE`].
    kind: usize,
    /// It has had a drain: it is in the shader-read state.
    ready: AtomicBool,
    /// The submission whose lists its first drain's copy went ahead of (0:
    /// not drained yet): a list of a submission before it may run before
    /// the copy ([`hold`]).
    sent: AtomicU64,
    /// Copies into it queued and not drained yet.
    queued: std::sync::atomic::AtomicU32,
    /// Its entry left the registry (released, or replaced by a later event
    /// at its address): a slot held for it is decided again ([`due`]). A
    /// mip handle's texture may be the entry of several handles at once, and
    /// leave and enter again (`crate::mips`, the kept textures): it has left
    /// when the last entry that held it has ([`Hosted::enter`],
    /// [`Hosted::leave`], under the registry's lock).
    left: AtomicBool,
    /// The registry's entries that hold it.
    entries: std::sync::atomic::AtomicU32,
    /// The state each drain leaves it in, where every slot showing it reads
    /// it: the shader-read state ([`SHADER_READ`]); with a copy source too
    /// for a loaded handle's texture ([`Hosted::for_loaded`]).
    /// A texture made early, ahead of the drain (`crate::mips`,
    /// `CLANCY_EARLY_TEXTURES`), until `made` takes it: locked while it is
    /// made, so a drain that asks meanwhile waits, not makes another
    /// ([`Hosted::make_early`], [`Hosted::texture`]).
    early: Early<(ID3D12Resource, u64)>,
    /// Where making it early stands, for [`UNDRAINED`].
    early_state: EarlyTrack,
    rest: D3D12_RESOURCE_STATES,
    /// The first title level from which every level's bytes were there at
    /// its last read that went into a copy (`crate::texlevels::NEVER_READ`,
    /// `NONE_THERE`): diagnostics (`crate::texlevels`) and, with
    /// `CLANCY_FILLED_LEVELS`, where its views start ([`shown_from`]).
    present: std::sync::atomic::AtomicU32,
}
// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Hosted {}
// SAFETY: as above.
unsafe impl Sync for Hosted {}

/// Host textures of the registry alive, and their bytes; made and retired
/// by event kind (and those of mip handles), since the start.
static ALIVE: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// The same by what a texture takes of its heap: up to each of
/// [`SIZES`], then more; the count and the bytes.
static ALIVE_BY: [[AtomicU64; 2]; SIZES.len() + 1] = [const { [AtomicU64::new(0), AtomicU64::new(0)] }; SIZES.len() + 1];
/// The bounds of [`ALIVE_BY`]'s classes, in bytes. A texture placed at the
/// default alignment takes 64 KiB at least (`crate::texheap`).
const SIZES: [u64; 7] = [16 << 10, 32 << 10, 64 << 10, 128 << 10, 256 << 10, 1 << 20, 4 << 20];

/// The class of [`ALIVE_BY`] a texture of `bytes` is in.
fn size_class(bytes: u64) -> usize {
    SIZES.iter().position(|&most| bytes <= most).unwrap_or(SIZES.len())
}
static MADE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
static RETIRED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// Host textures of the registry made, by who needed them first
/// ([`Maker`]), and those the host had no memory for; those made with
/// another description than the one their footprints were worked out from
/// (must be 0).
static MADE_BY: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
static NOT_MADE: AtomicU64 = AtomicU64::new(0);
/// V3.8 hosted retry: attempts, suppressed (backoff not due),
/// retries that then succeeded, exhaustions. Said in the TEX_AGE
/// line; counted whenever they happen.
static RETRY_COUNTS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

fn hosted_retry_counts_take() -> (u64, u64, u64, u64) {
    let c = RETRY_COUNTS.each_ref().map(|s| s.swap(0, Relaxed));
    (c[0], c[1], c[2], c[3])
}

/// A hosted texture's allocation-failure state (V3.8).
#[derive(Clone, Copy, Default)]
struct MakeFail {
    attempts: u32,
    next_retry_frame: u64,
    exhausted: bool,
}

/// Frames to wait after failure `attempts` (1-based) before the
/// next try; the sixth failure exhausts (~47 s at 30 fps of
/// retries, then the old permanent `None` -- a real VRAM pressure
/// problem is the kept cache's/governor's to solve, not retries').
fn backoff_frames(attempts: u32) -> u64 {
    match attempts {
        0 | 1 => 30,
        2 => 60,
        3 => 120,
        4 => 240,
        _ => 480,
    }
}

const MAKE_ATTEMPTS_MAX: u32 = 6;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum MakeDecision {
    Try,
    Wait,
    Exhausted,
}

/// Whether a making may run now, pure: exhausted never, before the
/// backoff frame waits, else tries.
fn make_decision(fail: MakeFail, frame: u64) -> MakeDecision {
    if fail.exhausted {
        MakeDecision::Exhausted
    } else if fail.attempts > 0 && frame < fail.next_retry_frame {
        MakeDecision::Wait
    } else {
        MakeDecision::Try
    }
}
static MADE_UNLIKE: AtomicU64 = AtomicU64::new(0);

/// A thing made early, ahead of the one that needs it
/// ([`Hosted::make_early`], ported from the vodka launcher): that one
/// takes it ([`Early::close`]), waiting for one being made, and from then
/// on none is made early. A making early that fails is not kept.
pub(crate) struct Early<T>(Mutex<EarlyState<T>>);

enum EarlyState<T> {
    Open,
    Made(T),
    Closed,
}

impl<T> Early<T> {
    pub(crate) fn new() -> Self {
        Early(Mutex::new(EarlyState::Open))
    }

    pub(crate) fn make(&self, make: impl FnOnce() -> Option<T>) -> MadeEarly {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if !matches!(*state, EarlyState::Open) {
            return MadeEarly::Already;
        }
        match make() {
            Some(made) => {
                *state = EarlyState::Made(made);
                MadeEarly::Made
            }
            None => MadeEarly::NotMade,
        }
    }

    pub(crate) fn close(&self) -> Option<T> {
        match std::mem::replace(&mut *self.0.lock().unwrap_or_else(|e| e.into_inner()), EarlyState::Closed) {
            EarlyState::Made(made) => Some(made),
            _ => None,
        }
    }
}

/// What [`Hosted::make_early`] did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum MadeEarly {
    Made,
    NotMade,
    Already,
}

/// Things made early and not drained yet: now, and the most since the start.
#[derive(Default)]
pub(crate) struct Undrained {
    now: AtomicU64,
    most: AtomicU64,
}

impl Undrained {
    pub(crate) const fn new() -> Self {
        Undrained { now: AtomicU64::new(0), most: AtomicU64::new(0) }
    }

    pub(crate) fn get(&self) -> (u64, u64) {
        (self.now.load(Relaxed), self.most.load(Relaxed))
    }
}

static UNDRAINED: Undrained = Undrained::new();

/// Made early and dropped before any drain gave the slot back
/// ([`Hosted`]'s `Drop`): counted, warned at powers of two. Without
/// giving it back, a cap's worth of such leaks (`CLANCY_EARLY_MOST`)
/// held early making off for good.
static EARLY_LEAKED: AtomicU64 = AtomicU64::new(0);

pub(crate) fn early_undrained() -> (u64, u64) {
    UNDRAINED.get()
}

/// Where making one thing early stands, for an [`Undrained`].
#[derive(Default)]
pub(crate) struct EarlyTrack(std::sync::atomic::AtomicU8);

const EARLY_GIVEN: u8 = 1;
const EARLY_UNDRAINED: u8 = 2;
const EARLY_DONE: u8 = 3;

impl EarlyTrack {
    pub(crate) fn give(&self) -> bool {
        self.0.compare_exchange(0, EARLY_GIVEN, Relaxed, Relaxed).is_ok()
    }

    pub(crate) fn not_given(&self) {
        let _ = self.0.compare_exchange(EARLY_GIVEN, 0, Relaxed, Relaxed);
    }

    pub(crate) fn made(&self, undrained: &Undrained) {
        if self.0.compare_exchange(EARLY_GIVEN, EARLY_UNDRAINED, Relaxed, Relaxed).is_ok() {
            let now = undrained.now.fetch_add(1, Relaxed) + 1;
            undrained.most.fetch_max(now, Relaxed);
        }
    }

    pub(crate) fn dealt_with(&self) {
        let _ = self.0.compare_exchange(EARLY_GIVEN, EARLY_DONE, Relaxed, Relaxed);
    }

    /// The drain (or the drop) came: whether this call is the one that
    /// gave the undrained slot back. The compare-exchange already
    /// guarantees it happens at most once.
    pub(crate) fn drained(&self, undrained: &Undrained) -> bool {
        let done = self.0.compare_exchange(EARLY_UNDRAINED, EARLY_DONE, Relaxed, Relaxed).is_ok();
        if done {
            undrained.now.fetch_sub(1, Relaxed);
        }
        done
    }
}

pub(crate) fn make_early_counted<T>(
    early: &Early<T>,
    track: &EarlyTrack,
    undrained: &Undrained,
    make: impl FnOnce() -> Option<T>,
) -> MadeEarly {
    early.make(|| {
        let made = make()?;
        track.made(undrained);
        Some(made)
    })
}

/// Who needed a registry texture first and so made it.
#[derive(Clone, Copy)]
pub(crate) enum Maker {
    /// The texture thread, before it reads the levels' bytes.
    Thread = 0,
    /// A drain: its upload, or the read the texture thread had not
    /// reached.
    Drain = 1,
    /// A bind or a copy that makes a slot showing it.
    Slot = 2,
}

impl Hosted {
    /// For the levels of `shape`: described, not made yet. `None`: the
    /// description is no texture's.
    fn make(shape: &Shape, kind: usize) -> Option<Hosted> {
        crate::host::host()?;
        let desc = crate::resource::placed_host_desc(&shape.desc)?;
        Some(Hosted {
            desc,
            title: shape.desc,
            made: OnceLock::new(),
            fail: Mutex::new(MakeFail::default()),
            make_lock: Mutex::new(()),
            sent_frame: AtomicU64::new(0),
            kind,
            ready: AtomicBool::new(false),
            sent: AtomicU64::new(0),
            queued: Default::default(),
            left: AtomicBool::new(false),
            entries: Default::default(),
            early: Early::new(),
            early_state: Default::default(),
            rest: SHADER_READ,
            present: std::sync::atomic::AtomicU32::new(NEVER_READ),
        })
    }

    /// For the levels of a mip handle's `shape` (`crate::mips`): described,
    /// not made yet. `None`: the description is no texture's.
    pub(crate) fn for_handle(shape: &Shape) -> Option<Arc<Hosted>> {
        Hosted::make(shape, MIP_HANDLE).map(Arc::new)
    }

    /// For a loaded handle's texture of `shape` (`crate::mips`): as
    /// [`Hosted::for_handle`], resting in the shader-read and copy-source
    /// states together, which a view and a copy out of it both read with
    /// no move (`crate::mips::level_image`).
    pub(crate) fn for_loaded(shape: &Shape) -> Option<Arc<Hosted>> {
        let mut hosted = Hosted::make(shape, MIP_HANDLE)?;
        hosted.rest = D3D12_RESOURCE_STATES(SHADER_READ.0 | D3D12_RESOURCE_STATE_COPY_SOURCE.0);
        Some(Arc::new(hosted))
    }

    /// The state each drain leaves it in ([`Hosted::rest`]).
    pub(crate) fn rest(&self) -> D3D12_RESOURCE_STATES {
        self.rest
    }

    /// The host's description of it.
    pub(crate) fn desc(&self) -> &D3D12_RESOURCE_DESC {
        &self.desc
    }

    /// A drain moved it to the shader-read state, ahead of a submission
    /// that is not yet the one readers may rely on ([`Hosted::set_sent`]
    /// is told that one): a mip handle's texture between its first upload
    /// and the completion of its level set.
    pub(crate) fn drained(&self) {
        self.ready.store(true, Relaxed);
        self.early_state.drained(&UNDRAINED);
    }

    /// A read of `shape`'s levels at `address` for a copy into it found
    /// `missing` bytes of them not there: the first level from which all
    /// were there is noted ([`complete_from`]); the level noted before
    /// and the one noted now are given back ([`filled_read`]), so the
    /// caller never rereads the atomic a concurrent read may have
    /// swapped meanwhile.
    fn read_for_copy(&self, address: u64, shape: &Shape, missing: u64) -> (u32, u32) {
        let present = if missing == 0 { shape.held } else { complete_from(address, shape) };
        (self.present.swap(present, Relaxed), present)
    }

    /// The texture, made now if none needed it before (`by`: who asks; one
    /// that asks while another makes it waits for that one's). `None`:
    /// the host had no memory for it. With `CLANCY_HOSTED_RETRY` off
    /// that is permanent, as before; with it on, a later ask past
    /// the backoff retries (up to [`MAKE_ATTEMPTS_MAX`] attempts),
    /// and an ask inside the backoff returns `None` without trying
    /// (counted suppressed) -- callers that would drop bytes on
    /// `None` defer instead ([`Hosted::make_failed`]).
    pub(crate) fn texture(&self, by: Maker) -> Option<&ID3D12Resource> {
        if let Some((texture, _)) = self.made.get() {
            return Some(texture);
        }
        let _making = self.make_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((texture, _)) = self.made.get() {
            return Some(texture);
        }
        let retry = crate::perf_flags::hosted_retry();
        {
            let fail = *self.fail.lock().unwrap_or_else(|e| e.into_inner());
            match make_decision(fail, crate::frame::current()) {
                MakeDecision::Exhausted => return None,
                MakeDecision::Wait if retry => {
                    RETRY_COUNTS[1].fetch_add(1, Relaxed);
                    return None;
                }
                _ => {}
            }
        }
        // One made early is taken; one being made early is waited
        // for. From here on none is made early.
        let made = self.early.close().or_else(|| self.make_texture(by));
        match made {
            Some(made) => {
                let attempts = {
                    let mut fail = self.fail.lock().unwrap_or_else(|e| e.into_inner());
                    let attempts = fail.attempts;
                    *fail = MakeFail::default();
                    attempts
                };
                if attempts > 0 {
                    RETRY_COUNTS[2].fetch_add(1, Relaxed);
                }
                let _ = self.made.set(made);
                self.made.get().map(|(texture, _)| texture)
            }
            None => {
                NOT_MADE.fetch_add(1, Relaxed);
                let mut fail = self.fail.lock().unwrap_or_else(|e| e.into_inner());
                fail.attempts += 1;
                RETRY_COUNTS[0].fetch_add(1, Relaxed);
                if !retry || fail.attempts >= MAKE_ATTEMPTS_MAX {
                    fail.exhausted = true;
                    RETRY_COUNTS[3].fetch_add(1, Relaxed);
                } else {
                    fail.next_retry_frame =
                        crate::frame::current().saturating_add(backoff_frames(fail.attempts));
                }
                if fail.attempts == 1 || fail.attempts.is_power_of_two() {
                    tracing::warn!(
                        attempts = fail.attempts,
                        exhausted = fail.exhausted,
                        "texture events: host had no memory for a texture (CLANCY_HOSTED_RETRY)"
                    );
                }
                None
            }
        }
    }

    /// It failed to be made and a retry may still cure it
    /// (`CLANCY_HOSTED_RETRY`): a drain defers its group/upload
    /// whole instead of recording without the bytes.
    pub(crate) fn make_failed(&self) -> bool {
        if self.made.get().is_some() || !crate::perf_flags::hosted_retry() {
            return false;
        }
        let fail = self.fail.lock().unwrap_or_else(|e| e.into_inner());
        fail.attempts > 0 && !fail.exhausted
    }

    /// An allocation failure is cached against it (retry pending or
    /// exhausted): the HELD no-texture census.
    fn unmade_cached(&self) -> bool {
        self.made.get().is_none()
            && self.fail.lock().unwrap_or_else(|e| e.into_inner()).attempts > 0
    }

    /// Makes the texture ahead of the drain that needs it (`crate::mips`'s
    /// thread, `CLANCY_EARLY_TEXTURES`), unless it was made or is being
    /// made. A making that fails is not kept: the drain asks again.
    pub(crate) fn make_early(&self) -> MadeEarly {
        if self.made.get().is_some() {
            return MadeEarly::Already;
        }
        // Inside a retry backoff the early threads do not hammer the
        // allocation either; the drain's ask is the retry.
        if crate::perf_flags::hosted_retry() {
            let fail = *self.fail.lock().unwrap_or_else(|e| e.into_inner());
            if make_decision(fail, crate::frame::current()) != MakeDecision::Try {
                return MadeEarly::Already;
            }
        }
        let made = make_early_counted(&self.early, &self.early_state, &UNDRAINED, || self.make_texture(Maker::Thread));
        if made == MadeEarly::Made {
            let _ = self.texture(Maker::Thread);
        }
        made
    }

    pub(crate) fn give_early(&self) -> bool {
        self.early_state.give()
    }

    pub(crate) fn not_given_early(&self) {
        self.early_state.not_given();
    }

    pub(crate) fn early_dealt_with(&self) {
        self.early_state.dealt_with();
    }

    fn make_texture(&self, by: Maker) -> Option<(ID3D12Resource, u64)> {
        let _zone = clancy_tracy::zone!("texture events: a host texture for the placement");
        crate::host::host()?;
        let texture = crate::resource::placed_host_texture(&self.title)?;
        // SAFETY: a plain query on a live resource.
        let made = unsafe { texture.GetDesc() };
        let bytes = crate::hostmem::allocation_bytes(&made).unwrap_or(0);
        // What the footprints go by ([`footprints`]).
        let d = &self.desc;
        let unlike = (made.Dimension, made.Width, made.Height, made.DepthOrArraySize, made.MipLevels)
            != (d.Dimension, d.Width, d.Height, d.DepthOrArraySize, d.MipLevels)
            || (made.Format, made.SampleDesc.Count) != (d.Format, d.SampleDesc.Count);
        if unlike && MADE_UNLIKE.fetch_add(1, Relaxed) == 0 {
            tracing::error!(
                ?made,
                described = ?d,
                "texture events: a host texture was made with another description than the one its levels' \
                 footprints were worked out from (said once; counted)"
            );
        }
        ALIVE[0].fetch_add(1, Relaxed);
        ALIVE[1].fetch_add(bytes, Relaxed);
        let sized = &ALIVE_BY[size_class(bytes)];
        sized[0].fetch_add(1, Relaxed);
        sized[1].fetch_add(bytes, Relaxed);
        MADE[self.kind].fetch_add(1, Relaxed);
        MADE_BY[by as usize].fetch_add(1, Relaxed);
        Some((texture, bytes))
    }

    /// The texture if it was made.
    pub(crate) fn made(&self) -> Option<&ID3D12Resource> {
        self.made.get().map(|(texture, _)| texture)
    }

    /// Its bytes on the card, if it was made.
    pub(crate) fn bytes(&self) -> Option<u64> {
        self.made.get().map(|(_, bytes)| *bytes)
    }

    /// The host had no memory for it and no retry will cure it
    /// (exhausted, or retry off: the old permanent `None`). A
    /// retry-pending texture is not unmade: the store may hand it
    /// out and the drain defers on it ([`Hosted::make_failed`]).
    pub(crate) fn unmade(&self) -> bool {
        self.made.get().is_none()
            && self.fail.lock().unwrap_or_else(|e| e.into_inner()).exhausted
    }

    /// An entry of the registry holds it from now on.
    fn enter(&self) {
        self.entries.fetch_add(1, Relaxed);
        self.left.store(false, Relaxed);
    }

    /// An entry that held it left the registry: it has left with the last.
    fn leave(&self) {
        if self.entries.fetch_sub(1, Relaxed) <= 1 {
            self.entries.store(0, Relaxed);
            self.left.store(true, Relaxed);
        }
    }

    /// Whether it has had a drain (it is in the shader-read state).
    pub(crate) fn ready(&self) -> bool {
        self.ready.load(Relaxed)
    }

    /// Its drain is recorded: its copy went ahead of submission `number`'s
    /// lists (the first such number is kept).
    pub(crate) fn set_sent(&self, number: u64) {
        let _ = self.sent.compare_exchange(0, number, Relaxed, Relaxed);
        if crate::perf_flags::tex_age() {
            let _ = self
                .sent_frame
                .compare_exchange(0, crate::frame::current().max(1), Relaxed, Relaxed);
        }
        self.ready.store(true, Relaxed);
    }

    /// Whether every list that runs after a write of a slot now is ordered
    /// after its first copy: the copy is on the queue, and every submission
    /// sent before it has finished (the host's one queue runs them in
    /// order).
    fn copied_before_any_reader(&self) -> bool {
        let sent = self.sent.load(Relaxed);
        sent != 0 && crate::host::finished() + 1 >= sent
    }
}

impl Drop for Hosted {
    fn drop(&mut self) {
        // Made early and never drained (it never reached a drain's
        // `seen`, or was let go first): give the undrained slot back,
        // or 2048 such leaks switch early making off for the session
        // (`crate::mips`'s cap). Before the early return below on
        // purpose: the slot is owed even if nothing was made.
        if self.early_state.drained(&UNDRAINED) {
            let n = EARLY_LEAKED.fetch_add(1, Relaxed) + 1;
            if n.is_power_of_two() {
                tracing::warn!(
                    leaked = n,
                    "textures: made early and dropped before a drain (CLANCY_EARLY_TEXTURES)"
                );
            }
        }
        // (One that left before any needed it was never made.)
        let made = self.made.take().or_else(|| self.early.close());
        let Some((texture, bytes)) = made else { return };
        ALIVE[0].fetch_sub(1, Relaxed);
        ALIVE[1].fetch_sub(bytes, Relaxed);
        let by = &ALIVE_BY[size_class(bytes)];
        by[0].fetch_sub(1, Relaxed);
        by[1].fetch_sub(bytes, Relaxed);
        RETIRED[self.kind].fetch_add(1, Relaxed);
        // A running submission may still read it.
        crate::host::retire(texture);
    }
}

/// Events numbered in their order: an entry carries its last event's
/// number, so a doubt about an entry is settled by a later event at its
/// address (a new number there), whatever texture that event made.
static SERIAL: AtomicU64 = AtomicU64::new(1);

/// A texture the title placed, by its start address.
struct Entry {
    key: [u32; 14],
    /// The first level its last event showed.
    first: u32,
    /// Its last event's number ([`SERIAL`]) and kind ([`NEW`] and the others).
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    serial: u64,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    kind: usize,
    shape: Arc<Shape>,
    hosted: Arc<Hosted>,
    /// For the check: the hash of the bytes read for its last upload, and
    /// the frame of its last event.
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    hash: Option<blake3::Hash>,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    frame: u64,
    /// With the check: the title's return chain of its last event.
    #[cfg(feature = "diagnostics")]
    chain: [u64; crate::writers::DEPTH],
}

#[derive(Default)]
struct Registry {
    entries: BTreeMap<u64, Entry>,
    /// Title slots whose host slot shows a texture of the registry: by
    /// handle the view it was made from, and by address the handles and
    /// textures.
    by_handle: BTreeMap<u64, Shown>,
    /// Title slots whose record a texture event wrote (device 0x230 through
    /// [`placed`]: the title's own view slot of the texture), with that
    /// record's key (`descriptor::record_key`). A record copied into a slot
    /// is not the slot's own ([`hold`]).
    written: BTreeMap<u64, u64>,
    by_address: BTreeMap<u64, Vec<(u64, Arc<Hosted>)>>,
    /// Title slots whose host slot still shows a texture whose memory the
    /// title released ([`release`]): the view it was made from and the
    /// texture, until the slot is made again or made null ([`linger`]). The
    /// console's slot names the released memory until the title writes it.
    lingering: BTreeMap<u64, (Shown, Arc<Hosted>)>,
    /// By mip handle, in the order exchanged: the entries that wait behind
    /// the handle's entry until a drain has sent their texture's copies
    /// ([`handle_shows`], [`handle_sent`]).
    waiting: BTreeMap<u64, Vec<Entry>>,
    /// Where the check goes on.
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    cursor: u64,
}

impl Registry {
    /// The title slot at `handle` is made from `view` of the texture
    /// `found` has, or (none) shows no texture of the registry.
    fn show(&mut self, handle: u64, view: &View, found: &Found) {
        self.forget_slot(handle);
        let (Ok((hosted, _)), View::Placed(_, resource, desc)) = (&found.texture, view) else { return };
        let at = address(desc);
        let mut words = [0; 10];
        words.copy_from_slice(&desc[..10]);
        self.by_handle.insert(handle, Shown { address: at, key: crate::resource::placed_desc_key(resource), view: words });
        self.by_address.entry(at).or_default().push((handle, hosted.clone()));
    }

    fn forget_slot(&mut self, handle: u64) {
        self.lingering.remove(&handle);
        let Some(Shown { address: at, .. }) = self.by_handle.remove(&handle) else { return };
        if let Some(slots) = self.by_address.get_mut(&at) {
            slots.retain(|(h, _)| *h != handle);
            if slots.is_empty() {
                self.by_address.remove(&at);
            }
        }
    }

    /// No entry at `address` after an event that makes none; the event is
    /// the address's last view write. The staged views' entries of the
    /// views written there before it end (`crate::descriptor::stage::left`).
    fn unplace(&mut self, address: u64) {
        self.remove_entry(address);
        crate::descriptor::stage::left(address, address + 1);
    }

    /// The entry at `address` leaves the registry, and those waiting
    /// behind it (a mip handle's, [`handle_shows`]).
    fn remove_entry(&mut self, address: u64) {
        if let Some(e) = self.entries.remove(&address) {
            e.hosted.leave();
        }
        if !self.waiting.is_empty()
            && let Some(waiting) = self.waiting.remove(&address)
        {
            for e in waiting {
                e.hosted.leave();
            }
        }
    }

    /// The starts of the entries whose range meets `[start, end)`.
    fn meeting(&self, start: u64, end: u64) -> Vec<u64> {
        let before = self.entries.range(..start).next_back().filter(|(a, e)| e.shape.meets(**a, start, end)).map(|(a, _)| *a);
        before.into_iter().chain(self.entries.range(start..end).map(|(a, _)| *a)).collect()
    }
}

static REGISTRY: Mutex<Option<Registry>> = Mutex::new(None);

fn with_registry<R>(f: impl FnOnce(&mut Registry) -> R) -> R {
    let mut g = REGISTRY.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Registry::default))
}

/// An upload waiting for a drain.
struct Pending {
    late: Arc<Late>,
    /// The frame its event came in.
    frame: u64,
    /// Submissions started when it queued (`CLANCY_TEX_AGE` age in
    /// submissions; 0 when not stamped).
    sub: u64,
}

impl Pending {
    fn new(late: Arc<Late>, frame: u64) -> Pending {
        let sub = if crate::perf_flags::tex_age() {
            crate::host::started()
        } else {
            0
        };
        Pending { late, frame, sub }
    }
}

/// A queued upload's bytes. The title leaves the memory a view names as it
/// is from the view's write to the memory's release (on the console the GPU
/// reads it there at every draw), so the bytes need not be read inside the
/// title's call: the texture thread reads and detiles them ([`read_late`]),
/// or the drain that reaches the upload first. A release of the memory
/// marks the upload ([`release`], before the memory goes): a read that ends
/// after the mark is thrown away, and none starts.
struct Late {
    hosted: Arc<Hosted>,
    shape: Arc<Shape>,
    address: u64,
    /// `hosted.ready()` at creation (V3.8): first-copy/refill as it
    /// was when the upload queued, not as the drain finds it after
    /// the queue wait reclassified it. The texevents priority order
    /// (`CLANCY_TEXEVENTS_PRIO`) goes by this stamp.
    ready_at_creation: bool,
    state: Mutex<Bytes>,
    /// Told when a read ends or the upload is dropped (a drain waits for a
    /// read the texture thread is in).
    settled: std::sync::Condvar,
}
// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Late {}
// SAFETY: as above.
unsafe impl Sync for Late {}

enum Bytes {
    /// Not read yet.
    Waiting,
    /// One thread is reading them.
    Reading,
    /// In upload memory (the buffer and the offset in it; none: they could
    /// not be detiled, no copy), with the bytes counted against [`BOUND`].
    Read(Option<(ID3D12Resource, u64)>, u64),
    /// Their memory was released first: no copy, only the move to the
    /// shader-read state.
    Dropped,
}

impl Late {
    fn new(hosted: Arc<Hosted>, shape: Arc<Shape>, address: u64) -> Arc<Late> {
        let ready_at_creation = hosted.ready();
        Arc::new(Late {
            hosted,
            shape,
            address,
            ready_at_creation,
            state: Mutex::new(Bytes::Waiting),
            settled: std::sync::Condvar::new(),
        })
    }

    fn state(&self) -> std::sync::MutexGuard<'_, Bytes> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Paging heartbeat counts (V4.08, `CLANCY_PAGING_HEARTBEAT`):
/// finished drain waits on the texture thread by bucket
/// (`clancy_core::switch::heartbeat_bucket`), total ms, max ms.
/// Said and begun again by `crate::motor322::window_tick`.
static PAGING_HB: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

fn note_paging_heartbeat(elapsed_ms: u64) {
    PAGING_HB[clancy_core::switch::heartbeat_bucket(elapsed_ms)].fetch_add(1, Relaxed);
    PAGING_HB[4].fetch_add(elapsed_ms, Relaxed);
    PAGING_HB[5].fetch_max(elapsed_ms, Relaxed);
}

/// The heartbeat counts since the last line, begun again.
pub(crate) fn paging_heartbeat_take() -> [u64; 6] {
    std::array::from_fn(|i| PAGING_HB[i].swap(0, Relaxed))
}

/// Reads and detiles `late`'s bytes unless that is done, being done by the
/// other reader (a drain then waits for it) or of no use any more.
/// `by_drain`: a drain reads what the texture thread has not reached; the
/// texture thread leaves an upload over the upload bound to the drain.
fn read_late(late: &Late, by_drain: bool) {
    struct ReadingGuard<'a> {
        late: &'a Late,
        armed: bool,
    }
    impl Drop for ReadingGuard<'_> {
        fn drop(&mut self) {
            if !self.armed {
                return;
            }
            let mut state = self.late.state();
            if matches!(*state, Bytes::Reading) {
                *state = Bytes::Read(None, 0);
            }
            drop(state);
            self.late.settled.notify_all();
        }
    }

    {
        let mut state = late.state();
        if by_drain && matches!(*state, Bytes::Reading) {
            // The drain holds the submissions' lock: it waits for the worker in
            // beats and says a long wait, instead of waiting with no end
            // (Clancy 1.9.6). With the paging heartbeat counter on, the beats
            // are its 50 ms slices and the wait is counted (V4.08, counter
            // only: nothing is released by waking).
            let began = std::time::Instant::now();
            let mut said = false;
            let heartbeat = crate::perf_flags::paging_heartbeat();
            while matches!(*state, Bytes::Reading) {
                let slice = if heartbeat {
                    std::time::Duration::from_millis(clancy_core::switch::HEARTBEAT_SLICE_MS)
                } else {
                    std::time::Duration::from_secs(1)
                };
                let (next, _) = late.settled.wait_timeout(state, slice).unwrap_or_else(|e| e.into_inner());
                state = next;
                if !said && matches!(*state, Bytes::Reading) && began.elapsed() >= std::time::Duration::from_secs(2) {
                    said = true;
                    tracing::warn!(
                        address = format_args!("{:#x}", late.address),
                        "texture events: a drain still waits for a texture worker's read after 2 s"
                    );
                }
                if heartbeat
                    && !clancy_core::switch::heartbeat_step(
                        began.elapsed().as_millis() as u64,
                        !matches!(*state, Bytes::Reading),
                    )
                {
                    break;
                }
            }
            if heartbeat {
                note_paging_heartbeat(began.elapsed().as_millis() as u64);
            }
        } else {
            while by_drain && matches!(*state, Bytes::Reading) {
                state = late.settled.wait(state).unwrap_or_else(|e| e.into_inner());
            }
        }
        if !matches!(*state, Bytes::Waiting) {
            return;
        }
        *state = Bytes::Reading;
    }
    let mut guard = ReadingGuard { late, armed: true };
    let _zone = clancy_tracy::zone!("texture events: detile");
    #[cfg(feature = "diagnostics")]
    let began = std::time::Instant::now();
    #[cfg(not(feature = "diagnostics"))]
    let began = prep_clock();
    // No lock is held over the read: a release marks the upload and goes on.
    let mut settle = |to: Bytes| {
        guard.armed = false;
        let mut state = late.state();
        let kept = matches!(*state, Bytes::Reading);
        if kept {
            *state = to;
        }
        drop(state);
        late.settled.notify_all();
        kept
    };
    // The host texture, if no slot needed it yet: here, on the texture
    // thread, for nearly every one. One the host has no memory for has no
    // copy, and its entry leaves: its views read null.
    if late.hosted.texture(if by_drain { Maker::Drain } else { Maker::Thread }).is_none() {
        // V3.8 retry: a failed-not-exhausted texture keeps its
        // upload waiting whole; settling it read-none would drop
        // the bytes and the cured texture would show empty. The
        // drain defers it (its mirrors held by STR-01) until the
        // backoff retry succeeds or exhausts.
        if late.hosted.make_failed() {
            if crate::perf_flags::tex_age() {
                TEX_UNMADE_DEFERRED.fetch_add(1, Relaxed);
            }
            settle(Bytes::Waiting);
            return;
        }
        if crate::perf_flags::tex_age() {
            TEX_UNMADE_DROPPED.fetch_add(1, Relaxed);
        }
        if settle(Bytes::Read(None, 0)) {
            add(REFUSED, 1);
            let gone = with_registry(|r| {
                let its = r.entries.get(&late.address).is_some_and(|e| Arc::ptr_eq(&e.hosted, &late.hosted));
                if its {
                    r.unplace(late.address);
                }
                its
            });
            if gone {
                told(late.address);
            }
        }
        return;
    }
    let footprints = late.shape.footprints(&late.hosted.desc);
    let memory = footprints.and_then(|f| {
        upload_then(
            f.total,
            |q| by_drain || q.bytes == 0 || q.bytes + f.total <= BOUND,
            |q, cut| {
                if !by_drain {
                    q.bytes += f.total;
                }
                cut
            },
        )
    });
    let (Some(f), Some((buffer, offset, at))) = (footprints, memory) else {
        // No upload memory: the drain's turn, which goes without the copy.
        // A thread return over the bound hands the read to preparing;
        // counted (V3.8) so the bound's cost is a number, not a guess.
        if !by_drain && footprints.is_some() && crate::perf_flags::tex_age() {
            TEX_BOUND_RETURNS[0].fetch_add(1, Relaxed);
            TEX_BOUND_RETURNS[1].fetch_add(
                footprints.map_or(0, |f| f.total),
                Relaxed,
            );
        }
        settle(if by_drain { Bytes::Read(None, 0) } else { Bytes::Waiting });
        return;
    };
    let mut hash = None;
    let reader = if by_drain { Reader::Drain } else { Reader::Thread };
    // The missing count is asked for whenever it is used: the
    // diagnostics report, or filled levels in a release build (without
    // asking, `missing` stayed 0 there and filled levels never fired).
    let want_missing = cfg!(feature = "diagnostics") || crate::perf_flags::filled_levels();
    let (detiled, missing) = with_runs(late.address, late.shape.size, &late.shape.runs, reader, want_missing, |tiled| {
        if check_on() {
            hash = Some(hash_runs(tiled, &late.shape.runs));
        }
        crate::texture::detile_into(&late.shape.layout, tiled, at, &f.parts)
    });
    let counted = if by_drain { 0 } else { f.total };
    if !settle(Bytes::Read(detiled.then_some((buffer, offset)), counted)) {
        // Released while it was read: the bytes may be anything. The release
        // found it reading and gave back nothing for it: its bytes are given
        // back here, or the queue would count them until the next drain and
        // send the texture thread's uploads to the drain meanwhile.
        add(READ_RELEASED, 1);
        if counted != 0 {
            with_queue(|q| q.bytes = q.bytes.saturating_sub(counted));
        }
        return;
    }
    #[cfg(feature = "diagnostics")]
    add(if by_drain { DRAIN_READ_US } else { LATE_US }, began.elapsed().as_micros() as u64);
    #[cfg(feature = "diagnostics")]
    prep_us(if by_drain { 4 } else { 3 }, Some(began));
    #[cfg(not(feature = "diagnostics"))]
    prep_us(if by_drain { 4 } else { 3 }, began);
    if !detiled {
        add(NOT_DETILED, 1);
        return;
    }
    add(if by_drain { BYTES_AT_DRAIN } else { BYTES_AT_EVENT }, f.total);
    prep(if by_drain { 1 } else { 0 }, f.total);
    if by_drain {
        add(DEFERRED, 1);
        prep(2, 1);
    }
    let (before, now) = late.hosted.read_for_copy(late.address, &late.shape, missing);
    if crate::perf_flags::filled_levels() {
        filled_read(late, before, now);
    }
    if hash.is_some() || missing > 0 {
        with_registry(|r| {
            if let Some(e) = r.entries.get_mut(&late.address)
                && Arc::ptr_eq(&e.hosted, &late.hosted)
            {
                if hash.is_some() {
                    e.hash = hash;
                }
                #[cfg(feature = "diagnostics")]
                {
                    let serial = e.serial;
                    not_there(r, (late.address, serial), &late.shape, missing, by_drain, crate::frame::current());
                }
            }
        });
    }
}

/// A worker's [`read_late`] that survives a panic in it. Without this the
/// worker thread ended, its entry stayed `Reading`, and the next drain to
/// need it (under the submissions' lock) waited forever. Now the entry is
/// read with no copy (as when upload memory runs out): the drain goes
/// without it and nothing is read twice.
fn read_texture_kept(late: &Late) {
    let read = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| read_late(late, false)));
    if read.is_err() {
        abandon_read(&mut late.state());
        late.settled.notify_all();
        static SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
            tracing::error!(
                address = format_args!("{:#x}", late.address),
                "texture events: a texture worker's read panicked; that texture goes without its copy (said once)"
            );
        }
    }
}

/// After a read panicked: a read still marked `Reading` is done, with no copy.
fn abandon_read(state: &mut Bytes) {
    if matches!(*state, Bytes::Reading) {
        *state = Bytes::Read(None, 0);
    }
}

/// Hands `late` to the texture thread, started at the first one. Without
/// the thread the drain reads it.
fn send_late(late: &Arc<Late>) {
    static THREAD: OnceLock<Option<Mutex<std::sync::mpsc::Sender<Arc<Late>>>>> = OnceLock::new();
    let thread = THREAD.get_or_init(|| {
        let (send, receive) = std::sync::mpsc::channel::<Arc<Late>>();
        let work = move || {
            crate::host::frame_thread();
            for late in receive {
                read_texture_kept(&late);
            }
        };
        match std::thread::Builder::new().name("clancy-textures".into()).spawn(work) {
            Ok(_) => Some(Mutex::new(send)),
            Err(e) => {
                tracing::warn!("texture events: no texture thread, the drains read the textures' bytes: {e}");
                None
            }
        }
    });
    if let Some(send) = thread {
        let _ = send.lock().unwrap_or_else(|e| e.into_inner()).send(late.clone());
    }
}

struct Arena {
    buffer: ID3D12Resource,
    data: *mut u8,
    used: u64,
}

#[derive(Default)]
struct Queue {
    uploads: Vec<Pending>,
    /// Title slots the events wrote, to make at the drain, with the
    /// address of the texture each depends on (0: unknown, held
    /// fail-closed behind any deferred upload; V3.5 STR-01).
    mirrors: Vec<(u64, u64)>,
    /// Title slots showing a texture whose levels with bytes changed, made
    /// again at the drain after its copy (`CLANCY_FILLED_LEVELS`), with
    /// that texture's address as above.
    remakes: Vec<(u64, u64)>,
    /// Title slots to make null at the drain if their host slot still shows
    /// that texture (its memory was released).
    unbind: Vec<(u64, Arc<Hosted>)>,
    /// Upload bytes waiting.
    bytes: u64,
    arena: Option<Arena>,
    /// Arenas made and not cut from yet, for the next that is short of room
    /// (`CLANCY_UPLOAD_ARENA_SHARED`, [`upload_then`]).
    spares: Vec<Arena>,
    /// Uploads into title texture objects' host copies (the video planes),
    /// in event order, their bytes taken at the event ([`take_objects`]).
    objects: Vec<ObjectUpload>,
}
// SAFETY: D3D12 objects are free-threaded; the arena's mapping is written
// only by the thread that cut the piece.
unsafe impl Send for Queue {}

/// Upload memory a cut lacks ([`Queue::cut`]): a buffer of its own of
/// that many bytes, or a new arena.
enum Want {
    Own(u64),
    Arena,
}

/// Upload memory made for a [`Want`], with no lock held ([`make_upload`]).
enum Made {
    Own(ID3D12Resource, *mut u8),
    Arena(Arena),
}

/// A cut of upload memory: the buffer, the offset in it, where the CPU
/// writes the bytes.
type Cut = (ID3D12Resource, u64, *mut u8);

/// The upload memory `want` asks for. Called with no lock held: a creation
/// is a driver call.
fn make_upload(want: Want) -> Option<Made> {
    let host = crate::host::host()?;
    Some(match want {
        Want::Own(len) => {
            let (buffer, data) = host.upload_buffer(crate::hostmem::Pool::Upload, len)?;
            Made::Own(buffer, data)
        }
        Want::Arena => {
            let (buffer, data) = host.upload_buffer(crate::hostmem::Pool::Upload, ARENA)?;
            crate::host::name(&buffer, || "texture events' upload memory".into());
            Made::Arena(Arena { buffer, data, used: 0 })
        }
    })
}

impl Queue {
    /// `len` bytes of upload memory on [`PLACEMENT`], cut from the arena, or
    /// what must be made first. `made`, memory made for an earlier `Want` of
    /// the same `len`: a buffer of its own is taken; an arena replaces the
    /// current one only if that still lacks room. What is not used any more
    /// (the made arena, or the one it replaced) is handed back, to be let go
    /// after the lock.
    fn cut(&mut self, len: u64, made: Option<Made>) -> Result<(Cut, Option<Made>), Want> {
        if len > OWN_UPLOAD {
            return match made {
                Some(Made::Own(buffer, data)) => Ok(((buffer, 0, data), None)),
                _ => Err(Want::Own(len)),
            };
        }
        let len = len.next_multiple_of(PLACEMENT);
        let spare = if self.arena.as_ref().is_none_or(|a| a.used + len > ARENA) {
            match made {
                Some(Made::Arena(a)) => self.arena.replace(a).map(Made::Arena),
                _ => return Err(Want::Arena),
            }
        } else {
            made
        };
        let a = self.arena.as_mut().ok_or(Want::Arena)?;
        let at = a.used;
        a.used += len;
        // SAFETY: inside the arena's mapping (`ARENA` bytes).
        Ok(((a.buffer.clone(), at, unsafe { a.data.add(at as usize) }), spare))
    }
}

/// Spare arenas kept at most ([`Queue::spares`]): each holds 32 MiB of a
/// heap of upload memory.
const SPARES: usize = 2;
/// How long a cut short of room waits for another thread's arena before it
/// makes one itself (a creation that never ends must not stop the uploads).
const ARENA_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// What a cut short of arena room does ([`upload_then`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Short {
    /// Installs a spare arena.
    Spare,
    /// Waits for the arena another thread is making.
    Wait,
    /// Makes the arena itself (holding a [`MakingClaim`]).
    Make,
}

/// [`Short`] for a queue with `spares` spare arenas, an arena being made
/// or not, after a wait that `waited_out` or not.
fn short(spares: usize, making: bool, waited_out: bool) -> Short {
    if spares > 0 {
        Short::Spare
    } else if making && !waited_out {
        Short::Wait
    } else {
        Short::Make
    }
}

/// Begin refilling at one quarter of an arena. Once there is a spare,
/// top up to the limit regardless of the current cut position.
fn ahead(used: Option<u64>, spares: usize, making: bool) -> bool {
    if making || spares >= SPARES {
        return false;
    }
    used.is_some_and(|used| spares > 0 || used > ARENA / 4)
}

impl Queue {
    fn make_ahead(&mut self) -> bool {
        let go = crate::perf_flags::upload_arena_ahead()
            && ahead(self.arena.as_ref().map(|a| a.used), self.spares.len(), arena_making());
        if go {
            // The reservation is made under the QUEUE lock; the caller
            // turns it into a [`MakingClaim`] that gives it back.
            ARENA_MAKERS.fetch_add(1, Relaxed);
        }
        go
    }

    /// An arena made ([`make_upload`]) kept as a spare; one past
    /// [`SPARES`] is handed back, to be let go after the lock.
    fn keep_spare(&mut self, arena: Arena) -> Option<Arena> {
        if self.spares.len() < SPARES {
            self.spares.push(arena);
            None
        } else {
            Some(arena)
        }
    }
}

/// Arena makers in flight: a reservation is taken under the QUEUE lock
/// ([`Queue::make_ahead`], [`Short::Make`]) and given back by dropping
/// its [`MakingClaim`], panic included. A plain `making` flag on the
/// queue stayed set forever if a maker panicked, and every later cut
/// short of room then waited out [`ARENA_WAIT`] before making its own.
static ARENA_MAKERS: AtomicU32 = AtomicU32::new(0);
/// Arena makings that panicked on the arena thread (warned at powers
/// of two); the thread itself survives them.
static ARENA_PANICS: AtomicU64 = AtomicU64::new(0);

/// One maker reservation, already counted in its counter: dropping it
/// decrements and wakes whoever waits, including while unwinding. It
/// takes no lock, so it is safe to drop with the QUEUE lock held.
struct MakingClaim(&'static AtomicU32);

impl MakingClaim {
    /// A claim for a reservation the caller already counted.
    fn counted(counter: &'static AtomicU32) -> Self {
        Self(counter)
    }
}

impl Drop for MakingClaim {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Relaxed);
        ARENA_MADE.notify_all();
    }
}

fn arena_making() -> bool {
    ARENA_MAKERS.load(Relaxed) > 0
}

/// Woken when an arena being made ([`MakingClaim`]) is there or failed.
static ARENA_MADE: std::sync::Condvar = std::sync::Condvar::new();

/// `len` bytes of upload memory cut under `QUEUE`, and `then` run on the
/// queue with the cut in the same lock section. `may` decides under the
/// lock whether to cut at all (`None` if not).
///
/// `QUEUE` protects the queue only: memory to be made (a new arena, or a
/// buffer of its own over [`OWN_UPLOAD`]) is made with the lock let go
/// ([`make_upload`]), so that the drains are not held up by a creation;
/// then the lock is taken again, `may` decided again, and the cut made
/// with the new memory, which replaces the arena only if it still lacks
/// room (another cut may have made one meanwhile; the spare is let go after
/// the lock).
fn upload_then<R>(len: u64, may: impl Fn(&Queue) -> bool, then: impl FnOnce(&mut Queue, Cut) -> R) -> Option<R> {
    // With `CLANCY_UPLOAD_ARENA_SHARED` off this is the path above as it
    // was: a cut short of room breaks out at once and makes its own
    // memory below. On, it first takes a spare, waits (bounded by
    // [`ARENA_WAIT`]) for the arena another thread is making, or makes
    // the next arena itself and keeps it as a spare for whoever is short
    // next; after each unlock both `may` and the room are decided again.
    // An oversized upload always gets its own buffer, shared or not.
    let shared = crate::perf_flags::upload_arena_shared();
    let mut waiting = None;
    // COM releases can enter the driver. Retire arenas after unlocking.
    let mut gone: Vec<Arena> = Vec::new();
    let mut g = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let want = loop {
        let q = g.get_or_insert_with(Queue::default);
        if !may(q) {
            drop(g);
            drop(gone);
            return None;
        }
        match q.cut(len, None) {
            Ok((cut, _)) => {
                // The claim exists before `then` runs, so a panic in
                // `then` gives the reservation back too.
                let claim = (shared && q.make_ahead())
                    .then(|| MakingClaim::counted(&ARENA_MAKERS));
                let r = then(q, cut);
                drop(g);
                drop(gone);
                if let Some(claim) = claim {
                    make_ahead(claim);
                }
                return Some(r);
            }
            Err(want @ Want::Own(_)) => break want,
            Err(want) if !shared => break want,
            Err(Want::Arena) => match short(
                q.spares.len(),
                arena_making(),
                waiting.get_or_insert_with(std::time::Instant::now).elapsed() >= ARENA_WAIT,
            ) {
                Short::Spare => {
                    let spare = q.spares.pop().expect("a spare arena");
                    gone.extend(q.arena.replace(spare));
                }
                Short::Wait => {
                    g = ARENA_MADE
                        .wait_timeout(g, std::time::Duration::from_millis(100))
                        .unwrap_or_else(|e| e.into_inner())
                        .0;
                }
                Short::Make => {
                    // Every maker owns its own reservation, waited-out
                    // ones included: dropping the claim is the only
                    // way the count comes back down.
                    ARENA_MAKERS.fetch_add(1, Relaxed);
                    drop(g);
                    let claim = MakingClaim::counted(&ARENA_MAKERS);
                    let made = make_upload(Want::Arena);
                    g = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                    let q = g.get_or_insert_with(Queue::default);
                    let Some(Made::Arena(arena)) = made else {
                        drop(g);
                        drop(claim);
                        drop(gone);
                        return None;
                    };
                    gone.extend(q.keep_spare(arena));
                    // Decrements and wakes the waiters, who recheck
                    // under the lock.
                    drop(claim);
                }
            },
        }
    };
    drop(g);
    drop(gone);
    let made = make_upload(want)?;
    let mut g = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let q = g.get_or_insert_with(Queue::default);
    if !may(q) {
        drop(g);
        drop(made);
        return None;
    }
    let (cut, spare) = q.cut(len, Some(made)).ok()?;
    let r = then(q, cut);
    drop(g);
    drop(spare);
    Some(r)
}

/// Makes the next arena on the arena thread (started at the first), kept as
/// a spare ([`Queue::spares`]); the caller's [`MakingClaim`] travels with
/// the request and is dropped here, panic included. Without the thread,
/// nothing is made ahead.
fn make_ahead(claim: MakingClaim) {
    static THREAD: OnceLock<Option<std::sync::mpsc::SyncSender<MakingClaim>>> = OnceLock::new();
    let thread = THREAD.get_or_init(|| {
        let (send, receive) = std::sync::mpsc::sync_channel::<MakingClaim>(1);
        let work = move || {
            crate::host::frame_thread();
            for claim in receive {
                let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    make_upload(Want::Arena)
                }));
                let made = match made {
                    Ok(made) => made,
                    Err(_) => {
                        let n = ARENA_PANICS.fetch_add(1, Relaxed) + 1;
                        if n.is_power_of_two() {
                            tracing::warn!(
                                panics = n,
                                "textures: making an upload arena panicked; the arena thread goes on"
                            );
                        }
                        None
                    }
                };
                let mut g = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
                let q = g.get_or_insert_with(Queue::default);
                let extra = match made {
                    Some(Made::Arena(arena)) => q.keep_spare(arena),
                    _ => None,
                };
                drop(g);
                drop(claim);
                drop(extra);
            }
        };
        match std::thread::Builder::new().name("clancy-upload-arenas".into()).spawn(work) {
            Ok(_) => Some(send),
            Err(e) => {
                tracing::warn!("texture events: no arena thread, arenas are made when one runs out: {e}");
                None
            }
        }
    });
    // A failed send hands the claim back; dropping it gives the
    // reservation back and wakes the waiters.
    match thread.as_ref() {
        Some(send) => {
            if let Err(e) = send.try_send(claim) {
                use std::sync::mpsc::TrySendError::{Disconnected, Full};
                drop(match e {
                    Full(claim) | Disconnected(claim) => claim,
                });
            }
        }
        None => drop(claim),
    }
}

static QUEUE: Mutex<Option<Queue>> = Mutex::new(None);

fn with_queue<R>(f: impl FnOnce(&mut Queue) -> R) -> R {
    let mut g = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Queue::default))
}

/// One event at a time: its registry decision, host texture and upload.
static EVENT: Mutex<()> = Mutex::new(());

thread_local! {
    static READ: std::cell::RefCell<Vec<u8>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Who reads title memory through [`with_runs`] (counted apart where pages
/// are not there): an entry's read by the texture thread, by a drain (one
/// it reached first, over the upload bound, or again after a write of
/// ours), a texture object's host copy at its event or making, the check's
/// hash.
#[derive(Clone, Copy)]
enum Reader {
    Thread,
    Drain,
    Object,
    #[cfg(feature = "diagnostics")]
    Check,
}

/// `f` with `size` bytes from `address` of which only the pieces `runs`
/// (offset, length) are read from title memory (pages not there read as
/// zeros; counted by `reader`); the bytes between them are whatever this
/// thread's buffer held, and nothing may look at them. Also returns,
/// when `want_missing`, the bytes of the runs that were not there (by
/// 64 KiB block, `crate::texture::mapped_bytes`; 0 when not asked, so
/// the counting costs nothing on reads nobody judges).
fn with_runs<R>(address: u64, size: usize, runs: &[(u64, u64)], reader: Reader, want_missing: bool, f: impl FnOnce(&[u8]) -> R) -> (R, u64) {
    READ.with(|read| {
        let mut read = read.borrow_mut();
        if read.len() < size {
            read.resize(size, 0);
        }
        let bytes = &mut read[..size];
        let mut missing = 0;
        for &(at, len) in runs {
            let (at, len) = (at as usize, len as usize);
            let Some(piece) = bytes.get_mut(at..at + len) else { continue };
            let from = address + at as u64;
            if !crate::host::read_title(from as *const u8, piece) {
                add(UNREADABLE + reader as usize, 1);
                if want_missing {
                    missing += (len as u64).saturating_sub(crate::texture::mapped_bytes(from as *const u8, len));
                }
                // The piecewise copy skips what is not there: zeros first,
                // not the bytes of an earlier read of this thread's.
                piece.fill(0);
                crate::host::copy_mapped(piece.as_mut_ptr(), from as *const u8, len, false);
            }
        }
        (f(bytes), missing)
    })
}

/// Diagnostics: the levels an entry shows were not all there at its read
/// (`missing` bytes of them, read as zeros): counted, and followed until a
/// later event at the address or the entry's release ([`NOT_THERE`]), so
/// the report says how long such zeros were shown. Called with the
/// registry's lock held.
#[cfg(feature = "diagnostics")]
fn not_there(r: &Registry, entry: (u64, u64), shape: &Shape, missing: u64, at_drain: bool, frame: u64) {
    if missing == 0 {
        return;
    }
    add(MISSING_READS, 1);
    add(MISSING_BYTES, missing);
    let shown: u64 = shape.runs.iter().map(|r| r.1).sum();
    let seen = format!(
        "{missing:#x} of the {shown:#x} bytes of its shown levels not there at its {} read",
        if at_drain { "drain's" } else { "event's" },
    );
    static SAID: AtomicU64 = AtomicU64::new(0);
    if SAID.fetch_add(1, Relaxed) < 16 {
        tracing::warn!(
            entry = %described(r, entry.0, frame),
            seen = %seen,
            "texture events: the levels an entry shows were not all there at its read (zeros shown until a later \
             event at its address or its release; followed)"
        );
    }
    follow(NOT_THERE, entry, None, frame, seen);
}

/// The first title level of `shape` from which every level's
/// bytes at `address` are there now (by 64 KiB block,
/// `crate::texture::mapped_bytes`), the levels from `l` on being the pieces
/// [`runs`] gives for `l` (the smaller levels first in each slice). Where
/// the layout's slices are not the title's (3D, thick), all or nothing.
/// `crate::texlevels::NONE_THERE`: not even the smallest level.
fn complete_from(address: u64, shape: &Shape) -> u32 {
    let there = |pieces: &[(u64, u64)]| {
        pieces.iter().all(|&(at, len)| crate::texture::mapped_bytes((address + at) as *const u8, len as usize) >= len)
    };
    (shape.held..shape.layout.desc.mips.max(shape.held + 1))
        .find(|&level| match runs(&shape.layout, level) {
            Some(pieces) => there(&pieces),
            None => level == shape.held && there(&shape.runs),
        })
        .unwrap_or(NONE_THERE)
}

/// A texture's first level with all bytes there at its last read: no read
/// of it went into a copy yet (the same values `crate::texlevels` names).
pub(crate) const NEVER_READ: u32 = u32::MAX;
/// Its last read found not even the smallest level's bytes all there.
pub(crate) const NONE_THERE: u32 = u32::MAX - 1;

/// The first title level a view of an entry shows: `held`, or with
/// `CLANCY_FILLED_LEVELS` (ported from the vodka launcher, where it is on
/// by default — here off until Diego's visual A/B) the first level whose
/// bytes were there at its last read (`present`) where that is a later
/// level below `end`: a texture whose finer levels were not there (zeros,
/// black) shows from the first level with bytes instead. Its slots are
/// made again when that level changes ([`filled_read`]) and its memory is
/// looked at again every [`WATCH_FRAMES`] frames until all levels are
/// there, read again once more of them are ([`filled_watch`]).
fn shown_from(held: u32, present: u32, end: u32) -> u32 {
    if crate::perf_flags::filled_levels() { shown_from_levels(held, present, end) } else { held }
}

fn shown_from_levels(held: u32, present: u32, end: u32) -> u32 {
    if present > held && present < end { present } else { held }
}

/// Frames between looks at the memory of textures that lack levels.
const WATCH_FRAMES: u64 = 8;
/// Textures looked at in one pass, at most.
const WATCH_MOST: usize = 256;

/// The starts of the entries whose last read lacked levels ([`filled_watch`]).
static LACKING: Mutex<BTreeSet<u64>> = Mutex::new(BTreeSet::new());
/// Watched starts at most: a long session must not pile dead entries up
/// without bound. Past it, new ones are not watched (counted, warned at
/// powers of two) until the watched ones finish.
const LACKING_MOST: usize = 4096;
/// Where the next [`filled_watch`] pass starts in [`LACKING`]: a pass
/// takes a batch from here and wraps, so entries that never complete
/// cannot starve the ones behind them.
static WATCH_CURSOR: AtomicU64 = AtomicU64::new(0);
/// Starts not watched because [`LACKING`] was full.
static LACKING_DROPPED: AtomicU64 = AtomicU64::new(0);

/// A batch of at most `most` watched starts from `cursor`, wrapping
/// round the set, and the cursor for the next pass.
fn watch_batch(set: &BTreeSet<u64>, cursor: u64, most: usize) -> (Vec<u64>, u64) {
    let batch: Vec<u64> = set.range(cursor..).chain(set.range(..cursor)).copied().take(most).collect();
    let next = batch.last().map_or(cursor, |last| last.wrapping_add(1));
    (batch, next)
}

/// What a [`filled_watch`] pass does with one watched entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Watch {
    /// Stop watching it: all levels are there, it was never read (the
    /// entry at the address is another texture now), or a copy is
    /// already queued whose read watches it again if it still lacks.
    Done,
    /// Keep watching: no more of its memory has come yet. The rotating
    /// batch keeps it from starving the entries behind it.
    Keep,
    /// More levels are there now: read it again.
    Reread,
}

fn watch_action(present: u32, held: u32, queued: u32, complete: Option<u32>) -> Watch {
    if present == held || present == NEVER_READ || queued > 0 {
        Watch::Done
    } else if complete.is_some_and(|c| c >= present) {
        Watch::Keep
    } else {
        Watch::Reread
    }
}
/// Since the start: reads that lacked levels, slots made again for a change
/// of the first level with bytes, reads again for levels come since.
static FILLED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn lacking() -> std::sync::MutexGuard<'static, BTreeSet<u64>> {
    LACKING.lock().unwrap_or_else(|e| e.into_inner())
}

/// After `late`'s read ([`read_late`]), whose texture noted `before` as its
/// first level with bytes at the read before and `now` at this one (both
/// from [`Hosted::read_for_copy`]'s swap, never reread): one that lacks
/// levels is watched, and if the level its views start at changed, the
/// slots showing it are made again at the drain that sends this copy.
fn filled_read(late: &Late, before: u32, now: u32) {
    let (held, end) = (late.shape.held, late.shape.base + late.shape.levels);
    if now != held {
        let mut l = lacking();
        if l.len() < LACKING_MOST || l.contains(&late.address) {
            l.insert(late.address);
        } else {
            let n = LACKING_DROPPED.fetch_add(1, Relaxed) + 1;
            if n.is_power_of_two() {
                tracing::warn!(
                    dropped = n,
                    "textures: filled watch full, entries not watched (CLANCY_FILLED_LEVELS)"
                );
            }
        }
        drop(l);
        let n = FILLED[0].fetch_add(1, Relaxed) + 1;
        if n.is_power_of_two() {
            tracing::info!(
                reads = n,
                remade = FILLED[1].load(Relaxed),
                read_again = FILLED[2].load(Relaxed),
                address = format_args!("{:#x}", late.address),
                held,
                first_with_bytes = now,
                "textures: a read found levels without bytes; its views start at the first level with bytes (CLANCY_FILLED_LEVELS; said at powers of two)"
            );
        }
    }
    if shown_from_levels(held, before, end) == shown_from_levels(held, now, end) {
        return;
    }
    let slots = slots_showing(late.address);
    crate::descriptor::stage::left(late.address, late.address + 1);
    FILLED[1].fetch_add(slots.len() as u64, Relaxed);
    with_queue(|q| q.remakes.extend(slots.into_iter().map(|slot| (slot, late.address))));
}

/// Every [`WATCH_FRAMES`] frames (at a drain): the entries whose last read
/// lacked levels are looked at again, and one with more levels there now
/// is read again, as an event of the same view would ([`placed`]).
fn filled_watch() {
    static LAST: AtomicU64 = AtomicU64::new(0);
    let frame = crate::frame::current();
    let last = LAST.load(Relaxed);
    if frame < last + WATCH_FRAMES || LAST.compare_exchange(last, frame, Relaxed, Relaxed).is_err() {
        return;
    }
    let (addresses, next) = watch_batch(&lacking(), WATCH_CURSOR.load(Relaxed), WATCH_MOST);
    WATCH_CURSOR.store(next, Relaxed);
    let mut done = Vec::new();
    for address in addresses {
        let Some((shape, hosted)) = with_registry(|r| r.entries.get(&address).map(|e| (e.shape.clone(), e.hosted.clone())))
        else {
            done.push(address);
            continue;
        };
        let present = hosted.present.load(Relaxed);
        let queued = hosted.queued.load(Relaxed);
        let complete = (present != NEVER_READ && queued == 0).then(|| complete_from(address, &shape));
        match watch_action(present, shape.held, queued, complete) {
            Watch::Done => {
                done.push(address);
                continue;
            }
            Watch::Keep => continue,
            Watch::Reread => {}
        }
        let _one = EVENT.lock().unwrap_or_else(|e| e.into_inner());
        with_registry(|r| {
            if !r.entries.get(&address).is_some_and(|e| Arc::ptr_eq(&e.hosted, &hosted)) {
                return;
            }
            FILLED[2].fetch_add(1, Relaxed);
            hosted.queued.fetch_add(1, Relaxed);
            let late = Late::new(hosted.clone(), shape.clone(), address);
            with_queue(|q| q.uploads.push(Pending::new(late.clone(), frame)));
            send_late(&late);
        });
    }
    if !done.is_empty() {
        let mut l = lacking();
        for address in done {
            l.remove(&address);
        }
    }
}

/// Diagnostics, `crate::draw` `readable`: a stage binds `view` (a placed
/// view of the registry's): its levels against those its host texture has
/// bytes of (`crate::texlevels`).
#[cfg(feature = "diagnostics")]
fn drawn(view: &View, e: &Entry) {
    let View::Placed(_, _, desc) = view else { return };
    let mips = e.shape.layout.desc.mips;
    let first = crate::resource::first_mip(desc);
    let end = if desc[5] == u32::MAX { mips } else { first.saturating_add(desc[5]).min(mips) };
    let held = e.shape.held;
    let shown = first.max(held);
    let present = e.hosted.present.load(Relaxed);
    let kind = if present == crate::texlevels::NEVER_READ {
        if e.hosted.ready() { crate::texlevels::NEVER } else { crate::texlevels::NOT_DRAINED }
    } else if present > shown {
        crate::texlevels::MISSING
    } else if e.hosted.ready() {
        crate::texlevels::FULL
    } else {
        crate::texlevels::NOT_DRAINED
    };
    let tex = || {
        let (width, height, slices, levels, format) = crate::resource::ResourceDesc::brief_of(&e.key);
        crate::texlevels::Tex {
            address: address(desc),
            bytes: e.shape.len,
            width,
            height,
            slices,
            mips: levels,
            format,
            registry: true,
        }
    };
    crate::texlevels::bound(kind, first < held, tex, (first, end), held, present);
}

/// Diagnostics, `crate::draw` `readable`: a stage binds a view of the
/// texture object `resource`: of a host copy the title's events feed,
/// whether pages were not there at its last fill (`crate::texlevels`). A
/// use of one no statement fed is counted by `crate::texture::used`.
#[cfg(feature = "diagnostics")]
pub(crate) fn drawn_object(resource: crate::object::This) {
    if resource.is_null() || !crate::resource::evented(resource) {
        return;
    }
    let Some((memory, desc)) = crate::resource::texture_memory(resource) else { return };
    let missing = with_objects(|o| o.seen.get(&(resource as usize)).map_or(0, |s| s.missing));
    let kind = match crate::resource::host_copy_fed(resource) {
        Some(true) if missing > 0 => crate::texlevels::OBJ_MISSING,
        Some(true) => crate::texlevels::OBJ_FED,
        _ => return,
    };
    let (width, height, slices, mips, format) = desc.brief();
    let tex = || crate::texlevels::Tex {
        address: memory as u64,
        bytes: crate::resource::texture_layout(&desc).and_then(|t| t.planes.first().map(|p| p.layout.size)).unwrap_or(0),
        width,
        height,
        slices,
        mips,
        format,
        registry: false,
    };
    crate::texlevels::bound(kind, false, tex, (0, mips), 0, 0);
}

/// Device method 0x230 wrote `view` (a texture view the registry takes,
/// [`takes`]): the levels it shows go up, into the host texture made for
/// them or into the entry's own. Called before the record is written, so a
/// copy of the record finds the entry.
pub(crate) fn placed(view: &View) {
    let View::Placed(false, resource, desc) = view else { return };
    // (Thousands a second while the title streams: the profile's long
    // frames are runs of these.)
    let _zone = clancy_tracy::zone!("texture events: a view placed");
    let _one = EVENT.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(feature = "diagnostics")]
    let began = std::time::Instant::now();
    let address = address(desc);
    // A mip slot's texture object before its first levels: no memory
    // (`tex_mip_slot_texture_create_unplaced` 0x14501F1A0 views GPU
    // address 0, with 15 levels and 4095 slices, unclamped). The title
    // reads it only after the swap-in gave it a handle and wrote the view
    // again; until then its slot is null.
    if address == 0 {
        add(NO_MEMORY, 1);
        return;
    }
    // (A handle's views are `crate::mips::view`'s.)
    if crate::mips::is_handle(address) {
        return;
    }
    // A loaded texture of a resource's chunks is at a handle: a view in a
    // resource's chunk is counted (`crate::mips::arena_texture`, must be 0),
    // and served as before.
    if crate::pager::in_arena(address as usize, 1) {
        crate::mips::arena_texture(address, true, resource);
    }
    let key = crate::resource::placed_desc_key(resource);
    let first = crate::resource::first_mip(desc);
    let serial = SERIAL.fetch_add(1, Relaxed);
    let Some(shape) = shape(&key, first, false) else {
        add(NO_LAYOUT, 1);
        with_registry(|r| r.unplace(address));
        told(address);
        return;
    };
    let (kind, refill, others) = with_registry(|r| {
        let found = match r.entries.get(&address) {
            Some(e) if e.key == key && e.first == first => (AGAIN, Some(e.hosted.clone())),
            Some(e) if e.key == key => (LEVELS, None),
            Some(_) => (OTHER, None),
            None => (NEW, None),
        };
        // Other entries this event's range meets, with their events.
        let others: Vec<(u64, u64)> = r
            .meeting(address, address + shape.len.max(1))
            .into_iter()
            .filter(|&a| a != address)
            .filter_map(|a| r.entries.get(&a).map(|e| (a, e.serial)))
            .collect();
        if !others.is_empty() {
            add(OVERLAPS, 1);
        }
        (found.0, found.1, others)
    });
    add(EVENTS + kind, 1);
    let refilled = refill.is_some();
    let hosted = match refill {
        Some(h) => h,
        // (Described here; made by the first that needs it, [`Hosted`].)
        None => match Hosted::make(&shape, kind) {
            Some(h) => Arc::new(h),
            None => {
                add(REFUSED, 1);
                with_registry(|r| r.unplace(address));
                told(address);
                return;
            }
        },
    };
    if shape.footprints(&hosted.desc).is_none() {
        add(REFUSED, 1);
        with_registry(|r| r.unplace(address));
        told(address);
        return;
    }
    // (Its bytes are read after this call: `Late`.)
    let hash = None;
    let frame = crate::frame::current();
    #[cfg(feature = "diagnostics")]
    let chain = if check_on() { crate::writers::title_chain() } else { Default::default() };
    with_registry(|r| {
        if !refilled {
            hosted.enter();
            let replaced = r.entries.insert(
                address,
                Entry {
                    key,
                    first,
                    serial,
                    kind,
                    shape: shape.clone(),
                    hosted: hosted.clone(),
                    hash,
                    frame,
                    #[cfg(feature = "diagnostics")]
                    chain,
                },
            );
            if let Some(old) = replaced {
                old.hosted.leave();
            }
            told(address);
        } else if let Some(e) = r.entries.get_mut(&address)
            && Arc::ptr_eq(&e.hosted, &hosted)
        {
            (e.hash, e.frame, e.serial, e.kind) = (hash, frame, serial, kind);
            #[cfg(feature = "diagnostics")]
            {
                e.chain = chain;
            }
        }
        // Each overlap is followed until one of the two entries has a later
        // event or leaves; so are shown levels not there at the read.
        #[cfg(feature = "diagnostics")]
        {
            for &other in &others {
                follow(OVERLAP, other, Some((address, serial)), frame, String::new());
            }
        }
        // Under the registry's lock: the queue's order is the registry's.
        hosted.queued.fetch_add(1, Relaxed);
        let late = Late::new(hosted, shape, address);
        with_queue(|q| q.uploads.push(Pending::new(late.clone(), frame)));
        let _zone = clancy_tracy::zone!("texture events: the placement handed to the reader");
        send_late(&late);
    });
    #[cfg(not(feature = "diagnostics"))]
    let _ = others;
    #[cfg(feature = "diagnostics")]
    add(EVENT_US, began.elapsed().as_micros() as u64);
}

/// The record of an event, of key `key` (as `crate::descriptor::host`
/// `HostHeap::mirror` reads it), is about to be written at `handle`: the
/// title's own slot of the texture ([`hold`]). Noted with the record
/// written under the lock every making holds over its read of the record
/// and its judgement (`crate::descriptor` `event_record`), so a making
/// that reads the record finds it noted, and one that reads the record
/// before finds the note before.
pub(crate) fn slot_writing(handle: u64, key: u64) {
    with_registry(|r| r.written.insert(handle, key));
}

/// The record of an event was written at `handle` ([`slot_writing`]): its
/// slot is made at the next drain, after the event's copy.
pub(crate) fn slot_written(handle: u64, view: &View) {
    // The texture this slot depends on, for the drain's per-texture
    // release (STR-01); a view with no placed address is unknown (0)
    // and held fail-closed, as every slot was before.
    let dep = match view {
        View::Placed(_, _, desc) => address(desc),
        _ => 0,
    };
    with_queue(|q| q.mirrors.push((handle, dep)));
}

/// A placed texture view the registry leaves at its 0x230 call, because a
/// texture object lies at its address (counted).
pub(crate) fn left(view: &View) {
    if let View::Placed(false, resource, desc) = view
        && resource[0] != BUFFER
    {
        match crate::resource::object_at(address(desc)) {
            Some(crate::resource::ObjectAt::HostWritten) => add(LEFT_HOST_WRITTEN, 1),
            Some(crate::resource::ObjectAt::Created) => add(LEFT_CREATED, 1),
            None => {}
        }
    }
}

/// The entry at `address` is another's, or none, from now on: a staged view
/// of it (`crate::descriptor::stage`) is made again at its next use.
fn told(address: u64) {
    crate::descriptor::stage::changed(address, address + 1);
}

/// Why [`lookup`] found no host texture for a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Miss {
    /// No entry at the view's address.
    NoEntry,
    /// An entry of another description (or a view that is not of a
    /// texture's levels).
    Other,
    /// The view names address 0: a mip slot's texture before it has memory
    /// ([`placed`]).
    NoMemory,
    /// The view is of a mip handle with no texture yet: its creation view,
    /// written before its reads (`crate::mips`).
    Creation,
}

/// Diagnostics, since the last line: copies drained by the frames from
/// their event (0, 1, 2, 3-4, 5-8, more), of an entry's first copy and of
/// a later one; the most frames; stage binds' picks of a registry texture
/// with a copy queued and not drained (its first, a later one), and picks
/// in all.
#[cfg(feature = "diagnostics")]
static WAITS: [[AtomicU64; 6]; 2] = [const { [const { AtomicU64::new(0) }; 6] }; 2];
#[cfg(feature = "diagnostics")]
static WAIT_MOST: AtomicU64 = AtomicU64::new(0);
#[cfg(feature = "diagnostics")]
static PICKS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// Diagnostics: a copy drained `frames` after its event; `later`: the
/// entry had had a drain before (a refill).
#[cfg(feature = "diagnostics")]
fn waited(frames: u64, later: bool) {
    let bucket = match frames {
        0..=2 => frames as usize,
        3..=4 => 3,
        5..=8 => 4,
        _ => 5,
    };
    WAITS[usize::from(later)][bucket].fetch_add(1, Relaxed);
    WAIT_MOST.fetch_max(frames, Relaxed);
}

/// Diagnostics: a stage bind reads `view` (`crate::draw` `readable`): if
/// it is a registry texture with a copy queued and not drained, counted
/// (the copy goes ahead of the submission the bind's list is in, so the
/// draw reads it; what the count shows is how often a draw is recorded
/// between an event and its drain).
#[cfg(feature = "diagnostics")]
pub(crate) fn picked(view: &View) {
    let View::Placed(false, resource, desc) = view else { return };
    if resource[0] == BUFFER {
        return;
    }
    let key = crate::resource::placed_desc_key(resource);
    let Some((ready, queued)) = with_registry(|r| {
        r.entries.get(&address(desc)).filter(|e| e.key == key).map(|e| {
            drawn(view, e);
            (e.hosted.ready(), e.hosted.queued.load(Relaxed))
        })
    }) else {
        return;
    };
    PICKS[2].fetch_add(1, Relaxed);
    if queued > 0 {
        PICKS[usize::from(ready)].fetch_add(1, Relaxed);
    }
}

#[cfg(feature = "diagnostics")]
fn waits_report(frames: f64) {
    let w = WAITS.each_ref().map(|k| k.each_ref().map(|n| n.swap(0, Relaxed) as f64 / frames));
    let most = WAIT_MOST.swap(0, Relaxed);
    let picks = PICKS.each_ref().map(|n| n.swap(0, Relaxed) as f64 / frames);
    let row = |k: &[f64; 6]| format!("{:.1}/{:.1}/{:.1}/{:.1}/{:.1}/{:.1}", k[0], k[1], k[2], k[3], k[4], k[5]);
    tracing::debug!(
        "  texture events' copies per frame by frames from the event to the drain (0/1/2/3-4/5-8/more): an entry's \
         first {}, a later one {}; the most {most} frames; stage binds' picks of a registry texture {:.1}, of them \
         with a copy queued and not drained: its first {:.1}, a later one {:.1}",
        row(&w[0]),
        row(&w[1]),
        picks[2],
        picks[0],
        picks[1],
    );
}

/// Diagnostics: whether the registry's entry for `view` (at its address,
/// of its description) has had its first copy drained; `None`: no such
/// entry. Counts nothing, unlike [`lookup`].
#[cfg(feature = "diagnostics")]
pub(crate) fn peek_ready(view: &View) -> Option<bool> {
    let View::Placed(false, resource, desc) = view else { return None };
    let key = crate::resource::placed_desc_key(resource);
    with_registry(|r| r.entries.get(&address(desc)).filter(|e| e.key == key).map(|e| e.hosted.ready()))
}

/// The host texture and view description for a record of the registry's
/// (`View::Placed`): the entry's at the view's address if it has the
/// view's description, with the view's levels moved to the host texture's
/// and clamped to the levels it holds. Else why not (counted): no entry, one
/// of another description, no memory (address 0, not counted here), a mip
/// handle with no texture yet.
pub(crate) fn lookup(view: &View) -> Result<(Arc<Hosted>, [u32; 10]), Miss> {
    with_registry(|r| find(r, view)).take()
}

/// What the registry has for a record ([`find`]): the texture and the view
/// words, or why none; counted when a slot or a view is made from it
/// ([`Found::take`]), not when it is only judged ([`hold`]).
pub(crate) struct Found {
    texture: Result<(Arc<Hosted>, [u32; 10]), Miss>,
    /// The count a miss adds to.
    miss: Option<usize>,
    /// The view's first level is not the entry's.
    clamped: bool,
}

impl Found {
    fn none(miss: Miss, count: Option<usize>) -> Found {
        Found { texture: Err(miss), miss: count, clamped: false }
    }

    /// The texture and the view words, counted.
    pub(crate) fn take(self) -> Result<(Arc<Hosted>, [u32; 10]), Miss> {
        if self.clamped {
            add(CLAMPED, 1);
        }
        if let Some(count) = self.miss {
            add(count, 1);
        }
        self.texture
    }
}

/// [`lookup`], in the registry as it stands under its lock.
fn find(r: &Registry, view: &View) -> Found {
    let View::Placed(false, resource, desc) = view else { return Found::none(Miss::Other, None) };
    let address = address(desc);
    if address == 0 {
        return Found::none(Miss::NoMemory, None);
    }
    let key = crate::resource::placed_desc_key(resource);
    let e = match r.entries.get(&address) {
        Some(e) if e.key == key => e,
        Some(_) => return Found::none(Miss::Other, Some(NO_TEXTURE_OTHER)),
        None if crate::mips::is_handle(address) => return Found::none(Miss::Creation, Some(CREATION_NULL)),
        None => return Found::none(Miss::NoEntry, Some(NO_TEXTURE_NONE)),
    };
    let clamped = e.first != crate::resource::first_mip(desc);
    let Ok(mut words) = <[u32; 10]>::try_from(&desc[..10]) else {
        return Found { texture: Err(Miss::Other), miss: None, clamped };
    };
    let held = shown_from(e.shape.held, e.hosted.present.load(Relaxed), e.shape.base + e.shape.levels);
    if held > 0 && !from_level(&mut words, e.shape.base, held, e.shape.levels) && e.shape.held > 0 {
        return Found { texture: Err(Miss::Other), miss: Some(NO_TEXTURE_OTHER), clamped };
    }
    Found { texture: Ok((e.hosted.clone(), words)), miss: None, clamped }
}

/// Moves a texture view's levels (description words) to a host texture
/// whose level 0 is the title's level `base`, which has `levels` levels and
/// was filled from title level `held` on: the most detailed level and the
/// level count, clamped to the levels filled, and the minimum level clamp.
/// False for a view that is not of a texture.
fn from_level(w: &mut [u32; 10], base: u32, held: u32, levels: u32) -> bool {
    // Where the minimum level clamp is, by view dimension (1D, 1D array,
    // 2D, 2D array, 3D, cube, cube array); the most detailed level and the
    // level count are words 4 and 5 in all of them.
    let clamp_at = match w[1] {
        2 | 8 | 9 => 6,
        3 | 10 => 8,
        4 => 7,
        5 => 9,
        _ => return false,
    };
    let levels = levels.max(1);
    let (first, count) = (w[4], w[5]);
    let host_first = first.max(held).saturating_sub(base).min(levels - 1);
    w[5] = if count == u32::MAX {
        u32::MAX
    } else {
        first.saturating_add(count).saturating_sub(base).saturating_sub(host_first).clamp(1, levels - host_first)
    };
    w[4] = host_first;
    let clamp = f32::from_bits(w[clamp_at]);
    w[clamp_at] = (clamp - base as f32).max(0.0).to_bits();
    true
}

/// The title slot at `handle`, noted by [`hold`] as showing the texture it
/// judged, was not made of it (the host had no memory for it, or the view
/// does not fit it): it reads null and shows no texture of the registry.
pub(crate) fn unshown(handle: u64) {
    with_registry(|r| r.forget_slot(handle));
}

/// The title slot at `handle` shows no texture of the registry any more.
pub(crate) fn not_shown(handle: u64) {
    with_registry(|r| r.forget_slot(handle));
    not_held(handle);
}

/// The record at `handle` names a view that is not the registry's, or none:
/// a hold of the slot for a registry texture is over.
pub(crate) fn not_held(handle: u64) {
    if HOLDING.load(Relaxed) > 0
        && let Some(h) = held().remove(&handle)
    {
        HOLDING.fetch_sub(1, Relaxed);
        h.given_up(GAVE_UP_OTHER_VIEW);
    }
}

/// The view a title slot's host slot was made from, when it shows a
/// texture of the registry: the view's address, its resource description
/// key and its view description words.
struct Shown {
    address: u64,
    key: [u32; 14],
    view: [u32; 10],
}

/// What a slot showed when its host slot is to be made from a record of the
/// registry ([`hold`]): the texture it is to show (a refill, or a copy of a
/// record of the same entry); nothing of the registry (never made, made
/// null, a creation view's null, a view that is not the registry's); a
/// texture of the registry, but the record is not the slot's own (copied
/// into it) and does not name the mip handle the slot shows; another texture (another dimension, format, slices or
/// description); the same texture at the same address (at other levels: an
/// in-place swap or drop; at the same levels: dropped and loaded again, or
/// released and placed again, since the slot was made), at another address
/// (a fresh range).
const SHOWED_SAME: usize = 0;
const SHOWED_NOTHING: usize = 1;
const SHOWED_COPIED: usize = 2;
const SHOWED_OTHER: usize = 3;
const SHOWED_IN_PLACE: usize = 4;
const SHOWED_MOVED: usize = 5;
#[cfg(feature = "diagnostics")]
const SHOWED: usize = 6;

/// Why a hold ended without its flip: the slot shows nothing of the
/// registry now (made null since; made from its record at once); its record is copied or of
/// another texture now; its record names a view that is not the registry's,
/// or none; the texture it waited for left the registry; its record names
/// again the view the slot shows (written back); the drain's making of a due
/// slot found it still held (no shader-visible heap at the handle: none of
/// the others, so 0).
const GAVE_UP_NOTHING: usize = 0;
const GAVE_UP_OTHER: usize = 1;
const GAVE_UP_OTHER_VIEW: usize = 2;
const GAVE_UP_NO_TEXTURE: usize = 3;
const GAVE_UP_REVERTED: usize = 4;
const GAVE_UP_NOT_MADE: usize = 5;

/// A title slot whose host slot keeps showing the texture it showed
/// ([`hold`]).
struct Held {
    /// The record it is held from (the key `crate::descriptor::host`'s
    /// `made` has for it) and the texture that record shows.
    key: u64,
    /// V3.6 (Neon P0): the mip handle / texture address the held slot
    /// waits to show. Without it, [`visible_handles`] /
    /// [`expected_handles`] could not see a brand-new texture parked
    /// in HELD (its slot was never noted in `by_address`), so drain
    /// priority classified it invisible and refills of already-shown
    /// textures jumped ahead of first copies on screen.
    address: u64,
    hosted: Arc<Hosted>,
    /// Submissions started and the frame when the hold began.
    started: u64,
    frame: u64,
    /// The drain is making it now ([`due`]).
    due: bool,
    /// It showed nothing when the hold began: its making once the copy
    /// runs first is its flip, as the others' is.
    nothing: bool,
}

impl Held {
    /// Counted as a flip.
    fn flipped(&self) {
        add(FLIPS, 1);
        if crate::perf_flags::tex_age() {
            let frames = crate::frame::current().saturating_sub(self.frame);
            FLIP_AGE[age_bucket(frames)].fetch_add(1, Relaxed);
            FLIP_SUM[0].fetch_add(1, Relaxed);
            FLIP_SUM[1].fetch_add(frames, Relaxed);
            let sent_frame = self.hosted.sent_frame.load(Relaxed);
            if sent_frame > 0 {
                FLIP_SENT_SUM[0].fetch_add(1, Relaxed);
                FLIP_SENT_SUM[1]
                    .fetch_add(crate::frame::current().saturating_sub(sent_frame), Relaxed);
            }
        }
        #[cfg(feature = "diagnostics")]
        {
            let subs = crate::host::started().saturating_sub(self.started);
            let frames = crate::frame::current().saturating_sub(self.frame);
            add(HELD_SUBMISSIONS, subs);
            add(HELD_FRAMES, frames);
            HELD_MOST[0].fetch_max(subs, Relaxed);
            HELD_MOST[1].fetch_max(frames, Relaxed);
        }
    }

    fn given_up(&self, why: usize) {
        add(GIVEN_UP + why, 1);
        if crate::perf_flags::tex_age() {
            let why = held_why(
                self.hosted.left.load(Relaxed),
                self.hosted.sent.load(Relaxed),
                crate::host::finished(),
            );
            HELD_GIVEN_UP_WHY[why as usize].fetch_add(1, Relaxed);
        }
    }
}

static HELD: Mutex<BTreeMap<u64, Held>> = Mutex::new(BTreeMap::new());
/// How many [`HELD`] has: with none, a making does not take its lock.
static HOLDING: AtomicU64 = AtomicU64::new(0);
/// Diagnostics, since the last line: the most submissions and frames a
/// slot was held for.
#[cfg(feature = "diagnostics")]
static HELD_MOST: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn held() -> std::sync::MutexGuard<'static, BTreeMap<u64, Held>> {
    HELD.lock().unwrap_or_else(|e| e.into_inner())
}

/// What [`hold`] decided for a making of a registry record.
pub(crate) enum Hold {
    /// The slot keeps showing what it shows.
    Keep,
    /// The slot is made from the record now, of what the registry had for
    /// it when that was decided ([`Found`]); with a texture of the registry
    /// to show, counted once it is made ([`slot_made`]).
    Make(Option<Making>, Found),
}

/// A making [`hold`] let through: what the slot showed (`SHOWED_SAME` and
/// the others), and whether a list that may run before the new texture's
/// copy was unfinished then (`early`; `Some(true)`: the copy was not sent
/// and nothing was running on the card, so no list could read the slot
/// before it).
#[derive(Clone, Copy)]
pub(crate) struct Making {
    class: usize,
    early: Option<bool>,
    /// Diagnostics (`crate::texlevels::exposed`): the slot's handle; the
    /// first submission whose lists the new texture's copy goes ahead of;
    /// for "another texture", whether the slot's old view is the new one
    /// but for its address, and its old texture still in the registry; for
    /// "nothing", what the slot was made from before; the new view's
    /// address, first level and description, and the address the slot
    /// showed.
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    diag: MakingSeen,
}

#[cfg(not(feature = "diagnostics"))]
type MakingSeen = ();
#[cfg(feature = "diagnostics")]
#[derive(Clone, Copy)]
struct MakingSeen {
    handle: u64,
    before_sub: u64,
    moved: Option<bool>,
    before: u8,
    address: u64,
    first: u32,
    key: [u32; 14],
    old_address: Option<u64>,
}

/// Whether a write that shows `new` in a slot now comes before every list
/// that can read the slot is ordered after its copy: `None` if not; else
/// whether nothing runs on the card (the copy not sent yet, every
/// submission started has finished).
fn exposure(new: &Hosted) -> Option<bool> {
    (!new.copied_before_any_reader()).then(|| crate::host::finished() >= crate::host::started())
}

/// Counts a write that came while a list could run before the copy (a
/// making or a hold begun), apart when nothing ran.
fn exposed(class: usize, early: Option<bool>) {
    match early {
        Some(false) => add(EXPOSED + class, 1),
        Some(true) => add(IDLE + class, 1),
        None => {}
    }
}

/// A making [`hold`] let through made the slot from a texture of the
/// registry (`crate::descriptor::host` `HostHeap::mirror`): counted, once.
pub(crate) fn slot_made(m: Making) {
    add(SLOT_MADE + m.class, 1);
    exposed(m.class, m.early);
    #[cfg(feature = "diagnostics")]
    if m.early == Some(false) && m.class != SHOWED_SAME {
        let d = m.diag;
        let in_flight = crate::texlevels::in_flight(d.handle, d.before_sub);
        let name = || {
            let (width, height, slices, mips, format) = crate::resource::ResourceDesc::brief_of(&d.key);
            format!(
                "{:#x} first level {} of {width}x{height}x{slices} format {format} levels {mips}; the slot showed {}",
                d.address,
                d.first,
                d.old_address.map_or("nothing of the registry".to_owned(), |a| format!("a texture at {a:#x}")),
            )
        };
        crate::texlevels::exposed(m.class, false, d.moved, d.before, in_flight, name);
    }
}

/// Diagnostics: the first submission whose lists `new`'s copy goes ahead
/// of: its drain's, or the next one if it has not been drained.
#[cfg(feature = "diagnostics")]
fn copy_before(new: &Hosted) -> u64 {
    match new.sent.load(Relaxed) {
        0 => crate::host::started() + 1,
        sent => sent,
    }
}

/// Whether a slot's view `old` (its resource description key and view
/// words) is `new` but for its address: the same description and view
/// (dimension, format, slices, first level). A fresh range's swap-in names
/// the texture so: a fresh -> fresh load's swap-in view the previous level
/// count over the new range, a fresh -> in-place load's at the new base, a
/// drop to fresh's the submit view's levels over the new range; the old
/// memory stays mapped until the release view two frames on.
/// At the same address it is the view the slot shows, written again
/// for a host texture made since: a drop and a load back to the levels
/// shown, both before the slot was made from the drop's record (the title
/// swaps one texture twice in a frame), or before the drop's
/// hold ended.
fn same_but_place(old_key: &[u32; 14], old: &[u32; 10], new_key: &[u32; 14], new: &[u32; 16]) -> bool {
    // The dimensions [`same_texture`] takes: 2D, 2D array, 3D, cube, cube
    // array.
    old_key == new_key
        && old[0] == new[0]
        && old[1] == new[1]
        && matches!(new[1], 4 | 5 | 8 | 9 | 10)
        && (!matches!(new[1], 5 | 10) || (old[6], old[7]) == (new[6], new[7]))
        && crate::resource::first_mip(old) == crate::resource::first_mip(new)
}

/// Whether the host slot of the title slot at `handle`, about to be made
/// from the record `key` naming `view` (a record of the registry's,
/// [`takes`]), keeps showing what it shows instead (`crate::descriptor::
/// host` `HostHeap::mirror`, every path that makes a slot: the drain's,
/// a bind's (`for_draw`), a copy's).
///
/// The host writes a slot from the CPU, and the root signatures declare
/// their tables' descriptors volatile: a list reads the slot when it runs.
/// A list of a submission sent before the copy into the new texture can run
/// after the write and before the copy: it would read the new texture
/// unfilled and in the copy state. Such a write waits while the slot shows
/// the same texture at other levels, or at the same levels at another
/// address or in a host texture made since (the title's own slot rewritten
/// by a mip swap-in or drop, a fresh range's swap-in, a drop and a load
/// back, [`same_but_place`]), which every list can read:
/// the slot is held on it
/// until the new texture's copy is on the queue and every submission sent
/// before it has finished ([`Hosted`]'s `sent`); then the drain makes it
/// ([`due`]). A slot that showed nothing is held as it is in the same way:
/// the title's lists sent before the write do not bind it, but a program
/// that picks its textures by index reads whatever slot its data names, and
/// no list's binds show which. The new texture is a piece of a heap that
/// stays (`crate::texheap`) and holds what the texture before it held, so
/// read before its copy it shows that texture's texels: seen by the user as
/// textures flashing garbage where they load in, in a driven run with
/// nothing kept and the heaps not growing (`crate::cardmem`), 1.8 such
/// makings a frame, and not with them held. A slot that showed another
/// texture, or a record copied into it, is made at once, as the console's
/// write is: a slot of another texture is the title's to reuse once no list
/// reads it, and every list sent after the write is ordered after the copy.
///
/// A record at the mip handle the slot shows (`crate::mips`) is not such a
/// write, whoever wrote it: a handle names one texture, so the slot shows
/// that texture at another residency, and it is held as the title's own
/// slot is. The layer makes every slot showing a handle again when the
/// handle's texture is exchanged (`Host::mips_send`), the copied entries of
/// the title's tables among them (`crate::descriptor` `copy_simple`), from
/// records the title did not write then: lists sent before read those slots,
/// and made at once they read the new texture before the copy of the levels
/// it keeps.
///
/// What a slot shows includes a texture whose memory the title released
/// since ([`linger`]): the console's slot names that memory until this
/// write. A record with no texture yet (a creation view's) leaves such a
/// slot as it is. A slot the title freed since shows nothing
/// ([`slot_freed`]): the record written there next is another view's, and
/// is made as from nothing. (Until the title's pool has the slot back its
/// host slot keeps what it showed at the free: [`freed_held`], asked before
/// this.)
///
/// The slot is made of the texture judged here ([`Hold::Make`]'s
/// [`Found`]), read under the same lock: a mip handle's texture is
/// exchanged by a storage worker (`crate::mips` `complete`) or made the
/// entry by a drain ([`handle_sent`]), and a second reading after the
/// decision could find the next one with no hold. A mip handle's texture
/// that no drain has sent waits behind its entry and is not found here
/// ([`handle_shows`]).
///
/// A slot made is noted under that texture in the same step (by handle and
/// by address, [`Registry`]'s `by_handle`), or as showing nothing of the
/// registry when there is none. So a change of the registry comes either
/// before the judgement, which sees it, or after the note, and finds the
/// slot: an exchange of a mip handle's texture ([`handle_shows`],
/// [`handle_sent`]) makes it again ([`slots_showing`]), and a release lets
/// it linger on the texture ([`release`]), both under the lock over the
/// made keys (`crate::descriptor::host` `HostHeap::remake`,
/// `HostHeap::unmake_shown`), which the making holds until the slot is
/// written. A making that finds the texture cannot be shown takes the note
/// back ([`unshown`]).
pub(crate) fn hold(handle: u64, key: u64, view: &View, for_draw: bool) -> Hold {
    // V4.21 TTV first visible draw: bind-for-draw of a handle
    // with an open episode (bloom-gated inside, try-lock,
    // first-wins). Bind is not a pixel on screen -- declared
    // in the `tex ttv v1` line.
    if for_draw {
        crate::mipgap::note_stage(handle, crate::mipgap::TtvStage::FirstDraw);
    }
    let View::Placed(false, resource, desc) = view else { return Hold::Make(None, Found::none(Miss::Other, None)) };
    if HOLDING.load(Relaxed) > 0
        && let Some(h) = held().get(&handle)
        && h.key == key
        && !h.due
    {
        if for_draw {
            add(HELD_BINDS, 1);
        }
        return Hold::Keep;
    }
    let address = address(desc);
    let new_key = crate::resource::placed_desc_key(resource);
    let (texture, found) = with_registry(|r| {
        // What the slot is made of if it is made: read under the lock the
        // decision is taken under.
        let texture = find(r, view);
        // What the slot shows: a texture of the registry, or one whose
        // memory the title released since (`released`), which the slot
        // shows until it is made again or its lists have finished.
        let (showing, released) = match r.by_handle.get(&handle) {
            Some(s) => (r.by_address.get(&s.address).and_then(|v| v.iter().find(|(h, _)| *h == handle)).map(|(_, old)| (s, old)), false),
            None => (r.lingering.get(&handle).map(|(s, old)| (s, old)), true),
        };
        let Some(new) = r.entries.get(&address).filter(|e| e.key == new_key).map(|e| e.hosted.clone()) else {
            let released = released && showing.is_some();
            // (Kept on the released texture; else made null.)
            if !released {
                r.show(handle, view, &texture);
            }
            return (texture, Err(released));
        };
        let own = r.written.get(&handle) == Some(&key);
        // The record names the mip handle the slot shows: the same texture
        // by its name, the slot's own record or not.
        let same_mip_handle = |s: &Shown| s.address == address && crate::mips::is_handle(address);
        let class = match showing {
            None => SHOWED_NOTHING,
            Some((_, old)) if Arc::ptr_eq(old, &new) => SHOWED_SAME,
            Some((s, _)) if !own && !same_mip_handle(s) => SHOWED_COPIED,
            Some((s, _)) if same_texture(&s.key, &s.view, &new_key, desc) => {
                if s.address == address { SHOWED_IN_PLACE } else { SHOWED_MOVED }
            }
            // (At the same address too: the texture's levels dropped and
            // loaded again, or its memory released and given out again for
            // the same view, since the slot was made. The record names the
            // view the slot shows, of a host texture made since and not
            // filled yet.)
            Some((s, _)) if same_but_place(&s.key, &s.view, &new_key, desc) => {
                if s.address == address { SHOWED_IN_PLACE } else { SHOWED_MOVED }
            }
            Some(_) => SHOWED_OTHER,
        };
        if released && showing.is_some() {
            add(LINGER_MADE + usize::from(matches!(class, SHOWED_IN_PLACE | SHOWED_MOVED)), 1);
        }
        // Judged on the entry's texture while a newer one of the handle
        // waits for the drain that sends it ([`handle_shows`]).
        #[cfg(feature = "diagnostics")]
        if !r.waiting.is_empty() && r.waiting.contains_key(&address) {
            add(HANDLE_MADE_WAITING, 1);
        }
        // The same texture at two residencies, a volume's ([`same_texture`]).
        if desc[1] == 8 && matches!(class, SHOWED_IN_PLACE | SHOWED_MOVED) {
            add(VOLUME_SAME, 1);
        }
        #[cfg(feature = "diagnostics")]
        let diag = {
            let shown = showing.map(|(s, _)| s);
            let moved = matches!(class, SHOWED_OTHER | SHOWED_MOVED).then_some(shown).flatten().and_then(|s| {
                (s.address != address && same_but_place(&s.key, &s.view, &new_key, desc)).then(|| {
                    r.entries.get(&s.address).is_some_and(|e| showing.is_some_and(|(_, o)| Arc::ptr_eq(o, &e.hosted)))
                })
            });
            MakingSeen {
                handle,
                before_sub: copy_before(&new),
                moved,
                before: if own { crate::texlevels::BEFORE_OWN } else { crate::texlevels::BEFORE_COPIED },
                address,
                first: crate::resource::first_mip(desc),
                key: new_key,
                old_address: shown.map(|s| s.address),
            }
        };
        #[cfg(not(feature = "diagnostics"))]
        let diag = ();
        // Held on what it shows (below), or made of `texture` and noted so.
        let early = if class == SHOWED_SAME { None } else { exposure(&new) };
        let keep = early.is_some() && matches!(class, SHOWED_IN_PLACE | SHOWED_MOVED | SHOWED_NOTHING);
        if !keep {
            r.show(handle, view, &texture);
        }
        (texture, Ok((new, class, early, keep, diag)))
    });
    let mut held = if HOLDING.load(Relaxed) > 0 { Some(held()) } else { None };
    let (new, class, early, keep, diag) = match found {
        Ok(found) => found,
        Err(released) => {
            // No texture to show: the making reads null (and counts why),
            // unless the slot shows a released texture: then it keeps it,
            // as the console's slot names memory with nothing loaded yet,
            // until its lists have finished ([`linger`]) or a record with
            // a texture comes.
            if let Some(h) = held.as_mut().and_then(|h| h.remove(&handle)) {
                HOLDING.fetch_sub(1, Relaxed);
                h.given_up(GAVE_UP_NO_TEXTURE);
            }
            if released {
                add(LINGER_KEPT, 1);
                return Hold::Keep;
            }
            return Hold::Make(None, texture);
        }
    };
    if keep {
        let held = held.get_or_insert_with(self::held);
        match held.get_mut(&handle) {
            Some(h) => {
                if !Arc::ptr_eq(&h.hosted, &new) {
                    add(HELD_NEWER, 1);
                }
                (h.key, h.address, h.hosted, h.due) = (key, address, new, false);
                h.nothing &= class == SHOWED_NOTHING;
            }
            None => {
                held.insert(
                    handle,
                    Held {
                        key,
                        address,
                        hosted: new,
                        started: crate::host::started(),
                        frame: crate::frame::current(),
                        due: false,
                        nothing: class == SHOWED_NOTHING,
                    },
                );
                HOLDING.fetch_add(1, Relaxed);
                exposed(class, early);
                #[cfg(feature = "diagnostics")]
                if early == Some(false) {
                    let in_flight = crate::texlevels::in_flight(handle, diag.before_sub);
                    crate::texlevels::exposed(class, true, diag.moved, 0, in_flight, String::new);
                }
            }
        }
        if for_draw {
            add(HELD_BINDS, 1);
        }
        return Hold::Keep;
    }
    if let Some(h) = held.as_mut().and_then(|h| h.remove(&handle)) {
        HOLDING.fetch_sub(1, Relaxed);
        match class {
            SHOWED_IN_PLACE | SHOWED_MOVED => h.flipped(),
            SHOWED_NOTHING if h.nothing => h.flipped(),
            SHOWED_NOTHING => h.given_up(GAVE_UP_NOTHING),
            // (The same texture: a later record names what it waited for.)
            SHOWED_SAME => h.flipped(),
            _ => h.given_up(GAVE_UP_OTHER),
        }
    }
    Hold::Make(Some(Making { class, early, diag }), texture)
}

/// Whether a slot's view `old` (its resource description key and view
/// words) and the view `new` written there are one texture at two
/// residencies: the same view dimension (2D, 2D array, 3D, cube, cube
/// array), format and slices; the same resource description, or one with
/// its levels shifted (a cube's rewrite passes the description shifted right
/// by the first level); other levels shown. Of
/// the title's own slot, such a pair is a mip swap-in or drop: a slot the
/// title frees and gives to another texture of the same description shows
/// nothing from the free on ([`slot_freed`]), and is not compared.
///
/// The dimensions are those the title's level rewrite writes
/// (`desc_rewrite_texture_srv_mip_range`, and the layer's `rewrite_view`
/// in its place: 2D, 2D array, 3D, cube), with the cube array. A volume's
/// depth is in the slices' half-word of the description, which a shifted
/// description halves: a volume is the same texture only with its
/// description unshifted. No rewrite writes a 1D view, and the level a 1D
/// view shows is not read (`crate::resource::first_mip`): 1D views are not
/// compared.
fn same_texture(old_key: &[u32; 14], old: &[u32; 10], new_key: &[u32; 14], new: &[u32; 16]) -> bool {
    let dimension = new[1];
    if old[0] != new[0] || old[1] != dimension || !matches!(dimension, 4 | 5 | 8 | 9 | 10) {
        return false;
    }
    // Arrays: the first slice (face) and the count.
    if matches!(dimension, 5 | 10) && (old[6], old[7]) != (new[6], new[7]) {
        return false;
    }
    // The description's words but size and levels: dimension, alignment,
    // format, samples, layout, flags; slices (the low half of word 7).
    if [0, 2, 3, 8, 9, 10, 11, 12].iter().any(|&i| old_key[i] != new_key[i]) || old_key[7] & 0xFFFF != new_key[7] & 0xFFFF {
        return false;
    }
    if old_key == new_key {
        return crate::resource::first_mip(old) != crate::resource::first_mip(new);
    }
    let (old_levels, new_levels) = (old_key[7] >> 16, new_key[7] >> 16);
    let (big, small, shift) = if old_levels > new_levels {
        (old_key, new_key, old_levels - new_levels)
    } else {
        (new_key, old_key, new_levels.saturating_sub(old_levels))
    };
    // Width (word 4; word 5 its high half) and height (word 6).
    (1..16).contains(&shift)
        && big[5] == 0
        && small[5] == 0
        && (big[4] >> shift).max(1) == small[4]
        && (big[6] >> shift).max(1) == small[6]
}

/// The held slots whose texture's copy now runs before every list that can
/// read them, or whose texture left the registry, marked due: the drain
/// makes each again (`Host::texture_send`, at every submission), and
/// [`hold`] decides it from its record.
pub(crate) fn due() -> Vec<u64> {
    let mut due = Vec::new();
    if HOLDING.load(Relaxed) > 0 {
        let mut held = held();
        // V3.8 HELD census (`CLANCY_TEX_AGE`): classify every held
        // slot locally, publish once per call. Slot-submissions are
        // the unit: a placeholder parked costs per submission it
        // stays parked.
        if crate::perf_flags::tex_age() {
            let finished = crate::host::finished();
            let frame = crate::frame::current();
            let mut subs = [0u64; 3];
            let (mut oldest_unsent, mut wait_lag, mut no_texture) = (0u64, 0u64, 0u64);
            for h in held.values() {
                let sent = h.hosted.sent.load(Relaxed);
                let why = held_why(h.hosted.left.load(Relaxed), sent, finished);
                subs[why as usize] += 1;
                match why {
                    HeldWhy::Unsent => {
                        oldest_unsent = oldest_unsent.max(frame.saturating_sub(h.frame));
                    }
                    HeldWhy::WaitingFinished => {
                        wait_lag = wait_lag.max(sent.saturating_sub(finished + 1));
                    }
                    HeldWhy::Due => {}
                }
                if h.hosted.unmade_cached() {
                    no_texture += 1;
                }
            }
            for (i, n) in subs.iter().enumerate() {
                if *n > 0 {
                    HELD_SLOT_SUBS[i].fetch_add(*n, Relaxed);
                }
            }
            HELD_NOW_MAX.fetch_max(held.len() as u64, Relaxed);
            HELD_OLDEST_UNSENT.fetch_max(oldest_unsent, Relaxed);
            HELD_WAIT_LAG_MAX.fetch_max(wait_lag, Relaxed);
            if no_texture > 0 {
                HELD_NO_TEXTURE.fetch_add(no_texture, Relaxed);
            }
        }
        due.extend(held.iter_mut().filter(|(_, h)| h.hosted.left.load(Relaxed) || h.hosted.copied_before_any_reader()).map(
            |(&handle, h)| {
                h.due = true;
                handle
            },
        ));
    }
    due
}

/// Slots that show a texture whose memory the title released: the
/// submission whose lists were the last sent when the drain heard of it,
/// the frame then, the slot and the texture.
static LINGER: Mutex<Vec<(u64, u64, u64, Arc<Hosted>)>> = Mutex::new(Vec::new());
static LINGERING: AtomicU64 = AtomicU64::new(0);

/// Frames a slot keeps a released texture: the title's own wait between a
/// range's last view and its free (`g_frame_render_counter + 2`).
const LINGER_FRAMES: u64 = 2;

/// The slot at `handle` shows `hosted`, whose memory the title released
/// (the drain ahead of submission `number`, `Host::texture_drain`). The
/// console's slot goes on naming that memory until the title writes the
/// slot again, and a list that picks the slot by index reads the old
/// texture till then. So the host slot keeps the texture (the layer's own
/// copy): until it is made from a record ([`hold`] takes the released
/// texture for what the slot shows, and a record of the same texture is
/// held on it until its copy runs before every reader), or else until
/// submission `number` and every one before it have finished and
/// [`LINGER_FRAMES`] frames have gone by ([`lingered`]).
pub(crate) fn linger(handle: u64, hosted: Arc<Hosted>, number: u64) {
    add(LINGER_BEGUN, 1);
    LINGER.lock().unwrap_or_else(|e| e.into_inner()).push((number, crate::frame::current(), handle, hosted));
    LINGERING.fetch_add(1, Relaxed);
}

/// The slots of [`linger`] whose time is over (`finished`: the last
/// submission finished), with the texture each showed: the drain makes
/// each null if it still shows it and its linger is still over then
/// ([`linger_over`]). One held on its released texture stays
/// until its hold ends (the flip makes it), and so does one the title freed
/// until `crate::slotfree` gives it back ([`slot_returning`] makes it); one
/// made from a record since is not among them.
pub(crate) fn lingered(finished: u64) -> Vec<(u64, Arc<Hosted>)> {
    if LINGERING.load(Relaxed) == 0 {
        return Vec::new();
    }
    let frame = crate::frame::current();
    let holding = (HOLDING.load(Relaxed) > 0).then(held);
    let mut over = Vec::new();
    {
        let mut all = LINGER.lock().unwrap_or_else(|e| e.into_inner());
        // A freed slot held on it stays until its hold ends ([`freed_held`]).
        let freed_holding = (FREED_COUNT.load(Relaxed) > 0).then(freed);
        let freed_held = |handle: &u64| freed_holding.as_ref().is_some_and(|f| f.contains_key(handle));
        let mut i = 0;
        while i < all.len() {
            let (number, since, handle, _) = &all[i];
            if *number <= finished
                && since + LINGER_FRAMES <= frame
                && !holding.as_ref().is_some_and(|h| h.contains_key(handle))
                && !freed_held(handle)
            {
                let (_, _, handle, hosted) = all.swap_remove(i);
                over.push((handle, hosted));
            } else {
                i += 1;
            }
        }
    }
    drop(holding);
    if over.is_empty() {
        return over;
    }
    LINGERING.fetch_sub(over.len() as u64, Relaxed);
    with_registry(|r| {
        over.retain(|(handle, hosted)| {
            if r.lingering.get(handle).is_some_and(|(_, h)| Arc::ptr_eq(h, hosted)) {
                r.lingering.remove(handle);
            }
            // One made again since shows what the registry records for it:
            // another texture, or this one again (a slot freed and given to
            // another view of a texture still loaded, [`slot_freed`]).
            !r.by_handle.contains_key(handle)
        });
    });
    over
}

/// Whether the linger of the slot at `handle`, over by [`lingered`], is
/// still over: the slot is not held ([`hold`]), not held as freed
/// ([`freed_held`]), and shows no texture of the registry. [`lingered`]
/// decides with no making kept out, and the drain makes the slot null
/// later; asked again by that null under the lock every making holds over
/// its judgement (`crate::descriptor::host` `HostHeap::unmake_shown`), so a
/// hold begun or a making of a registry texture between the two keeps the
/// slot. Lock order: the registry's, then [`HELD`]'s, then [`FREED`]'s.
pub(crate) fn linger_over(handle: u64) -> bool {
    with_registry(|r| {
        !r.by_handle.contains_key(&handle)
            && !(HOLDING.load(Relaxed) > 0 && held().contains_key(&handle))
            && !(FREED_COUNT.load(Relaxed) > 0 && freed().contains_key(&handle))
    })
}

/// A making of the slot at `handle` off a bind found its record as the slot
/// was made (`crate::descriptor::host` `HostHeap::mirror`): the title wrote
/// back the view the slot shows, and a hold of the slot for another record
/// is over.
pub(crate) fn record_as_made(handle: u64) {
    if HOLDING.load(Relaxed) > 0
        && let Some(h) = held().remove(&handle)
    {
        HOLDING.fetch_sub(1, Relaxed);
        h.given_up(GAVE_UP_REVERTED);
    }
}

/// After the drain made the due slot at `handle` again: one still due was
/// not made (no shader-visible heap has the handle: every other making
/// ends the hold), and the hold is given up.
pub(crate) fn tried(handle: u64) {
    let mut held = held();
    if held.get(&handle).is_some_and(|h| h.due)
        && let Some(h) = held.remove(&handle)
    {
        HOLDING.fetch_sub(1, Relaxed);
        h.given_up(GAVE_UP_NOT_MADE);
    }
}

/// Diagnostics: the drain's makings of due slots took `us`.
pub(crate) fn flips_took(_us: u64) {
    add(FLIP_US, _us);
}

/// The title gave the placed chunk `[start, start + len)` (window-B
/// address) back to the pager (`crate::streamed::released`).
pub(crate) fn released(start: usize, len: usize) {
    let _ = release(start as u64, len as u64, RELEASES);
}

/// GPU memory `[at, at + len)` of the streaming allocator's arena went
/// back (`crate::pager`: a release of GPU chunks, or the mip code's unmap).
/// Called with the allocator's lock held: this takes the lock of the
/// staged views' entries, then two locks of its own, and calls nothing
/// else.
pub fn unmapped(at: usize, len: usize) {
    let _ = release(at as u64, len as u64, UNMAPS);
}

/// The title is giving the view slot at `handle` back to its pool of
/// single views (`crate::descriptor` `view_slot_freeing`, before the free):
/// it is no texture's slot from here on. The pool gives out the slot freed
/// last, with no frame count, so
/// the record written there next is as a rule another texture's, and while
/// the title streams often one of the same description: compared with what
/// the slot showed ([`same_texture`], [`same_but_place`]) it would pass for
/// that texture at another residency. So the slot shows nothing of the
/// registry from here on, its record is no longer its own, and a hold of it
/// ([`hold`]) is over.
///
/// The title waits for no GPU work at the free itself: a streamed
/// resource's slots go once the streamer's keep-alive has run out, the
/// frames that drew it finished; a material's parameter change and the mip
/// record3 release free one with frames in flight, whose lists pick the
/// slot by an index in their data, some of them recorded after the free.
/// The console's slot names the old memory
/// for them until it is written again. So a slot that showed a texture of
/// the registry, or a released one, keeps showing it ([`freed_held`]) while
/// `crate::slotfree` keeps the slot from the title's pool, which it does
/// until those lists have run; it ends the hold just before it gives the
/// slot back ([`slot_returning`]). Where `desc_view_pool_free` is not
/// detoured this is never called.
pub(crate) fn slot_freed(handle: u64) {
    let began = crate::host::started();
    let frame = crate::frame::current();
    let showed = with_registry(|r| {
        r.written.remove(&handle);
        let lingering = r.lingering.get(&handle).map(|(_, hosted)| hosted.clone());
        let shows = r.by_handle.get(&handle).and_then(|s| {
            let slots = r.by_address.get(&s.address)?;
            slots.iter().find(|(h, _)| *h == handle).map(|(_, hosted)| hosted.clone())
        });
        r.forget_slot(handle);
        // (One released before is with the drain or lingers already.)
        if let Some(hosted) = &shows {
            with_queue(|q| q.unbind.push((handle, hosted.clone())));
        }
        let showed = shows.or(lingering);
        // Under the registry's lock: a making judges the slot under it too.
        let mut freed = freed();
        match freed.entry(handle) {
            std::collections::btree_map::Entry::Occupied(_) => {
                // Freed again while held back from the pool: the title freed
                // it twice (must be 0).
                add(FREED_RENEWED, 1);
            }
            std::collections::btree_map::Entry::Vacant(e) => {
                if let Some(hosted) = &showed {
                    e.insert(Freed { began, frame, showed: hosted.clone() });
                    FREED_COUNT.fetch_add(1, Relaxed);
                    add(FREED_BEGUN, 1);
                }
            }
        }
        showed.is_some()
    });
    if showed {
        add(FREED_SHOWING, 1);
    }
    if HOLDING.load(Relaxed) > 0
        && let Some(h) = held().remove(&handle)
    {
        HOLDING.fetch_sub(1, Relaxed);
        h.given_up(GAVE_UP_OTHER_VIEW);
        add(FREED_HELD, 1);
    }
}

/// `crate::slotfree` is about to give the slot at `handle` back to the
/// title's pool: the lists that may pick it by an index from before the
/// free have run. A hold of it ([`slot_freed`]) ends, and its host slot is
/// made from its record, which names no view (null), before the texture it
/// showed is let go. After the push the pool may give the slot to a view on
/// any thread, whose making finds no hold and is made as from nothing.
pub(crate) fn slot_returning(handle: u64) {
    if FREED_COUNT.load(Relaxed) == 0 {
        return;
    }
    let Some(f) = freed().remove(&handle) else { return };
    FREED_COUNT.fetch_sub(1, Relaxed);
    add(FREED_ENDED, 1);
    #[cfg(feature = "diagnostics")]
    {
        let subs = crate::host::started().saturating_sub(f.began);
        let frames = crate::frame::current().saturating_sub(f.frame);
        add(FREED_SUBMISSIONS, subs);
        add(FREED_FRAMES, frames);
        FREED_MOST[0].fetch_max(subs, Relaxed);
        FREED_MOST[1].fetch_max(frames, Relaxed);
    }
    crate::descriptor::mirror_now(handle);
    drop(f);
}

/// A title slot the title freed ([`slot_freed`]) while it showed a texture
/// of the registry or a released one: its host slot keeps showing that
/// texture ([`freed_held`]) until `crate::slotfree` gives the slot back to
/// the title's pool ([`slot_returning`]).
struct Freed {
    /// Submissions started and the frame at the free.
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    began: u64,
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    frame: u64,
    /// The texture the slot shows, kept alive while it does.
    #[allow(dead_code)]
    showed: Arc<Hosted>,
}

/// By title slot. Lock order: the registry's lock, and [`HELD`]'s and
/// [`LINGER`]'s, before this one; none of the layer's is taken under it.
static FREED: Mutex<BTreeMap<u64, Freed>> = Mutex::new(BTreeMap::new());
/// How many [`FREED`] has: with none, a making does not take its lock.
static FREED_COUNT: AtomicU64 = AtomicU64::new(0);
/// Diagnostics, since the last line: the most submissions and frames a
/// freed slot was held for.
#[cfg(feature = "diagnostics")]
static FREED_MOST: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

fn freed() -> std::sync::MutexGuard<'static, BTreeMap<u64, Freed>> {
    FREED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the host slot of the title slot at `handle` keeps showing what
/// it showed when the title freed the slot ([`slot_freed`]), instead of
/// being made from the record there now, naming `view` (none: no view, as
/// after the free). Asked by every making that would change the slot,
/// before anything else is judged.
///
/// While the hold stands `crate::slotfree` keeps the slot from the title's
/// pool, so the record names no view and the slot is kept: lists that pick
/// it by an index from before the free may still run, and the console's
/// slot names the old memory for them. A view there would be the title's
/// write into a slot it freed (counted, must be 0): the hold ends and the
/// slot is made from it, as the console's slot shows it from the write on.
pub(crate) fn freed_held(handle: u64, view: Option<&View>, for_draw: bool) -> bool {
    if FREED_COUNT.load(Relaxed) == 0 {
        return false;
    }
    let mut all = freed();
    if !all.contains_key(&handle) {
        return false;
    }
    if view.is_some() {
        all.remove(&handle);
        FREED_COUNT.fetch_sub(1, Relaxed);
        add(FREED_WRITTEN, 1);
        return false;
    }
    if for_draw {
        add(FREED_BINDS, 1);
    }
    true
}

/// The mip handle `handle` was released (`crate::mips::release`): its
/// entry leaves, and the slots showing its texture show a released texture
/// from here on ([`linger`]).
pub(crate) fn handle_released(handle: u64) {
    let _ = release(handle, 1, HANDLE_RELEASES);
}

/// The mip handle `handle` (`crate::mips`) shows `hosted`, of `shape`, of
/// description `key` from title level `first` on, from now on (its
/// exchange, queued behind the texture's copies under the ops queue's
/// lock). `hosted` may be the entry of other handles already, or one that
/// left the registry and is kept (`crate::mips`, the kept textures): it is
/// in the registry again.
///
/// What a making finds at the handle ([`find`], [`hold`]) is the entry's
/// texture. A storage worker exchanges at any time, a drain's among them:
/// after the drain took the queued ops (`Host::mips_send`) the new
/// texture's copies go ahead of the next submission's lists, not this one's,
/// and a slot this drain made of it (a record the events wrote, a slot made
/// again, a due flip) would be read by this submission's lists unfilled and
/// in the copy state, with no hold if it showed nothing or another texture.
/// So a texture no drain has sent ([`Hosted::set_sent`]) does not replace
/// the entry: it waits behind it ([`Registry`]'s `waiting`), and makings go
/// on showing the entry's texture, whose copies are ahead of every list
/// sent from here on, until the drain that sends the new texture's copies
/// makes it the entry ([`handle_sent`]) and then the slots that show the
/// handle again ([`slots_showing`]) under [`hold`], which keeps each on the
/// old texture until the new one's copy runs before every list that can
/// read it. A making on a bind or a copy shows the older texture too: the
/// slot it writes is read by every list that names it, those of a
/// submission in its drain among them.
///
/// A texture already sent (a kept one drained before) replaces the entry
/// at once, and those waiting before it are passed over; so does any
/// texture at a handle with no entry yet (its first: no older texture to
/// show; the records written before it are its creation view, null).
/// Either way a staged view of the handle is made again at its next use.
pub(crate) fn handle_shows(handle: u64, key: [u32; 14], first: u32, shape: Arc<Shape>, hosted: Arc<Hosted>) {
    let serial = SERIAL.fetch_add(1, Relaxed);
    let frame = crate::frame::current();
    let replaced = with_registry(|r| {
        let waits = hosted.sent.load(Relaxed) == 0 && r.entries.contains_key(&handle);
        hosted.enter();
        let entry = Entry {
            key,
            first,
            serial,
            kind: LEVELS,
            shape,
            hosted,
            hash: None,
            frame,
            #[cfg(feature = "diagnostics")]
            chain: Default::default(),
        };
        if waits {
            r.waiting.entry(handle).or_default().push(entry);
            add(HANDLE_WAITED, 1);
            return false;
        }
        if let Some(old) = r.entries.insert(handle, entry) {
            old.hosted.leave();
        }
        if let Some(passed) = r.waiting.remove(&handle) {
            add(HANDLE_PASSED, passed.len() as u64);
            for e in passed {
                e.hosted.leave();
            }
        }
        true
    });
    if replaced {
        told(handle);
    }
}

/// A drain sent `hosted`'s copies ahead of its submission's lists
/// (`Host::mips_send`, after [`Hosted::set_sent`] and before it makes the
/// slots showing `handle` again): if it waits behind the handle's entry
/// ([`handle_shows`]), it is the entry from now on, and those that waited
/// before it, exchanged earlier and never shown, are passed over. One
/// that waits behind it stays, for the drain that sends it.
pub(crate) fn handle_sent(handle: u64, hosted: &Arc<Hosted>) {
    let made = with_registry(|r| {
        let Some(waiting) = r.waiting.get_mut(&handle) else { return false };
        let Some(at) = waiting.iter().position(|e| Arc::ptr_eq(&e.hosted, hosted)) else { return false };
        let mut ahead: Vec<Entry> = waiting.drain(..=at).collect();
        if waiting.is_empty() {
            r.waiting.remove(&handle);
        }
        let Some(entry) = ahead.pop() else { return false };
        add(HANDLE_PASSED, ahead.len() as u64);
        for e in ahead {
            e.hosted.leave();
        }
        // (The handle's entry leaves only at its release, which takes
        // those waiting with it.)
        let Some(shown) = r.entries.get_mut(&handle) else {
            entry.hosted.leave();
            return false;
        };
        std::mem::replace(shown, entry).hosted.leave();
        add(HANDLE_SENT, 1);
        true
    });
    if made {
        told(handle);
    }
}

/// The title slots whose host slot shows a texture of the entry at
/// `address` (a mip handle's, `crate::mips`).
pub(crate) fn slots_showing(address: u64) -> Vec<u64> {
    with_registry(|r| r.by_address.get(&address).map(|v| v.iter().map(|(h, _)| *h).collect()).unwrap_or_default())
}

/// Live slot counts per handle from the two places a showing slot
/// is noted: `by_address` (made slots) and HELD (V3.6, Neon P0:
/// slots waiting for a first copy that was never noted in
/// `by_address`). V3.8 linear form: HELD is aggregated once by
/// address (the old form scanned every held slot per handle,
/// O(handles x held) under both locks at every boosted drain), raw
/// counts stay uncapped through the moved-slot decrements, and the
/// cap of 8 applies only to the result -- the old form capped
/// first, so a true 10 with one slot moved read 7 instead of 8.
/// Pure over its sources so it is unit-tested without a registry.
fn slot_counts_from(
    handles: &[u64],
    shown: impl Fn(u64) -> usize,
    held_by_addr: &std::collections::HashMap<u64, usize>,
    moves: &[(u64, u64)],
) -> std::collections::BTreeMap<u64, u32> {
    let mut raw: std::collections::HashMap<u64, usize> = std::collections::HashMap::new();
    for &h in handles {
        raw.entry(h).or_insert_with(|| {
            shown(h) + held_by_addr.get(&h).copied().unwrap_or(0)
        });
    }
    // A held slot counts for the texture its record names, not the
    // old one still shown: decrement the old address (when it
    // differs) so a MOVED slot does not make both visible.
    for &(old, new) in moves {
        if old != new
            && let Some(n) = raw.get_mut(&old)
        {
            *n = n.saturating_sub(1);
        }
    }
    raw.into_iter()
        .filter(|&(_, n)| n > 0)
        .map(|(h, n)| (h, n.min(8) as u32))
        .collect()
}

/// Slot counts for `handles`, HELD included. Lock order: the
/// registry's, then HELD's (as everywhere else).
fn slot_counts(handles: &[u64]) -> std::collections::BTreeMap<u64, u32> {
    if handles.is_empty() {
        return std::collections::BTreeMap::new();
    }
    with_registry(|r| {
        if HOLDING.load(Relaxed) == 0 {
            return slot_counts_from(
                handles,
                |h| r.by_address.get(&h).map_or(0, |v| v.len()),
                &std::collections::HashMap::new(),
                &[],
            );
        }
        let held = held();
        let mut held_by_addr: std::collections::HashMap<u64, usize> =
            std::collections::HashMap::with_capacity(held.len());
        let mut moves: Vec<(u64, u64)> = Vec::new();
        for (slot, h) in held.iter() {
            *held_by_addr.entry(h.address).or_default() += 1;
            if let Some(old) = r.by_handle.get(slot).map(|s| s.address)
                && old != h.address
            {
                moves.push((old, h.address));
            }
        }
        slot_counts_from(
            handles,
            |h| r.by_address.get(&h).map_or(0, |v| v.len()),
            &held_by_addr,
            &moves,
        )
    })
}

/// Subset of `handles` currently bound to at least one descriptor slot
/// (made, or held waiting for its first copy: V3.6).
pub(crate) fn visible_handles(handles: &[u64]) -> BTreeSet<u64> {
    slot_counts(handles).into_keys().collect()
}


/// Like [`visible_handles`], with how many live slots show each
/// handle (capped at 8: past that, more slots say nothing new),
/// for the expected-texture boost's tie-break
/// (`CLANCY_MIPS_EXPECTED_BOOST`, `crate::mips`).
pub(crate) fn expected_handles(
    handles: &[u64],
) -> std::collections::BTreeMap<u64, u32> {
    slot_counts(handles)
}

/// `len` bytes of the upload memory the registry's copies are cut from: the
/// buffer, the offset in it, where the CPU writes them (`crate::mips`).
pub(crate) fn upload_memory(len: u64) -> Option<(ID3D12Resource, u64, *mut u8)> {
    upload_then(len, |_| true, |_, cut| cut)
}

/// The memory `[start, start + len)` holds no texture any more: the entries
/// starting there leave the registry, their queued uploads are dropped,
/// and the slots showing textures of the range show released textures from
/// here on ([`linger`], from the next drain). The entries removed.
fn release(start: u64, len: u64, why: usize) -> u64 {
    if len == 0 {
        return 0;
    }
    add(why, 1);
    let end = start.saturating_add(len);
    // The staged views' entries of every view written of the range end,
    // whether or not the registry has an entry there.
    crate::descriptor::stage::left(start, end);
    with_registry(|r| {
        let gone: Vec<u64> = r.entries.range(start..end).map(|(a, _)| *a).collect();
        for a in &gone {
            r.remove_entry(*a);
            told(*a);
        }
        add(REMOVED, gone.len() as u64);
        if r.entries.range(..start).next_back().is_some_and(|(a, e)| e.shape.meets(*a, start, end)) {
            add(OVERLAP_LEFT, 1);
        }
        let addresses: Vec<u64> = r.by_address.range(start..end).map(|(a, _)| *a).collect();
        let mut unbind = Vec::new();
        for a in addresses {
            for (handle, hosted) in r.by_address.remove(&a).unwrap_or_default() {
                if let Some(shown) = r.by_handle.remove(&handle) {
                    r.lingering.insert(handle, (shown, hosted.clone()));
                }
                unbind.push((handle, hosted));
            }
        }
        with_queue(|q| {
            // Before the memory goes: a read of it that has not ended is
            // thrown away (`read_late`), and none starts.
            let mut freed = 0;
            for p in q.uploads.iter().filter(|p| (start..end).contains(&p.late.address)) {
                let mut state = p.late.state();
                match std::mem::replace(&mut *state, Bytes::Dropped) {
                    Bytes::Dropped => continue,
                    Bytes::Read(_, bytes) => freed += bytes,
                    Bytes::Waiting | Bytes::Reading => {}
                }
                drop(state);
                p.late.settled.notify_all();
                add(DROPPED, 1);
            }
            q.bytes = q.bytes.saturating_sub(freed);
            q.unbind.extend(unbind);
        });
        gone.len() as u64
    })
}

/// A write of the layer's own into title memory `[at, at + len)`
/// (`crate::watch::writing`): an entry whose range it meets is counted and
/// uploaded again at the next drain. `at` may be the pager's CPU window.
pub(crate) fn ours(at: usize, len: usize) {
    if len == 0 {
        return;
    }
    for from in [Some(at), crate::streamed::alias(at)].into_iter().flatten() {
        let (start, end) = (from as u64, (from as u64).saturating_add(len as u64));
        with_registry(|r| {
            let hit = r.meeting(start, end);
            if hit.is_empty() {
                return;
            }
            with_queue(|q| {
                for a in hit {
                    let Some(e) = r.entries.get(&a) else { continue };
                    add(OWN_WRITES, 1);
                    // Followed until the entry has a later event or leaves.
                    #[cfg(feature = "diagnostics")]
                    follow(
                        OWN_WRITE,
                        (a, e.serial),
                        None,
                        crate::frame::current(),
                        format!("write {start:#x}+{:#x}", end - start),
                    );
                    e.hosted.queued.fetch_add(1, Relaxed);
                    // (Read at the drain, after the write.)
                    q.uploads.push(Pending::new(
                        Late::new(e.hosted.clone(), e.shape.clone(), a),
                        crate::frame::current(),
                    ));
                }
            });
        });
    }
}

/// Why the video write-back did nothing (`tex_bink_writeback_frame_planes`,
/// read by the front end's detour after the function ran).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VideoSkip {
    /// The player has no plane textures of its own (byte player+408 is not
    /// 0): it decodes nothing and no texture is drawn.
    NoTextures,
    /// The player is not playing (byte player+452 is not 9): no frame is
    /// decoded.
    NotPlaying,
    /// The set index (player+108) is past the sets a player has.
    SetIndex,
}

/// The write-back did nothing, and why (counted).
pub fn video_skipped(why: VideoSkip) {
    add(
        match why {
            VideoSkip::NoTextures => VIDEO_SKIP_NO_TEXTURES,
            VideoSkip::NotPlaying => VIDEO_SKIP_NOT_PLAYING,
            VideoSkip::SetIndex => VIDEO_SKIP_SET,
        },
        1,
    );
}

/// An upload into a title texture object's host copy, which the lists'
/// state tracking moves ([`take_objects`]).
pub(crate) struct ObjectUpload {
    pub(crate) host: Arc<crate::resource::HostTexture>,
    /// The upload memory, and per subresource the footprint of its bytes
    /// in it.
    pub(crate) buffer: ID3D12Resource,
    pub(crate) copies: Vec<(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>,
}
// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for ObjectUpload {}

/// What last filled the host copies of the textures at an address.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
enum Fill {
    /// A host copy was made, filled from what the memory holds (what the
    /// texture's last event left there).
    #[default]
    Made,
    /// The last Unmap closing locks of which one may have written.
    Unmap,
    /// The video write-back of plane `plane` (Y, cR, cB, A, H) of set `set`.
    Video { plane: u32, set: u32 },
}

/// The texture memory at an address, by its window-B address: what its last
/// event read.
#[derive(Default)]
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
struct Filled {
    fill: Fill,
    /// Whether an event of the title's (an Unmap after a write, a video
    /// write-back) has filled the memory: only then does a host copy made
    /// later take its contents from it and count as fed.
    told: bool,
    /// The first title level the last event showed (0: all), and the pieces
    /// of the memory that hold its levels ([`runs`]; none: all `size`).
    from: u32,
    runs: Vec<(u64, u64)>,
    /// Events at the address so far.
    events: u64,
    /// The bytes the last event's textures take (the runs lie in them),
    /// the hash of the runs read (with the check), its frame, and the frame
    /// of the last check at a use.
    size: usize,
    hash: Option<blake3::Hash>,
    frame: u64,
    checked: u64,
}

/// How a title texture is detiled into its host copy: for the host copy it
/// was worked out for.
struct Fed {
    host: std::sync::Weak<crate::resource::HostTexture>,
    layout: clancy_formats::texture::Layout,
    /// By the first level uploaded (0: all).
    footprints: Vec<(u32, Arc<Footprints>)>,
}

/// A title texture's lock pairing: the frames of the Maps open (oldest
/// first; an Unmap closes the newest), and whether a lock among them may
/// have written.
#[derive(Default)]
struct Open {
    maps: Vec<u64>,
    written: bool,
    /// A lock among them stated a mode that may write (an Unmap with no
    /// mode is taken as a write for a texture the title fills only).
    stated: bool,
}

impl Open {
    /// Whether a Map open now is recent: not one kept by its title.
    fn recent(&self, frame: u64) -> bool {
        self.maps.last().is_some_and(|&f| f + KEPT_OPEN >= frame)
    }
}

/// Frames after which a Map still open is taken for one its title keeps
/// (a pointer kept for reading; not read in the title): an Unmap after a
/// write whose remaining open Maps are all older is then the event
/// although they stay open (counted).
const KEPT_OPEN: u64 = 2;

#[derive(Default)]
struct Objects {
    filled: BTreeMap<u64, Filled>,
    /// By resource.
    fed: crate::host::FastMap<usize, Fed>,
    /// By resource: Maps not yet closed by an Unmap.
    open: crate::host::FastMap<usize, Open>,
    /// Each video player's set at its last write-back.
    last_set: crate::host::FastMap<usize, u32>,
    /// With diagnostics: what is known of each title texture, by resource.
    #[cfg(feature = "diagnostics")]
    seen: crate::host::FastMap<usize, Seen>,
}

static OBJECTS: Mutex<Option<Objects>> = Mutex::new(None);

fn with_objects<R>(f: impl FnOnce(&mut Objects) -> R) -> R {
    let mut g = OBJECTS.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Objects::default))
}

/// Whether a host copy has ever been fed by an event: until then
/// [`serves`] answers without a lock.
static ANY_FED: AtomicBool = AtomicBool::new(false);

/// The lock mode `rage_tex_lock` +60 calls read (`tex_lock` never passes it
/// to Map).
const READ_LOCK: u8 = 1;

thread_local! {
    /// The mode of the lock `tex_unlock` is closing on this thread (0:
    /// none): the detour in `apps/clancy` `hooks.rs` leaves it for the
    /// Unmap the function makes.
    static UNLOCKING: std::cell::Cell<u8> = const { std::cell::Cell::new(0) };
}

/// The calling thread enters `tex_unlock` 0x144E8ABE0 with a lock of
/// `mode` (`rage_tex_lock` +60: 1 read, 2 write, 3 read-write, 4 discard,
/// 5 no-overwrite), or (`None`) has left it. The Unmap it makes takes the
/// mode ([`object_unmapped`]).
pub fn unlocking(mode: Option<u8>) {
    UNLOCKING.set(mode.unwrap_or(0));
}

/// What is known of a title texture (diagnostics: `crate::resource::describe_at`,
/// the check's names).
#[cfg(feature = "diagnostics")]
#[derive(Default)]
struct Seen {
    creation: Option<crate::resource::Creation>,
    /// The title's return chain at its creation.
    chain: [u64; crate::writers::DEPTH],
    maps: u64,
    /// Unmaps of a read lock, of a lock that may write, with no mode.
    unmaps: [u64; 3],
    /// Uploads at its events (its making included), and the frame of the
    /// last.
    fills: u64,
    filled: u64,
    /// The bytes of its last fill's read that were not there.
    missing: u64,
}

/// Diagnostics: a title texture as [`Seen`] has it.
#[cfg(feature = "diagnostics")]
pub(crate) fn seen(resource: crate::object::This) -> String {
    let frame = crate::frame::current();
    with_objects(|o| match o.seen.get(&(resource as usize)) {
        None => "nothing seen of it".into(),
        Some(s) => format!(
            "created {} (the title's return chain {}), maps {} ({} open), unmaps of a read lock {}, of a lock that \
             may write {}, with no lock mode {}, uploads at its events {} (the last {} frames ago)",
            s.creation.map_or("before the texture events", |c| c.name()),
            crate::writers::chain_text(&s.chain),
            s.maps,
            o.open.get(&(resource as usize)).map_or(0, |e| e.maps.len()),
            s.unmaps[0],
            s.unmaps[1],
            s.unmaps[2],
            s.fills,
            if s.fills > 0 { frame.saturating_sub(s.filled) } else { 0 },
        ),
    })
}

/// A title texture was created (`kind`); counted if the title fills it.
pub(crate) fn object_created(resource: crate::object::This, kind: crate::resource::Creation) {
    age_event(AGE_CREATED, 1);
    if crate::resource::title_fills(resource) {
        add(OBJECT_CREATED + kind.index(), 1);
    }
    // A new object of the title's at this memory: what an earlier object's
    // events said of the bytes there says nothing of this one's (seen in a run:
    // streamed textures created where another object had been filled by an
    // event were taken as filled at their making).
    if kind != crate::resource::Creation::PlacedView
        && let Some((memory, _)) = crate::resource::texture_memory(resource)
    {
        with_objects(|o| {
            o.filled.remove(&(memory as u64));
        });
    }
    #[cfg(feature = "diagnostics")]
    {
        let chain = crate::writers::title_chain();
        with_objects(|o| {
            o.seen.insert(resource as usize, Seen { creation: Some(kind), chain, ..Seen::default() });
        });
    }
}

/// The title released texture `resource`: what was kept for it goes.
pub(crate) fn object_released(resource: crate::object::This) {
    with_objects(|o| {
        let key = resource as usize;
        o.fed.remove(&key);
        o.open.remove(&key);
        #[cfg(feature = "diagnostics")]
        o.seen.remove(&key);
    });
}

/// A Map of texture `resource` gave the title its memory.
pub(crate) fn object_mapped(resource: crate::object::This) {
    age_event(AGE_MAPPED, 1);
    let frame = crate::frame::current();
    with_objects(|o| {
        o.open.entry(resource as usize).or_default().maps.push(frame);
        #[cfg(feature = "diagnostics")]
        if let Some(s) = o.seen.get_mut(&(resource as usize)) {
            s.maps += 1;
        }
    });
}

/// The title unmapped texture `resource`. The last Unmap of the Maps open
/// on it, if one of their locks may have written (any mode but read; an
/// Unmap with no mode, one not made by `tex_unlock`, counts as a write for a
/// texture the title fills), is the event: the texture's memory goes up
/// whole into every host copy of a texture the title fills there (its own,
/// and for the title's object at an address those of the textures views
/// placed at its memory show), ahead of the next submission's lists. Neither
/// Map nor Unmap names what was written (the Scaleform path maps every level
/// as subresource 0), so the whole texture goes, never less than was
/// written. One the host writes or wrote goes into its own host copy if a
/// lock among them stated a mode that may write ([`lock_written`]); with no
/// mode stated it is not uploaded (counted).
pub(crate) fn object_unmapped(resource: crate::object::This) {
    age_event(AGE_UNMAPPED, 1);
    let mode = UNLOCKING.get();
    let flagged = !crate::resource::title_fills(resource);
    let wrote = crate::texture::host_wrote(resource as usize);
    let host_side = flagged || wrote;
    add(UNMAPS_SEEN, 1);
    match mode {
        0 => add(UNMAP_NO_MODE + usize::from(host_side), 1),
        READ_LOCK => add(UNMAP_READ, 1),
        _ => {}
    }
    let written = mode != READ_LOCK;
    age_event(AGE_UNMAP_WRITTEN, u64::from(written));
    let stated = mode != 0 && mode != READ_LOCK;
    let frame = crate::frame::current();
    let last = with_objects(|o| {
        #[cfg(feature = "diagnostics")]
        if let Some(s) = o.seen.get_mut(&(resource as usize)) {
            s.unmaps[match mode {
                READ_LOCK => 0,
                0 => 2,
                _ => 1,
            }] += 1;
        }
        let key = resource as usize;
        match o.open.get_mut(&key) {
            // An Unmap with no Map seen: the last.
            None => Some((written, stated)),
            Some(e) => {
                e.maps.pop();
                e.written |= written;
                e.stated |= stated;
                let w = (e.written, e.stated);
                if e.maps.is_empty() {
                    o.open.remove(&key);
                    Some(w)
                } else if w.0 && !e.recent(frame) {
                    // The Maps left open are older than this one's: kept
                    // by their title (counted), not part of this write.
                    add(UNMAP_KEPT_OPEN, 1);
                    e.written = false;
                    e.stated = false;
                    Some(w)
                } else {
                    None
                }
            }
        }
    });
    let Some((written, stated)) = last else {
        add(UNMAP_NOT_LAST, 1);
        return;
    };
    if !written {
        return;
    }
    if host_side {
        add(UNMAP_HOST, 1);
        if stated {
            lock_written(resource, mode, flagged, wrote);
        }
        return;
    }
    if !crate::resource::evented(resource) {
        add(UNMAP_NOT_EVENTED, 1);
        return;
    }
    age_event(AGE_UNMAP_EVENTED, 1);
    let Some((memory, desc)) = crate::resource::texture_memory(resource) else { return };
    add(UNMAPS_WRITTEN, 1);
    let address = memory as u64;
    let found = if crate::resource::addressed(resource) {
        crate::resource::textures_at(address)
    } else {
        vec![crate::resource::AtAddress {
            resource,
            placed: false,
            desc,
            host: crate::resource::host_copy_made(resource),
        }]
    };
    if feed(address, found, Fill::Unmap, &UNMAP_COUNTS, 0) == 0 {
        add(UNMAP_NO_HOST, 1);
    }
}

/// The last Unmap of texture `resource` after a lock whose mode may write
/// (`mode`, the closing one's), of a texture whose contents are the host's
/// by its flags (`flagged`: target or unordered access) or because a host
/// copy or resolve wrote it (`wrote`). The lock is the title's statement
/// that the texture's memory holds its contents now, whoever wrote it
/// before: the memory goes up whole into the texture's own host copy, ahead
/// of the next submission's lists (`Host::object_send` moves the copy from
/// the state the queue leaves it in to the copy state and back), and from
/// now on a host copy made after such an event is filled from the memory
/// at its making (`crate::resource::follow_locks`). The texture stays the
/// host's otherwise: the host wrote it stays said (a copy into it recorded
/// before this Unmap and submitted after it lands after this upload, as on
/// the console).
///
/// What the layer cannot know: which bytes the lock wrote. Where a GPU
/// writer (a draw, dispatch or host copy) wrote bytes the CPU did not write
/// again, title memory does not hold them and the upload replaces them with
/// what the memory held. Counted with diagnostics as a list that recorded
/// the texture in a write state since its last such upload (a barrier into
/// a write state with no writer behind it counts too), the first named.
/// Depth and multisampled textures are left out
/// ([`crate::resource::lock_excluded`]).
fn lock_written(resource: crate::object::This, mode: u8, flagged: bool, wrote: bool) {
    let Some((memory, desc)) = crate::resource::texture_memory(resource) else { return };
    if let Some(why) = crate::resource::lock_excluded(resource) {
        add(LOCK_EXCLUDED, 1);
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 16 {
            tracing::debug!(
                resource = ?resource,
                shape = %crate::resource::shape(resource),
                mode,
                "texture events: a lock wrote a {why} texture the host writes; not uploaded (left out by design)"
            );
        }
        return;
    }
    let first = crate::resource::follow_locks(resource);
    let address = memory as u64;
    // Recorded before the host copy is looked for: one made from here on is
    // filled from this memory at its making (`object_made`).
    with_objects(|o| {
        let p = o.filled.entry(address).or_default();
        p.fill = Fill::Unmap;
        p.told = true;
    });
    let host = crate::resource::host_copy_made(resource);
    if wrote {
        add(LOCK_OF_HOST_WROTE, 1);
    }
    #[cfg(feature = "diagnostics")]
    let list_wrote = host.as_ref().is_some_and(|h| h.take_list_write());
    #[cfg(not(feature = "diagnostics"))]
    let list_wrote = false;
    if first {
        static NAMED: AtomicU64 = AtomicU64::new(0);
        if NAMED.fetch_add(1, Relaxed) < 64 {
            #[cfg(feature = "diagnostics")]
            let seen = seen(resource);
            #[cfg(not(feature = "diagnostics"))]
            let seen = "(its creation chain: diagnostics builds)";
            tracing::debug!(
                resource = ?resource,
                at = format_args!("{address:#x}"),
                shape = %crate::resource::shape(resource),
                condition = match (flagged, wrote) {
                    (true, true) => "its flags (target or unordered access) and a host copy or resolve into it",
                    (true, false) => "its flags (target or unordered access)",
                    _ => "a host copy or resolve into it (host_wrote)",
                },
                mode,
                host_copy = %host.as_ref().map_or_else(
                    || "none yet (its making fills it)".to_string(),
                    |h| format!("made, in host layouts {:?}", h.layouts())
                ),
                seen = %seen,
                "texture events: the first lock that writes a texture the host writes or wrote: its lock writes go into \
                 its host copy from now on"
            );
        }
    }
    if list_wrote {
        add(LOCK_GPU_WROTE, 1);
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 16 {
            tracing::warn!(
                resource = ?resource,
                shape = %crate::resource::shape(resource),
                host_wrote = wrote,
                mode,
                "texture events: a lock wrote a texture a list recorded in a write state since its last upload at a \
                 lock (or since its host copy was made): what a GPU writer left where the lock did not write is \
                 replaced by title memory's bytes"
            );
        }
    }
    let Some(host) = host else {
        add(LOCK_NO_HOST, 1);
        return;
    };
    let t = crate::resource::AtAddress { resource, placed: false, desc, host: Some(host) };
    feed(address, vec![t], Fill::Unmap, &LOCK_COUNTS, 0);
}

/// The host copy `host` of texture `resource`, whose contents come from the
/// title's events, was just made (`crate::resource` `hosted`, under its
/// lock): it is filled whole from the texture's memory, which holds what
/// its last event left there, ahead of the next submission's lists, and is
/// fed from then on. One the host wrote is left to the host.
pub(crate) fn object_made(resource: crate::object::This, host: &Arc<crate::resource::HostTexture>) {
    if crate::texture::host_wrote(resource as usize) {
        add(MADE_HOST_WROTE, 1);
        return;
    }
    let Some((memory, desc)) = crate::resource::texture_memory(resource) else { return };
    // Until an event of the title's has filled this memory, its making says
    // nothing of when the bytes are complete (seen in a run: streamed textures
    // made for placed views were filled at making and changed some 70 frames
    // later with no event): the copy holds zeros until the first event.
    let Some(from) = with_objects(|o| o.filled.get(&(memory as u64)).filter(|p| p.told).map(|p| p.from)) else {
        return;
    };
    let kind = crate::resource::creation(resource);
    add(OBJECT_MADE + kind.index(), 1);
    let t = crate::resource::AtAddress {
        resource,
        placed: kind == crate::resource::Creation::PlacedView,
        desc,
        host: Some(host.clone()),
    };
    feed(memory as u64, vec![t], Fill::Made, &MADE_COUNTS, from);
}

/// Where one class of event counts its uploads: textures uploaded, their
/// bytes, and textures not uploaded, each two (by kind: a texture placed
/// views show, the title's own object).
/// `host_wrote`: whether a texture the host wrote is uploaded too (a
/// lock's write, [`lock_written`]) rather than left to the host.
struct Counts {
    textures: usize,
    bytes: usize,
    left: usize,
    host_wrote: bool,
}

const VIDEO_COUNTS: Counts =
    Counts { textures: VIDEO_TEXTURES, bytes: VIDEO_BYTES, left: VIDEO_LEFT, host_wrote: false };
const UNMAP_COUNTS: Counts =
    Counts { textures: UNMAP_TEXTURES, bytes: UNMAP_BYTES, left: UNMAP_LEFT, host_wrote: false };
const MADE_COUNTS: Counts = Counts { textures: MADE_TEXTURES, bytes: MADE_BYTES, left: MADE_LEFT, host_wrote: false };
const LOCK_COUNTS: Counts = Counts { textures: LOCK_TEXTURES, bytes: LOCK_BYTES, left: LOCK_LEFT, host_wrote: true };

/// The texture memory at `address` (window B) goes up whole, read once,
/// into the host copy of every texture of `found` (textures the title fills
/// whose memory starts there, each detiled in its own layout), ahead of the
/// next submission's lists ([`take_objects`]):
/// at the event, never deferred. Each host copy uploaded is fed from then
/// on ([`serves`]). Not uploaded (counted by kind): a texture with
/// no host copy (its making fills it), one the host wrote (unless `counts`
/// takes those: a lock's write), one with no
/// console layout, a texture made for placed views that does not take its
/// contents from this memory's events. No event is skipped as a repeat.
/// With `from` above 0 only the levels from `from` of each slice go, and
/// only their runs of the memory are read ([`runs`]; a texture whose slices
/// are not the title's goes whole). The textures uploaded.
///
/// A texture of `found` with no host copy and slots waiting for one
/// (`crate::descriptor` `WAITING`) gets its copy here, once the statement is
/// recorded and with no lock of the objects' held: its making fills it from
/// the statement ([`object_made`]) and notes it made, so the next submission
/// makes those slots and then sends the fill, both ahead of its lists.
fn feed(address: u64, found: Vec<crate::resource::AtAddress>, fill: Fill, counts: &Counts, from: u32) -> usize {
    let mut unmade = Vec::new();
    let uploaded = feed_made(address, found, fill, counts, from, &mut unmade);
    for resource in unmade {
        if crate::resource::host_copy_stated(resource) {
            #[cfg(feature = "diagnostics")]
            crate::descriptor::MAKINGS[crate::descriptor::COPY_AT_STATEMENT].fetch_add(1, Relaxed);
        }
    }
    age_event(AGE_FEED_UPLOADS, uploaded as u64);
    uploaded
}

/// [`feed`] of the textures that have a host copy; `unmade` takes those that
/// have none.
fn feed_made(
    address: u64,
    found: Vec<crate::resource::AtAddress>,
    fill: Fill,
    counts: &Counts,
    from: u32,
    unmade: &mut Vec<crate::object::This>,
) -> usize {
    let mut jobs = Vec::with_capacity(found.len());
    for t in found {
        let kind = usize::from(!t.placed);
        let Some(host) = t.host else {
            add(counts.left + kind, 1);
            unmade.push(t.resource);
            continue;
        };
        if !counts.host_wrote && crate::texture::host_wrote(t.resource as usize)
            || t.placed && !crate::resource::evented(t.resource)
        {
            add(counts.left + kind, 1);
            continue;
        }
        let key = t.resource as usize;
        let known = with_objects(|o| {
            o.fed.get(&key).filter(|f| std::ptr::eq(f.host.as_ptr(), Arc::as_ptr(&host))).map(|f| f.layout.clone())
        });
        let layout = known.or_else(|| {
            let layout = crate::resource::texture_layout(&t.desc)?.planes.first()?.layout.clone();
            if layout.desc.swizzle.xor() {
                return None;
            }
            with_objects(|o| {
                o.fed.insert(key, Fed { host: Arc::downgrade(&host), layout: layout.clone(), footprints: Vec::new() })
            });
            Some(layout)
        });
        let Some(layout) = layout else {
            add(counts.left + kind, 1);
            continue;
        };
        if from >= layout.desc.mips {
            add(counts.left + kind, 1);
            continue;
        }
        // The levels from `from` of each slice, where its slices are the
        // title's; else all of it.
        let (first, runs) = match runs(&layout, from) {
            Some(r) => (from, r),
            None => (0, vec![(0, layout.size)]),
        };
        let cached = with_objects(|o| {
            o.fed.get(&key).and_then(|f| f.footprints.iter().find(|(at, _)| *at == first).map(|(_, f)| f.clone()))
        });
        let footprints = cached.or_else(|| {
            // SAFETY: a live resource.
            let f = Arc::new(footprints(&unsafe { host.texture.GetDesc() }, first, 0)?);
            with_objects(|o| {
                if let Some(fed) = o.fed.get_mut(&key) {
                    fed.footprints.push((first, f.clone()));
                }
            });
            Some(f)
        });
        let Some(footprints) = footprints else {
            add(counts.left + kind, 1);
            continue;
        };
        jobs.push((t.resource, kind, host, layout, footprints, runs));
    }
    if jobs.is_empty() {
        stated(address, fill, from);
        return 0;
    }
    let size = jobs.iter().map(|(_, _, _, layout, _, _)| layout.size as usize).max().unwrap_or(0);
    let runs = union(jobs.iter().flat_map(|(.., runs)| runs.iter().copied()).collect());
    let mut hash = None;
    let mut fed = Vec::with_capacity(jobs.len());
    // Only the diagnostics report uses an object's missing count.
    let ((), _missing) = with_runs(address, size, &runs, Reader::Object, cfg!(feature = "diagnostics"), |tiled| {
        if check_on() {
            hash = Some(hash_runs(tiled, &runs));
        }
        for (resource, kind, host, layout, f, _) in jobs {
            // A host copy fed already that misses an event keeps the last
            // one's contents: counted apart.
            let Some((buffer, offset, data)) = upload_then(f.total, |_| true, |_, cut| cut) else {
                add(if host.fed() { EVENT_LOST } else { counts.left + kind }, 1);
                continue;
            };
            if !crate::texture::detile_into(&layout, &tiled[..layout.size as usize], data, &f.parts) {
                add(NOT_DETILED, 1);
                if host.fed() {
                    add(EVENT_LOST, 1);
                }
                continue;
            }
            let copies = f
                .parts
                .iter()
                .zip(&f.subresources)
                .map(|(p, &sub)| {
                    let mut footprint = p.footprint;
                    footprint.Offset += offset;
                    (sub, footprint)
                })
                .collect();
            add(counts.textures + kind, 1);
            add(counts.bytes + kind, f.total);
            // Queued before the host copy is said fed: a list that finds it
            // fed is submitted after this upload's drain.
            with_queue(|q| q.objects.push(ObjectUpload { host: host.clone(), buffer, copies }));
            fed.push((resource, host));
        }
    });
    let uploaded = fed.len();
    if uploaded == 0 {
        stated(address, fill, from);
        return 0;
    }
    for (_resource, host) in fed {
        if !host.feed() {
            ANY_FED.store(true, Relaxed);
        }
        #[cfg(feature = "diagnostics")]
        {
            let frame = crate::frame::current();
            with_objects(|o| {
                if let Some(s) = o.seen.get_mut(&(_resource as usize)) {
                    s.fills += 1;
                    s.filled = frame;
                    s.missing = _missing;
                }
            });
        }
    }
    let frame = crate::frame::current();
    with_objects(|o| {
        let p = o.filled.entry(address).or_default();
        p.fill = fill;
        p.told |= !matches!(fill, Fill::Made);
        p.from = from;
        p.runs = runs;
        p.events += 1;
        p.size = size;
        p.hash = hash;
        p.frame = frame;
        p.checked = 0;
    });
    uploaded
}

/// Whether an event of the title's has said the memory of texture object
/// `resource` written ([`Filled`] `told`): a host copy made from here on is
/// filled from it ([`object_made`]).
pub(crate) fn object_told(resource: crate::object::This) -> bool {
    crate::resource::texture_memory(resource)
        .is_some_and(|(memory, _)| with_objects(|o| o.filled.get(&(memory as u64)).is_some_and(|p| p.told)))
}

/// An event of the title's (`fill`, from level `from`) said the memory at
/// `address` written and no texture there was uploaded (none has a host
/// copy yet, or none could take it). The statement stands whoever heard it:
/// a host copy made from here on is filled from this memory at its making
/// ([`object_made`]), as after an event that uploaded. A texture the title
/// makes, locks, fills and unlocks before its first use is such a one.
/// Nothing is read, so the check has no hash of this event.
fn stated(address: u64, fill: Fill, from: u32) {
    if matches!(fill, Fill::Made) {
        return;
    }
    let frame = crate::frame::current();
    with_objects(|o| {
        let p = o.filled.entry(address).or_default();
        p.fill = fill;
        p.told = true;
        p.from = from;
        p.runs.clear();
        p.events += 1;
        p.size = 0;
        p.hash = None;
        p.frame = frame;
        p.checked = 0;
    });
}

/// The video player wrote back the set `set` of `player`
/// (`tex_bink_writeback_frame_planes` 0x14532F140, at the end of
/// `tex_bink_decode_frame` after the decode was waited for): `planes` are
/// its present planes, (index in the set, pointer in window A). Each plane
/// is read whole at its window-B address, where the title created its
/// texture, and detiled into upload memory for every title texture there
/// that has a host copy (the title's own object, and the textures placed
/// views of its memory show); the copies go ahead of the next submission's
/// lists ([`take_objects`]). No event is skipped as a repeat.
pub fn video_written(windows: crate::streamed::Windows, player: usize, set: u32, planes: &[(u32, usize)]) {
    let _zone = clancy_tracy::zone!("texture events: video planes written back");
    #[cfg(feature = "diagnostics")]
    let began = std::time::Instant::now();
    add(VIDEO_WRITEBACKS, 1);
    age_event(AGE_VIDEO_WRITEBACK, 1);
    if with_objects(|o| o.last_set.insert(player, set)) == Some(set) {
        add(VIDEO_SAME_SET, 1);
    }
    for &(plane, at) in planes {
        let address = windows.bound(at) as u64;
        video_plane(address, at, plane, set);
    }
    #[cfg(feature = "diagnostics")]
    add(VIDEO_US, began.elapsed().as_micros() as u64);
}

/// One plane of [`video_written`], at window-B `address` (window-A `at`).
fn video_plane(address: u64, at: usize, plane: u32, set: u32) {
    let found = crate::resource::textures_at(address);
    if found.is_empty() {
        add(VIDEO_NO_TEXTURE, 1);
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Relaxed) < 16 {
            tracing::warn!(
                window_b = format_args!("{address:#x}"),
                window_a = format_args!("{at:#x}"),
                plane,
                set,
                object_at_window_a = !crate::resource::textures_at(at as u64).is_empty(),
                "texture events: a video plane written back with no texture the title fills at its address"
            );
        }
        return;
    }
    if feed(address, found, Fill::Video { plane, set }, &VIDEO_COUNTS, 0) > 0 {
        add(VIDEO_PLANES, 1);
    }
}

/// Whether `resource`'s host copy gets its contents at the title's events
/// (it is fed: [`feed`]), asked at a use (`crate::texture::used`).
/// Counted, and with the check its memory is compared, once a frame, with
/// its hash at the address's last event.
#[cfg(feature = "diagnostics")]
pub(crate) fn serves(resource: crate::object::This) -> bool {
    if !ANY_FED.load(Relaxed) || !crate::resource::host_copy_made(resource).is_some_and(|h| h.fed()) {
        return false;
    }
    add(SERVED, 1);
    if check_on() {
        fed_check(resource);
    }
    true
}

/// Fed textures found changed after their event at a use, since the start:
/// video planes, other texture objects.
#[cfg(feature = "diagnostics")]
static CHANGED_ALL: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// The check at a use of a fed texture: its memory now against its hash at
/// the address's last event, at most once a frame per address. A
/// difference is a write after the event with no event after it, as seen
/// by a list recorded now: counted once per change, the first 16 of each
/// kind named. A texture with a Map open is not looked at (counted): its
/// event, the Unmap, is still to come. Of textures other than video planes
/// at most `OBJECT_BYTES` are hashed a frame (the rest counted).
#[cfg(feature = "diagnostics")]
fn fed_check(resource: crate::object::This) {
    const OBJECT_BYTES: u64 = 64 << 20;
    static FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
    static SPENT: AtomicU64 = AtomicU64::new(0);
    let Some((memory, _)) = crate::resource::texture_memory(resource) else { return };
    let address = memory as u64;
    let frame = crate::frame::current();
    if FRAME.swap(frame, Relaxed) != frame {
        SPENT.store(0, Relaxed);
    }
    let Some((size, runs, hash, events, fill)) = with_objects(|o| {
        if o.open.get(&(resource as usize)).is_some_and(|e| e.recent(frame)) {
            add(CHECK_MAPPED, 1);
            return None;
        }
        let p = o.filled.get_mut(&address)?;
        if p.checked == frame {
            return None;
        }
        let video = matches!(p.fill, Fill::Video { .. });
        if !video && SPENT.load(Relaxed) + p.size as u64 > OBJECT_BYTES {
            add(CHECK_OVER, 1);
            return None;
        }
        p.checked = frame;
        let runs = if p.runs.is_empty() { vec![(0, p.size as u64)] } else { p.runs.clone() };
        Some((p.size, runs, p.hash?, p.events, p.fill))
    }) else {
        return;
    };
    let video = matches!(fill, Fill::Video { .. });
    if !video {
        SPENT.fetch_add(size as u64, Relaxed);
    }
    let began = std::time::Instant::now();
    let (now, _) = with_runs(address, size, &runs, Reader::Check, true, |b| hash_runs(b, &runs));
    add(CHECK_BYTES, runs.iter().map(|r| r.1).sum());
    add(if video { VIDEO_CHECKED } else { OBJECT_CHECKED }, 1);
    if now != hash {
        // Counted once per change: the hash now stands for the event's.
        let since = with_objects(|o| {
            let p = o.filled.get_mut(&address)?;
            (p.events == events).then(|| {
                p.hash = Some(now);
                frame.saturating_sub(p.frame)
            })
        });
        if let Some(since) = since {
            add(if video { VIDEO_CHANGED } else { OBJECT_CHANGED }, 1);
            CHANGED_ALL[usize::from(!video)].fetch_add(1, Relaxed);
            static SAID: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
            if SAID[usize::from(!video)].fetch_add(1, Relaxed) < 16 {
                match fill {
                    Fill::Video { plane, set } => tracing::warn!(
                        address = format_args!("{address:#x}"),
                        size,
                        plane,
                        set,
                        frames_since_event = since,
                        "texture events: a video plane changed after its event (its bytes at a use differ from those \
                         its last write-back uploaded, and no write-back came since)"
                    ),
                    _ => tracing::warn!(
                        address = format_args!("{address:#x}"),
                        size,
                        event = ?fill,
                        frames_since_event = since,
                        texture = %crate::resource::describe_at(address, Some(resource)),
                        "texture events: a texture object changed after its event (its bytes at a use differ from \
                         those its last event uploaded, and no event came since: a writer with no event)"
                    ),
                }
            }
        }
    }
    add(CHECK_US, began.elapsed().as_micros() as u64);
}

/// The uploads into title texture objects' host copies that wait (`Host::
/// object_send`, ahead of the submission's lists: their copy takes each
/// texture from the layouts the lists submitted so far left it in and
/// back).
pub(crate) fn take_objects() -> Vec<ObjectUpload> {
    with_queue(|q| std::mem::take(&mut q.objects))
}

/// An upload a drain records.
pub(crate) struct Upload {
    pub(crate) hosted: Arc<Hosted>,
    /// The upload memory and the offset of its bytes, with the shape that
    /// lays them out; none: no copy.
    from: Option<(ID3D12Resource, u64, Arc<Shape>)>,
}
// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Upload {}

impl Upload {
    /// The upload memory it copies from, to hold until its submission
    /// finished.
    pub(crate) fn buffer(&self) -> Option<ID3D12Resource> {
        self.from.as_ref().map(|(buffer, _, _)| buffer.clone())
    }

    /// The upload buffer, and per subresource of the host texture the
    /// footprint of its bytes in it, as an iterator: no `Vec` a upload
    /// in the drain.
    pub(crate) fn copies(
        &self,
    ) -> Option<(&ID3D12Resource, impl Iterator<Item = (u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)> + '_)> {
        let (buffer, offset, shape) = self.from.as_ref()?;
        let f = shape.footprints.get()?.as_ref()?;
        let offset = *offset;
        let copies = f.parts.iter().zip(&f.subresources).map(move |(p, &sub)| {
            let mut footprint = p.footprint;
            footprint.Offset += offset;
            (sub, footprint)
        });
        Some((buffer, copies))
    }
}

/// What a submission puts ahead of its lists ([`take`]).
pub(crate) struct Drained {
    /// Slots showing that texture, whose memory the title released: made
    /// null, if they still show it, once the lists sent by then have
    /// finished ([`linger`]).
    pub(crate) unbind: Vec<(u64, Arc<Hosted>)>,
    pub(crate) uploads: Vec<Upload>,
    pub(crate) mirrors: Vec<u64>,
    /// Slots made again whatever their record (`CLANCY_FILLED_LEVELS`).
    pub(crate) remakes: Vec<u64>,
}

/// Whether a drain under `cap` may read one more waiting upload of
/// `size` bytes, `read` already read this drain: no cap, or the budget
/// not yet spent. The first waiting upload always goes (progress: one
/// larger than the cap must not wait for ever).
#[cfg(test)]
pub(crate) fn drain_cap_allows(cap: u64, read: u64) -> bool {
    cap == 0 || read < cap
}

/// [`drain_cap_allows`] with the cap as an option (V3.8 drain
/// carry): `None` uncapped, `Some(0)` progress-only (the first
/// upload/group still goes), `Some(cap)` as before. Kills the
/// `cap == 0` ambiguity a shared allowance needs.
pub(crate) fn drain_cap_allows_opt(cap: Option<u64>, read: u64) -> bool {
    match cap {
        None => true,
        Some(cap) => read == 0 || read < cap,
    }
}

/// The one urgency tier both drains order by (V3.8): a visible
/// placeholder (first copy on screen) outranks a visible refill,
/// which outranks an invisible first copy, which outranks the
/// rest; anything waiting 32+ frames escalates to the top so
/// nothing starves behind fresh placeholders while driving.
pub(crate) fn urgency_tier(visible: bool, ready: bool, age_frames: u64) -> u8 {
    if age_frames >= 32 {
        return 0;
    }
    match (visible, ready) {
        (true, false) => 0,
        (true, true) => 1,
        (false, false) => 2,
        (false, true) => 3,
    }
}

/// The order a capped drain reads its snapshot's unread uploads under
/// `CLANCY_DRAIN_PRIO` ([`crate::perf_flags::drain_prio`]): those already
/// being read first, FIFO (the drain waits for them in `read_late`, so
/// they are not delayed); then the first waiting one, FIFO, always (the
/// head moves every drain, so a large texture never waits for ever
/// behind newer small ones); then the rest waiting, smallest first,
/// ties FIFO, so the most textures complete inside the cap's budget
/// and the large ones are the deferred ones. Only the snapshot copy is
/// reordered: the queue, mirrors, remakes and unbind are untouched, and
/// who is deferred keeps the cap's semantics (`partition_snapshot`).
fn drain_order<T>(
    items: Vec<T>,
    reading: impl Fn(&T) -> bool,
    size: impl Fn(&T) -> u64,
) -> Vec<T> {
    drain_order_by(items, reading, size)
}

/// [`drain_order`]'s shape under another key for the rest
/// (`CLANCY_DRAIN_DEADLINE` orders by `(deadline, size)`): reading
/// first FIFO, the head waiting always next, then the rest by key,
/// ties FIFO. Only the snapshot copy is reordered either way.
pub(crate) fn drain_order_by<T, K: Ord>(
    items: Vec<T>,
    reading: impl Fn(&T) -> bool,
    key: impl Fn(&T) -> K,
) -> Vec<T> {
    let mut ordered = Vec::with_capacity(items.len());
    let mut waiting = Vec::new();
    for item in items {
        if reading(&item) {
            ordered.push(item);
        } else {
            waiting.push(item);
        }
    }
    let mut waiting = waiting.into_iter();
    if let Some(head) = waiting.next() {
        ordered.push(head);
    }
    let mut rest: Vec<T> = waiting.collect();
    // Stable: equal keys keep FIFO.
    rest.sort_by_key(|item| key(item));
    ordered.extend(rest);
    ordered
}

/// [`drain_order_by`] with the head exception limited (V3.8
/// texevents priority): reading first FIFO as always; the head
/// waiting goes next only when `head_forced` (its tier/age earns
/// it, or it was bypassed enough); otherwise the whole waiting
/// set orders by key, ties FIFO. The mip drain keeps
/// [`drain_order_by`]: its head is per-handle order, not a queue
/// accident.
fn drain_order_keyed<T, K: Ord>(
    items: Vec<T>,
    reading: impl Fn(&T) -> bool,
    key: impl Fn(&T) -> K,
    head_forced: bool,
) -> Vec<T> {
    if head_forced {
        return drain_order_by(items, reading, key);
    }
    let mut ordered = Vec::with_capacity(items.len());
    let mut waiting = Vec::new();
    for item in items {
        if reading(&item) {
            ordered.push(item);
        } else {
            waiting.push(item);
        }
    }
    waiting.sort_by_key(|item| key(item));
    ordered.extend(waiting);
    ordered
}

/// Frames a refill may wait past its event before its deadline
/// (`CLANCY_DRAIN_DEADLINE`): a first copy has no slack, its
/// placeholder is on screen; a refill's texture already shows, so
/// it yields to first copies that arrived up to this many frames
/// after it, and no longer -- an older refill still beats a newer
/// first copy, which is what keeps EDF from starving refills.
const DRAIN_REFILL_SLACK_FRAMES: u64 = 16;

/// The frame an upload queued at `frame` is due by
/// (`CLANCY_DRAIN_DEADLINE`): its event frame for a first copy
/// (`ready` false), [`DRAIN_REFILL_SLACK_FRAMES`] later for a
/// refill. No player speed reaches this layer, so the class is the
/// urgency there is; size breaks the tie in the order itself.
pub(crate) fn upload_deadline(frame: u64, ready: bool) -> u64 {
    frame.saturating_add(if ready { DRAIN_REFILL_SLACK_FRAMES } else { 0 })
}

/// Splits the first `snap` of `items` (a drain's snapshot; what arrived
/// during it, past `snap`, is not this drain's) into those taken and
/// those that stay, order kept in both: a waiting item of the snapshot
/// stays (deferred by the cap), everything else of the snapshot is
/// taken, and arrivals stay behind the deferred. Also the counted bytes
/// of the taken, to give back from the queue's count: what stays keeps
/// its count, arrivals included, however far their read has got.
fn partition_snapshot<T>(
    items: Vec<T>,
    snap: usize,
    waiting: impl Fn(&T) -> bool,
    counted: impl Fn(&T) -> u64,
) -> (Vec<T>, Vec<T>, u64) {
    let mut taken = Vec::new();
    let mut rest = Vec::new();
    let mut taken_counted = 0u64;
    for (i, item) in items.into_iter().enumerate() {
        if i < snap && !waiting(&item) {
            taken_counted += counted(&item);
            taken.push(item);
        } else {
            rest.push(item);
        }
    }
    (taken, rest, taken_counted)
}

/// V3.5 (STR-01): of the first `snap` of `items`, those not blocked
/// are taken and the blocked stay ahead of the arrivals, order kept
/// in both. A capped drain used to hold every mirror/remake/unbind
/// behind one deferred upload; now only the deferred texture's own
/// slots wait.
fn split_blocked<T>(items: &mut Vec<T>, snap: usize, blocked: impl Fn(&T) -> bool) -> Vec<T> {
    let arrivals = items.split_off(snap.min(items.len()));
    let snapshot = std::mem::replace(items, arrivals);
    let (taken, held): (Vec<T>, Vec<T>) = snapshot.into_iter().partition(|item| !blocked(item));
    // Held snapshot items go before the arrivals, as they were.
    let mut rest = held;
    rest.append(items);
    *items = rest;
    taken
}

/// The first `snap` of `items` taken, the arrivals left in place.
fn take_snapshot<T>(items: &mut Vec<T>, snap: usize) -> Vec<T> {
    let arrivals = items.split_off(snap.min(items.len()));
    std::mem::replace(items, arrivals)
}

/// What waits for the submission about to start (`Host::texture_send`):
/// the uploads in event order, those that waited without bytes read and
/// detiled now. None if nothing waits.
///
/// A drain works on a snapshot: what arrives during it waits for the
/// next submission, instead of extending this one (the same deferral as
/// if it had arrived an instant later). Under `CLANCY_DRAIN_CAP_MB`
/// ([`crate::perf_flags::drain_cap_bytes`], default no cap) the waiting
/// uploads past the budget stay queued with the snapshot's
/// mirrors/remakes/unbind -- a mirror made before its texture's copy
/// would show the texture in the copy state -- and go at the drain that
/// empties the queue; uploads already read by the texture thread always
/// go, and one the thread is reading is waited for, as before. With
/// `CLANCY_DRAIN_PRIO=1` as well ([`crate::perf_flags::drain_prio`]) the
/// capped drain reads smallest first ([`drain_order`]): more textures
/// complete inside the budget, the large ones are deferred instead.
/// `CLANCY_DRAIN_DEADLINE=1` ([`crate::perf_flags::drain_deadline`])
/// instead reads earliest-deadline first ([`upload_deadline`]): a
/// first copy before a refill, so the placeholder ends first; it
/// replaces PRIO when both are set, under the same cap/budget.
pub(crate) fn take() -> Option<Drained> {
    let _zone = clancy_tracy::zone!("texture events: take for a submission");
    #[cfg(feature = "diagnostics")]
    {
        static FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
        let frame = crate::frame::current();
        if FRAME.swap(frame, Relaxed) != frame {
            settle(frame);
            check(frame);
            mips::frame();
        }
    }
    // V4.35: the title's stream pressure, sampled once a frame in
    // release for the STREAM_LOG minute line (stage 0; read-only).
    if crate::cardmem::stream_log() {
        static STREAM_FRAME: AtomicU64 = AtomicU64::new(u64::MAX);
        let frame = crate::frame::current();
        if STREAM_FRAME.swap(frame, Relaxed) != frame {
            crate::cardmem::stream_sample_frame();
        }
    }
    #[cfg(feature = "diagnostics")]
    let began = std::time::Instant::now();
    #[cfg(not(feature = "diagnostics"))]
    let began = prep_clock();
    if crate::perf_flags::prep_times() {
        with_queue(|q| {
            prep(11, q.uploads.len() as u64);
            prep(12, q.bytes);
            PREP_MAX[0].fetch_max(q.uploads.len() as u64, Relaxed);
            PREP_MAX[1].fetch_max(q.bytes, Relaxed);
        });
    }
    if crate::mipgap::bytes_on() {
        with_queue(|q| {
            crate::mipgap::set_stage(
                crate::mipgap::Stage::TexQueue,
                q.bytes,
                q.uploads.len() as u64,
            )
        });
    }
    // Every upload that waits has its bytes before it leaves the queue,
    // where a release of its memory still finds it: the drain reads those
    // the texture thread has not reached, and waits for the one it is in.
    if crate::perf_flags::filled_levels() {
        filled_watch();
    }
    let snap = with_queue(|q| (q.uploads.len(), q.mirrors.len(), q.unbind.len(), q.remakes.len()));
    if snap.0 == 0 {
        tex_age_drain_empty(1);
    }
    // V3.8 drain carry: under the shared per-frame allowance the
    // cap/budget are what is left of it (`Some(0)` progress-only);
    // off, the per-drain cap/budget exactly as before.
    let carry = crate::perf_flags::drain_carry();
    let cap_opt: Option<u64> = if carry {
        crate::perf_flags::carry_cap()
    } else {
        match crate::perf_flags::drain_cap_effective() {
            0 => None,
            cap => Some(cap),
        }
    };
    let budget = if carry {
        crate::perf_flags::carry_budget().unwrap_or(std::time::Duration::ZERO)
    } else {
        crate::perf_flags::drain_budget()
    };
    let tex_age = crate::perf_flags::tex_age();
    let drain_stats = crate::perf_flags::drain_stats();
    crate::drain_stats::note_tex_take(cap_opt, snap.0);
    let age_now = crate::frame::current();
    let drain_began = std::time::Instant::now();
    let mut read_bytes = 0u64;
    let mut read_any = false;
    let mut counted_deferral = false;
    let mut deferred_cap_events = 0u64;
    let mut deferred_budget_events = 0u64;
    let (pending, mut mirrors, unbind, mut remakes) = loop {
        let unread: Vec<(u64, Arc<Late>)> = with_queue(|q| {
            let unread = |p: &&Pending| matches!(*p.late.state(), Bytes::Waiting | Bytes::Reading);
            q.uploads[..snap.0.min(q.uploads.len())]
                .iter()
                .filter(unread)
                .map(|p| (p.frame, p.late.clone()))
                .collect()
        });
        // Priority only under a cap or budget: without one the drain
        // reads everything and the FIFO order stands, flags on or off.
        // Deadline replaces smallest-first when both are set: the
        // class (first copy against refill) is the urgency, size
        // only breaks its ties.
        let capped = cap_opt.is_some() || !budget.is_zero();
        // V3.8 texevents priority: tier by visibility (batch lookup,
        // no queue lock held) and the creation stamp; the head is
        // forced only by tier/age or after 4 bypasses.
        let unread = if capped && crate::perf_flags::texevents_prio() {
            let mut addrs: Vec<u64> = unread.iter().map(|(_, late)| late.address).collect();
            addrs.sort_unstable();
            addrs.dedup();
            let visible = expected_handles(&addrs);
            let tier = |frame: u64, late: &Late| {
                urgency_tier(
                    visible.contains_key(&late.address),
                    late.ready_at_creation,
                    age_now.saturating_sub(frame),
                )
            };
            if tex_age && !counted_deferral {
                let reclassified = unread
                    .iter()
                    .filter(|(_, late)| late.ready_at_creation != late.hosted.ready())
                    .count() as u64;
                if reclassified > 0 {
                    TEX_RECLASSIFIED.fetch_add(reclassified, Relaxed);
                }
            }
            let head = unread
                .iter()
                .find(|(_, late)| matches!(*late.state(), Bytes::Waiting));
            let head_forced = match head {
                None => true,
                Some((frame, late)) => {
                    let head_tier = tier(*frame, late);
                    let any_tier0 = unread.iter().any(|(f, l)| {
                        matches!(*l.state(), Bytes::Waiting) && tier(*f, l) == 0
                    });
                    if head_tier <= 1 || !any_tier0 {
                        true
                    } else {
                        // Bypass state for this head (address+frame);
                        // a new head resets it, the fourth bypass
                        // forces the head through.
                        static HEAD_BYPASS: Mutex<(u64, u64, u32)> = Mutex::new((0, 0, 0));
                        let mut state = HEAD_BYPASS.lock().unwrap_or_else(|e| e.into_inner());
                        if state.0 != late.address || state.1 != *frame {
                            *state = (late.address, *frame, 0);
                        }
                        if state.2 >= 4 {
                            *state = (0, 0, 0);
                            true
                        } else {
                            state.2 += 1;
                            if tex_age {
                                TEX_HEAD_BYPASSES.fetch_add(1, Relaxed);
                            }
                            false
                        }
                    }
                }
            };
            drain_order_keyed(
                unread,
                |(_, late)| matches!(*late.state(), Bytes::Reading),
                |(frame, late)| {
                    (
                        tier(*frame, late),
                        upload_deadline(*frame, late.ready_at_creation),
                        late.shape.size as u64,
                    )
                },
                head_forced,
            )
        } else if capped && crate::perf_flags::drain_deadline() {
            drain_order_by(
                unread,
                |(_, late)| matches!(*late.state(), Bytes::Reading),
                |(frame, late)| {
                    (upload_deadline(*frame, late.hosted.ready()), late.shape.size as u64)
                },
            )
        } else if capped && crate::perf_flags::drain_prio() {
            drain_order(
                unread,
                |(_, late)| matches!(*late.state(), Bytes::Reading),
                |(_, late)| late.shape.size as u64,
            )
        } else {
            unread
        };
        for (_, late) in &unread {
            // Past the budget a waiting upload stays for the next drain;
            // one being read is waited for inside `read_late`, as before.
            if matches!(*late.state(), Bytes::Waiting) {
                // V3.8 retry deferral: its texture failed and may
                // still cure; the upload waits whole (not a cap or
                // budget deferral, and it must not spin the loop).
                if late.hosted.make_failed() {
                    continue;
                }
                if !drain_cap_allows_opt(cap_opt, read_bytes) {
                    if drain_stats && !counted_deferral {
                        deferred_cap_events += 1;
                    }
                    if tex_age && !counted_deferral {
                        TEX_DEFERRED_CAP[late.ready_at_creation as usize]
                            .fetch_add(1, Relaxed);
                    }
                    continue;
                }
                // Time budget (CLANCY_DRAIN_BUDGET_MS): past it, waiting
                // uploads stay for the next submission instead of
                // extending this one's hitch. The first waiting upload
                // always goes, so the queue moves every drain.
                if read_any && !budget.is_zero() && drain_began.elapsed() >= budget {
                    if drain_stats && !counted_deferral {
                        deferred_budget_events += 1;
                    }
                    if tex_age && !counted_deferral {
                        TEX_DEFERRED_BUDGET[late.ready_at_creation as usize]
                            .fetch_add(1, Relaxed);
                    }
                    continue;
                }
                read_bytes += late.shape.size as u64;
                read_any = true;
                if tex_age {
                    TEX_READ_IN_DRAIN[0].fetch_add(1, Relaxed);
                    TEX_READ_IN_DRAIN[1].fetch_add(late.shape.size as u64, Relaxed);
                }
            }
            read_late(late, true);
        }
        counted_deferral = true;
        let taken = with_queue(|q| {
            let snap_uploads = snap.0.min(q.uploads.len());
            if q.uploads[..snap_uploads].iter().any(|p| matches!(*p.late.state(), Bytes::Reading)) {
                return None;
            }
            let deferred = q.uploads[..snap_uploads].iter().any(|p| {
                matches!(*p.late.state(), Bytes::Waiting) && !p.late.hosted.make_failed()
            });
            if deferred && cap_opt.is_none() && budget.is_zero() {
                // No cap: a waiting upload the read left waiting is read
                // again, as the drain always did. One deferred only by
                // a failed texture does not spin this loop.
                return None;
            }
            let uploads = std::mem::take(&mut q.uploads);
            // Waiting or Reading stays: one the thread starts reading
            // between the check above and here must not be taken without
            // its copy. Read and Dropped go, as they always did.
            let (pending, rest, taken_counted) = partition_snapshot(
                uploads,
                snap_uploads,
                |p| matches!(*p.late.state(), Bytes::Waiting | Bytes::Reading),
                |p| match &*p.late.state() {
                    Bytes::Read(_, counted) => *counted,
                    _ => 0,
                },
            );
            q.uploads = rest;
            q.bytes = q.bytes.saturating_sub(taken_counted);
            // The oldest upload this drain deferred (`CLANCY_TEX_AGE`):
            // the snapshot's waiting ones head what stays, ahead of the
            // arrivals, in queue order.
            let deferred_oldest = if tex_age {
                q.uploads[..(snap_uploads - pending.len()).min(q.uploads.len())]
                    .iter()
                    .map(|p| age_now.saturating_sub(p.frame))
                    .max()
                    .unwrap_or(0)
            } else {
                0
            };
            // Deferred census (unique snapshot uploads left waiting).
            let deferred_census = if tex_age {
                let left = &q.uploads[..(snap_uploads - pending.len()).min(q.uploads.len())];
                (
                    left.len() as u64,
                    left.iter().map(|p| p.late.shape.size as u64).sum::<u64>(),
                )
            } else {
                (0, 0)
            };
            // Recomputed after the partition: a snapshot upload left
            // behind (deferred, or just started reading) holds its
            // own mirrors/remakes/unbind with it.
            let deferred = pending.len() < snap_uploads;
            // V3.5 (STR-01): deferred uploads hold only their own
            // texture's slots (by dependency address, or the hosted
            // texture for unbind; unknown dependency 0 is held
            // fail-closed). Every other slot goes in this drain, so
            // one large deferred texture no longer starves the
            // descriptors of textures already copied. With the fix
            // off, the old all-or-nothing hold stands.
            let (mirrors, unbind, remakes) = if deferred && crate::perf_flags::drain_hol_fix() {
                let held_n = snap_uploads - pending.len();
                let held: Vec<(u64, usize)> = q.uploads[..held_n.min(q.uploads.len())]
                    .iter()
                    .map(|p| (p.late.address, Arc::as_ptr(&p.late.hosted) as usize))
                    .collect();
                let blocked_dep = |dep: u64| dep == 0 || held.iter().any(|&(at, _)| at == dep);
                let mirrors = split_blocked(&mut q.mirrors, snap.1, |&(_, dep)| blocked_dep(dep))
                    .into_iter().map(|(slot, _)| slot).collect();
                let remakes = split_blocked(&mut q.remakes, snap.3, |&(_, dep)| blocked_dep(dep))
                    .into_iter().map(|(slot, _)| slot).collect();
                let unbind = split_blocked(&mut q.unbind, snap.2, |(_, hosted)| {
                    held.iter().any(|&(_, ptr)| ptr == Arc::as_ptr(hosted) as usize)
                });
                (mirrors, unbind, remakes)
            } else if deferred {
                (Vec::new(), Vec::new(), Vec::new())
            } else {
                (
                    take_snapshot(&mut q.mirrors, snap.1).into_iter().map(|(slot, _)| slot).collect(),
                    take_snapshot(&mut q.unbind, snap.2),
                    take_snapshot(&mut q.remakes, snap.3).into_iter().map(|(slot, _)| slot).collect(),
                )
            };
            if pending.is_empty() && mirrors.is_empty() && unbind.is_empty() && remakes.is_empty() {
                return Some((None, deferred_oldest, deferred_census));
            }
            Some((Some((pending, mirrors, unbind, remakes)), deferred_oldest, deferred_census))
        });
        match taken {
            Some((taken, deferred_oldest, deferred_census)) => {
                if tex_age {
                    if deferred_oldest > 0 {
                        TEX_AGE_DEFERRED_MAX.fetch_max(deferred_oldest, Relaxed);
                    }
                    TEX_DEFERRED_CENSUS[0].fetch_add(deferred_census.0, Relaxed);
                    TEX_DEFERRED_CENSUS[1].fetch_add(deferred_census.1, Relaxed);
                }
                match taken {
                    Some(taken) => break taken,
                    None => {
                        crate::drain_stats::note_tex_done(
                            read_bytes,
                            drain_began.elapsed(),
                            0,
                            deferred_cap_events,
                            deferred_budget_events,
                        );
                        crate::perf_flags::carry_debit(read_bytes, drain_began.elapsed());
                        return None;
                    }
                }
            }
            None => continue,
        }
    };
    add(DRAINS, 1);
    prep(5, 1);
    prep(6, pending.len() as u64);
    prep(7, mirrors.len() as u64);
    prep(8, remakes.len() as u64);
    prep(9, unbind.len() as u64);
    // Mirrors and remakes both remake the current record after the uploads;
    // keep each slot's first request. Usually a handful: a linear scan
    // beats a tree's allocations there; the tree only past 32.
    if mirrors.len() + remakes.len() <= 32 {
        let mut seen: Vec<u64> = Vec::new();
        mirrors.retain(|h| {
            let first = !seen.contains(h);
            if first {
                seen.push(*h);
            }
            first
        });
        remakes.retain(|h| {
            let first = !seen.contains(h);
            if first {
                seen.push(*h);
            }
            first
        });
    } else {
        let mut seen = BTreeSet::new();
        mirrors.retain(|h| seen.insert(*h));
        remakes.retain(|h| seen.insert(*h));
    }
    let mut uploads = Vec::with_capacity(pending.len());
    #[cfg(feature = "diagnostics")]
    let now = crate::frame::current();
    for p in pending {
        let late = p.late;
        late.hosted.queued.fetch_sub(1, Relaxed);
        #[cfg(feature = "diagnostics")]
        waited(now.saturating_sub(p.frame), late.hosted.ready());
        if tex_age {
            tex_age_record_subs(
                age_now.saturating_sub(p.frame),
                late.hosted.ready(),
                late.shape.size as u64,
                (p.sub > 0).then(|| crate::host::started().saturating_sub(p.sub)),
            );
        }
        let from = match std::mem::replace(&mut *late.state(), Bytes::Dropped) {
            Bytes::Read(Some((buffer, offset)), _) => Some((buffer, offset, late.shape.clone())),
            _ => None,
        };
        if let Some((_, _, shape)) = &from
            && let Some(Some(f)) = shape.footprints.get()
        {
            add(COPIES, f.parts.len() as u64);
            prep(15, f.parts.len() as u64);
        }
        uploads.push(Upload { hosted: late.hosted.clone(), from });
    }
    #[cfg(feature = "diagnostics")]
    add(DRAIN_US, began.elapsed().as_micros() as u64);
    #[cfg(feature = "diagnostics")]
    prep_us(10, Some(began));
    #[cfg(not(feature = "diagnostics"))]
    prep_us(10, began);
    // The adaptive drain cap's sample (`CLANCY_DRAIN_CAP_ADAPTIVE`):
    // how long this drain spent reading, for the next one's cap.
    crate::drain_stats::note_tex_done(
        read_bytes,
        drain_began.elapsed(),
        uploads.len(),
        deferred_cap_events,
        deferred_budget_events,
    );
    crate::perf_flags::note_drain_sample(drain_began.elapsed(), read_bytes);
    crate::perf_flags::carry_debit(read_bytes, drain_began.elapsed());
    Some(Drained { unbind, uploads, mirrors, remakes })
}

/// The host state of the registry's textures after a drain.
pub(crate) fn shader_read() -> D3D12_RESOURCE_STATES {
    SHADER_READ
}

/// Diagnostics builds check: the bytes of every entry are hashed at its
/// upload and again, round robin, at the first drain of each frame.
const fn check_on() -> bool {
    cfg!(feature = "diagnostics")
}

/// The check's part of a frame: up to `CHECK_BYTES_A_FRAME` of entries'
/// bytes hashed again, each compared with its hash at its upload. A change
/// is followed ([`follow`]): a later event at the entry's address settles
/// it (a creation view written before its bytes, which the swap-in's view
/// supersedes); one with none is a class with no event.
#[cfg(feature = "diagnostics")]
fn check(frame: u64) {
    let _zone = clancy_tracy::zone!("texture events: check");
    const CHECK_BYTES_A_FRAME: usize = 64 << 20;
    if !check_on() {
        return;
    }
    let batch: Vec<(u64, Arc<Shape>, blake3::Hash, u64)> = with_registry(|r| {
        let mut batch = Vec::new();
        let mut sum = 0;
        let cursor = r.cursor;
        let mut last = None;
        for (&a, e) in r.entries.range(cursor..).chain(r.entries.range(..cursor)) {
            if sum >= CHECK_BYTES_A_FRAME {
                break;
            }
            last = Some(a);
            if let Some(hash) = e.hash {
                sum += e.shape.size;
                batch.push((a, e.shape.clone(), hash, e.serial));
            }
        }
        r.cursor = last.map_or(0, |a| a + 1);
        batch
    });
    let began = std::time::Instant::now();
    for (address, shape, hash, serial) in batch {
        let (now, _) = with_runs(address, shape.size, &shape.runs, Reader::Check, true, |b| hash_runs(b, &shape.runs));
        add(CHECK_BYTES, shape.runs.iter().map(|r| r.1).sum());
        if now == hash {
            continue;
        }
        with_registry(|r| {
            if let Some(e) = r.entries.get_mut(&address)
                && e.serial == serial
            {
                e.hash = Some(now);
                let seen = format!("changed {} frames after its event", frame.saturating_sub(e.frame));
                follow(CHANGED, (address, serial), None, frame, seen);
            }
        });
    }
    add(CHECK_US, began.elapsed().as_micros() as u64);
}

/// What an entry is doubted for: its bytes changed after its event (the
/// check), an event named memory it holds, a write of ours landed in it,
/// the levels it shows were not all there at its read.
#[cfg(feature = "diagnostics")]
const CHANGED: usize = 0;
#[cfg(feature = "diagnostics")]
const OVERLAP: usize = 1;
#[cfg(feature = "diagnostics")]
const OWN_WRITE: usize = 2;
#[cfg(feature = "diagnostics")]
const NOT_THERE: usize = 3;
#[cfg(feature = "diagnostics")]
const DOUBTS: usize = 4;

/// Frames a doubt is followed before it is said to stand: no later event
/// came at the entry's address (or, for an overlap, at either entry's).
#[cfg(feature = "diagnostics")]
const WAIT: u64 = 120;

/// A doubt about an entry (address, the number of its event), and for an
/// overlap the other entry; the frame it was found in and what was seen.
#[cfg(feature = "diagnostics")]
struct Doubt {
    kind: usize,
    entry: (u64, u64),
    other: Option<(u64, u64)>,
    found: u64,
    seen: String,
}

#[cfg(feature = "diagnostics")]
#[derive(Default)]
struct Doubts {
    open: Vec<Doubt>,
    /// The open ones and those found standing: a doubt is followed once.
    known: std::collections::HashSet<(usize, (u64, u64), Option<(u64, u64)>)>,
}

#[cfg(feature = "diagnostics")]
static DOUBTED: Mutex<Option<Doubts>> = Mutex::new(None);

/// Since the start, per kind of doubt: found, settled by a later event at
/// the address, settled by the entry leaving (a release), standing after
/// [`WAIT`] frames, not followed (over the bound); the most frames a
/// settled one took.
#[cfg(feature = "diagnostics")]
static FOLLOWED: [[AtomicU64; 7]; DOUBTS] = [const { [const { AtomicU64::new(0) }; 7] }; DOUBTS];
#[cfg(feature = "diagnostics")]
const FOUND: usize = 0;
#[cfg(feature = "diagnostics")]
const SUPERSEDED: usize = 1;
#[cfg(feature = "diagnostics")]
const LEFT: usize = 2;
#[cfg(feature = "diagnostics")]
const STANDING: usize = 3;
#[cfg(feature = "diagnostics")]
const UNFOLLOWED: usize = 4;
#[cfg(feature = "diagnostics")]
const LONGEST: usize = 5;
/// The frames the settled ones took, summed.
#[cfg(feature = "diagnostics")]
const TOOK: usize = 6;

/// Doubts followed at once, at most.
#[cfg(feature = "diagnostics")]
const OPEN_BOUND: usize = 1 << 16;

/// Follows a doubt about `entry` (and `other`) found in `frame`. Called
/// with the registry's lock held.
#[cfg(feature = "diagnostics")]
fn follow(kind: usize, entry: (u64, u64), other: Option<(u64, u64)>, found: u64, seen: String) {
    let mut d = DOUBTED.lock().unwrap_or_else(|e| e.into_inner());
    let d = d.get_or_insert_with(Doubts::default);
    if !d.known.insert((kind, entry, other)) {
        return;
    }
    FOLLOWED[kind][FOUND].fetch_add(1, Relaxed);
    if d.open.len() >= OPEN_BOUND {
        d.known.remove(&(kind, entry, other));
        FOLLOWED[kind][UNFOLLOWED].fetch_add(1, Relaxed);
        return;
    }
    d.open.push(Doubt { kind, entry, other, found, seen });
}

/// How an entry stands against a doubt about its event `serial`: still
/// that event's (`None`), or settled: by a later event at its address
/// (true), by leaving the registry (false).
#[cfg(feature = "diagnostics")]
fn settled(r: &Registry, (address, serial): (u64, u64)) -> Option<bool> {
    match r.entries.get(&address) {
        Some(e) if e.serial == serial => None,
        Some(_) => Some(true),
        None => Some(false),
    }
}

/// An entry as a log line says it.
#[cfg(feature = "diagnostics")]
fn described(r: &Registry, address: u64, frame: u64) -> String {
    const KINDS: [&str; 4] = ["new address", "same address other levels", "same address another texture", "same texture again"];
    match r.entries.get(&address) {
        Some(e) => format!(
            "{address:#x}+{:#x} (read {:#x}) first level {} of {}, by a {} event {} frames ago (the title's return \
             chain {}), description {:x?}",
            e.shape.len,
            e.shape.size,
            e.first,
            e.shape.layout.desc.mips,
            KINDS[e.kind],
            frame.saturating_sub(e.frame),
            crate::writers::chain_text(&e.chain),
            e.key,
        ),
        None => format!("{address:#x} (no entry)"),
    }
}

/// Settles the doubts a later event or a release answered, and says the
/// first that stood for [`WAIT`] frames.
#[cfg(feature = "diagnostics")]
fn settle(frame: u64) {
    let _zone = clancy_tracy::zone!("texture events: settle");
    const SAID_BOUND: u64 = 32;
    static SAID: [AtomicU64; DOUBTS] = [const { AtomicU64::new(0) }; DOUBTS];
    let open = {
        let mut d = DOUBTED.lock().unwrap_or_else(|e| e.into_inner());
        match d.as_mut() {
            Some(d) if !d.open.is_empty() => std::mem::take(&mut d.open),
            _ => return,
        }
    };
    with_registry(|r| {
        let mut kept = Vec::with_capacity(open.len());
        let mut done = Vec::new();
        for doubt in open {
            let answer = match doubt.other {
                // An overlap stands while both entries are there and their
                // ranges meet, whatever events came at their addresses (the
                // same view written again leaves it as it was).
                Some(other) if doubt.kind == OVERLAP => {
                    let range = |a: u64| r.entries.get(&a).map(|e| (a, a + e.shape.len.max(1)));
                    match (range(doubt.entry.0), range(other.0)) {
                        (Some(a), Some(b)) => (a.1 <= b.0 || b.1 <= a.0).then_some(true),
                        _ => Some(false),
                    }
                }
                _ => settled(r, doubt.entry),
            };
            let took = frame.saturating_sub(doubt.found);
            let count = &FOLLOWED[doubt.kind];
            match answer {
                Some(superseded) => {
                    count[if superseded { SUPERSEDED } else { LEFT }].fetch_add(1, Relaxed);
                    count[LONGEST].fetch_max(took, Relaxed);
                    count[TOOK].fetch_add(took, Relaxed);
                    done.push((doubt.kind, doubt.entry, doubt.other));
                }
                None if took >= WAIT => {
                    count[STANDING].fetch_add(1, Relaxed);
                    if SAID[doubt.kind].fetch_add(1, Relaxed) < SAID_BOUND {
                        let what = [
                            "an entry's bytes changed after its event and no later event came at its address (a class \
                             with no event)",
                            "an event named memory an entry of another start holds and neither has had a later event \
                             or left (a release with no event, or shown ranges that overlap)",
                            "a write of ours landed in an entry's range and it has had no later event (a level shown \
                             before its bytes, or a release with no event)",
                            "the levels an entry shows were not all there at its read and it has had no later event \
                             or release (zeros shown where the bytes were missing)",
                        ][doubt.kind];
                        tracing::warn!(
                            entry = %described(r, doubt.entry.0, frame),
                            other = %doubt.other.map_or(String::new(), |(a, _)| described(r, a, frame)),
                            seen = %doubt.seen,
                            frames_since_found = took,
                            "texture events: {what}, {WAIT} frames on"
                        );
                    }
                }
                None => kept.push(doubt),
            }
        }
        let mut d = DOUBTED.lock().unwrap_or_else(|e| e.into_inner());
        let d = d.get_or_insert_with(Doubts::default);
        for key in done {
            d.known.remove(&key);
        }
        // (Found during the settling: after the ones kept.)
        kept.append(&mut d.open);
        d.open = kept;
    });
}

// Per-frame counts (diagnostics builds).
#[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
mod at {
    /// Four, by [`super::NEW`] and the others.
    pub(super) const EVENTS: usize = 0;
    pub(super) const LEFT_HOST_WRITTEN: usize = 4;
    pub(super) const LEFT_CREATED: usize = 5;
    pub(super) const NO_LAYOUT: usize = 6;
    pub(super) const REFUSED: usize = 7;
    pub(super) const BYTES_AT_EVENT: usize = 8;
    pub(super) const BYTES_AT_DRAIN: usize = 9;
    pub(super) const DEFERRED: usize = 10;
    /// Reads of an entry (at its event or the drain) with bytes of its
    /// shown levels not there, and those bytes.
    pub(super) const MISSING_READS: usize = 11;
    pub(super) const NOT_DETILED: usize = 12;
    pub(super) const DRAINS: usize = 13;
    pub(super) const COPIES: usize = 14;
    pub(super) const NO_TEXTURE_OTHER: usize = 15;
    pub(super) const NO_TEXTURE_NONE: usize = 16;
    pub(super) const CLAMPED: usize = 17;
    pub(super) const OVERLAPS: usize = 18;
    pub(super) const OWN_WRITES: usize = 19;
    pub(super) const RELEASES: usize = 20;
    pub(super) const UNMAPS: usize = 21;
    pub(super) const REMOVED: usize = 22;
    pub(super) const OVERLAP_LEFT: usize = 23;
    pub(super) const DROPPED: usize = 24;
    pub(super) const NULLED: usize = 25;
    pub(super) const CHECK_BYTES: usize = 26;
    pub(super) const EVENT_US: usize = 27;
    pub(super) const DRAIN_US: usize = 28;
    pub(super) const CHECK_US: usize = 29;
    pub(super) const NO_MEMORY: usize = 30;
    /// Records of a mip handle with no texture yet (made null); releases of
    /// mip handles.
    pub(super) const CREATION_NULL: usize = 34;
    pub(super) const HANDLE_RELEASES: usize = 35;
    pub(super) const VIDEO_WRITEBACKS: usize = 39;
    pub(super) const VIDEO_SAME_SET: usize = 40;
    pub(super) const VIDEO_PLANES: usize = 41;
    /// Two each: textures placed views show, the title's own objects.
    pub(super) const VIDEO_TEXTURES: usize = 42;
    pub(super) const VIDEO_BYTES: usize = 44;
    pub(super) const VIDEO_LEFT: usize = 46;
    pub(super) const VIDEO_NO_TEXTURE: usize = 48;
    pub(super) const VIDEO_SKIP_NO_TEXTURES: usize = 49;
    pub(super) const VIDEO_SKIP_NOT_PLAYING: usize = 50;
    pub(super) const VIDEO_SKIP_SET: usize = 51;
    /// Uses of any fed host copy.
    pub(super) const SERVED: usize = 52;
    pub(super) const VIDEO_US: usize = 53;
    pub(super) const VIDEO_CHECKED: usize = 54;
    pub(super) const VIDEO_CHANGED: usize = 55;
    /// Four each, by `crate::resource::Creation`: texture objects the title
    /// fills created, host copies made with an upload.
    pub(super) const OBJECT_CREATED: usize = 56;
    pub(super) const OBJECT_MADE: usize = 60;
    /// Two each, as the video ones.
    pub(super) const MADE_TEXTURES: usize = 64;
    pub(super) const MADE_BYTES: usize = 66;
    pub(super) const MADE_LEFT: usize = 68;
    pub(super) const MADE_HOST_WROTE: usize = 70;
    pub(super) const UNMAPS_SEEN: usize = 71;
    pub(super) const UNMAP_READ: usize = 72;
    /// Two: of title-filled textures, of textures the host writes or wrote.
    pub(super) const UNMAP_NO_MODE: usize = 73;
    pub(super) const UNMAP_NOT_LAST: usize = 75;
    pub(super) const UNMAP_HOST: usize = 76;
    pub(super) const UNMAP_NOT_EVENTED: usize = 77;
    pub(super) const UNMAPS_WRITTEN: usize = 78;
    pub(super) const UNMAP_NO_HOST: usize = 79;
    /// Two each, as the video ones.
    pub(super) const UNMAP_TEXTURES: usize = 80;
    pub(super) const UNMAP_BYTES: usize = 82;
    pub(super) const UNMAP_LEFT: usize = 84;
    pub(super) const OBJECT_CHECKED: usize = 86;
    pub(super) const OBJECT_CHANGED: usize = 87;
    pub(super) const CHECK_MAPPED: usize = 88;
    pub(super) const CHECK_OVER: usize = 89;
    pub(super) const UNMAP_KEPT_OPEN: usize = 90;
    /// Events a fed host copy missed (no upload memory, not detiled).
    pub(super) const EVENT_LOST: usize = 91;
    /// Mip handles' textures (`super::handle_shows`): exchanged while no
    /// drain had sent them, so waiting behind the handle's entry; made the
    /// entry by the drain that sent them (`super::handle_sent`); passed
    /// over, never the entry (a later one made it first); makings judged on
    /// the entry's texture while one waited.
    pub(super) const HANDLE_WAITED: usize = 92;
    pub(super) const HANDLE_SENT: usize = 93;
    pub(super) const HANDLE_PASSED: usize = 94;
    pub(super) const HANDLE_MADE_WAITING: usize = 95;
    /// Makings of a volume's view judged the same texture at another
    /// residency (`super::same_texture`, `super::same_but_place`).
    pub(super) const VOLUME_SAME: usize = 96;
    /// Two each, as the video ones (of them only the title's objects): a
    /// lock's write of a texture the host writes or wrote, uploaded into its
    /// own host copy ([`super::lock_written`]).
    pub(super) const LOCK_TEXTURES: usize = 107;
    pub(super) const LOCK_BYTES: usize = 109;
    pub(super) const LOCK_LEFT: usize = 111;
    /// Of those Unmaps: with no host copy yet (its making fills it); of a
    /// depth or multisampled texture (left out); of a texture the host
    /// wrote by a copy or resolve; of a texture a GPU writer also wrote.
    pub(super) const LOCK_NO_HOST: usize = 113;
    pub(super) const LOCK_EXCLUDED: usize = 114;
    pub(super) const LOCK_OF_HOST_WROTE: usize = 115;
    pub(super) const LOCK_GPU_WROTE: usize = 116;
    /// Six each, by what the slot showed (`super::SHOWED_SAME` and the
    /// others): host slots made from a record of the registry (once each);
    /// writes (makings, and holds begun) that came while a list that may run
    /// before the new texture's copy was unfinished; of the same, those that
    /// came with the copy not sent and nothing running on the card.
    pub(super) const SLOT_MADE: usize = 117;
    pub(super) const EXPOSED: usize = 123;
    pub(super) const IDLE: usize = 129;
    /// Holds: renewed for a later texture; flips; their submissions and
    /// frames held, summed; six ways given up (`super::GAVE_UP_NOTHING`
    /// and the others); binds that found their slot held (the old texture
    /// shown, the record naming the new); microseconds of the drain's
    /// makings of due slots.
    pub(super) const HELD_NEWER: usize = 135;
    pub(super) const FLIPS: usize = 136;
    pub(super) const HELD_SUBMISSIONS: usize = 137;
    pub(super) const HELD_FRAMES: usize = 138;
    pub(super) const GIVEN_UP: usize = 139;
    pub(super) const HELD_BINDS: usize = 145;
    pub(super) const FLIP_US: usize = 146;
    /// Slots showing a texture whose memory the title released
    /// (`super::linger`): kept on it at the drain; made from a record with
    /// a texture while they showed it, at once and (the next) held on it;
    /// left on it by a record with no texture yet.
    pub(super) const LINGER_BEGUN: usize = 155;
    pub(super) const LINGER_MADE: usize = 156;
    pub(super) const LINGER_KEPT: usize = 158;
    /// Four, by `super::Reader`: pieces of title memory [`super::with_runs`]
    /// found not all there.
    pub(super) const UNREADABLE: usize = 147;
    pub(super) const MISSING_BYTES: usize = 151;
    /// Reads of an upload's bytes thrown away: their memory was released
    /// while they were read.
    pub(super) const READ_RELEASED: usize = 152;
    /// Microseconds the texture thread, and the drains, read and detiled.
    pub(super) const LATE_US: usize = 153;
    pub(super) const DRAIN_READ_US: usize = 154;
    /// Slots the title freed (`super::slot_freed`) while they showed a
    /// texture of the registry or a released one; of slots freed, those
    /// held then.
    pub(super) const FREED_SHOWING: usize = 159;
    pub(super) const FREED_HELD: usize = 160;
    /// Freed slots held on what they showed (`super::freed_held`): holds
    /// begun; freed again while held (must be 0); ended with the slot made
    /// from its record (null) as `crate::slotfree` gave it back, and their
    /// submissions and frames from the free, summed; ended by a view
    /// written there while the pool did not have the slot (must be 0);
    /// binds that found their slot so held.
    pub(super) const FREED_BEGUN: usize = 161;
    pub(super) const FREED_RENEWED: usize = 162;
    pub(super) const FREED_ENDED: usize = 163;
    pub(super) const FREED_SUBMISSIONS: usize = 164;
    pub(super) const FREED_FRAMES: usize = 165;
    pub(super) const FREED_WRITTEN: usize = 166;
    pub(super) const FREED_BINDS: usize = 168;
    /// Of the slots made null at the end of a linger, those whose record
    /// names a mip handle the registry has a texture for (`super::nulled_naming`).
    pub(super) const NULLED_NAMING: usize = 169;
    pub(super) const COUNTS: usize = 170;
}
use at::*;

static FRAME: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

#[inline]
fn add(i: usize, n: u64) {
    #[cfg(feature = "diagnostics")]
    FRAME[i].fetch_add(n, Relaxed);
    #[cfg(not(feature = "diagnostics"))]
    let _ = (i, n, &FRAME);
}

/// A slot showing a released texture was made null (`Host::texture_send`).
pub(crate) fn nulled() {
    add(NULLED, 1);
}

/// Diagnostics: a slot showing a released texture is made null at the end
/// of its linger, its record naming `view` (`crate::descriptor::host`
/// `HostHeap::unmake_shown`); counted if that is a view of a mip handle the
/// registry has a texture of its description for. Must be none: a making
/// notes the slot under the handle's texture as it judges it ([`hold`]), so
/// the slot lingers only after the handle's release, and a released
/// handle's index comes back under another generation (`crate::mips`).
#[cfg(feature = "diagnostics")]
pub(crate) fn nulled_naming(view: Option<&View>) {
    if let Some(view) = view
        && let View::Placed(false, _, desc) = view
        && crate::mips::is_handle(address(desc))
        && peek_ready(view).is_some()
    {
        add(NULLED_NAMING, 1);
    }
}

/// The frame lines.
#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    mips::report(frames);
    waits_report(frames);
    crate::texlevels::report(frames);
    let c: [u64; COUNTS] = std::array::from_fn(|i| FRAME[i].swap(0, Relaxed));
    let per = |i: usize| c[i] as f64 / frames;
    let mb = |i: usize| c[i] as f64 / 1e6 / frames;
    let (entries, slots) = with_registry(|r| (r.entries.len(), r.by_handle.len()));
    let (waiting, mb_waiting) = with_queue(|q| (q.uploads.len(), q.bytes as f64 / 1e6));
    tracing::debug!(
        "  texture events per frame, placed views: new address {:.1}, same address other \
         levels {:.1}, same address another texture {:.1}, same texture again {:.1}; read and detiled {:.2} MB by the \
         texture thread in {:.2} ms, {:.2} MB by a drain in {:.2} ms ({:.1} uploads a drain reached first or over \
         the upload bound), {:.2} reads thrown away (their memory released meanwhile); {:.2} ms in events; left to \
         the texture object at their address: {:.1} of a texture the host writes, {:.1} of a resource object's memory; no \
         console layout {:.2}, host texture refused {:.2}, not detiled {:.2}; reads of pieces not all there: an entry's \
         by the texture thread {:.2}, by a drain {:.2}, a texture object's host copy's {:.2}, the check's {:.2}; entries read \
         with bytes of their shown levels not there {:.2}, {:.3} MB of them (zeros shown until a later event: \
         followed, the line \"texture events followed\"); views of no \
         memory (address 0: a mip slot's texture before its first levels), no entry, their slots null {:.2}",
        per(EVENTS + NEW),
        per(EVENTS + LEVELS),
        per(EVENTS + OTHER),
        per(EVENTS + AGAIN),
        mb(BYTES_AT_EVENT),
        c[LATE_US] as f64 / 1e3 / frames,
        mb(BYTES_AT_DRAIN),
        c[DRAIN_READ_US] as f64 / 1e3 / frames,
        per(DEFERRED),
        per(READ_RELEASED),
        c[EVENT_US] as f64 / 1e3 / frames,
        per(LEFT_HOST_WRITTEN),
        per(LEFT_CREATED),
        per(NO_LAYOUT),
        per(REFUSED),
        per(NOT_DETILED),
        per(UNREADABLE),
        per(UNREADABLE + 1),
        per(UNREADABLE + 2),
        per(UNREADABLE + 3),
        per(MISSING_READS),
        mb(MISSING_BYTES),
        per(NO_MEMORY),
    );
    tracing::debug!(
        "  texture events per frame: drains {:.2} ({:.1} subresource copies, {:.2} ms); records made with no host \
         texture: another description {:.1}, no entry {:.1} (expected 0 in a settled frame), a mip handle with no \
         texture yet (its creation view) {:.1} (null by design, not counted with them); views of another first level, clamped to the levels held \
         {:.1}; events naming memory an entry of another start holds {:.2}, writes of ours into an entry's range \
         {:.2} (each followed: the line \"texture events followed\")",
        per(DRAINS),
        per(COPIES),
        c[DRAIN_US] as f64 / 1e3 / frames,
        per(NO_TEXTURE_OTHER),
        per(NO_TEXTURE_NONE),
        per(CREATION_NULL),
        per(CLAMPED),
        per(OVERLAPS),
        per(OWN_WRITES),
    );
    let by = |at: usize, n: usize| (0..n).map(|i| format!("{:.1}", per(at + i))).collect::<Vec<_>>().join("/");
    let flips = c[FLIPS].max(1) as f64;
    let most = HELD_MOST.each_ref().map(|n| n.swap(0, Relaxed));
    tracing::debug!(
        "  texture events per frame, host slots made from a record of the registry (by what the slot showed: the \
         same texture/nothing/a texture, the record copied into the slot/another texture/the same texture in place, \
         at other levels or the same (dropped and loaded again)/at another address, at other levels or the same (a \
         fresh range's swap-in)): {}; of them and of the holds begun, written while a list that may run \
         before the new texture's copy was unfinished (the copy not sent, or sent behind a submission not finished: \
         a list could read the texture unfilled; the exposure without holds; the last two are held): {}; written \
         with the copy not sent and nothing running on the card (no list could read it early; the last two held all \
         the same): {}; holds begun again for a later texture {:.2}; \
         flips {:.1}, held for {:.1} submissions (the most {}) and {:.2} frames (the most {}) on average; binds that \
         found their slot held (the old texture shown, the record naming the new) {:.1}; given up: the slot made \
         null (its old texture released; made from its record then) {:.2}, its record copied or of another texture \
         now {:.2}, of a view not the registry's {:.2}, the texture left the registry {:.2}, its record written back \
         to the view shown {:.2}, nothing made at the drain {:.2} (expected 0); held now {}; {:.3} ms of the drain's \
         makings of due slots",
        by(SLOT_MADE, SHOWED),
        by(EXPOSED, SHOWED),
        by(IDLE, SHOWED),
        per(HELD_NEWER),
        per(FLIPS),
        c[HELD_SUBMISSIONS] as f64 / flips,
        most[0],
        c[HELD_FRAMES] as f64 / flips,
        most[1],
        per(HELD_BINDS),
        per(GIVEN_UP + GAVE_UP_NOTHING),
        per(GIVEN_UP + GAVE_UP_OTHER),
        per(GIVEN_UP + GAVE_UP_OTHER_VIEW),
        per(GIVEN_UP + GAVE_UP_NO_TEXTURE),
        per(GIVEN_UP + GAVE_UP_REVERTED),
        per(GIVEN_UP + GAVE_UP_NOT_MADE),
        HOLDING.load(Relaxed),
        c[FLIP_US] as f64 / 1e3 / frames,
    );
    let handles_waiting = with_registry(|r| r.waiting.values().map(Vec::len).sum::<usize>());
    tracing::debug!(
        "  texture events per frame, mip handles' textures exchanged before any drain sent them (waiting behind the \
         handle's entry, which makings show until the drain that sends them) {:.2}: made the entry by that drain \
         {:.2}, passed over for a later one {:.2}; makings judged on the entry while one waited {:.2}; waiting now \
         {handles_waiting}; makings of a volume's view judged the same texture at another residency {:.2}",
        per(HANDLE_WAITED),
        per(HANDLE_SENT),
        per(HANDLE_PASSED),
        per(HANDLE_MADE_WAITING),
        per(VOLUME_SAME),
    );
    tracing::debug!(
        "  texture events per frame, slots showing a texture whose memory the title released (the console's slot \
         names it until the title writes the slot): kept on it at the drain {:.2}; made from a record with a texture \
         while they showed it: at once (another texture) {:.2}, held on it until the new copy runs first (the same \
         texture) {:.2}; left on it by a record with no texture yet {:.2}; made null once the lists sent by then \
         had finished and two frames gone by {:.2}, of them with a record naming a mip handle the registry has a \
         texture for {:.2} (expected 0); showing one now {}",
        per(LINGER_BEGUN),
        per(LINGER_MADE),
        per(LINGER_MADE + 1),
        per(LINGER_KEPT),
        per(NULLED),
        per(NULLED_NAMING),
        LINGERING.load(Relaxed),
    );
    let ended = c[FREED_ENDED].max(1) as f64;
    let freed_most = FREED_MOST.each_ref().map(|n| n.swap(0, Relaxed));
    let freed_held_now = freed().len();
    tracing::debug!(
        "  texture events per frame, view slots the title freed while they showed a texture of the registry or a \
         released one (shown nothing of it from there on: the next record there is another view's) {:.2}; slots \
         freed while held on their old texture for a record (among the holds given up for a view not the \
         registry's) {:.2}; freed slots kept on what they showed until the title's pool has them back: begun \
         {:.2}, freed again while held {:.2} (expected 0), ended made null as the slot went back to the pool {:.2}, \
         held for {:.1} submissions (the most {}) and {:.2} frames (the most {}) on average; ended by a view \
         written there while held {:.2} (expected 0); binds that found their slot so held (the old texture shown) \
         {:.2}; held now {freed_held_now}",
        per(FREED_SHOWING),
        per(FREED_HELD),
        per(FREED_BEGUN),
        per(FREED_RENEWED),
        per(FREED_ENDED),
        c[FREED_SUBMISSIONS] as f64 / ended,
        freed_most[0],
        c[FREED_FRAMES] as f64 / ended,
        freed_most[1],
        per(FREED_WRITTEN),
        per(FREED_BINDS),
    );
    let three = |a: &[AtomicU64; 3]| format!("{}/{}/{}", a[0].load(Relaxed), a[1].load(Relaxed), a[2].load(Relaxed));
    let kinds = |a: &[AtomicU64; 4]| a.iter().map(|n| n.load(Relaxed).to_string()).collect::<Vec<_>>().join("/");
    let by_size = ALIVE_BY
        .iter()
        .map(|by| format!("{} ({:.0} MB)", by[0].load(Relaxed), by[1].load(Relaxed) as f64 / 1e6))
        .collect::<Vec<_>>()
        .join(", ");
    tracing::debug!(
        "  texture events per frame, releases: chunk releases {:.1}, pager unmaps {:.1}, mip handles released {:.1}; \
         entries removed by all {:.2}, entries meeting a released range from before it left {:.2}, queued uploads \
         dropped {:.2}, slots made null {:.2}; now {entries} entries (mip handles' among them), {slots} slots \
         showing entries, {} host textures alive ({:.1} MB; by what each takes of its heap, up to 16/32/64/128/256 \
         KiB/1/4 MiB/more: {by_size}), {waiting} uploads waiting ({mb_waiting:.1} MB); since \
         the start host textures made by new address/other levels/another texture/a mip handle {}, retired {}; made \
         by who needed them \
         first, the texture thread/a drain/a bind or copy making a slot {}, the host had no memory for {}, made with \
         another description than their footprints' {} (expected 0)",
        per(RELEASES),
        per(UNMAPS),
        per(HANDLE_RELEASES),
        per(REMOVED),
        per(OVERLAP_LEFT),
        per(DROPPED),
        per(NULLED),
        ALIVE[0].load(Relaxed),
        ALIVE[1].load(Relaxed) as f64 / 1e6,
        kinds(&MADE),
        kinds(&RETIRED),
        three(&MADE_BY),
        NOT_MADE.load(Relaxed),
        MADE_UNLIKE.load(Relaxed),
    );
    tracing::debug!(
        "  texture events per frame, video planes (tex_bink_writeback_frame_planes): write-backs {:.2}, of them of the \
         same set as the player's last {:.2}; planes uploaded {:.2}, into the textures placed views show {:.2} \
         ({:.2} MB) and into the title's own objects {:.2} ({:.2} MB), {:.2} ms in the write-backs; planes with no \
         texture at their address {:.2} (expected 0); textures at a plane not uploaded (no host copy yet, \
         no console layout, or written by the host): placed views' {:.2}, the title's objects' {:.2}; write-backs \
         that did nothing: no plane textures of its own (player+408) {:.2}, not playing (player+452) {:.2}, set \
         index past the sets {:.2}",
        per(VIDEO_WRITEBACKS),
        per(VIDEO_SAME_SET),
        per(VIDEO_PLANES),
        per(VIDEO_TEXTURES),
        mb(VIDEO_BYTES),
        per(VIDEO_TEXTURES + 1),
        mb(VIDEO_BYTES + 1),
        c[VIDEO_US] as f64 / 1e3 / frames,
        per(VIDEO_NO_TEXTURE),
        per(VIDEO_LEFT),
        per(VIDEO_LEFT + 1),
        per(VIDEO_SKIP_NO_TEXTURES),
        per(VIDEO_SKIP_NOT_PLAYING),
        per(VIDEO_SKIP_SET),
    );
    let four = |i: usize| format!("{:.2}/{:.2}/{:.2}/{:.2}", per(i), per(i + 1), per(i + 2), per(i + 3));
    tracing::debug!(
        "  texture events per frame, texture objects the title fills (created at an address/committed/in a \
         heap/for placed views at an object's memory): created {}; host copies made, filled from memory {} \
         ({:.2} into the title's objects, {:.2} MB; {:.2} for placed views, {:.2} MB; not filled: \
         the title's {:.2}, placed views' {:.2}; written by the host {:.2}); unmaps of textures {:.2}: of read \
         locks {:.2}, with no lock mode (not through tex_unlock) of title-filled textures {:.2} (taken as writes) \
         and of textures the host writes or wrote {:.2} (expected 0), not the last open map {:.2}; the last after \
         a lock that may write {:.2} (of them with older maps kept open {:.2}): of a texture the host writes or \
         wrote {:.2} (uploaded into its own host copy at the lock {:.2}, {:.2} MB; no host copy yet, its making \
         fills it {:.2}; not uploaded: no console layout or upload memory {:.2}, depth or multisampled {:.2}, no \
         lock mode stated: the count above; of them of a texture the host wrote by a copy {:.2}, of a texture a \
         list recorded in a write state since its last such upload {:.2}: a GPU writer's bytes the lock did not \
         write again are replaced), of one not \
         following events {:.2}, uploaded {:.2} into the title's objects ({:.2} MB) and {:.2} into the \
         textures placed views show ({:.2} MB), with no host copy (its making fills it) {:.2}; textures at its \
         memory not uploaded (no host copy yet: its making fills it; no console layout, written by the host, or \
         a texture for placed views that does not follow the object's events): the title's {:.2}, placed views' \
         {:.2}; uses of a texture served by its \
         events, video planes included {:.1}; events a fed texture missed \
         (no upload memory, not detiled) {:.2} (expected 0)",
        four(OBJECT_CREATED),
        four(OBJECT_MADE),
        per(MADE_TEXTURES + 1),
        mb(MADE_BYTES + 1),
        per(MADE_TEXTURES),
        mb(MADE_BYTES),
        per(MADE_LEFT + 1),
        per(MADE_LEFT),
        per(MADE_HOST_WROTE),
        per(UNMAPS_SEEN),
        per(UNMAP_READ),
        per(UNMAP_NO_MODE),
        per(UNMAP_NO_MODE + 1),
        per(UNMAP_NOT_LAST),
        per(UNMAPS_WRITTEN) + per(UNMAP_HOST) + per(UNMAP_NOT_EVENTED),
        per(UNMAP_KEPT_OPEN),
        per(UNMAP_HOST),
        per(LOCK_TEXTURES + 1),
        mb(LOCK_BYTES + 1),
        per(LOCK_NO_HOST),
        per(LOCK_LEFT + 1),
        per(LOCK_EXCLUDED),
        per(LOCK_OF_HOST_WROTE),
        per(LOCK_GPU_WROTE),
        per(UNMAP_NOT_EVENTED),
        per(UNMAP_TEXTURES + 1),
        mb(UNMAP_BYTES + 1),
        per(UNMAP_TEXTURES),
        mb(UNMAP_BYTES),
        per(UNMAP_NO_HOST),
        per(UNMAP_LEFT + 1),
        per(UNMAP_LEFT),
        per(SERVED),
        per(EVENT_LOST),
    );
    if check_on() {
        tracing::debug!(
            "  texture events checked per frame: {:.1} MB hashed again in {:.2} ms on the \
             submitting thread and at uses of fed textures (the check's own cost); video planes checked at a use \
             {:.2}, changed after their event {:.2} (expected 0; {} since the start, the first 16 named); other \
             texture objects checked at a use {:.2}, changed after their event {:.2} (expected 0: a writer with no \
             event; {} since the start, the first 16 named), not looked at with a map open {:.2}, over the bytes a \
             frame {:.2}",
            mb(CHECK_BYTES),
            c[CHECK_US] as f64 / 1e3 / frames,
            per(VIDEO_CHECKED),
            per(VIDEO_CHANGED),
            CHANGED_ALL[0].load(Relaxed),
            per(OBJECT_CHECKED),
            per(OBJECT_CHANGED),
            CHANGED_ALL[1].load(Relaxed),
            per(CHECK_MAPPED),
            per(CHECK_OVER),
        );
    }
    let f = |k: usize| {
        let n = |i: usize| FOLLOWED[k][i].load(Relaxed);
        let settled = n(SUPERSEDED) + n(LEFT);
        format!(
            "found {}, settled by a later event at the address {} or by a release {} (the longest after {} frames, \
             {:.1} on average), standing {} (expected 0), not followed {}",
            n(FOUND),
            n(SUPERSEDED),
            n(LEFT),
            n(LONGEST),
            if settled > 0 { n(TOOK) as f64 / settled as f64 } else { 0.0 },
            n(STANDING),
            n(UNFOLLOWED)
        )
    };
    let open = DOUBTED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, |d| d.open.len());
    tracing::debug!(
        "  texture events followed since the start (an entry doubted is settled by a later event at its address or \
         by its release, or stands after {WAIT} frames; the first 32 standing of each kind are logged): bytes changed \
         after the event (the check) {}; events naming memory another entry holds (settled when the two ranges no \
         longer meet, or one entry left) {}; writes of ours into an entry \
         {}; shown levels not there at the entry's read (zeros shown until it is settled) {}; {open} followed now",
        f(CHANGED),
        f(OVERLAP),
        f(OWN_WRITE),
        f(NOT_THERE),
    );
}

/// Diagnostics: mip streaming followed per mip slot, and the title's
/// stream-memory state, from the detours in `apps/clancy` `hooks.rs`
/// (`mip_counts`). A mip slot is named by the title's index (the u16 at
/// texinfo+6, an index into `g_tex_mip_slots`). Read in the title's code.
/// A level here is a
/// level count, as the title keeps them (more is finer; 0 none).
#[cfg(feature = "diagnostics")]
pub mod mips {
    use std::collections::{HashMap, VecDeque};
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

    /// A load then a drop of a slot, or the reverse, this many frames apart
    /// or fewer, is a reversal.
    const REVERSAL: u64 = 120;
    /// Events of a slot kept for its history.
    const HISTORY: usize = 12;

    /// The title's addresses (absolute) the counts read.
    #[derive(Clone, Copy, Debug)]
    pub struct Globals {
        /// `g_tex_mip_slots`: a pointer to the 16-byte slots.
        pub slots: usize,
        /// `g_tex_mip_class_table`: 56-byte classes.
        pub classes: usize,
        /// The three job limits (u32, 4 apart).
        pub limits: usize,
        /// `g_mem_stream_starved` (u8), `g_mem_stream_pressure` (u8),
        /// `g_mem_stream_pressure_reserve` (u64 bytes),
        /// `g_mem_stream_pool_used` (u64 bytes), `g_mem_stream_pool_budget`
        /// (u64 bytes), `g_frame_step_ms_q` (u32).
        pub starved: usize,
        pub pressure: usize,
        pub reserve: usize,
        pub used: usize,
        pub budget: usize,
        pub step: usize,
        /// The streaming tick's viewport (f32 field of view, f32 aspect,
        /// u32 width); four f32 (the projected scale at 3840x2160, the
        /// current viewport's, exp2(-mip bias) and its square); the
        /// samplers' global mip bias (f32).
        pub view: usize,
        pub scales: usize,
        pub mip_bias: usize,
        /// The streaming motion state (`tex_stream_motion_state_update_q`):
        /// +0x10 the speed (f32), +0x1D the byte that lets a rising band
        /// be lowered at speed, +0x30 the speed it is lowered from (f32).
        pub motion: usize,
    }

    static AT: std::sync::OnceLock<Globals> = std::sync::OnceLock::new();

    /// The detours are placed; `at` the title's addresses.
    pub fn hooked(at: Globals) {
        let _ = AT.set(at);
    }

    /// # Safety
    /// `at` is a title address of a live `T`.
    unsafe fn read<T: Copy>(at: usize) -> T {
        // SAFETY: as the caller says.
        unsafe { std::ptr::read_volatile(at as *const T) }
    }

    /// A slot's (texture, requested +12, last queued +13, resident +14).
    fn slot(at: &Globals, index: u16) -> Option<(usize, u8, u8, u8)> {
        // SAFETY: the title's slot array pointer and, when set, its slots
        // (the index is the title's own).
        unsafe {
            let base = read::<usize>(at.slots);
            if base == 0 {
                return None;
            }
            let s = base + 16 * usize::from(index);
            Some((read::<usize>(s), read::<u8>(s + 12), read::<u8>(s + 13), read::<u8>(s + 14)))
        }
    }

    #[derive(Default)]
    struct Slot {
        /// (frame, event): `+n` / `-n` a swap-in to n levels (a load, a
        /// drop), `=n` one with no change, `?n` asked for n.
        history: VecDeque<(u64, char, u8)>,
        /// The last swap-in's level, its direction (1 load, -1 drop) and
        /// frame.
        level: Option<u8>,
        direction: i8,
        changed: u64,
        /// Since the last line: swap-ins, reversals; since the start:
        /// reversals.
        swaps: u32,
        reversals: u32,
        reversals_all: u64,
        /// The texture's width, height, format (the title's code) and
        /// levels, from its `rage_tex_desc` at the last swap-in.
        shape: (u16, u16, u8, u8),
    }

    impl Slot {
        fn note(&mut self, frame: u64, what: char, level: u8) {
            if self.history.len() == HISTORY {
                self.history.pop_front();
            }
            self.history.push_back((frame, what, level));
        }
    }

    static SLOTS: Mutex<Option<HashMap<u16, Slot>>> = Mutex::new(None);

    fn with_slot<R>(index: u16, f: impl FnOnce(&mut Slot) -> R) -> R {
        let mut g = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
        f(g.get_or_insert_with(HashMap::new).entry(index).or_default())
    }

    /// Counts since the last line.
    #[derive(Clone, Copy)]
    #[repr(usize)]
    enum N {
        /// `tex_mip_job_add_entry_q`: asked; added, refused for the job's
        /// pages, refused for its ring; asks for more levels than the
        /// slot's last queued, for fewer.
        Asked,
        Added,
        AskPages,
        AskRing,
        AskMore,
        AskFewer,
        /// `tex_mip_request_eligible_q`: calls; refusals unforced by the
        /// fresh-load limit, the entry limit, the page limit, one job per
        /// texture; refusals with force (one job per texture).
        Eligible,
        RefusedFresh,
        RefusedEntries,
        RefusedPages,
        RefusedOneJob,
        RefusedForced,
        /// Swap-ins: loads, drops, no change.
        Loads,
        Drops,
        Same,
        /// Reversals of a slot.
        Reversals,
        /// `tex_stream_budget_lower_caps`: calls with a shortfall, the
        /// shortfall's bytes, the bytes the lowered caps save.
        LowerCalls,
        LowerShortfall,
        LowerSaved,
        /// `tex_stream_handle_release` of a live handle inside
        /// `tex_stream_records_expire_q` (a record timed out); elsewhere;
        /// `tex_stream_record_init_q` calls (records made).
        Expired,
        ReleasedElsewhere,
        RecordsMade,
        /// `tex_stream_owner_set_band` changes: to a finer band, to a
        /// coarser one (band 4, none, the coarsest).
        BandFiner,
        BandCoarser,
        /// Frames sampled; of them with the starved byte set, with
        /// pressure.
        Frames,
        StarvedFrames,
        PressureFrames,
        Count,
    }

    static C: [AtomicU64; N::Count as usize] = [const { AtomicU64::new(0) }; N::Count as usize];
    /// The frame step's least and most over the frames sampled.
    static STEP: [AtomicU64; 2] = [AtomicU64::new(u64::MAX), AtomicU64::new(0)];
    /// Frames sampled in which the title's speed was at or over the one
    /// it lowers rising bands from, with the byte that lets it set; and
    /// the greatest speed sampled, in thousandths.
    static AT_SPEED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

    fn add(n: N, v: u64) {
        C[n as usize].fetch_add(v, Relaxed);
    }

    /// `tex_mip_job_add_entry_q(job, texinfo, target, prio)` returned
    /// `outcome`; `queued` is the slot's +13 byte before the call.
    pub fn asked(texinfo: usize, target: u8, queued: u8, outcome: u32) {
        add(N::Asked, 1);
        add(
            match outcome {
                0 => N::Added,
                1 => N::AskPages,
                _ => N::AskRing,
            },
            1,
        );
        if target > queued {
            add(N::AskMore, 1);
        } else if target < queued {
            add(N::AskFewer, 1);
        }
        // SAFETY: the title's texinfo, alive through its own call.
        let index = unsafe { read::<u16>(texinfo + 6) };
        let frame = crate::frame::current();
        with_slot(index, |s| s.note(frame, '?', target));
    }

    /// The slot's +13 byte (last queued), before `tex_mip_job_add_entry_q`.
    pub fn queued(texinfo: usize) -> u8 {
        let Some(at) = AT.get() else { return 0 };
        // SAFETY: the title's texinfo, alive through its own call.
        let index = unsafe { read::<u16>(texinfo + 6) };
        slot(at, index).map_or(0, |s| s.2)
    }

    /// `tex_mip_request_eligible_q(class, slot, job, target, force)`
    /// returned `passed`.
    pub fn eligible(class: u32, index: u16, job: usize, target: u8, force: bool, passed: bool) {
        add(N::Eligible, 1);
        if passed {
            return;
        }
        if force {
            add(N::RefusedForced, 1);
            return;
        }
        let Some(at) = AT.get() else { return };
        // SAFETY: the title's job, classes and limits, as the function
        // read them (`MipCounts::eligible`).
        let (fresh_n, entries, pages, limits, n) = unsafe {
            let job = |o: usize| read::<u32>(job + o);
            let limits = [read::<u32>(at.limits), read::<u32>(at.limits + 4), read::<u32>(at.limits + 8)];
            let n = (read::<u32>(at.classes + 56 * (class as usize & 0xFFF) + 4) >> 24) & 7;
            (job(0x90), job(0x70), job(0x74), limits, n)
        };
        let requested = slot(at, index).map_or(0, |s| s.1);
        let why = if (requested == 0 || n >= u32::from(target)) && fresh_n >= limits[0] {
            N::RefusedFresh
        } else if entries >= limits[1] {
            N::RefusedEntries
        } else if pages > limits[2] {
            N::RefusedPages
        } else {
            N::RefusedOneJob
        };
        add(why, 1);
    }

    /// `tex_mip_swap_in_levels(texinfo, entry)` returned: the slot's
    /// texture took `wanted` levels.
    pub fn swapped(texinfo: usize, wanted: u8) {
        let Some(at) = AT.get() else { return };
        // SAFETY: the title's texinfo, alive through its own call.
        let index = unsafe { read::<u16>(texinfo + 6) };
        let Some((texture, _, _, _)) = slot(at, index) else { return };
        // SAFETY: the slot's texture object (checked non-null), whose
        // `rage_tex_desc` is at +0x38.
        let shape = (texture != 0).then(|| unsafe {
            let d = texture + 0x38;
            (read::<u16>(d), read::<u16>(d + 2), read::<u8>(d + 7), read::<u8>(d + 10))
        });
        let frame = crate::frame::current();
        let reversed = with_slot(index, |s| {
            if let Some(shape) = shape {
                s.shape = shape;
            }
            s.swaps += 1;
            let direction: i8 = match s.level {
                Some(was) if wanted > was => 1,
                Some(was) if wanted < was => -1,
                _ => 0,
            };
            s.note(frame, ['-', '=', '+'][(direction + 1) as usize], wanted);
            s.level = Some(wanted);
            if direction == 0 {
                add(N::Same, 1);
                return false;
            }
            add(if direction > 0 { N::Loads } else { N::Drops }, 1);
            let reversed = s.direction == -direction && frame.saturating_sub(s.changed) <= REVERSAL;
            if reversed {
                s.reversals += 1;
                s.reversals_all += 1;
            }
            (s.direction, s.changed) = (direction, frame);
            reversed
        });
        if reversed {
            add(N::Reversals, 1);
        }
    }

    /// `tex_stream_budget_lower_caps(&saved, shortfall, lo, hi)`: `saved`
    /// moved by `delta` bytes.
    pub fn lowered(shortfall: i64, delta: i64) {
        if shortfall == 0 {
            return;
        }
        add(N::LowerCalls, 1);
        add(N::LowerShortfall, shortfall.unsigned_abs());
        add(N::LowerSaved, delta.unsigned_abs());
    }

    thread_local! {
        static EXPIRING: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    /// The calling thread enters (true) or leaves `tex_stream_records_expire_q`.
    pub fn expiring(entering: bool) {
        EXPIRING.set(if entering { EXPIRING.get() + 1 } else { EXPIRING.get().saturating_sub(1) });
    }

    /// `tex_stream_handle_release(handle)` of a live handle.
    pub fn released() {
        add(if EXPIRING.get() > 0 { N::Expired } else { N::ReleasedElsewhere }, 1);
    }

    /// `tex_stream_record_init_q` was called.
    pub fn record_made() {
        add(N::RecordsMade, 1);
    }

    /// `tex_stream_owner_set_band(owner, band)` from band `old` (bands
    /// 0..3, 3 the finest; 4 none).
    pub fn band_set(old: u8, new: u8) {
        let rank = |b: u8| if b >= 4 { -1 } else { i32::from(b) };
        match rank(new).cmp(&rank(old)) {
            std::cmp::Ordering::Greater => add(N::BandFiner, 1),
            std::cmp::Ordering::Less => add(N::BandCoarser, 1),
            std::cmp::Ordering::Equal => {}
        }
    }

    /// Once a frame (the frame's first drain of the texture events): the
    /// starved and pressure bytes and the frame step, sampled.
    pub(crate) fn frame() {
        let Some(at) = AT.get() else { return };
        // SAFETY: the title's globals.
        let (starved, pressure, step) = unsafe { (read::<u8>(at.starved), read::<u8>(at.pressure), read::<u32>(at.step)) };
        add(N::Frames, 1);
        add(N::StarvedFrames, u64::from(starved != 0));
        add(N::PressureFrames, u64::from(pressure != 0));
        STEP[0].fetch_min(u64::from(step), Relaxed);
        STEP[1].fetch_max(u64::from(step), Relaxed);
        // SAFETY: the title's globals.
        let (speed, lets, from) =
            unsafe { (read::<f32>(at.motion + 0x10), read::<u8>(at.motion + 0x1D), read::<f32>(at.motion + 0x30)) };
        AT_SPEED[0].fetch_add(u64::from(lets == 1 && speed >= from), Relaxed);
        AT_SPEED[1].fetch_max((speed.max(0.0) * 1000.0) as u64, Relaxed);
    }

    /// The lines, at each report.
    pub(crate) fn report(frames: f64) {
        let Some(at) = AT.get() else { return };
        let c: [u64; N::Count as usize] = std::array::from_fn(|i| C[i].swap(0, Relaxed));
        let per = |n: N| c[n as usize] as f64 / frames;
        let step = [STEP[0].swap(u64::MAX, Relaxed), STEP[1].swap(0, Relaxed)];
        // SAFETY: the title's globals.
        let (starved, pressure, reserve, used, budget, step_now) = unsafe {
            (
                read::<u8>(at.starved),
                read::<u8>(at.pressure),
                read::<u64>(at.reserve),
                read::<u64>(at.used),
                read::<u64>(at.budget),
                read::<u32>(at.step),
            )
        };
        let mb = |b: u64| b as f64 / (1 << 20) as f64;
        let (changed, reversing, reversals, mut top) = {
            let mut g = SLOTS.lock().unwrap_or_else(|e| e.into_inner());
            let slots = g.get_or_insert_with(HashMap::new);
            let changed = slots.values().filter(|s| s.swaps > 0).count();
            let reversing = slots.values().filter(|s| s.reversals > 0).count();
            let reversals: u64 = slots.values().map(|s| u64::from(s.reversals)).sum();
            let mut top: Vec<(u16, u32, u64, (u16, u16, u8, u8), String)> = slots
                .iter()
                .filter(|(_, s)| s.reversals > 0)
                .map(|(&i, s)| {
                    let history: Vec<String> = s.history.iter().map(|&(f, w, l)| format!("{w}{l}@{f}")).collect();
                    (i, s.reversals, s.reversals_all, s.shape, history.join(" "))
                })
                .collect();
            for s in slots.values_mut() {
                s.swaps = 0;
                s.reversals = 0;
            }
            (changed, reversing, reversals, std::mem::take(&mut top))
        };
        top.sort_unstable_by(|a, b| b.1.cmp(&a.1).then(b.2.cmp(&a.2)).then(a.0.cmp(&b.0)));
        tracing::debug!(
            "  mip slots: changed {changed} (swap-ins per frame: loads {:.1}, drops {:.1}, no change {:.1}); reversed \
             within {REVERSAL} frames {reversing} slots, {reversals} times; asks per frame {:.1} (added {:.1}, refused \
             for the job's pages {:.2}, its ring {:.2}; for more levels than last queued {:.1}, fewer {:.1}); \
             eligibility per frame {:.1}, refused unforced by the fresh-load limit {:.2}, the entry limit {:.2}, the \
             page limit {:.2}, one job per texture {:.2}, forced {:.2}",
            per(N::Loads),
            per(N::Drops),
            per(N::Same),
            per(N::Asked),
            per(N::Added),
            per(N::AskPages),
            per(N::AskRing),
            per(N::AskMore),
            per(N::AskFewer),
            per(N::Eligible),
            per(N::RefusedFresh),
            per(N::RefusedEntries),
            per(N::RefusedPages),
            per(N::RefusedOneJob),
            per(N::RefusedForced),
        );
        // SAFETY: the title's globals.
        let (view, scales, bias) = unsafe {
            (read::<[f32; 2]>(at.view), read::<[f32; 4]>(at.scales), read::<f32>(at.mip_bias))
        };
        // SAFETY: the same.
        let width = unsafe { read::<u32>(at.view + 8) };
        tracing::debug!(
            "  mip stream scales, as the title holds them now: viewport {width} wide, aspect {:.3}, field of view \
             {:.2}; projected scale {:.4} against {:.4} at 3840x2160 (the scan's distance scale {:.3}); the \
             samplers' global mip bias {bias:.3}, so the bands' scale {:.3}; the title's speed at or over the \
             one it lowers rising bands from ({:.2}) in {} of {} frames, the greatest {:.2}",
            view[1],
            view[0],
            scales[1],
            scales[0],
            if scales[0] != 0.0 { scales[1] / scales[0] } else { 0.0 },
            scales[3],
            // SAFETY: the title's global.
            unsafe { read::<f32>(at.motion + 0x30) },
            AT_SPEED[0].swap(0, Relaxed),
            c[N::Frames as usize],
            AT_SPEED[1].swap(0, Relaxed) as f64 / 1000.0,
        );
        tracing::debug!(
            "  mip stream memory: starved now {starved}, in {} of {} frames; pressure now {pressure}, in {} frames; \
             reserve {:.1} MB; pool used {:.1} MB of a budget of {:.1} MB; frame step {step_now} ms (least {}, most \
             {}); budget lowering per frame {:.2} calls, shortfall {:.2} MB, saved {:.2} MB; records timed out per \
             frame {:.1}, other handle releases {:.1}, records made {:.1}; owner band changes per frame finer {:.1}, \
             coarser {:.1}",
            c[N::StarvedFrames as usize],
            c[N::Frames as usize],
            c[N::PressureFrames as usize],
            mb(reserve),
            mb(used),
            mb(budget),
            if step[0] == u64::MAX { 0 } else { step[0] },
            step[1],
            per(N::LowerCalls),
            mb(c[N::LowerShortfall as usize]) / frames,
            mb(c[N::LowerSaved as usize]) / frames,
            per(N::Expired),
            per(N::ReleasedElsewhere),
            per(N::RecordsMade),
            per(N::BandFiner),
            per(N::BandCoarser),
        );
        for (index, reversals, all, (w, h, format, levels), history) in top.iter().take(16) {
            tracing::debug!(
                "  mip slot {index} reversed {reversals} times ({all} since the start): {w}x{h} format {format} {levels} \
                 levels; last events (+n load to n levels, -n drop, =n no change, ?n asked, @frame) {history}"
            );
        }
    }
}

#[cfg(test)]
mod abandon_read_tests {
    use super::{Bytes, abandon_read};

    #[test]
    fn a_panicked_read_is_done_with_no_copy_and_nothing_else_changes() {
        let mut reading = Bytes::Reading;
        abandon_read(&mut reading);
        assert!(matches!(reading, Bytes::Read(None, 0)));
        let mut dropped = Bytes::Dropped;
        abandon_read(&mut dropped);
        assert!(matches!(dropped, Bytes::Dropped));
        let mut waiting = Bytes::Waiting;
        abandon_read(&mut waiting);
        assert!(matches!(waiting, Bytes::Waiting));
    }
}

#[cfg(test)]
mod early_tests {
    use super::{EarlyTrack, Undrained};

    #[test]
    fn a_drain_gives_the_undrained_slot_back_once() {
        let undrained = Undrained::new();
        let track = EarlyTrack::default();
        assert!(track.give());
        track.made(&undrained);
        assert_eq!(undrained.get(), (1, 1));
        assert!(track.drained(&undrained));
        assert_eq!(undrained.get().0, 0);
        assert!(!track.drained(&undrained), "no second give-back");
        assert_eq!(undrained.get().0, 0);
    }

    #[test]
    fn a_drop_before_a_drain_gives_the_slot_back() {
        // What `Hosted`'s `Drop` does with a leaked early making.
        let undrained = Undrained::new();
        let track = EarlyTrack::default();
        assert!(track.give());
        track.made(&undrained);
        assert_eq!(undrained.get().0, 1);
        assert!(track.drained(&undrained), "the drop's give-back");
        assert_eq!(undrained.get().0, 0, "the cap is not eaten for good");
    }

    #[test]
    fn not_given_and_dealt_with_never_count() {
        let undrained = Undrained::new();
        let track = EarlyTrack::default();
        assert!(track.give());
        track.not_given();
        track.made(&undrained);
        assert_eq!(undrained.get().0, 0);
        assert!(!track.drained(&undrained));

        let track = EarlyTrack::default();
        assert!(track.give());
        track.dealt_with();
        track.made(&undrained);
        assert_eq!(undrained.get().0, 0);
        assert!(!track.drained(&undrained));
    }

    #[test]
    fn made_without_a_give_does_not_count() {
        let undrained = Undrained::new();
        let track = EarlyTrack::default();
        track.made(&undrained);
        assert_eq!(undrained.get().0, 0);
        assert!(!track.drained(&undrained));
    }

    #[test]
    fn giving_early_twice_gives_it_once() {
        // `CLANCY_EARLY_AT_CREATION` gives a texture at creation and
        // the upload queue gives it again after the detile: the
        // second give is a no-op, so it is made once and counted
        // once, whichever give the maker took.
        let undrained = Undrained::new();
        let track = EarlyTrack::default();
        assert!(track.give(), "the give at creation");
        assert!(!track.give(), "the give from the queue is a no-op");
        track.made(&undrained);
        assert_eq!(undrained.get(), (1, 1));
        assert!(!track.give(), "still given while undrained");
        assert!(track.drained(&undrained));
        assert_eq!(undrained.get().0, 0);
        assert!(!track.give(), "and never given again after the drain");
    }
}

#[cfg(test)]
mod filled_tests {
    use super::{NEVER_READ, Watch, shown_from_levels, watch_action, watch_batch};
    use std::collections::BTreeSet;

    #[test]
    fn views_start_at_the_first_level_with_bytes() {
        assert_eq!(shown_from_levels(0, 0, 12), 0);
        assert_eq!(shown_from_levels(2, super::NEVER_READ, 12), 2);
        assert_eq!(shown_from_levels(2, super::NONE_THERE, 12), 2);
        assert_eq!(shown_from_levels(0, 3, 12), 3);
        assert_eq!(shown_from_levels(2, 11, 12), 11);
        assert_eq!(shown_from_levels(2, 12, 12), 2);
    }

    #[test]
    fn the_watch_batch_rotates_over_the_whole_set() {
        let set: BTreeSet<u64> = (0..600).collect();
        let (first, cursor) = watch_batch(&set, 0, 256);
        assert_eq!(first.len(), 256);
        assert_eq!((first[0], first[255], cursor), (0, 255, 256));
        let (second, cursor) = watch_batch(&set, cursor, 256);
        assert_eq!((second[0], second[255], cursor), (256, 511, 512));
        assert!(first.iter().all(|a| !second.contains(a)), "no repeat before the cycle closes");
        // The third pass reaches the end and wraps to the start: every
        // address has been looked at within three passes.
        let (third, cursor) = watch_batch(&set, cursor, 256);
        assert_eq!((third[0], third[87], third[88], cursor), (512, 599, 0, 168));
        let seen: BTreeSet<u64> = first.iter().chain(&second).chain(&third).copied().collect();
        assert_eq!(seen.len(), 600);
    }

    #[test]
    fn the_watch_batch_wraps_and_an_empty_set_stays() {
        let set: BTreeSet<u64> = [10, 20, 30].into_iter().collect();
        let (batch, cursor) = watch_batch(&set, 20, 2);
        assert_eq!((batch, cursor), (vec![20, 30], 31));
        let (batch, cursor) = watch_batch(&set, cursor, 2);
        assert_eq!((batch, cursor), (vec![10, 20], 21));
        let (batch, cursor) = watch_batch(&BTreeSet::new(), 42, 256);
        assert!(batch.is_empty());
        assert_eq!(cursor, 42);
    }

    #[test]
    fn the_watch_stops_keeps_or_reads_again() {
        // All there, never read, or a copy already queued: done.
        assert_eq!(watch_action(2, 2, 0, None), Watch::Done);
        assert_eq!(watch_action(NEVER_READ, 2, 0, None), Watch::Done);
        assert_eq!(watch_action(5, 2, 1, None), Watch::Done);
        // No more memory has come yet: keep watching (in rotation).
        assert_eq!(watch_action(5, 2, 0, Some(5)), Watch::Keep);
        assert_eq!(watch_action(5, 2, 0, Some(7)), Watch::Keep);
        // More levels are there now: read again.
        assert_eq!(watch_action(5, 2, 0, Some(2)), Watch::Reread);
        assert_eq!(watch_action(5, 2, 0, Some(4)), Watch::Reread);
    }
}

#[cfg(test)]
mod arena_tests {
    use super::{ARENA, MakingClaim, SPARES, Short, ahead, short};
    use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

    #[test]
    fn dedicated_uploads_bypass_an_in_progress_arena() {
        use super::{OWN_UPLOAD, Queue, Want};
        let mut q = Queue::default();
        assert!(matches!(q.cut(OWN_UPLOAD, None), Err(Want::Arena)));
        let len = OWN_UPLOAD + 1;
        assert!(matches!(q.cut(len, None), Err(Want::Own(n)) if n == len));
    }

    #[test]
    fn a_cut_short_of_room_takes_a_spare_then_waits_then_makes() {
        // A spare first, whoever is making.
        assert_eq!(short(1, false, false), Short::Spare);
        assert_eq!(short(2, true, true), Short::Spare);
        // No spare and another making one: wait for it.
        assert_eq!(short(0, true, false), Short::Wait);
        // Nobody making, or waited out: make it.
        assert_eq!(short(0, false, false), Short::Make);
        assert_eq!(short(0, true, true), Short::Make);
    }

    #[test]
    fn early_ahead_asks_at_a_quarter_and_tops_the_spares_up() {
        assert!(!ahead(None, 0, false), "the first arena is the first cut's");
        assert!(!ahead(Some(0), 0, false));
        assert!(!ahead(Some(ARENA / 4), 0, false));
        assert!(ahead(Some(ARENA / 4 + 512), 0, false), "past a quarter");
        // A spare short of the target is made again at once, however little
        // of the current arena is cut (a spare was just installed).
        assert!(ahead(Some(0), SPARES - 1, false));
        assert!(!ahead(Some(ARENA), SPARES, false), "spares full");
        assert!(!ahead(Some(ARENA), 0, true), "one is being made");
        assert!(!ahead(Some(0), SPARES - 1, true), "one is being made");
    }

    #[test]
    fn a_claim_gives_its_reservation_back_when_dropped() {
        static MAKERS: AtomicU32 = AtomicU32::new(0);
        MAKERS.fetch_add(1, Relaxed);
        let first = MakingClaim::counted(&MAKERS);
        // A waited-out second maker beside the first: each owns its own.
        MAKERS.fetch_add(1, Relaxed);
        let second = MakingClaim::counted(&MAKERS);
        assert_eq!(MAKERS.load(Relaxed), 2);
        drop(first);
        assert_eq!(MAKERS.load(Relaxed), 1, "the other maker is still counted");
        drop(second);
        assert_eq!(MAKERS.load(Relaxed), 0);
    }

    #[test]
    fn a_claim_gives_its_reservation_back_on_panic() {
        static MAKERS: AtomicU32 = AtomicU32::new(0);
        let caught = std::panic::catch_unwind(|| {
            MAKERS.fetch_add(1, Relaxed);
            let _claim = MakingClaim::counted(&MAKERS);
            panic!("a maker panicking");
        });
        assert!(caught.is_err());
        assert_eq!(MAKERS.load(Relaxed), 0, "no reservation is left stuck");
    }
}

#[cfg(test)]
mod drain_cap_tests {
    use super::{
        DRAIN_REFILL_SLACK_FRAMES, age_bucket, drain_cap_allows, drain_cap_allows_opt,
        drain_order, drain_order_by, drain_order_keyed, partition_snapshot, subs_frame_bucket,
        take_snapshot, upload_deadline, urgency_tier,
    };

    #[test]
    fn drain_cap_opt_progress_only_is_not_uncapped() {
        assert!(drain_cap_allows_opt(None, u64::MAX));
        // Some(0): the first upload goes, the second waits.
        assert!(drain_cap_allows_opt(Some(0), 0));
        assert!(!drain_cap_allows_opt(Some(0), 1));
        assert!(drain_cap_allows_opt(Some(10), 9));
        assert!(!drain_cap_allows_opt(Some(10), 10));
    }

    #[test]
    fn urgency_tier_table_and_escalation() {
        assert_eq!(urgency_tier(true, false, 0), 0);
        assert_eq!(urgency_tier(true, true, 0), 1);
        assert_eq!(urgency_tier(false, false, 0), 2);
        assert_eq!(urgency_tier(false, true, 0), 3);
        assert_eq!(urgency_tier(false, true, 32), 0);
        assert_eq!(urgency_tier(false, true, 31), 3);
        assert_eq!([1, 2, 3, 4, 5, 9, 17].map(subs_frame_bucket), [0, 1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn drain_order_keyed_head_bypassed_unless_forced() {
        // (name, reading, tier): an invisible refill head, then a
        // visible first copy. Unforced, tier 0 passes; forced, the
        // head goes second as in drain_order_by.
        let items = vec![("head", false, 3u8), ("first", false, 0), ("mid", false, 1)];
        let got = drain_order_keyed(items.clone(), |i| i.1, |i| i.2, false);
        assert_eq!(got.iter().map(|i| i.0).collect::<Vec<_>>(), ["first", "mid", "head"]);
        let got = drain_order_keyed(items, |i| i.1, |i| i.2, true);
        assert_eq!(got.iter().map(|i| i.0).collect::<Vec<_>>(), ["head", "first", "mid"]);
        // Reading still first FIFO either way.
        let items = vec![("head", false, 3u8), ("reading", true, 3), ("first", false, 0)];
        let got = drain_order_keyed(items, |i| i.1, |i| i.2, false);
        assert_eq!(got.iter().map(|i| i.0).collect::<Vec<_>>(), ["reading", "first", "head"]);
    }

    #[test]
    fn drain_cap_allows_first_and_stops_at_the_budget() {
        assert!(drain_cap_allows(0, u64::MAX));
        assert!(drain_cap_allows(4 << 20, 0));
        assert!(drain_cap_allows(4 << 20, (4 << 20) - 1));
        assert!(!drain_cap_allows(4 << 20, 4 << 20));
        assert!(!drain_cap_allows(4 << 20, 8 << 20));
    }

    /// (name, waiting, counted bytes)
    type Item = (&'static str, bool, u64);

    #[test]
    fn partition_snapshot_keeps_order_deferred_and_arrivals() {
        let items: Vec<Item> = vec![
            ("read-a", false, 10),
            ("waiting-b", true, 0),
            ("read-c", false, 20),
            ("waiting-d", true, 0),
            // Arrivals during the drain, past the snapshot of 4: even a
            // read one stays, with its counted bytes.
            ("arrival-read", false, 30),
            ("arrival-waiting", true, 0),
        ];
        let (taken, rest, taken_counted) =
            partition_snapshot(items, 4, |i| i.1, |i| i.2);
        assert_eq!(taken.iter().map(|i| i.0).collect::<Vec<_>>(), ["read-a", "read-c"]);
        assert_eq!(
            rest.iter().map(|i| i.0).collect::<Vec<_>>(),
            ["waiting-b", "waiting-d", "arrival-read", "arrival-waiting"]
        );
        // Only the taken counted bytes leave the queue's count.
        assert_eq!(taken_counted, 30);
    }

    #[test]
    fn split_blocked_releases_unblocked_snapshot_items_only() {
        // Snapshot [a-blocked, b, c-blocked], arrival d: b goes,
        // a/c stay ahead of d in order (STR-01).
        let mut items = vec![(1u64, 10u64), (2, 20), (3, 10), (4, 20)];
        let taken = super::split_blocked(&mut items, 3, |&(_, dep)| dep == 10);
        assert_eq!(taken, vec![(2, 20)]);
        assert_eq!(items, vec![(1, 10), (3, 10), (4, 20)]);
        // Unknown dependency (0) is held fail-closed by the caller;
        // nothing blocked takes the whole snapshot.
        let mut items = vec![1u64, 2, 3];
        assert_eq!(super::split_blocked(&mut items, 2, |_| false), vec![1, 2]);
        assert_eq!(items, vec![3]);
    }

    #[test]
    fn partition_snapshot_without_deferral_takes_the_whole_snapshot() {
        let items: Vec<Item> = vec![("a", false, 5), ("b", false, 7), ("arrival", false, 9)];
        let (taken, rest, taken_counted) = partition_snapshot(items, 2, |i| i.1, |i| i.2);
        assert_eq!(taken.len(), 2);
        assert_eq!(rest.iter().map(|i| i.0).collect::<Vec<_>>(), ["arrival"]);
        assert_eq!(taken_counted, 12);
    }

    /// (name, reading, size bytes)
    type Sized = (&'static str, bool, u64);

    fn ordered_names(items: Vec<Sized>) -> Vec<&'static str> {
        drain_order(items, |i| i.1, |i| i.2).iter().map(|i| i.0).collect()
    }

    #[test]
    fn drain_order_keeps_reading_first_fifo() {
        // Reading first in arrival order, even when large and behind
        // waiting uploads in the queue.
        let items: Vec<Sized> = vec![
            ("waiting-small", false, 1),
            ("reading-large", true, 900),
            ("waiting-head", false, 500),
            ("reading-small", true, 2),
        ];
        assert_eq!(
            ordered_names(items),
            ["reading-large", "reading-small", "waiting-small", "waiting-head"]
        );
    }

    #[test]
    fn drain_order_head_waiting_always_second() {
        // Anti-starvation: the FIFO head waiting upload is not passed
        // by smaller newer ones, however large it is.
        let items: Vec<Sized> = vec![
            ("head-large", false, 900),
            ("small-a", false, 1),
            ("small-b", false, 2),
        ];
        assert_eq!(ordered_names(items), ["head-large", "small-a", "small-b"]);
        // And with one reading, the head follows it, still unpassed.
        let items: Vec<Sized> = vec![
            ("reading", true, 900),
            ("head-large", false, 800),
            ("small", false, 1),
        ];
        assert_eq!(ordered_names(items), ["reading", "head-large", "small"]);
    }

    #[test]
    fn drain_order_rest_smallest_first_stable() {
        let items: Vec<Sized> = vec![
            ("head", false, 100),
            ("mid-a", false, 50),
            ("small", false, 10),
            ("mid-b", false, 50),
            ("large", false, 500),
        ];
        // Smallest first after the head; the two 50s keep FIFO.
        assert_eq!(
            ordered_names(items),
            ["head", "small", "mid-a", "mid-b", "large"]
        );
    }

    #[test]
    fn drain_order_empty_and_single() {
        assert!(ordered_names(Vec::new()).is_empty());
        assert_eq!(ordered_names(vec![("only", false, 7)]), ["only"]);
        assert_eq!(ordered_names(vec![("only", true, 7)]), ["only"]);
    }

    #[test]
    fn drain_order_completes_at_least_as_many_under_the_cap() {
        // The property the piece exists for: under the same budget,
        // smallest first (past the guaranteed head) completes at
        // least as many waiting uploads as FIFO, by the drain's own
        // stopping rule.
        fn completed(sizes: &[u64], cap: u64) -> usize {
            let mut read = 0u64;
            let mut done = 0usize;
            for size in sizes {
                if !drain_cap_allows(cap, read) {
                    break;
                }
                read += size;
                done += 1;
            }
            done
        }
        // FIFO: the 60 head, then 50 spends past the 100 cap and the
        // small ones behind it never start. Priority: head, then the
        // small ones fit before the 50 is reached.
        let fifo: Vec<Sized> = vec![
            ("head", false, 60),
            ("large", false, 50),
            ("small-a", false, 10),
            ("small-b", false, 10),
            ("small-c", false, 10),
        ];
        let cap = 100;
        let fifo_sizes: Vec<u64> = fifo.iter().map(|i| i.2).collect();
        let prio_sizes: Vec<u64> =
            drain_order(fifo, |i| i.1, |i| i.2).iter().map(|i| i.2).collect();
        assert_eq!(completed(&fifo_sizes, cap), 2);
        // Head + three small = 90 read, still under the cap, so the
        // large one starts too: all five complete.
        assert_eq!(completed(&prio_sizes, cap), 5);
        assert!(completed(&prio_sizes, cap) >= completed(&fifo_sizes, cap));
    }

    /// (name, reading, event frame, ready, size bytes)
    type Dated = (&'static str, bool, u64, bool, u64);

    fn deadline_names(items: Vec<Dated>) -> Vec<&'static str> {
        drain_order_by(
            items,
            |i| i.1,
            |i| (upload_deadline(i.2, i.3), i.4),
        )
        .iter()
        .map(|i| i.0)
        .collect()
    }

    #[test]
    fn upload_deadline_gives_only_refills_slack() {
        assert_eq!(upload_deadline(100, false), 100);
        assert_eq!(upload_deadline(100, true), 100 + DRAIN_REFILL_SLACK_FRAMES);
        assert_eq!(upload_deadline(u64::MAX, true), u64::MAX);
        assert_eq!(upload_deadline(u64::MAX, false), u64::MAX);
    }

    #[test]
    fn drain_deadline_first_copy_jumps_a_younger_refill() {
        // The refill queued first (frame 1, due 17); the first copy
        // queued at frame 10 is due at once, so it reads before the
        // refill, past the guaranteed head. Under smallest-first the
        // refill (smaller) would have gone first.
        let items: Vec<Dated> = vec![
            ("head", false, 0, true, 500),
            ("refill", false, 1, true, 10),
            ("first-copy", false, 10, false, 900),
        ];
        assert_eq!(deadline_names(items), ["head", "first-copy", "refill"]);
    }

    #[test]
    fn drain_deadline_old_refill_still_beats_a_new_first_copy() {
        // EDF, not class-absolute: a refill due at 16 reads before a
        // first copy that only arrived at 20, so refills cannot
        // starve behind a stream of new textures.
        let items: Vec<Dated> = vec![
            ("head", false, 0, false, 500),
            ("first-copy", false, 20, false, 10),
            ("refill", false, 0, true, 900),
        ];
        assert_eq!(deadline_names(items), ["head", "refill", "first-copy"]);
    }

    #[test]
    fn drain_deadline_keeps_reading_first_and_head_second() {
        // The anti-starvation shape is PRIO's, unchanged: reading
        // FIFO first, then the FIFO head waiting however late its
        // deadline, then the rest by deadline.
        let items: Vec<Dated> = vec![
            ("head-refill", false, 0, true, 900),
            ("reading", true, 50, false, 1),
            ("first-copy", false, 1, false, 1),
        ];
        assert_eq!(
            deadline_names(items),
            ["reading", "head-refill", "first-copy"]
        );
    }

    #[test]
    fn drain_deadline_ties_break_by_size_then_fifo() {
        let items: Vec<Dated> = vec![
            ("head", false, 0, false, 500),
            ("mid-a", false, 5, false, 50),
            ("small", false, 5, false, 10),
            ("mid-b", false, 5, false, 50),
        ];
        assert_eq!(
            deadline_names(items),
            ["head", "small", "mid-a", "mid-b"]
        );
    }

    #[test]
    fn age_bucket_splits_the_placeholder_tail() {
        // Every boundary: 0/1/2 single, then doubling bands, the tail
        // open past 32.
        for (age, bucket) in [
            (0, 0),
            (1, 1),
            (2, 2),
            (3, 3),
            (4, 3),
            (5, 4),
            (8, 4),
            (9, 5),
            (16, 5),
            (17, 6),
            (32, 6),
            (33, 7),
            (u64::MAX, 7),
        ] {
            assert_eq!(age_bucket(age), bucket, "age {age}");
        }
    }

    #[test]
    fn take_snapshot_leaves_arrivals() {
        let mut items = vec![1, 2, 3, 4];
        assert_eq!(take_snapshot(&mut items, 2), [1, 2]);
        assert_eq!(items, [3, 4]);
        assert_eq!(take_snapshot(&mut items, 99), [3, 4]);
        assert!(items.is_empty());
    }

    #[test]
    fn reading_guard_settles_and_wakes_waiter_on_panic() {
        use std::sync::{Arc, Condvar, Mutex};
        use super::Bytes;

        let cond = Arc::new((Mutex::new(Bytes::Waiting), Condvar::new()));
        struct TestGuard<'a>(&'a (Mutex<Bytes>, Condvar), bool);
        impl Drop for TestGuard<'_> {
            fn drop(&mut self) {
                if !self.1 {
                    return;
                }
                let mut g = self.0.0.lock().unwrap_or_else(|e| e.into_inner());
                if matches!(*g, Bytes::Reading) {
                    *g = Bytes::Read(None, 0);
                }
                drop(g);
                self.0.1.notify_all();
            }
        }
        let cond_wait = cond.clone();
        let waiter = std::thread::spawn(move || {
            let mut g = cond_wait.0.lock().unwrap();
            while matches!(*g, Bytes::Waiting | Bytes::Reading) {
                let (next, res) = cond_wait
                    .1
                    .wait_timeout(g, std::time::Duration::from_secs(2))
                    .unwrap();
                g = next;
                assert!(!res.timed_out(), "waiter stalled in Reading state");
            }
            matches!(*g, Bytes::Read(None, 0))
        });
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            *cond.0.lock().unwrap() = Bytes::Reading;
            let _guard = TestGuard(&cond, true);
            panic!("simulated late read panic");
        }));
        assert!(panicked.is_err());
        assert!(waiter.join().unwrap());
    }
}

#[cfg(test)]
mod held_visible_tests {
    use super::slot_counts_from;
    use std::collections::HashMap;

    #[test]
    fn held_first_copy_counts_as_visible() {
        // V3.6 (Neon P0): handle 7 is parked in HELD (no made slot),
        // handle 8 shows in two made slots, handle 9 nowhere.
        let held: HashMap<u64, usize> = [(7, 1)].into_iter().collect();
        let counts = slot_counts_from(&[7, 8, 9], |h| if h == 8 { 2 } else { 0 }, &held, &[]);
        assert_eq!(counts.get(&7), Some(&1), "HELD first copy is visible");
        assert_eq!(counts.get(&8), Some(&2));
        assert!(!counts.contains_key(&9));
        // Cap at 8 slots, as before.
        let held: HashMap<u64, usize> = [(1, 3)].into_iter().collect();
        let capped = slot_counts_from(&[1], |_| 20, &held, &[]);
        assert_eq!(capped.get(&1), Some(&8));
    }

    #[test]
    fn slot_counts_linear_matches_the_old_scan_and_caps_last() {
        // Reference: the pre-V3.8 per-handle scan, cap before the
        // moved decrement. Equal except above the cap.
        fn reference(
            handles: &[u64],
            shown: &HashMap<u64, usize>,
            held_addrs: &[u64],
            moves: &[(u64, u64)],
        ) -> std::collections::BTreeMap<u64, u32> {
            let mut counts: std::collections::BTreeMap<u64, u32> = handles
                .iter()
                .copied()
                .filter_map(|h| {
                    let n = shown.get(&h).copied().unwrap_or(0)
                        + held_addrs.iter().filter(|&&a| a == h).count();
                    (n > 0).then_some((h, n.min(8) as u32))
                })
                .collect();
            for &(old, new) in moves {
                if old != new
                    && let Some(n) = counts.get_mut(&old)
                {
                    *n = n.saturating_sub(1);
                    if *n == 0 {
                        counts.remove(&old);
                    }
                }
            }
            counts
        }
        let cases: Vec<(Vec<u64>, HashMap<u64, usize>, Vec<u64>, Vec<(u64, u64)>)> = vec![
            (vec![1, 1, 2], [(1, 2)].into_iter().collect(), vec![2, 2, 3], vec![]),
            (vec![5, 6], [(5, 1), (6, 1)].into_iter().collect(), vec![6], vec![(5, 6)]),
            (vec![5], [(5, 1)].into_iter().collect(), vec![], vec![(5, 5)]),
            (vec![5], HashMap::new(), vec![9], vec![(9, 5)]),
            (vec![], HashMap::new(), vec![1], vec![]),
            (vec![3, 4], [(3, 0), (4, 2)].into_iter().collect(), vec![3], vec![(3, 4), (4, 3)]),
        ];
        for (handles, shown, held_addrs, moves) in cases {
            let mut held_by_addr: HashMap<u64, usize> = HashMap::new();
            for &a in &held_addrs {
                *held_by_addr.entry(a).or_default() += 1;
            }
            let got = slot_counts_from(
                &handles,
                |h| shown.get(&h).copied().unwrap_or(0),
                &held_by_addr,
                &moves,
            );
            assert_eq!(got, reference(&handles, &shown, &held_addrs, &moves));
        }
        // The cap-edge fix: true 10, one slot moved away, reads 8
        // (the cap), not 7 (cap first, then decrement).
        let shown: HashMap<u64, usize> = [(1, 10)].into_iter().collect();
        let got = slot_counts_from(&[1], |h| shown[&h], &HashMap::new(), &[(1, 2)]);
        assert_eq!(got.get(&1), Some(&8));
    }

    #[test]
    fn held_why_and_retry_decision_tables() {
        use super::{HeldWhy, MakeDecision, MakeFail, backoff_frames, held_why, make_decision};
        assert_eq!(held_why(true, 0, 0), HeldWhy::Due);
        assert_eq!(held_why(false, 0, 99), HeldWhy::Unsent);
        assert_eq!(held_why(false, 10, 9), HeldWhy::Due);
        assert_eq!(held_why(false, 10, 8), HeldWhy::WaitingFinished);
        assert_eq!(
            [1, 2, 3, 4, 5, 6].map(backoff_frames),
            [30, 60, 120, 240, 480, 480]
        );
        let fresh = MakeFail::default();
        assert_eq!(make_decision(fresh, 0), MakeDecision::Try);
        let waiting = MakeFail { attempts: 1, next_retry_frame: 100, exhausted: false };
        assert_eq!(make_decision(waiting, 99), MakeDecision::Wait);
        assert_eq!(make_decision(waiting, 100), MakeDecision::Try);
        let done = MakeFail { attempts: 6, next_retry_frame: 0, exhausted: true };
        assert_eq!(make_decision(done, u64::MAX), MakeDecision::Exhausted);
    }
}
