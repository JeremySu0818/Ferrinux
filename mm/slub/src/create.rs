// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13f.2 — the `kmem_cache_create` path (the consumer-facing cache
//! creation API + the slab merging).
//!
//! Design §3.16 (M-B.13f.2). The baseline flow (line-verified):
//!
//! - `__kmem_cache_create_args` (`mm/slab_common.c:318-408`) — the
//!   consumer entry. The `SLAB_DEBUG_FLAGS` static-key/stack_depot
//!   init (:335-338 — out of slice, no dump effect); `args->sheaf_
//!   capacity → flags |= SLAB_NO_MERGE` (:347-348); `kmem_cache_sanity_
//!   check` (:352 — CONFIG_DEBUG_VM unset → the `#else` :118-121 no-op);
//!   `flags & ~SLAB_FLAGS_PERMITTED → -EINVAL` (:357-360); the memcg
//!   `SLAB_MAY_ACCOUNT` block (:366-367 — MEMCG unset → skipped); the
//!   usercopy block (:369-374 — HARDENED_USERCOPY unset → usersize=0,
//!   no field); `__kmem_cache_alias` (:376 — the merge attempt);
//!   `kstrdup_const(name)` (:380 — the mirror's `&'static str`, no
//!   allocation); `args->align = calculate_alignment(...)` (:386);
//!   `create_cache` (:387). The err path: `SLAB_PANIC → panic`, else
//!   `pr_warn + NULL` (:396-406).
//! - `__kmem_cache_alias` (:266-289) — `find_mergeable` (:194-230) → on
//!   a hit: `refcount++` + `object_size = max(.., size)` + `inuse =
//!   max(.., ALIGN(size, 8))` (:278-285; the `sysfs_slab_alias` — out of
//!   slice, no dump effect).
//! - `find_mergeable` (:194-230) — `slab_args_unmergeable` (:177-192)
//!   gate; `size = ALIGN(size, 8)`; `align = calculate_alignment(flags,
//!   args->align, size)`; `size = ALIGN(size, align)`; the REVERSE
//!   `slab_caches` walk (:208 — `list_for_each_entry_reverse` visits
//!   oldest → newest: the registry ids `2..len` ascending — the dead
//!   statics 0,1 are not in `slab_caches`) with the `slab_unmergeable`
//!   (:155-175) / `size > s->size` / `SLAB_MERGE_SAME` / alignment /
//!   `s->size - size >= 8` filters.
//! - `create_cache` (:232-264) — the freeptr-offset sanity (:240-246);
//!   `kmem_cache_zalloc(kmem_cache)` (:249 — the descriptor); `do_kmem_
//!   cache_create` (:252 — the geometry + tail); `refcount = 1` (:256);
//!   `list_add` (:257 — the registry membership).
//!
//! The config pins (the reference defconfig `defconfig-20261217T021654Z`):
//! `SLAB_MERGE_DEFAULT=y` → `slab_nomerge = false` (merging ENABLED);
//! `HARDENED_USERCOPY` unset (no usersize/useroffset); `DEBUG_VM` unset
//! (the sanity check is a no-op); `MEMCG` unset (no `SLAB_MAY_ACCOUNT`).
//!
//! OBSERVABLE surface (the oracle differential — design §3.16): the
//! create geometry (the object size → the order/objects via
//! [`calculate_sizes`]) + the merge decisions (the refcount/object_size/
//! inuse adjustments) + the descriptor allocation (the `kmem_cache`
//! slab inuse). The merge walk's iteration order (oldest → newest) is
//! pinned by the `list_for_each_entry_reverse` semantics (include/linux/
//! list.h:845-848 + `list_add` prepends to the head).

use buddy::BuddyAllocModel;

