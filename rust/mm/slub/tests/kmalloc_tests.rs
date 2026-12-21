// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13b — the kmalloc bucket-geometry + cache-creation pins
//! (design §3.12). The expected values are HAND-DERIVED from the
//! frozen baseline (v7.3.9 `d88db0afbbce`): `mm/slab_common.c` (the
//! tables + `kmalloc_size_roundup` + `new_kmalloc_cache`/
//! `create_kmalloc_caches` :959-1057), `mm/slab.h` (`size_index_elem`,
//! `kmalloc_slab`), `include/linux/slab.h` (the KMALLOC_* constants +
//! `enum kmalloc_cache_type` :711-739), `include/linux/memcontrol.h`
//! (`mem_cgroup_kmem_disabled` :1827-1830).

use slub::boot::ARCH_KMALLOC_MINALIGN;
use slub::cache::{
    KmemCache, GFP_COMP, GFP_DMA, GFP_RECLAIMABLE, SLAB_CACHE_DMA,
    SLAB_KMALLOC, SLAB_RECLAIM_ACCOUNT,
};
use slub::geometry::{KmemCacheOrderObjects, OrderConfig};
use slub::kmalloc::{
    create_kmalloc_cache_geometry, kmalloc_cache_type_flags,
    kmalloc_minalign, size_index_elem, kmalloc_size_roundup,
    DMA_GET_CACHE_ALIGNMENT, ALL_KMALLOC_TYPES, KMALLOC_CREATE_INDEXES,
    KMALLOC_INFO_SIZE, KMALLOC_MAX_CACHE_SIZE, KMALLOC_MAX_SIZE,
    KMALLOC_MIN_SIZE, KMALLOC_NAMES, KMALLOC_SHIFT_HIGH, KMALLOC_SHIFT_LOW,
    KMALLOC_SHIFT_MAX, KMALLOC_SIZE_INDEX, KmallocCacheType, NR_KMALLOC_TYPES,
};

// --- K1: the kmalloc constants + the bucket tables (the fixed
// reference-config data). ---

#[test]
fn k1_kmalloc_constants() {
    // include/linux/slab.h: KMALLOC_SHIFT_LOW 3 (:669), MIN_SIZE 8
    // (:683), SHIFT_HIGH = PAGE_SHIFT+1 = 13 (:666), SHIFT_MAX =
    // MAX_PAGE_ORDER+PAGE_SHIFT = 22 (:667), MAX_CACHE_SIZE = 1<<13
    // = 8192 (:675), MAX_SIZE = 1<<22 = 4 MiB (:673).
    assert_eq!(KMALLOC_SHIFT_LOW, 3);
    assert_eq!(KMALLOC_MIN_SIZE, 8);
    assert_eq!(KMALLOC_SHIFT_HIGH, 13);
    assert_eq!(KMALLOC_SHIFT_MAX, 22);
    assert_eq!(KMALLOC_MAX_CACHE_SIZE, 8192);
    assert_eq!(KMALLOC_MAX_SIZE, 4194304);
}

#[test]
fn k1_bucket_tables() {
    // kmalloc_info[].size (slab_common.c:888-911) — the NON-monotonic
    // index layout (kmalloc-96 @ 1, kmalloc-192 @ 2, then the
    // power-of-two buckets @ 3+).
    assert_eq!(
        KMALLOC_INFO_SIZE,
        [
            0, 96, 192, 8, 16, 32, 64, 128, 256, 512, 1024, 2048, 4096,
            8192, 16384, 32768, 65536, 131072, 262144, 524288, 1048576,
            2097152
        ]
    );
    // kmalloc_size_index[24] (slab_common.c:772-797) — the small-size
    // (<= 192, 8-byte steps) → cache-index map.
    assert_eq!(
        KMALLOC_SIZE_INDEX,
        [
            3, 4, 5, 5, 6, 6, 6, 6, 1, 1, 1, 1, 7, 7, 7, 7, 2, 2, 2, 2, 2,
            2, 2, 2
        ]
    );
    // size_index_elem(bytes) = (bytes - 1) / 8 (slab.h:419-422).
    assert_eq!(size_index_elem(8), 0);
    assert_eq!(size_index_elem(64), 7);
    assert_eq!(size_index_elem(192), 23);
}

