#!/bin/sh
# M-B.21d xarray mutation-slice oracle: generate (frozen fragments +
# the concrete corpus) -> compile the frozen C against the harness ->
# run the oracle -> run the Rust mirror interpreter -> assert
# determinism (x8 both sides) -> byte-diff the dumps.
set -eu

HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$HERE/out"
REF="${FERRINUX_REF:-/home/jeremy/ferrinux-ref/linux}"
CONFIG="${FERRINUX_CONFIG:-/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config}"
RUST_DIR="$(cd "$HERE/../../../rust" && pwd)"

mkdir -p "$OUT"
rm -f "$OUT"/*.h "$OUT"/*.txt "$OUT"/*.json "$OUT"/oracle_bin 2>/dev/null || true

echo "== generate (frozen fragments + corpus from the pinned tree) =="
python3 "$HERE/generate_oracle.py" --ref "$REF" --config "$CONFIG" \
	--out "$OUT"

echo "== compile (frozen fragments + harness) =="
gcc -std=gnu11 -O1 -g -Wall -DCONFIG_XARRAY_MULTI=1 \
	-o "$OUT/oracle_bin" -I "$OUT" "$HERE/oracle_main.c" \
	2> "$OUT/gcc-warnings.txt"
if [ -s "$OUT/gcc-warnings.txt" ]; then
	echo "NOTE: gcc warnings (recorded in gcc-warnings.txt):"
	cat "$OUT/gcc-warnings.txt"
fi

echo "== run oracle =="
"$OUT/oracle_bin" "$OUT/corpus.txt" > "$OUT/oracle-dump.txt"

echo "== run Rust side =="
( cd "$RUST_DIR" && FERRINUX_XARRAY_CORPUS="$OUT/corpus.txt" \
	FERRINUX_XARRAY_DUMP="$OUT/rust-dump.txt" \
	cargo test -q -p xarray --test oracle_dump )

echo "== repeat determinism check (oracle x8 + rust x8) =="
for rep in 2 3 4 5 6 7 8; do
	"$OUT/oracle_bin" "$OUT/corpus.txt" > "$OUT/oracle-dump-$rep.txt"
	if ! cmp -s "$OUT/oracle-dump.txt" "$OUT/oracle-dump-$rep.txt"; then
		echo "FATAL: oracle dump not deterministic (repeat $rep)"
		exit 4
	fi
	( cd "$RUST_DIR" && FERRINUX_XARRAY_CORPUS="$OUT/corpus.txt" \
		FERRINUX_XARRAY_DUMP="$OUT/rust-dump-$rep.txt" \
		cargo test -q -p xarray --test oracle_dump )
	if ! cmp -s "$OUT/rust-dump.txt" "$OUT/rust-dump-$rep.txt"; then
		echo "FATAL: rust dump not deterministic (repeat $rep)"
		exit 4
	fi
done

echo "== diff =="
if diff -u "$OUT/oracle-dump.txt" "$OUT/rust-dump.txt" > "$OUT/diff.txt"; then
	echo "DIFF-PASS: $(wc -l < "$OUT/oracle-dump.txt") dump lines identical (x8 repeats)"
else
	echo "DIFF-FAIL — see $OUT/diff.txt"
	exit 1
fi
