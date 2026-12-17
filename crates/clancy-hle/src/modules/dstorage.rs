//! The console's DirectStorage (`XCRDAPI.dll`): a factory that opens files
//! and creates request queues and status arrays the title polls. Its
//! interfaces have grown since 2020 (new interface ids, new slots); the
//! slots here are the ones the title calls, read from its call
//! sites. Slots nobody has needed yet log their offset.
//!
//! Submitted requests of every queue run on one pool of workers, as the
//! console's hardware runs them: in parallel, started in queue order,
//! queues served by weighted round robin over their priorities (about 10x
//! per level, counted in bytes), with at most the staging buffer's worth of
//! compressed source in flight. Each request reads its source (a file or
//! memory), inflates zlib data and/or unpacks BCPack data, and writes the
//! destination, an address (a request whose destination is physical pages
//! fails, [`execute`]). Completion is what stays
//! in order: a status entry is written once every request enqueued before
//! it on its queue has finished, with the first failure (in queue order)
//! since the previous status entry, or success.
//!
//! A BCPack request from a file is served from the decoded-result store
//! when it holds the same request's bytes, and its decoded bytes are kept
//! there when not ([`store`]); every other request is decoded.
//! Diagnostics builds count the requests and their time, and release
//! builds do with `CLANCY_DS_STATS=1` ([`stats`], off by default).
#![allow(non_snake_case)]
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::ffi::{CStr, c_char, c_void};
use std::os::windows::fs::FileExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, OnceLock};

use clancy_formats::bcpack::{self, Tables};
use clancy_gpu::mips::Destination;

mod destinations;
mod inflate;
mod stats;
mod store;

use stats::{Phase, Served, Stamp};

use super::xasync::{E_INVALIDARG, E_NOTIMPL, E_PENDING};
use super::xgameruntime::{Guid, HRESULT, Methods, Object, S_OK, add_ref, missing, put};
use crate::{HleModule, hle_export};

/// The factory interface the title asks for.
const FACTORY: Guid = Guid::new(
    0x6295_9d11,
    0xd45f,
    0x4884,
    [0xa0, 0xa3, 0xf7, 0x86, 0x2e, 0xa2, 0x43, 0xae],
);
const E_NOINTERFACE: HRESULT = 0x8000_4002_u32 as i32;
const E_OUTOFMEMORY: HRESULT = 0x8007_000E_u32 as i32;
/// `HRESULT_FROM_WIN32(ERROR_HANDLE_EOF)`: the source ends early.
const END_OF_FILE: HRESULT = 0x8007_0026_u32 as i32;
/// `HRESULT_FROM_WIN32(ERROR_INVALID_DATA)`: a bad compressed stream.
const INVALID_DATA: HRESULT = 0x8007_000D_u32 as i32;

type Out = *mut *mut c_void;

static FACTORY_OBJECT: Object = Object::new("dstorage factory", &FACTORY_VTABLE);

pub extern "system" fn DStorageGetFactory(iid: *const Guid, out: Out) -> HRESULT {
    // SAFETY: the title passes a GUID (null tolerated).
    match unsafe { iid.as_ref() } {
        Some(&iid) if iid == FACTORY => {
            put(out, std::ptr::from_ref(&FACTORY_OBJECT).cast_mut().cast())
        }
        iid => {
            tracing::warn!(iid = ?iid.map(Guid::to_string), "DStorageGetFactory: unknown interface");
            E_NOINTERFACE
        }
    }
}

/// One of our objects with state: the runtime's object header (method
/// table first), a reference count, then `T`.
#[repr(C)]
struct Instance<T> {
    base: Object,
    refs: AtomicU32,
    state: T,
}

impl<T> Instance<T> {
    fn create(base: Object, state: T) -> *mut c_void {
        Box::into_raw(Box::new(Instance {
            base,
            refs: AtomicU32::new(1),
            state,
        }))
        .cast()
    }
}

extern "system" fn add_ref_instance<T>(this: *const Instance<T>) -> u32 {
    // SAFETY: an instance we created and the title still holds.
    unsafe { &*this }.refs.fetch_add(1, Ordering::Relaxed) + 1
}

extern "system" fn release<T>(this: *mut Instance<T>) -> u32 {
    // SAFETY: as above.
    let left = unsafe { &*this }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        // SAFETY: the last reference; created by `Instance::create`.
        drop(unsafe { Box::from_raw(this) });
    }
    left
}

fn iid_text(iid: *const Guid) -> String {
    // SAFETY: the title passes a GUID (null tolerated).
    unsafe { iid.as_ref() }.map_or_else(|| "null".into(), Guid::to_string)
}

/// `HRESULT_FROM_WIN32` of a host error.
fn from_win32(error: &std::io::Error) -> HRESULT {
    error
        .raw_os_error()
        .map_or(E_INVALIDARG, |e| (0x8007_0000 | (e as u32 & 0xffff)) as i32)
}

// The factory.

type Factory = *const Object;

/// Opens `path` for reading; the file object owns the handle.
extern "system" fn open_file(_: Factory, path: *const u16, iid: *const Guid, out: Out) -> HRESULT {
    const GENERIC_READ: u32 = 0x8000_0000;
    const FILE_SHARE_READ: u32 = 1;
    const OPEN_EXISTING: u32 = 3;
    if path.is_null() {
        return E_INVALIDARG;
    }
    // Goes through `files`, so paths on our virtual drives work too.
    let handle = super::files::CreateFileW(
        path,
        GENERIC_READ,
        FILE_SHARE_READ,
        std::ptr::null(),
        OPEN_EXISTING,
        0,
        std::ptr::null_mut(),
    );
    // SAFETY: the title passes a NUL-terminated path.
    let name = unsafe {
        let len = (0..).take_while(|&i| *path.add(i) != 0).count();
        String::from_utf16_lossy(std::slice::from_raw_parts(path, len))
    };
    if handle as isize == -1 {
        let error = std::io::Error::last_os_error();
        tracing::warn!(path = name, %error, "dstorage: opening a file failed");
        return from_win32(&error);
    }
    // SAFETY: a handle we just opened and nobody else owns.
    let file = unsafe { std::fs::File::from_raw_handle(handle) };
    let seeks = seek_penalty(&file);
    tracing::debug!(path = name, iid = iid_text(iid), seek_penalty = ?seeks, "dstorage: file opened");
    let id = store::FileId::of(&name, &file);
    let file = Instance::create(Object::new("dstorage file", &FILE_VTABLE), File::new(file, seeks, id, name));
    put(out, file)
}

/// `(capacity, name, iid, out)`.
extern "system" fn create_status_array(
    _: Factory,
    capacity: u32,
    name: *const c_char,
    iid: *const Guid,
    out: Out,
) -> HRESULT {
    tracing::debug!(
        capacity,
        name = text(name),
        iid = iid_text(iid),
        "dstorage: status array"
    );
    let entries = (0..capacity).map(|_| AtomicI32::new(S_OK)).collect();
    let array = Instance::create(
        Object::new("dstorage status array", &STATUS_VTABLE),
        StatusArray { entries },
    );
    put(out, array)
}

/// The queue's description: as in 2020 (source type, capacity, priority,
/// name), plus a field the title sets to 1.
#[repr(C)]
struct QueueDesc {
    source_type: u64,
    capacity: u16,
    priority: i8,
    name: *const c_char,
    unknown: u64,
}

extern "system" fn create_queue(
    _: Factory,
    desc: *const QueueDesc,
    iid: *const Guid,
    out: Out,
) -> HRESULT {
    // SAFETY: the title passes its description (null tolerated).
    let Some(desc) = (unsafe { desc.as_ref() }) else {
        return E_INVALIDARG;
    };
    let name = text(desc.name);
    tracing::debug!(
        source = desc.source_type,
        capacity = desc.capacity,
        priority = desc.priority,
        name,
        unknown = desc.unknown,
        iid = iid_text(iid),
        "dstorage: queue"
    );
    let Some(scheduler) = scheduler() else {
        return E_OUTOFMEMORY;
    };
    let mut lanes = scheduler.lock();
    let id = lanes.next_id;
    lanes.next_id += 1;
    let lane = Lane::new(desc.priority, desc.capacity);
    lanes.lanes.insert(id, lane);
    drop(lanes);
    put(
        out,
        Instance::create(Object::new("dstorage queue", &QUEUE_VTABLE), Queue { id }),
    )
}

/// The staging size override in MiB, clamped to the documented 16..512
/// (None leaves the title's requested size). The parse is widened to
/// `u128` so a value past `u64` clamps like a valid-huge one instead of
/// falling through to the default.
fn staging_mb(value: Option<&str>) -> Option<u64> {
    let mb = value?.trim().parse::<u128>().ok()?;
    Some(mb.clamp(16, 512) as u64)
}

fn staging_override() -> Option<u64> {
    static BYTES: OnceLock<Option<u64>> = OnceLock::new();
    *BYTES.get_or_init(|| {
        let value = std::env::var("CLANCY_DSTORAGE_STAGING_MB")
            .or_else(|_| std::env::var("DARNER_DSTORAGE_STAGING_MB"))
            .ok();
        staging_mb(value.as_deref()).map(|mb| mb << 20)
    })
}

/// The title asks for 32 MiB and stops if this fails.
extern "system" fn set_staging_buffer_size(_: Factory, size: u32) -> HRESULT {
    let effective = staging_override().unwrap_or_else(|| u64::from(size));
    tracing::debug!(requested = size, effective, "dstorage: staging buffer size");
    if let Some(scheduler) = scheduler() {
        scheduler.lock().staging = effective;
    }
    S_OK
}

fn text(name: *const c_char) -> String {
    if name.is_null() {
        return String::new();
    }
    // SAFETY: a NUL-terminated name from the title.
    unsafe { CStr::from_ptr(name) }
        .to_string_lossy()
        .into_owned()
}

static FACTORY_VTABLE: Methods<16> = Methods([
    missing::<0> as *const (),
    add_ref as *const (),
    add_ref as *const (),
    missing::<3> as *const (),            // 0x18 (2020: queue creation)
    open_file as *const (),               // 0x20
    create_status_array as *const (),     // 0x28
    missing::<6> as *const (),            // 0x30 (2020: CPU affinity)
    missing::<7> as *const (),            // 0x38 (2020: debug flags)
    set_staging_buffer_size as *const (), // 0x40
    missing::<9> as *const (),
    create_queue as *const (), // 0x50
    missing::<11> as *const (),
    missing::<12> as *const (),
    missing::<13> as *const (),
    missing::<14> as *const (),
    missing::<15> as *const (),
]);

// Files.

struct File {
    /// The path the title opened it by, for failure reports: a
    /// request's own name is the title's label, not the file.
    name: String,
    file: std::fs::File,
    /// Handles the workers read through, reopened from `file` and given
    /// back after each read. A synchronous handle runs one read at a time,
    /// so workers sharing `file` would wait for each other's reads.
    readers: Mutex<Vec<std::fs::File>>,
    /// No more handles are opened: `file` is on a drive that seeks (or one
    /// the host can't tell), or the host refused to reopen it. Reads that
    /// find `readers` empty go through `file`, one at a time as before.
    no_readers: AtomicBool,
    /// What the decoded-result store knows it by (`None`: its size and
    /// time could not be read; nothing of it is stored).
    id: Option<store::FileId>,
}

/// Whether reads of one file may run side by side, each worker through a handle of its own, on
/// a drive that does not seek (`CLANCY_DSTORAGE_SIDE_BY_SIDE`, on unless `0`: off, every read
/// goes through the file's one handle, one at a time, as before).
fn side_by_side_reads() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("CLANCY_DSTORAGE_SIDE_BY_SIDE").map_or(true, |v| v.trim() != "0"))
}

impl File {
    /// `seeks`: whether the drive under `file` pays for seeks (`None`: the
    /// host can't tell). Reads go side by side only where it's known not to.
    fn new(file: std::fs::File, seeks: Option<bool>, id: Option<store::FileId>, name: String) -> Self {
        let side_by_side = seeks == Some(false) && side_by_side_reads();
        File { name, file, readers: Mutex::new(Vec::new()), no_readers: AtomicBool::new(!side_by_side), id }
    }

    /// A handle of its own for one read: a returned one, else `file`
    /// reopened (`None` if the host refuses; read through `file` then).
    fn reader(&self) -> Option<std::fs::File> {
        if let Some(reader) = self.readers.lock().unwrap_or_else(|e| e.into_inner()).pop() {
            return Some(reader);
        }
        if self.no_readers.load(Ordering::Relaxed) {
            return None;
        }
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, ReOpenFile};
        const GENERIC_READ: u32 = 0x8000_0000;
        // SAFETY: `file` is an open handle; the new one is ours alone.
        let handle = unsafe { ReOpenFile(self.file.as_raw_handle(), GENERIC_READ, FILE_SHARE_READ, 0) };
        if handle.is_null() || handle == INVALID_HANDLE_VALUE {
            if !self.no_readers.swap(true, Ordering::Relaxed) {
                tracing::debug!(error = %std::io::Error::last_os_error(), "dstorage: reopening a file failed");
            }
            return None;
        }
        // SAFETY: a handle we just opened and nobody else owns.
        Some(unsafe { std::fs::File::from_raw_handle(handle) })
    }
}

/// Whether the drive under `file` pays for seeks (a spinning disk), where
/// reads side by side could cost more seeks than they save. `None` if the
/// host can't tell.
fn seek_penalty(file: &std::fs::File) -> Option<bool> {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_SHARE_READ, FILE_SHARE_WRITE, GetFinalPathNameByHandleW, OPEN_EXISTING, VOLUME_NAME_GUID,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;
    use windows_sys::Win32::System::Ioctl::{
        DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery, STORAGE_PROPERTY_QUERY,
        StorageDeviceSeekPenaltyProperty,
    };
    // `\\?\Volume{...}\the\path`: the volume is the part before the 4th `\`.
    let mut path = vec![0u16; 512];
    loop {
        // SAFETY: `path` holds `path.len()` characters.
        let n = unsafe {
            GetFinalPathNameByHandleW(file.as_raw_handle(), path.as_mut_ptr(), path.len() as u32, VOLUME_NAME_GUID)
        } as usize;
        match n {
            0 => return None,
            n if n >= path.len() => path.resize(n + 1, 0),
            n => break path.truncate(n),
        }
    }
    let end = path.iter().enumerate().filter(|&(_, &c)| c == u16::from(b'\\')).nth(3)?.0;
    path.truncate(end);
    path.push(0);
    // SAFETY: a NUL-terminated path; no access is asked, only queries.
    let handle = unsafe {
        CreateFileW(path.as_ptr(), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, std::ptr::null(), OPEN_EXISTING, 0, std::ptr::null_mut())
    };
    if handle == INVALID_HANDLE_VALUE {
        return None;
    }
    // SAFETY: a handle we just opened and nobody else owns; closed on drop.
    let volume = unsafe { std::fs::File::from_raw_handle(handle) };
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut answer = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    let mut size = 0u32;
    // SAFETY: both buffers are the sizes passed; the call is synchronous.
    let ok = unsafe {
        DeviceIoControl(
            volume.as_raw_handle(),
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&raw const query).cast(),
            size_of_val(&query) as u32,
            (&raw mut answer).cast(),
            size_of_val(&answer) as u32,
            &mut size,
            std::ptr::null_mut(),
        )
    };
    (ok != 0 && size as usize >= size_of_val(&answer)).then_some(answer.IncursSeekPenalty)
}

static FILE_VTABLE: Methods<8> = Methods([
    missing::<0> as *const (),
    add_ref_instance::<File> as *const (),
    release::<File> as *const (),
    missing::<3> as *const (),
    missing::<4> as *const (),
    missing::<5> as *const (),
    missing::<6> as *const (),
    missing::<7> as *const (),
]);

// Status arrays.

struct StatusArray {
    entries: Box<[AtomicI32]>,
}

type Array = *mut Instance<StatusArray>;

/// The result of the requests before entry `index`: pending, the first
/// failure, or success.
extern "system" fn status_result(this: Array, index: u32) -> HRESULT {
    // SAFETY: an array we created and the title still holds.
    let entries = &unsafe { &*this }.state.entries;
    entries
        .get(index as usize)
        .map_or(E_INVALIDARG, |e| e.load(Ordering::Acquire))
}

/// The title polls this (entry 0, a `Sleep(1)` loop) and never
/// reads the result itself.
extern "system" fn is_complete(this: Array, index: u32) -> bool {
    status_result(this, index) != E_PENDING
}

static STATUS_VTABLE: Methods<5> = Methods([
    missing::<0> as *const (),
    add_ref_instance::<StatusArray> as *const (),
    release::<StatusArray> as *const (),
    is_complete as *const (),   // 0x18
    status_result as *const (), // 0x20
]);

// Queues.

/// A queue object: its lane in the scheduler.
struct Queue {
    id: u64,
}

impl Drop for Queue {
    fn drop(&mut self) {
        close_lane(self.id);
    }
}

type QueueRef = *const Instance<Queue>;

/// Every queue's requests, run by a pool of workers.
struct Scheduler {
    lanes: Mutex<Lanes>,
    /// Requests to start, or staging space freed.
    work: Condvar,
    /// A request finished (for full queues and `close`).
    finished: Condvar,
    /// Workers that started; zero when every spawn failed, so
    /// [`scheduler`] reports none instead of queueing work no worker runs.
    workers_started: AtomicUsize,
    /// V3.6: executed mip reads waiting for `mips::landed` (detile /
    /// copy queueing) on dedicated landing workers, so an I/O worker
    /// never sits in detile while geometry/animation reads wait.
    /// Status completion still happens only after landing, in
    /// [`land`], preserving the status-after-copy-queued order.
    landing: Mutex<LandingQueue>,
    landing_work: Condvar,
    landing_started: AtomicUsize,
}

