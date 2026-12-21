// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13f.2 — the create/merge path unit tests (the pure functions:
//! the merge masks, the unmergeability gates, the merge walk + the
//! alias adjustments). The full `kmem_cache_create` (the descriptor
//! alloc + the geometry + the node init) is verified by the oracle
//! differential (design §3.16 f.2b).

use slub::cache::{
    KmemCache, KmemCacheArgs, SlabFlags, SLAB_CACHE_DMA, SLAB_KMALLOC, SLAB_NO_MERGE,
    SLAB_RECLAIM_ACCOUNT, SLAB_TYPESAFE_BY_RCU,
};
use slub::create::{
    __kmem_cache_alias, find_mergeable, slab_args_unmergeable, slab_unmergeable,
    SLAB_FLAGS_PERMITTED, SLAB_MERGE_SAME, SLAB_NEVER_MERGE, SLAB_NOMERGE,
};
use slub::slab::CacheRegistry;

fn dummy_ctor(_obj: &mut [u8]) {}

fn cache(size: u32, flags: SlabFlags, refcount: i32) -> KmemCache {
    let mut c = KmemCache::new_zero();
    c.size = size;
    c.object_size = size;
    c.flags = flags;
    c.refcount = refcount;
    c
}

/// A registry with the 2 dead statics (ids 0, 1 — the `find_mergeable`
/// walk starts at id 2, the `slab_caches` surface) + the test caches
/// (ids 2+, the insert order = the creation order = the list tail → head).
fn registry_with(caches: &[KmemCache]) -> CacheRegistry {
    let mut r = CacheRegistry::new();
    r.insert(KmemCache::new_zero()).unwrap();
    r.insert(KmemCache::new_zero()).unwrap();
    for c in caches {
        r.insert(*c).unwrap();
    }
    r
}

// --- the masks (the reference-config evaluation) ---

#[test]
fn masks_reference_config() {
    // SLAB_MERGE_SAME = RECLAIM_ACCOUNT(14) | CACHE_DMA(5) | CACHE_DMA32(6)
    // — ACCOUNT/MAY_ACCOUNT unused (MEMCG unset).
    assert_eq!(SLAB_MERGE_SAME, 0x4060);
    // SLAB_NEVER_MERGE = DEBUG_FLAGS(0,1,2,7,10) | TYPESAFE_BY_RCU(9) |
    // NOLEAKTRACE(11) | NO_MERGE(12) — FAILSLAB/OBJ_EXT_IN_OBJ unused.
    assert_eq!(SLAB_NEVER_MERGE, 0x1E87);
    // SLAB_FLAGS_PERMITTED = bits 0-14 (OBJECT_POISON/CMPXCHG_DOUBLE/
    // NO_SHEAVES outside).
    assert_eq!(SLAB_FLAGS_PERMITTED, 0x7FFF);
    // SLAB_MERGE_DEFAULT=y → merging enabled.
    const { assert!(!SLAB_NOMERGE) };
}

// --- the unmergeability gates ---

#[test]
fn slab_unmergeable_gates() {
    assert!(slab_unmergeable(&cache(64, 0, -1)));
    assert!(slab_unmergeable(&cache(64, SLAB_NO_MERGE, 1)));
    assert!(slab_unmergeable(&cache(64, SLAB_TYPESAFE_BY_RCU, 1)));
    assert!(!slab_unmergeable(&cache(64, 0, 1)));
    assert!(!slab_unmergeable(&cache(64, SLAB_KMALLOC, 1)));
}

#[test]
fn slab_args_unmergeable_gates() {
    let mut args = KmemCacheArgs::new();
    args.ctor = Some(dummy_ctor);
    assert!(slab_args_unmergeable(&args, 0));
    args.ctor = None;
    assert!(slab_args_unmergeable(&args, SLAB_NO_MERGE));
    assert!(!slab_args_unmergeable(&args, 0));
}

// --- the merge walk ---

#[test]
fn find_mergeable_decisions() {
    let args = KmemCacheArgs::new();
    let r = registry_with(&[cache(64, 0, 1)]);
    assert_eq!(find_mergeable(&r, 64, 0, &args), Some(2)); // exact
    assert_eq!(find_mergeable(&r, 60, 0, &args), Some(2)); // 60 → 64
    assert_eq!(find_mergeable(&r, 65, 0, &args), None); // 65 → 72 > 64
                                                        // MERGE_SAME mismatch (RECLAIM_ACCOUNT vs 0).
    assert_eq!(find_mergeable(&r, 64, SLAB_RECLAIM_ACCOUNT, &args), None);
    // an unmergeable target (refcount -1) is skipped.
    let r2 = registry_with(&[cache(64, 0, -1)]);
    assert_eq!(find_mergeable(&r2, 64, 0, &args), None);
    // the size-diff gate (72 - 64 = 8 >= 8).
    let r3 = registry_with(&[cache(72, 0, 1)]);
    assert_eq!(find_mergeable(&r3, 64, 0, &args), None);
    assert_eq!(find_mergeable(&r3, 68, 0, &args), Some(2)); // 68 → 72
}

#[test]
fn find_mergeable_dma_same() {
    let args = KmemCacheArgs::new();
    let r = registry_with(&[cache(64, SLAB_CACHE_DMA, 1)]);
    assert_eq!(find_mergeable(&r, 64, SLAB_CACHE_DMA, &args), Some(2));
    assert_eq!(find_mergeable(&r, 64, 0, &args), None); // MERGE_SAME mismatch
}

#[test]
fn find_mergeable_reverse_walk_order() {
    let args = KmemCacheArgs::new();
    // A (id 2, older), B (id 3, newer) — the reverse walk (oldest →
    // newest) visits A first.
    let r = registry_with(&[cache(64, 0, 1), cache(64, 0, 1)]);
    assert_eq!(find_mergeable(&r, 64, 0, &args), Some(2));
}

// --- the alias adjustments ---

#[test]
fn kmem_cache_alias_refcount() {
    let mut r = registry_with(&[cache(64, 0, 1)]);
    let args = KmemCacheArgs::new();
    assert_eq!(__kmem_cache_alias(&mut r, 64, 0, &args), Some(2));
    assert_eq!(r.get(2).unwrap().refcount, 2);
    assert_eq!(__kmem_cache_alias(&mut r, 200, 0, &args), None); // no merge
    assert_eq!(r.get(2).unwrap().refcount, 2);
}

#[test]
fn kmem_cache_alias_object_size_grows() {
    let mut a = cache(64, 0, 1);
    a.object_size = 32;
    a.inuse = 32;
    let mut r = registry_with(&[a]);
    let args = KmemCacheArgs::new();
    // request 60 → 64 → merges; object_size max(32, 60) = 60; inuse
    // max(32, ALIGN(60, 8) = 64) = 64.
    assert_eq!(__kmem_cache_alias(&mut r, 60, 0, &args), Some(2));
    let a = r.get(2).unwrap();
    assert_eq!(a.object_size, 60);
    assert_eq!(a.inuse, 64);
    assert_eq!(a.refcount, 2);
}
