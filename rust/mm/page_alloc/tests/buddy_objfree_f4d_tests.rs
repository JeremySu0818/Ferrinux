// SPDX-License-Identifier: GPL-2.0-only
//! F.4d runtime-owner host tests: the frozen-free entry
//! (`__free_frozen_pages`) and the `free_reserved_pages` FULL
//! transition (the C :6543-6560 body — set_page_count(0) +
//! ClearPageReserved + the adjust_managed_page_count fold +
//! `__free_frozen_pages(page, order, FPI_NONE)`), the
//! `mt >= MIGRATE_PCPTYPES` clamp (:3000-3010, the isolate branch
//! DEAD with MEMORY_ISOLATION unset), and the `pfn_in_buddy`
//! containment read over the REAL intrusive walks.
//!
//! The byte-for-byte C differential of the ALLOC/FREE transitions is
//! the oracle legs' contract (tools/oracle/buddy-alloc); these tests
//! pin the STATE the dumps cannot observe: the reserved→buddy page
//! transition, the managed/totalram folds, the pcp ledger, and the
//! list-vs-stat coherence the mem_init (`Memory:`) consumer gates on.

use buddy::{
    mobility_disabled_from_present, zone_spans, BuddyObjError, BuddyObjModel, MemmapSpan,
    PageArena, SectionTable, MIGRATE_HIGHATOMIC, MIGRATE_MOVABLE, NR_SECTION_ROOTS,
    PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};

const ZONE_BASE: u64 = 0x3000_0000_0000;
const PMD_ALIGN: u64 = 2 << 20;

// ---------------------------------------------------------------------------
// The fixture (the buddy_objalloc_tests pattern — deliberate duplication
// for an independent witness).
// ---------------------------------------------------------------------------

struct Fixture<'a> {
    model: BuddyObjModel<'a>,
}

/// The page byte window (M-B.22): the buddy model never touches it
/// (no SLUB byte consumer in these fixtures — the window only needs
/// to exist, docs/design/backing-owned-pages.md §4).
fn page_window() -> buddy::PageData<'static> {
    buddy::PageData::new(0, Box::leak(vec![0u8; 4096].into_boxed_slice()))
}

fn sparse_backing(memory: &memblock::RegionList) -> SectionTable<'static> {
    let max_pfn = memory
        .iter()
        .map(|r| (r.base + r.size) >> 12)
        .max()
        .unwrap_or(0);
    let nsec = max_pfn.div_ceil(PAGES_PER_SECTION).max(1);
    let need = NR_SECTION_ROOTS * 8
        + (nsec as usize + 4) * SECTION_MAP_SIZE as usize
        + (nsec as usize) * 64
        + 65536;
    let mut backing = vec![0u64; need.div_ceil(8) + PMD_ALIGN as usize / 8];
    let raw = backing.as_mut_ptr() as u64;
    let base = (raw + PMD_ALIGN - 1) & !(PMD_ALIGN - 1);
    std::mem::forget(backing);
    // SAFETY (test): leaked buffer [base, base + need) inside the
    // allocation (base <= raw + PMD_ALIGN); roots slice then bump
    // cursor, disjoint; base 2 MiB-aligned.
    let roots = unsafe { core::slice::from_raw_parts_mut(base as *mut u64, NR_SECTION_ROOTS) };
    let memmaps = Box::leak(vec![MemmapSpan::ZERO; 64].into_boxed_slice());
    let mut cursor = base + (NR_SECTION_ROOTS * 8) as u64;
    let mut alloc = move |size: u64, align: u64, _min: u64| -> u64 {
        cursor = (cursor + align - 1) & !(align - 1);
        let a = cursor;
        cursor += size;
        a
    };
    let mut table = SectionTable::new(roots, memmaps);
    table
        .memblocks_present(memory, &mut alloc)
        .expect("memblocks_present");
    table.sparse_init(memory, &mut alloc).expect("sparse_init");
    table
}

