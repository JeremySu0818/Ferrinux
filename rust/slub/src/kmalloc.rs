// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13b — the kmalloc bucket geometry + the kmalloc cache creation
//! geometry (design §3.12).
//!
//! The kmalloc size-bucket table + `kmalloc_size_roundup` — the
//! bucket-rounding primitive `calculate_sheaf_capacity` uses to size
//! a sheaf to exactly a kmalloc bucket — and the init chain's
//! `create_kmalloc_caches` / `new_kmalloc_cache` creation geometry
//! (the type/index sequence, the per-type names/flags, the
//! `__kmalloc_minalign` no-realignment fact). The bucket geometry is
//! FIXED reference-config data (the tables are static initializers;
//! the x86-64 `minalign` == `ARCH_KMALLOC_MINALIGN` == 8 means no
//! per-arch bucket re-alignment, so a kmalloc cache's `object_size`
//! == `kmalloc_info[idx].size`).
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`).

use crate::boot::{arch_slab_minalign, create_boot_cache};
use crate::cache::{
    KmemCache, SlabFlags, SLAB_CACHE_DMA, SLAB_KMALLOC, SLAB_RECLAIM_ACCOUNT,
};
use crate::geometry::{fls, get_order, OrderConfig, MAX_PAGE_ORDER, PAGE_SHIFT, PAGE_SIZE};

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

// ---------------------------------------------------------------------------
// The kmalloc cache types (include/linux/slab.h — enum kmalloc_cache_type).
// ---------------------------------------------------------------------------

/// `enum kmalloc_cache_type` (include/linux/slab.h:711-739) — the
/// REFERENCE-CONFIG resolution (CONFIG_ZONE_DMA=y, CONFIG_MEMCG unset,
/// CONFIG_SLAB_OBJ_EXT unset, CONFIG_SLUB_TINY unset,
/// CONFIG_KMALLOC_PARTITION_CACHES unset → KMALLOC_PARTITION_CACHES_NR
/// = 0, include/linux/slab.h:700):
///
/// - `KMALLOC_NORMAL` = 0.
/// - `KMALLOC_CGROUP` / `KMALLOC_NO_OBJ_EXT` alias to NORMAL (the
///   `#ifndef` members — MEMCG/SLAB_OBJ_EXT unset).
/// - `KMALLOC_PARTITION_START` = 0, `KMALLOC_PARTITION_END` = 0 (NR 0).
/// - `KMALLOC_RECLAIM` = 1 (SLUB_TINY unset → the distinct enumerator
///   after PARTITION_END = 0).
/// - `KMALLOC_DMA` = 2 (ZONE_DMA=y → the distinct enumerator after
///   RECLAIM). NOTE: there is NO `KMALLOC_DMA32` enumerator in this
///   tree — DMA32 is not a separate cache type (the allocation path's
///   concern, M-B.13c).
/// - `NR_KMALLOC_TYPES` = 3.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum KmallocCacheType {
    /// `KMALLOC_NORMAL` (0).
    Normal = 0,
    /// `KMALLOC_RECLAIM` (1 — SLUB_TINY unset).
    Reclaim = 1,
    /// `KMALLOC_DMA` (2 — CONFIG_ZONE_DMA=y).
    Dma = 2,
}

/// `NR_KMALLOC_TYPES` (3 — the reference-config enumeration count).
pub const NR_KMALLOC_TYPES: usize = 3;

/// The type-iteration order (the `create_kmalloc_caches` loop —
/// slab_common.c:1043: `for (type = KMALLOC_NORMAL; type <
/// NR_KMALLOC_TYPES; type++)`).
pub const ALL_KMALLOC_TYPES: [KmallocCacheType; NR_KMALLOC_TYPES] = [
    KmallocCacheType::Normal,
    KmallocCacheType::Reclaim,
    KmallocCacheType::Dma,
];

// ---------------------------------------------------------------------------
// The kmalloc cache names (the INIT_KMALLOC_INFO macro).
// ---------------------------------------------------------------------------

