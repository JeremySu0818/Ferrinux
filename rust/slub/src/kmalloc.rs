//! M-B.13b — the kmalloc bucket geometry (design §3.12).
//!
//! The kmalloc size-bucket table + `kmalloc_size_roundup` — the
//! bucket-rounding primitive `calculate_sheaf_capacity` uses to size
//! a sheaf to exactly a kmalloc bucket, and the init chain's
//! `create_kmalloc_caches` / `setup_kmalloc_cache_index_table` build
//! on. The bucket geometry is FIXED reference-config data (the
//! tables are static initializers; the x86-64 `minalign` ==
//! `ARCH_KMALLOC_MINALIGN` == 8 means no per-arch bucket re-alignment,
//! so a kmalloc cache's `object_size` == `kmalloc_info[idx].size`).
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`).

use crate::geometry::{fls, get_order, MAX_PAGE_ORDER, PAGE_SHIFT, PAGE_SIZE};

// ---------------------------------------------------------------------------
// The kmalloc size constants (include/linux/slab.h).
// ---------------------------------------------------------------------------

/// `KMALLOC_SHIFT_LOW` (`include/linux/slab.h:668-670` — the `#ifndef`
/// default; x86-64 does not define it earlier because
/// `ARCH_KMALLOC_MINALIGN` == 8, not > 8).
pub const KMALLOC_SHIFT_LOW: u32 = 3;

/// `KMALLOC_MIN_SIZE` (`include/linux/slab.h:682-684` — `1 <<
/// KMALLOC_SHIFT_LOW` = 8; x86-64 `ARCH_KMALLOC_MINALIGN` == 8).
pub const KMALLOC_MIN_SIZE: u32 = 1 << KMALLOC_SHIFT_LOW;

/// `KMALLOC_SHIFT_HIGH` (`include/linux/slab.h:666` — `PAGE_SHIFT + 1`
/// = 13; no `#ifndef` override).
pub const KMALLOC_SHIFT_HIGH: u32 = PAGE_SHIFT + 1;

/// `KMALLOC_SHIFT_MAX` (`include/linux/slab.h:667` — `MAX_PAGE_ORDER +
/// PAGE_SHIFT` = 10 + 12 = 22).
pub const KMALLOC_SHIFT_MAX: u32 = MAX_PAGE_ORDER + PAGE_SHIFT;

/// `KMALLOC_MAX_CACHE_SIZE` (`include/linux/slab.h:675` — `1 <<
/// KMALLOC_SHIFT_HIGH` = 8192; the largest size served by a slab
/// cache bucket).
pub const KMALLOC_MAX_CACHE_SIZE: u32 = 1 << KMALLOC_SHIFT_HIGH;

/// `KMALLOC_MAX_SIZE` (`include/linux/slab.h:673` — `1 <<
/// KMALLOC_SHIFT_MAX` = 4 MiB; the largest allocatable kmalloc size).
pub const KMALLOC_MAX_SIZE: u32 = 1 << KMALLOC_SHIFT_MAX;

// ---------------------------------------------------------------------------
// The kmalloc bucket tables (mm/slab_common.c — fixed reference data).
// ---------------------------------------------------------------------------

/// `kmalloc_info[].size` (`mm/slab_common.c:888-911` — the bucket size
/// per cache index). The index layout is NON-monotonic: the small
/// non-power-of-two buckets (kmalloc-96 at index 1, kmalloc-192 at
/// index 2) precede the power-of-two buckets (kmalloc-8 at index 3,
/// ...). Index 0 is the zero-size sentinel.
pub const KMALLOC_INFO_SIZE: [u32; 22] = [
    0,        // 0  (ZERO_SIZE_PTR sentinel)
    96,       // 1  kmalloc-96
    192,      // 2  kmalloc-192
    8,        // 3  kmalloc-8
    16,       // 4  kmalloc-16
    32,       // 5  kmalloc-32
    64,       // 6  kmalloc-64
    128,      // 7  kmalloc-128
    256,      // 8  kmalloc-256
    512,      // 9  kmalloc-512
    1024,     // 10 kmalloc-1k
    2048,     // 11 kmalloc-2k
    4096,     // 12 kmalloc-4k
    8192,     // 13 kmalloc-8k
    16384,    // 14 kmalloc-16k
    32768,    // 15 kmalloc-32k
    65536,    // 16 kmalloc-64k
    131072,   // 17 kmalloc-128k
    262144,   // 18 kmalloc-256k
    524288,   // 19 kmalloc-512k
    1048576,  // 20 kmalloc-1M
    2097152,  // 21 kmalloc-2M
];

