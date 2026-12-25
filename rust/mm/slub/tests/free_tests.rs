// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13c.3 — the pcs-level free-path pins (design §3.13). The
//! expected values are HAND-DERIVED from the frozen baseline
//! (v7.3.9 `d88db0afbbce`): `mm/slub.c` (kmem_cache_free :6704-6725,
//! slab_free :6591-6605, free_to_pcs :6096-6118, can_free_to_pcs
//! :6319-6368, __pcs_replace_full_main :5965-6089,
//! __pcs_install_empty_sheaf :5925-5959, __sheaf_flush_main_batch
//! :2918-2944, sheaf_flush_main :2946-2958, sheaf_try_flush_main
//! :2961-2982, PCS_BATCH_MAX :2903, barn_replace_full_sheaf
//! :3259-3295, slab_free_hook :2668+, get_from_partial_node :3890-
//! 3949). The buddy interaction uses the seeded host model (the
//! M-B.11d-d TEST_CAP 64 pattern).

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};
use memblock::RegionList;
use slub::cache::{calculate_min_partial, KmemCache, SLAB_KMALLOC, SLAB_TYPESAFE_BY_RCU};
use slub::free::{
    __free_to_pcs_batch, __pcs_install_empty_sheaf, __pcs_replace_full_main,
    __sheaf_flush_main_batch, can_free_to_pcs, free_to_pcs, kmem_cache_free, kmem_cache_free_bulk,
    sheaf_flush_main, sheaf_try_flush_main, PCS_BATCH_MAX,
};
use slub::geometry::{KmemCacheOrderObjects, OO_SHIFT};
use slub::gfp;
use slub::kmalloc::KmallocCacheType;
use slub::ksize::{__ksize, ksize, slab_ksize, ZERO_SIZE_PTR};
use slub::sheaf::{
    alloc_from_pcs_bulk, get_from_partial_node, init_percpu_sheaves, kmem_cache_alloc_bulk,
    new_slab, Barn, BarnReplaceResult, SlubState, GFP_KERNEL, SHEAF_BOOTSTRAP, SHEAF_NONE,
};
use slub::slab::{
    alloc_from_new_slab, object_address, SlabError, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT,
};
use slub::slabmem;

/// B4a: the record view (replaces the deleted side-table snapshot) —
/// the `struct slab` mirror fields read from the buddy memmap record
/// through `slub::slabmem` (docs/design/backing-owned-pages.md §7).
struct SlabView {
    inuse: u32,
    on_partial: bool,
    freelist_head: i32,
}

fn slab_view(model: &buddy::BuddyObjModel<'_>, pfn: u64) -> SlabView {
    SlabView {
        inuse: slub::slabmem::inuse(model, pfn).unwrap(),
        on_partial: slub::slabmem::on_partial(model, pfn).unwrap(),
        freelist_head: slub::slabmem::freelist_head(model, pfn).unwrap(),
    }
}

/// The host-test buddy instantiation (F.4d: the OBJECT model — the
/// runtime-owner re-anchor; the fixture is a 16 MiB single-zone (DMA)
/// layout with real page objects; pfns 0..0x1000, the seeds all live
/// below 4096 (the fixture bound — fail-loud via the arena).
type Model = BuddyObjModel<'static>;

/// Synthetic stable zone-base identity address (the count-mirror
/// fixture convention — links are address-compared, never
/// dereferenced; the arena blocks are REAL — leaked-heap sparse).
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

/// The exact (order, objects) pack (the c.1 pin pattern).
fn oo(order: u32, objects: u32) -> KmemCacheOrderObjects {
    KmemCacheOrderObjects {
        x: (order << OO_SHIFT) + objects,
    }
}

/// A test cache (the sheaf_tests pattern + the min_partial
/// computation).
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

/// The seeded model (the c.1 pattern — F.4d: the object model over a
/// 16 MiB single-ZONE_DMA layout, max_low = 0x1000; the mobility gate
/// is FALSE (present 4096 >= PAGEBLOCK_NR_PAGES * MIGRATE_TYPES =
/// 3072 — the same fold the count fixture's default encoded).
fn seeded_model() -> Model {
    let mut memory = RegionList::new();
    memory.add(0, 16 << 20).unwrap();
    let spans = zone_spans(&memory, 0x1000);
    let arena = PageArena::new(sparse_backing(&memory));
    let mut m = BuddyObjModel::new(ZONE_BASE, arena, page_window(), &spans, false);
    m.memmap_init(&memory, 0x1000).unwrap();
    m.memmap_init_reserved_pages(&RegionList::new(), 0x1000)
        .unwrap();
    m
}

/// Seed n o0 blocks (the fixture zone, mt UNMOVABLE) at the base pfn
/// (the object `oracle_seed_buddy_block` — the harness
/// apply_initial_lists: set_buddy_order + tail insert + accounting +
/// the pageblock-map coherence write — no separate seed_pageblock_mt
/// leg).
fn seed_blocks(model: &mut Model, base: u64, n: usize) {
    for i in 0..n {
        model
            .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, base + i as u64)
            .unwrap();
    }
}