fn boot(memory: &[(u64, u64)], reserved: &[(u64, u64)]) -> Fixture<'static> {
    let mut mem = memblock::RegionList::new();
    for &(b, s) in memory {
        mem.add(b, s).expect("memory add");
    }
    let mut res = memblock::RegionList::new();
    for &(b, s) in reserved {
        res.add(b, s).expect("reserve add");
    }
    let max_pfn = mem
        .iter()
        .map(|r| (r.base + r.size) >> 12)
        .max()
        .unwrap_or(0);
    let max_low = max_pfn;
    let spans = zone_spans(&mem, max_low);
    let mobility = mobility_disabled_from_present(&spans.zone_present);
    let arena = PageArena::new(sparse_backing(&mem));
    let mut model = BuddyObjModel::new(ZONE_BASE, arena, page_window(), &spans, mobility);
    model.memmap_init(&mem, max_pfn).expect("memmap_init");
    model
        .memmap_init_reserved_pages(&res, max_pfn)
        .expect("reserved");
    Fixture { model }
}

impl Fixture<'static> {
    /// The REAL intrusive walk of one cell (independent of the
    /// counters — the containment/structure assertions below).
    fn walk(&self, z: usize, o: usize, mt: usize) -> Vec<u64> {
        let mut v = Vec::new();
        self.model
            .walk_free_list(z, o, mt, |p| {
                v.push(p);
                Ok(())
            })
            .expect("walk");
        v
    }

    fn listed(&self) -> u64 {
        self.model.listed_page_total().expect("listed")
    }
}

// ---------------------------------------------------------------------------
// The free_reserved_pages FULL transition (the F.4d frozen-free leg).
// ---------------------------------------------------------------------------

#[test]
fn free_reserved_pages_runs_the_frozen_free_leg() {
    // The reserved pages get the FULL C transition (:6543-6558): the
    // pageblock map is the memmap-init default MOVABLE
    // (init_pageblock_migratetype :1147 on the object, C's memmap
    // init_pageblock_migratetype(MIGRATE_MOVABLE) in kind), the pcp
    // commit/drain lands them in the buddy and the two order-0 pages
    // COALESCE (65 was still PG_reserved when 64 drained — the
    // o0->o1 merge runs on the second free).
    let mut fx = boot(&[(0, 8 << 20)], &[(0x4_0000, 2 * 4096)]);
    assert!(fx.model.memmap.page(64).unwrap().is_reserved());
    assert!(fx.model.memmap.page(65).unwrap().is_reserved());
    let nr_before = fx.model.nr_free_pages();
    let ram_before = fx.model.totalram_pages();
    let managed_before = fx.model.zones[ZONE_DMA].managed_pages;

    fx.model
        .free_reserved_pages(64, 0)
        .expect("free_reserved 64");
    // No buddy yet at o1 — 65 is still reserved, no merge partner.
    assert_eq!(fx.walk(ZONE_DMA, 0, MIGRATE_MOVABLE as usize), vec![64]);
    assert_eq!(fx.model.nr_free_pages(), nr_before + 1, "drain accounts");
    assert!(!fx.model.pfn_in_buddy(65).expect("walk"), "still reserved");

    fx.model
        .free_reserved_pages(65, 0)
        .expect("free_reserved 65");
    assert_eq!(
        fx.walk(ZONE_DMA, 1, MIGRATE_MOVABLE as usize),
        vec![64],
        "the coalesced o1 block"
    );
    assert!(fx.walk(ZONE_DMA, 0, MIGRATE_MOVABLE as usize).is_empty());
    for pfn in [64u64, 65] {
        let page = fx.model.memmap.page(pfn).unwrap();
        assert!(!page.is_reserved(), "ClearPageReserved");
        assert!(fx.model.pfn_in_buddy(pfn).expect("walk"), "containment");
    }
    assert!(
        fx.model.memmap.page(64).unwrap().is_buddy(),
        "the frozen free landed in the buddy (the coalesced HEAD \
         carries PageBuddy; 65 is the derived interior)"
    );
    assert_eq!(fx.model.nr_free_pages(), nr_before + 2);
    assert_eq!(fx.model.totalram_pages(), ram_before + 2, "the fold");
    assert_eq!(
        fx.model.zones[ZONE_DMA].managed_pages,
        managed_before + 2,
        "adjust_managed_page_count"
    );
    assert_eq!(fx.model.pcp.count, 0, "the drain-1 pass-through");
    assert_eq!(fx.model.pcp.free_count, 2, "the B1 ledger: 1, 2");
}

