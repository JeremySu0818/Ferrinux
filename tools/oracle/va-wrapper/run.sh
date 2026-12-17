#!/bin/bash
# M-B.20e va-wrapper oracle differential runner.
#
# Pipeline (the rbtree-aug pattern):
#   1. generate_oracle.py extracts the rbtree core/augmented layer +
#      the list.h inlines + the vmalloc.c wrapper family from the
#      FROZEN reference tree (provenance: out/provenance.json).
#   2. gcc compiles the harness (env stubs + the vmap_area/vm_struct
#      mirrors + the corpus runner) + the generated fragments.
#   3. The oracle runs the shared corpus (scenarios.txt) ->
#      out/oracle-dump.txt (the invariants guard every op).
#   4. cargo test runs the Rust side over the SAME corpus
#      (FERRINUX_VA_DUMP, absolute path) -> out/rust-dump.txt.
#   5. Byte-diff. Any mismatch = FAIL (exit 1).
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
OUT="$(cd "$OUT" && pwd)"

[ -f "$REF/mm/vmalloc.c" ] || { echo "FATAL: missing $REF/mm/vmalloc.c"; exit 1; }
[ -f "$REF/include/linux/list.h" ] || { echo "FATAL: missing $REF/include/linux/list.h"; exit 1; }

echo "== toolchain =="
gcc --version | head -1
cargo --version
echo "reference tree: $REF"
( cd "$REF" && git rev-parse HEAD 2>/dev/null || echo "(no git metadata — tarball tree)" )

echo "== generate oracle fragments =="
python3 "$HERE/generate_oracle.py" --ref "$REF" --out "$OUT"

echo "== compile (frozen fragments + harness) =="
# -Wno-unused-function: the corpus exercises the augmented insert path
# only (insert_vmap_area — the non-augmented variant — is extracted for
# completeness; its unused warning is a corpus-shape artifact, recorded
# in README.md; the frozen code is unmodified).
gcc -std=gnu11 -O2 -Wall -Wno-unused-function -I "$OUT" -c "$HERE/oracle_main.c" -o "$OUT/oracle_main.o"
gcc "$OUT/oracle_main.o" -o "$OUT/oracle"

echo "== run oracle =="
"$OUT/oracle" "$HERE/scenarios.txt" "$OUT/oracle-dump.txt"

echo "== run Rust side =="
(
  cd "$HERE/../../../rust"
  FERRINUX_VA_DUMP="$OUT/rust-dump.txt" \
    cargo test -q -p vmalloc --test va_oracle_dump 2>&1 |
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