/// The standard A/B pair (the sheaf_tests pattern): A = capacity 4,
/// B = the kmalloc-64 charging target (bootstrap-initialized). Returns
/// (A_id, B_id).
fn setup_ab(state: &mut SlubState, model: &mut Model, zonelist: &[usize]) -> (u32, u32) {
    let a = state
        .registry
        .insert(test_cache(
            "free-a",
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
    // B's bootstrap init (the capacity-0 caches — the sentinel main;
    //  the charging discipline: the alloc_from_pcs guard).
    init_percpu_sheaves(state, model, zonelist, b).unwrap();
    (a, b)
}

/// The take wrapper (the c.1 alloc_from_new_slab with the state
/// plumbing).
fn take_from_slab(
    state: &mut SlubState,
    model: &mut buddy::BuddyObjModel<'_>,
    cache_id: u32,
    base_pfn: u64,
    out: &mut [u64],
    count: u32,
) {
    let s = *state.registry.get(cache_id).unwrap();
    alloc_from_new_slab(
        model,
        &mut state.node_lists[cache_id as usize],
        &s,
        base_pfn,
        out,
        count,
    )
    .unwrap();
}

/// The main-sheaf setup: allocate a pool sheaf (capacity 4) + set
/// percpu[0].main + the barn allocated. Returns the sheaf id.
fn setup_main(state: &mut SlubState, cache_id: u32) -> u32 {
    let id = state.sheaf_pool.alloc(cache_id, 4).unwrap();
    state.cache_sheaves[cache_id as usize].percpu[0].main = id;
    state.barns[cache_id as usize].allocated = true;
    id
}

// ===========================================================================
// SF1: can_free_to_pcs + free_to_pcs (the push + the guards).
// ===========================================================================

#[test]
fn sf1_free_to_pcs_push() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 900, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, _b) = setup_ab(&mut state, &mut model, &zonelist);
    let main = setup_main(&mut state, a);

    // The slab: new_slab(A) → block 900.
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
    .expect("block 900");
    assert_eq!(slab.base_pfn, 900);
    let idx = 900;

    // can_free_to_pcs: pfmemalloc false → true (the single-node node
    //  check ≡ passes — recorded).
    assert!(can_free_to_pcs(&model, idx).unwrap());
    // pfmemalloc true → false.
    slabmem::set_pfmemalloc(&mut model, idx).unwrap();
    assert!(!can_free_to_pcs(&model, idx).unwrap());
    slabmem::clear_pfmemalloc(&mut model, idx).unwrap();

    // free_to_pcs: main size 0 < capacity 4 → push (objects[0], size 1)
    // — the LIFO sequence + the full gate (size 4).
    let obj0 = object_address(900, 64, 0);
    assert!(free_to_pcs(&mut state, &mut model, &zonelist, a, obj0, true).unwrap());
    let sheaf = state.sheaf_pool.get(main).unwrap();
    assert_eq!(sheaf.size, 1);
    assert_eq!(sheaf.objects[0], obj0);
    for (i, idx_obj) in (1..4).enumerate() {
        assert!(free_to_pcs(
            &mut state,
            &mut model,
            &zonelist,
            a,
            object_address(900, 64, idx_obj),
            true
        )
        .unwrap());
        assert_eq!(
            state.sheaf_pool.get(main).unwrap().size,
            idx_obj + 1,
            "the push count (obj0 + the loop)"
        );
        assert_eq!(
            state.sheaf_pool.get(main).unwrap().objects[i + 1],
            object_address(900, 64, idx_obj)
        );
    }
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 4, "the full gate");

    // The bootstrap main (capacity 0): the size-0 == capacity-0 gate →
    //  the replace → the cache_has_sheaves gate → None → false.
    let a2 = state
        .registry
        .insert(test_cache(
            "boot",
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
    assert!(!free_to_pcs(&mut state, &mut model, &zonelist, a2, obj0, true).unwrap());

    // The init discipline guard (main NONE).
    let a3 = state
        .registry
        .insert(test_cache(
            "uninit",
            64,
            64,
            0,
            gfp::GFP_COMP,
            oo(0, 64),
            oo(0, 64),
            4,
        ))
        .unwrap();
    assert_eq!(
        free_to_pcs(&mut state, &mut model, &zonelist, a3, obj0, true),
        Err(SlabError::SheafIdInvalid(SHEAF_NONE))
    );
}

// ===========================================================================
// SF2: __pcs_install_empty_sheaf (the four branches).
// ===========================================================================

#[test]
fn sf2_install_empty_sheaf() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, _b) = setup_ab(&mut state, &mut model, &zonelist);
    state.barns[a as usize].allocated = true;

    // Branch 1 (the expected case): spare NONE → spare = main; main = empty.
    let main = setup_main(&mut state, a);
    let empty = state.sheaf_pool.alloc(a, 4).unwrap();
    __pcs_install_empty_sheaf(&mut state, a, 0, empty).unwrap();
    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_eq!(pcs.main, empty);
    assert_eq!(pcs.spare, main);

    // Branch 2 (main has space): barn_put_empty(empty); main unchanged.
    let m2 = state.sheaf_pool.alloc(a, 4).unwrap();
    let e2 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.cache_sheaves[a as usize].percpu[0].main = m2;
    state.cache_sheaves[a as usize].percpu[0].spare = e2; // (spare present)
                                                          // main size 0 < capacity 4 → branch 2.
    let e2b = state.sheaf_pool.alloc(a, 4).unwrap();
    __pcs_install_empty_sheaf(&mut state, a, 0, e2b).unwrap();
    assert_eq!(
        state.cache_sheaves[a as usize].percpu[0].main, m2,
        "unchanged"
    );
    assert_eq!(state.barns[a as usize].nr_empty(), 1);

    // Branch 3 (main full, spare has space): swap + barn_put_empty.
    let m3 = state.sheaf_pool.alloc(a, 4).unwrap();
    let s3 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.sheaf_pool.get_mut(m3).unwrap().size = 4; // full
    state.sheaf_pool.get_mut(s3).unwrap().size = 1; // has space
    state.cache_sheaves[a as usize].percpu[0].main = m3;
    state.cache_sheaves[a as usize].percpu[0].spare = s3;
    let barn_empty_before = state.barns[a as usize].nr_empty();
    let e3 = state.sheaf_pool.alloc(a, 4).unwrap();
    __pcs_install_empty_sheaf(&mut state, a, 0, e3).unwrap();
    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_eq!(pcs.main, s3, "the swap");
    assert_eq!(pcs.spare, m3, "the swap");
    assert_eq!(state.barns[a as usize].nr_empty(), barn_empty_before + 1);

    // Branch 4 (both full): barn_put_full(main); main = empty.
    let m4 = state.sheaf_pool.alloc(a, 4).unwrap();
    let s4 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.sheaf_pool.get_mut(m4).unwrap().size = 4;
    state.sheaf_pool.get_mut(s4).unwrap().size = 4;
    state.cache_sheaves[a as usize].percpu[0].main = m4;
    state.cache_sheaves[a as usize].percpu[0].spare = s4;
    let barn_full_before = state.barns[a as usize].nr_full();
    let e4 = state.sheaf_pool.alloc(a, 4).unwrap();
    __pcs_install_empty_sheaf(&mut state, a, 0, e4).unwrap();
    assert_eq!(state.cache_sheaves[a as usize].percpu[0].main, e4);
    assert_eq!(state.barns[a as usize].nr_full(), barn_full_before + 1);
    // The full list: the LIFO — m4 (the last push) = the head.
    assert_eq!(
        state.barns[a as usize]
            .replace_empty_sheaf(999, true)
            .unwrap(),
        Some(m4)
    );
}

// ===========================================================================
// SF3: __pcs_replace_full_main (the flows).
// ===========================================================================

