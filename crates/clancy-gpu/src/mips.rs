//! Streamed mip levels held on the card only, under handles.
//!
//! The title's mip streaming kept the address of a range of its memory in a
//! texture's memory field (+0x18) and in a job entry, read the levels' bytes
//! into that range and made its views at the address. Its functions that did
//! so are replaced whole (`apps/clancy` `mips.rs`) and ask this module for a
//! handle where they asked the pager for a range: the levels' bytes pass
//! through a buffer of this module's for the time of their read, are detiled
//! into upload memory and copied into a host texture, and the title's views
//! of the texture are host views of the handle's texture.
//!
//! A mip handle is one range of the title's: a level set the title loads whole
//! into a range of its own ([`Kind::Whole`]: one handle per load), or a
//! texture's in-place memory from its first in-place residency to its
//! release ([`Kind::InPlace`]: the handle stays while the level set changes
//! under it, [`set_levels`]). A piece of a range is named by its offset from
//! the value the title's memory field held for the range; nothing is added
//! to a handle.
//!
//! Every function here may be called on any thread and takes no lock of the
//! title's; none calls into the title. The title's mip functions call them
//! on the stream tick's thread under `g_tex_mip_lock`, the view writers on
//! whatever thread makes or views a texture.
//!
//! **Handles.** Bit 62 ([`HANDLE`]), a generation of 16 bits and an index of
//! 24 bits (bits 24-39 and 0-23); the bits between are 0, as a view's
//! record carries the 40 below them where a placed view has its address
//! (`crate::descriptor` `MIP`). An index goes back to the end of a queue at
//! its handle's release and its generation moves on (never to 0), so a
//! handle used after its release names no record (counted), and generation
//! 0 names none ever: a value of another shape is recorded so.
//!
//! **Changes.** A handle's level set changes only through a change: the
//! hand-out's (the levels from `first`), or one [`set_levels`] opens. Each
//! has a host texture of its own (`crate::texevents::Hosted`, made by the
//! first that needs it) of the levels from its first on, and the new levels
//! (those the handle did not hold before it: all of a hand-out's). A read
//! of the change ([`read_into`]) gets a buffer of the read's size; when all
//! its bytes have landed, the levels of the change whose bytes lie whole in
//! it (by the class layout's offsets, slice after slice) are detiled into
//! upload memory and their uploads into the change's texture queued, on the
//! thread that landed the last bytes. A change is complete when it was
//! [`issued`] and all its buffers are detiled, and the changes of a handle
//! complete in the order they were opened (the first waits for none; a
//! later one for the one before): at completion the levels it keeps are
//! copied on the card from the texture the handle shows (the one before
//! it), its texture becomes the handle's (the registry's entry at the
//! handle, `crate::texevents::handle_shows`), and the slots showing the
//! handle are made again at the next drain, after its copies.
//!
//! A texture per change, where the console mapped pages into one range: a
//! host texture whose levels come and go in place would be a reserved
//! (tiled) one, which Direct3D 12 guarantees at this layer's floor only for
//! a single 2D texture (an array or cube with a full chain needs tier 4, a
//! volume tier 3; vkd3d-proton refuses the same). One path serves every
//! kind. The bytes are detiled on the CPU: detiling on the card would save
//! the CPU's second pass over them, not the buffer.
//!
//! **Completion.** A buffer's bytes land in pieces (a read is cut into
//! requests that finish on several workers in any order): each request
//! that names memory in a buffer says so when it ends ([`landed`], with the
//! bytes of its destination), and the buffer is complete when every byte of
//! it has landed. A byte two requests bring (requests that overlap, or one
//! said twice) counts once, and is said: the sizes said adding up to the
//! buffer's is no completion, as bytes no request has written yet would be
//! detiled. The storage queue writes a request's status entry after that
//! call, so a change is complete, and its copies queued, before the title's
//! poll can see its reads done.
//!
//! **Order.** The uploads, card copies and exchanges are one list in the
//! order they were queued (`Host::texture_send`, ahead of the submission's
//! lists): a change's uploads come before its completion, which comes after
//! the completion of the change before it, so a card copy follows its
//! source's uploads. Until the drain that sends a new texture's copies, a
//! making of a slot showing the handle finds the texture before it
//! (`crate::texevents::handle_shows`), whose copies are ahead of every list
//! sent since; a slot made again is held on its old texture until the
//! new one's copies run before every list that can read it
//! (`crate::texevents::hold`).
//!
//! **Locks.** One lock over the handles and their buffers, taken before the
//! registry's and the upload queue's, never under either. The detiling runs
//! with no lock; what it made is queued under the handles' lock, with the
//! completion that may follow.
//!
//! **Release.** The record goes, and the entry with it
//! (`crate::texevents::handle_released`): the slots showing its texture keep
//! it until their lists have finished (`crate::texevents::linger`), and the
//! texture is retired when no list, slot or queued copy holds it
//! (`crate::host::retire`). Buffers of a released handle are kept until
//! their bytes have landed, and dropped then.
//!
//! A buffer's memory is not dropped with the buffer: what holds it is the
//! buffer (until every byte has landed) and each storage request that names
//! memory in it, from the request's enqueue, where its destination is asked
//! ([`destination`], a [`Hold`]), to its end ([`landed`], or the request
//! dropped unrun). It is freed with the last of them, so a request still to
//! start or still writing never writes memory that is gone, whatever the
//! bytes said landed; and while a request holds it no other buffer is made
//! at its address, so a request's end names its own buffer.
//!
//! **Kept textures.** A mip handle's texture is named by its content
//! ([`Name`]): the hash of its mip file's path (the file record's +36), the
//! texinfo's index in that file, and the first title level it holds; what
//! names the bytes of a level set for the whole run.
//! Not the file's index or the texinfo's address (reused
//! after an unregister), not the texture's key alone (two files may hold
//! it). The name has no kind: a level's texels on the card are the same
//! whichever read brought them, whole or in place, shifted or not (the
//! host texture of a description and first level is one shape,
//! `crate::texevents::handle_shape`; the kind and `shifted` change only
//! where the read's bytes lie, which the detiling undoes). That is a
//! premise, checked by `CLANCY_KEPT_CHECK` ([`kept_check`]).
//!
//! The store ([`Store`], under the handles' lock) indexes every complete
//! such texture on the card by its name, with its users: the handles that
//! show it and the open changes that took it. A texture enters it when a
//! change that made it completes with every piece of its levels in it (its
//! own reads and the card copies of the levels it keeps, from a texture
//! that was whole too); one of a name whose texture a handle shows already
//! is shown, not indexed, and retired as before. A texture whose users are
//! gone is kept (the kept side): where it was retired before, at its
//! handle's release and when a completed change puts another texture in
//! its place. One the host never made is not kept; one the title's CPU
//! reads (`cpu_read`) is never named. Loaded handles have no name.
//!
//! Where a change is opened ([`hand_out`], [`set_levels`]) the store is
//! asked for the name at the change's first level. Found (shown, or kept:
//! the kept one goes back to the shown side), the change takes that
//! texture as a user: no buffer, no read, no detiling, no upload, no card
//! copy, and it is complete when it is [`issued`] (in its turn among the
//! handle's changes, as a drop in place is). The front end asks
//! ([`wants_reads`]) and makes no storage read for such a change; the
//! job's stamp, lists and the pool's count stay the title's. Not found, the
//! change is as before.
//!
//! The order that makes a found texture safe to show: a texture is in the
//! store only once the change that made it completed, and that change
//! queued every op that writes the texture (its uploads, the card copies
//! into it) before its own exchange, under the queue's lock; nothing writes
//! a texture after that. The found change's exchange is queued after them,
//! so the drain sends the texture's copies (if they are still queued: a
//! texture shown, or kept, before its first drain) ahead of the exchange
//! and of the slots it makes again; the texture's `sent` is its first
//! drain's, kept (`crate::texevents::Hosted::set_sent`), so a slot made
//! to show a texture drained long ago is not held, and one drained in the
//! same submission is held until that submission's lists are behind it, as
//! any new texture. A texture shown by two handles is two registry entries
//! of one `Hosted` (`crate::texevents::handle_shows`): the `Arc` is the
//! card resource and its drain state, shared; what is per entry (its
//! slots, their holds and lingers) is the registry's, by handle.
//!
//! **The limit.** The kept textures are a cache of the card's budget
//! (`crate::cardmem`): they may hold what the target leaves. While the
//! card's use is far under the target nothing is dropped, and the host
//! textures' heaps grow as they fill (`crate::texheap`). Near it they stop
//! growing, and the kept side is dropped least recently kept first until
//! the heaps' free space is the budget's reserve and what the use is past
//! the target less the reserve: `free >= use + reserve - target`, so that
//! what is in use and not free space fits under the target with the
//! reserve, which the next textures take. With the use past the target
//! from other pools that asks for more free space than the reserve, down
//! to nothing kept: a heap all of whose textures went is given back to the
//! system by the allocator. The measure is the heaps' free space and not
//! the system's figure alone, because a dropped texture's piece goes back
//! to its heap and the heap stays while a texture is in it: the memory in
//! use does not fall at once, and dropping while it is above a limit
//! emptied the store (in a driven run with a limit of 15 GB, 3.4 GB of kept
//! textures went in six seconds with the use unchanged, and nothing was
//! kept after). Looked
//! at once a frame, where a texture is kept or a submission is sent
//! ([`submission`]); the bytes dropped count as free until their textures
//! can have gone. Nothing a user holds is dropped. The title's pool count never holds a kept texture: the release
//! counts as before.
//!
//! **Loaded handles.** A third kind beside the two above: a loaded
//! texture's (one whose place constructor is `tex_init_loaded_q`, replaced
//! whole in the front end), from its place to its release. Its bytes come
//! with its resource's physical chunk, read into the arena before the place,
//! so the handle is handed out with them ([`hand_out_loaded`]): they are
//! detiled there, on the placing thread, by the full layout of the
//! description, its upload queued with the handle's exchange, and the handle
//! is complete at once and never changes its level set (the mip handles'
//! calls refuse it, counted). Its views are the handle's as for the other
//! kinds. Its texture rests in the shader-read and copy-source states
//! (`crate::texevents::Hosted::for_loaded`): a view and a copy out of it
//! both read it there with no move.
//!
//! The handle lives while the texture's memory field or a resource object
//! of the layer's names it: the field by the front end's word
//! ([`field_names`]: once `tex_create_d3d_resource` returned, and at the
//! replaced `tex_release`), an object from its making at the handle
//! ([`object_asked`], `crate::resource` `at_handle`: its texture is the
//! handle's, which a list moves for a use its resting state does not hold
//! and back before it closes, `HostList::own_use`) to its last Release
//! ([`object_gone`]). One that nothing names when the field is first said
//! is released there, counted.
//!
//! A CPU reader's image of a level ([`level_image`]) is made when it
//! asks, since which textures are read is known only then: from the
//! upload memory while the upload has not gone to the queue, else by a copy
//! on the card into a read-back buffer that the asking thread waits for. A
//! texture with an object is refused there (said): its state between lists
//! is the title's lists' to change.
//!
//! The arena pages that hold nothing but loaded textures' bytes are given
//! up at the end of the place ([`placed_pages`], `crate::streamed::placed`):
//! the ranges handed out on the placing thread are noted until then.
//!
//! **Premises.** What the design takes from the title and could be wrong is
//! counted and said once per kind in every build, with the counts in the
//! periodic line ([`line`]): a handle not known, or used after its release;
//! a view or object of another description than the handle's; bytes
//! landing past a buffer, at a handle, or twice in a buffer (requests that
//! overlap); a buffer never completed (a view naming levels whose
//! reads have not landed, a release with reads still to land, a read that
//! failed); a level's place in the layout disagreeing with a read's or a
//! loaded texture's bytes or size; a read with no change open; a handle of
//! one kind used as the other; an object at a loaded handle in a layout
//! that writes, or mapped; a texture view or object in a resource's chunk
//! of the streaming arena;
//! a CPU reader's texture with an object; a level not read back; pages the
//! system would not take back; of the kept textures: a mip texture with no
//! name; a name found with another description than the change's (the name
//! does not name one texture); a read made for a change answered from the
//! store; levels detiled again that differ from what filled the found
//! texture (`CLANCY_KEPT_CHECK`); no budget reported for the card.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D12::*;

use crate::descriptor::View;
use crate::texevents::{Hosted, Shape};

/// The bit every handle has set and no address has.
pub const HANDLE: u64 = 1 << 62;

/// Whether `value`, read where the title keeps a texture's memory, is a
/// handle (of this module's making or not: [`view`] and the others count one
/// they do not know).
pub const fn is_handle(value: u64) -> bool {
    value & HANDLE != 0
}

/// Bits of a handle's index, and of its generation above it.
const INDEX_BITS: u32 = 24;
const GENERATION_BITS: u32 = 16;
/// The bits of a handle a view's record carries (`crate::descriptor`).
pub(crate) const RECORD_BITS: u32 = INDEX_BITS + GENERATION_BITS;
const RECORD_MASK: u64 = (1 << RECORD_BITS) - 1;

fn handle_of(index: u32, generation: u16) -> u64 {
    HANDLE | u64::from(generation) << INDEX_BITS | u64::from(index)
}

/// The index and generation of `value`, if it has a handle's shape.
fn parts(value: u64) -> Option<(u32, u16)> {
    if !is_handle(value) || value & !(HANDLE | RECORD_MASK) != 0 {
        return None;
    }
    Some(((value & ((1 << INDEX_BITS) - 1)) as u32, (value >> INDEX_BITS) as u16))
}

/// The bits a view's record carries for `value` (a handle where a view's
/// address was): a value of another shape is recorded with generation 0,
/// which no handle has.
pub(crate) fn to_record(value: u64) -> u64 {
    match parts(value) {
        Some(_) => value & RECORD_MASK,
        None => value & ((1 << INDEX_BITS) - 1),
    }
}

/// The handle a view's record names by [`to_record`]'s bits.
pub(crate) fn from_record(bits: u64) -> u64 {
    HANDLE | bits & RECORD_MASK
}

/// What a handle stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A level set read whole into a range of its own (the title's fresh
    /// range): the levels from `first` on, laid out from offset 0.
    Whole,
    /// A texture's in-place memory: every level at its place in the full
    /// layout, per slice, of which the levels from `first` on are resident.
    InPlace,
}

/// A range the title asks for.
#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub kind: Kind,
    /// The title's texinfo (its address: a name for the diagnostics).
    pub texinfo: usize,
    /// The class's key (the class table entry's first qword).
    pub class: u64,
    /// The console description of the class's full texture, as the title's
    /// `tex_desc_to_d3d_desc_thunk(class + 8, bind 8, allow_swizzle 1)`
    /// writes it and as the title's views of the texture carry it.
    pub desc: [u32; 14],
    /// The first title level (of `desc`'s levels) the range will hold when
    /// its reads have landed.
    pub first: u32,
    /// The bytes the title asked its allocator for.
    pub size: u64,
    /// The title's CPU reads this texture's finest level
    /// ([`cpu_image`]): a plain image of level 0 is kept when it is detiled.
    pub cpu_read: bool,
    /// A whole range whose bytes are the image of the description shifted
    /// to start at `first` (width and height halved `first` times, `first`
    /// levels fewer), not a prefix of the full description's image: the
    /// title's cube view of a whole range (`desc_rewrite_texture_srv_mip_range`
    /// 0x144ECC6C6), whose faces lie one such image apart.
    pub shifted: bool,
    /// What names its content but the first level ([`Name`]); none where
    /// the front end found no file record for the texinfo.
    pub content: Option<Content>,
}

/// A mip texture's content but its first level: the hash of its mip file's
/// path (the file record's +36) and the texinfo's index in that file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Content {
    pub path: u32,
    pub index: u32,
}

/// What names a mip handle's texture: its content and the first title level
/// it holds (module comment, "Kept textures").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct Name {
    path: u32,
    index: u32,
    first: u32,
}

/// With [`kept_check`]: a hash of the detiled bytes of each (level, slice)
/// piece of a texture, with the kind and `shifted` of the handle whose read
/// brought it.
type Hashes = BTreeMap<(u32, u32), (u64, Kind, bool)>;

/// A change of a handle's level set ([`hand_out`], [`set_levels`]).
struct Change {
    /// Its number in the handle's changes.
    id: u64,
    /// The first title level the handle holds once it is complete.
    first: u32,
    /// The title levels it brings, `[from, to)`: those the handle did not
    /// hold before it (none for a drop).
    new: (u32, u32),
    /// The texture of its levels; none where the layout library does not
    /// know the description, or the host makes no such texture.
    shape: Option<Arc<Shape>>,
    hosted: Option<Arc<Hosted>>,
    /// Its buffers not yet landed and detiled.
    open: u32,
    issued: bool,
    /// The new levels' pieces detiled from its buffers, (level, slice).
    done: BTreeSet<(u32, u32)>,
    /// The name of its texture, if the handle's content has one.
    name: Option<Name>,
    /// Its texture was found in the store ([`Store::find`]): the change is
    /// one of its users and reads nothing (but with [`kept_check`]); with
    /// the texture's hashes.
    found: bool,
    found_hashes: Option<Arc<Hashes>>,
    /// With [`kept_check`]: the hashes of the pieces its reads brought.
    hashes: Hashes,
}

/// A handle's record.
struct Record {
    range: Range,
    /// `range.desc` as the views' descriptions are compared
    /// (`crate::resource::placed_desc_key`).
    key: [u32; 14],
    /// The texture the handle shows (the registry's entry at the handle):
    /// its first title level, shape and texture. None before the first
    /// change is complete.
    shown: Option<(u32, Arc<Shape>, Arc<Hosted>)>,
    /// The name under which the store has the texture shown, if it is the
    /// store's (the handle is one of its users); whether it holds every
    /// piece of its levels; with [`kept_check`], its pieces' hashes.
    shown_name: Option<Name>,
    shown_whole: bool,
    shown_hashes: Option<Arc<Hashes>>,
    /// The first level of the last change opened.
    target: u32,
    /// Changes not complete, oldest first.
    changes: VecDeque<Change>,
    next_change: u64,
    /// With `range.cpu_read`: level 0's slices detiled so far, and the
    /// image once they all are.
    cpu_slices: BTreeMap<u32, Vec<u8>>,
    cpu_image: Option<CpuImage>,
    /// A loaded handle's own ([`hand_out_loaded`]); none for a mip handle.
    /// A loaded handle's `range` is its texture as one load: the texture
    /// object for the texinfo, no class, kind [`Kind::Whole`] from level 0,
    /// its bytes' size; it has no changes, and shows its one texture from
    /// its hand-out on.
    loaded: Option<Box<Loading>>,
}

/// A transient buffer: the destination of one read of a handle.
struct Buffer {
    handle: u64,
    /// The change it was asked for; none: its bytes are dropped (a handle
    /// not known, or with no change open).
    change: Option<u64>,
    /// Its place in the range's image (from the value of the memory field).
    offset: u64,
    /// Its bytes: the map's reference, given up when every byte has landed
    /// (module comment, "Release").
    memory: Arc<Memory>,
    /// The pieces said landed ([`landed`]): disjoint ranges from its start,
    /// start to end, those that meet or touch joined; the bytes they cover;
    /// whether a request into it failed.
    landed: BTreeMap<usize, usize>,
    covered: usize,
    failed: bool,
    /// With [`kept_check`], a read of a change answered from the store:
    /// what its bytes are compared with.
    check: Option<Box<Check>>,
}

/// A transient buffer's bytes, freed with the last reference to them: the
/// map's, and one per storage request that names memory in them, from the
/// request's enqueue to its end ([`Hold`]).
///
/// With the pool (`CLANCY_MIPS_READ_POOL=1`,
/// `crate::perf_flags::mips_read_pool`, ported from larp 4.7 where it
/// defaults on) the bytes are a block of a power-of-two size class,
/// taken from the blocks earlier buffers gave back where there is one,
/// and given back to them at the end (up to [`POOL_BYTES`]); reused
/// blocks need no clearing: the storage queue writes every byte of a
/// request's destination, those its decode does not reach as zeros
/// (`clancy_hle` dstorage `into_destination`), and a buffer is read
/// only once every byte of it has landed from requests that did not
/// fail. The read's thread then neither zeroes nor faults pages in
/// (14 ms in one frame of a 4.7 trace, under the handles' lock). Off
/// (the default here): zeroed bytes of their own, freed at the end, as
/// before.
struct Memory {
    at: *mut u8,
    len: usize,
    /// The block's size: a class's ([`class_of`]) for a pooled one, else
    /// `len`.
    cap: usize,
    pooled: bool,
}

// SAFETY: plain heap memory, written by the storage workers through their
// requests' destinations (each request its own bytes) and read by the
// detiling once every byte has landed.
unsafe impl Send for Memory {}
unsafe impl Sync for Memory {}

/// The alignment of a pooled block's bytes.
const MEMORY_ALIGN: usize = 64;
/// The smallest size class of the pool: 4 KiB.
const POOL_MIN_SHIFT: u32 = 12;
/// The classes, 4 KiB to 2 GiB; a larger buffer is not pooled.
const POOL_CLASSES: usize = 20;
/// The most bytes the pool keeps for later buffers.
const POOL_BYTES: usize = 128 << 20;

/// The class of a buffer of `len` bytes and its block's size; None past
/// the largest.
fn class_of(len: usize) -> Option<(usize, usize)> {
    let cap = len.max(1).checked_next_power_of_two()?.max(1 << POOL_MIN_SHIFT);
    let class = (cap.trailing_zeros() - POOL_MIN_SHIFT) as usize;
    (class < POOL_CLASSES).then_some((class, cap))
}

/// The class a read of `len` bytes takes from the pool, where the pool
/// is on (`pooled`) and a class holds it; None takes zeroed bytes of
/// its own, as before the pool.
fn pool_class(len: usize, pooled: bool) -> Option<(usize, usize)> {
    if pooled { class_of(len) } else { None }
}

/// Blocks given back, by class (their addresses), and their bytes.
struct Pool {
    free: [Vec<usize>; POOL_CLASSES],
    bytes: usize,
}

impl Pool {
    const fn new() -> Pool {
        Pool { free: [const { Vec::new() }; POOL_CLASSES], bytes: 0 }
    }

    /// A block of `class` given back before.
    fn take(&mut self, class: usize, cap: usize) -> Option<usize> {
        let at = self.free.get_mut(class)?.pop()?;
        self.bytes -= cap;
        Some(at)
    }

    /// Keeps the block at `at` of `class` for a later buffer; false (the
    /// caller frees it) when the pool holds [`POOL_BYTES`] already.
    fn give(&mut self, class: usize, cap: usize, at: usize) -> bool {
        if self.bytes + cap > POOL_BYTES {
            return false;
        }
        let Some(free) = self.free.get_mut(class) else { return false };
        free.push(at);
        self.bytes += cap;
        true
    }
}

static POOL: Mutex<Pool> = Mutex::new(Pool::new());
/// Buffers given a block from the pool, and given a block made for them
/// (diagnostics).
static POOL_HITS: AtomicU64 = AtomicU64::new(0);
static POOL_MISSES: AtomicU64 = AtomicU64::new(0);

impl Memory {
    /// `len` bytes (not 0) for a read: a pooled block where
    /// `CLANCY_MIPS_READ_POOL=1` asks for the pool, else zeroed bytes
    /// of their own, as before. Call with no lock of this module's
    /// held.
    fn for_read(len: usize) -> Arc<Memory> {
        Memory::for_read_pool(len, crate::perf_flags::mips_read_pool())
    }

    /// [`Memory::for_read`] with the pool asked for or not (`pooled`),
    /// apart from the flag so tests take either path without the
    /// environment.
    fn for_read_pool(len: usize, pooled: bool) -> Arc<Memory> {
        if let Some((class, cap)) = pool_class(len, pooled) {
            let reused = POOL.lock().unwrap_or_else(|e| e.into_inner()).take(class, cap);
            let at = match reused {
                Some(at) => {
                    POOL_HITS.fetch_add(1, Relaxed);
                    at as *mut u8
                }
                None => {
                    POOL_MISSES.fetch_add(1, Relaxed);
                    let layout = std::alloc::Layout::from_size_align(cap, MEMORY_ALIGN).expect("a class's layout");
                    // SAFETY: a layout of non-zero size.
                    let at = unsafe { std::alloc::alloc_zeroed(layout) };
                    if at.is_null() {
                        std::alloc::handle_alloc_error(layout);
                    }
                    at
                }
            };
            let n = POOL_HITS.load(Relaxed) + POOL_MISSES.load(Relaxed);
            if n.is_power_of_two() && n >= 1024 {
                tracing::debug!(
                    hits = POOL_HITS.load(Relaxed),
                    misses = POOL_MISSES.load(Relaxed),
                    "mips: read buffers from the pool"
                );
            }
            return Arc::new(Memory { at, len, cap, pooled: true });
        }
        Memory::zeroed(len)
    }

    /// `len` zeroed bytes.
    fn zeroed(len: usize) -> Arc<Memory> {
        let at = Box::into_raw(vec![0u8; len].into_boxed_slice()).cast::<u8>();
        Arc::new(Memory { at, len, cap: len, pooled: false })
    }

    /// The bytes, to read.
    ///
    /// # Safety
    /// Every byte has landed: no request writes them but one that brings
    /// bytes already landed again (said, [`OUTSIDE`]).
    unsafe fn bytes(&self) -> &[u8] {
        // SAFETY: the allocation `for_read` or `zeroed` made, live while
        // `self` is; the caller's.
        unsafe { std::slice::from_raw_parts(self.at, self.len) }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        if self.pooled {
            // No request holds the bytes any more (this was the last
            // reference): a pooled block goes back for a later buffer,
            // where the pool has room for it.
            if let Some((class, cap)) = class_of(self.len)
                && POOL.lock().unwrap_or_else(|e| e.into_inner()).give(class, cap, self.at as usize)
            {
                return;
            }
            let layout = std::alloc::Layout::from_size_align(self.cap, MEMORY_ALIGN).expect("a class's layout");
            // SAFETY: the block `for_read_pool` allocated with this
            // layout, freed only here.
            unsafe { std::alloc::dealloc(self.at, layout) };
            return;
        }
        // SAFETY: the box `zeroed` made, freed only here.
        drop(unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(self.at, self.len)) });
    }
}

/// What a storage request whose destination lies in a transient buffer
/// holds, from its enqueue ([`destination`]) to its end ([`landed`], or the
/// request dropped unrun): the buffer's memory, and the bytes of it the
/// request writes, `[from, from + len)` from its start.
pub struct Hold {
    memory: Arc<Memory>,
    from: usize,
    len: usize,
}

/// A read made only for [`kept_check`]: the found texture and what filled
/// it, and what the read brings had the change not been found.
struct Check {
    name: Name,
    key: [u32; 14],
    kind: Kind,
    shifted: bool,
    first: u32,
    new: (u32, u32),
    shape: Arc<Shape>,
    hosted: Arc<Hosted>,
    expected: Option<Arc<Hashes>>,
}

/// An index of handles: its next handle's generation and its record.
struct Slot {
    generation: u16,
    record: Option<Record>,
}

#[derive(Default)]
struct Mips {
    slots: Vec<Slot>,
    free: VecDeque<u32>,
    /// By the address of their bytes.
    buffers: BTreeMap<usize, Buffer>,
    store: Store,
}

static MIPS: Mutex<Option<Mips>> = Mutex::new(None);

fn with_mips<R>(f: impl FnOnce(&mut Mips) -> R) -> R {
    let (out, pending) = {
        let mut g = MIPS.lock().unwrap_or_else(|e| e.into_inner());
        let m = g.get_or_insert_with(Mips::default);
        let out = f(m);
        // V4.08 kept-trim-outside: drops the trim deferred are
        // taken under the lock and released after it falls.
        // Empty unless CLANCY_KEPT_TRIM_OUTSIDE, so the off path
        // drops nothing here, exactly as before.
        (out, std::mem::take(&mut m.store.pending_drops))
    };
    drop(pending);
    out
}

/// Buffers registered and not landed: with none, a request's destination
/// is title memory, with no look at the map ([`destination`]).
static BUFFERS: AtomicU64 = AtomicU64::new(0);

/// What a drain puts on the queue for the handles (`Host::texture_send`),
/// in the order queued.
pub(crate) enum Op {
    /// Detiled levels into a change's texture: per subresource, the
    /// footprint of its bytes in `buffer`.
    Upload { into: Arc<Hosted>, buffer: ID3D12Resource, copies: Vec<(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)> },
    /// Raw tiled bytes detiled by compute into a copy-ready footprint
    /// (`CLANCY_GPU_DETILE`, `crate::detile_gpu`).
    GpuUpload { into: Arc<Hosted>, subresource: u32, prepared: crate::detile_gpu::Prepared },
    /// Levels a change keeps, from the texture the handle showed into the
    /// change's: (source subresource, destination subresource).
    Copy { from: Arc<Hosted>, into: Arc<Hosted>, subresources: Vec<(u32, u32)> },
    /// `hosted` is the handle's texture from now on: the copies before
    /// this go ahead of the submission whose drain has it, and the slots
    /// showing the handle are made again after them.
    Shows { handle: u64, hosted: Arc<Hosted> },
}
// SAFETY: D3D12 resources are free-threaded.
unsafe impl Send for Op {}

