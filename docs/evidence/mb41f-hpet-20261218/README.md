# M-B.41-F — the HPET cluster + the boot clocksource switch (golden L255-L258 + L66)

Date: 2026-12-18. Unit: `mb41f_hpet_cluster_window`
(rust/kernel-x86-64/src/main.rs). Design:
docs/design/boot-mid-window-slice.md §22. Classification: **PARTIAL
MODEL** (window content fully derived from LIVE ACPI-table, MMIO and
CPUID reads; the IRQ-domain/clockevent machinery remains shadow
obligations in docs/inventory/07-implementation-classification.md).

## What the window is

The 4-line cluster after the vgaarb run, byte-identical across all
four goldens, plus one pre-existing coverage gap closed here:

```
hpet: 3 channels of 0 reserved for per-cpu timers
hpet0: at MMIO 0xfed00000, IRQs 2, 8, 0
hpet0: 3 comparators, 64-bit 100.000000 MHz counter
clocksource: Switched to clocksource tsc-early
(ACPI: HPET id: 0x8086a201 base: 0xfed00000    [golden L66, gap])
```

## Baseline chain (reference initcall table + frozen tree)

`hpet_late_init5` (fs_initcall → the LEVEL-5 BASE section, entry #2,
System.map decode) → `hpet_select_device_channel` (ch0→DEVICE) →
`hpet_select_clockevents` (ARAT/MSI gate, FSB_CAP candidate count →
"3 channels of 0") → `hpet_reserve_platform_timers` →
`hpet_alloc` (drivers/char/hpet.c:806 — reached ONLY via this path):
MMIO/IRQ line (hd_irq = 2, 8, live Tn_INT_ROUTE_CNF) + comparators/
MHz line (live 64-bit cap register) + the conditional global-enable
write leg. Then `clocksource_done_booting5` → first real
clocksource_select() → best rating (tsc-early 299 vs hpet 250,
refined-jiffies 2, jiffies 1) → the single switch line.

## LIVE facts

acpi_find_table("HPET") via the established RSDP/RSDT/XSDT walk; GAS
space_id + base (rd64 table+44, +36 for the id); rd64 HPET general
capabilities at base+0 (comparators, period→MHz rounding, 64-bit
bit); rd32 HPET_Tn_CFG(i) for the route bits and the FSB_CAP
candidate test; rd64 HPET_CFG + conditional wr64 enable leg (new
wr64 helper); CPUID 0x80000007.EDX[9] ARAT check; cmdline sentinel.

## Boot-infrastructure bug found and fixed

First smoke = silent stall at the HPET MMIO read; `-d int` → #PF at
CR2 0xfed00000. The live CR3 belongs to the **decompress-boot stub**
(0x118000); a full PD-page dump proved entries 0-334 intact, ~335-511
overwritten with stack frames: the stub's 4 KiB `stub_boot_stack`
(above the 6 .pgtable pages) overflowed into the last PD page,
destroying the identity map of [3.65, 4) GiB — latent since the
first compressed build because no earlier unit touched that range.
Fix (rust/decompress-boot/src/main.rs): stub_boot_stack 4 KiB →
16 KiB = baseline BOOT_STACK_SIZE (asm/boot.h:36). This also
corrects §21's initcall-section wording (vga_arb_device_init is in
the **4s** SYNC run, not level-5 SYNC; emitted order unaffected —
code comment fixed).

Sentinel B-41-1 pins out: clocksource= / tsc= / hpet= cmdline tokens,
ARAT set, non-MEM GAS, absent HPET table, out-of-range counter
period, <2 or >8 comparators, FSB-capable candidates ("of N≠0").
hpet=disable/nohpet stay behind the M-B.29-F GATE_TOKENS.

## Verification

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`80ef80e0ac37d74901ca60eea3aeba6870e77e37e68fd89275437329ab7ff4f0`,
record `build-record-mb41f.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb41f-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb41f-flag-{...} | check_meminfo.py | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py [1]-[11] (NEW [10] 4-line HPET cluster + [11] L66 HPET-id line; [9] tail re-cut)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py | DIFF-PASS ×4 |

Gates: kernel clippy 8-warning baseline, workspace green (75 suites,
0 FAILED). `logs/` holds the eight boot logs; `cmp-*.txt` the 20
checker reports.
