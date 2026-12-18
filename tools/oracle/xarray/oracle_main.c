// SPDX-License-Identifier: GPL-2.0-only
/*
 * M-B.21d xarray mutation-slice oracle harness — the environment model
 * that lets the FROZEN baseline mutation core + wrappers + the 21c RCU
 * enqueue/batch fragments (generate_oracle.py, out/frag_*.h) compile
 * and run on the host, driven by the shared corpus (out/corpus.txt).
 *
 * The determinism model is the 21c one: a CONCRETE op script, a
 * single thread, byte-exact state dumps; the Rust side
 * (rust/lib/xarray/tests/oracle_dump.rs) replays the identical script
 * through the mirror; run.sh diffs the dumps (x8 repeats).
 *
 * ENVIRONMENT MODEL (21c entries copied verbatim from
 * tools/oracle/rcu/oracle_main.c — the SAME rcu_data/rcu_state/
 * rcu_node/qhimark/WARN model so the shared RCU seam is the shared
 * model — plus the xarray entries):
 *  - READ_ONCE/WRITE_ONCE/smp_mb/...: the 21c block.
 *  - kmem_cache_alloc_lru/kmem_cache_free: THE NODE SLAB MODEL — a
 *    static pool of 128 struct xa_node objects, a LIFO free stack
 *    (head pop/push; rebuild orders it for ascending first
 *    allocations), the fail_next countdown + exhaustion returning
 *    NULL (the deterministic ENOMEM knob), and the n_alloc/n_free/
 *    n_fail counters. This is the exact mirror of the Rust
 *    XaNodeCache (rust/lib/xarray/src/lib.rs, the radix_tree_node_cachep
 *    model section); the list_lru argument is ignored on both sides
 *    (no list_lru wiring at this phase). The zeroing invariant: the
 *    rebuild zeroes the pool; the frozen radix_tree_node_rcu_free
 *    zeroes slots/tags before kmem_cache_free (the "must only free
 *    zeroed nodes" rule) — alloc therefore hands out zeroed objects
 *    on both sides.
 *  - xa_lock/xa_unlock + the xas_lock_type/xas_unlock_type spin
 *    legs (through the frozen xa_lock_type/xas_lock_type inlines):
 *    NO-OP spinlock fakes (the single-threaded model; the Rust
 *    mirror documents the same no-op xa_lock). Lock semantics are
 *    the spinlock-slice's, already mirrored separately.
 *  - rcu_dereference/rcu_access_pointer -> READ_ONCE;
 *    rcu_assign_pointer/RCU_INIT_POINTER/rcu_dereference_protected ->
 *    WRITE_ONCE (the barrier-only memory-ordering semantics are the
 *    concurrency slice's; the single-threaded model observes plain
 *    values — the 21c precedent).
 *  - bitops: the XA_MARK_LONGS == 1 (BUILD_BUG_ON asserted)
 *    single-word forms: test_bit/__set_bit/__test_and_set_bit/
 *    __test_and_clear_bit/bitmap_fill/bitmap_empty on one unsigned
 *    long (bit numbering identical to the kernel's little-endian
 *    word order).
 *  - struct list_head/INIT_LIST_HEAD: the two-pointer minimal model
 *    (private_list is never list-linked at this phase; it only needs
 *    to exist for the frozen struct xa_node + radix_tree_node_rcu_free).
 *  - GFP: gfp_t = unsigned int + the FROZEN __GFP_/GFP_ flag lines and
 *    the frozen gfpflags_allow_blocking (the xas_alloc GFP_NOWAIT /
 *    __xas_nomem blocking legs).
 *  - CONFIG_XARRAY_MULTI is -D defined =1 (the pinned config's =y):
 *    the frozen xas_size/xas_max multi legs compile IN.
 *  - CONFIG_BASE_SMALL/LOCKDEP/KASAN_HW_TAGS are UNSET (pinned): the
 *    frozen gfp enum compiles WITHOUT the conditional members (the
 *    bit layout is config-pinned — asserted) and XA_CHUNK_SHIFT = 6.
 *  - the GP-machinery seam (design rcu-callback-slice.md §3): the
 *    same stub counters as 21c (must stay 0 except the scripted
 *    legs), plus the SCRIPTED GP STEP below — the baseline-order
 *    advance/accelerate/extract/invoke sequence over the FROZEN
 *    rcu_segcblist functions + the frozen get_state_synchronize_rcu_
 *    full-style snapshot (rcu_seq_snap of the scripted clock into
 *    rcu_state.gp_seq + g_rnp.gp_seq; the tree.c:3497-3501 note's
 *    rcu_state-vs-root-rnp distinction collapsed at this phase —
 *    recorded) + the rcu_do_batch invoke/insert/add_len tail
 *    (tree.c:2638-2692, unlimited drain). The Rust side is
 *    xarray::xa_gp_step — the identical sequence.
 */

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdbool.h>
#include <errno.h>
#include <limits.h>
#include <stddef.h>