#[test]
fn sf3_replace_full_main() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 900, 3);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, b) = setup_ab(&mut state, &mut model, &zonelist);

    // Gate 1: capacity 0 → None.
    let a2 = state
        .registry
        .insert(test_cache(
            "boot",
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
    // The pin calling discipline: the caller holds the sheaf lock.
    assert!(state.sheaf_trylock(a2), "the entry lock");
    let r = __pcs_replace_full_main(&mut state, &mut model, &zonelist, a2, 0, true).unwrap();
    // The None contract: the helper returned with the lock RELEASED.
    assert!(state.sheaf_unlock(a2).is_err(), "the None leg unlocks");
    assert_eq!(r, None, "the cache_has_sheaves gate");

    // Gate 2: barn NULL → None.
    let main = setup_main(&mut state, a);
    state.barns[a as usize].allocated = false;
    // The pin calling discipline: the caller holds the sheaf lock.
    assert!(state.sheaf_trylock(a), "the entry lock");
    let r = __pcs_replace_full_main(&mut state, &mut model, &zonelist, a, 0, true).unwrap();
    // The None contract: the helper returned with the lock RELEASED.
    assert!(state.sheaf_unlock(a).is_err(), "the None leg unlocks");
    assert_eq!(r, None, "the barn NULL gate");
    state.barns[a as usize].allocated = true;

    // Flow 1: spare NONE + barn empty → spare = main; main = empty.
    let e1 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.barns[a as usize].put_empty_sheaf(e1).unwrap();
    // The pin calling discipline: the caller holds the sheaf lock.
    assert!(state.sheaf_trylock(a), "the entry lock");
    let r = __pcs_replace_full_main(&mut state, &mut model, &zonelist, a, 0, true).unwrap();
    // The Some contract: the helper kept the lock held.
    assert_eq!(r, Some(()), "flow 1: the barn empty became main");
    assert!(
        state.sheaf_locks[a as usize][0].held,
        "the Some leg keeps the lock"
    );
    state.sheaf_unlock(a).unwrap();
    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_eq!(pcs.main, e1);
    assert_eq!(pcs.spare, main);
    assert_eq!(state.barns[a as usize].nr_empty(), 0);

    // Flow 2: spare full + barn empty → the barn exchange (main0 →
    //  barn full; main = empty). (The spare = the flow-1 setup sheaf —
    //  set full for the spare-size gate.)
    let m2 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.cache_sheaves[a as usize].percpu[0].main = m2;
    state.sheaf_pool.get_mut(m2).unwrap().size = 4; // full
    state.sheaf_pool.get_mut(main).unwrap().size = 4; // the spare full
    let e2 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.barns[a as usize].put_empty_sheaf(e2).unwrap();
    // The pin calling discipline: the caller holds the sheaf lock.
    assert!(state.sheaf_trylock(a), "the entry lock");
    let r = __pcs_replace_full_main(&mut state, &mut model, &zonelist, a, 0, true).unwrap();
    // The Some contract: the helper kept the lock held.
    assert_eq!(r, Some(()), "flow 2: the barn exchange");
    assert!(
        state.sheaf_locks[a as usize][0].held,
        "the Some leg keeps the lock"
    );
    state.sheaf_unlock(a).unwrap();
    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_eq!(pcs.main, e2, "the barn empty");
    assert_eq!(state.barns[a as usize].nr_full(), 1, "main0 → barn full");
    assert_eq!(state.barns[a as usize].nr_empty(), 0);

    // Flow 3: spare NONE + barn empty empty + the charging OK →
    //  alloc_empty → the install branch 1 (spare = main0; main = new).
    let m3 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.cache_sheaves[a as usize].percpu[0].main = m3;
    state.cache_sheaves[a as usize].percpu[0].spare = SHEAF_NONE;
    // The pin calling discipline: the caller holds the sheaf lock.
    assert!(state.sheaf_trylock(a), "the entry lock");
    let r = __pcs_replace_full_main(&mut state, &mut model, &zonelist, a, 0, true).unwrap();
    // The Some contract: the helper kept the lock held.
    assert_eq!(r, Some(()), "flow 3: the charged sheaf installed");
    assert!(
        state.sheaf_locks[a as usize][0].held,
        "the Some leg keeps the lock"
    );
    state.sheaf_unlock(a).unwrap();
    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_ne!(pcs.main, m3);
    assert_eq!(pcs.spare, m3, "the install branch 1");
    // The charging consumed a B slab object (B's new slab @900 — the
    //  first block; object 0).
    let b_idx = 900;
    assert_eq!(slabmem::cache_id(&model, b_idx).unwrap(), b);
    assert_eq!(slabmem::inuse(&model, b_idx).unwrap(), 1);

    // Flow 4: !allow_spin + the barn ENOMEM → alloc_empty → None.
    let m4 = state.sheaf_pool.alloc(a, 4).unwrap();
    let s4 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.sheaf_pool.get_mut(m4).unwrap().size = 4; // main full
    state.sheaf_pool.get_mut(s4).unwrap().size = 4; // spare full
    state.cache_sheaves[a as usize].percpu[0].main = m4;
    state.cache_sheaves[a as usize].percpu[0].spare = s4;
    // The barn: nr_full 1 (< MAX) + nr_empty 0 → ENOMEM → alloc_empty
    //  → !allow_spin → None ("alloc_empty_sheaf doesn't support
    //  !allow_spin").
    // The pin calling discipline: the caller holds the sheaf lock.
    assert!(state.sheaf_trylock(a), "the entry lock");
    let r = __pcs_replace_full_main(&mut state, &mut model, &zonelist, a, 0, false).unwrap();
    // The None contract: the helper returned with the lock RELEASED.
    assert!(state.sheaf_unlock(a).is_err(), "the None leg unlocks");
    assert_eq!(r, None, "the !allow_spin back-off");
    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_eq!(pcs.main, m4, "the pcs unchanged");
    assert_eq!(pcs.spare, s4);

    // Flow 5: the E2BIG spare-flush path: barn full at MAX + empty
    //  available + allow_spin → to_flush = spare; flush; install
    //  branch 1 (spare = main0; main = the flushed spare).
    let m5 = state.sheaf_pool.alloc(a, 4).unwrap();
    let s5 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.sheaf_pool.get_mut(m5).unwrap().size = 4;
    state.sheaf_pool.get_mut(s5).unwrap().size = 4;
    state.cache_sheaves[a as usize].percpu[0].main = m5;
    state.cache_sheaves[a as usize].percpu[0].spare = s5;
    // The spare's objects: REAL (the flush frees them — the slab
    //  accounting). S901 take 4 → the objects into the spare.
    let slab901 = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("block 901");
    assert_eq!(slab901.base_pfn, 901);
    let mut out = [0u64; 4];
    take_from_slab(&mut state, &mut model, a, 901, &mut out, 4);
    state.sheaf_pool.get_mut(s5).unwrap().objects[..4].copy_from_slice(&out);
    // The barn: full at MAX (the flow-2 m2 + 9 dummies = 10 — E2BIG)
    //  + 1 empty.
    for _ in 0..9 {
        let d = state.sheaf_pool.alloc(a, 4).unwrap();
        state.barns[a as usize].put_full_sheaf(d).unwrap();
    }
    let e5 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.barns[a as usize].put_empty_sheaf(e5).unwrap();
    // The pin calling discipline: the caller holds the sheaf lock.
    assert!(state.sheaf_trylock(a), "the entry lock");
    let r = __pcs_replace_full_main(&mut state, &mut model, &zonelist, a, 0, true).unwrap();
    // The Some contract: the helper kept the lock held.
    assert_eq!(r, Some(()), "flow 5: the E2BIG spare flush");
    assert!(
        state.sheaf_locks[a as usize][0].held,
        "the Some leg keeps the lock"
    );
    state.sheaf_unlock(a).unwrap();
    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_eq!(pcs.main, s5, "the flushed spare became the main");
    assert_eq!(pcs.spare, m5, "the install branch 1 (main0 → spare)");
    assert_eq!(
        state.sheaf_pool.get(s5).unwrap().size,
        0,
        "the flushed spare"
    );
    // S901: the flush returned the 4 objects (inuse 4 → 0; the chain
    //  merge: the head obj0, next[3] = 4 (the old freelist head);
    //  on partial — the nr_partial 1 < 5 → stay).
    let i901 = 901;
    let e = slab_view(&model, i901);
    assert_eq!(e.inuse, 0);
    assert_eq!(e.freelist_head, 0);
    assert_eq!(slabmem::get_freepointer(&model, i901, 64, 0, 3).unwrap(), 4);
    assert!(e.on_partial);
}

// ===========================================================================
// SF4: slab_free + kmem_cache_free (the fast/slow paths + the guards).
// ===========================================================================

#[test]
fn sf4_slab_free_and_entry() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 910, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, b) = setup_ab(&mut state, &mut model, &zonelist);
    let main = setup_main(&mut state, a);

    // S910: new_slab + take 2 (the objects 0, 1 "allocated").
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
    .expect("block 910");
    assert_eq!(slab.base_pfn, 910);
    let mut out = [0u64; 2];
    take_from_slab(&mut state, &mut model, a, 910, &mut out, 2);
    assert_eq!(out[0], object_address(910, 64, 0));
    assert_eq!(out[1], object_address(910, 64, 1));
    let idx = 910;

    // The FAST path: kmem_cache_free(obj0) → can_free true +
    //  free_to_pcs (main size 0 < 4) → the push (the slab untouched —
    //  the sheaf-held objects keep the inuse accounting — recorded).
    kmem_cache_free(&mut state, &mut model, &zonelist, a, out[0]).unwrap();
    let sheaf = state.sheaf_pool.get(main).unwrap();
    assert_eq!(sheaf.size, 1);
    assert_eq!(sheaf.objects[0], out[0]);
    assert_eq!(
        slabmem::inuse(&model, idx).unwrap(),
        2,
        "the slab untouched"
    );

    // The SLOW path 1: pfmemalloc → can_free false → __slab_free
    //  (inuse 2 → 1; the chain merge: next[obj1] = the old head 2;
    //  the head obj1).
    slabmem::set_pfmemalloc(&mut model, idx).unwrap();
    kmem_cache_free(&mut state, &mut model, &zonelist, a, out[1]).unwrap();
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 1);
    assert_eq!(e.freelist_head, 1, "the freed object = the new head");
    assert_eq!(
        slabmem::get_freepointer(&model, idx, 64, 0, 1).unwrap(),
        2,
        "the merge onto the old head"
    );
    slabmem::clear_pfmemalloc(&mut model, idx).unwrap();

    // A fresh object: the partial-head take (object 1 — the current
    //  head; inuse 1 → 2).
    let obj_x = get_from_partial_node(&mut state, &mut model, a)
        .unwrap()
        .expect("the head take");
    assert_eq!(obj_x, object_address(910, 64, 1));
    assert_eq!(slabmem::inuse(&model, idx).unwrap(), 2);

    // The SLOW path 2: main full + the barn NULL (the replace back-off
    //  → None) → free_to_pcs false → __slab_free (inuse 2 → 1; the
    //  head obj1; next[1] = 2 — the old head).
    state.sheaf_pool.get_mut(main).unwrap().size = 4; // full (arbitrary — the replace backs off before any flush)
    state.barns[a as usize].allocated = false;
    kmem_cache_free(&mut state, &mut model, &zonelist, a, obj_x).unwrap();
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 1);
    assert_eq!(e.freelist_head, 1);
    assert_eq!(slabmem::get_freepointer(&model, idx, 64, 0, 1).unwrap(), 2);
    // The main unchanged (the back-off — no flush).
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 4);

    // The guards: the cache mismatch + the object not in a slab.
    assert_eq!(
        kmem_cache_free(
            &mut state,
            &mut model,
            &zonelist,
            b,
            object_address(910, 64, 0)
        ),
        Err(SlabError::ObjectCacheMismatch(
            object_address(910, 64, 0),
            b,
            a
        ))
    );
    assert_eq!(
        kmem_cache_free(&mut state, &mut model, &zonelist, a, 0xDEAD_0000),
        Err(SlabError::SlabNotFound(0xDEAD_0000))
    );
}

