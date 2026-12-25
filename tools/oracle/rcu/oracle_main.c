// SPDX-License-Identifier: GPL-2.0-only
/*
 * M-B.21c + M-B.26 RCU oracle harness — the environment model that
 * lets the FROZEN baseline fragments (generate_oracle.py, out/frag_*.h)
 * compile and run on the host, driven by the shared corpora
 * (out/corpus.txt enqueue slice + out/corpus-gp.txt grace slice).
 *
 * The determinism model here is SIMPLE (unlike the spinlock oracle's
 * rendezvous): the corpus is a CONCRETE op script, the system is
 * single-threaded, so every state dump is byte-exact by construction.
 * The Rust side (rust/kernel/rcu/tests/oracle_dump.rs) replays the
 * identical script through the mirror; run.sh diffs the dumps (x8
 * repeats).
 *
 * ENVIRONMENT MODEL (each entry cites the baseline it models):
 *  - READ_ONCE/WRITE_ONCE: the ACCESS_PRIVATE volatile pattern (the
 *    spinlock-oracle model).
 *  - smp_mb: __atomic_thread_fence(SEQ_CST) (barrier.h).
 *  - local_irq_save/restore + irqs_disabled_flags: the caller's irq
 *    state arrives via g_caller_irqs per op (tree.c:3181's
 *    `local_irq_save(flags)` capture; the frozen call_rcu_core's
 *    :3072 `irqs_disabled_flags(flags)` gate reads it back).
 *  - this_cpu_ptr(&rcu_data)/this_cpu_read/this_cpu_write: a SINGLE
 *    ACTIVE `struct rcu_data rcu_data` plus the four CPUs' canonical
 *    storage g_rcu_cpus[NUM_CPUS] (the frozen fragments address
 *    per-cpu state by member PATH through the per-cpu macros, which
 *    bind against one object named rcu_data): the acting cpu is
 *    swapped in with activate_cpu() and written back with
 *    sync_back() (set per op: E/T/A/C/M/N/X/G act as cpu 0 — G/C are
 *    the GP-kthread model, which runs on cpu 0, the frozen
 *    rcu_gp_init `this_cpu_ptr(&rcu_data)` QS-report leg — Q
 *    activates its cpu; every dump runs with cpu 0 active and
 *    synced, and only the ACTIVE object's cblist is ever
 *    dereferenced).
 *  - struct rcu_data: the fields the frozen enqueue + GP-MACHINERY
 *    fragments name (tree.h: gp_seq, gp_seq_needed, cpu_no_qs
 *    (union rcu_noqs, tree.h:152-157), core_needs_qs, beenonline,
 *    gpwrap, gpwrap_count, mynode, grpmask, ticks_this_gp, cblist,
 *    qlen_last_fqs_check, n_cbs_invoked omitted, n_force_qs_snap,
 *    blimit, cpu (rcu_report_qs_rdp's WARN identity), rcu_iw_gp_seq
 *    (rcu_gpnum_ovf), last_sched_clock (the !PROVE_RCU dead write),
 *    softirq_snap/last_fqs_resched (zero_cpu_stall_ticks),
 *    rcu_urgent_qs/rcu_need_heavy_qs/rcu_forced_tick
 *    (rcu_disable_urgency_upon_qs); the watching-snap fields
 *    (watching_snap tree.h:221, rcu_iw_pending/rcu_iw, snap_record,
 *    cbovld/cbovldnext, ffmask, fqslock) are the G-4a FQS set).
 *  - struct rcu_node: the fields the frozen fragments name (tree.h
 *    order); the tree is the SINGLE-NODE geometry (4 possible CPUs
 *    under FANOUT 64 -> rcu_num_lvls 1, rcu_num_nodes 1 — the
 *    rcu_init_geometry outcome, design rcu-grace-slice.md §5); the
 *    boost/exp/nocb fields are the config-reduced dead set (omitted
 *    with the same env-struct precedent as before).
 *  - struct rcu_state: node[1] + level[2] + the GP bookkeeping the
 *    frozen fragments write (gp_seq, gp_flags, gp_state, the polled-
 *    API trio, expedited_sequence, the jiffies_* stall fields, n_force_qs,
 *    gp_start/end/activity/req_activity, srs_* the synchronize_rcu-
 *    normal pool — EMPTY forever (no sr users at this phase): the
 *    FROZEN rcu_sr_normal_gp_init/cleanup take their first early
 *    returns; gp_kthread is NULL — the payload has no kthreads, so
 *    rcu_gp_kthread_wake's real body no-ops and gp_wake_seq stays 0
 *    (the P record asserts it).
 *  - rcu_scheduler_active = RCU_SCHEDULER_INACTIVE (0) — the phase
 *    premise of the __call_rcu_common early-boot branch WARNs.
 *  - rcu_is_watching(): G-4b — the ACTING cpu's ct env counter
 *    (below) bit 0, NOT a constant; the __call_rcu_common
 *    early-boot branch's !watching WARN stays inert corpus-wide
 *    because legacy scenarios never run D (ct stays 1) and GP
 *    scenarios boot an ENABLED cblist (the branch is never entered).
 *  - G-4c tick/stall env: rcu_is_cpu_rrupt_from_idle=false (kernel
 *    acting context; `user` comes from the S op), the task stub's
 *    rcu_tasks_holdout=false (the RCU-tasks flavor never starts a GP
 *    here — separate subsystem, obligation tracked),
 *    rcu_kick_kthreads/rcu_cpu_stall_ftrace_dump/csd env all false,
 *    rcu_stall_is_suppressed=false (sysctls 0); jiffies 0 keeps
 *    check_cpu_stall's witness inert (print_cpu_stall/
 *    print_other_cpu_stall are the g_stall_print fail-loud legs);
 *    set_need_resched_current stays the g_dqs seam — every G-4c
 *    call site (flavor first branch, urgent leg) is env-unreachable.
 *  - cpu_is_offline: false; smp_processor_id: g_this_cpu.
 *  - rcu_async_should_hurry/enable_rcu_lazy: the FROZEN !RCU_LAZY
 *    definitions.
 *  - jiffies: a CONSTANT 0 — the stall recorders (CONFIG_RCU_STALL_
 *    COMMON=y) run their real bookkeeping but no stall can age;
 *    rcu_jiffies_till_stall_check: an env constant (value never
 *    reaches a dump).
 *  - THE GP-KTHREAD / SOFTIRQ / SCHEDULER SEAM (design
 *    rcu-grace-slice.md §4): the corpus ops ARE the environment
 *    events — G is the kthread's reqwait wake calling the FROZEN
 *    rcu_gp_init; C is the fqs-loop exit (the FROZEN
 *    rcu_gp_fqs_check_wake plus its completion clauses); F is one
 *    fqs_loop WAKE + the FROZEN rcu_gp_fqs/force_qs_rnp scan (the
 *    swait timeout is the scripted op; gp_state <- RCU_GP_DOING_FQS
 *    and the loop-local first_gp_fqs are modeled at the op, design
 *    §7 G-4a); D <cpu> <val> scripts the context_tracking
 *    rcu-watching counter (env encoding: bit 0 = watching);
 *    rcu_force_quiescent_state is now the FROZEN body (the kick
 *    seam retired — its gp_flags write is the P's bit 0x2); Q <cpu> is
 *    the tick-determined ("outside a read-side crit sect" — the
 *    scheduler's determination, the op's meaning) + FROZEN rcu_qs and
 *    the FROZEN rcu_core leg rcu_check_quiescent_state. The
 *    rcu_do_batch invoke leg is the slub-init oracle's (M-B.25);
 *    DONE segments are observed, never invoked, here.
 *  - Fail-loud seam counters (BAD at exit unless stated): g_resched
 *    (resched_cpu, the force_qs_rnp rsmask leg — unreachable with
 *    tick_nohz_full_cpu=false, cbovld=false and jiffies 0),
 *    g_irq_work (irq_work_queue_on, the recheck iw leg — ffmask is
 *    never set),
 *    g_nocb,
 *    g_poll_new (start_poll_synchronize_rcu — the
 *    sr-pool-exhaustion leg, unreachable with an empty pool),
 *    g_sr_complete/g_sr_put/g_queue_work (the sr-normal completion
 *    machinery — unreachable with srs_wait_tail NULL), g_exp_report
 *    (rcu_report_exp_rdp — cpu_no_qs.b.exp is never set),
 *    g_dump_blkd (tree_stall diagnostics, unreachable with an empty
 *    blkd_tasks), gp_wake_seq stays 0 (P column).
 *  - WARN_ON_ONCE: per-callsite counted ONCE (the WARN count is
 *    dumped); debug_rcu_head_queue is the FROZEN !DEBUG_OBJECTS
 *    variant; pr_* / kasan / tracepoints / lockdep / ASSERT_EXCLUSIVE_
 *    WRITER: no-ops (observation hooks / diagnostics).
 *  - ULONG_CMP_LT/GE: the wrapping signed-difference semantics
 *    (minmax.h).
 *  - qhimark/seq_gpwrap_lag/rcu_gp_slow_suppress: the tree.c static
 *    defaults (the module-param write paths never exercised);
 *    PER_RCU_NODE_PERIOD (tree.c:213), RCU_GP_FLAG_* + RCU_GP_*
 *    (tree.h:445-458), SR_NORMAL_GP_WAIT_HEAD_MAX/SR_MAX_USERS_
 *    WAKE_FROM_GP (tree.h:339-340) frozen as env constants with
 *    citations.
 *  - CPU hotplug: qsmaskinitnext is the boot-online set (the
 *    rcu_cpu_notify CPU_STARTING effect, applied in reset_scenario_gp
 *    ONLY; the legacy corpus keeps the static-zero pre-rcu_init
 *    premise of the enqueue slice).
 *  - Blocked readers (CONFIG_PREEMPT_RCU=y machinery, LIVE from
 *    M-B.32, docs/design/rcu-reader-block.md): blkd_tasks is the
 *    real queue — rcu_note_context_switch (the c op) enqueues the
 *    swapped-in current via the FROZEN rcu_preempt_ctxt_queue
 *    decision table, rcu_read_unlock_special +
 *    rcu_preempt_deferred_qs_irqrestore +
 *    rcu_report_unblock_qs_rnp dequeue and may report the QS
 *    through the frozen report_rsp/report_rnp; force_qs_rnp's
 *    blocked-readers leg calls the FROZEN !RCU_BOOST
 *    rcu_initiate_boost stub. The FROZEN
 *    rcu_preempt_has_tasks/blocked_readers_cgp/check_blocked_tasks
 *    keep running real code over the (now possibly non-empty) list.
 *  - M-B.31 (the task row, docs/design/task-rcu-state.md): the
 *    corpus-task grammar adds the per-task reader state — the
 *    task_struct sched.h:951-954 field block over a 4-task pool
 *    (slot 0 IS the old single acting task — the legacy grammars
 *    never move current), ops v/u (the FROZEN __rcu_read_lock/
 *    __rcu_read_unlock pair), j (switch current), d (frozen
 *    rcu_preempt_depth_set on the swapped-in current), p (script
 *    the union word), B <n> boot; the R roster record + the P
 *    machine record after every op. M-B.32 adds the c op (the FROZEN
 *    rcu_note_context_switch on the swapped-in current, activating
 *    the op's cpu) and retires
 *    the g_special_calls seam (the special/deferred-QS machinery is
 *    frozen fragments now).
 */

#include <stdint.h>
#include <stddef.h>
#include <limits.h> /* INT_MAX (RCU_NEST_PMAX — typechecked in the
	             * compile-out PROVE_LOCKING warns, M-B.31) */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdbool.h>

/* ---- the environment model (citations above) ---- */

typedef long long ll_t; /* printf casts only */
typedef unsigned char u8; /* linux/types.h (the segcblist flags field) */
typedef uint16_t u16; /* linux/types.h (union rcu_noqs) */
typedef uint32_t u32; /* linux/types.h (union rcu_special) */

#ifndef ULONG_MAX /* <limits.h> (included for INT_MAX/RCU_NEST_PMAX)
		   * may already provide it */
#define ULONG_MAX (~0UL)
#endif
#define BITS_PER_LONG 64
#define WRITE_ONCE(x, val)                                                   \
	({ *(volatile __typeof__(x) *)&(x) = (val); })
#define READ_ONCE(x)                                                         \
	({                                                                     \
		const volatile __typeof__(x) *__p = &(x);                      \
		*__p;                                                          \
	})
#define data_race(x) (x)
#define smp_mb() __atomic_thread_fence(__ATOMIC_SEQ_CST)
#define smp_store_release(p, v)                                              \
	do {                                                                   \
		__atomic_store_n((p), (v), __ATOMIC_RELEASE);                  \
	} while (0)
#define likely(x) __builtin_expect(!!(x), 1)
#define unlikely(x) __builtin_expect(!!(x), 0)
#define barrier() __atomic_thread_fence(__ATOMIC_ACQUIRE)
#define typecheck(a, b) 1
#define ULONG_CMP_LT(a, b) ((long)((a) - (b)) < 0)
#define ULONG_CMP_GE(a, b) ((long)((a) - (b)) >= 0)
#define IS_ENABLED(cfg) config_enabled(cfg)
#define config_enabled(cfg) _config_enabled(cfg)
#define _config_enabled(value) __config_enabled(__ARG_PLACEHOLDER_##value)
#define __ARG_PLACEHOLDER_1 0,
#define __config_enabled(arg1_or_junk) ___config_enabled(arg1_or_junk 1, 0)
#define ___config_enabled(__ignored, val, ...) val
#define TPS(x) x
#define container_of(ptr, type, member)                                      \
	((type *)((char *)(ptr)-offsetof(type, member)))
