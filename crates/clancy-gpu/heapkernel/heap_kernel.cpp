// See heap_kernel.h. Portable C++17, no Win32/D3D headers, so the same
// source builds under MSVC (cc, like d3d12ma) and in offline tests.
#include "heap_kernel.h"

#include <algorithm>
#include <cstddef>
#include <iterator>
#include <new>
#include <unordered_map>
#include <utility>
#include <vector>

namespace {

// Pending watch entries are scanned linearly per query, so the batch
// is bounded: past kPendingMax it is merged into the sorted index
// (sort the batch, one linear merge -- no full re-sort). Only watch
// changes enter the batch; same-watch updates cost the index nothing.
// A full rebuild from the SoA happens only when stale entries (watch
// moved/removed since) exceed a quarter of the index. 4096 balances
// the linear pending scan (~2k entries average) against merge cost
// (one linear pass over the index): at the probe's 419 changed
// slots/pass worst case that is a merge every ~10 passes; K0 counters
// (watch_pending, rebuilds) measure the real churn before K1.
constexpr std::size_t kPendingMax = 4096;

struct WatchEntry {
    uint64_t lo;
    uint64_t hi;
    uint32_t slot_idx;
    uint32_t reserved;
};

struct CopyState {
    uint32_t gen = 0;
    uint32_t refs = 0;  // live slots reading this copy
    uint64_t min_from = 0;
    uint64_t max_to = 0;
    // Endpoint counts, small (views per copy ~13 at probe scale) and
    // retained across gen reuse: linear search beats a tree here and
    // the capacity is the arena.
    std::vector<std::pair<uint64_t, uint32_t>> from_counts;
    std::vector<std::pair<uint64_t, uint32_t>> to_counts;
};

bool meets_ranges(const HeapKernelRange* ranges, uint32_t len, uint64_t lo, uint64_t hi) {
    // Ranges are joined: sorted and disjoint, so ends are sorted too.
    uint32_t a = 0, b = len;
    while (a < b) {
        uint32_t mid = a + (b - a) / 2;
        if (ranges[mid].hi <= lo) {
            a = mid + 1;
        } else {
            b = mid;
        }
    }
    return a < len && ranges[a].lo < hi;
}

struct Kernel {
    // Slot SoA columns, dense by slot_idx; `slot_index` maps the
    // title's slot id to its column. Freed columns are reused.
    std::unordered_map<uint32_t, uint32_t> slot_index;
    std::vector<uint32_t> free_slots;
    std::vector<uint32_t> slot_id;
    std::vector<uint32_t> slot_flags;  // VALID / HAS_ENTRY / HAS_COPY
    std::vector<uint32_t> slot_entry;
    std::vector<uint64_t> slot_watch_lo;
    std::vector<uint64_t> slot_watch_hi;
    std::vector<uint64_t> slot_copy;  // handle, when HAS_COPY
    std::vector<uint64_t> slot_from;
    std::vector<uint64_t> slot_to;
    std::vector<uint32_t> slot_seen;  // candidate dedup token
    uint32_t seen_token = 0;

    // Entry index: (entry, slot_idx) sorted, pending batch merged in
    // past the same bound as watch; stale entries validate out.
    std::vector<std::pair<uint32_t, uint32_t>> entry_index;
    std::vector<std::pair<uint32_t, uint32_t>> entry_pending;
    std::vector<std::pair<uint32_t, uint32_t>> entry_merge;
    uint64_t entry_stale = 0;
    std::vector<uint32_t> ended_sorted;  // query scratch, retained

    std::vector<CopyState> copies;  // by copy_idx (handle low half)

    // Watch index: sorted by lo + segment tree of max hi (size 2*pow2).
    std::vector<WatchEntry> watch_index;
    std::vector<uint64_t> watch_tree;
    std::vector<WatchEntry> watch_pending;
    std::vector<WatchEntry> watch_merge;  // merge target, retained
    uint64_t watch_stale = 0;  // index entries superseded since rebuild