/* ---- the shared environment model (the 21c block) ---- */

typedef long long ll_t; /* printf casts only */
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef unsigned long u64; /* the kernel's long = the host's long */
typedef unsigned int uint;
typedef unsigned int gfp_t; /* gfp_types.h (the plain-unsigned model) */

#define MAX_ERRNO 4095 /* include/linux/err.h (xa_is_err/xa_err) */

#define __kernel
#define __force
#define __bitwise
#define __rcu
#define __user
#define __percpu
#define __must_check
#define __must_hold(x)
#define __aligned(x)
#ifndef __always_inline
#define __always_inline inline
#endif
#define __weak

#define WRITE_ONCE(x, val)                                                   \
	({ *(volatile __typeof__(x) *)&(x) = (val); })
#define READ_ONCE(x)                                                         \
	({                                                                     \
		const volatile __typeof__(x) *__p = &(x);                      \
		*__p;                                                          \
	})
#define smp_mb() __atomic_thread_fence(__ATOMIC_SEQ_CST)
#define smp_rmb() __atomic_thread_fence(__ATOMIC_ACQUIRE)
#define smp_wmb() __atomic_thread_fence(__ATOMIC_RELEASE)
#define likely(x) __builtin_expect(!!(x), 1)
#define unlikely(x) __builtin_expect(!!(x), 0)
#define barrier() __atomic_thread_fence(__ATOMIC_ACQUIRE)
#define typecheck(a, b) 1
#define ULONG_CMP_LT(a, b) ((long)((a) - (b)) < 0)
#define ULONG_CMP_GE(a, b) ((long)((a) - (b)) >= 0)
/* IS_ENABLED: the frozen include/linux/kconfig.h config_enabled
 * scheme verbatim (host-tools provenance): cfg pre-expands at the
 * outer level; the inner paste classifies the expansion (1 -> 1, any
 * other token soup -> 0), always yielding a literal 0/1 constant.
 * The values come from -D (CONFIG_XARRAY_MULTI=1) or are absent
 * (BASE_SMALL/RCU_NOCB_CPU/... unset); generate_oracle.py pins every
 * config consulted here against the reference .config. */
#define IS_ENABLED(cfg) config_enabled(cfg)
#define config_enabled(cfg) _config_enabled(cfg)
#define _config_enabled(value) __config_enabled(__ARG_PLACEHOLDER_##value)
#define __ARG_PLACEHOLDER_1 0,
#define __config_enabled(arg1_or_junk) ___config_enabled(arg1_or_junk 1, 0)
#define ___config_enabled(__ignored, val, ...) val
#define TPS(x) x
#define EXPORT_SYMBOL(x)
#define EXPORT_SYMBOL_GPL(x)
#define EXPORT_SYMBOL_NS_GPL(x, y)
#define __stringify_1(x) #x
#define container_of(ptr, type, member)                                      \
	((type *)((char *)(ptr)-offsetof(type, member)))

#define BIT(n) (1UL << (n))
#define BITS_PER_LONG 64
#define BITS_TO_LONGS(n) (((n) + BITS_PER_LONG - 1) / BITS_PER_LONG)
#define ARRAY_SIZE(a) (sizeof(a) / sizeof((a)[0]))
#define BUILD_BUG_ON(c)                                                      \
	do {                                                                   \
		struct __bbc {                                                 \
			int x[(c) ? -1 : 1];                                   \
		};                                                             \
		(void)sizeof(struct __bbc);                                    \
	} while (0)