/// An executed read whose mip landing (and only then its status
/// completion) runs on a landing worker.
struct LandingJob {
    job: Job,
    result: Result<Served, HRESULT>,
    /// Phase time charged on the I/O worker that executed the read;
    /// `finished` runs here, on the landing worker (V3.7).
    spent: stats::Spent,
    /// Urgency tier (0 first copy, 1 refill, 2 other), destination
    /// bytes, when it queued for landing, and its arrival order
    /// (the FIFO the priority order replaces only when opted in).
    tier: u8,
    bytes: u64,
    queued_at: Stamp,
    order: u64,
}

/// The landing queue by urgency tier (V3.8). With
/// `CLANCY_LANDING_PRIO` off the pop is the exact FIFO of before
/// (lowest arrival order); with it on, [`landing_pick`] chooses.
#[derive(Default)]
struct LandingQueue {
    tiers: [VecDeque<LandingJob>; 3],
    bytes: [u64; 3],
    pops_since_low: u32,
    next_order: u64,
}

impl LandingQueue {
    fn len(&self) -> usize {
        self.tiers.iter().map(|t| t.len()).sum()
    }
    fn total_bytes(&self) -> u64 {
        self.bytes.iter().sum()
    }
    fn push(&mut self, mut job: LandingJob) {
        job.order = self.next_order;
        self.next_order += 1;
        let tier = (job.tier as usize).min(2);
        self.bytes[tier] += job.bytes;
        self.tiers[tier].push_back(job);
    }
    fn pop(&mut self, prio: bool) -> Option<LandingJob> {
        let tier = if prio {
            let ages = [
                self.tiers[0].front().and_then(|j| j.queued_at.age_ms()),
                self.tiers[1].front().and_then(|j| j.queued_at.age_ms()),
                self.tiers[2].front().and_then(|j| j.queued_at.age_ms()),
            ];
            // A front with no stamp (stats off) ages as 0: tier
            // order still applies, escalation just never fires.
            let ages = [
                ages[0].or_else(|| (!self.tiers[0].is_empty()).then_some(0)),
                ages[1].or_else(|| (!self.tiers[1].is_empty()).then_some(0)),
                ages[2].or_else(|| (!self.tiers[2].is_empty()).then_some(0)),
            ];
            landing_pick(ages, self.pops_since_low)?
        } else {
            // Exact FIFO: the oldest arrival among the tier fronts.
            (0..3)
                .filter(|&t| !self.tiers[t].is_empty())
                .min_by_key(|&t| self.tiers[t].front().map_or(u64::MAX, |j| j.order))?
        };
        if tier == 0 {
            self.pops_since_low = self.pops_since_low.saturating_add(1);
        } else {
            self.pops_since_low = 0;
        }
        let job = self.tiers[tier].pop_front()?;
        self.bytes[tier] = self.bytes[tier].saturating_sub(job.bytes);
        Some(job)
    }
}

/// Which landing tier pops next (`CLANCY_LANDING_PRIO`), pure:
/// tier 0 first, except a tier 1/2 front aged 250 ms or more wins
/// outright, and every eighth pop serves the oldest low tier
/// waiting (7:1 weight) so refills cannot starve behind a
/// first-copy burst. Tier 2 never passes tier 1 outside those.
fn landing_pick(ages_ms: [Option<u64>; 3], pops_since_low: u32) -> Option<usize> {
    let low = [1usize, 2]
        .into_iter()
        .filter(|&t| ages_ms[t].is_some())
        .max_by_key(|&t| (ages_ms[t].unwrap_or(0), std::cmp::Reverse(t)));
    if let Some(t) = low
        && (ages_ms[t].unwrap_or(0) >= 250 || pops_since_low >= 7)
    {
        return Some(t);
    }
    if ages_ms[0].is_some() {
        return Some(0);
    }
    low
}

/// Texture urgency in DirectStorage (`CLANCY_DS_TEX_PRIO=1`,
/// opt-in, V3.8): tier-0 fronts age-boost at 50 ms instead of the
/// 200 ms ceiling (normalized age decides, so old geometry still
/// wins) and HoL bypass prefers tier 0. Never reorders inside a
/// lane: status order and overlapping destinations are the
/// title's semantics. Off: the scheduler exactly as before.
fn ds_tex_prio() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = clancy_core::switch::flag("CLANCY_DS_TEX_PRIO", false);
        tracing::info!(on, "dstorage: texture urgency priority (CLANCY_DS_TEX_PRIO)");
        on
    })
}

/// Landing priority (`CLANCY_LANDING_PRIO=1`, opt-in, V3.8): the
/// landing queue pops by urgency tier ([`landing_pick`]) and caps
/// by bytes (96 MiB) as well as count. Off: FIFO, count cap only,
/// exactly as before.
fn landing_prio() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = clancy_core::switch::flag("CLANCY_LANDING_PRIO", false);
        tracing::info!(on, "dstorage: landing priority by tier (CLANCY_LANDING_PRIO)");
        on
    })
}

/// DirectStorage yield for the translators (`CLANCY_DS_YIELD=1`,
/// opt-in; Vodka RDNA v1.4.1-pre.3's DS yield): an I/O worker yields
/// its core after every [`DS_YIELD_JOBS`] jobs it finishes, before
/// taking the next read, so a burst of decompression does not queue
/// the list translators (and the title's streaming threads) behind
/// it on a 6c/12t part. The landing workers do not yield: landing
/// publishes the texture's completion, so it stays on the critical
/// path. Off: the workers exactly as before. Runtime-only in the
/// warm manifest.
fn ds_yield() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = clancy_core::switch::flag("CLANCY_DS_YIELD", false);
        tracing::info!(on, "dstorage: yield for the translators (CLANCY_DS_YIELD)");
        on
    })
}

/// Jobs an I/O worker finishes between yields (`CLANCY_DS_YIELD`):
/// often enough that a translator gets a core inside a burst, rare
/// enough that the yield itself is not the burst's cost.
const DS_YIELD_JOBS: u64 = 4;

/// Whether an I/O worker yields after `jobs_done` finished jobs.
/// Pure.
fn ds_yield_due(on: bool, jobs_done: u64) -> bool {
    on && jobs_done > 0 && jobs_done.is_multiple_of(DS_YIELD_JOBS)
}

/// The urgency tier of a destination: 0 first copy, 1 refill,
/// 2 anything else.
fn tier_of(into: &Option<Destination>) -> u8 {
    match into {
        Some(Destination::Buffer(_, urgency)) => urgency.tier(),
        _ => 2,
    }
}

/// Destination kind for the stage counters: 0 mip buffer, 1 other.
fn dest_kind_of(into: &Option<Destination>) -> u8 {
    u8::from(!matches!(into, Some(Destination::Buffer(..))))
}

// SAFETY: as for `Job`.
unsafe impl Send for LandingJob {}

/// Bounded landing queue: past this, the I/O worker lands inline
/// (backpressure = the pre-V3.6 behaviour) instead of retaining
/// unbounded mip buffers behind a saturated landing pool.
const LANDING_QUEUE_CAP: usize = 64;

/// Whether an executed job goes to the landing pool: only buffer
/// destinations actually detile (`Title`/`Refused` landings are
/// no-ops), only when a landing worker started, and only while
/// the bounded queue has room.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Landing {
    Pool,
    Inline,
    /// Buffer with a landing worker, but the bounded queue is full:
    /// inline backpressure, counted apart from the normal inline.
    InlineFull,
}

/// Landing byte cap under `CLANCY_LANDING_PRIO` (the count cap
/// alone let 64 large buffers queue unbounded bytes; 96 MiB is the
/// A/B starting point the queued-bytes peak counter judges).
const LANDING_QUEUE_BYTES_CAP: u64 = 96 << 20;

fn landing_decision(
    is_buffer: bool,
    landing_started: usize,
    queued: usize,
    queued_bytes: u64,
    bytes: u64,
    prio: bool,
) -> Landing {
    // A lone job always enters, however large: progress.
    let room = queued < LANDING_QUEUE_CAP
        && (!prio || queued == 0 || queued_bytes.saturating_add(bytes) <= LANDING_QUEUE_BYTES_CAP);
    match (is_buffer, landing_started > 0, room) {
        (true, true, true) => Landing::Pool,
        (true, true, false) => Landing::InlineFull,
        _ => Landing::Inline,
    }
}

#[cfg(test)]
fn needs_landing(is_buffer: bool, landing_started: usize, queued: usize) -> bool {
    landing_decision(is_buffer, landing_started, queued, 0, 0, false) == Landing::Pool
}

/// Landing workers (`CLANCY_DSTORAGE_LANDED_WORKERS`, default 2,
/// clamp 0..=4; 0 is the inline kill-switch for A/B).
fn landed_workers(value: Option<&str>) -> usize {
    value
        .and_then(|v| v.trim().parse::<usize>().ok())
        .map_or(2, |n| n.min(4))
}

/// Priority weights per class (low, normal, high and real-time), as the
/// console's: about 10x per level, counted against request sizes.
const PRIORITY_CLASSES: usize = 4;
const COST: [u64; PRIORITY_CLASSES] = [1000, 100, 10, 1];
/// The console's default staging buffer.
const STAGING: u64 = 32 << 20;
/// Maximum smaller requests that may bypass a blocked minimum-virtual-time
/// winner before `Lanes::start` pauses bypasses so in-flight staging drains.
const MAX_HOL_BYPASS: usize = 4;

#[derive(Clone, Copy)]
struct BlockedWinner {
    lane: u64,
    seq: u64,
    bypasses: usize,
}

struct Lanes {
    lanes: HashMap<u64, Lane>,
    destinations: destinations::Destinations,
    next_id: u64,
    /// Submission order over all queues.
    next_seq: u64,
    /// Bytes of staging held by running requests, and the limit.
    staged: u64,
    staging: u64,
    /// A start waited for staging space since the last finish.
    starved: bool,
    /// Blocked minimum-virtual-time winner and its bypass count for HoL fairness.
    blocked: Option<BlockedWinner>,
    /// Weighted round robin: each class's virtual time (bytes × cost), and
    /// the time of the last start; within a class, the lane clock of the
    /// last start.
    clock: [u64; PRIORITY_CLASSES],
    now: u64,
    lane_now: [u64; PRIORITY_CLASSES],
}

/// A queue's requests in the scheduler.
struct Lane {
    class: usize,
    capacity: usize,
    /// Bytes started, for round robin among the lanes of a class.
    clock: u64,
    /// Enqueued, not yet submitted.
    unsubmitted: Vec<Command>,
    /// Submitted, by sequence number: reads not started (with when they
    /// were submitted, and their destination: [`Command::Read`]), status
    /// entries not written, reads running, and failures not yet reported.
    reads: VecDeque<(u64, QueuedRequest, Stamp, Option<Destination>)>,
    statuses: VecDeque<(u64, Status)>,
    /// Reads running, each with its destination range if it names an
    /// address ([`Request::address_destination`]).
    running: BTreeMap<u64, Option<(usize, usize)>>,
    failures: BTreeMap<u64, HRESULT>,
    closed: bool,
}

// SAFETY: requests point into title memory and our own objects; file sources
// and status arrays count their references atomically, and title buffers stay
// valid until the title has seen them complete.
unsafe impl Send for Lane {}

/// A read a worker runs.
struct Job {
    lane: u64,
    seq: u64,
    request: QueuedRequest,
    /// Its destination ([`Command::Read`]), taken when it has run.
    into: Option<Destination>,
    staging: u64,
    queued: Stamp,
    /// Lane class, urgency tier and destination kind, for the
    /// stage counters and the landing queue.
    class: usize,
    tier: u8,
    dest_kind: u8,
}

// SAFETY: as for `Lane`.
unsafe impl Send for Job {}

#[cfg(windows)]
fn total_ram_gib() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut mem = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: `dwLength` is initialized to the struct size and Windows fills the buffer.
    (unsafe { GlobalMemoryStatusEx(&mut mem) } != 0).then_some(mem.ullTotalPhys >> 30)
}

#[cfg(not(windows))]
fn total_ram_gib() -> Option<u64> {
    None
}

/// Physical-RAM worker tiers matching `clancy_gpu::pipeline::make::memory_cap`.
///
/// Unset `CLANCY_DSTORAGE_WORKERS` shares system RAM with concurrent host
/// D3D12 pipeline compilation (~400–600 MiB working set per compile worker,
/// capped by the same tiers) and DirectStorage staging (`STAGING` = 32 MiB
/// default, plus per-worker decode allocations and thread stacks). Bounding
/// default decompression workers to `memory_cap(ram_gib)` (4 at <=16 GiB,
/// 6 at <=24 GiB, 12 at <=32 GiB, 16 at <=64 GiB, 24 above, 8 if unknown;
/// `GlobalMemoryStatusEx` rounds `ullTotalPhys >> 30` down, so 16/24/32/64 GiB
/// hosts typically report 15/23/31/63 GiB) prevents thread/allocator pressure
/// on high-core-count, 16–32 GiB PCs while workers run at
/// `THREAD_PRIORITY_BELOW_NORMAL`. Explicit `CLANCY_DSTORAGE_WORKERS` /
/// `DARNER_DSTORAGE_WORKERS` stays uncapped by RAM (`clamp(1, 64)`).
fn memory_cap(ram_gib: Option<u64>) -> usize {
    match ram_gib {
        Some(gb) if gb <= 16 => 4,
        Some(gb) if gb <= 24 => 6,
        Some(gb) if gb <= 32 => 12,
        Some(gb) if gb <= 64 => 16,
        Some(_) => 24,
        None => 8,
    }
}

/// Worker thread priority: normal by default (V3.6, Neon P0: four
/// below-normal workers under 18+ higher-priority title/translator
/// threads starved geometry, animation and texture reads alike
/// while driving). `CLANCY_DSTORAGE_PRIORITY=below` (or `off`/`0`)
/// restores the historical below-normal behaviour for A/B.
fn dstorage_priority_normal(value: Option<&str>) -> bool {
    !value.is_some_and(|v| {
        let v = v.trim();
        v.eq_ignore_ascii_case("below")
            || v.eq_ignore_ascii_case("below-normal")
            || v.eq_ignore_ascii_case("off")
            || v == "0"
    })
}

fn dstorage_workers_for(ram_gib: Option<u64>, parallelism: usize) -> usize {
    // V3.6 (Neon P0, correcting V3.5 CPU-01): four below-normal
    // workers on a 6c/12t CPU, each also landing mips synchronously,
    // starved the one queue feeding textures, geometry and
    // animation. Six normal-priority I/O workers plus dedicated
    // landing workers; explicit CLANCY_DSTORAGE_WORKERS still wins,
    // larger CPUs keep the RAM tier.
    let cpu_cap = if parallelism <= 12 { 6 } else { usize::MAX };
    parallelism.max(1).min(memory_cap(ram_gib)).min(cpu_cap)
}

/// The scheduler, with its workers started on first use; `None` if not
/// even one worker could start.
fn scheduler() -> Option<&'static Scheduler> {
    static SCHEDULER: OnceLock<Option<Scheduler>> = OnceLock::new();
    static STARTED: std::sync::Once = std::sync::Once::new();
    let scheduler = SCHEDULER
        .get_or_init(|| {
            Some(Scheduler {
                lanes: Mutex::new(Lanes {
                    lanes: HashMap::new(),
                    destinations: Default::default(),
                    next_id: 0,
                    next_seq: 0,
                    staged: 0,
                    staging: staging_override().unwrap_or(STAGING),
                    starved: false,
                    blocked: None,
                    clock: [0; PRIORITY_CLASSES],
                    now: 0,
                    lane_now: [0; PRIORITY_CLASSES],
                }),
                work: Condvar::new(),
                finished: Condvar::new(),
                workers_started: AtomicUsize::new(0),
                landing: Mutex::new(LandingQueue::default()),
                landing_work: Condvar::new(),
                landing_started: AtomicUsize::new(0),
            })
        })
        .as_ref()?;
    STARTED.call_once(|| {
        let parallelism = std::thread::available_parallelism().map_or(4, |n| n.get());
        let default_workers = dstorage_workers_for(total_ram_gib(), parallelism);
        let workers = std::env::var("CLANCY_DSTORAGE_WORKERS")
            .or_else(|_| std::env::var("DARNER_DSTORAGE_WORKERS"))
            .ok()
            .and_then(|s| s.trim().parse::<usize>().ok())
            .map(|n| n.clamp(1, 64))
            .unwrap_or(default_workers);
        // V3.6: landing workers take detile off the I/O workers;
        // spawn failure (or =0) falls back to inline.
        let landing_workers =
            landed_workers(std::env::var("CLANCY_DSTORAGE_LANDED_WORKERS").ok().as_deref());
        let landing_started = (0..landing_workers)
            .filter(|i| {
                std::thread::Builder::new()
                    .name(format!("dstorage land {i}"))
                    .spawn(|| land(scheduler))
                    .is_ok()
            })
            .count();
        scheduler
            .landing_started
            .store(landing_started, Ordering::Release);
        let started = (0..workers)
            .filter(|i| {
                std::thread::Builder::new()
                    .name(format!("dstorage {i}"))
                    .spawn(|| work(scheduler))
                    .is_ok()
            })
            .count();
        scheduler.workers_started.store(started, Ordering::Release);
        // V4.19: the effective worker count in info once,
        // with its origin, in every build: a session log
        // must say whether the cell, a manual extra value
        // or the default chose it (the GPT audit read the
        // cell and the preset value coexisting and could
        // not tell which ran).
        let workers_env = std::env::var("CLANCY_DSTORAGE_WORKERS")
            .or_else(|_| std::env::var("DARNER_DSTORAGE_WORKERS"))
            .ok();
        tracing::info!(
            workers = started,
            landing = landing_started,
            env = workers_env.as_deref().unwrap_or("absent"),
            default_would_be = default_workers,
            "dstorage: workers started"
        );
        #[cfg(feature = "diagnostics")]
        clancy_gpu::on_report(stats::report);
    });
    available(scheduler)
}

