// SPDX-License-Identifier: GPL-2.0-only
//! The `workers`-row consumer: the per-cpu `vfree_deferred` deferred
//! vfree leg — `vfree_atomic` (mm/vmalloc.c:3424-3439, the first
//! llist adder calls `schedule_work` EXACTLY ONCE),
//! `delayed_vfree_work` (:3408-3415, the work executor:
//! `container_of`, `llist_del_all` and the `vfree()` loop) and
//! `vfree` itself (:3484-3513, the process-context release path the
//! worker runs).
//!
//! The pin's deferred-list discipline is the ALIASING the corpus
//! exercises: `vfree_atomic` stores the area address ITSELF as the
//! llist node (`llist_add((struct llist_node *)addr, &p->list)`
//! :3437 — the first word of the about-to-die area carries the
//! linkage; the content is dead by contract), and
//! `delayed_vfree_work` casts each popped node back to the address
//! (`vfree(llnode)` :3414). The mirror keeps that identity verbatim
//! (the SAFETY obligation is the pin's own: the address is the base
//! of a writable, live-until-freed area — the payload's mapped vm
//! region; the host model uses writable buffers).
//!
//! The recorded reductions (none silent):
//! - `BUG_ON(in_nmi())` / the `in_interrupt()` / `in_hardirq()`
//!   routing (:3431/:3490-3493): the model has no NMI/hardirq
//!   context yet (the irq row); the entries here are the process /
//!   worker-context legs (the pin's non-atomic `vfree` path — the
//!   `vfree_atomic` entry keeps its :3437 add leg unchanged so the
//!   atomic-caller semantics land with the irq row verbatim).
//! - `kmemleak_free` / `might_sleep` are config/debug no-ops.
//! - `remove_vm_area` (:3243 region, `vmap_area_lock` + the
//!   `vmap_area` rb-tree + `free_vmap_area` lazy-free web) is
//!   reduced to the module's bounded `areas` table lookup — the
//!   vmap_area-tree integration of the release (the landed
//!   va-allocator's `erase_vmap_area`/free-space merge legs) is the
//!   vmap-allocation unit's producer wiring, tracked in the
//!   functional obligations; the WORKER/queue discipline this row
//!   gates is unaffected.
//! - `vm_reset_perms` (the `VM_FLUSH_RESET_PERMS` leg :3509-3510):
//!   the model's areas never carry the flag (the check leg is false).
//! - `vm_area_free_pages` :3330-3348 (`mod_lruvec_page_state` +
//!   `free_pages_bulk` of `vm->pages[]`) and `kvfree(vm->pages)` +
//!   `kfree(vm)` :3512-3513: the page-release leg needs the
//!   vmap-allocation unit's page-backed areas (there is no in-tree
//!   vmalloc producer yet); the model's release accounts the freed
//!   area + page counts (`freed_areas`/`freed_pages`) and the area
//!   slot retires — the buddy hand-off is the recorded obligation
//!   (`backing` is closed and ready for it).
//! - `container_of(w, struct vfree_deferred, wq)` :3410: the model's
//!   per-cpu array membership search (the array is the contiguous
//!   `DEFINE_PER_CPU` region; a foreign `w` fails loud — the pin
//!   cannot express that corruption case).

use core::cell::Cell;
use core::sync::atomic::Ordering;

use crate::VfreeDeferred;
use llist::LlistNode;
use workqueue::{Work, WorkqueueError, WorkqueueState};

/// A modeled `struct vm_struct` release slot (the fields
/// `vfree`'s release legs consume: the base `addr` + `nr_pages`;
/// `flags` is always 0 — no `VM_FLUSH_RESET_PERMS` producer; see the
/// module reductions).
#[derive(Clone, Copy, Debug)]
pub struct VmAreaModel {
    /// `vm_struct.addr` (the region base — ALSO the pin's deferred
    /// llist node address, the :3437 aliasing).
    pub addr: u64,
    /// `vm_struct.nr_pages`.
    pub nr_pages: u64,
    /// Slot liveness (the `remove_vm_area` hit/miss leg).
    pub live: bool,
}

