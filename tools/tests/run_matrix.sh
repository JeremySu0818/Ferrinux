#!/bin/sh
# Full boot-matrix gate (mirrors mb41f 20-check convention).
#
# Usage: run_matrix.sh <label> [kernel-path]
#
# Boot-flake policy (F.6d era, documented 2026-12-19): the quick-PIT
# TSC calibration is a MEASUREMENT with the frozen C quality gates
# (arch/x86/kernel/tsc.c:596-606 — the first MSB window's d1 is
# permanently in the 500 ppm gate, so one host preemption during that
# spin dooms the loop). The golden C kernel flakes equally on this
# runner (measured 2026-12-19: 5-6 of 10 reference boots print
# "Fast TSC calibration failed" / take the HPET-ref calibration; the
# pinned goldens are PIT-success captures). The payload mirrors the C
# outcome via the B-F6B-1 `pit-fail` sentinel (fail-loud, by design).
# So: a payload boot ending in `pit-fail` is a PLATFORM FLAKE, retried
# up to MAX_ATTEMPTS times (every attempt's raw log preserved under
# logs/attempts/, ledger in attempts.txt). ANY other sentinel is a
# genuine out-of-model condition — NO retry, the matrix fails loudly.
# (Pre-F.6d matrices ran the same code path without this retry and
# were green 64/64 boots; host conditions drift, the retry makes the
# gate reproducible without weakening any comparison.)
set -u
LABEL="$1"
REPO=/home/jeremy/ferrinux
KERNEL="${2:-$REPO/dist/ferrinux-mb1-x86_64.bin}"
OUT=/tmp/opencode/matrix-$LABEL
MAX_ATTEMPTS=5
mkdir -p /tmp/opencode || exit 1
mkdir "$OUT" "$OUT/logs" "$OUT/logs/attempts" || exit 1
BOOT_FAIL=0
: > "$OUT/attempts.txt"
PASS=0; FAIL=0
declare -A GOLD=( [256]=m256 [512]=m512 [2048]=defconfig [4096]=m4096 )

# boot_model <tag-name> <mem> <append> -> path of the reached-model
# log in $OUT/logs, or empty if all attempts flaked.
boot_model() {
    local name="$1" mem="$2" append="$3" attempt log receipt rc tries=0
    for attempt in $(seq 1 "$MAX_ATTEMPTS"); do
        tries=$attempt
        receipt="$OUT/logs/attempts/$name.try$attempt.runner"
        sh "$REPO/tools/qemu/run_kernel.sh" --kernel "$KERNEL" \
           --tag "mxb-$LABEL-$name" --memory "$mem" --timeout 180 \
           --append "$append" >"$receipt" 2>&1
        rc=$?
        log=$(sed -n 's/^\[run_kernel\] log: *//p' "$receipt")
        if [ ! -f "$log" ]; then
            echo "$name attempts=$tries final=missing-log rc=$rc" >> "$OUT/attempts.txt"
            return 1
        fi
        if grep -q "FERRINUX-PANIC-MODEL: tsc era pit-fail" "$log"; then
            cp "$log" "$OUT/logs/attempts/$name.try$attempt.log"
            continue
        fi
        # Hardening (2026-12-19, f8b-probe lesson): "not pit-fail" is
        # NOT proof the boot reached the model end — the boot-stack
        # overflow HUNG four flag boots and this ledger still labelled
        # them reached-model (only the cmp verdicts caught it).
        # Require the end-of-boot sentinel; a missing one is a
        # hang/truncation (NEVER a flake — no retry, the log is
        # returned so the cmp checkers fail loudly on the truncated
        # stream). Strengthening only: every legitimate model boot in
        # this era ends with the init's own completion marker (the
        # kernel-side FERRINUX-MB5A line was replaced by the real
        # ring-3 /init in db25720; the marker string matches the
        # run_kernel.sh default).
        if ! grep -q "FERRINUX-INIT: done, requesting orderly shutdown" "$log"; then
            cp "$log" "$OUT/logs/attempts/$name.try$attempt.log"
            echo "$name attempts=$tries final=no-completion-sentinel" >> "$OUT/attempts.txt"
            echo "$log"
            return 1
        fi
        if [ "$rc" -ne 0 ]; then
            echo "$name attempts=$tries final=runner-failed rc=$rc" >> "$OUT/attempts.txt"
            echo "$log"
            return 1
        fi
        echo "$name attempts=$tries final=reached-model" >> "$OUT/attempts.txt"
        echo "$log"
        return 0
    done
    echo "$name attempts=$tries final=pit-flake-exhausted" >> "$OUT/attempts.txt"
    echo ""
    return 1
}

for MEM in 256 512 2048 4096; do
  LOG=$(boot_model "reg$MEM" "$MEM" "console=ttyS0 panic=-1") || BOOT_FAIL=1
  if [ -n "$LOG" ]; then cp "$LOG" "$OUT/logs/reg-$MEM.log"; fi
  python3 "$REPO/tools/tests/compare_boot.py" \
     --golden "$REPO/tests/golden/reference-${GOLD[$MEM]}-boot.log" \
     --replacement "$OUT/logs/reg-$MEM.log" >"$OUT/cmp-reg-$MEM.txt" 2>&1
  RC=$?
  if [ $RC -eq 0 ]; then PASS=$((PASS+1)); else FAIL=$((FAIL+1)); echo "REG-CMP $MEM rc=$RC"; fi

  LOG=$(boot_model "flag$MEM" "$MEM" "console=ttyS0 panic=-1 ferrinux.meminfo") || BOOT_FAIL=1
  if [ -n "$LOG" ]; then cp "$LOG" "$OUT/logs/flag-$MEM.log"; fi
  for C in check_meminfo check_zonemap check_rcu_window check_cmdline_logbuf; do
    python3 "$REPO/tools/tests/$C.py" \
       --golden "$REPO/tests/golden/reference-${GOLD[$MEM]}-boot.log" \
       --replacement "$OUT/logs/flag-$MEM.log" >"$OUT/cmp-flag-$MEM-$C.txt" 2>&1
    RC=$?
    if [ $RC -eq 0 ]; then PASS=$((PASS+1)); else FAIL=$((FAIL+1)); echo "FLAG $MEM $C rc=$RC"; fi
  done
done
echo "MATRIX $LABEL pass=$PASS fail=$FAIL (of 20)"
cat "$OUT/attempts.txt"
[[ $BOOT_FAIL == 0 && $PASS == 20 && $FAIL == 0 ]]
