// SPDX-License-Identifier: GPL-2.0-only
//! M-B.11b boot free path — baseline-semantics mirror.
//!
//! Frozen citations (all line-verified against the frozen tree
//! v7.3.9 `d88db0afbbce`, 2026-12-17 — design
//! `docs/design/x86-memory-slice.md` §3.10):
//!
//! - [`FreeRangeWalk`] mirrors `__next_mem_range` (memblock.c:1274-1346)
//!   — the `for_each_free_mem_range` engine (memory minus reserved;
//!   `should_skip_region` memblock.c:1207-1246 is false for the corpus
//!   domain: NUMA_NO_NODE + flags 0 + movable_node off).
//! - [`zone_spans`] mirrors `arch_zone_limits_init` (init.c:999-1011)
//!   + the span loop (mm_init.c:1761-1786) + `get_pfn_range_for_nid`
//!     (:1638-1654) + `zone_spanned_pages_in_node` (:1207-1234) +
//!     `calculate_node_totalpages` (:1277-1318) — the NODE-CLAMPED
//!     spanned/zone_start/present the baseline's zone struct carries
//!     (:1303-1305: zone_start_pfn = 0 when spanned = 0). The payload
//!     integration passes its boot-verified `Mb9ZoneModel` spans (the
//!     single source, design §3.9); this transcription serves the mirror
//!     test (the layering residual — initrd-oracle precedent — recorded).
//! - The free chain: `__free_memory_core` (memblock.c:2351-2370 — the
//!   HIGHMEM-unset max_low_pfn clamp LIVE) → `__free_pages_memory`
//!   (:2326-2347 — the chunk decomposition: order = min(10, __ffs(start)),
//!   start==0 → 10; the shrink loop) → `memblock_free_pages`
//!   (mm_init.c:2409-2425 — DEFERRED dead; the kmsan stub true) →
//!   `__free_pages_core` (page_alloc.c:1617-1665 — MEMINIT_EARLY: the
//!   managed restore; the per-page ClearPageReserved/count-0 effects
//!   unmodeled — no observable effect) → `__free_pages_ok` (:1608-1616
//!   — FPI_TO_TAIL) → `__free_pages_prepare` (the boot-fresh model:
//!   pass — design §3.10 step 7) → `free_one_page` (:1569-1605 — the
//!   lock branch; the llist drain empty) → `split_large_buddy`
//!   (:1537-1558 — the pageblock-order cap) → `__free_one_page`
//!   (:953-1041 — the merge loop).
//! - The buddy lookup: `__find_buddy_pfn` (page_alloc.h:182-185 —
//!   pfn ^ (1 << order)) + `find_buddy_page_pfn` (:201-214) +
//!   `page_is_buddy` (:143-161 — PageBuddy + order + zone-id).
//! - The pageblock migratetype machinery: `get_pfnblock_migratetype`
//!   (page_alloc.c:441-454) over the section usemap (`get_pageblock_bitmap`
//!   :335-343 — SPARSEMEM `section_to_usemap`; `pfn_to_bitidx` :345-353);
//!   `init_pageblock_migratetype` (:548-572 — the memmap-walk mt init;
//!   the mobility flag is 0 during mm_core_init_early — init/main.c:1023
//!   < :1062 — so MIGRATE_MOVABLE is kept); `set_pageblock_migratetype`
//!   (:524-546) via `change_pageblock_range` (:918-927).
//! - The mobility gate: `build_all_zonelists` (page_alloc.c:6196-6199 —
//!   vm_total_pages < pageblock_nr_pages * MIGRATE_TYPES → 1; the
//!   zonelist iteration reduces to the populated zones, the pre-postcore
//!   high_wmark = 0 → vm_total = Σ managed = Σ present — recorded).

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

/// D16 (design §3.10): the per-range transient positional index
/// capacity — the per-range peak block count is ~range_pages/1024 + O(1)
/// (the pair-merge pattern — README); the m4096 largest-free-range peak
/// is ~258; 2048 gives the recorded margin. Overflow fails loud.
pub const RANGE_INDEX_CAP: usize = 2048;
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

