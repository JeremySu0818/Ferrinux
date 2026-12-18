#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.21c RCU callback-slice oracle generator — extracts the baseline
segcblist + call_rcu-enqueue fragments from the FROZEN reference tree.

Provenance model (identical to the buddy/slub-init/spinlock generators):
  - Source: /home/jeremy/ferrinux-ref/linux (frozen read-only, v7.3.9,
    commit d88db0afbbce). Read-only extraction.
  - Anchors: signature substrings (zero-match is a loud failure; the
    Nth match (0-based `occurrence`) is selected — the
    debug_rcu_head_queue / check_cb_ovld occurrences pick the DEFINITION
    (occ 1) past the forward declaration, and the ACTIVE
    !CONFIG_DEBUG_OBJECTS_RCU_HEAD variant of debug_rcu_head_queue).
  - Modes: "func" (anchor -> brace-balanced end), "line", "span"
    (anchor line through the inclusive end-anchor line), "backfunc"
    (anchor at the LAST signature line — steps back over bare
    qualifier lines like the two-line `static void\\n__call_rcu_common
    (...)`), "wholefile" (the whole file minus its `#include` lines —
    the two segcblist headers + the .c; the CONFIG_RCU_NOCB_CPU
    `#ifdef` blocks are FROZEN VERBATIM and resolve to the #else (plain
    `long len`, non-atomic n_cbs, IS_ENABLED false) because the harness
    defines NO config macros — the config-pin assertion below is what
    licenses that).
  - Pin: must_contain asserted against the extracted text.
  - Every fragment recorded (anchor, lines, sha256) in provenance.json.

The two-line `#define RCU_SEQ_CTR_SHIFT 2 / #define RCU_SEQ_STATE_MASK
((1 << RCU_SEQ_CTR_SHIFT) - 1)` (rcupdate.h:47-48), the
RCU_GET_STATE_COMPLETED / RCU_GET_STATE_NOT_TRACKED pair
(kernel/rcu/rcu.h:66-67) and the SEGCBLIST_* pair are frozen as spans.

CONFIG_PINS asserted against the reference .config: TREE_RCU=y (the
frozen tree.c path), TINY_RCU unset, RCU_LAZY unset (the frozen
call_rcu passes enable_rcu_lazy=false — the harness's
`#define enable_rcu_lazy false` IS the tree.c:3230 !RCU_LAZY define),
RCU_NOCB_CPU unset (the wholefile #ifdefs resolve to the non-atomic
#else branches; rcu_segcblist_is_offloaded -> false), RCU_EXPERT unset,
DEBUG_OBJECTS unset (-> DEBUG_OBJECTS_RCU_HEAD unset: the frozen
debug_rcu_head_queue returns 0), RCU_TRACE=y (tracepoints exist but
are runtime static-key-gated observation hooks — behaviorally inert;
harness no-ops, the spinlock-oracle precedent), NR_CPUS=64.

Corpus: scenarios.txt holds the hand-written scenarios + the grammar;
the fuzz scenarios are expanded HERE (a Python LCG, seeds pinned) into
out/corpus.txt — the C harness and the Rust mirror interpreter replay
the IDENTICAL concrete op sequences (single-threaded -> byte-exact
state dumps; no rendezvous model needed — design rcu-callback-slice.md
§5 inc 21c).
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

TYPES_H = "include/linux/types.h"
RUPDATE_H = "include/linux/rcupdate.h"
RCU_H = "kernel/rcu/rcu.h"
INC_SCBL = "include/linux/rcu_segcblist.h"
KERN_SCBL_H = "kernel/rcu/rcu_segcblist.h"
KERN_SCBL_C = "kernel/rcu/rcu_segcblist.c"
TREE_C = "kernel/rcu/tree.c"
TREEP_H = "kernel/rcu/tree_plugin.h"

# The reference-config pins (design rcu-callback-slice.md §1).
CONFIG_PINS = {
    "CONFIG_TREE_RCU": 1,
    "CONFIG_TINY_RCU": 0,
    "CONFIG_RCU_LAZY": 0,
    "CONFIG_RCU_NOCB_CPU": 0,
    "CONFIG_RCU_EXPERT": 0,
    "CONFIG_DEBUG_OBJECTS": 0,
    "CONFIG_RCU_TRACE": 1,
    "CONFIG_NR_CPUS": 64,
}

# (label, mode, anchor, occurrence, source, end_anchor, must_contain)
FRAGMENTS = [
    # --- the callback head + the callback typedef (types.h:254-270;
    #     the intermediate kvfree_rcu_head struct is inert context).
    ("callback_head", "span", "struct callback_head {", 0,
     TYPES_H, "typedef void (*rcu_callback_t)(struct rcu_head *head);",
     None),
    # --- the GP-seq struct + the sequence arithmetic (the advance
    #     predicate's frozen counterpart).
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
     "static inline int rcu_seq_state(unsigned long s)", 0, RCU_H, None, None),
    ("rcu_seq_current", "func",
     "static inline unsigned long rcu_seq_current(unsigned long *sp)", 0,
     RCU_H, None, None),
    ("rcu_seq_done_exact", "func",
     "static inline bool rcu_seq_done_exact(unsigned long *sp, unsigned long s)",
     0, RCU_H, None, None),
    # --- the config-reduced inlines: the !CONFIG_DEBUG_OBJECTS_RCU_HEAD
    #     variant (occurrence 1 — past the DEBUG variant's) returns 0;
    #     the !CONFIG_RCU_LAZY rcu_async_should_hurry returns false.
    ("debug_rcu_head_queue", "func",
     "static inline int debug_rcu_head_queue(struct rcu_head *head)", 1,
     RCU_H, None, "return 0"),
    ("rcu_async_should_hurry_off", "line",
     "static inline bool rcu_async_should_hurry(void) { return false; }", 0,
     RCU_H, None, "return false"),
    # --- THE SEGCBLIST (the 21b mirror's frozen counterpart): the
    #     struct + constants (plain-long len via the frozen
    #     !CONFIG_RCU_NOCB_CPU resolution), the inline accessors, and
    #     the full operations file — all VERBATIM.
    ("segcbl_consts", "span", "#define RCU_DONE_TAIL", 0,
     INC_SCBL, "#define RCU_CBLIST_NSEGS", None),
    ("rcu_cblist_struct", "func", "struct rcu_cblist {", 0,
     INC_SCBL, None, None),
    ("segcblist_struct", "func", "struct rcu_segcblist {", 0,
     INC_SCBL, None, "long len;"),
    ("segcblist_flags", "span", "#define SEGCBLIST_ENABLED", 0,
     INC_SCBL, "#define SEGCBLIST_OFFLOADED", None),
    ("kern_segcbl_h", "wholefile", None, 0, KERN_SCBL_H, None,
     "rcu_segcblist_segempty"),
    ("kern_segcbl_c", "wholefile", None, 0, KERN_SCBL_C, None,
     "rcu_segcblist_merge"),
    # --- the GP-state predicate the advance consults (tree.c) + the
    #     call_rcu enqueue path (the 21c mirror's frozen counterpart).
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
]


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
    """Step back over bare qualifier lines (the two-line
    `static void\\n__call_rcu_common(...)` signature)."""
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


