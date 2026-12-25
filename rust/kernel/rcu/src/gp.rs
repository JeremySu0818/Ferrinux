// SPDX-License-Identifier: GPL-2.0-only
//! M-B.26 — the grace-period MACHINE: the Ferrinux in-tree Rust
//! mirror of the baseline RCU grace-period machinery
//! (kernel/rcu/tree.c rcu_gp_init/rcu_gp_cleanup/the report_qs trio/
//! note_gp_changes/__note_gp_changes/rcu_advance_cbs/
//! rcu_accelerate_cbs(_unlocked)/rcu_start_this_gp/
//! rcu_future_gp_cleanup/rcu_gpnum_ovf + kernel/rcu/rcu.h
//! rcu_seq_start/end/endval/started/completed_gp/new_gp + the
//! tree_stall.h record_gp_stall_check_time/zero_cpu_stall_ticks +
//! the CONFIG_PREEMPT_RCU tree_plugin.h helpers over the
//! always-empty blkd_tasks + the tree_nocb.h #else stubs + M-B.29's
//! tick (tree.c rcu_sched_clock_irq/rcu_pending + tree_plugin.h
//! rcu_flavor_sched_clock_irq + tree_stall.h check_cpu_stall/
//! rcu_stall_kick_kthreads). The C counterparts are the frozen
//! fragments of tools/oracle/rcu
//! (out/frag_gp_init.h & friends); the oracle corpus
//! (out/corpus-gp.txt) drives BOTH sides and run.sh diffs the byte
//! dumps. Design: docs/design/rcu-grace-slice.md.
//!
//! Reference-config model (identical to the C harness's fragment
//! selection, all verified against the reference .config):
//! CONFIG_TREE_RCU=y; CONFIG_PREEMPT_RCU=y with the static EMPTY
//! blkd_tasks list (no task ever blocks inside a read-side crit sect
//! until the reader increment, design §7 G-2/G-3:
//! rcu_preempt_has_tasks/blocked_readers_cgp run real code over the
//! empty list); !CONFIG_RCU_NOCB_CPU (the rcu_nocb_gp_get/cleanup
//! #else stubs: NULL in / void); !CONFIG_HOTPLUG_CPU ⇒
//! rcu_cleanup_dead_rnp's first early return; CONFIG_RCU_STALL_
//! COMMON=y (record_gp_stall_check_time/zero_cpu_stall_ticks real,
//! jiffies a CONSTANT 0 env); CONFIG_RCU_EXPERT unset (gp_slow's
//! delay params 0); CONFIG_RCU_STRICT_GRACE_PERIOD unset;
//! CONFIG_PROVE_RCU unset; CONFIG_RCU_LAZY unset.
//!
//! The single-node geometry (design §5): 4 possible CPUs under
//! FANOUT 64 ⇒ rcu_num_lvls 1, rcu_num_nodes 1 — the root IS the
//! leaf IS node[0]. Every tree walk (`for (rnp = rnp_start; ...;
//! rnp = rnp->parent)`) runs exactly one iteration and exits at the
//! `!rnp->parent` leg; the mirror keeps those legs VISIBLE (the
//! break/return points match the C line-for-line) rather than
//! flattening them away.
//!
//! Environment seams (each one the C harness models identically,
//! citations there): `jiffies ≡ 0`; `rcu_jiffies_till_stall_check()
//! ≡ 21` (lands only in jiffies_stall/jiffies_resched);
//! `rcu_state.gp_kthread ≡ NULL` (the payload has no kthreads —
//! rcu_gp_kthread_wake's real body early-returns at the `!t` clause,
//! gp_wake_seq stays 0 and the P record asserts it); the
//! synchronize_rcu-normal pool srs_next EMPTY with srs_wait_tail
//! NULL (no sr users at this phase: rcu_sr_normal_gp_init takes its
//! first early return, rcu_sr_normal_gp_cleanup its first); no
//! expedited GP (expedited_sequence only ever read); the poll_
//! gp_seq_start/end lockdep legs skip (rcu_scheduler_active ≡
//! INACTIVE); kstat_softirqs_cpu ≡ 0; invoke_rcu_core is the
//! RCU_SOFTIRQ RAISE BIT model (G-4b: si_pending, the P `sw`
//! column — only its invoke_rcu_core_kthread else-leg stays
//! fail-loud); the rcu_force_quiescent_state /
//! start_poll_synchronize_rcu / dump_blkd_tasks /
//! print_cpu_stall(±other)/-rcu_stall_kick_kthreads-wake OUT-OF-
//! SLICE seams are the fail-loud counters ([`SeamCounters`]
//! — the C harness exits BAD if any is nonzero, and run.sh
//! propagates that; the remaining C-side stub counters (nocb,
//! sr-complete/put, queue_work, exp-report) have NO call site in
//! this mirror — their code paths are the pinned early returns).
//!
//! # Concurrency
//! The baseline machinery is protected by the rnp lock hierarchy +
//! the gp_seq data races; the mirror is single-threaded per Machine
//! (the oracle model). The orderings that ARE modeled: the two
//! smp_mb pairs of poll_state_synchronize_rcu_full (GpPollState),
//! get_state_synchronize_rcu_full's leading mb, the seq_start/end
//! mbs, the rcu_qs barrier and the cleanup root-node mb.

use crate::{
    rcu_seq_ctr, rcu_seq_snap, rcu_seq_state, GpPollState, RcuCblist, RcuData, RcuGpSeq,
    DEFAULT_MAX_RCU_BLIMIT, DEFAULT_RCU_BLIMIT, DEFAULT_RCU_QHIMARK, DEFAULT_RCU_QLOMARK,
    RCU_DONE_TAIL, RCU_NEXT_READY_TAIL, RCU_SEQ_STATE_MASK,
};
use core::sync::atomic::{fence, Ordering};

/// `RCU_GP_FLAG_INIT` (kernel/rcu/tree.h:445) — a new GP needs to be
/// initiated.
pub const RCU_GP_FLAG_INIT: i32 = 0x1;
/// `RCU_GP_FLAG_FQS` (:446) — force-quiescent-state scan needed.
pub const RCU_GP_FLAG_FQS: i32 = 0x2;
/// `RCU_GP_FLAG_OVLD` (:447) — callback-offload (overload) flag.
pub const RCU_GP_FLAG_OVLD: i32 = 0x4;

/// `RCU_GP_IDLE` (kernel/rcu/tree.h:449-458, the gp_state vocabulary).
pub const RCU_GP_IDLE: i32 = 0;
/// `RCU_GP_ONOFF` (:452) — the hotplug-scan state.
pub const RCU_GP_ONOFF: i32 = 3;
/// `RCU_GP_INIT` (:453) — the QS-mask-init state.
pub const RCU_GP_INIT: i32 = 4;
/// `RCU_GP_WAIT_FQS` (:455) — waiting for FQS time.
pub const RCU_GP_WAIT_FQS: i32 = 5;
/// `RCU_GP_DOING_FQS` (:456) — the FQS wait completed.
pub const RCU_GP_DOING_FQS: i32 = 6;

/// The context_tracking rcu-watching bit
/// (include/linux/context_tracking_state.h:66 `CT_RCU_WATCHING`
/// `BIT(CT_RCU_WATCHING_START)`) — the harness/interpreter env
/// encoding is bit 0 (only `rcu_watching_snap_in_eqs`'s bit test and
/// the `!=` comparisons observe the counter; design §7 G-4a).
pub const CT_RCU_WATCHING: i32 = 1;

/// `ULONG_CMP_LT` (include/linux/minmax.h): the wrapping signed
/// difference test the baseline's gp_seq arithmetic relies on.
pub fn ULONG_CMP_LT(a: u64, b: u64) -> bool {
    (a.wrapping_sub(b) as i64) < 0
}

/// `ULONG_CMP_GE` (minmax.h).
pub fn ULONG_CMP_GE(a: u64, b: u64) -> bool {
    (a.wrapping_sub(b) as i64) >= 0
}

/// `rcu_seq_started` (kernel/rcu/rcu.h:154-157): `ULONG_CMP_LT((s -
/// 1) & ~RCU_SEQ_STATE_MASK, READ_ONCE(*sp))`.
pub fn rcu_seq_started(sp: u64, s: u64) -> bool {
    ULONG_CMP_LT((s.wrapping_sub(1)) & !RCU_SEQ_STATE_MASK, sp)
}

/// `rcu_seq_completed_gp` (kernel/rcu/rcu.h:192-195): `ULONG_CMP_LT(
/// old, new & ~RCU_SEQ_STATE_MASK)`.
pub fn rcu_seq_completed_gp(old: u64, new: u64) -> bool {
    ULONG_CMP_LT(old, new & !RCU_SEQ_STATE_MASK)
}

/// `rcu_seq_new_gp` (kernel/rcu/rcu.h:200-204): `ULONG_CMP_LT((old +
/// RCU_SEQ_STATE_MASK) & ~RCU_SEQ_STATE_MASK, new)`.
pub fn rcu_seq_new_gp(old: u64, new: u64) -> bool {
    ULONG_CMP_LT((old + RCU_SEQ_STATE_MASK) & !RCU_SEQ_STATE_MASK, new)
}

/// `struct rcu_node` (kernel/rcu/tree.h:38-99) — the fields the
/// frozen grace-period fragments name. Since M-B.32
/// (docs/design/rcu-reader-block.md) `blkd_tasks` is the LIVE
/// blocked-tasks list: the head's next/prev are u64 addresses (the
/// lib/list model) whose entries live in the task crate's static
/// pool (`Task::rcu_node_entry` — stable addresses); `gp_tasks`
/// (`READ_ONCE(rnp->gp_tasks)`) is the entry ADDRESS of the first
/// task blocking the normal GP (the pin stores `&t->rcu_node_entry`,
/// tree_plugin.h:255), None = NULL. A NEVER-INITIALIZED head (the
/// `zeroed`/`new` state before [`Machine::reset_scenario`] runs
/// INIT_LIST_HEAD) reads as EMPTY by the recorded model convention —
/// every machine that can list_add is the address-stable
/// [`gp_state`] static booted through reset_scenario (the C
/// harness's `zero_machines` re-init of the self-links,
/// oracle_main.c), and the movable harness machines (the gp
/// grammar's Runner, gp_tests' `Boot`) never enroll tasks, exactly
/// the C's always-empty head at those grammars. `exp_tasks` and
/// `expmask` are env-constant (no expedited GP exists; carried for
/// the fragment-named fields). `parent` ≡ None: the single-node
/// geometry (design §5).
#[derive(Clone)]
pub struct RcuNode {
    /// `gp_seq` (tree.h:46).
    pub gp_seq: u64,
    /// `gp_seq_needed` (tree.h:47).
    pub gp_seq_needed: u64,
    /// `completedqs` (tree.h:48).
    pub completedqs: u64,
    /// `qsmask` (tree.h:49-54): the per-CPU bits still owed.
    pub qsmask: u64,
    /// `rcu_gp_init_mask` (tree.h:55): offline-QS mask from
    /// rcu_gp_init.
    pub rcu_gp_init_mask: u64,
    /// `qsmaskinit` (tree.h:56-59).
    pub qsmaskinit: u64,
    /// `qsmaskinitnext` (tree.h:60).
    pub qsmaskinitnext: u64,
    /// `cbovldmask` (tree.h:73) — always 0 (check_cb_ovld's
    /// qovld_calc <= 0 early return never raises it).
    pub cbovldmask: u64,
    /// `ffmask` (tree.h:76) — the recheck iw-leg mask; never set in
    /// this geometry (the FQS slice, G-4a).
    pub ffmask: u64,
    /// `grpmask` (tree.h:75-76): this node's bit in its parent's
    /// qsmask. 0 in the single-node geometry (its only readers are
    /// the parent-walk legs, which exit before use).
    pub grpmask: u64,
    /// `level` (tree.h:80): 0 = root == leaf (rcu_is_leaf_node:
    /// `level == rcu_num_lvls - 1` ≡ `level == 0`).
    pub level: u8,
    /// `wait_blkd_tasks` (tree.h:81-84).
    pub wait_blkd_tasks: bool,
    /// `blkd_tasks` (tree.h:88): the blocked-tasks list head
    /// (M-B.32; see the struct docs on the address model).
    pub blkd_tasks: list::ListHead,
    /// `gp_tasks` (tree.h:92): the first task blocking the normal
    /// GP — its `rcu_node_entry` address (None = NULL); the P
    /// record's `gptasks` column prints `!= NULL`.
    pub gp_tasks: Option<u64>,
    /// `exp_tasks` (tree.h:96): the first task blocking the
    /// expedited GP — env None (no expedited GP at this phase).
    pub exp_tasks: Option<u64>,
    /// `expmask` (tree.h:60): the expedited QS mask — env 0 (same
    /// reason); named by `rcu_preempt_ctxt_queue`'s blkd_state.
    pub expmask: u64,
}

impl RcuNode {
    pub const fn zeroed() -> Self {
        Self {
            gp_seq: 0,
            gp_seq_needed: 0,
            completedqs: 0,
            qsmask: 0,
            rcu_gp_init_mask: 0,
            qsmaskinit: 0,
            qsmaskinitnext: 0,
            cbovldmask: 0,
            ffmask: 0,
            grpmask: 0,
            level: 0,
            wait_blkd_tasks: false,
            blkd_tasks: list::ListHead::new(),
            gp_tasks: None,
            exp_tasks: None,
            expmask: 0,
        }
    }
}

/// `RCU_GP_TASKS` (tree_plugin.h:129): the `gp_tasks != NULL` bit of
/// `rcu_preempt_ctxt_queue`'s blkd_state.
pub const RCU_GP_TASKS: i32 = 0x8;
/// `RCU_EXP_TASKS` (:130).
pub const RCU_EXP_TASKS: i32 = 0x4;
/// `RCU_GP_BLKD` (:131): `rnp->qsmask & rdp->grpmask`.
pub const RCU_GP_BLKD: i32 = 0x2;
/// `RCU_EXP_BLKD` (:132).
pub const RCU_EXP_BLKD: i32 = 0x1;

/// `DEFER_QS_IDLE` / `DEFER_QS_PENDING` (tree.h:185-186, the frozen
/// consts fragment): the states of `rdp->defer_qs_pending` (the
/// deferred-QS mechanism bookkeeping, LIVE field since M-B.32).
pub const DEFER_QS_IDLE: i32 = 0;
/// [`DEFER_QS_IDLE`]'s counterpart (the only SETTER is the dead
/// unlock_special if-branch, so the corpus never leaves IDLE).
pub const DEFER_QS_PENDING: i32 = 1;

/// The blocked-reader task view the M-B.32 frozen legs touch — the
/// sched.h:951-954 field block's remaining three fields (the
/// [`crate::reader::RcuTaskState`] pair covers `:951-952`'s nesting
/// and special word). Implemented by `task::Task` (the storage
/// lives in kernel/task, the frozen logic here — the M-B.31
/// one-way `task -> rcu` edge, now carrying the block legs).
///
/// The list-node contract: `entry_addr` is the C's
/// `&t->rcu_node_entry`; the blkd_tasks links are u64 addresses
/// whose resolution to storage is [`RcuBlockedTask::links`]
/// / [`RcuBlockedTask::set_links`] (the static-pool lookup —
/// the task crate's storage is address-stable). INVARIANT for every
/// list leg: the acting task `t` is passed by `&mut` and its entry
/// address NEVER occurs as a head-or-neighbor address being
/// resolved (the C's list ops never resolve `new` itself; a
/// violation would alias two `&mut` — Miri-faithful, fail-loud by
/// construction in the callers).
///
/// `rcu_blocked_node` (sched.h:954): modeled as the rcu_node SLOT
/// INDEX (`Some(0)` = the C's `&rcu_state.node[0]` — the node[1]
/// geometry, the P/R records' `n0` column; `None` = NULL), not a
/// raw pointer: the harness machine is not address-canonical
/// storage outside the [`gp_state`] static, and the corpus's only
/// observable is the slot (the pointer difference the C dump
/// prints).
pub trait RcuBlockedTask: crate::reader::RcuTaskState + 'static {
    /// `t->rcu_read_unlock_special.b.blocked` (read view).
    fn blocked_get(&self) -> u8;
    /// the same field's write (`= true` legs pass 1).
    fn blocked_set(&mut self, v: u8);
    /// `t->rcu_read_unlock_special.b.need_qs` (read view — the
    /// assist leg's write is env-unreachable, so no setter). The
    /// other two `b` views the legs read are
    /// [`RcuBlockedTask::blocked_get`] and the inherited
    /// [`crate::reader::RcuTaskState::special_s`]; the full 4-view
    /// dump read stays on the task type itself (the union lives in
    /// kernel/task — the one-way-edge discipline).
    fn need_qs_get(&self) -> u8;
    /// `t->rcu_read_unlock_special.s = v` (the word view's write,
    /// the `s := 0` drain).
    fn special_set(&mut self, v: u32);
    /// `t->rcu_blocked_node` (see the trait docs' slot modeling).
    fn blocked_node(&self) -> Option<usize>;
    /// the same field's write.
    fn blocked_node_set(&mut self, slot: Option<usize>);
    /// `t->rcu_tasks_holdout` — the RCU-tasks flavor env field
    /// (never set here; read by the two rcupdate.h:183-era holdout
    /// macros).
    fn holdout_get(&self) -> bool;
    /// the same field's clear leg.
    fn holdout_set(&mut self, v: bool);
    /// `&t->rcu_node_entry` — this task's list-node identity.
    fn entry_addr(&self) -> u64;
    /// `t->rcu_node_entry.next`.
    fn entry_next(&self) -> u64;
    /// `t->rcu_node_entry.prev`.
    fn entry_prev(&self) -> u64;
    /// the `next`/`prev` pair write (`__list_add`/`__list_del_init`
    /// legs).
    fn entry_set(&mut self, next: u64, prev: u64);
    /// Resolve neighbors without lending a reference beyond this operation.
    fn links(addr: u64) -> (u64, u64);
    fn set_links(addr: u64, next: u64, prev: u64);
}