/// The `discard` recheck against the retained-queue `reclaim`:
/// the TYPESAFE last-object free through `kmem_cache_free` must
/// reject on a full queue BEFORE the freelist/list/counter
/// mutation (`__slab_free` capacity gate), then defer exactly
/// once on the retry after a grace period, and release once at
/// the next one.
#[test]
fn discard_typesafe_last_free_queue_full_rejects_then_defers_once() {
    use slub::rcu::{synchronize_rcu, RcuKind, RCU_QUEUE_CAP};
    let mut model = seeded_model();
    seed_blocks(&mut model, 955, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let mut c = test_cache(
        "discard-rcu",
        64,
        64,
        SLAB_TYPESAFE_BY_RCU,
        gfp::GFP_COMP,
        oo(0, 2),
        oo(0, 2),
        4,
    );
    c.min_partial = 0;
    let a = state.registry.insert(c).unwrap();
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
    .expect("block 955");
    assert_eq!(slab.base_pfn, 955);
    let mut out = [0u64; 2];
    take_from_slab(&mut state, &mut model, a, 955, &mut out, 2);
    let idx = 955;
    let nr_slabs = state.node_lists[a as usize].nr_slabs;
    let charge = state.vmstat.unreclaimable_b;
    assert_ne!(charge, 0);
    // The slow path (the production pfmemalloc gate): the frees
    // go straight to __slab_free.
    slabmem::set_pfmemalloc(&mut model, idx).unwrap();
    // The first free: inuse 2 → 1, the full slab joins partial.
    kmem_cache_free(&mut state, &mut model, &zonelist, a, out[0]).unwrap();
    assert_eq!(state.node_lists[a as usize].partial_len(), 1);

    // A full queue behind the last-object free.
    for _ in 0..RCU_QUEUE_CAP {
        let sheaf = state.sheaf_pool.alloc(a, 4).unwrap();
        state.rcu.call_rcu(RcuKind::SheafNoBarn(sheaf, a)).unwrap();
    }
    assert_eq!(
        kmem_cache_free(&mut state, &mut model, &zonelist, a, out[1]),
        Err(SlabError::RcuQueueOverflow)
    );
    // Nothing moved: the object is still in use, the slab is
    // still on partial with its counters intact.
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 1, "rejected before the freelist merge");
    assert!(e.on_partial);
    assert_eq!(state.node_lists[a as usize].partial_len(), 1);
    assert_eq!(state.node_lists[a as usize].nr_slabs, nr_slabs);
    assert_eq!(state.vmstat.unreclaimable_b, charge);

    // After the backlog drains (in blimit quanta, M-B.33) the
    // retry defers the slab once; the following period releases it.
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    while state.rcu.pending_len() != 0 {
        synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    }
    assert_eq!(state.rcu.pending_len(), 0);
    kmem_cache_free(&mut state, &mut model, &zonelist, a, out[1]).unwrap();
    assert_eq!(state.rcu.pending_len(), 1, "deferred exactly once");
    assert_eq!(state.node_lists[a as usize].partial_len(), 0, "detached");
    assert_eq!(state.node_lists[a as usize].nr_slabs, 0);
    assert!(slabmem::is_slab(&model, 955), "deferred release");
    assert_eq!(state.vmstat.unreclaimable_b, charge, "still charged");

    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert!(!slabmem::is_slab(&model, 955), "released once");
    assert_eq!(state.vmstat.unreclaimable_b, 0);
    assert_eq!(state.rcu.pending_len(), 0);

    // Page reuse: the released order-0 block is the only free
    // seed, so the next `new_slab` re-takes exactly that pfn.
    let reuse = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("reused block 955");
    assert_eq!(
        reuse.base_pfn, 955,
        "the page returns to buddy and is reused"
    );
    assert_ne!(state.vmstat.unreclaimable_b, 0, "re-charged");
}

/// The plain side of the same gate: a non-TYPESAFE cache's
/// last-object discard ignores queue capacity and releases
/// immediately (upstream `free_slab` selects by flags).
#[test]
fn discard_plain_last_free_ignores_full_queue() {
    use slub::rcu::{synchronize_rcu, RcuKind, RCU_QUEUE_CAP};
    let mut model = seeded_model();
    seed_blocks(&mut model, 956, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let mut c = test_cache(
        "discard-plain",
        64,
        64,
        0,
        gfp::GFP_COMP,
        oo(0, 2),
        oo(0, 2),
        4,
    );
    c.min_partial = 0;
    let a = state.registry.insert(c).unwrap();
    new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("block 956");
    let mut out = [0u64; 2];
    take_from_slab(&mut state, &mut model, a, 956, &mut out, 2);
    let idx = 956;
    slabmem::set_pfmemalloc(&mut model, idx).unwrap();
    kmem_cache_free(&mut state, &mut model, &zonelist, a, out[0]).unwrap();
    for _ in 0..RCU_QUEUE_CAP {
        let sheaf = state.sheaf_pool.alloc(a, 4).unwrap();
        state.rcu.call_rcu(RcuKind::SheafNoBarn(sheaf, a)).unwrap();
    }
    kmem_cache_free(&mut state, &mut model, &zonelist, a, out[1]).unwrap();
    assert!(!slabmem::is_slab(&model, 956), "immediate release");
    assert_eq!(state.vmstat.unreclaimable_b, 0);
    assert_eq!(state.rcu.pending_len(), RCU_QUEUE_CAP, "queue untouched");
    // The advance drains in rcu_do_batch quanta (M-B.33): 10 per
    // synchronize, the DONE remainder carried to the next.
    synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    assert_eq!(
        state.rcu.pending_len(),
        RCU_QUEUE_CAP - slub::rcu::DEFAULT_RCU_BLIMIT,
        "one quantum dispatched"
    );
    while state.rcu.pending_len() != 0 {
        synchronize_rcu(&mut state, &mut model, &zonelist).unwrap();
    }
    assert_eq!(state.rcu.pending_len(), 0);
}

// ===========================================================================
// SF5: the flush family (the batch-32 + the order + the ret semantics).
// ===========================================================================

#[test]
fn sf5_flush_family() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 930, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, _b) = setup_ab(&mut state, &mut model, &zonelist);

    // The capacity 40 (the test manipulation — the batch-32 exercise;
    //  the baseline's per-cache capacity is fixed — recorded).
    state.registry.get_mut(a).unwrap().sheaf_capacity = 40;
    let main = state.sheaf_pool.alloc(a, 40).unwrap();
    state.cache_sheaves[a as usize].percpu[0].main = main;
    state.barns[a as usize].allocated = true;

    // S930: take 40 (the objects 0-39 — the sheaf fill).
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
    .expect("block 930");
    assert_eq!(slab.base_pfn, 930);
    let mut out = [0u64; 40];
    take_from_slab(&mut state, &mut model, a, 930, &mut out, 40);
    state.sheaf_pool.get_mut(main).unwrap().objects[..40].copy_from_slice(&out);
    state.sheaf_pool.get_mut(main).unwrap().size = 40;

    // Batch 1: min(32, 40) = 32 — the TAIL batch objects[8..40]
    //  (obj8..obj39 — the LIFO order: the last-allocated flush first);
    //  remaining 8.
    // The batch precondition: the caller holds the lock; the batch
    // releases it before the bulk free.
    assert!(state.sheaf_trylock(a));
    let remaining = __sheaf_flush_main_batch(&mut state, &mut model, a).unwrap();
    assert!(!state.sheaf_locks[a as usize][0].held);
    assert_eq!(remaining, (40 - PCS_BATCH_MAX) as u32);
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 8);
    // S930 after batch 1: the 32 objects returned (inuse 40 → 8;
    //  new_inuse 8 ≠ 0 → took_lock false → no list manipulation; the
    //  chain merge head-first [8..39]: next[8] = 9 ... next[38] = 39,
    //  next[39] = the old head 40; the head obj8).
    let idx = 930;
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 8);
    assert_eq!(e.freelist_head, 8);
    assert_eq!(
        slabmem::get_freepointer(&model, idx, 64, 0, 8).unwrap(),
        9,
        "the internal chain link"
    );
    assert_eq!(
        slabmem::get_freepointer(&model, idx, 64, 0, 39).unwrap(),
        40,
        "the tail → the old head"
    );

    // Batch 2: min(32, 8) = 8 — objects[0..8] (obj0..obj7); remaining
    //  0. new_inuse = 8 - 8 = 0 → took_lock; on_node_partial true;
    //  the nr_partial 1 < 5 → stay: the merge head-first [0..7]:
    //  next[0] = 1 ... next[7] = the old head 8.
    assert!(state.sheaf_trylock(a));
    let remaining = __sheaf_flush_main_batch(&mut state, &mut model, a).unwrap();
    assert_eq!(remaining, 0);
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 0);
    assert_eq!(e.freelist_head, 0);
    assert_eq!(slabmem::get_freepointer(&model, idx, 64, 0, 7).unwrap(), 8);
    assert_eq!(
        slabmem::get_freepointer(&model, idx, 64, 0, 39).unwrap(),
        40,
        "the batch-1 chain intact"
    );

    // sheaf_flush_main: the empty main → the single batch (0) → done.
    sheaf_flush_main(&mut state, &mut model, a).unwrap();

    // sheaf_try_flush_main: the empty main → true (the ret semantics —
    //  set before the batch — recorded).
    assert!(sheaf_try_flush_main(&mut state, &mut model, a).unwrap());

    // The non-empty case: take 2 via the partial head (objects 0, 1 —
    //  the current head chain; inuse 0 → 2) → fill the main → the
    //  try_flush → true + the objects flushed (inuse 2 → 0; the merge
    //  head-first [0, 1]: next[0] = 1, next[1] = the old head 2).
    let obj0 = get_from_partial_node(&mut state, &mut model, a)
        .unwrap()
        .expect("the head take");
    assert_eq!(obj0, object_address(930, 64, 0));
    let obj1 = get_from_partial_node(&mut state, &mut model, a)
        .unwrap()
        .expect("the head take");
    assert_eq!(obj1, object_address(930, 64, 1));
    assert_eq!(slabmem::inuse(&model, idx).unwrap(), 2);
    let objs = [obj0, obj1];
    state.sheaf_pool.get_mut(main).unwrap().objects[..2].copy_from_slice(&objs);
    state.sheaf_pool.get_mut(main).unwrap().size = 2;
    assert!(sheaf_try_flush_main(&mut state, &mut model, a).unwrap());
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0);
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 0);
    assert_eq!(e.freelist_head, 0);
    assert_eq!(slabmem::get_freepointer(&model, idx, 64, 0, 0).unwrap(), 1);
    assert_eq!(slabmem::get_freepointer(&model, idx, 64, 0, 1).unwrap(), 2);
}

