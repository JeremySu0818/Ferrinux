// SPDX-License-Identifier: GPL-2.0-only
//! `local_trylock` / `local_lock` (IRQ-save) pins for the
//! per-CPU sheaf lock: contention, preemption accounting,
//! interrupt save/restore, and unlock discipline.

use slub::lock::{CpuLock, CpuState};
use slub::slab::SlabError;

#[test]
fn trylock_acquire_contend_release() {
    let mut lock = CpuLock::new();
    let mut cpu = CpuState::new();
    assert!(!lock.held);
    assert!(lock.trylock(&mut cpu));
    assert!(lock.held);
    assert_eq!(cpu.preempt_depth, 1, "preemption disabled");
    // Contention: a second holder is declined, state unchanged.
    assert!(!lock.trylock(&mut cpu));
    assert_eq!(cpu.preempt_depth, 1);
    lock.unlock(&mut cpu).unwrap();
    assert!(!lock.held);
    assert_eq!(cpu.preempt_depth, 0);
    // Acquirable again.
    assert!(lock.trylock(&mut cpu));
    lock.unlock(&mut cpu).unwrap();
}

#[test]
fn irqsave_save_and_restore() {
    let mut lock = CpuLock::new();
    let mut cpu = CpuState::new();
    let saved = lock.trylock_irqsave(&mut cpu).unwrap();
    assert!(saved, "interrupts were enabled");
    assert!(!cpu.interrupts_enabled, "interrupts disabled");
    assert!(lock.trylock_irqsave(&mut cpu).is_none(), "contended");
    lock.unlock_irqrestore(&mut cpu, saved).unwrap();
    assert!(cpu.interrupts_enabled, "saved state restored");
    assert_eq!(cpu.preempt_depth, 0);
}

#[test]
fn irqsave_restore_when_interrupts_were_off() {
    let mut lock = CpuLock::new();
    let mut cpu = CpuState::new();
    cpu.interrupts_enabled = false;
    let saved = lock.lock_irqsave(&mut cpu).unwrap();
    assert!(!saved);
    lock.unlock_irqrestore(&mut cpu, saved).unwrap();
    assert!(!cpu.interrupts_enabled, "stays off: restore, not enable");
}

#[test]
fn lock_and_unlock_discipline() {
    let mut lock = CpuLock::new();
    let mut cpu = CpuState::new();
    // Unlocking a free lock fails loud.
    assert_eq!(lock.unlock(&mut cpu), Err(SlabError::LocalUnlockUnheld));
    lock.lock(&mut cpu).unwrap();
    // Blocking lock on a held lock fails loud (no blocking in the model).
    assert_eq!(lock.lock(&mut cpu), Err(SlabError::LocalLockContended));
    assert_eq!(
        lock.lock_irqsave(&mut cpu),
        Err(SlabError::LocalLockContended)
    );
    lock.unlock(&mut cpu).unwrap();
}

#[test]
fn nested_preempt_depth() {
    let mut a = CpuLock::new();
    let mut b = CpuLock::new();
    let mut cpu = CpuState::new();
    assert!(a.trylock(&mut cpu));
    assert!(b.trylock(&mut cpu));
    assert_eq!(cpu.preempt_depth, 2);
    b.unlock(&mut cpu).unwrap();
    assert_eq!(cpu.preempt_depth, 1);
    a.unlock(&mut cpu).unwrap();
    assert_eq!(cpu.preempt_depth, 0);
}
