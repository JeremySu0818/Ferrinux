//! ioapic_setup_resources / ioapic_insert_resources
//! host cells (arch/x86/kernel/apic/io_apic.c:2500-2602).

use apic::ioapic_resources::*;
use resource::{ResourceTree, IORESOURCE_MEM, IORES_DESC_NONE};

#[test]
fn setup_names_and_flags() {
    assert!(ioapic_setup_resources(0).is_none());
    let res = ioapic_setup_resources(2).expect("res");
    assert_eq!(&res[0].as_ref().unwrap().name[..8], b"IOAPIC 0");
    assert_eq!(&res[1].as_ref().unwrap().name[..8], b"IOAPIC 1");
    assert_eq!(res[0].as_ref().unwrap().flags, IORESOURCE_MEM | resource::IORESOURCE_BUSY);
    assert!(res[2].is_none());
}

#[test]
fn windows_and_insert() {
    let mut tree = ResourceTree::NEW;
    let root = tree.new_resource(0, u64::MAX, b"PCI mem", IORESOURCE_MEM, IORES_DESC_NONE);
    tree.iomem_root = root;
    let mut res = ioapic_setup_resources(2).expect("res");
    ioapic_fill_windows(&mut res, &[0xFEC00000, 0xFEC01000]);
    assert_eq!(res[0].as_ref().unwrap().start, 0xFEC00000);
    assert_eq!(res[0].as_ref().unwrap().end, 0xFEC00FFF);
    assert_eq!(ioapic_insert_resources(&mut tree, root, &res), 0);
    assert_ne!(tree.child(root), resource::NIL);
    let first = tree.child(root);
    assert_eq!(tree.slot(first).unwrap().start, 0xFEC00000);
    assert_eq!(tree.slot(first).unwrap().name_len, 8);
}
