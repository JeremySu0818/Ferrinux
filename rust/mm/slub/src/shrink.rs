// SPDX-License-Identifier: GPL-2.0-only
//! `kmem_cache_alloc_node` / `kmem_cache_zalloc` /
//! `kmem_cache_shrink` (mm/slub.c:5065, 8529, 8460;
//! mm/slab_common.c:610-624; include/linux/slab.h:1308).
//!
//! `kmem_cache_zalloc` is `kmem_cache_alloc` with
//! `__GFP_ZERO` added (plus the slab-object zeroing).
//! `__kmem_cache_shrink` = `flush_all(s)` +
//! `__kmem_cache_do_shrink(s)`: the online-CPU drain
//! `flush_all_cpus_locked` (the workqueue FLATTENED —
//! docs/design/flush-recheck.md §5), then the barn
//! shrink and the partial-list rebuild. The shrink
//! discards empty partial slabs and promotes the
//! nearly-full ones (`free <= SHRINK_PROMOTE_MAX`) to
//! the head of the partial list, most-full first.

use buddy::BuddyObjModel;

use crate::flush::flush_all;
use crate::gfp;
use crate::sheaf::{
    cache_snapshot, free_empty_sheaf, kmem_cache_alloc, sheaf_flush_unused, slab_alloc_node,
    SlabAllocContext, SlubState,
};
use crate::slab::{SlabError, SLAB_ALLOC_DEFAULT};

/// `SHRINK_PROMOTE_MAX` (slub.c:8449 — 32).
pub const SHRINK_PROMOTE_MAX: usize = 32;

/// `kmem_cache_alloc_node(s, gfpflags, node)` (slub.c:5065-5078).
pub fn kmem_cache_alloc_node(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
    gfp: u32,
    node: i32,
) -> Result<Option<u64>, SlabError> {
    let s = cache_snapshot(state, cache_id)?;
    let ac = SlabAllocContext {
        orig_size: s.object_size,
        alloc_flags: SLAB_ALLOC_DEFAULT,
    };
    slab_alloc_node(state, model, zonelist, cache_id, gfp, node, ac)
}

/// `kmem_cache_zalloc(k, flags)` (slab.h:1308):
/// `kmem_cache_alloc(k, flags | __GFP_ZERO)` with the
/// slab-object zeroing.
pub fn kmem_cache_zalloc(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
    gfp: u32,
) -> Result<Option<u64>, SlabError> {
    let addr = kmem_cache_alloc(state, model, zonelist, cache_id, gfp | gfp::GFP_ZERO)?;
    if let Some(addr) = addr {
        // Zero the object bytes (the slab_alloc_node
        // boundary: __GFP_ZERO propagates, the bytes are
        // written here through the backing).
        let mut remaining = state.registry.get(cache_id)?.object_size as usize;
        let mut off = 0usize;
        while remaining > 0 {
            let chunk = remaining.min(256);
            let zeros = [0u8; 256];
            crate::slabmem::write_bytes(model, addr + off as u64, &zeros[..chunk])?;
            off += chunk;
            remaining -= chunk;
        }
    }
    Ok(addr)
}

/// `barn_shrink(s, barn)` (slub.c:3307-3334): detach the
/// full and empty lists (and `sheaf_partial`, if any),
/// flush each full sheaf to the slabs, then free every
/// sheaf's memory.
pub fn barn_shrink(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
) -> Result<(), SlabError> {
    if !state.barns[cache_id as usize].allocated {
        return Ok(());
    }
    let (full, full_len, empty, empty_len) = state.barns[cache_id as usize].take_all()?;
    // list_add puts the partial sheaf ahead of the detached full list.
    let partial = core::mem::replace(
        &mut state.barns[cache_id as usize].sheaf_partial,
        crate::sheaf::SHEAF_NONE,
    );
    for id in (partial != crate::sheaf::SHEAF_NONE)
        .then_some(partial)
        .into_iter()
        .chain(full[..full_len].iter().copied())
    {
        sheaf_flush_unused(state, model, cache_id, id)?;
        free_empty_sheaf(state, model, zonelist, id)?;
    }
    for &id in &empty[..empty_len] {
        free_empty_sheaf(state, model, zonelist, id)?;
    }
    Ok(())
}

