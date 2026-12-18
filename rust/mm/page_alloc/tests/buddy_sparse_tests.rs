// SPDX-License-Identifier: GPL-2.0-only
//! F.3c sparse-module host tests: the memory_present marking, the
//! EXTREME root/chunk table shape, the sparse_init encoding +
//! usemap/subsection bookkeeping, the scattered-block address
//! translation, the usemap pageblock fields, and the fail-loud
//! allocation legs.

use buddy::{
    MemmapSpan, MemSection, MemSectionUsage, MIGRATE_MOVABLE,
    MIGRATE_UNMOVABLE, NR_MEM_SECTIONS, NR_SECTION_ROOTS,
    PFN_SECTION_SHIFT, SECTION_HAS_MEM_MAP, SECTION_IS_EARLY,
    SECTION_IS_ONLINE, SECTION_MAP_MASK, SECTION_MAP_SIZE,
    SECTION_MARKED_PRESENT, PAGES_PER_SECTION, SectionTable, SparseError,
};
use memblock::RegionList;

const PMD: u64 = 2 << 20;

/// A zeroed backing buffer (kept alive by the test scope) + the
/// base address of its 2 MiB-aligned working window.
struct Backing {
    base: u64,
    _keep: Vec<u64>,
}

impl Backing {
    fn new(nsec: u64) -> Backing {
        let need = (NR_SECTION_ROOTS * 8)
            + (nsec as usize + 4) * PMD as usize
            + (nsec as usize) * 64
            + 65536;
        let backing = vec![0u64; need / 8 + (PMD as usize) / 8 + 4096];
        let raw = backing.as_ptr() as u64;
        let base = (raw + PMD - 1) & !(PMD - 1);
        Backing { base, _keep: backing }
    }
}

/// The bump allocator state (real addresses into the Backing
/// window — the walks DEREFERENCE what they write). `fail_at`
/// zeroes the Nth allocation (0-based) for the panic-site tests.
struct Bump {
    cursor: u64,
    fail_at: Option<usize>,
    n: usize,
}

impl Bump {
    fn new(cursor_start: u64) -> Bump {
        Bump { cursor: cursor_start, fail_at: None, n: 0 }
    }
    fn alloc(&mut self, size: u64, align: u64, _min: u64) -> u64 {
        if self.fail_at == Some(self.n) {
            self.n += 1;
            return 0;
        }
        self.n += 1;
        self.cursor = (self.cursor + align - 1) & !(align - 1);
        let a = self.cursor;
        self.cursor += size;
        a
    }
}

/// Run `f` with the bump's alloc callback (the borrow of `bump` is
/// confined to the call — the test can read `bump.n` after).
fn with_bump<R>(
    bump: &mut Bump,
    f: impl FnOnce(&mut dyn FnMut(u64, u64, u64) -> u64) -> R,
) -> R {
    let mut ac = |s: u64, a: u64, m: u64| bump.alloc(s, a, m);
    f(&mut ac)
}

/// Build the table over the Backing window. SAFETY (test): the
/// Backing owns the buffer for the test scope; the roots slice is
/// the first NR_SECTION_ROOTS*8 bytes (disjoint from the bump
/// region, which starts beyond it); the 'static slices borrow a
/// buffer whose owner outlives every table in the test body (locals
/// drop in reverse declaration order).
fn table(b: &mut Backing, bump: &mut Bump) -> SectionTable<'static> {
    let roots = unsafe {
        core::slice::from_raw_parts_mut(b.base as *mut u64, NR_SECTION_ROOTS)
    };
    let memmaps = Box::leak(vec![MemmapSpan::ZERO; 64].into_boxed_slice());
    if bump.cursor == 0 {
        bump.cursor = b.base + (NR_SECTION_ROOTS * 8) as u64;
    }
    SectionTable::new(roots, memmaps)
}

fn mem(res: &[(u64, u64)]) -> RegionList {
    let mut l = RegionList::new();
    for &(base, size) in res {
        l.add(base, size).expect("region add");
    }
    l
}

// ---------------------------------------------------------------------------
// Layout pins (pahole on btf-20261218T135138Z).
// ---------------------------------------------------------------------------

