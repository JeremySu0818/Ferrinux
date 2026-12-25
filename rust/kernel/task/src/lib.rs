// SPDX-License-Identifier: GPL-2.0-only
//! M-B.31 (the `task` row) — the first task_struct slice: the
//! per-task RCU reader state of include/linux/sched.h:951-954
//! (PREEMPT_RCU=y: `int rcu_read_lock_nesting`, `union rcu_special
//! rcu_read_unlock_special` — THIS pin's 4-u8 + u32 union of
//! sched.h:790-798, NOT the older five-bitfield generation —
//! `struct list_head rcu_node_entry`, `struct rcu_node
//! *rcu_blocked_node`) plus task identity (`pid`) and the
//! current-task model the corpus switches. Design
//! `docs/design/task-rcu-state.md`.
//!
//! The frozen READER FUNCTIONS live in `rcu::reader` (where the pin
//! puts them — kernel/rcu/tree_plugin.h); this crate owns the
//! STORAGE and the `current` slot, and implements the
//! `rcu::reader::RcuTaskState` and `rcu::gp::RcuBlockedTask`
//! contracts (M-B.32, `docs/design/rcu-reader-block.md` — the
//! blocked-node link legs; the one-way `task -> rcu` edge: rcu
//! names only its own traits — no cycle).
//!
//! M-B.32 LIVE-ened this slice's block legs: `rcu_note_context_switch`
//! sets `blocked`/`rcu_blocked_node` and list-adds `rcu_node_entry`
//! into the machine's blkd_tasks (the `RcuBlockedTask` entry
//! contract — the static pool's addresses are the links), and
//! `rcu_read_unlock_special`'s family clears them. What the task
//! row still does NOT carry (tracked obligations): scheduler
//! identity beyond the corpus-observed `pid` and the remaining
//! task_struct fields.
//!
//! The global pool + current slot mirror the oracle harness's
//! `g_task_pool[]`/`g_cur_task` (tools/oracle/rcu/oracle_main.c):
//! a single-threaded host model, the same recorded UnsafeCell
//! global discipline as the rcu/xarray crates.

#![no_std]
#![allow(non_snake_case)]

use core::cell::UnsafeCell;
use list::ListHead;
use rcu::reader;

/// The harness geometry (the C oracle's NUM_TASKS): the corpus
/// `B <n>` boot takes 1..=NUM_TASKS.
pub const NUM_TASKS: usize = 4;

/// `union rcu_special` (sched.h:790-798, this pin's form): the
/// four-u8 flag view `b` over the word view `s` of the SAME u32.
/// Mirroring the older five-bitfield generation would map the byte
/// views wrong — docs/design/task-rcu-state.md §4 P3 is the gate.
#[repr(C)]
#[derive(Clone, Copy)]
pub union RcuSpecial {
    /// `b` — the anonymous struct of flags.
    pub b: RcuSpecialBits,
    /// `s` — the whole word (the `__rcu_read_unlock` READ_ONCE).
    pub s: u32,
}

/// The anonymous `b` struct of `union rcu_special`
/// (sched.h:791-796).
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct RcuSpecialBits {
    /// `blocked` — the task blocked within the read-side section
    /// (the G-2 block path's setter; never set at this phase).
    pub blocked: u8,
    /// `need_qs` — report a quiescent state (the STRICT leg's
    /// setter is compile-out; G-2/G-3 territory).
    pub need_qs: u8,
    /// `exp_hint` — ":793 Hint for performance."
    pub exp_hint: u8,
    /// `need_mb` — ":794 Readers need smp_mb()."
    pub need_mb: u8,
}

/// The acting task's identity + RCU reader state — the
/// task_struct subset this row pins (sched.h:951-954 field block,
/// declaration order, plus the corpus-observed identity).
pub struct Task {
    /// `rcu_read_lock_nesting` (sched.h:951): the read-side depth —
    /// a plain int under the pin's READ_ONCE/WRITE_ONCE accessors.
    pub rcu_read_lock_nesting: i32,
    /// `rcu_read_unlock_special` (sched.h:952).
    pub rcu_read_unlock_special: RcuSpecial,
    /// `rcu_node_entry` (sched.h:953): the blkd_tasks link —
    /// INIT_LIST_HEAD'd at boot, list-added/del-init'd by the
    /// M-B.32 block path through the `rcu::gp::RcuBlockedTask`
    /// entry contract (the static pool's addresses ARE the links).
    pub rcu_node_entry: ListHead,
    /// `rcu_blocked_node` (sched.h:954): the rcu_node the task is
    /// queued on — modeled as the node SLOT INDEX (the C's
    /// `&rcu_state.node[0]` = `Some(0)`, the R record's `n0`
    /// column; NULL = None), per the trait's recorded pointer
    /// model: the harness node lives in a movable harness machine,
    /// raw addresses there are meaningless to the corpus.
    pub rcu_blocked_node: Option<usize>,
    /// `rcu_tasks_holdout` (sched.h:959, CONFIG_TASKS_RCU=y): the
    /// RCU-tasks flavor env field — NEVER SET in this environment
    /// (the flavor never starts a GP here: a separate subsystem,
    /// tracked obligation), read by the rcupdate.h:183-era holdout
    /// macros the M-B.32 legs run faithfully.
    pub rcu_tasks_holdout: u8,
    /// `pid` — the identity the corpus roster observes (the full
    /// task_struct carries much more; tracked by the row's later
    /// slices).
    pub pid: i32,
}