/// `struct rcu_state` (kernel/rcu/tree.h:356-427) — the GP
/// bookkeeping the frozen fragments write. `gp_kthread` is modeled
/// by the `gp_kthread_exists` boolean (false: the payload has no
/// kthreads); the node[1]/level[2] array lives on [`Machine`] (Rust
/// ownership — the C's `rcu_state.node[0]` == the leaf == the root).
#[derive(Clone)]
pub struct RcuState {
    /// `ncpus` (tree.h:360).
    pub ncpus: i32,
    /// `n_online_cpus` (tree.h:361).
    pub n_online_cpus: i32,
    /// `gp_seq` (tree.h:365) — the GLOBAL grace-period counter
    /// (rcu_gp_in_progress, get_state_synchronize_rcu_full, the
    /// polled API).
    pub gp_seq: u64,
    /// `gp_max` (tree.h:366).
    pub gp_max: u64,
    /// `gp_kthread` (tree.h:368) modeled as an existence bit — false
    /// (no kthreads at this phase).
    pub gp_kthread_exists: bool,
    /// `gp_flags` (tree.h:371, `short`).
    pub gp_flags: i32,
    /// `gp_state` (tree.h:372, `short`).
    pub gp_state: i32,
    /// `gp_wake_time` (tree.h:373).
    pub gp_wake_time: u64,
    /// `gp_wake_seq` (tree.h:374) — stays 0 (no kthread to wake; the
    /// P record asserts this column).
    pub gp_wake_seq: u64,
    /// `gp_seq_polled` (tree.h:375) — the polled-API counter.
    pub gp_seq_polled: u64,
    /// `gp_seq_polled_snap` (tree.h:376).
    pub gp_seq_polled_snap: u64,
    /// `gp_seq_polled_exp_snap` (tree.h:377).
    pub gp_seq_polled_exp_snap: u64,
    /// `expedited_sequence` (tree.h:383) — poll_full's second half.
    pub expedited_sequence: u64,
    /// `n_force_qs` (tree.h:395) — the call_rcu_core kick snapshot
    /// source.
    pub n_force_qs: u64,
    /// `gp_start` (tree.h:396).
    pub gp_start: u64,
    /// `gp_end` (tree.h:398).
    pub gp_end: u64,
    /// `gp_activity` (tree.h:399).
    pub gp_activity: u64,
    /// `gp_req_activity` (tree.h:401).
    pub gp_req_activity: u64,
    /// `jiffies_stall` (tree.h:403).
    pub jiffies_stall: u64,
    /// `nr_fqs_jiffies_stall` (tree.h:405).
    pub nr_fqs_jiffies_stall: i32,
    /// `jiffies_kick_kthreads` (tree.h:404 — the frozen
    /// rcu_stall_kick_kthreads read; the rcu_kick_kthreads env
    /// gate is false in this config, G-4c).
    pub jiffies_kick_kthreads: u64,
    /// `jiffies_resched` (tree.h:409).
    pub jiffies_resched: u64,
    /// `n_force_qs_gpstart` (tree.h:410).
    pub n_force_qs_gpstart: u64,
    /// `cbovld` (tree.h:407) — the force_qs_rnp overload shuffle.
    pub cbovld: bool,
    /// `cbovldnext` (tree.h:408).
    pub cbovldnext: bool,
}

impl RcuState {
    pub const fn zeroed() -> Self {
        Self {
            ncpus: 0,
            n_online_cpus: 0,
            gp_seq: 0,
            gp_max: 0,
            gp_kthread_exists: false,
            gp_flags: 0,
            gp_state: RCU_GP_IDLE,
            gp_wake_time: 0,
            gp_wake_seq: 0,
            gp_seq_polled: 0,
            gp_seq_polled_snap: 0,
            gp_seq_polled_exp_snap: 0,
            expedited_sequence: 0,
            n_force_qs: 0,
            gp_start: 0,
            gp_end: 0,
            gp_activity: 0,
            gp_req_activity: 0,
            jiffies_stall: 0,
            nr_fqs_jiffies_stall: 0,
            jiffies_kick_kthreads: 0,
            jiffies_resched: 0,
            n_force_qs_gpstart: 0,
            cbovld: false,
            cbovldnext: false,
        }
    }
}

/// The out-of-slice seam counters (the C harness's fail-loud set,
/// oracle_main.c header): each names a subsystem OUTSIDE this
/// increment (the dynticks FQS forcing scan, the polled-GP starter,
/// the rcu_core softirq raise, tree_stall diagnostics). The corpus
/// never fires one; a nonzero counter is a BUG on both sides (C
/// exit 3; the Rust interpreter asserts).
#[derive(Clone, Copy, Default)]
pub struct SeamCounters {
    /// `start_poll_synchronize_rcu` (unreachable with an empty sr
    /// pool).
    pub poll_new: i64,
    /// `invoke_rcu_core_kthread` (G-4b: `use_softirq ≡ true` —
    /// !CONFIG_RCU_BOOST boot value — makes the frozen
    /// invoke_rcu_core's else-leg dead; the raise-bit path is the
    /// live one and is OBSERVABLE, not a seam).
    pub kthread: i64,
    /// The PREEMPT_RCU `set_need_resched_current` witnesses (G-4b;
    /// M-B.32 retired the frozen `rcu_preempt_deferred_qs`/
    /// `rcu_preempt_deferred_qs_irqrestore`/`rcu_defer_qs_clear`
    /// sites — those bodies are LIVE now, over the task crate's
    /// blocked-reader state). What remains witnessed is the DEAD
    /// unlock_special if-branch's wake machinery (the
    /// `raise_softirq_irqoff`/`irq_work_queue_on` context, env-
    /// unreachable: preempt_count ≡ 0 and irqs enabled at the op
    /// boundary) via the rcu_core/rcu_sched_clock_irq urgent legs.
    pub dqs: i64,
    /// `show_rcu_gp_kthreads` (tree_stall.h — the frozen
    /// `rcu_check_gp_start_stall`'s tail; gated behind
    /// CONFIG_PROVE_RCU (config-off) in the caller's first condition).
    pub show_stalls: i64,
    /// G-4c: `print_cpu_stall`/`print_other_cpu_stall` — the frozen
    /// check_cpu_stall's stall branch needs jiffies >=
    /// jiffies_stall (gp_start + 21s), impossible with jiffies == 0;
    /// any sighting diverges from the frozen witness.
    pub stall_print: i64,
    /// `dump_blkd_tasks` (tree_stall diagnostics — unreachable with
    /// the empty blkd list).
    pub dump_blkd: i64,
    /// `resched_cpu` (the force_qs_rnp rsmask leg — unreachable with
    /// tick_nohz_full_cpu=false, cbovld=false and the jiffies 0 /
    /// jtsq 0 / jiffies_resched-ahead age legs inert).
    pub resched: i64,
    /// `irq_work_queue_on` (the recheck iw leg — `ffmask` is never
    /// set).
    pub irq_work: i64,
}

impl SeamCounters {
    /// The all-quiet constant (const-constructible —
    /// [`Machine::new`] is `const` for the payload's env globals).
    /// G-4a retired `fqs` (rcu_force_quiescent_state is the REAL
    /// body since M-B.27); G-4b retired `invoke_core` (the frozen
    /// invoke_rcu_core is live: it raises the softirq bit, visible
    /// in the P record); M-B.32 retired `boost` (the frozen
    /// !CONFIG_RCU_BOOST `rcu_initiate_boost` stub — unlock-only —
    /// is the live body of force_qs_rnp's blocked-readers leg).
    pub const ZERO: Self = Self {
        poll_new: 0,
        kthread: 0,
        dqs: 0,
        show_stalls: 0,
        stall_print: 0,
        dump_blkd: 0,
        resched: 0,
        irq_work: 0,
    };
}

/// The WARN_ON_ONCE model: per-CALLSITE ONCE flags (the C's
/// `static bool` lives at each callsite) + the fired-site count.
/// Sites 0-2 are the enqueue-slice sites (the oracle interpreter);
/// the GP sites start here — one per frozen callsite, mirroring the
/// C's per-callsite statics exactly (e.g. `rcu_seq_end` is INLINED
/// at three callsites → three distinct sites).
pub const WARN_SITE_GP_INIT_INPROGRESS: u32 = 3;
/// `rcu_report_qs_rsp`'s `WARN_ON_ONCE(!rcu_gp_in_progress())`.
pub const WARN_SITE_RSP_NOTINPROGRESS: u32 = 4;
/// `rcu_gp_cleanup`'s `WARN_ON_ONCE(rnp->qsmask)` (tree.c:2234).
pub const WARN_SITE_CLEANUP_QSMASK: u32 = 5;
/// `rcu_report_qs_rdp`'s `WARN_ON_ONCE(rcu_accelerate_cbs(...))`.
pub const WARN_SITE_RDP_ACCEL: u32 = 6;
/// `rcu_seq_start`'s callsite in rcu_gp_init (the state.gp_seq
/// leg).
pub const WARN_SITE_SEQ_START_GPINIT: u32 = 7;
/// `rcu_seq_start`'s callsite in rcu_poll_gp_seq_start.
pub const WARN_SITE_SEQ_START_POLL: u32 = 8;
/// `rcu_seq_end`'s callsite on rcu_gp_cleanup's new_gp_seq local.
pub const WARN_SITE_SEQ_END_LOCAL: u32 = 9;
/// `rcu_seq_end`'s callsite on rcu_state.gp_seq (gp_cleanup).
pub const WARN_SITE_SEQ_END_STATE: u32 = 10;
/// `rcu_seq_end`'s callsite in rcu_poll_gp_seq_end.
pub const WARN_SITE_SEQ_END_POLL: u32 = 11;
/// `rcu_preempt_check_blocked_tasks`'s `WARN_ON_ONCE(rnp->qsmask)`
/// (tree_plugin.h:826).
pub const WARN_SITE_CHECKBLK_QSMASK: u32 = 12;
/// `rcu_watching_snap_stopped_since`'s
/// `WARN_ON_ONCE(rcu_watching_snap_in_eqs(snap))` (tree.c:322).
pub const WARN_SITE_STOPPED_SINCE_EQS: u32 = 13;
/// `rcu_watching_snap_recheck`'s `WARN_ON_ONCE(!rcu_rdp_cpu_online)`
/// (tree.c:893).
pub const WARN_SITE_RECHECK_OFFLINE: u32 = 14;
/// `rcu_gp_fqs`'s `WARN_ON_ONCE(nr_fqs > 3)` (tree.c:2062).
pub const WARN_SITE_GP_FQS_NR: u32 = 15;
/// `rcu_do_batch`'s `WARN_ON_ONCE(count == 0 && !empty)`
/// (tree.c:2709, the G-4b double-call_rcu diagnostic).
pub const WARN_SITE_BATCH_ZERO_NOTEMPTY: u32 = 16;
/// `rcu_do_batch`'s `WARN_ON_ONCE(!IS_ENABLED(CONFIG_RCU_NOCB_CPU)
/// && count != 0 && empty)` (tree.c:2710).
pub const WARN_SITE_BATCH_NONZERO_EMPTY: u32 = 17;
/// `rcu_do_batch`'s `WARN_ON_ONCE(count == 0 &&
/// rcu_segcblist_n_segment_cbs(...))` (tree.c:2712).
pub const WARN_SITE_BATCH_ZERO_SEGLEN: u32 = 18;
/// `rcu_do_batch`'s `WARN_ON_ONCE(!empty && !
/// rcu_segcblist_n_segment_cbs(...))` (tree.c:2713).
pub const WARN_SITE_BATCH_NOTEMPTY_ZEROSEG: u32 = 19;
/// `rcu_core`'s `WARN_ON_ONCE(!rdp->beenonline)` (tree.c:2874).
/// Inert corpus-wide: GP scenarios boot beenonline=true and the
/// legacy grammar has no `R` op; modeled for mirror completeness
/// (the frozen rcu_core fragment carries the callsite).
pub const WARN_SITE_CORE_NOT_ONLINE: u32 = 20;
/// `rcu_note_context_switch`'s `WARN_ONCE(!preempt &&
/// rcu_preempt_depth() > 0, "Voluntary context switch within RCU
/// read-side critical section!")` (tree_plugin.h:332).
pub const WARN_SITE_NOTE_VOLUNTARY: u32 = 21;
/// `rcu_note_context_switch`'s `WARN_ON_ONCE(!rcu_rdp_cpu_online)`
/// (tree_plugin.h:347).
pub const WARN_SITE_NOTE_OFFLINE: u32 = 22;
/// `rcu_note_context_switch`'s `WARN_ON_ONCE(!list_empty(
/// &t->rcu_node_entry))` (tree_plugin.h:348).
pub const WARN_SITE_NOTE_QUEUED: u32 = 23;
/// `rcu_preempt_ctxt_queue`'s `WARN_ON_ONCE(rdp->mynode != rnp)`
/// (tree_plugin.h:172).
pub const WARN_SITE_CTXT_MYNODE: u32 = 24;
/// `rcu_preempt_ctxt_queue`'s `WARN_ON_ONCE(!rcu_is_leaf_node(rnp))`
/// (tree_plugin.h:173).
pub const WARN_SITE_CTXT_LEAF: u32 = 25;
/// `rcu_preempt_ctxt_queue`'s "RCU better not be waiting on newly
/// onlined CPUs!" `WARN_ON_ONCE` (tree_plugin.h:175-176).
pub const WARN_SITE_CTXT_ONLINING: u32 = 26;
/// `rcu_preempt_ctxt_queue`'s first-GP-blocker arm
/// `WARN_ON_ONCE(rnp->completedqs == rnp->gp_seq)`
/// (tree_plugin.h:256).
pub const WARN_SITE_CTXT_ARM: u32 = 27;
/// `rcu_preempt_ctxt_queue`'s decision-table `default:`
/// `WARN_ON_ONCE(1)` (tree_plugin.h:244).
pub const WARN_SITE_CTXT_DEFAULT: u32 = 28;
/// `rcu_preempt_ctxt_queue`'s `WARN_ON_ONCE(!(blkd_state &
/// RCU_GP_BLKD) != !(rnp->qsmask & rdp->grpmask))`
/// (tree_plugin.h:260-261).
pub const WARN_SITE_CTXT_XOR: u32 = 29;
/// `rcu_preempt_ctxt_queue`'s else-leg `WARN_ON_ONCE(rdp->cpu_no_qs
/// .b.exp)` (tree_plugin.h:277) — env-inert (b.exp ≡ false),
/// modeled for callsite completeness.
pub const WARN_SITE_CTXT_EXP: u32 = 30;
/// `rcu_preempt_deferred_qs_irqrestore`'s
/// `WARN_ON_ONCE(rnp != t->rcu_blocked_node)` (tree_plugin.h:534).
pub const WARN_SITE_DQSI_RNP: u32 = 31;
/// `rcu_preempt_deferred_qs_irqrestore`'s
/// `WARN_ON_ONCE(!rcu_is_leaf_node(rnp))` (tree_plugin.h:535).
pub const WARN_SITE_DQSI_LEAF: u32 = 32;
/// `rcu_preempt_deferred_qs_irqrestore`'s
/// `WARN_ON_ONCE(rnp->completedqs == rnp->gp_seq && (!empty_norm ||
/// rnp->qsmask))` (tree_plugin.h:537-538).
pub const WARN_SITE_DQSI_COMPLETED: u32 = 33;
/// `rcu_preempt_check_blocked_tasks`'s
/// `if (WARN_ON_ONCE(rcu_preempt_blocked_readers_cgp(rnp)))`
/// (tree_plugin.h:816 — its `dump_blkd_tasks` is the `dump_blkd`
/// seam; the ONCE flag is this site).
pub const WARN_SITE_CHECKBLK_GPTASKS: u32 = 34;
/// `rcu_report_unblock_qs_rnp`'s
/// `WARN_ON_ONCE(rcu_preempt_blocked_readers_cgp(rnp))`
/// (tree.c:2445).
pub const WARN_SITE_UNBLOCK_BLKD: u32 = 35;
/// `rcu_preempt_ctxt_queue`'s expedited XOR pair
/// `WARN_ON_ONCE(!(blkd_state & RCU_EXP_BLKD) != !(rnp->expmask &
/// rdp->grpmask))` (tree_plugin.h:262-263 — the C's second
/// per-callsite static; env-inert alongside the pair above).
pub const WARN_SITE_CTXT_XOR_EXP: u32 = 36;
/// `rcu_flavor_sched_clock_irq`'s
/// `else if (!WARN_ON_ONCE(rcu_preempt_depth()))`
/// (tree_plugin.h:849) — fires only for a NEGATIVE nesting (the
/// task corpus's P1 unbalanced-decrement shape), skipping that
/// tick's QS report.
pub const WARN_SITE_FLAVOR_DEPTH: u32 = 37;