#[test]
fn sparse_layout_pins() {
    assert_eq!(core::mem::size_of::<MemSection>(), 16);
    assert_eq!(core::mem::offset_of!(MemSection, section_mem_map), 0);
    assert_eq!(core::mem::offset_of!(MemSection, usage), 8);
    assert_eq!(core::mem::size_of::<MemSectionUsage>(), 56);
    assert_eq!(core::mem::offset_of!(MemSectionUsage, subsection_map), 16);
    assert_eq!(core::mem::offset_of!(MemSectionUsage, pageblock_flags), 24);
    assert_eq!(SECTION_MAP_MASK, !0x1fu64);
    assert_eq!(PAGES_PER_SECTION, 32768);
    assert_eq!(SECTION_MAP_SIZE, 2 * 1024 * 1024);
    assert_eq!(NR_MEM_SECTIONS, 524288);
    assert_eq!(NR_SECTION_ROOTS, 2048);
}

// ---------------------------------------------------------------------------
// memory_present.
// ---------------------------------------------------------------------------

#[test]
fn memory_present_marks_the_flag_fields() {
    let mut b = Backing::new(1);
    let mut bump = Bump::new(0);
    let mut t = table(&mut b, &mut bump);
    // One 16 MiB region → ONE section (the section granularity is
    // 128 MiB); nid 3.
    with_bump(&mut bump, |ac| {
        t.memory_present(3, 0, 16 << 20 >> 12, ac)
    })
    .expect("memory_present");
    // The early encoding: nid 3 (above the flag bits) + IS_ONLINE +
    // MARKED_PRESENT, NO mem_map yet.
    let flags = t.section_flags(0);
    assert_eq!(flags & SECTION_MARKED_PRESENT, SECTION_MARKED_PRESENT);
    assert_eq!(flags & SECTION_IS_ONLINE, SECTION_IS_ONLINE);
    assert_eq!(flags & SECTION_HAS_MEM_MAP, 0);
    assert_eq!(t.early_nid(0), 3);
    assert_eq!(t.highest_present_section_nr, 0);
    assert!(t.section_present_pfn(0));
    assert!(t.section_present_pfn(16 << 20 >> 12), "still section 0");
    assert!(!t.section_present_pfn(1 << PFN_SECTION_SHIFT), "section 1");
    // The EXTREME chunk: exactly one 4096-byte chunk allocated.
    assert_ne!(t.roots[0], 0);
    assert_eq!(bump.n, 1, "one sparse_index_alloc");
    // Idempotence: re-presenting must not reallocate or restamp.
    with_bump(&mut bump, |ac| t.memory_present(3, 0, 16 << 20 >> 12, ac))
        .expect("re-present");
    assert_eq!(bump.n, 1, "the first-writer guard");
    assert_eq!(t.early_nid(0), 3, "state untouched");
}

#[test]
fn hole_sections_stay_absent() {
    let mut b = Backing::new(8);
    let mut bump = Bump::new(0);
    let mut t = table(&mut b, &mut bump);
    // A q35-m4096-flavored miniature: [0,16M) + [256M,288M) —
    // sections 0 and 2 (section = 128 MiB); section 1 is the hole.
    let m = mem(&[(0, 16 << 20), (256 << 20, 32 << 20)]);
    with_bump(&mut bump, |ac| t.memblocks_present(&m, ac))
        .expect("memblocks_present");
    assert!(t.section_present(0));
    assert!(!t.section_present(1));
    assert!(t.section_present(2));
    assert!(!t.section_present(3));
    assert_eq!(t.highest_present_section_nr, 2);
    // next_present is INCLUSIVE of `from` (the module's loops step
    // `pn + 1` — the C for_each_present_section_nr shape).
    assert_eq!(t.next_present(1), Some(2));
    assert_eq!(t.next_present(2), Some(2));
    assert_eq!(t.next_present(3), None);
    assert_eq!(t.next_present(0), Some(0));
}

// ---------------------------------------------------------------------------
// sparse_init: the encoding, the usemaps, the stats.
// ---------------------------------------------------------------------------

