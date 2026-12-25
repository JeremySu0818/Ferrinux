// SPDX-License-Identifier: GPL-2.0-only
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

// ---------------------------------------------------------------------------
// x.2 — the xas traversal tests. The trees are HAND-DERIVED from the
// frozen baseline (lib/xarray.c:145-251 + include/linux/xarray.h:
// 1354-1632). The nodes are stack-allocated (the addresses stable,
// 8-aligned).
// ---------------------------------------------------------------------------

use core::sync::atomic::Ordering;

#[test]
fn xastate_struct_size() {
    // xarray.h:1354-1365 — xa(8) + xa_index(8) + 4×u8 + xa_node(8) +
    // xa_alloc(8) + xa_update(8) + xa_lru(8) = 56.
    assert_eq!(core::mem::size_of::<XaState>(), 56);
    assert_eq!(core::mem::align_of::<XaState>(), 8);
    assert_eq!(core::mem::offset_of!(XaState, xa), 0);
    assert_eq!(core::mem::offset_of!(XaState, xa_index), 8);
    assert_eq!(core::mem::offset_of!(XaState, xa_shift), 16);
    assert_eq!(core::mem::offset_of!(XaState, xa_sibs), 17);
    assert_eq!(core::mem::offset_of!(XaState, xa_offset), 18);
    assert_eq!(core::mem::offset_of!(XaState, xa_node), 24);
    assert_eq!(core::mem::offset_of!(XaState, xa_alloc), 32);
    assert_eq!(core::mem::offset_of!(XaState, xa_update), 40);
    assert_eq!(core::mem::offset_of!(XaState, xa_lru), 48);
    // XA_STATE: xa_node = XAS_RESTART.
    let xa = XArray::new();
    let xas = XaState::new(&xa, 7);
    assert_eq!(xas.xa_index, 7);
    assert_eq!(xas.xa_shift, 0);
    assert_eq!(xas.xa_sibs, 0);
    assert_eq!(xas.xa_node, XAS_RESTART);
    // XA_STATE_ORDER(index 5, order 8): index = (5>>8)<<8 = 0;
    // shift = 8 - (8%6) = 6; sibs = (1<<(8%6))-1 = (1<<2)-1 = 3.
    let xaso = XaState::new_order(&xa, 5, 8);
    assert_eq!(xaso.xa_index, 0);
    assert_eq!(xaso.xa_shift, 6);
    assert_eq!(xaso.xa_sibs, 3);
}

#[test]
fn traversal_single_entry() {
    // xarray.c:182-251 — a single entry in xa_head (no node).
    let xa = XArray::new();
    xa.xa_head.store(xa_mk_value(42), Ordering::Relaxed);
    // index 0 → the head entry.
    let mut xas = XaState::new(&xa, 0);
    assert_eq!(unsafe { xas.load() }, xa_mk_value(42));
    // index != 0 with a non-node head → bounds (NULL).
    let mut xas = XaState::new(&xa, 5);
    assert_eq!(unsafe { xas.load() }, 0);
    assert_eq!(xas.xa_node, XAS_BOUNDS);
}

#[test]
fn traversal_empty() {
    // xarray.c:182-203 — an empty xarray (head NULL).
    let xa = XArray::new();
    let mut xas = XaState::new(&xa, 0);
    assert_eq!(unsafe { xas.load() }, 0);
    // index != 0 → bounds.
    let mut xas = XaState::new(&xa, 3);
    assert_eq!(unsafe { xas.load() }, 0);
    assert_eq!(xas.xa_node, XAS_BOUNDS);
}

