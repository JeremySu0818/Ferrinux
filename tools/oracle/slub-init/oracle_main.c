/* SPDX-License-Identifier: GPL-2.0-only */
/* M-B.13d.1 SLUB init-chain oracle harness.
 *
 * Compiles the UNMODIFIED frozen fragments (out/oracle_generated.c,
 * #included below) over the reference config (linux-stable v7.3.9
 * d88db0afbbce), runs the shared scenario corpus, and emits the
 * K/L/N/H/R/O/V/Q dump records for the byte-diff against the Rust
 * mirror (mm/slub/). Design: docs/design/x86-memory-slice.md §3.14.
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
#include <sys/mman.h>
#include <sys/wait.h>
#include <unistd.h>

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

/* slub.c:201-205 — __fastpath_inline (SLUB_TINY off → __always_inline;
 * the glibc sys/cdefs predefine guard — the buddy-oracle lesson). */
#ifndef __always_inline
#define __always_inline __attribute__((__always_inline__)) inline
#endif
#ifndef CONFIG_SLUB_TINY
#define __fastpath_inline __always_inline
#else
#define __fastpath_inline
#endif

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

/* include/linux/compiler.h — the compiler barrier (the frozen
 * __kmem_cache_do_shrink's "Do not reread slab->inuse" leg). */
#define barrier()                  __asm__ __volatile__("" ::: "memory")

/* DEBUG_VM unset (reference .config) — the VM_* assertions are inert. */
#define VM_BUG_ON(x)               do { } while (0)
#define VM_BUG_ON_PAGE(c, p)       do { } while (0)
#define VM_WARN(x, ...)            do { } while (0)
#define VM_WARN_ON(x)              do { } while (0)
#define VM_WARN_ONCE(c, ...)       do { } while (0)
#define VM_WARN_ON_ONCE(x)         do { } while (0)
/* Expression form — pcs_destroy uses `if (!WARN_ON(cond))` (slub.c:3127). */
#define WARN_ON(x)                 ({ int __ret_warn = !!(x); __ret_warn; })
#define WARN_ON_ONCE(x)            do { } while (0)
/* WARN_ONCE (the frozen kfree_nolock large_kmalloc leg, M-B.37): the
 * leg is corpus-unreachable (the J op frees only stack objects, which
 * are slab-backed); the print is a recorded reduction — the pin's
 * control flow (WARN_ONCE(...) THEN return) is the frozen body. */
#define WARN_ONCE(c, ...)          ({ int __w_once = !!(c); __w_once; })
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
/* guard(preempt)() (defer_free/defer_kfree_rcu, M-B.37): the scoped
 * preempt_disable/enable pair; the harness preempt bracket is a no-op
 * (the no-op preempt_disable/enable above; the Rust mirror models the
 * pair on cpus[].preempt_depth). glibc guard-name collision guarded
 * (the buddy-oracle lesson, header note). */
#ifndef guard
#define guard(x)                h_guard_noop
#endif
static inline void h_guard_noop(void) { }
/* Real IRQ mirror (the smp-closure locks): the harness CPU's
 * interrupts_enabled, masked/restored ONLY by the irqsave/irq lock
 * discipline (see the lock block). h_lk_* count the lock events. */
static int h_irqs_on = 1;
static unsigned long long h_lk_acquires, h_lk_declines, h_lk_irqwins;
#define local_irq_save(x)       do { (x) = (unsigned long)h_irqs_on; h_irqs_on = 0; } while (0)
#define local_irq_restore(x)    do { h_irqs_on = (int)(x); } while (0)
#define local_bh_disable()      do { } while (0)
/* irqs_disabled() (the __kfree_rcu_sheaf rcu_sheaves defer arm's gate,
 * slub.c:6293 — M-B.37): reads the same h_irqs_on the irqsave lock
 * discipline masks; the Y op scripts it at an op boundary (no
 * lock-internal masking straddles it). */
#define irqs_disabled()         (!h_irqs_on)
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
#define _enabled_CONFIG_SLAB_FREELIST_HARDENED 0
#define _enabled_CONFIG_HARDENED_USERCOPY    0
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
/* slab.h:207-211/250-252 — the config-off UNUSED forms (MEMCG/OBJ_EXT
 * off): the fragments reference them under runtime-dead IS_ENABLED
 * branches; UNUSED (0) is the compile-equivalent. M-B.13f.4b: the
 * SLAB_KASAN UNUSED form (slab.h:215-218 — KASAN_GENERIC off; the
 * slab_ksize fragment's dead branch). */
#define SLAB_ACCOUNT	  __SLAB_FLAG_UNUSED
#define SLAB_MAY_ACCOUNT	  __SLAB_FLAG_UNUSED
#define SLAB_NO_OBJ_EXT	  __SLAB_FLAG_UNUSED
#define SLAB_KASAN	  __SLAB_FLAG_UNUSED
/* The debug-flag mask (slab.h:492 — RED_ZONE | POISON | STORE_USER |
 * TRACE | CONSISTENCY_CHECKS). M-B.13f.2b reconciles the missing
 * SLAB_TRACE (the create-path SLAB_NEVER_MERGE references it). */
#define SLAB_DEBUG_FLAGS	  (SLAB_CONSISTENCY_CHECKS | SLAB_RED_ZONE | \
				 SLAB_POISON | SLAB_STORE_USER | SLAB_TRACE)
/* The create/merge masks (slab_common.c:50-55 / slab.h:485-495 — the
 * reference-config evaluation: SLAB_DEBUG_OBJECTS/FAILSLAB/OBJ_EXT_IN_OBJ/
 * ACCOUNT/MAY_ACCOUNT UNUSED (0); SLAB_TEMPORARY = SLAB_RECLAIM_ACCOUNT
 * alias — slab.h:246). M-B.13f.2b. */
#define SLAB_CORE_FLAGS	  (SLAB_HWCACHE_ALIGN | SLAB_CACHE_DMA | \
				 SLAB_CACHE_DMA32 | SLAB_PANIC | \
				 SLAB_TYPESAFE_BY_RCU | SLAB_NOLEAKTRACE | \
				 SLAB_RECLAIM_ACCOUNT | SLAB_NO_USER_FLAGS | \
				 SLAB_KMALLOC | SLAB_NO_MERGE)
#define SLAB_NEVER_MERGE	  (SLAB_DEBUG_FLAGS | SLAB_TYPESAFE_BY_RCU | \
				 SLAB_NOLEAKTRACE | SLAB_NO_MERGE)
#define SLAB_MERGE_SAME	  (SLAB_RECLAIM_ACCOUNT | SLAB_CACHE_DMA | \
				 SLAB_CACHE_DMA32)
#define SLAB_FLAGS_PERMITTED  (SLAB_CORE_FLAGS | SLAB_DEBUG_FLAGS)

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
#define list_for_each_entry_reverse(pos, head, member)			 \
	for (pos = list_last_entry(head, typeof(*pos), member);		 \
	     &pos->member != (head);					 \
	     pos = list_entry(pos->member.prev, typeof(*pos), member))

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

/* memdesc_flags_t (mm_types.h:38-41 — verbatim). */
typedef struct {
	unsigned long f;
} memdesc_flags_t;

/* enum slab_flags (slub.c:193-197 — verbatim; the PG_* positions from
 * page-flags.h:97-106: PG_locked=0, PG_active=8, PG_workingset=9). */
enum slab_flags {
	SL_locked = 0,		/* PG_locked */
	SL_partial = 9,		/* PG_workingset — Historical reasons */
	SL_pfmemalloc = 8,	/* PG_active — Historical reasons */
};

/* the bitops primitives (x86 bitops semantics; single-threaded →
 * outcome-inert — the mirror's recorded convention). */
static inline int harness_test_bit(int nr, const unsigned long *addr)
{
	return (*addr >> nr) & 1;
}
static inline void harness_set_bit(int nr, unsigned long *addr)
{
	*addr |= 1UL << nr;
}
static inline void harness_clear_bit(int nr, unsigned long *addr)
{
	*addr &= ~(1UL << nr);
}
#define test_bit(nr, addr)	harness_test_bit(nr, (const unsigned long *)(addr))
#define set_bit(nr, addr)	harness_set_bit(nr, (unsigned long *)(addr))
#define clear_bit(nr, addr)	harness_clear_bit(nr, (unsigned long *)(addr))
#define __clear_bit(nr, addr)	harness_clear_bit(nr, (unsigned long *)(addr))

/* struct rcu_head (minimal — the slab union member; RCU is deferred,
 * the fragments do not exercise it in the init chain). */
#define rcu_head callback_head
struct rcu_head {
	struct rcu_head *next;
	void (*func)(struct rcu_head *);
};

/* struct llist_node / llist_head (the sheaf union member — minimal). */
struct llist_node {
	struct llist_node *next;
};

/* M-B.37 (irq row): the lib/llist.h lockless discipline for the
 * deferred_percpu_work queues. llist_add PREPENDS and returns whether
 * the list WAS EMPTY (the pin's sole irq_work_queue gate,
 * slub.c:6566); llist_del_all DETACHES the whole list (the walk order
 * is most-recent-first — the pin's drain order). Single-threaded
 * harness: the kernel's lockless cmpxchg loops degenerate to plain
 * stores (the atomic_long_t model's precedent). */
struct llist_head {
	struct llist_node *first;
};

static inline bool llist_add(struct llist_node *new, struct llist_head *head)
{
	struct llist_node *first = head->first;

	new->next = first;
	head->first = new;
	return first == NULL;
}

static inline struct llist_node *llist_del_all(struct llist_head *head)
{
	struct llist_node *first = head->first;

	head->first = NULL;
	return first;
}

/* lib/llist.h — verbatim read side. */
#define llist_entry(ptr, type, member) container_of(ptr, type, member)

#define llist_for_each_safe(pos, n, first)			\
	for (pos = (first); pos && ({ n = pos->next; 1; }); pos = n)

/* include/linux/llist.h:126-127 — verbatim. */
#define member_address_is_nonnull(ptr, member)	\
	((uintptr_t)(ptr) + offsetof(typeof(*(ptr)), member) != 0)

/* include/linux/llist.h:202-206 — verbatim. */
#define llist_for_each_entry_safe(pos, n, node, member)			       \
	for (pos = llist_entry((node), typeof(*pos), member);		       \
	     member_address_is_nonnull(pos, member) &&			       \
	        (n = llist_entry(pos->member.next, typeof(*n), member), true); \
	     pos = n)

/* struct slab (mm/slab.h:116 — verbatim frozen fields + the harness
 * pfn-table additions h_pfn/h_order/h_nid — design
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
};

/* struct page (harness minimal model — the buddy backend's return; the
 * fragments touch __SetPageSlab/__ClearPageSlab/page_slab/
 * page_is_pfmemalloc + page->mapping (the __free_slab surface) + the
 * h_nid (the alloc_from_pcs node check — dead in the corpus) + the
 * pfn-table inverse (virt_to_page)). */
struct page {
	unsigned long h_pfn;
	unsigned int  h_order;
	unsigned long h_flags;
	void *mapping;
	int h_nid;
};

#define PGTY_slab 0x03u		/* page_types.h — the slab page type */
#define H_PAGE_SLAB BIT(0)	/* harness flag: the page is a slab */

/* struct kobject (include/linux/kobject.h — the CONFIG_SYSFS member of
 * struct kmem_cache; the sysfs setup is NOT in the extracted set — the
 * fragments never touch kobject's internals). SIZE-FAITHFUL
 * transcription: the descriptor-cache geometry (the kmem_cache cache's
 * object size = offsetof(per_node) + per-node ptrs) depends on the
 * kobject size — the reference binary's offsetof(per_node) = 184 (the
 * M-B.13b disassembly fact) requires kobject = 64 bytes:
 * name(8)+entry(16)+parent(8)+kset(8)+ktype(8)+sd(8)+kref(4)+bits(4). */
struct kref {
	unsigned int refcount;
};
struct kobject {
	const char		*name;
	struct list_head	entry;
	struct kobject		*parent;
	void			*kset;
	const void		*ktype;
	void			*sd;
	struct kref		kref;
	unsigned int		state_initialized:1;
	unsigned int		state_in_sysfs:1;
	unsigned int		state_add_uevent_sent:1;
	unsigned int		state_remove_uevent_sent:1;
	unsigned int		uevent_suppress:1;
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
#define ___GFP_RETRY_MAYFAIL_BIT 14
#define ___GFP_NOFAIL_BIT	  15
#define ___GFP_NORETRY_BIT	  16
#define ___GFP_MEMALLOC_BIT	  17
#define ___GFP_COMP_BIT	  18
#define ___GFP_NOMEMALLOC_BIT 19
#define ___GFP_HARDWALL_BIT	  20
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
#define ___GFP_RETRY_MAYFAIL BIT(___GFP_RETRY_MAYFAIL_BIT)
#define ___GFP_MEMALLOC	  BIT(___GFP_MEMALLOC_BIT)
#define ___GFP_NOMEMALLOC	  BIT(___GFP_NOMEMALLOC_BIT)
#define ___GFP_HARDWALL	  BIT(___GFP_HARDWALL_BIT)
#define ___GFP_THISNODE	  BIT(___GFP_THISNODE_BIT)
#define ___GFP_ACCOUNT	  BIT(___GFP_ACCOUNT_BIT)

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
#define __GFP_RETRY_MAYFAIL ((__force gfp_t)___GFP_RETRY_MAYFAIL)
#define __GFP_MEMALLOC	  ((__force gfp_t)___GFP_MEMALLOC)
#define __GFP_HARDWALL	  ((__force gfp_t)___GFP_HARDWALL)
#define __GFP_THISNODE	  ((__force gfp_t)___GFP_THISNODE)
#define __GFP_ACCOUNT	  ((__force gfp_t)___GFP_ACCOUNT)
/* gfp_types.h:96 — LOCKDEP off → the bit does not exist. */
#define __GFP_NOLOCKDEP	  0
#define __GFP_DIRECT_RECLAIM ((__force gfp_t)___GFP_DIRECT_RECLAIM)
#define __GFP_KSWAPD_RECLAIM ((__force gfp_t)___GFP_KSWAPD_RECLAIM)
#define __GFP_RECLAIM \
	((__force gfp_t)(___GFP_DIRECT_RECLAIM | ___GFP_KSWAPD_RECLAIM))

/* GFP_KERNEL / GFP_NOWAIT / GFP_ATOMIC (gfp_types.h:370-373). */
#define GFP_ATOMIC (__GFP_HIGH | __GFP_KSWAPD_RECLAIM)
#define GFP_KERNEL (__GFP_RECLAIM | __GFP_IO | __GFP_FS)
#define GFP_NOWAIT (__GFP_KSWAPD_RECLAIM | __GFP_NOWARN)
#define GFP_DMA	 __GFP_DMA
#define GFP_DMA32	 __GFP_DMA32

/* internal.h:146-155 — the mask sets (new_slab :388 / alloc_empty_sheaf
 * :480 consume them). */
#define GFP_RECLAIM_MASK (__GFP_RECLAIM|__GFP_HIGH|__GFP_IO|__GFP_FS|\
			__GFP_NOWARN|__GFP_RETRY_MAYFAIL|__GFP_NOFAIL|\
			__GFP_NORETRY|__GFP_MEMALLOC|__GFP_NOMEMALLOC|\
			__GFP_NOLOCKDEP)
#define GFP_CONSTRAINT_MASK (__GFP_HARDWALL|__GFP_THISNODE)

/* slub.c:2082-2084 — the OBJCGS clear mask. */
#define OBJCGS_CLEAR_MASK	(__GFP_DMA | __GFP_RECLAIMABLE | \
				__GFP_ACCOUNT | __GFP_NOFAIL | \
				__GFP_THISNODE | __GFP_COMP)

/* poison.h:41-42 — the red-zone fill values (init_object, gen :786). */
#define SLUB_RED_INACTIVE	0xbb
#define SLUB_RED_ACTIVE		0xcc

/* ------------------------------------------------------------------ */
/* Locks — REAL single-thread semantics (smp closure; supersedes the   */
/* no-op shims of design §3.14, which made the trylock-decline         */
/* branches dead). A trylock on a held lock returns 0 exactly as the   */
/* kernel does — the held state arises only through the harness's pre- */
/* hold ops (P/U), which simulate the holder the kernel declines. A    */
/* blocking acquire of a HELD lock, or an unlock of a not-held /       */
/* non-top lock, is a self-deadlock or discipline violation → fail     */
/* loud. The irqsave/irq forms mask the h_irqs_on mirror;              */
/* irqrestore restores the saved value. Locks classify per cache       */
/* (sheaf/barn/list); the per-scenario acquire/decline/nesting witness */
/* prints to stderr at child exit (the LOG evidence — never the dump,  */
/* which the Rust mirror must reproduce byte-for-byte).                */
/* ------------------------------------------------------------------ */

#define __percpu

typedef struct spinlock     { int h_locked; } spinlock_t;
typedef struct local_trylock { int h_locked; } local_trylock_t;

#define spin_lock_init(l)	  (*(l) = (spinlock_t){ 0 })
void h_spin_lock(spinlock_t *l, int line);
void h_spin_unlock(spinlock_t *l, int line);
void h_spin_lock_irq(spinlock_t *l, int line);
void h_spin_unlock_irq(spinlock_t *l, int line);
unsigned long h_spin_lock_irqsave(spinlock_t *l, int line);
void h_spin_unlock_irqrestore(spinlock_t *l, unsigned long f, int line);
int h_spin_trylock(spinlock_t *l, int line);
int h_spin_trylock_irqsave(spinlock_t *l, unsigned long *f, int line);
int h_local_trylock(local_trylock_t *l, int line);
int h_local_trylock_irqsave(local_trylock_t *l, unsigned long *f, int line);
unsigned long h_local_lock_irqsave(local_trylock_t *l, int line);
void h_local_lock(local_trylock_t *l, int line);
void h_local_unlock(local_trylock_t *l, int line);
void h_local_unlock_irqrestore(local_trylock_t *l, unsigned long f, int line);

#define spin_lock(l)		  h_spin_lock((l), __LINE__)
#define spin_unlock(l)	  h_spin_unlock((l), __LINE__)
#define spin_lock_irq(l)	  h_spin_lock_irq((l), __LINE__)
#define spin_unlock_irq(l)	  h_spin_unlock_irq((l), __LINE__)
#define spin_lock_irqsave(l, f)  do { (f) = h_spin_lock_irqsave((l), __LINE__); } while (0)
#define spin_unlock_irqrestore(l, f) h_spin_unlock_irqrestore((l), (f), __LINE__)
#define spin_trylock(l)	  h_spin_trylock((l), __LINE__)
#define spin_is_locked(l)	  (h_held_idx(l) >= 0)
/* the sheaf lock is a per-cpu member: the kernel's local_* macros take
 * the __percpu pointer and resolve the CURRENT cpu. Every call site
 * passes &s->cpu_sheaves->lock (slot 0 — lock is offset 0 of struct
 * slub_percpu_sheaves); H_PCS_LOCK shifts it to the h_cpu slot. */
#define H_PCS_LOCK(l)                                                          \
	((local_trylock_t *)((char *)(l) +                                     \
			     (size_t)h_cpu * sizeof(struct slub_percpu_sheaves)))
#define local_trylock(l)	  h_local_trylock(H_PCS_LOCK(l), __LINE__)
#define local_trylock_irqsave(l, f) h_local_trylock_irqsave(H_PCS_LOCK(l), &(f), __LINE__)
#define local_lock(l)		  h_local_lock(H_PCS_LOCK(l), __LINE__)
#define local_lock_irqsave(l, f) do { (f) = h_local_lock_irqsave(H_PCS_LOCK(l), __LINE__); } while (0)
#define local_unlock(l)	  h_local_unlock(H_PCS_LOCK(l), __LINE__)
#define local_unlock_irqrestore(l, f) h_local_unlock_irqrestore(H_PCS_LOCK(l), (f), __LINE__)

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
	unsigned int sheaf_capacity;	/* slab.h:355-384 (the sheaf field) */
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
/* slub.c:491-493 — verbatim semantics (the __n = get_node(__s, __node)
 * gate; the harness's earlier macro omitted the assignment + the NULL
 * gate — bootstrap (gen :985) and free_kmem_cache_nodes both consume
 * __n). */
#define for_each_kmem_cache_node(s, node, n) \
	for ((node) = 0; (node) < nr_node_ids; (node)++) \
		 if ((n = get_node(s, node)))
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
/* M-B.38 (flush row): the ONLINE cpu set (the pin's
 * for_each_online_cpu). All possible cpus boot online; the D op
 * clears the dead one (the pin runs the CPUHP_SLUB_DEAD teardown on
 * an already-offline cpu — flush/drain work must never be routed
 * there: the register's "dead CPUs are handled SEPARATELY"). T <cpu>
 * stays permissive (the corpus's per-cpu sheaf-identity switch — the
 * reclaim rc-* scenarios T a cpu they D'd; not an execution claim). */
static unsigned long h_cpu_online_mask = (1UL << NR_CPU_IDS) - 1;
#define for_each_online_cpu(cpu) \
	for ((cpu) = 0; (cpu) < nr_cpu_ids; (cpu)++) \
		if (h_cpu_online_mask & (1UL << (cpu)))

/* per-cpu areas: the harness models them as contiguous arrays (the
 * real kernel's per-cpu offsets are not observable single-threaded). */