/// The scheduler itself once a worker runs; none when none started, so
/// requests fail instead of waiting on `finished` for a worker that never ran.
fn available(scheduler: &'static Scheduler) -> Option<&'static Scheduler> {
    (scheduler.workers_started.load(Ordering::Acquire) > 0).then_some(scheduler)
}

impl Scheduler {
    fn lock(&self) -> MutexGuard<'_, Lanes> {
        self.lanes.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Keeps BCPack requests' decoded bytes in `dir` (a folder of the cache)
/// across runs ([`store`]).
pub fn use_cache(dir: std::path::PathBuf) {
    store::open(dir);
}

/// Requests waiting for a worker and running, over every queue, and
/// the workers there are to run them (the stats report's line).
/// The waiting census behind the fronts (V3.8): what the
/// completed-wait histograms censor. The oldest non-front age is
/// the number that says whether fronts are the whole queue or the
/// tip of it; `front_blocking_*` names the front ahead of that
/// oldest non-front (its class/tier/bytes -- a tier-0 texture
/// behind a huge geometry front is the case urgency cannot fix
/// without breaking lane order).
#[derive(Default)]
pub(super) struct Census {
    pub(super) oldest_nonfront_ms: [u64; PRIORITY_CLASSES],
    pub(super) waiting_by_class: [usize; PRIORITY_CLASSES],
    pub(super) waiting_bytes_by_class: [u64; PRIORITY_CLASSES],
    pub(super) tier0_behind_front: usize,
    pub(super) front_blocking_class: usize,
    pub(super) front_blocking_tier: u8,
    pub(super) front_blocking_bytes: u64,
}

fn depth_now() -> (usize, usize, usize, usize, [u64; PRIORITY_CLASSES], Census) {
    let Some(scheduler) = scheduler() else {
        return (0, 0, 0, 0, [0; PRIORITY_CLASSES], Census::default());
    };
    let workers = scheduler.workers_started.load(Ordering::Acquire);
    let lanes = scheduler.lock();
    let (waiting, running) = lanes
        .lanes
        .values()
        .fold((0, 0), |(w, r), l| (w + l.reads.len(), r + l.running.len()));
    // The age of the oldest request still waiting, per class: the
    // censored half `DS_STATS` queue waits never showed (a class
    // starving under sustained realtime load only appears here).
    let mut oldest_ms = [0u64; PRIORITY_CLASSES];
    let mut census = Census::default();
    let mut oldest_nonfront = 0u64;
    for lane in lanes.lanes.values() {
        if let Some((_, _, stamp, _)) = lane.reads.front()
            && let Some(age) = stamp.age_ms()
        {
            oldest_ms[lane.class] = oldest_ms[lane.class].max(age);
        }
        for (index, (_, req, stamp, into)) in lane.reads.iter().enumerate() {
            census.waiting_by_class[lane.class] += 1;
            census.waiting_bytes_by_class[lane.class] += u64::from(req.destination_size);
            if index > 0 {
                if tier_of(into) == 0 {
                    census.tier0_behind_front += 1;
                }
                if let Some(age) = stamp.age_ms() {
                    census.oldest_nonfront_ms[lane.class] =
                        census.oldest_nonfront_ms[lane.class].max(age);
                    if age > oldest_nonfront {
                        oldest_nonfront = age;
                        if let Some((_, front_req, _, front_into)) = lane.reads.front() {
                            census.front_blocking_class = lane.class;
                            census.front_blocking_tier = tier_of(front_into);
                            census.front_blocking_bytes =
                                u64::from(front_req.destination_size);
                        }
                    }
                }
            }
        }
    }
    let landing_workers = scheduler.landing_started.load(Ordering::Acquire);
    if clancy_gpu::mipgap::bytes_on() {
        // gptuse F3 photo, fed where the census already walks the
        // lanes (the DS_STATS report cadence): queued destination
        // bytes by class summed, running as items (their bytes are
        // not summed here, so the stage says 0 MiB with its items --
        // read it as a count, not a byte size).
        let queued_bytes: u64 = census.waiting_bytes_by_class.iter().sum();
        clancy_gpu::mipgap::set_stage(
            clancy_gpu::mipgap::Stage::DsQueued,
            queued_bytes,
            waiting as u64,
        );
        clancy_gpu::mipgap::set_stage(
            clancy_gpu::mipgap::Stage::DsRunning,
            0,
            running as u64,
        );
        if let Ok(landing) = scheduler.landing.try_lock() {
            clancy_gpu::mipgap::set_stage(
                clancy_gpu::mipgap::Stage::Landing,
                landing.total_bytes(),
                landing.len() as u64,
            );
        }
        clancy_gpu::mipgap::set_stage(
            clancy_gpu::mipgap::Stage::StoreWriter,
            store::pending_bytes(),
            0,
        );
    }
    (waiting, running, workers, landing_workers, oldest_ms, census)
}

/// Age ceiling for a waiting DirectStorage request
/// (`CLANCY_DS_AGE_BOOST_MS`, V3.4 after vodka 0.7.4's fast-driving
/// starvation fix; default 200 ms since V3.6, Neon P0: the
/// 1000/100/10/1 class costs otherwise let realtime bursts starve
/// low/normal lanes -- animation dictionaries, LODs -- for seconds
/// while driving): a lane front waiting at least this long wins
/// the next start ahead of virtual time. `=0` opts out to the
/// weighted order exactly as before. Staging fit and head-of-line
/// bypass still apply to the winner.
const DS_AGE_BOOST_DEFAULT_MS: u64 = 200;

fn ds_age_boost_ms() -> u64 {
    static MS: std::sync::OnceLock<u64> = std::sync::OnceLock::new();
    *MS.get_or_init(|| {
        let ms = std::env::var("CLANCY_DS_AGE_BOOST_MS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DS_AGE_BOOST_DEFAULT_MS)
            .min(60_000);
        if ms > 0 {
            tracing::info!(ms, "dstorage: age boost ceiling (CLANCY_DS_AGE_BOOST_MS)");
        }
        ms
    })
}

/// Which waiting front the age boost picks: the oldest at or past
/// `threshold_ms` (ties: lowest sequence), by `(age_ms, seq)`.
fn age_boost_pick(candidates: &[(u64, u64)], threshold_ms: u64) -> Option<u64> {
    if threshold_ms == 0 {
        return None;
    }
    candidates
        .iter()
        .filter(|&&(age, _)| age >= threshold_ms)
        .max_by_key(|&&(age, seq)| (age, std::cmp::Reverse(seq)))
        .map(|&(_, seq)| seq)
}

/// Tiered age boost (`CLANCY_DS_TEX_PRIO`): each front carries its
/// own threshold (tier 0: min(base, 50 ms); others: base) and the
/// winner is the largest normalized age age/threshold among those
/// past their threshold, ties by sequence -- so a tier-0 front at
/// 60 ms (ratio 1.2) beats a geometry front at 210 ms (1.05) but
/// loses to one at 300 ms (1.5): urgency without starvation.
/// Candidates are `(age_ms, threshold_ms, seq)`. A zero base
/// disables the boost entirely, tier 0 included.
fn age_boost_pick_tiered(candidates: &[(u64, u64, u64)], base_ms: u64) -> Option<u64> {
    if base_ms == 0 {
        return None;
    }
    candidates
        .iter()
        .filter(|&&(age, threshold, _)| threshold > 0 && age >= threshold)
        .max_by(|&&(age_a, thr_a, seq_a), &&(age_b, thr_b, seq_b)| {
            (u128::from(age_a) * u128::from(thr_b))
                .cmp(&(u128::from(age_b) * u128::from(thr_a)))
                .then(seq_b.cmp(&seq_a))
        })
        .map(|&(_, _, seq)| seq)
}

/// A worker: runs the next read of the most deserving queue.
fn work(scheduler: &'static Scheduler) {
    #[cfg(windows)]
    // SAFETY: pseudo-handle is valid for the current thread. Workers run
    // at normal priority unless CLANCY_DSTORAGE_PRIORITY=below (V3.6).
    unsafe {
        let priority =
            if dstorage_priority_normal(std::env::var("CLANCY_DSTORAGE_PRIORITY").ok().as_deref())
            {
                windows_sys::Win32::System::Threading::THREAD_PRIORITY_NORMAL
            } else {
                windows_sys::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL
            };
        windows_sys::Win32::System::Threading::SetThreadPriority(
            windows_sys::Win32::System::Threading::GetCurrentThread(),
            priority,
        );
    }
    let yield_on = ds_yield();
    let mut jobs_done = 0u64;
    let mut lanes = scheduler.lock();
    loop {
        let Some(mut job) = lanes.start() else {
            lanes = scheduler.work.wait(lanes).unwrap_or_else(|e| e.into_inner());
            continue;
        };
        drop(lanes);
        stats::started(
            job.class,
            job.dest_kind,
            job.tier,
            u64::from(job.request.destination_size),
            job.queued,
        );
        let result = execute(&job.request, job.into.as_ref());
        // Capture the phase charge on this I/O worker before any
        // handoff: `finished` may run on a landing worker (V3.7).
        let spent = stats::take_spent();
        // Release source staging budget before synchronous mip landing so another
        // queued read can enter staging without waiting on GPU upload scheduling.
        if matches!(job.into, Some(Destination::Buffer(..))) && job.staging > 0 {
            let mut lanes = scheduler.lock();
            lanes.release_staging(&mut job);
            if std::mem::take(&mut lanes.starved) {
                scheduler.work.notify_all();
            }
        }
        // A read into a mip handle's transient buffer: its bytes are in
        // (or failed), and the buffer it completes is detiled and its copy
        // queued before the status entry after it is written
        // (`Lanes::finish`): a view the title writes after the status never
        // names a level whose copy is not queued. V3.6: that landing runs
        // on a dedicated landing worker (status completion moves with
        // it, so the order above is unchanged) and this I/O worker goes
        // straight back to reads -- geometry and animation no longer
        // wait behind texture detile. No landing worker: inline, as
        // before.
        {
            let mut landing = scheduler
                .landing
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let bytes = u64::from(job.request.destination_size);
            match landing_decision(
                matches!(job.into, Some(Destination::Buffer(..))),
                scheduler.landing_started.load(Ordering::Acquire),
                landing.len(),
                landing.total_bytes(),
                bytes,
                landing_prio(),
            ) {
                Landing::Pool => {
                    // V4.19: the stamp also feeds the landing-prio
                    // 250 ms escalation; without it (stats off,
                    // the playing state) escalation never fired
                    // and the A/B behaved unlike the game.
                    let (tier, queued_at) = (job.tier, Stamp::now_if(landing_prio()));
                    landing.push(LandingJob {
                        job,
                        result,
                        spent,
                        tier,
                        bytes,
                        queued_at,
                        order: 0,
                    });
                    stats::landing_queued_bytes(landing.total_bytes());
                    // V4.21 light counter, no DS_STATS needed.
                    clancy_gpu::queues::ram_landing_queued(landing.total_bytes());
                    clancy_gpu::mipgap::set_stage(
                        clancy_gpu::mipgap::Stage::Landing,
                        landing.total_bytes(),
                        landing.len() as u64,
                    );
                    // Under the lock, after the push, before the wake:
                    // a landing pop must never decrement first.
                    stats::handed_to_landing();
                    drop(landing);
                    scheduler.landing_work.notify_one();
                    jobs_done += 1;
                    if ds_yield_due(yield_on, jobs_done) {
                        clancy_gpu::queues::ram_ds_yield();
                        std::thread::yield_now();
                    }
                    lanes = scheduler.lock();
                    continue;
                }
                Landing::InlineFull => {
                    stats::landing_full_tier(job.tier);
                    clancy_gpu::queues::ram_landing_full(job.tier);
                }
                Landing::Inline => {}
            }
        }
        if let Some(into) = job.into.take() {
            let began = std::time::Instant::now();
            clancy_gpu::mips::landed(into, result.is_ok());
            stats::landed_took(
                began.elapsed().as_micros() as u64,
                true,
                job.tier,
                u64::from(job.request.destination_size),
            );
        }
        finish_job(scheduler, &mut job, result, spent, false);
        jobs_done += 1;
        if ds_yield_due(yield_on, jobs_done) {
            clancy_gpu::queues::ram_ds_yield();
            std::thread::yield_now();
        }
        lanes = scheduler.lock();
    }
}

/// Publishes an executed job's completion: stats, file release, then
/// `Lanes::finish` (status entries) under the scheduler lock, waking
/// staging-starved workers and `close` waiters. Shared by the I/O
/// worker (inline) and the landing worker (after `mips::landed`).
fn finish_job(
    scheduler: &'static Scheduler,
    job: &mut Job,
    result: Result<Served, HRESULT>,
    spent: stats::Spent,
    from_landing: bool,
) {
    stats::finished(
        &job.request,
        *result.as_ref().unwrap_or(&Served::Failed),
        spent,
        from_landing,
    );
    // The minute's streaming figures (CLANCY_STREAM_LOG=1): counted with
    // its time from Submit, on whichever worker publishes completion.
    if clancy_gpu::cardmem::stream_log() {
        clancy_gpu::cardmem::storage_request_done(
            job.queued.age_us().map(std::time::Duration::from_micros),
            result.is_ok(),
        );
    }
    // Release the file handle before taking the scheduler lock and before
    // `Lanes::finish` publishes status completion.
    job.request.release_file();
    let mut lanes = scheduler.lock();
    lanes.finish(job, result.map(drop));
    if std::mem::take(&mut lanes.starved) {
        scheduler.work.notify_all();
    }
    drop(lanes);
    scheduler.finished.notify_all();
}

/// A landing worker: detiles executed mip reads and only then
/// publishes their completion ([`finish_job`]), FIFO. Normal
/// priority unless `CLANCY_DSTORAGE_PRIORITY=below`, like the I/O
/// workers: landing is on the texture's critical path, but must not
/// preempt the title's own threads.
fn land(scheduler: &'static Scheduler) {
    #[cfg(windows)]
    // SAFETY: pseudo-handle is valid for the current thread.
    unsafe {
        let priority =
            if dstorage_priority_normal(std::env::var("CLANCY_DSTORAGE_PRIORITY").ok().as_deref())
            {
                windows_sys::Win32::System::Threading::THREAD_PRIORITY_NORMAL
            } else {
                windows_sys::Win32::System::Threading::THREAD_PRIORITY_BELOW_NORMAL
            };
        windows_sys::Win32::System::Threading::SetThreadPriority(
            windows_sys::Win32::System::Threading::GetCurrentThread(),
            priority,
        );
    }
    loop {
        let mut landing = scheduler
            .landing
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let Some(mut item) = landing.pop(landing_prio()) else {
            drop(
                scheduler
                    .landing_work
                    .wait(landing)
                    .unwrap_or_else(|e| e.into_inner()),
            );
            continue;
        };
        stats::landing_started();
        stats::landing_wait(item.tier, item.bytes, item.queued_at);
        clancy_gpu::mipgap::set_stage(
            clancy_gpu::mipgap::Stage::Landing,
            landing.total_bytes(),
            landing.len() as u64,
        );
        drop(landing);
        if let Some(into) = item.job.into.take() {
            let began = std::time::Instant::now();
            clancy_gpu::mips::landed(into, item.result.is_ok());
            stats::landed_took(
                began.elapsed().as_micros() as u64,
                false,
                item.tier,
                item.bytes,
            );
        }
        finish_job(scheduler, &mut item.job, item.result, item.spent, true);
    }
}

impl Lanes {
    /// Starts the next read of the class with the least virtual time, from
    /// its lane that has started the fewest bytes, if the staging buffer
    /// has room for it (or nothing else holds any). If the winning lane's
    /// front request exceeds remaining staging, allows up to `MAX_HOL_BYPASS`
    /// smaller front requests from other lanes to bypass, then pauses bypasses
    /// until in-flight staging drains enough for the blocked winner (or
    /// `staged == 0` for oversized requests).
    fn start(&mut self) -> Option<Job> {
        if let Some(blocked) = self.blocked {
            let still_front = self
                .lanes
                .get(&blocked.lane)
                .and_then(|l| l.reads.front())
                .is_some_and(|(seq, ..)| *seq == blocked.seq);
            if !still_front {
                self.blocked = None;
            }
        }

        let clock = self.clock;
        let staged = self.staged;
        let staging = self.staging;
        let key = |l: &Lane, seq: u64| (clock[l.class], l.class, l.clock, seq);
        let fits = |bytes: u64| staged == 0 || staged.saturating_add(bytes) <= staging;

        let (_, winner_id, winner_seq, winner_staging) = {
            // Age boost first: a front past the ceiling wins ahead
            // of virtual time (staging/bypass below still apply).
            let boost = ds_age_boost_ms();
            let aged = (boost > 0).then(|| {
                if ds_tex_prio() {
                    let candidates: Vec<(u64, u64, u64)> = self
                        .lanes
                        .values()
                        .filter_map(|l| {
                            let (seq, _, stamp, into) = l.reads.front()?;
                            let threshold = if tier_of(into) == 0 {
                                boost.min(50)
                            } else {
                                boost
                            };
                            Some((stamp.age_ms()?, threshold, *seq))
                        })
                        .collect();
                    age_boost_pick_tiered(&candidates, boost)
                } else {
                    let candidates: Vec<(u64, u64)> = self
                        .lanes
                        .values()
                        .filter_map(|l| {
                            let (seq, _, stamp, _) = l.reads.front()?;
                            Some((stamp.age_ms()?, *seq))
                        })
                        .collect();
                    age_boost_pick(&candidates, boost)
                }
            }).flatten();
            match aged {
                Some(seq) => self
                    .lanes
                    .iter()
                    .filter_map(|(&id, l)| {
                        let (s, req, _, _) = l.reads.front()?;
                        (*s == seq).then_some((key(l, *s), id, *s, staging_bytes(req)))
                    })
                    .next()?,
                None => self
                    .lanes
                    .iter()
                    .filter_map(|(&id, l)| {
                        let (seq, req, _, _) = l.reads.front()?;
                        Some((key(l, *seq), id, *seq, staging_bytes(req)))
                    })
                    .min_by_key(|&(k, _, _, _)| k)?,
            }
        };

        let id = if fits(winner_staging) {
            if self.blocked.is_some_and(|b| b.seq == winner_seq) {
                self.blocked = None;
            }
            winner_id
        } else {
            // Preserve accumulated bypasses if another blocked leader takes
            // over while `staged > 0` so alternating leaders cannot starve.
            let bypasses = self.blocked.map_or(0, |b| b.bypasses);
            if self.blocked.is_none_or(|b| b.seq != winner_seq) {
                self.blocked = Some(BlockedWinner {
                    lane: winner_id,
                    seq: winner_seq,
                    bypasses,
                });
            }
            if bypasses >= MAX_HOL_BYPASS {
                self.starved = true;
                stats::refused();
                // HoL idle: workers pause with work waiting; the
                // winner/staged sizes say whether that is the
                // staging bound doing its job or idle waste.
                let waiting: usize = self.lanes.values().map(|l| l.reads.len()).sum();
                if waiting > 0 {
                    stats::hol_idle(winner_staging, staged, bypasses as u64);
                }
                return None;
            }
            let prio = ds_tex_prio();
            let Some(bypass_id) = self
                .lanes
                .iter()
                .filter_map(|(&id, l)| {
                    let (seq, req, _, into) = l.reads.front()?;
                    // Under texture urgency a tier-0 front that fits
                    // bypasses first; the bypass bound is unchanged.
                    let tier = if prio { tier_of(into) } else { 0 };
                    fits(staging_bytes(req)).then_some(((tier, key(l, *seq)), id))
                })
                .min_by_key(|&(k, _)| k)
                .map(|(_, id)| id)
            else {
                self.starved = true;
                stats::refused();
                return None;
            };
            if let Some(blocked) = &mut self.blocked {
                blocked.bypasses += 1;
            }
            stats::hol_bypass();
            bypass_id
        };
        let lane = self.lanes.get_mut(&id)?;
        let class = lane.class;
        let (seq, request, queued, into) = lane.reads.pop_front()?;
        let staging = staging_bytes(&request);
        lane.running.insert(seq, request.address_destination());
        self.staged += staging;
        stats::staged_peak(self.staged, self.staging);
        let size = u64::from(request.destination_size.max(request.source_size)).max(1);
        self.now = self.clock[class];
        self.clock[class] += size * COST[class];
        self.lane_now[class] = lane.clock;
        lane.clock += size;
        let (tier, dest_kind) = (tier_of(&into), dest_kind_of(&into));
        Some(Job {
            lane: id,
            seq,
            request,
            into,
            staging,
            queued,
            class,
            tier,
            dest_kind,
        })
    }

    fn release_staging(&mut self, job: &mut Job) {
        self.staged -= std::mem::take(&mut job.staging);
    }

    fn finish(&mut self, job: &Job, result: Result<(), HRESULT>) {
        self.staged -= job.staging;
        if let Some(lane) = self.lanes.get_mut(&job.lane) {
            if let Some(dest) = lane.running.remove(&job.seq) { self.destinations.remove(dest); }
            if let Err(hr) = result {
                lane.failures.insert(job.seq, hr);
            }
            lane.flush();
        }
    }

    /// Moves a queue's enqueued commands to the workers (on the title's
    /// Submit, or because the queue fills).
    fn submit(&mut self, id: u64) {
        let Some(class) = self.lanes.get(&id).map(|l| l.class) else {
            return;
        };
        // A class that had nothing waiting starts from now, not from the
        // credit it left behind.
        if !self
            .lanes
            .values()
            .any(|l| l.class == class && !l.reads.is_empty())
        {
            self.clock[class] = self.clock[class].max(self.now);
        }
        let Some(lane) = self.lanes.get_mut(&id) else {
            return;
        };
        if lane.reads.is_empty() {
            lane.clock = lane.clock.max(self.lane_now[class]);
        }
        // The Submit stamp is also kept for the minute's streaming
        // figures (CLANCY_STREAM_LOG=1); off, as before.
        let now = Stamp::now_if(
            ds_age_boost_ms() > 0 || stats::ds_stats() || clancy_gpu::cardmem::stream_log(),
        );
        for command in lane.unsubmitted.drain(..) {
            let seq = self.next_seq;
            self.next_seq += 1;
            match command {
                Command::Read(request, into) => {
                    stats::enqueue_wait(
                        class,
                        dest_kind_of(&into),
                        u64::from(request.destination_size),
                        request.enqueued,
                    );
                    lane.reads.push_back((seq, request, now, into));
                }
                Command::Status(mut status) => {
                    status.submitted = now;
                    lane.statuses.push_back((seq, status));
                }
            }
        }
        lane.flush();
        if stats::ds_stats() {
            stats::depth(self.lanes.values().map(|l| l.reads.len()).sum());
        }
    }
}

impl Lane {
    fn new(priority: i8, capacity: u16) -> Lane {
        Lane {
            class: priority.clamp(-1, 2).wrapping_add(1) as usize,
            capacity: usize::from(capacity),
            clock: 0,
            unsubmitted: Vec::new(),
            reads: VecDeque::new(),
            statuses: VecDeque::new(),
            running: BTreeMap::new(),
            failures: BTreeMap::new(),
            closed: false,
        }
    }

    /// Requests and status entries held, submitted or not.
    fn entries(&self) -> usize {
        self.unsubmitted.len() + self.reads.len() + self.statuses.len() + self.running.len()
    }

    /// Writes the status entries whose earlier reads have all finished.
    fn flush(&mut self) {
        while let Some(&(seq, _)) = self.statuses.front() {
            let waiting = self.reads.front().map(|r| r.0);
            if waiting.into_iter().chain(self.running.first_key_value().map(|r| *r.0)).any(|s| s < seq) {
                return;
            }
            let Some((_, status)) = self.statuses.pop_front() else {
                return;
            };
            let later = self.failures.split_off(&seq);
            let first = std::mem::replace(&mut self.failures, later)
                .into_values()
                .next();
            status
                .entry()
                .store(first.unwrap_or(S_OK), Ordering::Release);
            stats::status_written(status.submitted);
        }
    }
}

/// Staging bytes a request holds while it runs: what it buffers between
/// the file and the destination. Plain file reads have a bounce buffer too;
/// zlib before BCPack also holds the inflated source alongside the input.
fn staging_bytes(request: &Request) -> u64 {
    let file = request.options & MEMORY_SOURCE == 0;
    let two_stages = request.options & ZLIB != 0 && request.options & BCPACK != 0;
    u64::from(file) * u64::from(request.source_size)
        + u64::from(two_stages) * u64::from(request.intermediate_size)
}

/// Notifies `clancy_gpu::mips` that an unrun read's transient mip buffer failed
/// so its buffer and open mip-change counter are released. Must be called
/// without holding the scheduler lock.
fn drop_unrun(command: Command) {
    if let Command::Read(_, Some(into)) = command {
        clancy_gpu::mips::landed(into, false);
    }
}

/// Ends a queue: what was not started is dropped, and this waits for the
/// reads already running (they write title memory).
fn close_lane(id: u64) {
    let Some(scheduler) = scheduler() else {
        return;
    };
    let mut dropped = Vec::new();
    let mut dropped_requests = Vec::new();
    let mut lanes = scheduler.lock();
    let Lanes { lanes: queues, destinations, .. } = &mut *lanes;
    let Some(lane) = queues.get_mut(&id) else {
        return;
    };
    lane.closed = true;
    for command in lane.unsubmitted.drain(..) {
        if let Command::Read(r, into) = command {
            destinations.remove(r.address_destination());
            dropped_requests.push(r);
            if let Some(into) = into {
                dropped.push(into);
            }
        }
    }
    for (_, r, _, into) in lane.reads.drain(..) {
        destinations.remove(r.address_destination());
        dropped_requests.push(r);
        if let Some(into) = into {
            dropped.push(into);
        }
    }
    lane.statuses.clear(); // releases their arrays
    while lanes.lanes.get(&id).is_some_and(|l| !l.running.is_empty()) {
        lanes = scheduler
            .finished
            .wait(lanes)
            .unwrap_or_else(|e| e.into_inner());
    }
    lanes.lanes.remove(&id);
    scheduler.finished.notify_all();
    drop(lanes);
    drop(dropped_requests);
    for into in dropped {
        clancy_gpu::mips::landed(into, false);
    }
}

/// A read request as the title builds it, 0x48 bytes.
#[repr(C)]
#[derive(Clone, Copy)]
struct Request {
    options: u64,
    /// An address, or with `PAGE_DESTINATION` an array of 64 KiB page
    /// numbers (such a request fails, [`execute`]).
    destination: *mut c_void,
    /// With `PAGE_DESTINATION`, the low 16 bits are where in the first page
    /// the destination starts.
    _page_offset: u64,
    destination_size: u32,
    /// Our file object, or with `MEMORY_SOURCE` an address.
    source: *const c_void,
    offset: u64,
    source_size: u32,
    /// Compressed size between two decompression stages; unused here.
    intermediate_size: u32,
    /// Matched by cancellation; the title leaves it 0.
    tag: u64,
    name: *const c_char,
}

impl Request {
    /// The range of title memory the read writes, if it names it by address
    /// (not with `PAGE_DESTINATION`).
    fn address_destination(&self) -> Option<(usize, usize)> {
        (self.options & PAGE_DESTINATION == 0).then_some((self.destination as usize, self.destination_size as usize))
    }

    /// Our file object for a file-backed request (`None` for memory sources,
    /// unsupported options that never dereference `source`, or null).
    fn file_source(&self) -> Option<*mut Instance<File>> {
        (self.options & !(ZLIB | BCPACK) == 0 && !self.source.is_null())
            .then(|| self.source.cast_mut().cast())
    }
}

/// A queued read request, holding a reference on its file source (if any) so
/// releasing an `IDStorageFile` after enqueueing cannot free it while the
/// request is still queued or running.
struct QueuedRequest {
    request: Request,
    /// When the title enqueued it (enqueue->Submit stage age).
    enqueued: Stamp,
}

impl QueuedRequest {
    fn new(request: Request) -> Self {
        if let Some(file) = request.file_source() {
            add_ref_instance(file);
        }
        Self {
            request,
            enqueued: Stamp::now_if(stats::ds_stats()),
        }
    }

    /// Releases the held file reference early (outside the scheduler lock and
    /// before status completion is published).
    fn release_file(&mut self) {
        if let Some(file) = self.request.file_source() {
            self.request.source = std::ptr::null();
            release(file);
        }
    }
}

impl Drop for QueuedRequest {
    fn drop(&mut self) {
        self.release_file();
    }
}

impl std::ops::Deref for QueuedRequest {
    type Target = Request;

    fn deref(&self) -> &Request {
        &self.request
    }
}

/// Whether a read the layer serves, enqueued and not finished or dropped,
/// writes title memory in `[at, at + len)` by address: the streaming
/// allocator's question before it hands a released block out again
/// (`clancy_gpu::pager` `install`).
pub fn destination_in_flight(at: usize, len: usize) -> bool {
    let Some(scheduler) = scheduler() else {
        return false;
    };
    scheduler.lock().destinations.meets(at, len)
}

// Request options.
/// Inflate zlib (RFC 1950) data.
const ZLIB: u64 = 1;
/// Bits 1-4: decode BCPack data of this BC format number (0: none).
const BCPACK: u64 = 0xf << 1;
/// The destination is physical pages: the title's streaming pager's pool
/// named its pages so, and it does not run (`clancy_gpu::pager`), so every
/// read names its destination by address. A request with it fails, said
/// once ([`execute`]).
const PAGE_DESTINATION: u64 = 1 << 21;
const MEMORY_SOURCE: u64 = 1 << 22;
// Bits 5-20 select a further transform, bit 23 a source in physical pages;
// The title's packages need neither, so requests with them fail.

enum Command {
    /// A read, with where its address destination lies, asked at its
    /// enqueue (`clancy_gpu::mips::destination`; none for page
    /// destinations): from then on the request names that memory, and one
    /// in a mip handle's transient buffer holds the buffer's memory until
    /// the request has run (`clancy_gpu::mips::landed`) or is dropped
    /// unrun (a queue closed).
    Read(QueuedRequest, Option<Destination>),
    Status(Status),
}


/// A status entry to write, holding a reference on its array.
struct Status {
    array: Array,
    index: u32,
    /// When the title submitted it.
    submitted: Stamp,
}

impl Drop for Status {
    fn drop(&mut self) {
        release(self.array);
    }
}

impl Status {
    fn entry(&self) -> &AtomicI32 {
        // SAFETY: we hold a reference; the index was checked when enqueued.
        &unsafe { &*self.array }.state.entries[self.index as usize]
    }
}

extern "system" fn enqueue_request(this: QueueRef, request: *const Request) {
    // SAFETY: the title passes its request (null tolerated).
    let Some(&request) = (unsafe { request.as_ref() }) else {
        return;
    };
    let into = request
        .address_destination()
        .map(|(at, len)| clancy_gpu::mips::destination(at, len));
    queue(this, Command::Read(QueuedRequest::new(request), into));
}

extern "system" fn enqueue_status(this: QueueRef, array: Array, index: u32) {
    // SAFETY: the title passes an array we created (null tolerated).
    let Some(entries) = (unsafe { array.as_ref() }).map(|a| &a.state.entries) else {
        return;
    };
    let Some(entry) = entries.get(index as usize) else {
        tracing::warn!(index, "dstorage: status entry out of range");
        return;
    };
    entry.store(E_PENDING, Ordering::Release);
    add_ref_instance(array);
    queue(
        this,
        Command::Status(Status {
            array,
            index,
            submitted: Stamp::now(),
        }),
    );
}

/// Adds a command to the queue; blocks while the queue is full. A queue's
/// requests start at the title's Submit and not before.
///
/// The title fills a batch of up to 4,095 requests into a queue of 4,159
/// (`g_xmem_stream_batch_request_limit` 4095, set by sub_1428CB7D0; the
/// queue line in the log says its capacity) and only at its own Submit
/// (`xmem_pager_submit_vfn` 0x1400E88F0) makes their destinations: first
/// `xmem_pager_flush` 0x140F2C470 maps the batch's pages in its CPU window
/// (`XMemMapPhysicalPagesScatter`) and its GPU window (the page-mapping
/// copies) and writes each mapped page's physical frame into
/// `g_xmem_pager_page_frames` (`xmem_pager_set_page_frame` 0x1455AA6A0,
/// called only there), the array a page-destination request names; then
/// it enqueues the status entry and submits. A request started before
/// that reads the page array of the last mapping of those pages (no code
/// clears an entry when a page is unmapped: `xmem_pager_take_page_frame`
/// 0x14221BA60 leaves it) or zeros (`filled`), and an address destination
/// in the CPU window is written before its pages are mapped there: the
/// bytes go to the pages of the range's previous owner, and the pages the
/// title's resource gets keep what they held. The title sees the request
/// complete all the same and places the resource.
///
/// A queue submits on its own only when it is full and the title could
/// otherwise wait for room forever (never with the title's batches, which
/// fit).
/// Paging heartbeat (`CLANCY_PAGING_HEARTBEAT=1`, opt-in OFF,
/// V4.08): count title waits on a full DirectStorage queue.
/// Counter only; read once.
fn paging_heartbeat() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = clancy_core::switch::flag("CLANCY_PAGING_HEARTBEAT", false);
        tracing::info!(on, "dstorage: paging heartbeat counter (CLANCY_PAGING_HEARTBEAT)");
        on
    })
}

