//! `CLANCY_JOINWAKE=report|1|all` (off by default; read at start; unset, `0`
//! or empty: nothing placed, behaviour unchanged): when the title's main
//! thread enters a task-graph join (`TaskGraph_WaitAndReset` 0x145098940)
//! whose graph is not done, sleeping job workers are woken for the work
//! queued in their pools, instead of leaving that work to the workers the
//! title happened to signal.
//!
//! **Why.** Most 20 to 40 ms jumps of the frame time are the main thread
//! waiting in a join whose last node STARTED late: queued tasks are not picked
//! up soon enough. The title's wake rule (`Job_PoolSignalPending` 0x144da4200
//! -> `Job_PoolWakeWorkers` 0x144da4240) wakes `min(ceil(weight/16), workers)
//! - (workers whose busy flag is set)`; the flag is set at the `SetEvent`, so
//! a worker Windows has not run yet covers a queued job while others sleep,
//! and nothing re-checks while the main thread waits.
//!
//! **Values.**
//! - `report`: nothing is woken; counts what the joins found (queued jobs,
//!   flag-clear workers) and how long they lasted.
//! - `1`: at the join's start, for pools 0 and 1 (every graph node is pool 0;
//!   their child jobs are pool 0 or 1): ask the title's own wake loop for
//!   `min(busy + queued, workers)` (it then signals `that - busy` workers
//!   whose flag is clear), and pool 0's demand above its workers to the pool
//!   linked at pool+0x28, exactly where the title's own signal spills it
//!   (0x144da421f). Nothing is woken when nothing is queued.
//! - `all`: ask for every worker of pools 0 and 1 (each sleeper signalled
//!   once; a worker woken for nothing pops twice and sleeps again).
//! - `CLANCY_JOINWAKE_MS=<ms>`: the under/over mark of the counters (default
//!   12, clamped 1-1000).
//! - `CLANCY_JOIN_WAIT_STATS=1` (V4.24, opt-in): the residual
//!   wait by cause -- a `join wait v1` line on the same 30 s
//!   cadence (queued with a worker sleeping, queued with
//!   every worker busy, no queue, pool unreadable; nested
//!   split, wait histogram, wake joins). Counting only: the
//!   wake policy and MUST BE ZERO are untouched. With no
//!   `CLANCY_JOINWAKE` it places the hooks in report mode
//!   (nothing is woken) so the counter stands alone.
//!
//! A join opened inside another join (the main thread helping run a
//! node that joins a sub-graph) wakes the delta (V3.8): demand that
//! appeared after the outer join asked (growth), or coverage that
//! lapsed because woken workers went back to sleep with work queued
//! (decay). Every could-help nested join is one or the other
//! (`demand > busy`; if demand is not above what the open chain
//! already asked, then busy fell below it), so suppressing by depth
//! was always wrong -- measured V3.7: after a scene break 100% of
//! joins were nested, wake calls 0, could-help 2.7-3.6k/30 s
//! unserved. Re-asking is safe: the title's wake loop only signals
//! flag-clear workers, so a redundant ask signals nobody twice. The
//! open chain's watermark (`asked`) only classifies fresh/growth/
//! decay and proves which case it was; it never suppresses.
//!
//! Only the title's main thread acts (learned at its world join,
//! `World_JoinGraphUpdate` 0x14067b774, update list 2 #3, main thread); joins
//! made by job workers are not touched. Only joins that will wait for nodes
//! (graph+0x48 not 0 and graph+0xb0 not 0) count.
//!
//! **Places, all compared byte for byte before anything is written** (the
//! whole switch refuses for an image whose BLAKE3 is not the known build's;
//! bytes also read from game_scarlett_master.exe on disk, 7 Dec):
//! - entry of `TaskGraph_WaitAndReset` 0x145098940 (`56 48 83 ec 20`): hooked
//!   ([`install`]).
//! - the join's end, 0x145098990 `mov dword [rcx+0x48],0` (`c7 41 48 00 00
//!   00 00`, then `eb b3` checked): reached after the wait and from the `je`
//!   at 0x14509897c, never into its middle; rcx = the graph.
//! - read only, as evidence for the pool layout: `Job_CreatePoolN`
//!   0x14582cab0 (pool i at 0x1471bfd00 + i*0x40), `Job_PoolPop` 0x144d9d9f0
//!   (levels +0x18, queues +8, 0x6008 bytes a level), the queue-empty test
//!   0x144d9da50 (push cursor +0 == pop cursor +4), the pop 0x144d9da60 (pop
//!   cursor +4, 2048 slots), `Job_PoolSignalPending` 0x144da4200 (the spill
//!   to pool+0x28) and `Job_PoolWakeWorkers` 0x144da4240 whole (workers +0,
//!   count +0x14, busy +0x10 and event +0x18 of each 0x40-byte record): the
//!   function this switch calls.
//!
//! **Order.** No job runs that would not, no dependency is changed, the
//! worker count stays: only how many of the same workers are awake when the
//! main thread starts to wait.
//!
//! From Gimzzy's LARP by way of SousaTrashBin's larp (GPL-3.0), without its
//! measuring of single graph nodes.

use std::cell::Cell;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::time::{Duration, Instant};

use clancy_loader::callhook::{self, Regs};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    Off,
    Report,
    Queued,
    All,
}

impl Mode {
    fn text(self) -> &'static str {
        match self {
            Mode::Off => "0",
            Mode::Report => "report",
            Mode::Queued => "1",
            Mode::All => "all",
        }
    }
    fn wakes(self) -> bool {
        matches!(self, Mode::Queued | Mode::All)
    }
}

/// `CLANCY_JOINWAKE` as asked (a bad value warns and is off).
fn requested() -> Mode {
    match std::env::var("CLANCY_JOINWAKE")
        .ok()
        .as_deref()
        .map(str::trim)
    {
        None | Some("") | Some("0") => Mode::Off,
        Some("report") => Mode::Report,
        Some("1") => Mode::Queued,
        Some("all") => Mode::All,
        Some(other) => {
            tracing::warn!(
                "join wake (CLANCY_JOINWAKE={other}): not report, 1 or all; nothing placed"
            );
            Mode::Off
        }
    }
}

/// The build these places are for.
const KNOWN_BLAKE3: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";

/// Ticks of [`tsc`] in a millisecond, measured at [`install`].
static TPMS: AtomicU64 = AtomicU64::new(1);

fn tsc() -> u64 {
    // SAFETY: RDTSC has no preconditions on x86_64.
    unsafe { core::arch::x86_64::_rdtsc() }
}

fn below_normal() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL};
    // SAFETY: the pseudo handle of this thread.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

/// Our part of a hook: after a panic in it (said by the panic hook) nothing
/// of ours is done and the title goes on.
fn guard<R: Default>(f: impl FnOnce() -> R) -> R {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).unwrap_or_default()
}

// ---- places (image offsets) ----

const WAIT_RESET: usize = 0x0509_8940;
const WAIT_RESET_PROLOGUE: [u8; 5] = [0x56, 0x48, 0x83, 0xec, 0x20];

const WAIT_END: usize = 0x0509_8990;
const WAIT_END_BYTES: [u8; 7] = [0xc7, 0x41, 0x48, 0x00, 0x00, 0x00, 0x00];
const WAIT_END_AFTER: [u8; 2] = [0xeb, 0xb3];

