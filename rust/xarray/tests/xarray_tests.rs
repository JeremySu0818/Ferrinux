//! M-B.17b-era xarray foundation host unit tests — the entry encoding,
//! the struct models, and the init (design concurrency-slice.md §7).
//!
//! The expected values are HAND-DERIVED from the frozen baseline
//! (v7.3.9 `d88db0afbbce`): include/linux/xarray.h:60-229/:300-305/
//! :382-412/:1153-1184/:1256-1297 + lib/xarray.c:145-251.

use xarray::*;

#[test]
fn xarray_struct_size() {
    // xarray.h:300-305 — xa_lock (4) + xa_flags (4) + xa_head (8) = 16.
    assert_eq!(core::mem::size_of::<XArray>(), 16);
    assert_eq!(core::mem::align_of::<XArray>(), 8);
    assert_eq!(core::mem::offset_of!(XArray, xa_lock), 0);
    assert_eq!(core::mem::offset_of!(XArray, xa_flags), 4);
    assert_eq!(core::mem::offset_of!(XArray, xa_head), 8);
}

#[test]
fn xanode_struct_size() {
    // xarray.h:1168-1184 — 4×u8 + parent(8) + array(8) + union(16) +
    // slots[64](512) + union(24) = 576.
    assert_eq!(core::mem::size_of::<XaNode>(), 576);
    assert_eq!(core::mem::align_of::<XaNode>(), 8);
    assert_eq!(core::mem::offset_of!(XaNode, shift), 0);
    assert_eq!(core::mem::offset_of!(XaNode, offset), 1);
    assert_eq!(core::mem::offset_of!(XaNode, count), 2);
    assert_eq!(core::mem::offset_of!(XaNode, nr_values), 3);
    assert_eq!(core::mem::offset_of!(XaNode, parent), 8);
    assert_eq!(core::mem::offset_of!(XaNode, array), 16);
    assert_eq!(core::mem::offset_of!(XaNode, private_list), 24);
    assert_eq!(core::mem::offset_of!(XaNode, slots), 40);
    assert_eq!(core::mem::offset_of!(XaNode, tags), 552);
    // The slot count = XA_CHUNK_SIZE.
    assert_eq!(XA_CHUNK_SIZE, 64);
    assert_eq!(XA_CHUNK_MASK, 63);
}

#[test]
fn value_encoding() {
    // xarray.h:60-86 — value = (v<<1)|1.
    assert_eq!(xa_mk_value(0), 1);
    assert_eq!(xa_mk_value(5), 11); // (5<<1)|1 = 11.
    assert_eq!(xa_mk_value(1u64 << 62), (1u64 << 63) | 1);
    assert_eq!(xa_to_value(11), 5);
    assert_eq!(xa_to_value(1), 0);
    assert!(xa_is_value(11));
    assert!(xa_is_value(1));
    assert!(!xa_is_value(10)); // even → not a value.
    assert!(!xa_is_value(0));
}

#[test]
fn internal_encoding() {
    // xarray.h:149-176 — internal = (v<<2)|2.
    assert_eq!(xa_mk_internal(0), 2);
    assert_eq!(xa_mk_internal(3), 14); // (3<<2)|2 = 14.
    assert_eq!(xa_to_internal(14), 3);
    assert!(xa_is_internal(14));
    assert!(xa_is_internal(2));
    assert!(!xa_is_internal(12)); // (12&3)=0.
    assert!(!xa_is_internal(11)); // (11&3)=3 (value).
}

#[test]
fn zero_and_retry() {
    // xarray.h:178/:1297 — XA_ZERO_ENTRY = mk_internal(257) = 1030;
    // XA_RETRY_ENTRY = mk_internal(256) = 1026.
    assert_eq!(XA_ZERO_ENTRY, 1030);
    assert_eq!(XA_RETRY_ENTRY, 1026);
    assert!(xa_is_zero(1030));
    assert!(!xa_is_zero(1026));
    assert!(!xa_is_zero(0));
    // Both are internal (the low bits = 2).
    assert!(xa_is_internal(XA_ZERO_ENTRY));
    assert!(xa_is_internal(XA_RETRY_ENTRY));
}

