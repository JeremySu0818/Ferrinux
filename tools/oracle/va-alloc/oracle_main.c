/* SPDX-License-Identifier: GPL-2.0-only */
/* M-B.22e va-alloc oracle harness — 2026-12-18.
 *
 * Environment copies + the corpus runner for the FULL vmap_area
 * allocation slice (the M-B.22b/22c/22d function set — the node
 * geometry + codecs, the pool family, the augmented search + fit +
 * clip + alloc path, free_vmap_area, the lazy noflush, the decay /
 * purge / reclaim choreography, the find cycles) + the rbtree
 * core/augmented layer + the list inlines + the vmalloc.c wrapper
 * family (the va-wrapper generator's fragment set). The FROZEN
 * fragments (oracle_generated.c, each behind a `#line` marker so the
 * WARN-site __LINE__ keys are the ORIGINAL vmalloc.c lines) are the
 * algorithmic core; everything here is a harness copy with citations
 * (design boundary, README.md).
 *
 * Constants (shared with rust/mm/vmalloc/tests/va_alloc_oracle.rs and
 * gen_corpus.py): CAP 64, NN 4 nodes, NC 4 cpus; VMALLOC_START/END
 * via -D from run.sh.
 */

#include <limits.h> /* ULONG_MAX, UINT_MAX */
#include <stdint.h> /* SIZE_MAX */
#include <stdbool.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <assert.h>

#define ORACLE_CAP 64
#define ORACLE_NN 4
#define ORACLE_NC 4
#define ORACLE_NR_CPUS 64

/* ---- environment stubs (the kernel's shapes, host-equivalent) ---- */

#ifndef __always_inline
#define __always_inline inline
#endif
#define unlikely(x) (x)
#define likely(x) (x)
/* The kernel's WRITE_ONCE/READ_ONCE (compiler.h — the volatile typeof
 * cast; the rbtree-aug/va-wrapper precedent). */
#define WRITE_ONCE(addr, val) (*(volatile __typeof__(val) *)&(addr)) = (val)
#define READ_ONCE(addr) (*(volatile __typeof__(addr) *)&(addr))
#define EXPORT_SYMBOL(sym)
#define EXPORT_SYMBOL_GPL(sym)
#define __init
#define __exit
#define __maybe_unused
#define __ro_after_init
#define __read_mostly
#define __user
#define __force
#define container_of(ptr, type, member) \
	((type *)((char *)(ptr) - offsetof(type, member)))

/* vmalloc.c:890 — the augment debug check compiles dead. */
#define DEBUG_AUGMENT_PROPAGATE_CHECK 0

/* The config shape (the reference defconfig: KASAN_VMALLOC unset):
 * the purge_vmap_node kasan call site IS_ENABLED(...) = 0, so the
 * extracted kasan_release_vmalloc_node NEVER runs. */
#define IS_ENABLED(option) 0

/* Page math (PAGE_SIZE = 4096; PAGE_MASK mm.h shape). */
#ifndef PAGE_SHIFT
#define PAGE_SHIFT 12
#endif
#ifndef PAGE_SIZE
#define PAGE_SIZE (1UL << PAGE_SHIFT)
#endif
#define PAGE_MASK (~(PAGE_SIZE - 1))
#define offset_in_page(x) ((unsigned long)(x) & ~PAGE_MASK)
#define IS_ALIGNED(x, a) (((x) & ((typeof(x))(a) - 1)) == 0)
#define is_power_of_2(x) ((x) != 0 && (((x) & ((x) - 1)) == 0))
#define BITS_PER_BYTE 8

/* min/max/clamp — kernel.h/minmax.h semantics on the (all unsigned
 * long) call sites here; harness copies. */
#define min(a, b) ((a) < (b) ? (a) : (b))
#define max(a, b) ((a) > (b) ? (a) : (b))
static inline unsigned long h_clamp(unsigned long v, unsigned long lo,
				    unsigned long hi)
{
	return v < lo ? lo : (v > hi ? hi : v);
}
#define clamp(val, lo, hi) h_clamp((unsigned long)(val), (unsigned long)(lo), \
				   (unsigned long)(hi))

/* fls — asm-generic/bitops/fls.h (64-bit long shape). */
static inline int fls(unsigned long x)
{
	return x ? 8 * sizeof(long) - __builtin_clzl(x) : 0;
}

/* err.h (MAX_ERRNO/IS_ERR_VALUE/ERR_PTR/PTR_ERR/IS_ERR) — the
 * xarray-oracle precedent. */
#define MAX_ERRNO 4095
#define IS_ERR_VALUE(x) unlikely((unsigned long)(void *)(x) >= (unsigned long)-MAX_ERRNO)
static inline void *ERR_PTR(long error)
{
	return (void *)error;
}
static inline long PTR_ERR(const void *ptr)
{
	return (long)ptr;
}
static inline bool IS_ERR(const void *ptr)
{
	return IS_ERR_VALUE((unsigned long)ptr);
}

/* errnos — include/uapi/asm-generic/errno-base.h (+ errno.h ERANGE),
 * the same values the Rust vmap_alloc constants pin. */
#define ENOENT 2
#define ENOMEM 12
#define EBUSY 16
#define EINVAL 22
#define ERANGE 34

/* ALIGN — kernel.h:37-42 shape (unsigned-safe power-of-2 align). */
#define ALIGN(x, a) __ALIGN_KERNEL((x), (a))
#define __ALIGN_KERNEL(x, a) __ALIGN_KERNEL_MASK(x, (__typeof__(x))(a) - 1)
#define __ALIGN_KERNEL_MASK(x, mask) (((x) + (mask)) & ~(mask))

/* gfp constants — include/linux/gfp_types.h (the enum-bit positions
 * with the LOCKDEP=n ___GFP_NOLOCKDEP = 0 shape) + the
 * GFP_KERNEL/GFP_NOWAIT macro shapes; the `GFP` dump line
 * cross-checks these pins against the Rust vmap_alloc constants.
 * (GFP_RECLAIM_MASK itself is a FROZEN fragment from mm/internal.h;
 * gfpflags_allow_blocking is a frozen fragment from gfp.h.) */