// ---------------------------------------------------------------------------
// The list sink (the D16 layering: the payload uses NoopSink — counts +
// conservation only; the mirror test uses a Vec-tracking sink for the
// dump's list order).
// ---------------------------------------------------------------------------

/// The free-list operation events (the D16 sink layering): `inserted`
/// = `__add_to_free_list` (page_alloc.c:807-826 — the boot free path
/// inserts TAIL only — FPI_TO_TAIL, design §3.10 step 10); `deleted` =
/// the `__del_page_from_free_list` (page_alloc.c:857-877) side of a
/// merge (the buddy leaves its ACTUAL list — the insertion-time mt).
pub trait ListSink {
    fn inserted(&mut self, zone: usize, order: u32, mt: u8, pfn: u64);
    fn deleted(&mut self, zone: usize, order: u32, mt: u8, pfn: u64);
}

/// The payload sink (no list tracking — the counts + conservation carry
/// the model; recorded D17: no direct golden print until the consumer
/// units).
pub struct NoopSink;

impl ListSink for NoopSink {
    fn inserted(&mut self, _zone: usize, _order: u32, _mt: u8, _pfn: u64) {}
    fn deleted(&mut self, _zone: usize, _order: u32, _mt: u8, _pfn: u64) {}
}

// ---------------------------------------------------------------------------
// The model.
// ---------------------------------------------------------------------------

/// The model inputs.
pub struct BuddyFreeInput<'a> {
    pub memory: &'a RegionList,
    pub reserved: &'a RegionList,
    /// The max_low_pfn (the __free_memory_core clamp input + the zone
    /// limits).
    pub max_low_pfn: u64,
    /// The node-clamped zone spans (the payload: the Mb9ZoneModel
    /// fields; the mirror: [`zone_spans`]).
    pub zones: &'a ZoneSpans,
}

/// The model output (the conservation carriers).
#[derive(Clone, Debug)]
pub struct BuddyFreeResult {
    /// The per-(zone, order, mt) block counts (the final list lengths).
    pub counts: [[[u64; MIGRATE_TYPES]; NR_PAGE_ORDERS]; MAX_NR_ZONES],
    /// The per-zone managed_pages (the reset-then-restore total).
    pub managed: [u64; MAX_NR_ZONES],
    /// The total pages freed (the totalram_pages_add total).
    pub total_freed: u64,
    /// The build_all_zonelists mobility-gate value (page_alloc.c:6196-
    /// 6199) — recorded (inert for the free path: change_pageblock_range
    /// never fires at boot — the buddy-pair argument).
    pub mobility_disabled: bool,
}

/// Fail-loud errors (D16: overflow/conservation violations are loud).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuddyFreeError {
    /// The per-range block index overflowed RANGE_INDEX_CAP.
    RangeIndexOverflow,
    /// The pageblock map overflowed PAGEBLOCK_MAP_CAP.
    PageblockMapOverflow,
    /// A pfn outside all zone spans reached zone_of (internal — the
    /// freed/buddy pfns are zone-defined; recorded unreachable).
    ZoneUndefined { pfn: u64 },
    /// The conservation invariant violation (D16 fail-loud).
    Conservation {
        what: &'static str,
        observed: u64,
        total: u64,
    },
}

/// One block in the per-range transient positional index (D16).
#[derive(Clone, Copy)]
struct RangeBlock {
    pfn: u64,
    order: u32,
    mt: u8,
}

/// The boot free-path model. The payload instantiates it as a static
/// (the 4 KiB boot stack — setup.S:252 — rules out stack locals for the
/// 2048-entry index + 4096-entry pageblock map; the MB5C_MEMORY
/// precedent).
pub struct BuddyFreeModel {
    range_blocks: [RangeBlock; RANGE_INDEX_CAP],
    range_len: usize,
    pageblock_mt: [u8; PAGEBLOCK_MAP_CAP],
    pageblock_count: usize,
    counts: [[[u64; MIGRATE_TYPES]; NR_PAGE_ORDERS]; MAX_NR_ZONES],
    managed: [u64; MAX_NR_ZONES],
    total_freed: u64,
    mobility_disabled: bool,
    /// The zones of the current run (set in `run` — the model carries
    /// no input reference through the call chain).
    zones_current: ZoneSpans,
}

