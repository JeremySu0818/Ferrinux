//! VGA arbiter objects — the `drivers/pci/vgaarb.c` mirror (F.9c-3).
//!
//! The pinned producer chain:
//! - `vga_arb_device_init` (:1520-1543, `subsys_initcall_sync`):
//!   misc_register (silent userspace ABI, recorded obligation) +
//!   `bus_register_notifier` (silent) + the `pci_get_subsys`-ordered
//!   walk of the ENUMERATED device list, `pci_is_vga` filter
//!   (include/linux/pci.h:794-802: class>>8 == PCI_CLASS_DISPLAY_VGA
//!   0x0300 or PCI_CLASS_NOT_DEFINED_VGA 0x0001), then
//!   `pr_info("loaded")`.
//! - `vga_arbiter_add_pci_device` (:736-819) per VGA device:
//!   default `decodes` = all four resource bits (:764-765);
//!   `vga_decode_count++` (:768); `owns` from the LIVE PCI_COMMAND
//!   IO/MEM enables (:774-778); the bridge-forwarding walk — every
//!   ancestor `bus->self` with PCI_BRIDGE_CONTROL bit
//!   PCI_BRIDGE_CTL_VGA CLEAR zeroes `owns` (:780-794);
//!   `vga_is_boot_device` (:587-663, see below) → the
//!   "setting as boot VGA device%s" line + `vga_set_default_device`
//!   (:796-801); `vga_arbiter_check_bridge_sharing` (:674-729):
//!   empty `vga_list` → "bridge control possible" (:683), else the
//!   bridge-hierarchy cross-marking, then the flag-dependent line
//!   (:725-728); `list_add_tail` + "VGA device added:
//!   decodes=%s,owns=%s,locks=%s" (:806-811) with
//!   `vga_iostate_to_str` (:63-76: LEGACY-masked 3→"io+mem"
//!   1→"io" 2→"mem" else "none").
//! - `vga_is_boot_device` (:587-663): a firmware default already set
//!   rejects further candidates (:596-603); `vga_is_firmware_default`
//!   (x86: == the sysfb primary-display device, :566-573) accepts
//!   with `is_firmware_default`; else the LEGACY leg — first device
//!   with `owns == VGA_RSRC_LEGACY_MASK` (:617-629); else the
//!   integrated/discrete GPU arbitration legs (:630-659) which need
//!   the ACPI video companion (`acpi_dev_is_video_device`) — OUT of
//!   this model: reached multi-device, that is explicit `OutOfModel`,
//!   never a fabricated decision.
//!
//! The console lines are `vgaarb_info = dev_info(dev, "vgaarb: " fmt)`
//! (:14; the device prefix is the caller's render) and
//! `pr_info("loaded")` with the file's `pr_fmt` (:11).

/// `VGA_RSRC_*` (include/linux/vgaarb.h:20-26).
pub const VGA_RSRC_LEGACY_IO: u32 = 0x01;
pub const VGA_RSRC_LEGACY_MEM: u32 = 0x02;
pub const VGA_RSRC_LEGACY_MASK: u32 = VGA_RSRC_LEGACY_IO | VGA_RSRC_LEGACY_MEM;
pub const VGA_RSRC_NORMAL_IO: u32 = 0x04;
pub const VGA_RSRC_NORMAL_MEM: u32 = 0x08;

/// PCI_COMMAND enables (uapi/linux/pci_regs.h:41-42) and the bridge
/// forwarding control (:166,:170).
pub const PCI_COMMAND_IO: u16 = 0x0001;
pub const PCI_COMMAND_MEMORY: u16 = 0x0002;
pub const PCI_BRIDGE_CTL_VGA: u16 = 0x0008;

/// `pci_is_vga` class pairs (include/linux/pci.h:794-802; the values
/// are `pdev->class >> 8`, the 16-bit base+sub pair).
pub const PCI_CLASS_DISPLAY_VGA: u16 = 0x0300;
pub const PCI_CLASS_NOT_DEFINED_VGA: u16 = 0x0001;

pub fn pci_is_vga_class(class_pair: u16) -> bool {
    class_pair == PCI_CLASS_DISPLAY_VGA || class_pair == PCI_CLASS_NOT_DEFINED_VGA
}

/// `vga_iostate_to_str` (vgaarb.c:63-76): LEGACY-pair only.
pub fn iostate_to_str(iostate: u32) -> &'static [u8] {
    match iostate & VGA_RSRC_LEGACY_MASK {
        VGA_RSRC_LEGACY_MASK => b"io+mem",
        VGA_RSRC_LEGACY_IO => b"io",
        VGA_RSRC_LEGACY_MEM => b"mem",
        _ => b"none",
    }
}

/// Bounds (fail-loud capacity, not behavior).
pub const MAX_VGA_DEVS: usize = 8;
/// Bridge ancestor chain bound per device (`bus->self` walk depth).
const MAX_ANC: usize = 8;