/// The cache names — the `INIT_KMALLOC_INFO(__size, __short_size)`
/// macro (slab_common.c:872-882): `.name[KMALLOC_NORMAL] = "kmalloc-"
/// #sz` + `KMALLOC_RCL_NAME` (slab_common.c:838-842 —
/// `.name[KMALLOC_RECLAIM] = "kmalloc-rcl-" #sz`, SLUB_TINY unset →
/// present) + `KMALLOC_DMA_NAME` (slab_common.c:826-830 —
/// `.name[KMALLOC_DMA] = "dma-kmalloc-" #sz`, ZONE_DMA=y; NOTE the
/// "dma-kmalloc-" prefix, not "kmalloc-dma-"). `KMALLOC_CGROUP_NAME`
/// (MEMCG unset — absent), `KMALLOC_PARTITION_NAME` (PARTITION_CACHES
/// unset — absent), `KMALLOC_NO_OBJ_EXT_NAME` (SLAB_OBJ_EXT unset —
/// absent). The short sizes per the INIT_KMALLOC_INFO calls
/// (slab_common.c:888-911): 96, 192, 8, 16, 32, 64, 128, 256, 512,
/// 1k, 2k, 4k, 8k. Index 0 (the zero-size sentinel,
/// INIT_KMALLOC_INFO(0, 0)) is never created (the loop starts at 1) —
/// included for structural fidelity.
pub const KMALLOC_NAMES: [[&str; 14]; NR_KMALLOC_TYPES] = [
    // KMALLOC_NORMAL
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
    ],
    // KMALLOC_RECLAIM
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
    ],
    // KMALLOC_DMA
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
    ],
];

// ---------------------------------------------------------------------------
// The kmalloc cache creation geometry (slab_common.c).
// ---------------------------------------------------------------------------

/// `dma_get_cache_alignment()` (include/linux/dma-mapping.h:729-735 —
/// x86 defines no `ARCH_HAS_DMA_MINALIGN` → the fallback `return 1`).
pub const DMA_GET_CACHE_ALIGNMENT: u32 = 1;

/// `__kmalloc_minalign()` (slab_common.c:959-968 —
/// `max(dma_get_cache_alignment(), arch_slab_minalign())` = max(1, 8)
/// = 8). The `IS_ENABLED(CONFIG_DMA_BOUNCE_UNALIGNED_KMALLOC) &&
/// is_swiotlb_allocated()` branch: CONFIG_DMA_BOUNCE_UNALIGNED_KMALLOC
/// unset → compiled out (and swiotlb is not allocated at init).
pub const fn kmalloc_minalign() -> u32 {
    // The manual max (Ord::max is not const-stable).
    let a = DMA_GET_CACHE_ALIGNMENT;
    let b = arch_slab_minalign();
    if a > b {
        a
    } else {
        b
    }
}

/// The per-type flags (`new_kmalloc_cache` — slab_common.c:973-999,
/// the reference config): NORMAL → 0; RECLAIM → `SLAB_RECLAIM_ACCOUNT`
/// (the `(KMALLOC_RECLAIM != KMALLOC_NORMAL) && (type ==
/// KMALLOC_RECLAIM)` branch — the enumerators are distinct); DMA →
/// `SLAB_CACHE_DMA` (the `IS_ENABLED(CONFIG_ZONE_DMA) && (type ==
/// KMALLOC_DMA)` branch — ZONE_DMA=y). The MEMCG (CGROUP/ACCOUNT),
/// SLAB_OBJ_EXT (NO_OBJ_EXT), and PARTITION_CACHES (NO_MERGE) branches
/// are compiled out (configs unset); the `!mem_cgroup_kmem_disabled()`
/// block (slab_common.c:1011-1016) is skipped — `mem_cgroup_kmem_
/// disabled()` returns true with MEMCG unset (memcontrol.h:1827-1830).
/// `create_kmalloc_cache` ORs `SLAB_KMALLOC` (slab_common.c:751).
pub const fn kmalloc_cache_type_flags(ty: KmallocCacheType) -> SlabFlags {
    match ty {
        KmallocCacheType::Normal => 0,
        KmallocCacheType::Reclaim => SLAB_RECLAIM_ACCOUNT,
        KmallocCacheType::Dma => SLAB_CACHE_DMA,
    }
}