#define __releases(x) /* sparse annotation */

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
#define RCU_NOCB_LOCKDEP_WARN(cond, name)                                    \
	do {                                                                   \
	} while (0)
#define ASSERT_EXCLUSIVE_WRITER(x)                                           \
	do {                                                                   \
		(void)(x);                                                     \
	} while (0)
#define ASSERT_EXCLUSIVE_READ(x)                                             \
	do {                                                                   \
		(void)(x);                                                     \
	} while (0)
/* compiler.h: the SCOPED variant asserts between acquire/release —
 * same observation-only no-op (M-B.32 rcu_preempt_ctxt_queue). */
#define ASSERT_EXCLUSIVE_WRITER_SCOPED(x)                                    \
	do {                                                                   \
		(void)(x);                                                     \
	} while (0)
#define raw_lockdep_assert_held_rcu_node(rnp) ((void)0)
#define rcu_lockdep_assert_cblist_protected(rdp) ((void)0)
#define lockdep_assert_cpus_held() ((void)0)
#define pr_err(...)                                                           \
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
#define trace_rcu_fqs(...) ((void)0)
#define trace_rcu_grace_period_init(...) ((void)0)
#define trace_rcu_quiescent_state_report(...) ((void)0)
#define trace_rcu_this_gp(...) ((void)0)
#define trace_rcu_unlock_preempted_task(...) ((void)0)
#define trace_rcu_preempt_task(...) ((void)0) /* M-B.32 note/ctxt_queue */
#define trace_rcu_utilization(...) ((void)0)
#define trace_rcu_batch_start(...) ((void)0)
#define trace_rcu_batch_end(...) ((void)0)
#define trace_rcu_invoke_callback(...) ((void)0)
/* rcupdate.h:183-187+197 (CONFIG_TASKS_RCU=y in the pin): the
 * RCU-tasks flavor hook over the env task field — rcu_tasks_holdout
 * is never set (no tasks-RCU GP ever starts in this harness: a
 * separate flavor, tracked obligation), so the store leg is
 * unreachable and the hook records nothing. */
#define rcu_tasks_qs(t, preempt)                                           \
	do {                                                                 \
		if (!(preempt) && READ_ONCE((t)->rcu_tasks_holdout))         \
			WRITE_ONCE((t)->rcu_tasks_holdout, false);           \
	} while (0)

typedef struct { int counter; } atomic_t;
#define ATOMIC_INIT(v) { .counter = (v) }
#define atomic_xchg(a, v) (({ int __o = (a)->counter; (a)->counter = (v); __o; }))
#define atomic_inc_return(a) (++(a)->counter)
#define atomic_read(a) ((a)->counter)
#define atomic_set(a, v) ((a)->counter = (v))
#define atomic_inc(a) ((void)++(a)->counter)
#define atomic_dec(a) ((void)--(a)->counter)
#define atomic_read_acquire(a) ((a)->counter)
#define atomic_cmpxchg_acquire(a, o, n)                                      \
	({                                                                     \
		int __o = (a)->counter;                                        \
		if (__o == (o))                                                \
			(a)->counter = (n);                                    \
		__o;                                                           \
	})

static inline void jiffies_env_unused(void) {}
/* jiffies: a CONST VARIABLE (not a macro: the frozen recheck writes
 * the member rdp->snap_record.jiffies, and a member named jiffies
 * must not collide with the constant). */
static const unsigned long jiffies = 0UL;
/* jiffies.h wrap-safe comparisons (long-difference form). */
#define time_after(a, b) ((long)(b) - (long)(a) < 0)
#define time_before(a, b) time_after(b, a)
static void pr_info(const char *fmt, ...) { (void)fmt; }
/* tree.c:451 boot 0 (adjust_jiffies_till_sched_qs never runs in the
 * frozen set) — the FQS recheck's age legs are inert at jiffies 0. */
static ulong jiffies_to_sched_qs;
/* tree.c's stall-cputime recorder: rcu_cpu_stall_cputime boots
 * false; the branch still COMPILES in the frozen recheck, so the
 * snap_record fields and the kcpustat/kstat readers exist (their
 * values never reach a dump). */
static bool rcu_cpu_stall_cputime;
struct rcu_snap_record {
	unsigned long cputime_irq;
	unsigned long cputime_softirq;
	unsigned long cputime_system;
	unsigned long nr_hardirqs;
	unsigned long nr_softirqs;
	unsigned long nr_csw;
	unsigned long jiffies;
	unsigned long gp_seq;
};
enum { CPUTIME_IRQ, CPUTIME_SOFTIRQ, CPUTIME_SYSTEM };
static unsigned long kcpustat_field(int which, int cpu)
{
	(void)which; (void)cpu; return 0;
}
static unsigned long kstat_cpu_irqs_sum(int cpu) { (void)cpu; return 0; }
static unsigned long kstat_cpu_softirqs_sum(int cpu) { (void)cpu; return 0; }
static unsigned long nr_context_switches_cpu(int cpu) { (void)cpu; return 0; }
static inline unsigned long rcu_jiffies_till_stall_check(void) { return 21; }
#define kstat_softirqs_cpu(v, c) (0UL)
static inline void schedule_timeout_idle(unsigned long d) { (void)d; }
static inline bool tick_nohz_full_cpu(int cpu) { (void)cpu; return false; }
/* tree.c:842-845's guarded default (the guard itself lives OUTSIDE
 * the frozen recheck fragment). */
#ifndef arch_irq_stat_cpu
#define arch_irq_stat_cpu(cpu) 0
#endif
/* rcu.h/tree.c env locks: the force_quiescent_state funnel. */
#define raw_spin_trylock(l) ({ (void)(l); 1; })
#define raw_spin_unlock(l) ((void)(l))
static inline void tick_dep_clear_cpu(int c, int d) { (void)c; (void)d; }
#define TICK_DEP_BIT_RCU 3 /* the env bit index (the value never
			    * reaches a dump; timer.c's enum) */
#define in_irq() false
#define in_hardirq() false
#define in_nmi() false           /* the acting context is never an NMI
				  * (rcu_read_unlock_special's early-out) */
struct task_struct; /* forward (the real definition is below) */
/* G-4b: the ONLY rcu_do_batch consumer is the R op (a softirq
 * DISPATCH of rcu_core), so in_serving_softirq() is the recorded
 * true phase constant — the rcuc-kthread else-legs are dead here
 * (M-B.27 had this false only because no batch ever ran). */
#define in_serving_softirq() true
#define need_resched() false   /* the acting context never needs */
#define is_idle_task(t) false  /* resched; current is the driver */
#define local_clock() (0ULL)   /* the clock env constant (the time
				* limits in rcu_do_batch are then
				* inert: local_clock >= tlimit
				* fails at 0 vs 3ms) */
#define NSEC_PER_MSEC 1000000ULL
#define NSEC_PER_SEC 1000000000ULL
#define HZ 1000 /* CONFIG_HZ=1000 (npj = 1e6) */
#define clamp(v, lo, hi) ((v) < (lo) ? (lo) : ((v) > (hi) ? (hi) : (v)))
static long rcu_resched_ns = 3 * 1000000L; /* tree.c:442 (3 ms; the
					    * NSEC macro is ULL-suffixed
					    * above — same value) */
static int rcu_divisor = 7;      /* tree.c:438 */
static bool use_softirq = true;  /* !CONFIG_RCU_BOOST boot value */
static bool rcu_scheduler_fully_active = true; /* boot (rcu_init) */
#define RCU_SOFTIRQ 9            /* the softirq vector number */
static int g_si_pending;         /* the raise_softirq bit: env of
				  * invoke_rcu_core (G-4b retired its
				  * fail-loud seam — the bit is
				  * observable in the P record) */
/* G-4b invoke trace: the pool indices + fnids the callbacks logged,
 * drained by the V record each op (cb_a/cb_b append; dump_state
 * emits and resets). */
#define ITRACE 1024
static int g_iv[ITRACE], g_iv_fn[ITRACE], g_iv_n;
#define max(a, b)                                                            \
	({                                                                   \
		__typeof__(a) _a = (a);                                      \
		__typeof__(b) _b = (b);                                      \
		_a > _b ? _a : _b;                                           \
	})
#define __latent_entropy /* codegen annotation (the frozen rcu_core) */
#define raise_softirq(v) do { (void)(v); g_si_pending = 1; } while (0)
/* softirq.h: the _irqoff variant is the same raise with the caller
 * already at irqs-off (M-B.32: rcu_read_unlock_special's inert leg). */
#define raise_softirq_irqoff(v) raise_softirq(v)
#define cpu_online(c) (true)     /* the acting cpu is always online */
#define smp_load_acquire(p) (*(p)) /* the env acquire load (single
				    * threaded: the value is the
				    * observable, not the ordering) */
#define guard(_x) env_guard_##_x /* scoped-cleanup env: the lock
				  * scopes are no-ops here */
static void env_guard_irqsave(void) { }
#define local_bh_enable() ((void)0)
#define local_bh_disable() ((void)0)
#define lockdep_assert_irqs_enabled() ((void)0)
/* !CONFIG_RCU_PROVE_LOCKING: the per-cpu cb list lock legs of
 * rcu_do_batch are plain env locks. */
#define rcu_nocb_lock_irqsave(rdp, flags)                                    \
	do {                                                                 \
		(void)(rdp);                                                 \
		(flags) = 0;                                                 \
	} while (0)
#define rcu_nocb_unlock_irqrestore(rdp, flags)                               \
	do {                                                                 \
		(void)(rdp);                                                 \
		(void)(flags);                                               \
	} while (0)
static void tick_dep_set_task(struct task_struct *t, int dep)
{
	(void)t; (void)dep;
}
static void tick_dep_clear_task(struct task_struct *t, int dep)
{
	(void)t; (void)dep;
}
static int rcu_callback_map;   /* !PROVE_LOCKING map object */
#define rcu_lock_acquire(m) ((void)(m))
#define rcu_lock_release(m) ((void)(m))
#define preempt_count() (0)    /* env preemption count: 0 = kernel,
				* preemptible (the IS_ENABLED model
				* below selects the deferred-QS leg's
				* outcome; see the header note) */
#define PREEMPT_MASK 0xff
/* G-4c flavor-hook masks (linux/sched.h values; preempt_count()==0
 * makes both masks inert, they only need to exist to compile the
 * frozen rcu_flavor_sched_clock_irq). */
#define SOFTIRQ_MASK 0xff00
/* rcu_is_cpu_rrupt_from_idle (tree.h): the acting-context env. The
 * harness's tick op carries `user` explicitly; the acting task is a
 * kernel thread context, never the idle loop (design §5). */
static inline bool rcu_is_cpu_rrupt_from_idle(void) { return false; }
static int rcu_pending(int user); /* frozen below (tree.c forward) */
/* M-B.31: the PINNED rcu_preempt_depth() (rcupdate.h:100 — the
 * PREEMPT_RCU=y definition, a frag below this point) replaces the
 * old env-0 stub: the macros expand at USE time (current is the
 * pool pointer defined later; every caller is a fragment included
 * after it). Legacy/gp grammars never write ->rcu_read_lock_nesting
 * (the v/u ops are corpus-task only), so there it still reads 0 —
 * the corpora byte identity is the gate. */
#include "frag_rcu_preempt_depth_macro.h"
#define WARN_ON(cond)                                                        \
	do {                                                                 \
		if (cond) {                                                  \
			fprintf(stderr, "BAD: WARN_ON fired\n");             \
			exit(3);                                             \
		}                                                            \
	} while (0)
/* G-4c compile stubs for the frozen stall witness: WARN_ONCE shares
 * the WARN_ON_ONCE one-shot counting (all call sites are in the
 * UNREACHABLE stall branch under jiffies == 0 — the fail-loud
 * g_stall_print seam witnesses any sighting of the printers). */
#define WARN_ONCE(c, ...) ((void)WARN_ON_ONCE(c))
#define cmpxchg(p, o, n)                                                   \
	({                                                                 \
		__typeof__(*(p)) __r = *(p);                               \
		if (__r == (o))                                            \
			*(p) = (n);                                        \
		__r;                                                       \
	})
static inline int wake_up_process(struct task_struct *t)
{
	(void)t;
	return 0;
}
#define DUMP_ALL 0
static inline void rcu_ftrace_dump(int order) { (void)order; }
static inline bool kvm_check_and_clear_guest_paused(void) { return false; }
static bool csd_lock_suppress_rcu_stall; /* lib/llist.c env: no CSD */
static inline bool csd_lock_is_stuck(void) { return false; }
#define RCU_STALL_NOTIFY_NORM 0
#define rcu_stall_notifier_call_chain(v, d) ((void)0)
static bool rcu_cpu_stall_ftrace_dump;  /* sysctl env: 0 */
static bool rcu_kick_kthreads;          /* tree_stall.h env: 0 */
static ulong rcu_stall_count;           /* CONFIG_SYSFS counter */
#define raw_cpu_inc(x) ((x)++)   /* the tick bookkeeping (single
	* "cpu": activation already picks the rdp) */
static int nohz_full_patience_delay_jiffies; /* sysctl env 0 (the
	* frozen rcu_pending patience leg; nohz-full is config-off) */