/// One queued [`Op`] with what the bounded drain
/// (`CLANCY_MIPS_DRAIN`, [`take`]) needs to group and order it: the
/// handle it belongs to, the frame it was queued at, its bytes and
/// whether its texture was already ready then (a refill against a
/// first copy, `crate::texevents::upload_deadline`). With the flag
/// off the frame, bytes and ready are not computed (zero/false) and
/// cost nothing; the handle is always the queueing caller's.
pub(crate) struct QueuedOp {
    pub(crate) handle: u64,
    pub(crate) frame: u64,
    pub(crate) bytes: u64,
    pub(crate) ready: bool,
    /// Submissions started when queued (`CLANCY_TEX_AGE` age in
    /// submissions; 0 when not stamped).
    pub(crate) sub: u64,
    pub(crate) op: Op,
}

/// The metadata [`group_ops`] and [`select_groups`] work on, without
/// the op itself, so the grouping and selection are unit-tested
/// without a device.
#[derive(Clone, Copy)]
struct OpMeta {
    handle: u64,
    frame: u64,
    bytes: u64,
    ready: bool,
    shows: bool,
}

/// One handle's ops up to and including its `Shows` (or all of them,
/// for a change still open): the atomic unit of the bounded drain.
/// A group is taken whole or waits whole, so a `Shows` never records
/// without the writes before it and a later group of the handle
/// never passes it. `frame` and `ready` are its first op's.
struct MipGroup {
    handle: u64,
    frame: u64,
    bytes: u64,
    ready: bool,
    visible: bool,
    /// Live descriptor slots showing the handle, capped at 8
    /// (expected-texture boost tie-break; 0 unless asked).
    slots: u32,
    /// Indices into the queue the group was cut from, in queue order.
    ops: Vec<usize>,
}

/// Cuts a queue into [`MipGroup`]s: each op joins its handle's open
/// group (opened at its first op, in queue order), and a `Shows`
/// closes it, so the handle's next op opens another.
fn group_ops(metas: &[OpMeta]) -> Vec<MipGroup> {
    group_by(metas.len(), |at| metas[at])
}

/// [`group_ops`] over metadata read by index, so the drain groups the
/// queue it holds without first copying every op's metadata into a
/// vector of its own (one allocation and one pass less under the
/// queue's lock, per submission).
fn group_by(len: usize, meta: impl Fn(usize) -> OpMeta) -> Vec<MipGroup> {
    let mut groups: Vec<MipGroup> = Vec::new();
    let mut open: HashMap<u64, usize> = HashMap::new();
    for at in 0..len {
        let meta = meta(at);
        let group = *open.entry(meta.handle).or_insert_with(|| {
            groups.push(MipGroup {
                handle: meta.handle,
                frame: meta.frame,
                bytes: 0,
                ready: meta.ready,
                visible: false,
                slots: 0,
                ops: Vec::new(),
            });
            groups.len() - 1
        });
        groups[group].bytes = groups[group].bytes.saturating_add(meta.bytes);
        groups[group].ops.push(at);
        if meta.shows {
            open.remove(&meta.handle);
        }
    }
    groups
}

/// Which groups a bounded drain takes, in recording order. A
/// handle's groups record in order: a later group becomes eligible
/// only once its handle's earlier group is taken, in a later round
/// of the same drain -- so with cap/budget to spare every group
/// goes in one drain (completude), and no handle's later change
/// jumps another handle's first group (anti-starvation: each
/// round's eligible head always goes first, then visible-first
/// when `visible_prio` is set, then earliest-deadline first under
/// `deadline` (`crate::texevents::upload_deadline`, size breaking
/// ties), smallest first under `prio`, else FIFO). Taking stops
/// once the bytes taken reach `cap` (`None`: no cap, every group
/// goes; `Some(0)`: progress only, the head group;
/// a time budget is spent recording, in `Host::mips_send`). What
/// is not taken keeps its queue order and frame, so its deadline
/// only comes closer: with the head always taken, nothing waits
/// for ever.
/// Expected-texture boost tier (`CLANCY_MIPS_EXPECTED_BOOST`):
/// a visible placeholder (texture on screen, first copy still
/// coming) outranks a visible refill, which outranks an invisible
/// first copy, which outranks the rest; anything waiting 32+
/// frames escalates to the top tier so nothing starves behind
/// fresh placeholders while driving.
fn expected_tier(group: &MipGroup, now_frame: u64) -> u8 {
    crate::texevents::urgency_tier(
        group.visible,
        group.ready,
        now_frame.saturating_sub(group.frame),
    )
}

fn select_groups(
    groups: &[MipGroup],
    cap: Option<u64>,
    deadline: bool,
    prio: bool,
    visible_prio: bool,
) -> Vec<usize> {
    select_groups_boost(groups, cap, deadline, prio, visible_prio, false, 0, 0)
}

fn select_groups_boost(
    groups: &[MipGroup],
    cap: Option<u64>,
    deadline: bool,
    prio: bool,
    visible_prio: bool,
    expected_boost: bool,
    now_frame: u64,
    visible_extra: u64,
) -> Vec<usize> {
    let mut taken = Vec::new();
    let mut taken_bytes = 0u64;
    // V4.04 (CLANCY_DRAIN_VISIBLE_EXTRA_MB, opt-in, 0 = off): bytes
    // of visible groups taken past the cap under the extra
    // allowance. Invisible groups never spend it.
    let mut extra_used = 0u64;
    if !(deadline || prio || visible_prio || expected_boost) {
        // FIFO, with the visible extra (V4.04) still honored: past
        // the cap only a visible group may go, on the extra, and
        // the scan continues past invisible groups while it lasts.
        // Extra 0 is exactly the old break-at-the-cap selection.
        // (Per-handle order: a later group of a handle whose first
        // group waited could pass it here only if it is visible and
        // the first is not -- the visible set is per handle, so both
        // share the mark and the first spends the extra first.)
        for (at, group) in groups.iter().enumerate() {
            if crate::texevents::drain_cap_allows_opt(cap, taken_bytes) {
                taken_bytes = taken_bytes.saturating_add(group.bytes);
            } else if group.visible && extra_used < visible_extra {
                extra_used = extra_used.saturating_add(group.bytes);
                taken_bytes = taken_bytes.saturating_add(group.bytes);
            } else if extra_used < visible_extra {
                continue;
            } else {
                break;
            }
            taken.push(at);
        }
        return taken;
    }
    let mut gone = vec![false; groups.len()];
    loop {
        // This round's eligible groups: the first not yet taken of
        // each handle, in queue order.
        let mut seen: BTreeSet<u64> = BTreeSet::new();
        let eligible: Vec<usize> = groups
            .iter()
            .enumerate()
            .filter(|(at, group)| !gone[*at] && seen.insert(group.handle))
            .map(|(at, _)| at)
            .collect();
        if eligible.is_empty() {
            return taken;
        }
        let ordered = crate::texevents::drain_order_by(eligible, |_| false, |&at| {
            // Boost tiers replace the binary visible rank; more live
            // slots showing the handle wins inside a tier.
            let (rank, slots) = if expected_boost {
                (
                    expected_tier(&groups[at], now_frame),
                    std::cmp::Reverse(groups[at].slots.min(8)),
                )
            } else {
                (u8::from(visible_prio && !groups[at].visible), std::cmp::Reverse(0))
            };
            if deadline {
                (
                    rank,
                    slots,
                    crate::texevents::upload_deadline(groups[at].frame, groups[at].ready),
                    groups[at].bytes,
                )
            } else if prio {
                (rank, slots, groups[at].bytes, 0)
            } else {
                (rank, slots, 0, 0)
            }
        });
        let mut took_any = false;
        for at in ordered {
            if crate::texevents::drain_cap_allows_opt(cap, taken_bytes) {
                taken_bytes = taken_bytes.saturating_add(groups[at].bytes);
            } else if groups[at].visible && extra_used < visible_extra {
                // Past the cap on the visible allowance: one group
                // may overshoot the extra, as the head may overshoot
                // the cap, so a big visible texture always gets in.
                extra_used = extra_used.saturating_add(groups[at].bytes);
                taken_bytes = taken_bytes.saturating_add(groups[at].bytes);
            } else {
                // Cap spent and no allowance for this group: a
                // visible group later in the round may still spend
                // the extra, so keep scanning while it lasts.
                if extra_used < visible_extra {
                    continue;
                }
                return taken;
            }
            gone[at] = true;
            took_any = true;
            taken.push(at);
        }
        if !took_any {
            return taken;
        }
    }
}

fn should_bypass_drain_select(cap: Option<u64>, budget: std::time::Duration) -> bool {
    cap.is_none() && budget.is_zero()
}

/// `front` ahead of `rest`, each in its own order: what a drain
/// gives back ([`requeue_front`]) ahead of what arrived meanwhile.
fn front_first<T>(front: Vec<T>, rest: Vec<T>) -> Vec<T> {
    let mut all = front;
    all.extend(rest);
    all
}

static OPS: Mutex<Vec<QueuedOp>> = Mutex::new(Vec::new());

/// `ops` stamped for the queue ([`QueuedOp`]): with
/// `CLANCY_MIPS_DRAIN` off, no frame is read and no bytes counted.
/// Called before the queue's lock is taken, so the footprint
/// queries a `Copy`'s bytes need never run under it.
fn queued_ops(handle: u64, ops: Vec<Op>, refill: bool) -> Vec<QueuedOp> {
    // gptuse F3: bytes are also counted for the bytes-in-flight photo
    // alone, so its mip_queue stage is not a false zero without the
    // drain flag.
    if !crate::perf_flags::mips_drain() && !crate::mipgap::bytes_on() {
        return ops
            .into_iter()
            .map(|op| QueuedOp { handle, frame: 0, bytes: 0, ready: false, sub: 0, op })
            .collect();
    }
    let frame = crate::frame::current();
    // V3.6 (Neon P0): `ready` (refill) is about what the handle
    // already showed before this change (`Record::shown` at the
    // queueing origin), not the new change's hosted texture, which
    // is unready for every uncached change and ready for a kept
    // texture found again. Reading the new one inverted both:
    // refills looked like first copies and a found texture's first
    // showing looked like an adiable refill.
    let ready = refill;
    let sub = if crate::perf_flags::tex_age() {
        crate::host::started()
    } else {
        0
    };
    ops.into_iter()
        .map(|op| {
            let bytes = op_bytes(&op);
            QueuedOp { handle, frame, bytes, ready, sub, op }
        })
        .collect()
}

/// The bytes `op` copies on the card, for the drain cap: an
/// upload's footprints, a card copy's destination footprints, a
/// `Shows` none.
fn op_bytes(op: &Op) -> u64 {
    match op {
        Op::Upload { copies, .. } => copies
            .iter()
            .map(|(_, f)| {
                u64::from(f.Footprint.RowPitch)
                    * u64::from(f.Footprint.Height)
                    * u64::from(f.Footprint.Depth.max(1))
            })
            .fold(0u64, |sum, bytes| sum.saturating_add(bytes)),
        Op::GpuUpload { prepared, .. } => {
            let f = &prepared.footprint.Footprint;
            u64::from(f.RowPitch) * u64::from(f.Height) * u64::from(f.Depth.max(1))
        }
        Op::Copy { into, subresources, .. } => subresources
            .iter()
            .map(|&(_, to)| footprint(into.desc(), to).map_or(0, |f| f.3))
            .fold(0u64, |sum, bytes| sum.saturating_add(bytes)),
        Op::Shows { .. } => 0,
    }
}

fn queue(handle: u64, ops: impl IntoIterator<Item = Op>, refill: bool) {
    let ops: Vec<Op> = ops.into_iter().collect();
    if crate::perf_flags::early_textures() {
        for op in &ops {
            match op {
                Op::Upload { into, .. } | Op::GpuUpload { into, .. } | Op::Copy { into, .. } | Op::Shows { hosted: into, .. } => {
                    made_ahead(into);
                }
            }
        }
    }
    OPS.lock().unwrap_or_else(|e| e.into_inner()).extend(queued_ops(handle, ops, refill));
}

/// Gives `hosted` to the early makers at its creation
/// (`CLANCY_EARLY_AT_CREATION`, with `CLANCY_EARLY_TEXTURES`):
/// before its reads land and detile, so the drain finds the texture
/// made instead of paying its creation inline. Only a
/// compare-exchange and a `try_send` of a clone ([`made_ahead`]),
/// never a creation here, so it is safe under the handles' lock; a
/// full channel or the undrained cap leaves it to the queue's give
/// after the detile, and giving twice is a no-op
/// (`Hosted::give_early`).
fn made_ahead_at_creation(hosted: &Option<Arc<Hosted>>) {
    if crate::perf_flags::early_textures()
        && crate::perf_flags::early_at_creation()
        && let Some(hosted) = hosted
    {
        made_ahead(hosted);
    }
}

/// [`made_ahead_at_creation`] for every op about to be queued
/// outside [`queue`] (an exchange's copies and shows, a loaded
/// texture's upload): before the queue's lock, so the entry and the
/// ops still land under it together.
fn made_ahead_ops_at_creation(ops: &[Op]) {
    if !(crate::perf_flags::early_textures() && crate::perf_flags::early_at_creation()) {
        return;
    }
    for op in ops {
        match op {
            Op::Upload { into, .. } | Op::GpuUpload { into, .. } | Op::Copy { into, .. } | Op::Shows { hosted: into, .. } => {
                made_ahead(into);
            }
        }
    }
}

/// Has `hosted`'s host texture made ahead of the drain that records its
/// upload, on dedicated threads (`CLANCY_EARLY_TEXTURES`, ported from
/// the vodka launcher): bounded by the undrained count, so a burst cannot
/// run creation far ahead of the drains that use the textures. Each
/// texture is given once (`give_early` above) and made under its own
/// lock (`Hosted::make_early`), so two threads making two textures at
/// once is the same placed-texture creation a drain does.
fn made_ahead(hosted: &Arc<Hosted>) {
    if hosted.made().is_some() || hosted.unmade() || !hosted.give_early() {
        return;
    }
    static MAKER: std::sync::OnceLock<Option<std::sync::mpsc::SyncSender<Arc<Hosted>>>> = std::sync::OnceLock::new();
    let maker = MAKER.get_or_init(|| {
        let (to, from) = std::sync::mpsc::sync_channel::<Arc<Hosted>>(
            crate::perf_flags::early_most() as usize,
        );
        // One queue, two takers: whichever thread is free takes the
        // next texture. The lock is held across the recv, so the
        // other thread waits on the mutex while this one waits for
        // work; a texture arriving wakes the waiter, which releases
        // the lock before making it, and the other thread takes the
        // next one. No spin, and no queue of its own for a thread to
        // fall behind on.
        let from = std::sync::Arc::new(std::sync::Mutex::new(from));
        let mut spawned = 0;
        for n in 0..crate::perf_flags::early_threads() {
            let from = from.clone();
            let run = move || loop {
                let hosted = {
                    let queue = from.lock().unwrap_or_else(|e| e.into_inner());
                    queue.recv()
                };
                let Ok(hosted) = hosted else { return };
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make_early(hosted)));
            };
            match std::thread::Builder::new()
                .name(format!("bigbig-mips-textures-{n}"))
                .spawn(run)
            {
                Ok(_) => spawned += 1,
                Err(e) => {
                    tracing::warn!("mips: no early texture thread {n}, textures made at the drain: {e}");
                }
            }
        }
        (spawned > 0).then_some(to)
    });
    let queued = maker.as_ref().is_some_and(|to| to.try_send(hosted.clone()).is_ok());
    if !queued {
        hosted.not_given_early();
    }
}

fn make_early(hosted: Arc<Hosted>) {
    if Arc::strong_count(&hosted) <= 1 {
        hosted.early_dealt_with();
        return;
    }
    let (undrained, most) = crate::texevents::early_undrained();
    let cap = crate::perf_flags::early_most();
    if undrained >= cap {
        // Held back at the cap: said at powers of two, so a cap that
        // never comes back down is visible instead of silent. The real
        // undrained count and its peak, not the cap dressed as both.
        static HELD_BACK: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = HELD_BACK.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
        if n.is_power_of_two() {
            tracing::warn!(
                held_back = n,
                undrained,
                most,
                cap,
                "mips: early textures held back at the undrained cap (CLANCY_EARLY_TEXTURES, CLANCY_EARLY_MOST)"
            );
        }
        hosted.not_given_early();
        return;
    }
    let _ = hosted.make_early();
    hosted.early_dealt_with();
}

// The undrained cap is `CLANCY_EARLY_MOST` (512..8192; unset is 4096
// with CLANCY_EARLY_AT_CREATION, else the 2048 of before) and the
// maker-thread count is `CLANCY_EARLY_THREADS` (default 2); both inert
// without CLANCY_EARLY_TEXTURES: `crate::perf_flags::early_most`,
// `crate::perf_flags::early_threads`. The channel above is sized by the
// cap once, when the makers start, so the knob is read at the start.

/// What waits for the submission about to start, as groups to
/// record in order (`Host::mips_send`). With `CLANCY_MIPS_DRAIN`
/// off, one group: everything queued, in queue order, as before.
/// With it on, whole [`MipGroup`]s: every group in queue order
/// when no cap or budget bounds the drain, else the groups
/// [`select_groups`] takes under `CLANCY_DRAIN_CAP_MB` and the
/// deadline/priority order, the rest staying queued in their
/// relative order with their frames (their age grows, so a
/// deadline is met by waiting). The time budget itself is spent
/// recording, in `Host::mips_send`, which gives back what it did
/// not reach ([`requeue_front`]). A group larger than the cap
/// still goes whole when it is the head: atomicity over the cap,
/// as the events' drain takes one oversize upload.
pub(crate) fn take() -> Vec<Vec<QueuedOp>> {
    if !crate::perf_flags::mips_drain() {
        let mut queued = OPS.lock().unwrap_or_else(|e| e.into_inner());
        if queued.is_empty() {
            crate::texevents::tex_age_drain_empty(0);
            crate::drain_stats::note_mips_empty();
            return Vec::new();
        }
        return vec![std::mem::take(&mut *queued)];
    }
    let visible_prio = crate::perf_flags::mips_visible_prio();
    let expected_boost = crate::perf_flags::mips_expected_boost();
    // gptuse F4: the visible set is also asked for the mip-gap
    // series V join alone (opt-in cost, ordering unchanged: the set
    // only marks episodes unless a prio/boost flag also reads it).
    let mip_gap = crate::mipgap::on();
    // The visible set is asked with no queue lock held (it takes the
    // descriptor registry's); the handles are snapshotted under the
    // lock, sorted and deduped in place. A handle queued meanwhile
    // is not in the set and counts invisible this drain, as before.
    let visible_set = if visible_prio
        || expected_boost
        || mip_gap
        || crate::perf_flags::drain_visible_extra_bytes() > 0
    {
        let handles: Vec<u64> = {
            let queued = OPS.lock().unwrap_or_else(|e| e.into_inner());
            if queued.is_empty() {
                crate::texevents::tex_age_drain_empty(0);
            crate::drain_stats::note_mips_empty();
                return Vec::new();
            }
            let mut handles: Vec<u64> = queued.iter().map(|q| q.handle).collect();
            handles.sort_unstable();
            handles.dedup();
            handles
        };
        if expected_boost {
            crate::texevents::expected_handles(&handles)
                .into_iter()
                .collect::<std::collections::BTreeMap<u64, u32>>()
        } else {
            crate::texevents::visible_handles(&handles)
                .into_iter()
                .map(|h| (h, 1))
                .collect()
        }
    } else {
        std::collections::BTreeMap::new()
    };
    if mip_gap && !visible_set.is_empty() {
        let handles: Vec<u64> = visible_set.keys().copied().collect();
        crate::mipgap::mark_visible(&handles);
    }
    if crate::perf_flags::mips_take_unlocked() {
        // Selection outside the queue lock (opt-in): swap the queue
        // out under a short lock, group/select/partition with no
        // lock held, then merge what waits ahead of whatever arrived
        // meanwhile (`front_first`, as `requeue_front` does). The
        // taken groups, the deferred order and their frames are the
        // locked drain's; what changes is only that a producer
        // queueing meanwhile -- a landing, an exchange (whose
        // registry entry and ops still land together under the lock,
        // and whose texture then waits behind the entry until the
        // drain that takes its ops, exactly as when an exchange
        // lands just after a locked take) -- no longer waits behind
        // the whole selection. `requeue_front` cannot interleave:
        // its only caller is the same `mips_send`, after this take,
        // under the submission lock.
        let queued = std::mem::take(&mut *OPS.lock().unwrap_or_else(|e| e.into_inner()));
        if queued.is_empty() {
            crate::texevents::tex_age_drain_empty(0);
            crate::drain_stats::note_mips_empty();
            return Vec::new();
        }
        let (taken_groups, remaining) =
            take_from(queued, &visible_set, visible_prio, expected_boost);
        if !remaining.is_empty() {
            let mut queued = OPS.lock().unwrap_or_else(|e| e.into_inner());
            let arrivals = std::mem::take(&mut *queued);
            *queued = front_first(remaining, arrivals);
        }
        return taken_groups;
    }
    let mut queued = OPS.lock().unwrap_or_else(|e| e.into_inner());
    if queued.is_empty() {
        crate::texevents::tex_age_drain_empty(0);
            crate::drain_stats::note_mips_empty();
        return Vec::new();
    }
    // The guard is held across the body, so the queue another
    // thread could observe is the one assigned back below: the
    // drain as it always was, selection under the lock.
    let (taken_groups, remaining) = take_from(
        std::mem::take(&mut *queued),
        &visible_set,
        visible_prio,
        expected_boost,
    );
    *queued = remaining;
    taken_groups
}

/// One bounded drain over an owned queue snapshot: the groups taken
/// (recording order) and what waits, in queue order with its frames.
/// Shared by the locked and unlocked ([`crate::perf_flags::
/// mips_take_unlocked`]) takes, so both select identically by
/// construction; only who waits on the queue lock meanwhile differs.
fn take_from(
    queued: Vec<QueuedOp>,
    visible_set: &std::collections::BTreeMap<u64, u32>,
    visible_prio: bool,
    expected_boost: bool,
) -> (Vec<Vec<QueuedOp>>, Vec<QueuedOp>) {
    let drain_stats = crate::perf_flags::drain_stats();
    let select_began = drain_stats.then(std::time::Instant::now);
    let mut groups = group_by(queued.len(), |at| {
        let q = &queued[at];
        OpMeta {
            handle: q.handle,
            frame: q.frame,
            bytes: q.bytes,
            ready: q.ready,
            shows: matches!(q.op, Op::Shows { .. }),
        }
    });
    let visible_extra = crate::perf_flags::drain_visible_extra_bytes();
    if (visible_prio || expected_boost || visible_extra > 0) && !visible_set.is_empty() {
        for group in &mut groups {
            if let Some(&slots) = visible_set.get(&group.handle) {
                group.visible = true;
                group.slots = slots;
            }
        }
    }
    // V3.8 drain carry: the shared allowance's remainder, or the
    // per-drain cap exactly as before.
    let cap: Option<u64> = if crate::perf_flags::drain_carry() {
        crate::perf_flags::carry_cap()
    } else {
        match crate::perf_flags::drain_cap_effective() {
            0 => None,
            cap => Some(cap),
        }
    };
    let budget = if crate::perf_flags::drain_carry() {
        crate::perf_flags::carry_budget().unwrap_or(std::time::Duration::ZERO)
    } else {
        crate::perf_flags::drain_budget()
    };
    // The boost orders recording even uncapped (where visible_prio
    // alone bypasses); everything else keeps the bypass.
    let taken = if should_bypass_drain_select(cap, budget) && !expected_boost {
        (0..groups.len()).collect()
    } else {
        select_groups_boost(
            &groups,
            cap,
            crate::perf_flags::drain_deadline(),
            crate::perf_flags::drain_prio(),
            visible_prio,
            expected_boost,
            crate::frame::current(),
            visible_extra,
        )
    };
    if crate::perf_flags::tex_age() || drain_stats {
        let now = crate::frame::current();
        let mut is_taken = vec![false; groups.len()];
        for &at in &taken {
            is_taken[at] = true;
        }
        let deferred = groups
            .iter()
            .zip(&is_taken)
            .filter(|(_, taken)| !**taken)
            .map(|(group, _)| now.saturating_sub(group.frame))
            .max()
            .unwrap_or(0);
        crate::texevents::tex_age_deferred(deferred);
        // Taken/deferred by class, visible subset, overshoot, open
        // groups: cap deferral apart from budget deferral (the
        // budget's groups come back through `tex_age_deferred_groups`).
        let (mut taken_n, mut taken_b) = ([0u64; 2], [0u64; 2]);
        let (mut def_n, mut def_b) = ([0u64; 2], [0u64; 2]);
        let (mut def_vis, mut open_def) = (0u64, 0u64);
        for (group, &is) in groups.iter().zip(&is_taken) {
            let class = group.ready as usize;
            if is {
                taken_n[class] += 1;
                taken_b[class] += group.bytes;
            } else {
                def_n[class] += 1;
                def_b[class] += group.bytes;
                if group.visible {
                    def_vis += 1;
                }
                let last = group.ops.last().map(|&i| &queued[i]);
                if !matches!(last.map(|q| &q.op), Some(Op::Shows { .. })) {
                    open_def += 1;
                }
            }
        }
        let taken_bytes: u64 = taken_b.iter().sum();
        let overshoot = cap.map_or(0, |cap| taken_bytes.saturating_sub(cap));
        let head_oversize = cap.is_some_and(|cap| {
            taken.first().is_some_and(|&at| groups[at].bytes > cap)
        });
        if crate::perf_flags::tex_age() {
            crate::texevents::tex_age_mips_drain(
                taken_n, taken_b, def_n, def_b, def_vis, overshoot, head_oversize, open_def,
            );
        }
        if drain_stats {
            crate::drain_stats::note_mips_drain(
                cap,
                groups.len(),
                taken.len(),
                taken_bytes,
                def_n.iter().sum::<u64>() as usize,
                def_b.iter().sum(),
                overshoot,
                head_oversize,
                select_began.map_or(0, |began| began.elapsed().as_micros() as u64),
            );
        }
    }
    let mut slots: Vec<Option<QueuedOp>> = queued.into_iter().map(Some).collect();
    let taken_groups: Vec<Vec<QueuedOp>> = taken
        .iter()
        .map(|&at| {
            groups[at]
                .ops
                .iter()
                .map(|&i| slots[i].take().expect("a queued op is in one group"))
                .collect()
        })
        .collect();
    // What waits keeps its relative queue order, ahead of whatever
    // arrives next (the caller puts it back, or merges it ahead of
    // arrivals under the unlocked take).
    let remaining: Vec<QueuedOp> = slots.into_iter().flatten().collect();
    // V4.21 TTV admitted stamp, first-wins per episode; a
    // group the budget gives back clears it in
    // `requeue_front`, so the recording admission stands.
    if crate::mipgap::ttv_on() {
        for group in &taken_groups {
            if let Some(first) = group.first() {
                crate::mipgap::note_stage(first.handle, crate::mipgap::TtvStage::Admitted);
            }
        }
    }
    if crate::mipgap::bytes_on() {
        // What waits after this take is the mip_queue stage; what was
        // taken leaves it (recorded chunk bytes are said apart), so
        // no byte counts in two stages of one photo.
        let bytes: u64 = remaining.iter().map(|q| q.bytes).sum();
        crate::mipgap::set_stage(crate::mipgap::Stage::MipQueue, bytes, remaining.len() as u64);
    }
    (taken_groups, remaining)
}

/// Gives groups a drain took but did not record (its time budget
/// ran out, `Host::mips_send`) back to the front of the queue, in
/// their order, ahead of arrivals meanwhile, with their frames:
/// they are the next drain's head, older than anything newer.
pub(crate) fn requeue_front(groups: Vec<Vec<QueuedOp>>) {
    if groups.is_empty() {
        return;
    }
    if crate::mipgap::ttv_on() {
        for group in &groups {
            if let Some(first) = group.first() {
                crate::mipgap::note_admitted_requeued(first.handle);
            }
        }
    }
    let front: Vec<QueuedOp> = groups.into_iter().flatten().collect();
    let mut queued = OPS.lock().unwrap_or_else(|e| e.into_inner());
    let arrivals = std::mem::take(&mut *queued);
    *queued = front_first(front, arrivals);
}

