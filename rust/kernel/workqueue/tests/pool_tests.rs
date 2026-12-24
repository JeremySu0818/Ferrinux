// SPDX-License-Identifier: GPL-2.0-only
//! The `workers`-row substrate tests — queueing, execution order, the
//! PENDING-clear-before-func discipline, cancellation, the
//! disable/enable gate, the flush completion and the max_active
//! throttle. Expected values HAND-DERIVED from the frozen baseline
//! (v7.3.9 `d88db0afbbce`, kernel/workqueue.c: queue_work_on :2501,
//! __queue_work :2331-2431, insert_work :2276, worker_thread
//! :3515-3560, process_one_work :3295-3453, try_to_grab_pending
//! :2136-2230, __cancel_work :4543, enable_work :4703,
//! insert_wq_barrier :3974, __flush_work :4412, pwq_tryinc_nr_active
//! :1780; the work_data layout workqueue.h:26-110).

use std::sync::atomic::{AtomicPtr, AtomicU64, Ordering};

use workqueue::pool::{PWQ_STAT_COMPLETED, PWQ_STAT_STARTED, WORKER_IDLE};
use workqueue::*;

const N: usize = 4; // nr_cpu_ids (the golden -smp 4)

/// A heap (PINNED) substrate — the module's pinning contract.
fn fresh() -> &'static WorkqueueState<N> {
    let owner = Box::leak(Box::new(Box::pin(WorkqueueState::<N>::new_system_percpu())));
    owner.as_ref().init_pinned();
    let st = owner.as_ref().get_ref();
    st
}

/// The tests share the model's global exec scaffolding, so they run
/// serialized under this lock.
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
fn lock() -> std::sync::MutexGuard<'static, ()> {
    TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// The execution log (test scaffolding — the C oracle's exec echo).
static LOG: std::sync::Mutex<Vec<(u64, u64)>> = std::sync::Mutex::new(Vec::new());
/// The state handle for the re-queue-during-exec func.
static STATE: AtomicPtr<WorkqueueState<N>> = AtomicPtr::new(core::ptr::null_mut());
/// The re-queue-during-exec one-shot flag + the queue_work return.
static REQUEUE_ARMED: AtomicU64 = AtomicU64::new(0);
static REQUEUE_RET: AtomicU64 = AtomicU64::new(u64::MAX);

const TAG_A: u64 = 0xA;
const TAG_B: u64 = 0xB;
const TAG_RE: u64 = 0x5E; // requeue-once

extern "C" fn exec_a(w: *mut Work) {
    LOG.lock().unwrap().push((TAG_A, w as *mut _ as u64));
}
extern "C" fn exec_b(w: *mut Work) {
    LOG.lock().unwrap().push((TAG_B, w as *mut _ as u64));
}
/// The func: the FIRST exec re-queues its own work (the pin allows
/// it: process_one_work :3338 clears PENDING BEFORE :3360's call),
/// recording the queue_work() return; the second exec just logs.
extern "C" fn exec_requeue(w: *mut Work) {
    LOG.lock().unwrap().push((TAG_RE, w as *mut _ as u64));
    if REQUEUE_ARMED.swap(0, Ordering::SeqCst) == 1 {
        let st = STATE.load(Ordering::SeqCst);
        // SAFETY: the single-threaded test discipline — the raw
        // handle is the substrate itself (the kernel's global-state
        // model; process_one_work holds no live borrow across the
        // call).
        let ret = unsafe { (*st).queue_work(w) }.unwrap();
        REQUEUE_RET.store(ret as u64, Ordering::SeqCst);
    }
}

/// A fresh, INIT_WORK'd work on a leaked, pinned heap slot (its
/// address is stable — the C's embedding).
fn work_slot(func: u64) -> &'static mut Work {
    let w = Box::leak(Box::new(Work::new()));
    w.init_work(func);
    w
}

fn data_of(w: &Work) -> u64 {
    w.data.load(Ordering::Relaxed)
}

