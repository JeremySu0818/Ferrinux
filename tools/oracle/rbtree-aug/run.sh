#!/bin/bash
# M-B.20d rbtree-aug oracle differential runner.
#
# Pipeline:
#   1. generate_oracle.py extracts the rbtree core + augmented-layer
#      fragments from the FROZEN reference tree (provenance recorded
#      in out/provenance.json).
#   2. gcc compiles the oracle harness (env stubs + the vmap_area
#      payload mirror + the corpus runner) + the generated fragments,
#      UNMODIFIED bodies.
#   3. The oracle runs the shared scenario corpus (scenarios.txt) ->
#      out/oracle-dump.txt (the invariants guard every op — violation
#      = exit 2).
#   4. cargo test runs the Rust side over the SAME corpus
#      (FERRINUX_RBTREE_DUMP, absolute path — cargo test's CWD is the
#      package dir) -> out/rust-dump.txt.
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
# Absolute path: the Rust side receives it via FERRINUX_RBTREE_DUMP
# while cargo test runs with the package dir as CWD.
OUT="$(cd "$OUT" && pwd)"

[ -f "$REF/lib/rbtree.c" ] || { echo "FATAL: missing $REF/lib/rbtree.c"; exit 1; }
[ -f "$REF/include/linux/rbtree_augmented.h" ] || { echo "FATAL: missing $REF/include/linux/rbtree_augmented.h"; exit 1; }

echo "== toolchain =="
gcc --version | head -1
cargo --version
echo "reference tree: $REF"
( cd "$REF" && git rev-parse HEAD 2>/dev/null || echo "(no git metadata — tarball tree)" )

echo "== generate oracle fragments =="
python3 "$HERE/generate_oracle.py" --ref "$REF" --out "$OUT"

echo "== compile (frozen fragments + harness) =="
gcc -std=gnu11 -O2 -Wall -I "$OUT" -c "$HERE/oracle_main.c" -o "$OUT/oracle_main.o"
gcc "$OUT/oracle_main.o" -o "$OUT/oracle"

echo "== run oracle =="
"$OUT/oracle" "$HERE/scenarios.txt" "$OUT/oracle-dump.txt"

echo "== run Rust side =="
(
  cd "$HERE/../../../rust"
  # --test target filter (the dump test lives in its own target).
  FERRINUX_RBTREE_DUMP="$OUT/rust-dump.txt" \
    cargo test -q -p rbtree --test rbtree_oracle_dump 2>&1 |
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