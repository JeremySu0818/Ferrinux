//! M-B.13b — the SLUB cache descriptor + the slab_flags + the
//! alignment helpers (design §3.12).
//!
//! The `kmem_cache` structure (the cache descriptor — the scoped
//! fields the cache geometry + the init chain + the alloc/free paths
//! touch) + the `slab_flags_t` constants (the REFERENCE-CONFIG bit
//! layout — the flag enum positions are CONFIG-DEPENDENT, resolved
//! against the pinned defconfig) + the ALIGN/ALIGN_DOWN/IS_ALIGNED
//! helpers (the object-size/alignment arithmetic `calculate_sizes`
//! uses).
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`).

use crate::geometry::KmemCacheOrderObjects;

// ---------------------------------------------------------------------------
// The slab_flags_t constants (the REFERENCE-CONFIG bit layout).
// ---------------------------------------------------------------------------

/// `slab_flags_t` — the cache flag word (`include/linux/slab.h:72` —
/// `__SLAB_FLAG_BIT(nr) = (1U << nr)`; the flags are a bitset over the
/// `enum _slab_flag_bits` positions).
pub type SlabFlags = u32;

// The `enum _slab_flag_bits` (include/linux/slab.h:26-70) positions are
// CONFIG-DEPENDENT (the #ifdef members). The REFERENCE defconfig
// (defconfig-20261217T021654Z) pins: MEMCG unset, DEBUG_OBJECTS unset,
// KASAN unset, KFENCE unset, FAILSLAB unset, SLAB_OBJ_EXT unset,
// SLUB_TINY unset (→ SLAB_RECLAIM_ACCOUNT PRESENT). The absent members
// (_SLAB_DEBUG_OBJECTS, _SLAB_FAILSLAB, _SLAB_ACCOUNT,
// _SLAB_MAY_ACCOUNT, _SLAB_KASAN, _SLAB_SKIP_KFENCE, _SLAB_NO_OBJ_EXT,
// _SLAB_OBJ_EXT_IN_OBJ) do NOT occupy positions → the enum compacts to
// the positions below. The flag VALUES (1 << position) are the
// reference-config truth (the mission pins the reference config; a
// config change re-derives them).

/// `_SLAB_CONSISTENCY_CHECKS` (position 0) — SLAB_CONSISTENCY_CHECKS.
pub const SLAB_CONSISTENCY_CHECKS: SlabFlags = 1 << 0;
/// `_SLAB_RED_ZONE` (position 1) — SLAB_RED_ZONE (debug; off).
pub const SLAB_RED_ZONE: SlabFlags = 1 << 1;
/// `_SLAB_POISON` (position 2) — SLAB_POISON (debug; off).
pub const SLAB_POISON: SlabFlags = 1 << 2;
/// `_SLAB_KMALLOC` (position 3) — SLAB_KMALLOC (the kmalloc caches).
pub const SLAB_KMALLOC: SlabFlags = 1 << 3;
/// `_SLAB_HWCACHE_ALIGN` (position 4) — SLAB_HWCACHE_ALIGN.
pub const SLAB_HWCACHE_ALIGN: SlabFlags = 1 << 4;
/// `_SLAB_CACHE_DMA` (position 5) — SLAB_CACHE_DMA.
pub const SLAB_CACHE_DMA: SlabFlags = 1 << 5;
/// `_SLAB_CACHE_DMA32` (position 6) — SLAB_CACHE_DMA32.
pub const SLAB_CACHE_DMA32: SlabFlags = 1 << 6;
/// `_SLAB_STORE_USER` (position 7) — SLAB_STORE_USER (debug; off).
pub const SLAB_STORE_USER: SlabFlags = 1 << 7;
/// `_SLAB_PANIC` (position 8) — SLAB_PANIC.
pub const SLAB_PANIC: SlabFlags = 1 << 8;
/// `_SLAB_TYPESAFE_BY_RCU` (position 9) — SLAB_TYPESAFE_BY_RCU.
pub const SLAB_TYPESAFE_BY_RCU: SlabFlags = 1 << 9;
/// `_SLAB_TRACE` (position 10) — SLAB_TRACE.
pub const SLAB_TRACE: SlabFlags = 1 << 10;
/// `_SLAB_NOLEAKTRACE` (position 11 — DEBUG_OBJECTS absent).
pub const SLAB_NOLEAKTRACE: SlabFlags = 1 << 11;
/// `_SLAB_NO_MERGE` (position 12).
pub const SLAB_NO_MERGE: SlabFlags = 1 << 12;
/// `_SLAB_NO_USER_FLAGS` (position 13 — FAILSLAB/MEMCG/KASAN absent).
pub const SLAB_NO_USER_FLAGS: SlabFlags = 1 << 13;
/// `_SLAB_RECLAIM_ACCOUNT` (position 14 — KFENCE absent; SLUB_TINY
/// unset → PRESENT, slab.h:57-59).
pub const SLAB_RECLAIM_ACCOUNT: SlabFlags = 1 << 14;
/// `_SLAB_OBJECT_POISON` (position 15).
pub const SLAB_OBJECT_POISON: SlabFlags = 1 << 15;
/// `_SLAB_CMPXCHG_DOUBLE` (position 16).
pub const SLAB_CMPXCHG_DOUBLE: SlabFlags = 1 << 16;
/// `_SLAB_NO_SHEAVES` (position 17 — SLAB_OBJ_EXT absent).
pub const SLAB_NO_SHEAVES: SlabFlags = 1 << 17;
/// `_SLAB_FLAGS_LAST_BIT` (position 18) — the flag-count bound.
pub const SLAB_FLAGS_LAST_BIT: u32 = 18;

/// The debug flags (SLAB_DEBUG_FLAGS — the flag subset that requires
/// CONFIG_SLUB_DEBUG; calculate_sheaf_capacity's first gate). The
/// reference config has SLUB_DEBUG=y but SLUB_DEBUG_ON unset (the
/// debug paths compiled, OFF by default — a cache carries these flags
/// only if explicitly requested). The mask covers the debug flags
/// (slab.h — SLAB_CONSISTENCY_CHECKS | SLAB_RED_ZONE | SLAB_POISON |
/// SLAB_STORE_USER | SLAB_DEBUG_OBJECTS(absent) | ...). For the
/// geometry, the relevant debug flags are RED_ZONE/POISON/STORE_USER.
pub const SLAB_DEBUG_FLAGS_MASK: SlabFlags =
    SLAB_CONSISTENCY_CHECKS | SLAB_RED_ZONE | SLAB_POISON | SLAB_STORE_USER;

// ---------------------------------------------------------------------------
// The alignment helpers (include/linux/align.h / kernel.h).
// ---------------------------------------------------------------------------

/// `__ALIGN_KERNEL(x, a)` / `ALIGN(x, a)` — round `x` UP to a multiple
/// of `a` (`include/linux/kernel.h` — `(type)(((x) + (a-1)) & ~(type)((a)-1))`;
/// `a` a power of 2). The `align.h` `ALIGN` is the same for the
/// constant-power-of-2 alignments SLUB uses.
pub const fn align_up(x: u32, a: u32) -> u32 {
    (x + (a - 1)) & !(a - 1)
}

/// `ALIGN_DOWN(x, a)` — round `x` DOWN to a multiple of `a`
/// (`include/linux/kernel.h` — `(type)((x) & -(type)(a))`).
pub const fn align_down(x: u32, a: u32) -> u32 {
    x & !(a - 1)
}

/// `IS_ALIGNED(x, a)` — `x` is a multiple of `a`
/// (`include/linux/kernel.h` — `((x) & ((a)-1)) == 0`).
pub const fn is_aligned(x: u32, a: u32) -> bool {
    (x & (a - 1)) == 0
}

// ---------------------------------------------------------------------------
// The kmem_cache_args (the cache-creation arguments).
// ---------------------------------------------------------------------------

/// `struct kmem_cache_args` (`mm/slab.h` — the cache-creation args
/// `calculate_sizes` reads). The scoped fields (the geometry inputs):
/// - `use_freeptr_offset` / `freeptr_offset`: the explicit freelist-
///   pointer offset (the RCU/ctor caches; the common case is false →
///   the offset = ALIGN_DOWN(object_size/2, 8)).
/// - `sheaf_capacity`: the explicit sheaf-capacity request (the
///   `calculate_sheaf_capacity` max floor).
#[derive(Clone, Copy, Debug)]
pub struct KmemCacheArgs {
    /// `use_freeptr_offset`.
    pub use_freeptr_offset: bool,
    /// `freeptr_offset`.
    pub freeptr_offset: u32,
    /// `sheaf_capacity` (the explicit request floor).
    pub sheaf_capacity: u32,
}

impl KmemCacheArgs {
    /// The default args (the common case: no explicit freeptr offset,
    /// no explicit sheaf capacity).
    pub const fn new() -> Self {
        Self {
            use_freeptr_offset: false,
            freeptr_offset: 0,
            sheaf_capacity: 0,
        }
    }
}

impl Default for KmemCacheArgs {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// The kmem_cache structure (the scoped fields).
// ---------------------------------------------------------------------------

/// `struct kmem_cache` (`mm/slab.h:240`) — the cache descriptor.
///
/// SCOPED FIELDS (the M-B.13b geometry + init + alloc/free subset —
/// the fields `calculate_sizes` computes / the init chain sets / the
/// alloc-free paths read). The DEFERRED fields (tracked, added by the
/// subunit that needs them — design §3.12 point 7's pfn-level model):
/// `cpu_sheaves`/`sheaf_capacity` machinery (M-B.13c — the sheaf
/// per-CPU layer), `per_node`/`kmem_cache_node` (M-B.13c), `cpu_stats`
/// (SLUB_STATS unset — never), `reciprocal_size` (the internal
/// fast-division optimization — observable-inert; the model uses
/// plain division), `ctor`/`refcount`/`list`/`kobj` (sysfs — out of
/// the boot slice), `random`/`random_seq` (freelist randomization
/// unset), `red_left_pad` (SLAB_RED_ZONE off), `useroffset`/`usersize`
/// (usercopy — out of scope), `remote_node_defrag_ratio` (NUMA
/// single-node).
#[derive(Debug)]
pub struct KmemCache {
    /// `flags` (slab_flags_t — the cache flag word).
    pub flags: SlabFlags,
    /// `object_size` — the requested object size (WITHOUT metadata).
    pub object_size: u32,
    /// `size` — the object size INCLUDING metadata (the stride; the
    /// aligned per-object footprint).
    pub size: u32,
    /// `inuse` — the bytes in actual use by the object (+ redzone,
    /// debug off → == the word-aligned size).
    pub inuse: u32,
    /// `offset` — the freelist-pointer offset within the object.
    pub offset: u32,
    /// `align` — the object alignment.
    pub align: u32,
    /// `oo` — the slab order-objects (the chosen order + the object
    /// count).
    pub oo: KmemCacheOrderObjects,
    /// `min` — the minimum order-objects (the order-fallback floor).
    pub min: KmemCacheOrderObjects,
    /// `allocflags` — the gfp flags for the slab allocation.
    pub allocflags: u32,
    /// `sheaf_capacity` — the per-CPU sheaf capacity.
    pub sheaf_capacity: u32,
    /// `name` — the cache name (display; the sysfs name).
    pub name: &'static str,
}