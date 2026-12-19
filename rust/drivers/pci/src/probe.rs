//! F.9b-2: the PCI core objects + scan — `drivers/pci/probe.c`
//! (`pci_create_root_bus`, `pci_register_host_bridge`, the scan
//! machine, `pci_setup_device`, `__pci_read_base`, `pci_size`),
//! `drivers/pci/pci.c` (`pci_find_parent_resource`),
//! `drivers/pci/setup-res.c` (`pci_claim_resource`),
//! `drivers/pci/quirks.c` (`pci_do_fixups`, `quirk_io_region`,
//! `ich6_lpc_acpi_gpio`, `ich7_lpc_generic_decode`,
//! `pci_configure_extended_tags`), `drivers/pci/pci-driver.c`
//! (`pci_driver_init`) and `arch/x86/pci/fixup.c`
//! (`pci_fixup_video`), `arch/x86/pci/i386.c`
//! (`pcibios_resource_survey_bus` family) transcribed leg-by-line.
//! All citations line-verified against pinned v7.3.9 on 2026-12-19
//! (docs/design/f9-pci-notes.md §6).
//!
//! # Representation deviations (recorded)
//!
//! * `struct pci_dev`/`pci_bus`/`pci_host_bridge` are flat slot
//!   tables with fixed capacities. Upstream `kzalloc` + `list_head`
//!   ORDERING is preserved by ordered arrays (`dev_order` ==
//!   `bus->devices` list order == `devnr`-major, scan order).
//! * device/window/BAR resources ARE `ResourceTree` slots from
//!   allocation onward (upstream keeps BARs in `dev->resource[]`
//!   until `request_resource` links them; `parent == NIL` marks
//!   the unlinked state — the `r->parent` guards (:259) read
//!   identically through [`PciObjects::res_parent`]).
//! * `bus->ops` is the `RawOps` selector on `PciTable` (F.9b-1):
//!   conf1/conf2 this era; every config access in this window is
//!   <= reg 0xFF (cap walks included), so the ECAM ext-ops leg is
//!   not reached by probe.c traffic here.
//! * `pci_fixup_device` runs the HEADER section only. The EARLY
//!   section (quirks.c:204-209) has no vendor/device/class match
//!   for this VM's six devices (recorded — the section is other
//!   silicon's errata); the FINAL phase is gated OFF:
//!   `pci_apply_final_quirks` stays false until
//!   `pci_apply_final_quirks()`'s fs_initcall (quirks.c:221-
//!   224/:256/:259) — an honest era absence, never a skip. The
//!   model's fixup table holds exactly the two entries that PRINT
//!   in this window; the upstream sections' other entries cannot
//!   match these six devices' vendor/device/class triples (the
//!   table is matched faithfully — a non-matching device never
//!   sees a hook, exactly as upstream).
//! * `pci_bus_type` `match/probe/remove` (pci-driver.c `.match =
//!   pci_dev_match`): NO PCI driver registers before this window's
//!   device_adds — the bus drivers list is provably empty
//!   (endstate-gated), so those callbacks are never invoked; None
//!   is the recorded representation gap pending the `pci_driver`
//!   object (the F.8 bus-types-without-drivers pattern).
//! * `vga_default_device()` (vgaarb) is NULL this era:
//!   `vga_arb_device_init` is the #18 stream position (AFTER this
//!   window); the fixup's `!vga_default_device()` first leg
//!   therefore always passes (fixup.c:381) — recorded.
//! * `pci_bus_insert_busn_res` (the IORESOURCE_BUS window of #9)
//!   is modelled as a tree slot recorded on the bus; upstream
//!   inserts it under the `bus->parent->self` busn or the root —
//!   no observable effect in this window (silent leg; the payload
//!   gate asserts the recorded state).

use crate::direct;
use crate::{PciIo, PciPrint, PciTable, RawOps};
use base::devcore::DeviceInit;
use base::model::{BusType, ClassType, DeviceModel, Did, NONE};
use kobject::KobjectTable;
use resource::{ResourceTree, Rid, NIL as RNIL};

// --- pinned constants ------------------------------------------------------

/// include/uapi/linux/pci_regs.h (verified 2026-12-19).
pub const PCI_COMMAND: u8 = 0x04;
pub const PCI_STATUS: u8 = 0x06;
pub const PCI_CLASS_REVISION: u8 = 0x08;
pub const PCI_HEADER_TYPE: u8 = 0x0e;
pub const PCI_BASE_ADDRESS_0: u8 = 0x10;
pub const PCI_CAPABILITY_LIST: u8 = 0x34;
pub const PCI_ROM_ADDRESS: u8 = 0x30;
pub const PCI_BRIDGE_CONTROL: u8 = 0x3e;
pub const PCI_BRIDGE_CTL_VGA: u16 = 0x0008;
pub const PCI_STATUS_CAP_LIST: u16 = 0x0010;
pub const PCI_COMMAND_IO: u16 = 0x0001;
pub const PCI_COMMAND_MEMORY: u16 = 0x0002;
pub const PCI_COMMAND_DECODE_ENABLE: u16 = PCI_COMMAND_MEMORY | PCI_COMMAND_IO;
pub const PCI_HEADER_TYPE_MULTIFUNCTION: u8 = 0x80;
pub const PCI_HEADER_TYPE_BRIDGE: u8 = 0x01;
pub const PCI_BASE_ADDRESS_IO_MASK: u32 = !0x3;
pub const PCI_BASE_ADDRESS_MEM_MASK: u32 = !0xf;
pub const PCI_ROM_ADDRESS_MASK: u32 = 0xffff_f000;
pub const PCI_ROM_ADDRESS_ENABLE: u32 = 0x1;
/// capability layout: access.c pci_find_capability (ttl 48, pos >
/// PCI_CONFIG_SIZE 0x40); pci_regs.h cap ids + PCIe cap offsets.
pub const PCI_CAP_ID_EXP: u8 = 0x10;
pub const PCI_CONFIG_SIZE: u8 = 0x40;
pub const PCI_EXP_FLAGS: u8 = 2; // cap-relative word offset
pub const PCI_EXP_FLAGS_TYPE: u16 = 0x00f0;
pub const PCI_EXP_DEVCAP: u8 = 4; // cap-relative dword
pub const PCI_EXP_DEVCAP_EXT_TAG: u32 = 0x0000_0020;
pub const PCI_EXP_DEVCTL: u8 = 8; // cap-relative word
pub const PCI_EXP_DEVCTL_EXT_TAG: u16 = 0x0100;
/// quirks.c:862-870 (ICH LPC registers + enables).
pub const ICH_PMBASE: u8 = 0x40;
pub const ICH_ACPI_CNTL: u8 = 0x44;
pub const ICH6_ACPI_EN: u8 = 0x80;
pub const ICH6_GPIOBASE: u8 = 0x48;
pub const ICH6_GPIO_CNTL: u8 = 0x4c;
pub const ICH6_GPIO_EN: u8 = 0x10;
/// quirks.c:999-1002 (`ich7_lpc_generic_decode` reg set).
pub const ICH_LPC_DECODES: [u8; 4] = [0x84, 0x88, 0x8c, 0x90];
/// include/linux/pci.h PCI_ANY_ID.
pub const PCI_ANY_ID: u32 = 0xffff_ffff;
/// pci.h resource indices: STD 0..5, ROM 6, BRIDGE 13.
pub const PCI_STD_RESOURCE_END: usize = 5;
pub const PCI_ROM_RESOURCE: usize = 6;
pub const PCI_BRIDGE_RESOURCES: usize = 13;
pub const NRES: usize = PCI_BRIDGE_RESOURCES + 1;
/// This-VM q35 bus-0 geometry: 6 devices (golden-verified).
pub const NDEV: usize = 16;
pub const NWIN: usize = 16;

/// `pci_type_str` (probe.c:1978-2013): the PCIe device/port-type
/// string table; the conventional legs are the two constants.
pub const PCIE_TYPE_STR: [&[u8]; 11] = [
    b"PCIe Endpoint",
    b"PCIe Legacy Endpoint",
    b"PCIe unknown",
    b"PCIe unknown",
    b"PCIe Root Port",
    b"PCIe Switch Upstream Port",
    b"PCIe Switch Downstream Port",
    b"PCIe to PCI/PCI-X bridge",
    b"PCI/PCI-X to PCIe bridge",
    b"PCIe Root Complex Integrated Endpoint",
    b"PCIe Root Complex Event Collector",
];
pub const CONVENTIONAL_ENDPOINT: &[u8] = b"conventional PCI endpoint";

/// pci-driver.c `struct bus_type pci_bus_type` (the fields the F.8
/// model carries this era; match/probe/remove: recorded gap, see
/// the module docs).
pub static PCI_BUS_TYPE: BusType = BusType {
    name: b"pci",
    dev_name: None, // PCI devices always carry dev_set_name
    match_fn: None,
    probe: None,
    remove: None,
    driver_override: false,
};

/// probe.c:80-84 `struct class pcibus_class` (name "pci_bus" —
/// the dev_printk prefix for the bus device when it has no
/// bus_type: `pci_bus 0000:00: ` in the golden #9 lines).
pub static PCIBUS_CLASS: ClassType = ClassType { name: b"pci_bus" };

/// ≙ `pci_driver_init()` (pci-driver.c:1769-1790,
/// postcore_initcall): `bus_register(&pci_bus_type)` (+ the
/// CONFIG_PCIEPORTBUS pcie_port_bus_type leg recorded absent —
/// no pcie_port service device_adds this era — and
/// dma_debug_add_bus, a recorded no-op field leg).
pub fn pci_driver_init(model: &mut DeviceModel, tab: &mut KobjectTable) -> i32 {
    base::bus::bus_register(model, tab, &PCI_BUS_TYPE)
}

/// ≙ `pcibus_class_init()` (probe.c:89-92, postcore_initcall):
/// `class_register(&pcibus_class)`.
pub fn pcibus_class_init(model: &mut DeviceModel, tab: &mut KobjectTable) -> i32 {
    base::class::class_register(model, tab, &PCIBUS_CLASS)
}

// --- config access ---------------------------------------------------------

/// `pci_bus_read_config_*` via `bus->ops` (drivers/pci/access.c):
/// route to the F.9b-1 raw ops selected on `PciTable`. Another
/// selector is the honest -EINVAL (the caller's endstate gates
/// pin Conf1 before any scan).
pub fn cfg_read(t: &PciTable, io: &PciIo, bus: u32, devfn: u32, reg: u32, len: u8) -> (i32, u32) {
    match t.raw_pci_ops {
        RawOps::Conf1 => direct::conf1_read(io, 0, bus, devfn, reg, len),
        RawOps::Conf2 => direct::conf2_read(io, 0, bus, devfn, reg, len),
        _ => (-22, 0xffff_ffff),
    }
}

