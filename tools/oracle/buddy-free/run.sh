#!/bin/bash
# M-B.11b buddy boot-free-path oracle differential runner.
#
# Pipeline:
#   1. generate_oracle.py extracts the page_alloc.c/page_alloc.h/
#      memblock.c/mm_init.c/mmzone.h/mm.h/init.c fragments from the
#      FROZEN reference tree (provenance recorded in out/provenance.json;
#      the IS_ENABLED values are pinned against the reference .config).
#   2. gcc compiles the oracle harness (env stubs + loud-abort stubs) +
#      the generated fragments. NO separate frozen .c file is compiled
#      wholesale: every extracted function body is the frozen text
#      verbatim (generate_oracle.py asserts occurrence counts + the
#      IS_ENABLED set).
#   3. The oracle runs the shared scenario corpus -> out/oracle-dump.txt
#      (B/Z/U/F/T records — the conservation invariants are checked
#      inside run_scenario; a violation aborts loudly).
#   4. cargo test runs the Rust side over the SAME corpus
#      (FERRINUX_BUDDYFREE_DUMP, absolute path — cargo test's CWD is
#      the package dir) -> out/rust-dump.txt.
#   5. Byte-diff the two dumps. Any mismatch = FAIL (exit 1); the raw
#      dumps + provenance are kept for evidence.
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
# Absolute path: the Rust side receives it via FERRINUX_BUDDYFREE_DUMP
# while cargo test runs with the package dir as CWD.
OUT="$(cd "$OUT" && pwd)"

for src in mm/page_alloc.c mm/page_alloc.h mm/memblock.c \
           include/linux/memblock.h mm/mm_init.c include/linux/mmzone.h \
           arch/x86/mm/init.c include/linux/mm.h; do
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
gcc -std=gnu11 -O2 -Wall -Wno-format -Wno-unused-variable \
    -Wno-unused-but-set-variable -I "$OUT" -c "$HERE/oracle_main.c" \
    -o "$OUT/oracle_main.o"
gcc "$OUT/oracle_main.o" -o "$OUT/oracle" -Wl,--gc-sections

echo "== run oracle =="
"$OUT/oracle" "$HERE/scenarios.txt" "$OUT/oracle-dump.txt"

echo "== run Rust side =="
(
  cd "$HERE/../../../rust"
  # --test target filter (NOT the test name: the dump tests share the
  # name scenario_corpus_differential_dump — a name filter would run
  # BOTH and the last writer would clobber the shared dump path;
  # reservation-flows hardening precedent). TWO targets in one cargo
  # invocation is allowed; each writes its own env-named dump.
  FERRINUX_BUDDYFREE_DUMP="$OUT/rust-dump.txt" \
  FERRINUX_BUDDYOBJ_DUMP="$OUT/rust-obj-dump.txt" \
    cargo test -q -p buddy --test buddy_free_oracle_dump \
               --test buddy_obj_oracle_dump 2>&1 |
      grep -E "^running|^test |test result"
)

echo "== diff =="
# The triangle (F.3a): C oracle vs the count model vs the OBJECT
# model over the same corpus.
if diff -u "$OUT/oracle-dump.txt" "$OUT/rust-dump.txt" > "$OUT/diff.txt" \
   && diff -u "$OUT/oracle-dump.txt" "$OUT/rust-obj-dump.txt" > "$OUT/diff-obj.txt"; then
  echo "DIFF-PASS: $(wc -l < "$OUT/oracle-dump.txt") dump lines identical (oracle == count == object)"
else
  echo "DIFF-FAIL: see $OUT/diff.txt / $OUT/diff-obj.txt"
  head -40 "$OUT/diff.txt" "$OUT/diff-obj.txt" 2>/dev/null
  exit 1
fi
