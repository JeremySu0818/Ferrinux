// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13b — the SLUB cache-descriptor pins (design §3.12): the
//! slab_flags reference-config bit layout + the alignment helpers +
//! the cache-args defaults. Hand-derived FIRST (the derive-first
//! discipline).

use slub::cache::{
    align_down, align_up, is_aligned, KmemCacheArgs, SLAB_CACHE_DMA, SLAB_CACHE_DMA32,
    SLAB_CMPXCHG_DOUBLE, SLAB_CONSISTENCY_CHECKS, SLAB_DEBUG_FLAGS_MASK, SLAB_FLAGS_LAST_BIT,
    SLAB_HWCACHE_ALIGN, SLAB_KMALLOC, SLAB_NOLEAKTRACE, SLAB_NO_MERGE, SLAB_NO_SHEAVES,
    SLAB_NO_USER_FLAGS, SLAB_OBJECT_POISON, SLAB_PANIC, SLAB_POISON, SLAB_RECLAIM_ACCOUNT,
    SLAB_RED_ZONE, SLAB_STORE_USER, SLAB_TRACE, SLAB_TYPESAFE_BY_RCU,
};

// --- C1: the slab_flags reference-config bit layout (the enum
// compaction — the absent #ifdef members do NOT occupy positions). ---

#[test]
fn c1_slab_flags_reference_config() {
    // The enum _slab_flag_bits (slab.h:26-70) positions for the
    // reference config (MEMCG/DEBUG_OBJECTS/KASAN/KFENCE/FAILSLAB/
    // SLAB_OBJ_EXT unset, SLUB_TINY unset → RECLAIM_ACCOUNT present):
    //   0 CONSISTENCY_CHECKS, 1 RED_ZONE, 2 POISON, 3 KMALLOC,
    //   4 HWCACHE_ALIGN, 5 CACHE_DMA, 6 CACHE_DMA32, 7 STORE_USER,
    //   8 PANIC, 9 TYPESAFE_BY_RCU, 10 TRACE, [DEBUG_OBJECTS absent]
    //   11 NOLEAKTRACE, 12 NO_MERGE, [FAILSLAB/MEMCG/KASAN absent]
    //   13 NO_USER_FLAGS, [KFENCE absent] 14 RECLAIM_ACCOUNT (TINY
    //   unset → present), 15 OBJECT_POISON, 16 CMPXCHG_DOUBLE,
    //   [SLAB_OBJ_EXT absent] 17 NO_SHEAVES, 18 FLAGS_LAST_BIT.
    assert_eq!(SLAB_CONSISTENCY_CHECKS, 0x00001, "1 << 0");
    assert_eq!(SLAB_RED_ZONE, 0x00002, "1 << 1");
    assert_eq!(SLAB_POISON, 0x00004, "1 << 2");
    assert_eq!(SLAB_KMALLOC, 0x00008, "1 << 3");
    assert_eq!(SLAB_HWCACHE_ALIGN, 0x00010, "1 << 4");
    assert_eq!(SLAB_CACHE_DMA, 0x00020, "1 << 5");
    assert_eq!(SLAB_CACHE_DMA32, 0x00040, "1 << 6");
    assert_eq!(SLAB_STORE_USER, 0x00080, "1 << 7");
    assert_eq!(SLAB_PANIC, 0x00100, "1 << 8");
    assert_eq!(SLAB_TYPESAFE_BY_RCU, 0x00200, "1 << 9");
    assert_eq!(SLAB_TRACE, 0x00400, "1 << 10");
    assert_eq!(SLAB_NOLEAKTRACE, 0x00800, "1 << 11 (DEBUG_OBJECTS absent)");
    assert_eq!(SLAB_NO_MERGE, 0x01000, "1 << 12");
    assert_eq!(SLAB_NO_USER_FLAGS, 0x02000, "1 << 13");
    assert_eq!(SLAB_RECLAIM_ACCOUNT, 0x04000, "1 << 14 (TINY unset)");
    assert_eq!(SLAB_OBJECT_POISON, 0x08000, "1 << 15");
    assert_eq!(SLAB_CMPXCHG_DOUBLE, 0x10000, "1 << 16");
    assert_eq!(SLAB_NO_SHEAVES, 0x20000, "1 << 17 (SLAB_OBJ_EXT absent)");
    assert_eq!(SLAB_FLAGS_LAST_BIT, 18, "the flag-count bound");
    // The flags are distinct bits (no collision).
    let all = SLAB_CONSISTENCY_CHECKS
        | SLAB_RED_ZONE
        | SLAB_POISON
        | SLAB_KMALLOC
        | SLAB_HWCACHE_ALIGN
        | SLAB_CACHE_DMA
        | SLAB_CACHE_DMA32
        | SLAB_STORE_USER
        | SLAB_PANIC
        | SLAB_TYPESAFE_BY_RCU
        | SLAB_TRACE
        | SLAB_NOLEAKTRACE
        | SLAB_NO_MERGE
        | SLAB_NO_USER_FLAGS
        | SLAB_RECLAIM_ACCOUNT
        | SLAB_OBJECT_POISON
        | SLAB_CMPXCHG_DOUBLE
        | SLAB_NO_SHEAVES;
    assert_eq!(all.count_ones(), 18, "18 distinct flag bits");
    // The boot-cache flag combo (kmem_cache_init create_boot_cache:
    // SLAB_HWCACHE_ALIGN | SLAB_NO_SHEAVES | SLAB_NO_OBJ_EXT — the
    // last is a NO-OP, SLAB_OBJ_EXT absent → undefined flag).
    let boot_cache_flags = SLAB_HWCACHE_ALIGN | SLAB_NO_SHEAVES;
    assert_eq!(boot_cache_flags, 0x20010, "HWCACHE_ALIGN | NO_SHEAVES");
}