/// `pci_bus_write_config_*` via `bus->ops->write`.
pub fn cfg_write(
    t: &mut PciTable,
    io: &PciIo,
    bus: u32,
    devfn: u32,
    reg: u32,
    len: u8,
    val: u32,
) -> i32 {
    match t.raw_pci_ops {
        RawOps::Conf1 => direct::conf1_write(io, 0, bus, devfn, reg, len, val),
        RawOps::Conf2 => direct::conf2_write(io, 0, bus, devfn, reg, len, val),
        _ => -22,
    }
}

/// access.c `pci_bus_read_dev_vendor_id` → the generic leg
/// (:2575-2596, pinned): first read; POSSIBLE_ERROR/0/0xffff/
/// 0xffff0000 bail. The timeout msleep retry loop cannot engage
/// at boot for an instantly-answering q35 (and would print
/// "ready after %dms" — absent from golden); a second failed
/// read inside a would-be retry loop is out of model → false.
pub fn pci_bus_read_dev_vendor_id(t: &PciTable, io: &PciIo, bus: u32, devfn: u32) -> Option<u32> {
    let (rc, l) = cfg_read(t, io, bus, devfn, 0, 4);
    if rc != 0 {
        return None;
    }
    if l == 0xffff_ffff || l == 0x0000_0000 || l == 0x0000_ffff || l == 0xffff_0000 {
        return None;
    }
    Some(l)
}

// --- objects ---------------------------------------------------------------

/// One `struct resource` entry (the tree slot IS the resource;
/// `rid == RNIL` ≙ upstream's all-zero unallocated entry).
/// `flags` mirrors the tree slot's flags and carries upstream's
/// `res->flags` gate semantics: zeroed by `__pci_read_base`'s
/// `fail:` leg, gated by `if (res->flags)` before the print.
#[derive(Clone, Copy)]
pub struct DevRes {
    pub rid: Rid,
    pub flags: u64,
    pub start: u64,
    pub end: u64,
}

pub const DEVRES_ZERO: DevRes = DevRes {
    rid: RNIL,
    flags: 0,
    start: 0,
    end: 0,
};

/// One `struct pci_dev` (the fields this era's legs touch).
#[derive(Clone, Copy)]
pub struct PciDevRec {
    pub used: bool,
    pub devfn: u8,
    pub vendor: u16,
    pub device: u16,
    pub class: u32, // ≙ dev->class (upper 3 bytes), probe.c:2071
    pub revision: u8,
    pub hdr_type: u8, // FIELD_GET(PCI_HEADER_TYPE_MASK) :2038
    pub multifunction: bool,
    pub is_added: bool,
    pub pcie_cap: u8, // ≙ dev->pcie_cap_reg (0 = not PCIe)
    pub pcie_type: u8,
    pub cfg_size: u32,
    pub ext_tag_set: bool, // DEVCTL EXT_TAG after configure
    pub rom_base_reg: u8,  // ≙ dev->rom_base_reg (0 = no ROM leg)
    pub name: [u8; 16],    // ≙ dev_name "%04x:%02x:%02x.%d"
    pub name_len: u8,
    pub res: [DevRes; NRES],
    pub did: Did, // the F.8 driver-model device (NONE pre-add)
}

pub const PCIDEV_ZERO: PciDevRec = PciDevRec {
    used: false,
    devfn: 0,
    vendor: 0,
    device: 0,
    class: 0,
    revision: 0,
    hdr_type: 0,
    multifunction: false,
    is_added: false,
    pcie_cap: 0,
    pcie_type: 0,
    cfg_size: 0,
    ext_tag_set: false,
    rom_base_reg: 0,
    name: [0; 16],
    name_len: 0,
    res: [DEVRES_ZERO; NRES],
    did: NONE,
};

/// One root bus + its host bridge (single root this era).
pub struct PciObjects {
    pub ready: bool,
    pub domain: u16,
    pub busnr: u8,
    pub bus_end: u8,
    pub bridge_did: Did,
    pub bus_did: Did,
    /// ≙ `bus->resources` (the `pci_bus_add_resource` list-append,
    /// bus.c:64-76) — the window tree slots in append order
    /// (windows themselves are UNLINKED from the global roots —
    /// verified era fact, i386.c:236-249 touches bridge self-res
    /// only).
    pub wins: [Rid; NWIN],
    pub nwin: usize,
    /// ≙ `bus->busn_res` (the [bus 00-ff] entry of #9).
    pub busn_rid: Rid,
    pub devs: [PciDevRec; NDEV],
    /// The device slots in `bus->devices` order.
    pub dev_order: [usize; NDEV],
    pub ndev: usize,
    /// The `pci_do_fixups` header-phase hook count actually run
    /// across all devices (endstate gate input).
    pub fixups_run: usize,
    /// ≙ `struct pci_host_bridge`'s native-control bits — the
    /// OSC_OWNER decode of `root->osc_control_set`
    /// (acpi_pci_root_create, pci_root.c:1070-1082). Set once by
    /// [`PciObjects::host_bridge_osc_owner`] between
    /// `pci_create_root_bus` and the "OS native features" print.
    pub native_shpc_hotplug: bool,
    pub native_pcie_hotplug: bool,
    pub native_pme: bool,
    pub native_aer: bool,
    pub native_ltr: bool,
    pub native_dpc: bool,
}

impl PciObjects {
    pub const NEW: PciObjects = PciObjects {
        ready: false,
        domain: 0,
        busnr: 0,
        bus_end: 0,
        bridge_did: NONE,
        bus_did: NONE,
        wins: [RNIL; NWIN],
        nwin: 0,
        busn_rid: RNIL,
        devs: [PCIDEV_ZERO; NDEV],
        dev_order: [0; NDEV],
        ndev: 0,
        fixups_run: 0,
        native_shpc_hotplug: false,
        native_pcie_hotplug: false,
        native_pme: false,
        native_aer: false,
        native_ltr: false,
        native_dpc: false,
    };

    /// `≙ res->parent` for a device resource: the tree slot's
    /// parent link (window slot when claimed; RNIL when free).
    pub fn res_parent(&self, tree: &ResourceTree, r: &DevRes) -> Rid {
        if r.rid == RNIL {
            return RNIL;
        }
        tree.parent(r.rid)
    }

    /// ≙ `pci_get_slot(bus, devfn)` (search.c) over the devices
    /// list.
    pub fn get_slot(&self, devfn: u8) -> Option<usize> {
        (0..self.ndev).find(|k| {
            self.devs[self.dev_order[*k]].used && self.devs[self.dev_order[*k]].devfn == devfn
        })
    }

    /// `%04x:%02x` (bus/bridge names; probe.c:1036/:1063).
    pub fn format_busname(domain: u16, bus: u8, out: &mut [u8; 8]) -> usize {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut n = 0usize;
        for k in (0..4u32).rev() {
            out[n] = HEX[((domain >> (4 * k)) & 0xf) as usize];
            n += 1;
        }
        out[n] = b':';
        n += 1;
        for k in (0..2u32).rev() {
            out[n] = HEX[((bus >> (4 * k)) & 0xf) as usize];
            n += 1;
        }
        n
    }

    /// `%04x:%02x:%02x.%d` (dev_set_name, probe.c:2064-2066).
    pub fn format_devname(domain: u16, bus: u8, devfn: u8, out: &mut [u8; 16]) -> usize {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut n = 0usize;
        for k in (0..4u32).rev() {
            out[n] = HEX[((domain >> (4 * k)) & 0xf) as usize];
            n += 1;
        }
        out[n] = b':';
        n += 1;
        for k in (0..2u32).rev() {
            out[n] = HEX[((bus >> (4 * k)) & 0xf) as usize];
            n += 1;
        }
        out[n] = b':';
        n += 1;
        // `%02x` of PCI_SLOT (HEX: 00:1f.0, never 00:31.0).
        let slot = (devfn >> 3) as usize;
        out[n] = HEX[(slot >> 4) & 0xf];
        n += 1;
        out[n] = HEX[slot & 0xf];
        n += 1;
        out[n] = b'.';
        n += 1;
        out[n] = b'0' + (devfn & 7); // `%d` of PCI_FUNC
        n + 1
    }

    /// The OSC_OWNER decode of `acpi_pci_root_create`
    /// (pci_root.c:1064-1070): each native-control bit the platform
    /// did NOT grant is CLEARED — the pinned macro is
    /// `if (!(ctrl & bit)) flag = 0;` (pci_root.c:996-1000), acting
    /// on the all-1 defaults from `pci_init_host_bridge`
    /// (probe.c:672-677). Bit values are the OSC_PCI_* control
    /// constants (include/linux/acpi.h:600-616; the ACPI-side
    /// negotiator in drivers/acpi/acpi-parse/src/osc.rs uses the
    /// same layout).
    pub fn host_bridge_osc_owner(&mut self, ctrl: u32) {
        if ctrl & 0x1 == 0 {
            // OSC_PCI_EXPRESS_NATIVE_HP_CONTROL
            self.native_pcie_hotplug = false;
        }
        if ctrl & 0x2 == 0 {
            // OSC_PCI_SHPC_NATIVE_HP_CONTROL
            self.native_shpc_hotplug = false;
        }
        if ctrl & 0x4 == 0 {
            // OSC_PCI_EXPRESS_PME_CONTROL
            self.native_pme = false;
        }
        if ctrl & 0x8 == 0 {
            // OSC_PCI_EXPRESS_AER_CONTROL
            self.native_aer = false;
        }
        if ctrl & 0x20 == 0 {
            // OSC_PCI_EXPRESS_LTR_CONTROL
            self.native_ltr = false;
        }
        if ctrl & 0x80 == 0 {
            // OSC_PCI_EXPRESS_DPC_CONTROL
            self.native_dpc = false;
        }
    }
}

/// `pci_resource_name` (pci.c:813-828): "BAR 0".."BAR 5", "ROM",
/// and the bridge-window names (the quirk stash index 13 →
/// "Bridge"). Returns the name bytes for a resource index.
pub fn pci_resource_name(idx: usize, out: &mut [u8; 8]) -> &[u8] {
    if idx < 6 {
        out[0] = b'B';
        out[1] = b'A';
        out[2] = b'R';
        out[3] = b' ';
        out[4] = b'0' + idx as u8;
        &out[..5]
    } else if idx == PCI_ROM_RESOURCE {
        b"ROM"
    } else {
        b"Bridge"
    }
}

