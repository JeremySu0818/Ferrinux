// SPDX-License-Identifier: GPL-2.0-only
//! The worker-pool machinery — the `workers` register row
//! ("kernel/workqueue and delayed_vfree_work. Demonstrate queued
//! per-CPU execution, cancellation and completion before teardown.").
//!
//! The mirror of kernel/workqueue.c at the pin: `queue_work_on`
//! :2501 → `__queue_work` :2331 → `insert_work` :2276 (the queue
//! side, PENDING-gated), `worker_thread` :3515 (the per-cpu worker's
//! drain: `assign_work` :1203 → `process_scheduled_works` :3478 →
//! `process_one_work` :3295 — the PENDING clear BEFORE `func`),
//! `try_to_grab_pending` :2136 / `__cancel_work` :4543 /
//! `cancel_work` :4589 / `cancel_work_sync` :4613 / `enable_work`
//! :4703 (the cancellation family), and `start_flush_work` :4356 /
//! `insert_wq_barrier` :3974 / `__flush_work` :4412 / `flush_work`
//! :4449 + `wq_barrier_func` :3944 (the completion mechanism).
//!
//! The CONFIG/shape reductions (every one recorded, none silent):
//! - The substrate instantiates the system_percpu_wq ONLY
//!   (workqueue.c:8244 `alloc_workqueue("events", WQ_PERCPU, 0)` →
//!   `max_active = WQ_DFL_ACTIVE` via :5964). No `alloc_workqueue`
//!   machinery, no `WQ_UNBOUND` pwqs / node `nr_active` throttling
//!   (`is_percpu_pool` :1609 is always true — the unbound legs of
//!   `pwq_tryinc_nr_active`/`pwq_dec_nr_active` fail loud), no
//!   `__WQ_ORDERED` (the :2370 steer condition + the
//!   try_to_grab_pending offq_pool leg :2193), no `WQ_BH` pools
//!   (`kick_pool_pick` :1281 `kick_bh_pool`, the `__flush_work` :4426
//!   BH spin-wait), no rescuer/mayday (`assign_work`'s
//!   `mayday_cursor_func` leg :1210 — the cursor work is never
//!   created), no `WQ_FREEZABLE`/sysfs/debugfs.
//! - Worker kthread LIFECYCLE (`create_worker` management,
//!   `manage_workers`, idle timers, `POOL_DISASSOCIATED`,
//!   migration/rebound) is the scheduler slice: each pool carries one
//!   pre-created worker (nr_workers = nr_idle = 1 — the
//!   `create_worker` end state, flags `WORKER_PREP | WORKER_IDLE`;
//!   the `!may_start_working` leg skips spawning and continues with
//!   the awake worker alone (matching `manage_workers() == false`)).
//!   `worker_thread`'s kthread shell (`set_pf_worker`, the `WORKER_DIE`
//!   exit, `schedule()`) is modeled by [`WorkqueueState::worker_run`]:
//!   the lock-ordered drain body (leave_idle → need_more_worker →
//!   assign/process loop under `keep_working` → enter_idle) is the
//!   pin's own sequence (:3521-3557); the wake (`kick_pool_pick`'s
//!   deferred `wake_up_process`) only marks the worker — the kthread
//!   runs when the model schedules it (the W corpus op / an explicit
//!   `worker_run`, the spinlock-oracle driver-rendezvous precedent).
//! - `wait_for_completion` inside [`WorkqueueState::flush_work`]
//!   (`__flush_work` :4438) is the same rendezvous: it drives that
//!   pool's worker until the barrier's completion (embedded in the
//!   caller-frame `WqBarrier` — the pin's stack `struct wq_barrier`)
//!   fires; zero progress fails loud (`FlushStuck`) rather than
//!   spinning. `flush_workqueue`/`destroy_workqueue` (the
//!   `first_flusher`/`flush_color` barrier sweep :4160+) stay out of
//!   slice (the `flush` row) — `pwq->flush_color` therefore never
//!   leaves −1 and [`PoolState::pwq_dec_nr_in_flight`] fails
//!   loud on a hypothetical arming.
//! - delayed work (`timer_delete` family, `WORK_CANCEL_DELAYED`
//!   :2145) is the timers slice — fail loud, never constructed.
//! - The busy-worker `busy_hash` rhashtable (pool struct :333) is the
//!   lookup ACCELERATOR of `find_worker_executing_work` :1129 — the
//!   model does the semantically identical linear scan of the pool's
//!   workers (the `hash_add`/`hash_del` legs of `process_one_work`
//!   :3310/:3448 become the `current_work` store/clear the surrounding
//!   pin code performs anyway).
//! - `worker->task` is None (the kthread identity is the scheduler
//!   slice): the `if (worker->task)` legs (`current_at` :3317, the
//!   post-func `in_atomic` leak audit :3372, `cond_resched` :3385)
//!   are skipped exactly as the pin skips them for a taskless worker.
//! - The pool lock is the single-thread model discipline: the
//!   lock/irq witness ([`PoolState::locked_pool`]/
//!   [`PoolState::irqs_off`]) tracks the pin's
//!   `raw_spin_lock(_irq[save/restore])`/`local_irq_save/restore`
//!   windows — a discipline violation fails loud (`LockDiscipline`),
//!   matching the smp row's window model; `jiffies` is the model op
//!   clock (watchdog timestamps, not behavior).
//! - `rcu_read_lock`, `kasan_record_aux_stack`, `trace_*`,
//!   `debug_work_activate/deactivate` (`CONFIG_DEBUG_OBJECTS_WORK`
//!   off), `lock_map_*` (`CONFIG_LOCKDEP` off) are the pin's own
//!   config-off no-op legs.
//! - `WORK_CPU_UNBOUND` resolves via the CURRENT cpu (the
//!   `raw_smp_processor_id()` leg of `__queue_work` :2365; the wq is
//!   not `WQ_UNBOUND` so `wq_select_unbound_cpu` never runs).
//! - Pinning contract: the state self-links its list heads and stores
//!   its own pwq addresses in work data words — it MUST be placed at
//!   its final (heap/`static`) address and [`WorkqueueState::
//!   init_pinned`] called there before any use (fail-loud
//!   `NotPinned` otherwise). The payload instance is a `static mut`
//!   (the whole-kernel static pattern); tests use `Box`ed state.
//!
//! SAFETY (the whole module): work items and barriers live at raw
//! addresses owned by callers (the C's `struct work_struct` embedding
//! — e.g. `vfree_deferred.wq` inside the caller's per-cpu array), and
//! the pool state stores those addresses. The `unsafe extern "C" fn`
//! dispatch in `process_one_work` calls `work->func` exactly as
//! `worker->current_func(work)` does (:3360); a callee may re-enter
//! the queue legs (the pin's design: PENDING is cleared BEFORE the
//! call), so every access to caller memory goes through raw addresses
//! under the lock-witness ordering, and no reference into caller
//! memory is held across the call.

use crate::{
    get_work_color, work_color_to_flags, work_offqd_disable, work_offqd_enable,
    work_offqd_pack_flags, work_offqd_unpack, Completion, Work, WorkqueueError, WqBarrier,
};
use core::{
    cell::{Cell, Ref, RefCell},
    marker::PhantomPinned,
    pin::Pin,
};
use list::ListHead;

/// `LIST_POISON1`/`LIST_POISON2` (include/linux/poison.h:23-24 with
/// `POISON_POINTER_DELTA` 0). The `list_del` leg is unreachable in
/// this subsystem (every dequeue is `list_del_init`); the constants
/// are carried for the faithful [`list_del`] mirror.
const LIST_POISON1: u64 = 0x100;
const LIST_POISON2: u64 = 0x122;

/// The `struct wq_barrier` places `work` at offset 0 for the
/// `wq_barrier_func` container_of (:3946).
const _: () = assert!(core::mem::offset_of!(WqBarrier, work) == 0);

/// `struct work_struct::entry`'s offset — the intrusive list
/// link/derive point (`list_first_entry`: work = entry − ENTRY_OFF).
const ENTRY_OFF: u64 = core::mem::offset_of!(Work, entry) as u64;

/// The pwq packing alignment (workqueue.c:314
/// `__aligned(1 << WORK_STRUCT_PWQ_SHIFT)`).
const _: () = assert!(core::mem::align_of::<PoolWorkQueue>() >= 1 << 8);
const _: () = assert!(core::mem::size_of::<PoolWorkQueue>() <= 1 << 8);

// ---------------------------------------------------------------------------
// The pin's enum constants (kernel/workqueue.c:68-104, 251-262, 82-85)
// ---------------------------------------------------------------------------

/// `POOL_BH` (workqueue.c:82).
pub const POOL_BH: u32 = 1 << 0;
/// `POOL_MANAGER_ACTIVE` (workqueue.c:83 — never set: no manage).
pub const POOL_MANAGER_ACTIVE: u32 = 1 << 1;
/// `POOL_DISASSOCIATED` (workqueue.c:84 — never set: no hotplug).
pub const POOL_DISASSOCIATED: u32 = 1 << 2;
/// `POOL_BH_DRAINING` (workqueue.c:85).
pub const POOL_BH_DRAINING: u32 = 1 << 3;

/// `WORKER_DIE` (workqueue.c:89).
pub const WORKER_DIE: u32 = 1 << 1;
/// `WORKER_IDLE` (workqueue.c:91).
pub const WORKER_IDLE: u32 = 1 << 2;
/// `WORKER_PREP` (workqueue.c:92).
pub const WORKER_PREP: u32 = 1 << 3;
/// `WORKER_CPU_INTENSIVE` (workqueue.c:93 — the `WQ_CPU_INTENSIVE`
/// legs; never set: the model wq is not CPU_INTENSIVE).
pub const WORKER_CPU_INTENSIVE: u32 = 1 << 6;
/// `WORKER_UNBOUND` (workqueue.c:94).
pub const WORKER_UNBOUND: u32 = 1 << 7;
/// `WORKER_REBOUND` (workqueue.c:95).
pub const WORKER_REBOUND: u32 = 1 << 8;
/// `WORKER_NOT_RUNNING` (workqueue.c:97-98).
pub const WORKER_NOT_RUNNING: u32 =
    WORKER_PREP | WORKER_CPU_INTENSIVE | WORKER_UNBOUND | WORKER_REBOUND;

/// `WORK_CANCEL_DELAYED` (workqueue.c:102) — the delayed-work cancel
/// flag (timers slice — fail loud).
pub const WORK_CANCEL_DELAYED: u32 = 1 << 0;
/// `WORK_CANCEL_DISABLE` (workqueue.c:103).
pub const WORK_CANCEL_DISABLE: u32 = 1 << 1;

/// `__WQ_ORDERED` (workqueue.h — 1 << 17; the :2370/:2193 steer-leg
/// sentinel; never set in this model).
const ORDERED_SENTINEL: u32 = 1 << 17;

/// `PWQ_STAT_STARTED` (workqueue.c:251-262 `enum pwq_stat` — the
/// stats array indices; STARTED/COMPLETED are the legs this slice
/// writes).
pub const PWQ_STAT_STARTED: usize = 0;
/// `PWQ_STAT_COMPLETED` — the array position of the completed
/// counter in the pin's enum (verified against the enum order).
pub const PWQ_STAT_COMPLETED: usize = 1;
/// `PWQ_NR_STATS` (workqueue.c:262): 9.
pub const PWQ_NR_STATS: usize = 9;

/// `WQ_NAME_LEN` (kernel/workqueue.c:130): 32.
pub const WQ_NAME_LEN: usize = 32;

/// `WORKER_DESC_LEN` (include/linux/workqueue.h:99): 32; the
/// kernel/workqueue.c:3337 `strscpy(worker->desc, pwq->wq->name,
/// WORKER_DESC_LEN)` length.
pub const WORKER_DESC_LEN: usize = 32;

