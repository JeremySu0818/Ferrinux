#!/bin/bash
# M-B.24 — the offline row closure harness (register row "offline":
# "CPUHP_SLUB_DEAD and slub_cpu_dead. Register lifecycle callbacks and
# exercise __pcs_flush_all_cpu with populated sheaves.").
#
# Pipeline (the backing/smp precedent — the UNMODIFIED frozen
# fragments + the harness main, run over tools/oracle/offline/
# scenarios.txt, byte-diffed against the Rust production mirror driven
# by the SAME corpus):
#   1. generate_oracle.py extracts the frozen slub.c fragments from
#      the REFERENCE tree into a scratch dir (outside the repo) —
#      including the cpu-hotplug family added for this row:
#      __rcu_free_sheaf_prepare, rcu_free_sheaf_nobarn,
#      __pcs_flush_all_cpu, slub_cpu_dead.
#   2. gcc compiles the oracle (oracle_main.c: the pfn-table model,
#      the real locks (smp C1), the CURRENT-cpu percpu identity (smp
#      C2), the CAPTURED cpuhp_setup_state_nocalls registration, the
#      LIVE call_rcu FIFO (never advanced — the recorded deferred
#      callbacks), the conservation checks, and the D/R records: the
#      D record invokes the CAPTURED teardown = the FROZEN
#      slub_cpu_dead; the R record pre-injects the __kfree_rcu_sheaf
#      promotion transition (recorded out-of-slice family).
#   3. The oracle runs the offline corpus -> C dump (Q/V/L/N/S/W
#      state records + the O/D/R/T op echoes).
#   4. cargo test runs the SAME mirror machinery
#      (rust/mm/slub/tests/slub_init_oracle_dump.rs, generic-corpus
#      mode via FERRINUX_SLUBINIT_SCENARIOS) — the D record drives the
#      PRODUCTION slub::flush::slub_cpu_dead (the registration gate
#      armed by the mirror's init chain step 13).
#   5. cmp the two dumps (fail-loud full diff).
#   6. observations.py converts EACH dump into the JSONL the context
#      verifier compares ($FERRINUX_LINUX_OBSERVATIONS /
#      $FERRINUX_RUST_OBSERVATIONS).
#
# The corpus legs: dead-empty (the init pre-allocated empty mains —
# the no-op drain across the registry); dead-populated (main partial +
# FULL spare on the dead cpu — the flush-retain + flush-free legs, the
# drain executing on cpu0 while cpu2's slots drain); rcu-drain (the
# R promotion seed -> the W FIFO handoff); dead-othercpu (per-cpu
# ISOLATION — the populated cpu2 untouched by the cpu1 drain);
# dead-redead (idempotence); walk-order (TWO seeded caches — the W
# FIFO order IS the newest-first registry walk). The lock-discipline
# witnesses (acquires/declines/irq_windows/nesting) ride the oracle's
# stderr per block — the log evidence, never the dump.
#
# Environment (the context.py --verify contract):
#   FERRINUX_ID                 must be "offline"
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
CORPUS="$ROOT/tools/oracle/offline/scenarios.txt"
OUT="$(mktemp -d "${TMPDIR:-/tmp}/ferrinux-offline.XXXXXXXX")"
trap 'rm -rf "$OUT"' EXIT

if [ -n "${FERRINUX_ID:-}" ] && [ "$FERRINUX_ID" != "offline" ]; then
	echo "FATAL: this harness verifies the 'offline' row (got $FERRINUX_ID)" >&2
	exit 1
fi
if [ -n "${FERRINUX_REFERENCE:-}" ]; then
	REF_HEAD="$(git -C "$REF" rev-parse HEAD)"
	if [ "$REF_HEAD" != "$FERRINUX_REFERENCE" ]; then
		echo "FATAL: reference HEAD $REF_HEAD != FERRINUX_REFERENCE $FERRINUX_REFERENCE" >&2
		exit 1
	fi
fi

echo "== offline closure harness =="
echo "id:       ${FERRINUX_ID:-offline}"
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