// --- pci_create_root_bus ---------------------------------------------------

/// A `_CRS`-derived window pre-coalescing (the payload's ACPI leg
/// supplies the flags — kind | `IORESOURCE_WINDOW` iff the _CRS
/// descriptor is producer (acpi Decode=Producer ⇒ WINDOW,
/// acpi.c:acpi_decode_space), and the final `IORESOURCE_BUS` spec
/// from `root->secondary`; the `offset` field of the upstream
/// `resource_list_entry` is always 0 on this firmware — recorded
/// with the identity bus<->resource translation).
#[derive(Clone, Copy)]
pub struct WindowSpec {
    /// The resource flags (kind, maybe WINDOW; BUS for busn).
    pub flags: u64,
    pub start: u64,
    pub end: u64,
}

const WS_DEAD: WindowSpec = WindowSpec {
    flags: 0,
    start: 0,
    end: 0,
};

/// ≙ `pci_create_root_bus()` (probe.c:1239-1264) +
/// `pci_register_host_bridge()` (:995-1160), single-root era:
/// name the bridge `pci%04x:%02x` (:1036-1037) and `device_add`
/// with parent NULL (:1045, pci_root.c:1045); name the bus
/// `%04x:%02x` (:1063), attach `pcibus_class`, parent = bridge
/// (:1060-1061), `device_register` (:1066); the #8 line from the
/// `!parent` pr_info leg (:1077-1080); the coalesce loop
/// (:1089-1106); per window: `pci_bus_add_resource` list-append
/// (bus.c:64-76) + the #9 `%pR` print (:1141); the bus-number
/// resource last (the payload appended `root->secondary` in
/// `acpi_pci_root_add`, pci_root.c) through
/// `pci_bus_insert_busn_res` (recorded: slot only, silent).
#[allow(clippy::too_many_arguments)]
pub fn pci_create_root_bus(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    domain: u16,
    busnr: u8,
    bus_end: u8,
    windows: &[WindowSpec],
) -> i32 {
    o.ready = true;
    o.domain = domain;
    o.busnr = busnr;
    o.bus_end = bus_end;
    // pci_init_host_bridge :672-677: every native-control bit
    // starts 1; the OSC_OWNER decode in acpi_pci_root_create later
    // CLEARS the ones the platform did not grant (the pinned macro
    // is `if (!(ctrl & bit)) flag = 0;`, pci_root.c:996-1000).
    o.native_shpc_hotplug = true;
    o.native_pcie_hotplug = true;
    o.native_pme = true;
    o.native_aer = true;
    o.native_ltr = true;
    o.native_dpc = true;

    // :1036-1037 dev_set_name(bridge) "pci%04x:%02x"; :1045
    // device_add (parent NULL).
    let mut bname = [0u8; 16];
    bname[0] = b'p';
    bname[1] = b'c';
    bname[2] = b'i';
    let mut nb = 3usize;
    let mut tmp = [0u8; 8];
    let nt = PciObjects::format_busname(domain, busnr, &mut tmp);
    bname[3..3 + nt].copy_from_slice(&tmp[..nt]);
    nb += nt;
    let (bdid, err) = model.device_register(
        tab,
        &DeviceInit {
            name: Some(&bname[..nb]),
            parent: NONE,
            bus: None, // host-bridge device: no bus_type
            class: None,
            platform: None,
            has_release: true,
            id: 0,
            kobj_parent: kobject::NIL,
            offline: false,
            offline_disabled: false,
        },
    );
    if err != 0 {
        return err; // :1046-1047 goto free
    }
    o.bridge_did = bdid;

    // :1060-1066: class pcibus_class, parent = bridge, name
    // "%04x:%02x", device_register.
    let mut gname = [0u8; 8];
    let ng = PciObjects::format_busname(domain, busnr, &mut gname);
    let (gdid, err) = model.device_register(
        tab,
        &DeviceInit {
            name: Some(&gname[..ng]),
            parent: bdid,
            bus: None, // pcibus is a CLASS here; bus_type-less
            class: Some(&PCIBUS_CLASS),
            platform: None,
            has_release: true, // release_pcibus_dev (probe.c:85)
            id: 0,
            kobj_parent: kobject::NIL,
            offline: false,
            offline_disabled: false,
        },
    );
    if err != 0 {
        return err;
    }
    o.bus_did = gdid;

    // :1077-1080 (parent NULL → pr_info) #8.
    t.push_print(PciPrint::HostBridgeToBus { domain, bus: busnr });

    // :1089-1106 coalesce: single forward pass — each entry
    // compared to its NEXT; full-flags equality (offset equality is
    // trivial, both 0) and adjacency merge `res` INTO `next`
    // (:1102), the merge-marker zeroing kills `res` (:1103-1104);
    // the iterator then stands on the grown `next` so runs of 3+
    // coalesce in the one pass. Operate on a working copy.
    let mut ws = [WS_DEAD; NWIN];
    let n = windows.len();
    if n > NWIN {
        return -28; // -ENOSPC capacity (caller gate: out of model)
    }
    ws[..n].copy_from_slice(&windows[..n]);
    let mut i = 0usize;
    while i + 1 < n {
        if ws[i].flags == ws[i + 1].flags && ws[i].end + 1 == ws[i + 1].start {
            ws[i + 1].start = ws[i].start;
            ws[i] = WS_DEAD;
        }
        i += 1;
    }

    // :1109-1144 initial resources: dead markers released (:1112-
    // 1116), windows appended + printed. The bus resource is
    // appended LAST by the payload's acpi side (root->secondary);
    // the payload passes it as the final `IORESOURCE_BUS` spec —
    // :1127 pci_bus_insert_busn_res for it, else :1130
    // pci_bus_add_resource; #9 print :1141 for every live entry
    // (the PRINT carries the list entry's flags; the busn SLOT
    // carries the busn_res state incl. PCI_FIXED per :3327).
    for w in ws[..n].iter() {
        if w.flags == 0 && w.start == 0 && w.end == 0 {
            continue; // :1112-1116 release_resource + destroy
        }
        if w.flags & resource::IORESOURCE_BUS != 0 {
            // :1127-1128 pci_bus_insert_busn_res(bus, bus->number,
            // res->end): busn_res := [busnr..end]
            // BUS|PCI_FIXED (:3319-3327), requested under the
            // domain busn root (:3326 get_pci_domain_busn_res) —
            // the domain root is unmodelled (its only consumers
            // are bus rescan/hotplug, outside this era), so the
            // slot stands parentless; conflict leg (:3332-3336)
            // cannot fire (single root).
            o.busn_rid = tree.new_resource(
                w.start,
                w.end,
                b"PCI busn",
                resource::IORESOURCE_BUS | resource::IORESOURCE_PCI_FIXED,
                0,
            );
        } else {
            if o.nwin >= NWIN {
                return -28;
            }
            o.wins[o.nwin] =
                tree.new_resource(w.start, w.end, b"PCI host bridge window", w.flags, 0);
            o.nwin += 1;
        }
        // :1133-1141: offset == 0 on this firmware → no
        // " (bus address ...)" suffix (the q35 hose offsets are
        // 0, arch/x86/pci/common.c pcibios_resource_to_bus).
        t.push_print(PciPrint::RootBusResource {
            start: w.start,
            end: w.end,
            flags: w.flags,
        });
    }

    // :1148-1150 pci_root_buses list add (single-root static
    // state — `o.ready` above is the model representation).
    0
}

// --- scan machine ----------------------------------------------------------

/// `pci_find_capability` (pci.c:467-476) =
/// `__pci_bus_find_cap_start` (pci.c:428-446: STATUS cap-list bit,
/// the header-type-selected start register) + the
/// `PCI_FIND_NEXT_CAP` walk (pci.h:139-171: ttl 48, break under
/// `PCI_STD_HEADER_SIZEOF` 64, ALIGN_DOWN to 4, break on id 0xff,
/// match id, else follow `PCI_CAP_LIST_NEXT`). Returns the cap
/// register offset, or 0.
pub fn find_cap(t: &PciTable, io: &PciIo, bus: u8, devfn: u8, hdr_type: u8, want: u8) -> u8 {
    let (rc, status) = cfg_read(t, io, bus as u32, devfn as u32, PCI_STATUS as u32, 2);
    if rc != 0 || status & (PCI_STATUS_CAP_LIST as u32) == 0 {
        return 0;
    }
    let start: u8 = match hdr_type {
        0x00 | 0x01 => PCI_CAPABILITY_LIST, // NORMAL / BRIDGE
        0x02 => 0x14,                       // PCI_CB_CAPABILITY_LIST
        _ => return 0,
    };
    let (rc, posw) = cfg_read(t, io, bus as u32, devfn as u32, start as u32, 1);
    if rc != 0 {
        return 0;
    }
    let mut pos = posw as u8;
    let mut ttl = 48i32; // PCI_FIND_CAP_TTL (pci.h:19)
    let mut found = 0u8;
    while ttl > 0 {
        ttl -= 1;
        if pos < 64 {
            // PCI_STD_HEADER_SIZEOF
            break;
        }
        pos &= !3u8; // ALIGN_DOWN(__pos, 4)
        let (_, ent) = cfg_read(t, io, bus as u32, devfn as u32, pos as u32, 2);
        let id = (ent & 0xff) as u8;
        if id == 0xff {
            break;
        }
        if id == want {
            found = pos;
            break;
        }
        pos = ((ent >> 8) & 0xff) as u8; // PCI_CAP_LIST_NEXT
    }
    found
}

/// ≙ `set_pcie_port_type` (probe.c:2137-2150: pcie_cap_reg/
/// pcie_type reads feeding `pci_is_pcie`/`pci_pcie_type`, which
/// `pci_type_str` and `pci_configure_extended_tags` consume; the
/// pcie_get_readrq/flow-control legs are silent QoS state,
/// recorded absent).
pub fn set_pcie_port_type(o: &mut PciDevRec, t: &PciTable, io: &PciIo, bus: u8, devfn: u8) {
    let cap = find_cap(t, io, bus, devfn, o.hdr_type, PCI_CAP_ID_EXP);
    if cap == 0 {
        return;
    }
    o.pcie_cap = cap;
    let (rc, flags) = cfg_read(
        t,
        io,
        bus as u32,
        devfn as u32,
        cap as u32 + PCI_EXP_FLAGS as u32,
        2,
    );
    if rc == 0 {
        o.pcie_type = ((flags & (PCI_EXP_FLAGS_TYPE as u32)) >> 4) as u8;
    }
}

