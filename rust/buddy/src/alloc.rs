//! M-B.11c allocation core — baseline-semantics mirror (design §3.10
//! D21/D22 + the M-B.11c-a refinement).
//!
//! Frozen citations (line-verified against the frozen tree v7.3.9
//! `d88db0afbbce`, 2026-12-17):
//!
//! - [`BuddyAllocModel::rmqueue_smallest`] mirrors `__rmqueue_smallest`
//!   (page_alloc.c:1921-1944): the smallest-fit scan (order →
//!   NR_PAGE_ORDERS; `get_page_from_free_area` = the list HEAD,
//!   :886-891 list_first_entry_or_null) + `page_del_and_expand`
//!   (:1762-1771).
//! - [`BuddyAllocModel::expand`] mirrors `expand` (page_alloc.c:1734-
//!   1760): the high→low split — the upper half goes to the HEAD of
//!   `free_list[high]` (`__add_to_free_list` tail=FALSE → list_add
//!   :1754 — NOT the free path's tail); `set_buddy_order`; the loop
//!   adds the low→high-1 halves; the returned page is the LOW half.
//!
//! # The D21 representation (the layering resolution)
//!
//! The allocation core is KERNEL LOGIC → it lives in the library,
//! no_std + forbid(unsafe_code), with a FIXED-CAPACITY block-list store
//! (the [`crate::free::BuddyFreeModel`] fixed-array precedent — NOT
//! Vec). The per-(zone, order, mt) lists are fixed arrays
//! ([`ALLOC_LIST_CAP`] entries, LIST ORDER index 0 = HEAD); overflow
//! fails loud (the RANGE_INDEX_CAP precedent). The HOST bridge
//! (tests/) allocates the model (Box — host heap), populates the lists
//! from the free-path ListLog output, runs the alloc sequence. M-B.11d
//! adapts the representation for the payload (the interval/free-block
//! model — the fixed arrays are corpus-sized, not slice-RAM-sized; the
//! algorithm carries over, only the store adapts).
//!
//! # Piece (1) scope (the M-B.11c-b decomposition)
//!
//! This module currently covers decomposition piece (1): the
//! block-list store + `get_page_from_free_area` (head) + `expand` +
//! `page_del_and_expand` + `__rmqueue_smallest`. The later pieces add:
//! (2) the fallbacks table + should_try_claim_block +
//! find_suitable_fallback + __rmqueue_steal; (3) FULL claim; (4)
//! PARTIAL claim (the prep_move page-state count); (5) the boot-time
//! reductions (get_page_from_freelist/rmqueue/rmqueue_buddy/__rmqueue
//! dispatch + the ac construction). NO stubs — each piece lands
//! complete + unit-pinned before the next.

use crate::free::{MAX_NR_ZONES, MIGRATE_TYPES, NR_PAGE_ORDERS};

// ---------------------------------------------------------------------------
// Constants.
// ---------------------------------------------------------------------------

/// The per-(zone, order, mt) list capacity (corpus-sized — the boot
/// free path's o10 blocks dominate (few per scenario) + the hand-built
/// synthetic states are bounded; overflow FAILS LOUD — the
/// RANGE_INDEX_CAP precedent). Generous for the M-B.11c corpus; M-B.11d
/// adapts the store for the payload.
pub const ALLOC_LIST_CAP: usize = 64;

// ---------------------------------------------------------------------------
// Errors (fail-loud — D16/D21).
// ---------------------------------------------------------------------------

/// Fail-loud errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AllocError {
    /// A list overflowed ALLOC_LIST_CAP.
    ListOverflow,
    /// A removal targeted an empty list (internal — caller discipline).
    EmptyList,
}

// ---------------------------------------------------------------------------
// The model.
// ---------------------------------------------------------------------------

/// The allocation model: the per-(zone, order, mt) block lists (LIST
/// ORDER — index 0 = HEAD, the `get_page_from_free_area` end) + the
/// list lengths. The block pfns; the (zone, order, mt) are the index
/// (the migratetype is the LIST index, not a per-pfn map — the
/// pageblock mt map arrives with the claim pieces (3)/(4)).
pub struct BuddyAllocModel {
    /// lists[zone][order][mt] — the block pfns, LIST ORDER (head first).
    lists: [[[[u64; ALLOC_LIST_CAP]; MIGRATE_TYPES]; NR_PAGE_ORDERS]; MAX_NR_ZONES],
    /// lens[zone][order][mt] — the list length.
    lens: [[[usize; MIGRATE_TYPES]; NR_PAGE_ORDERS]; MAX_NR_ZONES],
}

impl BuddyAllocModel {
    /// Const zero-init (the static/Box pattern — the BuddyFreeModel
    /// precedent).
    pub const fn new() -> Self {
        BuddyAllocModel {
            lists: [[[[0u64; ALLOC_LIST_CAP]; MIGRATE_TYPES]; NR_PAGE_ORDERS]; MAX_NR_ZONES],
            lens: [[[0usize; MIGRATE_TYPES]; NR_PAGE_ORDERS]; MAX_NR_ZONES],
        }
    }

    /// The list length at (zone, order, mt).
    pub fn len(&self, zone: usize, order: usize, mt: usize) -> usize {
        self.lens[zone][order][mt]
    }

    /// The list at (zone, order, mt) — LIST ORDER (head first).
    pub fn list(&self, zone: usize, order: usize, mt: usize) -> &[u64] {
        &self.lists[zone][order][mt][..self.lens[zone][order][mt]]
    }

