#!/bin/bash
# M-B.13d SLUB init-chain oracle differential runner.
#
# Pipeline:
#   1. generate_oracle.py extracts the SLUB init-chain fragments from
#      the FROZEN reference tree (provenance recorded in
#      out/provenance.json; the IS_ENABLED values are pinned against
#      the reference .config).
#   2. gcc compiles the oracle harness (oracle_main.c — the frozen
#      fragments + the harness environment: the pfn window, the buddy
#      FIFO stub, the vmstat counters) + the generated fragments. NO
#      separate frozen .c file is compiled wholesale: every extracted
#      function body is the frozen text verbatim (generate_oracle.py
#      asserts occurrence counts + the IS_ENABLED set).
#   3. The oracle runs the shared scenario corpus (scenarios.txt —
#      the S/B/I grammar; oracle_main.c main is authoritative) ->
#      out/oracle-dump.txt (Q/L/V/N records — design §3.14 item 6;
#      the first-DIFF-PASS subset: the consumption profile).
#   4. cargo test runs the Rust side over the SAME corpus
#      (FERRINUX_SLUBINIT_DUMP, absolute path — cargo test's CWD is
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

# M-B.35 cycle closure: this corpus drives the DISCARD row's claim
# (__slab_free/barn-flush free legs through the A/F/H callers over
# plain AND TYPESAFE_BY_RCU caches — filp/bfilp/vk2 — with the Q/N
# page-reuse and V counter witnesses). The verifier contract of the
# reclaim/smp/offline runners.
if [ -n "${FERRINUX_ID:-}" ] && [ "$FERRINUX_ID" != "discard" ]; then
  echo "FATAL: this harness verifies the 'discard' row (got $FERRINUX_ID)" >&2
  exit 1
fi
if [ -n "${FERRINUX_REFERENCE:-}" ]; then
  REF_HEAD="$(git -C "$REF" rev-parse HEAD)"
  if [ "$REF_HEAD" != "$FERRINUX_REFERENCE" ]; then
    echo "FATAL: reference HEAD $REF_HEAD != FERRINUX_REFERENCE $FERRINUX_REFERENCE" >&2
    exit 1
  fi
fi
OUT="${1:-$HERE/out}"
mkdir -p "$OUT"
# Absolute path: the Rust side receives it via FERRINUX_SLUBINIT_DUMP
# while cargo test runs with the package dir as CWD.
OUT="$(cd "$OUT" && pwd)"

for src in mm/slub.c mm/slab_common.c mm/slab.h include/linux/slab.h; do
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
#   drop the fragments' debug-only locals' uses (VM_* no-ops,
#   kmem_cache_trace no-ops — buddy precedent).
# -Wno-unused-function: the frozen statics the harness does not call
#   (the alloc-path family's debug helpers) — harness-only documented
#   deviation.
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
  FERRINUX_SLUBINIT_DUMP="$OUT/rust-dump.txt" \
    cargo test -q -p slub --test slub_init_oracle_dump 2>&1 |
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

echo "== observations =="
# The slub-init grammar converter (Q-anchored blocks — the dump has
# no scenario markers; create-leg scenarios externalise through the
# N registry walk, see the converter docstring).
echo "id:       ${FERRINUX_ID:-discard}"
echo "revision: ${FERRINUX_REVISION:-$(git -C "$HERE/../../.." rev-parse HEAD)}"
python3 "$HERE/observations.py" "$HERE/scenarios.txt" \
	"$OUT/oracle-dump.txt" \
	"${FERRINUX_LINUX_OBSERVATIONS:-$OUT/linux-observations.jsonl}"
python3 "$HERE/observations.py" "$HERE/scenarios.txt" \
	"$OUT/rust-dump.txt" \
	"${FERRINUX_RUST_OBSERVATIONS:-$OUT/rust-observations.jsonl}"
echo "== PASS =="
