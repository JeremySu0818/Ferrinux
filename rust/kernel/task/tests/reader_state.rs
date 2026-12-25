// SPDX-License-Identifier: GPL-2.0-only
//! M-B.31 (the `task` row) unit tests — the reader-pair shapes the
//! corpus predicts (docs/design/task-rcu-state.md §4 P1-P4) pinned
//! against the PRODUCTION legs (rcu::reader + task storage), plus
//! the one test that drives the global pool/current model. The
//! differential corpus (tools/oracle/rcu corpus-task) is the
//! byte-exact gate; these units fail LOUDLY on the wrong-generation
//! mirrors (clamp-at-0, the `!= 1` branch, the five-bitfield union).

use rcu::reader;
use task::{RcuSpecialBits, Task};

static GP: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// P1 + P2: the exit decrement is UNCONDITIONAL (no clamp — an
/// unbalanced unlock goes NEGATIVE), the state is PER-TASK, and the
/// increment/decrement are plain READ-modify-WRITE legs (locking
/// task a never moves task b).
#[test]
fn nesting_transitions_are_per_task_and_unclamped() {
    let mut a = Task::new();
    let mut b = Task::new();
    reader::rcu_read_lock(&mut a);
    reader::rcu_read_lock(&mut a);
    assert_eq!(reader::rcu_preempt_depth(&a), 2);
    assert_eq!(reader::rcu_preempt_depth(&b), 0);
    reader::rcu_read_unlock(&mut a);
    reader::rcu_read_unlock(&mut a);
    assert_eq!(reader::rcu_preempt_depth(&a), 0);
    reader::rcu_read_unlock(&mut a); // unbalanced (the special word
                                     // is 0 — no seam)
    assert_eq!(reader::rcu_preempt_depth(&a), -1); // NOT clamped at 0
    reader::rcu_preempt_depth_set(&mut a, -5);
    reader::rcu_read_lock(&mut a);
    assert_eq!(reader::rcu_preempt_depth(&a), -4); // +1 over negative
    reader::rcu_read_lock(&mut b);
    assert_eq!(reader::rcu_preempt_depth(&a), -4); // per-task
    assert_eq!(reader::rcu_preempt_depth(&b), 1);
}

/// P3: THIS pin's `union rcu_special` is four u8s over the u32
/// (sched.h:790-798) — the word 0x04030201 splits little-endian
/// (the same host byte order both oracle sides print; this repo's
/// x86-64 host assumption). A bitfield-generation mirror maps
/// these values onto entirely different fields.
#[test]
fn union_views_are_little_endian_bytes() {
    let mut t = Task::new();
    t.special_set(0x0403_0201);
    let bits: RcuSpecialBits = t.special_bits();
    assert_eq!(bits.blocked, 1);
    assert_eq!(bits.need_qs, 2);
    assert_eq!(bits.exp_hint, 3);
    assert_eq!(bits.need_mb, 4);
    assert_eq!(t.special_s(), 0x0403_0201);
    t.special_set(0x100);
    let bits = t.special_bits();
    assert_eq!(bits.blocked, 0);
    assert_eq!(bits.need_qs, 1);
    t.special_set(0);
    assert_eq!(t.special_bits().blocked, 0);
    assert_eq!(t.special_s(), 0);
}

