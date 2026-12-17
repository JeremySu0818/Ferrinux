/* M-B.13d.1 SLUB init-chain oracle harness.
 *
 * Compiles the UNMODIFIED frozen fragments (out/oracle_generated.c,
 * #included below) over the reference config (linux-stable v7.3.9
 * d88db0afbbce), runs the shared scenario corpus, and emits the
 * K/L/N/H/R/O/V/Q dump records for the byte-diff against the Rust
 * mirror (rust/slub/). Design: docs/design/x86-memory-slice.md §3.14.
 *
 * DESIGN BOUNDARY: only FUNCTIONS are frozen fragments (the generator
 * extracts them verbatim). Structs/enums/macros/trivial environment are
 * harness copies/stubs with citations — compile-verified against the
 * fragments (any drift that breaks the fragments fails the build loudly).
 *
 * Config (reference .config): SLUB_DEBUG=y, NUMA=y, SMP=y, 64BIT=y,
 * X86=y, ZONE_DMA/DMA32=y, SYSFS=y, DEBUG_FS=y, SLAB_MERGE_DEFAULT=y;
 * MEMCG/SLAB_OBJ_EXT/SLUB_STATS/SLAB_BUCKETS/FREELIST_RANDOM/
 * FREELIST_HARDENED/HARDENED_USERCOPY/KASAN/KFENCE/SLUB_TINY/
 * DEBUG_OBJECTS/FAILSLAB/LOCKDEP/SLUB_DEBUG_ON/DEBUG_VM: off. Runtime
 * debug (__slub_debug_enabled) is FALSE (SLUB_DEBUG_ON off, no
 * slub_debug=) → the debug branches are runtime-inert for the default
 * caches (the geometry is unchanged — verified §3.14).
 *
 * Buddy backend: deterministic FIFO (design §3.14 §4) — per-(zone,
 * order, mt) queues over the seeded pfns, served in list-head
 * (chronological) order to align the pfn sequence (hence the object
 * addresses) with the Rust mirror's get_page_from_freelist. The buddy
 * fidelity itself is covered by the buddy-alloc/buddy-free oracles +
 * the c.1-c.4 pins; this oracle focuses on the SLUB logic.
 */

#include <errno.h>
#include <limits.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

/* ------------------------------------------------------------------ */
/* Macro stubs (kernel environment — the fragments' compile surface).   */
/* ------------------------------------------------------------------ */

#define __force
#define __bitwise
#define __must_check
#define __maybe_unused	__attribute__((unused))
#undef __always_inline
#define __always_inline	inline __attribute__((always_inline))
#define __noreturn	__attribute__((noreturn))
#define __printf(a, b)	__attribute__((format(printf, a, b)))
#define noinline	__attribute__((noinline))
#define __init
#define __initdata
#define __initconst
#define __ro_after_init
#define __ref
#define __refdata
#define __meminit
#define __randomize_layout
#define ____cacheline_aligned
#define ____cacheline_aligned_in_smp

#define likely(x)   (x)
#define unlikely(x) (x)
#define ARRAY_SIZE(arr) (sizeof(arr) / sizeof((arr)[0]))
#define BIT(x) (1UL << (x))
#define BITS_PER_LONG 64			/* x86-64 */
#define MAX_NUMNODES (1 << 6)		/* nodemask_types.h:13 */

#define BUILD_BUG_ON(x) ((void)sizeof(char[1 - 2 * !!(x)]))
#define BUG_ON(x)                                                              \
	do {                                                                   \
		if (x) {                                                        \
			fprintf(stderr, "BUG_ON(%s) at %s:%d\n", #x,            \
				__FILE__, __LINE__);                           \
			abort();                                               \
		}                                                              \
	} while (0)

/* DEBUG_VM unset (reference .config) — the VM_* assertions are inert. */
#define VM_BUG_ON(x)               do { } while (0)
#define VM_BUG_ON_PAGE(c, p)       do { } while (0)
#define VM_WARN(x, ...)            do { } while (0)
#define VM_WARN_ON(x)              do { } while (0)
#define VM_WARN_ONCE(c, ...)       do { } while (0)
#define VM_WARN_ON_ONCE(x)         do { } while (0)
#define WARN_ON(x)                 do { } while (0)
#define WARN_ON_ONCE(x)            do { } while (0)
#define lockdep_assert_held(x)     do { } while (0)
#define slab_lockdep_assert_held(x) do { } while (0)

/* The "SLUB:" banner + the init-chain prints: the harness captures the
 * observable STATE via the dump records, not the console text (the
 * golden "SLUB:" line position is the M-B.13e payload domain). */
#define pr_info(fmt, ...)          do { } while (0)
#define pr_cont(fmt, ...)          do { } while (0)
#define pr_warn(fmt, ...)          do { } while (0)
#define pr_err(fmt, ...)           do { } while (0)
#define pr_notice(fmt, ...)        do { } while (0)
#define pr_debug(fmt, ...)         do { } while (0)
#define printk(fmt, ...)           do { } while (0)
#define printk_once(fmt, ...)      do { } while (0)
#define printk_deferred(fmt, ...)  do { } while (0)

#define clamp(val, lo, hi) ((val) < (lo) ? (lo) : ((val) > (hi) ? (hi) : (val)))
#define clamp_t(t, v, lo, hi) ((t)(v) < (t)(lo) ? (t)(lo) : ((t)(v) > (t)(hi) ? (t)(hi) : (t)(v)))
#define min(a, b) ((a) < (b) ? (a) : (b))
#define max(a, b) ((a) > (b) ? (a) : (b))
#define min_t(t, a, b) ((t)(a) < (t)(b) ? (t)(a) : (t)(b))
#define max_t(t, a, b) ((t)(a) > (t)(b) ? (t)(a) : (t)(b))
#define MIN_T(t, a, b) min_t(t, a, b)
#define round_up(x, y) ((((x) - 1) | ((y) - 1)) + 1)
#define ALIGN(x, a) round_up(x, a)
#define ALIGN_DOWN(x, a) ((x) & ~((a) - 1))
#define IS_ALIGNED(x, a) (((x) & ((typeof(x))(a) - 1)) == 0)
#define DIV_ROUND_UP(n, d) (((n) + (d) - 1) / (d))

#define READ_ONCE(x)     (x)
#define WRITE_ONCE(x, v) ((x) = (v))
#define data_race(x)     (x)
#define ACCESS_ONCE(x)   (x)

/* Single-threaded BSP harness: the preemption/irq context is inert. */
#define smp_processor_id()      0
#define raw_smp_processor_id()  0
#define get_cpu()               0
#define put_cpu()               do { } while (0)
#define get_cpu_var(var)        (var)
#define put_cpu_var(var)        do { } while (0)
#define preempt_disable()       do { } while (0)
#define preempt_enable()        do { } while (0)
#define local_irq_save(x)       do { (x) = 0; } while (0)
#define local_irq_restore(x)    do { (void)(x); } while (0)
#define local_bh_disable()      do { } while (0)
#define local_bh_enable()       do { } while (0)

/* Single-threaded: the atomics reduce to plain ops (recorded — the
 * real kernel's atomicity is not observable in the single-threaded
 * oracle; the c.1 convention). */
typedef long atomic_long_t;
typedef int atomic_t;
#define atomic_long_set(v, n)	(*(v) = (n))
#define atomic_long_add(n, v)	(*(v) += (n))
#define atomic_long_inc(v)	(*(v) += 1)
#define atomic_long_dec(v)	(*(v) -= 1)
#define atomic_long_sub(n, v)	(*(v) -= (n))
#define atomic_long_read(v)	(*(v))
#define atomic_set(v, n)	(*(v) = (n))
#define atomic_read(v)		(*(v))