static inline bool rcu_nohz_full_cpu(void) { /* kernel/sched/tick-*
	* env: NO_HZ_FULL unset — same premise as tick_nohz_full_cpu */
	return false;
}
static bool rcu_stall_is_suppressed(void) /* tree_stall.h: the sysctl
	* env (rcu_cpu_stall_suppress & co all 0 in this config) */
{
	return false;
}
/* G-4c rcu_pending legs: NOCB deferred wakeup (rcu_rdp_is_offloaded
 * ≡ false makes the real body false; the query must NOT hit the g_nocb
 * fail-loud witness — it runs on EVERY tick) and the nohz-full
 * patience knob (tick_nohz_full_cpu ≡ false already short-circuits;
 * the constant just needs to exist for the frozen expression). */
#define RCU_NOCB_WAKE 1
struct rcu_data; /* file-scope tag for the stub below */
static inline bool rcu_nocb_need_deferred_wakeup(struct rcu_data *rdp,
						 int limit)
{
	(void)rdp;
	(void)limit;
	return false;
}
#define lockdep_assert_irqs_disabled() ((void)0)
#define smp_rmb() ((void)0)
#define RCU_STALL_RAT_DELAY (3 * HZ) /* tree_stall.h (the ratelimit
	* delay; unreachable: the stall branch needs aged jiffies) */
#define preempt_disable() ((void)0)
#define preempt_enable() ((void)0)
#define noinline /* linux/compiler.h model (attributes are
		  * codegen hints, observationally inert here) */
#define noinline_for_stack /* ditto */
#define notrace /* ditto (the frozen deferred-QS pair) */
#define __maybe_unused __attribute__((unused))
#define RCU_CBLIST_INITIALIZER(n) { .head = NULL, .tail = &n.head }
	/* include/linux/rcu_segcblist.h:27 verbatim (outside the
	 * whole-file freeze's struct-function range) */
#define rcu_read_lock() ((void)0) /* the env flavor (the frozen
				   * fragments here never sleep in
				   * a read-side crit sect) */
#define rcu_read_unlock() ((void)0)
static void rcu_strict_gp_boundary(void *unused) { (void)unused; }
#define on_each_cpu(f, i, w)                                               \
	do {                                                               \
		(void)(f);                                                 \
		(void)(i);                                                 \
		(void)(w);                                                 \
	} while (0) /* the !CONFIG_RCU_STRICT_GRACE_PERIOD call is
		      * dead code, but it must parse */
#define cond_resched_tasks_rcu_qs() ((void)0)
static inline void swake_up_one(void *w) { (void)w; }

#define BIT(n) (1UL << (n))
#define ARRAY_SIZE(a) (sizeof(a) / sizeof((a)[0]))
#define BUILD_BUG_ON(c)                                                      \
	do {                                                                   \
		struct __bbc {                                                 \
			int x[(c) ? -1 : 1];                                   \
		};                                                             \
		(void)sizeof(struct __bbc);                                    \
	} while (0)
#define raw_spin_lock_rcu_node(rnp)                                          \
	do {                                                                   \
		(void)(rnp);                                                   \
	} while (0)
#define raw_spin_unlock_rcu_node(rnp)                                        \
	do {                                                                   \
		(void)(rnp);                                                   \
	} while (0)
#define raw_spin_lock_irq_rcu_node(rnp)                                      \
	do {                                                                   \
		(void)(rnp);                                                   \
	} while (0)
#define raw_spin_unlock_irq_rcu_node(rnp)                                    \
	do {                                                                   \
		(void)(rnp);                                                   \
	} while (0)
#define raw_spin_trylock_rcu_node(rnp)                                       \
	({                                                                     \
		(void)(rnp);                                                   \
		1;                                                             \
	})
#define raw_spin_lock_irqsave_rcu_node(rnp, flags)                           \
	do {                                                                   \
		(void)(rnp);                                                   \
		(flags) = 0;                                                   \
	} while (0)
#define raw_spin_unlock_irqrestore_rcu_node(rnp, flags)                      \
	do {                                                                   \
		(void)(rnp);                                                   \
		(void)(flags);                                                 \
	} while (0)
#define arch_spin_lock(l)                                                    \
	do {                                                                   \
		(void)(l);                                                     \
	} while (0)
#define arch_spin_unlock(l)                                                  \
	do {                                                                   \
		(void)(l);                                                     \
	} while (0)

/* the list/llist primitives (env layout types — the pin's list.h) */
struct list_head { struct list_head *next, *prev; };
static inline void INIT_LIST_HEAD(struct list_head *h) { h->next = h; h->prev = h; }
static inline int list_empty(const struct list_head *h) { return h->next == h; }
/* list.h (M-B.32): the blocked-readers queue ops — real code over
 * the live blkd_tasks list (was the static-empty list). */
static inline void __list_add(struct list_head *newp,
			      struct list_head *prev, struct list_head *next)
{
	next->prev = newp;
	newp->next = next;
	newp->prev = prev;
	prev->next = newp;
}
static inline void list_add(struct list_head *newp, struct list_head *head)
{
	__list_add(newp, head, head->next);
}
static inline void list_add_tail(struct list_head *newp, struct list_head *head)
{
	__list_add(newp, head->prev, head);
}
static inline void list_del_init(struct list_head *entry)
{
	entry->next->prev = entry->prev;
	entry->prev->next = entry->next;
	INIT_LIST_HEAD(entry);
}
struct llist_node { struct llist_node *next; };
struct llist_head { struct llist_node *first; };
#define llist_add(newp, head)                                                \
	({                                                                     \
		(newp)->next = (head)->first;                                  \
		(head)->first = (newp);                                        \
		true;                                                          \
	})
#define llist_for_each_safe(pos, n, node)                                    \
	for ((pos) = (node); (pos) && ((n) = (pos)->next, true); (pos) = (n))
struct swait_queue_head { int unused; };
struct work_struct { int unused; };
struct irq_work { int unused; };
struct workqueue_struct;
#define sync_wq ((struct workqueue_struct *)0)
/* include/linux/sched.h:790-798 (union rcu_special — the env copy,
 * field-for-field; only b.need_qs is ever touched: rcu_qs()'s
 * WRITE_ONCE false) */
union rcu_special {
	struct {
		u8 blocked;
		u8 need_qs;
		u8 exp_hint; /* Hint for performance. */
		u8 need_mb; /* Readers need smp_mb(). */
	} b; /* Bits. */
	u32 s; /* Set of bits. */
};
struct task_struct {
	struct list_head rcu_node_entry; /* tree.h task member */
	int pid;
	int rcu_read_lock_nesting;	/* sched.h:951 (M-B.31) */
	union rcu_special rcu_read_unlock_special; /* sched.h:952 */
	struct rcu_node *rcu_blocked_node; /* sched.h:954 (M-B.31):
					    * set only by the
					    * block-inside-read-side
					    * path (G-2) — carried
					    * NULL at this phase */
	bool rcu_tasks_holdout;          /* RCU-tasks flavor env
					  * (rcupdate.h): never held
					  * out — no tasks-RCU GP
					  * ever starts here (separate
					  * flavor, obligation
					  * tracked) */
};
/* M-B.31 (task row): the pool model — the `j <id>` op switches the
 * ACTING context, so the reader pair's per-task state is what the
 * corpus observes. LEGACY IDENTITY: slot 0 is the old single
 * g_current_task (statically the initial current; the legacy
 * grammars never boot the pool and never move current, and their
 * fields persist across scenarios exactly as g_current_task's did —
 * the 8724/1386/740 byte identity is the gate). */
#define NUM_TASKS 4
static struct task_struct g_task_pool[NUM_TASKS];
static struct task_struct *g_cur_task = &g_task_pool[0];
#define current (g_cur_task)
static int g_nr_tasks; /* the task-grammar `B <n>` boot size (0
			* pre-boot: the roster prints nothing) */
/* rcu_note_voluntary_context_switch (include/linux/rcupdate.h:204,
 * CONFIG_TASKS_RCU=y): the classic_qs macro VERBATIM (rcupdate.h:
 * 183-190 with preempt=false). Under this env rcu_tasks_holdout is
 * NEVER set (only the RCU-tasks flavor sets it — a separate
 * subsystem, out of this slice; recorded obligation), so the macro
 * reads-and-skips on every call. */
#define rcu_note_voluntary_context_switch(t)                             \
	do {                                                             \
		if (READ_ONCE((t)->rcu_tasks_holdout))                   \
			WRITE_ONCE((t)->rcu_tasks_holdout, false);       \
	} while (0)
static unsigned long find_next_bit_env(const unsigned long *addr,
				       unsigned long size,
				       unsigned long offset)
{
	for (unsigned long i = offset; i < size; i++)
		if (*addr & (1UL << i))
			return i;
	return size;
}

/* ---- the frozen fragments (generate_oracle.py) — first the layout
 * types (the environment structs below name them) ---- */

/* ---- M-B.30 (G-4d(i)) xarray-under-test env (the blocks are the
 * tools/oracle/xarray/oracle_main.c model, section-for-section, minus
 * what this harness already carries (list_head, preempt, the raw-spin
 * macros); the gfp layout/arith, the single-word bitops, the no-op
 * spinlock/RCU-read maps and the slab-cache model globals the frozen
 * xarray fragments compile against ---- */

#define __rcu
typedef unsigned int gfp_t; /* gfp_types.h (the plain-unsigned model) */
typedef unsigned long u64;  /* the xarray-harness types block (the
                             * kernel's long on the 64-bit host) */
#ifndef __always_inline
#define __always_inline inline
#endif
#define __weak
#define __percpu
#define __must_hold(x)
#define __stringify_1(x) #x
typedef unsigned int uint;
#define smp_wmb() __atomic_thread_fence(__ATOMIC_RELEASE)
#define min(a, b) ((a) < (b) ? (a) : (b))
#define min_t(type, a, b) ((type)min((type)(a), (type)(b)))
#define max_t(type, a, b) ((type)max((type)(a), (type)(b)))
#define __kernel
#define __force
#define __bitwise
#define __user
#define __must_check
#define __aligned(x)
#define MAX_ERRNO 4095 /* include/linux/err.h (xa_is_err/xa_err) */
#include <errno.h> /* the host ENOMEM/EBUSY/EEXIST/ERANGE == the kernel's */
#define EXPORT_SYMBOL(x)
#define EXPORT_SYMBOL_GPL(x)
#define EXPORT_SYMBOL_NS_GPL(x, y)
#ifndef BITS_TO_LONGS
#define BITS_TO_LONGS(n) (((n) + BITS_PER_LONG - 1) / BITS_PER_LONG)
#endif
#define might_alloc(gfp)                                                     \
	do {                                                                   \
		(void)(gfp);                                                   \
	} while (0)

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

/* the single-word bitops (XA_MARK_LONGS == 1, asserted in
 * xa_env_asserts) */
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
static inline unsigned long xa_find_next_bit(const unsigned long *w,
					     unsigned long nbits,
					     unsigned long offset)
{
	/* single-word model (XARRAY mark longs == 1 — asserted) */
	for (; offset < nbits; offset++)
		if ((*w >> offset) & 1UL)
			return offset;
	return nbits;
}
#define find_next_bit xa_find_next_bit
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

/* the slab-cache model globals (declared early; the pool needs
 * struct xa_node, so the pool array + alloc bodies come after the
 * xarray.h fragment) */
struct kmem_cache { int s; };
static struct kmem_cache g_xa_cachep;
#define radix_tree_node_cachep (&g_xa_cachep)
struct list_lru; /* forward (xas->xa_lru; the model ignores it) */

#include "frag_callback_head.h"
#include "frag_rcu_gp_seq.h"
#include "frag_seq_consts.h"
#include "frag_get_state_consts.h"
#include "frag_seq_gp.h"
#include "frag_rcu_seq_ctr.h"
#include "frag_rcu_seq_state.h"
#include "frag_rcu_seq_current.h"
#include "frag_rcu_seq_done_exact.h"
#include "frag_debug_rcu_head_queue.h"
#include "frag_rcu_async_should_hurry_off.h"

/* M-B.26: the rcu.h sequence arithmetic (kernel/rcu/rcu.h:103-205) */
#include "frag_seq_start.h"
#include "frag_seq_endval.h"
#include "frag_seq_end.h"
#include "frag_seq_snap.h"
#include "frag_seq_started.h"
#include "frag_seq_completed_gp.h"
#include "frag_seq_new_gp.h"

#include "frag_segcbl_consts.h"
#include "frag_rcu_cblist_struct.h"
#include "frag_segcblist_struct.h"
#include "frag_segcblist_flags.h"

/* ---- the environment model (cont.: the structures the frozen tree.c
 * code names — placed after the layout types they embed) ---- */

static bool g_caller_irqs; /* the op's pre-call irq state */
#define local_irq_save(f)                                                    \
	do {                                                                   \
		(f) = g_caller_irqs;                                           \
	} while (0)
#define local_irq_restore(f)                                                 \
	do {                                                                   \
		(void)(f);                                                     \
	} while (0)
#define local_irq_disable() ((void)0)
#define local_irq_enable() ((void)0)
#define irqs_disabled_flags(f) (!!(f))
#define cpu_is_offline(c) (false)
/* rcu_is_watching() is defined after the g_ct_watching declaration
 * (G-4b made it the acting cpu's ct env read). */
#define enable_rcu_lazy false /* the tree.c:3230 !RCU_LAZY define */

