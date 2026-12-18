# M-B.35 evidence — the device-probe window (2026-12-18)

Golden lines **L162-L164, L170-L175** (byte-identical across all
four goldens):

```
PCI: ECAM [mem 0xb0000000-0xbfffffff] (base 0xb0000000) for domain 0000 [bus 00-ff]
PCI: ECAM [mem 0xb0000000-0xbfffffff] reserved as E820 entry
PCI: Using configuration type 1 for base access
kprobes: kprobe jump-optimization is enabled. All kprobes are optimized if possible.
HugeTLB: registered 2.00 MiB page size, pre-allocated 0 pages
HugeTLB: 28 KiB vmemmap can be freed for a 2.00 MiB page
ACPI: Added _OSI(Module Device)
ACPI: Added _OSI(Processor Device)
ACPI: Added _OSI(Processor Aggregator Device)
```

The payload (`mb35_device_probe_window(zp)`) emits after the M-B.34
post-Memory window (golden order: before "ACPI: 1 ACPI AML tables")
and is driven by **runtime firmware state** — the shared ACPI root
walk (refactored this unit into `acpi_rsdp` / `acpi_root` /
`acpi_find_table`), the boot e820 table from the zeropage, a REAL
DMI SMBIOS scan and a REAL PCI conf1 port probe:

* **ECAM pair L162/L163** (arch/x86/pci/mmconfig-shared.c):
  `acpi_parse_mcfg` reads the MCFG table (entries at +44: address
  u64, segment u16, bus u8 pair at +10/+11, 16 B each; ≠ 1 entry =
  drift); `pci_mmconfig_alloc` :89-91 computes
  res = [addr + PCI_MMCFG_BUS_OFFSET(start), addr +
  PCI_MMCFG_BUS_OFFSET(end+1) - 1], PCI_MMCFG_BUS_OFFSET(bus) =
  bus << 20 (pci_x86.h:193 — 1 MiB/bus = 256 devfn × 4 KiB). The
  prints mirror `pci_mmconfig_add` :113 and
  `is_mmconf_reserved` :348 with `%pR` = the mem_spec width-10
  (`hash010llx`) form. The E820-check leg is taken iff
  `dmi_get_bios_year() < 2016 && raw_pci_ops` (:540-541) —
  `dmi_bios_year()` scans the SMBIOS "_SM_" anchor over
  [0xF0000,0x100000) step 16 + header checksum + the type-0 string
  #3 "MM/DD/YYYY" year (absent → -1, the kernel's own leg); QEMU's
  BIOS date takes the <2016 leg exactly as the reference boot did.
  Coverage = an e820 RESERVED(2) entry containing
  [res_start, res_end] (`e820__mapped_all`) — checked over the
  zeropage boot table.
* **L164** — the REAL `pci_check_type1` probe (arch/x86/pci/
  direct.c:223-241): outb(0x01,0xCFB), save/restore 0xCF8,
  outl/inl(0x80000000) readback + `pci_sanity_check` (dev0 reg0
  dword ∉ {0xffffffff, 0, 0x0000ffff, 0xffff0000}), then
  pci_direct_init's print (:267). dword port access (new `inl`) is
  proven by the reference boot itself; the type-2 leg and the
  PCI_HAS_IO_ECS extended-access line are pinned away.
* **L170** — `init_optprobes` (kernel/kprobes.c:2853,
  subsys_initcall, CONFIG_OPTPROBES=y) → `optimize_all_kprobes`
  once-print (kprobes_allow_optimization starts false).
* **L171/L172** — `report_hugepages` (mm/hugetlb.c:3727) over the
  single default 2 MiB hstate (x86 HUGETLB_PAGE_ORDER=9; no
  `hugepages=`/`default_hugepagesz=` tokens):
  `string_get_size(2MiB, 1, STRING_UNITS_2)` mirrored
  (`string_get_size_2`, lib/string_helpers.c:40-141 incl.
  rounding[500,50,5] and the " "+unit+"B" tail) → "2.00 MiB";
  `hugetlb_vmemmap_optimizable_size` = 512·sizeof(struct page)(64)
  − HUGETLB_VMEMMAP_RESERVE_SIZE(4096) = 28672 → 28 KiB
  (CONFIG_HUGETLB_PAGE_OPTIMIZE_VMEMMAP=y).
* **L173-L175** — the `osi_setup_entries` static triple
  (drivers/acpi/osi.c:41-46, all enable=true) printed by the
  install loop (:195-216) in table order.

Boundary B-35-1 (fail loud): no/short/bad-checksum/multi-entry
MCFG, DMI year ≥ 2016 (the kernel skips the E820 print → drift),
no RESERVED e820 coverage (the kernel disables mmconfig), conf1
probe failure (type-2 leg prints differently), the `pci=` /
`hugepages` / `osi=` / `memmap=` boot tokens, and the composed-
firmware verification pass (ECAM base/segment/buses vs the pinned
VM). Boundary B-35-2 (documented deferral, cross-CPU-MSR domain):
golden **L165-L169** — the five `mtrr:` lines driven by
`smp_changes_mask` accumulated in per-AP MSR state comparisons
(generic.c:727-745); the payload is single-context here, same
deferred family as the L122-123/L139-140 MSR-probe lines — not
emitted, not verified, no hardcoding.

Derivations: `docs/design/boot-mid-window-slice.md` §16. Checker:
`check_rcu_window.py` section **[4]** grows 7 → **16 modeled
lines** (+ the 9 above; the deferred mtrr quintet is NOT anchored).

## Result

**Boot matrix ×8 ALL DIFF-PASS — 20/20 checks** (image sha256
`e8f14f83c26ea5f138ad023cd51624de5dd250edd1300d3b32f35ab860c6854a`,
record `build-record-mb35.json`):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb35-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb35-flag-{...} | check_meminfo.py [1]-[4] | DIFF-PASS ×4 |
| 9-12 | same | check_zonemap.py | DIFF-PASS ×4 |
| 13-16 | same | **check_rcu_window.py (40-line window + [4] 16-line post-Memory window)** | DIFF-PASS ×4 |
| 17-20 | same | check_cmdline_logbuf.py [1][2][3] | DIFF-PASS ×4 |

Gates: workspace green (73 suites, 0 FAILED), kernel clippy at the
8-warning baseline, x86_64-unknown-none check clean. Debug trace:
the first ECAM draft used 256 MiB per bus (0x1000_0000) instead of
the baseline's `bus << 20` = 1 MiB (pci_x86.h:193) — the wrong
res_end (0x10afffffff) fell outside the VM's RESERVED entry and the
fail-loud e820 coverage gate panicked (`FERRINUX-PANIC-MODEL` in
the smoke log, caught by our own sentinel + checker before any
golden comparison was certified); fixed to the
`PCI_MMCFG_BUS_OFFSET` form and re-verified. `logs/` holds the
eight boot logs used.
