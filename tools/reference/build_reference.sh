#!/bin/sh
# Build the PINNED reference kernel (baseline C implementation) out-of-tree.
#
# The reference source tree is immutable; all build output goes to a separate
# build directory via `make O=`. Records toolchain versions, config, commands,
# timings and artifact hashes for reproducibility (AGENTS.md verification).
#
# Usage: tools/reference/build_reference.sh [config-target]
#   config-target: default "defconfig" (x86_64). Others: allnoconfig, etc.
#
# Outputs:
#   /home/jeremy/ferrinux-ref/builds/<config>-<utc-timestamp>/
#     build.log        full build log
#     environment.txt  toolchain + host info
#     .config          generated config
#     result.txt       sha256 of artifacts, timings, exit status
set -eu

REF="${FERRINUX_REF:-/home/jeremy/ferrinux-ref/linux}"
BUILDS="${FERRINUX_BUILDS:-/home/jeremy/ferrinux-ref/builds}"
CONFIG_TARGET="${1:-defconfig}"
STAMP="$(date -u +%Y%m%dT%H%M%SZ)"
OUT="$BUILDS/${CONFIG_TARGET}-${STAMP}"
JOBS="$(nproc)"

if [ ! -d "$REF" ]; then
    echo "error: reference tree not found: $REF" >&2
    exit 2
fi

mkdir -p "$OUT"

{
    echo "=== host ==="
    uname -a
    echo "date_utc: $(date -u -Is)"
    echo "nproc: $JOBS"
    echo "=== toolchain ==="
    gcc --version | head -1
    clang --version 2>/dev/null | head -1 || echo "clang: (n/a)"
    make --version | head -1
    ld --version 2>/dev/null | head -1 || true
    echo "=== reference tree ==="
    git -C "$REF" rev-parse HEAD
    git -C "$REF" describe --tags 2>/dev/null || true
    echo "=== command ==="
    echo "make -C $REF O=$OUT $CONFIG_TARGET && make -C $REF O=$OUT -j$JOBS"
} > "$OUT/environment.txt" 2>&1

echo "[build_reference] config target: $CONFIG_TARGET"
echo "[build_reference] output dir:    $OUT"

T0=$(date +%s)
if ! make -C "$REF" O="$OUT" "$CONFIG_TARGET" >>"$OUT/build.log" 2>&1; then
    T1=$(date +%s)
    {
        echo "status: CONFIG-FAILED"
        echo "seconds: $((T1 - T0))"
    } >> "$OUT/result.txt"
    echo "[build_reference] config step FAILED; see $OUT/build.log" >&2
    exit 1
fi

echo "[build_reference] building kernel (-j$JOBS) ..."
if ! make -C "$REF" O="$OUT" -j"$JOBS" >>"$OUT/build.log" 2>&1; then
    T1=$(date +%s)
    {
        echo "status: BUILD-FAILED"
        echo "seconds: $((T1 - T0))"
    } >> "$OUT/result.txt"
    echo "[build_reference] build FAILED; see $OUT/build.log" >&2
    exit 1
fi
T1=$(date +%s)

{
    echo "status: BUILD-OK"
    echo "seconds: $((T1 - T0))"
    echo "config_target: $CONFIG_TARGET"
    echo "jobs: $JOBS"
    echo "=== artifacts ==="
    for a in "$OUT/arch/x86/boot/bzImage" "$OUT/vmlinux"; do
        if [ -f "$a" ]; then
            sha256sum "$a"
            ls -la "$a"
        fi
    done
} >> "$OUT/result.txt"

echo "[build_reference] DONE in $((T1 - T0))s -> $OUT"
cat "$OUT/result.txt"