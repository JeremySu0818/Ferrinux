// SPDX-License-Identifier: GPL-2.0-only
//! M-B.18f.4b-era + the `workers` row: the work_struct layout, the
//! INIT_WORK init subset and the queue/exec/cancel/flush machinery —
//! the Ferrinux in-tree Rust mirror of the baseline workqueue
//! (design `docs/design/percpu-slice.md` §7.3 f.4 —
//! include/linux/workqueue_types.h:16-23 + include/linux/workqueue.h;
//! the vfree_deferred wq `INIT_WORK(&p->wq, delayed_vfree_work)`
//! vmalloc.c:5551; the queue chain kernel/workqueue.c:queue_work_on
//! :2501 / __queue_work :2331 / insert_work :2276 /
//! process_one_work :3295 / try_to_grab_pending :2136 /
//! __cancel_work :4543 / insert_wq_barrier :3974 — the `workers`
//! register row).
//!
//! The defconfig reduction (all pinned to the baseline config):
//! - CONFIG_LOCKDEP off → `struct work_struct` has NO lockdep_map
//!   (workqueue_types.h:16-23 — 32 bytes) and `__INIT_WORK_KEY` takes
//!   the #else leg (workqueue.h:293-300 — no lockdep_init_map).
//! - CONFIG_DEBUG_OBJECTS_WORK off → `__init_work` is the header
//!   no-op (workqueue.h:270), WORK_STRUCT_STATIC = 0 (workqueue.h:84)
//!   and WORK_STRUCT_FLAG_BITS = 4 (PENDING/INACTIVE/PWQ/LINKED —
//!   workqueue.h:27-34; no STATIC bit).
//!
//! The `pool` module carries the worker-pool machinery (the
//! system_percpu_wq substrate: `WorkqueueState`, the per-cpu
//! pool/pwq/worker web, the queue_work_on → insert_work queueing, the
//! assign_work/process_scheduled_works/process_one_work execution,
//! try_to_grab_pending/cancel_work/cancel_work_sync/enable_work and
//! flush_work with the insert_wq_barrier completion).

#![no_std]
#![allow(non_snake_case)]

pub mod pool;

use core::sync::atomic::{AtomicU64, Ordering};

pub use pool::{PoolWorkQueue, Worker, WorkerPool, WorkqueueState, WorkqueueStruct};

// ---------------------------------------------------------------------------
// The completion + the flush barrier + the substrate error type (the
// workers row).
// ---------------------------------------------------------------------------

/// `struct completion` (kernel/compilation model) — the core `done`
/// count (complete()/wait_for_completion() legs; the wait_queue
/// list is the scheduler slice — the model's wait leg is the
/// pool-worker rendezvous documented on
/// [`pool::WorkqueueState::flush_work`]).
#[derive(Clone, Debug)]
pub struct Completion {
    /// `struct completion.done` (the `u32` done count).
    done: core::cell::Cell<u32>,
}

impl Completion {
    /// `DECLARE_COMPLETION_ONSTACK`/`init_completion` zero state.
    pub const fn new() -> Self {
        Self {
            done: core::cell::Cell::new(0),
        }
    }
    /// `complete()` (kernel/locking/completion.c): `++done` + the
    /// (scheduler-slice) wakeup leg.
    pub fn complete(&self) {
        self.done.set(self.done.get() + 1);
    }
    /// `completion_done()`-style predicate (the
    /// `try_wait_for_completion` test leg).
    pub fn done(&self) -> bool {
        self.done.get() > 0
    }
}

impl Default for Completion {
    fn default() -> Self {
        Self::new()
    }
}

/// `struct wq_barrier` (workqueue.c:3938-3942): the barrier work +
/// its embedded completion + the informational `task`. `work` MUST
/// stay the first field (the `wq_barrier_func` container_of,
/// :3946).
#[repr(C)]
#[derive(Debug)]
pub struct WqBarrier {
    /// `work` (:3939) — the `wq_barrier_func` work item.
    pub work: Work,
    /// `done` (:3940) — completed by `wq_barrier_func` when the
    /// worker reaches it (the flush completion).
    pub done: Completion,
    /// `task` (:3941 — "purely informational"; the model flusher
    /// has no task).
    pub task: usize,
}

