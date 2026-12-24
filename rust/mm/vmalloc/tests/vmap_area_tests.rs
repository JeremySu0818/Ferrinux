// SPDX-License-Identifier: GPL-2.0-only
//! M-B.20e pins — the vmap_area wrapper family (VM1-VM9; design
//! rbtree-slice.md §5/§7). The expected structures HAND-DERIVED from
//! the frozen C first (vmalloc.c:1198-1243 find_va_links / :1245-1261
//! get_va_next_sibling / :1263-1301 __link_va / :1319-1333 __unlink_va /
//! :1458-1540 __merge_or_add / :1401-1414 propagate_from / :5407-5447
//! vmap_init_free_space; the list semantics list.h:165-193/:331-335).
//!
//! The list order derivation: list_add inserts the new va BEFORE the
//! computed future-prev head → the list ends up ASCENDING by va_start
//! ("Address-sort this list" :1299). The coalescing: forward = the
//! upper neighbor (next->va_start == va->va_end); backward = the lower
//! neighbor (next->prev->va_end == va->va_start); both = the lower
//! absorbs everything (the upper unlinked+freed, the fresh freed).

use rbtree::{NODE_NONE, RB_BLACK, RB_RED};
use vmalloc::{VaLinks, VmapAreaState, LIST_HEAD};

const CAP: usize = 32;
type S = VmapAreaState<CAP>;

/// The list walk (head→tail — the pub fields; fail-loud cycle guard).
fn walk(s: &S) -> Vec<u32> {
    let mut out = Vec::new();
    let mut cur = s.head.next;
    while cur != LIST_HEAD {
        out.push(cur);
        assert!(out.len() <= CAP, "the list cycle (fail-loud)");
        cur = s.areas[cur as usize].list_next;
    }
    out
}

// ---------------------------------------------------------------------------
// VM1: find_va_links — the empty root (:1208-1211), the range-comparison
// placement (:1229-1232 — va_end <= tmp->va_start → left; va_start >=
// tmp->va_end → right), the boundaries (adjacency → the slot, NOT the
// overlap), the overlap (:1233-1238).
// ---------------------------------------------------------------------------

#[test]
fn vm1_find_va_links() {
    let mut s = S::new();
    assert_eq!(
        s.find_va_links(0, NODE_NONE),
        VaLinks::Root,
        "the empty root"
    );
    let a = s.alloc_va(10, 20);
    s.insert_vmap_area_augment(a, NODE_NONE);
    let b = s.alloc_va(5, 8);
    assert_eq!(
        s.find_va_links(b, NODE_NONE),
        VaLinks::Slot(a, true),
        "8 <= 10 → left"
    );
    let c = s.alloc_va(25, 30);
    assert_eq!(
        s.find_va_links(c, NODE_NONE),
        VaLinks::Slot(a, false),
        "25 >= 20 → right"
    );
    let d = s.alloc_va(12, 15);
    assert_eq!(
        s.find_va_links(d, NODE_NONE),
        VaLinks::Overlap,
        "the overlap"
    );
    // The boundaries: [20,25] vs [10,20] — va_start 20 >= va_end 20 →
    // right (adjacency is NOT the overlap); [5,10] — va_end 10 <=
    // va_start 10 → left.
    let e = s.alloc_va(20, 25);
    assert_eq!(s.find_va_links(e, NODE_NONE), VaLinks::Slot(a, false));
    let f = s.alloc_va(5, 10);
    assert_eq!(s.find_va_links(f, NODE_NONE), VaLinks::Slot(a, true));
}

// ---------------------------------------------------------------------------
// VM2: get_va_next_sibling — the C NULL ⟺ parent NONE (:1250-1257);
// the left slot → the parent's own list node; the right slot → the
// parent's list->next (:1259-1260).
// ---------------------------------------------------------------------------

#[test]
fn vm2_get_va_next_sibling() {
    let mut s = S::new();
    assert_eq!(s.get_va_next_sibling(NODE_NONE, true), None);
    let a = s.alloc_va(10, 20);
    s.insert_vmap_area_augment(a, NODE_NONE);
    let b = s.alloc_va(25, 30);
    s.insert_vmap_area_augment(b, NODE_NONE); // right of a
    assert_eq!(s.get_va_next_sibling(a, true), Some(a), "the left slot");
    assert_eq!(s.get_va_next_sibling(a, false), Some(b), "the right slot");
    assert_eq!(
        s.get_va_next_sibling(b, false),
        Some(LIST_HEAD),
        "the last → the head sentinel"
    );
}