/// The worklist contents of pool `p` (work addresses, FIFO order).
fn worklist(st: &WorkqueueState<N>, p: usize) -> Vec<u64> {
    let mut out = Vec::new();
    st.foreach_worklist(p, &mut |a| out.push(a));
    out
}

fn inactive(st: &WorkqueueState<N>, p: usize) -> Vec<u64> {
    let mut out = Vec::new();
    st.foreach_inactive(p, &mut |a| out.push(a));
    out
}

fn clear_log() {
    LOG.lock().unwrap().clear();
}

fn log_tags() -> Vec<(u64, u64)> {
    LOG.lock().unwrap().clone()
}

/// The pwq address of pwq `i` (the data-word operand, derived through
/// the state's array — mirrors the crate's `pwq_addr`).
fn pwq_addr(st: &WorkqueueState<N>, i: usize) -> u64 {
    st.view().pwqs.as_ptr() as u64 + (i as u64) * std::mem::size_of::<PoolWorkQueue>() as u64
}

/// The once-queue gate + the data word + the pool/pwq bookkeeping
/// after one queue_work (queue_work_on :2501-2518, __queue_work
/// :2410-2424, insert_work :2286-2287, get_pwq :1701).
#[test]
fn queue_once_pends_links_and_kicks() {
    let _g = lock();
    let st = fresh();
    let w = work_slot(exec_a as *const () as u64);
    let wa = w as *mut Work as u64;
    // SAFETY: `w` is a leaked live Work (the test contract).
    let q = unsafe { st.queue_work(w) }.unwrap();
    assert!(q, "the first queue_work returns true");
    // data = pwq | PENDING | PWQ (color 0 → no color flags).
    assert_eq!(
        data_of(w),
        pwq_addr(st, 0) | WORK_STRUCT_PENDING | WORK_STRUCT_PWQ
    );
    assert!(w.work_pending());
    assert_eq!(worklist(st, 0), vec![wa]);
    assert_eq!(worklist(st, 1), vec![]);
    // pwq: nr_active 1, nr_in_flight[0] 1, refcnt 1+1 (get_pwq).
    assert_eq!(st.view().pwqs[0].nr_active, 1);
    assert_eq!(st.view().pwqs[0].nr_in_flight[0], 1);
    assert_eq!(st.view().pwqs[0].refcnt, 2);
    assert_eq!(
        st.view().pwqs[0].nr_in_flight.iter().skip(1).sum::<i32>(),
        0
    );
    // kick_pool_pick :1275-1301: need_more_worker && the idle worker
    // → last_woken + (model) wake_pending.
    assert_eq!(st.view().pools[0].last_woken_worker, 0);
    assert!(st.view().workers[0].wake_pending);
    // WORK_CPU_UNBOUND resolved to current_cpu 0 (the cpu_pwq leg).
    assert_eq!(st.view().current_cpu, 0);

    // The second queue: test_and_set_bit(PENDING) :2508 → true →
    // NO queue (ret false), no double-link.
    let q2 = unsafe { st.queue_work(w) }.unwrap();
    assert!(!q2, "a pending work is not re-queued");
    assert_eq!(worklist(st, 0), vec![wa]);
    assert_eq!(st.view().pwqs[0].nr_in_flight[0], 1);
    assert_eq!(st.view().pwqs[0].refcnt, 2);
}