#[test]
fn free_reserved_pages_high_order_uses_the_direct_leg() {
    // order 4 > PAGE_ALLOC_COSTLY_ORDER — the :2984-2987
    // __free_pages_ok leg (the prepare INSIDE; the pcp machine stays
    // ALL ZERO).
    let mut fx = boot(&[(0, 8 << 20)], &[(0x4_0000, 16 * 4096)]);
    fx.model
        .free_reserved_pages(64, 4)
        .expect("free_reserved o4");
    assert_eq!(fx.walk(ZONE_DMA, 4, MIGRATE_MOVABLE as usize), vec![64]);
    assert_eq!(fx.model.pcp.count, 0);
    assert_eq!(fx.model.pcp.free_count, 0, "the direct path skips the pcp");
    assert!(
        fx.model.pfn_in_buddy(67).expect("walk"),
        "interior containment of the o4 block"
    );
    assert_eq!(fx.model.totalram_pages(), 16, "the fold grew by 16");
    assert_eq!(fx.listed(), 16);
    assert_eq!(fx.model.nr_free_pages(), 16, "listed == stat");
}

#[test]
fn free_reserved_pages_guards() {
    // The fail-loud legs run BEFORE any state transition: the order
    // bound, the alignment, and the reserved check (the second free
    // of a released page — its flag is gone).
    let mut fx = boot(&[(0, 8 << 20)], &[(0x4_0000, 3 * 4096)]);
    assert!(matches!(
        fx.model.free_reserved_pages(64, 11),
        Err(BuddyObjError::OrderRange { order: 11 })
    ));
    assert!(matches!(
        fx.model.free_reserved_pages(65, 1),
        Err(BuddyObjError::MisalignedFree { pfn: 65, order: 1 })
    ));
    // o2 spans 64..68 — pfn 67/68 were never reserved.
    assert!(matches!(
        fx.model.free_reserved_pages(64, 2),
        Err(BuddyObjError::Page(_))
    ));
    fx.model.free_reserved_pages(64, 0).expect("first free");
    assert!(
        matches!(
            fx.model.free_reserved_pages(64, 0),
            Err(BuddyObjError::Page(_))
        ),
        "the flag is cleared — no double transition"
    );
    assert_eq!(fx.model.totalram_pages(), 1, "only the ONE bump happened");
}

#[test]
fn highatomic_pageblock_frees_to_the_highatomic_cell() {
    // A pageblock whose map says HIGHATOMIC: the FREEZE/COMMIT clamp
    // (:3000-3010, isolate branch DEAD) steers only the PCP list —
    // the DRAIN re-reads the MAP (free_pcppages_bulk: mt =
    // get_pfnblock_migratetype(page, pfn) in the pinned C) so the
    // page lands in the HIGHATOMIC free_area cell and the map is NOT
    // rewritten. The commit-side leg is pinned by the oracle P
    // records; the pageblock map is set through the oracle seed (the
    // F.4c COHERENCE CONVENTION: map := record mt), then the block
    // is allocated away, leaving the map behind while the pfn leaves
    // the buddy.
    let mut fx = boot(&[(0, 8 << 20)], &[(0x4_0000, 4096)]);
    fx.model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_HIGHATOMIC as usize, 0)
        .expect("seed");
    let p = fx
        .model
        .rmqueue_smallest(ZONE_DMA, 0, MIGRATE_HIGHATOMIC)
        .expect("rmqueue")
        .expect("some");
    assert_eq!(p, 0);
    assert_eq!(fx.model.get_pfnblock_migratetype(64), MIGRATE_HIGHATOMIC);

    fx.model.free_reserved_pages(64, 0).expect("frozen free");
    assert_eq!(
        fx.walk(ZONE_DMA, 0, MIGRATE_HIGHATOMIC as usize),
        vec![64],
        "the drain re-reads the map (C free_pcppages_bulk :1525)"
    );
    assert!(fx.walk(ZONE_DMA, 0, MIGRATE_MOVABLE as usize).is_empty());
    assert_eq!(
        fx.model.get_pfnblock_migratetype(64),
        MIGRATE_HIGHATOMIC,
        "the clamp is read-side only — the map stands"
    );
    assert_eq!(fx.model.pcp.free_count, 1, "the commit ran (drain-1)");
    assert_eq!(fx.listed(), fx.model.nr_free_pages());
}

