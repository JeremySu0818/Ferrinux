// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13c.1 — the slab-allocation-core pins (design §3.13). The
//! expected values are HAND-DERIVED from the frozen baseline
//! (v7.3.9 `d88db0afbbce`): `mm/slub.c` (allocate_slab :3447-3505,
//! alloc_slab_page :3339-3364, alloc_from_new_slab :4484-4529,
//! __free_slab :3522-3537, build_slab_freelist :3699-3722,
//! get_freelist_nofreeze :4448-4465, account/unaccount_slab
//! :3419-3444, inc_slabs_node :1711-1717), `mm/slab.h` (slab_address
//! :193, cache_vmstat_idx :854, SLAB_ALLOC_* :21-28),
//! `mm/slab_common.c` (the partial list ADD_TO_HEAD). The buddy
//! interaction uses the seeded host model (the M-B.11d-d TEST_CAP 64
//! pattern).

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA, ZONE_DMA32,
};
use memblock::RegionList;
use slub::cache::{KmemCache, SLAB_RECLAIM_ACCOUNT};
use slub::geometry::{KmemCacheOrderObjects, OO_SHIFT};
use slub::gfp;
use slub::slab::{
    alloc_flags_allow_spinning, alloc_from_new_slab, alloc_slab_page, allocate_slab,
    build_slab_freelist, free_slab, object_address, object_index, slab_address, CacheRegistry,
    NodeLists, SlabAlloc, SlabError, SlabObjIter, SlabTable, SlabVmstat, CACHE_CAP,
    MAX_OBJS_PER_SLAB, NODE_LIST_CAP, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT, SLAB_ALLOC_NOLOCK,
    SLAB_CAP,
};

/// The host-test buddy instantiation (F.4d: the OBJECT model — the
/// runtime-owner re-anchor; see the fixture below for the layout.
/// The count model's TEST_CAP list-capacity concept is GONE: the
/// object lists are intrusive (unbounded — the oracle's unbounded
/// FIFO shape becomes the SAME shape, no mirror cap to size).
type Model = BuddyObjModel<'static>;

/// Synthetic stable zone-base identity address (the count-fixture
/// convention — links are address-compared, never dereferenced; the
/// arena blocks are REAL — leaked-heap sparse).
const ZONE_BASE: u64 = 0x3000_0000_0000;
const PMD_ALIGN: u64 = 2 << 20;

/// The sparse host backing (the buddy dump-fixture pattern,
/// DELIBERATELY duplicated per test file — witness independence).
/// The page byte window (M-B.22): the slab bytes ARE the buddy page
/// blocks, keyed by address (docs/design/backing-owned-pages.md). The
/// window is leaked zeroed host RAM over the fixture span (the
/// `sparse_backing` caller-pinned pattern) — every pfn this fixture
/// can seed or allocate lands inside it; a miss fail-louds as
/// `SlabError::BackingOutOfRange`.
fn page_window() -> buddy::PageData<'static> {
    buddy::PageData::new(0, Box::leak(vec![0u8; 16 << 20].into_boxed_slice()))
}

fn sparse_backing(memory: &RegionList) -> SectionTable<'static> {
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
    // SAFETY (test): leaked buffer, sized `need + 2 MiB`; the roots
    // slice and the bump cursor regions are disjoint; base is
    // 2 MiB-aligned.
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

/// The fixture zone's list (head-first — the real intrusive walk).
fn list_pfns(m: &Model, zone: usize, order: usize, mt: usize) -> Vec<u64> {
    let mut v = Vec::new();
    m.walk_free_list(zone, order, mt, |pfn| {
        v.push(pfn);
        Ok(())
    })
    .unwrap();
    v
}

/// The exact (order, objects) pack (the x field — oo_make derives the
/// objects from a SIZE; the pins want exact counts).
fn oo(order: u32, objects: u32) -> KmemCacheOrderObjects {
    KmemCacheOrderObjects {
        x: (order << OO_SHIFT) + objects,
    }
}

/// A test cache (the explicit geometry fields — the creation paths
/// compute these; the pins set them directly).
fn test_cache(
    name: &'static str,
    object_size: u32,
    stride: u32,
    flags: u32,
    allocflags: u32,
    oo: KmemCacheOrderObjects,
    min: KmemCacheOrderObjects,
) -> KmemCache {
    let mut c = KmemCache::new_zero();
    c.name = name;
    c.object_size = object_size;
    c.size = stride;
    c.flags = flags;
    c.allocflags = allocflags;
    c.oo = oo;
    c.min = min;
    c
}

/// The seeded model (F.4d: the object model over a 256 MiB layout —
/// ZONE_DMA [0, 0x1000) + ZONE_DMA32 [0x1000, 0x10000); the mobility
/// gate FALSE (present 65536 >= 3072). Seeds route by pfn (the
/// `seed_zone` helper).
fn seeded_model() -> Model {
    let mut memory = RegionList::new();
    memory.add(0, 256 << 20).unwrap();
    let spans = zone_spans(&memory, 0x10000);
    let arena = PageArena::new(sparse_backing(&memory));
    let mut m = BuddyObjModel::new(ZONE_BASE, arena, page_window(), &spans, false);
    m.memmap_init(&memory, 0x10000).unwrap();
    m.memmap_init_reserved_pages(&RegionList::new(), 0x10000)
        .unwrap();
    m
}

/// The fixture zone of a pfn (the two-zone layout).
fn seed_zone(pfn: u64) -> usize {
    if pfn < 0x1000 {
        ZONE_DMA
    } else {
        ZONE_DMA32
    }
}

/// The fixture zonelist (the populated zones DESCENDING — the payload
/// convention).
const ZONELIST: [usize; 2] = [ZONE_DMA32, ZONE_DMA];

// ===========================================================================
// A1: the object addressing (slab_address + the object layout).
// ===========================================================================

