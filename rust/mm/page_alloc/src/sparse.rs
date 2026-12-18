// SPDX-License-Identifier: GPL-2.0-only
//! F.3c: the SPARSEMEM EXTREME section table + the `sparse_init` walks
//! (mm/sparse.c + mm/sparse.h + mm/sparse-vmemmap.c +
//! arch/x86/mm/init_64.c — frozen tree v7.3.9 `d88db0afbbce`).
//!
//! The F.3b boot slice backed the memmap with ONE flat memblock arena;
//! this module lands the real machinery that sits above it upstream:
//!
//! - The two-level `mem_section` table (SPARSEMEM_EXTREME): the root
//!   table `mem_section = memblock_alloc_or_panic(NR_SECTION_ROOTS * 8,
//!   1 << INTERNODE_CACHE_SHIFT)` in `memblocks_present`
//!   (sparse.c:199-209) + one `sparse_index_init`/`sparse_index_alloc`
//!   chunk per used root (`memblock_alloc_node(SECTIONS_PER_ROOT *
//!   sizeof(struct mem_section), SMP_CACHE_BYTES)`, sparse.c:63-108 —
//!   the chunk lands ZEROED via the memblock zeroing contract,
//!   memblock.c:1864).
//! - `memory_present` (sparse.c:175-196): per section
//!   `section_mem_map = sparse_encode_early_nid(nid) |
//!   SECTION_IS_ONLINE` then `__section_mark_present`
//!   (`|= SECTION_MARKED_PRESENT`, sparse.h:42-49 — the `if
//!   (!ms->section_mem_map)` first-writer guard) +
//!   `__highest_present_section_nr` tracking.
//! - `sparse_init` → `sparse_init_nid` (sparse.c:282-318): ONE
//!   `sparse_usage_init` usemap buffer
//!   (`mem_section_usage_size() * map_count` = 56 × n, memblock-
//!   allocated, bump-handed per section — sparse.c:258-276), then per
//!   present section `__populate_section_memmap` — under
//!   SPARSEMEM_VMEMMAP (sparse-vmemmap.c:548-571) x86-64's
//!   `vmemmap_populate` (init_64.c:1525-1544, boot_cpu_has(X86_
//!   FEATURE_PSE) → the hugepages path) allocates ONE PMD_SIZE block
//!   per section via `vmemmap_alloc_block_buf` → `vmemmap_alloc_block`
//!   → `__earlyonly_bootmem_alloc` → `memmap_alloc(size, size,
//!   __pa(MAX_DMA_ADDRESS), nid, false)` (sparse-vmemmap.c:52-95 +
//!   mm_init.c:1561-1582 — the RAW variant: no memblock memset; the
//!   payload zeroes defensively, recorded) and
//!   `memmap_boot_pages_add(DIV_ROUND_UP(PAGES_PER_SECTION * 64,
//!   PAGE_SIZE))` = +512; then `sparse_init_early_section` →
//!   `sparse_init_one_section` (sparse.h:24-41): `coded_mem_map =
//!   mem_map - section_nr_to_pfn(pnum)` (pointer arithmetic — the
//!   64-byte scale is `sizeof(struct page)`), the flags fold (keep
//!   bits below SECTION_NID_SHIFT, `| coded | flags |
//!   SECTION_HAS_MEM_MAP`) and the `usage` store. x86 NEVER sets
//!   SECTION_IS_VMEMMAP_PREINIT (the PREINIT hook is
//!   `hugetlb_vmemmap_init_early` only — sparse-vmemmap.c:582-584)
//!   so `preinited_vmemmap_section` is false for every section
//!   (recorded; no skip leg fires).
//! - `sparse_init_subsection_map` (sparse-vmemmap.c:603-631): the
//!   per-region `subsection_map` bit setting over `usage`.
//!
//! # Identity-address translation (the recorded deviation)
//!
//! Upstream VMEMMAP keeps the memmap blocks PHYSICALLY scattered but
//! maps them into a FLAT virtual `vmemmap` span, so `pfn_to_page`/
//! `page_to_pfn` are pure arithmetic over that span. The boot slice
//! has no vmemmap page tables — the identity map is all it has — so
//! `pfn_to_page(pfn) = (section_mem_map & SECTION_MAP_MASK) + pfn *
//! 64` keeps the C ENCODING exactly (sparse_init_one_section), while
//! the C page-table `page_to_pfn` arithmetic is replaced by a binary
//! search over the registered per-section block spans
//! ([`SectionTable::pfn_of_addr`], capacity-bounded, fail-loud) — the
//! scattered blocks ARE the identity world's ground truth. The block
//! allocations are additionally clamped to the payload's identity-
//! mapped 4 GiB window (the M-B.6 stub page tables, the mb18f3_percpu
//! / F.3b arena precedent — recorded).
//!
//! # Allocation interface
//!
//! The walks take a `(size, align, min_addr) -> address` callback —
//! the payload wires it to the LIVE memblock lists (zero-filled); the
//! host tests back it with leaked heap. The callback is the exact
//! `memblock_alloc_try_nid_raw`/`memblock_alloc_node` request shape
//! (size, alignment, minimum address).

