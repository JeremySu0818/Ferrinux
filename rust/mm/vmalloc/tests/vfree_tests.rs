// SPDX-License-Identifier: GPL-2.0-only
//! The `workers`-row consumer tests — the per-cpu deferred vfree
//! leg: `vfree_atomic`'s once-`schedule_work` gate through the
//! ALIASED llist (the area address IS the node, vmalloc.c:3437),
//! `delayed_vfree_work`'s LIFO drain + `vfree()` release, the
//! nonexistent-area `WARN` leg, per-cpu isolation, the flush
//! completion before teardown and `cancel_work_sync` leaving the
//! areas pending. Expected values HAND-DERIVED from the frozen
//! baseline (v7.3.9 `d88db0afbbce`, mm/vmalloc.c:3408-3439 +
//! 3484-3513; include/linux/llist.h `llist_add` :263-266 — the LIFO
//! push with the `!first` return — + `llist_del_all` :281-284;
//! workqueue.h `schedule_work` :759-761 → queue_work(system_percpu_wq)
//! = the current cpu's pool, kernel/workqueue.c __queue_work :2397).

use std::sync::atomic::{AtomicPtr, Ordering};

use vmalloc::vfree::VfreeDeferredState;
use workqueue::{Work, WorkqueueState};

const N: usize = 4; // nr_cpu_ids (the golden -smp 4)
const A: usize = 16; // the modeled area-table capacity

