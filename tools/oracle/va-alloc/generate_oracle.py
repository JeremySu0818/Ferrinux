#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.22e va-alloc oracle generator — extracts the baseline fragments
the allocation/lazy/purge differential compiles, from the FROZEN
reference tree: the rbtree core/augmented layer + the list.h inlines +
the vmalloc.c wrapper family (the va-wrapper generator's fragment set,
minus vmap_init_free_space) PLUS the node/pool family, the allocation
path and the lazy/purge/decay choreography, and the gfp primitive.

Provenance model (AGENTS.md): the frozen tree
(/home/jeremy/ferrinux-ref/linux, v7.3.9 d88db0afbbce) is read-only;
anchors are unique signature substrings (verify-by-count: zero matches
= loud failure; the requested occurrence must exist = loud failure);
every fragment is recorded (anchor, source file + line range, sha256)
in provenance.json.

`#line` directives: each fragment is emitted behind a `#line <start>`
marker. Because every fragment is a CONTIGUOUS line range of its
source file, `__LINE__` inside the fragment equals the ORIGINAL
vmalloc.c line number — the harness's WARN-site counter table keys on
those (1234 find_va_links overlap, 1322 __unlink_va, 1037 encode,
1056 decode, 1840 va_alloc ENOMEM-normalize, 1987 pool sanity, 2469
noflush lazy-busy). The dumps map the site counts back to the six
model counters (1840+1987 share the Rust warn_pool_sanity — recorded).

DESIGN BOUNDARY (recorded in README.md): only FUNCTIONS, MACROS and
the callback-declaration/call pieces are extracted (the algorithmic
core). The environment (rb_node/rb_root/list_head/vmap_area/vmap_node/
vmap_pool/rb_list mirrors, the kmem_cache LIFO fake, the per-cpu
ne_fit_preload array, the workqueue run-on-flush model, the notifier
script, the cpumask fake, spinlock/mutex/lockdep no-ops, the WARN
table, the atomic_long ops, the gfp constant pins, ERR_PTR, fls/clamp)
is HARNESS COPIES with citations, compile-verified against the
extracted fragments. `reclaim_and_purge_vmap_areas` is a harness COPY
(the mutex no-op + the seam counter + the real __purge_vmap_area_lazy
fragment): the excluded `purge_fragmented_blocks_allcpus` is the
per-cpu-blocks machinery (a separate subsystem unit, out of this
slice; empty pcpu state in the harness = provably inert) — recorded
divergence.

Excluded with citations: vmap_init_free_space (the boot seeder — the
corpus S op models its per-area shape), find_vmap_lowest_match_check
(DEBUG_AUGMENT_LOWEST_MATCH_CHECK = 0 at :891 — compile-dead),
kasan_release_vmalloc_node IS-DEAD (extracted for compilation only:
the call site is IS_ENABLED(CONFIG_KASAN_VMALLOC) = 0), the
pcpu-block functions, the notifier register/unregister (vm-layer
consumers), free_unmap_vmap_area (the unmap/flush wrapper — the
corpus drives free_vmap_area_noflush directly).

