//! __adjust_resource / insert_resource_expand_to_fit host
//! cells (kernel/resource.c:1027-1147).

use resource::{ResourceTree, IORESOURCE_BUSY, IORESOURCE_MEM, IORES_DESC_NONE};

fn tree() -> ResourceTree {
    let mut t = ResourceTree::NEW;
    let root = t.new_resource(0, u64::MAX, b"PCI mem", IORESOURCE_MEM, IORES_DESC_NONE);
    t.iomem_root = root;
    // Two sibling children, the first with a nested child.
    let a = t.new_resource(0x1000, 0x1fff, b"a", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, a), 0);
    let a_child = t.new_resource(0x1100, 0x11ff, b"a-child", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(a, a_child), 0);
    let b = t.new_resource(0x3000, 0x3fff, b"b", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, b), 0);
    t
}

fn range(t: &ResourceTree, rid: resource::Rid) -> (u64, u64) {
    let s = t.slot(rid).expect("slot");
    (s.start, s.end)
}

#[test]
fn adjust_within_bounds() {
    let mut t = tree();
    let a = t.child(t.iomem_root);
    // Shrink a, keeping the child inside.
    assert_eq!(t.adjust_resource(a, 0x1000, 0x1000), 0);
    assert_eq!(range(&t, a), (0x1000, 0x1fff));
    // Shrink past the child -> -EBUSY, range unchanged.
    assert_eq!(t.adjust_resource(a, 0x1200, 0x100), -16);
    assert_eq!(range(&t, a), (0x1000, 0x1fff));
    // Extend past the parent is fine (parent is u64::MAX), but
    // into the next sibling b -> -EBUSY.
    assert_eq!(t.adjust_resource(a, 0x1000, 0x3000), -16);
    assert_eq!(range(&t, a), (0x1000, 0x1fff));
}

#[test]
fn adjust_escapes_parent_refused() {
    let mut t = tree();
    let a = t.child(t.iomem_root);
    // Parent root spans [0, u64::MAX] so use a bounded parent:
    // insert c under a small holder instead.
    let holder = t.new_resource(0x5000, 0x5fff, b"holder", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(t.iomem_root, holder), 0);
    let inner = t.new_resource(0x5100, 0x51ff, b"inner", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(holder, inner), 0);
    // start below parent start.
    assert_eq!(t.adjust_resource(inner, 0x4fff, 0x100), -16);
    // end above parent end.
    assert_eq!(t.adjust_resource(inner, 0x5f00, 0x200), -16);
    // Legal.
    assert_eq!(t.adjust_resource(inner, 0x5200, 0x100), 0);
    assert_eq!(range(&t, inner), (0x5200, 0x52ff));
    // a is still untouched.
    assert_eq!(range(&t, a), (0x1000, 0x1fff));
}

#[test]
fn expand_to_fit_grows_over_conflict() {
    let mut t = tree();
    // New resource straddling `a`'s end (0x1000-0x1fff): the
    // partial-overlap conflict grows `new` to cover `a`'s start
    // and the retry inserts `new` above `a`.
    let new = t.new_resource(0x1800, 0x2800, b"new", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    t.insert_resource_expand_to_fit(t.iomem_root, new);
    assert_eq!(range(&t, new), (0x1000, 0x2800));
    assert_eq!(t.expand_count(), 1);
    assert_ne!(t.events() & resource::EV_EXPAND, 0);
    assert_eq!(t.parent(new), t.iomem_root);
}

#[test]
fn expand_to_fit_already_linked_noop() {
    let mut t = tree();
    let a = t.child(t.iomem_root);
    t.insert_resource_expand_to_fit(t.iomem_root, a);
    assert_eq!(range(&t, a), (0x1000, 0x1fff));
    assert_eq!(t.expand_count(), 0);
}

#[test]
fn expand_to_fit_clean_insert() {
    let mut t = tree();
    let new = t.new_resource(0x7000, 0x70ff, b"free", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    t.insert_resource_expand_to_fit(t.iomem_root, new);
    assert_eq!(range(&t, new), (0x7000, 0x70ff));
    assert_eq!(t.expand_count(), 0);
    assert_eq!(t.parent(new), t.iomem_root);
}