impl Default for BuddyFreeModel {
    fn default() -> Self {
        Self::new()
    }
}

impl BuddyFreeModel {
    /// Const zero-init (the static pattern — the MB5C_MEMORY precedent).
    pub const fn new() -> Self {
        BuddyFreeModel {
            range_blocks: [RangeBlock { pfn: 0, order: 0, mt: 0 }; RANGE_INDEX_CAP],
            range_len: 0,
            pageblock_mt: [0; PAGEBLOCK_MAP_CAP],
            pageblock_count: 0,
            counts: [[[0; MIGRATE_TYPES]; NR_PAGE_ORDERS]; MAX_NR_ZONES],
            managed: [0; MAX_NR_ZONES],
            total_freed: 0,
            mobility_disabled: false,
            zones_current: ZoneSpans {
                zone_start: [0; MAX_NR_ZONES],
                zone_spanned: [0; MAX_NR_ZONES],
                zone_present: [0; MAX_NR_ZONES],
            },
        }
    }

    /// The final pageblock migratetype at `pfn` (the U-line read —
    /// `get_pfnblock_migratetype` page_alloc.c:441-454 over the usemap
    /// model; the 3-bit PAGEBLOCK_MIGRATETYPE_MASK).
    pub fn pageblock_mt_at(&self, pfn: u64) -> u8 {
        let idx = (pfn >> PAGEBLOCK_ORDER) as usize;
        if idx >= self.pageblock_count {
            0
        } else {
            self.pageblock_mt[idx] & 0b111
        }
    }

    /// The run: the memmap mt walk → the mobility gate → the free walk
    /// → the conservation checks (fail loud — D16). The RESULT is
    /// materialized by value (the caller's stack carries it) — the
    /// TEST path (host stack) AND the payload path's M-B.11d-d seeded
    /// bridge (the conservation consumes the per-cell counts — the
    /// D21 handoff verification; the 16 KiB boot stack budget: the
    /// M-B.11b peak 4496 B + the ~1.4 KiB result + the sink frames —
    /// recorded, the boot matrix re-verifies). The free-path-only
    /// self-check (the result DISCARDED — the smaller frame) stays
    /// available via [`BuddyFreeModel::boot_free_path_check`].
    pub fn run(
        &mut self,
        input: &BuddyFreeInput,
        sink: &mut impl ListSink,
    ) -> Result<BuddyFreeResult, BuddyFreeError> {
        self.run_inner(input, sink)?;
        Ok(BuddyFreeResult {
            counts: self.counts,
            managed: self.managed,
            total_freed: self.total_freed,
            mobility_disabled: self.mobility_disabled,
        })
    }

    /// The payload's boot-time self-check: the run + the conservation
    /// (fail loud — D16) with the result DISCARDED (the payload
    /// consumes neither counts nor list state — D17: no direct golden
    /// print until the consumer units; the Ok/Err carries the
    /// fail-loud signal only). The small return type keeps the boot
    /// stack frame small (the 4 KiB boot stack — the model's statics
    /// carry the state).
    pub fn boot_free_path_check(
        &mut self,
        input: &BuddyFreeInput,
    ) -> Result<(), BuddyFreeError> {
        let mut noop = NoopSink;
        self.run_inner(input, &mut noop)
    }