use crate::boot::calculate_alignment;
use crate::cache::{
    align_up, calculate_sizes, is_aligned, KmemCache, KmemCacheArgs, SlabFlags,
    SIZEOF_VOID_P, SLAB_CACHE_DMA, SLAB_CACHE_DMA32, SLAB_CONSISTENCY_CHECKS,
    SLAB_HWCACHE_ALIGN, SLAB_KMALLOC, SLAB_NOLEAKTRACE, SLAB_NO_MERGE,
    SLAB_NO_USER_FLAGS, SLAB_PANIC, SLAB_POISON, SLAB_RED_ZONE,
    SLAB_RECLAIM_ACCOUNT, SLAB_STORE_USER, SLAB_TRACE, SLAB_TYPESAFE_BY_RCU,
};
use crate::geometry::OrderConfig;
use crate::init_chain::{desc_zalloc, do_kmem_cache_create_tail};
use crate::sheaf::SlubState;
use crate::slab::{CacheRegistry, SlabError};

// ---------------------------------------------------------------------------
// The merge masks (the reference-config evaluation).
// ---------------------------------------------------------------------------

/// `SLAB_DEBUG_FLAGS` (`mm/slab.h:492`) — RED_ZONE | POISON | STORE_USER
/// | TRACE | CONSISTENCY_CHECKS (SLAB_DEBUG_OBJECTS absent —
/// `__SLAB_FLAG_UNUSED`).
pub const SLAB_DEBUG_FLAGS: SlabFlags = SLAB_RED_ZONE
    | SLAB_POISON
    | SLAB_STORE_USER
    | SLAB_TRACE
    | SLAB_CONSISTENCY_CHECKS;

/// `SLAB_NEVER_MERGE` (`mm/slab_common.c:50-52`) — DEBUG_FLAGS |
/// TYPESAFE_BY_RCU | NOLEAKTRACE | FAILSLAB | NO_MERGE | OBJ_EXT_IN_OBJ.
/// The reference config: FAILSLAB + OBJ_EXT_IN_OBJ are
/// `__SLAB_FLAG_UNUSED` (0) → DEBUG_FLAGS | TYPESAFE_BY_RCU |
/// NOLEAKTRACE | NO_MERGE.
pub const SLAB_NEVER_MERGE: SlabFlags =
    SLAB_DEBUG_FLAGS | SLAB_TYPESAFE_BY_RCU | SLAB_NOLEAKTRACE | SLAB_NO_MERGE;

/// `SLAB_MERGE_SAME` (`mm/slab_common.c:54-55`) — RECLAIM_ACCOUNT |
/// CACHE_DMA | CACHE_DMA32 | ACCOUNT | MAY_ACCOUNT. The reference config:
/// ACCOUNT + MAY_ACCOUNT are `__SLAB_FLAG_UNUSED` (0) → RECLAIM_ACCOUNT
/// | CACHE_DMA | CACHE_DMA32.
pub const SLAB_MERGE_SAME: SlabFlags =
    SLAB_RECLAIM_ACCOUNT | SLAB_CACHE_DMA | SLAB_CACHE_DMA32;

/// `SLAB_CORE_FLAGS` (`mm/slab.h:485-490`) — HWCACHE_ALIGN | CACHE_DMA |
/// CACHE_DMA32 | PANIC | TYPESAFE_BY_RCU | DEBUG_OBJECTS | NOLEAKTRACE |
/// RECLAIM_ACCOUNT | TEMPORARY | ACCOUNT | NO_USER_FLAGS | KMALLOC |
/// NO_MERGE. The reference config: DEBUG_OBJECTS + ACCOUNT are unused
/// (0); `SLAB_TEMPORARY` is an ALIAS of `SLAB_RECLAIM_ACCOUNT`
/// (`include/linux/slab.h:246` — no separate bit). → HWCACHE_ALIGN |
/// CACHE_DMA | CACHE_DMA32 | PANIC | TYPESAFE_BY_RCU | NOLEAKTRACE |
/// RECLAIM_ACCOUNT | NO_USER_FLAGS | KMALLOC | NO_MERGE.
pub const SLAB_CORE_FLAGS: SlabFlags = SLAB_HWCACHE_ALIGN
    | SLAB_CACHE_DMA
    | SLAB_CACHE_DMA32
    | SLAB_PANIC
    | SLAB_TYPESAFE_BY_RCU
    | SLAB_NOLEAKTRACE
    | SLAB_RECLAIM_ACCOUNT
    | SLAB_NO_USER_FLAGS
    | SLAB_KMALLOC
    | SLAB_NO_MERGE;

