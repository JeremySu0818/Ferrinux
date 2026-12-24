// SPDX-License-Identifier: GPL-2.0-only
//! M-B.18f.4b workqueue-primitive host tests — the Work layout + the
//! WORK_STRUCT_NO_POOL derivation + the INIT_WORK stores. Expected
//! values HAND-DERIVED from the frozen baseline (v7.3.9
//! `d88db0afbbce`, workqueue_types.h:16-23 + workqueue.h:26-110/:293-
//! 300 — the !CONFIG_LOCKDEP / !CONFIG_DEBUG_OBJECTS_WORK legs).

use workqueue::*;

#[test]
fn work_struct_layout() {
    // struct work_struct (workqueue_types.h:16-23, !LOCKDEP):
    // data 8 + entry 16 + func 8 = 32, align 8.
    assert_eq!(core::mem::size_of::<Work>(), 32);
    assert_eq!(core::mem::align_of::<Work>(), 8);
    assert_eq!(core::mem::offset_of!(Work, data), 0);
    assert_eq!(core::mem::offset_of!(Work, entry), 8);
    assert_eq!(core::mem::offset_of!(Work, func), 24);
}

#[test]
fn no_pool_value() {
    // WORK_OFFQ_POOL_SHIFT = FLAG_BITS(4) + FLAG_BITS offq(1) +
    // DISABLE_BITS(16) = 21 (workqueue.h:61-76); POOL_BITS = min(
    // 64-21, 31) = 31 (:77-78); NO_POOL = ((1<<31)-1) << 21
    // = 0xFFFFFE00000 (:106-107).
    assert_eq!(WORK_OFFQ_POOL_SHIFT, 21);
    assert_eq!(WORK_OFFQ_POOL_BITS, 31);
    assert_eq!(WORK_OFFQ_POOL_NONE, 0x7FFF_FFFF);
    assert_eq!(WORK_STRUCT_NO_POOL, 0xFFFF_FFFE00000u64);
    assert_eq!(WORK_DATA_INIT, 0xFFFF_FFFE00000u64);
    // The bits fit: NO_POOL occupies [21, 52) — no flag-bit overlap
    // (the low 4 struct flags all clear).
    assert_eq!(WORK_STRUCT_NO_POOL & 0xF, 0);
}

#[test]
fn init_work_stores() {
    // INIT_WORK(work, func) (workqueue.h:302-312 — the !LOCKDEP leg):
    // data = WORK_DATA_INIT; INIT_LIST_HEAD(&entry) (self-LINK — the
    // EMBEDDED entry's address); func = func.
    let mut w = Work::new();
    let entry_addr = core::ptr::addr_of_mut!(w.entry) as u64;
    w.init_work(0xDEAD_BEEF);
    assert_eq!(
        w.data.load(core::sync::atomic::Ordering::Relaxed),
        WORK_DATA_INIT
    );
    assert_eq!(w.entry.get_mut().next, entry_addr);
    assert_eq!(w.entry.get_mut().prev, entry_addr);
    assert_eq!(w.func, 0xDEAD_BEEF);
    // The nested address identity (the INIT_LIST_HEAD leg stores the
    // ENTRY address, not the Work address).
    assert_eq!(entry_addr, core::ptr::addr_of_mut!(w) as u64 + 8);
}
