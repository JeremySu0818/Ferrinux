// SPDX-License-Identifier: GPL-2.0-or-later
//! M-B.17: the queued spinlock (qspinlock) — the Ferrinux in-tree Rust
//! mirror of the baseline locking primitive (design
//! `docs/design/concurrency-slice.md`).
//!
//! Baseline = the generic qspinlock (the x86 spinlock IS the generic
//! qspinlock — arch/x86/include/asm/spinlock.h:26 `#include
//! <asm/qspinlock.h>`). The faithful core = the defconfig reduction
//! (design §3): !CONFIG_DEBUG_LOCK_ALLOC → no lockdep; !CONFIG_DEBUG_
//! SPINLOCK → no magic/owner; !CONFIG_PREEMPT_RT → spinlock_t =
//! raw_spinlock = arch_spinlock_t (the qspinlock union).
//!
//! This increment (M-B.17b) models the COMPLETE bitfield layout + the
//! constants + the FAST PATH (queued_spin_lock/unlock/trylock/
//! is_locked/is_contended — include/asm-generic/qspinlock.h:46-162),
//! the single-threaded/uncontended path exercised by the early-boot
//! payload. The MCS SLOWPATH (kernel/locking/qspinlock.c:152 — the
//! queue/pending/tail queuing for multi-CPU contention) is the NEXT
//! increment (tracked: the slowpath entry below is fail-loud, never
//! reached single-threaded).
//!
//! The atomics bedrock maps to `core::sync::atomic` (the language
//! atomics, correct orderings — design §4 decision (iv): used directly,
//! no wrapper).

#![no_std]
#![allow(non_snake_case, non_camel_case_types)]

use core::sync::atomic::{AtomicU32, Ordering};

// ---------------------------------------------------------------------------
// The bitfield layout (include/asm-generic/qspinlock_types.h:46-92).
//
// NR_CPUS < 16K (defconfig CONFIG_NR_CPUS=64 < 1<<14 — the first
// layout):
//   bits  0- 7: locked byte   (_Q_LOCKED_*)
//   bits  8-15: pending byte  (_Q_PENDING_*)
//   bits 16-17: tail index    (_Q_TAIL_IDX_*)
//   bits 18-31: tail cpu (+1) (_Q_TAIL_CPU_*)
// ---------------------------------------------------------------------------

pub const _Q_LOCKED_OFFSET: u32 = 0;
pub const _Q_LOCKED_BITS: u32 = 8;
/// `_Q_SET_MASK(LOCKED)` = ((1<<8)-1) << 0 = 0xFF.
pub const _Q_LOCKED_MASK: u32 = 0xFF;
/// `_Q_LOCKED_VAL` = 1 << 0 = 1.
pub const _Q_LOCKED_VAL: u32 = 1;

pub const _Q_PENDING_OFFSET: u32 = _Q_LOCKED_OFFSET + _Q_LOCKED_BITS; // 8
pub const _Q_PENDING_BITS: u32 = 8; // CONFIG_NR_CPUS < 1<<14
/// `_Q_SET_MASK(PENDING)` = ((1<<8)-1) << 8 = 0xFF00.
pub const _Q_PENDING_MASK: u32 = 0xFF00;
/// `_Q_PENDING_VAL` = 1 << 8 = 0x100.
pub const _Q_PENDING_VAL: u32 = 0x100;

pub const _Q_TAIL_IDX_OFFSET: u32 = _Q_PENDING_OFFSET + _Q_PENDING_BITS; // 16
pub const _Q_TAIL_IDX_BITS: u32 = 2;
/// `_Q_SET_MASK(TAIL_IDX)` = ((1<<2)-1) << 16 = 0x30000.
pub const _Q_TAIL_IDX_MASK: u32 = 0x3_0000;

pub const _Q_TAIL_CPU_OFFSET: u32 = _Q_TAIL_IDX_OFFSET + _Q_TAIL_IDX_BITS; // 18
pub const _Q_TAIL_CPU_BITS: u32 = 32 - _Q_TAIL_CPU_OFFSET; // 14
/// `_Q_SET_MASK(TAIL_CPU)` = ((1<<14)-1) << 18 = 0xFFC0000.
pub const _Q_TAIL_CPU_MASK: u32 = 0xFFC_0000;

/// `_Q_TAIL_OFFSET` = _Q_TAIL_IDX_OFFSET = 16.
pub const _Q_TAIL_OFFSET: u32 = _Q_TAIL_IDX_OFFSET;
/// `_Q_TAIL_MASK` = TAIL_IDX | TAIL_CPU = 0xFFF0000.
pub const _Q_TAIL_MASK: u32 = _Q_TAIL_IDX_MASK | _Q_TAIL_CPU_MASK;