impl WqBarrier {
    /// The `INIT_WORK_ONSTACK` pre-state (`Work::new()` —
    /// `insert_wq_barrier` runs the full `init_work` at insertion,
    /// mirroring the pin's on-stack init leg).
    pub const fn new() -> Self {
        Self {
            work: Work::new(),
            done: Completion::new(),
            task: usize::MAX,
        }
    }
}

/// The substrate's fail-loud outcomes (the pin's WARN/BUG legs and
/// the recorded out-of-slice reductions).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkqueueError {
    /// `clear_pending_if_disabled`/unpack legs handed a PWQ-word.
    WorkData(WorkDataError),
    /// A pwq address outside the substrate's table.
    ForeignPwq(u64),
    /// `__queue_work` :2407 `WARN_ON(!list_empty(&work->entry))`.
    AlreadyLinked,
    /// The pin's `WARN_ONCE` pwq-refcnt legs / the
    /// kthread-release punting (out of slice).
    PwqRefcntZero,
    /// `put_pwq` reaching 0 (destroy_workqueue out of slice).
    PwqReleasedUnsupported,
    /// `is_percpu_pool`-false legs (unbound pools out of slice).
    UnboundUnsupported,
    /// `WORK_CANCEL_DELAYED` (the timer family, timers slice).
    DelayedUnsupported,
    /// `__WQ_ORDERED` steer legs (ordered wqs out of slice).
    OrderedUnsupported,
    /// `POOL_BH` legs (`kick_bh_pool`/BH flush spin — out of slice).
    BhPoolUnsupported,
    /// The mayday cursor leg (rescuer machinery out of slice).
    RescuerUnsupported,
    /// `find_worker_executing_work` found nothing (a match leg).
    NotBusy,
    /// `process_one_work` :3299: assigned work without a pwq.
    PwqNone,
    /// `__pwq_activate_work` :1750 `WARN_ON_ONCE(!INACTIVE)`.
    InactiveMissing,
    /// `try_to_grab_pending`'s transient `-EAGAIN` reaching the
    /// model's serialized grab (recorded model failure semantics).
    GrabStuck,
    /// `work_offqd_disable` overflow (`WARN_ONCE` leg).
    DisableOverflow,
    /// `work_offqd_enable` underflow (`WARN_ONCE` leg).
    DisableUnderflow,
    /// `pwq_dec_nr_in_flight` :2091 with an armed flush_color
    /// (flush_workqueue out of slice).
    FlushColorArmed,
    /// The `flush_work` rendezvous made no progress.
    FlushStuck,
    /// `worker_thread`'s `WORKER_DIE` leg (worker lifecycle
    /// reduction).
    WorkerDying,
    /// `worker_thread` :3536's `manage_workers` leg is worker
    /// CREATION (scheduler slice) — the model continues with the
    /// awake worker alone (the pin's `manage_workers() == false`
    /// continuation; no error variant is produced).
    #[allow(dead_code)]
    NoIdleWorker,
    /// `worker_thread` :3538 `WARN_ON_ONCE(!list_empty
    /// (&worker->scheduled))`.
    ScheduledNotEmpty,
    /// `worker_leave_idle` on a non-idle worker (`WARN_ONCE` leg).
    NotIdle,
    /// `worker_enter_idle` on an already-idle worker (`WARN_ONCE`).
    AlreadyIdle,
    /// `process_one_work` :3317-3318 cpu/pool mismatch.
    CpuMismatch,
    /// A cpu index outside `nr_cpu_ids`.
    CpuOutOfRange,
    /// The pool-lock/irq witness violated (the smp row's discipline;
    /// a lock-ordering bug in the mirror).
    LockDiscipline,
    /// The substrate was used before `init_pinned` (the self-link
    /// pinning contract).
    NotPinned,
}

impl From<WorkDataError> for WorkqueueError {
    fn from(e: WorkDataError) -> Self {
        WorkqueueError::WorkData(e)
    }
}

// ---------------------------------------------------------------------------
// The work_data bit layout (workqueue.h:26-107 — the !CONFIG_DEBUG_
// OBJECTS_WORK legs; x86_64: BITS_PER_LONG = 64).
// ---------------------------------------------------------------------------