/// The grace-period machine: `rcu_state` + the single `rcu_node` +
/// the environment constants + the seam counters. The per-CPU GP
/// fields live on [`RcuData`] (crate root) exactly as in the C's
/// `struct rcu_data`; the frozen functions that touch `rcu_state`
/// AND an `rcu_data` take both — the C's implicit globals become
/// explicit parameters here (the recorded injection convention of
/// `GpPollState`).
pub struct Machine {
    /// `rcu_state`.
    pub state: RcuState,
    /// The single-node tree (root == leaf == `rcu_state.node[0]`,
    /// `rcu_state.level[0]`); design §5.
    pub node: RcuNode,
    /// `qhimark` (tree.c:422, default `DEFAULT_RCU_QHIMARK`).
    pub qhimark: i64,
    /// `qlowmark` (tree.c:424, default `DEFAULT_RCU_QLOMARK`) — the
    /// rcu_do_batch blimit-recovery gate (G-4b).
    pub qlowmark: i64,
    /// `rcu_divisor` (tree.c:438, boot 7) — the rcu_do_batch
    /// `pending >> div` quantum boost (G-4b).
    pub rcu_divisor: i64,
    /// `rcu_resched_ns` (tree.c:442, boot 3 ms) — the rcu_do_batch
    /// time-limit window (G-4b; inert under the local_clock/jiffies
    /// env constants but carried for the clamp arithmetic).
    pub rcu_resched_ns: i64,
    /// The RCU_SOFTIRQ raise bit (G-4b): the env state
    /// `raise_softirq(RCU_SOFTIRQ)` sets via the frozen
    /// `invoke_rcu_core` and the interpreter's `R` op (one softirq
    /// dispatch) clears; the P record's `sw` column.
    pub si_pending: bool,
    /// `seq_gpwrap_lag` (tree.c:777 default `ULONG_MAX / 4`; the
    /// module-param write path never exercised).
    pub seq_gpwrap_lag: u64,
    /// `rcu_num_nodes` (1 in this geometry — rcu_gp_slow's modulus).
    pub rcu_num_nodes: i64,
    /// The fail-loud seams.
    pub seams: SeamCounters,
    /// The `note_gp_changes` CALLS-IN counter (the dump's note
    /// column — the C harness's entry wrapper, oracle_main.c).
    pub note_calls: i64,
    /// The WARN_ON_ONCE model. Sites now run past 31 (the M-B.32
    /// blocked-reader callsites), so the ONCE flags are a u64.
    pub warned_sites: u64,
    /// `g_warn_count`: the number of sites fired (reset per
    /// scenario; the flags themselves live across scenarios exactly
    /// as the C's `static bool` do — the interpreter owns that
    /// split and reads these fields).
    pub warn_count: i64,
}

/// `jiffies` — the env constant (the C harness's constant-0 jiffies:
/// the stall recorders run real bookkeeping but no stall can age).
const JIFFIES: u64 = 0;
/// `rcu_jiffies_till_stall_check()` — the env constant.
const TILL_STALL: u64 = 21;
/// `HZ` (the harness's `#define HZ 1000`, CONFIG_HZ=1000 — proven
/// from the reference .config and the golden boot log at F7c).
const HZ: u64 = 1000;
/// `RCU_STALL_RAT_DELAY` (tree_stall.h) — `3 * HZ`, the
/// `check_cpu_stall` other-CPU leg's grace window.
const RCU_STALL_RAT_DELAY: u64 = 3 * HZ;
/// `PER_RCU_NODE_PERIOD` (tree.c:213).
const PER_RCU_NODE_PERIOD: i64 = 3;
/// `NSEC_PER_MSEC` / `NSEC_PER_SEC` / `HZ` (env: CONFIG_HZ=1000) —
/// the G-4b `npj = NSEC_PER_SEC / HZ` and the `rcu_resched_ns`
/// clamp bounds (rcu_do_batch, tree.c:2605-2612).
const NSEC_PER_MSEC: i64 = 1_000_000;
const NSEC_PER_SEC: i64 = 1_000_000_000;
/// `npj` (the npj the frozen rcu_do_batch computes from the HZ env).
const NPJ: i64 = 1_000_000;
/// `local_clock()` — the env constant 0 (the harness's
/// `#define local_clock() (0ULL)`): rcu_do_batch's 3 ms window
/// never expires (G-4b).
const LOCAL_CLOCK: i64 = 0;
/// `use_softirq` — the !CONFIG_RCU_BOOST boot value (tree.c): the
/// LIVE leg of the frozen invoke_rcu_core (G-4b).
const USE_SOFTIRQ: bool = true;
/// `in_serving_softirq()` — the recorded TRUE phase constant: the
/// ONLY rcu_do_batch consumer in the oracle is the `R` op, a softirq
/// DISPATCH of rcu_core (the rcuc-kthread else-legs are dead; G-4b,
/// superseding M-B.27's false — no batch ran then).
const IN_SERVING_SOFTIRQ: bool = true;
/// `need_resched()` — the acting context (the driver) never needs a
/// resched (G-4b quantum-stop first disjunct).
const NEED_RESCHED: bool = false;
/// `is_idle_task(current)` — current is the driver, never the idle
/// task (the quantum-stop second disjunct, always true).
const IS_IDLE_TASK: bool = false;
/// `rdp->rcu_cpu_kthread_status == RCU_KTHREAD_RUNNING` — never:
/// no rcuc kthread exists at this phase (the G-4b dead-leg
/// conjunct).
const KTHREAD_RUNNING: bool = false;
/// `rcu_scheduler_fully_active` — the boot value (set in rcu_init):
/// rcu_core's do_batch gate (G-4b).
const SCHEDULER_FULLY_ACTIVE: bool = true;
/// `IS_ENABLED(CONFIG_PREEMPT_COUNT)` — the pin's defconfig has
/// CONFIG_PREEMPT_COUNT=y (it is implied by PREEMPT_RCU, the
/// harness's config pin in docs/design/rcu-reader-block.md §1; the
/// C harness compiles with `-DCONFIG_PREEMPT_COUNT=1` since
/// M-B.32). rcu_core's deferred-QS pair therefore takes the pin's
/// BRANCH 1 — `rcu_preempt_deferred_qs(current)` (the live frozen
/// leg); the config-0 else-if with `set_need_resched_current` is
/// the compile-OUT shape (M-B.26-era §7 note superseded: the
/// branch-1 leg is outcome-equivalent for the pre-M-B.32 corpora,
/// whose acting task never holds nesting or a special word).
const CONFIG_PREEMPT_COUNT: bool = true;
/// `IS_ENABLED(CONFIG_RCU_DOUBLE_CHECK_CB_TIME)` — config 0 (the
/// rcu_do_batch time-limit jiffies term, G-4b).
const CONFIG_RCU_DOUBLE_CHECK_CB_TIME: bool = false;

/// `rcu_seq_start` (kernel/rcu/rcu.h:103-108) — pure form: the
/// callsite supplies the WARN site id (the C's ONCE flag is a
/// per-callsite static). Returns whether the WARN fired.
fn seq_start(sp: &mut u64) -> bool {
    *sp = sp.wrapping_add(1);
    fence(Ordering::SeqCst); // :106 smp_mb
    rcu_seq_state(*sp) != 1
}

/// `rcu_seq_endval` (kernel/rcu/rcu.h:111-114).
fn seq_endval(sp: u64) -> u64 {
    (sp | RCU_SEQ_STATE_MASK).wrapping_add(1)
}

/// `rcu_seq_end` (kernel/rcu/rcu.h:117-122) — pure form; returns
/// whether the WARN fired.
fn seq_end(sp: &mut u64) -> bool {
    fence(Ordering::SeqCst); // :119 smp_mb
    let warn = rcu_seq_state(*sp) == 0;
    *sp = seq_endval(*sp);
    warn
}

impl Machine {
    /// A freshly reset machine (the legacy static-zero premise —
    /// [`Machine::boot_gp`] layers the CPU_STARTING effects on top).
    pub const fn new() -> Self {
        Self {
            state: RcuState::zeroed(),
            node: RcuNode::zeroed(),
            qhimark: DEFAULT_RCU_QHIMARK,
            qlowmark: DEFAULT_RCU_QLOMARK,
            rcu_divisor: 7,
            rcu_resched_ns: 3 * NSEC_PER_MSEC,
            si_pending: false,
            seq_gpwrap_lag: u64::MAX / 4,
            rcu_num_nodes: 1,
            seams: SeamCounters::ZERO,
            note_calls: 0,
            warned_sites: 0,
            warn_count: 0,
        }
    }

    /// The boot model (design §5): the rcu_cpu_starting
    /// (CPU_STARTING) effect per online CPU — the node/state half
    /// (`rnp->qsmaskinitnext |= rdp->grpmask`, ncpus/n_online_cpus);
    /// the rdp half (grpmask, mynode, beenonline, cpu_no_qs.b.norm =
    /// true, core_needs_qs = false, iw_gp_seq = gp_seq - 1 per
    /// tree.c:4343-4349 + the ENABLED cblist via rcu_segcblist_init
    /// per tree.c:3195-3198) is driven by the CALLER (the RcuData
    /// lives outside the machine, as it lives in the per-cpu array).
    pub fn boot_gp(&mut self, cpus_possible: usize) {
        for c in 0..cpus_possible {
            self.node.qsmaskinitnext |= 1u64 << c;
            self.state.ncpus += 1;
            self.state.n_online_cpus += 1;
        }
    }

    /// Per-scenario reset (the oracle grammar's `# scenario` line):
    /// zero the whole machine EXCEPT `warned_sites` — the C's
    /// WARN_ON_ONCE statics live across scenarios while
    /// `g_warn_count` resets (the harness's dump-state contract).
    pub fn reset_scenario(&mut self) {
        self.state = RcuState::zeroed();
        self.node = RcuNode::zeroed();
        self.qhimark = DEFAULT_RCU_QHIMARK;
        self.qlowmark = DEFAULT_RCU_QLOMARK;
        self.rcu_divisor = 7;
        self.rcu_resched_ns = 3 * NSEC_PER_MSEC;
        self.si_pending = false;
        self.seq_gpwrap_lag = u64::MAX / 4;
        self.rcu_num_nodes = 1;
        self.seams = SeamCounters::default();
        self.note_calls = 0;
        self.warn_count = 0;
        // The C's zero_machines re-init of the blkd_tasks head
        // (oracle_main.c:1634-1635) — INIT_LIST_HEAD runs IN PLACE
        // (the address-stable machine contract of the struct docs).
        self.node.blkd_tasks.init();
    }

    /// Per-WARN_ON_ONCE-site ONCE firing (the C's static-bool-per-
    /// callsite + g_warn_count++).
    fn warn_once(&mut self, site: u32) {
        let bit = 1u64 << site;
        if self.warned_sites & bit == 0 {
            self.warned_sites |= bit;
            self.warn_count += 1;
        }
    }

    /// `rcu_gp_in_progress` (tree.c:220-223):
    /// `rcu_seq_state(rcu_seq_current(&rcu_state.gp_seq))`.
    pub fn gp_in_progress(&self) -> bool {
        rcu_seq_state(self.state.gp_seq) != 0
    }

    /// `get_state_synchronize_rcu_full` (tree.c:3488-3502):
    /// `smp_mb()` then `gsp->norm = rcu_seq_snap(&rcu_state.gp_seq)`
    /// + `gsp->exp = rcu_seq_snap(&rcu_state.expedited_sequence)`.
    fn get_state_full(&self) -> RcuGpSeq {
        // "Any prior manipulation of RCU-protected data must happen
        // before the loads" (:3490-3492) — the :3496 smp_mb:
        fence(Ordering::SeqCst);
        RcuGpSeq {
            norm: rcu_seq_snap(self.state.gp_seq),
            exp: rcu_seq_snap(self.state.expedited_sequence),
        }
    }

    /// The READ half of `poll_state_synchronize_rcu_full`
    /// (tree.c:3667-3675 → the unordered core :3620-3629): the
    /// ROOT node's gp_seq + expedited_sequence. This is what the
    /// cblist `advance` consumes — the [`GpPollState`] seam of the
    /// prior slice, now BUILT by the machine instead of injected
    /// (the `advance(&GpPollState)` signature unchanged).
    fn poll_state(&self) -> GpPollState {
        fence(Ordering::SeqCst); // :3668's smp_mb (order against
                                 // root rcu_node GP cleanup); the
                                 // unordered test + the trailing mb
                                 // stay inside GpPollState::poll_full
        GpPollState {
            root_gp_seq: self.node.gp_seq,
            expedited_sequence: self.state.expedited_sequence,
        }
    }

    /// `rcu_gp_kthread_wake` (tree.c:1115-1125): `t =
    /// READ_ONCE(rcu_state.gp_kthread)` — NULL in this model (no
    /// kthreads), so the `|| !t` clause returns; the calling context
    /// is never the kthread either (the `current == t` clause). The
    /// wake bookkeeping stays VISIBLE (dead only while
    /// `gp_kthread_exists == false`).
    fn kthread_wake(&mut self) {
        if self.state.gp_flags == 0 || !self.state.gp_kthread_exists {
            return;
        }
        self.state.gp_wake_time = JIFFIES;
        self.state.gp_wake_seq = self.state.gp_seq;
        // swake_up_one(&rcu_state.gp_wq) — no waiters exist.
    }

    /// `rcu_sr_normal_gp_init` (tree.c:1773-1803): `first =
    /// READ_ONCE(rcu_state.srs_next.first)` — the pool is EMPTY (no
    /// synchronize_rcu-normal users at this phase), so the `!first`
    /// early return hands back `start_new_poll == false`.
    fn sr_normal_gp_init(&self) -> bool {
        false // srs_next.first == NULL (pinned empty)
    }

    /// `rcu_sr_normal_gp_cleanup` (tree.c:1712-1768):
    /// `wait_tail = rcu_state.srs_wait_tail` — NULL (the init above
    /// never set one) → the first return.
    fn sr_normal_gp_cleanup(&self) {}

    /// `rcu_poll_gp_seq_start` (tree.c:1408-1421).
    fn poll_gp_seq_start(&mut self) {
        if rcu_seq_state(self.state.gp_seq_polled) == 0 && seq_start(&mut self.state.gp_seq_polled)
        {
            self.warn_once(WARN_SITE_SEQ_START_POLL);
        }
        self.state.gp_seq_polled_snap = self.state.gp_seq_polled;
    }

    /// `rcu_poll_gp_seq_end` (tree.c:1424-1441).
    fn poll_gp_seq_end(&mut self) {
        let snap = self.state.gp_seq_polled_snap;
        if snap != 0 && snap == self.state.gp_seq_polled {
            if seq_end(&mut self.state.gp_seq_polled) {
                self.warn_once(WARN_SITE_SEQ_END_POLL);
            }
            self.state.gp_seq_polled_snap = 0;
            self.state.gp_seq_polled_exp_snap = 0;
        } else {
            self.state.gp_seq_polled_snap = 0;
        }
    }

    /// `record_gp_stall_check_time` (tree_stall.h:201-213).
    fn record_gp_stall_check_time(&mut self) {
        self.state.gp_start = JIFFIES;
        let j1 = TILL_STALL;
        fence(Ordering::SeqCst); // the :207 smp_mb (->gp_start
                                 // before ->jiffies_stall and the
                                 // caller's ->gp_seq)
        self.state.nr_fqs_jiffies_stall = 0;
        self.state.jiffies_stall = JIFFIES.wrapping_add(j1);
        self.state.jiffies_resched = JIFFIES + j1 / 2;
        self.state.n_force_qs_gpstart = self.state.n_force_qs;
    }

    /// `zero_cpu_stall_ticks` (tree_stall.h:216-221).
    fn zero_cpu_stall_ticks(&self, rdp: &mut RcuData) {
        rdp.ticks_this_gp = 0;
        rdp.softirq_snap = 0; // kstat_softirqs_cpu ≡ 0 (env)
        rdp.last_fqs_resched = JIFFIES;
    }

    /// `rcu_gp_slow` (tree.c:1366-1371 + the :1359 suppression
    /// helper — `rcu_gp_slow_suppress == NULL` → never suppressed):
    /// the delay params are 0 in the reference config (gp_preinit/
    /// gp_init/gp_cleanup_delay), so `delay > 0` is always false and
    /// schedule_timeout_idle never runs.
    fn gp_slow(&self, delay: i64) {
        if delay > 0
            && rcu_seq_ctr(self.state.gp_seq).is_multiple_of(
                self.rcu_num_nodes as u64 * PER_RCU_NODE_PERIOD as u64 * delay as u64,
            )
        {
            // schedule_timeout_idle(delay) — unreachable (delay ≡ 0
            // in the reference config).
        }
    }

    /// `list_empty(&rnp->blkd_tasks)` (list.h:264-267, the head at
    /// `&rnp->blkd_tasks`) — with the recorded zero-head convention
    /// of the [`RcuNode`] docs: a never-INIT'd (static-zero) head is
    /// the empty list.
    fn blkd_list_empty(&self) -> bool {
        let head = core::ptr::addr_of!(self.node.blkd_tasks) as u64;
        let next = self.node.blkd_tasks.next;
        next == 0 || next == head
    }