typedef uint64_t phys_addr_t;
typedef uint8_t  u8;
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint64_t u64;
typedef int8_t   s8;
typedef int16_t  s16;

#define PAGE_SHIFT 12
#define PAGE_SIZE  (1UL << PAGE_SHIFT)
#define PAGE_MASK  (~(PAGE_SIZE - 1))
#define NUMA_NO_NODE (-1)		/* numa.h:16 */

/* freeptr_t (include/linux/mm_types.h:701 — harness copy). */
typedef struct { unsigned long v; } freeptr_t;

/* ------------------------------------------------------------------ */
/* Config (reference .config pins; generate_oracle.py asserts the      */
/* IS_ENABLED set against the .config).                                 */
/* ------------------------------------------------------------------ */

#define CONFIG_SLUB               1
#define CONFIG_SLUB_DEBUG         1	/* =y — the ACTIVE counter/debug paths */
#define CONFIG_NUMA               1
#define CONFIG_SMP                1
#define CONFIG_X86                1
#define CONFIG_64BIT              1
#define CONFIG_ZONE_DMA           1
#define CONFIG_ZONE_DMA32         1
#define CONFIG_SYSFS              1
#define CONFIG_DEBUG_FS           1
#define CONFIG_SLAB_MERGE_DEFAULT 1
/* UNSET (reference .config): CONFIG_MEMCG, CONFIG_SLAB_OBJ_EXT,
 * CONFIG_SLUB_STATS, CONFIG_SLAB_BUCKETS, CONFIG_SLAB_FREELIST_RANDOM,
 * CONFIG_SLAB_FREELIST_HARDENED, CONFIG_HARDENED_USERCOPY, CONFIG_KASAN,
 * CONFIG_KASAN_GENERIC, CONFIG_KFENCE, CONFIG_SLUB_TINY,
 * CONFIG_DEBUG_OBJECTS, CONFIG_FAILSLAB, CONFIG_LOCKDEP,
 * CONFIG_SLUB_DEBUG_ON, CONFIG_DEBUG_VM, CONFIG_KMSAN, CONFIG_CMA,
 * CONFIG_MEMORY_HOTPLUG, CONFIG_COMPACTION (slab-irrelevant),
 * CONFIG_NUMA_BALANCING, CONFIG_MEM_ALLOC_PROFILING. */

/* IS_ENABLED(option) = _enabled_##option (the generator's contract). */
#define IS_ENABLED(option) _enabled_##option
#define _enabled_CONFIG_MEMCG          0
#define _enabled_CONFIG_SLAB_BUCKETS   0
#define _enabled_CONFIG_SLAB_OBJ_EXT   0
#define _enabled_CONFIG_SLUB_TINY      0
#define _enabled_CONFIG_ZONE_DMA       1
#define _enabled_CONFIG_SLUB_DEBUG     1
#define _enabled_CONFIG_NUMA           1
#define _enabled_CONFIG_SMP            1
#define _enabled_CONFIG_64BIT          1
#define _enabled_CONFIG_X86            1
#define _enabled_CONFIG_SYSFS          1
#define _enabled_CONFIG_SLAB_MERGE_DEFAULT 1

/* kasan_reset_tag (CONFIG_KASAN off — identity; mm/kasan). */
#define kasan_reset_tag(x) (x)
/* ------------------------------------------------------------------ */
/* Enums + struct models (harness copies of the frozen definitions —   */
/* citations inline; compile-verified against the fragments).          */
/* ------------------------------------------------------------------ */

/* enum _slab_flag_bits (include/linux/slab.h:26 — verbatim; the
 * #ifdefs resolve per the config above: _SLAB_HWCACHE_ALIGN=4,
 * _SLAB_NO_SHEAVES=17 → the boot-cache flags 0x20010, matching the
 * mirror's BOOT_CACHE_FLAGS). */
enum _slab_flag_bits {
	_SLAB_CONSISTENCY_CHECKS,
	_SLAB_RED_ZONE,
	_SLAB_POISON,
	_SLAB_KMALLOC,
	_SLAB_HWCACHE_ALIGN,
	_SLAB_CACHE_DMA,
	_SLAB_CACHE_DMA32,
	_SLAB_STORE_USER,
	_SLAB_PANIC,
	_SLAB_TYPESAFE_BY_RCU,
	_SLAB_TRACE,
#ifdef CONFIG_DEBUG_OBJECTS
	_SLAB_DEBUG_OBJECTS,
#endif
	_SLAB_NOLEAKTRACE,
	_SLAB_NO_MERGE,
#ifdef CONFIG_FAILSLAB
	_SLAB_FAILSLAB,
#endif
#ifdef CONFIG_MEMCG
	_SLAB_ACCOUNT,
	_SLAB_MAY_ACCOUNT,
#endif
#ifdef CONFIG_KASAN_GENERIC
	_SLAB_KASAN,
#endif
	_SLAB_NO_USER_FLAGS,
#ifdef CONFIG_KFENCE
	_SLAB_SKIP_KFENCE,
#endif
#ifndef CONFIG_SLUB_TINY
	_SLAB_RECLAIM_ACCOUNT,
#endif
	_SLAB_OBJECT_POISON,
	_SLAB_CMPXCHG_DOUBLE,
#ifdef CONFIG_SLAB_OBJ_EXT
	_SLAB_NO_OBJ_EXT,
#ifdef CONFIG_64BIT
	_SLAB_OBJ_EXT_IN_OBJ,
#endif
#endif
	_SLAB_NO_SHEAVES,
	_SLAB_FLAGS_LAST_BIT
};

typedef unsigned int __bitwise slab_flags_t;
#define __SLAB_FLAG_BIT(nr)	  ((slab_flags_t __force)(1U << (nr)))
#define __SLAB_FLAG_UNUSED	  ((slab_flags_t __force)(0U))

#define SLAB_CONSISTENCY_CHECKS  __SLAB_FLAG_BIT(_SLAB_CONSISTENCY_CHECKS)
#define SLAB_RED_ZONE		  __SLAB_FLAG_BIT(_SLAB_RED_ZONE)
#define SLAB_POISON		  __SLAB_FLAG_BIT(_SLAB_POISON)
#define SLAB_KMALLOC		  __SLAB_FLAG_BIT(_SLAB_KMALLOC)
#define SLAB_HWCACHE_ALIGN	  __SLAB_FLAG_BIT(_SLAB_HWCACHE_ALIGN)
#define SLAB_CACHE_DMA		  __SLAB_FLAG_BIT(_SLAB_CACHE_DMA)
#define SLAB_CACHE_DMA32	  __SLAB_FLAG_BIT(_SLAB_CACHE_DMA32)
#define SLAB_STORE_USER	  __SLAB_FLAG_BIT(_SLAB_STORE_USER)
#define SLAB_PANIC		  __SLAB_FLAG_BIT(_SLAB_PANIC)
#define SLAB_TYPESAFE_BY_RCU	  __SLAB_FLAG_BIT(_SLAB_TYPESAFE_BY_RCU)
#define SLAB_TRACE		  __SLAB_FLAG_BIT(_SLAB_TRACE)
#define SLAB_NOLEAKTRACE	  __SLAB_FLAG_BIT(_SLAB_NOLEAKTRACE)
#define SLAB_NO_MERGE		  __SLAB_FLAG_BIT(_SLAB_NO_MERGE)
#define SLAB_NO_USER_FLAGS	  __SLAB_FLAG_BIT(_SLAB_NO_USER_FLAGS)
#define SLAB_RECLAIM_ACCOUNT	  __SLAB_FLAG_BIT(_SLAB_RECLAIM_ACCOUNT)
#define __OBJECT_POISON	  __SLAB_FLAG_BIT(_SLAB_OBJECT_POISON) /* slub.c:315 */
#define SLAB_NO_SHEAVES	  __SLAB_FLAG_BIT(_SLAB_NO_SHEAVES)
/* The debug-flag mask (kmem_cache_debug_flags domain). SLAB_DEBUG_FLAGS
 * = the runtime-checkable debug flags (slab.h). */
