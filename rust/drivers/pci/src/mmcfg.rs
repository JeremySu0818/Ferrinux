// SPDX-License-Identifier: GPL-2.0-only
//! ≙ `arch/x86/pci/mmconfig-shared.c` early subset +
//! `arch/x86/pci/mmconfig_64.c:133-145` (pinned v7.3.9; cites
//! line-verified 2026-12-19): `pci_mmcfg_check_hostbridge` (:340-
//! 372 + probe table :309-318 + `pci_mmcfg_check_end_bus_number`
//! :322-338), `pci_mmcfg_early_init` (:712-724), `__pci_mmcfg_init`
//! (:683-707), `pci_mmcfg_reject_broken` (:581-595),
//! `pci_mmcfg_reserved` (:515-580), `is_mmconf_reserved` (:467-513)
//! and `pci_mmcfg_arch_init` (mmconfig_64.c:133-145). The
//! `mutex_lock(&pci_mmcfg_lock)` regions are boot-ordered (recorded).

use crate::{
    direct, McfgEntry, PciIo, PciPrint, PciTable, RawOps, ReservedMethod,
    EV_LEGACY_HOSTBRIDGE_PROBE, PCI_PROBE_MMCONF, SZ_16M,
};

/// The legacy hostbridge probe table (mmconfig-shared.c:309-318).
/// The `probe()` name-readers are the out-of-model legs (see the
/// crate header): a vendor+device match raises
/// [`EV_LEGACY_HOSTBRIDGE_PROBE`] (impossible on the q35 geometry —
/// the golden's reads at bus0 dev0/devfn0x18/bus0xff dev0 return
/// 8086:29c0 / 8086:29c0-alias / all-ones).
struct HostbridgeProbe {
    bus: u32,
    devfn: u32,
    vendor: u32,
    device: u32,
}

const PCI_MMCFG_PROBES: [HostbridgeProbe; 5] = [
    // PCI_DEVICE_ID_INTEL_E7520_MCH (pci_ids.h) = 0x25a0
    HostbridgeProbe {
        bus: 0,
        devfn: 0,
        vendor: 0x8086,
        device: 0x25a0,
    },
    // PCI_DEVICE_ID_INTEL_82945G_HB = 0x2774
    HostbridgeProbe {
        bus: 0,
        devfn: 0,
        vendor: 0x8086,
        device: 0x2774,
    },
    HostbridgeProbe {
        bus: 0,
        devfn: 0x18,
        vendor: 0x1022,
        device: 0x1200,
    },
    HostbridgeProbe {
        bus: 0xff,
        devfn: 0,
        vendor: 0x1022,
        device: 0x1200,
    },
    // PCI_VENDOR_ID_NVIDIA = 0x10de, MCP55 = 0x0369
    HostbridgeProbe {
        bus: 0,
        devfn: 0,
        vendor: 0x10de,
        device: 0x0369,
    },
];

/// ≙ `pci_mmcfg_check_hostbridge()` (:340-372): the REAL 5 raw
/// config reads. Returns non-zero ≙ "known bridge" (list non-empty).
pub fn pci_mmcfg_check_hostbridge(t: &mut PciTable, io: &PciIo) -> bool {
    if t.raw_pci_ops == RawOps::None {
        return false; // :347-348 `if (!raw_pci_ops) return 0`
    }
    t.free_all_mmcfg(); // :350 `free_all_mmcfg()`
    for p in PCI_MMCFG_PROBES.iter() {
        let (_, l) = match t.raw_pci_ops {
            RawOps::Conf1 => direct::conf1_read(io, 0, p.bus, p.devfn, 0, 4),
            RawOps::Conf2 => direct::conf2_read(io, 0, p.bus, p.devfn, 0, 4),
            _ => (0, u32::MAX),
        };
        let vendor = l & 0xffff;
        let device = (l >> 16) & 0xffff;
        if p.vendor == vendor && p.device == device {
            // :365 `name = pci_mmcfg_probes[i].probe()` — the
            // legacy name-reader (out of model): explicit detection.
            t.push_event(EV_LEGACY_HOSTBRIDGE_PROBE);
        }
        // :368-369 `if (name) pr_info(...)` — name is None (above).
    }
    pci_mmcfg_check_end_bus_number(t); // :371
    t.nregions() != 0 // :372 `!list_empty(&pci_mmcfg_list)`
}