/// `WORK_STRUCT_COLOR_SHIFT` (workqueue.h:38) = WORK_STRUCT_FLAG_BITS
/// (:35, = 4: PENDING_BIT 0 / INACTIVE_BIT 1 / PWQ_BIT 2 / LINKED_BIT
/// 3 — the STATIC bit is DEBUG_OBJECTS-only).
pub const WORK_STRUCT_COLOR_SHIFT: u32 = 4;
/// `WORK_STRUCT_COLOR_BITS` (workqueue.h:39): 4.
pub const WORK_STRUCT_COLOR_BITS: u32 = 4;
/// `WORK_OFFQ_FLAG_SHIFT` (workqueue.h:61) = WORK_STRUCT_FLAG_BITS.
pub const WORK_OFFQ_FLAG_SHIFT: u32 = WORK_STRUCT_COLOR_SHIFT;
/// `WORK_OFFQ_FLAG_BITS` (workqueue.h:63-65): OFFQ_FLAG_END(=BH+1) -
/// OFFQ_FLAG_SHIFT = 1 (the single BH bit).
pub const WORK_OFFQ_FLAG_BITS: u32 = 1;
/// `WORK_OFFQ_DISABLE_SHIFT` (workqueue.h:67): FLAG_SHIFT + FLAG_BITS.
pub const WORK_OFFQ_DISABLE_SHIFT: u32 = WORK_OFFQ_FLAG_SHIFT + WORK_OFFQ_FLAG_BITS;
/// `WORK_OFFQ_DISABLE_BITS` (workqueue.h:68): 16.
pub const WORK_OFFQ_DISABLE_BITS: u32 = 16;
/// `WORK_OFFQ_POOL_SHIFT` (workqueue.h:76): DISABLE_SHIFT +
/// DISABLE_BITS = 5 + 16 = 21.
pub const WORK_OFFQ_POOL_SHIFT: u32 = WORK_OFFQ_DISABLE_SHIFT + WORK_OFFQ_DISABLE_BITS;
/// `WORK_OFFQ_POOL_BITS` (workqueue.h:77-78): WORK_OFFQ_LEFT =
/// 64 - 21 = 43 > 31 → 31.
pub const WORK_OFFQ_POOL_BITS: u32 = 31;
/// `WORK_OFFQ_POOL_NONE` (workqueue.h:106): (1 << 31) - 1.
pub const WORK_OFFQ_POOL_NONE: u64 = (1u64 << WORK_OFFQ_POOL_BITS) - 1;
/// `WORK_STRUCT_NO_POOL` (workqueue.h:107): POOL_NONE << POOL_SHIFT =
/// 0xFFFFFE00000.
pub const WORK_STRUCT_NO_POOL: u64 = WORK_OFFQ_POOL_NONE << WORK_OFFQ_POOL_SHIFT;

/// `WORK_DATA_INIT()` (workqueue.h:110): the `data` initial value =
/// WORK_STRUCT_NO_POOL (no pool, no flags).
pub const WORK_DATA_INIT: u64 = WORK_STRUCT_NO_POOL;

// ---------------------------------------------------------------------------
// The work_data flag bits + the pwq/pool pointer packing (the
// workers-row extension).
// ---------------------------------------------------------------------------

