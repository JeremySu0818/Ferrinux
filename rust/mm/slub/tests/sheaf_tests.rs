// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13c.2 — the sheaf-layer + alloc-path pins (design §3.13). The
//! expected values are HAND-DERIVED from the frozen baseline
//! (v7.3.9 `d88db0afbbce`): `mm/slub.c` (init_percpu_sheaves :7804-
//! 7840, __alloc_empty_sheaf :2808-2831, alloc_empty_sheaf :2833-2841,
//! refill_sheaf :2874-2899, __refill_objects_node :7361-7430,
//! refill_objects :7494-7527, get_partial_node_bulk :3820-3887,
//! get_from_partial_node :3890-3949, get_from_partial :4031-4045,
//! alloc_from_pcs :4833-4881, __pcs_replace_empty_main :4720-4832,
//! new_slab :3509-3519, ___slab_alloc :4539-4608, slab_alloc_node
//! :4975-5003, kmem_cache_alloc :5005-5019, build_detached_freelist
//! :7248-7310, __slab_free :5801-5905, __slab_try_return_freelist
//! :5764-5799, __kmem_cache_free_bulk :7312-7330, sheaf_flush_unused
//! :2984-2993, the barn helpers :3142-3256, min_partial :8858-8862),
//! `mm/slab.h` (cache_has_sheaves :302-306, slab_want_init_on_alloc
//! :903-913), `mm/slab_common.c` (__do_kmalloc_node :5475-5499),
//! `mm/slab.h` (kmalloc_slab :431-449, kmalloc_type :753-785),
//! `mm/internal.h` (GFP_RECLAIM_MASK :146-149, GFP_CONSTRAINT_MASK
//! :155, GFP_SLAB_BUG_MASK :158), slub.c:2082-2085
//! (OBJCGS_CLEAR_MASK). The buddy interaction uses the seeded host
//! model (the M-B.11d-d TEST_CAP 64 pattern).

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA, ZONE_DMA32,
};
use memblock::RegionList;
use slub::cache::{calculate_min_partial, KmemCache, SLAB_KMALLOC};
use slub::geometry::{KmemCacheOrderObjects, OO_SHIFT};
use slub::gfp;
use slub::kmalloc::KmallocCacheType;
use slub::sheaf::{
    __alloc_empty_sheaf, __kmem_cache_free_bulk, __pcs_replace_empty_main, __slab_free,
    __slab_try_return_freelist, alloc_from_pcs, build_detached_freelist, free_empty_sheaf,
    get_from_partial, get_from_partial_node, init_percpu_sheaves, kmalloc_charge,
    kmalloc_index_decode, kmalloc_objs, kmalloc_type_decode, kmem_cache_alloc, new_slab,
    refill_sheaf, sheaf_flush_unused, size_mul, Barn, DetachedFreelist, SlubState,
    GFP_CONSTRAINT_MASK, GFP_KERNEL, GFP_NOWAIT, GFP_RECLAIM_MASK, GFP_SLAB_BUG_MASK,
    NR_POSSIBLE_CPUS, OBJCGS_CLEAR_MASK, SHEAF_BOOTSTRAP, SHEAF_CAP, SHEAF_NONE, SHEAF_POOL_CAP,
};
use slub::slab::{
    alloc_from_new_slab, object_address, SlabError, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT,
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

/// The exact (order, objects) pack (the c.1 pin pattern).
fn oo(order: u32, objects: u32) -> KmemCacheOrderObjects {
    KmemCacheOrderObjects {
        x: (order << OO_SHIFT) + objects,
    }
}

/// A test cache (the c.1 test_cache pattern + the min_partial
/// computation — slub.c:8861-8862).
#[allow(clippy::too_many_arguments)]
fn test_cache(
    name: &'static str,
    object_size: u32,
    stride: u32,
    flags: u32,
    allocflags: u32,
    oo: KmemCacheOrderObjects,
    min: KmemCacheOrderObjects,
    sheaf_capacity: u32,
) -> KmemCache {
    let mut c = KmemCache::new_zero();
    c.name = name;
    c.object_size = object_size;
    c.size = stride;
    c.flags = flags;
    c.allocflags = allocflags;
    c.oo = oo;
    c.min = min;
    c.sheaf_capacity = sheaf_capacity;
    c.min_partial = calculate_min_partial(stride);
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

/// Seed n o0 blocks (mt 0) at the base pfn (the FR1/AL1 pattern —
/// the seed chronological order = the alloc order; the object seed
/// covers list + flags + map; every base in this file is < 4096 —
/// the ZONE_DMA span).
fn seed_blocks(model: &mut Model, base: u64, n: usize) {
    for i in 0..n {
        model
            .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, base + i as u64)
            .unwrap();
    }
}

/// The standard A/B pair: A = the sheafed cache (object 64, capacity
/// 4 — the sheaf charging size = 32 + 4*8 = 64 → kmalloc-64); B = the
/// kmalloc-64 cache (the charging target — SLAB_KMALLOC, capacity 0 →
/// the bootstrap sheaf). The map: Normal[6] = B. Returns (A_id, B_id).
fn setup_ab(state: &mut SlubState) -> (u32, u32) {
    let a = state
        .registry
        .insert(test_cache(
            "sheaf-a",
            64,
            64,
            0,
            gfp::GFP_COMP,
            oo(0, 64),
            oo(0, 64),
            4,
        ))
        .unwrap();
    let b = state
        .registry
        .insert(test_cache(
            "kmalloc-64",
            64,
            64,
            SLAB_KMALLOC,
            gfp::GFP_COMP,
            oo(0, 64),
            oo(0, 64),
            0,
        ))
        .unwrap();
    state.kmalloc_maps.caches[KmallocCacheType::Normal as usize][6] = b;
    (a, b)
}

/// The take wrapper (the c.1 alloc_from_new_slab with the state
/// plumbing — cache_id + the state's lists).
fn take_from_slab(
    state: &mut SlubState,
    pages: &mut buddy::PageData<'_>,
    cache_id: u32,
    base_pfn: u64,
    out: &mut [u64],
    count: u32,
) {
    let s = *state.registry.get(cache_id).unwrap();
    alloc_from_new_slab(
        &mut state.table,
        pages,
        &mut state.node_lists[cache_id as usize],
        &s,
        base_pfn,
        out,
        count,
    )
    .unwrap();
}

// ===========================================================================
// SH1: the sheaf pool + the barn mechanics.
// ===========================================================================

#[test]
fn sh1_sheaf_pool_and_barn() {
    // The pool: sequential slot allocation; the zero-init (the
    // __GFP_ZERO charging → zero by construction); the release; the
    // stale-id guard; the capacity bound; the pool overflow.
    let mut pool = slub::sheaf::SheafPool::new();
    let s0 = pool.alloc(7, 60).unwrap();
    let s1 = pool.alloc(8, 28).unwrap();
    assert_eq!(s0, 0, "the first slot");
    assert_eq!(s1, 1, "the sequential slot");
    let sheaf = pool.get(s0).unwrap();
    assert_eq!(sheaf.cache_id, 7);
    assert_eq!(sheaf.capacity, 60);
    assert_eq!(sheaf.size, 0, "zero-init (the __GFP_ZERO charging)");
    // The release + the stale guard.
    pool.release(s0).unwrap();
    assert_eq!(pool.get(s0), Err(SlabError::SheafIdInvalid(s0)));
    // The sentinels are never pool slots.
    assert_eq!(
        pool.get(SHEAF_NONE),
        Err(SlabError::SheafIdInvalid(SHEAF_NONE))
    );
    assert_eq!(
        pool.get(SHEAF_BOOTSTRAP),
        Err(SlabError::SheafIdInvalid(SHEAF_BOOTSTRAP))
    );
    // The capacity bound (fail-loud).
    assert_eq!(
        pool.alloc(0, SHEAF_CAP as u32 + 1),
        Err(SlabError::SheafCapacityTooLarge(SHEAF_CAP as u32 + 1))
    );
    // The slot reuse (the released slot goes first).
    let s2 = pool.alloc(9, 4).unwrap();
    assert_eq!(s2, s0, "the released slot reuse");
    // The pool overflow (fill to the cap → the next fails).
    let mut pool2 = slub::sheaf::SheafPool::new();
    for i in 0..SHEAF_POOL_CAP {
        pool2
            .alloc(0, 4)
            .unwrap_or_else(|e| panic!("slot {i}: {e:?}"));
    }
    assert_eq!(
        pool2.alloc(0, 4),
        Err(SlabError::SheafPoolOverflow),
        "the pool cap fail-loud"
    );

    // The barn: the LIFO discipline (the array tail = the list head —
    // the last put is the first get); the replace exchange; the caps.
    let mut barn = Barn::new();
    assert!(!barn.allocated);
    assert_eq!(barn.nr_full(), 0);
    assert_eq!(barn.nr_empty(), 0);
    // The empty put/get (LIFO).
    barn.put_empty_sheaf(10).unwrap();
    barn.put_empty_sheaf(11).unwrap();
    assert_eq!(barn.nr_empty(), 2);
    assert_eq!(
        barn.get_empty_sheaf(true).unwrap(),
        Some(11),
        "the last put first"
    );
    assert_eq!(barn.get_empty_sheaf(true).unwrap(), Some(10));
    assert_eq!(barn.get_empty_sheaf(true).unwrap(), None, "the empty barn");
    // The replace (the full take + the empty push).
    assert_eq!(
        barn.replace_empty_sheaf(20, true).unwrap(),
        None,
        "nr_full 0"
    );
    barn.put_full_sheaf(30).unwrap();
    barn.put_full_sheaf(31).unwrap();
    assert_eq!(
        barn.replace_empty_sheaf(20, true).unwrap(),
        Some(31),
        "the LIFO full"
    );
    assert_eq!(barn.nr_full(), 1);
    assert_eq!(barn.nr_empty(), 1, "the empty sheaf pushed");
    assert_eq!(barn.get_empty_sheaf(true).unwrap(), Some(20));
    // The caps (the model's slice discipline — fail-loud where the
    // baseline ignores the limit; recorded).
    let mut barn2 = Barn::new();
    for i in 0..10 {
        barn2.put_full_sheaf(i).unwrap();
    }
    assert_eq!(barn2.put_full_sheaf(10), Err(SlabError::BarnOverflow));
}

// ===========================================================================
// SH2: the kmalloc charging decode (type + index + the masks).
// ===========================================================================

#[test]
fn sh2_kmalloc_charging_decode() {
    // kmalloc_type_decode (slab.h:753-785 — the reference config:
    // KMALLOC_NOT_NORMAL_BITS = RECLAIMABLE | DMA; MEMCG off).
    assert_eq!(kmalloc_type_decode(0), KmallocCacheType::Normal);
    assert_eq!(kmalloc_type_decode(GFP_KERNEL), KmallocCacheType::Normal);
    assert_eq!(kmalloc_type_decode(gfp::GFP_DMA), KmallocCacheType::Dma);
    assert_eq!(
        kmalloc_type_decode(gfp::GFP_RECLAIMABLE),
        KmallocCacheType::Reclaim
    );
    // The DMA priority (the decode order: DMA first).
    assert_eq!(
        kmalloc_type_decode(gfp::GFP_DMA | gfp::GFP_RECLAIMABLE),
        KmallocCacheType::Dma
    );

    // kmalloc_index_decode (slab.h:431-449 — size <= 192 → the
    // size-index table; else fls(size-1)).
    assert_eq!(kmalloc_index_decode(8), 3, "kmalloc-8");
    assert_eq!(kmalloc_index_decode(16), 4);
    assert_eq!(kmalloc_index_decode(32), 5);
    assert_eq!(kmalloc_index_decode(64), 6);
    assert_eq!(kmalloc_index_decode(72), 1, "kmalloc-96");
    assert_eq!(kmalloc_index_decode(96), 1);
    assert_eq!(kmalloc_index_decode(136), 2, "kmalloc-192");
    assert_eq!(kmalloc_index_decode(192), 2);
    assert_eq!(kmalloc_index_decode(193), 8, "fls(192) = 8 → kmalloc-256");
    assert_eq!(kmalloc_index_decode(256), 8, "fls(255) = 8");
    assert_eq!(kmalloc_index_decode(512), 9, "fls(511) = 9");
    assert_eq!(kmalloc_index_decode(4096), 12);
    assert_eq!(kmalloc_index_decode(8192), 13, "fls(8191) = 13");

    // The mask constants (the reference-config computation).
    assert_eq!(
        GFP_RECLAIM_MASK,
        0xCE0 | 0xBE000,
        "RECLAIM|HIGH|IO|FS + NOWARN|RETRY|MAYFAIL|NOFAIL|NORETRY|MEMALLOC|NOMEMALLOC"
    );
    assert_eq!(GFP_CONSTRAINT_MASK, gfp::GFP_HARDWALL | gfp::GFP_THISNODE);
    assert_eq!(
        GFP_SLAB_BUG_MASK,
        gfp::GFP_DMA32 | gfp::GFP_HIGHMEM | !gfp::GFP_BITS_MASK
    );
    assert_eq!(
        OBJCGS_CLEAR_MASK,
        gfp::GFP_DMA
            | gfp::GFP_RECLAIMABLE
            | gfp::GFP_ACCOUNT
            | gfp::GFP_NOFAIL
            | gfp::GFP_THISNODE
            | gfp::GFP_COMP
    );
    // GFP_KERNEL (gfp_types.h:371) = RECLAIM|IO|FS.
    assert_eq!(GFP_KERNEL, 0xCC0);
    assert_eq!(gfp::GFP_RECLAIM | gfp::GFP_IO | gfp::GFP_FS, 0xCC0);

    // The charging boundaries (fail-loud).
    let mut state = SlubState::new();
    let mut model = seeded_model();
    seed_blocks(&mut model, 300, 2);
    let (_a, _b) = setup_ab(&mut state);
    let zonelist = ZONELIST;
    // The size 0 (ZERO_SIZE_PTR — out of scope).
    assert_eq!(
        kmalloc_charge(
            &mut state,
            &mut model,
            &zonelist,
            0,
            GFP_KERNEL,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        ),
        Err(SlabError::KmallocChargeZero)
    );
    // The size > KMALLOC_MAX_CACHE_SIZE routes to the LARGE path
    // (slub.c:5482-5487 — the M-B.19b kmalloc_large transcription):
    // 8193 → get_order = fls((8193-1)>>12) = fls(2) = 2 → the seeded
    // model has no o2+ block (the o0 seeds @300/301 cannot serve an
    // order-2 request — __rmqueue_smallest scans UP from the requested
    // order; the UNMOVABLE fallbacks R/M empty) → the walk exhausts →
    // Ok(None) (the baseline NULL). The large-path success/boundary
    // flows: the LP pins.
    assert_eq!(
        kmalloc_charge(
            &mut state,
            &mut model,
            &zonelist,
            8193,
            GFP_KERNEL,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        ),
        Ok(None)
    );
    // The missing map entry (the c.4 population discipline): 1024 →
    // Normal[10] (kmalloc-1k) — not populated.
    assert_eq!(
        kmalloc_charge(
            &mut state,
            &mut model,
            &zonelist,
            1024,
            GFP_KERNEL,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        ),
        Err(SlabError::KmallocCacheMissing(0, 10)),
        "Normal[10] (kmalloc-1k) not populated"
    );
}

// ===========================================================================
// SH3: the charging recursion (the __alloc_empty_sheaf full path + the
// NO_RECURSE guard).
// ===========================================================================

#[test]
fn sh3_charging_recursion() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    seed_blocks(&mut model, 300, 2);
    let (a, b) = setup_ab(&mut state);
    let zonelist = ZONELIST;

    // The init discipline: B (the kmalloc cache) gets the bootstrap
    // sheaf (capacity 0 → the sentinel × NR_POSSIBLE_CPUS).
    init_percpu_sheaves(&mut state, &mut model, &zonelist, b).unwrap();
    for cpu in 0..NR_POSSIBLE_CPUS {
        assert_eq!(
            state.cache_sheaves[b as usize].percpu[cpu].main, SHEAF_BOOTSTRAP,
            "the kmalloc cache bootstrap"
        );
    }
    // The premature dereference guard (A not yet initialized).
    assert_eq!(
        alloc_from_pcs(
            &mut state,
            &mut model,
            &zonelist,
            a,
            0,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        ),
        Err(SlabError::SheafIdInvalid(SHEAF_NONE))
    );

    // __alloc_empty_sheaf(A, GFP_KERNEL, DEFAULT, 4): the charging —
    // sheaf size 32 + 4*8 = 64 → kmalloc-64 → B. B's main = bootstrap
    // (size 0) → the replace gate (capacity 0) → the slow path →
    // new_slab(B) → the o0 slab @300 → alloc_from_new_slab(count 1) →
    // object 0.
    let sheaf = __alloc_empty_sheaf(
        &mut state,
        &mut model,
        &zonelist,
        a,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        4,
    )
    .unwrap()
    .expect("the charging succeeds");
    assert_eq!(sheaf, 0, "the pool slot");
    assert_eq!(state.sheaf_pool.get(sheaf).unwrap().cache_id, a);
    assert_eq!(state.sheaf_pool.get(sheaf).unwrap().capacity, 4);
    // B's slab state (the charging consumed object 0).
    let b_idx = state.table.find_by_pfn(300).unwrap();
    let e = state.table.entry(b_idx).unwrap();
    assert_eq!(e.cache_id, b);
    assert_eq!(e.inuse, 1);
    assert_eq!(e.objects, 64);
    assert!(e.on_partial);
    assert_eq!(state.node_lists[b as usize].partial_len(), 1);
    // The vmstat: B (no RECLAIM_ACCOUNT) → unreclaimable +4096.
    assert_eq!(state.vmstat.unreclaimable_b, 4096);

    // The second charging: B's partial has the slab → the partial take
    // (object 1) — no new buddy block.
    let sheaf2 = __alloc_empty_sheaf(
        &mut state,
        &mut model,
        &zonelist,
        a,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        4,
    )
    .unwrap()
    .expect("the charging succeeds");
    assert_eq!(sheaf2, 1);
    assert_eq!(state.table.entry(b_idx).unwrap().inuse, 2);
    assert_eq!(state.vmstat.unreclaimable_b, 4096, "no new slab");

    // The NO_RECURSE guard: A2 = the kmalloc cache with capacity 4 +
    // a real empty main + the barn; the charging target (the map
    // Normal[6]) pointed AT A2 → the self-recursion: __alloc_empty_
    // sheaf(A2) sets NO_RECURSE → the charging → A2's slow path (the
    // guard blocks the nested SHEAF allocation at the replace step 7,
    // NOT the slab path).
    let a2 = state
        .registry
        .insert(test_cache(
            "kmalloc-self",
            64,
            64,
            SLAB_KMALLOC,
            gfp::GFP_COMP,
            oo(0, 64),
            oo(0, 64),
            4,
        ))
        .unwrap();
    state.kmalloc_maps.caches[KmallocCacheType::Normal as usize][6] = a2;
    // A2's main: a real empty sheaf (the post-bootstrap state) + the
    // barn allocated.
    let m0 = state.sheaf_pool.alloc(a2, 4).unwrap();
    state.cache_sheaves[a2 as usize].percpu[0].main = m0;
    state.barns[a2 as usize].allocated = true;
    // The charging: the nested alloc_empty_sheaf(A2, ..., NO_RECURSE)
    // → the GUARD → None → the replace None → alloc_from_pcs None →
    // ___slab_alloc(A2) → new_slab(A2) → the o0 slab @301 → object 0.
    let charged = __alloc_empty_sheaf(
        &mut state,
        &mut model,
        &zonelist,
        a2,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        4,
    )
    .unwrap();
    assert!(charged.is_some(), "the charging via the slow path");
    // A2's slab @301 (the charging object).
    let a2_idx = state.table.find_by_pfn(301).unwrap();
    assert_eq!(state.table.entry(a2_idx).unwrap().cache_id, a2);
    assert_eq!(state.table.entry(a2_idx).unwrap().inuse, 1);
    // The pool: the outer sheaf slot (the charging address discarded —
    // the pool slot abstraction).
    let outer = charged.unwrap();
    assert_eq!(state.sheaf_pool.get(outer).unwrap().cache_id, a2);
}

