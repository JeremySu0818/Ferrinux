# M-B.9c zone/memmap C-oracle differential

Differential experiment (AGENTS.md: the original implementation defines
the specification): the **frozen v7.3.9 C fragments** drive the zone/
memmap computation chain over a shared scenario corpus; the **Rust side**
(`rust/memblock/tests/zone_memmap_oracle_dump.rs`) mirrors the same flow
and must match byte-for-byte. Design: `docs/design/x86-memory-slice.md`
§3.8 (M-B.9a analysis); boot-level evidence: M-B.9b (zonemap byte-exact
×4 configs) in `docs/evidence/mb9-zone-memmap-20261217/`.

## Pipeline

```sh
tools/oracle/zone-memmap/run.sh [out-dir]
```

1. `generate_oracle.py` extracts **22 frozen fragments** from
   `/home/jeremy/ferrinux-ref/linux` (override: `FERRINUX_REF_LINUX`)
   with per-fragment sha256 provenance (`out/provenance.json`):
   - mmzone.h inlines: `populated_zone`, `valid_section`,
     `early_section`, `first_valid_pfn`, `next_valid_pfn`, `zone_to_nid`
     (NUMA occurrence 0);
   - memblock: `memblock_get_region_node` (NUMA occurrence 0),
     `__next_mem_pfn_range`, `memblock_start_of_DRAM`;
   - init.c: `arch_zone_limits_init`;
   - e820.c: `e820__end_ram_pfn` + the two wrappers;
   - mm_init.c: `__absent_pages_in_range`, `zone_absent_pages_in_node`,
     `adjust_zone_range_for_zone_movable`, `zone_spanned_pages_in_node`,
     `calculate_node_totalpages`, `get_pfn_range_for_nid`,
     `init_unavailable_range`, `memmap_init_zone_range`, `memmap_init`.
   The generator asserts every fragment `IS_ENABLED(...)` use is
   `CONFIG_SPARSEMEM_VMEMMAP` (the harness `IS_ENABLED=1` simplification
   validity).
2. gcc compiles `oracle_main.c` (environment stubs + loud-abort stubs;
   struct/enum/macro environment = harness copies with citations — the
   design boundary) + the generated fragments. The `free_area_init`
   span loop + prints (mm_init.c:1768-1822) and the Initmem block
   (:1665-1677) are harness copies of frozen TEXT (the full functions
   drag in the node machinery).
3. The oracle runs `scenarios.txt` -> `out/oracle-dump.txt`.
4. `cargo test -p memblock --test zone_memmap_oracle_dump` runs the Rust
   side over the SAME corpus (`FERRINUX_ZONEMEMMAP_DUMP`, absolute path;
   `--test` target filter — the dump tests share the test NAME, the
   reservation-flows hardening precedent).
5. Byte-diff. Any mismatch = FAIL (exit 1).

## Corpus (10 scenarios — every one hand-derived FIRST)

Grammar + derivations pinned in `scenarios.txt`:

| # | scenario | covers |
|---|----------|--------|
| S1-S4 | qemu-m2048 / m256 / m512 / m4096 | the four boot-evidence configs (the M-B.9b zonemap cross-validation at oracle level; m4096 = the attribution trap: Normal:33, two P records, DMA32 absent 0x80021) |
| S5 | edge-mid-holes | mid-zone holes at two scales (512/256/16384-page counts) |
| S6 | edge-section-aligned | whole-section hole + section-aligned memory end (no trailing print) |
| S7 | edge-above-4g-only | the P2 ZERO edge ("0x0" — the kernel's unconditional prefix), empty DMA/DMA32 (DRAM start above the zone max), the count-0 hole (no print) |
| S8 | edge-acpi-entry | the ACPI entry joins the walk (P1 = 0x21000); node start pfn 0x100 -> "DMA: 256" |
| S9 | edge-limit-clamp | the e820.c:880-883 limit-clamp + break branch (P2 = 0x100000); the non-page-1 DRAM start |
| S10 | edge-zone-boundary-hole | the hole crossing the DMA/DMA32 boundary attributes to DMA32 with the below-boundary part counted via section-0 presence |

Dump record semantics: `S` name; `P <call> <last_pfn> <max_arch_pfn>`
per e820 walk (numeric); `L <line>` captured printk records (the L
fires INSIDE the walk — dump order L-then-P); `N <start> <end>`
get_pfn_range_for_nid; `Z <i> <zone_start> <spanned> <absent> <present>
<populated>` per zone (absent DERIVED spanned-present). A count-0
init_unavailable_range call emits NO L line (the :833 gate) — the
absence is the differentiable observation.

## Result (2026-12-17)

**DIFF-PASS: 198 dump lines identical, 10/10 scenarios** — first full
pipeline run (the two Rust-side format bugs — the missing "L "-prefix
separator spaces — were caught during bring-up, before the first
diff). The first-pass arithmetic slips in the S1/S2/S3/S4/S8 hand pins
(DMA-zone region-2 overlap; the S8 node-start-0x100) were caught by the
oracle cross-check — the frozen fragments are the authority; the
reservation-flows precedent applies (derivations corrected in
scenarios.txt with the slip record).

## Not claimed

- The zonelists cluster (D8 deferred — Phase 3.2).
- The struct-page writes behind init_unavailable_range (D9 — memmap
  unit; no print, no control-flow effect).
- Synthetic topologies beyond the corpus (multi-node SRAT layouts,
  memoryless nodes — recorded out-of-corpus; kernelcore/movablecore
  boot params — D9).
- Universal behavioral equivalence — finite differential evidence only
  (AGENTS.md).