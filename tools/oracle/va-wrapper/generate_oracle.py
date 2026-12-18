#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.20e va-wrapper oracle generator — extracts the baseline fragments
used by the oracle harness from the FROZEN reference tree (the rbtree
core/augmented layer — the rbtree-aug generator's fragment set — PLUS
the list.h inlines + the vmalloc.c wrapper family).

Provenance model (AGENTS.md: the original implementation defines the
specification; differential experiments are the resolution mechanism):
  - Source: /home/jeremy/ferrinux-ref/linux (frozen read-only, v7.3.9,
    commit d88db0afbbce). The tree is never modified; extraction reads
    only.
  - Anchors: unique signature substrings (copied from the file by this
    script's constants below — verify-by-count: zero matches = loud
    failure; the requested occurrence must exist = loud failure).
  - FUNCTION mode: anchor line -> first '{' -> brace-balanced end.
  - MACRO mode: anchor line -> consume continuation lines (a line
    ending in '\\'); the macro block is the contiguous run.
  - Every extracted fragment is recorded (anchor, source file + line
    range, sha256 of the extracted text) in provenance.json.

DESIGN BOUNDARY (recorded in README.md): only FUNCTIONS and the
callback-declaration MACROS are extracted (the algorithmic core + the
MAX augmentation shape). The environment (rb_node/rb_root structs —
rbtree_types.h:5-22, container_of, WRITE_ONCE/EXPORT_SYMBOL/__always_
inline/unlikely stubs), the vmap_area payload mirror (vmalloc.h:71-89
subset — the list field OMITTED, M-B.20e open item (i)), the MAX
instantiation (vmalloc.c:1086-1087 — a macro INVOCATION, not a
definition) and the corpus runner are HARNESS COPIES with citations —
compile-verified against the extracted fragments (any drift that breaks
the fragments fails the oracle build loudly).

Excluded with citations (design rbtree-slice.md §3): rb_erase_linked
(lib/rbtree.c:449 — no vmalloc consumer), rb_replace_node_rcu
(:558 — no RCU consumer in the slice), the *_cached variants
(rbtree_augmented.h — no cached-root consumer), __rb_change_child_rcu.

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

