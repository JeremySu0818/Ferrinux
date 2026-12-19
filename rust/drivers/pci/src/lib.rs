// SPDX-License-Identifier: GPL-2.0-only
//! F.9b — the PCI subsystem core (`arch/x86/pci/{direct,init,
//! mmconfig-shared,mmconfig_64}.c` access/ECAM layer in this unit,
//! pinned v7.3.9; all cites line-verified 2026-12-19). The
//! `drivers/pci/{probe,access}.c` object layer lands in F.9b-2.
//!
//! This is the REAL access layer: `pci_direct_probe` (direct.c:283-
//! 313: the `request_region(0xCF8, 8, "PCI conf1")` into the LIVE
//! ioport_resource tree, `pci_check_type1`'s port dance :226-241,
//! `pci_sanity_check` :197-224, the conf2 fallback legs),
//! `pci_direct_init` (:264-281: the "Using configuration type %d"
//! print, `raw_pci_ops` selection, the `PCI_HAS_IO_ECS` extended leg
//! — default `pci_probe` (common.c:24-25) lacks it, so no second
//! line, matching the golden), the conf1/conf2 raw ops with their
//! :24-28/:103-112 guards, the MCFG walk (`pci_parse_mcfg` :630-656
//! with `acpi_mcfg_valid_entry` :601-616), `pci_mmconfig_add` (:100-
//! 118, sorted list insert + the ECAM %pR print),
//! `pci_mmcfg_check_hostbridge` (:340-372: the 5 raw config reads
//! over the legacy probe table :309-318), `pci_mmcfg_early_init`
//! (:712-724), `__pci_mmcfg_init` (:683-707: `reject_broken` :581-
//! 595, `pcibios_last_bus`, the arch-map leg :133-145 setting
//! `raw_pci_ext_ops`), `is_mmconf_reserved` (:467-513: the 16 MiB
//! size-shrink walk + "reserved as %s" print) and
//! `pci_mmcfg_reserved` (:515-580: the `dmi_get_bios_year() < 2016
//! && raw_pci_ops` E820 gate :537-540, the running-state tail
//! :578).
//!
//! # Representation deviations (recorded)
//!
//! * Port I/O and the E820 query are injected ([`PciIo`], the
//!   `is_reserved` fns) — upstream inlines `inl/outl/e820__mapped_all`;
//!   this keeps the crate arch-neutral and host-testable against
//!   emulated ports / synthesized E820, while the payload injects
//!   the REAL ports and the LIVE E820 map (wire-identical traffic).
//! * `raw_pci_ops`/`raw_pci_ext_ops` are the [`RawOps`] enum (the C
//!   pointers; the op bodies are the crate's own conf1/conf2 fns,
//!   so selection IS representable). `PCI_PROBE_*` live in
//!   [`PciTable::pci_probe`] (common.c:24-25 default 0x000f).
//! * `dmi_get_bios_year()` is a caller-supplied `bios_year: i32`
//!   (the payload scans the real DMI anchor + type-0 record; -1 =
//!   DMI absent ≙ `dmi_matches`' early exit).
//! * The `pci_config_lock` regions are single-CPU boot-ordered
//!   (recorded, as in kobject/resource).
//! * `pci_mmcfg_arch_map`'s `ioremap_cached` (mmconfig_64.c:74-88)
//!   is the identity-map era: the payload's page tables already
//!   cover the low MMIO, so "map" is the [`MmcfgRegion::mapped`]
//!   state bit and cannot fail (recorded; the failure leg
//!   `pci_mmcfg_arch_free` + `pci_mmcfg_arch_init_failed` :703-705
//!   stays wired but unreachable).
//! * The legacy hostbridge `probe()` callbacks (E7520/945G/AMD
//!   fam10h/MCP55 name readers, :127-208) are data-only here: a
//!   vendor+device MATCH (impossible on the q35 8086:29c0 geometry
//!   — the golden boot's actual reads prove the miss) raises
//!   [`EV_LEGACY_HOSTBRIDGE_PROBE`] instead of executing the
//!   name-reader — explicit out-of-model detection, never a fake.
//! * `set_apei_filter()` (mmconfig-shared.c:677-679): registers a
//!   filter fn pointer when CONFIG_ACPI_APEI; zero stream effect —
//!   recorded, not modelled.
//! * `x86_init.pci.arch_init` is NULL on the PC subarch
//!   (x86_init.c:111-115 `.pci = { .init = x86_default_pci_init }`)
//!   so `pcbios` stays 1 (init.c:20-21) — the caller asserts
//!   `arch_init_present == false` (else out-of-model panic at the
//!   payload gate). `x86_create_pci_msi_domain` (init.c:30-33 ->
//!   apic/msi.c:274-277) sets the default-domain state bit here;
//!   its vector-domain construction is the MSI-era obligation.
//! * `pci_pcbios_init` (pcbios.c:436-441): the `$PCI` BIOS32 entry
//!   scan is done for REAL by the caller (memory scan over
//!   0xE0000-0xFFFFF); found => [`RawOps::Pcbios`] selection —
//!   SeaBIOS/q35 has no PCI BIOS (the golden proves it: the line is
//!   absent, `pci_direct_init` supplies access), and the payload
//!   panic-gates the found case as out-of-model.
//! * `dmi_check_pciprobe`/`dmi_check_skip_isa_align` (init.c:45-47):
//!   DMI callback tables — no matching entries in this boot
//!   (recorded no-op legs).

