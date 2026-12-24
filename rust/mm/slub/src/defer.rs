// SPDX-License-Identifier: GPL-2.0-only
//! IRQ/NOLOCK deferral (mm/slub.c:6557-6587, 6509-6555,
//! 6903-6960): `defer_free` + `deferred_percpu_work_fn` +
//! `kfree_nolock`.
//!
//! Upstream, `kfree_nolock` may run from IRQ/NMI context, where
//! `__slab_free` may take sleeping locks. It therefore tries the
//! lockless `free_to_pcs(s, x, allow_spin=false)` fast path and,
//! on decline, links the object onto the per-CPU
//! `deferred_percpu_work.objects` llist via its freepointer
//! (`head + s->offset`). The first `llist_add` queues the
//! per-CPU `irq_work`; `deferred_percpu_work_fn` drains the
//! list at IRQ exit, clears each freepointer, and calls
//! `__slab_free` for each object.
//!
//! This module models the BSP `deferred_percpu_work` as a
//! bounded stack: `llist_add` prepends, so draining pops the
//! most recently deferred object first. The queue holds
//! `(cache_id, object)` pairs; the freepointer link is
//! materialized on drain (cleared to NULL before `__slab_free`,
//! as upstream does), rather than written at defer time.
//! `objects_by_rcu` / `kvfree_call_rcu` and the `rcu_sheaves`
//! drain are out of scope: RCU sheaves already defer through
//! [`crate::rcu`]. Overflow fails loud instead of dropping an
//! object silently.

use buddy::BuddyObjModel;

use crate::free::{can_free_to_pcs, free_to_pcs};
use crate::sheaf::{__slab_free, DetachedFreelist, SlubState, cache_snapshot, virt_to_slab};
use crate::slab::{SlabError, object_index};

/// The `deferred_percpu_work.objects` bound (the upstream llist
/// is unbounded; the model fails loud past this).
pub const DEFER_QUEUE_CAP: usize = 64;

/// The BSP `deferred_percpu_work` (slub.c:4113-4120).
#[derive(Debug)]
pub struct DeferredWork {
    /// The pending objects, most recently deferred at the end
    /// (drain pops from the end: `llist_add` prepend order).
    queue: [Option<(u32, u64)>; DEFER_QUEUE_CAP],
    len: usize,
    /// `irq_work` queued (the first `llist_add` only).
    irq_work_pending: bool,
}

impl DeferredWork {
    pub const fn new() -> Self {
        Self {
            queue: [None; DEFER_QUEUE_CAP],
            len: 0,
            irq_work_pending: false,
        }
    }

    /// The number of objects awaiting `deferred_percpu_work_fn`.
    pub fn pending_len(&self) -> usize {
        self.len
    }

    /// Whether the `irq_work` is queued (a drain is owed).
    pub fn irq_work_queued(&self) -> bool {
        self.irq_work_pending
    }

    /// `llist_add(head + s->offset, &dpw->objects)` (slub.c:6565):
    /// prepend the object; returns true iff the list was empty,
    /// which is the `irq_work_queue` condition. Fail-loud on
    /// overflow.
    pub fn llist_add(&mut self, cache_id: u32, object: u64) -> Result<bool, SlabError> {
        if self.len >= DEFER_QUEUE_CAP {
            return Err(SlabError::DeferredQueueOverflow);
        }
        let was_empty = self.len == 0;
        self.queue[self.len] = Some((cache_id, object));
        self.len += 1;
        if was_empty {
            self.irq_work_pending = true;
        }
        Ok(was_empty)
    }

    /// `llist_del_all(&dpw->objects)` (slub.c:6524): detach the
    /// whole list (most-recent-first, the llist head order) and
    /// clear the queued flag.
    fn del_all(&mut self) -> ([Option<(u32, u64)>; DEFER_QUEUE_CAP], usize) {
        let n = self.len;
        let mut out = [None; DEFER_QUEUE_CAP];
        while self.len > 0 {
            self.len -= 1;
            out[self.len] = self.queue[self.len].take();
        }
        self.irq_work_pending = false;
        (out, n)
    }
}

