#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.21d xarray mutation-slice oracle generator — extracts the
baseline mutation core (xas_create/expand/store/delete/shrink/free +
the xa_load/xa_erase/xa_store wrappers), the radix_tree_node_rcu_free
leg, the gfp flag arithmetic, and the FROZEN 21c RCU enqueue/batch
fragment set (the shared RCU seam of design rcu-callback-slice.md
§3-§5), from the FROZEN reference tree.

Provenance model (identical to the 21c rcu generator):
  - Source: /home/jeremy/ferrinux-ref/linux (frozen read-only, v7.3.9,
    commit d88db0afbbce). Read-only extraction.
  - Anchors: signature substrings (zero-match is a loud failure; the
    Nth match selects). Modes: func / line / span / backfunc /
    wholefile (include-lines stripped) / enumspan (the gfp bit enum:
    steps back to the `enum {` line and ends at the first `};` after
    the end anchor).
  - Pin: must_contain asserted against the extracted text.
  - Every fragment recorded (anchor, lines, sha256) in
    provenance.json.

CONFIG pins beyond the 21c RCU set: XARRAY_MULTI=y (compiled in with
-DCONFIG_XARRAY_MULTI=1 — the xas_size/xas_max multi legs),
BASE_SMALL unset (XA_CHUNK_SHIFT = 6), XARRAY_DEBUG unset (the
!XA_DEBUG no-op XA_BUG_ON/XA_NODE_BUG_ON pair), LOCKDEP unset and
KASAN_HW_TAGS unset (the gfp bit enum's conditional members are
ABSENT at this reference config — the frozen enum's value layout
depends on this), DEBUG_LOCKS unset.

Corpus: scenarios.txt + the pinned-Python-LCG fuzz expansion into
out/corpus.txt — both sides replay the IDENTICAL concrete ops (single
threaded -> byte-exact dumps; the 21c determinism model).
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

# ---- the 21c RCU seam fragment sources (the shared enqueue/batch
#      model — the SAME anchors as tools/oracle/rcu/generate_oracle.py)
TYPES_H = "include/linux/types.h"
RUPDATE_H = "include/linux/rcupdate.h"
RCU_H = "kernel/rcu/rcu.h"
INC_SCBL = "include/linux/rcu_segcblist.h"
KERN_SCBL_H = "kernel/rcu/rcu_segcblist.h"
KERN_SCBL_C = "kernel/rcu/rcu_segcblist.c"
TREE_C = "kernel/rcu/tree.c"
TREEP_H = "kernel/rcu/tree_plugin.h"

# ---- the xarray slice sources
XA_H = "include/linux/xarray.h"
XA_C = "lib/xarray.c"
RT_C = "lib/radix-tree.c"
RT_H = "include/linux/radix-tree.h"
GFP_T = "include/linux/gfp_types.h"
GFP_H = "include/linux/gfp.h"

CONFIG_PINS = {
    # the 21c RCU seam pins:
    "CONFIG_TREE_RCU": 1,
    "CONFIG_TINY_RCU": 0,
    "CONFIG_RCU_LAZY": 0,
    "CONFIG_RCU_NOCB_CPU": 0,
    "CONFIG_RCU_EXPERT": 0,
    "CONFIG_DEBUG_OBJECTS": 0,
    "CONFIG_RCU_TRACE": 1,
    "CONFIG_NR_CPUS": 64,
    # the xarray slice pins:
    "CONFIG_XARRAY_MULTI": 1,
    "CONFIG_BASE_SMALL": 0,
    "CONFIG_XARRAY_DEBUG": 0,
    "CONFIG_LOCKDEP": 0,
    "CONFIG_KASAN_HW_TAGS": 0,
    # the IS_ENABLED legs the frozen fragments test (enumerated +
    # pinned — the harness's kconfig.h model):
    "CONFIG_HOTPLUG_CPU": 1,
    "CONFIG_PREEMPT_COUNT": 1,
}

