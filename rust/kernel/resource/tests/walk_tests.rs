//! find_next_res / walk_*_res host cells (kernel/resource.c):
//! pre-order traversal with the skip_children leg, flag/desc
//! matching, clipping, early termination, and the reverse
//! SYSTEM_RAM walk.

use resource::walk::{self, FindErr};
use resource::{
    ResourceTree, IORESOURCE_BUSY, IORESOURCE_MEM, IORESOURCE_SYSTEM_RAM, IORES_DESC_NONE,
    IORES_DESC_RESERVED,
};

fn tree_with_ram() -> ResourceTree {
    let mut t = ResourceTree::NEW;
    let root = t.new_resource(0, u64::MAX, b"PCI mem", IORESOURCE_MEM, IORES_DESC_NONE);
    t.iomem_root = root;
    // Two SYSTEM_RAM regions, one nested child, one plain
    // busy MEM region (not SYSTEM_RAM), one reserved desc.
    let r1 = t.new_resource(0x0, 0x3fffffff, b"System RAM", IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, r1), 0);
    let r1_child = t.new_resource(0x1000, 0x1fff, b"child", IORESOURCE_MEM | IORESOURCE_BUSY | resource::IORESOURCE_READONLY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(r1, r1_child), 0);
    let r2 = t.new_resource(0x40000000, 0x7fffffff, b"System RAM", IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, r2), 0);
    let plain = t.new_resource(0x80000000, 0x8000ffff, b"plain", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, plain), 0);
    let resvd = t.new_resource(0x90000000, 0x9000ffff, b"reserved", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_RESERVED);
    assert_eq!(t.insert_resource(root, resvd), 0);
    t
}

#[test]
fn find_next_clips_to_window_and_matches_flags() {
    let t = tree_with_ram();
    let f = t
        .find_next_res(t.iomem_root, 0x1000, 0x2000, IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE)
        .expect("first SYSTEM_RAM overlap");
    assert_eq!(f.start, 0x1000);
    assert_eq!(f.end, 0x2000);
    assert_eq!(f.flags, IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY);
    // Past the first region, the second SYSTEM_RAM matches.
    let f2 = t
        .find_next_res(t.iomem_root, 0x40000001, 0x7fffffff, IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE)
        .expect("second SYSTEM_RAM");
    assert_eq!((f2.start, f2.end), (0x40000001, 0x7fffffff));
    // No SYSTEM_RAM in the plain region.
    assert_eq!(
        t.find_next_res(t.iomem_root, 0x80000000, 0x8000ffff, IORESOURCE_SYSTEM_RAM | IORESOURCE_BUSY, IORES_DESC_NONE),
        Err(FindErr::NotFound)
    );
    // Desc filter: only the reserved entry matches.
    let f3 = t
        .find_next_res(t.iomem_root, 0, u64::MAX, IORESOURCE_BUSY, IORES_DESC_RESERVED)
        .expect("reserved desc");
    assert_eq!((f3.start, f3.end), (0x90000000, 0x9000ffff));
    // Invalid window.
    assert_eq!(
        t.find_next_res(t.iomem_root, 0x10, 0x10, IORESOURCE_MEM, IORES_DESC_NONE),
        Err(FindErr::Invalid)
    );
}

#[test]
fn find_next_descends_only_after_overlap() {
    let t = tree_with_ram();
    // A MEM|BUSY search starting at 0x1000 returns the
    // top-level r1 (it matches first; children are skipped
    // until a top-level range overlaps, then descended).
    let f = t
        .find_next_res(t.iomem_root, 0x1000, 0x1fff, IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE)
        .expect("top-level match");
    assert_eq!((f.start, f.end), (0x1000, 0x1fff));
    assert_eq!(f.parent, t.iomem_root);
    // A READONLY-flagged search skips r1 and descends to
    // the nested child.
    let f = t
        .find_next_res(
            t.iomem_root,
            0x1000,
            0x1fff,
            IORESOURCE_MEM | IORESOURCE_BUSY | resource::IORESOURCE_READONLY,
            IORES_DESC_NONE,
        )
        .expect("child match");
    assert_eq!((f.start, f.end), (0x1000, 0x1fff));
    assert_eq!(f.parent, t.child(t.iomem_root)); // child of r1
}

