#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.7c initrd-relocate oracle generator — extracts the baseline
fragments used by the oracle harness from the FROZEN reference tree.

Provenance model (AGENTS.md: the original implementation defines the
specification; differential experiments are the resolution mechanism):
  - Source: /home/jeremy/ferrinux-ref/linux (frozen read-only, v7.3.9,
    commit d88db0afbbce). The tree is never modified; extraction reads
    only.
  - Anchors: unique signature substrings (copied from the file by this
    script's constants below — verify-by-count: each anchor must match
    exactly `occurrence+1` lines... precisely: the Nth match (0-based,
    `occurrence`, default 0) is selected, and a match-count of zero is a
    loud failure; a match count below occurrence+1 is a loud failure).
  - Extraction: anchor line -> first '{' -> brace-balanced end.
  - Every extracted fragment is recorded (anchor, start/end line,
    sha256 of the fragment text) in provenance.json next to the output.

DESIGN BOUNDARY (recorded in README.md): only FUNCTIONS are extracted
(the algorithmic core). Structs/enums/macros/trivial environment are
HARNESS COPIES with citations in oracle_main.c — compile-verified
against the frozen fragments (any drift that breaks the fragments fails
the oracle build loudly). The dual-definition initrd functions
(early_reserve_initrd / reserve_initrd each have a real definition under
#ifdef CONFIG_BLK_DEV_INITRD and an empty #else stub) select occurrence 0
(the real one — the harness models CONFIG_BLK_DEV_INITRD=y).

The oracle is TEST-ONLY tooling: compiled host-side; nothing here enters
the kernel build (AGENTS.md implementation constraints).
"""

import argparse
import hashlib
import json
import os
import sys
from datetime import datetime, timezone

MEMBLOCK_H = "include/linux/memblock.h"
MEMBLOCK_C = "mm/memblock.c"
SETUP_C = "arch/x86/kernel/setup.c"
INIT_C = "arch/x86/mm/init.c"

# Fragments to extract, in DEPENDENCY ORDER (C requires definition
# before use). Each entry: (label, anchor substring, pre_lines, source
# file relative to the tree root, occurrence). `pre_lines` covers
# signatures whose declaration spans multiple lines (the anchor matches
# the line carrying the function name; N preceding lines are part of the
# declaration). `occurrence` selects the Nth anchor match (0-based) for
# anchors that match multiple lines (the dual-definition initrd
# functions, the NUMA/non-NUMA region-node inlines).
FUNCTIONS = [
    # --- include/linux/memblock.h inlines (needed by the memblock.c
    # fragments). occurrence=0: the NUMA versions (reference defconfig
    # CONFIG_NUMA=y).
    ("memblock_reserve", "int memblock_reserve(phys_addr_t base, phys_addr_t size)", 0, MEMBLOCK_H, 0),
    ("memblock_reserve_kern", "int memblock_reserve_kern(phys_addr_t base, phys_addr_t size)", 0, MEMBLOCK_H, 0),
    ("memblock_is_hotpluggable", "bool memblock_is_hotpluggable(struct memblock_region *m)", 0, MEMBLOCK_H, 0),
    ("memblock_is_mirror", "bool memblock_is_mirror(struct memblock_region *m)", 0, MEMBLOCK_H, 0),
    ("memblock_is_nomap", "bool memblock_is_nomap(struct memblock_region *m)", 0, MEMBLOCK_H, 0),
    ("memblock_is_driver_managed", "bool memblock_is_driver_managed(struct memblock_region *m)", 0, MEMBLOCK_H, 0),
    ("memblock_is_kho_scratch", "bool memblock_is_kho_scratch(struct memblock_region *m)", 0, MEMBLOCK_H, 0),
    ("memblock_set_region_node", "void memblock_set_region_node(struct memblock_region *r, int nid)", 0, MEMBLOCK_H, 0),
    ("memblock_get_region_node", "int memblock_get_region_node(const struct memblock_region *r)", 0, MEMBLOCK_H, 0),
    ("memblock_bottom_up", "bool memblock_bottom_up(void)", 0, MEMBLOCK_H, 0),
    # --- mm/memblock.c functions (dependency order) ---
    ("memblock_cap_size", "memblock_cap_size(phys_addr_t base, phys_addr_t *size)", 0, MEMBLOCK_C, 0),
    ("choose_memblock_flags", "choose_memblock_flags(void)", 0, MEMBLOCK_C, 0),
    ("memblock_insert_region", "memblock_insert_region(struct memblock_type *type,", 0, MEMBLOCK_C, 0),
    ("memblock_merge_regions", "memblock_merge_regions(struct memblock_type *type,", 0, MEMBLOCK_C, 0),
    ("memblock_add_range", "memblock_add_range(struct memblock_type *type,", 0, MEMBLOCK_C, 0),
    ("memblock_remove_region", "memblock_remove_region(struct memblock_type *type, unsigned long r)", 0, MEMBLOCK_C, 0),
    ("memblock_isolate_range", "memblock_isolate_range(struct memblock_type *type,", 0, MEMBLOCK_C, 0),
    ("memblock_remove_range", "memblock_remove_range(struct memblock_type *type,", 0, MEMBLOCK_C, 0),
    ("should_skip_region", "static bool should_skip_region(struct memblock_type *type,", 0, MEMBLOCK_C, 0),
    # __next_mem_range_rev BEFORE the top-down finder: the for_each
    # free-range macro (harness copy) expands to a call to it.
    ("__next_mem_range_rev", "__next_mem_range_rev(u64 *idx, int nid,", 0, MEMBLOCK_C, 0),
    ("__memblock_find_range_top_down", "__memblock_find_range_top_down(phys_addr_t start", 1, MEMBLOCK_C, 0),
    ("memblock_find_in_range_node", "memblock_find_in_range_node(phys_addr_t size,", 0, MEMBLOCK_C, 0),
    ("__memblock_reserve", "__memblock_reserve(phys_addr_t base, phys_addr_t size,", 0, MEMBLOCK_C, 0),
    ("memblock_phys_free", "int __init_memblock memblock_phys_free(phys_addr_t base, phys_addr_t size)", 0, MEMBLOCK_C, 0),
    ("memblock_add", "int __init_memblock memblock_add(phys_addr_t base, phys_addr_t size)", 0, MEMBLOCK_C, 0),
    ("memblock_prep_allocation", "static void memblock_prep_allocation(phys_addr_t start, phys_addr_t size,", 0, MEMBLOCK_C, 0),
    ("memblock_alloc_range_nid", "phys_addr_t __init memblock_alloc_range_nid(phys_addr_t size,", 0, MEMBLOCK_C, 0),
    ("memblock_phys_alloc_range", "phys_addr_t __init memblock_phys_alloc_range(phys_addr_t size,", 0, MEMBLOCK_C, 0),
    # --- arch/x86/kernel/setup.c + arch/x86/mm/init.c (the initrd flow).
    # relocate_initrd before the reserve_initrd pair; pfn_range_is_mapped
    # before reserve_initrd (it calls it). occurrence=0: the real
    # definitions (the #else stubs are the second matches).
    ("get_ramdisk_image", "static u64 __init get_ramdisk_image(void)", 0, SETUP_C, 0),
    ("get_ramdisk_size", "static u64 __init get_ramdisk_size(void)", 0, SETUP_C, 0),
    ("relocate_initrd", "static void __init relocate_initrd(void)", 0, SETUP_C, 0),
    ("pfn_range_is_mapped", "bool pfn_range_is_mapped(unsigned long start_pfn, unsigned long end_pfn)", 0, INIT_C, 0),
    ("early_reserve_initrd", "static void __init early_reserve_initrd(void)", 0, SETUP_C, 0),
    ("reserve_initrd", "static void __init reserve_initrd(void)", 0, SETUP_C, 0),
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


def extract(lines, start, end, label, anchor, source):
    text = "".join(lines[start:end + 1])
    return {
        "label": label,
        "anchor": anchor,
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
    for label, anchor, pre_lines, source, occurrence in FUNCTIONS:
        lines = read_source(source)
        idx, n_hits = find_nth(lines, anchor, label, occurrence)
        if n_hits > 1:
            multi.append((label, n_hits, occurrence))
        start = idx - pre_lines
        if start < 0:
            sys.exit(f"FATAL: {label}: pre_lines exceeds file start")
        end = brace_balance(lines, idx)
        items.append(extract(lines, start, end, label, anchor, source))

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
        "extraction": "anchor line -> first '{' -> brace-balanced end; "
                      "pre_lines prepended for multi-line signatures",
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
