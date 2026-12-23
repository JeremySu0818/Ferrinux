// SPDX-License-Identifier: GPL-2.0-only
//! BackedObjectPool pins: allocation, write/read through backing,
//! freelist recycling (LIFO head), exhaustion, double-free and
//! pool release to the buddy.

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};
use memblock::RegionList;
use slub::cache::KmemCache;
use slub::geometry::KmemCacheOrderObjects;
use slub::gfp;
use slub::pool::BackedObjectPool;
use slub::slab::{SlabError, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT};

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
    memory.add(0, 256 << 20).unwrap();
    let spans = zone_spans(&memory, 0x10000);
    let arena = PageArena::new(sparse_backing(&memory));
    let mut m = BuddyObjModel::new(ZONE_BASE, arena, page_window(), &spans, false);
    m.memmap_init(&memory, 0x10000).unwrap();
    m.memmap_init_reserved_pages(&RegionList::new(), 0x10000)
        .unwrap();
    m
}

fn pool_cache() -> KmemCache {
    let mut c = KmemCache::new_zero();
    c.name = "pool-64";
    c.object_size = 64;
    c.size = 64;
    c.offset = 32;
    c.allocflags = gfp::GFP_COMP;
    c.oo = KmemCacheOrderObjects { x: 16 };
    c.min = c.oo;
    c
}

fn new_pool<'w>(model: &'w mut Model) -> BackedObjectPool<'w, 'static> {
    // Constructed in the caller via this helper; the 530 KiB
    // SlabTable inside is moved once, not copied per call site.
    BackedObjectPool::new(
        model,
        &[ZONE_DMA],
        0,
        &pool_cache(),
        0,
        gfp::GFP_ALLOWED_MASK_BOOT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .expect("pool")
}

fn list_pfns(m: &Model, order: usize, mt: usize) -> Vec<u64> {
    let mut v = Vec::new();
    m.walk_free_list(ZONE_DMA, order, mt, |pfn| {
        v.push(pfn);
        Ok(())
    })
    .unwrap();
    v
}

/// The pool holds a 530 KiB SlabTable; run on an 8 MiB worker
/// thread (the init_chain_tests harness precedent).
fn run_big_stack(f: impl FnOnce() + Send + 'static) {
    std::thread::Builder::new()
        .stack_size(8 * 1024 * 1024)
        .spawn(f)
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn pool_alloc_write_read_recycle() {
    run_big_stack(pool_alloc_write_read_recycle_inner);
}

fn pool_alloc_write_read_recycle_inner() {
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 500)
        .unwrap();
    let mut pool = new_pool(&mut model);
    assert_eq!(pool.base_pfn, 500);
    assert_eq!(pool.objects(), 16);
    assert_eq!(pool.free_count(), 16);
    assert_eq!(pool.inuse, 0);

    let a = pool.alloc().unwrap();
    let b = pool.alloc().unwrap();
    let c = pool.alloc().unwrap();
    assert_ne!(a, b);
    assert_ne!(b, c);
    assert_eq!(pool.inuse, 3);
    assert!(!pool.is_free(a).unwrap());

    let pat_a: Vec<u8> = (0..64u8).map(|i| 0x10 + i).collect();
    let pat_c: Vec<u8> = (0..64u8).map(|i| 0x90 + i).collect();
    pool.write_object(a, &pat_a).unwrap();
    pool.write_object(c, &pat_c).unwrap();
    let mut got = [0u8; 64];
    pool.read_object(a, &mut got).unwrap();
    assert_eq!(got.as_slice(), pat_a.as_slice());
    pool.read_object(c, &mut got).unwrap();
    assert_eq!(got.as_slice(), pat_c.as_slice());

    // Free the middle object: the next alloc takes it (LIFO head).
    pool.free(b).unwrap();
    assert!(pool.is_free(b).unwrap());
    assert_eq!(pool.alloc().unwrap(), b);
    // Double-free detection.
    pool.free(b).unwrap();
    assert_eq!(pool.free(b), Err(SlabError::ObjectPoolDoubleFree(b)));
    // Foreign address.
    assert_eq!(
        pool.free(0xDEAD_0000),
        Err(SlabError::SlabNotFound(0xDEAD_0000))
    );

    // Release: the buddy page returns and vmstat nets to zero (the
    // two-step parts release — the window borrow ends first).
    let (parts, _window) = pool.into_parts();
    let parts = parts.free_pool(&mut model).unwrap();
    assert_eq!(parts.inuse, 0);
    assert_eq!(parts.vmstat.unreclaimable_b, 0);
    assert_eq!(list_pfns(&model, 0, MIGRATE_UNMOVABLE as usize), vec![500]);
}

#[test]
fn pool_exhaustion_and_failed_new() {
    run_big_stack(pool_exhaustion_and_failed_new_inner);
}

fn pool_exhaustion_and_failed_new_inner() {
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, 501)
        .unwrap();
    let mut pool = new_pool(&mut model);
    let mut addrs = Vec::new();
    for _ in 0..16 {
        addrs.push(pool.alloc().unwrap());
    }
    assert_eq!(pool.free_count(), 0);
    assert_eq!(pool.alloc(), Err(SlabError::ObjectPoolExhausted));
    // Freeing one makes room again.
    pool.free(addrs[5]).unwrap();
    assert_eq!(pool.alloc().unwrap(), addrs[5]);

    // No buddy blocks: pool creation fails with no state retained.
    let mut empty = seeded_model();
    match BackedObjectPool::new(
        &mut empty,
        &[ZONE_DMA],
        0,
        &pool_cache(),
        0,
        gfp::GFP_ALLOWED_MASK_BOOT,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    ) {
        Err(SlabError::SlabAllocationFailed) => {}
        other => panic!("expected SlabAllocationFailed, got {other:?}"),
    }
}