/// `WORK_STRUCT_PENDING` (workqueue.h:77): `1 << WORK_STRUCT_PENDING_BIT`
/// (:27) — the work item is queued (or being queued).
pub const WORK_STRUCT_PENDING: u64 = 1 << 0;
/// `WORK_STRUCT_INACTIVE` (workqueue.h:78): bit 1 (:28) — queued on
/// pwq->inactive_works (max_active throttled).
pub const WORK_STRUCT_INACTIVE: u64 = 1 << 1;
/// `WORK_STRUCT_PWQ` (workqueue.h:79): bit 2 (:29) — the data word
/// holds a pool_workqueue address (else an off-queue pool id).
pub const WORK_STRUCT_PWQ: u64 = 1 << 2;
/// `WORK_STRUCT_LINKED` (workqueue.h:80): bit 3 (:30) — the next work
/// on the list is linked (flush barrier chaining,
/// insert_wq_barrier:4017).
pub const WORK_STRUCT_LINKED: u64 = 1 << 3;
/// The four struct flags (workqueue.h:27-34 — the
/// !CONFIG_DEBUG_OBJECTS_WORK leg has no STATIC bit).
pub const WORK_STRUCT_FLAG_MASK: u64 = 0b1111;
/// `WORK_NR_COLORS` (workqueue.h:89): 1 << WORK_STRUCT_COLOR_BITS = 16.
pub const WORK_NR_COLORS: usize = 1 << WORK_STRUCT_COLOR_BITS;
/// `WORK_STRUCT_PWQ_SHIFT` (workqueue.h:49): COLOR_SHIFT + COLOR_BITS
/// = 8 — the pwq pointer packing alignment.
pub const WORK_STRUCT_PWQ_SHIFT: u32 = WORK_STRUCT_COLOR_SHIFT + WORK_STRUCT_COLOR_BITS;
/// `WORK_STRUCT_PWQ_MASK` (workqueue.h:108): ~((1 << PWQ_SHIFT) - 1) —
/// the pwq address extraction mask from the data word.
pub const WORK_STRUCT_PWQ_MASK: u64 = !((1u64 << WORK_STRUCT_PWQ_SHIFT) - 1);
/// `WORK_OFFQ_FLAG_MASK` (workqueue.h:103-104): the off-queue flags
/// field = the single BH bit (OFFQ_FLAG_SHIFT 4, FLAG_BITS 1).
pub const WORK_OFFQ_FLAG_MASK: u64 = ((1u64 << WORK_OFFQ_FLAG_BITS) - 1) << WORK_OFFQ_FLAG_SHIFT;
/// `WORK_OFFQ_DISABLE_MASK` (workqueue.h:105): the 16-bit disable
/// counter field mask (the `clear_pending_if_disabled` gate,
/// workqueue.c:2478).
pub const WORK_OFFQ_DISABLE_MASK: u64 =
    ((1u64 << WORK_OFFQ_DISABLE_BITS) - 1) << WORK_OFFQ_DISABLE_SHIFT;
/// `WORK_OFFQ_BH` (workqueue.h:96 via :87-96): the BH off-queue flag
/// (bit WORK_OFFQ_FLAG_SHIFT — a BH pool pool_offq_flags() leg, never
/// set for a per-cpu pool).
pub const WORK_OFFQ_BH: u64 = 1 << WORK_OFFQ_FLAG_SHIFT;
/// `WORK_CPU_UNBOUND` (workqueue.h:92: `= NR_CPUS` — resolved at
/// runtime to nr_cpu_ids): the queue_work_on() "pick the cpu"
/// sentinel. The model passes this sentinel and resolves it to
/// current_cpu (the per-cpu wq leg, __queue_work:2361-2366).
pub const WORK_CPU_UNBOUND: usize = usize::MAX;
/// `WQ_PERCPU` (workqueue.h:42 via the wq_flags enum :363): 1 << 8 —
/// the system_percpu_wq flag (workqueue.c:8244).
pub const WQ_PERCPU: u32 = 1 << 8;
/// `WQ_MAX_ACTIVE` (workqueue.h — the wq_flags-adjacent enum): 2048.
pub const WQ_MAX_ACTIVE: i32 = 2048;
/// `WQ_DFL_ACTIVE` (workqueue.h): WQ_MAX_ACTIVE / 2 = 1024 — the
/// alloc_workqueue() default when max_active == 0
/// (workqueue.c:5964 `max_active = max_active ?: WQ_DFL_ACTIVE`; the
/// system_percpu_wq :8244 `alloc_workqueue("events", WQ_PERCPU, 0)`
/// lands on exactly this value).
pub const WQ_DFL_ACTIVE: i32 = WQ_MAX_ACTIVE / 2;
/// `__WQ_DEPRECATED` (workqueue.h:371 region — the wq_flags enum):
/// 1 << 19 (the system_wq flag — the __queue_work:2344 pr_warn_once
/// leg; the model never queues on a deprecated wq).
pub const __WQ_DEPRECATED: u32 = 1 << 19;

// ---------------------------------------------------------------------------
// struct work_struct (workqueue_types.h:16-23) — 32 bytes.
// ---------------------------------------------------------------------------

/// `struct work_struct` (workqueue_types.h:16-23, !CONFIG_LOCKDEP):
/// atomic_long_t data 8 + struct list_head entry 16 + work_func_t
/// func 8 = 32 bytes, align 8.
#[repr(C, align(8))]
#[derive(Debug)]
pub struct Work {
    /// `data` (workqueue_types.h:17) — the packed pool-pointer/flags
    /// word (atomic_long_t — AtomicU64 on x86_64 LP64).
    pub data: AtomicU64,
    /// `entry` (workqueue_types.h:18) — the queue linkage
    /// (INIT_LIST_HEAD: the self-link).
    pub entry: core::cell::UnsafeCell<list::ListHead>,
    /// `func` (workqueue_types.h:19 via work_func_t :14) — the work
    /// handler pointer (the C `void (*)(struct work_struct *)`).
    pub func: u64,
}

