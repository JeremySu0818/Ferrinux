// SPDX-License-Identifier: GPL-2.0-only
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

use crate::geometry::{
    calculate_order, fls, get_order, KmemCacheOrderObjects, OrderConfig,
    PAGE_SIZE,
};
use crate::kmalloc::kmalloc_size_roundup;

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

/// `struct kmem_cache_args` (`include/linux/slab.h:297-387` — the
/// cache-creation args `calculate_sizes` reads). The scoped fields (the
/// geometry inputs); `useroffset`/`usersize` (the usercopy region) are
/// OUT OF SCOPE (hardened-usercopy — deferred).
pub struct KmemCacheArgs {
    /// `align` (`include/linux/slab.h:297-302`) — the required object
    /// alignment (0 = no specific alignment requested). The cache
    /// creation computes the effective alignment (`create_boot_cache`
    /// → `calculate_alignment`, slab_common.c:726) so `calculate_sizes`
    /// always receives a power-of-two alignment >= 1.
    pub align: u32,
    /// `use_freeptr_offset` (`include/linux/slab.h:340-343`) — whether
    /// `freeptr_offset` is used (the RCU/ctor caches).
    pub use_freeptr_offset: bool,
    /// `freeptr_offset` (`include/linux/slab.h:320-339`) — the custom
    /// free-pointer offset (the common case: the freelist pointer goes
    /// near the object middle, ALIGN_DOWN(object_size/2, 8)).
    pub freeptr_offset: u32,
    /// `ctor` (`include/linux/slab.h:344-355` — `void (*ctor)(void
    /// *)`): the object constructor; `None` = no constructor. Affects
    /// the freelist-pointer placement (the RCU/ctor branches of
    /// `calculate_sizes`). Modeled as a safe initializer over the
    /// object's backing bytes (the crate forbids unsafe); the
    /// observable effect — the initialized object contents — is
    /// what `setup_object` produces.
    pub ctor: Option<fn(&mut [u8])>,
    /// `sheaf_capacity` (`include/linux/slab.h:356-386`) — the explicit
    /// sheaf-capacity request (the `calculate_sheaf_capacity` max
    /// floor; 0 = no explicit request).
    pub sheaf_capacity: u32,
}

impl KmemCacheArgs {
    /// The default args — the C zero-initialization (`struct
    /// kmem_cache_args kmem_args = {}`, slab_common.c:717): align 0, no
    /// freeptr offset, no ctor, no sheaf capacity. The cache creation
    /// sets `align` (via `calculate_alignment`) before `calculate_sizes`.
    pub const fn new() -> Self {
        Self {
            align: 0,
            use_freeptr_offset: false,
            freeptr_offset: 0,
            ctor: None,
            sheaf_capacity: 0,
        }
    }
}

impl Default for KmemCacheArgs {
    fn default() -> Self {
        Self::new()
    }
}

// The `ctor` fn-pointer field has no `Debug` impl, so `Debug` is manual
// (the ctor PRESENCE is what the geometry observes).
impl core::fmt::Debug for KmemCacheArgs {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("KmemCacheArgs")
            .field("align", &self.align)
            .field("use_freeptr_offset", &self.use_freeptr_offset)
            .field("freeptr_offset", &self.freeptr_offset)
            .field("ctor", &self.ctor.is_some())
            .field("sheaf_capacity", &self.sheaf_capacity)
            .finish()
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
/// The Copy derive (M-B.13c.2): every field is Copy; the alloc path
/// snapshots the geometry (`*registry.get(id)`) before the charging
/// recursion takes `&mut SlubState` (the field-borrow escape — the
/// recorded c.2 decision).
#[derive(Debug, Clone, Copy)]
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
    /// `min_partial` (slub.c:8861-8862 — the per-cache partial-list
    /// floor: `max(MIN_PARTIAL, min(MAX_PARTIAL, ilog2(s->size) / 2))`;
    /// the `do_kmem_cache_create` computation — the c.4 init chain
    /// wires the call; the alloc/free paths read it).
    pub min_partial: u32,
    /// `ctor` — the object initializer, run by `setup_object`
    /// over every object of a fresh slab (see
    /// [`crate::slab::alloc_from_new_slab`]). `None` for the
    /// boot/kmalloc caches.
    pub ctor: Option<fn(&mut [u8])>,
    /// `name` — the cache name (display; the sysfs name).
    pub name: &'static str,
    /// `refcount` (`atomic_t` — the merge/lifetime counter — M-B.13f.2).
    /// `create_boot_cache` sets -1 ("Exempt from merging for now",
    /// slab_common.c:739); `create_kmalloc_cache` (:753) / `create_cache`
    /// (:256) set 1; the `__kmem_cache_alias` merge increments (:278).
    /// [`slab_unmergeable`](crate::create::slab_unmergeable) treats
    /// `refcount < 0` as unmergeable (slab_common.c:171). The bootstrap
    /// copy propagates the static descriptor's -1 to kmem_cache/
    /// kmem_cache_node.
    pub refcount: i32,
}