// ===========================================================================
// SH4: init_percpu_sheaves (the capacity-4 cache — 4 charging sheafs).
// ===========================================================================

#[test]
fn sh4_init_percpu_sheaves() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    seed_blocks(&mut model, 300, 2);
    let (a, b) = setup_ab(&mut state);
    let zonelist = ZONELIST;

    // B's bootstrap (capacity 0) + A's 4 charging sheafs.
    init_percpu_sheaves(&mut state, &mut model, &zonelist, b).unwrap();
    init_percpu_sheaves(&mut state, &mut model, &zonelist, a).unwrap();

    // A: 4 sheafs (the pool slots 0-3 — the charging: the first →
    // B's new slab @300 (object 0); the next 3 → the partial takes
    // (objects 1-3)).
    assert_eq!(state.sheaf_pool.len(), 4);
    for cpu in 0..NR_POSSIBLE_CPUS {
        let main = state.cache_sheaves[a as usize].percpu[cpu].main;
        assert_ne!(main, SHEAF_NONE);
        assert_ne!(main, SHEAF_BOOTSTRAP);
        assert_eq!(state.sheaf_pool.get(main).unwrap().cache_id, a);
        assert_eq!(state.sheaf_pool.get(main).unwrap().capacity, 4);
        assert_eq!(
            state.sheaf_pool.get(main).unwrap().size,
            0,
            "the empty sheaf"
        );
    }
    // The per-CPU mains distinct (the 4 allocs).
    let m0 = state.cache_sheaves[a as usize].percpu[0].main;
    let m3 = state.cache_sheaves[a as usize].percpu[3].main;
    assert_ne!(m0, m3);
    // B: 1 slab, inuse 4 (the 4 charging objects), the freelist
    // 4→...→63, partial, the vmstat +4096.
    let b_idx = state.table.find_by_pfn(300).unwrap();
    let e = state.table.entry(b_idx).unwrap();
    assert_eq!(e.cache_id, b);
    assert_eq!(e.inuse, 4);
    assert_eq!(e.freelist_head, 4);
    assert!(e.on_partial);
    assert_eq!(state.node_lists[b as usize].partial_len(), 1);
    assert_eq!(state.node_lists[b as usize].nr_slabs, 1);
    assert_eq!(state.node_lists[b as usize].total_objects, 64);
    assert_eq!(state.vmstat.unreclaimable_b, 4096);
}

