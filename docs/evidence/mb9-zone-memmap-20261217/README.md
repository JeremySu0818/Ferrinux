# M-B.9b evidence — zone/memmap emission unit (payload + boot verification)

Unit: **M-B.9b** (design §3.8/M-B.9a analysis → payload implementation +
boot verification). Commit: M-B.9b. Date: 2026-12-17.

Image: `rust/dist/ferrinux-mb1-x86_64.bin`, sha256
`031ca6a24108096a4530509ab10518b6848e452f9007316c093412a2737b1017`
(verification build; record not kept — same policy as M-B.7a/M-B.8).
All 8 boots RAN-TO-END (isa-debug-exit 99). Conditions per capture .meta
(q35/qemu64/mem=N/smp=4/initramfs/append; golden conditions +
`ferrinux.meminfo` for the flag runs).

## Evidence table

| # | file | comparison | verdict |
|---|------|-----------|---------|
| 1 | `boot-compare-reg-2048.txt` | `ferrinux-mb9-reg` (golden conditions, no flag) vs `tests/golden/reference-defconfig-boot.log` — `compare_boot.py` strict protocol | **DIFF-PASS** — conditions 7/7, e820 + gaps + protocol lines byte-exact; zero-emission gate |
| 2 | `boot-compare-reg-256.txt` / `-512.txt` / `-4096.txt` | same vs `reference-m256/m512/m4096-boot.log` | **DIFF-PASS** ×3 |
| 3 | `meminfo-compare-m2048.txt` | `ferrinux-mb9-flag-2048` vs the m2048 golden — `check_meminfo.py` | **DIFF-PASS** — RAMDISK identical, total 2096628K both sides, replacement invariant available+reserved==total holds |
| 4 | `meminfo-compare-m256.txt` / `-m512.txt` / `-m4096.txt` | same per config | **DIFF-PASS** ×3 (totals 261620K/523764K/4193780K) |
| 5 | `zonemap-compare-2048.txt` | flag run vs golden — `check_zonemap.py` (NEW tool: last_pfn + NUMA fallback + zone cluster block, byte-exact after timestamp stripping) | **DIFF-PASS** — last_pfn ×1, NUMA ×2, zone block ×12 lines |
| 6 | `zonemap-compare-256.txt` / `-512.txt` / `-4096.txt` | same per config | **DIFF-PASS** ×3 — m4096: last_pfn ×2, zone block ×13 lines (3 node ranges + Normal:33 attribution) |
| 7 | `tests/golden/ferrinux-mb9-*.log{,.meta}` | the 8 boot captures (copies of `/home/jeremy/ferrinux-ref/qemu-logs/ferrinux-mb9-*`) | RAN-TO-END |
| 8 | `oracle-run.log` + `oracle-dump.txt` + `rust-dump.txt` + `provenance.json` | M-B.9c C-oracle leg — `tools/oracle/zone-memmap/run.sh` (22 frozen fragments, 10-scenario corpus) | **DIFF-PASS 198 dump lines, 10/10 scenarios** |
| 9 | (in-conversation) | M-B.9c post-commit sanity: image c5a96425…01cbf (the citation-fix rebuild) — `ferrinux-mb9c-reg` strict DIFF-PASS + 0 emission lines; `ferrinux-mb9c-flag-2048` meminfo + zonemap DIFF-PASS | **DIFF-PASS** |

## Key observations

- **The m4096 section-validity trap reproduces exactly**: the golden's
  "On node 0, zone Normal: 33 pages in unavailable ranges" (NOT 524321 —
  the raw-range-length misreading falsified in M-B.9a) and the DMA32→Normal
  attribution flip vs m2048/m256/m512's trailing DMA32:33 — both byte-exact
  in `zonemap-compare-4096.txt`.
- **m4096 two-print sequence**: `last_pfn = 0x180000` (MAX_ARCH_PFN limit)
  then `last_pfn = 0x7ffdf` (1<<20 limit, setup.c:1070) — golden :33/:36
  byte-exact.
- **Emission order = golden timestamp order**: last_pfn prints → RAMDISK →
  NUMA fallback → zone cluster → Memory: (design §3.8 D6).
- **Memory: figures** moved vs M-B.8 (reserved 152K→164K, code 27K→39K)
  PURELY from image growth (+~12K zone-model payload code — §3.4
  image-specific class). Totals/RAMDISK/format/invariant unchanged.
- **Zero-emission gate**: the 4 reg boots contain NONE of the new lines
  (direct grep: 0 emission lines each) — the gate is `ferrinux.meminfo`
  only; the strict-protocol DIFF-PASS ×4 confirms the regression gate.