/// Finished full-queue waits by heartbeat bucket, total ms,
/// max ms, since the start (said when a wait crosses 1 s).
static PAGING_HB: [std::sync::atomic::AtomicU64; 6] =
    [const { std::sync::atomic::AtomicU64::new(0) }; 6];

fn note_paging_heartbeat(elapsed_ms: u64) {
    use std::sync::atomic::Ordering::Relaxed;
    PAGING_HB[clancy_core::switch::heartbeat_bucket(elapsed_ms)].fetch_add(1, Relaxed);
    PAGING_HB[4].fetch_add(elapsed_ms, Relaxed);
    PAGING_HB[5].fetch_max(elapsed_ms, Relaxed);
    if elapsed_ms >= 1000 {
        let h: Vec<u64> = PAGING_HB.iter().map(|c| c.load(Relaxed)).collect();
        tracing::info!(
            "dstorage paging heartbeat (CLANCY_PAGING_HEARTBEAT): a full-queue wait of {elapsed_ms} ms; waits under 50 ms {}, 50-200 {}, 200-1000 {}, over 1000 {}; total {} ms, max {} ms (counter only)",
            h[0], h[1], h[2], h[3], h[4], h[5],
        );
    }
}

fn queue(this: QueueRef, command: Command) {
    // SAFETY: a queue we created and the title still holds.
    let id = unsafe { &*this }.state.id;
    let Some(scheduler) = scheduler() else {
        drop_unrun(command);
        return;
    };
    let mut lanes = scheduler.lock();
    loop {
        let Some(lane) = lanes.lanes.get(&id).filter(|l| !l.closed) else {
            drop(lanes);
            drop_unrun(command);
            return; // closed: dropped (a status releases its array; mip reads land failed)
        };
        // One slot stays free, as the console's count of empty slots says.
        if lane.entries() + 1 < lane.capacity.max(2) {
            break;
        }
        // Full with commands the title has not submitted: nothing would
        // ever make room. They go now.
        if !lane.unsubmitted.is_empty() {
            lanes.submit(id);
            scheduler.work.notify_all();
            continue;
        }
        let waited = Stamp::now();
        if paging_heartbeat() {
            // V4.08 counter only: same wait, in 50 ms slices,
            // counting how long the title waited on a full
            // queue. Nothing is released by waking; the outer
            // loop re-judges room exactly as before.
            let began = std::time::Instant::now();
            loop {
                let (next, _) = scheduler
                    .finished
                    .wait_timeout(lanes, std::time::Duration::from_millis(clancy_core::switch::HEARTBEAT_SLICE_MS))
                    .unwrap_or_else(|e| e.into_inner());
                lanes = next;
                let room = lanes
                    .lanes
                    .get(&id)
                    .is_some_and(|l| !l.closed && (l.entries() + 1 < l.capacity.max(2) || !l.unsubmitted.is_empty()));
                if !clancy_core::switch::heartbeat_step(began.elapsed().as_millis() as u64, room) {
                    break;
                }
            }
            note_paging_heartbeat(began.elapsed().as_millis() as u64);
        } else {
            lanes = scheduler
                .finished
                .wait(lanes)
                .unwrap_or_else(|e| e.into_inner());
        }
        stats::queue_blocked(waited);
    }
    let Lanes { lanes: queues, destinations, .. } = &mut *lanes;
    let Some(lane) = queues.get_mut(&id) else {
        drop(lanes);
        drop_unrun(command);
        return;
    };
    if let Command::Read(r, _) = &command { destinations.add(r.address_destination()); }
    lane.unsubmitted.push(command);
}