// ===========================================================================
// SH5: the alloc entry (kmem_cache_alloc — the fast/slow paths + the
// replace_empty_main install + the LIFO pop + the refill FIFO copy).
// ===========================================================================

#[test]
fn sh5_alloc_entry_lifo() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    seed_blocks(&mut model, 300, 2);
    let (a, b) = setup_ab(&mut state);
    let zonelist = ZONELIST;

    // The init: B bootstrap + A's 4 sheafs (the charging consumed B's
    // slab @300 objects 0-3).
    init_percpu_sheaves(&mut state, &mut model, &zonelist, b).unwrap();
    init_percpu_sheaves(&mut state, &mut model, &zonelist, a).unwrap();
    // The barn (the c.4 bootstrap equivalent).
    state.barns[a as usize].allocated = true;

    // Alloc 1 (the slow path): A's main (sheaf0) empty → replace →
    // barn empty → spare NONE → alloc_empty_sheaf (the charging → B's
    // partial take — object 4) → refill_sheaf (to_fill 4): A's partial
    // EMPTY → the new_slab loop → new_slab(A) → the o0 slab @301 →
    // alloc_from_new_slab(count 4) → objects 0-3 → the sheaf filled
    // [obj0, obj1, obj2, obj3] → the install (the old main sheaf0 →
    // spare; main = the new sheaf4) → the LIFO pop: objects[3] = obj3.
    let obj1 = kmem_cache_alloc(&mut state, &mut model, &zonelist, a, 0)
        .unwrap()
        .expect("the alloc succeeds");
    assert_eq!(obj1, object_address(301, 64, 3), "the LIFO pop (object 3)");
    // A's slab @301: inuse 4, the freelist 4→...→63, partial.
    let a_idx = state.table.find_by_pfn(301).unwrap();
    let e = state.table.entry(a_idx).unwrap();
    assert_eq!(e.cache_id, a);
    assert_eq!(e.inuse, 4);
    assert_eq!(e.freelist_head, 4);
    assert!(e.on_partial);
    assert_eq!(state.node_lists[a as usize].partial_len(), 1);
    // The vmstat: +4096 (B) + 4096 (A) = 8192.
    assert_eq!(state.vmstat.unreclaimable_b, 8192);
    // The pool: sheaf4 = A's main (size 3), sheaf0 = spare (size 0).
    let main = state.cache_sheaves[a as usize].percpu[0].main;
    let spare = state.cache_sheaves[a as usize].percpu[0].spare;
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 3);
    assert_eq!(spare, 0, "the old main became the spare");
    assert_eq!(state.sheaf_pool.get(spare).unwrap().size, 0);

    // Allocs 2-4: the LIFO pops (obj2, obj1, obj0).
    assert_eq!(
        kmem_cache_alloc(&mut state, &mut model, &zonelist, a, 0)
            .unwrap()
            .unwrap(),
        object_address(301, 64, 2)
    );
    assert_eq!(
        kmem_cache_alloc(&mut state, &mut model, &zonelist, a, 0)
            .unwrap()
            .unwrap(),
        object_address(301, 64, 1)
    );
    assert_eq!(
        kmem_cache_alloc(&mut state, &mut model, &zonelist, a, 0)
            .unwrap()
            .unwrap(),
        object_address(301, 64, 0)
    );
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0);

    // Alloc 5: main empty → replace: spare0 = sheaf0 (size 0 — no
    // swap); barn empty; step 5: empty = sheaf0 (spare → NONE); step 7
    // skipped; step 8: refill sheaf0 (to_fill 4): A's partial [P301] →
    // collect (slab_free 60 ≥ 4) → detach (head 4, count 60) → copy 4
    // FIFO [obj4, obj5, obj6, obj7] → leftover 56 → try_return (head 8,
    // cnt 56: inuse 64-56 = 8, the freelist 8→...→63, partial TAIL) →
    // sheaf0.size = 4 → the install (the old main sheaf4 → spare;
    // main = sheaf0) → the LIFO pop: objects[3] = obj7.
    let obj5 = kmem_cache_alloc(&mut state, &mut model, &zonelist, a, 0)
        .unwrap()
        .expect("the alloc succeeds");
    assert_eq!(obj5, object_address(301, 64, 7), "the LIFO pop (object 7)");
    // P301: inuse 8 (the try_return), the freelist head 8, on_partial,
    // the partial list [P301] (the try_return TAIL re-add).
    let e = state.table.entry(a_idx).unwrap();
    assert_eq!(e.inuse, 8);
    assert_eq!(e.freelist_head, 8);
    assert!(e.on_partial);
    assert_eq!(state.node_lists[a as usize].partial_len(), 1);
    // The pool: sheaf0 = main (size 3), sheaf4 = spare (size 0).
    let main = state.cache_sheaves[a as usize].percpu[0].main;
    let spare = state.cache_sheaves[a as usize].percpu[0].spare;
    assert_eq!(main, 0, "sheaf0 became the main");
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 3);
    assert_eq!(spare, 4, "the old main (sheaf4) became the spare");
    // The buddy: both blocks consumed.
    assert_eq!(
        list_pfns(&model, ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize),
        Vec::<u64>::new()
    );
}

// ===========================================================================
// SH6: the refill collection (the min/max break + the multi-slab
// ordering + the try_return + the partial state).
// ===========================================================================