// --- K2: kmalloc_size_roundup (slab_common.c:799-823) — the bucket
// size for a request. Hand-derived per the baseline flow. ---

#[test]
fn k2_roundup_small_buckets() {
    // size == 0 → return size (:821).
    assert_eq!(kmalloc_size_roundup(0), 0);
    // The small-bucket path (size <= 192): index =
    // kmalloc_size_index[(size-1)/8], bucket = kmalloc_info[index].
    assert_eq!(kmalloc_size_roundup(1), 8, "elem 0 -> idx 3 -> 8");
    assert_eq!(kmalloc_size_roundup(8), 8, "elem 0 -> idx 3 -> 8");
    assert_eq!(kmalloc_size_roundup(9), 16, "elem 1 -> idx 4 -> 16");
    assert_eq!(kmalloc_size_roundup(16), 16, "elem 1 -> idx 4 -> 16");
    assert_eq!(kmalloc_size_roundup(24), 32, "elem 2 -> idx 5 -> 32");
    assert_eq!(kmalloc_size_roundup(32), 32, "elem 3 -> idx 5 -> 32");
    assert_eq!(kmalloc_size_roundup(40), 64, "elem 4 -> idx 6 -> 64");
    assert_eq!(kmalloc_size_roundup(64), 64, "elem 7 -> idx 6 -> 64");
    // The non-power-of-two 96 bucket.
    assert_eq!(kmalloc_size_roundup(72), 96, "elem 8 -> idx 1 -> 96");
    assert_eq!(kmalloc_size_roundup(96), 96, "elem 11 -> idx 1 -> 96");
    // The 128 / 192 buckets.
    assert_eq!(kmalloc_size_roundup(104), 128, "elem 12 -> idx 7 -> 128");
    assert_eq!(kmalloc_size_roundup(128), 128, "elem 15 -> idx 7 -> 128");
    assert_eq!(kmalloc_size_roundup(136), 192, "elem 16 -> idx 2 -> 192");
    assert_eq!(kmalloc_size_roundup(192), 192, "elem 23 -> idx 2 -> 192");
}

#[test]
fn k2_roundup_large_buckets() {
    // size > 192 (and <= KMALLOC_MAX_CACHE_SIZE): index = fls(size-1).
    assert_eq!(kmalloc_size_roundup(193), 256, "fls(192)=8 -> 256");
    assert_eq!(kmalloc_size_roundup(256), 256, "fls(255)=8 -> 256");
    assert_eq!(kmalloc_size_roundup(257), 512, "fls(256)=9 -> 512");
    assert_eq!(kmalloc_size_roundup(512), 512, "fls(511)=9 -> 512");
    assert_eq!(kmalloc_size_roundup(513), 1024, "fls(512)=10 -> 1024");
    assert_eq!(kmalloc_size_roundup(4096), 4096, "fls(4095)=12 -> 4096");
    assert_eq!(kmalloc_size_roundup(8192), 8192, "fls(8191)=13 -> 8192");
}

#[test]
fn k2_roundup_page_order_and_edges() {
    // Above KMALLOC_MAX_CACHE_SIZE (and <= KMALLOC_MAX_SIZE): the
    // page-order path, PAGE_SIZE << get_order(size) (:814-815).
    // get_order(8193) = fls64((8193-1)>>12) = fls64(2) = 2 -> 16384.
    assert_eq!(kmalloc_size_roundup(8193), 16384);
    // get_order(4 MiB) = fls64((4194304-1)>>12) = fls64(1023) = 10 ->
    // 4 MiB.
    assert_eq!(kmalloc_size_roundup(4194304), 4194304);
    // Above KMALLOC_MAX_SIZE: return size (:820).
    assert_eq!(kmalloc_size_roundup(4194305), 4194305);
}

// --- K3: the sheaf-capacity bucket-adjustment inputs (the four base
// capacities' roundup: 32 + capacity*8). ---

