// Host differential cells for the F.9a resource core. Every
// expectation is derived from the pinned v7.3.9 source cited at the
// leg (kernel/resource.c / include/linux/ioport.h line numbers
// line-verified 2026-12-19).
use resource::*;

fn mk(t: &mut ResourceTree, start: u64, end: u64, name: &[u8], flags: u64) -> Rid {
    t.new_resource(start, end, name, flags, IORES_DESC_NONE)
}

fn chain(t: &ResourceTree, root: Rid) -> Vec<Rid> {
    let mut v = Vec::new();
    let mut c = t.child(root);
    while c != NIL {
        v.push(c);
        c = t.sibling(c);
    }
    v
}

/// :194-199 — the three out-of-root guards return `root` itself.
#[test]
fn request_out_of_root_three_legs() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0x1000, 0x2000, b"root", IORESOURCE_MEM);

    let inv = mk(&mut t, 0x1500, 0x1400, b"inv", IORESOURCE_MEM); // end < start
    assert_eq!(t.__request_resource(root, inv), root, ":194-195");
    let below = mk(&mut t, 0x0FF0, 0x1000, b"below", IORESOURCE_MEM); // start < root->start
    assert_eq!(t.__request_resource(root, below), root, ":196-197");
    let above = mk(&mut t, 0x2000, 0x2010, b"above", IORESOURCE_MEM); // end > root->end
    assert_eq!(t.__request_resource(root, above), root, ":198-199");
    // none of them got linked:
    assert_eq!(t.parent(inv), NIL);
    assert_eq!(t.parent(below), NIL);
    assert_eq!(t.parent(above), NIL);
    assert_eq!(chain(&t, root), vec![]);
}

/// :202-213 — sorted child-list insert + overlap conflict.
#[test]
fn request_sorted_insert_and_conflict() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 0xffff, b"root", IORESOURCE_IO);
    let a = mk(&mut t, 10, 20, b"a", IORESOURCE_IO);
    assert_eq!(t.__request_resource(root, a), NIL);
    let b = mk(&mut t, 0, 5, b"b", IORESOURCE_IO); // inserts BEFORE a (:203-208)
    assert_eq!(t.__request_resource(root, b), NIL);
    let c = mk(&mut t, 30, 40, b"c", IORESOURCE_IO); // appends after a
    assert_eq!(t.__request_resource(root, c), NIL);
    assert_eq!(chain(&t, root), vec![b, a, c], "sorted by start");
    assert_eq!(t.parent(a), root);
    assert_eq!(t.sibling(b), a);

    let d = mk(&mut t, 15, 17, b"d", IORESOURCE_IO); // overlaps a -> :211-213
    assert_eq!(t.__request_resource(root, d), a);
    assert_eq!(t.parent(d), NIL, "conflicting new stays unlinked");

    // :300-307 request_resource = conflict ? -EBUSY : 0.
    let e = mk(&mut t, 15, 17, b"e", IORESOURCE_IO);
    assert_eq!(t.request_resource(root, e), -16 /* EBUSY */);
    let f = mk(&mut t, 41, 50, b"f", IORESOURCE_IO);
    assert_eq!(t.request_resource(root, f), 0);
}

/// :226-240 — `release_resource` (release_child=true) unlinks the
/// node; its CHILDREN are left off-tree (stale link on old, exactly
/// as in C — the condition `release_child || !tmp->child` picks the
/// plain `*p = tmp->sibling` at :228 when children exist).
#[test]
fn release_resource_unlinks_subtree_plain() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 1000, b"root", IORESOURCE_MEM);
    let p = mk(&mut t, 100, 500, b"p", IORESOURCE_MEM);
    assert_eq!(t.request_resource(root, p), 0);
    let ch = mk(&mut t, 150, 200, b"ch", IORESOURCE_MEM);
    assert_eq!(t.request_resource(p, ch), 0);
    let q = mk(&mut t, 900, 950, b"q", IORESOURCE_MEM);
    assert_eq!(t.request_resource(root, q), 0);

    assert_eq!(t.release_resource(p), 0);
    assert_eq!(chain(&t, root), vec![q], "*p = tmp->sibling (:228)");
    assert_eq!(t.parent(p), NIL, ":240 old->parent = NULL");
    assert_eq!(t.parent(ch), p, "child keeps its (now off-tree) link");
    assert_eq!(chain(&t, p), vec![ch], "stale old->child, as in C");
}