/// The FIFO drain: both queued works run in queue order; the data
/// word lands on the off-queue pool id (process_one_work :3338); the
/// accounting unwinds (pwq_dec_nr_in_flight :2078, put_pwq :1710).
#[test]
fn worker_run_executes_fifo_and_unwinds() {
    let _g = lock();
    let st = fresh();
    clear_log();
    let wa = work_slot(exec_a as *const () as u64);
    let wb = work_slot(exec_b as *const () as u64);
    let addra = wa as *mut Work as u64;
    let addrb = wb as *mut Work as u64;
    unsafe { st.queue_work(wa) }.unwrap();
    unsafe { st.queue_work(wb) }.unwrap();
    let n = st.worker_run(0).unwrap();
    assert_eq!(n, 2);
    // list_add_tail order = FIFO (insert_work :2287,
    // process_scheduled_works :3482 head-first).
    assert_eq!(log_tags(), vec![(TAG_A, addra), (TAG_B, addrb)]);
    // :3338 `set_work_pool_and_clear_pending(pool->id=0, 0)` → data
    // 0 (pool id 0 occupies the POOL field, no flags).
    assert_eq!(data_of(wa), 0);
    assert_eq!(data_of(wb), 0);
    assert!(!wa.work_pending());
    assert_eq!(worklist(st, 0), Vec::<u64>::new());
    // The accounting unwound: nr_active/nr_in_flight to 0, refcnt to
    // its persistent 1, stats 2/2.
    assert_eq!(st.view().pwqs[0].nr_active, 0);
    assert_eq!(st.view().pwqs[0].nr_in_flight[0], 0);
    assert_eq!(st.view().pwqs[0].refcnt, 1);
    assert_eq!(st.view().pwqs[0].stats[PWQ_STAT_STARTED], 2);
    assert_eq!(st.view().pwqs[0].stats[PWQ_STAT_COMPLETED], 2);
    // The worker is back idle (worker_thread :3551).
    assert!(st.view().workers[0].flags & WORKER_IDLE != 0);
    assert_eq!(st.view().pools[0].nr_idle, 1);
    assert_eq!(st.view().pools[0].nr_running, 0);
    assert!(!st.view().workers[0].wake_pending);
    // An empty pool drains 0.
    assert_eq!(st.worker_run(0).unwrap(), 0);
}

/// THE distinguishing discipline: a work re-queued from inside its
/// own func (PENDING was cleared at :3338 BEFORE :3360) succeeds and
/// runs a second time.
#[test]
fn requeue_during_exec_is_accepted() {
    let _g = lock();
    let st = fresh();
    clear_log();
    STATE.store(st as *const _ as *mut WorkqueueState<N>, Ordering::SeqCst);
    REQUEUE_ARMED.store(1, Ordering::SeqCst);
    REQUEUE_RET.store(u64::MAX, Ordering::SeqCst);
    let w = work_slot(exec_requeue as *const () as u64);
    unsafe { st.queue_work(w) }.unwrap();
    let n = st.worker_run(0).unwrap();
    // Two executions (the re-queued second pass ran in the SAME
    // worker_run via the keep_working loop :3540-3549).
    assert_eq!(n, 2);
    assert_eq!(
        REQUEUE_RET.load(Ordering::SeqCst),
        1,
        "queue_work from the func returned true"
    );
    assert_eq!(log_tags().len(), 2);
    assert_eq!(worklist(st, 0), Vec::<u64>::new());
    assert_eq!(data_of(w), 0);
    assert_eq!(st.view().pwqs[0].nr_active, 0);
    assert_eq!(st.view().pwqs[0].refcnt, 1);
}

/// cancel_work on a PENDING work: the steal legs (try_to_grab_pending
/// :2192 list_del_init + :2197 keep_pending + pwq_dec_nr_in_flight),
/// then __cancel_work's :4557 clear — the data word keeps the pool id
/// off-queue; returns true. A second cancel returns false. Re-queue
/// re-opens (the entry was del_INIT'd).
#[test]
fn cancel_work_dequeues_returns_and_reopens() {
    let _g = lock();
    let st = fresh();
    clear_log();
    let w = work_slot(exec_a as *const () as u64);
    unsafe { st.queue_work(w) }.unwrap();
    let ret = unsafe { st.cancel_work(w) }.unwrap();
    assert!(ret, "was pending → true");
    assert_eq!(worklist(st, 0), Vec::<u64>::new());
    assert_eq!(data_of(w), 0, "offq pool id 0, PENDING cleared");
    assert!(!w.work_pending());
    assert_eq!(st.view().pwqs[0].nr_active, 0);
    assert_eq!(st.view().pwqs[0].nr_in_flight[0], 0);
    assert_eq!(
        st.view().pwqs[0].refcnt,
        1,
        "the steal leg put the queue's pwq ref"
    );
    // The entry was del_INIT'd (self-linked) — re-queue works.
    let q = unsafe { st.queue_work(w) }.unwrap();
    assert!(q);
    assert_eq!(worklist(st, 0).len(), 1);
    // cancel after execution: not pending → false, nothing ran.
    st.worker_run(0).unwrap();
    let ret2 = unsafe { st.cancel_work(w) }.unwrap();
    assert!(!ret2, "already executed → false");
    assert_eq!(log_tags().len(), 1);
}

