// SPDX-License-Identifier: GPL-2.0-only
//! Shared boot-page-alloc constants + the free-range walk + the zone
//! geometry mirror.
//!
//! F.3e (docs/inventory/08): the M-B.11b COUNT free-path model
//! (`BuddyFreeModel` + the `ListSink` layering + `boot_free_path_check`)
//! was RETIRED here — the OBJECT path ([`crate::objfree`], over the real
//! struct pages + usemap) IS the boot free; the object conservation
//! walks carry the fail-loud gates the count witness used to provide.
//! What remains is what the object path and the alloc model share:
//!
//! Frozen citations (all line-verified against the frozen tree
//! v7.3.9 `d88db0afbbce`, 2026-12-17 — design
//! `docs/design/x86-memory-slice.md` §3.10):
//!
//! - The constants: the orders/pageblock/migratetype/zone_members of
//!   mmzone.h + pageblock-flags.h (per-item cites below).
//! - [`FreeRangeWalk`] mirrors `__next_mem_range` (memblock.c:1274-1346)
//!   — the `for_each_free_mem_range` engine (memory minus reserved;
//!   `should_skip_region` memblock.c:1207-1246 is false for the corpus
//!   domain: NUMA_NO_NODE + flags 0 + movable_node off). The object
//!   free path (`objfree`) walks it exactly where C's
//!   `__free_memory_core` (memblock.c:2351-2370) does.
//! - [`zone_spans`] mirrors `arch_zone_limits_init` (init.c:999-1011)
//!   + the span loop (mm_init.c:1761-1786) + `get_pfn_range_for_nid`
//!     (:1638-1654) + `zone_spanned_pages_in_node` (:1207-1234) +
//!     `calculate_node_totalpages` (:1277-1318) — the NODE-CLAMPED
//!     spanned/zone_start/present the baseline's zone struct carries
//!     (:1303-1305: zone_start_pfn = 0 when spanned = 0). The payload
//!     integration passes its boot-verified `Mb9ZoneModel` spans (the
//!     single source, design §3.9); this transcription serves the mirror
//!     test (the layering residual — initrd-oracle precedent — recorded).
//! - [`mobility_disabled_from_present`] mirrors the `build_all_zonelists`
//!   gate (page_alloc.c:6196-6199 — vm_total_pages < the product of
//!   pageblock_nr_pages and MIGRATE_TYPES → 1; the zonelist iteration
//!   reduces to the populated zones, the pre-postcore high_wmark = 0
//!   → vm_total = Σ managed = Σ present — recorded).
//! - [`migratetype_is_mergeable`] (mmzone.h:175-178) — the buddy-merge
//!   guard both the object free path and the alloc model call.

use memblock::{pfn_down, pfn_up, RegionList};

// ---------------------------------------------------------------------------
// Constants (frozen cites).
// ---------------------------------------------------------------------------

/// mmzone.h:31 (ARCH_FORCE_MAX_ORDER unset).
pub const MAX_PAGE_ORDER: u32 = 10;
/// mmzone.h:39.
pub const NR_PAGE_ORDERS: usize = (MAX_PAGE_ORDER as usize) + 1;
/// pageblock-flags.h:57 + x86 HUGETLB_PAGE_ORDER = PMD_SHIFT(21) -
/// PAGE_SHIFT(12) = 9 (page_types.h:20-23) + mmzone.h:43
/// PAGE_BLOCK_MAX_ORDER = MAX_PAGE_ORDER.
pub const PAGEBLOCK_ORDER: u32 = 9;
/// pageblock-flags.h:75.
pub const PAGEBLOCK_NR_PAGES: u64 = 1 << PAGEBLOCK_ORDER;

/// mmzone.h:118-145 enum migratetype (CMA/MEMORY_ISOLATION unset).
pub const MIGRATE_UNMOVABLE: u8 = 0;
pub const MIGRATE_MOVABLE: u8 = 1;
pub const MIGRATE_RECLAIMABLE: u8 = 2;
pub const MIGRATE_PCPTYPES: u8 = 3;
/// mmzone.h:143 MIGRATE_TYPES (= 4: no CMA, no MEMORY_ISOLATION).
pub const MIGRATE_TYPES: usize = 4;

/// mmzone.h:886-975 enum zone_type (the reference-config members).
pub const ZONE_DMA: usize = 0;
pub const ZONE_DMA32: usize = 1;
pub const ZONE_NORMAL: usize = 2;
pub const ZONE_MOVABLE: usize = 3;
pub const MAX_NR_ZONES: usize = 4;

/// init.c MAX_DMA_PFN/MAX_DMA32_PFN (the zone-memmap precedent).
const MAX_DMA_PFN: u64 = (16 * 1024 * 1024) >> 12;
const MAX_DMA32_PFN: u64 = 1 << (32 - 12);

/// The pageblock-map capacity (pfn >> 9 indexed): the modeled range
/// [0, round_up(max_pfn, PAGES_PER_SECTION)) — the m4096 figure is 2560
/// (0x140000 >> 9); 4096 gives the recorded margin. Overflow fails loud.
pub const PAGEBLOCK_MAP_CAP: usize = 4096;

