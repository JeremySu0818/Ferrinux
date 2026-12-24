// SPDX-License-Identifier: GPL-2.0-only
/*
 * workers-row workqueue + deferred-vfree oracle harness.
 *
 * Compiles the FROZEN baseline fragments (oracle_generated.h — see
 * generate_oracle.py for the extraction and the config pins) on the
 * host and drives them through the shared scenario corpus with the
 * SAME determinism model the Rust mirror implements
 * (rust/kernel/workqueue/src/pool.rs + rust/mm/vmalloc/src/vfree.rs):
 * the driver never runs concurrently with a worker; a worker executes
 * ONLY when the scenario issues a W (worker_run) op, and
 * wait_for_completion drives pools until the barrier it waits for
 * completes (the driver-rendezvous model).
 *
 * Kernel-environment model (every non-frozen definition is HERE, with
 * the citation; the frozen text is never edited):
 *  - atomics/bitops/cmpxchg: GCC builtins (single-threaded; the
 *    ordering modes are unobservable in this model).
 *  - locks (raw_spin_*, local_irq_*): no-ops (the corpus is
 *    single-threaded; the mirror tests its lock/irq witnesses
 *    separately).
 *  - worker threads: there are NO threads. harness_worker_run(cpu)
 *    reproduces the worker_thread() body bookkeeping
 *    (kernel/workqueue.c:3522-3581: worker_leave_idle, the
 *    need_more_worker recheck gate, the may_start_working leg, the
 *    WORKER_PREP|WORKER_REBOUND clear, the
 *    do { assign_work; process_scheduled_works } while (keep_working)
 *    drain, the WORKER_PREP re-set, worker_enter_idle) and calls the
 *    FROZEN assign_work/process_scheduled_works/process_one_work.
 *    The manage_workers() leg (:3547) is worker CREATION
 *    (kthread_create_on_node — the scheduler slice, the recorded
 *    reduction shared with the mirror): the harness records the leg on
 *    stderr and CONTINUES with the awake worker serving the pool
 *    alone (the pin's manage_workers() == false continuation). Pool
 *    nr_workers therefore stays 1; the spawn bookkeeping (a second
 *    idle worker) is the ONE state difference the dumps exclude (the
 *    dump surface is the work_data words, the pool queues, the pwq
 *    accounting, the worker idle flags, the deferred-vfree chain and
 *    the release accounting — all unaffected by the suppressed spawn,
 *    which only ever adds an idle bystander worker).
 *  - boot model: workqueue_init_early + alloc_workqueue("events", 0,
 *    0) + create_worker effects, hand-built (init_worker_pool's
 *    POOL_DISASSOCIATED :4983, pool->id/cpu/node, alloc_worker's
 *    WORKER_PREP flag :~1417 "on creation a worker is in !idle &&
 *    prep state", create_worker's nr_workers++ + worker_enter_idle,
 *    alloc_and_link_percpu_pwqs' one pwq per possible cpu with
 *    refcnt 1 :5701-5731, wq max_active = WQ_DFL_ACTIVE).
 *  - wake_up_process: records a WAKE line on stderr (never dumped);
 *    completion waits drive pools (see above).
 *  - vfree: the harness release TABLE mirrors the pinned vfree
 *    (mm/vmalloc.c:3484-3513) reduced legs the mirror shares (NULL
 *    no-op :3500, the remove_vm_area-miss WARN counter :3504-3508,
 *    the page/kfree release accounting); remove_vm_area's vmap_area
 *    rb-tree is the table (no in-tree producer yet). vfree_atomic and
 *    delayed_vfree_work are FROZEN.
 *  - timer/ida/rcu/kthread-work/idle-cull/mayday/BH/unbound/ordered/
 *    delayed/timer machinery: unreachable for this corpus; the frozen
 *    callers that reference them (timer_delete, mod_timer,
 *    kthread_queue_work, wq_select_unbound_cpu, is_chained_work,
 *    wq_node_nr_active, idr_find) get the stubs below (fail-loud
 *    where the pin says "cannot happen").
 *
 * Corpus grammar (scenarios.txt; the Rust dump test parses the SAME
 * file): comment lines start with '#'; "S <name>" starts a scenario
 * (dump header lines are emitted between scenarios by the ops only —
 * no scenario-name lines in the dump, keeping it scenario-order
 * deterministic); "M <work>" declares a modelled work item (funcs:
 * name "RE" re-queues work "NX" once from inside its execution — the
 * process_one_work :3338-before-:3360 discipline; all others plain);
 * "A <area> <nr_pages>" registers a modelled vm area;
 * ops: "X <cpu>" set the current cpu; "Q <work>" queue_work(system_
 * percpu_wq, work); "V <area>" vfree_atomic(addr); "W <cpu>"
 * worker_run(cpu); "C <work>" cancel_work_sync; "F <work>" flush_
 * work; "D <work>" disable_work; "E <work>" enable_work; "N <name>"
 * declare a named buffer NOT in the release table (the vfree
 * nonexistent-WARN leg). Work operands may also be the deferred
 * chain works "vq0".."vq3". "R" re-arms the RE→NX one-shot.
 *
 * Dump record shapes (identical emitter discipline in the Rust test):
 *   O <op> <args...> <ret>       the op echo (ret: 1/0, the worker
 *                                count, or - for no-value ops)
 *   D <work> <lo4> <form> ...    work_data word decomposition (every
 *                                M-declared work, declaration order):
 *                                <lo4> = structural bits hex (bit0
 *                                PENDING bit1 INACTIVE bit2 PWQ bit3
 *                                LINKED); form Q (WORK_STRUCT_PWQ):
 *                                "Q <color> pwq<i>" (the pwq pointer
 *                                symbolized to its index); form O:
 *                                "O b<bh> d<disabled> <id|none>"
 *                                (off-queue pool id, none =
 *                                WORK_OFFQ_POOL_NONE)
 *   Q <pool> <item>...           pool worklist, FIFO order (work
 *                                symbol or 0x hex address)
 *   P <pwq> <nif0> <na> <ref> <work_color> <flush_color>
 *   S <pool> <nr_idle> <nr_running> <idle0/1> <worker-flags-hex>
 *   R <cpu> <area>...            the deferred-vfree chain, newest
 *                                first (area symbol or 0x hex)
 *   B <freed_areas> <freed_pages> <nonexistent_warn>
 */

#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdarg.h>
#include <limits.h>
#include <errno.h>

/* The reference .config pins (asserted by the generator): the two
 * branches that select ACTIVE code in the frozen text. */
#define CONFIG_SMP
#define CONFIG_SYSFS
/* CONFIG_NR_CPUS = 64 in the reference build; the corpus models 4
 * cpus (the golden -smp 4): nr_cpu_ids is the model's cpu count, the
 * frozen code never sees a larger id. */
#define NR_CPUS 64
#define HZ 250
#define BITS_PER_LONG 64
#define BITS_PER_LONG_LONG 64

typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;
typedef uint64_t u64;

/* Forward tags: harness stub prototypes must not capture fresh
 * function-scope struct types for what oracle_generated.h defines. */
struct work_struct;
struct delayed_work;
struct workqueue_struct;
struct worker;
struct worker_pool;
struct wq_node_nr_active;

#define NR_CPUS_MODEL 4

