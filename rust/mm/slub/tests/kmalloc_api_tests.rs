// SPDX-License-Identifier: GPL-2.0-only
//! Public `kmalloc` family pins (include/linux/slab.h,
//! mm/slub.c:5475, 6963): the `ZERO_SIZE_PTR` gate,
//! `__GFP_ZERO` zeroing, `kmalloc_array` overflow, and the
//! `krealloc` preserve / copy / free decisions.

use buddy::{
    BuddyObjModel, MIGRATE_UNMOVABLE, MemmapSpan, NR_SECTION_ROOTS, PAGES_PER_SECTION, PageArena,
    SECTION_MAP_SIZE, SectionTable, ZONE_DMA, zone_spans,
};
use memblock::RegionList;
use slub::cache::KmemCache;
use slub::geometry::{KmemCacheOrderObjects, OO_SHIFT};
use slub::gfp;
use slub::kmalloc::KmallocCacheType;
use slub::kmalloc_api::{kcalloc, kmalloc, kmalloc_array, krealloc, kzalloc};
use slub::ksize::ZERO_SIZE_PTR;
use slub::sheaf::{GFP_KERNEL, SlubState, new_slab};
use slub::slab::{NUMA_NO_NODE, SLAB_ALLOC_DEFAULT, SlabError, alloc_from_new_slab};
use slub::slabmem;

/// The live-slab count (the memmap enumeration — the `Q` summary's
/// slab count, the old `SlabTable::len` replacement).
fn slab_count(model: &buddy::BuddyObjModel<'_>) -> usize {
    let mut n = 0usize;
    let mut cb = |_| n += 1;
    slub::slabmem::for_each_slab(model, &mut cb);
    n
}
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

fn bucket_cache(name: &'static str, size: u32, order: u32, objects: u32) -> KmemCache {
    let mut c = KmemCache::new_zero();
    c.name = name;
    c.object_size = size;
    c.size = size;
    c.allocflags = gfp::GFP_COMP;
    c.oo = oo(order, objects);
    c.min = oo(order, objects);
    c.sheaf_capacity = 4;
    c
}

/// Two buckets: idx 6 (64-byte requests, 128-byte objects)
/// and idx 13 (8192-byte requests), each with a main sheaf
/// and an allocated barn.
fn setup(state: &mut SlubState, model: &mut Model) {
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 2000)
        .unwrap();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 1, MIGRATE_UNMOVABLE as usize, 2010)
        .unwrap();
    // An order-4 block for the large-kmalloc tests (9000 bytes).
    model
        .oracle_seed_buddy_block(ZONE_DMA, 4, MIGRATE_UNMOVABLE as usize, 2048)
        .unwrap();
    let small = state
        .registry
        .insert(bucket_cache("kmalloc-128", 128, 0, 32))
        .unwrap();
    let big = state
        .registry
        .insert(bucket_cache("kmalloc-8192", 8192, 1, 1))
        .unwrap();
    for (id, idx) in [(small, 6), (big, 13)] {
        state.barns[id as usize].allocated = true;
        state.kmalloc_maps.caches[KmallocCacheType::Normal as usize][idx] = id;
    }
    // Pre-fill each main sheaf from a real slab so the fast
    // path serves the allocations (no empty-main replace).
    for (id, base_pfn, count) in [(small, 2000u64, 4u32), (big, 2010, 1)] {
        let zonelist = [ZONE_DMA];
        let slab = new_slab(
            state,
            model,
            &zonelist,
            id,
            0,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE,
        )
        .unwrap()
        .expect("seeded slab");
        assert_eq!(slab.base_pfn, base_pfn);
        let mut out = vec![0u64; count as usize];
        let s = *state.registry.get(id).unwrap();
        alloc_from_new_slab(
            &mut *model,
            &mut state.node_lists[id as usize],
            &s,
            base_pfn,
            &mut out,
            count,
        )
        .unwrap();
        let main = state.sheaf_pool.alloc(id, 4).unwrap();
        let sheaf = state.sheaf_pool.get_mut(main).unwrap();
        sheaf.objects[..count as usize].copy_from_slice(&out);
        sheaf.size = count;
        state.cache_sheaves[id as usize].percpu[0].main = main;
    }
}

#[test]
fn kmalloc_zero_returns_sentinel() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    setup(&mut state, &mut model);
    let zonelist = [ZONE_DMA];
    let before = slab_count(&model);
    assert_eq!(
        kmalloc(&mut state, &mut model, &zonelist, 0, GFP_KERNEL).unwrap(),
        Some(ZERO_SIZE_PTR)
    );
    assert_eq!(slab_count(&model), before, "no slab allocated for size 0");
}