    fn run_inner(
        &mut self,
        input: &BuddyFreeInput,
        sink: &mut impl ListSink,
    ) -> Result<(), BuddyFreeError> {
        self.reset();
        self.zones_current = *input.zones;

        // 1. The memmap-walk pageblock mt init (the M writes).
        self.memmap_mt_walk(input)?;

        // 2. The build_all_zonelists mobility gate (page_alloc.c:6196-
        //    6199): vm_total_pages = Σ managed (pre-postcore high_wmark
        //    0 → Σ managed = Σ present; the unpopulated zones contribute
        //    0 — the zonelist-reduction recorded). The boot order: this
        //    runs AFTER the memmap walk (mm_core_init_early) and BEFORE
        //    memblock_free_all (mm_core_init — init/main.c:1023 < :1062),
        //    so the memmap walk saw the flag 0 (MIGRATE_MOVABLE kept).
        let vm_total: u64 = input.zones.zone_present.iter().sum();
        self.mobility_disabled =
            vm_total < PAGEBLOCK_NR_PAGES * (MIGRATE_TYPES as u64);

        // 3. The free walk (memblock_free_all's free_low_memory_core_early
        //    core — the reset_all_zones_managed_pages equivalent: the
        //    managed starts at 0 and the free path restores it per
        //    chunk — the model's managed starts at 0 ✓).
        let mut total = 0u64;
        for (start, end) in
            FreeRangeWalk::new(input.memory, input.reserved)
        {
            total += self.free_memory_core(start, end, input.max_low_pfn, sink)?;
        }
        self.total_freed = total;

        // 4. The conservation checks (D16 fail-loud).
        let mut listed = 0u64;
        for z in 0..MAX_NR_ZONES {
            for o in 0..NR_PAGE_ORDERS {
                for mt in 0..MIGRATE_TYPES {
                    listed += self.counts[z][o][mt] * (1u64 << o);
                }
            }
        }
        if listed != total {
            return Err(BuddyFreeError::Conservation {
                what: "listed-pages",
                observed: listed,
                total,
            });
        }
        let managed_sum: u64 = self.managed.iter().sum();
        if managed_sum != total {
            return Err(BuddyFreeError::Conservation {
                what: "managed-pages",
                observed: managed_sum,
                total,
            });
        }

        Ok(())
    }

    fn reset(&mut self) {
        self.range_len = 0;
        self.pageblock_count = 0;
        for row in self.pageblock_mt.iter_mut() {
            *row = 0;
        }
        for z in self.counts.iter_mut() {
            for o in z.iter_mut() {
                for c in o.iter_mut() {
                    *c = 0;
                }
            }
        }
        for m in self.managed.iter_mut() {
            *m = 0;
        }
        self.total_freed = 0;
        self.mobility_disabled = false;
    }

    /// The zone of `pfn` (the span lookup — the zone tiles are
    /// contiguous [dram_start, max_low); the freed/buddy pfns are
    /// zone-defined — recorded unreachable otherwise).
    fn zone_of(&self, zones: &ZoneSpans, pfn: u64) -> Result<usize, BuddyFreeError> {
        for i in 0..MAX_NR_ZONES {
            if i == ZONE_MOVABLE {
                continue;
            }
            let zs = zones.zone_start[i];
            let spanned = zones.zone_spanned[i];
            if spanned != 0 && pfn >= zs && pfn < zs + spanned {
                return Ok(i);
            }
        }
        Err(BuddyFreeError::ZoneUndefined { pfn })
    }

    /// The memmap-walk pageblock mt init: per memory range × populated
    /// zone (present != 0 — populated_zone mmzone.h:1711-1714): the
    /// clamped [lo, hi) — the pageblock-aligned pfns get
    /// `init_pageblock_migratetype(page, pfn, MIGRATE_MOVABLE, false)`
    /// (page_alloc.c:548-572 — the mobility flag 0 at memmap time →
    /// MIGRATE_MOVABLE kept; the write: `__set_pfnblock_flags_mask`
    /// page_alloc.c:464-479 — the 3-bit mask).
    fn memmap_mt_walk(
        &mut self,
        input: &BuddyFreeInput,
    ) -> Result<(), BuddyFreeError> {
        let zones = input.zones;
        for r in input.memory.iter() {
            let rs = pfn_up(r.base);
            let re = pfn_down(r.base.wrapping_add(r.size));
            if rs >= re {
                continue; // __next_mem_pfn_range skip (memblock.c:1455)
            }
            for zone in 0..MAX_NR_ZONES {
                if zone == ZONE_MOVABLE {
                    continue;
                }
                if zones.zone_present[zone] == 0 {
                    continue; // populated_zone
                }
                let zstart = zones.zone_start[zone];
                let zend = zstart + zones.zone_spanned[zone];
                let lo = rs.max(zstart);
                let hi = re.min(zend);
                if lo >= hi {
                    continue;
                }
                // The pageblock-aligned pfns within [lo, hi):
                let first =
                    lo.div_ceil(PAGEBLOCK_NR_PAGES)
                        * PAGEBLOCK_NR_PAGES;
                let mut pfn = first;
                while pfn < hi {
                    self.set_pageblock_mt(pfn, MIGRATE_MOVABLE)?;
                    pfn += PAGEBLOCK_NR_PAGES;
                }
            }
        }
        Ok(())
    }

