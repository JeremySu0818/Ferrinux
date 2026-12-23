//! The buddy allocator OBJECT-side allocation core (F.4a) — the
//! `mm/page_alloc.c` alloc-side functions operating on the REAL page
//! objects, zones and free lists of [`BuddyObjModel`] (the `objfree`
//! module holds the free side; this module holds the alloc side).
//!
//! Upstream sources (the pinned reference checkout, v7.3.9, verified
//! line-for-line at porting time):
//!
//! | model | upstream |
//! |---|---|
//! | [`BuddyObjModel::get_page_from_free_area`] | page_alloc.c:886-891 |
//! | [`BuddyObjModel::expand`] | page_alloc.c:1734-1760 |
//! | [`BuddyObjModel::page_del_and_expand`] | page_alloc.c:1762-1771 |
//! | [`BuddyObjModel::rmqueue_smallest`] | page_alloc.c:1921-1944 |
//! | [`BuddyObjModel::should_try_claim_block`] | page_alloc.c:2244-2282 |
//! | [`BuddyObjModel::find_suitable_fallback`] | page_alloc.c:2292-2316 |
//! | [`BuddyObjModel::rmqueue_steal`] | page_alloc.c:2454-2479 |
//! | [`BuddyObjModel::try_to_claim_block`] | page_alloc.c:2324-2388 |
//! | [`BuddyObjModel::rmqueue_claim`] | page_alloc.c:2399-2448 |
//! | [`BuddyObjModel::prep_move_freepages_block`] | page_alloc.c:2007-2052 |
//! | [`BuddyObjModel::move_freepages_block`] | page_alloc.c:1974-2005 (the `__`-prefixed inner — the `try_to_claim_block` partial leg calls the inner directly, :2384) |
//! | (move_to_free_list leg — objfree `list_move_tail`) | page_alloc.c:832-856 |
//! | (del_page_from_free_list accounted leg) | page_alloc.c:879-884 |
//! | [`BuddyObjModel::pcp_allowed_order`] | page_alloc.c:679-688 |
//! | [`BuddyObjModel::rmqueue_buddy`] | page_alloc.c:3247-3301 |
//! | [`BuddyObjModel::rmqueue_dispatch`] | page_alloc.c:2493-2560 |
//! | [`BuddyObjModel::rmqueue`] | page_alloc.c:3442-3469 |
//! | [`BuddyObjModel::get_page_from_freelist`] | page_alloc.c:3825+ |
//! | [`BuddyObjModel::gfp_zone`] | include/linux/gfp.h:134 |
//!
//! # Difference from the count model (`alloc.rs`)
//!
//! The count model (`BuddyAllocModel`) stores the lists as pfn
//! arrays + lengths and the vmstat folds; every operation here is the
//! REAL state transition on the page objects instead: `list_del` /
//! `list_add` / `list_add_tail` on the arena `next`/`prev` links with
//! C's link VALUES (the `&list_head` identity addresses — the
//! `store::PageArena` translation), the `PageBuddy` flag +
//! `private` order set/cleared exactly where C's
//! `set_buddy_order`/`__del_page_from_free_list` do it, and the
//! `account_freepages` vmstat legs against `ZoneObj::nr_free_pages` /
//! `nr_free_highatomic` (the `Memory:` consumer input — the whole
//! point of this module: the payload's allocation consumption must
//! flow into the SAME accounting the free side maintains).
//!
//! # Boot-era reductions (shared with the count model, each recorded)
//!
//! - `set_page_guard` (expand :1746): CONFIG_UNACCEPTED_MEMORY unset
//!   → always false (the `continue` leg is dead).
//! - `check_new_pages` (rmqueue_buddy :3255-3287 do-while):
//!   is_check_pages_enabled false at boot (MEMORY_HOTPLUG +
//!   PAGE_REPORTING unset) → single iteration, no checks.
//! - watermarks: the boot slice carries no `_watermark[]` (they are
//!   ZERO until `init_per_zone_wmark_min` — the consumer era) →
//!   `zone_watermark_fast` (the get_page_from_freelist gate) ALWAYS
//!   passes; the lowmem_reserve/node_reclaim/deferred legs are dead
//!   (count-model pin alloc.rs:1908-1912).
//! - pcp: the boot pagesets have high = 0, batch = 1 (D19 —
//!   per_cpu_pages_init :6332-6354, BOOT_PAGESET_* :6080-6081) → the
//!   pcp lists NEVER hold a page across calls: every order ≤ 3
//!   alloc is a single-batch refill straight from the buddy. The
//!   object model reduces `rmqueue_pcplist` to the `rmqueue_buddy`
//!   pass-through; the pcp STATE bookkeeping (free_count, counts)
//!   stays with the count-model PcpState until its consumers re-anchor.
//! - the `rmqueue` ALLOC_KSWAPD ZONE_BOOSTED_WATERMARK leg
//!   (:3460-3465) and `try_to_claim_block`'s `boost_watermark`
//!   (:2348-2349): watermarks 0 → boost always false (dead).
//! - `boost/ALLOC_HIGHATOMIC` (rmqueue_buddy :3263-3264,
//!   :3276-3279, :3293-3295): boot gfp sets neither ALLOC_HIGHATOMIC
//!   nor ALLOC_OOM (D20).
//! - `page_has_movable_ops` (prep_move :2046): boot-fresh — no page
//!   has a mapping with movable ops (the PageFlags CHECK_AT_PREP
//!   alloc-side check keeps `mapping` 0 for returned pages).
//! - CONFIG_CMA (the `__rmqueue_cma_fallback` no-op leg :1946-1956),
//!   CONFIG_MEMORY_ISOLATION (isolate mt / find_large_buddy),
//!   CONFIG_UNACCEPTED_MEMORY, page_owner/kfence legs: unset in the
//!   pinned reference config (recorded at the call sites).
//!
//! # Verification contract
//!
//! Every function must be host-tested cell-by-cell against the same
//! C-oracle dumps the count model consumes (the three-way
//! C == count == OBJECT differential — `tests/` oracle harness), and
//! the payload SLUB supplier re-anchors onto
//! [`BuddyObjModel::get_page_from_freelist`] as the consumer unit.

