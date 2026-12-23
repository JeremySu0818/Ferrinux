// SPDX-License-Identifier: GPL-2.0-only
//! F.4a object-side ALLOC core host tests (`buddy::objalloc`): the
//! smallest-fit expand OBJECT state (flags/private/links), the
//! account_freepages legs (the Memory:/MemAvailable inputs), the
//! FULL/PARTIAL claim (the pageblock flip + the list moves), the
//! steal-vs-claim threshold divergence driven by the REAL PageLRU
//! marks, the NOFRAGMENT gate, the zonelist walk, and the fail-loud
//! seeding/marking guards.
//!
//! The byte-for-byte C differential is the ORACLE LEG's contract
//! (tools/oracle/buddy-alloc); these tests pin the REAL STATE the
//! oracle dump cannot observe: the PageBuddy flags + private orders of
//! the expanded halves, the intrusive link orders, the per-mt vmstat
//! deltas, and the pageblock map flips.

use buddy::{
    ALLOC_NOFRAGMENT, BuddyObjError, BuddyObjModel, MAX_NR_ZONES, MIGRATE_MOVABLE,
    MIGRATE_RECLAIMABLE, MIGRATE_TYPES, MIGRATE_UNMOVABLE, MemmapSpan, NR_PAGE_ORDERS,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, PG_LRU, PageArena, SECTION_MAP_SIZE, SectionTable,
    ZONE_DMA, ZONE_DMA32, mobility_disabled_from_present, zone_spans,
};

const ZONE_BASE: u64 = 0x3000_0000_0000;
const PMD_ALIGN: u64 = 2 << 20;

// ---------------------------------------------------------------------------
// The fixture (the buddy_obj_tests pattern — the REAL sparse walks over a
// leaked zeroed backing; independent witness by deliberate duplication).
// ---------------------------------------------------------------------------

struct Fixture<'a> {
    model: BuddyObjModel<'a>,
    memory: memblock::RegionList,
    reserved: memblock::RegionList,
    max_low: u64,
    zone_present: [u64; MAX_NR_ZONES],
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
    // cursor, disjoint; base 2 MiB-aligned (the buddy_obj_tests
    // precedent).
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

/// Boot the model over the layout (sparse + memmap_init + reserved
/// marking) WITHOUT freeing — the synthetic cells seed explicitly;
/// the layout cells call `free_all`.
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
    Fixture {
        model,
        memory: mem,
        reserved: res,
        max_low,
        zone_present: spans.zone_present,
    }
}

impl<'a> Fixture<'a> {
    fn free_all(&mut self) -> u64 {
        self.model
            .memblock_free_all(&self.memory, &self.reserved, self.max_low)
            .expect("memblock_free_all")
    }

    /// The zonelist: populated zones DESCENDING (the build_zonerefs
    /// order — the payload/dump convention).
    fn zonelist(&self) -> Vec<usize> {
        (0..MAX_NR_ZONES)
            .rev()
            .filter(|&z| self.zone_present[z] != 0)
            .collect()
    }

    /// The listed pages across every (zone, order, mt) list.
    fn sum_listed(&self) -> u64 {
        let mut sum = 0u64;
        for z in 0..MAX_NR_ZONES {
            for o in 0..NR_PAGE_ORDERS {
                for m in 0..MIGRATE_TYPES {
                    sum += (self.model.free_list_len(z, o, m) as u64) << o;
                }
            }
        }
        sum
    }

    fn walk(&self, zone: usize, order: usize, mt: usize) -> Vec<u64> {
        let mut v = Vec::new();
        self.model
            .walk_free_list(zone, order, mt, |pfn| {
                v.push(pfn);
                Ok(())
            })
            .expect("walk");
        v
    }
}

// ---------------------------------------------------------------------------
// 1. The smallest-fit core: the split OBJECT state.
// ---------------------------------------------------------------------------

