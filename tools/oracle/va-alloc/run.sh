#!/bin/sh
# M-B.22e va-alloc C-oracle differential runner (the xarray pattern).
#
# Pipeline: generate (frozen fragments + provenance from the pinned
# tree) -> gen_corpus (scenarios + seeded fuzz) -> compile the frozen
# C against the harness -> run the oracle (determinism x8) -> run the
# Rust VmapAlloc interpreter over the SAME corpus (determinism x8) ->
# byte-diff. Any mismatch = FAIL (exit 1).
#
# Environment:
#   FERRINUX_REF_LINUX  frozen tree root (default
#                       /home/jeremy/ferrinux-ref/linux)
#
# The oracle is TEST-ONLY tooling; nothing here enters the kernel
# build (AGENTS.md implementation constraints).
set -eu

HERE="$(cd "$(dirname "$0")" && pwd)"
OUT="$HERE/out"
REF="${FERRINUX_REF_LINUX:-/home/jeremy/ferrinux-ref/linux}"
RUST_DIR="$(cd "$HERE/../../../rust" && pwd)"

# Shared constants (oracle_main.c ORACLE_* / the Rust test / the corpus
# generator): VMALLOC window 256MiB at 0x10000000.
VMALLOC_START=0x10000000
VMALLOC_END=0x20000000

mkdir -p "$OUT"
rm -f "$OUT"/*.c "$OUT"/*.txt "$OUT"/*.json "$OUT"/oracle_bin 2>/dev/null || true
# (the include wrapper keeps oracle_generated.c out of the TU name
# collision with oracle_main.c's #include)

echo "== generate (frozen fragments + provenance from the pinned tree) =="
python3 "$HERE/generate_oracle.py" --ref "$REF" --out "$OUT" | tail -3

echo "== corpus (hand scenarios + seeded fuzz) =="
python3 "$HERE/gen_corpus.py" --out "$OUT/corpus.txt" | tail -1

echo "== compile (frozen fragments + harness) =="
gcc -std=gnu11 -O1 -g -Wall -Wno-unused-parameter \
	-DVMALLOC_START="$VMALLOC_START" -DVMALLOC_END="$VMALLOC_END" \
	-o "$OUT/oracle_bin" -I "$OUT" "$HERE/oracle_main.c" \
	2> "$OUT/gcc-warnings.txt"
if [ -s "$OUT/gcc-warnings.txt" ]; then
	echo "NOTE: gcc warnings (recorded in gcc-warnings.txt):"
	cat "$OUT/gcc-warnings.txt"
fi

echo "== run oracle (x8 determinism) =="
"$OUT/oracle_bin" "$OUT/corpus.txt" > "$OUT/oracle-dump.txt"
for i in 2 3 4 5 6 7 8; do
	"$OUT/oracle_bin" "$OUT/corpus.txt" > "$OUT/oracle-dump-$i.txt"
	cmp "$OUT/oracle-dump.txt" "$OUT/oracle-dump-$i.txt" > /dev/null || {
		echo "FAIL: oracle nondeterministic at run $i"
		exit 1
	}
	rm -f "$OUT/oracle-dump-$i.txt"
done
echo "oracle determinism: 8/8 identical"

echo "== run Rust (x8 determinism) =="
for i in 1 2 3 4 5 6 7 8; do
	( cd "$RUST_DIR" && FERRINUX_VA2_CORPUS="$OUT/corpus.txt" \
	  FERRINUX_VA2_DUMP="$OUT/rust-dump.txt" \
	  cargo test -q -p vmalloc --test va_alloc_oracle > /dev/null )
	cp "$OUT/rust-dump.txt" "$OUT/rust-dump-$i.txt"
	cmp "$OUT/rust-dump.txt" "$OUT/rust-dump-$i.txt" > /dev/null || {
		echo "FAIL: Rust nondeterministic at run $i"
		exit 1
	}
	rm -f "$OUT/rust-dump-$i.txt"
done
echo "Rust determinism: 8/8 identical"

echo "== byte-diff =="
if diff -u "$OUT/oracle-dump.txt" "$OUT/rust-dump.txt" > "$OUT/diff.txt"; then
	LINES=$(wc -l < "$OUT/oracle-dump.txt")
	echo "DIFF-PASS: $LINES dump lines byte-identical"
	exit 0
else
	echo "FAIL: dump mismatch (first hunks):"
	head -60 "$OUT/diff.txt"
	exit 1
fi
