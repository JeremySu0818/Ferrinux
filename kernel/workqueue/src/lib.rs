// SPDX-License-Identifier: GPL-2.0-only
//! M-B.18f.4b-era: the work_struct + the INIT_WORK init subset — the
//! Ferrinux in-tree Rust mirror of the baseline workqueue INIT
//! primitives (design `docs/design/percpu-slice.md` §7.3 f.4 —
//! include/linux/workqueue_types.h:16-23 + include/linux/workqueue.h;
//! the vfree_deferred wq `INIT_WORK(&p->wq, delayed_vfree_work)`
//! vmalloc.c:5551).
//!
//! The defconfig reduction (all pinned to the baseline config):
//! - CONFIG_LOCKDEP off → `struct work_struct` has NO lockdep_map
//!   (workqueue_types.h:16-23 — 32 bytes) and `__INIT_WORK_KEY` takes
//!   the #else leg (workqueue.h:293-300 — no lockdep_init_map).
//! - CONFIG_DEBUG_OBJECTS_WORK off → `__init_work` is the header
//!   no-op (workqueue.h:270), WORK_STRUCT_STATIC = 0 (workqueue.h:84)
//!   and WORK_STRUCT_FLAG_BITS = 4 (PENDING/INACTIVE/PWQ/LINKED —
//!   workqueue.h:27-34; no STATIC bit).
//!
//! SCOPE (recorded): the layout + the INIT_WORK stores (the vbq loop's
//! consumer — INIT_WORK only STORES the func pointer; the loop never
//! queues). The queue_work/worker-pool machinery (kernel/workqueue.c)
//! arrives with the scheduler-phase workqueue unit (the trigger: the
//! first schedule_work/queue_work caller — the real delayed_vfree_work
//! vfree path).

#![no_std]
#![allow(non_snake_case)]

use core::sync::atomic::{AtomicU64, Ordering};

// ---------------------------------------------------------------------------
// The work_data bit layout (workqueue.h:26-107 — the !CONFIG_DEBUG_
// OBJECTS_WORK legs; x86_64: BITS_PER_LONG = 64).
// ---------------------------------------------------------------------------

/// `WORK_STRUCT_COLOR_SHIFT` (workqueue.h:38) = WORK_STRUCT_FLAG_BITS
/// (:35, = 4: PENDING_BIT 0 / INACTIVE_BIT 1 / PWQ_BIT 2 / LINKED_BIT
/// 3 — the STATIC bit is DEBUG_OBJECTS-only).
pub const WORK_STRUCT_COLOR_SHIFT: u32 = 4;
/// `WORK_STRUCT_COLOR_BITS` (workqueue.h:39): 4.
pub const WORK_STRUCT_COLOR_BITS: u32 = 4;
/// `WORK_OFFQ_FLAG_SHIFT` (workqueue.h:61) = WORK_STRUCT_FLAG_BITS.
pub const WORK_OFFQ_FLAG_SHIFT: u32 = WORK_STRUCT_COLOR_SHIFT;
/// `WORK_OFFQ_FLAG_BITS` (workqueue.h:63-65): OFFQ_FLAG_END(=BH+1) -
/// OFFQ_FLAG_SHIFT = 1 (the single BH bit).
pub const WORK_OFFQ_FLAG_BITS: u32 = 1;
/// `WORK_OFFQ_DISABLE_SHIFT` (workqueue.h:67): FLAG_SHIFT + FLAG_BITS.
pub const WORK_OFFQ_DISABLE_SHIFT: u32 = WORK_OFFQ_FLAG_SHIFT + WORK_OFFQ_FLAG_BITS;
/// `WORK_OFFQ_DISABLE_BITS` (workqueue.h:68): 16.
pub const WORK_OFFQ_DISABLE_BITS: u32 = 16;
/// `WORK_OFFQ_POOL_SHIFT` (workqueue.h:76): DISABLE_SHIFT +
/// DISABLE_BITS = 5 + 16 = 21.
pub const WORK_OFFQ_POOL_SHIFT: u32 = WORK_OFFQ_DISABLE_SHIFT + WORK_OFFQ_DISABLE_BITS;
/// `WORK_OFFQ_POOL_BITS` (workqueue.h:77-78): WORK_OFFQ_LEFT =
/// 64 - 21 = 43 > 31 → 31.
pub const WORK_OFFQ_POOL_BITS: u32 = 31;
/// `WORK_OFFQ_POOL_NONE` (workqueue.h:106): (1 << 31) - 1.
pub const WORK_OFFQ_POOL_NONE: u64 = (1u64 << WORK_OFFQ_POOL_BITS) - 1;
/// `WORK_STRUCT_NO_POOL` (workqueue.h:107): POOL_NONE << POOL_SHIFT =
/// 0xFFFFFE00000.
pub const WORK_STRUCT_NO_POOL: u64 = WORK_OFFQ_POOL_NONE << WORK_OFFQ_POOL_SHIFT;

/// `WORK_DATA_INIT()` (workqueue.h:110): the `data` initial value =
/// WORK_STRUCT_NO_POOL (no pool, no flags).
pub const WORK_DATA_INIT: u64 = WORK_STRUCT_NO_POOL;

// ---------------------------------------------------------------------------
// struct work_struct (workqueue_types.h:16-23) — 32 bytes.
// ---------------------------------------------------------------------------

/// `struct work_struct` (workqueue_types.h:16-23, !CONFIG_LOCKDEP):
/// atomic_long_t data 8 + struct list_head entry 16 + work_func_t
/// func 8 = 32 bytes, align 8.
#[repr(C, align(8))]
pub struct Work {
    /// `data` (workqueue_types.h:17) — the packed pool-pointer/flags
    /// word (atomic_long_t — AtomicU64 on x86_64 LP64).
    pub data: AtomicU64,
    /// `entry` (workqueue_types.h:18) — the queue linkage
    /// (INIT_LIST_HEAD: the self-link).
    pub entry: list::ListHead,
    /// `func` (workqueue_types.h:19 via work_func_t :14) — the work
    /// handler pointer (the C `void (*)(struct work_struct *)`).
    pub func: u64,
}

impl Work {
    /// The zero state (the C's empty DEFINE_PER_CPU initializer — zero
    /// bytes; `init_work` initializes at runtime).
    pub const fn new() -> Self {
        Self {
            data: AtomicU64::new(0),
            entry: list::ListHead::new(),
            func: 0,
        }
    }

    /// `INIT_WORK(_work, _func)` (workqueue.h:312 → `__INIT_WORK`
    /// :302-308 → `__INIT_WORK_KEY` :293-300 — the !CONFIG_LOCKDEP
    /// leg; the `static lock_class_key __key` of __INIT_WORK and the
    /// lockdep_init_map leg are LOCKDEP-only) + `__init_work`
    /// (workqueue.h:270 — the !CONFIG_DEBUG_OBJECTS_WORK no-op):
    ///
    /// 1. `(_work)->data = (atomic_long_t) WORK_DATA_INIT()` —
    ///    WORK_STRUCT_NO_POOL;
    /// 2. `INIT_LIST_HEAD(&(_work)->entry)` — the self-link;
    /// 3. `(_work)->func = (_func)`.
    pub fn init_work(&mut self, func: u64) {
        // __init_work((_work), 0) — the no-op leg (workqueue.h:270).
        self.data.store(WORK_DATA_INIT, Ordering::Relaxed);
        self.entry.init();
        self.func = func;
    }
}

impl Default for Work {
    fn default() -> Self {
        Self::new()
    }
}
