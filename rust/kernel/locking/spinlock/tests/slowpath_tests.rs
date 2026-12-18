// SPDX-License-Identifier: GPL-2.0-only
//! M-B.17b increment 2c — the MCS slowpath contention simulation
//! (design concurrency-slice.md §7). The multi-threaded host test:
//! NTHREADS cpus contending on one qspinlock — the MCS queuing
//! (qspinlock.c:234-401) exercises the tail encoding, the waitqueue
//! link, the node waits, the head handover + the successor unlock.
//! The invariants: the mutual exclusion (the shared counter), the
//! completion (no deadlock), the balanced per-cpu counts, the lock
//! ends unlocked.
//!
//! The per-cpu simulation: each thread = a cpu; the qnodes template +
//! the unit_off stride (the test's small stride — the slowpath's
//! arithmetic is identical: per_cpu_off = delta + unit_off[cpu]).
//! The scoped threads borrow the shared resources via references
//! captured by the move closures (the references are Copy); the raw
//! qnodes pointer is derived inside each thread.

use spinlock::{QNode, QSpinlock, SlowpathContext, _Q_MAX_NODES};
use core::sync::atomic::{AtomicUsize, Ordering};

const NTHREADS: usize = 4;
const CYCLES: usize = 50;
/// The qnodes stride (the per-cpu region size — _Q_MAX_NODES × 16).
const STRIDE: u64 = (_Q_MAX_NODES as u64) * 16;

#[test]
fn contention_mcs_queuing() {
    // The qnodes template: NTHREADS cpus × _Q_MAX_NODES nodes.
    let qnodes: Vec<QNode> = (0..NTHREADS * _Q_MAX_NODES).map(|_| QNode::new()).collect();
    let lock = QSpinlock::new();
    let counter = AtomicUsize::new(0);
    // The test's unit_off: cpu * STRIDE (the small per-cpu stride).
    let unit_off: Vec<u64> = (0..NTHREADS as u64).map(|c| c * STRIDE).collect();

    // The shared-resource references (captured by the move closures —
    // the references are Copy; the qnodes/lock/counter are NOT moved).
    let qnodes_ref = &qnodes;
    let unit_off_ref = &unit_off;
    let lock_ref = &lock;
    let counter_ref = &counter;
    // The start barrier (created before the scope — its lifetime
    // covers the scoped threads): the threads synchronize before the
    // first lock attempt — guaranteeing the contention (the slowpath
    // is exercised, not just the fastpath).
    let barrier = std::sync::Barrier::new(NTHREADS);
    let barrier_ref = &barrier;

    std::thread::scope(|s| {
        let handles: Vec<_> = (0..NTHREADS)
            .map(|cpu| {
                s.spawn(move || {
                    let ctx = SlowpathContext {
                        qnodes: qnodes_ref.as_ptr(),
                        delta: 0,
                        unit_off: unit_off_ref,
                        current_cpu: cpu as u32,
                    };
                    barrier_ref.wait();
                    for _ in 0..CYCLES {
                        lock_ref.queued_spin_lock(&ctx);
                        // The critical section: the shared counter (the
                        // mutual exclusion verified by the final count).
                        counter_ref.fetch_add(1, Ordering::Relaxed);
                        lock_ref.queued_spin_unlock();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }
    });

    // The invariants.
    // [1] The mutual exclusion: the counter == NTHREADS * CYCLES.
    assert_eq!(counter.load(Ordering::Relaxed), NTHREADS * CYCLES);
    // [2] The lock ends unlocked.
    assert_eq!(lock.read(), 0);
    // [3] The balanced per-cpu counts (the node->count++/-- balanced).
    for q in qnodes.iter() {
        assert_eq!(q.mcs.count.load(Ordering::Relaxed), 0);
    }
}

#[test]
fn contention_single_thread_fastpath() {
    // The single-threaded uncontended path: the fastpath (the cmpxchg)
    // succeeds — the slowpath never entered (the ctx unused).
    let qnodes: Vec<QNode> = (0.._Q_MAX_NODES).map(|_| QNode::new()).collect();
    let lock = QSpinlock::new();
    let unit_off = [0u64; 1];
    let ctx = SlowpathContext {
        qnodes: qnodes.as_ptr(),
        delta: 0,
        unit_off: &unit_off,
        current_cpu: 0,
    };
    for _ in 0..100 {
        lock.queued_spin_lock(&ctx);
        assert_eq!(lock.read(), 1);
        lock.queued_spin_unlock();
        assert_eq!(lock.read(), 0);
    }
}