#define DEFAULT_RCU_QHIMARK 10000  /* tree.c:421 */
#define DEFAULT_MAX_RCU_BLIMIT 10000 /* tree.c:419 */
#define DEFAULT_RCU_BLIMIT 10      /* tree.c:417 (!RCU_STRICT) */
#define DEFAULT_RCU_QLOMARK 100    /* tree.c:423 */
static long blimit = DEFAULT_RCU_BLIMIT;  /* tree.c:420 (the boot
					   * rdp->blimit source,
					   * tree.c:4327) */
static long qlowmark = DEFAULT_RCU_QLOMARK; /* tree.c:424 */
static long qhimark = DEFAULT_RCU_QHIMARK; /* tree.c:422 model */
static long qovld_calc; /* 0: the check_cb_ovld early return */
static int gp_preinit_delay; /* tree.c module-param models: the */
static int gp_init_delay;    /* gp_slow() delays stay 0 (never    */
static int gp_cleanup_delay; /* schedule_timeout_idle sees > 0)  */
static unsigned long seq_gpwrap_lag = ULONG_MAX / 4; /* tree.c:777 */
static atomic_t *rcu_gp_slow_suppress; /* tree.c:1339 model */
#define PER_RCU_NODE_PERIOD 3 /* tree.c:213 */

/* tree.h:445-458 (the GP kthread command/state vocabulary) */
#define RCU_GP_FLAG_INIT 0x1
#define RCU_GP_FLAG_FQS 0x2
#define RCU_GP_FLAG_OVLD 0x4
#define RCU_GP_IDLE 0
#define RCU_GP_WAIT_GPS 1
#define RCU_GP_DONE_GPS 2
#define RCU_GP_ONOFF 3
#define RCU_GP_INIT 4
#define RCU_GP_WAIT_FQS 5
#define RCU_GP_DOING_FQS 6
#define RCU_GP_CLEANUP 7
#define RCU_GP_CLEANED 8

/* tree.h:339-345 (the synchronize_rcu-normal pool dimensions) */
#define SR_MAX_USERS_WAKE_FROM_GP 5
#define SR_NORMAL_GP_WAIT_HEAD_MAX 5
struct sr_wait_node {
	atomic_t inuse;
	struct llist_node node;
};

/* union rcu_noqs (tree.h:152-157 — the env copy, field-for-field) */
union rcu_noqs {
	struct {
		u8 norm;
		u8 exp;
	} b; /* Bits. */
	u16 s; /* Set of bits, aggregate OR here. */
};

#define RCU_SCHEDULER_INACTIVE 0
static int rcu_scheduler_active = RCU_SCHEDULER_INACTIVE;

struct task_struct;
/* linux/rtmutex_types.h env layout. CONFIG_RCU_BOOST is unset (the
 * grace config): only the IS_ENABLED(CONFIG_RCU_BOOST) COMPILE-DEAD
 * legs of the frozen rcu_preempt_deferred_qs_irqrestore mention
 * these (the boost half is a separate config — never reachable). */
struct rt_mutex_base { struct task_struct *owner; };
struct rt_mutex { struct rt_mutex_base rtmutex; };
static inline struct task_struct *rt_mutex_owner(struct rt_mutex_base *m)
{ return m->owner; }
static inline void rt_mutex_futex_unlock(struct rt_mutex_base *m) { (void)m; }
/* tree_plugin.h:128-131 — the rcu_preempt_ctxt_queue decision-table
 * flags (the defines sit ABOVE the function, so the fragment does not
 * carry them). */
#define RCU_GP_TASKS	0x8
#define RCU_EXP_TASKS	0x4
#define RCU_GP_BLKD	0x2
#define RCU_EXP_BLKD	0x1

struct rcu_node {
	unsigned long gp_seq;      /* tree.h:46 */
	unsigned long gp_seq_needed; /* :47 */
	unsigned long completedqs; /* :48 */
	unsigned long qsmask;      /* :49-54 */
	unsigned long rcu_gp_init_mask; /* :55 */
	unsigned long qsmaskinit;  /* :56-59 */
	unsigned long qsmaskinitnext; /* :60 */
	unsigned long expmask;     /* :60 — never set (no expedited
				    * GP: the sync_exp_done /
				    * needs_exp / ctxt_queue legs
				    * read it as 0) */
	unsigned long ffmask;      /* :76 (the FQS recheck iw-leg mask;
				    * never set without a forward-progress
				    * CPU — inert here) */
	unsigned long cbovldmask;  /* :73 */
	unsigned long grpmask;     /* :75-76 */
	int grplo;                 /* :77 */
	int grphi;                 /* :78 */
	u8 grpnum;                 /* :79 */
	u8 level;                  /* :80 */
	bool wait_blkd_tasks;      /* :81-84 */
	int fqslock;               /* :128 (the FQS funnel lock; the
				    * env locks always succeed) */
	struct rcu_node *parent;   /* :85 */
	struct list_head blkd_tasks; /* :86-89 — live queue (M-B.32:
				      * blocked readers enqueue real
				      * rcu_node_entry links) */
	struct list_head *gp_tasks;  /* :90-93 — LIVE from M-B.32 on */
	struct list_head *exp_tasks; /* :94-98 — always NULL (no expedited GP) */
	struct list_head *boost_tasks; /* :102-107 — never armed
					* (CONFIG_RCU_BOOST unset): the
					* IS_ENABLED dead legs compile
					* against it */
	struct rt_mutex boost_mtx; /* :110-112 — same compile-only use */
};

static struct rcu_state_env {
	struct rcu_node node[1];   /* tree.h:357 (single-node geometry) */
	struct rcu_node *level[2]; /* :358 */
	int ncpus;                 /* :360 */
	int n_online_cpus;         /* :361 */
	unsigned long gp_seq;      /* :365 (rcu_gp_in_progress, poll) */
	unsigned long gp_max;      /* :366 */
	struct task_struct *gp_kthread; /* :368 — NULL: no kthreads yet */
	short gp_flags;            /* :371 */
	short gp_state;            /* :372 */
	unsigned long gp_wake_time; /* :373 */
	unsigned long gp_wake_seq;  /* :374 — stays 0 (P asserts) */
	struct swait_queue_head gp_wq; /* :369 (the swait the wake
					* targets; no real waiters) */
	unsigned long gp_seq_polled; /* :375 */
	unsigned long gp_seq_polled_snap; /* :376 */
	unsigned long gp_seq_polled_exp_snap; /* :377 */
	unsigned long expedited_sequence; /* :383 — poll_full */
	unsigned long jiffies_force_qs;   /* :391 */
	unsigned long n_force_qs;         /* :395 (call_rcu_core kick) */
	unsigned long gp_start;           /* :396 */
	unsigned long gp_end;             /* :398 */
	unsigned long gp_activity;        /* :399 */
	unsigned long gp_req_activity;    /* :401 */
	unsigned long jiffies_stall;      /* :403 */
	unsigned long jiffies_kick_kthreads; /* :404 (the frozen
	                                      * rcu_stall_kick_kthreads
	                                      * read; rcu_kick_kthreads
	                                      * env-false gates it) */
	int nr_fqs_jiffies_stall;         /* :405 */
	unsigned long jiffies_resched;    /* :409 */
	unsigned long n_force_qs_gpstart; /* :410 */
	bool cbovld;               /* :407 (the FQS scan's overload shuffle) */
	bool cbovldnext;           /* :408 */
	int ofl_lock;                     /* :415 (arch no-op) */
	struct llist_head srs_next;       /* :421 — empty forever */
	struct llist_node *srs_wait_tail; /* :422 */
	struct llist_node *srs_done_tail; /* :423 */
	struct sr_wait_node srs_wait_nodes[SR_NORMAL_GP_WAIT_HEAD_MAX]; /* :424 */
	struct work_struct srs_cleanup_work; /* :425 */
	atomic_t srs_cleanups_pending;       /* :426 */
} rcu_state;

/* The SINGLE-NODE geometry (rcu_init_geometry for 4 possible CPUs —
 * design rcu-grace-slice.md §5). The rcu.h:400-433 walk macros are the
 * env reductions, cited one-for-one. */
static int rcu_num_lvls = 1;
static int rcu_num_nodes = 1;
#define rcu_get_root() (&rcu_state.node[0])
#define rcu_first_leaf_node() (rcu_state.level[rcu_num_lvls - 1])
#define rcu_is_leaf_node(rnp) ((rnp)->level == rcu_num_lvls - 1)
#define rcu_is_last_leaf_node(rnp) (&(rnp)[0] == &rcu_state.node[rcu_num_nodes - 1])
#define rcu_for_each_node_breadth_first(rnp)                                 \
	for ((rnp) = &rcu_state.node[0];                                     \
	     (rnp) < &rcu_state.node[rcu_num_nodes]; (rnp)++)
#define rcu_for_each_leaf_node(rnp)                                          \
	for ((rnp) = rcu_first_leaf_node();                                  \
	     (rnp) < &rcu_state.node[rcu_num_nodes]; (rnp)++)
#define rcu_find_next_bit(rnp, cpu, mask)                                    \
	((rnp)->grplo + find_next_bit_env(&(mask), BITS_PER_LONG, (cpu)))
#define for_each_leaf_node_cpu_mask(rnp, cpu, mask)                          \
	for ((cpu) = rcu_find_next_bit((rnp), 0, (mask));                    \
	     (cpu) <= (rnp)->grphi;                                          \
	     (cpu) = rcu_find_next_bit((rnp), (cpu) + 1 - (rnp)->grplo,      \
				       (mask)))

#define NUM_CPUS 4 /* the harness geometry (design §1) */

struct rcu_data {
	unsigned long gp_seq;      /* tree.h:190 */
	unsigned long gp_seq_needed; /* :191 */
	union rcu_noqs cpu_no_qs;  /* :193 */
	bool core_needs_qs;        /* :194 */
	bool beenonline;           /* :195 */
	bool gpwrap;               /* :196 */
	struct rcu_node *mynode;   /* :199 */
	unsigned long grpmask;     /* :200 */
	struct rcu_segcblist cblist; /* :208 */
	long qlen_last_fqs_check;  /* tree.h:213 */
	unsigned long n_force_qs_snap; /* tree.h:216 */
	long blimit;               /* tree.h:218 */
	int cpu;                   /* the rdp identity (qs WARN) */
	unsigned gpwrap_count;     /* tree.h:197 model */
	unsigned long rcu_iw_gp_seq; /* the deferred_qs irq_work gp_seq */
	bool rcu_iw_pending;       /* tree.h:268 (the FQS recheck iw leg) */
	struct irq_work rcu_iw;    /* tree.h:267 (the queued item) */
	struct irq_work defer_qs_iw; /* tree.h:205 (the unlock_special
				      * irq_work leg — inert: the call
				      * site sits inside the dead
				      * preempt_bh/irqs-off branch) */
	int defer_qs_pending;      /* tree.h:206 (M-B.32: the consts +
				    * rcu_defer_qs_clear are FROZEN;
				    * the SET legs in
				    * rcu_read_unlock_special are
				    * env-inert, so this stays IDLE —
				    * the CLEAR leg runs for real) */
	int watching_snap;         /* tree.h:221 (the G-4a FQS snapshot) */
	unsigned long rcu_onl_gp_seq;  /* tree.h (the recheck's offline
					* WARN record — unreachable leg) */
	short rcu_onl_gp_state;
	unsigned long rcu_ofl_gp_seq;
	short rcu_ofl_gp_state;
	struct rcu_snap_record snap_record; /* tree.h (stall cputime) */
	unsigned long ticks_this_gp; /* tree.h:201 (stall ticks) */
	unsigned long softirq_snap; /* tree_stall bookkeeping */
	unsigned long last_fqs_resched; /* tree_stall bookkeeping */
	unsigned long last_sched_clock; /* !PROVE_RCU dead-write target */
	bool rcu_urgent_qs;        /* tree.h:232 */
	bool rcu_need_heavy_qs;    /* tree.h:231 */
	bool rcu_forced_tick;      /* tree.h:233 */
	unsigned long n_cbs_invoked; /* tree.h:214 (G-4b, the P invk
				      * column) */
	char rcu_cpu_kthread_status; /* tree.h:241 (the dead rcuc
				      * legs of rcu_do_batch: status
				      * never RCU_KTHREAD_RUNNING) */
	char rcu_cpu_has_work;     /* tree.h:240 */
	struct work_struct strict_work; /* tree.h:255 — referenced
					 * by the dead
					 * !CONFIG_RCU_STRICT leg of
					 * the frozen rcu_core */
};
/* The per-cpu model: the frozen fragments address per-cpu fields by
 * MEMBER PATH through the per-cpu macros (this_cpu_read(rcu_data
 * .cpu_no_qs.b.norm), this_cpu_ptr(&rcu_data)), which in C can only
 * bind against ONE object literally named rcu_data. The model is
 * therefore a single ACTIVE struct rcu_data plus the four CPUs'
 * canonical storage g_rcu_cpus[]: activate_cpu(c) swaps the acting
 * CPU's copy in and sync_back() writes it out. The ACTIVE object is
 * the only one whose cblist may ever be dereferenced (its tails
 * alias &rcu_data.head); the saved copies hold only scalar GP
 * fields between ops, which is all the dumps read. per_cpu_ptr()
 * hands out the canonical array — the sole frozen per_cpu_ptr
 * consumer (gp_cleanup's cbovldmask cb_ovld reset) is unreachable
 * with cbovldmask always 0. */