#[test]
fn node_encoding() {
    // xarray.h:1256-1271 — node = ptr|2; is_node = internal && >4096.
    let node_addr: u64 = 8192; // 8-aligned (the node struct align).
    assert_eq!(xa_mk_node(node_addr), 8194);
    assert_eq!(xa_to_node(8194), node_addr);
    assert!(xa_is_node(8194));
    // A small internal tag (sibling/zero/retry) is NOT a node
    // (internal but <= 4096).
    assert!(!xa_is_node(14)); // sibling.
    assert!(!xa_is_node(1030)); // zero.
    assert!(!xa_is_node(1026)); // retry.
    // The threshold: 4098 is internal (4098&3=2) AND > 4096 → a node.
    assert!(xa_is_node(4098));
    // 4096 is not internal ((4096&3)=0) → not a node.
    assert!(!xa_is_node(4096));
}

#[test]
fn sibling_encoding() {
    // xarray.h:1274-1295 — sibling = mk_internal(offset); is_sibling
    // = internal && < mk_internal(XA_CHUNK_SIZE-1) = mk_internal(63).
    assert_eq!(xa_mk_sibling(5), 22); // (5<<2)|2 = 22.
    assert_eq!(xa_to_sibling(22), 5);
    assert!(xa_is_sibling(22));
    assert!(xa_is_sibling(xa_mk_sibling(0))); // mk_sibling(0) = 2.
    // The boundary: mk_sibling(63) = 254 is NOT a sibling (== bound).
    assert_eq!(xa_mk_sibling(63), 254);
    assert!(!xa_is_sibling(254));
    // A node (large internal) is not a sibling.
    assert!(!xa_is_sibling(8194));
}

#[test]
fn pointer_tagging() {
    // xarray.h:101-134 — tag_pointer/untag_pointer/pointer_tag.
    assert_eq!(xa_tag_pointer(0x1000, 3), 0x1003);
    assert_eq!(xa_untag_pointer(0x1003), 0x1000);
    assert_eq!(xa_pointer_tag(0x1003), 3);
    assert_eq!(xa_pointer_tag(0x1000), 0);
}

#[test]
fn error_encoding() {
    // xarray.h:205-229 — is_err = internal && >= mk_internal(-MAX_ERRNO);
    // err = (long)entry >> 2 (arithmetic).
    // -MAX_ERRNO = -4095; mk_internal(-4095) = 0xFFFFFFFFFFFFC006.
    let err_bound = xa_mk_internal(MAX_ERRNO.wrapping_neg());
    assert_eq!(err_bound, 0xFFFFFFFFFFFFC006);
    // -ENOMEM = -12 → mk_internal(-12) = 0xFFFFFFFFFFFFFFD2.
    let enomem = xa_mk_internal((-12i64) as u64);
    assert_eq!(enomem, 0xFFFFFFFFFFFFFFD2);
    assert!(xa_is_err(enomem));
    assert_eq!(xa_err(enomem), -12);
    // A non-error internal (sibling) is not an err.
    assert!(!xa_is_err(22));
    assert_eq!(xa_err(22), 0);
    // A node is not an err.
    assert!(!xa_is_err(8194));
    // The bound itself is an err.
    assert!(xa_is_err(err_bound));
    assert_eq!(xa_err(err_bound), -4095);
}

#[test]
fn init_and_empty() {
    // xarray.h:382-412 — xa_init/xa_init_flags/xa_empty.
    let xa = XArray::new();
    assert!(xa.is_empty()); // :409-412 — head == NULL.
    xa.init(); // :397-400 — flags 0, head NULL.
    assert!(xa.is_empty());
    assert_eq!(xa.xa_flags.load(core::sync::atomic::Ordering::Relaxed), 0);
    xa.init_flags(XA_FLAGS_TRACK_FREE);
    assert_eq!(
        xa.xa_flags.load(core::sync::atomic::Ordering::Relaxed),
        XA_FLAGS_TRACK_FREE
    );
    assert!(xa.is_empty()); // head still NULL.
    // A non-empty head.
    xa.xa_head
        .store(xa_mk_value(42), core::sync::atomic::Ordering::Relaxed);
    assert!(!xa.is_empty());
}

#[test]
fn rcu_helpers() {
    // rcupdate.h:567-576 — rcu_assign_pointer = release store;
    // rcu_dereference = relaxed load.
    let slot = core::sync::atomic::AtomicU64::new(0);
    rcu_assign_pointer(&slot, 0x1234);
    assert_eq!(rcu_dereference(&slot), 0x1234);
    assert_eq!(rcu_dereference_protected(&slot), 0x1234);
    // The store is visible (release → relaxed load on the same thread).
    rcu_assign_pointer(&slot, 0);
    assert_eq!(rcu_dereference(&slot), 0);
}
