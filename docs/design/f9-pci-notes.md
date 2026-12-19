# F.9 — PCI subsystem: derivation notes (pinned v7.3.9, 2026-12-19)

Inventory obligation (docs/inventory/08): **F.9 — PCI subsystem
objects (rust/drivers/pci)**: pci_dev/pci_bus/resource objects over
the EXISTING conf1 layer; BAR assignment real; vgaarb + enumeration
windows re-earned. Functional-obligation rows M-B.37-F (enum
window), M-B.38-F (host-bridge/ECAM window), M-B.44-F (vgaarb)
name the announcement models this unit REPLACES: the current
payload emits the ENTIRE PCI window byte-correctly from the
mb37f_pci_enumeration_window / mb40f_vgaarb_window announcement
models (conf1 reads feed the TEXT, no objects/state survive). The
F.9 endstate: the window lines originate from real pci_host_bridge
/ pci_bus / pci_dev objects with real resource entries, and the
byte-exact stream is RE-EARNED from that path before the synthetic
models retire.

## 1. Producer anchor map (line-verified this session unless marked OPEN)

Stream order below == golden reference-m4096 window (offsets
verified against matrix-f8c2/logs/flag-4096.log, which emits the
identical window from the announcement path).

| # | golden line | producer (pinned) |
|---|-------------|-------------------|
| 1 | `PCI: ECAM [mem 0xb0000000-0xbfffffff] (base 0xb0000000) for domain 0000 [bus 00-ff]` | arch/x86/pci/mmconfig-shared.c:113 `pci_mmconfig_add` |
| 2 | `PCI: ECAM [...] reserved as E820 entry` | mmconfig-shared.c:489 (`is_mmconf_reserved(..., method)`, method "E820 entry" — add_arch leg) |
| 3 | `PCI: Using configuration type 1 for base access` | arch/x86/pci/direct.c:264-268 `pci_direct_init` (sets raw_pci_ops = pci_direct_conf1) |
| 4 | `PCI: Using host bridge windows from ACPI; if necessary, use "pci=nocrs" and report a bug` | arch/x86/pci/acpi.c:237-240 (crs/e820 quirks print) |
| 5 | `PCI: Using E820 reservations for host bridge windows` | arch/x86/pci/acpi.c:247-248 |
| 6 | `ACPI: PCI Root Bridge [PCI0] (domain 0000 [bus 00-ff])` | drivers/acpi/pci_root.c:697 |
| 7 | `acpi PNP0A08:00: _OSC: OS now controls [PME PCIeCapability]` | drivers/acpi/pci_root.c:598 decode_osc_control |
| 8 | `PCI host bridge to bus 0000:00` | drivers/pci/probe.c:1080/1082 (pci_create_root_bus) |
| 9 | `pci_bus 0000:00: root bus resource [... window]` x6 + `[bus 00-ff]` | probe.c:1139 `pci_bus_add_resource` |
| 10 | `acpi PNP0A08:00: OS native features: SHPCHotplug- ...` | pci_root.c:1087 |
| 11 | `pci 0000:00:DD.F: [VVVV:DDDD] type 00 class 0xNNNNNN conventional PCI endpoint` | probe.c:2094-2096 (pci_setup_device) + :2005 pci_type_str |
| 12 | `BAR n [mem/io ... (pref)]` | probe.c:320 (res print in the pci_read_bases leg, res_name "BAR %u") |
| 13 | `ROM [mem ... pref]` | same leg, rom attribute (probe.c pci_read_bases :~296+) |
| 14 | `Video device with shadowed ROM at [mem 0x000c0000-0x000dffff]` | arch/x86/pci/fixup.c:394 |
| 15 | `pci 0000:00:02.0: enabling Extended Tags` | probe.c:2319 (pci_configure_ext_tags within pci_configure_device) |
| 16 | `quirk: [io 0x0600-0x067f] claimed by ICH6 ACPI/GPIO/TCO` | drivers/pci/quirks.c:687 quirk_io_region + ich6_lpc_acpi_gpio :917 (PMBASE read gates) |
| 17 | `ACPI: PCI: Interrupt link LNKx configured for IRQ n` (+GSIA-H) | drivers/acpi/pci_link.c:736 |
| 18 | `vgaarb: setting as boot VGA device` / `bridge control possible` / `VGA device added: decodes=...,owns=...,locks=...` / `vgaarb: loaded` | drivers/pci/vgaarb.c:797/683+726/808/1540 (registration-vs-initcall stream interleaving OPEN: verify which notifier leg registers 00:01.0 in this config) |