static int g_warn_count; /* WARN_ON_ONCE sites warned (per-site ONCE) */
#define WARN_ON_ONCE(cond)                                                   \
	({                                                                     \
		static bool __warned_once;                                     \
		int __c = !!(cond);                                            \
		if (__c && !__warned_once) {                                   \
			__warned_once = true;                                  \
			g_warn_count++;                                        \
		}                                                              \
		__c;                                                           \
	})

#define RCU_LOCKDEP_WARN(cond, name)                                         \
	do {                                                                   \
	} while (0)
/* WARN_ON (xarray.h's xa_mk_value leg): the plain-count model (the
 * ONCE semantics differ, but the WARN site is unreachable in this op
 * grammar — the dumps would diverge if it ever fired). */
#define WARN_ON(cond)                                                        \
	({                                                                     \
		int __c = !!(cond);                                            \
		if (__c)                                                       \
			g_warn_count++;                                        \
		__c;                                                           \
	})
#define min(a, b) ((a) < (b) ? (a) : (b))
#define max(a, b) ((a) > (b) ? (a) : (b))
#define min_t(type, a, b) ((type)min((type)(a), (type)(b)))
#define max_t(type, a, b) ((type)max((type)(a), (type)(b)))
#define might_alloc(gfp)                                                     \
	do {                                                                   \
		(void)(gfp);                                                   \
	} while (0)
#define preempt_disable()                                                    \
	do {                                                                   \
	} while (0)
#define preempt_enable()                                                     \
	do {                                                                   \
	} while (0)
#define smp_load_acquire(p)                                                  \
	({                                                                     \
		__typeof__(*(p)) __v = *(volatile __typeof__(*(p)) *)(p);      \
		__atomic_thread_fence(__ATOMIC_ACQUIRE);                       \
		__v;                                                           \
	})
#define RCU_NOCB_LOCKDEP_WARN(cond, name)                                    \
	do {                                                                   \
	} while (0)
#define raw_spin_lock_rcu_node(rnp)                                          \
	do {                                                                   \
		(void)(rnp);                                                   \
	} while (0)
#define raw_spin_unlock_rcu_node(rnp)                                        \
	do {                                                                   \
		(void)(rnp);                                                   \
	} while (0)
#define raw_lockdep_assert_held_rcu_node(rnp) ((void)0)
#define lockdep_assert_cpus_held() ((void)0)
#define pr_err(...)                                                          \
	do {                                                                   \
	} while (0)
static inline void mem_dump_obj(void *obj) { (void)obj; }
#define kasan_record_aux_stack(x)                                            \
	do {                                                                   \
		(void)(x);                                                     \
	} while (0)
#define trace_rcu_callback(...) ((void)0)
#define trace_rcu_segcb_stats(...) ((void)0)
#define trace_rcu_grace_period(...) ((void)0)

typedef struct { int counter; } atomic_t;
#define atomic_inc_return(a) (++(a)->counter)

/* ---- the single-threaded no-op locking/RCU-read models ---- */

typedef struct { int s; } spinlock_t;
#define spin_lock_init(l)                                                    \
	do {                                                                   \
		(void)(l);                                                     \
	} while (0)
#define spin_lock(l)                                                         \
	do {                                                                   \
		(void)(l);                                                     \
	} while (0)
#define spin_unlock(l)                                                       \
	do {                                                                   \
		(void)(l);                                                     \
	} while (0)
#define spin_lock_irq(l)                                                     \
	do {                                                                   \
		(void)(l);                                                     \
	} while (0)
#define spin_unlock_irq(l)                                                   \
	do {                                                                   \
		(void)(l);                                                     \
	} while (0)
#define spin_lock_bh(l)                                                      \
	do {                                                                   \
		(void)(l);                                                     \
	} while (0)
#define spin_unlock_bh(l)                                                    \
	do {                                                                   \
		(void)(l);                                                     \
	} while (0)