/// The per-type creation index sequence (`create_kmalloc_caches` —
/// slab_common.c:1043-1049): idx 1 (`KMALLOC_MIN_SIZE` 8 <= 32 — the
/// non-power-of-two kmalloc-96), idx 2 (8 <= 64 — kmalloc-192), then
/// `KMALLOC_SHIFT_LOW`(3) ..= `KMALLOC_SHIFT_HIGH`(13) (the
/// power-of-two buckets kmalloc-8 .. kmalloc-8k — 11 indices). 13 per
/// type; the types are the OUTER loop (type-major: all 13 of type 0,
/// then type 1, then type 2 — 39 caches). The `if
/// (!kmalloc_caches[type][aligned_idx])` guard (slab_common.c:1023)
/// always passes (each (type, idx) visited exactly once; no slot is
/// pre-created on the reference boot).
pub const KMALLOC_CREATE_INDEXES: [usize; 13] = [
    1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13,
];

/// `new_kmalloc_cache(idx, type)` + `create_kmalloc_cache` geometry
/// (slab_common.c:971-1030 + :743-755) — create one kmalloc cache's
/// geometry into the caller-provided descriptor `s`.
///
/// The baseline flow (cited):
///
/// 1. the per-type flags (`kmalloc_cache_type_flags`) — the type
///    branches (slab_common.c:975-999).
/// 2. `minalign = __kmalloc_minalign()` = 8; `if (minalign >
///    ARCH_KMALLOC_MINALIGN) { aligned_size = ALIGN(aligned_size,
///    minalign); aligned_idx = __kmalloc_index(aligned_size, false); }`
///    (:1018-1021) — DEAD for x86-64: `kmalloc_minalign()` = 8 ==
///    `ARCH_KMALLOC_MINALIGN` (the table comment: "This is only the
///    case for MIPS it seems. The standard arches will not generate
///    any code here."). So `aligned_size = kmalloc_info[idx].size`,
///    `aligned_idx = idx` (no re-alignment, no aliasing — the
///    `idx != aligned_idx` slot copy at :1027-1028 never fires).
/// 3. `create_kmalloc_cache(kmalloc_info[aligned_idx].name[type],
///    aligned_size, flags)` (:1024-1025) → `create_boot_cache(s, name,
///    size, flags | SLAB_KMALLOC, 0, size)` (:751) — the boot-cache
///    geometry (the align floor + `calculate_alignment` +
///    `calculate_sizes`).
///
/// DEFERRED / OUT OF SLICE: the `kmem_cache_zalloc(kmem_cache,
/// GFP_NOWAIT)` descriptor allocation + its OOM panic (:746-748) and
/// `list_add(&s->list, &slab_caches)` + `s->refcount = 1` (:752-753)
/// are the M-B.13c allocation layer / out of slice (the mirror takes
/// the descriptor as a parameter — the init chain supplies the
/// storage). The trailing `slab_state = UP` (slab_common.c:1052) +
/// the SLAB_BUCKETS cache (config unset) + the KMALLOC_PARTITION_
/// RANDOM seed (config unset) are the init chain's.
pub fn create_kmalloc_cache_geometry(
    s: &mut KmemCache,
    ty: KmallocCacheType,
    idx: usize,
    order_cfg: &OrderConfig,
) {
    // [The re-alignment branch (slab_common.c:1018-1021): DEAD for
    //  x86-64 — kmalloc_minalign() = 8 == ARCH_KMALLOC_MINALIGN (the
    //  MIPS-only path). aligned_size = KMALLOC_INFO_SIZE[idx],
    //  aligned_idx = idx.]
    let aligned_size = KMALLOC_INFO_SIZE[idx];
    let flags = kmalloc_cache_type_flags(ty) | SLAB_KMALLOC;
    create_boot_cache(
        s,
        KMALLOC_NAMES[ty as usize][idx],
        aligned_size,
        flags,
        order_cfg,
    );
}