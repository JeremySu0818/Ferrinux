#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.11c-c buddy ALLOCATION-path oracle generator — extracts the
baseline fragments used by the allocation oracle harness from the
FROZEN reference tree.

Provenance model: identical to the buddy-free generator (AGENTS.md:
the original implementation defines the specification; differential
experiments are the resolution mechanism):
  - Source: /home/jeremy/ferrinux-ref/linux (frozen read-only, v7.3.9,
    commit d88db0afbbce). Extraction reads only.
  - Anchors: unique signature substrings; the Nth match (0-based
    `occurrence`) is selected. Zero-match / short-match = loud failure.
  - Extraction: anchor line -> first '{' -> brace-balanced end.
  - Every fragment is recorded (anchor, start/end line, sha256) in
    provenance.json.

REUSE: the buddy-free generator (../buddy-free/generate_oracle.py) is
imported as a module — its helper functions (find_nth/brace_balance/
extract/parse_ref_config), its FREE-chain FUNCTIONS list (the layout-
back corpus family runs the boot free path first — design §3.10 D22
family 1), and its base ALLOWED_IS_ENABLED set are reused verbatim.
The ALLOC_FUNCTIONS list below adds the allocation chain (design §3.10
D22 family 2 + the rmqueue chain of the M-B.11c-b Rust model).

ALLOC fragment set (dependency order — C requires definition before
use; the bf free chain is emitted FIRST, then this list):
  - mmzone.h inlines: zone_end_pfn, wmark_pages, high_wmark_pages,
    zone_spans_pfn (the zone-geometry/watermark primitives).
  - page_alloc.h inlines: free_area_empty, gfp_migratetype.
  - gfp.h inline: gfp_zone (the GFP_ZONE_TABLE lookup).
  - page_alloc.c the allocation chain: order_to_pindex/
    pcp_allowed_order (the pcp gates), move_to_free_list/
    __del_page_from_free_list/del_page_from_free_list/
    get_page_from_free_area (the list primitives — __del_page_from_
    free_list and account_freepages/__add_to_free_list/
    set_buddy_order/change_pageblock_range/the pageblock-mt machinery
    come from the bf chain — NO duplicate extraction), expand/
    page_del_and_expand, __rmqueue_smallest, __move_freepages_block/
    prep_move_freepages_block/move_freepages_block, boost_watermark,
    should_try_claim_block/find_suitable_fallback/try_to_claim_block/
    __rmqueue_claim/__rmqueue_steal/__rmqueue/rmqueue_bulk, rmqueue_
    buddy/nr_pcp_alloc/__rmqueue_pcplist/rmqueue_pcplist/rmqueue, the
    watermark family (__zone_watermark_unusable_free/__zone_watermark_
    ok/zone_watermark_ok/zone_watermark_fast).
  - get_page_from_freelist (:3829-4015) is NOT extracted: the full
    body drags in the zonelist iterator + cpusets + node_reclaim +
    cond_accept_memory + deferred_pages + prep_new_page + zone_
    statistics machinery. The harness copy (oracle_main.c) implements
    the RECORDED boot reduction (design §3.10 :1484-1499): watermarks
    0 (postcore init_per_zone_wmark_min) + lowmem_reserve 0 (same) +
    nr_free_highatomic 0 -> the walk reduces to the FIRST zone (in
    zonelist order, zone_idx <= highest_zoneidx) whose rmqueue returns
    non-NULL — the watermark check is observationally equivalent
    (watermark-fail => no block of the requested order exists => rmqueue
    fails; recorded in the harness citation). The buddy-free precedent
    (__free_pages_prepare / free_area_init span-loop harness copies).