/// cancel_work_sync (the completion-before-teardown leg): true on a
/// pending work; the DISABLE/enable round-trip leaves disable 0; the
/// post-exec cancel returns false; a never-queued work is false.
#[test]
fn cancel_work_sync_legs() {
    let _g = lock();
    let st = fresh();
    clear_log();
    // Never queued: grab leg 0 → false.
    let fresh_w = work_slot(exec_a as *const () as u64);
    assert!(!unsafe { st.cancel_work_sync(fresh_w) }.unwrap());
    // Pending: true + dequeued + disable round-tripped to 0.
    let w = work_slot(exec_a as *const () as u64);
    unsafe { st.queue_work(w) }.unwrap();
    assert!(unsafe { st.cancel_work_sync(w) }.unwrap());
    assert_eq!(worklist(st, 0), Vec::<u64>::new());
    assert_eq!(data_of(w), 0, "pool id 0, disable 0 (enable_work ran)");
    let offqd = work_offqd_unpack(data_of(w)).unwrap();
    assert_eq!(offqd.disable, 0);
    assert_eq!(offqd.pool_id, 0);
    // Not executed (the cancel removed it before any worker ran).
    assert_eq!(log_tags(), Vec::<(u64, u64)>::new());
    // Second sync: false (already gone).
    assert!(!unsafe { st.cancel_work_sync(w) }.unwrap());
}

/// The disable/enable gate: a disabled (offq disable_cnt>0) work's
/// queue_work rolls PENDING back through clear_pending_if_disabled
/// (:2472-2489) returning false and NOT queueing; enable_work
/// (:4703) reopens.
#[test]
fn disable_gate_and_enable() {
    let _g = lock();
    let st = fresh();
    clear_log();
    let w = work_slot(exec_a as *const () as u64);
    unsafe { st.queue_work(w) }.unwrap();
    // disable while pending: the steal + disable_cnt 1.
    assert!(unsafe { st.disable_work(w) }.unwrap());
    let offqd = work_offqd_unpack(data_of(w)).unwrap();
    assert_eq!(offqd.disable, 1);
    assert_eq!(offqd.pool_id, 0);
    assert_eq!(
        data_of(w),
        (1u64 << WORK_OFFQ_DISABLE_SHIFT),
        "pool id 0 + disable 1"
    );
    // queue_work on the disabled work: PENDING set → rolled back.
    let q = unsafe { st.queue_work(w) }.unwrap();
    assert!(!q, "the disabled gate suppressed the queue");
    assert_eq!(
        data_of(w),
        (1u64 << WORK_OFFQ_DISABLE_SHIFT),
        "PENDING rolled back"
    );
    assert_eq!(worklist(st, 0), Vec::<u64>::new());
    // enable → the gate opens.
    assert!(unsafe { st.enable_work(w) }.unwrap(), "disable hit 0");
    assert_eq!(data_of(w), 0);
    assert!(unsafe { st.queue_work(w) }.unwrap());
    assert_eq!(worklist(st, 0).len(), 1);
    st.worker_run(0).unwrap();
    assert_eq!(log_tags().len(), 1);
}