use crate::free::{PAGEBLOCK_NR_PAGES, PAGEBLOCK_ORDER};
use crate::obj::PAGE_OBJ_SIZE;
use memblock::RegionList;

// ---------------------------------------------------------------------------
// Frozen constants (the reference .config: SPARSEMEM_EXTREME=y,
// SPARSEMEM_VMEMMAP=y, SPARSEMEM_VMEMMAP_PREINIT=y, ZONE_DEVICE unset,
// MEMORY_ISOLATION unset, MEMORY_HOTPLUG unset, NUMA=y; the layout pins
// are pahole on the btf-20261218T135138Z vmlinux).
// ---------------------------------------------------------------------------

/// sparsemem.h:28 SECTION_SIZE_BITS 27 + PAGE_SHIFT 12 →
/// PFN_SECTION_SHIFT 15; mmzone.h:1962 PAGES_PER_SECTION = 1 << 15
/// (re-exported by `objfree`, the payload memmap sizing).
pub const PAGES_PER_SECTION: u64 = 1 << 15;
/// sparsemem.h:27 PFN_SECTION_SHIFT.
pub const PFN_SECTION_SHIFT: u64 = 15;
/// asm/sparsemem.h:29 MAX_PHYSMEM_BITS = pgtable_l5_enabled() ? 52 : 46
/// — the mb9 D10 hardware pin (qemu64 TCG exposes no LA57; the golden
/// max_arch_pfn = 0x400000000 confirms ×4 configs). The table shapes
/// below derive from the 4-level value.
pub const MAX_PHYSMEM_BITS: u64 = 46;
/// sparsemem.h SECTIONS_SHIFT = MAX_PHYSMEM_BITS - SECTION_SIZE_BITS.
pub const SECTIONS_SHIFT: u64 = MAX_PHYSMEM_BITS - 27;
/// mmzone.h:1960 NR_MEM_SECTIONS = 1 << SECTIONS_SHIFT.
pub const NR_MEM_SECTIONS: u64 = 1 << SECTIONS_SHIFT;
/// mmzone.h:2011-2030 struct mem_section (pahole: size 16 — the
/// PAGE_EXTENSION members are config-excluded).
pub const MEM_SECTION_SIZE: u64 = 16;
/// mmzone.h:2042 SECTIONS_PER_ROOT = PAGE_SIZE / sizeof(struct
/// mem_section) (SPARSEMEM_EXTREME).
pub const SECTIONS_PER_ROOT: u64 = 4096 / MEM_SECTION_SIZE;
/// mmzone.h:2047 SECTION_NR_TO_ROOT (SECTIONS_PER_ROOT is a power of 2).
pub const SECTION_NR_TO_ROOT_SHIFT: u32 = 8;
/// mmzone.h:2049 SECTION_ROOT_MASK.
pub const SECTION_ROOT_MASK: u64 = SECTIONS_PER_ROOT - 1;
/// mmzone.h:2048 NR_SECTION_ROOTS = DIV_ROUND_UP(NR_MEM_SECTIONS,
/// SECTIONS_PER_ROOT) = 2048 — the root table is 16 KiB at align 64
/// (INTERNODE_CACHE_SHIFT = L1_CACHE_SHIFT = 6, cache.h:90-91).
pub const NR_SECTION_ROOTS: usize =
    (NR_MEM_SECTIONS.div_ceil(SECTIONS_PER_ROOT)) as usize;

/// mmzone.h:2090-2116 the SECTION_* bits (the enum order with ZONE_
/// DEVICE excluded, VMEMMAP_PREINIT present).
pub const SECTION_MARKED_PRESENT: u64 = 1 << 0;
pub const SECTION_HAS_MEM_MAP: u64 = 1 << 1;
pub const SECTION_IS_ONLINE: u64 = 1 << 2;
pub const SECTION_IS_EARLY: u64 = 1 << 3;
pub const SECTION_IS_VMEMMAP_PREINIT: u64 = 1 << 4;
/// mmzone.h:2117 SECTION_MAP_LAST_BIT.
pub const SECTION_MAP_LAST_BIT: u64 = 5;
/// mmzone.h:2118 SECTION_MAP_MASK = ~(BIT(SECTION_MAP_LAST_BIT) - 1).
pub const SECTION_MAP_MASK: u64 = !((1u64 << SECTION_MAP_LAST_BIT) - 1);
/// mmzone.h:2119 SECTION_NID_SHIFT = SECTION_MAP_LAST_BIT (the early-
/// boot nid field of sparse_encode_early_nid, sparse.c:165-168).
pub const SECTION_NID_SHIFT: u64 = SECTION_MAP_LAST_BIT;

