// SPDX-License-Identifier: GPL-2.0-only
//! The per-CPU sheaf lock: `local_trylock` / `local_lock` with
//! IRQ-save semantics (include/linux/local_lock_internal.h,
//! mm/slub.c `cpu_sheaves->lock`).
//!
//! Upstream the lock is a `local_trylock_t` per `kmem_cache`:
//! acquisition disables preemption, `local_lock_irqsave` also
//! disables interrupts and returns the saved state for
//! `local_unlock_irqrestore`. The fast paths (`free_to_pcs`,
//! `__free_to_pcs_batch`) use the trylock and decline (return
//! false / 0) when another CPU or an IRQ handler holds it.
//!
//! This model is single-CPU: the held flag plus the per-CPU
//! preemption/IRQ accounting are real state, and the trylock
//! genuinely declines while held (tests simulate a competing
//! holder by acquiring the lock first). The `&mut` discipline of
//! `SlubState` still serializes callers; the lock adds the
//! contention outcome the `&mut` alone cannot express.

use crate::slab::SlabError;

/// The per-CPU interrupt/preemption state the lock manipulates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuState {
    /// Whether interrupts are enabled on this CPU.
    pub interrupts_enabled: bool,
    /// The preemption nesting depth (0 = preemptible).
    pub preempt_depth: u32,
}

impl CpuState {
    /// A CPU with interrupts enabled and preemption on.
    pub const fn new() -> Self {
        Self {
            interrupts_enabled: true,
            preempt_depth: 0,
        }
    }
}

/// One `local_trylock_t` (the per-cache `cpu_sheaves->lock`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuLock {
    pub held: bool,
}

impl CpuLock {
    /// The unlocked initial state (`local_trylock_init`).
    pub const fn new() -> Self {
        Self { held: false }
    }

    /// `local_trylock()`: acquire without blocking. On success
    /// preemption is disabled; on failure (already held) nothing
    /// changes and the caller must decline the fast path.
    pub fn trylock(&mut self, cpu: &mut CpuState) -> bool {
        if self.held {
            return false;
        }
        self.held = true;
        cpu.preempt_depth = cpu.preempt_depth.saturating_add(1);
        true
    }

    /// `local_trylock_irqsave()`: as `trylock`, also disabling
    /// interrupts and returning the saved enabled state.
    pub fn trylock_irqsave(&mut self, cpu: &mut CpuState) -> Option<bool> {
        if self.held {
            return None;
        }
        self.held = true;
        cpu.preempt_depth = cpu.preempt_depth.saturating_add(1);
        let saved = cpu.interrupts_enabled;
        cpu.interrupts_enabled = false;
        Some(saved)
    }

    /// `local_lock()`: acquire or fail loud (the single-threaded
    /// model cannot block; a held lock here is reentrancy).
    pub fn lock(&mut self, cpu: &mut CpuState) -> Result<(), SlabError> {
        if !self.trylock(cpu) {
            return Err(SlabError::LocalLockContended);
        }
        Ok(())
    }

    /// `local_lock_irqsave()`: blocking form of the IRQ-save
    /// trylock; returns the saved interrupt state.
    pub fn lock_irqsave(&mut self, cpu: &mut CpuState) -> Result<bool, SlabError> {
        self.trylock_irqsave(cpu)
            .ok_or(SlabError::LocalLockContended)
    }

    /// `local_unlock()`: release, restoring one preemption level.
    /// Unlocking a free lock is a model violation.
    pub fn unlock(&mut self, cpu: &mut CpuState) -> Result<(), SlabError> {
        if !self.held {
            return Err(SlabError::LocalUnlockUnheld);
        }
        self.held = false;
        cpu.preempt_depth = cpu.preempt_depth.saturating_sub(1);
        Ok(())
    }

    /// `local_unlock_irqrestore()`: release and restore the
    /// interrupt state saved by `trylock_irqsave`/`lock_irqsave`.
    pub fn unlock_irqrestore(
        &mut self,
        cpu: &mut CpuState,
        saved_enabled: bool,
    ) -> Result<(), SlabError> {
        self.unlock(cpu)?;
        cpu.interrupts_enabled = saved_enabled;
        Ok(())
    }
}
