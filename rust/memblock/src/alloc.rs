// SPDX-License-Identifier: GPL-2.0-only
//! Allocation subset — M-B.7 (design note `docs/design/x86-memory-slice.md`
//! §3.6). Mirrors the memblock allocation chain that `relocate_initrd`
//! (arch/x86/kernel/setup.c:319-347) exercises in the baseline:
//!
//! - [`FreeRangesRev`] is a literal transcription of `__next_mem_range_rev`
//!   (mm/memblock.c:1365-1441): the lockstep (idx_a, idx_b) state machine
//!   over memory regions (descending) and the reservation-derived gaps
//!   `r_start = idx_b ? regions_b[idx_b-1].end : 0`,
//!   `r_end = idx_b < cnt_b ? regions_b[idx_b].base : PHYS_ADDR_MAX`
//!   (PHYS_ADDR_MAX = u64::MAX, include/linux/limits.h:11), the
//!   `r_end <= m_start` break, the intersection yield
//!   `(max(m_start, r_start), min(m_end, r_end))`, and the advance rule
//!   `if (m_start >= r_start) idx_a--; else idx_b--;`. The yielded sequence
//!   is the free ranges (memory minus reserved) in descending order.
//!   `should_skip_region` (memblock.c:1207-1246) never skips in the slice
//!   (single node; `numa_valid_node(NUMA_NO_NODE)` false; no hotplug).
//! - [`find_range_top_down`] mirrors `__memblock_find_range_top_down`
//!   (memblock.c:269-291): clamp this_start/this_end to [start, end];
//!   `if (this_end < size) continue;` (faithful: the C compares the CLAMPED
//!   END ADDRESS against the SIZE — reproduced exactly, odd as it is);
//!   `cand = round_down(this_end - size, align)` (round_down = `x & ~mask`,
//!   include/linux/math.h:29-35, power-of-2 multiples only);
//!   `if (cand >= this_start) return cand`; else 0.
//! - [`find_in_range_node`] mirrors `memblock_find_in_range_node`
//!   (memblock.c:308-328): the sentinel pump-up (:314-316) does not apply
//!   to the slice's caller (relocate passes a CONCRETE end, not
//!   MEMBLOCK_ALLOC_ACCESSIBLE/NOLEAKTRACE — recorded); `start = max(start,
//!   PAGE_SIZE)`, `end = max(start, end)` (:319-320); then TOP-DOWN because
//!   `memblock.bottom_up == false` is the ONLY writer in the kernel proper
//!   (memblock.c:138 initializer; the only `memblock_set_bottom_up` callers
//!   are the KUnit tests under tools/testing/memblock/ — verified by grep
//!   over the frozen tree, 2026-12-17).
//! - [`alloc_range`] mirrors `memblock_alloc_range_nid` (memblock.c:1559-1610)
//!   for the slice's call shape (`memblock_phys_alloc_range`, :1624-1634 →
//!   NUMA_NO_NODE, exact_nid=false): flags = MEMBLOCK_NONE
//!   (`choose_memblock_flags`, :180-187 — no KHO, no mirroring on QEMU);
//!   the `!align` fallback sets align = SMP_CACHE_BYTES (:1578-1582; 64 =
//!   reference defconfig CONFIG_X86_L1_CACHE_SHIFT=6, include/vdso/cache.h:8
//!   SMP_CACHE_BYTES = L1_CACHE_BYTES = 1 << shift) — its `dump_stack()` is
//!   NOT modeled (no unwinder in the slice; the branch is unreachable from
//!   relocate_initrd, which passes PAGE_SIZE — recorded); on found,
//!   `__memblock_reserve(found, size, NUMA_NO_NODE, MEMBLOCK_RSRV_KERN)`
//!   (:1587 → :1007-1016) = [`RegionList::add`] on the reserved list; a
//!   failed reserve (NoRoom) falls through the NUMA fallback (skipped:
//!   `numa_valid_node(NUMA_NO_NODE)` false, :1590-1596) and the MIRROR
//!   retry (skipped: flags == MEMBLOCK_NONE, :1598-1603) and returns 0 —
//!   mirrored. `memblock_prep_allocation` (:1508-1532) = kmemleak (no-op
//!   slice) + `accept_memory` (no-op without SEV/TDX — include/linux/mm.h:
//!   5452-5458 stub; QEMU qemu64 harness; trigger = SEV unit) — nothing
//!   observable. The `WARN_ON_ONCE(slab_is_available())` kzalloc fallback
//!   (:1572-1576) is not modeled (early boot: slab never available here —
//!   recorded).
//! - [`phys_free`] mirrors `memblock_phys_free` (memblock.c:988-1005) for
//!   early boot (`!slab_is_available()`): `memblock_remove_range` on the
//!   reserved list (:872-885: isolate splits at boundaries + removes the
//!   contained regions) = [`RegionList::remove`]. The post-buddy branch
//!   (`__free_reserved_area`) is not reachable in the slice (no buddy —
//!   recorded).
//!
//! Recorded out-of-slice (design §3.6): bottom-up search + the ascending
//! `__next_mem_range` twin (unreachable in the kernel proper — bottom_up is
//! never set), NUMA/movable-node, MEMBLOCK_MIRROR/KHO flags, the
//! current_limit sentinel pump-up, array resize, kmemleak, accept_memory
//! (SEV/TDX), dump_stack in the !align branch, the post-buddy phys_free
//! branch.