#[test]
fn sparse_init_encodes_sections_and_usemaps() {
    let mut b = Backing::new(8);
    let mut bump = Bump::new(0);
    let mut t = table(&mut b, &mut bump);
    let m = mem(&[(0, 16 << 20), (256 << 20, 16 << 20)]);
    let stats = with_bump(&mut bump, |ac| {
        t.memblocks_present(&m, ac)?;
        t.sparse_init(&m, ac)
    })
    .expect("sparse_init");
    assert_eq!(stats.map_count, 2);
    assert_eq!(stats.memmap_boot_pages, 1024, "2 x 512");
    // ONE chunk (sections 0, 2 share root 0) + the usemap buffer +
    // TWO 2 MiB blocks.
    assert_eq!(bump.n, 4);

    let mut prev_usage = 0u64;
    for pnum in [0u64, 2] {
        let flags = t.section_flags(pnum);
        assert_eq!(flags & SECTION_MARKED_PRESENT, SECTION_MARKED_PRESENT);
        assert_eq!(flags & SECTION_IS_ONLINE, SECTION_IS_ONLINE);
        assert_eq!(flags & SECTION_HAS_MEM_MAP, SECTION_HAS_MEM_MAP);
        assert_eq!(flags & SECTION_IS_EARLY, SECTION_IS_EARLY);
        // The addr: block + (pfn - base_pfn)*64 (the coded form).
        let base_pfn = pnum << PFN_SECTION_SHIFT;
        let a = t.addr_of_pfn(base_pfn).expect("backed");
        let a2 = t.addr_of_pfn(base_pfn + 100).expect("backed");
        assert_eq!(a2 - a, 100 * 64, "the flat stride within a section");
        assert_eq!(a % PMD, 0, "section block base is PMD-aligned");
        // Round-trips.
        assert_eq!(t.pfn_of_addr(a), Some(base_pfn));
        assert_eq!(t.pfn_of_addr(a2), Some(base_pfn + 100));
        assert_eq!(
            t.pfn_of_addr(a + SECTION_MAP_SIZE - 64),
            Some(base_pfn + PAGES_PER_SECTION - 1)
        );
        // The usemap pointers advance by mem_section_usage_size.
        let entry = t.roots[(pnum >> 8) as usize] + (pnum & 255) * 16;
        // SAFETY (test): a live entry in the Backing window.
        let usage = unsafe { *((entry + 8) as *const u64) };
        assert_ne!(usage, 0);
        assert_eq!(usage % 8, 0);
        if prev_usage != 0 {
            assert_eq!(usage - prev_usage, 56, "the 56-byte stride");
        }
        prev_usage = usage;
    }

    // Absent section 1: no backing at all.
    assert!(t.addr_of_pfn(1 << PFN_SECTION_SHIFT).is_none());
    assert!(!t.section_present_pfn(1 << PFN_SECTION_SHIFT));
}

#[test]
fn scattered_blocks_translate_correctly() {
    // A hostile allocator: the memmap blocks come back DESCENDING
    // (memblock top-down shape) 6 MiB apart — the registry binary
    // search must resolve every section regardless of order. The
    // blocks live at FAKE phys addresses: only the address
    // ARITHMETIC (addr_of_pfn / pfn_of_addr) may touch them (the
    // walks themselves only write the real entries/usemaps).
    let mut b = Backing::new(8);
    let mut bump = Bump::new(0);
    let mut t = table(&mut b, &mut bump);
    let m =
        mem(&[(0, 16 << 20), (384 << 20, 16 << 20), (768 << 20, 16 << 20)]);
    with_bump(&mut bump, |ac| t.memblocks_present(&m, ac)).unwrap();
    let mut next_block = 0x2_0000_0000u64;
    let stats = {
        let bump_ref = &mut bump;
        let mut ac = |s: u64, a: u64, maddr: u64| -> u64 {
            if s == SECTION_MAP_SIZE {
                next_block -= 6 * PMD;
                assert!(next_block > maddr);
                next_block
            } else {
                bump_ref.alloc(s, a, maddr)
            }
        };
        t.sparse_init(&m, &mut ac).expect("sparse_init")
    };
    assert_eq!(stats.map_count, 3);
    let a0 = t.addr_of_pfn(0).unwrap();
    let a3 = t.addr_of_pfn(3 << PFN_SECTION_SHIFT).unwrap();
    let a6 = t.addr_of_pfn(6 << PFN_SECTION_SHIFT).unwrap();
    assert!(a0 > a3 && a3 > a6, "descending blocks");
    for (pnum, a) in [(0u64, a0), (3, a3), (6, a6)] {
        let base = pnum << PFN_SECTION_SHIFT;
        assert_eq!(t.pfn_of_addr(a).unwrap(), base);
        assert_eq!(
            t.pfn_of_addr(a + (PAGES_PER_SECTION - 1) * 64).unwrap(),
            base + PAGES_PER_SECTION - 1
        );
        // Unaligned + out-of-window + foreign addresses reject.
        assert_eq!(t.pfn_of_addr(a + 4), None);
        assert_eq!(t.pfn_of_addr(a + SECTION_MAP_SIZE), None);
        assert_eq!(t.pfn_of_addr(0x1234_5678), None);
    }
}