impl Default for DeferredWork {
    fn default() -> Self {
        Self::new()
    }
}

/// `defer_free(s, head)` (slub.c:6557-6568): link the object
/// onto `deferred_percpu_work.objects` and queue the irq_work
/// on the first add. The `guard(preempt)()` bracket is modeled
/// on the CURRENT cpu's preemption depth. Returns whether the
/// irq_work was queued.
pub fn defer_free(state: &mut SlubState, cache_id: u32, object: u64) -> Result<bool, SlabError> {
    // `guard(preempt)()`: preemption disabled across the llist_add.
    let cpu = state.current_cpu;
    state.cpus[cpu].preempt_depth = state.cpus[cpu].preempt_depth.saturating_add(1);
    let queued = state.deferred.llist_add(cache_id, object);
    state.cpus[cpu].preempt_depth = state.cpus[cpu].preempt_depth.saturating_sub(1);
    queued
}

/// `deferred_percpu_work_fn(work)` (slub.c:6509-6555) for the
/// `objects` list: drain the deferred objects (most recent
/// first), clear each freepointer, and `__slab_free` each as a
/// single-object chain. Returns the number drained.
pub fn run_deferred_work(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
) -> Result<usize, SlabError> {
    let (drained, n) = state.deferred.del_all();
    let _ = zonelist;
    let mut count = 0usize;
    for entry in drained.iter().take(n).flatten() {
        let (cache_id, object) = *entry;
        let base_pfn = virt_to_slab(model, object)?;
        let s = cache_snapshot(state, cache_id)?;
        let obj_idx = object_index(base_pfn, s.size, object)?;
        // `set_freepointer(s, x, NULL)`: the llist link must not
        // survive into the freelist (upstream: avoid false
        // "Freepointer corruption" detection).
        crate::slabmem::set_freepointer(model, base_pfn, s.size, s.offset, obj_idx, -1)?;
        let mut chain = [0u32; crate::slab::MAX_OBJS_PER_SLAB];
        chain[0] = obj_idx;
        __slab_free(
            state,
            model,
            DetachedFreelist {
                cache_id,
                base_pfn,
                chain,
                chain_len: 1,
            },
        )?;
        count += 1;
    }
    Ok(count)
}

/// `kfree_nolock(object)` (slub.c:6903-6960): the NMI/IRQ-safe
/// free for `kmalloc_nolock` objects. NULL is a no-op; an
/// unknown slab (large_kmalloc, unsupported upstream) returns
/// without freeing. The `free_to_pcs(allow_spin=false)` fast
/// path is tried first; on decline the object is deferred to
/// `deferred_percpu_work_fn`. The kasan/memcg hooks are dead
/// at the pin (config-off / no-quarantine NOLOCK discipline).
pub fn kfree_nolock(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
    object: u64,
) -> Result<(), SlabError> {
    if object == 0 {
        // ZERO_OR_NULL_PTR.
        return Ok(());
    }
    let base_pfn = match virt_to_slab(model, object) {
        Ok(v) => v,
        Err(SlabError::SlabNotFound(_)) => {
            // `WARN_ONCE(1, "large_kmalloc is not supported by
            //  kfree_nolock()")` + return (upstream).
            return Ok(());
        }
        Err(e) => return Err(e),
    };
    // The model's cache-match discipline (as `kmem_cache_free`).
    let rec_cache = crate::slabmem::cache_id(model, base_pfn)?;
    if rec_cache != cache_id {
        return Err(SlabError::ObjectCacheMismatch(object, cache_id, rec_cache));
    }
    if can_free_to_pcs(model, base_pfn)?
        && free_to_pcs(state, model, zonelist, cache_id, object, false)?
    {
        return Ok(());
    }
    // `__slab_free` may sleep; avoid the complexity and defer.
    defer_free(state, cache_id, object)?;
    Ok(())
}