/// ≙ `pci_type_str` (probe.c:1978-2013).
pub fn pci_type_str(o: &PciDevRec) -> &'static [u8] {
    if o.pcie_cap != 0 {
        let i = o.pcie_type as usize;
        if i < PCIE_TYPE_STR.len() {
            return PCIE_TYPE_STR[i];
        }
        return b"PCIe unknown";
    }
    match o.hdr_type {
        0x00 => CONVENTIONAL_ENDPOINT,
        PCI_HEADER_TYPE_BRIDGE => b"conventional PCI bridge",
        0x02 => b"CardBus bridge",
        _ => b"conventional PCI",
    }
}

/// `pci_size` (probe.c:94-115): `size = mask & maxbase`, its
/// lowest set bit (the decode size), and the all-1s-BAR validity
/// guard (:109-112).
pub fn pci_size(base: u64, maxbase: u64, mask: u64) -> u64 {
    let mut size = mask & maxbase; // the significant bits
    if size == 0 {
        return 0;
    }
    size &= !(size - 1); // lowest set bit = the extent
                         // base == maxbase is only valid if the BAR was programmed
                         // with all 1s across the whole mask:
    if base == maxbase && ((base | (size - 1)) & mask) != mask {
        return 0;
    }
    size
}

/// probe.c `pci_setup_device` (:2025-2115+): header/class/name
/// legs + `set_pcie_port_type` BEFORE the print, the #11
/// `pci_info` ([:%04x:%04x] type %02x class %#08x %s) as a ring
/// event, then `pci_read_bases(dev, 6, PCI_ROM_ADDRESS)` (:2118).
/// `hdr_type != NORMAL` devices reach the bridge legs upstream —
/// the caller's geometry gate pins bus 0 as endpoint-only
/// (golden: no header-1 devices), and this fn reports it.
#[allow(clippy::too_many_arguments)]
pub fn pci_setup_device(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    io: &PciIo,
    slot_i: usize,
    bus: u8,
    devfn: u8,
    l0: u32,
) -> Result<(), i32> {
    let d = &mut o.devs[slot_i];
    d.used = true;
    d.devfn = devfn;
    d.vendor = (l0 & 0xffff) as u16; // :2616
    d.device = ((l0 >> 16) & 0xffff) as u16; // :2617

    // :2032-2040 pci_hdr_type byte read (+ MFD bit).
    let (rc, hdw) = cfg_read(t, io, bus as u32, devfn as u32, PCI_HEADER_TYPE as u32, 1);
    if rc != 0 {
        return Err(-22);
    }
    d.hdr_type = hdw as u8 & 0x7f;
    d.multifunction = hdw as u8 & PCI_HEADER_TYPE_MULTIFUNCTION != 0;

    // set_pcie_port_type runs BEFORE the device line (probe.c:2041).
    set_pcie_port_type(d, t, io, bus, devfn);

    // :2064-2066 dev_set_name.
    d.name_len = PciObjects::format_devname(o.domain, bus, devfn, &mut d.name) as u8;

    // :2068-2071 class dword (revision + 3-byte class).
    let (rc, class) = cfg_read(
        t,
        io,
        bus as u32,
        devfn as u32,
        PCI_CLASS_REVISION as u32,
        4,
    );
    if rc != 0 {
        return Err(-22);
    }
    d.revision = (class & 0xff) as u8;
    d.class = class >> 8;

    // :2075 cfg_size: PCIe devices answer 4096 (the ext-space test
    // leg pci_cfg_space_size_ext reads reg 0x100 — pinned: for
    // this VM the aliased/invalid legs never fire; recorded to
    // 256 for conventional, 4096 for PCIe without a live 0x100
    // probe — no model consumer reads it).
    d.cfg_size = if d.pcie_cap != 0 { 4096 } else { 256 };

    // :2088 pci_fixup_device(pci_fixup_early, dev) — recorded
    // no-op legs for these six devices (module docs).

    // :2094-2096 the #11 print (name prefix rides the payload's
    // device-prefix renderer; the ring carries the fields).
    t.push_print(PciPrint::DevAnnounce {
        name: d.name,
        name_len: d.name_len,
        vendor: d.vendor,
        device: d.device,
        hdr_type: d.hdr_type,
        class: d.class,
        type_str: type_str_id(pci_type_str(d)),
    });

    // :2100 re-read class (fixups may change it) — no early fixup
    // matched (recorded), so the print above used the same class.

    // :2118 pci_read_bases(dev, PCI_STD_NUM_BARS, PCI_ROM_ADDRESS)
    // — the header-0 leg only; a header-1 device reaches the
    // bridge-window reads + child scan (out of model per the
    // caller's geometry gate):
    if d.hdr_type != 0 {
        return Err(-5); // EIO: caller fails loud (never on q35)
    }
    pci_read_bases(o, t, tree, io, slot_i, bus, devfn);
    Ok(())
}

/// The `pci_type_str` table id for the ring (the byte-exact text
/// lives crate-side; the renderer maps id → the pinned
/// `PCIE_TYPE_STR` entry / the conventional constant; `Pcie(0xff)`
/// is the "PCIe unknown" marker).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TypeStr {
    Pcie(u8),
    ConventionalEndpoint,
}

pub fn type_str_id(s: &[u8]) -> TypeStr {
    if s == CONVENTIONAL_ENDPOINT {
        return TypeStr::ConventionalEndpoint;
    }
    for (i, v) in PCIE_TYPE_STR.iter().enumerate() {
        if *v == s {
            return TypeStr::Pcie(i as u8);
        }
    }
    TypeStr::Pcie(0xff) // "PCIe unknown" marker
}

/// probe.c `__pci_size_bars` (:166-180, std + ROM variants):
/// read / write-mask / read-size / restore, per BAR, under the
/// caller's decode-disable window.
#[allow(clippy::too_many_arguments)]
fn pci_size_bars(
    t: &mut PciTable,
    io: &PciIo,
    bus: u8,
    devfn: u8,
    mut pos: u8,
    count: usize,
    rom: bool,
    sizes: &mut [u32],
) {
    let mask = if rom {
        PCI_ROM_ADDRESS_MASK
    } else {
        0xffff_ffff
    };
    for sz in sizes.iter_mut().take(count) {
        let (rc, orig) = cfg_read(t, io, bus as u32, devfn as u32, pos as u32, 4);
        if rc != 0 {
            *sz = 0;
            pos += 4;
            continue;
        }
        cfg_write(t, io, bus as u32, devfn as u32, pos as u32, 4, mask);
        let (rc, v) = cfg_read(t, io, bus as u32, devfn as u32, pos as u32, 4);
        *sz = if rc == 0 { v } else { 0 };
        cfg_write(t, io, bus as u32, devfn as u32, pos as u32, 4, orig);
        pos += 4;
    }
}

/// ≙ `__pci_read_base` (probe.c:206-327, the pinned 7.3.9 shape
/// `(dev, type, res, pos, sizes)`): `res->name = pci_name(dev)`
/// (:210 — the tree slot takes the DEVICE name, not "BAR n"; the
/// print label is `pci_resource_name`, :208), the config dword
/// read + `PCI_POSSIBLE_ERROR` guards (:212-228), the
/// `decode_bar`/ROM flag legs (:231-251), the MEM_64 upper-half
/// merge (:253-258: read `pos+4`, `l64 |= l<<32`,
/// `sz64 |= sizes[1]<<32`, `mask64 |= ~0<<32`), `pci_size` (:262),
/// the `sizeof`-gated >4GB legs (:270-287 — compiled out on
/// x86-64 where `pci_bus_addr_t`/`resource_size_t` are u64,
/// pinned), the identity bus<->resource round-trip (:291-309 —
/// the q35 hose offsets are 0 (common.c
/// `pcibios_resource_to_bus`), so `resource_to_bus(bus_to_resource
/// (A)) == A` holds by construction and the `IORESOURCE_UNSET`
/// mismatch leg cannot fire; recorded with F.9b-1's identity-map
/// record), the `fail:` zeroing (:316-317) and the `if
/// (res->flags)` print (:319-321). Returns true iff the resource
/// came out 64-bit (the caller's `pos +=` skip, :322).
#[allow(clippy::too_many_arguments)]
fn pci_read_base(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    io: &PciIo,
    bus: u8,
    devfn: u8,
    slot_i: usize,
    res_idx: usize,
    pos: u8,
    sz0: u32,
    sz1: u32,
    is_rom: bool,
) -> bool {
    // :209 res->name = pci_name(dev) — snapshot for the slot name
    // (borrow split).
    let mut nm = [0u8; 16];
    let nn = o.devs[slot_i].name_len as usize;
    nm[..nn].copy_from_slice(&o.devs[slot_i].name[..nn]);

    // :212-213 the BAR read (the sizes[] array is the caller's
    // __pci_size_bars pre-read).
    let (rc, l0) = cfg_read(t, io, bus as u32, devfn as u32, pos as u32, 4);
    let mut l = if rc == 0 { l0 } else { 0xffff_ffff };
    let mut sz = sz0;
    // :219-228 the two PCI_POSSIBLE_ERROR guards.
    if sz == 0xffff_ffff {
        sz = 0;
    }
    if l == 0xffff_ffff {
        l = 0;
    }

    let mut flags: u64;
    let (mut l64, mut sz64, mut mask64);
    if !is_rom {
        // :231-240 decode_bar + masks (IO_SPACE_LIMIT = 0xffff).
        flags = if l & 1 != 0 {
            resource::IORESOURCE_IO
        } else {
            let mut f = resource::IORESOURCE_MEM;
            if l & 8 != 0 {
                f |= resource::IORESOURCE_PREFETCH;
            }
            if (l & 6) == 4 {
                f |= resource::IORESOURCE_MEM_64;
            }
            f
        };
        flags |= resource::IORESOURCE_SIZEALIGN; // :232
        if flags & resource::IORESOURCE_IO != 0 {
            l64 = (l & PCI_BASE_ADDRESS_IO_MASK) as u64;
            sz64 = (sz & PCI_BASE_ADDRESS_IO_MASK) as u64;
            mask64 = (PCI_BASE_ADDRESS_IO_MASK & 0xffff) as u64;
        } else {
            l64 = (l & PCI_BASE_ADDRESS_MEM_MASK) as u64;
            sz64 = (sz & PCI_BASE_ADDRESS_MEM_MASK) as u64;
            mask64 = PCI_BASE_ADDRESS_MEM_MASK as u64;
        }
    } else {
        // :241-250 the ROM leg — flags pre-set by the caller
        // (:372-373), |= ROM_ENABLE iff the enable bit, ROM mask.
        flags = o.devs[slot_i].res[res_idx].flags;
        if l & PCI_ROM_ADDRESS_ENABLE != 0 {
            flags |= resource::IORESOURCE_ROM_ENABLE;
        }
        l64 = (l & PCI_ROM_ADDRESS_MASK) as u64;
        sz64 = (sz & PCI_ROM_ADDRESS_MASK) as u64;
        mask64 = PCI_ROM_ADDRESS_MASK as u64;
    }

    // :253-258 MEM_64: merge the upper half (register pos+4,
    // sizes[1]) into the 64-bit computation.
    if flags & resource::IORESOURCE_MEM_64 != 0 {
        let (rc, lhi) = cfg_read(t, io, bus as u32, devfn as u32, pos as u32 + 4, 4);
        let lhi = if rc == 0 { lhi } else { 0xffff_ffff };
        l64 |= (lhi as u64) << 32;
        sz64 |= (sz1 as u64) << 32;
        mask64 |= !0u64 << 32;
    }

    // :260-266 the fail legs (`fail: res->flags = 0`).
    if sz64 == 0 {
        o.devs[slot_i].res[res_idx].flags = 0;
        return false;
    }
    let sz64 = pci_size(l64, sz64, mask64);
    if sz64 == 0 {
        // :263 the FW_BUG "invalid; can't size" print leg is OUT
        // OF MODEL (golden has none; the payload renderer
        // panic-gates such a ring event — the crate never emits
        // one and fails honestly instead).
        o.devs[slot_i].res[res_idx].flags = 0;
        return false;
    }
    // :291-309: identity bus->resource translation (q35 hose
    // offset 0 — the `inverted_region.start != region.start`
    // UNSET leg cannot fire; see the doc note).
    let start = l64;
    let end = l64 + sz64 - 1;

    let r = &mut o.devs[slot_i].res[res_idx];
    r.flags = flags;
    r.start = start;
    r.end = end;
    // The resource's tree slot (unlinked): the CLAIM legs
    // (pcibios_resource_survey_bus) link it. Storage deviation:
    // upstream's resources are inline in pci_dev; here the slot
    // IS the resource (allocated at fill time).
    if r.rid == RNIL {
        r.rid = tree.new_resource(start, end, &nm[..nn], flags, 0);
    } else {
        tree.set_range(r.rid, start, end);
        tree.set_flags(r.rid, flags);
        tree.set_name(r.rid, &nm[..nn]);
    }

    // :319-321 `if (res->flags) pci_info("%s %pR")` — the #12/#13
    // print (label = pci_resource_name).
    let mut nbuf = [0u8; 8];
    let lbl = pci_resource_name(res_idx, &mut nbuf);
    let mut nmarr = [0u8; 8];
    nmarr[..lbl.len()].copy_from_slice(lbl);
    t.push_print(PciPrint::DevResource {
        name: nm,
        name_len: nn as u8,
        res_name: nmarr,
        res_name_len: lbl.len() as u8,
        start,
        end,
        flags,
    });
    flags & resource::IORESOURCE_MEM_64 != 0
}