/// A shrink-local chain (the pin's `struct list_head discard` +
/// `promote[SHRINK_PROMOTE_MAX]` stack heads — slub.c:8466-8467): the
/// chain cells are the SAME `slab_list` record slots (the
/// `list_move`/`list_splice` legs), keyed by boundary links in the
/// [`crate::slabmem::PARTIAL_NULL`] encoding. No capacity.
#[derive(Clone, Copy, Debug)]
struct LocalChain {
    first: u64,
    last: u64,
}

impl LocalChain {
    const fn new() -> Self {
        Self {
            first: crate::slabmem::PARTIAL_NULL,
            last: crate::slabmem::PARTIAL_NULL,
        }
    }
}

/// The `list_move`'s ADD leg onto a local chain (TAIL append — the
/// chain order is the walk order; the splice-back's per-entry HEAD
/// adds reproduce the pin's `list_move` LIFO, see
/// [`__kmem_cache_do_shrink`]).
fn chain_push_tail(
    model: &mut BuddyObjModel<'_>,
    chain: &mut LocalChain,
    pfn: u64,
) -> Result<(), SlabError> {
    let null = crate::slabmem::PARTIAL_NULL;
    if chain.first == null {
        crate::slabmem::set_list_next(model, pfn, null)?;
        crate::slabmem::set_list_prev(model, pfn, null)?;
        chain.first = pfn;
        chain.last = pfn;
    } else {
        crate::slabmem::set_list_next(model, chain.last, pfn)?;
        crate::slabmem::set_list_prev(model, pfn, chain.last)?;
        crate::slabmem::set_list_next(model, pfn, null)?;
        chain.last = pfn;
    }
    Ok(())
}

