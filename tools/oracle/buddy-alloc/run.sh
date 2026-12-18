#!/bin/bash
# M-B.11c-c buddy ALLOCATION-path oracle differential runner.
#
# Pipeline:
#   1. generate_oracle.py extracts the buddy-free chain (reused from
#      ../buddy-free — the layout-back family runs the boot free path
#      first) + the ALLOCATION chain fragments from the FROZEN
#      reference tree (provenance recorded in out/provenance.json; the
#      IS_ENABLED values are pinned against the reference .config —
#      including the alloc additions CONFIG_CMA/CONFIG_TRANSPARENT_
#      HUGEPAGE, both unset).
#   2. gcc compiles the oracle harness (the buddy-free harness copy +
#      the ALLOC EXTENSION set + the walk copy) + the generated
#      fragments. NO separate frozen .c file is compiled wholesale:
#      every extracted function body is the frozen text verbatim
#      (generate_oracle.py asserts occurrence counts + the IS_ENABLED
#      set).
#   3. The oracle runs the shared scenario corpus -> out/oracle-dump.txt
#      (A/Z/F/Q/R/T records — the conservation invariants are checked
#      after EVERY allocation inside run_alloc_scenario; a violation
#      aborts loudly).
#   4. cargo test runs the Rust side over the SAME corpus
#      (FERRINUX_BUDDYALLOC_DUMP, absolute path — cargo test's CWD is
#      the package dir) -> out/rust-dump.txt.
#   5. Byte-diff the two dumps. Any mismatch = FAIL (exit 1); the raw
#      dumps + provenance are kept for evidence.
#   6. (F.4c) cargo test runs the OBJECT-model side over the SAME
#      corpus (FERRINUX_BUDDYOBJALLOC_DUMP -> out/obj-dump.txt): the
#      alloc chain over REAL page objects (objalloc) + the runtime
#      free (objfree F.4b) + the REAL intrusive list walk dump order;
#      byte-diff vs the oracle (out/obj-diff.txt).
#
# Environment:
#   FERRINUX_REF_LINUX  frozen tree root (default
#                       /home/jeremy/ferrinux-ref/linux)
#
# This is a differential EXPERIMENT using the original as oracle
# (AGENTS.md); the oracle is test-only tooling and never enters the
# kernel build.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REF="${FERRINUX_REF_LINUX:-/home/jeremy/ferrinux-ref/linux}"
OUT="${1:-$HERE/out}"
mkdir -p "$OUT"
# Absolute path: the Rust side receives it via FERRINUX_BUDDYALLOC_DUMP
# while cargo test runs with the package dir as CWD.
OUT="$(cd "$OUT" && pwd)"

for src in mm/page_alloc.c mm/page_alloc.h mm/memblock.c \
           include/linux/memblock.h mm/mm_init.c include/linux/mmzone.h \
           arch/x86/mm/init.c include/linux/mm.h include/linux/gfp.h \
           include/linux/gfp_types.h mm/mmzone.c; do
  [ -f "$REF/$src" ] || { echo "FATAL: missing $REF/$src"; exit 1; }
done

echo "== toolchain =="
gcc --version | head -1
cargo --version
echo "reference tree: $REF"
( cd "$REF" && git rev-parse HEAD 2>/dev/null || echo "(no git metadata — tarball tree)" )

echo "== generate oracle fragments =="
python3 "$HERE/generate_oracle.py" --ref "$REF" --out "$OUT"

echo "== compile (frozen fragments + harness) =="
# -Wno-format: the kernel's %L/%lld shapes are LP64-equivalent on host
#   but glibc's checker complains (harness-only documented deviation;
#   extracted code unmodified).
# -Wno-unused-variable/-Wno-unused-but-set-variable: the harness stubs
#   drop the fragments' debug-only locals' uses (VM_* no-ops, memblock_dbg
#   no-op — zone-memmap precedent).
# -Wno-unused-function: the frozen move_freepages_block wrapper is part
#   of the block-move family (the Rust model exposes it — piece 3b) but
#   the boot alloc chain calls prep_move/__move_freepages_block/
#   set_pageblock_migratetype directly (try_to_claim_block :2383-2384) —
#   the wrapper's kernel callers (page isolation/migration) are out of
#   the slice. Harness-only documented deviation.
gcc -std=gnu11 -O2 -Wall -Wno-format -Wno-unused-variable \
    -Wno-unused-but-set-variable -Wno-unused-function -I "$OUT" \
    -c "$HERE/oracle_main.c" -o "$OUT/oracle_main.o"
gcc "$OUT/oracle_main.o" -o "$OUT/oracle" -Wl,--gc-sections

echo "== run oracle =="
"$OUT/oracle" "$HERE/scenarios.txt" "$OUT/oracle-dump.txt"

echo "== run Rust side =="
(
  cd "$HERE/../../../rust"
  # --test target filter (NOT the test name: the dump tests share the
  # name scenario_corpus_differential_dump — a name filter would run
  # BOTH and the last writer would clobber the shared dump path;
  # reservation-flows hardening precedent).
  FERRINUX_BUDDYALLOC_DUMP="$OUT/rust-dump.txt" \
    cargo test -q -p buddy --test buddy_alloc_oracle_dump 2>&1 |
      grep -E "^running|^test |test result"
)

echo "== run Rust side (object model — F.4c) =="
(
  cd "$HERE/../../../rust"
  # Same target-filter discipline (the dump tests share the test name).
  FERRINUX_BUDDYOBJALLOC_DUMP="$OUT/obj-dump.txt" \
    cargo test -q -p buddy --test buddy_obj_alloc_oracle_dump 2>&1 |
      grep -E "^running|^test |test result"
)

echo "== diff =="
if diff -u "$OUT/oracle-dump.txt" "$OUT/rust-dump.txt" > "$OUT/diff.txt"; then
  echo "DIFF-PASS: $(wc -l < "$OUT/oracle-dump.txt") dump lines identical"
else
  echo "DIFF-FAIL: see $OUT/diff.txt"
  head -40 "$OUT/diff.txt"
  exit 1
fi

echo "== diff (object model vs oracle — F.4c) =="
if diff -u "$OUT/oracle-dump.txt" "$OUT/obj-dump.txt" > "$OUT/obj-diff.txt"; then
  echo "OBJ-DIFF-PASS: $(wc -l < "$OUT/oracle-dump.txt") dump lines identical (C == object model)"
else
  echo "OBJ-DIFF-FAIL: see $OUT/obj-diff.txt"
  head -40 "$OUT/obj-diff.txt"
  exit 1
fi