#define spin_lock_irqsave(l, f)                                              \
	do {                                                                   \
		(void)(l);                                                     \
		(f) = 0;                                                       \
	} while (0)
#define spin_unlock_irqrestore(l, f)                                         \
	do {                                                                   \
		(void)(l);                                                     \
		(void)(f);                                                     \
	} while (0)
#define rcu_read_lock()                                                      \
	do {                                                                   \
	} while (0)
#define rcu_read_unlock()                                                    \
	do {                                                                   \
	} while (0)
#define rcu_dereference(p) READ_ONCE(p)
#define rcu_dereference_check(p, c) READ_ONCE(p)
#define rcu_dereference_raw(p) READ_ONCE(p)
#define rcu_dereference_protected(p, c) READ_ONCE(p)
#define lockdep_is_held(l) (0)
#define rcu_access_pointer(p) READ_ONCE(p)
#define RCU_INIT_POINTER(p, v)                                               \
	do {                                                                   \
		WRITE_ONCE(p, v);                                              \
	} while (0)
#define rcu_assign_pointer(p, v)                                             \
	do {                                                                   \
		WRITE_ONCE(p, v);                                              \
	} while (0)

/* ---- the single-word bitops (XA_MARK_LONGS == 1, asserted below) ---- */

static inline bool test_bit(unsigned b, const unsigned long *w)
{
	return !!((*w >> b) & 1UL);
}
static inline void __set_bit(unsigned b, unsigned long *w)
{
	*w |= 1UL << b;
}
static inline void __clear_bit(unsigned b, unsigned long *w)
{
	*w &= ~(1UL << b);
}
static inline bool __test_and_set_bit(unsigned b, unsigned long *w)
{
	unsigned long m = 1UL << b, o = *w;
	*w = o | m;
	return !!(o & m);
}
static inline bool __test_and_clear_bit(unsigned b, unsigned long *w)
{
	unsigned long m = 1UL << b, o = *w;
	*w = o & ~m;
	return !!(o & m);
}
static inline void bitmap_fill(unsigned long *w, unsigned int nbits)
{
	(void)nbits;
	*w = ~0UL;
}
static inline void bitmap_clear(unsigned long *w, unsigned int start,
				unsigned int len)
{
	for (unsigned int i = 0; i < len && start + i < BITS_PER_LONG; i++)
		*w &= ~(1UL << (start + i));
}
static inline unsigned long find_next_bit(const unsigned long *w,
					  unsigned long nbits,
					  unsigned long offset)
{
	/* single-word model (XARRAY mark longs == 1 — asserted) */
	for (; offset < nbits; offset++)
		if ((*w >> offset) & 1UL)
			return offset;
	return nbits;
}
static inline unsigned long __ffs(unsigned long x)
{
	return (unsigned long)__builtin_ctzl(x);
}
static inline unsigned long hweight64(u64 x)
{
	return (unsigned long)__builtin_popcountll(x);
}
static inline bool bitmap_empty(const unsigned long *w, unsigned int nbits)
{
	(void)nbits;
	return *w == 0;
}

/* ---- the list_head model (private_list: never linked at this phase) */
struct list_head { struct list_head *next, *prev; };
static inline void INIT_LIST_HEAD(struct list_head *h)
{
	h->next = h;
	h->prev = h;
}

/* ---- the slab-cache model globals (declared early; the pool needs
 * struct xa_node, so the pool array + alloc bodies come after the
 * xarray.h fragment) ---- */

struct kmem_cache { int s; };
static struct kmem_cache g_xa_cachep;
#define radix_tree_node_cachep (&g_xa_cachep)
struct list_lru; /* forward (xas->xa_lru; the model ignores it) */

/* ---- the frozen fragments: the 21c RCU seam (same list, same
 * anchors — the shared-model citation is the header) ---- */

#include "frag_callback_head.h"
#include "frag_rcu_gp_seq.h"
#include "frag_seq_consts.h"
#include "frag_get_state_consts.h"
#include "frag_seq_gp.h"
#include "frag_rcu_seq_ctr.h"
#include "frag_rcu_seq_state.h"
#include "frag_rcu_seq_current.h"
#include "frag_rcu_seq_done_exact.h"
#include "frag_rcu_seq_snap.h"
#include "frag_debug_rcu_head_queue.h"
#include "frag_rcu_async_should_hurry_off.h"

