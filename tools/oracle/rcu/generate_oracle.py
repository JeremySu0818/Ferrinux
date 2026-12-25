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
TREE_STALL_H = "kernel/rcu/tree_stall.h"
TREE_H = "kernel/rcu/tree.h"
TREE_EXP_H = "kernel/rcu/tree_exp.h"
# M-B.30 (G-4d(i)) xarray-under-test sources (the SAME anchors as
# tools/oracle/xarray/generate_oracle.py — one machine, one harness).
XA_H = "include/linux/xarray.h"
XA_C = "lib/xarray.c"
RT_C = "lib/radix-tree.c"
RT_H = "include/linux/radix-tree.h"
GFP_T = "include/linux/gfp_types.h"
GFP_H = "include/linux/gfp.h"
TREE_NOCB_H = "kernel/rcu/tree_nocb.h"

# The reference-config pins (design rcu-callback-slice.md §1; the GP
# rows added for rcu-grace-slice.md §1).
CONFIG_PINS = {
    "CONFIG_TREE_RCU": 1,
    "CONFIG_TINY_RCU": 0,
    "CONFIG_RCU_LAZY": 0,
    "CONFIG_RCU_NOCB_CPU": 0,
    "CONFIG_RCU_EXPERT": 0,
    "CONFIG_DEBUG_OBJECTS": 0,
    "CONFIG_RCU_TRACE": 1,
    "CONFIG_NR_CPUS": 64,
    "CONFIG_PREEMPT_RCU": 1,
    "CONFIG_PREEMPT": 0,  # -> RCU_BOOST unset (the #else boost stubs)
    "CONFIG_RCU_BOOST": 0,
    "CONFIG_RCU_STALL_COMMON": 1,  # the stall recorders are REAL
    "CONFIG_NO_HZ_FULL": 0,
    "CONFIG_HOTPLUG_CPU": 1,
    # M-B.30 xarray-under-test pins (the xarray-oracle set):
    "CONFIG_XARRAY_MULTI": 1,
    "CONFIG_BASE_SMALL": 0,
    "CONFIG_XARRAY_DEBUG": 0,
    "CONFIG_LOCKDEP": 0,
    "CONFIG_KASAN_HW_TAGS": 0,
    # M-B.31 (task row): the reader pair's compile-out gates (the
    # __rcu_read_lock/:416 warn + :419 need_qs leg and the
    # __rcu_read_unlock/:442 warn are all INERT under these).
    "CONFIG_PROVE_LOCKING": 0,
    "CONFIG_RCU_STRICT_GRACE_PERIOD": 0,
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
    # =================================================================
    # M-B.26 grace slice (design rcu-grace-slice.md §3) — the GP
    # state machine, verbatim. rcu.h sequence arithmetic:
    ("seq_start", "func",
     "static inline void rcu_seq_start(unsigned long *sp)", 0,
     RCU_H, None, None),
    ("seq_endval", "func",
     "static inline unsigned long rcu_seq_endval(unsigned long *sp)", 0,
     RCU_H, None, None),
    ("seq_end", "func",
     "static inline void rcu_seq_end(unsigned long *sp)", 0,
     RCU_H, None, None),
    ("seq_snap", "func",
     "static inline unsigned long rcu_seq_snap(unsigned long *sp)", 0,
     RCU_H, None, None),
    ("seq_started", "func",
     "static inline bool rcu_seq_started(unsigned long *sp, unsigned long s)",
     0, RCU_H, None, None),
    ("seq_completed_gp", "func",
     "static inline bool rcu_seq_completed_gp(unsigned long old, unsigned long new)",
     0, RCU_H, None, None),
    ("seq_new_gp", "func",
     "static inline bool rcu_seq_new_gp(unsigned long old, unsigned long new)",
     0, RCU_H, None, None),
    # --- tree.c GP machinery (occurrence 1 where a forward
    #     declaration pre-exists; report_rdp's signature line 2):
    ("rcu_gpnum_ovf", "func",
     "static void rcu_gpnum_ovf(struct rcu_node *rnp, struct rcu_data *rdp)",
     0, TREE_C, None, None),
    ("accel_cbs", "func",
     "static bool rcu_accelerate_cbs(struct rcu_node *rnp, struct rcu_data *rdp)",
     0, TREE_C, None, None),
    ("accel_cbs_unlocked", "func",
     "static void rcu_accelerate_cbs_unlocked(struct rcu_node *rnp,",
     0, TREE_C, None, None),
    ("start_this_gp", "func",
     "static bool rcu_start_this_gp(struct rcu_node *rnp_start, struct rcu_data *rdp,",
     0, TREE_C, None, None),
    ("future_gp_cleanup", "func",
     "static bool rcu_future_gp_cleanup(struct rcu_node *rnp)", 0,
     TREE_C, None, None),
    ("kthread_wake", "func",
     "static void rcu_gp_kthread_wake(void)", 0, TREE_C, None, None),
    ("advance_cbs", "func",
     "static bool rcu_advance_cbs(struct rcu_node *rnp, struct rcu_data *rdp)",
     0, TREE_C, None, None),
    ("note_gp_changes", "func",
     "static void note_gp_changes(struct rcu_data *rdp)", 0,
     TREE_C, None, "__note_gp_changes"),
    ("strict_gp_check_qs", "func",
     "static void rcu_strict_gp_check_qs(void)", 0, TREE_C, None, None),
    ("note_gp_core", "func",
     "static bool __note_gp_changes(struct rcu_node *rnp, struct rcu_data *rdp)",
     0, TREE_C, None, None),
    ("gp_slow", "func", "static void rcu_gp_slow(int delay)", 0,
     TREE_C, None, None),
    ("get_state_full", "func",
     "void get_state_synchronize_rcu_full(struct rcu_gp_seq *gsp)", 0,
     TREE_C, None, None),
    ("sr_is_wait_head", "func",
     "static bool rcu_sr_is_wait_head(struct llist_node *node)", 0,
     TREE_C, None, None),
    ("sr_get_wait_head", "func",
     "static struct llist_node *rcu_sr_get_wait_head(void)", 0,
     TREE_C, None, None),
    ("sr_normal_gp_init", "func",
     "static bool rcu_sr_normal_gp_init(void)", 0, TREE_C, None, None),
    ("sr_normal_gp_cleanup", "func",
     "static void rcu_sr_normal_gp_cleanup(void)", 0, TREE_C, None, None),
    ("poll_seq_start", "func",
     "static void rcu_poll_gp_seq_start(unsigned long *snap)", 0,
     TREE_C, None, None),
    ("poll_seq_end", "func",
     "static void rcu_poll_gp_seq_end(unsigned long *snap)", 0,
     TREE_C, None, None),
    ("init_new_rnp", "func",
     "static void rcu_init_new_rnp(struct rcu_node *rnp_leaf)", 1,
     TREE_C, None, None),
    ("cleanup_dead_rnp", "func",
     "static void rcu_cleanup_dead_rnp(struct rcu_node *rnp_leaf)", 1,
     TREE_C, None, None),
    ("gp_init", "func",
     "static noinline_for_stack bool rcu_gp_init(void)", 0,
     TREE_C, None, "rcu_seq_start"),
    ("fqs_check_wake", "func",
     "static bool rcu_gp_fqs_check_wake(int *gfp)", 0, TREE_C, None,
     None),
    ("gp_cleanup", "func", "static noinline void rcu_gp_cleanup(void)",
     0, TREE_C, None, "rcu_seq_end"),
    ("report_rsp", "func",
     "static void rcu_report_qs_rsp(unsigned long flags)", 0,
     TREE_C, None, None),
    ("report_rnp", "func",
     "static void rcu_report_qs_rnp(unsigned long mask, struct rcu_node *rnp,",
     1, TREE_C, None, None),
    ("report_rdp", "backfunc",
     "rcu_report_qs_rdp(struct rcu_data *rdp)", 1, TREE_C, None, None),
    ("check_quiescent", "backfunc",
     "rcu_check_quiescent_state(struct rcu_data *rdp)", 0, TREE_C,
     None, None),
    # --- G-4a FQS forcing (design rcu-grace-slice.md §7): the
    #     watching-snap pair + the scan + the now-REAL
    #     rcu_force_quiescent_state (the g_fqs fail-loud seam retires
    #     — the call_rcu_core kick caller reaches the real body).
    ("watching_in_eqs", "func",
     "static bool rcu_watching_snap_in_eqs(int snap)", 0, TREE_C, None,
     "CT_RCU_WATCHING"),
    ("watching_stopped_since", "func",
     "static bool rcu_watching_snap_stopped_since(struct rcu_data *rdp, int snap)",
     0, TREE_C, None, "ct_rcu_watching_cpu_acquire"),
    ("watching_snap_save", "func",
     "static int rcu_watching_snap_save(struct rcu_data *rdp)", 0,
     TREE_C, None, "watching_snap"),
    ("watching_snap_recheck", "func",
     "static int rcu_watching_snap_recheck(struct rcu_data *rdp)", 0,
     TREE_C, None, "rcu_need_heavy_qs"),
    ("gp_fqs", "func", "static void rcu_gp_fqs(bool first_time)", 0,
     TREE_C, None, "force_qs_rnp"),
    ("force_qs_rnp", "func",
     "static void force_qs_rnp(int (*f)(struct rcu_data *rdp))", 1,
     TREE_C, None, "rcu_report_qs_rnp"),
    ("force_quiescent_state", "func",
     "void rcu_force_quiescent_state(void)", 0, TREE_C, None,
     "RCU_GP_FLAG_FQS"),
    # --- G-4b callback invoke (design rcu-grace-slice.md §7): the
    #     softirq-served rcu_core + the batch invoker + the RAISE leg
    #     (invoke_rcu_core retires from fail-loud to the raise-bit
    #     env model) + the config-inert start-stall guard + the
    #     PREEMPT_RCU deferred-QS guards (inner body stays the
    #     g_dqs fail-loud seam — G-2/G-3 territory).
    ("do_batch_check_time", "func",
     "static bool rcu_do_batch_check_time(long count, long tlimit,",
     0, TREE_C, None, "local_clock"),
    ("do_batch", "func", "static void rcu_do_batch(struct rcu_data *rdp)",
     0, TREE_C, None, "rcu_segcblist_extract_done_cbs"),
    ("core", "func", "static __latent_entropy void rcu_core(void)", 0,
     TREE_C, None, "rcu_check_gp_start_stall"),
    ("invoke_rcu_core", "func", "static void invoke_rcu_core(void)", 1,
     TREE_C, None, "raise_softirq"),
    ("check_gp_start_stall", "func",
     "static void rcu_check_gp_start_stall(struct rcu_node *rnp, const unsigned long gpssdelay)",
     0, TREE_STALL_H, None, "PROVE_RCU"),
    ("preempt_need_deferred_qs", "func",
     "static notrace bool rcu_preempt_need_deferred_qs(struct task_struct *t)",
     0, TREEP_H, None, "rcu_read_unlock_special"),
    ("preempt_deferred_qs", "func",
     "notrace void rcu_preempt_deferred_qs(struct task_struct *t)", 0,
     TREEP_H, None, "rcu_preempt_deferred_qs_irqrestore"),
    # --- G-4c tick/raise sources (design rcu-grace-slice.md §7):
    #     the scheduler tick entry, its pending test (the RAISE
    #     decision), the PREEMPT_RCU flavor hook (immediate QS under
    #     the env constants) and the jiffies-frozen stall witness.
    ("sched_clock_irq", "func",
     "void rcu_sched_clock_irq(int user)", 0, TREE_C, None,
     "rcu_flavor_sched_clock_irq(user)"),
    ("pending", "func", "static int rcu_pending(int user)", 1, TREE_C,
     None, "core_needs_qs && !rdp->cpu_no_qs.b.norm"),
    ("flavor_sched_clock_irq", "func",
     "static void rcu_flavor_sched_clock_irq(int user)", 0, TREEP_H,
     None, "Report immediate QS"),
    ("check_cpu_stall", "func",
     "static void check_cpu_stall(struct rcu_data *rdp)", 0,
     TREE_STALL_H, None, "self_detected = READ_ONCE(rnp->qsmask)"),
    ("stall_kick_kthreads", "func",
     "static void rcu_stall_kick_kthreads(void)", 0, TREE_STALL_H,
     None, "jiffies_kick_kthreads"),
    # --- tree_stall.h (CONFIG_RCU_STALL_COMMON=y — real bookkeeping).
    ("stall_check_time", "func",
     "static void record_gp_stall_check_time(void)", 0, TREE_STALL_H,
     None, None),
    ("zero_stall_ticks", "func",
     "static void zero_cpu_stall_ticks(struct rcu_data *rdp)", 0,
     TREE_STALL_H, None, None),
    # --- tree_plugin.h: the PREEMPT_RCU=y occurrences (the file's
    #     FIRST block; the CONFIG_PREEMPT_RCU #else stubs are the
    #     occ-1/2 tails) and the !RCU_BOOST #else stub (occ 1).
    ("rcu_qs", "func", "static void rcu_qs(void)", 0, TREEP_H, None,
     "cpu_no_qs.b.norm"),
    ("blocked_readers_cgp", "func",
     "static int rcu_preempt_blocked_readers_cgp(struct rcu_node *rnp)",
     0, TREEP_H, None, None),
    ("preempt_has_tasks", "func",
     "static bool rcu_preempt_has_tasks(struct rcu_node *rnp)", 0,
     TREEP_H, None, None),
    ("preempt_check_blocked", "func",
     "static void rcu_preempt_check_blocked_tasks(struct rcu_node *rnp)",
     0, TREEP_H, None, None),
    ("preempt_boost_start_gp", "func",
     "static void rcu_preempt_boost_start_gp(struct rcu_node *rnp)", 1,
     TREEP_H, None, None),
    # --- tree_nocb.h !CONFIG_RCU_NOCB_CPU #else stubs (occ 1).
    ("nocb_gp_cleanup_off", "func",
     "static void rcu_nocb_gp_cleanup(struct swait_queue_head *sq)", 1,
     TREE_NOCB_H, None, None),
    ("nocb_gp_get_off", "func",
     "static struct swait_queue_head *rcu_nocb_gp_get(struct rcu_node *rnp)",
     1, TREE_NOCB_H, None, None),
    ("disable_urgency_upon_qs", "func",
     "static void rcu_disable_urgency_upon_qs(struct rcu_data *rdp)", 0,
     TREE_C, None, None),
    ("gp_slow_suppressed", "func",
     "static bool rcu_gp_slow_is_suppressed(void)", 0, TREE_C, None,
     None),
    # ================= M-B.30 (G-4d(i)): the xarray-under-test =======
    # (the SAME anchor specs as tools/oracle/xarray/generate_oracle.py;
    # the gfp set feeds the frozen xas_alloc GFP_NOWAIT/__xas_nomem
    # legs, the xarray set is the mutation core + wrappers + the
    # node-free leg; the shared 21c RCU seam fragments ALREADY in this
    # list are the SAME frozen code both harnesses compiled.)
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
    # the cmpxchg/insert family (xarray.c:1746-1826 — the forward
    # decl, __xa_cmpxchg, the __xa_cmpxchg_raw DEFINITION inside the
    # span, __xa_insert). The xa_cmpxchg/xa_insert callers are the
    # frozen xarray.h inlines (wholefile).
    ("xa_cmpxchg_insert", "span",
     "static inline void *__xa_cmpxchg_raw(struct xarray *xa, unsigned long index,",
     0, XA_C, "EXPORT_SYMBOL(__xa_insert);", "__xa_insert"),
    # ============ M-B.31 (task row): the PREEMPT_RCU reader pair ====
    # (the include/linux/sched.h:951-954 per-task state accessed
    # through these frozen tree_plugin.h legs; the PROVE_LOCKING
    # warns and the RCU_STRICT_GRACE_PERIOD need_qs leg are
    # compile-time OUT per the config pins but STILL typechecked —
    # hence RCU_NEST_PMAX and the harness's rcu_state.gp_kthread
    # field are load-bearing for the dead code).
    ("rcu_nest_pmax", "line", "#define RCU_NEST_PMAX", 0, TREEP_H,
     None, None),
    ("preempt_read_enter", "func",
     "static void rcu_preempt_read_enter(void)", 0, TREEP_H, None,
     "rcu_read_lock_nesting"),
    ("preempt_read_exit", "func",
     "static int rcu_preempt_read_exit(void)", 0, TREEP_H, None,
     "rcu_read_lock_nesting"),
    ("preempt_depth_set", "func",
     "static void rcu_preempt_depth_set(int val)", 0, TREEP_H, None,
     None),
    ("rcu_read_lock_frozen", "func", "void __rcu_read_lock(void)", 0,
     TREEP_H, None, "rcu_preempt_read_enter"),
    ("rcu_read_unlock_frozen", "func", "void __rcu_read_unlock(void)",
     0, TREEP_H, None, "rcu_read_unlock_special"),
    # the rcupdate.h:100 accessor (replaces the harness's old
    # env-0 stub — it still reads 0 in every grammar that never
    # runs the reader pair, so the legacy corpora are unchanged).
    ("rcu_preempt_depth_macro", "line", "#define rcu_preempt_depth()",
     0, RUPDATE_H, None, "rcu_read_lock_nesting"),
    # ====== M-B.32 (G-2/G-3): the blocked-reader machinery =======
    # (docs/design/rcu-reader-block.md §1. The !RCU_BOOST
    # initiate_boost stub replaces the g_boost fail-loud; the
    # deferred-QS family + rcu_read_unlock_special replace the
    # g_dqs/g_special seams; the report_rsp half was ALREADY
    # frozen (M-B.26) and is REUSED. All legs run single-node
    # with expmask ≡ 0 / exp_tasks ≡ NULL (no expedited GP).)
    ("defer_qs_consts", "span", "#define DEFER_QS_IDLE", 0, TREE_H,
     "#define DEFER_QS_PENDING", None),
    ("defer_qs_clear", "func",
     "static inline void rcu_defer_qs_clear(struct rcu_data *rdp)", 0,
     TREE_H, None, "defer_qs_pending"),
    ("preempt_next_node_entry", "backfunc",
     "rcu_next_node_entry(struct task_struct *t,",
     0, TREEP_H, None, None),
    ("sync_exp_done", "func",
     "static bool sync_rcu_exp_done(struct rcu_node *rnp)", 0,
     TREE_EXP_H, None, "expmask"),
    ("report_unblock_qs_rnp", "backfunc",
     "rcu_report_unblock_qs_rnp(struct rcu_node *rnp, unsigned long flags)",
     0, TREE_C, None, "rcu_preempt_blocked_readers_cgp"),
    ("deferred_qs_irqrestore", "backfunc",
     "rcu_preempt_deferred_qs_irqrestore(struct task_struct *t, unsigned long flags)",
     0, TREEP_H, None, "list_del_init"),
    ("unlock_needs_exp_handling", "func",
     "static bool rcu_unlock_needs_exp_handling(struct task_struct *t,",
     0, TREEP_H, None, "expmask"),
    ("read_unlock_special", "func",
     "static void rcu_read_unlock_special(struct task_struct *t)", 1,
     TREEP_H, None, "rcu_preempt_deferred_qs_irqrestore"),
    ("preempt_ctxt_queue", "func",
     "static void rcu_preempt_ctxt_queue(struct rcu_node *rnp, struct rcu_data *rdp)",
     0, TREEP_H, None, "blkd_state"),
    ("note_context_switch", "func",
     "void rcu_note_context_switch(bool preempt)", 0, TREEP_H, None,
     "rcu_preempt_ctxt_queue"),
    ("initiate_boost_off", "func",
     "static void rcu_initiate_boost(struct rcu_node *rnp, unsigned long flags)",
     1, TREEP_H, None, "raw_spin_unlock_irqrestore_rcu_node"),
]

