# M-B.36-F evidence — the ACPI-load / namespace / PCI-root window (2026-12-18)

Golden lines **L176, L178-L184, L188-L195** — the 16 modeled lines
between "ACPI: 1 ACPI AML tables" and the last "root bus resource"
line (the 2048 golden rendering; the four `_OSC`-family lines inside
the span are B-36-2 deferrals and are NOT emitted nor anchored):

```
ACPI: 1 ACPI AML tables successfully acquired and loaded
ACPI: Interpreter enabled
ACPI: PM: (supports S0 S3 S4 S5)
ACPI: Using IOAPIC for interrupt routing
PCI: Using host bridge windows from ACPI; if necessary, use "pci=nocrs" and report a bug
PCI: Using E820 reservations for host bridge windows
ACPI: Enabled 2 GPEs in block 00 to 3F
ACPI: PCI Root Bridge [PCI0] (domain 0000 [bus 00-ff])
PCI host bridge to bus 0000:00
pci_bus 0000:00: root bus resource [io  0x0000-0x0cf7 window]
pci_bus 0000:00: root bus resource [io  0x0d00-0xffff window]
pci_bus 0000:00: root bus resource [mem 0x000a0000-0x000bffff window]
pci_bus 0000:00: root bus resource [mem 0x80000000-0xafffffff window]
pci_bus 0000:00: root bus resource [mem 0xc0000000-0xfebfffff window]
pci_bus 0000:00: root bus resource [mem 0x100000000-0x8ffffffff window]
pci_bus 0000:00: root bus resource [bus 00-ff]
```

**Nothing above is constant.** The resource-window set is
VM-memory-dependent: the 256/512/4096 goldens carry
`0x10000000`/`0x20000000`/`0x80000000` 32-bit window starts and the
4096 VM a `0x180000000-0x97fffffff` qword window. Every value the
payload prints is parsed at runtime from THAT boot's firmware —
this unit is the first mid-window unit classified **PARTIAL MODEL**
rather than announce: the derivation path itself is functional
(`rust/acpi-parse`), the shadowed part is the AML interpreter /
`pci_host_bridge` lifecycle behind it.

## Producers (payload `mb36f_acpi_window(zp)`, flag-gated, after mb35)

Full derivations in `docs/design/boot-mid-window-slice.md` §17; the
crate mirror sites are ACPICA `tbxfroot/tbutils/tbfadt/psargs/psloop/
rsaddr/rsmisc/hwxface/evgpeblk/tbxfload` + `arch/x86/pci/acpi.c`,
`drivers/acpi/pci_root.c`, `drivers/pci/probe.c`,
`lib/vsprintf.c::resource_string`.

* **L176** — `acpi_load_tables` count: the DSDT (FADT
  `Xdsdt`/supersession) + every checksum-valid root SSDT/PSDT/OSDT,
  each ACTUALLY namespace-parsed into the live flat namespace
  (`acpi_ns_load_table` mirror); any parse failure is the
  `tables_failed` sentinel leg, never a silently different count.
* **L178** — `acpi_bus_init` after the load chain.
* **L179** — `acpi_sleep_init` mask: S0 fixed; S1-S3 via the
  `acpi_sleep_suspend_setup` loop, S4/S5 the hibernate/power-off
  legs — each gated on `acpi_get_sleep_type_data` (`hwxface.c:335`:
  root `_Sx_` Package with count ≥ 1 and Integer first-two
  elements), printed ascending.
* **L180** — `acpi_bus_init_irq` over the x86 `acpi_irq_model`:
  IOAPIC iff the MADT entry walk yields ≥ 1 IOAPIC entry.
* **L181/L182** — `pci_acpi_crs_quirks` (arch/x86/pci/acpi.c:198):
  `use_crs = !((0..2008).contains(&dmi_get_bios_year()) &&
  iomem_resource.end <= 0xffffffff)` with `end = (1<<phys_bits)-1`
  from CPUID 0x80000008 EAX[7:0]; `use_e820 = year < 2023`. The
  DMI year comes from the mb35 SMBIOS `_SM_` scan. Golden is
  Using/Using; any other combination is the "Ignoring" sentinel.
* **L183** — `acpi_ev_initialize_gpe_block`: count of GPE0-block
  indices (FADT-derived `gpe0_count`, X-GAS supersession) having a
  namespace `\_GPE._Exx`/`_Lxx` method — registers never read on
  this path; `%02X` uppercase end = `gpe0_count-1` (evgpeblk.c:490).