// ---------------------------------------------------------------------------
// VM3: __link_va + the list order — the head computation (:1272-1276:
// the left slot → the parent's list->prev; the right slot → the parent;
// the root → the caller's head) + the list_add (:1300) → ASCENDING.
// ---------------------------------------------------------------------------

#[test]
fn vm3_link_va_list_order() {
    let mut s = S::new();
    for &(st, en) in &[(10u64, 20u64), (5, 8), (25, 30)] {
        let id = s.alloc_va(st, en);
        s.insert_vmap_area_augment(id, NODE_NONE);
    }
    // ids: 0 = 10-20 (root), 1 = 5-8, 2 = 25-30.
    assert_eq!(walk(&s), vec![1, 0, 2], "the ascending list");
    assert_eq!(s.head.next, 1);
    assert_eq!(s.head.prev, 2);
    assert_eq!((s.areas[1].list_prev, s.areas[1].list_next), (LIST_HEAD, 0));
    assert_eq!((s.areas[0].list_prev, s.areas[0].list_next), (1, 2));
    assert_eq!((s.areas[2].list_prev, s.areas[2].list_next), (0, LIST_HEAD));
    // The tree: root 0; 1 left, 2 right (the BST by va_start).
    assert_eq!(s.tree.root(), 0);
    assert_eq!(s.tree.child(0, true), 1);
    assert_eq!(s.tree.child(0, false), 2);
}

// ---------------------------------------------------------------------------
// VM4: the forward coalescing (:1490-1502) — insert [15,20] into
// [10-12, 20-30]: parent 20-30 (left slot); next = 20-30 (the parent —
// left); forward: 20-30.va_start 20 == va.va_end 20 → merge (20-30 →
// 15-30); backward: next.prev = 10-12; 10-12.va_end 12 == va.va_start
// 15? NO → skip. Result [10-12, 15-30]; the fresh freed (the free
// stack); the scalar mirror synced (30-15 = 15).
// ---------------------------------------------------------------------------

#[test]
fn vm4_forward_coalesce() {
    let mut s = S::new();
    let a = s.alloc_va(10, 12);
    s.insert_vmap_area_augment(a, NODE_NONE);
    let b = s.alloc_va(20, 30);
    s.insert_vmap_area_augment(b, NODE_NONE);
    let c = s.alloc_va(15, 20);
    let r = s.merge_or_add_vmap_area_augment(c).expect("no overlap");
    assert_eq!(r, b, "the merged upper sibling");
    assert_eq!(
        (s.areas[b as usize].va_start, s.areas[b as usize].va_end),
        (15, 30)
    );
    assert_eq!(walk(&s), vec![a, b]);
    assert_eq!(s.store.scalar[b as usize], 15, "the scalar mirror sync");
    // The subtree consistency (the DEBUG-check shape): propagate_from(b)
    // — subtree[b] = 15; subtree[a] = max(2, 15) = 15.
    assert_eq!(s.store.subtree[b as usize], 15);
    assert_eq!(s.store.subtree[a as usize], 15);
    // The fresh c freed → the next alloc pops it (LIFO).
    let d = s.alloc_va(100, 110);
    assert_eq!(d, c, "the LIFO free stack");
}

// ---------------------------------------------------------------------------
// VM5: the backward-only coalescing (:1511-1533) — insert [15,18] into
// [10-15, 20-30]: parent 20-30 (left); next = 20-30; forward: 20 == 18?
// NO; backward: next.prev = 10-15; 10-15.va_end 15 == va.va_start 15 →
// merge (10-15 → 10-18; NO unlink — merged == false). Result
// [10-18, 20-30].
// ---------------------------------------------------------------------------

