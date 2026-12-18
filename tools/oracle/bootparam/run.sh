#!/bin/bash
# M-B.5b bootparam sanitize oracle differential runner.
#
# Pipeline:
#   1. gcc compiles the oracle harness against the UNMODIFIED frozen-tree
#      headers (arch/x86/include/asm/bootparam_utils.h + uapi chain) with
#      stub linux/types.h + linux/ioctl.h (test environment only).
#   2. The oracle runs the shared scenario corpus (scenarios.txt) through
#      the REAL sanitize_boot_params on the REAL struct boot_params ->
#      out/oracle-dump.txt (full 4096-byte hex per scenario).
#   3. cargo test runs the Rust side over the SAME corpus
#      (FERRINUX_BOOTPARAM_DUMP) -> out/rust-dump.txt.
#   4. Byte-diff the two dumps. Any mismatch = FAIL (exit 1).
#
# Environment:
#   FERRINUX_REF_LINUX  frozen tree root (default
#                       /home/jeremy/ferrinux-ref/linux)
#
# Differential EXPERIMENT using the original as oracle (AGENTS.md);
# test-only tooling, never linked into the kernel build.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REF="${FERRINUX_REF_LINUX:-/home/jeremy/ferrinux-ref/linux}"
OUT="${1:-$HERE/out}"
BP_UTILS="$REF/arch/x86/include/asm/bootparam_utils.h"
BP_H="$REF/arch/x86/include/uapi/asm/bootparam.h"

[ -f "$BP_UTILS" ] || { echo "FATAL: missing $BP_UTILS"; exit 1; }
[ -f "$BP_H" ] || { echo "FATAL: missing $BP_H"; exit 1; }

mkdir -p "$OUT"

echo "== toolchain =="
gcc --version | head -1
cargo --version
echo "reference tree: $REF"
( cd "$REF" && git rev-parse HEAD 2>/dev/null || echo "(no git metadata — tarball tree)" )
echo "oracle headers (unmodified, frozen tree):"
sha256sum "$BP_UTILS" "$BP_H" | sed 's/^/  /'

echo "== compile (unmodified frozen headers + harness) =="
# Include resolution order:
#   stub (shadows linux/types.h, linux/ioctl.h)
#   $REF/arch/x86/include      (asm/bootparam_utils.h; asm/{setup_data,ist}.h
#                               wrappers; <uapi/asm/...> resolution)
#   $REF/arch/x86/include/uapi (asm/bootparam.h — no non-uapi wrapper)
#   $REF/include/uapi          (linux/{screen_info,apm_bios,edd}.h)
gcc -std=gnu11 -O2 -Wall \
    -I "$HERE/stub" \
    -I "$REF/arch/x86/include" \
    -I "$REF/arch/x86/include/uapi" \
    -I "$REF/include/uapi" \
    "$HERE/oracle_main.c" -o "$OUT/oracle-bp"

echo "== run oracle =="
"$OUT/oracle-bp" "$HERE/scenarios.txt" "$OUT/oracle-dump.txt"

echo "== run Rust side =="
(
  cd "$HERE/../../../rust"
  FERRINUX_BOOTPARAM_DUMP="$OUT/rust-dump.txt" \
    cargo test -q -p bootparam sanitize_scenario_corpus_differential_dump 2>&1 | tail -3
)

echo "== diff =="
if diff -u "$OUT/oracle-dump.txt" "$OUT/rust-dump.txt" > "$OUT/diff.txt"; then
  echo "DIFF-PASS: $(wc -l < "$OUT/oracle-dump.txt") dump lines identical"
else
  echo "DIFF-FAIL: see $OUT/diff.txt"
  head -20 "$OUT/diff.txt"
  exit 1
fi