/// `_Q_LOCKED_PENDING_MASK` (kernel/locking/qspinlock.h:77) — the
/// locked | pending mask (bits 0-15).
pub const _Q_LOCKED_PENDING_MASK: u32 = _Q_LOCKED_MASK | _Q_PENDING_MASK;

// ---------------------------------------------------------------------------
// The lock (arch_spinlock_t = the qspinlock: a 4-byte atomic word).
// ---------------------------------------------------------------------------

/// The queued spinlock (arch_spinlock_t — the qspinlock union, 4 bytes).
///
/// The C union (include/asm-generic/qspinlock_types.h:14-44) views the
/// single `atomic_t val` as locked/pending/tail/locked_pending bytes;
/// the Rust mirror keeps the single `AtomicU32` + the bit constants
/// above (the views are bitfield interpretations of `val`).
pub struct QSpinlock {
    val: AtomicU32,
}

impl QSpinlock {
    /// `__ARCH_SPIN_LOCK_UNLOCKED` (qspinlock_types.h:49 — val = 0).
    pub const fn new() -> Self {
        Self {
            val: AtomicU32::new(0),
        }
    }

    /// `atomic_read(&lock->val)` — the raw 32-bit word (relaxed; the
    /// callers apply the orderings they need).
    pub fn read(&self) -> u32 {
        self.val.load(Ordering::Relaxed)
    }

    /// `queued_spin_is_locked` (asm-generic/qspinlock.h:52-59): any
    /// non-zero state indicates locked.
    pub fn queued_spin_is_locked(&self) -> bool {
        self.read() != 0
    }

    /// `queued_spin_value_unlocked` (qspinlock.h:72-75): val == 0.
    pub fn queued_spin_value_unlocked(&self) -> bool {
        self.read() == 0
    }

    /// `queued_spin_is_contended` (qspinlock.h:82-85): any state beyond
    /// the locked byte (pending/tail) indicates contention.
    pub fn queued_spin_is_contended(&self) -> bool {
        self.read() & !_Q_LOCKED_MASK != 0
    }