    std::vector<uint32_t> scratch;  // query candidates, retained

    HeapKernelCounters counters{};

    Kernel() {
        counters.struct_size = sizeof(HeapKernelCounters);
        slot_index.reserve(1 << 15);
    }

    template <typename T>
    void note_growth(const std::vector<T>& v) {
        if (v.size() == v.capacity()) {
            counters.alloc_events += 1;
        }
    }

    void endpoint_add(std::vector<std::pair<uint64_t, uint32_t>>& counts, uint64_t at) {
        for (auto& [value, n] : counts) {
            if (value == at) {
                n += 1;
                return;
            }
        }
        note_growth(counts);
        counts.emplace_back(at, 1);
    }

    // Returns true when the endpoint's count reached zero and it left.
    bool endpoint_remove(std::vector<std::pair<uint64_t, uint32_t>>& counts, uint64_t at) {
        for (std::size_t i = 0; i < counts.size(); ++i) {
            if (counts[i].first == at) {
                if (--counts[i].second == 0) {
                    counts[i] = counts.back();
                    counts.pop_back();
                    return true;
                }
                return false;
            }
        }
        return false;  // inconsistent input is the caller's fallback path
    }

    void copy_detach(uint64_t handle, uint64_t from, uint64_t to) {
        CopyState& copy = copies[static_cast<uint32_t>(handle)];
        bool from_gone = endpoint_remove(copy.from_counts, from);
        bool to_gone = endpoint_remove(copy.to_counts, to);
        if (--copy.refs == 0) {
            counters.copies_live -= 1;
            copy.min_from = 0;
            copy.max_to = 0;
            return;
        }
        if (from_gone && from == copy.min_from) {
            copy.min_from = copy.from_counts[0].first;
            for (const auto& [value, n] : copy.from_counts) {
                (void)n;
                copy.min_from = std::min(copy.min_from, value);
            }
        }
        if (to_gone && to == copy.max_to) {
            copy.max_to = copy.to_counts[0].first;
            for (const auto& [value, n] : copy.to_counts) {
                (void)n;
                copy.max_to = std::max(copy.max_to, value);
            }
        }
    }

    void copy_attach(uint64_t handle, uint64_t from, uint64_t to) {
        uint32_t idx = static_cast<uint32_t>(handle);
        if (idx >= copies.size()) {
            note_growth(copies);
            copies.resize(idx + 1);
        }
        CopyState& copy = copies[idx];
        if (copy.refs == 0) {
            // Fresh or retired slot: adopt the handle's generation.
            copy.gen = static_cast<uint32_t>(handle >> 32);
            copy.from_counts.clear();
            copy.to_counts.clear();
            copy.min_from = from;
            copy.max_to = to;
            counters.copies_live += 1;
        } else {
            copy.min_from = std::min(copy.min_from, from);
            copy.max_to = std::max(copy.max_to, to);
        }
        copy.refs += 1;
        endpoint_add(copy.from_counts, from);
        endpoint_add(copy.to_counts, to);
    }

    void entry_detach(uint32_t /*entry*/, uint32_t /*idx*/) {
        entry_stale += 1;  // its index entry no longer validates
    }

    void entry_attach(uint32_t entry, uint32_t idx) {
        note_growth(entry_pending);
        entry_pending.emplace_back(entry, idx);
    }

    void rebuild_entries() {
        entry_index.clear();
        for (uint32_t idx = 0; idx < slot_id.size(); ++idx) {
            if ((slot_flags[idx] & HEAP_KERNEL_UPDATE_VALID) &&
                (slot_flags[idx] & HEAP_KERNEL_UPDATE_HAS_ENTRY)) {
                note_growth(entry_index);
                entry_index.emplace_back(slot_entry[idx], idx);
            }
        }
        std::sort(entry_index.begin(), entry_index.end());
        entry_pending.clear();
        entry_stale = 0;
        counters.rebuilds += 1;
    }

