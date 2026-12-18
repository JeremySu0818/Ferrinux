#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.11b buddy boot-free-path oracle generator — extracts the
baseline fragments used by the oracle harness from the FROZEN reference
tree.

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
the oracle build loudly). The following are harness copies/stubs with
citations in oracle_main.c:
  - __free_pages_prepare (page_alloc.c:1331-1476): the full body drags
    in the folio/HWPoison/compound/memcg/kasan/page-owner/pgalloc-tag/
    debug-locks machinery — every bad-state branch is COLD for
    boot-fresh pages (no PageTail/HWPoison/compound/mlocked pages exist
    pre-consumer; is_check_pages_enabled() static key OFF — no
    check_pages param, §3.8 D9 family; memcg_kmem_online false). The
    harness copy implements the boot-LIVE state effects (the
    PAGE_FLAGS_CHECK_AT_PREP clears, private reset, the tail loop) and
    returns true; the cold branches are cited inline. (Design §3.10
    step 7 — the M-B.11b verify-list item resolved 2026-12-17.)
  - task_capc: current->capture_control on the boot task is NULL
    (kcompactd starts later — page_alloc_init_late, late_initcall);
    the COMPACTION=y version is extracted (occurrence 0) and reads the
    harness `current` stub. compaction_capture (extracted, occurrence 0)
    short-circuits on !capc.
  - kmsan_memblock_free_pages: KMSAN unset — the include/linux/
    kmsan-checks.h stub returns true.
  - memblock_clear_hotplug/memsetclr machinery: the corpus regions carry
    flags 0 (the reservation-flows B-line precedent) — the clear is a
    no-op; the caller (free_low_memory_core_early) ignores the return.
  - memmap_init_reserved_pages: no NOMAP regions in the corpus -> the
    range walker never fires; memblock_set_node is the single-node nid
    bookkeeping (recorded out-of-slice).
  - memblock_clear_kho_scratch_only: CONFIG_MEMBLOCK_KHO_SCRATCH unset
    (memblock.h:622 empty stub).
  - page_contains_unaccepted: UNACCEPTED_MEMORY unset (page_alloc.c:
    8133-8136 returns false).
  - free_unused_memmap IS extracted — its early return
    (!IS_ENABLED(CONFIG_HAVE_ARCH_PFN_VALID) ||
    IS_ENABLED(CONFIG_SPARSEMEM_VMEMMAP)) is config-provable NO-OP
    (VMEMMAP = y, reference defconfig) and the IS_ENABLED assertion
    below pins the config values.
  - The free_area_init span loop (mm_init.c:1761-1786 core) is a
    harness copy (the full function drags in the node machinery +
    prints — the zone-memmap precedent); arch_zone_limits_init IS
    extracted.

Fragment set = the boot free-path chain (design
docs/design/x86-memory-slice.md §3.10): the memmap walk (zone
assignment + pageblock migratetype init + hole/tail unavailable
ranges), the zone-list init, the memblock free chain
(memblock_free_all -> free_low_memory_core_early -> __free_memory_core
-> __free_pages_memory -> memblock_free_pages -> __free_pages_core ->
__free_pages_ok -> free_one_page -> split_large_buddy ->
__free_one_page), the buddy-lookup inlines, the pageblock migratetype
machinery, and the free-range walk engine (__next_mem_range).