#[test]
fn sh6_refill_collection() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    seed_blocks(&mut model, 400, 3);
    let (a, _b) = setup_ab(&mut state);
    let zonelist = ZONELIST;

    // Two partial slabs with known free counts: P400 (inuse 61 → 3
    // free: the freelist 61→62→63), P401 (inuse 59 → 5 free:
    // 59→60→61→62→63). The add order: P400 HEAD first, P401 HEAD
    // second → the partial list [P401, P400] (HEAD order).
    let s400 = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("block 400")
    .base_pfn;
    assert_eq!(s400, 400);
    let s401 = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("block 401")
    .base_pfn;
    assert_eq!(s401, 401);
    // The takes: P400 count 61 (3 free), P401 count 59 (5 free).
    let mut out = [0u64; 64];
    take_from_slab(&mut state, &mut model.page_data, a, 400, &mut out, 61);
    take_from_slab(&mut state, &mut model.page_data, a, 401, &mut out, 59);
    // The partial list order: [P401, P400] (the HEAD-add order).
    let lists = &state.node_lists[a as usize];
    assert_eq!(lists.partial_len(), 2);
    assert_eq!(lists.partial_at(0).unwrap(), 401, "the last add = the head");
    assert_eq!(lists.partial_at(1).unwrap(), 400);

    // The refill (min = max = 4): the collection scan (HEAD order):
    // P401 first (5 free): total 0 >= 4? no → collect (total 5 >= 4 →
    // break) — P400 NOT collected. The refill: P401 detach (head 59,
    // count 5) → copy 4 [obj59, obj60, obj61, obj62] → leftover 1
    // (obj63) → try_return (inuse 64-1 = 63, the freelist 63→NULL,
    // partial TAIL). The sheaf: [obj59..obj62].
    let sheaf_id = state.sheaf_pool.alloc(a, 4).unwrap();
    state.cache_sheaves[a as usize].percpu[0].main = sheaf_id;
    let rc = refill_sheaf(&mut state, &mut model, &zonelist, a, sheaf_id, 0).unwrap();
    assert_eq!(rc, 0, "the refill filled 4");
    let sheaf = state.sheaf_pool.get(sheaf_id).unwrap();
    assert_eq!(sheaf.size, 4);
    assert_eq!(
        sheaf.objects[0],
        object_address(401, 64, 59),
        "the FIFO copy (the chain head first)"
    );
    assert_eq!(sheaf.objects[1], object_address(401, 64, 60));
    assert_eq!(sheaf.objects[2], object_address(401, 64, 61));
    assert_eq!(sheaf.objects[3], object_address(401, 64, 62));
    // P401: the try_return state (inuse 63, the freelist 63→NULL,
    // on_partial, partial TAIL re-add).
    let i401 = state.table.find_by_pfn(401).unwrap();
    let e = state.table.entry(i401).unwrap();
    assert_eq!(e.inuse, 63);
    assert_eq!(e.freelist_head, 63);
    assert_eq!(
        state
            .table
            .get_freepointer(&model.page_data, i401, 63)
            .unwrap(),
        -1
    );
    assert!(e.on_partial);
    // P400: untouched (inuse 61, the freelist 61→62→63, on_partial).
    let i400 = state.table.find_by_pfn(400).unwrap();
    let e = state.table.entry(i400).unwrap();
    assert_eq!(e.inuse, 61);
    assert_eq!(e.freelist_head, 61);
    assert_eq!(
        state
            .table
            .get_freepointer(&model.page_data, i400, 61)
            .unwrap(),
        62
    );
    assert!(e.on_partial);
    // The partial list: [P400, P401] (the collection detached the
    // prefix [P401] → [P400]; the try_return re-added P401 TAIL).
    let lists = &state.node_lists[a as usize];
    assert_eq!(lists.partial_len(), 2);
    assert_eq!(lists.partial_at(0).unwrap(), 400);
    assert_eq!(lists.partial_at(1).unwrap(), 401, "the try_return TAIL");

    // NOTE: the first-break condition (total >= min && total +
    // slab_free > max) is UNREACHABLE with min == max (the collection
    // breaks at total >= max after each collect — the bulk min < max
    // caller is c.3/M-B.13f — recorded).

    // The multi-slab collection + the try_return break: P402 (1 free)
    // + P400 (3 free) collected (the max 2 reached mid-P400) → the
    // leftover → try_return → BREAK.
    let s402 = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("block 402")
    .base_pfn;
    assert_eq!(s402, 402);
    take_from_slab(&mut state, &mut model.page_data, a, 402, &mut out, 63); // 1 free
                                                                            // The partial: [P402, P400, P401] (the P402 add HEAD).
    let lists = &state.node_lists[a as usize];
    assert_eq!(lists.partial_at(0).unwrap(), 402);
    // The refill (min = max = 2): NOTE — the baseline's to_fill =
    // s->sheaf_capacity (the CACHE capacity — 4 from setup_ab) — the
    // test lowers it to 2 (the per-cache capacity is fixed in the
    // baseline; the test manipulation is recorded) to exercise the
    // 2-object collection. The scan: P402 (1 free): total 0 >= 2? no
    // → collect (total 1); 1 >= 2? no → P400 (3 free): total 1 >= 2?
    // no → collect (total 4); 4 >= 2 → break. The collection [P402,
    // P400]. The refill: P402 detach (head 63, count 1) → copy 1
    // [obj63] → count 0; P400 detach (head 61, count 3) → copy 1
    // [obj61] (refilled 2 = max) → leftover 2 (obj62, obj63) →
    // try_return (inuse 64-2 = 62, the freelist 62→63→NULL, partial
    // TAIL) → BREAK. The splice: the collection exhausted → none.
    state.registry.get_mut(a).unwrap().sheaf_capacity = 2;
    let sheaf2 = state.sheaf_pool.alloc(a, 2).unwrap();
    let rc = refill_sheaf(&mut state, &mut model, &zonelist, a, sheaf2, 0).unwrap();
    assert_eq!(rc, 0);
    let sheaf = state.sheaf_pool.get(sheaf2).unwrap();
    assert_eq!(sheaf.size, 2);
    assert_eq!(sheaf.objects[0], object_address(402, 64, 63));
    assert_eq!(sheaf.objects[1], object_address(400, 64, 61));
    // P400: the try_return (inuse 62, the freelist 62→63, 63→NULL).
    let i400 = state.table.find_by_pfn(400).unwrap();
    let e = state.table.entry(i400).unwrap();
    assert_eq!(e.inuse, 62);
    assert_eq!(e.freelist_head, 62);
    assert_eq!(
        state
            .table
            .get_freepointer(&model.page_data, i400, 62)
            .unwrap(),
        63
    );
    assert_eq!(
        state
            .table
            .get_freepointer(&model.page_data, i400, 63)
            .unwrap(),
        -1
    );
    // P402: fully consumed (inuse 64, the freelist NULL, off partial).
    let i402 = state.table.find_by_pfn(402).unwrap();
    let e = state.table.entry(i402).unwrap();
    assert_eq!(e.inuse, 64);
    assert_eq!(e.freelist_head, -1);
    assert!(!e.on_partial);
    // The partial list: [P401, P400] (P402 consumed; P401 from the
    // earlier state; P400 try_return TAIL).
    let lists = &state.node_lists[a as usize];
    assert_eq!(lists.partial_len(), 2);
    assert_eq!(lists.partial_at(0).unwrap(), 401);
    assert_eq!(lists.partial_at(1).unwrap(), 400);
}

// ===========================================================================
// SH7: get_from_partial_node (the single-object take + remove_partial).
// ===========================================================================

#[test]
fn sh7_get_from_partial_node() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    seed_blocks(&mut model, 500, 1);
    let (a, _b) = setup_ab(&mut state);
    let zonelist = ZONELIST;

    // The empty partial → None.
    assert_eq!(
        get_from_partial_node(&mut state, &mut model, a).unwrap(),
        None
    );
    assert_eq!(
        get_from_partial(&mut state, &mut model, a, NUMA_NO_NODE, 0).unwrap(),
        None
    );

    // A new slab with 1 taken (the freelist 1→...→63, inuse 1,
    // partial).
    let slab = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("block 500");
    assert_eq!(slab.base_pfn, 500);
    let mut out = [0u64; 1];
    take_from_slab(&mut state, &mut model.page_data, a, 500, &mut out, 1);
    assert_eq!(out[0], object_address(500, 64, 0));

    // The take 1: object 1 (the freelist head), new head 2, inuse 2.
    let obj = get_from_partial_node(&mut state, &mut model, a)
        .unwrap()
        .expect("the take");
    assert_eq!(obj, object_address(500, 64, 1));
    let idx = state.table.find_by_pfn(500).unwrap();
    assert_eq!(state.table.entry(idx).unwrap().inuse, 2);
    assert_eq!(state.table.freelist_head(idx).unwrap(), 2);
    assert!(state.table.entry(idx).unwrap().on_partial);

    // The take 2: object 2 → the head 3.
    assert_eq!(
        get_from_partial(&mut state, &mut model, a, NUMA_NO_NODE, 0)
            .unwrap()
            .unwrap(),
        object_address(500, 64, 2)
    );

    // The exhaustion: the takes 3..62 leave the head 63; the take of
    // 63 → the new head NULL → remove_partial.
    for expect_idx in 3..63u32 {
        let obj = get_from_partial(&mut state, &mut model, a, NUMA_NO_NODE, 0)
            .unwrap()
            .expect("the take");
        assert_eq!(obj, object_address(500, 64, expect_idx));
    }
    assert_eq!(state.table.freelist_head(idx).unwrap(), 63);
    let obj = get_from_partial(&mut state, &mut model, a, NUMA_NO_NODE, 0)
        .unwrap()
        .expect("the last take");
    assert_eq!(obj, object_address(500, 64, 63));
    assert_eq!(state.table.freelist_head(idx).unwrap(), -1);
    // remove_partial: off the list + the on_partial clear.
    assert!(!state.table.entry(idx).unwrap().on_partial);
    assert_eq!(state.node_lists[a as usize].partial_len(), 0);
    assert_eq!(state.table.entry(idx).unwrap().inuse, 64);
    // The empty partial → None again.
    assert_eq!(
        get_from_partial(&mut state, &mut model, a, NUMA_NO_NODE, 0).unwrap(),
        None
    );

    // The node boundary (fail-loud outside NUMA_NO_NODE/0).
    assert_eq!(
        get_from_partial(&mut state, &mut model, a, 7, 0),
        Err(SlabError::UnexpectedNode(7))
    );
    // The node 0 (the single-node equivalent — the search runs).
    assert_eq!(
        get_from_partial(&mut state, &mut model, a, 0, 0).unwrap(),
        None
    );
    // The THISNODE early return (node 0 + THISNODE → the node result
    // without the any-path — single-node: the same None).
    assert_eq!(
        get_from_partial(&mut state, &mut model, a, 0, gfp::GFP_THISNODE).unwrap(),
        None
    );
}

// ===========================================================================
// SH8: the free core (build_detached_freelist grouping/compaction +
// __slab_free state machine + the slab_empty discard + the try_return).
// ===========================================================================