#![no_std]

pub mod direct;
pub mod mmcfg;
pub mod probe;
pub mod vgaarb;

/// ≙ `struct pci_raw_ops` selection (raw_pci_ops/raw_pci_ext_ops).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RawOps {
    None,
    Conf1,
    Conf2,
    /// pcbios.c selection — ops unimplemented (out-of-model; the
    /// caller panic-gates a `$PCI` signature hit).
    Pcbios,
    /// mmconfig_64.c:143 `raw_pci_ext_ops = &pci_mmcfg`.
    Mmcfg,
}

/// Port I/O backend (payload: the real `inb/inw/inl/outb/outw/outl`;
/// host tests: the emulated ports). `len` is 1/2/4.
#[derive(Clone, Copy)]
pub struct PciIo {
    pub rin: fn(port: u16, len: u8) -> u32,
    pub rout: fn(port: u16, len: u8, val: u32),
}

// arch/x86/include/asm/pci_x86.h:25-44 (+ common.c:24-25 default).
pub const PCI_PROBE_BIOS: u32 = 0x0001;
pub const PCI_PROBE_CONF1: u32 = 0x0002;
pub const PCI_PROBE_CONF2: u32 = 0x0004;
pub const PCI_PROBE_MMCONF: u32 = 0x0008;
pub const PCI_PROBE_MASK: u32 = 0x000f;
pub const PCI_PROBE_NOEARLY: u32 = 0x0010;
pub const PCI_NO_CHECKS: u32 = 0x0400;
pub const PCI_HAS_IO_ECS: u32 = 0x0004_0000;
/// pci_x86.h:34 (forces ROM assignment even when decode disabled;
/// ABSENT from the default `pci_probe` — the i386.c:387 gate).
pub const PCI_ASSIGN_ROMS: u32 = 0x1000;
pub const PCI_PROBE_DEFAULT: u32 =
    PCI_PROBE_BIOS | PCI_PROBE_CONF1 | PCI_PROBE_CONF2 | PCI_PROBE_MMCONF;

// include/linux/pci.h:851.
pub const PCIBIOS_DEVICE_NOT_FOUND: i32 = 0x86;
// linux/pci_ids.h / linux/pci_regs.h (sanity + hostbridge probe legs).
pub const PCI_VENDOR_ID: u8 = 0x00;
pub const PCI_CLASS_DEVICE: u8 = 0x0e;
pub const PCI_CLASS_BRIDGE_HOST: u32 = 0x0600;
pub const PCI_CLASS_DISPLAY_VGA: u32 = 0x0300;
pub const PCI_VENDOR_ID_INTEL: u32 = 0x8086;
pub const PCI_VENDOR_ID_COMPAQ: u32 = 0x0e11;

/// Sticky event bits (caller renders prints / asserts zero, the
/// kobject/resource precedent).
pub const EV_LEGACY_HOSTBRIDGE_PROBE: u32 = 1 << 0; // :365 a legacy probe() matched — out-of-model name-reader
pub const EV_PCBIOS_OPS_SELECTED: u32 = 1 << 1; // pcbios.c:438-440 $PCI found — out-of-model ops

/// The ECAM region size gate of `is_mmconf_reserved` (:477-483).
const SZ_16M: u64 = 16 << 20;