    /// `rcu_preempt_has_tasks` (tree_plugin.h:467-470):
    /// `!list_empty(&rnp->blkd_tasks)` — LIVE since M-B.32.
    pub fn preempt_has_tasks(&self) -> bool {
        !self.blkd_list_empty()
    }

    /// `rcu_preempt_blocked_readers_cgp` (tree_plugin.h:381-384):
    /// `READ_ONCE(rnp->gp_tasks) != NULL` — LIVE since M-B.32 (the
    /// spans-gp scenario gates the GP completion on it).
    pub fn preempt_blocked_readers_cgp(&self) -> bool {
        self.node.gp_tasks.is_some()
    }

    /// `rcu_preempt_check_blocked_tasks` (tree_plugin.h:810-827) —
    /// LIVE since M-B.32: the WARN'd blocked readers route to the
    /// `dump_blkd` fail-loud seam; a node with blocked tasks and a
    /// wait owed points `gp_tasks` at the list's first entry
    /// (`WRITE_ONCE(rnp->gp_tasks, rnp->blkd_tasks.next)`
    /// :819-820 — the entry address IS the pin's pointer value, no
    /// container_of needed); the trailing WARN(rnp->qsmask)
    /// evaluates (gp_init runs this BEFORE assigning qsmask, so it
    /// sees the PREVIOUS GP's residue — 0).
    fn preempt_check_blocked_tasks(&mut self) {
        if self.preempt_blocked_readers_cgp() {
            self.warn_once(WARN_SITE_CHECKBLK_GPTASKS);
            self.seams.dump_blkd += 1; // dump_blkd_tasks (fail-loud)
        }
        if self.preempt_has_tasks() && (self.node.qsmaskinit != 0 || self.node.wait_blkd_tasks) {
            // The head was INIT'd by the boot that made enrollment
            // possible (never-INIT'd heads read EMPTY above, so
            // blkd_tasks.next is a real entry here).
            self.node.gp_tasks = Some(self.node.blkd_tasks.next);
            // container_of(gp_tasks, task_struct, rcu_node_entry)
            // is only the trace's pid source — elided.
        }
        if self.node.qsmask != 0 {
            self.warn_once(WARN_SITE_CHECKBLK_QSMASK);
        }
    }

    /// `rcu_preempt_boost_start_gp` (tree_plugin.h:1392-1394, the
    /// variant the reference config selects): empty body.
    fn preempt_boost_start_gp(&self) {}

    /// `rcu_init_new_rnp` (tree.c:4191-4211): the WARN's condition
    /// is `rnp->wait_blkd_tasks` — the ONLY call site (tree.c:1939)
    /// is gated on `!rnp->wait_blkd_tasks`, so the WARN is
    /// structurally false; the walk `rnp = rnp->parent` is None at
    /// the single node → immediate return.
    fn init_new_rnp(&self) {}

    /// `rcu_cleanup_dead_rnp` (tree.c:4157-4183): `!IS_ENABLED
    /// (CONFIG_HOTPLUG_CPU)` → the first early return.
    fn cleanup_dead_rnp(&self) {}

    /// `rcu_gpnum_ovf` (tree.c:803-813).
    fn gpnum_ovf(&self, rdp: &mut RcuData, rnp_gp_seq: u64) {
        if ULONG_CMP_LT(rdp.gp_seq.wrapping_add(self.seq_gpwrap_lag), rnp_gp_seq) {
            rdp.gpwrap = true;
            rdp.gpwrap_count += 1;
        }
        if ULONG_CMP_LT(rdp.iw_gp_seq.wrapping_add(u64::MAX / 4), rnp_gp_seq) {
            rdp.iw_gp_seq = rnp_gp_seq.wrapping_add(u64::MAX / 4);
        }
    }

    /// `rcu_disable_urgency_upon_qs` (tree.c:722-731):
    /// `tick_nohz_full_cpu ≡ false` (env) → the forced-tick leg
    /// never fires.
    fn disable_urgency_upon_qs(&self, rdp: &mut RcuData) {
        rdp.rcu_urgent_qs = false;
        rdp.rcu_need_heavy_qs = false;
    }

    /// `rcu_start_this_gp` (tree.c:1014-1082) — `rnp_start` is the
    /// root (the only node); the funnel walk is a single iteration
    /// exiting at the `!rnp->parent` break.
    fn start_this_gp(&mut self, rdp: &mut RcuData, gp_seq_req: u64) -> bool {
        let mut ret = false;
        // trace "Startleaf"
        if ULONG_CMP_GE(self.node.gp_seq_needed, gp_seq_req)
            || rcu_seq_started(self.node.gp_seq, gp_seq_req)
        {
            // "Prestarted" → unlock_out (:1034-1040).
            self.unlock_out_push(rdp, gp_seq_req);
            return false;
        }
        self.node.gp_seq_needed = gp_seq_req;
        if rcu_seq_state(self.node.gp_seq) != 0 {
            // "GP is in progress: rcu_gp_cleanup() will see the
            // marking" → "Startedleaf" → unlock_out (:1042-1050).
            self.unlock_out_push(rdp, gp_seq_req);
            return false;
        }
        // `if (rnp != rnp_start && rnp->parent != NULL)` — n/a;
        // `if (!rnp->parent) break;` — taken ("At root, and perhaps
        // also leaf.").
        // "If GP already in progress, just leave, otherwise start
        // one." (:1055-1072)
        if self.gp_in_progress() {
            // "Startedleafroot"
        } else {
            // "Startedroot"
            self.state.gp_flags |= RCU_GP_FLAG_INIT;
            self.state.gp_req_activity = JIFFIES;
            if self.state.gp_kthread_exists {
                ret = true; // Caller must wake the GP kthread.
            }
            // else: "NoGPkthread" (:1066-1068) → unlock_out.
        }
        self.unlock_out_push(rdp, gp_seq_req);
        ret
    }

    /// `rcu_start_this_gp`'s unlock_out leg (tree.c:1074-1079):
    /// push the furthest-requested GP to the leaf and the rdp — the
    /// single-node leaf IS the root, so the C's
    /// `rnp_start->gp_seq_needed = rnp->gp_seq_needed` is a
    /// self-write (kept visible).
    fn unlock_out_push(&mut self, rdp: &mut RcuData, gp_seq_req: u64) {
        if ULONG_CMP_LT(gp_seq_req, self.node.gp_seq_needed) {
            // C also writes `rnp_start->gp_seq_needed =
            // rnp->gp_seq_needed` — the self-write is an observability
            // no-op for the racing READ_ONCEs that motivate the
            // WRITE_ONCEs, and single-node has rnp_start == rnp.
            rdp.gp_seq_needed = self.node.gp_seq_needed;
        }
    }

    /// `rcu_accelerate_cbs` (tree.c:1139-1176).
    fn accelerate_cbs(&mut self, rdp: &mut RcuData) -> bool {
        // If no pending (not yet ready to invoke) callbacks,
        // nothing to do. (:1147-1149)
        if !rdp.cblist.pend_cbs() {
            return false;
        }
        // "Callbacks are often registered with incomplete
        // grace-period information... the following code checks
        // this estimate and improves it when possible" (:1151-1160)
        let gs = self.get_state_full();
        let mut ret = false;
        if rdp.cblist.accelerate(&gs) {
            ret = self.start_this_gp(rdp, gs.norm);
        }
        // The AccWaitCB/AccReadyCB traces + SegCbPreAcc/PostAcc are
        // observation-only (elided, the crate convention).
        ret
    }

    /// `rcu_accelerate_cbs_unlocked` (tree.c:1185-1203).
    fn accelerate_cbs_unlocked(&mut self, rdp: &mut RcuData) {
        let gs = self.get_state_full();
        if !rdp.gpwrap && ULONG_CMP_GE(rdp.gp_seq_needed, gs.norm) {
            // "Old request still live, so mark recent callbacks."
            let _ = rdp.cblist.accelerate(&gs);
            return;
        }
        // raw_spin_lock_rcu_node(rnp) — the machine's node.
        let needwake = self.accelerate_cbs(rdp);
        if needwake {
            self.kthread_wake();
        }
    }

    /// `rcu_advance_cbs` (tree.c:1215-1232).
    fn advance_cbs(&mut self, rdp: &mut RcuData) -> bool {
        if !rdp.cblist.pend_cbs() {
            return false;
        }
        // "Find all callbacks whose grace periods have completed
        // (either normal or expedited) and put them into the
        // RCU_DONE_TAIL sublist." — the machine supplies the
        // GpPollState (the prior slice's seam, now internal).
        let poll = self.poll_state();
        rdp.cblist.advance(&poll);
        // "Classify any remaining callbacks."
        self.accelerate_cbs(rdp)
    }

    /// `__note_gp_changes` (tree.c:1269-1316). `rcu_rdp_is_offloaded
    /// ≡ false` (NOCB unset): the `if (!offloaded)` legs always run.
    fn note_gp_changes_core(&mut self, rdp: &mut RcuData) -> bool {
        // "Nothing to do" (:1277-1279):
        if rdp.gp_seq == self.node.gp_seq {
            return false;
        }
        let ret;
        // "Handle the ends of any preceding grace periods first."
        if rcu_seq_completed_gp(rdp.gp_seq, self.node.gp_seq) || rdp.gpwrap {
            ret = self.advance_cbs(rdp); // "Advance CBs."
            rdp.core_needs_qs = false;
            // trace "cpuend" — elided.
        } else {
            ret = self.accelerate_cbs(rdp); // "Recent CBs."
            if rdp.core_needs_qs {
                let qm = self.node.qsmask;
                rdp.core_needs_qs = (qm & rdp.grpmask) != 0;
            }
        }
        // "Now handle the beginnings of any new-to-this-CPU grace
        // periods." (:1292-1306)
        if rcu_seq_new_gp(rdp.gp_seq, self.node.gp_seq) || rdp.gpwrap {
            // trace "cpustart" — elided.
            let qm = self.node.qsmask;
            let need_qs = (qm & rdp.grpmask) != 0;
            rdp.cpu_no_qs_norm = need_qs;
            rdp.core_needs_qs = need_qs;
            self.zero_cpu_stall_ticks(rdp);
        }
        rdp.gp_seq = self.node.gp_seq; // "Remember new GP state."
        if ULONG_CMP_LT(rdp.gp_seq_needed, self.node.gp_seq_needed) || rdp.gpwrap {
            rdp.gp_seq_needed = self.node.gp_seq_needed;
        }
        // IS_ENABLED(CONFIG_PROVE_RCU) → the last_sched_clock write:
        // config-off.
        rdp.gpwrap = false;
        self.gpnum_ovf(rdp, self.node.gp_seq);
        ret
    }

    /// `note_gp_changes` (tree.c:1318-1337) — the CALLS-IN counter
    /// (the dump's note column) fires first, mirroring the C
    /// harness's entry wrapper (oracle_main.c).
    pub fn note_gp_changes(&mut self, rdp: &mut RcuData) {
        self.note_calls += 1;
        let rnp_gp_seq = self.node.gp_seq;
        // The `|| !raw_spin_trylock_rcu_node(rnp)` leg: the trylock
        // always succeeds (single machine).
        if rdp.gp_seq == rnp_gp_seq && !rdp.gpwrap {
            return;
        }
        let needwake = self.note_gp_changes_core(rdp);
        // rcu_strict_gp_check_qs(): !CONFIG_RCU_STRICT_GRACE_PERIOD
        // → empty (tree.c:1255-1261).
        if needwake {
            self.kthread_wake();
        }
    }

    /// `rcu_report_qs_rsp` (tree.c:2348-2356).
    fn report_qs_rsp(&mut self) {
        if !self.gp_in_progress() {
            self.warn_once(WARN_SITE_RSP_NOTINPROGRESS);
        }
        self.state.gp_flags |= RCU_GP_FLAG_FQS;
        // raw_spin_unlock_irqrestore(root) — the machine's node.
        self.kthread_wake();
    }

    /// `rcu_report_qs_rnp` (tree.c:2372-2427) — the upward walk is
    /// the single root: one iteration, `parent == NULL` → break
    /// holding the root lock → fall through to rsp. `oldmask` (the
    /// child-already-zeroed WARN) is 0 by construction on the only
    /// level; the non-leaf blocked WARN is structurally false (leaf).
    fn report_qs_rnp(&mut self, mask: u64, gps: u64) {
        // "Walk up the rcu_node hierarchy."
        if ((self.node.qsmask & mask) == 0) && mask != 0 {
            // "Our bit has already been cleared... done." (:2384)
            return;
        }
        if self.node.gp_seq != gps {
            // "...or the relevant grace period is already over."
            return;
        }
        self.node.qsmask &= !mask;
        if self.node.qsmask != 0 || self.preempt_blocked_readers_cgp() {
            // "Other bits still set at this level, so done."
            return;
        }
        self.node.completedqs = self.node.gp_seq;
        // `mask = rnp->grpmask; if (rnp->parent == NULL) break;`
        // (holding the root lock) — taken.
        // "Get here if we are the last CPU to pass through a
        // quiescent state for this grace period." (:2421-2426)
        self.report_qs_rsp();
    }

    /// `rcu_report_qs_rdp` (tree.c:2475-2522). The
    /// `WARN_ON_ONCE(rdp->cpu != smp_processor_id())` identity check
    /// is the harness's own consistency (the caller passes the rdp
    /// OF THE ACTING CPU — never violated in the corpus, recorded).
    fn report_qs_rdp(&mut self, rdp: &mut RcuData) {
        if rdp.cpu_no_qs_norm || rdp.gp_seq != self.node.gp_seq || rdp.gpwrap {
            // "The grace period in which this quiescent state was
            // recorded has ended, so don't report it upwards."
            rdp.cpu_no_qs_norm = true; // "need qs for new gp."
            return;
        }
        let mask = rdp.grpmask;
        rdp.core_needs_qs = false;
        if (self.node.qsmask & mask) == 0 {
            return;
        }
        // "This GP can't end until cpu checks in, so all of our
        // callbacks can be processed during the next GP."
        if self.accelerate_cbs(rdp) {
            // "So complain, but don't awaken." (:2513-2516)
            self.warn_once(WARN_SITE_RDP_ACCEL);
        }
        self.disable_urgency_upon_qs(rdp);
        let gps = self.node.gp_seq;
        self.report_qs_rnp(mask, gps);
        // ^^^ released the rnp lock.
    }

    /// `rcu_check_quiescent_state` (tree.c:2530-2555).
    pub fn check_quiescent_state(&mut self, rdp: &mut RcuData) {
        // "Check for grace-period ends and beginnings."
        self.note_gp_changes(rdp);
        // "Does this CPU still need to do its part for current
        // grace period?"
        if !rdp.core_needs_qs {
            return;
        }
        // "Was there a quiescent state since the beginning of the
        // grace period?"
        if rdp.cpu_no_qs_norm {
            return;
        }
        // "Tell RCU we are done."
        self.report_qs_rdp(rdp);
    }

    /// `rcu_qs` (tree_plugin.h:298-309): the per-CPU norm-bit clear
    /// (the `WRITE_ONCE(current->rcu_read_unlock_special.b.need_qs,
    /// false)` targets the acting task — env model, the C harness's
    /// g_current_task; no machine state here).
    pub fn rcu_qs(&self, rdp: &mut RcuData) {
        if rdp.cpu_no_qs_norm {
            rdp.cpu_no_qs_norm = false;
            fence(Ordering::SeqCst); // the :306 barrier() ("Co-
                                     // ordinate with
                                     // rcu_flavor_sched_clock_irq")
        }
    }

    /// `rcu_future_gp_cleanup` (tree.c:1088-1098).
    fn future_gp_cleanup(&mut self) -> bool {
        let needmore = ULONG_CMP_LT(self.node.gp_seq, self.node.gp_seq_needed);
        if !needmore {
            self.node.gp_seq_needed = self.node.gp_seq; // "Avoid
                                                        // counter
                                                        // wrap."
        }
        needmore
    }

    /// `rcu_gp_fqs_check_wake` (tree.c:2032-2050) — `gfp` arrives
    /// pre-READ by the caller (the C's `int gpflags` from the GP
    /// kthread's fqs wait).
    pub fn gp_fqs_check_wake(&self, gfp: &mut i32) -> bool {
        // "If under overload conditions, force an immediate FQS
        // scan."
        if *gfp & RCU_GP_FLAG_OVLD != 0 {
            return true;
        }
        // "Someone like call_rcu() requested a force-quiescent-
        // state scan."
        *gfp = self.state.gp_flags;
        if *gfp & RCU_GP_FLAG_FQS != 0 {
            return true;
        }
        // "The current grace period has completed."
        if self.node.qsmask == 0 && !self.preempt_blocked_readers_cgp() {
            return true;
        }
        false
    }

