#!/bin/bash
# M-B.25 — the RECLAIM sheaf-flush + callback-pressure harness (register
# row "reclaim": "RcuQueue, flush_rcu_free and sheaf callbacks. Preserve
# pending work and ownership on overflow, callback failure and requeue.").
#
# Pipeline (the slub-init/backing oracle precedent — the UNMODIFIED
# frozen fragments + the harness main, run over
# tools/oracle/reclaim/scenarios.txt, byte-diffed against the Rust
# production mirror driven by the SAME corpus):
#   1. tools/oracle/slub-init/generate_oracle.py extracts the frozen
#      slub.c fragments from the REFERENCE tree into a scratch dir.
#   2. gcc compiles the oracle (oracle_main.c — the X op = the
#      rcu_do_batch dispatch leg over the frozen
#      rcu_free_sheaf_nobarn / rcu_free_slab bodies).
#   3. The oracle runs the reclaim corpus -> C dump.
#   4. cargo runs the SAME mirror machinery
#      (rust/mm/slub/tests/slub_init_oracle_dump.rs, generic-corpus
#      mode via FERRINUX_SLUBINIT_SCENARIOS — the X op drives the
#      production slub::rcu::synchronize_rcu).
#   5. cmp the two dumps (fail-loud full diff).
#   6. observations.py converts EACH dump into the JSONL the context
#      verifier compares ($FERRINUX_LINUX_OBSERVATIONS /
#      $FERRINUX_RUST_OBSERVATIONS).
#
# Environment (the context.py --verify contract):
#   FERRINUX_ID                 "reclaim" or "irq" (the 15-scenario
#                               corpus carries the M-B.37 `defer`
#                               family — the irq row's differential
#                               proof — beside the 9 reclaim legs)
#   FERRINUX_REFERENCE          the 40-hex pin commit (cross-checked
#                               against the reference tree's HEAD)
#   FERRINUX_REVISION           the revision under verification (log)
#   FERRINUX_LINUX_OBSERVATIONS / FERRINUX_RUST_OBSERVATIONS   JSONL
#                               outputs (default: the scratch dir)
#   FERRINUX_REF_LINUX          reference tree (default
#                               /home/jeremy/ferrinux-ref/linux)
#
# Differential EXPERIMENT using the original as oracle (AGENTS.md);
# test-only tooling, never linked into the kernel build.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../.." && pwd)"
cd "$ROOT"

REF="${FERRINUX_REF_LINUX:-/home/jeremy/ferrinux-ref/linux}"
CORPUS="$HERE/scenarios.txt"
OUT="$(mktemp -d "${TMPDIR:-/tmp}/ferrinux-reclaim.XXXXXXXX")"
trap 'rm -rf "$OUT"' EXIT

if [ -n "${FERRINUX_ID:-}" ] && [ "$FERRINUX_ID" != "reclaim" ] && [ "$FERRINUX_ID" != "irq" ]; then
	echo "FATAL: this harness verifies the 'reclaim' and 'irq' rows (got $FERRINUX_ID)" >&2
	exit 1
fi
if [ -n "${FERRINUX_REFERENCE:-}" ]; then
	REF_HEAD="$(git -C "$REF" rev-parse HEAD)"
	if [ "$REF_HEAD" != "$FERRINUX_REFERENCE" ]; then
		echo "FATAL: reference HEAD $REF_HEAD != FERRINUX_REFERENCE $FERRINUX_REFERENCE" >&2
		exit 1
	fi
fi

echo "== reclaim callback-pressure closure harness =="
echo "id:       ${FERRINUX_ID:-reclaim}"
echo "revision: ${FERRINUX_REVISION:-$(git -C "$ROOT" rev-parse HEAD)}"
echo "reference: $REF ($(git -C "$REF" rev-parse HEAD))"
echo "corpus:   $CORPUS ($(grep -c '^S ' "$CORPUS") scenarios)"
gcc --version | head -1
cargo --version

echo "== 1/4 frozen fragments =="
python3 tools/oracle/slub-init/generate_oracle.py --ref "$REF" --out "$OUT" >/dev/null

echo "== 2/4 oracle compile =="
gcc -std=gnu11 -O2 -Wall -Wno-format -Wno-unused-variable \
	-Wno-unused-but-set-variable -Wno-unused-function \
	-I "$OUT" -c tools/oracle/slub-init/oracle_main.c -o "$OUT/oracle_main.o"
gcc "$OUT/oracle_main.o" -o "$OUT/oracle" -Wl,--gc-sections

echo "== 3/4 run both sides =="
"$OUT/oracle" "$CORPUS" "$OUT/c-dump.txt"
(
	cd "$ROOT/rust"
	FERRINUX_SLUBINIT_SCENARIOS="$CORPUS" \
	FERRINUX_SLUBINIT_DUMP="$OUT/rust-dump.txt" \
		cargo test -q -p slub --test slub_init_oracle_dump
)
echo "-- C dump ($(wc -l < "$OUT/c-dump.txt") lines) --"
cat "$OUT/c-dump.txt"
echo "-- Rust dump ($(wc -l < "$OUT/rust-dump.txt") lines) --"
cat "$OUT/rust-dump.txt"
if ! cmp -s "$OUT/c-dump.txt" "$OUT/rust-dump.txt"; then
	echo "FATAL: C vs Rust dump divergence:" >&2
	diff -u "$OUT/c-dump.txt" "$OUT/rust-dump.txt" >&2 || true
	exit 1
fi
echo "BYTE-IDENTICAL: the pin and the mirror agree on every record"

echo "== 4/4 observations =="
python3 "$HERE/observations.py" "$CORPUS" "$OUT/c-dump.txt" \
	"${FERRINUX_LINUX_OBSERVATIONS:-$OUT/linux-observations.jsonl}"
python3 "$HERE/observations.py" "$CORPUS" "$OUT/rust-dump.txt" \
	"${FERRINUX_RUST_OBSERVATIONS:-$OUT/rust-observations.jsonl}"
echo "== PASS =="