/// PMD_SIZE (the VMEMMAP `section_map_size`, mm_init.c:225-230:
/// ALIGN(sizeof(struct page) * PAGES_PER_SECTION, PMD_SIZE) = 2 MiB —
/// the x86 `vmemmap_populate_hugepages` block size, init_64.c).
pub const SECTION_MAP_SIZE: u64 = 1 << 21;
/// PAGE_SIZE (the memmap_boot_pages granularity).
pub const SPARSE_PAGE_SIZE: u64 = 4096;
/// asm/dma.h MAX_DMA_ADDRESS → `__pa(MAX_DMA_ADDRESS)` = 16 MiB — the
/// memmap_alloc minimum (`__earlyonly_bootmem_alloc(...,
/// __pa(MAX_DMA_ADDRESS))`, sparse-vmmemmap.c:79-81).
pub const MAX_DMA_ADDRESS: u64 = 16 << 20;
/// SMP_CACHE_BYTES (the chunk + usemap alignment, memblock_alloc_node
/// call sites).
pub const SMP_CACHE_BYTES: u64 = 64;

/// mmzone.h:1984-1994: SUBSECTION_SHIFT 21 → PAGES_PER_SUBSECTION =
/// 1 << 9 (= PAGEBLOCK_NR_PAGES — the same 512, different derivation,
/// kept separate deliberately).
pub const PAGES_PER_SUBSECTION: u64 = 1 << (21 - 12);
/// mmzone.h:1994 SUBSECTIONS_PER_SECTION = 1 << (27 - 21) = 64.
pub const SUBSECTIONS_PER_SECTION: u64 = 64;

/// include/linux/pageblock-flags.h:25-37 NR_PAGEBLOCK_BITS =
/// roundup_pow_of_two(PB_migrate_0..PB_migrate_2) (MEMORY_ISOLATION
/// unset → the isolate bit is config-excluded) = 4; the
/// PAGEBLOCK_MIGRATETYPE_MASK is the low 3.
pub const NR_PAGEBLOCK_BITS: u64 = 4;
pub const PAGEBLOCK_MIGRATETYPE_MASK: u64 = 0b111;
/// mmzone.h:1965 SECTION_BLOCKFLAGS_BITS = (1 << (15 - 9)) * 4 = 256
/// → BITS_TO_LONGS = 4 words of `usage->pageblock_flags`.
pub const SECTION_BLOCKFLAGS_LONGS: usize =
    ((PAGES_PER_SECTION / PAGEBLOCK_NR_PAGES) * NR_PAGEBLOCK_BITS / 64)
        as usize;

/// mem_section_usage_size (sparse.h:51-54 = struct_size_t(usage,
/// pageblock_flags, 4)): rcu (callback_head, 16) + subsection_map[1]
/// (SUBSECTIONS_PER_SECTION = 64 bits) + pageblock_flags[4] — pahole
/// btf-20261218T135138Z: mem_section_usage size 24 (+ 32 flexible).
pub const MEM_SECTION_USAGE_SIZE: u64 =
    24 + SECTION_BLOCKFLAGS_LONGS as u64 * 8;

/// `memmap_boot_pages_add(DIV_ROUND_UP(PAGES_PER_SECTION *
/// sizeof(struct page), PAGE_SIZE))` (sparse.c:309-310) — 512 pages
/// (2 MiB) per section.
pub const MEMMAP_PAGES_PER_SECTION: u64 =
    SECTION_MAP_SIZE / SPARSE_PAGE_SIZE;

/// sizeof(struct page) as u64 (the pointer-arithmetic scale in the
/// `section_mem_map` coding — obj::PAGE_OBJ_SIZE is the usize form).
const PAGE_OBJ: u64 = PAGE_OBJ_SIZE as u64;

// ---------------------------------------------------------------------------
// The pinned structures.
// ---------------------------------------------------------------------------

/// include/linux/mmzone.h:2011 struct mem_section (pahole pin:
/// `section_mem_map` @ 0, `usage` @ 8, size 16 — the power-of-2 size
/// BUILD_BUG_ON at sparse.c:327 holds).
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MemSection {
    /// The Coded mem_map pointer + the SECTION_* flags (see
    /// [`SectionTable::addr_of_pfn`]).
    pub section_mem_map: u64,
    /// `struct mem_section_usage *` as the identity address (0 = none).
    pub usage: u64,
}

/// mmzone.h:2000-2007 struct mem_section_usage (pahole pin: `rcu`
/// callback_head @ 0 (16 B), `subsection_map[1]` @ 16, flexible
/// `pageblock_flags[]` @ 24). The rcu_head is runtime hotplug state —
/// MEMORY_HOTPLUG unset → never touched, kept for the layout pin.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct MemSectionUsage {
    /// struct callback_head rcu (zero — never read in this slice).
    pub _rcu: [u64; 2],
    /// DECLARE_BITMAP(subsection_map, SUBSECTIONS_PER_SECTION).
    pub subsection_map: [u64; 1],
    /// The pageblock migratetype bitmap — 4 bits per pageblock
    /// (get/set_pfnblock_flags_mask, page_alloc.c:391-470).
    pub pageblock_flags: [u64; SECTION_BLOCKFLAGS_LONGS],
}

