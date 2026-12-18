#!/bin/sh
# Full boot-matrix gate (mirrors mb41f 20-check convention).
# Usage: run_matrix.sh <label> [kernel-path]
set -u
LABEL="$1"
REPO=/home/jeremy/ferrinux
KERNEL="${2:-$REPO/dist/ferrinux-mb1-x86_64.bin}"
OUT=/tmp/opencode/matrix-$LABEL
mkdir -p "$OUT/logs"
PASS=0; FAIL=0
declare -A GOLD=( [256]=m256 [512]=m512 [2048]=defconfig [4096]=m4096 )
for MEM in 256 512 2048 4096; do
  sh $REPO/tools/qemu/run_kernel.sh --kernel "$KERNEL" \
     --tag "mxb-$LABEL-reg$MEM" --memory $MEM --timeout 180 \
     --append "console=ttyS0 panic=-1" >/dev/null 2>&1
  REGLOG=$(ls -t /home/jeremy/ferrinux-ref/qemu-logs/mxb-$LABEL-reg$MEM-*.log | head -1)
  cp "$REGLOG" "$OUT/logs/reg-$MEM.log"
  python3 $REPO/tools/tests/compare_boot.py \
     --golden $REPO/tests/golden/reference-${GOLD[$MEM]}-boot.log \
     --replacement "$OUT/logs/reg-$MEM.log" >"$OUT/cmp-reg-$MEM.txt" 2>&1
  RC=$?
  if [ $RC -eq 0 ]; then PASS=$((PASS+1)); else FAIL=$((FAIL+1)); echo "REG-CMP $MEM rc=$RC"; fi

  sh $REPO/tools/qemu/run_kernel.sh --kernel "$KERNEL" \
     --tag "mxb-$LABEL-flag$MEM" --memory $MEM --timeout 180 \
     --append "console=ttyS0 panic=-1 ferrinux.meminfo" >/dev/null 2>&1
  FLAGLOG=$(ls -t /home/jeremy/ferrinux-ref/qemu-logs/mxb-$LABEL-flag$MEM-*.log | head -1)
  cp "$FLAGLOG" "$OUT/logs/flag-$MEM.log"
  for C in check_meminfo check_zonemap check_rcu_window check_cmdline_logbuf; do
    python3 $REPO/tools/tests/$C.py \
       --golden $REPO/tests/golden/reference-${GOLD[$MEM]}-boot.log \
       --replacement "$OUT/logs/flag-$MEM.log" >"$OUT/cmp-flag-$MEM-$C.txt" 2>&1
    RC=$?
    if [ $RC -eq 0 ]; then PASS=$((PASS+1)); else FAIL=$((FAIL+1)); echo "FLAG $MEM $C rc=$RC"; fi
  done
done
echo "MATRIX $LABEL pass=$PASS fail=$FAIL (of 20)"