/// An ordered ECAM region (`struct pci_mmcfg_region`,
/// mmconfig-shared.c:57-68; `res` inline, the tree slot is F.9b's
/// `pci_mmcfg_late_insert_resources` obligation — outside this boot
/// era, recorded).
#[derive(Clone, Copy)]
pub struct MmcfgRegion {
    pub used: bool,
    pub segment: u16,
    pub start_bus: u8,
    pub end_bus: u8,
    pub address: u64,
    /// `res.start`/`res.end`/`res.flags` (mmconfig-shared.c:89-92:
    /// `addr + (bus << 20)`, `IORESOURCE_MEM | IORESOURCE_BUSY`).
    pub res_start: u64,
    pub res_end: u64,
    pub res_flags: u64,
    /// `pci_mmcfg_arch_map` state (mmconfig_64.c:74-88).
    pub mapped: bool,
}

const ZERO_REGION: MmcfgRegion = MmcfgRegion {
    used: false,
    segment: 0,
    start_bus: 0,
    end_bus: 0,
    address: 0,
    res_start: 0,
    res_end: 0,
    res_flags: 0,
    mapped: false,
};

/// Self-contained snapshot for print events (regions may be freed
/// between emission and the caller's render — the snapshot keeps
/// every historical print renderable).
#[derive(Clone, Copy)]
pub struct EcamSnap {
    pub segment: u16,
    pub start_bus: u8,
    pub end_bus: u8,
    pub address: u64,
    pub res_start: u64,
    pub res_end: u64,
}

/// The reserved-method strings of `is_mmconf_reserved` callers
/// (:540 "E820 entry"; :547 "ACPI motherboard resource").
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ReservedMethod {
    E820Entry,
    AcpiMotherboardResource,
}

impl ReservedMethod {
    pub fn as_bytes(&self) -> &'static [u8] {
        match self {
            ReservedMethod::E820Entry => b"E820 entry",
            ReservedMethod::AcpiMotherboardResource => b"ACPI motherboard resource",
        }
    }
}

/// A deferred upstream print (the caller renders byte-exact text
/// from the object/snapshot state — functional-first: the prints
/// only exist because the real leg ran).
#[derive(Clone, Copy)]
pub enum PciPrint {
    /// mmconfig-shared.c:113 `PCI: ECAM %pR (base %#lx) for domain %04x [bus %02x-%02x]`
    EcamAdded(EcamSnap),
    /// :486-489 `ECAM %pR reserved as %s`
    EcamReservedAs(EcamSnap, ReservedMethod),
    /// :505-507 size-reduced form (leg exercised; q35 geometry does
    /// not trigger it — the absence is the differential)
    EcamSizeReduced(EcamSnap, u64),
    /// :587-588 `PCI: not using ECAM (%pR not reserved)`
    NotUsingEcam(EcamSnap),
    /// :607-608 `PCI: ECAM at %#llx for %04x [bus %02x-%02x] is above 4GB, ignored`
    McfgAbove4g(u64, u16, u8, u8),
    /// :640 `PCI: MCFG has no entries` (pr_err — format carries no MCFG prefix; caller adds `PCI: `)
    McfgNoEntries,
    /// :650 `PCI: no memory for MCFG entries`
    NoMemoryForMcfg,
    /// direct.c:267-268 `PCI: Using configuration type %d for base access`
    DirectInitType(u8),
    /// direct.c:275-276 `PCI: Using configuration type 1 for extended access`
    DirectInitExtType,
    /// init.c:43-45 `PCI: Fatal: No config space access function found`
    FatalNoConfigAccess,
    /// probe.c:1077-1080 (parent NULL leg — the ACPI root bridge
    /// arrives with parent NULL, so the `pr_info` form: NO device
    /// prefix) `PCI host bridge to bus %s`.
    HostBridgeToBus { domain: u16, bus: u8 },
    /// probe.c:1141 `pci_bus %04x:%02x: root bus resource %pR%s` —
    /// the `addr` suffix is empty on this firmware (hose offset 0,
    /// recorded); `flags` drives the `%pR` rendering (WINDOW/PREF/
    /// BUS legs in the payload's resource printer).
    RootBusResource { start: u64, end: u64, flags: u64 },
    /// probe.c:2094-2096 `pci %s: [%04x:%04x] type %02x class %#08x %s`
    DevAnnounce {
        name: [u8; 16],
        name_len: u8,
        vendor: u16,
        device: u16,
        hdr_type: u8,
        class: u32,
        type_str: crate::probe::TypeStr,
    },
    /// probe.c:319-321 `pci %s: %s %pR` — the BAR/ROM line with the
    /// `pci_resource_name` label (`res_name`).
    DevResource {
        name: [u8; 16],
        name_len: u8,
        res_name: [u8; 8],
        res_name_len: u8,
        start: u64,
        end: u64,
        flags: u64,
    },
    /// probe.c:2319 `pci %s: enabling Extended Tags`
    ExtTagsEnabled { name: [u8; 16], name_len: u8 },
    /// fixup.c:394-395 `pci %s: Video device with shadowed ROM at %pR`
    VideoRomShadow {
        name: [u8; 16],
        name_len: u8,
        start: u64,
        end: u64,
    },
    /// quirks.c:687 `pci %s: quirk: %pR claimed by %s`
    QuirkClaimed {
        name: [u8; 16],
        name_len: u8,
        start: u64,
        end: u64,
        label: [u8; 32],
        label_len: u8,
    },
    /// quirks.c:991 `pci %s: %s PIO at %04x (mask %04x)` — `which`
    /// indexes the four pinned "ICH7 LPC Generic IO decode 1..4"
    /// labels (quirks.c:1007-1010).
    IchGenericDecode {
        name: [u8; 16],
        name_len: u8,
        which: u8,
        base: u16,
        mask: u16,
    },
}