const _: () = {
    assert!(core::mem::size_of::<MemSection>() == 16);
    assert!(core::mem::offset_of!(MemSection, usage) == 8);
    assert!(core::mem::size_of::<MemSectionUsage>() as u64
        == MEM_SECTION_USAGE_SIZE);
    assert!(core::mem::offset_of!(MemSectionUsage, subsection_map) == 16);
    assert!(core::mem::offset_of!(MemSectionUsage, pageblock_flags) == 24);
    assert!(MEM_SECTION_USAGE_SIZE == 56);
    assert!(SECTION_BLOCKFLAGS_LONGS == 4);
    assert!(SECTIONS_PER_ROOT == 256);
    assert!(NR_SECTION_ROOTS == 2048);
    assert!(NR_MEM_SECTIONS == 524288);
};

/// One registered section memmap block (the reverse-translation index
/// replacing C's flat-vmemmap `page_to_pfn` arithmetic — the recorded
/// deviation; sorted ascending by `block_addr`).
#[derive(Clone, Copy, Debug)]
pub struct MemmapSpan {
    /// The block's identity address (= the section's
    /// `pfn_to_page(section_base_pfn)`).
    pub block_addr: u64,
    /// The section's first pnum (`pnum << PFN_SECTION_SHIFT`).
    pub base_pfn: u64,
}

impl MemmapSpan {
    /// The zero span (the payload registry static initializer).
    pub const ZERO: MemmapSpan =
        MemmapSpan { block_addr: 0, base_pfn: 0 };
}

/// The fail-loud errors (the C panic sites: sparse_index_alloc
/// "Failed to allocate %lu bytes nid=%d" sparse.c:74-77, sparse_init_
/// nid "Failed to allocate usemap for node %d" sparse.c:287, the
/// per-section "Failed to allocate memmap for section %lu"
/// sparse.c:307).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SparseError {
    /// The root-chunk allocation failed for a section (C: panic).
    IndexAllocFail { pnum: u64 },
    /// The node usemap buffer allocation failed (C: panic).
    UsageAllocFail { count: u64 },
    /// A section memmap block allocation failed (C: panic).
    MemmapAllocFail { pnum: u64 },
    /// `VM_WARN_ON_ONCE(coded_mem_map & ~SECTION_MAP_MASK)` (sparse.h:
    /// 34) — a block whose coding would collide with the flag bits.
    CodedMapOverflow { pnum: u64, coded: u64 },
    /// The reverse-translation registry is full (the boot-slice
    /// capacity bound — fail-loud, never silent).
    SpanRegistryFull { cap: usize },
    /// A section entry was missing where the walk contract guarantees
    /// it (the `sparse_index_init`-before-write invariant).
    MissingSection { pnum: u64 },
    /// sparse_init with NO present section (C reaches
    /// `first_present_section_nr` on an empty machine — out of the
    /// boot slice: every payload geometry has RAM).
    NoPresentSections,
    /// A usemap access for a section that never got `sparse_usage_
    /// init` (the pageblock accessors' validity argument violated).
    NoUsage { pnum: u64 },
}

/// The sparse_init outcome (the C `memmap_boot_pages_add` fold —
/// memstats.nr_memmap_pages, consumed by the F.3d Memory: line).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SparseStats {
    /// The present sections that got a memmap (sparse_init_nid's
    /// map_count leg).
    pub map_count: u64,
    /// Σ memmap_boot_pages_add (512 per populated section).
    pub memmap_boot_pages: u64,
}

/// The allocation request: (size, align, min_addr) → identity address
/// (0 = failure), zero-filled by the provider (the memblock zeroing
/// contract; the RAW memmap variant's payload-side defensive zero —
/// recorded).
pub type MemblockAlloc<'a> =
    &'a mut dyn FnMut(u64 /* size */, u64 /* align */, u64 /* min */) -> u64;

// ---------------------------------------------------------------------------
// The section table.
// ---------------------------------------------------------------------------

/// The SPARSEMEM EXTREME two-level table + the reverse-translation
/// registry (the module documentation).
pub struct SectionTable<'a> {
    /// C's `struct mem_section **mem_section` root array
    /// (NR_SECTION_ROOTS entries; each entry is the identity address
    /// of a SECTIONS_PER_ROOT-entry `MemSection` chunk, 0 = un-
    /// allocated). The payload backs it with a memblock allocation
    /// (sparse.c:203-209); the host tests with leaked heap.
    pub roots: &'a mut [u64],
    /// The per-section memmap block registry ([`MemmapSpan`], sorted
    /// ascending by block_addr — the `pfn_of_addr` index).
    pub memmaps: &'a mut [MemmapSpan],
    pub memmap_count: usize,
    /// sparse.c:169 `__highest_present_section_nr` (C inits 0; a
    /// stale-0 highest over UNMARKED sections still terminates the
    /// `next_present` scan as "none" — the C loop shape).
    pub highest_present_section_nr: u64,
}

impl<'a> SectionTable<'a> {
    /// The table over caller-provided stable backings (`roots.len()`
    /// must be NR_SECTION_ROOTS — the 46-bit address space).
    pub fn new(roots: &'a mut [u64], memmaps: &'a mut [MemmapSpan]) -> Self {
        debug_assert!(roots.len() == NR_SECTION_ROOTS);
        SectionTable {
            roots,
            memmaps,
            memmap_count: 0,
            highest_present_section_nr: 0,
        }
    }