// ===========================================================================
// SF6: the try_flush path in __pcs_replace_full_main (the charging
//  failure → the main flush → the restart guard).
// ===========================================================================

#[test]
fn sf6_replace_full_try_flush() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, _b) = setup_ab(&mut state, &mut model, &zonelist);

    // Seed ONE block for A's slab — the charging (the B new_slab)
    //  then fails (no blocks left).
    seed_blocks(&mut model, 940, 1);
    let main = setup_main(&mut state, a);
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
    .expect("block 940");
    assert_eq!(slab.base_pfn, 940);
    let mut out = [0u64; 4];
    take_from_slab(&mut state, &mut model, a, 940, &mut out, 4);

    // The main M1: full (4 real objects — S940's take).
    state.sheaf_pool.get_mut(main).unwrap().objects[..4].copy_from_slice(&out);
    state.sheaf_pool.get_mut(main).unwrap().size = 4;
    // The spare M2: full (arbitrary objects — NOT flushed in this path).
    let m2 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.sheaf_pool.get_mut(m2).unwrap().size = 4;
    state.cache_sheaves[a as usize].percpu[0].main = main;
    state.cache_sheaves[a as usize].percpu[0].spare = m2;
    // The barn: nr_full 1 (< MAX) + nr_empty 0 → the replace_full
    //  ENOMEM → alloc_empty → the charging → B → new_slab(B) → the
    //  buddy: block 940 consumed → FAIL → sheaf_try_flush_main (the
    //  main flush — the 4 real objects → S940) → the restart guard
    //  (main size 0 ≠ 4) → Some.
    let d1 = state.sheaf_pool.alloc(a, 4).unwrap();
    state.barns[a as usize].put_full_sheaf(d1).unwrap();
    // The pin calling discipline: the caller holds the sheaf lock.
    assert!(state.sheaf_trylock(a), "the entry lock");
    let r = __pcs_replace_full_main(&mut state, &mut model, &zonelist, a, 0, true).unwrap();
    // The Some contract: the helper kept the lock held.
    assert_eq!(r, Some(()), "sf6: the try-flush recovery");
    assert!(
        state.sheaf_locks[a as usize][0].held,
        "the Some leg keeps the lock"
    );
    state.sheaf_unlock(a).unwrap();
    // The main: M1 (flushed in place — size 0).
    let pcs = &state.cache_sheaves[a as usize].percpu[0];
    assert_eq!(pcs.main, main);
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0);
    // The spare: M2 unchanged (the ENOMEM path doesn't take it).
    assert_eq!(pcs.spare, m2);
    assert_eq!(state.sheaf_pool.get(m2).unwrap().size, 4);
    // S940: the flush returned the 4 objects (inuse 4 → 0; the chain
    //  merge: head obj0, next[3] = 4; on partial — the nr_partial 1
    //  < 5 → stay).
    let i940 = 940;
    let e = slab_view(&model, i940);
    assert_eq!(e.inuse, 0);
    assert_eq!(e.freelist_head, 0);
    assert_eq!(slabmem::get_freepointer(&model, i940, 64, 0, 3).unwrap(), 4);
    assert!(e.on_partial);
    // The barn unchanged (the ENOMEM path — no exchange).
    assert_eq!(state.barns[a as usize].nr_full(), 1);
    assert_eq!(state.barns[a as usize].nr_empty(), 0);
}

// ===========================================================================
// SF7: barn_replace_full_sheaf (the units).
// ===========================================================================

#[test]
fn sf7_barn_replace_full() {
    let mut barn = Barn::new();
    // Success: the empty take + the full push (the LIFO).
    let f1 = 100u32;
    let e1 = 200u32;
    barn.put_full_sheaf(f1).unwrap();
    barn.put_empty_sheaf(e1).unwrap();
    assert_eq!(
        barn.replace_full_sheaf(101, true).unwrap(),
        BarnReplaceResult::Empty(e1)
    );
    assert_eq!(barn.nr_full(), 2, "f1 + 101");
    assert_eq!(barn.nr_empty(), 0);
    // The LIFO: the last full (101) = the head (the take via
    //  replace_empty).
    let empty_back = 300u32;
    assert_eq!(
        barn.replace_empty_sheaf(empty_back, true).unwrap(),
        Some(101)
    );

    // E2BIG: nr_full at MAX.
    let mut barn2 = Barn::new();
    for i in 0..10 {
        barn2.put_full_sheaf(i).unwrap();
    }
    barn2.put_empty_sheaf(0).unwrap();
    assert_eq!(
        barn2.replace_full_sheaf(99, true).unwrap(),
        BarnReplaceResult::E2Big
    );

    // ENOMEM: nr_empty 0.
    let mut barn3 = Barn::new();
    barn3.put_full_sheaf(0).unwrap();
    assert_eq!(
        barn3.replace_full_sheaf(99, true).unwrap(),
        BarnReplaceResult::Enomem
    );
}

// ===========================================================================
// SF7: the BULK free family (M-B.13f.4a — design §3.16):
// kmem_cache_free_bulk → free_to_pcs_bulk → __free_to_pcs_batch (the
// sheaf branch — the batch + the batch-0 __kmem_cache_free_bulk
// fallback) + the non-sheaf branch (slab_free_bulk → the hook
// REVERSAL → __slab_free — the corpus-unreachable direct surface:
// every post-init cache has sheaves).
// ===========================================================================