#[test]
fn smallest_fit_expand_object_state() {
    // 16 MiB = 4096 pages → four order-10 MOVABLE blocks (0, 1024,
    // 2048, 3072) after the boot free.
    let mut fx = boot(&[(0, 16 << 20)], &[]);
    let freed = fx.free_all();
    assert_eq!(freed, 4096);
    assert_eq!(fx.sum_listed(), 4096);
    assert_eq!(fx.model.zones[ZONE_DMA].nr_free_pages, 4096);

    let p = fx
        .model
        .rmqueue_smallest(ZONE_DMA, 0, MIGRATE_MOVABLE)
        .expect("rmqueue")
        .expect("a block");
    assert_eq!(p, 0, "the order-10 head is the list head");

    // The ALLOCATED block: buddy cleared + private 0 (the __del legs).
    let pg = fx.model.memmap.page(p).unwrap();
    assert!(!pg.is_buddy(), "the allocated head is no longer buddy");
    assert_eq!(pg.page_private(), 0, "the __del private=0 leg");

    // The expand cascade: upper halves with the ORDER state, HEAD
    // inserted: o9 [512], o8 [256], o7 [128], ... o0 [1].
    for high in 0..10usize {
        let half = 1u64 << high;
        assert_eq!(
            fx.walk(ZONE_DMA, high, MIGRATE_MOVABLE as usize),
            vec![half],
            "order-{high} list after the cascade"
        );
        let hp = fx.model.memmap.page(half).unwrap();
        assert!(hp.is_buddy(), "the order-{high} upper half is buddy");
        assert_eq!(hp.page_private(), high as u64, "set_buddy_order");
    }
    // The other three order-10 blocks untouched.
    assert_eq!(
        fx.walk(ZONE_DMA, 10, MIGRATE_MOVABLE as usize),
        vec![1024, 2048, 3072]
    );

    // The accounting legs: one order-0 block out.
    assert_eq!(fx.model.zones[ZONE_DMA].nr_free_pages, 4095);
    assert_eq!(fx.sum_listed(), 4095);

    // Second alloc: the order-0 HEAD (pfn 1) — no expand (high == low).
    let p = fx
        .model
        .rmqueue_smallest(ZONE_DMA, 0, MIGRATE_MOVABLE)
        .expect("rmqueue")
        .expect("the o0 split half");
    assert_eq!(p, 1);
    assert!(fx.walk(ZONE_DMA, 0, MIGRATE_MOVABLE as usize).is_empty());
    let pg = fx.model.memmap.page(1).unwrap();
    assert!(!pg.is_buddy());
    assert_eq!(fx.model.zones[ZONE_DMA].nr_free_pages, 4094);
}

#[test]
fn mt_isolation() {
    let mut fx = boot(&[(0, 16 << 20)], &[]);
    fx.free_all();
    // UNMOVABLE smallest-fit: every list is MOVABLE → None, lists
    // untouched.
    let p = fx
        .model
        .rmqueue_smallest(ZONE_DMA, 0, MIGRATE_UNMOVABLE)
        .expect("rmqueue");
    assert_eq!(p, None);
    assert_eq!(fx.sum_listed(), 4096);
}

// ---------------------------------------------------------------------------
// 2. The FULL claim (current_order >= pageblock_order).
// ---------------------------------------------------------------------------

#[test]
fn claim_full_order9() {
    let mut fx = boot(&[(0, 16 << 20)], &[]);
    fx.free_all();
    // order-9 UNMOVABLE request (gfp 0 → mt UNMOVABLE): the smallest
    // misses (all MOVABLE) → the claim FULL (order 10 head >= pageblock
    // 9): the o10 M head 0 is del'd, the two pageblocks flip U, the
    // upper half (512, o9) lands on the U list.
    let ac = fx.model.prepare_alloc_context(0); // gfp 0: mt U, zone NORMAL.
    assert_eq!(ac.migratetype, MIGRATE_UNMOVABLE);
    let p = fx
        .model
        .get_page_from_freelist(0, &fx.zonelist(), 9, 0, &ac)
        .expect("chain")
        .expect("the FULL claim");
    assert_eq!(p, 0);
    // The pageblock flip covers BOTH blocks of the order-10 range.
    assert_eq!(fx.model.pageblock_mt_at(0), MIGRATE_UNMOVABLE);
    assert_eq!(fx.model.pageblock_mt_at(512), MIGRATE_UNMOVABLE);
    assert_eq!(fx.model.pageblock_mt_at(1024), MIGRATE_MOVABLE, "untouched");
    // The expand (high 10 → low 9): ONE upper half on the START mt.
    assert_eq!(
        fx.walk(ZONE_DMA, 9, MIGRATE_UNMOVABLE as usize),
        vec![512],
        "the FULL claim's expand half on the U list"
    );
    assert_eq!(
        fx.walk(ZONE_DMA, 10, MIGRATE_MOVABLE as usize),
        vec![1024, 2048, 3072]
    );
    // Accounting: -1024 (the accounted del) + 512 (the expand) = the
    // 512 consumed.
    assert_eq!(fx.model.zones[ZONE_DMA].nr_free_pages, 4096 - 512);
    assert_eq!(fx.sum_listed(), 4096 - 512);
}

