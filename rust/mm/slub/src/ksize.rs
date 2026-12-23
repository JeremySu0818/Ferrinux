// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13f.4b — the size-query surface (design §3.16): `slab_ksize`/
//! `__ksize`/`ksize` (the frozen baseline `mm/slub.c` :6728-6815).
//!
//! The consumer-facing object-size query: `ksize` (the entry — the
//! ZERO_OR_NULL gate) → `__ksize` (the large-kmalloc back-off — dead
//! in the slice) → `slab_ksize` (the flag-driven size selection).
//!
//! The recorded single-threaded/config reductions:
//! - `slab_ksize`: the RED_ZONE/POISON branch (SLUB_DEBUG compiled —
//!   the corpus caches never carry the debug bits) + the SLAB_KASAN
//!   branch (KASAN off) + the `obj_exts_in_object` branch
//!   (SLAB_OBJ_EXT off — the per-slab bit never set) DEAD; the
//!   TYPESAFE_BY_RCU/STORE_USER → `inuse` branch LIVE (the filp/bfilp-
//!   class caches — the relocated freeptr: `size` = inuse + 8).
//! - `__ksize`: the ZERO_SIZE_PTR gate (the corpus objects are real
//!   slab objects) + the PageLargeKmalloc back-off (corpus-UNREACHABLE
//!   — every queried object is a slab object; the large-kmalloc path
//!   out of slice — the free_large_kmalloc precedent) + the
//!   WARN_ON(!slab) fallback (the model's virt_to_slab fail-loud) +
//!   skip_orig_size_check (≡ no-op — slub_debug_orig_size false:
//!   STORE_USER off + SLUB_DEBUG_ON unset) DEAD/reduced.
//! - `ksize`: the ZERO_OR_NULL_PTR gate (the corpus objects are real
//!   pointers > 16) + kasan_check_byte (≡ true — KASAN off) +
//!   kfence_ksize (≡ 0 — KFENCE off → `?:` falls to __ksize)
//!   DEAD/reduced.
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`).

use crate::cache::{SLAB_STORE_USER, SLAB_TYPESAFE_BY_RCU};
use crate::sheaf::{SlubState, virt_to_slab};
use crate::slab::SlabError;

/// `ZERO_SIZE_PTR` (include/linux/slab.h:271 — `((void *)16)`).
pub const ZERO_SIZE_PTR: u64 = 16;

/// `slab_ksize(slab)` (slub.c:6728-6755) — the slab's usable size.
///
/// The baseline flow (cited):
/// 1. `s = slab->slab_cache`.
/// 2. (SLUB_DEBUG: `s->flags & (SLAB_RED_ZONE | SLAB_POISON)` →
///    `s->object_size` — DEAD: the corpus caches never carry the debug
///    bits (recorded)).
/// 3. (`s->flags & SLAB_KASAN` → `s->object_size` — DEAD: KASAN off
///    (recorded)).
/// 4. `s->flags & (SLAB_TYPESAFE_BY_RCU | SLAB_STORE_USER)` → `s->inuse`
///    (the relocated-freeptr caches — LIVE for the filp/bfilp class).
/// 5. (`obj_exts_in_object(slab)` → `s->inuse` — DEAD: SLAB_OBJ_EXT
///    off — the per-slab bit never set (recorded)).
/// 6. else `s->size`.
pub fn slab_ksize(
    state: &SlubState,
    model: &buddy::BuddyObjModel<'_>,
    base_pfn: u64,
) -> Result<u32, SlabError> {
    let cache_id = crate::slabmem::cache_id(model, base_pfn)?;
    let s = crate::sheaf::cache_snapshot(state, cache_id)?;
    // [2./3. the debug/KASAN branches — dead (recorded).]
    // 4. the RCU/STORE_USER → inuse branch.
    if s.flags & (SLAB_TYPESAFE_BY_RCU | SLAB_STORE_USER) != 0 {
        return Ok(s.inuse);
    }
    // [5. obj_exts_in_object — dead (recorded).]
    // 6. the size.
    Ok(s.size)
}

/// `__ksize(object)` (slub.c:6757-6780) — the object-size query.
///
/// The baseline flow (cited):
/// 1. `object == ZERO_SIZE_PTR` → 0 (the corpus objects are real slab
///    objects — the gate dead in the corpus; the model keeps it for
///    the API fidelity).
/// 2. [`PageLargeKmalloc(page)` → `large_kmalloc_size(page)` —
///    corpus-UNREACHABLE: every queried object is a slab object (the
///    large-kmalloc path out of slice — the free_large_kmalloc
///    precedent — recorded).]
/// 3. `slab = page_slab(page)`; [`WARN_ON(!slab)` → `page_size(page)`
///    — the model's virt_to_slab fail-loud (SlabNotFound — a missing
///    slab is a model violation; recorded).]
/// 4. [`skip_orig_size_check` — ≡ no-op: set_orig_size's
///    slub_debug_orig_size gate false (STORE_USER off + SLUB_DEBUG_ON
///    unset) (recorded)).
/// 5. `slab_ksize(slab)`.
pub fn __ksize(
    state: &SlubState,
    model: &buddy::BuddyObjModel<'_>,
    object: u64,
) -> Result<u32, SlabError> {
    // 1. the zero-size gate.
    if object == ZERO_SIZE_PTR {
        return Ok(0);
    }
    // [2. the large-kmalloc back-off — corpus-UNREACHABLE (recorded).]
    // 3. the slab lookup (the fail-loud replaces the WARN_ON fallback).
    let base_pfn = virt_to_slab(model, object)?;
    // [4. skip_orig_size_check ≡ no-op (recorded).]
    // 5. the slab size.
    slab_ksize(state, model, base_pfn)
}

/// `ksize(objp)` (slub.c:6794-6815) — the public size-query entry.
///
/// The baseline flow (cited):
/// 1. `ZERO_OR_NULL_PTR(objp)` (`(unsigned long)(objp) <= ZERO_SIZE_PTR`)
///    → 0 (the corpus objects are real pointers > 16 — the gate dead
///    in the corpus; the model keeps it for the API fidelity).
/// 2. [`kasan_check_byte(objp)` — ≡ true (KASAN off — recorded).]
/// 3. `kfence_ksize(objp) ?: __ksize(objp)` — kfence_ksize ≡ 0 (KFENCE
///    off — recorded) → `__ksize`.
pub fn ksize(
    state: &SlubState,
    model: &buddy::BuddyObjModel<'_>,
    objp: u64,
) -> Result<u32, SlabError> {
    // 1. the zero-or-null gate.
    if objp <= ZERO_SIZE_PTR {
        return Ok(0);
    }
    // [2. kasan_check_byte ≡ true — recorded.]
    // [3. kfence_ksize ≡ 0 → __ksize — recorded.]
    __ksize(state, model, objp)
}