#define SLAB_DEBUG_FLAGS	  (SLAB_CONSISTENCY_CHECKS | SLAB_RED_ZONE | \
				 SLAB_POISON | SLAB_STORE_USER)

enum add_mode {		  /* slub.c:358 */
	ADD_TO_HEAD,
	ADD_TO_TAIL,
};

/* enum kmalloc_cache_type (include/linux/slab.h:711 — verbatim; the
 * #ifdefs resolve per the config: ZONE_DMA=y → KMALLOC_DMA a distinct
 * type; MEMCG/SLAB_OBJ_EXT/SLUB_TINY off → the CGROUP/NO_OBJ_EXT
 * aliases + the KMALLOC_PARTITION_CACHES_NR=0 fallback. Values:
 * KMALLOC_NORMAL=0, KMALLOC_RECLAIM=1, KMALLOC_DMA=2,
 * NR_KMALLOC_TYPES=3). */
#define KMALLOC_PARTITION_CACHES_NR 0	/* slab.h:700 (PARTITION_RANDOM off) */
enum kmalloc_cache_type {
	KMALLOC_NORMAL = 0,
#ifndef CONFIG_ZONE_DMA
	KMALLOC_DMA = KMALLOC_NORMAL,
#endif
#ifndef CONFIG_MEMCG
	KMALLOC_CGROUP = KMALLOC_NORMAL,
#endif
#ifndef CONFIG_SLAB_OBJ_EXT
	KMALLOC_NO_OBJ_EXT = KMALLOC_NORMAL,
#endif
	KMALLOC_PARTITION_START = KMALLOC_NORMAL,
	KMALLOC_PARTITION_END =
		KMALLOC_PARTITION_START + KMALLOC_PARTITION_CACHES_NR,
#ifdef CONFIG_SLUB_TINY
	KMALLOC_RECLAIM = KMALLOC_NORMAL,
#else
	KMALLOC_RECLAIM,
#endif
#ifdef CONFIG_ZONE_DMA
	KMALLOC_DMA,
#endif
#ifdef CONFIG_MEMCG
	KMALLOC_CGROUP,
#endif
#ifdef CONFIG_SLAB_OBJ_EXT
	KMALLOC_NO_OBJ_EXT,
#endif
	NR_KMALLOC_TYPES
};

enum slab_state {		  /* mm/slab.h:389 */
	DOWN,			/* No slab functionality yet */
	PARTIAL,		/* kmem_cache_node available */
	UP,			/* caches usable, extras pending */
	FULL,			/* fully initialized */
};

/* container_of (include/linux/kernel.h — harness copy). */
#define container_of(ptr, type, member) \
	((type *)((char *)(ptr) - offsetof(type, member)))

/* struct list_head + the list primitives (include/linux/list.h — the
 * harness copies; the kernel's list_del poison writes are simplified to
 * the unlink (single-threaded; the fragments re-init before reuse —
 * recorded, the buddy-free precedent)). */
struct list_head {
	struct list_head *next, *prev;
};

#define LIST_HEAD(name)	  struct list_head name = LIST_HEAD_INIT(name)
#define LIST_HEAD_INIT(name)	  { &(name), &(name) }

static inline void INIT_LIST_HEAD(struct list_head *list)
{
	list->next = list;
	list->prev = list;
}

static inline void __list_add(struct list_head *new,
			      struct list_head *prev,
			      struct list_head *next)
{
	next->prev = new;
	new->next = next;
	new->prev = prev;
	prev->next = new;
}

static inline void list_add(struct list_head *new, struct list_head *head)
{
	__list_add(new, head, head->next);
}

static inline void list_add_tail(struct list_head *new,
				 struct list_head *head)
{
	__list_add(new, head->prev, head);
}

static inline void list_del(struct list_head *entry)
{
	entry->next->prev = entry->prev;
	entry->prev->next = entry->next;
}

static inline int list_empty(const struct list_head *head)
{
	return head->next == head;
}

static inline int list_is_singular(const struct list_head *head)
{
	return !list_empty(head) && head->next == head->prev;
}

#define list_entry(ptr, type, member) container_of(ptr, type, member)
#define list_first_entry(ptr, type, member) \
	list_entry((ptr)->next, type, member)
#define list_first_entry_or_null(ptr, type, member) \
	(!list_empty(ptr) ? list_first_entry(ptr, type, member) : NULL)
#define list_last_entry(ptr, type, member) \
	list_entry((ptr)->prev, type, member)

#define list_for_each(pos, head) \
	for (pos = (head)->next; pos != (head); pos = pos->next)
#define list_for_each_safe(pos, n, head) \
	for (pos = (head)->next, n = pos->next; pos != (head); \
	     pos = n, n = pos->next)
#define list_for_each_entry(pos, head, member)				\
	for (pos = list_first_entry(head, typeof(*pos), member);	\
	     &pos->member != (head);					\
	     pos = list_entry(pos->member.next, typeof(*pos), member))
#define list_for_each_entry_safe(pos, n, head, member)			\
	for (pos = list_first_entry(head, typeof(*pos), member),	\
	     n = list_entry(pos->member.next, typeof(*pos), member);	\
	     &pos->member != (head);					\
	     pos = n, n = list_entry(n->member.next, typeof(*pos), member))
#define list_for_each_entry_safe_reverse(pos, n, head, member)		\
	for (pos = list_last_entry(head, typeof(*pos), member),		\
	     n = list_entry(pos->member.prev, typeof(*pos), member);	\
	     &pos->member != (head);					\
	     pos = n, n = list_entry(n->member.prev, typeof(*pos), member))

/* struct freelist_counters (mm/slab.h:82 — verbatim; the slab's
 * freelist + the inuse/objects/frozen bitfields. system_has_freelist_aba
 * is NOT defined in the harness → only the first union member). */
struct freelist_counters {
	union {
		struct {
			void *freelist;
			union {
				unsigned long counters;
				struct {
					unsigned inuse:16;
					unsigned objects:15;
					unsigned frozen:1;
#ifdef CONFIG_64BIT
					unsigned obj_exts_in_object:1;
					unsigned obj_exts_needs_objcg:1;
#endif
				};
			};
		};
	};
};

/* memdesc_flags_t (the slab flags carrier — the harness models the nid
 * via the h_nid field below, so the carrier type is inert). */
typedef unsigned long memdesc_flags_t;

/* struct rcu_head (minimal — the slab union member; RCU is deferred,
 * the fragments do not exercise it in the init chain). */
struct rcu_head {
	struct rcu_head *next;
	void (*func)(struct rcu_head *);
};

/* struct llist_node / llist_head (the sheaf union member — minimal). */
struct llist_node {
	struct llist_node *next;
};

/* struct slab (mm/slab.h:116 — verbatim frozen fields + the harness
 * pfn-table additions h_pfn/h_order/h_nid/h_pfmemalloc — design
 * §3.14 §3: the harness models the slab state via the pfn-keyed table;
 * slab_address/slab_order/slab_nid/page_slab read these). */