/// flush_work on a PENDING work (the completion-before-teardown
/// mechanism): the barrier (insert_wq_barrier :3974, LINKED target,
/// same color, INACTIVE) is queued behind the target and completes
/// itself via wq_barrier_func (:3944) when the worker reaches it;
/// returns true, target executed, queue drained. On a not-pending
/// work the already_gone leg (:4364) returns false.
#[test]
fn flush_work_barrier_completion() {
    let _g = lock();
    let st = fresh();
    clear_log();
    // not pending → false.
    let w0 = work_slot(exec_a as *const () as u64);
    assert!(!unsafe { st.flush_work(w0) }.unwrap());
    // pending → the rendezvous runs target then barrier.
    let w = work_slot(exec_a as *const () as u64);
    unsafe { st.queue_work(w) }.unwrap();
    assert!(
        unsafe { st.flush_work(w) }.unwrap(),
        "a pending work flushes"
    );
    assert_eq!(log_tags(), vec![(TAG_A, w as *mut Work as u64)]);
    assert_eq!(
        worklist(st, 0),
        Vec::<u64>::new(),
        "the barrier self-drained"
    );
    assert_eq!(data_of(w), 0);
    // Accounting unwound (the barrier's own in_flight++/-- leg
    // balanced through pwq_dec_nr_in_flight :2080 for the INACTIVE
    // barrier — no nr_active touch).
    assert_eq!(st.view().pwqs[0].nr_active, 0);
    assert_eq!(st.view().pwqs[0].nr_in_flight[0], 0);
    assert_eq!(st.view().pwqs[0].refcnt, 1);
}

/// max_active throttling (system_percpu_wq: WQ_DFL_ACTIVE 1024 —
/// model-pinned to 1 for the leg): the second work is INACTIVE-queued
/// on pwq->inactive_works (:2425-2427); the first completion's
/// pwq_dec_nr_active → pwq_activate_first_inactive (:1863) moves it
/// to the pool list and it runs in the same drain.
#[test]
fn max_active_throttle_and_activate() {
    let _g = lock();
    let st = fresh();
    clear_log();
    st.set_max_active(1);
    let wa = work_slot(exec_a as *const () as u64);
    let wb = work_slot(exec_b as *const () as u64);
    let addrb = wb as *mut Work as u64;
    unsafe { st.queue_work(wa) }.unwrap();
    unsafe { st.queue_work(wb) }.unwrap();
    // wb throttled: INACTIVE, on the pwq list, NOT the pool list.
    assert_eq!(data_of(wb) & WORK_STRUCT_INACTIVE, WORK_STRUCT_INACTIVE);
    assert_eq!(data_of(wb) & WORK_STRUCT_PWQ, WORK_STRUCT_PWQ);
    assert_eq!(inactive(st, 0), vec![addrb]);
    assert_eq!(worklist(st, 0).len(), 1);
    assert_eq!(st.view().pwqs[0].nr_active, 1);
    // drain: a runs; its completion activates b; keep_working runs
    // b in the same worker_run.
    let n = st.worker_run(0).unwrap();
    assert_eq!(n, 2);
    assert_eq!(log_tags().len(), 2);
    assert_eq!(inactive(st, 0), Vec::<u64>::new());
    assert_eq!(
        data_of(wb) & WORK_STRUCT_INACTIVE,
        0,
        "the activate leg cleared it"
    );
    assert_eq!(st.view().pwqs[0].nr_active, 0);
}

/// WORK_CPU_UNBOUND resolves to the CURRENT cpu (the per-cpu wq leg
/// :2361-2366): the work lands on the current cpu's pool.
#[test]
fn current_cpu_routes_the_pool() {
    let _g = lock();
    let st = fresh();
    clear_log();
    st.set_current_cpu(2);
    let w = work_slot(exec_a as *const () as u64);
    let wa = w as *mut Work as u64;
    unsafe { st.queue_work(w) }.unwrap();
    assert_eq!(worklist(st, 2), vec![wa]);
    assert_eq!(worklist(st, 0), Vec::<u64>::new());
    // data points at pwq 2.
    assert_eq!(data_of(w) & WORK_STRUCT_PWQ_MASK, pwq_addr(st, 2));
    // The pool-2 worker executes it (worker_run pins the executing
    // cpu to the pool — the :3317-3318 WARN-leg identity).
    assert_eq!(st.worker_run(2).unwrap(), 1);
    assert_eq!(st.view().current_cpu, 2, "the saved cpu (2) restored");
    assert_eq!(log_tags(), vec![(TAG_A, wa)]);
}

