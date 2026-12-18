#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.9c zone/memmap oracle generator — extracts the baseline fragments
used by the oracle harness from the FROZEN reference tree.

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
the oracle build loudly). The free_area_init span loop + prints
(mm_init.c:1768-1822) and the free_area_init_node Initmem block
(:1665-1677) are harness copies: the full functions drag in the node
machinery (find_zone_movable_pfns_for_nodes/alloc_node_mem_map/
free_area_init_core/lru_gen) — the model core they contain is transcribed
verbatim with citations.

Fragment set = the zone/memmap computation chain (design
docs/design/x86-memory-slice.md §3.8): the e820 last_pfn walk, the zone
span/absent/present computation, the node range, the memmap walk +
init_unavailable_range, the section-validity inlines, the memblock
region walk + nid accessors, and arch_zone_limits_init.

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
MM_INIT_C = "mm/mm_init.c"
MMZONE_H = "include/linux/mmzone.h"
INIT_C = "arch/x86/mm/init.c"
E820_C = "arch/x86/kernel/e820.c"
# M-B.10 (zonelist window — design §3.9 D14):
MM_ZONE_C = "mm/mmzone.c"
PAGE_ALLOC_C = "mm/page_alloc.c"
GFP_H = "include/linux/gfp.h"
MEMPOLICY_H = "include/linux/mempolicy.h"
STRING_CHOICES_H = "include/linux/string_choices.h"

# Fragments to extract, in DEPENDENCY ORDER (C requires definition
# before use). Each entry: (label, anchor substring, pre_lines, source
# file relative to the tree root, occurrence). `pre_lines` covers
# signatures whose declaration spans multiple lines (all anchors below
# are first-signature-line, so 0). `occurrence` selects the Nth anchor
# match (0-based); occurrence=0 for the region-node/zone-nid inlines
# selects the CONFIG_NUMA=y versions (reference defconfig; the
# initrd-oracle/reservation-flows precedent).
FUNCTIONS = [
    # --- include/linux/memblock.h + mmzone.h inlines (leaf accessors).
    # occurrence=0: the NUMA versions.
    ("memblock_get_region_node", "int memblock_get_region_node(const struct memblock_region *r)", 0, MEMBLOCK_H, 0),
    ("populated_zone", "static inline bool populated_zone(const struct zone *zone)", 0, MMZONE_H, 0),
    ("valid_section", "static inline int valid_section(const struct mem_section *section)", 0, MMZONE_H, 0),
    ("early_section", "static inline int early_section(const struct mem_section *section)", 0, MMZONE_H, 0),
    ("first_valid_pfn", "static inline unsigned long first_valid_pfn(unsigned long pfn, unsigned long end_pfn)", 0, MMZONE_H, 0),
    ("next_valid_pfn", "static inline unsigned long next_valid_pfn(unsigned long pfn, unsigned long end_pfn)", 0, MMZONE_H, 0),
    ("zone_to_nid", "static inline int zone_to_nid(const struct zone *zone)", 0, MMZONE_H, 0),
    # --- mm/memblock.c region walk + DRAM start.
    ("__next_mem_pfn_range", "void __init_memblock __next_mem_pfn_range(int *idx, int nid,", 0, MEMBLOCK_C, 0),
    ("memblock_start_of_DRAM", "phys_addr_t __init_memblock memblock_start_of_DRAM(void)", 0, MEMBLOCK_C, 0),
    # --- arch zone limits (x86).
    ("arch_zone_limits_init", "void __init arch_zone_limits_init(unsigned long *max_zone_pfns)", 0, INIT_C, 0),
    # --- the e820 last_pfn walk (the print is captured by the harness
    # pr_info stub — the dump uses NUMERIC P records; the zero-value
    # glibc-divergence domain is thereby avoided, recorded).
    ("e820__end_ram_pfn", "__init static unsigned long e820__end_ram_pfn(unsigned long limit_pfn)", 0, E820_C, 0),
    # the two wrappers (e820.c:896-904) — the setup.c call sites.
    ("e820__end_of_ram_pfn", "__init unsigned long e820__end_of_ram_pfn(void)", 0, E820_C, 0),
    ("e820__end_of_low_ram_pfn", "__init unsigned long e820__end_of_low_ram_pfn(void)", 0, E820_C, 0),
    # --- mm_init.c span/absent/present + node range (dependency order).
    ("__absent_pages_in_range", "static unsigned long __init __absent_pages_in_range(int nid,", 0, MM_INIT_C, 0),
    ("zone_absent_pages_in_node", "static unsigned long __init zone_absent_pages_in_node(int nid,", 0, MM_INIT_C, 0),
    ("adjust_zone_range_for_zone_movable", "static void __init adjust_zone_range_for_zone_movable(int nid,", 0, MM_INIT_C, 0),
    ("zone_spanned_pages_in_node", "static unsigned long __init zone_spanned_pages_in_node(int nid,", 0, MM_INIT_C, 0),
    ("calculate_node_totalpages", "static void __init calculate_node_totalpages(struct pglist_data *pgdat,", 0, MM_INIT_C, 0),
    ("get_pfn_range_for_nid", "void __init get_pfn_range_for_nid(unsigned int nid,", 0, MM_INIT_C, 0),
    # --- the memmap walk chain (init_unavailable before its callers).
    ("init_unavailable_range", "static void __init init_unavailable_range(unsigned long spfn,", 0, MM_INIT_C, 0),
    ("memmap_init_zone_range", "static void __init memmap_init_zone_range(struct zone *zone,", 0, MM_INIT_C, 0),
    ("memmap_init", "static void __init memmap_init(void)", 0, MM_INIT_C, 0),
    # --- M-B.10 zonelist window (design §3.9 D14; dependency order:
    # the iterator core before its macro users; the zoneref writers
    # before build_zonerefs_node; find_next_best_node before
    # build_zonelists).
    ("zone_in_nodemask", "static inline bool zone_in_nodemask(const struct zone *zone,", 0, MM_ZONE_C, 0),
    ("__next_zones_zonelist", "struct zoneref *__next_zones_zonelist(struct zoneref *z,", 0, MM_ZONE_C, 0),
    ("gfp_zone", "static inline enum zone_type gfp_zone(gfp_t flags)", 0, GFP_H, 0),
    ("zoneref_set_zone", "static void zoneref_set_zone(struct zone *zone, struct zoneref *zoneref)", 0, PAGE_ALLOC_C, 0),
    ("check_highest_zone", "static inline void check_highest_zone(enum zone_type k)", 0, MEMPOLICY_H, 0),
    ("build_zonerefs_node", "static int build_zonerefs_node(pg_data_t *pgdat, struct zoneref *zonerefs)", 0, PAGE_ALLOC_C, 0),
    ("build_zonelists_in_node_order", "static void build_zonelists_in_node_order(pg_data_t *pgdat, int *node_order,", 0, PAGE_ALLOC_C, 0),
    ("build_thisnode_zonelists", "static void build_thisnode_zonelists(pg_data_t *pgdat)", 0, PAGE_ALLOC_C, 0),
    ("find_next_best_node", "int find_next_best_node(int node, nodemask_t *used_node_mask)", 0, PAGE_ALLOC_C, 0),
    # occurrence 0 = the CONFIG_NUMA=y variant (:5992; the !NUMA twin
    # at :6048 is config-dead — the reference defconfig has NUMA=y).
    ("build_zonelists", "static void build_zonelists(pg_data_t *pgdat)", 0, PAGE_ALLOC_C, 0),
    ("nr_free_zone_pages", "static unsigned long nr_free_zone_pages(int offset)", 0, PAGE_ALLOC_C, 0),
    ("str_on_off", "static inline const char *str_on_off(bool v)", 0, STRING_CHOICES_H, 0),
]