    fn set_pageblock_mt(
        &mut self,
        pfn: u64,
        mt: u8,
    ) -> Result<(), BuddyFreeError> {
        let idx = (pfn >> PAGEBLOCK_ORDER) as usize;
        if idx >= PAGEBLOCK_MAP_CAP {
            return Err(BuddyFreeError::PageblockMapOverflow);
        }
        self.pageblock_mt[idx] = mt & 0b111;
        if idx + 1 > self.pageblock_count {
            self.pageblock_count = idx + 1;
        }
        Ok(())
    }

    /// `get_pfnblock_migratetype` (page_alloc.c:441-454) — the 3-bit
    /// mask read over the usemap model.
    fn get_pfnblock_migratetype(&self, pfn: u64) -> u8 {
        let idx = (pfn >> PAGEBLOCK_ORDER) as usize;
        if idx >= self.pageblock_count {
            0
        } else {
            self.pageblock_mt[idx] & 0b111
        }
    }

    /// `change_pageblock_range` (page_alloc.c:918-927) +
    /// `set_pageblock_migratetype` (:524-546 — the mobility-flag force).
    /// NEVER fires at boot (the buddy-pair argument — README); modeled
    /// for fidelity.
    fn change_pageblock_range(
        &mut self,
        buddy_pfn: u64,
        order: u32,
        mt: u8,
    ) {
        let nr_pageblocks = 1u64 << (order - PAGEBLOCK_ORDER);
        let mut pfn = buddy_pfn;
        for _ in 0..nr_pageblocks {
            let mut mt = mt;
            // set_pageblock_migratetype (:526-529): the mobility-flag
            // force (the flag at free time — the build_all_zonelists
            // product).
            if self.mobility_disabled && mt < MIGRATE_PCPTYPES {
                mt = MIGRATE_UNMOVABLE;
            }
            let _ = self.set_pageblock_mt(pfn, mt);
            pfn += PAGEBLOCK_NR_PAGES;
        }
    }

    /// `__free_memory_core` (memblock.c:2351-2370) — returns the freed
    /// page count.
    fn free_memory_core(
        &mut self,
        start: u64,
        end: u64,
        max_low_pfn: u64,
        sink: &mut impl ListSink,
    ) -> Result<u64, BuddyFreeError> {
        let start_pfn = pfn_up(start);
        let mut end_pfn = pfn_down(end);
        // HIGHMEM unset → the clamp LIVE (:2360-2361).
        if end_pfn > max_low_pfn {
            end_pfn = max_low_pfn;
        }
        if start_pfn >= end_pfn {
            return Ok(0);
        }
        // The per-range transient index reset (D16 — the cross-range
        // soundness: the head-block-containment argument, README).
        self.range_len = 0;
        self.free_pages_memory(start_pfn, end_pfn, sink)?;
        Ok(end_pfn - start_pfn)
    }

    /// `__free_pages_memory` (memblock.c:2326-2347) — the chunk
    /// decomposition.
    fn free_pages_memory(
        &mut self,
        mut start: u64,
        end: u64,
        sink: &mut impl ListSink,
    ) -> Result<(), BuddyFreeError> {
        while start < end {
            // order = min(MAX_PAGE_ORDER, __ffs(start)); start == 0 →
            // MAX_PAGE_ORDER (the frozen __ffs(0) comment — :2334-2340).
            let mut order = if start == 0 {
                MAX_PAGE_ORDER
            } else {
                MAX_PAGE_ORDER.min(ffs64(start))
            };
            // The shrink loop (:2341-2342): order >= 0 guaranteed
            // (start < end → start + 1 <= end).
            while start + (1u64 << order) > end {
                order -= 1;
            }
            self.memblock_free_pages(start, order, sink)?;
            start += 1u64 << order;
        }
        Ok(())
    }