The oracle is TEST-ONLY tooling: compiled host-side; nothing here
enters the kernel build (AGENTS.md implementation constraints).
"""

import argparse
import hashlib
import json
import os
import sys
from datetime import datetime, timezone

RBTREE_H = "include/linux/rbtree.h"
AUG_H = "include/linux/rbtree_augmented.h"
RBTREE_C = "lib/rbtree.c"
VMALLOC_C = "mm/vmalloc.c"
LIST_H = "include/linux/list.h"
GFPH = "include/linux/gfp.h"
INTERNAL_H = "mm/internal.h"

# (label, anchor, mode, source, occurrence, pre_lines)
FRAGMENTS = [
    # --- rbtree_augmented.h: the color/pc constants (:192-202).
    ("RB_RED", "#define\tRB_RED\t\t0", "MACRO", AUG_H, 0, 0),
    ("RB_BLACK", "#define\tRB_BLACK\t1", "MACRO", AUG_H, 0, 0),
    ("__rb_parent", "#define __rb_parent(pc)", "MACRO", AUG_H, 0, 0),
    ("__rb_color", "#define __rb_color(pc)", "MACRO", AUG_H, 0, 0),
    ("__rb_is_black", "#define __rb_is_black(pc)", "MACRO", AUG_H, 0, 0),
    ("__rb_is_red", "#define __rb_is_red(pc)", "MACRO", AUG_H, 0, 0),
    ("rb_color", "#define rb_color(rb)", "MACRO", AUG_H, 0, 0),
    ("rb_is_red", "#define rb_is_red(rb)", "MACRO", AUG_H, 0, 0),
    ("rb_is_black", "#define rb_is_black(rb)", "MACRO", AUG_H, 0, 0),
    # --- rbtree.h: the parent macro + the empty-node macros + rb_entry.
    ("rb_parent", "#define rb_parent(r)", "MACRO", RBTREE_H, 0, 0),
    ("RB_EMPTY_NODE", "#define RB_EMPTY_NODE(node)", "MACRO", RBTREE_H, 0, 0),
    ("RB_CLEAR_NODE", "#define RB_CLEAR_NODE(node)", "MACRO", RBTREE_H, 0, 0),
    ("rb_entry", "#define\trb_entry(ptr, type, member)", "MACRO", RBTREE_H, 0, 0),
    ("rb_entry_safe", "#define rb_entry_safe(ptr, type, member)", "MACRO", RBTREE_H, 0, 0),
    ("RB_EMPTY_ROOT", "#define RB_EMPTY_ROOT(root)", "MACRO", RBTREE_H, 0, 0),
    # --- rbtree.h: the O(1) first/last + the link primitive.
    ("rb_first", "static inline struct rb_node *rb_first(const struct rb_root *root)", "FUNCTION", RBTREE_H, 0, 0),
    ("rb_last", "static inline struct rb_node *rb_last(const struct rb_root *root)", "FUNCTION", RBTREE_H, 0, 0),
    ("rb_link_node", "static inline void rb_link_node(struct rb_node *node, struct rb_node *parent,", "FUNCTION", RBTREE_H, 0, 0),
    # --- rbtree_augmented.h: the pc writers + the child swap.
    ("rb_set_parent", "static inline void rb_set_parent(struct rb_node *rb, struct rb_node *p)", "FUNCTION", AUG_H, 0, 0),
    ("rb_set_parent_color", "static inline void rb_set_parent_color(struct rb_node *rb,", "FUNCTION", AUG_H, 0, 0),
    ("__rb_change_child", "__rb_change_child(struct rb_node *old, struct rb_node *new,", "FUNCTION", AUG_H, 0, 1),
    # --- rbtree.c: the helpers + the insert core + the augmented insert
    # pair (the definition BEFORE the inline wrapper that calls it).
    ("rb_set_black", "static inline void rb_set_black(struct rb_node *rb)", "FUNCTION", RBTREE_C, 0, 0),
    ("rb_red_parent", "static inline struct rb_node *rb_red_parent(struct rb_node *red)", "FUNCTION", RBTREE_C, 0, 0),
    ("__rb_rotate_set_parents", "__rb_rotate_set_parents(struct rb_node *old, struct rb_node *new,", "FUNCTION", RBTREE_C, 0, 1),
    ("__rb_insert", "__rb_insert(struct rb_node *node, struct rb_root *root,", "FUNCTION", RBTREE_C, 0, 1),
    ("__rb_insert_augmented", "__rb_insert_augmented(struct rb_node *node, struct rb_root *root,", "FUNCTION", RBTREE_C, 0, 1),
    ("rb_insert_augmented", "rb_insert_augmented(struct rb_node *node, struct rb_root *root,", "FUNCTION", AUG_H, 1, 1),
    # --- rbtree.c: the dummies + the erase core (the definition BEFORE
    # the augmented wrappers that call it).
    ("dummy_propagate", "static inline void dummy_propagate", "FUNCTION", RBTREE_C, 0, 0),
    ("dummy_copy", "static inline void dummy_copy", "FUNCTION", RBTREE_C, 0, 0),
    ("dummy_rotate", "static inline void dummy_rotate", "FUNCTION", RBTREE_C, 0, 0),
    ("dummy_callbacks", "static const struct rb_augment_callbacks dummy_callbacks = {", "FUNCTION", RBTREE_C, 0, 0),
    ("____rb_erase_color", "____rb_erase_color(struct rb_node *parent, struct rb_root *root,", "FUNCTION", RBTREE_C, 0, 1),
    ("__rb_erase_color", "void __rb_erase_color(struct rb_node *parent, struct rb_root *root,", "FUNCTION", RBTREE_C, 0, 0),
    ("__rb_erase_augmented", "__rb_erase_augmented(struct rb_node *node, struct rb_root *root,", "FUNCTION", AUG_H, 0, 1),
    ("rb_erase_augmented", "rb_erase_augmented(struct rb_node *node, struct rb_root *root,", "FUNCTION", AUG_H, 1, 1),
    # --- rbtree.c: the public API + the iteration.
    ("rb_insert_color", "void rb_insert_color(struct rb_node *node, struct rb_root *root)", "FUNCTION", RBTREE_C, 0, 0),
    ("rb_erase", "void rb_erase(struct rb_node *node, struct rb_root *root)", "FUNCTION", RBTREE_C, 0, 0),
    ("rb_next", "struct rb_node *rb_next(const struct rb_node *node)", "FUNCTION", RBTREE_C, 0, 0),
    ("rb_prev", "struct rb_node *rb_prev(const struct rb_node *node)", "FUNCTION", RBTREE_C, 0, 0),
    ("rb_replace_node", "void rb_replace_node(struct rb_node *victim, struct rb_node *new,", "FUNCTION", RBTREE_C, 0, 0),
    # --- the callback-declaration macros (the MAX shape).
    ("RB_DECLARE_CALLBACKS_MULTI", "#define RB_DECLARE_CALLBACKS_MULTI(RBSTATIC, RBNAME,", "MACRO", AUG_H, 0, 0),
    ("RB_DECLARE_CALLBACKS", "#define RB_DECLARE_CALLBACKS(RBSTATIC, RBNAME,", "MACRO", AUG_H, 0, 0),
    ("RB_DECLARE_CALLBACKS_MAX", "#define RB_DECLARE_CALLBACKS_MAX(RBSTATIC, RBNAME,", "MACRO", AUG_H, 0, 0),
    # --- the vmalloc payload pieces (the per-node scalar + subtree get).
    ("va_size", "va_size(struct vmap_area *va)", "FUNCTION", VMALLOC_C, 0, 1),
    ("get_subtree_max_size", "get_subtree_max_size(struct rb_node *node)", "FUNCTION", VMALLOC_C, 0, 1),
    ("MAX_INSTANTIATION", "RB_DECLARE_CALLBACKS_MAX(static, free_vmap_area_rb_augment_cb,", "CALL", VMALLOC_C, 0, 0),
    # --- list.h: the list inlines (the CONFIG_LIST_HARDENED unset →
    # the #else trivial-validity variants are harness copies).
    ("INIT_LIST_HEAD", "static inline void INIT_LIST_HEAD(struct list_head *list)", "FUNCTION", LIST_H, 0, 0),
    ("__list_del", "static inline void __list_del(struct list_head * prev, struct list_head * next)", "FUNCTION", LIST_H, 0, 0),
    ("__list_del_entry", "static inline void __list_del_entry(struct list_head *entry)", "FUNCTION", LIST_H, 0, 0),
    ("__list_add", "static __always_inline void __list_add(struct list_head *new,", "FUNCTION", LIST_H, 0, 0),
    ("list_add", "static __always_inline void list_add(struct list_head *new,", "FUNCTION", LIST_H, 0, 0),
    ("list_add_tail", "static inline void list_add_tail(struct list_head *new,", "FUNCTION", LIST_H, 0, 0),
    ("list_del_init", "static inline void list_del_init(struct list_head *entry)", "FUNCTION", LIST_H, 0, 0),
    ("list_empty", "static inline int list_empty(const struct list_head *head)", "FUNCTION", LIST_H, 0, 0),
    ("list_replace", "static inline void list_replace(struct list_head *old,", "FUNCTION", LIST_H, 0, 0),
    ("list_replace_init", "static inline void list_replace_init(struct list_head *old,", "FUNCTION", LIST_H, 0, 0),
    ("list_move_tail", "static inline void list_move_tail(struct list_head *list,", "FUNCTION", LIST_H, 0, 0),
    ("list_entry", "#define list_entry(ptr, type, member)", "MACRO", LIST_H, 0, 0),
    ("list_first_entry", "#define list_first_entry(ptr, type, member)", "MACRO", LIST_H, 0, 0),
    ("list_last_entry", "#define list_last_entry(ptr, type, member)", "MACRO", LIST_H, 0, 0),
    ("list_next_entry", "#define list_next_entry(pos, member)", "MACRO", LIST_H, 0, 0),
    ("list_entry_is_head", "#define list_entry_is_head(pos, head, member)", "MACRO", LIST_H, 0, 0),
    ("list_is_head", "static inline int list_is_head(const struct list_head *list, const struct list_head *head)", "FUNCTION", LIST_H, 0, 0),
    ("list_for_each_entry", "#define list_for_each_entry(pos, head, member)", "MACRO", LIST_H, 0, 0),
    ("list_for_each_entry_safe", "#define list_for_each_entry_safe(pos, n, head, member)", "MACRO", LIST_H, 0, 0),
    # --- vmalloc.c: the wrapper family (dependency order; the 20e set
    # minus vmap_init_free_space).
    ("find_va_links", "find_va_links(struct vmap_area *va,", "FUNCTION", VMALLOC_C, 0, 1),
    ("get_va_next_sibling", "get_va_next_sibling(struct rb_node *parent, struct rb_node **link)", "FUNCTION", VMALLOC_C, 0, 1),
    ("__link_va", "__link_va(struct vmap_area *va, struct rb_root *root,", "FUNCTION", VMALLOC_C, 0, 1),
    ("link_va", "link_va(struct vmap_area *va, struct rb_root *root,", "FUNCTION", VMALLOC_C, 1, 1),
    ("link_va_augment", "link_va_augment(struct vmap_area *va, struct rb_root *root,", "FUNCTION", VMALLOC_C, 0, 1),
    ("__unlink_va", "__unlink_va(struct vmap_area *va, struct rb_root *root, bool augment)", "FUNCTION", VMALLOC_C, 0, 1),
    ("unlink_va", "unlink_va(struct vmap_area *va, struct rb_root *root)", "FUNCTION", VMALLOC_C, 0, 1),
    ("unlink_va_augment", "unlink_va_augment(struct vmap_area *va, struct rb_root *root)", "FUNCTION", VMALLOC_C, 0, 1),
    ("insert_vmap_area", "insert_vmap_area(struct vmap_area *va,", "FUNCTION", VMALLOC_C, 0, 1),
    ("augment_tree_propagate_from", "augment_tree_propagate_from(struct vmap_area *va)", "FUNCTION", VMALLOC_C, 0, 1),
    ("insert_vmap_area_augment", "insert_vmap_area_augment(struct vmap_area *va,", "FUNCTION", VMALLOC_C, 0, 1),
    ("__merge_or_add_vmap_area", "__merge_or_add_vmap_area(struct vmap_area *va,", "FUNCTION", VMALLOC_C, 0, 1),
    ("merge_or_add_vmap_area", "merge_or_add_vmap_area(struct vmap_area *va,", "FUNCTION", VMALLOC_C, 1, 1),
    ("merge_or_add_vmap_area_augment", "merge_or_add_vmap_area_augment(struct vmap_area *va,", "FUNCTION", VMALLOC_C, 0, 1),
    # --- the gfp primitive (mm/internal.h:146-149 mask; gfp.h:20-23).
    ("GFP_RECLAIM_MASK", "#define GFP_RECLAIM_MASK (__GFP_RECLAIM|__GFP_HIGH|__GFP_IO|__GFP_FS|\\", "MACRO", INTERNAL_H, 0, 0),
    ("gfpflags_allow_blocking", "static inline bool gfpflags_allow_blocking(const gfp_t gfp_flags)", "FUNCTION", GFPH, 0, 0),
    # --- M-B.22b: the node geometry + codecs + pool family.
    ("MAX_VA_SIZE_PAGES", "#define MAX_VA_SIZE_PAGES 256", "MACRO", VMALLOC_C, 0, 0),
    ("for_each_vmap_node", "#define for_each_vmap_node(vn)", "MACRO", VMALLOC_C, 0, 0),
    ("addr_to_node_id", "addr_to_node_id(unsigned long addr)", "FUNCTION", VMALLOC_C, 0, 1),
    ("addr_to_node", "addr_to_node(unsigned long addr)", "FUNCTION", VMALLOC_C, 0, 1),
    ("id_to_node", "id_to_node(unsigned int id)", "FUNCTION", VMALLOC_C, 0, 1),
    ("node_to_id", "node_to_id(struct vmap_node *node)", "FUNCTION", VMALLOC_C, 0, 1),
    ("encode_vn_id", "encode_vn_id(unsigned int node_id)", "FUNCTION", VMALLOC_C, 0, 1),
    ("decode_vn_id", "decode_vn_id(unsigned int val)", "FUNCTION", VMALLOC_C, 0, 1),
    ("is_vn_id_valid", "is_vn_id_valid(unsigned int node_id)", "FUNCTION", VMALLOC_C, 0, 1),
    # --- M-B.22c: the allocation path (dependency order).
    ("is_within_this_va", "is_within_this_va(struct vmap_area *va, unsigned long size,", "FUNCTION", VMALLOC_C, 0, 1),
    ("find_vmap_lowest_match", "find_vmap_lowest_match(struct rb_root *root, unsigned long size,", "FUNCTION", VMALLOC_C, 0, 1),
    ("classify_va_fit_type", "classify_va_fit_type(struct vmap_area *va,", "FUNCTION", VMALLOC_C, 0, 1),
    ("va_clip", "va_clip(struct rb_root *root, struct list_head *head,", "FUNCTION", VMALLOC_C, 0, 1),
    ("va_alloc", "va_alloc(struct vmap_area *va,", "FUNCTION", VMALLOC_C, 0, 1),
    ("__alloc_vmap_area", "__alloc_vmap_area(struct rb_root *root, struct list_head *head,", "FUNCTION", VMALLOC_C, 0, 1),
    ("free_vmap_area", "static void free_vmap_area(struct vmap_area *va)", "FUNCTION", VMALLOC_C, 0, 0),
    ("preload_this_cpu_lock", "preload_this_cpu_lock(spinlock_t *lock, gfp_t gfp_mask, int node)", "FUNCTION", VMALLOC_C, 0, 1),
    ("size_to_va_pool", "size_to_va_pool(struct vmap_node *vn, unsigned long size)", "FUNCTION", VMALLOC_C, 0, 1),
    ("node_pool_add_va", "node_pool_add_va(struct vmap_node *n,", "FUNCTION", VMALLOC_C, 0, 1),
    ("node_pool_del_va", "node_pool_del_va(struct vmap_node *vn, unsigned long size,", "FUNCTION", VMALLOC_C, 0, 1),
    ("node_alloc", "node_alloc(unsigned long size, unsigned long align,", "FUNCTION", VMALLOC_C, 0, 1),
    ("alloc_vmap_area", "static struct vmap_area *alloc_vmap_area(unsigned long size,", "FUNCTION", VMALLOC_C, 0, 0),
    # --- M-B.22d: the lazy/purge/decay choreography.
    ("lazy_max_pages", "static unsigned long lazy_max_pages(void)", "FUNCTION", VMALLOC_C, 0, 0),
    ("reclaim_list_global", "reclaim_list_global(struct list_head *head)", "FUNCTION", VMALLOC_C, 0, 1),
    ("decay_va_pool_node", "decay_va_pool_node(struct vmap_node *vn, bool full_decay)", "FUNCTION", VMALLOC_C, 0, 1),
    ("kasan_release_vmalloc_node", "kasan_release_vmalloc_node(struct vmap_node *vn)", "FUNCTION", VMALLOC_C, 0, 1),
    ("purge_vmap_node", "static void purge_vmap_node(struct work_struct *work)", "FUNCTION", VMALLOC_C, 0, 0),
    ("__purge_vmap_area_lazy", "static bool __purge_vmap_area_lazy(unsigned long start, unsigned long end,", "FUNCTION", VMALLOC_C, 0, 0),
    ("drain_vmap_area_work", "static void drain_vmap_area_work(struct work_struct *work)", "FUNCTION", VMALLOC_C, 1, 1),
    ("free_vmap_area_noflush", "static void free_vmap_area_noflush(struct vmap_area *va)", "FUNCTION", VMALLOC_C, 0, 0),
    ("__find_vmap_area", "static struct vmap_area *__find_vmap_area(unsigned long addr, struct rb_root *root)", "FUNCTION", VMALLOC_C, 0, 0),
    ("find_vmap_area", "struct vmap_area *find_vmap_area(unsigned long addr)", "FUNCTION", VMALLOC_C, 0, 0),
    ("find_unlink_vmap_area", "static struct vmap_area *find_unlink_vmap_area(unsigned long addr)", "FUNCTION", VMALLOC_C, 0, 0),
]


def find_nth(lines, anchor, what, occurrence):
    hits = [i for i, l in enumerate(lines) if anchor in l]
    if not hits:
        sys.exit(f"FATAL: anchor for {what} matched no lines: {anchor!r}")
    if len(hits) <= occurrence:
        sys.exit(f"FATAL: anchor for {what} matched {len(hits)} lines but "
                 f"occurrence {occurrence} was requested: {anchor!r}")
    return hits[occurrence], len(hits)


def brace_balance(lines, start):
    """From `start`, find the first '{' and return the index of the
    line where brace depth returns to 0."""
    depth = 0
    seen_open = False
    for i in range(start, len(lines)):
        for ch in lines[i]:
            if ch == '{':
                depth += 1
                seen_open = True
            elif ch == '}':
                depth -= 1
                if seen_open and depth == 0:
                    return i
    sys.exit(f"FATAL: unbalanced braces from line {start + 1}")


def macro_end(lines, start):
    """MACRO mode: the anchor line + the continuation run (a line
    ending in '\\')."""
    i = start
    while lines[i].rstrip("\n").rstrip().endswith("\\"):
        i += 1
        if i >= len(lines):
            sys.exit(f"FATAL: unterminated macro continuation at line {start + 1}")
    return i


def call_end(lines, start):
    """CALL mode: a macro INVOCATION statement — consume lines until
    the parens balance (the vmalloc.c MAX instantiation)."""
    depth = 0
    for i in range(start, len(lines)):
        depth += lines[i].count('(') - lines[i].count(')')
        if depth <= 0:
            return i
    sys.exit(f"FATAL: unbalanced call from line {start + 1}")


def extract(lines, start, end, label, anchor, source, mode):
    text = "".join(lines[start:end + 1])
    return {
        "label": label,
        "anchor": anchor,
        "mode": mode,
        "source": source,
        "start_line": start + 1,
        "end_line": end + 1,
        "sha256": hashlib.sha256(text.encode()).hexdigest(),
        "text": text,
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--ref", default="/home/jeremy/ferrinux-ref/linux",
                    help="frozen reference tree root")
    ap.add_argument("--out", required=True, help="output directory")
    args = ap.parse_args()

    file_lines = {}

    def read_source(rel):
        if rel not in file_lines:
            path = os.path.join(args.ref, rel)
            with open(path, encoding="utf-8") as f:
                file_lines[rel] = f.read().splitlines(keepends=True)
        return file_lines[rel]

    items = []
    multi = []  # anchors that matched >1 lines (occurrence selections)
    for label, anchor, mode, source, occurrence, pre_lines in FRAGMENTS:
        lines = read_source(source)
        idx, n_hits = find_nth(lines, anchor, label, occurrence)
        if n_hits > 1:
            multi.append((label, n_hits, occurrence))
        start = idx - pre_lines
        if start < 0:
            sys.exit(f"FATAL: {label}: pre_lines exceeds file start")
        if mode == "FUNCTION":
            end = brace_balance(lines, idx)
        elif mode == "MACRO":
            end = macro_end(lines, idx)
        else:
            end = call_end(lines, idx)
        items.append(extract(lines, start, end, label, anchor, source, mode))

    os.makedirs(args.out, exist_ok=True)
    gen_path = os.path.join(args.out, "oracle_generated.c")
    with open(gen_path, "w", encoding="utf-8") as f:
        f.write("/* GENERATED by generate_oracle.py — DO NOT EDIT.\n")
        f.write(" * Frozen-baseline fragments (unmodified), dependency order,\n")
        f.write(" * each behind a `#line <start>` marker so __LINE__ inside a\n")
        f.write(" * fragment equals the ORIGINAL source line (the WARN-site\n")
        f.write(" * counter table keys). Source: %s (v7.3.9 d88db0afbbce).\n" % args.ref)
        f.write(" * Provenance: provenance.json alongside this file.\n */\n")
        f.write('#line 1 "%s"\n\n' % gen_path)
        for it in items:
            f.write("/* ==== %s — %s:%d-%d ==== */\n"
                    % (it["label"], it["source"], it["start_line"], it["end_line"]))
            f.write('#line %d "%s"\n'
                    % (it["start_line"], os.path.join(args.ref, it["source"])))
            f.write(it["text"])
            f.write("\n\n")
        f.write('#line 1 "oracle_generated_trailer"\n')

    prov = {
        "generated": datetime.now(timezone.utc).isoformat(),
        "ref_tree": args.ref,
        "baseline": "linux-stable-v7.3.9@d88db0afbbce",
        "generator": os.path.abspath(__file__),
        "extraction": "FUNCTION: (anchor - pre_lines) -> first '{' -> "
                      "brace-balanced end; MACRO: anchor -> continuation "
                      "run (line ends '\\\\'); CALL: anchor -> balanced parens",
        "line_directives": "each fragment behind `#line <start_line>` "
                           "(contiguous ranges => __LINE__ = original)",
        "occurrence_selections": [
            {"label": l, "anchor_hits": n, "selected": o} for l, n, o in multi
        ],
        "fragments": [
            {k: v for k, v in it.items() if k != "text"} for it in items
        ],
    }
    with open(os.path.join(args.out, "provenance.json"), "w",
              encoding="utf-8") as f:
        json.dump(prov, f, indent=2)
        f.write("\n")

    print(f"generated {gen_path}: {len(items)} fragments")
    for it in items:
        print(f"  {it['label']}: {it['source']}:{it['start_line']}-"
              f"{it['end_line']} sha256={it['sha256'][:16]}")
    if multi:
        print("occurrence selections (anchor matched >1 line):")
        for l, n, o in multi:
            print(f"  {l}: {n} hits, selected #{o}")


if __name__ == "__main__":
    main()