const CREATE_POOL: usize = 0x0582_cab0;
/// `mov eax,ecx; mov r8,rdx; mov edx,ecx; lea rcx,[0x1471bfd00]; shl rax,6; add rcx,rax`.
const CREATE_POOL_BYTES: [u8; 21] = [
    0x89, 0xc8, 0x49, 0x89, 0xd0, 0x89, 0xca, 0x48, 0x8d, 0x0d, 0x42, 0x32, 0x99, 0x01, 0x48, 0xc1,
    0xe0, 0x06, 0x48, 0x01, 0xc1,
];
const POOL_POP: usize = 0x04d9_d9f0;
const POOL_POP_BYTES: [u8; 33] = [
    0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x48, 0x63, 0x79, 0x18, 0x48, 0x85, 0xff, 0x78, 0x44,
    0x48, 0x69, 0xdf, 0x08, 0x60, 0x00, 0x00, 0x48, 0x89, 0xce, 0x48, 0xff, 0xc7, 0x48, 0x8b, 0x4e,
    0x08,
];
const QUEUE_EMPTY: usize = 0x04d9_da50;
const QUEUE_EMPTY_BYTES: [u8; 11] = [
    0x8b, 0x01, 0x8b, 0x49, 0x04, 0x39, 0xc8, 0x0f, 0x94, 0xc0, 0xc3,
];
const QUEUE_POP: usize = 0x04d9_da60;
const QUEUE_POP_BYTES: [u8; 15] = [
    0x8b, 0x41, 0x04, 0x41, 0x89, 0xc0, 0x89, 0xc2, 0x41, 0x81, 0xe0, 0xff, 0x07, 0x00, 0x00,
];
const SIGNAL_PENDING: usize = 0x04da_4200;
const SIGNAL_BYTES: [u8; 60] = [
    0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x89, 0xd6, 0x48, 0x89, 0xcf, 0x83, 0xc6, 0x0f, 0xc1,
    0xee, //
    0x04, 0x89, 0xf2, 0xe8, 0x28, 0x00, 0x00, 0x00, 0x2b, 0x77, 0x14, 0x85, 0xf6, 0x7e, 0x09,
    0x48, //
    0x8b, 0x4f, 0x28, 0x48, 0x85, 0xc9, 0x75, 0x07, 0x48, 0x83, 0xc4, 0x28, 0x5f, 0x5e, 0xc3,
    0x89, //
    0xf2, 0x48, 0x83, 0xc4, 0x28, 0x5f, 0x5e, 0xe9, 0x04, 0x00, 0x00, 0x00,
];
const WAKE_WORKERS: usize = 0x04da_4240;
const WAKE_BYTES: [u8; 150] = [
    0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xec, 0x20, 0x8b, 0x71, 0x14, 0x48, 0x85,
    0xf6, //
    0x74, 0x79, 0x48, 0x8b, 0x01, 0x39, 0xf2, 0x49, 0x89, 0xf0, 0x0f, 0x4d, 0xd6, 0x49, 0xc1,
    0xe0, //
    0x06, 0x45, 0x31, 0xc9, 0x66, 0x66, 0x66, 0x2e, 0x0f, 0x1f, 0x84, 0x00, 0x00, 0x00, 0x00,
    0x00, //
    0x46, 0x8b, 0x54, 0x08, 0x10, 0x49, 0x83, 0xc1, 0x40, 0x44, 0x29, 0xd2, 0x4d, 0x39, 0xc8,
    0x75, //
    0xef, 0x85, 0xd2, 0x7e, 0x46, 0xbf, 0x01, 0x00, 0x00, 0x00, 0xbb, 0x10, 0x00, 0x00, 0x00,
    0x48, //
    0x8b, 0x01, 0x44, 0x8b, 0x04, 0x18, 0x45, 0x85, 0xc0, 0x75, 0x20, 0xc7, 0x04, 0x18, 0x01,
    0x00, //
    0x00, 0x00, 0xff, 0xca, 0x49, 0x89, 0xce, 0x48, 0x8b, 0x44, 0x18, 0x08, 0x89, 0xd5, 0x48,
    0x89, //
    0xc1, 0xe8, 0x7a, 0x16, 0x26, 0xfb, 0x4c, 0x89, 0xf1, 0x89, 0xea, 0x48, 0x39, 0xf7, 0x73,
    0x0b, //
    0x48, 0xff, 0xc7, 0x48, 0x83, 0xc3, 0x40, 0x85, 0xd2, 0x7f, 0xc4, 0x48, 0x83, 0xc4, 0x20,
    0x5b, //
    0x5d, 0x5f, 0x5e, 0x41, 0x5e, 0xc3,
];

/// The four pool objects (0x40 each) from 0x1471bfd00.
const POOLS: usize = 0x071b_fd00;
const POOL_STRIDE: usize = 0x40;
/// The world join's return address (call at 0x14067b774): the main thread.
const MAIN_JOIN_RET: u64 = 0x0067_b779;

// ---- state ----

static MODE: AtomicU32 = AtomicU32::new(0);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static POOLS_OK: AtomicBool = AtomicBool::new(false);
static BASE: AtomicUsize = AtomicUsize::new(0);
static MAIN_TID: AtomicU32 = AtomicU32::new(0);
static MARK_MS: AtomicU64 = AtomicU64::new(12);
/// Pools 0 / 1 have been seen made (after that, an unreadable one is an error).
static SEEN_MADE: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];

#[derive(Default)]
struct Counters {
    joins: AtomicU64,
    queued0: AtomicU64,
    queued_any: AtomicU64,
    could_help: AtomicU64,
    wake_calls: AtomicU64,
    woken: [AtomicU64; 2],
    woken_spill: AtomicU64,
    would_wake: AtomicU64,
    under_woke: AtomicU64,
    over_woke: AtomicU64,
    under_not: AtomicU64,
    over_not: AtomicU64,
    ticks: AtomicU64,
    ended: AtomicU64,
    longest: AtomicU64,
    bad_pool: AtomicU64,
    bad_link: AtomicU64,
    nested: AtomicU64,
    nested_said: AtomicU64,
    overflow: AtomicU64,
    unmatched: AtomicU64,
    before_main: AtomicU64,
    // V3.8 nested-delta counters (append-only; indices 21+ in take()).
    could_help_outer: AtomicU64,
    could_help_nested: AtomicU64,
    nested_wake_calls: AtomicU64,
    nested_woken: AtomicU64,
    delta_fresh: AtomicU64,
    delta_growth: AtomicU64,
    delta_decay: AtomicU64,
    outer_zero_nested_help: AtomicU64,
    stale_suspect: AtomicU64,
    depth_hist: [AtomicU64; 5],
    would_wake_nested: AtomicU64,
    overflow_wake_calls: AtomicU64,
    // V4.19 join-cause counters (append-only; indices 37+
    // in take()): overflow by age of the stack's bottom
    // (<100 ms / 100 ms-1 s / >1 s: young = legitimate
    // burst, old = stale entry) and ends of unknown
    // graphs while joins are open.
    overflow_age: [AtomicU64; 3],
    end_unknown: AtomicU64,
}

/// Maxima over the window, swapped out by the report thread (not deltas).
static MAX_DEPTH: AtomicU64 = AtomicU64::new(0);
/// V4.19: shallowest depth a join opened at in the window
/// (swapped out by the report thread). Returning to 0
/// between bursts = legitimate depth; staying above 0
/// window after window = a leaked stack entry.
static DEPTH_MIN: AtomicU64 = AtomicU64::new(u64::MAX);
static OUTER_AGE_MAX_MS: AtomicU64 = AtomicU64::new(0);

static C: Counters = Counters {
    joins: AtomicU64::new(0),
    queued0: AtomicU64::new(0),
    queued_any: AtomicU64::new(0),
    could_help: AtomicU64::new(0),
    wake_calls: AtomicU64::new(0),
    woken: [AtomicU64::new(0), AtomicU64::new(0)],
    woken_spill: AtomicU64::new(0),
    would_wake: AtomicU64::new(0),
    under_woke: AtomicU64::new(0),
    over_woke: AtomicU64::new(0),
    under_not: AtomicU64::new(0),
    over_not: AtomicU64::new(0),
    ticks: AtomicU64::new(0),
    ended: AtomicU64::new(0),
    longest: AtomicU64::new(0),
    bad_pool: AtomicU64::new(0),
    bad_link: AtomicU64::new(0),
    nested: AtomicU64::new(0),
    nested_said: AtomicU64::new(0),
    overflow: AtomicU64::new(0),
    unmatched: AtomicU64::new(0),
    before_main: AtomicU64::new(0),
    could_help_outer: AtomicU64::new(0),
    could_help_nested: AtomicU64::new(0),
    nested_wake_calls: AtomicU64::new(0),
    nested_woken: AtomicU64::new(0),
    delta_fresh: AtomicU64::new(0),
    delta_growth: AtomicU64::new(0),
    delta_decay: AtomicU64::new(0),
    outer_zero_nested_help: AtomicU64::new(0),
    stale_suspect: AtomicU64::new(0),
    depth_hist: [
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
        AtomicU64::new(0),
    ],
    would_wake_nested: AtomicU64::new(0),
    overflow_wake_calls: AtomicU64::new(0),
    overflow_age: [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)],
    end_unknown: AtomicU64::new(0),
};