extern "system" fn submit(this: QueueRef) {
    let _zone = clancy_tracy::zone!("dstorage: the title submits");
    // SAFETY: as above.
    let id = unsafe { &*this }.state.id;
    let Some(scheduler) = scheduler() else {
        return;
    };
    let mut lanes = scheduler.lock();
    let pending = lanes.lanes.get(&id).map_or(0, |l| l.unsubmitted.len());
    tracing::trace!(commands = pending, "dstorage: submit");
    lanes.submit(id);
    drop(lanes);
    // At most one read each can start: a worker per submitted command, not
    // the whole pool to contend for the lock and go back to sleep (a worker
    // that is running takes the next read itself when it finishes).
    for _ in 0..pending.clamp(1, 64) {
        scheduler.work.notify_one();
    }
}

/// Ends the queue whatever its reference count: what was not started never
/// completes, and this returns once the reads already running have
/// finished. The title calls this, not `Release`.
extern "system" fn close(this: QueueRef) {
    // SAFETY: as above.
    close_lane(unsafe { &*this }.state.id);
}

/// A short actionable hint for common source-data failures.
fn failure_hint(hr: HRESULT) -> Option<&'static str> {
    match hr {
        INVALID_DATA => Some(
            "the compressed source was rejected as invalid; if this repeats for one title, verify its game files",
        ),
        END_OF_FILE => Some(
            "the requested range extends past the source length; check the request offset and file size",
        ),
        _ => None,
    }
}

/// The file a request reads, by the path the title opened it
/// with (empty for a memory source).
fn file_name(request: &Request) -> &str {
    if request.options & MEMORY_SOURCE != 0 || request.source.is_null() {
        return "";
    }
    // SAFETY: a file object we created; `QueuedRequest` holds a
    // reference on it until the request finishes.
    &unsafe { &*request.source.cast::<Instance<File>>() }.state.name
}

/// How long a failed file read keeps being retried (upstream
/// 1.9.1: about six seconds, the file reopened each time, before
/// the request fails).
const READ_RETRY_WINDOW: std::time::Duration = std::time::Duration::from_secs(6);

/// The wait before retry `attempt` (0-based) of a failed read,
/// `elapsed` already waited: doubling from 100 ms to a 1 s cap,
/// none once the next wait would pass [`READ_RETRY_WINDOW`]. Pure.
fn retry_delay(attempt: u32, elapsed: std::time::Duration) -> Option<std::time::Duration> {
    let delay = std::time::Duration::from_millis((100u64 << attempt.min(4)).min(1000));
    (elapsed + delay <= READ_RETRY_WINDOW).then_some(delay)
}

/// Whether a read error (its Win32 code) may pass on a retry:
/// sharing/lock and device errors may; end-of-file and invalid
/// data are what they are. Pure.
fn read_retryable(code: Option<i32>) -> bool {
    !matches!(code, None | Some(38) | Some(13))
}

/// Says why a request failed, naming its file; its result.
fn fail(request: &Request, hr: HRESULT, why: &str) -> HRESULT {
    tracing::warn!(
        file = file_name(request),
        options = format_args!("{:#x}", request.options),
        offset = request.offset,
        source_size = request.source_size,
        destination_size = request.destination_size,
        intermediate_size = request.intermediate_size,
        tag = request.tag,
        name = text(request.name),
        hr = format_args!("{:#010x}", hr as u32),
        hint = ?failure_hint(hr),
        "dstorage: request failed: {why}"
    );
    hr
}

/// Reads, inflates and/or unpacks, and writes one request; how it was
/// served.
fn execute(request: &Request, into: Option<&Destination>) -> Result<Served, HRESULT> {
    let _zone = clancy_tracy::zone!("dstorage: request", "{} B", request.destination_size);
    let options = request.options;
    let fail = |hr: HRESULT, why: &str| fail(request, hr, why);
    if options & PAGE_DESTINATION != 0 {
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::error!(
                options = format_args!("{options:#x}"),
                destination_size = request.destination_size,
                name = text(request.name),
                "dstorage: requests that name their destination by physical pages are not supported: they fail \
                 with their destinations unwritten"
            );
        });
        return Err(E_NOTIMPL);
    }
    if options & !(ZLIB | BCPACK | MEMORY_SOURCE) != 0 {
        return Err(fail(E_NOTIMPL, "unsupported options"));
    }
    if request.source.is_null() || request.destination.is_null() {
        return Err(fail(E_INVALIDARG, "no source or destination"));
    }
    let bc = ((options & BCPACK) >> 1) as u8;
    let size = request.destination_size as usize;
    if options & (ZLIB | BCPACK) == 0 {
        if request.source_size > request.destination_size {
            return Err(fail(E_INVALIDARG, "source larger than destination"));
        }
        let size = request.source_size as usize;
        if !matches!(into, Some(Destination::Title | Destination::Buffer(..))) {
            return Err(fail(E_INVALIDARG, "copying"));
        }
        // A file read into a title address is the kernel's write, and the
        // kernel does not fault into the GPU side's guard: a block guarded
        // again between `kernel_write_begins` and the read (the guard over all
        // the views of a page protects other views from other threads) made
        // the read fail with ERROR_INVALID_USER_BUFFER, and the title stops
        // at the failed request (runs amd-C and amd-C2, seconds after the
        // world's first frame). It is read beside and copied in: our copy
        // faults into the guard like the title's own writes.
        // Opening title pages before file I/O leaves them exposed throughout
        // the disk wait, and reports a write even if no bytes could be read.
        let bytes = if options & MEMORY_SOURCE == 0 {
            Some(read_file_bytes(request).map_err(|hr| fail(hr, "reading the plain source"))?)
        } else { None };
        let written = stats::timed(Phase::Write, || {
            into_destination(request, into, size, |out| {
                if let Some(data) = &bytes { out.copy_from_slice(data); }
                else { read_into(request, out)?; }
                Ok(size)
            })
        });
        if let Some(bytes) = bytes {
            kept::give(bytes);
        }
        return written.map(|()| Served::Plain).map_err(|hr| fail(hr, "copying"));
    }
    let tables = if bc != 0 { Some(bcpack_tables()?) } else { None };
    // The store: a BCPack request from a file it holds is written from
    // there, through the same destination path as a decode.
    let wanted = store::wanted(request, file_id(request));
    let stored = wanted.as_ref().and_then(|w| stats::timed(Phase::Store, || w.get()));
    if let (Some(wanted), Some(stored)) = (&wanted, stored) {
        let bytes = stored.bytes();
        if store::check() {
            let mut decoded = vec![0; size];
            let n = unpacked_source(request, bc)
                .and_then(|source| unpack(request, bc, tables, &source, &mut decoded))
                .ok();
            wanted.checked(request, bytes, n.map(|n| &decoded[..n]));
        }
        let n = bytes.len().min(size);
        stats::timed(Phase::Write, || {
            into_destination(request, into, size, |out| {
                out[..n].copy_from_slice(&bytes[..n]);
                Ok(n)
            })
        })?;
        return Ok(Served::Stored);
    }
    let source = unpacked_source(request, bc)?;
    let mut kept = None;
    stats::timed(Phase::Write, || {
        into_destination(request, into, size, |out| {
            let n = match unpack(request, bc, tables, &source, out) {
                Ok(n) => n,
                // Damaged data is reread once (upstream 1.9.1).
                Err(INVALID_DATA) if request.options & MEMORY_SOURCE == 0 => {
                    let again = unpacked_source(request, bc)?;
                    unpack(request, bc, tables, &again, out)?
                }
                Err(hr) => return Err(hr),
            };
            if let Some(wanted) = &wanted {
                kept = stats::timed(Phase::Store, || wanted.keep(&out[..n]));
            }
            Ok(n)
        })
    })?;
    if let Cow::Owned(source) = source {
        kept::give(source);
    }
    if let (Some(wanted), Some(kept)) = (wanted, kept) {
        wanted.put(kept);
    }
    tracing::trace!(
        options = format_args!("{options:#x}"),
        offset = request.offset,
        size,
        "dstorage: request done"
    );
    Ok(Served::Decoded)
}

/// The store's name for a request's file (none for a memory source).
fn file_id(request: &Request) -> Option<&store::FileId> {
    if request.options & MEMORY_SOURCE != 0 {
        return None;
    }
    // SAFETY: a file object we created; `QueuedRequest` holds a reference on
    // it until the request finishes.
    unsafe { &*request.source.cast::<Instance<File>>() }
        .state
        .id
        .as_ref()
}

/// A compressed request's source as the last stage takes it: read, and
/// with zlib before BCPack (the console's order) inflated.
fn unpacked_source(request: &Request, bc: u8) -> Result<Cow<'static, [u8]>, HRESULT> {
    let source = read_source(request).map_err(|hr| fail(request, hr, "reading the source"))?;
    if bc != 0 && request.options & ZLIB != 0 {
        let mut packed = kept::take(request.intermediate_size as usize);
        let n = match inflate(&source, &mut packed) {
            Ok(n) => n,
            // Damaged data is reread once (upstream 1.9.1): the
            // bytes may have been torn by a file being replaced.
            Err(INVALID_DATA) if request.options & MEMORY_SOURCE == 0 => {
                let again = read_source(request)
                    .map_err(|hr| fail(request, hr, "rereading the damaged source"))?;
                inflate(&again, &mut packed).map_err(|hr| fail(request, hr, "zlib"))?
            }
            Err(hr) => return Err(fail(request, hr, "zlib")),
        };
        packed.truncate(n);
        if let Cow::Owned(source) = source {
            kept::give(source);
        }
        return Ok(Cow::Owned(packed));
    }
    Ok(source)
}

/// The last stage into `out` (the destination's size): BCPack with
/// `tables`, else zlib. Returns the bytes it produced.
fn unpack(request: &Request, bc: u8, tables: Option<&Tables>, source: &[u8], out: &mut [u8]) -> Result<usize, HRESULT> {
    match tables {
        Some(tables) => stats::timed(Phase::Unpack, || unpack_bcpack(bc, source, out, tables))
            .map(|()| out.len())
            .map_err(|e| fail(request, INVALID_DATA, &e)),
        None => inflate(source, out).map_err(|hr| fail(request, hr, "zlib")),
    }
}

/// One BCPack stream into `out`: the fast decoder when
/// `CLANCY_FAST_BCPACK` is on (see [`fast_bcpack_tables`]), the scalar
/// one otherwise and whenever the fast one refuses a stream. The
/// fallback is safe because the crate leaves `out` untouched on an
/// error; it warns once, so a refusal the scalar decoder then accepts
/// is visible in the log instead of silently masking a crate bug.
fn unpack_bcpack(bc: u8, source: &[u8], out: &mut [u8], tables: &Tables) -> Result<(), String> {
    if let Some(fast) = fast_bcpack_tables() {
        match fast_bcpack::decode(bc, source, out, fast) {
            Ok(()) => return Ok(()),
            Err(e) => {
                static WARNED: AtomicBool = AtomicBool::new(false);
                if !WARNED.swap(true, Ordering::Relaxed) {
                    tracing::warn!(
                        bc,
                        "dstorage: fast-bcpack refused a BCPack stream ({e}); \
                         the scalar decoder takes it and any later refusal \
                         (warned once)"
                    );
                }
            }
        }
    }
    bcpack::decode(bc, source, out, tables).map_err(|e| e.to_string())
}

/// `CLANCY_FAST_BCPACK=1` (opt-in, off by default): decode BCPack with
/// the `fast-bcpack` crate (AVX2 rANS lanes, scalar fallback inside
/// the crate on older CPUs) instead of the scalar decoder in
/// `clancy-formats`. The tables are the ones clancy ships, parsed
/// once from the same bytes (`bcpack::IDENTITY[1]`), so the decoded
/// bytes, the store's identity and its keys do not change with the
/// flag: entries either decoder wrote serve the other, which the
/// byte-equality bench and the store check have to keep proving.
/// `CLANCY_BCPACK_OLD_BC7` keeps the scalar decoder, whose old BC7
/// dictionary reading the crate does not reproduce. A table file the
/// crate refuses also keeps the scalar decoder, with one warning.
/// The gain shows only where decoding happens at all: store misses,
/// memory requests and first passes over new areas.
fn fast_bcpack_tables() -> Option<&'static fast_bcpack::Tables> {
    static TABLES: OnceLock<Option<fast_bcpack::Tables>> = OnceLock::new();
    TABLES
        .get_or_init(|| {
            if !clancy_core::switch::flag("CLANCY_FAST_BCPACK", false) {
                return None;
            }
            if bcpack::old_bc7_reading() {
                tracing::info!(
                    "dstorage: CLANCY_BCPACK_OLD_BC7 keeps the scalar BCPack \
                     decoder (CLANCY_FAST_BCPACK ignored)"
                );
                return None;
            }
            match fast_bcpack::Tables::parse(bcpack::IDENTITY[1]) {
                Ok(tables) => {
                    tracing::info!(
                        version = fast_bcpack::VERSION,
                        "dstorage: BCPack decoded by fast-bcpack (CLANCY_FAST_BCPACK)"
                    );
                    Some(tables)
                }
                Err(e) => {
                    tracing::warn!(
                        "dstorage: fast-bcpack refused the built-in BCPack \
                         tables ({e}); the scalar decoder stays"
                    );
                    None
                }
            }
        })
        .as_ref()
}

/// Inflates a zlib stream into `out`, returning the bytes written. A stream
/// that ends short of `out` passes: the title's chunks fill it exactly, and
/// nothing says that is required.
fn inflate(source: &[u8], out: &mut [u8]) -> Result<usize, HRESULT> {
    let _zone = clancy_tracy::zone!("dstorage: inflate");
    stats::timed(Phase::Inflate, || inflate_into(source, out))
}

fn inflate_into(source: &[u8], out: &mut [u8]) -> Result<usize, HRESULT> {
    inflate::inflate(source, out).ok_or(INVALID_DATA)
}

/// The BCPack format's constant tables, parsed once for the process. If
/// they do not parse every BCPack request fails: one warning, then debug.
fn bcpack_tables() -> Result<&'static Tables, HRESULT> {
    static TABLES: OnceLock<Result<Tables, String>> = OnceLock::new();
    static WARNED: AtomicBool = AtomicBool::new(false);
    match TABLES.get_or_init(load_bcpack_tables) {
        Ok(tables) => Ok(tables),
        Err(why) if !WARNED.swap(true, Ordering::Relaxed) => {
            tracing::warn!("dstorage: BCPack requests fail: {why}");
            Err(E_NOTIMPL)
        }
        Err(_) => {
            tracing::trace!("dstorage: BCPack request failed: no tables");
            Err(E_NOTIMPL)
        }
    }
}

/// The tables clancy ships with.
fn load_bcpack_tables() -> Result<Tables, String> {
    Tables::builtin().map_err(|e| format!("the built-in BCPack tables: {e}"))
}

/// Reads `request.source`'s file for `source_size` bytes at `offset`.
///
/// The range is checked against the file's length first: a request past the
/// end fails with [`END_OF_FILE`] instead of allocating the size it asked for
/// (a title ask can be `u32::MAX`, 4 GiB) on the way to failing.
fn read_file_bytes(request: &Request) -> Result<Vec<u8>, HRESULT> {
    let size = request.source_size as usize;
    if size == 0 {
        return Ok(Vec::new());
    }
    // SAFETY: a file object we created; the title keeps it open.
    let state = &unsafe { &*request.source.cast::<Instance<File>>() }.state;
    let file_len = state.file.metadata().map_err(|error| from_win32(&error))?.len();
    if request
        .offset
        .checked_add(u64::from(request.source_size))
        .is_none_or(|end| end > file_len)
    {
        return Err(END_OF_FILE);
    }
    let mut bytes = kept::take(size);
    read_into(request, &mut bytes)?;
    Ok(bytes)
}

/// Each worker's byte buffers for a request's source and its inflated bytes, kept from one
/// request to the next: a new zeroed `Vec` a request cost its allocation and the system's
/// zeroing of fresh pages, seconds of a weak processor's time over minutes of driving
/// downtown. A buffer taken holds an earlier request's bytes, or zeros past them;
/// every caller writes it whole (a read fills it or fails, and of an inflate only what it wrote
/// is used). Buffers over [`kept::MOST`] are not kept, and at most [`kept::KEPT`] a thread.
mod kept {
    use std::cell::RefCell;

    pub(super) const MOST: usize = 16 << 20;
    pub(super) const KEPT: usize = 2;

    thread_local! {
        static BUFFERS: RefCell<Vec<Vec<u8>>> = const { RefCell::new(Vec::new()) };
    }

