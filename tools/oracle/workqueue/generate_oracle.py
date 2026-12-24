#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""workers-row workqueue oracle generator — extracts the frozen
per-cpu immediate-workqueue core + the vmalloc deferred-vfree leg from
the FROZEN reference tree for the oracle harness.

Provenance model (identical to the spinlock/slub-init generators):
  - Source: /home/jeremy/ferrinux-ref/linux (frozen read-only, v7.3.9,
    commit d88db0afbbce). The tree is never modified; extraction reads
    only.
  - Anchors: signature substrings (a zero-match is a loud failure; the
    Nth match (0-based `occurrence`) is selected).
  - Modes: "func" (anchor line -> brace-balanced end), "line",
    "macro" (anchor + backslash continuations), "span" (anchor line
    through the inclusive end-anchor line).
  - Pin: optional must_contain asserted against the extracted text.
  - Every fragment recorded (anchor, start/end line, sha256) in
    provenance.json.

DESIGN BOUNDARY (the `workers` register row; mirror
rust/kernel/workqueue/src/pool.rs + rust/mm/vmalloc/src/vfree.rs):
the frozen set is the per-cpu immediate-work queue core — the
work_data family, the queue chain (queue_work_on/__queue_work/
insert_work), the worker bookkeeping the driver-driven drain touches
(the worker_thread OUTER LOOP is harness-cited copy: it is a kthread
body; the harness `harness_worker_run` reproduces :3536-3581 with the
manage_workers spawn leg documented there), the exec chain
(assign_work/process_scheduled_works/process_one_work), cancel
(try_to_grab_pending/__cancel_work*/enable_work/disable_work), flush
(insert_wq_barrier/wq_barrier_func/start_flush_work/__flush_work/
flush_work), the pwq nr_active/in_flight accounting, the llist
lockless list, and the vmalloc deferred leg (vfree_atomic/
delayed_vfree_work verbatim; vfree itself is the harness release
table — the recorded reduce both sides share). NOT extracted (recorded
reductions, harness stubs with citations where a frozen caller
references them): unbound pools/attrs machinery (wq_select_unbound_
cpu, node_activate_pending_pwq, pool_workqueue_release paths), BH
pools (kick_bh_pool, drain_dead_softirq_workfn), rescuer/mayday
(cursor handling INSIDE assign_work IS frozen), ordered wqs,
delayed_work timers (timer_delete/ mod_timer no-ops: the corpus has no
delayed work), manage_workers worker SPAWN (scheduler slice — see the
harness), flush_workqueue/drain_workqueue/destroy, the idle cull
timer. The vmalloc remove_vm_area/vmap_area-tree and page-release
legs are the harness table + accounting (the mirror's recorded
reduction; vmfree areas never carry VM_FLUSH_RESET_PERMS).

The config pins below assert the harness simplifications against the
REFERENCE .config.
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

WQ_C = "kernel/workqueue.c"
WQ_INT_H = "kernel/workqueue_internal.h"
WQ_H = "include/linux/workqueue.h"
WT_H = "include/linux/workqueue_types.h"
LLIST_H = "include/linux/llist.h"
LIST_H = "include/linux/list.h"
HLIST_H = "include/linux/list_hlist.h"
HASH_H = "include/linux/hash.h"
HASHTBL_H = "include/linux/hashtable.h"
VMALLOC_C = "mm/vmalloc.c"

CONFIG_PINS = {
    # The ACTIVE branches the extraction assumes:
    "CONFIG_LOCKDEP": 0,          # no work->lockdep_map member
    "CONFIG_SMP": 1,              # the kick_pool_pick repatriate block
    "CONFIG_PREEMPT_RT": 0,       # the __flush_work BH busy-wait dead
    "CONFIG_DEBUG_OBJECTS": 0,    # __init_work no-op
    "CONFIG_DEBUG_LIST": 0,       # plain list ops
    "CONFIG_DEBUG_LOCK_ALLOC": 0,
    "CONFIG_SYSFS": 1,            # wq_dev member present (incomplete
                                  # type — the harness forward-declares)
    "CONFIG_WQ_POWER_EFFICIENT_DEFAULT": 0,
    "CONFIG_NUMA": 1,             # (boot model: node 0; every
                                  # NUMA-sensitive extracted leg is
                                  # the unbound side)
    "CONFIG_NR_CPUS": 64,
}