/// One recorded group counted by placeholder age (`CLANCY_TEX_AGE`
/// with `CLANCY_MIPS_DRAIN`): its first op's frame and readiness,
/// its bytes together, in the events' drain's counters. Counted
/// when recorded, not when taken, so a group the budget gives back
/// is counted once, at the drain that sends it.
pub(crate) fn tex_age_group(group: &[QueuedOp], number: u64) {
    // gptuse F2: a recorded group is the layer's sharp time for its
    // handle's content, counted with the mip gap alone too.
    if !group.is_empty() {
        crate::mipgap::note_layer_recorded(group[0].handle);
    }
    if group.is_empty()
        || !crate::perf_flags::mips_drain()
        || !crate::perf_flags::tex_age()
    {
        return;
    }
    let bytes = group.iter().fold(0u64, |sum, q| sum.saturating_add(q.bytes));
    crate::texevents::tex_age_record_subs(
        crate::frame::current().saturating_sub(group[0].frame),
        group[0].ready,
        bytes,
        (group[0].sub > 0).then(|| number.saturating_sub(group[0].sub)),
    );
}

/// Whether any op of `group` writes a texture whose allocation
/// failed and may still cure (`CLANCY_HOSTED_RETRY`): the drain
/// defers the group whole instead of recording without its bytes
/// (the placeholder would then show an empty texture, not cure).
pub(crate) fn group_make_failed(group: &[QueuedOp]) -> bool {
    group.iter().any(|q| match &q.op {
        Op::Upload { into, .. } | Op::GpuUpload { into, .. } | Op::Copy { into, .. } => {
            into.make_failed()
        }
        Op::Shows { hosted, .. } => hosted.make_failed(),
    })
}

/// The oldest group a drain's budget gave back, for
/// `CLANCY_TEX_AGE`'s deferred age beside [`take`]'s.
pub(crate) fn tex_age_deferred_groups(groups: &[Vec<QueuedOp>]) {
    if groups.is_empty()
        || !crate::perf_flags::mips_drain()
        || (!crate::perf_flags::tex_age() && !crate::perf_flags::drain_stats())
    {
        return;
    }
    let now = crate::frame::current();
    let deferred = groups
        .iter()
        .filter_map(|group| group.first())
        .map(|q| now.saturating_sub(q.frame))
        .max()
        .unwrap_or(0);
    crate::texevents::tex_age_deferred(deferred);
    let (mut n, mut bytes) = ([0u64; 2], [0u64; 2]);
    for group in groups {
        if let Some(first) = group.first() {
            let class = first.ready as usize;
            n[class] += 1;
            bytes[class] += group.iter().map(|q| q.bytes).sum::<u64>();
        }
    }
    if crate::perf_flags::tex_age() {
        crate::texevents::tex_age_mips_budget_deferred(n, bytes);
    }
    crate::drain_stats::note_mips_budget_deferred(n.iter().sum(), bytes.iter().sum());
}

/// The record of `handle`, or the premise its use breaks: not of a
/// handle's shape or never handed out ([`UNKNOWN`]), released ([`STALE`]).
fn record(m: &mut Mips, handle: u64) -> Result<&mut Record, usize> {
    record_in(&mut m.slots, handle)
}

/// [`record`], in the handles' slots alone (beside the store).
fn record_in(slots: &mut [Slot], handle: u64) -> Result<&mut Record, usize> {
    let (index, generation) = parts(handle).ok_or(UNKNOWN)?;
    let slot = slots.get_mut(index as usize).ok_or(UNKNOWN)?;
    if generation == 0 {
        return Err(UNKNOWN);
    }
    if slot.generation != generation {
        return Err(STALE);
    }
    slot.record.as_mut().ok_or(STALE)
}

/// Opens a change of `r` to the levels from `first` on, bringing `new`:
/// with the store's texture of its name if it has one (no read), else a
/// texture of its own.
fn open_change(store: &mut Store, r: &mut Record, first: u32, new: (u32, u32)) {
    let shape = crate::texevents::handle_shape(&r.key, first);
    let name = r.range.content.filter(|_| !r.range.cpu_read).map(|c| Name { path: c.path, index: c.index, first });
    let found = match (&shape, name) {
        (Some(_), Some(name)) => store.find(name, &r.key, r.range.texinfo),
        _ => None,
    };
    let (hosted, found, found_hashes) = match found {
        Some((hosted, hashes)) => (Some(hosted), true, hashes),
        None => (shape.as_deref().and_then(Hosted::for_handle), false, None),
    };
    if !found {
        // A texture of its own, not the store's already-made one:
        // given to the early makers now, before its reads land
        // (`CLANCY_EARLY_AT_CREATION`).
        made_ahead_at_creation(&hosted);
    }
    if shape.is_none() {
        premise(PLACE, || {
            format!(
                "the layout library knows no console layout of texinfo {:#x}'s description (class {:#x}): its levels \
                 are not uploaded",
                r.range.texinfo, r.range.class
            )
        });
    }
    let id = r.next_change;
    r.next_change += 1;
    r.target = first;
    r.changes.push_back(Change {
        id,
        first,
        new,
        shape,
        hosted,
        open: 0,
        issued: false,
        done: BTreeSet::new(),
        name,
        found,
        found_hashes,
        hashes: Hashes::new(),
    });
}

/// The levels of `r`'s description.
fn levels_of(r: &Record) -> u32 {
    crate::texevents::handle_shape(&r.key, 0).map_or(0, |s| s.layout().desc.mips)
}

/// A handle for `range`, with a host texture of its levels being filled: the
/// change is open until [`issued`]. Never 0.
pub fn hand_out(range: &Range) -> u64 {
    add(if range.kind == Kind::Whole { HANDED_WHOLE } else { HANDED_IN_PLACE }, 1);
    let key = crate::resource::placed_desc_key(&range.desc);
    if range.content.is_none() && !range.cpu_read {
        let texinfo = range.texinfo;
        premise(KEPT_UNNAMED, || format!("texinfo {texinfo:#x} handed out with no name: its textures are not kept"));
    }
    let mut record = Record {
        range: *range,
        key,
        shown: None,
        shown_name: None,
        shown_whole: false,
        shown_hashes: None,
        target: range.first,
        changes: VecDeque::new(),
        next_change: 0,
        cpu_slices: BTreeMap::new(),
        cpu_image: None,
        loaded: None,
    };
    let mips = levels_of(&record);
    let handle = with_mips(|m| {
        open_change(&mut m.store, &mut record, range.first, (range.first, mips.max(range.first)));
        insert(m, record)
    });
    if let Some(content) = range.content {
        crate::mipgap::note_handle(handle, content.path, content.index);
    }
    handle
}

/// `record` under a handle of its own: [`HANDLE`] (no record's) when every
/// index is in use.
fn insert(m: &mut Mips, record: Record) -> u64 {
    let index = match m.free.pop_front() {
        Some(i) => i,
        None if m.slots.len() < 1 << INDEX_BITS => {
            m.slots.push(Slot { generation: 1, record: None });
            m.slots.len() as u32 - 1
        }
        None => {
            premise(UNKNOWN, || "every handle index is in use: a handle of no record is handed out".into());
            let_go(&mut m.store, &record);
            return HANDLE;
        }
    };
    let slot = &mut m.slots[index as usize];
    slot.record = Some(record);
    handle_of(index, slot.generation)
}

/// The record of a mip handle, or the premise its use breaks ([`record`]'s,
/// or [`OTHER_KIND`] for a loaded handle).
fn mip_record(m: &mut Mips, handle: u64) -> Result<&mut Record, usize> {
    record(m, handle).and_then(|r| if r.loaded.is_some() { Err(OTHER_KIND) } else { Ok(r) })
}

/// `handle`'s record goes and its index is free: a handle used from now on
/// names no record. Its registry entry leaves with it
/// (`crate::texevents::handle_released`, under the handles' lock: a change
/// that completes on a worker finds the record gone, and shows nothing at
/// the handle again).
fn free(m: &mut Mips, handle: u64) {
    let Some((index, _)) = parts(handle) else { return };
    let Some(slot) = m.slots.get_mut(index as usize) else { return };
    slot.record = None;
    slot.generation = slot.generation.wrapping_add(1).max(1);
    m.free.push_back(index);
    crate::texevents::handle_released(handle);
}

/// The in-place handle's level set becomes the levels from `first` on
/// (fewer than it holds: a growth, whose new levels' reads follow; more: a
/// drop, with no read). The change is open until [`issued`]; the handle
/// shows its levels as before until the change is complete. A change may be
/// opened while an earlier one of the handle still waits for its reads: they
/// complete in the order they were opened.
pub fn set_levels(handle: u64, first: u32) {
    with_mips(|m| {
        if let Err(kind) = mip_record(m, handle).map(|_| ()) {
            return premise(kind, || format!("set_levels({handle:#x}, {first})"));
        }
        let Ok(r) = record_in(&mut m.slots, handle) else { return };
        let before = r.target;
        add(if first < before { GROWN } else { SHRUNK }, 1);
        open_change(&mut m.store, r, first, (first, before.max(first)));
    });
}

/// Whether the front end makes the storage reads of the handle's open
/// change: not for one whose texture was found in the store (but with
/// [`kept_check`], which reads it to compare). A handle not known reads, as
/// before ([`read_into`] counts it).
pub fn wants_reads(handle: u64) -> bool {
    with_mips(|m| match mip_record(m, handle) {
        Ok(r) => kept_check() || !r.changes.back().is_some_and(|c| !c.issued && c.found),
        Err(_) => true,
    })
}

/// The front end made no read of `len` bytes for a change answered from
/// the store (counted).
pub fn not_read(len: u64) {
    add(READS_SAVED, 1);
    add(READ_BYTES_SAVED, len);
}

/// The destination of one read of the handle's open change: real memory of
/// `len` bytes, for the bytes the title's memory held from `offset` (from
/// the value of the memory field) on. The title's read is issued with this
/// address; the bytes that land in it are this module's. Never null: for a
/// handle not known, or with no open change, the bytes are dropped when they
/// have landed (counted, said once).
pub fn read_into(handle: u64, offset: u64, len: u64) -> *mut u8 {
    if len == 0 {
        return std::ptr::NonNull::<u8>::dangling().as_ptr();
    }
    add(READS, 1);
    add(READ_BYTES, len);
    // Allocated before the mips' lock is taken: megabytes of it held
    // every other thread's mip call (a hitch of its own). Zeroed, or a
    // pooled block where `CLANCY_MIPS_READ_POOL=1` (`Memory::for_read`).
    let memory = Memory::for_read(len as usize);
    with_mips(move |m| {
        let mut check = None;
        let change = match mip_record(m, handle) {
            Err(kind) => {
                premise(kind, || format!("read_into({handle:#x}, {offset:#x}, {len:#x})"));
                None
            }
            Ok(r) => {
                if offset.saturating_add(len) > r.range.size {
                    let size = r.range.size;
                    premise(PLACE, || {
                        format!("a read {offset:#x}+{len:#x} of handle {handle:#x} runs past its range of {size:#x} bytes")
                    });
                }
                let (key, kind, shifted) = (r.key, r.range.kind, r.range.shifted);
                match r.changes.back_mut().filter(|c| !c.issued) {
                    // A change answered from the store: read only for the
                    // check, which the change does not wait for.
                    Some(c) if c.found => {
                        if let (true, Some(name), Some(shape), Some(hosted)) =
                            (kept_check(), c.name, c.shape.clone(), c.hosted.clone())
                        {
                            check = Some(Box::new(Check {
                                name,
                                key,
                                kind,
                                shifted,
                                first: c.first,
                                new: c.new,
                                shape,
                                hosted,
                                expected: c.found_hashes.clone(),
                            }));
                        } else {
                            premise(KEPT_READ, || {
                                format!("read_into({handle:#x}, {offset:#x}, {len:#x}) of a change answered from the store")
                            });
                        }
                        None
                    }
                    Some(c) => {
                        c.open += 1;
                        Some(c.id)
                    }
                    None => {
                        premise(NO_CHANGE, || format!("read_into({handle:#x}, {offset:#x}, {len:#x}) with no change open"));
                        None
                    }
                }
            }
        };
        let at = memory.at;
        m.buffers.insert(
            at as usize,
            Buffer { handle, change, offset, memory, landed: BTreeMap::new(), covered: 0, failed: false, check },
        );
        BUFFERS.fetch_add(1, Relaxed);
        at
    })
}

/// Every read of the handle's open change has been asked for
/// ([`read_into`]): the change is complete when they have all landed, at
/// once if there is none.
pub fn issued(handle: u64) {
    with_mips(|m| {
        if let Err(kind) = mip_record(m, handle).map(|_| ()) {
            return premise(kind, || format!("issued({handle:#x})"));
        }
        let Ok(r) = record_in(&mut m.slots, handle) else { return };
        match r.changes.iter_mut().rev().find(|c| !c.issued) {
            Some(c) => c.issued = true,
            None => return premise(NO_CHANGE, || format!("issued({handle:#x}) with no change open")),
        }
        advance(&mut m.store, handle, r);
    });
}

/// Whether a read into the handle is still to land (the title's question
/// before it releases or drops: `tex_mip_release_ready_q`,
/// `tex_mip_drop_ready_q` are true when this is false).
pub fn reads_pending(handle: u64) -> bool {
    with_mips(|m| match mip_record(m, handle) {
        Ok(r) => r.changes.iter().any(|c| c.open > 0),
        Err(kind) => {
            premise(kind, || format!("reads_pending({handle:#x})"));
            false
        }
    })
}

/// The handle is the title's no longer. Its texture is freed when no
/// submission in flight can read it and no slot shows it.
pub fn release(handle: u64) {
    with_mips(|m| {
        let pending = match mip_record(m, handle) {
            Ok(r) => r.changes.iter().any(|c| c.open > 0),
            Err(kind) => return premise(kind, || format!("release({handle:#x})")),
        };
        if pending {
            premise(UNLANDED, || format!("handle {handle:#x} released with reads still to land (dropped as they land)"));
        }
        add(RELEASED, 1);
        if let Ok(r) = record_in(&mut m.slots, handle) {
            let_go(&mut m.store, r);
        }
        free(m, handle);
    });
}

/// The store's textures `r` uses (its found changes', the one it shows) are
/// let go: those no other user holds are kept ([`Store::release`]).
fn let_go(store: &mut Store, r: &Record) {
    for c in r.changes.iter().filter(|c| c.found) {
        if let (Some(name), Some(hosted)) = (c.name, &c.hosted) {
            store.release(name, hosted);
        }
    }
    if let (Some(name), Some((_, _, hosted))) = (r.shown_name, &r.shown) {
        store.release(name, hosted);
    }
}

/// The title's view write for a texture whose memory field is a handle: the
/// arguments of the console's device method 0x230 as the title's view writer
/// built them (`resource` the texture's description, `desc` the view's, with
/// the handle where the address was: words 10 and 11), and the slot. The
/// slot is made at the next submission after the texture's copies; a handle
/// with no texture yet, or not known, gets a null slot.
///
/// # Safety
/// `resource` and `desc` are readable for the call; `slot` is a descriptor
/// slot the title owns, or 0.
pub unsafe extern "system" fn view(resource: *const [u32; 14], desc: *const [u32; 16], slot: u64) {
    if resource.is_null() || desc.is_null() {
        premise(UNKNOWN, || "a view of a handle with no description".into());
        return;
    }
    // SAFETY: the caller's descriptions.
    let (resource, desc) = unsafe { (resource.read_unaligned(), desc.read_unaligned()) };
    view_of(&resource, &desc, slot, false);
}

/// [`view`], also for device method 0x230 called with a handle
/// (`via_device`: a view writer the front end does not replace; counted).
pub(crate) fn view_of(resource: &[u32; 14], desc: &[u32; 16], slot: u64, via_device: bool) {
    let _zone = clancy_tracy::zone_fine!("mips: a view of a handle");
    let handle = u64::from(desc[10]) | u64::from(desc[11]) << 32;
    add(if via_device { VIEWS_DEVICE } else { VIEWS }, 1);
    let first = crate::resource::first_mip(desc);
    with_mips(|m| match record(m, handle) {
        Err(kind) => premise(kind, || format!("a view of {handle:#x} at slot {slot:#x}")),
        Ok(r) => {
            if crate::resource::placed_desc_key(resource) != r.key {
                let (texinfo, class) = (r.range.texinfo, r.range.class);
                premise(OTHER_DESC, || {
                    format!(
                        "a view of handle {handle:#x} (texinfo {texinfo:#x}, class {class:#x}) with description \
                         {resource:x?}, not the handle's {:x?}",
                        r.key
                    )
                });
            }
            // Levels below those shown that a change still on its way
            // brings: the title swapped them in before their reads landed.
            if let Some((shown, ..)) = r.shown
                && first < shown
                && r.changes.iter().any(|c| c.first <= first)
            {
                premise(UNLANDED, || {
                    format!("a view of handle {handle:#x} from level {first}, whose reads have not all landed (shown from {shown})")
                });
            }
        }
    });
    if slot != 0 {
        crate::descriptor::write_mip_view(slot, View::Placed(false, *resource, *desc));
    }
}


/// How urgent a mip read is (V3.8 fixtex B): captured where the
/// destination is resolved, the one place that knows the handle and
/// whether it already shows a texture, and carried through
/// DirectStorage to the landing queue. Tier 0 first copy (the
/// placeholder is on screen or on its way), 1 refill of a shown
/// texture, 2 not a mip buffer. No visibility lookup here: that
/// would take the registry+HELD locks per request on the title's
/// enqueue thread; visibility joins where it is already computed
/// in batch (the drains).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TexUrgency {
    pub handle: u64,
    pub first_copy: bool,
    pub bytes: u64,
}

impl TexUrgency {
    pub fn tier(&self) -> u8 {
        if self.first_copy { 0 } else { 1 }
    }
}

/// Where a storage request's destination `[at, at + len)` lies.
pub enum Destination {
    /// In title memory (none of this module's).
    Title,
    /// Inside a transient buffer ([`read_into`]): written there, in the
    /// memory the hold keeps until the request has ended ([`landed`]),
    /// with the read's urgency.
    Buffer(Hold, TexUrgency),
    /// At a handle, or partly inside a buffer: no memory to write (counted,
    /// said once).
    Refused,
}

/// Where the storage queue writes a request's bytes, asked when the request
/// is enqueued and kept with it to its end (`clancy_hle` dstorage
/// `enqueue_request`, `into_destination`, [`landed`]): from then on the
/// request names the memory, so a buffer's memory is held from then on.
pub fn destination(at: usize, len: usize) -> Destination {
    if is_handle(at as u64) {
        premise(OUTSIDE, || format!("a read names {at:#x}+{len:#x}: a handle, as its destination"));
        return Destination::Refused;
    }
    if BUFFERS.load(Relaxed) == 0 {
        return Destination::Title;
    }
    let end = at.saturating_add(len);
    let found = with_mips(|m| {
        let before = m.buffers.range(..=at).next_back().filter(|&(&a, b)| a + b.memory.len > at);
        let after = m.buffers.range(at..end).next().filter(|&(&a, _)| a > at);
        match (before, after) {
            (Some((&a, b)), None) if end <= a + b.memory.len => {
                let urgency = TexUrgency {
                    handle: b.handle,
                    first_copy: record_in(&mut m.slots, b.handle)
                        .map_or(true, |r| r.shown.is_none()),
                    bytes: len as u64,
                };
                Some(Destination::Buffer(
                    Hold { memory: b.memory.clone(), from: at - a, len },
                    urgency,
                ))
            }
            (None, None) => Some(Destination::Title),
            _ => None,
        }
    });
    found.unwrap_or_else(|| {
        premise(OUTSIDE, || format!("a read into {at:#x}+{len:#x} runs past a mip handle's buffer"));
        Destination::Refused
    })
}

/// Adds `[from, to)` to `landed` (a buffer's pieces landed: disjoint ranges,
/// start to end), joined with those it meets or touches: the bytes it adds
/// to those covered, and whether it meets bytes already landed.
fn cover(landed: &mut BTreeMap<usize, usize>, from: usize, to: usize) -> (usize, bool) {
    let joined: Vec<(usize, usize)> =
        landed.range(..=to).rev().take_while(|&(_, &end)| end >= from).map(|(&s, &e)| (s, e)).collect();
    let (mut start, mut end, mut before, mut twice) = (from, to, 0, false);
    for (s, e) in joined {
        landed.remove(&s);
        twice |= s < to && e > from;
        before += e - s;
        start = start.min(s);
        end = end.max(e);
    }
    landed.insert(start, end);
    (end - start - before, twice)
}

/// A storage request into `into` ended, `ok` or failed (`clancy_hle`
/// dstorage, on the worker, before the status entry after it is written).
/// If that lies in a transient buffer, the bytes it names are landed; the
/// buffer whose every byte has then landed is detiled here and its uploads
/// queued, and the changes this completes are completed here. The request's
/// hold on the buffer's memory goes at the end.
pub fn landed(into: Destination, ok: bool) {
    let Destination::Buffer(hold, _) = into else { return };
    if hold.len == 0 {
        return;
    }
    // The buffer, once all its bytes have landed, with what its change
    // needs for the detiling (or, a read for the check, the found texture).
    enum Work {
        Change { id: u64, shape: Arc<Shape>, hosted: Arc<Hosted>, new: (u32, u32), cpu: bool, image: Image, origin: (Kind, bool) },
        Check(Box<Check>, Image),
    }
    type Image = Option<(Option<clancy_formats::texture::Layout>, u32)>;
    let complete = with_mips(|m| {
        // The hold keeps the memory, so no other buffer starts at its
        // address: the entry there, if any, is the hold's buffer. None: every
        // byte of it had landed before, all this request's among them.
        let start = hold.memory.at as usize;
        let (from, len) = (hold.from, hold.len);
        let Some(b) = m.buffers.get_mut(&start) else {
            premise(OUTSIDE, || {
                format!("a request of {len:#x} bytes at {from:#x} of a buffer at {start:#x} landed after all its bytes had")
            });
            return None;
        };
        let size = b.memory.len;
        if from + len > size {
            // (Not by `destination`, which refuses it: its bytes are not
            // counted.)
            let handle = b.handle;
            premise(OUTSIDE, || {
                format!("a request of {len:#x} bytes at {from:#x} of handle {handle:#x}'s buffer of {size:#x} runs past it")
            });
            return None;
        }
        let (added, twice) = cover(&mut b.landed, from, from + len);
        b.covered += added;
        b.failed |= !ok;
        if twice {
            let handle = b.handle;
            premise(OUTSIDE, || {
                format!(
                    "a request of {len:#x} bytes at {from:#x} of handle {handle:#x}'s buffer of {size:#x} brings bytes \
                     that had landed (requests that overlap): counted once"
                )
            });
        }
        if b.covered < size {
            return None;
        }
        let mut b = m.buffers.remove(&start)?;
        BUFFERS.fetch_sub(1, Relaxed);
        let handle = b.handle;
        if b.failed {
            premise(UNLANDED, || format!("a read into handle {handle:#x}'s buffer failed: its levels are not uploaded"));
        }
        // A read for the check alone: compared whether the handle lives or
        // not, with no change to wait for it.
        if let Some(check) = b.check.take() {
            if b.failed {
                return None;
            }
            let image = (check.shifted && check.first > 0).then(|| (shifted_layout(&check.key, check.first), check.first));
            return Some((b, Work::Check(check, image)));
        }
        let Ok(r) = record_in(&mut m.slots, handle) else { return None };
        let id = b.change?;
        let cpu = r.range.cpu_read;
        let origin = (r.range.kind, r.range.shifted);
        let c = r.changes.iter_mut().find(|c| c.id == id)?;
        if let (Some(shape), Some(hosted), false) = (c.shape.clone(), c.hosted.clone(), b.failed) {
            let image = (r.range.shifted && c.first > 0).then(|| (shifted_layout(&r.key, c.first), c.first));
            return Some((b, Work::Change { id, shape, hosted, new: c.new, cpu, image, origin }));
        }
        // (Nothing to detile: the change goes on without it.)
        c.open -= 1;
        advance(&mut m.store, handle, r);
        None
    });
    let Some((b, work)) = complete else { return };
    let handle = b.handle;
    // V4.21 TTV decode stamp: bytes landed, ready to detile
    // (the DS read/inflate/unpack split stays DS_STATS).
    crate::mipgap::note_stage(handle, crate::mipgap::TtvStage::Decode);
    let shifted_image = |image: Image| match image {
        Some((Some(layout), first)) => Some((layout, first)),
        Some((None, first)) => {
            premise(PLACE, || {
                format!(
                    "the layout library knows no console layout of handle {handle:#x}'s description shifted to level \
                     {first}: its read is detiled by the full one"
                )
            });
            None
        }
        None => None,
    };
    // SAFETY: every byte of it has landed.
    let bytes = unsafe { b.memory.bytes() };
    let (id, d, shape, new, origin) = match work {
        Work::Check(check, image) => {
            let image = shifted_image(image);
            let d = detile(&check.shape, &check.hosted, check.new, b.offset, bytes, false, image.as_ref(), DETILED_BYTES, true, false);
            // (Its upload is not queued: the found texture stays as it is.)
            compare(&check, handle, &d.hashes);
            return;
        }
        Work::Change { id, shape, hosted, new, cpu, image, origin } => {
            let image = shifted_image(image);
            let d = detile(&shape, &hosted, new, b.offset, bytes, cpu, image.as_ref(), DETILED_BYTES, kept_check(), true);
            (id, d, shape, new, origin)
        }
    };
    if d.misplaced {
        let (offset, size) = (b.offset, b.memory.len);
        premise(PLACE, || {
            format!(
                "a read {offset:#x}+{size:#x} of handle {handle:#x} does not hold whole the levels {}..{} it brings where \
                 the layout puts them (size {:#x}, slice size {:#x}, {} slices, {:?}, thick {}, {} samples): what it \
                 does not hold whole is not uploaded",
                new.0,
                new.1,
                shape.layout().size,
                shape.layout().slice_size,
                shape.layout().slices,
                shape.layout().desc.dimension,
                shape.layout().thick,
                shape.layout().desc.samples,
            )
        });
    }
    // The buffer goes here, its bytes in upload memory: the map's reference
    // to its memory with it, which the memory outlives while a request still
    // holds it.
    drop(b);
    // V4.21 TTV detile stamp: detile done, uploads about to
    // queue (a GPU detile dispatch itself is recorded later,
    // in the admitted/recorded stages -- declared).
    crate::mipgap::note_stage(handle, crate::mipgap::TtvStage::Detile);
    with_mips(|m| {
        let Ok(r) = record_in(&mut m.slots, handle) else { return };
        // Queued under the handles' lock, before a completion it allows.
        let refill = r.shown.is_some();
        if let Some(upload) = d.upload {
            queue(handle, [upload], refill);
        }
        queue(handle, d.gpu, refill);
        for (slice, image) in d.cpu {
            r.cpu_slices.insert(slice, image);
        }
        if r.range.cpu_read && r.cpu_image.is_none() {
            r.cpu_image = cpu_image_of(r, &shape);
        }
        let Some(c) = r.changes.iter_mut().find(|c| c.id == id) else { return };
        c.done.extend(d.done);
        c.hashes.extend(d.hashes.into_iter().map(|(piece, hash)| (piece, (hash, origin.0, origin.1))));
        c.open -= 1;
        advance(&mut m.store, handle, r);
    });
}

/// `D3D12_TEXTURE_DATA_PLACEMENT_ALIGNMENT`.
const PLACEMENT: u64 = 512;

/// What a buffer's detiling made.
struct Detiled {
    upload: Option<Op>,
    /// Pieces detiled by compute (`CLANCY_GPU_DETILE`), as ops.
    gpu: Vec<Op>,
    /// The upload memory's mapping, from the start of its buffer (the
    /// footprints' offsets are from there): null with no upload.
    base: *const u8,
    /// The pieces detiled, (level, slice).
    done: Vec<(u32, u32)>,
    /// A level the change brings lies partly in the buffer, or none whole.
    misplaced: bool,
    /// Level 0's slices as plain images, for [`cpu_image`].
    cpu: Vec<(u32, Vec<u8>)>,
    /// Asked for ([`kept_check`]): a hash of each piece detiled, (level,
    /// slice).
    hashes: Vec<((u32, u32), u64)>,
}