impl KmemCache {
    /// The ZEROED cache descriptor — the `kmem_cache_zalloc` starting
    /// point (the baseline's boot structs are static `__initdata` =
    /// zero; `create_kmalloc_cache` zallocs). The creation paths
    /// (`create_boot_cache` / `create_kmalloc_cache_geometry`) fill
    /// the fields; the cache registry (slab.rs) uses this for its
    /// static storage.
    pub const fn new_zero() -> Self {
        Self {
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
            ctor: None,
            name: "",
            refcount: 0,
        }
    }
}

impl Default for KmemCache {
    fn default() -> Self {
        Self::new_zero()
    }
}

// ---------------------------------------------------------------------------
// The GFP flags for the slab allocation (s->allocflags).
// ---------------------------------------------------------------------------

// The `gfp_t` allocation flags for the slab-page allocation
// (`calculate_sizes` → `s->allocflags` → `allocate_slab` → buddy).
// The FULL bit set + the masks live in [`crate::gfp`] (the single
// source — the reference-config `enum` in
// `include/linux/gfp_types.h:26-59`, contiguous: CONFIG_KASAN_HW_TAGS /
// CONFIG_LOCKDEP unset); the four allocflags-base constants are
// re-exported here (the pre-gfp-module public path — the callers/tests
// keep importing them from `crate::cache`).
pub use crate::gfp::{GFP_COMP, GFP_DMA, GFP_DMA32, GFP_RECLAIMABLE};

// ---------------------------------------------------------------------------
// The slab_sheaf geometry (calculate_sheaf_capacity).
// ---------------------------------------------------------------------------

/// `offsetof(struct slab_sheaf, objects)` — the byte offset of the
/// sheaf's flexible object array (`mm/slub.c` — `struct slab_sheaf`:
/// the union 16 + `cache` 8 + `size` 4 + `node` 4 = 32). The
/// `struct_size_t(slab_sheaf, objects, n)` = 32 + n * sizeof(void *)
/// = 32 + n * 8; `struct_size_t(..., 0)` = 32.
pub const SLAB_SHEAF_OBJECTS_OFFSET: u32 = 32;

/// `sizeof(void *)` — 8 (x86-64). The sheaf object-array element size +
/// the freelist-pointer word size + the object word-align.
pub const SIZEOF_VOID_P: u32 = 8;

// ---------------------------------------------------------------------------
// calculate_sheaf_capacity.
// ---------------------------------------------------------------------------

/// `calculate_sheaf_capacity(s, args)` (`mm/slub.c`) — the per-CPU
/// sheaf capacity for a cache.
///
/// The baseline flow (cited):
///
/// 1. `if (IS_ENABLED(CONFIG_SLUB_TINY) || s->flags & SLAB_DEBUG_FLAGS)
///    return 0` — SLUB_TINY unset; the debug-flags gate (the
///    [`SLAB_DEBUG_FLAGS_MASK`]).
/// 2. `if (s->flags & (SLAB_NO_SHEAVES | SLAB_NOLEAKTRACE)) return 0` —
///    the bootstrap caches (SLAB_NO_SHEAVES) + the kmemleak caches.
/// 3. the base capacity by `s->size`: `>= PAGE_SIZE` → 4; `>= 1024` →
///    12; `>= 256` → 26; else → 60.
/// 4. the kmalloc-bucket adjustment: `size = struct_size_t(slab_sheaf,
///    objects, capacity)` = 32 + capacity * 8; `size =
///    kmalloc_size_roundup(size)`; `capacity = (size - 32) / 8`.
/// 5. `return max(capacity, args->sheaf_capacity)`.
///
/// The kmalloc caches skip this call (`calculate_sizes` gates on
/// `is_kmalloc_cache` — they bootstrap sheaves later via
/// `bootstrap_kmalloc_sheaves`), so the bucket adjustment applies to
/// the non-kmalloc caches.
pub fn calculate_sheaf_capacity(s: &KmemCache, args: &KmemCacheArgs) -> u32 {
    // 1. SLUB_TINY (unset for the reference config) || the debug flags.
    if s.flags & SLAB_DEBUG_FLAGS_MASK != 0 {
        return 0;
    }
    // 2. the bootstrap (SLAB_NO_SHEAVES) / kmemleak (NOLEAKTRACE) caches.
    if s.flags & (SLAB_NO_SHEAVES | SLAB_NOLEAKTRACE) != 0 {
        return 0;
    }
    // 3. the base capacity by the object size.
    let mut capacity = if s.size >= PAGE_SIZE {
        4
    } else if s.size >= 1024 {
        12
    } else if s.size >= 256 {
        26
    } else {
        60
    };
    // 4. the kmalloc-bucket adjustment — make the sheaf exactly a
    //    kmalloc bucket. struct_size_t(slab_sheaf, objects, capacity) =
    //    32 + capacity * 8; roundup to the bucket; capacity = (size-32)/8.
    let size = SLAB_SHEAF_OBJECTS_OFFSET + capacity * SIZEOF_VOID_P;
    let size = kmalloc_size_roundup(size);
    capacity = (size - SLAB_SHEAF_OBJECTS_OFFSET) / SIZEOF_VOID_P;
    // 5. the explicit-request floor.
    capacity.max(args.sheaf_capacity)
}