- **New tool** `tools/tests/check_zonemap.py`: pattern-group extractor
  (last_pfn / NUMA / contiguous zone-cluster block) + byte-exact sequence
  comparison. Two bugs caught during bring-up (text-mode read; the
  timestamp-strip regex eating the zone lines' leading indentation —
  fixed to strip exactly the one separator space).

## Reproduction

```sh
cd rust && cargo run -p xtask -- build   # compressed layout (default)
cd ..
tools/qemu/run_kernel.sh --kernel rust/dist/ferrinux-mb1-x86_64.bin \
  --tag ferrinux-mb9-reg --append "console=ttyS0 panic=-1" \
  --marker "FERRINUX-MB5A: done"
# per-config flag runs: --memory {256,512,4096} +
#   --append "console=ttyS0 panic=-1 ferrinux.meminfo"
python3 tools/tests/compare_boot.py --golden tests/golden/reference-defconfig-boot.log \
  --replacement tests/golden/ferrinux-mb9-reg.log \
  --golden-meta tests/golden/reference-defconfig-boot.meta \
  --replacement-meta tests/golden/ferrinux-mb9-reg.meta
python3 tools/tests/check_meminfo.py --golden tests/golden/reference-defconfig-boot.log \
  --replacement tests/golden/ferrinux-mb9-flag-2048.log
python3 tools/tests/check_zonemap.py --golden tests/golden/reference-defconfig-boot.log \
  --replacement tests/golden/ferrinux-mb9-flag-2048.log
```

## M-B.9c addendum — C-oracle leg (2026-12-17)

`tools/oracle/zone-memmap/`: generate_oracle.py extracts **22 frozen
fragments** (mmzone.h inlines populated_zone/valid_section/early_section/
first_valid_pfn/next_valid_pfn/zone_to_nid; memblock __next_mem_pfn_range/
memblock_start_of_DRAM/memblock_get_region_node; init.c
arch_zone_limits_init; e820.c e820__end_ram_pfn + wrappers; mm_init.c
__absent_pages_in_range/zone_absent+spanned_pages_in_node/
adjust_zone_range_for_zone_movable/calculate_node_totalpages/
get_pfn_range_for_nid/init_unavailable_range/memmap_init_zone_range/
memmap_init) with per-fragment sha256 provenance + an IS_ENABLED
simplification-validity assertion. The free_area_init span loop + prints
(:1768-1822) and the Initmem block (:1665-1677) are harness copies of
frozen TEXT (the full functions drag in the node machinery).

10-scenario shared corpus (every scenario hand-derived FIRST —
derivations pinned in scenarios.txt + the Rust test assertions): the
four boot-evidence configs (S1-S4 — the M-B.9b zonemap cross-validation
at oracle level; m4096 = the attribution trap) + six edges (mid-holes,
section-aligned end, above-4G-only with the P2 ZERO edge, ACPI walk
inclusion, the limit-clamp+break branch, the DMA/DMA32 boundary-crossing
hole). **DIFF-PASS 198 dump lines, 10/10 scenarios** — first full
pipeline run (the two Rust-side format bugs — missing "L "-prefix
separator spaces — caught during bring-up, before the first diff).

First-pass arithmetic slips in the S1/S2/S3/S4/S8 hand pins (the DMA-zone
region-2 overlap absent 0x61/present 0xf9e, not 0xf61/0x9e; the S8
node-start 0x100) were caught by the oracle cross-check — the frozen
fragments are the authority; derivations corrected in scenarios.txt with
the slip record (the reservation-flows precedent).

Post-commit sanity (the citation-fix rebuild, image c5a96425…01cbf):
ferrinux-mb9c-reg strict DIFF-PASS + 0 emission lines;
ferrinux-mb9c-flag-2048 meminfo + zonemap DIFF-PASS.

## Not claimed

- The zonelists cluster ("Fallback order"/"Built zonelists"/"Policy zone" —
  D8 deferred to Phase 3.2; m4096 "Policy zone: Normal" vs m2048
  "Policy zone: DMA32" recorded for that unit).
- "NODE_DATA(0) allocated" (mm/numa.c:25-26 — allocation-address-specific,
  §3.4 class, D7 recorded unmodeled).
- The struct-page writes behind init_unavailable_range (memmap unit, D9).
- Synthetic topologies (multi-node SRAT layouts, memoryless nodes,
  >4G-only layouts, kernelcore/movablecore) — boot-unreachable under the
  fixed QEMU harness; the M-B.9c C-oracle leg covers synthetic variations.
- Universal behavioral equivalence — finite differential evidence only
  (AGENTS.md).