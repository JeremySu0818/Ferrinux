// SPDX-License-Identifier: GPL-2.0-only
//! `free_large_kmalloc` / `kfree` large-dispatch pins
//! (mm/slub.c:6818, 6869): the large allocation is
//! recorded, accounted, and returned to the buddy by the
//! free path; slab objects still go through `slab_free`.

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};
use memblock::RegionList;
use slub::geometry::{KmemCacheOrderObjects, OO_SHIFT};
use slub::gfp;
use slub::large::{free_large_kmalloc, kfree, large_kmalloc_size};
use slub::sheaf::{kmalloc_large, new_slab, SlubState, GFP_KERNEL};
use slub::slab::{alloc_from_new_slab, SlabError, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT};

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

#[test]
fn kfree_large_returns_page_and_accounting() {
    let mut model = seeded_model();
    // An order-1 block (2 pages) at pfn 1000.
    model
        .oracle_seed_buddy_block(ZONE_DMA, 1, MIGRATE_UNMOVABLE as usize, 1000)
        .unwrap();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    // 4097 bytes → order 1 (8192 bytes of unreclaimable).
    let addr = kmalloc_large(
        &mut state,
        &mut model,
        &zonelist,
        4097,
        GFP_KERNEL,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("large alloc");
    assert_eq!(addr, 1000 << 12);
    assert_eq!(state.vmstat.unreclaimable_b, 8192);
    assert_eq!(state.large_kmalloc.len(), 1);
    assert_eq!(large_kmalloc_size(&state, 1000), Some(8192));

    kfree(&mut state, &mut model, &zonelist, 0, addr).unwrap();
    assert_eq!(state.vmstat.unreclaimable_b, 0);
    assert!(state.large_kmalloc.is_empty());
    assert_eq!(large_kmalloc_size(&state, 1000), None);

    // The page is back in the buddy: the same alloc succeeds.
    let again = kmalloc_large(
        &mut state,
        &mut model,
        &zonelist,
        4097,
        GFP_KERNEL,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("re-alloc after kfree");
    assert_eq!(again, addr);
}

#[test]
fn kfree_interior_address_frees_whole_range() {
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 1, MIGRATE_UNMOVABLE as usize, 1002)
        .unwrap();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let addr = kmalloc_large(
        &mut state,
        &mut model,
        &zonelist,
        4097,
        GFP_KERNEL,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("large alloc");
    // Free via the second page of the compound allocation.
    kfree(&mut state, &mut model, &zonelist, 0, addr + 4096).unwrap();
    assert!(state.large_kmalloc.is_empty());
    assert_eq!(state.vmstat.unreclaimable_b, 0);
}

#[test]
fn kfree_null_and_unknown_are_noops() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    kfree(&mut state, &mut model, &zonelist, 0, 0).unwrap();
    // No slab and no large range: the WARN_ONCE back-off.
    kfree(&mut state, &mut model, &zonelist, 0, 0xdead_beef).unwrap();
    free_large_kmalloc(&mut state, &mut model, 0xdead_beef).unwrap();
    assert_eq!(state.vmstat.unreclaimable_b, 0);
    assert!(state.large_kmalloc.is_empty());
}

#[test]
fn double_kfree_large_is_noop() {
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 1, MIGRATE_UNMOVABLE as usize, 1004)
        .unwrap();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let addr = kmalloc_large(
        &mut state,
        &mut model,
        &zonelist,
        4097,
        GFP_KERNEL,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("large alloc");
    kfree(&mut state, &mut model, &zonelist, 0, addr).unwrap();
    // The range mark is gone: a second free must not touch
    // the buddy again (it would be FreeOnFreePage).
    kfree(&mut state, &mut model, &zonelist, 0, addr).unwrap();
    assert_eq!(state.vmstat.unreclaimable_b, 0);
    assert!(state.large_kmalloc.is_empty());
}

#[test]
fn kfree_slab_object_uses_slab_path() {
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 1010)
        .unwrap();
    let mut state = SlubState::new();
    let zonelist = [ZONE_DMA];
    let mut cache = slub::cache::KmemCache::new_zero();
    cache.name = "kfree-slab";
    cache.object_size = 64;
    cache.size = 64;
    cache.allocflags = gfp::GFP_COMP;
    cache.oo = oo(0, 64);
    cache.min = oo(0, 64);
    cache.sheaf_capacity = 4;
    let a = state.registry.insert(cache).unwrap();
    let main = state.sheaf_pool.alloc(a, 4).unwrap();
    state.cache_sheaves[a as usize].percpu[0].main = main;
    state.barns[a as usize].allocated = true;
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
    .expect("seeded slab");
    let mut out = [0u64; 1];
    let s = *state.registry.get(a).unwrap();
    alloc_from_new_slab(
        &mut state.table,
        &mut model.page_data,
        &mut state.node_lists[a as usize],
        &s,
        slab.base_pfn,
        &mut out,
        1,
    )
    .unwrap();

    kfree(&mut state, &mut model, &zonelist, a, out[0]).unwrap();
    // The slab branch: pushed to the main sheaf, no large range.
    assert_eq!(state.sheaf_pool.get(main).unwrap().size, 1);
    assert!(state.large_kmalloc.is_empty());
    // A wrong cache id on a slab object fails loud.
    assert_eq!(
        kfree(&mut state, &mut model, &zonelist, a + 1, out[0]),
        Err(SlabError::ObjectCacheMismatch(out[0], a + 1, a))
    );
}
