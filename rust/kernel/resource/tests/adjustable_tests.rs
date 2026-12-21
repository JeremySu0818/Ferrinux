//! release_mem_region_adjustable host cells
//! (kernel/resource.c:1491-1590).

use resource::adjustable::ReleaseAdjust;
use resource::{
    ResourceTree, IORESOURCE_BUSY, IORESOURCE_MEM, IORES_DESC_NONE,
};

fn tree() -> ResourceTree {
    let mut t = ResourceTree::NEW;
    let root = t.new_resource(0, 0xfff, b"PCI mem", IORESOURCE_MEM, IORES_DESC_NONE);
    t.iomem_root = root;
    // Busy MEM entry [0x400, 0x5ff] with a child [0x480, 0x4ff].
    let occ = t.new_resource(0x400, 0x5ff, b"occ", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(root, occ), 0);
    let child = t.new_resource(0x480, 0x4ff, b"child", IORESOURCE_MEM | IORESOURCE_BUSY, IORES_DESC_NONE);
    assert_eq!(t.insert_resource(occ, child), 0);
    t
}

fn kids(t: &ResourceTree, parent: resource::Rid) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    let mut c = t.child(parent);
    while c != resource::NIL {
        let s = t.slot(c).expect("slot");
        out.push((s.start, s.end));
        c = s.sibling;
    }
    out
}

#[test]
fn free_whole_entry() {
    let mut t = tree();
    // The child sits inside occ, so a direct release of the
    // child range splits occ (C behavior); unlink the child
    // first, then release occ whole.
    let child = t.child(t.child(t.iomem_root));
    assert_eq!(t.remove_resource(child), 0);
    assert_eq!(t.release_mem_region_adjustable(0x400, 0x200), ReleaseAdjust::FreedWhole);
    assert_eq!(kids(&t, t.iomem_root), Vec::<(u64, u64)>::new());
}

#[test]
fn adjust_start_and_end() {
    let mut t = tree();
    // Release [0x400, 0x47f] from occ -> occ becomes [0x480, 0x5ff].
    assert_eq!(t.release_mem_region_adjustable(0x400, 0x80), ReleaseAdjust::AdjustedStart);
    assert_eq!(kids(&t, t.iomem_root), vec![(0x480, 0x5ff)]);
    // Release [0x500, 0x5ff] -> occ becomes [0x480, 0x4ff].
    assert_eq!(t.release_mem_region_adjustable(0x500, 0x100), ReleaseAdjust::AdjustedEnd);
    assert_eq!(kids(&t, t.iomem_root), vec![(0x480, 0x4ff)]);
}

#[test]
fn split_reparents_children() {
    let mut t = tree();
    // Release [0x440, 0x47f] (inside occ, child is past it):
    // occ -> [0x400, 0x43f], new -> [0x480, 0x5ff]; the child
    // [0x480, 0x4ff] moves under the new entry.
    assert_eq!(t.release_mem_region_adjustable(0x440, 0x40), ReleaseAdjust::Split);
    let ks = kids(&t, t.iomem_root);
    assert_eq!(ks, vec![(0x400, 0x43f), (0x480, 0x5ff)]);
    let high = t.sibling(t.child(t.iomem_root));
    assert_eq!(kids(&t, high), vec![(0x480, 0x4ff)]);
}

#[test]
fn out_of_root_and_not_found() {
    let mut t = tree();
    assert_eq!(t.release_mem_region_adjustable(0x1000, 0x100), ReleaseAdjust::OutOfRoot);
    // Gap [0x100, 0x1ff]: no containing entry.
    assert_eq!(t.release_mem_region_adjustable(0x100, 0x100), ReleaseAdjust::NotFound);
    // Tree unchanged.
    assert_eq!(kids(&t, t.iomem_root), vec![(0x400, 0x5ff)]);
}
