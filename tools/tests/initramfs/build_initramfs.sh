#!/bin/sh
# Build the differential-test initramfs image.
#
# Produces: /home/jeremy/ferrinux-ref/initramfs-test.cpio.gz
# (kept outside the repo; the build recipe here is the reproducible source).
#
# The init binary is Rust, statically linked (musl), so the SAME binary runs
# under the reference C kernel and the Rust replacement.
set -eu

ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
OUT="${1:-/home/jeremy/ferrinux-ref/initramfs-test.cpio.gz}"
WORK="$(mktemp -d /tmp/opencode/initramfs.XXXXXX)"
trap 'rm -rf "$WORK"' EXIT

mkdir -p "$WORK/root"

echo "[initramfs] building static init (x86_64-unknown-linux-musl) ..."
rustc --edition 2021 \
    --target x86_64-unknown-linux-musl \
    -C opt-level=2 \
    -C target-feature=+crt-static \
    -o "$WORK/root/init" \
    "$ROOT/tests/initramfs/init.rs"

chmod 755 "$WORK/root/init"
file "$WORK/root/init" 2>/dev/null || true

echo "[initramfs] packing cpio -> $OUT"
(
    cd "$WORK/root"
    find . | cpio -o -H newc --quiet
) | gzip -9 > "$OUT"

ls -la "$OUT"
sha256sum "$OUT"
echo "[initramfs] done"