/// `strscpy`-style NUL-terminated copy into a fixed-size C buffer.
fn copy_cstr<const M: usize>(src: &[u8]) -> [u8; M] {
    let mut dst = [0u8; M];
    let limit = M.saturating_sub(1);
    for (i, &b) in src.iter().take(limit).enumerate() {
        if b == 0 {
            break;
        }
        dst[i] = b;
    }
    dst
}

/// `try_to_grab_pending`'s `-EAGAIN` (workqueue.c:2231 — the
/// transient-window return code).
const EAGAIN: i32 = -11;

// ---------------------------------------------------------------------------
// The address-based intrusive list legs (include/linux/list.h — the
// operations act on caller-embedded `struct list_head`s at raw
// addresses, the C's model; `list::ListHead` supplies the layout).
// ---------------------------------------------------------------------------

/// The C's pointer model: a work address as a `&struct work_struct`.
///
/// # Safety
/// `work` must be a valid, live `Work` address (the pin's ownership
/// discipline: a queued work's owner keeps it alive until completion
/// — PENDING marks that commitment).
unsafe fn work_ref<'a>(work: u64) -> &'a Work {
    &*(work as usize as *const Work)
}

/// `list_entry(entry, struct work_struct, entry)`.
fn work_of_entry(entry: u64) -> u64 {
    entry - ENTRY_OFF
}

/// `list_empty(head)` (list.h:188-192): `head->next == head`.
///
/// # Safety
/// `head` must be a valid `ListHead` address.
unsafe fn list_empty(head: u64) -> bool {
    (*(head as usize as *const ListHead)).next == head
}

/// `list_add_tail(new, head)` (list.h:161-167 via `__list_add`
/// :78-85).
///
/// # Safety
/// Valid addresses; `new` unlinked (the pin's CONFIG_DEBUG_LIST
/// checks are off).
unsafe fn list_add_tail(new_entry: u64, head: u64) {
    let head_ref = head as usize as *mut ListHead;
    let prev = (*head_ref).prev;
    let n = new_entry as usize as *mut ListHead;
    (*n).prev = prev;
    (*n).next = head;
    (*(prev as usize as *mut ListHead)).next = new_entry;
    (*head_ref).prev = new_entry;
}

/// `list_del(entry)` (list.h:273-278 + `LIST_POISON`) — unreachable
/// in this slice (every leg is `list_del_init`); carried for mirror
/// completeness.
///
/// # Safety
/// `entry` valid and linked.
#[allow(dead_code)]
unsafe fn list_del(entry: u64) {
    let e = entry as usize as *mut ListHead;
    let (prev, next) = ((*e).prev, (*e).next);
    (*(next as usize as *mut ListHead)).prev = prev;
    (*(prev as usize as *mut ListHead)).next = next;
    (*e).next = LIST_POISON1;
    (*e).prev = LIST_POISON2;
}

/// `list_del_init(entry)` (list.h:293-297: `__list_del_entry` +
/// `INIT_LIST_HEAD`) — process_one_work :3333,
/// try_to_grab_pending :2213.
///
/// # Safety
/// `entry` valid and linked.
unsafe fn list_del_init(entry: u64) {
    let e = entry as usize as *mut ListHead;
    let (prev, next) = ((*e).prev, (*e).next);
    (*(next as usize as *mut ListHead)).prev = prev;
    (*(prev as usize as *mut ListHead)).next = next;
    (*e).next = entry;
    (*e).prev = entry;
}

/// `list_move_tail(entry, head)` (list.h:138-145) —
/// move_linked_works :1170.
///
/// # Safety
/// `entry` linked, `head` valid.
unsafe fn list_move_tail(entry: u64, head: u64) {
    list_del_init(entry);
    list_add_tail(entry, head);
}

/// `list_first_entry(head, ...)` (the caller guarantees non-empty —
/// the pin's `list_first_entry` legs).
///
/// # Safety
/// `head` valid and non-empty.
unsafe fn list_first_entry(head: u64) -> u64 {
    work_of_entry((*(head as usize as *const ListHead)).next)
}

/// `list_first_entry_or_null(head, ...)` (list.h:529-537).
///
/// # Safety
/// `head` valid.
unsafe fn list_first_entry_or_null(head: u64) -> Option<u64> {
    if list_empty(head) {
        None
    } else {
        Some(list_first_entry(head))
    }
}

/// Walk a raw intrusive list (observation legs): every entry's work
/// address, in list order.
///
/// # Safety
/// `head` valid; entries belong to live works.
unsafe fn foreach(head: u64, f: &mut dyn FnMut(u64)) {
    let mut e = unsafe { (head as usize as *const ListHead).read() }.next;
    while e != head {
        let next = unsafe { (e as usize as *const ListHead).read() }.next;
        f(work_of_entry(e));
        e = next;
    }
}

// ---------------------------------------------------------------------------
// The state web
// ---------------------------------------------------------------------------

/// `struct workqueue_struct` — the system_percpu_wq instance
/// (workqueue.c:8244 `alloc_workqueue("events", WQ_PERCPU, 0)`;
/// `max_active = WQ_DFL_ACTIVE` :5964). The `cpu_pwq` web is the
/// state's per-cpu array: `wq->cpu_pwq[cpu]` ≡ pwq index cpu.
#[derive(Clone, Debug)]
pub struct WorkqueueStruct {
    /// `name` (workqueue.c:386 `char name[WQ_NAME_LEN]`; the :3337
    /// strscpy source for `worker->desc`).
    pub name: [u8; WQ_NAME_LEN],
    /// `flags` (:8244: `WQ_PERCPU`).
    pub flags: u32,
    /// `max_active` (:5964 default 1024).
    pub max_active: i32,
    /// `saved_max_active` (:371).
    pub saved_max_active: i32,
    /// `nr_pwqs_to_flush` (the flush_workqueue leg — inert: that
    /// machinery is the flush row; [`WorkqueueState::
    /// pwq_dec_nr_in_flight`] fails loud if it could matter).
    pub nr_pwqs_to_flush: i32,
}

impl WorkqueueStruct {
    /// The system_percpu_wq shape (workqueue.c:8244 + the
    /// `alloc_workqueue` :5964 default).
    pub const fn system_percpu() -> Self {
        let mut name = [0u8; WQ_NAME_LEN];
        name[0] = b'e';
        name[1] = b'v';
        name[2] = b'e';
        name[3] = b'n';
        name[4] = b't';
        name[5] = b's';
        Self {
            name,
            flags: crate::WQ_PERCPU,
            max_active: crate::WQ_DFL_ACTIVE,
            saved_max_active: crate::WQ_DFL_ACTIVE,
            nr_pwqs_to_flush: 0,
        }
    }
}

/// `struct pool_workqueue` (workqueue.c:271-314 — the fields this
/// slice exercises; the release/rcu/`pwqs_node`/mayday linkage is the
/// destroy/`alloc_workqueue` machinery, out of slice). The
/// `__aligned(1 << WORK_STRUCT_PWQ_SHIFT)` (:314) alignment is
/// load-bearing: the work data word packs the pwq ADDRESS, whose low
/// PWQ_SHIFT bits are the flag field — [`PoolState::pwq_addr`]
/// and [`PoolState::pwq_idx_of`] en/decode through it.
#[repr(C, align(256))]
#[derive(Clone, Debug)]
pub struct PoolWorkQueue {
    /// `pool` (:272) — the bound pool index.
    pub pool: usize,
    /// `work_color` (:274) — the queue color. The pin has NO color
    /// rotation on the queue path (grep: `work_next_color` is
    /// referenced only by the flush_workqueue sweep :4097/:4170+ —
    /// out of slice), so the model's color stays 0 and
    /// `nr_in_flight[0]` is the in-flight count.
    pub work_color: i32,
    /// `flush_color` (:275) — −1 unless flush_workqueue armed it (the
    /// flush row; a set fails loud at dec time).
    pub flush_color: i32,
    /// `refcnt` (:276) — `get_pwq` :1696 / `put_pwq` :1710.
    pub refcnt: i32,
    /// `nr_in_flight[WORK_NR_COLORS]` (:277).
    pub nr_in_flight: [i32; crate::WORK_NR_COLORS],
    /// `plugged` (:281 — unbound only, inert).
    pub plugged: bool,
    /// `nr_active` (:302 — the per-cpu max_active throttle).
    pub nr_active: i32,
    /// `inactive_works` (:303) — the throttle list head.
    inactive_works: u64,
    /// `stats[PWQ_NR_STATS]` (:304).
    pub stats: [u64; PWQ_NR_STATS],
}

/// `struct worker_pool` (workqueue.c:195-247 — the fields this slice
/// exercises; the idle/mayday timers, `attrs`, the `busy_hash`
/// accelerator and the unbound `hash_node`/`rcu` fields are the
/// lifecycle machinery, out of slice).
#[derive(Clone, Debug)]
pub struct WorkerPool {
    /// `cpu` (:196 — `is_percpu_pool` :1609 is `cpu >= 0`; the
    /// model's usize cpu is always ≥ 0).
    pub cpu: usize,
    /// `id` (:198 — `worker_pool_assign_id` :716's idr: the model
    /// assigns the pool index).
    pub id: u64,
    /// `flags` (:199 — 0: no BH/DISASSOCIATED legs).
    pub flags: u32,
    /// `last_progress_ts` (:201 — the watchdog timestamp = the model
    /// op clock; never dumped (no watchdog model)).
    pub last_progress_ts: u64,
    /// `nr_running` (:214).
    pub nr_running: i32,
    /// `worklist` (:216) — the pending-works FIFO.
    worklist: u64,
    /// `nr_workers` (:218).
    pub nr_workers: i32,
    /// `nr_idle` (:219).
    pub nr_idle: i32,
    /// `last_woken_worker` (:239 — set by `kick_pool_pick` :1301;
    /// usize::MAX = none).
    pub last_woken_worker: usize,
}

/// `struct worker` — the fields this slice exercises: the `current_*`
/// busy identity (`find_worker_executing_work` :1135-1136's match
/// fields; `process_one_work`'s stores :3311-3316 / clears
/// :3446-3451), `scheduled` (the `assign_work` :1222 leg) and the
/// idle bookkeeping.
#[derive(Clone, Debug)]
pub struct Worker {
    /// The worker id (`worker_ida`).
    pub id: u32,
    /// `flags` (the create_worker end state:
    /// `WORKER_PREP | WORKER_IDLE`).
    pub flags: u32,
    /// `pool` index.
    pub pool: usize,
    /// `scheduled` (the per-worker assigned list head).
    scheduled: u64,
    /// `current_work` (:3311; None when not executing).
    pub current_work: Option<u64>,
    /// `current_func` (:3312).
    pub current_func: u64,
    /// `current_pwq` index (:3313; usize::MAX = none).
    pub current_pwq: usize,
    /// `current_color` (:3331; i32::MAX when none :3451).
    pub current_color: i32,
    /// `current_start` (:3319 — model clock, never dumped).
    pub current_start: u64,
    /// `last_func` (:3447).
    pub last_func: u64,
    /// `last_active` (`worker_enter_idle`'s `jiffies`).
    pub last_active: u64,
    /// `desc` (workqueue_internal.h:59; workqueue.c:3337's strscpy
    /// target — the wq name).
    pub desc: [u8; WORKER_DESC_LEN],
    /// The kthread identity — always false in this model (the
    /// `if (worker->task)` legs of process_one_work skip exactly as
    /// the pin's guards; kthread creation is the scheduler slice).
    pub task: bool,
    /// The model's "woken" mark: `kick_pool_pick`'s wake arms it
    /// (module header: the kthread body runs at `worker_run`).
    pub wake_pending: bool,
}