#[test]
fn sf7_bulk_free_family() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 920, 1);
    seed_blocks(&mut model, 922, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, b) = setup_ab(&mut state, &mut model, &zonelist);
    let main = setup_main(&mut state, a);

    // The sheaf branch: S920 take 6 (idx 0-5; inuse 6; the freelist
    // head idx 6).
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
    .expect("block 920");
    assert_eq!(slab.base_pfn, 920);
    let mut objs = [0u64; 6];
    take_from_slab(&mut state, &mut model, a, 920, &mut objs, 6);
    let idx = 920;

    // FreeBulk [obj0, obj1, obj2]: main 0 < 4 → batch 3 → the push
    // (the slab untouched — the sheaf retention).
    let mut p = [objs[0], objs[1], objs[2], objs[3], objs[4], objs[5]];
    kmem_cache_free_bulk(&mut state, &mut model, a, &mut p[..3]).unwrap();
    let sheaf = state.sheaf_pool.get(main).unwrap();
    assert_eq!(sheaf.size, 3);
    assert_eq!(&sheaf.objects[..3], &[objs[0], objs[1], objs[2]]);
    assert_eq!(
        slabmem::inuse(&model, idx).unwrap(),
        6,
        "the sheaf retention"
    );

    // FreeBulk [obj3, obj4, obj5]: batch = min(3, 4-3) = 1 (obj3 →
    // the sheaf full) + the batch-0 fallback (__kmem_cache_free_bulk
    // [obj4, obj5] — the detached chain, NO hook: head = obj4 (the
    // last taken); the merge: next[4] = 5, next[5] = the old head 6;
    // inuse 6-2 = 4).
    kmem_cache_free_bulk(&mut state, &mut model, a, &mut p[3..]).unwrap();
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 4);
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 4);
    assert_eq!(e.freelist_head, 4, "the no-hook head (the last taken)");
    assert_eq!(slabmem::get_freepointer(&model, idx, 64, 0, 4).unwrap(), 5);
    assert_eq!(slabmem::get_freepointer(&model, idx, 64, 0, 5).unwrap(), 6);

    // The non-sheaf branch: cache B (capacity 0 — cache_has_sheaves
    // false) → the detached loop → slab_free_bulk → the hook
    // REVERSAL. S922: take 4 (idx 0-3; inuse 4; the freelist head
    // idx 4). FreeBulk [obj0, obj1, obj2]: the build take order (tail
    // first): obj2 (chain[0]), obj1 (chain[1]), obj0 (chain[2] = the
    // head); the hook reversal: the chain [obj0, obj1, obj2] → the
    // head = obj2 (the FIRST taken), the tail = obj0; the merge:
    // next[2] = 1, next[1] = 0, next[0] = the old head 4; inuse 1.
    let slab_b = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        b,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("block 922");
    assert_eq!(slab_b.base_pfn, 922);
    let mut bobjs = [0u64; 4];
    take_from_slab(&mut state, &mut model, b, 922, &mut bobjs, 4);
    let idx_b = 922;

    let mut q = [bobjs[0], bobjs[1], bobjs[2], 0];
    kmem_cache_free_bulk(&mut state, &mut model, b, &mut q[..3]).unwrap();
    let e = slab_view(&model, idx_b);
    assert_eq!(e.inuse, 1);
    assert_eq!(e.freelist_head, 2, "the hook reversal (the first taken)");
    assert_eq!(
        slabmem::get_freepointer(&model, idx_b, 64, 0, 2).unwrap(),
        1
    );
    assert_eq!(
        slabmem::get_freepointer(&model, idx_b, 64, 0, 1).unwrap(),
        0
    );
    assert_eq!(
        slabmem::get_freepointer(&model, idx_b, 64, 0, 0).unwrap(),
        4
    );
}

// ===========================================================================
// SF8: the BULK alloc family (M-B.13f.4a): kmem_cache_alloc_bulk →
// alloc_from_pcs_bulk (the fast path — the sheaf LIFO tail-take + the
// spare/barn back-off) + __kmem_cache_alloc_bulk (the refill_objects
// slow path + the buddy-exhaustion false).
// ===========================================================================

#[test]
fn sf8_bulk_alloc_family() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 921, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, b) = setup_ab(&mut state, &mut model, &zonelist);
    let main = setup_main(&mut state, a);

    // The slow path: main 0 → the spare/barn back off (0) →
    // __kmem_cache_alloc_bulk → refill_objects(2, 2) → new_slab (921)
    // → the idx 0/1 take.
    let mut p = [0u64; 2];
    assert!(
        kmem_cache_alloc_bulk(&mut state, &mut model, &zonelist, a, GFP_KERNEL, &mut p).unwrap()
    );
    assert_eq!(p, [object_address(921, 64, 0), object_address(921, 64, 1)]);

    // The fast path: the main sheaf [obj0, obj1] (size 2) →
    // alloc_from_pcs_bulk batch 2 — the LIFO tail-take (the objects
    // [0..2] in order); the sheaf size 0.
    {
        let sheaf = state.sheaf_pool.get_mut(main).unwrap();
        sheaf.objects[0] = p[0];
        sheaf.objects[1] = p[1];
        sheaf.size = 2;
    }
    let mut q = [0u64; 2];
    assert_eq!(alloc_from_pcs_bulk(&mut state, a, &mut q).unwrap(), 2);
    assert_eq!(q, [p[0], p[1]]);
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0);

    // The fast-path back-off: main 0 → the spare/barn empty → 0.
    let mut r = [0u64; 2];
    assert_eq!(alloc_from_pcs_bulk(&mut state, a, &mut r).unwrap(), 0);

    // The buddy exhaustion: cache B (capacity 0 — the fast-path back
    // off at the cache_has_sheaves gate; NO partial slabs; the buddy
    // drained by phase 1) → the refill fails → false (the partial
    // free-back: i = 0 → the no-op).
    let mut s = [0u64; 2];
    assert!(
        !kmem_cache_alloc_bulk(&mut state, &mut model, &zonelist, b, GFP_KERNEL, &mut s).unwrap()
    );
}

// ===========================================================================
// SF9: the size-query surface (M-B.13f.4b — design §3.16): ksize/
// __ksize/slab_ksize — the s->size branch + the TYPESAFE_BY_RCU
// inuse branch (the relocated freeptr: stride = inuse + 8) + the
// zero-or-null gates (the corpus-dead API fidelity).
// ===========================================================================

#[test]
fn sf9_ksize_surface() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 930, 1);
    seed_blocks(&mut model, 931, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, _b) = setup_ab(&mut state, &mut model, &zonelist);

    // The RCU cache (the relocated freeptr: stride 72 = 64 + 8;
    // inuse 64 — the inuse branch; the test_cache geometry — the
    // inuse field set explicitly (calculate_sizes' :8060 counterpart)).
    let mut rc = test_cache(
        "ksize-rcu",
        64,
        72,
        SLAB_TYPESAFE_BY_RCU,
        gfp::GFP_COMP,
        oo(0, 56),
        oo(0, 56),
        4,
    );
    rc.inuse = 64;
    let r = state.registry.insert(rc).unwrap();

    // S930 (A) + take 1 → ksize = A's s->size (64 — the no-flag
    // branch).
    new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("930");
    let mut out = [0u64; 1];
    take_from_slab(&mut state, &mut model, a, 930, &mut out, 1);
    assert_eq!(ksize(&state, &model, out[0]).unwrap(), 64);
    assert_eq!(__ksize(&state, &model, out[0]).unwrap(), 64);

    // S931 (R) + take 1 → ksize = R's inuse (64 — NOT the 72 stride:
    // the TYPESAFE_BY_RCU branch).
    new_slab(
        &mut state,
        &mut model,
        &zonelist,
        r,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("931");
    take_from_slab(&mut state, &mut model, r, 931, &mut out, 1);
    assert_eq!(
        ksize(&state, &model, out[0]).unwrap(),
        64,
        "the inuse branch"
    );

    // slab_ksize via the table index (the same result).
    let idx = 931;
    assert_eq!(slab_ksize(&state, &model, idx).unwrap(), 64);

    // The zero-or-null gates (the corpus-dead API fidelity).
    assert_eq!(ksize(&state, &model, 0).unwrap(), 0);
    assert_eq!(ksize(&state, &model, ZERO_SIZE_PTR).unwrap(), 0);
    assert_eq!(__ksize(&state, &model, ZERO_SIZE_PTR).unwrap(), 0);
}

// ===========================================================================
// SF10: backing through the sheaf free path — a consumer object is
// written, freed via __slab_free (pfmemalloc slow path), its
// freepointer is decoded from raw backing, and the same object is
// re-taken and rewritten.
// ===========================================================================

#[test]
fn sf12_bulk_alloc_and_try_flush_contention() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 960, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, _b) = setup_ab(&mut state, &mut model, &zonelist);
    let main = setup_main(&mut state, a);
    // Fill the main with 4 real objects from a slab.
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
    .expect("block 960");
    assert_eq!(slab.base_pfn, 960);
    let mut out = [0u64; 4];
    take_from_slab(&mut state, &mut model, a, 960, &mut out, 4);
    state.sheaf_pool.get_mut(main).unwrap().objects[..4].copy_from_slice(&out);
    state.sheaf_pool.get_mut(main).unwrap().size = 4;

    // Contended bulk alloc: returns 0, main untouched.
    assert!(state.sheaf_trylock(a));
    let mut p = [0u64; 2];
    assert_eq!(alloc_from_pcs_bulk(&mut state, a, &mut p).unwrap(), 0);
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 4);
    // Contended try-flush: returns false, main untouched.
    assert!(!sheaf_try_flush_main(&mut state, &mut model, a).unwrap());
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 4);
    state.sheaf_unlock(a).unwrap();

    // Released: bulk alloc takes 2 (LIFO tail), try-flush drains the rest.
    assert_eq!(alloc_from_pcs_bulk(&mut state, a, &mut p).unwrap(), 2);
    assert_eq!(p, [out[2], out[3]]);
    assert!(sheaf_try_flush_main(&mut state, &mut model, a).unwrap());
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0);
    assert_eq!(state.cpus[0].preempt_depth, 0);
}