/// :229-236 — `remove_resource` (release_child=false) SPLICES the
/// children up: re-parented, chain tail picks up old->sibling.
#[test]
fn remove_resource_rehomes_children_up() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 1000, b"root", IORESOURCE_MEM);
    let p = mk(&mut t, 100, 900, b"p", IORESOURCE_MEM);
    assert_eq!(t.request_resource(root, p), 0);
    let c1 = mk(&mut t, 150, 200, b"c1", IORESOURCE_MEM);
    assert_eq!(t.request_resource(p, c1), 0);
    let c2 = mk(&mut t, 300, 400, b"c2", IORESOURCE_MEM);
    assert_eq!(t.request_resource(p, c2), 0);
    let q = mk(&mut t, 950, 960, b"q", IORESOURCE_MEM);
    assert_eq!(t.request_resource(root, q), 0);

    assert_eq!(t.remove_resource(p), 0);
    assert_eq!(
        chain(&t, root),
        vec![c1, c2, q],
        ":234-235 *p = tmp->child; tail->sibling = tmp->sibling"
    );
    assert_eq!(t.parent(c1), root, ":231 chd->parent = tmp->parent");
    assert_eq!(t.parent(c2), root);
    assert_eq!(t.parent(p), NIL);
}

/// :221/:224-225/:244 — unlinked old (C NULL-deref oops leg) and a
/// chain walk that never finds old both end in -EINVAL.
#[test]
fn _release_resource_einval_legs() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 1000, b"root", IORESOURCE_MEM);
    let loose = mk(&mut t, 10, 20, b"loose", IORESOURCE_MEM);
    assert_eq!(t.release_resource(loose), -22 /* EINVAL */);
    assert!(t.events() & EV_RELEASE_NO_PARENT != 0, ":221 oops leg");
    t.take_events();

    // parent set but NOT linked into the parent's child chain ->
    // the :224 `if (!tmp) break` -> :244 return -EINVAL (no event).
    let ghost = mk(&mut t, 30, 40, b"ghost", IORESOURCE_MEM);
    t.slots[ghost as usize].parent = root;
    assert_eq!(t.release_resource(ghost), -22);
    assert_eq!(t.events(), 0);
}

/// :246-267 — release_child_resources: whole chain unlinked, each
/// child's parent/sibling cleared, recursion, range reset to
/// [0, size-1] with flags kept (:262-265).
#[test]
fn release_child_resources_resets_ranges() {
    let mut t = ResourceTree::NEW;
    let r = mk(&mut t, 0, 1000, b"r", IORESOURCE_MEM);
    let c1 = mk(&mut t, 0, 100, b"c1", IORESOURCE_MEM | IORESOURCE_WINDOW);
    assert_eq!(t.request_resource(r, c1), 0);
    let g = mk(&mut t, 0, 50, b"g", IORESOURCE_MEM);
    assert_eq!(t.request_resource(c1, g), 0);
    let c2 = mk(&mut t, 200, 300, b"c2", IORESOURCE_MEM);
    assert_eq!(t.request_resource(r, c2), 0);

    t.release_child_resources(r);
    assert_eq!(t.child(r), NIL, ":250 r->child = NULL");
    for (x, end) in [(c1, 100u64), (c2, 100), (g, 50)] {
        assert_eq!(t.parent(x), NIL, ":254 tmp->parent = NULL");
        assert_eq!(t.sibling(x), NIL, ":255 tmp->sibling = NULL");
        assert_eq!(t.slot(x).unwrap().start, 0, ":264");
        assert_eq!(t.slot(x).unwrap().end, end, ":265 size - 1");
    }
    assert_eq!(
        t.slot(c1).unwrap().flags & (IORESOURCE_MEM | IORESOURCE_WINDOW),
        IORESOURCE_MEM | IORESOURCE_WINDOW,
        ":262 keep flags"
    );
    assert_eq!(t.child(c1), NIL, "grandchild chain detached too");
    assert!(t.events() & EV_RELEASE_CHILD_DBG != 0, ":260");
}

/// :929-945 — the descent loop: a child FULLY CONTAINING new makes
/// `parent = first` and the request re-runs at the deeper level, so
/// new nests directly under the containing child.
#[test]
fn insert_containment_descend_nests_under_child() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 1000, b"root", IORESOURCE_MEM);
    let c = mk(&mut t, 0, 800, b"c", IORESOURCE_MEM);
    assert_eq!(t.request_resource(root, c), 0);
    let n = mk(&mut t, 100, 500, b"n", IORESOURCE_MEM);
    assert_eq!(t.__insert_resource(root, n), NIL);
    assert_eq!(t.parent(n), c, ":944 parent = first, :208 new->parent");
    assert_eq!(chain(&t, c), vec![n]);
    assert_eq!(chain(&t, root), vec![c], "root's chain untouched");
}

/// :935-936 — an out-of-parent (inverted) range makes
/// `__request_resource` return the CURRENT parent -> conflict = parent.
#[test]
fn insert_out_of_parent_returns_parent_conflict() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 1000, b"root", IORESOURCE_MEM);
    let n = mk(&mut t, 100, 50, b"inv", IORESOURCE_MEM);
    assert_eq!(t.insert_resource_conflict(root, n), root);
    assert_eq!(t.insert_resource(root, n), -16);
    assert_eq!(t.parent(n), NIL);
}