impl Task {
    /// The cold state (the C's bss-zeroed pool slot before boot's
    /// INIT_LIST_HEAD pass; `boot_task_pool` runs the init at the
    /// FINAL address, so the self-links stay valid).
    pub const fn new() -> Self {
        Task {
            rcu_read_lock_nesting: 0,
            rcu_read_unlock_special: RcuSpecial { s: 0 },
            rcu_node_entry: ListHead::new(),
            rcu_blocked_node: None,
            rcu_tasks_holdout: 0,
            pid: 0,
        }
    }

    /// `READ_ONCE(t->rcu_read_unlock_special.s)`.
    pub fn special_s(&self) -> u32 {
        // SAFETY: `s` and `b` are the two views of the same u32
        // (the C union; repr(C), plain data only — any bit pattern
        // is valid, so reading the inactive view is defined for
        // this POD pair on this host (the pin relies on the same
        // union punning).
        unsafe { self.rcu_read_unlock_special.s }
    }

    /// The `b` flag view of the same word (the per-field prints).
    pub fn special_bits(&self) -> RcuSpecialBits {
        // SAFETY: as special_s (the byte views of the u32 — the
        // little-endian layout both dump sides rely on).
        unsafe { self.rcu_read_unlock_special.b }
    }

    /// Whole-word write (the corpus `p` op's env scripting — NO
    /// pinned writer exists at this phase; writing through the `s`
    /// view makes the byte views the pinned values by layout).
    pub fn special_set(&mut self, s: u32) {
        self.rcu_read_unlock_special = RcuSpecial { s };
    }
}

impl Default for Task {
    fn default() -> Self {
        Self::new()
    }
}

impl reader::RcuTaskState for Task {
    fn nesting_get(&self) -> i32 {
        self.rcu_read_lock_nesting
    }

    fn nesting_set(&mut self, v: i32) {
        self.rcu_read_lock_nesting = v;
    }

    fn special_s(&self) -> u32 {
        Task::special_s(self)
    }
}

impl rcu::gp::RcuBlockedTask for Task {
    fn blocked_get(&self) -> u8 {
        self.special_bits().blocked
    }

    /// The C's `t->rcu_read_unlock_special.b.blocked = true`: a
    /// byte-view store — mirrored as the b-view read-modify-write
    /// (the union punning of `special_bits`; writing the `b` view
    /// with the read-back bytes leaves the other three untouched).
    fn blocked_set(&mut self, v: u8) {
        let mut b = self.special_bits();
        b.blocked = v;
        self.rcu_read_unlock_special = RcuSpecial { b };
    }

    fn need_qs_get(&self) -> u8 {
        self.special_bits().need_qs
    }

    fn special_set(&mut self, v: u32) {
        Task::special_set(self, v);
    }

    fn blocked_node(&self) -> Option<usize> {
        self.rcu_blocked_node
    }

    fn blocked_node_set(&mut self, slot: Option<usize>) {
        self.rcu_blocked_node = slot;
    }

    fn holdout_get(&self) -> bool {
        self.rcu_tasks_holdout != 0
    }

    fn holdout_set(&mut self, v: bool) {
        self.rcu_tasks_holdout = v as u8;
    }

    fn entry_addr(&self) -> u64 {
        // The entry's address: the static-pool slot of `self` —
        // `&t->rcu_node_entry` (first field, so == `&entry.next`,
        // the `ListHead::init` self-link value; the pool is a
        // static array: stable addresses).
        core::ptr::addr_of!(self.rcu_node_entry) as *const list::ListHead as u64
    }

    fn entry_next(&self) -> u64 {
        self.rcu_node_entry.next
    }

    fn entry_prev(&self) -> u64 {
        self.rcu_node_entry.prev
    }

    fn entry_set(&mut self, next: u64, prev: u64) {
        self.rcu_node_entry.next = next;
        self.rcu_node_entry.prev = prev;
    }