static void *harness_percpu_alloc(size_t size)
{
	return calloc(NR_CPU_IDS, size);
}
#define alloc_percpu(type) ((type *)harness_percpu_alloc(sizeof(type)))
#define free_percpu(ptr)   free(ptr)
/* the current CPU (the smp corpus's T record switches it; the mirror's
 * counterpart indexes every per-cpu access by SlubState::current_cpu). */
static int h_cpu = 0;
/* M-B.38 (flush row): the kernel's per_cpu(var, cpu) variable accessor
 * (percpu-defs.h) over the harness slot arrays — the frozen
 * flush_all_cpus_locked/flush_rcu_sheaves_on_cache take
 * &per_cpu(slub_flush, cpu). */
static inline void *h_percpu_slot(void *base, size_t esz, unsigned int cpu)
{
	return (char *)base + (size_t)cpu * esz;
}
#define per_cpu(var, cpu) \
	(*(typeof(&var[0]))h_percpu_slot(&(var), sizeof(var[0]), (cpu)))
/* M-B.38: the DEFINE_PER_CPU ARRAY instances get this_cpu_ptr's
 * _Generic pattern — the frozen deferred_work_barrier calls
 * per_cpu_ptr(&deferred_percpu_work, cpu). The h_dpw_slot helper
 * (defined at the array) keeps every pre-array per_cpu_ptr use site
 * compiling (C11 type-checks the unselected _Generic arms). */
struct deferred_percpu_work;	/* the tag DEFINED below (env) */
static struct deferred_percpu_work *h_dpw_slot(unsigned int cpu);
#define per_cpu_ptr(ptr, cpu)                                       \
	_Generic((ptr),                                             \
		 struct deferred_percpu_work (*)[NR_CPU_IDS]:       \
			h_dpw_slot(cpu),                            \
		 default: ((typeof(ptr))                            \
			   ((char *)(ptr) + (cpu) * sizeof(*(ptr)))))
/* M-B.37 (irq row): the kernel's per-cpu VARIABLE accessor
 * (slub.c's DEFINE_PER_CPU instance deferred_percpu_work —
 * this_cpu_ptr(&deferred_percpu_work) receives the SLOT ARRAY, not
 * an alloc_percpu base). The kernel resolves this with compiler
 * builtin machinery; the harness dispatches by type: the array-symbol
 * form yields the acting cpu's slot directly, alloc_percpu pointers
 * keep the per_cpu_ptr arithmetic. */
#define this_cpu_ptr(ptr)                                     \
	_Generic((ptr),                                       \
		 struct deferred_percpu_work (*)[NR_CPU_IDS]: \
			&deferred_percpu_work[h_cpu],         \
		 default: per_cpu_ptr(ptr, h_cpu))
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
#define SLAB_FREE_DEFAULT 0x00	/* mm/slab.h:27 */
#define SLAB_FREE_NOLOCK  0x01	/* mm/slab.h:28 */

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
#define ORACLE_PAGE_MAX_ORDER 10 /* MAX_PAGE_ORDER (mmzone.h:31) — the merge
				  * loop + buddy_merge_likely bound (the pin
				  * constant; the queue array keeps headroom
				  * above it, the merge never stores past it). */

#define ORACLE_SEED_MAX 128	/* the max seeded blocks per queue */
#define ORACLE_MAX_CACHES 64	/* the cache array cap (the buddy TEST_CAP
				 * precedent; the init chain creates 41) */

struct buddy_queue {
	unsigned long pfns[ORACLE_SEED_MAX];
	unsigned int head, count;
};
struct buddy_fifo {
	struct buddy_queue q[__MAX_NR_ZONES][ORACLE_MAX_ORDER + 1]
			    [MIGRATE_TYPES];
};
static struct buddy_fifo harness_buddy;

/* M-B.38 (the flush row recheck) — the buddy fixture upgrade: the
 * PageBuddy + buddy_order metadata (0 = not free, else order + 1).
 * The queue-only fixture could never MERGE: a multi-page slab discard
 * (the flush_all drain's first fully-empty adjacency) freed pages the
 * mirror's page_alloc model coalesced per __free_one_page
 * (page_alloc.c:953-1041) while the queue kept them split — the first
 * divergence of the row that legitimately discards adjacent slabs.
 * The single-mt single-zone fixture records the free state here so
 * free_frozen runs the pin's merge loop (find_buddy_page_pfn +
 * page_is_buddy + __del_page_from_free_list + buddy_merge_likely) and
 * the alloc side runs __rmqueue_smallest (the ascending scan +
 * expand, :1921-1944/:1734-1760). The queue keeps the pin's list
 * geometry: the push end is the list head (list_add), the tail
 * (list_add_tail) is the seed end, pops serve the head. The existing
 * corpora never free an aligned both-free pair, so the upgrade is
 * byte-invisible there (regression-proven). */
static unsigned char harness_buddy_order[ORACLE_MAX_PFN];

/* the seeded-block accumulator (the conservation-3 check — Σ seeded
 * pages == Σ slab blocks + Σ remaining). */
static unsigned long harness_seeded_blocks;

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
	harness_seeded_blocks += (1UL << order);
	if (harness_buddy_order[pfn] != 0) {
		fprintf(stderr, "FATAL: seed double-mark pfn %lu\n", pfn);
		abort();
	}
	harness_buddy_order[pfn] = (unsigned char)(order + 1);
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
	if (harness_buddy_order[pfn] != order + 1) {
		fprintf(stderr, "FATAL: pop unlinked pfn %lu order %u\n",
			pfn, order);
		abort();
	}
	harness_buddy_order[pfn] = 0;
	return pfn;
}

/* the queue length (the debug dump). */
static unsigned int harness_buddy_len(enum zone_type zone, unsigned int order,
				      enum migratetype mt)
{
	if (order > ORACLE_MAX_ORDER)
		return 0;
	return harness_buddy.q[zone][order][mt].count;
}

/* ------------------------------------------------------------------ */
/* The slab pfn-table (design §3.14 §3): pfn → struct slab. The        */
/* harness models the slab state here; slab_address/slab_order/slab_nid */
/* read the h_* fields.                                                */
/*                                                                      */
/* THE ADDRESS WINDOW: the object "addresses" are pfn-derived identities */
/* ((base_pfn << 12) + idx*stride — the mirror's object identity); the   */
/* freelist machinery WRITES through them, so the harness maps a lazy   */
/* 4 GiB window (MAP_NORESERVE — faulted per touched page) and the      */
/* addresses are window_base + (pfn << 12). The dump subtracts          */
/* window_base to recover the identity (base-independent). The pfn      */
/* range [0, ORACLE_MAX_PFN) fits the window exactly (2^20 << 12).      */
/* ------------------------------------------------------------------ */

#define ORACLE_WINDOW_SIZE (1UL << 32)	/* covers pfns < 2^20 */
static unsigned long harness_window_base;

static void harness_window_init(void)
{
	void *p = mmap(NULL, ORACLE_WINDOW_SIZE, PROT_READ | PROT_WRITE,
		       MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE, -1, 0);
	if (p == MAP_FAILED) {
		fprintf(stderr, "FATAL: oracle address window mmap failed\n");
		abort();
	}
	harness_window_base = (unsigned long)p;
}

static struct slab *harness_slab_table[ORACLE_MAX_PFN];
static struct page *harness_page_table[ORACLE_MAX_PFN];

/* The coverage map (the multi-page-slab virt_to_slab fix): for every
 * pfn covered by a slab, the HEAD pfn of that slab. The slab_table is
 * keyed at the head only (the L-dump iterates it — registering the
 * tail pfns there would double-print); virt_to_slab maps any covered
 * pfn to its head via this table. The frozen kernel's virt_to_slab
 * (page_to_slab(virt_to_page(x))) resolves every page of a compound
 * slab to the head — the mirror's find_by_addr checks the pfn range
 * [base_pfn, base_pfn + (1<<order)); this table is the harness
 * counterpart (the head-only pfn-table gap fix — design §3.14).
 * Sentinel 0xFFFFFFFF = uncovered. */
#define HARNESS_COVER_NONE 0xFFFFFFFFu
static unsigned int harness_cover_table[ORACLE_MAX_PFN];

static void harness_cover_init(void)
{
	unsigned long i;

	for (i = 0; i < ORACLE_MAX_PFN; i++)
		harness_cover_table[i] = HARNESS_COVER_NONE;
}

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

/* the page allocator's __rmqueue_smallest counterpart (the ascending
 * order scan + expand — defined below with the merge leg). */
static unsigned long harness_buddy_rmqueue(enum zone_type zone,
					   unsigned int order,
					   enum migratetype mt);