#[test]
fn pfn_in_buddy_containment() {
    // The PageBuddy analogue over the REAL walks: head, interior, and
    // the split remainders after a smallest-fit alloc.
    let mut fx = boot(&[(0, 8 << 20)], &[]);
    fx.model
        .oracle_seed_buddy_block(ZONE_DMA, 4, MIGRATE_MOVABLE as usize, 32)
        .expect("seed");
    assert!(fx.model.pfn_in_buddy(32).expect("walk"), "head");
    assert!(fx.model.pfn_in_buddy(47).expect("walk"), "interior");
    assert!(!fx.model.pfn_in_buddy(31).expect("walk"), "below");
    assert!(!fx.model.pfn_in_buddy(48).expect("walk"), "above");

    let p = fx
        .model
        .rmqueue_smallest(ZONE_DMA, 0, MIGRATE_MOVABLE)
        .expect("rmqueue")
        .expect("some");
    assert_eq!(p, 32);
    assert!(
        !fx.model.pfn_in_buddy(32).expect("walk"),
        "the allocated page left the buddy"
    );
    assert!(
        fx.model.pfn_in_buddy(33).expect("walk"),
        "the expand remainder (o0 33) stays"
    );
    assert!(fx.model.pfn_in_buddy(40).expect("walk"), "the o3 remainder");
}

#[test]
fn listed_total_tracks_the_stat_through_frozen_frees() {
    // The `memline-listed-vs-stat` premise under load: the intrusive
    // Σ and the NR_FREE_PAGES stat stay EQUAL across seed, eight
    // frozen frees (with coalescence), an alloc split and a runtime
    // free (pcp transits unaccounted on BOTH sides).
    let mut fx = boot(&[(0, 8 << 20)], &[(0x4_0000, 8 * 4096)]);
    for pfn_base in [0u64, 16] {
        fx.model
            .oracle_seed_buddy_block(ZONE_DMA, 4, MIGRATE_MOVABLE as usize, pfn_base)
            .expect("seed");
    }
    assert_eq!(fx.listed(), 32);
    assert_eq!(fx.model.nr_free_pages(), 32);

    for pfn in 64..72 {
        fx.model.free_reserved_pages(pfn, 0).expect("freeze-free");
        assert_eq!(fx.listed(), fx.model.nr_free_pages(), "after pfn {pfn}");
    }
    // The map is MOVABLE (the seed wrote pageblock 0's map) — the
    // eight pages coalesce into the o3 block 64.
    assert_eq!(fx.walk(ZONE_DMA, 3, MIGRATE_MOVABLE as usize), vec![64]);
    assert_eq!(fx.listed(), 40);

    // The alloc split (buddy path — no pcp).
    let p = fx
        .model
        .rmqueue_smallest(ZONE_DMA, 2, MIGRATE_MOVABLE)
        .expect("rmqueue")
        .expect("some");
    assert_eq!(
        p, 64,
        "the coalesced o3 block 64 is the smallest o2 fit (the o4 0 is larger)"
    );
    assert_eq!(fx.listed(), 36);
    assert_eq!(fx.model.nr_free_pages(), 36);

    // The runtime free (pcp commit + drain-1 — the pair stays equal).
    fx.model.free_page(p, 2).expect("free");
    assert_eq!(fx.listed(), 40);
    assert_eq!(fx.model.nr_free_pages(), 40);
    assert_eq!(fx.model.pcp.count, 0);
}