// SAFETY: shared safe operations only access atomic data and immutable
// func. The raw entry is dereferenced exclusively under the queue lock
// or during exclusive initialization. Static per-CPU templates require Sync.
unsafe impl Sync for Work {}

impl Work {
    /// The zero state (the C's empty DEFINE_PER_CPU initializer — zero
    /// bytes; `init_work` initializes at runtime).
    pub const fn new() -> Self {
        Self {
            data: AtomicU64::new(0),
            entry: core::cell::UnsafeCell::new(list::ListHead::new()),
            func: 0,
        }
    }

    /// `INIT_WORK(_work, _func)` (workqueue.h:312 → `__INIT_WORK`
    /// :302-308 → `__INIT_WORK_KEY` :293-300 — the !CONFIG_LOCKDEP
    /// leg; the `static lock_class_key __key` of __INIT_WORK and the
    /// lockdep_init_map leg are LOCKDEP-only) + `__init_work`
    /// (workqueue.h:270 — the !CONFIG_DEBUG_OBJECTS_WORK no-op):
    ///
    /// 1. `(_work)->data = (atomic_long_t) WORK_DATA_INIT()` —
    ///    WORK_STRUCT_NO_POOL;
    /// 2. `INIT_LIST_HEAD(&(_work)->entry)` — the self-link;
    /// 3. `(_work)->func = (_func)`.
    pub fn init_work(&mut self, func: u64) {
        // __init_work((_work), 0) — the no-op leg (workqueue.h:270).
        self.data.store(WORK_DATA_INIT, Ordering::Relaxed);
        self.entry.get_mut().init();
        self.func = func;
    }

    // -----------------------------------------------------------------------
    // The work_data word family (kernel/workqueue.c:771-928 — the
    // workers row). The C model keeps the word behind
    // `work_data_bits()` (atomic_long_t) and mutates it under
    // pool->lock / with the atomic bitops; the mirror follows the same
    // access split (the atomic bitops on the RMW legs, the checked
    // stores via `set_work_data`).
    // -----------------------------------------------------------------------

    /// `*work_data_bits(work)` (the atomic_long_t read — the
    /// `unsigned long data = *work_data_bits(work)` idiom throughout).
    pub fn data(&self) -> u64 {
        self.data.load(Ordering::Relaxed)
    }

    /// `work_pending(work)` (workqueue.h:356-358):
    /// `test_bit(WORK_STRUCT_PENDING_BIT, work_data_bits(work))`.
    pub fn work_pending(&self) -> bool {
        self.data() & WORK_STRUCT_PENDING != 0
    }

    /// `test_and_set_bit(WORK_STRUCT_PENDING_BIT, work_data_bits(work))`
    /// — the once-queue gate (queue_work_on:2508,
    /// try_to_grab_pending:2159).
    pub fn test_and_set_pending(&self) -> bool {
        self.data.fetch_or(WORK_STRUCT_PENDING, Ordering::SeqCst) & WORK_STRUCT_PENDING != 0
    }

    /// `__set_bit(WORK_STRUCT_PENDING_BIT, ...)` (insert_wq_barrier
    /// :3983 — the barrier's non-atomic PENDING set under pool->lock).
    /// The model uses the atomic RMW (a superset of the ordering).
    pub fn set_pending(&self) {
        self.data.fetch_or(WORK_STRUCT_PENDING, Ordering::SeqCst);
    }

    /// `__set_bit(WORK_STRUCT_LINKED_BIT, bits)` (insert_wq_barrier
    /// :4017 — link the barrier behind a queued target).
    pub fn set_linked(&self) {
        self.data.fetch_or(WORK_STRUCT_LINKED, Ordering::SeqCst);
    }

    /// `is_work_linked(work)` (the `*work_data_bits(work) &
    /// WORK_STRUCT_LINKED` tests: __queue_work's LINKED fetch :4015,
    /// move_linked_works:1174).
    pub fn is_linked(&self) -> bool {
        self.data() & WORK_STRUCT_LINKED != 0
    }