Initcall anchors: `pci_arch_init` arch_initcall
(arch/x86/pci/init.c:11-47: pci_mmcfg_early_init :15-16 ->
x86_init.pci.arch_init -> x86_create_pci_msi_domain ->
[pcbios gate] -> pci_pcbios_init -> pci_direct_init :39);
`pci_subsys_init` subsys_initcall (arch/x86/pci/legacy.c:65-80:
x86_init.pci.init() -> pci_legacy_init -> pcibios_scan_root(0);
then pcibios_fixup_peer_bridges/init_irq/pcibios_init). The
ACPI root bridge (#6-#10) fires from acpi_pci_root_add
(pci_root.c:637, .attach of the PNP0A08 driver) — its POSITION in
the stream (between #5 and #8) is set by the acpi device-attach
order; the payload currently models that ordering in mb37f.

## 2. What already exists in the payload (reused, not rebuilt)

- conf1 config access: main.rs `conf1_entry`/`cfg_l|w|b` (+writes)
  — wire-verified since M-B.37 era (the conf1_entry<<8 lesson).
- `pci_size_m` = probe.c BAR-sizing mirror (already line-checked).
- `%pR` printers + the `pci %04x:%04x:%04x.%u` device prefix.
- F.5 initcall engine + the PREL32 section table — pci_arch_init /
  pci_subsys_init become REAL table entries at their levels.
- F.8 device model: pci_host_bridge/pci_bus/pci_dev are plain
  `struct device` users — base::bus_register(pci_bus_type),
  class_register(pci_class), device_add/device_initialize/
  put_device, the dev_root/klist machines are all LIVE now.
- F.3/F.1 resource-ish state: memblock regions, the reserved-map
  (E820 queries for #2/#5 exist as MB5C_RESERVED).
- acpi-parse crate: MCFG (§ #1 domain/bus range), DSDT-fixed
  link data (LNK*/GSI*), the F.7 MADT topology.

## 3. Object model to build (rust/drivers/pci)

- `raw_pci_ops` (conf1) + optional ECAM raw_pci_ext_ops over a
  pci_mmcfg_region table (sorted list, per mmconfig-shared.c).
- pci_sysdata (domain, node) / pci_host_bridge (probe.c:1007+
  alloc+dev_set_name "pci%04x:%02x" :1036) / pci_bus (%04x:%02x
  :1063, self/parent/slots[32] x 8 devfn) / pci_dev (dev.kobj
  parent=bus, dev_set_name :2064, resource[6+1+bridge], hdr_type,
  class, vendor/device, bus link) — slot array capacities:
  bus0 flat q35 geometry = 5 devices observed; size tables from
  the matrix geometry, NOT inventing hotplug.
- kernel/resource.c core (rust/kernel/resource): resource tree
  (insert_resource/request_resource/__request_region for the
  ECAM + ICH6 claim + BARs + host windows) — this is the F.9
  resource-CORE prerequisite; today only memblock models
  allocation. Anchor lines (already pinned earlier): resource.c
  :283 :340 :990 :1010 :1409.
- pci_setup_device over conf1 + pci_read_bases BAR/ROM decode +
  pci_configure_device (ext tags) + the fixup chain MINIMAL SET
  (pci_fixup_video shadow-ROM leg + ICH6 claim — the two that
  PRINT in this window; the generic DECLARE_PCI_FIXUP* machinery
  lands as a table with just these entries — recorded).

## 4. Unit decomposition (my sequencing decision, dependency-derived)

- F.9a — resource core: rust/kernel/resource (struct Resource,
  the tree, insert/request/conflict legs incl. IORESOURCE_UNSET,
  %pR-compatible fields) + host tests vs the C semantics. No boot
  surface yet (consumed by F.9b).
- F.9b — pci core objects + scan: access layer as raw_pci_ops
  objects, pci_create_root_bus (#8-#9 with real kobjects
  registered through the F.8 model), pci_scan_child_bus ->
  pci_setup_device (#11-#13) incl. BAR resources into the
  resource tree; #1/#2/#3 as mmconfig/conf1 objects (MCFG-driven,
  E820-reserved check against MB5C_RESERVED); host tests +
  payload integration at the SAME stream positions (the
  announcement window REMAINS as the byte-exact gate, fed from
  the real objects; synthetic emit deleted only after the diff
  proves object-driven emission identical).
- F.9c — host-bridge ACPI leg (#4-#7, #10, #17: crs/e820 windows
  from the acpi-parse data + the root-bridge registration +
  pci_link configured-for lines), quirks (#14-#16), vgaarb (#18)
  re-earned from the registered class-0300 device.
- Each sub-unit: gates re-anchor onto the LIVE object state
  (host cells + payload endstate gates), matrix re-run 20/20 on
  the new image before the next sub-unit starts.

## 5. Open questions (resolve by pinned reading before each sub-unit lands)

1. #18 vgaarb: exact registration mechanism for 00:01.0 with no
   DRM driver (pci_notify leg?) + the "loaded" ordering vs the
   device lines (vgaarb.c:1540 function attribution).
2. The pcbios gate in pci_arch_init on X86_SUBARCH_PC (does
   pci_pcbios_init run? does it print on q35?) — pins whether
   pci_direct_init runs from init.c:39 or from the legacy path.
3. pci_bus_add_resource "window" suffix rule (#9: which entries
   get " window") + bridge window origin list (acpi.c walk).
4. LNKA-H + GSIA-H IRQ values' source path for the REAL model
   (currently announced from fixed model data) — pin the
   pci_link add/configure flow vs our acpi-parse link table.
5. `pci_mmcfg_late_init` vs `pci_mmconfig_add` timing: #1/#2 print
   during early init (arch era) while late_insert_resources is a
   late_initcall (different line, absent in the golden — confirm
   it prints nothing when already inserted).
6. Where pci_scan_root_bus "pci_bus %04x:%02x: card bus max..."
   etc. — CONFIRM none of the intermediate probe.c prints fire on
   this geometry (the golden is the arbiter: window lines only).