// ---------------------------------------------------------------------------
// The zone model.
// ---------------------------------------------------------------------------

/// The node-clamped zone spans (calculate_node_totalpages — the baseline
/// zone struct payload: zone_start_pfn/spanned_pages/present_pages).
#[derive(Clone, Copy, Debug)]
pub struct ZoneSpans {
    pub zone_start: [u64; MAX_NR_ZONES],
    pub zone_spanned: [u64; MAX_NR_ZONES],
    pub zone_present: [u64; MAX_NR_ZONES],
}

/// The build_all_zonelists mobility gate (page_alloc.c:6196-6199):
/// `vm_total_pages` = Σ managed_pages over the zones — at this boot
/// point (pre postcore_initcalls, high_wmark 0) managed == present
/// (the mb9 fold); mobility is disabled when vm_total <
/// pageblock_nr_pages × MIGRATE_TYPES. The F.3e home of the count
/// model's fold (the payload computes it at mb11 from the zone
/// geometry and hands it to both models).
pub fn mobility_disabled_from_present(zone_present: &[u64]) -> bool {
    let vm_total: u64 = zone_present.iter().sum();
    vm_total < PAGEBLOCK_NR_PAGES * (MIGRATE_TYPES as u64)
}

/// `arch_zone_limits_init` (init.c:999-1011) + the span loop
/// (mm_init.c:1761-1786) + `get_pfn_range_for_nid` (:1638-1654) +
/// `zone_spanned_pages_in_node` (:1207-1234) +
/// `calculate_node_totalpages` (:1277-1318) — single node (the node
/// range = the memory pfn range). The payload integration passes its
/// boot-verified Mb9ZoneModel spans instead (the single source — design
/// §3.9); this transcription serves the mirror test.
pub fn zone_spans(memory: &RegionList, max_low_pfn: u64) -> ZoneSpans {
    // start_pfn = PHYS_PFN(memblock_start_of_DRAM()) (mm_init.c:1770;
    // memblock.c:1966-1969 = regions[0].base). Empty list: recorded
    // unreachable (the baseline would read regions[0] of an empty list —
    // undefined; not modeled).
    let dram_start_pfn = match memory.get(0) {
        Some(r) => r.base >> 12,
        None => 0,
    };

    // arch_zone_limits_init (init.c:999-1011) — HIGHMEM/DEVICE excluded.
    let mut max_zone_pfn = [0u64; MAX_NR_ZONES];
    max_zone_pfn[ZONE_DMA] = MAX_DMA_PFN.min(max_low_pfn);
    max_zone_pfn[ZONE_DMA32] = MAX_DMA32_PFN.min(max_low_pfn);
    max_zone_pfn[ZONE_NORMAL] = max_low_pfn;

    // The span loop (mm_init.c:1761-1786): ASCENDING; ZONE_MOVABLE
    // skipped (:1778-1779). arch_zone_lowest/highest_possible_pfn.
    let mut lowest = [0u64; MAX_NR_ZONES];
    let mut highest = [0u64; MAX_NR_ZONES];
    let mut start_pfn = dram_start_pfn;
    for i in 0..MAX_NR_ZONES {
        if i == ZONE_MOVABLE {
            continue;
        }
        let end = max_zone_pfn[i].max(start_pfn);
        lowest[i] = start_pfn;
        highest[i] = end;
        start_pfn = end;
    }

    // get_pfn_range_for_nid (:1638-1654): the node range = the memory
    // pfn range (single node — the NUMA-flow result, design §3.5 D7);
    // the -1UL sentinel → 0 when no non-empty regions (:1645/:1652-1653).
    let mut node_start = u64::MAX;
    let mut node_end = 0u64;
    for r in memory.iter() {
        let s = pfn_up(r.base);
        let e = pfn_down(r.base.wrapping_add(r.size));
        if s >= e {
            continue; // __next_mem_pfn_range skip (memblock.c:1455)
        }
        if s < node_start {
            node_start = s;
        }
        if e > node_end {
            node_end = e;
        }
    }
    if node_start == u64::MAX {
        node_start = 0;
    }

    // calculate_node_totalpages (:1277-1318) per zone.
    let mut zone_start = [0u64; MAX_NR_ZONES];
    let mut zone_spanned = [0u64; MAX_NR_ZONES];
    let mut zone_present = [0u64; MAX_NR_ZONES];
    for i in 0..MAX_NR_ZONES {
        if i == ZONE_MOVABLE {
            continue;
        }
        let zlow = lowest[i];
        let zhigh = highest[i];
        // zone_spanned_pages_in_node (:1207-1234): the clamps assume
        // zone_low <= zone_high (holds by construction: highest =
        // max(..., start) >= start = lowest). The movable adjust
        // (:1132-1155) is a no-op (zone_movable_pfn[] = 0 — D9).
        let mut zs = node_start.min(zhigh).max(zlow);
        let mut ze = node_end.min(zhigh).max(zlow);
        let spanned;
        if ze < node_start || zs > node_end {
            // The node has no pages within the zone's required range.
            spanned = 0;
            zs = 0; // zone_start_pfn = 0 when spanned = 0 (:1303-1305)
        } else {
            // Move the zone boundaries inside the node if necessary.
            if ze > node_end {
                ze = node_end;
            }
            if zs < node_start {
                zs = node_start;
            }
            spanned = ze - zs;
        }
        // present = spanned - absent (:1205 comment) — the harness
        // computes the memory∩span intersection directly (the regions
        // are sorted/disjoint — no double counting; the
        // __absent_pages_in_range walk equivalence — recorded).
        let present = if spanned != 0 {
            memory_present_in_range(memory, zs, zs + spanned)
        } else {
            0
        };
        zone_start[i] = zs;
        zone_spanned[i] = spanned;
        zone_present[i] = present;
    }

    ZoneSpans {
        zone_start,
        zone_spanned,
        zone_present,
    }
}