#include "frag_segcbl_consts.h"
#include "frag_rcu_cblist_struct.h"
#include "frag_rcu_cblist_init_macro.h"
#include "frag_segcblist_struct.h"
#include "frag_segcblist_flags.h"

/* ---- the 21c rcu environment (verbatim the 21c model) ---- */

static bool g_caller_irqs;
#define local_irq_save(f)                                                    \
	do {                                                                   \
		(f) = g_caller_irqs;                                           \
	} while (0)
#define local_irq_restore(f)                                                 \
	do {                                                                   \
		(void)(f);                                                     \
	} while (0)
#define irqs_disabled_flags(f) (!!(f))
#define cpu_is_offline(c) (false)
#define smp_processor_id() (0)
static inline bool rcu_is_watching(void) { return true; }
static inline bool preemptible(void) { return false; }
static inline bool lockdep_is_cpus_held(void) { return false; }
#define this_cpu_ptr(p) (&g_rcu_data)
#define enable_rcu_lazy false

#define DEFAULT_RCU_QHIMARK 10000
#define DEFAULT_MAX_RCU_BLIMIT 10000
static long qhimark = DEFAULT_RCU_QHIMARK;
static long qovld_calc;

#define RCU_SCHEDULER_INACTIVE 0
static int rcu_scheduler_active = RCU_SCHEDULER_INACTIVE;

struct rcu_node {
	unsigned long gp_seq;
	unsigned long cbovldmask;
};
static struct rcu_node g_rnp;
#define rcu_get_root() (&g_rnp)

static struct rcu_state_env {
	unsigned long gp_seq;
	unsigned long expedited_sequence;
	unsigned long n_force_qs;
} rcu_state;

struct rcu_data {
	struct rcu_segcblist cblist;
	struct rcu_node *mynode;
	unsigned long grpmask;
	long qlen_last_fqs_check;
	unsigned long n_force_qs_snap;
	long blimit;
};
static struct rcu_data g_rcu_data;

static int g_note_gp, g_accel_unlocked, g_fqs, g_invoke_core, g_nocb;
static void note_gp_changes(struct rcu_data *rdp) { (void)rdp; g_note_gp++; }
static void invoke_rcu_core(void) { g_invoke_core++; }
static void rcu_accelerate_cbs_unlocked(struct rcu_node *rnp,
					struct rcu_data *rdp)
{
	(void)rnp; (void)rdp; g_accel_unlocked++;
}
static void rcu_force_quiescent_state(void) { g_fqs++; }
static void call_rcu_nocb(struct rcu_data *rdp, struct rcu_head *head,
			  unsigned long flags, bool lazy)
{
	(void)rdp; (void)head; (void)flags; (void)lazy; g_nocb++;
}
static void rcu_leak_callback(struct rcu_head *head) { (void)head; }

bool poll_state_synchronize_rcu_full(struct rcu_gp_seq *gsp);

#include "frag_kern_segcbl_h.h"
#include "frag_kern_segcbl_c.h"
#include "frag_rcu_gp_in_progress.h"
#include "frag_poll_unordered.h"
#include "frag_poll_full.h"
#include "frag_rcu_rdp_is_offloaded.h"
#include "frag_check_cb_ovld_locked.h"
#include "frag_check_cb_ovld.h"
#include "frag_rcutree_enqueue.h"
#include "frag_call_rcu_core.h"
#include "frag_call_rcu_common.h"
#include "frag_call_rcu.h"

/* ---- the frozen gfp arithmetic ---- */

#include "frag_gfp_enum.h"
#include "frag_gfp_bits.h"
#include "frag_gfp_defs.h"
#include "frag_gfp_bits_shift.h"
#include "frag_gfp_kernel.h"
#include "frag_gfp_nowait.h"
#include "frag_gfp_allow_blocking.h"

/* ---- the frozen xarray layout + helpers ---- */

#include "frag_xarray_h.h"