/// ≙ `pci_read_bases` (probe.c:329-378, header-0 call :2118 with
/// howmany=6, rom=PCI_ROM_ADDRESS): the `non_compliant_bars` /
/// `is_virtfn` early outs (never set for this VM's six devices —
/// recorded), the decode-disable wrap (:341-349, "No printks
/// while decoding is disabled"), `__pci_size_stdbars` +
/// `__pci_size_rom` (:166-190/:350-352), the decode restore
/// (:353-356), the BAR loop `pos += __pci_read_base(...)`
/// (:358-367), and the ROM leg with the pre-set flags +
/// `rom_base_reg` (:369-377).
fn pci_read_bases(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    io: &PciIo,
    slot_i: usize,
    bus: u8,
    devfn: u8,
) {
    // :341-349 the "No printks while decoding is disabled" wrap.
    let (rc, cmd) = cfg_read(t, io, bus as u32, devfn as u32, PCI_COMMAND as u32, 2);
    let cmd = if rc == 0 { cmd as u16 } else { 0 };
    if cmd & PCI_COMMAND_DECODE_ENABLE != 0 {
        cfg_write(
            t,
            io,
            bus as u32,
            devfn as u32,
            PCI_COMMAND as u32,
            2,
            (cmd & !PCI_COMMAND_DECODE_ENABLE) as u32,
        );
    }
    let mut stdbars = [0u32; 6]; // PCI_STD_NUM_BARS
    pci_size_bars(
        t,
        io,
        bus,
        devfn,
        PCI_BASE_ADDRESS_0,
        6,
        false,
        &mut stdbars,
    );
    let mut rombar = [0u32; 1];
    pci_size_bars(t, io, bus, devfn, PCI_ROM_ADDRESS, 1, true, &mut rombar);
    if cmd & PCI_COMMAND_DECODE_ENABLE != 0 {
        cfg_write(
            t,
            io,
            bus as u32,
            devfn as u32,
            PCI_COMMAND as u32,
            2,
            cmd as u32,
        );
    }

    // :358-367: `for (pos = 0; pos < 6; pos++) pos +=
    // __pci_read_base(dev, pci_bar_unknown, res, reg,
    // &stdbars[pos])`.
    let mut pos = 0usize;
    while pos < 6 {
        let reg = PCI_BASE_ADDRESS_0 + (pos as u8) * 4;
        let sz1 = if pos + 1 < 6 { stdbars[pos + 1] } else { 0 };
        let is64 = pci_read_base(
            o,
            t,
            tree,
            io,
            bus,
            devfn,
            slot_i,
            pos,
            reg,
            stdbars[pos],
            sz1,
            false,
        );
        pos += if is64 { 2 } else { 1 };
    }

    // :369-377 the ROM leg: pre-set flags, rom_base_reg.
    o.devs[slot_i].rom_base_reg = PCI_ROM_ADDRESS;
    o.devs[slot_i].res[PCI_ROM_RESOURCE].flags = resource::IORESOURCE_MEM
        | resource::IORESOURCE_PREFETCH
        | resource::IORESOURCE_READONLY
        | resource::IORESOURCE_SIZEALIGN;
    pci_read_base(
        o,
        t,
        tree,
        io,
        bus,
        devfn,
        slot_i,
        PCI_ROM_RESOURCE,
        PCI_ROM_ADDRESS,
        rombar[0],
        0,
        true,
    );
}

// --- pci_device_add: configure + fixups + model registration --------------

/// ≙ `pci_configure_extended_tags` (probe.c:2279-2325, called
/// from pci_configure_device :2458-2461): the `!pci_is_pcie` /
/// DEVCAP-EXT_TAG / host `no_ext_tags` / DEVCTL-read legs return
/// 0 silently; the enable leg PRINTS (:2319) and SETS the bit
/// (a real config word write).
pub fn pci_configure_extended_tags(
    o: &mut PciObjects,
    t: &mut PciTable,
    io: &PciIo,
    slot_i: usize,
    bus: u8,
    devfn: u8,
) {
    let cap = o.devs[slot_i].pcie_cap;
    if cap == 0 {
        return; // :2286 !pci_is_pcie
    }
    let (rc, cap_dw) = cfg_read(
        t,
        io,
        bus as u32,
        devfn as u32,
        cap as u32 + PCI_EXP_DEVCAP as u32,
        4,
    );
    if rc != 0 || cap_dw & PCI_EXP_DEVCAP_EXT_TAG == 0 {
        return; // :2291-2299
    }
    // host->no_ext_tags: pci_alloc_host_bridge's false default
    // (quirk_no_ext_tags legs would set it via the host bridge —
    // none match q35; recorded).
    let (rc, ctl) = cfg_read(
        t,
        io,
        bus as u32,
        devfn as u32,
        cap as u32 + PCI_EXP_DEVCTL as u32,
        2,
    );
    if rc != 0 {
        return; // :2301-2303
    }
    if ctl & PCI_EXP_DEVCTL_EXT_TAG as u32 != 0 {
        return; // already enabled
    }
    // :2318-2322 the #15 print + the real set.
    let d = &o.devs[slot_i];
    t.push_print(PciPrint::ExtTagsEnabled {
        name: d.name,
        name_len: d.name_len,
    });
    cfg_write(
        t,
        io,
        bus as u32,
        devfn as u32,
        cap as u32 + PCI_EXP_DEVCTL as u32,
        2,
        ctl | PCI_EXP_DEVCTL_EXT_TAG as u32,
    );
    o.devs[slot_i].ext_tag_set = true;
}

/// The `pci_fixup_device(pci_fixup_header, dev)` section —
/// `struct pci_fixup` entries + `pci_do_fixups` matching
/// (quirks.c:159-164): `class == (dev->class >> class_shift) ||
/// class == PCI_ANY_ID` and the vendor/device wildcards. Class
/// values are the 16-bit codes (PCI_CLASS_DISPLAY_VGA = 0x0300,
/// match shift 8); the phase lives here via the section table.
#[derive(Clone, Copy)]
pub struct Fixup {
    pub vendor: u16,
    pub device: u16,
    pub class: u32,
    pub class_shift: u32,
    pub hook: u8, // 0 = pci_fixup_video, 1 = quirk_ich7_lpc
}

