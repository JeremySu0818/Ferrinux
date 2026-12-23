#!/bin/sh
# Generic QEMU boot/run harness for differential testing.
#
# Boots a kernel image (reference C build OR Ferrinux Rust build) with the
# shared initramfs under FIXED conditions, captures serial output, and maps
# the QEMU exit code to a harness verdict.
#
# Usage:
#   run_kernel.sh --kernel <path> [--initramfs <path>] [--tag <name>]
#                 [--timeout <sec>] [--memory <MiB>] [--smp <n>]
#                 [--cpu <model>] [--machine <type>] [--append <cmdline>]
#                 [--marker <string>] [--extra-qemu <args...>]
#
# --marker: completion marker string that must appear in the log for the
#   RAN-TO-END verdict (default: the initramfs fixture's marker; kernel-level
#   tests pass their own, e.g. "FERRINUX-MB1: done")
#
# Defaults (fixed for reproducibility — change only via explicit flags):
#   machine q35, cpu qemu64, memory 2048, smp 4, timeout 180s
#   append: "console=ttyS0 panic=-1 quiet"
#   devices: isa-debug-exit at 0x501 (guest orderly-shutdown exit code 99)
#
# Exit codes (harness verdict):
#   0   guest requested orderly shutdown (qemu exit 99 = (0x31<<1)|1 from
#       isa-debug-exit value 0x31; mapping empirically verified) -> RAN-TO-END
#   1   harness usage/environment error
#   2   qemu failed to start
#   3   guest timeout
#   4   guest exited abnormally (qemu exit != 99, or completion marker absent)
#
# Serial log: /home/jeremy/ferrinux-ref/qemu-logs/<tag>-<stamp>.log
set -eu

KERNEL=""
INITRAMFS="${FERRINUX_INITRAMFS:-/home/jeremy/ferrinux-ref/initramfs-test.cpio.gz}"
TAG="run"
TIMEOUT=180
MEM=2048
SMP=4
CPU="qemu64"
MACHINE="q35"
APPEND="console=ttyS0 panic=-1 quiet"
MARKER="FERRINUX-INIT: done, requesting orderly shutdown"
LOGDIR="${FERRINUX_QEMU_LOGS:-/home/jeremy/ferrinux-ref/qemu-logs}"
# The QEMU binary (boot-environment pin, 2026-12-24): the goldens
# capture the QEMU 11.1.4 ATAPI IDENTIFY identity; 11.2.0 changed
# words 80/93, flipping ata_id_is_sata -> ata_dev_knobble, so the
# portprobe model guard correctly fail-louds (docs/evidence/
# qemu-atapi-identify-drift/). Set FERRINUX_QEMU to the pinned
# binary (e.g. /home/jeremy/ferrinux-ref/qemu-11.1.4/usr/bin/
# qemu-system-x86_64, extracted from the pacman cache — the host
# package stays untouched) for any gate run.
QEMU="${FERRINUX_QEMU:-qemu-system-x86_64}"
EXTRA=""

while [ $# -gt 0 ]; do
    case "$1" in
        --kernel) KERNEL="$2"; shift 2 ;;
        --initramfs) INITRAMFS="$2"; shift 2 ;;
        --tag) TAG="$2"; shift 2 ;;
        --timeout) TIMEOUT="$2"; shift 2 ;;
        --memory) MEM="$2"; shift 2 ;;
        --smp) SMP="$2"; shift 2 ;;
        --cpu) CPU="$2"; shift 2 ;;
        --machine) MACHINE="$2"; shift 2 ;;
        --append) APPEND="$2"; shift 2 ;;
        --marker) MARKER="$2"; shift 2 ;;
        --extra-qemu) shift; EXTRA="$*" ; break ;;
        *) echo "unknown arg: $1" >&2; exit 1 ;;
    esac
done

[ -n "$KERNEL" ] || { echo "error: --kernel required" >&2; exit 1; }
[ -f "$KERNEL" ] || { echo "error: kernel not found: $KERNEL" >&2; exit 1; }
[ -f "$INITRAMFS" ] || { echo "error: initramfs not found: $INITRAMFS (build with tools/tests/initramfs/build_initramfs.sh)" >&2; exit 1; }
command -v "$QEMU" >/dev/null || { echo "error: qemu binary missing: $QEMU" >&2; exit 1; }

mkdir -p "$LOGDIR"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
LOG="$LOGDIR/${TAG}-${STAMP}.log"

echo "[run_kernel] kernel:    $KERNEL"
echo "[run_kernel] initramfs: $INITRAMFS"
echo "[run_kernel] log:       $LOG"

set +e
timeout --signal=TERM "$TIMEOUT" "$QEMU" \
    -machine "$MACHINE" \
    -cpu "$CPU" \
    -m "$MEM" \
    -smp "$SMP" \
    -kernel "$KERNEL" \
    -initrd "$INITRAMFS" \
    -append "$APPEND" \
    -device isa-debug-exit,iobase=0x501,iosize=0x04 \
    -nographic \
    -no-reboot \
    $EXTRA \
    > "$LOG" 2>&1
QRC=$?
set -e

# Record conditions alongside the log (reproducibility)
{
    echo "# qemu: $("$QEMU" --version | head -1)"
    echo "# kernel: $KERNEL ($(sha256sum "$KERNEL" | cut -d' ' -f1))"
    echo "# initramfs: $INITRAMFS"
    echo "# machine=$MACHINE cpu=$CPU mem=${MEM}M smp=$SMP"
    echo "# append: $APPEND"
    echo "# marker: $MARKER"
    echo "# extra: $EXTRA"
    echo "# qemu_exit=$QRC timeout=${TIMEOUT}s"
    echo "# date_utc: $(date -u -Is)"
} > "$LOG.meta"

case "$QRC" in
    0)
        if grep -qF "$MARKER" "$LOG"; then
            echo "[run_kernel] VERDICT: RAN-TO-END (guest orderly shutdown)"
            exit 0
        fi
        echo "[run_kernel] VERDICT: AMBIGUOUS (qemu exit 0 without completion marker)"
        exit 4
        ;;
    99)
        if grep -qF "$MARKER" "$LOG"; then
            echo "[run_kernel] VERDICT: RAN-TO-END (isa-debug-exit)"
            exit 0
        fi
        echo "[run_kernel] VERDICT: AMBIGUOUS (qemu exit 99 without completion marker)"
        exit 4
        ;;
    124)
        echo "[run_kernel] VERDICT: TIMEOUT after ${TIMEOUT}s"
        exit 3
        ;;
    *)
        echo "[run_kernel] VERDICT: ABNORMAL (qemu exit $QRC)"
        exit 4
        ;;
esac