    /// A buffer of `len` bytes: the least kept one large enough, else a new one.
    pub(super) fn take(len: usize) -> Vec<u8> {
        let found = if len <= MOST {
            BUFFERS.with_borrow_mut(|kept| {
                let at = kept
                    .iter()
                    .enumerate()
                    .filter(|(_, b)| b.capacity() >= len)
                    .min_by_key(|(_, b)| b.capacity())
                    .map(|(i, _)| i)?;
                Some(kept.swap_remove(at))
            })
        } else {
            None
        };
        match found {
            Some(mut buffer) => {
                // Shorter keeps its bytes; longer is zeroed past what it had.
                buffer.resize(len, 0);
                buffer
            }
            None => vec![0; len],
        }
    }

    /// `buffer` is done with: kept for the thread's next [`take`] where there is room.
    pub(super) fn give(buffer: Vec<u8>) {
        if buffer.capacity() == 0 || buffer.capacity() > MOST {
            return;
        }
        BUFFERS.with_borrow_mut(|kept| {
            if kept.len() < KEPT {
                kept.push(buffer);
            } else if let Some(least) = kept.iter_mut().min_by_key(|b| b.capacity())
                && least.capacity() < buffer.capacity()
            {
                *least = buffer;
            }
        });
    }

    #[cfg(test)]
    mod tests {
        use super::{KEPT, MOST, give, take};

        #[test]
        fn a_buffer_is_kept_for_the_threads_next_request() {
            std::thread::spawn(|| {
                let mut a = take(4096);
                assert_eq!(a.len(), 4096);
                a.fill(7);
                let at = a.as_ptr();
                give(a);
                // Smaller: the same memory, an earlier request's bytes.
                let b = take(1000);
                assert_eq!((b.len(), b.as_ptr()), (1000, at));
                assert!(b.iter().all(|&x| x == 7));
                give(b);
                // Larger than its length now, within its capacity: zeros past what it had.
                let c = take(4096);
                assert_eq!(c.as_ptr(), at);
                assert!(c[..1000].iter().all(|&x| x == 7) && c[1000..].iter().all(|&x| x == 0));
                give(c);
                // Larger than any kept: a new one, zeroed.
                let d = take(8192);
                assert!(d.iter().all(|&x| x == 0));
                // Over the most: never kept.
                give(vec![0; MOST + 1]);
                for _ in 0..KEPT + 2 {
                    give(vec![0; 64]);
                }
                assert_eq!(super::BUFFERS.with_borrow(Vec::len), KEPT);
                // The larger kept rather than a smaller one.
                assert!(super::BUFFERS.with_borrow(|k| k.iter().any(|b| b.capacity() >= 4096)));
            })
            .join()
            .unwrap();
        }
    }
}

/// A compressed request's source: borrowed from memory, or read from the
/// file.
fn read_source(request: &Request) -> Result<Cow<'static, [u8]>, HRESULT> {
    let _zone = clancy_tracy::zone!("dstorage: read the source");
    let size = request.source_size as usize;
    if request.options & MEMORY_SOURCE != 0 {
        // SAFETY: the title's source holds `size` bytes until completion.
        let bytes = unsafe { std::slice::from_raw_parts(request.source.cast(), size) };
        return Ok(Cow::Borrowed(bytes));
    }
    Ok(Cow::Owned(read_file_bytes(request)?))
}

/// Fills `out` (the source size) from the request's file or memory.
fn read_into(request: &Request, out: &mut [u8]) -> Result<(), HRESULT> {
    let _zone = clancy_tracy::zone!("dstorage: read");
    stats::timed(Phase::Read, || read_from(request, out))
}

/// Limits concurrent archive reads independently of the workers that decode them.
struct FileReadLimit {
    available: Mutex<usize>,
    ready: Condvar,
}

impl FileReadLimit {
    fn acquire(&self) -> FileReadPermit<'_> {
        let available = self.available.lock().unwrap_or_else(|e| e.into_inner());
        let mut available = self.ready.wait_while(available, |n| *n == 0).unwrap_or_else(|e| e.into_inner());
        *available -= 1;
        FileReadPermit(self)
    }
}

struct FileReadPermit<'a>(&'a FileReadLimit);

impl Drop for FileReadPermit<'_> {
    fn drop(&mut self) {
        *self.0.available.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.0.ready.notify_one();
    }
}

fn file_read_limit() -> Option<&'static FileReadLimit> {
    static LIMIT: OnceLock<Option<FileReadLimit>> = OnceLock::new();
    LIMIT.get_or_init(|| {
        let value = std::env::var("CLANCY_DSTORAGE_FILE_READS").ok()?;
        let Ok(reads @ 1..=64) = value.trim().parse::<usize>() else {
            tracing::warn!(%value, "dstorage: CLANCY_DSTORAGE_FILE_READS must be between 1 and 64");
            return None;
        };
        tracing::info!(reads, "dstorage: concurrent archive reads limited");
        Some(FileReadLimit { available: Mutex::new(reads), ready: Condvar::new() })
    }).as_ref()
}

fn read_from(request: &Request, out: &mut [u8]) -> Result<(), HRESULT> {
    if request.options & MEMORY_SOURCE != 0 {
        // SAFETY: the title's source holds `out.len()` bytes until completion.
        out.copy_from_slice(unsafe { std::slice::from_raw_parts(request.source.cast(), out.len()) });
        return Ok(());
    }
    // SAFETY: a file object we created; `QueuedRequest` holds a reference on
    // it until the request finishes.
    let state = &unsafe { &*request.source.cast::<Instance<File>>() }.state;
    let mut attempt = 0u32;
    let mut waited = std::time::Duration::ZERO;
    loop {
        let read = {
            let _permit = file_read_limit().map(FileReadLimit::acquire);
            // A fresh handle each attempt: the file is reopened for
            // a retry, and a handle that failed is dropped, never
            // pooled for the next read.
            let reader = state.reader();
            let file = reader.as_ref().unwrap_or(&state.file);
            let mut done = 0;
            let read = loop {
                if done == out.len() {
                    break Ok(());
                }
                match file.seek_read(&mut out[done..], request.offset + done as u64) {
                    Ok(0) => break Err((END_OF_FILE, None)),
                    Ok(n) => done += n,
                    Err(error) => break Err((from_win32(&error), Some(error))),
                }
            };
            // Kept for the next read unless the handle itself
            // failed (an end-of-file is the request's, not its).
            if !matches!(read, Err((_, Some(_))))
                && let Some(reader) = reader
            {
                state.readers.lock().unwrap_or_else(|e| e.into_inner()).push(reader);
            }
            read
        };
        match read {
            Ok(()) => return Ok(()),
            Err((hr, error)) => {
                let retryable = error.as_ref().is_some_and(|e| read_retryable(e.raw_os_error()));
                let Some(delay) = retryable.then(|| retry_delay(attempt, waited)).flatten() else {
                    return Err(hr);
                };
                tracing::warn!(
                    file = state.name,
                    attempt = attempt + 1,
                    error = ?error,
                    "dstorage: reading a file failed; retrying for up to ~6 s with the file reopened"
                );
                std::thread::sleep(delay);
                waited += delay;
                attempt += 1;
            }
        }
    }
}

/// Runs `fill` on the destination's first `len` bytes; `fill` returns how
/// many it produced. GPU-visible destinations are host memory like the
/// rest (GPU address = CPU address), so the address is written in place.
/// `into` is where the destination lies, asked at the request's enqueue
/// ([`Command::Read`]). One inside a mip handle's transient buffer
/// (`clancy_gpu::mips::read_into`) is the layer's own memory: written
/// there, with nothing announced. One that is a handle, or that runs past
/// such a buffer, is no memory to write: the request fails.
fn into_destination(
    request: &Request,
    into: Option<&Destination>,
    len: usize,
    fill: impl FnOnce(&mut [u8]) -> Result<usize, HRESULT>,
) -> Result<(), HRESULT> {
    let _zone = clancy_tracy::zone!("dstorage: into the destination");
    match into {
        Some(Destination::Title) => {}
        Some(Destination::Buffer(..)) => {
            // SAFETY: the buffer holds the request's `destination_size`
            // bytes, at least `len`, and the request's hold keeps them until
            // it has run.
            let whole = request.destination_size as usize;
            let out = unsafe { std::slice::from_raw_parts_mut(request.destination.cast::<u8>(), whole) };
            let written = fill(&mut out[..len])?;
            // Every byte of the destination is written: those the request
            // does not bring are zeros. With `CLANCY_MIPS_READ_POOL=1` the
            // buffer's bytes are not zeroed when it is made
            // (`clancy_gpu::mips`, a pooled buffer holds an earlier
            // read's), and its detiling reads every byte; without the
            // pool they were zeroed already and this writes zeros over
            // zeros, in a short write's tail only.
            zero_rest(out, written);
            return Ok(());
        }
        // (None: a page destination, which `execute` fails before.)
        Some(Destination::Refused) | None => return Err(E_INVALIDARG),
    }
    // Opens the guarded blocks. `fill` writes from user mode (a file read is
    // read beside first, see `execute`), so a block guarded again meanwhile
    // faults into the guard instead of failing the write.
    clancy_gpu::kernel_write_begins(request.destination as usize, len);
    // SAFETY: the title's destination holds `destination_size` bytes, at
    // least `len`, and nothing else writes it until completion.
    let out = unsafe { std::slice::from_raw_parts_mut(request.destination.cast::<u8>(), len) };
    let done = fill(out);
    // The GPU side is told the bytes changed once they are in: `fill` reads
    // the file and decodes, and told before it a submission or a texture
    // drain that began meanwhile took the destination half written, with
    // nothing to tell it again. (After a failure too: part may be written.)
    clancy_gpu::kernel_wrote(request.destination as usize, len);
    done.map(drop)
}

/// Zeroes `out` from `written` on (nothing when the bytes written fill
/// it, or run past it).
fn zero_rest(out: &mut [u8], written: usize) {
    if let Some(rest) = out.get_mut(written..) {
        rest.fill(0);
    }
}

#[cfg(test)]
mod zero_rest_tests {
    use super::zero_rest;

    #[test]
    fn a_short_write_leaves_zeros_behind_it() {
        let mut out = [0x5A; 8];
        zero_rest(&mut out, 3);
        assert_eq!(out, [0x5A, 0x5A, 0x5A, 0, 0, 0, 0, 0]);
    }

    #[test]
    fn a_full_write_is_left_alone() {
        let mut out = [0x5A; 4];
        zero_rest(&mut out, 4);
        zero_rest(&mut out, 5);
        assert_eq!(out, [0x5A; 4]);
    }
}