#[test]
fn k3_sheaf_bucket_adjustment_roundups() {
    // calculate_sheaf_capacity's base capacities 4/12/26/60 produce
    // sheaf sizes 32+4*8=64, 32+12*8=128, 32+26*8=240, 32+60*8=512.
    assert_eq!(kmalloc_size_roundup(64), 64, "cap 4 -> 64");
    assert_eq!(kmalloc_size_roundup(128), 128, "cap 12 -> 128");
    assert_eq!(kmalloc_size_roundup(240), 256, "cap 26 -> 240 -> 256");
    assert_eq!(kmalloc_size_roundup(512), 512, "cap 60 -> 512");
    // The resulting capacities after (size - 32) / 8.
    assert_eq!((64 - 32) / 8, 4);
    assert_eq!((128 - 32) / 8, 12);
    assert_eq!((256 - 32) / 8, 28, "240 rounds to 256 -> cap 28");
    assert_eq!((512 - 32) / 8, 60);
}

// ===========================================================================
// The kmalloc cache creation geometry (K4-K9) — new_kmalloc_cache /
// create_kmalloc_caches / create_kmalloc_cache (slab_common.c:743-755,
// 959-1057).
// ===========================================================================

/// The reference boot `OrderConfig` (as the other test files).
fn ref_order_cfg() -> OrderConfig {
    OrderConfig {
        min_order: 0,
        max_order: 3,
        min_objects: 0,
        nr_present_cpus: 4,
        nr_cpu_ids: 4,
    }
}

/// A fresh zeroed `KmemCache` (the `kmem_cache_zalloc` starting point —
/// create_kmalloc_cache_geometry operates on an allocated descriptor).
fn fresh_cache() -> KmemCache {
    KmemCache {
        flags: 0,
        object_size: 0,
        size: 0,
        inuse: 0,
        offset: 0,
        align: 0,
        oo: KmemCacheOrderObjects { x: 0 },
        min: KmemCacheOrderObjects { x: 0 },
        allocflags: 0,
        sheaf_capacity: 0,
        min_partial: 0,
        name: "",
        refcount: 0,
        ctor: None,
    }
}

// --- K4: the type enumeration (the reference-config resolution). ---

#[test]
fn k4_kmalloc_cache_types() {
    // enum kmalloc_cache_type (include/linux/slab.h:711-739): ZONE_DMA=y
    // → KMALLOC_DMA distinct (2, after RECLAIM); MEMCG/SLAB_OBJ_EXT
    // unset → CGROUP/NO_OBJ_EXT alias NORMAL; SLUB_TINY unset →
    // RECLAIM distinct (1); PARTITION_CACHES unset → NR 0 →
    // PARTITION_END 0. NOTE: no KMALLOC_DMA32 enumerator in this tree.
    assert_eq!(KmallocCacheType::Normal as u32, 0);
    assert_eq!(KmallocCacheType::Reclaim as u32, 1);
    assert_eq!(KmallocCacheType::Dma as u32, 2);
    assert_eq!(NR_KMALLOC_TYPES, 3);
    assert_eq!(
        ALL_KMALLOC_TYPES,
        [
            KmallocCacheType::Normal,
            KmallocCacheType::Reclaim,
            KmallocCacheType::Dma
        ]
    );
}

// --- K5: the name table (the INIT_KMALLOC_INFO macro). ---

#[test]
fn k5_kmalloc_cache_names() {
    // slab_common.c:872-882: "kmalloc-" #sz / "kmalloc-rcl-" #sz
    // (SLUB_TINY unset) / "dma-kmalloc-" #sz (ZONE_DMA=y — NOTE the
    // dma-kmalloc- prefix). The short sizes per the INIT_KMALLOC_INFO
    // calls (:888-911). Index 0 (the zero-size sentinel) never created.
    assert_eq!(
        KMALLOC_NAMES[KmallocCacheType::Normal as usize],
        [
            "kmalloc-0",
            "kmalloc-96",
            "kmalloc-192",
            "kmalloc-8",
            "kmalloc-16",
            "kmalloc-32",
            "kmalloc-64",
            "kmalloc-128",
            "kmalloc-256",
            "kmalloc-512",
            "kmalloc-1k",
            "kmalloc-2k",
            "kmalloc-4k",
            "kmalloc-8k",
        ]
    );
    assert_eq!(
        KMALLOC_NAMES[KmallocCacheType::Reclaim as usize],
        [
            "kmalloc-rcl-0",
            "kmalloc-rcl-96",
            "kmalloc-rcl-192",
            "kmalloc-rcl-8",
            "kmalloc-rcl-16",
            "kmalloc-rcl-32",
            "kmalloc-rcl-64",
            "kmalloc-rcl-128",
            "kmalloc-rcl-256",
            "kmalloc-rcl-512",
            "kmalloc-rcl-1k",
            "kmalloc-rcl-2k",
            "kmalloc-rcl-4k",
            "kmalloc-rcl-8k",
        ]
    );
    assert_eq!(
        KMALLOC_NAMES[KmallocCacheType::Dma as usize],
        [
            "dma-kmalloc-0",
            "dma-kmalloc-96",
            "dma-kmalloc-192",
            "dma-kmalloc-8",
            "dma-kmalloc-16",
            "dma-kmalloc-32",
            "dma-kmalloc-64",
            "dma-kmalloc-128",
            "dma-kmalloc-256",
            "dma-kmalloc-512",
            "dma-kmalloc-1k",
            "dma-kmalloc-2k",
            "dma-kmalloc-4k",
            "dma-kmalloc-8k",
        ]
    );
}