#[test]
fn kmalloc_and_kzalloc_zeroing() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    setup(&mut state, &mut model);
    let zonelist = [ZONE_DMA];
    let p = kmalloc(&mut state, &mut model, &zonelist, 64, GFP_KERNEL)
        .unwrap()
        .expect("alloc");
    // Stamp the object, free it back to the main sheaf.
    slabmem::write_bytes(&mut model, p, &[0xFF; 64]).unwrap();
    let cache_id = slabmem::cache_id(&model, p >> 12).unwrap();
    slub::large::kfree(&mut state, &mut model, &zonelist, cache_id, p).unwrap();
    // kzalloc re-takes the same object from the sheaf and zeroes it.
    let q = kzalloc(&mut state, &mut model, &zonelist, 64, GFP_KERNEL)
        .unwrap()
        .expect("kzalloc");
    assert_eq!(q, p);
    let mut buf = [0xFFu8; 64];
    slabmem::read_into(&model, q, &mut buf).unwrap();
    assert!(buf.iter().all(|&b| b == 0), "kzalloc must zero the object");
}

#[test]
fn kmalloc_array_overflow_is_null() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    setup(&mut state, &mut model);
    let zonelist = [ZONE_DMA];
    assert_eq!(
        kmalloc_array(&mut state, &mut model, &zonelist, u32::MAX, 2, GFP_KERNEL).unwrap(),
        None
    );
    assert!(
        kmalloc_array(&mut state, &mut model, &zonelist, 4, 16, GFP_KERNEL)
            .unwrap()
            .is_some()
    );
    assert!(
        kcalloc(&mut state, &mut model, &zonelist, 2, 32, GFP_KERNEL)
            .unwrap()
            .is_some()
    );
}

#[test]
fn krealloc_preserve_grow_and_zero_size() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    setup(&mut state, &mut model);
    let zonelist = [ZONE_DMA];
    let p = kmalloc(&mut state, &mut model, &zonelist, 64, GFP_KERNEL)
        .unwrap()
        .expect("alloc");
    slabmem::write_bytes(&mut model, p, &[0xAB; 64]).unwrap();
    // Shrink within the bucket (object_size 128): preserved.
    assert_eq!(
        krealloc(&mut state, &mut model, &zonelist, p, 32, GFP_KERNEL).unwrap(),
        Some(p)
    );
    // Grow past the bucket: allocate, copy 64 bytes, free old.
    let q = krealloc(&mut state, &mut model, &zonelist, p, 8192, GFP_KERNEL)
        .unwrap()
        .expect("grow");
    assert_ne!(q, p);
    let mut buf = [0u8; 64];
    slabmem::read_into(&model, q, &mut buf).unwrap();
    assert!(buf.iter().all(|&b| b == 0xAB), "the first 64 bytes move");
    // Zero size: free and return the sentinel.
    assert_eq!(
        krealloc(&mut state, &mut model, &zonelist, q, 0, GFP_KERNEL).unwrap(),
        Some(ZERO_SIZE_PTR)
    );
}

#[test]
fn krealloc_null_and_unknown() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    setup(&mut state, &mut model);
    let zonelist = [ZONE_DMA];
    assert!(
        krealloc(&mut state, &mut model, &zonelist, 0, 64, GFP_KERNEL)
            .unwrap()
            .is_some()
    );
    assert_eq!(
        krealloc(
            &mut state,
            &mut model,
            &zonelist,
            0xdead_beef,
            64,
            GFP_KERNEL
        ),
        Err(SlabError::KreallocUnknownObject(0xdead_beef))
    );
}

#[test]
fn krealloc_large_grow_fails_loud_and_preserves() {
    let mut model = seeded_model();
    let mut state = SlubState::new();
    setup(&mut state, &mut model);
    let zonelist = [ZONE_DMA];
    let addr = kmalloc(&mut state, &mut model, &zonelist, 9000, GFP_KERNEL)
        .unwrap()
        .expect("large alloc");
    // Past the order-4 block capacity (64 KiB): growth would
    // need a byte copy, which fails loud.
    assert_eq!(
        krealloc(&mut state, &mut model, &zonelist, addr, 70000, GFP_KERNEL),
        Err(SlabError::KreallocLargeGrow(addr))
    );
    // The allocation is untouched.
    assert!(state.large_kmalloc.contains(addr >> 12));
    // A fitting krealloc preserves it.
    assert_eq!(
        krealloc(&mut state, &mut model, &zonelist, addr, 8192, GFP_KERNEL).unwrap(),
        Some(addr)
    );
}