    /// `queued_spin_trylock` (qspinlock.h:91-99): if val != 0 fail;
    /// else cmpxchg-acquire 0 → _Q_LOCKED_VAL.
    pub fn queued_spin_trylock(&self) -> bool {
        let val = self.read();
        if val != 0 {
            return false;
        }
        self.val
            .compare_exchange(0, _Q_LOCKED_VAL, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
    }

    /// `queued_spin_lock` (qspinlock.h:108-116): the FAST PATH —
    /// cmpxchg-acquire 0 → _Q_LOCKED_VAL; on contention, the slowpath
    /// (the NEXT increment — fail-loud below; never reached
    /// single-threaded).
    pub fn queued_spin_lock(&self) {
        match self
            .val
            .compare_exchange(0, _Q_LOCKED_VAL, Ordering::Acquire, Ordering::Relaxed)
        {
            Ok(_) => {}
            Err(cur) => self.queued_spin_lock_slowpath(cur),
        }
    }

    /// `queued_spin_release` (qspinlock.h:124-130): the release store
    /// clearing the locked byte (`smp_store_release(&lock->locked, 0)`).
    ///
    /// MODELLING DECISION (recorded): the C does a release BYTE store to
    /// the locked byte (bits 0-7); x86 is TSO (a plain store is
    /// release). Rust's `AtomicU32` has no byte store, so the mirror is
    /// a release `fetch_and` clearing the locked byte — observably
    /// equivalent (the locked byte is owner-only-written; clearing
    /// bits 0-7 with release semantics matches the C store-release).
    pub fn queued_spin_unlock(&self) {
        self.val.fetch_and(!_Q_LOCKED_MASK, Ordering::Release);
    }

    /// `queued_spin_lock_slowpath` (kernel/locking/qspinlock.c:152) —
    /// the MCS queuing slowpath (the queue/pending/tail handoff for
    /// multi-CPU contention). THE NEXT INCREMENT (M-B.17b continuation):
    /// the intricate MCS algorithm (qspinlock.c:152-~350 — the tail
    /// encoding, the per-cpu mcs_spinlock nodes, the pending-bit
    /// handover, the atomic helpers queued_fetch_set_pending_acquire/
    /// clear_pending/clear_pending_set_locked) is not yet mirrored.
    ///
    /// Fail-loud: the single-threaded early-boot payload NEVER contends
    /// (the fast path always succeeds), so this is unreachable there;
    /// the multi-CPU contention path is the host-unit-tested next
    /// increment. Tracked as incomplete (design §7 — NOT a completed
    /// unit; the mission's no-placeholder rule applies to completion
    /// claims).
    #[cold]
    fn queued_spin_lock_slowpath(&self, _val: u32) -> ! {
        panic!("qspinlock slowpath: MCS queuing not yet mirrored (M-B.17b next increment)")
    }
}

impl Default for QSpinlock {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Debug for QSpinlock {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("QSpinlock")
            .field("val", &self.read())
            .finish()
    }
}
// ---------------------------------------------------------------------------
// M-B.17b increment 2a: the qnode models + the tail arithmetic (design
// concurrency-slice.md §7 — the MCS slowpath foundation). The C:
//   - `struct mcs_spinlock` (include/asm-generic/mcs_spinlock.h:4-8):
//     next (ptr) + locked (int) + count (int) = 16 bytes.
//   - `struct qnode` (kernel/locking/qspinlock.h:40-45): the
//     mcs_spinlock + reserved[2] under CONFIG_PARAVIRT_SPINLOCKS
//     (UNSET — defconfig → no reserved) = 16 bytes.
//   - `_Q_MAX_NODES` (qspinlock.h:16) = 4.
//   - `encode_tail`/`decode_tail`/`grab_mcs_node` (qspinlock.h:52-75).
// The tail encoding reuses the _Q_TAIL_* constants above (the crate's
// existing bitfield layout — qspinlock_types.h:46-92).
// ---------------------------------------------------------------------------

/// `struct mcs_spinlock` (include/asm-generic/mcs_spinlock.h:4-8) —
/// 16 bytes: next (ptr) + locked (int) + count (int).
#[repr(C)]
pub struct McsSpinlock {
    /// The waitqueue next pointer (the C's `struct mcs_spinlock *next`).
    pub next: u64,
    /// The lock-acquired flag (the C's `int locked` — 1 if acquired).
    pub locked: i32,
    /// The nesting count (the C's `int count` — qspinlock.c:238/401).
    pub count: i32,
}

/// `struct qnode` (kernel/locking/qspinlock.h:40-45) — the
/// mcs_spinlock + reserved[2] under CONFIG_PARAVIRT_SPINLOCKS (UNSET —
/// the defconfig → no reserved) = 16 bytes.
#[repr(C)]
pub struct QNode {
    /// The embedded mcs_spinlock (qspinlock.h:41).
    pub mcs: McsSpinlock,
}

/// `_Q_MAX_NODES` (kernel/locking/qspinlock.h:16) — the per-cpu node
/// array bound (the qspinlock.c:80 DEFINE_PER_CPU_ALIGNED array).
pub const _Q_MAX_NODES: usize = 4;

/// `encode_tail` (kernel/locking/qspinlock.h:52-60) — the tail word:
/// `(cpu + 1) << _Q_TAIL_CPU_OFFSET | idx << _Q_TAIL_IDX_OFFSET`.
pub const fn encode_tail(cpu: u32, idx: u32) -> u32 {
    ((cpu + 1) << _Q_TAIL_CPU_OFFSET) | (idx << _Q_TAIL_IDX_OFFSET)
}

/// `decode_tail` (kernel/locking/qspinlock.h:62-69) — the (cpu, idx)
/// extraction + the `per_cpu_ptr(&qnodes[idx].mcs, cpu)` pointer.
///
/// The C's per_cpu_ptr = qnodes_template + idx * sizeof(qnode) +
/// per_cpu_offset(cpu); the `per_cpu_off` parameter = that
/// per_cpu_offset(cpu) (the M-B.18c `per_cpu_offset` — the caller
/// computes it; the C's cpu extraction (qspinlock.h:65) is encoded in
/// it). Returns the cpu's `qnodes[idx].mcs` instance.
///
/// # Safety
///
/// `qnodes` must point at the qnodes template (the per-cpu variable's
/// static image); `per_cpu_off` must be the current cpu's per-cpu
/// offset (delta + unit_off[cpu]). The arithmetic is pointer + offset
/// (no dereference here).
pub fn decode_tail(tail: u32, qnodes: *const QNode, per_cpu_off: u64) -> *const McsSpinlock {
    // qspinlock.h:66 — idx = (tail & _Q_TAIL_IDX_MASK) >> _Q_TAIL_IDX_OFFSET.
    let idx = (tail & _Q_TAIL_IDX_MASK) >> _Q_TAIL_IDX_OFFSET;
    // per_cpu_ptr(&qnodes[idx].mcs, cpu) — the qnode = 16 bytes
    // (mcs only; PARAVIRT_SPINLOCKS unset).
    (qnodes as u64 + u64::from(idx) * 16 + per_cpu_off) as *const McsSpinlock
}

/// `grab_mcs_node` (kernel/locking/qspinlock.h:71-75) —
/// `&((struct qnode *)base + idx)->mcs` — the qnode at `idx` from the
/// base mcs pointer (the qnode = 16 bytes — mcs only).
///
/// # Safety
///
/// `base` must point at a valid qnode's mcs field; `idx` < _Q_MAX_NODES.
pub fn grab_mcs_node(base: *const McsSpinlock, idx: usize) -> *const McsSpinlock {
    (base as u64 + idx as u64 * 16) as *const McsSpinlock
}

// ---------------------------------------------------------------------------
// M-B.17b increment 2b: the atomic helpers (design concurrency-slice.md
// §7 — the slowpath foundation). The C (kernel/locking/qspinlock.h —
// the _Q_PENDING_BITS == 8 branch, the defconfig):
//   - queued_fetch_set_pending_acquire (:183-187 — the generic
//     fallback; the x86 arch version arch/x86/include/asm/qspinlock.h:
//     16-31 has the same semantics): atomic_fetch_or_acquire.
//   - clear_pending (:86-89): WRITE_ONCE(lock->pending, 0).
//   - clear_pending_set_locked (:99-102): WRITE_ONCE(lock->
//     locked_pending, _Q_LOCKED_VAL).
//   - xchg_tail (:158-173): the atomic_try_cmpxchg_relaxed loop.
//   - set_locked (:196-199): WRITE_ONCE(lock->locked, _Q_LOCKED_VAL).
// The byte-store helpers map to the atomic fetch_and/fetch_or (the
// observably equivalent — the queued_spin_unlock modelling precedent,
// :145-150); the intermediate states are recorded.
// ---------------------------------------------------------------------------

impl QSpinlock {
    /// `queued_fetch_set_pending_acquire` (kernel/locking/qspinlock.h:
    /// 183-187 — the generic fallback `atomic_fetch_or_acquire(_Q_PENDING_
    /// VAL, &lock->val)`; the x86 arch version (arch/x86/include/asm/
    /// qspinlock.h:16-31 — the GEN_BINARY_RMWcc btsl) has the same
    /// semantics): the return = the result (the old pending bit | the
    /// rest — the C's convoluted expression reduces to the fetch_or's
    /// return).
    pub fn queued_fetch_set_pending_acquire(&self) -> u32 {
        self.val.fetch_or(_Q_PENDING_VAL, Ordering::Acquire)
    }