/// `SLAB_FLAGS_PERMITTED` (`mm/slab.h:495`) — CORE_FLAGS | DEBUG_FLAGS.
pub const SLAB_FLAGS_PERMITTED: SlabFlags = SLAB_CORE_FLAGS | SLAB_DEBUG_FLAGS;

/// `slab_nomerge` (`mm/slab_common.c:60`) — `!IS_ENABLED(CONFIG_SLAB_
/// MERGE_DEFAULT)`. `SLAB_MERGE_DEFAULT=y` → `false` (merging enabled).
pub const SLAB_NOMERGE: bool = false;

// ---------------------------------------------------------------------------
// The unmergeability gates.
// ---------------------------------------------------------------------------

/// `slab_unmergeable` (`mm/slab_common.c:155-175`) — whether an EXISTING
/// cache is unmergeable (skipped by the `find_mergeable` walk).
///
/// ```c
/// if (slab_nomerge || (s->flags & SLAB_NEVER_MERGE)) return 1;
/// if (s->ctor) return 1;
/// #ifdef CONFIG_HARDENED_USERCOPY
/// if (s->usersize) return 1;
/// #endif
/// if (s->refcount < 0) return 1;
/// return 0;
/// ```
///
/// The reference config: `slab_nomerge = false`; HARDENED_USERCOPY unset
/// (no usersize). The `ctor` gate: the mirror's [`KmemCache`] carries no
/// ctor field (out of slice) — the corpus's existing caches (boot/kmalloc/
/// consumer-created) carry no ctor; the NEW cache's ctor unmergeability
/// is checked at the args level ([`slab_args_unmergeable`]). Recorded
/// limitation (the ctor-on-an-existing-cache case is out of the f.2
/// corpus).
pub fn slab_unmergeable(s: &KmemCache) -> bool {
    if SLAB_NOMERGE || (s.flags & SLAB_NEVER_MERGE) != 0 {
        return true;
    }
    if s.refcount < 0 {
        return true;
    }
    false
}

/// `slab_args_unmergeable` (`mm/slab_common.c:177-192`) — whether the
/// NEW cache (the creation args) is unmergeable. ctor (args) + the
/// NEVER_MERGE flags + slab_nomerge. (usersize — HARDENED_USERCOPY unset.)
pub fn slab_args_unmergeable(args: &KmemCacheArgs, flags: SlabFlags) -> bool {
    if SLAB_NOMERGE {
        return true;
    }
    if args.ctor.is_some() {
        return true;
    }
    if (flags & SLAB_NEVER_MERGE) != 0 {
        return true;
    }
    false
}

// ---------------------------------------------------------------------------
// The merge walk.
// ---------------------------------------------------------------------------

/// `find_mergeable` (`mm/slab_common.c:194-230`) — the merge-target
/// search. Returns the cache_id of the merge target, or `None`.
///
/// The reverse `slab_caches` walk (:208) visits the LIVE caches oldest →
/// newest — the registry ids `2..len` ASCENDING (the dead statics 0,1
/// are not in `slab_caches`; the insert order = the creation order = the
/// list's tail → head). The first cache passing every filter wins.
pub fn find_mergeable(
    registry: &CacheRegistry,
    size: u32,
    flags: SlabFlags,
    args: &KmemCacheArgs,
) -> Option<u32> {
    // flags = kmem_cache_flags(flags, name) — the identity (the reference
    // config: no SLAB_NO_USER_FLAGS, slub_debug_string NULL, slub_debug 0
    // → flags | 0 — slub.c:1982-2050).
    if slab_args_unmergeable(args, flags) {
        return None;
    }
    // size = ALIGN(size, sizeof(void *)); align = calculate_alignment
    // (flags, args->align, size); size = ALIGN(size, align).
    let size0 = align_up(size, SIZEOF_VOID_P);
    let align = calculate_alignment(flags, args.align, size0);
    let size = align_up(size0, align);

    for id in 2..registry.len() {
        let s = match registry.get(id as u32) {
            Ok(s) => s,
            Err(_) => continue,
        };
        if slab_unmergeable(s) {
            continue;
        }
        if size > s.size {
            continue;
        }
        if (flags & SLAB_MERGE_SAME) != (s.flags & SLAB_MERGE_SAME) {
            continue;
        }
        // (s->size & ~(align - 1)) != s->size — s->size not a multiple
        // of the alignment.
        if (s.size & !(align - 1)) != s.size {
            continue;
        }
        if s.size - size >= SIZEOF_VOID_P {
            continue;
        }
        return Some(id as u32);
    }
    None
}