    void merge_entries() {
        std::sort(entry_pending.begin(), entry_pending.end());
        entry_merge.clear();
        if (entry_merge.capacity() < entry_index.size() + entry_pending.size()) {
            counters.alloc_events += 1;
            entry_merge.reserve(entry_index.size() + entry_pending.size());
        }
        std::merge(entry_index.begin(), entry_index.end(), entry_pending.begin(),
                   entry_pending.end(), std::back_inserter(entry_merge));
        entry_index.swap(entry_merge);
        entry_pending.clear();
        counters.rebuilds += 1;
    }

    uint32_t slot_create(uint32_t slot) {
        uint32_t idx;
        if (!free_slots.empty()) {
            idx = free_slots.back();
            free_slots.pop_back();
        } else {
            idx = static_cast<uint32_t>(slot_id.size());
            note_growth(slot_id);
            slot_id.push_back(slot);
            slot_flags.push_back(0);
            slot_entry.push_back(0);
            slot_watch_lo.push_back(0);
            slot_watch_hi.push_back(0);
            slot_copy.push_back(0);
            slot_from.push_back(0);
            slot_to.push_back(0);
            slot_seen.push_back(0);
        }
        slot_id[idx] = slot;
        slot_flags[idx] = 0;
        std::size_t buckets = slot_index.bucket_count();
        slot_index.emplace(slot, idx);
        if (slot_index.bucket_count() != buckets) {
            counters.alloc_events += 1;
        }
        counters.slots_live += 1;
        return idx;
    }