use crate::region::{Region, RegionList, PAGE_SIZE};
use core::cmp::{max, min};

/// `SMP_CACHE_BYTES` — the `!align` fallback of `memblock_alloc_range_nid`
/// (memblock.c:1578-1582). x86: L1_CACHE_BYTES = 1 << CONFIG_X86_L1_CACHE_SHIFT
/// (include/vdso/cache.h:8); reference defconfig
/// `/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config`:
/// CONFIG_X86_L1_CACHE_SHIFT=6 → 64.
pub const SMP_CACHE_BYTES: u64 = 64;

/// Descending free-range iterator — literal transcription of
/// `__next_mem_range_rev` (memblock.c:1365-1441) for type_a = memory,
/// type_b = reserved (the `for_each_free_mem_range_reverse` shape;
/// include/linux/memblock.h:357-360). Yields `(start, end)` exclusive-end
/// free sub-ranges in DESCENDING order.
///
/// State mirrors the baseline's packed `*idx`: lower half idx_a (memory
/// region index, `i64` so -1 is representable), upper half idx_b (gap
/// index). First call initializes idx_a = cnt_a - 1, idx_b = cnt_b (the
/// `*idx == ULLONG_MAX` branch, memblock.c:1375-1381).
pub struct FreeRangesRev<'a> {
    mem: &'a RegionList,
    res: &'a RegionList,
    idx_a: i64,
    idx_b: i64,
    initialized: bool,
}

impl<'a> FreeRangesRev<'a> {
    /// Iterator over the free ranges (memory minus reserved) in descending
    /// order. Does not mutate either list.
    pub fn new(mem: &'a RegionList, res: &'a RegionList) -> Self {
        Self {
            mem,
            res,
            idx_a: -1,
            idx_b: -1,
            initialized: false,
        }
    }
}

impl<'a> Iterator for FreeRangesRev<'a> {
    type Item = (u64, u64);