// ---------------------------------------------------------------------------
// The validity partition (the F.3b witness equivalence).
// ---------------------------------------------------------------------------

#[test]
fn section_present_matches_the_region_overlap_witness() {
    let mut b = Backing::new(8);
    let mut bump = Bump::new(0);
    let mut t = table(&mut b, &mut bump);
    let m = mem(&[(0x1000, 48 << 20), (300 << 20, 2 << 20)]);
    with_bump(&mut bump, |ac| t.memblocks_present(&m, ac)).unwrap();
    // The old F.3b predicate: the pfn's section overlaps a region.
    let overlap = |pfn: u64| -> bool {
        let sbase = pfn & !(PAGES_PER_SECTION - 1);
        m.iter().any(|r| {
            let rs = memblock::pfn_up(r.base);
            let re = memblock::pfn_down(r.base.wrapping_add(r.size));
            rs < sbase + PAGES_PER_SECTION && re > sbase
        })
    };
    for pnum in 0..16u64 {
        for frac in [0u64, 1, 16384, 32767] {
            let pfn = (pnum << PFN_SECTION_SHIFT) + frac;
            assert_eq!(
                t.section_present_pfn(pfn),
                overlap(pfn),
                "pfn {pfn:#x}"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// The usemap (pageblock flags + subsection_map).
// ---------------------------------------------------------------------------

#[test]
fn usemap_pageblock_fields() {
    let mut b = Backing::new(8);
    let mut bump = Bump::new(0);
    let mut t = table(&mut b, &mut bump);
    let m = mem(&[(0, 16 << 20), (128 << 20, 16 << 20)]);
    with_bump(&mut bump, |ac| {
        t.memblocks_present(&m, ac)?;
        t.sparse_init(&m, ac)
    })
    .unwrap();

    // Write patterns across the 4-bit fields.
    let base0 = 0u64;
    let base1 = 1u64 << PFN_SECTION_SHIFT;
    let pat = [0u8, 1, 2, 3, 0, 5];
    for (i, mt) in pat.iter().enumerate() {
        t.set_pageblock_migratetype(base0 + (i as u64) * 512, *mt).unwrap();
    }
    for (i, mt) in pat.iter().enumerate() {
        let pfn = base0 + (i as u64) * 512;
        assert_eq!(t.get_pageblock_migratetype(pfn), *mt & 0b111);
        // Intra-block reads agree at any offset in the block.
        assert_eq!(t.get_pageblock_migratetype(pfn + 300), *mt & 0b111);
    }
    // Section locality: the SAME pageblock index (0) in section 1 is
    // a distinct bit field from section 0's.
    t.set_pageblock_migratetype(base1, MIGRATE_MOVABLE).unwrap();
    t.set_pageblock_migratetype(base0, MIGRATE_UNMOVABLE).unwrap();
    assert_eq!(t.get_pageblock_migratetype(base0), MIGRATE_UNMOVABLE);
    assert_eq!(t.get_pageblock_migratetype(base1), MIGRATE_MOVABLE);
    // The word-boundary pageblock 15 (bits 60..63 of word 0).
    let p15 = base0 + 15 * 512;
    t.set_pageblock_migratetype(p15, 7).unwrap();
    assert_eq!(t.get_pageblock_migratetype(p15), 7);
    assert_eq!(
        t.get_pageblock_migratetype(base0),
        MIGRATE_UNMOVABLE,
        "neighbors intact"
    );
    // The last pageblock of the section (63 → word 3).
    let p63 = base0 + 63 * 512;
    t.set_pageblock_migratetype(p63, 6).unwrap();
    assert_eq!(t.get_pageblock_migratetype(p63), 6);
    // An unmapped section reads 0 / errors (no usage).
    assert_eq!(t.get_pageblock_migratetype(5 << PFN_SECTION_SHIFT), 0);
    assert_eq!(
        t.set_pageblock_migratetype(5 << PFN_SECTION_SHIFT, 1),
        Err(SparseError::NoUsage { pnum: 5 })
    );
}

#[test]
fn subsection_map_bits() {
    let mut b = Backing::new(8);
    let mut bump = Bump::new(0);
    let mut t = table(&mut b, &mut bump);
    // Region [8 MiB, 18 MiB): subsections 4..=8 of section 0.
    let m = mem(&[(8 << 20, 10 << 20)]);
    with_bump(&mut bump, |ac| {
        t.memblocks_present(&m, ac)?;
        t.sparse_init(&m, ac)
    })
    .unwrap();
    let entry = t.roots[0];
    // SAFETY (test): the live usage pointer in the section entry.
    let usage = unsafe { *((entry + 8) as *const u64) };
    assert_ne!(usage, 0);
    let sub = unsafe { *((usage + 16) as *const u64) };
    assert_eq!(sub, 0b11111 << 4, "bits 4..=8");
}

// ---------------------------------------------------------------------------
// The fail-loud allocation legs (the C panic sites).
// ---------------------------------------------------------------------------

#[test]
fn allocation_failures_fail_loud() {
    let m = mem(&[(0, 16 << 20)]);

    // (a) The sparse_index_alloc leg (fail the FIRST allocation).
    let mut b = Backing::new(1);
    let mut bump = Bump { cursor: 0, fail_at: Some(0), n: 0 };
    let mut t = table(&mut b, &mut bump);
    assert_eq!(
        with_bump(&mut bump, |ac| t.memblocks_present(&m, ac)),
        Err(SparseError::IndexAllocFail { pnum: 0 })
    );

    // (b) The usemap leg: chunk ok, usemap fails (2nd alloc).
    let mut b2 = Backing::new(1);
    let mut bump2 = Bump { cursor: 0, fail_at: Some(1), n: 0 };
    let mut t2 = table(&mut b2, &mut bump2);
    with_bump(&mut bump2, |ac| t2.memblocks_present(&m, ac)).unwrap();
    assert_eq!(
        with_bump(&mut bump2, |ac| t2.sparse_init(&m, ac)),
        Err(SparseError::UsageAllocFail { count: 1 })
    );

    // (c) The per-section memmap leg (3rd allocation: chunk + usemap
    // ok, first block fails).
    let mut b3 = Backing::new(1);
    let mut bump3 = Bump { cursor: 0, fail_at: Some(2), n: 0 };
    let mut t3 = table(&mut b3, &mut bump3);
    with_bump(&mut bump3, |ac| t3.memblocks_present(&m, ac)).unwrap();
    assert_eq!(
        with_bump(&mut bump3, |ac| t3.sparse_init(&m, ac)),
        Err(SparseError::MemmapAllocFail { pnum: 0 })
    );

    // (d) The span-registry bound (two sections, capacity 1).
    let b4 = Backing::new(1);
    let mut bump4 = Bump { cursor: 0, fail_at: None, n: 0 };
    let roots = unsafe {
        core::slice::from_raw_parts_mut(b4.base as *mut u64, NR_SECTION_ROOTS)
    };
    bump4.cursor = b4.base + (NR_SECTION_ROOTS * 8) as u64;
    let mut memmaps = vec![MemmapSpan::ZERO; 1];
    let mut t4 = SectionTable::new(roots, memmaps.as_mut_slice());
    let m2 = mem(&[(0, 16 << 20), (128 << 20, 16 << 20)]);
    with_bump(&mut bump4, |ac| t4.memblocks_present(&m2, ac)).unwrap();
    assert!(matches!(
        with_bump(&mut bump4, |ac| t4.sparse_init(&m2, ac)),
        Err(SparseError::SpanRegistryFull { cap: 1 })
    ));
}

#[test]
fn empty_memory_fails_loud() {
    let mut b = Backing::new(1);
    let mut bump = Bump::new(0);
    let mut t = table(&mut b, &mut bump);
    let m = RegionList::new();
    with_bump(&mut bump, |ac| t.memblocks_present(&m, ac)).unwrap();
    assert_eq!(
        with_bump(&mut bump, |ac| t.sparse_init(&m, ac)),
        Err(SparseError::NoPresentSections)
    );
}
