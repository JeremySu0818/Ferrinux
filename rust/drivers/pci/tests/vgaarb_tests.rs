//! Host differential cells for the VGA arbiter objects
//! (`acpi_parse`-free, pure `pci::vgaarb` state machine) — F.9c-3.
//!
//! Anchors: the pinned `drivers/pci/vgaarb.c` legs (vga_arb_-
//! add_pci_device :736-819, check_bridge_sharing :674-729,
//! vga_is_boot_device :587-663, iostate_to_str :63-76) and the
//! golden L251-L254 four-line shape for the single live q35 VGA
//! device (0000:00:01.0, both PCI_COMMAND enables set at boot, root
//! bus, empty vga_list).

use pci::vgaarb::{self, VgaArb, VgaCfg, VgaErr, VgaEvent};

struct MockCfg {
    cmd: u16,
    bridge: u16,
    cmd_reads: usize,
    br_reads: usize,
}

impl MockCfg {
    fn new(cmd: u16, bridge: u16) -> Self {
        MockCfg {
            cmd,
            bridge,
            cmd_reads: 0,
            br_reads: 0,
        }
    }
}

impl VgaCfg for MockCfg {
    fn command(&mut self, _bus: u8, _devfn: u8) -> u16 {
        self.cmd_reads += 1;
        self.cmd
    }
    fn bridge_control(&mut self, _bus: u8, _devfn: u8) -> u16 {
        self.br_reads += 1;
        self.bridge
    }
}

/// The live q35 shape: 00:01.0 on the root bus, PCI_COMMAND IO|MEM,
/// empty list. Expected = the golden's three per-device lines in
/// order, decodes/owns "io+mem", locks "none", device 0 as default.
#[test]
fn live_shape_single_legacy_vga() {
    let mut arb = VgaArb::new();
    let mut cfg = MockCfg::new(0x0003, 0);
    let idx = vgaarb::add_pci_device(&mut arb, &mut cfg, 0, 0, 0x08, &[], false).unwrap();
    assert_eq!(idx, 0);
    assert_eq!(
        &arb.events[..arb.nevts],
        &[
            VgaEvent::SettingBootVga {
                idx: 0,
                overriding: false
            },
            VgaEvent::BridgeControlPossible { idx: 0 },
            VgaEvent::DeviceAdded { idx: 0 },
        ]
    );
    assert_eq!(cfg.cmd_reads, 1, "PCI_COMMAND read once");
    assert_eq!(cfg.br_reads, 0, "root bus: no BRIDGE_CONTROL reads");
    assert_eq!(arb.count, 1);
    assert_eq!(arb.decode_count, 1);
    assert_eq!(arb.default, Some(0));
    let d = &arb.list[0];
    assert_eq!(d.decodes, 0x0f);
    assert_eq!(d.owns, vgaarb::VGA_RSRC_LEGACY_MASK);
    assert_eq!(d.locks, 0);
    assert!(d.bridge_has_one_vga);
    assert!(!d.is_firmware_default);
    assert!(d.registered);
    // golden strings: decodes=io+mem, owns=io+mem, locks=none
    assert_eq!(vgaarb::iostate_to_str(d.decodes), b"io+mem");
    assert_eq!(vgaarb::iostate_to_str(d.owns), b"io+mem");
    assert_eq!(vgaarb::iostate_to_str(d.locks), b"none");
}

/// A non-legacy first device reaches the integrated/discrete GPU
/// legs (:630-659) which need the ACPI video companion — explicit
/// out-of-model, never a fabricated boot decision.
#[test]
fn non_legacy_single_is_out_of_model() {
    let mut arb = VgaArb::new();
    let mut cfg = MockCfg::new(0x0002, 0); // MEM only
    let r = vgaarb::add_pci_device(&mut arb, &mut cfg, 0, 0, 0x08, &[], false);
    assert_eq!(r, Err(VgaErr::OutOfModel));
    assert_eq!(arb.count, 0);
    assert_eq!(arb.nevts, 0);
}

/// The bridge-forwarding walk: a leaf bridge WITHOUT
/// PCI_BRIDGE_CTL_VGA zeroes owns (:780-794) → the (single,
/// non-legacy-after-zeroing) device hits the same explicit
/// out-of-model leg. With the bit set, owns survives and the device
/// is the boot device with its ancestor chain retained.
#[test]
fn bridge_forwarding_leg() {
    let anc = [(0u8, 0x08u8)];
    let mut arb = VgaArb::new();
    let mut cfg = MockCfg::new(0x0003, 0x0000); // VGA forwarding OFF
    assert_eq!(
        vgaarb::add_pci_device(&mut arb, &mut cfg, 0, 1, 0x00, &anc, false),
        Err(VgaErr::OutOfModel)
    );
    assert_eq!(cfg.br_reads, 1);

    let mut arb = VgaArb::new();
    let mut cfg = MockCfg::new(0x0003, 0x0008); // VGA forwarding ON
    vgaarb::add_pci_device(&mut arb, &mut cfg, 0, 1, 0x00, &anc, false).unwrap();
    assert_eq!(arb.list[0].owns, vgaarb::VGA_RSRC_LEGACY_MASK);
    assert_eq!(arb.list[0].nanc, 1);
    assert_eq!(arb.default, Some(0));
}

