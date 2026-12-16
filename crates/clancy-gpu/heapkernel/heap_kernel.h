// Heap-buffer pass kernel (hlslcpp3, K0/K1): the incremental SoA redesign of
// `draw::Picks` behind `CLANCY_HEAP_KERNEL` (default off, Rust fallback).
//
// One kernel per host heap. Rust keeps everything with side effects
// (resolution, mirror/driver calls, `Arc<Shadow>` lifetime, the
// unwatched/owned decision, list insertion); the kernel keeps only the
// bookkeeping that made the pass O(slots + |by_watch|) with hash/lock/
// allocation per item:
//
//   * slots in struct-of-arrays columns, dense index + free list;
//   * a watch-interval index (entries sorted by `lo`, segment tree of
//     max `hi`, stale entries validated against the SoA, mutations in a
//     bounded pending batch with amortized rebuild) so a change range
//     names its slots in O(log n + hits) instead of scanning every
//     watched range (probe 15/12: 74,588 keys scanned, 0.7 hit, ~1.43 ms);
//   * an entry index (ended view -> slots) maintained on mutation only;
//   * per-copy spans from endpoint counts (small retained arrays), so
//     emission is one bulk walk in copy order into a caller buffer.
//
// FFI contract: `extern "C"`, POD only, caller-owned buffers, status
// returns, no exceptions/RTTI/callbacks across the boundary, and memory
// never crosses it (the kernel allocates only its own arenas, retained
// across passes; the hot loop allocates nothing after warm-up, counted
// in `alloc_events`). Copy identity is the caller's handle
// `(gen << 32) | copy_idx`; the kernel never sees a `Shadow*`.
#ifndef CLANCY_HEAP_KERNEL_H
#define CLANCY_HEAP_KERNEL_H

#include <cstdint>

#ifdef __cplusplus
extern "C" {
#endif

#define HEAP_KERNEL_ABI_VERSION 1u

// Status codes. On HEAP_KERNEL_ERR_CAPACITY, `*out_len` holds the
// capacity the caller must provide and the call may be repeated.
enum HeapKernelStatus {
    HEAP_KERNEL_OK = 0,
    HEAP_KERNEL_ERR_NULL = 1,
    HEAP_KERNEL_ERR_CAPACITY = 2,
    HEAP_KERNEL_ERR_INVALID = 3,  // bad handle/gen/flags in an update
    HEAP_KERNEL_ERR_ALLOC = 4,
    HEAP_KERNEL_ERR_ABI = 5,
};

// One resolved slot, as Rust's `Picked` after resolution. `flags`:
// VALID (the slot record exists; without it the slot is removed),
// HAS_ENTRY, HAS_COPY. `watch` is always meaningful for a valid slot.
#define HEAP_KERNEL_UPDATE_VALID 1u
#define HEAP_KERNEL_UPDATE_HAS_ENTRY 2u
#define HEAP_KERNEL_UPDATE_HAS_COPY 4u

struct HeapKernelUpdate {
    uint32_t slot;
    uint32_t flags;
    uint32_t entry;
    uint32_t reserved;
    uint64_t watch_lo;
    uint64_t watch_hi;
    uint64_t copy_handle;  // (gen << 32) | copy_idx, when HAS_COPY
    uint64_t from;
    uint64_t to;
};

// A changed title-memory range `[lo, hi)` (joined by the caller).
struct HeapKernelRange {
    uint64_t lo;
    uint64_t hi;
};

// One emitted span: refresh `[from, to)` of `copy_handle`.
struct HeapKernelSpan {
    uint64_t copy_handle;
    uint64_t from;
    uint64_t to;
};

// Cumulative counters; `struct_size` versions the layout.
struct HeapKernelCounters {
    uint32_t struct_size;
    uint32_t reserved;
    uint64_t queries;
    uint64_t candidates;
    uint64_t named_added;
    uint64_t ended_added;
    uint64_t watch_added;
    uint64_t index_nodes;     // segment-tree nodes visited by queries
    uint64_t pending_scanned; // pending watch entries scanned by queries
    uint64_t stale_skipped;   // index entries that no longer match the SoA
    uint64_t rebuilds;
    uint64_t applies;
    uint64_t apply_changed;
    uint64_t emits;
    uint64_t spans_emitted;
    uint64_t alloc_events;  // internal arena growths (hot loop: must stay flat)
    uint64_t slots_live;
    uint64_t copies_live;
    uint64_t watch_index;   // entries in the sorted watch index
    uint64_t watch_pending; // entries waiting for the next rebuild
};

uint32_t heap_kernel_abi_version(void);
// Sizes the Rust side static-asserts against its repr(C) mirrors.
uint32_t heap_kernel_update_size(void);
uint32_t heap_kernel_span_size(void);
uint32_t heap_kernel_counters_size(void);

void* heap_kernel_create(void);
void heap_kernel_destroy(void* kernel);

// Candidates for one pass: `named` (title wrote the slot) union slots
// whose entry is in `ended` union slots whose watch meets a range in
// `changes` (joined, sorted, disjoint). Written sorted ascending,
// deduplicated -- the order the Rust pass resolves in. With
// `all_known != 0`, every live slot instead (the caller unions the
// heap's own slot list for a complete pass).
int32_t heap_kernel_query(void* kernel, const uint32_t* named, uint32_t named_len,
                          const uint32_t* ended, uint32_t ended_len,
                          const HeapKernelRange* changes, uint32_t changes_len,
                          uint32_t all_known, uint32_t* out, uint32_t out_cap,
                          uint32_t* out_len);

// Applies resolved updates in batch; unchanged slots are skipped inside
// (same entry/watch/copy/range). A handle whose gen does not match a
// live copy slot's gen is HEAP_KERNEL_ERR_INVALID. A failed batch is
// not rolled back: the caller disables the kernel and falls back to
// its Rust shadow, discarding this kernel's state.
int32_t heap_kernel_apply(void* kernel, const HeapKernelUpdate* updates, uint32_t len);

// Every live copy's span, in copy_idx order, into the caller buffer.
int32_t heap_kernel_emit(void* kernel, HeapKernelSpan* out, uint32_t out_cap,
                         uint32_t* out_len);

int32_t heap_kernel_counters(void* kernel, HeapKernelCounters* out);

#ifdef __cplusplus
}  // extern "C"
#endif

#endif  // CLANCY_HEAP_KERNEL_H