/// Slots by the 2020 order, which the argument shapes at
/// the title's call sites match (0x18, 0x20, 0x30 and 0x40 are called).
/// Spare slots follow, as on the factory: a method a newer interface adds
/// logs its offset instead of jumping into whatever lies past the table.
static QUEUE_VTABLE: Methods<16> = Methods([
    missing::<0> as *const (),
    add_ref_instance::<Queue> as *const (),
    release::<Queue> as *const (),
    enqueue_request as *const (), // 0x18
    enqueue_status as *const (),  // 0x20
    missing::<5> as *const (),    // 0x28 (2020: fence signal)
    submit as *const (),          // 0x30
    missing::<7> as *const (),    // 0x38 (2020: cancel by tag)
    close as *const (),           // 0x40
    missing::<9> as *const (),    // 0x48 (2020: error event)
    missing::<10> as *const (),   // 0x50 (2020: error record)
    missing::<11> as *const (),   // 0x58 (2020: queue info)
    missing::<12> as *const (),
    missing::<13> as *const (),
    missing::<14> as *const (),
    missing::<15> as *const (),
]);

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "dstorage",
        dlls: &["xcrdapi.dll"],
        exports: vec![hle_export!(DStorageGetFactory)],
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;

    #[test]
    fn a_failed_read_retries_for_about_six_seconds_then_gives_up() {
        // Upstream 1.9.1: a read that fails is tried again for
        // ~6 s (the file reopened each time) before the request
        // fails; a damaged compressed source is reread once.
        let mut elapsed = std::time::Duration::ZERO;
        let mut attempt = 0;
        while let Some(delay) = retry_delay(attempt, elapsed) {
            assert!(delay <= std::time::Duration::from_secs(1));
            elapsed += delay;
            attempt += 1;
            assert!(attempt < 32, "the retry window never ends");
        }
        assert!(elapsed >= std::time::Duration::from_millis(5_500), "{elapsed:?}");
        assert!(elapsed <= std::time::Duration::from_secs(6), "{elapsed:?}");
        assert_eq!(retry_delay(0, std::time::Duration::from_secs(6)), None);
        // End-of-file and invalid data are not transient read
        // errors; sharing/lock and device errors are.
        assert!(!read_retryable(Some(38))); // ERROR_HANDLE_EOF
        assert!(!read_retryable(Some(13))); // ERROR_INVALID_DATA
        assert!(read_retryable(Some(32))); // ERROR_SHARING_VIOLATION
        assert!(read_retryable(Some(1117))); // ERROR_IO_DEVICE
        assert!(!read_retryable(None));
    }

    #[test]
    fn invalid_source_errors_include_a_repair_hint() {
        assert!(failure_hint(INVALID_DATA).is_some_and(|hint| {
            hint.contains("compressed source") && hint.contains("verify its game files")
        }));
        assert!(failure_hint(END_OF_FILE).is_some_and(|hint| {
            hint.contains("requested range") && hint.contains("file size")
        }));
        assert_eq!(failure_hint(E_INVALIDARG), None);
    }

    /// The queue's table has spare slots past the 2020 ones, each its own
    /// logging stub, so a newer method never jumps past the table.
    #[test]
    fn the_queue_table_has_room_after_its_last_method() {
        let table = &QUEUE_VTABLE.0;
        assert!(table.len() >= 16, "{} slots", table.len());
        let spares = &table[12..];
        assert!(spares.iter().all(|f| !f.is_null()));
        for (i, f) in spares.iter().enumerate() {
            assert!(!spares[..i].contains(f), "spare slot {} repeats", 12 + i);
        }
    }

    #[test]
    fn the_staging_gate_charges_plain_files_and_the_overlapping_decode_buffers() {
        let base = Request {
            options: 0, destination: std::ptr::null_mut(), _page_offset: 0, destination_size: 64 << 20,
            source: std::ptr::null(), offset: 0, source_size: 8 << 20, intermediate_size: 24 << 20,
            tag: 0, name: std::ptr::null(),
        };
        let size = |options| staging_bytes(&Request { options, ..base });
        assert_eq!(size(0) * 4, STAGING);
        assert_eq!(size(MEMORY_SOURCE), 0);
        assert_eq!(size(ZLIB), 8 << 20);
        assert_eq!(size(ZLIB | 2), STAGING);
        assert_eq!(size(MEMORY_SOURCE | ZLIB | 2), 24 << 20);
    }

    #[test]
    fn staging_mb_is_clamped_to_the_documented_range() {
        assert_eq!(staging_mb(Some("16")), Some(16));
        assert_eq!(staging_mb(Some("512")), Some(512));
        assert_eq!(staging_mb(Some("15")), Some(16));
        assert_eq!(staging_mb(Some("513")), Some(512));
        assert_eq!(staging_mb(Some(" 100 ")), Some(100));
    }

    #[test]
    fn a_staging_size_past_u64_clamps_like_a_valid_huge_one() {
        // u64::MAX, 2^64, and u128::MAX: past the old parse width a value
        // used to fall through to the title's size instead of clamping.
        assert_eq!(staging_mb(Some("18446744073709551615")), Some(512));
        assert_eq!(staging_mb(Some("18446744073709551616")), Some(512));
        assert_eq!(staging_mb(Some("340282366920938463463374607431768211455")), Some(512));
        assert_eq!(staging_mb(Some("abc")), None);
        assert_eq!(staging_mb(Some("-5")), None);
        assert_eq!(staging_mb(Some("")), None);
        assert_eq!(staging_mb(None), None);
    }

    /// Workers reading one file at once each read through a handle of
    /// their own, which is kept for the next read.
    #[test]
    fn concurrent_reads_of_a_file_take_handles_of_their_own() {
        let path = std::env::temp_dir().join(format!("clancy-dstorage-readers-{}", std::process::id()));
        let bytes: Vec<u8> = (0..64u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        let state = File {
            name: path.display().to_string(),
            file: std::fs::File::open(&path).unwrap(),
            readers: Mutex::new(Vec::new()),
            no_readers: AtomicBool::new(false),
            id: None,
        };
        let (mut a, mut b) = (state.reader().unwrap(), state.reader().unwrap());
        let handles = [state.file.as_raw_handle(), a.as_raw_handle(), b.as_raw_handle()];
        assert!(handles[0] != handles[1] && handles[0] != handles[2] && handles[1] != handles[2]);
        // Each its own file object (a duplicated handle would share one, and
        // its reads would still wait for each other): positions are apart.
        use std::io::Seek;
        a.seek(std::io::SeekFrom::Start(9)).unwrap();
        assert_eq!(b.stream_position().unwrap(), 0);
        state.readers.lock().unwrap().extend([a, b]);

        let file = Instance::create(Object::new("dstorage file", &FILE_VTABLE), state);
        let request = Request {
            options: 0, destination: std::ptr::null_mut(), _page_offset: 0, destination_size: 16,
            source: file.cast_const(), offset: 40, source_size: 16, intermediate_size: 0, tag: 0,
            name: std::ptr::null(),
        };
        let mut out = [0u8; 16];
        assert_eq!(read_from(&request, &mut out), Ok(()));
        assert_eq!(out[..], bytes[40..56]);
        let mut past = [0u8; 32];
        assert_eq!(read_from(&request, &mut past), Err(END_OF_FILE));
        // SAFETY: created above and not shared.
        assert_eq!(unsafe { &*file.cast::<Instance<File>>() }.state.readers.lock().unwrap().len(), 2);
        release::<File>(file.cast());
        std::fs::remove_file(&path).unwrap();
    }

    /// Only a drive known not to seek reads side by side: one that seeks,
    /// or one the host can't tell, keeps reading through its one handle.
    #[test]
    fn only_a_drive_known_not_to_seek_reads_side_by_side() {
        let path = std::env::temp_dir().join(format!("clancy-dstorage-seeks-{}", std::process::id()));
        let bytes: Vec<u8> = (0..64u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        for (seeks, side_by_side) in [(Some(false), true), (Some(true), false), (None, false)] {
            let state = File::new(std::fs::File::open(&path).unwrap(), seeks, None, path.display().to_string());
            assert_eq!(state.reader().is_some(), side_by_side, "{seeks:?}");
            let file = Instance::create(Object::new("dstorage file", &FILE_VTABLE), state);
            let request = Request {
                options: 0, destination: std::ptr::null_mut(), _page_offset: 0, destination_size: 16,
                source: file.cast_const(), offset: 8, source_size: 16, intermediate_size: 0, tag: 0,
                name: std::ptr::null(),
            };
            let mut out = [0u8; 16];
            assert_eq!(read_from(&request, &mut out), Ok(()));
            assert_eq!(out[..], bytes[8..24]);
            // A reopened handle is kept for the next read; none is opened otherwise.
            // SAFETY: created above and not shared.
            let kept = unsafe { &*file.cast::<Instance<File>>() }.state.readers.lock().unwrap().len();
            assert_eq!(kept, usize::from(side_by_side), "{seeks:?}");
            release::<File>(file.cast());
        }

        // The real query, through `open_file`: the file starts the way
        // `File::new` says for whatever this drive answers.
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut raw = std::ptr::null_mut();
        assert_eq!(open_file(std::ptr::null(), wide.as_ptr(), std::ptr::null(), &mut raw), 0);
        // SAFETY: just created and not shared.
        let state = &unsafe { &*raw.cast::<Instance<File>>() }.state;
        assert_eq!(state.no_readers.load(Ordering::Relaxed), seek_penalty(&state.file) != Some(false));
        release::<File>(raw.cast());
        std::fs::remove_file(&path).unwrap();
    }

    /// A file the host refuses to reopen (here: held without sharing)
    /// stops trying and reads through its own handle, to the end and past.
    #[test]
    fn a_file_that_cannot_be_reopened_reads_through_its_own_handle() {
        use std::os::windows::fs::OpenOptionsExt;
        let path = std::env::temp_dir().join(format!("clancy-dstorage-unshared-{}", std::process::id()));
        let bytes: Vec<u8> = (0..64u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        let state = File {
            name: path.display().to_string(),
            file: std::fs::OpenOptions::new().read(true).share_mode(0).open(&path).unwrap(),
            readers: Mutex::new(Vec::new()),
            no_readers: AtomicBool::new(false),
            id: None,
        };
        assert!(state.reader().is_none());
        assert!(state.no_readers.load(Ordering::Relaxed));

        let file = Instance::create(Object::new("dstorage file", &FILE_VTABLE), state);
        let request = |offset| Request {
            options: 0, destination: std::ptr::null_mut(), _page_offset: 0, destination_size: 16,
            source: file.cast_const(), offset, source_size: 16, intermediate_size: 0, tag: 0,
            name: std::ptr::null(),
        };
        for _ in 0..2 {
            let mut out = [0u8; 16];
            assert_eq!(read_from(&request(48), &mut out), Ok(()));
            assert_eq!(out[..], bytes[48..64]);
            assert_eq!(read_from(&request(56), &mut out), Err(END_OF_FILE));
        }
        // SAFETY: created above and not shared.
        assert!(unsafe { &*file.cast::<Instance<File>>() }.state.readers.lock().unwrap().is_empty());
        release::<File>(file.cast());
        std::fs::remove_file(&path).unwrap();
    }

    fn queue_for_test() -> *mut Instance<Queue> {
        let desc = QueueDesc { source_type: 0, capacity: 8, priority: 0, name: std::ptr::null(), unknown: 1 };
        let mut raw = std::ptr::null_mut();
        assert_eq!(create_queue(std::ptr::null(), &desc, std::ptr::null(), &mut raw), S_OK);
        raw.cast()
    }

    #[test]
    fn cancelling_a_queue_leaves_an_overlapping_running_read_protected() {
        let (a, b) = (queue_for_test(), queue_for_test());
        let mut bytes = [0u8; 96];
        let source = [1u8; 32];
        let at = bytes.as_ptr() as usize;
        let r = Request {
            options: MEMORY_SOURCE, destination: bytes.as_mut_ptr().cast(), _page_offset: 0, destination_size: 32,
            source: source.as_ptr().cast(), offset: 0, source_size: 32, intermediate_size: 0, tag: 0, name: std::ptr::null(),
        };
        enqueue_request(a, &r);
        enqueue_request(b, &r);
        enqueue_request(b, &Request { destination: bytes[64..].as_mut_ptr().cast(), ..r });
        assert!(destination_in_flight(at + 64, 32));

        let scheduler = scheduler().unwrap();
        let job = {
            let mut lanes = scheduler.lock();
            // SAFETY: the test holds its newly created queue until `release`.
            let id = unsafe { (*a).state.id };
            lanes.submit(id);
            assert!(lanes.destinations.meets(at, 32));
            let job = lanes.start().expect("the submitted read");
            assert_eq!(job.lane, id);
            job
        };
        close(b);
        assert!(!destination_in_flight(at + 64, 32));
        assert!(destination_in_flight(at + 31, 1));
        scheduler.lock().finish(&job, Err(E_INVALIDARG));
        assert!(!destination_in_flight(at, 32));
        release(a);
        release(b);
    }

    #[test]
    fn dstorage_workers_are_capped_by_installed_memory() {
        assert_eq!(dstorage_workers_for(Some(15), 16), 4);
        assert_eq!(dstorage_workers_for(Some(16), 16), 4);
        assert_eq!(dstorage_workers_for(Some(17), 16), 6);
        assert_eq!(dstorage_workers_for(Some(23), 16), 6);
        assert_eq!(dstorage_workers_for(Some(24), 16), 6);
        assert_eq!(dstorage_workers_for(Some(25), 16), 12);
        assert_eq!(dstorage_workers_for(Some(31), 24), 12);
        assert_eq!(dstorage_workers_for(Some(32), 16), 12);
        assert_eq!(dstorage_workers_for(Some(33), 32), 16);
        assert_eq!(dstorage_workers_for(Some(63), 32), 16);
        assert_eq!(dstorage_workers_for(Some(64), 32), 16);
        assert_eq!(dstorage_workers_for(Some(65), 32), 24);
        assert_eq!(dstorage_workers_for(Some(128), 32), 24);
        // V3.6 (Neon P0): <=12 threads cap at 6 whatever the RAM tier
        // (the Ryzen 5 5600 + 32 GiB case: 12 was oversubscribed,
        // V3.5's 4 below-normal starved streaming while driving).
        assert_eq!(dstorage_workers_for(None, 12), 6);
        assert_eq!(dstorage_workers_for(Some(31), 12), 6);
        assert_eq!(dstorage_workers_for(Some(32), 12), 6);
        assert_eq!(dstorage_workers_for(Some(31), 16), 12);
        assert_eq!(dstorage_workers_for(Some(32), 4), 4);
        assert_eq!(dstorage_workers_for(Some(16), 0), 1);
    }

    #[test]
    fn scheduler_is_none_when_no_worker_started() {
        // Pure construction: the started count is a field, so no spawn
        // failure needs staging; `available` is the decision `scheduler` makes.
        let with_workers = |started| {
            Box::leak(Box::new(Scheduler {
                lanes: Mutex::new(test_lanes(32 << 20)),
                work: Condvar::new(),
                finished: Condvar::new(),
                workers_started: AtomicUsize::new(started),
                landing: Mutex::new(LandingQueue::default()),
                landing_work: Condvar::new(),
                landing_started: AtomicUsize::new(0),
            }))
        };
        let none: &'static Scheduler = with_workers(0);
        assert!(available(none).is_none());
        let some: &'static Scheduler = with_workers(1);
        assert!(std::ptr::eq(
            available(some).expect("a worker started"),
            some
        ));
    }

    fn test_lanes(staging: u64) -> Lanes {
        Lanes {
            lanes: HashMap::new(),
            destinations: Default::default(),
            next_id: 0,
            next_seq: 0,
            staged: 0,
            staging,
            starved: false,
            blocked: None,
            clock: [0; PRIORITY_CLASSES],
            now: 0,
            lane_now: [0; PRIORITY_CLASSES],
        }
    }

    fn test_req(source_size: u32, options: u64) -> Request {
        Request {
            options,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: source_size,
            source: std::ptr::null(),
            offset: 0,
            source_size,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        }
    }

    #[test]
    fn submit_keeps_command_capacity_and_global_read_order_across_batches() {
        let mut lanes = test_lanes(32 << 20);
        lanes.lanes.insert(1, Lane::new(0, 8));
        lanes.lanes.insert(2, Lane::new(0, 8));
        let mut capacity = None;
        let mut address = None;
        for (batch, id) in [1, 2, 1].into_iter().enumerate() {
            let lane = lanes.lanes.get_mut(&id).unwrap();
            for item in 0..4 {
                let mut request = test_req(16, 0);
                request.tag = (batch * 4 + item) as u64;
                lane.unsubmitted.push(Command::Read(QueuedRequest::new(request), None));
            }
            if id == 1 {
                let held = *capacity.get_or_insert(lane.unsubmitted.capacity());
                let at = *address.get_or_insert(lane.unsubmitted.as_ptr());
                assert_eq!(lane.unsubmitted.capacity(), held);
                assert_eq!(lane.unsubmitted.as_ptr(), at);
            }
            lanes.submit(id);
            let lane = &lanes.lanes[&id];
            assert!(lane.unsubmitted.is_empty());
            if id == 1 {
                assert_eq!(lane.unsubmitted.capacity(), capacity.unwrap());
                assert_eq!(lane.unsubmitted.as_ptr(), address.unwrap());
            }
        }
        assert_eq!(lanes.next_seq, 12);
        let mut reads: Vec<_> = lanes.lanes.values().flat_map(|lane| {
            lane.reads.iter().map(|(seq, request, _, _)| (*seq, request.tag))
        }).collect();
        reads.sort_unstable();
        assert_eq!(reads, (0..12).map(|n| (n, n)).collect::<Vec<_>>());
        lanes.submit(1);
        assert_eq!(lanes.next_seq, 12);
        assert_eq!(lanes.lanes[&1].unsubmitted.capacity(), capacity.unwrap());
    }

    fn status_array_for_test(count: u32) -> Array {
        let mut raw = std::ptr::null_mut();
        assert_eq!(create_status_array(std::ptr::null(), count, std::ptr::null(), std::ptr::null(), &mut raw), S_OK);
        raw.cast()
    }

    fn test_status(array: Array, index: u32) -> Command {
        add_ref_instance(array);
        unsafe { &*array }.state.entries[index as usize].store(E_PENDING, Ordering::Release);
        Command::Status(Status { array, index, submitted: Stamp::now() })
    }

    #[test]
    fn repeated_submit_preserves_status_boundaries_and_releases_status_ownership() {
        let array = status_array_for_test(2);
        let mut lanes = test_lanes(32 << 20);
        lanes.lanes.insert(1, Lane::new(0, 8));
        for _ in 0..3 {
            let lane = lanes.lanes.get_mut(&1).unwrap();
            lane.unsubmitted.push(Command::Read(QueuedRequest::new(test_req(16, 0)), None));
            lane.unsubmitted.push(test_status(array, 0));
            lane.unsubmitted.push(Command::Read(QueuedRequest::new(test_req(16, 0)), None));
            lane.unsubmitted.push(test_status(array, 1));
            lanes.submit(1);
            assert_eq!(unsafe { &*array }.refs.load(Ordering::Acquire), 3);
            let first = lanes.start().unwrap();
            let second = lanes.start().unwrap();
            lanes.finish(&second, Err(E_INVALIDARG));
            assert_eq!(status_result(array, 0), E_PENDING);
            assert_eq!(status_result(array, 1), E_PENDING);
            lanes.finish(&first, Ok(()));
            assert_eq!(status_result(array, 0), S_OK);
            assert_eq!(status_result(array, 1), E_INVALIDARG);
            assert_eq!(unsafe { &*array }.refs.load(Ordering::Acquire), 1);
            assert!(lanes.lanes[&1].statuses.is_empty());
            assert!(lanes.lanes[&1].running.is_empty());
        }
        release(array);
    }

    #[test]
    fn closing_unsubmitted_status_releases_ownership_without_completing_it() {
        let queue = queue_for_test();
        let array = status_array_for_test(1);
        enqueue_status(queue, array, 0);
        assert_eq!(unsafe { &*array }.refs.load(Ordering::Acquire), 2);
        close(queue);
        assert_eq!(status_result(array, 0), E_PENDING);
        assert_eq!(unsafe { &*array }.refs.load(Ordering::Acquire), 1);
        release(queue);
        release(array);
    }

    include!("dstorage/submit_bench.rs");

    fn push_read(lanes: &mut Lanes, id: u64, source_size: u32) {
        lanes
            .lanes
            .get_mut(&id)
            .unwrap()
            .unsubmitted
            .push(Command::Read(QueuedRequest::new(test_req(source_size, 0)), None));
        lanes.submit(id);
    }

    #[test]
    fn landing_pick_tiers_escalation_and_weight() {
        // Tier 0 first; low tiers oldest-first between themselves.
        assert_eq!(super::landing_pick([Some(0), Some(10), Some(20)], 0), Some(0));
        assert_eq!(super::landing_pick([None, Some(10), Some(20)], 0), Some(2));
        assert_eq!(super::landing_pick([None, Some(20), Some(20)], 0), Some(1));
        assert_eq!(super::landing_pick([None, None, None], 0), None);
        // Aged low front escalates; every eighth pop serves low.
        assert_eq!(super::landing_pick([Some(0), Some(250), None], 0), Some(1));
        assert_eq!(super::landing_pick([Some(0), Some(249), None], 6), Some(0));
        assert_eq!(super::landing_pick([Some(0), Some(10), None], 7), Some(1));
    }

    #[test]
    fn ds_age_boost_tiered_normalizes_age() {
        // Tier 0 at 60/50 (1.2) beats geometry at 210/200 (1.05),
        // loses to geometry at 300/200 (1.5); ties by sequence.
        assert_eq!(
            super::age_boost_pick_tiered(&[(60, 50, 7), (210, 200, 3)], 200),
            Some(7)
        );
        assert_eq!(
            super::age_boost_pick_tiered(&[(60, 50, 7), (300, 200, 3)], 200),
            Some(3)
        );
        assert_eq!(
            super::age_boost_pick_tiered(&[(100, 50, 7), (400, 200, 3)], 200),
            Some(3)
        );
        // Under threshold, and base 0 disabling everything.
        assert_eq!(super::age_boost_pick_tiered(&[(49, 50, 7)], 200), None);
        assert_eq!(super::age_boost_pick_tiered(&[(5000, 50, 7)], 0), None);
    }

    #[test]
    fn ds_age_boost_picks_oldest_past_ceiling() {
        assert_eq!(super::age_boost_pick(&[(10, 1), (500, 2), (900, 3)], 0), None);
        assert_eq!(super::age_boost_pick(&[(10, 1), (500, 2)], 1000), None);
        assert_eq!(super::age_boost_pick(&[(10, 1), (500, 2), (900, 3)], 250), Some(3));
        // Tie on age: the earlier submission wins.
        assert_eq!(super::age_boost_pick(&[(900, 5), (900, 2)], 250), Some(2));
    }

    #[test]
    fn dstorage_priority_is_normal_unless_below_asked() {
        // V3.6 (Neon P0): normal is the default; below is the opt-out.
        assert!(super::dstorage_priority_normal(None));
        assert!(super::dstorage_priority_normal(Some("normal")));
        assert!(super::dstorage_priority_normal(Some(" Normal ")));
        assert!(!super::dstorage_priority_normal(Some("below")));
        assert!(!super::dstorage_priority_normal(Some(" Below-Normal ")));
        assert!(!super::dstorage_priority_normal(Some("off")));
        assert!(!super::dstorage_priority_normal(Some("0")));
    }

    #[test]
    fn ds_age_boost_defaults_to_200ms() {
        assert_eq!(super::DS_AGE_BOOST_DEFAULT_MS, 200);
    }

    #[test]
    fn landing_pool_takes_only_mip_destinations_when_started() {
        assert!(super::needs_landing(true, 2, 0));
        assert!(!super::needs_landing(false, 2, 0));
        // No landing worker started: inline fallback, never a queue
        // nobody drains (status would never complete).
        assert!(!super::needs_landing(true, 0, 0));
        // Bounded queue: saturation falls back inline (backpressure).
        assert!(!super::needs_landing(true, 2, super::LANDING_QUEUE_CAP));
        assert_eq!(super::landed_workers(None), 2);
        assert_eq!(super::landed_workers(Some("0")), 0);
        assert_eq!(super::landed_workers(Some("9")), 4);
        assert_eq!(super::landed_workers(Some("x")), 2);
        // Full queue with a worker is its own counted fallback; the
        // kill-switch (no worker) and non-buffer are plain inline.
        use super::Landing;
        assert_eq!(super::landing_decision(true, 2, 0, 0, 0, false), Landing::Pool);
        assert_eq!(super::landing_decision(true, 2, super::LANDING_QUEUE_CAP, 0, 0, false), Landing::InlineFull);
        assert_eq!(super::landing_decision(true, 0, super::LANDING_QUEUE_CAP, 0, 0, false), Landing::Inline);
        assert_eq!(super::landing_decision(false, 2, super::LANDING_QUEUE_CAP, 0, 0, false), Landing::Inline);
        // Byte cap only under landing priority; a lone job enters.
        assert_eq!(super::landing_decision(true, 2, 1, 96 << 20, 1, true), Landing::InlineFull);
        assert_eq!(super::landing_decision(true, 2, 1, 96 << 20, 1, false), Landing::Pool);
        assert_eq!(super::landing_decision(true, 2, 0, 0, 512 << 20, true), Landing::Pool);
    }

    #[test]
    fn queue_priority_preserves_all_four_console_classes() {
        let classes = [-1, 0, 1, 2].map(|priority| Lane::new(priority, 8).class);
        assert_eq!(classes, [0, 1, 2, 3]);
        assert_eq!(Lane::new(i8::MIN, 8).class, 0);
        assert_eq!(Lane::new(i8::MAX, 8).class, 3);
    }

    #[test]
    fn realtime_lane_has_its_own_virtual_clock_after_high_starts() {
        let mut lanes = test_lanes(32 << 20);
        lanes.lanes.insert(1, Lane::new(1, 8));
        lanes.lanes.insert(2, Lane::new(1, 8));
        lanes.lanes.insert(3, Lane::new(2, 8));
        push_read(&mut lanes, 1, 1 << 20);
        push_read(&mut lanes, 2, 1 << 20);
        push_read(&mut lanes, 3, 1 << 20);

        // The first high-priority request ties at virtual time zero and starts
        // before real-time. Once high advances its class clock, real-time must
        // win before another high lane; the old three-class clamp merged them.
        let high = lanes.start().expect("high-priority request starts");
        assert_eq!(high.lane, 1);
        lanes.finish(&high, Ok(()));

        let realtime = lanes.start().expect("real-time request starts next");
        assert_eq!(realtime.lane, 3);
        lanes.finish(&realtime, Ok(()));
    }

    #[test]
    fn start_bypasses_head_of_line_blocking_across_lanes_and_allows_first_large_request() {
        let mut lanes = test_lanes(16 << 20);
        lanes.lanes.insert(1, Lane::new(1, 8));
        lanes.lanes.insert(2, Lane::new(0, 8));

        // First large request (> staging) is still allowed when staged == 0.
        push_read(&mut lanes, 1, 20 << 20);
        let mut large = lanes.start().expect("first large request allowed");
        assert_eq!(large.lane, 1);
        assert_eq!(lanes.staged, 20 << 20);
        lanes.release_staging(&mut large);
        assert_eq!(lanes.staged, 0);
        assert_eq!(large.staging, 0);
        lanes.finish(&large, Ok(()));
        assert_eq!(lanes.staged, 0);

        // Hold 10 MiB in flight; high-priority lane 1 wants 12 MiB (doesn't fit),
        // normal-priority lane 2 wants 4 MiB (fits) -> lane 2 starts instead of HoL blocking.
        push_read(&mut lanes, 2, 10 << 20);
        let hold = lanes.start().expect("10 MiB request fits");
        assert_eq!(lanes.staged, 10 << 20);

        push_read(&mut lanes, 1, 12 << 20);
        push_read(&mut lanes, 2, 4 << 20);

        let small = lanes.start().expect("smaller lane 2 request bypasses HoL");
        assert_eq!(small.lane, 2);
        assert_eq!(lanes.staged, 14 << 20);
        assert!(!lanes.starved);

        // Now only lane 1's 12 MiB remains and doesn't fit -> starved.
        assert!(lanes.start().is_none());
        assert!(lanes.starved);

        lanes.finish(&hold, Ok(()));
        lanes.finish(&small, Ok(()));
        assert_eq!(lanes.staged, 0);
        let now_fits = lanes.start().expect("lane 1 fits once staging freed");
        assert_eq!(now_fits.lane, 1);
        lanes.finish(&now_fits, Ok(()));
    }

    #[test]
    fn start_prevents_hol_starvation_under_sustained_small_requests() {
        // 1. Sustained stream of small requests while a holding job keeps staging > 0.
        let mut lanes = test_lanes(16 << 20);
        lanes.lanes.insert(1, Lane::new(1, 32));
        lanes.lanes.insert(2, Lane::new(0, 64));

        push_read(&mut lanes, 2, 10 << 20);
        let hold = lanes.start().expect("10 MiB hold starts");
        assert_eq!(lanes.staged, 10 << 20);

        push_read(&mut lanes, 1, 12 << 20);
        for _ in 0..8 {
            push_read(&mut lanes, 2, 2 << 20);
        }

        let mut bypasses = 0usize;
        for _ in 0..(MAX_HOL_BYPASS + 4) {
            if let Some(job) = lanes.start() {
                assert_eq!(job.lane, 2, "only small fitting requests may bypass hold");
                bypasses += 1;
                lanes.finish(&job, Ok(()));
                push_read(&mut lanes, 2, 2 << 20);
            } else {
                assert!(lanes.starved);
                break;
            }
        }
        assert_eq!(bypasses, MAX_HOL_BYPASS);

        lanes.finish(&hold, Ok(()));
        assert_eq!(lanes.staged, 0);
        let large = lanes
            .start()
            .expect("blocked large winner starts immediately after drain");
        assert_eq!(large.lane, 1);
        assert_eq!(large.staging, 12 << 20);
        lanes.finish(&large, Ok(()));

        // 2. Partial drain where hold finishes while a 6 MiB bypass stays in flight:
        //    subsequent 6 MiB requests cannot keep staged >= 6 MiB forever.
        let mut lanes = test_lanes(16 << 20);
        lanes.lanes.insert(1, Lane::new(1, 32));
        lanes.lanes.insert(2, Lane::new(0, 64));

        push_read(&mut lanes, 2, 8 << 20);
        let hold = lanes.start().expect("8 MiB hold starts");
        push_read(&mut lanes, 1, 12 << 20);
        push_read(&mut lanes, 2, 6 << 20);
        push_read(&mut lanes, 2, 6 << 20);

        let mut in_flight = lanes.start().expect("first 6 MiB bypasses hold");
        assert_eq!(in_flight.lane, 2);
        lanes.finish(&hold, Ok(()));
        assert_eq!(lanes.staged, 6 << 20);

        let mut total_bypasses = 1usize;
        for _ in 0..MAX_HOL_BYPASS {
            push_read(&mut lanes, 2, 6 << 20);
            if let Some(next) = lanes.start() {
                assert_eq!(next.lane, 2);
                total_bypasses += 1;
                lanes.finish(&in_flight, Ok(()));
                in_flight = next;
            } else {
                assert!(lanes.starved);
                break;
            }
        }
        assert_eq!(total_bypasses, MAX_HOL_BYPASS);
        assert!(lanes.start().is_none());
        assert!(lanes.starved);

        lanes.finish(&in_flight, Ok(()));
        assert_eq!(lanes.staged, 0);
        let large = lanes
            .start()
            .expect("12 MiB winner starts once remaining bypass drains");
        assert_eq!(large.lane, 1);
        lanes.finish(&large, Ok(()));

        // 3. Oversized winner (> staging) still starts at staged == 0 even with small stream.
        let mut lanes = test_lanes(16 << 20);
        lanes.lanes.insert(1, Lane::new(1, 32));
        lanes.lanes.insert(2, Lane::new(0, 64));

        push_read(&mut lanes, 2, 10 << 20);
        let hold = lanes.start().expect("10 MiB hold starts");
        push_read(&mut lanes, 1, 20 << 20);
        for _ in 0..8 {
            push_read(&mut lanes, 2, 2 << 20);
        }

        for _ in 0..MAX_HOL_BYPASS {
            let job = lanes.start().expect("bypass within budget");
            assert_eq!(job.lane, 2);
            lanes.finish(&job, Ok(()));
            push_read(&mut lanes, 2, 2 << 20);
        }
        assert!(lanes.start().is_none());
        assert!(lanes.starved);

        lanes.finish(&hold, Ok(()));
        assert_eq!(lanes.staged, 0);
        let oversized = lanes
            .start()
            .expect("oversized request starts when staged == 0");
        assert_eq!(oversized.lane, 1);
        assert_eq!(lanes.staged, 20 << 20);
        lanes.finish(&oversized, Ok(()));

        let resumed = lanes
            .start()
            .expect("small stream resumes once oversized finishes");
        assert_eq!(resumed.lane, 2);
        lanes.finish(&resumed, Ok(()));
    }

    fn mip_handle_with_buffer(len: u64) -> (u64, *mut u8) {
        let handle = clancy_gpu::mips::hand_out(&clancy_gpu::mips::Range {
            kind: clancy_gpu::mips::Kind::Whole,
            texinfo: 0x1000,
            class: 0,
            desc: [0; 14],
            first: 0,
            size: len,
            cpu_read: true,
            shifted: false,
            content: None,
        });
        let ptr = clancy_gpu::mips::read_into(handle, 0, len);
        clancy_gpu::mips::issued(handle);
        assert!(clancy_gpu::mips::reads_pending(handle));
        assert!(matches!(
            clancy_gpu::mips::destination(ptr as usize, len as usize),
            Destination::Buffer(..)
        ));
        (handle, ptr)
    }

    #[test]
    fn close_lane_releases_unsubmitted_mip_destinations() {
        let q = queue_for_test();
        let (handle, ptr) = mip_handle_with_buffer(64);
        let req = Request {
            options: MEMORY_SOURCE,
            destination: ptr.cast(),
            _page_offset: 0,
            destination_size: 64,
            source: std::ptr::null(),
            offset: 0,
            source_size: 64,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        enqueue_request(q, &req);
        close(q);

        assert!(
            !clancy_gpu::mips::reads_pending(handle),
            "closing a queue with an unsubmitted mip read must land it failed"
        );
        assert!(
            matches!(clancy_gpu::mips::destination(ptr as usize, 64), Destination::Title),
            "transient mip buffer must be removed after unsubmitted read is dropped"
        );
        clancy_gpu::mips::release(handle);
        release(q);
    }

    #[test]
    fn close_lane_releases_submitted_unstarted_mip_destinations() {
        let q = queue_for_test();
        let (handle, ptr) = mip_handle_with_buffer(64);
        let scheduler = scheduler().unwrap();

        // Reserve 1 byte of staging while submitting a read whose staging size
        // equals `lanes.staging`, so workers cannot start it before `close(q)`
        // drains `lane.reads` (without blocking other tests' 0-staging reads).
        let source_size = {
            let mut lanes = scheduler.lock();
            lanes.staged += 1;
            u32::try_from(lanes.staging.max(1)).unwrap_or(u32::MAX)
        };

        let req = Request {
            options: 0,
            destination: ptr.cast(),
            _page_offset: 0,
            destination_size: 64,
            source: std::ptr::null(),
            offset: 0,
            source_size,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        enqueue_request(q, &req);
        {
            let mut lanes = scheduler.lock();
            // SAFETY: test holds `q` until `release(q)`.
            let q_id = unsafe { (*q).state.id };
            lanes.submit(q_id);
            assert_eq!(lanes.lanes[&q_id].reads.len(), 1);
        }

        close(q);
        {
            let mut lanes = scheduler.lock();
            lanes.staged -= 1;
            scheduler.work.notify_all();
        }

        assert!(
            !clancy_gpu::mips::reads_pending(handle),
            "closing a queue with a submitted unstarted mip read must land it failed"
        );
        assert!(
            matches!(clancy_gpu::mips::destination(ptr as usize, 64), Destination::Title),
            "transient mip buffer must be removed after queued read is dropped"
        );
        clancy_gpu::mips::release(handle);
        release(q);
    }

    #[test]
    fn enqueue_on_closed_queue_releases_mip_destination() {
        let q = queue_for_test();
        close(q);

        let (handle, ptr) = mip_handle_with_buffer(64);
        let req = Request {
            options: MEMORY_SOURCE,
            destination: ptr.cast(),
            _page_offset: 0,
            destination_size: 64,
            source: std::ptr::null(),
            offset: 0,
            source_size: 64,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        enqueue_request(q, &req);

        assert!(
            !clancy_gpu::mips::reads_pending(handle),
            "enqueueing onto an already-closed queue must land the mip destination failed"
        );
        assert!(
            matches!(clancy_gpu::mips::destination(ptr as usize, 64), Destination::Title),
            "transient mip buffer must be removed when enqueue drops a read on a closed queue"
        );
        clancy_gpu::mips::release(handle);
        release(q);
    }

    fn open_file_for_test(path: &std::path::Path) -> *mut Instance<File> {
        use std::os::windows::ffi::OsStrExt;
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let mut raw = std::ptr::null_mut();
        assert_eq!(open_file(std::ptr::null(), wide.as_ptr(), std::ptr::null(), &mut raw), S_OK);
        raw.cast()
    }

    #[test]
    fn file_read_completes_after_title_releases_file_handle() {
        let path = std::env::temp_dir().join(format!("clancy-dstorage-file-addref-{}", std::process::id()));
        let expected: Vec<u8> = (0..64u8).map(|b| b.wrapping_mul(3).wrapping_add(7)).collect();
        std::fs::write(&path, &expected).unwrap();

        let file = open_file_for_test(&path);
        // SAFETY: newly created file with refcount 1.
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 1);

        let q = queue_for_test();
        let array = status_array_for_test(1);
        let mut out = [0u8; 32];
        let req = Request {
            options: 0,
            destination: out.as_mut_ptr().cast(),
            _page_offset: 0,
            destination_size: out.len() as u32,
            source: file.cast(),
            offset: 16,
            source_size: out.len() as u32,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        enqueue_request(q, &req);
        // SAFETY: queue now holds a second reference on `file`.
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 2);

        // Title drops its own reference immediately after enqueueing, before Submit.
        assert_eq!(release::<File>(file), 1);

        enqueue_status(q, array, 0);
        submit(q);

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !is_complete(array, 0) {
            assert!(std::time::Instant::now() < deadline, "file read did not complete in time");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }

        assert_eq!(status_result(array, 0), S_OK);
        assert_eq!(&out[..], &expected[16..48]);
        // `open_file` opens without `FILE_SHARE_DELETE`; immediate removal proves
        // the worker released the last `IDStorageFile` reference and closed its
        // OS handles before publishing status completion.
        std::fs::remove_file(&path).unwrap();

        release(array);
        release(q);
    }

    #[test]
    fn closing_queue_and_closed_enqueue_release_file_reference() {
        let path = std::env::temp_dir().join(format!("clancy-dstorage-file-close-{}", std::process::id()));
        std::fs::write(&path, [0x5Au8; 64]).unwrap();
        let file = open_file_for_test(&path);

        let make_req = |options: u64, source_size: u32| Request {
            options,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: source_size,
            source: file.cast(),
            offset: 0,
            source_size,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };

        // 1. Unsubmitted file read dropped by `close(q)` releases its reference.
        let q1 = queue_for_test();
        enqueue_request(q1, &make_req(0, 16));
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 2);
        close(q1);
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 1);
        release(q1);

        // 2. Submitted-but-unstarted file read dropped by `close(q)` releases its reference.
        let q2 = queue_for_test();
        let scheduler = scheduler().unwrap();
        let source_size = {
            let mut lanes = scheduler.lock();
            lanes.staged += 1;
            u32::try_from(lanes.staging.max(1)).unwrap_or(u32::MAX)
        };
        enqueue_request(q2, &make_req(0, source_size));
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 2);
        {
            let mut lanes = scheduler.lock();
            // SAFETY: test holds `q2` until `release(q2)`.
            let q_id = unsafe { (*q2).state.id };
            lanes.submit(q_id);
            assert_eq!(lanes.lanes[&q_id].reads.len(), 1);
        }
        close(q2);
        {
            let mut lanes = scheduler.lock();
            lanes.staged -= 1;
            scheduler.work.notify_all();
        }
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 1);
        release(q2);

        // 3. Enqueueing onto an already-closed queue releases its reference immediately.
        let q3 = queue_for_test();
        close(q3);
        enqueue_request(q3, &make_req(0, 16));
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 1);

        // 4. Memory-source and unsupported-option requests do not touch `file`'s refcount.
        let q4 = queue_for_test();
        enqueue_request(q4, &make_req(MEMORY_SOURCE, 16));
        enqueue_request(q4, &make_req(PAGE_DESTINATION, 16));
        enqueue_request(q4, &make_req(1 << 23, 16));
        assert_eq!(unsafe { &*file }.refs.load(Ordering::Acquire), 1);
        close(q4);
        release(q3);
        release(q4);

        assert_eq!(release::<File>(file), 0);
        std::fs::remove_file(&path).unwrap();
    }

    /// A file read whose range runs past the file's end fails with
    /// `END_OF_FILE` before the request's size is allocated.
    #[test]
    fn a_past_eof_file_read_fails_without_allocating_source_size() {
        let path = std::env::temp_dir().join(format!("clancy-dstorage-eof-{}.bin", std::process::id()));
        std::fs::write(&path, b"hello").unwrap();
        let state = File::new(std::fs::File::open(&path).unwrap(), None, None, path.display().to_string());
        let file = Instance::create(Object::new("dstorage file", &FILE_VTABLE), state);
        let request = Request {
            options: 0,
            destination: std::ptr::null_mut(),
            _page_offset: 0,
            destination_size: u32::MAX,
            source: file.cast_const(),
            offset: 2,
            source_size: u32::MAX,
            intermediate_size: 0,
            tag: 0,
            name: std::ptr::null(),
        };
        assert_eq!(read_file_bytes(&request), Err(END_OF_FILE));
        assert_eq!(read_source(&request).unwrap_err(), END_OF_FILE);
        // A range that fits is still read, and its bytes still come back.
        let in_range = Request { offset: 1, source_size: 4, ..request };
        assert_eq!(read_file_bytes(&in_range).unwrap(), b"ello");
        release::<File>(file.cast());
        std::fs::remove_file(&path).unwrap();
    }

    #[test]
    fn ds_yield_every_quantum_of_jobs_only_when_asked() {
        assert!(!ds_yield_due(false, DS_YIELD_JOBS));
        assert!(!ds_yield_due(true, 0));
        assert!(!ds_yield_due(true, DS_YIELD_JOBS - 1));
        assert!(ds_yield_due(true, DS_YIELD_JOBS));
        assert!(ds_yield_due(true, 2 * DS_YIELD_JOBS));
    }
}
