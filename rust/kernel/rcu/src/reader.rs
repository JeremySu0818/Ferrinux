// SPDX-License-Identifier: GPL-2.0-only
//! M-B.31 (the `task` row) — the frozen PREEMPT_RCU read-side pair:
//! the kernel/rcu/tree_plugin.h legs over the per-task state of
//! include/linux/sched.h:951-952 (`rcu_preempt_read_enter` :389-392,
//! `rcu_preempt_read_exit` :394-400, `rcu_preempt_depth_set`
//! :402-405, `__rcu_read_lock` :412-421, `__rcu_read_unlock`
//! :431-449) plus the rcupdate.h:100 `rcu_preempt_depth()` accessor.
//! Design `docs/design/task-rcu-state.md`.
//!
//! The pin routes every leg through `current`; the mirror is
//! generic over the [`RcuTaskState`] contract (the M-B.26
//! contract-parameterization precedent) that the task crate's
//! `Task` implements — the frozen logic stays in the crate that
//! mirrors tree_plugin.h while the storage lives in kernel/task
//! (the one-way `task -> rcu` edge).
//!
//! Config pins (docs/design/task-rcu-state.md §1): CONFIG_
//! PREEMPT_RCU=y; CONFIG_PROVE_LOCKING unset → the :416 and :442
//! `WARN_ON_ONCE` nesting-limit checks are compile-time OUT;
//! CONFIG_RCU_STRICT_GRACE_PERIOD absent → the :418-420
//! `gp_kthread`-guarded need_qs write is compile-time OUT (the
//! ONLY in-line setter of a special bit — so no live path here
//! ever sets one). `RCU_NEST_PMAX` is carried as the constant it
//! documents, NEVER as a live gate.
//!
//! `barrier()` maps to the recorded conservative mirror
//! (`fence(SeqCst)`, the gp.rs precedent): the pin's ordering
//! notes ("critical section after entry code", "critical-section
//! exit before .s check") are the legs' only memory effects
//! besides the nesting field.

use core::sync::atomic::{fence, Ordering};

/// `RCU_NEST_PMAX` (tree_plugin.h:387) = `(INT_MAX / 2)` —
/// referenced ONLY by the compile-out PROVE_LOCKING warns in the
/// pin. Carried for the constant contract; NEVER a live gate (the
/// pinned live code has no nesting-limit check — adding one would
/// diverge the corpus, docs/design/task-rcu-state.md §4 P1).
pub const RCU_NEST_PMAX: i32 = i32::MAX / 2;

/// The per-task state the frozen legs touch: the sched.h:951-952
/// fields (`int rcu_read_lock_nesting`, `union rcu_special
/// rcu_read_unlock_special`) under the pin's plain READ_ONCE/
/// WRITE_ONCE accessors (no RMW atomics — the increment and the
/// decrement happen in the legs below, matching the C statement
/// for statement). `task::Task` implements it.
pub trait RcuTaskState {
    /// `READ_ONCE(t->rcu_read_lock_nesting)`.
    fn nesting_get(&self) -> i32;
    /// `WRITE_ONCE(t->rcu_read_lock_nesting, v)`.
    fn nesting_set(&mut self, v: i32);
    /// `READ_ONCE(t->rcu_read_unlock_special.s)` — the union's
    /// word view.
    fn special_s(&self) -> u32;
}

/// `rcu_preempt_read_enter` (tree_plugin.h:389-392): the raw
/// READ-modify-WRITE increment (no preempt_count leg in this pin —
/// PREEMPT_RCU tracks nesting in the task field alone).
fn rcu_preempt_read_enter(t: &mut impl RcuTaskState) {
    t.nesting_set(t.nesting_get().wrapping_add(1));
}

/// `rcu_preempt_read_exit` (tree_plugin.h:394-400): the
/// UNCONDITIONAL decrement — no clamp at 0 and no `!= 1` branch
/// (the older upstream INT_MIN-generation shape is NOT in this
/// pin; docs/design/task-rcu-state.md §1 shape trap).
fn rcu_preempt_read_exit(t: &mut impl RcuTaskState) -> i32 {
    let ret = t.nesting_get().wrapping_sub(1);
    t.nesting_set(ret);
    ret
}

/// `rcu_preempt_depth_set` (tree_plugin.h:402-405): the raw write
/// (used only by the pin's deferred-QS machinery — and scripted
/// directly by the corpus's `d` op).
pub fn rcu_preempt_depth_set(t: &mut impl RcuTaskState, val: i32) {
    t.nesting_set(val);
}

/// `rcu_preempt_depth()` (rcupdate.h:100):
/// `READ_ONCE(current->rcu_read_lock_nesting)`.
pub fn rcu_preempt_depth(t: &impl RcuTaskState) -> i32 {
    t.nesting_get()
}

/// `__rcu_read_lock` (tree_plugin.h:412-421). Live content: ONE
/// read_enter + the `barrier()` (the PROVE_LOCKING warn and the
/// STRICT_GRACE_PERIOD need_qs leg are compile-out per the pins).
pub fn rcu_read_lock(t: &mut impl RcuTaskState) {
    rcu_preempt_read_enter(t);
    fence(Ordering::SeqCst); // barrier(): critical section after entry code
}

/// `__rcu_read_unlock` (tree_plugin.h:431-449): exit; if the
/// result is ZERO (the outermost unlock) and the special word is
/// non-zero, invoke `rcu_read_unlock_special`. NO `!= 1` branch,
/// NO INT_MIN window (this pin's shape); the PROVE_LOCKING warn
/// after the block is compile-out. Since M-B.32 the callee is the
/// LIVE blocked-family entry — the contract widens from
/// [`RcuTaskState`] to [`crate::gp::RcuBlockedTask`] (the special
/// word's bit views it reads and clears).
pub fn rcu_read_unlock(t: &mut impl crate::gp::RcuBlockedTask) {
    fence(Ordering::SeqCst); // barrier(): critical section before exit code
    if rcu_preempt_read_exit(t) == 0 {
        fence(Ordering::SeqCst); // critical-section exit before .s check
        if t.special_s() != 0 {
            // unlikely() in the pin: a diagnostic branch shape, no
            // codegen effect mirrored.
            rcu_read_unlock_special(t);
        }
    }
    // if (IS_ENABLED(CONFIG_PROVE_LOCKING)) — compile-time OUT: the
    // rrln WARN_ON_ONCE(rcu_preempt_depth_set.. nesting range).
}

/// `rcu_read_unlock_special` (tree_plugin.h:751) — the
/// rnp->blkd_tasks / deferred-QS half: LIVE since M-B.32
/// (docs/design/rcu-reader-block.md) — the M-B.31 fail-loud seam
/// (the C harness's `g_special_calls`/exit-3 mirror) retired with
/// the frozen block machinery's arrival. The pinned body reaches
/// `this_cpu_ptr(&rcu_data)` and the root rnp as SINGLETONS,
/// parameter-free — mirrored at the composition (the crate
/// globals, gp.rs) exactly like the C's implicit reach; gp.rs
/// carries the frozen legs (the env-inert if-branch documented
/// there).
fn rcu_read_unlock_special(t: &mut impl crate::gp::RcuBlockedTask) {
    crate::gp::gp_state().read_unlock_special(t, &mut crate::gp::rcu_data_this_cpu())
}