struct slab {
	memdesc_flags_t flags;
	struct kmem_cache *slab_cache;
	union {
		struct {
			struct list_head slab_list;
			/* harness adaptation: the frozen `struct
			 * freelist_counters;` anonymous embedding is
			 * FLATTENED — GCC does not promote a named-type
			 * anonymous member (recorded). The members below
			 * are freelist_counters' first union member
			 * (freelist + the counters/bitfield union),
			 * layout-equivalent. The
			 * system_has_freelist_aba freelist_full_t member
			 * (the CMPXCHG-double path) is not modelled (the
			 * single-threaded oracle does not exercise it). */
			void *freelist;
			union {
				unsigned long counters;
				struct {
					unsigned inuse:16;
					unsigned objects:15;
					unsigned frozen:1;
#ifdef CONFIG_64BIT
					unsigned obj_exts_in_object:1;
					unsigned obj_exts_needs_objcg:1;
#endif
				};
			};
		};
		struct rcu_head rcu_head;
	};
	unsigned int __page_type;
	atomic_t __page_refcount;
#ifdef CONFIG_SLAB_OBJ_EXT
	unsigned long obj_exts;
#endif
	/* harness additions (pfn-table model): */
	unsigned long h_pfn;
	unsigned int  h_order;
	int	     h_nid;
	bool	     h_pfmemalloc;
};

/* struct page (harness minimal model — the buddy backend's return; the
 * fragments touch __SetPageSlab/page_slab/page_is_pfmemalloc only). */
struct page {
	unsigned long h_pfn;
	unsigned int  h_order;
	unsigned long h_flags;
};

#define PGTY_slab 0x03u		/* page_types.h — the slab page type */
#define H_PAGE_SLAB BIT(0)	/* harness flag: the page is a slab */

/* struct kobject (minimal — the CONFIG_SYSFS struct kmem_cache member;
 * the sysfs setup is NOT in the extracted set). */
struct kobject {
	void *h_placeholder;
};

/* ------------------------------------------------------------------ */
/* gfp model (include/linux/gfp_types.h — the bit enum + the GFP       */
/* combinations the fragments pass; gfp_zone/gfp_migratetype are the   */
/* harness simplifications below, in the buddy-backend stub section).  */
/* ------------------------------------------------------------------ */

typedef unsigned int __bitwise gfp_t;

/* the gfp bit enum (gfp_types.h:26-58 — the positions the fragments'
 * GFP_* combinations + the buddy zone/mt decode use). */
#define ___GFP_DMA_BIT	  0
#define ___GFP_HIGHMEM_BIT   1
#define ___GFP_DMA32_BIT	  2
#define ___GFP_MOVABLE_BIT   3
#define ___GFP_RECLAIMABLE_BIT 4
#define ___GFP_HIGH_BIT	  5
#define ___GFP_IO_BIT	  6
#define ___GFP_FS_BIT	  7
#define ___GFP_ZERO_BIT	  8
#define ___GFP_DIRECT_RECLAIM_BIT 10
#define ___GFP_KSWAPD_RECLAIM_BIT 11
#define ___GFP_WRITE_BIT	  12
#define ___GFP_NOWARN_BIT	  13
#define ___GFP_NORETRY_BIT	  16
#define ___GFP_COMP_BIT	  18
#define ___GFP_THISNODE_BIT  21
#define ___GFP_ACCOUNT_BIT   22

#define ___GFP_DMA	  BIT(___GFP_DMA_BIT)
#define ___GFP_HIGHMEM	  BIT(___GFP_HIGHMEM_BIT)
#define ___GFP_DMA32	  BIT(___GFP_DMA32_BIT)
#define ___GFP_MOVABLE	  BIT(___GFP_MOVABLE_BIT)
#define ___GFP_RECLAIMABLE BIT(___GFP_RECLAIMABLE_BIT)
#define ___GFP_HIGH	  BIT(___GFP_HIGH_BIT)
#define ___GFP_IO	  BIT(___GFP_IO_BIT)
#define ___GFP_FS	  BIT(___GFP_FS_BIT)
#define ___GFP_ZERO	  BIT(___GFP_ZERO_BIT)
#define ___GFP_DIRECT_RECLAIM BIT(___GFP_DIRECT_RECLAIM_BIT)
#define ___GFP_KSWAPD_RECLAIM  BIT(___GFP_KSWAPD_RECLAIM_BIT)
#define ___GFP_NOWARN	  BIT(___GFP_NOWARN_BIT)
#define ___GFP_COMP	  BIT(___GFP_COMP_BIT)

#define __GFP_DMA	  ((__force gfp_t)___GFP_DMA)
#define __GFP_HIGHMEM	  ((__force gfp_t)___GFP_HIGHMEM)
#define __GFP_DMA32	  ((__force gfp_t)___GFP_DMA32)
#define __GFP_MOVABLE	  ((__force gfp_t)___GFP_MOVABLE)
#define __GFP_RECLAIMABLE  ((__force gfp_t)___GFP_RECLAIMABLE)
#define __GFP_HIGH	  ((__force gfp_t)___GFP_HIGH)
#define __GFP_IO	  ((__force gfp_t)___GFP_IO)
#define __GFP_FS	  ((__force gfp_t)___GFP_FS)
#define __GFP_ZERO	  ((__force gfp_t)___GFP_ZERO)
#define __GFP_NOWARN	  ((__force gfp_t)___GFP_NOWARN)
#define __GFP_COMP	  ((__force gfp_t)___GFP_COMP)
#define __GFP_DIRECT_RECLAIM ((__force gfp_t)___GFP_DIRECT_RECLAIM)
#define __GFP_KSWAPD_RECLAIM ((__force gfp_t)___GFP_KSWAPD_RECLAIM)
#define __GFP_RECLAIM \
	((__force gfp_t)(___GFP_DIRECT_RECLAIM | ___GFP_KSWAPD_RECLAIM))

/* GFP_KERNEL / GFP_NOWAIT / GFP_ATOMIC (gfp_types.h:370-373). */
#define GFP_ATOMIC (__GFP_HIGH | __GFP_KSWAPD_RECLAIM)
#define GFP_KERNEL (__GFP_RECLAIM | __GFP_IO | __GFP_FS)
#define GFP_NOWAIT (__GFP_KSWAPD_RECLAIM | __GFP_NOWARN)
#define GFP_DMA	 __GFP_DMA

/* ------------------------------------------------------------------ */
/* Locks (single-threaded → outcome-inert; the trylock-success returns */
/* make the trylock-failure branches dead — recorded, design §3.14).   */
/* ------------------------------------------------------------------ */

#define __percpu

typedef struct spinlock     { int h_locked; } spinlock_t;
typedef struct local_trylock { int h_locked; } local_trylock_t;

#define spin_lock_init(l)	  (*(l) = (spinlock_t){ 0 })
#define spin_lock(l)		  do { } while (0)
#define spin_unlock(l)	  do { } while (0)
#define spin_lock_irq(l)	  do { } while (0)
#define spin_unlock_irq(l)	  do { } while (0)
#define spin_lock_irqsave(l, f)  do { (void)(f); } while (0)
#define spin_unlock_irqrestore(l, f) do { (void)(f); } while (0)
#define spin_trylock(l)	  (1)
#define spin_is_locked(l)	  (0)
#define local_trylock(l)	  (1)
#define local_lock(l)		  do { } while (0)
#define local_unlock(l)	  do { } while (0)
#define local_lock_irqsave(l, f) do { (void)(f); } while (0)
#define local_unlock_irqrestore(l, f) do { (void)(f); } while (0)

/* OO_SHIFT / OO_MASK (slub.c:309-310 — the order-objects encoding). */
#define OO_SHIFT 16
#define OO_MASK  ((1 << OO_SHIFT) - 1)

/* struct kmem_cache_order_objects (mm/slab.h:228). */
struct kmem_cache_order_objects {
	unsigned int x;
};

/* struct reciprocal_value (lib/reciprocal_value — the size-divide
 * helper; the harness models the shape, the fragments do not divide
 * via it in the init chain). */
struct reciprocal_value {
	u32 m;
	u8  sh1, sh2;
};

