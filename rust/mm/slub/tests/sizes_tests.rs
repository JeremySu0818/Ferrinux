// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13b — the cache-geometry pins (design §3.12):
//! `calculate_sheaf_capacity` (S1-S3) + `calculate_sizes` (Z1-Z9). The
//! expected values are HAND-DERIVED from the frozen baseline
//! (v7.3.9 `d88db0afbbce`): `mm/slub.c` (`calculate_sizes` :8020,
//! `calculate_sheaf_capacity`, `calculate_order` :7712),
//! `mm/slab.h` (`slub_debug_orig_size` :952, `is_kmalloc_cache` :468),
//! `include/linux/slab.h` (the `kmem_cache_args`),
//! `include/linux/gfp_types.h` (the GFP bits).
//!
//! The `OrderConfig` is the reference boot config (the golden SLUB line
//! "Order=0-3, MinObjects=0, CPUs=4"): slub_min_order 0, slub_max_order
//! 3 (PAGE_ALLOC_COSTLY_ORDER), slub_min_objects 0, 4 CPUs.

use slub::cache::{
    calculate_sheaf_capacity, calculate_sizes, KmemCache, KmemCacheArgs,
    SlabFlags, GFP_COMP, GFP_DMA, GFP_DMA32, GFP_RECLAIMABLE,
    SLAB_CACHE_DMA, SLAB_CACHE_DMA32, SLAB_KMALLOC, SLAB_NO_SHEAVES,
    SLAB_NOLEAKTRACE, SLAB_RED_ZONE, SLAB_RECLAIM_ACCOUNT,
    SLAB_TYPESAFE_BY_RCU,
};
use slub::geometry::{KmemCacheOrderObjects, OrderConfig};

/// The reference boot `OrderConfig` (the golden SLUB line inputs).
fn ref_order_cfg() -> OrderConfig {
    OrderConfig {
        min_order: 0,
        max_order: 3,
        min_objects: 0,
        nr_present_cpus: 4,
        nr_cpu_ids: 4,
    }
}

/// A fresh `KmemCache` with the geometry inputs set (the fields
/// `calculate_sizes` reads); the output fields start at 0.
fn cache(object_size: u32, flags: SlabFlags, align: u32) -> KmemCache {
    KmemCache {
        flags,
        object_size,
        size: 0,
        inuse: 0,
        offset: 0,
        align,
        oo: KmemCacheOrderObjects { x: 0 },
        min: KmemCacheOrderObjects { x: 0 },
        allocflags: 0,
        sheaf_capacity: 0,
        min_partial: 0,
        name: "test",
        refcount: 0,
        ctor: None,
    }
}

/// A no-op ctor (the geometry only observes its PRESENCE).
fn test_ctor(_obj: &mut [u8]) {}

// ===========================================================================
// calculate_sheaf_capacity (slub.c).
// ===========================================================================

// --- S1: the gate branches -> 0. ---

#[test]
fn s1_sheaf_capacity_gates() {
    let args = KmemCacheArgs::new();
    // SLAB_NO_SHEAVES (the bootstrap caches) -> 0.
    let mut c = cache(0, SLAB_NO_SHEAVES, 8);
    c.size = 32;
    assert_eq!(calculate_sheaf_capacity(&c, &args), 0);
    // SLAB_NOLEAKTRACE (the kmemleak caches) -> 0.
    let mut c = cache(0, SLAB_NOLEAKTRACE, 8);
    c.size = 32;
    assert_eq!(calculate_sheaf_capacity(&c, &args), 0);
    // a debug flag (SLAB_RED_ZONE is in SLAB_DEBUG_FLAGS_MASK) -> 0.
    let mut c = cache(0, SLAB_RED_ZONE, 8);
    c.size = 32;
    assert_eq!(calculate_sheaf_capacity(&c, &args), 0);
}

// --- S2: the base-capacity formula + the kmalloc-bucket adjustment
// (args.sheaf_capacity = 0). The base capacities 4/12/26/60 produce
// sheaf sizes 64/128/240/512 -> roundups 64/128/256/512 -> caps
// 4/12/28/60. ---