/// A hash of a piece detiled into upload memory at `data` (its footprint's
/// offset from there): the bytes of its rows, not the rows' padding.
///
/// # Safety
/// `data` holds the footprint.
unsafe fn piece_hash(data: *const u8, f: &D3D12_PLACED_SUBRESOURCE_FOOTPRINT, rows: u32, row_bytes: u64) -> u64 {
    let mut h = blake3::Hasher::new();
    let (rows, pitch) = (rows as usize, f.Footprint.RowPitch as usize);
    for row in 0..f.Footprint.Depth as usize * rows {
        // SAFETY: the caller's.
        h.update(unsafe { std::slice::from_raw_parts(data.add(f.Offset as usize + row * pitch), row_bytes as usize) });
    }
    let bytes = h.finalize();
    u64::from_le_bytes(bytes.as_bytes()[..8].try_into().expect("eight bytes"))
}

/// The console layout of the description `key` shifted to start at level
/// `first`, as the title shifts it (`desc_rewrite_texture_srv_mip_range`
/// 0x144ECC6C6: the width and the height shifted right by `first`, `first`
/// levels fewer).
fn shifted_layout(key: &[u32; 14], first: u32) -> Option<clancy_formats::texture::Layout> {
    let mut k = *key;
    let width = ((u64::from(k[5]) << 32) | u64::from(k[4])) >> (first & 0x3F);
    k[4] = width as u32;
    k[5] = (width >> 32) as u32;
    k[6] >>= first & 0x1F;
    let levels = ((k[7] >> 16) as u16).wrapping_sub(first as u16);
    k[7] = (k[7] & 0xFFFF) | (u32::from(levels) << 16);
    crate::resource::placed_layout(&k)
}

/// Where the layout puts level `level` of slice `slice` in the range's
/// image: `[start, end)`.
fn place(layout: &clancy_formats::texture::Layout, level: u32, slice: u32) -> (u64, u64) {
    let m = &layout.mips[level as usize];
    let start = u64::from(slice) * layout.slice_size + m.offset;
    let extent = match m.tail {
        Some(_) => layout.alignment,
        None => u64::from(m.pitch) * u64::from(m.rows) * u64::from(layout.desc.element_bytes),
    };
    (start, start + extent)
}

/// The subresource of `hosted` (of `shape`) that holds title level `level`
/// of slice `slice`, if it holds it.
fn subresource(shape: &Shape, hosted: &Hosted, level: u32, slice: u32) -> Option<u32> {
    let (base, held) = shape.levels();
    if level < held.max(base) {
        return None;
    }
    let d = hosted.desc();
    let mips = u32::from(d.MipLevels).max(1);
    let slices = if d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D { 1 } else { u32::from(d.DepthOrArraySize).max(1) };
    (level - base < mips && slice < slices).then_some(slice * mips + level - base)
}

/// A small newest-last answer cache (V4.25, factored out
/// of [`footprint`] so its rules are testable): a hit
/// refreshes recency, an insert past `kept` evicts the
/// oldest and says so. Pure.
struct AnswerCache<K, V> {
    entries: Vec<(K, V)>,
}

impl<K: PartialEq, V: Copy> AnswerCache<K, V> {
    const fn new() -> Self {
        Self { entries: Vec::new() }
    }

    fn get(&mut self, key: &K) -> Option<V> {
        let at = self.entries.iter().rposition(|(k, _)| k == key)?;
        let entry = self.entries.remove(at);
        let value = entry.1;
        self.entries.push(entry);
        Some(value)
    }

    /// Insert; true when the oldest entry was evicted.
    fn put(&mut self, key: K, value: V, kept: usize) -> bool {
        let evicted = self.entries.len() >= kept && !self.entries.is_empty();
        if evicted {
            self.entries.remove(0);
        }
        self.entries.push((key, value));
        evicted
    }
}

/// The footprint of subresource `sub` of a texture of description `d`, its
/// rows, the bytes of a row with no padding, and its bytes.
///
/// Answers are cached per thread by description and
/// subresource (layout arithmetic only, no resource or
/// data kept, the same on any device): 32 kept, as
/// before. V4.25 (`CLANCY_TEX_FOOTPRINT_CACHE`): the
/// Jaxe audit found this cache already here, so the cell
/// only widens it to 128, refreshes recency on a hit and
/// counts hits/misses/evictions (`tex footprint v1`)
/// instead of duplicating it. The key is the whole
/// description plus the subresource, checked on every
/// hit; a miss asks D3D12 exactly as before.
fn footprint(d: &D3D12_RESOURCE_DESC, sub: u32) -> Option<(D3D12_PLACED_SUBRESOURCE_FOOTPRINT, u32, u64, u64)> {
    type Answer = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT, u32, u64, u64);
    const KEPT: usize = 32;
    const KEPT_WIDE: usize = 128;
    thread_local! {
        /// This thread's last answers, by description and subresource.
        static ANSWERS: std::cell::RefCell<AnswerCache<(D3D12_RESOURCE_DESC, u32), Answer>> =
            const { std::cell::RefCell::new(AnswerCache::new()) };
    }
    let wide = crate::perf_flags::tex_footprint_cache();
    if wide {
        let known = ANSWERS.with_borrow_mut(|a| a.get(&(*d, sub)));
        if known.is_some() {
            crate::v425::footprint_hit();
            return known;
        }
        crate::v425::footprint_miss();
    } else {
        let known = ANSWERS.with_borrow(|a| {
            a.entries.iter().rev().find(|(key, _)| key.0 == *d && key.1 == sub).map(|e| e.1)
        });
        if known.is_some() {
            return known;
        }
    }
    let host = crate::host::host()?;
    let mut footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
    let (mut rows, mut row_bytes, mut bytes) = (0u32, 0u64, 0u64);
    // SAFETY: outputs for one subresource.
    unsafe {
        host.device.GetCopyableFootprints(
            d,
            sub,
            1,
            0,
            Some(&mut footprint),
            Some(&mut rows),
            Some(&mut row_bytes),
            Some(&mut bytes),
        );
    }
    let answer = (bytes != u64::MAX && bytes > 0).then_some((footprint, rows, row_bytes, bytes));
    if let Some(answer) = answer {
        let kept = if wide { KEPT_WIDE } else { KEPT };
        let evicted = ANSWERS.with_borrow_mut(|a| a.put((*d, sub), answer, kept));
        if wide && evicted {
            crate::v425::footprint_eviction();
        }
    }
    answer
}

/// `layout` with the levels `pieces` names of slice `slice` placed where they
/// lie in a buffer that holds the range's image from `offset`, `len` bytes:
/// one slice of the buffer's size, those levels at their offsets in it (the
/// others at 0, never detiled from it). Its detiling of a level reads the
/// level's bytes where the full layout's would read them in the image.
fn relocated(
    layout: &clancy_formats::texture::Layout,
    slice: u32,
    offset: u64,
    len: u64,
    pieces: &[(u32, u32)],
    shift: u32,
) -> clancy_formats::texture::Layout {
    let mut r = layout.clone();
    r.slices = 1;
    r.slice_size = len;
    r.size = len;
    for (level, m) in r.mips.iter_mut().enumerate() {
        m.offset = if pieces.contains(&(level as u32 + shift, slice)) { place(layout, level as u32, slice).0 - offset } else { 0 };
    }
    r
}

/// Detiles the levels of `new` whose bytes lie whole in a buffer holding the
/// range's image from `offset` (`bytes`) into upload memory, as uploads into
/// `hosted`, of `shape`. A buffer that holds the whole image is detiled by
/// the layout as it is, whatever its kind (a volume's one level set, read
/// whole). A buffer that holds a part of it is cut by the levels' places,
/// for which the layout's slices must be the title's: one after the other,
/// every level of a slice in it (not 3D, thick or several samples).
///
/// `image`: the layout the range's bytes are in and the title level its
/// level 0 is, where that is not the texture's own ([`Range::shifted`]).
/// The bytes detiled are counted in `count`. With `hashes`, each piece
/// detiled is hashed ([`Detiled::hashes`]). With `gpu`, a piece that
/// needs no CPU pointer into the upload memory may be detiled by
/// compute instead (`CLANCY_GPU_DETILE`, [`Detiled::gpu`]).
#[allow(clippy::too_many_arguments)]
fn detile(
    shape: &Shape,
    hosted: &Arc<Hosted>,
    new: (u32, u32),
    offset: u64,
    bytes: &[u8],
    cpu: bool,
    image: Option<&(clancy_formats::texture::Layout, u32)>,
    count: usize,
    hashes: bool,
    gpu: bool,
) -> Detiled {
    let _zone = clancy_tracy::zone!("mips: detile a read");
    let mut d = Detiled {
        upload: None,
        gpu: Vec::new(),
        base: std::ptr::null(),
        done: Vec::new(),
        misplaced: false,
        cpu: Vec::new(),
        hashes: Vec::new(),
    };
    let (layout, shift) = match image {
        Some((layout, shift)) => (layout, *shift),
        None => (shape.layout(), 0),
    };
    let three_d = layout.desc.dimension == clancy_formats::texture::Dimension::Tex3d;
    let len = bytes.len() as u64;
    let end = offset + len;
    let whole = offset == 0 && len >= layout.size;
    if !whole && (layout.thick || three_d || layout.desc.samples != 1) {
        d.misplaced = true;
        return d;
    }
    let slices = if three_d { 1 } else { layout.slices };
    let mut pieces = Vec::new();
    for level in new.0.max(shift)..new.1.min(layout.desc.mips + shift) {
        for slice in 0..slices {
            if whole {
                pieces.push((level, slice));
                continue;
            }
            let (a, b) = place(layout, level - shift, slice);
            if a >= offset && b <= end {
                pieces.push((level, slice));
            } else if a < end && b > offset {
                d.misplaced = true;
            }
        }
    }
    if pieces.is_empty() {
        d.misplaced = true;
        return d;
    }
    // Each piece's footprint in the upload memory, from its start.
    let mut parts = Vec::with_capacity(pieces.len());
    let mut total = 0u64;
    for &(level, slice) in &pieces {
        let Some(sub) = subresource(shape, hosted, level, slice) else {
            d.misplaced = true;
            continue;
        };
        let Some((mut f, rows, row_bytes, n)) = footprint(hosted.desc(), sub) else {
            d.misplaced = true;
            continue;
        };
        total = total.next_multiple_of(PLACEMENT);
        f.Offset = total;
        total += n;
        parts.push((level, slice, sub, f, rows, row_bytes, n));
    }
    if parts.is_empty() {
        return d;
    }
    // Loaded textures retain CPU pointers into their upload buffer. Streamed
    // changes need those pointers only for CPU reads or kept-texture hashes.
    // Every other eligible piece is detiled by compute instead
    // (`CLANCY_GPU_DETILE`); a piece whose GPU preparation declines (flag
    // off, no pass, no scratch) stays here and is detiled by the CPU as
    // before.
    // V3 Sprint 1 (`CLANCY_DETILE_BATCH_SMALL`): the pieces refused
    // only by the small floor form a lot where there are at least
    // four of them and their aggregate reaches the floor in force;
    // a lot piece then prepares with the floor lifted
    // (`prepare_batch_small`, which re-checks the sole refusal).
    // No lot, or a piece that fails to prepare, is the CPU detile
    // below exactly as before. Off, no candidate is computed.
    let batch_small: Vec<bool> = if gpu && !cpu && !hashes && crate::perf_flags::detile_batch_small() {
        let candidates: Vec<Option<u64>> = parts
            .iter()
            .map(|&(level, ..)| crate::detile_gpu::batch_small_bytes(layout, level - shift))
            .collect();
        let pieces = candidates.iter().filter(|c| c.is_some()).count();
        let aggregate: u64 = candidates.iter().flatten().sum();
        if detile_batch_small_lot(pieces, aggregate, crate::detile_gpu::floor_bytes()) {
            add(BATCH_SMALL_LOTS, 1);
            candidates.iter().map(|c| c.is_some()).collect()
        } else {
            Vec::new()
        }
    } else {
        Vec::new()
    };
    let mut cpu_parts = Vec::new();
    for (at, (level, slice, sub, f, rows, row_bytes, n)) in parts.into_iter().enumerate() {
        let in_lot = batch_small.get(at).copied().unwrap_or(false);
        let source = (|| {
            // V4.22 detile bytes: the gates before prepare
            // counted by reason with bytes, behind
            // CLANCY_DETILE_STATS (the detile_bytes cell).
            if !gpu || cpu || hashes {
                crate::detile_gpu::note_pre_gate(
                    if !gpu { 0 } else if cpu { 1 } else { 2 },
                    n,
                );
                return None;
            }
            let m = &layout.mips[(level - shift) as usize];
            if rows != m.height || row_bytes != u64::from(m.width) * u64::from(layout.desc.element_bytes)
                || f.Footprint.Depth != 1
            {
                crate::detile_gpu::note_pre_gate(3, n);
                return None;
            }
            let (start, end) = place(layout, level - shift, slice);
            let start = usize::try_from(start.checked_sub(offset)?).ok()?;
            let end = usize::try_from(end.checked_sub(offset)?).ok()?;
            let Some(source) = bytes.get(start..end) else {
                crate::detile_gpu::note_pre_gate(4, n);
                return None;
            };
            if in_lot {
                crate::detile_gpu::prepare_batch_small(layout, level - shift, source, f, n)
            } else {
                crate::detile_gpu::prepare(layout, level - shift, source, f, n)
            }
        })();
        if let Some(prepared) = source {
            if in_lot {
                add(BATCH_SMALL_PIECES, 1);
            }
            d.done.push((level, slice));
            add(count, u64::from(f.Footprint.RowPitch) * u64::from(rows) * u64::from(f.Footprint.Depth));
            d.gpu.push(Op::GpuUpload { into: hosted.clone(), subresource: sub, prepared });
        } else {
            cpu_parts.push((level, slice, sub, f, rows, row_bytes, n));
        }
    }
    if cpu_parts.is_empty() {
        return d;
    }
    total = 0;
    for p in &mut cpu_parts {
        total = total.next_multiple_of(PLACEMENT);
        p.3.Offset = total;
        total += p.6;
    }
    let Some((buffer, at, data)) = crate::texevents::upload_memory(total) else {
        add(NO_UPLOAD, 1);
        return d;
    };
    let mut copies = Vec::with_capacity(cpu_parts.len());
    let slices: BTreeSet<u32> = cpu_parts.iter().map(|p| p.1).collect();
    for slice in slices {
        // (The title's slice in the layout as it is; the one slice of a
        // relocated one.)
        // Whole reads already use the full layout. Borrow it instead of
        // cloning its mip metadata once per array/cube slice.
        let relocated_layout;
        let (r, in_layout) = if whole {
            (layout, slice)
        } else {
            relocated_layout = relocated(layout, slice, offset, len, &pieces, shift);
            (&relocated_layout, 0)
        };
        let these: Vec<&(u32, u32, u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT, u32, u64, u64)> =
            cpu_parts.iter().filter(|p| p.1 == slice).collect();
        let detile_parts: Vec<crate::texture::Part> = these
            .iter()
            .map(|&&(mip, _, _, footprint, rows, _, _)| crate::texture::Part { mip: mip - shift, slice: in_layout, footprint, rows })
            .collect();
        let gate = detile_gate_pieces(layout, shift, offset, bytes, &these, cpu, hashes);
        let gate_began = gate.as_ref().map(|_| std::time::Instant::now());
        if !crate::texture::detile_into(r, bytes, data, &detile_parts) {
            add(NOT_DETILED, 1);
            continue;
        }
        if let (Some(gate), Some(began)) = (gate, gate_began) {
            detile_gate_record(gate, began.elapsed().as_micros() as u64);
        }
        for &&(level, slice, sub, f, rows, row_bytes, _) in &these {
            d.done.push((level, slice));
            if hashes {
                // SAFETY: the upload memory holds the footprint, written by
                // the detiling just now.
                d.hashes.push(((level, slice), unsafe { piece_hash(data, &f, rows, row_bytes) }));
            }
            add(count, u64::from(f.Footprint.RowPitch) * u64::from(rows) * u64::from(f.Footprint.Depth));
            let mut f = f;
            f.Offset += at;
            copies.push((sub, f));
        }
        // The title's CPU reads level 0: a plain image of it, tight rows.
        if cpu && these.iter().any(|p| p.0 == 0) {
            let m = &layout.mips[0];
            let row_bytes = m.width as usize * layout.desc.element_bytes as usize;
            let mut image = vec![0u8; row_bytes * m.height as usize];
            let slice_bytes = image.len();
            if r.detile(bytes, 0, in_layout, &mut image, row_bytes, slice_bytes).is_ok() {
                d.cpu.push((slice, image));
            }
        }
    }
    if !copies.is_empty() {
        d.upload = Some(Op::Upload { into: hosted.clone(), buffer, copies });
        d.base = data.wrapping_sub(at as usize).cast_const();
    }
    d
}

/// The detile-cache gate (`CLANCY_DETILE_CACHE`, count only; see
/// [`crate::perf_flags::detile_cache`]): per class (0 small, 1 tail)
/// the CPU pieces counted, their repetitions, source bytes and
/// repeated bytes, and their share of the batch's CPU detile
/// microseconds; beside them every CPU batch's microseconds and
/// footprint bytes (the denominator), the hashing microseconds the
/// would-be key cost, and how many pieces found the seen set full.
/// A piece's class is its size/tail among CPU pieces, not the GPU
/// refusal reason (that stays `detile_gpu`'s): the population a
/// cache would serve either way, measured in whatever
/// `CLANCY_GPU_DETILE` state the run has.
static DETILE_GATE_PIECES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static DETILE_GATE_REPEATS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static DETILE_GATE_BYTES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static DETILE_GATE_REPEAT_BYTES: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static DETILE_GATE_US: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
static DETILE_GATE_CPU_US: AtomicU64 = AtomicU64::new(0);
static DETILE_GATE_CPU_BYTES: AtomicU64 = AtomicU64::new(0);
static DETILE_GATE_HASH_US: AtomicU64 = AtomicU64::new(0);
static DETILE_GATE_SEEN_FULL: AtomicU64 = AtomicU64::new(0);
static DETILE_GATE_TOTAL: AtomicU64 = AtomicU64::new(0);
/// The seen set's cap: past it repetitions are undercounted, which
/// the log says (`seen-full`), instead of growing without bound in
/// a long session. 262,144 keys of 32 bytes is a few MiB.
const DETILE_GATE_SEEN_CAP: usize = 262_144;

/// Which gate class a CPU piece of `source_bytes` source bytes is:
/// tail pieces (their source is the tail block) up to 64 KiB, small
/// pieces under 16 KiB outside the tail; anything larger is not
/// what a detile cache would serve and is not counted.
fn detile_gate_class(tail: bool, source_bytes: u64) -> Option<usize> {
    if source_bytes == 0 || source_bytes > 64 << 10 {
        None
    } else if tail {
        Some(1)
    } else if source_bytes < 16 << 10 {
        Some(0)
    } else {
        None
    }
}

/// A piece's share of its batch's detile microseconds, by footprint
/// bytes: the batch detiles in one call, so per-piece time is this
/// proportion, said as such in the log.
fn detile_gate_share(batch_us: u64, piece_bytes: u64, batch_bytes: u64) -> u64 {
    if batch_bytes == 0 {
        0
    } else {
        batch_us.saturating_mul(piece_bytes) / batch_bytes
    }
}

/// One slice batch's gate pieces, keyed before the detile so the
/// hashing cost is the key's own, not the detile's.
struct DetileGateBatch {
    /// (class, would-be key, source bytes, footprint bytes)
    pieces: Vec<(usize, [u8; 32], u64, u64)>,
    /// Every CPU piece of the batch, gate or not, footprint bytes.
    cpu_bytes: u64,
    hash_us: u64,
}

/// The would-be cache key of one gate piece: the source bytes (with
/// their length, so no two sources share a prefix reading) hashed with
/// every field that decides the detiled bytes -- level, rows, row
/// bytes, the footprint's pitch/size/format, the mip's size and padded
/// size, element bytes, block, samples, dimension, swizzle, the layout
/// block and thickness, and the tail place including `z` and whether
/// there is a tail at all (a tail at 0,0,0 is not no tail). Leaving any
/// out counted two different detiles as a repetition (the gate
/// overestimated a cache; as a real cache key it would serve the wrong
/// texture), so the list is whole on purpose.
fn detile_gate_key(
    layout: &clancy_formats::texture::Layout,
    m: &clancy_formats::texture::Mip,
    f: &D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    level: u32,
    rows: u32,
    row_bytes: u64,
    source: &[u8],
) -> [u8; 32] {
    use clancy_formats::texture::Dimension;
    let mut h = blake3::Hasher::new();
    h.update(b"bigbig detile gate v3\0");
    h.update(&(source.len() as u64).to_le_bytes());
    h.update(source);
    let d = &layout.desc;
    for v in [
        u64::from(level),
        u64::from(rows),
        row_bytes,
        u64::from(f.Footprint.RowPitch),
        u64::from(f.Footprint.Width),
        u64::from(f.Footprint.Height),
        u64::from(f.Footprint.Depth),
        u64::from(f.Footprint.Format.0 as u32),
        u64::from(m.width),
        u64::from(m.height),
        u64::from(m.depth),
        u64::from(m.pitch),
        u64::from(m.rows),
        u64::from(m.depth_pitch),
        u64::from(d.element_bytes),
        u64::from(d.block),
        u64::from(d.samples),
        match d.dimension {
            Dimension::Tex1d => 1,
            Dimension::Tex2d => 2,
            Dimension::Tex3d => 3,
        },
        u64::from(d.swizzle.0),
        u64::from(layout.block[0]),
        u64::from(layout.block[1]),
        u64::from(layout.block[2]),
        u64::from(layout.thick),
        u64::from(m.tail.is_some()),
        m.tail.map_or(0, |t| u64::from(t.offset)),
        m.tail.map_or(0, |t| u64::from(t.x)),
        m.tail.map_or(0, |t| u64::from(t.y)),
        m.tail.map_or(0, |t| u64::from(t.z)),
    ] {
        h.update(&v.to_le_bytes());
    }
    *h.finalize().as_bytes()
}

/// The gate pieces of one slice batch (`CLANCY_DETILE_CACHE`), or
/// none with the flag off or a `cpu`/`hashes` batch, which a cache
/// would not serve. The key is [`detile_gate_key`]'s: the same
/// content at another geometry is another entry, as it would be.
#[allow(clippy::too_many_arguments)]
fn detile_gate_pieces(
    layout: &clancy_formats::texture::Layout,
    shift: u32,
    offset: u64,
    bytes: &[u8],
    these: &[&(u32, u32, u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT, u32, u64, u64)],
    cpu: bool,
    hashes: bool,
) -> Option<DetileGateBatch> {
    if cpu || hashes || !crate::perf_flags::detile_cache() {
        return None;
    }
    let began = std::time::Instant::now();
    let mut pieces = Vec::new();
    let mut cpu_bytes = 0u64;
    for &&(level, slice, _, f, rows, row_bytes, n) in these {
        cpu_bytes += n;
        let Some(level) = level.checked_sub(shift) else { continue };
        let Some(m) = layout.mips.get(level as usize) else { continue };
        let (start, end) = place(layout, level, slice);
        let at = |v: u64| v.checked_sub(offset).and_then(|v| usize::try_from(v).ok());
        let (Some(start), Some(end)) = (at(start), at(end)) else { continue };
        let Some(source) = bytes.get(start..end) else { continue };
        let Some(class) = detile_gate_class(m.tail.is_some(), source.len() as u64) else {
            continue;
        };
        let key = detile_gate_key(layout, m, &f, level, rows, row_bytes, source);
        pieces.push((class, key, source.len() as u64, n));
    }
    Some(DetileGateBatch {
        pieces,
        cpu_bytes,
        hash_us: began.elapsed().as_micros() as u64,
    })
}

/// Counts one detiled batch in the gate (`CLANCY_DETILE_CACHE`):
/// repetitions against every key seen this run, and the totals in
/// the log every 1,000 gate pieces. The seen lock is held only to
/// count, never over the hashing or the detile.
fn detile_gate_record(batch: DetileGateBatch, detile_us: u64) {
    DETILE_GATE_CPU_US.fetch_add(detile_us, Relaxed);
    DETILE_GATE_CPU_BYTES.fetch_add(batch.cpu_bytes, Relaxed);
    DETILE_GATE_HASH_US.fetch_add(batch.hash_us, Relaxed);
    if batch.pieces.is_empty() {
        return;
    }
    static SEEN: std::sync::OnceLock<Mutex<std::collections::HashSet<[u8; 32]>>> =
        std::sync::OnceLock::new();
    let seen_len = {
        let mut seen = SEEN
            .get_or_init(Default::default)
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for (class, key, source_bytes, n) in &batch.pieces {
            DETILE_GATE_PIECES[*class].fetch_add(1, Relaxed);
            DETILE_GATE_BYTES[*class].fetch_add(*source_bytes, Relaxed);
            DETILE_GATE_US[*class]
                .fetch_add(detile_gate_share(detile_us, *n, batch.cpu_bytes), Relaxed);
            if seen.contains(key) {
                DETILE_GATE_REPEATS[*class].fetch_add(1, Relaxed);
                DETILE_GATE_REPEAT_BYTES[*class].fetch_add(*source_bytes, Relaxed);
            } else if seen.len() < DETILE_GATE_SEEN_CAP {
                seen.insert(*key);
            } else {
                DETILE_GATE_SEEN_FULL.fetch_add(1, Relaxed);
            }
        }
        seen.len()
    };
    let total = DETILE_GATE_TOTAL.fetch_add(batch.pieces.len() as u64, Relaxed);
    if total / 1000 == (total + batch.pieces.len() as u64) / 1000 {
        return;
    }
    let load = |a: &[AtomicU64; 2]| a.each_ref().map(|s| s.load(Relaxed));
    let pieces = load(&DETILE_GATE_PIECES);
    let repeats = load(&DETILE_GATE_REPEATS);
    let bytes = load(&DETILE_GATE_BYTES);
    let repeat_bytes = load(&DETILE_GATE_REPEAT_BYTES);
    let us = load(&DETILE_GATE_US);
    let share = |c: usize| {
        if bytes[c] > 0 {
            repeat_bytes[c] as f64 * 100.0 / bytes[c] as f64
        } else {
            0.0
        }
    };
    tracing::info!(
        "detile cache gate (CLANCY_DETILE_CACHE, count only): small {} pieces, {} repeats, {:.2} MiB source, {:.1}% repeated bytes, {} us detile share; tail {} pieces, {} repeats, {:.2} MiB source, {:.1}% repeated bytes, {} us detile share; all CPU detile {} us / {:.2} MiB footprint; key hashing {} us; seen {seen_len} keys, seen-full {}",
        pieces[0],
        repeats[0],
        bytes[0] as f64 / 1048576.0,
        share(0),
        us[0],
        pieces[1],
        repeats[1],
        bytes[1] as f64 / 1048576.0,
        share(1),
        us[1],
        DETILE_GATE_CPU_US.load(Relaxed),
        DETILE_GATE_CPU_BYTES.load(Relaxed) as f64 / 1048576.0,
        DETILE_GATE_HASH_US.load(Relaxed),
        DETILE_GATE_SEEN_FULL.load(Relaxed),
    );
}

/// The plain image of level 0 of `r` (of `shape`'s layout), once each of its
/// slices was detiled.
fn cpu_image_of(r: &mut Record, shape: &Shape) -> Option<CpuImage> {
    let layout = shape.layout();
    if (r.cpu_slices.len() as u32) < layout.slices {
        return None;
    }
    let m = layout.mips.first()?;
    let slices = std::mem::take(&mut r.cpu_slices);
    let bytes: Vec<u8> = slices.into_values().flatten().collect();
    Some(CpuImage {
        bytes: bytes.into(),
        width: layout.desc.width,
        height: layout.desc.height,
        depth: layout.slices,
        row_bytes: m.width * layout.desc.element_bytes,
        rows: m.height,
    })
}

/// Completes `r`'s changes that are complete, oldest first: each only once
/// the one before it is.
fn advance(store: &mut Store, handle: u64, r: &mut Record) {
    while r.changes.front().is_some_and(|c| c.issued && c.open == 0) {
        let Some(c) = r.changes.pop_front() else { break };
        complete(store, handle, r, c);
    }
}