/* ---------------- compiler / ACCESS model ---------------- */
#define likely(x) __builtin_expect(!!(x), 1)
#define unlikely(x) __builtin_expect(!!(x), 0)
#define READ_ONCE(x) (*(volatile __typeof__(x) *)&(x))
#define WRITE_ONCE(x, v)                                                 \
	({                                                               \
		*(volatile __typeof__(x) *)&(x) = (v);                   \
	})
#define ACCESS_PRIVATE(operation, member) ((operation)->member)
#define smp_mb() __atomic_thread_fence(__ATOMIC_SEQ_CST)
#define smp_rmb() __atomic_thread_fence(__ATOMIC_ACQUIRE)
#define smp_wmb() __atomic_thread_fence(__ATOMIC_RELEASE)
#define smp_load_acquire(p)                                              \
	({ __auto_type _v = __atomic_load_n((p), __ATOMIC_ACQUIRE); _v; })
#define smp_store_release(p, v) __atomic_store_n((p), (v), __ATOMIC_RELEASE)
#define barrier() __asm__ __volatile__("" ::: "memory")
#define cpu_relax() barrier()
#define ____cacheline_aligned __attribute__((aligned(64)))
#define __read_mostly
#define __weak
#define ____maybe_unused __attribute__((unused))
#define __printf(a, b) __attribute__((format(printf, a, b)))
#ifndef __always_inline
#define __always_inline inline __attribute__((always_inline))
#endif
#define __visible
#define noinline
#define __latent_entropy
#define __randomize_layout
#define __no_randomize_layout
#define __force
#define __kernel
#define __rcu
#define __percpu
#define __user
#define __aligned(x) __attribute__((aligned(x)))
#define __aligned_largest
#define __assume_aligned(a, b)
#define __alloc_size(x)
#define __counted_by(x)
#define __nonstring
#define __flex_array
#define __assume(x)
#define __struct_group(atag, stag, aattrs, sattrs) struct stag
#define __struct_group_attrib(aattrs, sattrs)
#define __deprecated_in_rust
#define __alloc_size__(x, y)
#define __context_unsafe(...)
#define __releases(x)
#define __acquires(x)
#define __must_check
#define __cold
#define __ro_after_init
#define __maybe_unused __attribute__((unused))
#define __free(x)
#define __cleanup(x)
#define __guard(x)
#define __no_sanitize_address
#define __noscs
#define __nocfi
#define __fixup_early
#define __nostackprotector
#define __assume_aligned_r(a, b)
#define __counted_by_le(x)
#define __counted_by_be(x)
#define __private(name) name
#define REFCOUNT_UNSAFE_MOD_PTR

#define container_of(ptr, type, member)                                  \
	({                                                               \
		const __typeof__(((type *)0)->member) *__mptr = (ptr);   \
		(type *)((char *)__mptr - offsetof(type, member));       \
	})
#define BUILD_BUG_ON(e) do { } while (0)

/* ---------------- warnings / asserts ----------------
 * harness_printf is the ONLY place kernel-typed args reach a print
 * function: passing them through the function's ... parameter (as
 * the kernel's printk does) keeps frozen call-site arg types (e.g.
 * work_func_t for %ps) out of fprintf's typed checking. */
static void harness_printf(const char *fmt, ...)
{
	va_list ap;

	va_start(ap, fmt);
	vfprintf(stderr, fmt, ap);
	va_end(ap);
}
#define WARN(cond, ...)                                                  \
	({                                                               \
		if (cond) {                                              \
			harness_printf("WITNESS WARN@%d: ", __LINE__);   \
			harness_printf(__VA_ARGS__);                     \
			fputc('\n', stderr);                             \
		}                                                        \
		!!(cond);                                                \
	})
#define WARN_ONCE(cond, fmt...) WARN(cond, ##fmt)
#define WARN_ON_ONCE(cond) WARN(!!(cond), #cond)
#define WARN_ON(cond) WARN(!!(cond), #cond)
#define WARN_RATELIMIT(cond, fmt...) WARN(!!(cond), fmt)
static __always_inline void __bug(const char *why)
{
	fprintf(stderr, "FATAL(loud-fail): BUG() reached: %s\n", why);
	abort();
}
#define BUG() __bug("BUG()")
#define BUG_ON(c) do { if (c) __bug(#c); } while (0)
#define ASSERT(c) do { if (!(c)) __bug(#c); } while (0)

/* ---------------- print model ---------------- */
#define pr_emerg(fmt, ...) harness_printf(fmt, ##__VA_ARGS__)
#define pr_alert(fmt, ...) harness_printf(fmt, ##__VA_ARGS__)
#define pr_crit(fmt, ...) harness_printf(fmt, ##__VA_ARGS__)
#define pr_err(fmt, ...) harness_printf(fmt, ##__VA_ARGS__)
#define pr_warn(fmt, ...) harness_printf(fmt, ##__VA_ARGS__)
#define pr_notice(fmt, ...) harness_printf(fmt, ##__VA_ARGS__)
#define pr_info(fmt, ...) harness_printf(fmt, ##__VA_ARGS__)
#define pr_cont(fmt, ...) harness_printf(fmt, ##__VA_ARGS__)
#define pr_info_once pr_info
/* pr_* are (fmt, ...) shaped (as the kernel's); _once variants print
 * at most once (the kernel's semantics minus rate limiting). */