/// Re-queue after execution lands on the newly-requested cpu's pool
/// (queue_work_on's explicit cpu; the data word re-points to pwq 1).
#[test]
fn requeue_after_exec_to_other_cpu() {
    let _g = lock();
    let st = fresh();
    clear_log();
    let w = work_slot(exec_a as *const () as u64);
    st.set_current_cpu(0);
    unsafe { st.queue_work(w) }.unwrap();
    st.worker_run(0).unwrap();
    unsafe { st.queue_work_on(1, w) }.unwrap();
    assert_eq!(worklist(st, 1), vec![w as *mut Work as u64]);
    assert_eq!(data_of(w) & WORK_STRUCT_PWQ_MASK, pwq_addr(st, 1));
    assert_eq!(st.worker_run(1).unwrap(), 1);
    assert_eq!(log_tags().len(), 2);
}

/// The lock witness: the queue legs outside a local_irq window and a
/// second concurrent pool lock fail loud (LockDiscipline) — the smp
/// row's discipline is behavior.
#[test]
fn lock_witness_fails_loud() {
    let _g = lock();
    let st = fresh();
    let w = work_slot(exec_a as *const () as u64);
    // A foreign pool lock held across queue_work_on:
    let r = st
        .with_pool_lock(3, || unsafe { st.queue_work(w) })
        .unwrap();
    assert_eq!(r.unwrap_err(), WorkqueueError::LockDiscipline);
    assert!(!st.view().irqs_off);
    assert!(!w.work_pending());
    assert!(unsafe { st.queue_work(w) }.unwrap());
    assert_eq!(st.worker_run(0), Ok(1));
}

/// The data-word family in isolation: the NotPending guard, the
/// offqd pack/unpack round-trip and the color extraction.
#[test]
fn data_word_family() {
    let _g = lock();
    let w = Work::new();
    // `Work::new()` is the C's zero storage (the DEFINE_PER_CPU empty
    // initializer) — NOT WORK_DATA_INIT (init_work installs that).
    assert_eq!(w.data(), 0);
    assert_eq!(w.get_work_pwq_addr(), None);
    // set_work_pwq on a not-pending word → NotPending.
    assert_eq!(
        w.set_work_pwq(0x1_0000, 0).err(),
        Some(WorkDataError::NotPending)
    );
    w.test_and_set_pending();
    w.set_work_pwq(0x0000_0100_0000, WORK_STRUCT_INACTIVE)
        .unwrap();
    assert_eq!(
        w.data(),
        0x0000_0100_0000 | WORK_STRUCT_PENDING | WORK_STRUCT_PWQ | WORK_STRUCT_INACTIVE
    );
    assert_eq!(w.get_work_pwq_addr(), Some(0x0000_0100_0000));
    assert_eq!(get_work_color(w.data()), 0);
    // color 5 stamp:
    w.set_work_pwq(0x100_0000, work_color_to_flags(5)).unwrap();
    assert_eq!(get_work_color(w.data()), 5);
    // the pool-id offq word + disable field:
    w.set_work_pool_and_clear_pending(7, 3 << WORK_OFFQ_DISABLE_SHIFT)
        .unwrap();
    assert_eq!(
        w.data(),
        7u64 << WORK_OFFQ_POOL_SHIFT | (3u64 << WORK_OFFQ_DISABLE_SHIFT)
    );
    let offqd = work_offqd_unpack(w.data()).unwrap();
    assert_eq!(offqd.pool_id, 7);
    assert_eq!(offqd.disable, 3);
    assert_eq!(offqd.flags, 0);
    assert_eq!(
        work_offqd_pack_flags(&offqd),
        3u64 << WORK_OFFQ_DISABLE_SHIFT
    );
    // a PWQ-word unpack fails (the WARN_ONCE leg).
    assert!(work_offqd_unpack(WORK_STRUCT_PWQ).is_err());
    // disable/enable clamp legs:
    let mut o = WorkOffqData {
        pool_id: 0,
        disable: 0,
        flags: 0,
    };
    assert!(work_offqd_disable(&mut o));
    assert_eq!(o.disable, 1);
    o.disable = (1u64 << WORK_OFFQ_DISABLE_BITS) as u32 - 1;
    assert!(!work_offqd_disable(&mut o), "the overflow WARN leg");
    let mut e = WorkOffqData {
        pool_id: 0,
        disable: 0,
        flags: 0,
    };
    assert!(!work_offqd_enable(&mut e), "the underflow WARN leg");
}

