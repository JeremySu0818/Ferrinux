#!/bin/sh
# M-B.21c + M-B.26 RCU oracle: generate (frozen fragments + the two
# concrete corpora — the legacy enqueue grammar and the grace-period
# grammar) -> compile the frozen C against the harness -> run the
# oracle on BOTH corpora -> run the Rust mirror interpreter on both ->
# assert determinism (x8 both sides, both corpora) -> byte-diff the
# dumps. The C binary's fail-loud seam checks (exit 3) and the Rust
# interpreter's assert_seams_quiet run inside every invocation.
set -eu

HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$HERE/out"
REF="${FERRINUX_REF:-/home/jeremy/ferrinux-ref/linux}"
CONFIG="${FERRINUX_CONFIG:-/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config}"
RUST_DIR="$(cd "$HERE/../../../rust" && pwd)"

mkdir -p "$OUT"
rm -f "$OUT"/*.h "$OUT"/*.txt "$OUT"/*.json "$OUT"/oracle_bin 2>/dev/null || true

echo "== generate (frozen fragments + corpora from the pinned tree) =="
python3 "$HERE/generate_oracle.py" --ref "$REF" --config "$CONFIG" \
	--out "$OUT"

echo "== compile (frozen fragments + harness) =="
gcc -std=gnu11 -O1 -g -Wall -o "$OUT/oracle_bin" \
	-I "$OUT" "$HERE/oracle_main.c" 2> "$OUT/gcc-warnings.txt"
if [ -s "$OUT/gcc-warnings.txt" ]; then
	echo "NOTE: gcc warnings (recorded in gcc-warnings.txt):"
	cat "$OUT/gcc-warnings.txt"
fi

for CORPUS in corpus corpus-gp; do
	echo "== $CORPUS: run oracle =="
	"$OUT/oracle_bin" "$OUT/$CORPUS.txt" > "$OUT/oracle-dump.txt"

	echo "== $CORPUS: run Rust side =="
	( cd "$RUST_DIR" && FERRINUX_RCU_CORPUS="$OUT/$CORPUS.txt" \
		FERRINUX_RCU_DUMP="$OUT/rust-dump.txt" \
		cargo test -q -p rcu --test oracle_dump )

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
			cargo test -q -p rcu --test oracle_dump )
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
done
