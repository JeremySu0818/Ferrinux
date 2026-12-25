// SPDX-License-Identifier: GPL-2.0-only
// Copyright (C) 2010 Red Hat, Inc., Peter Zijlstra
//! Local non-lazy irq_work flags (kernel/irq_work.c:57-70,201-233).
//! The per-CPU owner supplies the work list and serializes delivery.
#![no_std]
#![forbid(unsafe_code)]

use core::sync::atomic::{fence, AtomicU32, Ordering};

// include/linux/smp_types.h
const PENDING: u32 = 1;
const BUSY: u32 = 2;
const CSD_TYPE_IRQ_WORK: u32 = 0x20;

#[derive(Debug, Default)]
pub struct IrqWork(AtomicU32);

impl IrqWork {
    pub const fn new() -> Self {
        Self(AtomicU32::new(0))
    }

    /// Only the first claim publishes work on the CPU's raised list.
    pub fn claim(&self) -> bool {
        self.0
            .fetch_or(PENDING | BUSY | CSD_TYPE_IRQ_WORK, Ordering::SeqCst)
            & PENDING
            == 0
    }

    pub fn pending(&self) -> bool {
        self.0.load(Ordering::Acquire) & PENDING != 0
    }
    pub fn busy(&self) -> bool {
        self.0.load(Ordering::Acquire) & BUSY != 0
    }

    /// The local consumer has detached the entry. New claims can now
    /// schedule a later execution while this one is busy.
    pub fn begin(&mut self) -> bool {
        let flags = self.0.load(Ordering::Relaxed);
        if flags & PENDING == 0 {
            return false;
        }
        self.0.store(flags & !PENDING, Ordering::Relaxed);
        fence(Ordering::SeqCst);
        true
    }

    /// Preserve a concurrent re-claim. Only the running owner completes.
    pub fn finish(&mut self) {
        let _ = self.0.compare_exchange(
            CSD_TYPE_IRQ_WORK | BUSY,
            CSD_TYPE_IRQ_WORK,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
    }
}

#[test]
fn coalesce_and_reclaim_during_callback() {
    let mut work = IrqWork::new();
    assert!(!work.begin());
    assert!(work.claim());
    assert!(!work.claim());
    assert!(work.begin());
    assert!(work.busy() && !work.pending());
    assert!(work.claim());
    work.finish();
    assert!(work.busy() && work.pending());
    assert!(work.begin());
    work.finish();
    assert!(!work.busy() && !work.pending());
}
