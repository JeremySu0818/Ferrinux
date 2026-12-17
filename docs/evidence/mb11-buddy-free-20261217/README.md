# M-B.11b evidence — buddy boot free path (C oracle + Rust mirror + payload integration + boot verification)

Unit: **M-B.11b** (design §3.10 analysis → `rust/buddy` crate + C oracle
differential + payload integration + boot verification). Commit: M-B.11b.
Date: 2026-12-17.

Image: `rust/dist/ferrinux-mb1-x86_64.bin`, sha256
`97678f0c9a0108ee90a2205db77f194f2d4be7b6fee1f68f7f64d23f5312047a`
(verification build; record not kept — same policy as M-B.7a/M-B.8/M-B.9).
All 8 boots RAN-TO-END (isa-debug-exit 99). Conditions per capture .meta
(q35/qemu64/mem=N/smp=4/initramfs/append; golden conditions +
`ferrinux.meminfo` for the flag runs).

## Evidence table

| # | file | comparison | verdict |
|---|------|-----------|---------|
| 1 | `oracle-run.log` + `oracle-dump.txt` + `rust-dump.txt` + `diff.txt` (empty) + `provenance.json` | `tools/oracle/buddy-free/run.sh` — 54 frozen fragments (page_alloc.c/page_alloc.h/memblock.c/mm_init.c/mmzone.h/mm.h/init.c + the IS_ENABLED assertion) + the harness; the C oracle vs the Rust mirror over the shared 8-scenario corpus (B/Z/U/F/T records) | **DIFF-PASS — 558 dump lines identical, 8/8 scenarios**; the oracle's internal conservation invariants (Σ listed == Σ managed == Σ vmstat == T) pass per scenario (loud abort otherwise) |
| 2 | (workspace suite) | `cargo test --workspace` — 17 "test result: ok" targets, 0 failures; the buddy additions: `buddy_free_tests` (8 hand-derived pins B1-B8 — counts/managed/total/mobility + the list contents in LIST ORDER) + `buddy_free_oracle_dump` (the corpus dump mirror + the derivation pins) | **PASS** |
| 3 | `boot-compare-reg-2048.txt` | `ferrinux-mb11-reg` (golden conditions, no flag) vs `tests/golden/reference-defconfig-boot.log` — `compare_boot.py` strict protocol | **DIFF-PASS** — conditions 7/7, e820 + gaps + protocol lines byte-exact; the model runs ONLY under the flag gate (placement note — see below); the reg boots confirm the protocol window unchanged |
| 4 | `boot-compare-reg-256.txt` / `-512.txt` / `-4096.txt` | same vs `reference-m256/m512/m4096-boot.log` | **DIFF-PASS** ×3 |
| 5 | `meminfo-compare-m2048.txt` | `ferrinux-mb11-flag-2048` vs the m2048 golden — `check_meminfo.py` | **DIFF-PASS** — RAMDISK identical, total 2096628K both sides, replacement invariant available+reserved==total holds (2096408K + 220K) |
| 6 | `meminfo-compare-m256.txt` / `-m512.txt` / `-m4096.txt` | same per config | **DIFF-PASS** ×3 (totals 261620K/523764K/4193780K) |
| 7 | `zonemap-compare-2048.txt` | flag run vs golden — `check_zonemap.py` | **DIFF-PASS** — the zonelist window unchanged (the model is silent — D17) |
| 8 | `zonemap-compare-256.txt` / `-512.txt` / `-4096.txt` | same per config | **DIFF-PASS** ×3 |
| 9 | `tests/golden/ferrinux-mb11-*.log{,.meta}` | the 8 boot captures (copies of `/home/jeremy/ferrinux-ref/qemu-logs/ferrinux-mb11-*`) | RAN-TO-END |
| 10 | (in-conversation) | the boot matrix itself: the flag boots execute the model (mb5c gate) — 0 `FERRINUX-PANIC-MODEL` markers in any capture = the conservation checks pass on ALL FOUR real geometries (m256/m512/m2048/m4096); the m2048 flag capture carries the golden-exact "Built 1 zonelists, mobility grouping on.  Total pages: 524157" + "FERRINUX-MB5A: done" | **PASS** |