// --- K6: the per-type flags + the minalign no-realignment fact. ---

#[test]
fn k6_kmalloc_cache_type_flags_and_minalign() {
    // new_kmalloc_cache (slab_common.c:975-999): NORMAL 0; RECLAIM
    // SLAB_RECLAIM_ACCOUNT (the distinct-enumerator branch); DMA
    // SLAB_CACHE_DMA (ZONE_DMA=y). create_kmalloc_cache ORs
    // SLAB_KMALLOC (:751).
    assert_eq!(kmalloc_cache_type_flags(KmallocCacheType::Normal), 0);
    assert_eq!(
        kmalloc_cache_type_flags(KmallocCacheType::Reclaim),
        SLAB_RECLAIM_ACCOUNT
    );
    assert_eq!(
        kmalloc_cache_type_flags(KmallocCacheType::Dma),
        SLAB_CACHE_DMA
    );
    // The created-cache flags (| SLAB_KMALLOC).
    assert_eq!(
        kmalloc_cache_type_flags(KmallocCacheType::Normal) | SLAB_KMALLOC,
        0x8
    );
    assert_eq!(
        kmalloc_cache_type_flags(KmallocCacheType::Reclaim) | SLAB_KMALLOC,
        0x4008
    );
    assert_eq!(
        kmalloc_cache_type_flags(KmallocCacheType::Dma) | SLAB_KMALLOC,
        0x28
    );
    // __kmalloc_minalign (slab_common.c:959-968): max(dma_get_cache_
    // alignment()=1, arch_slab_minalign()=8) = 8 — the DMA_BOUNCE
    // branch compiled out (CONFIG_DMA_BOUNCE_UNALIGNED_KMALLOC unset).
    assert_eq!(DMA_GET_CACHE_ALIGNMENT, 1);
    assert_eq!(kmalloc_minalign(), 8);
    // 8 > ARCH_KMALLOC_MINALIGN (8) is FALSE -> no bucket re-alignment
    // (aligned_size = kmalloc_info[idx].size, aligned_idx = idx — the
    // MIPS-only path, slab_common.c:1018-1021).
    assert!(!(kmalloc_minalign() > ARCH_KMALLOC_MINALIGN));
}

// --- K7: the creation index sequence (create_kmalloc_caches). ---

#[test]
fn k7_kmalloc_create_index_sequence() {
    // slab_common.c:1043-1049: idx 1 (KMALLOC_MIN_SIZE 8 <= 32 —
    // kmalloc-96), idx 2 (8 <= 64 — kmalloc-192), then
    // KMALLOC_SHIFT_LOW(3) ..= KMALLOC_SHIFT_HIGH(13) (kmalloc-8 ..
    // kmalloc-8k). Type-major loop: 3 types × 13 = 39 caches.
    assert_eq!(
        KMALLOC_CREATE_INDEXES,
        [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]
    );
    const { assert!(KMALLOC_MIN_SIZE <= 32, "idx 1 created") };
    const { assert!(KMALLOC_MIN_SIZE <= 64, "idx 2 created") };
    assert_eq!(KMALLOC_SHIFT_LOW, 3);
    assert_eq!(KMALLOC_SHIFT_HIGH, 13);
    assert_eq!(NR_KMALLOC_TYPES * KMALLOC_CREATE_INDEXES.len(), 39);
}

