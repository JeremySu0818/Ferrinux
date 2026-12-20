# F.16d-1 — PM hibernation nosave regions + the PCI gap

Unit of the F.16d split (see `f16-e820-to-ramdisk-cluster.md`): the two
setup_arch resource-era printers that consume the LIVE kernel e820
table, both of whose inputs landed with earlier units:

- `e820__register_nosave_regions(max_pfn)` — arch/x86/kernel/e820.c:
  784-801, called setup.c:1257; printer `register_nosave_region` —
  kernel/power/snapshot.c:996-1021 (pr_fmt `"PM: hibernation: "` at
  snapshot.c:11).
- `e820__setup_pci_gap()` — e820.c:680-714 (search helper
  `e820_search_gap` :629-678, `MAX_GAP_END = SZ_4G` :627), called
  setup.c:1261. `e820.c` has NO pr_fmt — the gap line prints bare.

Golden anchors (m4096, timestamp-stripped numbering): the nosave
lines L74-76 + `[gap …] available for PCI devices` L77, positioned
between the F.15b ACPI/MADT cluster (`ACPI: HPET id …`) and the mb9
zone cluster (`clocksource: refined-jiffies` — register_refined_
jiffies, setup.c:1283). The silent calls between the two C calls
(init_cpu_to_node/init_gi_nodes/io_apic_init_mappings/
x86_init.hyper.guest_late_init/bare e820__reserve_resources/
x86_init.resources.reserve_resources) are resource-tree-only on the
fixture; the two printers that WOULD land in this window —
paravirt (`Booting paravirtualized kernel on bare hardware`,
paravirt.c:44, = F.16d-2) and the CPU-topo block (= F.16d-3, smpboot
era) — are separate open units that will land between these same
anchors when their eras arrive.

## Pinned semantics (line-verified)

`e820__register_nosave_regions` (:784-801): walks `e820_table`
entries in order; for each RAM entry, if `last_addr < entry->addr`
calls `register_nosave_region(PFN_DOWN(last_addr),
PFN_UP(entry->addr))`; tracks `last_addr = addr + size`; finally
`register_nosave_region(PFN_DOWN(last_addr), limit_pfn)`. Gaps
between consecutive RAM ENTRIES — intervening RESERVED/ACPI entries
are skipped entirely (their addresses only re-enter via `last_addr`
of the RAM entry preceding them).

`register_nosave_region` (snapshot.c:996-1021): `start_pfn >=
end_pfn ⇒ return` (silent); extends the last list node when adjacent
(`prev->end_pfn == start_pfn`); `goto Report` shares the extension
and insertion paths and the PRINT always reports the ARGUMENT range
(`%#010llx-%#010llx` of `start_pfn<<PAGE_SHIFT`,
`(end_pfn<<PAGE_SHIFT)-1`) — verified against source: on the
fixture no merge ever occurs, but the code path is literal. The
`nosave_regions` list itself is hibernate-snapshot state — honest
ABSENT consumer this era (state retained, recorded debt in
inventory 08). C's allocation is `memblock_alloc_or_panic` ⇒ the
loud `nosave-cap` analogue at the 32-slot arena bound.

`e820_search_gap` (:629-678): walks ALL entry types (not just RAM)
for the largest gap in [0, MAX_GAP_END=SZ_4G); seeded minimum
`max_gap_size = SZ_4M`; comparisons are `>=` (ties take the LAST
equal gap — literal); each candidate `gap_end` is clamped
`min(range_end, MAX_GAP_END)` and gaps starting ≥ 4G are skipped;
beyond-last-entry leg (:665-675) uses the C post-loop `entry` (the
last table entry) — `entry->addr + entry->size < MAX_GAP_END ⇒
gap [that, 4G)`.

`e820__setup_pci_gap` (:680-714): not-found ⇒ x86_64 leg
`max_gap_start = (max_pfn << PAGE_SHIFT) + SZ_1M` + the two faithful
`pr_err` lines (KERN_ERR; never hit on the fixture), then the SAME
`pr_info("[gap %#010lx-%#010lx] available for PCI devices\n", start,
start + size - 1)` runs. `pci_mem_start := max_gap_start` — the PCI
resource era's state (retained; honest ABSENT consumer, recorded).