struct QueueHeads {
    worklist: Cell<ListHead>,
    inactive_works: Cell<ListHead>,
    scheduled: Cell<ListHead>,
}

impl QueueHeads {
    fn new() -> Self {
        Self {
            worklist: Cell::new(ListHead::new()),
            inactive_works: Cell::new(ListHead::new()),
            scheduled: Cell::new(ListHead::new()),
        }
    }
    fn init(head: &Cell<ListHead>) -> u64 {
        let addr = head.as_ptr() as u64;
        head.set(ListHead::list_head_init_self(addr));
        addr
    }
}

/// The workqueue substrate: the system_percpu_wq + its per-cpu pwqs +
/// the nr-cpu per-cpu pools + one worker per pool. `N` is
/// `nr_cpu_ids` (the payload's 4 — the slub `NR_CPU_IDS` precedent).
/// Initialization requires a stable address. Pool links remain private
/// behind a single-threaded borrow, released across worker callbacks.
///
/// ```compile_fail
/// let mut q = Box::pin(workqueue::WorkqueueState::<1>::new_system_percpu());
/// q.as_ref().init_pinned();
/// let moved = core::pin::Pin::into_inner(q);
/// ```
pub struct WorkqueueState<const N: usize> {
    // Keep the intrusive heads outside the accounting borrow. Links
    // survive repeated exclusive borrows of the counters and worker state.
    heads: [QueueHeads; N],
    inner: RefCell<PoolState<N>>,
    _pin: PhantomPinned,
}

/// Read-only pool observations. Mutation is confined to the pinned owner.
#[derive(Debug)]
pub struct PoolState<const N: usize> {
    /// The wq (system_percpu_wq).
    pub wq: WorkqueueStruct,
    /// `wq->cpu_pwq[cpu]` — pwq index ≡ cpu (the per-cpu wq's
    /// `alloc_percpu(struct pool_workqueue *)` web reduced to the
    /// identity mapping).
    pub pwqs: [PoolWorkQueue; N],
    /// The per-cpu pools (pool index ≡ cpu, `pwq->pool` ≡ cpu).
    pub pools: [WorkerPool; N],
    /// The workers (one per pool, index ≡ cpu — the nr_workers=1
    /// reduction).
    pub workers: [Worker; N],
    /// The model's current cpu (the `raw_smp_processor_id()` legs —
    /// the smp row's percpu-identity convention; WORK_CPU_UNBOUND
    /// resolves through it).
    pub current_cpu: usize,
    /// `jiffies` (the model op clock).
    pub jiffies: u64,
    /// `wq_online` (`__flush_work` :4415's `WARN_ON(!wq_online)` —
    /// true once the substrate is built).
    pub wq_online: bool,
    /// Initialization marker for the pinned heads, set by
    /// [`WorkqueueState::init_pinned`].
    pinned: bool,
    /// The lock witness: the currently locked pool (usize::MAX =
    /// none).
    pub locked_pool: usize,
    /// The lock witness: the current local-irq window.
    pub irqs_off: bool,
    /// The `__queue_work` :2344 `pr_warn_once` leg witness (a
    /// deprecated wq queue — never armed: the model wq is not
    /// `__WQ_DEPRECATED`).
    pub deprecated_warn_once: bool,
}

impl<const N: usize> PoolState<N> {
    /// The un-pinned substrate at the system_percpu_wq end state:
    /// per pool (each cpu's dedicated pool at `create_worker`'s end
    /// state) + its pwq (`alloc_workqueue`'s per-cpu pwq end state:
    /// refcnt 1, flush_color −1, work_color 0). Call
    /// [`WorkqueueState::init_pinned`] at the final address before
    /// use (module header).
    fn new_system_percpu() -> Self {
        let pwqs = core::array::from_fn(|i| PoolWorkQueue {
            pool: i,
            work_color: 0,
            flush_color: -1,
            refcnt: 1,
            nr_in_flight: [0; crate::WORK_NR_COLORS],
            plugged: false,
            nr_active: 0,
            inactive_works: 0,
            stats: [0; PWQ_NR_STATS],
        });
        let pools = core::array::from_fn(|i| WorkerPool {
            cpu: i,
            id: i as u64,
            flags: 0,
            last_progress_ts: 0,
            nr_running: 0,
            worklist: 0,
            nr_workers: 1,
            nr_idle: 1,
            last_woken_worker: usize::MAX,
        });
        let workers = core::array::from_fn(|i| Worker {
            id: i as u32,
            flags: WORKER_PREP | WORKER_IDLE,
            pool: i,
            scheduled: 0,
            current_work: None,
            current_func: 0,
            current_pwq: usize::MAX,
            current_color: i32::MAX,
            current_start: 0,
            last_func: 0,
            last_active: 0,
            desc: [0; WORKER_DESC_LEN],
            task: false,
            wake_pending: false,
        });
        Self {
            wq: WorkqueueStruct::system_percpu(),
            pwqs,
            pools,
            workers,
            current_cpu: 0,
            jiffies: 0,
            wq_online: true,
            pinned: false,
            locked_pool: usize::MAX,
            irqs_off: false,
            deprecated_warn_once: false,
        }
    }

    /// The self-links at the FINAL address (module header's pinning
    /// contract): each pool's `worklist`, each pwq's
    /// `inactive_works` and each worker's `scheduled` head link to
    /// themselves (INIT_LIST_HEAD legs of `init_worker_pool`/
    /// `init_pwq`/`create_worker`).
    fn init_pinned(&mut self, heads: &[QueueHeads; N]) {
        for (i, h) in heads.iter().enumerate() {
            self.pools[i].worklist = QueueHeads::init(&h.worklist);
            self.pwqs[i].inactive_works = QueueHeads::init(&h.inactive_works);
            self.workers[i].scheduled = QueueHeads::init(&h.scheduled);
        }
        self.pinned = true;
    }

    /// Only the pinned owner may initialize the queue heads.
    fn assert_pinned(&self) -> Result<(), WorkqueueError> {
        if self.pinned {
            Ok(())
        } else {
            Err(WorkqueueError::NotPinned)
        }
    }

    /// The pwq array base address (the raw addresses the data words
    /// store).
    fn pwq_base(&self) -> u64 {
        self.pwqs.as_ptr() as u64
    }

    /// The pwq identity check (workqueue.c:5338
    /// `BUG_ON((unsigned long)pwq & ~WORK_STRUCT_PWQ_MASK)`) at
    /// encode time.
    fn pwq_addr(&self, idx: usize) -> u64 {
        let a = self.pwq_base() + (idx as u64) * core::mem::size_of::<PoolWorkQueue>() as u64;
        debug_assert!(a & crate::WORK_STRUCT_PWQ_MASK == a);
        a
    }

    /// Decode a data-word pwq address back to the pwq index.
    fn pwq_idx_of(&self, addr: u64) -> Result<usize, WorkqueueError> {
        let base = self.pwq_base();
        let stride = core::mem::size_of::<PoolWorkQueue>() as u64;
        if addr < base || !(addr - base).is_multiple_of(stride) {
            return Err(WorkqueueError::ForeignPwq(addr));
        }
        let idx = ((addr - base) / stride) as usize;
        if idx >= N {
            return Err(WorkqueueError::ForeignPwq(addr));
        }
        Ok(idx)
    }

    /// `local_irq_save`/`local_irq_restore` (the witness pair).
    fn irq_save(&mut self) -> Result<(), WorkqueueError> {
        if self.irqs_off {
            return Err(WorkqueueError::LockDiscipline);
        }
        self.irqs_off = true;
        Ok(())
    }

    fn irq_restore(&mut self) -> Result<(), WorkqueueError> {
        if !self.irqs_off {
            return Err(WorkqueueError::LockDiscipline);
        }
        self.irqs_off = false;
        Ok(())
    }

    /// `raw_spin_lock(&pool->lock)` (witness; the irq window is
    /// tracked separately — the `_irq` variants compose the pair).
    fn pool_lock(&mut self, pool: usize) -> Result<(), WorkqueueError> {
        if self.locked_pool != usize::MAX {
            return Err(WorkqueueError::LockDiscipline);
        }
        self.locked_pool = pool;
        Ok(())
    }

    fn pool_unlock(&mut self, pool: usize) -> Result<(), WorkqueueError> {
        if self.locked_pool != pool {
            return Err(WorkqueueError::LockDiscipline);
        }
        self.locked_pool = usize::MAX;
        Ok(())
    }

    /// The pin's `lockdep_assert_held(&pool->lock)` witnesses — a
    /// violation fails loud (the lock discipline is behavior here,
    /// per the smp row).
    fn assert_pool_held(&self, pool: usize) -> Result<(), WorkqueueError> {
        if self.locked_pool == pool {
            Ok(())
        } else {
            Err(WorkqueueError::LockDiscipline)
        }
    }

    /// `pool_offq_flags()` (workqueue.c:845-848): the BH flag leg — 0
    /// for every (non-BH) pool in this model.
    fn pool_offq_flags(&self, pool: usize) -> u64 {
        if self.pools[pool].flags & POOL_BH != 0 {
            crate::WORK_OFFQ_BH
        } else {
            0
        }
    }

    /// `is_percpu_pool()` (workqueue.c:1609-1612): `pool->cpu >= 0`
    /// — always true in this model (the unbound legs fail loud).
    fn is_percpu_pool(&self, pool: usize) -> bool {
        self.pools[pool].cpu != usize::MAX
    }

    /// `get_work_pool()` (workqueue.c:899-917): the PWQ-bit leg →
    /// `pwq->pool`; else the off-queue pool id → the `idr_find` leg
    /// (pool id ≡ index); `WORK_OFFQ_POOL_NONE` → None.
    fn get_work_pool(&self, work: &Work) -> Result<Option<usize>, WorkqueueError> {
        let data = work.data();
        if data & crate::WORK_STRUCT_PWQ != 0 {
            let pwq_idx = self.pwq_idx_of(data & crate::WORK_STRUCT_PWQ_MASK)?;
            return Ok(Some(self.pwqs[pwq_idx].pool));
        }
        match work.offq_pool_id() {
            None => Ok(None),
            Some(id) => Ok((0..N).find(|&i| self.pools[i].id == id)),
        }
    }

    // -----------------------------------------------------------------------
    // The queue side
    // -----------------------------------------------------------------------

    /// `clear_pending_if_disabled()` (workqueue.c:2472-2489): a
    /// DISABLED (off-queue, disable_cnt > 0) item's just-set PENDING
    /// is rolled back — true (the queue_work_on gate suppresses the
    /// queue).
    fn clear_pending_if_disabled(&self, work: &Work) -> Result<bool, WorkqueueError> {
        let data = work.data();
        // :2477-2480: the `(data & WORK_STRUCT_PWQ) ||
        // !(data & WORK_OFFQ_DISABLE_MASK)` fast leg → false.
        if data & crate::WORK_STRUCT_PWQ != 0 || data & crate::WORK_OFFQ_DISABLE_MASK == 0 {
            return Ok(false);
        }
        let offqd = work_offqd_unpack(data)?;
        work.set_work_pool_and_clear_pending(offqd.pool_id, work_offqd_pack_flags(&offqd))?;
        Ok(true)
    }

