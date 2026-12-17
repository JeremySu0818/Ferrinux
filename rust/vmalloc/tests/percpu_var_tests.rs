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
    assert_eq!(core::mem::offset_of!(VmapBlockQueue, free_next), 8);
    assert_eq!(core::mem::offset_of!(VmapBlockQueue, free_prev), 16);
    assert_eq!(core::mem::offset_of!(VmapBlockQueue, xa_lock), 24);
    assert_eq!(core::mem::offset_of!(VmapBlockQueue, xa_flags), 28);
    assert_eq!(core::mem::offset_of!(VmapBlockQueue, xa_head), 32);
}

/// vfree_deferred: llist_head 8 + work_struct 32 = 40 bytes;
/// work_struct = data 8 + entry 16 + func 8.
#[test]
fn vfree_deferred_layout() {
    assert_eq!(core::mem::size_of::<VfreeDeferred>(), 40);
    assert_eq!(core::mem::align_of::<VfreeDeferred>(), 8);
    assert_eq!(core::mem::offset_of!(VfreeDeferred, list_first), 0);
    assert_eq!(core::mem::offset_of!(VfreeDeferred, wq_data), 8);
    assert_eq!(core::mem::offset_of!(VfreeDeferred, wq_entry_next), 16);
    assert_eq!(core::mem::offset_of!(VfreeDeferred, wq_entry_prev), 24);
    assert_eq!(core::mem::offset_of!(VfreeDeferred, wq_func), 32);
}

/// The zero state (the C's empty DEFINE_PER_CPU initializer — the
/// template image bytes are all zero).
#[test]
fn zero_init_state() {
    let q = VmapBlockQueue::new();
    assert_eq!(q.lock.read(), 0);
    assert_eq!((q.free_next, q.free_prev), (0, 0));
    assert_eq!(q.xa_lock.read(), 0);
    assert_eq!((q.xa_flags, q.xa_head), (0, 0));
    let d = VfreeDeferred::new();
    assert_eq!(
        (
            d.list_first,
            d.wq_data,
            d.wq_entry_next,
            d.wq_entry_prev,
            d.wq_func
        ),
        (0, 0, 0, 0, 0)
    );
}