The oracle is TEST-ONLY tooling: compiled host-side; nothing here
enters the kernel build (AGENTS.md implementation constraints).
"""

import argparse
import hashlib
import json
import os
import re
import sys
from datetime import datetime, timezone

REF_CONFIG_DEFAULT = ("/home/jeremy/ferrinux-ref/builds/"
                      "defconfig-20261217T021654Z/.config")

MEMBLOCK_H = "include/linux/memblock.h"
MEMBLOCK_C = "mm/memblock.c"
MM_INIT_C = "mm/mm_init.c"
MMZONE_H = "include/linux/mmzone.h"
INIT_C = "arch/x86/mm/init.c"
PAGE_ALLOC_H = "mm/page_alloc.h"
PAGE_ALLOC_C = "mm/page_alloc.c"
MM_H = "include/linux/mm.h"

# Fragments to extract, in DEPENDENCY ORDER (C requires definition
# before use). Each entry: (label, anchor substring, pre_lines, source
# file relative to the tree root, occurrence). `pre_lines` covers
# signatures whose declaration spans multiple lines. `occurrence`
# selects the Nth anchor match (0-based): occurrence=0 for
# task_capc/compaction_capture selects the CONFIG_COMPACTION=y versions
# (reference defconfig COMPACTION=y; the !COMPACTION twins at
# page_alloc.c:780/783 are config-dead).
FUNCTIONS = [
    # --- leaf accessors (mm.h / mmzone.h / memblock.h inlines).
    ("totalram_pages_add", "static inline void totalram_pages_add(long count)", 0, MM_H, 0),
    ("populated_zone", "static inline bool populated_zone(const struct zone *zone)", 0, MMZONE_H, 0),
    ("zone_to_nid", "static inline int zone_to_nid(const struct zone *zone)", 0, MMZONE_H, 0),
    ("valid_section", "static inline int valid_section(const struct mem_section *section)", 0, MMZONE_H, 0),
    ("early_section", "static inline int early_section(const struct mem_section *section)", 0, MMZONE_H, 0),
    ("first_valid_pfn", "static inline unsigned long first_valid_pfn(unsigned long pfn, unsigned long end_pfn)", 0, MMZONE_H, 0),
    ("next_valid_pfn", "static inline unsigned long next_valid_pfn(unsigned long pfn, unsigned long end_pfn)", 0, MMZONE_H, 0),
    ("migratetype_is_mergeable", "static inline bool migratetype_is_mergeable(int mt)", 0, MMZONE_H, 0),
    ("memblock_get_region_node", "int memblock_get_region_node(const struct memblock_region *r)", 0, MEMBLOCK_H, 0),
    # --- page_alloc.h buddy-lookup inlines (dependency order).
    ("buddy_order", "static inline unsigned int buddy_order(struct page *page)", 0, PAGE_ALLOC_H, 0),
    ("page_is_buddy", "static inline bool page_is_buddy(struct page *page, struct page *buddy,", 0, PAGE_ALLOC_H, 0),
    # occurrence=1: the anchor matches the signature CONTINUATION line
    # (the declaration spans two lines — pre_lines=1 prepends
    # "static inline unsigned long").
    ("__find_buddy_pfn", "__find_buddy_pfn(unsigned long page_pfn, unsigned int order)", 1, PAGE_ALLOC_H, 0),
    ("find_buddy_page_pfn", "static inline struct page *find_buddy_page_pfn(struct page *page,", 0, PAGE_ALLOC_H, 0),
    # --- page_alloc.c: pageblock migratetype machinery (the SPARSEMEM
    # usemap path; MEMORY_ISOLATION/CMA ifdefs config-excluded).
    ("get_pageblock_bitmap", "static inline unsigned long *get_pageblock_bitmap(const struct page *page,", 0, PAGE_ALLOC_C, 0),
    ("pfn_to_bitidx", "static inline int pfn_to_bitidx(const struct page *page, unsigned long pfn)", 0, PAGE_ALLOC_C, 0),
    ("get_pfnblock_bitmap_bitidx", "get_pfnblock_bitmap_bitidx(const struct page *page, unsigned long pfn,", 1, PAGE_ALLOC_C, 0),
    ("__get_pfnblock_flags_mask", "static unsigned long __get_pfnblock_flags_mask(const struct page *page,", 0, PAGE_ALLOC_C, 0),
    ("get_pfnblock_migratetype", "get_pfnblock_migratetype(const struct page *page, unsigned long pfn)", 1, PAGE_ALLOC_C, 0),
    ("__set_pfnblock_flags_mask", "static void __set_pfnblock_flags_mask(struct page *page, unsigned long pfn,", 0, PAGE_ALLOC_C, 0),
    ("set_pageblock_migratetype", "static void set_pageblock_migratetype(struct page *page,", 0, PAGE_ALLOC_C, 0),
    ("init_pageblock_migratetype", "void __meminit init_pageblock_migratetype(struct page *page,", 0, PAGE_ALLOC_C, 0),
    # --- page_alloc.c: compaction capture (boot: capc NULL) + the
    # freelist accounting/insert/delete + the range-change + merge core.
    ("task_capc", "static inline struct capture_control *task_capc(struct zone *zone)", 0, PAGE_ALLOC_C, 0),
    ("compaction_capture", "compaction_capture(struct capture_control *capc, struct page *page,", 1, PAGE_ALLOC_C, 0),
    ("account_freepages", "static inline void account_freepages(struct zone *zone, int nr_pages,", 0, PAGE_ALLOC_C, 0),
    ("set_buddy_order", "static inline void set_buddy_order(struct page *page, unsigned int order)", 0, PAGE_ALLOC_C, 0),
    ("__add_to_free_list", "static inline void __add_to_free_list(struct page *page, struct zone *zone,", 0, PAGE_ALLOC_C, 0),
    ("__del_page_from_free_list", "static inline void __del_page_from_free_list(struct page *page, struct zone *zone,", 0, PAGE_ALLOC_C, 0),
    ("change_pageblock_range", "static void change_pageblock_range(struct page *pageblock_page,", 0, PAGE_ALLOC_C, 0),
    ("buddy_merge_likely", "buddy_merge_likely(unsigned long pfn, unsigned long buddy_pfn,", 1, PAGE_ALLOC_C, 0),
    ("__free_one_page", "static inline void __free_one_page(struct page *page,", 0, PAGE_ALLOC_C, 0),
    ("split_large_buddy", "static void split_large_buddy(struct zone *zone, struct page *page,", 0, PAGE_ALLOC_C, 0),
    ("add_page_to_zone_llist", "static void add_page_to_zone_llist(struct zone *zone, struct page *page,", 0, PAGE_ALLOC_C, 0),
    ("free_one_page", "static void free_one_page(struct zone *zone, struct page *page,", 0, PAGE_ALLOC_C, 0),
    # occurrence=1: the forward-declaration block at :216 matches the
    # anchor first; the DEFINITION is at :1608.
    ("__free_pages_ok", "static void __free_pages_ok(struct page *page, unsigned int order,", 0, PAGE_ALLOC_C, 1),
    ("__free_pages_core", "void __meminit __free_pages_core(struct page *page, unsigned int order,", 0, PAGE_ALLOC_C, 0),
    # --- memblock.c: the region walks (the memmap walk + the free-range
    # engine read them; dependency before the mm_init.c fragments).
    ("should_skip_region", "static bool should_skip_region(struct memblock_type *type,", 0, MEMBLOCK_C, 0),
    ("__next_mem_range", "void __next_mem_range(u64 *idx, int nid, enum memblock_flags flags,", 0, MEMBLOCK_C, 0),
    ("__next_mem_pfn_range", "void __init_memblock __next_mem_pfn_range(int *idx, int nid,", 0, MEMBLOCK_C, 0),
    ("memblock_start_of_DRAM", "phys_addr_t __init_memblock memblock_start_of_DRAM(void)", 0, MEMBLOCK_C, 0),
    # --- mm_init.c: zone-list init + the memmap walk + the memblock
    # free entry.
    ("zone_init_free_lists", "static void __meminit zone_init_free_lists(struct zone *zone)", 0, MM_INIT_C, 0),
    ("init_currently_empty_zone", "void __meminit init_currently_empty_zone(struct zone *zone,", 0, MM_INIT_C, 0),
    ("init_unavailable_range", "static void __init init_unavailable_range(unsigned long spfn,", 0, MM_INIT_C, 0),
    ("memmap_init_range", "void __meminit memmap_init_range(unsigned long size, int nid, unsigned long zone,", 0, MM_INIT_C, 0),
    ("memmap_init_zone_range", "static void __init memmap_init_zone_range(struct zone *zone,", 0, MM_INIT_C, 0),
    ("memmap_init", "static void __init memmap_init(void)", 0, MM_INIT_C, 0),
    ("memblock_free_pages", "void __init memblock_free_pages(unsigned long pfn, unsigned int order)", 0, MM_INIT_C, 0),
    # --- memblock.c: the boot free chain (dependency order).
    ("free_unused_memmap", "static void __init free_unused_memmap(void)", 0, MEMBLOCK_C, 0),
    ("__free_pages_memory", "static void __init __free_pages_memory(unsigned long start, unsigned long end)", 0, MEMBLOCK_C, 0),
    ("__free_memory_core", "static unsigned long __init __free_memory_core(phys_addr_t start,", 0, MEMBLOCK_C, 0),
    ("reset_node_managed_pages", "static void __init reset_node_managed_pages(pg_data_t *pgdat)", 0, MEMBLOCK_C, 0),
    ("free_low_memory_core_early", "static unsigned long __init free_low_memory_core_early(void)", 0, MEMBLOCK_C, 0),
    ("reset_all_zones_managed_pages", "void __init reset_all_zones_managed_pages(void)", 0, MEMBLOCK_C, 0),
    ("memblock_free_all", "void __init memblock_free_all(void)", 0, MEMBLOCK_C, 0),
    # --- arch zone limits (x86).
    ("arch_zone_limits_init", "void __init arch_zone_limits_init(unsigned long *max_zone_pfns)", 0, INIT_C, 0),
]

# The IS_ENABLED options the fragments may reference, with the required
# reference-defconfig value (0/1). The harness defines
# IS_ENABLED(option) = _enabled_##option with these constants; the
# assertion below (a) proves every fragment use is in this set and
# (b) pins each value against the reference .config (a drift fails
# loudly — the initrd-oracle/reservation-flows precedent).
ALLOWED_IS_ENABLED = {
    "CONFIG_SPARSEMEM_VMEMMAP": 1,
    "CONFIG_HAVE_ARCH_PFN_VALID": 0,
    "CONFIG_MEMORY_HOTPLUG": 0,
    "CONFIG_HIGHMEM": 0,
    "CONFIG_DEFERRED_STRUCT_PAGE_INIT": 0,
}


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


def parse_ref_config(path):
    """Parse the reference .config into {CONFIG_X: 0/1} for the
    IS_ENABLED assertion (y/m -> 1; 'is not set' -> 0; absent -> 0)."""
    vals = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            m = re.match(r"^(CONFIG_[A-Z0-9_]+)=(.*)$", line)
            if m:
                vals[m.group(1)] = 1 if m.group(2) in ("y", "m") else 0
            else:
                m = re.match(r"^# (CONFIG_[A-Z0-9_]+) is not set$", line)
                if m:
                    vals[m.group(1)] = 0
    return vals


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--ref", default="/home/jeremy/ferrinux-ref/linux",
                    help="frozen reference tree root")
    ap.add_argument("--config", default=REF_CONFIG_DEFAULT,
                    help="reference .config (the IS_ENABLED value pin)")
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

    # IS_ENABLED assertion (harness simplification validity): every
    # fragment use must be in ALLOWED_IS_ENABLED, and each option's
    # value must match the reference .config.
    ref_cfg = parse_ref_config(args.config)
    for it in items:
        text = it["text"]
        pos = 0
        while True:
            pos = text.find("IS_ENABLED(", pos)
            if pos < 0:
                break
            end = text.find(")", pos)
            use = text[pos + len("IS_ENABLED("):end]
            if use not in ALLOWED_IS_ENABLED:
                sys.exit(f"FATAL: {it['label']}: unexpected IS_ENABLED use "
                         f"{use!r} — the harness config set is "
                         f"{sorted(ALLOWED_IS_ENABLED)}")
            want = ALLOWED_IS_ENABLED[use]
            got = ref_cfg.get(use, 0)
            if got != want:
                sys.exit(f"FATAL: {it['label']}: IS_ENABLED({use}) harness "
                         f"value {want} != reference .config value {got}")
            pos = end + 1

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
        "ref_config": args.config,
        "generator": os.path.abspath(__file__),
        "extraction": "anchor line -> first '{' -> brace-balanced end; "
                      "pre_lines prepended for multi-line signatures",
        "is_enabled_assertion": {k: v for k, v in
                                 sorted(ALLOWED_IS_ENABLED.items())},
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