#[test]
fn a1_object_addressing() {
    // slab_address (slab.h:193 — folio_address): base_pfn << PAGE_SHIFT.
    // 0x100 << 12 = 0x100000 (2^20).
    assert_eq!(slab_address(0x100), 0x100000);
    assert_eq!(slab_address(0), 0);
    assert_eq!(slab_address(1), 0x1000);
    // The object layout (next_slab_obj — start + pos * size).
    assert_eq!(object_address(0x100, 64, 0), 0x100000);
    assert_eq!(object_address(0x100, 64, 5), 0x100140); // +320
    assert_eq!(object_address(0x100, 256, 3), 0x100300); // +768
                                                         // The inverse (object_index — the free-side conversion).
    assert_eq!(object_index(0x100, 64, 0x100140).unwrap(), 5);
    assert_eq!(object_index(0x100, 64, 0x100000).unwrap(), 0);
    // Fail-loud: below the base / not stride-aligned.
    assert_eq!(
        object_index(0x100, 64, 0xFFFFF),
        Err(SlabError::ObjectOutOfRange(0xFFFFF))
    );
    assert_eq!(
        object_index(0x100, 64, 0x100141),
        Err(SlabError::ObjectOutOfRange(0x100141))
    );
}

// ===========================================================================
// S1-S3: the side table (insert/find/remove + the freelist ops + the
// address lookup).
// ===========================================================================

#[test]
fn s1_slab_table() {
    let mut t = SlabTable::new();
    let mut win = page_window();
    let i0 = t.insert(&mut win, 0x100, 0, 0, 16, 64, 32).unwrap();
    let i1 = t.insert(&mut win, 0x200, 1, 2, 8, 64, 32).unwrap();
    assert_eq!((i0, i1), (0, 1));
    assert_eq!(t.len(), 2);
    assert_eq!(t.find_by_pfn(0x200).unwrap(), i1);
    assert_eq!(t.find_by_pfn(0x300), Err(SlabError::SlabNotFound(0x300)));
    // The duplicate-pfn invariant.
    assert_eq!(
        t.insert(&mut win, 0x100, 0, 0, 16, 64, 32),
        Err(SlabError::DuplicatePfn(0x100))
    );
    // The objects bound (MAX_OBJS_PER_SLAB — fail-loud).
    assert_eq!(
        t.insert(&mut win, 0x300, 0, 0, MAX_OBJS_PER_SLAB as u32 + 1, 8, 0),
        Err(SlabError::ObjectsOverflow(MAX_OBJS_PER_SLAB as u32 + 1))
    );
    // The bound itself is accepted.
    assert!(t
        .insert(&mut win, 0x300, 0, 0, MAX_OBJS_PER_SLAB as u32, 8, 0)
        .is_ok());
    // remove → the tombstone; the slot is reused.
    t.remove(&mut win, i0).unwrap();
    assert_eq!(t.len(), 2); // 0x200 + 0x300 remain
    assert_eq!(t.slots_used(), 3); // the high-water (slots 0,1,2)
    let i3 = t.insert(&mut win, 0x400, 0, 0, 4, 64, 32).unwrap();
    assert_eq!(i3, i0, "the tombstone slot 0 is reused");
    // The capacity: SLAB_CAP distinct pfns, then overflow.
    let mut t2 = SlabTable::new();
    let mut win = page_window();
    for i in 0..SLAB_CAP {
        t2.insert(&mut win, i as u64 * 0x10, 0, 0, 1, 8, 0).unwrap();
    }
    assert_eq!(
        t2.insert(&mut win, 0xFE0, 0, 0, 1, 8, 0),
        Err(SlabError::SlabTableOverflow)
    );
}

#[test]
fn s2_freelist_ops() {
    let mut t = SlabTable::new();
    let mut win = page_window();
    let i = t.insert(&mut win, 0x100, 0, 0, 16, 64, 32).unwrap();
    // set/get_freepointer (index space — the baseline writes at
    // object + s->offset).
    t.set_freepointer(&mut win, i, 3, 7).unwrap();
    assert_eq!(t.get_freepointer(&win, i, 3).unwrap(), 7);
    // The bound (obj >= objects → fail-loud).
    assert_eq!(
        t.get_freepointer(&win, i, 16),
        Err(SlabError::ObjectIndexOutOfRange(16))
    );
    // The head get/set.
    t.set_freelist_head(i, 3).unwrap();
    assert_eq!(t.freelist_head(i).unwrap(), 3);
    // freelist_detach (get_freelist_nofreeze — slub.c:4448: the whole
    // chain detaches; new.inuse = objects; count = objects - inuse).
    t.set_inuse(i, 4).unwrap();
    let (head, count) = t.freelist_detach(i).unwrap();
    assert_eq!(head, 3);
    assert_eq!(count, 12, "16 - 4");
    assert_eq!(t.freelist_head(i).unwrap(), -1, "the head NULLed");
    assert_eq!(t.entry(i).unwrap().inuse, 16, "inuse = objects");
}

#[test]
fn s3_find_by_addr() {
    let mut t = SlabTable::new();
    let mut win = page_window();
    // order 2 → 4 pages: pfns 0x100..0x103.
    t.insert(&mut win, 0x100, 0, 2, 8, 64, 32).unwrap();
    // The addresses within the range.
    assert_eq!(t.find_by_addr(slab_address(0x100)).unwrap(), 0);
    assert_eq!(t.find_by_addr(slab_address(0x102) + 64).unwrap(), 0);
    assert_eq!(t.find_by_addr(slab_address(0x103) + 4095).unwrap(), 0);
    // Outside the range.
    let outside = slab_address(0x104);
    assert_eq!(
        t.find_by_addr(outside),
        Err(SlabError::SlabNotFound(outside))
    );
    let below = slab_address(0xFF);
    assert_eq!(t.find_by_addr(below), Err(SlabError::SlabNotFound(below)));
}

// ===========================================================================
// R1: the cache registry. N1: the node lists. V1: the vmstat.
// ===========================================================================