/* the buddy alloc entry points (alloc_slab_page's three branches). */
static struct page *harness_alloc_frozen(gfp_t flags, int node,
					 unsigned int order)
{
	unsigned long pfn = harness_buddy_rmqueue(gfp_zone(flags), order,
						  gfp_migratetype(flags));
	struct page *page;
	if (pfn == (unsigned long)-1)
		return NULL;
	harness_slab_for_pfn(pfn, order, node);
	page = calloc(1, sizeof(*page));
	page->h_pfn = pfn;
	page->h_order = order;
	page->h_nid = (node < 0) ? 0 : node;
	harness_page_table[pfn] = page;
	/* the coverage registration: every page of the (multi-page) slab
	 * maps to the head (the virt_to_slab multi-page fix). */
	{
		unsigned int i, pages = 1u << order;

		if (pfn + pages > ORACLE_MAX_PFN) {
			fprintf(stderr,
				"FATAL: slab coverage exceeds the window "
				"(pfn %lu order %u)\n", pfn, order);
			abort();
		}
		for (i = 0; i < pages; i++) {
			harness_cover_table[pfn + i] = (unsigned int)pfn;
			/* the per-pfn page entries (B5 calibration
			 * fix): the frozen build_detached_freelist
			 * (bulk free + sheaf flush) resolves objects
			 * with page_slab(virt_to_page(obj)) — the
			 * kernel's tail pages resolve through the
			 * compound head to the head slab's record;
			 * the head-only table NULLed tail objects
			 * (bk-oo's SEGV — a domain the corpus never
			 * reached before). The tail entry carries the
			 * HEAD pfn: page_slab keys on h_pfn, so it
			 * lands on the head slab — the
			 * compound_head resolution. */
			if (i && !harness_page_table[pfn + i]) {
				struct page *tail = calloc(1, sizeof(*tail));

				tail->h_pfn = pfn;
				tail->h_order = order;
				tail->h_nid = (node < 0) ? 0 : node;
				harness_page_table[pfn + i] = tail;
			}
		}
	}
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
/* the free push (the B5 slab-release return): the frozen __free_slab's
 * free_frozen_pages hands the block back to buddy. The mirror's path
 * (B5 calibration): the boot pageset drains IMMEDIATELY (pcp->count
 * >= high = 0 → obj_free_pcppages_bulk pops the just-pushed entry and
 * runs __free_one_page(FPI_NONE)) → add_to_free_list with
 * to_tail = buddy_merge_likely = FALSE (the block's parent buddy is
 * never PageBuddy in this fixture) → LIST_ADD (HEAD insertion, the
 * slub-init seed's tail-insertion is a DIFFERENT leg — the pin's
 * __setup_initial_free_list). No merging: the never-seeded neighbours
 * are non-free. The harness counterpart: HEAD insertion + retiring
 * the slab record + the page/cover entries (a later re-allocation of
 * the pfn gets FRESH records). The seeded counter stays (the block
 * was already seeded — conservation-3's "remaining" grows as its slab
 * record disappears). */
static void harness_buddy_push(enum zone_type zone, unsigned int order,
			       enum migratetype mt, unsigned long pfn)
{
	struct buddy_queue *q = &harness_buddy.q[zone][order][mt];

	if (q->count >= ORACLE_SEED_MAX) {
		fprintf(stderr, "FATAL: buddy push overflow (zone %d order %u mt %d)\n",
			(int)zone, order, mt);
		abort();
	}
	q->head = (q->head + ORACLE_SEED_MAX - 1) % ORACLE_SEED_MAX;
	q->pfns[q->head] = pfn;
	q->count++;
	if (harness_buddy_order[pfn] != 0) {
		fprintf(stderr, "FATAL: push double-mark pfn %lu\n", pfn);
		abort();
	}
	harness_buddy_order[pfn] = (unsigned char)(order + 1);
}

/* the list_add_tail counterpart (the seed end; the pin's to_tail
 * insert — buddy_merge_likely / FPI_TO_TAIL). */
static void harness_buddy_push_tail(enum zone_type zone, unsigned int order,
				    enum migratetype mt, unsigned long pfn)
{
	struct buddy_queue *q = &harness_buddy.q[zone][order][mt];

	if (q->count >= ORACLE_SEED_MAX) {
		fprintf(stderr, "FATAL: buddy push_tail overflow (zone %d order %u mt %d)\n",
			(int)zone, order, mt);
		abort();
	}
	q->pfns[(q->head + q->count) % ORACLE_SEED_MAX] = pfn;
	q->count++;
	if (harness_buddy_order[pfn] != 0) {
		fprintf(stderr, "FATAL: push_tail double-mark pfn %lu\n", pfn);
		abort();
	}
	harness_buddy_order[pfn] = (unsigned char)(order + 1);
}

/* the __del_page_from_free_list counterpart (the merge loop's buddy
 * removal): the intrusive-list delete, here the queue-slot removal
 * preserving the head→tail order. */
static void harness_buddy_del(enum zone_type zone, unsigned int order,
			      enum migratetype mt, unsigned long pfn)
{
	struct buddy_queue *q = &harness_buddy.q[zone][order][mt];
	unsigned int i;

	for (i = 0; i < q->count; i++) {
		unsigned int idx = (q->head + i) % ORACLE_SEED_MAX;
		unsigned int j;

		if (q->pfns[idx] != pfn)
			continue;
		for (j = i; j + 1 < q->count; j++)
			q->pfns[(q->head + j) % ORACLE_SEED_MAX] =
				q->pfns[(q->head + j + 1) % ORACLE_SEED_MAX];
		q->count--;
		if (harness_buddy_order[pfn] != order + 1) {
			fprintf(stderr, "FATAL: del unlinked pfn %lu order %u\n",
				pfn, order);
			abort();
		}
		harness_buddy_order[pfn] = 0;
		return;
	}
	fprintf(stderr, "FATAL: del absent pfn %lu order %u\n", pfn, order);
	abort();
}

/* `buddy_merge_likely` (page_alloc.c:902-920) — the parent block's
 * order+1 buddy must be a free block AT order+1 (find_buddy_page_pfn
 * + page_is_buddy; the single-mt single-zone fixture reads the order
 * table). buddy_pfn is the merge loop's last computed XOR (the pin's
 * unmerged buddy_pfn rides on — 0 before the first find). */
static bool harness_buddy_merge_likely(unsigned long pfn,
				       unsigned long buddy_pfn,
				       unsigned int order)
{
	unsigned long higher_pfn, hb_pfn;

	if (order >= ORACLE_PAGE_MAX_ORDER - 1)
		return false;
	higher_pfn = buddy_pfn & pfn;
	hb_pfn = higher_pfn ^ (1UL << (order + 1));
	if (hb_pfn >= ORACLE_MAX_PFN)
		return false;	/* the find_buddy_page_pfn bound */
	return harness_buddy_order[hb_pfn] == order + 2;
}

/* the __free_one_page merge loop (page_alloc.c:953-1041) — the
 * fixture's page_is_buddy is the order table (the single zone + the
 * single migratetype collapse the zone_id and mt legs; the guard-page
 * and capture legs are off, pageblock-mergeability vacuous below
 * pageblock_order which no free reaches below ORACLE bound). */
static void harness_free_one_page(unsigned long pfn, unsigned int order)
{
	enum zone_type zone = ZONE_NORMAL;
	enum migratetype mt = MIGRATE_UNMOVABLE;
	unsigned long buddy_pfn = 0;
	bool to_tail;

	if (pfn >= ORACLE_MAX_PFN) {
		fprintf(stderr, "FATAL: free pfn %lu out of range\n", pfn);
		abort();
	}
	if (harness_buddy_order[pfn] != 0) {
		fprintf(stderr, "FATAL: free already-free pfn %lu\n", pfn);
		abort();
	}

	while (order < ORACLE_PAGE_MAX_ORDER) {
		buddy_pfn = pfn ^ (1UL << order);	/* find_buddy_pfn */
		if (buddy_pfn >= ORACLE_MAX_PFN)
			break;
		if (harness_buddy_order[buddy_pfn] != order + 1)
			break;	/* !PageBuddy || buddy_order != order */
		/* The pin's buddy_is_free zone leg: one fixture zone. */
		harness_buddy_del(zone, order, mt, buddy_pfn);
		pfn = buddy_pfn & pfn;	/* combined_pfn */
		order++;
	}

	/* done_merging: set_buddy_order + the placement (the pin's
	 * to_tail chain: FPI_TO_TAIL off, SHUFFLE off). */
	to_tail = harness_buddy_merge_likely(pfn, buddy_pfn, order);
	if (to_tail)
		harness_buddy_push_tail(zone, order, mt, pfn);
	else
		harness_buddy_push(zone, order, mt, pfn);
}

/* the expand counterpart (page_alloc.c:1734-1760): the upper halves
 * list_add at each descent order (the pin's __add_to_free_list(...,
 * false) = the head — the push end). */
static void harness_expand(unsigned long pfn, unsigned int low,
			   unsigned int high)
{
	unsigned int size = 1u << high;

	while (high > low) {
		high--;
		size >>= 1;
		harness_buddy_push(ZONE_NORMAL, high, MIGRATE_UNMOVABLE,
				   pfn + size);
	}
}

/* `__rmqueue_smallest` (page_alloc.c:1921-1944): the ascending
 * current_order scan over the requested mt; the found block's HEAD
 * (the pop) + page_del_and_expand's expand split to the requested
 * order. (The fallbacks/steal legs stay fixture-absent — every
 * fixture block is UNMOVABLE, the request mt; recorded at the
 * fixture comment above.) */
static unsigned long harness_buddy_rmqueue(enum zone_type zone,
					   unsigned int order,
					   enum migratetype mt)
{
	unsigned int co;

	for (co = order; co <= ORACLE_PAGE_MAX_ORDER; co++) {
		unsigned long pfn = harness_buddy_pop(zone, co, mt);

		if (pfn == (unsigned long)-1)
			continue;
		if (co > order)
			harness_expand(pfn, order, co);
		return pfn;
	}
	return (unsigned long)-1;
}

static void harness_free_frozen(struct page *page, unsigned int order)
{
	unsigned long pfn = page->h_pfn;
	unsigned int i, pages = 1u << order;

	/* the record retirement (the harness leaks — the calloc'd
	 * page/slab records are never recycled; a dangling read by a
	 * frozen path would show as a Q/L absence + a conservation
	 * FATAL, never a use-after-free). */
	harness_slab_table[pfn] = NULL;
	for (i = 0; i < pages; i++) {
		harness_cover_table[pfn + i] = HARNESS_COVER_NONE;
		harness_page_table[pfn + i] = NULL;
	}
	/* the pin's free path: __free_one_page with the merge loop
	 * (M-B.38 fixture upgrade — see harness_buddy_order above). */
	harness_free_one_page(pfn, order);
}

void free_frozen_pages(struct page *page, unsigned int order)
{
	harness_free_frozen(page, order);
}
void free_frozen_pages_nolock(struct page *page, unsigned int order)
{
	harness_free_frozen(page, order);
}

/* the page metadata (alloc_slab_page/__free_slab's touch surface). */
#define __SetPageSlab(page) ((page)->h_flags |= H_PAGE_SLAB)
#define __ClearPageSlab(page) ((page)->h_flags &= ~H_PAGE_SLAB)
static inline struct slab *page_slab(const struct page *page)
{
	return harness_slab_table[((struct page *)page)->h_pfn];
}
static inline bool page_is_pfmemalloc(const struct page *page)
{
	(void)page;
	return false;	/* the harness does not use the pfmemalloc reserves */
}
/* (slab_set_pfmemalloc: the frozen fragment — the generator extracts
 * slub.c:641; the harness's earlier h_pfmemalloc model is retired.) */

/* ------------------------------------------------------------------ */
/* Slab helpers (the pfn-table model — design §3.14 §3).               */
/* ------------------------------------------------------------------ */

static inline void *slab_address(const struct slab *slab)
{
	return (void *)(harness_window_base + (slab->h_pfn << PAGE_SHIFT));
}
static inline int slab_order(const struct slab *slab)
{
	return slab->h_order;
}
static inline int slab_nid(const struct slab *slab)
{
	return slab->h_nid;
}

/* virt_to_slab — the window inverse (the d.2 free-path surface; the
 * mirror's virt_to_slab equivalent — pfn-table lookup). */
static inline struct slab *harness_virt_to_slab(const void *addr)
{
	unsigned long a = (unsigned long)addr;
	unsigned long pfn;
	unsigned int head;

	if (a < harness_window_base)
		return NULL;
	pfn = (a - harness_window_base) >> PAGE_SHIFT;
	/* the coverage map: any page of a (multi-page) slab resolves to
	 * the head slab (the frozen virt_to_slab / the mirror's
	 * find_by_addr page-range check — the head-only pfn-table fix). */
	head = harness_cover_table[pfn];
	if (head == HARNESS_COVER_NONE)
		return NULL;
	return harness_slab_table[head];
}

/* slab.h:208 — virt_to_slab: the frozen name (the fragments' call
 * form) → the harness window inverse. */
#define virt_to_slab(x) harness_virt_to_slab(x)

/* forward declarations — the frozen definitions (the generated
 * fragments: kfree slub.c:6869 / kmem_cache_free slub.c:6704) come
 * later (the include at the tail); the harness transcriptions
 * (free_empty_sheaf / free_kmem_cache_nodes) call them. */
void kfree(const void *object);
void kmem_cache_free(struct kmem_cache *s, void *x);
/* M-B.13f.4a — the bulk-family forward declarations (the generated
 * fragments: kmem_cache_free_bulk slub.c:7333 / kmem_cache_alloc_
 * bulk_noprof slub.c:7580 — the G/H runner calls them). */
void kmem_cache_free_bulk(struct kmem_cache *s, size_t size, void **p);
bool kmem_cache_alloc_bulk_noprof(struct kmem_cache *s, gfp_t flags,
				  size_t size, void **p);
/* M-B.13f.4b — the size-query forward declaration (the generated
 * fragment: ksize slub.c:6794 — the K runner calls it). */
size_t ksize(const void *objp);

/* virt_to_page/page_to_nid/compound_order — the __free_slab +
 * alloc_from_pcs node-check surface (the pfn-table inverses). */
static inline struct page *virt_to_page(const void *addr)
{
	unsigned long a = (unsigned long)addr;

	if (a < harness_window_base)
		return NULL;
	return harness_page_table[(a - harness_window_base) >> PAGE_SHIFT];
}
static inline int page_to_nid(const struct page *page)
{
	return page->h_nid;
}
static inline int compound_order(struct page *page)
{
	return page->h_order;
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
/* overflow.h:452-453 — the typed variant (the harness's struct_size has
 * no overflow check — the sheaf sizes are small; recorded). */
#define struct_size_t(type, member, count) \
	struct_size((type *)NULL, member, count)

/* ------------------------------------------------------------------ */
/* vmstat (the slab accounting — account_slab/unaccount_slab).         */
/* ------------------------------------------------------------------ */

/* forward declarations — the batch-2 config-off stubs the account_slab
 * transcription below references (definitions land in batch 2). */
static inline bool memcg_kmem_online(void);
static inline unsigned long slab_obj_exts(struct slab *slab);
static int alloc_slab_obj_exts(struct slab *slab, struct kmem_cache *s,
			       gfp_t gfp, unsigned int alloc_flags);
static inline void free_slab_obj_exts(struct slab *slab, bool allow_spin);

static long harness_vmstat_slab_reclaimable;
static long harness_vmstat_slab_unreclaimable;

/* The harness-local node_stat_item encoding — only the two slab items
 * matter (the real enum's other members are never touched by SLUB). */
enum harness_node_stat_item {
	NR_SLAB_RECLAIMABLE_B = 0,
	NR_SLAB_UNRECLAIMABLE_B = 1,
};

/* slab.h:854-858 — verbatim. */
static inline enum harness_node_stat_item cache_vmstat_idx(struct kmem_cache *s)
{
	return (s->flags & SLAB_RECLAIM_ACCOUNT) ?
		NR_SLAB_RECLAIMABLE_B : NR_SLAB_UNRECLAIMABLE_B;
}

/* vmstat.h:300 mod_node_page_state(pgdat, item, delta) — the harness
 * single-node model: no pgdat, direct counter dispatch. */
static inline void mod_node_page_state(void *pgdat,
		enum harness_node_stat_item item, long delta)
{
	(void)pgdat;
	if (item == NR_SLAB_RECLAIMABLE_B)
		harness_vmstat_slab_reclaimable += delta;
	else
		harness_vmstat_slab_unreclaimable += delta;
}

/* The harness single node {0} — no pgdat model (recorded). */
static inline void *slab_pgdat(struct slab *slab)
{
	(void)slab;
	return NULL;
}

/* slub.c:3418-3430 — verbatim (the memcg branch is dead: MEMCG off →
 * memcg_kmem_online() false; the stubs below make the condition
 * compile-identical). */
static inline void account_slab(struct slab *slab, int order,
				struct kmem_cache *s, gfp_t gfp,
				unsigned int alloc_flags)
{
	if (memcg_kmem_online() &&
			(s->flags & SLAB_ACCOUNT) &&
			!slab_obj_exts(slab))
		alloc_slab_obj_exts(slab, s, gfp,
				    alloc_flags | SLAB_ALLOC_NEW_SLAB);

	mod_node_page_state(slab_pgdat(slab), cache_vmstat_idx(s),
			    PAGE_SIZE << order);
}

/* slub.c:3432-3444 — verbatim (free_slab_obj_exts: OBJ_EXT off → {}). */
static inline void unaccount_slab(struct slab *slab, int order,
				  struct kmem_cache *s, bool allow_spin)
{
	free_slab_obj_exts(slab, allow_spin);

	mod_node_page_state(slab_pgdat(slab), cache_vmstat_idx(s),
			    -(PAGE_SIZE << order));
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
#define debug_guardpage_minorder() 0
/* KASAN off — the kasan stubs are identity/no-ops. */
#define kasan_cache_create(s, psize, pflags) do { } while (0)
#define kasan_slab_alloc(s, x, flags, zero) (x)
#define kasan_has_integrated_init() false
/* M-B.37 (the frozen kfree_nolock/__kfree_rcu_sheaf bodies): KASAN off
 * → the pre-free checks are false and the poison legs no-ops (the
 * no-quarantine NOLOCK discipline never enters quarantine). */
#define kasan_slab_pre_free(s, x, later) false
#define kasan_slab_free(s, x, a, b, q)   do { } while (0)
#define kasan_mark_rcu_free_pending(obj)  do { } while (0)
#define kmsan_current() false

/* ------------------------------------------------------------------ */
/* Globals (the SLUB state the fragments reference).                   */
/* ------------------------------------------------------------------ */

static struct list_head slab_caches = LIST_HEAD_INIT(slab_caches);
enum slab_state slab_state = DOWN;
struct kmem_cache *kmem_cache;		/* the descriptor cache (boot) */
struct kmem_cache *kmem_cache_node;	/* the node cache (boot) */

/* ------------------------------------------------------------------ */
/* KMALLOC / ALLOC-PATH CHAIN (the charging crux — RESOLVED).          */
/*                                                                      */
/* The init chain's kmalloc_flags/kmalloc_node/kmem_cache_zalloc/       */
/* kmem_cache_alloc_node calls chain through the EXTRACTED alloc-path   */
/* fragments (gen: __kmalloc_flags_noprof → __do_kmalloc_node →         */
/* slab_alloc_node → alloc_from_pcs/___slab_alloc → the sheaf/barn/     */
/* partial/refill machinery) — the mirror's kmalloc_charge →            */
/* slab_alloc_node path (sheaf.rs:2167) in C. The kernel resolves the   */
/* header inlines via includes; the single-TU oracle carries the        */
/* forward declarations + the macro/inline copies below (citations).    */
/* ------------------------------------------------------------------ */

#define GFP_SLAB_BUG_MASK (__GFP_HIGHMEM | __GFP_MOVABLE)

static inline gfp_t kmalloc_fix_flags(gfp_t flags)
{
	return flags & ~(__force gfp_t)GFP_SLAB_BUG_MASK;
}

/* kfree — the d.1 heap-model stub RETIRED: the frozen kfree
 * (slub.c:6869 — the virt_to_page/page_slab → slab_free chain) is
 * extracted by the generator (the d.2 free family; the harness's
 * free_large_kmalloc stub covers the non-slab branch — unreachable
 * in the corpus: every kfree'd object is a slab object). */

/* ---- the struct copies (slub.c:223-236 verbatim) + enum track_item
 * (slub.c:338) — needed by the forward declarations below. ---- */

struct list_lru;

struct slab_alloc_context {
	unsigned long caller_addr;
	size_t orig_size;
	unsigned int alloc_flags;
	struct list_lru *lru;
};

struct partial_bulk_context {
	gfp_t flags;
	unsigned int min_objects;
	unsigned int max_objects;
	struct list_head slabs;
};

enum track_item { TRACK_ALLOC, TRACK_FREE };

/* ---- the forward declarations (the kernel's header resolution —
 * mm/slab.h inlines + the slub.c:2873-2875 prototype) ---- */

void *__kmalloc_flags_noprof(size_t size, gfp_t flags,
			     unsigned int alloc_flags, int node);
void *__kmalloc_node_noprof(size_t size, gfp_t flags, int node);
void *__kmalloc_cache_node_noprof(struct kmem_cache *s, gfp_t gfpflags,
				  int node, size_t size);
void *kmem_cache_alloc_noprof(struct kmem_cache *cachep, gfp_t flags);
void *kmem_cache_alloc_node_noprof(struct kmem_cache *s, gfp_t gfpflags,
				   int node);
static unsigned int refill_objects(struct kmem_cache *s, void **p,
				   gfp_t gfp, unsigned int min,
				   unsigned int max);

/* ---- the dead-branch fail-louds (each provably unreachable in the
 * d.1 corpus; a reach is a modeling gap) ---- */

/* slub.c:3640 — DEAD: get_from_partial_node's `IS_ENABLED(CONFIG_SLUB_TINY)
 * || kmem_cache_debug(s)` gate is false (TINY off + debug off). */
static void *alloc_single_from_partial(struct kmem_cache *s,
		struct kmem_cache_node *n, struct slab *slab, int orig_size)
{
	(void)s; (void)n; (void)slab; (void)orig_size;
	fprintf(stderr,
		"FATAL: alloc_single_from_partial reached (dead branch)\n");
	abort();
}

/* slub.c:3760 — DEAD: ___slab_alloc's same gate. */
static void *alloc_single_from_new_slab(struct kmem_cache *s,
					struct slab *slab,
					const struct slab_alloc_context *ac)
{
	(void)s; (void)slab; (void)ac;
	fprintf(stderr,
		"FATAL: alloc_single_from_new_slab reached (dead branch)\n");
	abort();
}

/* slub.c:5692 — DEAD: __slab_free's same gate (the debug free path). */
static void free_to_partial_list(struct kmem_cache *s, struct slab *slab,
			void *head, void *tail, int cnt,
			unsigned long addr)
{
	(void)s; (void)slab; (void)head; (void)tail; (void)cnt;
	(void)addr;
	fprintf(stderr, "FATAL: free_to_partial_list reached (dead branch)\n");
	abort();
}

/* slub.c:5521's else branch (__kmalloc_flags_noprof's NOLOCK arm)
 * is LIVE from M-B.37 — the __kmalloc_nolock_noprof modeling lands
 * with the kmalloc chain inlines below (the token types). */

/* slab.h — DEAD: the sizes above KMALLOC_MAX_CACHE_SIZE (the corpus
 * sheaf ≤ 512 / barn ≤ 64 — never). */
void *__kmalloc_large_node_noprof(size_t size, gfp_t flags, int node)
{
	(void)size; (void)flags; (void)node;
	fprintf(stderr,
		"FATAL: __kmalloc_large_node_noprof reached (dead)\n");
	abort();
}

/* slub.c:2903 — __kmem_cache_free_bulk: the d.1 fail-loud stub
 * RETIRED — the frozen body (slub.c:7312 — the detached-freelist
 * loop → __slab_free) is extracted by the generator (the d.2 free
 * family; the flush path (__sheaf_flush_main_batch :2939 +
 * sheaf_flush_unused :2991) calls it). */

/* ---- the reduction stubs (each cites the config-off/reduction) ---- */

/* sched/mm.h:314-323 — might_alloc: the debug annotation only
 * (fs_reclaim lockdep-only + PF_MEMALLOC never set on the BSP boot
 * path + might_sleep_if inert) → no-op (recorded). */
static inline void might_alloc(gfp_t gfp_mask) { (void)gfp_mask; }

/* fault-inject.h:134-137 — FAILSLAB off. */
static inline int should_failslab(struct kmem_cache *s, gfp_t gfpflags)
{
	(void)s; (void)gfpflags;
	return false;
}

/* kfence.h:233/229 — KFENCE off. */
static inline void *kfence_alloc(struct kmem_cache *s, size_t size,
				 gfp_t flags)
{
	(void)s; (void)size; (void)flags;
	return NULL;
}
static inline bool is_kfence_address(const void *addr)
{
	(void)addr;
	return false;
}
/* kfence.h — __kfence_free: KFENCE off → the no-op (the frozen: the
 * kfence free; the reduction stub — the batch-3 KFENCE precedent;
 * M-B.13f.4a: kmem_cache_alloc_bulk_noprof's dead kfence rollback). */
static inline void __kfence_free(const void *addr)
{
	(void)addr;
}
/* random.h — get_random_u32_below: the reduction stub (the frozen: the
 * random u32 in [0, max); M-B.13f.4a: kmem_cache_alloc_bulk_noprof's
 * dead kfence random-insert branch — kfence_obj ≡ NULL → never
 * reached; the corpus discipline: no RNG dependency). */
static inline unsigned int get_random_u32_below(unsigned int max)
{
	(void)max;
	return 0;
}

/* ---- the M-B.13f.4b size-query stubs (slab_ksize/__ksize/ksize
 *      :6728-6815 — each cites the config-off/unreachable reduction) ---- */

/* mm/slab.h:742-750 — obj_exts_in_object: the CONFIG_64BIT variant
 * (verbatim — the per-slab bit; SLAB_OBJ_EXT off → never set). */
static inline bool obj_exts_in_object(struct slab *slab)
{
	return slab->obj_exts_in_object;
}

/* mm/internal.h — PageLargeKmalloc: the reduction stub (the frozen:
 * the large-kmalloc page check; M-B.13f.4b: __ksize evaluates it on
 * EVERY call — the corpus objects are all slab objects → ≡ false).
 * large_kmalloc_size: FAIL-LOUD (the frozen: the large-kmalloc size —
 * corpus-UNREACHABLE: only reached under PageLargeKmalloc ≡ false;
 * the free_large_kmalloc precedent). */
static inline bool PageLargeKmalloc(struct page *page)
{
	(void)page;
	return false;
}
static inline size_t large_kmalloc_size(struct page *page)
{
	(void)page;
	fprintf(stderr,
		"FATAL: large_kmalloc_size reached (large kmalloc dead)\n");
	abort();
}

/* mm/page_alloc.h — page_size: PAGE_SIZE << compound_order (the
 * WARN_ON(!slab) fallback in __ksize — corpus-UNREACHABLE: the
 * virt_to_page/page_slab resolution always finds the slab). */
static inline unsigned long page_size(struct page *page)
{
	return PAGE_SIZE << compound_order(page);
}

/* slub.c:1156 — skip_orig_size_check: ≡ no-op (the frozen: the
 * set_orig_size(s, object, s->object_size); set_orig_size's
 * slub_debug_orig_size gate false — STORE_USER off + SLUB_DEBUG_ON
 * unset — the recorded reduction; M-B.13f.4b: __ksize's SLUB_DEBUG
 * line). */
static inline void skip_orig_size_check(struct kmem_cache *s,
					const void *object)
{
	(void)s; (void)object;
}

/* kasan.h — kasan_check_byte: KASAN off → ≡ true (the frozen: the
 * byte-access check; M-B.13f.4b: ksize's entry gate). */
static inline bool kasan_check_byte(const void *addr)
{
	(void)addr;
	return true;
}

/* kfence.h — kfence_ksize: KFENCE off → ≡ 0 (the frozen: the kfence
 * size query; M-B.13f.4b: ksize's `?:` falls to __ksize). */
static inline size_t kfence_ksize(const void *addr)
{
	(void)addr;
	return 0;
}

/* kasan.h:263-268 — KASAN off → identity. */
static inline void *kasan_kmalloc(struct kmem_cache *s, const void *object,
				  size_t size, gfp_t flags)
{
	(void)s; (void)size; (void)flags;
	return (void *)object;
}

/* kmemleak/kmsan/alloc_tag/memcg — the config-off no-ops. */
static inline void kmemleak_alloc_recursive(void *p, size_t size,
		int objects, slab_flags_t flags, gfp_t gfp)
{
	(void)p; (void)size; (void)objects; (void)flags; (void)gfp;
}
static inline void kmsan_slab_alloc(struct kmem_cache *s, void *p,
				    gfp_t flags)
{
	(void)s; (void)p; (void)flags;
}
/* M-B.37: the frozen kfree_nolock's kmsan leg (KMSAN off → no-op). */
static inline void kmsan_slab_free(struct kmem_cache *s, void *p)
{
	(void)s; (void)p;
}
static inline void alloc_tagging_slab_alloc_hook(struct kmem_cache *s,
		void *p, gfp_t flags, unsigned int alloc_flags)
{
	(void)s; (void)p; (void)flags; (void)alloc_flags;
}
/* slub.c:2613-2619 — MEMCG off. */
static inline bool memcg_slab_post_alloc_hook(struct kmem_cache *s,
					      gfp_t flags, size_t size,
					      void **p,
					      const struct slab_alloc_context *ac)
{
	(void)s; (void)flags; (void)size; (void)p; (void)ac;
	return true;
}
/* alloc_tag.h:242-243 — PROFILING off. */
static inline bool mem_alloc_profiling_enabled(void) { return false; }
struct alloc_tag;
static inline struct alloc_tag *alloc_tag_save(struct alloc_tag *tag)
{
	(void)tag;
	return NULL;
}
static inline void alloc_tag_restore(struct alloc_tag *tag,
				     struct alloc_tag *old)
{
	(void)tag; (void)old;
}

/* ---- the d.2 free-family stubs (each cites the config-off /
 *      corpus-unreachable reduction — the batch-3 pattern). ---- */

/* slub.c:2903 — PCS_BATCH_MAX (verbatim; __sheaf_flush_main_batch's
 * batch bound). */
#define PCS_BATCH_MAX	32U

/* slub.c:2895-2901 — struct detached_freelist (verbatim — the
 * build_detached_freelist/__kmem_cache_free_bulk carrier). */
struct detached_freelist {
	struct slab *slab;
	void *tail;
	void *freelist;
	int cnt;
	struct kmem_cache *s;
};

/* uapi/asm-generic/errno.h — E2BIG (__pcs_replace_full_main's
 * barn_replace_full_sheaf failure shape). */
#define E2BIG 7

/* kfence.h — KFENCE off → kfence_free false (the frozen: the kfence
 * free check; the reduction stub — the batch-3 KFENCE precedent). */
static inline bool kfence_free(const void *addr) { (void)addr; return false; }

/* slub.c:2668-2710 — slab_free_hook: the reduction stub. The frozen
 * body: kmemleak_free_recursive/kmsan_slab_free/debug_check_no_locks_
 * freed/debug_check_no_obj_freed/__kcsan_check_access (kmemleak/KMSAN/
 * LOCKDEP/KCSAN off — no-ops) + kfence_free (off → false) +
 * kasan_slab_pre_free (off → false) + the SLUB_RCU_DEBUG block
 * (unset) → the function ALWAYS returns true (the recorded reduction
 * — the batch-3 KASAN/KFENCE precedent). */
static inline bool slab_free_hook(struct kmem_cache *s, void *x, bool init,
				  bool after_rcu_delay)
{
	(void)s; (void)x; (void)init; (void)after_rcu_delay;
	return true;
}

/* slub.c:2533-2549 — memcg_slab_free_hook: MEMCG off → no-op (the
 * frozen: the memcg charge/obj-ext hook; the batch-3 MEMCG precedent). */
static inline void memcg_slab_free_hook(struct kmem_cache *s,
		struct slab *slab, void **p, int objects)
{
	(void)s; (void)slab; (void)p; (void)objects;
}

/* slub.c:2456-2462 — alloc_tagging_slab_free_hook: PROFILING off →
 * no-op (the frozen: the alloc_tag restore hook). */
static inline void alloc_tagging_slab_free_hook(struct kmem_cache *s,
		struct slab *slab, void **p, int objects)
{
	(void)s; (void)slab; (void)p; (void)objects;
}

/* slub.c:6674 — warn_free_bad_obj: FAIL-LOUD (the frozen: the debug
 * leak warning; corpus-UNREACHABLE — kmem_cache_free's gate is
 * IS_ENABLED(SLAB_FREELIST_HARDENED)=0 || kmem_cache_debug_flags(s,
 * SLAB_CONSISTENCY_CHECKS)==0 (no slub_debug= on the corpus) → the
 * condition never fires). */
static void warn_free_bad_obj(struct kmem_cache *s, void *obj)
{
	(void)s; (void)obj;
	fprintf(stderr,
		"FATAL: warn_free_bad_obj reached (debug gate dead)\n");
	abort();
}

/* slub.c:6818 — free_large_kmalloc: FAIL-LOUD (the frozen: the large
 * kmalloc free — OUT of the sheaf-charging scope; corpus-UNREACHABLE:
 * every kfree'd object is a slab object — the page_slab non-NULL
 * branch; the __kmalloc_large family's batch-3 citation). */
static void free_large_kmalloc(struct page *page, void *object)
{
	(void)page; (void)object;
	fprintf(stderr,
		"FATAL: free_large_kmalloc reached (large kmalloc dead)\n");
	abort();
}

/* slab.h node state — N_NORMAL_MEMORY (the token only: the frozen
 * node_state(numa_node, N_NORMAL_MEMORY) gate in can_free_to_pcs). */
#define N_NORMAL_MEMORY 0ul

/* can_free_to_pcs's remote-node gate: FAIL-LOUD (the frozen: the
 * memoryless-node check; corpus-UNREACHABLE — the single-node corpus:
 * slab_nid(slab) == numa_node_id() == 0 → the `likely` branch taken,
 * the node_state gate never reached). */
static inline int node_state(int node, unsigned long state)
{
	(void)node; (void)state;
	fprintf(stderr,
		"FATAL: node_state reached (single-node corpus)\n");
	abort();
}

/* tracepoints — the trace_kmem_cache_free (slub.c:6723) / trace_kfree
 * (slub.c:6876) no-ops (the batch-3 trace precedent). */
#define trace_kmem_cache_free(addr, x, s) do { } while (0)
#define trace_kfree(addr, x) do { } while (0)

/* slab.h:903-914 — INIT_ON_ALLOC_DEFAULT_ON off → the __GFP_ZERO tail
 * (the sheaf zeroing — the mirror's zero-by-construction). */
static inline bool slab_want_init_on_alloc(gfp_t flags, struct kmem_cache *c)
{
	(void)c;
	return flags & __GFP_ZERO;
}
/* slab.h:916-923 — INIT_ON_FREE off. */
static inline bool slab_want_init_on_free(struct kmem_cache *c)
{
	(void)c;
	return false;
}
/* gfp.h:364 — the pfmemalloc reserves (the harness never sets them;
 * pfmemalloc_match's gate is dead — slab_test_pfmemalloc false). */
static inline bool gfp_pfmemalloc_allowed(gfp_t gfp_mask)
{
	(void)gfp_mask;
	return false;
}
/* slub.c:4393-4428 — the OOM debug print (printk is outside the dump
 * surface; d.1 never OOMs — the corpus seeds suffice). Recorded:
 * d.3's edge corpus may revisit. */
static inline void slab_out_of_memory(struct kmem_cache *s, gfp_t gfpflags,
				      int nid)
{
	(void)s; (void)gfpflags; (void)nid;
}
/* mm_account_reclaimed_pages — the boot no-op (the mirror's record). */
static inline void mm_account_reclaimed_pages(long pages) { (void)pages; }
static inline void cpu_relax(void) { }
static inline void lockdep_assert_irqs_disabled(void) { }
/* static keys — never enabled in the oracle (strict_numa: no boot
 * param; recorded). */
#define static_branch_unlikely(x) (0)
#define static_branch_likely(x) (1)
#define static_branch_maybe(c, x) (0)
/* kmem_cache_debug — the debug gate false (SLUB_DEBUG_ON unset). */
static inline bool kmem_cache_debug(struct kmem_cache *s)
{
	(void)s;
	return false;
}
/* the free_slab dead debug branch (CONSISTENCY_CHECKS never set) —
 * the no-op absorbs the single-statement body (`if (0) check_object(...)`). */
static inline void slab_pad_check(struct kmem_cache *s, struct slab *slab)
{
	(void)s; (void)slab;
}
static inline int check_object(struct kmem_cache *s, struct slab *slab,
			       void *object, u8 val)
{
	(void)s; (void)slab; (void)object; (void)val;
	return 1;
}
#define for_each_object(p, s, addr, objects) if (0)
/* the set_track dead branch (kmem_cache_debug_flags false). */
static inline void set_track(struct kmem_cache *s, void *object,
			     enum track_item alloc, unsigned long addr,
			     gfp_t gfp_flags)
{
	(void)s; (void)object; (void)alloc; (void)addr; (void)gfp_flags;
}
/* Linked against the pinned callback and GP machinery in rcu/slub.c. */
extern void slub_call_rcu(struct rcu_head *, void (*)(struct rcu_head *));
extern struct rcu_head *slub_pending(void);
extern int slub_batch(void);
extern void slub_reader(int);
extern int slub_barrier(void);
#define call_rcu slub_call_rcu
static int h_rcu_barrier_total;
static void rcu_barrier(void)
{
	h_rcu_barrier_total = slub_barrier();
}
/* bit_spin_lock/unlock — single-threaded → outcome-inert (the
 * mirror's recorded convention). */
static inline void bit_spin_lock(int nr, unsigned long *addr)
{
	(void)nr; (void)addr;
}
static inline void bit_spin_unlock(int nr, unsigned long *addr)
{
	(void)nr; (void)addr;
}

/* ---- the tracepoint no-ops ---- */
#define trace_kmalloc(...) do { } while (0)
#define trace_kmem_cache_alloc(...) do { } while (0)

/* ---- the err family (err.h:18-80 copies) ---- */
#define MAX_ERRNO 4095
#define IS_ERR_VALUE(x) unlikely((unsigned long)(void *)(x) >= (unsigned long)-MAX_ERRNO)
static inline void *ERR_PTR(long error) { return (void *)error; }
static inline long PTR_ERR(const void *ptr) { return (long)ptr; }
static inline bool IS_ERR(const void *ptr)
{
	return IS_ERR_VALUE((unsigned long)ptr);
}

/* minmax.h:307-308 — swap. */
#define swap(a, b) \
	do { typeof(a) __tmp = (a); (a) = (b); (b) = __tmp; } while (0)

/* slub.c:317-322 — the harness does not define system_has_freelist_aba
 * → the UNUSED form (the __update_freelist fast path is #ifdef-excluded
 * → `return false`; the slow path serves — single-threaded → the
 * outcome-inert comparison+write always succeeds; recorded). */
#define __CMPXCHG_DOUBLE __SLAB_FLAG_UNUSED

/* mm/slab.h:191 — slab_page: folio_page(slab_folio(s), 0) ≡ the base
 * pfn's page (the harness pfn-table model). */
static inline struct page *slab_page(const struct slab *slab)
{
	return harness_page_table[slab->h_pfn];
}

/* the stat_add no-op (SLUB_STATS off). */
#define stat_add(s, item, n) do { } while (0)

/* slab.h:271 — ZERO_SIZE_PTR. */
#define ZERO_SIZE_PTR ((void *)16)
/* slab.h:273-274 — ZERO_OR_NULL_PTR (verbatim — kfree's entry gate). */
#define ZERO_OR_NULL_PTR(x) ((unsigned long)(x) <= \
				(unsigned long)ZERO_SIZE_PTR)

/* slub.c:418-419 — the barn limits. */
#define MAX_FULL_SHEAVES 10
#define MAX_EMPTY_SHEAVES 10

/* ---- M-B.37 (irq row): the irq_work + deferred_percpu_work
   environment (slub.c:4114-4127; docs/design/irq-recheck.md). ---- */

/* struct irq_work (kernel/work_types.h:46-65 — harness copy, the
 * delivery model): the pending flag; the M op runs the work function
 * at the scripted irq exit. The pin's raise clears the queued state
 * BEFORE the function runs — mirrored in the M handler. */
struct irq_work {
	bool pending;
};

#define IRQ_WORK_INIT(fn) { .pending = false }

/* irq_work_queue (kernel/work_irq.c:1198+): queueing an ALREADY
 * PENDING work is a no-op returning false (unreachable through the
 * pin's llist_add-was-empty gate — the queued-on-first-add leg keeps
 * its unit pin, irq-recheck.md §4 P3). */
static bool irq_work_queue(struct irq_work *work)
{
	if (work->pending)
		return false;
	work->pending = true;
	return true;
}

/* struct deferred_percpu_work (slub.c:4114-4119 — fields verbatim). */
struct deferred_percpu_work {
	struct llist_head objects;
	struct llist_head objects_by_rcu;
	struct llist_head rcu_sheaves;
	struct irq_work work;
};

/* DEFINE_PER_CPU copy (slub.c:4123-4127): the kernel's per-CPU
 * instance (zero init == the three LLIST_HEAD_INITs +
 * IRQ_WORK_INIT — the harness irq_work carries no fn; the M handler
 * runs the extracted deferred_percpu_work_fn). Harness model: a
 * plain NR_CPU_IDS array; the accessor resolves the acting cpu's
 * slot by TYPE (this_cpu_ptr dispatches the bare per-cpu symbol —
 * the kernel's accessor is compiler-builtin machinery; same effect). */
static struct deferred_percpu_work deferred_percpu_work[NR_CPU_IDS];

/* the per_cpu_ptr _Generic arm (declared at the macro — the C11
 * unselected-arm rule allows the late definition here). */
static struct deferred_percpu_work *h_dpw_slot(unsigned int cpu)
{
	return &deferred_percpu_work[cpu];
}

static inline struct deferred_percpu_work *h_dpw(void)
{
	return this_cpu_ptr(&deferred_percpu_work);
}

/* the D record's queue walks (harness OBSERVERS — the pin keeps no
 * llist lengths): walk the pin's llist order. */
static unsigned int h_llist_len(struct llist_head *h)
{
	struct llist_node *pos;
	unsigned int n = 0;

	for (pos = h->first; pos; pos = pos->next)
		n++;
	return n;
}

/* lib/llist.h — llist_empty (verbatim read side). */
static inline bool llist_empty(struct llist_head *h)
{
	return !h->first;
}

/* the frozen deferred_percpu_work_fn forward declaration (the
 * extraction lands after the harness env, in oracle_generated.c —
 * the slub_cpu_dead forward-decl precedent): the M delivery handler
 * AND the irq_work_sync below call it. */
static void deferred_percpu_work_fn(struct irq_work *work);

/* M-B.38 (flush row) — irq_work_sync (kernel/work_irq.c): wait for a
 * queued work's completion. Single-threaded: the SYNC performs the
 * delivery, gated exactly like the M leg (the queued flag pre-clears
 * before the body). Its only caller is the frozen
 * deferred_work_barrier's for_each_possible_cpu leg (the M op runs
 * its own scripted irq exit). */
static inline void irq_work_sync(struct irq_work *work)
{
	if (work->pending) {
		work->pending = false;	/* the raise pre-clears */
		deferred_percpu_work_fn(work);
	}
}

/* include/linux/types.h:261-263 (CONFIG_KVFREE_RCU_BATCHED = y —
 * mm/Kconfig:168 def_bool y; the harness config selects the BATCHED
 * variant). */
struct kvfree_rcu_head {
	struct kvfree_rcu_head *next;
};

/* The deferred_percpu_work_fn objs_by_rcu leg hands each entry to
 * kvfree_call_rcu = the batched kvfree_rcu subsystem
 * (slab_common.c:2022 — kfree_rcu_cpu, the page-cache workers, the
 * monitor: not an implemented input; irq-recheck.md §5) and the queue's
 * only producer (kfree_call_rcu_nolock's fallback) is no corpus op —
 * the W op's fail: fallback is FATAL. Dead-branch fail-loud discipline
 * (the free_new_slab_nolock precedent): reaching either is a modeling
 * gap, not a silent drop. */
static void *kvmalloc_obj_start_addr(void *x)
{
	(void)x;
	fprintf(stderr, "FATAL: kvmalloc_obj_start_addr reached "
			"(the objs_by_rcu drain leg is dead — irq-recheck.md §5)\n");
	abort();
}

static void kvfree_call_rcu(struct kvfree_rcu_head *head, void *ptr)
{
	(void)head;
	(void)ptr;
	fprintf(stderr, "FATAL: kvfree_call_rcu reached (the batched "
			"kvfree_rcu subsystem is out of slice — irq-recheck.md §5)\n");
	abort();
}

/* the __kfree_rcu_sheaf lockdep legs (DEFINE_WAIT_OVERRIDE_MAP
 * kfree_rcu_sheaf_map, slub.c:6188 — LOCKDEP off: the map and the
 * acquire/release are inert). */
static int kfree_rcu_sheaf_map;
#define lock_map_acquire_try(m) do { (void)(m); } while (0)
#define lock_map_release(m)     do { (void)(m); } while (0)

/* _RET_IP_ — the caller address (debug-only — set_track dead; the
 * harness model: 0). */
#define _RET_IP_ 0ul
#define _THIS_IP_ 0ul	/* the frozen deferred_percpu_work_fn __slab_free
			 * leg (debug-only — the same model, M-B.37) */

/* ---- the token/param macros (slab.h:527-538 + 940-955 — the
 * PARTITION_CACHES/SLAB_BUCKETS-off forms) ---- */
#define DECL_TOKEN_PARAM(_token)
#define _PASS_TOKEN_PARAM(_token)
#define PASS_TOKEN_PARAM(_token)	((kmalloc_token_t){})
#define DECL_TOKEN_PARAMS(_size, _token) size_t (_size)
#define PASS_TOKEN_PARAMS(_size, _token) (_size)
#define DECL_BUCKET_PARAMS(_size, _b)	size_t (_size)
#define PASS_BUCKET_PARAMS(_size, _b)	(_size)
#define PASS_BUCKET_PARAM(_b)		NULL
#define DECL_KMALLOC_PARAMS(_size, _b, _token) DECL_BUCKET_PARAMS(_size, _b) \
					       DECL_TOKEN_PARAM(_token)
#define PASS_KMALLOC_PARAMS(_size, _b, _token) PASS_BUCKET_PARAMS(_size, _b) \
					       _PASS_TOKEN_PARAM(_token)
/* slab.h:840 — the compile-time index macro. */
#define kmalloc_index(s) __kmalloc_index(s, true)

/* ---- the current/mempolicy model (apply_strict_numa_policy's dead
 * branch — strict_numa never enabled; the nodes field scalar for the
 * harness node_isset — recorded) ---- */
struct mempolicy {
	unsigned short mode;
	unsigned long nodes;
};
static struct { struct mempolicy *mempolicy; } harness_current = {
	.mempolicy = NULL
};
#define current (&harness_current)
#define MPOL_BIND 2	/* uapi/linux/mempolicy.h:22 (enum position) */
static inline unsigned int mempolicy_slab_node(void) { return 0; }
/* topology.h:165-168 — x86 (!HAVE_MEMORYLESS_NODES). */
static inline int numa_mem_id(void) { return numa_node_id(); }

/* ---- the NUMA zonelist walk model (get_from_any_partial /
 * __refill_objects_any — single node {0}; the M-B.10 UNMOVABLE
 * zonelist order; the corpus gfp all highest=NORMAL → all zones
 * iterated; get_cycles 0 → the defrag gate passes; the nr_partial >
 * min_partial gate fails during init → the walk yields NULL/0 ≡ the
 * mirror's recorded ≡ None). ---- */
struct zone { enum zone_type idx; };
struct zoneref { struct zone *zone; };
struct zonelist { struct zoneref _zones[3]; };
static struct zone harness_zone_normal = { ZONE_NORMAL };
static struct zone harness_zone_dma32 = { ZONE_DMA32 };
static struct zone harness_zone_dma = { ZONE_DMA };
static struct zonelist harness_zonelist = {
	{ { &harness_zone_normal }, { &harness_zone_dma32 },
	  { &harness_zone_dma } }
};
static inline struct zonelist *node_zonelist(int nid, gfp_t flags)
{
	(void)nid; (void)flags;
	return &harness_zonelist;
}
static inline int zone_to_nid(const struct zone *zone)
{
	(void)zone;
	return 0;
}
/* cpusets disabled-at-boot (the mirror's record). */
static inline bool cpuset_zone_allowed(struct zone *zone, gfp_t flags)
{
	(void)zone; (void)flags;
	return true;
}
static inline unsigned int read_mems_allowed_begin(void) { return 0; }
static inline int read_mems_allowed_retry(unsigned int cookie)
{
	(void)cookie;
	return 0;
}
static inline unsigned long long get_cycles(void) { return 0; }
#define for_each_zone_zonelist(zone, z, zl, highest) \
	for ((z) = (zl)->_zones; (z) < (zl)->_zones + 3; (z)++) \
		if ((zone) = (z)->zone, (zone)->idx <= (highest))

/* ---- the list primitives (list.h:369-380/570-607 copies) ---- */
static inline void __list_splice(const struct list_head *list,
		struct list_head *prev, struct list_head *next)
{
	struct list_head *first = list->next;
	struct list_head *last = list->prev;

	first->prev = prev;
	next->prev = last;
	prev->next = first;
	last->next = next;
}
static inline void list_splice_tail(struct list_head *list,
		struct list_head *head)
{
	if (!list_empty(list))
		__list_splice(list, head->prev, head);
}
/* M-B.38 (flush row) — the splice/move legs the frozen
 * __kmem_cache_do_shrink/barn_shrink need (include/linux/list.h
 * copies, same discipline as __list_splice/list_splice_tail above;
 * list_move uses the harness's simplified list_del — the poison
 * comment at the block head). */
static inline void list_splice(const struct list_head *list,
		struct list_head *head)
{
	if (!list_empty(list))
		__list_splice(list, head, head->next);
}
static inline void list_splice_init(struct list_head *list,
		struct list_head *head)
{
	if (!list_empty(list)) {
		__list_splice(list, head, head->next);
		INIT_LIST_HEAD(list);
	}
}
static inline void list_move(struct list_head *list, struct list_head *head)
{
	list_del(list);
	list_add(list, head);
}
static inline void list_bulk_move_tail(struct list_head *head,
		struct list_head *first, struct list_head *last)
{
	first->prev->next = last->next;
	last->next->prev = first->prev;

	head->prev->next = first;
	first->prev = head->prev;

	last->next = head;
	head->prev = last;
}

/* slab.h:533 — the PARTITION_CACHES-off token no-op (moved ahead of
 * the batch-3 chain inlines — they consume the type). */
typedef struct {} kmalloc_token_t;
#define __kmalloc_token(...) ((kmalloc_token_t){})



/* ---- the kmalloc/kmem_cache chain inlines + macros ---- */

/* forward declarations — the batch-2 helpers the inlines below consume
 * (they land after this block in the file). */
static inline unsigned int __kmalloc_index(size_t size, bool size_is_constant);
static inline enum kmalloc_cache_type kmalloc_type(gfp_t flags,
						   kmalloc_token_t token);

/* mm/slab.h:52-58 — the kmalloc_flags chain. */
static inline void *_kmalloc_flags_noprof(size_t size, gfp_t flags,
		unsigned int alloc_flags, int node, kmalloc_token_t token)
{
	(void)token;
	return __kmalloc_flags_noprof(size, flags, alloc_flags, node);
}
#define kmalloc_flags_noprof(...) \
	_kmalloc_flags_noprof(__VA_ARGS__, __kmalloc_token(__VA_ARGS__))
#define kmalloc_flags(...)		alloc_hooks(kmalloc_flags_noprof(__VA_ARGS__))

/* slab.h:1187-1203 — the kmalloc_node chain (the constant-fold path). */
static inline void *_kmalloc_node_noprof(size_t size, gfp_t flags, int node,
		kmalloc_token_t token)
{
	if (__builtin_constant_p(size) && size) {
		unsigned int index;

		if (size > KMALLOC_MAX_CACHE_SIZE)
			return __kmalloc_large_node_noprof(size, flags, node);

		index = kmalloc_index(size);
		return __kmalloc_cache_node_noprof(
				kmalloc_caches[kmalloc_type(flags, token)][index],
				flags, node, size);
	}
	return __kmalloc_node_noprof(size, flags, node);
}
#define kmalloc_node_noprof(...) \
	_kmalloc_node_noprof(__VA_ARGS__, __kmalloc_token(__VA_ARGS__))
#define kmalloc_node(...)		alloc_hooks(kmalloc_node_noprof(__VA_ARGS__))

/* alloc_tag.h:254-271 — the IDENTITY REDUCTION (recorded): PROFILING
 * off → alloc_hooks_tag's else branch is the identity; DEFINE_ALLOC_TAG
 * empty → the &_alloc_tag machinery unavailable in the harness. */
#define alloc_hooks(_do_alloc) (_do_alloc)

/* slab.h:856/918/1308 — the kmem_cache macros. */
#define kmem_cache_zalloc(_k, _flags) \
		kmem_cache_alloc(_k, (_flags)|__GFP_ZERO)
#define kmem_cache_alloc(...) \
		alloc_hooks(kmem_cache_alloc_noprof(__VA_ARGS__))
#define kmem_cache_alloc_node(...) \
		alloc_hooks(kmem_cache_alloc_node_noprof(__VA_ARGS__))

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
#define __GFP_NOFAIL	  ((__force gfp_t)BIT(___GFP_NOFAIL_BIT))
#define __GFP_NORETRY	  ((__force gfp_t)BIT(___GFP_NORETRY_BIT))
#define __GFP_NOMEMALLOC  ((__force gfp_t)BIT(___GFP_NOMEMALLOC_BIT))

/* The generated __do_kmalloc_node (fragment mm/slub.c:5475-5498) —
 * forward for the __kmalloc_nolock_noprof modeling below. */
void *__do_kmalloc_node(kmem_buckets *b, gfp_t flags, int node,
			kmalloc_token_t token,
			const struct slab_alloc_context *ac);

/* slub.c:5525-5603 — LIVE from M-B.37 (the __kfree_rcu_sheaf
 * bootstrap's NOLOCK sheaf charge: the frozen
 * __kmalloc_flags_noprof's else arm routes it). MODELED, not the
 * frozen extraction (the single-thread + x86-64 fold, each leg
 * cited): the VM_WARNs are config-dead; `gfp_flags |=
 * __GFP_NOWARN | __GFP_NOMEMALLOC` is INERT in the harness buddy
 * (no reclaim-reserve distinction — the seeded-domain outcome
 * equality, docs/design/irq-recheck.md); can_spin_trylock() TRUE
 * (!PREEMPT_RT, nothing contends); the `size >
 * KMALLOC_MAX_CACHE_SIZE → NULL` leg is outcome-equal to the
 * normal chain's large-kmalloc FATAL stub (sheaf sizes ≤ 512 — the
 * corpus); the `__CMPXCHG_DOUBLE` gate PASSES on the modeled
 * x86-64 architecture (slub.c:8853 sets it there — the harness
 * does not model the internal flag bit); `kmem_cache_debug(s)`
 * off; the `alloc_from_pcs(gfp, ac->alloc_flags) + ___slab_alloc
 * (at most twice)` sequence IS the harness's __do_kmalloc_node
 * chain (the frozen alloc side, NOLOCK riding ac->alloc_flags);
 * the larger-bucket RETRY arm is single-threaded DEAD
 * (alloc_from_pcs never declines; an OOM NULL reaches the caller's
 * `!empty` fail anyway); the success legs (maybe_wipe/
 * slab_post_alloc_hook/kasan_kmalloc) are dead hooks. */
static void *__kmalloc_nolock_noprof(size_t size, gfp_t gfp_flags,
				     int node,
				     const struct slab_alloc_context *ac)
{
	gfp_flags |= __GFP_NOWARN | __GFP_NOMEMALLOC;

	if (unlikely(!size))
		return ZERO_SIZE_PTR;

	return __do_kmalloc_node(NULL, gfp_flags, node,
				 PASS_TOKEN_PARAM(token), ac);
}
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

/* to_alloc_flags (slab.h:30-37 — verbatim; the __kfree_rcu_sheaf
 * bootstrap's alloc_empty_sheaf flags, M-B.37). SLAB_FREE_NOLOCK (the
 * 0x1 define above) maps to SLAB_ALLOC_NOLOCK (also 0x1). */
static inline unsigned int to_alloc_flags(unsigned int free_flags)
{
	if (free_flags & SLAB_FREE_NOLOCK)
		return SLAB_ALLOC_NOLOCK;
	else
		return SLAB_ALLOC_DEFAULT;
}

/* free_flags_allow_spinning (slab.h:43-46 — verbatim; the
 * __kfree_rcu_sheaf allow_spin source, M-B.37). */
static inline bool free_flags_allow_spinning(const unsigned int free_flags)
{
	return !(free_flags & SLAB_FREE_NOLOCK);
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

#define spin_trylock_irqsave(l, f) h_spin_trylock_irqsave((l), &(f), __LINE__)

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

/* (the node-partial family — set/clear_node_partial_state +
 * slab_set/clear/test_node_partial: the frozen fragments (slub.c:3577-3623)
 * are EXTRACTED by the generator (the pre-block before __add_partial);
 * the harness's earlier no-op-bit models are retired — __slab_free's
 * on_node_partial decision consumes the real bit.) */

/* ------------------------------------------------------------------ */
/* Harness-environment stubs — batch 2 (the compiler-enumerated        */
/* surface: the config-off no-ops + the faithful helper transcriptions */
/* the fragments call). Citations are to the frozen reference tree.    */
/* ------------------------------------------------------------------ */

/* the extra IS_ENABLED pins for the transcriptions below (both unset
 * in the reference .config). */
#define _enabled_CONFIG_DMA_BOUNCE_UNALIGNED_KMALLOC 0
#define _enabled_CONFIG_PROFILE_ALL_BRANCHES         0
#define _enabled_CONFIG_PREEMPT_RT                   0

/* forward declarations — the gen-defined statics this block references
 * (definitions land with the fragment include below; the prototypes are
 * compatible by construction). */
static inline struct kmem_cache_node *get_node(struct kmem_cache *s, int node);
static inline struct node_barn *get_barn_node(struct kmem_cache *s, int node);
static void free_empty_sheaf(struct kmem_cache *s, struct slab_sheaf *sheaf);
static inline unsigned int order_objects(unsigned int order, unsigned int size);

/* ---- config-off no-ops (each cites the frozen config-off variant) ---- */

/* kasan.h:131-135 — kasan_enabled() false (KASAN off) → {}. */
static inline void kasan_poison_slab(struct slab *slab) { (void)slab; }

/* slub.c:2333-2335 (init), 2347-2349 (early), 2337-2340 (alloc),
 * 2342-2344 (free) — the SLAB_OBJ_EXT-off family. */
static inline void init_slab_obj_exts(struct slab *slab) { (void)slab; }
static inline void alloc_slab_obj_exts_early(struct kmem_cache *s,
					     struct slab *slab)
{
	(void)s;
	(void)slab;
}
static int alloc_slab_obj_exts(struct slab *slab, struct kmem_cache *s,
			       gfp_t gfp, unsigned int alloc_flags)
{
	(void)slab;
	(void)s;
	(void)gfp;
	(void)alloc_flags;
	return 0;
}
static inline void free_slab_obj_exts(struct slab *slab, bool allow_spin)
{
	(void)slab;
	(void)allow_spin;
}
/* the obj_exts read — the struct field is #ifdef-excluded (OBJ_EXT
 * off), so the value is the config-off 0 (recorded: equivalent — the
 * account_slab memcg gate is dead anyway). */
static inline unsigned long slab_obj_exts(struct slab *slab)
{
	(void)slab;
	return 0;
}
/* slub.c:2329-2331 — the SLAB_OBJ_EXT-off codetag marker. */
static inline void mark_obj_codetag_empty(const void *obj) { (void)obj; }

/* memcontrol.h:1827-1830 (kmem_disabled → true), :1862-1865
 * (kmem_online → false) — the MEMCG-off family. */
static inline bool mem_cgroup_kmem_disabled(void) { return true; }
static inline bool memcg_kmem_online(void) { return false; }

/* alloc_tag.h:244 — PROFILING off → permanently disabled. */
static inline bool mem_alloc_profiling_permanently_disabled(void)
{
	return true;
}
/* slab.h:588-598 — verbatim (both gates false → false). */
static inline bool need_kmalloc_no_objext(void)
{
	if (!mem_alloc_profiling_permanently_disabled())
		return true;

	if (!mem_cgroup_kmem_disabled() &&
			(KMALLOC_NORMAL == KMALLOC_RECLAIM))
		return true;

	return false;
}
/* slab.h:650-653 — MEMCG off. */
static inline bool cache_needs_objcg(struct kmem_cache *cache)
{
	(void)cache;
	return false;
}
/* slub.c:2496-2498 — PROFILING off. */
static inline void slab_obj_ext_has_codetag_init(void) { }
/* slub.c:3411-3414 — FREELIST_RANDOM off. */
static inline int init_cache_random_seq(struct kmem_cache *s)
{
	(void)s;
	return 0;
}
/* slab.h:900 — FREELIST_RANDOM off. */
static inline void cache_random_seq_destroy(struct kmem_cache *cachep)
{
	(void)cachep;
}

/* ---- sysfs/debugfs/cpuhp/notifier registration (the unobservable
 *      surface: kobject/debugfs entry creation + hotplug registration;
 *      the baseline's real sysfs_slab_add (slab.h:308 SLAB_SUPPORTS_SYSFS:
 *      SYSFS=y && !SLUB_TINY) + debugfs_slab_add (slub.c:350: DEBUG_FS &&
 *      SLUB_DEBUG) return 0 on success — the failure paths unreachable
 *      in the corpus; debugfs_slab_add only fires under SLAB_STORE_USER
 *      (never set). cpuhp registration (cpuhotplug.h:309-317) installs
 *      callbacks that never run in the oracle. ---- */

static inline int sysfs_slab_add(struct kmem_cache *s) { (void)s; return 0; }
static inline void debugfs_slab_add(struct kmem_cache *s) { (void)s; }

enum { CPUHP_SLUB_DEAD = 0 };	/* cpuhotplug.h:71 (harness-internal) */
/* M-B.24 offline — the registration CAPTURES the callbacks (the
 * frozen slub.c kmem_cache_init :8797 installs them); the D record
 * invokes the captured teardown (the FROZEN slub_cpu_dead, generated
 * below). slub_cpu_setup stays a harness stub (the single-node early
 * return :4216-4218 — the recorded inert leg, flush.rs's model). */
static int slub_cpu_setup(unsigned int cpu) { (void)cpu; return 0; }
/* the FROZEN slub_cpu_dead (generated below) — forward declaration
 * for the frozen kmem_cache_init's registration above it (the
 * harness forward-declaration pattern). */
static int slub_cpu_dead(unsigned int cpu);
static int (*h_cpuhp_startup)(unsigned int);
static int (*h_cpuhp_teardown)(unsigned int);
#define cpuhp_setup_state_nocalls(state, name, startup, teardown) \
	({ (void)(state); (void)(name); h_cpuhp_startup = (startup); \
	   h_cpuhp_teardown = (teardown); 0; })

/* node.h:158-173 — the MEMORY_HOTPLUG-off stub family. */
struct notifier_block {
	int (*notifier_call)(struct notifier_block *nb, unsigned long action,
			     void *v);
	int priority;
};
typedef int (*notifier_fn_t)(struct notifier_block *nb, unsigned long action,
			     void *v);
#define SLAB_CALLBACK_PRI 1	/* memory.h:143 */
static int slab_memory_callback(struct notifier_block *self,
				unsigned long action, void *arg)
{
	/* MEMORY_HOTPLUG off — registration is a no-op; never called. */
	(void)self;
	(void)action;
	(void)arg;
	return 0;
}
static inline int hotplug_node_notifier(notifier_fn_t fn, int pri)
{
	(void)fn;
	(void)pri;
	return 0;
}

/* ---- kmalloc geometry helpers (transcriptions) ---- */

#define BUG()  abort()	/* the harness has no kernel BUG machinery */
/* Deviation: the real BUILD_BUG_ON_MSG (compiletime_assert) only fires
 * on the size_is_constant=true path (slab.h:834); the oracle call site
 * passes false. */
#define BUILD_BUG_ON_MSG(cond, msg) do { } while (0)

/* fls — the bit position of the highest set bit (log2.h family). */
static inline unsigned int harness_fls(unsigned int x)
{
	unsigned int r = 0;

	while (x) {
		r++;
		x >>= 1;
	}
	return r;
}
#define fls(x) harness_fls(x)

/* slab.h:798-838 — verbatim (KMALLOC_MIN_SIZE=8 → the 96/192 cases
 * live; the >2MB path BUGs — unreachable, aligned sizes <= 8192). */
static inline unsigned int __kmalloc_index(size_t size,
					   bool size_is_constant)
{
	if (!size)
		return 0;

	if (size <= KMALLOC_MIN_SIZE)
		return KMALLOC_SHIFT_LOW;

	if (KMALLOC_MIN_SIZE <= 32 && size > 64 && size <= 96)
		return 1;
	if (KMALLOC_MIN_SIZE <= 64 && size > 128 && size <= 192)
		return 2;
	if (size <=          8) return 3;
	if (size <=         16) return 4;
	if (size <=         32) return 5;
	if (size <=         64) return 6;
	if (size <=        128) return 7;
	if (size <=        256) return 8;
	if (size <=        512) return 9;
	if (size <=       1024) return 10;
	if (size <=   2 * 1024) return 11;
	if (size <=   4 * 1024) return 12;
	if (size <=   8 * 1024) return 13;
	if (size <=  16 * 1024) return 14;
	if (size <=  32 * 1024) return 15;
	if (size <=  64 * 1024) return 16;
	if (size <= 128 * 1024) return 17;
	if (size <= 256 * 1024) return 18;
	if (size <= 512 * 1024) return 19;
	if (size <= 1024 * 1024) return 20;
	if (size <=  2 * 1024 * 1024) return 21;

	if (!IS_ENABLED(CONFIG_PROFILE_ALL_BRANCHES) && size_is_constant)
		BUILD_BUG_ON_MSG(1, "unexpected size in kmalloc_index()");
	else
		BUG();

	/* Will never be reached. Needed because the compiler may complain */
	return -1;
}

/* dma-mapping.h:730-737 — x86: ARCH_HAS_DMA_MINALIGN unset → 1. */
#define dma_get_cache_alignment() 1
/* the swiotlb allocation — false at boot (no swiotlb in the oracle). */
static inline bool is_swiotlb_allocated(void) { return false; }

/* slab_common.c:960-968 — verbatim (DMA_BOUNCE off → minalign stays 1;
 * max(1, arch_slab_minalign()=8) = 8 — no bucket re-alignment). */
static unsigned int __kmalloc_minalign(void)
{
	unsigned int minalign = dma_get_cache_alignment();

	if (IS_ENABLED(CONFIG_DMA_BOUNCE_UNALIGNED_KMALLOC) &&
	    is_swiotlb_allocated())
		minalign = ARCH_KMALLOC_MINALIGN;

	return max(minalign, arch_slab_minalign());
}

/* slab.h:419-422 — verbatim. */
static inline unsigned int size_index_elem(unsigned int bytes)
{
	return (bytes - 1) / 8;
}

/* slab.h:533 — the PARTITION_CACHES-off token no-op (batch 2 had it;
 * moved ahead of the batch-3 chain inlines that consume the type). */

/* slab.h:748-751 — verbatim (ZONE_DMA on, MEMCG off). */
#define KMALLOC_NOT_NORMAL_BITS					\
	(__GFP_RECLAIMABLE |					\
	(IS_ENABLED(CONFIG_ZONE_DMA)   ? __GFP_DMA : 0) |	\
	(IS_ENABLED(CONFIG_MEMCG) ? __GFP_ACCOUNT : 0))

/* slab.h:753-784 — verbatim (the PARTITION branches are #ifdef-excluded). */
static inline enum kmalloc_cache_type kmalloc_type(gfp_t flags,
						   kmalloc_token_t token)
{
	(void)token;
	if (likely((flags & KMALLOC_NOT_NORMAL_BITS) == 0))
		return KMALLOC_NORMAL;

	if (IS_ENABLED(CONFIG_ZONE_DMA) && (flags & __GFP_DMA))
		return KMALLOC_DMA;
	if (!IS_ENABLED(CONFIG_MEMCG) || (flags & __GFP_RECLAIMABLE))
		return KMALLOC_RECLAIM;
	else
		return KMALLOC_CGROUP;
}

/* slab.h:431-449 — verbatim. */
static inline struct kmem_cache *
kmalloc_slab(size_t size, kmem_buckets *b, gfp_t flags, kmalloc_token_t token,
	     unsigned int alloc_flags)
{
	unsigned int index;
	enum kmalloc_cache_type type = kmalloc_type(flags, token);

	if (alloc_flags & SLAB_ALLOC_NO_OBJ_EXT)
		type = KMALLOC_NO_OBJ_EXT;

	if (!b)
		b = &kmalloc_caches[type];
	if (size <= 192)
		index = kmalloc_size_index[size_index_elem(size)];
	else
		index = fls(size - 1);

	return (*b)[index];
}

/* slab_common.c:799-824 — verbatim. NOTE: dead at d.1 runtime — every
 * d.1 cache carries SLAB_NO_SHEAVES (calculate_sheaf_capacity gen :509-511
 * returns 0 before the roundup call); compile-surface only. */
size_t kmalloc_size_roundup(size_t size)
{
	if (size && size <= KMALLOC_MAX_CACHE_SIZE) {
		struct kmem_cache *s;

		s = kmalloc_slab(size, NULL, GFP_KERNEL, __kmalloc_token(0),
				 SLAB_ALLOC_DEFAULT);
		return s->object_size;
	}

	/* Above the smaller buckets, size is a multiple of page size. */
	if (size && size <= KMALLOC_MAX_SIZE)
		return PAGE_SIZE << get_order(size);

	/*
	 * Return 'size' for 0 - kmalloc() returns ZERO_SIZE_PTR
	 * and very large size - kmalloc() may fail.
	 */
	return size;
}

/* math.h family — the harness model (KMALLOC_MIN_SIZE=8 → the BUILD_BUG_ON
 * condition is compile-time false). */
static inline bool is_power_of_2(unsigned long x)
{
	return x && !(x & (x - 1));
}

/* slab_common.c:924-958 — verbatim. KMALLOC_MIN_SIZE=8 → the first loop
 * (i=8; i<8) never runs; the >=64/>=128 blocks are config-dead. Kept
 * verbatim — the dead conditions are config facts, not choices. */
void setup_kmalloc_cache_index_table(void)
{
	unsigned int i;

	BUILD_BUG_ON(KMALLOC_MIN_SIZE > 256 ||
		!is_power_of_2(KMALLOC_MIN_SIZE));

	for (i = 8; i < KMALLOC_MIN_SIZE; i += 8) {
		unsigned int elem = size_index_elem(i);

		if (elem >= ARRAY_SIZE(kmalloc_size_index))
			break;
		kmalloc_size_index[elem] = KMALLOC_SHIFT_LOW;
	}

	if (KMALLOC_MIN_SIZE >= 64) {
		/*
		 * The 96 byte sized cache is not used if the alignment
		 * is 64 byte.
		 */
		for (i = 64 + 8; i <= 96; i += 8)
			kmalloc_size_index[size_index_elem(i)] = 7;

	}

	if (KMALLOC_MIN_SIZE >= 128) {
		for (i = 128 + 8; i <= 192; i += 8)
			kmalloc_size_index[size_index_elem(i)] = 8;
	}
}

/* ---- slab geometry: order selection (transcriptions) ---- */

#define MAX_OBJS_PER_PAGE 32767	/* slub.c:311 (slab.objects is u15) */
#define ENOSYS 38		/* uapi/asm-generic/errno.h */

/* the golden target: 4 present CPUs (CPUs=4; the mirror's ref_order_cfg
 * nr_present_cpus=4 — the same derivation input). */
static inline unsigned int num_present_cpus(void) { return NR_CPU_IDS; }

/* slub.c:7692-7710 — verbatim. */
static inline unsigned int calc_slab_order(unsigned int size,
		unsigned int min_order, unsigned int max_order,
		unsigned int fract_leftover)
{
	unsigned int order;

	for (order = min_order; order <= max_order; order++) {

		unsigned int slab_size = (unsigned int)PAGE_SIZE << order;
		unsigned int rem;

		rem = slab_size % size;

		if (rem <= slab_size / fract_leftover)
			break;
	}

	return order;
}

/* slub.c:7712-7772 — verbatim (slub_min_objects=0 → the derived
 * min_objects = 4*(fls(num_present_cpus()=4)+1) = 16; the mirror's
 * calculate_order (geometry.rs:219) derives identically). */
static inline int calculate_order(unsigned int size)
{
	unsigned int order;
	unsigned int min_objects;
	unsigned int max_objects;
	unsigned int min_order;

	min_objects = slub_min_objects;
	if (!min_objects) {
		unsigned int nr_cpus = num_present_cpus();
		if (nr_cpus <= 1)
			nr_cpus = nr_cpu_ids;
		min_objects = 4 * (fls(nr_cpus) + 1);
	}
	/* min_objects can't be 0 because get_order(0) is undefined */
	max_objects = max(order_objects(slub_max_order, size), 1U);
	min_objects = min(min_objects, max_objects);

	min_order = max_t(unsigned int, slub_min_order,
			  get_order(min_objects * size));
	if (order_objects(min_order, size) > MAX_OBJS_PER_PAGE)
		return get_order(size * MAX_OBJS_PER_PAGE) - 1;

	for (unsigned int fraction = 16; fraction > 1; fraction /= 2) {
		order = calc_slab_order(size, min_order, slub_max_order,
					fraction);
		if (order <= slub_max_order)
			return order;
	}

	/*
	 * Doh this slab cannot be placed using slab_max_order.
	 */
	order = get_order(size);
	if (order <= MAX_PAGE_ORDER)
		return order;
	return -ENOSYS;
}

/* ---- reciprocal (lib/math/reciprocal_div.c:17-32 — verbatim; the
 *      do_div 64/32 form reduces to the u64 quotient) ---- */

static struct reciprocal_value reciprocal_value(u32 d)
{
	struct reciprocal_value R;
	u64 m;
	int l;

	l = fls(d - 1);
	m = ((1ULL << 32) * ((1ULL << l) - d));
	m /= d;
	++m;
	R.m = (u32)m;
	R.sh1 = min(l, 1);
	R.sh2 = max(l - 1, 0);

	return R;
}

/* ---- kmem_cache_flags + the min_partial constants ---- */

/* slub.c:1982-2032 — REDUCTION (recorded): slub_debug tunable = 0
 * (slub.c:1021 default; no slub_debug= boot param) + slub_debug_string
 * = NULL (slub.c:1022 __ro_after_init; set only by the boot-param
 * parser) → the parse loop never runs → the tail `return flags |
 * slub_debug_local` is flags | 0. The SLAB_NO_USER_FLAGS early return
 * and the NOLEAKTRACE mask leave the result unchanged. */
static inline slab_flags_t kmem_cache_flags(slab_flags_t flags,
					    const char *name)
{
	(void)name;
	return flags;
}

/* mm/slab.h:952-955 — verbatim (kmem_cache_debug_flags false → the
 * SLAB_STORE_USER gate is dead for the default caches). */
static inline bool slub_debug_orig_size(struct kmem_cache *s)
{
	return (kmem_cache_debug_flags(s, SLAB_STORE_USER) &&
			(s->flags & SLAB_KMALLOC));
}

#define MIN_PARTIAL 5	/* slub.c:278 (SLUB_TINY off) */
#define MAX_PARTIAL 10	/* slub.c:285 */
#define DEBUG_METADATA_FLAGS (SLAB_RED_ZONE | SLAB_POISON | SLAB_STORE_USER)
				/* slub.c:307 */
static int disable_higher_order_debug;	/* slub.c:1023 — default 0 */

/* ---- struct track (slub.c:328-336; STACKDEPOT=y → the handle) ---- */

typedef u32 depot_stack_handle_t;	/* stackdepot.h:25 */

struct track {
	unsigned long addr;	/* Called from address */
	depot_stack_handle_t handle;
	int cpu;		/* Was running on cpu */
	int pid;		/* Pid context */
	unsigned long when;	/* When did the operation occur */
};

/* slub.c:6903-6960 — LIVE from M-B.37 (the irq row): the FROZEN body
 * is now EXTRACTED into the generated fragments (the kfree_nolock
 * extraction) — the J op reaches it: the free_to_pcs(false) fast path
 * and the defer_free fallback (docs/design/irq-recheck.md). The
 * M-B.13-era dead-branch stub is retired. The prototype precedes the
 * __free_empty_sheaf NOLOCK arm (whose post-alloc_trylock decline is
 * itself single-threaded-dead — frozen verbatim both sides). */
void kfree_nolock(const void *object);

/* ---- sheaf free + the dead-branch fail-louds ---- */

/* slub.c:2846-2866 — verbatim (mark_obj_codetag_empty/VM_WARN_ON_ONCE/
 * stat are the config-off no-ops above). */
static void __free_empty_sheaf(struct kmem_cache *s, struct slab_sheaf *sheaf,
			       unsigned int free_flags)
{
	if (s->flags & SLAB_KMALLOC)
		mark_obj_codetag_empty(sheaf);

	VM_WARN_ON_ONCE(sheaf->size > 0);

	if (unlikely(free_flags & SLAB_FREE_NOLOCK))
		kfree_nolock(sheaf);
	else
		kfree(sheaf);

	stat(s, SHEAF_FREE);
}

/* slub.c:3539-3546 — DEAD branch: the only call site (gen :432) is the
 * alloc_from_new_slab trylock-failure path; the corpus's alloc_flags
 * always allow spinning (alloc_flags_allow_spinning(0) = true → the
 * spin_lock branch at gen :425). */
static inline void free_new_slab_nolock(struct kmem_cache *s,
					struct slab *slab)
{
	(void)s;
	(void)slab;
	fprintf(stderr, "FATAL: free_new_slab_nolock reached (dead branch)\n");
	abort();
}

/* slub.c:1737-1745 — verbatim guard; the POISON body is unreachable
 * (kmem_cache_debug_flags false: SLUB_DEBUG_ON unset, no slub_debug=). */
void setup_slab_debug(struct kmem_cache *s, struct slab *slab, void *addr)
{
	if (!kmem_cache_debug_flags(s, SLAB_POISON))
		return;

	(void)s;
	(void)slab;
	(void)addr;
	fprintf(stderr, "FATAL: setup_slab_debug POISON path reached\n");
	abort();
}

/* ---- the M-B.13f.2b create-path harness stubs ---- */

/* slab_nomerge (slab_common.c:60 — !IS_ENABLED(CONFIG_SLAB_MERGE_DEFAULT);
 * CONFIG_SLAB_MERGE_DEFAULT=y -> false — merging enabled). */
static bool slab_nomerge = false;

/* the slab_mutex (slab_common.c:350/394 — single-threaded -> no-op). */
struct mutex { int locked; };
static struct mutex slab_mutex;
#define mutex_lock(m)	  ((void)(m))
#define mutex_unlock(m)	((void)(m))

/* static_branch_enable/stack_depot_init (slab_common.c:336/338 — the
 * SLAB_DEBUG_FLAGS/SLAB_STORE_USER static-key inits; the corpus caches
 * carry no debug flags -> runtime-dead, compiled — no-op stubs). */
struct static_key { int dummy; };
static struct static_key slub_debug_enabled;
static inline void static_branch_enable(struct static_key *k) { (void)k; }
static inline void stack_depot_init(void) {}

/* kstrdup_const/kfree_const (slab_common.c:380/390 — the corpus names are
 * .rodata string literals -> kstrdup_const returns them as-is; kfree_const
 * no-ops on .rodata). */
static const char *kstrdup_const(const char *s, gfp_t flags)
{
	(void)flags;
	return s;
}
static void kfree_const(const char *s) { (void)s; }

/* kmem_cache_sanity_check (slab_common.c:118 — the CONFIG_DEBUG_VM unset
 * #else no-op; DEBUG_VM unset for the reference config). */
static inline int kmem_cache_sanity_check(const char *name, unsigned int size)
{
	(void)name;
	(void)size;
	return 0;
}

/* sysfs_slab_alias (slab_common.c:274 — the merge alias sysfs entry;
 * out of slice — no dump effect). */
static inline int sysfs_slab_alias(struct kmem_cache *s, const char *name)
{
	(void)s;
	(void)name;
	return 0;
}

/* ---- kmem_cache_create (the SLAB_BUCKETS-off dead branch) ---- */

static struct kmem_cache *kmem_buckets_cache;	/* slab_common.c global */

/* slab.h:393-403 → __kmem_cache_create_args (slab_common.c:318) — the
 * kmalloc_buckets branch (gen :1180-1183) is runtime-dead (the
 * IS_ENABLED(CONFIG_SLAB_BUCKETS)=0 pin) → fail-loud if reached. */
struct kmem_cache *kmem_cache_create(const char *name, size_t size,
				     unsigned int align, slab_flags_t flags,
				     void (*ctor)(void *))
{
	(void)name;
	(void)size;
	(void)align;
	(void)flags;
	(void)ctor;
	fprintf(stderr,
		"FATAL: kmem_cache_create reached (SLAB_BUCKETS off?)\n");
	abort();
}

/* ---- the __kmem_cache_release family (transcriptions) ---- */

/* kmem_cache_free — the d.1 heap-model stub RETIRED: the frozen body
 * (slub.c:6704 — virt_to_slab → slab_free; the debug gate compiles
 * out: SLAB_FREELIST_HARDENED unset + no slub_debug flags →
 * kmem_cache_debug_flags(s, SLAB_CONSISTENCY_CHECKS) == 0) is
 * extracted by the generator (the d.2 free family). */

/* nodemask.h:513 for_each_node → N_POSSIBLE; the harness possible =
 * {0} = [0, nr_node_ids). */
#define for_each_node(node) \
	for ((node) = 0; (node) < nr_node_ids; (node)++)

/* slub.c:3095-3139 — verbatim (WARN_ON is the expression form above). */
static void pcs_destroy(struct kmem_cache *s)
{
	int cpu;

	/*
	 * We may be unwinding cache creation that failed before or during
	 * the allocation of this.
	 */
	if (!s->cpu_sheaves)
		return;

	/* pcs->main can only point to the bootstrap sheaf, nothing to free */
	if (!cache_has_sheaves(s))
		goto free_pcs;

	for_each_possible_cpu(cpu) {
		struct slub_percpu_sheaves *pcs;

		pcs = per_cpu_ptr(s->cpu_sheaves, cpu);

		/* This can happen when unwinding failed cache creation. */
		if (!pcs->main)
			continue;

		WARN_ON(pcs->spare);
		WARN_ON(pcs->rcu_free);

		if (!WARN_ON(pcs->main->size)) {
			free_empty_sheaf(s, pcs->main);
			pcs->main = NULL;
		}
	}

free_pcs:
	free_percpu(s->cpu_sheaves);
	s->cpu_sheaves = NULL;
}

/* slub.c:7897-7918 — verbatim (the for_each_kmem_cache_node macro now
 * carries the real get_node gate). */
static void free_kmem_cache_nodes(struct kmem_cache *s)
{
	int node;
	struct kmem_cache_node *n;

	for_each_node(node) {
		struct node_barn *barn = get_barn_node(s, node);

		if (!barn)
			continue;

		WARN_ON(barn->nr_full);
		WARN_ON(barn->nr_empty);
		kfree(barn);
		s->per_node[node].barn = NULL;
	}

	for_each_kmem_cache_node(s, node, n) {
		s->per_node[node].node = NULL;
		kmem_cache_free(kmem_cache_node, n);
	}
}

/* slub.c:7920-7928 — verbatim (SLUB_STATS off → no cpu_stats free). */
void __kmem_cache_release(struct kmem_cache *s)
{
	cache_random_seq_destroy(s);
	pcs_destroy(s);
	free_kmem_cache_nodes(s);
}

/* ------------------------------------------------------------------ */
/* The frozen fragments (unmodified — generate_oracle.py extracts them) */
/* ------------------------------------------------------------------ */
/* ------------------------------------------------------------------ */
/* The real lock machinery (the shim contract at the lock block).      */
/* ------------------------------------------------------------------ */

enum { H_LK_SHEAF, H_LK_BARN, H_LK_LIST, H_LK_UNKNOWN, H_LK_NR };
static const char *const h_lk_cls[H_LK_NR] = { "sheaf", "barn", "list", "?" };

struct h_lk_site {
	const void *l;
	int cls;
	char name[64];
};
static struct h_lk_site h_lk_sites[256];
/* M-B.38: 64 -> 256 — the s/o ops sweep the WHOLE registry, so the
 * flush/shrink family classifies every boot cache's sheaf/list/barn
 * locks (the per-scenario fork keeps the table fresh per scenario;
 * the stderr witness prints only the class counters, not the table).
 */
static struct h_lk_site h_lk_scratch = { NULL, H_LK_UNKNOWN, "?" };

/* The lock's class + cache name (the sheaf lock — the cpu-0 pcs slot,
 * this_cpu_ptr's target single-threaded; the node list_lock; the barn
 * lock — the single node). Classified sites are cached; an unknown site
 * returns the "?" scratch site UNcached (the caches fill their
 * cpu_sheaves/per_node fields during the init chain while their locks
 * are already taken — re-classify at every acquire until it lands; the
 * "?" witness count is the leak detector for a never-classifying lock). */
static struct h_lk_site *h_lk_site(const void *l)
{
	unsigned int i;
	struct kmem_cache *s;

	for (i = 0; i < ARRAY_SIZE(h_lk_sites); i++) {
		if (h_lk_sites[i].l == l)
			return &h_lk_sites[i];
		if (h_lk_sites[i].l)
			continue;
		list_for_each_entry(s, &slab_caches, list) {
			int cls;

			if (s->cpu_sheaves &&
			    &s->cpu_sheaves->lock == (local_trylock_t *)l)
				cls = H_LK_SHEAF;
			else if (s->per_node[0].node &&
				 &s->per_node[0].node->list_lock == l)
				cls = H_LK_LIST;
			else if (s->per_node[0].barn &&
				 &s->per_node[0].barn->lock == l)
				cls = H_LK_BARN;
			else
				continue;
			h_lk_sites[i].l = l;
			h_lk_sites[i].cls = cls;
			snprintf(h_lk_sites[i].name,
				 sizeof(h_lk_sites[i].name), "%s", s->name);
			return &h_lk_sites[i];
		}
		/* still unknown: a scratch site, NOT cached (the site is
		 * re-classified at every acquire — caches fill their
		 * per_node fields during the init chain); the "?" count
		 * in the witness is the leak detector. */
		h_lk_scratch.cls = H_LK_UNKNOWN;
		return &h_lk_scratch;
	}
	fprintf(stderr, "FATAL: the lock-site table overflowed\n");
	abort();
}

#define H_LK_STACK 32
static struct {
	const void *l;
	int cls;
} h_helds[H_LK_STACK];
static unsigned int h_nh;
static unsigned long long h_nest[H_LK_NR][H_LK_NR];
static unsigned long long h_cls_acq[H_LK_NR];

static int h_held_idx(const void *l)
{
	unsigned int i;

	for (i = 0; i < h_nh; i++)
		if (h_helds[i].l == l)
			return (int)i;
	return -1;
}

static void h_lk_fail(const char *what, const struct h_lk_site *site,
		      int line)
{
	fprintf(stderr,
		"FATAL: lock discipline: %s on the %s lock of cache %s (oracle_main line %d)\n",
		what, h_lk_cls[site->cls], site->name, line);
	abort();
}

static void h_lk_push(const void *l, const struct h_lk_site *site)
{
	if (h_nh >= H_LK_STACK) {
		fprintf(stderr,
			"FATAL: lock discipline: the held stack overflowed\n");
		abort();
	}
	if (h_nh)
		h_nest[h_helds[h_nh - 1].cls][site->cls]++;
	h_helds[h_nh].l = l;
	h_helds[h_nh].cls = site->cls;
	h_nh++;
	h_lk_acquires++;
	h_cls_acq[site->cls]++;
}

/* The blocking acquire (a held lock here is a self-deadlock — the
 * single-threaded model can never block); irqsave masks the mirror. */
static void h_lk_acquire(const void *l, int irqsave, unsigned long *saved,
			 int line)
{
	const struct h_lk_site *site = h_lk_site(l);

	if (h_held_idx(l) >= 0)
		h_lk_fail("blocking acquire while held", site, line);
	h_lk_push(l, site);
	if (irqsave) {
		*saved = (unsigned long)h_irqs_on;
		h_irqs_on = 0;
		h_lk_irqwins++;
	}
}

/* The trylock: declined while held EXACTLY as the kernel declines (the
 * flags stay untouched — the frozen decline paths never read them). */
static int h_lk_try(const void *l, int irqsave, unsigned long *saved,
		    int line)
{
	const struct h_lk_site *site = h_lk_site(l);

	(void)line;
	if (h_held_idx(l) >= 0) {
		h_lk_declines++;
		return 0;
	}
	h_lk_push(l, site);
	if (irqsave) {
		*saved = (unsigned long)h_irqs_on;
		h_irqs_on = 0;
		h_lk_irqwins++;
	}
	return 1;
}

/* The release (the held-stack top — any other order is a discipline
 * violation); the irqrestore form restores the saved IRQ value. */
static void h_lk_release(const void *l, int irqrestore, unsigned long saved,
			 int line)
{
	const struct h_lk_site *site = h_lk_site(l);
	int idx = h_held_idx(l);

	if (idx < 0)
		h_lk_fail("unlock while not held", site, line);
	if ((unsigned int)idx != h_nh - 1)
		h_lk_fail("out-of-order unlock", site, line);
	h_nh--;
	if (irqrestore)
		h_irqs_on = (int)saved;
}

void h_spin_lock(spinlock_t *l, int line)
{
	unsigned long s = 0;

	h_lk_acquire(l, 0, &s, line);
}
void h_spin_unlock(spinlock_t *l, int line) { h_lk_release(l, 0, 0, line); }
void h_spin_lock_irq(spinlock_t *l, int line)
{
	unsigned long s = 0;

	h_lk_acquire(l, 0, &s, line);
	h_irqs_on = 0;
	h_lk_irqwins++;
}
void h_spin_unlock_irq(spinlock_t *l, int line)
{
	h_lk_release(l, 0, 0, line);
	h_irqs_on = 1;
}
unsigned long h_spin_lock_irqsave(spinlock_t *l, int line)
{
	unsigned long saved = 0;

	h_lk_acquire(l, 1, &saved, line);
	return saved;
}
void h_spin_unlock_irqrestore(spinlock_t *l, unsigned long f, int line)
{
	h_lk_release(l, 1, f, line);
}
int h_spin_trylock(spinlock_t *l, int line) { return h_lk_try(l, 0, NULL, line); }
int h_spin_trylock_irqsave(spinlock_t *l, unsigned long *f, int line)
{
	return h_lk_try(l, 1, f, line);
}
int h_local_trylock(local_trylock_t *l, int line)
{
	return h_lk_try(l, 0, NULL, line);
}
int h_local_trylock_irqsave(local_trylock_t *l, unsigned long *f, int line)
{
	return h_lk_try(l, 1, f, line);
}
void h_local_lock(local_trylock_t *l, int line)
{
	unsigned long s = 0;

	h_lk_acquire(l, 0, &s, line);
}
unsigned long h_local_lock_irqsave(local_trylock_t *l, int line)
{
	unsigned long saved = 0;

	h_lk_acquire(l, 1, &saved, line);
	return saved;
}
void h_local_unlock(local_trylock_t *l, int line)
{
	h_lk_release(l, 0, 0, line);
}
void h_local_unlock_irqrestore(local_trylock_t *l, unsigned long f, int line)
{
	h_lk_release(l, 1, f, line);
}

/* ------------------------------------------------------------------ */
/* M-B.38 (flush row): the flush/shrink family env (design             */
/* flush-recheck.md §3/§5). The workqueue is FLATTENED (the harness is */
/* single-threaded): queue_work_on runs the handler immediately ON the */
/* target cpu (save/switch/restore h_cpu — the handler's this_cpu_ptr  */
/* and local_lock legs then land on the right per-cpu slot, and the    */
/* pin's queue-loop-then-flush-loop reduces to run-in-cpu-order);      */
/* flush_work is a no-op (the work already ran). flush_lock,           */
/* cpus_read_lock/lockdep legs: single-threaded no-ops (the mutex and  */
/* spinlock stub precedents above).                                   */
/* ------------------------------------------------------------------ */
struct work_struct {
	void (*func)(struct work_struct *work);
};
#define INIT_WORK(_work, _func) do { (_work)->func = (_func); } while (0)

struct workqueue_struct;		/* opaque — flushwq is never read */
static struct workqueue_struct *flushwq;

static inline bool queue_work_on(int cpu, struct workqueue_struct *wq,
				 struct work_struct *work)
{
	int prev = h_cpu;

	(void)wq;
	h_cpu = cpu;		/* the work runs ON cpu (the flatten) */
	work->func(work);
	h_cpu = prev;
	return true;
}

static inline bool flush_work(struct work_struct *work)
{
	(void)work;		/* it ran at queue time (the flatten) */
	return true;
}

/* slub.c:514-521 — struct slub_flush_work (fields verbatim), the
 * flush_lock mutex and the slub_flush per-cpu area (harness slot
 * array, the deferred_percpu_work precedent). */
struct slub_flush_work {
	struct work_struct work;
	struct kmem_cache *s;
	bool skip;
};
static struct mutex flush_lock;
static struct slub_flush_work slub_flush[NR_CPU_IDS];

/* slub.c:8451 — the frozen __kmem_cache_do_shrink's bucket count
 * (verbatim constant). */
#define SHRINK_PROMOTE_MAX 32

/* the pin's lockdep + hotplug-read legs: no-ops (the slice's
 * convention). */
#define lockdep_assert_cpus_held() do { } while (0)
static inline void cpus_read_lock(void) { }
static inline void cpus_read_unlock(void) { }

#include "oracle_generated.c"

/* ------------------------------------------------------------------ */
/* The scenario runner + the dump framework (design §3.14 d.1).        */
/*                                                                      */
/* The scenario grammar (the buddy precedent — scenarios.txt):          */
/*   S <name> <family>     the scenario start + the family tag          */
/*   B <pfn> <order> <mt>  the buddy seed block (zone = ZONE_NORMAL —  */
/*                         the harness reduces; the INIT family)        */
/*   I                     the init-chain invocation (kmem_cache_init)  */
/* The A/F/X families (the object flow) extend this in d.2.             */
/*                                                                      */
/* The dump (design §3.14 item 6 — the first-DIFF-PASS subset):         */
/*   Q <slabs> <o0_left> <o1_left>    the consumption summary           */
/*   V <unrec> <rec>                  the vmstat                        */
/*   L <pfn> <order> <objects> <inuse> <on_partial> <name> <head>       */
/*   N <name> <nr_partial> <nr_slabs> <total_objects> <pfn>...          */
/* The K/H/R/O records (the registry/sheaf/barn/op results) extend      */
/* this (the sheaf-model alignment — the next increment).               */
/* ------------------------------------------------------------------ */

static FILE *harness_dump;

/* the slab count (the LIVE pfn-table entries). B5 calibration: the
 * frozen __free_slab ends with the free_frozen_pages no-op stub, so a
 * discarded slab's record stays in the table — but __free_slab has
 * already run __ClearPageSlab on the head page (the real kernel hands
 * the pages to buddy; the slab is gone). The head-page PageSlab flag
 * is the harness counterpart of "this table entry is a live slab" —
 * the mirror's registry removes discarded slabs, so its Q/L counts
 * exclude them (the byte-diff alignment). */
static int harness_slab_live(unsigned long pfn)
{
	struct page *page = harness_page_table[pfn];

	return harness_slab_table[pfn] && page &&
	       (page->h_flags & H_PAGE_SLAB);
}

static unsigned int harness_slab_count(void)
{
	unsigned int n = 0;

	for (unsigned long pfn = 0; pfn < ORACLE_MAX_PFN; pfn++)
		if (harness_slab_live(pfn))
			n++;
	return n;
}

/* the freelist head as an object index (-1 = NULL; the mirror's
 * freelist_head counterpart — the address → index via the stride). */
static int harness_freelist_head(struct slab *slab)
{
	struct kmem_cache *s = slab->slab_cache;
	unsigned long base;

	if (!slab->freelist)
		return -1;
	if (!s || !s->size) {
		fprintf(stderr, "FATAL: freelist head without a cache\n");
		abort();
	}
	base = harness_window_base + (slab->h_pfn << PAGE_SHIFT);
	return (int)(((char *)slab->freelist - (char *)base) / s->size);
}

/* the freelist count (the conservation-1 check — walk the chain;
 * FREELIST_HARDENED off → get_freepointer is the identity). */
static unsigned int harness_freelist_count(struct slab *slab)
{
	struct kmem_cache *s = slab->slab_cache;
	void *p = slab->freelist;
	unsigned int n = 0;

	while (p) {
		n++;
		p = get_freepointer(s, p);
	}
	return n;
}

/* the conservation invariants (the buddy-alloc precedent — loud abort
 * after every state-changing operation):
 *   1. per-slab: inuse + freelist_count == objects (every object is
 *      either in use — caller or sheaf — or on the slab freelist);
 *   2. vmstat: unreclaimable + reclaimable == Σ (PAGE_SIZE << order)
 *      (every slab accounted — the init chain never unaccounts);
 *   3. buddy: Σ seeded pages == Σ slab blocks + Σ remaining (the
 *      FIFO stub serves exact orders — no splitting). */
static void harness_check_conservation(const char *name)
{
	unsigned long sum_pages = 0, sum_slab_blocks = 0;
	unsigned long sum_remaining = 0;

	for (unsigned long pfn = 0; pfn < ORACLE_MAX_PFN; pfn++) {
		struct slab *slab = harness_slab_table[pfn];

		if (!slab)
			continue;
		unsigned int fc = harness_freelist_count(slab);

		if (slab->inuse + fc != slab->objects) {
			fprintf(stderr,
				"FATAL: %s conservation-1 FAIL: pfn %lu "
				"inuse %u + freelist %u != objects %u\n",
				name, pfn, slab->inuse, fc, slab->objects);
			abort();
		}
		sum_pages += PAGE_SIZE << slab->h_order;
		sum_slab_blocks += (1UL << slab->h_order);
	}
	for (unsigned int o = 0; o <= ORACLE_MAX_ORDER; o++)
		sum_remaining += (1UL << o) * harness_buddy_len(ZONE_NORMAL,
								o,
								MIGRATE_UNMOVABLE);

	if ((unsigned long)harness_vmstat_slab_unreclaimable +
	    (unsigned long)harness_vmstat_slab_reclaimable != sum_pages) {
		fprintf(stderr,
			"FATAL: %s conservation-2 FAIL: vmstat %ld+%ld != "
			"Σ pages %lu\n", name,
			harness_vmstat_slab_unreclaimable,
			harness_vmstat_slab_reclaimable, sum_pages);
		abort();
	}
	if (harness_seeded_blocks != sum_slab_blocks + sum_remaining) {
		fprintf(stderr,
			"FATAL: %s conservation-3 FAIL: seeded %lu != "
			"slab blocks %lu + remaining %lu\n",
			name, harness_seeded_blocks, sum_slab_blocks,
			sum_remaining);
		abort();
	}
}

static void harness_dump_QV(void)
{
	fprintf(harness_dump, "Q %u %u %u\n", harness_slab_count(),
		harness_buddy_len(ZONE_NORMAL, 0, MIGRATE_UNMOVABLE),
		harness_buddy_len(ZONE_NORMAL, 1, MIGRATE_UNMOVABLE));
	fprintf(harness_dump, "V %ld %ld\n",
		harness_vmstat_slab_unreclaimable,
		harness_vmstat_slab_reclaimable);
}

/* M-B.37 (irq row) — the deferred_percpu_work state record D:
 * <objects_llist_len> <irq_work_pending> <rcu_sheaves_llist_len> on
 * the acting cpu (the current h_cpu slot). The lengths are pin-llist
 * WALKS (observers — the pin stores no counters); pending is the pin's
 * own queued flag, set only by the llist_add-was-empty gate and cleared
 * at the M delivery. Emitted after every J/W/M (docs/design/
 * irq-recheck.md §3). */
static void harness_dump_D(void)
{
	struct deferred_percpu_work *dpw = h_dpw();

	fprintf(harness_dump, "D %u %u %u\n", h_llist_len(&dpw->objects),
		(unsigned int)dpw->work.pending,
		h_llist_len(&dpw->rcu_sheaves));
}

static void harness_dump_L(void)
{
	for (unsigned long pfn = 0; pfn < ORACLE_MAX_PFN; pfn++) {
		struct slab *slab = harness_slab_table[pfn];

		if (!harness_slab_live(pfn))
			continue;
		fprintf(harness_dump, "L %lu %u %u %u %d %s %d\n",
			pfn, slab->h_order, slab->objects, slab->inuse,
			test_bit(SL_partial, &slab->flags.f) ? 1 : 0,
			slab->slab_cache && slab->slab_cache->name ?
				slab->slab_cache->name : "?",
			harness_freelist_head(slab));
	}
}

/* the N-record order: the cache NAME (byte order — strcmp; the mirror
 * sorts the registry by name identically). The slab_caches list order
 * is an internal artifact (not observable-stable); the name sort makes
 * the dump deterministic + matchable. */
static int harness_cache_name_cmp(const void *a, const void *b)
{
	struct kmem_cache *const *ca = a;
	struct kmem_cache *const *cb = b;
	const char *na = (*ca)->name ? (*ca)->name : "";
	const char *nb = (*cb)->name ? (*cb)->name : "";

	return strcmp(na, nb);
}

static void harness_dump_N(void)
{
	struct kmem_cache *arr[ORACLE_MAX_CACHES];
	int n = 0;
	struct kmem_cache *s;
	int i;

	list_for_each_entry(s, &slab_caches, list)
		if (n < ORACLE_MAX_CACHES)
			arr[n++] = s;
	qsort(arr, n, sizeof(arr[0]), harness_cache_name_cmp);

	for (i = 0; i < n; i++) {
		struct kmem_cache_node *nd = get_node(arr[i], 0);
		struct slab *slab;

		s = arr[i];
		fprintf(harness_dump, "N %s %lu %ld %ld",
			s->name ? s->name : "?",
			nd ? nd->nr_partial : 0,
			nd ? (long)atomic_long_read(&nd->nr_slabs) : 0,
			nd ? (long)atomic_long_read(&nd->total_objects) : 0);
		if (nd)
			list_for_each_entry(slab, &nd->partial, slab_list)
				fprintf(harness_dump, " %lu", slab->h_pfn);
		fprintf(harness_dump, "\n");
	}
}

/* M-B.23 smp — the per-cache SHEAF/BARN state record (the smp corpus's
 * internal-memory-path witness: trylock declines route ops to the slow
 * path, which the sheaf sizes + barn queues expose):
 *   S <name> (<main_size> <spare_size>)×NR_CPU_IDS <nr_full> <nr_empty> <partial>
 * sizes: -1 = NULL pointer (uninitialised pcs / no spare); the capacity-0
 * bootstrap sheaf reads 0 (the mirror's SHEAF_BOOTSTRAP convention).
 * Cache order: the name sort shared with the N records. */
static void harness_dump_S(void)
{
	struct kmem_cache *arr[ORACLE_MAX_CACHES];
	int n = 0, i, c;
	struct kmem_cache *s;

	list_for_each_entry(s, &slab_caches, list)
		if (n < ORACLE_MAX_CACHES)
			arr[n++] = s;
	qsort(arr, n, sizeof(arr[0]), harness_cache_name_cmp);

	for (i = 0; i < n; i++) {
		struct node_barn *b = arr[i]->per_node[0].barn;

		fprintf(harness_dump, "S %s", arr[i]->name ? arr[i]->name : "?");
		for (c = 0; c < (int)nr_cpu_ids; c++) {
			struct slub_percpu_sheaves *pcs =
				arr[i]->cpu_sheaves ?
				per_cpu_ptr(arr[i]->cpu_sheaves, c) : NULL;
			fprintf(harness_dump, " %d %d",
				pcs && pcs->main ? (int)pcs->main->size : -1,
				pcs && pcs->spare ? (int)pcs->spare->size : -1);
		}
		fprintf(harness_dump, " %u %u %d",
			b ? b->nr_full : 0, b ? b->nr_empty : 0,
			b && b->sheaf_partial ? 1 : 0);
		fprintf(harness_dump, "\n");
	}
}

/* M-B.24 offline — the pending RCU-work FIFO record (the drain-leg
 * internal-path witness — the FIFO order IS the slub_cpu_dead
 * registry walk order, newest-cache first; M-B.25 reclaim: with the
 * X advance the order IS also the rcu_do_batch dispatch order, and
 * entries behind the dispatched snapshot — the nested deferrals —
 * are the next batch's):
 *   W <cb> <cache-name> <size>   (cb = nobarn — the deferred
 *                                 rcu_free_sheaf_nobarn sheaf, its
 *                                 current size)
 *   W slab  <cache-name> <pfn>   (rcu_free_slab — fires once an X
 *                                 dispatch flushes objects off a
 *                                 SLAB_TYPESAFE_BY_RCU cache).
 * container_of on the queued rcu_head recovers the sheaf (every
 * queued entry has NOT yet had its callback run — the X op removes
 * the entry before invoking — so the object is live). */
static void harness_dump_W(void)
{
	struct rcu_head *head;

	for (head = slub_pending(); head; head = head->next) {
		if (head->func == rcu_free_sheaf_nobarn) {
			struct slab_sheaf *sheaf = container_of(
				head, struct slab_sheaf,
				rcu_head);

			fprintf(harness_dump, "W nobarn %s %u\n",
				sheaf->cache->name ?
					sheaf->cache->name : "?",
				sheaf->size);
		} else if (head->func == rcu_free_slab) {
			struct slab *slab = container_of(
				head, struct slab, rcu_head);

			fprintf(harness_dump, "W slab %s %lu\n",
				slab->slab_cache->name ?
					slab->slab_cache->name : "?",
				slab->h_pfn);
		} else {
			fprintf(stderr,
				"FATAL: W — unknown RCU callback\n");
			abort();
		}
	}
}

/* ------------------------------------------------------------------ */
/* The A/F object-flow runner (d.2b — design §3.14 item 5):
 *   A <name> <count>  the allocation (kmem_cache_alloc_noprof ×count —
 *                     GFP_KERNEL; each result pushed on the per-cache
 *                     allocation stack + an O record).
 *   F <name>          the free (kmem_cache_free — the stack TOP (LIFO;
 *                     the runner convention picks the object — the
 *                     kernel call takes the explicit pointer; both
 *                     sides use the same convention → the same object
 *                     freed; the O record audits it).
 * The per-scenario state isolation: each scenario runs in a FORKED
 * child (fresh globals — the mirror runs each scenario independently —
 * the same discipline; the parent waits → the dump order preserved).
 * ------------------------------------------------------------------ */

#define ORACLE_ALLOC_STACK_CAP 256
/* M-B.13f.4a — the bulk-record bound (the G/H count; the corpus
 * discipline: the seeds suffice — no OOM bulk). */
#define ORACLE_BULK_MAX 256
#define ORACLE_MAX_RECS 4096 /* harness storage (M-B.35: the reclaim
			      * corpus's quantum scenarios outgrew
			      * 2048; the pin's call chain has no
			      * such bound — this is a static array,
			      * not semantics). */
#define ORACLE_NAME_MAX 64

struct harness_alloc_rec {
	struct kmem_cache *cache;
	void *obj;
};
static struct harness_alloc_rec harness_alloc_stack[ORACLE_ALLOC_STACK_CAP];
static int harness_alloc_stack_len;

struct harness_rec {
	char op;
	unsigned long pfn;
	unsigned int order;
	unsigned int count;
	int mt;
	unsigned int csize;
	unsigned int cflags;
	/* M-B.13f.3 — the consumer-cache args (the C record's trailing
	 * fields): align / ctor-present / use_freeptr_offset /
	 * freeptr_offset. The vfs_caches_init consumers pass their real
	 * KMEM_CACHE geometry here (design §3.16 open item (i)). */
	unsigned int calign;
	unsigned int cctor;
	unsigned int cusefreeptr;
	unsigned int cfreeptr;
	/* M-B.23 smp — the P/U lock selector ("sheaf" | "barn"). */
	char lock[16];
	char name[ORACLE_NAME_MAX];
};

/* M-B.13f.3 — the marker ctor (the inode cache's init_once analogue). The
 * ctor is NOT called at creation (only at alloc); its PRESENCE is what the
 * geometry/merge observes (slab_args_unmergeable + calculate_sizes' ctor
 * branch). */
static void harness_marker_ctor(void *p)
{
	(void)p;
}

/* the cache by name (the slab_caches walk — strcmp; the statics are
 * NOT on the list — the bootstrap copies only — slub.c:8663). */
static struct kmem_cache *harness_cache_by_name(const char *name)
{
	struct kmem_cache *s;

	list_for_each_entry(s, &slab_caches, list)
		if (s->name && strcmp(s->name, name) == 0)
			return s;
	fprintf(stderr, "FATAL: cache not found: %s\n", name);
	abort();
}

/* the O record: the object address offset from the window base (the
 * mirror's pfn-derived address — the same space: the mirror's
 * slab_address = base_pfn << PAGE_SHIFT). */
static void harness_dump_O(char op, struct kmem_cache *s, void *obj)
{
	fprintf(harness_dump, "O %c %s %ld\n", op, s->name ? s->name : "?",
		(long)((char *)obj - (char *)harness_window_base));
}

/* run one record (the child process — the fresh globals). */
static void harness_run_rec(const struct harness_rec *r,
			    const char *scen_name)
{
	switch (r->op) {
	case 'S':
		break;	/* the scenario start (the grouping). */
	case 'B':
		harness_buddy_seed(ZONE_NORMAL, r->order, r->mt, r->pfn);
		break;
	case 'I':
		kmem_cache_init();
		harness_check_conservation(scen_name);
		break;
	case 'A': {
		struct kmem_cache *s = harness_cache_by_name(r->name);
		unsigned int c;

		for (c = 0; c < r->count; c++) {
			void *obj = kmem_cache_alloc_noprof(s, GFP_KERNEL);

			if (!obj) {
				fprintf(stderr,
					"FATAL: A %s returned NULL (the corpus discipline: the seeds suffice)\n",
					r->name);
				abort();
			}
			if (harness_alloc_stack_len >= ORACLE_ALLOC_STACK_CAP) {
				fprintf(stderr,
					"FATAL: the allocation stack overflowed\n");
				abort();
			}
			harness_alloc_stack[harness_alloc_stack_len++] =
				(struct harness_alloc_rec){ s, obj };
			harness_dump_O('A', s, obj);
		}
		harness_check_conservation(scen_name);
		break;
	}
	case 'E': {
		struct kmem_cache *s = harness_cache_by_name(r->name);
		unsigned int c;

		for (c = 0; c < r->count; c++) {
			void *obj = kmem_cache_alloc_noprof(s, GFP_KERNEL);

			if (obj) {
				fprintf(stderr,
					"FATAL: E %s returned a LIVE object (the corpus discipline: the seeds must be exhausted)\n",
					r->name);
				abort();
			}
			/* the O record with the -1 NULL sentinel (the
			 * mirror emits the identical line). */
			fprintf(harness_dump, "O E %s -1\n",
				s->name ? s->name : "?");
		}
		harness_check_conservation(scen_name);
		break;
	}
	case 'f': /* free the indexed live allocation, oldest first */
	case 'F': {
		struct kmem_cache *s = harness_cache_by_name(r->name);
		struct harness_alloc_rec top;

		if (harness_alloc_stack_len == 0) {
			fprintf(stderr,
				"FATAL: F %s with an empty allocation stack\n",
				r->name);
			abort();
		}
		unsigned int ix = r->op == 'F' ? harness_alloc_stack_len - 1 : r->count;
		if (ix >= harness_alloc_stack_len) {
			fprintf(stderr, "FATAL: f allocation index %u out of range\n", ix);
			abort();
		}
		top = harness_alloc_stack[ix];
		for (; ix + 1 < harness_alloc_stack_len; ix++)
			harness_alloc_stack[ix] = harness_alloc_stack[ix + 1];
		harness_alloc_stack_len--;
		if (top.cache != s) {
			fprintf(stderr,
				"FATAL: F %s — the stack top is a different cache\n",
				r->name);
			abort();
		}
		harness_dump_O('F', s, top.obj);
		kmem_cache_free(s, top.obj);
		harness_check_conservation(scen_name);
		break;
	}
	/* M-B.13f.4a — the BULK family records (design §3.16 open item
	 * (iii)): G = bulk alloc (kmem_cache_alloc_bulk_noprof), H = bulk
	 * free (kmem_cache_free_bulk — the stack TOP count objects, LIFO
	 * convention as F). The O records: 'A'/'F' (the object-flow audit
	 * — the dump format unchanged). */
	case 'G': {
		struct kmem_cache *s = harness_cache_by_name(r->name);
		void *objs[ORACLE_BULK_MAX];
		bool ok;
		unsigned int c;

		if (r->count == 0 || r->count > ORACLE_BULK_MAX) {
			fprintf(stderr, "FATAL: bad G bulk count: %s",
				r->name);
			abort();
		}
		ok = kmem_cache_alloc_bulk_noprof(s, GFP_KERNEL, r->count,
						 objs);
		if (!ok) {
			fprintf(stderr,
				"FATAL: G %s returned false (the corpus discipline: the seeds suffice)\n",
				r->name);
			abort();
		}
		for (c = 0; c < r->count; c++) {
			if (harness_alloc_stack_len >= ORACLE_ALLOC_STACK_CAP) {
				fprintf(stderr,
					"FATAL: the allocation stack overflowed\n");
				abort();
			}
			harness_alloc_stack[harness_alloc_stack_len++] =
				(struct harness_alloc_rec){ s, objs[c] };
			harness_dump_O('A', s, objs[c]);
		}
		harness_check_conservation(scen_name);
		break;
	}
	case 'H': {
		struct kmem_cache *s = harness_cache_by_name(r->name);
		void *objs[ORACLE_BULK_MAX];
		unsigned int c;

		if (r->count == 0 || r->count > ORACLE_BULK_MAX) {
			fprintf(stderr, "FATAL: bad H bulk count: %s",
				r->name);
			abort();
		}
		if ((unsigned int)harness_alloc_stack_len < r->count) {
			fprintf(stderr,
				"FATAL: H %s — the stack holds fewer objects\n",
				r->name);
			abort();
		}
		for (c = 0; c < r->count; c++) {
			struct harness_alloc_rec top =
				harness_alloc_stack[--harness_alloc_stack_len];

			if (top.cache != s) {
				fprintf(stderr,
					"FATAL: H %s — the stack top is a different cache\n",
					r->name);
				abort();
			}
			objs[c] = top.obj;
		}
		for (c = 0; c < r->count; c++)
			harness_dump_O('F', s, objs[c]);
		kmem_cache_free_bulk(s, r->count, objs);
		harness_check_conservation(scen_name);
		break;
	}
	/* M-B.13f.4b — the size-query record: K = ksize on the stack TOP
	 * count objects (PEEK — no stack mutation; the cache-match audit
	 * as H). The Z record: "Z <name> <offset> <size>" (the offset =
	 * the O-record window convention; the size = the ksize result). */
	case 'K': {
		struct kmem_cache *s = harness_cache_by_name(r->name);
		unsigned int c;

		if (r->count == 0 ||
		    (unsigned int)harness_alloc_stack_len < r->count) {
			fprintf(stderr,
				"FATAL: K %s — the stack holds fewer objects\n",
				r->name);
			abort();
		}
		for (c = 0; c < r->count; c++) {
			struct harness_alloc_rec top =
				harness_alloc_stack[harness_alloc_stack_len -
						    1 - c];

			if (top.cache != s) {
				fprintf(stderr,
					"FATAL: K %s — the stack entry is a different cache\n",
					r->name);
				abort();
			}
		}
		for (c = 0; c < r->count; c++) {
			void *obj =
				harness_alloc_stack[harness_alloc_stack_len -
						    1 - c].obj;
			size_t sz = ksize(obj);

			fprintf(harness_dump, "Z %s %ld %zu\n",
				s->name ? s->name : "?",
				(long)((char *)obj -
				       (char *)harness_window_base),
				sz);
		}
		break;
	}
	case 'C': {
		struct kmem_cache_args args = { 0 };
		struct kmem_cache *s;

		/* M-B.13f.3 — the consumer-cache args (the trailing C fields).
		 * align/ctor/use_freeptr_offset/freeptr_offset model the real
		 * vfs_caches_init KMEM_CACHE geometry. */
		args.align = r->calign;
		if (r->cctor)
			args.ctor = harness_marker_ctor;
		args.use_freeptr_offset = r->cusefreeptr;
		args.freeptr_offset = r->cfreeptr;
		s = __kmem_cache_create_args(r->name, r->csize, &args, r->cflags);

		if (!s) {
			fprintf(stderr,
				"FATAL: C %s returned NULL (the corpus discipline: the seeds suffice)\n",
				r->name);
			abort();
		}
		harness_check_conservation(scen_name);
		break;
	}

	case 'P':
	case 'U': {
		/* M-B.23 smp — acquire (P) / release (U) the cache's sheaf
		 * or barn lock. The PRE-HOLD is the simulated holder: the
		 * frozen code's trylock fast paths decline exactly as the
		 * kernel declines, routing the op to the slow path. A
		 * pre-hold of an already-held lock fails loud (the
		 * blocking-acquire discipline). */
		struct kmem_cache *s = harness_cache_by_name(r->name);
		struct node_barn *b = s->per_node[0].barn;

		if (!s->cpu_sheaves) {
			fprintf(stderr, "FATAL: %c %s — no cpu_sheaves\n",
				r->op, r->name);
			abort();
		}
		if (strcmp(r->lock, "sheaf") == 0) {
			if (r->op == 'P')
				h_local_lock(&this_cpu_ptr(s->cpu_sheaves)->lock,
					     __LINE__);
			else
				h_local_unlock(&this_cpu_ptr(s->cpu_sheaves)->lock,
					       __LINE__);
		} else if (strcmp(r->lock, "barn") == 0) {
			if (!b) {
				fprintf(stderr,
					"FATAL: %c %s — the cache has no barn\n",
					r->op, r->name);
				abort();
			}
			if (r->op == 'P')
				h_spin_lock(&b->lock, __LINE__);
			else
				h_spin_unlock(&b->lock, __LINE__);
		} else {
			fprintf(stderr, "FATAL: %c lock must be sheaf|barn: %s\n",
				r->op, r->lock);
			abort();
		}
		fprintf(harness_dump, "%c %s %s\n", r->op, r->name, r->lock);
		break;
	}

	case 'T':
		/* the current-cpu switch (per-cpu sheaf identity — the
		 * migration leg; the mirror indexes percpu by
		 * SlubState::current_cpu once it grows one). */
		if (r->count >= nr_cpu_ids) {
			fprintf(stderr, "FATAL: T cpu %u >= nr_cpu_ids %u\n",
				r->count, nr_cpu_ids);
			abort();
		}
		h_cpu = (int)r->count;
		fprintf(harness_dump, "T %u\n", r->count);
		break;

	case 'D':
		/* M-B.24 offline — the CPUHP_SLUB_DEAD teardown
		 * (slub.c:4255-4266, the FROZEN slub_cpu_dead via the
		 * captured registration): drain the dead cpu's sheaves
		 * from EVERY sheaf cache, lock-free (the cpu is not
		 * executing), registry order newest-first (the W FIFO
		 * witness). The cpu range is the harness nr_cpu_ids
		 * (the mirror's NR_POSSIBLE_CPUS). */
		if (!h_cpuhp_teardown) {
			fprintf(stderr, "FATAL: D before registration\n");
			abort();
		}
		if (r->count >= nr_cpu_ids) {
			fprintf(stderr, "FATAL: D cpu %u >= nr_cpu_ids %u\n",
				r->count, nr_cpu_ids);
			abort();
		}
		if (h_cpuhp_teardown(r->count) != 0) {
			fprintf(stderr, "FATAL: D %u returned nonzero\n",
				r->count);
			abort();
		}
		/* M-B.38: the dead cpu LEAVES the online set (the pin
		 * runs this teardown on an already-offline cpu — the
		 * flush_all_cpus_locked/flush_rcu_sheaves_on_cache
		 * iterations must never route work to it). */
		h_cpu_online_mask &= ~(1UL << r->count);
		harness_check_conservation(scen_name);
		fprintf(harness_dump, "D %u\n", r->count);
		break;

	case 'R': {
		/* M-B.24 offline — the kfree_rcu-sheaf promotion SEED
		 * (the __kfree_rcu_sheaf transition branch,
		 * slub.c:6216-6224: a FULL spare moves to the rcu_free
		 * slot when rcu_free is empty; the __kfree_rcu_sheaf
		 * family itself is the irq row's, recorded out of
		 * slice — the seed pre-injects the state the kfree_rcu
		 * op would leave, the P-hold precedent). Fails loud on
		 * any other state (the corpus discipline: seed a FULL
		 * spare — the charge legs). */
		struct kmem_cache *s = harness_cache_by_name(r->name);
		struct slub_percpu_sheaves *pcs;

		if (!s->cpu_sheaves) {
			fprintf(stderr, "FATAL: R %s — no cpu_sheaves\n",
				r->name);
			abort();
		}
		if (r->count >= nr_cpu_ids) {
			fprintf(stderr, "FATAL: R cpu %u >= nr_cpu_ids %u\n",
				r->count, nr_cpu_ids);
			abort();
		}
		pcs = per_cpu_ptr(s->cpu_sheaves, r->count);
		if (pcs->rcu_free || !pcs->spare ||
		    pcs->spare->size != s->sheaf_capacity) {
			fprintf(stderr,
				"FATAL: R %s cpu %u — rcu_free busy or spare not full\n",
				r->name, r->count);
			abort();
		}
		pcs->rcu_free = pcs->spare;
		pcs->spare = NULL;
		fprintf(harness_dump, "R %s %u\n", r->name, r->count);
		break;
	}

	case 'v':
	case 'u':
		slub_reader(r->op == 'v');
		break;
	case 'X': {
		int n = slub_batch();

		harness_check_conservation(scen_name);
		fprintf(harness_dump, "X %d\n", n);
		break;
	}

	case 'J': {
		/* M-B.37 (irq row) — the NOLOCK free: kfree_nolock on
		 * the stack TOP count objects (the H/F LIFO
		 * discipline). The O echo is the per-object free audit
		 * (the F shape); the D record follows EACH object (the
		 * fast-vs-deferred transition is per object — e.g. the
		 * first J fills the last sheaf slot and the second
		 * defers). Cache mismatch fails loud inside the frozen
		 * body's caller discipline below (the top.cache audit,
		 * as F). */
		struct kmem_cache *s = harness_cache_by_name(r->name);
		unsigned int k;

		if (r->count == 0 ||
		    (unsigned int)harness_alloc_stack_len < r->count) {
			fprintf(stderr,
				"FATAL: J %s — the stack holds fewer objects\n",
				r->name);
			abort();
		}
		for (k = 0; k < r->count; k++) {
			struct harness_alloc_rec top =
				harness_alloc_stack[--harness_alloc_stack_len];

			if (top.cache != s) {
				fprintf(stderr,
					"FATAL: J %s — the stack top is a different cache\n",
					r->name);
				abort();
			}
			harness_dump_O('J', s, top.obj);
			kfree_nolock(top.obj);
			harness_check_conservation(scen_name);
			harness_dump_D();
		}
		break;
	}

	case 'W': {
		/* M-B.37 (irq row) — the kfree_rcu sheaf-batching free:
		 * __kfree_rcu_sheaf(s, obj, SLAB_FREE_NOLOCK), the
		 * kfree_call_rcu_nolock caller (slab_common.c:1325)
		 * minus the vmalloc/no-slab/cross-NUMA gates (the
		 * harness domain is always slab-local node 0). The
		 * fail: return routes to the pin's defer_kfree_rcu
		 * fallback — the batched-kvfree dead leg
		 * (irq-recheck.md §5): corpus discipline scripts W
		 * only on non-declining states; a decline fails loud. */
		struct kmem_cache *s = harness_cache_by_name(r->name);
		unsigned int k;

		if (r->count == 0 ||
		    (unsigned int)harness_alloc_stack_len < r->count) {
			fprintf(stderr,
				"FATAL: W %s — the stack holds fewer objects\n",
				r->name);
			abort();
		}
		for (k = 0; k < r->count; k++) {
			struct harness_alloc_rec top =
				harness_alloc_stack[--harness_alloc_stack_len];

			if (top.cache != s) {
				fprintf(stderr,
					"FATAL: W %s — the stack top is a different cache\n",
					r->name);
				abort();
			}
			harness_dump_O('W', s, top.obj);
			if (!__kfree_rcu_sheaf(s, top.obj,
					       SLAB_FREE_NOLOCK)) {
				fprintf(stderr,
					"FATAL: W %s — __kfree_rcu_sheaf declined (the defer_kfree_rcu fallback is a dead leg)\n",
					r->name);
				abort();
			}
			harness_check_conservation(scen_name);
			harness_dump_D();
		}
		break;
	}

	case 'Y':
		/* M-B.37 (irq row) — script the acting cpu's interrupt
		 * state (the irqs_disabled() source of the
		 * __kfree_rcu_sheaf rcu_sheaves defer arm,
		 * slub.c:6293): the op boundary holds no straddling
		 * irqsave section (the harness's lock-internal masking
		 * stays frozen code's own). */
		if (r->count > 1) {
			fprintf(stderr, "FATAL: bad Y (needs 0|1): %lu\n",
				r->count);
			abort();
		}
		h_irqs_on = (int)r->count;
		fprintf(harness_dump, "Y %lu\n", r->count);
		break;

	case 'M': {
		/* M-B.37 (irq row) — the irq_work DELIVERY (the
		 * scripted irq exit): run the frozen
		 * deferred_percpu_work_fn only if the work is
		 * pending (the queued/nonempty invariant: llist_add
		 * queues on empty, the delivery clears). The echo is
		 * the pin-queue drain counts WALKED BEFORE the body
		 * runs (the observer; the body itself is frozen). A
		 * nonempty objs_by_rcu is the dead leg (§5) — fail
		 * loud. Mid-drain call_rcu enqueues (the rcu_sheaves
		 * arm, the TYPESAFE __slab_free discards) join the rcu
		 * FIFO exactly as the pin's real call_rcu does. */
		struct deferred_percpu_work *dpw = h_dpw();
		unsigned int objs = h_llist_len(&dpw->objects);
		unsigned int sheaves = h_llist_len(&dpw->rcu_sheaves);

		if (!llist_empty(&dpw->objects_by_rcu)) {
			fprintf(stderr,
				"FATAL: M — objs_by_rcu is a dead leg (irq-recheck.md §5)\n");
			abort();
		}
		if (dpw->work.pending) {
			dpw->work.pending = false;	/* the raise
							 * pre-clears
							 * the queued
							 * state */
			deferred_percpu_work_fn(&dpw->work);
		}
		harness_check_conservation(scen_name);
		fprintf(harness_dump, "M %u %u\n", objs, sheaves);
		harness_dump_D();
		break;
	}

	case 's': {
		/* M-B.38 (flush row) — kmem_cache_shrink: the frozen
		 * __kmem_cache_shrink body = the flattened flush_all
		 * drain over the ONLINE cpus (the has_pcs_used gate;
		 * the skip decisions are observable ONLY through the
		 * drained-cpu echo — design §4 P3) THEN the
		 * __kmem_cache_do_shrink node sweep (barn_shrink,
		 * the empty-slab discard, the MOST-FILLED-FIRST
		 * promote splice — the register's ORDER claim, P1).
		 * ret is the pin's "a node still holds slabs" leg. */
		struct kmem_cache *s = harness_cache_by_name(r->name);
		unsigned int cpu, drained = 0;
		int ret;

		ret = __kmem_cache_shrink(s);
		for_each_online_cpu(cpu)
			if (!per_cpu(slub_flush, cpu).skip)
				drained++;
		harness_check_conservation(scen_name);
		fprintf(harness_dump, "s %s %d %u\n", r->name, ret, drained);
		break;
	}

	case 'r': {
		/* M-B.38 (flush row) — flush_all_rcu_sheaves
		 * (slub.c:4185-4202, the kvfree_rcu barrier driver):
		 * the deferred_work_barrier FIRST (the frozen
		 * for_each_possible_cpu irq_work_sync legs — the
		 * M-B.37 dpw deliveries land HERE, the P5 order
		 * claim), then the UNCONDITIONAL per-online-cpu
		 * flush_rcu_sheaf leg per sheaves cache, then the
		 * rcu_barrier marker (entrained on the CPU list; the
		 * dispatched total is the P6 echo witness). The D
		 * record shows the acting cpu's dpw drained by the
		 * barrier. */
		int dispatched;

		h_rcu_barrier_total = -1;
		flush_all_rcu_sheaves();
		if (h_rcu_barrier_total < 0) {
			/* fail loud: the frozen body must reach the
			 * barrier leg */
			fprintf(stderr,
				"FATAL: r — rcu_barrier did not run\n");
			abort();
		}
		dispatched = h_rcu_barrier_total;
		harness_check_conservation(scen_name);
		fprintf(harness_dump, "r %d\n", dispatched);
		harness_dump_D();
		break;
	}

	case 'o': {
		/* M-B.38 (flush row) — slab_mem_going_offline_callback
		 * (slub.c:8535-8547): EVERY registry cache gets
		 * flush_all_cpus_locked + __kmem_cache_do_shrink (no
		 * cache_has_sheaves gate on the CALL — the
		 * has_pcs_used gate inside makes a sheaves-less cache
		 * contribute 0 drained cpus; the P7-predicted
		 * VACUOUS leg). The callback's own ret is the pin's
		 * constant 0. */
		int ret = slab_mem_going_offline_callback();

		harness_check_conservation(scen_name);
		fprintf(harness_dump, "o %d\n", ret);
		break;
	}

	default:
		fprintf(stderr, "FATAL: unknown record op: %c\n", r->op);
		abort();
	}
}

int main(int argc, char **argv)
{
	char line[256];
	FILE *f;
	static struct harness_rec recs[ORACLE_MAX_RECS];
	int nrecs = 0;
	int i;
	int scen_id = 0;

	if (argc < 3) {
		fprintf(stderr, "usage: %s <scenarios> <dump>\n", argv[0]);
		return 1;
	}
	harness_dump = fopen(argv[2], "w");
	if (!harness_dump) {
		perror("dump");
		return 1;
	}
	f = fopen(argv[1], "r");
	if (!f) {
		perror("scenarios");
		return 1;
	}

	/* the parse (the fail-loud discipline). */
	while (fgets(line, sizeof(line), f)) {
		if (line[0] == '#' || line[0] == '\n' || line[0] == '\r')
			continue;
		if (nrecs >= ORACLE_MAX_RECS) {
			fprintf(stderr, "FATAL: the record cap overflowed\n");
			return 1;
		}
		struct harness_rec *r = &recs[nrecs++];

		r->op = line[0];
		r->count = 0;
		r->name[0] = '\0';
		r->lock[0] = '\0';
		switch (r->op) {
		case 'S':
			if (sscanf(line + 1, "%63s", r->name) < 1) {
				fprintf(stderr, "FATAL: bad S: %s", line);
				abort();
			}
			break;
		case 'B':
			if (sscanf(line + 1, "%lu %u %d", &r->pfn, &r->order,
				   &r->mt) != 3) {
				fprintf(stderr, "FATAL: bad B: %s", line);
				abort();
			}
			break;
		case 'A':
			if (sscanf(line + 1, "%63s %u", r->name, &r->count) != 2) {
				fprintf(stderr, "FATAL: bad A: %s", line);
				abort();
			}
			break;
		case 'E':
			/* M-B.22 B5 (backing verification): count allocs,
			 * EACH expected NULL (buddy-exhausted new_slab,
			 * slub.c:3470-3479 both attempts failed →
			 * ___slab_alloc NULL); the O record carries the
			 * -1 NULL sentinel (a live object's window
			 * offset is >= 0 — the fail-loud below). */
			if (sscanf(line + 1, "%63s %u", r->name, &r->count) != 2) {
				fprintf(stderr, "FATAL: bad E: %s", line);
				abort();
			}
			break;
		case 'F':
			if (sscanf(line + 1, "%63s", r->name) < 1) {
				fprintf(stderr, "FATAL: bad F: %s", line);
				abort();
			}
			break;
		case 'f':
		case 'G':
		case 'H':
		case 'K':
			/* M-B.13f.4a/b — the bulk + size-query records
			 * (name + count). */
			if (sscanf(line + 1, "%63s %u", r->name,
				   &r->count) != 2) {
				fprintf(stderr, "FATAL: bad %c: %s", r->op,
					line);
				abort();
			}
			break;
		case 'I':
			break;
		case 'C':
			/* M-B.13f.3 — the 7-field C record: name size
			 * flags_hex align ctor use_freeptr freeptr_offset. */
			if (sscanf(line + 1, "%63s %u %x %u %u %u %u",
				   r->name, &r->csize, &r->cflags, &r->calign,
				   &r->cctor, &r->cusefreeptr,
				   &r->cfreeptr) != 7) {
				fprintf(stderr, "FATAL: bad C: %s", line);
				abort();
			}
		break;

		case 'P':
		case 'U':
			/* M-B.23 smp — the lock PRE-HOLD / RELEASE (the
			 * simulated holder the pin declines; see the
			 * grammar header). */
			if (sscanf(line + 1, "%63s %15s", r->name, r->lock) != 2) {
				fprintf(stderr, "FATAL: bad %c: %s", r->op, line);
				abort();
			}
			break;

		case 'T':
			/* M-B.23 smp — the current-cpu switch (T <cpu>). */
			if (sscanf(line + 1, "%u", &r->count) != 1) {
				fprintf(stderr, "FATAL: bad T: %s", line);
				abort();
			}
			break;

		case 'J':
		case 'W':
			/* M-B.37 irq — the NOLOCK free / the rcu-sheaf
			 * NOLOCK free (name + count, the H LIFO
			 * discipline). */
			if (sscanf(line + 1, "%63s %u", r->name,
				   &r->count) != 2) {
				fprintf(stderr, "FATAL: bad %c: %s", r->op,
					line);
				abort();
			}
			break;

		case 'Y':
			/* M-B.37 irq — the scripted irq state (Y <0|1>). */
			if (sscanf(line + 1, "%lu", &r->count) != 1 ||
			    r->count > 1) {
				fprintf(stderr, "FATAL: bad Y: %s", line);
				abort();
			}
			break;

		case 'M':
			/* M-B.37 irq — the irq_work delivery (no
			 * fields). */
			break;

		case 'D':
			/* M-B.24 offline — the cpuhp DEAD callback
			 * (D <cpu>): the frozen slub_cpu_dead drain of
			 * that cpu's sheaves across the registry. */
			if (sscanf(line + 1, "%u", &r->count) != 1) {
				fprintf(stderr, "FATAL: bad D: %s", line);
				abort();
			}
			break;

		case 'R':
			/* M-B.24 offline — the kfree_rcu-sheaf
			 * promotion seed (R <cache> <cpu>): a FULL
			 * spare moves to the rcu_free slot. */
			if (sscanf(line + 1, "%63s %u", r->name,
				   &r->count) != 2) {
				fprintf(stderr, "FATAL: bad R: %s", line);
				abort();
			}
			break;

		case 'v':
		case 'u':
		case 'X':
			/* M-B.25 reclaim — the grace-period advance
			 * (X, no args): dispatch the snapshot FIFO
			 * (see case 'X' in harness_run_rec). */
			break;

		case 's':
			/* M-B.38 flush — the kmem_cache_shrink driver
			 * (s <cache>). */
			if (sscanf(line + 1, "%63s", r->name) < 1) {
				fprintf(stderr, "FATAL: bad s: %s", line);
				abort();
			}
			break;

		case 'r':
		case 'o':
			/* M-B.38 flush — the flush_all_rcu_sheaves
			 * barrier and the mem-offline sweep (no
			 * fields). */
			break;

		default:
			fprintf(stderr, "FATAL: unknown record: %s", line);
			abort();
		}
	}
	fclose(f);

	/* the coverage map init (the multi-page-slab virt_to_slab fix):
	 * every pfn uncovered; the per-child forks COW-isolate the
	 * registration (the per-scenario isolation). */
	harness_cover_init();

	/* the scenario groups: [S, next S) — each runs in a forked child
	 * (fresh globals); the parent waits → the dump order preserved
	 * (the shared dump fd offset). */
	i = 0;
	while (i < nrecs) {
		int j;
		pid_t pid;
		int status;

		if (recs[i].op != 'S') {
			fprintf(stderr, "FATAL: record before any S\n");
			return 1;
		}
		j = i + 1;
		while (j < nrecs && recs[j].op != 'S')
			j++;

		pid = fork();
		if (pid < 0) {
			perror("fork");
			return 1;
		}
		if (pid == 0) {
			int k;

			harness_window_init();
			for (k = i; k < j; k++)
				harness_run_rec(&recs[k], recs[i].name);
			harness_dump_QV();
			harness_dump_L();
			harness_dump_N();
			harness_dump_S();
			harness_dump_W();
			/* the child's stdio buffer → the shared dump fd
			 * (_exit skips the flush — the explicit fflush;
			 * the parent waits → the order preserved). */
			fflush(harness_dump);
			/* the lock-discipline witness (the LOG evidence,
			 * never the dump): the real trylock declines and
			 * the observed nesting pairs (outer<-inner). */
			{
				int a, b;

				fprintf(stderr,
					"[%s] locks: acquires=%llu declines=%llu irq_windows=%llu",
					recs[i].name, h_lk_acquires,
					h_lk_declines, h_lk_irqwins);
				for (a = 0; a < H_LK_NR; a++)
					if (h_cls_acq[a])
						fprintf(stderr, " acq:%s=%llu",
							h_lk_cls[a],
							h_cls_acq[a]);
				for (a = 0; a < H_LK_NR; a++)
					for (b = 0; b < H_LK_NR; b++)
						if (h_nest[a][b])
							fprintf(stderr,
								" %s<-%s x%llu",
								h_lk_cls[a],
								h_lk_cls[b],
								h_nest[a][b]);
				fputc('\n', stderr);
			}
			_exit(0);
		}
		if (waitpid(pid, &status, 0) < 0 || !WIFEXITED(status) ||
		    WEXITSTATUS(status) != 0) {
			fprintf(stderr,
				"FATAL: scenario %d (%s) failed (WIFEXITED=%d WEXITSTATUS=%d WIFSIGNALED=%d WTERMSIG=%d)\n",
				scen_id, recs[i].name, WIFEXITED(status),
				WIFEXITED(status) ? WEXITSTATUS(status) : -1,
				WIFSIGNALED(status),
				WIFSIGNALED(status) ? WTERMSIG(status) : -1);
			return 1;
		}
		i = j;
		scen_id++;
	}
	fclose(harness_dump);
	return 0;
}