    /// `rcu_gp_init` (tree.c:1831-2026) — `rdp` is the acting CPU's
    /// data: THE GP-KTHREAD MODEL RUNS ON CPU 0 (the frozen
    /// this_cpu_ptr(&rcu_data) legs), the design §4 model the corpus
    /// encodes with the `G` op.
    pub fn gp_init(&mut self, rdp: &mut RcuData) -> bool {
        self.state.gp_activity = JIFFIES;
        if self.state.gp_flags == 0 {
            // "Spurious wakeup, tell caller to go back to sleep."
            return false;
        }
        self.state.gp_flags = 0; // "Clear all flags: New GP."
        if self.gp_in_progress() {
            // "Grace period already in progress, don't start
            // another." (:1852-1859)
            self.warn_once(WARN_SITE_GP_INIT_INPROGRESS);
            return false;
        }
        // "Advance to a new grace period and initialize state."
        self.record_gp_stall_check_time();
        // "A new wait segment must be started before gp_seq
        // advanced" (:1872-1877).
        let start_new_poll = self.sr_normal_gp_init();
        // "rcu_seq_start() must happen BEFORE the CPU hotplug scan"
        // (:1878-1895):
        if seq_start(&mut self.state.gp_seq) {
            self.warn_once(WARN_SITE_SEQ_START_GPINIT);
        }
        // The PROVE_RCU done_exact guardband WARN: config-off.
        self.poll_gp_seq_start();
        if start_new_poll {
            self.seams.poll_new += 1; // (void)start_poll_synchronize_rcu()
        }
        // "Apply per-leaf buffered online and offline operations."
        self.state.gp_state = RCU_GP_ONOFF;
        // rcu_for_each_leaf_node — the single leaf:
        if self.node.qsmaskinit == self.node.qsmaskinitnext && !self.node.wait_blkd_tasks {
            // "Nothing to do on this leaf rcu_node structure."
        } else {
            // "Record old state, apply changes to ->qsmaskinit."
            let oldmask = self.node.qsmaskinit;
            self.node.qsmaskinit = self.node.qsmaskinitnext;
            // "If zero-ness of ->qsmaskinit changed, propagate up
            // tree."
            if (oldmask == 0) != (self.node.qsmaskinit == 0) {
                if oldmask == 0 {
                    // "First online CPU for rcu_node."
                    if !self.node.wait_blkd_tasks {
                        self.init_new_rnp();
                    }
                } else if self.preempt_has_tasks() {
                    self.node.wait_blkd_tasks = true;
                } else {
                    // "Last offline CPU and can propagate."
                    self.cleanup_dead_rnp();
                }
            }
            if self.node.wait_blkd_tasks && (!self.preempt_has_tasks() || self.node.qsmaskinit != 0)
            {
                self.node.wait_blkd_tasks = false;
                if self.node.qsmaskinit == 0 {
                    self.cleanup_dead_rnp();
                }
            }
        }
        self.gp_slow(0); // gp_preinit_delay ("Races with CPU hotplug.")
                         // "Set the quiescent-state-needed bits... in breadth-first
                         // order" — the single node:
        self.state.gp_state = RCU_GP_INIT;
        {
            self.gp_slow(0); // gp_init_delay
            self.preempt_check_blocked_tasks();
            self.node.qsmask = self.node.qsmaskinit;
            self.node.gp_seq = self.state.gp_seq;
            if rdp.mynode_is_root {
                // "if (rnp == rdp->mynode)" (:1978-1979)
                let _ = self.note_gp_changes_core(rdp);
            }
            self.preempt_boost_start_gp();
            // trace_rcu_grace_period_init — elided.
            // "Quiescent states for tasks on any now-offline CPUs."
            let mask = self.node.qsmask & !self.node.qsmaskinitnext;
            self.node.rcu_gp_init_mask = mask;
            if (mask != 0 || self.node.wait_blkd_tasks) && self.node.level == 0 {
                let gps = self.node.gp_seq;
                self.report_qs_rnp(mask, gps);
            }
            // else: raw_spin_unlock_irq_rcu_node — the machine's
            // node.
        }
        // CONFIG_RCU_STRICT_GRACE_PERIOD off → no on_each_cpu leg.
        // "Immediately report QS for the GP kthread's CPU." (the
        // preempt_disable/enable pair: env no-ops)
        self.rcu_qs(rdp);
        self.report_qs_rdp(rdp);
        true
    }

    /// `rcu_gp_cleanup` (tree.c:2177-2299) — `rdp`: the GP-kthread
    /// model's rdp (cpu 0, design §4), the frozen this_cpu_ptr legs.
    pub fn gp_cleanup(&mut self, rdp: &mut RcuData) {
        self.state.gp_activity = JIFFIES;
        self.state.gp_end = JIFFIES;
        let gp_duration = self.state.gp_end.wrapping_sub(self.state.gp_start);
        if gp_duration > self.state.gp_max {
            self.state.gp_max = gp_duration;
        }
        // "safe for us to drop the lock in order to mark the grace
        // period as completed in all of the rcu_node structures."
        self.poll_gp_seq_end();
        // "Propagate new ->gp_seq value to rcu_node structures..."
        let mut new_gp_seq = self.state.gp_seq;
        if seq_end(&mut new_gp_seq) {
            self.warn_once(WARN_SITE_SEQ_END_LOCAL);
        }
        let mut needgp = false;
        // rcu_for_each_node_breadth_first — the single node:
        {
            if self.preempt_blocked_readers_cgp() {
                self.seams.dump_blkd += 1; // dump_blkd_tasks
                                           // (fail-loud)
            }
            if self.node.qsmask != 0 {
                self.warn_once(WARN_SITE_CLEANUP_QSMASK);
            }
            self.node.gp_seq = new_gp_seq;
            // `if (!rnp->parent) smp_mb();` (:2240-2246 — order
            // against failing poll_state_synchronize_rcu_full()):
            fence(Ordering::SeqCst);
            if rdp.mynode_is_root {
                needgp = self.note_gp_changes_core(rdp) || needgp;
            }
            // "smp_mb() provided by prior unlock-lock pair."
            needgp = self.future_gp_cleanup() || needgp;
            // The cbovldmask cb_ovld reset loop
            // (check_cb_ovld_locked): cbovldmask ≡ 0 → no
            // iterations.
            // rcu_nocb_gp_get ≡ NULL / rcu_nocb_gp_cleanup(NULL) ≡
            // the #else no-op (tree_nocb.h:1711-1717).
            // cond_resched_tasks_rcu_qs: env no-op.
            self.state.gp_activity = JIFFIES;
            self.gp_slow(0); // gp_cleanup_delay
        }
        // "Declare grace period done, trace first to use old GP
        // number." (:2261-2264)
        if seq_end(&mut self.state.gp_seq) {
            self.warn_once(WARN_SITE_SEQ_END_STATE);
        }
        self.state.gp_state = RCU_GP_IDLE;
        // "Check for GP requests since above loop."
        if !needgp && ULONG_CMP_LT(self.node.gp_seq, self.node.gp_seq_needed) {
            // trace "CleanupMore"
            needgp = true;
        }
        // "Advance CBs to reduce false positives below." —
        // rcu_rdp_is_offloaded ≡ false (NOCB unset), so the C's
        // `(offloaded || !rcu_accelerate_cbs(...))` short-circuit
        // always takes the accelerate leg:
        let accelled = self.accelerate_cbs(rdp);
        if !accelled && needgp {
            self.state.gp_flags = RCU_GP_FLAG_INIT;
            self.state.gp_req_activity = JIFFIES;
            // trace "newreq" — elided.
        } else {
            // "clear all of the other ->gp_flags bits."
            self.state.gp_flags &= RCU_GP_FLAG_INIT;
        }
        // "Make synchronize_rcu() users aware of the end of old
        // grace period."
        self.sr_normal_gp_cleanup();
        // CONFIG_RCU_STRICT_GRACE_PERIOD off → no on_each_cpu leg.
    }

    /// The `call_rcu_core` GP-kick guard BODY (tree.c:3083-3099) —
    /// the seam the prior slice stubbed, now live: note_gp_changes,
    /// then the no-GP-in-progress request leg OR the mid-GP kick
    /// leg (whose rcu_force_quiescent_state is the fail-loud FQS
    /// seam). Reached from `call_rcu` (crate root) via
    /// [`Machine::call_rcu_core_guard`].
    fn call_rcu_core_kick(&mut self, rdp: &mut RcuData, head: *mut crate::RcuHead) {
        // "Are we ignoring a completed grace period?"
        self.note_gp_changes(rdp);
        // "Start a new grace period if one not already started."
        if !self.gp_in_progress() {
            self.accelerate_cbs_unlocked(rdp);
        } else {
            // "Give the grace period a kick."
            rdp.blimit = DEFAULT_MAX_RCU_BLIMIT;
            if self.state.n_force_qs == rdp.n_force_qs_snap
                && !core::ptr::eq(rdp.cblist.first_pend_cb() as *const _, head as *const _)
            {
                // The REAL rcu_force_quiescent_state since G-4a (the
                // G-1 fail-loud seam retired).
                self.force_quiescent_state();
            }
            rdp.n_force_qs_snap = self.state.n_force_qs;
            rdp.qlen_last_fqs_check = rdp.cblist.n_cbs();
        }
    }

    /// The `call_rcu_core` GP-kick GUARD (tree.c:3081-3082) — the
    /// entry `call_rcu` reaches after the enqueue and the
    /// irq/offline gates (the `!rcu_is_watching()` invoke leg is
    /// the recorded ALWAYS-WATCHING constant).
    pub fn call_rcu_core_guard(&mut self, rdp: &mut RcuData, head: *mut crate::RcuHead) {
        if rdp.cblist.n_cbs() > rdp.qlen_last_fqs_check + self.qhimark {
            self.call_rcu_core_kick(rdp, head);
        }
    }

    /// `invoke_rcu_core` (tree.c:2965-2973) — live since G-4b (the
    /// G-1 fail-loud seam retired): `cpu_online(smp_processor_id())
    /// ≡ true` (the acting CPU), `use_softirq ≡ true` → the observable
    /// raise of the RCU_SOFTIRQ bit ([`Machine::si_pending`], the P
    /// record's `sw` column); the kthread else-leg is the
    /// fail-loud seam (dead with the config's boot value).
    pub fn invoke_rcu_core(&mut self) {
        if USE_SOFTIRQ {
            self.si_pending = true;
        } else {
            self.seams.kthread += 1; // invoke_rcu_core_kthread
        }
    }

    // ---- G-4a FQS forcing (design rcu-grace-slice.md §7) ----

    /// `time_after` (include/linux/jiffies.h): `a` is after `b` iff
    /// the wrapping difference `(long)b - (long)a` is negative (the
    /// harness's macro, identical semantics).
    fn time_after(a: u64, b: u64) -> bool {
        (b.wrapping_sub(a) as i64) < 0
    }

    /// `rcu_watching_snap_in_eqs` (tree.c:294-297) with the
    /// CT_RCU_WATCHING env encoding (bit 0).
    fn watching_snap_in_eqs(snap: i32) -> bool {
        snap & CT_RCU_WATCHING == 0
    }

    /// tree.c's static `rcu_rdp_cpu_online` through the
    /// rcu.h:470-473 !RCU_BOOST `rcu_rnp_online_cpus` (≡
    /// qsmaskinitnext).
    fn rdp_cpu_online(&self, rdp: &RcuData) -> bool {
        rdp.grpmask & self.node.qsmaskinitnext != 0
    }

    /// `rcu_watching_snap_stopped_since` (tree.c:312-326).
    /// `ct_now` is the `ct_rcu_watching_cpu_acquire(rdp->cpu)` read
    /// (the context_tracking env counter array: harness
    /// g_ct_watching, interpreter Runner.ct).
    fn watching_snap_stopped_since(&mut self, snap: i32, ct_now: i32) -> bool {
        if Self::watching_snap_in_eqs(snap) {
            self.warn_once(WARN_SITE_STOPPED_SINCE_EQS);
            return true;
        }
        snap != ct_now
    }

    /// `rcu_watching_snap_save` (tree.c:820-840): 1 credits the
    /// implicit quiescent state (extended quiescent at the snapshot;
    /// trace_rcu_fqs "dti" is an observation hook).
    fn watching_snap_save(&mut self, rdp: &mut RcuData, ct_now: i32) -> i32 {
        rdp.watching_snap = ct_now;
        if Self::watching_snap_in_eqs(rdp.watching_snap) {
            let seq = self.node.gp_seq;
            self.gpnum_ovf(rdp, seq);
            return 1;
        }
        0
    }

    /// `rcu_watching_snap_recheck` (tree.c:856-986). The age legs
    /// mirror verbatim with the recorded env constants —
    /// `jiffies_to_sched_qs` boots 0 (tree.c:451;
    /// adjust_jiffies_till_sched_qs never runs here) and
    /// `tick_nohz_full_cpu ≡ false`, so the resched_cpu legs are
    /// inert with a live record_gp_stall_check_time; the
    /// stall-cputime snap is gated by rcu_cpu_stall_cputime ≡ false.
    fn watching_snap_recheck(&mut self, rdp: &mut RcuData, ct_now: i32) -> i32 {
        if self.watching_snap_stopped_since(rdp.watching_snap, ct_now) {
            let seq = self.node.gp_seq;
            self.gpnum_ovf(rdp, seq);
            return 1;
        }
        if !self.rdp_cpu_online(rdp) {
            // WARN_ON_ONCE + the pr_info diagnostic walk (the
            // harness's pr_* no-ops), then "break things loose
            // after complaining".
            self.warn_once(WARN_SITE_RECHECK_OFFLINE);
            return 1;
        }
        let mut ret = 0i32;
        let jtsq = 0u64; // jiffies_to_sched_qs (tree.c:451 boot 0)
        if !rdp.rcu_need_heavy_qs
            && (Self::time_after(JIFFIES, self.state.gp_start + jtsq * 2)
                || Self::time_after(JIFFIES, self.state.jiffies_resched)
                || self.state.cbovld)
        {
            rdp.rcu_need_heavy_qs = true;
            rdp.rcu_urgent_qs = true; // the smp_store_release pair
        } else if Self::time_after(JIFFIES, self.state.gp_start + jtsq) {
            rdp.rcu_urgent_qs = true;
        }
        // The tick_nohz_full hammer: `tick_nohz_full_cpu(rdp->cpu)`
        // is the harness env false — the leg's ret = -1 branch is
        // unreachable (the resched seam records any sighting).
        if Self::time_after(JIFFIES, self.state.jiffies_resched) {
            if Self::time_after(JIFFIES, rdp.last_fqs_resched + jtsq) {
                rdp.last_fqs_resched = JIFFIES;
                ret = -1;
            }
            if !rdp.iw_pending
                && rdp.iw_gp_seq != self.node.gp_seq
                && self.node.ffmask & rdp.grpmask != 0
            {
                rdp.iw_pending = true;
                rdp.iw_gp_seq = self.node.gp_seq;
                self.seams.irq_work += 1; // irq_work_queue_on
            }
        }
        ret
    }

    /// `force_qs_rnp` (tree.c:2765-2818). The C passes a scan-fn
    /// pointer; `first` selects the frozen save/recheck pair.
    /// `rdps` is the canonical per-CPU array (the C's
    /// `per_cpu_ptr(&rcu_data, cpu)` — with the cpu-0-active driver
    /// discipline the scan always sees the synced copies, the
    /// interpreter's `rdp` IS canonical) and `ct` the
    /// context_tracking counters.
    fn force_qs_rnp(&mut self, first: bool, rdps: &mut [RcuData], ct: &[i32]) {
        self.state.cbovld = self.state.cbovldnext;
        self.state.cbovldnext = false;
        // rcu_for_each_leaf_node — the single leaf (cond_resched and
        // the lock pair are env no-ops):
        self.state.cbovldnext |= self.node.cbovldmask != 0;
        if self.node.qsmask == 0 {
            if self.preempt_blocked_readers_cgp() {
                // "No point in scanning bits because they are all
                // zero. But we might need to priority-boost blocked
                // readers." — rcu_initiate_boost(rnp, flags) over
                // the FROZEN !CONFIG_RCU_BOOST #else stub (M-B.32:
                // the fail-loud `boost` seam retired): the stub's
                // ONLY statement is raw_spin_unlock_irqrestore
                // — an env no-op — then the `continue`. No other
                // machine change (the boost_tasks/rt legs are
                // config-OUT).
            }
            return; // the leaf's continue == the single-node end
        }
        let mut mask = 0u64;
        let mut rsmask = 0u64;
        for cpu in 0..rdps.len() {
            // for_each_leaf_node_cpu_mask (grplo 0).
            if self.node.qsmask & (1u64 << cpu) == 0 {
                continue;
            }
            let ret = if first {
                self.watching_snap_save(&mut rdps[cpu], ct[cpu])
            } else {
                self.watching_snap_recheck(&mut rdps[cpu], ct[cpu])
            };
            if ret > 0 {
                mask |= rdps[cpu].grpmask;
                self.disable_urgency_upon_qs(&mut rdps[cpu]);
            }
            if ret < 0 {
                rsmask |= rdps[cpu].grpmask;
            }
        }
        if mask != 0 {
            // "Idle/offline CPUs, report (releases the rnp lock)."
            let gps = self.node.gp_seq;
            self.report_qs_rnp(mask, gps);
        }
        // for_each_leaf_node_cpu_mask(rnp, cpu, rsmask)
        // resched_cpu(cpu): one seam count per bit (fail-loud).
        self.seams.resched += rsmask.count_ones() as i64;
    }