// --- K8: the per-cache geometry (the order progression + the
// per-type flags/allocflags). ---

#[test]
fn k8_kmalloc_cache_geometry() {
    let cfg = ref_order_cfg();

    // kmalloc-8 (Normal, idx 3): align = max(8, 1<<tz(8)=8) = 8;
    // size = ALIGN(8, 8) = 8; offset = ALIGN_DOWN(4, 8) = 0; order 0
    // (min_order get_order(128) = 0; waste 0); 4096/8 = 512 objects.
    let mut c = fresh_cache();
    create_kmalloc_cache_geometry(&mut c, KmallocCacheType::Normal, 3, &cfg);
    assert_eq!(c.name, "kmalloc-8");
    assert_eq!(c.flags, 0x8, "SLAB_KMALLOC");
    assert_eq!(c.align, 8);
    assert_eq!(c.object_size, 8);
    assert_eq!(c.size, 8);
    assert_eq!(c.inuse, 8);
    assert_eq!(c.offset, 0);
    assert_eq!(c.oo.oo_order(), 0);
    assert_eq!(c.oo.oo_objects(), 512);
    assert_eq!(c.min.oo_order(), 0);
    assert_eq!(c.min.oo_objects(), 512);
    assert_eq!(c.allocflags, GFP_COMP);
    assert_eq!(c.sheaf_capacity, 0, "kmalloc -> the sheaf calc skipped");

    // kmalloc-96 (Normal, idx 1): align = max(8, 1<<tz(96)=32) = 32;
    // size = ALIGN(96, 32) = 96; offset = ALIGN_DOWN(48, 8) = 48;
    // order 0 (min_order get_order(1536) = 0; waste 4096 % 96 = 64 <=
    // 256); 4096/96 = 42 objects.
    let mut c = fresh_cache();
    create_kmalloc_cache_geometry(&mut c, KmallocCacheType::Normal, 1, &cfg);
    assert_eq!(c.name, "kmalloc-96");
    assert_eq!(c.align, 32);
    assert_eq!(c.size, 96);
    assert_eq!(c.offset, 48);
    assert_eq!(c.oo.oo_order(), 0);
    assert_eq!(c.oo.oo_objects(), 42);

    // kmalloc-192 (Normal, idx 2): align = max(8, 1<<tz(192)=64) = 64;
    // size = ALIGN(192, 64) = 192; offset = ALIGN_DOWN(96, 8) = 96;
    // order 0 (waste 4096 % 192 = 64); 4096/192 = 21 objects.
    let mut c = fresh_cache();
    create_kmalloc_cache_geometry(&mut c, KmallocCacheType::Normal, 2, &cfg);
    assert_eq!(c.name, "kmalloc-192");
    assert_eq!(c.align, 64);
    assert_eq!(c.size, 192);
    assert_eq!(c.offset, 96);
    assert_eq!(c.oo.oo_order(), 0);
    assert_eq!(c.oo.oo_objects(), 21);

    // kmalloc-512 (Normal, idx 9): align 512; size 512; offset 256;
    // order 1 (max_objects 64 -> min_objects 16 -> min_order
    // get_order(16*512=8192) = 1; waste 8192 % 512 = 0); 8192/512 = 16
    // objects; min = oo_make(get_order(512)=0, 512) = (0, 8).
    let mut c = fresh_cache();
    create_kmalloc_cache_geometry(&mut c, KmallocCacheType::Normal, 9, &cfg);
    assert_eq!(c.name, "kmalloc-512");
    assert_eq!(c.align, 512);
    assert_eq!(c.size, 512);
    assert_eq!(c.offset, 256);
    assert_eq!(c.oo.oo_order(), 1);
    assert_eq!(c.oo.oo_objects(), 16);
    assert_eq!(c.min.oo_order(), 0);
    assert_eq!(c.min.oo_objects(), 8);

    // kmalloc-1k (Normal, idx 10): align 1024; size 1024; offset 512;
    // order 2 (min_order get_order(16*1024=16384) = 2; waste 0);
    // 16384/1024 = 16 objects; min = oo_make(get_order(1024)=0, 1024)
    // = (0, 4).
    let mut c = fresh_cache();
    create_kmalloc_cache_geometry(&mut c, KmallocCacheType::Normal, 10, &cfg);
    assert_eq!(c.name, "kmalloc-1k");
    assert_eq!(c.align, 1024);
    assert_eq!(c.size, 1024);
    assert_eq!(c.oo.oo_order(), 2);
    assert_eq!(c.oo.oo_objects(), 16);
    assert_eq!(c.min.oo_order(), 0);
    assert_eq!(c.min.oo_objects(), 4);

    // kmalloc-8k (Normal, idx 13): align 8192; size 8192; offset 4096;
    // order 3 (max_objects 32768/8192 = 4 -> min_objects 4 -> min_order
    // get_order(4*8192=32768) = 3; waste 0); 32768/8192 = 4 objects;
    // min = oo_make(get_order(8192)=1, 8192) = (1, 1).
    let mut c = fresh_cache();
    create_kmalloc_cache_geometry(&mut c, KmallocCacheType::Normal, 13, &cfg);
    assert_eq!(c.name, "kmalloc-8k");
    assert_eq!(c.align, 8192);
    assert_eq!(c.size, 8192);
    assert_eq!(c.offset, 4096);
    assert_eq!(c.oo.oo_order(), 3);
    assert_eq!(c.oo.oo_objects(), 4);
    assert_eq!(c.min.oo_order(), 1);
    assert_eq!(c.min.oo_objects(), 1);

    // kmalloc-rcl-256 (Reclaim, idx 8): flags 0x4008 (RECLAIM_ACCOUNT
    // | KMALLOC); allocflags GFP_COMP | GFP_RECLAIMABLE; align 256;
    // order 0, 16 objects.
    let mut c = fresh_cache();
    create_kmalloc_cache_geometry(&mut c, KmallocCacheType::Reclaim, 8, &cfg);
    assert_eq!(c.name, "kmalloc-rcl-256");
    assert_eq!(c.flags, 0x4008);
    assert_eq!(c.align, 256);
    assert_eq!(c.size, 256);
    assert_eq!(c.allocflags, GFP_COMP | GFP_RECLAIMABLE);
    assert_eq!(c.oo.oo_order(), 0);
    assert_eq!(c.oo.oo_objects(), 16);

    // dma-kmalloc-64 (Dma, idx 6): flags 0x28 (CACHE_DMA | KMALLOC);
    // allocflags GFP_COMP | GFP_DMA; align 64; order 0, 64 objects.
    let mut c = fresh_cache();
    create_kmalloc_cache_geometry(&mut c, KmallocCacheType::Dma, 6, &cfg);
    assert_eq!(c.name, "dma-kmalloc-64");
    assert_eq!(c.flags, 0x28);
    assert_eq!(c.align, 64);
    assert_eq!(c.size, 64);
    assert_eq!(c.allocflags, GFP_COMP | GFP_DMA);
    assert_eq!(c.oo.oo_order(), 0);
    assert_eq!(c.oo.oo_objects(), 64);
}