## Key observations

- **The conservation fail-loud earned its place during bring-up**: the
  first mirror run failed B2 with `Conservation { listed-pages: observed
  3072 != total 2048 }` — the merge loop deleted the buddy from the
  index + the sink but never decremented the per-(zone, order, mt)
  count (the baseline's `__del_page_from_free_list` page_alloc.c:857-877
  does `list_del` + `area->nr_free--`). Fixed (the count decrements
  with the sink's `deleted` event, targeting the insertion-time mt);
  the differential then passed. This is the M-B.9c "first-pass slips are
  caught by the differential" precedent working as designed — in BOTH
  directions (the derivation pins in scenarios.txt were also corrected
  against the oracle authority before this session: B4 T=2048 not 3072,
  B8 range-2 = two o9 chunks, buddies = hole 0x1400/tail 0x1a00, NO
  merge — the XOR slip).
- **BOOT STACK FINDING (pre-existing defect, fixed here)**: the
  payload's boot stack was 4 KiB — a DEVIATION from the baseline
  (`BOOT_STACK_SIZE` = 0x4000 = 16 KiB, arch/x86/include/asm/boot.h:36-37
  CONFIG_X86_64 branch; head_64.S:527-530 — the SAME stack startup_32
  :119 and startup_64 :338 run on; boot.h:74's 0x1000 is the !X86_64
  branch). Measured frame arithmetic: rust_main 2112 B + mb5c 2312 B =
  4424 B PRE-M-B.11b — the payload CHRONICALLY over-committed the 4 KiB
  stack (the excess wrote into the .bss tail below boot_stack — latent-
  benign by layout luck; M-B.5c..M-B.10 boots passed regardless). The
  M-B.11b buddy inlining added ~80 B (mb5c frame 0x8c8 → 0x918; peak
  4496 B). FIX: boot_stack 4096 → 0x4000 (baseline-faithful — the
  citation above); peak 4496 B << 16384 B with 3.5 KiB headroom. The
  decompress-boot stub's separate 4 KiB stub_boot_stack is M-B.6
  territory (iterative decompression — no deep frames; recorded, not
  changed). The design doc §3.10 + PROGRESS.md carry the finding.
- **The model is SILENT on success (D17)** — no new golden print until
  the consumer units (M-B.11c/d: the buddy state feeds the Memory:
  figures). The flag boots' observable delta vs M-B.10: the Memory:
  figures moved (bss 71K→83K = +12K stack + the model's .bss statics;
  reserved → 220K = the image reservation growth) — the IMAGE-SPECIFIC
  class (§3.4/§3.5 — reported-not-required; the hard checks [1]-[4]
  pass: RAMDISK byte-exact, format, TOTAL K = the e820-derived physpages
  both sides).
- **Capacity facts for the real geometries** (the fail-loud bounds):
  the per-range index peak = the largest free range's o10 chunk count +
  1 (range_pages/1024 + O(1) — the merge pattern: each o10 chunk
  contributes ONE permanent o10 block; the intermediate o9 piece is
  transient). m4096: the largest free range ~3 GB (the q35 below-4G
  RAM) → ~769 entries < RANGE_INDEX_CAP 2048 (margin 2.7×); the
  above-4G range ~1 GB → ~257. The pageblock map: m4096 max_pfn
  0x140000 → index 0xA00 = 2560 < PAGEBLOCK_MAP_CAP 4096. The design
  §3.10 D16 quote "m4096 peak ~258" is the ABOVE-4G figure — the true
  max is the below-4G ~769 (recorded; both within the cap).
- **Payload placement (recorded)**: the model call sits inside the
  flag-gated mb5c_memory_accounting (the memory model is built there);
  the baseline's memblock_free_all is UNCONDITIONAL. The unconditional
  placement (splitting the model construction from the gated prints) is
  deferred to M-B.11c/d — when the buddy state feeds the Memory:
  figures the ordering becomes load-bearing. The flag ×4 matrix is the
  M-B.11b boot evidence; the reg ×4 confirm the protocol window is
  untouched.
- **The stack-frame budget drove the crate API**: `run()` materializes
  the ~1.5 KB BuddyFreeResult by value (the TEST path — host stack);
  the payload path uses `boot_free_path_check` → `run_inner` →
  `Result<(), _>` (the result stays in the model fields — the 4 KiB...
  now 16 KiB boot stack carries only the small Ok/Err). The LTO inlines
  the whole chain into mb5c (single frame; measured).

## Reproduction

```sh
cd rust && cargo test -p buddy          # the unit pins + the dump mirror
cd ..
bash tools/oracle/buddy-free/run.sh /tmp/mb11-run   # the differential
cd rust && cargo run -p xtask -- build  # the verification image
cd ..
tools/qemu/run_kernel.sh --kernel rust/dist/ferrinux-mb1-x86_64.bin \
  --tag ferrinux-mb11-reg --append "console=ttyS0 panic=-1" \
  --marker "FERRINUX-MB5A: done"
# per-config runs: --memory {256,512,4096}; flag runs add ferrinux.meminfo
python3 tools/tests/compare_boot.py --golden tests/golden/reference-defconfig-boot.log \
  --replacement tests/golden/ferrinux-mb11-reg.log \
  --golden-meta tests/golden/reference-defconfig-boot.meta \
  --replacement-meta tests/golden/ferrinux-mb11-reg.log.meta
python3 tools/tests/check_meminfo.py --golden tests/golden/reference-defconfig-boot.log \
  --replacement tests/golden/ferrinux-mb11-flag-2048.log
python3 tools/tests/check_zonemap.py --golden tests/golden/reference-defconfig-boot.log \
  --replacement tests/golden/ferrinux-mb11-flag-2048.log
```

## Model design (design §3.10 D16 — the recorded representation)

- Per-(zone, order, mt) block COUNTS + the conservation invariants
  (fail-loud) + the per-range TRANSIENT POSITIONAL INDEX
  (RANGE_INDEX_CAP 2048 — overflow fail-loud). The full block lists
  live oracle-side (the per-page frozen structures) + mirror-side via
  the `ListSink` event trait (payload: NoopSink — counts + conservation
  only; mirror test: the Vec-tracking sink — the dump's list order).
  Single transcription of the merge core.
- The cross-range buddy soundness (the per-range index is sufficient):
  a buddy pair straddling a free-range boundary can never match a
  previous-range head — the head-block-containment argument (the head's
  block ⊆ the previous range → the buddy ≤ E_prev → the pfn = buddy ^
  2^o ≤ E_prev < S_cur — contradiction). tools/oracle/buddy-free/README.md.
- The pageblock mt story (resolves design §3.10's mechanism question):
  the usemaps are zeroed by sparse_usage_init (initial 0 = UNMOVABLE);
  the memmap walk (mm_core_init_early, BEFORE build_all_zonelists)
  writes MIGRATE_MOVABLE at pageblock-aligned pfns in zone∩memory
  ranges (the mobility flag is 0 then — init/main.c:1023 < :1062);
  build_all_zonelists then sets the flag (the vm_total = Σ present <
  2048 → 1). A freed o9-aligned piece's pageblock is ALWAYS MOVABLE →
  the order ≥ 9 mismatch guard never blocks at boot →
  change_pageblock_range never fires (the buddy-pair argument — README;
  modeled for fidelity regardless).
- zone->spanned_pages is the NODE-CLAMPED span (calculate_node_totalpages
  mm_init.c:1277-1318 + zone_spanned_pages_in_node :1207-1234) — the
  payload integration passes its boot-verified Mb9ZoneModel spans (the
  single source — design §3.9); the lib `zone_spans()` transcription
  serves the mirror (the layering residual — initrd-oracle precedent —
  recorded).
