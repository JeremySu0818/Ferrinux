// SPDX-License-Identifier: GPL-2.0-only
//! M-B.17b increment 2b — the atomic-helper semantics pins (design
//! concurrency-slice.md §7). The expected values are HAND-DERIVED from
//! the frozen baseline (v7.3.9 `d88db0afbbce`): kernel/locking/
//! qspinlock.h:86-122/:183-199 (the _Q_PENDING_BITS == 8 branch) +
//! arch/x86/include/asm/qspinlock.h:16-31 (the arch
//! queued_fetch_set_pending_acquire). The states are set up via the
//! helpers themselves (the crate exposes no val setter); read()
//! verifies the raw 32-bit word.

use spinlock::QSpinlock;

#[test]
fn fetch_set_pending_acquire() {
    // Fresh (val=0): the return = 0 (the old pending clear); the pending
    // bit set → 0x100.
    let l = QSpinlock::new();
    assert_eq!(l.queued_fetch_set_pending_acquire(), 0);
    assert_eq!(l.read(), 0x100);
    // Locked (val=1): the return = 1 (the old val — the fetch_or's
    // return; the C's expression reduces to it); → 0x101.
    let l = QSpinlock::new();
    l.set_locked();
    assert_eq!(l.queued_fetch_set_pending_acquire(), 1);
    assert_eq!(l.read(), 0x101);
    // Pending already set (val=0x100): the return = 0x100.
    let l = QSpinlock::new();
    l.queued_fetch_set_pending_acquire();
    assert_eq!(l.queued_fetch_set_pending_acquire(), 0x100);
    assert_eq!(l.read(), 0x100);
}

#[test]
fn clear_pending() {
    // val=0x101 → the pending byte cleared → 1.
    let l = QSpinlock::new();
    l.set_locked();
    l.queued_fetch_set_pending_acquire();
    assert_eq!(l.read(), 0x101);
    l.clear_pending();
    assert_eq!(l.read(), 1);
    // val=0x100 → 0.
    let l = QSpinlock::new();
    l.queued_fetch_set_pending_acquire();
    l.clear_pending();
    assert_eq!(l.read(), 0);
}

#[test]
fn clear_pending_set_locked() {
    // val=0x100 → the u16 = 1 → 1.
    let l = QSpinlock::new();
    l.queued_fetch_set_pending_acquire();
    assert_eq!(l.read(), 0x100);
    l.clear_pending_set_locked();
    assert_eq!(l.read(), 1);
    // val=0x101 → 1 (the pending cleared + the locked kept).
    let l = QSpinlock::new();
    l.set_locked();
    l.queued_fetch_set_pending_acquire();
    assert_eq!(l.read(), 0x101);
    l.clear_pending_set_locked();
    assert_eq!(l.read(), 1);
    // val=0x10100 (the tail set) → (val & !0xFFFF) | 1 = 0x10001.
    let l = QSpinlock::new();
    l.xchg_tail(0x1_0000);
    l.queued_fetch_set_pending_acquire();
    assert_eq!(l.read(), 0x1_0100);
    l.clear_pending_set_locked();
    assert_eq!(l.read(), 0x1_0001);
}

#[test]
fn xchg_tail() {
    // Fresh (val=0): new = (0 & 0xFFFF) | 0x20000 = 0x20000; the
    // return = 0.
    let l = QSpinlock::new();
    assert_eq!(l.xchg_tail(0x2_0000), 0);
    assert_eq!(l.read(), 0x2_0000);
    // val=0x10001: new = (0x10001 & 0xFFFF) | 0x20000 = 0x20001; the
    // return = 0x10001.
    let l = QSpinlock::new();
    l.set_locked();
    l.xchg_tail(0x1_0000);
    assert_eq!(l.read(), 0x1_0001);
    assert_eq!(l.xchg_tail(0x2_0000), 0x1_0001);
    assert_eq!(l.read(), 0x2_0001);
}

#[test]
fn set_locked() {
    // Fresh (val=0) → 1.
    let l = QSpinlock::new();
    l.set_locked();
    assert_eq!(l.read(), 1);
    // val=0x100 → 0x101 (the locked byte set; the pending kept).
    let l = QSpinlock::new();
    l.queued_fetch_set_pending_acquire();
    l.set_locked();
    assert_eq!(l.read(), 0x101);
}
/// M-B.18f.4b: `spin_lock_init` (spinlock.h:336-340 — the !DEBUG_
/// SPINLOCK leg: `*(_lock) = __SPIN_LOCK_UNLOCKED(_lock)` → the whole
/// 4-byte spinlock_t = val 0, qspinlock_types.h:49). The store test:
/// queued_spin_trylock leaves val = _Q_LOCKED_VAL (1); the re-init
/// writes 0 back.
#[test]
fn spin_lock_init_writes_unlocked() {
    let l = spinlock::QSpinlock::new();
    assert!(l.queued_spin_trylock());
    assert_eq!(l.read(), 1);
    l.spin_lock_init();
    assert_eq!(l.read(), 0);
    // Idempotent on the fresh state (the vbq loop leg — vmalloc.c:
    // 5547 over zeroed per-cpu storage: the store is inert).
    l.spin_lock_init();
    assert_eq!(l.read(), 0);
}