# (label, mode, anchor, occurrence, source, end_anchor_or_None,
#  must_contain_or_None)
FRAGMENTS = [
    # ---------------- list core (types.h + list.h) ------------------
    ("list_head", "func", "struct list_head {", 0,
     "include/linux/types.h", None, None),
    ("list_poison_delta", "span", "#ifdef CONFIG_ILLEGAL_POINTER_VALUE",
     0, "include/linux/poison.h", "#endif", None),
    ("list_poison1", "line", "#define LIST_POISON1", 0,
     "include/linux/poison.h", None, None),
    ("list_poison2", "line", "#define LIST_POISON2", 0,
     "include/linux/poison.h", None, None),
    ("list_ops_span", "span",
     "static inline void INIT_LIST_HEAD(struct list_head *list)", 0,
     LIST_H, "n = list_next_entry(n, member))", None),
    ("list_safe_from", "macro",
     "#define list_for_each_entry_safe_from(pos, n, head, member)", 0,
     LIST_H, None, None),

    # ---------------- hlist + hashtable (busy_hash) -----------------
    ("hlist_node", "func", "struct hlist_node {", 0,
     "include/linux/types.h", None, None),
    ("hlist_head", "func", "struct hlist_head {", 0,
     "include/linux/types.h", None, None),
    ("hlist_entry", "macro", "#define hlist_entry(", 0, LIST_H, None,
     None),
    ("hlist_unhashed", "func", "static inline int hlist_unhashed(const struct hlist_node *h)",
     0, LIST_H, None, None),
    ("init_hlist_node", "func",
     "static inline void INIT_HLIST_NODE(struct hlist_node *h)", 0,
     LIST_H, None, None),
    ("hlist_add_head", "func",
     "static inline void hlist_add_head(struct hlist_node *n, struct hlist_head *h)",
     0, LIST_H, None, None),
    ("__hlist_del", "func",
     "static inline void __hlist_del(struct hlist_node *n)", 0,
     LIST_H, None, None),
    ("hlist_del", "func", "static inline void hlist_del(struct hlist_node *n)",
     0, LIST_H, None, None),
    ("hlist_del_init", "func",
     "static inline void hlist_del_init(struct hlist_node *n)", 0,
     LIST_H, None, None),
    ("hlist_entry_safe", "macro",
     "#define hlist_entry_safe(ptr, type, member) \\", 0, LIST_H, None,
     None),
    ("hlist_for_each_entry", "macro", "#define hlist_for_each_entry(", 0,
     LIST_H, None, None),
    # NOTE: hash_min NOT extracted — include/linux/hash.h's
    # hash_32/hash_long web only decides WHICH bucket a key lands in;
    # every frozen lookup matches the unique key
    # (current_work == work), so the bucket scan order is not
    # observable for the corpus. The harness provides an equivalent
    # golden-ratio hash_min macro (cited there).
    ("hash_size", "macro", "#define HASH_SIZE(name)", 0, HASHTBL_H, None,
     None),
    ("hash_bits", "macro", "#define HASH_BITS(name)", 0, HASHTBL_H, None,
     None),
    ("declare_hashtable", "macro", "#define DECLARE_HASHTABLE(name, bits)",
     0, HASHTBL_H, None, None),
    ("hash_add", "macro", "#define hash_add(", 0, HASHTBL_H, None, None),
    ("hash_del", "func", "static inline void hash_del(struct hlist_node *node)",
     0, HASHTBL_H, None, None),
    ("hash_for_each_possible", "macro",
     "#define hash_for_each_possible(name, obj, member, key)", 0,
     HASHTBL_H, None, None),

    # ---------------- llist (lockless list) -------------------------
    ("llist_head", "func", "struct llist_head {", 0, LLIST_H, None, None),
    ("llist_node", "func", "struct llist_node {", 0, LLIST_H, None, None),
    ("init_llist_head", "func",
     "static inline void init_llist_head(struct llist_head *list)", 0,
     LLIST_H, None, None),
    ("llist_add_batch", "func",
     "static inline bool llist_add_batch(struct llist_node *new_first,", 0,
     LLIST_H, None, "try_cmpxchg"),
    ("llist_add", "func",
     "static inline bool llist_add(struct llist_node *new, struct llist_head *head)",
     0, LLIST_H, None, None),
    ("llist_del_all", "func",
     "static inline struct llist_node *llist_del_all(struct llist_head *head)",
     0, LLIST_H, None, None),
    ("llist_for_each_safe", "macro",
     "#define llist_for_each_safe(pos, n, node)", 0, LLIST_H, None, None),

    # ---------------- workqueue.h max_active constants --------------
    ("wq_consts", "func", "enum wq_consts {", 0, WQ_H, None, None),

    # ---------------- include/linux/workqueue_types.h ----------------
    ("work_func_t", "line", "typedef void (*work_func_t)", 0, WT_H, None,
     None),
    ("work_struct", "func", "struct work_struct {", 0, WT_H, None,
     "work_func_t func;"),
    ("delayed_work", "func", "struct delayed_work {", 0, WQ_H, None,
     None),
    ("wq_affn_scope", "func", "enum wq_affn_scope {", 0, WQ_H, None, None),
    ("workqueue_attrs", "func", "struct workqueue_attrs {", 0, WQ_H, None,
     None),

    # ---------------- include/linux/workqueue.h ---------------------
    ("work_bits_span", "span", "#define work_data_bits(work)", 0, WQ_H,
     "#define WORK_DATA_INIT()", None),
    ("wq_flags_enum", "func", "enum wq_flags {", 0, WQ_H, None, None),
    # The span must open on the #ifdef CONFIG_LOCKDEP line (283; the
    # 227 hit is an earlier block) so the #endif inside stays paired.
    ("init_work_span", "span", "#ifdef CONFIG_LOCKDEP", 1, WQ_H,
     "__INIT_WORK_KEY((_work), (_func), 1, _key)", "INIT_LIST_HEAD"),
    ("work_pending", "macro", "#define work_pending(work)", 0, WQ_H,
     None, None),
    ("work_static", "func",
     "static inline unsigned int work_static(struct work_struct *work)", 0,
     WQ_H, None, None),
    ("to_delayed_work", "func",
     "static inline struct delayed_work *to_delayed_work(struct work_struct *work)",
     0, WQ_H, None, None),
    ("queue_work", "func",
     "static inline bool queue_work(struct workqueue_struct *wq,", 0,
     WQ_H, None, None),
    ("schedule_work", "func",
     "static inline bool schedule_work(struct work_struct *work)", 0,
     WQ_H, None, "system_percpu_wq"),

    # ---------------- kernel/workqueue_internal.h -------------------
    ("worker_struct", "func", "struct worker {", 0, WQ_INT_H, None,
     "work_func_t\t\tcurrent_func;"),

    # ---------------- kernel/workqueue.c: layout + constants --------
    ("work_cancel_flags", "func", "enum work_cancel_flags {", 0, WQ_C,
     None, None),
    ("wq_internal_consts", "func", "enum wq_internal_consts {", 0, WQ_C,
     None, "BUSY_WORKER_HASH_ORDER"),
    ("worker_pool_flags_enum", "func", "enum worker_pool_flags {", 0,
     WQ_C, None, None),
    ("worker_flags_enum", "func", "enum worker_flags {", 0, WQ_C, None,
     None),
    ("worker_pool_struct", "func", "struct worker_pool {", 0, WQ_C,
     None, None),
    ("pwq_stats_enum", "func", "enum pool_workqueue_stats {", 0, WQ_C,
     None, None),
    ("pwq_struct", "func", "struct pool_workqueue {", 0, WQ_C, None,
     None),
    ("wq_flusher_struct", "func", "struct wq_flusher {", 0, WQ_C, None,
     None),
    ("wq_node_nr_active_struct", "func", "struct wq_node_nr_active {",
     0, WQ_C, None, None),
    ("workqueue_struct", "func", "struct workqueue_struct {", 0, WQ_C,
     None, None),
    ("work_offq_data_struct", "func", "struct work_offq_data {", 0,
     WQ_C, None, None),

    # ---------------- work_data word family -------------------------
    ("work_color_to_flags", "func",
     "static unsigned int work_color_to_flags(int color)", 0, WQ_C, None,
     None),
    ("get_work_color", "func", "static int get_work_color(unsigned long work_data)",
     0, WQ_C, None, None),
    ("work_next_color", "func", "static int work_next_color(int color)",
     0, WQ_C, None, None),
    ("pool_offq_flags", "func",
     "static unsigned long pool_offq_flags(struct worker_pool *pool)", 0,
     WQ_C, None, None),
    ("set_work_data", "func",
     "static inline void set_work_data(struct work_struct *work, unsigned long data)",
     0, WQ_C, None, None),
    ("set_work_pwq", "func",
     "static void set_work_pwq(struct work_struct *work, struct pool_workqueue *pwq,",
     0, WQ_C, None, None),
    ("set_work_pool_and_keep_pending", "func",
     "static void set_work_pool_and_keep_pending(struct work_struct *work,",
     0, WQ_C, None, None),
    ("set_work_pool_and_clear_pending", "func",
     "static void set_work_pool_and_clear_pending(struct work_struct *work,",
     0, WQ_C, None, None),
    ("work_struct_pwq", "func",
     "static inline struct pool_workqueue *work_struct_pwq(unsigned long data)",
     0, WQ_C, None, None),
    ("get_work_pwq", "func",
     "static struct pool_workqueue *get_work_pwq(struct work_struct *work)",
     0, WQ_C, None, None),
    ("get_work_pool", "func",
     "static struct worker_pool *get_work_pool(struct work_struct *work)",
     0, WQ_C, None, "idr_find"),
    ("shift_and_mask", "func",
     "static unsigned long shift_and_mask(unsigned long v, u32 shift, u32 bits)",
     0, WQ_C, None, None),
    ("work_offqd_unpack", "func",
     "static void work_offqd_unpack(struct work_offq_data *offqd, unsigned long data)",
     0, WQ_C, None, None),
    ("work_offqd_pack_flags", "func",
     "static unsigned long work_offqd_pack_flags(struct work_offq_data *offqd)",
     0, WQ_C, None, None),
    ("work_offqd_disable", "func",
     "static void work_offqd_disable(struct work_offq_data *offqd)", 0,
     WQ_C, None, None),
    ("work_offqd_enable", "func",
     "static void work_offqd_enable(struct work_offq_data *offqd)", 0,
     WQ_C, None, None),

    # ---------------- pool/worker bookkeeping -----------------------
    ("need_more_worker", "func",
     "static bool need_more_worker(struct worker_pool *pool)", 0, WQ_C,
     None, None),
    ("may_start_working", "func",
     "static bool may_start_working(struct worker_pool *pool)", 0, WQ_C,
     None, None),
    ("keep_working", "func",
     "static bool keep_working(struct worker_pool *pool)", 0, WQ_C,
     None, None),
    ("too_many_workers", "func",
     "static bool too_many_workers(struct worker_pool *pool)", 0, WQ_C,
     None, None),
    ("worker_set_flags", "func",
     "static inline void worker_set_flags(struct worker *worker, unsigned int flags)",
     0, WQ_C, None, None),
    ("worker_clr_flags", "func",
     "static inline void worker_clr_flags(struct worker *worker, unsigned int flags)",
     0, WQ_C, None, None),
    ("first_idle_worker", "func",
     "static struct worker *first_idle_worker(struct worker_pool *pool)",
     0, WQ_C, None, None),
    ("worker_enter_idle", "func",
     "static void worker_enter_idle(struct worker *worker)", 0, WQ_C,
     None, "idle_list is LIFO"),
    ("worker_leave_idle", "func",
     "static void worker_leave_idle(struct worker *worker)", 0, WQ_C,
     None, None),
    ("is_percpu_pool", "func", "static bool is_percpu_pool(struct worker_pool *pool)",
     0, WQ_C, None, None),

    # ---------------- exec assignment + kick ------------------------
    ("find_worker_executing_work", "func",
     "static struct worker *find_worker_executing_work(struct worker_pool *pool,",
     0, WQ_C, None, None),
    ("mayday_cursor_func", "func",
     "static void mayday_cursor_func(struct work_struct *work)", 0, WQ_C,
     None, None),
    ("move_linked_works", "func",
     "static void move_linked_works(struct work_struct *work, struct list_head *head,",
     0, WQ_C, None, None),
    ("assign_work", "func",
     "static bool assign_work(struct work_struct *work, struct worker *worker,",
     0, WQ_C, None, None),
    ("kick_bh_pool", "func",
     "static void kick_bh_pool(struct worker_pool *pool)", 0, WQ_C, None,
     None),
    ("kick_pool_pick", "func",
     "static bool kick_pool_pick(struct worker_pool *pool, struct task_struct **wakep)",
     0, WQ_C, None, None),
    # (kick_pool calls kick_pool_pick: definition order)
    ("kick_pool", "func",
     "static bool kick_pool(struct worker_pool *pool)", 0, WQ_C, None,
     None),

    # ---------------- pwq nr_active accounting ----------------------
    ("get_pwq", "func", "static void get_pwq(struct pool_workqueue *pwq)",
     0, WQ_C, None, None),
    ("put_pwq", "func", "static void put_pwq(struct pool_workqueue *pwq)",
     0, WQ_C, None, None),
    ("pwq_is_empty", "func",
     "static bool pwq_is_empty(struct pool_workqueue *pwq)", 0, WQ_C,
     None, None),
    ("pwq_activate_work", "func",
     "static void __pwq_activate_work(struct pool_workqueue *pwq,", 0,
     WQ_C, None, None),
    ("tryinc_node_nr_active", "func",
     "static bool tryinc_node_nr_active(struct wq_node_nr_active *nna)",
     0, WQ_C, None, None),
    ("pwq_tryinc_nr_active", "func",
     "static bool pwq_tryinc_nr_active(struct pool_workqueue *pwq, bool fill)",
     0, WQ_C, None, None),
    ("pwq_activate_first_inactive", "func",
     "static bool pwq_activate_first_inactive(struct pool_workqueue *pwq, bool fill)",
     0, WQ_C, None, None),
    ("node_activate_pending_pwq", "func",
     "static void node_activate_pending_pwq(struct wq_node_nr_active *nna,",
     0, WQ_C, None, None),
    ("pwq_dec_nr_active", "func",
     "static void pwq_dec_nr_active(struct pool_workqueue *pwq)", 0,
     WQ_C, None, None),
    ("pwq_dec_nr_in_flight", "func",
     "static void pwq_dec_nr_in_flight(struct pool_workqueue *pwq, unsigned long work_data)",
     0, WQ_C, None, None),

    # ---------------- cancel family ---------------------------------
    ("try_to_grab_pending", "func",
     "static int try_to_grab_pending(struct work_struct *work, u32 cflags,",
     0, WQ_C, None, None),
    ("work_grab_pending", "func",
     "static bool work_grab_pending(struct work_struct *work, u32 cflags,",
     0, WQ_C, None, None),

    # ---------------- queue chain -----------------------------------
    ("insert_work", "func",
     "static void insert_work(struct pool_workqueue *pwq, struct work_struct *work,",
     0, WQ_C, None, None),
    ("clear_pending_if_disabled", "func",
     "static bool clear_pending_if_disabled(struct work_struct *work)", 0,
     WQ_C, None, None),
    ("__queue_work", "func", "static void __queue_work(int cpu, struct workqueue_struct *wq,",
     0, WQ_C, None, None),
    ("queue_work_on", "func", "bool queue_work_on(int cpu, struct workqueue_struct *wq,",
     0, WQ_C, None, None),

    # ---------------- worker drain ----------------------------------
    ("process_one_work", "func",
     "static void process_one_work(struct worker *worker, struct work_struct *work)",
     0, WQ_C, None, None),
    ("process_scheduled_works", "func",
     "static void process_scheduled_works(struct worker *worker)", 0,
     WQ_C, None, None),

    # ---------------- flush family ----------------------------------
    ("wq_barrier_struct", "func", "struct wq_barrier {", 0, WQ_C, None,
     None),
    ("wq_barrier_func", "func",
     "static void wq_barrier_func(struct work_struct *work)", 0, WQ_C,
     None, None),
    ("insert_wq_barrier", "func",
     "static void insert_wq_barrier(struct pool_workqueue *pwq,", 0, WQ_C,
     None, None),
    ("check_flush_dependency", "func",
     "static void check_flush_dependency(struct workqueue_struct *target_wq,",
     0, WQ_C, None, None),
    ("start_flush_work", "func",
     "static bool start_flush_work(struct work_struct *work, struct wq_barrier *barr,",
     0, WQ_C, None, None),
    ("__flush_work", "func",
     "static bool __flush_work(struct work_struct *work, bool from_cancel)",
     0, WQ_C, None, None),
    ("flush_work", "func", "bool flush_work(struct work_struct *work)", 0,
     WQ_C, None, None),

    # ---------------- cancel/enable wrappers ------------------------
    # (__cancel_work* calls enable_work: definition order.)
    ("enable_work", "func", "bool enable_work(struct work_struct *work)",
     0, WQ_C, None, None),
    ("__cancel_work", "func",
     "static bool __cancel_work(struct work_struct *work, u32 cflags)", 0,
     WQ_C, None, None),
    ("__cancel_work_sync", "func",
     "static bool __cancel_work_sync(struct work_struct *work, u32 cflags)",
     0, WQ_C, None, None),
    ("cancel_work", "func", "bool cancel_work(struct work_struct *work)",
     0, WQ_C, None, None),
    ("cancel_work_sync", "func",
     "bool cancel_work_sync(struct work_struct *work)", 0, WQ_C, None,
     None),
    ("disable_work", "func", "bool disable_work(struct work_struct *work)",
     0, WQ_C, None, None),

    # ---------------- vmalloc deferred vfree ------------------------
    ("vfree_deferred", "func", "struct vfree_deferred {", 0, VMALLOC_C,
     None, None),
    ("vfree_deferred_percpu", "line",
     "static DEFINE_PER_CPU(struct vfree_deferred, vfree_deferred);", 0,
     VMALLOC_C, None, None),
    ("delayed_vfree_work", "func",
     "static void delayed_vfree_work(struct work_struct *w)", 0,
     VMALLOC_C, None, "llist_del_all"),
    ("vfree_atomic", "func", "void vfree_atomic(const void *addr)", 0,
     VMALLOC_C, None, "llist_add"),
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
    """Brace balance ignoring comments, string and char literals (the
    work_data doc-comments contain a brace-drawing ASCII diagram)."""
    depth = 0
    seen_open = False
    in_block_comment = False
    for i in range(start, len(lines)):
        line = lines[i]
        j = 0
        while j < len(line):
            ch = line[j]
            if in_block_comment:
                if line.startswith("*/", j):
                    in_block_comment = False
                    j += 2
                    continue
                j += 1
                continue
            if line.startswith("/*", j):
                in_block_comment = True
                j += 2
                continue
            if line.startswith("//", j):
                break
            if ch in "\"'":
                quote = ch
                j += 1
                while j < len(line):
                    if line[j] == "\\":
                        j += 2
                        continue
                    if line[j] == quote:
                        j += 1
                        break
                    j += 1
                continue
            if ch == "{":
                depth += 1
                seen_open = True
            elif ch == "}":
                depth -= 1
            if seen_open and depth == 0:
                return i
            j += 1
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
