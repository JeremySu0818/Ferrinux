//! Marvell Yukon 2 (sky2) driver — the `sky2_init_module`
//! registration era (drivers/net/ethernet/marvell/sky2.c:5140-5154,
//! `module_init` device_initcall, pinned v7.3.9).
//!
//! Scope: the boot-visible registration surface — the
//! `pr_info("driver version 1.30")` print followed by
//! `pci_register_driver(&sky2_driver)`. No fixture device
//! matches the sky2 id table (Marvell 0x11ab Yukon devices), so
//! registration is the whole boot effect. The probe path is the
//! recorded honest absence.

#![no_std]

/// `DRV_VERSION` (sky2.c:44).
pub const DRV_VERSION: &str = "1.30";
/// `PCI_VENDOR_ID_MARVELL` (include/linux/pci_ids.h).
pub const PCI_VENDOR_ID_MARVELL: u16 = 0x11ab;

/// One `struct pci_device_id` entry (vendor + device match).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciDeviceId {
    pub vendor: u16,
    pub device: u16,
}

/// The sky2 id table (sky2.c: sky2_pci_tbl — the Yukon-2 family).
pub const SKY2_ID_TABLE: &[PciDeviceId] = &[
    PciDeviceId {
        vendor: PCI_VENDOR_ID_MARVELL,
        device: 0x4363,
    },
    PciDeviceId {
        vendor: PCI_VENDOR_ID_MARVELL,
        device: 0x4364,
    },
    PciDeviceId {
        vendor: PCI_VENDOR_ID_MARVELL,
        device: 0x4365,
    },
    PciDeviceId {
        vendor: PCI_VENDOR_ID_MARVELL,
        device: 0x4366,
    },
    PciDeviceId {
        vendor: PCI_VENDOR_ID_MARVELL,
        device: 0x4367,
    },
    PciDeviceId {
        vendor: PCI_VENDOR_ID_MARVELL,
        device: 0x4368,
    },
];

/// A registered PCI driver (name + id table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PciDriver {
    pub name: &'static str,
    pub id_table: &'static [PciDeviceId],
}

/// `pci_match_id` (drivers/pci/pci-driver.c): vendor+device match.
pub fn pci_match_id(driver: &PciDriver, vendor: u16, device: u16) -> bool {
    driver
        .id_table
        .iter()
        .any(|id| id.vendor == vendor && id.device == device)
}

/// `sky2_init_module` (sky2.c:5140-5154): the version print then
/// `pci_register_driver(&sky2_driver)`. Returns the print line
/// (the payload prints it on success); the driver record is
/// returned for the registry gate.
pub fn sky2_init_module() -> (PciDriver, &'static str) {
    (
        PciDriver {
            name: "sky2",
            id_table: SKY2_ID_TABLE,
        },
        "driver version 1.30",
    )
}