/// The change `c` of `handle` is complete: the levels it keeps are copied on
/// the card from the texture the handle shows into its own, which the
/// handle shows from now on, and the drain makes the slots showing the
/// handle again after those copies. Its texture enters the store if it
/// holds every piece of its levels; the texture shown before is let go
/// ([`Store::release`]). A change found in the store shows its texture with
/// no copy (module comment, "Kept textures": the order).
fn complete(store: &mut Store, handle: u64, r: &mut Record, c: Change) {
    let (Some(shape), Some(hosted)) = (c.shape, c.hosted) else { return };
    if c.found {
        let Some(name) = c.name else { return };
        // The texture it shows already: the change's hold is let go.
        if r.shown.as_ref().is_some_and(|(_, _, h)| Arc::ptr_eq(h, &hosted)) {
            store.release(name, &hosted);
            return;
        }
        exchange(handle, r, c.first, shape.clone(), hosted.clone(), Vec::new());
        if let (Some(old_name), Some((_, _, old))) = (r.shown_name, &r.shown) {
            store.release(old_name, old);
        }
        r.shown = Some((c.first, shape, hosted));
        (r.shown_name, r.shown_whole, r.shown_hashes) = (Some(name), true, c.found_hashes);
        return;
    }
    let layout = shape.layout();
    let slices = if layout.desc.dimension == clancy_formats::texture::Dimension::Tex3d { 1 } else { layout.slices };
    let missing = (c.new.0..c.new.1.min(layout.desc.mips))
        .flat_map(|level| (0..slices).map(move |slice| (level, slice)))
        .filter(|p| !c.done.contains(p))
        .count();
    if missing > 0 {
        premise(PLACE, || {
            format!(
                "handle {handle:#x}: {missing} of the (level, slice) pieces of levels {}..{} it brings were in no read \
                 whole: not uploaded",
                c.new.0, c.new.1
            )
        });
    }
    // The levels it holds already, with nothing brought: no change.
    if c.new.0 == c.new.1 && r.shown.as_ref().is_some_and(|(first, ..)| *first == c.first) {
        return;
    }
    // Whether it will hold every piece of its levels, and their hashes.
    let mut whole = missing == 0;
    let mut hashes = c.hashes;
    let mut ops = Vec::new();
    let kept: Vec<u32> = (c.first..layout.desc.mips).filter(|l| !(c.new.0..c.new.1).contains(l)).collect();
    if !kept.is_empty() {
        match &r.shown {
            Some((_, old_shape, old)) => {
                whole &= r.shown_whole;
                let mut subresources = Vec::new();
                let mut lacking = 0;
                let mut bytes = 0;
                for &level in &kept {
                    for slice in 0..slices {
                        match (subresource(old_shape, old, level, slice), subresource(&shape, &hosted, level, slice)) {
                            (Some(from), Some(to)) => {
                                subresources.push((from, to));
                                bytes += footprint(hosted.desc(), to).map_or(0, |f| f.3);
                                if let Some(&h) = r.shown_hashes.as_ref().and_then(|h| h.get(&(level, slice))) {
                                    hashes.insert((level, slice), h);
                                }
                            }
                            _ => lacking += 1,
                        }
                    }
                }
                if lacking > 0 {
                    whole = false;
                    premise(PLACE, || format!("handle {handle:#x}: {lacking} pieces of the levels it keeps are not in its texture"));
                }
                add(CARD_COPIES, subresources.len() as u64);
                add(CARD_BYTES, bytes);
                if !subresources.is_empty() {
                    ops.push(Op::Copy { from: old.clone(), into: hosted.clone(), subresources });
                }
            }
            None => {
                whole = false;
                premise(PLACE, || {
                    format!("handle {handle:#x} keeps levels {kept:?} it never held (its first change brought none): not uploaded")
                });
            }
        }
    }
    exchange(handle, r, c.first, shape.clone(), hosted.clone(), ops);
    let hashes = kept_check().then(|| Arc::new(hashes));
    let indexed = match c.name {
        Some(name) if whole => store.enter(name, r.key, &hosted, hashes.clone()).then_some(name),
        _ => None,
    };
    if let (Some(old_name), Some((_, _, old))) = (r.shown_name, &r.shown) {
        store.release(old_name, old);
    }
    r.shown = Some((c.first, shape, hosted));
    (r.shown_name, r.shown_whole, r.shown_hashes) = (indexed, whole, hashes);
}

/// `hosted` (of `shape`, from title level `first`) is `handle`'s texture
/// from now on, after `ops`: the registry's entry and the ops under the
/// queue's lock, so a drain takes both or neither (its making of the
/// handle's slots finds the new entry). A texture no drain has sent waits
/// behind the handle's entry until the drain that takes these ops has
/// sent them (`crate::texevents::handle_shows`, `handle_sent`): that drain
/// finds it waiting, as the registry has it before the ops are queued.
fn exchange(handle: u64, r: &Record, first: u32, shape: Arc<Shape>, hosted: Arc<Hosted>, mut ops: Vec<Op>) {
    ops.push(Op::Shows { handle, hosted: hosted.clone() });
    add(EXCHANGED, 1);
    // Early making and the drain metadata before the queue's lock;
    // the entry and the ops under it together, as before.
    made_ahead_ops_at_creation(&ops);
    let stamped = queued_ops(handle, ops, r.shown.is_some());
    let mut queued = OPS.lock().unwrap_or_else(|e| e.into_inner());
    crate::texevents::handle_shows(handle, r.key, first, shape, hosted);
    queued.extend(stamped);
}

/// A plain image of a texture's level ([`cpu_image`]: level 0;
/// [`level_image`]: the level asked for): tight rows (of blocks for a
/// block-compressed format), slices in order.
#[derive(Clone, Debug)]
pub struct CpuImage {
    pub bytes: std::sync::Arc<[u8]>,
    /// The level's width and height in texels, and its depth (a volume's)
    /// or slices.
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    /// The bytes of one row (of blocks) in `bytes`, and the rows of a slice.
    pub row_bytes: u32,
    pub rows: u32,
}

/// The plain image of level 0 kept for a handle handed out with
/// [`Range::cpu_read`]; none while level 0 has not been detiled for it.
pub fn cpu_image(handle: u64) -> Option<CpuImage> {
    with_mips(|m| match mip_record(m, handle) {
        Ok(r) => r.cpu_image.clone(),
        Err(kind) => {
            premise(kind, || format!("cpu_image({handle:#x})"));
            None
        }
    })
}

// ---------------------------------------------------------------------------
// Kept textures (module comment).

/// Frames after a drop when its bytes are taken to be free space of the
/// heaps by the allocator's own count: the slots that showed the texture keep it for up to
/// `crate::texevents`' two frames of linger, and its memory goes when the
/// submissions running at the drop have finished (`crate::host::retire`).
const GOING_FRAMES: u64 = 3;

/// A texture of the store.
struct Stored {
    hosted: Arc<Hosted>,
    /// The description it is of: a name found with another is not taken.
    key: [u32; 14],
    /// The handles that show it and the open changes that took it; none:
    /// kept, at `since` in [`Store::kept`], of `bytes`.
    users: u32,
    since: u64,
    bytes: u64,
    /// V3 Sprint 1 (`CLANCY_KEPT_LRU2`): kept hits so far, the frame
    /// the current shown spell began, and the kept segment it sits
    /// in while kept (0 probation, 1 protected; always 0 with the
    /// flag off, which is the plain order).
    hits: u32,
    shown_since: u64,
    segment: u8,
    /// V4.22 route protection (`CLANCY_ROUTE_WARM`): kept in
    /// the protected segment because the route index named
    /// it, within half the limit. Counted apart so the
    /// budget is exact; pressure still drops it by the
    /// segment rule (preference, never a pin).
    route_protected: bool,
    /// With [`kept_check`]: its pieces' hashes.
    hashes: Option<Arc<Hashes>>,
}

/// Every complete mip texture on the card by its name (module comment,
/// "Kept textures"). Under the handles' lock.
#[derive(Default)]
struct Store {
    by_name: HashMap<Name, Stored>,
    /// The kept side, least recently kept first: by segment then
    /// when, the name (`CLANCY_KEPT_LRU2`; segment always 0 with
    /// the flag off, so the order is then by when alone, as before).
    kept: BTreeMap<(u8, u64), Name>,
    tick: u64,
    kept_bytes: u64,
    /// Kept bytes in the protected segment (segment 1).
    protected_bytes: u64,
    /// Of those, route-protected bytes (V4.22 budget).
    route_protected_bytes: u64,
    /// Bytes dropped that the system may count still: submissions started
    /// and the frame at the drop, the bytes.
    going: VecDeque<(u64, u64, u64)>,
    /// The frame of the last look at the card's memory ([`Store::trim`]).
    looked: Option<u64>,
    /// The kept-side ceiling at that look (zero without a budget).
    limit: u64,
    /// Last VRAM pressure zone logged (MEM-01 governor shadow).
    gov_zone: u8,
    /// V3.8 governor: consecutive looks in zone >= 2, and the frame
    /// of the last shed (hysteresis + cooldown against thrash).
    gov_streak: u32,
    gov_last_shed_frame: u64,
    /// Minimum streamed-heap free seen since the last governor log
    /// (shadow counter for a future zone input; V3.8 does not act
    /// on it -- cap+drop+zone in one version would kill attribution).
    gov_streamed_free_min: u64,
    /// Kept drops deferred past the MIPS lock (V4.08
    /// `CLANCY_KEPT_TRIM_OUTSIDE`): accounting is done when
    /// they land here; the `Arc` release runs in `with_mips`
    /// after the lock falls. Always empty with the flag off.
    pending_drops: Vec<Stored>,
    /// Last kept ceiling logged, so the effective limit is said
    /// once per change, not the raw cap (STR-04).
    logged_limit: u64,
}

impl Store {
    /// The texture of `name` for a change of a handle of description `key`
    /// (texinfo `texinfo`, for the premise), now one of its users, with its
    /// hashes; none: not on the card (counted).
    fn find(&mut self, name: Name, key: &[u32; 14], texinfo: usize) -> Option<(Arc<Hosted>, Option<Arc<Hashes>>)> {
        let Some(s) = self.by_name.get_mut(&name) else {
            add(NOT_FOUND, 1);
            return None;
        };
        if s.key != *key {
            let other = s.key;
            premise(KEPT_OTHER_DESC, || {
                format!("{name:?} (texinfo {texinfo:#x}) asked for with description {key:x?}; the store's is of {other:x?}")
            });
            add(NOT_FOUND, 1);
            return None;
        }
        if s.hosted.unmade() {
            add(NOT_FOUND, 1);
            return None;
        }
        if s.users == 0 {
            self.kept.remove(&(s.segment, s.since));
            self.kept_bytes = self.kept_bytes.saturating_sub(s.bytes);
            if s.segment == 1 {
                self.protected_bytes = self.protected_bytes.saturating_sub(s.bytes);
            }
            if s.route_protected {
                self.route_protected_bytes =
                    self.route_protected_bytes.saturating_sub(s.bytes);
                s.route_protected = false;
            }
            crate::route::note_hit((name.path, name.index, name.first), s.bytes);
            s.segment = 0;
            if crate::perf_flags::kept_lru2() {
                s.hits = s.hits.saturating_add(1);
                s.shown_since = crate::frame::current();
            }
            add(FROM_KEPT, 1);
        } else {
            add(FROM_SHOWN, 1);
        }
        s.users += 1;
        Some((s.hosted.clone(), s.hashes.clone()))
    }

    /// `hosted`, a complete texture of `name` that a handle shows from now
    /// on, made by a change that was not found: the store's, with that
    /// handle its user, unless a texture of the name has users already (it
    /// was read again while another was on its way: shown, not indexed). A
    /// kept one of the name is dropped for it.
    fn enter(&mut self, name: Name, key: [u32; 14], hosted: &Arc<Hosted>, hashes: Option<Arc<Hashes>>) -> bool {
        if let Some(s) = self.by_name.get(&name) {
            if s.users > 0 {
                add(NOT_INDEXED, 1);
                return false;
            }
            self.kept.remove(&(s.segment, s.since));
            self.kept_bytes = self.kept_bytes.saturating_sub(s.bytes);
            if s.segment == 1 {
                self.protected_bytes = self.protected_bytes.saturating_sub(s.bytes);
            }
            if s.route_protected {
                self.route_protected_bytes =
                    self.route_protected_bytes.saturating_sub(s.bytes);
            }
            crate::route::note_left_kept((name.path, name.index, name.first), s.bytes);
            if Arc::strong_count(&s.hosted) > 1 {
                crate::cardmem::add(crate::cardmem::KEPT_DROPPED_PINNED, 1);
                crate::cardmem::add(crate::cardmem::KEPT_DROPPED_PINNED_BYTES, s.bytes);
            }
            add(SUPERSEDED, 1);
        }
        let shown_since = if crate::perf_flags::kept_lru2() { crate::frame::current() } else { 0 };
        self.by_name.insert(
            name,
            Stored { hosted: hosted.clone(), key, users: 1, since: 0, bytes: 0, hits: 0, shown_since, segment: 0, route_protected: false, hashes },
        );
        true
    }

    /// One user of `name`'s texture `hosted` lets it go (a handle released,
    /// another texture shown in its place, a found change discarded). With
    /// none left it is kept, if the host made it; else it leaves the store.
    fn release(&mut self, name: Name, hosted: &Arc<Hosted>) {
        let Some(s) = self.by_name.get_mut(&name).filter(|s| Arc::ptr_eq(&s.hosted, hosted)) else { return };
        s.users = s.users.saturating_sub(1);
        if s.users > 0 {
            return;
        }
        let Some(bytes) = s.hosted.bytes() else {
            self.by_name.remove(&name);
            return;
        };
        self.tick += 1;
        let lru2 = crate::perf_flags::kept_lru2();
        let shown_frames = if lru2 {
            crate::frame::current().saturating_sub(s.shown_since)
        } else {
            0
        };
        s.segment = lru2_segment(lru2, s.hits, shown_frames);
        // V4.22 route warm: a route name enters protected
        // within half the limit of route-protected bytes;
        // past the budget, or warm/index off, the plain
        // segment above stands. The index notes every kept
        // name either way (counting only while warm is off).
        s.route_protected = crate::route::warm_on()
            && crate::route::is_route((name.path, name.index, name.first))
            && crate::route::protection_fits(
                self.route_protected_bytes,
                bytes,
                self.limit.max(kept_cap().unwrap_or(0)),
            );
        if s.route_protected {
            s.segment = 1;
            self.route_protected_bytes += bytes;
        }
        (s.since, s.bytes) = (self.tick, bytes);
        self.kept.insert((s.segment, self.tick), name);
        self.kept_bytes += bytes;
        crate::route::note_kept((name.path, name.index, name.first), bytes);
        if s.segment == 1 {
            self.protected_bytes += bytes;
            add(KEPT_PROTECTED, 1);
        }
        add(KEPT_ENTERED, 1);
        self.trim();
    }

    /// Drops kept textures, least recently kept first, until the host
    /// textures' heaps have the free space the card's budget asks for
    /// (module comment, "The limit"; the bytes dropped whose textures may
    /// not have gone yet count as free). With no budget reported, nothing
    /// is kept. The card is queried once a frame. The ceiling is enforced
    /// at every keep because a frame can release tens of textures.
    fn trim(&mut self) {
        if self.kept.is_empty() {
            return;
        }
        let frame = crate::frame::current();
        if self.looked == Some(frame) {
            self.trim_to_limit(frame);
            return;
        }
        self.looked = Some(frame);
        let finished = crate::host::finished();
        self.going.retain(|&(started, at, _)| finished < started || frame < at + GOING_FRAMES);
        let Some(f) = crate::cardmem::figures() else {
            premise(KEPT_NO_BUDGET, || {
                "the system reports no budget for the card's memory: nothing is kept, or up to CLANCY_KEPT_MIPS_MB if set"
                    .into()
            });
            self.limit = kept_limit_with_auto(None, kept_cap(), crate::perf_flags::kept_auto());
            self.trim_to_limit(frame);
            return;
        };
        self.limit = quantize_kept_limit(
            kept_limit_with_auto(Some(f.target()), kept_cap(), crate::perf_flags::kept_auto()),
            self.limit,
        );
        // impl322-motor: the 8 GB saving form caps the ceiling only
        // under pressure on an 8 GB-class card (CLANCY_VRAM_SAVING,
        // OFF); applied after the quantize so the cap really holds.
        let saving = crate::motor322::vram_saving_limit(
            self.limit,
            f.budget,
            f.used,
            crate::perf_flags::vram_saving(),
            crate::perf_flags::vram_saving_target_pct(),
        );
        crate::motor322::note_vram_saving(saving);
        crate::impl401::note_vram_guard(f.used, f.budget);
        self.limit = saving.limit;
        self.trim_to_limit(frame);
        // STR-04 + V3.8: say the effective ceiling and its source.
        // With a cap set the source is the cap, whatever kept-auto
        // says; `effective_mb=2048 source=cap` is the V3.8 check.
        if self.logged_limit != self.limit {
            self.logged_limit = self.limit;
            let source = if saving.active {
                "vram-saving"
            } else if kept_cap().is_some() {
                "cap"
            } else if crate::perf_flags::kept_auto() {
                "auto"
            } else {
                "target"
            };
            tracing::info!(
                effective_mb = self.limit >> 20,
                source,
                cap_mb = kept_cap().map_or(0, |c| c >> 20),
                kept_auto = crate::perf_flags::kept_auto(),
                kept_mb = self.kept_bytes >> 20,
                "kept mip levels: effective ceiling"
            );
        }
        // MEM-01 governor, V3.8 proportional: shadow (default) logs
        // zone changes and what it would shed, acting on nothing;
        // enforce (opt-in) sheds releasable kept bytes toward 75%
        // of the limit in zone 2 (128 MiB/look) and 50% in zone 3
        // (256 MiB/look), only after 2 consecutive looks there and
        // at most once per 30 frames, so a persistent red zone does
        // not thrash re-reads. The cap is measured first (A/B
        // ladder): enforce is never on by default or by preset.
        let governor = crate::perf_flags::vram_governor();
        if governor > 0 {
            let zone = crate::cardmem::pressure_zone(f.used, f.budget, f.shared);
            if let Some([heaps, taken]) = crate::texheap::bytes() {
                let free = heaps.saturating_sub(taken);
                if self.gov_streamed_free_min == 0 || free < self.gov_streamed_free_min {
                    self.gov_streamed_free_min = free;
                }
            }
            self.gov_streak = if zone >= 2 { self.gov_streak + 1 } else { 0 };
            crate::queues::ram_governor(
                zone, self.gov_streak, 0, 0,
                self.kept_bytes, self.limit, 0, 0, 0,
            );
            if zone != self.gov_zone {
                tracing::info!(
                    zone,
                    used_mb = f.used >> 20,
                    budget_mb = f.budget >> 20,
                    shared_mb = f.shared >> 20,
                    kept_mb = self.kept_bytes >> 20,
                    streamed_free_min_mb = self.gov_streamed_free_min >> 20,
                    enforce = governor == 2,
                    "VRAM governor: pressure zone changed (CLANCY_VRAM_GOVERNOR)"
                );
                self.gov_zone = zone;
                self.gov_streamed_free_min = 0;
            }
            let frames_since = frame.saturating_sub(self.gov_last_shed_frame);
            if let Some((target, max_shed)) =
                governor_shed(zone, self.gov_streak, frames_since, self.limit, self.kept_bytes)
            {
                // V4.22: while the pressure governor enforces
                // (level 1), this governor stays shadow: the
                // plan already names the kept shed, and two
                // enforcers would shed twice.
                if governor == 2 && crate::perf_flags::pressure_governor() != 2 {
                    let kept_before = self.kept_bytes;
                    let (mut shed, mut dropped, mut pinned) = (0u64, 0usize, 0u64);
                    while self.kept_bytes > target && shed < max_shed {
                        if dropped >= TRIM_MAX_ENTRIES {
                            crate::cardmem::add(crate::cardmem::KEPT_TRIM_CAPPED, 1);
                            crate::queues::ram_governor(u8::MAX, 0, 0, 0, self.kept_bytes, self.limit, 0, 0, 1);
                            break;
                        }
                        let Some(d) = self.drop_oldest(frame) else { break };
                        dropped += 1;
                        shed += d.releasable;
                        if d.releasable == 0 {
                            pinned += d.bytes;
                        }
                    }
                    if dropped > 0 {
                        crate::queues::ram_governor(
                            zone, self.gov_streak, 0, shed,
                            self.kept_bytes, self.limit, pinned, shed, 0,
                        );
                        self.gov_last_shed_frame = frame;
                        tracing::info!(
                            zone,
                            streak = self.gov_streak,
                            shed_releasable_mb = shed >> 20,
                            dropped_pinned_mb = pinned >> 20,
                            kept_before_mb = kept_before >> 20,
                            kept_mb = self.kept_bytes >> 20,
                            "VRAM governor: shed kept textures (enforce)"
                        );
                    }
                } else if self.gov_streak == 2 {
                    // Shadow: say once per streak what enforce would
                    // shed, so the ladder step is decidable.
                    let would = self.kept_bytes.saturating_sub(target).min(max_shed);
                    crate::queues::ram_governor(
                        zone, self.gov_streak, would, 0,
                        self.kept_bytes, self.limit, 0, 0, 0,
                    );
                    tracing::info!(
                        zone,
                        would_shed_mb = would >> 20,
                        kept_mb = self.kept_bytes >> 20,
                        limit_mb = self.limit >> 20,
                        "VRAM governor: shadow, enforce would shed (CLANCY_VRAM_GOVERNOR)"
                    );
                }
            }
        }
        // V4.22 pressure plan at the same look: computed and
        // published here, where figures/kept/frame are in
        // hand once a frame. Shadow sheds nothing new;
        // enforce acts only at level 1 in the sweeps.
        if crate::perf_flags::pressure_governor() > 0 {
            let zone = crate::cardmem::pressure_zone(f.used, f.budget, f.shared);
            let [pinned, releasable, upload_idle, shadow_held, pager_streak] =
                crate::queues::ram_plan_inputs();
            if let Some((from, to)) = crate::cardmem::pressure_look(
                zone,
                self.kept_bytes,
                self.limit,
                pinned,
                releasable,
                upload_idle,
                shadow_held,
                pager_streak,
                frame,
            ) {
                tracing::info!(
                    from,
                    to,
                    zone,
                    used_mb = f.used >> 20,
                    budget_mb = f.budget >> 20,
                    shared_mb = f.shared >> 20,
                    kept_mb = self.kept_bytes >> 20,
                    "pressure governor: plan level changed (CLANCY_PRESSURE_GOVERNOR)"
                );
            }
        }
        let going: u64 = self.going.iter().map(|g| g.2).sum();
        let asked = f.used.saturating_add(f.reserve()).saturating_sub(f.target());
        if asked == 0 {
            return;
        }
        let Some([heaps, taken]) = crate::texheap::bytes() else { return };
        let mut free = heaps.saturating_sub(taken) + going;
        // V3.8: only releasable bytes count as freed, and the look
        // is work-bounded (the rest goes next frame; trim runs per
        // submission, there is a next look).
        let (mut dropped, mut counted) = (0usize, 0u64);
        while free < asked {
            if dropped >= TRIM_MAX_ENTRIES || counted >= TRIM_MAX_COUNTED {
                crate::cardmem::add(crate::cardmem::KEPT_TRIM_CAPPED, 1);
                            crate::queues::ram_governor(u8::MAX, 0, 0, 0, self.kept_bytes, self.limit, 0, 0, 1);
                break;
            }
            let Some(d) = self.drop_oldest(frame) else { break };
            dropped += 1;
            counted += d.bytes;
            free += d.releasable;
        }
    }

    fn trim_to_limit(&mut self, frame: u64) {
        // V4.08: with CLANCY_KEPT_TRIM_OUTSIDE the limit trim
        // gains the pressure trim's per-look work cap (the rest
        // goes next look; trim runs per submission/release).
        // Off: the unbounded loop, as before.
        let capped = crate::perf_flags::kept_trim_outside();
        let (mut dropped, mut counted) = (0usize, 0u64);
        while self.limit == 0 || self.kept_bytes > self.limit {
            if capped && trim_cap_reached(dropped, counted) {
                crate::cardmem::add(crate::cardmem::KEPT_TRIM_CAPPED, 1);
                            crate::queues::ram_governor(u8::MAX, 0, 0, 0, self.kept_bytes, self.limit, 0, 0, 1);
                break;
            }
            let Some(d) = self.drop_oldest(frame) else { break };
            dropped += 1;
            counted += d.bytes;
        }
    }

    /// The least recently kept texture leaves the store (counted):
    /// its bytes and how many of them the drop actually frees
    /// (V3.8 [`Dropped`]), none with nothing kept. Within the
    /// chosen segment the oldest releasable of the first
    /// [`DROP_SCAN`] candidates goes first, so the drop budget is
    /// not spent on pinned textures when a freeable one sits just
    /// behind them; a fully pinned window drops the oldest, as
    /// before.
    fn drop_oldest(&mut self, frame: u64) -> Option<Dropped> {
        // Probation first; protected only where probation is empty
        // or protected has passed its share of the limit
        // (`lru2_drop_segment`). With the flag off every entry is
        // probation and this is the old pop_first order.
        let first_segment = self.kept.first_key_value().map(|(&(segment, _), _)| segment)?;
        let segment = lru2_drop_segment(
            crate::perf_flags::kept_lru2() || crate::route::warm_on(),
            first_segment,
            self.protected_bytes,
            self.limit,
        );
        let candidates: Vec<((u8, u64), bool)> = self
            .kept
            .range((segment, 0)..)
            .take_while(|&((seg, _), _)| *seg == segment)
            .take(DROP_SCAN)
            .map(|(&key, name)| {
                let releasable = self
                    .by_name
                    .get(name)
                    .is_some_and(|s| Arc::strong_count(&s.hosted) == 1);
                (key, releasable)
            })
            .collect();
        let key = pick_drop(&candidates)?;
        let name = self.kept.remove(&key)?;
        let s = self.by_name.remove(&name)?;
        let releasable = if Arc::strong_count(&s.hosted) == 1 {
            s.bytes
        } else {
            crate::cardmem::add(crate::cardmem::KEPT_DROPPED_PINNED, 1);
            crate::cardmem::add(crate::cardmem::KEPT_DROPPED_PINNED_BYTES, s.bytes);
            add(DROPPED_PINNED, 1);
            add(DROPPED_PINNED_BYTES, s.bytes);
            0
        };
        self.kept_bytes = self.kept_bytes.saturating_sub(s.bytes);
        if s.route_protected {
            self.route_protected_bytes =
                self.route_protected_bytes.saturating_sub(s.bytes);
        }
        crate::route::note_left_kept((name.path, name.index, name.first), s.bytes);
        if s.segment == 1 {
            self.protected_bytes = self.protected_bytes.saturating_sub(s.bytes);
            add(DROPPED_PROTECTED, 1);
        } else {
            add(DROPPED_PROBATION, 1);
        }
        // `going` models bytes on their way back to the heap: only
        // the releasable part is on its way.
        if releasable > 0 {
            self.going.push_back((crate::host::started(), frame, releasable));
        }
        add(DROPPED, 1);
        add(DROPPED_BYTES, s.bytes);
        crate::cardmem::add(crate::cardmem::KEPT_DROPPED, 1);
        crate::cardmem::add(crate::cardmem::KEPT_DROPPED_BYTES, s.bytes);
        crate::queues::ram_governor(
            u8::MAX, 0, 0, 0, self.kept_bytes, self.limit,
            if releasable == 0 { s.bytes } else { 0 }, releasable, 0,
        );
        let dropped = Dropped { bytes: s.bytes, releasable };
        if crate::perf_flags::kept_trim_outside() {
            // Accounting above is immediate; only the release
            // of the Arc/texture leaves the lock (with_mips).
            self.pending_drops.push(s);
        } else {
            drop(s);
        }
        Some(dropped)
    }
}

/// What a drop freed (V3.8): `bytes` left the store's account;
/// `releasable` is what actually returns toward the heap now (the
/// store was the texture's only owner). A pinned drop
/// (registry/HELD/slot/linger still holds it) frees nothing yet,
/// however the old accounting counted it.
struct Dropped {
    bytes: u64,
    releasable: u64,
}

/// Whether a capped trim look has spent its work bound
/// (entries or counted bytes). Pure.
fn trim_cap_reached(dropped: usize, counted: u64) -> bool {
    dropped >= TRIM_MAX_ENTRIES || counted >= TRIM_MAX_COUNTED
}

#[cfg(test)]
#[test]
fn footprint_answer_cache_refreshes_and_evicts_oldest() {
    let mut cache: AnswerCache<(u32, u32), u64> = AnswerCache::new();
    assert_eq!(cache.get(&(1, 0)), None);
    assert!(!cache.put((1, 0), 10, 3));
    assert!(!cache.put((2, 0), 20, 3));
    assert!(!cache.put((1, 1), 11, 3));
    // A hit refreshes recency: (1,0) is now newest, so
    // the next insert evicts (2,0), not it.
    assert_eq!(cache.get(&(1, 0)), Some(10));
    assert!(cache.put((3, 0), 30, 3));
    assert_eq!(cache.get(&(2, 0)), None);
    assert_eq!(cache.get(&(1, 0)), Some(10));
    assert_eq!(cache.get(&(1, 1)), Some(11));
    // The whole key decides: another subresource misses.
    assert_eq!(cache.get(&(1, 2)), None);
}

