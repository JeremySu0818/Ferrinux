#!/usr/bin/env python3
# SPDX-License-Identifier: GPL-2.0-only
"""M-B.13d.1 SLUB init-chain oracle generator — extracts the baseline
fragments used by the init-chain oracle harness from the FROZEN
reference tree.

Provenance model (AGENTS.md: the original implementation defines the
specification; differential experiments are the resolution mechanism;
identical to the buddy-free/buddy-alloc generators):
  - Source: /home/jeremy/ferrinux-ref/linux (frozen read-only, v7.3.9,
    commit d88db0afbbce). The tree is never modified; extraction reads
    only.
  - Anchors: unique signature substrings (constants below — a zero-match
    is a loud failure; the Nth match (0-based `occurrence`) is selected).
  - Extraction: anchor line -> first '{' -> brace-balanced end.
  - Every extracted fragment is recorded (anchor, start/end line,
    sha256 of the fragment text) in provenance.json next to the output.

DESIGN BOUNDARY (design §3.14; recorded in README.md when the harness
lands): only FUNCTIONS are extracted (the algorithmic core).
Structs/enums/macros/trivial environment are HARNESS COPIES with
citations in oracle_main.c — compile-verified against the frozen
fragments (any drift that breaks the fragments fails the oracle build
loudly). The following are harness copies/stubs (NOT extracted) with
their citations:
  - struct kmem_cache / struct slab / struct slab_sheaf / struct
    node_barn / struct kmem_cache_node / struct kmem_cache_args /
    struct slab_obj_iter / enum add_mode / enum kmalloc_cache_type /
    slab_flags_t / gfp_t: the harness's C models (the mirror's
    Rust counterparts — SlabTable/KmemCache/Sheaf/Barn/NodeLists —
    design §3.13).
  - inc_slabs_node / dec_slabs_node: the reference config has
    CONFIG_SLUB_DEBUG=y → the frozen ACTIVE versions (slub.c:1711-1723,
    occurrence 0 — the #else stubs at 2068-2072 do NOT compile) are
    EXTRACTED verbatim: they atomic_long_inc/add/dec/sub the
    kmem_cache_node n->nr_slabs / n->total_objects. The harness models
    atomic_long_t as a plain long (single-threaded → the atomic ops are
    inert increments) + the kmem_cache_node SLUB_DEBUG fields
    (nr_slabs/total_objects/full). The mirror tracks the counters
    ACTIVELY (slab.rs inc_slabs/dec_slabs — the c.1 convention) → the
    oracle dump INCLUDES them (the stronger differential; the init
    chain is inc-only → no underflow). Runtime debug
    (kmem_cache_debug_flags / __slub_debug_enabled) is FALSE
    (CONFIG_SLUB_DEBUG_ON unset, no slub_debug=) → the calculate_sizes/
    bootstrap/init_object SLUB_DEBUG branches are runtime-inert for the
    default caches (no SLAB_POISON/RED_ZONE/STORE_USER; n->full empty
    during init) — the geometry is unchanged (verified §3.14).
  - The list primitives (INIT_LIST_HEAD/list_add/list_add_tail/
    list_for_each_entry/list_del/list_first_entry), the per-CPU
    accessors (per_cpu_ptr/this_cpu_ptr/for_each_possible_cpu), the
    spinlock/local-lock stubs (single-threaded → outcome-inert — the
    mirror's recorded convention), kfree/kmalloc_node/kmalloc_flags/
    kmalloc_size_roundup/kmalloc_index/kmem_cache_alloc_node/
    kmem_cache_zalloc/alloc_percpu/free_percpu, set_freepointer/
    get_freepointer, slab_address/object_address, account_slab/
    unaccount_slab, the buddy backend (alloc_frozen_pages/_nolock/
    __alloc_frozen_pages — the deterministic FIFO stub — design §3.14
    §4), the page metadata (__SetPageSlab/page_slab/page_is_pfmemalloc/
    slab_set_pfmemalloc/compount_order), the node masks
    (for_each_node_state/for_each_online_node/for_each_node_mask/
    node_set/slab_nodes/slab_barn_nodes — single node ≡ {0}), the
    cache masks (for_each_kmem_cache_node), cache_has_sheaves,
    cache_line_size, the slab tunables (slub_min_order/max_order/
    min_objects), nr_cpu_ids/nr_node_ids, the kmalloc_caches map, the
    pr_info/pr_err/BUG_ON/VM_WARN_ON_ONCE/assert stubs, the
    kmem_cache_flags/slab_flags machinery, the codetag/obj_ext
    (CONFIG_SLAB_OBJ_EXT unset → the empty stubs), the freelist
    hardening/random (config off → the identity/random-stub), the
    hash_pointers_finalize/slab_obj_ext_has_codetag_init/
    debug_guardpage_minorder/init_freelist_randomization/
    cpuhp_setup_state_nocalls (the registration CAPTURES the
    teardown fn — the offline corpus's D record invokes the FROZEN
    slub_cpu_dead)/hotplug_node_notifier (the recorded dead
    init prologue/epilogue — design §3.13/§3.12).
  - calculate_min_partial: NOT a baseline function — the min_partial
    computation is INLINE in do_kmem_cache_create (slub.c:8861-8862;
    the mirror factored it into cache.rs — extracted via
    do_kmem_cache_create).

Fragment set = the init-chain family + the ALLOC-PATH dispatch layer
(design §3.14 d.1 — the anchor family; the charging crux): the init
chain (kmem_cache_init → create_boot_cache/bootstrap/create_kmalloc_caches/
bootstrap_kmalloc_sheaves), the slab core (allocate_slab/alloc_slab_page/
new_slab/alloc_from_new_slab/build_slab_freelist/the object iterators/
the partial-list primitives/the slab bit + freelist-update family),
the sheaf allocation (__alloc_empty_sheaf/alloc_empty_sheaf/
free_empty_sheaf/barn_init), the geometry (calculate_sizes/
calculate_sheaf_capacity/calculate_alignment), AND the alloc path
(the __slab_free family/discarded-slab core, the barn ops, the
partial scan, the refill family, __pcs_replace_empty_main,
alloc_from_pcs, the pre/post hooks, ___slab_alloc/slab_alloc_node,
the kmem_cache_alloc(_node)/kmalloc entries — the d.1 anchor's
kmalloc/descriptor charging resolves here: the init chain's
kmalloc_flags/kmalloc_node/kmem_cache_zalloc/kmem_cache_alloc_node
calls chain through __do_kmalloc_node → slab_alloc_node). The
harness provides the forward declarations the kernel resolves via
headers (the mm/slab.h inlines + the refill_objects prototype).
The free object-flow family (d.2) + the bulk family (M-B.13f)
extend this set further.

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

SLUB_C = "mm/slub.c"
SLAB_COMMON_C = "mm/slab_common.c"

# Fragments to extract, in DEPENDENCY ORDER (C requires definition
# before use; the harness compiles oracle_generated.c in this order).
# Each entry: (label, anchor substring, pre_lines, source file relative
# to the tree root, occurrence). `pre_lines` covers signatures whose
# declaration spans multiple lines (the anchor is the SECOND line; the
# signature's first line is prepended). `occurrence` selects the Nth
# anchor match (0-based).
FUNCTIONS = [
    # --- leaf inlines/accessors (no SLUB cross-dependencies).
    ("get_node",
     "static inline struct kmem_cache_node *get_node(struct kmem_cache *s, int node)",
     0, SLUB_C, 0),
    ("get_barn_node",
     "static inline struct node_barn *get_barn_node(struct kmem_cache *s, int node)",
     0, SLUB_C, 0),
    # --- the SLUB_DEBUG=y-active slab counters (slub.c:1711-1723 —
    #     occurrence 0 = the ACTIVE versions; the #else stubs at
    #     2068-2072 do NOT compile under CONFIG_SLUB_DEBUG=y). The
    #     anchors are the single-line signatures (the stubs are
    #     multi-line, so they do NOT match). Called by the extracted
    #     alloc_from_new_slab (:4528) + early_kmem_cache_node_alloc
    #     (:7888) during init (inc-only → no underflow).
    ("inc_slabs_node",
     "static inline void inc_slabs_node(struct kmem_cache *s, int node, int objects)",
     0, SLUB_C, 0),
    ("dec_slabs_node",
     "static inline void dec_slabs_node(struct kmem_cache *s, int node, int objects)",
     0, SLUB_C, 0),
    # --- the order-objects encoding (oo_make/oo_order/oo_objects +
    #     order_objects — pure arithmetic; used by calculate_sizes/
    #     allocate_slab/alloc_from_new_slab). order_objects first
    #     (oo_make calls it).
    ("order_objects",
     "static inline unsigned int order_objects(unsigned int order, unsigned int size)",
     0, SLUB_C, 0),
    ("oo_make",
     "static inline struct kmem_cache_order_objects oo_make(unsigned int order,",
     0, SLUB_C, 0),
    ("oo_order",
     "static inline unsigned int oo_order(struct kmem_cache_order_objects x)",
     0, SLUB_C, 0),
    ("oo_objects",
     "static inline unsigned int oo_objects(struct kmem_cache_order_objects x)",
     0, SLUB_C, 0),
    # --- the freelist-pointer family (FREELIST_HARDENED off → the
    #     encode/decode are the identity; used by build_slab_freelist/
    #     next_slab_obj). freeptr_t + kasan_reset_tag are harness
    #     copies (design boundary). encode before set, decode before
    #     get.
    ("freelist_ptr_encode",
     "static inline freeptr_t freelist_ptr_encode(const struct kmem_cache *s,",
     0, SLUB_C, 0),
    ("freelist_ptr_decode",
     "static inline void *freelist_ptr_decode(const struct kmem_cache *s,",
     0, SLUB_C, 0),
    ("set_freepointer",
     "static inline void set_freepointer(struct kmem_cache *s, void *object, void *fp)",
     0, SLUB_C, 0),
    ("get_freepointer",
     "static inline void *get_freepointer(struct kmem_cache *s, void *object)",
     0, SLUB_C, 0),
    ("calculate_alignment",
     "static unsigned int calculate_alignment(slab_flags_t flags,",
     0, SLAB_COMMON_C, 0),
    ("barn_init",
     "static void barn_init(struct node_barn *barn)",
     0, SLUB_C, 0),
    # --- the slab object iterators + the freelist build.
    ("next_slab_obj",
     "static inline void *next_slab_obj(struct kmem_cache *s,",
     0, SLUB_C, 0),
    ("init_slab_obj_iter",
     "static inline void init_slab_obj_iter(struct kmem_cache *s, struct slab *slab,",
     0, SLUB_C, 0),
    ("build_slab_freelist",
     "static inline void build_slab_freelist(struct kmem_cache *s, struct slab *slab,",
     0, SLUB_C, 0),
    # --- the slab bit/freelist-update family (slub.c:584-750 + 3577-3623).
    #     REQUIRED BEFORE __add_partial (it calls set_node_partial_state)
    #     and before the appended alloc chain (slab_update_freelist).
    #     The harness models memdesc_flags_t verbatim (mm_types.h:38-41)
    #     + the enum slab_flags copy (slub.c:193-197: SL_locked=PG_locked,
    #     SL_partial=PG_workingset, SL_pfmemalloc=PG_active) + the
    #     bitops primitives (single-threaded → outcome-inert).
    ("freeptr_outside_object",
     "static inline bool freeptr_outside_object(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("slab_test_pfmemalloc",
     "static inline bool slab_test_pfmemalloc(const struct slab *slab)",
     0, SLUB_C, 0),
    ("slab_set_pfmemalloc",
     "static inline void slab_set_pfmemalloc(struct slab *slab)",
     0, SLUB_C, 0),
    ("__slab_clear_pfmemalloc",
     "static inline void __slab_clear_pfmemalloc(struct slab *slab)",
     0, SLUB_C, 0),
    ("slab_lock",
     "static __always_inline void slab_lock(struct slab *slab)",
     0, SLUB_C, 0),
    ("slab_unlock",
     "static __always_inline void slab_unlock(struct slab *slab)",
     0, SLUB_C, 0),
    ("__update_freelist_fast",
     "__update_freelist_fast(struct slab *slab, struct freelist_counters *old,",
     1, SLUB_C, 0),
    ("__update_freelist_slow",
     "__update_freelist_slow(struct slab *slab, struct freelist_counters *old,",
     1, SLUB_C, 0),
    ("__slab_update_freelist",
     "bool __slab_update_freelist(struct kmem_cache *s, struct slab *slab,",
     0, SLUB_C, 0),
    ("slab_update_freelist",
     "bool slab_update_freelist(struct kmem_cache *s, struct slab *slab,",
     0, SLUB_C, 0),
    ("slab_test_node_partial",
     "static inline bool slab_test_node_partial(const struct slab *slab)",
     0, SLUB_C, 0),
    ("slab_set_node_partial",
     "static inline void slab_set_node_partial(struct slab *slab)",
     0, SLUB_C, 0),
    ("slab_clear_node_partial",
     "static inline void slab_clear_node_partial(struct slab *slab)",
     0, SLUB_C, 0),
    ("set_node_partial_state",
     "static inline void set_node_partial_state(struct kmem_cache_node *n,",
     0, SLUB_C, 0),
    ("clear_node_partial_state",
     "static inline void clear_node_partial_state(struct kmem_cache_node *n,",
     0, SLUB_C, 0),
    # --- the partial-list primitives (__add_partial is the lockless
    #     core; add_partial/remove_partial wrap it with the list_lock).
    ("__add_partial",
     "__add_partial(struct kmem_cache_node *n, struct slab *slab, enum add_mode mode)",
     1, SLUB_C, 0),
    ("add_partial",
     "static inline void add_partial(struct kmem_cache_node *n,",
     0, SLUB_C, 0),
    ("remove_partial",
     "static inline void remove_partial(struct kmem_cache_node *n,",
     0, SLUB_C, 0),
    # --- the slab page allocation (the buddy-backend call site —
    #     alloc_slab_page:3339-3364 — design §3.14 §4).
    ("alloc_slab_page",
     "static inline struct slab *alloc_slab_page(gfp_t flags, int node,",
     0, SLUB_C, 0),
    ("allocate_slab",
     "static struct slab *allocate_slab(struct kmem_cache *s, gfp_t flags,",
     0, SLUB_C, 0),
    ("new_slab",
     "static struct slab *new_slab(struct kmem_cache *s, gfp_t flags,",
     0, SLUB_C, 0),
    ("alloc_from_new_slab",
     "static unsigned int alloc_from_new_slab(struct kmem_cache *s, struct slab *slab,",
     0, SLUB_C, 0),
    # --- the sheaf allocation (the init chain's charging path).
    ("__alloc_empty_sheaf",
     "static struct slab_sheaf *__alloc_empty_sheaf(struct kmem_cache *s, gfp_t gfp,",
     0, SLUB_C, 0),
    ("alloc_empty_sheaf",
     "static inline struct slab_sheaf *alloc_empty_sheaf(struct kmem_cache *s,",
     0, SLUB_C, 0),
    ("free_empty_sheaf",
     "static void free_empty_sheaf(struct kmem_cache *s, struct slab_sheaf *sheaf)",
     0, SLUB_C, 0),
    # --- the geometry (calculate_sizes calls calculate_sheaf_capacity).
    ("calculate_sheaf_capacity",
     "static unsigned int calculate_sheaf_capacity(struct kmem_cache *s,",
     0, SLUB_C, 0),
    ("calculate_sizes",
     "static int calculate_sizes(struct kmem_cache_args *args, struct kmem_cache *s)",
     0, SLUB_C, 0),
    # --- the init chain (dependency order).
    ("init_kmem_cache_node",
     "init_kmem_cache_node(struct kmem_cache_node *n)",
     1, SLUB_C, 0),
    ("init_percpu_sheaves",
     "static int init_percpu_sheaves(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("early_kmem_cache_node_alloc",
     "static void early_kmem_cache_node_alloc(int node)",
     0, SLUB_C, 0),
    ("init_kmem_cache_nodes",
     "static int init_kmem_cache_nodes(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("do_kmem_cache_create",
     "int do_kmem_cache_create(struct kmem_cache *s, const char *name,",
     0, SLUB_C, 0),
    ("create_boot_cache",
     "void __init create_boot_cache(struct kmem_cache *s, const char *name,",
     0, SLAB_COMMON_C, 0),
    ("bootstrap",
     "static struct kmem_cache * __init bootstrap(struct kmem_cache *static_cache)",
     0, SLUB_C, 0),
    ("bootstrap_cache_sheaves",
     "static void __init bootstrap_cache_sheaves(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("bootstrap_kmalloc_sheaves",
     "static void __init bootstrap_kmalloc_sheaves(void)",
     0, SLUB_C, 0),
    ("create_kmalloc_cache",
     "static struct kmem_cache *__init create_kmalloc_cache(const char *name,",
     0, SLAB_COMMON_C, 0),
    ("new_kmalloc_cache",
     "new_kmalloc_cache(int idx, enum kmalloc_cache_type type)",
     1, SLAB_COMMON_C, 0),
    ("create_kmalloc_caches",
     "void __init create_kmalloc_caches(void)",
     0, SLAB_COMMON_C, 0),
    ("kmem_cache_init",
     "void __init kmem_cache_init(void)",
     0, SLUB_C, 0),
    # === the M-B.13f.2b CREATE/MERGE path (the consumer cache creation +
    # === the slab merging). Dependency order: calculate_alignment (the
    # === align floor) -> the unmergeability gates -> the merge walk ->
    # === the alias -> create_cache -> __kmem_cache_create_args. The
    # === harness provides the masks (SLAB_MERGE_SAME/NEVER_MERGE/
    # === PERMITTED), the stubs (slab_nomerge/slab_mutex/kstrdup_const/
    # === static_branch_enable/sysfs_slab_alias/kmem_cache_sanity_check)
    # === + kmem_cache_flags/calculate_sizes/do_kmem_cache_create/
    # === kmem_cache_zalloc. __kmem_cache_alias's signature splits across
    # === two lines (the return type on the prior line) -> pre_lines=1.
    ("slab_unmergeable",
     "int slab_unmergeable(struct kmem_cache *s)",
     0, SLAB_COMMON_C, 0),
    ("slab_args_unmergeable",
     "bool slab_args_unmergeable(struct kmem_cache_args *args, slab_flags_t flags)",
     0, SLAB_COMMON_C, 0),
    ("find_mergeable",
     "static struct kmem_cache *find_mergeable(unsigned int size, slab_flags_t flags,",
     0, SLAB_COMMON_C, 0),
    ("create_cache",
     "static struct kmem_cache *create_cache(const char *name,",
     0, SLAB_COMMON_C, 0),
    ("__kmem_cache_alias",
     "__kmem_cache_alias(const char *name, unsigned int size, slab_flags_t flags,",
     1, SLAB_COMMON_C, 0),
    ("__kmem_cache_create_args",
     "struct kmem_cache *__kmem_cache_create_args(const char *name,",
     0, SLAB_COMMON_C, 0),
    # === the ALLOC-PATH dispatch layer (design §3.14 inventory group
    # === "ALLOC PATH"; the d.1 anchor's charging crux — the init
    # === chain's kmalloc/kmem_cache_zalloc/kmalloc_node/kmem_cache_alloc_node
    # === calls resolve here: kmalloc_flags → __kmalloc_flags_noprof →
    # === __do_kmalloc_node → slab_alloc_node → alloc_from_pcs/___slab_alloc
    # === → the sheaf/barn/partial/refill machinery. Dependency order:
    # === the free core (__slab_free family) first — __refill_objects_node
    # === (the refill overflow path) consumes it; then the partial scan,
    # === the barn ops, the refill family, the pcs replace, the hooks,
    # === the alloc entries, the kmalloc entries. The harness provides
    # === the forward declarations the kernel resolves via headers
    # === (mm/slab.h inlines + the refill_objects prototype slub.c:2873).
    ("__free_slab",
     "__free_slab(struct kmem_cache *s, struct slab *slab, bool allow_spin)",
     0, SLUB_C, 0),
    ("rcu_free_slab",
     "static void rcu_free_slab(struct rcu_head *h)",
     0, SLUB_C, 0),
    ("free_slab",
     "static void free_slab(struct kmem_cache *s, struct slab *slab)",
     0, SLUB_C, 0),
    ("discard_slab",
     "static void discard_slab(struct kmem_cache *s, struct slab *slab)",
     0, SLUB_C, 0),
    ("__slab_free",
     "__slab_free(struct kmem_cache *s, struct slab *slab,",
     0, SLUB_C, 0),
    ("get_freelist_nofreeze",
     "get_freelist_nofreeze(struct kmem_cache *s, struct slab *slab,",
     0, SLUB_C, 0),
    ("maybe_wipe_obj_freeptr",
     "void maybe_wipe_obj_freeptr(struct kmem_cache *s,",
     0, SLUB_C, 0),
    # pfmemalloc_match: the prototype (slub.c:3818) is hit 0; the
    # definition (:4432) is hit 1.
    ("pfmemalloc_match",
     "static inline bool pfmemalloc_match(struct slab *slab, gfp_t gfpflags)",
     0, SLUB_C, 1),
    ("__slab_try_return_freelist",
     "__slab_try_return_freelist(struct kmem_cache *s,",
     0, SLUB_C, 0),
    # --- the detached-freelist core (the bulk-free machinery — d.2).
    #     build_detached_freelist first (__kmem_cache_free_bulk calls
    #     it); __kmem_cache_free_bulk BEFORE the flush family (the
    #     anchor matches the forward declaration slub.c:2905 too —
    #     occurrence 1 = the definition :7312) + sheaf_flush_unused
    #     (:2991) + free_to_pcs_bulk. The harness's free_large_kmalloc/
    #     kfence_free/is_kfence_address + struct detached_freelist are
    #     the config-off reductions/frozen struct (design §3.14 §3).
    ("build_detached_freelist",
     "int build_detached_freelist(struct kmem_cache *s, size_t size,",
     0, SLUB_C, 0),
    ("__kmem_cache_free_bulk",
     "static void __kmem_cache_free_bulk(struct kmem_cache *s, size_t size, void **p)",
     0, SLUB_C, 1),
    ("get_barn",
     "static inline struct node_barn *get_barn(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("barn_get_empty_sheaf",
     "barn_get_empty_sheaf(struct node_barn *barn,",
     0, SLUB_C, 0),
    ("barn_put_empty_sheaf",
     "static void barn_put_empty_sheaf(struct node_barn *barn, struct slab_sheaf *sheaf)",
     0, SLUB_C, 0),
    ("barn_put_full_sheaf",
     "static void barn_put_full_sheaf(struct node_barn *barn, struct slab_sheaf *sheaf)",
     0, SLUB_C, 0),
    ("barn_replace_empty_sheaf",
     "barn_replace_empty_sheaf(struct node_barn *barn, struct slab_sheaf *empty,",
     1, SLUB_C, 0),
    ("barn_replace_full_sheaf",
     "barn_replace_full_sheaf(struct node_barn *barn, struct slab_sheaf *full,",
     1, SLUB_C, 0),
    ("get_partial_node_bulk",
     "get_partial_node_bulk(struct kmem_cache *s,",
     0, SLUB_C, 0),
    ("get_from_partial_node",
     "get_from_partial_node(struct kmem_cache *s,",
     0, SLUB_C, 0),
    ("get_from_any_partial",
     "get_from_any_partial(struct kmem_cache *s, gfp_t gfp_flags,",
     0, SLUB_C, 0),
    ("get_from_partial",
     "get_from_partial(struct kmem_cache *s, int node, gfp_t flags,",
     0, SLUB_C, 0),
    ("refill_sheaf",
     "static int refill_sheaf(struct kmem_cache *s, struct slab_sheaf *sheaf,",
     0, SLUB_C, 0),
    ("sheaf_flush_unused",
     "static void sheaf_flush_unused(struct kmem_cache *s, struct slab_sheaf *sheaf)",
     0, SLUB_C, 0),
    # --- the RCU deferred-sheaf family + the CPU-hotplug teardown
    #     family (offline — register row "offline": slub_cpu_dead +
    #     __pcs_flush_all_cpu). Dependency order: __rcu_free_sheaf_
    #     prepare → rcu_free_sheaf_nobarn (call_rcu's callback — the
    #     harness FIFO NEVER runs callbacks: no advance op, the
    #     recorded dead callback body) → __pcs_flush_all_cpu
    #     (sheaf_flush_unused/free_empty_sheaf — above) →
    #     slub_cpu_dead (__pcs_flush_all_cpu — above; the harness
    #     cpuhp_setup_state_nocalls stub CAPTURES the teardown fn and
    #     the D record invokes it).
    ("__rcu_free_sheaf_prepare",
     "static bool __rcu_free_sheaf_prepare(struct kmem_cache *s,",
     0, SLUB_C, 0),
    ("rcu_free_sheaf_nobarn",
     "static void rcu_free_sheaf_nobarn(struct rcu_head *head)",
     0, SLUB_C, 0),
    ("__pcs_flush_all_cpu",
     "static void __pcs_flush_all_cpu(struct kmem_cache *s, unsigned int cpu)",
     0, SLUB_C, 0),
    ("slub_cpu_dead",
     "static int slub_cpu_dead(unsigned int cpu)",
     0, SLUB_C, 0),
    ("__refill_objects_node",
     "__refill_objects_node(struct kmem_cache *s, void **p, gfp_t gfp, unsigned int min,",
     1, SLUB_C, 0),
    # __refill_objects_any: the NUMA variant (:7435) is hit 0; the
    # #else stub (:7486) is hit 1. CONFIG_NUMA=y → the NUMA variant.
    ("__refill_objects_any",
     "__refill_objects_any(struct kmem_cache *s, void **p, gfp_t gfp, unsigned int min,",
     1, SLUB_C, 0),
    # refill_objects: the prototype (:2874) is hit 0; the definition
    # (:7494) is hit 1.
    ("refill_objects",
     "refill_objects(struct kmem_cache *s, void **p, gfp_t gfp, unsigned int min,",
     1, SLUB_C, 1),
    ("__pcs_replace_empty_main",
     "__pcs_replace_empty_main(struct kmem_cache *s, struct slub_percpu_sheaves *pcs,",
     1, SLUB_C, 0),
    ("alloc_from_pcs",
     "void *alloc_from_pcs(struct kmem_cache *s, gfp_t gfp, unsigned int alloc_flags, int node)",
     0, SLUB_C, 0),
    # M-B.13f.4a — the BULK alloc family (design §3.16): alloc_from_pcs_
    # bulk after alloc_from_pcs (the barn exchange deps: get_barn/
    # barn_replace_empty_sheaf — above); __kmem_cache_alloc_bulk after
    # ___slab_alloc (refill_objects/maybe_wipe_obj_freeptr/
    # __kmem_cache_free_bulk — above); kmem_cache_alloc_bulk_noprof
    # after kmem_cache_alloc_node_noprof (the slab_pre/post hooks —
    # above). The __kmem_cache_alloc_bulk anchor matches the forward
    # declaration slub.c:5182 too — occurrence 1 = the definition :7530.
    ("alloc_from_pcs_bulk",
     "unsigned int alloc_from_pcs_bulk(struct kmem_cache *s, size_t size, void **p)",
     0, SLUB_C, 0),
    ("apply_strict_numa_policy",
     "apply_strict_numa_policy(int node)",
     0, SLUB_C, 0),
    ("slab_pre_alloc_hook",
     "struct kmem_cache *slab_pre_alloc_hook(struct kmem_cache *s, gfp_t flags)",
     0, SLUB_C, 0),
    ("slab_post_alloc_hook",
     "bool slab_post_alloc_hook(struct kmem_cache *s, gfp_t flags, size_t size,",
     0, SLUB_C, 0),
    ("___slab_alloc",
     "static void *___slab_alloc(struct kmem_cache *s, gfp_t gfpflags, int node,",
     0, SLUB_C, 0),
    ("__kmem_cache_alloc_bulk",
     "static bool __kmem_cache_alloc_bulk(struct kmem_cache *s, gfp_t flags,",
     0, SLUB_C, 1),
    ("slab_alloc_node",
     "void *slab_alloc_node(struct kmem_cache *s,",
     0, SLUB_C, 0),
    ("kmem_cache_alloc_noprof",
     "void *kmem_cache_alloc_noprof(struct kmem_cache *s, gfp_t gfpflags)",
     0, SLUB_C, 0),
    ("kmem_cache_alloc_node_noprof",
     "void *kmem_cache_alloc_node_noprof(struct kmem_cache *s, gfp_t gfpflags, int node)",
     0, SLUB_C, 0),
    ("kmem_cache_alloc_bulk_noprof",
     "bool kmem_cache_alloc_bulk_noprof(struct kmem_cache *s, gfp_t flags,",
     0, SLUB_C, 0),
    ("__kmalloc_cache_node_noprof",
     "void *__kmalloc_cache_node_noprof(struct kmem_cache *s, gfp_t gfpflags,",
     0, SLUB_C, 0),
    ("__do_kmalloc_node",
     "void *__do_kmalloc_node(kmem_buckets *b, gfp_t flags, int node,",
     0, SLUB_C, 0),
    ("__kmalloc_node_noprof",
     "void *__kmalloc_node_noprof(DECL_KMALLOC_PARAMS(size, b, token), gfp_t flags, int node)",
     0, SLUB_C, 0),
    ("__kmalloc_flags_noprof",
     "void *__kmalloc_flags_noprof(DECL_TOKEN_PARAMS(size, token), gfp_t flags,",
     0, SLUB_C, 0),
    # --- the free-wrapper family (d.2 — the A/F object-flow surface;
    #     dependency order: the flush family (calls __kmem_cache_free_
    #     bulk, placed above), the pcs install/replace family (the
    #     free_to_pcs slow path), free_to_pcs (the fast path),
    #     can_free_to_pcs, slab_free (the dispatcher), kmem_cache_free
    #     (the entry), kfree (the generic entry). The bulk-free
    #     family (kmem_cache_free_bulk/free_to_pcs_bulk/slab_free_
    #     bulk) extends this when the corpus uses count > 1 frees.
    ("__sheaf_flush_main_batch",
     "static unsigned int __sheaf_flush_main_batch(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("sheaf_flush_main",
     "static void sheaf_flush_main(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("sheaf_try_flush_main",
     "static bool sheaf_try_flush_main(struct kmem_cache *s)",
     0, SLUB_C, 0),
    # --- M-B.38 (flush row recheck): the shrink/flush family (design
    #     flush-recheck.md §3/§6 — the s/r/o ops). Dependency order:
    #     pcs_flush_all (the sheaf_flush_main/free_empty_sheaf above +
    #     the harness call_rcu) → has_pcs_used → flush_cpu_sheaves
    #     (pcs_flush_all) → flush_all_cpus_locked (flush_cpu_sheaves;
    #     the harness FLATTENED queue_work_on/flush_work + the
    #     online-cpu mask + the slub_flush per-cpu array) → flush_all →
    #     flush_rcu_sheaf → flush_rcu_sheaves_on_cache →
    #     deferred_work_barrier (the harness irq_work_sync over the
    #     frozen deferred_percpu_work array) → flush_all_rcu_sheaves
    #     (deferred_work_barrier + the harness rcu_barrier stub) →
    #     node_nr_slabs (occurrence 0: SLUB_DEBUG=y the ACTIVE body
    #     :1706 — the #else zero-stub :2066 does NOT compile, the same
    #     rule as inc/dec_slabs_node above) → barn_shrink
    #     (sheaf_flush_unused/free_empty_sheaf above) →
    #     __kmem_cache_do_shrink (barn_shrink + node_nr_slabs +
    #     clear_node_partial_state/dec_slabs_node/free_slab above) →
    #     __kmem_cache_shrink (flush_all + __kmem_cache_do_shrink) →
    #     slab_mem_going_offline_callback (flush_all_cpus_locked +
    #     __kmem_cache_do_shrink).
    ("pcs_flush_all",
     "static void pcs_flush_all(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("has_pcs_used",
     "static bool has_pcs_used(int cpu, struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("flush_cpu_sheaves",
     "static void flush_cpu_sheaves(struct work_struct *w)",
     0, SLUB_C, 0),
    ("flush_all_cpus_locked",
     "static void flush_all_cpus_locked(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("flush_all",
     "static void flush_all(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("flush_rcu_sheaf",
     "static void flush_rcu_sheaf(struct work_struct *w)",
     0, SLUB_C, 0),
    ("flush_rcu_sheaves_on_cache",
     "void flush_rcu_sheaves_on_cache(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("deferred_work_barrier",
     "void deferred_work_barrier(void)",
     0, SLUB_C, 0),
    ("flush_all_rcu_sheaves",
     "void flush_all_rcu_sheaves(void)",
     0, SLUB_C, 0),
    ("node_nr_slabs",
     "static inline unsigned long node_nr_slabs(struct kmem_cache_node *n)",
     0, SLUB_C, 0),
    ("barn_shrink",
     "static void barn_shrink(struct kmem_cache *s, struct node_barn *barn)",
     0, SLUB_C, 0),
    ("__kmem_cache_do_shrink",
     "static int __kmem_cache_do_shrink(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("__kmem_cache_shrink",
     "int __kmem_cache_shrink(struct kmem_cache *s)",
     0, SLUB_C, 0),
    ("slab_mem_going_offline_callback",
     "static int slab_mem_going_offline_callback(void)",
     0, SLUB_C, 0),
    ("__pcs_install_empty_sheaf",
     "static void __pcs_install_empty_sheaf(struct kmem_cache *s,",
     0, SLUB_C, 0),
    ("__pcs_replace_full_main",
     "__pcs_replace_full_main(struct kmem_cache *s, struct slub_percpu_sheaves *pcs,",
     1, SLUB_C, 0),
    ("free_to_pcs",
     "bool free_to_pcs(struct kmem_cache *s, void *object, bool allow_spin)",
     0, SLUB_C, 0),
    ("can_free_to_pcs",
     "static __always_inline bool can_free_to_pcs(struct slab *slab)",
     0, SLUB_C, 0),
    # --- the BULK free family (M-B.13f.4a — design §3.16). Dependency
    #     order: slab_free_freelist_hook (get/set_freepointer + the
    #     harness slab_free_hook/slab_want_init_on_free) → slab_free_bulk
    #     (__slab_free — above) → __free_to_pcs_batch (get_barn/
    #     barn_get_empty_sheaf/barn_replace_full_sheaf — above) →
    #     free_to_pcs_bulk (can_free_to_pcs — above; __kmem_cache_free_
    #     bulk + virt_to_slab — above/harness) → kmem_cache_free_bulk
    #     (build_detached_freelist — above; cache_has_sheaves — harness).
    ("slab_free_freelist_hook",
     "bool slab_free_freelist_hook(struct kmem_cache *s, void **head, void **tail,",
     0, SLUB_C, 0),
    ("slab_free_bulk",
     "void slab_free_bulk(struct kmem_cache *s, struct slab *slab, void *head,",
     0, SLUB_C, 0),
    ("__free_to_pcs_batch",
     "static unsigned int __free_to_pcs_batch(struct kmem_cache *s, size_t size, void **p)",
     0, SLUB_C, 0),
    ("free_to_pcs_bulk",
     "static void free_to_pcs_bulk(struct kmem_cache *s, size_t size, void **p)",
     0, SLUB_C, 0),
    ("kmem_cache_free_bulk",
     "void kmem_cache_free_bulk(struct kmem_cache *s, size_t size, void **p)",
     0, SLUB_C, 0),
    ("slab_free",
     "void slab_free(struct kmem_cache *s, struct slab *slab, void *object,",
     0, SLUB_C, 0),
    ("kmem_cache_free",
     "void kmem_cache_free(struct kmem_cache *s, void *x)",
     0, SLUB_C, 0),
    ("kfree",
     "void kfree(const void *object)",
     0, SLUB_C, 0),
    # --- M-B.37 irq row (docs/design/irq-recheck.md): the
    #     deferred_percpu_work family + the __kfree_rcu_sheaf NOLOCK
    #     family. The kfree_nolock extraction REPLACES the harness's
    #     M-B.13-era dead-branch stub (the corpus now grows J/W/Y/M
    #     ops reaching the legs). Dependency order: rcu_free_sheaf
    #     (needs __rcu_free_sheaf_prepare/get_barn_node/barn_put_*
    #     above) → __kfree_rcu_sheaf (needs rcu_free_sheaf at the
    #     call_rcu/llist fork + barn_get_empty_sheaf/
    #     alloc_empty_sheaf above + the harness's __free_empty_sheaf)
    #     → defer_free → deferred_percpu_work_fn (needs
    #     rcu_free_sheaf + __slab_free above + the harness
    #     llist/irq_work/kvfree-stub environment) → kfree_nolock
    #     (needs defer_free + free_to_pcs + can_free_to_pcs above).
    ("rcu_free_sheaf",
     "static void rcu_free_sheaf(struct rcu_head *head)",
     0, SLUB_C, 0),
    ("__kfree_rcu_sheaf",
     "bool __kfree_rcu_sheaf(struct kmem_cache *s, void *obj,",
     0, SLUB_C, 0),
    ("defer_free",
     "static void defer_free(struct kmem_cache *s, void *head)",
     0, SLUB_C, 0),
    ("deferred_percpu_work_fn",
     "static void deferred_percpu_work_fn(struct irq_work *work)",
     0, SLUB_C, 1),
    ("kfree_nolock",
     "void kfree_nolock(const void *object)",
     0, SLUB_C, 0),
    # --- the size-query family (M-B.13f.4b — design §3.16): slab_ksize
    #     → __ksize → ksize (dependency order; the anchors unique). The
    #     harness's obj_exts_in_object (slab.h:742 verbatim)/
    #     PageLargeKmalloc/large_kmalloc_size (fail-loud — the large
    #     kmalloc dead)/page_size/skip_orig_size_check (≡ no-op)/
    #     kasan_check_byte (≡ true)/kfence_ksize (≡ 0) stubs carry the
    #     config-off/unreachable reductions.
    ("slab_ksize",
     "static inline size_t slab_ksize(struct slab *slab)",
     0, SLUB_C, 0),
    ("__ksize",
     "static size_t __ksize(const void *object)",
     0, SLUB_C, 0),
    ("ksize",
     "size_t ksize(const void *objp)",
     0, SLUB_C, 0),
]

# The IS_ENABLED options the fragments may reference, with the required
# reference-defconfig value (0/1). The harness defines
# IS_ENABLED(option) = _enabled_##option with these constants; the
# assertion below (a) proves every fragment use is in this set and
# (b) pins each value against the reference .config (a drift fails
# loudly — the buddy-free precedent). The fragment-set IS_ENABLED
# uses (full scan, not just the region scan): CONFIG_MEMCG /
# CONFIG_SLAB_BUCKETS / CONFIG_SLAB_OBJ_EXT / CONFIG_SLUB_TINY /
# CONFIG_SLAB_FREELIST_HARDENED (all unset in the reference config →
# 0) + CONFIG_ZONE_DMA (=y → 1) + CONFIG_NUMA (=1) +
# CONFIG_PREEMPT_RT (=0). The #ifdef CONFIG_X branches (SLUB_DEBUG=y
# / FREELIST_RANDOM / SLUB_STATS / NUMA / HAVE_MEMORYLESS_NODES /
# 64BIT / ...) are preprocessor config — the harness's config macros
# (NOT the IS_ENABLED assertion).
ALLOWED_IS_ENABLED = {
    "CONFIG_MEMCG": 0,
    "CONFIG_SLAB_BUCKETS": 0,
    "CONFIG_SLAB_OBJ_EXT": 0,
    "CONFIG_SLUB_TINY": 0,
    "CONFIG_ZONE_DMA": 1,
    "CONFIG_NUMA": 1,		# alloc_from_pcs's node_requested gate
    "CONFIG_PREEMPT_RT": 0,	# __slab_update_freelist's irq-assert gate
    "CONFIG_SLAB_FREELIST_HARDENED": 0,	# kmem_cache_free's debug gate
    "CONFIG_HARDENED_USERCOPY": 0,	# the create-path usercopy gate (unset)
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