/// The per-cpu `vfree_deferred` instances (vmalloc.c:93
/// `DEFINE_PER_CPU(struct vfree_deferred, vfree_deferred)`, the
/// vbq-loop init :5549-5551) + the modeled vm-area table + the
/// release accounting. `N` = nr_cpu_ids, `A` = the area table
/// capacity.
pub struct VfreeDeferredState<const N: usize, const A: usize> {
    /// The per-cpu instances (index = cpu).
    pub percpu: [VfreeDeferred; N],
    /// The modeled `vmap_area`/`vm_struct` table (the
    /// `remove_vm_area` domain — module reductions).
    areas: [Cell<VmAreaModel>; A],
    /// Areas released by `vfree` (the `kfree(vm)` leg's witness).
    pub freed_areas: Cell<u64>,
    /// Pages released (the `free_pages_bulk` leg's witness — the
    /// buddy hand-off reduction).
    pub freed_pages: Cell<u64>,
    /// The `vfree` :3504-3507 `WARN(1, "Trying to vfree()
    /// nonexistent vm area (%p)")` counter.
    pub nonexistent_warn: Cell<u64>,
    /// The vbq loop (:5549-5551) ran (the `init_llist_head` +
    /// `INIT_WORK` stores).
    pub vbq_inited: bool,
}

impl<const N: usize, const A: usize> VfreeDeferredState<N, A> {
    /// The zero state (the C's empty `DEFINE_PER_CPU` initializers;
    /// `vbq_init` runs the loop body's init legs).
    pub const fn new() -> Self {
        const ZERO_AREA: VmAreaModel = VmAreaModel {
            addr: 0,
            nr_pages: 0,
            live: false,
        };
        Self {
            percpu: [const { VfreeDeferred::new() }; N],
            areas: [const { Cell::new(ZERO_AREA) }; A],
            freed_areas: Cell::new(0),
            freed_pages: Cell::new(0),
            nonexistent_warn: Cell::new(0),
            vbq_inited: false,
        }
    }

    /// The vbq loop's deferred leg (vmalloc.c:5549-5551 for each
    /// possible cpu): `init_llist_head(&p->list)` + `INIT_WORK(
    /// &p->wq, delayed_vfree_work)`. `func` is the pin's `_func`
    /// operand (the model stores the executor's dispatch trampoline;
    /// the payload stores the real `delayed_vfree_work`).
    pub fn vbq_init(&mut self, func: u64) {
        for p in self.percpu.iter_mut() {
            p.list.init(); // init_llist_head (:5550)
            p.wq.init_work(func); // INIT_WORK (:5551)
        }
        self.vbq_inited = true;
    }

    /// Register a modeled area (the vmalloc-allocation unit's
    /// producer stands in: `addr` is the writable region base — the
    /// pin's aliasing node). Panics on a full table (the pin's
    /// `kmem_cache_zalloc(vmap_area)` failure leg has no model).
    pub fn add_area(&self, addr: u64, nr_pages: u64) {
        let slot = self
            .areas
            .iter()
            .find(|a| !a.get().live)
            .expect("area table full");
        slot.set(VmAreaModel {
            addr,
            nr_pages,
            live: true,
        });
    }

    /// The `remove_vm_area(addr)` domain: the table lookup (module
    /// reductions).
    fn remove_vm_area(&self, addr: u64) -> Option<VmAreaModel> {
        let slot = self
            .areas
            .iter()
            .find(|a| a.get().live && a.get().addr == addr)?;
        let taken = slot.get();
        slot.set(VmAreaModel {
            live: false,
            ..taken
        });
        Some(taken)
    }

