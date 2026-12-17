#!/usr/bin/env bash
# consumer_struct_sizes.sh — extract the vfs_caches_init consumer struct
# sizes from the reference build (design §3.16 M-B.13f.3 open item (i)).
#
# Method: a standalone probe compile against the reference build headers,
# using the kernel's layout-critical flags — notably -fms-extensions (the
# MS anonymous-struct extension the kernel relies on for `struct
# __filename_head;` embedding in `struct filename`; without it the probe
# mis-parses the layout, caught by the fs.h `sizeof(struct filename) % 64`
# static_assert). Global struct vars; sizes read back via `nm --print-size`.
#
# Cross-check: the reference vmlinux disassembly (the create-call size
# immediates) — see the table in docs/design/x86-memory-slice.md §3.16.
#
# Usage: consumer_struct_sizes.sh <ref-src> <ref-build>
#   <ref-src>   the pinned reference source tree (e.g. .../ferrinux-ref/linux)
#   <ref-build> the reference build dir (contains include/generated/autoconf.h)
set -euo pipefail

REF_SRC="${1:?usage: $0 <ref-src> <ref-build>}"
REF_BUILD="${2:?usage: $0 <ref-src> <ref-build>}"

PROBE="$(mktemp /tmp/consumer_sizes_probe.XXXXXX.c)"
OUT="$(mktemp /tmp/consumer_sizes_probe.XXXXXX.o)"
trap 'rm -f "$PROBE" "$OUT"' EXIT

cat > "$PROBE" <<'EOF'
#include <linux/slab.h>
#include <linux/fs.h>
#include <linux/dcache.h>
#include <linux/file.h>
#include <linux/fdtable.h>
#include <linux/quota.h>
#include <linux/blk_types.h>
#include "mount.h"            /* fs/mount.h — struct mount (private) */
/* struct bdev_inode is local to block/bdev.c — replicate its definition. */
struct bdev_inode {
	struct block_device bdev;
	struct inode vfs_inode;
};
struct dentry        p_dentry;
struct inode        p_inode;
struct file         p_file;
struct files_struct p_files;
struct filename     p_filename;
struct dquot        p_dquot;
struct mount        p_mount;
struct block_device p_block_device;
struct bdev_inode   p_bdev_inode;
EOF

# The kernel's layout-critical flags (from the reference .cmd files):
#   -std=gnu11 -fms-extensions -fno-strict-aliasing ... ; the -include
#   chain (compiler-version/kconfig/compiler_types) + the generated
#   include paths (autoconf.h). -D__seg_gs= neutralises the per-CPU named
#   address space for the host-gcc probe.
(
  cd "$REF_BUILD"
  gcc -std=gnu11 -fms-extensions -w -D__KERNEL__ '-D__seg_gs=' \
    -I"$REF_SRC/arch/x86/include" -I./arch/x86/include/generated \
    -I"$REF_SRC/include" -I./include \
    -I"$REF_SRC/arch/x86/include/uapi" -I./arch/x86/include/generated/uapi \
    -I"$REF_SRC/include/uapi" -I./include/generated/uapi \
    -I"$REF_SRC/fs" \
    -include "$REF_SRC/include/linux/compiler-version.h" \
    -include "$REF_SRC/include/linux/kconfig.h" \
    -include "$REF_SRC/include/linux/compiler_types.h" \
    -c "$PROBE" -o "$OUT"
)

echo "struct              size"
nm --print-size "$OUT" 2>/dev/null | grep ' p_' | \
  awk '{ sub(/^p_/, "", $4); printf "%-18s %d\n", $4, strtonum("0x"$2) }'