    /// The identity address of the section entry (None = the root
    /// chunk is unallocated).
    fn entry_addr(&self, pnum: u64) -> Option<u64> {
        if pnum >= NR_MEM_SECTIONS {
            return None;
        }
        let root = (pnum >> SECTION_NR_TO_ROOT_SHIFT) as usize;
        let chunk = self.roots.get(root).copied().unwrap_or(0);
        if chunk == 0 {
            return None;
        }
        Some(chunk + (pnum & SECTION_ROOT_MASK) * MEM_SECTION_SIZE)
    }

    /// Read `section_mem_map` of a section entry (0 for missing
    /// entries and out-of-range pnums — the C reads an allocated slot;
    /// every accessor here is None-safe).
    fn map_of(&self, pnum: u64) -> Option<u64> {
        let a = self.entry_addr(pnum)?;
        // SAFETY (reviewed, crate header): `entry_addr` returns only
        // chunk addresses handed out by the alloc callback in
        // `sparse_index_init` — each names SECTIONS_PER_ROOT live
        // `MemSection` entries in caller-PINNED stable memory (the
        // payload: memblock-RESERVED; the tests: leaked) for the
        // table's lifetime. The entry offset is a multiple of 16
        // (MemSection's alignment).
        #[allow(unsafe_code)]
        let map = unsafe { (a as *const u64).read() };
        Some(map)
    }

    fn store_map(&mut self, pnum: u64, v: u64) -> Result<(), SparseError> {
        let a = self
            .entry_addr(pnum)
            .ok_or(SparseError::MissingSection { pnum })?;
        // SAFETY: as `map_of` (the same pinned live region, exclusive
        // single-threaded access — the boot slice contract).
        #[allow(unsafe_code)]
        unsafe {
            (a as *mut u64).write(v)
        };
        Ok(())
    }

    fn store_usage(&mut self, pnum: u64, usage: u64) -> Result<(), SparseError> {
        let a = self
            .entry_addr(pnum)
            .ok_or(SparseError::MissingSection { pnum })?;
        // SAFETY: as `map_of`; + 8 is the pahole-pinned `usage`
        // member offset.
        #[allow(unsafe_code)]
        unsafe {
            ((a + 8) as *mut u64).write(usage)
        };
        Ok(())
    }

    /// `section_present` (mmzone.h:2131-2134: MARKED_PRESENT).
    pub fn section_present(&self, pnum: u64) -> bool {
        self.map_of(pnum).is_some_and(|m| m & SECTION_MARKED_PRESENT != 0)
    }

    /// `section_present` over a pfn (x86 pfn_valid's section leg).
    pub fn section_present_pfn(&self, pfn: u64) -> bool {
        self.section_present(pfn >> PFN_SECTION_SHIFT)
    }

    /// The SECTION_* flags of a section (0 for unallocated entries).
    pub fn section_flags(&self, pnum: u64) -> u64 {
        self.map_of(pnum).unwrap_or(0) & !SECTION_MAP_MASK
    }

    /// `sparse_early_nid` (sparse.c:170-173): the early-boot nid
    /// field (valid between memory_present and sparse_init_one_
    /// section, which clears it).
    pub fn early_nid(&self, pnum: u64) -> u64 {
        self.map_of(pnum).unwrap_or(0) >> SECTION_NID_SHIFT
    }

    /// `next_present_section_nr` over the table up to
    /// `__highest_present_section_nr` (None = none — the C loop's
    /// NR_MEM_SECTIONS terminator).
    pub fn next_present(&self, from: u64) -> Option<u64> {
        let highest = self.highest_present_section_nr;
        if from > highest {
            return None;
        }
        let mut pnum = from;
        while pnum <= highest {
            if self.section_present(pnum) {
                return Some(pnum);
            }
            // Skip the whole unallocated root chunk (EXTREME's cheap
            // loop — the C walks sections but a NULL root means
            // nothing present lives there).
            if self.roots[(pnum >> SECTION_NR_TO_ROOT_SHIFT) as usize] == 0 {
                pnum = ((pnum >> SECTION_NR_TO_ROOT_SHIFT) + 1)
                    << SECTION_NR_TO_ROOT_SHIFT;
            } else {
                pnum += 1;
            }
        }
        None
    }

    // ----------------------------------------------------------------------
    // The pfn ↔ identity-address translation (the encoded
    // section_mem_map — sparse_init_one_section, sparse.h:24-41).
    // ----------------------------------------------------------------------

    /// `pfn_to_page` under the boot-slice identity world: the coded
    /// mem_map field + `pfn * sizeof(struct page)` (None for pfns
    /// whose section is absent or unpopulated — the C never checks,
    /// the validity argument is the caller's; every model consumer
    /// routes through the pfn_valid carrier).
    pub fn addr_of_pfn(&self, pfn: u64) -> Option<u64> {
        let map = self.map_of(pfn >> PFN_SECTION_SHIFT)?;
        if map & SECTION_HAS_MEM_MAP == 0 {
            return None;
        }
        Some((map & SECTION_MAP_MASK)
            .wrapping_add(pfn.wrapping_mul(PAGE_OBJ)))
    }