    fn by_entry_ref(addr: u64) -> &'static Self {
        // The C's list_entry dereference over the task pool: scan
        // for the slot whose entry sits at `addr`. Sequential
        // transient borrows of the (UnsafeCell-guarded) slots —
        // single-threaded discipline as `task_mut`.
        for i in 0..NUM_TASKS {
            let t = task_ref(i);
            if t.entry_addr() == addr {
                return t;
            }
        }
        panic!("blkd_tasks link 0x{addr:x} resolves outside the task pool");
    }

    fn by_entry_mut(addr: u64) -> &'static mut Self {
        for i in 0..NUM_TASKS {
            let t = task_mut(i);
            if t.entry_addr() == addr {
                return t;
            }
        }
        panic!("blkd_tasks link 0x{addr:x} resolves outside the task pool");
    }
}

/// The read-side pool view (`task_mut`'s twin for the contract's
/// read-only resolution leg).
///
/// # Safety
///
/// As [`task_mut`].
fn task_ref(id: usize) -> &'static Task {
    assert!(id < NUM_TASKS, "task id out of range");
    unsafe { &*G_TASK_POOL[id].0.get() }
}

struct TaskCell(UnsafeCell<Task>);
/// SAFETY: single-threaded host model (the recorded
/// rcu/xarray-crate global discipline — the corpus replays run
/// sequentially; no concurrent access exists to race).
unsafe impl Sync for TaskCell {}

static G_TASK_POOL: [TaskCell; NUM_TASKS] = [
    TaskCell(UnsafeCell::new(Task::new())),
    TaskCell(UnsafeCell::new(Task::new())),
    TaskCell(UnsafeCell::new(Task::new())),
    TaskCell(UnsafeCell::new(Task::new())),
];

struct CountCell(UnsafeCell<usize>);
/// SAFETY: as TaskCell.
unsafe impl Sync for CountCell {}

/// The acting index (the C's `g_cur_task` — slot 0 is the static
/// initial current, exactly the old single-task model).
static G_CUR: CountCell = CountCell(UnsafeCell::new(0));
/// The boot size (the C's `g_nr_tasks`; 0 pre-boot).
static G_NR_TASKS: CountCell = CountCell(UnsafeCell::new(0));

/// The task slot (the C's `&g_task_pool[id]`).
///
/// # Safety
///
/// Single-threaded access discipline (TaskCell); callers must not
/// hold overlapping `&mut` across calls (the corpus reads the
/// roster only between ops).
pub fn task_mut(id: usize) -> &'static mut Task {
    assert!(id < NUM_TASKS, "task id out of range");
    unsafe { &mut *G_TASK_POOL[id].0.get() }
}

/// The acting task id (the C's `current - g_task_pool`).
pub fn cur_id() -> usize {
    unsafe { *G_CUR.0.get() }
}

/// The boot size (`B <n>`; 0 pre-boot — the legacy grammars never
/// boot and the roster is empty).
pub fn nr_tasks() -> usize {
    unsafe { *G_NR_TASKS.0.get() }
}

/// The corpus-task boot (the C's `reset_scenario_task` task half:
/// the pool cold state + INIT_LIST_HEAD + pid; the GP-machine half
/// is the caller's `Machine` boot, same split as every other
/// grammar's `B`). NOT per-`# scenario` marker — the boot IS the
/// `B` op.
pub fn boot_task_pool(n: usize) {
    assert!((1..=NUM_TASKS).contains(&n), "task count out of range");
    for cell in G_TASK_POOL.iter() {
        // SAFETY: single-threaded (TaskCell invariant); the
        // write-only slot is not aliased here.
        unsafe { *cell.0.get() = Task::new() };
    }
    for i in 0..n {
        let t = task_mut(i);
        t.rcu_node_entry.init(); // INIT_LIST_HEAD at the FINAL address
        t.pid = i as i32;
    }
    // SAFETY: single-threaded.
    unsafe {
        *G_CUR.0.get() = 0;
        *G_NR_TASKS.0.get() = n;
    }
}

/// The context-switch model (the corpus `j <id>` op): the acting
/// task := slot id (identity ONLY — no state moves; per-task
/// fields stay per-task, the corpus P2 gate).
pub fn set_current(id: usize) {
    assert!(id < NUM_TASKS, "task id out of range");
    // SAFETY: single-threaded.
    unsafe { *G_CUR.0.get() = id };
}

/// `current` (the pin's per-task accessor expression).
///
/// # Safety
///
/// As [`task_mut`].
pub fn current() -> &'static mut Task {
    task_mut(cur_id())
}

/// `rcu_read_lock()` (rcupdate.h:844-853's inline wrapper: its
/// `__rcu_read_lock()` leg over `current` — the lock_map/lockdep
/// legs are the recorded elided env (rcu_lock_map,
/// RCU_LOCKDEP_WARN: observation-only diagnostics);
/// `rcu::reader` carries the frozen tree_plugin.h function).
pub fn rcu_read_lock() {
    reader::rcu_read_lock(current());
}

/// `rcu_read_unlock()` (rcupdate.h:875-884's inline wrapper — same
/// elided-diagnostic legs; the frozen leg is `__rcu_read_unlock`).
pub fn rcu_read_unlock() {
    reader::rcu_read_unlock(current());
}