    fn next(&mut self) -> Option<(u64, u64)> {
        if !self.initialized {
            // memblock.c:1375-1381 (*idx == ULLONG_MAX): idx_a = cnt_a - 1,
            // idx_b = cnt_b (type_b != NULL in the free-range shape).
            self.idx_a = self.mem.cnt() as i64 - 1;
            self.idx_b = self.res.cnt() as i64;
            self.initialized = true;
        }
        // for (; idx_a >= 0; idx_a--)   (memblock.c:1383)
        while self.idx_a >= 0 {
            // The index is always in range here (initialized to cnt-1 and
            // only ever decremented from a valid region); the defensive
            // branch keeps the port total without changing semantics.
            let Some(m) = self.mem.get(self.idx_a as usize) else {
                self.idx_a -= 1;
                continue;
            };
            let m_start = m.base;
            let m_end = m.end();
            // should_skip_region (memblock.c:1390): never skips in the slice
            // (single node, MEMBLOCK_NONE, no hotplug — memblock.c:1207-1246).
            //
            // for (; idx_b >= 0; idx_b--)   (memblock.c:1406)
            while self.idx_b >= 0 {
                let idx_b = self.idx_b as usize;
                // r_start = idx_b ? r[-1].base + r[-1].size : 0  (:1411)
                let r_start = if idx_b > 0 {
                    match self.res.get(idx_b - 1) {
                        Some(prev) => prev.end(),
                        None => 0,
                    }
                } else {
                    0
                };
                // r_end = idx_b < cnt ? r->base : PHYS_ADDR_MAX  (:1412-1413)
                // (get() returns None exactly when idx_b >= cnt.)
                let r_end = match self.res.get(idx_b) {
                    Some(r) => r.base,
                    None => u64::MAX, // PHYS_ADDR_MAX (include/linux/limits.h:11)
                };
                // if (r_end <= m_start) break;  (:1420-1421)
                if r_end <= m_start {
                    break;
                }
                // if (m_end > r_start) { yield; advance; return; }  (:1423-1437)
                if m_end > r_start {
                    let out_start = max(m_start, r_start);
                    let out_end = min(m_end, r_end);
                    // if (m_start >= r_start) idx_a--; else idx_b--;  (:1430-1433)
                    if m_start >= r_start {
                        self.idx_a -= 1;
                    } else {
                        self.idx_b -= 1;
                    }
                    return Some((out_start, out_end));
                }
                // for-step: idx_b--  (no intersect; continue the inner loop)
                self.idx_b -= 1;
            }
            // Outer for-step: idx_a-- (inner loop exhausted or broke).
            self.idx_a -= 1;
        }
        // signal end of iteration  (:1439-1440)
        None
    }
}

/// `__memblock_find_range_top_down` (memblock.c:269-291): walk the free
/// ranges descending; clamp each to [start, end]; skip when the clamped end
/// is below `size` (faithful C comparison — end ADDRESS vs SIZE); candidate
/// = `round_down(this_end - size, align)`; accept when `cand >= this_start`.
/// Returns 0 when no free range fits (memblock.c:290).
pub fn find_range_top_down(
    memory: &RegionList,
    reserved: &RegionList,
    start: u64,
    end: u64,
    size: u64,
    align: u64,
) -> u64 {
    for (raw_start, raw_end) in FreeRangesRev::new(memory, reserved) {
        // clamp(val, lo, hi) = min(max(val, lo), hi) (include/linux/minmax.h:206)
        let this_start = max(raw_start, start).min(end);
        let this_end = max(raw_end, start).min(end);
        if this_end < size {
            continue;
        }
        // round_down(x, y) = x & ~mask(y), y power of 2 (include/linux/math.h:29-35).
        // align is PAGE_SIZE (relocate_initrd) or SMP_CACHE_BYTES (fallback) —
        // both powers of two.
        let cand = (this_end - size) & !(align - 1);
        if cand >= this_start {
            return cand;
        }
    }
    0
}

/// `memblock_find_in_range_node` (memblock.c:308-328) for the slice: the
/// sentinel pump-up (:314-316) does not apply (the slice's caller passes a
/// concrete end — recorded); `start = max(start, PAGE_SIZE)`,
/// `end = max(start, end)` (:319-320); TOP-DOWN (memblock.bottom_up == false
/// is the kernel-proper fact — memblock.c:138 + grep evidence, see module
/// doc). `size`/`align` pass through.
pub fn find_in_range_node(
    memory: &RegionList,
    reserved: &RegionList,
    size: u64,
    align: u64,
    start: u64,
    end: u64,
) -> u64 {
    let start = max(start, PAGE_SIZE);
    let end = max(start, end);
    find_range_top_down(memory, reserved, start, end, size, align)
}