The oracle is TEST-ONLY tooling: compiled host-side; nothing here
enters the kernel build (AGENTS.md implementation constraints).
"""

import argparse
import hashlib
import importlib.util
import json
import os
import sys
from datetime import datetime, timezone

# --- import the buddy-free generator as a module (helpers + the
# free-chain FUNCTIONS list + the base IS_ENABLED set). ---------------
_HERE = os.path.dirname(os.path.abspath(__file__))
_BF_GEN = os.path.join(_HERE, os.pardir, "buddy-free", "generate_oracle.py")
_spec = importlib.util.spec_from_file_location("buddy_free_generate_oracle",
                                               os.path.abspath(_BF_GEN))
bf = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(bf)

REF_CONFIG_DEFAULT = bf.REF_CONFIG_DEFAULT

MEMBLOCK_H = "include/linux/memblock.h"
MEMBLOCK_C = "mm/memblock.c"
MM_INIT_C = "mm/mm_init.c"
MMZONE_H = "include/linux/mmzone.h"
INIT_C = "arch/x86/mm/init.c"
PAGE_ALLOC_H = "mm/page_alloc.h"
PAGE_ALLOC_C = "mm/page_alloc.c"
MM_H = "include/linux/mm.h"
GFP_H = "include/linux/gfp.h"
# M-B.12c: mm/internal.h — set_page_refcounted (the Q-success refcount
# set; the harness line mirrors __alloc_pages_noprof :5563-5564).
INTERNAL_H = "mm/internal.h"

# Allocation-chain fragments (dependency order; NO label may collide
# with a bf.FUNCTIONS label — __del_page_from_free_list/
# account_freepages/__add_to_free_list/set_buddy_order/
# change_pageblock_range/the pageblock-mt machinery/buddy_order/
# page_is_buddy/find_buddy_page_pfn come from the bf chain).
# Entry: (label, anchor substring, pre_lines, source file, occurrence).
ALLOC_FUNCTIONS = [
    # --- mmzone.h zone-geometry + watermark inlines (the alloc
    # fragments reference them; dependency before page_alloc.c).
    ("zone_end_pfn",
     "static inline unsigned long zone_end_pfn(const struct zone *zone)",
     0, MMZONE_H, 0),
    ("wmark_pages",
     "static inline unsigned long wmark_pages(const struct zone *z,",
     0, MMZONE_H, 0),
    ("high_wmark_pages",
     "static inline unsigned long high_wmark_pages(const struct zone *z)",
     0, MMZONE_H, 0),
    ("zone_spans_pfn",
     "static inline bool zone_spans_pfn(const struct zone *zone, unsigned long pfn)",
     0, MMZONE_H, 0),
    # --- page_alloc.h inlines.
    ("free_area_empty",
     "static inline bool free_area_empty(struct free_area *area, int migratetype)",
     0, PAGE_ALLOC_H, 0),
    ("gfp_migratetype",
     "static inline int gfp_migratetype(const gfp_t gfp_flags)",
     0, PAGE_ALLOC_H, 0),
    # --- gfp.h: the GFP_ZONE_TABLE lookup.
    ("gfp_zone",
     "static inline enum zone_type gfp_zone(gfp_t flags)",
     0, GFP_H, 0),
    # --- page_alloc.c: the pcp gates (dependency: __rmqueue_smallest's
    # trace argument + rmqueue's entry call them).
    ("order_to_pindex",
     "static inline unsigned int order_to_pindex(int migratetype, int order)",
     0, PAGE_ALLOC_C, 0),
    ("pcp_allowed_order",
     "static inline bool pcp_allowed_order(unsigned int order)",
     0, PAGE_ALLOC_C, 0),
    # --- page_alloc.c: the list primitives (move_to_free_list/
    # __del_page_from_free_list/del_page_from_free_list/
    # get_page_from_free_area — __del_page_from_free_list is NOT in
    # this list: the bf chain already extracts it).
    ("move_to_free_list",
     "static inline void move_to_free_list(struct page *page, struct zone *zone,",
     0, PAGE_ALLOC_C, 0),
    ("del_page_from_free_list",
     "static inline void del_page_from_free_list(struct page *page, struct zone *zone,",
     0, PAGE_ALLOC_C, 0),
    ("get_page_from_free_area",
     "static inline struct page *get_page_from_free_area(struct free_area *area,",
     0, PAGE_ALLOC_C, 0),
    # --- page_alloc.c: the expand pair.
    ("expand",
     "static inline unsigned int expand(struct zone *zone, struct page *page, int low,",
     0, PAGE_ALLOC_C, 0),
    ("page_del_and_expand",
     "static __always_inline void page_del_and_expand(struct zone *zone,",
     0, PAGE_ALLOC_C, 0),
    # --- page_alloc.c: the rmqueue chain (line order = dependency
    # order: smallest -> block-move -> claim/steal -> __rmqueue ->
    # bulk -> the workers -> the watermark family).
    ("__rmqueue_smallest",
     "struct page *__rmqueue_smallest(struct zone *zone, unsigned int order,",
     1, PAGE_ALLOC_C, 0),
    ("__move_freepages_block",
     "static int __move_freepages_block(struct zone *zone, unsigned long start_pfn,",
     0, PAGE_ALLOC_C, 0),
    ("prep_move_freepages_block",
     "static bool prep_move_freepages_block(struct zone *zone, struct page *page,",
     0, PAGE_ALLOC_C, 0),
    ("move_freepages_block",
     "static int move_freepages_block(struct zone *zone, struct page *page,",
     0, PAGE_ALLOC_C, 0),
    ("boost_watermark",
     "static inline bool boost_watermark(struct zone *zone)",
     0, PAGE_ALLOC_C, 0),
    ("should_try_claim_block",
     "static bool should_try_claim_block(unsigned int order, int start_mt)",
     0, PAGE_ALLOC_C, 0),
    # occurrence/pre: the signature spans `enum fallback_result` + the
    # parameter lines (the declaration in page_alloc.h:297-299 is a
    # DIFFERENT file — the anchor is unique within page_alloc.c).
    ("find_suitable_fallback",
     "find_suitable_fallback(struct free_area *area, unsigned int order,",
     1, PAGE_ALLOC_C, 0),
    ("try_to_claim_block",
     "try_to_claim_block(struct zone *zone, struct page *page,",
     1, PAGE_ALLOC_C, 0),
    ("__rmqueue_claim",
     "__rmqueue_claim(struct zone *zone, int order, int start_migratetype,",
     1, PAGE_ALLOC_C, 0),
    ("__rmqueue_steal",
     "__rmqueue_steal(struct zone *zone, int order, int start_migratetype)",
     1, PAGE_ALLOC_C, 0),
    ("__rmqueue",
     "__rmqueue(struct zone *zone, unsigned int order, int migratetype,",
     1, PAGE_ALLOC_C, 0),
    ("rmqueue_bulk",
     "static int rmqueue_bulk(struct zone *zone, unsigned int order,",
     0, PAGE_ALLOC_C, 0),
    ("rmqueue_buddy",
     "struct page *rmqueue_buddy(struct zone *preferred_zone, struct zone *zone,",
     1, PAGE_ALLOC_C, 0),
    ("nr_pcp_alloc",
     "static int nr_pcp_alloc(struct per_cpu_pages *pcp, struct zone *zone, int order)",
     0, PAGE_ALLOC_C, 0),
    ("__rmqueue_pcplist",
     "struct page *__rmqueue_pcplist(struct zone *zone, unsigned int order,",
     1, PAGE_ALLOC_C, 0),
    ("rmqueue_pcplist",
     "static struct page *rmqueue_pcplist(struct zone *preferred_zone,",
     0, PAGE_ALLOC_C, 0),
    # pre_lines=2: the `__no_sanitize_memory` + `static inline` lines.
    ("rmqueue",
     "struct page *rmqueue(struct zone *preferred_zone,",
     2, PAGE_ALLOC_C, 0),
    # --- page_alloc.c: the watermark family.
    ("__zone_watermark_unusable_free",
     "static inline long __zone_watermark_unusable_free(struct zone *z,",
     0, PAGE_ALLOC_C, 0),
    ("__zone_watermark_ok",
     "bool __zone_watermark_ok(struct zone *z, unsigned int order, unsigned long mark,",
     0, PAGE_ALLOC_C, 0),
    ("zone_watermark_ok",
     "bool zone_watermark_ok(struct zone *z, unsigned int order, unsigned long mark,",
     0, PAGE_ALLOC_C, 0),
    ("zone_watermark_fast",
     "static inline bool zone_watermark_fast(struct zone *z, unsigned int order,",
     0, PAGE_ALLOC_C, 0),
]

# M-B.12c — the RUNTIME free chain (the W-record differential; design
# §3.11.2). Dependency order: the refcount entry → the pcp gates →
# the commit/drain → the frozen entry. The fragments reference the
# bf chain (__free_one_page/free_one_page/split_large_buddy/
# add_page_to_zone_llist/the pageblock-mt machinery/the list
# primitives) + the alloc chain (order_to_pindex/pcp_allowed_order/
# nr_pcp_alloc's siblings) — emitted AFTER both (C: definition before
# use). The harness models (oracle_main.c — recorded): PageHead/
# PageTail (never — no compound pages in the slice), page_ref_count/
# page_ref_dec_and_test (the plain-count model — the atomic/
# tracepoint machinery recorded), struct alloc_tag + pgalloc_tag_get/
# pgalloc_tag_sub_pages (the PAGE_ALLOC_TRACKING family stubs),
# smp_processor_id (0 — single CPU), guard(spinlock_irqsave) (the
# single-threaded no-op model), list_last_entry (the list.h copy),
# PCPF_PREV_FREE_HIGH_ORDER/PCPF_FREE_HIGH_BATCH (mmzone.h:843-844).
RUNTIME_FREE_FUNCTIONS = [
    # --- mm.h: the refcount entry (put_page_testzero — the W record's
    # drop; the VM_BUG_ON(count==0) no-op precedent + the
    # page_ref_dec_and_test harness model).
    ("put_page_testzero",
     "static inline int put_page_testzero(struct page *page)",
     0, MM_H, 0),
    # --- mm/internal.h: the Q-success refcount set (the harness line
    # mirrors __alloc_pages_noprof :5563-5564 — the harness bypasses
    # __alloc_pages_noprof; set_page_refcounted = set_page_count(1) +
    # the VM_BUG_ON family no-op precedent).
    ("set_page_refcounted",
     "static inline void set_page_refcounted(struct page *page)",
     0, INTERNAL_H, 0),
    # --- page_alloc.c: the pindex inverse (free_pcppages_bulk's order
    # derivation; the THP branch dead — IS_ENABLED pin).
    ("pindex_to_order",
     "static inline int pindex_to_order(unsigned int pindex)",
     0, PAGE_ALLOC_C, 0),
    # --- page_alloc.c: the drain-gate helpers (nr_pcp_high's clamp +
    # the !high early return; nr_pcp_free's boot-pageset branch —
    # the D19 free-side pass-through; M-B.12a §3.11 resolution 2).
    ("nr_pcp_high",
     "static int nr_pcp_high(struct per_cpu_pages *pcp, struct zone *zone,",
     0, PAGE_ALLOC_C, 0),
    ("nr_pcp_free",
     "static int nr_pcp_free(struct per_cpu_pages *pcp, int batch, int high, bool free_high)",
     0, PAGE_ALLOC_C, 0),
    # --- page_alloc.c: the pcp drain (the round-robin + the per-page
    # __free_one_page — the mt RE-READ at drain time :1523; the
    # guard(spinlock_irqsave) harness model).
    ("free_pcppages_bulk",
     "static void free_pcppages_bulk(struct zone *zone, int count,",
     0, PAGE_ALLOC_C, 0),
    # --- page_alloc.c: the pcp commit (the alloc_factor >>= 1 + the
    # pindex commit + the free_high/PCPF tracking + the free_count
    # accumulation + the drain gate/loop — the state-only landing,
    # M-B.12a resolution 3).
    ("free_frozen_page_commit",
     "static bool free_frozen_page_commit(struct zone *zone,",
     0, PAGE_ALLOC_C, 0),
    # --- page_alloc.c: the frozen chain entry (the pcp_allowed_order
    # gate + the prepare + the mt clamp + the FPI_NOLOCK llist dead +
    # the trylock/commit).
    ("__free_frozen_pages",
     "static void __free_frozen_pages(struct page *page, unsigned int order,",
     0, PAGE_ALLOC_C, 0),
    # --- page_alloc.c: the W record's baseline entry (___free_pages —
    # the put_page_testzero dispatch; the compound-tail loop dead —
    # no compound pages; the pgalloc_tag stubs).
    ("___free_pages",
     "static void ___free_pages(struct page *page, unsigned int order,",
     0, PAGE_ALLOC_C, 0),
]

# The IS_ENABLED options the fragments may reference: the bf base set
# PLUS the alloc-chain additions (CONFIG_CMA — __rmqueue's IS_ENABLED
# gate; CONFIG_TRANSPARENT_HUGEPAGE — order_to_pindex's IS_ENABLED
# gate; M-B.12c: pindex_to_order's THP branch — the SAME option). Both
# unset in the reference config (the assertion below pins every value
# against the reference .config — loud failure on drift).
ALLOWED_IS_ENABLED = dict(bf.ALLOWED_IS_ENABLED)
ALLOWED_IS_ENABLED.update({
    "CONFIG_CMA": 0,
    "CONFIG_TRANSPARENT_HUGEPAGE": 0,
})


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
    # The free chain FIRST (bf.FUNCTIONS — dependency order within),
    # then the alloc chain (ALLOC_FUNCTIONS), then the M-B.12c runtime
    # free chain (RUNTIME_FREE_FUNCTIONS — references both). Label-
    # collision guard: a duplicate label would emit a C redefinition.
    seen_labels = set()
    for fn_list, tag in ((bf.FUNCTIONS, "free"),
                         (ALLOC_FUNCTIONS, "alloc"),
                         (RUNTIME_FREE_FUNCTIONS, "runtime-free")):
        for label, anchor, pre_lines, source, occurrence in fn_list:
            if label in seen_labels:
                sys.exit(f"FATAL: duplicate fragment label {label!r} "
                         f"({tag} chain)")
            seen_labels.add(label)
            lines = read_source(source)
            idx, n_hits = bf.find_nth(lines, anchor, label, occurrence)
            if n_hits > 1:
                multi.append((label, n_hits, occurrence))
            start = idx - pre_lines
            if start < 0:
                sys.exit(f"FATAL: {label}: pre_lines exceeds file start")
            end = bf.brace_balance(lines, idx)
            items.append(bf.extract(lines, start, end, label, anchor,
                                    source))

    # IS_ENABLED assertion (harness simplification validity): every
    # fragment use must be in ALLOWED_IS_ENABLED, and each option's
    # value must match the reference .config.
    ref_cfg = bf.parse_ref_config(args.config)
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
        f.write(" * Frozen-baseline fragments (unmodified), dependency order:\n")
        f.write(" * the buddy-free chain FIRST, then the allocation chain.\n")
        f.write(" * Source: %s (v7.3.9 d88db0afbbce). Provenance:\n" % args.ref)
        f.write(" * provenance.json alongside this file.\n */\n\n")
        for it in items:
            f.write("/* ==== %s — %s:%d-%d ==== */\n"
                    % (it["label"], it["source"], it["start_line"],
                       it["end_line"]))
            f.write(it["text"])
            f.write("\n\n")

    prov = {
        "generated": datetime.now(timezone.utc).isoformat(),
        "ref_tree": args.ref,
        "baseline": "linux-stable-v7.3.9@d88db0afbbce",
        "ref_config": args.config,
        "generator": os.path.abspath(__file__),
        "reuses": os.path.abspath(_BF_GEN),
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

    print(f"generated {gen_path}: {len(items)} fragments "
          f"({len(bf.FUNCTIONS)} free + {len(ALLOC_FUNCTIONS)} alloc)")
    for it in items:
        print(f"  {it['label']}: {it['source']}:{it['start_line']}-"
              f"{it['end_line']} sha256={it['sha256'][:16]}")
    if multi:
        print("occurrence selections (anchor matched >1 line):")
        for l, n, o in multi:
            print(f"  {l}: {n} hits, selected #{o}")


if __name__ == "__main__":
    main()