#[test]
fn r1_cache_registry() {
    let mut reg = CacheRegistry::new();
    let mut a = KmemCache::new_zero();
    a.name = "a";
    let mut b = KmemCache::new_zero();
    b.name = "b";
    let id0 = reg.insert(a).unwrap();
    let id1 = reg.insert(b).unwrap();
    assert_eq!((id0, id1), (0, 1));
    assert_eq!(reg.len(), 2);
    assert_eq!(reg.get(id1).unwrap().name, "b");
    // The bad id (fail-loud).
    match reg.get(2) {
        Err(SlabError::CacheIdOutOfRange(2)) => {}
        other => panic!("unexpected get(2): {other:?}"),
    }
    // The capacity.
    for i in 2..CACHE_CAP {
        let mut c = KmemCache::new_zero();
        c.name = "x";
        reg.insert(c).unwrap_or_else(|e| panic!("slot {i}: {e:?}"));
    }
    let c = KmemCache::new_zero();
    assert_eq!(
        reg.insert(c),
        Err(SlabError::CacheRegistryOverflow),
        "the registry is at CACHE_CAP"
    );
}

#[test]
fn n1_node_lists() {
    let mut lists = NodeLists::new();
    // ADD_TO_HEAD (slub_common.c add_partial — the head insertion).
    lists.add_partial(10).unwrap();
    lists.add_partial(20).unwrap();
    lists.add_partial(30).unwrap();
    assert_eq!(lists.partial_len(), 3);
    assert_eq!(
        lists.partial_at(0).unwrap(),
        30,
        "the head = the most recent"
    );
    assert_eq!(lists.partial_at(1).unwrap(), 20);
    assert_eq!(lists.partial_at(2).unwrap(), 10);
    // The removal (list_del).
    lists.remove_partial(20).unwrap();
    assert_eq!(lists.partial_len(), 2);
    assert_eq!(lists.partial_at(0).unwrap(), 30);
    assert_eq!(lists.partial_at(1).unwrap(), 10);
    assert_eq!(lists.remove_partial(99), Err(SlabError::SlabNotFound(99)));
    // The counters (inc_slabs_node — slub.c:1711).
    lists.inc_slabs(16);
    lists.inc_slabs(8);
    assert_eq!(lists.nr_slabs, 2);
    assert_eq!(lists.total_objects, 24);
    lists.dec_slabs(8);
    assert_eq!(lists.nr_slabs, 1);
    assert_eq!(lists.total_objects, 16);
    // The capacity.
    let mut l2 = NodeLists::new();
    for i in 0..NODE_LIST_CAP {
        l2.add_partial(i as u64).unwrap();
    }
    assert_eq!(
        l2.add_partial(NODE_LIST_CAP as u64),
        Err(SlabError::NodeListOverflow)
    );
}

#[test]
fn v1_slab_vmstat() {
    let mut vm = SlabVmstat::default();
    let normal = test_cache("n", 64, 64, 0, gfp::GFP_COMP, oo(0, 64), oo(0, 64));
    let reclaim = test_cache(
        "r",
        64,
        64,
        SLAB_RECLAIM_ACCOUNT,
        gfp::GFP_COMP | gfp::GFP_RECLAIMABLE,
        oo(0, 64),
        oo(0, 64),
    );
    // account (cache_vmstat_idx — slab.h:854: RECLAIM_ACCOUNT →
    // RECLAIMABLE_B; else UNRECLAIMABLE_B; the delta PAGE_SIZE << order).
    vm.account(&normal, 2); // +16384 unreclaimable
    vm.account(&reclaim, 0); // +4096 reclaimable
    assert_eq!(vm.unreclaimable_b, 16384);
    assert_eq!(vm.reclaimable_b, 4096);
    // unaccount (the minus).
    vm.unaccount(&normal, 2);
    vm.unaccount(&reclaim, 0);
    assert_eq!(vm.unreclaimable_b, 0);
    assert_eq!(vm.reclaimable_b, 0);
}

// ===========================================================================
// AL1-AL3: allocate_slab (the gfp composition + the buddy interaction +
// the order fallback + the exhaustion).
// ===========================================================================

#[test]
fn al1_allocate_slab_exact_order() {
    let mut model = seeded_model();
    // Seed ONE o2 block @100 (Normal, mt 0 UNMOVABLE).
    model
        .oracle_seed_buddy_block(ZONE_DMA, 2, MIGRATE_UNMOVABLE as usize, 100)
        .unwrap();
    let mut table = SlabTable::new();
    let mut vmstat = SlabVmstat::default();
    // A NORMAL-cache shape: allocflags GFP_COMP; oo (2, 8); min (0, 64).
    let s = test_cache("t", 2048, 2048, 0, gfp::GFP_COMP, oo(2, 8), oo(0, 64));
    let zonelist = [ZONE_DMA];
    let alloc = allocate_slab(
        &mut model,
        &mut table,
        &mut vmstat,
        0, // cache_id
        &s,
        0, // gfp (the caller — no bits)
        gfp::GFP_ALLOWED_MASK_BOOT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
        &zonelist,
    )
    .unwrap()
    .expect("the o2 block is seeded");
    // The gfp composition: flags = (0 & BOOT_MASK) | GFP_COMP = 0x40000;
    // alloc_gfp = (0x40000 | NOWARN | NORETRY) & ~NOFAIL = 0x52000;
    // DIRECT_RECLAIM (0x400) clear → the NOMEMALLOC/RECLAIM branch
    // never fires. The decode: mt (0x52000 & 0x18)>>3 = 0; zone
    // gfp_zone(0x52000 & 0xF = 0) = ZONE_NORMAL.
    assert_eq!(
        alloc,
        SlabAlloc {
            base_pfn: 100,
            order: 2,
            objects: 8
        }
    );
    // The side-table entry (counters = 0 → inuse 0/frozen false;
    // objects = oo_objects(oo) = 8; the order = the oo order).
    let e = table.entry(table.find_by_pfn(100).unwrap()).unwrap();
    assert_eq!(e.cache_id, 0);
    assert_eq!(e.order, 2);
    assert_eq!(e.objects, 8);
    assert_eq!(e.inuse, 0);
    assert!(!e.frozen);
    assert!(!e.on_partial);
    // account_slab: unreclaimable += PAGE_SIZE << 2 = 16384.
    assert_eq!(vmstat.unreclaimable_b, 16384);
    assert_eq!(vmstat.reclaimable_b, 0);
}

