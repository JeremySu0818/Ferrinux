#!/bin/bash
# M-B.8 reservation-flows oracle differential runner.
#
# Pipeline:
#   1. generate_oracle.py extracts the setup.c/ebda.c/bios_ebda.h/
#      platform-quirks.c + memblock fragments from the FROZEN reference
#      tree (provenance recorded in out/provenance.json).
#   2. gcc compiles the oracle harness (env stubs + loud-abort stubs) +
#      the generated fragments. NO separate frozen .c file is compiled
#      wholesale: every extracted function body is the frozen text
#      verbatim (generate_oracle.py asserts occurrence counts).
#   3. The oracle runs the shared scenario corpus -> out/oracle-dump.txt.
#   4. cargo test runs the Rust side over the SAME corpus
#      (FERRINUX_MEMBLOCK_DUMP, absolute path — cargo test's CWD is the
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
# Absolute path: the Rust side receives it via FERRINUX_MEMBLOCK_DUMP
# while cargo test runs with the package dir as CWD.
OUT="$(cd "$OUT" && pwd)"

for src in mm/memblock.c include/linux/memblock.h arch/x86/kernel/setup.c \
           arch/x86/kernel/ebda.c arch/x86/include/asm/bios_ebda.h \
           arch/x86/kernel/platform-quirks.c; do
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
# -Wno-format: the kernel's %llx/%08lx shapes are LP64-equivalent on
#   host but glibc's checker complains (harness-only documented
#   deviation; extracted code unmodified).
# -Wno-unused-variable: the harness's memblock_dbg no-op (oracle_main.c)
#   drops the ONLY use of the frozen fragments' debug-only `end` local
#   (memblock.c __memblock_reserve body) — host-side artifact of the
#   stub, not a code change.
# The `end_rgn` maybe-uninitialized warning from the FROZEN
# __memblock_add_range flow is deliberately NOT suppressed (gcc's host
# analysis of frozen code; benign — hand-verified: the two-pass repeat
# structure assigns end_rgn at both nr_new++ sites whenever insert is
# true, and the merge is reached with nr_new > 0 && insert only on the
# second pass, where every increment assigned it; gcc cannot prove the
# cross-`goto` correlation. Recorded in README.md.)
gcc -std=gnu11 -O2 -Wall -Wno-format -Wno-unused-variable -I "$OUT" -c "$HERE/oracle_main.c" -o "$OUT/oracle_main.o"
gcc "$OUT/oracle_main.o" -o "$OUT/oracle" -Wl,--gc-sections

echo "== run oracle =="
"$OUT/oracle" "$HERE/scenarios.txt" "$OUT/oracle-dump.txt"

echo "== run Rust side =="
(
  cd "$HERE/../../../rust"
  # --test target filter (NOT the test name: both dump tests share the
  # name scenario_corpus_differential_dump — a name filter would run
  # BOTH and the last writer would clobber the shared dump path).
  FERRINUX_MEMBLOCK_DUMP="$OUT/rust-dump.txt" \
    cargo test -q -p memblock --test reservation_flows_oracle_dump 2>&1 |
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