typedef unsigned int gfp_t;
#define __GFP_HIGH		((__force gfp_t)0x020u) /* bit 5  */
#define __GFP_IO		((__force gfp_t)0x040u) /* bit 6  */
#define __GFP_FS		((__force gfp_t)0x080u) /* bit 7  */
#define __GFP_DIRECT_RECLAIM	((__force gfp_t)0x400u) /* bit 10 */
#define __GFP_KSWAPD_RECLAIM	((__force gfp_t)0x800u) /* bit 11 */
#define __GFP_RECLAIM		((__force gfp_t)(__GFP_DIRECT_RECLAIM | __GFP_KSWAPD_RECLAIM))
#define __GFP_NOWARN		((__force gfp_t)0x2000u)  /* bit 13 */
#define __GFP_RETRY_MAYFAIL	((__force gfp_t)0x4000u)  /* bit 14 */
#define __GFP_NOFAIL		((__force gfp_t)0x8000u)  /* bit 15 */
#define __GFP_NORETRY		((__force gfp_t)0x10000u) /* bit 16 */
#define __GFP_MEMALLOC		((__force gfp_t)0x20000u) /* bit 17 */
#define __GFP_NOMEMALLOC	((__force gfp_t)0x80000u) /* bit 19 */
#define __GFP_NOLOCKDEP		((__force gfp_t)0) /* LOCKDEP=n (gfp_types.h:96) */
#define GFP_KERNEL (__GFP_RECLAIM | __GFP_IO | __GFP_FS)
#define GFP_NOWAIT (__GFP_KSWAPD_RECLAIM | __GFP_NOWARN)

/* spinlock/mutex/lockdep — the uniprocessor no-op model (the Rust
 * seams). */
typedef struct { int unused; } spinlock_t;
#define DEFINE_SPINLOCK(x) spinlock_t x = { .unused = 0 }
#define spin_lock(l) do { (void)(l); } while (0)
#define spin_unlock(l) do { (void)(l); } while (0)
struct mutex { int unused; };
#define DEFINE_MUTEX(m) struct mutex m = { .unused = 0 }
#define mutex_lock(m) do { (void)(m); } while (0)
#define mutex_unlock(m) do { (void)(m); } while (0)
#define lockdep_assert_held(l) do { (void)(l); } while (0)
#define might_sleep_if(c) do { (void)(c); } while (0)
#define might_sleep() do { } while (0)

/* atomic_long — single-threaded asm-generic shapes. */
typedef struct { long counter; } atomic_long_t;
#define ATOMIC_LONG_INIT(i) { .counter = (i) }
static inline long atomic_long_read(const atomic_long_t *v)
{
	return v->counter;
}
static inline long atomic_long_add_return_relaxed(long i, atomic_long_t *v)
{
	long r = v->counter + i;

	v->counter = r;
	return r;
}
static inline void atomic_long_sub(long i, atomic_long_t *v)
{
	v->counter -= i;
}

/* cpumask — cpumask.h on a fixed 64-bit window: the scripted
 * cpu_online_mask + the __purge_vmap_area_lazy purge_nodes set;
 * for_each_cpu mirrors the kernel's cpumask_next shape = ASCENDING
 * (the node-processing order the Rust mask loops reproduce). */
typedef struct { unsigned long bits[1]; } cpumask_t;
#define CPU_MASK_NONE ((cpumask_t){ .bits = { 0 } })
static inline void cpumask_set_cpu(unsigned int cpu, cpumask_t *dst)
{
	dst->bits[0] |= 1UL << cpu;
}
static inline bool cpumask_test_cpu(unsigned int cpu, const cpumask_t *src)
{
	return (src->bits[0] >> cpu) & 1UL;
}
static inline unsigned int cpumask_weight(const cpumask_t *src)
{
	return (unsigned int)__builtin_popcountl(src->bits[0]);
}
/* The kernel's cpu_online_mask is a POINTER symbol (the vmalloc.c call
 * sites pass it by value: `const struct cpumask *`) — mirror that. */
static cpumask_t g_cpu_online_mask;
#define cpu_online_mask (&g_cpu_online_mask)
#define num_online_cpus() cpumask_weight(cpu_online_mask)
static inline int h_cpumask_next(int from, const cpumask_t *m)
{
	int c;

	for (c = from + 1; c < ORACLE_NR_CPUS; c++)
		if ((m->bits[0] >> c) & 1UL)
			return c;
	return ORACLE_NR_CPUS;
}
#define for_each_cpu(cpu, mask) \
	for ((cpu) = -1; (cpu) = h_cpumask_next((cpu), (mask)), \
	     (cpu) < ORACLE_NR_CPUS; )

/* workqueue — the run-on-flush model: schedule marks pending (a
 * re-schedule of a pending item = the C coalescing no-op — the Rust
 * drain_pending/drain_schedule_count semantics); flush_work runs the
 * func (the Rust sequential deferred-purge pass). */
struct work_struct {
	void (*func)(struct work_struct *work);
	bool pending;
};
#define INIT_WORK(w, f) do { (w)->func = (f); (w)->pending = false; } while (0)
static unsigned long g_drain_sched_count;
static void h_schedule_work(struct work_struct *w);
#define schedule_work(w) h_schedule_work(w)
#define schedule_work_on(cpu, w) do { (void)(cpu); h_schedule_work(w); } while (0)
static bool flush_work(struct work_struct *w)
{
	if (w->pending) {
		w->pending = false;
		w->func(w);
		return true;
	}
	return false;
}

/* notifier (notifier.c): the scripted `freed` — the fake writes
 * g_notifier_freed into *data and consumes it (the Rust
 * notifier_freed/notifier_count model). */
struct blocking_notifier_head { int reserved; };
#define BLOCKING_NOTIFIER_HEAD(name) struct blocking_notifier_head name = { .reserved = 0 }
static unsigned long g_notifier_count;
static long g_notifier_freed;
static int blocking_notifier_call_chain(struct blocking_notifier_head *nh,
					unsigned long val, void *v)
{
	(void)nh;
	(void)val;
	g_notifier_count++;
	if (v) {
		unsigned long *freed = v;

		*freed = (unsigned long)g_notifier_freed;
	}
	g_notifier_freed = 0;
	return 0;
}

/* the WARN family: __LINE__-keyed counters (the fragments are behind
 * #line so the keys are the ORIGINAL vmalloc.c lines) —
 *   1234 find_va_links overlap (WARN, counting)   -> slot 0
 *   1322 __unlink_va RB_EMPTY_NODE (WARN_ON)      -> slot 1
 *   1037 encode_vn_id (WARN_ONCE)                 -> slot 2
 *   1056 decode_vn_id (WARN_ONCE)                 -> slot 3
 *   1840 va_alloc !ENOMEM (WARN_ON_ONCE)          -> slot 4 } the Rust
 *   1987 node_pool_del_va err (WARN_ON_ONCE)      -> slot 4 } warn_pool_sanity
 *   2469 free_vmap_area_noflush (WARN_ON_ONCE)    -> slot 5
 *   1018 node_to_id out-of-bounds (WARN_ONCE)     -> slot 6 (unreachable)
 * An unregistered WARN line aborts loudly. */
