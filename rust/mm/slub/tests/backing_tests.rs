// SPDX-License-Identifier: GPL-2.0-only
//! M-B.22 (backing) — the slab bytes ARE the buddy page block
//! (design docs/design/backing-owned-pages.md). The expected values
//! are HAND-DERIVED from the frozen baseline (v7.3.9
//! `d88db0afbbce`): `mm/slub.c` (allocate_slab :3447-3507 —
//! `start = slab_address(slab)` :3495, the page block IS the slab's
//! byte range; __free_slab :3522+ returns the SAME block; no side
//! pool exists upstream). The pin config has CONFIG_MEMCG unset →
//! account_slab is the vmstat delta only; slub_max_order = 3 caps
//! oo-orders.
//!
//! The pre-fix model DOUBLE-OWNED storage: `allocate_slab` took the
//! buddy block AND `SlabTable::insert` first-fit a run from the
//! bounded `chunks` pool (`BACKING_PAGE_CAP` = 128 pages) — the
//! distinguishing input below is the 17th order-3 slab (136 chunks
//! against the 128 cap): pre-fix `Err(BackingPoolExhausted(8))` while
//! the buddy STILL holds the seeded free block — a failure upstream
//! cannot produce. Post-fix: all 17 succeed and the ONLY failure
//! mode is the graceful `Ok(None)` after both oo and min-order buddy
//! attempts fail (slub.c:3470-3479).

use buddy::{
    zone_spans, BuddyObjModel, MemmapSpan, PageArena, SectionTable, MIGRATE_UNMOVABLE,
    NR_SECTION_ROOTS, PAGES_PER_SECTION, SECTION_MAP_SIZE, ZONE_DMA,
};
use memblock::RegionList;
use slub::cache::{calculate_min_partial, KmemCache};
use slub::geometry::{KmemCacheOrderObjects, OO_SHIFT};
use slub::gfp;
use slub::sheaf::{new_slab, SlubState, GFP_KERNEL};
use slub::slab::{free_slab, object_address, NUMA_NO_NODE, SLAB_ALLOC_DEFAULT};
use slub::slabmem;

type Model = BuddyObjModel<'static>;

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

fn oo(order: u32, objects: u32) -> KmemCacheOrderObjects {
    KmemCacheOrderObjects {
        x: (order << OO_SHIFT) + objects,
    }
}