/// One open join: graph, start in ticks, whether this chain woke
/// someone during it (itself or a nested join of it), and the wake
/// watermark -- the largest ask already made by any join of the open
/// chain, per pool and for the spill link. The watermark classifies
/// a nested wake as fresh/growth/decay; it never suppresses one.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct Open {
    graph: u64,
    start: u64,
    woke: bool,
    asked: [u32; 2],
    asked_spill: u32,
    spill_pool: u8, // u8::MAX = none
    /// V4.24 join-wait cause at entry (`wait_cause`) and
    /// whether it opened inside another join.
    cause: u8,
    nested: bool,
}

impl Open {
    fn new(graph: u64, start: u64) -> Open {
        Open { graph, start, spill_pool: u8::MAX, cause: CAUSE_UNKNOWN, ..Default::default() }
    }
}

/// The joins this thread is in, outermost first, and how many: a
/// stack, not one slot, so a join opened inside another (the main
/// thread helping run a node that joins a sub-graph) keeps the outer
/// join's duration instead of overwriting it.
type OpenStack = ([Open; 8], usize);

thread_local! {
    static OPEN: Cell<OpenStack> = const {
        Cell::new((
            [Open { graph: 0, start: 0, woke: false, asked: [0; 2], asked_spill: 0, spill_pool: u8::MAX, cause: CAUSE_UNKNOWN, nested: false }; 8],
            0,
        ))
    };
}

/// The chain watermark over the open joins: per-pool max ask, and the
/// spill ask with the pool it was for.
fn ancestor_asked(stack: &OpenStack) -> ([u32; 2], u32, u8) {
    let depth = stack.1.min(stack.0.len());
    let mut asked = [0u32; 2];
    let (mut spill, mut spill_pool) = (0u32, u8::MAX);
    for e in &stack.0[..depth] {
        asked[0] = asked[0].max(e.asked[0]);
        asked[1] = asked[1].max(e.asked[1]);
        if e.asked_spill > spill {
            spill = e.asked_spill;
            spill_pool = e.spill_pool;
        }
    }
    (asked, spill, spill_pool)
}

/// Records a wake plan in every open join of the chain, so a later
/// sibling nested join classifies against the max already asked even
/// after the join that asked has ended, and each outer join's
/// duration is split woke/not by whether its chain woke anyone.
fn write_back(stack: &mut OpenStack, asked: [u32; 2], spill: u32, spill_pool: u8, woke: bool) {
    let depth = stack.1.min(stack.0.len());
    for e in &mut stack.0[..depth] {
        e.asked[0] = e.asked[0].max(asked[0]);
        e.asked[1] = e.asked[1].max(asked[1]);
        if spill > 0 && (e.spill_pool == spill_pool || spill >= e.asked_spill) {
            e.asked_spill = e.asked_spill.max(spill);
            e.spill_pool = spill_pool;
        }
        e.woke |= woke;
    }
}

/// Pushes a join; the depth it opened at (above 0: inside another), or
/// `Err` when the stack is full (that join's duration is then lost, counted
/// as overflow by the caller).
fn open_push(stack: &mut OpenStack, entry: Open) -> Result<usize, ()> {
    let depth = stack.1.min(stack.0.len());
    if depth == stack.0.len() {
        return Err(());
    }
    stack.0[depth] = entry;
    stack.1 = depth + 1;
    Ok(depth)
}

/// Takes `graph`'s join off the stack, most recent first: its entry and
/// whether it was not the innermost (an end out of order: the inner join's
/// end hook was missed, or its graph address was reused). `None` when this
/// thread never opened it (another thread's join, or one that would not
/// wait and was never pushed): not an error, and not counted.
fn open_pop(stack: &mut OpenStack, graph: u64) -> Option<(Open, bool)> {
    let depth = stack.1.min(stack.0.len());
    let pos = (0..depth).rev().find(|&i| stack.0[i].graph == graph)?;
    let entry = stack.0[pos];
    for i in pos..depth - 1 {
        stack.0[i] = stack.0[i + 1];
    }
    stack.0[depth - 1] = Open::new(0, 0);
    stack.1 = depth - 1;
    Some((entry, pos != depth - 1))
}

// ---- V4.24 join wait stats (`CLANCY_JOIN_WAIT_STATS`) ----
// The residual wait by cause, counted at entry (the pools'
// state the wake decision already read) and closed at the
// join's end with its duration. Atomics only, no lock on
// the join path; the line rides the existing 30 s report.
pub(crate) const CAUSE_QUEUED_SLEEPING: u8 = 0;
pub(crate) const CAUSE_QUEUED_ALL_BUSY: u8 = 1;
pub(crate) const CAUSE_NO_QUEUE: u8 = 2;
pub(crate) const CAUSE_UNKNOWN: u8 = 3;
const CAUSES: usize = 4;
/// Wait histogram edges in ms (8 buckets).
const WAIT_EDGES_MS: [u64; 7] = [0, 1, 2, 4, 8, 16, 32];

/// Whether the join-wait counter is on (read once).
fn join_wait_stats() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("CLANCY_JOIN_WAIT_STATS")
            .is_ok_and(|v| matches!(v.trim(), "1" | "on" | "true"))
    })
}

/// The cause of a join's wait from the pools at its entry,
/// pure: a queued job with a sleeping worker (a wake could
/// help), queued with every worker busy, no queue at all
/// (waiting on running nodes or a producer), or a pool
/// that could not be read.
fn wait_cause(pools: [Option<PoolState>; 2]) -> u8 {
    if pools.iter().any(Option::is_none) {
        return CAUSE_UNKNOWN;
    }
    let queued = pools.iter().flatten().any(|p| p.queued > 0);
    if !queued {
        return CAUSE_NO_QUEUE;
    }
    if pools.iter().flatten().any(|p| p.queued > 0 && p.busy < p.n) {
        CAUSE_QUEUED_SLEEPING
    } else {
        CAUSE_QUEUED_ALL_BUSY
    }
}

/// Histogram bucket of a wait in ms, pure.
fn wait_bucket(ms: u64) -> usize {
    WAIT_EDGES_MS.iter().position(|&e| ms <= e).unwrap_or(WAIT_EDGES_MS.len())
}

#[derive(Default)]
struct WaitCounters {
    joins: [AtomicU64; CAUSES],
    ticks: [AtomicU64; CAUSES],
    nested_joins: AtomicU64,
    nested_ticks: AtomicU64,
    woke_joins: AtomicU64,
    woke_ticks: AtomicU64,
    hist: [AtomicU64; 8],
    queued_pool: [AtomicU64; 2],
    queued_joins_pool: [AtomicU64; 2],
    sleeping_pool: [AtomicU64; 2],
}

static W: WaitCounters = WaitCounters {
    joins: [const { AtomicU64::new(0) }; CAUSES],
    ticks: [const { AtomicU64::new(0) }; CAUSES],
    nested_joins: AtomicU64::new(0),
    nested_ticks: AtomicU64::new(0),
    woke_joins: AtomicU64::new(0),
    woke_ticks: AtomicU64::new(0),
    hist: [const { AtomicU64::new(0) }; 8],
    queued_pool: [const { AtomicU64::new(0) }; 2],
    queued_joins_pool: [const { AtomicU64::new(0) }; 2],
    sleeping_pool: [const { AtomicU64::new(0) }; 2],
};

