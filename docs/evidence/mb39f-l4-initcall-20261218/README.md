# M-B.39-F — the level-4 initcall window (golden L233-L250)

Date: 2026-12-18. Unit: `mb39f_l4_initcall_window`
(rust/kernel-x86-64/src/main.rs). Design:
docs/design/boot-mid-window-slice.md §20. Classification: **PARTIAL
MODEL** (functional e820 RAM-buffer derivation + config-derived iommu
legs; SCSI/USB/PPS/PTP/ALSA/NetLabel are announce legs with binding
subsystem obligations recorded in
docs/inventory/07-implementation-classification.md).

## What the window is

18 lines per config: the 16-line stable block
`iommu: Default domain type: Translated` … `PCI: Using ACPI for IRQ
routing` (byte-identical across all four goldens) plus the 2
per-VM `e820: register RAM buffer resource [mem …]` lines, ending
right before the vgaarb cluster (the next window).

## The load-bearing pin: the reference initcall table

The producer ORDER is not assumed — it is read from the reference
build itself: `System.map` `__initcall4_start..__initcall5_start`
(122 entries) extracted from `vmlinux.unstripped` `.init.data` (the
new relative-`initcall_entry_t` 4-byte encoding), decoded and resolved
against System.map. Level 4 contains the whole cluster in exactly the
golden order: iommu_subsys_init(59), init_scsi(64), usb_init(69),
pps_init(73), ptp_init(74), alsa_sound_init(84), netlbl_init(102),
pci_subsys_init(104) — and `pcibios_assign_resources` (65, level 5)
starts the NEXT window's territory. This v7.3.9 places the
source-level `subsys_initcall` functions at level 4.

## Functional legs

`e820__reserve_resources_late` (e820.c:1178) walks the LIVE kernel
e820 table (MB5A_KERNEL_TABLE, the `e820_table` mirror built by the
M-B.5a/5c/9 pipeline): per RAM entry `start = addr+size`, `end =
round_up(start, ram_alignment(start))-1` (64K/1M/64M by `pos>>20`),
skip `start>=end`, print `[mem %#010llx-%#010llx]`. Derived per-VM
values: 2048 → `0x0009fc00-0x0009ffff` + `0x7ffdf000-0x7fffffff`;
256 → second line `0x0ffdf000-0x0fffffff`; the 4096 VM's third RAM
entry `0x100000000-0x17fffffff` exercises the aligned-end skip leg). The gate facts (ACPI enabled = live
MB36F namespace; `raw_pci_ops` = M-B.37-F conf1) are live too.
`iommu: Default domain type: Translated` + `policy: lazy` follow from
the reference `.config` inputs (# PASSTHROUGH unset, # DMA_STRICT
unset → DMA_FQ, stringifies "Translated").

## Pinned-out legs (sentinel B-39-1)

`iommu=` / `iommu.passthrough` / `iommu.strict` command-line tokens
(baseline flips iommu_cmd_line + prints the " (set via kernel command
line)" suffix; the cc_platform_has(MEM_ENCRYPT) override is only
reachable via those tokens on this config) → sentinel
`FERRINUX-PANIC-MODEL: l4-initcall window out of model`.
Shadowed (unobservable on the golden VMs, recorded): the
pcibios_allocate_* claim-failure prints, `reserve_region_with_split`
's resource-tree insert, `ioapic_insert_resources`.

## Verification

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`8801c148f025400edc8ba0fabf5106691d4d22c91986bbd8167f33e0130e1458`,
record `build-record-mb39f.json`; 2048 golden =
`reference-defconfig-boot.log`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb39f-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb39f-flag-{...} | check_meminfo.py | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py [1]-[8] (NEW [8]: 18-line l4-initcall window incl. the per-VM e820 run; [7] replacement tail re-cut at the iommu anchor)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py | DIFF-PASS ×4 |

Gates: kernel clippy at the 8-warning baseline, x86_64-unknown-none
check clean, workspace green (75 suites, 0 FAILED). The first smoke
boot landed byte-exact on all window lines (no debug trail needed);
the ×8 matrix confirmed the per-config e820 derivations. `logs/`
holds the eight boot logs; `cmp-*.txt` the 20 checker reports.
