// SPDX-License-Identifier: GPL-2.0-only
//! F.3a/F.3c: the memmap — the `pfn_to_page` object storage
//! (include/linux/mm.h + mm/sparse.c under SPARSEMEM_VMEMMAP).
//!
//! F.3b used ONE flat memblock arena; F.3c landed the real sparse
//! machinery ([`crate::sparse`]): every PRESENT section owns its own
//! PMD_SIZE memmap block (physically scattered in the identity
//! world). The translation follows the C `sparse_init_one_section`
//! ENCODING exactly: `section_mem_map` stores
//! `block_addr - (pnum << PFN_SECTION_SHIFT) * 64`, so
//! `pfn_to_page(pfn) = (section_mem_map & SECTION_MAP_MASK) + pfn *
//! 64` (the flat arithmetic within a section's block) and the inverse
//! resolves through the section table's block registry (C uses the
//! flat vmemmap span; the identity world searches the scattered
//! spans — the deviation recorded in `crate::sparse`).

use crate::obj::PageObj;
use crate::sparse::SectionTable;

/// The section-backed memmap (see the module documentation).
pub struct PageArena<'a> {
    /// The live SPARSEMEM table (the translation + usemap carrier).
    pub table: SectionTable<'a>,
}

impl<'a> PageArena<'a> {
    /// The arena over a populated section table (the payload wires
    /// this after `sparse_init`; the model consumers then only see
    /// pfns whose sections are present — the pfn_valid carriers).
    pub fn new(table: SectionTable<'a>) -> Self {
        PageArena { table }
    }

    /// Does a pfn have struct-page backing (present + populated
    /// section — the C `pfn_to_page` never checks; every consumer
    /// reaches backed pfns through the validity argument).
    #[inline]
    pub fn covers(&self, pfn: u64) -> bool {
        self.table.addr_of_pfn(pfn).is_some()
    }

    /// `pfn_to_page` (the encoded-map arithmetic). Unbacked pfns map
    /// to the 0 sentinel (list resolution then fail-louds as a
    /// corrupt entry; the page accessors return None).
    #[inline]
    pub fn addr_of(&self, pfn: u64) -> u64 {
        self.table.addr_of_pfn(pfn).unwrap_or(0)
    }

    /// The C list link VALUE for a page's `buddy_list` — the
    /// `&page->buddy_list` field address (`page + 8` under the DWARF
    /// layout pin), NOT the page base.
    #[inline]
    pub fn list_key_of(&self, pfn: u64) -> u64 {
        self.addr_of(pfn) + 8
    }

    /// The inverse of [`Self::list_key_of`] (None for addresses that
    /// are not a buddy_list field address in a section block — the
    /// list heads live in the zone objects).
    #[inline]
    pub fn pfn_of_list_key(&self, key: u64) -> Option<u64> {
        self.pfn_of_addr(key.checked_sub(8)?)
    }

    /// The `page_to_pfn` replacement (the block-registry search —
    /// the recorded deviation from C's flat-vmemmap arithmetic).
    #[inline]
    pub fn pfn_of_addr(&self, addr: u64) -> Option<u64> {
        self.table.pfn_of_addr(addr)
    }

    /// The `struct page` for a pfn (None = unbacked).
    #[inline]
    pub fn page(&self, pfn: u64) -> Option<&PageObj> {
        let a = self.table.addr_of_pfn(pfn)?;
        // SAFETY (reviewed, crate header): `addr_of_pfn` returns an
        // address ONLY for a section whose entry carries
        // SECTION_HAS_MEM_MAP — such a block address was handed out
        // by the sparse allocation callback (SECTION_MAP_SIZE bytes,
        // 2 MiB-aligned) and registered for the table's lifetime in
        // caller-PINNED memory (the payload: memblock-RESERVED; the
        // tests: leaked). For `pfn` inside the section the address
        // provably lands in `[block, block + 64 *
        // PAGES_PER_SECTION)` (the coding arithmetic), every slot is
        // 64-byte-strided from an aligned base (PageObj align 16),
        // and reads are exclusive-alias-free through the &mut
        // accessors below (single-threaded boot / test discipline).
        #[allow(unsafe_code)]
        Some(unsafe { &*(a as *const PageObj) })
    }

    #[inline]
    pub fn page_mut(&mut self, pfn: u64) -> Option<&mut PageObj> {
        let a = self.table.addr_of_pfn(pfn)?;
        // SAFETY: as `page`, plus the `&mut self` grant: the table
        // is the sole route to the block and this call holds it
        // mutably (no two live `&mut` to one slot).
        #[allow(unsafe_code)]
        Some(unsafe { &mut *(a as *mut PageObj) })
    }
}