#define pr_warn_once(fmt, ...)                                           \
	do {                                                             \
		static bool __once;                                      \
		if (!__once) {                                           \
			__once = true;                                   \
			harness_printf(fmt, ##__VA_ARGS__);              \
		}                                                        \
	} while (0)
#define pr_err_once pr_err
#define pr_err_ratelimited pr_err
#define dump_stack() do { } while (0)
#define debug_show_held_locks(t) do { } while (0)

/* ---------------- atomics ---------------- */
typedef struct { int counter; } atomic_t;
typedef struct { unsigned long counter; } atomic_long_t;
#define ATOMIC_INIT(i) { .counter = (i) }
#define ATOMIC_LONG_INIT(i) { .counter = (i) }
#define atomic_read(v) __atomic_load_n(&(v)->counter, __ATOMIC_SEQ_CST)
#define atomic_set(v, i) __atomic_store_n(&(v)->counter, (i), __ATOMIC_SEQ_CST)
#define atomic_long_read(v) __atomic_load_n(&(v)->counter, __ATOMIC_SEQ_CST)
#define atomic_long_set(v, i) __atomic_store_n(&(v)->counter, (i), __ATOMIC_SEQ_CST)
#define atomic_inc(v) __atomic_add_fetch(&(v)->counter, 1, __ATOMIC_SEQ_CST)
#define atomic_dec(v) __atomic_sub_fetch(&(v)->counter, 1, __ATOMIC_SEQ_CST)
#define atomic_dec_return(v) __atomic_sub_fetch(&(v)->counter, 1, __ATOMIC_SEQ_CST)
#define atomic_inc_return(v) __atomic_add_fetch(&(v)->counter, 1, __ATOMIC_SEQ_CST)
#define atomic_add_return(i, v) __atomic_add_fetch(&(v)->counter, (i), __ATOMIC_SEQ_CST)
#define atomic_sub(i, v) __atomic_sub_fetch(&(v)->counter, (i), __ATOMIC_SEQ_CST)
#define atomic_add(i, v) __atomic_add_fetch(&(v)->counter, (i), __ATOMIC_SEQ_CST)
static __always_inline int __atomic_dec_and_test(atomic_t *v)
{
	return __atomic_sub_fetch(&v->counter, 1, __ATOMIC_SEQ_CST) == 0;
}
#define atomic_dec_and_test(v) __atomic_dec_and_test(v)
#define atomic_try_cmpxchg_relaxed(v, oldp, n)                           \
	({                                                               \
		int __o = *(oldp);                                       \
		bool __s = __atomic_compare_exchange_n(&(v)->counter,    \
			&__o, (n), false, __ATOMIC_SEQ_CST,              \
			__ATOMIC_SEQ_CST);                               \
		*(oldp) = __o;                                           \
		__s;                                                     \
	})
#define atomic_try_cmpxchg(v, oldp, n) atomic_try_cmpxchg_relaxed(v, oldp, n)
#define atomic_cmpxchg(v, o, n)                                          \
	({                                                               \
		int __o = (o);                                           \
		__atomic_compare_exchange_n(&(v)->counter, &__o, (n),    \
			false, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);      \
		__o;                                                     \
	})

#define try_cmpxchg(ptr, oldp, new)                                      \
	({                                                               \
		__auto_type __n_ = (new);                                \
		__auto_type __o_ = *(oldp);                              \
		bool __s_ = __atomic_compare_exchange_n((ptr), &__o_,    \
			__n_, false, __ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);\
		*(oldp) = __o_;                                          \
		__s_;                                                    \
	})
#define cmpxchg(ptr, old, new)                                           \
	({                                                               \
		__auto_type __o_ = (old);                                \
		__atomic_compare_exchange_n((ptr), &__o_, (new), false,  \
			__ATOMIC_SEQ_CST, __ATOMIC_SEQ_CST);             \
		__o_;                                                    \
	})
#define cmpxchg_relaxed(ptr, old, new) cmpxchg(ptr, old, new)
#define xchg(ptr, v) __atomic_exchange_n((ptr), (v), __ATOMIC_SEQ_CST)

/* ---------------- bitops ---------------- */
static inline int test_bit(int nr, const volatile unsigned long *addr)
{
	return (*addr >> nr) & 1UL;
}
static inline void __set_bit(int nr, volatile unsigned long *addr)
{
	*addr |= 1UL << nr;
}
static inline void set_bit(int nr, volatile unsigned long *addr)
{
	*addr |= 1UL << nr;
}
static inline void __clear_bit(int nr, volatile unsigned long *addr)
{
	*addr &= ~(1UL << nr);
}
static inline int clear_bit(int nr, volatile unsigned long *addr)
{
	unsigned long old = *addr;
	*addr = old & ~(1UL << nr);
	return (old >> nr) & 1;
}
static inline int test_and_set_bit(int nr, volatile unsigned long *addr)
{
	unsigned long old = *addr;
	*addr = old | (1UL << nr);
	return (old >> nr) & 1;
}
static inline int test_and_clear_bit(int nr, volatile unsigned long *addr)
{
	unsigned long old = *addr;
	*addr = old & ~(1UL << nr);
	return (old >> nr) & 1;
}

/* ---------------- locks / irqs (single-threaded: no-ops) ----------
 * NOTE: the struct TAGS (mutex) matter: the frozen workqueue_struct
 * embeds a `struct mutex` VALUE, so the tag must exist (a typedef of
 * an anonymous struct would not define `struct mutex`). */
typedef struct { int _l; } raw_spinlock_t;
typedef struct { int _l; } spinlock_t;
struct mutex { int _l; };
static inline void mutex_lock(struct mutex *m) { (void)m; }
static inline void mutex_unlock(struct mutex *m) { (void)m; }
static inline void mutex_lock_nested(struct mutex *m, int t)
{
	(void)m; (void)t;
}
/* lock_class_key needs the TAG (the frozen __INIT_WORK macro and
 * insert_wq_barrier declare `struct lock_class_key` values). */
struct lock_class_key { int _l; };
typedef struct lock_class_key lock_class_key;
struct lockdep_map { int _l; };
struct lock_class;
struct held_lock;

#define raw_spin_lock_init(l) do { } while (0)
#define raw_spin_lock(l) do { } while (0)
#define raw_spin_unlock(l) do { } while (0)
#define raw_spin_lock_irq(l) do { } while (0)
#define raw_spin_unlock_irq(l) do { harness_irqs_disabled = 0; } while (0)
#define raw_spin_lock_irqsave(l, f) do { (f) = 0; harness_irqs_disabled = 1; } while (0)
#define raw_spin_unlock_irqrestore(l, f) do { (void)(f); harness_irqs_disabled = 0; } while (0)
#define spin_lock_init(l) do { } while (0)
#define spin_lock(l) do { } while (0)
#define spin_unlock(l) do { } while (0)
#define spin_lock_irq(l) do { } while (0)
#define spin_unlock_irq(l) do { } while (0)
static int harness_irqs_disabled = 1; /* driver quiesces w/ irqs off */
#define local_irq_save(f) do { (f) = 0; harness_irqs_disabled = 1; } while (0)
#define local_irq_restore(f) do { (void)(f); harness_irqs_disabled = 0; } while (0)
#define local_irq_disable() do { harness_irqs_disabled = 1; } while (0)
#define local_irq_enable() do { harness_irqs_disabled = 0; } while (0)
#define local_lock_irq(l) do { } while (0)
#define local_unlock_irq(l) do { } while (0)
#define raw_spin_trylock(l) 1

/* ---------------- lockdep / RCU / tracing / debugobj no-ops ------- */
#define lockdep_assert_held(l) do { (void)(l); } while (0)
#define lockdep_assert_held_once(l) do { (void)(l); } while (0)
#define lockdep_assert_irqs_disabled() do { } while (0)
#define lockdep_assert_irqs_enabled() do { } while (0)
#define lock_is_held_type(l, r) 1
#define assert_rcu_or_pool_mutex() do { } while (0)
#define list_entry_rcu(ptr, type, member) list_entry(ptr, type, member)
#define ARRAY_SIZE(arr) (sizeof(arr) / sizeof((arr)[0]))
/* BH softirq/irq_work legs (kick_bh_pool): POOL_BH is never set for
 * the per-cpu substrate, so these are fail-loud definitions for the
 * frozen kick_bh_pool (the workqueue.c bh_pool_irq_work accessor
 * needs the per-cpu irq_work array this model omits). */
struct irq_work;
static struct irq_work *bh_pool_irq_work(struct worker_pool *pool)
{
	(void)pool;
	__bug("bh_pool_irq_work (POOL_BH never set)");
	return NULL;
}
static inline bool irq_work_queue_on(struct irq_work *work, int cpu)
{
	(void)work; (void)cpu;
	__bug("irq_work_queue_on (POOL_BH never set)");
	return false;
}
static inline void raise_softirq_irqoff(unsigned int nr)
{
	(void)nr;
	__bug("raise_softirq_irqoff (POOL_BH never set)");
}
#define HI_SOFTIRQ 0
#define TASKLET_SOFTIRQ 5
#define rcu_read_lock() do { } while (0)
#define rcu_read_unlock() do { } while (0)
#define rcu_assign_pointer(a, p) do { (a) = (p); } while (0)
#define rcu_dereference(p) (p)
#define rcu_access_pointer(p) (p)
#define RCU_INIT_POINTER(a, p) do { (a) = (p); } while (0)
static inline int rcu_preempt_depth(void) { return 0; }
struct rcu_head { void (*func)(struct rcu_head *h); };
/* lockdep no-ops DROP their argument (as the real !CONFIG_LOCKDEP
 * lockdep.h macros do): frozen sites reference LOCKDEP-only struct
 * members (wq->lockdep_map) inside those arguments. */
#define lock_map_acquire(l) do { } while (0)
#define lock_map_release(l) do { } while (0)
#define lockdep_invariant_state(f) do { } while (0)
#define lockdep_depth(t) 0
#define lockdep_copy_map(d, s) do { } while (0)
static inline void debug_work_activate(struct work_struct *w) { (void)w; }
static inline void debug_work_deactivate(struct work_struct *w) { (void)w; }
#define kasan_record_aux_stack(w) do { (void)(w); } while (0)
#define kmemleak_free(a) do { (void)(a); } while (0)
#define might_sleep() do { } while (0)
#define cond_resched() do { } while (0)
#define preempt_count() 0
#define in_atomic() 0
#define in_nmi() 0
#define in_interrupt() 0
#define in_hardirq() 0
#define irqs_disabled() harness_irqs_disabled
#define trace_workqueue_queue_work(a, b, c) do { } while (0)
#define trace_workqueue_activate_work(w) do { } while (0)
#define trace_workqueue_execute_start(w) do { } while (0)
#define trace_workqueue_execute_end(w, f) do { } while (0)
#define init_completion_map(c, m) init_completion(c)
#define destroy_work_on_stack(w) do { (void)(w); } while (0)
#define guard(type) harness_guard_##type
static inline void harness_guard_rcu(void) { }
#define IS_ENABLED(c) 0
#define __is_defined(c) 0
/* !CONFIG_DEBUG_OBJECTS_WORK / !CONFIG_LOCKDEP stand-ins (the frozen
 * init_work span calls __init_work; flush paths call the touch_*
 * lockdep_map helpers): */
static inline void __init_work(struct work_struct *work, int onstack)
{
	(void)work; (void)onstack;
}
#define touch_work_lockdep_map(...) do { } while (0)
#define touch_wq_lockdep_map(...) do { } while (0)
/* check_flush_dependency's sched side (no current worker in this
 * single-threaded model — every work item runs from the driver): */
static struct worker *current_wq_worker(void);
static struct worker *current_wq_worker(void) { return NULL; }
#define PF_MEMALLOC 0x00002000
static inline void workqueue_callback_cancel_wait_running(struct worker_pool *p)
{
	__bug("workqueue_callback_cancel_wait_running (PREEMPT_RT dead leg)");
}

/* ---------------- timers (idle-cull/deadline legs unreachable) ---- */
struct timer_list {
	unsigned long expires;
	void (*function)(struct timer_list *);
};
static inline void timer_setup(struct timer_list *t, void (*f)(struct timer_list *), unsigned int flags)
{
	t->function = f;
}
static inline int mod_timer(struct timer_list *t, unsigned long expires)
{
	t->expires = expires;
	return 0;
}
static inline int timer_pending(const struct timer_list *t)
{
	return t->expires != 0;
}
static inline void del_timer(struct timer_list *t) { t->expires = 0; }
/* try_to_grab_pending's delayed-work leg: the corpus never cancels a
 * delayed work (WORK_CANCEL_DELAYED never set), so the branch is
 * dead; delete-false means "not queued" (pin's contract). */
static inline int timer_delete(struct timer_list *t) { return 0; }
/* NOTE: no IDLE_WORKER_TIMEOUT here — the frozen wq_internal_consts
 * enum (workqueue.c, extracted) defines it (and WQ_NAME_LEN,
 * MAX_IDLE_WORKERS_RATIO, BUSY_WORKER_HASH_ORDER, HIGHPRI_NICE_LEVEL
 * whose sched prio constants are the harness environment below). */
#define MIN_NICE (-20)
#define MAX_NICE 19

/* ---------------- ida / kthread work (dead legs) ------------------ */
struct ida { int _x; };
static inline int ida_alloc(struct ida *ida, unsigned int f) { return -28; }
static inline void ida_free(struct ida *ida, unsigned int id) { (void)ida; (void)id; }
struct kthread_work { int _pad; }; /* embedded, never touched (the
				    * release leg is fail-loud) */
struct kthread_worker;
static struct kthread_worker *pwq_release_worker; /* never armed */
static inline void kthread_queue_work(struct kthread_worker *w,
				      struct kthread_work *work)
{
	__bug("kthread_queue_work (put_pwq release: per-cpu pwq refcnt never 0)");
}

/* ---------------- cpumask (small model) -------------------------- */
typedef struct { unsigned long bits; } cpumask_t;
typedef cpumask_t cpumask_var_t[1];
static cpumask_t harness_all_cpus;
static cpumask_t harness_online_cpus;
const cpumask_t *cpu_online_mask = &harness_online_cpus;
#define cpu_possible_mask (&harness_all_cpus)
static inline void cpumask_set_cpu(int cpu, cpumask_t *m)
{
	m->bits |= 1UL << cpu;
}
static inline int cpumask_test_cpu(int cpu, const cpumask_t *m)
{
	return (m->bits >> cpu) & 1UL;
}
static inline unsigned int
cpumask_any_and_distribute(const cpumask_t *a, const cpumask_t *b)
{
	unsigned long both = a->bits & b->bits;
	if (!both)
		return NR_CPUS_MODEL;
	return __builtin_ctzl(both);
}
static inline int cpumask_first(const cpumask_t *m)
{
	return m->bits ? __builtin_ctzl(m->bits) : NR_CPUS_MODEL;
}

struct wq_device;

/* ---------------- tasks (the driver + the worker task stubs) ------ */
struct sched_entity {
	unsigned long long sum_exec_runtime;
};
struct task_struct {
	int pid;
	char comm[16];
	unsigned int flags;
	int wake_cpu;
	struct sched_entity se;
};
static struct task_struct harness_task_main = { .pid = 1, .comm = "driver" };
#define current (&harness_task_main)
#define task_pid_nr(t) ((t)->pid)
static unsigned long harness_wakes; /* stderr witness only */
static inline int wake_up_process(struct task_struct *p)
{
	harness_wakes++;
	fprintf(stderr, "WAKE %s\n", p->comm);
	return 1;
}
struct worker_pool; /* fwd for the stubs below */

/* ---------------- idr (get_work_pool's pool lookup) --------------- */
struct idr { int _x; };
static struct idr worker_pool_idr;
static struct worker_pool *idr_find(struct idr *idr, int id);

/* ---------------- percpu emulation -------------------------------
 * The frozen DEFINE_PER_CPU sites (vfree_deferred in vmalloc.c) name
 * the per-cpu instance after its symbol: the model declares that
 * symbol as a cpu-indexed ARRAY. Current-cpu accessors take &arr[
 * harness_cpu]; the dump/reset walk every element. wq->cpu_pwq is a
 * plain base pointer into harness_pwqs (per_cpu_ptr does the cpu
 * offset, mirroring the real percpu arithmetic). */
static int harness_cpu; /* the model's current cpu (X ops) */
#define raw_smp_processor_id() harness_cpu
#define smp_processor_id() raw_smp_processor_id()
#define nr_cpu_ids NR_CPUS_MODEL
unsigned long jiffies = 1000;
#define DEFINE_PER_CPU(type, name) type name[NR_CPUS_MODEL]
#define DEFINE_PER_CPU_SHARED_ALIGNED(type, name) DEFINE_PER_CPU(type, name)
#define raw_cpu_ptr(p) (&(*p)[harness_cpu])
#define this_cpu_ptr(p) (&(*p)[harness_cpu])
#define per_cpu_ptr(p, cpu) ((p) + (cpu))
bool wq_online = true;

/* ---------------- unbound/chain stubs (dead for the corpus) ------- */
static unsigned harness_unbound_legs;
static inline int wq_select_unbound_cpu(int cpu)
{
	harness_unbound_legs++; /* per-cpu wq: __queue_work never hits */
	return cpu;
}
struct workqueue_struct;
static struct workqueue_struct *system_percpu_wq;
/* is_chained_work is only reachable via __WQ_DRAINING|__WQ_DESTROYING
 * (wq->flags stays 0 in the corpus): unreachable. */
static bool is_chained_work(struct workqueue_struct *wq);
struct wq_node_nr_active;
static struct wq_node_nr_active *wq_node_nr_active(struct workqueue_struct *wq,
						   int node);

/* hash_min: the bucket INDEX function (include/linux/hash.h's
 * hash_long formula, golden-ratio 64). Not extracted because it only
 * decides bucket placement; every frozen lookup keys on the UNIQUE
 * work pointer (find_worker_executing_work matches
 * current_work == work), so the in-bucket scan order is not
 * observable for this corpus. */
#define GOLDEN_RATIO_64 0x61C8864680B583EBull
#define hash_min(val, bits)                                              \
	((u32)(((u64)(uintptr_t)(val) * GOLDEN_RATIO_64)                 \
	       >> (64 - (bits))))
static inline int ilog2(unsigned long v)
{
	int r = 0;
	while (v >>= 1)
		r++;
	return r;
}

/* ---------------- completions ------------------------------------ */
struct completion {
	int done;
};
static inline void init_completion(struct completion *c) { c->done = 0; }
static inline void complete(struct completion *c) { c->done++; }
static inline bool try_wait_for_completion(struct completion *c)
{
	if (c->done) {
		c->done--;
		return true;
	}
	return false;
}
static void harness_drive_until_done(struct completion *c);
static void wait_for_completion(struct completion *c)
{
	harness_drive_until_done(c);
}

static inline unsigned int strscpy(char *d, const char *s, size_t n)
{
	return snprintf(d, n, "%s", s);
}

/* ================================================================== */
/* queue_work_on is defined LATER inside the frozen workqueue.c; the
 * frozen workqueue.h inline queue_work calls it first. */
bool queue_work_on(int cpu, struct workqueue_struct *wq,
		   struct work_struct *work);
/* The harness release table (the pin's reduced vfree legs, defined
 * below the include once the area tables exist). */
void vfree(const void *addr);
#include "oracle_generated.h"
/* ================================================================== */

/* ---------------- frozen-reference back-definitions --------------- */
static struct worker_pool harness_pools[NR_CPUS_MODEL];
static struct pool_workqueue harness_pwqs[NR_CPUS_MODEL];
static struct worker harness_workers[NR_CPUS_MODEL];
static struct task_struct harness_worker_tasks[NR_CPUS_MODEL];
static struct workqueue_struct *harness_wq;
/* wq->cpu_pwq is a pool_workqueue* PERCPU ARRAY (the kernel's
 * alloc_percpu(struct pool_workqueue *)): this is that array. */
static struct pool_workqueue *harness_cpu_pwq_arr[NR_CPUS_MODEL];
struct wq_node_nr_active harness_nna0;
static struct workqueue_attrs harness_attrs;

static struct worker_pool *idr_find(struct idr *idr, int id)
{
	(void)idr;
	if (id < 0 || id >= NR_CPUS_MODEL)
		return NULL;
	return &harness_pools[id];
}

static bool is_chained_work(struct workqueue_struct *wq)
{
	(void)wq; /* unreachable: see the prelude stub note */
	return false;
}

static struct wq_node_nr_active *wq_node_nr_active(struct workqueue_struct *wq,
						   int node)
{
	/* unbound-only leg (dead: per-cpu pools short-circuit first) */
	return &harness_nna0;
}

/* ---------------- the modelled work items + funcs ----------------- */
#define MAX_WORKS 32
static struct work_struct harness_works[MAX_WORKS];
static const char *harness_work_names[MAX_WORKS];
static int n_works;

#define MAX_AREAS 64
static unsigned long long harness_area_bufs[MAX_AREAS][8];
static const char *harness_area_names[MAX_AREAS];
static u64 harness_area_pages[MAX_AREAS];
static bool harness_area_live[MAX_AREAS];
static int n_areas;
/* Named buffers NOT in the release table (the vfree nonexistent-WARN
 * leg: the pin's addr reaches vfree() without a vm area). */
static unsigned long long *harness_raw_bufs[MAX_AREAS];
static const char *harness_raw_names[MAX_AREAS];
static int n_raw;
static u64 harness_freed_areas, harness_freed_pages, harness_nonexistent_warn;

static int work_idx(const char *name)
{
	for (int i = 0; i < n_works; i++)
		if (!strcmp(harness_work_names[i], name))
			return i;
	fprintf(stderr, "FATAL: unknown work %s\n", name);
	abort();
}

static const char *work_sym(u64 addr)
{
	static char hex[32];
	for (int i = 0; i < n_works; i++)
		if ((u64)&harness_works[i] == addr)
			return harness_work_names[i];
	/* the deferred-vfree chain works (schedule_work'd by the
	 * frozen vfree_atomic): symbolize per cpu (the mirror names
	 * its chain works the same way). */
	{
		u64 base = (u64)&vfree_deferred[0].wq;
		u64 stride = sizeof(vfree_deferred[0]);
		if (addr >= base &&
		    (addr - base) % stride == 0 &&
		    (addr - base) / stride < NR_CPUS_MODEL &&
		    (addr - base) / stride < (u64)NR_CPUS_MODEL) {
			static char tok[NR_CPUS_MODEL][8];
			int c = (int)((addr - base) / stride);
			if (!tok[c][0])
				snprintf(tok[c], sizeof tok[c], "vq%d",
					 c);
			return tok[c];
		}
	}
	snprintf(hex, sizeof hex, "0x%llx", (unsigned long long)addr);
	return hex;
}

static const char *area_sym(u64 addr)
{
	static char hex[32];
	for (int i = 0; i < n_areas; i++)
		if ((u64)harness_area_bufs[i] == addr)
			return harness_area_names[i];
	for (int i = 0; i < n_raw; i++)
		if ((u64)harness_raw_bufs[i] == addr)
			return harness_raw_names[i];
	snprintf(hex, sizeof hex, "0x%llx", (unsigned long long)addr);
	return hex;
}

/* Resolve an op's work operand: an M-declared symbol or a
 * "vq<cpu>" deferred-vfree chain work (the mirror's
 * VfreeDeferred.percpu[cpu].wq). Returns the work pointer or NULL
 * (unknown name; caller aborts). */
static struct work_struct *resolve_work(const char *name)
{
	if (name[0] == 'v' && name[1] == 'q') {
		int c = name[2] - '0';

		if (name[3] == '\0' && c >= 0 && c < NR_CPUS_MODEL)
			return &vfree_deferred[c].wq;
		return NULL;
	}
	for (int i = 0; i < n_works; i++)
		if (!strcmp(harness_work_names[i], name))
			return &harness_works[i];
	return NULL;
}

/* ---------------- the harness vfree (the pin's reduced legs) ------
 * mm/vmalloc.c:3484-3513: the !addr no-op (:3500), the
 * remove_vm_area-miss WARN counter (:3504-3508), the page/kvfree/
 * kfree release (:3512-3513) as the accounting counters, the
 * vm_reset_perms flag check absent (no VM_FLUSH_RESET_PERMS
 * producer). The table lookup stands in for remove_vm_area's
 * vmap_area rb-tree (the mirror's recorded reduction). */
void vfree(const void *addr)
{
	if (!addr)
		return;
	for (int i = 0; i < n_areas; i++) {
		if (harness_area_live[i] &&
		    (u64)harness_area_bufs[i] == (u64)addr) {
			harness_area_live[i] = false;
			harness_freed_areas++;
			harness_freed_pages += harness_area_pages[i];
			return;
		}
	}
	WARN(1, "Trying to vfree() nonexistent vm area (%p)", addr);
	harness_nonexistent_warn++;
}

/* ---------------- the work funcs ----------------------------------
 * "RE" re-queues work "NX" ONCE from inside its execution (the pin
 * allows it: process_one_work clears PENDING at :3338 BEFORE the
 * :3360 call). All other funcs are plain exec echoes (stderr — the
 * dump is state, never an exec log). */
static int harness_requeue_armed;
static void exec_plain(struct work_struct *work)
{
	fprintf(stderr, "EXEC %s\n", work_sym((u64)work));
}
static void exec_requeue(struct work_struct *work)
{
	fprintf(stderr, "EXEC %s (requeue NX=%d)\n", work_sym((u64)work),
		harness_requeue_armed);
	if (harness_requeue_armed) {
		harness_requeue_armed = 0;
		queue_work(system_percpu_wq, &harness_works[work_idx("NX")]);
	}
}

/* ---------------- boot model (workqueue_init_early + the
 * alloc_workqueue("events", 0, 0) + create_worker effects) ---------
 * pool id/cpu assignment (init_worker_pool's POOL_DISASSOCIATED
 * :4983; the per-cpu dfl pools id 0..3 in cpu order), the boot worker
 * (alloc_worker WORKER_PREP + create_worker's nr_workers++ +
 * worker_enter_idle), the per-cpu pwqs (alloc_and_link_percpu_pwqs
 * :5701: refcnt 1, the cpu_pwq array, the wq->pwqs link order),
 * max_active = WQ_DFL_ACTIVE (alloc_workqueue). */
static void boot_workqueues(void)
{
	struct workqueue_struct *wq;

	cpumask_set_cpu(0, &harness_all_cpus);
	cpumask_set_cpu(1, &harness_all_cpus);
	cpumask_set_cpu(2, &harness_all_cpus);
	cpumask_set_cpu(3, &harness_all_cpus);
	harness_online_cpus = harness_all_cpus;

	harness_attrs.nice = 0;
	harness_attrs.affn_strict = false;
	harness_attrs.ordered = false;
	harness_attrs.cpumask[0] = harness_all_cpus;
	harness_attrs.__pod_cpumask[0] = harness_all_cpus;

	harness_nna0.max = WQ_DFL_ACTIVE;
	atomic_set(&harness_nna0.nr, 0);
	INIT_LIST_HEAD(&harness_nna0.pending_pwqs);

	wq = calloc(1, sizeof(*wq) + sizeof(void *));
	snprintf(wq->name, WQ_NAME_LEN, "events");
	wq->flags = 0;
	wq->max_active = WQ_DFL_ACTIVE;
	wq->saved_max_active = WQ_DFL_ACTIVE;
	wq->min_active = 1;
	wq->saved_min_active = 1;
	wq->work_color = 0;
	wq->flush_color = -1;
	atomic_set(&wq->nr_pwqs_to_flush, 0);
	INIT_LIST_HEAD(&wq->pwqs);
	INIT_LIST_HEAD(&wq->list);
	INIT_LIST_HEAD(&wq->flusher_queue);
	INIT_LIST_HEAD(&wq->flusher_overflow);
	INIT_LIST_HEAD(&wq->maydays);
	wq->attrs = &harness_attrs;
	wq->cpu_pwq = harness_cpu_pwq_arr;
	wq->node_nr_active[0] = &harness_nna0;
	harness_wq = wq;
	system_percpu_wq = wq;

	for (int cpu = 0; cpu < NR_CPUS_MODEL; cpu++) {
		struct worker_pool *pool = &harness_pools[cpu];
		struct worker *worker = &harness_workers[cpu];
		struct pool_workqueue *pwq = &harness_pwqs[cpu];

		INIT_LIST_HEAD(&pool->worklist);
		INIT_LIST_HEAD(&pool->idle_list);
		INIT_LIST_HEAD(&pool->workers);
		memset(pool->busy_hash, 0, sizeof(pool->busy_hash));
		pool->id = cpu; /* the boot ida in cpu order */
		pool->cpu = cpu;
		pool->node = 0;
		pool->flags = POOL_DISASSOCIATED;
		pool->attrs = &harness_attrs;
		pool->nr_workers = 1;
		pool->nr_running = 0; /* the boot worker holds PREP */
		pool->last_progress_ts = jiffies;

		snprintf(harness_worker_tasks[cpu].comm, 16, "kworker/%d:0",
			 cpu);
		harness_worker_tasks[cpu].pid = 100 + cpu;
		harness_worker_tasks[cpu].wake_cpu = cpu;

		INIT_LIST_HEAD(&worker->entry);
		INIT_LIST_HEAD(&worker->scheduled);
		INIT_LIST_HEAD(&worker->node);
		worker->flags = WORKER_PREP; /* alloc_worker */
		worker->task = &harness_worker_tasks[cpu];
		worker->pool = pool;
		worker->id = cpu;
		worker->current_color = INT_MAX;
		list_add_tail(&worker->node, &pool->workers); /* attach */
		worker_enter_idle(worker); /* create_worker's tail */

		pwq->pool = pool;
		pwq->wq = wq;
		pwq->work_color = 0;
		pwq->flush_color = -1;
		pwq->refcnt = 1; /* alloc_and_link_percpu_pwqs */
		pwq->nr_active = 0;
		pwq->plugged = false;
		INIT_LIST_HEAD(&pwq->inactive_works);
		INIT_LIST_HEAD(&pwq->pending_node);
		INIT_WORK_ONSTACK_KEY(&pwq->mayday_cursor,
				      mayday_cursor_func, NULL);
		list_add_tail(&pwq->pwqs_node, &wq->pwqs);
		harness_cpu_pwq_arr[cpu] = pwq;
		/* the vmalloc substrate (vfree_deferred_init's
		 * for_each_possible_cpu loop): chain + work. */
		init_llist_head(&vfree_deferred[cpu].list);
		INIT_WORK(&vfree_deferred[cpu].wq, delayed_vfree_work);
	}
	wq_online = true;
}

/* Scenario boundary: full model reset (the mirror's fresh substrate
 * per scenario; see main()). */
static void harness_reset(void)
{
	memset(harness_pools, 0, sizeof(harness_pools));
	memset(harness_pwqs, 0, sizeof(harness_pwqs));
	memset(harness_workers, 0, sizeof(harness_workers));
	memset(harness_worker_tasks, 0, sizeof(harness_worker_tasks));
	memset(harness_cpu_pwq_arr, 0, sizeof(harness_cpu_pwq_arr));
	memset(&harness_nna0, 0, sizeof(harness_nna0));
	memset(&harness_attrs, 0, sizeof(harness_attrs));
	memset(&harness_works, 0, sizeof(harness_works));
	memset(vfree_deferred, 0, sizeof(vfree_deferred));
	n_works = 0;
	n_areas = 0;
	n_raw = 0;
	harness_freed_areas = 0;
	harness_freed_pages = 0;
	harness_nonexistent_warn = 0;
	harness_requeue_armed = 0;
	harness_cpu = 0;
	jiffies = 1000;
	boot_workqueues();
}

/* ---------------- the driver-driven worker execution --------------
 * harness_worker_run reproduces worker_thread :3522-3581 (see the
 * file header); returns the number of executed work items (the
 * PWQ_STAT_COMPLETED delta — the mirror's worker_run return).
 * manage_workers()'s spawn leg (:3547, kthread creation — the
 * scheduler slice) is recorded and continues (the pin's
 * manage_workers() == false continuation). */
static u64 completed_total(void)
{
	u64 t = 0;
	for (int i = 0; i < NR_CPUS_MODEL; i++)
		t += harness_pwqs[i].stats[PWQ_STAT_COMPLETED];
	return t;
}

static int harness_worker_run(int cpu)
{
	struct worker_pool *pool = &harness_pools[cpu];
	struct worker *worker = &harness_workers[cpu];
	int saved_cpu = harness_cpu;
	u64 before = completed_total();

	/* the executing worker's cpu is the pool's cpu (the mirror's
	 * worker_run pins current_cpu; process_one_work's cpu WARN is
	 * moot under POOL_DISASSOCIATED) */
	harness_cpu = cpu;
	raw_spin_lock_irq(&pool->lock);
	worker_leave_idle(worker);
	/* worker_thread :3535 `if (!need_more_worker(pool)) goto
	 * sleep;` — the :3533 recheck label is unreached here: the
	 * manage_workers leg below never goto recheck (its spawn leg
	 * is suppressed, so there is no "now a worker exists"
	 * recheck). */
	if (!need_more_worker(pool))
		goto sleep;
	if (unlikely(!may_start_working(pool))) {
		/* manage_workers(worker): the worker-CREATION leg is
		 * the scheduler slice (harness header); the pin's
		 * false-continuation is to serve alone. */
		fprintf(stderr, "WITNESS manage_workers-suppressed p%d\n",
			cpu);
	}
	WARN_ON_ONCE(!list_empty(&worker->scheduled));
	worker_clr_flags(worker, WORKER_PREP | WORKER_REBOUND);

	do {
		struct work_struct *work =
			list_first_entry(&pool->worklist,
					 struct work_struct, entry);
		if (assign_work(work, worker, NULL))
			process_scheduled_works(worker);
	} while (keep_working(pool));

	worker_set_flags(worker, WORKER_PREP);
sleep:
	worker_enter_idle(worker);
	raw_spin_unlock_irq(&pool->lock);
	harness_cpu = saved_cpu;
	return (int)(completed_total() - before);
}

/* wait_for_completion's rendezvous: run idle-capable pools (cpu
 * order) until the awaited completion fires; fail loud on no
 * forward progress (the mirror's flush rendezvous). */
static void harness_drive_until_done(struct completion *c)
{
	while (!c->done) {
		bool progressed = false;
		for (int cpu = 0; cpu < NR_CPUS_MODEL; cpu++) {
			if (list_empty(&harness_pools[cpu].worklist))
				continue;
			harness_worker_run(cpu);
			progressed = true;
			break;
		}
		if (!progressed) {
			fprintf(stderr,
				"FATAL(loud-fail): wait_for_completion with an empty worklist\n");
			abort();
		}
	}
	c->done--;
}

/* ---------------- the dump emitter -------------------------------- */
static FILE *dump;

/* work_data word decomposition (include/linux/workqueue.h:26-108;
 * the Rust mirror decomposes its word identically): the pwq POINTER
 * (host-private, ASLR) is symbolized to its pwq index. */
static int pwq_index_of(u64 ptr)
{
	u64 base = (u64)&harness_pwqs[0];

	if (ptr >= base && ptr < base + sizeof(harness_pwqs))
		return (int)((ptr - base) / sizeof(struct pool_workqueue));
	return -1;
}

static void dump_work_word(const char *name, u64 d)
{
	unsigned int lo4 = (unsigned int)(d & 0xF);

	if (d & WORK_STRUCT_PWQ) {
		int idx = pwq_index_of(d & WORK_STRUCT_PWQ_MASK);

		if (idx < 0) {
			fprintf(dump, "D %s %x Q %d 0x%llx\n", name, lo4,
				(int)((d >> WORK_STRUCT_COLOR_SHIFT) &
				      ((1UL << WORK_STRUCT_COLOR_BITS) - 1)),
				(unsigned long long)(d &
						     WORK_STRUCT_PWQ_MASK));
			return;
		}
		fprintf(dump, "D %s %x Q %d pwq%d\n", name, lo4,
			(int)((d >> WORK_STRUCT_COLOR_SHIFT) &
			      ((1UL << WORK_STRUCT_COLOR_BITS) - 1)), idx);
	} else {
		u64 id = (d >> WORK_OFFQ_POOL_SHIFT) &
			 ((1UL << WORK_OFFQ_POOL_BITS) - 1);

		if (id == WORK_OFFQ_POOL_NONE)
			fprintf(dump, "D %s %x O b%d d%d none\n", name, lo4,
				(d >> WORK_OFFQ_FLAG_SHIFT) & 1,
				(d >> WORK_OFFQ_DISABLE_SHIFT) & 1);
		else
			fprintf(dump, "D %s %x O b%d d%d id%llu\n", name,
				lo4,
				(d >> WORK_OFFQ_FLAG_SHIFT) & 1,
				(d >> WORK_OFFQ_DISABLE_SHIFT) & 1,
				(unsigned long long)id);
	}
}

static void dump_state(void)
{
	for (int i = 0; i < n_works; i++)
		dump_work_word(harness_work_names[i],
			       (u64)READ_ONCE(*work_data_bits(&harness_works[i])));
	for (int p = 0; p < NR_CPUS_MODEL; p++) {
		fprintf(dump, "Q %d", p);
		struct work_struct *w;
		list_for_each_entry(w, &harness_pools[p].worklist, entry)
			fprintf(dump, " %s", work_sym((u64)w));
		fputc('\n', dump);
	}
	for (int p = 0; p < NR_CPUS_MODEL; p++)
		fprintf(dump, "P %d %d %d %d %d %d\n", p,
			harness_pwqs[p].nr_in_flight[0],
			harness_pwqs[p].nr_active, harness_pwqs[p].refcnt,
			harness_pwqs[p].work_color,
			harness_pwqs[p].flush_color);
	for (int p = 0; p < NR_CPUS_MODEL; p++)
		fprintf(dump, "S %d %d %d %d %x\n", p,
			harness_pools[p].nr_idle,
			harness_pools[p].nr_running,
			(harness_workers[p].flags & WORKER_IDLE) ? 1 : 0,
			harness_workers[p].flags);
	for (int cpu = 0; cpu < NR_CPUS_MODEL; cpu++) {
		fprintf(dump, "R %d", cpu);
		/* read-only walk (the dump must not drain the chain) */
		struct llist_node *n =
			READ_ONCE(vfree_deferred[cpu].list.first);
		while (n) {
			fprintf(dump, " %s", area_sym((u64)n));
			n = READ_ONCE(n->next);
		}
		fputc('\n', dump);
	}
	fprintf(dump, "B %llu %llu %llu\n",
		(unsigned long long)harness_freed_areas,
		(unsigned long long)harness_freed_pages,
		(unsigned long long)harness_nonexistent_warn);
}

int main(int argc, char **argv)
{
	if (argc != 3) {
		fprintf(stderr, "usage: %s scenarios.txt dump.txt\n", argv[0]);
		return 2;
	}
	FILE *sc = fopen(argv[1], "r");
	if (!sc) {
		fprintf(stderr, "FATAL: open %s\n", argv[1]);
		return 2;
	}
	dump = fopen(argv[2], "w");
	if (!dump) {
		fprintf(stderr, "FATAL: open %s\n", argv[2]);
		return 2;
	}
	boot_workqueues();

	char line[256];
	while (fgets(line, sizeof line, sc)) {
		if (line[0] == '#' || line[0] == '\n')
			continue;
		char op;
		char a1[64], a2[64];
		int na = sscanf(line, "%c %63s %63s", &op, a1, a2);
		(void)na;
		if (op == 'S') {
			/* scenario boundary: FULL model reset (the
			 * mirror creates a fresh substrate per
			 * scenario; both dumps are scenario-order
			 * deterministic) */
			harness_reset();
			continue;
		}
		if (op == 'M') { /* declare a work */
			int idx = n_works++;
			if (idx >= MAX_WORKS) {
				fprintf(stderr, "FATAL: work table\n");
				return 1;
			}
			harness_work_names[idx] = strdup(a1);
			if (!strcmp(a1, "RE"))
				INIT_WORK(&harness_works[idx],
					  exec_requeue);
			else
				INIT_WORK(&harness_works[idx],
					  exec_plain);
			continue;
		}
		if (op == 'A') { /* declare an area */
			char nm[64];
			unsigned long long pg;
			sscanf(line, "A %63s %llu", nm, &pg);
			int idx = n_areas++;
			if (idx >= MAX_AREAS) {
				fprintf(stderr, "FATAL: area table\n");
				return 1;
			}
			harness_area_names[idx] = strdup(nm);
			harness_area_pages[idx] = pg;
			harness_area_live[idx] = true;
			fprintf(dump, "O A %s %llu 1\n", nm, pg);
			dump_state();
			continue;
		}
		if (op == 'X') {
			harness_cpu = atoi(a1);
			fprintf(dump, "O X %d -\n", harness_cpu);
			dump_state();
			continue;
		}
		switch (op) {
		case 'Q': {
			struct work_struct *w = resolve_work(a1);

			if (!w) {
				fprintf(stderr, "FATAL: unknown work %s\n",
					a1);
				return 1;
			}
			bool r = queue_work(system_percpu_wq, w);
			fprintf(dump, "O Q %s %d\n", a1, r);
			break;
		}
		case 'N': { /* a named buffer NOT in the area table */
			unsigned long long *buf =
				(unsigned long long *)calloc(8,
							     sizeof(unsigned long long));

			if (n_raw >= MAX_AREAS) {
				fprintf(stderr, "FATAL: raw table\n");
				return 1;
			}
			harness_raw_names[n_raw] = strdup(a1);
			harness_raw_bufs[n_raw] = buf;
			n_raw++;
			fprintf(dump, "O N %s 1\n", a1);
			dump_state();
			continue;
		}
		case 'V': {
			int ai = -1;
			int ri = -1;
			for (int i = 0; i < n_areas; i++)
				if (!strcmp(harness_area_names[i], a1))
					ai = i;
			if (ai < 0)
				for (int i = 0; i < n_raw; i++)
					if (!strcmp(harness_raw_names[i], a1))
						ri = i;
			if (ai < 0 && ri < 0) {
				fprintf(stderr, "FATAL: unknown area %s\n", a1);
				return 1;
			}
			unsigned long long addr =
				ri >= 0 ? (u64)harness_raw_bufs[ri] :
					  (u64)harness_area_bufs[ai];
			/* vfree_atomic of a RE-registered (freed)
			 * area: re-register so the chain legs still
			 * alias a live buffer (the pin's contract:
			 * the addr is live until THIS vfree). A raw
			 * buffer is never re-registered (the
			 * nonexistent-WARN leg re-fires). */
			if (ri < 0 && !harness_area_live[ai]) {
				harness_area_live[ai] = true;
				harness_area_pages[ai] =
					harness_area_pages[ai] ? harness_area_pages[ai] : 1;
			}
			/* vfree_atomic is void; the mirror returns
			 * llist_add's first-add bool — witness it as
			 * "chain was empty" right before the call
			 * (single-threaded: the current cpu's chain
			 * is exactly p->list). */
			bool first_add =
				!READ_ONCE(vfree_deferred[harness_cpu].list.first);
			vfree_atomic((void *)addr);
			fprintf(dump, "O V %s %d\n", a1, first_add);
			break;
		}
		case 'W': {
			int r = harness_worker_run(atoi(a1));
			fprintf(dump, "O W %d %d\n", atoi(a1), r);
			break;
		}
		case 'C': {
			struct work_struct *w = resolve_work(a1);

			if (!w) {
				fprintf(stderr, "FATAL: unknown work %s\n", a1);
				return 1;
			}
			bool r = cancel_work_sync(w);
			fprintf(dump, "O C %s %d\n", a1, r);
			break;
		}
		case 'F': {
			struct work_struct *w = resolve_work(a1);

			if (!w) {
				fprintf(stderr, "FATAL: unknown work %s\n", a1);
				return 1;
			}
			bool r = flush_work(w);
			fprintf(dump, "O F %s %d\n", a1, r);
			break;
		}
		case 'D': {
			struct work_struct *w = resolve_work(a1);

			if (!w) {
				fprintf(stderr, "FATAL: unknown work %s\n", a1);
				return 1;
			}
			bool r = disable_work(w);
			fprintf(dump, "O D %s %d\n", a1, r);
			break;
		}
		case 'E': {
			struct work_struct *w = resolve_work(a1);

			if (!w) {
				fprintf(stderr, "FATAL: unknown work %s\n", a1);
				return 1;
			}
			bool r = enable_work(w);
			fprintf(dump, "O E %s %d\n", a1, r);
			break;
		}
		case 'R': { /* re-arm the re-queue func */
			harness_requeue_armed = 1;
			fprintf(dump, "O R 1\n");
			dump_state();
			continue;
		}
		default:
			fprintf(stderr, "FATAL: op %c\n", op);
			return 1;
		}
		dump_state();
	}
	fclose(dump);
	fclose(sc);
	return 0;
}