pub const FIXUP_VIDEO: u8 = 0;
pub const FIXUP_ICH7_LPC: u8 = 1;
/// The `DECLARE_PCI_FIXUP_HEADER(.., quirk_ich7_lpc)` device ids,
/// in upstream declaration order (quirks.c:1005-1017): ICH7_0
/// 0x27b8, ICH7_1 0x27b9, ICH7_31 0x27bd (pci_ids.h:2883-2886);
/// ICH8_0 0x2810, ICH8_2 0x2812, ICH8_3 0x2814, ICH8_1 0x2811,
/// ICH8_4 0x2815 (pci_ids.h:2892-2896); ICH9_2 0x2912, ICH9_4
/// 0x2914, ICH9_7 0x2916, ICH9_8 0x2918 (pci_ids.h:2903-2908 —
/// 0x2918 is THIS VM's LPC); ICH10_1 0x3a16 (pci_ids.h:3011).
pub const ICH7_LPC_DECLARED: [u16; 13] = [
    0x27b8, 0x27b9, 0x27bd, 0x2810, 0x2812, 0x2814, 0x2811, 0x2815, 0x2912, 0x2914, 0x2916, 0x2918,
    0x3a16,
];
/// The model's HEADER section: the video CLASS entry
/// (`DECLARE_PCI_FIXUP_CLASS_HEADER(PCI_ANY_ID, PCI_ANY_ID,
/// PCI_CLASS_DISPLAY_VGA, 8, pci_fixup_video)`, fixup.c:400-401)
/// plus the 13 quirk_ich7_lpc vendor/device entries. Section order
/// is irrelevant for this boot (no device class/vendor/device
/// triple matches more than one entry); the upstream sections'
/// OTHER entries cannot match these six devices' triples (module
/// docs).
pub const HEADER_FIXUPS: [Fixup; 14] = {
    let mut tab = [Fixup {
        vendor: 0,
        device: 0,
        class: 0,
        class_shift: 0,
        hook: 0,
    }; 14];
    tab[0] = Fixup {
        vendor: 0xffff, // (u16)PCI_ANY_ID
        device: 0xffff,
        class: 0x0300, // PCI_CLASS_DISPLAY_VGA, matched at >>8
        class_shift: 8,
        hook: 0,
    };
    let mut i = 1usize;
    let mut k = 0usize;
    while k < ICH7_LPC_DECLARED.len() {
        tab[i] = Fixup {
            vendor: 0x8086, // PCI_VENDOR_ID_INTEL
            device: ICH7_LPC_DECLARED[k],
            class: 0xffff_ffff, // (u32)PCI_ANY_ID (non-class DECLARE)
            class_shift: 0,
            hook: 1,
        };
        i += 1;
        k += 1;
    }
    tab
};

impl Fixup {
    pub fn matches(&self, d: &PciDevRec) -> bool {
        (self.class == d.class >> self.class_shift || self.class == PCI_ANY_ID)
            && (self.vendor == d.vendor || self.vendor == 0xffff)
            && (self.device == d.device || self.device == 0xffff)
    }
}

/// ≙ `pci_fixup_video` (arch/x86/pci/fixup.c:357-400): the
/// bridge-walk leg (bus->self NULL on the root bus → the loop
/// body never reads PCI_BRIDGE_CONTROL, bus->parent NULL); the
/// `vga_default_device()` NULL leg passes (module docs); with
/// PCI_COMMAND IO|MEM set: `pci_disable_rom` (:385 → rom.c:85-97:
/// the ROM_SHADOW early-out cannot apply — the shadow flags are
/// set only below — then the real reg read/modify/write), release
/// the claimed ROM res iff linked (:386-387 — never linked at this
/// point: claims run in survey, era fact), replace the ROM
/// resource with the shadow `[0xC0000, 0xDFFFF]`
/// MEM|ROM_SHADOW|PCI_FIXED (:389-392) and print #14 (:393-394).
fn pci_fixup_video(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    io: &PciIo,
    slot_i: usize,
    bus: u8,
    devfn: u8,
) {
    let (rc, config) = cfg_read(t, io, bus as u32, devfn as u32, PCI_COMMAND as u32, 2);
    let config = if rc == 0 { config as u16 } else { 0 };
    if config & (PCI_COMMAND_IO | PCI_COMMAND_MEMORY) == 0 {
        return; // :383
    }
    // :385 pci_disable_rom (rom.c:91-96): the SHADOW guard, then
    // the ROM register clear.
    let rom = &o.devs[slot_i].res[PCI_ROM_RESOURCE];
    if rom.flags & resource::IORESOURCE_ROM_SHADOW == 0 {
        let rom_reg = o.devs[slot_i].rom_base_reg;
        let (rc, reg) = cfg_read(t, io, bus as u32, devfn as u32, rom_reg as u32, 4);
        if rc == 0 {
            cfg_write(
                t,
                io,
                bus as u32,
                devfn as u32,
                rom_reg as u32,
                4,
                reg & !PCI_ROM_ADDRESS_ENABLE,
            );
        }
    }
    // :386-387 `if (res->parent) release_resource(res)` — never
    // true at this era (the claims run in pcibios_resource_survey).
    let r = &o.devs[slot_i].res[PCI_ROM_RESOURCE];
    if r.rid != RNIL && tree.parent(r.rid) != RNIL {
        tree.__release_resource(r.rid, false);
    }
    // :389-392 the shadow replacement (name stays pci_name — the
    // slot was named by __pci_read_base, or is created named).
    let mut nm = [0u8; 16];
    let nn = o.devs[slot_i].name_len as usize;
    nm[..nn].copy_from_slice(&o.devs[slot_i].name[..nn]);
    let start = 0x000c_0000u64;
    let end = start + 0x0002_0000 - 1;
    let flags =
        resource::IORESOURCE_MEM | resource::IORESOURCE_ROM_SHADOW | resource::IORESOURCE_PCI_FIXED;
    let r = &mut o.devs[slot_i].res[PCI_ROM_RESOURCE];
    r.start = start;
    r.end = end;
    r.flags = flags;
    if r.rid == RNIL {
        r.rid = tree.new_resource(start, end, &nm[..nn], flags, 0);
    } else {
        tree.set_range(r.rid, start, end);
        tree.set_flags(r.rid, flags);
    }
    // :393-394 the #14 print.
    let d = &o.devs[slot_i];
    t.push_print(PciPrint::VideoRomShadow {
        name: d.name,
        name_len: d.name_len,
        start,
        end,
    });
}

/// ≙ `quirk_io_region` (quirks.c:659-688): word read, the
/// `region &= ~(size - 1)` alignment (:668), the `!region` bail
/// (:670), `res->name = pci_name(dev)` + `res->flags =
/// IORESOURCE_IO` (:674-675), the identity bus->resource
/// conversion (:678-681), then `pci_claim_resource` — on success
/// the `quirk: %pR claimed by %s` print (:686-687, the `name`
/// arg labels only the PRINT).
#[allow(clippy::too_many_arguments)]
fn quirk_io_region(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    io: &PciIo,
    slot_i: usize,
    bus: u8,
    devfn: u8,
    port: u8,
    size: u64,
    res_idx: usize,
    label: &'static [u8],
) {
    let (rc, region_w) = cfg_read(t, io, bus as u32, devfn as u32, port as u32, 2);
    if rc != 0 {
        return;
    }
    let mut region = region_w as u16;
    region &= !(size as u16 - 1); // :668
    if region == 0 {
        return; // :670
    }
    let mut nm = [0u8; 16];
    let nn = o.devs[slot_i].name_len as usize;
    nm[..nn].copy_from_slice(&o.devs[slot_i].name[..nn]);
    let start = region as u64;
    let end = start + size - 1; // :678-681 identity
    let r = &mut o.devs[slot_i].res[res_idx];
    r.start = start;
    r.end = end;
    r.flags = resource::IORESOURCE_IO;
    if r.rid == RNIL {
        r.rid = tree.new_resource(start, end, &nm[..nn], resource::IORESOURCE_IO, 0);
    } else {
        tree.set_range(r.rid, start, end);
        tree.set_flags(r.rid, resource::IORESOURCE_IO);
        tree.set_name(r.rid, &nm[..nn]);
    }
    // :686-687 pci_claim_resource then the print iff 0.
    if pci_claim_resource(o, t, tree, slot_i, res_idx) == 0 {
        let mut lab = [0u8; 32];
        let n = label.len().min(32);
        lab[..n].copy_from_slice(&label[..n]);
        t.push_print(PciPrint::QuirkClaimed {
            name: o.devs[slot_i].name,
            name_len: o.devs[slot_i].name_len,
            start,
            end,
            label: lab,
            label_len: n as u8,
        });
    }
}

/// ≙ `ich6_lpc_acpi_gpio` (quirks.c:910-924).
fn ich6_lpc_acpi_gpio(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    io: &PciIo,
    slot_i: usize,
    bus: u8,
    devfn: u8,
) {
    let (rc, enable) = cfg_read(t, io, bus as u32, devfn as u32, ICH_ACPI_CNTL as u32, 1);
    if rc == 0 && enable as u8 & ICH6_ACPI_EN != 0 {
        quirk_io_region(
            o,
            t,
            tree,
            io,
            slot_i,
            bus,
            devfn,
            ICH_PMBASE,
            128,
            PCI_BRIDGE_RESOURCES,
            b"ICH6 ACPI/GPIO/TCO",
        );
    }
    let (rc, enable) = cfg_read(t, io, bus as u32, devfn as u32, ICH6_GPIO_CNTL as u32, 1);
    if rc == 0 && enable as u8 & ICH6_GPIO_EN != 0 {
        quirk_io_region(
            o,
            t,
            tree,
            io,
            slot_i,
            bus,
            devfn,
            ICH6_GPIOBASE,
            64,
            PCI_BRIDGE_RESOURCES + 1,
            b"ICH6 GPIO",
        );
    }
}

/// ≙ `ich7_lpc_generic_decode` (quirks.c:969-993): dword read,
/// the enable bit, and the `%s PIO at %04x (mask %04x)` print
/// (base bits 15:2, mask bits 23:18 |3, dword-based — pinned).
/// The model represents the PRINT (the "reserve after more
/// debugging" comment: upstream never claims these).
#[allow(clippy::too_many_arguments)]
fn ich7_lpc_generic_decode(
    o: &mut PciObjects,
    t: &mut PciTable,
    io: &PciIo,
    slot_i: usize,
    bus: u8,
    devfn: u8,
    reg: u8,
    which: u8,
) {
    let (rc, val) = cfg_read(t, io, bus as u32, devfn as u32, reg as u32, 4);
    if rc != 0 || val & 1 == 0 {
        return;
    }
    let base = (val & 0xfffc) as u16;
    let mask = ((val >> 16) & 0xfc) as u16 | 3;
    t.push_print(PciPrint::IchGenericDecode {
        name: o.devs[slot_i].name,
        name_len: o.devs[slot_i].name_len,
        which,
        base,
        mask,
    });
}

/// ≙ `quirk_ich7_lpc` (quirks.c:994-1004).
#[allow(clippy::too_many_arguments)]
fn quirk_ich7_lpc(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    io: &PciIo,
    slot_i: usize,
    bus: u8,
    devfn: u8,
) {
    ich6_lpc_acpi_gpio(o, t, tree, io, slot_i, bus, devfn);
    for (i, reg) in ICH_LPC_DECODES.iter().enumerate() {
        ich7_lpc_generic_decode(o, t, io, slot_i, bus, devfn, *reg, i as u8);
    }
}