fn test_cache(
    name: &'static str,
    object_size: u32,
    stride: u32,
    oo_pack: KmemCacheOrderObjects,
    min: KmemCacheOrderObjects,
) -> KmemCache {
    let mut c = KmemCache::new_zero();
    c.name = name;
    c.object_size = object_size;
    c.size = stride;
    // The slub.c `s->offset` freepointer placement (RED_EDGE not
    // required — the pin has FREELIST_HARDENED unset; a non-zero
    // offset pins the obj*stride+offset byte arithmetic).
    c.offset = 64;
    // The create_cache leg every real cache carries: `s->allocflags
    // |= __GFP_COMP` (the compound marks the B4a record's order read
    // needs on order-0 slabs it is a no-op — prep writes the mirror
    // for order > 0 only).
    c.allocflags = gfp::GFP_COMP;
    c.oo = oo_pack;
    c.min = min;
    c.sheaf_capacity = 0;
    c.min_partial = calculate_min_partial(stride);
    c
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

/// The order-3 cache: 32 × 1024-byte objects = exactly one 8-page
/// block; min = one order-0 block of 4 objects (the fallback leg).
fn order3_cache(state: &mut SlubState) -> u32 {
    state
        .registry
        .insert(test_cache("bk-order3", 1024, 1024, oo(3, 32), oo(0, 4)))
        .unwrap()
}

/// The pin config's `slub_max_order` geometry means an order-3 oo
/// is the pinned maximum; the 17 blocks (136 chunks) exceed the
/// retired pool while the buddy is still non-empty at the 17th.
const SEEDED_ORDER3_BLOCKS: u64 = 17;

#[test]
fn backing_buddy_exhaustion_is_the_only_slab_failure() {
    let mut model = seeded_model();
    for i in 0..SEEDED_ORDER3_BLOCKS {
        model
            .oracle_seed_buddy_block(ZONE_DMA, 3, MIGRATE_UNMOVABLE as usize, i * 8)
            .unwrap();
    }
    let mut state = SlubState::new();
    let cache_id = order3_cache(&mut state);
    let zonelist = [ZONE_DMA];

    // 1..=17: EVERY slab succeeds. The buddy has exactly 17 blocks;
    // pre-fix the pool (128 chunks) fails at the 17th insert with
    // BackingPoolExhausted(8) while block 17 is still free — the
    // double-ownership divergence.
    let mut slabs = Vec::new();
    for n in 1..=SEEDED_ORDER3_BLOCKS {
        let alloc = new_slab(
            &mut state,
            &mut model,
            &zonelist,
            cache_id,
            GFP_KERNEL,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE,
        )
        .unwrap_or_else(|e| panic!("slab {n} of {SEEDED_ORDER3_BLOCKS} failed: {e:?}"));
        let alloc = alloc.unwrap_or_else(|| panic!("slab {n} of {SEEDED_ORDER3_BLOCKS}: None"));
        assert_eq!(alloc.order, 3);
        assert_eq!(alloc.objects, 32);
        slabs.push(alloc.base_pfn);
    }
    assert_eq!(slabs.len(), 17);
    // All 17 seeded blocks were consumed (no page left for the 18th
    // oo order-3 OR the order-0 min fallback).
    assert_eq!(model.nr_free_pages(), 0, "the seed pool is drained");

    // The 18th: the upstream graceful failure — oo order-3 fails,
    // min order-0 fails, `allocate_slab` returns NULL
    // (slub.c:3470-3479) → Ok(None), no hard error.
    let none = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        cache_id,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap();
    assert!(none.is_none(), "buddy exhaustion yields the graceful None");
}

#[test]
fn backing_freepointer_and_address_paths_share_storage() {
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 3, MIGRATE_UNMOVABLE as usize, 0)
        .unwrap();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 3, MIGRATE_UNMOVABLE as usize, 8)
        .unwrap();
    let mut state = SlubState::new();
    let cache_id = order3_cache(&mut state);
    let zonelist = [ZONE_DMA];
    let alloc = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        cache_id,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("one order-3 slab");
    let idx = alloc.base_pfn;
    let stride = 1024u32;
    let offset = 64u32;

    // Internal-memory-path identity: set_freepointer indexes the
    // object slot at obj * stride + offset (entry-relative, the
    // slub.c:569-577 arithmetic); write_bytes/read_into are keyed by
    // the KERNEL ADDRESS (the direct-map `slab_address + off`). On
    // the same page block the two must address THE SAME BYTE: write
    // the link 3 → 5 through the freepointer op and read the raw
    // little-endian address at object_address(3) + offset through
    // the address path.
    slabmem::set_freepointer(&mut model, idx, stride, offset, 3, 5).unwrap();
    let mut buf = [0u8; 8];
    slabmem::read_into(
        &model,
        object_address(alloc.base_pfn, stride, 3) + offset as u64,
        &mut buf,
    )
    .unwrap();
    assert_eq!(
        u64::from_le_bytes(buf),
        object_address(alloc.base_pfn, stride, 5),
        "the freepointer slot byte range IS the window address range"
    );

    // Stride isolation: bytes written at object 2 are absent at
    // object 3 (each object occupies exactly its stride in the
    // window).
    slabmem::write_bytes(
        &mut model,
        object_address(alloc.base_pfn, stride, 2),
        &[0xA5u8; 16],
    )
    .unwrap();
    let mut probe = [0u8; 16];
    slabmem::read_into(
        &model,
        object_address(alloc.base_pfn, stride, 3),
        &mut probe,
    )
    .unwrap();
    assert!(probe.iter().all(|&b| b != 0xA5), "objects do not overlap");
    slabmem::read_into(
        &model,
        object_address(alloc.base_pfn, stride, 2),
        &mut probe,
    )
    .unwrap();
    assert!(probe.iter().all(|&b| b == 0xA5), "the write landed in full");

    // Cross-slab isolation: a SECOND slab's bytes are a DIFFERENT
    // page block (pre-fix both drew byte ranges from the shared
    // chunk pool; post-fix the window key is the page block's own
    // address — distinct blocks never alias).
    let alloc2 = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        cache_id,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("second order-3 slab");
    assert_ne!(alloc.base_pfn, alloc2.base_pfn);
    let mut probe2 = [0u8; 16];
    slabmem::read_into(
        &model,
        object_address(alloc2.base_pfn, stride, 2),
        &mut probe2,
    )
    .unwrap();
    assert!(
        probe2.iter().all(|&b| b == 0),
        "the new slab's fresh page block reads zeroed (insert zeroing), never the previous slab's bytes"
    );
}