/// The `join wait v1` line for one 30 s window, pure.
/// `d` is the window's deltas in `wait_take` order.
fn wait_line(d: &[u64], tpms: f64) -> String {
    let mean = |ticks: u64, joins: u64| {
        if joins > 0 { ticks as f64 / joins as f64 / tpms } else { 0.0 }
    };
    let hist: Vec<String> = d[14..22].iter().map(u64::to_string).collect();
    format!(
        "join wait v1 (CLANCY_JOIN_WAIT_STATS) joins={} queued_sleeping={} ({:.2} ms) \
         queued_all_busy={} ({:.2} ms) no_queue={} ({:.2} ms) unknown={} ({:.2} ms) \
         nested={} ({:.2} ms) woke={} ({:.2} ms) \
         wait_hist_ms<=0/1/2/4/8/16/32/32+={} \
         pool0_queued_joins={} pool0_queued_avg={:.1} pool0_sleeping_avg={:.1} \
         pool1_queued_joins={} pool1_queued_avg={:.1} pool1_sleeping_avg={:.1}",
        d[0] + d[1] + d[2] + d[3],
        d[0], mean(d[4], d[0]),
        d[1], mean(d[5], d[1]),
        d[2], mean(d[6], d[2]),
        d[3], mean(d[7], d[3]),
        d[8], mean(d[9], d[8]),
        d[10], mean(d[11], d[10]),
        hist.join("/"),
        d[24],
        if d[24] > 0 { d[22] as f64 / d[24] as f64 } else { 0.0 },
        if d[24] > 0 { d[26] as f64 / d[24] as f64 } else { 0.0 },
        d[25],
        if d[25] > 0 { d[23] as f64 / d[25] as f64 } else { 0.0 },
        if d[25] > 0 { d[27] as f64 / d[25] as f64 } else { 0.0 },
    )
}

const WAIT_N: usize = 28;

fn wait_take() -> [u64; WAIT_N] {
    [
        W.joins[0].load(Relaxed), W.joins[1].load(Relaxed),
        W.joins[2].load(Relaxed), W.joins[3].load(Relaxed),
        W.ticks[0].load(Relaxed), W.ticks[1].load(Relaxed),
        W.ticks[2].load(Relaxed), W.ticks[3].load(Relaxed),
        W.nested_joins.load(Relaxed), W.nested_ticks.load(Relaxed),
        W.woke_joins.load(Relaxed), W.woke_ticks.load(Relaxed),
        0, 0,
        W.hist[0].load(Relaxed), W.hist[1].load(Relaxed),
        W.hist[2].load(Relaxed), W.hist[3].load(Relaxed),
        W.hist[4].load(Relaxed), W.hist[5].load(Relaxed),
        W.hist[6].load(Relaxed), W.hist[7].load(Relaxed),
        W.queued_pool[0].load(Relaxed), W.queued_pool[1].load(Relaxed),
        W.queued_joins_pool[0].load(Relaxed),
        W.queued_joins_pool[1].load(Relaxed),
        W.sleeping_pool[0].load(Relaxed), W.sleeping_pool[1].load(Relaxed),
    ]
}

fn mode() -> Mode {
    match MODE.load(Relaxed) {
        1 => Mode::Report,
        2 => Mode::Queued,
        3 => Mode::All,
        _ => Mode::Off,
    }
}

/// Whether the join hook should call [`entered`].
fn active() -> bool {
    ACTIVE.load(Relaxed)
}

/// Whether the pool layout was verified.
fn pools_ok() -> bool {
    POOLS_OK.load(Relaxed)
}

// ---- the pools ----

/// A pool's state as read: workers, busy flags set, jobs queued (all levels).
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
struct PoolState {
    n: u32,
    busy: u32,
    queued: u32,
}

fn pool_addr(i: usize) -> usize {
    BASE.load(Relaxed) + POOLS + i * POOL_STRIDE
}

/// Jobs queued from each level's (push, pop) cursors (a pair read out of
/// order, or past the ring's 2048, counts nothing).
fn queued_from(cursors: &[(u32, u32)]) -> u32 {
    cursors
        .iter()
        .map(|&(push, pop)| push.wrapping_sub(pop))
        .filter(|&d| d <= 2048)
        .sum()
}

/// Pool `i`'s state, if it is made and looks as the title makes it (its
/// index at +0x10 is `i`, 1-64 workers, 0-15 levels, both arrays set).
fn state(i: usize) -> Option<PoolState> {
    if !pools_ok() || i > 3 {
        return None;
    }
    let p = pool_addr(i);
    // SAFETY: the pool objects are in the image's .data (checked layout,
    // see the module); the arrays they point to are the title's, made once
    // at process init and kept.
    unsafe {
        let workers = (p as *const usize).read_volatile();
        let queues = ((p + 8) as *const usize).read_volatile();
        let index = ((p + 0x10) as *const u32).read_volatile();
        let n = ((p + 0x14) as *const u32).read_volatile();
        let levels = ((p + 0x18) as *const i32).read_volatile();
        if workers == 0
            || queues == 0
            || index as usize != i
            || !(1..=64).contains(&n)
            || !(0..16).contains(&levels)
        {
            return None;
        }
        let busy = (0..n as usize)
            .map(|k| {
                ((workers + k * 0x40 + 0x10) as *const u32)
                    .read_volatile()
                    .min(1)
            })
            .sum();
        let mut cursors = [(0u32, 0u32); 16];
        for (l, c) in cursors.iter_mut().enumerate().take(levels as usize + 1) {
            let q = queues + l * 0x6008;
            *c = (
                (q as *const u32).read_volatile(),
                ((q + 4) as *const u32).read_volatile(),
            );
        }
        Some(PoolState {
            n,
            busy,
            queued: queued_from(&cursors[..levels as usize + 1]),
        })
    }
}

type WakeFn = unsafe extern "C" fn(u64, u32);

/// Calls the title's wake loop (`Job_PoolWakeWorkers`, rcx = pool, edx =
/// the workers asked for, busy ones included).
fn title_wake(pool: usize, ask: u32) {
    // SAFETY: the function compared whole at install; the pool is a made
    // pool object (checked by [`state`] just before).
    unsafe {
        let f: WakeFn = std::mem::transmute::<usize, WakeFn>(BASE.load(Relaxed) + WAKE_WORKERS);
        f(pool as u64, ask);
    }
}

/// Whether a join may call [`title_wake`]: any depth of a waking
/// mode (V3.8 nested delta). Report/off never wake.
fn should_wake(m: Mode) -> bool {
    m.wakes()
}

/// How a wake's demand relates to what the open chain already asked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Delta {
    Fresh,
    Growth,
    Decay,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Wake {
    ask: u32,
    signal: u32,
    delta: Delta,
}

/// The wake decision for one pool, pure: ask for the demand, signal
/// the part above busy, classify against the chain watermark
/// `asked`. `None` when there is nothing to signal (no queue, or
/// every worker already busy -- a wake cannot help either way).
fn wake_delta(mode: Mode, p: PoolState, asked: u32) -> Option<Wake> {
    if !mode.wakes() {
        return None;
    }
    let ask = match mode {
        Mode::All => p.n,
        _ => (p.busy + p.queued).min(p.n),
    };
    let signal = ask.saturating_sub(p.busy);
    if signal == 0 {
        return None;
    }
    let delta = if asked == 0 {
        Delta::Fresh
    } else if ask > asked {
        Delta::Growth
    } else {
        // busy < ask <= asked: coverage the chain asked for lapsed.
        Delta::Decay
    };
    Some(Wake { ask, signal, delta })
}

fn count_delta(delta: Delta) {
    let c = match delta {
        Delta::Fresh => &C.delta_fresh,
        Delta::Growth => &C.delta_growth,
        Delta::Decay => &C.delta_decay,
    };
    c.fetch_add(1, Relaxed);
}

// ---- the join ----

