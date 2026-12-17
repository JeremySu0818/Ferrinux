# M-B.7 initrd-relocate evidence — 2026-12-17

Units **M-B.7b** (payload hard-path integration + boot regression) and
**M-B.7c** (C-oracle differential leg + the `RegionList::remove` defect
it caught). Design: `docs/design/x86-memory-slice.md` §3.6 (line-verified
call graph + 7 recorded model decisions); oracle detail:
`tools/oracle/initrd-relocate/README.md`.

Baseline: linux-stable v7.3.9 `d88db0afbbce` (frozen
`/home/jeremy/ferrinux-ref/linux`). Harness: q35/qemu64/2048M-default/
4smp, QEMU 11.1.4 TCG; golden conditions `console=ttyS0 panic=-1`.

## Evidence table

| # | artifact | leg | verdict |
|---|----------|-----|---------|
| 1 | `oracle-dump.txt` / `rust-dump.txt` / `oracle-provenance.json` / `oracle-run.log` | C-oracle differential: 34 frozen fragments (memblock.h + memblock.c + setup.c + init.c) vs the Rust memblock crate + flow mirror, 18-scenario shared corpus | **DIFF-PASS** — 159 dump lines byte-identical, 18/18 scenarios; provenance = source file + line range + anchor + sha256 per fragment |
| 2 | `boot-compare-report.txt` | `ferrinux-mb7b-reg` (golden conditions, no flag) vs `tests/golden/reference-defconfig-boot.log` — `compare_boot.py` strict protocol | **DIFF-PASS** — conditions 7/7, e820 9/9 + gaps 5/5, all 14 protocol lines byte-exact; easy-path silence confirmed (zero relocate/panic/Allocated/Move lines — the hard path is boot-unreachable under the fixed QEMU harness, decision 7) |
| 3 | `meminfo-compare-m2048.txt` | `ferrinux-mb7b-flag-2048` (+`ferrinux.meminfo`) vs the same golden — `check_meminfo.py` | **DIFF-PASS** — RAMDISK identical (`[mem 0x7ffcf000-0x7ffcffff]`), format identical, total 2096628K == 524157 pages both sides; replacement invariant available+reserved==total holds |
| 4 | `tests/golden/ferrinux-mb7b-reg.log{,.meta}`, `tests/golden/ferrinux-mb7b-flag-2048.log{,.meta}` | boot captures (copies of `/home/jeremy/ferrinux-ref/qemu-logs/ferrinux-mb7b-*-20261217T044623Z.log{,.meta}`) | RAN-TO-END (orderly shutdown, isa-debug-exit 99) |

## Recorded observations (not failures)

- **Section figures shifted vs M-B.6c** (expected class, §3.4 caveat
  "section figures image-specific"): mb7b image grew +5008 B payload
  (17504→22512 B — the hard-path branch + `panic_model_no_ramdisk_room`),
  moving `Memory:` figures 16K→20K code / 0K→1K rodata and reserved
  140K→144K (available 2096488K→2096484K). Totals, RAMDISK line, format
  and the available+reserved==total invariant are identical to M-B.6c;
  checks [1]-[4] (the hard checks) pass on both legs.
- **The differential caught a real defect** (M-B.7c value statement):
  scenario `hard-initrd-in-64k` exposed that the M-B.5c
  `RegionList::remove` single-pass write-index reconstruction clobbered
  unread slots when a region split into two fragments (write index
  catching up to the read index). Fixed by a faithful two-phase port of
  the baseline (`memblock_isolate_range` + descending
  `memblock_remove_region`, memblock.c:812-870/:364-379/:872-885 →
  `rust/memblock/src/region.rs`); `remove` is now fallible
  (`Result<(), MemblockError>`), `phys_free` discards the Result the
  way the baseline caller does (setup.c:389). Regression test:
  `remove_split_clobber_regression` (the exact scenario input). Post-
  fix 18/18 byte-identical. Full story:
  `tools/oracle/initrd-relocate/README.md` §DEFECT.
- **Boot level is regression-only** (decision 7): the fixed QEMU
  harness always places the initrd inside RAM → boots exercise the
  easy path only; the hard-path differential evidence is the C-oracle
  leg (#1). Trigger for a boot-reachable hard-path test: custom-loader
  unit.

## Test suite state at this evidence

- `rust/memblock`: 41 tests green (18+1 region/list incl. the new
  clobber regression, 21 alloc primitives, 1 corpus dump test);
  workspace green.
- `rust/kernel-x86-64` payload: build clean; round-trip gate passes
  (compressed layout default; image record at the M-B.7b build).

## Reproduction

```sh
# oracle differential (regenerates fragments from the frozen tree):
tools/oracle/initrd-relocate/run.sh

# boot comparisons (after capturing with the standard harness):
python3 tools/tests/compare_boot.py \
  --golden tests/golden/reference-defconfig-boot.log \
  --replacement tests/golden/ferrinux-mb7b-reg.log \
  --golden-meta tests/golden/reference-defconfig-boot.meta \
  --replacement-meta tests/golden/ferrinux-mb7b-reg.meta \
  --report <out>
python3 tools/tests/check_meminfo.py \
  --golden tests/golden/reference-defconfig-boot.log \
  --replacement tests/golden/ferrinux-mb7b-flag-2048.log --report <out>
```

## Not claimed

- Boot-reachable hard-path execution (decision 7 — custom loader
  needed; recorded).
- copy_from_early_mem content movement (decision 4 — modeled success;
  the real mechanism lands with the memory-content unit).
- The panic emission path itself (decision 5 — canonical decision
  record compared; the payload's FERRINUX-PANIC-MODEL emission is
  replace-when-real-panic-lands, M-B.5d trigger).
- Universal behavioral equivalence — finite differential evidence
  only (AGENTS.md).