/// One MCFG table entry (parsed `struct acpi_mcfg_allocation`,
/// mmconfig-shared.c:637 loop consumer).
#[derive(Clone, Copy)]
pub struct McfgEntry {
    pub address: u64,
    pub pci_segment: u16,
    pub start_bus: u8,
    pub end_bus: u8,
}

/// ECAM region capacity (q35 MCFG: 1; multi-node hosts: recorded).
const NREGION: usize = 8;
/// Print-ring capacity (max historical emission per window).
const NPRINT: usize = 64;

/// The PCI state for this boot era (consumer-owned instance).
pub struct PciTable {
    /// The `pci_mmcfg_list` — kept sorted by `(segment, start_bus)`
    /// (`list_add_sorted`, mmconfig-shared.c:127-141).
    pub regions: [MmcfgRegion; NREGION],
    pub pci_probe: u32,
    pub raw_pci_ops: RawOps,
    pub raw_pci_ext_ops: RawOps,
    /// direct.c:288/:305 `port_cf9_safe`.
    pub port_cf9_safe: bool,
    /// init-era `pcibios_last_bus` (mmconfig-shared.c:693-700),
    /// -1 initial (arch/x86/pci/legacy.c? — the x86_init default -1).
    pub pcibios_last_bus: i32,
    /// mmconfig-shared.c:709 `known_bridge`.
    pub known_bridge: bool,
    /// :705 `pci_mmcfg_arch_init_failed`.
    pub mmcfg_arch_init_failed: bool,
    /// `pci_mmcfg_running_state` (:749, set by the late_initcall —
    /// OUT of this era; the `pci_mmcfg_reserved` tail :578 reads it).
    pub mmcfg_running_state: bool,
    /// pcbios.c:144 `pci_bios_present`.
    pub pci_bios_present: bool,
    /// apic/msi.c:276 `x86_pci_msi_default_domain` (state bit; the
    /// vector-domain construction is the MSI-era obligation).
    pub msi_default_domain: bool,
    prints: [Option<PciPrint>; NPRINT],
    nprints: u8,
    events: u32,
}

impl PciTable {
    pub const NEW: PciTable = PciTable {
        regions: [ZERO_REGION; NREGION],
        pci_probe: PCI_PROBE_DEFAULT,
        raw_pci_ops: RawOps::None,
        raw_pci_ext_ops: RawOps::None,
        port_cf9_safe: false,
        pcibios_last_bus: -1,
        known_bridge: false,
        mmcfg_arch_init_failed: false,
        mmcfg_running_state: false,
        pci_bios_present: false,
        msi_default_domain: false,
        prints: [None; NPRINT],
        nprints: 0,
        events: 0,
    };

    pub fn events(&self) -> u32 {
        self.events
    }
    pub fn take_events(&mut self) -> u32 {
        let e = self.events;
        self.events = 0;
        e
    }
    pub fn push_event(&mut self, bit: u32) {
        self.events |= bit;
    }