static unsigned long g_warn[7];
static int g_warn_seen[7];
static int warn_slot(unsigned int line)
{
	switch (line) {
	case 1234: return 0;
	case 1322: return 1;
	case 1037: return 2;
	case 1056: return 3;
	case 1840:
	case 1987: return 4;
	case 2469: return 5;
	case 1018: return 6;
	default: return -1;
	}
}
static int warn_multi(unsigned int line, int cond)
{
	int s = warn_slot(line);

	if (s < 0) {
		fprintf(stderr, "FATAL: WARN at unregistered line %u\n", line);
		abort();
	}
	if (cond)
		g_warn[s]++;
	return cond;
}
static int warn_once(unsigned int line, int cond)
{
	int s = warn_slot(line);

	if (s < 0) {
		fprintf(stderr, "FATAL: WARN at unregistered line %u\n", line);
		abort();
	}
	if (cond && !g_warn_seen[s]) {
		g_warn_seen[s] = 1;
		g_warn[s]++;
	}
	return cond;
}
#define WARN(cond, ...) warn_multi(__LINE__, !!(cond))
#define WARN_ON(cond) warn_multi(__LINE__, !!(cond))
#define WARN_ONCE(cond, ...) warn_once(__LINE__, !!(cond))
#define WARN_ON_ONCE(cond) warn_once(__LINE__, !!(cond))
#define BUG_ON(c) do { if (c) { fprintf(stderr, "BUG_ON at line %u\n", __LINE__); abort(); } } while (0)
#define BUG() do { fprintf(stderr, "BUG at line %u\n", __LINE__); abort(); } while (0)

/* the no-op seams (counted where the Rust model counts) + the
 * KASAN=n stubs (kasan.h's !CONFIG_KASAN_VMALLOC shapes) + traces. */
static unsigned long g_cond_resched_count;
#define cond_resched() do { g_cond_resched_count++; } while (0)
static unsigned long g_pr_warn_count;
static void h_pr_warn(void)
{
	g_pr_warn_count++;
}
#define pr_warn(fmt, ...) h_pr_warn()
static int printk_ratelimit(void)
{
	return 1; /* the Rust model's recorded assumption: ratelimit = true */
}
#define kmemleak_scan_area(a, b, c) do { (void)(a); (void)(b); (void)(c); } while (0)
static unsigned long g_tlb_flush_count;
#define flush_tlb_kernel_range(s, e) \
	do { (void)(s); (void)(e); g_tlb_flush_count++; } while (0)
#define trace_free_vmap_area_noflush(...) do { } while (0)
#define trace_purge_vmap_area_lazy(...) do { } while (0)
#define trace_alloc_vmap_area(...) do { } while (0)
enum { KASAN_VMALLOC_PAGE_RANGE, KASAN_VMALLOC_TLB_FLUSH };
/* vmalloc.c:2292 (the #define sits above the extracted
 * kasan_release_vmalloc_node; KASAN_VMALLOC=n so the body never runs
 * — the constant is compile-only). */
#define KASAN_RELEASE_BATCH_SIZE 32
/* kasan.h:544 shape (CONFIG_KASAN=n): identity. */
static inline void *kasan_reset_tag(const void *addr)
{
	return (void *)addr;
}
static void kasan_release_vmalloc(unsigned long a, unsigned long b,
				  unsigned long c, unsigned long d, int why)
{
	(void)a; (void)b; (void)c; (void)d; (void)why;
}
static int kasan_populate_vmalloc(unsigned long addr, unsigned long size,
				  gfp_t gfp)
{
	(void)addr; (void)size; (void)gfp;
	return 0;
}
#define is_vmalloc_or_module_addr(x) 0
static inline int need_resched(void)
{
	return 0;
}

/* ---- struct mirrors (cited) ---- */

/* struct list_head — include/linux/list.h:24-27; LIST_HEAD_INIT/
 * LIST_HEAD list.h:35/:45. */
struct list_head {
	struct list_head *next, *prev;
};
#define LIST_HEAD_INIT(name) { &(name), &(name) }
#define LIST_HEAD(name) struct list_head name = LIST_HEAD_INIT(name)

/* struct rb_node/rb_root — include/linux/rbtree_types.h:5-12/:16-18;
 * RB_ROOT rbtree_types.h. */
struct rb_node {
	unsigned long  __rb_parent_color;
	struct rb_node *rb_right;
	struct rb_node *rb_left;
} __attribute__((aligned(sizeof(long))));
struct rb_root {
	struct rb_node *rb_node;
};
#define RB_ROOT (struct rb_root) { NULL }

/* struct rb_augment_callbacks — include/linux/rbtree_augmented.h. */
struct rb_augment_callbacks {
	void (*propagate)(struct rb_node *node, struct rb_node *stop);
	void (*copy)(struct rb_node *old, struct rb_node *new);
	void (*rotate)(struct rb_node *old, struct rb_node *new);
};

/* The list validity trivial variants — the CONFIG_LIST_HARDENED (and
 * CONFIG_DEBUG_LIST) unset #else shapes (list.h:81-95/:122-128 of the
 * pinned tree — `return true`; the fragments' uses pin the shape; the
 * va-wrapper precedent). */
static bool __list_add_valid(struct list_head *new, struct list_head *prev,
			     struct list_head *next)
{
	(void)new; (void)prev; (void)next;
	return true;
}
static bool __list_del_entry_valid(struct list_head *entry)
{
	(void)entry;
	return true;
}

/* struct vm_struct — include/linux/vmalloc.h:52-64 (the fields the
 * alloc_vmap_area `if (vm)` leg touches; the corpus passes NULL). */
struct vm_struct {
	struct vm_struct *next;
	void *addr;
	unsigned long size;
	unsigned long flags;
};

/* struct vmap_area — include/linux/vmalloc.h:71-89 (the FULL mirror:
 * the union {subtree_max_size; vm} + flags). */