/// `memblock_phys_alloc_range` → `memblock_alloc_range_nid` (memblock.c:1624-1634,
/// 1559-1610) for the slice's call shape (NUMA_NO_NODE, exact_nid=false):
/// find top-down in [start, end), then reserve the found range on the
/// reserved list. Returns the physical address, or 0 on failure (no free
/// range, or the reserve failed — the baseline's -ENOMEM fallthrough, see
/// module doc). `align == 0` takes the baseline's SMP_CACHE_BYTES fallback
/// (its dump_stack() not modeled — recorded).
pub fn alloc_range(
    memory: &RegionList,
    reserved: &mut RegionList,
    size: u64,
    align: u64,
    start: u64,
    end: u64,
) -> u64 {
    // memblock.c:1578-1582: !align → dump_stack() [not modeled] +
    // align = SMP_CACHE_BYTES.
    let align = if align == 0 { SMP_CACHE_BYTES } else { align };
    let found = find_in_range_node(memory, reserved, size, align, start, end);
    if found != 0 {
        // memblock.c:1587: __memblock_reserve(found, size, NUMA_NO_NODE,
        // MEMBLOCK_RSRV_KERN) = memblock_add_range(&memblock.reserved, ...)
        // (:1007-1016). Flags are collapsed in the slice (region.rs doc).
        if reserved.add(found, size).is_ok() {
            // memblock.c:1608 memblock_prep_allocation (:1508-1532): kmemleak
            // (no-op slice) + accept_memory (no-op without SEV/TDX —
            // include/linux/mm.h:5452-5458; QEMU qemu64) — nothing observable.
            // NUMA fallback (:1590-1596) and MIRROR retry (:1598-1603) are
            // skipped for this call shape.
            return found;
        }
        // Reserve failed (NoRoom): the baseline falls through the (skipped)
        // NUMA fallback and MIRROR retry and returns 0 (:1590-1602).
    }
    0
}

/// `memblock_phys_free` (memblock.c:988-1005), early-boot branch
/// (`!slab_is_available()`, and the baseline's CONFIG_ARCH_KEEP_MEMBLOCK is
/// off for the slice's flow): `memblock_remove_range(&memblock.reserved,
/// base, size)` (:872-885) = [`RegionList::remove`] on the reserved list.
/// The baseline's return value (isolate's -ENOMEM) is DISCARDED by the
/// caller (`reserve_initrd`, setup.c:389) — mirrored by the infallible
/// signature here; a [`MemblockError::NoRoom`] from the fixed-array bound
/// (recorded out-of-slice: the baseline would have resized via
/// memblock_double_array) is discarded the same way — the slice's flows
/// keep far below the bound (headroom discipline). The post-buddy
/// `__free_reserved_area` branch is unreachable in the slice (no buddy —
/// recorded).
pub fn phys_free(reserved: &mut RegionList, base: u64, size: u64) {
    let _ = reserved.remove(base, size);
}

/// Highest region end (exclusive) in `list`; 0 when empty. The payload's
/// model for the relocate_initrd allocation upper bound
/// `PFN_PHYS(max_pfn_mapped)` (design §3.6 decision 2): the code-
/// authoritative `max_pfn_mapped` is the end-pfn of the highest mapped
/// range (init.c:510 takes max over EVERY mapped range — the setup.c:64-65
/// "above 4 GB" comment is stale relative to the code), and the direct map
/// covers the RAM regions (init.c:560 comment; setup.c:66-68), so the bound
/// is the exclusive end of the highest `memblock.memory` region. Trigger:
/// the page-table unit replaces the model with the real `max_pfn_mapped`.
pub fn highest_region_end(list: &RegionList) -> u64 {
    let mut top = 0u64;
    for r in list.iter() {
        top = max(top, r.end());
    }
    top
}

/// The slice's model of `pfn_range_is_mapped` (arch/x86/mm/init.c:517-527):
/// the baseline checks containment of `[start_pfn, end_pfn)` in ONE
/// `pfn_mapped[]` entry (`start >= entry.start && end <= entry.end`,
/// exclusive-end convention — init.c:522-523 + :504-515). The slice models
/// the mapped ranges by the RAM regions of `memblock.memory` (design §3.6
/// decision 1; the direct map covers RAM+KERN_RESERVED — init.c:560 — and
/// the fixed harness's e820 maps carry no KERN_RESERVED entries, verified
/// against the golden maps). The page-table unit replaces the model with
/// the real `pfn_mapped[]` (trigger recorded).
///
/// Predicate: ∃ ONE region R with `start_pfn >= pfn_down(R.base) &&
/// end_pfn <= pfn_down(R.end())`. (`pfn_down(R.base)` vs `pfn_up(R.base)`
/// is indistinguishable for page-aligned e820-derived regions.)
pub fn range_is_mapped_model(memory: &RegionList, start_pfn: u64, end_pfn: u64) -> bool {
    memory.iter().any(|r: &Region| {
        crate::region::pfn_down(r.base) <= start_pfn
            && end_pfn <= crate::region::pfn_down(r.end())
    })
}