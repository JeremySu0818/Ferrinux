use drivers_net_marvell::*;

#[test]
fn sky2_init_prints_version_and_registers() {
    let (driver, line) = sky2_init_module();
    assert_eq!(line, "driver version 1.30");
    assert_eq!(driver.name, "sky2");
    assert_eq!(DRV_VERSION, "1.30");
}

#[test]
fn sky2_matches_only_marvell_yukon() {
    let (driver, _) = sky2_init_module();
    assert!(pci_match_id(&driver, PCI_VENDOR_ID_MARVELL, 0x4363));
    assert!(pci_match_id(&driver, PCI_VENDOR_ID_MARVELL, 0x4368));
    assert!(!pci_match_id(&driver, PCI_VENDOR_ID_MARVELL, 0x9999));
    assert!(!pci_match_id(&driver, 0x8086, 0x4363));
    assert!(!pci_match_id(&driver, 0x8086, 0x10d3));
}