fn ticks_ms() -> u64 {
    TPMS.load(Relaxed).max(1)
}

/// From the `TaskGraph_WaitAndReset` entry hook: `count` = graph+0x48,
/// `nodes` = graph+0xb0, `ret_off` = the return address minus the image.
fn entered(graph: u64, ret_off: u64, count: u32, nodes: u32, t: u64) {
    // SAFETY: a plain query.
    let tid = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    let main = MAIN_TID.load(Relaxed);
    if main == 0 {
        if ret_off == MAIN_JOIN_RET {
            MAIN_TID.store(tid, Relaxed);
        } else {
            if count != 0 && nodes != 0 {
                C.before_main.fetch_add(1, Relaxed);
            }
            return;
        }
    } else if main != tid {
        return;
    }
    if count == 0 || nodes == 0 {
        return;
    }
    let m = mode();
    let stack0 = OPEN.try_with(Cell::get).unwrap_or_default();
    let depth = stack0.1.min(stack0.0.len());
    // Our part, guarded; the title's wake loop is called outside the guard.
    // Returns the plan, this join's watermark entry fields, and whether
    // the plan wakes anyone.
    let (plan, asked, asked_spill, spill_pool, woke, cause): (
        [(usize, u32); 3],
        [u32; 2],
        u32,
        u8,
        bool,
        u8,
    ) = guard(|| {
        C.joins.fetch_add(1, Relaxed);
        C.depth_hist[depth.min(4)].fetch_add(1, Relaxed);
        MAX_DEPTH.fetch_max(depth as u64, Relaxed);
        DEPTH_MIN.fetch_min(depth as u64, Relaxed);
        if depth > 0 {
            C.nested.fetch_add(1, Relaxed);
            let age_ms = t.saturating_sub(stack0.0[0].start) / ticks_ms();
            OUTER_AGE_MAX_MS.fetch_max(age_ms, Relaxed);
            if age_ms >= 1000 {
                // Signature of a stale stack entry (a missed end hook):
                // counted, never acted on, not in MUST BE ZERO.
                C.stale_suspect.fetch_add(1, Relaxed);
            }
            // The first few, to tell real re-entry (depth 2, the same
            // return) from a stale entry (depth growing, never back).
            if C.nested_said.fetch_add(1, Relaxed) < 8 {
                let outer = stack0.0[..depth].last().map_or(0, |e| e.graph);
                tracing::warn!(
                    "join wake: join opened inside another: depth {depth}, outer graph {outer:#x}, inner graph {graph:#x}, inner return title+{ret_off:#x}"
                );
            }
        }
        let (anc_asked, anc_spill, anc_spill_pool) = ancestor_asked(&stack0);
        let mut plan = [(0usize, 0u32); 3];
        let s: [Option<PoolState>; 2] = [state(0), state(1)];
        // V4.24 join wait: the cause from the same pool
        // read the wake decision uses; counted at the end
        // with the duration. No lock, no wake change.
        let cause = wait_cause(s);
        if join_wait_stats() {
            for i in 0..2 {
                if let Some(p) = s[i] {
                    if p.queued > 0 {
                        W.queued_joins_pool[i].fetch_add(1, Relaxed);
                        W.queued_pool[i].fetch_add(u64::from(p.queued), Relaxed);
                        W.sleeping_pool[i]
                            .fetch_add(u64::from(p.n.saturating_sub(p.busy)), Relaxed);
                    }
                }
            }
        }
        for i in 0..2 {
            if s[i].is_some() {
                SEEN_MADE[i].store(true, Relaxed);
            } else if SEEN_MADE[i].load(Relaxed) {
                C.bad_pool.fetch_add(1, Relaxed);
            }
        }
        if s[0].is_some_and(|p| p.queued > 0) {
            C.queued0.fetch_add(1, Relaxed);
        }
        if s.iter().flatten().any(|p| p.queued > 0) {
            C.queued_any.fetch_add(1, Relaxed);
        }
        let could_help = s.iter().flatten().any(|p| p.queued > 0 && p.busy < p.n);
        if could_help {
            C.could_help.fetch_add(1, Relaxed);
            if depth == 0 {
                C.could_help_outer.fetch_add(1, Relaxed);
            } else {
                C.could_help_nested.fetch_add(1, Relaxed);
                if anc_asked == [0, 0] && anc_spill == 0 {
                    C.outer_zero_nested_help.fetch_add(1, Relaxed);
                }
            }
        }
        // The plan, at any depth: each pool's delta wake. Own signals
        // are counted per pool; the spill's share separately, so the
        // line's total is the final plan's signal, never double-counted
        // when the spill merges into pool 1's entry.
        let mut own_ask = [0u32; 2];
        let mut own_signal = 0u64;
        for i in 0..2 {
            if let Some(p) = s[i] {
                if m == Mode::Report {
                    // What `1` would signal now, nested included.
                    let would = (p.busy + p.queued).min(p.n).saturating_sub(p.busy);
                    C.would_wake.fetch_add(u64::from(would), Relaxed);
                    if depth > 0 {
                        C.would_wake_nested.fetch_add(u64::from(would), Relaxed);
                    }
                } else if let Some(w) = wake_delta(m, p, anc_asked[i]) {
                    plan[i] = (pool_addr(i), w.ask);
                    own_ask[i] = w.ask;
                    own_signal += u64::from(w.signal);
                    C.woken[i].fetch_add(u64::from(w.signal), Relaxed);
                    count_delta(w.delta);
                }
            }
        }
        // Pool 0's demand above its workers, to its linked pool (as the
        // title's signal spills it), at any depth in mode `1`.
        let (mut spill_ask, mut spill_pool) = (0u32, u8::MAX);
        let mut spill_signal = 0u64;
        if m == Mode::Queued
            && let Some(p) = s[0]
        {
            let excess = (p.busy + p.queued).saturating_sub(p.n);
            if excess > 0 {
                // SAFETY: pool 0's object (made, checked by `state`).
                let link = unsafe { ((pool_addr(0) + 0x28) as *const usize).read_volatile() };
                if link != 0 {
                    match (0..4).find(|&k| pool_addr(k) == link) {
                        Some(k) if k != 0 => {
                            if let Some(q) = state(k) {
                                let ask = (q.busy + excess).min(q.n);
                                let wake = ask.saturating_sub(q.busy);
                                if wake > 0 {
                                    // The spill's own share: above pool
                                    // k's own demand and its busy count.
                                    let own_demand = if k < 2 {
                                        s[k].map_or(0, |p| (p.busy + p.queued).min(p.n))
                                    } else {
                                        0
                                    };
                                    spill_signal =
                                        u64::from(ask.saturating_sub(own_demand.max(q.busy)));
                                    if k == 1 && plan[1].0 != 0 {
                                        plan[1].1 = plan[1].1.max(ask);
                                    } else {
                                        plan[2] = (link, ask);
                                    }
                                    spill_ask = ask;
                                    spill_pool = k as u8;
                                    C.woken_spill.fetch_add(spill_signal, Relaxed);
                                    let anc = if anc_spill_pool == k as u8 { anc_spill } else { 0 };
                                    count_delta(if anc == 0 {
                                        Delta::Fresh
                                    } else if ask > anc {
                                        Delta::Growth
                                    } else {
                                        Delta::Decay
                                    });
                                }
                            } else {
                                C.bad_pool.fetch_add(1, Relaxed);
                            }
                        }
                        Some(_) => {}
                        None => {
                            C.bad_link.fetch_add(1, Relaxed);
                        }
                    }
                }
            }
        }
        if depth > 0 {
            C.nested_woken.fetch_add(own_signal + spill_signal, Relaxed);
        }
        let woke = plan.iter().any(|p| p.0 != 0);
        let asked = [anc_asked[0].max(own_ask[0]), anc_asked[1].max(own_ask[1])];
        let asked_spill = anc_spill.max(spill_ask);
        let spill_pool = if spill_ask > 0 { spill_pool } else { anc_spill_pool };
        // Write the watermark back into the open chain before pushing:
        // siblings classify against it, outers split woke/not by it.
        let _ = OPEN.try_with(|o| {
            let mut stack = o.get();
            write_back(&mut stack, own_ask, spill_ask, spill_pool, woke);
            o.set(stack);
        });
        (plan, asked, asked_spill, spill_pool, woke, cause)
    });
    if should_wake(m) {
        for &(pool, ask) in plan.iter().filter(|p| p.0 != 0) {
            C.wake_calls.fetch_add(1, Relaxed);
            if depth > 0 {
                C.nested_wake_calls.fetch_add(1, Relaxed);
            }
            if depth >= 8 {
                // The wake went out even though this join gets no stack
                // entry (overflow): counted, not suppressed.
                C.overflow_wake_calls.fetch_add(1, Relaxed);
            }
            title_wake(pool, ask);
        }
    }
    let entry = Open {
        graph,
        start: t,
        woke,
        asked,
        asked_spill,
        spill_pool,
        cause,
        nested: depth > 0,
    };
    let pushed = OPEN.try_with(|o| {
        let mut stack = o.get();
        let ok = open_push(&mut stack, entry).is_ok();
        o.set(stack);
        ok
    });
    if matches!(pushed, Ok(false)) {
        C.overflow.fetch_add(1, Relaxed);
        // V4.19: age of the stack's bottom at the overflow.
        let age_ms = if depth > 0 {
            t.saturating_sub(stack0.0[0].start) / ticks_ms()
        } else {
            0
        };
        let bucket = if age_ms < 100 { 0 } else if age_ms < 1000 { 1 } else { 2 };
        C.overflow_age[bucket].fetch_add(1, Relaxed);
    }
}
/// The join's end (0x145098990, rcx = the graph), any thread. Only an end
/// out of order counts as unmatched: this hook also fires for joins this
/// thread never opened (other threads', and ones that would not wait).
unsafe extern "C" fn ended(regs: *mut Regs) {
    // SAFETY: `callhook`'s saved registers.
    let graph = unsafe { (*regs).rcx };
    let Ok(mut stack) = OPEN.try_with(Cell::get) else {
        return;
    };
    let depth_before = stack.1.min(stack.0.len());
    let Some((open, out_of_order)) = open_pop(&mut stack, graph) else {
        // V4.19: an end for a graph this thread never
        // opened, while joins are open: candidate end of
        // an overflowed join, or a reused graph address.
        // Counted only; the silent path is unchanged.
        if depth_before > 0 {
            C.end_unknown.fetch_add(1, Relaxed);
        }
        return;
    };
    let _ = OPEN.try_with(|o| o.set(stack));
    if out_of_order {
        C.unmatched.fetch_add(1, Relaxed);
    }
    let t = tsc();
    guard(|| {
        let d = t.saturating_sub(open.start);
        let over = d >= MARK_MS.load(Relaxed) * ticks_ms();
        let c = match (open.woke, over) {
            (true, false) => &C.under_woke,
            (true, true) => &C.over_woke,
            (false, false) => &C.under_not,
            (false, true) => &C.over_not,
        };
        c.fetch_add(1, Relaxed);
        C.ended.fetch_add(1, Relaxed);
        C.ticks.fetch_add(d, Relaxed);
        C.longest.fetch_max(d, Relaxed);
        if join_wait_stats() {
            let cause = (open.cause as usize).min(CAUSES - 1);
            W.joins[cause].fetch_add(1, Relaxed);
            W.ticks[cause].fetch_add(d, Relaxed);
            if open.nested {
                W.nested_joins.fetch_add(1, Relaxed);
                W.nested_ticks.fetch_add(d, Relaxed);
            }
            if open.woke {
                W.woke_joins.fetch_add(1, Relaxed);
                W.woke_ticks.fetch_add(d, Relaxed);
            }
            W.hist[wait_bucket(d / ticks_ms())].fetch_add(1, Relaxed);
        }
    });
}