/// ≙ `pci_fixup_device(pci_fixup_header, dev)` →
/// `pci_do_fixups` (quirks.c:159-177): iterate the section, match
/// per :161-166, call hooks in table order. (fixup_debug_start/
/// report: CONFIG_PCI_DEBUG absent — recorded.)
pub fn pci_fixup_device_header(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    io: &PciIo,
    slot_i: usize,
    bus: u8,
    devfn: u8,
) {
    for f in HEADER_FIXUPS.iter() {
        if f.matches(&o.devs[slot_i]) {
            o.fixups_run += 1;
            match f.hook {
                FIXUP_VIDEO => pci_fixup_video(o, t, tree, io, slot_i, bus, devfn),
                FIXUP_ICH7_LPC => quirk_ich7_lpc(o, t, tree, io, slot_i, bus, devfn),
                _ => {}
            }
        }
    }
}

/// ≙ `pci_device_add` (probe.c:2732-2784) restricted to the
/// observable legs: pci_configure_device FIRST (:2736 → the ext-
/// tags leg), device_initialize (:2738), fixup_header (:2753),
/// the bus_list add (:2764 — the `dev_order` push), pcibios_-
/// device_add (:2768 — arch/x86/pci/common.c:643: the domain/sys-
/// data field legs, silent), device_add (:2774) through the F.8
/// model (bus = &pci_bus_type, parent = bus_did, name =
/// dev_name).
#[allow(clippy::too_many_arguments)]
pub fn pci_device_add(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    slot_i: usize,
    bus: u8,
    devfn: u8,
    io: &PciIo,
) -> i32 {
    // :2736 pci_configure_device → pci_configure_extended_tags
    // (:2461); mps/relaxed_ordering/ltr/l1ss/eetlp/serr/rcb legs:
    // each is gated on PCIe caps this VM's devices mostly lack —
    // pinned: none print (the golden carries none besides #15)
    // and each returns silently on the missing-cap checks
    // (recorded: pci_configure_mps reads the MPS caps silently;
    // the payload's endstate asserts no other DEVCTL bits
    // changed beyond EXT_TAG).
    pci_configure_extended_tags(o, t, io, slot_i, bus, devfn);

    // :2738 device_initialize (the F.8 device_register bundles
    // initialize+add; the fixups/list legs sit BETWEEN upstream's
    // two calls, so the model splits them: initialize → legs →
    // add).
    let did = model.device_initialize(
        tab,
        &DeviceInit {
            name: Some(&o.devs[slot_i].name[..o.devs[slot_i].name_len as usize]),
            parent: o.bus_did, // setup_device :2035 dev.parent = bus->bridge
            bus: Some(&PCI_BUS_TYPE),
            class: None, // PCI devices reach the class only via pci_register_driver-era pcibus_class-free paths (class dirs are later)
            platform: None,
            has_release: true, // pci_release_dev (:2741)
            id: 0,
            kobj_parent: kobject::NIL,
            offline: false,
            offline_disabled: false,
        },
    );
    o.devs[slot_i].did = did;

    // :2752-2753 "Fix up broken headers".
    pci_fixup_device_header(o, t, tree, io, slot_i, bus, devfn);

    // :2755 pci_reassigndev_resource_alignment (pci_probe flag
    // legs; default off — silent). :2757 pci_init_capabilities:
    // the cap scans this era needs (MSI/AER/PME...) have no
    // output in this window; the ext-tags DEVCAP read already ran
    // above. Recorded absent: the full capability bookkeeping.
    // :2759 platform_pci_configure_wake — silent (wake-cap scan;
    // no output, no d3cold legs consumed this era).

    // :2761-2764 list_add_tail(&dev->bus_list, &bus->devices).
    if o.ndev >= NDEV {
        return -28;
    }
    o.dev_order[o.ndev] = slot_i;
    o.ndev += 1;
    o.devs[slot_i].is_added = true;

    // :2768 pcibios_device_add (common.c:643: dev->sysdata do-
    // main, dev_to_node legs — silent field ops).
    // :2771 pci_set_msi_domain (bus msi domain already the
    // default-domain state set by F.9b-1's init.c:30-33 leg).
    // :2774-2775 device_add.
    let err = model.device_add(tab, did);
    if err != 0 {
        return err;
    }
    // :2777-2783 pci_tsm_init/npem/doe: TSM/DOE absent this era
    // (no TSM driver, DOE cap legs silent) — recorded.
    0
}

// --- scan ------------------------------------------------------------------

/// ≙ `pci_scan_device` (:2604-2626): the read_dev_vendor_id leg
/// (bails → None), alloc (the slot), vendor/device,
/// pci_setup_device (failure frees the slot).
pub fn pci_scan_device(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    io: &PciIo,
    bus: u8,
    devfn: u8,
) -> Option<usize> {
    let l0 = pci_bus_read_dev_vendor_id(t, io, bus as u32, devfn as u32)?;
    let slot_i = (0..NDEV).find(|i| !o.devs[*i].used)?; // pci_alloc_dev
    match pci_setup_device(o, t, tree, io, slot_i, bus, devfn, l0) {
        Ok(()) => Some(slot_i),
        Err(_) => {
            o.devs[slot_i] = PCIDEV_ZERO; // :2622-2623 kfree
            None
        }
    }
}

/// ≙ `pci_scan_single_device` (:2786-2803): pci_get_slot dedup →
/// scan → device_add.
#[allow(clippy::too_many_arguments)]
pub fn pci_scan_single_device(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    io: &PciIo,
    bus: u8,
    devfn: u8,
) -> Option<usize> {
    if let Some(i) = o.get_slot(devfn) {
        return Some(i); // :2791-2793 (the pci_dev_put is refcount — recorded absent)
    }
    let i = pci_scan_device(o, t, tree, io, bus, devfn)?;
    let e = pci_device_add(o, t, tree, model, tab, i, bus, devfn, io);
    if e != 0 {
        // :2769/:2775 WARN_ON legs: the payload's endstate gates
        // pin this never fires on q35; fail loud upstream-side.
        o.devs[i] = PCIDEV_ZERO;
        return None;
    }
    Some(i)
}

/// ≙ `next_fn` (:2824-2835): ARI absent (bus->self NULL →
/// pci_ari_enabled false :2825-2827), fn>=7 bail, fn0 multifunc-
/// tion gate (:2831-2833 — for a live dev only).
fn next_fn(dev: Option<&PciDevRec>, fn_: u8) -> Option<u8> {
    if fn_ >= 7 {
        return None;
    }
    if let Some(d) = dev {
        if !d.multifunction {
            return None;
        }
        Some(fn_ + 1)
    } else {
        // missing fn mid-scan: keep walking (:2834 falls through
        // for dev NULL).
        Some(fn_ + 1)
    }
}

/// ≙ `only_one_child` (:2837-2857): bus->self NULL on the root
/// → false (scan every slot).
fn only_one_child(_o: &PciObjects) -> bool {
    false
}

/// ≙ `pci_scan_slot` (:2872-2906): the do-loop with fn0-bail
/// (fn0 missing → break, :2890-2895), `fn > 0` multifunction
/// forcing (:2886), `next_fn`. Returns the added-device count.
#[allow(clippy::too_many_arguments)]
pub fn pci_scan_slot(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    io: &PciIo,
    bus: u8,
    devfn: u8,
) -> usize {
    if only_one_child(o) && devfn > 0 {
        return 0; // :2876-2877
    }
    let mut fn_: u8 = 0;
    let mut nr = 0usize;
    loop {
        let dev = pci_scan_single_device(o, t, tree, model, tab, io, bus, devfn + fn_);
        if let Some(i) = dev {
            if !o.devs[i].is_added {
                nr += 1; // (is_added is set inside device_add; a
                         // dedup find keeps nr at 0 — upstream
                         // pci_dev_is_added at :2885)
            }
            if fn_ > 0 {
                o.devs[i].multifunction = true; // :2886
            }
        } else if fn_ == 0 {
            break; // :2887-2895 (hypervisor_isolated_pci_-
                   // functions false: pinned default)
        }
        match next_fn(dev.map(|i| &o.devs[i]), fn_) {
            Some(nf) => fn_ = nf,
            None => break,
        }
    }
    nr
}

/// ≙ `pci_scan_child_bus_extend` (:3090-3175) the flat-root
/// subset: the slot loop (:3102-3103 over PCI_MAX_NR_DEVS=32),
/// the bridge legs (:3141-3175 — no header-1 devices on this VM's
/// bus 0; the caller's geometry gate asserts `hdr_type` 0 for
/// every discovered device, making the bridge loops inert,
/// recorded), `pcibios_fixup_bus` (:3117 — the x86 body
/// pcibios_fixup_bus (i386.c: pcibios_fixup_bus_ranges/BARs/IRQs
/// legs are silent fixups; the golden era runs them BEFORE the
/// claims) — modelled silent with the recorded-deviation note).
/// Returns `max` (bus numbers consumed).
pub fn pci_scan_child_bus_extend(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    io: &PciIo,
    bus: u8,
) -> u8 {
    // ≙ `max = start = bus->busn_res.start`; grows only through
    // the bridge scans below (inert — geometry-gated, see docs).
    let max = o.busnr;
    for devnr in 0..32u8 {
        pci_scan_slot(o, t, tree, model, tab, io, bus, devnr << 3);
    }
    // :3106-3108 pci_iov_bus_range: no IOV-capable device (the
    // six's ext caps contain none — recorded, max += 0).
    // :3115-3119 pcibios_fixup_bus + is_added.
    pcibios_fixup_bus(o, t, io, bus);
    // :3124-3175 the bridge scans: inert (geometry gate proved no
    // bridges; `max` unchanged).
    max
}

/// ≙ `pcibios_fixup_bus` (arch/x86/pci/i386.c: the
/// pcibios_fixup_bus_ranges + per-device
/// pcibios_fixup_device_resources + pcibios_fixup_irqs legs —
/// all silent fixups of resources/IRQs already BIOS-assigned on
/// this VM; no golden output; recorded silent legs).
fn pcibios_fixup_bus(_o: &mut PciObjects, _t: &mut PciTable, _io: &PciIo, _bus: u8) {}

// --- resource claims -------------------------------------------------------

