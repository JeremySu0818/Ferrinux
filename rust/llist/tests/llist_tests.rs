// SPDX-License-Identifier: GPL-2.0-only
//! M-B.17b-era llist host unit tests — the lockless list operations
//! (design concurrency-slice.md §7). The expected values are
//! HAND-DERIVED from the frozen baseline (v7.3.9 `d88db0afbbce`):
//! include/linux/llist.h:56-62/:71-101/:216-266/:281-310 + lib/llist.c
//! (the del_first/del_first_this/reverse_order).

use llist::{llist_reverse_order, LlistHead, LlistNode};
use core::sync::atomic::Ordering;

/// The small node pool (the static — the explicit elements; the array
/// repeat needs Copy which the atomics lack).
static NODES: [LlistNode; 4] = [
    LlistNode::new(),
    LlistNode::new(),
    LlistNode::new(),
    LlistNode::new(),
];

fn node(i: usize) -> *mut LlistNode {
    &NODES[i] as *const LlistNode as *mut LlistNode
}

/// The large node pool (the heap Vec — the elements' addresses stable).
fn node_pool(n: usize) -> Vec<LlistNode> {
    (0..n).map(|_| LlistNode::new()).collect()
}

#[test]
fn struct_sizes() {
    // llist.h:56-62 — the head/node = 8 bytes each (the pointer).
    assert_eq!(core::mem::size_of::<LlistHead>(), 8);
    assert_eq!(core::mem::size_of::<LlistNode>(), 8);
    assert_eq!(core::mem::offset_of!(LlistHead, first), 0);
    assert_eq!(core::mem::offset_of!(LlistNode, next), 0);
}

#[test]
fn init_and_empty() {
    let head = LlistHead::new();
    assert!(head.is_empty()); // :216-219 — first == NULL.
    head.init(); // :71-74 — first = NULL.
    assert!(head.is_empty());
    // The node self-link (init_llist_node :84-87 — next = node).
    NODES[0].init();
    assert!(!NODES[0].on_list()); // :98-101 — next == node → off-list.
    // On-list: the next != node.
    NODES[0].next.store(0x1234, Ordering::Relaxed);
    assert!(NODES[0].on_list());
}

#[test]
fn add_del_first_lifo() {
    let head = LlistHead::new();
    // add node 0 — the list was empty → true (:244 — !first).
    assert!(unsafe { head.add(node(0)) });
    assert!(!head.is_empty());
    // add node 1 — the list non-empty → false.
    assert!(!unsafe { head.add(node(1)) });
    // The LIFO: del_first pops the front (node 1 — the last added).
    assert_eq!(unsafe { head.del_first() }, node(1));
    // del_first — node 0.
    assert_eq!(unsafe { head.del_first() }, node(0));
    // del_first — NULL (empty).
    assert!(unsafe { head.del_first() }.is_null());
    assert!(head.is_empty());
}

#[test]
fn del_all() {
    let head = LlistHead::new();
    unsafe {
        head.add(node(0));
        head.add(node(1));
        head.add(node(2));
    }
    // del_all (:281-284 — xchg(first, NULL)) — the front (node 2).
    let first = head.del_all();
    assert_eq!(first, node(2));
    assert!(head.is_empty());
    // The chain intact: 2->next = 1, 1->next = 0, 0->next = NULL.
    assert_eq!(unsafe { (*first).next() }, node(1));
    assert_eq!(unsafe { (*node(1)).next() }, node(0));
    assert!(unsafe { (*node(0)).next() }.is_null());
}

#[test]
fn del_first_init_selflink() {
    let head = LlistHead::new();
    unsafe {
        head.add(node(0));
    }
    // del_first_init (:303-310) — the node self-linked after del.
    let n = unsafe { head.del_first_init() };
    assert_eq!(n, node(0));
    assert!(!NODES[0].on_list()); // the self-link (off-list).
}

#[test]
fn del_first_this() {
    let head = LlistHead::new();
    unsafe {
        head.add(node(0));
        head.add(node(1));
    }
    // del_first_this(node 0) — not the front → false (lib/llist.c).
    assert!(!unsafe { head.del_first_this(node(0)) });
    // del_first_this(node 1) — the front → true.
    assert!(unsafe { head.del_first_this(node(1)) });
    assert_eq!(unsafe { head.del_first() }, node(0));
}

#[test]
fn reverse_order() {
    // Build 0->1->2->NULL, reverse → 2->1->0->NULL.
    let head = LlistHead::new();
    unsafe {
        head.add(node(0));
        head.add(node(1));
        head.add(node(2));
    }
    let first = head.del_all();
    assert_eq!(first, node(2));
    let rev = unsafe { llist_reverse_order(first) };
    assert_eq!(rev, node(0));
    assert_eq!(unsafe { (*rev).next() }, node(1));
    assert_eq!(unsafe { (*node(1)).next() }, node(2));
    assert!(unsafe { (*node(2)).next() }.is_null());
}

#[test]
fn concurrent_add() {
    // The llist's lockless ADD: the concurrent producers (the cmpxchg
    // loop :240-243) + the sequential del after. The invariant: the
    // removed == the added (64).
    use core::sync::atomic::AtomicUsize;
    let nodes = node_pool(64);
    let head = LlistHead::new();
    let added = AtomicUsize::new(0);

    std::thread::scope(|s| {
        let p1 = s.spawn(|| {
            for n in nodes.iter().take(32) {
                unsafe { head.add(n as *const _ as *mut _) };
                added.fetch_add(1, Ordering::Relaxed);
            }
        });
        let p2 = s.spawn(|| {
            for n in nodes.iter().skip(32) {
                unsafe { head.add(n as *const _ as *mut _) };
                added.fetch_add(1, Ordering::Relaxed);
            }
        });
        p1.join().unwrap();
        p2.join().unwrap();
    });

    // The sequential del (the lockless del_first — the cmpxchg loop).
    let mut removed = 0usize;
    while !unsafe { head.del_first() }.is_null() {
        removed += 1;
    }
    assert_eq!(removed, added.load(Ordering::Relaxed));
    assert_eq!(removed, 64);
}

#[test]
fn concurrent_del() {
    // The llist's lockless DEL: the pre-fill (the sequential add) +
    // the concurrent consumers (the del_first cmpxchg retry loop).
    // The invariant: the removed == the pre-filled count (32).
    use core::sync::atomic::AtomicUsize;
    let nodes = node_pool(32);
    let head = LlistHead::new();
    for n in nodes.iter() {
        unsafe { head.add(n as *const _ as *mut _) };
    }
    let removed = AtomicUsize::new(0);

    std::thread::scope(|s| {
        let c1 = s.spawn(|| {
            while !unsafe { head.del_first() }.is_null() {
                removed.fetch_add(1, Ordering::Relaxed);
            }
        });
        let c2 = s.spawn(|| {
            while !unsafe { head.del_first() }.is_null() {
                removed.fetch_add(1, Ordering::Relaxed);
            }
        });
        c1.join().unwrap();
        c2.join().unwrap();
    });

    assert_eq!(removed.load(Ordering::Relaxed), 32);
    assert!(head.is_empty());
}