#[test]
fn rejected_cpu_leaves_work_and_irq_reusable() {
    let _g = lock();
    let st = fresh();
    let w = work_slot(exec_a as *const () as u64);
    let original = w.data();
    // SAFETY: the work slot is live and stationary through the drain.
    assert_eq!(
        unsafe { st.queue_work_on(N, w) },
        Err(WorkqueueError::CpuOutOfRange)
    );
    assert!(!st.view().irqs_off);
    assert_eq!(w.data(), original);
    assert!(unsafe { st.queue_work_on(0, w) }.unwrap());
    assert_eq!(st.worker_run(0), Ok(1));
}

#[test]
fn self_flush_cannot_publish_a_dangling_stack_barrier() {
    extern "C" fn flush_self(work: *mut Work) {
        // SAFETY: STATE points to the pinned owner executing this work.
        let owner = unsafe { &*STATE.load(Ordering::SeqCst) };
        assert_eq!(
            unsafe { owner.flush_work(work) },
            Err(WorkqueueError::FlushStuck)
        );
    }
    let _g = lock();
    let st = fresh();
    STATE.store(core::ptr::from_ref(st).cast_mut(), Ordering::SeqCst);
    let w = work_slot(flush_self as *const () as u64);
    // SAFETY: the work and callback state are pinned for both runs.
    for _ in 0..2 {
        assert!(unsafe { st.queue_work(w) }.unwrap());
        assert_eq!(st.worker_run(0), Ok(1));
        assert_eq!(st.view().pwqs[0].nr_in_flight[0], 0);
        assert!(!st.view().irqs_off);
    }
}

#[test]
fn worker_desc_copies_up_to_31_bytes_with_nul() {
    let _g = lock();
    assert_eq!(workqueue::pool::WORKER_DESC_LEN, 32);
    assert_eq!(workqueue::pool::WQ_NAME_LEN, 32);

    let st = fresh();
    let w = work_slot(exec_a as *const () as u64);

    let long_name = b"events_long_workqueue_name_31ch";
    assert_eq!(long_name.len(), 31);
    st.set_wq_name(long_name);
    // SAFETY: the work slot is live and stationary through the drain.
    assert!(unsafe { st.queue_work(w) }.unwrap());
    assert_eq!(st.worker_run(0), Ok(1));
    assert_eq!(&st.view().workers[0].desc[..31], long_name);
    assert_eq!(st.view().workers[0].desc[31], 0);

    let overlong_name = b"events_overlong_workqueue_name_35ch";
    assert_eq!(overlong_name.len(), 35);
    st.set_wq_name(overlong_name);
    assert!(unsafe { st.queue_work(w) }.unwrap());
    assert_eq!(st.worker_run(0), Ok(1));
    assert_eq!(&st.view().workers[0].desc[..31], &overlong_name[..31]);
    assert_eq!(st.view().workers[0].desc[31], 0);

    st.set_wq_name(b"events\0ignored");
    assert!(unsafe { st.queue_work(w) }.unwrap());
    assert_eq!(st.worker_run(0), Ok(1));
    assert_eq!(&st.view().workers[0].desc[..6], b"events");
    assert!(st.view().workers[0].desc[6..].iter().all(|&b| b == 0));
}