/// The tests drive the process-global trampoline handles, so they run
/// serialized (the workqueue tests' discipline).
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn lock() -> std::sync::MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The handles the stored func resolves (the payload's per-cpu
/// statics stand in: the func pointer cannot carry references).
static WQ: AtomicPtr<WorkqueueState<N>> = AtomicPtr::new(core::ptr::null_mut());
static VF: AtomicPtr<VfreeDeferredState<N, A>> = AtomicPtr::new(core::ptr::null_mut());

/// The `INIT_WORK(&p->wq, delayed_vfree_work)` operand
/// (vmalloc.c:5551): the trampoline the workqueue's
/// `worker->current_func(work)` dispatch (process_one_work :3360)
/// calls — the model resolves the owning instance exactly as the
/// pin's `container_of` (:3410).
extern "C" fn delayed_vfree_work(w: *mut Work) {
    // SAFETY: the test discipline — one test mutates the state at a
    // time; the leaked Box is live for the whole run.
    let vf = unsafe { &*VF.load(Ordering::SeqCst) };
    unsafe { vf.delayed_vfree_work(w) };
}

/// A fresh pinned substrate + instance (vbq_init'd — the pin's
/// vmalloc_init loop :5549-5551).
fn fresh() -> (
    &'static WorkqueueState<N>,
    &'static VfreeDeferredState<N, A>,
) {
    let owner = Box::leak(Box::new(Box::pin(WorkqueueState::<N>::new_system_percpu())));
    owner.as_ref().init_pinned();
    let wq = owner.as_ref().get_ref();
    let vf = Box::leak(Box::new(VfreeDeferredState::<N, A>::new()));
    vf.vbq_init(delayed_vfree_work as *const () as u64);
    WQ.store(wq as *const _ as *mut WorkqueueState<N>, Ordering::SeqCst);
    VF.store(
        vf as *const _ as *mut VfreeDeferredState<N, A>,
        Ordering::SeqCst,
    );
    (wq, vf)
}

/// A live area: a leaked, writable region (the pin's mapped vm
/// region — the first word carries the deferred-list linkage) + the
/// area-table registration.
fn make_area(vf: &VfreeDeferredState<N, A>, nr_pages: u64) -> u64 {
    let buf: &'static mut [u64; 8] = Box::leak(Box::new([0u64; 8]));
    let addr = buf.as_mut_ptr() as u64;
    vf.add_area(addr, nr_pages);
    addr
}

/// An address that is writable but NOT in the area table (the
/// `remove_vm_area` miss → `WARN` leg).
fn make_unregistered() -> u64 {
    let buf: &'static mut [u64; 8] = Box::leak(Box::new([0u64; 8]));
    buf.as_mut_ptr() as u64
}

/// The raw `&p->wq` operand (schedule_work's argument, :3438) of the
/// leaked, never-moved instance (the static per-cpu embedding).
fn wq_addr(vf: &VfreeDeferredState<N, A>, cpu: usize) -> *mut Work {
    core::ptr::from_ref(&vf.percpu[cpu].wq).cast_mut()
}

fn pending(vf: &VfreeDeferredState<N, A>, cpu: usize) -> Vec<u64> {
    // SAFETY: every pending node is a live leaked region (the
    // module's invariant).
    unsafe { vf.pending_iter(cpu).collect() }
}

fn worklist(st: &WorkqueueState<N>, p: usize) -> Vec<u64> {
    let mut out = Vec::new();
    st.foreach_worklist(p, &mut |a| out.push(a));
    out
}

/// The `vfree_atomic` once-`schedule_work` gate (:3437
/// `if (addr && llist_add(...)) schedule_work(&p->wq);`): the FIRST
/// adder queues EXACTLY ONCE; later adds coalesce. The deferred
/// chain order is LIFO (newest address first — the llist push).
#[test]
fn adds_coalesce_into_one_queued_work() {
    let _g = lock();
    let (st, vf) = fresh();
    let a1 = make_area(vf, 1);
    let a2 = make_area(vf, 2);
    let a3 = make_area(vf, 3);
    assert!(
        unsafe { vf.vfree_atomic(st, a1) }.unwrap(),
        "the first adder schedules"
    );
    assert!(
        !unsafe { vf.vfree_atomic(st, a2) }.unwrap(),
        "the second coalesces"
    );
    assert!(
        !unsafe { vf.vfree_atomic(st, a3) }.unwrap(),
        "the third coalesces"
    );
    // Exactly one work item (the per-cpu wq) in pool 0's queue.
    assert_eq!(worklist(st, 0), vec![wq_addr(vf, 0) as u64]);
    // The chain: newest first — the pin's `delayed_vfree_work` walk
    // order (llist_for_each_safe from `first`).
    assert_eq!(pending(vf, 0), vec![a3, a2, a1]);
    // The embedded work is PENDING on pwq 0 (the :856 set_work_pwq
    // word).
    assert!(vf.percpu[0].wq.work_pending());
    assert_eq!(
        vf.percpu[0].wq.get_work_pwq_addr(),
        Some(st.view().pwqs.as_ptr() as u64),
        "pwq index = cpu"
    );
}

/// `worker_run` dispatches `delayed_vfree_work` (:3410 container_of,
/// :3413 `llist_del_all`, the :3414 `vfree(llnode)` loop): the whole
/// chain releases in ONE execution (in the chain order asserted
/// above — LIFO), the accounting sums nr_pages, and the work ends
/// off-queue (data = pool id, :3338 before :3360).
#[test]
fn drain_frees_the_whole_chain_lifo() {
    let _g = lock();
    let (st, vf) = fresh();
    let a1 = make_area(vf, 1);
    let a2 = make_area(vf, 2);
    let a3 = make_area(vf, 3);
    unsafe { vf.vfree_atomic(st, a1) }.unwrap();
    unsafe { vf.vfree_atomic(st, a2) }.unwrap();
    unsafe { vf.vfree_atomic(st, a3) }.unwrap();
    assert_eq!(st.worker_run(0).unwrap(), 1, "one work item executed");
    assert_eq!(vf.freed_areas.get(), 3);
    assert_eq!(
        vf.freed_pages.get(),
        6,
        "1+2+3 pages through vm_area_free_pages"
    );
    assert_eq!(pending(vf, 0), Vec::<u64>::new(), "llist_del_all emptied");
    assert_eq!(vf.nonexistent_warn.get(), 0);
    // Off-queue: the pool-0 worker cleared PENDING + stored pool id.
    assert!(!vf.percpu[0].wq.work_pending());
    assert_eq!(vf.percpu[0].wq.get_work_pwq_addr(), None);
    assert_eq!(vf.percpu[0].wq.offq_pool_id(), Some(0));
    // A second drain has nothing (the drain loop found the queue
    // empty — the pin's worker_thread sleeping leg).
    assert_eq!(st.worker_run(0).unwrap(), 0);
}

/// The empty→add cycle RE-arms the first-adder gate: after the drain
/// emptied the llist, the next `vfree_atomic` queues again (:3437
/// `!first` again).
#[test]
fn add_after_drain_requeues() {
    let _g = lock();
    let (st, vf) = fresh();
    let a1 = make_area(vf, 1);
    let a2 = make_area(vf, 2);
    unsafe { vf.vfree_atomic(st, a1) }.unwrap();
    st.worker_run(0).unwrap();
    assert!(
        unsafe { vf.vfree_atomic(st, a2) }.unwrap(),
        "the gate re-armed"
    );
    assert_eq!(worklist(st, 0), vec![wq_addr(vf, 0) as u64]);
    st.worker_run(0).unwrap();
    assert_eq!(vf.freed_areas.get(), 2);
    assert_eq!(vf.freed_pages.get(), 3);
}

/// :3437 `if (addr && …)` + :3500 `if (!addr) return;` — the NULL
/// legs are total no-ops (no add, no schedule, no warn).
#[test]
fn null_addr_is_a_noop() {
    let _g = lock();
    let (st, vf) = fresh();
    assert!(!unsafe { vf.vfree_atomic(st, 0) }.unwrap());
    assert_eq!(worklist(st, 0), Vec::<u64>::new());
    assert_eq!(pending(vf, 0), Vec::<u64>::new());
    vf.vfree(0); // the direct path: also silent
    assert_eq!(vf.nonexistent_warn.get(), 0);
    assert_eq!(vf.freed_areas.get(), 0);
}

/// The `remove_vm_area` MISS leg (:3504-3508 `WARN(1, KERN_ERR
/// "Trying to vfree() nonexistent vm area (%p)")` + return): the
/// deferred chain still drains (the node address was live for the
/// linkage) but nothing releases and the WARN counter advances.
#[test]
fn nonexistent_area_warns_and_skips() {
    let _g = lock();
    let (st, vf) = fresh();
    let bogus = make_unregistered();
    assert!(unsafe { vf.vfree_atomic(st, bogus) }.unwrap());
    assert_eq!(st.worker_run(0).unwrap(), 1);
    assert_eq!(vf.nonexistent_warn.get(), 1, "the :3504 WARN fired once");
    assert_eq!(vf.freed_areas.get(), 0);
    assert_eq!(vf.freed_pages.get(), 0);
    assert_eq!(pending(vf, 0), Vec::<u64>::new());
}

/// The per-cpu instances are independent (DEFINE_PER_CPU): each cpu's
/// llist + embedded work + pool queue only its own frees, and only
/// that cpu's worker drains it.
#[test]
fn percpu_instances_are_isolated() {
    let _g = lock();
    let (st, vf) = fresh();
    let a0 = make_area(vf, 1);
    let a1 = make_area(vf, 2);
    st.set_current_cpu(0);
    unsafe { vf.vfree_atomic(st, a0) }.unwrap();
    st.set_current_cpu(1);
    unsafe { vf.vfree_atomic(st, a1) }.unwrap();
    assert_eq!(pending(vf, 0), vec![a0]);
    assert_eq!(pending(vf, 1), vec![a1]);
    assert_eq!(worklist(st, 0), vec![wq_addr(vf, 0) as u64]);
    assert_eq!(worklist(st, 1), vec![wq_addr(vf, 1) as u64]);
    // Only cpu 1's worker runs: only cpu 1's chain drains.
    assert_eq!(st.worker_run(1).unwrap(), 1);
    assert_eq!(vf.freed_areas.get(), 1);
    assert_eq!(pending(vf, 1), Vec::<u64>::new());
    assert_eq!(pending(vf, 0), vec![a0], "cpu 0's areas untouched");
}

/// THE ROW GATE "completion before teardown": `flush_work` on the
/// pending per-cpu wq runs the queued `delayed_vfree_work` (target
/// first, then the `wq_barrier` completing the caller-frame barrier,
/// workqueue.c:4356/:3974/:4412) — when flush_work returns, every
/// deferred address is already released.
#[test]
fn flush_completes_before_teardown() {
    let _g = lock();
    let (st, vf) = fresh();
    // Not pending → the pin's flush_work false leg (:4425
    // `!start_flush_work`).
    assert!(!unsafe { st.flush_work(wq_addr(vf, 0)) }.unwrap());
    let a1 = make_area(vf, 2);
    let a2 = make_area(vf, 3);
    unsafe { vf.vfree_atomic(st, a1) }.unwrap();
    unsafe { vf.vfree_atomic(st, a2) }.unwrap();
    assert!(
        unsafe { st.flush_work(wq_addr(vf, 0)) }.unwrap(),
        "a pending vfree work flushes"
    );
    // Completion: the return point has seen the barrier, and the
    // barrier runs AFTER the target — all areas are already freed.
    assert_eq!(vf.freed_areas.get(), 2);
    assert_eq!(vf.freed_pages.get(), 5);
    assert_eq!(pending(vf, 0), Vec::<u64>::new());
    assert_eq!(worklist(st, 0), Vec::<u64>::new(), "barrier self-drained");
    assert!(!vf.percpu[0].wq.work_pending());
}

/// `cancel_work_sync` (:4562) removes only the WORK — the deferred
/// addresses stay on the llist, and because the :3437 first-adder
/// gate tests the ADD-time list emptiness, later `vfree_atomic` adds
/// do NOT re-queue: the areas accumulate until the work is queued
/// again explicitly (the pin's stuck-list semantics).
#[test]
fn cancel_work_sync_leaves_areas_pending() {
    let _g = lock();
    let (st, vf) = fresh();
    let a1 = make_area(vf, 1);
    let a2 = make_area(vf, 2);
    unsafe { vf.vfree_atomic(st, a1) }.unwrap();
    unsafe { vf.vfree_atomic(st, a2) }.unwrap();
    assert!(unsafe { st.cancel_work_sync(wq_addr(vf, 0)) }.unwrap());
    // The work left the queue; the AREAS did not.
    assert_eq!(worklist(st, 0), Vec::<u64>::new());
    assert_eq!(pending(vf, 0), vec![a2, a1]);
    assert_eq!(vf.freed_areas.get(), 0);
    assert_eq!(vf.nonexistent_warn.get(), 0, "nothing was vfree'd");
    assert!(!unsafe { st.cancel_work_sync(wq_addr(vf, 0)) }.unwrap());
    // The :3437 gate is the ADD-time `!first` — the still-non-empty
    // list means a NEW add does NOT re-queue (the pin's stuck-list
    // semantics: a cancelled vfree work is not self-healing; the
    // areas accumulate).
    let a3 = make_area(vf, 4);
    assert!(!unsafe { vf.vfree_atomic(st, a3) }.unwrap());
    assert_eq!(worklist(st, 0), Vec::<u64>::new(), "no re-queue happened");
    assert_eq!(st.worker_run(0).unwrap(), 0);
    assert_eq!(vf.freed_areas.get(), 0);
    // An explicit `schedule_work`-equivalent (queue_work(
    // system_percpu_wq, &p->wq) — workqueue.h:759-761) now rides the
    // stale areas along on the next drain.
    unsafe { st.queue_work(wq_addr(vf, 0)) }.unwrap();
    st.worker_run(0).unwrap();
    assert_eq!(
        vf.freed_areas.get(),
        3,
        "the cancelled round's areas survived to the next drain"
    );
    assert_eq!(vf.freed_pages.get(), 7, "1+2+4");
    assert_eq!(pending(vf, 0), Vec::<u64>::new());
}

/// The vbq loop's init legs (:5549-5551): `INIT_WORK(&p->wq,
/// delayed_vfree_work)` stored the executor on EVERY possible cpu and
/// `init_llist_head` left each list empty.
#[test]
fn vbq_init_stores_the_executor_per_cpu() {
    let _g = lock();
    // Function addresses can differ across codegen sites. Compare
    // against the exact pointer supplied to vbq_init.
    let vf = Box::leak(Box::new(VfreeDeferredState::<N, A>::new()));
    let handler = delayed_vfree_work as *const () as u64;
    vf.vbq_init(handler);
    for cpu in 0..N {
        assert_eq!(vf.percpu[cpu].wq.func, handler);
        assert_eq!(pending(vf, cpu), Vec::<u64>::new());
    }
    assert!(vf.vbq_inited);
}

#[test]
fn rejected_first_add_can_retry() {
    let _g = lock();
    let (st, vf) = fresh();
    let addr = make_area(vf, 1);
    // SAFETY: the leaked aligned area is exclusively owned until drain.
    let result = st
        .with_pool_lock(1, || unsafe { vf.vfree_atomic(st, addr) })
        .unwrap();
    assert_eq!(result, Err(workqueue::WorkqueueError::LockDiscipline));
    assert!(pending(vf, 0).is_empty());
    assert!(unsafe { vf.vfree_atomic(st, addr) }.unwrap());
    assert_eq!(st.worker_run(0), Ok(1));
    assert_eq!(vf.freed_pages.get(), 1);
}