# The ONLY IS_ENABLED option the fragments may reference (the harness
# defines IS_ENABLED(option) = 1 — valid only while every fragment use
# is CONFIG_SPARSEMEM_VMEMMAP = y per the reference defconfig; a drift
# adding another config check fails this assertion loudly).
ALLOWED_IS_ENABLED = "IS_ENABLED(CONFIG_SPARSEMEM_VMEMMAP)"

# M-B.10 (design §3.9 D14): the gfp_zone offset derivation — the
# GFP_ZONE_TABLE entry for the GFP_HIGHUSER_MOVABLE zone-bits
# (___GFP_HIGHMEM|___GFP_MOVABLE = 0xa) MUST be ZONE_MOVABLE. The
# harness copies the table (gfp.h:106-116); this assertion pins the
# entry the mirror's offset constant depends on against the frozen
# text (a drift fails the oracle build loudly).
GFP_TABLE_MOVABLE_ENTRY = "(ZONE_MOVABLE << (___GFP_MOVABLE | ___GFP_HIGHMEM) * GFP_ZONES_SHIFT)"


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

    # IS_ENABLED assertion (harness simplification validity).
    for it in items:
        text = it["text"]
        pos = 0
        while True:
            pos = text.find("IS_ENABLED(", pos)
            if pos < 0:
                break
            end = text.find(")", pos)
            use = text[pos:end + 1]
            if use != ALLOWED_IS_ENABLED:
                sys.exit(f"FATAL: {it['label']}: unexpected IS_ENABLED use "
                         f"{use!r} — the harness IS_ENABLED=1 simplification "
                         f"is only valid for {ALLOWED_IS_ENABLED}")
            pos = end + 1

    # M-B.10: the GFP_ZONE_TABLE 0xa entry assertion (design §3.9 D14 —
    # the gfp_zone offset the zonelist window derivation depends on).
    gfp_lines = read_source(GFP_H)
    hits = [l for l in gfp_lines if GFP_TABLE_MOVABLE_ENTRY in l]
    if len(hits) != 1:
        sys.exit(f"FATAL: GFP_ZONE_TABLE movable-entry anchor matched "
                 f"{len(hits)} lines (expected exactly 1): "
                 f"{GFP_TABLE_MOVABLE_ENTRY!r}")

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
        "is_enabled_assertion": ALLOWED_IS_ENABLED,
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