/// One registered `struct vga_device` (subset: pdev identity +
/// decodes/owns/locks + the two flags + the bridge hierarchy the
/// upstream walk consumed, retained for later `check_bridge_sharing`
/// passes over the list).
#[derive(Clone, Copy)]
pub struct VgaDevice {
    pub domain: u64,
    pub bus: u8,
    pub devfn: u8,
    /// Bridge ancestors leaf-first: `pdev->bus->self`, then each
    /// `bus->parent->self` (empty on the root bus).
    pub anc: [(u8, u8); MAX_ANC],
    pub nanc: usize,
    pub decodes: u32,
    pub owns: u32,
    pub locks: u32,
    pub bridge_has_one_vga: bool,
    pub is_firmware_default: bool,
    /// Set once `list_add_tail` ran (:806).
    pub registered: bool,
}

impl VgaDevice {
    const fn blank() -> Self {
        VgaDevice {
            domain: 0,
            bus: 0,
            devfn: 0,
            anc: [(0, 0); MAX_ANC],
            nanc: 0,
            decodes: 0,
            owns: 0,
            locks: 0,
            bridge_has_one_vga: false,
            is_firmware_default: false,
            registered: false,
        }
    }
}

/// The three `vgaarb_info` events of the add() chain, in emission
/// order (the payload renders them with the device prefix; ordering
/// is observable console state).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VgaEvent {
    /// :796-799 `vga_is_boot_device` accepted; the suffix is
    /// `" (overriding previous)"` iff a default existed beforehand.
    SettingBootVga { idx: usize, overriding: bool },
    /// :683 or :726 (`bridge_has_one_vga` true).
    BridgeControlPossible { idx: usize },
    /// :728.
    NoBridgeControl { idx: usize },
    /// :808-811 (strings via `iostate_to_str(decodes/owns/locks)`).
    DeviceAdded { idx: usize },
}

/// The file-scope state: `vga_list` + `vga_count` +
/// `vga_decode_count` + the `vga_default` cookie (as a list index).
pub struct VgaArb {
    pub list: [VgaDevice; MAX_VGA_DEVS],
    pub count: usize,
    pub decode_count: usize,
    pub default: Option<usize>,
    pub events: [VgaEvent; 4 * MAX_VGA_DEVS],
    pub nevts: usize,
}

impl VgaArb {
    pub const fn new() -> Self {
        VgaArb {
            list: [VgaDevice::blank(); MAX_VGA_DEVS],
            count: 0,
            decode_count: 0,
            default: None,
            events: [VgaEvent::DeviceAdded { idx: 0 }; 4 * MAX_VGA_DEVS],
            nevts: 0,
        }
    }

    fn push_evt(&mut self, e: VgaEvent) -> Result<(), VgaErr> {
        if self.nevts >= self.events.len() {
            return Err(VgaErr::Capacity);
        }
        self.events[self.nevts] = e;
        self.nevts += 1;
        Ok(())
    }
}

impl Default for VgaArb {
    fn default() -> Self {
        Self::new()
    }
}

/// Explicit out-of-model detection (never a fabricated success).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum VgaErr {
    /// `vgadev_find` hit — upstream `BUG_ON(1)` (:757-759).
    Duplicate,
    /// List capacity exceeded.
    Capacity,
    /// The integrated/discrete-GPU boot-device arbitration legs
    /// (:630-659) reached: they need the ACPI video companion
    /// (`acpi_dev_is_video_device`) and/or the firmware-default
    /// selection — pinned out of this model.
    OutOfModel,
}

/// The LIVE config reads the chain performs (payload: conf1 over the
/// enumerated tree; host tests: mocks).
pub trait VgaCfg {
    /// `pci_read_config_word(pdev, PCI_COMMAND)`.
    fn command(&mut self, bus: u8, devfn: u8) -> u16;
    /// `pci_read_config_word(bridge, PCI_BRIDGE_CONTROL)`.
    fn bridge_control(&mut self, bus: u8, devfn: u8) -> u16;
}

/// `vga_is_boot_device` (vgaarb.c:587-663) restricted to the
/// modeled legs; the integrated/discrete legs are `OutOfModel`.
fn vga_is_boot_device(arb: &VgaArb, idx: usize, is_firmware_default: bool) -> Result<bool, VgaErr> {
    let boot_vga = arb.default;
    // A firmware default already selected: nothing else qualifies
    // (:596-603).
    if let Some(d) = boot_vga {
        if arb.list[d].is_firmware_default {
            return Ok(false);
        }
    }
    if is_firmware_default {
        return Ok(true);
    }
    // An already-registered LEGACY owner wins outright (:617-624).
    let legacy_taken = match boot_vga {
        Some(d) => (arb.list[d].owns & VGA_RSRC_LEGACY_MASK) == VGA_RSRC_LEGACY_MASK,
        None => false,
    };
    if legacy_taken {
        return Ok(false);
    }
    if (arb.list[idx].owns & VGA_RSRC_LEGACY_MASK) == VGA_RSRC_LEGACY_MASK {
        return Ok(true); // :626-628
    }
    // The integrated/discrete legs (:630-659) require the ACPI
    // video companion (`acpi_dev_is_video_device`) or a
    // non-legacy incumbent default — neither is representable in
    // this model: explicit out-of-model, never a guess.
    Err(VgaErr::OutOfModel)
}