#[test]
fn al2_allocate_slab_order_fallback() {
    let mut model = seeded_model();
    // Seed ONLY o0 blocks (200, 201) — the o2 oo can't be satisfied.
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 200)
        .unwrap();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 201)
        .unwrap();
    let mut table = SlabTable::new();
    let mut vmstat = SlabVmstat::default();
    // The min is (0, 2): `oo_make(0, 2048)` — 64 objects of stride
    // 2048 cannot fit one page, so the earlier (0, 64) min was a
    // geometry calculate_sizes could never produce; the backing
    // geometry check now rejects it.
    let s = test_cache("t", 2048, 2048, 0, gfp::GFP_COMP, oo(2, 8), oo(0, 2));
    let zonelist = [ZONE_DMA];
    // The oo (order 2) attempt fails (no o2+ block) → the min-order
    // fallback (oo = s->min = (0, 2); alloc_gfp = flags — the COMPOSED
    // flags, not the NOWARN/NORETRY version; the decode identical —
    // the NOWARN/NORETRY bits don't affect the mt/zone decode or the
    // boot-time walk).
    let alloc = allocate_slab(
        &mut model,
        &mut table,
        &mut vmstat,
        0,
        &s,
        0,
        gfp::GFP_ALLOWED_MASK_BOOT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
        &zonelist,
    )
    .unwrap()
    .expect("the min-order fallback succeeds");
    // The o0 head = 200 (the oracle-seed TAIL-insert order — 200
    // then 201: the list = [200, 201]; the rmqueue head = 200).
    assert_eq!(
        alloc,
        SlabAlloc {
            base_pfn: 200,
            order: 0,
            objects: 2
        }
    );
    let e = table.entry(table.find_by_pfn(200).unwrap()).unwrap();
    assert_eq!(e.order, 0, "the min order");
    assert_eq!(e.objects, 2, "the min objects");
    // account: unreclaimable += PAGE_SIZE << 0 = 4096.
    assert_eq!(vmstat.unreclaimable_b, 4096);
}

#[test]
fn al3_allocate_slab_exhausted() {
    let mut model = seeded_model();
    // NOTHING seeded — both attempts fail.
    let mut table = SlabTable::new();
    let mut vmstat = SlabVmstat::default();
    let s = test_cache("t", 64, 64, 0, gfp::GFP_COMP, oo(0, 64), oo(0, 64));
    let zonelist = [ZONE_DMA];
    let alloc = allocate_slab(
        &mut model,
        &mut table,
        &mut vmstat,
        0,
        &s,
        0,
        gfp::GFP_ALLOWED_MASK_BOOT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
        &zonelist,
    )
    .unwrap();
    assert_eq!(alloc, None, "both the oo and the min attempts fail");
    assert_eq!(table.len(), 0);
    assert_eq!(vmstat.unreclaimable_b, 0, "no account on failure");
}

// ===========================================================================
// F1-F2: the iterator + the freelist build + alloc_from_new_slab.
// ===========================================================================

#[test]
fn f1_iter_and_freelist_build() {
    let mut table = SlabTable::new();
    let mut win = page_window();
    let base = 0x500u64;
    let idx = table.insert(&mut win, base, 0, 0, 16, 64, 32).unwrap(); // objects 16
    let stride = 64u32;
    let mut iter = SlabObjIter::new();
    // The sequential indices (next_slab_obj — pos++ * size).
    assert_eq!(iter.next_index(), 0);
    assert_eq!(iter.next_index(), 1);
    // The address form (the iterator position advances).
    assert_eq!(
        iter.next_address(base, stride),
        object_address(base, stride, 2)
    );
    assert_eq!(iter.pos(), 3);
    // The build after inuse = 3 (the iterator shared — its position is
    // the inuse count after the takes): the chain 3→4→...→15→NULL.
    table.set_inuse(idx, 3).unwrap();
    build_slab_freelist(&mut table, &mut win, idx, &mut iter, 3, None).unwrap();
    assert_eq!(
        table.freelist_head(idx).unwrap(),
        3,
        "the first free object"
    );
    for i in 3..15 {
        assert_eq!(
            table.get_freepointer(&win, idx, i).unwrap(),
            (i + 1) as i32,
            "obj {i} → obj {}",
            i + 1
        );
    }
    assert_eq!(
        table.get_freepointer(&win, idx, 15).unwrap(),
        -1,
        "the tail NULL"
    );
    // The nr == 0 shape (inuse == objects → the head NULL, no chain).
    let idx2 = table.insert(&mut win, 0x600, 0, 0, 4, 64, 32).unwrap();
    table.set_inuse(idx2, 4).unwrap();
    let mut iter2 = SlabObjIter::new();
    build_slab_freelist(&mut table, &mut win, idx2, &mut iter2, 4, None).unwrap();
    assert_eq!(table.freelist_head(idx2).unwrap(), -1);
}