// ---------------------------------------------------------------------------
// 3. The PARTIAL claim: the whole-block move + the flip.
// ---------------------------------------------------------------------------

#[test]
fn claim_partial_moves_block_and_allocs() {
    // 8 MiB keeps mobility ENABLED (2048 present >= 512 * 3).
    let mut fx = boot(&[(0, 8 << 20)], &[]);
    // Synthetic: 512 order-0 MOVABLE blocks over pageblock 0 (the map
    // coherence convention writes the pageblocks at seed time).
    for pfn in 0..512u64 {
        fx.model
            .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_MOVABLE as usize, pfn)
            .expect("seed");
    }
    assert_eq!(fx.model.zones[ZONE_DMA].nr_free_pages, 512);

    let ac = fx.model.prepare_alloc_context(0);
    let p = fx
        .model
        .get_page_from_freelist(0, &fx.zonelist(), 0, 0, &ac)
        .expect("chain")
        .expect("the PARTIAL claim (512 free >= 256)");
    assert_eq!(p, 0, "the moved U list keeps the walk order (tail inserts)");

    // The whole pageblock flipped to UNMOVABLE; every block MOVED (the
    // list_move_tail links) to the U lists.
    assert_eq!(fx.model.pageblock_mt_at(0), MIGRATE_UNMOVABLE);
    assert!(fx.walk(ZONE_DMA, 0, MIGRATE_MOVABLE as usize).is_empty());
    let u0 = fx.walk(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize);
    assert_eq!(u0.len(), 511);
    assert_eq!(u0[0], 1, "the head was consumed, the order is kept");

    // move_to_free_list is account-neutral on NR_FREE_PAGES; only the
    // alloc takes one.
    assert_eq!(fx.model.zones[ZONE_DMA].nr_free_pages, 511);

    // Link-level move fidelity: every moved page carries U-head links
    // (a stale M-list link would poison-collide or miswalk). Spot the
    // adjacency on the U list.
    let head_key = {
        // &free_list[U] head address — via the walk's own consistency:
        // the head's next is the first page.
        let first = fx.model.memmap.page(1).unwrap();
        first.prev != 0
    };
    assert!(head_key, "the moved block has live list links");
}

// ---------------------------------------------------------------------------
// 4. The claim threshold FAIL → the steal (no flip).
// ---------------------------------------------------------------------------

#[test]
fn claim_threshold_fail_falls_to_steal() {
    let mut fx = boot(&[(0, 8 << 20)], &[]);
    // One order-4 MOVABLE block (16 free pages) in pageblock 2
    // (pfn 1024): 16 < 256 and alike (block MOVABLE, start U:
    // 512 - 16 = 496)... the START type decides: an UNMOVABLE start
    // over a MOVABLE block computes alike = 512 - (16 + 0) = 496 >=
    // 256 → the claim MOVES. To pin the THRESHOLD-FAIL leg the request
    // is MOVABLE (alike = movable = 0 → 16 < 256 → fail).
    fx.model
        .oracle_seed_buddy_block(ZONE_DMA, 4, MIGRATE_MOVABLE as usize, 1024)
        .expect("seed");
    let ac = fx.model.prepare_alloc_context(8); // gfp 8 → MOVABLE.
    assert_eq!(ac.migratetype, MIGRATE_MOVABLE);
    let p = fx
        .model
        .get_page_from_freelist(8, &fx.zonelist(), 4, 0, &ac)
        .expect("chain")
        .expect("the steal after the threshold fail");
    assert_eq!(p, 1024);
    // The steal does NOT flip the pageblock and does NOT move lists:
    // the block was del'd + split on ITS mt (MOVABLE), and the order-4
    // request consumed it entirely (high == low → no halves).
    assert_eq!(fx.model.pageblock_mt_at(1024), MIGRATE_MOVABLE, "no flip");
    assert!(fx.walk(ZONE_DMA, 4, MIGRATE_MOVABLE as usize).is_empty());
    // seed +16; the steal consumes the whole order-4 block.
    assert_eq!(fx.model.zones[ZONE_DMA].nr_free_pages, 0);
}