    /// The registry entry containing an identity address (None = not
    /// a struct-page address in a registered block).
    fn span_of_addr(&self, addr: u64) -> Option<&MemmapSpan> {
        if !addr.is_multiple_of(PAGE_OBJ) {
            return None;
        }
        // Binary search: the LAST span with block_addr <= addr (the
        // registry is sorted ascending; the spans are disjoint
        // SECTION_MAP_SIZE windows).
        let (mut lo, mut hi) = (0usize, self.memmap_count);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.memmaps[mid].block_addr <= addr {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        let span = self.memmaps.get(lo.checked_sub(1)?)?;
        if addr - span.block_addr < SECTION_MAP_SIZE {
            Some(span)
        } else {
            None
        }
    }

    /// The `page_to_pfn` replacement over the scattered blocks (the
    /// recorded deviation: C's flat-vmemmap arithmetic).
    pub fn pfn_of_addr(&self, addr: u64) -> Option<u64> {
        let span = self.span_of_addr(addr)?;
        Some(span.base_pfn + (addr - span.block_addr) / PAGE_OBJ)
    }

    /// Register a populated section's block (sparse_init_nid's loop
    /// visits sections ascending; memblock top-down usually yields
    /// DESCENDING block addresses — the registry keeps its own sort).
    fn register_memmap(&mut self, block: u64, base_pfn: u64) -> Result<(), SparseError> {
        if self.memmap_count >= self.memmaps.len() {
            return Err(SparseError::SpanRegistryFull {
                cap: self.memmaps.len(),
            });
        }
        let mut i = self.memmap_count;
        while i > 0 && self.memmaps[i - 1].block_addr > block {
            self.memmaps[i] = self.memmaps[i - 1];
            i -= 1;
        }
        self.memmaps[i] = MemmapSpan {
            block_addr: block,
            base_pfn,
        };
        self.memmap_count += 1;
        Ok(())
    }

    // ----------------------------------------------------------------------
    // The usemap (pageblock flags + subsection_map) accessors —
    // page_alloc.c:335-470 over `section_to_usemap` (mmzone.h:2057).
    // ----------------------------------------------------------------------

    fn usage_addr(&self, pnum: u64) -> Option<u64> {
        let a = self.entry_addr(pnum)?;
        // SAFETY: as `map_of`; + 8 is the pinned `usage` offset.
        #[allow(unsafe_code)]
        let usage = unsafe { ((a + 8) as *const u64).read() };
        if usage == 0 {
            None
        } else {
            Some(usage)
        }
    }

    /// The `pageblock_flags` word holding a pfn's pageblock bits:
    /// `pfn_to_bitidx` = (pfn & (PAGES_PER_SECTION-1)) >>
    /// pageblock_order) * NR_PAGEBLOCK_BITS, then word = bitidx / 64.
    fn pageblock_word_of(&self, usage: u64, pfn: u64) -> (u64, u32) {
        let bit = ((pfn & (PAGES_PER_SECTION - 1)) >> PAGEBLOCK_ORDER)
            * NR_PAGEBLOCK_BITS;
        (
            usage + 24 + (bit / 64) * 8,
            (bit % 64) as u32,
        )
    }

    /// `get_pfnblock_migratetype` (page_alloc.c:436-453 — the
    /// migratetype mask; MEMORY_ISOLATION unset → no isolate leg).
    /// Sections without a usemap read 0 (the C world has none —
    /// every live access has one).
    pub fn get_pageblock_migratetype(&self, pfn: u64) -> u8 {
        let Some(usage) = self.usage_addr(pfn >> PFN_SECTION_SHIFT) else {
            return 0;
        };
        let (word, shift) = self.pageblock_word_of(usage, pfn);
        // SAFETY: `usage_addr` returns only the bump-allocated usemap
        // slots registered by `sparse_usage_init` (56-byte entries in
        // caller-pinned zeroed memory for the table's lifetime); the
        // word index is bounded by SECTION_BLOCKFLAGS_LONGS.
        #[allow(unsafe_code)]
        let w = unsafe { (word as *const u64).read() };
        ((w >> shift) & PAGEBLOCK_MIGRATETYPE_MASK) as u8
    }

    /// `__set_pfnblock_flags_mask` with the migratetype mask
    /// (page_alloc.c:455-470).
    pub fn set_pageblock_migratetype(
        &mut self,
        pfn: u64,
        mt: u8,
    ) -> Result<(), SparseError> {
        let pnum = pfn >> PFN_SECTION_SHIFT;
        let usage = self.usage_addr(pnum).ok_or(SparseError::NoUsage { pnum })?;
        let (word, shift) = self.pageblock_word_of(usage, pfn);
        // SAFETY: as the get accessor — plus exclusive write access
        // (&mut self, single-threaded).
        #[allow(unsafe_code)]
        unsafe {
            let p = word as *mut u64;
            let mask = PAGEBLOCK_MIGRATETYPE_MASK << shift;
            (*p) = (*p & !mask) | (((mt as u64) & PAGEBLOCK_MIGRATETYPE_MASK) << shift);
        }
        Ok(())
    }

    /// `subsection_map_set` (sparse-vmemmap.c:590-597) — set the
    /// `[lo, hi]` subsection bits of a section's usemap.
    fn set_subsection_bits(
        &mut self,
        pnum: u64,
        lo: u64,
        hi: u64,
    ) -> Result<(), SparseError> {
        debug_assert!(hi < SUBSECTIONS_PER_SECTION);
        let usage = self.usage_addr(pnum).ok_or(SparseError::NoUsage { pnum })?;
        let word = usage + 16 + (lo / 64) * 8;
        let shift = (lo % 64) as u32;
        let width = (hi - lo + 1) as u32;
        let mask = if width >= 64 { !0u64 } else { (1u64 << width) - 1 };
        // SAFETY: as the usemap accessors (the subsection_map member
        // is at +16, the pahole pin).
        #[allow(unsafe_code)]
        unsafe {
            let p = word as *mut u64;
            *p |= mask << shift;
        }
        Ok(())
    }

    // ----------------------------------------------------------------------
    // The sparse walks (mm/sparse.c).
    // ----------------------------------------------------------------------

    /// `sparse_index_init` (sparse.c:79-103, EXTREME): allocate the
    /// root chunk (`sparse_index_alloc` → memblock_alloc_node(4096,
    /// 64) — C panics on failure; the error surfaces to the payload
    /// sentinel) if the root is empty.
    pub fn sparse_index_init(
        &mut self,
        pnum: u64,
        alloc: MemblockAlloc<'_>,
    ) -> Result<(), SparseError> {
        let root = (pnum >> SECTION_NR_TO_ROOT_SHIFT) as usize;
        if self.roots[root] != 0 {
            return Ok(()); // the existing-section leg (hotplug reuse — never at boot)
        }
        let chunk = alloc(
            SECTIONS_PER_ROOT * MEM_SECTION_SIZE,
            SMP_CACHE_BYTES,
            0,
        );
        if chunk == 0 {
            return Err(SparseError::IndexAllocFail { pnum });
        }
        self.roots[root] = chunk;
        Ok(())
    }

    /// `memory_present` (sparse.c:175-196): mark the sections
    /// intersecting [start_pfn, end_pfn) — the first writer sets
    /// `nid << SECTION_NID_SHIFT | SECTION_IS_ONLINE` then
    /// `| SECTION_MARKED_PRESENT`. (`start &= PAGE_SECTION_MASK` —
    /// C rounds the start DOWN to a section; the pfn_up/pfn_down
    /// region→pfn conversion is the caller's, mirroring
    /// for_each_mem_pfn_range.)
    pub fn memory_present(
        &mut self,
        nid: u64,
        start_pfn: u64,
        end_pfn: u64,
        alloc: MemblockAlloc<'_>,
    ) -> Result<(), SparseError> {
        let mut pnum = start_pfn >> PFN_SECTION_SHIFT;
        let end_pnum = (end_pfn - 1) >> PFN_SECTION_SHIFT;
        while pnum <= end_pnum {
            self.sparse_index_init(pnum, alloc)?;
            let cur = self.map_of(pnum).unwrap_or(0);
            if cur == 0 {
                // sparse_encode_early_nid | SECTION_IS_ONLINE, then
                // __section_mark_present's |= SECTION_MARKED_PRESENT
                // (sparse.h:42-49) + the highest tracking.
                self.store_map(
                    pnum,
                    (nid << SECTION_NID_SHIFT)
                        | SECTION_IS_ONLINE
                        | SECTION_MARKED_PRESENT,
                )?;
                if pnum > self.highest_present_section_nr {
                    self.highest_present_section_nr = pnum;
                }
            }
            pnum += 1;
        }
        Ok(())
    }

    /// `memblocks_present` (sparse.c:199-215): for_each_mem_pfn_range
    /// → memory_present (the root table allocation itself is the
    /// caller's — the payload runs it through the same callback at
    /// the same position; the region→pfn conversion is
    /// pfn_up/pfn_down, the F.3b-pinned for_each_mem_pfn_range
    /// semantics).
    pub fn memblocks_present(
        &mut self,
        memory: &RegionList,
        alloc: MemblockAlloc<'_>,
    ) -> Result<(), SparseError> {
        for r in memory.iter() {
            let start = memblock::pfn_up(r.base);
            let end = memblock::pfn_down(r.base.wrapping_add(r.size));
            if start >= end {
                continue; // the empty-range skip (__next_mem_pfn_range)
            }
            // The single-node boot slice: nid 0 (NUMA=y but the
            // region model is flat — the mb9 NID 0 assignment).
            self.memory_present(0, start, end, alloc)?;
        }
        Ok(())
    }

    /// `sparse_init_one_section` (sparse.h:24-41) +
    /// `sparse_init_early_section` (sparse.c:249-257): fold the
    /// coded mem_map + `flags | SECTION_HAS_MEM_MAP` into the entry
    /// (keeping the sub-NID_SHIFT flag bits) and store the usage.
    /// Returns the `usage` bump amount (mem_section_usage_size).
    pub fn sparse_init_one_section(
        &mut self,
        pnum: u64,
        map_addr: u64,
        usage_addr: u64,
        flags: u64,
    ) -> Result<(), SparseError> {
        // coded_mem_map = mem_map - section_nr_to_pfn(pnum) — struct
        // page pointer arithmetic (PAGE_OBJ_SIZE per pfn).
        let coded = map_addr.wrapping_sub(
            (pnum << PFN_SECTION_SHIFT).wrapping_mul(PAGE_OBJ),
        );
        if coded & !SECTION_MAP_MASK != 0 {
            return Err(SparseError::CodedMapOverflow { pnum, coded });
        }
        let cur = self.map_of(pnum).ok_or(SparseError::MissingSection { pnum })?;
        self.store_map(
            pnum,
            (cur & !SECTION_MAP_MASK)
                | coded
                | flags
                | SECTION_HAS_MEM_MAP,
        )?;
        self.store_usage(pnum, usage_addr)?;
        Ok(())
    }

    /// `sparse_init` (sparse.c:323-353) + `sparse_init_nid`
    /// (:282-318) for the single-node slice: count the present
    /// sections, one usemap buffer, then per present section the
    /// memmap block (the x86 vmemmap_populate_hugepages PMD_SIZE
    /// allocation) + sparse_init_early_section, and finally
    /// `sparse_init_subsection_map` (:603-631).
    pub fn sparse_init(
        &mut self,
        memory: &RegionList,
        alloc: MemblockAlloc<'_>,
    ) -> Result<SparseStats, SparseError> {
        let mut stats = SparseStats::default();
        let pnum_begin = self.next_present(0).ok_or(SparseError::NoPresentSections)?;
        // The grouping fold: single node → one sparse_init_nid over
        // [pnum_begin, NR_MEM_SECTIONS) with map_count = the present
        // count (the multi-node nid-boundary split is config-live but
        // the flat region model assigns every region NID 0).
        let mut map_count = 0u64;
        let mut p = pnum_begin;
        while let Some(pn) = self.next_present(p) {
            map_count += 1;
            p = pn + 1;
        }
        self.sparse_init_nid(pnum_begin, map_count, alloc, &mut stats)?;
        self.sparse_init_subsection_map(memory)?;
        Ok(stats)
    }

    /// `sparse_init_nid` (sparse.c:282-318) — the per-node body.
    fn sparse_init_nid(
        &mut self,
        pnum_begin: u64,
        map_count: u64,
        alloc: MemblockAlloc<'_>,
        stats: &mut SparseStats,
    ) -> Result<(), SparseError> {
        // sparse_usage_init (sparse.c:258-270): ONE buffer of
        // mem_section_usage_size() * map_count at SMP_CACHE_BYTES.
        let mut usage = alloc(
            MEM_SECTION_USAGE_SIZE * map_count,
            SMP_CACHE_BYTES,
            0,
        );
        if usage == 0 {
            return Err(SparseError::UsageAllocFail { count: map_count });
        }
        let mut pnum = pnum_begin;
        while let Some(pn) = self.next_present(pnum) {
            // preinited_vmemmap_section(ms): x86 never sets
            // SECTION_IS_VMEMMAP_PREINIT (recorded) → never skip.
            let block = alloc(SECTION_MAP_SIZE, SECTION_MAP_SIZE, MAX_DMA_ADDRESS);
            if block == 0 {
                return Err(SparseError::MemmapAllocFail { pnum: pn });
            }
            stats.memmap_boot_pages += MEMMAP_PAGES_PER_SECTION;
            self.sparse_init_one_section(
                pn,
                block,
                usage,
                SECTION_IS_EARLY,
            )?;
            usage += MEM_SECTION_USAGE_SIZE;
            self.register_memmap(block, pn << PFN_SECTION_SHIFT)?;
            stats.map_count += 1;
            pnum = pn + 1;
        }
        // sparse_usage_fini (sparse.c:272-275): the bump cursor is
        // local here (no global to clear).
        Ok(())
    }

    /// `sparse_init_subsection_map` (sparse-vmemmap.c:614-631) +
    /// `sparse_init_subsection_map_range` (:599-612).
    fn sparse_init_subsection_map(
        &mut self,
        memory: &RegionList,
    ) -> Result<(), SparseError> {
        for r in memory.iter() {
            let start = memblock::pfn_up(r.base);
            let end = memblock::pfn_down(r.base.wrapping_add(r.size));
            if start >= end {
                continue;
            }
            let mut pfn = start;
            let mut nr_pages = end - start;
            loop {
                let pnum = pfn >> PFN_SECTION_SHIFT;
                let off = pfn & (PAGES_PER_SECTION - 1);
                let pfns = nr_pages.min(PAGES_PER_SECTION - off);
                let lo = off / PAGES_PER_SUBSECTION;
                let hi = (off + pfns - 1) / PAGES_PER_SUBSECTION;
                self.set_subsection_bits(pnum, lo, hi)?;
                pfn += pfns;
                nr_pages -= pfns;
                if nr_pages == 0 {
                    break;
                }
            }
        }
        Ok(())
    }
}