#[test]
fn sh8_free_core() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    seed_blocks(&mut model, 600, 6);
    let (a, _b) = setup_ab(&mut state);
    let zonelist = ZONELIST;

    // Setup: S600 = a full slab (inuse 64, the freelist NULL — the
    // was_full free case); S601 = a partial slab (inuse 30, the
    // freelist 30→...→63); S602 = a partial slab (inuse 2).
    let slab = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("600");
    assert_eq!(slab.base_pfn, 600);
    let mut out = [0u64; 64];
    take_from_slab(&mut state, &mut model.page_data, a, 600, &mut out, 64); // FULL — not on partial
    let slab = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("601");
    assert_eq!(slab.base_pfn, 601);
    take_from_slab(&mut state, &mut model.page_data, a, 601, &mut out, 30);
    let slab = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("602");
    assert_eq!(slab.base_pfn, 602);
    take_from_slab(&mut state, &mut model.page_data, a, 602, &mut out, 2);
    // The partial: [P602, P601] (the HEAD-add order; S600 full — off).
    let lists = &state.node_lists[a as usize];
    assert_eq!(lists.partial_len(), 2);

    // --- build_detached_freelist: the skip + keep + compaction case
    // (p = [S600.obj5, S601.obj3, S600.obj7] — the tail-first take
    // obj7 (S600 = the group, same = 2); obj3 (S601 — skip, la 2);
    // obj5 (S600 — KEEP: chain [7, 5], same 1, size(0) != same(1) →
    // the swap p[0] ↔ p[1] — the kept obj5 slides out, the skipped
    // obj3 slides in). The returned region [obj3].) ---
    let mut p = [
        object_address(600, 64, 5),
        object_address(601, 64, 3),
        object_address(600, 64, 7),
    ];
    let mut df = DetachedFreelist::NONE;
    let remaining = build_detached_freelist(&mut state, a, &mut p, 3, &mut df).unwrap();
    assert_eq!(remaining, 1, "the returned region [obj3]");
    assert_eq!(df.base_pfn, 600, "the first take's slab");
    assert_eq!(df.cnt(), 2, "obj7 + obj5 (the match after the skip)");
    assert_eq!(df.tail(), 7, "the first taken");
    assert_eq!(df.head(), 5, "the chain head = the last taken");
    assert_eq!(df.chain[0], 7, "the take order (tail first)");
    assert_eq!(df.chain[1], 5);
    assert_eq!(p[0], object_address(601, 64, 3), "the skipped slid in");
    assert_eq!(p[1], object_address(600, 64, 5), "the kept slid out");
    assert_eq!(p[2], object_address(600, 64, 7));

    // --- the look-ahead break: 3 consecutive skips exhaust the
    // look-ahead (3 → 2 → 1 → 0 → break) — the group = the first
    // take only; the returned region = all 3 skipped. ---
    let mut p1b = [
        object_address(601, 64, 20),
        object_address(601, 64, 21),
        object_address(601, 64, 22),
        object_address(600, 64, 7),
    ];
    let mut df1b = DetachedFreelist::NONE;
    let rem1b = build_detached_freelist(&mut state, a, &mut p1b, 4, &mut df1b).unwrap();
    assert_eq!(rem1b, 3, "the look-ahead break region");
    assert_eq!(df1b.cnt(), 1, "the first take only");
    assert_eq!(df1b.chain[0], 7);
    assert_eq!(p1b[0], object_address(601, 64, 20), "unchanged (no keeps)");

    // --- the keep + the compaction swap: p = [S600.obj10,
    // S601.obj13, S600.obj11, S601.obj14] — the take obj14 (S601 =
    // the group); obj11 (S600 — skip la 2); obj13 (S601 — KEEP: the
    // swap p[1] ↔ p[2] — the kept obj13 slides out, the skipped obj11
    // slides in); the scan ends. The returned region [obj10, obj11].
    // ---
    let mut p2 = [
        object_address(600, 64, 10),
        object_address(601, 64, 13),
        object_address(600, 64, 11),
        object_address(601, 64, 14),
    ];
    let mut df2 = DetachedFreelist::NONE;
    let rem2 = build_detached_freelist(&mut state, a, &mut p2, 4, &mut df2).unwrap();
    assert_eq!(rem2, 2, "the returned region [obj10, obj11]");
    assert_eq!(df2.base_pfn, 601);
    assert_eq!(df2.cnt(), 2);
    assert_eq!(df2.chain[0], 14, "the take order (tail first)");
    assert_eq!(df2.chain[1], 13, "the kept after the skip");
    assert_eq!(df2.head(), 13, "the chain head = the last taken");
    assert_eq!(df2.tail(), 14);
    assert_eq!(p2[0], object_address(600, 64, 10), "the region start");
    assert_eq!(p2[1], object_address(600, 64, 11), "the skipped slid in");
    assert_eq!(p2[2], object_address(601, 64, 13), "the kept slid out");

    // --- __slab_free: the was_full case (S600 full → the chain add
    // partial TAIL). Build the S600 chain [obj7, obj5] (the take
    // order — head obj5, tail obj7, cnt 2). ---
    let mut p3 = [object_address(600, 64, 5), object_address(600, 64, 7)];
    let mut df3 = DetachedFreelist::NONE;
    let rem3 = build_detached_freelist(&mut state, a, &mut p3, 2, &mut df3).unwrap();
    assert_eq!(rem3, 0, "both kept");
    assert_eq!(df3.cnt(), 2);
    assert_eq!(df3.chain[0], 7);
    assert_eq!(df3.chain[1], 5);
    // S600: was_full (the freelist NULL), inuse 64 → 62; the merge
    // head-first [5, 7]: next[5] = 7, next[7] = -1 (the old head
    // NULL); the freelist head 5; add_partial TAIL.
    __slab_free(&mut state, &mut model, df3).unwrap();
    let i600 = state.table.find_by_pfn(600).unwrap();
    let e = state.table.entry(i600).unwrap();
    assert_eq!(e.inuse, 62);
    assert_eq!(e.freelist_head, 5);
    assert_eq!(
        state
            .table
            .get_freepointer(&model.page_data, i600, 5)
            .unwrap(),
        7
    );
    assert_eq!(
        state
            .table
            .get_freepointer(&model.page_data, i600, 7)
            .unwrap(),
        -1
    );
    assert!(e.on_partial);
    // The partial: [P602, P601, P600] (the TAIL add).
    let lists = &state.node_lists[a as usize];
    assert_eq!(lists.partial_len(), 3);
    assert_eq!(lists.partial_at(2).unwrap(), 600, "the TAIL add");

    // --- __slab_free: the partial non-empty free (S601 on partial,
    // the freelist non-NULL → no list manipulation). Free S601.obj3.
    let mut p4 = [object_address(601, 64, 3)];
    let mut df4 = DetachedFreelist::NONE;
    build_detached_freelist(&mut state, a, &mut p4, 1, &mut df4).unwrap();
    __slab_free(&mut state, &mut model, df4).unwrap();
    let i601 = state.table.find_by_pfn(601).unwrap();
    let e = state.table.entry(i601).unwrap();
    assert_eq!(e.inuse, 29, "the inuse decrement");
    assert_eq!(e.freelist_head, 3, "the freed object = the new head");
    assert_eq!(
        state
            .table
            .get_freepointer(&model.page_data, i601, 3)
            .unwrap(),
        30,
        "the chain merge onto the old head"
    );
    // The partial list unchanged (no manipulation — took_lock false).
    assert_eq!(state.node_lists[a as usize].partial_len(), 3);

    // --- __slab_try_return_freelist: the freelist-NULL gate + the
    // TAIL add. S602 (on partial, the freelist 2→...→63): the gate
    // (non-NULL) → FALSE (the dead path — recorded). ---
    let chain = [5u32, 6];
    assert!(
        !__slab_try_return_freelist(&mut state, &mut model, a, 602, &chain).unwrap(),
        "the freelist non-NULL gate"
    );
    // The TRUE path (the refill scenario): the collection equivalent
    // (remove from the list + the on_partial clear) + the detach +
    // the try_return (the chain [2..63] — 62 nodes: inuse 64-62 = 2,
    // the freelist = the chain, the partial TAIL re-add).
    let lists = &mut state.node_lists[a as usize];
    lists.remove_partial(602).unwrap();
    state
        .table
        .set_on_partial(state.table.find_by_pfn(602).unwrap(), false)
        .unwrap();
    let i602 = state.table.find_by_pfn(602).unwrap();
    state.table.freelist_detach(i602).unwrap();
    assert_eq!(state.table.freelist_head(i602).unwrap(), -1);
    let mut chain602 = [0u32; 64];
    for (i, c) in chain602.iter_mut().enumerate().take(62) {
        *c = (i + 2) as u32; // the chain 2→3→...→63
    }
    assert!(__slab_try_return_freelist(&mut state, &mut model, a, 602, &chain602[..62]).unwrap());
    let e = state.table.entry(i602).unwrap();
    assert_eq!(e.inuse, 2);
    assert_eq!(e.freelist_head, 2);
    assert!(e.on_partial);
    // The partial: [P601, P600, P602] (P602 TAIL re-add).
    let lists = &state.node_lists[a as usize];
    assert_eq!(lists.partial_len(), 3);
    assert_eq!(lists.partial_at(2).unwrap(), 602);

    // --- the slab_empty STAYS case (nr_partial < min_partial): S603
    // take 1 (inuse 1, partial len 4) → free obj0 → inuse 0; the
    // nr_partial 4 < 5 → the empty slab STAYS on partial (the
    // MIN_PARTIAL comment: "These will be left on the partial lists
    // even if they are empty"). ---
    let slab = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("603");
    assert_eq!(slab.base_pfn, 603);
    take_from_slab(&mut state, &mut model.page_data, a, 603, &mut out, 1);
    assert_eq!(state.node_lists[a as usize].partial_len(), 4);
    let mut p5 = [object_address(603, 64, 0)];
    let mut df5 = DetachedFreelist::NONE;
    build_detached_freelist(&mut state, a, &mut p5, 1, &mut df5).unwrap();
    __slab_free(&mut state, &mut model, df5).unwrap();
    let i603 = state.table.find_by_pfn(603).unwrap();
    let e = state.table.entry(i603).unwrap();
    assert_eq!(e.inuse, 0);
    assert!(e.on_partial, "the empty slab stays (nr_partial 4 < 5)");
    assert_eq!(state.node_lists[a as usize].partial_len(), 4);
    // The buddy block NOT returned (the list: the seeded-but-unallocated
    //  604/605 — the alloc order took the head chronologically).
    assert_eq!(
        list_pfns(&model, ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize),
        vec![604, 605]
    );

    // --- the slab_empty DISCARD case (nr_partial >= min_partial):
    // P604 (take 63 → partial len 5) + S605 (the partial-HEAD take →
    // inuse 1) → free obj0 → inuse 0 + the nr_partial 5 >= 5 → the
    // discard (remove_partial + dec_slabs + free_slab — the buddy
    // return + the entry clear + the vmstat -4096). ---
    let slab = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("604");
    assert_eq!(slab.base_pfn, 604);
    take_from_slab(&mut state, &mut model.page_data, a, 604, &mut out, 63); // 1 free → partial (len 5)
    assert_eq!(state.node_lists[a as usize].partial_len(), 5);
    let slab = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("605");
    assert_eq!(slab.base_pfn, 605);
    // The take 0 (the inuse-0 slab → the full chain; partial HEAD —
    // the len 6). Then the partial-HEAD take (S605 is the head) →
    // object 0, inuse 1.
    take_from_slab(&mut state, &mut model.page_data, a, 605, &mut out, 0);
    assert_eq!(state.node_lists[a as usize].partial_len(), 6);
    let obj = get_from_partial_node(&mut state, &mut model, a)
        .unwrap()
        .expect("the head take");
    assert_eq!(obj, object_address(605, 64, 0));
    // Free obj0 → inuse 0 + the nr_partial 6 >= 5 → the discard.
    let mut p6 = [object_address(605, 64, 0)];
    let mut df6 = DetachedFreelist::NONE;
    build_detached_freelist(&mut state, a, &mut p6, 1, &mut df6).unwrap();
    __slab_free(&mut state, &mut model, df6).unwrap();
    // The entry cleared (the tombstone) + the buddy return.
    assert_eq!(
        state.table.find_by_pfn(605),
        Err(SlabError::SlabNotFound(605))
    );
    assert_eq!(
        list_pfns(&model, ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize),
        vec![605],
        "the returned block"
    );
    // The vmstat: 6 slabs (600-605) = 6×4096; the 605 discard -4096
    // → 5×4096 = 20480. The node counters: 6 - 1 = 5 slabs,
    // 6×64 - 64 = 320 objects.
    assert_eq!(state.vmstat.unreclaimable_b, 20480);
    assert_eq!(state.node_lists[a as usize].nr_slabs, 5);
    assert_eq!(state.node_lists[a as usize].total_objects, 320);
    // The partial: [P604, P603, P601, P600, P602] (P605 removed; len 5).
    let lists = &state.node_lists[a as usize];
    assert_eq!(lists.partial_len(), 5);
    assert_eq!(lists.partial_at(0).unwrap(), 604);
    assert_eq!(lists.partial_at(4).unwrap(), 602);
}