    /// `__queue_work()` (workqueue.c:2331-2431): the WORK_CPU_UNBOUND
    /// → `raw_smp_processor_id()` leg, the `wq->cpu_pwq[cpu]` pick,
    /// the last_pool steer (`find_worker_executing_work`), the
    /// `nr_in_flight[work_color]++` stamp, the
    /// `inactive_works empty && pwq_tryinc_nr_active` fork into
    /// `insert_work(&pool->worklist)` + `kick_pool` or the INACTIVE
    /// `insert_work(&pwq->inactive_works)`.
    fn __queue_work(&mut self, req_cpu: usize, work: &Work) -> Result<(), WorkqueueError> {
        // :2344-2347 the `__WQ_DEPRECATED` pr_warn_once leg (system_wq
        // only — never our wq; the counter witness).
        if self.wq.flags & crate::__WQ_DEPRECATED != 0 {
            self.deprecated_warn_once = true;
        }
        // :2352 lockdep_assert_irqs_disabled (the queue_work_on
        // window holds it).
        if !self.irqs_off {
            return Err(WorkqueueError::LockDiscipline);
        }
        // :2354-2367: the deprecated/drain guard (flags 0 — the
        // DESTROYING/DRAINING legs are the destroy/drain machinery,
        // out of slice) + the cpu selection:
        // `if (req_cpu == WORK_CPU_UNBOUND) cpu = WQ_UNBOUND ?
        // wq_select_unbound_cpu(raw_smp_processor_id()) :
        // raw_smp_processor_id()`.
        let mut cpu = req_cpu;
        if cpu == crate::WORK_CPU_UNBOUND {
            cpu = self.current_cpu;
        }
        if cpu >= N {
            return Err(WorkqueueError::CpuOutOfRange);
        }
        let mut pwq_idx = cpu; // `rcu_dereference(*per_cpu_ptr(wq->cpu_pwq, cpu))`
        let mut pool_idx = self.pwqs[pwq_idx].pool;
        // :2369-2387 the steer legs: a previously-executed work
        // re-runs on the pool that is (or last was) executing it.
        let last_pool = self.get_work_pool(work)?;
        if let Some(lp) = last_pool {
            if lp != pool_idx && self.wq.flags & ORDERED_SENTINEL == 0 {
                // (the pin locks `last_pool` for the lookup — the
                // single-thread witness takes only the final lock;
                // the lookup is a pure read here).
                let waddr = work as *const Work as u64;
                let collision = (0..N).find(|&i| {
                    self.workers[i].pool == lp
                        && self.workers[i].current_work == Some(waddr)
                        && self.workers[i].current_func == work.func
                });
                if let Some(w) = collision {
                    // :2377-2380: `pwq = worker->current_pwq; pool =
                    // pwq->pool` (`worker->current_pwq->wq == wq` —
                    // the single-wq model: always true).
                    pwq_idx = self.workers[w].current_pwq;
                    pool_idx = self.pwqs[pwq_idx].pool;
                }
                // else: :2381-2384 unlock last_pool; the target
                // pool's lock is taken below (unchanged pwq).
            }
        }
        self.pool_lock(pool_idx)?; // :2375/:2383/:2386 raw_spin_lock
        if self.pools[pool_idx].flags & POOL_BH != 0 {
            self.pool_unlock(pool_idx)?;
            return Err(WorkqueueError::BhPoolUnsupported);
        }
        if !self.is_percpu_pool(pool_idx) {
            self.pool_unlock(pool_idx)?;
            return Err(WorkqueueError::UnboundUnsupported);
        }
        if self.pwqs[pwq_idx].refcnt <= 0 {
            // :2391-2401: the unbound retry leg; a per-cpu pwq with
            // 0 refcnt is the `WARN_ONCE` (never: static pwqs keep
            // refcnt ≥ 1).
            self.pool_unlock(pool_idx)?;
            return Err(WorkqueueError::PwqRefcntZero);
        }
        // :2407 `WARN_ON(!list_empty(&work->entry))` — the PENDING
        // gate + list_del_init disciplines make it unreachable; fail
        // loud on a violation.
        // SAFETY: `work->entry` is a self-linked or linked ListHead
        // (the pin's ownership model).
        if unsafe { !list_empty(work.entry.get() as u64) } {
            self.pool_unlock(pool_idx)?;
            return Err(WorkqueueError::AlreadyLinked);
        }
        // :2410-2411 the color stamp (the queue path never rotates —
        // module header).
        let color = self.pwqs[pwq_idx].work_color as usize;
        self.pwqs[pwq_idx].nr_in_flight[color] += 1;
        let work_flags = work_color_to_flags(color);
        // :2414 `list_empty(&pwq->inactive_works) &&
        // pwq_tryinc_nr_active(pwq, false)`.
        let inactive_empty = unsafe { list_empty(self.pwqs[pwq_idx].inactive_works) };
        if inactive_empty && self.pwq_tryinc_nr_active(pwq_idx, false)? {
            let wl_addr = self.pools[pool_idx].worklist;
            // :2416-2417: first activation refreshes the watchdog.
            if unsafe { list_empty(wl_addr) } {
                self.pools[pool_idx].last_progress_ts = self.jiffies;
            }
            // trace_workqueue_activate_work (config no-op).
            self.insert_work(pwq_idx, work, wl_addr, work_flags)?;
            // :2423 `kick_pool_pick(pool, &wake_task)` + the wake
            // (the scheduler rendezvous — module header).
            self.kick_pool(pool_idx)?;
        } else {
            // :2425-2427 the throttled leg.
            let iw_addr = self.pwqs[pwq_idx].inactive_works;
            self.insert_work(
                pwq_idx,
                work,
                iw_addr,
                work_flags | crate::WORK_STRUCT_INACTIVE,
            )?;
        }
        self.pool_unlock(pool_idx)?; // :2430
        Ok(())
    }

    /// `insert_work()` (workqueue.c:2276-2288): `set_work_pwq`,
    /// `list_add_tail(&work->entry, head)`, `get_pwq(pwq)`.
    fn insert_work(
        &mut self,
        pwq_idx: usize,
        work: &Work,
        head_addr: u64,
        extra_flags: u64,
    ) -> Result<(), WorkqueueError> {
        let pwq_addr = self.pwq_addr(pwq_idx);
        // The intrusive container lookup needs provenance for the whole Work.
        let _ = core::ptr::from_ref(work).expose_provenance();
        work.set_work_pwq(pwq_addr, extra_flags)?;
        // SAFETY: the work's entry + the (self-linked) list head.
        unsafe { list_add_tail(work.entry.get() as u64, head_addr) };
        self.get_pwq(pwq_idx)?;
        Ok(())
    }

    /// `get_pwq()` (workqueue.c:1696-1701): the
    /// `WARN_ON_ONCE(refcnt <= 0)` + `refcnt++`.
    fn get_pwq(&mut self, pwq_idx: usize) -> Result<(), WorkqueueError> {
        self.assert_pool_held(self.pwqs[pwq_idx].pool)?;
        if self.pwqs[pwq_idx].refcnt <= 0 {
            return Err(WorkqueueError::PwqRefcntZero);
        }
        self.pwqs[pwq_idx].refcnt += 1;
        Ok(())
    }

    /// `put_pwq()` (workqueue.c:1710-1716): `--refcnt`; the zero leg
    /// punts the release to `kthread_queue_work(pwq_release_worker,
    /// &pwq->release_work)` — out of slice for the model's static
    /// pwqs (the destroy_workqueue row): fails loud (unreachable by
    /// construction — the get_pwq/pwq_dec_nr_in_flight balance).
    fn put_pwq(&mut self, pwq_idx: usize) -> Result<(), WorkqueueError> {
        self.assert_pool_held(self.pwqs[pwq_idx].pool)?;
        self.pwqs[pwq_idx].refcnt -= 1;
        if self.pwqs[pwq_idx].refcnt == 0 {
            return Err(WorkqueueError::PwqReleasedUnsupported);
        }
        Ok(())
    }

    /// `pwq_tryinc_nr_active()` (workqueue.c:1780-1850): the
    /// `is_percpu_pool` leg (:1791-1793 `obtained = pwq->nr_active <
    /// READ_ONCE(wq->max_active)`) + the shared `out:` leg (`if
    /// (obtained) pwq->nr_active++`). The unbound node-throttle legs
    /// (`plugged`, `wq_node_nr_active`, `tryinc_node_nr_active`, the
    /// pending_pwqs fill) are `WQ_UNBOUND`-only — fail loud.
    fn pwq_tryinc_nr_active(
        &mut self,
        pwq_idx: usize,
        _fill: bool,
    ) -> Result<bool, WorkqueueError> {
        let pool_idx = self.pwqs[pwq_idx].pool;
        self.assert_pool_held(pool_idx)?;
        if !self.is_percpu_pool(pool_idx) {
            return Err(WorkqueueError::UnboundUnsupported);
        }
        let obtained = self.pwqs[pwq_idx].nr_active < self.wq.max_active;
        if obtained {
            self.pwqs[pwq_idx].nr_active += 1;
        }
        Ok(obtained)
    }

    /// `kick_pool()` (workqueue.c:1339-1350): `kick_pool_pick` + the
    /// deferred `wake_up_process(wake_task)` — the model marks the
    /// picked worker `wake_pending` (the kthread body runs at
    /// [`WorkqueueState::worker_run`]).
    fn kick_pool(&mut self, pool_idx: usize) -> Result<(), WorkqueueError> {
        if let Some(w) = self.kick_pool_pick(pool_idx)? {
            self.workers[w].wake_pending = true;
        }
        Ok(())
    }

    /// `kick_pool_pick()` (workqueue.c:1275-1302): `need_more_worker`
    /// && an idle worker exists; the `POOL_BH` leg fails loud;
    /// `pool->last_woken_worker = worker` (:1301). The CONFIG_SMP
    /// affinity-repackage leg (:1288-1300) is unbound-pool machinery
    /// (`attrs->__pod_cpumask` — a per-cpu pool's mask is {cpu}, the
    /// leg is a no-op there).
    fn kick_pool_pick(&mut self, pool_idx: usize) -> Result<Option<usize>, WorkqueueError> {
        self.assert_pool_held(pool_idx)?;
        let w = self.first_idle_worker(pool_idx);
        if !self.need_more_worker(pool_idx) || w.is_none() {
            return Ok(None);
        }
        if self.pools[pool_idx].flags & POOL_BH != 0 {
            return Err(WorkqueueError::BhPoolUnsupported); // kick_bh_pool
        }
        let widx = w.unwrap();
        self.pools[pool_idx].last_woken_worker = widx;
        Ok(Some(widx))
    }

    /// `first_idle_worker()` (workqueue.c:1034-1040): the head of
    /// `pool->idle_list` — the model scans the pool's workers for
    /// `WORKER_IDLE` (the nr_workers=1 reduction).
    fn first_idle_worker(&self, pool_idx: usize) -> Option<usize> {
        (0..N)
            .find(|&i| self.workers[i].pool == pool_idx && self.workers[i].flags & WORKER_IDLE != 0)
    }

    /// `need_more_worker()` (workqueue.c:952-954): work queued and
    /// no one running.
    fn need_more_worker(&self, pool_idx: usize) -> bool {
        let wl = self.pools[pool_idx].worklist;
        (!unsafe { list_empty(wl) }) && self.pools[pool_idx].nr_running == 0
    }

    /// `may_start_working()` (workqueue.c:958-961): `pool->nr_idle`.
    fn may_start_working(&self, pool_idx: usize) -> bool {
        self.pools[pool_idx].nr_idle > 0
    }

    /// `keep_working()` (workqueue.c:964-967): work remains and at
    /// most one worker runs.
    fn keep_working(&self, pool_idx: usize) -> bool {
        let wl = self.pools[pool_idx].worklist;
        (!unsafe { list_empty(wl) }) && self.pools[pool_idx].nr_running <= 1
    }

    // -----------------------------------------------------------------------
    // The execution side
    // -----------------------------------------------------------------------