use crate::alloc::{
    ALLOC_NOFRAGMENT, AllocContext, FALLBACKS, FallbackResult, GFP_MOVABLE_MASK, GFP_MOVABLE_SHIFT,
    GFP_ZONEMASK, PAGE_ALLOC_COSTLY_ORDER, RmqueueMode,
};
use crate::free::{
    MAX_PAGE_ORDER, MIGRATE_MOVABLE, MIGRATE_PCPTYPES, MIGRATE_RECLAIMABLE, MIGRATE_TYPES,
    MIGRATE_UNMOVABLE, NR_PAGE_ORDERS, PAGEBLOCK_NR_PAGES, PAGEBLOCK_ORDER, ZONE_DMA, ZONE_DMA32,
    ZONE_MOVABLE, ZONE_NORMAL,
};
use crate::obj::{GFP_COMP, PG_HEAD, PG_LRU, TAIL_MAPPING};
use crate::objfree::{BuddyObjError, BuddyObjModel, Slot};

impl<'a> BuddyObjModel<'a> {
    // ------------------------------------------------------------------
    // Piece (1): the smallest-fit core.
    // ------------------------------------------------------------------

    /// `get_page_from_free_area` (page_alloc.c:886-891) —
    /// `list_first_entry_or_null(&area->free_list[mt], …, buddy_list)`:
    /// the HEAD block's pfn, None when the list is empty. Fail-loud
    /// ([`BuddyObjError::CorruptList`]) when the first link resolves to
    /// neither the sentinel head nor an arena page.
    pub fn get_page_from_free_area(
        &self,
        zone: usize,
        order: usize,
        mt: usize,
    ) -> Result<Option<u64>, BuddyObjError> {
        let head = Slot::Head(zone, order, mt as u8);
        let addr = self.read_next(head);
        if addr == self.slot_key(head) {
            return Ok(None); // list_empty — first_entry_or_null NULL.
        }
        match self.memmap.pfn_of_list_key(addr) {
            Some(pfn) => Ok(Some(pfn)),
            None => Err(BuddyObjError::CorruptList { addr }),
        }
    }

    /// `free_area_empty` (page_alloc.h:301-304 — `list_empty` for the
    /// mt list of `free_area[order]`).
    fn free_area_empty(&self, zone: usize, order: usize, mt: usize) -> bool {
        let head = Slot::Head(zone, order, mt as u8);
        self.read_next(head) == self.slot_key(head)
    }