#[test]
fn walk_system_ram_collects_in_order() {
    let t = tree_with_ram();
    let mut seen = Vec::new();
    let ret = t.walk_system_ram_res(0, u64::MAX, |res| {
        seen.push((res.start, res.end));
        0
    });
    // Exhaustion returns the last callback's value (0), not
    // the -EINVAL initializer (walk_res_desc).
    assert_eq!(ret, 0);
    assert_eq!(seen, vec![(0, 0x3fffffff), (0x40000000, 0x7fffffff)]);
}

#[test]
fn walk_stops_on_callback_error() {
    let t = tree_with_ram();
    let mut seen = 0;
    let ret = t.walk_mem_res(0, u64::MAX, |_res| {
        seen += 1;
        if seen == 2 {
            7
        } else {
            0
        }
    });
    assert_eq!(ret, 7);
    assert_eq!(seen, 2);
}

#[test]
fn walk_mem_includes_plain_and_reserved() {
    let t = tree_with_ram();
    let mut starts = Vec::new();
    t.walk_mem_res(0, u64::MAX, |res| {
        starts.push(res.start);
        0
    });
    // The nested child is skipped: after r1 matches, the
    // walk advances past r1's end (upstream behavior).
    assert_eq!(starts, vec![0, 0x40000000, 0x80000000, 0x90000000]);
}

#[test]
fn walk_system_ram_rev_reverses() {
    let t = tree_with_ram();
    let mut seen = Vec::new();
    t.walk_system_ram_res_rev(0, u64::MAX, |res| {
        seen.push((res.start, res.end));
        0
    });
    assert_eq!(seen, vec![(0x40000000, 0x7fffffff), (0, 0x3fffffff)]);
}

#[test]
fn walk_system_ram_range_pfn_legs() {
    let t = tree_with_ram();
    // r1 = [0, 0x3fffffff] -> pfns [0, 0x40000); r2 =
    // [0x40000000, 0x7fffffff] -> pfns [0x40000, 0x80000).
    let mut seen = Vec::new();
    let ret = walk::walk_system_ram_range(&t, 0, 0x80000, |pfn, nr| {
        seen.push((pfn, nr));
        0
    });
    assert_eq!(ret, 0);
    assert_eq!(seen, vec![(0, 0x40000), (0x40000, 0x40000)]);
    // A window inside the plain MEM region finds no SYSTEM_RAM:
    // no callback fires, ret stays -EINVAL.
    let ret = walk::walk_system_ram_range(&t, 0x80000000 >> 12, 0x100, |_, _| 0);
    assert_eq!(ret, -22);
    // nr_pages == 0: `end` underflows to u64::MAX (C's
    // unsigned arithmetic), so the walk covers the whole
    // space and both callbacks fire.
    let mut seen0 = Vec::new();
    let ret = walk::walk_system_ram_range(&t, 0, 0, |pfn, nr| {
        seen0.push((pfn, nr));
        0
    });
    assert_eq!(ret, 0);
    assert_eq!(seen0, vec![(0, 0x40000), (0x40000, 0x40000)]);
    // Callback error breaks immediately.
    let mut calls = 0;
    let ret = walk::walk_system_ram_range(&t, 0, 0x80000, |_, _| {
        calls += 1;
        5
    });
    assert_eq!(ret, 5);
    assert_eq!(calls, 1);
}

#[test]
fn page_is_ram_legs() {
    let t = tree_with_ram();
    assert!(walk::page_is_ram(&t, 0));
    assert!(walk::page_is_ram(&t, 0x3ffff));
    assert!(walk::page_is_ram(&t, 0x40000));
    // Plain MEM region (not SYSTEM_RAM).
    assert!(!walk::page_is_ram(&t, 0x80000000 >> 12));
}

#[test]
fn walk_soft_reserve_matches_desc_only() {
    let t = tree_with_ram();
    let mut starts = Vec::new();
    t.walk_soft_reserve_res(0, u64::MAX, |res| {
        starts.push(res.start);
        0
    });
    assert_eq!(starts, Vec::<u64>::new()); // desc is RESERVED, not SOFT_RESERVED
}