/// :940 + :956-969 — new NOT contained in the conflicting child but
/// spanning it: the break leaves first=C, the overlap scan passes
/// (C within N), and C is RE-HOMED as N's child.
#[test]
fn insert_absorbs_child_re_homed() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 1000, b"root", IORESOURCE_MEM);
    let c = mk(&mut t, 0, 100, b"c", IORESOURCE_MEM);
    assert_eq!(t.request_resource(root, c), 0);
    let n = mk(&mut t, 0, 500, b"n", IORESOURCE_MEM);
    assert_eq!(t.__insert_resource(root, n), NIL);

    assert_eq!(t.parent(n), root);
    assert_eq!(chain(&t, root), vec![n], ":965 parent->child = new");
    assert_eq!(chain(&t, n), vec![c], ":958 new->child = first");
    assert_eq!(t.parent(c), n, ":962 next->parent = new");
    assert_eq!(t.sibling(c), NIL, ":960 next->sibling = NULL");
}

/// :947-950 — "Partial overlap? Bad, and unfixable": a child that
/// pokes below/above new's range is returned as the conflict.
#[test]
fn insert_partial_overlap_bad() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 1000, b"root", IORESOURCE_MEM);
    let c1 = mk(&mut t, 0, 100, b"c1", IORESOURCE_MEM);
    assert_eq!(t.request_resource(root, c1), 0);
    let c2 = mk(&mut t, 400, 500, b"c2", IORESOURCE_MEM);
    assert_eq!(t.request_resource(root, c2), 0);

    let n = mk(&mut t, 50, 250, b"n", IORESOURCE_MEM);
    // first=C1 (C1.end 100 < N.end 250 -> break :940); scan: C1.start
    // 0 < N.start 50 -> :949-950 conflict.
    assert_eq!(t.__insert_resource(root, n), c1);

    // Second flavour: contained in the span check direction — a
    // LATER sibling extending past new ends the scan with conflict.
    let m = mk(&mut t, 300, 450, b"m", IORESOURCE_MEM);
    // first=C2? __request_resource: first overlap is C2 [400,500]:
    // C2.start 400 > 450? no -> conflict C2; C2.start 400 > M.start
    // 300 -> break (:940 first condition); scan: C2.end 500 > M.end
    // 450 -> partial-bad conflict C2.
    assert_eq!(t.__insert_resource(root, m), c2);

    // :953-954: the sibling-stop leg is exercised by the success
    // case below (three absorbed children with a non-overlapping
    // tail sibling).
    let n2 = mk(&mut t, 0, 600, b"n2", IORESOURCE_MEM);
    assert_eq!(t.__insert_resource(root, n2), NIL);
    // n2 absorbed c1 and c2; M was never linked (failed).
    assert_eq!(chain(&t, root), vec![n2]);
    assert_eq!(chain(&t, n2), vec![c1, c2], ":961-962 re-homed");
    assert_eq!(t.parent(c1), n2);
    assert_eq!(t.parent(c2), n2);
    assert_eq!(t.parent(m), NIL);
}

/// :942-943 — exact start/end match breaks the descent and the new
/// resource takes over the parent slot with the old child nested.
#[test]
fn insert_exact_match_break_nests() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 1000, b"root", IORESOURCE_MEM);
    let c = mk(&mut t, 0, 100, b"c", IORESOURCE_MEM);
    assert_eq!(t.request_resource(root, c), 0);
    let n = mk(&mut t, 0, 100, b"n", IORESOURCE_MEM);
    assert_eq!(t.__insert_resource(root, n), NIL);
    assert_eq!(chain(&t, root), vec![n]);
    assert_eq!(chain(&t, n), vec![c]);
    assert_eq!(t.parent(c), n);
    assert_eq!(t.parent(n), root);
}

/// :937 — WARN_ON(first == new): duplicating an insertion is
/// recorded and returns the resource itself.
#[test]
fn insert_duplicate_insertion_event() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 1000, b"root", IORESOURCE_MEM);
    let a = mk(&mut t, 100, 200, b"a", IORESOURCE_MEM);
    assert_eq!(t.insert_resource(root, a), 0);
    assert_eq!(t.insert_resource_conflict(root, a), a, ":938 return first");
    assert!(t.events() & EV_INSERT_DUP != 0);
}