# (label, anchor, mode, source, occurrence, pre_lines)
# pre_lines: N lines prepended to the anchor for signatures spanning multiple lines
# (the initrd-relocate precedent). Dependency order: macros (the constants the fragments use) ->
# rbtree.h inlines -> augmented.h inlines -> rbtree.c core -> the
# vmalloc payload pieces. TWO anchors match a declaration line as a
# SUBSTRING (occurrence selections, recorded in provenance):
# rb_insert_augmented — hits[0] = the __rb_insert_augmented extern
# decl (:33), hits[1] = the definition (:47); rb_erase_augmented —
# hits[0] = the __rb_erase_augmented definition (:245), hits[1] = the
# plain definition (:347).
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
    # --- rbtree.h: the O(1) first/last + the link primitive.
    ("rb_first", "static inline struct rb_node *rb_first(const struct rb_root *root)", "FUNCTION", RBTREE_H, 0, 0),
    ("rb_last", "static inline struct rb_node *rb_last(const struct rb_root *root)", "FUNCTION", RBTREE_H, 0, 0),
    ("rb_link_node", "static inline void rb_link_node(struct rb_node *node, struct rb_node *parent,", "FUNCTION", RBTREE_H, 0, 0),
    # --- rbtree_augmented.h: the pc writers + the child swap.
    ("rb_set_parent", "static inline void rb_set_parent(struct rb_node *rb, struct rb_node *p)", "FUNCTION", AUG_H, 0, 0),
    ("rb_set_parent_color", "static inline void rb_set_parent_color(struct rb_node *rb,", "FUNCTION", AUG_H, 0, 0, ),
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
    # --- rbtree.c: the public API + the iteration + the postorder.
    ("rb_insert_color", "void rb_insert_color(struct rb_node *node, struct rb_root *root)", "FUNCTION", RBTREE_C, 0, 0),
    ("rb_erase", "void rb_erase(struct rb_node *node, struct rb_root *root)", "FUNCTION", RBTREE_C, 0, 0),
    ("rb_next", "struct rb_node *rb_next(const struct rb_node *node)", "FUNCTION", RBTREE_C, 0, 0),
    ("rb_prev", "struct rb_node *rb_prev(const struct rb_node *node)", "FUNCTION", RBTREE_C, 0, 0),
    ("rb_replace_node", "void rb_replace_node(struct rb_node *victim, struct rb_node *new,", "FUNCTION", RBTREE_C, 0, 0),
    ("rb_left_deepest_node", "static struct rb_node *rb_left_deepest_node(const struct rb_node *node)", "FUNCTION", RBTREE_C, 0, 0),
    ("rb_next_postorder", "struct rb_node *rb_next_postorder(const struct rb_node *node)", "FUNCTION", RBTREE_C, 0, 0),
    ("rb_first_postorder", "struct rb_node *rb_first_postorder(const struct rb_root *root)", "FUNCTION", RBTREE_C, 0, 0),
    # --- the callback-declaration macros (the MAX shape).
    ("RB_DECLARE_CALLBACKS_MULTI", "#define RB_DECLARE_CALLBACKS_MULTI(RBSTATIC, RBNAME,", "MACRO", AUG_H, 0, 0),
    ("RB_DECLARE_CALLBACKS", "#define RB_DECLARE_CALLBACKS(RBSTATIC, RBNAME,", "MACRO", AUG_H, 0, 0),
    ("RB_DECLARE_CALLBACKS_MAX", "#define RB_DECLARE_CALLBACKS_MAX(RBSTATIC, RBNAME,", "MACRO", AUG_H, 0, 0),
    # --- the vmalloc payload piece (the per-node scalar).
    ("va_size", "va_size(struct vmap_area *va)", "FUNCTION", VMALLOC_C, 0, 1),
    ("MAX_INSTANTIATION", "RB_DECLARE_CALLBACKS_MAX(static, free_vmap_area_rb_augment_cb,", "CALL", VMALLOC_C, 0, 0),
    # --- list.h: the list inlines (the CONFIG_LIST_HARDENED unset →
    # the #else trivial-validity variants are harness copies; the
    # __list_add_valid/__list_del_entry_valid `return true` shapes —
    # list.h:144-153, cited in the harness).
    ("INIT_LIST_HEAD", "static inline void INIT_LIST_HEAD(struct list_head *list)", "FUNCTION", LIST_H, 0, 0),
    ("__list_del", "static inline void __list_del(struct list_head * prev, struct list_head * next)", "FUNCTION", LIST_H, 0, 0),
    ("__list_del_entry", "static inline void __list_del_entry(struct list_head *entry)", "FUNCTION", LIST_H, 0, 0),
    ("__list_add", "static __always_inline void __list_add(struct list_head *new,", "FUNCTION", LIST_H, 0, 0),
    ("list_add", "static __always_inline void list_add(struct list_head *new,", "FUNCTION", LIST_H, 0, 0),
    ("list_del_init", "static inline void list_del_init(struct list_head *entry)", "FUNCTION", LIST_H, 0, 0),
    ("list_entry", "#define list_entry(ptr, type, member)", "MACRO", LIST_H, 0, 0),
    # --- vmalloc.c: the wrapper family (dependency order).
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
    ("vmap_init_free_space", "static void __init vmap_init_free_space(void)", "FUNCTION", VMALLOC_C, 0, 0),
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
    the parens balance (the vmalloc.c:1086-1087 MAX instantiation)."""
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
        f.write(" * Frozen-baseline fragments (unmodified), dependency order.\n")
        f.write(" * Source: %s (v7.3.9 d88db0afbbce). Provenance:\n" % args.ref)
        f.write(" * provenance.json alongside this file.\n */\n\n")
        for it in items:
            f.write("/* ==== %s — %s:%d-%d ==== */\n"
                    % (it["label"], it["source"], it["start_line"], it["end_line"]))
            f.write(it["text"])
            f.write("\n\n")

    prov = {
        "generated": datetime.now(timezone.utc).isoformat(),
        "ref_tree": args.ref,
        "baseline": "linux-stable-v7.3.9@d88db0afbbce",
        "generator": os.path.abspath(__file__),
        "extraction": "FUNCTION: (anchor - pre_lines) -> first '{' -> "
                      "brace-balanced end; MACRO: anchor -> continuation "
                      "run (line ends '\\\\')",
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