/// The DIRECT-MAP page byte store (M-B.22, design
/// docs/design/backing-owned-pages.md). Upstream a page block's
/// bytes ARE memory: `allocate_slab` writes objects, freepointers
/// and ctor state at `slab_address(slab) + off` (slub.c:3495) and
/// `__free_slab` (:3522+) hands the SAME block back — there is no
/// side pool of page bytes. The model mirrors this with ONE window
/// over the managed page span keyed by address: byte access at
/// kernel address `addr` is `bytes[addr - base_pfn * 4096]` — the
/// direct-map translation. A slab's bytes exist exactly while the
/// buddy holds its block; releasing needs no window bookkeeping
/// (the next owner's producer re-initializes, mirroring upstream's
/// unspecified fresh-page contents; the SLUB model's insert-zeroing
/// is the slub-side determinism convention, not storage here).
///
/// The window covers the model's managed span (the identity-world
/// contract: physical address = virtual address). Addresses outside
/// the window translate to `None` — every consumer fail-louds
/// rather than aliasing.
pub struct PageData<'a> {
    /// The window's first pfn (the identity-world base).
    pub base_pfn: u64,
    /// The window bytes: `(span pfns) * 4096`, addressed by
    /// `addr - base_pfn * 4096`.
    bytes: &'a mut [u8],
}

impl core::fmt::Debug for PageData<'_> {
    /// Compact (the window is span-sized — printing bytes is never
    /// wanted).
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("PageData")
            .field("base_pfn", &self.base_pfn)
            .field("span_bytes", &self.bytes.len())
            .finish()
    }
}

impl<'a> PageData<'a> {
    /// The window over caller-supplied storage for the span
    /// starting at `base_pfn` (the caller sizes the slice to
    /// `(max_pfn - base_pfn) << 12`; the payload: the identity-
    /// mapped RAM span, the host tests: a leaked zeroed buffer —
    /// both caller-pinned for the model's lifetime).
    pub const fn new(base_pfn: u64, bytes: &'a mut [u8]) -> Self {
        PageData { base_pfn, bytes }
    }

    /// The window's first kernel address (`base_pfn << 12` — the
    /// identity-world `page_address`).
    #[inline]
    pub const fn window_base(&self) -> u64 {
        self.base_pfn << 12
    }

    /// The translated byte range for `[addr, addr + len)` (None =
    /// outside the window — the fail-loud carrier).
    #[inline]
    fn range(&self, addr: u64, len: usize) -> Option<core::ops::Range<usize>> {
        let off = addr.checked_sub(self.window_base())?;
        let end = off.checked_add(len as u64)?;
        if end > self.bytes.len() as u64 {
            return None;
        }
        Some(off as usize..end as usize)
    }

    /// Whether `[addr, addr + len)` lies inside the window.
    #[inline]
    pub fn covers(&self, addr: u64, len: usize) -> bool {
        self.range(addr, len).is_some()
    }

    /// The live bytes at `[addr, addr + len)` (None = outside the
    /// window).
    #[inline]
    pub fn bytes(&self, addr: u64, len: usize) -> Option<&[u8]> {
        let r = self.range(addr, len)?;
        Some(&self.bytes[r])
    }

    /// The mutable live bytes at `[addr, addr + len)`.
    #[inline]
    pub fn bytes_mut(&mut self, addr: u64, len: usize) -> Option<&mut [u8]> {
        let r = self.range(addr, len)?;
        Some(&mut self.bytes[r])
    }

    /// Copy `data` to the window at `addr` (None = outside the
    /// window; nothing is written then — the access is all-or-
    /// nothing, like a bounded copy).
    #[inline]
    pub fn write_bytes(&mut self, addr: u64, data: &[u8]) -> Option<()> {
        let len = data.len();
        let r = self.range(addr, len)?;
        self.bytes[r].copy_from_slice(data);
        Some(())
    }

    /// Read `buf.len()` window bytes at `addr` into `buf` (None =
    /// outside the window; `buf` untouched then).
    #[inline]
    pub fn read_bytes(&self, addr: u64, buf: &mut [u8]) -> Option<()> {
        let len = buf.len();
        let r = self.range(addr, len)?;
        buf.copy_from_slice(&self.bytes[r]);
        Some(())
    }

    /// Fill `len` window bytes at `addr` with `val` (None = outside
    /// the window; nothing written then).
    #[inline]
    pub fn fill_bytes(&mut self, addr: u64, len: usize, val: u8) -> Option<()> {
        let r = self.range(addr, len)?;
        self.bytes[r].fill(val);
        Some(())
    }
}