/* Forward declarations (the struct graph is cyclic: slab_sheaf ↔
 * kmem_cache). */
struct kmem_cache;
struct kmem_cache_node;

/* struct slab_sheaf (slub.c:430 — verbatim). */
struct slab_sheaf {
	union {
		struct rcu_head rcu_head;
		struct list_head barn_list;
		struct llist_node llnode;
		struct {
			unsigned int capacity;
			bool pfmemalloc;
		};
	};
	struct kmem_cache *cache;
	unsigned int size;
	int node;
	void *objects[];
};

/* struct node_barn (slub.c:421 — verbatim). */
struct node_barn {
	spinlock_t lock;
	struct list_head sheaves_full;
	struct list_head sheaves_empty;
	struct slab_sheaf *sheaf_partial;
	unsigned int nr_full;
	unsigned int nr_empty;
};

/* struct slub_percpu_sheaves (slub.c:448 — verbatim). */
struct slub_percpu_sheaves {
	local_trylock_t lock;
	struct slab_sheaf *main;
	struct slab_sheaf *spare;
	struct slab_sheaf *rcu_free;
};

/* struct kmem_cache_node (slub.c:458 — verbatim; the SLUB_DEBUG fields
 * are COMPILED (CONFIG_SLUB_DEBUG=y): nr_slabs/total_objects/full). */
struct kmem_cache_node {
	spinlock_t list_lock;
	unsigned long nr_partial;
	struct list_head partial;
	atomic_long_t nr_slabs;
	atomic_long_t total_objects;
	struct list_head full;
};

/* struct kmem_cache_per_node_ptrs (mm/slab.h:232). */
struct kmem_cache_per_node_ptrs {
	struct node_barn *barn;
	struct kmem_cache_node *node;
};

/* struct kmem_cache (mm/slab.h:240 — verbatim; the #ifdefs resolve per
 * the config above: SYSFS/NUMA on, the debug/hardened/stats off). */
struct kmem_cache {
	struct slub_percpu_sheaves __percpu *cpu_sheaves;
	slab_flags_t flags;
	unsigned long min_partial;
	unsigned int size;
	unsigned int object_size;
	struct reciprocal_value reciprocal_size;
	unsigned int offset;
	unsigned int sheaf_capacity;
	struct kmem_cache_order_objects oo;
	struct kmem_cache_order_objects min;
	gfp_t allocflags;
	int refcount;
	void (*ctor)(void *object);
	unsigned int inuse;
	unsigned int align;
	unsigned int red_left_pad;
	const char *name;
	struct list_head list;
#ifdef CONFIG_SYSFS
	struct kobject kobj;
#endif
#ifdef CONFIG_SLAB_FREELIST_HARDENED
	unsigned long random;
#endif
#ifdef CONFIG_NUMA
	unsigned int remote_node_defrag_ratio;
#endif
#ifdef CONFIG_SLAB_FREELIST_RANDOM
	unsigned int *random_seq;
#endif
#ifdef CONFIG_KASAN_GENERIC
	struct kasan_cache kasan_info;
#endif
#ifdef CONFIG_HARDENED_USERCOPY
	unsigned int useroffset;
	unsigned int usersize;
#endif
#ifdef CONFIG_SLUB_STATS
	struct kmem_cache_stats __percpu *cpu_stats;
#endif
	struct kmem_cache_per_node_ptrs per_node[MAX_NUMNODES];
};

/* struct kmem_cache_args (include/linux/slab.h:297 — the fields the
 * fragments touch: align/useroffset/usersize/freeptr_offset/
 * use_freeptr_offset/ctor). */
struct kmem_cache_args {
	unsigned int align;
	unsigned int useroffset;
	unsigned int usersize;
	unsigned int freeptr_offset;
	bool use_freeptr_offset;
	void (*ctor)(void *);
};

/* struct slab_obj_iter (slub.c:239 — verbatim; the FREELIST_RANDOM
 * fields are off). */
struct slab_obj_iter {
	unsigned long pos;
	void *start;
};

/* ------------------------------------------------------------------ */
/* KMALLOC tables (mm/slab_common.c — harness copies).                 */
/* ------------------------------------------------------------------ */

#define KMALLOC_SHIFT_HIGH	(PAGE_SHIFT + 1)	/* 13 */
#define KMALLOC_SHIFT_MAX	(MAX_PAGE_ORDER + PAGE_SHIFT)
#define MAX_PAGE_ORDER		10			/* mmzone.h:31 */
#define KMALLOC_MAX_SIZE	(1UL << KMALLOC_SHIFT_MAX)
#define KMALLOC_MAX_CACHE_SIZE	(1UL << KMALLOC_SHIFT_HIGH)
#define KMALLOC_MAX_ORDER	(KMALLOC_SHIFT_MAX - PAGE_SHIFT)
#ifndef KMALLOC_SHIFT_LOW
#define KMALLOC_SHIFT_LOW	3
#endif
#ifndef KMALLOC_MIN_SIZE
#define KMALLOC_MIN_SIZE	(1 << KMALLOC_SHIFT_LOW)
#endif
#define ARCH_KMALLOC_MINALIGN	__alignof__(unsigned long long) /* 8 */

typedef struct kmem_cache *kmem_buckets[KMALLOC_SHIFT_HIGH + 1];

/* kmalloc_info[] (slab_common.c:888 — the INIT_KMALLOC_INFO pattern;
 * the names: NORMAL "kmalloc-<sz>", RECLAIM "kmalloc-rcl-<sz>"
 * (SLUB_TINY off), DMA "dma-kmalloc-<sz>" (ZONE_DMA on); CGROUP/
 * PARTITION/NO_OBJ_EXT empty per the config). */
struct kmalloc_info_struct {
	const char *name[NR_KMALLOC_TYPES];
	unsigned int size;
};

#define KMALLOC_DMA_NAME(sz)	.name[KMALLOC_DMA] = "dma-kmalloc-" #sz,
#define KMALLOC_CGROUP_NAME(sz)	/* CONFIG_MEMCG off */
#define KMALLOC_RCL_NAME(sz)	.name[KMALLOC_RECLAIM] = "kmalloc-rcl-" #sz,

#define INIT_KMALLOC_INFO(__size, __short_size)			\
{									\
	.name[KMALLOC_NORMAL]  = "kmalloc-" #__short_size,		\
	KMALLOC_RCL_NAME(__short_size)				\
	KMALLOC_CGROUP_NAME(__short_size)			\
	KMALLOC_DMA_NAME(__short_size)				\
	.size = __size,						\
}

const struct kmalloc_info_struct kmalloc_info[] = {
	INIT_KMALLOC_INFO(0, 0),
	INIT_KMALLOC_INFO(96, 96),
	INIT_KMALLOC_INFO(192, 192),
	INIT_KMALLOC_INFO(8, 8),
	INIT_KMALLOC_INFO(16, 16),
	INIT_KMALLOC_INFO(32, 32),
	INIT_KMALLOC_INFO(64, 64),
	INIT_KMALLOC_INFO(128, 128),
	INIT_KMALLOC_INFO(256, 256),
	INIT_KMALLOC_INFO(512, 512),
	INIT_KMALLOC_INFO(1024, 1k),
	INIT_KMALLOC_INFO(2048, 2k),
	INIT_KMALLOC_INFO(4096, 4k),
	INIT_KMALLOC_INFO(8192, 8k),
	INIT_KMALLOC_INFO(16384, 16k),
	INIT_KMALLOC_INFO(32768, 32k),
	INIT_KMALLOC_INFO(65536, 64k),
	INIT_KMALLOC_INFO(131072, 128k),
	INIT_KMALLOC_INFO(262144, 256k),
	INIT_KMALLOC_INFO(524288, 512k),
	INIT_KMALLOC_INFO(1048576, 1M),
	INIT_KMALLOC_INFO(2097152, 2M)
};