#[cfg(test)]
#[test]
fn trim_cap_bounds_entries_and_counted_bytes() {
    assert!(!trim_cap_reached(0, 0));
    assert!(!trim_cap_reached(511, (512 << 20) - 1));
    assert!(trim_cap_reached(512, 0));
    assert!(trim_cap_reached(0, 512 << 20));
}

/// Candidates scanned for a releasable drop within the segment.
const DROP_SCAN: usize = 64;
/// Per-look work bound for pressure/governor trim: entries, and
/// counted bytes, whichever first.
const TRIM_MAX_ENTRIES: usize = 512;
const TRIM_MAX_COUNTED: u64 = 512 << 20;

/// Which candidate drops: the oldest releasable in the window, or
/// the oldest when all are pinned. Pure.
fn pick_drop<K: Copy>(candidates: &[(K, bool)]) -> Option<K> {
    candidates
        .iter()
        .find(|&&(_, releasable)| releasable)
        .or_else(|| candidates.first())
        .map(|&(key, _)| key)
}

/// The governor's shed decision (V3.8 proportional), pure: zone 2
/// targets 75% of the limit shedding at most 128 MiB releasable a
/// look, zone 3 targets 50% at most 256 MiB; only after 2
/// consecutive looks in zone >= 2 and 30 frames since the last
/// shed; nothing when kept is already at or under target.
fn governor_shed(
    zone: u8,
    streak: u32,
    frames_since_shed: u64,
    limit: u64,
    kept: u64,
) -> Option<(u64, u64)> {
    if streak < 2 || frames_since_shed < 30 || limit == 0 {
        return None;
    }
    let (target, max_shed) = match zone {
        2 => (limit / 4 * 3, 128 << 20),
        3 => (limit / 2, 256 << 20),
        _ => return None,
    };
    (kept > target).then_some((target, max_shed))
}

/// Frames shown in one spell at or past which a kept texture enters
/// the protected segment (`CLANCY_KEPT_LRU2`): a proxy for "was on
/// screen a while, likely back", to calibrate by the counters, not
/// a measured optimum.
const LRU2_SHOWN_FRAMES: u64 = 180;

/// The kept segment a release enters (0 probation, 1 protected):
/// protected only with the flag on and proven reuse (`hits`) or a
/// long shown spell. Pure, unit-tested below.
fn lru2_segment(enabled: bool, hits: u32, shown_frames: u64) -> u8 {
    if enabled && (hits > 0 || shown_frames >= LRU2_SHOWN_FRAMES) { 1 } else { 0 }
}

/// Which segment `drop_oldest` takes from: probation, unless the
/// flag is on and either probation is empty (the first kept entry
/// is protected) or protected bytes pass three quarters of a
/// nonzero limit, where the oldest protected goes instead so one
/// phase's textures cannot pin the whole cache. Pure.
fn lru2_drop_segment(enabled: bool, first_segment: u8, protected_bytes: u64, limit: u64) -> u8 {
    if !enabled {
        return 0;
    }
    if first_segment == 1 || (limit > 0 && protected_bytes > limit / 4 * 3) {
        1
    } else {
        0
    }
}

/// Whether one `detile` call's small-floor pieces form a lot
/// (`CLANCY_DETILE_BATCH_SMALL`): at least four pieces, at least
/// the floor in force in aggregate, and bounded so a burst cannot
/// pin the scratch arenas (64 pieces, 4 MiB). Pure.
fn detile_batch_small_lot(pieces: usize, aggregate_bytes: u64, floor_bytes: u64) -> bool {
    (4..=64).contains(&pieces)
        && aggregate_bytes >= floor_bytes
        && aggregate_bytes <= 4 * 1024 * 1024
}

/// An explicit launch limit takes precedence over the target-based ceiling,
/// with a budget for the card's memory (`target`) or without one (then
/// nothing is kept unless the limit asks for it).
fn kept_limit(target: Option<u64>, cap: Option<u64>) -> u64 {
    match (cap, target) {
        (Some(cap), _) => cap,
        // Cards with a large budget (16 GiB class) keep far more decoded
        // mips resident instead of evicting at 512 MiB and re-reading them
        // every corner; smaller cards keep the historical ceiling. The
        // card budget can still evict earlier under pressure.
        (None, Some(target)) if target >= 14 << 30 => {
            (target / 8).clamp(1536 << 20, 2048 << 20)
        }
        (None, Some(target)) => (target / 24).clamp(128 << 20, 512 << 20),
        (None, None) => 0,
    }
}

/// [`kept_limit`] with `CLANCY_KEPT_AUTO=1` (`crate::perf_flags::kept_auto`,
/// opt-in): on a 16 GiB-class card (target at least 12 GiB) the
/// target-derived ceiling gets a floor of a quarter of the target,
/// clamped to 3072..4096 MiB. V3.8: an explicit
/// `CLANCY_KEPT_MIPS_MB` cap is a real ceiling and auto never
/// raises it -- measured V3.7, cap 2048 + auto kept 2,815 MB under
/// a 3,328 MB effective ceiling while streamed free fell to
/// 42 MB, and the configured number was not the number that held.
/// Whoever wants 3,328 kept writes the cap 3328 and the log says
/// so. The pressure eviction in `Store::trim` remains the safety
/// net whatever the ceiling. Off: [`kept_limit`] exactly.
/// V3.6 (Neon P1): the kept ceiling in 64 MiB blocks with a
/// 64 MiB deadband against the current limit. The DXGI budget
/// oscillates by a few MiB almost every second; unquantized, the
/// ceiling (and its STR-04 log line, taken under the MIPS lock the
/// DirectStorage landing path also needs) changed 834 times in one
/// session. A limit of 0 (keep nothing) is exact, never deadbanded.
fn quantize_kept_limit(limit: u64, current: u64) -> u64 {
    const BLOCK: u64 = 64 << 20;
    if limit == 0 {
        return 0;
    }
    if current != 0 && limit.abs_diff(current) < BLOCK {
        // The deadband may hold a ceiling at or under the computed
        // limit, never above it (V3.8: a cap is a ceiling).
        return current.min(limit);
    }
    ((limit / BLOCK).max(1) * BLOCK).min(limit.max(BLOCK))
}

fn kept_limit_with_auto(target: Option<u64>, cap: Option<u64>, auto: bool) -> u64 {
    if cap.is_some() {
        // The cap is the ceiling, point (V3.8).
        return kept_limit(target, cap);
    }
    let base = kept_limit(target, None);
    if !auto {
        return base;
    }
    match target {
        Some(target) if target >= 12 << 30 => {
            base.max((target / 4).clamp(3072 << 20, 4096 << 20))
        }
        _ => base,
    }
}

/// `CLANCY_KEPT_MIPS_MB=<n>`: an optional override of [`kept_limit`], in MiB.
fn kept_cap() -> Option<u64> {
    static CAP: std::sync::OnceLock<Option<u64>> = std::sync::OnceLock::new();
    *CAP.get_or_init(|| {
        let cap = parse_kept_cap(std::env::var("CLANCY_KEPT_MIPS_MB").ok().as_deref());
        if let Some(bytes) = cap {
            tracing::info!(mb = bytes >> 20, "kept mip levels: no more than this kept (CLANCY_KEPT_MIPS_MB)");
        }
        cap
    })
}

fn parse_kept_cap(value: Option<&str>) -> Option<u64> {
    let mb: u64 = value?.trim().parse().ok()?;
    Some(mb.min(1 << 20) << 20)
}

#[cfg(test)]
mod kept_cap_tests {
    use super::{
        detile_batch_small_lot, governor_shed, kept_limit, kept_limit_with_auto,
        lru2_drop_segment, lru2_segment, parse_kept_cap, pick_drop, quantize_kept_limit,
    };

    #[test]
    fn lru2_protects_only_proven_reuse_or_a_long_shown_spell() {
        // Off: always probation, the plain order.
        assert_eq!(lru2_segment(false, 9, 100_000), 0);
        // On: a kept hit, or 180 shown frames, protects; neither does not.
        assert_eq!(lru2_segment(true, 1, 0), 1);
        assert_eq!(lru2_segment(true, 0, 180), 1);
        assert_eq!(lru2_segment(true, 0, 179), 0);
        assert_eq!(lru2_segment(true, 0, 0), 0);
    }

    #[test]
    fn lru2_drops_probation_first_until_protected_passes_its_share() {
        // Off: probation whatever the bytes.
        assert_eq!(lru2_drop_segment(false, 1, 1 << 30, 1 << 20), 0);
        // Probation present and protected within 3/4 of the limit.
        assert_eq!(lru2_drop_segment(true, 0, 768, 1024), 0);
        // Protected past its share: the oldest protected goes.
        assert_eq!(lru2_drop_segment(true, 0, 769, 1024), 1);
        // Probation empty: protected is all there is.
        assert_eq!(lru2_drop_segment(true, 1, 10, 1024), 1);
        // No limit (nothing may be kept): probation first, then the
        // empty-probation case above drains the rest.
        assert_eq!(lru2_drop_segment(true, 0, 1 << 30, 0), 0);
    }

    #[test]
    fn a_batch_small_lot_needs_count_aggregate_and_bounds() {
        // Four 8 KiB pieces reach a 16 KiB floor together.
        assert!(detile_batch_small_lot(4, 32 * 1024, 16 * 1024));
        // Too few pieces, or under the floor in aggregate: no lot.
        assert!(!detile_batch_small_lot(3, 64 * 1024, 16 * 1024));
        assert!(!detile_batch_small_lot(8, 8 * 1024, 16 * 1024));
        // Bounds: a burst lot is refused whole, not trimmed.
        assert!(!detile_batch_small_lot(65, 512 * 1024, 16 * 1024));
        assert!(!detile_batch_small_lot(64, 5 * 1024 * 1024, 16 * 1024));
        assert!(!detile_batch_small_lot(0, 0, 16 * 1024));
    }

    #[test]
    fn the_mip_ceiling_scales_with_the_target_and_honours_explicit_limits() {
        assert_eq!(kept_limit(Some(0), None), 128 << 20);
        assert_eq!(kept_limit(Some(7680 << 20), None), 320 << 20);
        assert_eq!(kept_limit(Some(u64::MAX), None), 2048 << 20);
        // 16 GiB-class budget: kept mips scale past the old 512 MiB ceiling.
        assert_eq!(kept_limit(Some(15360 << 20), None), 1920 << 20);
        assert_eq!(kept_limit(Some(14 << 30), None), 1792 << 20);
        // Just under the large-card tier the historical ceiling holds.
        assert_eq!(kept_limit(Some(13 << 30), None), 512 << 20);
        assert_eq!(kept_limit(Some(7680 << 20), Some(0)), 0);
        assert_eq!(kept_limit(Some(7680 << 20), Some(1024 << 20)), 1024 << 20);
    }

    #[test]
    fn kept_limit_quantizes_with_a_deadband() {
        // V3.6 (Neon P1): budget oscillation of a few MiB must not
        // move the ceiling (or its log line) every second.
        let current = 3200 << 20;
        assert_eq!(quantize_kept_limit(3205 << 20, current), current);
        // V3.8: a limit under the current ceiling wins at once
        // (a cap is a ceiling); the deadband only holds below it.
        assert_eq!(quantize_kept_limit(3140 << 20, current), 3140 << 20);
        // A real move lands on a 64 MiB block.
        assert_eq!(quantize_kept_limit(3400 << 20, current), 3392 << 20);
        assert_eq!(quantize_kept_limit(3000 << 20, current), 2944u64 << 20);
        // Zero (keep nothing) is exact; a tiny limit keeps one block.
        assert_eq!(quantize_kept_limit(0, current), 0);
        assert_eq!(quantize_kept_limit(10 << 20, 0), 64 << 20);
        assert_eq!(quantize_kept_limit(3205 << 20, 0), 3200 << 20);
        // V3.8: the deadband never holds a ceiling above the limit.
        assert_eq!(quantize_kept_limit(2048 << 20, 2112 << 20), 2048 << 20);
        assert_eq!(quantize_kept_limit(2080 << 20, 2048 << 20), 2048 << 20);
    }

    #[test]
    fn kept_cap_is_a_real_ceiling_auto_only_raises_uncapped() {
        // The RX 9070's target (budget 13,993 MB less a sixteenth).
        let target = Some(13_119 << 20);
        // V3.8: cap 2048 + auto is 2048, not target/4 (the V3.7
        // session kept 2,815 MB under a 3,328 MB effective ceiling).
        assert_eq!(kept_limit_with_auto(target, Some(2048 << 20), true), 2048 << 20);
        assert_eq!(kept_limit_with_auto(target, Some(3328 << 20), true), 3328 << 20);
        assert_eq!(kept_limit_with_auto(target, Some(6144 << 20), true), 6144 << 20);
        assert_eq!(kept_limit_with_auto(target, Some(0), true), 0);
        assert_eq!(kept_limit_with_auto(None, Some(256 << 20), true), 256 << 20);
        // Uncapped, auto still raises a 16 GiB-class card's ceiling.
        assert_eq!(kept_limit_with_auto(target, None, true), (13_119 << 20) / 4);
        assert_eq!(kept_limit_with_auto(Some(24 << 30), None, true), 4096 << 20);
        assert_eq!(kept_limit_with_auto(Some(12 << 30), None, true), 3072 << 20);
        assert_eq!(kept_limit_with_auto(Some(7680 << 20), None, true), 320 << 20);
        assert_eq!(kept_limit_with_auto(None, None, true), 0);
        // Off: exactly the old ceiling.
        assert_eq!(kept_limit_with_auto(target, Some(2048 << 20), false), 2048 << 20);
        assert_eq!(kept_limit_with_auto(target, None, false), 512 << 20);
    }

    #[test]
    fn drop_prefers_releasable_and_governor_sheds_proportionally() {
        // Probation window: pinned first, releasable behind it.
        assert_eq!(pick_drop(&[(1u64, false), (2, true), (3, true)]), Some(2));
        // All pinned: the oldest, as before.
        assert_eq!(pick_drop(&[(1u64, false), (2, false)]), Some(1));
        assert_eq!(pick_drop::<u64>(&[]), None);
        let limit = 2048 << 20;
        // Zone 2: 75% target, 128 MiB a look; zone 3: 50%, 256 MiB.
        assert_eq!(governor_shed(2, 2, 30, limit, limit), Some((1536 << 20, 128 << 20)));
        assert_eq!(governor_shed(3, 5, 100, limit, limit), Some((1024 << 20, 256 << 20)));
        // Hysteresis, cooldown, green/yellow, already under target.
        assert_eq!(governor_shed(3, 1, 100, limit, limit), None);
        assert_eq!(governor_shed(3, 5, 29, limit, limit), None);
        assert_eq!(governor_shed(1, 9, 100, limit, limit), None);
        assert_eq!(governor_shed(2, 9, 100, limit, 1024 << 20), None);
        assert_eq!(governor_shed(3, 9, 100, 0, limit), None);
    }

    #[test]
    fn with_no_card_budget_only_an_explicit_limit_keeps_anything() {
        assert_eq!(kept_limit(None, None), 0);
        // CLANCY_KEPT_MIPS_MB still takes precedence (#2470 item 7).
        assert_eq!(kept_limit(None, Some(256 << 20)), 256 << 20);
        assert_eq!(kept_limit(None, Some(0)), 0);
    }

    #[test]
    fn the_cap_is_megabytes_and_unset_or_unreadable_is_no_cap() {
        assert_eq!(parse_kept_cap(None), None);
        assert_eq!(parse_kept_cap(Some("")), None);
        assert_eq!(parse_kept_cap(Some("lots")), None);
        assert_eq!(parse_kept_cap(Some("-1")), None);
        assert_eq!(parse_kept_cap(Some(" 512 ")), Some(512 << 20));
        assert_eq!(parse_kept_cap(Some("0")), Some(0));
        // Never overflows.
        assert_eq!(parse_kept_cap(Some("18446744073709551615")), Some(1 << 40));
    }
}
/// The bytes of the kept textures (`crate::hostmem`'s line), under the
/// handles' lock.
pub(crate) fn kept_bytes() -> u64 {
    with_mips(|m| m.store.kept_bytes)
}

/// The store's look at the card's memory once a submission
/// (`Host::mips_send`).
pub(crate) fn submission() {
    with_mips(|m| m.store.trim());
}

/// Diagnostics builds with `CLANCY_KEPT_CHECK=1` (read once): a change
/// answered from the store is still read and detiled as before, and the
/// hash of each piece it detiles is compared with the hash of what filled
/// the found texture there ([`Stored::hashes`], made at its fill and
/// carried through the card copies of the levels a change keeps). The
/// found texture is the one shown all the same.
fn kept_check() -> bool {
    #[cfg(feature = "diagnostics")]
    {
        static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ON.get_or_init(|| std::env::var_os("CLANCY_KEPT_CHECK").is_some_and(|v| v == "1"))
    }
    #[cfg(not(feature = "diagnostics"))]
    false
}

/// How many differences [`compare`] says, each with its piece.
const DIFFERENCES_SAID: u64 = 8;
static DIFFERENCES: AtomicU64 = AtomicU64::new(0);

/// The pieces a read for the check detiled (`hashes`) against what filled
/// the found texture: counted compared and different, the first few said.
fn compare(check: &Check, handle: u64, hashes: &[((u32, u32), u64)]) {
    for &((level, slice), hash) in hashes {
        let Some(&(expected, kind, shifted)) = check.expected.as_ref().and_then(|e| e.get(&(level, slice))) else {
            add(CHECK_UNCOMPARED, 1);
            continue;
        };
        add(CHECK_COMPARED, 1);
        if expected == hash {
            continue;
        }
        add(CHECK_DIFFERENT, 1);
        let what = || {
            format!(
                "{:?}: level {level} slice {slice} read by handle {handle:#x} ({:?}, shifted {}) differs from what filled \
                 the found texture there (read by a handle {kind:?}, shifted {shifted})",
                check.name, check.kind, check.shifted
            )
        };
        if DIFFERENCES.fetch_add(1, Relaxed) < DIFFERENCES_SAID {
            tracing::debug!("kept mip textures: the check: {}", what());
        }
        premise(KEPT_DIFFERENT, what);
    }
}

// ---------------------------------------------------------------------------
// Loaded handles.

/// A loaded texture at its place (`tex_init_loaded_q`, replaced whole in
/// the front end): what [`hand_out_loaded`] takes.
#[derive(Clone, Copy, Debug)]
pub struct Loaded {
    /// The title's texture object (its address: a name for the
    /// diagnostics).
    pub texture: usize,
    /// The console description as it stands when the title creates the
    /// texture's resource (the level count cut to what its bytes hold).
    pub desc: [u32; 14],
    /// The texture's bytes in title memory, whole there (a resource's
    /// chunks are read before its place), and their size.
    pub memory: usize,
    pub size: u64,
    /// Maximum prefix the title's CPU row reader can address for this width.
    pub row_prefix_len: usize,
}

/// A loaded handle's own part of its record.
struct Loading {
    /// The texture's memory field names the handle ([`field_names`]), and
    /// whether the front end has said so once (before that the handle lives
    /// whatever names it: the title is creating its resource).
    field: bool,
    told: bool,
    /// The layer's resource objects at the handle that live
    /// (`crate::resource` `at_handle`).
    objects: u32,
    /// Original bytes, including tile padding that no GPU readback can supply.
    /// Discarded when a resource object can start changing the texture.
    row_prefix: Option<Arc<[u8]>>,
    /// Its upload while the drain has not sent it ([`sent`]): where
    /// [`level_image`] reads its levels; and whether the drain has sent its
    /// upload and exchange (its texture is in its resting state from then).
    unsent: Option<Unsent>,
    sent: bool,
}

