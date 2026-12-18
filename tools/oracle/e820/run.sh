#!/bin/bash
# M-B.5a e820 oracle differential runner.
#
# Pipeline:
#   1. generate_oracle.py extracts the e820.c fragments from the FROZEN
#      reference tree (provenance recorded in out/provenance.json).
#   2. gcc compiles the UNMODIFIED frozen lib/sort.c + the oracle
#      harness (stub headers) + the generated fragments.
#   3. The oracle runs the shared scenario corpus -> out/oracle-dump.txt.
#   4. cargo test runs the Rust side over the SAME corpus
#      (FERRINUX_E820_DUMP) -> out/rust-dump.txt.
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
SORT_C="$REF/lib/sort.c"
E820_C="$REF/arch/x86/kernel/e820.c"

[ -f "$SORT_C" ] || { echo "FATAL: missing $SORT_C"; exit 1; }
[ -f "$E820_C" ] || { echo "FATAL: missing $E820_C"; exit 1; }

mkdir -p "$OUT"

echo "== toolchain =="
gcc --version | head -1
cargo --version
echo "reference tree: $REF"
( cd "$REF" && git rev-parse HEAD 2>/dev/null || echo "(no git metadata — tarball tree)" )

echo "== generate oracle fragments =="
python3 "$HERE/generate_oracle.py" --ref "$REF" --out "$OUT"

echo "== compile (unmodified frozen sources + harness) =="
# -Wno-format: the kernel's %llx-with-u64 is LP64-equivalent on host
# but glibc's checker complains (harness-only documented deviation;
# extracted code unmodified).
gcc -std=gnu11 -O2 -Wall -Wno-format -I "$HERE/stub" -c "$SORT_C" -o "$OUT/sort.o"
gcc -std=gnu11 -O2 -Wall -Wno-format -I "$HERE/stub" -I "$OUT" -c "$HERE/oracle_main.c" -o "$OUT/oracle_main.o"
gcc "$OUT/sort.o" "$OUT/oracle_main.o" -o "$OUT/oracle"

echo "== run oracle =="
"$OUT/oracle" "$HERE/scenarios.txt" "$OUT/oracle-dump.txt"

echo "== run Rust side =="
(
  cd "$HERE/../../../rust"
  FERRINUX_E820_DUMP="$OUT/rust-dump.txt" \
    cargo test -q -p e820 scenario_corpus_differential_dump 2>&1 | tail -3
)

echo "== diff =="
if diff -u "$OUT/oracle-dump.txt" "$OUT/rust-dump.txt" > "$OUT/diff.txt"; then
  echo "DIFF-PASS: $(wc -l < "$OUT/oracle-dump.txt") dump lines identical"
else
  echo "DIFF-FAIL: see $OUT/diff.txt"
  head -40 "$OUT/diff.txt"
  exit 1
fi