/* kmalloc_size_index[24] (slab_common.c:772 — the size/8 → idx table
 * for the non-power-of-two small sizes). */
u8 kmalloc_size_index[24] = {
	3, 4, 5, 5, 6, 6, 6, 6, 1, 1, 1, 1,
	7, 7, 7, 7, 2, 2, 2, 2, 2, 2, 2, 2
};

/* kmalloc_caches (slab_common.c:757 — runtime-filled, starts NULL). */
kmem_buckets kmalloc_caches[NR_KMALLOC_TYPES] = { };

/* ------------------------------------------------------------------ */
/* Tunables (slub.c:7662-7665 — the reference defaults; no slub= boot  */
/* params in the oracle).                                               */
/* ------------------------------------------------------------------ */

unsigned int slub_min_order = 0;
unsigned int slub_max_order = 3;	/* PAGE_ALLOC_COSTLY_ORDER (SLUB_TINY off) */
unsigned int slub_min_objects = 0;

#define L1_CACHE_SHIFT 6			/* CONFIG_X86_L1_CACHE_SHIFT=6 */
#define L1_CACHE_BYTES (1 << L1_CACHE_SHIFT)	/* 64 */
#define cache_line_size() L1_CACHE_BYTES

/* ------------------------------------------------------------------ */
/* Node masks (single node {0} — the slice's convention; NR_NODE_IDS=1) */
/* ------------------------------------------------------------------ */

#define NR_NODE_IDS 1
unsigned int nr_node_ids = NR_NODE_IDS;
unsigned int nr_online_nodes = 1;
int first_online_node = 0;
static inline int numa_node_id(void) { return 0; }

/* slab_nodes / slab_barn_nodes — the node masks the fragments iterate
 * (single node 0). The harness models them as a single-bit mask. */
#define HARNESS_NODE_MASK 1u		/* bit 0 set → node 0 */
static inline unsigned int harness_node_mask(void) { return HARNESS_NODE_MASK; }
#define slab_nodes harness_node_mask()
#define slab_barn_nodes harness_node_mask()

#define for_each_node_state(node, state) \
	for ((node) = 0; (node) < NR_NODE_IDS; (node)++)
#define for_each_online_node(node) \
	for ((node) = 0; (node) < nr_online_nodes; (node)++)
#define for_each_node_mask(node, mask) \
	for ((node) = 0; (node) < NR_NODE_IDS; (node)++)
#define for_each_kmem_cache_node(s, node, n) \
	for ((node) = 0; (node) < NR_NODE_IDS; (node)++)
#define node_set(node, mask) do { (void)(node); (void)(mask); } while (0)
#define node_isset(node, mask) ((mask) & (1u << (node)))

/* ------------------------------------------------------------------ */
/* Per-CPU (single-threaded BSP; the sheaf bootstrap allocates the     */
/* per-possible-CPU areas — the golden "CPUs=4" → 4 possible CPUs).   */
/* ------------------------------------------------------------------ */

#define NR_CPU_IDS 4
unsigned int nr_cpu_ids = NR_CPU_IDS;
static inline unsigned int num_possible_cpus(void) { return NR_CPU_IDS; }
#define for_each_possible_cpu(cpu) \
	for ((cpu) = 0; (cpu) < (int)nr_cpu_ids; (cpu)++)

/* per-cpu areas: the harness models them as contiguous arrays (the
 * real kernel's per-cpu offsets are not observable single-threaded). */
static void *harness_percpu_alloc(size_t size)
{
	return calloc(NR_CPU_IDS, size);
}
#define alloc_percpu(type) ((type *)harness_percpu_alloc(sizeof(type)))
#define free_percpu(ptr)   free(ptr)
#define per_cpu_ptr(ptr, cpu) \
	((typeof(ptr))((char *)(ptr) + (cpu) * sizeof(*(ptr))))
#define this_cpu_ptr(ptr)  per_cpu_ptr(ptr, 0)
#define local_trylock_init(l) (*(l) = (local_trylock_t){ 0 })

/* ------------------------------------------------------------------ */
/* Zone / migratetype (the buddy FIFO's decode domain — the slice's    */
/* single-node, zone layout).                                          */
/* ------------------------------------------------------------------ */

enum zone_type {
	ZONE_DMA,
	ZONE_DMA32,
	ZONE_NORMAL,
	ZONE_HIGHMEM,
	ZONE_MOVABLE,
	__MAX_NR_ZONES
};
#define MAX_NR_ZONES ZONE_MOVABLE

enum migratetype {
	MIGRATE_UNMOVABLE,
	MIGRATE_MOVABLE,
	MIGRATE_RECLAIMABLE,
	MIGRATE_PCPTYPES,
	MIGRATE_HIGHATOMIC = MIGRATE_PCPTYPES,
	MIGRATE_ISOLATE,
	MIGRATE_CMA,
	MIGRATE_TYPES
};

/* gfp_zone / gfp_migratetype — harness simplifications (the real
 * gfp_zone uses the GFP_ZONE_TABLE; for the init chain's GFP_KERNEL/
 * NOWAIT/ATOMIC — no DMA/HIGHMEM/DMA32/MOVABLE/RECLAIMABLE bits — both
 * reduce to ZONE_NORMAL / MIGRATE_UNMOVABLE). Recorded. */
static inline enum zone_type gfp_zone(gfp_t flags)
{
	if (flags & __GFP_DMA)
		return ZONE_DMA;
	if (flags & __GFP_DMA32)
		return ZONE_DMA32;
	if (flags & __GFP_HIGHMEM)
		return ZONE_HIGHMEM;
	return ZONE_NORMAL;
}
static inline int gfp_migratetype(gfp_t flags)
{
	if (flags & __GFP_MOVABLE)
		return MIGRATE_MOVABLE;
	if (flags & __GFP_RECLAIMABLE)
		return MIGRATE_RECLAIMABLE;
	return MIGRATE_UNMOVABLE;
}

#define ALLOC_DEFAULT 0		/* the alloc-context default (slab.h) */
#define SLAB_ALLOC_DEFAULT 0x00
#define SLAB_ALLOC_NOLOCK  0x01
#define SLAB_ALLOC_NEW_SLAB 0x02
#define SLAB_ALLOC_NO_RECURSE 0x04
#define SLAB_ALLOC_NO_OBJ_EXT 0x08

/* ------------------------------------------------------------------ */
/* Buddy backend — the deterministic FIFO (design §3.14 §4). Per       */
/* (zone, order, migratetype) queues over the seeded pfns, served in   */
/* list-head (chronological push) order to align the pfn sequence (hence */
/* the object addresses) with the Rust mirror's get_page_from_freelist. */
/* The buddy fidelity itself is the buddy-alloc/buddy-free oracles'    */
/* domain; this FIFO is the SLUB oracle's opaque page source.          */
/* ------------------------------------------------------------------ */

#define ORACLE_MAX_ORDER 12	/* the seeded/requested orders (the golden Order=0-3 + headroom) */
#define ORACLE_MAX_PFN   (1u << 20)

#define ORACLE_SEED_MAX 128	/* the max seeded blocks per queue */

struct buddy_queue {
	unsigned long pfns[ORACLE_SEED_MAX];
	unsigned int head, count;
};
struct buddy_fifo {
	struct buddy_queue q[__MAX_NR_ZONES][ORACLE_MAX_ORDER + 1]
			    [MIGRATE_TYPES];
};
static struct buddy_fifo harness_buddy;

/* the seed push (the scenario runner's B records call this) — the
 * list-head (chronological push) order the mirror's get_page_from_
 * freelist serves (design §3.14 §4). */
