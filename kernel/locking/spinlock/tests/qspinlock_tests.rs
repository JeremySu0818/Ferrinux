// SPDX-License-Identifier: GPL-2.0-only
//! M-B.17b qspinlock host unit tests — the FAST PATH (the
//! single-threaded/uncontended path exercised by the early-boot
//! payload; design concurrency-slice.md §7). The MCS slowpath (multi-
//! CPU contention) is the next increment (the slowpath entry is
//! fail-loud — never reached here).
//!
//! The baseline citations: include/asm-generic/qspinlock.h:46-162 (the
//! fast-path API) + include/asm-generic/qspinlock_types.h:46-92 (the
//! bitfield layout).

use spinlock::{QSpinlock, SlowpathContext, _Q_LOCKED_VAL, _Q_LOCKED_MASK, _Q_PENDING_VAL, _Q_TAIL_MASK};

/// The dummy context for the FAST-PATH tests (the slowpath is never
/// reached here — the lock is uncontended; the ctx fields are unused).
fn ctx() -> SlowpathContext<'static> {
    static UNIT_OFF: [u64; 64] = [0; 64];
    SlowpathContext {
        qnodes: core::ptr::null(),
        delta: 0,
        unit_off: &UNIT_OFF,
        current_cpu: 0,
    }
}

#[test]
fn constants_match_the_baseline_layout() {
    // qspinlock_types.h:91-92 (NR_CPUS < 16K layout).
    assert_eq!(_Q_LOCKED_VAL, 1);
    assert_eq!(_Q_PENDING_VAL, 0x100);
    // The masks (derived from the offsets/bits — §layout).
    assert_eq!(_Q_LOCKED_MASK, 0xFF);
    assert_eq!(_Q_TAIL_MASK, 0xFFF_0000);
}

#[test]
fn fresh_lock_is_unlocked() {
    let l = QSpinlock::new();
    assert_eq!(l.read(), 0);
    assert!(!l.queued_spin_is_locked());
    assert!(l.queued_spin_value_unlocked());
    assert!(!l.queued_spin_is_contended());
}

#[test]
fn fast_path_lock_then_unlock() {
    let l = QSpinlock::new();
    // The fast path: cmpxchg 0 → _Q_LOCKED_VAL succeeds (uncontended).
    l.queued_spin_lock(&ctx());
    assert!(l.queued_spin_is_locked());
    assert_eq!(l.read(), _Q_LOCKED_VAL);
    // No contention observed (only the locked byte set).
    assert!(!l.queued_spin_is_contended());
    // The release store clears the locked byte.
    l.queued_spin_unlock();
    assert_eq!(l.read(), 0);
    assert!(!l.queued_spin_is_locked());
}

#[test]
fn trylock_unlocked_then_locked() {
    let l = QSpinlock::new();
    // Unlocked → trylock succeeds (cmpxchg 0 → _Q_LOCKED_VAL).
    assert!(l.queued_spin_trylock());
    assert_eq!(l.read(), _Q_LOCKED_VAL);
    // Locked (val != 0) → trylock fails (the early `val != 0` return).
    assert!(!l.queued_spin_trylock());
    l.queued_spin_unlock();
    // After unlock → trylock succeeds again.
    assert!(l.queued_spin_trylock());
    l.queued_spin_unlock();
}

#[test]
fn lock_unlock_cycles() {
    let l = QSpinlock::new();
    for _ in 0..8 {
        l.queued_spin_lock(&ctx());
        assert_eq!(l.read(), _Q_LOCKED_VAL);
        l.queued_spin_unlock();
        assert_eq!(l.read(), 0);
    }
}

#[test]
fn default_is_unlocked() {
    let l = QSpinlock::default();
    assert!(l.queued_spin_value_unlocked());
}