    int32_t apply_one(const HeapKernelUpdate& u) {
        counters.applies += 1;
        auto it = slot_index.find(u.slot);
        if (!(u.flags & HEAP_KERNEL_UPDATE_VALID)) {
            if (it == slot_index.end()) {
                return HEAP_KERNEL_OK;  // removing the unknown: no-op
            }
            uint32_t idx = it->second;
            if (slot_flags[idx] & HEAP_KERNEL_UPDATE_HAS_ENTRY) {
                entry_detach(slot_entry[idx], idx);
            }
            if (slot_flags[idx] & HEAP_KERNEL_UPDATE_HAS_COPY) {
                copy_detach(slot_copy[idx], slot_from[idx], slot_to[idx]);
            }
            watch_stale += 1;  // its index entry no longer validates
            slot_flags[idx] = 0;
            slot_index.erase(it);
            note_growth(free_slots);
            free_slots.push_back(idx);
            counters.slots_live -= 1;
            counters.apply_changed += 1;
            return HEAP_KERNEL_OK;
        }
        if (u.watch_hi < u.watch_lo ||
            ((u.flags & HEAP_KERNEL_UPDATE_HAS_COPY) && u.to < u.from)) {
            return HEAP_KERNEL_ERR_INVALID;
        }
        if (u.flags & HEAP_KERNEL_UPDATE_HAS_COPY) {
            uint32_t copy_idx = static_cast<uint32_t>(u.copy_handle);
            if (copy_idx < copies.size() && copies[copy_idx].refs > 0 &&
                copies[copy_idx].gen != static_cast<uint32_t>(u.copy_handle >> 32)) {
                // A live copy under another generation: the registry
                // handed out a handle it should not have. The caller
                // disables the kernel and falls back to Rust.
                return HEAP_KERNEL_ERR_INVALID;
            }
        }
        uint32_t idx = (it == slot_index.end()) ? slot_create(u.slot) : it->second;
        bool same = (slot_flags[idx] & HEAP_KERNEL_UPDATE_VALID) &&
                    ((slot_flags[idx] & HEAP_KERNEL_UPDATE_HAS_ENTRY) ==
                     (u.flags & HEAP_KERNEL_UPDATE_HAS_ENTRY)) &&
                    (!(u.flags & HEAP_KERNEL_UPDATE_HAS_ENTRY) || slot_entry[idx] == u.entry) &&
                    slot_watch_lo[idx] == u.watch_lo && slot_watch_hi[idx] == u.watch_hi &&
                    ((slot_flags[idx] & HEAP_KERNEL_UPDATE_HAS_COPY) ==
                     (u.flags & HEAP_KERNEL_UPDATE_HAS_COPY)) &&
                    (!(u.flags & HEAP_KERNEL_UPDATE_HAS_COPY) ||
                     (slot_copy[idx] == u.copy_handle && slot_from[idx] == u.from &&
                      slot_to[idx] == u.to));
        if (same) {
            return HEAP_KERNEL_OK;
        }
        counters.apply_changed += 1;
        bool was_valid = (slot_flags[idx] & HEAP_KERNEL_UPDATE_VALID) != 0;
        // Entry index.
        bool had_entry = (slot_flags[idx] & HEAP_KERNEL_UPDATE_HAS_ENTRY) != 0;
        bool has_entry = (u.flags & HEAP_KERNEL_UPDATE_HAS_ENTRY) != 0;
        if (had_entry && (!has_entry || slot_entry[idx] != u.entry)) {
            entry_detach(slot_entry[idx], idx);
        }
        if (has_entry && (!had_entry || slot_entry[idx] != u.entry)) {
            entry_attach(u.entry, idx);
        }
        // Watch index: a changed watch supersedes its index entry and
        // joins the pending batch; an unchanged watch costs nothing.
        if (!was_valid || slot_watch_lo[idx] != u.watch_lo ||
            slot_watch_hi[idx] != u.watch_hi) {
            if (was_valid) {
                watch_stale += 1;
            }
            note_growth(watch_pending);
            watch_pending.push_back(WatchEntry{u.watch_lo, u.watch_hi, idx, 0});
        }
        // Copy span.
        bool had_copy = (slot_flags[idx] & HEAP_KERNEL_UPDATE_HAS_COPY) != 0;
        bool has_copy = (u.flags & HEAP_KERNEL_UPDATE_HAS_COPY) != 0;
        if (had_copy && (!has_copy || slot_copy[idx] != u.copy_handle ||
                         slot_from[idx] != u.from || slot_to[idx] != u.to)) {
            copy_detach(slot_copy[idx], slot_from[idx], slot_to[idx]);
            had_copy = false;
        }
        if (has_copy && !had_copy) {
            copy_attach(u.copy_handle, u.from, u.to);
        }
        slot_flags[idx] = u.flags & (HEAP_KERNEL_UPDATE_VALID | HEAP_KERNEL_UPDATE_HAS_ENTRY |
                                     HEAP_KERNEL_UPDATE_HAS_COPY);
        slot_entry[idx] = u.entry;
        slot_watch_lo[idx] = u.watch_lo;
        slot_watch_hi[idx] = u.watch_hi;
        slot_copy[idx] = u.copy_handle;
        slot_from[idx] = u.from;
        slot_to[idx] = u.to;
        return HEAP_KERNEL_OK;
    }

    void rebuild_watch() {
        watch_index.clear();
        for (uint32_t idx = 0; idx < slot_id.size(); ++idx) {
            if (slot_flags[idx] & HEAP_KERNEL_UPDATE_VALID) {
                note_growth(watch_index);
                watch_index.push_back(
                    WatchEntry{slot_watch_lo[idx], slot_watch_hi[idx], idx, 0});
            }
        }
        std::sort(watch_index.begin(), watch_index.end(),
                  [](const WatchEntry& a, const WatchEntry& b) { return a.lo < b.lo; });
        build_tree();
        watch_pending.clear();
        watch_stale = 0;
        counters.rebuilds += 1;
    }