// ---------------------------------------------------------------------------
// 5. The ALLOC_NOFRAGMENT gate.
// ---------------------------------------------------------------------------

#[test]
fn nofragment_gate_returns_none() {
    let mut fx = boot(&[(0, 8 << 20)], &[]);
    fx.model
        .oracle_seed_buddy_block(ZONE_DMA, 4, MIGRATE_RECLAIMABLE as usize, 1024)
        .expect("seed");
    // order-0 UNMOVABLE + ALLOC_NOFRAGMENT: the claim min_order gate
    // (9) scans only orders >= 9 (empty); the steal is skipped.
    let ac = fx.model.prepare_alloc_context(0);
    let p = fx
        .model
        .get_page_from_freelist(0, &fx.zonelist(), 0, ALLOC_NOFRAGMENT, &ac)
        .expect("chain");
    assert_eq!(p, None, "the NOFRAGMENT gate returns NULL");
    // The lists are untouched.
    assert_eq!(
        fx.walk(ZONE_DMA, 4, MIGRATE_RECLAIMABLE as usize),
        vec![1024]
    );
    assert_eq!(fx.model.zones[ZONE_DMA].nr_free_pages, 16);
}

// ---------------------------------------------------------------------------
// 6. The PageLRU divergence: marks MET → the claim moves; no marks →
//    the steal (the A11/A12 pattern on the OBJECT state).
// ---------------------------------------------------------------------------

fn lru_pair(apply_marks: bool) -> (u64, Vec<u64>, Vec<u64>, u8) {
    let mut fx = boot(&[(0, 8 << 20)], &[]);
    // Two order-4 UNMOVABLE blocks at pfns 0 and 16 (pageblock 0
    // mapped UNMOVABLE by the seed convention); order-4 MOVABLE
    // request: the fallback is UNMOVABLE; order >= 4 makes the claim
    // attempt (should_try_claim via the pageblock_order/2 leg).
    fx.model
        .oracle_seed_buddy_block(ZONE_DMA, 4, MIGRATE_UNMOVABLE as usize, 0)
        .expect("seed 0");
    fx.model
        .oracle_seed_buddy_block(ZONE_DMA, 4, MIGRATE_UNMOVABLE as usize, 16)
        .expect("seed 16");
    if apply_marks {
        for pfn in 32..272u64 {
            fx.model.mark_page_lru(pfn).expect("mark");
        }
    }
    let ac = fx.model.prepare_alloc_context(8); // MOVABLE.
    let p = fx
        .model
        .get_page_from_freelist(8, &fx.zonelist(), 4, 0, &ac)
        .expect("chain")
        .expect("the MOVABLE order-4 alloc");
    (
        p,
        fx.walk(ZONE_DMA, 4, MIGRATE_MOVABLE as usize),
        fx.walk(ZONE_DMA, 4, MIGRATE_UNMOVABLE as usize),
        fx.model.pageblock_mt_at(0),
    )
}

#[test]
fn lru_marks_met_the_threshold_moves_the_block() {
    // free 32 + alike (MOVABLE start: movable = 240) = 272 >= 256 →
    // the PARTIAL claim: BOTH U blocks move to the M list, the
    // pageblock flips MOVABLE, the head (pfn 0) is consumed.
    let (p, m_list, u_list, mt) = lru_pair(true);
    assert_eq!(p, 0);
    assert_eq!(m_list, vec![16], "the moved block lands on the M list");
    assert!(u_list.is_empty(), "the UNMOVABLE o4 list drained");
    assert_eq!(mt, MIGRATE_MOVABLE, "the pageblock flipped");
}