    /// `find_worker_executing_work()` (workqueue.c:1129-1142): the
    /// busy-worker match `current_work == work && current_func ==
    /// work->func` (the `busy_hash` bucket walk reduced to the pool
    /// scan — module header). Err(NotBusy) = the pin's NULL return.
    fn find_worker_executing_work(
        &self,
        pool_idx: usize,
        work: &Work,
    ) -> Result<usize, WorkqueueError> {
        let waddr = work as *const Work as u64;
        (0..N)
            .find(|&i| {
                self.workers[i].pool == pool_idx
                    && self.workers[i].current_work == Some(waddr)
                    && self.workers[i].current_func == work.func
            })
            .ok_or(WorkqueueError::NotBusy)
    }

    /// `worker_leave_idle()` (workqueue.c:1085-1094): the
    /// `WARN_ON_ONCE(!(flags & WORKER_IDLE))` +
    /// `worker_clr_flags(WORKER_IDLE)` + `pool->nr_idle--` + the
    /// idle-list `list_del_init` (the flag model — module header).
    fn worker_leave_idle(&mut self, widx: usize) -> Result<(), WorkqueueError> {
        if self.workers[widx].flags & WORKER_IDLE == 0 {
            return Err(WorkqueueError::NotIdle);
        }
        self.worker_clr_flags(widx, WORKER_IDLE);
        let p = self.workers[widx].pool;
        self.pools[p].nr_idle -= 1;
        Ok(())
    }

    /// `worker_enter_idle()` (workqueue.c:1052-1068): the two
    /// `WARN_ON_ONCE` legs + `flags |= WORKER_IDLE` +
    /// `pool->nr_idle++` + `last_active = jiffies`.
    fn worker_enter_idle(&mut self, widx: usize) -> Result<(), WorkqueueError> {
        if self.workers[widx].flags & WORKER_IDLE != 0 {
            return Err(WorkqueueError::AlreadyIdle);
        }
        self.workers[widx].flags |= WORKER_IDLE;
        let p = self.workers[widx].pool;
        self.pools[p].nr_idle += 1;
        self.workers[widx].last_active = self.jiffies;
        Ok(())
    }

    /// `worker_set_flags()` (workqueue.c:992-1011): a
    /// running→NOT_RUNNING transition drops `nr_running`; set flags.
    fn worker_set_flags(&mut self, widx: usize, flags: u32) {
        let p = self.workers[widx].pool;
        if flags & WORKER_NOT_RUNNING != 0 && self.workers[widx].flags & WORKER_NOT_RUNNING == 0 {
            self.pools[p].nr_running -= 1;
        }
        self.workers[widx].flags |= flags;
    }

    /// `worker_clr_flags()` (workqueue.c:1014-1032): clear; a
    /// NOT_RUNNING→running transition raises `nr_running`.
    fn worker_clr_flags(&mut self, widx: usize, flags: u32) {
        let p = self.workers[widx].pool;
        let oflags = self.workers[widx].flags;
        self.workers[widx].flags &= !flags;
        if flags & WORKER_NOT_RUNNING != 0
            && oflags & WORKER_NOT_RUNNING != 0
            && self.workers[widx].flags & WORKER_NOT_RUNNING == 0
        {
            self.pools[p].nr_running += 1;
        }
    }

    /// `assign_work()` (workqueue.c:1203-1224): the
    /// `mayday_cursor_func` cursor leg (:1210 — the cursor work is
    /// never created, module header; the comparison operand is
    /// [`mayday_cursor_func_addr`]), the collision leg
    /// (`find_worker_executing_work` → `move_linked_works` onto the
    /// BUSY worker's scheduled list, return false), else
    /// `move_linked_works` onto `worker->scheduled`, return true.
    fn assign_work(
        &mut self,
        work_addr: u64,
        widx: usize,
        nextp: Option<&mut u64>,
    ) -> Result<bool, WorkqueueError> {
        // SAFETY: the worklist's Work (the C's ownership model).
        let work = unsafe { work_ref(work_addr) };
        if work.func == mayday_cursor_func_addr() {
            // :1211 `WARN_ON_ONCE(worker->rescue_wq)` — no rescuers;
            // unreachable by construction.
            return Err(WorkqueueError::RescuerUnsupported);
        }
        let pool_idx = self.workers[widx].pool;
        if let Ok(collision) = self.find_worker_executing_work(pool_idx, work) {
            let sched = self.workers[collision].scheduled;
            self.move_linked_works(work_addr, sched, nextp)?;
            return Ok(false);
        }
        let sched = self.workers[widx].scheduled;
        self.move_linked_works(work_addr, sched, nextp)?;
        Ok(true)
    }

    /// `move_linked_works()` (workqueue.c:1163-1178): move `work`
    /// and the `WORK_STRUCT_LINKED`-chained successors via
    /// `list_move_tail` onto `head`; `*nextp` = the first entry after
    /// the chain (the :1176-1177 leg — the rescuer callers only; this
    /// model always passes None).
    fn move_linked_works(
        &mut self,
        work_addr: u64,
        head_addr: u64,
        nextp: Option<&mut u64>,
    ) -> Result<(), WorkqueueError> {
        let mut work = work_addr;
        loop {
            // SAFETY: the chain walks linked entries of live works
            // (the LINKED discipline is the barrier insert).
            let (next, linked) = unsafe {
                let e = ((work + ENTRY_OFF) as usize as *const ListHead).read();
                let linked = work_ref(work).data() & crate::WORK_STRUCT_LINKED != 0;
                (e.next, linked)
            };
            unsafe { list_move_tail(work + ENTRY_OFF, head_addr) };
            if !linked {
                if let Some(p) = nextp {
                    *p = work_of_entry(next);
                }
                return Ok(());
            }
            work = work_of_entry(next);
        }
    }

    // -----------------------------------------------------------------------
    // The completion accounting
    // -----------------------------------------------------------------------

    /// `pwq_dec_nr_in_flight()` (workqueue.c:2078-2099): the
    /// `!INACTIVE → pwq_dec_nr_active` leg, `nr_in_flight[color]--`,
    /// the `flush_color` completion leg (fails loud — the
    /// flush_workqueue machinery that arms it is the flush row) and
    /// `put_pwq`.
    fn pwq_dec_nr_in_flight(
        &mut self,
        pwq_idx: usize,
        work_data: u64,
    ) -> Result<(), WorkqueueError> {
        let color = get_work_color(work_data);
        if work_data & crate::WORK_STRUCT_INACTIVE == 0 {
            self.pwq_dec_nr_active(pwq_idx)?;
        }
        self.pwqs[pwq_idx].nr_in_flight[color] -= 1;
        if self.pwqs[pwq_idx].flush_color == color as i32 {
            // :2090-2097 — the `complete(&wq->wq->first_flusher
            // ->done)` sweep leg: out of slice (module header).
            return Err(WorkqueueError::FlushColorArmed);
        }
        self.put_pwq(pwq_idx)?;
        Ok(())
    }

    /// `pwq_dec_nr_active()` (workqueue.c:2017-2032): `nr_active--`;
    /// the per-cpu leg → `pwq_activate_first_inactive(pwq, false)`;
    /// the unbound `nna` legs fail loud (per-cpu pools only).
    fn pwq_dec_nr_active(&mut self, pwq_idx: usize) -> Result<(), WorkqueueError> {
        let pool_idx = self.pwqs[pwq_idx].pool;
        self.assert_pool_held(pool_idx)?;
        self.pwqs[pwq_idx].nr_active -= 1;
        if !self.is_percpu_pool(pool_idx) {
            return Err(WorkqueueError::UnboundUnsupported);
        }
        self.pwq_activate_first_inactive(pwq_idx, false)?;
        Ok(())
    }

