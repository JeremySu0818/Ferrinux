#!/bin/sh
# M-B.21c + M-B.26 + M-B.30 + M-B.31 RCU oracle: generate (frozen
# fragments + the four concrete corpora — the legacy enqueue grammar,
# the grace-period grammar, the xarray-under-test end-to-end grammar
# and the per-task reader-state grammar) -> compile the frozen C
# against the harness -> run the
# oracle on ALL corpora -> run the Rust mirror interpreter on each
# (the machine interpreter for the legacy grammars, the xarray one
# for corpus-xa) -> assert determinism (x8 both sides, each corpus)
# -> byte-diff the dumps. The C binary's fail-loud seam checks (exit
# 3) and the Rust interpreter's assert_seams_quiet run inside every
# invocation.
#
# M-B.35 cycle closure: the context-verifier contract (like the
# reclaim/smp/offline runners) — accepts FERRINUX_ID=grace or task
# (corpus-task is the task row's corpus),
# cross-checks FERRINUX_REFERENCE against the reference tree, and
# converts every corpus dump pair through observations.py into the
# JSONL files $FERRINUX_LINUX_OBSERVATIONS / $FERRINUX_RUST_-
# OBSERVATIONS (internal = the per-op O/K/V/P/E/R records, external =
# the consumer-visible O echoes and the task-grammar R rosters).
set -eu

HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$HERE/out"
REF="${FERRINUX_REF:-/home/jeremy/ferrinux-ref/linux}"

if [ -n "${FERRINUX_ID:-}" ] && [ "$FERRINUX_ID" != "grace" ] \
	&& [ "$FERRINUX_ID" != "task" ]; then
	echo "FATAL: this harness verifies the 'grace'/'task' rows (got $FERRINUX_ID)" >&2
	exit 1
fi
if [ -n "${FERRINUX_REFERENCE:-}" ]; then
	REF_HEAD="$(git -C "$REF" rev-parse HEAD)"
	if [ "$REF_HEAD" != "$FERRINUX_REFERENCE" ]; then
		echo "FATAL: reference HEAD $REF_HEAD != FERRINUX_REFERENCE $FERRINUX_REFERENCE" >&2
		exit 1
	fi
fi
CONFIG="${FERRINUX_CONFIG:-/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config}"
RUST_DIR="$(cd "$HERE/../../../rust" && pwd)"

mkdir -p "$OUT"
rm -f "$OUT"/*.h "$OUT"/*.txt "$OUT"/*.json "$OUT"/oracle_bin 2>/dev/null || true

echo "== generate (frozen fragments + corpora from the pinned tree) =="
python3 "$HERE/generate_oracle.py" --ref "$REF" --config "$CONFIG" \
	--out "$OUT"

echo "== compile (frozen fragments + harness) =="
# CONFIG_XARRAY_MULTI matches the pinned defconfig (the xarray
# fragments under corpus-xa branch on it; the legacy corpora never
# read the multi-slot legs, so the flag is inert for them — the
# M-B.30 legacy byte-identity check proves it).
# CONFIG_PREEMPT_RCU=1 + CONFIG_PREEMPT_COUNT=y are the pinned
# config (M-B.32: report_unblock_qs_rnp's WARN guard needs the
# former; the latter selects rcu_core's live deferred-QS leg —
# the M-B.32 four-corpus byte-identity check proves the legacy
# grammars observe the same either way).
gcc -std=gnu11 -O1 -g -Wall \
	-DCONFIG_XARRAY_MULTI=1 -DCONFIG_PREEMPT_RCU=1 \
	-DCONFIG_PREEMPT_COUNT=1 \
	-o "$OUT/oracle_bin" -I "$OUT" "$HERE/oracle_main.c" \
	2> "$OUT/gcc-warnings.txt"
if [ -s "$OUT/gcc-warnings.txt" ]; then
	echo "NOTE: gcc warnings (recorded in gcc-warnings.txt):"
	cat "$OUT/gcc-warnings.txt"
fi

# corpus-xa (M-B.30, G-4d(i)) mirrors through the xarray-under-test
# interpreter (rust/kernel/rcu/tests/oracle_dump_xa.rs), corpus-task
# (M-B.31) through the reader-state one (oracle_dump_task.rs); the
# legacy grammars keep the machine interpreter.
echo "id:       ${FERRINUX_ID:-grace}"
echo "revision: ${FERRINUX_REVISION:-$(git -C "$HERE/../../.." rev-parse HEAD)}"
OBS_L="${FERRINUX_LINUX_OBSERVATIONS:-$OUT/linux-observations.jsonl}"
OBS_R="${FERRINUX_RUST_OBSERVATIONS:-$OUT/rust-observations.jsonl}"
: > "$OBS_L"
: > "$OBS_R"
for CORPUS in corpus corpus-gp corpus-xa corpus-task; do
	case "$CORPUS" in
	corpus-xa) RUST_TEST=oracle_dump_xa ;;
	corpus-task) RUST_TEST=oracle_dump_task ;;
	*) RUST_TEST=oracle_dump ;;
	esac
	echo "== $CORPUS: run oracle =="
	"$OUT/oracle_bin" "$OUT/$CORPUS.txt" > "$OUT/oracle-dump.txt"

	echo "== $CORPUS: run Rust side =="
	( cd "$RUST_DIR" && FERRINUX_RCU_CORPUS="$OUT/$CORPUS.txt" \
		FERRINUX_RCU_DUMP="$OUT/rust-dump.txt" \
		cargo test -q -p rcu --test "$RUST_TEST" )

	echo "== $CORPUS: repeat determinism check (oracle x8 + rust x8) =="
	for rep in 2 3 4 5 6 7 8; do
		"$OUT/oracle_bin" "$OUT/$CORPUS.txt" \
			> "$OUT/oracle-dump-$rep.txt"
		if ! cmp -s "$OUT/oracle-dump.txt" "$OUT/oracle-dump-$rep.txt"; then
			echo "FATAL: $CORPUS oracle dump not deterministic (repeat $rep)"
			exit 4
		fi
		( cd "$RUST_DIR" && FERRINUX_RCU_CORPUS="$OUT/$CORPUS.txt" \
			FERRINUX_RCU_DUMP="$OUT/rust-dump-$rep.txt" \
			cargo test -q -p rcu --test "$RUST_TEST" )
		if ! cmp -s "$OUT/rust-dump.txt" "$OUT/rust-dump-$rep.txt"; then
			echo "FATAL: $CORPUS rust dump not deterministic (repeat $rep)"
			exit 4
		fi
	done

	echo "== $CORPUS: diff =="
	LINES=$(wc -l < "$OUT/oracle-dump.txt")
	if diff -u "$OUT/oracle-dump.txt" "$OUT/rust-dump.txt" \
		> "$OUT/diff-$CORPUS.txt"; then
		echo "DIFF-PASS[$CORPUS]: $LINES dump lines identical (x8 repeats)"
	else
		echo "DIFF-FAIL[$CORPUS] — see $OUT/diff-$CORPUS.txt"
		exit 1
	fi

	echo "== $CORPUS: observations =="
	python3 "$HERE/observations.py" "$CORPUS" "$OUT/$CORPUS.txt" \
		"$OUT/oracle-dump.txt" "$OBS_L"
	python3 "$HERE/observations.py" "$CORPUS" "$OUT/$CORPUS.txt" \
		"$OUT/rust-dump.txt" "$OBS_R"
done
echo "== PASS =="