    /// `rcu_gp_fqs` (tree.c:2055-2086): one round of
    /// quiescent-state forcing.
    pub fn gp_fqs(&mut self, first_time: bool, rdps: &mut [RcuData], ct: &[i32]) {
        let mut nr_fqs = self.state.nr_fqs_jiffies_stall;
        self.state.gp_activity = JIFFIES;
        self.state.n_force_qs += 1;
        if nr_fqs > 3 {
            self.warn_once(WARN_SITE_GP_FQS_NR);
        }
        if nr_fqs != 0 {
            if nr_fqs == 1 {
                self.state.jiffies_stall = JIFFIES + TILL_STALL;
            }
            nr_fqs -= 1;
            self.state.nr_fqs_jiffies_stall = nr_fqs;
        }
        self.force_qs_rnp(first_time, rdps, ct);
        // "Clear flag to prevent immediate re-entry."
        if self.state.gp_flags & RCU_GP_FLAG_FQS != 0 {
            self.state.gp_flags &= !RCU_GP_FLAG_FQS;
        }
    }

    /// `rcu_force_quiescent_state` (tree.c:2819-2854) — reached from
    /// the call_rcu_core kick since G-4a (the fail-loud seam
    /// retired). Single-node funnel: `raw_cpu_read(rcu_data.mynode)`
    /// IS the root, one iteration, the env trylock always succeeds,
    /// and the flag is re-tested under the (env) root lock —
    /// single-threaded, so the two tests see the same value.
    pub fn force_quiescent_state(&mut self) {
        if !self.gp_in_progress() {
            return;
        }
        if self.state.gp_flags & RCU_GP_FLAG_FQS != 0 {
            return; // "someone beat us to it" (funnel ret too)
        }
        self.state.gp_flags |= RCU_GP_FLAG_FQS;
        // rcu_gp_kthread_wake: gp_kthread ≡ NULL — the real body's
        // `!t` early return (gp_wake_seq stays 0, the P column).
    }

    // ---- G-4b callback invoke (design rcu-grace-slice.md §7) ----

    // ---- M-B.32 (G-2/G-3): the blocked-reader family ----
    //
    // docs/design/rcu-reader-block.md. The frozen tree_plugin.h legs
    // over the task crate's blocked-task storage reach it through
    // the [`RcuBlockedTask`] contract; the blkd_tasks list head
    // lives on the node (u64 addresses — the lib/list model, with
    // the [`RcuNode`] docs' zero-head and address-stability
    // contracts), and the list primitives are specialized here
    // (the generic list.h add/del family stays tracked in lib/list
    // for its own first resolver-capable consumer).

    /// The blkd_tasks head address — C's `&rnp->blkd_tasks` (the
    /// first-field rule makes it `&blkd_tasks.next` too, matching
    /// `ListHead::init`'s self-link value).
    fn blkd_head_addr(&self) -> u64 {
        core::ptr::addr_of!(self.node.blkd_tasks) as u64
    }

    /// Read the `{next, prev}` links at `addr` — the head (this
    /// node's field) or a blocked-task pool entry resolved through
    /// the contract (the C's `((struct list_head *)addr)->next/
    /// prev`; the invariant that only THESE addresses ever occur is
    /// the corpus's list-internal link discipline).
    fn blkd_links<T: RcuBlockedTask>(&self, addr: u64) -> (u64, u64) {
        if addr == self.blkd_head_addr() {
            (self.node.blkd_tasks.next, self.node.blkd_tasks.prev)
        } else {
            T::links(addr)
        }
    }

    /// Write the `{next, prev}` links at `addr` (as [`Self::
    /// blkd_links`]). Sequential raw-link writes through transient
    /// accessors — the C's `WRITE_ONCE(prev->next, ...)` legs.
    fn blkd_set_links<T: RcuBlockedTask>(&mut self, addr: u64, next: u64, prev: u64) {
        if addr == self.blkd_head_addr() {
            self.node.blkd_tasks.next = next;
            self.node.blkd_tasks.prev = prev;
        } else {
            T::set_links(addr, next, prev);
        }
    }

    /// `list_add(new, prev)` (list.h:170-173 via `__list_add`
    /// :109-121): `new->next = prev->next`, `new->prev = prev`,
    /// neighbors' cross-links. `new` is the acting task's entry
    /// (`t`, passed by the caller — NEVER reachable as a neighbor
    /// here); `prev` is the head or a pool entry.
    fn blkd_list_add<T: RcuBlockedTask>(&mut self, t: &mut T, prev_addr: u64) {
        let next_addr = self.blkd_links::<T>(prev_addr).0; // prev->next
        let new_addr = t.entry_addr();
        t.entry_set(next_addr, prev_addr); // new->next; new->prev
        let (n_next, _n_prev) = self.blkd_links::<T>(next_addr);
        self.blkd_set_links::<T>(next_addr, n_next, new_addr); // next->prev = new
        let (_p_next, p_prev) = self.blkd_links::<T>(prev_addr);
        self.blkd_set_links::<T>(prev_addr, new_addr, p_prev); // prev->next = new
    }

    /// `list_add_tail(new, head)` (list.h:185-188):
    /// `__list_add(new, head->prev, head)`.
    fn blkd_list_add_tail<T: RcuBlockedTask>(&mut self, t: &mut T) {
        let prev_addr = self.node.blkd_tasks.prev;
        self.blkd_list_add(t, prev_addr);
    }

    /// `list_del_init(&t->rcu_node_entry)` (list.h:130-134 via
    /// `__list_del_entry` :100-106 + `INIT_LIST_HEAD` :51-55):
    /// unlink the neighbors (each resolved head-or-pool), then
    /// self-link the entry.
    fn blkd_list_del_init<T: RcuBlockedTask>(&mut self, t: &mut T) {
        let next_addr = t.entry_next();
        let prev_addr = t.entry_prev();
        let (n_next, _n_prev) = self.blkd_links::<T>(next_addr);
        self.blkd_set_links::<T>(next_addr, n_next, prev_addr); // next->prev = prev
        let (_p_next, p_prev) = self.blkd_links::<T>(prev_addr);
        self.blkd_set_links::<T>(prev_addr, next_addr, p_prev); // prev->next = next
        let self_addr = t.entry_addr();
        t.entry_set(self_addr, self_addr); // INIT_LIST_HEAD
    }

    /// `rcu_preempt_next_node_entry` (tree_plugin.h:452-461): the
    /// entry after `t`, with the head sentinel mapped to None.
    fn preempt_next_node_entry<T: RcuBlockedTask>(&self, t: &T) -> Option<u64> {
        let np = t.entry_next();
        if np == self.blkd_head_addr() {
            None
        } else {
            Some(np)
        }
    }

    /// `rcu_preempt_ctxt_queue` (tree_plugin.h:162-279,
    /// `__releases(rnp->lock)`) — the blkd_state decision table.
    /// Env: `exp_tasks` ≡ None and `expmask` ≡ 0, so blkd_state ∈
    /// {0, GP_TASKS, GP_BLKD, GP_TASKS|GP_BLKD} and the expedited
    /// arms are frozen-but-unreachable; `rdp->cpu_no_qs.b.exp` ≡
    /// false kills the tail report/WARN pair. `t`: C's `current`.
    fn preempt_ctxt_queue<T: RcuBlockedTask>(&mut self, t: &mut T, rdp: &mut RcuData) {
        let blkd_state: i32 = if self.node.gp_tasks.is_some() {
            RCU_GP_TASKS
        } else {
            0
        } + if self.node.exp_tasks.is_some() {
            RCU_EXP_TASKS
        } else {
            0
        } + if self.node.qsmask & rdp.grpmask != 0 {
            RCU_GP_BLKD
        } else {
            0
        } + if self.node.expmask & rdp.grpmask != 0 {
            RCU_EXP_BLKD
        } else {
            0
        };
        // raw_lockdep_assert_held_rcu_node — env no-op.
        if !rdp.mynode_is_root {
            self.warn_once(WARN_SITE_CTXT_MYNODE); // rdp->mynode != rnp
        }
        if self.node.level != 0 {
            self.warn_once(WARN_SITE_CTXT_LEAF); // !rcu_is_leaf_node
        }
        // "RCU better not be waiting on newly onlined CPUs!"
        if self.node.qsmaskinitnext & !self.node.qsmaskinit & self.node.qsmask & rdp.grpmask != 0 {
            self.warn_once(WARN_SITE_CTXT_ONLINING);
        }
        // The decision table. C's `case A | B:` arms are ONE value
        // (bitwise-OR of the RCU_* consts); Rust's `|` in patterns
        // enumerates ALTERNATIVES, so the four arm groups are
        // spelled as the value sets the switch tests (membership
        // equality — same classification, same arm order; the
        // expedited groups mirror the pin's list_add-after-pointer
        // legs over the env-None pointer: reachable only if an
        // expedited GP existed, the expect()s guard the bit ⇒
        // pointer-non-NULL invariant the C dereference relies on).
        const HEAD_CASES: [i32; 5] = [
            0,
            RCU_EXP_TASKS,
            RCU_EXP_TASKS | RCU_GP_BLKD,
            RCU_GP_TASKS,
            RCU_GP_TASKS | RCU_EXP_TASKS,
        ];
        const TAIL_CASES: [i32; 6] = [
            RCU_EXP_BLKD,
            RCU_GP_BLKD,
            RCU_GP_BLKD | RCU_EXP_BLKD,
            RCU_GP_TASKS | RCU_EXP_BLKD,
            RCU_GP_TASKS | RCU_GP_BLKD | RCU_EXP_BLKD,
            RCU_GP_TASKS | RCU_EXP_TASKS | RCU_GP_BLKD | RCU_EXP_BLKD,
        ];
        const AFTER_EXP_CASES: [i32; 3] = [
            RCU_EXP_TASKS | RCU_EXP_BLKD,
            RCU_EXP_TASKS | RCU_GP_BLKD | RCU_EXP_BLKD,
            RCU_GP_TASKS | RCU_EXP_TASKS | RCU_EXP_BLKD,
        ];
        const AFTER_GP_CASES: [i32; 2] = [
            RCU_GP_TASKS | RCU_GP_BLKD,
            RCU_GP_TASKS | RCU_EXP_TASKS | RCU_GP_BLKD,
        ];
        if HEAD_CASES.contains(&blkd_state) {
            // Queue at the HEAD: blocks neither waiting GP.
            let head = self.blkd_head_addr();
            self.blkd_list_add(t, head);
        } else if TAIL_CASES.contains(&blkd_state) {
            // Queue at the TAIL: first arrival blocking a waiting
            // GP.
            self.blkd_list_add_tail(t);
        } else if AFTER_EXP_CASES.contains(&blkd_state) {
            // Second+ expedited blocker: just after exp_tasks.
            let e = self
                .node
                .exp_tasks
                .expect("RCU_EXP_TASKS bit without exp_tasks");
            self.blkd_list_add(t, e);
        } else if AFTER_GP_CASES.contains(&blkd_state) {
            // Second+ normal-GP blocker: just after gp_tasks.
            let g = self
                .node
                .gp_tasks
                .expect("RCU_GP_TASKS bit without gp_tasks");
            self.blkd_list_add(t, g);
        } else {
            self.warn_once(WARN_SITE_CTXT_DEFAULT); // WARN_ON_ONCE(1)
        }
        // "If it was the first one to block either grace period,
        // update the ->gp_tasks ... pointer."
        if self.node.gp_tasks.is_none() && (blkd_state & RCU_GP_BLKD != 0) {
            self.node.gp_tasks = Some(t.entry_addr()); // WRITE_ONCE :255
            if self.node.completedqs == self.node.gp_seq {
                self.warn_once(WARN_SITE_CTXT_ARM);
            }
        }
        if self.node.exp_tasks.is_none() && (blkd_state & RCU_EXP_BLKD != 0) {
            self.node.exp_tasks = Some(t.entry_addr()); // :262
        }
        if (blkd_state & RCU_GP_BLKD == 0) != (self.node.qsmask & rdp.grpmask == 0) {
            self.warn_once(WARN_SITE_CTXT_XOR); // :260-261
        }
        if (blkd_state & RCU_EXP_BLKD == 0) != (self.node.expmask & rdp.grpmask == 0) {
            self.warn_once(WARN_SITE_CTXT_XOR_EXP); // :262-263
        }
        // raw_spin_unlock_rcu_node — env no-op (interrupts stay at
        // the recorded enabled-at-op-boundary state).
        // "Report the quiescent state for the expedited GP": env
        // b.exp ≡ false — both the report leg and the WARN else
        // (WARN_SITE_CTXT_EXP — modeled for callsite completeness)
        // are unreachable:
        //   if blkd_state & RCU_EXP_BLKD && b.exp {
        //       rcu_report_exp_rdp(rdp);
        //   } else if b.exp { self.warn_once(WARN_SITE_CTXT_EXP); }
    }

    /// `rcu_note_context_switch` (tree_plugin.h:324-373, EXPORT) —
    /// the `c <id> <preempt> <cpu>` op's frozen body. `t`: C's
    /// `current` (the interpreter swaps the acting task in, runs
    /// this, and restores — oracle_main.c's `c` case); `rdp`: the
    /// ACTIVE cpu's rdp (the op's cpu — the post-op re-activation
    /// of cpu 0 lives in the interpreter). `rdp->mynode` is the
    /// root (the static mynode wiring): the single-node geometry
    /// makes `rnp` the machine's node — slot 0 of the C's node[].
    pub fn note_context_switch<T: RcuBlockedTask>(
        &mut self,
        t: &mut T,
        rdp: &mut RcuData,
        preempt: bool,
    ) {
        // trace_rcu_utilization("Start") — elided; lockdep_assert
        // — env.
        if !preempt && t.nesting_get() > 0 {
            self.warn_once(WARN_SITE_NOTE_VOLUNTARY); // WARN_ONCE(
                                                      // !preempt && rcu_preempt_depth() > 0, "Voluntary
                                                      // context switch within RCU read-side critical
                                                      // section!") :332
        }
        if t.nesting_get() > 0 && t.blocked_get() == 0 {
            // "Possibly blocking in an RCU read-side critical
            // section." rnp := rdp->mynode (the root); the lock is
            // the env no-op.
            t.blocked_set(1); // t->...b.blocked = true :342
            t.blocked_node_set(Some(0)); // t->rcu_blocked_node = rnp :343
            if !rdp.beenonline {
                self.warn_once(WARN_SITE_NOTE_OFFLINE); // !rcu_rdp_cpu_online
            }
            if t.entry_next() != t.entry_addr() {
                self.warn_once(WARN_SITE_NOTE_QUEUED); // !list_empty
            }
            // trace_rcu_preempt_task — elided (the qsmask-dependent
            // gp_seq / rcu_seq_snap operand moves no state).
            self.preempt_ctxt_queue(t, rdp);
        } else {
            self.preempt_deferred_qs(t, rdp);
        }
        // "we can now note a quiescent state for this CPU" —
        // rcu_qs() = the ACTIVE rdp's.
        self.rcu_qs(rdp);
        // if (rdp->cpu_no_qs.b.exp) rcu_report_exp_rdp — env false.
        // rcu_tasks_qs(current, preempt) — the CONFIG_TASKS_RCU=y
        // rcupdate.h:183 holdout macro over the env task field
        // (rcu_tasks_holdout is NEVER set — the flavor is a tracked
        // obligation, never started here): the read runs, the
        // clear leg is unreachable.
        if !preempt && t.holdout_get() {
            t.holdout_set(false);
        }
        // trace_rcu_utilization("End") — elided.
    }

    /// `rcu_preempt_need_deferred_qs` (tree_plugin.h:600-605) —
    /// LIVE since M-B.32: `this_cpu_read(rcu_data.cpu_no_qs.b.exp)`
    /// is the recorded env constant false (no expedited GP), so the
    /// first disjunct reduces to the acting task's special word;
    /// `rcu_preempt_depth()` is `t`'s nesting (C's `t` and
    /// `current` are the same task at every callsite).
    fn preempt_need_deferred_qs<T: RcuBlockedTask>(t: &T) -> bool {
        t.special_s() != 0 && t.nesting_get() == 0
    }

    /// `rcu_defer_qs_clear` (tree.h:299-302 inline):
    /// `WRITE_ONCE(rdp->defer_qs_pending, DEFER_QS_IDLE)` — the
    /// LIVE field since M-B.32 (the only PENDING setter is the dead
    /// unlock_special if-branch, so it stays IDLE corpus-wide; the
    /// CLEAR legs are real).
    fn defer_qs_clear(rdp: &mut RcuData) {
        rdp.defer_qs_pending = DEFER_QS_IDLE;
    }

    /// `rcu_preempt_deferred_qs` (tree_plugin.h:614-648) — LIVE
    /// since M-B.32 (the CONFIG_PREEMPT_COUNT branch's callee; the
    /// pin's PREEMPT_COUNT=y build selects that branch into this
    /// leg from rcu_core). Need false while the task is still in a
    /// reader reaches the REAL `rcu_defer_qs_clear` (the G-4b-era
    /// seam stub retired); the `local_irq_save` + restore pair is
    /// the env enabled-boundary no-op.
    pub fn preempt_deferred_qs<T: RcuBlockedTask>(&mut self, t: &mut T, rdp: &mut RcuData) {
        if !Self::preempt_need_deferred_qs(t) {
            if t.nesting_get() > 0 {
                Self::defer_qs_clear(rdp);
            }
            return;
        }
        self.preempt_deferred_qs_irqrestore(t, rdp);
    }