/// `__kmem_cache_alias` (`mm/slab_common.c:266-289`) — the merge
/// attempt. On a hit: `refcount++` + the object-size/inuse adjustment
/// (the `max` — so a `kzalloc` clears the complete object). Returns the
/// merged cache_id, or `None`. (The `sysfs_slab_alias` — out of slice.)
pub fn __kmem_cache_alias(
    registry: &mut CacheRegistry,
    size: u32,
    flags: SlabFlags,
    args: &KmemCacheArgs,
) -> Option<u32> {
    let s_id = find_mergeable(registry, size, flags, args)?;
    let s = registry.get_mut(s_id).ok()?;
    s.refcount += 1;
    s.object_size = s.object_size.max(size);
    s.inuse = s.inuse.max(align_up(size, SIZEOF_VOID_P));
    Some(s_id)
}

// ---------------------------------------------------------------------------
// The sanity check + the descriptor creation.
// ---------------------------------------------------------------------------

/// `kmem_cache_sanity_check` (`mm/slab_common.c:103-116` — the
/// CONFIG_DEBUG_VM branch; the `#else` :118-121 → `return 0`). CONFIG_
/// DEBUG_VM is UNSET for the reference config → the NO-OP. (The corpus's
/// sizes/names are valid regardless.)
pub fn kmem_cache_sanity_check(_size: u32) -> Result<(), SlabError> {
    Ok(())
}

/// `create_cache` (`mm/slab_common.c:232-264`) — the non-merge cache
/// creation. The freeptr-offset sanity (:240-246); the descriptor
/// `kmem_cache_zalloc` (:249 — [`desc_zalloc`]); `do_kmem_cache_create`
/// (:252 — the geometry + [`do_kmem_cache_create_tail`]); `refcount = 1`
/// (:256); the registry membership (:257 — the `desc_zalloc` insert IS
/// the `list_add` counterpart).
///
/// `align` is the effective alignment (`calculate_alignment(flags,
/// args->align, object_size)` — `__kmem_cache_create_args`:386).
#[allow(clippy::too_many_arguments)]
fn create_cache<const CAP: usize>(
    state: &mut SlubState,
    model: &mut BuddyAllocModel<CAP>,
    zonelist: &[usize],
    order_cfg: &OrderConfig,
    name: &'static str,
    object_size: u32,
    args: &KmemCacheArgs,
    align: u32,
    flags: SlabFlags,
) -> Result<u32, SlabError> {
    // The custom-freeptr-offset sanity (:240-246): -EINVAL. The corpus
    // never requests a custom offset (use_freeptr_offset false) — a
    // violation is a caller bug (fail-loud; the baseline panics under
    // SLAB_PANIC).
    if args.use_freeptr_offset
        && (args.freeptr_offset >= object_size
            || !is_aligned(args.freeptr_offset, SIZEOF_VOID_P))
    {
        panic!(
            "create_cache({name}): invalid freeptr_offset {} (object_size {object_size})",
            args.freeptr_offset
        );
    }
    // kmem_cache_zalloc(kmem_cache, GFP_KERNEL) (:249) — the descriptor.
    let s_id = desc_zalloc(state, model, zonelist)?;
    // do_kmem_cache_create (slub.c:8815-8862) — the geometry: name/size/
    // object_size/flags/align + calculate_sizes. (The kmem_cache_flags
    // identity — flags as passed.)
    {
        let s = state
            .registry
            .get_mut(s_id)
            .map_err(|_| SlabError::CacheIdOutOfRange(s_id))?;
        s.name = name;
        s.size = object_size;
        s.object_size = object_size;
        s.flags = flags;
        s.align = align;
        // calculate_sizes == 0 → the failure (slub.c:8835-8836 — err
        // stays -EINVAL, :8817). The corpus's sizes are valid → the
        // geometry succeeds; a failure is a caller bug (fail-loud — the
        // baseline panics under SLAB_PANIC, slab_common.c:397-399).
        if calculate_sizes(args, s, order_cfg) == 0 {
            panic!(
                "Creation of slab {name} size={object_size} failed. Reason {}",
                crate::boot::EINVAL
            );
        }
    }
    // The tail (min_partial / the node init / the per-CPU sheaves —
    // slub.c:8861-8889). The Err propagation (the baseline's err path —
    // kmem_cache_free + ERR_PTR; the corpus's node init succeeds).
    do_kmem_cache_create_tail(state, model, zonelist, s_id)?;
    // s->refcount = 1 (:256) + the registry membership (:257).
    state
        .registry
        .get_mut(s_id)
        .map_err(|_| SlabError::CacheIdOutOfRange(s_id))?
        .refcount = 1;
    Ok(s_id)
}