#[test]
fn vm5_backward_coalesce() {
    let mut s = S::new();
    let a = s.alloc_va(10, 15);
    s.insert_vmap_area_augment(a, NODE_NONE);
    let b = s.alloc_va(20, 30);
    s.insert_vmap_area_augment(b, NODE_NONE);
    let c = s.alloc_va(15, 18);
    let r = s.merge_or_add_vmap_area_augment(c).expect("no overlap");
    assert_eq!(r, a, "the merged lower sibling");
    assert_eq!(
        (s.areas[a as usize].va_start, s.areas[a as usize].va_end),
        (10, 18)
    );
    assert_eq!(walk(&s), vec![a, b]);
    assert_eq!(s.store.scalar[a as usize], 8, "18-10");
    // The tree structure unchanged (the merge = the payload fields only).
    assert_eq!(s.tree.root(), a);
    assert_eq!(s.tree.child(a, false), b);
}

// ---------------------------------------------------------------------------
// VM6: the BOTH-sides coalescing + the __unlink_va path (:1521-1522) —
// insert [20,25] into [5-8, 10-20, 25-30]: find: vs 10-20 → right; vs
// 25-30 → left. parent = 25-30 (left slot); next = 25-30 (the parent).
// Forward: 25 == 25 → merge (25-30 → 20-30); free the fresh. Backward:
// next.prev = 10-20; 10-20.va_end 20 == va.va_start 20 → unlink va
// (= 25-30 — tree + list) → 10-20.va_end = 30 → free 25-30. Result
// [5-8, 10-30]; the unlinked node self-linked + rb-cleared.
// ---------------------------------------------------------------------------

#[test]
fn vm6_both_sides_coalesce() {
    let mut s = S::new();
    let a = s.alloc_va(5, 8);
    s.insert_vmap_area_augment(a, NODE_NONE);
    let b = s.alloc_va(10, 20);
    s.insert_vmap_area_augment(b, NODE_NONE);
    let c = s.alloc_va(25, 30);
    s.insert_vmap_area_augment(c, NODE_NONE);
    let d = s.alloc_va(20, 25);
    let r = s.merge_or_add_vmap_area_augment(d).expect("no overlap");
    assert_eq!(r, b, "the lower sibling absorbed everything");
    assert_eq!(
        (s.areas[b as usize].va_start, s.areas[b as usize].va_end),
        (10, 30)
    );
    assert_eq!(walk(&s), vec![a, b]);
    // The unlinked node c: self-linked (INIT_LIST_HEAD) + rb-cleared
    // (__unlink_va :1331-1332); the fresh d freed.
    assert!(s.tree.is_empty_node(c), "RB_CLEAR_NODE");
    assert_eq!(
        (s.areas[c as usize].list_next, s.areas[c as usize].list_prev),
        (c, c),
        "INIT_LIST_HEAD self-link"
    );
    assert_eq!(s.warn_unlink_empty, 0, "the node was linked");
    // The subtree: propagate_from(b) — subtree[b] = 20 (the write); a
    // is never revisited (b = root) → subtree[a] = 3 (the leaf value).
    assert_eq!(s.store.subtree[b as usize], 20);
    assert_eq!(s.store.subtree[a as usize], 3);
}

// ---------------------------------------------------------------------------
// VM7: vmap_init_free_space (:5407-5447) — the payload's vmlist ≡
// empty → ONE zalloc + the single augmented insert of [1, ULONG_MAX)
// (the final-gap branch :5436-5446 — ULONG_MAX - 1 > 0). The mechanism
// with a busy area: the gap loop (:5420-5434) splits.
// ---------------------------------------------------------------------------

#[test]
fn vm7_vmap_init_free_space() {
    let mut s = S::new();
    s.vmap_init_free_space(&[]);
    assert_eq!(s.cache.used, 1, "the single zalloc");
    let root = s.tree.root();
    assert_eq!(
        (
            s.areas[root as usize].va_start,
            s.areas[root as usize].va_end
        ),
        (1, u64::MAX)
    );
    assert_eq!(s.store.scalar[root as usize], u64::MAX - 1, "va_size");
    assert_eq!(s.store.subtree[root as usize], u64::MAX - 1);
    assert_eq!(s.tree.color(root), RB_BLACK, "the root case");
    assert_eq!(walk(&s), vec![root]);

    // The mechanism with a busy area (the payload passes empty — the
    // parameter lands the full flow): [1, 0x1000) + [0x3000, MAX).
    let mut s2 = S::new();
    s2.vmap_init_free_space(&[(0x1000, 0x2000)]);
    let ids = walk(&s2);
    assert_eq!(ids.len(), 2, "the two gaps");
    assert_eq!(
        (
            s2.areas[ids[0] as usize].va_start,
            s2.areas[ids[0] as usize].va_end
        ),
        (1, 0x1000)
    );
    assert_eq!(
        (
            s2.areas[ids[1] as usize].va_start,
            s2.areas[ids[1] as usize].va_end
        ),
        (0x3000, u64::MAX)
    );
}