#[test]
fn f2_alloc_from_new_slab() {
    let mut table = SlabTable::new();
    let mut win = page_window();
    let mut lists = NodeLists::new();
    let base = 0x700u64;
    table.insert(&mut win, base, 0, 0, 16, 64, 32).unwrap();
    let s = test_cache("t", 64, 64, 0, gfp::GFP_COMP, oo(0, 16), oo(0, 16));

    // count = 1 (the slow-path shape — ___slab_alloc's single object).
    let mut out = [0u64; 16];
    let n = alloc_from_new_slab(&mut table, &mut win, &mut lists, &s, base, &mut out, 1).unwrap();
    assert_eq!(n, 1);
    assert_eq!(out[0], slab_address(base), "object 0 at the slab base");
    let idx = table.find_by_pfn(base).unwrap();
    assert_eq!(table.entry(idx).unwrap().inuse, 1);
    // The chain 1→2→...→15→NULL.
    assert_eq!(table.freelist_head(idx).unwrap(), 1);
    assert_eq!(table.get_freepointer(&win, idx, 14).unwrap(), 15);
    assert_eq!(table.get_freepointer(&win, idx, 15).unwrap(), -1);
    // The partial add (count < objects → needs_add_partial).
    assert!(table.entry(idx).unwrap().on_partial);
    assert_eq!(lists.partial_len(), 1);
    assert_eq!(lists.partial_at(0).unwrap(), base);
    // The counters (inc_slabs_node).
    assert_eq!(lists.nr_slabs, 1);
    assert_eq!(lists.total_objects, 16);

    // The FULL take (count >= objects → NOT partial; the head NULL).
    let base2 = 0x800u64;
    table.insert(&mut win, base2, 0, 0, 16, 64, 32).unwrap();
    let mut out2 = [0u64; 16];
    let n2 =
        alloc_from_new_slab(&mut table, &mut win, &mut lists, &s, base2, &mut out2, 16).unwrap();
    assert_eq!(n2, 16);
    assert_eq!(out2[15], object_address(base2, 64, 15));
    let idx2 = table.find_by_pfn(base2).unwrap();
    assert_eq!(table.entry(idx2).unwrap().inuse, 16);
    assert_eq!(table.freelist_head(idx2).unwrap(), -1, "nr = 0 → NULL");
    assert!(!table.entry(idx2).unwrap().on_partial, "full → not partial");
    assert_eq!(lists.partial_len(), 1, "only the first slab");
    assert_eq!(lists.nr_slabs, 2);
    assert_eq!(lists.total_objects, 32);

    // The clamp (count > objects → count = objects).
    let base3 = 0x900u64;
    table.insert(&mut win, base3, 0, 0, 8, 64, 32).unwrap();
    let mut out3 = [0u64; 8];
    let n3 =
        alloc_from_new_slab(&mut table, &mut win, &mut lists, &s, base3, &mut out3, 20).unwrap();
    assert_eq!(n3, 8, "clamped to objects");
    let idx3 = table.find_by_pfn(base3).unwrap();
    assert_eq!(table.entry(idx3).unwrap().inuse, 8);
    assert!(!table.entry(idx3).unwrap().on_partial);
}

// ===========================================================================
// FR1: free_slab (__free_slab — the buddy return + the unaccount + the
// entry clear; the W-convention lru_marked = false).
// ===========================================================================

#[test]
fn fr1_free_slab() {
    let mut model = seeded_model();
    // Seed ONE o0 block @300 (Normal, mt 0) + the pageblock mt.
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 300)
        .unwrap();
    let mut table = SlabTable::new();
    let mut vmstat = SlabVmstat::default();
    let lists = NodeLists::new();
    let s = test_cache("t", 64, 64, 0, gfp::GFP_COMP, oo(0, 64), oo(0, 64));
    let zonelist = [ZONE_DMA];

    // Allocate the slab (o0 exact).
    let alloc = allocate_slab(
        &mut model,
        &mut table,
        &mut vmstat,
        0,
        &s,
        0,
        gfp::GFP_ALLOWED_MASK_BOOT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
        &zonelist,
    )
    .unwrap()
    .expect("the o0 block is seeded");
    assert_eq!(alloc.base_pfn, 300);
    assert_eq!(alloc.order, 0);
    assert_eq!(vmstat.unreclaimable_b, 4096, "accounted");

    // Free the slab (__free_slab — the buddy return).
    free_slab(&mut model, &mut table, &mut vmstat, &s, 300).unwrap();

    // The block returned to the buddy (the o0 Normal mt-0 list — the
    // boot pageset drains the commit immediately — the M-B.12d
    // structural bound); the pcp empty.
    assert_eq!(
        list_pfns(&model, ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize),
        vec![300]
    );
    assert_eq!(model.pcp.count, 0, "the pcp drained");
    // The side-table entry cleared (the tombstone).
    assert_eq!(table.len(), 0);
    assert_eq!(table.find_by_pfn(300), Err(SlabError::SlabNotFound(300)));
    // The vmstat net-zero (unaccounted).
    assert_eq!(vmstat.unreclaimable_b, 0);
    assert_eq!(vmstat.reclaimable_b, 0);
    let _ = lists; // (the free path's list removal is c.3 — __slab_free)
}

// ===========================================================================
// X1: the alloc-flags helper + the alloc_slab_page branch record.
// ===========================================================================

#[test]
fn x1_alloc_flags_and_page_branch() {
    // alloc_flags_allow_spinning (slab.h:38 — !(flags & NOLOCK)).
    assert!(alloc_flags_allow_spinning(SLAB_ALLOC_DEFAULT));
    assert!(!alloc_flags_allow_spinning(SLAB_ALLOC_NOLOCK));

    // alloc_slab_page — the canonical branch (allow_spin, NUMA_NO_NODE):
    // the gfp decode + the zonelist walk. Seed an o1 block; request o1.
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(seed_zone(0x4010), 1, MIGRATE_UNMOVABLE as usize, 0x4010)
        .unwrap();
    let o1 = oo(1, 32);
    let page = alloc_slab_page(
        &mut model,
        &ZONELIST,
        gfp::GFP_COMP, // the allocflags base (mt/zone decode: bits ≥ 4)
        NUMA_NO_NODE,
        &o1,
        true,
    )
    .unwrap();
    assert_eq!(page, Some(0x4010), "the DMA32 o1 block");

    // The node boundary (fail-loud outside NUMA_NO_NODE/0 — single node).
    let o0 = oo(0, 64);
    assert_eq!(
        alloc_slab_page(&mut model, &[ZONE_DMA], 0, 7, &o0, true),
        Err(SlabError::UnexpectedNode(7))
    );
    // node 0 accepted (single-node equivalent — the walk runs).
    let _ = alloc_slab_page(&mut model, &[ZONE_DMA], 0, 0, &o0, true).unwrap();
}

