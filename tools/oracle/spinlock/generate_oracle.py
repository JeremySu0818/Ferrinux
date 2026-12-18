#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.17b.2d qspinlock oracle generator — extracts the baseline
queued-spinlock fragments used by the slowpath oracle harness from the
FROZEN reference tree.

Provenance model (identical to the buddy/slub-init generators):
  - Source: /home/jeremy/ferrinux-ref/linux (frozen read-only, v7.3.9,
    commit d88db0afbbce). The tree is never modified; extraction reads
    only.
  - Anchors: signature substrings (a zero-match is a loud failure; the
    Nth match (0-based `occurrence`) is selected).
  - Modes: "func" (anchor line -> first '{' -> brace-balanced end),
    "line" (the single anchor line), "macro" (anchor line + the
    backslash-continuation lines), "span" (anchor line through the
    inclusive end-anchor line — the per-cpu/pv-stub block).
  - Pin: an optional must_contain substring asserted against the
    extracted text (the _Q_PENDING_BITS == 8 ACTIVE branch selection —
    the #else versions at qspinlock.h:132-173 share the signatures).
  - Every extracted fragment is recorded (anchor, start/end line,
    sha256 of the fragment text) in provenance.json next to the output.

DESIGN BOUNDARY (design concurrency-slice.md §6/§7): the frozen
fragments = the qspinlock LAYOUT + the bitfield constants + the fast
path + the atomic helpers (the ACTIVE _Q_PENDING_BITS == 8 branch —
CONFIG_NR_CPUS = 64 < 1<<14) + the MCS arch hooks + the MCS slowpath
(queued_spin_lock_slowpath — the 2c mirror's frozen counterpart).
Everything else is a HARNESS environment copy/stub in oracle_main.c
with citations (the atomic_t/ACCESS/barrier model, the per-cpu area
emulation, the pv no-ops' callees, the lockevent/trace no-ops, the
virt_spin_lock reduction). The harness simplifications are pinned
against the REFERENCE .config (see CONFIG_PINS): the pv hooks
(CONFIG_PARAVIRT_SPINLOCKS unset), the lockevent stats
(CONFIG_LOCK_EVENT_COUNTS unset — the lockevent_* macro ARGS are
discarded, so the stat enums never appear), the contended-release
tracepoint (CONFIG_QUEUED_SPINLOCKS_TRACE_CONTENDED_RELEASE unset —
the IS_ENABLED branch in the frozen queued_spin_unlock is compile-false),
CONFIG_LOCK_STAT/CONFIG_DEBUG_SPINLOCK unset, CONFIG_NR_CPUS=64 (the
first bitfield layout + the pending loops value). The virt_spin_lock
reduction (≡ false): the x86 static key virt_spin_lock_key has NO
enable path when CONFIG_PARAVIRT_SPINLOCKS is unset (grep-verified —
only static_branch_disable sites exist) → the frozen :163-164 branch
never takes the lock; the mirror omits it (recorded 2c).

The x86 arch override of queued_fetch_set_pending_acquire
(arch/x86/include/asm/qspinlock.h:16-31 — the GEN_BINARY_RMWcc btsl)
is NOT extracted (host-incompatible asm); the GENERIC version
(kernel/locking/qspinlock.h:183-188 — atomic_fetch_or_acquire) IS —
identical semantics (the btsl's return reduces to the fetch_or's
return — the 2b recording; the mirror models the fetch_or directly).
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

QT_H = "include/asm-generic/qspinlock_types.h"
AGQ_H = "include/asm-generic/qspinlock.h"
KQ_H = "kernel/locking/qspinlock.h"
MC_S = "include/asm-generic/mcs_spinlock.h"
KMC_H = "kernel/locking/mcs_spinlock.h"
QC_C = "kernel/locking/qspinlock.c"

# The reference-config pins (the harness simplification validity). The
# generator asserts each against the reference .config.
CONFIG_PINS = {
    "CONFIG_PARAVIRT_SPINLOCKS": 0,
    "CONFIG_LOCK_EVENT_COUNTS": 0,
    "CONFIG_QUEUED_SPINLOCKS_TRACE_CONTENDED_RELEASE": 0,
    "CONFIG_LOCK_STAT": 0,
    "CONFIG_DEBUG_SPINLOCK": 0,
    "CONFIG_NR_CPUS": 64,
}

# (label, mode, anchor, occurrence, source, end_anchor_or_None,
#  must_contain_or_None)
FRAGMENTS = [
    # --- the layout + the bitfield constants (the 2a mirror's frozen
    #     counterpart — the union + the _Q_* masks).
    ("qspinlock_typedef", "span", "typedef struct qspinlock {", 0,
     QT_H, "} arch_spinlock_t;", None),
    ("qspinlock_consts", "span", "#define\t_Q_SET_MASK(type)", 0,
     QT_H, "#define _Q_PENDING_VAL", None),
    # --- the MCS node + the qnode (PARAVIRT_SPINLOCKS unset → no
    #     reserved[2]; the 16-byte layout the mirror pins).
    ("mcs_spinlock_struct", "func", "struct mcs_spinlock {", 0,
     MC_S, None, None),
    ("q_max_nodes", "line", "#define _Q_MAX_NODES", 0,
     KQ_H, None, "4"),
    ("qnode_struct", "func", "struct qnode {", 0,
     KQ_H, None, None),
    # --- the tail arithmetic (kernel/locking/qspinlock.h — the 2a
    #     mirror's encode_tail/decode_tail/grab_mcs_node).
    ("encode_tail", "func",
     "static inline __pure u32 encode_tail(int cpu, int idx)", 0,
     KQ_H, None, None),
    ("decode_tail", "func",
     "static inline __pure struct mcs_spinlock *decode_tail(u32 tail,", 0,
     KQ_H, None, None),
    ("grab_mcs_node", "func",
     "struct mcs_spinlock *grab_mcs_node(struct mcs_spinlock *base, int idx)",
     0, KQ_H, None, None),
    ("locked_pending_mask", "line", "#define _Q_LOCKED_PENDING_MASK", 0,
     KQ_H, None, None),
    # --- the atomic helpers, ACTIVE _Q_PENDING_BITS == 8 branch (the
    #     occurrence-0 anchors; the #else twins at :132-173 do NOT
    #     compile for this config — the must_contain pins assert the
    #     ACTIVE shapes). The mirror models the byte/u16 WRITE_ONCE +
    #     the u16 xchg with the observably-equivalent word RMWs (the
    #     2b recording).
    ("clear_pending", "func",
     "static __always_inline void clear_pending(struct qspinlock *lock)", 0,
     KQ_H, None, "WRITE_ONCE(lock->pending, 0)"),
    ("clear_pending_set_locked", "func",
     "static __always_inline void clear_pending_set_locked(struct qspinlock *lock)",
     0, KQ_H, None, "WRITE_ONCE(lock->locked_pending, _Q_LOCKED_VAL)"),
    ("xchg_tail", "func",
     "static __always_inline u32 xchg_tail(struct qspinlock *lock, u32 tail)",
     0, KQ_H, None, "xchg_relaxed(&lock->tail"),
    ("queued_fetch_set_pending_acquire", "func",
     "static __always_inline u32 queued_fetch_set_pending_acquire(struct qspinlock *lock)",
     0, KQ_H, None, "atomic_fetch_or_acquire"),
    ("set_locked", "func",
     "static __always_inline void set_locked(struct qspinlock *lock)", 0,
     KQ_H, None, "WRITE_ONCE(lock->locked, _Q_LOCKED_VAL)"),
    # --- the generic MCS arch hooks (x86 defines NO arch_mcs_spin_*
    #     override — grep-verified arch/x86/include/; the #ifndef
    #     guards are active; the guards themselves are harness lines —
    #     only the #define bodies extract).
    ("arch_mcs_spin_lock_contended", "macro",
     "#define arch_mcs_spin_lock_contended(l)", 0, KMC_H, None, None),
    ("arch_mcs_spin_unlock_contended", "macro",
     "#define arch_mcs_spin_unlock_contended(l)", 0, KMC_H, None, None),
    # --- the fast path (asm-generic/qspinlock.h — the increment-1
    #     mirror's frozen counterpart).
    ("queued_spin_is_locked", "func",
     "static __always_inline int queued_spin_is_locked(struct qspinlock *lock)",
     0, AGQ_H, None, None),
    ("queued_spin_value_unlocked", "func",
     "static __always_inline int queued_spin_value_unlocked(struct qspinlock lock)",
     0, AGQ_H, None, None),
    ("queued_spin_is_contended", "func",
     "static __always_inline int queued_spin_is_contended(struct qspinlock *lock)",
     0, AGQ_H, None, None),
    ("queued_spin_trylock", "func",
     "static __always_inline int queued_spin_trylock(struct qspinlock *lock)",
     0, AGQ_H, None, None),
    ("slowpath_decl", "line",
     "extern void queued_spin_lock_slowpath(struct qspinlock *lock, u32 val);",
     0, AGQ_H, None, None),
    ("queued_spin_lock", "func",
     "static __always_inline void queued_spin_lock(struct qspinlock *lock)",
     0, AGQ_H, None, None),
    ("queued_spin_release", "func",
     "static __always_inline void queued_spin_release(struct qspinlock *lock)",
     0, AGQ_H, None, None),
    # The frozen unlock wrapper: the IS_ENABLED(CONTENDED_RELEASE)
    # branch is compile-false (the CONFIG_PINS assertion below covers
    # it — the harness's IS_ENABLED(x) → 0 makes the branch dead; the
    # queued_spin_release_traced DECLARATION is needed for the frozen
    # call text to compile — the harness provides a never-reached stub
    # with the qspinlock.c:107-127 citation (the body is #if'd out)).
    ("queued_spin_unlock", "func",
     "static __always_inline void queued_spin_unlock(struct qspinlock *lock)",
     0, AGQ_H, None, "queued_spin_release(lock)"),
    # --- the per-cpu qnodes + the pv no-ops (qspinlock.c:80 + :87-101
    #     — CONFIG_PARAVIRT_SPINLOCKS unset: these ARE the pv hooks the
    #     slowpath calls).
    ("qnodes_percpu", "line",
     "static DEFINE_PER_CPU_ALIGNED(struct qnode, qnodes[_Q_MAX_NODES]);",
     0, QC_C, None, None),
    ("pv_nops", "span",
     "static __always_inline void __pv_init_node(struct mcs_spinlock *node) { }",
     0, QC_C, "#define pv_wait_head_or_lock\t__pv_wait_head_or_lock",
     "#define pv_enabled()\t\tfalse"),
    # --- THE SLOWPATH (the 2c mirror's frozen counterpart).
    ("queued_spin_lock_slowpath", "func",
     "void __lockfunc queued_spin_lock_slowpath(struct qspinlock *lock, u32 val)",
     0, QC_C, None, None),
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
    """Parse the reference .config into {CONFIG_X: 0/1/val} (y/m -> 1,
    'is not set' -> 0, numeric -> the int)."""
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


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--ref", default="/home/jeremy/ferrinux-ref/linux",
                    help="frozen reference tree root")
    ap.add_argument("--config", default=REF_CONFIG_DEFAULT,
                    help="reference .config (the config pin)")
    ap.add_argument("--out", required=True, help="output directory")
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
            path = os.path.join(args.ref, rel)
            with open(path, encoding="utf-8") as f:
                file_lines[rel] = f.read().splitlines(keepends=True)
        return file_lines[rel]

    items = []
    multi = []
    for label, mode, anchor, occurrence, source, end_anchor, must in FRAGMENTS:
        lines = read_source(source)
        idx, n_hits = find_nth(lines, anchor, label, occurrence)
        if n_hits > 1:
            multi.append((label, n_hits, occurrence))
        if mode == "func":
            end = brace_balance(lines, idx)
        elif mode == "line":
            end = idx
        elif mode == "macro":
            end = idx
            while lines[end].rstrip("\n").endswith("\\"):
                end += 1
        elif mode == "span":
            eidx, _ = find_nth(lines, end_anchor, label + " (end anchor)", 0)
            if eidx < idx:
                sys.exit(f"FATAL: {label}: end anchor before start anchor")
            end = eidx
        else:
            sys.exit(f"FATAL: {label}: unknown mode {mode}")
        it = extract(lines, idx, end, label, anchor, source)
        if must is not None and must not in it["text"]:
            sys.exit(f"FATAL: {label}: extracted text does not contain "
                     f"{must!r} — the ACTIVE-branch selection failed")
        items.append(it)

    os.makedirs(args.out, exist_ok=True)
    gen_path = os.path.join(args.out, "oracle_generated.h")
    with open(gen_path, "w", encoding="utf-8") as f:
        f.write("/* GENERATED by generate_oracle.py — DO NOT EDIT.\n")
        f.write(" * Frozen-baseline fragments (unmodified), dependency order.\n")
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
        "config_pins": CONFIG_PINS,
        "fragments": [
            {k: v for k, v in it.items() if k != "text"} for it in items
        ],
        "occurrence_selections": [
            {"label": l, "anchor_hits": n, "selected": o} for l, n, o in multi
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
