// SPDX-License-Identifier: GPL-2.0-only
//! IRQ/NOLOCK deferral (mm/slub.c:6557-6587, 6509-6555,
//! 6193-6317, 6903-6960): `defer_free` + `deferred_percpu_work_fn` +
//! `kfree_nolock` (+ the `rcu_sheaves` producer leg of
//! `__kfree_rcu_sheaf`, whose family lands in [`crate::free`]).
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
//! `__kfree_rcu_sheaf` (slub.c:6287-6301) feeds the SAME work from
//! a second queue: with `!allow_spin && irqs_disabled()`, a detached
//! FULL rcu_free sheaf goes onto `dpw->rcu_sheaves` (linking
//! `sheaf->llnode`) instead of the direct
//! `call_rcu(&sheaf->rcu_head, rcu_free_sheaf)`; the drain leg
//! (6550-6552) enqueues each sheaf into the RCU callback queue
//! exactly as the direct arm does. All THREE queues share the ONE
//! `irq_work`: `llist_add` queues it on its queue's WAS-EMPTY
//! return only — both queues share the same PENDING and BUSY bits.
//!
//! `deferred_percpu_work` is a `DEFINE_PER_CPU` instance
//! (slub.c:4123-4127): the model keeps one [`DeferredWork`] per
//! [`NR_POSSIBLE_CPUS`] slot, indexed by the current cpu (the
//! `this_cpu_ptr` resolution). The delivery
//! ([`run_deferred_work`]) models the scripted IRQ exit: it runs
//! only when the work is pending, clears the flag BEFORE the body
//! (the irq-work machinery pre-clears the queued state — the C
//! harness's `M` handler the same), drains `objects` then
//! `rcu_sheaves` (the pin's order), each queue in llist order
//! (most-recent-first — `llist_add` prepends, so the drain runs the
//! newest deferral FIRST). The queue holds `(cache_id, object)`
//! pairs / `(cache_id, sheaf_id)` pairs; the freepointer link is
//! materialized on drain (cleared to NULL before `__slab_free`, as
//! upstream does) and the sheaf `llnode` link is modeled by the
//! queue slot itself (the pool-id identity, §3.13 point 8).
//! `objects_by_rcu` / `kvfree_call_rcu` remains out of slice: its
//! only producer `defer_kfree_rcu` feeds the BATCHED kvfree_rcu
//! subsystem (docs/design/irq-recheck.md §5;
//! docs/inventory/08-functional-obligations.md). Overflow fails
//! loud instead of dropping work silently.

use buddy::BuddyObjModel;

use crate::free::{can_free_to_pcs, free_to_pcs};
use crate::rcu::RcuKind;
use crate::sheaf::{__slab_free, cache_snapshot, virt_to_slab, DetachedFreelist, SlubState};
use crate::slab::{object_index, SlabError};

/// The `deferred_percpu_work` queue bounds (the upstream lllists
/// are unbounded; the model fails loud past this). The objects and
/// rcu_sheaves queues share the bound value, not the storage.
pub const DEFER_QUEUE_CAP: usize = 64;

/// The BSP-model `deferred_percpu_work` (slub.c:4113-4127) for ONE
/// cpu — `SlubState::deferred` carries one per possible cpu.
#[derive(Debug)]
pub struct DeferredWork {
    /// `dpw->objects` pending, most recently deferred at the end
    /// (drain pops from the end: `llist_add` prepend order).
    queue: [Option<(u32, u64)>; DEFER_QUEUE_CAP],
    len: usize,
    /// `dpw->rcu_sheaves` pending as `(cache_id, sheaf_id)`, most
    /// recently deferred at the end (the same prepend order).
    sheaves: [Option<(u32, u32)>; DEFER_QUEUE_CAP],
    slen: usize,
    /// The ONE `irq_work` of this instance — queued by the FIRST
    /// `llist_add` of ANY queue (shared flag, slub.c:6536/6580/
    /// 6296).
    work: irq_work::IrqWork,
}

impl DeferredWork {
    pub const fn new() -> Self {
        Self {
            queue: [None; DEFER_QUEUE_CAP],
            len: 0,
            sheaves: [None; DEFER_QUEUE_CAP],
            slen: 0,
            work: irq_work::IrqWork::new(),
        }
    }

    /// The number of objects awaiting `deferred_percpu_work_fn`.
    pub fn pending_len(&self) -> usize {
        self.len
    }

    /// The number of sheaves awaiting the `rcu_sheaves` drain leg
    /// (slub.c:6550-6552).
    pub fn sheaf_pending_len(&self) -> usize {
        self.slen
    }

