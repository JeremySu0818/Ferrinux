//! procfs ioports/iomem seq dump host cells
//! (kernel/resource.c:93-175).

use resource::{
    ResourceTree, IORESOURCE_BUSY, IORESOURCE_MEM, IORES_DESC_NONE,
};

fn tree() -> ResourceTree {
    let mut t = ResourceTree::NEW;
    let root = t.new_resource(0, 0xfff, b"PCI mem", IORESOURCE_MEM, IORES_DESC_NONE);
    t.iomem_root = root;
    let a = t.new_resource(0x100, 0x1ff, b"a", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, a), 0);
    let a_child = t.new_resource(0x110, 0x11f, b"a-child", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(a, a_child), 0);
    let b = t.new_resource(0x300, 0x3ff, b"b", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, b), 0);
    t
}

#[test]
fn r_start_walks_pre_order() {
    let t = tree();
    let a = t.child(t.iomem_root);
    let a_child = t.child(a);
    let b = t.sibling(a);
    assert_eq!(t.r_start(t.iomem_root, 0), Some(a));
    assert_eq!(t.r_start(t.iomem_root, 1), Some(a_child));
    assert_eq!(t.r_start(t.iomem_root, 2), Some(b));
    assert_eq!(t.r_start(t.iomem_root, 3), None);
}

#[test]
fn r_next_matches_r_start() {
    let t = tree();
    let mut p = t.r_start(t.iomem_root, 0).expect("first");
    let mut seen = vec![p];
    while let Some(n) = t.r_next(p) {
        seen.push(n);
        p = n;
    }
    assert_eq!(seen.len(), 3);
    assert_eq!(seen[1], t.r_start(t.iomem_root, 1).expect("second"));
    assert_eq!(seen[2], t.r_start(t.iomem_root, 2).expect("third"));
}

#[test]
fn r_show_format_and_depth() {
    let t = tree();
    let a = t.child(t.iomem_root);
    let a_child = t.child(a);
    // Root end 0xfff < 0x10000 -> width 4.
    assert_eq!(t.r_show(t.iomem_root, a, true).as_bytes(), b"0100-01ff : a\n");
    assert_eq!(
        t.r_show(t.iomem_root, a_child, true).as_bytes(),
        b"  0110-011f : a-child\n"
    );
    // Without CAP_SYS_ADMIN, addresses zero.
    assert_eq!(t.r_show(t.iomem_root, a, false).as_bytes(), b"0000-0000 : a\n");
}

#[test]
fn r_show_wide_root() {
    let mut t = ResourceTree::NEW;
    let root = t.new_resource(0, u64::MAX, b"PCI mem", IORESOURCE_MEM, IORES_DESC_NONE);
    let x = t.new_resource(0x1000, 0x1fff, b"x", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, x), 0);
    assert_eq!(
        t.r_show(root, x, true).as_bytes(),
        b"00001000-00001fff : x\n"
    );
}
