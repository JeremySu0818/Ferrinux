# M-B.10b zonelist window — boot evidence (2026-12-17)

Design: `docs/design/x86-memory-slice.md` §3.9 (M-B.10a). The four
`mm_core_init`-window golden prints (Fallback order / Built zonelists +
Total pages / Policy zone / mem auto-init) implemented in the payload
(`mb10_zonelist_cluster`, gated `ferrinux.meminfo` per D12; positions
after the M-B.9 zone cluster, before Memory: per D13) + the M-B.9
computation-hoisting refactor (`Mb9ZoneModel` / `mb9_zone_model` — the
spanned/absent/present model is the SINGLE SOURCE for both units, design
§3.9).

Image: `ab409fed44992b907309ed0e7df6828bf138d955faaa06936ec2c05b5f3e141c`
(verification build, no record — `rust/dist/build-record.json` removed
after). Harness: q35/qemu64, `-m <config>`, append
`console=ttyS0 panic=-1` (+ `ferrinux.meminfo` for the flag legs),
marker `FERRINUX-MB5A: done`.

## Boot matrix — 8/8 RAN-TO-END

| leg | configs | checks | verdict |
|-----|---------|--------|---------|
| reg | 2048/256/512/4096 | `compare_boot.py` strict protocol subset vs the per-config golden | DIFF-PASS ×4 |
| reg | (same) | direct grep: 0 emission lines (zonelist + M-B.9 patterns) — gate intact through the refactor | 0 ×4 |
| flag | 2048/256/512/4096 | `check_zonemap.py` — now FOUR groups: last_pfn / NUMA / zone cluster / **zonelist window** | DIFF-PASS ×4 |
| flag | (same) | `check_meminfo.py` hard checks [1]-[4] | DIFF-PASS ×4 |

## Zonelist window — golden-exact ×4

The payload emits (byte-exact after timestamp strip; CRLF + the M-B.3
console protocol; the Fallback trailing space preserved):

| config | Fallback | Built ... Total pages | Policy zone | mem auto-init |
|--------|----------|----------------------|-------------|---------------|
| m2048 | `Fallback order for Node 0: 0 ` | 524157 | DMA32 | `stack:all(zero), heap alloc:off, heap free:off` |
| m256 | (same) | 65405 | DMA32 | (same) |
| m512 | (same) | 130941 | DMA32 | (same) |
| m4096 | (same) | 1048445 | **Normal** | (same) |

All four `Total pages` values reproduce the §3.9 derivation EXACTLY:
vm_total_pages = Σ zone_present over populated zones (managed = present
at free_area_init; high_wmark = 0 at zonelist-build time). Cross-
validation: each value == the golden's own Memory: total pages
(check_meminfo [3]/[4] — 524157 = 2096628K/4; 65405 = 261620K/4;
130941 = 523764K/4; 1048445 = 4193780K/4) — Σ present == physpages.
The m4096 `Policy zone: Normal` reproduces the attribution-trap config
(highest populated non-Movable zone).

## Memory: figures (image growth, §3.4 class)

m2048 flag: `2096460K/2096628K available (43K kernel code, 0K rwdata,
1K rodata, 0K init, 34K bss, 168K reserved, 0K cma-reserved)` — code
39K→43K + reserved 164K→168K purely via the mb10 image growth (the
reservation ∩ memory model unchanged). Totals/RAMDISK/format/invariants
unchanged (hard checks [1]-[4] PASS ×4).

## Evidence files

| file | content |
|------|---------|
| `zonelist-compare-{2048,256,512,4096}.txt` | check_zonemap.py reports (4 groups; the [4] zonelist window byte-exact ×4) |
| `meminfo-compare-{2048,256,512,4096}.txt` | check_meminfo.py reports (hard checks [1]-[4] both sides) |
| `boot-compare-reg-{2048,256,512,4096}.txt` | compare_boot.py strict-subset reports (reg legs) |
| `tests/golden/ferrinux-mb10-{reg,flag}-{2048,256,512,4096}.log{,.meta}` | the 8 boot captures |
| `oracle-run.log` + `oracle-dump.txt` + `rust-dump.txt` + `provenance.json` | M-B.10c C-oracle leg — `tools/oracle/zone-memmap/run.sh` extended (34 frozen fragments; 12-scenario corpus) | **DIFF-PASS 318 dump lines, 12/12 scenarios** |

## M-B.10c addendum — C-oracle leg (2026-12-17)

`tools/oracle/zone-memmap/` extended (design §3.9 D14): 12 new frozen
fragments (mmzone.c zone_in_nodemask/__next_zones_zonelist; gfp.h
gfp_zone; page_alloc.c zoneref_set_zone/build_zonerefs_node/
build_zonelists_in_node_order/build_thisnode_zonelists/
find_next_best_node/build_zonelists (CONFIG_NUMA occurrence)/
nr_free_zone_pages; mempolicy.h check_highest_zone; string_choices.h
str_on_off) + the harness environment (gfp chain, zoneref/zonelist,
single-node nodemask simplifications, node_load/node_distance stubs —
all cited) + the GFP_ZONE_TABLE 0xa == ZONE_MOVABLE generator
assertion. Corpus extended to 12 (S11 tiny-mem mobility-off; S12
boundary-2048 strict-`<`). G records: check_highest_zone invoked
directly on each scenario's final policy (the Movable-populated domain
is out-of-corpus — D9 — so the guard is exercised at fragment level).

**DIFF-PASS 318 dump lines, 12/12 scenarios.** The four golden-config
windows reproduce the boot evidence EXACTLY at oracle level (Total
pages 524157/65405/130941/1048445 + Policy DMA32×3/Normal; S7
Normal-only 524288; S11 off-branch 256; S12 boundary-on 2048). G
records differentiate per scenario policy (G 3 1 ×7 / G 3 2 ×3 /
G 3 0 ×2). Corpus-comment corrections during bring-up: the S11/S12 G
derivations initially wrote "G 1 2" (ZONE_DMA is 0, not 1) — fixed
with the record; the S1 derivation typo 0x7eddf → 0x7efdf (0x7FFDF −
0x1000) fixed in scenarios.txt.

## Not claimed

- The zonelists CLUSTER beyond the window prints (zoneref construction
  state, `mminit_verify_zonelist` internals — D15 recorded).
- Multi-node/SRAT topologies (single-node dummy NUMA only — D15).
- The boot-param domains (init_on_alloc=, init_on_free=,
  min_free_kbytes=, watermark_scale_factor=, mminit=, kernelcore/
  movablecore — D15).
- Universal behavioral equivalence — finite differential evidence only
  (AGENTS.md).