#[test]
fn lru_marks_absent_falls_to_steal() {
    // free 32 + alike (movable = 0) = 32 < 256 → the claim fails →
    // the STEAL takes the U-list head, NO flip, NO move.
    let (p, m_list, u_list, mt) = lru_pair(false);
    assert_eq!(p, 0);
    assert!(m_list.is_empty(), "no move happened");
    assert_eq!(u_list, vec![16], "the survivor stays on the U list");
    assert_eq!(mt, MIGRATE_UNMOVABLE, "no flip");
}

// ---------------------------------------------------------------------------
// 7. The zonelist walk + the gfp decode.
// ---------------------------------------------------------------------------

#[test]
fn zonelist_walk_prefers_the_highest_zone() {
    // DMA [0, 16 MiB), DMA32 [16 MiB, 32 MiB).
    let mut fx = boot(&[(0, 32 << 20)], &[]);
    fx.free_all();
    let ac = fx.model.prepare_alloc_context(4); // __GFP_DMA32.
    assert_eq!(ac.highest_zoneidx, ZONE_DMA32);
    let p = fx
        .model
        .get_page_from_freelist(4, &fx.zonelist(), 0, 0, &ac)
        .expect("chain")
        .expect("some");
    assert_eq!(
        fx.model.memmap.page(p).unwrap().zonenum(),
        ZONE_DMA32 as u64,
        "DMA32 first"
    );

    // __GFP_DMA caps at DMA: the DMA32 pages stay untouched — the
    // zone filter (idx > highest_zoneidx skip) works on the OBJECT
    // model.
    let ac = fx.model.prepare_alloc_context(1); // __GFP_DMA.
    assert_eq!(ac.highest_zoneidx, ZONE_DMA);
    let p = fx
        .model
        .get_page_from_freelist(1, &fx.zonelist(), 0, 0, &ac)
        .expect("chain")
        .expect("some");
    assert_eq!(fx.model.memmap.page(p).unwrap().zonenum(), ZONE_DMA as u64);
}

#[test]
fn gfp_zone_table() {
    let fx = boot(&[(0, 8 << 20)], &[]);
    assert_eq!(fx.model.gfp_zone(0), buddy::ZONE_NORMAL);
    assert_eq!(fx.model.gfp_zone(1), buddy::ZONE_DMA);
    assert_eq!(fx.model.gfp_zone(2), buddy::ZONE_NORMAL);
    assert_eq!(fx.model.gfp_zone(4), buddy::ZONE_DMA32);
    assert_eq!(fx.model.gfp_zone(8), buddy::ZONE_NORMAL);
    assert_eq!(fx.model.gfp_zone(9), buddy::ZONE_DMA);
    assert_eq!(fx.model.gfp_zone(10), buddy::ZONE_MOVABLE);
    assert_eq!(fx.model.gfp_zone(12), buddy::ZONE_DMA32);
    assert_eq!(fx.model.gfp_migratetype(0), MIGRATE_UNMOVABLE);
    assert_eq!(fx.model.gfp_migratetype(8), MIGRATE_MOVABLE);
    assert_eq!(fx.model.gfp_migratetype(16), MIGRATE_RECLAIMABLE);
}

#[test]
fn exhausted_returns_none() {
    let mut fx = boot(&[(0, 8 << 20)], &[]);
    // No seed, no free: every list is empty.
    let ac = fx.model.prepare_alloc_context(0);
    let zl: Vec<usize> = (0..MAX_NR_ZONES)
        .rev()
        .filter(|&z| fx.zone_present[z] != 0)
        .collect();
    let p = fx
        .model
        .get_page_from_freelist(0, &zl, 0, 0, &ac)
        .expect("chain");
    assert_eq!(p, None);
}

// ---------------------------------------------------------------------------
// 8. The fail-loud seeding/marking guards.
// ---------------------------------------------------------------------------