    /// Append `pfn` to the TAIL of list (zone, order, mt) — the
    /// population path mirroring the boot free insert (`__add_to_free_
    /// list` tail=TRUE, page_alloc.c:818-819: list order =
    /// chronological). The expand/claim paths use the HEAD (below).
    pub fn push_tail(
        &mut self,
        zone: usize,
        order: usize,
        mt: usize,
        pfn: u64,
    ) -> Result<(), AllocError> {
        let n = self.lens[zone][order][mt];
        if n >= ALLOC_LIST_CAP {
            return Err(AllocError::ListOverflow);
        }
        self.lists[zone][order][mt][n] = pfn;
        self.lens[zone][order][mt] = n + 1;
        Ok(())
    }

    /// `get_page_from_free_area` (page_alloc.c:886-891) — the list HEAD
    /// (list_first_entry_or_null); None if empty. The removal is the
    /// caller's (`page_del_and_expand` → __del_page_from_free_list).
    fn head(&self, zone: usize, order: usize, mt: usize) -> Option<u64> {
        if self.lens[zone][order][mt] == 0 {
            None
        } else {
            Some(self.lists[zone][order][mt][0])
        }
    }

    /// Remove the HEAD of list (zone, order, mt) — the
    /// `__del_page_from_free_list` (page_alloc.c:857-877 — list_del)
    /// side of the head block `page_del_and_expand` allocates. The
    /// array shift preserves the LIST ORDER of the remainder.
    fn del_head(&mut self, zone: usize, order: usize, mt: usize) -> Result<u64, AllocError> {
        let n = self.lens[zone][order][mt];
        if n == 0 {
            return Err(AllocError::EmptyList);
        }
        let pfn = self.lists[zone][order][mt][0];
        for i in 1..n {
            self.lists[zone][order][mt][i - 1] = self.lists[zone][order][mt][i];
        }
        self.lens[zone][order][mt] = n - 1;
        Ok(pfn)
    }

    /// Add `pfn` to the HEAD of list (zone, order, mt) — the
    /// `__add_to_free_list` tail=FALSE (page_alloc.c:819-821 → list_add
    /// :820) side of `expand` (the upper halves) + the claim's
    /// `__move_freepages_block`/`move_to_free_list`. The array shift
    /// preserves the LIST ORDER.
    fn add_head(
        &mut self,
        zone: usize,
        order: usize,
        mt: usize,
        pfn: u64,
    ) -> Result<(), AllocError> {
        let n = self.lens[zone][order][mt];
        if n >= ALLOC_LIST_CAP {
            return Err(AllocError::ListOverflow);
        }
        for i in (0..n).rev() {
            self.lists[zone][order][mt][i + 1] = self.lists[zone][order][mt][i];
        }
        self.lists[zone][order][mt][0] = pfn;
        self.lens[zone][order][mt] = n + 1;
        Ok(())
    }

    /// `expand` (page_alloc.c:1734-1760) — split the block at `page`
    /// (order `high`) down to `low`: the upper halves (orders
    /// high-1 .. low) go to the HEADS of their lists; the returned
    /// count is the pages added (nr_added). The allocated page is the
    /// LOW half (at `page`, order `low`). `set_buddy_order` is the
    /// oracle-side per-page effect (the mirror's lists carry the order
    /// implicitly — recorded).
    fn expand(
        &mut self,
        zone: usize,
        page: u64,
        low: usize,
        high: usize,
        mt: usize,
    ) -> Result<usize, AllocError> {
        let mut nr_added = 0usize;
        let mut size = 1usize << high;
        let mut h = high;
        while h > low {
            h -= 1;
            size >>= 1;
            // &page[size] = the page at pfn `page + size` (the upper
            // half), order `h`.
            self.add_head(zone, h, mt, page + size as u64)?;
            nr_added += size;
        }
        Ok(nr_added)
    }

    /// `page_del_and_expand` (page_alloc.c:1762-1771) — del the head
    /// block + expand it down to `low`; the account_freepages net
    /// (-(nr_pages - nr_added)) is vmstat (the oracle-internal
    /// NR_FREE_PAGES check — not modeled in the mirror, recorded).
    fn page_del_and_expand(
        &mut self,
        zone: usize,
        order: usize,
        current_order: usize,
        mt: usize,
    ) -> Result<u64, AllocError> {
        let page = self.del_head(zone, current_order, mt)?;
        // nr_pages = 1 << current_order; expand adds the upper halves.
        let _nr_added = self.expand(zone, page, order, current_order, mt)?;
        // account_freepages(zone, -(nr_pages - nr_added), mt) — vmstat.
        Ok(page)
    }

    /// `__rmqueue_smallest` (page_alloc.c:1921-1944) — the smallest-fit
    /// scan: from `order` up to NR_PAGE_ORDERS, the first non-empty
    /// list's HEAD block is allocated (page_del_and_expand splits it
    /// down to `order`, the upper halves to the list heads); None if
    /// no list >= order has a block.
    pub fn rmqueue_smallest(
        &mut self,
        zone: usize,
        order: u32,
        mt: u8,
    ) -> Result<Option<u64>, AllocError> {
        let order = order as usize;
        let mt = mt as usize;
        for current_order in order..NR_PAGE_ORDERS {
            if self.head(zone, current_order, mt).is_none() {
                continue;
            }
            let page = self.page_del_and_expand(zone, order, current_order, mt)?;
            return Ok(Some(page));
        }
        Ok(None)
    }
}
