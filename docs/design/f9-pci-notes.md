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
| 18 | `vgaarb: setting as boot VGA device` / `bridge control possible` / `VGA device added: decodes=...,owns=...,locks=...` / `vgaarb: loaded` | drivers/pci/vgaarb.c:797/683+726/808/1540 (RESOLVED 2026-12-19, notes §9: the per-device lines fire from vga_arb_device_init's OWN pci_get_subsys loop (subsys_initcall_sync), not the bus notifier — scan completed earlier at level 4; that's why they sit directly before "loaded") |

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
- F.9b-1 — access layer (SPLIT OF F.9b; LANDED 2026-12-19,
  `9a5dc2d` + payload wiring): conf1/conf2 raw ops + ECAM table +
  pci_arch_init + pcbios leg, payload-integrated in the mb35
  window (golden #1-#3 re-earned, matrix f9b1 20/20).
- F.9b-2 — pci core objects + scan (REVISED 2026-12-19 after
  extracting the golden interleave from matrix-f9b1/logs/
  flag-2048.log L121-148): covers #8-#16 as ONE unit — the
  quirk/configure prints (#14 pci_fixup_video at
  pci_fixup_device(pci_fixup_header), #15 ext tags at
  pci_configure_device, #16 quirk_ich7_lpc) fire PER-DEVICE
  inside pci_device_add, i.e. interleaved with the per-device
  #11-#13 lines; the announcement window cannot be split at the
  device boundary, so quirks #14/#16 + ext tags #15 moved from
  the F.9c list to here. pci_create_root_bus (#8-#9 with real
  kobjects through the F.8 model), pci_scan_child_bus_extend ->
  pci_scan_slot -> pci_setup_device (#11-#13) incl. BAR
  resources + claims (pcibios_resource_survey_bus via
  pci_claim_resource, silent KERN_DEBUG legs) + the
  pcibios_resource_survey_bus tree inserts.
- F.9c — host-bridge ACPI leg (#4-#7, #10, #17: crs/e820 windows
  from the acpi-parse data + the root-bridge registration +
  pci_link configured-for lines), vgaarb (#18)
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
   RESOLVED (2026-12-19, probe.c read): dev_dbg-only lines
   ("scanning bus" :3099, "fixups for bus" :3116) + KERN_DEBUG
   pcibios_resource_survey_bus "Allocating resources"
   (i386.c:380) — below console_loglevel, absent from golden.

## 6. F.9b-2 verified anchors (line-checked 2026-12-19)

- `pci_create_root_bus` probe.c:1239-1264 (thin: alloc_host_bridge
  :686, dev.parent, list_splice_init(resources→windows), sysdata,
  busnr, ops, register_host_bridge); golden #8 prints via the
  `!parent` pr_info leg at :1080 (acpi_pci_root_add passes parent
  NULL, pci_root.c:1045) — NO device prefix.
- `pci_register_host_bridge` :995-1160: alloc_bus :1009;
  bus->number=busn_res.start=busnr :1018; pci_find_bus dup :1028;
  bridge dev_set_name "pci%04x:%02x" :1036; windows spliced off
  :1044; device_add(bridge) :1045; bus dev.class=pcibus_class,
  dev.parent=bridge :1060-1061; bus dev_set_name "%04x:%02x"
  :1063; device_register(bus) :1066; #8 :1077-1080; coalesce loop
  :1089-1106 (zeroed-marker release); initial-resources loop
  :1109-1144: IORESOURCE_BUS → pci_bus_insert_busn_res else
  pci_bus_add_resource (LIST APPEND ONLY, bus.c:64-76), offset-
  addr suffix (q35: no " (bus address ...)" legs), #9 print
  :1141; pci_root_buses add :1148-1150.
- Scan: pci_scan_child_bus_extend :3090 (slot loop :3102-3103,
  pcibios_fixup_bus :3117, bridge legs silent on q35 bus0 — no
  hdr-type-1 devices); pci_scan_slot :2872 (fn0-bail, next_fn
  :2824 multifunction-only); pci_scan_single_device :2786
  (pci_get_slot dedup → scan_device → pci_device_add);
  pci_scan_device :2604 (read_dev_vendor_id :2575 POSSIBLE_ERROR/
  0/0xffff/0xffff0000 bail; alloc :2506; vendor/device split
  :2616-2617; setup_device :2620).
- `pci_setup_device` :2025-2100+: hdr_type byte read :1922 →
  FIELD_GET :2038; dev_set_name "%04x:%02x:%02x.%d" :2064; class
  dword :1892 → dev->revision/dev->class :2070-2071; cfg_size
  :2075; fixup_early :2088; #11 print :2094-2096 + pci_type_str
  :1978-2013 (conventional endpoints; 00:02.0 = "PCIe Root
  Complex Integrated Endpoint" via pci_is_pcie+pcie_type).
- BARs: pci_read_bases :325 (cmd-decode disable :341-346,
  __pci_size_stdbars pre-read sizing, ROM :349, restore :352-354;
  header-0 call :2118 (6 BARs + PCI_ROM_ADDRESS));
  __pci_read_base :200-322: res->name=pci_name :209, POSSIBLE-
  ERROR guards :219-229, decode_bar :231, IO/MEM masks :234-240,
  64-bit merge :250-256, pci_size :262 (mirror EXISTS as
  pci_size_m), !sz64 → fail :259-260/:263-265, fail: flags=0
  :316-317, identity
  bus_to_resource round-trip check :291-314, #12/#13 print
  :319-321 `if (res->flags) pci_info("%s %pR")`; res_name table
  pci.c:813 ("BAR 0".."BAR 5", "ROM").
- Claims: pcibios_resource_survey_bus i386.c:378 (KERN_DEBUG line
  + allocate_bus_resources :236 + allocate_resources
  :310-324 called :384-385 + rom :388) called from acpi_pci_root chain
  pci_root.c:739; pcibios_allocate_dev_resources i386.c:252-312
  (r->parent skip, !r->start skip, cmd-IO/MEM disabled gate,
  pass==disabled → pci_claim_resource; claim-fail → save fw addr
  + start=0 reassign-pending; ROM-ENABLE turn-off :313-326);
  pci_claim_resource setup-res.c:136 (UNSET print leg,
  ROM_SHADOW silent-skip :152, pci_find_parent_resource root
  pick, request_resource_conflict — inserts dev->resource[idx]
  ITSELF into the live tree (r->parent set)).
- device_add: pci_device_add :2732-2784 — pci_configure_device
  :2458 FIRST (:2736; pci_configure_extended_tags :2279-2325
  called :2461: pci_is_pcie && DEVCAP EXT_TAG && !host->no_ext_-
  tags && !(ctl&EXT_TAG) → #15 print :2319 + set), fixup_header
  :2753 (pci_fixup_device quirks.c:202 section walk; FIXUP_CLASS
  header entries: pci_fixup_video fixup.c:354-401 (DECLARE
  :399-400) — vga_default_device()==NULL-early leg, cmd-decode
  set → disable_rom, release parent if claimed, res :=
  [0xC0000,0xDFFFF] MEM|ROM_SHADOW|PCI_FIXED, #14 print :394;
  quirk_ich7_lpc quirks.c:994-1004 (ICH8 registrations
  :1008-1012 incl 0x2918) → ich6_lpc_acpi_gpio :910 (byte 0x44 &
  0x80 → quirk_io_region(0x40, 128, resno 8, "ICH6 ACPI/GPIO/TCO")
  :659-688: word read, ~(size-1) mask, 0-skip, res name=pci_name
  flags=IO, pci_claim_resource success → #16 print); list_add
  bus_list :2764; device_add :2774 (F.8 model consumer).
- Golden interleave (flag-2048.log L129-148, VERIFIED): per-
  device blocks in devnr order 00:00.0(#11 only), 00:01.0(#11,
  BAR0 pref, BAR2, ROM, #14), 00:02.0(#11 PCIe-RCIEP, BAR0-3,
  ROM, #15), 00:1f.0(#11, #16 — NO BAR lines: BARs unset),
  00:1f.2(#11, BAR4, BAR5), 00:1f.3(#11, BAR4). The 7 root-bus
  resources of #9 order: [io 0x0000-0x0cf7] [io 0x0d00-0xffff]
  [mem 0x000a0000-0x000bffff] [mem 0x80000000-0xafffffff]
  [mem 0xc0000000-0xfebfffff] [mem 0x100000000-0x8ffffffff]
  [bus 00-ff] (last — secondary leg appended in
  acpi_pci_root_add pci_root.c, all window-flagged except bus).

## 7. §5 resolutions (from the F.9b-1 pinned reading)

- Q2 RESOLVED: x86_init.pci.arch_init is NULL on the PC subarch
  (arch/x86/kernel/x86_init.c:111-115) → pcbios stays 1 →
  pci_pcbios_init runs SILENTLY (no $PCI on SeaBIOS: pci_bios_-
  present false) and pci_direct_init runs from init.c:46.
- Q3 RESOLVED: the " window" suffix on #9 comes from
  IORESOURCE_WINDOW through %pR (lib/vsprintf.c:1142), set by the
  acpi-side resource producers (F.9c crs leg) — NOT by
  pci_bus_add_resource, which is a pure list append
  (drivers/pci/bus.c:64-76). Global-tree insertion for the root
  windows is NOT done by that path (pcibios_*_allocate* legs
  only; root windows themselves stay un-inserted in this era).
- Q5 RESOLVED: pci_mmcfg_late_insert_resources (mmconfig-shared.c
  :744-776, late_initcall) is the ONLY iomem insert for ECAM;
  outside the model era, honestly uninserted at model end
  (payload gate asserts iomem child list empty).

## 8. F.9b-2 part 2/2 landing decisions (2026-12-19)

- INITCALL SPLIT (payload wiring): the golden #8-#16 stream is
  produced inside pci_scan_bus... legs driven from the pcibios and
  probe initcalls, which per the pinned System.map
  (builds/defconfig-20261217T021654Z) are `.initcall2.init`
  (postcore) cells: pcibus_class_init @ffffffff8370334c BEFORE
  pci_driver_init @ffffffff83703350, then pci_arch_init (arch,
  level 3) @...33e8 and acpi_init (subsys, level 4) @...34c8.
  The engine walk was therefore SPLIT exactly at the level-3/4
  boundary: `f5_run_postcore_initcalls(zp)` runs levels 0..=3 via
  per-level `init::do_initcall_level` immediately before mb35
  (the PCI host window), and `f5_run_initcalls` (mb41f) walks
  levels 4..=7 only. The two level-2 cells are real
  `global_asm!` `.initcall2.init` entries in the payload image
  (pcibus_class before pci_driver), their wrappers named through
  `f5_initcall_name`, and link.ld KEEP-s `.initcall2.init`.
  Gates: level-2 span len==2 + cell-word pins, whole-table
  cells==4, per-walk calls+blacklisted==2, and
  `model_pci_objects_live()` proving `bus_is_registered(&PCI_BUS_TYPE)`
  + `class_to_subsys(Some(&PCIBUS_CLASS))` after the walk — the
  initcall leg registers the bus/class objects for real.
- F.8a/F.8b MOVE: `f8a_ksysfs_init` + `f8b_driver_init` moved
  from the mb41f window to the boot sequence BETWEEN mb34 and the
  postcore walk, matching upstream `do_basic_setup`
  (init/main.c:1466-1475: ksysfs_init :1469, driver_init :1470,
  do_initcalls :1473). mb36f's device_register legs need the
  F.8b ksets to exist first; both legs print nothing, so the
  golden stream is unchanged at either position.
- DEVCTL WMASK LIVE FACT (dbg-f9b2g live boot): QEMU's e1000
  model MASKS the EXT_TAG write — after the
  pci_configure_extended_tags RMW the DEVCTL read-back keeps
  0x0000 while the same-leg FLAGS/DEVCAP reads return
  0x0091/0x00008020. The baseline never reads the bit back
  (drivers/pci/probe.c:2284-2325 fires the write and moves on;
  no consumer in this era), so the payload pin is the ACCESS
  succeeding on the right register and the ext_tag_set object
  bit is the kernel's belief state, exactly as upstream keeps
  it. The crate emulator models the same masking (wmask 0 on
  DEVCTL) so host cells and live VM agree.

## 9. F.9c producer map (line-verified 2026-12-19, pinned v7.3.9)

- #4/#5: `pci_acpi_crs_quirks` (arch/x86/pci/acpi.c:198; prints
  :237-240 "Using/Ignoring %s host bridge windows from ACPI..."
  + :246-248 "%s E820 reservations..."), called as the FIRST
  statement of `acpi_pci_root_init` (drivers/acpi/pci_root.c:1109-
  1117, before acpi_scan_add_handler_with_hotplug). Both print
  "Using" on q35: defaults pci_use_crs=true (:26), pci_use_e820=
  true (:25); the two auto-disable legs (bios-year <2008 & 32-bit
  iomem; year >= 2023) need dmi_get_bios_year — payload models
  the -1 (no DMI) outcome honestly; the "Please notify" extra
  line fires only with pci= cmdline e820 overrides (absent).
- #6: `acpi_pci_root_add` (pci_root.c:68): _SEG eval, then
  try_get_root_bridge_busnr evaluates _CRS then _BBN into
  root->secondary (flags IORESOURCE_BUS — THE same busn spec
  appended to the window list as #9's last entry), then pr_info
  "PCI Root Bridge [%s] (domain %04x %pR)" (~:697). Attaches
  through the PNP0A08 scan handler during acpi_init (level 4).
- _OSC trio: negotiate_os_control(root,&no_aspm) called right
  after #6: decode_osc_support "OS supports [...]" (pci_root.c:
  583), "platform does not support [LTR]" (:388), "OS now
  controls [PME PCIeCapability]" (:598). control word from the
  _OSC evaluate; support bits are the fixed OS mask.
- #8-#10: `acpi_pci_root_create` (pci_root.c:1015): ops->init_
  info + ops->prepare_resources (x86 crs/e820 window walk,
  arch/x86/pci/acpi.c) -> pci_acpi_root_add_resources(info) ->
  pci_add_resource(&info->resources, &root->secondary) (bus spec
  LAST, :1043) -> pci_create_root_bus (:1045, #8/#9 — the
  LANDED F.9b-2 crate leg) -> OSC_OWNER decode into
  host_bridge->native_{pcie_hotplug,shpc_hotplug,aer,pme,ltr,
  dpc} (:1076-1085) -> dev_info "OS native features:
  SHPCHotplug%c PCIeHotplug%c PME%c AER%c DPC%c LTR%c"
  (:1087-1093, #10) -> pci_scan_child_bus (:1097, #11-#16 —
  landed crate). Golden interleave: #10 sits BETWEEN the [bus
  00-ff] resource line and the first device line (reference-
  defconfig L195-L197).
- #17: `acpi_pci_link_add` (drivers/acpi/pci_link.c): attach per
  PNP0C0F device in namespace order (LNKA-H, GSIA-H are all
  PNP0C0F on q35); acpi_pci_link_get_possible (_PRS -> possible
  []), acpi_pci_link_get_current (_CRS -> link->irq.active),
  then pr_info "Interrupt link %s configured for IRQ %d";
  "Interrupt link %s disabled" when !device->status.enabled;
  list_add_tail onto acpi_link_list; _DIS eval.
- #18: `vga_arb_device_init` (drivers/pci/vgaarb.c:1518,
  subsys_initcall_sync — level-4 SYNC tail): misc_register
  vga_arbiter + bus_register_notifier(pci_bus_type) + the
  pci_get_subsys walk over EXISTING devices calling
  vga_arbiter_add_pci_device (:736) per pci_is_vga device, then
  pr_info "loaded" (:1540). Per-device: CMD word read (IO/MEM
  -> owns LEGACY_IO/MEM; golden owns=io+mem from CMD 0x0007),
  bridge-forwarding walk (root bus self==NULL: no clear),
  vga_is_boot_device -> "setting as boot VGA device" (:797),
  vga_arbiter_check_bridge_sharing -> "bridge control possible"
  (:683 empty-list leg), list_add + "VGA device added: decodes=
  %s,owns=%s,locks=%s" (:808). vgaarb_info prefix "vgaarb: ".
- SUB-SEQUENCING (my decision): F.9c-1 = root-bridge ACPI leg —
  pci_acpi_crs_quirks (#4/#5) + acpi_pci_root_add over the
  parsed ACPI namespace (PNP0A08 attach, _CRS busn -> secondary)
  (#6) + the _OSC negotiation model (#7 trio) +
  acpi_pci_root_create feeding the LANDED pci_create_root_bus/
  scan (re-earning the mb36f _CRS-window feed from the root
  info) + #10 native decode; F.9c-2 = pci_link objects +
  #17 re-earned from namespace PNP0C0F _PRS/_CRS (retires the
  mb38f ad-hoc IRQ table); F.9c-3 = vgaarb objects + #18 +
  "loaded" (retires the mb40f window). Each lands with host
  cells + live gates + matrix 20/20.
- **LANDED (F.9c-1, 2026-12-19)**: the #7 trio is NOT a model —
  the exec.rs scoped AML interpreter + osc.rs bus.c/pci_root.c
  legs execute the LIVE `_OSC` template (grant 0x14, LTR masked by
  the aml_int(0x1E) AND); the L177 platform leg (NOT in the map
  above — bus.c:455-520 acpi_bus_osc_negotiate_platform_control +
  bus.c:328-420 acpi_osc_handshake) is the config-derived 0x2a7eee
  mask + LIVE `_SB_._OSC` probe (ABSENT on q35 → the silent-Err
  return, so only the support-mask line prints); #10 renders from
  the OSC_OWNER clear-only decode of the granted 0x14 into the
  real pci_host_bridge native_* fields; #4/#5 render FROM the
  MB36F_USE_CRS/MB36F_USE_E820 mirrors and the pcicfg-drop leg
  consumes the CRS static. Evidence: docs/evidence/
  f9c1-osc-20261219/ (per-size window byte-exact ×4).

## 10. The per-size _CRS contract (found by the f9b2 matrix, 2026-12-19)

The first f9b2 matrix (17/20) caught the part 2/2 mb36f endstate
gate panicking at -m 256/512/4096 while 2048 passed: the functional
path reads the LIVE `_CRS`, and the q35/SeaBIOS windows are NOT
memory-size invariant. Verified against ALL FOUR reference goldens
(the announcement-era model had silently printed the 2048 geometry
at every size — a deviation no era checker compared):

| window | -m 256 | -m 512 | -m 2048 | -m 4096 |
|--------|--------|--------|---------|---------|
| io 0-0cf7 / io d00-ffff / mem a0000-bffff / mem c0000000-febfffff | constant | constant | constant | constant |
| 32-bit hole (idx 3) | 0x1000_0000-0xafff_ffff | 0x2000_0000-0xafff_ffff | 0x8000_0000-0xafff_ffff | 0x8000_0000-0xafff_ffff |
| 64-bit hole (idx 5) | 0x1_0000_0000-0x8_ffff_ffff | same | same | 0x1_8000_0000-0x9_7fff_ffff |

Rules: the 32-bit hole ends at 0xafff_ffff with a 16MB-aligned
start at the VM RAM top (clamped >= 0x8000_0000); the 64-bit hole
is a fixed 32GiB (0x8_0000_0000) window, 1GiB-aligned, sliding
above RAM top; both are always clear of usable e820 RAM. The
endstate gate now pins the four constants and drives the two RAM-
top windows from those invariants (incl. a live kernel-e820
non-overlap check). With the fix, ALL FOUR sizes render their own
golden's window + scan lines byte-exactly from the live _CRS
(f9b2v2 boots, verified 2026-12-19) — strictly stronger than the
announcement model ever was. Two related gate-bug fixes in the
same pass: (a) the bogus "acpi_pci_root_validate_resources"
geometry panic REMOVED (no such leg upstream —
pci_acpi_root_prepare_resources, arch/x86/pci/acpi.c:500-522,
filters only the BUS type + pcicfg ioport when pci_use_crs), and
(b) the 32GiB invariant constant corrected (0x0008_0000_0000,
not 0x8000_0000_0000).

## 11. F.9c-2 pci_link implementation map (line-verified 2026-12-19)

Producer chain (drivers/acpi/pci_link.c, pinned v7.3.9):
- acpi_pci_link_init (:907-921, called from acpi_scan_init,
  scan.c:2902, BEFORE acpi_bus_scan) registers pci_link_handler
  (:43, ids {"PNP0C0F"}); every matching namespace device then
  attaches during the DFS scan — LNKA..LNKH then GSIA..GSIH in
  namespace order = golden L217-L232 order (PCI0 root bridge is
  the earlier `_SB_` child, so the whole #6-#16 window precedes).
- add (:713-761): kzalloc link; get_possible (:146-166) =
  acpi_walk_resources(_PRS, check_possible :82-141 — ExtIRQ
  interrupts[] appended to possible[ACPI_PCI_LINK_MAX_POSSIBLE=16]
  while i<16; START/END_DEPENDENT OK; failure → possible_count 0,
  NEVER fails add); get_current (:216-268 — acpi_strict==0 at
  boot skips the _STA leg; acpi_walk_resources(_CRS, check_current
  :171-210: first non-blank IRQ/ExtIRQ interrupts[0], AE_CTRL_-
  TERMINATE; failure only -ENODEV under strict) → irq.active;
  pr_info "Interrupt link %s configured for IRQ %d" at :736
  UNCONDITIONAL (name = acpi_device_bid = pnp.bus_id); "disabled"
  :746 iff !status.enabled (status = the _STA captured at scan
  time, acpi_bus_get_status default PRESENT|ENABLED|VISIBLE|
  FUNCTIONING=15 on AE_NOT_FOUND); list_add_tail :748 (registration
  ORDER object state); then evaluate _DIS (:752, ignored result).
- The per-device status leg for the "disabled" line comes from
  the SCAN-time _STA (IQST(PRQx): bit7 set → 9 = present but NOT
  enabled; no _STA → 15). All eight LNKA-H bits read clear at
  boot (no golden "disabled" line).

Firmware facts (LIVE fixtures, decoded via acpi-parse this
session): LNKA-H `_HID` PNP0C0F, `_UID` 0-7, `_PRS` ExtIRQ
{5,10,11} (item 0x89 LARGE: len LE16, flags 0x09, count, u32×n
— byte-verified against aml_resource_extended_irq, amlresrc.h:
261-268 + acpi_rs_convert_ext_irq, rsirq.c:156-212); `_CRS` =
Method(0) `Return(IQCR(PRQx))` — calls have NO opcode: NameString
then args (QEMU aml_call1, hw/acpi/aml-build.c:808-816);
IQCR(flags 0x09 = 1 arg, Serialized) = Name(PRR0, Buffer{ExtIRQ
template irq=0}) + CreateDWordField(PRR0, 5, PRRI) — offset in
BYTES per acpi_ds_create_buffer_field (dsopcode.c:168-175
"Offset is in bytes") — + Store(And(Arg0,0x0F,0x00-null), PRRI) +
Return(PRR0); `_DIS` = Or(PRQA, 0x80, PRQA) (live PIRQRC RMW);
GSIA-H `_UID` 0x10-0x17, static `_PRS`=`_CRS` ExtIRQ {16+i},
empty `_DIS`. PRQx = 8-bit Fields of OperationRegion
`_SB_.PCI0.SF8_.PIRQ` space=2 (PCI_Config) addr 0x60 len 0xc,
_ADR 0x001F0000 (00:1f.0); PRQE-H behind bit offset 64 = the
0x68 ReservedField gap. Golden: LNKA 10 B10 C11 D11 E10 F10 G11
H11 = And(live PIRQRC, 0xF); GSIA-H 16..23 static.

Implementation (retires the whole mb38f ad-hoc evaluator in the
entry crate): extend exec.rs with (a) NameString→Method calls
(arg count from the method flags; 0x00 NullName target
placeholders per build_opcode_2arg_dst, aml-build.c:685-695),
(b) Name/Buffer decls inside method bodies (method-local scope
frame; deviation vs ACPICA's persistent module-scope creation —
single-boot-thread, no external PRR0/PRRI references), (c)
CreateDWordField over local/Arg buffers + Store into buffer
fields (exists for caller buffers — generalize the source), (d)
namespace Field read/write through a caller-supplied region-op
hook (payload: raw PCI conf1; host tests: fixture bytes), (e)
standalone And/Or-with-target statements. New `link.rs` in the
acpi crate: AcpiPciLink objects {name, possible[16]+count,
active, enabled} + add() walk in namespace DFS order + event
emission for the two pr_infos; the payload renders #17 from
object state with gates on possible[]/active/_DIS bit7 read-back
and retires mb38f + its panic sentinel's synthetic arms.

Implementation record (F.9c-2, 2026-12-19, landed as designed):
- The IQCR opcode inventory decoded exactly as planned: 0x08 Name,
0x11 inline Buffer, 0x8A CreateDWordField (NOT IndexField —
amlcode.h:80), 0x70 Store, 0x7B And / 0x7D Or with the 0x00
NullName placeholder (QEMU build_opcode_2arg_dst), 0xA4 Return;
call legs are NameString-then-args with argc = flags & 7 (IQCR
flags 0x09). IQCR's And takes 0x68 (NUMERIC Arg0) as its first
TermArg — handled by the Arg0-0x6F range in termarg, and Field
call-arguments read through RegionOps at the call boundary
(Int-valued pass-by-value, matching the pinned programs' shape).
- link_possible mirrors check_possible's fill-at-raw-index
continue-on-zero QUIRK: acpi_rs_decode_bitmask (rsutils.c:28-47)
stores the BIT INDEX, so a mask with bit0 yields interrupts[0]==0
→ "Invalid _PRS IRQ 0" hole at possible[0] while possible_count
counts only non-zeros; blank-vs-nonblank terminate is decided on
the RAW interrupt_count, not on the post-filter count.
- link.rs splits add() into add_prepare (status + possible +
current) / render callback (the two pr_infos, called by
acpi_pci_link_init_all BETWEEN get_current and list_add_tail +
_DIS) / add_finish (registered flag + _DIS status-ignored). The
live PIRQRC RMW therefore interleaves with the console exactly as
inside upstream add().
- Payload: PirqCfgOps implements exec::RegionOps over the raw conf1
accessors and pins the resolved endpoint (adrs == [0x001F0000],
bits ∈ {8,16,32}, reg + width ≤ 0x100) — the crate side already
rejects other region spaces (AmlUnsupportedRegion). The ENTIRE
mb38f evaluator (Mb38fEnv/V/Ret/View, eval_term/eval_body/
eval_method/store/field_reg/reg_read/write, pkglen/by_seg/seg/
busid, ~700 lines including its fail-loud arms) is deleted; only
the shared mb38f_child namespace helper (other subsystems'
consumer) and the window sentinel remain — the sentinel now wraps
genuine crate AML errors plus the object-state/read-back gates, no
synthetic message derivation remains anywhere in the path.
- Host differential: acpi-parse/tests/link_devices.rs
f9c2_live_link_objects asserts the 16-link census on ALL FOUR live
DSDT fixtures: names/order LNKA..H,GSIA..H, _UID
0..7/0x10..0x17, possible {5,10,11}/{16+i}, active
{10,10,11,11,10,10,11,11,16..23} = golden L217-L232,
render-before-register, and the REGION ACCESS CENSUS 24 reads + 8
writes (each LNKA-H: _STA read + IQCR-arg read + _DIS RMW; GSIA-H
touch nothing); the disabled cell (bit7 pre-set → _STA 9) keeps
BOTH pr_infos and active = 11; the link_possible cell pins the
mask/ExtIRQ/blank/hole/terminate legs.




## 12. F.9c-3 vgaarb implementation map (line-verified 2026-12-19)

Pinned producer: drivers/pci/vgaarb.c.

- vga_arb_device_init :1520-1543 (subsys_initcall_sync; in THIS
  build System.map puts it in the __initcall4s SYNC run gathered
  right before __initcall5_start — the golden places the four lines
  between the M-B.39-F e820 tail and the HPET cluster): silent
  misc_register + bus_register_notifier, then the pci_get_subsys
  walk over the global device list with the pci_is_vga filter, then
  pr_info "loaded" (file pr_fmt "vgaarb: ").
- pci_is_vga (include/linux/pci.h:794-802): pdev->class >> 8 ==
  PCI_CLASS_DISPLAY_VGA 0x0300 or PCI_CLASS_NOT_DEFINED_VGA 0x0001.
  PciDevRec.class already IS dev->class (24-bit), so the payload
  pair is (class >> 8) & 0xffff.
- vga_arbiter_add_pci_device :736-819 IN ORDER:
  vgadev_find duplicate (BUG_ON leg → VgaErr::Duplicate),
  decodes = LEGACY_IO|LEGACY_MEM|NORMAL_IO|NORMAL_MEM (:764-765),
  vga_decode_count++ (:768), owns from the LIVE PCI_COMMAND IO/MEM
  enables (:774-778), the bridge-forwarding walk (:780-794: every
  ancestor bus->self's PCI_BRIDGE_CONTROL (0x3e) bit 0x08 CLEAR
  zeroes owns — leaf-first, breaks at the first blocker),
  vga_is_boot_device → "setting as boot VGA device%s" +
  vga_set_default_device (:796-801, the suffix
  " (overriding previous)" reads the PREVIOUS default), then
  vga_arbiter_check_bridge_sharing (:803 → :674-729; the vgadev is
  NOT yet on the list, so the empty-list leg reads vga_count), then
  the flag print inside check_bridge_sharing (:725-728
  "bridge control possible" / "no bridge control possible"), THEN
  list_add_tail + vga_count++ + "VGA device added:
  decodes=%s,owns=%s,locks=%s" (:806-811).
- check_bridge_sharing hierarchy walk (:687-723): walks `while
  (new_bus)` INCLUDING the root bus whose new_bridge is NULL — the
  NULL==NULL pointer-equality leg marks every root-hanging
  registered device NOT bridge_has_one_vga (the second root-bus VGA
  therefore prints "bridge control possible" for ITSELF — checked
  before list_add — while clearing the FIRST device's flag). The
  model reproduces this as the ancestor chain plus one trailing
  None pass (host cell second_root_vga_keeps_default_and_loses_
  bridge_flag).
- vga_is_boot_device :587-663 legs in source order: an incumbent
  is_firmware_default device rejects every later candidate
  (:596-603); is_firmware_default (x86: == sysfb primary display)
  accepts (:605-608); an incumbent with owns==LEGACY_MASK rejects
  (:617-624); self owns==LEGACY_MASK accepts (:626-628); the rest
  is the integrated/discrete-GPU arbitration (:630-659) requiring
  acpi_dev_is_video_device — OUT OF MODEL: VgaErr::OutOfModel,
  never a fabricated choice.
- vga_iostate_to_str :63-76 masks to LEGACY_IO|LEGACY_MEM only:
  3→"io+mem" 1→"io" 2→"mem" else "none".

Payload composition (main.rs mb40f rewrite):
- pci::vgaarb::add_pci_device runs per candidate over
  F9_PCI_OBJECTS dev_order (= the bus->devices scan order the
  pci_get_subsys walk iterates); anc = [] (root bus; census gate
  hdr_type == 0 for all six records), is_firmware_default = false
  behind the zeropage gate below.
- VgaConf1 implements VgaCfg over the raw conf1 accessors:
  command = word@0x04, bridge_control = word@0x3e. The q35 fixture
  never reads 0x3e (empty ancestor chains) — pinned out-of-model,
  not skipped.
- Firmware-default gate: vga_is_firmware_default compares
  screen_info_pci_dev(&sysfb_primary_display.screen). A firmware
  framebuffer in the zeropage (orig_video_isVGA ∈ {0x23 VLFB, 0x70
  EFI} at +0x0f, or lfb_base ≠ 0 at +0x18) makes that comparison
  live (aperture→device resolution needs the sysfb walk) ⇒ sentinel
  B-40-1. Text-mode screen_info ⇒ no firmware default for ANY
  candidate — the modeled legs cover the walk.
- Events render in machine-recorded order with dev_prefix + literal
  "vgaarb: "; "vgaarb: loaded" closes.
- Endstate gates: count == 1, decode_count == 1, nevts == 3,
  default device devfn 0x08 (golden 0000:00:01.0) on the root
  domain/bus, registered && !is_firmware_default &&
  bridge_has_one_vga, decodes == 0x0f, locks == 0, owns ==
  LEGACY_MASK, and a FRESH conf1 PCI_COMMAND re-read still shows
  IO|MEM (owns re-earned, not replayed).
- The old mb40f ad-hoc window (bus re-walk, pinned-out multi-VGA
  posture, local iostate strings) is fully replaced by the crate
  object machine; the crate half landed a5ee6d6 with 8 host cells.