#[test]
fn seed_and_mark_guards() {
    let mut fx = boot(&[(0, 8 << 20)], &[(1 << 20, 4096)]); // pfn 256 reserved
    fx.model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_MOVABLE as usize, 0)
        .expect("seed");

    // Double listing.
    assert!(matches!(
        fx.model
            .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_MOVABLE as usize, 0),
        Err(BuddyObjError::SeedListed { pfn: 0 })
    ));
    // Reserved hole.
    assert!(matches!(
        fx.model
            .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_MOVABLE as usize, 256),
        Err(BuddyObjError::SeedReserved { pfn: 256 })
    ));
    // Misaligned (order-1 at an odd pfn).
    assert!(matches!(
        fx.model
            .oracle_seed_buddy_block(ZONE_DMA, 1, MIGRATE_MOVABLE as usize, 1),
        Err(BuddyObjError::MisalignedFree { pfn: 1, order: 1 })
    ));
    // Outside the zone span.
    assert!(matches!(
        fx.model
            .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_MOVABLE as usize, 999999),
        Err(BuddyObjError::PfnOutOfRange { .. }) | Err(BuddyObjError::BadRange { .. })
    ));
    // Order range.
    assert!(matches!(
        fx.model
            .oracle_seed_buddy_block(ZONE_DMA, 11, MIGRATE_MOVABLE as usize, 0),
        Err(BuddyObjError::OrderRange { order: 11 })
    ));

    // The X-mark guards: reserved, buddy, duplicate.
    assert!(matches!(
        fx.model.mark_page_lru(256),
        Err(BuddyObjError::MarkOnReserved { pfn: 256 })
    ));
    assert!(matches!(
        fx.model.mark_page_lru(0),
        Err(BuddyObjError::MarkOnBuddy { pfn: 0 })
    ));
    fx.model.mark_page_lru(100).expect("mark");
    assert!(matches!(
        fx.model.mark_page_lru(100),
        Err(BuddyObjError::MarkLruDup { pfn: 100 })
    ));
    // The mark is REAL state: the flag + the page_type stay NONE.
    let pg = fx.model.memmap.page(100).unwrap();
    assert_eq!(pg.flags & PG_LRU, PG_LRU);
    assert_eq!(pg.page_type, buddy::PAGE_TYPE_NONE);
}

// ---------------------------------------------------------------------------
// 9. F.4b: the runtime free chain (the pcp era) — alloc/free interactions.
// ---------------------------------------------------------------------------

#[test]
fn alloc_free_realloc_merge_round_trip() {
    // Synthetic: four order-2 MOVABLE blocks at 0, 4, 8, 12.
    let mut fx = boot(&[(0, 8 << 20)], &[]);
    for p in [0u64, 4, 8, 12] {
        fx.model
            .oracle_seed_buddy_block(ZONE_DMA, 2, MIGRATE_MOVABLE as usize, p)
            .expect("seed");
    }
    assert_eq!(fx.model.zones[ZONE_DMA].nr_free_pages, 16);

    // Q1: order-0 MOVABLE — smallest hits the o2 list: cascade
    // o1 [2], o0 [1], alloc 0.
    let p = fx
        .model
        .rmqueue_smallest(ZONE_DMA, 0, MIGRATE_MOVABLE)
        .expect("rmqueue")
        .expect("some");
    assert_eq!(p, 0);
    assert_eq!(fx.walk(ZONE_DMA, 1, MIGRATE_MOVABLE as usize), vec![2]);
    assert_eq!(fx.walk(ZONE_DMA, 0, MIGRATE_MOVABLE as usize), vec![1]);

    // W1: free_page(0, 0) — the pcp pass-through (commit -> drain(1)
    // -> free_one_page): the merge runs UNBOUNDED (C merges while a
    // same-order buddy exists, up to MAX_PAGE_ORDER): 0+1 -> o1, +2
    // -> o2, and the o2 BUDDY 4 is free too -> o3 block 0; the o3
    // buddy 8 is an order-2 block (not order-3) -> insert o3 [0].
    fx.model.free_page(0, 0).expect("free");
    assert_eq!(fx.walk(ZONE_DMA, 3, MIGRATE_MOVABLE as usize), vec![0]);
    assert_eq!(
        fx.walk(ZONE_DMA, 2, MIGRATE_MOVABLE as usize),
        vec![8, 12],
        "0 and 4 merged into the o3 block"
    );
    assert!(fx.walk(ZONE_DMA, 1, MIGRATE_MOVABLE as usize).is_empty());
    assert!(fx.walk(ZONE_DMA, 0, MIGRATE_MOVABLE as usize).is_empty());
    assert_eq!(fx.model.zones[ZONE_DMA].nr_free_pages, 16);
    // The P-state (the B1 pin): count/lens drain to 0; free_count 1.
    assert_eq!(fx.model.pcp.count, 0);
    assert_eq!(fx.model.pcp.free_count, 1);

    // Q2: the FULL rmqueue dispatch (the pcp-allowed order-0 path —
    // `rmqueue_smallest` alone would skip the pcp leg): the buddy
    // smallest-fit takes the o2 head (8 — the o3 [0] is larger) and
    // the alloc-side `pcp->free_count >>= 1` (:3418) runs → 0.
    let p = fx
        .model
        .rmqueue(ZONE_DMA, 0, 0, MIGRATE_MOVABLE)
        .expect("rmqueue")
        .expect("some");
    assert_eq!(p, 8, "the order-2 head is the smallest fit");
    assert_eq!(fx.model.pcp.free_count, 0, "the :3418 halving");

    // W2: free(8, 0) — merges 9, 10 into o2 8, the free buddy 12
    // into o3 8, and the FREE ORDER-3 BLOCK 0 into the order-4 block
    // 0 (the merge crosses the old block boundaries — the frozen
    // loop). free_count += 1 → 1 (the B1 ledger: 1, 0, 1).
    fx.model.free_page(8, 0).expect("free 2");
    assert_eq!(fx.model.pcp.free_count, 1);
    assert_eq!(fx.walk(ZONE_DMA, 4, MIGRATE_MOVABLE as usize), vec![0]);
    assert!(fx.walk(ZONE_DMA, 3, MIGRATE_MOVABLE as usize).is_empty());
    assert!(fx.walk(ZONE_DMA, 2, MIGRATE_MOVABLE as usize).is_empty());
    assert_eq!(fx.model.zones[ZONE_DMA].nr_free_pages, 16);
    assert_eq!(fx.sum_listed(), 16);
}