# (label, mode, anchor, occurrence, source, end_anchor, must_contain)
FRAGMENTS = [
    # ===================== the 21c RCU seam (verbatim list) ==========
    ("callback_head", "span", "struct callback_head {", 0,
     TYPES_H, "typedef void (*rcu_callback_t)(struct rcu_head *head);",
     None),
    ("rcu_gp_seq", "func", "struct rcu_gp_seq {", 0, RUPDATE_H, None, None),
    ("seq_consts", "span", "#define RCU_SEQ_CTR_SHIFT", 0,
     RUPDATE_H, "#define RCU_SEQ_STATE_MASK", None),
    ("get_state_consts", "span", "#define RCU_GET_STATE_COMPLETED", 0,
     RCU_H, "#define RCU_GET_STATE_NOT_TRACKED", None),
    ("seq_gp", "line", "#define RCU_SEQ_GP", 0, RCU_H, None, None),
    ("rcu_seq_ctr", "func",
     "static inline unsigned long rcu_seq_ctr(unsigned long s)", 0,
     RCU_H, None, None),
    ("rcu_seq_state", "func",
     "static inline int rcu_seq_state(unsigned long s)", 0,
     RCU_H, None, None),
    ("rcu_seq_current", "func",
     "static inline unsigned long rcu_seq_current(unsigned long *sp)", 0,
     RCU_H, None, None),
    ("rcu_seq_done_exact", "func",
     "static inline bool rcu_seq_done_exact(unsigned long *sp, unsigned long s)",
     0, RCU_H, None, None),
    # THE ADDITION beyond 21c: the GP-snap arithmetic the scripted
    # batch's accelerate leg consults (tree.c:1163's gs).
    ("rcu_seq_snap", "func",
     "static inline unsigned long rcu_seq_snap(unsigned long *sp)", 0,
     RCU_H, None, "RCU_SEQ_STATE_MASK"),
    ("debug_rcu_head_queue", "func",
     "static inline int debug_rcu_head_queue(struct rcu_head *head)", 1,
     RCU_H, None, "return 0"),
    ("rcu_async_should_hurry_off", "line",
     "static inline bool rcu_async_should_hurry(void) { return false; }", 0,
     RCU_H, None, "return false"),
    ("segcbl_consts", "span", "#define RCU_DONE_TAIL", 0,
     INC_SCBL, "#define RCU_CBLIST_NSEGS", None),
    ("rcu_cblist_struct", "func", "struct rcu_cblist {", 0,
     INC_SCBL, None, None),
    ("rcu_cblist_init_macro", "line", "#define RCU_CBLIST_INITIALIZER(n)", 0,
     INC_SCBL, None, None),
    ("segcblist_struct", "func", "struct rcu_segcblist {", 0,
     INC_SCBL, None, "long len;"),
    ("segcblist_flags", "span", "#define SEGCBLIST_ENABLED", 0,
     INC_SCBL, "#define SEGCBLIST_OFFLOADED", None),
    ("kern_segcbl_h", "wholefile", None, 0, KERN_SCBL_H, None,
     "rcu_segcblist_segempty"),
    ("kern_segcbl_c", "wholefile", None, 0, KERN_SCBL_C, None,
     "rcu_segcblist_merge"),
    ("rcu_gp_in_progress", "func",
     "static int rcu_gp_in_progress(void)", 0, TREE_C, None, None),
    ("poll_unordered", "func",
     "static bool poll_state_synchronize_rcu_full_unordered(struct rcu_gp_seq *gsp)",
     0, TREE_C, None, None),
    ("poll_full", "func",
     "bool poll_state_synchronize_rcu_full(struct rcu_gp_seq *gsp)", 0,
     TREE_C, None, None),
    ("rcu_rdp_is_offloaded", "func",
     "static bool rcu_rdp_is_offloaded(struct rcu_data *rdp)", 0,
     TREEP_H, None, "rcu_segcblist_is_offloaded(&rdp->cblist)"),
    ("check_cb_ovld_locked", "func",
     "static void check_cb_ovld_locked(struct rcu_data *rdp, struct rcu_node *rnp)",
     1, TREE_C, None, None),
    ("check_cb_ovld", "func",
     "static void check_cb_ovld(struct rcu_data *rdp)", 0, TREE_C, None,
     "qovld_calc"),
    ("rcutree_enqueue", "func",
     "static void rcutree_enqueue(struct rcu_data *rdp, struct rcu_head *head)",
     0, TREE_C, None, None),
    ("call_rcu_core", "func",
     "static void call_rcu_core(struct rcu_data *rdp, struct rcu_head *head,",
     0, TREE_C, None, "qhimark"),
    ("call_rcu", "func",
     "void call_rcu(struct rcu_head *head, rcu_callback_t func)", 0,
     TREE_C, None, "enable_rcu_lazy"),
    ("call_rcu_common", "backfunc",
     "__call_rcu_common(struct rcu_head *head, rcu_callback_t func, bool lazy_in)",
     0, TREE_C, None, "rcu_segcblist_is_enabled"),
    # ===================== the gfp flag arithmetic ===================
    # The bit enum (member layout pinned by the LOCKDEP/KASAN pins) +
    # the ___GFP block (span-cut #ifdef padded — FRAGMENT_PADS) + the
    # whole __GFP_ define block (contiguous, no internal conditionals)
    # + GFP_KERNEL/GFP_NOWAIT + the blocking predicate.
    ("gfp_enum", "enumspan", "___GFP_DMA_BIT,", 0, GFP_T,
     "___GFP_LAST_BIT", None),
    ("gfp_bits", "span", "#define ___GFP_DMA", 0, GFP_T,
     "#define ___GFP_NOLOCKDEP", None),
    ("gfp_defs", "span", "#define __GFP_DMA\t", 0, GFP_T,
     "#define __GFP_NOLOCKDEP", "__GFP_DIRECT_RECLAIM"),
    ("gfp_bits_shift", "line", "#define __GFP_BITS_SHIFT", 0, GFP_T,
     None, None),
    ("gfp_kernel", "line", "#define GFP_KERNEL\t", 0, GFP_T, None, None),
    ("gfp_nowait", "line", "#define GFP_NOWAIT", 0, GFP_T, None, None),
    ("gfp_allow_blocking", "func",
     "static inline bool gfpflags_allow_blocking(const gfp_t gfp_flags)", 0,
     GFP_H, None, None),
    # ===================== the xarray slice ==========================
    ("xarray_h", "wholefile", None, 0, XA_H, None, "struct xa_node {"),
    ("rt_node_alias", "line", "#define radix_tree_node", 0, RT_H, None,
     "xa_node"),
    ("rt_node_rcu_free", "func",
     "void radix_tree_node_rcu_free(struct rcu_head *head)", 0, RT_C, None,
     "kmem_cache_free(radix_tree_node_cachep"),
    # the mutation core: xa_lock_type -> xas_init_marks (xarray.c:33-
    # 961: the marks, xas_start/descend/load, the ENOMEM legs, the
    # allocs, the MULTI-gated size/max, expand/create/create_range,
    # shrink/delete/free_nodes, update_node, xas_store, the mark ops).
    ("xa_core", "span",
     "static inline unsigned int xa_lock_type(const struct xarray *xa)", 0,
     XA_C, "EXPORT_SYMBOL_GPL(xas_init_marks);", "xas_free_nodes"),
    # the wrappers: xa_load/xas_result/__xa_erase/xa_erase/
    # __xa_store/xa_store (xarray.c:1617-1746).
    ("xa_wrappers", "span",
     "void *xa_load(struct xarray *xa, unsigned long index)", 0,
     XA_C, "EXPORT_SYMBOL(xa_store);", "__xa_store"),
    # x.5 (M-B.18f.4a): the cmpxchg/insert family
    # (xarray.c:1746-1826: the forward decl, __xa_cmpxchg, the
    # __xa_cmpxchg_raw DEFINITION (the two-anchor occurrences are
    # disambiguated by the span starting at the forward decl — the
    # definition falls inside), __xa_insert). The xa_cmpxchg/
    # xa_insert callers are the frozen xarray.h inlines (wholefile).
    ("xa_cmpxchg_insert", "span",
     "static inline void *__xa_cmpxchg_raw(struct xarray *xa, unsigned long index,", 0,
     XA_C, "EXPORT_SYMBOL(__xa_insert);", "__xa_insert"),
]