/// ≙ `pci_find_parent_resource` (pci.c:754-784): the
/// `pci_bus_for_each_resource` walk over `bus->resource[0..4]`
/// (empty on the root bus) + the appended window list in insertion
/// order, gated by `resource_contains` (ioport.h:313-331: the type
/// equality excludes the IORESOURCE_BUS entry, the UNSET guards,
/// then containment), and the "prefetch window cannot parent a
/// non-prefetch BAR → NULL" leg (:761-766).
pub fn pci_find_parent_resource(
    o: &PciObjects,
    tree: &ResourceTree,
    start: u64,
    end: u64,
    flags: u64,
) -> Rid {
    for k in 0..o.nwin {
        let rid = o.wins[k];
        if rid == RNIL {
            continue; // pci_bus_resource_n NULL slot → continue
        }
        let w = match tree.slot(rid) {
            Some(w) => w,
            None => continue,
        };
        if w.flags & resource::IORESOURCE_UNSET != 0 || flags & resource::IORESOURCE_UNSET != 0 {
            continue; // ioport.h:327
        }
        if w.flags & resource::IORESOURCE_TYPE_BITS != flags & resource::IORESOURCE_TYPE_BITS {
            continue; // ioport.h:318
        }
        if w.start <= start && w.end >= end {
            // :761-766: a PREFETCH window cannot parent a
            // non-prefetch BAR.
            if w.flags & resource::IORESOURCE_PREFETCH != 0
                && flags & resource::IORESOURCE_PREFETCH == 0
            {
                return RNIL; // NULL → the caller's no-window leg
            }
            return rid;
        }
    }
    RNIL
}

/// ≙ `pci_claim_resource` (setup-res.c:136-177): the UNSET print
/// leg (out of model — the payload renderer panics; the crate
/// returns -EINVAL without emitting), the ROM_SHADOW silent skip
/// (:151-154), the parent pick (:156-162, the no-parent print leg
/// likewise out of model), `request_resource_conflict` (:164-170
/// — the conflict print leg is out of model; a conflict returns
/// -EBUSY silently and the caller's fail-loud gates prove none
/// occur this boot). Success links the slot into the window (the
/// `r->parent` becomes non-NIL).
pub fn pci_claim_resource(
    o: &mut PciObjects,
    t: &PciTable,
    tree: &mut ResourceTree,
    slot_i: usize,
    res_idx: usize,
) -> i32 {
    let r = o.devs[slot_i].res[res_idx];
    if r.rid == RNIL {
        return -22;
    }
    if r.flags & resource::IORESOURCE_ROM_SHADOW != 0 {
        return 0; // :151-154 the shadow silent leg
    }
    let parent = pci_find_parent_resource(o, tree, r.start, r.end, r.flags);
    if parent == RNIL {
        // :156-162 "can't claim; no compatible bridge window" is
        // OUT OF MODEL (golden has none; the payload renderer
        // panic-gates such a ring event); the state leg is real:
        // `res->flags |= IORESOURCE_UNSET` then -EINVAL.
        o.devs[slot_i].res[res_idx].flags |= resource::IORESOURCE_UNSET;
        tree.set_flags(r.rid, o.devs[slot_i].res[res_idx].flags);
        return -22;
    }
    let conflict = tree.request_resource_conflict(parent, r.rid);
    if conflict != RNIL {
        // :164-171 the conflict print is out of model; the UNSET
        // flag leg + -EBUSY are represented.
        o.devs[slot_i].res[res_idx].flags |= resource::IORESOURCE_UNSET;
        tree.set_flags(r.rid, o.devs[slot_i].res[res_idx].flags);
        return -16; // -EBUSY
    }
    let _ = t;
    0
}

/// ≙ `pcibios_allocate_dev_resources` (i386.c:252-312) for the
/// pass: `r->parent` skip (:268), `!r->start` skip (:270), the
/// command-encoding disabled gate (:272-277), pass==disabled →
/// claim (:278-292; on failure PCI_FIXED → the "immovable" print
/// leg, else save-fw-addr + `start = 0` reassign-pending
/// (:284-291)); pass-0-only ROM turn-off (:313-326): if
/// ROM_ENABLE clear the flag + the rom-register write.
#[allow(clippy::too_many_arguments)]
pub fn pcibios_allocate_dev_resources(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    io: &PciIo,
    slot_i: usize,
    bus: u8,
    devfn: u8,
    pass: usize,
) {
    let (rc, command) = cfg_read(t, io, bus as u32, devfn as u32, PCI_COMMAND as u32, 2);
    let command = if rc == 0 { command as u16 } else { 0 };
    for idx in 0..=PCI_STD_RESOURCE_END {
        let r = o.devs[slot_i].res[idx];
        if r.rid == RNIL {
            continue;
        }
        if tree.parent(r.rid) != RNIL {
            continue; // :268 already allocated
        }
        if r.start == 0 {
            continue; // :270 not assigned
        }
        let disabled = if r.flags & resource::IORESOURCE_IO != 0 {
            command & PCI_COMMAND_IO == 0
        } else {
            command & PCI_COMMAND_MEMORY == 0
        };
        if pass != disabled as usize {
            continue;
        }
        // :279-292.
        if pci_claim_resource(o, t, tree, slot_i, idx) < 0 {
            if r.flags & resource::IORESOURCE_PCI_FIXED != 0 {
                // :281-283 the "BAR %d %pR is immovable" dev_info
                // — out of model; the payload's gate proves none.
                continue;
            }
            // :285-291: pcibios_save_fw_addr (a fw-addr list leg,
            // consumed by the fs_initcall reassignment — recorded
            // absent) + the UNSET-to-reassign zeroing.
            let r = &mut o.devs[slot_i].res[idx];
            r.end -= r.start;
            r.start = 0;
            tree.set_range(r.rid, 0, r.end);
        }
    }
    if pass == 0 {
        // :313-326 the ROM_ENABLE turn-off.
        let rom = o.devs[slot_i].res[PCI_ROM_RESOURCE];
        if rom.flags & resource::IORESOURCE_ROM_ENABLE != 0 {
            let r = &mut o.devs[slot_i].res[PCI_ROM_RESOURCE];
            r.flags &= !resource::IORESOURCE_ROM_ENABLE;
            if r.rid != RNIL {
                tree.set_flags(r.rid, r.flags);
            }
            let rom_reg = o.devs[slot_i].rom_base_reg;
            if rom_reg != 0 {
                let (rc, reg) = cfg_read(t, io, bus as u32, devfn as u32, rom_reg as u32, 4);
                if rc == 0 {
                    cfg_write(
                        t,
                        io,
                        bus as u32,
                        devfn as u32,
                        rom_reg as u32,
                        4,
                        reg & !PCI_ROM_ADDRESS_ENABLE,
                    );
                }
            }
        }
    }
}

/// ≙ `pcibios_allocate_dev_rom_resource` (i386.c:325-342): the
/// `!r->flags || !r->start` skip, the already-allocated skip, the
/// claim (fail → `start = 0` zeroing).
pub fn pcibios_allocate_dev_rom_resource(
    o: &mut PciObjects,
    t: &PciTable,
    tree: &mut ResourceTree,
    slot_i: usize,
) {
    let r = o.devs[slot_i].res[PCI_ROM_RESOURCE];
    if r.rid == RNIL || r.flags == 0 || r.start == 0 {
        return; // :333-335
    }
    if tree.parent(r.rid) != RNIL {
        return; // :336-337
    }
    if pci_claim_resource(o, t, tree, slot_i, PCI_ROM_RESOURCE) < 0 {
        let r = &mut o.devs[slot_i].res[PCI_ROM_RESOURCE];
        r.end -= r.start;
        r.start = 0;
        tree.set_range(r.rid, 0, r.end);
    }
}

/// ≙ `pcibios_allocate_rom_resources` (i386.c:344-356) over the
/// flat device list — the BOOT ROM pass of
/// `pcibios_assign_resources()` (i386.c:358-370), gated at
/// :362-363 by `!(pci_probe & PCI_ASSIGN_ROMS)` (default
/// `pci_probe` lacks it — common.c:24-25 pinned). BOOT-ERA
/// placement: fs_initcall, i.e. a separate stage from
/// [`pcibios_resource_survey`] (subsys); the payload records
/// where it wires each.
pub fn pcibios_allocate_rom_resources(o: &mut PciObjects, t: &PciTable, tree: &mut ResourceTree) {
    for k in 0..o.ndev {
        let i = o.dev_order[k];
        pcibios_allocate_dev_rom_resource(o, t, tree, i);
    }
}

/// ≙ `pcibios_resource_survey()` (i386.c:391-408) restricted to
/// the single root bus: the silent `DBG("PCI: Allocating
/// resources")` (recorded), `pcibios_allocate_bus_resources`
/// (root bus: `bus->self` NULL → inert), then `pcibios_allocate_-
/// resources(bus, 0)` and `(bus, 1)` per-device passes. The
/// `e820__reserve_resources_late()` + `ioapic_insert_resources()`
/// tails are the caller's eras (payload-side obligations,
/// recorded). BOOT placement: `pci_subsys_init()` (legacy.c:57-77,
/// subsys_initcall) → `pcibios_init()` (common.c:502-515) — in
/// the pinned vmlinux link order this runs AFTER `acpi_init`
/// (which creates and scans the root bus): System.map initcall
/// cells `acpi_init4` @ffffffff837034c8 < `pci_subsys_init4`
/// @ffffffff8370358c (defconfig build 20261217T021654Z) —
/// verified 2026-12-19.
pub fn pcibios_resource_survey(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    io: &PciIo,
    bus: u8,
) {
    for k in 0..o.ndev {
        let i = o.dev_order[k];
        let devfn = o.devs[i].devfn;
        pcibios_allocate_dev_resources(o, t, tree, io, i, bus, devfn, 0);
    }
    for k in 0..o.ndev {
        let i = o.dev_order[k];
        let devfn = o.devs[i].devfn;
        pcibios_allocate_dev_resources(o, t, tree, io, i, bus, devfn, 1);
    }
}

/// ≙ `pcibios_resource_survey_bus` (i386.c:378-389) — the HOTADD
/// shape (acpi_pci_root.c:739 `if (hotadd)`; `hotadd =
/// system_state == SYSTEM_RUNNING` :646 — UNREACHABLE at boot,
/// pinned; acpiphp add-bus path). All three passes in one call
/// (the boot era takes [`pcibios_resource_survey`] +
/// [`pcibios_allocate_rom_resources`] at their own levels instead).
pub fn pcibios_resource_survey_bus(
    o: &mut PciObjects,
    t: &mut PciTable,
    tree: &mut ResourceTree,
    io: &PciIo,
    bus: u8,
) {
    pcibios_resource_survey(o, t, tree, io, bus);
    if t.pci_probe & crate::PCI_ASSIGN_ROMS == 0 {
        pcibios_allocate_rom_resources(o, t, tree);
    }
}