// ---------------------------------------------------------------------------
// VM8: the augment consistency + the non-augmented path — the
// insert/merge round with the scalar mirror + the propagate rebuild;
// insert_vmap_area/merge_or_add_vmap_area (augment = false — the store
// untouched, the tree balanced via insert_color/rb_erase).
// ---------------------------------------------------------------------------

#[test]
fn vm8_augment_and_non_augment() {
    // The augmented: [1,5), [5,10), [10,20) — sizes 4/5/10; then the
    // merge [0,1) → backward... [0,1): find: 1 <= 1 → left of [1,5) →
    // Slot(a, true); next = a (the parent — left); forward: a.va_start
    // 1 == va.va_end 1 → merge (a → [0,5)); backward: a.list_prev =
    // LIST_HEAD → skip. propagate_from(a): subtree[a] = max(5, 10) =
    // 10 == stored → STABILIZE.
    let mut s = S::new();
    let a = s.alloc_va(1, 5);
    s.insert_vmap_area_augment(a, NODE_NONE);
    let b = s.alloc_va(5, 10);
    s.insert_vmap_area_augment(b, NODE_NONE);
    let c = s.alloc_va(10, 20);
    s.insert_vmap_area_augment(c, NODE_NONE);
    assert_eq!(s.store.subtree[b as usize], 10, "max(5, 10)");
    assert_eq!(
        s.store.subtree[a as usize], 4,
        "the leaf value (a has no children)"
    );
    let d = s.alloc_va(0, 1);
    let r = s.merge_or_add_vmap_area_augment(d).expect("no overlap");
    assert_eq!(r, a);
    assert_eq!(
        (s.areas[a as usize].va_start, s.areas[a as usize].va_end),
        (0, 5)
    );
    assert_eq!(walk(&s), vec![a, b, c], "the ascending list");
    assert_eq!(
        s.store.subtree[a as usize], 5,
        "the write (4 → 5); b STABILIZES at 10"
    );

    // The non-augmented: the store untouched; the tree balanced.
    let mut s2 = S::new();
    let x = s2.alloc_va(1, 5);
    s2.insert_vmap_area(x);
    let y = s2.alloc_va(5, 10);
    s2.insert_vmap_area(y);
    assert_eq!(s2.store.subtree[x as usize], 0, "the store untouched");
    assert_eq!(s2.tree.root(), x);
    assert_eq!(s2.tree.color(x), RB_BLACK);
    assert_eq!(s2.tree.color(y), RB_RED, "the black-parent break");
    let z = s2.alloc_va(0, 1);
    let r = s2.merge_or_add_vmap_area(z).expect("no overlap");
    assert_eq!(r, x, "the forward merge (non-augmented)");
    assert_eq!(
        (s2.areas[x as usize].va_start, s2.areas[x as usize].va_end),
        (0, 5)
    );
    assert_eq!(s2.store.subtree[x as usize], 0, "the store still untouched");
}

// ---------------------------------------------------------------------------
// VM9: the overlap WARN record + the __unlink_va empty guard — the
// model records the C's WARN outcomes (the control flow faithful).
// ---------------------------------------------------------------------------

#[test]
fn vm9_warn_records() {
    let mut s = S::new();
    let a = s.alloc_va(10, 20);
    s.insert_vmap_area_augment(a, NODE_NONE);
    let o = s.alloc_va(12, 15);
    assert_eq!(
        s.merge_or_add_vmap_area_augment(o),
        None,
        "the overlap → NULL"
    );
    assert_eq!(s.warn_overlap, 1, "the WARN record (:1234)");
    // The insert path: the overlap → skip + the record.
    s.insert_vmap_area_augment(o, NODE_NONE);
    assert_eq!(s.warn_overlap, 2);
    // The __unlink_va empty guard: unreachable via the public family
    // (the unlink targets linked nodes) — the guard is the fail-safe
    // (the C's WARN_ON early return :1322-1323); the counter stays 0.
    assert_eq!(s.warn_unlink_empty, 0);
}
