//! __region_intersects / resource_alignment host cells
//! (kernel/resource.c:600-695, 1225-1238).

use resource::intersects::{REGION_DISJOINT, REGION_INTERSECTS, REGION_MIXED};
use resource::{
    ResourceTree, IORESOURCE_BUSY, IORESOURCE_MEM, IORESOURCE_SIZEALIGN,
    IORESOURCE_STARTALIGN, IORESOURCE_SYSTEM_RAM, IORES_DESC_NONE,
};

fn tree() -> ResourceTree {
    let mut t = ResourceTree::NEW;
    let root = t.new_resource(0, u64::MAX, b"PCI mem", IORESOURCE_MEM, IORES_DESC_NONE);
    t.iomem_root = root;
    // RAM [0, 0x3fffffff] with a nested RAM child, and a plain
    // MEM window [0x80000000, 0x8000ffff].
    let ram = t.new_resource(0, 0x3fffffff, b"System RAM", IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, ram), 0);
    let ram_child = t.new_resource(0x1000, 0x1fff, b"child RAM", IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(ram, ram_child), 0);
    let plain = t.new_resource(0x80000000, 0x8000ffff, b"plain", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, plain), 0);
    t
}

#[test]
fn disjoint_and_intersects() {
    let t = tree();
    // Gap between RAM and plain: no overlap at all.
    assert_eq!(
        t.region_intersects(0x50000000, 0x1000, IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE),
        REGION_DISJOINT
    );
    // Inside RAM only.
    assert_eq!(
        t.region_intersects(0x2000, 0x1000, IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE),
        REGION_INTERSECTS
    );
    // Inside the plain window only (not SYSTEM_RAM).
    assert_eq!(
        t.region_intersects(0x80000000, 0x1000, IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE),
        REGION_DISJOINT
    );
}

#[test]
fn mixed_ram_and_plain() {
    let t = tree();
    // Spans the RAM end (0x3fffffff) and the plain window
    // (0x80000000-0x8000ffff): matches SYSTEM_RAM (type)
    // and overlaps a non-matching child (other) -> MIXED.
    assert_eq!(
        t.region_intersects(0x3ffff000, 0x40011000, IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE),
        REGION_MIXED
    );
}

#[test]
fn nested_match_covers_parent() {
    let t = tree();
    // Window [0x1000, 0x1fff] hits the RAM child (a match)
    // inside the RAM parent (also a match): the parent's
    // intersection is fully covered by the child -> type
    // only, INTERSECTS.
    assert_eq!(
        t.region_intersects(0x1000, 0x1000, IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE),
        REGION_INTERSECTS
    );
}

#[test]
fn alignment_legs() {
    let mut t = tree();
    let sized = t.new_resource(0x1000, 0x1fff, b"sized", IORESOURCE_MEM | IORESOURCE_SIZEALIGN, IORES_DESC_NONE);
    assert_eq!(t.resource_alignment(sized), 0x1000);
    let started = t.new_resource(0x2000, 0x2fff, b"started", IORESOURCE_MEM | IORESOURCE_STARTALIGN, IORES_DESC_NONE);
    assert_eq!(t.resource_alignment(started), 0x2000);
    let plain = t.new_resource(0x3000, 0x3fff, b"plain", IORESOURCE_MEM, IORES_DESC_NONE);
    assert_eq!(t.resource_alignment(plain), 0);
}