    /// `pwq_activate_first_inactive()` (workqueue.c:1863-1875): the
    /// first `inactive_works` entry + a re-granted slot →
    /// `__pwq_activate_work`.
    fn pwq_activate_first_inactive(
        &mut self,
        pwq_idx: usize,
        fill: bool,
    ) -> Result<bool, WorkqueueError> {
        let iw = self.pwqs[pwq_idx].inactive_works;
        if let Some(work_addr) = unsafe { list_first_entry_or_null(iw) } {
            if self.pwq_tryinc_nr_active(pwq_idx, fill)? {
                self.__pwq_activate_work(pwq_idx, work_addr)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// `__pwq_activate_work()` (workqueue.c:1746-1757): the
    /// `WARN_ON_ONCE(!(*wdb & WORK_STRUCT_INACTIVE))`, the watchdog
    /// refresh, `move_linked_works(work, &pwq->pool->worklist,
    /// NULL)`, `__clear_bit(INACTIVE)`. No kick: the caller is a
    /// completion leg of the running worker, whose `keep_working`
    /// loop picks the newly active item (the pin's design).
    fn __pwq_activate_work(
        &mut self,
        pwq_idx: usize,
        work_addr: u64,
    ) -> Result<(), WorkqueueError> {
        let pool_idx = self.pwqs[pwq_idx].pool;
        // SAFETY: the inactive_works entry (a live queued Work).
        let work = unsafe { work_ref(work_addr) };
        if work.data() & crate::WORK_STRUCT_INACTIVE == 0 {
            return Err(WorkqueueError::InactiveMissing);
        }
        let wl = self.pools[pool_idx].worklist;
        if unsafe { list_empty(wl) } {
            self.pools[pool_idx].last_progress_ts = self.jiffies;
        }
        self.move_linked_works(work_addr, wl, None)?;
        work.clear_inactive();
        Ok(())
    }

    // -----------------------------------------------------------------------
    // The cancellation family
    // -----------------------------------------------------------------------

    /// `try_to_grab_pending()` (workqueue.c:2136-2230) minus the
    /// delayed leg (:2145-2156 — the timers slice,
    /// [`WorkqueueError::DelayedUnsupported`]). Returns `0` (wasn't
    /// pending) or `1` (stolen off the pwq: the
    /// `set_work_pool_and_keep_pending` leg :2216 +
    /// `pwq_dec_nr_in_flight` :2218); `EAGAIN` marks the pin's
    /// transient window (unreachable single-threaded —
    /// [`WorkqueueState::work_grab_pending` fails loud on it).
    /// The pin's `local_irq_save` (:2142) window is LEFT OPEN for
    /// the 0/1 legs (the callers restore — `__cancel_work` :4558,
    /// `enable_work` :4712, and the -EAGAIN leg :2228).
    fn try_to_grab_pending(&mut self, work: &Work, cflags: u32) -> Result<i32, WorkqueueError> {
        if cflags & WORK_CANCEL_DELAYED != 0 {
            return Err(WorkqueueError::DelayedUnsupported);
        }
        self.irq_save()?; // :2142 local_irq_save
                          // :2159 `if (!test_and_set_bit(PENDING)) return 0;`
        if !work.test_and_set_pending() {
            return Ok(0);
        }
        // :2169-2173 `pool = get_work_pool(work); if (!pool) goto
        // fail;` (fail → -EAGAIN + irq_restore; the window-closed
        // error is surfaced by work_grab_pending as GrabStuck — the
        // window is closed here for the witness).
        let pool_idx = match self.get_work_pool(work)? {
            Some(p) => p,
            None => {
                self.irq_restore()?;
                return Ok(EAGAIN);
            }
        };
        self.pool_lock(pool_idx)?; // :2175 raw_spin_lock
        if let Some(pwq_addr) = work.get_work_pwq_addr() {
            if let Ok(pwq_idx) = self.pwq_idx_of(pwq_addr) {
                if self.pwqs[pwq_idx].pool == pool_idx {
                    let work_addr = work as *const Work as u64;
                    let work_data = work.data();
                    // :2186 debug_work_deactivate — config no-op.
                    if work_data & crate::WORK_STRUCT_INACTIVE != 0 {
                        // :2188-2190 `move_linked_works(work,
                        // &pwq->pool->worklist, NULL)` (an INACTIVE
                        // steal re-queues the chain onto the pool
                        // list).
                        let wl = self.pools[pool_idx].worklist;
                        self.move_linked_works(work_addr, wl, None)?;
                    }
                    // :2192 list_del_init(&work->entry).
                    unsafe { list_del_init(work_addr + ENTRY_OFF) };
                    // :2193-2196 the `__WQ_ORDERED` offq_pool leg —
                    // never (the model wq is not ordered).
                    if self.wq.flags & ORDERED_SENTINEL != 0 {
                        self.pool_unlock(pool_idx)?;
                        self.irq_restore()?;
                        return Err(WorkqueueError::OrderedUnsupported);
                    }
                    // :2197-2198 set_work_pool_and_keep_pending
                    // (offq_pool->id, pool_offq_flags(offq_pool)).
                    let offq_flags = self.pool_offq_flags(pool_idx);
                    work.set_work_pool_and_keep_pending(self.pools[pool_idx].id, offq_flags)?;
                    // :2198 pwq_dec_nr_in_flight(pwq, work_data).
                    self.pwq_dec_nr_in_flight(pwq_idx, work_data)?;
                    // :2199 raw_spin_unlock(&pool->lock) — the pin
                    // returns 1 with IRQs still off (:2200-2202, the
                    // callers restore).
                    self.pool_unlock(pool_idx)?;
                    return Ok(1);
                }
            }
        }
        // :2221-2231 the pool-mismatch fail leg:
        // unlock; rcu_unlock; local_irq_restore; -EAGAIN.
        self.pool_unlock(pool_idx)?;
        self.irq_restore()?;
        Ok(EAGAIN)
    }

    /// `work_grab_pending()` (the `while ((ret =
    /// try_to_grab_pending(...)) == -EAGAIN);` spin of
    /// workqueue.c:4507-4521's callers): the EAGAIN window has no
    /// model realization (queueing is IRQ-atomic — the pin's own
    /// `lockdep_assert_irqs_disabled` guarantee); a hit fails loud
    /// rather than faking a spin.
    fn work_grab_pending(&mut self, work: &Work, cflags: u32) -> Result<i32, WorkqueueError> {
        let ret = self.try_to_grab_pending(work, cflags)?;
        if ret == EAGAIN {
            return Err(WorkqueueError::GrabStuck);
        }
        Ok(ret)
    }

    /// `__cancel_work()` (workqueue.c:4543-4560): grab; the offq
    /// unpack + (`WORK_CANCEL_DISABLE` → `work_offqd_disable`);
    /// `set_work_pool_and_clear_pending`; `local_irq_restore`; the
    /// pin's `ret != 0`.
    fn __cancel_work(&mut self, work: &Work, cflags: u32) -> Result<bool, WorkqueueError> {
        let ret = self.work_grab_pending(work, cflags)?;
        let mut offqd = work_offqd_unpack(work.data())?;
        if cflags & WORK_CANCEL_DISABLE != 0 && !work_offqd_disable(&mut offqd) {
            return Err(WorkqueueError::DisableOverflow);
        }
        work.set_work_pool_and_clear_pending(offqd.pool_id, work_offqd_pack_flags(&offqd))?;
        self.irq_restore()?; // :4558 local_irq_restore
        Ok(ret != 0)
    }

    // -----------------------------------------------------------------------
    // The completion family (flush_work + the wq_barrier)
    // -----------------------------------------------------------------------

    /// `start_flush_work()` (workqueue.c:4356-4409): the `!pool` leg
    /// → false (nothing to wait for); the PWQ leg (a pwq whose pool
    /// mismatches → already_gone); the off-queue leg
    /// (`find_worker_executing_work` — an executing target is
    /// flushed behind its worker; the model's synchronous drain
    /// leaves no between-ops executor, module header);
    /// `check_flush_dependency` (:4384 → :4118's
    /// `from_cancel || WQ_MEM_RECLAIM` early-return — the model wq
    /// is WQ_PERCPU so the cross-wq warning legs are walked only for
    /// a flush from a work func, which the model's corpus excludes
    /// (recorded)); then `insert_wq_barrier(pwq, barr, work, worker)`
    /// and true. The pin's lock is `raw_spin_lock_irq(&pool->lock)`
    /// (:4370)/`raw_spin_unlock_irq` (:4400/:4406).
    fn start_flush_work(
        &mut self,
        work: &Work,
        barr: &mut WqBarrier,
        from_cancel: bool,
    ) -> Result<bool, WorkqueueError> {
        let pool_idx = match self.get_work_pool(work)? {
            Some(p) => p,
            None => return Ok(false), // :4362-4366
        };
        self.pool_lock(pool_idx)?;
        self.irq_save()?; // :4370 raw_spin_lock_irq
        let (pwq_idx, worker_opt) = if let Some(pwq_addr) = work.get_work_pwq_addr() {
            match self.pwq_idx_of(pwq_addr) {
                Ok(p) if self.pwqs[p].pool == pool_idx => (p, None),
                _ => {
                    self.pool_unlock(pool_idx)?; // already_gone
                    self.irq_restore()?;
                    return Ok(false);
                }
            }
        } else {
            // :4377-4381 `worker = find_worker_executing_work(pool,
            // work); if (!worker) goto already_gone; pwq =
            // worker->current_pwq;`
            match self.find_worker_executing_work(pool_idx, work) {
                Ok(w) => (self.workers[w].current_pwq, Some(w)),
                Err(_) => {
                    self.pool_unlock(pool_idx)?;
                    self.irq_restore()?;
                    return Ok(false);
                }
            }
        };
        // A synchronous drain cannot wait for its own worker. Reject
        // before publishing a stack barrier that could outlive this call.
        if self.workers[pool_idx].current_work.is_some() {
            self.pool_unlock(pool_idx)?;
            self.irq_restore()?;
            return Err(WorkqueueError::FlushStuck);
        }
        let _ = from_cancel; // :4384 check_flush_dependency's legs (module header)
                             // :4385 insert_wq_barrier(pwq, barr, work, worker).
        self.insert_wq_barrier(pwq_idx, barr, work as *const Work as u64, worker_opt)?;
        // :4400 raw_spin_unlock_irq.
        self.pool_unlock(pool_idx)?;
        self.irq_restore()?;
        Ok(true)
    }

    /// `insert_wq_barrier()` (workqueue.c:3974-4031): the on-stack
    /// INIT_WORK leg (`init_work(wq_barrier_func)`) +
    /// `__set_bit(PENDING)` + `init_completion` + `barr->task =
    /// current` (informational) + the `WORK_STRUCT_INACTIVE` flag;
    /// the executing-target case (head = `worker->scheduled.next`,
    /// color = `worker->current_color`) vs the queued-target case
    /// (head = `target->entry.next`, inherit the target's LINKED and
    /// color, LINK the target); `pwq->nr_in_flight[color]++`; the
    /// color flags; `insert_work(pwq, &barr->work, head,
    /// work_flags)`.
    ///
    /// The barrier is the CALLER's stack object (the pin's `struct
    /// wq_barrier barr` in `__flush_work`): it must outlive this call
    /// until the completion (the flush leg below holds it).
    fn insert_wq_barrier(
        &mut self,
        pwq_idx: usize,
        barr: &mut WqBarrier,
        target_addr: u64,
        worker: Option<usize>,
    ) -> Result<(), WorkqueueError> {
        // INIT_WORK_ONSTACK_KEY (:3982 — the LOCKDEP/DEBUG-off legs
        // are __INIT_WORK + nothing):
        barr.work.init_work(wq_barrier_func_addr());
        barr.work.set_pending(); // :3983 __set_bit(PENDING)
        barr.done = Completion::new(); // :3984 init_completion_map
        barr.task = usize::MAX; // :3985 barr->task = current (info)
        let mut work_flags = crate::WORK_STRUCT_INACTIVE; // :3987
        let (head_addr, work_color) = match worker {
            Some(w) => {
                // :3989-3992: right after the target on the running
                // worker's scheduled list.
                (
                    // SAFETY: pinned scheduled head, accessed under pool lock.
                    unsafe { (*(self.workers[w].scheduled as *const ListHead)).next },
                    self.workers[w].current_color.max(0) as usize,
                )
            }
            None => {
                // :3993-4000: right after the queued target; inherit
                // the target's LINKED; its color; LINK the target.
                let (head, color, linked) = unsafe {
                    let e = ((target_addr + ENTRY_OFF) as usize as *const ListHead).read();
                    let d = work_ref(target_addr).data();
                    (e.next, get_work_color(d), d & crate::WORK_STRUCT_LINKED)
                };
                work_flags |= linked; // :3997
                                      // SAFETY: the target is queued (alive by the PENDING
                                      // discipline).
                unsafe { work_ref(target_addr) }.set_linked(); // :3999
                (head, color)
            }
        };
        self.pwqs[pwq_idx].nr_in_flight[work_color] += 1; // :4021
        work_flags |= work_color_to_flags(work_color); // :4022

        // The completion callback recovers the entire barrier via
        // container_of. Expose the shared parent, including done's Cell.
        let _ = core::ptr::from_ref(&*barr).expose_provenance();
        self.insert_work(pwq_idx, &barr.work, head_addr, work_flags)?; // :4023
        Ok(())
    }
}

impl<const N: usize> WorkqueueState<N> {
    pub fn new_system_percpu() -> Self {
        Self {
            heads: core::array::from_fn(|_| QueueHeads::new()),
            inner: RefCell::new(PoolState::new_system_percpu()),
            _pin: PhantomPinned,
        }
    }

    /// Initialize the intrusive heads exactly once at their final address.
    pub fn init_pinned(self: Pin<&Self>) {
        let mut state = self.inner.borrow_mut();
        if !state.pinned {
            state.init_pinned(&self.heads);
        }
    }

    pub fn view(&self) -> Ref<'_, PoolState<N>> {
        self.inner.borrow()
    }

    pub fn set_current_cpu(&self, cpu: usize) {
        self.inner.borrow_mut().current_cpu = cpu;
    }

    pub fn set_max_active(&self, limit: i32) {
        assert!(limit > 0);
        self.inner.borrow_mut().wq.max_active = limit;
    }

    /// Update `wq->name` using `WQ_NAME_LEN` NUL-terminated truncation.
    pub fn set_wq_name(&self, name: &[u8]) {
        self.inner.borrow_mut().wq.name = copy_cstr::<WQ_NAME_LEN>(name);
    }

    /// Model an existing lock window. A conflicting operation must
    /// preserve the outer lock and restore its own IRQ state.
    pub fn with_pool_lock<T>(
        &self,
        pool: usize,
        run: impl FnOnce() -> T,
    ) -> Result<T, WorkqueueError> {
        if pool >= N {
            return Err(WorkqueueError::CpuOutOfRange);
        }
        self.inner.borrow_mut().pool_lock(pool)?;
        let result = run();
        self.inner.borrow_mut().pool_unlock(pool)?;
        Ok(result)
    }

    /// `queue_work(wq, work)` (workqueue.h:697-701 →
    /// `queue_work_on(WORK_CPU_UNBOUND, wq, work)`) — and hence the
    /// `schedule_work(work)` leg (workqueue.h:759-761:
    /// `queue_work(system_percpu_wq, work)`) for the vfree_deferred
    /// consumer (mm/vmalloc.c:3438).
    ///
    /// # Safety
    /// Initialize in place with a valid extern C worker. Keep work and
    /// its callback storage stationary, live and exclusively owned by
    /// this queue through cancellation or completion, including requeues.
    /// Do not mutate the data word or links outside the queue protocol.
    pub unsafe fn queue_work(&self, work: *mut Work) -> Result<bool, WorkqueueError> {
        self.queue_work_on(crate::WORK_CPU_UNBOUND, work)
    }

    /// `queue_work_on()` (workqueue.c:2501-2518): `local_irq_save`;
    /// the `!test_and_set_bit(PENDING) && !clear_pending_if_disabled`
    /// once-queue gate → `__queue_work`; `local_irq_restore`; `ret`.
    ///
    /// # Safety
    /// Initialize in place with a valid extern C worker. Keep work and
    /// its callback storage stationary, live and exclusively owned by
    /// this queue through cancellation or completion, including requeues.
    /// Do not mutate the data word or links outside the queue protocol.
    pub unsafe fn queue_work_on(
        &self,
        cpu: usize,
        work: *mut Work,
    ) -> Result<bool, WorkqueueError> {
        let mut state = self.inner.borrow_mut();
        state.assert_pinned()?;
        let target = if cpu == crate::WORK_CPU_UNBOUND {
            state.current_cpu
        } else {
            cpu
        };
        if target >= N {
            return Err(WorkqueueError::CpuOutOfRange);
        }
        // SAFETY: the caller owns the stationary, initialized work.
        let work = unsafe { &*work };
        state.irq_save()?;
        let saved_lock = state.locked_pool;
        let ret = if work.test_and_set_pending() {
            Ok(false)
        } else {
            let result = state.clear_pending_if_disabled(work).and_then(|disabled| {
                if disabled {
                    Ok(false)
                } else {
                    state.__queue_work(cpu, work).map(|()| true)
                }
            });
            if result.is_err() {
                // All rejecting gates precede publication. Undo only the
                // bit claimed by this attempt, preserving off-queue flags.
                work.data.fetch_and(
                    !crate::WORK_STRUCT_PENDING,
                    core::sync::atomic::Ordering::SeqCst,
                );
                state.locked_pool = saved_lock;
            }
            result
        };
        state.irq_restore()?;
        ret
    }

    /// The modeled `worker_thread` kthread body (workqueue.c:3515-
    /// 3560): the lock-ordered drain. The kthread shell
    /// (`set_pf_worker`, the `WORKER_DIE` exit, `schedule()`) is the
    /// scheduler slice; `manage_workers` is reduced (the
    /// `!may_start_working` leg continues with the awake worker alone
    /// — module header). Runs the
    /// pool's pending FIFO to exhaustion (the pin's `do {} while
    /// (keep_working)` :3540-3549). The executing cpu becomes the
    /// pool's cpu (the per-cpu pool's kthread is cpu-pinned — the
    /// `process_one_work` :3317-3318 WARN leg checks exactly that).
    pub fn worker_run(&self, pool_idx: usize) -> Result<usize, WorkqueueError> {
        let mut state = self.inner.borrow_mut();
        state.assert_pinned()?;
        if pool_idx >= N {
            return Err(WorkqueueError::CpuOutOfRange);
        }
        let saved_cpu = core::mem::replace(&mut state.current_cpu, pool_idx);
        let widx = pool_idx; // the nr_workers=1 identity
        let mut total = 0usize;
        drop(state);
        let res = self.worker_run_inner(pool_idx, widx, &mut total);
        self.inner.borrow_mut().current_cpu = saved_cpu;
        res?;
        Ok(total)
    }

    /// The `worker_thread` :3520-3557 body (the raw_spin_lock_irq
    /// window; the error paths restore the witness like the pin's
    /// unlock legs).
    fn worker_run_inner(
        &self,
        pool_idx: usize,
        widx: usize,
        total: &mut usize,
    ) -> Result<(), WorkqueueError> {
        let mut state = self.inner.borrow_mut();
        state.pool_lock(pool_idx)?; // :3520 raw_spin_lock_irq
        state.irq_save()?;
        if state.workers[widx].flags & WORKER_DIE != 0 {
            // :3522-3528 the DIE exit (worker lifecycle reduction).
            state.pool_unlock(pool_idx)?;
            state.irq_restore()?;
            return Err(WorkqueueError::WorkerDying);
        }
        state.worker_leave_idle(widx)?; // :3531
                                        // :3533 `recheck: if (!need_more_worker(pool)) goto sleep;`
        if !state.need_more_worker(pool_idx) {
            state.worker_enter_idle(widx)?; // :3551
            state.pool_unlock(pool_idx)?; // :3556
            state.irq_restore()?;
            return Ok(());
        }
        // :3536 `if (unlikely(!may_start_working(pool)) &&
        // manage_workers(worker)) goto recheck;` — manage_workers is
        // worker CREATION (the scheduler slice): the model skips the
        // spawn and the recheck (the pin's manage_workers()==false
        // continuation) — the awake worker serves the pool alone,
        // the normal system_percpu_wq case after it left idle.
        let _ = state.may_start_working(pool_idx);
        // :3538 `WARN_ON_ONCE(!list_empty(&worker->scheduled))`.
        let sched = state.workers[widx].scheduled;
        if unsafe { !list_empty(sched) } {
            state.pool_unlock(pool_idx)?;
            state.irq_restore()?;
            return Err(WorkqueueError::ScheduledNotEmpty);
        }
        state.worker_clr_flags(widx, WORKER_PREP | WORKER_REBOUND); // :3539
        loop {
            // :3541-3542 the worklist head (the loop invariant keeps
            // it non-empty).
            let wl = state.pools[pool_idx].worklist;
            let work_addr = unsafe { list_first_entry(wl) };
            if state.assign_work(work_addr, widx, None)? {
                drop(state);
                *total += self.process_scheduled_works(widx)?;
                state = self.inner.borrow_mut();
            }
            if !state.keep_working(pool_idx) {
                break;
            }
        }
        state.worker_set_flags(widx, WORKER_PREP); // :3550
                                                   // :3551-3557 `sleep: worker_enter_idle(worker);
                                                   // __set_current_state(TASK_IDLE); raw_spin_unlock_irq;
                                                   // schedule()` — the model's worker returns to idle.
        state.worker_enter_idle(widx)?;
        state.pool_unlock(pool_idx)?;
        state.irq_restore()?;
        state.workers[widx].wake_pending = false;
        Ok(())
    }

    /// `process_scheduled_works()` (workqueue.c:3478-3491): drain
    /// `worker->scheduled` (the first exec refreshes the watchdog ts)
    /// via `process_one_work`.
    fn process_scheduled_works(&self, widx: usize) -> Result<usize, WorkqueueError> {
        let mut n = 0usize;
        let mut first = true;
        loop {
            let mut state = self.inner.borrow_mut();
            let sched = state.workers[widx].scheduled;
            let work_addr = match unsafe { list_first_entry_or_null(sched) } {
                Some(a) => a,
                None => break,
            };
            if first {
                let p = state.workers[widx].pool;
                let now = state.jiffies;
                state.pools[p].last_progress_ts = now;
                first = false;
            }
            drop(state);
            self.process_one_work(widx, work_addr)?;
            n += 1;
        }
        Ok(n)
    }

    /// `process_one_work()` (workqueue.c:3295-3453) — the execution
    /// pipeline: the busy identity stores (:3310-3316 `hash_add` +
    /// `current_work/func/pwq/at`), the color stamp (:3331), the desc
    /// copy (:3337), `list_del_init(&work->entry)` (:3339),
    /// `kick_pool_pick` (:3336) and the CRITICAL
    /// `set_work_pool_and_clear_pending(pool->id,
    /// pool_offq_flags(pool))` (:3338) BEFORE unlocking and calling
    /// `worker->current_func(work)` (:3360) — the
    /// re-queue-during-exec discipline. Post-func:
    /// `stats[PWQ_STAT_COMPLETED]` (:3363), the current_* clears +
    /// `hash_del` (:3446-3451), `pwq_dec_nr_in_flight` (:3452).
    ///
    /// The lock window mirrors the pin's `__releases(&pool->lock)`
    /// `__acquires(&pool->lock)`: `raw_spin_unlock_irq` (:3342)
    /// around the call, `raw_spin_lock_irq` (:3362) after.
    fn process_one_work(&self, widx: usize, work_addr: u64) -> Result<(), WorkqueueError> {
        // SAFETY: the assigned work stays alive (PENDING keeps the
        // owner committed — the C's ownership model).
        let work = unsafe { work_ref(work_addr) };
        let mut state = self.inner.borrow_mut();
        let pool_idx = state.workers[widx].pool;
        state.assert_pool_held(pool_idx)?;
        // :3317-3318 `WARN_ON_ONCE(!(pool->flags &
        // POOL_DISASSOCIATED) && raw_smp_processor_id() !=
        // pool->cpu)`.
        if state.pools[pool_idx].flags & POOL_DISASSOCIATED == 0
            && state.current_cpu != state.pools[pool_idx].cpu
        {
            return Err(WorkqueueError::CpuMismatch);
        }
        // debug_work_deactivate (DEBUG_OBJECTS_WORK off — no-op).
        // :3299 `struct pool_workqueue *pwq = get_work_pwq(work)` (a
        // queued assignment always has one — :3279's assign).
        let pwq_addr = work.get_work_pwq_addr().ok_or(WorkqueueError::PwqNone)?;
        let pwq_idx = state.pwq_idx_of(pwq_addr)?;
        // :3310-3316 the busy identity (the busy-scan model — module
        // header).
        state.workers[widx].current_work = Some(work_addr);
        state.workers[widx].current_func = work.func;
        state.workers[widx].current_pwq = pwq_idx;
        // :3317 `if (worker->task) current_at = ...` — no task.
        state.workers[widx].current_start = state.jiffies;
        let work_data = work.data();
        state.workers[widx].current_color = get_work_color(work_data) as i32;
        // :3337 `strscpy(worker->desc, pwq->wq->name,
        // WORKER_DESC_LEN)`.
        state.workers[widx].desc = copy_cstr::<WORKER_DESC_LEN>(&state.wq.name);
        // :3339 list_del_init(&work->entry).
        unsafe { list_del_init(work_addr + ENTRY_OFF) };
        // :3334-3335 `if (unlikely(pwq->wq->flags &
        // WQ_CPU_INTENSIVE)) worker_set_flags(...)` — the model wq is
        // not CPU_INTENSIVE (the check, not the leg).
        // :3336 kick_pool_pick(pool, &wake_task) — the deferred wake
        // marks the worker (the kthread rendezvous).
        state.kick_pool_pick(pool_idx)?;
        // :3338 — the PENDING clear BEFORE the func runs (a re-queue
        // from inside the call lands as a fresh queue).
        let pool_offq = state.pool_offq_flags(pool_idx);
        work.set_work_pool_and_clear_pending(state.pools[pool_idx].id, pool_offq)?;
        state.pwqs[pwq_idx].stats[PWQ_STAT_STARTED] += 1;
        // :3342 raw_spin_unlock_irq(&pool->lock) + the wake_task leg.
        state.pool_unlock(pool_idx)?;
        state.irq_restore()?;
        // :3343-3344 `if (wake_task) wake_up_process(wake_task)` —
        // marked (module header).
        // :3360 `worker->current_func(work)` — the pin's indirect
        // call. SAFETY: the func operand is the caller's
        // `work_func_t` installed by INIT_WORK (the vfree deferred
        // leg; the barrier's [`crate::pool::wq_barrier_func`]); a
        // callee may re-enter the queue legs (PENDING was just
        // cleared — the pin's design); no reference into state or
        // caller memory is held across the call.
        let func = state.workers[widx].current_func;
        drop(state);
        unsafe {
            let func: unsafe extern "C" fn(*mut Work) = core::mem::transmute(func as *const ());
            func(work_addr as usize as *mut Work);
        }
        let mut state = self.inner.borrow_mut();
        // :3362 raw_spin_lock_irq(&pool->lock).
        state.pool_lock(pool_idx)?;
        state.irq_save()?;
        state.pwqs[pwq_idx].stats[PWQ_STAT_COMPLETED] += 1;
        // :3446 `worker_clr_flags(worker, WORKER_CPU_INTENSIVE)` —
        // never set; the call is faithful.
        state.worker_clr_flags(widx, WORKER_CPU_INTENSIVE);
        state.workers[widx].last_func = func;
        // :3448 hash_del(&worker->hentry) + the current_* clears
        // (:3449-3451).
        state.workers[widx].current_work = None;
        state.workers[widx].current_func = 0;
        state.workers[widx].current_pwq = usize::MAX;
        state.workers[widx].current_color = i32::MAX;
        // :3452 pwq_dec_nr_in_flight(pwq, work_data) — the pwq
        // captured at :3299 (the data word lost the pwq at :3338;
        // the pin's local variable).
        state.pwq_dec_nr_in_flight(pwq_idx, work_data)?;
        Ok(())
    }

    /// `cancel_work()` (workqueue.c:4589-4592): `__cancel_work(work,
    /// 0)`.
    ///
    /// # Safety
    /// `work` must be a live, properly-aligned `struct work_struct`
    /// address owned by the caller for the duration of the pin's
    /// ownership discipline (the C's raw-pointer API; the pin's
    /// callers pass embedded work addresses such as
    /// `&per_cpu(vfree_deferred, cpu).wq`).
    pub unsafe fn cancel_work(&self, work: *mut Work) -> Result<bool, WorkqueueError> {
        self.view().assert_pinned()?;
        // SAFETY: the pin's pointer model (caller-owned Work).
        let work = unsafe { &*work };
        self.inner.borrow_mut().__cancel_work(work, 0)
    }

    /// `__cancel_work_sync()` (workqueue.c:4562-4577):
    /// `__cancel_work(work, cflags | WORK_CANCEL_DISABLE)`; the BH
    /// leg (`data & WORK_OFFQ_BH` → `in_hardirq()` check — no BH
    /// pools, fails loud); `if (wq_online) __flush_work(work, true)`
    /// (after the grab, the work is off every queue: the pin's own
    /// `already_gone`/not-executing answer is "no wait"); the
    /// `enable_work` leg unless the caller asked for DISABLE.
    fn __cancel_work_sync(&self, work: &Work, cflags: u32) -> Result<bool, WorkqueueError> {
        let ret = self
            .inner
            .borrow_mut()
            .__cancel_work(work, cflags | WORK_CANCEL_DISABLE)?;
        if work.data() & crate::WORK_OFFQ_BH != 0 {
            return Err(WorkqueueError::BhPoolUnsupported); // :4566-4567
        }
        if self.view().wq_online {
            self.__flush_work(work, true)?;
        }
        if cflags & WORK_CANCEL_DISABLE == 0 {
            // SAFETY: the same caller-owned work address this fn was
            // entered with (the `unsafe fn` contract carries over).
            unsafe { self.enable_work(work as *const Work as *mut Work) }?;
        }
        Ok(ret)
    }

    /// `cancel_work_sync()` (workqueue.c:4613-4616): `true` = the
    /// work was pending when cancelled (the pin's return semantics).
    ///
    /// # Safety
    /// `work` must be a live, properly-aligned `struct work_struct`
    /// address owned by the caller for the duration of the pin's
    /// ownership discipline (the C's raw-pointer API; the pin's
    /// callers pass embedded work addresses such as
    /// `&per_cpu(vfree_deferred, cpu).wq`).
    pub unsafe fn cancel_work_sync(&self, work: *mut Work) -> Result<bool, WorkqueueError> {
        self.view().assert_pinned()?;
        // SAFETY: the pin's pointer model.
        let work = unsafe { &*work };
        self.__cancel_work_sync(work, 0)
    }

    /// `disable_work()` (workqueue.c:4647-4651):
    /// `__cancel_work(work, WORK_CANCEL_DISABLE)`.
    ///
    /// # Safety
    /// `work` must be a live, properly-aligned `struct work_struct`
    /// address owned by the caller for the duration of the pin's
    /// ownership discipline (the C's raw-pointer API; the pin's
    /// callers pass embedded work addresses such as
    /// `&per_cpu(vfree_deferred, cpu).wq`).
    pub unsafe fn disable_work(&self, work: *mut Work) -> Result<bool, WorkqueueError> {
        self.view().assert_pinned()?;
        // SAFETY: the pin's pointer model.
        let work = unsafe { &*work };
        self.inner
            .borrow_mut()
            .__cancel_work(work, WORK_CANCEL_DISABLE)
    }

    /// `enable_work()` (workqueue.c:4703-4716): grab (the ret is
    /// discarded); unpack; `work_offqd_enable`;
    /// `set_work_pool_and_clear_pending`; restore; `!offqd.disable`.
    ///
    /// # Safety
    /// `work` must be a live, properly-aligned `struct work_struct`
    /// address owned by the caller for the duration of the pin's
    /// ownership discipline (the C's raw-pointer API; the pin's
    /// callers pass embedded work addresses such as
    /// `&per_cpu(vfree_deferred, cpu).wq`).
    pub unsafe fn enable_work(&self, work: *mut Work) -> Result<bool, WorkqueueError> {
        self.view().assert_pinned()?;
        // SAFETY: the pin's pointer model.
        let work = unsafe { &*work };
        let mut state = self.inner.borrow_mut();
        state.work_grab_pending(work, 0)?;
        let mut offqd = work_offqd_unpack(work.data())?;
        if !work_offqd_enable(&mut offqd) {
            state.irq_restore()?; // :4712 (the WARN_ONCE leg still restores)
            return Err(WorkqueueError::DisableUnderflow);
        }
        work.set_work_pool_and_clear_pending(offqd.pool_id, work_offqd_pack_flags(&offqd))?;
        state.irq_restore()?; // :4712
        Ok(offqd.disable == 0)
    }

    /// `__flush_work()` (workqueue.c:4412-4447): the `wq_online` +
    /// `!work->func` WARN legs; `start_flush_work` (false = the work
    /// was gone → no wait → `false`); the from_cancel BH spin leg
    /// (`!PWQ && WORK_OFFQ_BH` — fails loud, no BH pools); then
    /// `wait_for_completion(&barr.done)` (:4438 — the scheduler
    /// rendezvous, module header: drive the target's pool worker
    /// until the barrier completes itself); `destroy_work_on_stack`
    /// (:4445) is the DEBUG-off no-op. `true` = a flush was done.
    fn __flush_work(&self, work: &Work, from_cancel: bool) -> Result<bool, WorkqueueError> {
        if !self.view().wq_online {
            return Ok(false); // :4415 WARN_ON(!wq_online)
        }
        if work.func == 0 {
            return Ok(false); // :4417 WARN_ON(!work->func)
        }
        let mut barr = WqBarrier::new();
        if !self
            .inner
            .borrow_mut()
            .start_flush_work(work, &mut barr, from_cancel)?
        {
            return Ok(false);
        }
        if from_cancel {
            // :4421-4437: the BH case spins `try_wait_for_completion`
            // against a cancelling BH pool — no BH pools here.
            let data = work.data();
            if data & crate::WORK_STRUCT_PWQ == 0 && data & crate::WORK_OFFQ_BH != 0 {
                return Err(WorkqueueError::BhPoolUnsupported);
            }
        }
        // :4438 wait_for_completion(&barr.done) — the rendezvous:
        // the barrier was queued (or attached to the executing
        // worker's scheduled list), so driving the pool's kthread
        // body makes progress until the barrier's
        // `wq_barrier_func` completes it.
        let pool_idx = self
            .view()
            .get_work_pool(work)?
            .ok_or(WorkqueueError::FlushStuck)?;
        while !barr.done.done() {
            let n = self.worker_run(pool_idx)?;
            if n == 0 && !barr.done.done() {
                // The barrier left its pool without completing = a
                // discipline violation; fail loud (never spin).
                return Err(WorkqueueError::FlushStuck);
            }
        }
        Ok(true)
    }

    /// `flush_work()` (workqueue.c:4449-4456):
    /// `__flush_work(work, false)`. `true` = the work was pending or
    /// executing (a wait was performed).
    ///
    /// # Safety
    /// `work` must be a live, properly-aligned `struct work_struct`
    /// address owned by the caller for the duration of the pin's
    /// ownership discipline (the C's raw-pointer API; the pin's
    /// callers pass embedded work addresses such as
    /// `&per_cpu(vfree_deferred, cpu).wq`).
    pub unsafe fn flush_work(&self, work: *mut Work) -> Result<bool, WorkqueueError> {
        self.view().assert_pinned()?;
        // SAFETY: the pin's pointer model.
        let work = unsafe { &*work };
        self.__flush_work(work, false)
    }

    // -----------------------------------------------------------------------
    // The model's bookkeeping + observation legs
    // -----------------------------------------------------------------------

    /// Advance the model clock (the corpus driver per op — the
    /// `jiffies` model; only watchdog timestamps consume it).
    pub fn tick(&self) {
        let mut state = self.inner.borrow_mut();
        state.jiffies = state.jiffies.wrapping_add(1);
    }

    /// The pool's pending FIFO (work addresses, list order) — the
    /// differential-dump observation leg.
    pub fn foreach_worklist(&self, pool_idx: usize, f: &mut dyn FnMut(u64)) {
        let state = self.view();
        assert!(state.pinned, "workqueue must be pinned before iteration");
        let head = state.pools[pool_idx].worklist;
        // SAFETY: a consistent list of live queued works.
        unsafe { foreach(head, f) };
    }

    /// The pwq's `inactive_works` — the differential-dump leg.
    pub fn foreach_inactive(&self, pwq_idx: usize, f: &mut dyn FnMut(u64)) {
        let state = self.view();
        assert!(state.pinned, "workqueue must be pinned before iteration");
        let head = state.pwqs[pwq_idx].inactive_works;
        // SAFETY: as above.
        unsafe { foreach(head, f) };
    }
}

/// The `mayday_cursor_func` identity (workqueue.c:1145-1148: the
/// `BUG()` body — the cursor work is never CREATED in this model, so
/// the `assign_work` :1210 comparison never matches; the function
/// exists to make the pin's comparison operand a real symbol).
///
/// # Safety
/// Never CALLED in this model (the cursor work is never created);
/// the body is the pin's `BUG()`, i.e. reaching it is UB — the
/// `assign_work` leg fails loud before any call could occur.
pub unsafe extern "C" fn mayday_cursor_func(_w: *mut Work) {
    // workqueue.c:1147 `BUG()` — unreachable by construction (the
    // module header); reaching it WOULD be the model violation the
    // assign_work leg fails loud on (the leg precedes any call).
    core::hint::unreachable_unchecked()
}

/// The stored-func address of [`mayday_cursor_func`] (the
/// `work->func == mayday_cursor_func` operand, workqueue.c:1210).
pub fn mayday_cursor_func_addr() -> u64 {
    mayday_cursor_func as *const () as u64
}

/// `wq_barrier_func` (workqueue.c:3944-3948): the
/// `container_of(work, struct wq_barrier, work)` +
/// `complete(&barr->done)` — the completion leg of `flush_work`. The
/// `work` field's offset-0 placement is compile-asserted above.
///
/// # Safety
/// Called by [`WorkqueueState::process_one_work`] with the barrier's
/// own work address (the pin's `worker->current_func(work)` leg);
/// the barrier must be live (its owner's `flush_work` frame waits on
/// it — the pin's stack `struct wq_barrier`).
pub unsafe extern "C" fn wq_barrier_func(w: *mut Work) {
    let barr = &*(w as *const WqBarrier);
    barr.done.complete();
}

/// The stored-func address of [`wq_barrier_func`] (the
/// `INIT_WORK_ONSTACK_KEY(&barr->work, wq_barrier_func, …)` operand,
/// workqueue.c:3982).
pub fn wq_barrier_func_addr() -> u64 {
    wq_barrier_func as *const () as u64
}