#[test]
fn backing_release_is_byte_silent() {
    // B3 (docs/design/backing-owned-pages.md §5): `__free_slab`
    // (slub.c:3522-3537) hands the page from the last freelist use
    // straight to free_frozen_pages — the release path writes NO
    // object byte (`__slab_clear_pfmemalloc` / `page->mapping =
    // NULL` / `__ClearPageSlab` touch the metadata, `unaccount_slab`
    // the vmstat). Residue therefore belongs to the NEXT buddy
    // owner; the model's claim-side determinism is insert's
    // zero-fill (bk1's recycle pin), not a release-side scrub.
    let mut model = seeded_model();
    model
        .oracle_seed_buddy_block(ZONE_DMA, 3, MIGRATE_UNMOVABLE as usize, 0)
        .unwrap();
    let mut state = SlubState::new();
    let cache_id = order3_cache(&mut state);
    let zonelist = [ZONE_DMA];
    let alloc = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        cache_id,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .unwrap()
    .expect("one order-3 slab");

    // A consumer write: object 5's payload bytes (the freepointer
    // slot is payload once allocated).
    let pattern = [0xA5u8; 16];
    let obj5 = object_address(alloc.base_pfn, 1024, 5);
    slabmem::write_bytes(&mut model, obj5, &pattern).unwrap();

    let before = model.nr_free_pages();
    let accounted = state.vmstat.unreclaimable_b;
    assert_eq!(accounted, 8 * 4096, "the order-3 block is accounted");
    let s = *state.registry.get(cache_id).unwrap();
    free_slab(&mut model, &mut state.vmstat, &s, alloc.base_pfn).unwrap();

    // External behavior: the block is BACK in the buddy at its
    // order, the vmstat reversed, the side-table entry gone.
    assert_eq!(model.nr_free_pages(), before + 8, "the 8 pages returned");
    assert_eq!(state.vmstat.unreclaimable_b, 0, "the vmstat reversal");
    assert!(
        !slabmem::is_slab(&model, alloc.base_pfn),
        "the record's PGTY_slab tag drops in the buddy free's page_type reset — the B4a __ClearPageSlab teardown"
    );

    // Internal memory path (the pin's byte behavior): the released
    // block's bytes are UNTOUCHED — the direct-map read a later
    // owner performs sees the consumer residue. (Pre-B3 the
    // tombstone zero-filled the range through the window AFTER the
    // buddy return: this read saw zeros — a release-side write
    // upstream cannot perform.)
    let mut buf = [0u8; 16];
    model
        .page_data
        .read_bytes(obj5, &mut buf)
        .expect("in-window");
    assert_eq!(buf, pattern, "the release path wrote no bytes");
}

/// The live-slab count (the memmap enumeration — B4a: the record IS
/// the membership index; duplicated per test file, witness
/// independence).
fn slab_count(model: &Model) -> usize {
    let mut n = 0usize;
    let mut cb = |_| n += 1;
    slabmem::for_each_slab(model, &mut cb);
    n
}

#[test]
fn backing_no_slab_count_bound() {
    // B4a (docs/design/backing-owned-pages.md §7): the pin keeps
    // per-slab state IN the head page's memmap record (mm/slab.h
    // "Reuses the bits in struct page", page_slab() = PGTY_slab
    // cast) — metadata coverage is the memmap's, so a slab-count
    // failure upstream cannot produce. The bounded side table
    // (SLAB_CAP = 128) failed the 129th insert with
    // `SlabTableOverflow` WHILE the buddy still held the 129th
    // block: the §3.1 double-ownership shape on the metadata leg.
    let mut model = seeded_model();
    const SLABS: u64 = 129;
    for i in 0..SLABS {
        model
            .oracle_seed_buddy_block(ZONE_DMA, 0, MIGRATE_UNMOVABLE as usize, i)
            .unwrap();
    }
    let mut state = SlubState::new();
    // An order-0-max cache: exactly one block per slab, so 129
    // blocks == 129 concurrent slabs (the order-3_cache would
    // exhaust the buddy first and mask the metadata leg).
    let cache_id = state
        .registry
        .insert(test_cache("bk-count", 1024, 1024, oo(0, 4), oo(0, 4)))
        .unwrap();
    let zonelist = [ZONE_DMA];
    let mut slabs = Vec::new();
    for _n in 1..=SLABS {
        let alloc = new_slab(
            &mut state,
            &mut model,
            &zonelist,
            cache_id,
            GFP_KERNEL,
            SLAB_ALLOC_DEFAULT,
            NUMA_NO_NODE,
        )
        .expect("no metadata failure exists upstream")
        .expect("a seeded block is free for every one of the 129 slabs");
        slabs.push(alloc);
    }

    // The graceful path is the ONLY exhaustion (design §3.2):
    // the buddy is now empty and new_slab reports NULL, like
    // upstream's `alloc_slab_page → NULL → allocate_slab → NULL`.
    let after = new_slab(
        &mut state,
        &mut model,
        &zonelist,
        cache_id,
        GFP_KERNEL,
        SLAB_ALLOC_DEFAULT,
        NUMA_NO_NODE,
    )
    .expect("buddy exhaustion is never an error");
    assert!(after.is_none(), "exhaustion surfaces as None, not Err");

    // The internal memory path (B4a record leg): all 129 head
    // records carry the PGTY_slab tag, tagged with the cache id and
    // the oo(0,4) object count — the memmap is the membership index
    // (no slot budget), and the `for_each_slab` enumeration is the
    // same set, base_pfn ASCENDING.
    let mut enumerated: Vec<u64> = Vec::new();
    let mut cb = |p: u64| enumerated.push(p);
    slabmem::for_each_slab(&model, &mut cb);
    let mut expected: Vec<u64> = slabs.iter().map(|a| a.base_pfn).collect();
    expected.sort_unstable();
    assert_eq!(enumerated, expected, "the 129-slab set, ascending");
    for a in &slabs {
        assert!(slabmem::is_slab(&model, a.base_pfn));
        assert_eq!(slabmem::cache_id(&model, a.base_pfn).unwrap(), cache_id);
        assert_eq!(slabmem::objects(&model, a.base_pfn).unwrap(), 4);
    }
    assert_eq!(slab_count(&model), SLABS as usize);
}