    /// `vfree_atomic(addr)` (vmalloc.c:3424-3439): the raw_cpu_ptr'd
    /// per-cpu `p` (the current cpu — the smp row's percpu identity
    /// via the workqueue state); `if (addr && llist_add(
    /// (struct llist_node *)addr, &p->list)) schedule_work(&p->wq);`
    /// — the FIRST adder (empty list) is what calls
    /// `schedule_work` (workqueue.h:759-761 →
    /// `queue_work(system_percpu_wq, …)`), so any number of frees
    /// before the worker runs coalesce into ONE queued work item.
    /// Returns whether this add made the first scheduling attempt,
    /// including when the work was disabled or already pending.
    ///
    /// # Safety
    /// A nonzero address must be an aligned writable mapping for at
    /// least one LlistNode, exclusively transferred once and kept live
    /// through the drain, including cancellation or a disabled work.
    /// The per-CPU array must be initialized at a fixed address with a
    /// valid extern C handler and stay there through completion. The
    /// caller must serialize access to the model and its callback.
    ///
    /// ```compile_fail
    /// let vf = vmalloc::vfree::VfreeDeferredState::<1,1>::new();
    /// let q = workqueue::WorkqueueState::<1>::new_system_percpu();
    /// vf.vfree_atomic(&q, 1).unwrap();
    /// ```
    #[allow(unsafe_code)]
    pub unsafe fn vfree_atomic(
        &self,
        st: &WorkqueueState<N>,
        addr: u64,
    ) -> Result<bool, WorkqueueError> {
        // :3426 `struct vfree_deferred *p = raw_cpu_ptr(
        // &vfree_deferred);` — the CURRENT cpu (legality: the
        // llist_add is lockless, :3432-3436).
        let cpu = st.view().current_cpu;
        if cpu >= N {
            return Err(WorkqueueError::CpuOutOfRange);
        }
        // :3428 `BUG_ON(in_nmi());` + :3429 `kmemleak_free(addr);`
        // — model legs (module header).
        // :3437 `if (addr && llist_add((struct llist_node *)addr,
        // &p->list))` — THE ALIASING (module header). SAFETY: `addr`
        // is the base of a writable region that stays valid until
        // its `vfree` (the pin's own contract for the deferred
        // path); the node's first word is dead content by that
        // contract.
        if addr == 0 {
            // :3437 `if (addr && …)` — the NULL leg: no-op.
            return Ok(false);
        }
        let added = unsafe { self.percpu[cpu].list.add(addr as usize as *mut LlistNode) };
        if added {
            // :3438 `schedule_work(&p->wq);`. SAFETY: the embedded
            // `wq` is a live, pinned Work (the per-cpu instance
            // outlives the queue — the C's static per-cpu storage;
            // `WorkqueueState`'s pinning contract covers the
            // addresses IT stores).
            if let Err(err) =
                unsafe { st.queue_work(core::ptr::from_ref(&self.percpu[cpu].wq).cast_mut()) }
            {
                // The first add owned the entire list. No other producer
                // can interleave in the serialized model.
                self.percpu[cpu].list.del_all();
                return Err(err);
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// `delayed_vfree_work(w)` (vmalloc.c:3408-3415): the
    /// `container_of(w, struct vfree_deferred, wq)` (the per-cpu
    /// array membership search — module reductions) +
    /// `llist_for_each_safe(llnode, t, llist_del_all(&p->list))
    /// vfree(llnode);` — the pop order is the llist's LIFO (newest
    /// address first), identical to the pin's chain walk.
    ///
    /// Invoked through the workqueue's `worker->current_func(work)`
    /// dispatch (`process_one_work` :3360) via the caller's stored
    /// trampoline (the func pointer cannot carry the state handle —
    /// the payload binds this body to its static instances).
    ///
    /// # Safety
    /// Every node in the selected chain must still satisfy the exclusive
    /// mapping and lifetime contract of vfree_atomic.
    #[allow(unsafe_code)] // crate-level note: the chain-walk deref
                          // below is the pin's aliasing contract (each popped node is the
                          // live area's own first word until its vfree).
    pub unsafe fn delayed_vfree_work(&self, w: *const Work) {
        // :3410 container_of — the membership identity (a foreign w
        // is memory corruption; fail loud).
        let cpu = (0..N)
            .find(|&i| core::ptr::addr_of!(self.percpu[i].wq) == w)
            .expect("delayed_vfree_work: foreign work pointer");
        // :3413 `llist_del_all(&p->list)` + the safe walk. SAFETY:
        // the chain's nodes are the pinned areas (each stays valid
        // until its own vfree — the pin's contract; the next word
        // is the linkage itself).
        let mut llnode = self.percpu[cpu].list.del_all();
        while !llnode.is_null() {
            let t = unsafe { (*llnode).next() };
            // :3414 `vfree(llnode);` — the node address IS the
            // address (the :3437 aliasing). Worker context =
            // process context: the pin's non-atomic vfree path
            // (:3490-3493 routes in_interrupt() callers to
            // vfree_atomic instead — module header).
            self.vfree(llnode as u64);
            llnode = t;
        }
    }

    /// `vfree(addr)` (vmalloc.c:3484-3513) — the process-context
    /// path (the worker's leg): the `!addr` no-op (:3500-3502);
    /// `remove_vm_area(addr)` (:3503) with the nonexistent-area
    /// `WARN` leg (:3504-3508); the release legs (module reductions:
    /// the `vm_reset_perms` flag check is false, the page/kvfree/
    /// kfree legs are accounted and retired).
    pub fn vfree(&self, addr: u64) {
        // :3486-3489 in_interrupt() routing — the model's atomic
        // callers use `vfree_atomic` directly (module header).
        if addr == 0 {
            return; // :3500 `if (!addr) return;`
        }
        let vm = match self.remove_vm_area(addr) {
            Some(vm) => vm,
            None => {
                // :3504-3508 `WARN(1, KERN_ERR "Trying to vfree()
                // nonexistent vm area (%p)\n", addr); return;`
                self.nonexistent_warn.set(self.nonexistent_warn.get() + 1);
                return;
            }
        };
        // :3510-3511 `if (unlikely(vm->flags &
        // VM_FLUSH_RESET_PERMS)) vm_reset_perms(vm);` — flags 0.
        // :3512 `vm_area_free_pages(vm, 0, vm->nr_pages);` +
        // :3513 `kvfree(vm->pages); kfree(vm);` — the accounted
        // release (module reductions).
        self.freed_pages.set(self.freed_pages.get() + vm.nr_pages);
        self.freed_areas.set(self.freed_areas.get() + 1);
    }

    /// The per-cpu deferred list's contents (newest first — the
    /// llist chain order; the observation leg, `llist_for_each` on
    /// the head). Yields the NODE addresses — the pin's aliasing:
    /// the node address IS the area address (:3437).
    ///
    /// # Safety
    ///
    /// The chain's nodes must be live pinned areas (the module's
    /// invariant for non-empty lists; the walk dereferences each
    /// node's first word pair).
    #[allow(unsafe_code)] // crate-level note: the unsafe definition
                          // is the walk's liveness precondition (the pin's
                          // llist_for_each_safe over aliased areas).
    pub unsafe fn pending_iter(&self, cpu: usize) -> PendingIter {
        PendingIter {
            next: self.percpu[cpu].list.first.load(Ordering::Relaxed),
        }
    }

    /// The current work item's data word (observation leg).
    pub fn work_data(&self, cpu: usize) -> u64 {
        self.percpu[cpu].wq.data()
    }
}

impl<const N: usize, const A: usize> Default for VfreeDeferredState<N, A> {
    fn default() -> Self {
        Self::new()
    }
}

/// The deferred-list walk (`llist_for_each_safe`'s address stream —
/// `VfreeDeferredState::pending_iter`).
pub struct PendingIter {
    next: u64,
}

impl Iterator for PendingIter {
    type Item = u64;

    #[allow(unsafe_code)] // crate-level note: the aliased-chain deref
                          // below (construction obligation of `pending_iter`).
    fn next(&mut self) -> Option<u64> {
        if self.next == 0 {
            return None;
        }
        let n = self.next;
        // SAFETY: the chain of pinned areas (the iterator's
        // construction obligation — pending_iter's unsafe fn).
        self.next = unsafe { &*(n as *const LlistNode) }.next() as u64;
        Some(n)
    }
}