#[test]
fn free_high_order_bypasses_pcp() {
    // The order > PAGE_ALLOC_COSTLY_ORDER direct path (the B4 pin):
    // the pcp state stays ALL ZERO (no commit).
    let mut fx = boot(&[(0, 8 << 20)], &[]);
    fx.model
        .oracle_seed_buddy_block(ZONE_DMA, 4, MIGRATE_MOVABLE as usize, 16)
        .expect("seed");
    let p = fx
        .model
        .rmqueue_smallest(ZONE_DMA, 4, MIGRATE_MOVABLE)
        .expect("rmqueue")
        .expect("some");
    assert_eq!(p, 16);
    fx.model.free_page(16, 4).expect("direct free");
    assert_eq!(fx.model.pcp.count, 0);
    assert_eq!(fx.model.pcp.free_count, 0, "the direct path skips the pcp");
    assert_eq!(fx.walk(ZONE_DMA, 4, MIGRATE_MOVABLE as usize), vec![16]);
}

#[test]
fn free_clears_the_real_lru_flag() {
    // The prepare's CHECK_AT_PREP mask covers PG_lru — the object
    // clears the REAL flag (the count model's lru_marked bookkeeping
    // parameter is unnecessary here).
    let mut fx = boot(&[(0, 8 << 20)], &[]);
    fx.model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_MOVABLE as usize, 64)
        .expect("seed");
    let p = fx
        .model
        .rmqueue_smallest(ZONE_DMA, 0, MIGRATE_MOVABLE)
        .expect("rmqueue")
        .expect("some");
    assert_eq!(p, 64);
    fx.model.mark_page_lru(64).expect("mark"); // the consumer's LRU add
    assert_eq!(fx.model.memmap.page(64).unwrap().flags & PG_LRU, PG_LRU);
    fx.model.free_page(64, 0).expect("free");
    assert_eq!(
        fx.model.memmap.page(64).unwrap().flags & PG_LRU,
        0,
        "the prepare's real flag reset"
    );
    assert!(
        fx.model.memmap.page(64).unwrap().is_buddy(),
        "back on the list"
    );
}

#[test]
fn double_free_guard() {
    let mut fx = boot(&[(0, 8 << 20)], &[]);
    fx.model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_MOVABLE as usize, 8)
        .expect("seed");
    assert!(matches!(
        fx.model.free_page(8, 0),
        Err(BuddyObjError::FreeOnFreePage { pfn: 8 })
    ));
}
