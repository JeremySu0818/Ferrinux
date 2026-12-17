#!/usr/bin/env bash
# vmalloc_struct_sizes.sh — extract the vmalloc_init/vmap_init_nodes struct
# sizes from the reference build (design §3.19 M-B.16c deferred list —
# the M-B.19b vmap_init_nodes unit).
#
# Method: the M-B.13f.3 precedent (tools/reference/consumer_struct_sizes.sh)
# — a standalone probe compile against the reference build headers with the
# kernel's layout-critical flags (-fms-extensions; the -include chain; the
# generated include paths). The vmalloc-PRIVATE structs (rb_list / vmap_pool
# / vmap_node — mm/vmalloc.c locals) are extracted VERBATIM by line range
# with anchor verification (fail loud on mismatch — the frozen tree makes
# the ranges stable). Global struct vars; sizes read back via nm
# --print-size.
#
# Compile-time assertions PROVE the branch facts:
#   - KMALLOC_MAX_CACHE_SIZE == 8192 (PAGE_SHIFT+1)
#   - n=4 (QEMU -smp 4; the payload's cpu count) × sizeof(vmap_node)
#     EXCEEDS the cache size → the baseline kmalloc_objs takes the LARGE
#     path (__kmalloc_large → __get_free_pages), NOT a slab cache.
#
# Usage: vmalloc_struct_sizes.sh <ref-src> <ref-build>
#   <ref-src>   the pinned reference source tree (e.g. .../ferrinux-ref/linux)
#   <ref-build> the reference build dir (contains include/generated/autoconf.h)
set -euo pipefail

REF_SRC="${1:?usage: $0 <ref-src> <ref-build>}"
REF_BUILD="${2:?usage: $0 <ref-src> <ref-build>}"
VM="$REF_SRC/mm/vmalloc.c"

# Anchor verification (the frozen-tree line ranges):
check_anchor() { # line-number, expected-prefix
  local got
  got="$(sed -n "${1}p" "$VM")"
  [[ "$got" == "$2"* ]] || { echo "ANCHOR MISMATCH at $VM:$1: '$got'" >&2; exit 1; }
}
check_anchor 936 "struct rb_list {"
check_anchor 947 "#define MAX_VA_SIZE_PAGES 256"
check_anchor 949 "struct vmap_pool {"
check_anchor 959 "static struct vmap_node {"
check_anchor 975 "} single;"

PROBE="$(mktemp /tmp/vmalloc_sizes_probe.XXXXXX.c)"
OUT="$(mktemp /tmp/vmalloc_sizes_probe.XXXXXX.o)"
trap 'rm -f "$PROBE" "$OUT"' EXIT

{
  echo '#include <linux/types.h>'
  echo '#include <linux/list.h>'
  echo '#include <linux/rbtree_types.h>'
  echo '#include <linux/spinlock.h>'
  echo '#include <linux/workqueue.h>'
  echo '#include <linux/slab.h>'
  echo "/* verbatim mm/vmalloc.c:936-940 */"
  sed -n '936,940p' "$VM"
  echo "/* verbatim mm/vmalloc.c:947 */"
  sed -n '947p' "$VM"
  echo "/* verbatim mm/vmalloc.c:949-952 */"
  sed -n '949,952p' "$VM"
  echo "/* verbatim mm/vmalloc.c:959-975 */"
  sed -n '959,975p' "$VM"
  cat <<'EOF'
struct vmap_node   p_vmap_node;
struct work_struct p_work_struct;
struct rb_list     p_rb_list;
struct vmap_pool   p_vmap_pool;
spinlock_t         p_spinlock;
struct list_head   p_list_head;

/* The branch facts (compile-time proofs): */
_Static_assert(KMALLOC_MAX_CACHE_SIZE == 8192,
               "KMALLOC_MAX_CACHE_SIZE == 1 << (PAGE_SHIFT+1) == 8192");
_Static_assert(4 * sizeof(struct vmap_node) > KMALLOC_MAX_CACHE_SIZE,
               "n=4 (QEMU -smp 4) x sizeof(vmap_node) exceeds the cache "
               "size -> kmalloc_objs takes the LARGE path");
EOF
} > "$PROBE"

# The kernel's layout-critical flags (the consumer_struct_sizes.sh recipe).
(
  cd "$REF_BUILD"
  gcc -std=gnu11 -fms-extensions -w -D__KERNEL__ '-D__seg_gs=' \
    -I"$REF_SRC/arch/x86/include" -I./arch/x86/include/generated \
    -I"$REF_SRC/include" -I./include \
    -I"$REF_SRC/arch/x86/include/uapi" -I./arch/x86/include/generated/uapi \
    -I"$REF_SRC/include/uapi" -I./include/generated/uapi \
    -include "$REF_SRC/include/linux/compiler-version.h" \
    -include "$REF_SRC/include/linux/kconfig.h" \
    -include "$REF_SRC/include/linux/compiler_types.h" \
    -c "$PROBE" -o "$OUT"
)

echo "struct              size"
nm --print-size "$OUT" 2>/dev/null | grep ' p_' | \
  awk '{ sub(/^p_/, "", $4); printf "%-18s %d\n", $4, strtonum("0x"$2) }'