    // Merge the pending batch into the sorted index. Stale entries
    // ride along (validated at query); only the full rebuild above
    // drops them.
    void merge_pending() {
        std::sort(watch_pending.begin(), watch_pending.end(),
                  [](const WatchEntry& a, const WatchEntry& b) { return a.lo < b.lo; });
        watch_merge.clear();
        if (watch_merge.capacity() < watch_index.size() + watch_pending.size()) {
            counters.alloc_events += 1;
            watch_merge.reserve(watch_index.size() + watch_pending.size());
        }
        std::merge(watch_index.begin(), watch_index.end(), watch_pending.begin(),
                   watch_pending.end(), std::back_inserter(watch_merge),
                   [](const WatchEntry& a, const WatchEntry& b) { return a.lo < b.lo; });
        watch_index.swap(watch_merge);
        watch_pending.clear();
        build_tree();
        counters.rebuilds += 1;
    }

    void build_tree() {
        std::size_t n = 1;
        while (n < watch_index.size()) {
            n <<= 1;
        }
        if (watch_tree.size() != 2 * n) {
            counters.alloc_events += 1;
            watch_tree.assign(2 * n, 0);
        } else {
            std::fill(watch_tree.begin(), watch_tree.end(), 0);
        }
        for (std::size_t i = 0; i < watch_index.size(); ++i) {
            watch_tree[n + i] = watch_index[i].hi;
        }
        for (std::size_t i = n; i-- > 1;) {
            watch_tree[i] = std::max(watch_tree[2 * i], watch_tree[2 * i + 1]);
        }
    }

    bool watch_current(const WatchEntry& e) const {
        return (slot_flags[e.slot_idx] & HEAP_KERNEL_UPDATE_VALID) &&
               slot_watch_lo[e.slot_idx] == e.lo && slot_watch_hi[e.slot_idx] == e.hi;
    }

    void add_candidate(uint32_t idx, uint64_t& added) {
        if (slot_seen[idx] != seen_token) {
            slot_seen[idx] = seen_token;
            note_growth(scratch);
            scratch.push_back(slot_id[idx]);
            added += 1;
        }
    }

    // Segment-tree descent over the prefix of entries with lo < range.hi,
    // pruning subtrees whose max hi cannot meet the range.
    void query_tree(std::size_t node, std::size_t l, std::size_t r, std::size_t prefix,
                    const HeapKernelRange& range, uint64_t& added) {
        counters.index_nodes += 1;
        if (l >= prefix || watch_tree[node] <= range.lo) {
            return;
        }
        if (r - l == 1) {
            if (l < watch_index.size()) {
                const WatchEntry& e = watch_index[l];
                if (watch_current(e)) {
                    add_candidate(e.slot_idx, added);
                } else {
                    counters.stale_skipped += 1;
                }
            }
            return;
        }
        std::size_t mid = l + (r - l) / 2;
        query_tree(2 * node, l, mid, prefix, range, added);
        query_tree(2 * node + 1, mid, r, prefix, range, added);
    }
};

Kernel* as_kernel(void* p) { return static_cast<Kernel*>(p); }

}  // namespace

