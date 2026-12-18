// SPDX-License-Identifier: GPL-2.0
//! Ferrinux softirq pending state — the `kernel/softirq.c` subset the
//! first live-interrupt era exercises (pinned v7.3.9).
//!
//! F.7c (docs/design/f7c-first-live-irq-notes.md) lands the REAL
//! pending-mask state transitions and the `irq_exit` decision leg
//! (`!in_interrupt() && local_softirq_pending()` →
//! `invoke_softirq()`, softirq.c:743-767). No upstream code path
//! reaches this pin before the timer wheel / RCU callback eras raise
//! a vector, so the state stays 0 across the boot slice — and if it
//! ever is NOT 0 at an irq exit, that is a genuine, loudly
//! observable event: the caller takes the returned pending mask as
//! its out-of-model trigger (the `__do_softirq()` vector-run loop is
//! a RECORDED FUNCTIONAL OBLIGATION in
//! docs/inventory/08-functional-obligations.md), never a silently
//! skipped softirq.
#![no_std]

/// The softirq vector numbers (include/linux/interrupt.h:580-587).
pub mod vec_nr {
    /// `HI_SOFTIRQ`.
    pub const HI: usize = 0;
    /// `TIMER_SOFTIRQ`.
    pub const TIMER: usize = 1;
    /// `NET_TX_SOFTIRQ`.
    pub const NET_TX: usize = 2;
    /// `NET_RX_SOFTIRQ`.
    pub const NET_RX: usize = 3;
    /// `BLOCK_SOFTIRQ`.
    pub const BLOCK: usize = 4;
    /// `IRQ_POLL_SOFTIRQ`.
    pub const IRQ_POLL: usize = 5;
    /// `TASKLET_SOFTIRQ`.
    pub const TASKLET: usize = 6;
    /// `SCHED_SOFTIRQ`.
    pub const SCHED: usize = 7;
    /// `HRTIMER_SOFTIRQ`.
    pub const HRTIMER: usize = 8;
    /// `RCU_SOFTIRQ`.
    pub const RCU: usize = 9;
    /// `nr_softirqs` (the `_BITS` array bound).
    pub const NR: usize = 10;
}

/// The per-CPU `__softirq_pending` mask (softirq.c: `or_softirq_pending`
/// / `local_softirq_pending()`). Single boot CPU at this pin; the
/// slot type is the C `__u32`.
#[derive(Clone, Copy, Default, Debug)]
pub struct SoftIrqState {
    /// The pending bitmask.
    pub pending: u32,
}

impl SoftIrqState {
    /// The zero (nothing pending) initial state.
    #[must_use]
    pub const fn new() -> Self {
        Self { pending: 0 }
    }

    /// `__raise_softirq_irqoff(nr)` (interrupt.h:540-543:
    /// `or_softirq_pending(1UL << nr)`) — the caller runs with
    /// interrupts off (upstream `raise_softirq_irqoff` documents it;
    /// `raise_softirq` wraps it in `local_irq_save`).
    pub fn raise_irqoff(&mut self, nr: usize) {
        debug_assert!(nr < vec_nr::NR);
        self.pending |= 1u32 << nr;
    }

    /// `local_softirq_pending()` (softirq.c — the exit-check read).
    #[must_use]
    pub fn local_pending(&self) -> u32 {
        self.pending
    }

    /// The consume leg of `__do_softirq()`'s loop head
    /// (`m = local_softirq_pending(); if (!m) break;` then
    /// `local_bh_disable(); offset = ffz(~m);` style consumption —
    /// here only the bit CLEAR for the vector about to run; the
    /// `__do_softirq` RUN loop itself is the recorded obligation, so
    /// this pin exposes no runner that pretends to run handlers.
    pub fn clear_bit(&mut self, nr: usize) {
        self.pending &= !(1u32 << nr);
    }
}
