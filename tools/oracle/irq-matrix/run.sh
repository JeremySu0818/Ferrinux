#!/bin/bash
# F.7b irq_matrix oracle differential runner (kernel/irq/matrix.c).
#
# Pipeline:
#   1. generate_oracle.py cuts the FROZEN kernel/irq/matrix.c (whole
#      file minus #include/tracepoint lines and the trailing
#      CONFIG_GENERIC_IRQ_DEBUGFS debug_show block) out of the pinned
#      reference tree, derives the boot-replay corpus from
#      arch/x86/kernel/idt.c + asm/irq_vectors.h + asm/trapnr.h under
#      the reference .config (system vectors, ISA vector base,
#      FIRST_SYSTEM_VECTOR), and records provenance (hashes, config
#      pins) in out/provenance.json.
#   2. gcc compiles the single-TU harness: oracle_main.c (host shim of
#      the generic bitops/cpumask/percpu/kernel.h surface + the corpus
#      interpreter + the canonical dump) #includes out/matrix_frozen.c
#      verbatim.
#   3. The oracle replays out/corpus.txt (generated boot_scenarios.txt
#      followed by the checked-in static scenarios.txt)
#      -> out/oracle-dump.txt.
#   4. cargo test runs the Rust port over the SAME corpus
#      (FERRINUX_IRQ_MATRIX_DUMP, absolute path — cargo test's CWD is
#      the package dir) -> out/rust-dump.txt.
#   5. Byte-diff. Any mismatch = FAIL (exit 1); dumps + provenance are
#      kept for evidence.
#
# Environment:
#   FERRINUX_REF_LINUX  frozen tree root (default
#                       /home/jeremy/ferrinux-ref/linux)
#   FERRINUX_REF_CONFIG reference .config used for the corpus config
#                       pins (default builds/defconfig-20261217T021654Z)
#
# This is a differential EXPERIMENT using the original as oracle
# (AGENTS.md); the oracle is test-only tooling and never enters the
# kernel build.
set -euo pipefail

HERE="$(cd "$(dirname "$0")" && pwd)"
REF="${FERRINUX_REF_LINUX:-/home/jeremy/ferrinux-ref/linux}"
REF_CONFIG="${FERRINUX_REF_CONFIG:-/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config}"
OUT="${1:-$HERE/out}"
mkdir -p "$OUT"
OUT="$(cd "$OUT" && pwd)"

for src in kernel/irq/matrix.c arch/x86/kernel/idt.c \
           arch/x86/include/asm/irq_vectors.h \
           arch/x86/include/asm/trapnr.h; do
  [ -f "$REF/$src" ] || { echo "FATAL: missing $REF/$src"; exit 1; }
done
[ -f "$REF_CONFIG" ] || { echo "FATAL: missing config $REF_CONFIG"; exit 1; }

echo "== toolchain =="
gcc --version | head -1
cargo --version
python3 --version
echo "reference tree: $REF"
( cd "$REF" && git rev-parse HEAD 2>/dev/null || echo "(no git metadata — tarball tree)" )
echo "reference config: $REF_CONFIG"

echo "== generate frozen matrix + boot corpus =="
python3 "$HERE/generate_oracle.py" --ref "$REF" --config "$REF_CONFIG" \
  --out "$OUT"

echo "== corpus (boot replay + static families) =="
cat "$OUT/boot_scenarios.txt" "$HERE/scenarios.txt" > "$OUT/corpus.txt"
echo "corpus: $(grep -cvE '^\s*(#|$)' "$OUT/corpus.txt") ops"

echo "== compile harness =="
gcc -std=gnu11 -O2 -Wall -Wextra -I "$OUT" \
    -o "$OUT/oracle" "$HERE/oracle_main.c"

echo "== run oracle =="
"$OUT/oracle" "$OUT/corpus.txt" "$OUT/oracle-dump.txt" \
  2> "$OUT/oracle-stderr.txt"
# The corpus deliberately trips upstream's WARN_ON_ONCE reject paths in
# the last family; the warn text (stderr only, never the compared
# dump) must stay EXACTLY the checked-in set — drift in either direction
# (a new trip, or a leg that stopped rejecting) fails the gate. The set
# is the per-line trip multiset of oracle_main.c's WARN_ON_ONCE stderr;
# the Rust port's independent per-site latch is asserted inside the
# oracle_dump test (warn_trips + per-site latches).
echo "oracle stderr ($(wc -l < "$OUT/oracle-stderr.txt") lines):"
sort "$OUT/oracle-stderr.txt" | uniq -c | sed 's/^ *//' > "$OUT/warn-actual.txt"
cat "$OUT/warn-actual.txt"
if ! cmp -s "$HERE/expected-warns.txt" "$OUT/warn-actual.txt"; then
  echo "DIFF-FAIL: oracle warn set drifted from $HERE/expected-warns.txt"
  diff -u "$HERE/expected-warns.txt" "$OUT/warn-actual.txt" || true
  exit 1
fi

echo "== run Rust side =="
(
  cd "$HERE/../../../rust"
  set +e
  FERRINUX_IRQ_MATRIX_CORPUS="$OUT/corpus.txt" \
  FERRINUX_IRQ_MATRIX_DUMP="$OUT/rust-dump.txt" \
    cargo test -q -p irq-matrix --test oracle_dump \
      > "$OUT/rust-test.txt" 2>&1
  status=$?
  grep -E "^running|^test |test result|panicked" "$OUT/rust-test.txt" || true
  # The DumpGuard writes a COMPLETE dump even when a post-replay state
  # assertion (warn-site gates) fails, so the byte diff alone cannot see
  # that: the cargo exit status is part of the contract.
  [ "$status" -eq 0 ] ||
    { echo "DIFF-FAIL: rust oracle_dump test failed (see $OUT/rust-test.txt)"; exit 1; }
)

echo "== repeat determinism check (oracle x8 + rust x8) =="
for rep in 2 3 4 5 6 7 8; do
  # stderr is the gated warn multiset, already asserted on run 1 (it is
  # part of neither dump); kept out of the console for legibility.
  "$OUT/oracle" "$OUT/corpus.txt" "$OUT/oracle-dump-$rep.txt" \
    2> "$OUT/oracle-stderr-$rep.txt"
  (
    cd "$HERE/../../../rust"
    FERRINUX_IRQ_MATRIX_CORPUS="$OUT/corpus.txt" \
    FERRINUX_IRQ_MATRIX_DUMP="$OUT/rust-dump-$rep.txt" \
      cargo test -q -p irq-matrix --test oracle_dump >/dev/null 2>&1
  )
  cmp -s "$OUT/oracle-dump.txt" "$OUT/oracle-dump-$rep.txt" ||
    { echo "DIFF-FAIL: oracle run $rep is not deterministic"; exit 1; }
  cmp -s "$OUT/oracle-stderr.txt" "$OUT/oracle-stderr-$rep.txt" ||
    { echo "DIFF-FAIL: oracle run $rep warn sequence is not deterministic"; exit 1; }
  cmp -s "$OUT/rust-dump.txt" "$OUT/rust-dump-$rep.txt" ||
    { echo "DIFF-FAIL: rust run $rep is not deterministic"; exit 1; }
done

echo "== diff =="
if diff -u "$OUT/oracle-dump.txt" "$OUT/rust-dump.txt" > "$OUT/diff.txt"; then
  echo "DIFF-PASS: $(wc -l < "$OUT/oracle-dump.txt") dump lines identical (x8 repeats)"
else
  echo "DIFF-FAIL: see $OUT/diff.txt"
  head -40 "$OUT/diff.txt"
  exit 1
fi