#[test]
fn sf11_sheaf_lock_contention_declines_fast_path() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 950, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, _b) = setup_ab(&mut state, &mut model, &zonelist);
    let main = setup_main(&mut state, a);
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
    .expect("block 950");
    let mut out = [0u64; 1];
    take_from_slab(&mut state, &mut model, a, 950, &mut out, 1);
    assert_eq!(slab.base_pfn, 950);

    // Simulate a competing holder (another CPU / IRQ handler).
    assert!(state.sheaf_trylock(a));
    assert_eq!(state.cpus[0].preempt_depth, 1);
    // free_to_pcs declines without pushing; the lock stays held.
    assert_eq!(
        free_to_pcs(&mut state, &mut model, &zonelist, a, out[0], true),
        Ok(false)
    );
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0);
    // The batch free declines as batch 0.
    let mut batch = [out[0]];
    assert_eq!(__free_to_pcs_batch(&mut state, a, &mut batch), Ok(0));
    assert!(!state.sheaf_trylock(a), "still held by the competitor");

    // Release: the fast path works again and the lock is balanced.
    state.sheaf_unlock(a).unwrap();
    assert_eq!(state.cpus[0].preempt_depth, 0);
    assert_eq!(
        free_to_pcs(&mut state, &mut model, &zonelist, a, out[0], true),
        Ok(true)
    );
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 1);
    assert_eq!(
        state.cpus[0].preempt_depth, 0,
        "the unlock ran on the success path"
    );
}

#[test]
fn sf10_backing_through_sheaf_free() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 940, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, _b) = setup_ab(&mut state, &mut model, &zonelist);
    let _main = setup_main(&mut state, a);
    // The test caches use offset 0 (new_zero): freepointers sit at
    // the object base.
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
    .expect("block 940");
    assert_eq!(slab.base_pfn, 940);
    let mut out = [0u64; 1];
    take_from_slab(&mut state, &mut model, a, 940, &mut out, 1);
    let obj = out[0];
    let idx = 940;

    let pattern: Vec<u8> = (0..64u8).map(|i| 0x30 + i).collect();
    slabmem::write_bytes(&mut model, obj, &pattern).unwrap();
    let mut got = [0u8; 64];
    slabmem::read_into(&model, obj, &mut got).unwrap();
    assert_eq!(got.as_slice(), pattern.as_slice());

    // Slow-path free: the __slab_free merge writes obj0's freepointer
    // (the old head, obj1) into obj0's backing bytes.
    slabmem::set_pfmemalloc(&mut model, idx).unwrap();
    kmem_cache_free(&mut state, &mut model, &zonelist, a, obj).unwrap();
    slabmem::clear_pfmemalloc(&mut model, idx).unwrap();
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 0);
    assert_eq!(e.freelist_head, 0);
    let mut fp = [0u8; 8];
    slabmem::read_into(&model, obj, &mut fp).unwrap();
    assert_eq!(
        u64::from_le_bytes(fp),
        object_address(940, 64, 1),
        "the merge stored an address in the freed object's backing"
    );

    // Re-take the same object from the partial head and rewrite it.
    let again = get_from_partial_node(&mut state, &mut model, a)
        .unwrap()
        .expect("head take");
    assert_eq!(again, obj);
    let pattern2: Vec<u8> = (0..64u8).map(|i| 0x70 + i).collect();
    slabmem::write_bytes(&mut model, again, &pattern2).unwrap();
    let mut got2 = [0u8; 64];
    slabmem::read_into(&model, again, &mut got2).unwrap();
    assert_eq!(got2.as_slice(), pattern2.as_slice());
}

// ===========================================================================
// SMP: the node list_lock IRQ-mask windows through the real free caller
// (spin_lock_irqsave(&n->list_lock) — slub.c:5850, add_partial ADD_TO_TAIL
// :5886, the single unlock :5889).
// ===========================================================================

#[test]
fn smp_slab_free_add_partial_balances_list_lock_and_irq() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 964, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let mut c = test_cache(
        "smp-add-partial",
        64,
        64,
        0,
        gfp::GFP_COMP,
        oo(0, 2),
        oo(0, 2),
        4,
    );
    c.min_partial = 0;
    let a = state.registry.insert(c).unwrap();
    new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("block 964");
    let mut out = [0u64; 2];
    take_from_slab(&mut state, &mut model, a, 964, &mut out, 2);
    let idx = 964;

    // Pre: the taken-out slab is full, off partial; the node lock is
    // free with interrupts on.
    let nl = &state.node_lists[a as usize];
    assert_eq!(nl.partial_len(), 0, "off partial while full");
    assert!(!nl.list_lock.held);
    assert!(nl.irq_enabled);
    assert_eq!(slabmem::inuse(&model, idx).unwrap(), 2, "full");

    // The upstream branch: the pfmemalloc slow-path free (can_free_to_pcs
    // declines) → __slab_free was_full → add_partial ADD_TO_TAIL under
    // the speculatively acquired spin_lock_irqsave(&n->list_lock)
    // (slub.c:5850, :5886).
    slabmem::set_pfmemalloc(&mut model, idx).unwrap();
    kmem_cache_free(&mut state, &mut model, &zonelist, a, out[0]).unwrap();

    // The external result: the slab is on partial (the TAIL — the only
    // entry), the objects merged (inuse 2 → 1).
    let e = slab_view(&model, idx);
    assert_eq!(e.inuse, 1);
    assert!(e.on_partial);
    let nl = &state.node_lists[a as usize];
    assert_eq!(nl.partial_len(), 1);
    assert_eq!(
        nl.partial_at(&model, 0).unwrap(),
        964,
        "the ADD_TO_TAIL entry"
    );

    // The internal path: the IRQ-exclusion window closed — the list lock
    // released and the saved interrupt state restored by the free's own
    // list operation, and the sheaf trylock/unlock balanced.
    assert!(!nl.list_lock.held, "the list lock released by the add");
    assert!(nl.irq_enabled, "interrupts restored on the unlock");
    assert!(
        !state.sheaf_locks[a as usize][0].held,
        "the trylock balanced"
    );
    assert_eq!(state.cpus[0].preempt_depth, 0, "preemption back to base");
}

