# M-B.42-F — the pnp resource window (golden L259-L264)

Date: 2026-12-18. Unit: `mb42f_pnp_resource_window`
(rust/arch/x86/kernel/kernel-x86-64/src/main.rs). Design:
docs/design/boot-mid-window-slice.md §23. Classification: **PARTIAL
MODEL** (claim/pnp/override/clocksource legs fully derived from LIVE
namespace, MADT, IOAPIC-MMIO and FADT-port reads; the NET PF_INET
line is an ANNOUNCEMENT MODEL; the socket layer remains a binding
obligation in docs/inventory/07-implementation-classification.md).

## What the window is

The 6-line cluster after the HPET cluster, byte-identical across all
four goldens — four back-to-back fs_initcall legs (level-5 BASE,
mb39f frozen initcall table):

```
acpi PNP0C01:00: Reserved [mem 0xb0000000-0xbfffffff]   acpi_reserve_motherboard_resources (scan.c:2782)
pnp: PnP ACPI init                                      pnpacpi_init
ACPI: IRQ 4 override to edge(!), high(!)                acpi_dev_get_irqresource (resource.c:763-798)
pnp: PnP ACPI: found 4 devices                          pnpacpi_init (251-id acpi_pnp table)
clocksource: acpi_pm: mask: 0xffffff ... 2085701024 ns  init_acpi_pm_clocksource + clocksource crate
NET: Registered PF_INET protocol family                 inet_init (announcement ONLY)
```

## Baseline chain

Claim: acpi_default_enumeration parks PNP0C01/PNP0C02 devices
(scan.c:2310); acpi_scan_claim_resources (scan.c:2703-2776) walks
the _CRS and prints "Reserved %pR" per successful request_mem_region
(after clearing IORESOURCE_BUSY). iomem-busy model derived LIVE:
PCI0._CRS MEM windows ∪ IOAPIC [0xfec00000,+0x3ff] ∪ HPET
[0xfed00000,+0x3ff]; e820 regions are non-BUSY (e820.c:1137-1146);
MMCONFIG is late_initcall. DRAC [0xb0000000-0xbfffffff] falls in
the 0xafffffff/0xc0000000 window gap → one Reserved line, no
"Could not reserve".

pnp: the pinned 251-entry drivers/acpi/acpi_pnp.c table
(MB42F_PNP_ACPI_IDS) matched against live _HID/_CID with
acpi_ex_eisa_id_to_string decode + matching_id 'X'-wildcard
semantics → KBD/MOU/LPT1/COM1 → found 4. The override line: mp
table SYNTHESIZED from the live MADT (OVRs in file order, SCI=9 via
FADT+0x2E acpi_sci_ioapic_setup, mp_config_acpi_legacy_irqs
identity fill) + live IOAPIC pin count (select-reg read); COM1
_CRS IRQ flags 0x18 (level/low) vs table edge/high → the single
pr_warn; Zen escape false on qemu64.

acpi_pm: three live inl(0x608)&0xffffff monotonicity reads; both
abort prints sentinel-routed; registration via the clocksource crate
`register_acpi_pm_clocksource(3579545)` → mult 2343484437 shift 23,
max_idle_ns 2085701024 (crate golden-pin test in
rust/kernel/time/clocksource/tests/clocksource_tests.rs).

## Artifacts in this directory

- `build-record-mb42f.json` — image `2faa6e8cf7bbae8087ebc247290e83cd18762302c15fa184fcde3f06c04acb0a` (+ setup/stub/gz shas, sizes, toolchain).
- `logs/` — the eight boot logs (reg-{256,512,2048,4096}, flag-{...}).
- `cmp-reg-*.txt` (4) + `cmp-flag-*-check_*.txt` (16) — the 20-check matrix reports (matrix `mb42f-b`, **20/20**).
- `window-diff.txt` — golden L259-L264 vs all four flag boots (timestamps stripped): **BYTE-EXACT ×4**.
- `recheck-flag-*-check_rcu_window-with12.txt` (4) — check_rcu_window.py re-run on the matrix flag logs after NEW section [12]: rc=0 ×4, "[12] all 6 pnp-window messages byte-identical" ×4, [1]-[11] unaffected.

## Verification summary

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | flag-{...} | check_meminfo.py | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | check_rcu_window.py [1]-[11] | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py | DIFF-PASS ×4 |
| + | same (re-run) | **check_rcu_window.py [12] (NEW, 6-line pnp window)** | byte-identical ×4 |
| + | flag-2048 | window byte-diff vs golden L259-L264 | BYTE-EXACT (first boot) |

Gates: kernel workspace `cargo test` green (74 suites, 544 pass,
0 FAILED — +1 new clocksource acpi_pm golden-pin test); kernel
clippy 8-warning baseline unchanged.

## Sentinels

B-42-1 (see §23): 9 cmdline tokens (clocksource=, pnpacpi=, pmtmr=,
acpi_pm_good, acpi_sci=, noapic, acpi_noirq,
acpi_use_timer_override, acpi=), OVR src≥16 / reserved flag code 2,
gsi outside IOAPIC coverage / gsi_base≠0 / >4 IOAPICs, sci≥16,
Method or undecodable _HID/_CID/_STA/_CRS on touched devices, Pkg
_CID, ExtSysSpace(0x89)/unknown descriptors in touched _CRS, IO
≥0x100 or IRQ legs on claim devices, reduced-hardware FADT, pmtmr
0/>0xffff, PM-timer inconsistency — every out-of-model input
panics (FERRINUX-PANIC-MODEL) instead of diverging silently.