# ---- the fuzz expander (the corpus is CONCRETE — both sides replay
#      identical op lists; the LCG matches the 21b Rust fuzz) ----

LCG_MUL = 6364136223846793005
LCG_ADD = 1442695040888963407
MASK64 = (1 << 64) - 1


def expand_fuzz(seed, steps, pool):
    s = seed
    ops = []

    def lcg_below(n):
        nonlocal s
        s = (s * LCG_MUL + LCG_ADD) & MASK64
        return (s >> 33) % n

    alloc = 0
    length = 0      # tracks n_cbs (E/I/T grow it; nothing drains —
                    # M is len-preserving; A/C never change len)
    root = 0
    for step in range(steps):
        r = lcg_below(10)
        if r <= 2:
            if alloc < pool:
                ops.append(f"E {alloc}")
                alloc += 1
                length += 1
        elif r == 3:
            if alloc < pool and length > 0:
                ops.append(f"T {alloc}")
                alloc += 1
                length += 1
        elif r in (4, 5):
            root += 4
            ops.append(f"A {root} {root}")
        elif r == 6:
            # accelerate's norm: a pure scripted function of the step
            # (NOT of the runtime return value — the corpus stays
            # runtime-independent).
            ops.append(f"C {8 + step}")
        elif r == 7:
            ops.append(f"A {root} {root}")
        elif r == 8:
            if alloc < pool:
                ops.append(f"U {alloc}")
                alloc += 1
        else:
            ops.append("M")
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
            else:
                sys.exit(f"FATAL: unknown mode {mode}")
        it = extract(src_lines, start, end, label, anchor_t, source)
        if must and must not in it["text"]:
            sys.exit(f"FATAL: {label}: must_contain {must!r} not in "
                     f"the extracted fragment")
        if n_hits > 1 and mode != "wholefile":
            it["note"] = f"{n_hits} hits, selected #{occurrence}"
        it["mode"] = mode
        items.append(it)
        with open(os.path.join(args.out, f"frag_{label}.h"), "w",
                  encoding="utf-8") as f:
            f.write(f"/* FROZEN {source}:{it['start_line']}-"
                    f"{it['end_line']} ({label}) — sha256 "
                    f"{it['sha256']} — DO NOT EDIT */\n")
            f.write(it["text"])

    # --- the corpus: scenarios.txt (hand-written) + the fuzz expand.
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)),
                           "scenarios.txt"), encoding="utf-8") as f:
        base = f.read().splitlines()

    fuzz = []
    for seed in (1, 20261217, 0xABCD, 7, 99991):
        fuzz.append(f"# scenario fuzz-{seed}")
        # The list starts INITIALIZED (the baseline per-cpu cblist of
        # an online CPU; the 21b Rust fuzz likewise inits before ops).
        fuzz.append("N")
        fuzz.extend(expand_fuzz(seed, 600, 256))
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