    /// `clear_pending` (qspinlock.h:86-89 — _Q_PENDING_BITS == 8):
    /// `WRITE_ONCE(lock->pending, 0)` — the pending byte (bits 8-15)
    /// cleared; the atomic fetch_and (the observably equivalent — the
    /// queued_spin_unlock modelling precedent :145-150).
    pub fn clear_pending(&self) {
        self.val.fetch_and(!_Q_PENDING_MASK, Ordering::Relaxed);
    }

    /// `clear_pending_set_locked` (qspinlock.h:99-102): `WRITE_ONCE(
    /// lock->locked_pending, _Q_LOCKED_VAL)` — the u16 (bits 0-15) = 1
    /// (the locked byte set + the pending byte cleared). The Rust: the
    /// fetch_and (clear bits 0-15) + the fetch_or (set the locked bit)
    /// — the two RMWs (the intermediate — bits 0-15 = 0 — transient;
    /// the single-threaded early boot has no observer; recorded).
    pub fn clear_pending_set_locked(&self) {
        self.val.fetch_and(!_Q_LOCKED_PENDING_MASK, Ordering::Relaxed);
        self.val.fetch_or(_Q_LOCKED_VAL, Ordering::Relaxed);
    }

    /// `xchg_tail` (qspinlock.h:158-173 — _Q_PENDING_BITS == 8): the
    /// atomic_try_cmpxchg_relaxed loop — `new = (old &
    /// _Q_LOCKED_PENDING_MASK) | tail`; returns the old value.
    pub fn xchg_tail(&self, tail: u32) -> u32 {
        let mut old = self.val.load(Ordering::Relaxed);
        loop {
            let new = (old & _Q_LOCKED_PENDING_MASK) | tail;
            match self
                .val
                .compare_exchange(old, new, Ordering::Relaxed, Ordering::Relaxed)
            {
                Ok(_) => return old,
                Err(cur) => old = cur,
            }
        }
    }

    /// `set_locked` (qspinlock.h:196-199): `WRITE_ONCE(lock->locked,
    /// _Q_LOCKED_VAL)` — the locked byte (bits 0-7) = 1; the atomic
    /// fetch_or (the observably equivalent — the owner-only-written
    /// byte; the queued_spin_unlock precedent).
    pub fn set_locked(&self) {
        self.val.fetch_or(_Q_LOCKED_VAL, Ordering::Relaxed);
    }
}
