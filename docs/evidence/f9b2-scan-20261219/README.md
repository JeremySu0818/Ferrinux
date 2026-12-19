# F.9b-2 — PCI objects + scan (`rust/drivers/pci::probe`) — LANDED 2026-12-19

Obligation: docs/inventory/08-functional-obligations.md (F.9b-2
row); design: docs/design/f9-pci-notes.md §4 + §6 + §8 + §10.
Landed in two commits: part 1/2 `8255ce1` (the crate probe half + 8
host differential cells), part 2/2 (payload wiring, this evidence,
image `38569bae…`, matrix f9b2b 20/20).

## Scope (golden lines #8-#16 re-earned from live objects)

`drivers/pci/probe.c` + the i386/x86 survey family transcribed
leg-by-line (all cites line-verified against
`/home/jeremy/ferrinux-ref/linux` v7.3.9):

* `pci_create_root_bus` (probe.c:1033-1197): the coalesce pass
  (:1089-1106, single forward pass, full-flags equality +
  adjacency), the per-window `pci_bus_add_resource` appends with
  the #9 prints (:1109-1144), `pci_bus_insert_busn_res`
  (BUS|PCI_FIXED, unlinked in this era), host-bridge kobject
  `pci%04x:%02x` + bus device `%04x:%02x` through the F.8 driver
  model, #8 `PCI host bridge to bus %04x:%02x`;
* `pci_scan_child_bus_extend` → `pci_scan_slot` →
  `pci_scan_single_device` → `pci_setup_device` (#11 announce +
  type strings) + `pci_read_bases`/`pci_size` (#12/#13 resource
  lines) + header fixups (`pci_fixup_device(HEADER)`:
  pci_fixup_video fixup.c:354-401 (#14 + ROM_SHADOW slot +
  pci_disable_rom) and quirk_ich7_lpc quirks.c:994-1017 +
  ich6_lpc_acpi_gpio :910 + quirk_io_region :659-688 (#16
  claim+print));
* `pci_configure_extended_tags` (probe.c:2284-2325, #15) — LIVE
  fact: QEMU's e1000 MASKS the DEVCTL EXT_TAG write (read-back
  0x0000; FLAGS/DEVCAP 0x0091/0x00008020). Upstream never reads
  the bit back, so the payload pins the ACCESS on the right
  register and the `ext_tag_set` object bit is the kernel belief;
  the crate emulator models the masking (wmask 0) — notes §8;
* the silent claim stages: `pcibios_resource_survey`
  (arch/x86/pci/i386.c:358-370 + setup-res.c
  `pci_claim_resource`/`__pci_bus_claim_resource` parent select)
  + the fs-pass `pcibios_allocate_rom_resources` (:391-408, the
  e1000 ROM claim nests under w4 exactly as the golden tree).

## Payload wiring (part 2/2)

* mb36f now feeds the REAL `pci_create_root_bus` from the LIVE
  `_CRS` walk (`resources::walk_resources` over the namespace
  `_CRS` buffer) — the local announce model retired; the #8/#9
  lines render byte-exactly from the crate print ring.
* mb37f now runs the REAL `pci_scan_child_bus_extend` + survey
  (415 lines of ad-hoc scan deleted); the 20 scan lines render
  byte-exactly from the ring (DevAnnounce/DevResource/ExtTags/
  VideoRomShadow/QuirkClaimed/IchGenericDecode).
* INITCALL SPLIT (notes §8): two genuine `.initcall2.init` cells
  (pcibus_class_init before pci_driver_init per System.map
  …334c<…3350); `f5_run_postcore_initcalls` walks levels 0..=3
  before the PCI windows, `f5_run_initcalls` walks 4..=7; gates
  pin the level-2 span, the whole-table cell count, per-walk
  calls, and `bus_is_registered(&PCI_BUS_TYPE)` +
  `class_to_subsys(&PCIBUS_CLASS)` LIVE state.
* `f8a_ksysfs_init` + `f8b_driver_init` moved to the
  do_basic_setup position (init/main.c:1466-1475) between mb34
  and the postcore walk — silent at both positions; the mb36f
  device_register legs need the F.8b ksets first.

## THE PER-SIZE _CRS CONTRACT (found BY this unit's matrix, notes §10)

The first f9b2 matrix ran 17/20: the live `_CRS` is NOT
memory-size invariant (32-bit hole start = VM RAM top; 64-bit hole
= fixed 32GiB sliding above RAM) while the announcement model had
printed the 2048 geometry at EVERY size — a deviation no era
checker ever compared. The endstate gate now pins the four
firmware-constant windows and drives the two RAM-top windows from
invariants (END / alignment / envelope / live kernel-e820 RAM
non-overlap); a bogus "validate against iomem_resource.end" panic
was REMOVED (no such upstream leg — pci_acpi_root_prepare_
resources, arch/x86/pci/acpi.c:500-522, filters only BUS + the
pcicfg ioport). Result: ALL FOUR sizes now render their OWN
golden's window + scan lines byte-exactly from live `_CRS` —
strictly stronger than the announcement model ever was:
persize-window-scan-comparison.txt (31 lines IDENTICAL per size
against reference-m256/-m512/-defconfig/-m4096).

## Verification

* build-record.json — image sha256
  38569bae20d46602440ea24c6583e377ff52286f755f913ec12127b6df1895e1
  (xtask record f9b2-pci-scan);
* matrix.out + attempts.txt — MATRIX f9b2b pass=20 fail=0 (of 20),
  16 boots, one pit-flake retry at flag-256 (attempts ledger);
* logs/ — the 8 matrix boot logs + the 4 per-size
  persize-{256,512,2048,4096}.log verification boots;
* cmp-*.txt — the 20 checker outputs (4 reg DIFF-PASS, 16 flag
  checkers pass);
* persize-window-scan-comparison.txt — the byte-exact per-size
  proof above;
* host cells: rust/drivers/pci/tests/probe_tests.rs — 9 cells
  (bus/class registration; create_root_bus prints+tree;
  per-size geometry contract (m256/m512/m4096 lists); coalesce;
  setup_device+read_bases; header fixups; full-boot golden stream
  (8-device interleave); survey tree state; scan/claim
  idempotence) over a BAR-semantics port emulator;
* payload endstate gates (live VM): 6 unlinked window slots +
  live-geometry invariants + e820 non-overlap, busn BUS|PCI_FIXED
  parentless, bridge/bus kobjects named+linked, 6 scan objects +
  driver-model twins on PCI_BUS_TYPE, LIVE config readbacks
  (video ROM enable CLEARED, ext-tag access pin), per-window
  claim trees address-sorted, global roots + event bits frozen,
  re-survey idempotence;
* gates: payload clippy == the 8 baseline sites exactly; pci
  crate clippy 0 both targets; workspace 864/0; fmt clean.

## Honest status of NOT-yet-functional legs in this era

* golden #4/#5/#6/#7/#10/#17/#18 (ACPI root-bridge leg, _OSC,
  interrupt links, vgaarb) remain the pre-F.9c announcement
  models (mb34/36f literals, mb38f IRQ table, mb40f vgaarb
  window) — F.9c-1/2/3 obligations (notes §9);
* the `ext_tag_set` bit is a belief state (see live fact above);
* bus-0 only (multi-bus/bridge scan out of the era),
  resource ASSIGNMENT (rebalance/alignment beyond the golden
  geometry), SR-IOV, IOV, AER, DPC, hotplug legs: out of model
  by era, panic-gated where a live input could reach them;
* `pci_mmcfg_late_insert_resources` still out of the era
  (late_initcall), unchanged from F.9b-1's recorded list.