static void harness_buddy_seed(enum zone_type zone, unsigned int order,
			       enum migratetype mt, unsigned long pfn)
{
	struct buddy_queue *q = &harness_buddy.q[zone][order][mt];

	if (order > ORACLE_MAX_ORDER) {
		fprintf(stderr, "FATAL: buddy seed order %u > %d\n",
			order, ORACLE_MAX_ORDER);
		abort();
	}
	if (q->count >= ORACLE_SEED_MAX) {
		fprintf(stderr, "FATAL: buddy seed overflow (zone %d order %u mt %d)\n",
			(int)zone, order, mt);
		abort();
	}
	q->pfns[(q->head + q->count) % ORACLE_SEED_MAX] = pfn;
	q->count++;
}

/* the FIFO pop — the list-head (chronological) serve. Returns the pfn
 * or (unsigned long)-1 if the queue is empty. */
static unsigned long harness_buddy_pop(enum zone_type zone,
				       unsigned int order,
				       enum migratetype mt)
{
	struct buddy_queue *q = &harness_buddy.q[zone][order][mt];
	unsigned long pfn;

	if (order > ORACLE_MAX_ORDER || q->count == 0)
		return (unsigned long)-1;
	pfn = q->pfns[q->head];
	q->head = (q->head + 1) % ORACLE_SEED_MAX;
	q->count--;
	return pfn;
}

/* ------------------------------------------------------------------ */
/* The slab pfn-table (design §3.14 §3): pfn → struct slab. The        */
/* harness models the slab state here; slab_address/slab_order/slab_nid */
/* read the h_* fields.                                                */
/* ------------------------------------------------------------------ */

static struct slab *harness_slab_table[ORACLE_MAX_PFN];

static struct slab *harness_slab_for_pfn(unsigned long pfn,
					 unsigned int order, int node)
{
	struct slab *s = harness_slab_table[pfn];
	if (!s) {
		s = calloc(1, sizeof(*s));
		s->h_pfn = pfn;
		s->h_order = order;
		s->h_nid = (node < 0) ? 0 : node;
		INIT_LIST_HEAD(&s->slab_list);
		harness_slab_table[pfn] = s;
	}
	return s;
}

/* the buddy alloc entry points (alloc_slab_page's three branches). */
static struct page *harness_alloc_frozen(gfp_t flags, int node,
					 unsigned int order)
{
	unsigned long pfn = harness_buddy_pop(gfp_zone(flags), order,
					      gfp_migratetype(flags));
	struct page *page;
	if (pfn == (unsigned long)-1)
		return NULL;
	harness_slab_for_pfn(pfn, order, node);
	page = calloc(1, sizeof(*page));
	page->h_pfn = pfn;
	page->h_order = order;
	return page;
}

struct page *alloc_frozen_pages(gfp_t flags, unsigned int order)
{
	return harness_alloc_frozen(flags, NUMA_NO_NODE, order);
}
struct page *alloc_frozen_pages_nolock(gfp_t flags, int node,
				       unsigned int order)
{
	return harness_alloc_frozen(flags, node, order);
}
struct page *__alloc_frozen_pages(gfp_t flags, unsigned int order, int node,
				  void *alloc_ctx, unsigned int alloc_flags)
{
	(void)alloc_ctx;
	(void)alloc_flags;
	return harness_alloc_frozen(flags, node, order);
}
void free_frozen_pages(struct page *page, unsigned int order)
{
	(void)page;
	(void)order;
}

/* the page metadata (alloc_slab_page's touch surface). */
#define __SetPageSlab(page) ((page)->h_flags |= H_PAGE_SLAB)
static inline struct slab *page_slab(const struct page *page)
{
	return harness_slab_table[((struct page *)page)->h_pfn];
}
static inline bool page_is_pfmemalloc(const struct page *page)
{
	(void)page;
	return false;	/* the harness does not use the pfmemalloc reserves */
}
static inline void slab_set_pfmemalloc(struct slab *slab)
{
	slab->h_pfmemalloc = true;
}

/* ------------------------------------------------------------------ */
/* Slab helpers (the pfn-table model — design §3.14 §3).               */
/* ------------------------------------------------------------------ */

static inline void *slab_address(const struct slab *slab)
{
	return (void *)(slab->h_pfn << PAGE_SHIFT);
}
static inline int slab_order(const struct slab *slab)
{
	return slab->h_order;
}
static inline int slab_nid(const struct slab *slab)
{
	return slab->h_nid;
}

/* cache_has_sheaves (slab.h — SLUB_TINY off → s->sheaf_capacity). */
static inline bool cache_has_sheaves(struct kmem_cache *s)
{
	return !IS_ENABLED(CONFIG_SLUB_TINY) && s->sheaf_capacity;
}

/* is_kmalloc_cache (slab.h:468). */
static inline bool is_kmalloc_cache(struct kmem_cache *s)
{
	return (s->flags & SLAB_KMALLOC);
}

/* get_order (the page order for a byte size — the harness model: the
 * smallest n with PAGE_SIZE << n >= size). */
static inline unsigned int harness_get_order(unsigned long size)
{
	unsigned long n = PAGE_SIZE;
	unsigned int order = 0;
	while (n < size) {
		n <<= 1;
		order++;
	}
	return order;
}
#define get_order(x) harness_get_order(x)

/* struct_size (the flexible-array size — the harness model, no
 * overflow check; the harness sizes are small). */
#define struct_size(p, member, count) \
	(sizeof(*(p)) + (size_t)(count) * sizeof(*(p)->member))

/* ------------------------------------------------------------------ */
/* vmstat (the slab accounting — account_slab/unaccount_slab).         */
/* ------------------------------------------------------------------ */

static long harness_vmstat_slab_unreclaimable;
#define NR_SLAB_UNRECLAIMABLE_B harness_vmstat_slab_unreclaimable
static inline void account_slab(long nr_pages)
{
	harness_vmstat_slab_unreclaimable += nr_pages << PAGE_SHIFT;
}
static inline void unaccount_slab(long nr_pages)
{
	harness_vmstat_slab_unreclaimable -= nr_pages << PAGE_SHIFT;
}

/* ------------------------------------------------------------------ */
/* Debug / init stubs (the config-off + runtime-debug-off surface).    */
/* ------------------------------------------------------------------ */

/* SLUB_DEBUG_ON unset + no slub_debug= → the runtime debug is off. */
static inline bool __slub_debug_enabled(void) { return false; }
static inline bool kmem_cache_debug_flags(struct kmem_cache *s, slab_flags_t f)
{
	(void)s;
	(void)f;
	return false;
}
/* init_object (slub.c:1287 — no RED_ZONE/POISON for the default
 * caches → all three branches false → no-op). */
static inline void init_object(struct kmem_cache *s, void *object, u8 val)
{
	(void)s;
	(void)object;
	(void)val;
}
#define stat(s, item) do { } while (0)		/* SLUB_STATS off */
#define this_cpu_stat(s, item) do { } while (0)
#define dump_stack() do { } while (0)
#define hash_pointers_finalize(x) do { } while (0)
#define init_freelist_randomization() do { } while (0)
#define hotplug_node_notifier() do { } while (0)
#define debug_guardpage_minorder() 0
/* KASAN off — the kasan stubs are identity/no-ops. */
#define kasan_cache_create(s, psize, pflags) do { } while (0)
#define kasan_slab_alloc(s, x, flags, zero) (x)
#define kasan_has_integrated_init() false
#define kmsan_current() false

/* ------------------------------------------------------------------ */
/* Globals (the SLUB state the fragments reference).                   */
/* ------------------------------------------------------------------ */