struct vmap_area {
	unsigned long va_start;
	unsigned long va_end;
	struct rb_node rb_node;
	struct list_head list;
	union {
		unsigned long subtree_max_size;
		struct vm_struct *vm;
	};
	unsigned long flags;
};

/* enum fit_type — vmalloc.c:1689-1696 (a harness copy: the extractor
 * covers functions/macros only). */
enum fit_type {
	NOTHING_FIT = 0,
	FL_FIT_TYPE,
	LE_FIT_TYPE,
	RE_FIT_TYPE,
	NE_FIT_TYPE,
};

/* MAX_VA_SIZE_PAGES: the pre-definition for the mirror below (the
 * fragment re-defines vmalloc.c:947's IDENTICAL `#define
 * MAX_VA_SIZE_PAGES 256` — a benign token-identical redefinition). */
#ifndef MAX_VA_SIZE_PAGES
#define MAX_VA_SIZE_PAGES 256
#endif

/* struct vmap_pool — vmalloc.c:949-952. */
struct vmap_pool {
	struct list_head head;
	unsigned long len;
};

/* struct rb_list — vmalloc.c:934-938. */
struct rb_list {
	struct rb_root root;
	struct list_head head;
	spinlock_t lock;
};

/* struct vmap_node — vmalloc.c:957-975 (the `single` static's type). */
static struct vmap_node {
	struct vmap_pool pool[MAX_VA_SIZE_PAGES];
	spinlock_t pool_lock;
	bool skip_populate;

	struct rb_list busy;
	struct rb_list lazy;

	struct list_head purge_list;
	struct work_struct purge_work;
	unsigned long nr_purged;
} single;

/* ---- globals (cited vmalloc.c mirrors) ---- */

/* vmalloc.c:921-923. */
static LIST_HEAD(free_vmap_area_list);
static struct rb_root free_vmap_area_root = RB_ROOT;
/* vmalloc.c:894 / :2219. */
static DEFINE_SPINLOCK(free_vmap_area_lock);
static DEFINE_MUTEX(vmap_purge_lock);
/* vmalloc.c:982-984 (the C's single-node initial layer; the harness
 * joins the table at init and the corpus L op aligns both sides). */
static struct vmap_node *vmap_nodes = &single;
static unsigned int nr_vmap_nodes = 1;
static unsigned int vmap_zone_size = 1;
static struct vmap_node g_node_table[ORACLE_NN];
/* vmalloc.c:1078. */
static bool vmap_initialized;
/* vmalloc.c:1094. */
static atomic_long_t vmap_lazy_nr = ATOMIC_LONG_INIT(0);
/* vmalloc.c:931 (DEFINE_PER_CPU array shape — the scripted
 * current_cpu; the Rust ne_fit_preload array). */
static struct vmap_area *ne_fit_preload_node[ORACLE_NR_CPUS];
static int current_cpu;
#define raw_smp_processor_id() current_cpu
#define this_cpu_read(name) ((name)[current_cpu])
static inline struct vmap_area *h_xchg_pp(struct vmap_area **p,
					  struct vmap_area *v)
{
	struct vmap_area *o = *p;

	*p = v;
	return o;
}
#define __this_cpu_xchg(name, val) h_xchg_pp(&(name)[current_cpu], (val))
static inline bool h_try_cmpxchg_pp(void **slot, void **oldp, void *neu)
{
	if (*slot == *oldp) {
		*slot = neu;
		return true;
	}
	return false;
}
#define __this_cpu_try_cmpxchg(name, oldp, val) \
	h_try_cmpxchg_pp((void **)&(name)[current_cpu], (void **)(oldp), (void *)(val))
/* vmalloc.c:1090. */
static BLOCKING_NOTIFIER_HEAD(vmap_notify_list);
/* The cache handle (slab.h's opaque pointer — the fake ignores it). */
struct kmem_cache { int opaque; };
static struct kmem_cache g_cachep_obj;
static struct kmem_cache *vmap_area_cachep = &g_cachep_obj;

/* The drain work item (vmalloc.c:1091-1092's DECLARE_WORK — the
 * forward decls; the drain body is a fragment). */
static void drain_vmap_area_work(struct work_struct *work);
static struct work_struct drain_vmap_work = {
	.func = drain_vmap_area_work,
	.pending = false,
};
static void h_schedule_work(struct work_struct *w)
{
	if (!w->pending) {
		w->pending = true;
		if (w == &drain_vmap_work)
			g_drain_sched_count++;
	}
}

/* The seam counter (the Rust reclaim_seam_count the SC line mirrors). */
static unsigned long g_reclaim_seam_count;

/* ---- the kmem_cache fake: the Rust VaCache mirror ----
 * BUMP ids + the LIFO free stack + the fail knob (1 = the NEXT alloc
 * fails, then disarm; n = the nth coming alloc fails) + the counters.
 * NO zero-on-alloc: `kmem_cache_alloc_node` has no __GFP_ZERO here
 * (vmalloc.c:2081) — the Rust model's reset-on-alloc touches only
 * fields never read while dangling (the list pair, the rb_node, the
 * subtree union, flags, vm) — the recorded unobservable divergence. */
struct oracle_cache {
	unsigned int used;
	unsigned int free_stack[ORACLE_CAP];
	unsigned int free_len;
	unsigned int fail_knob;
	unsigned long n_alloc;
	unsigned long n_free;
	unsigned long n_fail;
};
static struct oracle_cache g_cache;
static struct vmap_area g_arena[ORACLE_CAP];

static struct vmap_area *cache_alloc(void)
{
	unsigned int id;

	if (g_cache.fail_knob > 0) {
		g_cache.fail_knob -= 1;
		if (g_cache.fail_knob == 0) {
			g_cache.n_fail++;
			return NULL;
		}
	}
	if (g_cache.free_len > 0) {
		g_cache.free_len -= 1;
		id = g_cache.free_stack[g_cache.free_len];
	} else {
		if (g_cache.used >= ORACLE_CAP) {
			fprintf(stderr, "FATAL: the vmap_area cache exhausted (corpus bound)\n");
			abort();
		}
		id = g_cache.used++;
	}
	g_cache.n_alloc++;
	return &g_arena[id];
}

static void cache_free_obj(struct vmap_area *va)
{
	unsigned int id = (unsigned int)(va - g_arena);

	g_cache.n_free++;
	g_cache.free_stack[g_cache.free_len++] = id;
}