/// Σ |region pfn range ∩ [zs, ze)| over the memory regions (the present
/// computation — see [`zone_spans`]).
fn memory_present_in_range(memory: &RegionList, zs: u64, ze: u64) -> u64 {
    let mut present = 0u64;
    for r in memory.iter() {
        let rs = pfn_up(r.base);
        let re = pfn_down(r.base.wrapping_add(r.size));
        if rs >= re {
            continue; // __next_mem_pfn_range skip (memblock.c:1455)
        }
        let cs = rs.min(ze).max(zs);
        let ce = re.min(ze).max(zs);
        if cs < ce {
            present += ce - cs;
        }
    }
    present
}

// ---------------------------------------------------------------------------
// The free-range walk (__next_mem_range).
// ---------------------------------------------------------------------------

/// The `for_each_free_mem_range` engine — `__next_mem_range`
/// (memblock.c:1274-1346): the lockstep intersection of the memory
/// regions minus the reserved regions. Yields (start, end) BYTE ranges.
///
/// `should_skip_region` (memblock.c:1207-1246) is false for the corpus
/// domain (NUMA_NO_NODE → numa_valid_node false; flags 0; movable_node
/// off — recorded). The reserved list may be empty (the inner scan then
/// yields each memory region whole — idx_b = 0, r_start = 0, r_end =
/// PHYS_ADDR_MAX).
pub struct FreeRangeWalk<'a> {
    memory: &'a RegionList,
    reserved: &'a RegionList,
    idx_a: usize,
    idx_b: usize,
}

impl<'a> FreeRangeWalk<'a> {
    pub fn new(memory: &'a RegionList, reserved: &'a RegionList) -> Self {
        FreeRangeWalk {
            memory,
            reserved,
            idx_a: 0,
            idx_b: 0,
        }
    }
}

impl Iterator for FreeRangeWalk<'_> {
    type Item = (u64, u64);

    fn next(&mut self) -> Option<(u64, u64)> {
        // The outer loop: `for (; idx_a < type_a->cnt; idx_a++)`
        // (:1283).
        while self.idx_a < self.memory.cnt() {
            let m = self.memory.get(self.idx_a).expect("idx_a < cnt");
            let m_start = m.base;
            let m_end = m.base.wrapping_add(m.size);
            // type_b (reserved) non-NULL → the inner scan (:1304).
            while self.idx_b < self.reserved.cnt() + 1 {
                // r_start = idx_b ? r[-1].base + r[-1].size : 0 (:1311)
                let r_start = if self.idx_b > 0 {
                    let prev = self
                        .reserved
                        .get(self.idx_b - 1)
                        .expect("idx_b - 1 < cnt");
                    prev.base.wrapping_add(prev.size)
                } else {
                    0
                };
                // r_end = idx_b < cnt ? r->base : PHYS_ADDR_MAX (:1312)
                let r_end = if self.idx_b < self.reserved.cnt() {
                    self.reserved.get(self.idx_b).expect("idx_b < cnt").base
                } else {
                    u64::MAX
                };
                // if idx_b advanced past idx_a, break out to advance
                // idx_a (:1317-1318).
                if r_start >= m_end {
                    break;
                }
                // if the two regions intersect, we're done (:1320).
                if m_start < r_end {
                    let out_start = m_start.max(r_start);
                    let out_end = m_end.min(r_end);
                    // The region which ends first is advanced (:1327-
                    // 1331).
                    if m_end <= r_end {
                        self.idx_a += 1;
                    } else {
                        self.idx_b += 1;
                    }
                    return Some((out_start, out_end));
                }
                self.idx_b += 1;
            }
            // The inner loop ended (break or exhaustion) → the outer
            // idx_a++.
            self.idx_a += 1;
        }
        // signal end of iteration (:1344).
        None
    }
}

/// `migratetype_is_mergeable` (mmzone.h:175-178 — mt < MIGRATE_PCPTYPES).
pub(crate) fn migratetype_is_mergeable(mt: u8) -> bool {
    mt < MIGRATE_PCPTYPES
}