static void env_asserts(void)
{
	BUILD_BUG_ON(XA_CHUNK_SHIFT != 6);   /* BASE_SMALL unset */
	BUILD_BUG_ON(XA_MARK_LONGS != 1);    /* single-word mark fakes */
}

/* ---- the node slab model (needs struct xa_node): the exact mirror
 * of the Rust XaNodeCache (pool LIFO, fail knob, counters) ---- */

#define XA_POOL 128
static struct xa_node g_xa_pool[XA_POOL];
static int g_cap;
static int g_free_stack[XA_POOL];
static int g_nfree;
static int g_fail_next;
static unsigned long long g_n_alloc, g_n_free, g_n_fail;

static void cache_rebuild(int cap)
{
	if (cap > XA_POOL)
		cap = XA_POOL;
	memset(g_xa_pool, 0, sizeof(g_xa_pool));
	g_cap = cap;
	g_nfree = cap;
	for (int i = 0; i < cap; i++)
		g_free_stack[i] = cap - 1 - i; /* head = id 0 first */
	g_fail_next = 0;
	g_n_alloc = g_n_free = g_n_fail = 0;
}

static void *kmem_cache_alloc_lru(struct kmem_cache *c, struct list_lru *l,
				  gfp_t gfp)
{
	(void)c; (void)l; (void)gfp;
	if (g_fail_next > 0) {
		g_fail_next--;
		g_n_fail++;
		return NULL;
	}
	if (g_nfree == 0) {
		g_n_fail++;
		return NULL;
	}
	g_nfree--;
	g_n_alloc++;
	return &g_xa_pool[g_free_stack[g_nfree]];
}

static void kmem_cache_free(struct kmem_cache *c, void *p)
{
	int id = (int)((struct xa_node *)p - g_xa_pool);
	(void)c;
	g_free_stack[g_nfree++] = id;
	g_n_free++;
}

/* ---- the frozen rcu_free leg + the mutation core + wrappers ---- */

#include "frag_rt_node_alias.h"
#include "frag_rt_node_rcu_free.h"
#include "frag_xa_core.h"
#include "frag_xa_wrappers.h"
#include "frag_xa_cmpxchg_insert.h"

/* ---- the scripted GP step (the xa_gp_step mirror; header cites) ---- */

static unsigned long g_gp_seq;

static long long gp_step(void)
{
	struct rcu_gp_seq gs;
	struct rcu_cblist rcl = RCU_CBLIST_INITIALIZER(rcl);
	struct rcu_head *rhp;
	long long count = 0;

	g_gp_seq += RCU_SEQ_GP;
	g_rnp.gp_seq = g_gp_seq;       /* the scripted clock feeds the
					* frozen poll (root rnp) */
	rcu_state.gp_seq = g_gp_seq;   /* and the frozen snap */
	rcu_segcblist_advance(&g_rcu_data.cblist);
	gs.norm = rcu_seq_snap(&rcu_state.gp_seq);
	gs.exp = rcu_seq_snap(&rcu_state.expedited_sequence);
	rcu_segcblist_accelerate(&g_rcu_data.cblist, &gs);
	rcu_segcblist_extract_done_cbs(&g_rcu_data.cblist, &rcl);
	while ((rhp = rcu_cblist_dequeue(&rcl))) {
		rcu_callback_t f = rhp->func;

		rhp->func = (rcu_callback_t)0UL; /* tree.c:2655 */
		f(rhp);
		count++;
	}
	rcu_segcblist_insert_done_cbs(&g_rcu_data.cblist, &rcl);
	rcu_segcblist_add_len(&g_rcu_data.cblist, -count);
	return count;
}

/* ---- the array under test + the dump emitter ---- */

static struct xarray g_xa;

/* Pool identity: a node ENTRY (xa_mk_node: addr|2) or a PLAIN node
 * pointer (the parent field — node->parent is a plain struct xa_node
 * *, xarray.c:396) both map to the stable pool id; -1 for anything
 * outside the pool. */
static int node_id(const void *entry)
{
	const char *p = xa_is_node(entry) ? (const char *)xa_to_node(entry)
					  : (const char *)entry;

	if (p < (const char *)g_xa_pool ||
	    p >= (const char *)(g_xa_pool + XA_POOL))
		return -1;
	return (int)(((const struct xa_node *)p - g_xa_pool));
}