#[test]
fn smp_slab_free_partial_add_beyond_old_cap_keeps_locks_balanced() {
    // B4b: the invented `NodeListOverflow` is GONE — the pin's partial
    // chain is the records' `slab_list` (slub.c:3603-3610) with no
    // capacity. 100 pre-existing partial slabs (past the retired
    // NODE_LIST_CAP = 64) leave the production `__slab_free`
    // ADD_TO_TAIL leg unaffected: the slab joins the chain TAIL and
    // the lock/IRQ windows stay balanced.
    let mut model = seeded_model();
    seed_blocks(&mut model, 968, 1);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let mut c = test_cache(
        "smp-overflow",
        64,
        64,
        0,
        gfp::GFP_COMP,
        oo(0, 2),
        oo(0, 2),
        4,
    );
    c.min_partial = 0;
    let a = state.registry.insert(c).unwrap();
    new_slab(
        &mut state,
        &mut model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("block 968");
    let mut out = [0u64; 2];
    take_from_slab(&mut state, &mut model, a, 968, &mut out, 2);
    let idx = 968;

    // 100 records chained onto partial (the chain's unbounded reach —
    // the retired bound lived at 64).
    for i in 0..100u64 {
        let b = 0x50 + i;
        slabmem::init_slab(&mut model, b, 0, 0, 8, 64, 32).unwrap();
        state.node_lists[a as usize]
            .add_partial_tail(&mut model, b)
            .unwrap();
    }

    // The same distinguishing input as the balance test: the pfmemalloc
    // was_full slow-path free — the ADD_TO_TAIL add now SUCCEEDS.
    slabmem::set_pfmemalloc(&mut model, idx).unwrap();
    kmem_cache_free(&mut state, &mut model, &zonelist, a, out[0]).unwrap();

    let nl = &state.node_lists[a as usize];
    assert_eq!(nl.partial_len(), 101);
    assert_eq!(
        nl.partial_at(&model, 100).unwrap(),
        idx,
        "the TAIL entry past the retired bound"
    );
    assert!(slabmem::on_partial(&model, idx).unwrap());
    // The lock/IRQ windows balanced (the smp discipline the old
    // overflow pin carried).
    assert!(!nl.list_lock.held, "the lock released");
    assert!(nl.irq_enabled, "interrupts restored");
    assert!(
        !state.sheaf_locks[a as usize][0].held,
        "the trylock balanced"
    );
    assert_eq!(state.cpus[0].preempt_depth, 0);
    // The freelist merge applied in upstream's own order
    // (set_freepointer :5828 precedes add_partial :5886).
    assert_eq!(slabmem::inuse(&model, idx).unwrap(), 1);
}

// ===========================================================================
// SMP (cont.): the barn->lock spinlock — slub.c's allow_spin
// lock/trylock split (:3151-3153, :3240-3242, :3277-3279): in atomic
// context (!allow_spin) a trylock failure DECLINES (NULL /
// -EBUSY) and the callers fall back. The competing holder is
// simulated by acquiring the lock first (the lock.rs convention).
// ===========================================================================

#[test]
fn smp_barn_trylock_decline_via_pcs_replace_full_main() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 966, 2);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, _b) = setup_ab(&mut state, &mut model, &zonelist);

    // Both main and spare FULL (step 5 passes → step 6's replace);
    // the barn holds one full + one empty (the gates pass to the
    // trylock point).
    let main = state.sheaf_pool.alloc(a, 4).unwrap();
    let spare = state.sheaf_pool.alloc(a, 4).unwrap();
    state.sheaf_pool.get_mut(main).unwrap().size = 4;
    state.sheaf_pool.get_mut(spare).unwrap().size = 4;
    state.cache_sheaves[a as usize].percpu[0].main = main;
    state.cache_sheaves[a as usize].percpu[0].spare = spare;
    state.barns[a as usize].allocated = true;
    let bf = state.sheaf_pool.alloc(a, 4).unwrap();
    let be = state.sheaf_pool.alloc(a, 4).unwrap();
    state.barns[a as usize].put_full_sheaf(bf).unwrap();
    state.barns[a as usize].put_empty_sheaf(be).unwrap();

    // The simulated competing holder.
    let saved = state.barns[a as usize].lock_irqsave().unwrap();

    // ATOMIC (allow_spin=false): the trylock decline → -EBUSY (:3279)
    // → the alloc_empty fall-through → !allow_spin → NULL
    // (slub.c:6011-6046).
    // The pin calling discipline: the caller holds the sheaf lock.
    assert!(state.sheaf_trylock(a), "the entry lock");
    let r = __pcs_replace_full_main(&mut state, &mut model, &zonelist, a, 0, false).unwrap();
    // The None contract: the helper returned with the lock RELEASED.
    assert!(state.sheaf_unlock(a).is_err(), "the None leg unlocks");
    assert_eq!(r, None, "the trylock decline: the caller returns NULL");
    // Zero side effects: the barn untouched, the pcs untouched, the
    // holder's window unbroken (the decline changes no state).
    assert_eq!(state.barns[a as usize].nr_full(), 1);
    assert_eq!(state.barns[a as usize].nr_empty(), 1);
    assert_eq!(state.cache_sheaves[a as usize].percpu[0].main, main);
    assert_eq!(state.cache_sheaves[a as usize].percpu[0].spare, spare);
    assert!(state.barns[a as usize].lock.held, "the holder still holds");

    // The BLOCKING form while held: the model cannot spin — fail loud
    // (the NodeLists list_lock convention; upstream spin_lock would
    // spin — and here deadlock).
    assert!(state.sheaf_trylock(a), "the entry lock");
    let r = __pcs_replace_full_main(&mut state, &mut model, &zonelist, a, 0, true);
    assert_eq!(r, Err(SlabError::LocalLockContended));
    // The fail-loud leaves the SHEAF lock held (the caller unwinds it
    //  — the alloc_from_pcs convention).
    state.sheaf_unlock(a).unwrap();
    assert_eq!(state.barns[a as usize].nr_full(), 1);

    // After the release the SAME atomic call takes the trylock and the
    // exchange runs (the decline is contention-only, not a veto).
    state.barns[a as usize].unlock_irqrestore(saved).unwrap();
    assert!(state.sheaf_trylock(a), "the entry lock");
    let r = __pcs_replace_full_main(&mut state, &mut model, &zonelist, a, 0, false).unwrap();
    assert_eq!(r, Some(()), "the uncontended trylock succeeds");
    assert!(
        state.sheaf_locks[a as usize][0].held,
        "the Some leg keeps the lock"
    );
    state.sheaf_unlock(a).unwrap();
    assert_eq!(
        state.cache_sheaves[a as usize].percpu[0].main, be,
        "the barn empty became main"
    );
    assert_eq!(state.barns[a as usize].nr_full(), 2, "bf + main");
    assert_eq!(state.barns[a as usize].nr_empty(), 0);
    // The lock window closed: the trylock acquired AND released.
    assert!(!state.barns[a as usize].lock.held);
    assert!(state.barns[a as usize].irq_enabled, "interrupts restored");
    assert_eq!(state.barns[a as usize].preempt_depth, 0);
}

#[test]
fn smp_barn_lock_balances_through_barn_shrink() {
    let mut model = seeded_model();
    seed_blocks(&mut model, 967, 2);
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let (a, _b) = setup_ab(&mut state, &mut model, &zonelist);
    state.barns[a as usize].allocated = true;
    let f = state.sheaf_pool.alloc(a, 4).unwrap();
    state.barns[a as usize].put_full_sheaf(f).unwrap();

    // barn_shrink's BLOCKING lock (slub.c:3323-3325) while held: fail
    // loud and the detach (under the lock) never runs.
    let saved = state.barns[a as usize].lock_irqsave().unwrap();
    assert_eq!(
        slub::shrink::barn_shrink(&mut state, &mut model, &zonelist, a),
        Err(SlabError::LocalLockContended)
    );
    assert_eq!(
        state.barns[a as usize].nr_full(),
        1,
        "the list_splice did not run"
    );
    state.barns[a as usize].unlock_irqrestore(saved).unwrap();

    // Uncontended: the drain runs and the window closes balanced.
    slub::shrink::barn_shrink(&mut state, &mut model, &zonelist, a).unwrap();
    assert_eq!(state.barns[a as usize].nr_full(), 0);
    assert_eq!(state.barns[a as usize].nr_empty(), 0);
    assert!(!state.barns[a as usize].lock.held);
    assert!(state.barns[a as usize].irq_enabled, "interrupts restored");
    assert_eq!(state.barns[a as usize].preempt_depth, 0);
}

#[test]
fn smp_barn_ops_lock_discipline() {
    let mut barn = Barn::new();
    barn.put_empty_sheaf(7).unwrap();
    barn.put_full_sheaf(8).unwrap();
    let saved = barn.lock_irqsave().unwrap();
    assert!(barn.lock.held);
    assert!(!barn.irq_enabled, "irqsave masked");
    assert_eq!(barn.preempt_depth, 1);

    // While held: the DECLINE branches (the gated lists are non-empty,
    // so the gates pass to the lock point — the declines are the only
    // reason for the empty results).
    assert_eq!(barn.get_empty_sheaf(false).unwrap(), None, "declined");
    assert_eq!(barn.replace_empty_sheaf(9, false).unwrap(), None);
    assert_eq!(
        barn.replace_full_sheaf(10, false).unwrap(),
        BarnReplaceResult::Ebusy,
        "ERR_PTR(-EBUSY)"
    );
    // The blocking forms: fail loud (no spinning in the model).
    assert_eq!(
        barn.get_empty_sheaf(true),
        Err(SlabError::LocalLockContended)
    );
    assert_eq!(barn.put_empty_sheaf(11), Err(SlabError::LocalLockContended));
    assert_eq!(barn.take_all(), Err(SlabError::LocalLockContended));

    // State intact through every decline.
    assert_eq!(barn.nr_full(), 1);
    assert_eq!(barn.nr_empty(), 1);

    barn.unlock_irqrestore(saved).unwrap();
    // Released: the ATOMIC forms now take the trylock and run.
    assert_eq!(
        barn.replace_full_sheaf(10, false).unwrap(),
        BarnReplaceResult::Empty(7),
        "the trylock-acquired exchange"
    );
    assert_eq!(barn.nr_full(), 2, "8 + 10");
    assert_eq!(barn.nr_empty(), 0, "the empty 7 moved out");
    assert_eq!(barn.get_empty_sheaf(false).unwrap(), None, "empty drained");
    assert!(!barn.lock.held);
    assert!(barn.irq_enabled);
    assert_eq!(barn.preempt_depth, 0);
}