/// Two root-bus VGA devices: the second is NOT the boot device (the
/// legacy incumbent wins early, :617-624), and upstream's
/// NULL==NULL bridge-hierarchy equality clears the FIRST device's
/// bridge_has_one_vga while the second (checked before list_add)
/// still prints "bridge control possible".
#[test]
fn second_root_vga_keeps_default_and_loses_bridge_flag() {
    let mut arb = VgaArb::new();
    let mut cfg = MockCfg::new(0x0003, 0);
    vgaarb::add_pci_device(&mut arb, &mut cfg, 0, 0, 0x08, &[], false).unwrap();
    vgaarb::add_pci_device(&mut arb, &mut cfg, 0, 0, 0x10, &[], false).unwrap();
    assert_eq!(
        &arb.events[..arb.nevts],
        &[
            VgaEvent::SettingBootVga {
                idx: 0,
                overriding: false
            },
            VgaEvent::BridgeControlPossible { idx: 0 },
            VgaEvent::DeviceAdded { idx: 0 },
            // no Setting event for device 1
            VgaEvent::BridgeControlPossible { idx: 1 },
            VgaEvent::DeviceAdded { idx: 1 },
        ]
    );
    assert_eq!(arb.count, 2);
    assert_eq!(arb.default, Some(0), "legacy incumbent kept");
    assert!(!arb.list[0].bridge_has_one_vga, "shared root marked");
    assert!(arb.list[1].bridge_has_one_vga);
}

/// Duplicate registration: upstream's `BUG_ON(1)` leg → explicit
/// Duplicate error, list untouched.
#[test]
fn duplicate_is_caught() {
    let mut arb = VgaArb::new();
    let mut cfg = MockCfg::new(0x0003, 0);
    vgaarb::add_pci_device(&mut arb, &mut cfg, 0, 0, 0x08, &[], false).unwrap();
    assert_eq!(
        vgaarb::add_pci_device(&mut arb, &mut cfg, 0, 0, 0x08, &[], false),
        Err(VgaErr::Duplicate)
    );
    assert_eq!(arb.count, 1);
    assert_eq!(arb.nevts, 3);
}

/// Firmware-default leg: an fw-default device is accepted as boot
/// device with no enables at all (:605-608), and afterwards every
/// other candidate is rejected at :596-603 (the default stays).
#[test]
fn firmware_default_supersedes_everything() {
    let mut arb = VgaArb::new();
    let mut cfg = MockCfg::new(0x0003, 0);
    // is_firmware_default = true: the boot decision comes from the
    // sysfb comparison, but owns STILL derives from PCI_COMMAND
    // (:774-778 runs unconditionally in add()).
    vgaarb::add_pci_device(&mut arb, &mut cfg, 0, 0, 0x08, &[], true).unwrap();
    assert_eq!(arb.list[0].owns, vgaarb::VGA_RSRC_LEGACY_MASK);
    assert!(arb.list[0].is_firmware_default);
    assert_eq!(arb.default, Some(0));
    // A later legacy device: the fw default short-circuits :596-603.
    vgaarb::add_pci_device(&mut arb, &mut cfg, 0, 0, 0x10, &[], false).unwrap();
    assert_eq!(arb.default, Some(0));
    assert_eq!(arb.list[1].owns, vgaarb::VGA_RSRC_LEGACY_MASK);
    // No Setting event for device 1, and it registers + prints the
    // added pair.
    let n_setting = arb.events[..arb.nevts]
        .iter()
        .filter(|e| matches!(e, VgaEvent::SettingBootVga { idx: 1, .. }))
        .count();
    assert_eq!(n_setting, 0);
}

/// iostate_to_str: the LEGACY mask ignores the normal bits (:63-76).
#[test]
fn iostate_strings() {
    assert_eq!(vgaarb::iostate_to_str(0x0f), b"io+mem");
    assert_eq!(vgaarb::iostate_to_str(0x01), b"io");
    assert_eq!(vgaarb::iostate_to_str(0x02), b"mem");
    assert_eq!(vgaarb::iostate_to_str(0x0c), b"none");
    assert_eq!(vgaarb::iostate_to_str(0x00), b"none");
}

/// pci_is_vga class pairs (include/linux/pci.h:794-802).
#[test]
fn vga_class_filter() {
    assert!(vgaarb::pci_is_vga_class(0x0300));
    assert!(vgaarb::pci_is_vga_class(0x0001));
    assert!(!vgaarb::pci_is_vga_class(0x0302)); // display controller
    assert!(!vgaarb::pci_is_vga_class(0x0600)); // host bridge
}