// --- K9: setup_kmalloc_cache_index_table is a NO-OP for the
// reference config (the static table stands). ---

#[test]
fn k9_setup_kmalloc_cache_index_table_noop() {
    // setup_kmalloc_cache_index_table (slab_common.c:924-957): the
    // BUILD_BUG_ON passes (KMALLOC_MIN_SIZE 8 <= 256, power of 2);
    // loop 1 `for (i = 8; i < KMALLOC_MIN_SIZE; i += 8)` — 8 < 8 is
    // false, empty; `KMALLOC_MIN_SIZE >= 64` false; `>= 128` false →
    // no patching (the table comment: "The standard arches will not
    // generate any code here"). The static kmalloc_size_index
    // initializer (pinned in K1) is the complete truth.
    const { assert!(KMALLOC_MIN_SIZE < 64) };
    const { assert!(KMALLOC_MIN_SIZE < 128) };
    const { assert!(KMALLOC_MIN_SIZE <= 256) };
    assert_eq!(KMALLOC_SIZE_INDEX[size_index_elem(8) as usize], 3);
    assert_eq!(KMALLOC_SIZE_INDEX[size_index_elem(96) as usize], 1);
    assert_eq!(KMALLOC_SIZE_INDEX[size_index_elem(192) as usize], 2);
}