static void *kmem_cache_alloc_node(struct kmem_cache *s, gfp_t gfp, int node)
{
	(void)s; (void)gfp; (void)node;
	return cache_alloc();
}
static void *kmem_cache_alloc(struct kmem_cache *s, gfp_t gfp)
{
	(void)s; (void)gfp;
	return cache_alloc();
}
static void kmem_cache_free(struct kmem_cache *s, void *p)
{
	(void)s;
	cache_free_obj((struct vmap_area *)p);
}

/* Forward decls the frozen fragments call (definitions: the fragments
 * or the harness copy below the include). */
static bool __purge_vmap_area_lazy(unsigned long start, unsigned long end,
				   bool full_pool_decay);
static void reclaim_and_purge_vmap_areas(void);

/* The generated frozen fragments (each behind a `#line` marker). */
#include "oracle_generated.c"

/* reclaim_and_purge_vmap_areas — HARNESS COPY of vmalloc.c:2440-2447
 * (the one recorded functional exclusion of the slice): the C body is
 * `mutex_lock(&vmap_purge_lock); purge_fragmented_blocks_allcpus();
 * __purge_vmap_area_lazy(ULONG_MAX, 0, true);
 * mutex_unlock(&vmap_purge_lock);`. The EXCLUDED leg is the
 * per-cpu-blocks machinery (vmap_block/xarray — a separate subsystem
 * unit, out of this slice; the harness pcpu state is empty ⇒ that leg
 * is provably inert). The seam counter matches the Rust
 * reclaim_seam_count; the corpus's direct full-purge entry is the E
 * op on __purge_vmap_area_lazy (both sides), so SC counts EXACTLY the
 * overflow-leg entries. */
static void reclaim_and_purge_vmap_areas(void)
{
	g_reclaim_seam_count++;
	mutex_lock(&vmap_purge_lock);
	__purge_vmap_area_lazy(ULONG_MAX, 0, true);
	mutex_unlock(&vmap_purge_lock);
}

/* ---- id mapping (the arena pointer ↔ id; the Rust side indexes by
 * id directly) ---- */
static struct vmap_area *id_va(int id)
{
	assert(id >= 0 && id < ORACLE_CAP);
	return &g_arena[id];
}
static int va_id(const struct vmap_area *va)
{
	return (int)(va - g_arena);
}

/* ---- the dump ---- */

/* Per-id container marks captured DURING the walks: 0 unseen,
 * 1 FREE, 2 BUSY, 3 LAZY, 4 PURGE, 5 POOL + the owner qualifiers. */
static int g_mark[ORACLE_CAP];
static int g_mark_node[ORACLE_CAP];
static int g_mark_pool[ORACLE_CAP];

/* Preorder (node, left, right) — the loop-free recursion; prints the
 * FT (with the subtree) or the node-qualified BT line; marks ids. */
static void tree_walk(struct rb_node *n, int mark, bool is_free, int node_idx)
{
	struct vmap_area *va;

	if (!n)
		return;
	va = rb_entry(n, struct vmap_area, rb_node);
	g_mark[va_id(va)] = mark;
	g_mark_node[va_id(va)] = is_free ? -1 : node_idx;
	g_mark_pool[va_id(va)] = -1;
	if (is_free)
		printf("FT %d 0x%lx 0x%lx %lu\n", va_id(va), va->va_start,
		       va->va_end, va->subtree_max_size);
	else
		printf("BT %d %d 0x%lx 0x%lx\n", va_id(va), node_idx,
		       va->va_start, va->va_end);
	tree_walk(n->rb_left, mark, is_free, node_idx);
	tree_walk(n->rb_right, mark, is_free, node_idx);
}

static void tree_mark_only(struct rb_node *n, int mark, int node_idx)
{
	if (!n)
		return;
	g_mark[va_id(rb_entry(n, struct vmap_area, rb_node))] = mark;
	g_mark_node[va_id(rb_entry(n, struct vmap_area, rb_node))] = node_idx;
	tree_mark_only(n->rb_left, mark, node_idx);
	tree_mark_only(n->rb_right, mark, node_idx);
}

static void list_walk_print(struct list_head *head, const char *tag, bool mark_purge, int node_idx)
{
	struct list_head *p;

	printf("%s", tag);
	for (p = head->next; p != head; p = p->next) {
		struct vmap_area *va = list_entry(p, struct vmap_area, list);

		if (mark_purge) {
			g_mark[va_id(va)] = 4;
			g_mark_node[va_id(va)] = node_idx;
		}
		printf(" %d", va_id(va));
	}
	printf("\n");
}

