// SPDX-License-Identifier: GPL-2.0-only
//! `kmem_cache_alloc_node` / `kmem_cache_zalloc` /
//! `kmem_cache_shrink` (mm/slub.c:5065, 8529, 8460;
//! mm/slab_common.c:610-624; include/linux/slab.h:1308).
//!
//! `kmem_cache_zalloc` is `kmem_cache_alloc` with
//! `__GFP_ZERO` added (plus the slab-object zeroing).
//! `__kmem_cache_shrink` = `flush_all(s)` +
//! `__kmem_cache_do_shrink(s)`: the BSP `pcs_flush_all`
//! stands in for the workqueue `flush_all_cpus_locked`
//! driver (out of slice — no workqueue), then the barn
//! shrink and the partial-list rebuild. The shrink
//! discards empty partial slabs and promotes the
//! nearly-full ones (`free <= SHRINK_PROMOTE_MAX`) to
//! the head of the partial list, most-full first.

use buddy::BuddyObjModel;

use crate::flush::pcs_flush_all;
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
            state
                .table
                .write_bytes(&mut model.page_data, addr + off as u64, &zeros[..chunk])?;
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

/// `__kmem_cache_do_shrink(s)` (slub.c:8460-8527), single
/// node: shrink the barn, then rebuild the partial list —
/// empty slabs are discarded, slabs with
/// `free <= SHRINK_PROMOTE_MAX` are promoted to the head
/// (most-full first), the rest keep their order. Returns
/// 1 while slabs remain, 0 when the cache is empty.
pub fn __kmem_cache_do_shrink(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
) -> Result<i32, SlabError> {
    let s = cache_snapshot(state, cache_id)?;
    barn_shrink(state, model, zonelist, cache_id)?;

    // Count by free slots, preserving the original order within each
    // bucket. Keep one PFN per slab instead of a full array per bucket.
    let lists = &state.node_lists[cache_id as usize];
    let mut offsets = [0usize; SHRINK_PROMOTE_MAX + 1];
    let mut retained = [(0u64, 0usize); crate::slab::NODE_LIST_CAP];
    let mut kept = 0;
    let mut discard = [0u64; crate::slab::NODE_LIST_CAP];
    let mut count = 0;
    for i in 0..lists.partial_len() {
        let pfn = lists.partial_at(i)?;
        let entry = state.table.entry(state.table.find_by_pfn(pfn)?)?;
        if entry.inuse >= entry.objects {
            return Err(SlabError::ShrinkFullSlabOnPartial(pfn));
        }
        if entry.inuse == 0 {
            discard[count] = pfn;
            count += 1;
        } else {
            let bucket = ((entry.objects - entry.inuse) as usize - 1).min(SHRINK_PROMOTE_MAX);
            retained[kept] = (pfn, bucket);
            kept += 1;
            offsets[bucket] += 1;
        }
    }
    if s.flags & crate::cache::SLAB_TYPESAFE_BY_RCU != 0
        && count > crate::rcu::RCU_QUEUE_CAP - state.rcu.pending_len()
    {
        return Err(SlabError::RcuQueueOverflow);
    }
    let mut start = 0;
    for offset in &mut offsets {
        let len = *offset;
        *offset = start;
        start += len;
    }
    let mut rebuilt = [0u64; crate::slab::NODE_LIST_CAP];
    for &(pfn, bucket) in &retained[..kept] {
        rebuilt[offsets[bucket]] = pfn;
        offsets[bucket] += 1;
    }
    let lists = &mut state.node_lists[cache_id as usize];
    lists.rebuild_partial(&rebuilt[..kept])?;
    for &pfn in &discard[..count] {
        let idx = state.table.find_by_pfn(pfn)?;
        state.table.set_on_partial(idx, false)?;
        lists.dec_slabs(state.table.entry(idx)?.objects);
    }
    for &pfn in &discard[..count] {
        crate::rcu::free_slab_deferred(state, model, cache_id, pfn)?;
    }
    Ok(if state.node_lists[cache_id as usize].nr_slabs != 0 {
        1
    } else {
        0
    })
}

/// `__kmem_cache_shrink(s)` (slub.c:8529-8533) +
/// `kmem_cache_shrink` (slab_common.c:618): flush all
/// per-CPU sheaves, then shrink. The flush uses the BSP
/// `pcs_flush_all` (the workqueue driver is out of
/// slice); a capacity-0 cache skips the flush gate.
pub fn kmem_cache_shrink(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
) -> Result<i32, SlabError> {
    let s = cache_snapshot(state, cache_id)?;
    if s.sheaf_capacity != 0 {
        pcs_flush_all(state, model, zonelist, cache_id)?;
    }
    __kmem_cache_do_shrink(state, model, zonelist, cache_id)
}