// ---------------------------------------------------------------------------
// calculate_min_partial (the per-cache partial-list floor).
// ---------------------------------------------------------------------------

/// `MIN_PARTIAL` (slub.c:278 — SLUB_TINY unset → 5).
pub const MIN_PARTIAL: u32 = 5;
/// `MAX_PARTIAL` (slub.c:285 — SLUB_TINY unset → 10).
pub const MAX_PARTIAL: u32 = 10;

/// The per-cache `min_partial` computation (slub.c:8858-8862 —
/// `do_kmem_cache_create`: "The larger the object size is, the more
/// slabs we want on the partial list to avoid pounding the page
/// allocator excessively"):
///
/// ```text
/// s->min_partial = min_t(unsigned long, MAX_PARTIAL, ilog2(s->size) / 2);
/// s->min_partial = max_t(unsigned long, MIN_PARTIAL, s->min_partial);
/// ```
///
/// `ilog2(x)` = the floor log2 = `fls(x) - 1` for x >= 1 (the geometry
/// `fls`; every slice cache size >= 8). The creation-path call site is
/// the c.4 init-chain wiring; the alloc/free paths read the field.
pub const fn calculate_min_partial(size: u32) -> u32 {
    // ilog2(size) / 2 (the C integer division — floor).
    let half = (fls(size) - 1) / 2;
    // min(MAX_PARTIAL, ...)
    let capped = if half < MAX_PARTIAL { half } else { MAX_PARTIAL };
    // max(MIN_PARTIAL, ...)
    if capped < MIN_PARTIAL {
        MIN_PARTIAL
    } else {
        capped
    }
}

// ---------------------------------------------------------------------------
// calculate_sizes.
// ---------------------------------------------------------------------------