static struct rcu_data rcu_data; /* the ACTIVE cpu's copy */
static struct rcu_data g_rcu_cpus[NUM_CPUS]; /* canonical storage */
static int g_this_cpu; /* the acting CPU (the this_cpu_* seam) */
#define this_cpu_ptr(p) (p) /* identity (G-4c: the tick reads the
	* FULL member path this_cpu_ptr(&rcu_data.rcu_urgent_qs);
	* whole-struct callers like raw_cpu_ptr(&rcu_data) are
	* unchanged — the active object IS this cpu's rdp) */
#define raw_cpu_ptr(p) (p)
/* The frozen fragments pass the FULL per-cpu member path
 * (this_cpu_read(rcu_data.cpu_no_qs.b.norm)), so the macros are the
 * identity: they resolve directly against the active object, whose
 * name is rcu_data. */
#define this_cpu_read(m) (m)
#define raw_cpu_read(m) (m)
#define this_cpu_write(m, v) ((m) = (v))
#define __this_cpu_read(m) (m)
#define __this_cpu_write(m, v) ((m) = (v))
#define per_cpu_ptr(p, c) ((void)(c), &g_rcu_cpus[c])
#define smp_processor_id() (g_this_cpu)

static void sync_back(void)
{
	g_rcu_cpus[g_this_cpu] = rcu_data;
}

/* Make cpu c's canonical copy the active object. The canonical
 * cblist tails (set by rcu_segcblist_init at boot) alias
 * g_rcu_cpus[c].cblist.head; rebase them onto the ACTIVE object's
 * head so the frozen cblist code's slot writes land in the live
 * object — the one object whose cblist may be dereferenced. */
static void activate_cpu(int c)
{
	if (c == g_this_cpu)
		return;
	sync_back();
	rcu_data = g_rcu_cpus[c];
	for (int i = 0; i < RCU_CBLIST_NSEGS; i++)
		if (rcu_data.cblist.tails[i] == &g_rcu_cpus[c].cblist.head)
			rcu_data.cblist.tails[i] = &rcu_data.cblist.head;
	g_this_cpu = c;
}

static void load_active0(void)
{
	rcu_data = g_rcu_cpus[0];
	for (int i = 0; i < RCU_CBLIST_NSEGS; i++)
		if (rcu_data.cblist.tails[i] == &g_rcu_cpus[0].cblist.head)
			rcu_data.cblist.tails[i] = &rcu_data.cblist.head;
}

/* Fail-loud seam counters (the header's citations): these SUBSYSTEMS
 * are out of this increment (FQS forcing, expedited GPs, the sr-
 * normal completion machinery, stall diagnostics). */
static int g_nocb, g_poll_new, g_sr_complete;
static int g_sr_put, g_queue_work, g_exp_report, g_dump_blkd;
/* G-4a fail-loud legs: resched_cpu (the force_qs_rnp rsmask leg),
 * irq_work_queue_on (the recheck iw leg) and rcu_initiate_boost (the
 * qsmask==0 blocked-readers leg) — all unreachable under the pinned
 * env constants (tick_nohz_full_cpu=false, cbovld=false, jiffies 0,
 * ffmask=0, empty blkd_tasks). */
static int g_resched, g_irq_work;
/* M-B.31's g_special_calls seam RETIRED in M-B.32: the FROZEN
 * rcu_read_unlock_special (tree_plugin.h:751) is a fragment below,
 * calling the frozen deferred_qs_irqrestore/report_unblock_qs_rnp
 * family (docs/design/rcu-reader-block.md §1). */
/* G-4b fail-loud legs: the rcuc-kthread raise alternative
 * (use_softirq=true at boot) and show_rcu_gp_kthreads (the dead
 * !CONFIG_PROVE_RCU stall path's tail). The deferred-QS stubs of
 * this family retired in M-B.32 (the frozen rcu_defer_qs_clear +
 * rcu_preempt_deferred_qs_irqrestore); set_need_resched_current
 * stays as a witness — its call site is the inert preempt_bh /
 * irqs-off branch of rcu_read_unlock_special. */
static int g_dqs, g_kthread, g_show_stalls, g_stall_print;
/* tree.c:192 (module param, never written here) + io.h busy-wait:
 * referenced only from the IS_ENABLED(CONFIG_RCU_STRICT_GRACE_PERIOD)
 * COMPILE-DEAD leg of rcu_preempt_deferred_qs_irqrestore. */
static int rcu_unlock_delay;
#define udelay(x) ((void)(x))
static void set_need_resched_current(void) { g_dqs++; } /* witness
	* (not retired): with the PINNED CONFIG_PREEMPT_COUNT=y the
	* frozen rcu_core's FIRST leg is live (rcu_preempt_deferred_qs
	* on every core), gated by rcu_preempt_need_deferred_qs —
	* false while every actor has s == 0 or depth != 0; a
	* scripted p-word with a following core op would sight this
	* (exit 3, loud). */
/* M-B.32: the tree.h:299 rcu_defer_qs_clear + the DEFER_QS_* consts
 * are FROZEN fragments (rdp->defer_qs_pending is a live field; the
 * SET legs in rcu_read_unlock_special stay env-inert so the CLEAR
 * leg sees IDLE, but the early-out comparison and the
 * preempt_deferred_qs clear run real code). Includes here: the
 * frozen rcu_preempt_deferred_qs below calls rcu_defer_qs_clear. */
#include "frag_defer_qs_consts.h"
#include "frag_defer_qs_clear.h"
/* The FROZEN rcu_preempt_deferred_qs_irqrestore fragment is included
 * with its family below; rcu_preempt_deferred_qs (also below) calls
 * it first. */
static notrace void
rcu_preempt_deferred_qs_irqrestore(struct task_struct *t,
				   unsigned long flags);
static void invoke_rcu_core_kthread(void) { g_kthread++; } /* dead:
	* use_softirq=true (no RCU_BOOST) */
/* G-4c stall printers (tree_stall.h): FAIL-LOUD witnesses — frozen
 * check_cpu_stall's stall branch needs jiffies >= jiffies_stall,
 * impossible with jiffies == 0 and record_gp_stall_check_time's
 * +21 s window; any sighting is a divergence. */
static void print_cpu_stall(unsigned long gs, unsigned long gps)
{
	(void)gs;
	(void)gps;
	g_stall_print++;
}
static void print_other_cpu_stall(unsigned long gs, unsigned long gps)
{
	(void)gs;
	(void)gps;
	g_stall_print++;
}
static void show_rcu_gp_kthreads(void) { g_show_stalls++; } /* dead:
	* CONFIG_PROVE_RCU unset short-circuits its caller's first
	* condition */
static void *rcu_gp_wq;        /* the dead !CONFIG_RCU_STRICT leg of
				* the frozen rcu_core */
#define queue_work_on(c, w, w2)                                              \
	do {                                                                 \
		(void)(c);                                                   \
		(void)(w);                                                   \
		(void)(w2);                                                  \
		g_queue_work++;                                              \
	} while (0)
enum { RCU_KTHREAD_OFFCPU = 1, RCU_KTHREAD_YIELDING = 2,
       RCU_KTHREAD_RUNNING = 3 }; /* tree.h (the dead rcuc legs) */
/* fqs_loop's loop-local first_gp_fqs (G-4a): true from the kthread's
 * loop entry (a successful gp_init or a scenario reset) until the
 * first round. */
static bool g_first_fqs;
/* The G-4a context_tracking rcu-watching counter
 * (include/linux/context_tracking_state.h:66 CT_RCU_WATCHING
 * BIT(CT_RCU_WATCHING_START) — the env encoding is bit 0: only the
 * in_eqs bit test and the != comparisons ever observe it). Boot 1 =
 * watching-kernel, the rcu_is_watching() = true premise; scripted
 * by the D op. */
#define CT_RCU_WATCHING 1
static int g_ct_watching[NUM_CPUS];
static inline int ct_rcu_watching_cpu_acquire(int cpu)
{
	return g_ct_watching[cpu];
}
static inline bool rcu_is_watching(void)
{
	/* G-4b: the ct env counter of the ACTING cpu (the D op
	 * scripts it; boot 1 = watching). M-B.27's constant-true
	 * premise becomes this scriptable read — call_rcu_core's
	 * !rcu_is_watching() raise leg and the rcu_core deferred
	 * legs see it. */
	return (g_ct_watching[g_this_cpu] & CT_RCU_WATCHING) != 0;
}
/* rcu.h:470-473 (!RCU_BOOST rcu_rnp_online_cpus) + tree.c's static
 * rcu_rdp_cpu_online (the FQS recheck's online test). */
#define rcu_rnp_online_cpus(rnp) ((rnp)->qsmaskinitnext)
static bool rcu_rdp_cpu_online(struct rcu_data *rdp)
{
	return !!(rdp->grpmask & rcu_rnp_online_cpus(rdp->mynode));
}
static void resched_cpu(int cpu) { (void)cpu; g_resched++; }
static void irq_work_queue_on(struct irq_work *w, int cpu)
{
	(void)w; (void)cpu; g_irq_work++;
}
/* M-B.32: the g_boost fail-loud seam RETIRED — the FROZEN
 * !CONFIG_RCU_BOOST rcu_initiate_boost (tree_plugin.h:1386 — the
 * config-pinned #else stub: just drop the lock the caller holds)
 * now runs; force_qs_rnp's `qsmask == 0 &&
 * rcu_preempt_blocked_readers_cgp(rnp)` leg is
 * reachable with a blocked reader on a fully-QSed node. Included
 * before frag_force_qs_rnp.h below. */
#include "frag_initiate_boost_off.h"
static int g_note_gp; /* note_gp_changes CALLS IN (the dump column —
		       * the stub counter's semantics, kept via the
		       * entry wrapper below) */
/* G-4b callback-invoke fragments are included below, after the
 * segcblist whole-file freeze (extract/insert/add_len/dequeue) whose
 * functions rcu_do_batch calls; the invoke_rcu_core fail-loud stub
 * retired (the raise-bit env model is now its only side effect). */
static void call_rcu_nocb(struct rcu_data *rdp, struct rcu_head *head,
			  unsigned long flags, bool lazy)
{
	(void)rdp; (void)head; (void)flags; (void)lazy; g_nocb++;
}
static void rcu_leak_callback(struct rcu_head *head) { (void)head; }
static void start_poll_synchronize_rcu(void) { g_poll_new++; }
static void rcu_sr_normal_complete(struct llist_node *node)
{
	(void)node; g_sr_complete++;
}
static void rcu_sr_put_wait_head(struct llist_node *node)
{
	(void)node; g_sr_put++;
}
static int queue_work(struct workqueue_struct *w, struct work_struct *work)
{
	(void)w; (void)work; g_queue_work++; return 0;
}
static void dump_blkd_tasks(struct rcu_node *n, int count)
{
	(void)n; (void)count; g_dump_blkd++;
}
static void rcu_report_exp_rdp(struct rcu_data *rdp)
{
	(void)rdp; g_exp_report++;
}
/* The expedited family stays unreachable (no expedited GP): the
 * irqrestore empty_exp leg that calls this is env-dead
 * (sync_rcu_exp_done is env-true: exp_tasks NULL, expmask 0). */
static void rcu_report_exp_rnp(struct rcu_node *rnp, bool wake)
{
	(void)rnp; (void)wake; g_exp_report++;
}

/* ---- the remaining frozen fragments ---- */

/* the advance's GP predicate (declared where kernel/rcu/rcu.h would
 * declare it; the frozen definition comes below with the tree.c set) */
bool poll_state_synchronize_rcu_full(struct rcu_gp_seq *gsp);

#include "frag_kern_segcbl_h.h"
#include "frag_kern_segcbl_c.h"

#include "frag_rcu_gp_in_progress.h"
#include "frag_poll_unordered.h"
#include "frag_poll_full.h"
#include "frag_rcu_rdp_is_offloaded.h"
#include "frag_check_cb_ovld_locked.h"
#include "frag_check_cb_ovld.h"

/* ---- G-4b callback invoke (the frozen bodies; the invoke_rcu_core
 * fail-loud stub retired — the raise-bit env model is now its only
 * side effect). After the segcblist whole-file freeze (extract /
 * insert / add_len / dequeue) and rcu_gp_in_progress; rcu_core goes
 * with the G-4a tail (after its callees). ---- */
/* !CONFIG_DEBUG_OBJECTS_RCU_HEAD legs (tree.c:3919-3924 models; the
 * queue twin is already the frozen no-op fragment): compile-only. */
static void debug_rcu_head_unqueue(struct rcu_head *rhp) { (void)rhp; }
static void debug_rcu_head_callback(struct rcu_head *rhp) { (void)rhp; }
/* !CONFIG_RCU_NOCB_CPU: the deferred-wakeup no-op (the offload
 * counter g_nocb stays the fail-loud witness). */
#define do_nocb_deferred_wakeup(rdp) ((void)(rdp))
#include "frag_preempt_need_deferred_qs.h"
#include "frag_preempt_deferred_qs.h"
#include "frag_check_gp_start_stall.h"
#include "frag_do_batch_check_time.h"
#include "frag_do_batch.h"
#include "frag_invoke_rcu_core.h"

/* ---- M-B.26 grace machinery (kernel/rcu/tree.c + tree_stall.h +
 * tree_plugin.h; the order below is the baseline's definition order
 * where the fragments call each other) ---- */