# Synthetic completions for span fragments cut inside a conditional
# block (the frozen text is NOT edited — the pad is recorded in
# provenance.json): the gfp_bits span ends at the #ifdef CONFIG_LOCKDEP
# branch's #define (the pinned config leaves LOCKDEP unset -> gcc
# takes the #else), so the block's #else/#endif are added verbatim in
# shape. (The tools/oracle/xarray/generate_oracle.py pad, ported.)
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
    """Step back over bare qualifier lines (the two-line
    `static void\\n__call_rcu_common(...)` signature)."""
    quals = {"static void", "static int", "static bool", "static long",
             "void", "int", "bool", "long",
             # M-B.32: the two-line signatures of the frozen family.
             "static struct list_head *", "static notrace void",
             "static void __maybe_unused"}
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

    # M-B.26 grace slice: the GP scenarios (concrete scripts over the
    # machine — the G/Q/C ops ARE the scripted schedule; both sides
    # replay identical op lists, so no fuzz expander is needed to be
    # byte-exact; the runtime return values they branch on — e.g.
    # rcu_gp_init()'s bool — are deterministic functions of the
    # scripted state, verified by the byte-diff itself).
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)),
                           "scenarios-gp.txt"),
              encoding="utf-8") as f:
        corpus_gp = [l for l in f.read().splitlines() if l.strip()]

    with open(os.path.join(args.out, "corpus-gp.txt"), "w",
              encoding="utf-8") as f:
        f.write("\n".join(corpus_gp) + "\n")

    # M-B.30 (G-4d(i)) xarray slice: hand-written end-to-end scenarios
    # (xarray ops + the machine G/Q/C/F + R dispatch — the scripted
    # schedule model of corpus-gp extended with the lowercase xarray
    # verbs; no fuzz expander at this phase, same rationale as
    # corpus-gp).
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)),
                           "scenarios-xa.txt"),
              encoding="utf-8") as f:
        corpus_xa = [l for l in f.read().splitlines() if l.strip()]

    with open(os.path.join(args.out, "corpus-xa.txt"), "w",
              encoding="utf-8") as f:
        f.write("\n".join(corpus_xa) + "\n")

    # M-B.31 (task row): the per-task PREEMPT_RCU reader-state
    # scenarios (v/u run the frozen reader pair over the task pool;
    # j/d/p are the current-switch and env-scripting verbs; the `B`
    # boot is the task-pool boot — hand-written, concrete, the same
    # no-fuzz rationale as corpus-gp/corpus-xa).
    with open(os.path.join(os.path.dirname(os.path.abspath(__file__)),
                           "scenarios-task.txt"),
              encoding="utf-8") as f:
        corpus_task = [l for l in f.read().splitlines() if l.strip()]

    with open(os.path.join(args.out, "corpus-task.txt"), "w",
              encoding="utf-8") as f:
        f.write("\n".join(corpus_task) + "\n")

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
        "corpus_gp_scenarios": sum(1 for l in corpus_gp
                                   if l.startswith("# scenario")),
        "corpus_gp_ops": sum(1 for l in corpus_gp
                             if not l.startswith("#")),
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