/// A loaded handle's upload memory, kept until its upload is on the queue.
struct Unsent {
    /// Keeps the memory mapped.
    buffer: ID3D12Resource,
    /// The mapping's start: the footprints' offsets are from there.
    base: *const u8,
    copies: Vec<(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>,
}
// SAFETY: the mapping of a live upload buffer the card only reads, written
// once (the detiling) before it is noted here; a reader keeps the buffer.
unsafe impl Send for Unsent {}

thread_local! {
    /// The loaded textures handed out on this thread since its last place
    /// ended ([`placed_pages`]): handle, memory, bytes.
    static NOTES: std::cell::RefCell<Vec<(u64, usize, usize)>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// A handle for loaded texture `l`, its texture complete at once: the bytes
/// at `l.memory` are detiled here, on the calling thread, into upload
/// memory by the full layout of `l.desc` (the levels and places the texture
/// events take for the description, `crate::texevents::handle_shape`), and
/// their upload is queued for the next submission's drain; the handle shows
/// that texture from now on, and its level set never changes. The texture
/// rests in the shader-read and copy-source states
/// (`crate::texevents::Hosted::for_loaded`). Its range is noted for this
/// thread's place ([`placed_pages`]). Never 0.
pub fn hand_out_loaded(l: &Loaded) -> u64 {
    let _zone = clancy_tracy::zone!("mips: a loaded texture handed out");
    add(LOADED_HANDED, 1);
    let key = crate::resource::placed_desc_key(&l.desc);
    let shape = crate::texevents::handle_shape(&key, 0);
    let hosted = shape.as_deref().and_then(Hosted::for_loaded);
    // Given to the early makers before the detile below runs on
    // this thread, so the creation overlaps it
    // (`CLANCY_EARLY_AT_CREATION`).
    made_ahead_at_creation(&hosted);
    let texture = l.texture;
    let bytes: &[u8] = if l.memory == 0 || l.size == 0 {
        &[]
    } else {
        // SAFETY: the title's storage read filled this range before placement.
        unsafe { std::slice::from_raw_parts(l.memory as *const u8, l.size as usize) }
    };
    let prefix_len = l.row_prefix_len.min(bytes.len());
    let row_prefix = (prefix_len != 0).then(|| Arc::from(&bytes[..prefix_len]));
    let range = Range {
        kind: Kind::Whole,
        texinfo: l.texture,
        class: 0,
        desc: l.desc,
        first: 0,
        size: l.size,
        cpu_read: false,
        shifted: false,
        content: None,
    };
    let mut record = Record {
        range,
        key,
        shown: None,
        shown_name: None,
        shown_whole: false,
        shown_hashes: None,
        target: 0,
        changes: VecDeque::new(),
        next_change: 0,
        cpu_slices: BTreeMap::new(),
        cpu_image: None,
        loaded: Some(Box::new(Loading { field: false, told: false, objects: 0, row_prefix, unsent: None, sent: false })),
    };
    let mut ops = Vec::new();
    match (&shape, &hosted) {
        (Some(shape), Some(hosted)) if !bytes.is_empty() => {
            let mips = shape.layout().desc.mips;
            let d = detile(shape, hosted, (0, mips), 0, bytes, false, None, LOADED_BYTES, false, false);
            let layout = shape.layout();
            let slices = if layout.desc.dimension == clancy_formats::texture::Dimension::Tex3d { 1 } else { layout.slices };
            let missing = (mips * slices) as usize - d.done.len().min((mips * slices) as usize);
            if d.misplaced || missing > 0 {
                premise(PLACE, || {
                    format!(
                        "loaded texture {texture:#x}: {missing} of its (level, slice) pieces are not in its {:#x} bytes \
                         where the layout puts them (size {:#x}): not uploaded",
                        l.size, layout.size
                    )
                });
            }
            if let Some(Op::Upload { buffer, copies, .. }) = &d.upload
                && let Some(loading) = record.loaded.as_mut()
            {
                loading.unsent = Some(Unsent { buffer: buffer.clone(), base: d.base, copies: copies.clone() });
            }
            ops.extend(d.upload);
            ops.push(Op::Shows { handle: 0, hosted: hosted.clone() });
            record.shown = Some((0, shape.clone(), hosted.clone()));
        }
        _ => premise(PLACE, || {
            format!(
                "the layout library knows no console layout of loaded texture {texture:#x}'s description, or it has \
                 no bytes: it is not uploaded"
            )
        }),
    }
    let handle = with_mips(|m| {
        let handle = insert(m, record);
        if handle == HANDLE {
            return handle;
        }
        // The entry and the ops under the queue's lock, as at a change's
        // completion: a drain takes both or neither.
        if let (Some(shape), Some(hosted)) = (&shape, &hosted)
            && let Some(Op::Shows { handle: h, .. }) = ops.last_mut()
        {
            *h = handle;
            made_ahead_ops_at_creation(&ops);
            let stamped = queued_ops(handle, ops, false);
            let mut queued = OPS.lock().unwrap_or_else(|e| e.into_inner());
            crate::texevents::handle_shows(handle, key, 0, shape.clone(), hosted.clone());
            queued.extend(stamped);
        }
        handle
    });
    if handle != HANDLE {
        NOTES.with(|n| n.borrow_mut().push((handle, l.memory, l.size as usize)));
    }
    handle
}

/// Whether `handle` is a loaded handle that lives.
pub fn is_loaded(handle: u64) -> bool {
    with_mips(|m| record(m, handle).is_ok_and(|r| r.loaded.is_some()))
}

/// Whether the texture's memory field names loaded handle `handle`: true
/// when `tex_create_d3d_resource` has returned and kept it there, false
/// when it has not (it kept 0, or took a committed way) and from the
/// replaced `tex_release`. The handle is released when neither the field
/// nor an object of the layer's names it any more; one that nothing names
/// when the front end first says is counted. Idempotent; a handle of the
/// other kind, or one not known, is left alone.
pub fn field_names(handle: u64, names: bool) {
    with_mips(|m| {
        let Ok(r) = record(m, handle) else { return };
        let Some(l) = r.loaded.as_mut() else { return };
        let first = !l.told;
        l.told = true;
        l.field = names;
        if l.field || l.objects > 0 {
            return;
        }
        if first {
            add(UNNAMED, 1);
        }
        add(LOADED_RELEASED, 1);
        free(m, handle);
    });
}

/// The answer to an object asked for at a handle (`crate::resource`
/// `create_at_address`, device method 0x428).
pub(crate) enum AtHandle {
    /// A mip handle, or one not known: success with no object, as before.
    Mip,
    /// A loaded handle: an object whose texture is this one, in this
    /// resting state (a host resource state).
    Loaded(ID3D12Resource, u32),
    /// Refused (said).
    Refused,
}

/// An object of description `words` in initial layout `layout` (the title's
/// barrier layout) asked for at `handle`. At a loaded handle the object
/// names the handle from here until [`object_gone`] (also when its texture
/// cannot be made: then it is gone here).
pub(crate) fn object_asked(handle: u64, words: &[u32; 14], layout: u32) -> AtHandle {
    let hosted = with_mips(|m| {
        let r = match record(m, handle) {
            Ok(r) => r,
            Err(kind) => {
                add(OBJECTS_ASKED, 1);
                premise(kind, || format!("a resource object asked for at {handle:#x}"));
                return Err(AtHandle::Mip);
            }
        };
        if r.loaded.is_none() {
            add(OBJECTS_ASKED, 1);
            return Err(AtHandle::Mip);
        }
        let texinfo = r.range.texinfo;
        // The description's layout word (11) names how the memory at the
        // address is tiled. The title leaves it 0 where the place named
        // one, in the place's own tracked path (`tex_create_d3d_resource`,
        // its description made with no swizzle allowed, 0x14193E066) and in
        // the promotion of a placed texture
        // (`tex_ensure_d3d_resource_at_address` 0x1456F7FC0): the object is
        // of the same texels, which the handle's texture holds detiled, so
        // a 0 there is the handle's own.
        let mut asked = crate::resource::placed_desc_key(words);
        if asked[11] == 0 {
            asked[11] = r.key[11];
        }
        if asked != r.key {
            premise(OTHER_DESC, || {
                format!(
                    "a resource object asked for at loaded handle {handle:#x} (texture {texinfo:#x}) with description \
                     {words:x?}, not the handle's {:x?}: refused",
                    r.key
                )
            });
            return Err(AtHandle::Refused);
        }
        // The layouts that write: render target, unordered access, depth
        // write, copy and resolve destination, and the queue-specific
        // unordered access and copy destination ones.
        const WRITES: [u32; 9] = [2, 3, 4, 8, 10, 20, 23, 26, 29];
        if WRITES.contains(&layout) {
            premise(LAYOUT, || {
                format!(
                    "a resource object asked for at loaded handle {handle:#x} (texture {texinfo:#x}) in layout {layout}, \
                     which writes"
                )
            });
        }
        let Some((_, _, hosted)) = r.shown.clone() else {
            premise(PLACE, || format!("a resource object asked for at loaded handle {handle:#x}, which has no texture: refused"));
            return Err(AtHandle::Refused);
        };
        if let Some(l) = r.loaded.as_mut() {
            l.objects += 1;
        }
        Ok(hosted)
    });
    let hosted = match hosted {
        Ok(hosted) => hosted,
        Err(answer) => return answer,
    };
    // Made outside the handles' lock (the object names the handle already,
    // so it lives meanwhile).
    match hosted.texture(crate::texevents::Maker::Slot) {
        Some(texture) => {
            // The reference acquired above pins the record. Invalidate before
            // publishing the object, even if it starts in a read-only layout.
            with_mips(|m| {
                if let Ok(r) = record(m, handle)
                    && let Some(l) = r.loaded.as_mut()
                {
                    l.row_prefix = None;
                }
            });
            add(OBJECTS_MADE, 1);
            AtHandle::Loaded(texture.clone(), hosted.rest().0 as u32)
        }
        None => {
            premise(PLACE, || format!("a resource object asked for at loaded handle {handle:#x}, whose texture the host did not make: refused"));
            object_gone(handle);
            AtHandle::Refused
        }
    }
}

/// The layer's object at loaded handle `handle` is gone (the title's last
/// Release landed, or the object was refused): it names the handle no
/// more.
pub(crate) fn object_gone(handle: u64) {
    with_mips(|m| {
        let Ok(r) = record(m, handle) else { return };
        let Some(l) = r.loaded.as_mut() else { return };
        l.objects = l.objects.saturating_sub(1);
        if !l.told || l.field || l.objects > 0 {
            return;
        }
        add(LOADED_RELEASED, 1);
        free(m, handle);
    });
}

/// The title mapped the layer's object at loaded handle `handle`: it is
/// given the handle, which faults where it is used as an address.
pub(crate) fn object_mapped(handle: u64) {
    premise(MAPPED, || format!("the resource object at loaded handle {handle:#x} was mapped: given the handle"));
}

/// A texture view (`view`) or object of the title's, of description `desc`,
/// at `address` in the streaming arena. A resource's texture there is a
/// loaded texture, at its handle; the title's kind-3 external allocations
/// are in the arena too and hold textures of their own at their address
/// (the video planes, the composed sets, the render targets made in them),
/// which no place
/// covers. So the premise is broken by a texture in a resource's physical
/// chunk: one already placed (a streamed final range,
/// `crate::streamed::placed`), or one this thread's place is making, which
/// is known only at its end ([`placed_arena_textures`]): the texture is
/// noted for this thread until then.
pub(crate) fn arena_texture(address: u64, view: bool, desc: &[u32; 14]) {
    if crate::finals::in_class(crate::finals::Class::Streamed, address as usize) {
        in_chunk(address, view, desc);
        return;
    }
    ARENA_NOTES.with(|n| {
        let mut n = n.borrow_mut();
        if n.len() == ARENA_NOTED {
            n.pop_front();
        }
        n.push_back((address, view, *desc));
    });
}

/// At the end of a place on this thread (`crate::streamed::placed`, with
/// the place's physical chunks): the arena textures noted on this thread
/// since its last place that lie in one of them break the premise; the
/// notes go, whatever they were.
pub(crate) fn placed_arena_textures(chunks: &[(usize, usize)]) {
    let notes = ARENA_NOTES.with(|n| std::mem::take(&mut *n.borrow_mut()));
    for (address, view, desc) in notes {
        let at = address as usize;
        if chunks.iter().any(|&(c, n)| at >= c && at - c < n) {
            in_chunk(address, view, &desc);
        }
    }
}

/// A texture of the title's in a resource's chunk ([`arena_texture`]).
/// Beside the premise's count, each kind and description is said the first
/// time it is seen, so a run names what the title makes there (the first
/// [`ARENA_SAID`] of them).
fn in_chunk(address: u64, view: bool, desc: &[u32; 14]) {
    let kind = if view { "view" } else { "object" };
    premise(ARENA, || format!("a texture {kind} at {address:#x}, in a resource's chunk, of description {desc:x?}"));
    let mut seen = ARENA_SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if seen.len() < ARENA_SAID && seen.insert((view, *desc)) {
        tracing::debug!(
            "mip handles: a texture {kind} in a resource's chunk of a description not seen there before \
             (number {} of at most {ARENA_SAID} said): at {address:#x}, description {desc:x?}",
            seen.len()
        );
    }
}

/// How many distinct textures in a resource's chunk [`in_chunk`] says.
const ARENA_SAID: usize = 64;
static ARENA_SEEN: Mutex<BTreeSet<(bool, [u32; 14])>> = Mutex::new(BTreeSet::new());

/// The arena textures a thread notes at most until its next place ends:
/// the oldest go first (a thread that never places, a view writer, holds
/// no more).
const ARENA_NOTED: usize = 256;

thread_local! {
    /// The arena textures not in a placed chunk made on this thread since
    /// its last place ended ([`arena_texture`]): address, view, description.
    static ARENA_NOTES: std::cell::RefCell<VecDeque<(u64, bool, [u32; 14])>> =
        const { std::cell::RefCell::new(VecDeque::new()) };
}

/// The drain sent the uploads queued ahead of `handle`'s exchange
/// (`Host::mips_send`, after its list is on the graphics queue): a loaded
/// handle's levels are read on the card from here on ([`level_image`]),
/// and its upload memory goes.
pub(crate) fn sent(handle: u64) {
    with_mips(|m| {
        if let Ok(r) = record(m, handle)
            && let Some(l) = r.loaded.as_mut()
        {
            l.unsent = None;
            l.sent = true;
        }
    });
}

/// A reader's plain image of title level `level` of loaded handle
/// `handle`'s texture: tight rows (of blocks), slices in order. From its
/// upload memory while the drain has not sent its upload; else copied on
/// the card into a read-back buffer by a list of the layer's own on the
/// graphics queue, behind the upload, with a fence of its own, which this
/// thread waits for (`Host::read_now`). The texture is in its resting
/// state, which a copy reads, as no list moves a texture with no object.
/// None, with the premise said: not a live loaded handle, a texture with a
/// resource object (its state is the title's lists'), a level not held.
pub fn level_image(handle: u64, level: u32) -> Option<CpuImage> {
    let _zone = clancy_tracy::zone!("mips: a loaded level's image");
    enum Got {
        /// Upload memory (kept mapped by its buffer) and where each piece lies there.
        Upload(ID3D12Resource, usize, Vec<(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>, Plan),
        Card(Arc<Hosted>, Plan),
    }
    let got = with_mips(|m| {
        let r = match record(m, handle) {
            Ok(r) => r,
            Err(kind) => {
                premise(kind, || format!("level_image({handle:#x}, {level})"));
                return None;
            }
        };
        let texinfo = r.range.texinfo;
        let Some(l) = r.loaded.as_ref() else {
            premise(OTHER_KIND, || format!("level_image({handle:#x}, {level}) of a mip handle"));
            return None;
        };
        if l.objects > 0 {
            premise(READ_OBJECT, || {
                format!("level {level} of loaded texture {texinfo:#x} (handle {handle:#x}) asked for: it has a resource object")
            });
            return None;
        }
        let Some((_, shape, hosted)) = r.shown.clone() else {
            premise(NOT_READ, || format!("level {level} of loaded handle {handle:#x} asked for: it has no texture"));
            return None;
        };
        let Some(plan) = plan(&shape, &hosted, level) else {
            premise(NOT_READ, || format!("level {level} of loaded handle {handle:#x} asked for: it does not hold it"));
            return None;
        };
        match &l.unsent {
            Some(u) => {
                // Each piece where the detiling put it.
                let mut at = Vec::with_capacity(plan.parts.len());
                for &(sub, _) in &plan.parts {
                    let Some(&(_, f)) = u.copies.iter().find(|c| c.0 == sub) else {
                        premise(NOT_READ, || {
                            format!("level {level} of loaded handle {handle:#x} asked for: subresource {sub} was not detiled")
                        });
                        return None;
                    };
                    at.push((sub, f));
                }
                // Read with the lock let go: megabytes of rows held every
                // other thread's mip call (a hitch of its own).
                Some(Got::Upload(u.buffer.clone(), u.base as usize, at, plan))
            }
            None if l.sent => Some(Got::Card(hosted, plan)),
            None => {
                premise(NOT_READ, || format!("level {level} of loaded handle {handle:#x} asked for: it had no upload memory"));
                None
            }
        }
    })?;
    let (hosted, plan) = match got {
        Got::Upload(buffer, base, at, plan) => {
            // SAFETY: the upload memory's mapping holds each footprint, and
            // `buffer` keeps it mapped through the read; the detiling wrote
            // it before it was noted, and nothing writes it after.
            let bytes = unsafe { tight_from_upload(base as *const u8, &at, plan.rows, plan.row_bytes) };
            drop(buffer);
            add(IMAGES_UPLOAD, 1);
            return Some(plan.image(bytes));
        }
        Got::Card(hosted, plan) => (hosted, plan),
    };
    let began = std::time::Instant::now();
    let read = crate::host::host()
        .zip(hosted.made())
        .and_then(|(host, texture)| host.read_now(texture, &plan.parts, plan.total));
    add(WAIT_US, began.elapsed().as_micros() as u64);
    let Some(bytes) = read else {
        premise(NOT_READ, || format!("level {level} of loaded handle {handle:#x} could not be read back from the card"));
        return None;
    };
    add(IMAGES_CARD, 1);
    // SAFETY: the read-back buffer's bytes hold each footprint.
    let bytes = unsafe { tight(bytes.as_ptr(), &plan.parts, plan.rows, plan.row_bytes) };
    Some(plan.image(bytes))
}

/// Share the original row prefix if it covers the request (or the entire
/// placement, for a short texture). A resource object permanently invalidates
/// this snapshot even after its last Release. Readers keep their own reference.
pub fn placed_row_prefix(handle: u64, len: usize) -> Option<Arc<[u8]>> {
    with_mips(|m| {
        let r = record(m, handle).ok()?;
        let bytes = r.loaded.as_ref()?.row_prefix.as_ref()?;
        (bytes.len() >= len.min(r.range.size as usize)).then(|| bytes.clone())
    })
}

/// The first `len` bytes of loaded handle `handle`'s memory as the title
/// placed them (fewer where the texture is smaller), for title code that
/// reads a texture's memory itself, with no layout object (`apps/clancy`
/// `mips.rs` `rows_from_memory`): the plain images ([`level_image`]) of the
/// levels that begin there, each put back by the layout the bytes came in
/// (`clancy_formats::texture::Layout::tile`). What the layout leaves
/// between levels is zero. None, with the premise said: not a live loaded
/// handle, a level's image not to be had, a layout with no address for an
/// element.
pub fn memory_start(handle: u64, len: usize) -> Option<Vec<u8>> {
    let _zone = clancy_tracy::zone!("mips: a loaded texture's memory rebuilt");
    let layout = with_mips(|m| match record(m, handle) {
        Ok(r) if r.loaded.is_some() => r.shown.as_ref().map(|(_, shape, _)| shape.layout().clone()),
        _ => None,
    });
    let Some(layout) = layout else {
        premise(NOT_READ, || format!("the memory of loaded handle {handle:#x} asked for: it has no texture"));
        return None;
    };
    let len = len.min(layout.size as usize);
    let three_d = layout.desc.dimension == clancy_formats::texture::Dimension::Tex3d;
    let slices = if three_d { 1 } else { layout.slices };
    let mut tiled = vec![0u8; layout.size as usize];
    for level in 0..layout.desc.mips.min(layout.mips.len() as u32) {
        let mut image = None;
        for slice in 0..slices {
            if place(&layout, level, slice).0 >= len as u64 {
                continue;
            }
            if image.is_none() {
                image = Some(level_image(handle, level)?);
            }
            let i = image.as_ref()?;
            let slice_bytes = i.row_bytes as usize * i.rows as usize;
            let rows = if three_d { i.bytes.get(..) } else { i.bytes.get(slice as usize * slice_bytes..) };
            let put = rows.map(|rows| layout.tile(&mut tiled, level, slice, rows, i.row_bytes as usize, slice_bytes));
            if !matches!(put, Some(Ok(()))) {
                premise(NOT_READ, || {
                    format!("the memory of loaded handle {handle:#x} asked for: level {level} of slice {slice} is not put back by its layout ({put:?})")
                });
                return None;
            }
        }
    }
    tiled.truncate(len);
    Some(tiled)
}

/// A level's subresources, one per slice, and their footprints packed in a
/// read-back buffer of `total` bytes; the rows of each depth slice of a
/// subresource and the bytes of a row with no padding; the level's size.
struct Plan {
    parts: Vec<(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)>,
    total: u64,
    rows: u32,
    row_bytes: u32,
    width: u32,
    height: u32,
    depth: u32,
}

impl Plan {
    fn image(&self, bytes: Vec<u8>) -> CpuImage {
        CpuImage {
            bytes: bytes.into(),
            width: self.width,
            height: self.height,
            depth: self.depth,
            row_bytes: self.row_bytes,
            rows: self.rows,
        }
    }
}

/// The [`Plan`] of title level `level` of `hosted` (of `shape`).
fn plan(shape: &Shape, hosted: &Hosted, level: u32) -> Option<Plan> {
    let host = crate::host::host()?;
    let d = hosted.desc();
    let three_d = d.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE3D;
    let slices = if three_d { 1 } else { u32::from(d.DepthOrArraySize).max(1) };
    let (base, _) = shape.levels();
    let mut parts = Vec::with_capacity(slices as usize);
    let (mut total, mut rows, mut row_bytes) = (0u64, 0u32, 0u64);
    for slice in 0..slices {
        let sub = subresource(shape, hosted, level, slice)?;
        let mut f = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let mut bytes = 0u64;
        total = total.next_multiple_of(PLACEMENT);
        // SAFETY: outputs for one subresource.
        unsafe {
            host.device.GetCopyableFootprints(d, sub, 1, total, Some(&mut f), Some(&mut rows), Some(&mut row_bytes), Some(&mut bytes));
        }
        if bytes == u64::MAX || bytes == 0 {
            return None;
        }
        total += bytes;
        parts.push((sub, f));
    }
    let host_level = level.checked_sub(base)?;
    let depth = if three_d { (u32::from(d.DepthOrArraySize) >> host_level).max(1) } else { slices };
    Some(Plan {
        parts,
        total,
        rows,
        row_bytes: u32::try_from(row_bytes).ok()?,
        width: u32::try_from((d.Width >> host_level).max(1)).ok()?,
        height: (d.Height >> host_level).max(1),
        depth,
    })
}

/// The pieces `parts` (footprints from `base`) as one plain image: per
/// piece, per depth slice, `rows` rows of `row_bytes`.
///
/// # Safety
/// `base` holds every footprint.
unsafe fn tight(base: *const u8, parts: &[(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)], rows: u32, row_bytes: u32) -> Vec<u8> {
    let (rows, row_bytes) = (rows as usize, row_bytes as usize);
    let mut out = Vec::with_capacity(parts.iter().map(|(_, f)| f.Footprint.Depth as usize * rows * row_bytes).sum());
    for (_, f) in parts {
        let pitch = f.Footprint.RowPitch as usize;
        for row in 0..f.Footprint.Depth as usize * rows {
            // SAFETY: the caller's.
            let from = unsafe { std::slice::from_raw_parts(base.add(f.Offset as usize + row * pitch), row_bytes) };
            out.extend_from_slice(from);
        }
    }
    out
}

/// [`tight`] for upload memory, which the CPU maps write-combined: plain
/// loads there are not cached and go a few bytes at a time (megabytes of
/// rows took tens of milliseconds), so the rows are read with streaming
/// loads (`movntdqa`), 64 bytes at a time, where the CPU has them.
///
/// # Safety
/// `base` holds every footprint, and nothing writes them during the read.
unsafe fn tight_from_upload(
    base: *const u8,
    parts: &[(u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT)],
    rows: u32,
    row_bytes: u32,
) -> Vec<u8> {
    #[cfg(target_arch = "x86_64")]
    if std::is_x86_feature_detected!("sse4.1") {
        let (rows, row_bytes) = (rows as usize, row_bytes as usize);
        let total = parts.iter().map(|(_, f)| f.Footprint.Depth as usize * rows * row_bytes).sum();
        let mut out = vec![0u8; total];
        let mut at = 0;
        for (_, f) in parts {
            let pitch = f.Footprint.RowPitch as usize;
            for row in 0..f.Footprint.Depth as usize * rows {
                // SAFETY: the caller's for the source; `out` has `total`
                // bytes, the rows' sum, and SSE4.1 was checked for.
                unsafe { stream_read(out.as_mut_ptr().add(at), base.add(f.Offset as usize + row * pitch), row_bytes) };
                at += row_bytes;
            }
        }
        return out;
    }
    // SAFETY: the caller's.
    unsafe { tight(base, parts, rows, row_bytes) }
}

/// Copies `len` bytes from `from`, in write-combined memory, to `to`: the
/// bytes up to a 16-byte boundary of `from` and those after the last one
/// plainly, the rest with streaming loads.
///
/// # Safety
/// `from` and `to` hold `len` bytes each and do not overlap.
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "sse4.1")]
unsafe fn stream_read(to: *mut u8, from: *const u8, len: usize) {
    use std::arch::x86_64::{__m128i, _mm_storeu_si128, _mm_stream_load_si128};
    let head = from.align_offset(16).min(len);
    // SAFETY: the caller's, for every copy and load below: each stays in `len`.
    unsafe {
        std::ptr::copy_nonoverlapping(from, to, head);
        let mut at = head;
        while at + 64 <= len {
            let src = from.add(at) as *const __m128i;
            let (a, b, c, d) = (
                _mm_stream_load_si128(src),
                _mm_stream_load_si128(src.add(1)),
                _mm_stream_load_si128(src.add(2)),
                _mm_stream_load_si128(src.add(3)),
            );
            let dst = to.add(at) as *mut __m128i;
            _mm_storeu_si128(dst, a);
            _mm_storeu_si128(dst.add(1), b);
            _mm_storeu_si128(dst.add(2), c);
            _mm_storeu_si128(dst.add(3), d);
            at += 64;
        }
        while at + 16 <= len {
            _mm_storeu_si128(to.add(at) as *mut __m128i, _mm_stream_load_si128(from.add(at) as *const __m128i));
            at += 16;
        }
        std::ptr::copy_nonoverlapping(from.add(at), to.add(at), len - at);
    }
}

#[cfg(test)]
mod upload_read_tests {
    use super::*;

    fn part(offset: u64, depth: u32, pitch: u32) -> (u32, D3D12_PLACED_SUBRESOURCE_FOOTPRINT) {
        let mut f = D3D12_PLACED_SUBRESOURCE_FOOTPRINT { Offset: offset, ..Default::default() };
        f.Footprint.Depth = depth;
        f.Footprint.RowPitch = pitch;
        (0, f)
    }