/// P4's live successor (M-B.32 retired the seam): the OUTERMOST
/// unlock with a non-zero special word runs the REAL family —
/// `rcu_preempt_deferred_qs_irqrestore` (tree_plugin.h:477) under
/// the env constants (irqs enabled → the if-branch is inert). The
/// pin's `if (!special.s && !rdp->cpu_no_qs.b.exp) return` EARLY-
/// OUT (word stays, no QS reported — witness: cpu_no_qs_norm kept)
/// versus the LIVE legs: the :511 word clear + the need_qs byte's
/// `rcu_qs()` (witness: cpu_no_qs_norm dropped). A model that
/// silently dropped either leg fails one half.
#[test]
fn outermost_unlock_runs_the_live_irqrestore_legs() {
    let _guard = GP.lock().unwrap_or_else(|e| e.into_inner());
    let mut t = Task::new();
    // (a) word ZERO: reached but early-out (the guard is the pin's
    // `if (.s)` — NOT every outermost unlock).
    reader::rcu_read_lock(&mut t);
    rcu::gp::rcu_data_this_cpu().cpu_no_qs_norm = true; // preset
    reader::rcu_read_unlock(&mut t);
    assert!(
        rcu::gp::rcu_data_this_cpu().cpu_no_qs_norm,
        "the zero word must EARLY-OUT before any QS leg"
    );
    // (b) the need_qs byte set (this pin's byte 1), blocked CLEAR:
    // the :511 word clear + the rcu_qs() leg fire on the cpu-0
    // rdp (the composition's this_cpu singleton).
    reader::rcu_read_lock(&mut t);
    t.special_set(0x0000_0200);
    reader::rcu_read_unlock(&mut t);
    assert_eq!(t.special_s(), 0, "the :511 clear");
    assert!(
        !rcu::gp::rcu_data_this_cpu().cpu_no_qs_norm,
        "the need_qs leg's rcu_qs() must run"
    );
}

/// The corpus coherence rule (oracle_main.c's `p` case): a blocked
/// bit implies the block path set rcu_blocked_node. The pinned
/// `rnp = t->rcu_blocked_node; raw_spin_lock_rcu_node(rnp)`
/// dereferences the NULL otherwise (a kernel oops); the mirror
/// fails loud on the geometry violation instead.
#[test]
#[should_panic(expected = "blocked bit with NULL rcu_blocked_node")]
fn blocked_bit_without_blocked_node_fails_loud() {
    let _guard = GP.lock().unwrap_or_else(|e| e.into_inner());
    let mut t = Task::new();
    reader::rcu_read_lock(&mut t);
    t.special_set(1);
    reader::rcu_read_unlock(&mut t);
}

/// The same unlock with the word ZERO stays silent (the guard is
/// the pin's `if (.s)` — NOT every outermost unlock).
#[test]
fn outermost_unlock_with_clean_word_is_silent() {
    let mut t = Task::new();
    reader::rcu_read_lock(&mut t);
    reader::rcu_read_unlock(&mut t);
    assert_eq!(reader::rcu_preempt_depth(&t), 0);
}

/// The global pool + current model (the C harness's
/// g_task_pool/g_cur_task): boot state (INIT_LIST_HEAD'd entries,
/// pid = id), the current switch carrying IDENTITY only, and the
/// production task::rcu_read_lock/unlock entries over the acting
/// task. The ONLY test touching the statics (cargo runs test
/// functions on threads; all global use lives here).
#[test]
fn global_pool_boot_and_current_reader() {
    let _guard = GP.lock().unwrap_or_else(|e| e.into_inner());
    task::boot_task_pool(2);
    assert_eq!(task::nr_tasks(), 2);
    assert_eq!(task::cur_id(), 0);
    assert_eq!(task::current().pid, 0);
    assert_eq!(task::task_mut(1).pid, 1);
    {
        let t0 = task::task_mut(0);
        assert_eq!(
            t0.rcu_node_entry.next, t0.rcu_node_entry.prev,
            "INIT_LIST_HEAD self-link"
        );
        assert_ne!(t0.rcu_node_entry.next, 0);
        assert!(t0.rcu_blocked_node.is_none()); // boot: not blocked
    }
    task::rcu_read_lock(); // the production entry over current
    assert_eq!(task::current().rcu_read_lock_nesting, 1);
    task::set_current(1);
    task::rcu_read_lock();
    task::rcu_read_unlock();
    assert_eq!(task::current().rcu_read_lock_nesting, 0);
    assert_eq!(task::task_mut(0).rcu_read_lock_nesting, 1); // P2: the
                                                            // switch
                                                            // moved
                                                            // NO
                                                            // state
    task::set_current(0);
    task::rcu_read_unlock();
    assert_eq!(task::current().rcu_read_lock_nesting, 0);
    assert_eq!(task::task_mut(1).rcu_read_lock_nesting, 0);
}