/// `kmalloc_size_index[24]` (`mm/slab_common.c:772-797`) — maps a
/// small size (<= 192, in 8-byte steps via `size_index_elem(bytes) =
/// (bytes - 1) / 8`) to its kmalloc cache index. `setup_kmalloc_cache_
/// index_table` (slab_common.c:924) patches it only when
/// `KMALLOC_MIN_SIZE` >= 64/128 (not the x86-64 case — MIN_SIZE 8), so
/// the static initializer stands.
pub const KMALLOC_SIZE_INDEX: [u8; 24] = [
    3,  // 8   -> kmalloc-8
    4,  // 16  -> kmalloc-16
    5,  // 24  -> kmalloc-32
    5,  // 32  -> kmalloc-32
    6,  // 40  -> kmalloc-64
    6,  // 48  -> kmalloc-64
    6,  // 56  -> kmalloc-64
    6,  // 64  -> kmalloc-64
    1,  // 72  -> kmalloc-96
    1,  // 80  -> kmalloc-96
    1,  // 88  -> kmalloc-96
    1,  // 96  -> kmalloc-96
    7,  // 104 -> kmalloc-128
    7,  // 112 -> kmalloc-128
    7,  // 120 -> kmalloc-128
    7,  // 128 -> kmalloc-128
    2,  // 136 -> kmalloc-192
    2,  // 144 -> kmalloc-192
    2,  // 152 -> kmalloc-192
    2,  // 160 -> kmalloc-192
    2,  // 168 -> kmalloc-192
    2,  // 176 -> kmalloc-192
    2,  // 184 -> kmalloc-192
    2,  // 192 -> kmalloc-192
];

/// `size_index_elem(bytes)` (`mm/slab.h:419-422` — `(bytes - 1) / 8`):
/// the small-bucket index-table element for a size.
pub const fn size_index_elem(bytes: u32) -> u32 {
    (bytes - 1) / 8
}

// ---------------------------------------------------------------------------
// kmalloc_size_roundup.
// ---------------------------------------------------------------------------

/// `kmalloc_size_roundup(size)` (`mm/slab_common.c:799-823`) — the
/// kmalloc bucket size for a given request size.
///
/// The baseline flow (cited):
/// 1. `if (size && size <= KMALLOC_MAX_CACHE_SIZE)`: the slab-cache
///    bucket path — `kmalloc_slab(size, NULL, GFP_KERNEL, token(0),
///    SLAB_ALLOC_DEFAULT)->object_size`. With the normal token/type,
///    `kmalloc_slab` (slab.h:431-449) picks `index =
///    kmalloc_size_index[size_index_elem(size)]` for `size <= 192`,
///    else `index = fls(size - 1)`, and returns the cache's
///    `object_size` == `kmalloc_info[index].size` (x86-64 `minalign`
///    == 8 == `ARCH_KMALLOC_MINALIGN` → no re-alignment).
/// 2. `else if (size && size <= KMALLOC_MAX_SIZE)`: the page-order
///    path — `PAGE_SIZE << get_order(size)`.
/// 3. `else`: return `size` (0 → ZERO_SIZE_PTR; very large → may fail).
///
/// TYPE NOTE: the baseline uses `size_t` (u64 on x86-64); every kmalloc
/// size the function is defined for (<= `KMALLOC_MAX_SIZE` = 4 MiB) fits
/// `u32`, and the sheaf-capacity caller's inputs (32 + capacity*8 <= 512)
/// are far below, so the mirror uses `u32`. `get_order` widens to u64.
pub fn kmalloc_size_roundup(size: u32) -> u32 {
    if size != 0 && size <= KMALLOC_MAX_CACHE_SIZE {
        // The slab-cache bucket path (kmalloc_slab -> object_size).
        let index = if size <= 192 {
            KMALLOC_SIZE_INDEX[size_index_elem(size) as usize] as u32
        } else {
            fls(size - 1)
        };
        KMALLOC_INFO_SIZE[index as usize]
    } else if size != 0 && size <= KMALLOC_MAX_SIZE {
        // The page-order path (above the largest slab-cache bucket).
        PAGE_SIZE << (get_order(u64::from(size)) as u32)
    } else {
        // 0 (ZERO_SIZE_PTR) or above KMALLOC_MAX_SIZE (may fail).
        size
    }
}