/// ≙ `pci_mmcfg_check_end_bus_number()` (:322-338): overlap fixups
/// over the sorted list (end==start-crazy -> 255; overlap with the
/// NEXT region -> next.start-1).
pub fn pci_mmcfg_check_end_bus_number(t: &mut PciTable) {
    let n = t.nregions();
    for i in 0..n {
        if t.regions[i].end_bus < t.regions[i].start_bus {
            t.regions[i].end_bus = 255; // :327-328
        }
        if i + 1 >= n {
            break; // :330-332 "Don't access the list head !"
        }
        if t.regions[i].end_bus >= t.regions[i + 1].start_bus {
            t.regions[i].end_bus = t.regions[i + 1].start_bus - 1; // :335-336
        }
    }
}

/// ≙ `is_mmconf_reserved()` (:467-513) with the `is_reserved`
/// predicate injected (payload: the LIVE E820 map
/// `e820__mapped_all(start, end, E820_TYPE_RESERVED)`; the check
/// takes the INCLUSIVE-ish `[addr, addr+size)` form of :477 —
/// upstream passes `addr, addr + size`, and e820__mapped_all
/// semantics `entry->addr <= start && entry->addr+size >= end &&
/// entry->type == RESERVED` are the payload's wire-verified leg).
/// Returns false ≙ "smaller than 16 MiB after shrinking" (:485-486);
/// on success the "reserved as %s" print (:486-491) and — when the
/// size shrank — the end_bus/res/name update + "(size reduced!)"
/// print (:493-510).
pub fn is_mmconf_reserved(
    t: &mut PciTable,
    idx: usize,
    is_reserved: fn(u64, u64) -> bool,
    method: ReservedMethod,
) -> bool {
    let addr = t.regions[idx].res_start;
    let mut size = t.regions[idx]
        .res_end
        .wrapping_sub(t.regions[idx].res_start)
        .wrapping_add(1);
    let old_size = size; // :474

    while !is_reserved(addr, addr.wrapping_add(size)) {
        // :477-482 — NOTE: upstream passes `addr + size` as `end`;
        // the size >>= 1 walk.
        size >>= 1;
        if size < SZ_16M {
            break; // :479-480
        }
    }

    if size < SZ_16M && size != old_size {
        return false; // :484-486
    }

    // :488-491 dev_info(dev, "ECAM %pR reserved as %s") — dev==NULL
    // here (early path), pr_info flavour.
    let mut snap = t.snap(idx);
    snap.res_end = addr.wrapping_add(size).wrapping_sub(1);
    t.push_print(PciPrint::EcamReservedAs(snap, method));

    if old_size != size {
        // :493-508 update end_bus / res.end (res.name rewrite is the
        // "PCI ECAM %04x [bus %02x-%02x]" string — payload renders).
        t.regions[idx].end_bus = t.regions[idx].start_bus + ((size >> 20) - 1) as u8;
        let num_buses = (t.regions[idx].end_bus - t.regions[idx].start_bus + 1) as u64;
        t.regions[idx].res_end = t.regions[idx].res_start + (num_buses << 20) - 1; // :495-496
        let snap2 = t.snap(idx);
        t.push_print(PciPrint::EcamSizeReduced(snap2, size)); // :505-507
    }
    true
}

/// ≙ `pci_mmcfg_reserved()` (:515-580). `early` leg (:520-541): the
/// `dmi_get_bios_year() < 2016 && raw_pci_ops` gate then the E820
/// predicate; else unconditionally reserved. The late leg is the
/// hotplug/running-state path (:543-579): the ACPI-motherboard
/// predicate, then the `pci_mmcfg_running_state` tail (:571-578).
pub fn pci_mmcfg_reserved(
    t: &mut PciTable,
    idx: usize,
    early: bool,
    bios_year: i32,
    is_e820: fn(u64, u64) -> bool,
    is_acpi_mb: fn(u64, u64) -> bool,
) -> bool {
    if early {
        // :537-540 `if (dmi_get_bios_year() < 2016 && raw_pci_ops)
        //     return is_mmconf_reserved(e820__mapped_all, cfg, dev,
        //                               "E820 entry");`
        if bios_year < 2016 && t.raw_pci_ops != RawOps::None {
            return is_mmconf_reserved(t, idx, is_e820, ReservedMethod::E820Entry);
        }
        return true; // :542
    }
    // :544-560 acpi leg (`!acpi_disabled` — this boot: acpi on).
    if is_mmconf_reserved(t, idx, is_acpi_mb, ReservedMethod::AcpiMotherboardResource) {
        return true; // :545-547
    }
    // :549-553 "ECAM %pR not reserved in ACPI motherboard resources"
    // — recorded as the event-bearing fail-through (the EFI
    // MemoryMappedIO rescue leg :555-569 is hotplug-era; the payload
    // runs this leg only via pci_mmconfig_insert, out of era).
    // :571-578 `return pci_mmcfg_running_state;`
    t.mmcfg_running_state
}