#[test]
fn traversal_two_level() {
    // xarray.c:204-251 — root (shift 6, slot 0 → leaf), leaf (shift 0,
    // slot 5 → value 99). Lookup index 5 → root slot 0 → leaf → value.
    let mut root = XaNode::new();
    let mut leaf = XaNode::new();
    let root_addr = &root as *const XaNode as u64;
    let leaf_addr = &leaf as *const XaNode as u64;
    root.shift = 6;
    root.slots[0].store(xa_mk_node(leaf_addr), Ordering::Relaxed);
    leaf.shift = 0;
    leaf.slots[5].store(xa_mk_value(99), Ordering::Relaxed);
    let xa = XArray::new();
    xa.xa_head.store(xa_mk_node(root_addr), Ordering::Relaxed);
    // index 5 → (5>>6)=0 → root slot 0 → leaf → (5>>0)=5 → value 99.
    let mut xas = XaState::new(&xa, 5);
    assert_eq!(unsafe { xas.load() }, xa_mk_value(99));
    // index 100 → (100>>6)=1 → root slot 1 (empty) → NULL.
    let mut xas = XaState::new(&xa, 100);
    assert_eq!(unsafe { xas.load() }, 0);
}

#[test]
fn traversal_sibling() {
    // xarray.c:211-217 — a sibling entry (root slot 0 = sibling(3),
    // slot 3 = value 77). The descend follows the sibling.
    let mut root = XaNode::new();
    let root_addr = &root as *const XaNode as u64;
    root.shift = 6;
    root.slots[0].store(xa_mk_sibling(3), Ordering::Relaxed);
    root.slots[3].store(xa_mk_value(77), Ordering::Relaxed);
    let xa = XArray::new();
    xa.xa_head.store(xa_mk_node(root_addr), Ordering::Relaxed);
    let mut xas = XaState::new(&xa, 5);
    assert_eq!(unsafe { xas.load() }, xa_mk_value(77));
    assert_eq!(xas.xa_offset, 3); // the sibling offset.
}

#[test]
fn xas_helpers() {
    // xarray.h:1435-1540 — the xas state helpers.
    let xa = XArray::new();
    let mut xas = XaState::new(&xa, 0);
    // Initial: xa_node = XAS_RESTART (invalid, not an error).
    assert!(xas.invalid());
    assert!(!xas.valid());
    assert_eq!(xas.error(), 0);
    // set_err → the error is encoded (XA_ERROR = xa_mk_internal).
    xas.set_err(-12);
    assert_eq!(xas.error(), -12);
    assert!(xas.invalid()); // (XA_ERROR & 3) == 2.
                            // reset → XAS_RESTART.
    xas.reset();
    assert_eq!(xas.xa_node, XAS_RESTART);
    // retry: zero → true; retry → reset + true; else false.
    assert!(xas.retry(XA_ZERO_ENTRY));
    assert!(xas.retry(XA_RETRY_ENTRY));
    assert_eq!(xas.xa_node, XAS_RESTART); // reset by the retry.
    assert!(!xas.retry(0));
    assert!(!xas.retry(xa_mk_value(5)));
}

#[test]
fn traversal_free_functions() {
    // xarray.c:145-148/:440-443 + xarray.h:1222-1228/:1305-1308.
    let mut node = XaNode::new();
    node.shift = 6;
    node.slots[3].store(xa_mk_value(7), Ordering::Relaxed);
    let node_addr = &node as *const XaNode as u64;
    // get_offset: (index >> shift) & MASK.
    assert_eq!(unsafe { get_offset(5, node_addr) }, 0); // (5>>6)&63 = 0.
    assert_eq!(unsafe { get_offset(70, node_addr) }, 1); // (70>>6)&63 = 1.
                                                         // xa_entry_at: the slot read.
    assert_eq!(unsafe { xa_entry_at(node_addr, 3) }, xa_mk_value(7));
    // xa_zero_to_null.
    assert_eq!(xa_zero_to_null(XA_ZERO_ENTRY), 0);
    assert_eq!(xa_zero_to_null(xa_mk_value(5)), xa_mk_value(5));
    // xa_is_retry.
    assert!(xa_is_retry(XA_RETRY_ENTRY));
    assert!(!xa_is_retry(0));
    assert!(!xa_is_retry(xa_mk_value(5)));
}