# Synthetic completions for span fragments cut inside a conditional
# block (the frozen text is NOT edited — the pad is recorded in
# provenance.json): the gfp_bits span ends at the #ifdef CONFIG_LOCKDEP
# branch's #define (the pinned config leaves LOCKDEP unset -> gcc
# takes the #else), so the block's #else/#endif are added verbatim in
# shape.
FRAGMENT_PADS = {
    "gfp_bits": "#else\n#define ___GFP_NOLOCKDEP\t0\n#endif\n",
}


def find_nth(lines, anchor, what, occurrence):
    hits = [i for i, line in enumerate(lines) if anchor in line]
    if not hits:
        sys.exit(f"FATAL: anchor for {what} not found: {anchor!r}")
    if occurrence >= len(hits):
        sys.exit(f"FATAL: anchor for {what}: {len(hits)} hits, "
                 f"occurrence {occurrence} requested")
    return hits[occurrence], len(hits)


def brace_balance(lines, start):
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


def backfunc_start(lines, idx):
    quals = {"static void", "static int", "static bool", "static long",
             "void", "int", "bool", "long"}
    while idx > 0 and lines[idx - 1].strip() in quals:
        idx -= 1
    return idx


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
    vals = {}
    with open(path, encoding="utf-8") as f:
        for line in f:
            line = line.strip()
            m = re.match(r"^(CONFIG_[A-Z0-9_]+)=(.*)$", line)
            if m:
                k, v = m.group(1), m.group(2)
                vals[k] = 1 if v in ("y", "m") else (
                    int(v) if v.isdigit() else v)
            else:
                m = re.match(r"^# (CONFIG_[A-Z0-9_]+) is not set$", line)
                if m:
                    vals[m.group(1)] = 0
    return vals