/// `vga_arbiter_check_bridge_sharing` (vgaarb.c:674-729) over the
/// retained ancestor chains.
fn check_bridge_sharing(arb: &mut VgaArb, idx: usize) {
    arb.list[idx].bridge_has_one_vga = true;
    if arb.count == 0 {
        return; // :682-685: first device — the empty-list leg
    }
    let my_anc = arb.list[idx].anc;
    let my_nanc = arb.list[idx].nanc;
    let my_direct = if my_nanc > 0 { Some(my_anc[0]) } else { None };
    // Upstream walks `while (new_bus)` INCLUDING the root bus, whose
    // new_bridge is NULL — NULL == NULL pointer equality then marks
    // every root-hanging registered device not-one-vga. Model: the
    // ancestor chain plus one trailing NULL pass.
    let null_pass = core::iter::once(None);
    for nb in my_anc[..my_nanc].iter().map(|x| Some(*x)).chain(null_pass) {
        for j in 0..arb.count {
            let other = arb.list[j];
            // Their DIRECT parent bridge vs this level of mine.
            let other_direct = if other.nanc > 0 {
                Some(other.anc[0])
            } else {
                None
            };
            if nb == other_direct {
                arb.list[j].bridge_has_one_vga = false;
            }
            // My DIRECT parent vs their whole hierarchy (upstream's
            // `if (bridge && ...)` skips NULL selves).
            if let Some(md) = my_direct {
                for b in 0..other.nanc {
                    if other.anc[b] == md {
                        arb.list[idx].bridge_has_one_vga = false;
                    }
                }
            }
        }
    }
}

/// One `vga_arbiter_add_pci_device` (:736-819); `anc` is the device's
/// bridge hierarchy (leaf-first), `is_firmware_default` the sysfb
/// comparison result the caller derived (false = no firmware default
/// in this model's fixtures).
pub fn add_pci_device<C: VgaCfg + ?Sized>(
    arb: &mut VgaArb,
    cfg: &mut C,
    domain: u64,
    bus: u8,
    devfn: u8,
    anc: &[(u8, u8)],
    is_firmware_default: bool,
) -> Result<usize, VgaErr> {
    if anc.len() > MAX_ANC {
        return Err(VgaErr::Capacity);
    }
    // vgadev_find duplicate check (:756-760, BUG_ON posture).
    for e in &arb.list[..arb.count] {
        if e.domain == domain && e.bus == bus && e.devfn == devfn {
            return Err(VgaErr::Duplicate);
        }
    }
    let idx = arb.count;
    if idx >= MAX_VGA_DEVS {
        return Err(VgaErr::Capacity);
    }
    let mut d = VgaDevice::blank();
    d.domain = domain;
    d.bus = bus;
    d.devfn = devfn;
    for (k, a) in anc.iter().enumerate() {
        d.anc[k] = *a;
    }
    d.nanc = anc.len();
    d.decodes = VGA_RSRC_LEGACY_IO | VGA_RSRC_LEGACY_MEM | VGA_RSRC_NORMAL_IO | VGA_RSRC_NORMAL_MEM;
    arb.decode_count += 1; // :768
    d.owns = 0;
    let cmd = cfg.command(bus, devfn); // :774
    if cmd & PCI_COMMAND_IO != 0 {
        d.owns |= VGA_RSRC_LEGACY_IO;
    }
    if cmd & PCI_COMMAND_MEMORY != 0 {
        d.owns |= VGA_RSRC_LEGACY_MEM;
    }
    // Bridge-forwarding walk (:780-794): leaf bridge upward; a
    // bridge WITHOUT the VGA-forward bit zeroes owns.
    for a in 0..d.nanc {
        let (bb, bd) = d.anc[a];
        if cfg.bridge_control(bb, bd) & PCI_BRIDGE_CTL_VGA == 0 {
            d.owns = 0;
            break;
        }
    }
    d.is_firmware_default = is_firmware_default;
    arb.list[idx] = d;

    // Boot-device selection + print (:796-801) — BEFORE
    // check_bridge_sharing; the `overriding` suffix reads the
    // PREVIOUS default.
    if vga_is_boot_device(arb, idx, is_firmware_default)? {
        let overriding = arb.default.is_some();
        arb.push_evt(VgaEvent::SettingBootVga { idx, overriding })?;
        arb.default = Some(idx);
    }

    // :803 check_bridge_sharing (vgadev NOT yet on the list; the
    // empty-list leg reads vga_count) + the flag print (:725-728),
    // THEN list_add + "VGA device added" (:806-811).
    check_bridge_sharing(arb, idx);
    arb.push_evt(if arb.list[idx].bridge_has_one_vga {
        VgaEvent::BridgeControlPossible { idx }
    } else {
        VgaEvent::NoBridgeControl { idx }
    })?;
    arb.count += 1;
    arb.list[idx].registered = true;
    arb.push_evt(VgaEvent::DeviceAdded { idx })?;
    Ok(idx)
}