    /// `rcu_read_unlock_special` (tree_plugin.h:751-799) — LIVE
    /// since M-B.32 (the M-B.31 fail-loud seam retired: reader.rs
    /// reaches it here through the crate globals, exactly as the
    /// pinned `__rcu_read_unlock` reaches the tree_plugin.h
    /// singletons). Env: `in_nmi()` false; `preempt_count()` ≡ 0 →
    /// `preempt_bh_were_disabled` false; the harness op boundary
    /// runs with irqs enabled (`g_caller_irqs = false`) →
    /// `irqs_were_disabled` false — so the WHOLE if-branch (the
    /// frozen `rcu_unlock_needs_exp_handling` :694-746 — all four
    /// legs env-false: exp_tasks NULL, expmask 0, STRICT and BOOST
    /// compile-OUT — plus the `raise_softirq_irqoff`/
    /// `set_need_resched_current`/`irq_work_queue_on` wake legs,
    /// the `dqs`-witnessed machinery on the C side) is INERT, and
    /// control falls to [`Self::preempt_deferred_qs_irqrestore`].
    pub fn read_unlock_special<T: RcuBlockedTask>(&mut self, t: &mut T, rdp: &mut RcuData) {
        // if (in_nmi()) return; — env false.
        self.preempt_deferred_qs_irqrestore(t, rdp);
    }

    /// `rcu_preempt_deferred_qs_irqrestore` (tree_plugin.h:477-589)
    /// — the special-word drain + blocked-leg heart. Env:
    /// `rdp->defer_qs_pending` starts IDLE (see
    /// [`Self::read_unlock_special`]); `cpu_no_qs.b.exp` ≡ false;
    /// `sync_rcu_exp_done(rnp)` ≡ true (expmask 0 → no exp readers
    /// — carried constants below); the CONFIG_RCU_BOOST block and
    /// the expedited `rcu_report_exp_rnp` leg are compile-OUT/
    /// env-dead. `flags`: the env irq-state payload (enabled at the
    /// op boundary → every `*_irqrestore` unlock leg is a plain
    /// env no-op).
    fn preempt_deferred_qs_irqrestore<T: RcuBlockedTask>(&mut self, t: &mut T, rdp: &mut RcuData) {
        if rdp.defer_qs_pending == DEFER_QS_PENDING {
            Self::defer_qs_clear(rdp);
        }
        let special_s = t.special_s();
        let special_need_qs = t.need_qs_get();
        let special_blocked = t.blocked_get();
        // (b.exp ≡ false is the early-out's second disjunct.)
        if special_s == 0 {
            return; // local_irq_restore(flags) — env no-op.
        }
        t.special_set(0); // t->rcu_read_unlock_special.s = 0 :504
        if special_need_qs != 0 {
            // The !CONFIG_RCU_STRICT_GRACE_PERIOD leg: rcu_qs().
            self.rcu_qs(rdp);
        }
        // if (rdp->cpu_no_qs.b.exp) rcu_report_exp_rdp — env false.
        if special_blocked != 0 {
            // "Clean up if blocked during RCU read-side critical
            // section." rnp := t->rcu_blocked_node — the single-
            // node geometry (note_context_switch only ever stores
            // slot 0); any other slot is a geometry violation
            // (fail loud — the C would silently touch a node that
            // does not exist here).
            let slot = t
                .blocked_node()
                .expect("blocked bit with NULL rcu_blocked_node");
            assert_eq!(
                slot, 0,
                "rcu_blocked_node slot {slot} outside the node[1] geometry"
            );
            // WARN(rnp != t->rcu_blocked_node) :534 — inert by the
            // read above (same store, single-threaded).
            if self.node.level != 0 {
                self.warn_once(WARN_SITE_DQSI_LEAF); // :535
            }
            let empty_norm = !self.preempt_blocked_readers_cgp();
            if self.node.completedqs == self.node.gp_seq && (!empty_norm || self.node.qsmask != 0) {
                self.warn_once(WARN_SITE_DQSI_COMPLETED); // :537-538
            }
            let empty_exp = true; // sync_rcu_exp_done — env constant
            let np = self.preempt_next_node_entry(t); // :452-461
            self.blkd_list_del_init(t);
            t.blocked_node_set(None); // t->rcu_blocked_node = NULL :542
                                      // trace_rcu_unlock_preempted_task — elided.
            if Some(t.entry_addr()) == self.node.gp_tasks {
                self.node.gp_tasks = np; // WRITE_ONCE :545-546
            }
            if Some(t.entry_addr()) == self.node.exp_tasks {
                self.node.exp_tasks = np; // :547-548
            }
            // The CONFIG_RCU_BOOST block (drop_boost_mutex,
            // boost_tasks) — compile-OUT.
            let empty_exp_now = true; // same env constant
                                      // "If this was the last task on the current list, and
                                      // if we aren't waiting on any CPUs, report the
                                      // quiescent state." (the trace's !!gp_tasks operand
                                      // reads the post-advance value — elided.)
            if !empty_norm && !self.preempt_blocked_readers_cgp() {
                self.report_unblock_qs_rnp();
            }
            // else: raw_spin_unlock_irqrestore — env no-op.
            if !empty_exp && empty_exp_now {
                // rcu_report_exp_rnp(rnp, true) — env-dead (the
                // constants make the guard false).
            }
        }
        // else: local_irq_restore(flags) — env no-op.
    }

    /// `rcu_report_unblock_qs_rnp` (tree.c:2436-2469) — reached
    /// from the irqrestore blocked leg. `rnp`: the machine's node;
    /// `rnp->parent` ≡ NULL (single-node): the `rcu_report_qs_rsp`
    /// direct leg (the hierarchy walk's mask/gps legs are
    /// unreachable).
    fn report_unblock_qs_rnp(&mut self) {
        // WARN_ON_ONCE(!IS_ENABLED(CONFIG_PREEMPT_RCU)) — the pin's
        // config is y (false).
        if self.preempt_blocked_readers_cgp() {
            // WARN_ON_ONCE(rcu_preempt_blocked_readers_cgp(rnp))
            // fired — "Still need more quiescent states!" + unlock.
            self.warn_once(WARN_SITE_UNBLOCK_BLKD);
            return;
        }
        if self.node.qsmask != 0 {
            return; // unlock, "Still need more quiescent states!"
        }
        self.node.completedqs = self.node.gp_seq; // :2455
                                                  // rnp_p == NULL → rcu_report_qs_rsp(flags) (tree.c:2456-
                                                  // 2463): the FROZEN report_rnp runs for real from the
                                                  // unblock path — the spans-gp scenario's gp_flags |= FQS.
        self.report_qs_rsp();
    }

    /// `rcu_check_gp_start_stall` (tree_stall.h:1017-1068) — the
    /// body's first compound condition `!IS_ENABLED
    /// (CONFIG_PROVE_RCU) || ...` is TRUE for this config (the
    /// harness's `IS_ENABLED(cfg) ≡ 0`): the frozen body returns
    /// before the `static atomic_t warned`, the gpssdelay aging and
    /// the `WARN_ON(1)` + `show_rcu_gp_kthreads` tail — the
    /// `show_stalls` seam witnesses that (unreachable) tail only.
    fn check_gp_start_stall(&self) {
        // The `gpssdelay` operand
        // (rcu_jiffies_till_stall_check() = TILL_STALL) is never
        // evaluated: config early return.
    }

    /// `rcu_do_batch_check_time` (tree.c:2558-2567) — the env
    /// substitutions are `local_clock() ≡ 0`, `jiffies ≡ 0` and
    /// [`CONFIG_RCU_DOUBLE_CHECK_CB_TIME`] ≡ false: with
    /// `tlimit != 0` the final `local_clock() >= tlimit` never holds
    /// and with `tlimit == 0` the first conjunct fails — the frozen
    /// expression still mirrors in full.
    fn do_batch_check_time(count: i64, tlimit: i64, jlimit_check: bool, jlimit: u64) -> bool {
        tlimit != 0
            && ((count & 31) == 0
                || (CONFIG_RCU_DOUBLE_CHECK_CB_TIME
                    && jlimit_check
                    && Self::time_after(JIFFIES, jlimit)))
            && LOCAL_CLOCK >= tlimit
    }

    /// `rcu_do_batch` (tree.c:2573-2719) — G-4b, reached ONLY from
    /// [`Machine::rcu_core`] (the `R` op's frozen body). The batch
    /// quantum, the re-queue/recovery/qlen-reset tail and the four
    /// double-call_rcu diagnostics mirror with the recorded env:
    /// `in_serving_softirq() ≡ true` (a softirq DISPATCH),
    /// `need_resched() ≡ false`, `is_idle_task(current) ≡ false`,
    /// `local_clock() ≡ 0`, `jiffies ≡ 0`, `HZ = 1000`. The invoke
    /// leg is the pin's `WRITE_ONCE(rhp->func, 0L); f(rhp)` — the
    /// head's recorded function pointer runs (the oracle callbacks
    /// log the invocation at the `trace_rcu_invoke_callback`
    /// position, the dump's V record).
    pub fn rcu_do_batch(&mut self, rdp: &mut RcuData) {
        // :2589-2597 "If no callbacks are ready, just return." (the
        // zero-batch start/end traces elided).
        if !rdp.cblist.ready_cbs() {
            return;
        }
        // :2610 rcu_nocb_lock_irqsave: the env lock; :2611
        // WARN_ON_ONCE(cpu_is_offline): env false.
        // :2612 the DONE-segment pending count ("Leave the callback
        // counts" — extract does not touch len; the add_len(-count)
        // below does).
        let pending = rdp.cblist.get_seglen(RCU_DONE_TAIL);
        // :2613-2614 the divisor clamp (sizeof(long)*8 - 2 = 62).
        let div = if self.rcu_divisor < 0 {
            7
        } else if self.rcu_divisor > 62 {
            62
        } else {
            self.rcu_divisor
        };
        // :2615 the quantum.
        let bl = rdp.blimit.max(pending >> div);
        // :2616-2625 the time-limit gate: the kthread status never
        // equals RCU_KTHREAD_RUNNING (no rcuc kthread) and the
        // config leg is false, so only `bl > 100` arms it (the
        // kick-raised blimit — corpus gp-invoke-kick2; the window
        // itself is inert per LOCAL_CLOCK/JIFFIES above).
        let mut tlimit: i64 = 0;
        let mut jlimit_check = false;
        let mut jlimit: u64 = 0;
        if (IN_SERVING_SOFTIRQ || KTHREAD_RUNNING) && (CONFIG_RCU_DOUBLE_CHECK_CB_TIME || bl > 100)
        {
            let rrn = self.rcu_resched_ns.clamp(NSEC_PER_MSEC, NSEC_PER_SEC);
            tlimit = LOCAL_CLOCK + rrn;
            jlimit = JIFFIES.wrapping_add(((rrn + NPJ + 1) / NPJ) as u64);
            jlimit_check = true;
        }
        // :2628-2630 extract the ready callbacks; the offloaded
        // qlen leg (:2629-2630) is rcu_rdp_is_offloaded ≡ false.
        let mut rcl = RcuCblist::zeroed(); // RCU_CBLIST_INITIALIZER(rcl)
        rcl.init();
        // SAFETY: rcl is a freshly initialized extract target and
        // rdp's cblist is initialized (ready_cbs was TRUE — enabled)
        // — the extract_done_cbs contract above.
        unsafe { rdp.cblist.extract_done_cbs(&mut rcl) };
        // :2636-2651 "Invoke callbacks" (tick_dep env no-ops, the
        // debug/lockdep/trace calls elided).
        let mut count: i64 = 0;
        let mut rhp = rcl.dequeue();
        while !rhp.is_null() {
            count += 1;
            // :2648-2651 WRITE_ONCE(rhp->func, (rcu_callback_t)
            // 0L); f(rhp) — a NULL func never enqueues (call_rcu's
            // WARN_ON_ONCE(!func) return), so the take's Option is
            // always Some for invoked heads.
            // SAFETY: rhp is the live head of rcl's own extracted
            // chain (the dequeue invariant) — a valid RcuHead.
            let f = unsafe { (*rhp).func.take() };
            if let Some(f) = f {
                // SAFETY: enqueue pairs the callback with this head.
                // It is detached and never touched again after invocation.
                unsafe { f(rhp) };
            }
            // :2658-2682 the stop legs. The in_serving_softirq
            // branch is LIVE (the R op): the quantum stop is
            // `count >= bl && (need_resched || !is_idle)`.
            if IN_SERVING_SOFTIRQ {
                if count >= bl && (NEED_RESCHED || !IS_IDLE_TASK) {
                    break;
                }
                if Self::do_batch_check_time(count, tlimit, jlimit_check, jlimit) {
                    break;
                }
            } else {
                // :2667-2682 the rcuc/rcuoc-context branch:
                // local_bh/cond_resched are env no-ops and its
                // break is gated by rcu_cpu_kthread_status ==
                // RCU_KTHREAD_RUNNING — never true (no rcuc kthread
                // exists; the rcu_cpu_has_work write is dead). The
                // kthread seam witnesses a sighting.
                self.seams.kthread += 1;
            }
            rhp = rcl.dequeue();
        }
        // :2685-2692 counts and re-queue of the unconsumed tail.
        rdp.n_cbs_invoked += count as u64; // :2686
                                           // trace_rcu_batch_end elided.
                                           // SAFETY: both lists initialized; rcl holds the un-consumed
                                           // remainder of the same extract (the insert_done_cbs
                                           // contract).
        unsafe { rdp.cblist.insert_done_cbs(&mut rcl) };
        rdp.cblist.add_len(-count);
        // :2695-2704 `count` REASSIGNED to n_cbs: the recovery and
        // qlen-reset gates test the REMAINING backlog, not the
        // invoked count.
        let count = rdp.cblist.n_cbs();
        if rdp.blimit >= DEFAULT_MAX_RCU_BLIMIT && count <= self.qlowmark {
            rdp.blimit = DEFAULT_RCU_BLIMIT; // the boot blimit (tree.c:420).
        }
        if count == 0 && rdp.qlen_last_fqs_check != 0 {
            rdp.qlen_last_fqs_check = 0;
            rdp.n_force_qs_snap = self.state.n_force_qs;
        } else if count < rdp.qlen_last_fqs_check - self.qhimark {
            rdp.qlen_last_fqs_check = count;
        }
        // :2710-2715 the double-call_rcu diagnostics (the
        // !IS_ENABLED(CONFIG_RCU_NOCB_CPU) conjunct is config
        // TRUE).
        let empty = rdp.cblist.is_empty();
        let nseg = rdp.cblist.n_segment_cbs();
        if count == 0 && !empty {
            self.warn_once(WARN_SITE_BATCH_ZERO_NOTEMPTY);
        }
        if count != 0 && empty {
            self.warn_once(WARN_SITE_BATCH_NONZERO_EMPTY);
        }
        if count == 0 && nseg != 0 {
            self.warn_once(WARN_SITE_BATCH_ZERO_SEGLEN);
        }
        if !empty && nseg == 0 {
            self.warn_once(WARN_SITE_BATCH_NOTEMPTY_ZEROSEG);
        }
        // :2717-2719 rcu_nocb_unlock + tick_dep_clear: env no-ops.
    }

    /// `rcu_core` (tree.c:2868-2932) — G-4b. The interpreter's `R`
    /// op runs ONE RCU_SOFTIRQ dispatch (clearing the raise bit)
    /// then this frozen body for the acting cpu's rdp (the C's
    /// `raw_cpu_ptr(&rcu_data)` under the harness's cpu-0
    /// activation).
    pub fn rcu_core(&mut self, rdp: &mut RcuData, current: &mut impl RcuBlockedTask) {
        // :2874-2875 cpu_is_offline ≡ false (no early return); the
        // WARN_ON_ONCE(!beenonline) callsite is modeled — boot
        // beenonline=true makes it inert corpus-wide, but the
        // frozen fragment carries it.
        if !rdp.beenonline {
            self.warn_once(WARN_SITE_CORE_NOT_ONLINE);
        }
        // :2879-2885 the deferred-QS pair (frag_core.h:13-18): with
        // the PINNED CONFIG_PREEMPT_COUNT=y and the env
        // `preempt_count() & PREEMPT_MASK` ≡ 0, BRANCH 1 is live —
        // the frozen rcu_preempt_deferred_qs over `current` (LIVE
        // since M-B.32; inert for the gp/xarray grammars, whose
        // acting pool slot never holds nesting or a special word —
        // the corpora byte identity is the gate). The config-0
        // else-if's set_need_resched_current is the `dqs` witness
        // (structural-unreachability witness kept: the C harness
        // counts it the same way).
        const PREEMPT_MASK_HIT: bool = false; // preempt_count() env
        if CONFIG_PREEMPT_COUNT && !PREEMPT_MASK_HIT {
            self.preempt_deferred_qs(current, rdp);
        } else if Self::preempt_need_deferred_qs(current) {
            self.seams.dqs += 1; // set_need_resched_current
        }
        // :2887 "Update RCU state based on any recent quiescent
        // states."
        self.check_quiescent_state(rdp);
        // :2890-2905 "Advance callbacks if an expedited GP has
        // completed." — rcu_rdp_is_offloaded ≡ false; the env
        // trylock always succeeds; rcu_gp_kthread_wake keeps
        // gp_wake_seq 0 (no kthread).
        if rdp.cblist.is_enabled() {
            if let Some(gs) = rdp.cblist.nextgp() {
                if self.poll_state().poll_full(&gs) {
                    let needwake = self.advance_cbs(rdp);
                    if needwake {
                        self.kthread_wake();
                    }
                }
            }
        }
        // :2907-2913 "No grace period and unregistered callbacks?"
        if !self.gp_in_progress()
            && rdp.cblist.is_enabled()
            && !rdp.cblist.restempty(RCU_NEXT_READY_TAIL)
        {
            self.accelerate_cbs_unlocked(rdp);
        }
        // :2915 the GP-start stall witness (config early return).
        self.check_gp_start_stall();
        // :2917-2924 "If there are callbacks ready, invoke them."
        if rdp.cblist.ready_cbs() && SCHEDULER_FULLY_ACTIVE {
            self.rcu_do_batch(rdp);
            // "Re-invoke RCU core processing if there are callbacks
            // remaining." — the RAISE-BIT leg (the P `sw` column).
            if rdp.cblist.ready_cbs() {
                self.invoke_rcu_core();
            }
        }
        // :2926-2932 do_nocb_deferred_wakeup ≡ the !NOCB no-op; the
        // CONFIG_RCU_STRICT_GRACE_PERIOD queue_work leg is config-0
        // (strict_work is never touched).
    }

