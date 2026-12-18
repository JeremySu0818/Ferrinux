// SPDX-License-Identifier: GPL-2.0-only
//! F.3a: the memmap arena — the `mem_map` object storage
//! (include/linux/mm.h pfn_to_page; the SPARSEMEM_VMEMMAP flat
//! translation).
//!
//! Upstream x86-64 SPARSEMEM_VMEMMAP translates pfn → struct page
//! through the vmemmap virtual address space: the section memmap
//! arrays are physically scattered but the ADDRESS SPAN
//! `vmemmap + pfn * sizeof(struct page)` is flat (the per-section page
//! tables map it). The identity-mapped boot slice realizes the same
//! FLAT ADDRESS ARITHMETIC directly: an arena is one contiguous
//! `PageObj` array over `[base_pfn, base_pfn + len)` living at identity
//! addresses `base_addr + pfn_offset * 64`, so the C `page`-pointer
//! values stored in list links translate bijectively:
//! `addr = base_addr + (pfn - base_pfn) * 64`.
//!
//! The section memmap ALLOCATION machinery (sparse_init's memblock
//! allocations per section + the mem_section table) is the tracked
//! follow-up (docs/inventory/08 F.3c) — it changes WHERE the arrays
//! physically come from, not the flat pfn → address translation the
//! buddy core consumes.

use crate::obj::{PageObj, PAGE_OBJ_SIZE};

/// The flat memmap arena (see the module documentation).
pub struct PageArena<'a> {
    /// The first pfn of the arena (0 for the boot slice —
    /// `mem_map` starts at pfn 0).
    pub base_pfn: u64,
    /// The identity address of `pages[0]` — the C `pfn_to_page(
    /// base_pfn)` value. CALLER-PINNED STABILITY: the arena object may
    /// move, the backing ARRAY may not (the link words hold addresses)
    /// — the payload uses memblock-backed memory, the host tests use
    /// boxed/leaked arrays.
    pub base_addr: u64,
    pub pages: &'a mut [PageObj],
}

impl PageArena<'_> {
    /// The arena's pfn window [base_pfn, base_pfn + pages.len()).
    #[inline]
    pub fn covers(&self, pfn: u64) -> bool {
        pfn >= self.base_pfn && pfn - self.base_pfn < self.pages.len() as u64
    }

    #[inline]
    fn idx(&self, pfn: u64) -> Option<usize> {
        if self.covers(pfn) {
            Some((pfn - self.base_pfn) as usize)
        } else {
            None
        }
    }

    /// `pfn_to_page` (the flat translation).
    #[inline]
    pub fn addr_of(&self, pfn: u64) -> u64 {
        self.base_addr + (pfn - self.base_pfn) * PAGE_OBJ_SIZE as u64
    }

    /// The C list link VALUE for a page's `buddy_list` — the
    /// `&page->buddy_list` field address (`page + 8` under the DWARF
    /// layout pin), NOT the page base.
    #[inline]
    pub fn list_key_of(&self, pfn: u64) -> u64 {
        self.addr_of(pfn) + 8
    }

    /// The inverse of [`Self::list_key_of`] (None for addresses that
    /// are not a buddy_list field address in the arena — the list
    /// heads live in the zone objects).
    #[inline]
    pub fn pfn_of_list_key(&self, key: u64) -> Option<u64> {
        self.pfn_of_addr(key.checked_sub(8)?)
    }

    /// The inverse of [`Self::addr_of`]: None for addresses outside
    /// the arena (the list heads live in the zone objects — the caller
    /// identifies heads by their own head address before resolving).
    #[inline]
    pub fn pfn_of_addr(&self, addr: u64) -> Option<u64> {
        let off = addr.checked_sub(self.base_addr)?;
        if off % PAGE_OBJ_SIZE as u64 != 0 {
            return None;
        }
        let idx = off / PAGE_OBJ_SIZE as u64;
        if idx < self.pages.len() as u64 {
            Some(self.base_pfn + idx)
        } else {
            None
        }
    }

    #[inline]
    pub fn page(&self, pfn: u64) -> Option<&PageObj> {
        self.idx(pfn).map(|i| &self.pages[i])
    }

    #[inline]
    pub fn page_mut(&mut self, pfn: u64) -> Option<&mut PageObj> {
        let i = self.idx(pfn)?;
        Some(&mut self.pages[i])
    }
}