static void dump_state(void)
{
	int id, n, s;
	unsigned int k;

	memset(g_mark, 0, sizeof(g_mark));
	memset(g_mark_node, 0xFF, sizeof(g_mark_node));
	memset(g_mark_pool, 0xFF, sizeof(g_mark_pool));

	/* The FREE tree (preorder + the subtree) + the free-list
	 * order; then per node the busy tree (preorder) + the busy
	 * list order + the LAZY membership (tree) + the lazy LIST
	 * order + the purge list. The busy/lazy `subtree_max_size` is
	 * the union STALE garbage (the `vm` member view) — never
	 * printed (recorded). */
	tree_walk(free_vmap_area_root.rb_node, 1, true, -1);
	list_walk_print(&free_vmap_area_list, "FL", false, -1);
	for (n = 0; n < (int)nr_vmap_nodes; n++) {
		struct vmap_node *vn = &g_node_table[n];

		tree_walk(vn->busy.root.rb_node, 2, false, n);
		list_walk_print(&vn->busy.head, "LB", false, -1);
		tree_mark_only(vn->lazy.root.rb_node, 3, n);
		list_walk_print(&vn->lazy.head, "LT", false, -1);
		list_walk_print(&vn->purge_list, "PL", true, n);
	}

	/* Pools (marked + the LP lines: non-empty by walk OR len). */
	for (n = 0; n < (int)nr_vmap_nodes; n++) {
		for (s = 0; s < MAX_VA_SIZE_PAGES; s++) {
			struct vmap_pool *vp = &g_node_table[n].pool[s];
			struct list_head *p;
			bool any = vp->head.next != &vp->head;

			for (p = vp->head.next; p != &vp->head; p = p->next) {
				struct vmap_area *va = list_entry(p, struct vmap_area, list);

				g_mark[va_id(va)] = 5;
				g_mark_node[va_id(va)] = n;
				g_mark_pool[va_id(va)] = s;
			}
			if (vp->len > 0 || any) {
				printf("LP %d %d %lu", n, s, vp->len);
				for (p = vp->head.next; p != &vp->head; p = p->next)
					printf(" %d", va_id(list_entry(p, struct vmap_area, list)));
				printf("\n");
			}
		}
	}

	/* V lines: allocated (bumped, not on the free stack) ids
	 * ascending; state = the container mark. */
	for (id = 0; id < ORACLE_CAP; id++) {
		bool in_cache = false;

		if ((unsigned int)id >= g_cache.used)
			continue;
		for (k = 0; k < g_cache.free_len; k++)
			if (g_cache.free_stack[k] == (unsigned int)id)
				in_cache = true;
		if (in_cache)
			continue;
		switch (g_mark[id]) {
		case 1:
			printf("V %d FREE 0x%lx 0x%lx 0x%lx\n", id,
			       id_va(id)->va_start, id_va(id)->va_end,
			       id_va(id)->flags);
			break;
		case 2:
			printf("V %d BUSY%d 0x%lx 0x%lx 0x%lx\n", id,
			       g_mark_node[id], id_va(id)->va_start,
			       id_va(id)->va_end, id_va(id)->flags);
			break;
		case 3:
			printf("V %d LAZY%d 0x%lx 0x%lx 0x%lx\n", id,
			       g_mark_node[id], id_va(id)->va_start,
			       id_va(id)->va_end, id_va(id)->flags);
			break;
		case 4:
			printf("V %d PURGE%d 0x%lx 0x%lx 0x%lx\n", id,
			       g_mark_node[id], id_va(id)->va_start,
			       id_va(id)->va_end, id_va(id)->flags);
			break;
		case 5:
			printf("V %d POOL%d.%d 0x%lx 0x%lx 0x%lx\n", id,
			       g_mark_node[id], g_mark_pool[id],
			       id_va(id)->va_start, id_va(id)->va_end,
			       id_va(id)->flags);
			break;
		default:
			printf("V %d ORPHAN 0x%lx 0x%lx 0x%lx\n", id,
			       id_va(id)->va_start, id_va(id)->va_end,
			       id_va(id)->flags);
			break;
		}
	}

	/* The cache (CS = the LIFO stack in push order), the globals,
	 * the counters (the Rust VmapAlloc field block). */
	printf("CS %u", g_cache.free_len);
	for (k = 0; k < g_cache.free_len; k++)
		printf(" %u", g_cache.free_stack[k]);
	printf("\n");
	printf("CA %u %u %lu %lu %lu %u\n", g_cache.used, g_cache.free_len,
	       g_cache.n_alloc, g_cache.n_free, g_cache.n_fail,
	       g_cache.fail_knob);
	printf("NE");
	for (n = 0; n < ORACLE_NC; n++)
		printf(" %d", ne_fit_preload_node[n] ? va_id(ne_fit_preload_node[n]) : -1);
	printf("\n");
	printf("GN %ld %u %u %d\n", atomic_long_read(&vmap_lazy_nr),
	       nr_vmap_nodes, vmap_zone_size, vmap_initialized ? 1 : 0);
	printf("ON %lu\n", g_cpu_online_mask.bits[0]);
	printf("WM %lu %lu %lu %lu %lu %lu %lu\n", g_warn[0], g_warn[1],
	       g_warn[2], g_warn[3], g_warn[4], g_warn[5], g_warn[6]);
	printf("SC %lu %lu %ld %lu %lu %lu %d %lu\n", g_reclaim_seam_count,
	       g_notifier_count, g_notifier_freed, g_cond_resched_count,
	       g_pr_warn_count, g_tlb_flush_count,
	       drain_vmap_work.pending ? 1 : 0, g_drain_sched_count);
	printf("NP");
	for (n = 0; n < (int)nr_vmap_nodes; n++)
		printf(" %lu", g_node_table[n].nr_purged);
	printf("\nSK");
	for (n = 0; n < (int)nr_vmap_nodes; n++)
		printf(" %d", g_node_table[n].skip_populate ? 1 : 0);
	printf("\n");
}

/* ---- full state init (main's init + the corpus R op) — the
 * vmap_init_nodes per-node init for ALL ORACLE_NN nodes + the zeroed
 * arena (the Rust VmapAlloc::new's fresh state; VMAP_ZONE_SIZE 65536
 * — the Rust crate's default, aligned) + all counters/WARN tables
 * zeroed. g_arena is zeroed here at the scenario boundary only — the
 * in-scenario no-zero-on-alloc shape is the recorded (unobservable)
 * divergence: every field the C leaves stale is either overwritten by
 * the storing op before any read, or is a never-read-while-dangling
 * list/rb/union member (link_va_augment zeroes the subtree :1294). ---- */
static int g_last_id = -1; /* S/A-success/H-hit update this */

static void oracle_init(void)
{
	int i, j;

	vmap_nodes = g_node_table;
	nr_vmap_nodes = ORACLE_NN;
	vmap_zone_size = 65536;
	memset(g_arena, 0, sizeof(g_arena));
	memset(g_cache.free_stack, 0, sizeof(g_cache.free_stack));
	g_cache.used = 0;
	g_cache.free_len = 0;
	g_cache.fail_knob = 0;
	g_cache.n_alloc = 0;
	g_cache.n_free = 0;
	g_cache.n_fail = 0;
	free_vmap_area_root.rb_node = NULL;
	INIT_LIST_HEAD(&free_vmap_area_list);
	for (i = 0; i < ORACLE_NN; i++) {
		struct vmap_node *vn = &g_node_table[i];

		for (j = 0; j < MAX_VA_SIZE_PAGES; j++) {
			INIT_LIST_HEAD(&vn->pool[j].head);
			vn->pool[j].len = 0;
		}
		INIT_LIST_HEAD(&vn->busy.head);
		vn->busy.root.rb_node = NULL;
		INIT_LIST_HEAD(&vn->lazy.head);
		vn->lazy.root.rb_node = NULL;
		INIT_LIST_HEAD(&vn->purge_list);
		vn->purge_work.func = purge_vmap_node;
		vn->purge_work.pending = false;
		vn->nr_purged = 0;
		vn->skip_populate = false;
	}
	memset(ne_fit_preload_node, 0, sizeof(ne_fit_preload_node));
	current_cpu = 0;
	vmap_initialized = false;
	vmap_lazy_nr.counter = 0;
	memset(g_warn, 0, sizeof(g_warn));
	memset(g_warn_seen, 0, sizeof(g_warn_seen));
	g_notifier_count = 0;
	g_notifier_freed = 0;
	g_cond_resched_count = 0;
	g_pr_warn_count = 0;
	g_tlb_flush_count = 0;
	g_drain_sched_count = 0;
	g_reclaim_seam_count = 0;
	drain_vmap_work.func = drain_vmap_area_work;
	drain_vmap_work.pending = false;
	g_cpu_online_mask.bits[0] = 0;
	for (j = 0; j < 8; j++) /* the Rust default online_mask 0xff */
		cpumask_set_cpu(j, cpu_online_mask);
	g_last_id = -1;
}