static struct list_head slab_caches = LIST_HEAD_INIT(slab_caches);
enum slab_state slab_state = DOWN;
struct kmem_cache *kmem_cache;		/* the descriptor cache (boot) */

/* ------------------------------------------------------------------ */
/* KMALLOC stubs.                                                       */
/*                                                                      */
/* RECORD — THE ALIGNMENT CRUX (pending refinement): the mirror backs  */
/* the init chain's sheaf/barn kmalloc via sheaf::kmalloc_charge       */
/* (sheaf.rs:2167) = the ty/idx decode + the kmalloc-cache lookup +    */
/* the slab_alloc_node delegation (the kmalloc-cache slab allocation,  */
/* charging the buddy). The harness kmalloc stub below is a HEAP model */
/* (it does NOT yet reproduce the kmalloc-cache slab charging), so the */
/* init buddy consumption will not yet match the mirror's ic6 profile. */
/* Refining the kmalloc stub to the charging model (likely requiring   */
/* the alloc-path fragments) is the next dependency-ready task.        */
/* ------------------------------------------------------------------ */

#define GFP_SLAB_BUG_MASK (__GFP_HIGHMEM | __GFP_MOVABLE)

static inline gfp_t kmalloc_fix_flags(gfp_t flags)
{
	return flags & ~(__force gfp_t)GFP_SLAB_BUG_MASK;
}

static void *harness_heap_alloc(size_t size)
{
	void *p = calloc(1, size ? size : 1);
	if (!p) {
		fprintf(stderr, "FATAL: harness heap OOM (%zu)\n", size);
		abort();
	}
	return p;
}

void *kmalloc(size_t size, gfp_t flags)
{
	(void)flags;
	return harness_heap_alloc(size);
}
void *kmalloc_node(size_t size, gfp_t flags, int node)
{
	(void)flags;
	(void)node;
	return harness_heap_alloc(size);
}
void *kmalloc_flags(size_t size, gfp_t flags, unsigned int alloc_flags,
		    int node)
{
	(void)flags;
	(void)alloc_flags;
	(void)node;
	return harness_heap_alloc(size);
}
void kfree(void *p)
{
	free(p);
}
#define kzalloc(size, flags) kmalloc(size, (flags) | __GFP_ZERO)

/* kmem_cache_zalloc / kmem_cache_alloc_node — the cache-object alloc
 * (RECORD — heap model pending the charging refinement, same as the
 * kmalloc stubs above; the mirror charges these via the cache slab). */
void *kmem_cache_zalloc(struct kmem_cache *s, gfp_t flags)
{
	size_t sz = s ? s->object_size : sizeof(struct kmem_cache);
	(void)flags;
	return harness_heap_alloc(sz);
}
void *kmem_cache_alloc_node(struct kmem_cache *s, gfp_t flags, int node)
{
	size_t sz = s ? s->object_size : sizeof(struct kmem_cache);
	(void)flags;
	(void)node;
	return harness_heap_alloc(sz);
}

/* panic (the fail-loud halt — the boot-window outcome-halt faithfulness;
 * the golden window does not reach it). */
#define panic(fmt, ...)							\
	do {								\
		fprintf(stderr, "PANIC: " fmt "\n", ##__VA_ARGS__);	\
		abort();						\
	} while (0)

/* ------------------------------------------------------------------ */
/* Harness-environment stubs (the fragment compile surface — the       */
/* config-off no-ops + the small helpers; the complex ones (the        */
/* kmalloc index/order helpers, calculate_order) follow).              */
/* ------------------------------------------------------------------ */

/* the remaining gfp bits (the positions from the gfp_types.h enum). */
#define ___GFP_NOFAIL_BIT	  15
#define ___GFP_NOMEMALLOC_BIT 19
#define __GFP_NOFAIL	  ((__force gfp_t)BIT(___GFP_NOFAIL_BIT))
#define __GFP_NORETRY	  ((__force gfp_t)BIT(___GFP_NORETRY_BIT))
#define __GFP_NOMEMALLOC  ((__force gfp_t)BIT(___GFP_NOMEMALLOC_BIT))

/* gfp_allowed_mask — the harness allows all (no boot/suspend
 * restriction; the real default is ~0u). */
#define gfp_allowed_mask ((__force gfp_t)~0u)

#define ARCH_SLAB_MINALIGN __alignof__(unsigned long long) /* 8 */
static inline unsigned int arch_slab_minalign(void)
{
	return ARCH_SLAB_MINALIGN;
}

/* alloc_flags_allow_spinning (slab.h:38). */
static inline bool alloc_flags_allow_spinning(const unsigned int alloc_flags)
{
	return !(alloc_flags & SLAB_ALLOC_NOLOCK);
}

/* ilog2 (floor log2 — the harness model). */
static inline unsigned int harness_ilog2(unsigned long n)
{
	unsigned int r = 0;
	while (n >>= 1)
		r++;
	return r;
}
#define ilog2(n) harness_ilog2(n)

#define spin_trylock_irqsave(l, f) ((void)(f), 1)

/* setup_object (slub.c:2796 — setup_object_debug/kasan are config-off
 * no-ops/identity; the harness models the ctor call). */
static inline void *setup_object(struct kmem_cache *s, void *object)
{
	if (unlikely(s->ctor))
		s->ctor(object);
	return object;
}

/* fixup_red_left (slub.c:254 — kmem_cache_debug_flags off → p). */
static inline void *fixup_red_left(struct kmem_cache *s, void *p)
{
	if (kmem_cache_debug_flags(s, SLAB_RED_ZONE))
		p += s->red_left_pad;
	return p;
}

/* the node-partial state (slub.c:3582-3601 — the SL_partial bit is
 * debug/sysfs-only, not observable in the oracle → the bit-set/clear
 * are no-ops; the observable nr_partial is kept). */
static inline void slab_set_node_partial(struct slab *slab) { (void)slab; }
static inline void slab_clear_node_partial(struct slab *slab) { (void)slab; }
static inline void set_node_partial_state(struct kmem_cache_node *n,
					  struct slab *slab)
{
	slab_set_node_partial(slab);
	n->nr_partial++;
}
static inline void clear_node_partial_state(struct kmem_cache_node *n,
					    struct slab *slab)
{
	slab_clear_node_partial(slab);
	n->nr_partial--;
}

/* ------------------------------------------------------------------ */
/* The frozen fragments (unmodified — generate_oracle.py extracts them) */
/* ------------------------------------------------------------------ */
#include "oracle_generated.c"

/* ------------------------------------------------------------------ */
/* Minimal main (the compile + init-chain smoke test; the full scenario */
/* runner + the K/L/N/H/R/O/V/Q dump are the next increment).          */
/* ------------------------------------------------------------------ */

int main(int argc, char **argv)
{
	(void)argc;
	(void)argv;

	/* The ic6 seed layout (the c.4 chronological allocation order):
	 * 9 o0 blocks @ 1000..1008 + 6 o1 blocks @ 2000,2002,...,2010.
	 * (The buddy FIFO's multi-pfn ring is refined in the next
	 * increment; this seeds the queue heads for the smoke test.) */
	for (unsigned long pfn = 1000; pfn <= 1008; pfn++)
		harness_buddy_seed(ZONE_NORMAL, 0, MIGRATE_UNMOVABLE, pfn);
	for (int i = 0; i < 6; i++)
		harness_buddy_seed(ZONE_NORMAL, 1, MIGRATE_UNMOVABLE,
				   2000 + 2 * (unsigned)i);

	kmem_cache_init();

	printf("slab_state=%d (expect UP=%d)\n", slab_state, UP);
	printf("slab_caches empty=%d\n", list_empty(&slab_caches));
	printf("vmstat unreclaimable=%ld\n",
	       harness_vmstat_slab_unreclaimable);
	return 0;
}