/* The shared entry encoding (the Rust side prints the same tokens):
 * "." null | "V<v>" value | "Z" zero | "R" retry | "S<off>" sibling |
 * "N<id>" node (entry OR plain parent pointer) | "I<v>" other
 * internal | "0x.." raw pointer. The order is the shared contract. */
static char g_tok[32];

static const char *entry_tok(const void *e)
{
	int id;

	if (!e)
		return ".";
	if (xa_is_value(e)) {
		snprintf(g_tok, sizeof(g_tok), "V%lu", xa_to_value(e));
		return g_tok;
	}
	if (xa_is_zero(e))
		return "Z";
	if (xa_is_retry(e))
		return "R";
	if (xa_is_sibling(e)) {
		snprintf(g_tok, sizeof(g_tok), "S%lu",
			 (unsigned long)xa_to_sibling(e));
		return g_tok;
	}
	id = node_id(e);
	if (id >= 0) {
		snprintf(g_tok, sizeof(g_tok), "N%d", id);
		return g_tok;
	}
	if (xa_is_internal(e)) {
		snprintf(g_tok, sizeof(g_tok), "I%lu", xa_to_internal(e));
		return g_tok;
	}
	snprintf(g_tok, sizeof(g_tok), "0x%lx", (unsigned long)e);
	return g_tok;
}

static void print_entry(const void *e)
{
	printf(" %s", entry_tok(e));
}

static void dump_node(const struct xa_node *node)
{
	printf(" T %d %u %u %u %u", node_id(node), node->shift,
	       node->count, node->nr_values, node->offset);
	print_entry(node->parent);
	printf(" %lx %lx %lx", node->tags[0][0], node->tags[1][0],
	       node->tags[2][0]);
	for (int i = 0; i < XA_CHUNK_SIZE; i++)
		print_entry(xa_entry(NULL, node, i));
	printf("\n");
	for (int i = 0; i < XA_CHUNK_SIZE; i++) {
		void *e = xa_entry(NULL, node, i);

		if (xa_is_node(e))
			dump_node(xa_to_node(e));
	}
}

static void dump_state(int i, const char *op, long long ret, int ret_entry)
{
	struct rcu_segcblist *s = &g_rcu_data.cblist;

	printf("O %d %s ret", i, op);
	if (ret_entry)
		printf(" %s", entry_tok((void *)(unsigned long)ret));
	else
		printf(" %llx", (unsigned long long)ret);
	printf(" head");
	printf(" %s", entry_tok(g_xa.xa_head));
	printf(" flags %lx c %llu %llu %llu %d %d r %lld %lx %lx %lx w %d\n",
	       (unsigned long)g_xa.xa_flags, g_n_alloc, g_n_free, g_n_fail,
	       g_fail_next, g_nfree, (long long)rcu_segcblist_n_cbs(s),
	       (unsigned long)g_gp_seq,
	       (unsigned long)s->gp_seq[1].norm,
	       (unsigned long)s->gp_seq[2].norm, g_warn_count);
	if (xa_is_node(g_xa.xa_head))
		dump_node(xa_to_node(g_xa.xa_head));
	printf(" K");
	{
		struct rcu_head *p = s->head;

		if (!p)
			printf(" -");
		for (; p; p = p->next)
			printf(" %d", (int)(((struct xa_node *)
				((char *)p - offsetof(struct xa_node,
						      rcu_head)))
				- g_xa_pool));
	}
	printf("\n E\n");
}

static void reset_scenario(int cap)
{
	cache_rebuild(cap);
	memset(&g_rcu_data, 0, sizeof(g_rcu_data));
	rcu_segcblist_init(&g_rcu_data.cblist);
	memset(&g_xa, 0, sizeof(g_xa));
	spin_lock_init(&g_xa.xa_lock);
	g_gp_seq = 0;
	g_rnp.gp_seq = 0;
	g_rnp.cbovldmask = 0;
	rcu_state.gp_seq = 0;
	rcu_state.expedited_sequence = 0;
	rcu_state.n_force_qs = 0;
	g_warn_count = 0;
	g_note_gp = g_accel_unlocked = g_fqs = g_invoke_core = g_nocb = 0;
	g_caller_irqs = false;
}