#include "frag_stall_check_time.h"
#include "frag_zero_stall_ticks.h"
#include "frag_stall_kick_kthreads.h" /* G-4c: rcu_kick_kthreads env
	* false → the frozen body early-returns (gp_kthread NULL). */
#include "frag_check_cpu_stall.h"     /* G-4c: jiffies == 0 <
	* jiffies_stall → witness inert (printers are fail-loud). */
#include "frag_disable_urgency_upon_qs.h"
#include "frag_blocked_readers_cgp.h"
#include "frag_preempt_has_tasks.h"
#include "frag_preempt_check_blocked.h"
#include "frag_preempt_boost_start_gp.h"
#include "frag_nocb_gp_cleanup_off.h"
#include "frag_nocb_gp_get_off.h"
#include "frag_rcu_qs.h"
#include "frag_flavor_sched_clock_irq.h" /* G-4c: the PREEMPT_RCU=y
	* tick flavor hook (immediate rcu_qs under env depth 0) —
	* after frag_rcu_qs.h, its callee. */
#include "frag_get_state_full.h"
#include "frag_future_gp_cleanup.h"
#include "frag_start_this_gp.h"
#include "frag_accel_cbs.h"
#include "frag_kthread_wake.h" /* before its first callers
				* (accel_cbs_unlocked, note_gp_changes) */
#include "frag_accel_cbs_unlocked.h"
#include "frag_advance_cbs.h"
#include "frag_sr_is_wait_head.h"
#include "frag_sr_get_wait_head.h"
#include "frag_sr_normal_gp_init.h"
#include "frag_sr_normal_gp_cleanup.h"
#include "frag_poll_seq_start.h"
#include "frag_poll_seq_end.h"
#include "frag_gp_slow_suppressed.h"
#include "frag_gp_slow.h"
#include "frag_init_new_rnp.h"
#include "frag_cleanup_dead_rnp.h"
#include "frag_rcu_gpnum_ovf.h"
#include "frag_note_gp_core.h"
#include "frag_strict_gp_check_qs.h"
/* note_gp_changes, FROZEN, wrapped at the entry so the dump's
 * g_note_gp column keeps counting calls IN (the stub's semantics):
 * the object-like rename applies to the fragment's DEFINITION, and
 * every later call site (frag_call_rcu_core, frag_check_quiescent)
 * binds to the wrapper. */
#define note_gp_changes gp_changes_frozen
#include "frag_note_gp_changes.h"
#undef note_gp_changes
static void note_gp_changes(struct rcu_data *rdp)
{
	g_note_gp++;
	gp_changes_frozen(rdp);
}
#include "frag_fqs_check_wake.h"
#include "frag_report_rsp.h"
#include "frag_report_rnp.h"
#include "frag_report_rdp.h"
/* ====== M-B.32 (G-2/G-3): the blocked-reader family (docs/design/
 * rcu-reader-block.md §1). Order: irqrestore's callees first
 * (sync_rcu_exp_done, rcu_next_node_entry, report_unblock_qs_rnp —
 * the latter's rcu_report_qs_rsp/rnp halves are the M-B.26 includes
 * above), then irqrestore, then the unlock_special pair, then
 * ctxt_queue + note_context_switch. All run single-node with
 * exp_tasks == NULL and expmask == 0 (no expedited GP). ====== */
#include "frag_sync_exp_done.h"
#include "frag_preempt_next_node_entry.h"
#include "frag_report_unblock_qs_rnp.h"
#include "frag_deferred_qs_irqrestore.h"
#include "frag_unlock_needs_exp_handling.h"
#include "frag_read_unlock_special.h"
#include "frag_preempt_ctxt_queue.h"
#include "frag_note_context_switch.h"
#include "frag_check_quiescent.h"
#include "frag_gp_init.h"
#include "frag_gp_cleanup.h"
/* --- G-4a FQS forcing (design rcu-grace-slice.md §7): the
 *     watching-snap pair + scan need rcu_gpnum_ovf and the report
 *     pair above; force_quiescent_state must precede the
 *     call_rcu_core kick caller below. */
#include "frag_watching_in_eqs.h"
#include "frag_watching_stopped_since.h"
#include "frag_watching_snap_save.h"
#include "frag_watching_snap_recheck.h"
#include "frag_force_qs_rnp.h"
#include "frag_gp_fqs.h"
#include "frag_force_quiescent_state.h"
/* G-4b's core (after advance_cbs, accel_cbs_unlocked, kthread_wake,
 * poll_full, do_batch and invoke_rcu_core — its callees). */
#include "frag_core.h"

/* G-4c's tick path (pending after check_cpu_stall/poll_unordered —
 * its callees; sched_clock_irq after pending + the flavor hook). */
#include "frag_pending.h"
#include "frag_sched_clock_irq.h"

#include "frag_rcutree_enqueue.h"
#include "frag_call_rcu_core.h"
#include "frag_call_rcu_common.h"
#include "frag_call_rcu.h"

/* ---- M-B.30 (G-4d(i)): the frozen gfp arithmetic + the xarray
 * layout, then the node slab model, then the mutation core. The
 * scripted gp_step of the standalone xarray harness is NOT ported —
 * the machine's G/Q/C/F ops + the R dispatch drive the xa_node_free
 * batches for real (the header's retired-collapse citation) ---- */

#include "frag_gfp_enum.h"
#include "frag_gfp_bits.h"
#include "frag_gfp_defs.h"
#include "frag_gfp_bits_shift.h"
#include "frag_gfp_kernel.h"
#include "frag_gfp_nowait.h"
#include "frag_gfp_allow_blocking.h"

#include "frag_xarray_h.h"

static void xa_env_asserts(void)
{
	BUILD_BUG_ON(XA_CHUNK_SHIFT != 6);   /* BASE_SMALL unset */
	BUILD_BUG_ON(XA_MARK_LONGS != 1);    /* single-word mark fakes */
}

/* ---- the node slab model (needs struct xa_node): the exact mirror
 * of the Rust XaNodeCache (pool LIFO, fail knob, counters) — the
 * tools/oracle/xarray/oracle_main.c block verbatim ---- */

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

#include "frag_rt_node_alias.h"
#include "frag_rt_node_rcu_free.h"
#include "frag_xa_core.h"
#include "frag_xa_wrappers.h"
#include "frag_xa_cmpxchg_insert.h"

/* M-B.31 (task row): the frozen PREEMPT_RCU reader pair over the
 * pool (tree_plugin.h:386-449; the current/rcu_state/WARN_ON_ONCE
 * macro env and the g_special_calls seam are all defined above). */
#include "frag_rcu_nest_pmax.h"
#include "frag_preempt_read_enter.h"
#include "frag_preempt_read_exit.h"
#include "frag_preempt_depth_set.h"
#include "frag_rcu_read_lock_frozen.h"
#include "frag_rcu_read_unlock_frozen.h"


/* ---- the corpus driver + the dump emitter ---- */

#define POOL 512
static struct rcu_head pool[POOL];

static void zero_machines(void)
{
	memset(&rcu_state, 0, sizeof(rcu_state));
	memset(&rcu_data, 0, sizeof(rcu_data));
	memset(g_rcu_cpus, 0, sizeof(g_rcu_cpus));
	rcu_data.cpu = 0;
	for (int c = 0; c < NUM_CPUS; c++)
		g_rcu_cpus[c].cpu = c;
	/* The rdp->mynode wiring is a STATIC constant here (single
	 * node): the legacy static-zero premise never reads it except
	 * through the kick GUARD — and the guard models POST-boot
	 * call_rcu_core activity (a negative qlen_last_fqs_check can
	 * only exist once the GP machinery has run), so its frozen
	 * note_gp_changes leg must find a real node. Invisible to all
	 * legacy O/K records (no other enqueue-slice path reads it). */
	rcu_data.mynode = &rcu_state.node[0];
	for (int c = 0; c < NUM_CPUS; c++)
		g_rcu_cpus[c].mynode = &rcu_state.node[0];
	memset(pool, 0, sizeof(pool));
	g_warn_count = 0;
	g_note_gp = g_nocb = 0;
	g_poll_new = g_sr_complete = g_sr_put = g_queue_work = 0;
	g_exp_report = g_dump_blkd = g_resched = g_irq_work = 0;
	g_dqs = g_kthread = g_show_stalls = g_stall_print = 0;
	g_si_pending = 0;
	g_iv_n = 0;
	for (int c = 0; c < NUM_CPUS; c++) /* watching-kernel premise */
		g_ct_watching[c] = 1;
	g_first_fqs = true;
	g_caller_irqs = false;
	g_this_cpu = 0;
	qhimark = DEFAULT_RCU_QHIMARK;
	qovld_calc = 0;
	rcu_gp_slow_suppress = NULL;
	seq_gpwrap_lag = ULONG_MAX / 4;
	rcu_num_lvls = 1;
	rcu_num_nodes = 1;
	rcu_state.level[0] = &rcu_state.node[0];
	rcu_state.node[0].blkd_tasks.next = &rcu_state.node[0].blkd_tasks;
	rcu_state.node[0].blkd_tasks.prev = &rcu_state.node[0].blkd_tasks;
	rcu_state.node[0].parent = NULL;
	rcu_state.node[0].level = 0; /* root == leaf == node[0] */
	rcu_state.node[0].grplo = 0;
	rcu_state.node[0].grphi = NUM_CPUS - 1;
}

/* Legacy (enqueue-slice) scenario: the PRE-rcu_init static-zero
 * premise (the cblist DISABLED, the machine inert). */
static void reset_scenario(void)
{
	zero_machines();
}

/* GP scenario: the boot model (design rcu-grace-slice.md §5): the
 * rcu_init/rcu_init_geometry/rcu_init_one outcome (single node,
 * level[0], gp_seq/gp_seq_needed 0 by zero_machines — the pin's
 * "Fix up the ->gp_seq counters" loop, tree.c:4715) plus the
 * rcu_cpu_notify(CPU_STARTING) effect per online CPU:
 * rnp->qsmaskinitnext |= rdp->grpmask; beenonline (rcu_set_cpu_state);
 * mynode/grpmask (rcu_boot_init_percpu_data); and the rcu_cpu_onlining
 * block (tree.c:4343-4349): gp_seq = rnp->gp_seq, gp_seq_needed =
 * gp_seq, cpu_no_qs.b.norm = true, core_needs_qs = false,
 * rcu_iw_gp_seq = gp_seq - 1. The cblist reaches ENABLED through the
 * early-boot call_rcu branch's rcu_segcblist_init (tree.c:3195-3198,
 * the init sets SEGCBLIST_ENABLED). */
static void reset_scenario_gp(void)
{
	struct rcu_node *rnp = rcu_get_root();

	zero_machines();
	for (int c = 0; c < NUM_CPUS; c++) {
		struct rcu_data *rdp = &g_rcu_cpus[c];

		rdp->grpmask = 1UL << c;
		rdp->mynode = rnp;
		rdp->beenonline = true;
		rdp->cpu_no_qs.b.norm = true;
		rdp->core_needs_qs = false;
		rdp->rcu_iw_gp_seq = rdp->gp_seq - 1;
		rdp->blimit = blimit; /* tree.c:4327 (rcu_cpu_-
				       * starting: the default batch
				       * limit — G-4b observable via
				       * rcu_do_batch + the P column) */
		rcu_segcblist_init(&rdp->cblist);
		rnp->qsmaskinitnext |= rdp->grpmask;
		rcu_state.ncpus++;
		rcu_state.n_online_cpus++;
	}
	load_active0();
}

static bool g_gp_scenario;    /* the scenario is `# scenario-gp` */
static bool g_task_scenario;  /* the scenario is `# scenario-task`
			       * (M-B.31 — the roster dump + the
			       * `B` task boot) */
static bool g_machine_touched; /* a legacy scenario fired the kick guard */

static void cb_a(struct rcu_head *h)
{
	if (g_iv_n >= ITRACE) {
		fprintf(stderr, "BAD: invoke trace overflow\n");
		exit(3);
	}
	g_iv[g_iv_n] = (int)(h - pool);
	g_iv_fn[g_iv_n] = 0;
	g_iv_n++;
}

static void cb_b(struct rcu_head *h)
{
	if (g_iv_n >= ITRACE) {
		fprintf(stderr, "BAD: invoke trace overflow\n");
		exit(3);
	}
	g_iv[g_iv_n] = (int)(h - pool);
	g_iv_fn[g_iv_n] = 1;
	g_iv_n++;
}

/* The list under test is the ACTIVE object's cblist with cpu 0
 * active (the driver's per-op activate + post-op sync_back +
 * activate(0) discipline; E/I/U reach it through the frozen call_rcu
 * path, T/A/C/M/N/X address it directly — the corpus drives cpu 0's
 * list, the enqueue slice's model). */
static struct rcu_segcblist *lst(void) { return &rcu_data.cblist; }

/* A callback head's chain identity: the callback pool keeps its
 * legacy 0..POOL-1 index; an xa_node-embedded head (the container_of
 * of the frozen radix_tree_node_rcu_free leg) maps to
 * POOL + node_id, so bounds()/K can tell them apart WITHOUT ever
 * touching a foreign-pool pointer difference (the legacy corpora see
 * pool heads ONLY — their bytes are unchanged). */
static int head_identity(struct rcu_head *h)
{
	if (h >= pool && h < pool + POOL)
		return (int)(h - pool);
	{
		struct xa_node *n = (struct xa_node *)
			((char *)h - offsetof(struct xa_node, rcu_head));
		int id = (int)(n - g_xa_pool);

		if (n >= g_xa_pool && n < g_xa_pool + XA_POOL)
			return POOL + id;
	}
	return -1; /* outside both pools (never happens) */
}