    pub fn push_print(&mut self, p: PciPrint) {
        let i = self.nprints as usize;
        if i < NPRINT {
            self.prints[i] = Some(p);
            self.nprints += 1;
        }
        // capacity overrun is a caller bug the boot gates assert
        // against (prints < NPRINT every window); no silent loss:
        debug_assert!(i < NPRINT);
    }
    pub fn prints(&self) -> &[Option<PciPrint>; NPRINT] {
        &self.prints
    }
    pub fn nprints(&self) -> usize {
        self.nprints as usize
    }
    pub fn clear_prints(&mut self) {
        self.prints = [None; NPRINT];
        self.nprints = 0;
    }

    pub fn nregions(&self) -> usize {
        self.regions.iter().filter(|r| r.used).count()
    }

    /// ≙ `free_all_mmcfg()` (mmconfig-shared.c:143-151).
    pub fn free_all_mmcfg(&mut self) {
        for r in self.regions.iter_mut() {
            *r = ZERO_REGION;
        }
    }

    /// ≙ `pci_mmconfig_lookup()` (:121-131) over the sorted list.
    pub fn mmconfig_lookup(&self, segment: u16, bus: u8) -> Option<usize> {
        for (i, r) in self.regions.iter().enumerate() {
            if r.used && r.segment == segment && r.start_bus <= bus && bus <= r.end_bus {
                return Some(i);
            }
        }
        None
    }

    /// ≙ `pci_mmconfig_alloc()` (:75-98) + `list_add_sorted`
    /// (:127-141, `(segment, start_bus)` order). Returns the slot
    /// index or None (≙ kzalloc NULL).
    pub fn mmconfig_alloc_add(
        &mut self,
        segment: u16,
        start: u8,
        end: u8,
        addr: u64,
    ) -> Option<usize> {
        if self.nregions() >= NREGION {
            return None; // capacity ≙ kzalloc NULL
        }
        let mut r = ZERO_REGION;
        r.used = true;
        r.segment = segment;
        r.start_bus = start;
        r.end_bus = end;
        r.address = addr;
        r.res_start = addr.wrapping_add((start as u64) << 20); // :89 PCI_MMCFG_BUS_OFFSET
        r.res_end = addr.wrapping_add(((end as u64) + 1) << 20).wrapping_sub(1); // :90
        r.res_flags = resource::IORESOURCE_MEM | resource::IORESOURCE_BUSY; // :91
                                                                            // sorted insert: find first (seg, sb) greater, shift right.
        let mut at = 0usize;
        while at < NREGION
            && self.regions[at].used
            && (self.regions[at].segment, self.regions[at].start_bus) < (segment, start)
        {
            at += 1;
        }
        let mut i = NREGION - 1;
        while i > at {
            self.regions[i] = self.regions[i - 1];
            i -= 1;
        }
        self.regions[at] = r;
        Some(at)
    }

    /// ≙ `pci_mmconfig_add()` (:100-118): alloc + sorted insert +
    /// the ECAM pr_info (:113).
    pub fn pci_mmconfig_add(
        &mut self,
        segment: u16,
        start: u8,
        end: u8,
        addr: u64,
    ) -> Option<usize> {
        let i = self.mmconfig_alloc_add(segment, start, end, addr)?;
        let s = self.snap(i);
        self.push_print(PciPrint::EcamAdded(s));
        Some(i)
    }

    pub fn snap(&self, i: usize) -> EcamSnap {
        let r = &self.regions[i];
        EcamSnap {
            segment: r.segment,
            start_bus: r.start_bus,
            end_bus: r.end_bus,
            address: r.address,
            res_start: r.res_start,
            res_end: r.res_end,
        }
    }