// ===========================================================================
// BK1-BK4: the writable backing — a real consumer writes, reads, frees
// and reuses slab storage; failure unwinds; preflights leave state.
// ===========================================================================

#[test]
fn nl1_node_list_lock_irqsave() {
    let mut lists = NodeLists::new();
    // Normal mutation acquires/releases the list lock.
    lists.add_partial(10).unwrap();
    assert!(!lists.list_lock.held);
    assert!(lists.irq_enabled);
    assert_eq!(lists.partial_len(), 1);
    // Held lock: mutation fails loud, state unchanged.
    let saved = lists.lock_irqsave().unwrap();
    assert!(saved);
    assert!(!lists.irq_enabled, "interrupts disabled");
    assert_eq!(lists.add_partial(20), Err(SlabError::LocalLockContended));
    assert_eq!(lists.partial_len(), 1);
    assert_eq!(lists.remove_partial(10), Err(SlabError::LocalLockContended));
    lists.unlock_irqrestore(saved).unwrap();
    assert!(lists.irq_enabled);
    assert_eq!(lists.preempt_depth, 0);
    // After release, mutation proceeds.
    lists.remove_partial(10).unwrap();
    assert_eq!(lists.partial_len(), 0);
    // Unlocking an unheld lock fails loud.
    assert_eq!(
        lists.unlock_irqrestore(true),
        Err(SlabError::LocalUnlockUnheld)
    );
}

/// A ctor that stamps a magic word and a counter byte over the
/// object payload (the observable effect of `setup_object`).
fn magic_ctor(obj: &mut [u8]) {
    obj[0..8].copy_from_slice(&0xC70C_1234_5678_9ABCu64.to_le_bytes());
    obj[8] = 0x42;
}

#[test]
fn ctor_runs_over_fresh_slab_objects() {
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 310)
        .unwrap();
    let mut table = SlabTable::new();
    let mut vmstat = SlabVmstat::default();
    let mut lists = NodeLists::new();
    let mut s = test_cache("ctor", 64, 64, 0, gfp::GFP_COMP, oo(0, 16), oo(0, 16));
    s.offset = 32;
    s.ctor = Some(magic_ctor);
    let alloc = allocate_slab(
        &mut model,
        &mut table,
        &mut vmstat,
        0,
        &s,
        0,
        gfp::GFP_ALLOWED_MASK_BOOT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
        &ZONELIST,
    )
    .unwrap()
    .expect("seeded");
    let mut out = [0u64; 2];
    assert_eq!(
        alloc_from_new_slab(
            &mut table,
            &mut model.page_data,
            &mut lists,
            &s,
            alloc.base_pfn,
            &mut out,
            2
        )
        .unwrap(),
        2
    );
    // The taken objects carry the ctor stamp.
    for addr in out {
        let mut buf = [0u8; 16];
        table.read_into(&model.page_data, addr, &mut buf).unwrap();
        assert_eq!(
            u64::from_le_bytes(buf[0..8].try_into().unwrap()),
            0xC70C_1234_5678_9ABCu64
        );
        assert_eq!(buf[8], 0x42);
    }
    // The freelist objects were ctor'd too (next_slab_obj runs
    // setup_object for them), and their freepointer at +32 is
    // still the chain link.
    let mut buf = [0u8; 8];
    table
        .read_into(
            &model.page_data,
            object_address(alloc.base_pfn, 64, 2),
            &mut buf,
        )
        .unwrap();
    assert_eq!(u64::from_le_bytes(buf), 0xC70C_1234_5678_9ABCu64);
    let idx = table.find_by_pfn(alloc.base_pfn).unwrap();
    assert_eq!(table.get_freepointer(&model.page_data, idx, 2).unwrap(), 3);
}

/// A ctor overwriting the WHOLE stride (its own freepointer slot
/// included). Upstream runs each object's ctor inside
/// `next_slab_obj` and writes the chain link AFTER it
/// (`build_slab_freelist` — slub.c:3702-3722), so a ctor can never
/// clobber a freelist link.
fn clobber_ctor(obj: &mut [u8]) {
    obj.iter_mut().for_each(|b| *b = 0xA5);
}

#[test]
fn ctor_cannot_clobber_a_later_written_freepointer() {
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 311)
        .unwrap();
    let mut table = SlabTable::new();
    let mut vmstat = SlabVmstat::default();
    let mut lists = NodeLists::new();
    let mut s = test_cache("ctor-clob", 64, 64, 0, gfp::GFP_COMP, oo(0, 16), oo(0, 16));
    // The chain link lives inside the ctor's pattern span.
    s.offset = 8;
    s.ctor = Some(clobber_ctor);
    let alloc = allocate_slab(
        &mut model,
        &mut table,
        &mut vmstat,
        0,
        &s,
        0,
        gfp::GFP_ALLOWED_MASK_BOOT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
        &ZONELIST,
    )
    .unwrap()
    .expect("seeded");
    let mut out = [0u64; 2];
    assert_eq!(
        alloc_from_new_slab(
            &mut table,
            &mut model.page_data,
            &mut lists,
            &s,
            alloc.base_pfn,
            &mut out,
            2
        )
        .unwrap(),
        2
    );
    let idx = table.find_by_pfn(alloc.base_pfn).unwrap();
    // The chain survived every freelist object's ctor:
    // head 2 → 3 → … → 15 → NULL (slub.c:3711-3721).
    assert_eq!(table.freelist_head(idx).unwrap(), 2);
    for o in 2..15u32 {
        assert_eq!(
            table.get_freepointer(&model.page_data, idx, o).unwrap(),
            (o + 1) as i32
        );
    }
    assert_eq!(
        table.get_freepointer(&model.page_data, idx, 15).unwrap(),
        -1
    );
    // The ctor really ran on the freelist objects (the pattern is
    // outside the link slot).
    let mut buf = [0u8; 8];
    table
        .read_into(
            &model.page_data,
            object_address(alloc.base_pfn, 64, 2),
            &mut buf,
        )
        .unwrap();
    assert!(
        buf.iter().all(|&b| b == 0xA5),
        "object 2's bytes 0..8 carry the ctor pattern"
    );
}