// ---- install ----

/// Checks the pool layout's evidence (once; read only). Logs the first
/// difference.
///
/// # Safety
/// `base` is the mapped title image.
unsafe fn verify_pools(base: usize) -> bool {
    BASE.store(base, Relaxed);
    let checks: [(&str, usize, &[u8]); 7] = [
        ("Job_CreatePoolN", CREATE_POOL, &CREATE_POOL_BYTES),
        ("Job_PoolPop", POOL_POP, &POOL_POP_BYTES),
        ("the queue-empty test", QUEUE_EMPTY, &QUEUE_EMPTY_BYTES),
        ("Job_QueuePop", QUEUE_POP, &QUEUE_POP_BYTES),
        ("Job_PoolSignalPending", SIGNAL_PENDING, &SIGNAL_BYTES),
        ("Job_PoolWakeWorkers", WAKE_WORKERS, &WAKE_BYTES),
        ("TaskGraph_WaitAndReset's end", WAIT_END, &WAIT_END_BYTES),
    ];
    for (what, off, want) in checks {
        // SAFETY: inside the mapped image (the caller's promise).
        let found = unsafe { std::slice::from_raw_parts((base + off) as *const u8, want.len()) };
        if found != want {
            let text = format!(
                "join wake: {what} at {:#x} is {found:02x?}, expected {want:02x?}: the job pools' layout is not the one known; pool states are not read",
                0x1_4000_0000usize + off
            );
            eprintln!("{text}");
            tracing::warn!("{text}");
            return false;
        }
    }
    POOLS_OK.store(true, Relaxed);
    true
}

/// Places the join's end hook and starts the counters' thread, for `mode`
/// (from [`requested`]), after [`install`] checked the image's hash and the
/// entry hook was placed.
///
/// # Safety
/// `base` is the mapped title image and no title code runs yet.
unsafe fn setup(base: usize, mut mode: Mode) -> bool {
    if mode == Mode::Off {
        return false;
    }
    let asked = mode.text();
    let refused = |e: &str| {
        let text = format!(
            "join wake (CLANCY_JOINWAKE={asked}): refused: {e}; nothing placed (the title's wake rule is unchanged)"
        );
        eprintln!("{text}");
        tracing::warn!("{text}");
    };
    if !pools_ok() {
        refused("the job pools' code is not the known bytes");
        return false;
    }
    // SAFETY: inside the mapped image.
    let after = unsafe {
        std::slice::from_raw_parts((base + WAIT_END + WAIT_END_BYTES.len()) as *const u8, 2)
    };
    if after != WAIT_END_AFTER {
        refused(&format!(
            "the bytes after 0x145098990 are {after:02x?}, expected {WAIT_END_AFTER:02x?}"
        ));
        return false;
    }
    if let Some(v) = std::env::var("CLANCY_JOINWAKE_MS")
        .ok()
        .and_then(|v| v.trim().parse::<u64>().ok())
    {
        MARK_MS.store(v.clamp(1, 1000), Relaxed);
    }
    // SAFETY: the caller's promise; the bytes are compared again there.
    // WAIT_END is mid-function: WaitAndReset's prologue (`push rsi;
    // sub rsp, 0x20`) has already aligned rsp, so this must be
    // `hook_mid`, not `hook_entry` -- the entry thunk called `ended`
    // with the stack off by 8 and V3.8 faulted on its first `movaps`
    // spill of the open-join stack copy (also in report mode, which
    // places this hook too).
    if let Err(e) = unsafe { callhook::hook_mid(base + WAIT_END, &WAIT_END_BYTES, ended) } {
        // Without the end the durations are missing; the wake itself would
        // still work, but a switch that cannot show its effect is refused.
        refused(&format!("the join's end at 0x145098990 not hooked ({e})"));
        mode = Mode::Off;
    }
    if mode == Mode::Off {
        return false;
    }
    MODE.store(
        match mode {
            Mode::Report => 1,
            Mode::Queued => 2,
            Mode::All => 3,
            Mode::Off => 0,
        },
        Relaxed,
    );
    ACTIVE.store(true, Relaxed);
    tracing::info!(
        "join wake (CLANCY_JOINWAKE={}, mark {} ms): placed: the join's end 0x145098990 (with the TaskGraph_WaitAndReset entry \
         0x145098940); {}; acts on the title's main thread only (learned at the world join 0x14067b774); a `join wake:` line every 30 s",
        mode.text(),
        MARK_MS.load(Relaxed),
        match mode {
            Mode::Report => "report only: nothing is woken",
            Mode::Queued =>
                "at a join whose graph is not done, nested joins included, pools 0 and 1 ask the title's wake loop 0x144da4240 for min(busy + queued, workers) -- only the demand above what the open joins already asked, or re-asking what sleeping workers let lapse -- pool 0's excess to its linked pool (+0x28)",
            _ =>
                "at a join whose graph is not done, every sleeping worker of pools 0 and 1 is signalled (the title's wake loop 0x144da4240)",
        }
    );
    let _ = std::thread::Builder::new()
        .name("larp-join-wake".into())
        .spawn(|| {
            below_normal();
            let mut before = take();
            let mut wait_before = wait_take();
            loop {
                std::thread::sleep(Duration::from_secs(30));
                let now = take();
                let d: Vec<u64> = now
                    .iter()
                    .zip(before.iter())
                    .map(|(a, b)| a.wrapping_sub(*b))
                    .collect();
                before = now;
                if std::panic::catch_unwind(|| line(&d, ": 30 s", Some(C.longest.swap(0, Relaxed)), MAX_DEPTH.swap(0, Relaxed), OUTER_AGE_MAX_MS.swap(0, Relaxed), DEPTH_MIN.swap(u64::MAX, Relaxed))).is_err() {
                    return;
                }
                if join_wait_stats() {
                    let wait_now = wait_take();
                    let wd: Vec<u64> = wait_now
                        .iter()
                        .zip(wait_before.iter())
                        .map(|(a, b)| a.wrapping_sub(*b))
                        .collect();
                    wait_before = wait_now;
                    tracing::info!("{}", wait_line(&wd, ticks_ms() as f64));
                }
            }
        });
    true
}