int main(int argc, char **argv)
{
	FILE *f;
	char line[256];
	int op_i = 0;

	if (argc != 2) {
		fprintf(stderr, "usage: %s CORPUS\n", argv[1]);
		return 1;
	}
	env_asserts();
	f = fopen(argv[1], "r");
	if (!f) {
		perror("corpus");
		return 1;
	}
	while (fgets(line, sizeof(line), f)) {
		char op[16];
		long long a = 0, b = 0, c = 0;
		int nf;
		long long ret = -1;
		int ret_entry = 0;

		line[strcspn(line, "\n")] = 0;
		if (!line[0])
			continue;
		if (line[0] == '#') {
			printf("%s\n", line);
			op_i = 0;
			continue;
		}
		nf = sscanf(line, "%15s %lld %lld %lld", op, &a, &b, &c);
		(void)nf;
		(void)c;

		if (strcmp(op, "N") == 0) {
			reset_scenario((int)a);
		} else if (strcmp(op, "X") == 0) {
			g_xa.xa_flags = (gfp_t)a;
		} else if (strcmp(op, "S") == 0) {
			void *e = (b == -1) ? NULL : xa_mk_value(
					(unsigned long)b);
			ret = (long long)(unsigned long)
				xa_store(&g_xa, (unsigned long)a, e,
					 GFP_KERNEL);
			ret_entry = 1;
		} else if (strcmp(op, "R") == 0) {
			ret = (long long)(unsigned long)
				xa_erase(&g_xa, (unsigned long)a);
			ret_entry = 1;
		} else if (strcmp(op, "L") == 0) {
			ret = (long long)(unsigned long)
				xa_load(&g_xa, (unsigned long)a);
			ret_entry = 1;
		} else if (strcmp(op, "O") == 0) {
			XA_STATE_ORDER(xas, &g_xa, (unsigned long)a,
				       (unsigned int)b);
			ret = (long long)(unsigned long)
				xas_store(&xas, xa_mk_value(
					(unsigned long)c));
			ret_entry = 1;
		} else if (strcmp(op, "C") == 0) {
			XA_STATE(xas, &g_xa, (unsigned long)a);

			xas.xa_sibs = (unsigned char)b;
			xas_create_range(&xas);
			ret = xas_error(&xas);
		} else if (strcmp(op, "F") == 0) {
			g_fail_next = (int)a;
		} else if (strcmp(op, "G") == 0) {
			ret = gp_step();
		} else if (strcmp(op, "I") == 0) {
			/* x.5: xa_insert(idx, val|-1 == NULL) */
			void *e = (b == -1) ? NULL : xa_mk_value(
					(unsigned long)b);
			ret = (long long)xa_insert(&g_xa,
					(unsigned long)a, e, GFP_KERNEL);
		} else if (strcmp(op, "M") == 0) {
			/* x.5: xa_cmpxchg(idx, old, new); -1 = NULL */
			void *o = (b == -1) ? NULL : xa_mk_value(
					(unsigned long)b);
			void *e = (c == -1) ? NULL : xa_mk_value(
					(unsigned long)c);
			ret = (long long)(unsigned long)
				xa_cmpxchg(&g_xa, (unsigned long)a, o, e,
					   GFP_KERNEL);
			ret_entry = 1;
		} else {
			fprintf(stderr, "unknown op: %s\n", op);
			return 1;
		}
		dump_state(op_i, op, ret, ret_entry);
		op_i++;
	}
	fclose(f);
	if (g_nocb || g_invoke_core || g_fqs) {
		fprintf(stderr, "BAD: nocb=%d invoke=%d fqs=%d\n", g_nocb,
			g_invoke_core, g_fqs);
		return 3;
	}
	if (g_accel_unlocked != g_note_gp) {
		fprintf(stderr, "BAD: accel %d != note_gp %d\n",
			g_accel_unlocked, g_note_gp);
		return 3;
	}
	return 0;
}