    /// `expand` (page_alloc.c:1734-1760) — split the block
    /// `page` (order `high`) down to order `low`: repeatedly halve,
    /// `__add_to_free_list(&page[size], zone, high, mt, /*tail=*/false)`
    /// (the HEAD insert) + `set_buddy_order(&page[size], high)`
    /// (private = order, then the PageBuddy flag — the frozen
    /// :727-731 order), on the UPPER half. Returns `nr_added` (the
    /// pages added to the free lists).
    ///
    /// `set_page_guard` (:1746): CONFIG_UNACCEPTED_MEMORY unset →
    /// false (the `continue` leg dead — recorded).
    fn expand(
        &mut self,
        zone: usize,
        page: u64,
        low: usize,
        high: usize,
        mt: u8,
    ) -> Result<u64, BuddyObjError> {
        let mut size = 1u64 << high;
        let mut nr_added = 0u64;
        let mut h = high;
        while h > low {
            h -= 1;
            size >>= 1;
            // C order: __add_to_free_list THEN set_buddy_order (:1751-
            // :1753). The add carries the VM_WARN_ONCE migratetype
            // guard (the add_to_free_list model's MigratetypeMismatch).
            let p = page + size;
            self.add_to_free_list(p, zone, h, mt, false)?;
            let obj = self
                .memmap
                .page_mut(p)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn: p })?;
            obj.set_buddy_order(h as u64)?;
            nr_added += size;
        }
        Ok(nr_added)
    }

    /// `page_del_and_expand` (page_alloc.c:1762-1771) — the
    /// rmqueue_smallest/rmqueue_steal workhorse:
    /// `__del_page_from_free_list(page, zone, high, mt)` (the INTERNAL
    /// unaccounted del — the model's objfree `del_page_from_free_list`),
    /// `expand` down to `low`, then the single
    /// `account_freepages(zone, -((1 << high) - nr_added), mt)`.
    fn page_del_and_expand(
        &mut self,
        pfn: u64,
        zone: usize,
        low: usize,
        high: usize,
        mt: u8,
    ) -> Result<u64, BuddyObjError> {
        let mut nr_pages = 1i64 << high;
        self.del_page_from_free_list(pfn, zone, high, mt)?;
        nr_pages -= self.expand(zone, pfn, low, high, mt)? as i64;
        self.account_freepages(zone, -nr_pages, mt);
        Ok(pfn)
    }

    /// `__rmqueue_smallest` (page_alloc.c:1921-1944) — the smallest-
    /// fit scan over the preferred mt: the FIRST non-empty list at
    /// order >= `order` gives up its HEAD block, split down by
    /// `page_del_and_expand`.
    pub fn rmqueue_smallest(
        &mut self,
        zone: usize,
        order: u32,
        mt: u8,
    ) -> Result<Option<u64>, BuddyObjError> {
        for current_order in (order as usize)..NR_PAGE_ORDERS {
            if let Some(page) = self.get_page_from_free_area(zone, current_order, mt as usize)? {
                let page =
                    self.page_del_and_expand(page, zone, order as usize, current_order, mt)?;
                return Ok(Some(page));
            }
        }
        Ok(None)
    }

    // ------------------------------------------------------------------
    // Piece (2): the fallbacks / steal branches.
    // ------------------------------------------------------------------

    /// `struct free_area.nr_free` (mmzone.h:195-198) — the real field
    /// (the count model mirrors it by summing the list lengths; here
    /// it IS the counter maintained by the add/del/move legs).
    fn nr_free(&self, zone: usize, order: usize) -> u64 {
        self.zones[zone].free_area[order].nr_free
    }

    /// `should_try_claim_block` (page_alloc.c:2244-2282).
    fn should_try_claim_block(&self, order: usize, start_mt: usize) -> bool {
        if order >= PAGEBLOCK_ORDER as usize {
            return true;
        }
        if order >= (PAGEBLOCK_ORDER / 2) as usize {
            return true;
        }
        if start_mt == MIGRATE_RECLAIMABLE as usize || start_mt == MIGRATE_UNMOVABLE as usize {
            return true;
        }
        // page_group_by_mobility_disabled (the model's mobility flag).
        self.mobility_disabled
    }

    /// `find_suitable_fallback` (page_alloc.c:2292-2316) — the
    /// frozen leg order: (1) `claimable && !should_try_claim_block` →
    /// NoClaim; (2) `area->nr_free == 0` → Empty; (3) the first
    /// `fallbacks[start_mt]` entry with a non-empty mt list → Found;
    /// (4) Empty.
    fn find_suitable_fallback(
        &self,
        zone: usize,
        order: usize,
        start_mt: usize,
        claimable: bool,
    ) -> (FallbackResult, Option<usize>) {
        debug_assert!(start_mt < MIGRATE_PCPTYPES as usize);
        if claimable && !self.should_try_claim_block(order, start_mt) {
            return (FallbackResult::NoClaim, None);
        }
        if self.nr_free(zone, order) == 0 {
            return (FallbackResult::Empty, None);
        }
        for &fallback_mt in &FALLBACKS[start_mt] {
            if !self.free_area_empty(zone, order, fallback_mt as usize) {
                return (FallbackResult::Found, Some(fallback_mt as usize));
            }
        }
        (FallbackResult::Empty, None)
    }

    /// `__rmqueue_steal` (page_alloc.c:2454-2479) — ascending
    /// current_order, `find_suitable_fallback(claimable=false)`; on
    /// Found: `get_page_from_free_area(area, fallback_mt)` then
    /// `page_del_and_expand(zone, page, order, current_order,
    /// fallback_mt)` — steal the block, leave the rest of the
    /// pageblock's type (the split halves go to the FALLBACK mt).
    fn rmqueue_steal(
        &mut self,
        zone: usize,
        order: u32,
        start_mt: u8,
    ) -> Result<Option<u64>, BuddyObjError> {
        for current_order in (order as usize)..NR_PAGE_ORDERS {
            let (result, fallback_mt) =
                self.find_suitable_fallback(zone, current_order, start_mt as usize, false);
            if result == FallbackResult::Empty {
                continue;
            }
            let fallback_mt = fallback_mt.expect("Found implies a fallback migratetype");
            let page = self
                .get_page_from_free_area(zone, current_order, fallback_mt)?
                .ok_or(BuddyObjError::CorruptList {
                    addr: self.head_addr(zone, current_order, fallback_mt),
                })?;
            let page = self.page_del_and_expand(
                page,
                zone,
                order as usize,
                current_order,
                fallback_mt as u8,
            )?;
            return Ok(Some(page));
        }
        Ok(None)
    }

    // ------------------------------------------------------------------
    // Piece (3+4): the claim branches (FULL + PARTIAL).
    // ------------------------------------------------------------------

    /// `try_to_claim_block` (page_alloc.c:2324-2388) — both legs:
    ///
    /// FULL (`current_order >= pageblock_order`, :2331-2341):
    /// `del_page_from_free_list` (the ACCOUNTED del — :879-884 = the
    /// internal del + `account_freepages(-(1 << order))`),
    /// `change_pageblock_range(page, current_order, start_type)`
    /// (:918-927), `expand(..., start_type)`,
    /// `account_freepages(zone, +nr_added, start_type)`.
    ///
    /// PARTIAL (:2348-2387): `boost_watermark` leg dead (watermarks
    /// 0 — recorded); `prep_move_freepages_block` (zone-boundary
    /// gate + the real free/movable counts); the
    /// `free_pages + alike_pages >= 1 << (pageblock_order - 1) ||
    /// page_group_by_mobility_disabled` gate (:2381-2382 — the model's
    /// mobility flag); then `__move_freepages_block` (:1974-2005) +
    /// `set_pageblock_migratetype(start_pfn, start_type)` (:526+ —
    /// the mobility clamp mirrored at the call, as the
    /// change_pageblock_range leg already does) +
    /// `__rmqueue_smallest(zone, order, start_type)`.
    fn try_to_claim_block(
        &mut self,
        pfn: u64,
        zone: usize,
        current_order: usize,
        order: usize,
        start_type: usize,
        block_type: usize,
    ) -> Result<Option<u64>, BuddyObjError> {
        if current_order >= PAGEBLOCK_ORDER as usize {
            self.del_page_from_free_list_accounted(pfn, zone, current_order, block_type as u8)?;
            self.change_pageblock_range(pfn, current_order as u32, start_type as u8)?;
            let nr_added = self.expand(zone, pfn, order, current_order, start_type as u8)?;
            self.account_freepages(zone, nr_added as i64, start_type as u8);
            return Ok(Some(pfn));
        }

        // boost_watermark (:2348-2349): watermarks 0 → false (dead —
        // recorded, the count-model alloc.rs:1341-1346 pin).
        let Some((start_pfn, free_pages, movable_pages)) =
            self.prep_move_freepages_block(zone, pfn)?
        else {
            // "moving whole block can fail due to zone boundary
            // conditions" (:2352) → NULL.
            return Ok(None);
        };
        let alike_pages: i64 = if start_type == MIGRATE_MOVABLE as usize {
            movable_pages
        } else if block_type == MIGRATE_MOVABLE as usize {
            (PAGEBLOCK_NR_PAGES as i64) - (free_pages + movable_pages)
        } else {
            0
        };
        if free_pages + alike_pages >= (1i64 << (PAGEBLOCK_ORDER as usize - 1))
            || self.mobility_disabled
        {
            self.move_freepages_block(zone, start_pfn, block_type, start_type)?;
            // set_pageblock_migratetype (:526+) — the mobility clamp
            // lives INSIDE it (:529-531); mirrored as objfree's
            // change_pageblock_range leg does.
            let mut mt = start_type as u8;
            if self.mobility_disabled && mt < MIGRATE_PCPTYPES {
                mt = MIGRATE_UNMOVABLE;
            }
            self.set_pageblock_mt(start_pfn, mt)?;
            return self.rmqueue_smallest(zone, order as u32, start_type as u8);
        }
        Ok(None)
    }

    /// `__rmqueue_claim` (page_alloc.c:2399-2448) — the
    /// `min_order` gate (`order < pageblock_order && ALLOC_NOFRAGMENT`
    /// → min_order = pageblock_order, :2413-2414), then the DESCENT
    /// from MAX_PAGE_ORDER to min_order: `find_suitable_fallback
    /// (claimable=true)` — Empty continues, NoClaim BREAKS (:2431-
    /// 2432); Found: `get_page_from_free_area` + `try_to_claim_block`
    /// — a claimed page returns; else the descent continues.
    fn rmqueue_claim(
        &mut self,
        zone: usize,
        order: usize,
        start_migratetype: usize,
        alloc_flags: u32,
    ) -> Result<Option<u64>, BuddyObjError> {
        let mut min_order = order;
        if order < PAGEBLOCK_ORDER as usize && (alloc_flags & ALLOC_NOFRAGMENT) != 0 {
            min_order = PAGEBLOCK_ORDER as usize;
        }
        let mut current_order = MAX_PAGE_ORDER as usize;
        while current_order >= min_order {
            let (result, fallback_mt) =
                self.find_suitable_fallback(zone, current_order, start_migratetype, true);
            match result {
                FallbackResult::Empty => {}
                FallbackResult::NoClaim => break,
                FallbackResult::Found => {
                    let fallback_mt = fallback_mt.expect("Found implies a fallback migratetype");
                    let page = self
                        .get_page_from_free_area(zone, current_order, fallback_mt)?
                        .ok_or(BuddyObjError::CorruptList {
                            addr: self.head_addr(zone, current_order, fallback_mt),
                        })?;
                    let claimed = self.try_to_claim_block(
                        page,
                        zone,
                        current_order,
                        order,
                        start_migratetype,
                        fallback_mt,
                    )?;
                    if let Some(page) = claimed {
                        return Ok(Some(page));
                    }
                }
            }
            if current_order == 0 {
                break;
            }
            current_order -= 1;
        }
        Ok(None)
    }

    // ------------------------------------------------------------------
    // Piece (4) helpers: the pageblock free-page moves.
    // ------------------------------------------------------------------

    /// `zone_spans_pfn` (the model's zone span fields — the count
    /// model's `zone_spans_pfn`, mm.h's static-inline predicate over
    /// `zone_start_pfn`/`spanned_pages`).
    fn zone_spans_pfn(&self, zone: usize, pfn: u64) -> bool {
        let z = &self.zones[zone];
        z.zone_start_pfn <= pfn && pfn < z.zone_start_pfn + z.spanned_pages
    }

    /// `prep_move_freepages_block` (page_alloc.c:2007-2052) — the
    /// zone-boundary gate (`!zone_spans_pfn(start) ||
    /// !zone_spans_pfn(end - 1)` → false — the whole-block move
    /// refuses to straddle zones) + the REAL pageblock census: walk
    /// `start..end`, PageBuddy heads contribute `1 <<
    /// buddy_order` to `num_free` (skipping the block), otherwise
    /// `PageLRU(page) || page_has_movable_ops(page)` contributes 1 to
    /// `num_movable`.
    ///
    /// The `num_free`/`num_movable` legs run HERE (the count model's
    /// reduction is lifted where the object state makes them exact).
    /// `page_has_movable_ops` is boot-fresh FALSE (no mapping with
    /// movable ops exists — recorded); `PageLRU` reads the modeled
    /// `PG_LRU` flag (unsettable by any landed subsystem until the
    /// LRU era — the honest boot-fresh reading of real state).
    fn prep_move_freepages_block(
        &self,
        zone: usize,
        pfn: u64,
    ) -> Result<Option<(u64, i64, i64)>, BuddyObjError> {
        let start = pfn & !(PAGEBLOCK_NR_PAGES - 1); // pageblock_start_pfn
        let end = start + PAGEBLOCK_NR_PAGES; // pageblock_end_pfn
        if !self.zone_spans_pfn(zone, start) || !self.zone_spans_pfn(zone, end - 1) {
            return Ok(None);
        }
        let mut free_pages = 0i64;
        let mut movable_pages = 0i64;
        let mut p = start;
        while p < end {
            let page = self
                .memmap
                .page(p)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn: p })?;
            if page.is_buddy() {
                let nr = 1i64 << page.buddy_order();
                free_pages += nr;
                p += nr as u64;
                continue;
            }
            // page_has_movable_ops: boot-fresh false (recorded).
            if page.flags & PG_LRU != 0 {
                movable_pages += 1;
            }
            p += 1;
        }
        Ok(Some((start, free_pages, movable_pages)))
    }

    /// `move_to_free_list` (page_alloc.c:832-856) — the block keeps
    /// its buddy state; ONLY the list membership + the per-mt vmstat
    /// legs move: `list_move_tail` (the DEL from the old-mt list + the
    /// TAIL insert into the new-mt list — the SAME `free_area`, so
    /// `nr_free` is untouched by C here), then
    /// `account_freepages(zone, -nr, old_mt)` +
    /// `account_freepages(zone, +nr, new_mt)`.
    ///
    /// The `NR_FREE_PAGES_BLOCKS` leg (:849-854) moves only on
    /// is_migrate_isolate TRANSITIONS — no isolate mt exists in the
    /// model (MEMORY_ISOLATION unset, recorded).
    ///
    /// The `VM_WARN_ONCE(get_pageblock_migratetype(page) != old_mt)`
    /// guard: LIVE as a check here — the C caller (`__move_freepages_
    /// block`) moves blocks whose pageblock mt is still `old_mt` (the
    /// set_pageblock_migratetype comes AFTER the moves, :2384-2385).
    fn move_to_free_list(
        &mut self,
        pfn: u64,
        zone: usize,
        order: usize,
        old_mt: usize,
        new_mt: usize,
    ) -> Result<(), BuddyObjError> {
        let found = self.get_pfnblock_migratetype(pfn);
        if found != old_mt as u8 {
            return Err(BuddyObjError::MigratetypeMismatch {
                pfn,
                expected: old_mt as u8,
                found,
            });
        }
        self.list_move_tail(
            Slot::Page(pfn),
            Slot::Head(zone, order, old_mt as u8),
            Slot::Head(zone, order, new_mt as u8),
        )?;
        let nr = 1i64 << order;
        self.account_freepages(zone, -nr, old_mt as u8);
        self.account_freepages(zone, nr, new_mt as u8);
        Ok(())
    }

    /// `__move_freepages_block` (page_alloc.c:1974-2005) — walk
    /// `start_pfn..end_pfn` by the REAL PageBuddy state: a non-buddy
    /// page steps 1; a PageBuddy head `move_to_free_list`s (order =
    /// buddy_order) and both `pfn` and `pages_moved` step `1 << order`.
    /// (The `VM_BUG_ON` node/zone legs (:1991-1992) hold by
    /// construction over the single-node model.)
    fn move_freepages_block(
        &mut self,
        zone: usize,
        start_pfn: u64,
        old_mt: usize,
        new_mt: usize,
    ) -> Result<u64, BuddyObjError> {
        debug_assert_eq!(start_pfn & (PAGEBLOCK_NR_PAGES - 1), 0); // VM_WARN_ON :1981
        let end_pfn = start_pfn + PAGEBLOCK_NR_PAGES;
        let mut pfn = start_pfn;
        let mut pages_moved = 0u64;
        while pfn < end_pfn {
            let page = self
                .memmap
                .page(pfn)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn })?;
            if !page.is_buddy() {
                pfn += 1;
                continue;
            }
            let order = page.buddy_order() as usize;
            self.move_to_free_list(pfn, zone, order, old_mt, new_mt)?;
            pfn += 1u64 << order;
            pages_moved += 1u64 << order;
        }
        Ok(pages_moved)
    }

    // ------------------------------------------------------------------
    // Piece (5): the boot-time dispatch chain (pcp/buddy/rmqueue/
    // get_page_from_freelist + the ac construction).
    // ------------------------------------------------------------------

    /// `pcp_allowed_order` (page_alloc.c:679-688) — `order <=
    /// PAGE_ALLOC_COSTLY_ORDER` (the `is_allowed_migratetype`-based
    /// THP leg: order > costly returns true there but the rmqueue
    /// caller's `!pcp_allowed_order` gate makes the simple form the
    /// effective one — the count-model pin). pub(crate): the objfree
    /// runtime free entry (F.4b) gates on it too.
    pub(crate) fn pcp_allowed_order(&self, order: u32) -> bool {
        order <= PAGE_ALLOC_COSTLY_ORDER
    }

    /// `__rmqueue_pcplist` (page_alloc.c:3355-3397) under the D19
    /// boot-pageset reduction (`high = 0 < batch = 1` → the refill
    /// batch is exactly 1 and the pcp list never holds a page across
    /// calls): the observed transition is the single
    /// `rmqueue_bulk(1) → rmqueue_buddy` + pop, i.e. a straight pass
    /// through to the buddy. The pcp STATE leg that still runs in
    /// that era is modeled: `pcp->free_count >>= 1` (:3418 — "on
    /// allocation, reduce the number of pages that are batch freed";
    /// the P-record witness with the F.4b object PcpState — the
    /// count-model M-B.12c lift applies identically here).
    fn rmqueue_pcplist(
        &mut self,
        zone: usize,
        order: u32,
        alloc_flags: u32,
        migratetype: u8,
    ) -> Result<Option<u64>, BuddyObjError> {
        self.pcp.free_count >>= 1;
        self.rmqueue_buddy(zone, order, alloc_flags, migratetype)
    }

    /// `rmqueue_buddy` (page_alloc.c:3247-3301) — the direct buddy
    /// worker: the LOCAL `rmqm = RMQUEUE_NORMAL` (the sticky mode does
    /// not cross calls) → [`Self::rmqueue_dispatch`]. The reductions
    /// are the count model's (alloc.rs:1630-1660, all recorded):
    /// zone->lock implicit (single-threaded), the ALLOC_NOLOCK
    /// trylock cold, ALLOC_HIGHATOMIC legs cold (D20), the OOM/atomic
    /// retry cold (D20), `check_new_pages` single-iteration,
    /// `reserve_highatomic_pageblock` skipped, the vmstat legs
    /// (`PGALLOC`/`zone_statistics` — the `preferred_zone` param is
    /// dropped with them).
    fn rmqueue_buddy(
        &mut self,
        zone: usize,
        order: u32,
        alloc_flags: u32,
        migratetype: u8,
    ) -> Result<Option<u64>, BuddyObjError> {
        let (page, _mode) =
            self.rmqueue_dispatch(zone, order, migratetype, alloc_flags, RmqueueMode::Normal)?;
        Ok(page)
    }

    /// `__rmqueue` (page_alloc.c:2493-2560) — the sticky-mode
    /// dispatch: NORMAL (smallest-fit, fallthrough on miss) → the CMA
    /// leg (`__rmqueue_cma_fallback` — CONFIG_CMA unset, the body is
    /// the no-op :2529-2531 — recorded) → CLAIM (fallthrough from
    /// Normal/Cma, direct on Steal→Claim promotion; on miss
    /// fallthrough) → STEAL (gated on `!ALLOC_NOFRAGMENT`, :2552).
    /// The mode transitions match the count model's verified table
    /// (alloc.rs:1536-1580): Normal-miss → mode stays Normal on
    /// Claim-success (the "replenished preferred freelist" leg),
    /// Steal-success → Steal.
    pub fn rmqueue_dispatch(
        &mut self,
        zone: usize,
        order: u32,
        migratetype: u8,
        alloc_flags: u32,
        mode: RmqueueMode,
    ) -> Result<(Option<u64>, RmqueueMode), BuddyObjError> {
        if mode == RmqueueMode::Normal {
            let page = self.rmqueue_smallest(zone, order, migratetype)?;
            if page.is_some() {
                return Ok((page, RmqueueMode::Normal));
            }
        }
        if mode == RmqueueMode::Normal || mode == RmqueueMode::Cma || mode == RmqueueMode::Claim {
            let page =
                self.rmqueue_claim(zone, order as usize, migratetype as usize, alloc_flags)?;
            if page.is_some() {
                return Ok((page, RmqueueMode::Normal));
            }
        }
        if (alloc_flags & ALLOC_NOFRAGMENT) == 0 {
            let page = self.rmqueue_steal(zone, order, migratetype)?;
            if page.is_some() {
                return Ok((page, RmqueueMode::Steal));
            }
        }
        Ok((None, mode))
    }

    /// `gfp_migratetype` (mm/page_alloc.c — the GFP movable-bit
    /// decode; the count model's verified table, single-sourced
    /// through the shared GFP constants).
    pub fn gfp_migratetype(&self, gfp: u32) -> u8 {
        if self.mobility_disabled {
            return MIGRATE_UNMOVABLE;
        }
        ((gfp & GFP_MOVABLE_MASK) >> GFP_MOVABLE_SHIFT) as u8
    }

    /// `gfp_zone` (include/linux/gfp.h:134-161) — the OPT_ZONE_*
    /// decode (the count model's verified table: the
    /// GFP_ZONEMASK bit-combination → zone, the HIGHMEM leg to
    /// ZONE_NORMAL; the GFP_ZONE_BAD combination panics).
    pub fn gfp_zone(&self, gfp: u32) -> usize {
        let bit = (gfp & GFP_ZONEMASK) as usize;
        match bit {
            0 => ZONE_NORMAL,
            1 => ZONE_DMA,
            2 => ZONE_NORMAL, // __GFP_HIGHMEM → OPT_ZONE_HIGHMEM.
            4 => ZONE_DMA32,
            8 => ZONE_NORMAL, // __GFP_MOVABLE alone.
            9 => ZONE_DMA,
            10 => ZONE_MOVABLE,
            12 => ZONE_DMA32,
            _ => panic!("gfp_zone: invalid zone-bit combination (GFP_ZONE_BAD)"),
        }
    }

    /// The `ac` construction (the `__alloc_pages` →
    /// `get_page_from_freelist` context: `gfp_migratetype` +
    /// `gfp_zone` + the watermark leg, alloc_flags from
    /// `gfp_to_alloc_flags` — the ALLOC_WMARK_MIN/ALLOS_NO_WATERMARKS
    /// legs never set at boot (D20), ALLOC_NOFRAGMENT follows
    /// `should_fail_alloc_page`/fragmentation settings: the PAYLOAD
    /// call sites pass their measured `alloc_flags`).
    pub fn prepare_alloc_context(&self, gfp: u32) -> AllocContext {
        AllocContext {
            migratetype: self.gfp_migratetype(gfp),
            highest_zoneidx: self.gfp_zone(gfp),
        }
    }

    /// `rmqueue` (page_alloc.c:3442-3469) — one zone's allocation
    /// entry: `pcp_allowed_order` → `rmqueue_pcplist` (the D19 pass-
    /// through) else/on-miss `rmqueue_buddy`. The `out:` ALLOC_KSWAPD
    /// ZONE_BOOSTED_WATERMARK leg is dead (watermarks 0 — recorded);
    /// `preferred_zone`/`gfp_flags` dropped (vmstat-only / unused).
    pub fn rmqueue(
        &mut self,
        zone: usize,
        order: u32,
        alloc_flags: u32,
        migratetype: u8,
    ) -> Result<Option<u64>, BuddyObjError> {
        let mut page = None;
        if self.pcp_allowed_order(order) {
            page = self.rmqueue_pcplist(zone, order, alloc_flags, migratetype)?;
        }
        if page.is_none() {
            page = self.rmqueue_buddy(zone, order, alloc_flags, migratetype)?;
        }
        Ok(page)
    }

    /// `get_page_from_freelist` (page_alloc.c:3825+) over the boot
    /// zonelist (the populated-zones DESCENDING array — the payload's
    /// `Mb9ZoneModel` zonelist convention). The frozen walk: each
    /// `zonelist` zone (skip `idx > ac.highest_zoneidx`), the
    /// watermark gate — boot-reduced to always-pass (watermarks 0 —
    /// recorded), `lowmem_reserve`/`node_reclaim`/`deferred` legs dead,
    /// `rmqueue(zone, order, alloc_flags, ac.migratetype)`; the first
    /// success gets `prep_new_page` (:3981, the `gfp_mask` leg below).
    ///
    /// Of `prep_new_page` (:1896-1903) the `check_new_pages`/guard/
    /// zeroing legs stay dead (the recorded boot reductions — the
    /// CONSUMERS' init intent is the caller's, e.g. the SLUB caller's
    /// own zeroing contract); the `__GFP_COMP` compound leg is LIVE
    /// (B4a: SLUB's `s->allocflags = __GFP_COMP`, slub.c:8149, feeds
    /// the `struct slab` order/membership records —
    /// docs/design/backing-owned-pages.md §7). The ALLOC_NO_WATERMARKS
    /// pfmemalloc leg stays dead (the boot walk never enters it —
    /// watermarks 0; recorded).
    pub fn get_page_from_freelist(
        &mut self,
        gfp: u32,
        zonelist: &[usize],
        order: u32,
        alloc_flags: u32,
        ac: &AllocContext,
    ) -> Result<Option<u64>, BuddyObjError> {
        for &zone in zonelist {
            if zone > ac.highest_zoneidx {
                continue;
            }
            // The watermark gate: `_watermark[WMARK_MIN] == 0` until
            // init_per_zone_wmark_min (consumer era) → always passes
            // (the count-model pin alloc.rs:1908-1912; the vmstat
            // NR_FREE_PAGES the check would read IS maintained here —
            // the Memory:/MemAvailable consumers).
            if let Some(page) = self.rmqueue(zone, order, alloc_flags, ac.migratetype)? {
                // `prep_new_page(page, order, gfp_mask, alloc_flags)`
                // (the :3981 call site): only the compound leg acts.
                if order > 0 && (gfp & GFP_COMP) != 0 {
                    self.prep_compound_page(page, order)?;
                }
                return Ok(Some(page));
            }
        }
        Ok(None)
    }

    /// `prep_compound_page` (page_alloc.c:721-724: `__SetPageHead` +
    /// `__prep_compound_page` :706-716) — the compound marks the
    /// `struct slab`/folio readers consume: `PG_head` on the head
    /// flags; the order word `folio->_flags_1 & 0xff` = the SECOND
    /// page's flags low byte (`folio_set_order`, internal.h:766-777;
    /// `NR_PAGES_IN_LARGE_FOLIO` derived leg dead); each tail's
    /// `compound_info` (@ the `next` slot — the `SLAB_MATCH
    /// (compound_info, slab_cache)` home, mm/slab.h:148) =
    /// `GENMASK(63, order + order_base_2(sizeof(struct page))) | 1`
    /// (`set_compound_head`, page-flags.h:257-281, the mask form the
    /// 64-byte-power-of-2 `struct page` selects; bit 0 = PageTail).
    /// The `prep_compound_head` mapcount/pincount/_mm_ids atomics
    /// (internal.h:809-822) are DEAD under the reference config
    /// reductions (PAGE_MAPCOUNT/MM_ID machinery unused in the boot
    /// slice — recorded; `TAIL_MAPPING` on tail `mapping` is written
    /// for shape and consumed by no live reader).
    fn prep_compound_page(&mut self, pfn: u64, order: u32) -> Result<(), BuddyObjError> {
        let nr = 1u64 << order;
        // order_base_2(PAGE_OBJ_SIZE = 64) = 6.
        let mask = (!0u64 << (order + 6)) | 1;
        {
            let head = self
                .memmap
                .page_mut(pfn)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn })?;
            head.flags |= PG_HEAD;
        }
        for i in 1..nr {
            let tail = self
                .memmap
                .page_mut(pfn + i)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn: pfn + i })?;
            if i == 1 {
                // `folio_set_order` (PG_head already set above).
                tail.flags = (tail.flags & !0xff) | u64::from(order);
                tail.mapping = TAIL_MAPPING;
            }
            tail.next = mask;
        }
        Ok(())
    }

    // ------------------------------------------------------------------
    // The oracle-corpus entries (buddy-alloc scenarios I + X records
    // — the harness `apply_initial_lists`/`apply_x_marks` transcrip-
    // tions; their ONLY consumers are the differential legs).
    // ------------------------------------------------------------------

    /// `apply_initial_lists` (tools/oracle/buddy-alloc/oracle_main.c:
    /// 2663-2716) — the corpus synthetic-seed: `set_buddy_order`
    /// (frozen :727-731) + `__add_to_free_list(..., tail=true)` (the
    /// TAIL insert — the given head-first order IS the list order, the
    /// dump convention) + `account_freepages(+(1 << order))` + the
    /// `nr_free`/`NR_FREE_PAGES_BLOCKS` legs of the frozen add.
    ///
    /// The `__add_to_free_list` `VM_WARN_ONCE(get_pageblock_migratetype
    /// != mt)` guard is STUBBED in the harness (the run.sh -Wno family
    /// and the VM_* no-ops) and the harness NEVER rewrites the pageblock
    /// map for I records (the memmap walk left it MOVABLE). The object
    /// model's LIVE check (the guard's faithful transcription) would
    /// fail loud on those incoherent states — so the seed applies the
    /// COHERENCE CONVENTION: the pageblock map of every block the
    /// record covers is written to the record's mt. Zero observable
    /// effect in the alloc corpus: the dump never reads the map (no U
    /// records there — the free corpus has its own coherent seeding);
    /// the map-reading legs (the free path's mt pick, the del/move/
    /// add guards, set_pageblock_migratetype writes) all see the same
    /// value the harness's STUBBED warnings would have accepted; the
    /// W-scenario seeds are all mt-MOVABLE = the walk value (recorded
    /// convention — the object model never has to relax a live guard).
    pub fn oracle_seed_buddy_block(
        &mut self,
        zone: usize,
        order: usize,
        mt: usize,
        pfn: u64,
    ) -> Result<(), BuddyObjError> {
        debug_assert!(mt < MIGRATE_TYPES);
        if order >= NR_PAGE_ORDERS {
            return Err(BuddyObjError::OrderRange {
                order: order as u32,
            });
        }
        let blk = 1u64 << order;
        if pfn & (blk - 1) != 0 {
            return Err(BuddyObjError::MisalignedFree {
                pfn,
                order: order as u32,
            });
        }
        if !self.zone_spans_pfn(zone, pfn) || !self.zone_spans_pfn(zone, pfn + blk - 1) {
            return Err(BuddyObjError::BadRange { pfn, zone });
        }
        {
            let page = self
                .memmap
                .page(pfn)
                .ok_or(BuddyObjError::PfnOutOfRange { pfn })?;
            if page.is_reserved() {
                return Err(BuddyObjError::SeedReserved { pfn });
            }
            if page.is_buddy() {
                return Err(BuddyObjError::SeedListed { pfn });
            }
        }
        // The coherence convention (above): every covered pageblock's
        // mt := the record's mt (the raw write — the seeding is not
        // the set_pageblock_migratetype subsystem entry).
        let mut b = pfn & !(PAGEBLOCK_NR_PAGES - 1);
        while b < pfn + blk {
            self.set_pageblock_mt(b, mt as u8)?;
            b += PAGEBLOCK_NR_PAGES;
        }
        self.memmap
            .page_mut(pfn)
            .ok_or(BuddyObjError::PfnOutOfRange { pfn })?
            .set_buddy_order(order as u64)?;
        self.list_add_tail(Slot::Page(pfn), Slot::Head(zone, order, mt as u8))?;
        self.zones[zone].free_area[order].nr_free += 1;
        if order as u32 >= PAGEBLOCK_ORDER {
            // is_migrate_isolate unset (the frozen add's guard).
            self.zones[zone].nr_free_pages_blocks += blk as i64;
        }
        self.account_freepages(zone, blk as i64, mt as u8);
        Ok(())
    }

    /// The X record / `folio_add_lru`→SetPageLRU leg (harness
    /// `apply_x_marks` — oracle_main.c:2717-2760): set the REAL
    /// `PG_lru` flag. The harness's visible-state checks are LIVE
    /// here (the object model sees the real flags): Reserved
    /// (hole/tail), PageBuddy (the LRU-page-not-free invariant), the
    /// duplicate mark (`VM_BUG_ON_FOLIO(folio_test_lru)` analogue —
    /// the count model's counter-only table could not detect it,
    /// M-B.11d-b recorded).
    pub fn mark_page_lru(&mut self, pfn: u64) -> Result<(), BuddyObjError> {
        let page = self
            .memmap
            .page_mut(pfn)
            .ok_or(BuddyObjError::PfnOutOfRange { pfn })?;
        if page.is_reserved() {
            return Err(BuddyObjError::MarkOnReserved { pfn });
        }
        if page.is_buddy() {
            return Err(BuddyObjError::MarkOnBuddy { pfn });
        }
        if page.flags & PG_LRU != 0 {
            return Err(BuddyObjError::MarkLruDup { pfn });
        }
        page.flags |= PG_LRU;
        Ok(())
    }
}
