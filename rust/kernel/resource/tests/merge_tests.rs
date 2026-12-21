//! lookup_resource / merge_system_ram_resource /
//! iomem_map_sanity_check / resource_is_exclusive host
//! cells (kernel/resource.c).

use resource::{
    ResourceTree, IORESOURCE_BUSY, IORESOURCE_EXCLUSIVE, IORESOURCE_MEM,
    IORESOURCE_SYSTEM_RAM, IORESOURCE_SYSRAM_MERGEABLE, IORES_DESC_NONE,
};

fn tree() -> ResourceTree {
    let mut t = ResourceTree::NEW;
    let root = t.new_resource(0, u64::MAX, b"PCI mem", IORESOURCE_MEM, IORES_DESC_NONE);
    t.iomem_root = root;
    // Adjacent SYSTEM_RAM entries [0, 0xfff] and [0x1000, 0x1fff].
    let r1 = t.new_resource(0, 0xfff, b"System RAM", IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, r1), 0);
    let r2 = t.new_resource(0x1000, 0x1fff, b"System RAM", IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, r2), 0);
    t
}

#[test]
fn lookup_by_start() {
    let t = tree();
    let r1 = t.child(t.iomem_root);
    let r2 = t.sibling(r1);
    assert_eq!(t.lookup_resource(t.iomem_root, 0), Some(r1));
    assert_eq!(t.lookup_resource(t.iomem_root, 0x1000), Some(r2));
    assert_eq!(t.lookup_resource(t.iomem_root, 0x800), None);
}

#[test]
fn merge_requires_prior_mark() {
    let mut t = tree();
    let r1 = t.child(t.iomem_root);
    let r2 = t.sibling(r1);
    // Upstream sets MERGEABLE before the `flags ==` check, so
    // marking r1 alone cannot merge forward: r2 is unmarked.
    assert_eq!(t.merge_system_ram_resource(r1), Some(r1));
    assert_eq!(t.slot(r1).expect("r1").end, 0xfff);
    // Marking r2 merges with the already-marked previous r1;
    // r1 survives with r2's end.
    assert_eq!(t.merge_system_ram_resource(r2), Some(r1));
    let rec = t.slot(r1).expect("survivor");
    assert_eq!(rec.end, 0x1fff);
    assert_ne!(rec.flags & IORESOURCE_SYSRAM_MERGEABLE, 0);
    assert_eq!(t.child(t.iomem_root), r1);
    assert_eq!(t.sibling(r1), resource::NIL);
}

#[test]
fn merge_gate_non_system_ram() {
    let mut t = tree();
    let plain = t.new_resource(0x3000, 0x3fff, b"plain", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(t.iomem_root, plain), 0);
    assert_eq!(t.merge_system_ram_resource(plain), None);
}

#[test]
fn sanity_check_legs() {
    let mut t = tree();
    // Fully covered by BUSY RAM: ok.
    assert_eq!(t.iomem_map_sanity_check(0x100, 0x100), 0);
    // A non-BUSY resource partially covering the PFN span.
    let hw = t.new_resource(0x4000, 0x4fff, b"hw", IORESOURCE_MEM, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(t.iomem_root, hw), 0);
    assert_eq!(t.iomem_map_sanity_check(0x4100, 0x100), 0); // PFN span inside hw
    assert_eq!(t.iomem_map_sanity_check(0x3f00, 0x200), -1); // spans past hw start
}

#[test]
fn exclusive_system_ram() {
    let mut t = tree();
    let r1 = t.child(t.iomem_root);
    // Not exclusive without IORESOURCE_EXCLUSIVE.
    assert!(!t.resource_is_exclusive(t.iomem_root, 0x100, 0x100, false, false));
    // Mark exclusive -> exclusive even with strict checks off.
    let rid = r1;
    t.slots[rid as usize].flags |= IORESOURCE_EXCLUSIVE;
    assert!(t.resource_is_exclusive(t.iomem_root, 0x100, 0x100, false, false));
    assert!(t.iomem_is_exclusive(0x100, false, false));
    assert!(!t.iomem_is_exclusive(0x8000, false, false));
}
