//! __reserve_region_with_split / reserve_region_with_split
//! host cells (kernel/resource.c:1149-1215).

use resource::split::ReserveFix;
use resource::{
    ResourceTree, IORESOURCE_BUSY, IORESOURCE_MEM, IORES_DESC_NONE,
};

fn tree() -> ResourceTree {
    let mut t = ResourceTree::NEW;
    let root = t.new_resource(0, 0xfff, b"PCI mem", IORESOURCE_MEM, IORES_DESC_NONE);
    t.iomem_root = root;
    // Existing child occupying [0x400, 0x4ff].
    let occ = t.new_resource(0x400, 0x4ff, b"occ", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, occ), 0);
    t
}

fn kids(t: &ResourceTree, parent: resource::Rid) -> Vec<(u64, u64, Vec<u8>)> {
    let mut out = Vec::new();
    let mut c = t.child(parent);
    while c != resource::NIL {
        let s = t.slot(c).expect("slot");
        let mut name = Vec::new();
        for &b in &s.name[..s.name_len as usize] {
            name.push(b);
        }
        out.push((s.start, s.end, name));
        c = s.sibling;
    }
    out
}

#[test]
fn free_range_inserts_single() {
    let mut t = tree();
    assert_eq!(t.reserve_region_with_split(t.iomem_root, 0x100, 0x1ff, b"new"), ReserveFix::Reserved);
    let ks = kids(&t, t.iomem_root);
    assert!(ks.contains(&(0x100, 0x1ff, b"new".to_vec())));
}

#[test]
fn split_around_conflict() {
    let mut t = tree();
    // [0x300, 0x5ff] straddles occ [0x400, 0x4ff] -> two
    // pieces: [0x300, 0x3ff] and [0x500, 0x5ff].
    assert_eq!(t.reserve_region_with_split(t.iomem_root, 0x300, 0x5ff, b"split"), ReserveFix::Reserved);
    let ks = kids(&t, t.iomem_root);
    assert!(ks.contains(&(0x300, 0x3ff, b"split".to_vec())));
    assert!(ks.contains(&(0x500, 0x5ff, b"split".to_vec())));
    assert!(ks.contains(&(0x400, 0x4ff, b"occ".to_vec())));
}

#[test]
fn fully_covered_reserves_nothing() {
    let mut t = tree();
    // [0x420, 0x480] is inside occ: the candidate is freed.
    assert_eq!(t.reserve_region_with_split(t.iomem_root, 0x420, 0x480, b"in"), ReserveFix::ReservedNothing);
    assert_eq!(kids(&t, t.iomem_root).len(), 1);
}

#[test]
fn conflict_at_start_trims() {
    let mut t = tree();
    // [0x480, 0x600]: conflict occ starts before res, so res
    // starts at occ.end + 1.
    assert_eq!(t.reserve_region_with_split(t.iomem_root, 0x480, 0x600, b"tail"), ReserveFix::Reserved);
    let ks = kids(&t, t.iomem_root);
    assert!(ks.contains(&(0x500, 0x600, b"tail".to_vec())));
}

#[test]
fn out_of_root_clamped_and_aborted() {
    let mut t = tree();
    // Root is [0, 0xfff]: [0xf00, 0x1100] clamps to 0xfff.
    assert_eq!(t.reserve_region_with_split(t.iomem_root, 0xf00, 0x1100, b"cl"), ReserveFix::Clamped);
    let ks = kids(&t, t.iomem_root);
    assert!(ks.contains(&(0xf00, 0xfff, b"cl".to_vec())));
    // Fully outside: abort, no insertion.
    let before = kids(&t, t.iomem_root).len();
    assert_eq!(t.reserve_region_with_split(t.iomem_root, 0x2000, 0x2100, b"no"), ReserveFix::Aborted);
    assert_eq!(kids(&t, t.iomem_root).len(), before);
}