    /// `__clear_bit(WORK_STRUCT_INACTIVE_BIT, wdb)`
    /// (__pwq_activate_work:1756).
    pub fn clear_inactive(&self) {
        self.data.fetch_and(!WORK_STRUCT_INACTIVE, Ordering::SeqCst);
    }

    /// `set_work_data()` (workqueue.c:849-854): the
    /// `WARN_ON_ONCE(!work_pending(work))` debug invariant +
    /// `atomic_long_set(&work->data, data | work_static(work))` —
    /// WORK_STRUCT_STATIC is 0 (!CONFIG_DEBUG_OBJECTS_WORK), so the
    /// OR leg is a no-op (recorded). A not-pending store is a model
    /// violation → fail-loud (the WARN_ONCE leg).
    fn set_work_data(&self, data: u64) -> Result<(), WorkDataError> {
        if !self.work_pending() {
            return Err(WorkDataError::NotPending);
        }
        // work_static(work) = 0 (workqueue.h:84 !DEBUG_OBJECTS leg).
        self.data.store(data, Ordering::SeqCst);
        Ok(())
    }

    /// `set_work_pwq()` (workqueue.c:856-862):
    /// `data = (unsigned long)pwq | WORK_STRUCT_PENDING |
    /// WORK_STRUCT_PWQ | flags` (insert_work:2286).
    pub fn set_work_pwq(&self, pwq_addr: u64, flags: u64) -> Result<(), WorkDataError> {
        self.set_work_data(pwq_addr | WORK_STRUCT_PENDING | WORK_STRUCT_PWQ | flags)
    }

    /// `set_work_pool_and_keep_pending()` (workqueue.c:864-870):
    /// `data = (pool_id << WORK_OFFQ_POOL_SHIFT) | WORK_STRUCT_PENDING
    /// | flags` (try_to_grab_pending's steal leg :2216).
    pub fn set_work_pool_and_keep_pending(
        &self,
        pool_id: u64,
        flags: u64,
    ) -> Result<(), WorkDataError> {
        self.set_work_data((pool_id << WORK_OFFQ_POOL_SHIFT) | WORK_STRUCT_PENDING | flags)
    }

    /// `set_work_pool_and_clear_pending()` (workqueue.c:872-879):
    /// `smp_wmb(); data = (pool_id << POOL_SHIFT) | flags; smp_mb()` —
    /// the PENDING-clear store (process_one_work:3338 — BEFORE the
    /// func runs: re-queue during execution lands; __cancel_work:4557;
    /// clear_pending_if_disabled:2486; enable_work:4711). The SeqCst
    /// store subsumes both barriers; `set_work_data`'s
    /// `WARN_ON_ONCE(!work_pending)` invariant applies (every pin
    /// caller holds PENDING set here).
    pub fn set_work_pool_and_clear_pending(
        &self,
        pool_id: u64,
        flags: u64,
    ) -> Result<(), WorkDataError> {
        if !self.work_pending() {
            return Err(WorkDataError::NotPending);
        }
        // smp_wmb() precedes the store; smp_mb() follows it (the
        // acquire-side pairing) — the single SeqCst store orders both.
        self.data
            .store((pool_id << WORK_OFFQ_POOL_SHIFT) | flags, Ordering::SeqCst);
        Ok(())
    }

    /// `get_work_pwq()` (workqueue.c:887-893): the pwq address iff the
    /// WORK_STRUCT_PWQ bit is set (else None — off-queue).
    pub fn get_work_pwq_addr(&self) -> Option<u64> {
        let data = self.data();
        if data & WORK_STRUCT_PWQ != 0 {
            Some(self.work_struct_pwq(data))
        } else {
            None
        }
    }

    /// `work_struct_pwq()` (workqueue.c:881-884):
    /// `(struct pool_workqueue *)(data & WORK_STRUCT_PWQ_MASK)`.
    pub fn work_struct_pwq(&self, data: u64) -> u64 {
        data & WORK_STRUCT_PWQ_MASK
    }

    /// The off-queue pool id (`data >> WORK_OFFQ_POOL_SHIFT`, the
    /// get_work_pool:910-915 / work_offqd_unpack legs); None =
    /// `WORK_OFFQ_POOL_NONE` (never queued).
    pub fn offq_pool_id(&self) -> Option<u64> {
        let pool_id = self.data() >> WORK_OFFQ_POOL_SHIFT;
        if pool_id == WORK_OFFQ_POOL_NONE {
            None
        } else {
            Some(pool_id)
        }
    }
}