// ---------------------------------------------------------------------------
// The consumer entry.
// ---------------------------------------------------------------------------

/// `__kmem_cache_create_args` (`mm/slab_common.c:318-408`) — the
/// consumer-facing cache-creation entry. Returns the new (or merged)
/// cache_id.
///
/// The flow: `sheaf_capacity → SLAB_NO_MERGE` (:347-348); the sanity
/// check (:352 — no-op); the permitted-flags check (:357-360 —
/// `-EINVAL`); the memcg/usercopy blocks (skipped — MEMCG/HARDENED_
/// USERCOPY unset); `__kmem_cache_alias` (:376 — the merge); the align
/// computation (:386); `create_cache` (:387). The err path: `SLAB_PANIC
/// → panic`, else `pr_warn + NULL` (:396-406) — the corpus uses
/// `SLAB_PANIC` + valid inputs → the success path.
#[allow(clippy::too_many_arguments)]
pub fn kmem_cache_create<const CAP: usize>(
    state: &mut SlubState,
    model: &mut BuddyAllocModel<CAP>,
    zonelist: &[usize],
    order_cfg: &OrderConfig,
    name: &'static str,
    object_size: u32,
    args: &KmemCacheArgs,
    flags: SlabFlags,
) -> Result<u32, SlabError> {
    let mut flags = flags;
    // args->sheaf_capacity → SLAB_NO_MERGE (:347-348 — "Caches with
    // specific capacity are special enough").
    if args.sheaf_capacity != 0 {
        flags |= SLAB_NO_MERGE;
    }
    // kmem_cache_sanity_check (:352 — CONFIG_DEBUG_VM unset → no-op).
    kmem_cache_sanity_check(object_size)?;
    // flags & ~SLAB_FLAGS_PERMITTED → -EINVAL (:357-360). The corpus's
    // flags are within the permitted set; a violation is a caller bug
    // (fail-loud — the baseline panics under SLAB_PANIC).
    if flags & !SLAB_FLAGS_PERMITTED != 0 {
        panic!(
            "kmem_cache_create({name}): flags {flags:#x} outside SLAB_FLAGS_PERMITTED"
        );
    }
    // [the memcg SLAB_MAY_ACCOUNT block (:366-367) — MEMCG unset →
    //  skipped; the usercopy block (:369-374) — HARDENED_USERCOPY unset
    //  → usersize=0, no field.]
    // __kmem_cache_alias (:376-378) — the merge attempt.
    if let Some(merged) = __kmem_cache_alias(&mut state.registry, object_size, flags, args) {
        return Ok(merged);
    }
    // kstrdup_const(name) (:380) — the mirror's &'static str (the
    // baseline returns .rodata strings as-is — no allocation).
    // args->align = calculate_alignment(flags, args->align, object_size)
    // (:386) — the EFFECTIVE alignment (distinct from find_mergeable's
    // word-aligned-size align — the two calls use different size args).
    let align = calculate_alignment(flags, args.align, object_size);
    // create_cache (:387).
    create_cache(
        state,
        model,
        zonelist,
        order_cfg,
        name,
        object_size,
        args,
        align,
        flags,
    )
}