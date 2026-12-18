// SPDX-License-Identifier: GPL-2.0-only
//! M-B.17b increment 2a — the qnode models + the tail arithmetic pins
//! (design concurrency-slice.md §7). The expected values are
//! HAND-DERIVED from the frozen baseline (v7.3.9 `d88db0afbbce`):
//! `struct mcs_spinlock` (include/asm-generic/mcs_spinlock.h:4-8),
//! `struct qnode` (kernel/locking/qspinlock.h:40-45 —
//! CONFIG_PARAVIRT_SPINLOCKS unset), `_Q_MAX_NODES` (qspinlock.h:16),
//! `encode_tail`/`decode_tail`/`grab_mcs_node` (qspinlock.h:52-75),
//! the _Q_TAIL_* constants (include/asm-generic/qspinlock_types.h:
//! 46-92 — the crate's existing layout).

use spinlock::{
    decode_tail, encode_tail, grab_mcs_node, McsSpinlock, QNode, _Q_MAX_NODES,
};

#[test]
fn mcs_spinlock_layout() {
    // next (ptr 8) + locked (int 4) + count (int 4) = 16 (mcs_spinlock.h:4-8).
    assert_eq!(core::mem::size_of::<McsSpinlock>(), 16);
    assert_eq!(core::mem::offset_of!(McsSpinlock, next), 0);
    assert_eq!(core::mem::offset_of!(McsSpinlock, locked), 8);
    assert_eq!(core::mem::offset_of!(McsSpinlock, count), 12);
}

#[test]
fn qnode_layout() {
    // mcs only (PARAVIRT_SPINLOCKS unset — qspinlock.h:40-45) = 16.
    assert_eq!(core::mem::size_of::<QNode>(), 16);
    assert_eq!(core::mem::offset_of!(QNode, mcs), 0);
    assert_eq!(_Q_MAX_NODES, 4); // qspinlock.h:16.
}

#[test]
fn encode_tail_values() {
    // (cpu + 1) << 18 | idx << 16 (qspinlock.h:56-57).
    assert_eq!(encode_tail(0, 0), 0x4_0000); // 1 << 18.
    assert_eq!(encode_tail(0, 3), 0x4_0000 | 0x3_0000); // 1 << 18 | 3 << 16.
    assert_eq!(encode_tail(2, 1), 0xC_0000 | 0x1_0000); // 3 << 18 | 1 << 16.
    assert_eq!(encode_tail(3, 3), 0x10_0000 | 0x3_0000); // 4 << 18 | 3 << 16.
}

#[test]
fn decode_tail_round_trip() {
    // The idx extraction (qspinlock.h:66) + the pointer arithmetic
    // (per_cpu_ptr(&qnodes[idx].mcs, cpu) — the per_cpu_off encodes
    // the cpu).
    let base = 0x1000 as *const QNode;
    let per_cpu_off = 0x20_0000u64; // a sample per-cpu offset.
    // idx = 1 (encode_tail(2, 1) = 0xD0000).
    let tail = encode_tail(2, 1);
    let p = decode_tail(tail, base, per_cpu_off);
    assert_eq!(p as u64, 0x1000 + 16 + per_cpu_off);
    // idx = 3.
    let tail = encode_tail(0, 3);
    let p = decode_tail(tail, base, per_cpu_off);
    assert_eq!(p as u64, 0x1000 + 3 * 16 + per_cpu_off);
    // idx = 0.
    let tail = encode_tail(3, 0);
    let p = decode_tail(tail, base, per_cpu_off);
    assert_eq!(p as u64, 0x1000 + per_cpu_off);
}

#[test]
fn grab_mcs_node_offsets() {
    // &((struct qnode *)base + idx)->mcs — base + idx * 16 (the qnode
    // = 16 bytes — mcs only).
    let base = 0x1000 as *const McsSpinlock;
    assert_eq!(grab_mcs_node(base, 0) as u64, 0x1000);
    assert_eq!(grab_mcs_node(base, 1) as u64, 0x1010);
    assert_eq!(grab_mcs_node(base, 3) as u64, 0x1030);
}