    #[test]
    fn rows_read_from_upload_memory_are_the_rows_read_plainly() {
        let source: Vec<u8> = (0..64 * 1024u32).map(|n| (n.wrapping_mul(2_654_435_761) >> 13) as u8).collect();
        // Rows of every length around the 16- and 64-byte steps, at offsets
        // on and off a 16-byte boundary, over pieces of one and two slices.
        for row_bytes in [1u32, 15, 16, 17, 63, 64, 65, 200, 1000] {
            for offset in [0u64, 3, 16, 77] {
                let parts = [part(offset, 1, 1024), part(offset + 8192, 2, 1040)];
                // SAFETY: every footprint lies in `source`.
                let (plain, streamed) = unsafe {
                    (tight(source.as_ptr(), &parts, 3, row_bytes), tight_from_upload(source.as_ptr(), &parts, 3, row_bytes))
                };
                assert_eq!(streamed, plain, "rows of {row_bytes} bytes from offset {offset}");
            }
        }
    }
}

/// At the end of a place on this thread (`crate::streamed::placed`, with
/// the place's chunks, title addresses and bytes): the 4 KiB pages of the
/// streaming arena that lie wholly inside the ranges of the loaded
/// textures handed out on this thread since its last place, ranges that
/// touch taken as one, sorted and apart. A range is taken only while its
/// handle lives and when it lies inside one of the chunks and the arena;
/// the thread's notes go here whatever they were.
pub(crate) fn placed_pages(chunks: &[(usize, usize)]) -> Vec<(usize, usize)> {
    const SMALL: usize = 4096;
    let notes = NOTES.with(|n| std::mem::take(&mut *n.borrow_mut()));
    if notes.is_empty() {
        return Vec::new();
    }
    let live: Vec<bool> = with_mips(|m| notes.iter().map(|&(h, ..)| record(m, h).is_ok_and(|r| r.loaded.is_some())).collect());
    let mut ranges = Vec::with_capacity(notes.len());
    for (&(_, at, len), live) in notes.iter().zip(live) {
        if !crate::pager::in_arena(at, len.max(1)) {
            add(OUTSIDE_ARENA, 1);
            add(OUTSIDE_BYTES, len as u64);
            continue;
        }
        if !live || !chunks.iter().any(|&(c, n)| at >= c && at + len <= c + n) {
            add(NOTES_UNUSED, 1);
            continue;
        }
        ranges.push((at, at + len));
    }
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (a, b) in ranges {
        match merged.last_mut() {
            Some(last) if a <= last.1 => last.1 = last.1.max(b),
            _ => merged.push((a, b)),
        }
    }
    let noted: usize = merged.iter().map(|&(a, b)| b - a).sum();
    let pages: Vec<(usize, usize)> = merged
        .into_iter()
        .filter_map(|(a, b)| {
            let (a, b) = (a.next_multiple_of(SMALL), b / SMALL * SMALL);
            (a < b).then_some((a, b))
        })
        .collect();
    let given: usize = pages.iter().map(|&(a, b)| b - a).sum();
    add(SHARED_BYTES, (noted - given) as u64);
    pages
}

/// Bytes of loaded textures' pages given up since the start ([`given_up`]),
/// in every build.
static GIVEN_UP: AtomicU64 = AtomicU64::new(0);

/// The pages [`placed_pages`] gave were given up to the system: `discarded`
/// bytes by `DiscardVirtualMemory`, `reset` by `MEM_RESET`, `refused` by
/// neither (said once).
pub(crate) fn given_up(discarded: u64, reset: u64, refused: u64) {
    GIVEN_UP.fetch_add(discarded + reset, Relaxed);
    add(DISCARDED_BYTES, discarded);
    add(RESET_BYTES, reset);
    if refused > 0 {
        premise(NOT_GIVEN, || format!("{refused:#x} bytes of loaded textures' pages the system would not take back"));
    }
}

/// [`GIVEN_UP`].
pub(crate) fn given_up_bytes() -> u64 {
    GIVEN_UP.load(Relaxed)
}

/// The premises ([`premise`]): a handle not known (not of a handle's
/// shape, or never handed out); used after its release; a view or object
/// of another description than the handle's; bytes landing past a
/// buffer, at a handle, or twice in a buffer (requests that overlap); a
/// buffer never completed; a level's place in the layout disagreeing with a read
/// or a loaded texture's bytes; a read or issue with no change open; a
/// handle of one kind used as the other; an object at a loaded handle in a
/// layout that writes; a loaded handle's object mapped; a texture view or
/// object in the streaming arena; a CPU reader's texture with an object; a
/// level not read back; pages the system would not take back; of the kept
/// textures (module comment): a mip texture with no name; a name found
/// with another description; a read of a change answered from the store; a
/// piece detiled again that differs from what filled the found texture; no
/// budget reported for the card.
const UNKNOWN: usize = 0;
const STALE: usize = 1;
const OTHER_DESC: usize = 2;
const OUTSIDE: usize = 3;
const UNLANDED: usize = 4;
const PLACE: usize = 5;
const NO_CHANGE: usize = 6;
const OTHER_KIND: usize = 7;
const LAYOUT: usize = 8;
const MAPPED: usize = 9;
const ARENA: usize = 10;
const READ_OBJECT: usize = 11;
const NOT_READ: usize = 12;
const NOT_GIVEN: usize = 13;
const KEPT_UNNAMED: usize = 14;
const KEPT_OTHER_DESC: usize = 15;
const KEPT_READ: usize = 16;
const KEPT_DIFFERENT: usize = 17;
const KEPT_NO_BUDGET: usize = 18;
const PREMISES: usize = 19;
const PREMISE_NAMES: [&str; PREMISES] = [
    "a handle not known",
    "a handle used after its release",
    "a view or an object of another description than the handle's",
    "bytes landing past a transient buffer, at a handle, or twice in a buffer",
    "a buffer never completed (a view of levels whose reads have not landed, a release with reads to land, a failed read)",
    "a level's place in the layout disagreeing with a read's or a loaded texture's bytes or size",
    "a read or an issue with no change open",
    "a handle of one kind used as the other (a mip handle's call with a loaded handle, or the reverse)",
    "a resource object at a loaded handle asked for in a layout that writes",
    "a loaded handle's resource object mapped",
    "a texture view or object in a resource's chunk of the streaming arena (must be none: loaded textures are at their handles)",
    "a CPU reader's loaded texture with a resource object (its state is the title's lists')",
    "a loaded texture's level not read back",
    "loaded textures' pages the system would not take back",
    "a mip texture with no name (no file record for its texinfo, or the texinfo before its file's table): never kept",
    "a name found in the store with another description than the change's (the name does not name one texture)",
    "a read made for a change answered from the store",
    "a piece of a found texture detiled again differs from what filled it (CLANCY_KEPT_CHECK; expected 0)",
    "no budget reported for the card's memory (nothing is kept)",
];
/// Since the start, in every build.
static WRONG: [AtomicU64; PREMISES] = [const { AtomicU64::new(0) }; PREMISES];

/// A premise of the design found wrong: counted, said once per kind (with
/// `what`), in every build.
fn premise(kind: usize, what: impl FnOnce() -> String) {
    if WRONG[kind].fetch_add(1, Relaxed) == 0 {
        tracing::warn!(
            "mip handles: a premise is wrong: {}: {} (said once; counted in the line \"mip handles: premises\")",
            PREMISE_NAMES[kind],
            what()
        );
    }
}

// Per-frame counts (diagnostics builds).
const HANDED_WHOLE: usize = 0;
const HANDED_IN_PLACE: usize = 1;
const GROWN: usize = 2;
const SHRUNK: usize = 3;
const RELEASED: usize = 4;
const READS: usize = 5;
const READ_BYTES: usize = 6;
const DETILED_BYTES: usize = 7;
const CARD_COPIES: usize = 8;
const CARD_BYTES: usize = 9;
const VIEWS: usize = 10;
const VIEWS_DEVICE: usize = 11;
const EXCHANGED: usize = 12;
const SLOTS_REMADE: usize = 13;
const OBJECTS_ASKED: usize = 14;
const NO_UPLOAD: usize = 15;
const NOT_DETILED: usize = 16;
const LOADED_HANDED: usize = 17;
const LOADED_RELEASED: usize = 18;
const LOADED_BYTES: usize = 19;
const UNNAMED: usize = 20;
const OBJECTS_MADE: usize = 21;
const IMAGES_UPLOAD: usize = 22;
const IMAGES_CARD: usize = 23;
const WAIT_US: usize = 24;
const DISCARDED_BYTES: usize = 25;
const RESET_BYTES: usize = 26;
const SHARED_BYTES: usize = 27;
const OUTSIDE_ARENA: usize = 28;
const OUTSIDE_BYTES: usize = 29;
const NOTES_UNUSED: usize = 30;
const FROM_SHOWN: usize = 31;
const FROM_KEPT: usize = 32;
const NOT_FOUND: usize = 33;
const READS_SAVED: usize = 34;
const READ_BYTES_SAVED: usize = 35;
const KEPT_ENTERED: usize = 36;
const DROPPED: usize = 37;
const DROPPED_BYTES: usize = 38;
const SUPERSEDED: usize = 39;
const NOT_INDEXED: usize = 40;
const CHECK_COMPARED: usize = 41;
const CHECK_DIFFERENT: usize = 42;
const CHECK_UNCOMPARED: usize = 43;
const KEPT_PROTECTED: usize = 44;
const DROPPED_PROBATION: usize = 45;
const DROPPED_PROTECTED: usize = 46;
const BATCH_SMALL_PIECES: usize = 47;
const BATCH_SMALL_LOTS: usize = 48;
const DROPPED_PINNED: usize = 49;
const DROPPED_PINNED_BYTES: usize = 50;
const COUNTS: usize = 51;

static FRAME: [AtomicU64; COUNTS] = [const { AtomicU64::new(0) }; COUNTS];

#[inline]
fn add(i: usize, n: u64) {
    #[cfg(feature = "diagnostics")]
    FRAME[i].fetch_add(n, Relaxed);
    #[cfg(not(feature = "diagnostics"))]
    let _ = (i, n, &FRAME);
}

/// The drain made `n` slots showing a handle again (`Host::texture_send`).
pub(crate) fn remade(n: u64) {
    add(SLOTS_REMADE, n);
}

/// The periodic line, beside the allocator's (`crate::host`): in a
/// diagnostics build the handles' counts per frame; in every build the
/// premises found wrong since the start, when one of the counts moved since
/// the line last said them.
pub(crate) fn line(frames: f64) {
    #[cfg(feature = "diagnostics")]
    {
        let c: [f64; COUNTS] = std::array::from_fn(|i| FRAME[i].swap(0, Relaxed) as f64 / frames);
        let mb = |i: usize| c[i] / 1e6;
        if c.iter().any(|&n| n > 0.0) {
            let (live, buffers) = with_mips(|m| (m.slots.iter().filter(|s| s.record.is_some()).count(), m.buffers.len()));
            tracing::debug!(
                "mip handles per frame: handed out {:.2} whole, {:.2} in place; level sets grown {:.2}, shrunk {:.2}; \
                 released {:.2}; reads into transient buffers {:.2}, {:.2} MB; detiled {:.2} MB (reads with no upload \
                 memory {:.2}, slices not detiled {:.2}); card copies {:.1} subresources, {:.2} MB; views of handles \
                 {:.1}, through device 0x230 {:.2}; textures exchanged {:.2}, slots made again {:.1}; resource \
                 objects asked for at a handle {:.2}; now {live} handles, {buffers} buffers waiting for bytes",
                c[HANDED_WHOLE],
                c[HANDED_IN_PLACE],
                c[GROWN],
                c[SHRUNK],
                c[RELEASED],
                c[READS],
                mb(READ_BYTES),
                mb(DETILED_BYTES),
                c[NO_UPLOAD],
                c[NOT_DETILED],
                c[CARD_COPIES],
                mb(CARD_BYTES),
                c[VIEWS],
                c[VIEWS_DEVICE],
                c[EXCHANGED],
                c[SLOTS_REMADE],
                c[OBJECTS_ASKED],
            );
            let images = c[IMAGES_CARD].max(f64::MIN_POSITIVE);
            tracing::debug!(
                "loaded handles per frame: handed out {:.2}, released {:.2} ({:.2} named by nothing when made); detiled at the place {:.2} MB; resource objects made at a handle {:.2}; level images from upload memory {:.2}, read back from the card {:.2} (waited {:.3} ms each); pages given up {:.3} MB (discarded {:.3}, reset {:.3}); texture bytes on shared pages {:.3} MB; textures outside the arena {:.2} ({:.3} MB); noted textures not taken (released, or outside the place's chunks) {:.2}",
                c[LOADED_HANDED],
                c[LOADED_RELEASED],
                c[UNNAMED],
                mb(LOADED_BYTES),
                c[OBJECTS_MADE],
                c[IMAGES_UPLOAD],
                c[IMAGES_CARD],
                c[WAIT_US] / 1e3 / images,
                mb(DISCARDED_BYTES) + mb(RESET_BYTES),
                mb(DISCARDED_BYTES),
                mb(RESET_BYTES),
                mb(SHARED_BYTES),
                c[OUTSIDE_ARENA],
                mb(OUTSIDE_BYTES),
                c[NOTES_UNUSED],
            );
        }
        let (kept, kept_bytes, stored) = with_mips(|m| (m.store.kept.len(), m.store.kept_bytes, m.store.by_name.len()));
        let found = [
            FROM_SHOWN, FROM_KEPT, NOT_FOUND, KEPT_ENTERED, DROPPED, CHECK_COMPARED, CHECK_UNCOMPARED,
            KEPT_PROTECTED, BATCH_SMALL_LOTS,
        ];
        if kept > 0 || found.iter().any(|&i| c[i] > 0.0) {
            let card = crate::cardmem::figures().map_or("not reported".to_owned(), |f| {
                let heaps = crate::texheap::bytes().map_or(String::new(), |[heaps, taken]| {
                    format!(
                        "; the host textures' heaps: {} MB, {} MB of them free ({} MB asked free by the budget now)",
                        heaps >> 20,
                        heaps.saturating_sub(taken) >> 20,
                        (f.used + f.reserve()).saturating_sub(f.target()) >> 20
                    )
                });
                format!(
                    "{} MB in use against a target of {} MB (a budget of {} MB, the reserve {} MB){heaps}",
                    f.used >> 20,
                    f.target() >> 20,
                    f.budget >> 20,
                    f.reserve() >> 20
                )
            });
            tracing::debug!(
                "kept mip textures per frame: changes answered from a shown texture {:.2}, from a kept one {:.2}, not \
                 found {:.2}; reads not made {:.2}, {:.2} MB; textures kept {:.2}, dropped for the limit {:.2} ({:.2} \
                 MB), kept ones replaced by a new texture of their name {:.2}, new textures of a name shown elsewhere \
                 (not indexed) {:.2}; the check: pieces compared {:.1}, different {:.2} (expected 0), with nothing to \
                 compare {:.1}; lru2 protected entered {:.2}, dropped probation {:.2} protected {:.2}; \
                 detile batch-small {:.2} pieces in {:.2} lots; now {kept} kept textures, {:.1} MB, {} shown; \
                 the card: {card}",
                c[FROM_SHOWN],
                c[FROM_KEPT],
                c[NOT_FOUND],
                c[READS_SAVED],
                mb(READ_BYTES_SAVED),
                c[KEPT_ENTERED],
                c[DROPPED],
                mb(DROPPED_BYTES),
                c[SUPERSEDED],
                c[NOT_INDEXED],
                c[CHECK_COMPARED],
                c[CHECK_DIFFERENT],
                c[CHECK_UNCOMPARED],
                c[KEPT_PROTECTED],
                c[DROPPED_PROBATION],
                c[DROPPED_PROTECTED],
                c[BATCH_SMALL_PIECES],
                c[BATCH_SMALL_LOTS],
                kept_bytes as f64 / 1e6,
                stored - kept,
            );
        }
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = frames;
    // Said when a count moved since the line last said them: the counts
    // only rise, so their sum tells.
    static SAID: AtomicU64 = AtomicU64::new(0);
    let wrong: [u64; PREMISES] = std::array::from_fn(|i| WRONG[i].load(Relaxed));
    let sum: u64 = wrong.iter().sum();
    if sum != SAID.swap(sum, Relaxed) {
        let all: Vec<String> =
            wrong.iter().zip(PREMISE_NAMES).filter(|(n, _)| **n > 0).map(|(n, name)| format!("{name} {n}")).collect();
        tracing::warn!("mip handles: premises found wrong since the start (each said once): {}", all.join("; "));
    }
}

#[cfg(test)]
mod read_pool_tests {
    use super::{
        POOL_BYTES, POOL_CLASSES, Pool, class_of, detile_gate_class, detile_gate_key,
        detile_gate_share, pool_class,
    };

    #[test]
    fn a_read_takes_the_power_of_two_class_that_holds_it() {
        assert_eq!(class_of(1), Some((0, 4096)));
        assert_eq!(class_of(4096), Some((0, 4096)));
        assert_eq!(class_of(4097), Some((1, 8192)));
        assert_eq!(class_of(3 << 20), Some((10, 4 << 20)));
        assert_eq!(class_of(1 << (12 + POOL_CLASSES - 1)), Some((POOL_CLASSES - 1, 1 << (12 + POOL_CLASSES - 1))));
        assert_eq!(class_of((1 << (12 + POOL_CLASSES - 1)) + 1), None);
    }

    #[test]
    fn no_class_is_taken_with_the_pool_off_or_past_the_largest() {
        assert_eq!(pool_class(10_000, false), None);
        assert_eq!(pool_class(10_000, true), Some((2, 16 << 10)));
        assert_eq!(pool_class((1 << (12 + POOL_CLASSES - 1)) + 1, true), None);
    }

    #[test]
    fn blocks_given_back_are_taken_again_by_their_class_up_to_the_cap() {
        let mut pool = Pool::new();
        assert_eq!(pool.take(3, 32 << 10), None);
        assert!(pool.give(3, 32 << 10, 0x1000));
        assert!(pool.give(3, 32 << 10, 0x2000));
        assert_eq!(pool.bytes, 64 << 10);
        // Another class has none.
        assert_eq!(pool.take(4, 64 << 10), None);
        assert_eq!(pool.take(3, 32 << 10), Some(0x2000));
        assert_eq!(pool.take(3, 32 << 10), Some(0x1000));
        assert_eq!(pool.take(3, 32 << 10), None);
        assert_eq!(pool.bytes, 0);
        // Past the cap, the caller frees the block.
        let big = POOL_BYTES / 2;
        assert!(pool.give(15, big, 0x10_0000));
        assert!(pool.give(15, big, 0x20_0000));
        assert!(!pool.give(0, 4096, 0x3000));
        assert_eq!(pool.bytes, POOL_BYTES);
    }

    #[test]
    fn detile_gate_class_counts_only_small_and_tail() {
        assert_eq!(detile_gate_class(false, 0), None);
        assert_eq!(detile_gate_class(false, 1), Some(0));
        assert_eq!(detile_gate_class(false, (16 << 10) - 1), Some(0));
        assert_eq!(detile_gate_class(false, 16 << 10), None);
        assert_eq!(detile_gate_class(false, 64 << 10), None);
        assert_eq!(detile_gate_class(true, 1), Some(1));
        assert_eq!(detile_gate_class(true, 64 << 10), Some(1));
        assert_eq!(detile_gate_class(true, (64 << 10) + 1), None);
        assert_eq!(detile_gate_class(true, 0), None);
    }

    #[test]
    fn detile_gate_key_names_everything_that_decides_the_bytes() {
        use clancy_formats::texture::{Desc, Dimension, Layout, Swizzle, Tail};
        let desc = Desc {
            dimension: Dimension::Tex2d,
            width: 64,
            height: 64,
            depth: 1,
            mips: 1,
            element_bytes: 4,
            block: 1,
            samples: 1,
            swizzle: Swizzle::SW_4KB_S,
        };
        let layout = Layout::new(&desc).unwrap();
        let m = layout.mips[0];
        let f = super::D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
        let key = detile_gate_key(&layout, &m, &f, 0, 64, 256, b"piece");
        assert_eq!(key, detile_gate_key(&layout, &m, &f, 0, 64, 256, b"piece"));
        // Another swizzle, another block: another detile, another key.
        let mut other = layout.clone();
        other.desc.swizzle = Swizzle::SW_4KB_D;
        assert_ne!(key, detile_gate_key(&other, &m, &f, 0, 64, 256, b"piece"));
        let mut other = layout.clone();
        other.desc.block = 4;
        assert_ne!(key, detile_gate_key(&other, &m, &f, 0, 64, 256, b"piece"));
        // The tail's z and the footprint's format are in the key too.
        let mut tail = m;
        tail.tail = Some(Tail { offset: 0, x: 0, y: 0, z: 1 });
        let mut tail_z = tail;
        tail_z.tail = Some(Tail { offset: 0, x: 0, y: 0, z: 2 });
        assert_ne!(
            detile_gate_key(&layout, &tail, &f, 0, 64, 256, b"piece"),
            detile_gate_key(&layout, &tail_z, &f, 0, 64, 256, b"piece")
        );
        // No tail and a tail at the origin detile differently and
        // must not share a key (their offset/x/y/z all read 0).
        let mut no_tail = m;
        no_tail.tail = None;
        let mut tail_origin = m;
        tail_origin.tail = Some(Tail { offset: 0, x: 0, y: 0, z: 0 });
        assert_ne!(
            detile_gate_key(&layout, &no_tail, &f, 0, 64, 256, b"piece"),
            detile_gate_key(&layout, &tail_origin, &f, 0, 64, 256, b"piece")
        );
        let mut format = f;
        format.Footprint.Format.0 = 28;
        assert_ne!(key, detile_gate_key(&layout, &m, &format, 0, 64, 256, b"piece"));
    }

    #[test]
    fn detile_gate_share_splits_the_batch_by_bytes() {
        assert_eq!(detile_gate_share(100, 1, 4), 25);
        assert_eq!(detile_gate_share(100, 4, 4), 100);
        assert_eq!(detile_gate_share(100, 1, 0), 0);
        assert_eq!(detile_gate_share(0, 1, 4), 0);
        // Saturating, never wrapping: the share stays bounded.
        assert_eq!(detile_gate_share(u64::MAX, u64::MAX, u64::MAX), 1);
    }

    /// With the pool off a read's buffer is the zeroed bytes of its own
    /// it was before the pool: no class, no spare room, every byte 0.
    #[test]
    fn a_buffer_with_the_pool_off_is_zeroed_bytes_of_its_own() {
        let memory = super::Memory::for_read_pool(10_000, false);
        assert!(!memory.pooled);
        assert_eq!(memory.cap, memory.len);
        // SAFETY: ours alone, and nothing writes it.
        assert!(unsafe { memory.bytes() }.iter().all(|&b| b == 0));
    }

    /// A buffer's bytes outlive the map's reference while a request holds
    /// them, and go back to the pool only with the last.
    #[test]
    fn a_pooled_block_goes_back_with_its_last_reference() {
        let memory = super::Memory::for_read_pool(10_000, true);
        assert!(memory.pooled);
        assert_eq!(memory.len, 10_000);
        assert_eq!(memory.cap, 16 << 10);
        let held = memory.clone();
        drop(memory);
        // SAFETY: the held reference keeps the block; it is ours to write.
        unsafe { std::ptr::write_bytes(held.at, 0x5A, held.len) };
        drop(held);
        // A second buffer of the class works whether it reuses the block or not.
        let next = super::Memory::for_read_pool(9_000, true);
        // SAFETY: as above.
        unsafe { std::ptr::write_bytes(next.at, 0, next.len) };
        assert!(next.cap >= next.len);
    }
}

#[cfg(test)]
mod mips_drain_tests {
    use super::{OpMeta, front_first, group_ops, select_groups, select_groups_boost};

    fn meta(handle: u64, frame: u64, bytes: u64, ready: bool, shows: bool) -> OpMeta {
        OpMeta { handle, frame, bytes, ready, shows }
    }

    /// One whole group of `handle` in one op, for the selection tests.
    fn group(handle: u64, frame: u64, bytes: u64, ready: bool) -> OpMeta {
        meta(handle, frame, bytes, ready, true)
    }

    #[test]
    fn groups_are_atomic_per_handle_and_close_at_shows() {
        let metas = [
            meta(1, 10, 100, false, false),
            meta(2, 10, 50, false, false),
            meta(1, 11, 0, false, true),
            meta(1, 12, 30, true, false),
            meta(2, 12, 0, false, true),
            meta(1, 13, 0, true, true),
        ];
        let groups = group_ops(&metas);
        assert_eq!(groups.len(), 3);
        // Interleaved handles keep their own ops, in queue order; a
        // handle's next change is another group behind its shows.
        assert_eq!(groups[0].handle, 1);
        assert_eq!(groups[0].ops, [0, 2]);
        assert_eq!((groups[0].frame, groups[0].bytes, groups[0].ready), (10, 100, false));
        assert_eq!(groups[1].handle, 2);
        assert_eq!(groups[1].ops, [1, 4]);
        assert_eq!(groups[2].handle, 1);
        assert_eq!(groups[2].ops, [3, 5]);
        assert_eq!((groups[2].frame, groups[2].bytes, groups[2].ready), (12, 30, true));
        assert!(group_ops(&[]).is_empty());
    }

    #[test]
    fn later_groups_of_a_handle_go_when_the_cap_has_room() {
        // Completude: with room under the cap, a handle's second
        // group records in the same drain, behind its first (and,
        // under an ordering, behind the other handles' first groups:
        // no handle's later change jumps another handle's head).
        // Before, only the first group of each handle was eligible,
        // so a second change waited a whole submission however much
        // cap/budget was left.
        let groups = group_ops(&[
            group(1, 0, 900, false),
            group(1, 1, 10, true),
            group(2, 1, 10, false),
        ]);
        assert_eq!(select_groups(&groups, Some(10_000), false, true, false), [0, 2, 1]);
        assert_eq!(select_groups(&groups, Some(10_000), true, false, false), [0, 2, 1]);
        // No cap (a time budget alone bounds the drain, spent
        // recording): every group goes, in queue order.
        assert_eq!(select_groups(&groups, None, false, false, false), [0, 1, 2]);
        assert_eq!(select_groups(&groups, None, false, true, true), [0, 2, 1]);
        // A cap spent by the first groups still defers the rest:
        // 900 + 10 reaches 905, so the second group of handle 1
        // waits for the next drain, in queue order.
        assert_eq!(select_groups(&groups, Some(905), false, true, false), [0, 2]);
    }

    #[test]
    fn visible_later_group_does_not_starve_invisible_heads() {
        // Anti-starvation with visible_prio: the visible handle's
        // second group goes only after every handle's first group,
        // so a stream of visible changes cannot keep an invisible
        // head waiting drain after drain.
        let mut groups = group_ops(&[
            group(1, 0, 10, false),
            group(1, 1, 10, true),
            group(2, 1, 10, false),
            group(3, 1, 10, false),
        ]);
        groups[0].visible = true;
        groups[1].visible = true;
        assert_eq!(select_groups(&groups, None, false, false, true), [0, 2, 3, 1]);
        // Under a cap of 25 the invisible heads still go before it.
        assert_eq!(select_groups(&groups, Some(25), false, false, true), [0, 2, 3]);
    }

    #[test]
    fn deadline_first_copy_jumps_a_younger_refill() {
        // The refill queued first (frame 1, due 17); the first copy
        // queued at frame 10 is due at once, past the guaranteed
        // head. Mirrors the events' drain's deadline tests.
        let groups = group_ops(&[
            group(1, 0, 500, true),
            group(2, 1, 10, true),
            group(3, 10, 900, false),
        ]);
        assert_eq!(select_groups(&groups, Some(10_000), true, false, false), [0, 2, 1]);
    }

    #[test]
    fn deadline_old_refill_still_beats_a_new_first_copy() {
        // A refill due at 16 before a first copy that arrived at
        // 20: EDF, not class-absolute, so refills do not starve.
        let groups = group_ops(&[
            group(1, 0, 500, false),
            group(2, 20, 10, false),
            group(3, 0, 900, true),
        ]);
        assert_eq!(select_groups(&groups, Some(10_000), true, false, false), [0, 2, 1]);
    }

    #[test]
    fn cap_takes_the_head_whole_and_stops_at_the_budget() {
        // A head larger than the cap still goes whole (atomicity
        // and progress); nothing behind it starts.
        let groups = group_ops(&[
            group(1, 0, 900, false),
            group(2, 0, 10, false),
            group(3, 0, 10, false),
        ]);
        assert_eq!(select_groups(&groups, Some(100), false, true, false), [0]);
        // Under the cap before the second group, over it after:
        // the second starts, the third waits.
        assert_eq!(select_groups(&groups, Some(905), false, true, false), [0, 1]);
        assert_eq!(select_groups(&groups, Some(920), false, true, false), [0, 1, 2]);
    }

    #[test]
    fn prio_smallest_first_after_the_head_else_fifo() {
        let groups = group_ops(&[
            group(1, 0, 100, false),
            group(2, 0, 50, false),
            group(3, 0, 10, false),
            group(4, 0, 50, false),
        ]);
        // Smallest first past the head; the two 50s keep FIFO.
        assert_eq!(select_groups(&groups, None, false, true, false), [0, 2, 1, 3]);
        assert_eq!(select_groups(&groups, None, false, false, false), [0, 1, 2, 3]);
        // Deadline replaces prio when both are set: all due at 0,
        // size breaks the tie, the same order here by construction
        // of the frames; a later small first copy proves it above.
        assert_eq!(select_groups(&groups, None, true, true, false), [0, 2, 1, 3]);
    }

    #[test]
    fn deferred_groups_keep_their_order_and_requeue_ahead_of_arrivals() {
        let groups = group_ops(&[
            group(1, 0, 100, false),
            group(2, 0, 90, false),
            group(3, 0, 80, false),
            group(4, 0, 70, false),
        ]);
        let taken = select_groups(&groups, Some(150), false, false, false);
        assert_eq!(taken, [0, 1]);
        let deferred: Vec<usize> =
            (0..groups.len()).filter(|at| !taken.contains(at)).collect();
        assert_eq!(deferred, [2, 3], "queue order kept for the next drain");
        assert_eq!(front_first(vec![2, 3], vec![4, 5]), [2, 3, 4, 5]);
        assert_eq!(front_first(Vec::<u32>::new(), vec![4]), [4]);
        assert_eq!(front_first(vec![2], Vec::<u32>::new()), [2]);
    }

    /// Offline lock-hold bench (ignored; run with `--ignored
    /// --nocapture`): a producer pushing to a queue mutex while the
    /// drain groups+selects 20k groups, selection under the lock
    /// (today) against swapped out (CLANCY_MIPS_TAKE_UNLOCKED's
    /// shape). Synthetic: it prices the lock hold, not the game.
    #[test]
    #[ignore]
    fn bench_take_lock_hold_vs_unlocked() {
        use std::sync::{Arc, Mutex};
        use std::time::Instant;
        let metas: Vec<OpMeta> = (0..20_000u64)
            .map(|i| group(i % 5_000, i % 64, 1_024 + (i % 97) * 512, i % 3 == 0))
            .collect();
        for unlocked in [false, true] {
            let queue = Arc::new(Mutex::new(Vec::<u64>::new()));
            let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let producer = {
                let (queue, stop) = (queue.clone(), stop.clone());
                std::thread::spawn(move || {
                    let mut waits = Vec::new();
                    let mut n = 0u64;
                    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                        let began = Instant::now();
                        queue.lock().unwrap().push(n);
                        waits.push(began.elapsed().as_nanos() as u64);
                        n += 1;
                        std::hint::spin_loop();
                    }
                    waits
                })
            };
            let began = Instant::now();
            let mut taken_total = 0usize;
            for _ in 0..50 {
                if unlocked {
                    let groups = group_ops(&metas);
                    taken_total += select_groups_boost(
                        &groups,
                        Some(12 << 20),
                        true,
                        false,
                        true,
                        true,
                        64,
                        0,
                    )
                    .len();
                } else {
                    let _guard = queue.lock().unwrap();
                    let groups = group_ops(&metas);
                    taken_total += select_groups_boost(
                        &groups,
                        Some(12 << 20),
                        true,
                        false,
                        true,
                        true,
                        64,
                        0,
                    )
                    .len();
                }
            }
            let wall = began.elapsed();
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            let mut waits = producer.join().unwrap();
            waits.sort_unstable();
            let pct = |q: f64| waits[((waits.len() as f64 * q) as usize).min(waits.len() - 1)];
            println!(
                "bench_take_lock_hold unlocked={unlocked} rounds=50 groups=20000 taken={taken_total} wall_ms={:.1} producer_pushes={} push_p50_ns={} push_p95_ns={} push_max_ns={}",
                wall.as_secs_f64() * 1000.0,
                waits.len(),
                pct(0.50),
                pct(0.95),
                waits.last().copied().unwrap_or(0),
            );
        }
    }

    #[test]
    fn selection_of_nothing_and_of_one() {
        assert!(select_groups(&[], Some(100), true, true, true).is_empty());
        let groups = group_ops(&[group(7, 3, 10, false)]);
        assert_eq!(select_groups(&groups, Some(1), true, true, true), [0]);
    }

    #[test]
    fn visible_prio_elevates_showing_handles_without_starving_head() {
        let mut groups = group_ops(&[
            group(1, 0, 100, false),
            group(2, 0, 10, true),
            group(3, 0, 500, true),
        ]);
        groups[2].visible = true;
        // Head 0 (invisible) still goes first (anti-starvation), then
        // visible handle 3 beats smaller invisible handle 2.
        assert_eq!(select_groups(&groups, None, false, true, true), [0, 2, 1]);
        assert_eq!(select_groups(&groups, None, false, false, true), [0, 2, 1]);
    }

    #[test]
    fn visible_prio_combines_with_deadline_and_cap() {
        let mut groups = group_ops(&[
            group(1, 0, 50, true),
            group(2, 0, 40, false),
            group(3, 5, 40, true),
        ]);
        groups[2].visible = true;
        // Under cap=90 with deadline+visible_prio: head 0 (50 B) goes first,
        // leaving 40 B; visible handle 3 jumps invisible earlier-deadline
        // handle 2.
        assert_eq!(select_groups(&groups, Some(90), true, false, true), [0, 2]);
        // Without visible_prio, invisible earlier-deadline handle 2 wins.
        assert_eq!(select_groups(&groups, Some(90), true, false, false), [0, 1]);
    }

    #[test]
    fn expected_boost_tiers_placeholder_first_and_escalates_age() {
        // Head (invisible refill) still goes first; then visible
        // placeholder beats visible refill beats invisible first copy.
        let mut groups = group_ops(&[
            group(1, 100, 100, true),
            group(2, 100, 10, true),
            group(3, 100, 10, false),
            group(4, 100, 10, true),
            group(5, 100, 10, false),
        ]);
        groups[2].visible = true;
        groups[2].slots = 1;
        groups[3].visible = true;
        groups[3].slots = 8;
        assert_eq!(
            select_groups_boost(&groups, None, false, false, false, true, 100, 0),
            [0, 2, 3, 4, 1]
        );
        // Slot count breaks a tier tie: 8 slots before 1.
        groups[1].visible = true;
        groups[1].ready = false;
        groups[1].slots = 8;
        assert_eq!(
            select_groups_boost(&groups, None, false, false, false, true, 100, 0),
            [0, 1, 2, 3, 4]
        );
        // Age escalation: an invisible refill queued at frame 0 is
        // top tier at frame 100 and jumps fresh placeholders.
        let mut aged = group_ops(&[group(1, 100, 100, true), group(2, 0, 10, true), group(3, 100, 10, false)]);
        aged[2].visible = true;
        assert_eq!(
            select_groups_boost(&aged, None, false, false, false, true, 100, 0),
            [0, 1, 2]
        );
        // Boost off: plain FIFO, exactly as before.
        assert_eq!(select_groups(&groups, None, false, false, false), [0, 1, 2, 3, 4]);
    }

    #[test]
    fn held_first_copy_beats_a_visible_refill_under_boost() {
        // V3.6 (Neon P0): a brand-new texture held in HELD is
        // visible with ready=false (tier 0); a refill of an
        // already-shown texture is visible with ready=true (tier
        // 1). Before the fix the new texture counted invisible
        // (tier 2) and the refill jumped it for ~32 frames.
        let mut groups = group_ops(&[
            group(1, 100, 100, true),
            group(2, 100, 10, true),
            group(3, 100, 10, false),
        ]);
        groups[1].visible = true;
        groups[1].slots = 8;
        groups[2].visible = true;
        groups[2].slots = 1;
        assert_eq!(
            select_groups_boost(&groups, None, true, false, true, true, 100, 0),
            [0, 2, 1]
        );
    }

    #[test]
    fn visible_extra_lets_visible_groups_past_the_cap_only() {
        // V4.04 CLANCY_DRAIN_VISIBLE_EXTRA_MB, FIFO path: cap 100
        // spent by 60+40; the visible group (50) still goes on a
        // 40-byte extra (one group may overshoot it), the invisible
        // one behind it does not.
        let mut groups = group_ops(&[
            group(1, 0, 60, true),
            group(2, 0, 40, true),
            group(3, 0, 50, false),
            group(4, 0, 10, false),
        ]);
        groups[2].visible = true;
        // Extra off: exactly the old selection.
        assert_eq!(
            select_groups_boost(&groups, Some(100), false, false, false, false, 0, 0),
            [0, 1]
        );
        assert_eq!(
            select_groups_boost(&groups, Some(100), false, false, false, false, 0, 40),
            [0, 1, 2]
        );
        // An invisible group never spends the extra, and does not
        // block a visible one behind it while the extra lasts.
        let mut groups = group_ops(&[
            group(1, 0, 100, true),
            group(2, 0, 10, false),
            group(3, 0, 50, false),
        ]);
        groups[2].visible = true;
        assert_eq!(
            select_groups_boost(&groups, Some(100), false, false, false, false, 0, 40),
            [0, 2]
        );
        // The extra is spent once: a second visible group past a
        // spent extra waits, however small. Ordered path too.
        let mut groups = group_ops(&[
            group(1, 0, 100, true),
            group(2, 0, 50, false),
            group(3, 0, 10, false),
        ]);
        groups[1].visible = true;
        groups[2].visible = true;
        assert_eq!(
            select_groups_boost(&groups, Some(100), false, false, true, false, 0, 40),
            [0, 1]
        );
        assert_eq!(
            select_groups_boost(&groups, Some(100), false, false, true, false, 0, 0),
            [0]
        );
    }

    #[test]
    fn uncapped_zero_budget_bypasses_select_even_with_visible_prio() {
        assert!(super::should_bypass_drain_select(None, std::time::Duration::ZERO));
        assert!(!super::should_bypass_drain_select(Some(1), std::time::Duration::ZERO));
        assert!(!super::should_bypass_drain_select(None, std::time::Duration::from_millis(1)));
        // Carry progress-only (Some(0)) still selects: the head goes.
        assert!(!super::should_bypass_drain_select(Some(0), std::time::Duration::ZERO));
    }
}