/// `__kmem_cache_do_shrink(s)` (slub.c:8460-8527), single
/// node: shrink the barn, then the partial-list SURGERY (B4b — the
/// chain ops, no arrays): empty slabs `list_move` onto the discard
/// chain (+ `clear_node_partial_state` + `dec_slabs_node`) and are
/// freed; slabs with `free <= SHRINK_PROMOTE_MAX` `list_move` onto
/// their promote bucket (the bit and the count stay — the pin clears
/// neither); `free > SHRINK_PROMOTE_MAX` slabs are UNTOUCHED on the
/// list (:8506 `else if`). The buckets splice back at the HEAD
/// (`list_splice`, i = MAX-1..0 — bucket 0 nearest the head =
/// "filled up most"), the per-entry HEAD adds reversing each bucket's
/// walk order exactly like the pin's `list_move`-to-head LIFO chains.
/// The B4a array bucket sort's stable-within-bucket order is replaced
/// by the pin's LIFO (recorded here and in the evidence). Returns
/// 1 while slabs remain, 0 when the cache is empty.
pub fn __kmem_cache_do_shrink(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
) -> Result<i32, SlabError> {
    let s = cache_snapshot(state, cache_id)?;
    barn_shrink(state, model, zonelist, cache_id)?;

    // The read-only pre-pass (the committed gates, BEFORE any list
    // mutation): the full-slab catcher (the pin's BUG_ON :8500 — the
    // model rejects unchanged) and the RCU-queue headroom.
    let mut empties = 0usize;
    {
        let lists = &state.node_lists[cache_id as usize];
        let mut cur = lists.partial_head();
        while let Some(pfn) = crate::slabmem::resolve_list_link(model, cur)? {
            let inuse = crate::slabmem::inuse(model, pfn)?;
            if inuse >= crate::slabmem::objects(model, pfn)? {
                return Err(SlabError::ShrinkFullSlabOnPartial(pfn));
            }
            if inuse == 0 {
                empties += 1;
            }
            cur = crate::slabmem::list_next(model, pfn)?;
        }
    }
    if s.flags & crate::cache::SLAB_TYPESAFE_BY_RCU != 0
        && empties > crate::rcu::RCU_QUEUE_CAP.saturating_sub(state.rcu.pending_len())
    {
        return Err(SlabError::RcuQueueOverflow);
    }

    // The surgery walk (`list_for_each_entry_safe` over the chain).
    let mut discard = crate::slabmem::PARTIAL_NULL;
    let mut promote = [LocalChain::new(); SHRINK_PROMOTE_MAX];
    let lists = &mut state.node_lists[cache_id as usize];
    let mut cur = lists.partial_head();
    let mut prev = crate::slabmem::PARTIAL_NULL;
    while let Some(pfn) = crate::slabmem::resolve_list_link(model, cur)? {
        let next = crate::slabmem::list_next(model, pfn)?;
        let inuse = crate::slabmem::inuse(model, pfn)?;
        let objects = crate::slabmem::objects(model, pfn)?;
        let free = objects - inuse;
        if free == objects {
            // list_move → discard + clear_node_partial_state +
            // dec_slabs_node (slub.c:8501-8505). remove_partial is
            // the full list_move DEL leg (links, bit, count).
            lists.remove_partial(model, pfn)?;
            lists.dec_slabs(objects);
            // list_move inserts at the head. Unlike promote, discard
            // has no later splice that would reverse the walk.
            crate::slabmem::set_list_next(model, pfn, discard)?;
            crate::slabmem::set_list_prev(model, pfn, crate::slabmem::PARTIAL_NULL)?;
            if discard != crate::slabmem::PARTIAL_NULL {
                crate::slabmem::set_list_prev(model, discard, pfn)?;
            }
            discard = pfn;
        } else if free as usize <= SHRINK_PROMOTE_MAX {
            // list_move → promote + free - 1 (:8506): the DEL leg
            // (links only — the bit and nr_partial live on through
            // the splice), then the bucket append.
            lists.unlink_partial_with_prev(model, prev, pfn)?;
            chain_push_tail(model, &mut promote[free as usize - 1], pfn)?;
            // prev UNCHANGED (the entry left the chain).
        } else {
            prev = pfn; // the untouched member stays linked (:8506 else-none).
        }
        cur = next;
    }

    // The promote splice (slub.c:8510-8512 `for (i = MAX - 1; i >= 0;
    // i--) list_splice(promote + i, &n->partial)`): per-entry HEAD
    // adds, buckets MAX-1..0 — final head order bucket 0 first, each
    // bucket in pin LIFO.
    for bucket in (0..SHRINK_PROMOTE_MAX).rev() {
        let mut cur = promote[bucket].first;
        while let Some(pfn) = crate::slabmem::resolve_list_link(model, cur)? {
            let next = crate::slabmem::list_next(model, pfn)?;
            lists.splice_partial_head_member(model, pfn)?;
            cur = next;
        }
    }

    // Release empty slabs (slub.c:8515-8517 `list_for_each_entry_safe
    // (slab, t, &discard, slab_list) free_slab(s, slab)` — the
    // deferred counterpart; the safe cursor steps BEFORE the record
    // goes away).
    let mut cur = discard;
    while let Some(pfn) = crate::slabmem::resolve_list_link(model, cur)? {
        let next = crate::slabmem::list_next(model, pfn)?;
        crate::rcu::free_slab_deferred(state, model, cache_id, pfn)?;
        cur = next;
    }
    Ok(if state.node_lists[cache_id as usize].nr_slabs != 0 {
        1
    } else {
        0
    })
}

/// `__kmem_cache_shrink(s)` (slub.c:8529-8533) +
/// `kmem_cache_shrink` (slab_common.c:618): flush all
/// per-CPU sheaves, then shrink. The flush is the real
/// `flush_all` → `flush_all_cpus_locked` online-CPU drain
/// (the workqueue flattened); a capacity-0 cache skips
/// every cpu through the `has_pcs_used` gate, so no
/// separate capacity gate is needed here.
pub fn kmem_cache_shrink(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
) -> Result<i32, SlabError> {
    flush_all(state, model, zonelist, cache_id)?;
    __kmem_cache_do_shrink(state, model, zonelist, cache_id)
}