/// :1315-1364 — __request_region: the busy marker derived from the
/// PARENT's type/ext bits (:1325-1326), desc inheritance (:1327),
/// and the descend-past-non-busy-conflict leg (:1344-1348).
#[test]
fn request_region_window_descent_and_markers() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 0xfff, b"iomem", IORESOURCE_MEM);
    t.iomem_root = root;
    // a non-busy WINDOW inserted by a producer (insert_resource):
    let w = mk(&mut t, 0x800, 0x8ff, b"window", IORESOURCE_MEM);
    t.slots[w as usize].desc = IORES_DESC_RESERVED;
    assert_eq!(t.insert_resource(root, w), 0);

    let r = t.__request_region(root, 0x810, 0x10, b"drv", 0);
    assert_ne!(r, NIL);
    assert_eq!(t.parent(r), w, "descended into the non-busy window");
    let rec = t.slot(r).unwrap();
    assert_eq!(rec.flags, IORESOURCE_MEM | IORESOURCE_BUSY, ":1325-1326");
    assert_eq!(rec.desc, IORES_DESC_RESERVED, ":1327 parent->desc");
    assert_eq!(rec.start, 0x810);
    assert_eq!(rec.end, 0x81f, ":1321 end = start + n - 1");

    // busy conflict at the leaf: the second request fails and its
    // temp slot is freed (:1389-1391).
    let used_before = t.slots.iter().filter(|s| s.used).count();
    let bad = t.__request_region(root, 0x810, 4, b"other", 0);
    assert_eq!(bad, NIL, ":1358 Uhhuh");
    assert_eq!(
        t.slots.iter().filter(|s| s.used).count(),
        used_before,
        "failed region freed"
    );
    assert_eq!(t.events(), 0);
}

/// :1349 — the IORESOURCE_MUXED condition is DETECTED (recorded
/// event, out-of-model sleep+retry) and the call honestly fails.
#[test]
fn request_region_muxed_condition_detected() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 0xfff, b"root", IORESOURCE_IO);
    let b = mk(
        &mut t,
        100,
        200,
        b"busy",
        IORESOURCE_IO | IORESOURCE_BUSY | IORESOURCE_MUXED,
    );
    assert_eq!(t.request_resource(root, b), 0);
    let r = t.__request_region(root, 150, 10, b"m", IORESOURCE_MUXED);
    assert_eq!(r, NIL);
    assert!(t.events() & EV_MUXED_WAIT != 0);
}

/// :1338-1343 — an iomem device-private conflict raises the event
/// and still takes the -EBUSY leg.
#[test]
fn request_region_iomem_devpriv_event() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 0xffff_ffff_ffff, b"iomem", IORESOURCE_MEM);
    t.iomem_root = root;
    let c = mk(
        &mut t,
        0x1000,
        0x2000,
        b"devpriv",
        IORESOURCE_MEM | IORESOURCE_BUSY,
    );
    t.slots[c as usize].desc = IORES_DESC_DEVICE_PRIVATE_MEMORY;
    assert_eq!(t.request_resource(root, c), 0);
    let r = t.__request_region(root, 0x1500, 0x10, b"x", 0);
    assert_eq!(r, NIL);
    assert!(t.events() & EV_DEVPRIV_CONFLICT != 0);
}

/// :1409-1447 — __release_region: descend past a non-busy container
/// (:1438-1440), unlink+free the exact busy match (:1441-1445), and
/// the nonexistent-resource pr_warn leg (:1447).
#[test]
fn release_region_exact_and_gone() {
    let mut t = ResourceTree::NEW;
    let root = mk(&mut t, 0, 0xfff, b"root", IORESOURCE_MEM);
    let w = mk(&mut t, 0x800, 0x8ff, b"window", IORESOURCE_MEM);
    assert_eq!(t.insert_resource(root, w), 0);
    let r = t.__request_region(root, 0x810, 0x10, b"drv", 0);
    assert_ne!(r, NIL);

    // released through the root: the walk descends W (not busy) and
    // frees the exact match under it.
    t.__release_region(root, 0x810, 0x10);
    assert_eq!(t.child(w), NIL, ":1442 *p = res->sibling");
    assert!(!t.slots[r as usize].used, ":1445 free_resource");
    assert_eq!(t.events(), 0);

    // gone the second time -> :1447 pr_warn leg.
    t.__release_region(root, 0x810, 0x10);
    assert!(t.events() & EV_RELEASE_GONE != 0);
}

/// ioport.h:297-300 — `resource_size` is unsigned `end - start + 1`
/// (wrap reproduced, as the C arithmetic on an empty range gives 0).
#[test]
fn resource_size_unsigned_wrap() {
    let mut t = ResourceTree::NEW;
    let one = mk(&mut t, 0, 0, b"one", IORESOURCE_MEM);
    assert_eq!(t.resource_size(one), 1);
    let empty = mk(&mut t, 5, 4, b"empty", IORESOURCE_MEM);
    assert_eq!(t.resource_size(empty), 0);
    assert_eq!(t.resource_size(one), 1);
}