extern "C" {

uint32_t heap_kernel_abi_version(void) { return HEAP_KERNEL_ABI_VERSION; }
uint32_t heap_kernel_update_size(void) { return sizeof(HeapKernelUpdate); }
uint32_t heap_kernel_span_size(void) { return sizeof(HeapKernelSpan); }
uint32_t heap_kernel_counters_size(void) { return sizeof(HeapKernelCounters); }

void* heap_kernel_create(void) {
    try {
        return new Kernel();
    } catch (...) {
        return nullptr;
    }
}

void heap_kernel_destroy(void* kernel) { delete as_kernel(kernel); }

int32_t heap_kernel_query(void* kernel, const uint32_t* named, uint32_t named_len,
                          const uint32_t* ended, uint32_t ended_len,
                          const HeapKernelRange* changes, uint32_t changes_len,
                          uint32_t all_known, uint32_t* out, uint32_t out_cap,
                          uint32_t* out_len) {
    if (!kernel || !out_len || (named_len && !named) || (ended_len && !ended) ||
        (changes_len && !changes) || (out_cap && !out)) {
        return HEAP_KERNEL_ERR_NULL;
    }
    Kernel& k = *as_kernel(kernel);
    try {
        k.counters.queries += 1;
        if (k.watch_stale > k.watch_index.size() / 4 + 1024) {
            k.rebuild_watch();
        } else if (k.watch_pending.size() > kPendingMax) {
            k.merge_pending();
        }
        if (k.entry_stale > k.entry_index.size() / 4 + 1024) {
            k.rebuild_entries();
        } else if (k.entry_pending.size() > kPendingMax) {
            k.merge_entries();
        }
        if (++k.seen_token == 0) {  // token wrapped: clear and restart
            std::fill(k.slot_seen.begin(), k.slot_seen.end(), 0);
            k.seen_token = 1;
        }
        k.scratch.clear();
        uint64_t named_added = 0, ended_added = 0, watch_added = 0;
        if (all_known) {
            for (uint32_t idx = 0; idx < k.slot_id.size(); ++idx) {
                if (k.slot_flags[idx] & HEAP_KERNEL_UPDATE_VALID) {
                    k.add_candidate(idx, named_added);
                }
            }
        } else {
            for (uint32_t i = 0; i < named_len; ++i) {
                auto it = k.slot_index.find(named[i]);
                if (it != k.slot_index.end()) {
                    k.add_candidate(it->second, named_added);
                } else {
                    // A named slot the kernel has never seen is still a
                    // candidate (Rust resolves it and applies the result).
                    // Unknown named slot: pass it through, deduplicated
                    // against the known ones by the final sort/dedup.
                    k.note_growth(k.scratch);
                    k.scratch.push_back(named[i]);
                    named_added += 1;
                }
            }
            for (uint32_t i = 0; i < ended_len; ++i) {
                auto range = std::equal_range(
                    k.entry_index.begin(), k.entry_index.end(),
                    std::make_pair(ended[i], 0u),
                    [](const std::pair<uint32_t, uint32_t>& a,
                       const std::pair<uint32_t, uint32_t>& b) {
                        return a.first < b.first;
                    });
                for (auto it = range.first; it != range.second; ++it) {
                    uint32_t idx = it->second;
                    if ((k.slot_flags[idx] & HEAP_KERNEL_UPDATE_VALID) &&
                        (k.slot_flags[idx] & HEAP_KERNEL_UPDATE_HAS_ENTRY) &&
                        k.slot_entry[idx] == ended[i]) {
                        k.add_candidate(idx, ended_added);
                    } else {
                        k.counters.stale_skipped += 1;
                    }
                }
            }
            if (ended_len && !k.entry_pending.empty()) {
                k.ended_sorted.assign(ended, ended + ended_len);
                std::sort(k.ended_sorted.begin(), k.ended_sorted.end());
                for (const auto& [entry, idx] : k.entry_pending) {
                    k.counters.pending_scanned += 1;
                    if (std::binary_search(k.ended_sorted.begin(), k.ended_sorted.end(),
                                           entry) &&
                        (k.slot_flags[idx] & HEAP_KERNEL_UPDATE_VALID) &&
                        (k.slot_flags[idx] & HEAP_KERNEL_UPDATE_HAS_ENTRY) &&
                        k.slot_entry[idx] == entry) {
                        k.add_candidate(idx, ended_added);
                    }
                }
            }
            if (changes_len) {
                std::size_t n = k.watch_tree.size() / 2;
                for (uint32_t i = 0; i < changes_len; ++i) {
                    const HeapKernelRange& range = changes[i];
                    if (range.hi <= range.lo || n == 0) {
                        continue;
                    }
                    std::size_t prefix = static_cast<std::size_t>(
                        std::lower_bound(k.watch_index.begin(), k.watch_index.end(), range.hi,
                                         [](const WatchEntry& e, uint64_t hi) {
                                             return e.lo < hi;
                                         }) -
                        k.watch_index.begin());
                    if (prefix) {
                        k.query_tree(1, 0, n, prefix, range, watch_added);
                    }
                }
                for (const WatchEntry& e : k.watch_pending) {
                    k.counters.pending_scanned += 1;
                    if (k.watch_current(e) &&
                        meets_ranges(changes, changes_len, e.lo, e.hi)) {
                        k.add_candidate(e.slot_idx, watch_added);
                    }
                }
            }
        }
        std::sort(k.scratch.begin(), k.scratch.end());
        k.scratch.erase(std::unique(k.scratch.begin(), k.scratch.end()), k.scratch.end());
        k.counters.candidates += k.scratch.size();
        k.counters.named_added += named_added;
        k.counters.ended_added += ended_added;
        k.counters.watch_added += watch_added;
        *out_len = static_cast<uint32_t>(k.scratch.size());
        if (out_cap < k.scratch.size()) {
            return HEAP_KERNEL_ERR_CAPACITY;
        }
        std::copy(k.scratch.begin(), k.scratch.end(), out);
        return HEAP_KERNEL_OK;
    } catch (const std::bad_alloc&) {
        return HEAP_KERNEL_ERR_ALLOC;
    } catch (...) {
        return HEAP_KERNEL_ERR_INVALID;
    }
}

int32_t heap_kernel_apply(void* kernel, const HeapKernelUpdate* updates, uint32_t len) {
    if (!kernel || (len && !updates)) {
        return HEAP_KERNEL_ERR_NULL;
    }
    Kernel& k = *as_kernel(kernel);
    try {
        for (uint32_t i = 0; i < len; ++i) {
            int32_t status = k.apply_one(updates[i]);
            if (status != HEAP_KERNEL_OK) {
                // Not atomic by design: an error disables the kernel in
                // the caller, whose Rust shadow is the fallback; this
                // kernel's state is then discarded, never trusted.
                return status;
            }
        }
        return HEAP_KERNEL_OK;
    } catch (const std::bad_alloc&) {
        return HEAP_KERNEL_ERR_ALLOC;
    } catch (...) {
        return HEAP_KERNEL_ERR_INVALID;
    }
}

int32_t heap_kernel_emit(void* kernel, HeapKernelSpan* out, uint32_t out_cap,
                         uint32_t* out_len) {
    if (!kernel || !out_len || (out_cap && !out)) {
        return HEAP_KERNEL_ERR_NULL;
    }
    Kernel& k = *as_kernel(kernel);
    k.counters.emits += 1;
    *out_len = static_cast<uint32_t>(k.counters.copies_live);
    if (out_cap < k.counters.copies_live) {
        return HEAP_KERNEL_ERR_CAPACITY;
    }
    uint32_t at = 0;
    for (uint32_t idx = 0; idx < k.copies.size(); ++idx) {
        const CopyState& copy = k.copies[idx];
        if (copy.refs) {
            out[at++] = HeapKernelSpan{(static_cast<uint64_t>(copy.gen) << 32) | idx,
                                       copy.min_from, copy.max_to};
        }
    }
    k.counters.spans_emitted += at;
    return HEAP_KERNEL_OK;
}

int32_t heap_kernel_counters(void* kernel, HeapKernelCounters* out) {
    if (!kernel || !out) {
        return HEAP_KERNEL_ERR_NULL;
    }
    Kernel& k = *as_kernel(kernel);
    *out = k.counters;
    out->struct_size = sizeof(HeapKernelCounters);
    out->watch_index = k.watch_index.size();
    out->watch_pending = k.watch_pending.size();
    return HEAP_KERNEL_OK;
}

}  // extern "C"