#[test]
fn ctor_above_4k_scratch_runs_in_place() {
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 1, MIGRATE_UNMOVABLE as usize, 312)
        .unwrap();
    let mut table = SlabTable::new();
    let mut vmstat = SlabVmstat::default();
    let mut lists = NodeLists::new();
    let mut s = test_cache("ctor-big", 4480, 4480, 0, gfp::GFP_COMP, oo(1, 1), oo(1, 1));
    s.ctor = Some(clobber_ctor);
    let alloc = allocate_slab(
        &mut model,
        &mut table,
        &mut vmstat,
        0,
        &s,
        0,
        gfp::GFP_ALLOWED_MASK_BOOT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
        &ZONELIST,
    )
    .unwrap()
    .expect("seeded order-1");
    let mut out = [0u64; 1];
    // Upstream `setup_object` calls `s->ctor(object)` on the object
    // directly (slub.c:2800-2803) — no size bound exists.
    assert_eq!(
        alloc_from_new_slab(
            &mut table,
            &mut model.page_data,
            &mut lists,
            &s,
            alloc.base_pfn,
            &mut out,
            1
        )
        .unwrap(),
        1,
        "a >4096-byte object's ctor runs"
    );
    let mut buf = [0u8; 16];
    table.read_into(&model.page_data, out[0], &mut buf).unwrap();
    assert!(buf.iter().all(|&b| b == 0xA5), "the ctor ran in place");
}

#[test]
fn bk1_write_read_and_recycle_backing() {
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 300)
        .unwrap();
    let mut table = SlabTable::new();
    let mut vmstat = SlabVmstat::default();
    let mut lists = NodeLists::new();
    let mut s = test_cache("t", 64, 64, 0, gfp::GFP_COMP, oo(0, 16), oo(0, 16));
    s.offset = 32; // the calculate_sizes middle placement for a 64-byte object
    let alloc = allocate_slab(
        &mut model,
        &mut table,
        &mut vmstat,
        0,
        &s,
        0,
        gfp::GFP_ALLOWED_MASK_BOOT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
        &ZONELIST,
    )
    .unwrap()
    .expect("seeded");
    assert_eq!(alloc.base_pfn, 300);
    assert_eq!(table.backing_len_of(0).unwrap(), 4096);

    let mut out = [0u64; 1];
    assert_eq!(
        alloc_from_new_slab(
            &mut table,
            &mut model.page_data,
            &mut lists,
            &s,
            300,
            &mut out,
            1
        )
        .unwrap(),
        1
    );
    assert_eq!(out[0], slab_address(300));
    // The freelist chain lives in the backing at object + s->offset
    // (32): obj1's slot holds obj2's address, the tail holds NULL.
    let mut fp = [0u8; 8];
    table
        .read_into(&model.page_data, object_address(300, 64, 1) + 32, &mut fp)
        .unwrap();
    assert_eq!(
        u64::from_le_bytes(fp),
        object_address(300, 64, 2),
        "freepointer stored as an address in object memory"
    );
    table
        .read_into(&model.page_data, object_address(300, 64, 15) + 32, &mut fp)
        .unwrap();
    assert_eq!(u64::from_le_bytes(fp), 0, "tail NULL");

    // The consumer writes a full 64-byte object (including the
    // freepointer-offset area, which is payload once allocated) and
    // reads it back byte-exact.
    let pattern: Vec<u8> = (0..64u8).map(|i| 0xA0 + i).collect();
    table
        .write_bytes(&mut model.page_data, out[0], &pattern)
        .unwrap();
    let mut got = [0u8; 64];
    table.read_into(&model.page_data, out[0], &mut got).unwrap();
    assert_eq!(got.as_slice(), pattern.as_slice());
    // The neighbour free object was not disturbed.
    assert_eq!(table.get_freepointer(&model.page_data, 0, 1).unwrap(), 2);

    // Out-of-range writes are atomic: the last byte is untouched.
    assert_eq!(
        table.write_bytes(&mut model.page_data, slab_address(300) + 4095, &[1, 2]),
        Err(SlabError::BackingOutOfRange(slab_address(300) + 4095, 2))
    );
    let mut last = [0u8; 1];
    table
        .read_into(&model.page_data, slab_address(300) + 4095, &mut last)
        .unwrap();
    assert_eq!(
        last[0], 0,
        "fresh backing zero; failed write changed nothing"
    );
    assert_eq!(
        table.write_bytes(&mut model.page_data, slab_address(301), &[1]),
        Err(SlabError::SlabNotFound(slab_address(301)))
    );

    // Free the slab: backing released, buddy page returned, vmstat net-zero.
    free_slab(&mut model, &mut table, &mut vmstat, &s, 300).unwrap();
    assert_eq!(table.len(), 0);
    assert!(!table.is_backed(out[0]));
    assert_eq!(vmstat.unreclaimable_b, 0);
    assert_eq!(
        list_pfns(&model, ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize),
        vec![300]
    );

    // Recycle: the same pfn is re-backed, a new pattern reads back,
    // and the freelist is rebuilt in the fresh backing.
    let alloc2 = allocate_slab(
        &mut model,
        &mut table,
        &mut vmstat,
        0,
        &s,
        0,
        gfp::GFP_ALLOWED_MASK_BOOT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
        &ZONELIST,
    )
    .unwrap()
    .expect("the freed page is reusable");
    assert_eq!(alloc2.base_pfn, 300);
    let mut out2 = [0u64; 1];
    assert_eq!(
        alloc_from_new_slab(
            &mut table,
            &mut model.page_data,
            &mut lists,
            &s,
            300,
            &mut out2,
            1
        )
        .unwrap(),
        1
    );
    let pattern2: Vec<u8> = (0..64u8).map(|i| 0x50 + i).collect();
    table
        .write_bytes(&mut model.page_data, out2[0], &pattern2)
        .unwrap();
    let mut got2 = [0u8; 64];
    table
        .read_into(&model.page_data, out2[0], &mut got2)
        .unwrap();
    assert_eq!(got2.as_slice(), pattern2.as_slice());
    assert_ne!(got2[0], 0xA0, "the previous occupant's bytes are gone");
    assert_eq!(table.get_freepointer(&model.page_data, 0, 14).unwrap(), 15);
    assert_eq!(table.get_freepointer(&model.page_data, 0, 15).unwrap(), -1);
}

