//! M-B.13b — the kmalloc bucket-geometry pins (design §3.12). The
//! expected values are HAND-DERIVED from the frozen baseline
//! (v7.3.9 `d88db0afbbce`): `mm/slab_common.c` (the tables +
//! `kmalloc_size_roundup`), `mm/slab.h` (`size_index_elem`,
//! `kmalloc_slab`), `include/linux/slab.h` (the KMALLOC_* constants).

use slub::kmalloc::{
    kmalloc_size_roundup, size_index_elem, KMALLOC_INFO_SIZE,
    KMALLOC_MAX_CACHE_SIZE, KMALLOC_MAX_SIZE, KMALLOC_MIN_SIZE,
    KMALLOC_SHIFT_HIGH, KMALLOC_SHIFT_LOW, KMALLOC_SHIFT_MAX,
    KMALLOC_SIZE_INDEX,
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