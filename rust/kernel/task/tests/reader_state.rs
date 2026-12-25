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

/// P4 (the seam): the OUTERMOST unlock (exit == 0) with the special
/// word non-zero reaches rcu_read_unlock_special — the G-3
/// fail-loud sentinel (the C harness's g_special_calls/exit-3
/// mirror). A model that SILENTLY dropped the leg would pass every
/// dump gate; this test pins that ours does not.
#[test]
#[should_panic(expected = "seam: rcu_read_unlock_special")]
fn outermost_unlock_with_special_word_is_the_g3_seam() {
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
        assert!(t0.rcu_blocked_node.is_null()); // G-2 territory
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