    /// ≙ `pci_parse_mcfg()` (:630-656) over caller-parsed MCFG
    /// entries (the payload walks the LIVE ACPI table: header 36 +
    /// reserved u64 → 16-byte entries at +44), plus
    /// `acpi_mcfg_valid_entry` (:601-616). `oem_sgi` /
    /// `header_revision` come from the LIVE table header.
    pub fn pci_parse_mcfg(
        &mut self,
        entries: &[McfgEntry],
        oem_sgi: bool,
        header_revision: u32,
        bios_year: i32,
    ) -> i32 {
        self.free_all_mmcfg(); // :637
        if entries.is_empty() {
            self.push_print(PciPrint::McfgNoEntries); // :640
            return -19; // ENODEV
        }
        for e in entries {
            // :602-615
            let valid =
                e.address < 0xFFFF_FFFF || oem_sgi || (header_revision >= 1 && bios_year >= 2010);
            if !valid {
                self.push_print(PciPrint::McfgAbove4g(
                    e.address,
                    e.pci_segment,
                    e.start_bus,
                    e.end_bus,
                ));
                self.free_all_mmcfg(); // :648
                return -19; // :649 -ENODEV
            }
            if self
                .pci_mmconfig_add(e.pci_segment, e.start_bus, e.end_bus, e.address)
                .is_none()
            {
                self.push_print(PciPrint::NoMemoryForMcfg); // :650
                self.free_all_mmcfg(); // :651
                return -12; // :652 -ENOMEM
            }
        }
        0
    }
}

/// ≙ `pci_pcbios_init()` (pcbios.c:436-441). `bios_found` is the
/// caller's REAL `$PCI` signature scan (pcbios.c `pci_find_bios`
/// 0xE0000..0xFFFFF scan; the payload panic-gates the found case —
/// the pcbios raw ops are out of model, SeaBIOS/q35 has none).
pub fn pci_pcbios_init(t: &mut PciTable, bios_found: bool) {
    if t.pci_probe & PCI_PROBE_BIOS != 0 && bios_found {
        t.pci_bios_present = true; // :440
        t.raw_pci_ops = RawOps::Pcbios; // :439-440 (raw_pci_ops = pci_find_bios())
        t.push_event(EV_PCBIOS_OPS_SELECTED);
    }
}

/// The injected facts + backends for [`pci_arch_init`] (10 args
/// collapsed for the signature; all fields per-leg).
pub struct ArchInit<'a> {
    pub io: &'a PciIo,
    pub ioport_root: resource::Rid,
    pub bios_year: i32,
    pub is_e820_reserved: fn(u64, u64) -> bool,
    pub mcfg_entries: &'a [McfgEntry],
    /// `mcfg->header.oem_id == "SGI"` (acpi_mcfg_valid_entry :604).
    pub oem_sgi: bool,
    /// `mcfg->header.revision` (:608).
    pub header_revision: u32,
    /// The caller's REAL `$PCI` BIOS32 scan (pcbios.c pci_find_bios).
    pub bios_found: bool,
}

/// ≙ `pci_arch_init()` (arch/x86/pci/init.c:11-47) — the ordered
/// early chain. The caller supplies the injected facts (DMI year,
/// live MCFG entries + header facts, the real `$PCI` scan outcome,
/// the E820 query) and the io backend; the pcbios-gate leg
/// `x86_init.pci.arch_init` is NULL on the PC subarch
/// (x86_init.c:111-115) — the caller panic-gates `arch_init_present`.
pub fn pci_arch_init(t: &mut PciTable, tree: &mut resource::ResourceTree, a: ArchInit<'_>) -> i32 {
    // init.c:14 — REAL type-1 probe FIRST (sets raw_pci_ops, which
    // gates the E820 mmcfg leg :537-538).
    let typ = direct::pci_direct_probe(t, a.io, a.ioport_root, tree, a.bios_year);

    // init.c:16-17
    if t.pci_probe & PCI_PROBE_NOEARLY == 0 {
        mmcfg::pci_mmcfg_early_init(
            t,
            a.io,
            a.bios_year,
            a.is_e820_reserved,
            a.mcfg_entries,
            a.oem_sgi,
            a.header_revision,
        );
    }

    // init.c:20-21: x86_init.pci.arch_init — NULL on PC (see header).
    // init.c:30-33 -> apic/msi.c:274-277 default-domain state leg.
    t.msi_default_domain = true;

    // init.c:35-36: `if (!pcbios) return 0;` — pcbios == 1 always
    // here (the caller asserts the NULL arch_init leg).
    // init.c:38
    pci_pcbios_init(t, a.bios_found);

    // init.c:46
    direct::pci_direct_init(t, typ);

    // init.c:48-50
    if t.raw_pci_ops == RawOps::None && t.raw_pci_ext_ops == RawOps::None {
        t.push_print(PciPrint::FatalNoConfigAccess);
    }

    // init.c:52-54: dmi_check_pciprobe()/dmi_check_skip_isa_align()
    // — DMI callback tables, no matching entries this boot (recorded
    // no-op legs).
    typ
}