/// ≙ `pci_mmcfg_reject_broken()` (:581-595).
pub fn pci_mmcfg_reject_broken(
    t: &mut PciTable,
    early: bool,
    bios_year: i32,
    is_e820: fn(u64, u64) -> bool,
) {
    let n = t.nregions();
    for i in 0..n {
        if !pci_mmcfg_reserved(t, i, early, bios_year, is_e820, |_s, _e| false) {
            let snap = t.snap(i); // :586-588 "not using ECAM (%pR not reserved)"
            t.push_print(PciPrint::NotUsingEcam(snap));
            t.free_all_mmcfg(); // :589 free_all_mmcfg()
            return; // :590
        }
    }
}

/// ≙ `pci_mmcfg_arch_init()` (mmconfig_64.c:133-145): map every
/// region (identity-map era: the [`crate::MmcfgRegion::mapped`]
/// bit; ioremap cannot fail — recorded), then
/// `raw_pci_ext_ops = &pci_mmcfg`. The failure leg
/// (`pci_mmcfg_arch_free` + init-failed) is wired in
/// `__pci_mmcfg_init` but unreachable here.
pub fn pci_mmcfg_arch_init(t: &mut PciTable) -> bool {
    let n = t.nregions();
    for i in 0..n {
        // pci_mmcfg_arch_map (:74-88): ioremap_cached(res.start,
        // resource_size) — cannot fail under the identity map.
        t.regions[i].mapped = true;
    }
    t.raw_pci_ext_ops = RawOps::Mmcfg; // :143
    true
}

/// ≙ `__pci_mmcfg_init()` (:683-706) — no guards of its own (the
/// callers gate `PCI_PROBE_MMCONF`/`known_bridge`).
pub fn __pci_mmcfg_init(
    t: &mut PciTable,
    early: bool,
    bios_year: i32,
    is_e820: fn(u64, u64) -> bool,
) {
    pci_mmcfg_reject_broken(t, early, bios_year, is_e820); // :687
    if t.nregions() == 0 {
        return; // :688-689 `if (list_empty(...)) return`
    }
    if t.pcibios_last_bus < 0 {
        // :691-699: walk the sorted list, stop at the first non-zero
        // segment; last zero-segment region's end_bus wins.
        for r in t.regions.iter() {
            if !r.used {
                break;
            }
            if r.segment != 0 {
                break; // :695 `if (cfg->segment) break`
            }
            t.pcibios_last_bus = r.end_bus as i32; // :696
        }
    }
    if pci_mmcfg_arch_init(t) {
        // :701-702 `pci_probe = (pci_probe & ~PCI_PROBE_MASK) | PCI_PROBE_MMCONF;`
        t.pci_probe = (t.pci_probe & !crate::PCI_PROBE_MASK) | PCI_PROBE_MMCONF;
    } else {
        t.free_all_mmcfg(); // :704 free_all_mmcfg()
        t.mmcfg_arch_init_failed = true; // :705
    }
}

/// ≙ `pci_mmcfg_early_init()` (:712-724). `mcfg_entries` is the
/// LIVE ACPI MCFG table's parsed entries (payload walks the table;
/// None ≙ no MCFG table => the `acpi_table_parse` leg does not run
/// — recorded: pci_parse_mcfg's absence keeps the list empty).
pub fn pci_mmcfg_early_init(
    t: &mut PciTable,
    io: &PciIo,
    bios_year: i32,
    is_e820: fn(u64, u64) -> bool,
    mcfg_entries: &[McfgEntry],
    oem_sgi: bool,
    header_revision: u32,
) {
    // :714 pr_debug("%s() pci_probe %#x") — KERN_DEBUG, compile-
    // filtered in the golden console (no event).
    if t.pci_probe & PCI_PROBE_MMCONF == 0 {
        return; // :716
    }
    if pci_mmcfg_check_hostbridge(t, io) {
        t.known_bridge = true; // :718 known_bridge = 1
    } else {
        // :720 acpi_table_parse(ACPI_SIG_MCFG, pci_parse_mcfg) —
        // a missing table makes pci_parse_mcfg never run (the
        // payload searched the live RSDT/XSDT):
        let _ = t.pci_parse_mcfg(mcfg_entries, oem_sgi, header_revision, bios_year);
    }
    __pci_mmcfg_init(t, true, bios_year, is_e820); // :721
                                                   // :722 set_apei_filter() — CONFIG_ACPI_APEI fn-pointer leg, zero
                                                   // stream effect (recorded).
}