# ---- the fuzz expander: the SAME xorshift64 stream + index/op mix
#      as the Rust mutation_invariant_fuzz (seeds match), PLUS order/
#      create_range/fail mixes beyond the host battery.

MASK64 = (1 << 64) - 1


def expand_fuzz(seed, steps, pool, indices):
    s = seed & MASK64

    def nxt():
        nonlocal s
        s ^= (s << 13) & MASK64
        s ^= s >> 7
        s ^= (s << 17) & MASK64
        return s

    ops = []
    n = len(indices)
    for _ in range(steps):
        k = nxt() % (n * 2 + 8)
        if k < n:
            ops.append(f"S {indices[k]} {indices[k] + 1}")
        elif k < 2 * n:
            ops.append(f"R {indices[k - n]}")
        elif k < 2 * n + 2:
            ops.append("G")
        elif k == 2 * n + 2:
            ops.append(f"F {nxt() % 3}")
        elif k == 2 * n + 3:
            ops.append("F 0")
        elif k == 2 * n + 4:
            # multi-index store (order 6/7/12/18) at an aligned index
            i = indices[nxt() % n]
            order = (6, 7, 12, 18)[nxt() % 4]
            ops.append(f"O {(i >> order) << order} {order} "
                       f"{(i & 63) + 1}")
        elif k == 2 * n + 5:
            ops.append("O 0 6 1")
        elif k == 2 * n + 6:
            ops.append(f"C {indices[nxt() % n]} {(nxt() % 4) * 21 + 1}")
        else:
            ops.append(f"L {indices[nxt() % n]}")
    return ops


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--ref", default="/home/jeremy/ferrinux-ref/linux")
    ap.add_argument("--config", default=REF_CONFIG_DEFAULT)
    ap.add_argument("--out", required=True)
    args = ap.parse_args()

    ref_cfg = parse_ref_config(args.config)
    for k, want in CONFIG_PINS.items():
        got = ref_cfg.get(k, 0)
        if got != want:
            sys.exit(f"FATAL: {k}: harness value {want} != reference "
                     f".config value {got}")

    file_lines = {}

    def read_source(rel):
        if rel not in file_lines:
            with open(os.path.join(args.ref, rel), encoding="utf-8") as f:
                file_lines[rel] = f.read().splitlines(keepends=True)
        return file_lines[rel]

    os.makedirs(args.out, exist_ok=True)
    items = []
    multi = []
    for label, mode, anchor, occurrence, source, end_anchor, must in FRAGMENTS:
        lines = read_source(source)
        if mode == "wholefile":
            src_lines = [
                l for l in lines if not l.lstrip().startswith("#include")
            ]
            start, end, n_hits, anchor_t = 0, len(src_lines) - 1, 1, \
                "<wholefile>"
        else:
            src_lines = lines
            idx, n_hits = find_nth(lines, anchor, label, occurrence)
            if n_hits > 1:
                multi.append((label, n_hits, occurrence))
            anchor_t = anchor
            if mode == "func":
                start, end = idx, brace_balance(lines, idx)
            elif mode == "backfunc":
                start = backfunc_start(lines, idx)
                end = brace_balance(lines, idx)
            elif mode == "line":
                start, end = idx, idx
            elif mode == "span":
                eidx, _ = find_nth(lines, end_anchor,
                                   label + " (end anchor)", 0)
                if eidx < idx:
                    sys.exit(f"FATAL: {label}: end anchor before start")
                start, end = idx, eidx
            elif mode == "enumspan":
                if lines[idx - 1].strip() != "enum {":
                    sys.exit(f"FATAL: {label}: expected 'enum {{' before "
                             f"the anchor")
                start = idx - 1
                eidx, _ = find_nth(lines, end_anchor,
                                   label + " (end anchor)", 0)
                end = next(i for i in range(eidx, len(lines))
                           if lines[i].strip() == "};")
            else:
                sys.exit(f"FATAL: unknown mode {mode}")
        it = extract(src_lines, start, end, label, anchor_t, source)
        if must and must not in it["text"]:
            sys.exit(f"FATAL: {label}: must_contain {must!r} not in "
                     f"the extracted fragment")
        if n_hits > 1 and mode != "wholefile":
            it["note"] = f"{n_hits} hits, selected #{occurrence}"
        it["mode"] = mode
        pad = FRAGMENT_PADS.get(label)
        if pad:
            it["pad"] = pad.strip()
        items.append(it)
        with open(os.path.join(args.out, f"frag_{label}.h"), "w",
                  encoding="utf-8") as f:
            f.write(f"/* FROZEN {source}:{it['start_line']}-"
                    f"{it['end_line']} ({label}) — sha256 "
                    f"{it['sha256']} — DO NOT EDIT */\n")
            f.write(it["text"])
            if pad:
                f.write(pad)

    # --- the corpus: scenarios.txt (hand-written) + the fuzz expand.
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)),
                           "scenarios.txt"), encoding="utf-8") as f:
        base = f.read().splitlines()

    FUZZ_INDICES = [0, 1, 63, 64, 4095, 4096, 4097, 4160, 1 << 18]
    fuzz = []
    for seed in (0xFEE1, 0xBEEF2026, 0xABCD_EF01, 1, 20261218):
        fuzz.append(f"# scenario fuzz-{seed}")
        fuzz.append("N 128")
        fuzz.extend(expand_fuzz(seed, 400, 128, FUZZ_INDICES))
        fuzz.append("G")
        fuzz.append("G")
        fuzz.append("# end")

    corpus = [l for l in base if l.strip()
              and (l.startswith("# scenario") or l.startswith("# end")
                   or not l.startswith("#"))]
    corpus += fuzz

    with open(os.path.join(args.out, "corpus.txt"), "w",
              encoding="utf-8") as f:
        f.write("\n".join(corpus) + "\n")

    prov = {
        "generated_utc": datetime.now(timezone.utc).isoformat(),
        "ref_tree": args.ref,
        "baseline": "linux-stable-v7.3.9@d88db0afbbce",
        "config": args.config,
        "config_pins": CONFIG_PINS,
        "compile_flags": ["-std=gnu11", "-O1", "-DCONFIG_XARRAY_MULTI=1"],
        "fragments": [{k: v for k, v in it.items() if k != "text"}
                      for it in items],
        "occurrence_notes": multi,
        "corpus_scenarios": sum(1 for l in corpus
                                if l.startswith("# scenario")),
        "corpus_ops": sum(1 for l in corpus if not l.startswith("#")),
    }
    with open(os.path.join(args.out, "provenance.json"), "w",
              encoding="utf-8") as f:
        json.dump(prov, f, indent=1)
        f.write("\n")

    print(f"generated {len(items)} fragments, "
          f"{prov['corpus_scenarios']} scenarios, "
          f"{prov['corpus_ops']} ops -> {args.out}")
    for label, n, occ in multi:
        print(f"  occurrence selection (anchor matched >1 line): "
              f"{label}: {n} hits, selected #{occ}")


if __name__ == "__main__":
    main()
