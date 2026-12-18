#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.8 reservation-flows oracle generator — extracts the baseline
fragments used by the oracle harness from the FROZEN reference tree.

Provenance model (AGENTS.md: the original implementation defines the
specification; differential experiments are the resolution mechanism):
  - Source: /home/jeremy/ferrinux-ref/linux (frozen read-only, v7.3.9,
    commit d88db0afbbce). The tree is never modified; extraction reads
    only.
  - Anchors: unique signature substrings (constants below — a zero-match
    is a loud failure; the Nth match (0-based `occurrence`) is selected).
  - Extraction: anchor line -> first '{' -> brace-balanced end.
  - Every extracted fragment is recorded (anchor, start/end line,
    sha256 of the fragment text) in provenance.json next to the output.

DESIGN BOUNDARY (recorded in README.md): only FUNCTIONS are extracted
(the algorithmic core). Structs/enums/macros/trivial environment are
HARNESS COPIES with citations in oracle_main.c — compile-verified
against the frozen fragments (any drift that breaks the fragments fails
the oracle build loudly).

Fragment set = the four setup.c reservation flows (design
docs/design/x86-memory-slice.md §3.7) + the memblock reserved-list
engine they drive + the platform-quirks gate setup + the bios_ebda
inline. reserve_brk IS extracted: the harness runs it with slice-state
brk globals (equal — design §3.7 decision D4: the slice has no brk
mechanism; the scenario proves the guard's no-op behavior).

The oracle is TEST-ONLY tooling: compiled host-side; nothing here
enters the kernel build (AGENTS.md implementation constraints).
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
EBDA_C = "arch/x86/kernel/ebda.c"
BIOS_EBDA_H = "arch/x86/include/asm/bios_ebda.h"
QUIRKS_C = "arch/x86/kernel/platform-quirks.c"

# Fragments to extract, in DEPENDENCY ORDER (C requires definition
# before use). Each entry: (label, anchor substring, pre_lines, source
# file relative to the tree root, occurrence). `pre_lines` covers
# signatures whose declaration spans multiple lines. `occurrence`
# selects the Nth anchor match (0-based); occurrence=0 for the
# region-node inlines selects the CONFIG_NUMA=y versions (reference
# defconfig; the initrd-oracle precedent).
FUNCTIONS = [
    # --- include/linux/memblock.h inlines (the reserved-list entry
    # points). occurrence=0: the NUMA versions.
    ("memblock_reserve", "int memblock_reserve(phys_addr_t base, phys_addr_t size)", 0, MEMBLOCK_H, 0),
    ("memblock_reserve_kern", "int memblock_reserve_kern(phys_addr_t base, phys_addr_t size)", 0, MEMBLOCK_H, 0),
    ("memblock_set_region_node", "void memblock_set_region_node(struct memblock_region *r, int nid)", 0, MEMBLOCK_H, 0),
    ("memblock_get_region_node", "int memblock_get_region_node(const struct memblock_region *r)", 0, MEMBLOCK_H, 0),
    # --- mm/memblock.c list engine (dependency order; the allocator
    # fragments are NOT needed — the flows never allocate).
    ("memblock_cap_size", "memblock_cap_size(phys_addr_t base, phys_addr_t *size)", 0, MEMBLOCK_C, 0),
    ("memblock_insert_region", "memblock_insert_region(struct memblock_type *type,", 0, MEMBLOCK_C, 0),
    ("memblock_merge_regions", "memblock_merge_regions(struct memblock_type *type,", 0, MEMBLOCK_C, 0),
    ("memblock_add_range", "memblock_add_range(struct memblock_type *type,", 0, MEMBLOCK_C, 0),
    ("__memblock_reserve", "__memblock_reserve(phys_addr_t base, phys_addr_t size,", 0, MEMBLOCK_C, 0),
    # --- platform quirks (the reserve_bios_regions gate setup — real
    # fragment; the harness scenario setup calls it instead of setting
    # the gate directly, proving the gate semantics).
    ("x86_early_init_platform_quirks", "void __init x86_early_init_platform_quirks(void)", 0, QUIRKS_C, 0),
    # --- the four flows (baseline call order: setup_data :823, bios
    # :825, snb :826, brk :1085; get_bios_ebda + snb_gfx before their
    # callers).
    ("reserve_brk", "static void __init reserve_brk(void)", 0, SETUP_C, 0),
    ("memblock_x86_reserve_range_setup_data", "static void __init memblock_x86_reserve_range_setup_data(void)", 0, SETUP_C, 0),
    ("get_bios_ebda", "static inline unsigned int get_bios_ebda(void)", 0, BIOS_EBDA_H, 0),
    ("reserve_bios_regions", "void __init reserve_bios_regions(void)", 0, EBDA_C, 0),
    ("snb_gfx_workaround_needed", "static bool __init snb_gfx_workaround_needed(void)", 0, SETUP_C, 0),
    ("trim_snb_memory", "static void __init trim_snb_memory(void)", 0, SETUP_C, 0),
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
