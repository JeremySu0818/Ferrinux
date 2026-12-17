# M-B.11d evidence — the buddy allocation model's payload integration (the D21 handoff)

The M-B.11d unit's evidence (design `docs/design/x86-memory-slice.md`
§3.10 M-B.11d refinement + the point-4 RESOLVED entry): the D16 OPEN
POINT resolution (const-generic CAP, payload config 1024) + the
payload bridge (the ListSink seeding + the full prep + the per-cell
conservation) + the boot matrix ×8.

## Unit chain

| Sub-unit | Content | Commit |
|---|---|---|
| M-B.11d-a | the design analysis (the scope / the page-state design / the OPEN POINT analysis / the D21 reconciliation / the decomposition) | `d1e6d3c` |
| M-B.11d-b | the page-state table (the per-pageblock LRU counter + the mark/unmark API + prep_move's num_movable + the 12 pins) | `a361aa2` |
| M-B.11d-c | the oracle corpus lifting the discipline (the X records + the harness PageLRU real read + the 5 scenarios — DIFF-PASS 176 lines, 17/17) | `f6e4aac` (+ records) |
| M-B.11d-d-1 | the D16 OPEN POINT resolution (const-generic CAP; the payload config 1024; the libtest-stack empirical discovery) | `6834e42` (+ records `119ac1e`) |
| M-B.11d-d-2 | the payload bridge (del_pfn + the Mb11SeedSink + the seeded run + the full prep + the conservation + the sentinels) | this commit |
| M-B.11d-d-3 | the boot matrix ×8 (this directory) | this commit |

## The boot matrix (this directory)

| # | file | comparison | verdict |
|---|------|-----------|---------|
| 1 | `boot-run-log.txt` | the 8 boots (commands/verdicts/figures) + the empirical CAP-1024 test record | RAN-TO-END ×8 |
| 2 | `boot-compare-reg-{256,512,2048,4096}.txt` | the reg captures vs `reference-m256/m512/defconfig(2048)/m4096-boot.log` — `compare_boot.py` strict protocol | **DIFF-PASS ×4** |
| 3 | `meminfo-compare-m{256,512,2048,4096}.txt` | the flag captures per config — `check_meminfo.py` | **DIFF-PASS ×4** (hard checks [1]-[4]; the [5] figures: bss 1505K / reserved 1652K — the image growth, reported-not-required; the available+reserved == total identity HOLDS ×4) |
| 4 | `zonemap-compare-m{256,512,2048,4096}.txt` | the flag captures per config — `check_zonemap.py` | **DIFF-PASS ×4** (the zonelist window unchanged — the model is silent, D17) |
| 5 | (in-capture) | **0 `FERRINUX-PANIC-MODEL` markers in all 8 captures** — the seeded bridge (the D21 handoff) passed the per-cell conservation on ALL FOUR real geometries; the sentinel-halt discipline (a violation → the hlt loop → timeout verdict) — all 8 RAN-TO-END | **PASS** |
| 6 | `tests/golden/ferrinux-mb11d-*.log{,.meta}` | the 8 boot captures (copies of `/home/jeremy/ferrinux-ref/qemu-logs/`) | RAN-TO-END |

## Key observations

- **THE EMPIRICAL CAP-1024 TEST** (the D16 OPEN POINT resolution's
  verification): the m4096 free state's o10 list (predicted ~768 — the
  below-4G DMA32 free ~3 GB / 4 MiB per o10 block) did NOT overflow
  the capacity; the theoretical bound (4 GiB / 4 MiB = 1024 — the
  single-zone single-range maximum the q35 layout never produces) is
  recorded in the run log.
- **The .bss placement**: the loaded image grew only +6944 B (the
  bridge code) — the ~1.4 MiB model is .bss (the const-zero fold —
  the M-B.11b precedent), covered by the image reservation (link.ld:
  `ferrinux_image_end` follows `.bss` — the model region is never
  freed into the buddy).
- **The Memory: figures moved via the image growth** (bss 83K → 1505K,
  reserved 220K → 1652K, code 50K → 56K) — the §3.4 image-specific
  class (reported-not-required; the reg comparison covers the early
  protocol block ONLY — the Memory: line is the flag-boot opt-in).
  The TOTAL figures = the goldens (the e820-derived invariant); the
  replacement-side identity holds ×4.
- **The stack budget**: the seeded bridge materializes the ~1.4 KiB
  BuddyFreeResult on the 16 KiB boot stack (the M-B.11b peak 4496 B +
  the result + the sink frames ≈ 6 KiB — recorded in the bridge's doc;
  the 8 RAN-TO-END boots re-verify no overflow).
- **Not claimed**: universal equivalence (the 4 finite geometries ×
  the finite model state — the oracle cross-checks (M-B.11b 558 +
  M-B.11c-c/d 176 lines) remain the branch-coverage authority; the
  consumer units (the slab/vfs-caches era) exercise the seeded model's
  allocation paths at the real geometries — later units).

## Reproduce

```sh
cd rust && cargo test -p buddy          # 99 pins (89 alloc + 2 dumps + 8 free)
cd ..
bash tools/oracle/buddy-alloc/run.sh    # the alloc differential (176 lines)
bash tools/oracle/buddy-free/run.sh     # the free differential (558 lines)
cd rust && cargo run -p xtask -- build  # the verification image
cd ..
tools/qemu/run_kernel.sh --kernel rust/dist/ferrinux-mb1-x86_64.bin \
  --tag ferrinux-mb11d-reg-2048 --memory 2048 --timeout 300 \
  --append "console=ttyS0 panic=-1" --marker "FERRINUX-MB5A: done"
# per-config: --memory {256,512,4096}; flag runs add ferrinux.meminfo
python3 tools/tests/compare_boot.py --golden tests/golden/reference-defconfig-boot.log \
  --replacement tests/golden/ferrinux-mb11d-reg-2048-<stamp>.log \
  --golden-meta tests/golden/reference-defconfig-boot.meta \
  --replacement-meta tests/golden/ferrinux-mb11d-reg-2048-<stamp>.log.meta
python3 tools/tests/check_meminfo.py --golden tests/golden/reference-defconfig-boot.log \
  --replacement tests/golden/ferrinux-mb11d-flag-2048-<stamp>.log
python3 tools/tests/check_zonemap.py --golden tests/golden/reference-defconfig-boot.log \
  --replacement tests/golden/ferrinux-mb11d-flag-2048-<stamp>.log
```

TEST-ONLY tooling note: the oracle tools never enter the kernel build
(AGENTS.md implementation constraints); the boot matrix uses the
verification image (the xtask pipeline — the same as M-B.11b/c).