/* The segment boundaries along the chain (the same walk the Rust
 * interpreter performs): position 0 = the &head slot; k+1 = the
 * &pool[k].next slot. */
static void bounds(int out[4])
{
	struct rcu_segcblist *s = lst();
	int k = 0, found[4] = { -1, -1, -1, -1 };
	struct rcu_head *p;

	for (int i = 0; i < 4; i++)
		if (s->tails[i] == &s->head)
			found[i] = 0;
	for (p = s->head; p; p = p->next) {
		int id = head_identity(p);
		for (int i = 0; i < 4; i++)
			if (found[i] < 0 && s->tails[i] == &p->next)
				found[i] = id + 1;
		k++;
		if (k > POOL) { fprintf(stderr, "chain cycle\n"); exit(2); }
	}
	memcpy(out, found, sizeof(found));
}

/* The K record body (M-B.32: shared with the task grammar's cblist
 * observation — the blocked-reader-spanning-enqueue record; the
 * legacy dump_state emits the identical walk through this helper).
 * The caller has already printf'd the "K" token. */
static void dump_cblist_chain(struct rcu_segcblist *s)
{
	struct rcu_head *p = s->head;

	if (!p) {
		printf(" -");
	} else {
		for (p = s->head; p; p = p->next) {
			int id = head_identity(p);

			printf(id >= POOL ? " n%d:%d" : " %d:%d",
			       id >= POOL ? id - POOL : id,
			       p->func == cb_a ? 0 : (p->func == cb_b ? 1 : 2));
		}
	}
	printf("\n");
}

static void dump_state(int i, const char *op, long long ret)
{
	struct rcu_segcblist *s = lst();
	int b[4];

	bounds(b);
	printf("O %d %c %lld %lld %lld %lld %lld %d %d %d %d %d %llu %llu %lld %d %d\n",
	       i, op[0], (ll_t)rcu_segcblist_n_cbs(s),
	       (ll_t)rcu_segcblist_get_seglen(s, 0),
	       (ll_t)rcu_segcblist_get_seglen(s, 1),
	       (ll_t)rcu_segcblist_get_seglen(s, 2),
	       (ll_t)rcu_segcblist_get_seglen(s, 3),
	       rcu_segcblist_is_enabled(s) ? 1 : 0,
	       b[0], b[1], b[2], b[3],
	       (unsigned long long)s->gp_seq[1].norm,
	       (unsigned long long)s->gp_seq[2].norm,
	       ret, g_note_gp, g_warn_count);
	printf("K");
	dump_cblist_chain(s);
	/* G-4b invoke record (the trace_rcu_invoke_callback position):
	 * one line per op listing the callbacks the op INVOKED, in
	 * invocation order (the harness's cb funcs log; rcu_do_batch
	 * clears ->func before calling, so the entry survives only
	 * here). "-" = nothing invoked since the last op. */
	printf("V");
	if (g_iv_n == 0) {
		printf(" -");
	} else {
		for (int i = 0; i < g_iv_n; i++)
			printf(" %d:%d", g_iv[i], g_iv_fn[i]);
	}
	printf("\n");
	g_iv_n = 0;
}

/* The GP-machine state record (design rcu-grace-slice.md §6):
 * rcu_state + node[0] + the per-cpu GP fields + the fail-loud
 * seam counters. Emitted for every op of a GP scenario, and for
 * every op at/after the kick guard fired in a legacy scenario. */
static void dump_machine(void)
{
	struct rcu_node *rnp = rcu_get_root();

	printf("P %llu %llu %llu %llu %llu %llu %d %d %d %llu %llu %llu",
	       (unsigned long long)rcu_state.gp_seq,
	       (unsigned long long)rnp->gp_seq,
	       (unsigned long long)rnp->gp_seq_needed,
	       (unsigned long long)rnp->qsmask,
	       (unsigned long long)rnp->qsmaskinit,
	       (unsigned long long)rnp->qsmaskinitnext,
	       rnp->gp_tasks != NULL ? 1 : 0,
	       (int)rcu_state.gp_flags, (int)rcu_state.gp_state,
	       (unsigned long long)rcu_state.gp_seq_polled,
	       (unsigned long long)rcu_state.expedited_sequence,
	       (unsigned long long)rcu_state.gp_wake_seq);
	for (int c = 0; c < NUM_CPUS; c++) /* the CANONICAL copies:
		* the driver syncs the active object out before every
		* dump */
		printf(" %llu %llu %d %d %d %d",
		       (unsigned long long)g_rcu_cpus[c].gp_seq,
		       (unsigned long long)g_rcu_cpus[c].gp_seq_needed,
		       g_rcu_cpus[c].core_needs_qs ? 1 : 0,
		       (int)g_rcu_cpus[c].cpu_no_qs.s,
		       g_rcu_cpus[c].watching_snap, g_ct_watching[c]);
	printf(" %llu %d %d %d %ld %lu %ld %lu\n",
	       (unsigned long long)rcu_state.n_force_qs, g_poll_new,
	       g_warn_count, g_si_pending,
	       (long)g_rcu_cpus[0].blimit,
	       g_rcu_cpus[0].n_cbs_invoked,
	       (long)g_rcu_cpus[0].qlen_last_fqs_check,
	       g_rcu_cpus[0].ticks_this_gp); /* G-4c: cpu0's stall
		                              * tick counter (zeroed
		                              * per note leg) */
}


/* ---- M-B.30 (G-4d(i)): the xarray-under-test state, the shared
 * entry/tree encoders (the tools/oracle/xarray/oracle_main.c
 * token contract), the corpus-xa records and the boot reset. ---- */

static struct xarray g_xa;
static bool g_xa_scenario; /* the scenario is `# scenario-xa` */

/* Pool identity: a node ENTRY (xa_mk_node: addr|2) or a PLAIN node
 * pointer (node->parent) both map to the stable pool id; -1 outside
 * the pool (the xarray-harness encoder verbatim). */
static int node_id(const void *entry)
{
	const char *p = xa_is_node(entry) ? (const char *)xa_to_node(entry)
					  : (const char *)entry;

	if (p < (const char *)g_xa_pool ||
	    p >= (const char *)(g_xa_pool + XA_POOL))
		return -1;
	return (int)(((const struct xa_node *)p - g_xa_pool));
}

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

/* The corpus-xa per-op record: the O LINE keeps the xarray-harness
 * shape (op, ret-or-entry token, tree head, cache counters, the cpu-0
 * batch n_cbs + the WAIT/NEXT_READY stamps, warn count) with TWO
 * extensions this corpus needs: the sw raise bit and the gp_seq of
 * rcu_state + the root rnp (the retired collapse made observable —
 * design rcu-grace-slice.md §7 G-4d(i) prediction 3). T lines: the
 * full tree walk. The K chain prints head_identity(): callback-pool
 * heads as the legacy index (never in a scenario that also runs the
 * machine? BOTH can appear — an xa head prints n<id>), then E. */
static void xa_dump_state(int i, const char *op, long long ret,
			  int ret_entry)
{
	struct rcu_segcblist *s = &rcu_data.cblist;

	printf("O %d %s ret", i, op);
	if (ret_entry)
		printf(" %s", entry_tok((void *)(unsigned long)ret));
	else
		printf(" %llx", (unsigned long long)ret);
	printf(" head");
	printf(" %s", entry_tok(g_xa.xa_head));
	printf(" flags %lx c %llu %llu %llu %d %d r %lld %llx %llx w %d sw %d gp %llu %llu\n",
	       (unsigned long)g_xa.xa_flags, g_n_alloc, g_n_free, g_n_fail,
	       g_fail_next, g_nfree, (long long)rcu_segcblist_n_cbs(s),
	       (unsigned long long)s->gp_seq[1].norm,
	       (unsigned long long)s->gp_seq[2].norm, g_warn_count,
	       g_si_pending,
	       (unsigned long long)rcu_state.gp_seq,
	       (unsigned long long)rcu_get_root()->gp_seq);
	if (xa_is_node(g_xa.xa_head))
		dump_node(xa_to_node(g_xa.xa_head));
	printf(" K");
	{
		struct rcu_head *p = s->head;

		if (!p)
			printf(" -");
		for (; p; p = p->next) {
			int id = head_identity(p);

			if (id >= POOL)
				printf(" n%d", id - POOL);
			else
				printf(" %d", id);
		}
	}
	printf("\n E\n");
}

/* The corpus-xa boot (op `B <cap>`): the GP boot model
 * (reset_scenario_gp) + the node cache rebuild + a zeroed xarray —
 * the xarray harness's reset_scenario(cap) and the GP boot model
 * fused (the cap sizes the node pool; xa_flags stay 0 until an `x`
 * op). */
static void reset_scenario_xa(int cap)
{
	reset_scenario_gp();
	cache_rebuild(cap);
	memset(&g_xa, 0, sizeof(g_xa));
	spin_lock_init(&g_xa.xa_lock);
}

/* ---- M-B.31 (task row): the per-task reader state. ---- */

/* The corpus-task boot (op `B <n>`): the GP boot model + the n-task
 * pool in its cold state (zeroed fields, INIT_LIST_HEAD'd
 * rcu_node_entry — the real task init's outcome — and pid = id) +
 * current := task 0. rcu_blocked_node and the special word stay
 * zero (their only pinned writers are the G-2/G-3 block path). */
static void reset_scenario_task(int n_tasks)
{
	reset_scenario_gp();
	g_nr_tasks = n_tasks;
	memset(g_task_pool, 0, sizeof(g_task_pool));
	for (int i = 0; i < n_tasks; i++) {
		INIT_LIST_HEAD(&g_task_pool[i].rcu_node_entry);
		g_task_pool[i].pid = i;
	}
	g_cur_task = &g_task_pool[0];
}

/* The per-op roster record (roster order, one line per task): id,
 * nesting, the union's .s word and its four u8 views (the sched.h
 * :790-798 layout on this host — the little-endian byte split the
 * corpus P3 prediction pins), the acting-task flag, and from
 * M-B.32 on the blocked-node column (`n<slot>` when
 * rcu_blocked_node is set — the pointer fact the gp_tasks column
 * cannot show per-task, `-` when NULL). */
static void dump_tasks(void)
{
	for (int i = 0; i < g_nr_tasks; i++) {
		struct task_struct *t = &g_task_pool[i];
		union rcu_special s = t->rcu_read_unlock_special;

		printf("R %d %d 0x%08x %d %d %d %d %d", i,
		       t->rcu_read_lock_nesting, s.s,
		       s.b.blocked, s.b.need_qs, s.b.exp_hint,
		       s.b.need_mb, current == t ? 1 : 0);
		if (t->rcu_blocked_node)
			printf(" n%ld",
			       (long)(t->rcu_blocked_node -
				      &rcu_state.node[0]));
		else
			printf(" -");
		printf("\n");
	}
}