const N: usize = 41;

fn take() -> [u64; N] {
    [
        C.joins.load(Relaxed),
        C.queued0.load(Relaxed),
        C.queued_any.load(Relaxed),
        C.could_help.load(Relaxed),
        C.wake_calls.load(Relaxed),
        C.woken[0].load(Relaxed),
        C.woken[1].load(Relaxed),
        C.woken_spill.load(Relaxed),
        C.would_wake.load(Relaxed),
        C.under_woke.load(Relaxed),
        C.over_woke.load(Relaxed),
        C.under_not.load(Relaxed),
        C.over_not.load(Relaxed),
        C.ticks.load(Relaxed),
        C.ended.load(Relaxed),
        C.bad_pool.load(Relaxed),
        C.bad_link.load(Relaxed),
        C.nested.load(Relaxed),
        C.before_main.load(Relaxed),
        C.overflow.load(Relaxed),
        C.unmatched.load(Relaxed),
        C.could_help_outer.load(Relaxed),
        C.could_help_nested.load(Relaxed),
        C.nested_wake_calls.load(Relaxed),
        C.nested_woken.load(Relaxed),
        C.delta_fresh.load(Relaxed),
        C.delta_growth.load(Relaxed),
        C.delta_decay.load(Relaxed),
        C.outer_zero_nested_help.load(Relaxed),
        C.stale_suspect.load(Relaxed),
        C.depth_hist[0].load(Relaxed),
        C.depth_hist[1].load(Relaxed),
        C.depth_hist[2].load(Relaxed),
        C.depth_hist[3].load(Relaxed),
        C.depth_hist[4].load(Relaxed),
        C.would_wake_nested.load(Relaxed),
        C.overflow_wake_calls.load(Relaxed),
        C.overflow_age[0].load(Relaxed),
        C.overflow_age[1].load(Relaxed),
        C.overflow_age[2].load(Relaxed),
        C.end_unknown.load(Relaxed),
    ]
}

fn line(d: &[u64], when: &str, longest: Option<u64>, max_depth: u64, outer_age_max_ms: u64, depth_min: u64) {
    let tpms = ticks_ms() as f64;
    let m = mode();
    let mark = MARK_MS.load(Relaxed);
    let wakes = match m {
        Mode::Report => format!("report only: a `1` wake would signal {} workers", d[8]),
        _ => format!(
            "wake calls {}, workers woken {} (pool 0 {}, pool 1 {}, spill to the linked pool {})",
            d[4],
            d[5] + d[6] + d[7],
            d[5],
            d[6],
            d[7]
        ),
    };
    let longest = longest
        .map(|l| format!(", longest {:.1} ms", l as f64 / tpms))
        .unwrap_or_default();
    tracing::info!(
        "join wake (CLANCY_JOINWAKE={}, mark {mark} ms){when}: main-thread joins with the graph not done {} (pool 0 had queued jobs at the \
         start in {}, any of pools 0/1 in {}, queued while a worker's flag was clear in {} = a wake could help); {wakes}; joins ended under \
         {mark} ms {} / over {} (with a wake {} / {}, without {} / {}), mean {:.2} ms{longest}; MUST BE ZERO: pool not as made at a join {}, \
         linked pool unknown {}, join stack overflow {}, join end unmatched {}; join opened inside another {}; joins before the main thread was known {}",
        m.text(),
        d[0],
        d[1],
        d[2],
        d[3],
        d[9] + d[11],
        d[10] + d[12],
        d[9],
        d[10],
        d[11],
        d[12],
        if d[14] > 0 {
            d[13] as f64 / d[14] as f64 / tpms
        } else {
            0.0
        },
        d[15],
        d[16],
        d[19],
        d[20],
        d[17],
        d[18],
    );
    // V3.8 nested-delta segment, appended: fields above keep their
    // meaning for window-to-window comparison with V3.6/V3.7 logs.
    tracing::info!(
        "join wake nested delta: depth 0/1/2/3/4+ {}/{}/{}/{}/{} (max {max_depth}, oldest open {outer_age_max_ms} ms); \
         could-help outer {} nested {} (outer asked nothing {}, stale-suspect {}); nested wake calls {} workers {}; \
         delta fresh/growth/decay {}/{}/{}; would-wake nested {}; overflow wake calls {}",
        d[30], d[31], d[32], d[33], d[34],
        d[21], d[22], d[28], d[29], d[23], d[24],
        d[25], d[26], d[27], d[35], d[36],
    );
    // V4.19 join-cause segment, appended.
    tracing::info!(
        "join wake cause v1: depth_min {} (0 = stack empties between bursts); overflow by bottom age <100ms/100ms-1s/>1s {}/{}/{}; end of unknown graph while open {}",
        if depth_min == u64::MAX { -1 } else { depth_min as i64 },
        d[37], d[38], d[39], d[40],
    );
}

/// The join's entry (0x145098940, rcx = the graph), any thread.
unsafe extern "C" fn wait_entered(regs: *mut Regs) {
    if !active() {
        return;
    }
    let t = tsc();
    // SAFETY: `callhook`'s saved registers.
    let (graph, ret) = unsafe { ((*regs).rcx, (*regs).ret) };
    if graph == 0 {
        return;
    }
    // SAFETY: the graph the title is about to read +0x48 of; +0xb0 is in
    // the same object (graphs are 0x5b8 bytes and more).
    let (count, nodes) =
        unsafe { (((graph + 0x48) as *const u32).read_volatile(), ((graph + 0xb0) as *const u32).read_volatile()) };
    entered(graph, ret.wrapping_sub(BASE.load(Relaxed) as u64), count, nodes, t);
}