#[test]
fn s2_sheaf_capacity_base_formula() {
    let args = KmemCacheArgs::new();
    // s.size < 256 -> base 60 -> roundup(32+60*8=512)=512 -> cap 60.
    let mut c = cache(0, 0, 8);
    c.size = 32;
    assert_eq!(calculate_sheaf_capacity(&c, &args), 60);
    // 256 <= s.size < 1024 -> base 26 -> roundup(32+26*8=240)=256 ->
    // cap (256-32)/8 = 28.
    let mut c = cache(0, 0, 8);
    c.size = 256;
    assert_eq!(calculate_sheaf_capacity(&c, &args), 28);
    // 1024 <= s.size < 4096 -> base 12 -> roundup(32+12*8=128)=128 ->
    // cap 12.
    let mut c = cache(0, 0, 8);
    c.size = 1024;
    assert_eq!(calculate_sheaf_capacity(&c, &args), 12);
    // s.size >= PAGE_SIZE (4096) -> base 4 -> roundup(32+4*8=64)=64 ->
    // cap 4.
    let mut c = cache(0, 0, 8);
    c.size = 4096;
    assert_eq!(calculate_sheaf_capacity(&c, &args), 4);
}

// --- S3: the explicit-request floor max(capacity, args.sheaf_capacity).
// ---

#[test]
fn s3_sheaf_capacity_explicit_floor() {
    // s.size < 256 -> cap 60. The floor above it wins.
    let mut args = KmemCacheArgs::new();
    args.sheaf_capacity = 100;
    let mut c = cache(0, 0, 8);
    c.size = 32;
    assert_eq!(calculate_sheaf_capacity(&c, &args), 100, "max(60, 100)");
    // The floor below the computed cap -> the computed cap.
    let mut args = KmemCacheArgs::new();
    args.sheaf_capacity = 10;
    let mut c = cache(0, 0, 8);
    c.size = 32;
    assert_eq!(calculate_sheaf_capacity(&c, &args), 60, "max(60, 10)");
}

// ===========================================================================
// calculate_sizes (slub.c:8020-8173, the debug-off reference path).
// ===========================================================================

// --- Z1: the common case — a small object, no special flags. The
// freelist pointer near the middle, the sheaf capacity 60, order 0. ---

#[test]
fn z1_calculate_sizes_small_object() {
    let cfg = ref_order_cfg();
    let args = KmemCacheArgs::new();
    let mut c = cache(32, 0, 8);
    assert_eq!(calculate_sizes(&args, &mut c, &cfg), 1);
    // size = ALIGN(32, 8) = 32; aligned to align 8 -> 32.
    assert_eq!(c.size, 32);
    assert_eq!(c.inuse, 32);
    // the freelist offset near the middle: ALIGN_DOWN(32/2, 8) = 16.
    assert_eq!(c.offset, 16);
    // allocflags = __GFP_COMP only (no DMA/DMA32/RECLAIM_ACCOUNT).
    assert_eq!(c.allocflags, GFP_COMP);
    // sheaf: size 32 < 256 -> base 60 -> cap 60.
    assert_eq!(c.sheaf_capacity, 60);
    // order 0 (min_objects 16, the waste loop accepts order 0);
    // oo = order_objects(0, 32) = 4096/32 = 128.
    assert_eq!(c.oo.oo_order(), 0);
    assert_eq!(c.oo.oo_objects(), 128);
    // min = oo_make(get_order(32)=0, 32) = 128.
    assert_eq!(c.min.oo_order(), 0);
    assert_eq!(c.min.oo_objects(), 128);
}

// --- Z2: SLAB_NO_SHEAVES (the bootstrap cache) -> sheaf_capacity 0. ---

#[test]
fn z2_calculate_sizes_no_sheaves() {
    let cfg = ref_order_cfg();
    let args = KmemCacheArgs::new();
    let mut c = cache(64, SLAB_NO_SHEAVES, 8);
    assert_eq!(calculate_sizes(&args, &mut c, &cfg), 1);
    assert_eq!(c.size, 64);
    assert_eq!(c.offset, 32, "ALIGN_DOWN(64/2, 8) = 32");
    assert_eq!(c.sheaf_capacity, 0, "the SLAB_NO_SHEAVES gate");
}

// --- Z3: a kmalloc cache SKIPS calculate_sheaf_capacity (it bootstraps
// sheaves later). The field keeps its prior value. ---

#[test]
fn z3_calculate_sizes_kmalloc_skips_sheaf() {
    let cfg = ref_order_cfg();
    let args = KmemCacheArgs::new();
    let mut c = cache(128, SLAB_KMALLOC, 8);
    c.sheaf_capacity = 0xDEAD; // sentinel
    assert_eq!(calculate_sizes(&args, &mut c, &cfg), 1);
    assert_eq!(
        c.sheaf_capacity, 0xDEAD,
        "is_kmalloc_cache -> the sheaf calc is skipped"
    );
}