// --- C2: the debug-flags mask (calculate_sheaf_capacity's gate). ---

#[test]
fn c2_debug_flags_mask() {
    // SLAB_DEBUG_FLAGS_MASK = CONSISTENCY_CHECKS | RED_ZONE | POISON |
    // STORE_USER (the debug flags; the geometry-relevant subset).
    assert_eq!(
        SLAB_DEBUG_FLAGS_MASK,
        SLAB_CONSISTENCY_CHECKS | SLAB_RED_ZONE | SLAB_POISON | SLAB_STORE_USER
    );
    assert_eq!(SLAB_DEBUG_FLAGS_MASK, 0x87, "0x1 | 0x2 | 0x4 | 0x80");
    // A non-debug flag is NOT in the mask.
    assert_eq!(SLAB_DEBUG_FLAGS_MASK & SLAB_NO_SHEAVES, 0);
    assert_eq!(SLAB_DEBUG_FLAGS_MASK & SLAB_HWCACHE_ALIGN, 0);
}

// --- C3: the alignment helpers (ALIGN / ALIGN_DOWN / IS_ALIGNED). ---

#[test]
fn c3_align_helpers() {
    // align_up(x, a) = (x + a - 1) & !(a - 1).
    assert_eq!(align_up(13, 8), 16, "(13+7) & ~7 = 20 & 0xF8 = 16");
    assert_eq!(align_up(16, 8), 16, "already aligned");
    assert_eq!(align_up(0, 8), 0);
    assert_eq!(align_up(1, 8), 8);
    assert_eq!(align_up(9, 8), 16);
    assert_eq!(align_up(64, 64), 64, "cache-line align");
    assert_eq!(align_up(65, 64), 128);
    // align_down(x, a) = x & !(a - 1).
    assert_eq!(align_down(13, 8), 8, "13 & ~7 = 8");
    assert_eq!(align_down(16, 8), 16);
    assert_eq!(align_down(7, 8), 0);
    assert_eq!(align_down(0, 8), 0);
    // is_aligned(x, a) = (x & (a-1)) == 0.
    assert!(is_aligned(16, 8));
    assert!(is_aligned(0, 8));
    assert!(!is_aligned(13, 8));
    assert!(is_aligned(64, 64));
    assert!(!is_aligned(65, 64));
    // The ALIGN_DOWN(object_size/2, 8) freeptr-offset formula
    // (calculate_sizes's else branch) for representative sizes.
    assert_eq!(align_down(16 / 2, 8), 8, "object_size 16 → offset 8");
    assert_eq!(align_down(64 / 2, 8), 32, "object_size 64 → offset 32");
    assert_eq!(align_down(8 / 2, 8), 0, "object_size 8 → offset 0");
    assert_eq!(align_down(256 / 2, 8), 128);
}

// --- C4: the cache-args defaults. ---

#[test]
fn c4_cache_args_default() {
    let args = KmemCacheArgs::new();
    assert!(
        !args.use_freeptr_offset,
        "the common case: no explicit freeptr"
    );
    assert_eq!(args.freeptr_offset, 0);
    assert_eq!(args.sheaf_capacity, 0, "no explicit sheaf-capacity request");
}