// ===========================================================================
// SH9: the min_partial computation (slub.c:8858-8862).
// ===========================================================================

#[test]
fn sh9_min_partial() {
    // max(MIN_PARTIAL 5, min(MAX_PARTIAL 10, ilog2(size) / 2)).
    assert_eq!(calculate_min_partial(8), 5); // ilog2 3 → 1 → 5
    assert_eq!(calculate_min_partial(16), 5); // 4 → 2 → 5
    assert_eq!(calculate_min_partial(64), 5); // 6 → 3 → 5
    assert_eq!(calculate_min_partial(200), 5); // 7 → 3 → 5
    assert_eq!(calculate_min_partial(512), 5); // 9 → 4 → 5
    assert_eq!(calculate_min_partial(1024), 5); // 10 → 5 → 5
    assert_eq!(calculate_min_partial(2048), 5); // 11 → 5 → 5
    assert_eq!(calculate_min_partial(4096), 6); // 12 → 6 → 6
    assert_eq!(calculate_min_partial(8192), 6); // 13 → 6 → 6
}

// ===========================================================================
// SH10: the new_slab mask + the bug flags (slub.c:3509-3519).
// ===========================================================================

#[test]
fn sh10_new_slab_mask() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    seed_blocks(&mut model, 700, 2);
    let (a, _b) = setup_ab(&mut state);
    let zonelist = ZONELIST;

    // The bug mask (fail-loud — the slice callers never pass the bits).
    assert_eq!(
        new_slab(
            &mut state,
            &mut model,
            &zonelist,
            a,
            gfp::GFP_DMA32,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        ),
        Err(SlabError::SlabBugFlags(gfp::GFP_DMA32))
    );
    assert_eq!(
        new_slab(
            &mut state,
            &mut model,
            &zonelist,
            a,
            gfp::GFP_HIGHMEM,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        ),
        Err(SlabError::SlabBugFlags(gfp::GFP_HIGHMEM))
    );

    // The mask: GFP_KERNEL | GFP_COMP | GFP_THISNODE | GFP_DMA — the
    // COMP/DMA bits dropped (not in RECLAIM|CONSTRAINT); the
    // RECLAIM/IO/FS/THISNODE kept. The slab allocates (the o0).
    let gfp_dirty = GFP_KERNEL | gfp::GFP_COMP | gfp::GFP_THISNODE | gfp::GFP_DMA;
    let slab = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        gfp_dirty,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("the o0 block");
    assert_eq!(slab.base_pfn, 700);
    assert_eq!(slab.order, 0);
    assert_eq!(slab.objects, 64);
    // The vmstat: A (no RECLAIM_ACCOUNT) → unreclaimable +4096.
    assert_eq!(state.vmstat.unreclaimable_b, 4096);

    // The node boundary.
    assert_eq!(
        new_slab(
            &mut state,
            &mut model,
            &zonelist,
            a,
            0,
            SLAB_ALLOC_DEFAULT,
            7
        ),
        Err(SlabError::UnexpectedNode(7))
    );
}

// ===========================================================================
// SH11: the sheaf flush (sheaf_flush_unused → __kmem_cache_free_bulk
// → the detached freelist → __slab_free) + the multi-group bulk.
// ===========================================================================

#[test]
fn sh11_sheaf_flush() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    seed_blocks(&mut model, 800, 3);
    let (a, _b) = setup_ab(&mut state);
    let zonelist = ZONELIST;

    // Phase 1 (the single-group flush): S800 take 4 (inuse 4, the
    // freelist 4→...→63, partial len 1); the sheaf manual fill
    // [obj0..obj3] (the refill's FIFO copy shape); the flush.
    let slab = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("800");
    assert_eq!(slab.base_pfn, 800);
    let mut out = [0u64; 4];
    take_from_slab(&mut state, &mut model.page_data, a, 800, &mut out, 4);
    let sheaf_id = state.sheaf_pool.alloc(a, 4).unwrap();
    {
        let sheaf = state.sheaf_pool.get_mut(sheaf_id).unwrap();
        sheaf.objects[..4].copy_from_slice(&out);
        sheaf.size = 4;
    }
    // The flush: __kmem_cache_free_bulk(4 — all S800) → one group (the
    // tail-first take: obj3, obj2, obj1, obj0 — the chain head obj0,
    // tail obj3, cnt 4) → __slab_free: S800 was partial (the freelist
    // 4→... non-NULL) → was_full false; new_inuse 0 → took_lock;
    // on_node_partial true; the nr_partial 1 < 5 → NO discard → the
    // empty slab stays: the freelist = the flushed chain merged onto
    // the old head 4 (0→1→2→3→4→...→63), inuse 0.
    sheaf_flush_unused(&mut state, &mut model, a, sheaf_id).unwrap();
    assert_eq!(state.sheaf_pool.get(sheaf_id).unwrap().size, 0);
    let idx = state.table.find_by_pfn(800).unwrap();
    let e = state.table.entry(idx).unwrap();
    assert_eq!(e.inuse, 0);
    assert_eq!(e.freelist_head, 0, "the chain head = the last taken");
    assert_eq!(
        state
            .table
            .get_freepointer(&model.page_data, idx, 0)
            .unwrap(),
        1
    );
    assert_eq!(
        state
            .table
            .get_freepointer(&model.page_data, idx, 3)
            .unwrap(),
        4,
        "the merge onto the old freelist"
    );
    assert!(e.on_partial);
    assert_eq!(state.node_lists[a as usize].partial_len(), 1);

    // The size-0 flush (the no-op) + the free_empty_sheaf release.
    sheaf_flush_unused(&mut state, &mut model, a, sheaf_id).unwrap();
    free_empty_sheaf(&mut state, &mut model, &zonelist, sheaf_id).unwrap();
    assert_eq!(
        state.sheaf_pool.get(sheaf_id),
        Err(SlabError::SheafIdInvalid(sheaf_id))
    );

    // Phase 2 (the multi-group bulk): S800 take 1 via the partial-HEAD
    // take (inuse 1, the freelist head 1); S801 take 1 (inuse 1, the
    // partial HEAD → len 2). p = [S800.obj0, S801.obj0] → TWO groups
    // (the tail take S801.obj0 → group 1; the round 2 → S800.obj0 →
    // group 2) → two __slab_free calls (both stay on partial — the
    // nr_partial 2 < 5).
    let obj = get_from_partial_node(&mut state, &mut model, a)
        .unwrap()
        .expect("the S800 head take");
    assert_eq!(
        obj,
        object_address(800, 64, 0),
        "the S800 freelist head 0..."
    );
    let slab2 = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("801");
    assert_eq!(slab2.base_pfn, 801);
    let mut out2 = [0u64; 1];
    take_from_slab(&mut state, &mut model.page_data, a, 801, &mut out2, 1);
    assert_eq!(state.node_lists[a as usize].partial_len(), 2);
    // Hmm — the partial HEAD after the S801 add = P801 — but the S800
    // take above used the head... (the S800 take ran BEFORE the S801
    // add — the head was P800 ✓). Now p = [S800.obj0, S801.obj0]:
    // the tail take = S801.obj0 (group 1); round 2 = S800.obj0
    // (group 2).
    let mut p = [object_address(800, 64, 0), object_address(801, 64, 0)];
    __kmem_cache_free_bulk(&mut state, &mut model, a, &mut p).unwrap();
    // S801: inuse 0, the freelist head 0, next[0] = 1 (the old head),
    // on partial (no manipulation — the nr_partial 2 < 5).
    let i801 = state.table.find_by_pfn(801).unwrap();
    let e = state.table.entry(i801).unwrap();
    assert_eq!(e.inuse, 0);
    assert_eq!(e.freelist_head, 0);
    assert_eq!(
        state
            .table
            .get_freepointer(&model.page_data, i801, 0)
            .unwrap(),
        1
    );
    assert!(e.on_partial);
    // S800: inuse 0, the freelist head 0, next[0] = 1 (the old head —
    // the head after the earlier take was 1), on partial.
    let i800 = state.table.find_by_pfn(800).unwrap();
    let e = state.table.entry(i800).unwrap();
    assert_eq!(e.inuse, 0);
    assert_eq!(e.freelist_head, 0);
    assert_eq!(
        state
            .table
            .get_freepointer(&model.page_data, i800, 0)
            .unwrap(),
        1
    );
    assert!(e.on_partial);
    // The partial list unchanged (no manipulation).
    assert_eq!(state.node_lists[a as usize].partial_len(), 2);
}