impl Default for WqBarrier {
    fn default() -> Self {
        Self::new()
    }
}

/// `struct work_offq_data` (the off-queue data word fields the
/// workqueue.c:4507-4541 family packs/unpacks: pool_id + disable_cnt +
/// the offq flags).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WorkOffqData {
    /// `pool_id` (the WORK_OFFQ_POOL field).
    pub pool_id: u64,
    /// `disable` (the WORK_OFFQ_DISABLE counter — disable_work/
    /// enable_work discipline).
    pub disable: u32,
    /// `flags` (the offq flags word — the BH bit leg, never set for a
    /// per-cpu pool).
    pub flags: u64,
}

/// `shift_and_mask()` (workqueue.c:920-923).
fn shift_and_mask(v: u64, shift: u32, bits: u32) -> u64 {
    (v >> shift) & ((1u64 << bits) - 1)
}

/// `work_offqd_unpack()` (workqueue.c:925-935): the
/// `WARN_ON_ONCE(data & WORK_STRUCT_PWQ)` guard + the three field
/// extractions. The WARN leg is a model violation → fail-loud.
pub fn work_offqd_unpack(data: u64) -> Result<WorkOffqData, WorkDataError> {
    if data & WORK_STRUCT_PWQ != 0 {
        return Err(WorkDataError::PwqBitSet);
    }
    Ok(WorkOffqData {
        pool_id: shift_and_mask(data, WORK_OFFQ_POOL_SHIFT, WORK_OFFQ_POOL_BITS),
        disable: shift_and_mask(data, WORK_OFFQ_DISABLE_SHIFT, WORK_OFFQ_DISABLE_BITS) as u32,
        flags: data & WORK_OFFQ_FLAG_MASK,
    })
}

/// `work_offqd_pack_flags()` (workqueue.c:937-942):
/// `(disable << WORK_OFFQ_DISABLE_SHIFT) | flags`.
pub fn work_offqd_pack_flags(offqd: &WorkOffqData) -> u64 {
    ((offqd.disable as u64) << WORK_OFFQ_DISABLE_SHIFT) | offqd.flags
}

/// `work_offqd_disable()` (workqueue.c:4525-4533): increment with the
/// `WORK_OFFQ_DISABLE_NONE` clamp (`WARN_ONCE` overflow leg → the
/// saturating model bound + the fail-loud counter recorded by the
/// caller-visible return).
pub fn work_offqd_disable(offqd: &mut WorkOffqData) -> bool {
    let max = (1u64 << WORK_OFFQ_DISABLE_BITS) - 1;
    if (offqd.disable as u64) < max {
        offqd.disable += 1;
        true
    } else {
        false // the WARN_ONCE("disable count overflowed") leg
    }
}

/// `work_offqd_enable()` (workqueue.c:4535-4541): decrement with the
/// underflow `WARN_ONCE` leg (the false return).
pub fn work_offqd_enable(offqd: &mut WorkOffqData) -> bool {
    if offqd.disable > 0 {
        offqd.disable -= 1;
        true
    } else {
        false // the WARN_ONCE("disable count underflowed") leg
    }
}

/// `work_color_to_flags()` (workqueue.c:771-774): `color <<
/// WORK_STRUCT_COLOR_SHIFT`.
pub fn work_color_to_flags(color: usize) -> u64 {
    (color as u64) << WORK_STRUCT_COLOR_SHIFT
}

/// `get_work_color()` (workqueue.c:776-780): the COLOR field of the
/// data word.
pub fn get_work_color(work_data: u64) -> usize {
    ((work_data >> WORK_STRUCT_COLOR_SHIFT) & ((1u64 << WORK_STRUCT_COLOR_BITS) - 1)) as usize
}

/// The `set_work_data`/`work_offqd_unpack` guard failures (the pin's
/// WARN_ONCE legs — model fail-loud).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorkDataError {
    /// `set_work_data`'s `WARN_ON_ONCE(!work_pending(work))`.
    NotPending,
    /// `work_offqd_unpack`'s `WARN_ON_ONCE(data & WORK_STRUCT_PWQ)`.
    PwqBitSet,
}

impl Default for Work {
    fn default() -> Self {
        Self::new()
    }
}