    /// `memblock_free_pages` (mm_init.c:2409-2425) → `__free_pages_core`
    /// (page_alloc.c:1617-1665 — MEMINIT_EARLY): the managed restore
    /// (:1648); the per-page ClearPageReserved/count-0 effects unmodeled
    /// (no observable effect — recorded) → `__free_pages_ok` (:1608-1616
    /// — FPI_TO_TAIL) → `__free_pages_prepare` (the boot-fresh model:
    /// pass) → `free_one_page` (:1569-1605 — the lock branch; the llist
    /// drain empty) → `split_large_buddy`.
    fn memblock_free_pages(
        &mut self,
        pfn: u64,
        order: u32,
        sink: &mut impl ListSink,
    ) -> Result<(), BuddyFreeError> {
        let zone = self.zone_of_current(pfn)?;
        self.managed[zone] += 1u64 << order;
        self.split_large_buddy(pfn, order, sink)
    }

    /// The zone lookup bound to the run's input (the model carries no
    /// input reference — the zones are passed through the call chain via
    /// the current-run state; recorded).
    fn zone_of_current(&self, _pfn: u64) -> Result<usize, BuddyFreeError> {
        // The zones are stored in self.zones_current (set in run()).
        self.zone_of(&self.zones_current, _pfn)
    }

    /// `split_large_buddy` (page_alloc.c:1537-1558) — the pageblock-order
    /// cap + the per-piece mt read + `__free_one_page`.
    fn split_large_buddy(
        &mut self,
        mut pfn: u64,
        mut order: u32,
        sink: &mut impl ListSink,
    ) -> Result<(), BuddyFreeError> {
        let end = pfn + (1u64 << order);
        // VM_WARN_ON_ONCE alignment/!PageBuddy — caller discipline
        // (inert — DEBUG_VM unset; the decomposition guarantees it).
        if order > PAGEBLOCK_ORDER {
            order = PAGEBLOCK_ORDER;
        }
        loop {
            let mt = self.get_pfnblock_migratetype(pfn);
            self.free_one_page(pfn, order, mt, sink)?;
            pfn += 1u64 << order;
            if pfn == end {
                break;
            }
        }
        Ok(())
    }

