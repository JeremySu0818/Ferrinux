#!/bin/bash
# M-B.17b.2d qspinlock oracle differential runner.
#
# Pipeline:
#   1. generate_oracle.py extracts the frozen qspinlock fragments from
#      the FROZEN reference tree (provenance in out/provenance.json;
#      the config pins asserted against the reference .config).
#   2. gcc compiles the oracle harness (oracle_main.c — the
#      kernel-environment model + the per-cpu emulation + the
#      scenario runner) + the generated fragments (frozen text
#      verbatim). -fms-extensions: the qspinlock anonymous
#      union/struct members (the kernel builds with the same flag —
#      the M-B.13f.3 probe precedent).
#   3. The oracle runs the shared scenario corpus (scenarios.txt —
#      the driver-rendezvous determinism model, oracle_main.c
#      authoritative for semantics) -> out/oracle-dump.txt.
#   4. cargo test runs the Rust side over the SAME corpus
#      (FERRINUX_SPINLOCK_DUMP, absolute path — cargo test's CWD is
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
OUT="$(cd "$OUT" && pwd)"

for src in kernel/locking/qspinlock.c kernel/locking/qspinlock.h \
           kernel/locking/mcs_spinlock.h include/asm-generic/qspinlock.h \
           include/asm-generic/qspinlock_types.h \
           include/asm-generic/mcs_spinlock.h; do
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
# -Wno-unused-function: the extracted fast-path predicates the runner
#   does not call (the slub-init precedent).
# -fms-extensions: the anonymous union members of the frozen
#   qspinlock typedef.
gcc -std=gnu11 -O2 -Wall -Wno-unused-function -fms-extensions \
    -pthread -I "$OUT" \
    -c "$HERE/oracle_main.c" -o "$OUT/oracle_main.o"
gcc "$OUT/oracle_main.o" -o "$OUT/oracle" -pthread -Wl,--gc-sections

echo "== run oracle =="
"$OUT/oracle" "$HERE/scenarios.txt" "$OUT/oracle-dump.txt"

echo "== run Rust side =="
(
  cd "$HERE/../../../rust"
  FERRINUX_SPINLOCK_DUMP="$OUT/rust-dump.txt" \
    cargo test -q -p spinlock --test oracle_dump 2>&1 |
      grep -E "^running|^test |test result"
)

echo "== repeat determinism check (oracle x8 + rust x8) =="
for rep in 2 3 4 5 6 7 8; do
  "$OUT/oracle" "$HERE/scenarios.txt" "$OUT/oracle-dump-$rep.txt"
  (
    cd "$HERE/../../../rust"
    FERRINUX_SPINLOCK_DUMP="$OUT/rust-dump-$rep.txt" \
      cargo test -q -p spinlock --test oracle_dump >/dev/null 2>&1
  )
  cmp -s "$OUT/oracle-dump.txt" "$OUT/oracle-dump-$rep.txt" ||
    { echo "DIFF-FAIL: oracle run $rep is not deterministic"; exit 1; }
  cmp -s "$OUT/rust-dump.txt" "$OUT/rust-dump-$rep.txt" ||
    { echo "DIFF-FAIL: rust run $rep is not deterministic"; exit 1; }
done

echo "== diff =="
if diff -u "$OUT/oracle-dump.txt" "$OUT/rust-dump.txt" > "$OUT/diff.txt"; then
  echo "DIFF-PASS: $(wc -l < "$OUT/oracle-dump.txt") dump lines identical (x8 repeats)"
else
  echo "DIFF-FAIL: see $OUT/diff.txt"
  head -40 "$OUT/diff.txt"
  exit 1
fi
