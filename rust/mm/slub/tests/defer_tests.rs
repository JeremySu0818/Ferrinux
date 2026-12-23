// SPDX-License-Identifier: GPL-2.0-only
//! `kfree_nolock` / `defer_free` / `deferred_percpu_work_fn`
//! pins (mm/slub.c:6557, 6509, 6903): the NOLOCK fast path
//! pushes to the main sheaf; under sheaf-lock contention the
//! object defers and only `run_deferred_work` frees it.

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};
use memblock::RegionList;
use slub::cache::KmemCache;
use slub::defer::{defer_free, kfree_nolock, run_deferred_work, DEFER_QUEUE_CAP};
use slub::geometry::{KmemCacheOrderObjects, OO_SHIFT};
use slub::gfp;
use slub::sheaf::{new_slab, SlubState};
use slub::slab::{
    alloc_from_new_slab, object_address, SlabError, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT,
};

type Model = BuddyObjModel<'static>;
const ZONE_BASE: u64 = 0x3000_0000_0000;
const PMD_ALIGN: u64 = 2 << 20;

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

fn oo(order: u32, objects: u32) -> KmemCacheOrderObjects {
    KmemCacheOrderObjects {
        x: (order << OO_SHIFT) + objects,
    }
}

fn test_cache(name: &'static str) -> KmemCache {
    let mut c = KmemCache::new_zero();
    c.name = name;
    c.object_size = 64;
    c.size = 64;
    c.flags = 0;
    c.allocflags = gfp::GFP_COMP;
    c.oo = oo(0, 64);
    c.min = oo(0, 64);
    c.sheaf_capacity = 4;
    c
}

fn seed(model: &mut Model, base: u64) {
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, base)
        .unwrap();
}

/// Cache `a` (sheaf_capacity 4) with a pool main sheaf, one
/// slab at `base_pfn`, and `count` objects taken from it.
/// Returns (cache_id, main, objects).
fn setup_with_objects(
    state: &mut SlubState,
    model: &mut Model,
    base_pfn: u64,
    count: u32,
) -> (u32, u32, Vec<u64>) {
    seed(model, base_pfn);
    let zonelist = [ZONE_DMA];
    let a = state.registry.insert(test_cache("defer-a")).unwrap();
    let main = state.sheaf_pool.alloc(a, 4).unwrap();
    state.cache_sheaves[a as usize].percpu[0].main = main;
    state.barns[a as usize].allocated = true;
    let slab = new_slab(
        state,
        model,
        &zonelist,
        a,
        0,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("seeded slab");
    assert_eq!(slab.base_pfn, base_pfn);
    let mut out = vec![0u64; count as usize];
    let s = *state.registry.get(a).unwrap();
    alloc_from_new_slab(
        &mut state.table,
        &mut model.page_data,
        &mut state.node_lists[a as usize],
        &s,
        base_pfn,
        &mut out,
        count,
    )
    .unwrap();
    (a, main, out)
}

#[test]
fn kfree_nolock_fast_path_pushes_to_main() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, main, objs) = setup_with_objects(&mut state, &mut model, 900, 1);
    let zonelist = [ZONE_DMA];
    kfree_nolock(&mut state, &mut model, &zonelist, a, objs[0]).unwrap();
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 1);
    assert_eq!(state.sheaf_pool.get(main).unwrap().objects[0], objs[0]);
    assert_eq!(state.deferred.pending_len(), 0);
    assert!(!state.deferred.irq_work_queued());
}

#[test]
fn kfree_nolock_null_and_unknown_are_noops() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, _objs) = setup_with_objects(&mut state, &mut model, 901, 0);
    let zonelist = [ZONE_DMA];
    kfree_nolock(&mut state, &mut model, &zonelist, a, 0).unwrap();
    // Unknown slab (the large_kmalloc WARN_ONCE + return).
    kfree_nolock(&mut state, &mut model, &zonelist, a, 0xdead_beef).unwrap();
    assert_eq!(state.deferred.pending_len(), 0);
    assert!(!state.deferred.irq_work_queued());
}

#[test]
fn kfree_nolock_defers_under_lock_contention() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, main, objs) = setup_with_objects(&mut state, &mut model, 902, 2);
    let zonelist = [ZONE_DMA];
    // A competing holder: the trylock declines, so both frees
    // defer instead of touching the slab.
    state.sheaf_lock(a).unwrap();
    kfree_nolock(&mut state, &mut model, &zonelist, a, objs[0]).unwrap();
    kfree_nolock(&mut state, &mut model, &zonelist, a, objs[1]).unwrap();
    assert_eq!(state.deferred.pending_len(), 2);
    assert!(state.deferred.irq_work_queued());
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 0);
    let idx = state.table.find_by_pfn(902).unwrap();
    assert_eq!(state.table.entry(idx).unwrap().inuse, 2, "not yet freed");
    state.sheaf_unlock(a).unwrap();

    // IRQ exit: the deferred work frees both objects.
    assert_eq!(
        run_deferred_work(&mut state, &mut model, &zonelist).unwrap(),
        2
    );
    assert_eq!(state.deferred.pending_len(), 0);
    assert!(!state.deferred.irq_work_queued());
    // Both objects freed: the slab is empty and (min_partial 0)
    // discarded by __slab_free, so its table entry is gone.
    assert!(state.table.find_by_pfn(902).is_err());
    // Draining an empty queue is a no-op.
    assert_eq!(
        run_deferred_work(&mut state, &mut model, &zonelist).unwrap(),
        0
    );
}

#[test]
fn defer_free_queues_irq_work_only_on_first_add() {
    let mut state = SlubState::new();
    assert!(defer_free(&mut state, 0, object_address(910, 64, 0)).unwrap());
    assert!(!defer_free(&mut state, 0, object_address(910, 64, 1)).unwrap());
    assert_eq!(state.deferred.pending_len(), 2);
    assert!(state.deferred.irq_work_queued());
    // The preempt guard is balanced.
    assert_eq!(state.cpu.preempt_depth, 0);
}

#[test]
fn defer_free_overflow_fails_loud() {
    let mut state = SlubState::new();
    for i in 0..DEFER_QUEUE_CAP as u64 {
        defer_free(&mut state, 0, object_address(920, 64, i as u32)).unwrap();
    }
    assert_eq!(
        defer_free(&mut state, 0, object_address(920, 64, 0)),
        Err(SlabError::DeferredQueueOverflow)
    );
}

#[test]
fn kfree_nolock_cache_mismatch_fails_loud() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let (a, _main, objs) = setup_with_objects(&mut state, &mut model, 903, 1);
    let b = state.registry.insert(test_cache("defer-b")).unwrap();
    let zonelist = [ZONE_DMA];
    assert_eq!(
        kfree_nolock(&mut state, &mut model, &zonelist, b, objs[0]),
        Err(SlabError::ObjectCacheMismatch(objs[0], b, a))
    );
    assert_eq!(state.deferred.pending_len(), 0);
}
