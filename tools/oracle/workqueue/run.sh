#!/bin/bash
# The workers-row closure harness (register row "workers": "kernel/
# workqueue and delayed_vfree_work. Demonstrate queued per-CPU
# execution, cancellation and completion before teardown.").
#
# Pipeline (the offline/spinlock precedent — the UNMODIFIED frozen
# fragments + the harness main, run over tools/oracle/workqueue/
# scenarios.txt, byte-diffed against the Rust production mirror
# driven by the SAME corpus):
#   1. generate_oracle.py extracts the frozen fragments (the
#      workqueue core, the llist/list/hashtable headers, the
#      vfree_deferred family) from the REFERENCE tree into a scratch
#      dir (outside the repo), asserting the config pins
#      (LOCKDEP=0 SMP=1 PREEMPT_RT=0 DEBUG_OBJECTS=0 DEBUG_LIST=0
#      SYSFS=1 NUMA=1 NR_CPUS=64) against the reference .config.
#   2. gcc compiles the oracle (oracle_main.c: the environment model
#      — atomics via GCC builtins, locks/irqs as no-ops (the corpus
#      is single-threaded), NO threads: harness_worker_run
#      reproduces worker_thread's bookkeeping with the
#      manage_workers spawn leg recorded-and-suppressed (the
#      scheduler slice, the shared recorded reduction); the boot
#      model, the wait_for_completion driver-rendezvous and the
#      harness vfree release table (the pin's reduced legs)).
#   3. The oracle runs the corpus -> C dump (O/D/Q/P/S/R/B records).
#   4. cargo test runs the SAME corpus through the PRODUCTION
#      mirrors — workqueue::WorkqueueState (the substrate) +
#      vmalloc::vfree::VfreeDeferredState (the consumer) — via
#      rust/mm/vmalloc/tests/workqueue_oracle_dump.rs.
#   5. cmp the two dumps (fail-loud full diff). Addresses never
#      appear: works/areas/chain works symbolize and the work_data
#      pwq pointer is symbolized to its pwq index on both sides.
#   6. observations.py converts EACH dump into the JSONL the context
#      verifier compares ($FERRINUX_LINUX_OBSERVATIONS /
#      $FERRINUX_RUST_OBSERVATIONS) — the row-specific O/D/Q/P/S/R/B
#      converter alongside run.sh.
#
# Environment (the context.py --verify contract):
#   FERRINUX_ID                 must be "workers"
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
CORPUS="$ROOT/tools/oracle/workqueue/scenarios.txt"
OUT="$(mktemp -d "${TMPDIR:-/tmp}/ferrinux-workqueue.XXXXXXXX")"
trap 'rm -rf "$OUT"' EXIT

if [ -n "${FERRINUX_ID:-}" ] && [ "$FERRINUX_ID" != "workers" ]; then
	echo "FATAL: this harness verifies the 'workers' row (got $FERRINUX_ID)" >&2
	exit 1
fi
if [ -n "${FERRINUX_REFERENCE:-}" ]; then
	REF_HEAD="$(git -C "$REF" rev-parse HEAD)"
	if [ "$REF_HEAD" != "$FERRINUX_REFERENCE" ]; then
		echo "FATAL: reference HEAD $REF_HEAD != FERRINUX_REFERENCE $FERRINUX_REFERENCE" >&2
		exit 1
	fi
fi

echo "== workers closure harness =="
echo "id:       ${FERRINUX_ID:-workers}"
echo "revision: ${FERRINUX_REVISION:-$(git -C "$ROOT" rev-parse HEAD)}"
echo "reference: $REF ($(git -C "$REF" rev-parse HEAD))"
echo "corpus:   $CORPUS ($(grep -c '^S ' "$CORPUS") scenarios)"
gcc --version | head -1
cargo --version

echo "== 1/4 frozen fragments =="
python3 tools/oracle/workqueue/generate_oracle.py --ref "$REF" --out "$OUT" >/dev/null

echo "== 2/4 oracle compile =="
gcc -std=gnu11 -O0 -g -Wall -Wno-format -Wno-unused-variable \
	-Wno-unused-but-set-variable -Wno-unused-function \
	-Wno-unused-parameter -fms-extensions \
	-I "$OUT" -c tools/oracle/workqueue/oracle_main.c -o "$OUT/oracle_main.o"
gcc "$OUT/oracle_main.o" -o "$OUT/oracle"

echo "== 3/4 run both sides =="
"$OUT/oracle" "$CORPUS" "$OUT/c-dump.txt" 2>"$OUT/oracle-stderr.log"
(
	cd "$ROOT/rust"
	FERRINUX_WORKQUEUE_SCENARIOS="$CORPUS" \
	FERRINUX_WORKQUEUE_DUMP="$OUT/rust-dump.txt" \
		cargo test -q -p vmalloc --test workqueue_oracle_dump
)
if ! cmp -s "$OUT/c-dump.txt" "$OUT/rust-dump.txt"; then
	echo "FATAL: C vs Rust dump divergence:" >&2
	diff -u "$OUT/c-dump.txt" "$OUT/rust-dump.txt" | head -80 >&2 || true
	exit 1
fi
echo "BYTE-IDENTICAL: the pin and the mirror agree on every record"

echo "== 4/4 observations =="
python3 tools/oracle/workqueue/observations.py "$CORPUS" "$OUT/c-dump.txt" \
	"${FERRINUX_LINUX_OBSERVATIONS:-$OUT/linux-observations.jsonl}"
python3 tools/oracle/workqueue/observations.py "$CORPUS" "$OUT/rust-dump.txt" \
	"${FERRINUX_RUST_OBSERVATIONS:-$OUT/rust-observations.jsonl}"
echo "== PASS =="
