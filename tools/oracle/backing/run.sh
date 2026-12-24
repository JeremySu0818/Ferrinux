#!/bin/bash
# M-B.22 B5 — the BACKING row closure harness (register row "backing":
# "Verify mapping, fallback and release under pressure").
#
# Pipeline (the slub-init oracle precedent — the UNMODIFIED frozen
# fragments + the harness main, run over tools/oracle/backing/
# scenarios.txt, byte-diffed against the Rust production mirror driven
# by the SAME corpus):
#   1. generate_oracle.py extracts the frozen slub.c/buddy fragments
#      from the REFERENCE tree into a scratch dir (outside the repo).
#   2. gcc compiles the oracle (oracle_main.c: the pfn-table model,
#      the FIFO buddy stub with the B5 head-inserting free return, the
#      conservation checks, the E expected-NULL op).
#   3. The oracle runs the backing corpus -> C dump.
#   4. cargo test runs the SAME mirror machinery
#      (rust/mm/slub/tests/slub_init_oracle_dump.rs, generic-corpus
#      mode via FERRINUX_SLUBINIT_SCENARIOS) -> Rust dump.
#   5. cmp the two dumps (fail-loud full diff).
#   6. observations.py converts EACH dump into the JSONL the context
#      verifier compares ($FERRINUX_LINUX_OBSERVATIONS /
#      $FERRINUX_RUST_OBSERVATIONS).
#
# Environment (the context.py --verify contract):
#   FERRINUX_ID                 must be "backing"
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
CORPUS="$ROOT/tools/oracle/backing/scenarios.txt"
OUT="$(mktemp -d "${TMPDIR:-/tmp}/ferrinux-backing.XXXXXXXX")"
trap 'rm -rf "$OUT"' EXIT

if [ -n "${FERRINUX_ID:-}" ] && [ "$FERRINUX_ID" != "backing" ]; then
	echo "FATAL: this harness verifies the 'backing' row (got $FERRINUX_ID)" >&2
	exit 1
fi
if [ -n "${FERRINUX_REFERENCE:-}" ]; then
	REF_HEAD="$(git -C "$REF" rev-parse HEAD)"
	if [ "$REF_HEAD" != "$FERRINUX_REFERENCE" ]; then
		echo "FATAL: reference HEAD $REF_HEAD != FERRINUX_REFERENCE $FERRINUX_REFERENCE" >&2
		exit 1
	fi
fi

echo "== backing closure harness =="
echo "id:       ${FERRINUX_ID:-backing}"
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
python3 tools/oracle/backing/observations.py "$CORPUS" "$OUT/c-dump.txt" \
	"${FERRINUX_LINUX_OBSERVATIONS:-$OUT/linux-observations.jsonl}"
python3 tools/oracle/backing/observations.py "$CORPUS" "$OUT/rust-dump.txt" \
	"${FERRINUX_RUST_OBSERVATIONS:-$OUT/rust-observations.jsonl}"
echo "== PASS =="