/// Places the hooks if `CLANCY_JOINWAKE` asks for it; only for the known
/// build, each place refused on a byte difference.
///
/// # Safety
/// `base` is the mapped title image and no title code runs yet.
pub unsafe fn install(blake3_hex: &str, base: usize) {
    let mut mode = requested();
    if mode == Mode::Off && join_wait_stats() {
        // V4.24: the counter stands alone in report mode;
        // nothing is woken that the title would not wake.
        mode = Mode::Report;
    }
    if mode == Mode::Off {
        return;
    }
    if !blake3_hex.eq_ignore_ascii_case(KNOWN_BLAKE3) {
        tracing::warn!("join wake (CLANCY_JOINWAKE): the image is not the known build's; nothing placed");
        return;
    }
    let (t0, i0) = (tsc(), Instant::now());
    std::thread::sleep(Duration::from_millis(20));
    TPMS.store((tsc().wrapping_sub(t0) * 1000 / (i0.elapsed().as_micros() as u64).max(1)).max(1), Relaxed);
    // SAFETY: the caller's promise; the bytes are compared first.
    unsafe {
        if !verify_pools(base) {
            return;
        }
        match callhook::hook_entry(base + WAIT_RESET, &WAIT_RESET_PROLOGUE, wait_entered) {
            Ok(_) => {
                setup(base, mode);
            }
            Err(e) => tracing::warn!("join wake (CLANCY_JOINWAKE): refused: the join's entry is not hooked ({e}); nothing placed"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Delta, Mode, Open, OpenStack, PoolState, ancestor_asked, open_pop, open_push, queued_from,
        should_wake, wake_delta, write_back,
    };

    fn pool(n: u32, busy: u32, queued: u32) -> PoolState {
        PoolState { n, busy, queued }
    }

    #[test]
    fn wait_cause_names_sleeping_busy_empty_and_unknown() {
        use super::{
            CAUSE_NO_QUEUE, CAUSE_QUEUED_ALL_BUSY, CAUSE_QUEUED_SLEEPING, CAUSE_UNKNOWN,
            wait_bucket, wait_cause, wait_line,
        };
        assert_eq!(
            wait_cause([Some(pool(8, 2, 3)), Some(pool(4, 4, 0))]),
            CAUSE_QUEUED_SLEEPING
        );
        assert_eq!(
            wait_cause([Some(pool(8, 8, 3)), Some(pool(4, 4, 1))]),
            CAUSE_QUEUED_ALL_BUSY
        );
        assert_eq!(wait_cause([Some(pool(8, 2, 0)), Some(pool(4, 0, 0))]), CAUSE_NO_QUEUE);
        assert_eq!(wait_cause([None, Some(pool(4, 0, 0))]), CAUSE_UNKNOWN);
        assert_eq!(wait_bucket(0), 0);
        assert_eq!(wait_bucket(1), 1);
        assert_eq!(wait_bucket(3), 3);
        assert_eq!(wait_bucket(32), 6);
        assert_eq!(wait_bucket(33), 7);
        let mut d = [0u64; 28];
        d[0] = 100;
        d[4] = 100 * 4_000;
        d[2] = 50;
        d[6] = 50 * 1_000;
        let line = wait_line(&d, 1000.0);
        assert!(line.starts_with("join wait v1 (CLANCY_JOIN_WAIT_STATS) joins=150 "), "{line}");
        assert!(line.contains("queued_sleeping=100 (4.00 ms)"), "{line}");
        assert!(line.contains("no_queue=50 (1.00 ms)"), "{line}");
    }

    #[test]
    fn queued_jobs_are_the_cursors_apart_and_a_torn_pair_counts_nothing() {
        assert_eq!(queued_from(&[(5, 5), (9, 4)]), 5);
        assert_eq!(queued_from(&[(2, u32::MAX)]), 3);
        assert_eq!(queued_from(&[(4, 5), (7, 6)]), 1);
        assert_eq!(queued_from(&[]), 0);
    }

    #[test]
    fn nested_joins_wake_the_delta_report_and_off_never_do() {
        assert!(should_wake(Mode::Queued));
        assert!(should_wake(Mode::All));
        assert!(!should_wake(Mode::Report));
        assert!(!should_wake(Mode::Off));
        // No queue, or everyone busy: a wake cannot help.
        assert_eq!(wake_delta(Mode::Queued, pool(8, 2, 0), 0), None);
        assert_eq!(wake_delta(Mode::Queued, pool(5, 5, 3), 5), None);
        // Outer, fresh.
        let w = wake_delta(Mode::Queued, pool(8, 2, 3), 0).unwrap();
        assert_eq!((w.ask, w.signal, w.delta), (5, 3, Delta::Fresh));
        // Nested growth: demand above what the chain asked.
        let w = wake_delta(Mode::Queued, pool(8, 2, 3), 2).unwrap();
        assert_eq!((w.ask, w.signal, w.delta), (5, 3, Delta::Growth));
        // Nested decay: asked 5, only 2 still busy, queue present.
        let w = wake_delta(Mode::Queued, pool(8, 2, 2), 5).unwrap();
        assert_eq!((w.ask, w.signal, w.delta), (4, 2, Delta::Decay));
        // All nested decay: asked every worker, some slept again.
        let w = wake_delta(Mode::All, pool(8, 5, 1), 8).unwrap();
        assert_eq!((w.ask, w.signal, w.delta), (8, 3, Delta::Decay));
        // Report/off: no wake at any depth.
        assert_eq!(wake_delta(Mode::Report, pool(8, 0, 3), 0), None);
        assert_eq!(wake_delta(Mode::Off, pool(8, 0, 3), 0), None);
    }

    #[test]
    fn watermark_survives_the_nested_join_that_raised_it() {
        let mut s: OpenStack = ([Open::new(0, 0); 8], 0);
        let mut outer = Open::new(10, 100);
        outer.asked = [2, 0];
        open_push(&mut s, outer).unwrap();
        // A nested join asks 5: write-back marks the outer chain.
        write_back(&mut s, [5, 0], 0, u8::MAX, true);
        let mut nested = Open::new(20, 200);
        nested.asked = [5, 0];
        nested.woke = true;
        open_push(&mut s, nested).unwrap();
        open_pop(&mut s, 20).unwrap();
        // The sibling still classifies against 5, and the outer is woke.
        assert_eq!(ancestor_asked(&s).0, [5, 0]);
        let (open, _) = open_pop(&mut s, 10).unwrap();
        assert!(open.woke);
        assert_eq!(open.asked, [5, 0]);
    }

    #[test]
    fn joins_stack_and_unstack_in_order_and_out_of_it() {
        let mut s: OpenStack = ([Open::new(0, 0); 8], 0);
        assert_eq!(open_push(&mut s, Open::new(10, 100)), Ok(0));
        assert_eq!(open_pop(&mut s, 10).map(|(o, x)| (o.graph, o.start, x)), Some((10, 100, false)));
        assert_eq!(s.1, 0);
        open_push(&mut s, Open::new(10, 100)).unwrap();
        open_push(&mut s, Open::new(20, 200)).unwrap();
        assert_eq!(open_pop(&mut s, 20).map(|(o, x)| (o.graph, x)), Some((20, false)));
        assert_eq!(open_pop(&mut s, 10).map(|(o, x)| (o.graph, x)), Some((10, false)));
        // An end out of order takes the outer join and says so.
        open_push(&mut s, Open::new(10, 100)).unwrap();
        open_push(&mut s, Open::new(20, 200)).unwrap();
        assert_eq!(open_pop(&mut s, 10).map(|(o, x)| (o.graph, x)), Some((10, true)));
        assert_eq!(open_pop(&mut s, 20).map(|(o, x)| (o.graph, x)), Some((20, false)));
        assert_eq!(open_pop(&mut s, 99), None);
        assert_eq!(s.1, 0);
        // A full stack refuses the ninth join and keeps the eight; the
        // ninth's wake decision is still made (pure function above).
        for i in 0..8u64 {
            assert_eq!(open_push(&mut s, Open::new(i + 1, i)), Ok(i as usize));
        }
        assert_eq!(open_push(&mut s, Open::new(99, 0)), Err(()));
        assert_eq!(s.1, 8);
        assert_eq!(open_pop(&mut s, 8).map(|(o, _)| o.graph), Some(8));
    }
}