    /// Whether the `irq_work` is queued (a drain is owed).
    pub fn irq_work_queued(&self) -> bool {
        self.work.pending()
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
            self.work.claim();
        }
        Ok(was_empty)
    }

    /// `llist_add(&rcu_sheaf->llnode, &dpw->rcu_sheaves)`
    /// (slub.c:6296): prepend the sheaf; returns true iff the list
    /// was empty, which is the `irq_work_queue` condition. Fail-loud
    /// on overflow.
    pub fn llist_add_sheaf(&mut self, cache_id: u32, sheaf_id: u32) -> Result<bool, SlabError> {
        if self.slen >= DEFER_QUEUE_CAP {
            return Err(SlabError::SheafDeferQueueOverflow);
        }
        let was_empty = self.slen == 0;
        self.sheaves[self.slen] = Some((cache_id, sheaf_id));
        self.slen += 1;
        if was_empty {
            self.work.claim();
        }
        Ok(was_empty)
    }

    /// `llist_del_all(&dpw->objects)` (slub.c:6524): detach the
    /// whole list in the PIN'S HANDOFF ORDER — the llist head
    /// (`llist_add` prepends, so the head is the MOST RECENT
    /// deferral) comes out FIRST: `out[0]` is the newest,
    /// `out[n-1]` the oldest.
    /// The `irq_work` flag is NOT touched here — the DELIVERY (the
    /// irq-work machinery) clears the queued state BEFORE the body
    /// runs (see [`run_deferred_work`]).
    fn del_all(&mut self) -> ([Option<(u32, u64)>; DEFER_QUEUE_CAP], usize) {
        let n = self.len;
        let mut out = [None; DEFER_QUEUE_CAP];
        while self.len > 0 {
            self.len -= 1;
            out[n - self.len - 1] = self.queue[self.len].take();
        }
        (out, n)
    }

    /// Peek the most recently deferred sheaf (the `llist_del_all`
    /// head order: the drain is most-recent-first).
    fn last_sheaf(&self) -> Option<(u32, u32)> {
        if self.slen == 0 {
            None
        } else {
            self.sheaves[self.slen - 1]
        }
    }

    /// Detach the most recently deferred sheaf (paired with
    /// [`last_sheaf`](Self::last_sheaf): the entry is removed only
    /// AFTER its `call_rcu` succeeds — the model's ownership
    /// discipline, [`crate::rcu`]'s retention convention).
    fn pop_sheaf(&mut self) {
        self.slen -= 1;
        self.sheaves[self.slen] = None;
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
    let queued = state.deferred[cpu].llist_add(cache_id, object);
    state.cpus[cpu].preempt_depth = state.cpus[cpu].preempt_depth.saturating_sub(1);
    queued
}

/// The `__kfree_rcu_sheaf` defer arm (slub.c:6294-6298):
/// `if (llist_add(&rcu_sheaf->llnode, &dpw->rcu_sheaves))
/// irq_work_queue(&dpw->work)`. NO `guard(preempt)` bracket (the
/// leg runs under the `local_trylock` — unlike `defer_free`, the
/// pin adds without an extra preemption disable). Returns whether
/// the irq_work was queued.
pub fn defer_rcu_sheaf(
    state: &mut SlubState,
    cache_id: u32,
    sheaf_id: u32,
) -> Result<bool, SlabError> {
    let cpu = state.current_cpu;
    state.deferred[cpu].llist_add_sheaf(cache_id, sheaf_id)
}

/// `deferred_percpu_work_fn(work)` (slub.c:6509-6555) as the
/// scripted IRQ-exit DELIVERY: when the work is queued (the pin's
/// `irq_work` invariant — the fn runs from the work, which only
/// exists after an `llist_add`-was-empty), clear the queued flag
/// (the irq-work machinery's pre-clear, the harness `M` handler)
/// and run the body: drain `objects` (most recent first) — clear
/// each freepointer and `__slab_free` each as a single-object
/// chain — then drain `rcu_sheaves` (most recent first), each
/// enqueued as [`RcuKind::Sheaf`] (the pin's
/// `call_rcu(&sheaf->rcu_head, rcu_free_sheaf)` — the
/// `rcu_free_sheaf` BARN callback, distinct from `flush_rcu_free`'s
/// `SheafNoBarn`, slub.c:4149). The `objs_by_rcu` loop is the
/// dead leg (module header). Returns the per-queue drained counts.
///
/// Model discipline (recorded): on a `call_rcu` overflow the
/// failed sheaf entry and the unrun remainder STAY queued (the
/// [`crate::rcu`] retention convention — the pin's `call_rcu` is
/// infallible) and the queued flag is RE-ARMED (the model's
/// deviation: the pin cannot fail, so no pin state re-queues —
/// without the re-arm the surviving entries would never deliver).
pub fn run_deferred_work(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    _zonelist: &[usize],
) -> Result<(usize, usize), SlabError> {
    let cpu = state.current_cpu;
    if !state.deferred[cpu].work.begin() {
        return Ok((0, 0));
    }
    let irq = core::mem::replace(&mut state.cpus[cpu].interrupts_enabled, false);
    let result = deferred_percpu_work_fn(state, model);
    let work = &mut state.deferred[cpu].work;
    if result.is_err() {
        work.claim();
    }
    work.finish();
    state.cpus[cpu].interrupts_enabled = irq;
    result
}

fn deferred_percpu_work_fn(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
) -> Result<(usize, usize), SlabError> {
    let cpu = state.current_cpu;
    let (drained, n) = state.deferred[cpu].del_all();
    for (index, entry) in drained[..n].iter().enumerate() {
        let result = (|| {
            let entry = entry.as_ref().expect("dense deferred list");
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
            )
        })();
        if let Err(err) = result {
            // __slab_free rejects RCU saturation before publishing
            // the freelist. Retain this object and the older suffix
            // in original stack order, leaving completed frees alone.
            let work = &mut state.deferred[cpu];
            for entry in drained[index..n].iter().rev() {
                work.queue[work.len] = *entry;
                work.len += 1;
            }
            return Err(err);
        }
    }
    // The `rcu_sheaves` leg (slub.c:6550-6552): newest first.
    let mut sheaf_count = 0usize;
    while let Some((cache_id, sheaf_id)) = state.deferred[cpu].last_sheaf() {
        state.rcu.call_rcu(RcuKind::Sheaf(sheaf_id, cache_id))?;
        state.deferred[cpu].pop_sheaf();
        sheaf_count += 1;
    }
    Ok((n, sheaf_count))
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