// ---------------------------------------------------------------------------
// x.3 — the read-path API tests (xa_load + xas_find). HAND-DERIVED
// from the frozen baseline (lib/xarray.c:1396-1444/:1617-1630 +
// include/linux/xarray.h:1240-1245/:1488-1491).
// ---------------------------------------------------------------------------

static READER: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn xa_load_wrapper() {
    let _guard = READER.lock().unwrap();
    // xarray.c:1617-1630 — xa_load (the read-path wrapper).
    let xa = XArray::new();
    xa.xa_head.store(xa_mk_value(42), Ordering::Relaxed);
    // index 0 → the head entry.
    assert_eq!(unsafe { xa_load(&xa, 0) }, xa_mk_value(42));
    // index != 0 with a non-node head → bounds → NULL.
    assert_eq!(unsafe { xa_load(&xa, 5) }, 0);
    // empty → NULL.
    let xa2 = XArray::new();
    assert_eq!(unsafe { xa_load(&xa2, 0) }, 0);
}

#[test]
fn xas_find_first() {
    // xarray.c:1396-1444 — xas_find scans for the first present entry.
    // root (shift 6, slot 0 → leaf), leaf (shift 0, slot 3 → value 50).
    let mut root = XaNode::new();
    let mut leaf = XaNode::new();
    let root_addr = &root as *const XaNode as u64;
    let leaf_addr = &leaf as *const XaNode as u64;
    root.shift = 6;
    root.slots[0].store(xa_mk_node(leaf_addr), Ordering::Relaxed);
    leaf.shift = 0;
    leaf.slots[3].store(xa_mk_value(50), Ordering::Relaxed);
    let xa = XArray::new();
    xa.xa_head.store(xa_mk_node(root_addr), Ordering::Relaxed);
    // find from index 0 → the first present (leaf slot 3 = value 50).
    let mut xas = XaState::new(&xa, 0);
    assert_eq!(unsafe { xas.find(u64::MAX) }, xa_mk_value(50));
}

#[test]
fn xas_find_empty() {
    // xarray.c:1396-1444 — an empty xarray (head NULL): the XAS_RESTART
    // branch loads NULL, xas_not_node(0) → return NULL (xa_node stays 0).
    let xa = XArray::new();
    let mut xas = XaState::new(&xa, 0);
    assert_eq!(unsafe { xas.find(u64::MAX) }, 0);
    assert_eq!(xas.xa_node, 0);
}

#[test]
fn xas_find_bounds() {
    // xarray.c:1402-1403 — xa_index > max → set_bounds (NULL).
    let xa = XArray::new();
    xa.xa_head.store(xa_mk_value(42), Ordering::Relaxed);
    let mut xas = XaState::new(&xa, 5); // index 5.
    assert_eq!(unsafe { xas.find(0) }, 0); // 5 > 0 → bounds.
    assert_eq!(xas.xa_node, XAS_BOUNDS);
    // The error state → NULL (xarray.c:1400-1401).
    let mut xas = XaState::new(&xa, 0);
    xas.set_err(-12);
    assert_eq!(unsafe { xas.find(u64::MAX) }, 0);
}

#[test]
fn xas_find_helpers() {
    let _guard = READER.lock().unwrap();
    // xarray.h:1240-1245 (xa_parent) + :1488-1491 (xas_not_node).
    let node = XaNode::new();
    let parent = XaNode::new();
    let node_addr = &node as *const XaNode as u64;
    let parent_addr = &parent as *const XaNode as u64;
    node.parent.store(parent_addr, Ordering::Relaxed); // raw node ptr.
    assert_eq!(unsafe { xa_parent(node_addr) }, parent_addr);
    // xas_not_node: a special tag or NULL → true; a real node → false.
    assert!(xas_not_node(0));
    assert!(xas_not_node(XAS_BOUNDS));
    assert!(xas_not_node(XAS_RESTART));
    assert!(!xas_not_node(node_addr)); // 8-aligned → &3 == 0.

    rcu_read_lock();
    rcu_read_unlock();
}