    // ---- G-4c: the tick and its raise sources ----

    /// `rcu_stall_kick_kthreads` (tree_stall.h:227-242) — G-4c.
    /// The gate `!rcu_kick_kthreads` is env-true (the flag is only
    /// ever armed by the stall-time irq_work, which needs the stall
    /// path — unreachable with jiffies ≡ 0): the frozen body
    /// returns at the gate. The kick leg additionally needs
    /// `rcu_state.gp_kthread` — NULL here (no kthreads exist).
    fn stall_kick_kthreads(&mut self) {
        const RCU_KICK_KTHREADS: bool = false; // tree_stall.h env
        if !RCU_KICK_KTHREADS {
            return;
        }
        // The kick needs time_after(jiffies, jiffies_kick_kthreads)
        // (0 vs gp_start + 21 s: false) and a gp_kthread (env
        // false). The show_stalls seam witnesses any sighting of
        // the WARN/ftrace/wake block.
        let gp_kthread = false; // rcu_state.gp_kthread env (NULL)
        if Self::time_after(JIFFIES, self.state.jiffies_kick_kthreads)
            && gp_kthread
            && (self.gp_in_progress() || self.state.gp_flags != 0)
        {
            self.seams.show_stalls += 1; // WARN_ONCE + ftrace + wake
            self.state.jiffies_kick_kthreads = self.state.jiffies_kick_kthreads.wrapping_add(HZ);
            // `j + HZ` from the frozen fragment.
        }
    }

    /// `check_cpu_stall` (tree_stall.h:776-871) — G-4c. With
    /// jiffies ≡ 0 and record_gp_stall_check_time's `jiffies_stall
    /// = gp_start + 21·HZ`, the compound guard's
    /// `ULONG_CMP_LT(j, js)` leg is always true: the witness is
    /// INERT corpus-wide, and the printers (the `stall_print`
    /// fail-loud legs) never run. The sysctl env
    /// (rcu_stall_is_suppressed, rcu_cpu_stall_ftrace_dump,
    /// csd_lock_suppress_rcu_stall) is all false (config 0).
    fn check_cpu_stall(&mut self, rdp: &RcuData) {
        // :787-790: (suppressed && !kick) || !gp_in_progress.
        if !self.gp_in_progress() {
            return;
        }
        // :791 the kthread kick (gate-returned above).
        self.stall_kick_kthreads();
        // :797-803: no stale-jiffies refresh request was posted.
        if self.state.nr_fqs_jiffies_stall > 0 {
            return;
        }
        // :825-832 the seq/stall snapshots (single-threaded: the
        // repeated state reads are the same value; the smp_rmb
        // pairs are model no-ops).
        let j = JIFFIES;
        let gs1 = self.state.gp_seq;
        let js = self.state.jiffies_stall;
        let gps = self.state.gp_start;
        let gs2 = self.state.gp_seq;
        if gs1 != gs2
            || (j.wrapping_sub(js) as i64) < 0
            || (gps.wrapping_sub(js) as i64) >= 0
            || rcu_seq_state(gs2) == 0
        {
            return; // "No stall or GP completed since entering."
        }
        // :834 `jn = jiffies + ULONG_MAX / 2` — the arm value of the
        // js->jn cmpxchg (the pin marks the stall as claimed there).
        let jn = j.wrapping_add(u64::MAX / 2);
        // :835 self_detected = `rnp->qsmask & rdp->grpmask` (the
        // single root node IS rdp->mynode in this geometry).
        let self_detected = (self.node.qsmask & rdp.grpmask) != 0;
        // :836-840 the compound guard, kept in the pin's evaluation
        // order with SHORT-CIRCUIT: the cmpxchg must not run unless
        // the first two conjuncts pass; single-threaded, js is still
        // the value read above, so it succeeds and stores jn.
        if !self.gp_in_progress() {
            return;
        }
        if !(self_detected || (j.wrapping_sub(js.wrapping_add(RCU_STALL_RAT_DELAY)) as i64) >= 0) {
            return;
        }
        if self.state.jiffies_stall != js {
            return; // cmpxchg failure: no store.
        }
        self.state.jiffies_stall = jn;
        // :847-849 kvm_check_and_clear_guest_paused() ≡ false (no
        // early return); :851-853 `++rcu_stall_count` sits under
        // `#ifdef CONFIG_SYSFS`, undefined in the harness (the
        // statement does not compile and the counter reaches no
        // dump); :855 the stall notifier is the harness no-op;
        // :856-858 the csd-suppression conjuncts
        // (csd_lock_suppress_rcu_stall, csd_lock_is_stuck) are
        // env-false. :859-864 `self_detected ? print_cpu_stall
        // : print_other_cpu_stall` — both printers are the FAIL-LOUD
        // `stall_print` seam: UNREACHABLE (the guard above returns on
        // j < js ≡ 0 < 21) and any sighting diverges from the frozen
        // witness.
        self.seams.stall_print += 1;
        // :865-866 the rcu_cpu_stall_ftrace_dump leg is env-false.
        // :867-870 the re-arm: the cmpxchg stored jn just above, so
        // the `READ_ONCE(rcu_state.jiffies_stall) == jn` holds.
        if self.state.jiffies_stall == jn {
            self.state.jiffies_stall = j.wrapping_add(3 * TILL_STALL + 3);
        }
    }

    /// `rcu_pending` (tree.c:3734-3792) — G-4c: the tick's RAISE
    /// decision, frozen leg-for-leg. True ⇒ the caller runs
    /// invoke_rcu_core (the sw bit).
    fn pending(&mut self, rdp: &RcuData, user: bool) -> bool {
        // :3743 the stall witness (inert, documented above).
        self.check_cpu_stall(rdp);
        // :3746-3748 the NOCB deferred-wakeup query:
        // rcu_rdp_is_offloaded ≡ false — plain false (a QUERY:
        // never the g_nocb witness).
        // :3751-3757 the nohz_full patience gate:
        // rcu_nohz_full_cpu ≡ false (CONFIG_NO_HZ_FULL unset).
        // `user` feeds ONLY that gate's condition here.
        let _ = user;
        let gp_in_progress = self.gp_in_progress();
        // :3760-3762 "Is the RCU core waiting for a quiescent
        // state from this CPU?"
        if rdp.core_needs_qs && !rdp.cpu_no_qs_norm && gp_in_progress {
            return true;
        }
        // :3766-3768 "Does this CPU have callbacks ready to
        // invoke?"
        if rdp.cblist.ready_cbs() {
            return true;
        }
        // :3776-3778 the GP-completed hint for pending callbacks:
        // the UNORDERED poll — identical reads in this
        // single-threaded model (the ordering is the C's
        // fast-path trade, the re-check lives in rcu_core).
        if let Some(gs) = rdp.cblist.nextgp() {
            if self.poll_state().poll_full_unordered(&gs) {
                return true;
            }
        }
        // :3784-3787 "Has RCU gone idle with this CPU needing
        // another grace period?" — fires on callbacks queued
        // BEYOND the NEXT_READY tail (restempty is `!*tails[seg]`,
        // a tail deref — not a seglen test). UNREACHABLE in the
        // corpus: __call_rcu_common's own accelerate drains every
        // enqueued cb out of NEXT before any later op (the d2
        // probe's O records show no unaccelerated NEXT residue),
        // and no other NEXT writer runs without the core (which
        // consumes the raise anyway). The frozen fragment's leg is
        // carried and pinned by a construction-level unit test
        // (gp_tests pending_leg_d_watches_callbacks_beyond_next_
        // ready).
        if !gp_in_progress && rdp.cblist.is_enabled() && !rdp.cblist.restempty(RCU_NEXT_READY_TAIL)
        {
            return true;
        }
        // :3784-3787 "Have RCU grace period completed or started?"
        // — rcu_seq_current (rcu.h:145-148 in this pin) returns the
        // RAW counter (no state-bit mask — the mask lives in the
        // rcu_seq_state USERS); gpwrap outside the lock.
        if self.node.gp_seq != rdp.gp_seq || rdp.gpwrap {
            return true;
        }
        // :3794 "nothing to do".
        false
    }

    /// `rcu_flavor_sched_clock_irq` (tree_plugin.h:836-861 — the
    /// CONFIG_PREEMPT_RCU=y variant the pinned config selects, the
    /// G-4c graft) — the FULL pinned form: the pre-M-B.32 mirror
    /// collapsed the gates with the env-false
    /// `rcu_preempt_need_deferred_qs` and depth ≡ 0; LIVE
    /// acting-task state since M-B.32 makes the shape observable
    /// (the corpora's depth/s states keep the immediate-QS branch
    /// on every tick — byte identity is the gate). Env:
    /// `preempt_count() & (PREEMPT_MASK | SOFTIRQ_MASK)` ≡ 0;
    /// `time_after(jiffies, rcu_state.gp_start + HZ)` ≡ false
    /// (jiffies ≡ 0), so the tail `need_qs = true` assist leg is
    /// unreachable (design rcu-reader-block.md §2 model note: the
    /// corpus's need_qs values come from the `p` op's union
    /// scripting — no pinned SETTER runs). The
    /// `set_need_resched_current` in the no-QS branch is the `dqs`
    /// witness.
    fn flavor_sched_clock_irq(&mut self, rdp: &mut RcuData, current: &mut impl RcuBlockedTask) {
        // lockdep_assert_irqs_disabled — env.
        const PREEMPT_SOFTIRQ_HIT: bool = false; // preempt_count() ≡ 0
        if current.nesting_get() > 0 || PREEMPT_SOFTIRQ_HIT {
            // "No QS, force context switch if deferred."
            if Self::preempt_need_deferred_qs(current) {
                self.seams.dqs += 1; // set_need_resched_current
            }
        } else if Self::preempt_need_deferred_qs(current) {
            self.preempt_deferred_qs(current, rdp); // Report deferred QS.
        } else if current.nesting_get() == 0 {
            // !WARN_ON_ONCE(rcu_preempt_depth()) — a negative
            // nesting (the task corpus's P1 unbalanced-decrement
            // state, tree_plugin.h:851) fires the warn and skips
            // the QS report.
            self.rcu_qs(rdp); // Report immediate QS.
        } else {
            self.warn_once(WARN_SITE_FLAVOR_DEPTH);
        }
        // The tail need_qs assist: needs depth > 0 (only reachable
        // via the no-QS branch above, whose need-check or warn path
        // already ran) AND the false time_after — env-unreachable;
        // the operand reads (`core_needs_qs`, `cpu_no_qs.b.norm`,
        // `b.need_qs`) move no state here.
    }

    /// `rcu_sched_clock_irq` (tree.c:2729-2756) — G-4c. The
    /// interpreter's `S` op runs ONE scheduler tick for the acting
    /// cpu's rdp. The PROVE_RCU last_sched_clock leg is config-0
    /// (harness IS_ENABLED ≡ 0); the rcu_urgent_qs leg needs the
    /// FQS urgency writer (rcu_implicit_dynticks_qs's jiffies-aged
    /// legs — unreachable with jiffies ≡ 0, and
    /// disable_urgency_upon_qs clears the flag), so it is an env-
    /// false leg whose set_need_resched_current is the dqs seam.
    pub fn rcu_sched_clock_irq(
        &mut self,
        rdp: &mut RcuData,
        user: bool,
        current: &mut impl RcuBlockedTask,
    ) {
        // :2742 "raw_cpu_inc(rcu_data.ticks_this_gp)" — the stall
        // tick bookkeeping (the P `tick` column; zeroed per rdp
        // ONLY in the note's NEW-GP leg, zero_cpu_stall_ticks).
        rdp.ticks_this_gp += 1;
        // :2744-2750 the urgent-QS leg (env: rcu_urgent_qs false).
        if rdp.rcu_urgent_qs {
            self.seams.dqs += 1; // set_need_resched_current
            rdp.rcu_urgent_qs = false;
        }
        // :2751 the flavor hook (env: reports QS for the cpu).
        self.flavor_sched_clock_irq(rdp, current);
        // :2752-2753 the RAISE decision (frozen rcu_pending).
        if self.pending(rdp, user) {
            self.invoke_rcu_core();
        }
        // :2754-2757 rcu_note_voluntary_context_switch(current) for
        // user/idle ticks: the CONFIG_TASKS_RCU rcu_tasks_classic_qs
        // macro (rcupdate.h:183-190 with preempt=false — the
        // holdout CLEAR leg WITHOUT the preempt gate, unlike
        // rcu_tasks_qs in note_context_switch) over the same
        // never-set env field: the read runs, the clear leg is
        // unreachable (the flavor is a tracked obligation).
        if current.holdout_get() {
            current.holdout_set(false);
        }
    }
}

impl Default for Machine {
    fn default() -> Self {
        Self::new()
    }
}

/// The model's CPU count (the oracle harness geometry — the C
/// harness's `g_rcu_cpus[NUM_CPUS]` with NUM_CPUS 4, design
/// rcu-grace-slice.md §1). Moved here from the xarray crate with
/// M-B.32 (docs/design/rcu-reader-block.md §3 "Rust mirror"): the
/// blocked-reader production chain (task::rcu_read_unlock →
/// reader's frozen pair → rcu_read_unlock_special → the deferred-QS
/// family) reaches `this_cpu_ptr(&rcu_data)` and the root rnp
/// exactly as C's singletons — so the mirror's globals must live in
/// the crate that owns the frozen legs (xarray keeps a re-export
/// for the corpus-xa grammar and its own consumers).
pub const RCU_MODEL_CPUS: usize = 4;

use crate::slot::{Guard, Slot};
use core::ops::{Deref, DerefMut};

// SAFETY: the CPU bank lives at its final static address. The raw tails
// point inside this bank or to heads whose owners satisfy call_rcu's
// lifetime contract. All CPUs share a single exclusive borrow, including
// the this-CPU projection. No link is followed during guard transfer.
static G_RCU_DATA: Slot<[RcuData; RCU_MODEL_CPUS]> =
    unsafe { Slot::linked([const { RcuData::zeroed() }; RCU_MODEL_CPUS]) };
static G_GP_STATE: Slot<Machine> = Slot::new(Machine::new());

pub struct ThisCpu(Guard<[RcuData; RCU_MODEL_CPUS]>);
impl Deref for ThisCpu {
    type Target = RcuData;
    fn deref(&self) -> &RcuData {
        &self.0[0]
    }
}
impl DerefMut for ThisCpu {
    fn deref_mut(&mut self) -> &mut RcuData {
        &mut self.0[0]
    }
}
pub fn rcu_data_this_cpu() -> ThisCpu {
    ThisCpu(rcu_data_cpus())
}
pub fn rcu_data_cpus() -> Guard<[RcuData; RCU_MODEL_CPUS]> {
    G_RCU_DATA.borrow()
}
pub fn gp_state() -> Guard<Machine> {
    G_GP_STATE.borrow()
}

impl Machine {
    /// Initialize the BSP before reaching the first GP kthread step.
    /// Keep callbacks already enqueued by a cache's early initialization.
    pub fn boot_bsp(&mut self, rdp: &mut RcuData) {
        if self.state.ncpus == 0 {
            self.boot_gp(1);
            self.node.blkd_tasks.init();
            rdp.mynode_is_root = true;
            rdp.beenonline = true;
            rdp.grpmask = 1;
            rdp.cpu_no_qs_norm = true;
            rdp.iw_gp_seq = rdp.gp_seq.wrapping_sub(1);
            rdp.blimit = crate::DEFAULT_RCU_BLIMIT;
            if !rdp.cblist.is_enabled() {
                rdp.cblist.init();
            }
        }
    }

    /// Poll for a complete normal GP. A request made during a GP needs
    /// the next boundary too. Remote CPUs must report their own QS.
    pub fn poll_normal(&mut self, rdp: &mut RcuData, target: u64) -> bool {
        while ULONG_CMP_LT(self.state.gp_seq, target) {
            if self.start_this_gp(rdp, target) {
                self.kthread_wake();
            }
            if !self.gp_in_progress() && !self.gp_init(rdp) {
                return false;
            }
            let mut flags = self.state.gp_flags;
            if !self.gp_fqs_check_wake(&mut flags)
                || self.node.qsmask != 0
                || self.preempt_blocked_readers_cgp()
            {
                return false;
            }
            self.gp_cleanup(rdp);
        }
        fence(Ordering::SeqCst);
        true
    }
}