int main(int argc, char **argv)
{
	FILE *f;
	char line[256];
	int op_i = 0;

	if (argc != 2) {
		fprintf(stderr, "usage: %s CORPUS\n", argv[0]);
		return 1;
	}
	xa_env_asserts();
	f = fopen(argv[1], "r");
	if (!f) {
	 perror("corpus");
		return 1;
	}
	while (fgets(line, sizeof(line), f)) {
		char op[16];
		long long a = 0, bb = 0, c = 0;
		int nf;
		int prev_note;

		line[strcspn(line, "\n")] = 0;
		if (!line[0])
			continue;
		if (line[0] == '#') {
			char nm[128], extra;

			printf("%s\n", line);
			/* Grammar hardening (G-4b): a marker line is
			 * EXACTLY "# scenario NAME" / "# scenario-gp
			 * NAME" (one token after the keyword — the
			 * `%c` probe must find no second token). A
			 * comment line merely STARTING with "#
			 * scenario" (a wrapped sentence) must NOT
			 * reset: corpus gp-invoke-quantum lost its GP
			 * boot to exactly such a line under the old
			 * strncmp prefix test. Comment lines now only
			 * echo. */
			if (sscanf(line, "# scenario-gp %127s %c", nm,
				   &extra) == 1) {
				reset_scenario_gp();
				g_gp_scenario = true;
				g_xa_scenario = false;
				g_task_scenario = false;
			} else if (sscanf(line, "# scenario %127s %c", nm,
				     &extra) == 1) {
				reset_scenario();
				g_gp_scenario = false;
				g_xa_scenario = false;
				g_task_scenario = false;
			} else if (sscanf(line, "# scenario-xa %127s %c", nm,
				     &extra) == 1) {
				/* G-4d(i): the boot is the `B <cap>` op
				 * (the node-pool cap is per-scenario);
				 * the marker only arms the grammar. */
				g_gp_scenario = false;
				g_xa_scenario = true;
				g_task_scenario = false;
			} else if (sscanf(line, "# scenario-task %127s %c",
					 nm, &extra) == 1) {
				/* M-B.31: the boot is the `B <n>` op
				 * (the pool size is per-scenario, the
				 * corpus-xa precedent); the marker
				 * only arms the grammar. (The generic
				 * "# scenario %127s %c" probe above
				 * reads "-task" as the name + one
				 * probe char — returns 2, never 1.) */
				g_gp_scenario = false;
				g_xa_scenario = false;
				g_task_scenario = true;
			} else {
				continue;
			}
			g_machine_touched = false;
			op_i = 0;
			continue;
		}
		nf = sscanf(line, "%15s %lld %lld %lld", op, &a, &bb, &c);
		long long ret = -1;
		int ret_entry = 0;

		prev_note = g_note_gp;

		/* Every op but Q runs with cpu 0 active (the acting
		 * context: the enqueue-slice list owner AND the GP-
		 * kthread model, design §4); Q activates its cpu.
		 * The dump discipline: sync the active object back,
		 * re-activate cpu 0, then dump (bounds() may walk
		 * cpu 0's cblist). */
		if (strcmp(op, "Q") != 0)
			activate_cpu(0);

		if (strcmp(op, "W") == 0) {
			rcu_data.qlen_last_fqs_check = (long)a;
		} else if (strcmp(op, "N") == 0) {
			rcu_segcblist_init(lst());
		} else if (strcmp(op, "X") == 0) {
			rcu_segcblist_disable(lst());
		} else if (strcmp(op, "E") == 0 || strcmp(op, "I") == 0) {
			g_caller_irqs = (op[0] == 'I');
			call_rcu(&pool[a], (a & 1) ? cb_b : cb_a);
		} else if (strcmp(op, "U") == 0) {
			g_caller_irqs = false;
			call_rcu(&pool[a], NULL);
		} else if (strcmp(op, "T") == 0) {
			ret = rcu_segcblist_entrain(lst(), &pool[a]);
		} else if (strcmp(op, "A") == 0) {
			rcu_get_root()->gp_seq = (unsigned long)a;
			rcu_state.expedited_sequence = (unsigned long)bb;
			rcu_segcblist_advance(lst());
		} else if (strcmp(op, "C") == 0) {
			if (nf >= 2) {
				/* the enqueue-slice accelerate */
				struct rcu_gp_seq gs;

				gs.norm = (unsigned long)a;
				gs.exp = (nf >= 3) ? (unsigned long)bb
						   : RCU_GET_STATE_NOT_TRACKED;
				ret = rcu_segcblist_accelerate(lst(), &gs);
			} else {
				/* the fqs-loop EXIT -> rcu_gp_cleanup */
				int gfp = rcu_state.gp_flags;

				ret = 0;
				if (rcu_gp_in_progress() &&
				    rcu_gp_fqs_check_wake(&gfp) &&
				    !READ_ONCE(rcu_get_root()->qsmask) &&
				    !rcu_preempt_blocked_readers_cgp(
					    rcu_get_root())) {
					rcu_gp_cleanup();
					ret = 1;
				}
			}
		} else if (strcmp(op, "M") == 0) {
			struct rcu_segcblist t;

			rcu_segcblist_init(&t);
			rcu_segcblist_merge(&t, lst());
			rcu_segcblist_merge(lst(), &t);
		} else if (strcmp(op, "G") == 0) {
			/* the GP-kthread reqwait wake (design §4): the
			 * kthread model runs on cpu 0 (activated
			 * above) */
			ret = rcu_gp_init() ? 1 : 0;
			if (ret)
				g_first_fqs = true; /* fqs_loop entry */
		} else if (strcmp(op, "F") == 0) {
			/* one fqs_loop wake + FQS round (G-4a, design
			 * §7): the swait timeout is the environment;
			 * the loop's post-wake gp_state write and the
			 * loop-local first_gp_fqs are modeled here —
			 * the loop's BREAK check is the C op's frozen
			 * fqs_check_wake guard. The scan addresses the
			 * canonical copies through per_cpu_ptr, so no
			 * activation switch (as for G/C). */
			if (!rcu_gp_in_progress()) {
				fprintf(stderr, "F without a GP\n");
				return 1;
			}
			WRITE_ONCE(rcu_state.gp_state, RCU_GP_DOING_FQS);
			rcu_gp_fqs(g_first_fqs);
			g_first_fqs = false;
		} else if (strcmp(op, "D") == 0) {
			/* the scripted context_tracking transition:
			 * cpu a's rcu-watching counter := bb (G-4a) */
			if (a < 0 || a >= NUM_CPUS) {
				fprintf(stderr, "D cpu out of range\n");
				return 1;
			}
			g_ct_watching[(int)a] = (int)bb;
		} else if (strcmp(op, "R") == 0) {
			/* one RCU_SOFTIRQ dispatch + service on cpu0
			 * (G-4b): the dispatch consumes the raise bit,
			 * then the frozen rcu_core runs for the active
			 * (cpu 0) rdp */
			activate_cpu(0);
			g_si_pending = 0;
			rcu_core();
			sync_back();
		} else if (strcmp(op, "S") == 0) {
			/* ONE scheduler tick on cpu a (G-4c; `S`,
			 * NOT `T` — T is the legacy entrain op): the
			 * frozen rcu_sched_clock_irq(user=bb) — the
			 * flavor hook's immediate QS report, the
			 * frozen rcu_pending's RAISE decision (the
			 * sw bit SETS here; consumption stays the R
			 * op's dispatch) and the inert stall witness */
			if (a < 0 || a >= NUM_CPUS) {
				fprintf(stderr, "S cpu out of range\n");
				return 1;
			}
			activate_cpu((int)a);
			rcu_sched_clock_irq((int)bb);
			sync_back();
		} else if (strcmp(op, "Q") == 0) {
			/* the tick + core quiescence leg (design §4) */
			if (a < 0 || a >= NUM_CPUS) {
				fprintf(stderr, "Q cpu out of range\n");
				return 1;
			}
			activate_cpu((int)a);
			rcu_qs();
			rcu_check_quiescent_state(&rcu_data);
		} else if (strcmp(op, "B") == 0) {
			/* the per-grammar boot (M-B.31 task pool vs
			 * G-4d(i) xa boot — the same verb, mutually
			 * exclusive grammars) */
			if (g_task_scenario) {
				if (a < 1 || a > NUM_TASKS) {
					fprintf(stderr,
						"B task count out of range\n");
					return 1;
				}
				reset_scenario_task((int)a);
			} else {
				/* G-4d(i) corpus-xa boot (GP boot
				 * model + node cache rebuild + a
				 * zeroed xarray) */
				reset_scenario_xa((int)a);
			}
		} else if (strcmp(op, "v") == 0) {
			/* rcu_read_lock() on the ACTING task (the
			 * frozen __rcu_read_lock, tree_plugin.h:412) */
			__rcu_read_lock();
		} else if (strcmp(op, "u") == 0) {
			/* rcu_read_unlock() — the frozen
			 * __rcu_read_unlock (tree_plugin.h:431); its
			 * rcu_read_unlock_special call leg runs the
			 * FROZEN special + deferred-QS machinery
			 * from M-B.32 on (early-out while the
			 * special word is 0) */
			__rcu_read_unlock();
		} else if (strcmp(op, "j") == 0) {
			/* the context-switch model: current := task a */
			if (a < 0 || a >= g_nr_tasks) {
				fprintf(stderr, "j task out of range\n");
				return 1;
			}
			g_cur_task = &g_task_pool[(int)a];
		} else if (strcmp(op, "d") == 0) {
			/* scripted rcu_preempt_depth_set on task a —
			 * the pinned function reads/writes ONLY
			 * current, so the model swaps current in,
			 * runs the FROZEN setter, and restores */
			if (a < 0 || a >= g_nr_tasks) {
				fprintf(stderr, "d task out of range\n");
				return 1;
			}
			struct task_struct *save = g_cur_task;

			g_cur_task = &g_task_pool[(int)a];
			rcu_preempt_depth_set((int)bb);
			g_cur_task = save;
		} else if (strcmp(op, "c") == 0) {
			/* rcu_note_context_switch(bb) for task a on
			 * cpu c — the pinned function reads current
			 * AND the acting rdp, so the model swaps
			 * current in, activates cpu c (the Q/S
			 * discipline; the post-op sync resets the
			 * acting cpu, so the cpu travels with the
			 * op), runs the FROZEN note, syncs back and
			 * restores. cpu defaults to 0. */
			if (a < 0 || a >= g_nr_tasks) {
				fprintf(stderr, "c task out of range\n");
				return 1;
			}
			if (c < 0 || c >= NUM_CPUS) {
				fprintf(stderr, "c cpu out of range\n");
				return 1;
			}
			struct task_struct *save = g_cur_task;

			g_cur_task = &g_task_pool[(int)a];
			activate_cpu((int)c);
			rcu_note_context_switch(bb != 0);
			sync_back();
			g_cur_task = save;
		} else if (strcmp(op, "p") == 0) {
			/* env scripting of the union word (from
			 * M-B.32 on the block path writes the
			 * blocked bit for real; the corpus still
			 * uses p ONLY for the union-view records —
			 * unlocking with a scripted word now runs
			 * the real special path, so scripted words
			 * must keep the scenario coherent) */
			if (a < 0 || a >= g_nr_tasks) {
				fprintf(stderr, "p task out of range\n");
				return 1;
			}
			g_task_pool[(int)a].rcu_read_unlock_special.s =
				(u32)bb;
		} else if (strcmp(op, "x") == 0) {
			g_xa.xa_flags = (gfp_t)a;
		} else if (strcmp(op, "s") == 0) {
			void *e = (bb == -1) ? NULL : xa_mk_value(
					(unsigned long)bb);
			ret = (long long)(unsigned long)
				xa_store(&g_xa, (unsigned long)a, e,
					 GFP_KERNEL);
			ret_entry = 1;
		} else if (strcmp(op, "r") == 0) {
			ret = (long long)(unsigned long)
				xa_erase(&g_xa, (unsigned long)a);
			ret_entry = 1;
		} else if (strcmp(op, "l") == 0) {
			ret = (long long)(unsigned long)
				xa_load(&g_xa, (unsigned long)a);
			ret_entry = 1;
		} else if (strcmp(op, "i") == 0) {
			void *e = (bb == -1) ? NULL : xa_mk_value(
					(unsigned long)bb);
			ret = (long long)xa_insert(&g_xa,
					(unsigned long)a, e, GFP_KERNEL);
		} else if (strcmp(op, "m") == 0) {
			void *o = (bb == -1) ? NULL : xa_mk_value(
					(unsigned long)bb);
			void *e = (c == -1) ? NULL : xa_mk_value(
					(unsigned long)c);
			ret = (long long)(unsigned long)
				xa_cmpxchg(&g_xa, (unsigned long)a, o, e,
					   GFP_KERNEL);
			ret_entry = 1;
		} else if (strcmp(op, "c") == 0) {
			XA_STATE(xas, &g_xa, (unsigned long)a);

			xas.xa_sibs = (unsigned char)bb;
			xas_create_range(&xas);
			ret = xas_error(&xas);
		} else if (strcmp(op, "o") == 0) {
			XA_STATE_ORDER(xas, &g_xa, (unsigned long)a,
				       (unsigned int)bb);
			ret = (long long)(unsigned long)
				xas_store(&xas, xa_mk_value(
					(unsigned long)c));
			ret_entry = 1;
		} else if (strcmp(op, "f") == 0) {
			g_fail_next = (int)a;
		} else {
			fprintf(stderr, "unknown op: %s\n", op);
			return 1;
		}
		sync_back();
		activate_cpu(0);
		if (g_note_gp > prev_note)
			g_machine_touched = true;
		if (g_task_scenario) {
			dump_tasks();
			dump_machine();
			/* M-B.32: the cpu0 cblist chain after the P
			 * record (the post-op sync already
			 * re-activated cpu0 — the E op always
			 * enqueues there; the blocked reader's
			 * spanning-enqueue observation surface).
			 * No V record: the task grammar drives no
			 * invoking op (R). */
			printf("K");
			dump_cblist_chain(&rcu_data.cblist);
			/* M-B.32: the V record (the R op's
			 * invocations — the callback-completion
			 * half of the spanning-enqueue test; the
			 * legacy dump_state's block, drained per
			 * op). */
			printf("V");
			if (g_iv_n == 0) {
				printf(" -");
			} else {
				for (int k = 0; k < g_iv_n; k++)
					printf(" %d:%d", g_iv[k],
					       g_iv_fn[k]);
			}
			printf("\n");
			g_iv_n = 0;
		} else if (g_xa_scenario) {
			xa_dump_state(op_i, op, ret, ret_entry);
			dump_machine();
		} else {
			dump_state(op_i, op, ret);
			if (g_gp_scenario || g_machine_touched)
				dump_machine();
		}
		op_i++;
	}
	fclose(f);
	if (g_nocb) {
		fprintf(stderr, "BAD: nocb=%d\n", g_nocb);
		return 3;
	}
	if (g_poll_new || g_sr_complete || g_sr_put ||
	    g_queue_work || g_exp_report || g_dump_blkd ||
	    g_resched || g_irq_work || g_dqs || g_kthread ||
	    g_show_stalls || g_stall_print ||
	    rcu_state.gp_wake_seq) {
		fprintf(stderr,
			"BAD: out-of-slice seams fired: poll=%d sr=%d/%d wq=%d exp=%d blkd=%d rsd=%d irqw=%d dqs=%d kth=%d stalls=%d print=%d wakeseq=%llu\n",
			g_poll_new, g_sr_complete, g_sr_put,
			g_queue_work, g_exp_report, g_dump_blkd,
			g_resched, g_irq_work, g_dqs,
			g_kthread, g_show_stalls, g_stall_print,
			(unsigned long long)rcu_state.gp_wake_seq);
		return 3;
	}
	return 0;
}