    /// `__free_one_page` (page_alloc.c:953-1041) — the merge loop + the
    /// tail insert.
    fn free_one_page(
        &mut self,
        mut pfn: u64,
        mut order: u32,
        mt: u8,
        sink: &mut impl ListSink,
    ) -> Result<(), BuddyFreeError> {
        let zone = self.zone_of_current(pfn)?;
        // account_freepages (:789-804 — the vmstat accounting; the
        // oracle-internal NR_FREE_PAGES check — not modeled in the
        // mirror, recorded).
        // The merge loop (:975-1024): compaction_capture — capc NULL
        // (the boot task — recorded) → false.
        while order < MAX_PAGE_ORDER {
            // __find_buddy_pfn (page_alloc.h:182-185): pfn ^ (1 << order).
            let buddy_pfn = pfn ^ (1u64 << order);
            // find_buddy_page_pfn (page_alloc.h:201-214) + page_is_buddy
            // (:143-161): the per-range index lookup (the cross-range
            // soundness — the head-block-containment argument, README).
            let entry = match self.range_lookup(buddy_pfn) {
                Some(e) => e,
                None => break, // not free → done_merging
            };
            if entry.order != order {
                break; // buddy_order mismatch
            }
            if self.zone_of_current(buddy_pfn)? != zone {
                break; // the zone-id check (:157-159)
            }
            // The order >= pageblock_order guard (:988-999): buddy_mt
            // is read at the guard (the loop-top init :977 is the
            // order < pageblock_order value = migratetype).
            let buddy_mt = if order >= PAGEBLOCK_ORDER {
                let bmt = self.get_pfnblock_migratetype(buddy_pfn);
                if mt != bmt
                    && !(migratetype_is_mergeable(mt)
                        && migratetype_is_mergeable(bmt))
                {
                    break; // done_merging
                }
                bmt
            } else {
                mt
            };
            // page_is_guard — false (DEBUG_PAGEALLOC unset — recorded);
            // __del_page_from_free_list (:857-877 — the list_del is
            // position-agnostic; the removal targets the buddy's ACTUAL
            // list = the insertion-time mt; the per-(zone, order, mt)
            // count decrements with it — area->nr_free is the ORDER-
            // level counter, the dump/check count the per-mt lists).
            self.range_del(buddy_pfn);
            sink.deleted(zone, order, entry.mt, buddy_pfn);
            self.counts[zone][order as usize][entry.mt as usize] -= 1;
            if buddy_mt != mt {
                // change_pageblock_range (:1014-1019 — never fires
                // at boot — the buddy-pair argument; modeled).
                self.change_pageblock_range(buddy_pfn, order, mt);
            }
            // The combined block (:1021-1023): combined_pfn =
            // buddy_pfn & pfn; order++.
            let combined = buddy_pfn & pfn;
            pfn = combined;
            order += 1;
        }
        // done_merging (:1026-1036): set_buddy_order + the TAIL insert
        // (FPI_TO_TAIL — page_alloc.c:1029-1030; the shuffle branches
        // dead — SHUFFLE unset + FPI_TO_TAIL first).
        self.range_insert(pfn, order, mt)?;
        sink.inserted(zone, order, mt, pfn);
        self.counts[zone][order as usize][mt as usize] += 1;
        Ok(())
    }

    // --- The per-range transient index (D16). ---

    fn range_lookup(&self, pfn: u64) -> Option<RangeBlock> {
        for i in 0..self.range_len {
            if self.range_blocks[i].pfn == pfn {
                return Some(self.range_blocks[i]);
            }
        }
        None
    }

    fn range_insert(
        &mut self,
        pfn: u64,
        order: u32,
        mt: u8,
    ) -> Result<(), BuddyFreeError> {
        if self.range_len >= RANGE_INDEX_CAP {
            return Err(BuddyFreeError::RangeIndexOverflow);
        }
        self.range_blocks[self.range_len] = RangeBlock { pfn, order, mt };
        self.range_len += 1;
        Ok(())
    }

    fn range_del(&mut self, pfn: u64) {
        // The buddy was found by the lookup → present (swap-remove —
        // the index order is irrelevant; the lookup scans by pfn).
        for i in 0..self.range_len {
            if self.range_blocks[i].pfn == pfn {
                self.range_blocks[i] = self.range_blocks[self.range_len - 1];
                self.range_len -= 1;
                return;
            }
        }
        // Unreachable (the lookup preceded — recorded).
    }
}

/// `migratetype_is_mergeable` (mmzone.h:175-178 — mt < MIGRATE_PCPTYPES).
pub(crate) fn migratetype_is_mergeable(mt: u8) -> bool {
    mt < MIGRATE_PCPTYPES
}

/// `__ffs` (bitops.h) — the frozen caller guards start == 0
/// (memblock.c:2334-2340), so the __ffs(0) undefined case never reaches
/// this.
fn ffs64(x: u64) -> u32 {
    debug_assert!(x != 0);
    let mut n = 0u32;
    let mut v = x;
    while v & 1 == 0 {
        v >>= 1;
        n += 1;
    }
    n
}

/// The module-level convenience (the payload's boot-time self-check —
/// the MB11 integration point; see kernel-x86-64/src/main.rs). The
/// result is DISCARDED (the Ok/Err carries the fail-loud signal only —
/// D17); the small return type keeps the boot stack frame small.
pub fn boot_free_path_check(
    model: &mut BuddyFreeModel,
    input: &BuddyFreeInput,
) -> Result<(), BuddyFreeError> {
    model.boot_free_path_check(input)
}