* **L184** — root bridge = the namespace node whose `_HID` Int ==
  `EisaId("PNP0A08")` = `0x080ad041` (fixture bytes `0c 41 d0 0a
  08`; the golden's own `acpi PNP0A08:00` line witnesses the
  decode), name = its NameSeg, domain = `_SEG` (absent → 0), bus
  range = the `_CRS` bus descriptor min..min+len-1.
* **L188** — `pci_register_host_bridge` pr_info with
  `bus->number = bridge->busnr = secondary.start`.
* **L189-L195** — `acpi_pci_probe_root_resources` (`_CRS`
  ResourceTemplate decode + 0x310 type mask dropping the bus
  descriptor) → `pci_acpi_root_prepare_resources` use_crs leg
  dropping `resource_is_pcicfg_ioport` (the `[io 0xCF8-0xCFF]`
  entry) → `acpi_pci_root_validate_resources` (clip/not-CPU-
  addressable/union legs = sentinels) → `pci_create_root_bus`
  coalesce (same-flags `end+1 == start` merge) → per-entry
  `dev_info "root bus resource %pR%s"`, bus range appended LAST by
  `pci_add_resource` (its print carries no " window" suffix —
  `secondary.flags` is IORESOURCE_BUS only). `%pR` widths: io ≥4,
  mem ≥8 digits, numbers expanding past the widths (the qword
  windows print 9 digits); " window" iff info bit0 == 0 ==
  `ACPI_PRODUCER` (acrestyp.h:114 + the rsaddr.c:185 1BITFLAG raw
  copy — the polarity resolution recorded in §17).

Boundary **B-36-1** (fail loud, never taken on the golden path):
`acpi=`/`pci=`/`noapic`/`noacpi` tokens; bad FADT/DSDT/SSDT/root
checksums; reduced-hardware FADT; missing DSDT; SSDT parse failure;
missing/bad MADT or zero IOAPIC entries; populated GPE1 block;
`_E`+`_L` on one GPE; "Ignoring" year/phys_bits combos; `_CRS`
parse failure or METHOD `_CRS`; root bridges ≠ 1; clipped /
non-addressable / overlapping windows; domain or bus overflow past
the `%04x`/`%02x` widths.

Boundary **B-36-2** (documented deferral, AML-interpreter domain —
NOT emitted): **L177** `ACPI: \_SB_: platform _OSC: OS support mask
[002a7eee]`, **L185-L187** the `acpi PNP0A08:00: _OSC:` trio,
**L196** `OS native features:` — all require executing `_OSC`
(interpreter + operation regions). Checker [5] assembles around
them; the per-line integration obligations live in
`docs/inventory/07-implementation-classification.md`.

## Verification

**Crate tests** (`cargo test -p acpi-parse`, 12): differential
parse of the FOUR live-VM fixtures in `tests/fixtures/acpi/`
(DSDT per memory size + FADT, capture provenance in
`tests/fixtures/acpi/PROVENANCE.md`): RSDP/root-walk/FADT offset
pins, table checksums, PkgLength widths, the 279-entry namespace
with per-kind totals reconciled against an independent offline
walker (identical across all 4 sizes), per-size `_CRS` descriptor
tables.

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`c1fee6cd716dc77fabadda2eaa3abe3ed59120b9990688ba58d303c8b52b8c47`,
record `build-record-mb36f.json`; the 2048 golden is
`reference-defconfig-boot.log`, the others
`reference-m{256,512,4096}-boot.log`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb36f-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb36f-flag-{...} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py [1]-[5] (NEW [5]: 16-line ACPI window, resource lines anchored as a consecutive run of 7)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py [1][2][3] | DIFF-PASS ×4 |

The functional-derivation proof: the [5] window is byte-identical
to each size's golden while the payload's resource lines genuinely
DIFFER across the four VMs (256→`0x10000000-0xafffffff`,
512→`0x20000000-...`, 4096→qword `0x180000000-0x97fffffff`) — each
parsed from that VM's live q35 `_CRS`, no per-size constants exist
in the payload.

Gates: workspace green (73 suites + acpi-parse 12, 0 FAILED),
kernel clippy at the 8-warning baseline, acpi-parse `deny(warnings)`
+ clippy-clean, x86_64-unknown-none check clean. Checker
amendments: [4] replacement tail now CUT at the replacement's own
L176 anchor; new [5] as above. The TEMP `ferrinux.dump36` fixture
dumper (commit 100b186) was removed from the payload — superseded
by the runtime parser. `logs/` holds the eight boot logs used;
`cmp-*.txt` the 20 checker reports.