// ===========================================================================
// SH12: the replace_empty_main unit flows (the gates + the spare swap
// + the barn exchange).
// ===========================================================================

#[test]
fn sh12_replace_unit_flows() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    let (a, _b) = setup_ab(&mut state);
    let zonelist = ZONELIST;
    state.barns[a as usize].allocated = true;

    // The capacity-0 gate (the bootstrap back off): A2 capacity 0.
    let a2 = state
        .registry
        .insert(test_cache(
            "no-sheaf",
            64,
            64,
            0,
            gfp::GFP_COMP,
            oo(0, 64),
            oo(0, 64),
            0,
        ))
        .unwrap();
    state.cache_sheaves[a2 as usize].percpu[0].main = SHEAF_BOOTSTRAP;
    assert!(state.sheaf_trylock(a2), "caller holds the lock");
    assert_eq!(
        __pcs_replace_empty_main(
            &mut state,
            &mut model,
            &zonelist,
            a2,
            0,
            0,
            SLAB_ALLOC_DEFAULT
        )
        .unwrap(),
        None,
        "the cache_has_sheaves gate"
    );
    assert!(
        !state.sheaf_locks[a2 as usize].held,
        "helper unlocked on back off"
    );

    // The barn-NULL back off (A's barn NOT allocated).
    state.barns[a as usize].allocated = false;
    let m = state.sheaf_pool.alloc(a, 4).unwrap();
    state.cache_sheaves[a as usize].percpu[0].main = m;
    assert!(state.sheaf_trylock(a), "caller holds the lock");
    assert_eq!(
        __pcs_replace_empty_main(
            &mut state,
            &mut model,
            &zonelist,
            a,
            0,
            0,
            SLAB_ALLOC_DEFAULT
        )
        .unwrap(),
        None,
        "the barn NULL back off"
    );
    assert!(
        !state.sheaf_locks[a as usize].held,
        "helper unlocked on back off"
    );
    state.barns[a as usize].allocated = true;

    // The spare swap (step 2): spare with objects → swap + return.
    let spare = state.sheaf_pool.alloc(a, 4).unwrap();
    {
        let sheaf = state.sheaf_pool.get_mut(spare).unwrap();
        sheaf.objects[0] = 0xDEAD;
        sheaf.size = 1;
    }
    state.cache_sheaves[a as usize].percpu[0].spare = spare;
    let main_before = state.cache_sheaves[a as usize].percpu[0].main;
    assert!(state.sheaf_trylock(a), "caller holds the lock");
    assert_eq!(
        __pcs_replace_empty_main(
            &mut state,
            &mut model,
            &zonelist,
            a,
            0,
            0,
            SLAB_ALLOC_DEFAULT
        )
        .unwrap(),
        Some(()),
        "the spare swap"
    );
    assert!(
        state.sheaf_locks[a as usize].held,
        "Some keeps the lock held"
    );
    state.sheaf_unlock(a).unwrap();
    assert_eq!(state.cache_sheaves[a as usize].percpu[0].main, spare);
    assert_eq!(state.cache_sheaves[a as usize].percpu[0].spare, main_before);

    // The barn exchange (step 4): the barn full sheaf → main; the
    // empty main → the barn empty list.
    state.cache_sheaves[a as usize].percpu[0].spare = SHEAF_NONE;
    let barn_full = state.sheaf_pool.alloc(a, 4).unwrap();
    state.barns[a as usize].put_full_sheaf(barn_full).unwrap();
    let main_now = state.cache_sheaves[a as usize].percpu[0].main;
    assert!(state.sheaf_trylock(a), "caller holds the lock");
    assert_eq!(
        __pcs_replace_empty_main(
            &mut state,
            &mut model,
            &zonelist,
            a,
            0,
            0,
            SLAB_ALLOC_DEFAULT
        )
        .unwrap(),
        Some(())
    );
    state.sheaf_unlock(a).unwrap();
    assert_eq!(state.cache_sheaves[a as usize].percpu[0].main, barn_full);
    assert_eq!(state.barns[a as usize].nr_full(), 0);
    assert_eq!(state.barns[a as usize].nr_empty(), 1);
    assert_eq!(
        state.barns[a as usize].get_empty_sheaf(true).unwrap(),
        Some(main_now)
    );
}

// ===========================================================================
// KM1/KM2: the kmalloc_objs primitive (the vmalloc_init unlock — first
// piece; design §3.19 M-B.16c deferred list). Hand-derived from the
// frozen baseline: size_mul (overflow.h:330-338 — saturates SIZE_MAX on
// overflow), __alloc_objs (slab.h:1078-1092 — the PRODUCT through
// size_mul, then kmalloc), kmalloc_objs (slab.h:1136-1137), the
// kmalloc entry's NUMA_NO_NODE default (slub.c:5520), the consumer
// vmap_init_nodes (mm/vmalloc.c:5472 — kmalloc_objs(*vn, n,
// GFP_NOWAIT)). The success derivation = the SH3 charging derivation
// (B bootstrap → replace gate → slow path → new_slab @300 → object 0).
// ===========================================================================

#[test]
fn km1_size_mul_saturation() {
    // The plain product (overflow.h:334-336 — check_mul_overflow ok).
    assert_eq!(size_mul(8, 8), 64);
    assert_eq!(size_mul(0, 123), 0);
    // The exact boundary (u32::MAX * 1 — no overflow, returns exact).
    assert_eq!(size_mul(1, u32::MAX), u32::MAX);
    // The saturation (2^32 > u32::MAX → SIZE_MAX-equivalent; the
    // baseline saturates at SIZE_MAX — both exceed
    // KMALLOC_MAX_CACHE_SIZE, so the kmalloc outcome is equivalent).
    assert_eq!(size_mul(1 << 16, 1 << 16), u32::MAX);
    assert_eq!(size_mul(u32::MAX, 2), u32::MAX);
    // The const context (the baseline is __always_inline const-foldable;
    // the crate's size_mul is const).
    const C: u32 = size_mul(8, 8);
    assert_eq!(C, 64);
}