/// `calculate_sizes(args, s)` (`mm/slub.c:8020-8173`) — the cache
/// geometry computation (the debug-OFF reference-config path). Computes
/// the object size/alignment, the freelist-pointer offset, the slab
/// order, the allocation gfp flags, the sheaf capacity, and the
/// order-objects; returns 1 on success, 0 if the order cannot be placed
/// (`calculate_order` < 0).
///
/// The baseline flow (cited; the SLUB_DEBUG/KASAN/RED_ZONE/POISON/
/// STORE_USER/SLAB_OBJ_EXT paths are compiled but DEAD for the reference
/// config — those flags are never set):
///
/// 1. `size = ALIGN(s->object_size, sizeof(void *))` (:8032 — the word
///    boundary; the freelist pointer lives on a word boundary).
/// 2. `s->inuse = size` (:8060 — the bytes in actual use).
/// 3. the freelist-pointer offset (:8062-8095): the RCU/poison/ctor/
///    redzone branch → `s->offset = size; size += 8`; the explicit
///    `use_freeptr_offset` branch → `s->offset = args->freeptr_offset`;
///    else → `s->offset = ALIGN_DOWN(object_size / 2, 8)` (near the
///    object middle).
/// 4. `aligned_size = ALIGN(size, s->align); size = aligned_size;
///    s->size = size` (:8134-8142). (`reciprocal_size` :8143 is the
///    internal fast-division optimization — observable-inert, deferred.)
/// 5. `order = calculate_order(size); if (order < 0) return 0`
///    (:8144-8147).
/// 6. `s->allocflags = __GFP_COMP` (+ GFP_DMA / GFP_DMA32 /
///    __GFP_RECLAIMABLE per the cache flags) (:8149-8158).
/// 7. `if (!is_kmalloc_cache(s)) s->sheaf_capacity =
///    calculate_sheaf_capacity(s, args)` (:8164-8165).
/// 8. `s->oo = oo_make(order, size); s->min = oo_make(get_order(size),
///    size); return !!oo_objects(s->oo)` (:8170-8173).
///
/// INPUTS / PRECONDITIONS: `s->object_size`, `s->flags`, and `s->align`
/// must be set (the cache creation `do_kmem_cache_create` sets
/// `s->align = args->align`, `s->object_size = size`, `s->flags =
/// kmem_cache_flags(...)` before the call, slab.c:8822-8835); `s->align`
/// is a power of two >= 1. The baseline reads `s->ctor` for the
/// freelist-offset branches; since `s->ctor = args->ctor` is set just
/// before (:8829), the mirror reads `args.ctor` (equivalent). The
/// baseline `calculate_order` reads the global slub tunables
/// (slub_min_order/max_order/min_objects) + num_present_cpus()/
/// nr_cpu_ids; the mirror takes them as [`OrderConfig`].
pub fn calculate_sizes(
    args: &KmemCacheArgs,
    s: &mut KmemCache,
    order_cfg: &OrderConfig,
) -> i32 {
    let flags = s.flags;
    let mut size = s.object_size;

    // 1. the word boundary (slub.c:8032).
    size = align_up(size, SIZEOF_VOID_P);

    // [SLUB_DEBUG :8034-8054 — the SLAB_POISON __OBJECT_POISON set/clear
    //  (the bit is already clear → no-op) + the SLAB_RED_ZONE size bump:
    //  DEAD, those flags are never set for the reference config.]

    // 2. the bytes in actual use (slub.c:8060).
    s.inuse = size;

    // 3. the freelist-pointer offset (slub.c:8062-8095). The
    //    slub_debug_orig_size sub-condition (slab.h:952-956):
    //    kmem_cache_debug_flags(s, SLAB_STORE_USER) && (flags &
    //    SLAB_KMALLOC); kmem_cache_debug_flags (slab.h:548-555) returns
    //    s->flags & flag only if __slub_debug_enabled() — the slub_debug
    //    static key, FALSE for the reference config (SLUB_DEBUG_ON unset,
    //    no slub_debug=). So slub_debug_orig_size is false here; the
    //    redzone branch additionally requires SLAB_RED_ZONE (never set).
    let has_ctor = args.ctor.is_some();
    let slub_debug_orig_size = false;
    let redzone_freeptr = (flags & SLAB_RED_ZONE) != 0
        && (s.object_size < SIZEOF_VOID_P || slub_debug_orig_size);
    if ((flags & SLAB_TYPESAFE_BY_RCU) != 0 && !args.use_freeptr_offset)
        || (flags & SLAB_POISON) != 0
        || (has_ctor && !args.use_freeptr_offset)
        || redzone_freeptr
    {
        // Relocate the free pointer after the object (the object grows).
        s.offset = size;
        size += SIZEOF_VOID_P;
    } else if ((flags & SLAB_TYPESAFE_BY_RCU) != 0 || has_ctor)
        && args.use_freeptr_offset
    {
        // The explicit freeptr offset (the RCU/ctor caches).
        s.offset = args.freeptr_offset;
    } else {
        // Near the middle of the object (the common case).
        s.offset = align_down(s.object_size / 2, SIZEOF_VOID_P);
    }

    // [SLUB_DEBUG :8097-8127 — the SLAB_STORE_USER tracking + the
    //  SLAB_RED_ZONE left/right padding; kasan_cache_create :8111 is a
    //  no-op (KASAN off). DEAD for the reference config.]

    // 4. the object alignment (slub.c:8134-8142).
    let aligned_size = align_up(size, s.align);
    size = aligned_size;
    s.size = size;
    // [s->reciprocal_size = reciprocal_value(size) (:8143) — the internal
    //  fast-division optimization, observable-inert; the model uses plain
    //  division. DEFERRED.]

    // 5. the slab order (slub.c:8144-8147).
    let order = calculate_order(size, order_cfg);
    if order < 0 {
        return 0;
    }

    // 6. the slab-allocation gfp flags (slub.c:8149-8158).
    s.allocflags = GFP_COMP;
    if (flags & SLAB_CACHE_DMA) != 0 {
        s.allocflags |= GFP_DMA;
    }
    if (flags & SLAB_CACHE_DMA32) != 0 {
        s.allocflags |= GFP_DMA32;
    }
    if (flags & SLAB_RECLAIM_ACCOUNT) != 0 {
        s.allocflags |= GFP_RECLAIMABLE;
    }

    // 7. the sheaf capacity (slub.c:8160-8165) — the kmalloc caches
    //    bootstrap sheaves later (avoid recursion), so they skip this.
    if (flags & SLAB_KMALLOC) == 0 {
        s.sheaf_capacity = calculate_sheaf_capacity(s, args);
    }

    // 8. the order-objects (slub.c:8167-8173).
    s.oo = KmemCacheOrderObjects::oo_make(order as u32, size);
    s.min = KmemCacheOrderObjects::oo_make(get_order(size as u64) as u32, size);
    // The ctor (slub.c:8829 — `s->ctor = args->ctor`).
    s.ctor = args.ctor;

    // The success: the object count != 0.
    (s.oo.oo_objects() != 0) as i32
}