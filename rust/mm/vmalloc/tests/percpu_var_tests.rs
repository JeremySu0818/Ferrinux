// SPDX-License-Identifier: GPL-2.0-only
//! M-B.18f.2 — the first per-cpu variable layout pins (design
//! docs/design/percpu-slice.md §7.3 f.2). The expected values are
//! HAND-DERIVED from the frozen baseline (v7.3.9 `d88db0afbbce`):
//! `struct vmap_block_queue` (mm/vmalloc.c:2609-2619) +
//! `struct vfree_deferred` (mm/vmalloc.c:89-93) + the field types
//! (include/linux/xarray.h:300-305, include/linux/llist.h:56-58,
//! include/linux/workqueue_types.h:16-23,
//! include/asm-generic/qspinlock_types.h:14-44; defconfig
//! CONFIG_DEBUG_SPINLOCK/CONFIG_DEBUG_LOCK_ALLOC unset — :5310/:5314,
//! CONFIG_PROVE_LOCKING/CONFIG_LOCK_STAT unset — :5307/:5308 →
//! work_struct has no lockdep_map).

use vmalloc::{VfreeDeferred, VmapBlockQueue};

/// vmap_block_queue: spinlock_t 4 + pad 4 + list_head 16 + xarray 16 =
/// 40 bytes; the xarray = xa_lock 4 + xa_flags 4 + xa_head 8.
#[test]
fn vmap_block_queue_layout() {
    assert_eq!(core::mem::size_of::<VmapBlockQueue>(), 40);
    assert_eq!(core::mem::align_of::<VmapBlockQueue>(), 8);
    assert_eq!(core::mem::offset_of!(VmapBlockQueue, lock), 0);
    assert_eq!(core::mem::offset_of!(VmapBlockQueue, free), 8);
    assert_eq!(core::mem::offset_of!(VmapBlockQueue, vmap_blocks), 24);
    // The embedded primitive layouts (M-B.18f.4b): the xarray =
    // xa_lock 4 + xa_flags 4 + xa_head 8 relative to vmap_blocks.
    assert_eq!(core::mem::size_of::<xarray::XArray>(), 16);
    assert_eq!(core::mem::offset_of!(xarray::XArray, xa_lock), 0);
    assert_eq!(core::mem::offset_of!(xarray::XArray, xa_flags), 4);
    assert_eq!(core::mem::offset_of!(xarray::XArray, xa_head), 8);
}

/// vfree_deferred: llist_head 8 + work_struct 32 = 40 bytes;
/// work_struct = data 8 + entry 16 + func 8.
#[test]
fn vfree_deferred_layout() {
    assert_eq!(core::mem::size_of::<VfreeDeferred>(), 40);
    assert_eq!(core::mem::align_of::<VfreeDeferred>(), 8);
    assert_eq!(core::mem::offset_of!(VfreeDeferred, list), 0);
    assert_eq!(core::mem::offset_of!(VfreeDeferred, wq), 8);
    // The embedded work_struct layout (M-B.18f.4b).
    assert_eq!(core::mem::size_of::<workqueue::Work>(), 32);
    assert_eq!(core::mem::offset_of!(workqueue::Work, data), 0);
    assert_eq!(core::mem::offset_of!(workqueue::Work, entry), 8);
    assert_eq!(core::mem::offset_of!(workqueue::Work, func), 24);
}

/// The zero state (the C's empty DEFINE_PER_CPU initializer — the
/// template image bytes are all zero).
#[test]
fn zero_init_state() {
    let q = VmapBlockQueue::new();
    assert_eq!(q.lock.read(), 0);
    assert_eq!((q.free.next, q.free.prev), (0, 0));
    assert_eq!(q.vmap_blocks.xa_lock.read(), 0);
    assert_eq!(
        (
            q.vmap_blocks
                .xa_flags
                .load(core::sync::atomic::Ordering::Relaxed),
            q.vmap_blocks
                .xa_head
                .load(core::sync::atomic::Ordering::Relaxed)
        ),
        (0, 0)
    );
    let mut d = VfreeDeferred::new();
    assert_eq!(
        (
            d.list.first.load(core::sync::atomic::Ordering::Relaxed),
            d.wq.data.load(core::sync::atomic::Ordering::Relaxed),
            d.wq.entry.get_mut().next,
            d.wq.entry.get_mut().prev,
            d.wq.func
        ),
        (0, 0, 0, 0, 0)
    );
}
/// M-B.18f.4b/c: the vbq loop body (vmalloc.c:5546-5552) over ONE
/// zeroed instance — the exact five-store sequence, with the
/// hand-derived expected values: spin val 0 (:5547); free.next =
/// free.prev = the free-field address (:5548, INIT_LIST_HEAD — the
/// list self-link points at the EMBEDDED list_head, vmalloc.c:2611
/// offset 8); list.first 0 (:5550, init_llist_head); wq.data =
/// WORK_STRUCT_NO_POOL = 0xFFFFFE00000 + entry self-link at offset
/// 8+8 = 16 + the func store (:5551, INIT_WORK); xa 0/0 (:5552,
/// xa_init = xa_init_flags 0). The payload's mb18f4_vbq_init runs
/// this per possible cpu over the embed-chunk instances + the boot
/// verification pass re-reads the same fields.
#[test]
fn vbq_loop_body_stores() {
    let mut q = VmapBlockQueue::new();
    let mut d = VfreeDeferred::new();
    // The C order (vmalloc.c:5546-5552).
    q.lock.spin_lock_init();
    q.free.init();
    d.list.init();
    d.wq.init_work(0xCAFE_F00D);
    q.vmap_blocks.init();

    let free_addr = core::ptr::addr_of_mut!(q.free) as u64;
    assert_eq!(q.lock.read(), 0);
    assert_eq!((q.free.next, q.free.prev), (free_addr, free_addr));
    assert_eq!(d.list.first.load(core::sync::atomic::Ordering::Relaxed), 0);
    assert_eq!(
        d.wq.data.load(core::sync::atomic::Ordering::Relaxed),
        workqueue::WORK_DATA_INIT
    );
    let entry_addr = core::ptr::addr_of_mut!(d.wq.entry) as u64;
    assert_eq!(
        (d.wq.entry.get_mut().next, d.wq.entry.get_mut().prev),
        (entry_addr, entry_addr)
    );
    assert_eq!(d.wq.func, 0xCAFE_F00D);
    assert_eq!(q.vmap_blocks.xa_lock.read(), 0);
    assert_eq!(
        (
            q.vmap_blocks
                .xa_flags
                .load(core::sync::atomic::Ordering::Relaxed),
            q.vmap_blocks
                .xa_head
                .load(core::sync::atomic::Ordering::Relaxed)
        ),
        (0, 0)
    );
    // The embedded-field address identity (the C's &vbq->free /
    // &p->wq.entry — struct offsets 8 / 8+8).
    assert_eq!(free_addr, core::ptr::addr_of_mut!(q) as u64 + 8);
    assert_eq!(entry_addr, core::ptr::addr_of_mut!(d) as u64 + 8 + 8);
}