#[test]
fn km2_kmalloc_objs_product_decode() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    seed_blocks(&mut model, 300, 2);
    let (_a, b) = setup_ab(&mut state);
    let zonelist = ZONELIST;

    // The obj_size 0 boundary (the product 0 → the charging zero gate).
    assert_eq!(
        kmalloc_objs(
            &mut state,
            &mut model,
            &zonelist,
            0,
            8,
            GFP_KERNEL,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        ),
        Err(SlabError::KmallocChargeZero)
    );

    // The product overflow (2^32 → saturates → u32::MAX → the LARGE
    // path → get_order(u32::MAX) = fls((2^32-2)>>12) = fls(0xFFFFF) =
    // 20 > MAX_PAGE_ORDER 10 → Ok(None) — the baseline kmalloc(SIZE_MAX)
    // also fails → NULL (vmap_init_nodes' pr_err path); the saturation
    // equivalence is recorded at size_mul.
    assert_eq!(
        kmalloc_objs(
            &mut state,
            &mut model,
            &zonelist,
            1 << 20,
            1 << 12,
            GFP_KERNEL,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        ),
        Ok(None)
    );

    // The PRODUCT drives the decode (not either factor): 128*4 = 512
    // → idx 9 (kmalloc-512) — not populated (the map has only
    // Normal[6]); the factors alone would decode idx 7 (128) / idx 1
    // (size 4) — the pin discriminates.
    assert_eq!(
        kmalloc_objs(
            &mut state,
            &mut model,
            &zonelist,
            128,
            4,
            GFP_KERNEL,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        ),
        Err(SlabError::KmallocCacheMissing(0, 9)),
        "the product 512 → Normal[9] not populated"
    );

    // The success (the SH3 derivation): 8*8 = 64 → B (kmalloc-64,
    // bootstrap main) → replace gate → slow path → new_slab → the o0
    // slab @300 → object 0.
    init_percpu_sheaves(&mut state, &mut model, &zonelist, b).unwrap();
    let obj = kmalloc_objs(
        &mut state,
        &mut model,
        &zonelist,
        8,
        8,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("the alloc succeeds");
    assert_eq!(obj, object_address(300, 64, 0), "the new_slab object 0");
    let b_idx = state.table.find_by_pfn(300).unwrap();
    let e = state.table.entry(b_idx).unwrap();
    assert_eq!(e.cache_id, b);
    assert_eq!(e.inuse, 1);
    assert!(e.on_partial);
    assert_eq!(state.vmstat.unreclaimable_b, 4096);

    // The second call: B's partial has the slab → the partial take
    // (object 1) — no new buddy block, no vmstat growth.
    let obj2 = kmalloc_objs(
        &mut state,
        &mut model,
        &zonelist,
        8,
        8,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("the alloc succeeds");
    assert_eq!(obj2, object_address(300, 64, 1), "the partial take");
    assert_eq!(state.table.entry(b_idx).unwrap().inuse, 2);
    assert_eq!(state.vmstat.unreclaimable_b, 4096, "no new slab");
}

// ===========================================================================
// LP1-LP4: the large-kmalloc path (___kmalloc_large_node — slub.c:
// 5422-5450; the M-B.19b vmalloc_init unlock). Hand-derived from the
// frozen baseline: the order = get_order(size) (:5426; getorder.h),
// the bug-mask guard (:5428-5430), __GFP_COMP (:5432), the node branch
// (:5434-5438), the vmstat + __SetPageLargeKmalloc (:5440-5444 —
// UNCONDITIONAL unreclaimable, no RECLAIMABLE decode). The struct-size
// facts (the probe — tools/reference/vmalloc_struct_sizes.sh):
// sizeof(vmap_node) = 6272, the product 4 × 6272 = 25088 > 8192 → the
// LARGE path (the compile-time-proven branch); get_order(25088) = 3.
// ===========================================================================

/// Seed one block of `order` at `pfn` (the seed_blocks pattern — the
/// pageblock mt seeded for the rmqueue migratetype read).
fn seed_order(model: &mut Model, pfn: u64, order: usize) {
    model
        .oracle_seed_buddy_block(seed_zone(pfn), order, MIGRATE_UNMOVABLE as usize, pfn)
        .unwrap();
}

#[test]
fn lp1_large_path_success_order2() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    // The o2 supply @400 (the only block ≥ order 2 — the o0 seeds
    // cannot serve: __rmqueue_smallest scans UP from the requested
    // order; the UNMOVABLE fallbacks R/M empty).
    seed_order(&mut model, 400, 2);
    let zonelist = ZONELIST;

    // 8193 → get_order = fls((8193-1)>>12) = fls(2) = 2 → the walk:
    // rmqueue(2) — pcp_allowed_order(2) = 2 ≤ 3 → the pcp pass-through
    // (D19 batch-1) → __rmqueue_smallest(2, U) → the o2 head @400 →
    // expand (order == requested — no split).
    let addr = kmalloc_charge(
        &mut state,
        &mut model,
        &zonelist,
        8193,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("the large alloc succeeds");
    // page_address ≡ base_pfn << 12 (the identity convention).
    assert_eq!(addr, 400u64 << 12);
    // The vmstat: UNCONDITIONAL unreclaimable +PAGE_SIZE << order
    // (:5441-5442 — no RECLAIMABLE decode on the large path).
    assert_eq!(state.vmstat.unreclaimable_b, 4096u64 << 2);
    // __SetPageLargeKmalloc (:5443): the range (400, 4).
    assert_eq!(state.large_kmalloc.len(), 1);
    assert_eq!(state.large_kmalloc.range_at(0), Some((400, 4)));
    for p in 400..404 {
        assert!(state.large_kmalloc.contains(p), "pfn {p} marked");
    }
    assert!(!state.large_kmalloc.contains(404));
    assert!(!state.large_kmalloc.contains(399));
    // The buddy supply consumed (the o2 list empty — conservation).
    assert!(model
        .rmqueue(ZONE_DMA, 2, 0, MIGRATE_UNMOVABLE)
        .unwrap()
        .is_none());
}

#[test]
fn lp2_order_boundary_max_allowed_overflow_none() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    // The o10 supply @0x8000 (the zone range 0..0x10000 — the block
    // spans 32768..33791 ✓).
    seed_order(&mut model, 0x8000, 10);
    let zonelist = ZONELIST;

    // (a) size = KMALLOC_MAX_SIZE (1<<22): get_order = fls((2^22-1)>>12)
    // = fls(1023) = 10 == MAX_PAGE_ORDER → ALLOWED → the o10 hit.
    // rmqueue(10): pcp_allowed_order(10) = false → rmqueue_buddy
    // DIRECT (> costly order) → __rmqueue_smallest(10, U) → @0x8000.
    let addr = kmalloc_charge(
        &mut state,
        &mut model,
        &zonelist,
        1 << 22,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("the order-10 large alloc succeeds");
    assert_eq!(addr, 0x8000u64 << 12);
    assert_eq!(state.vmstat.unreclaimable_b, 4096u64 << 10);
    assert_eq!(state.large_kmalloc.range_at(0), Some((0x8000, 1024)));

    // (b) size = KMALLOC_MAX_SIZE + 1: get_order = fls(2^22 >> 12) =
    // fls(1024) = 11 > MAX_PAGE_ORDER → Ok(None) (the baseline NULL —
    // no zone's free_area covers an order above the maximum).
    assert_eq!(
        kmalloc_charge(
            &mut state,
            &mut model,
            &zonelist,
            (1 << 22) + 1,
            GFP_KERNEL,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        ),
        Ok(None)
    );
    // The table unchanged (the None path records nothing).
    assert_eq!(state.large_kmalloc.len(), 1);
}

#[test]
fn lp3_consumer_product_vmap_init_nodes() {
    // The vmap_init_nodes shape (mm/vmalloc.c:5472 — kmalloc_objs(*vn,
    // n=4, GFP_NOWAIT); sizeof(vmap_node) = 6272 — the probe).
    assert_eq!(GFP_NOWAIT, 0x2800, "__GFP_KSWAPD_RECLAIM|__GFP_NOWARN");
    // The kmalloc_fix_flags dead argument: GFP_NOWAIT bits 11/13 ⊂
    // GFP_BITS_MASK, no DMA32/HIGHMEM → the bug-mask intersection 0.
    assert_eq!(GFP_NOWAIT & GFP_SLAB_BUG_MASK, 0);

    let mut state = SlubState::new();
    let mut model = seeded_model();
    // The o3 supply @504 (get_order(25088) = fls((25088-1)>>12) =
    // fls(6) = 3; the aligned block spans 504..511 — pageblock 0 ✓;
    // the object seed's C-structural alignment guard REJECTS the
    // count-era 500).
    seed_order(&mut model, 504, 3);
    let zonelist = ZONELIST;

    // 6272 × 4 = 25088 → the large path → order 3 → the o3 hit. The
    // zone decode: GFP_NOWAIT|COMP = 0x42800 & 0xF = 0 → ZONE_NORMAL.
    let addr = kmalloc_objs(
        &mut state,
        &mut model,
        &zonelist,
        6272,
        4,
        GFP_NOWAIT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("the vmap_node array alloc succeeds");
    assert_eq!(addr, 504u64 << 12);
    assert_eq!(state.vmstat.unreclaimable_b, 4096u64 << 3);
    assert_eq!(state.large_kmalloc.range_at(0), Some((504, 8)));
    assert!(state.large_kmalloc.contains(511));
    assert!(!state.large_kmalloc.contains(512));
}

#[test]
fn lp4_guards_bugmask_node_table() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    seed_order(&mut model, 400, 2);
    let zonelist = ZONELIST;

    // The bug-mask guard FIRST (the baseline's order of operations —
    // the warn fires before the allocation attempt; the model fails
    // loud — the new_slab SlabBugFlags precedent).
    assert_eq!(
        kmalloc_charge(
            &mut state,
            &mut model,
            &zonelist,
            8193,
            gfp::GFP_DMA32,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        ),
        Err(SlabError::SlabBugFlags(gfp::GFP_DMA32))
    );
    // The node boundary (the alloc_slab_page precedent: node ∉ {-1, 0}
    // → fail-loud; the baseline's node-1 zonelist on a single-node
    // system yields NULL — outcome-equivalence recorded).
    assert_eq!(
        kmalloc_charge(
            &mut state,
            &mut model,
            &zonelist,
            8193,
            GFP_KERNEL,
            SLAB_ALLOC_DEFAULT,
            1
        ),
        Err(SlabError::UnexpectedNode(1))
    );
    // The table overflow (LARGE_KMALLOC_CAP 16 — fail-loud, the
    // page-state precedent).
    for i in 0..16 {
        state.large_kmalloc.record(1000 + i as u64, 0).unwrap();
    }
    assert_eq!(
        state.large_kmalloc.record(2000, 0),
        Err(SlabError::LargeKmallocTableOverflow)
    );
}

#[test]
fn sh13_alloc_from_pcs_lock_contention() {
    let mut state = SlubState::new();
    let mut model = seeded_model();
    let (a, _b) = setup_ab(&mut state);
    let zonelist = ZONELIST;
    // A main sheaf holding one object.
    let main = state.sheaf_pool.alloc(a, 4).unwrap();
    {
        let sheaf = state.sheaf_pool.get_mut(main).unwrap();
        sheaf.objects[0] = 0xBEEF;
        sheaf.size = 1;
    }
    state.cache_sheaves[a as usize].percpu[0].main = main;

    // Contended: alloc_from_pcs declines without popping.
    assert!(state.sheaf_trylock(a));
    assert_eq!(
        alloc_from_pcs(
            &mut state,
            &mut model,
            &zonelist,
            a,
            0,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        )
        .unwrap(),
        None
    );
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 1);
    assert!(state.sheaf_locks[a as usize].held);

    // Released: the pop proceeds and the lock is balanced.
    state.sheaf_unlock(a).unwrap();
    assert_eq!(
        alloc_from_pcs(
            &mut state,
            &mut model,
            &zonelist,
            a,
            0,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE
        )
        .unwrap(),
        Some(0xBEEF)
    );
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0);
    assert_eq!(state.cpu.preempt_depth, 0);
    assert!(!state.sheaf_locks[a as usize].held);
}