// --- Z4: an alignment above the word size (the HWCACHE_ALIGN-style
// 64-byte alignment) grows the stride. ---

#[test]
fn z4_calculate_sizes_hwcache_align() {
    let cfg = ref_order_cfg();
    let args = KmemCacheArgs::new();
    let mut c = cache(100, 0, 64);
    assert_eq!(calculate_sizes(&args, &mut c, &cfg), 1);
    // size = ALIGN(100, 8) = 104; inuse = 104.
    assert_eq!(c.inuse, 104);
    // offset = ALIGN_DOWN(100/2=50, 8) = 48.
    assert_eq!(c.offset, 48);
    // aligned_size = ALIGN(104, 64) = 128.
    assert_eq!(c.size, 128);
}

// --- Z5: a large object -> a higher order (the fraction loop: 16 fails
// on the waste, 8 accepts) + the >= PAGE_SIZE sheaf base 4. ---

#[test]
fn z5_calculate_sizes_large_object_order3() {
    let cfg = ref_order_cfg();
    let args = KmemCacheArgs::new();
    let mut c = cache(5000, 0, 8);
    assert_eq!(calculate_sizes(&args, &mut c, &cfg), 1);
    // size = ALIGN(5000, 8) = 5000 (5000 is a multiple of 8).
    assert_eq!(c.size, 5000);
    // order 3: min_objects clamps to max_objects = 32768/5000 = 6;
    // min_order = get_order(6*5000=30000) = 3; the fraction-16 waste
    // (32768 % 5000 = 2768 > 32768/16 = 2048) fails, fraction 8
    // (2768 <= 4096) accepts order 3.
    assert_eq!(c.oo.oo_order(), 3);
    assert_eq!(c.oo.oo_objects(), 6, "32768 / 5000");
    // sheaf: size 5000 >= PAGE_SIZE -> base 4 -> cap 4.
    assert_eq!(c.sheaf_capacity, 4);
}

// --- Z6: SLAB_TYPESAFE_BY_RCU without an explicit freeptr offset -> the
// freelist pointer goes AFTER the object (the object grows by a word). ---

#[test]
fn z6_calculate_sizes_rcu_freeptr() {
    let cfg = ref_order_cfg();
    let args = KmemCacheArgs::new();
    let mut c = cache(64, SLAB_TYPESAFE_BY_RCU, 8);
    assert_eq!(calculate_sizes(&args, &mut c, &cfg), 1);
    assert_eq!(c.inuse, 64);
    assert_eq!(c.offset, 64, "the freeptr relocated after the object");
    assert_eq!(c.size, 72, "64 + 8 (the word), aligned to 8");
}

// --- Z7: a ctor without an explicit freeptr offset -> the same
// after-the-object placement. ---

#[test]
fn z7_calculate_sizes_ctor_freeptr() {
    let cfg = ref_order_cfg();
    let mut args = KmemCacheArgs::new();
    args.ctor = Some(test_ctor);
    let mut c = cache(64, 0, 8);
    assert_eq!(calculate_sizes(&args, &mut c, &cfg), 1);
    assert_eq!(c.offset, 64, "the ctor -> the freeptr after the object");
    assert_eq!(c.size, 72);
}

// --- Z8: the allocflags composition (the DMA/DMA32/RECLAIM_ACCOUNT
// bits OR-ed onto __GFP_COMP). ---

#[test]
fn z8_calculate_sizes_allocflags() {
    let cfg = ref_order_cfg();
    let args = KmemCacheArgs::new();
    let flags = SLAB_CACHE_DMA | SLAB_CACHE_DMA32 | SLAB_RECLAIM_ACCOUNT;
    let mut c = cache(64, flags, 8);
    assert_eq!(calculate_sizes(&args, &mut c, &cfg), 1);
    assert_eq!(
        c.allocflags,
        GFP_COMP | GFP_DMA | GFP_DMA32 | GFP_RECLAIMABLE
    );
}

// --- Z9: an object too large to place -> calculate_order -ENOSYS ->
// calculate_sizes returns 0. A 5 MiB object: the fallback
// get_order(5 MiB) = 11 > MAX_PAGE_ORDER (10). ---

#[test]
fn z9_calculate_sizes_order_failure() {
    let cfg = ref_order_cfg();
    let args = KmemCacheArgs::new();
    let mut c = cache(5242880, 0, 8); // 5 MiB
    assert_eq!(calculate_sizes(&args, &mut c, &cfg), 0);
}