/* ---- the corpus runner ----
 * Validity guards (both sides execute the IDENTICAL skip decision —
 * the state-classify walk decides): the ops w/z/W/Z/u act only when
 * the target object's container matches the op's precondition (the
 * kernel's lifecycle: BUSY --free_vmap_area--> FREE; BUSY
 * --find_unlink_vmap_area--> dangling-with-empty-list
 * --free_vmap_area_noflush--> LAZY); B/J act only on dangling (
 * ORPHAN) objects. A skipped op prints "= skip" and touches nothing —
 * cross-container C-vs-table representation divergences are thereby
 * out of the language (AGENTS.md: no fabricated states). */

#define LAST_SENTINEL 1048575UL /* "<the last object>" id token */
#define CLEAR_SENTINEL 1048574UL /* J: NULL the slot */

/* container walk for one id: 0 FREE, 1 BUSY, 2 LAZY, 3 PURGE,
 * 4 POOL, 5 ORPHAN (allocated, unlinked), 6 UNALLOCATED. */
static bool tree_has(struct rb_node *n, int id)
{
	if (!n)
		return false;
	if (va_id(rb_entry(n, struct vmap_area, rb_node)) == id)
		return true;
	return tree_has(n->rb_left, id) || tree_has(n->rb_right, id);
}
static bool list_has(struct list_head *head, int id)
{
	struct list_head *p;

	for (p = head->next; p != head; p = p->next)
		if (va_id(list_entry(p, struct vmap_area, list)) == id)
			return true;
	return false;
}
static int obj_state(int id)
{
	int n, s;
	unsigned int k;

	if (id < 0 || (unsigned int)id >= g_cache.used)
		return 6;
	for (k = 0; k < g_cache.free_len; k++)
		if (g_cache.free_stack[k] == (unsigned int)id)
			return 6;
	for (n = 0; n < ORACLE_NC; n++)
		if (ne_fit_preload_node[n] == id_va(id))
			return 7;
	if (tree_has(free_vmap_area_root.rb_node, id))
		return 0;
	for (n = 0; n < (int)nr_vmap_nodes; n++) {
		if (tree_has(g_node_table[n].busy.root.rb_node, id))
			return 1;
	}
	for (n = 0; n < (int)nr_vmap_nodes; n++) {
		if (tree_has(g_node_table[n].lazy.root.rb_node, id))
			return 2;
	}
	for (n = 0; n < (int)nr_vmap_nodes; n++) {
		if (list_has(&g_node_table[n].purge_list, id))
			return 3;
		for (s = 0; s < MAX_VA_SIZE_PAGES; s++)
			if (list_has(&g_node_table[n].pool[s].head, id))
				return 4;
	}
	return 5;
}

static void op_result_ok(void)
{
	printf("= ok\n");
}
static void op_result_skip(void)
{
	printf("= skip\n");
}