## Fixture derivations (verified against all four goldens BEFORE coding)

Inputs = the LIVE post-trim kernel table (the trim_bios_range era —
`e820__range_update(0, PAGE_SIZE, RAM→RESERVED)` from setup.c:765,
host-tested `trim_bios_range_golden_page0`) + the max_pfn at
setup.c:1257 (= `e820__end_of_ram_pfn`, the payload's existing
`max_pfn`).

| line | derivation |
|---|---|
| `[0x00000000-0x00000fff]` | split RAM entry starts at PAGE_SIZE: `register(0, PFN_UP(PAGE_SIZE→addr 0x1000))` = (0,1) |
| `[0x0009f000-0x000fffff]` | RAM1→RAM2 gap: PFN_DOWN(0x9fc00)=0x9f, PFN_UP(0x100000)=0x100 |
| `[0x7ffdf000-0xffffffff]` | m4096 ONLY: low→high RAM gap, PFN_DOWN(0x7ffdf000)=0x7ffdf, PFN_UP(0x100000000)=0x100000 |
| final `register(PFN_DOWN(last_addr), max_pfn)` | SILENT on every geometry (start == end == max_pfn: 0xffdf/0x1ffdf/0x7ffdf/0x180000) |
| `[gap …]` line | **PER-GEOMETRY**: m256 `[gap 0x10000000-0xafffffff]`, m512 `[gap 0x20000000-0xafffffff]`, m2048/m4096 `[gap 0xc0000000-0xfed1bfff]` — QEMU extends the device-reserved entry above RAM to the configured memory ceiling, so the largest [0,4G) gap starts at that ceiling until the c0000000-fed1bfff hole (ending at HPET 0xfed1c000) overtakes it; the beyond-last-entry leg is inert on every geometry (last entry ends above 4G) |

Counts: m256/m512/m2048 goldens = 2 nosave lines; m4096 = 3. An
INDEPENDENT host-side model of the whole chain (golden BIOS-e820 →
trim_bios_range → nosave loop → search_gap) reproduced all four
goldens' complete expected streams BYTE-EXACTLY before coding —
`docs/evidence/f16d1-nosave-pci-gap/derive-nosave-gap.py` (ALL
MATCH); it also caught the model author's first-pass errors (wrong
BIOS_BEGIN/BIOS_END constants; assuming a constant gap line).

## Sentinels & arms

- `f16d1-endstate`: fewer than 2 registered nosave regions or a
  zero `pci_mem_start` after the era = platform drift for this
  window (fail-loud, prints the count).
- `nosave-cap`: arena overflow (C memblock_alloc_or_panic analogue).
- The not-found pci-gap arm renders C's two pr_err lines FAITHFULLY
  before the (synthetic-start) print — never hit on the fixture.

## Implementation & ordering

`rust/arch/x86/kernel/kernel-x86-64/src/main.rs`, section after the
F.16c DMI era: `f16d1_register_nosave_region` /
`f16d1_register_nosave_regions` / `f16d1_search_gap` /
`f16d1_setup_pci_gap` / orchestrator `f16d1_nosave_and_pci_gap`;
statics `F16D1_NOSAVE[32]`/`F16D1_NOSAVE_NR` (merged-list state) +
`F16D1_PCI_MEM_START` (retained). Call site inside `mb5c` between
`f15b_acpi_boot_init(zp)` and `mb9_zone_model/mb9_zone_cluster` —
exactly the setup.c :1257/:1261 position between :1241 acpi_boot_init
and :1283 time_init. `record_err` helper (KERN_ERR) added next to
`record_warn`; `printk::KERN_ERR` const added.

## Verification plan

- fmt + payload clippy at exactly the 8-line baseline (new code adds
  zero); workspace host suite green.
- Spot boots 4096/2048 (`ferrinux.meminfo` regime): expect 3 vs 2
  nosave lines + the identical gap line, positioned after
  `ACPI: HPET id` and before `clocksource: refined-jiffies`; zero
  sentinels; byte-exact trio/gap lines once each at the same record
  positions on both geometries.
- Reg 4096 compare_boot DIFF-PASS + the four checker scripts (8 runs)
  rc=0.
- Matrix `f16d1a` (8 boots / 20 checks) over all four geometries —
  both universal nosave lines + the gap line asserted per-geometry.