#[test]
fn bk2_allocate_failure_unwinds() {
    // Geometry overflow: the buddy page is allocated, insert rejects
    // (64 x 2048 does not fit one page), and the page is returned.
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 400)
        .unwrap();
    let mut table = SlabTable::new();
    let mut vmstat = SlabVmstat::default();
    let bad = test_cache("t", 2048, 2048, 0, gfp::GFP_COMP, oo(0, 64), oo(0, 64));
    assert_eq!(
        allocate_slab(
            &mut model,
            &mut table,
            &mut vmstat,
            0,
            &bad,
            0,
            gfp::GFP_ALLOWED_MASK_BOOT,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE,
            &ZONELIST
        ),
        Err(SlabError::BackingGeometryOverflow(0, 64, 2048))
    );
    assert_eq!(table.len(), 0);
    assert_eq!(vmstat.unreclaimable_b, 0);
    assert_eq!(
        list_pfns(&model, ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize),
        vec![400],
        "the buddy page was returned, not leaked"
    );

    // Beyond the page window's managed span: the buddy allocates,
    // insert's coverage preflight rejects, and the page is returned
    // (the retired chunk pool enforced an order bound BEFORE the
    // buddy; the window is address-keyed, so the miss can only be
    // discovered at the block's own address — the B1 design,
    // docs/design/backing-owned-pages.md §2). The ZONE_DMA32 seed
    // at pfn 0x1000 puts the block past the 16 MiB fixture window.
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA32, 0, MIGRATE_UNMOVABLE as usize, 0x1000)
        .unwrap();
    let mut table = SlabTable::new();
    let mut vmstat = SlabVmstat::default();
    let s = test_cache("t", 64, 64, 0, gfp::GFP_COMP, oo(0, 64), oo(0, 64));
    assert_eq!(
        allocate_slab(
            &mut model,
            &mut table,
            &mut vmstat,
            0,
            &s,
            0,
            gfp::GFP_ALLOWED_MASK_BOOT,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE,
            &[ZONE_DMA32]
        ),
        Err(SlabError::BackingOutOfRange(slab_address(0x1000), 4096))
    );
    assert_eq!(table.len(), 0);
    assert_eq!(vmstat.unreclaimable_b, 0);
    assert_eq!(
        list_pfns(&model, ZONE_DMA32, 0, MIGRATE_UNMOVABLE as usize),
        vec![0x1000],
        "the out-of-window page was returned, not leaked"
    );
}

#[test]
fn bk3_alloc_from_new_slab_preflights() {
    let mut table = SlabTable::new();
    let mut win = page_window();
    let mut lists = NodeLists::new();
    let base = 0x700u64;
    let idx = table.insert(&mut win, base, 0, 0, 16, 64, 32).unwrap();
    let s = test_cache("t", 64, 64, 0, gfp::GFP_COMP, oo(0, 16), oo(0, 16));

    // Short output buffer: rejected before inuse/freelist mutation.
    let mut out = [0u64; 1];
    assert_eq!(
        alloc_from_new_slab(&mut table, &mut win, &mut lists, &s, base, &mut out, 2),
        Err(SlabError::OutputBufferTooSmall(1, 2))
    );
    assert_eq!(table.entry(idx).unwrap().inuse, 0);
    assert_eq!(table.freelist_head(idx).unwrap(), -1);

    // Full partial list: rejected before any mutation.
    for i in 0..NODE_LIST_CAP {
        lists.add_partial(0x9000 + i as u64).unwrap();
    }
    let mut out2 = [0u64; 16];
    assert_eq!(
        alloc_from_new_slab(&mut table, &mut win, &mut lists, &s, base, &mut out2, 1),
        Err(SlabError::NodeListOverflow)
    );
    assert_eq!(table.entry(idx).unwrap().inuse, 0);
    assert_eq!(table.freelist_head(idx).unwrap(), -1);
    assert!(!table.entry(idx).unwrap().on_partial);
}

#[test]
fn bk4_window_coverage_and_slot_recycle() {
    // The retired pin (chunk-pool exhaustion) dies with the pool:
    // an insert is bounded by the side-table slots (s1) and the
    // page window's coverage — there is no per-slab byte budget
    // (the B1 design, docs/design/backing-owned-pages.md §2).
    let mut t = SlabTable::new();
    let mut win = page_window();
    // 16 order-3 slabs — the old pool's full 128-chunk claim — are
    // unremarkable now.
    for i in 0..16u64 {
        t.insert(&mut win, i * 0x10, 0, 3, 1, 8, 0).unwrap();
    }
    assert_eq!(t.len(), 16, "no chunk pool — the slots are the budget");
    // Beyond the window's managed span (the 16 MiB fixture covers
    // the pfns below 4096): fail loud, no entry consumed.
    assert_eq!(
        t.insert(&mut win, 0x2000, 0, 0, 1, 8, 0),
        Err(SlabError::BackingOutOfRange(slab_address(0x2000), 4096))
    );
    assert_eq!(t.len(), 16, "the refused insert left no entry");
    // A released slot recycles for the next insert (insert
    // zero-fills the page block's bytes — bk1 pins the recycled
    // byte state).
    let slot = t.find_by_pfn(0x10).unwrap();
    t.remove(&mut win, slot).unwrap();
    let i = t.insert(&mut win, 0x10, 0, 0, 1, 8, 0).unwrap();
    assert_eq!(i, slot, "the tombstone slot is reused");
}