int main(int argc, char **argv)
{
	FILE *corpus;
	char line[256];
	int i;

	if (argc != 2) {
		fprintf(stderr, "usage: %s CORPUS\n", argv[0]);
		return 2;
	}
	corpus = fopen(argv[1], "r");
	if (!corpus) {
		perror("corpus");
		return 2;
	}

	/* Full fresh state (shared with the corpus R op). */
	oracle_init();

	printf("HDR %d 0x%lx 0x%lx\n", ORACLE_CAP,
	       (unsigned long)VMALLOC_START, (unsigned long)VMALLOC_END);
	printf("GFP %u %u %u\n", (unsigned)GFP_KERNEL, (unsigned)GFP_NOWAIT,
	       (unsigned)GFP_RECLAIM_MASK);

	while (fgets(line, sizeof(line), corpus)) {
		char *t[9];
		int nt = 0;
		char *save = NULL;
		unsigned long v[8] = { 0, 0, 0, 0, 0, 0, 0, 0 };

		if (line[0] == '#' || line[0] == '\n')
			continue;
		printf("# %s", line); /* echo (line-diff alignment) */
		line[strcspn(line, "\r\n")] = 0;
		for (char *p = strtok_r(line, " \t", &save); p && nt < 9;
		     p = strtok_r(NULL, " \t", &save))
			t[nt++] = p;
		if (nt == 0)
			continue;
		for (i = 0; i < nt - 1 && i < 8; i++)
			v[i] = strtoull(t[i + 1], NULL, 0);

		switch (t[0][0]) {
		case 'I': /* init flag */
			vmap_initialized = v[0] != 0;
			op_result_ok();
			break;
		case 'L': /* nr zone */
			assert(v[0] >= 1 && v[0] <= ORACLE_NN);
			nr_vmap_nodes = (unsigned int)v[0];
			vmap_zone_size = (unsigned int)v[1];
			op_result_ok();
			break;
		case 'O': /* cpu_online_mask */
			g_cpu_online_mask.bits[0] = v[0];
			op_result_ok();
			break;
		case 'S': { /* seed_free_area (the vmap_init_free_space
			     * shape: kmem_cache_zalloc — ZEROED + the
			     * start/end stores + the augmented root
			     * insert; the Rust seed_free_area's
			     * reset_area) */
			struct vmap_area *va = cache_alloc();

			if (!va) { /* the scripted knob: the zalloc
				    * leg failed — visible via CA
				    * (n_fail, knob); shared format */
				printf("= ERR 12\n");
				break;
			}
			memset(va, 0, sizeof(*va));
			va->va_start = v[0];
			va->va_end = v[1];
			insert_vmap_area_augment(va, NULL,
						 &free_vmap_area_root,
						 &free_vmap_area_list);
			g_last_id = va_id(va);
			printf("= %d\n", g_last_id);
			break;
		}
		case 'A': { /* cpu size align vstart vend gfp vaflags */
			struct vmap_area *va;

			current_cpu = (int)v[0];
			va = alloc_vmap_area(v[1], v[2], v[3], v[4], 0,
					     (gfp_t)v[5], v[6], NULL);
			if (IS_ERR(va))
				printf("= ERR %lu\n", (unsigned long)(-PTR_ERR(va)));
			else {
				g_last_id = va_id(va);
				printf("= OK %d\n", g_last_id);
			}
			break;
		}
		case 'W': /* free_vmap_area(explicit) — BUSY only */
		case 'w': /* free_vmap_area(LAST) — BUSY only */
		{
			int id = t[0][0] == 'w' ? g_last_id : (int)v[0];

			if (id < 0)
				printf("= -\n");
			else if (obj_state(id) != 1)
				op_result_skip();
			else {
				free_vmap_area(id_va(id));
				op_result_ok();
			}
			break;
		}
		case 'Z': /* noflush(explicit) — dangling+empty-list only */
		case 'z': /* noflush(LAST) — dangling+empty-list only */
		{
			int id = t[0][0] == 'z' ? g_last_id : (int)v[0];

			if (id < 0)
				printf("= -\n");
			else if (obj_state(id) != 5 ||
				 !list_empty(&id_va(id)->list))
				op_result_skip();
			else {
				free_vmap_area_noflush(id_va(id));
				op_result_ok();
			}
			break;
		}
		case 'u': { /* find_unlink_vmap_area(LAST's va_start) — BUSY only */
			struct vmap_area *va;
			int id = g_last_id;

			if (id < 0)
				printf("= -\n");
			else if (obj_state(id) != 1)
				op_result_skip();
			else {
				va = find_unlink_vmap_area(id_va(id)->va_start);
				if (va) {
					g_last_id = va_id(va);
					op_result_ok();
				} else
					printf("= -\n");
			}
			break;
		}
		case 'C': { /* fresh cache object, dangling (harness-infra
			     * op; INIT_LIST_HEAD the pair = the Rust
			     * test's self-link so both list-empty views
			     * agree even for id 0) */
			struct vmap_area *va = cache_alloc();

			if (!va) {
				printf("= ERR 12\n");
				break;
			}
			memset(va, 0, sizeof(*va));
			INIT_LIST_HEAD(&va->list);
			g_last_id = va_id(va);
			printf("= %d\n", g_last_id);
			break;
		}
		case 'U': { /* find_unlink_vmap_area */
			struct vmap_area *va = find_unlink_vmap_area(v[0]);

			if (va)
				printf("= %d\n", va_id(va));
			else
				printf("= -\n");
			break;
		}
		case 'F': { /* find_vmap_area */
			struct vmap_area *va = find_vmap_area(v[0]);

			if (va)
				printf("= %d\n", va_id(va));
			else
				printf("= -\n");
			break;
		}
		case 'T': { /* __alloc_vmap_area: cpu size align vs ve */
			unsigned long addr;

			current_cpu = (int)v[0];
			addr = __alloc_vmap_area(&free_vmap_area_root,
						 &free_vmap_area_list,
						 v[1], v[2], v[3], v[4]);
			if (IS_ERR_VALUE(addr))
				printf("= ERR %lu\n", (unsigned long)(-(long)addr));
			else
				printf("= OK 0x%lx\n", addr);
			break;
		}
		case 'E': /* __purge_vmap_area_lazy(full) */
			printf("= %d\n", __purge_vmap_area_lazy(ULONG_MAX, 0,
								v[0] != 0) ? 1 : 0);
			break;
		case 'D': /* the scripted drain_vmap_work step */
			drain_vmap_work.pending = false;
			drain_vmap_area_work(&drain_vmap_work);
			op_result_ok();
			break;
		case 'M': /* decay_va_pool_node(n, full) */
			decay_va_pool_node(&g_node_table[v[0]], v[1] != 0);
			op_result_ok();
			break;
		case 'X': /* purge_vmap_node(n) direct */
			purge_vmap_node(&g_node_table[v[0]].purge_work);
			op_result_ok();
			break;
		case 'Y': /* preload_this_cpu_lock(cpu) */
			current_cpu = (int)v[0];
			preload_this_cpu_lock(&free_vmap_area_lock,
					      GFP_KERNEL, 0);
			op_result_ok();
			break;
		case 'B': { /* node_pool_add_va(n, id|LAST) — ORPHAN only */
			int id = v[1] == LAST_SENTINEL ? g_last_id : (int)v[1];
			bool r;

			if (id < 0)
				printf("= -\n");
			else if (obj_state(id) != 5)
				op_result_skip();
			else {
				r = node_pool_add_va(&g_node_table[v[0]],
						     id_va(id));
				printf("= %d\n", r ? 1 : 0);
			}
			break;
		}
		case 'H': { /* node_pool_del_va(n size align vs ve) */
			struct vmap_area *va;

			va = node_pool_del_va(&g_node_table[v[0]], v[1], v[2],
					      v[3], v[4]);
			if (va) {
				g_last_id = va_id(va);
				printf("= %d\n", g_last_id);
			} else {
				printf("= -\n");
			}
			break;
		}
		case 'R': /* full state reset (scenario boundary) */
			oracle_init();
			op_result_ok();
			break;
		case 'K': /* cache fail knob */
			g_cache.fail_knob = (unsigned int)v[0];
			op_result_ok();
			break;
		case 'J': { /* script ne_fit_preload[cpu] = id|LAST|CLEAR
			     * — an id must be ORPHAN (the slot holds a
			     * spare object; the NE split consumes it) */
			if (v[1] == CLEAR_SENTINEL) {
				ne_fit_preload_node[v[0]] = NULL;
			} else {
				int id = v[1] == LAST_SENTINEL ? g_last_id : (int)v[1];

				if (id < 0 || obj_state(id) != 5) {
					op_result_skip();
					break;
				}
				ne_fit_preload_node[v[0]] = id_va(id);
			}
			op_result_ok();
			break;
		}
		case 'P': /* script notifier freed */
			g_notifier_freed = (long)v[0];
			op_result_ok();
			break;
		case 'G': /* encode_vn_id */
			printf("= %u\n", encode_vn_id((unsigned int)v[0]));
			break;
		case 'N': /* decode_vn_id */
			printf("= %u\n", decode_vn_id((unsigned int)v[0]));
			break;
		default:
			fprintf(stderr, "FATAL: unknown op %s\n", t[0]);
			return 2;
		}
		fflush(stdout);
		dump_state();
	}
	fclose(corpus);
	return 0;
}
