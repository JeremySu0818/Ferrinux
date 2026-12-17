// SPDX-License-Identifier: GPL-2.0-or-later
/*
 * M-B.17b.2d — the qspinlock SLOWPATH oracle harness (design
 * concurrency-slice.md §6 item 2: "the frozen qspinlock core compiled
 * on host with stubs; deterministic lock/unlock sequences"; the oracle
 * compares INVENTORIES + permitted outcomes, not arbitrary traces).
 *
 * The frozen fragments (oracle_generated.h — generate_oracle.py) are
 * the baseline qspinlock verbatim: the union layout + bitfield
 * constants, the fast path, the ACTIVE _Q_PENDING_BITS == 8 atomic
 * helpers (xchg_tail is the u16 xchg_relaxed of qspinlock.h:114-122 —
 * the mirror models the word-CMPXCHG-equivalent, the 2b record), the
 * MCS arch hooks, the per-cpu qnodes, the pv no-ops and
 * queued_spin_lock_slowpath (qspinlock.c:152-402).
 *
 * THE DETERMINISM MODEL (this is what makes a C-vs-Rust byte-diff of a
 * CONCURRENT primitive meaningful): every scenario is driven by the
 * main thread ("the driver") which never takes the lock; worker
 * threads are the virtual cpus. The driver releases the next actor
 * only after a RENDEZVOUS on an observed lock-word value (the W
 * records) — between rendezvous the system is quiescent (every parked
 * thread is inside a wait loop that does not mutate the lock word),
 * so every observable transition is forced. Node handoffs are only
 * chained through REAL queuing (no mid-loop synchronization inside
 * frozen code). The stress scenarios (s2/s4) are genuinely
 * nondeterministic and dump only INVARIANTS (the CS total, the
 * max-concurrency gauge, the quiesced lock word + per-cpu counts).
 *
 * HARNESS ENVIRONMENT (stubs with baseline citations — everything the
 * frozen fragments need but the host lacks):
 *   - atomic_t + the atomic ops: C11/GCC __atomic builtins over {int
 *     counter} — the kernel's generic atomics are the same
 *     LOCK-prefix primitives on x86_64 (arch/x86/include/asm/atomic.h).
 *     The try_cmpxchg casts to int* are TYPE-ONLY (u32 val operands vs
 *     the int counter — the kernel's cmpxchg wraps the same types).
 *   - WRITE_ONCE/READ_ONCE: relaxed __atomic accesses (the kernel
 *     asm-generic/rwonce.h shapes; relaxed matches the x86 plain
 *     ACCESS semantics).
 *   - barrier()/smp_wmb(): the compiler barrier (arch/x86/include/asm/
 *     barrier.h — x86 TSO makes the smp barriers compiler-only).
 *   - smp_store_release / smp_cond_load_acquire / smp_cond_load_
 *     relaxed / atomic_cond_read_*: the acquire/release builtins + the
 *     VAL-visible spin loops (asm-generic/barrier.h + asm-generic/
 *     atomic-long.h's generic cond_read loops — which is what x86's
 *     lack of a dedicated cond-load lowers to, the __cmpwait shape).
 *   - cpu_relax(): pause (arch/x86/include/asm/vdso/processor.h).
 *   - _Q_PENDING_LOOPS: (1 << 9) — the x86 override
 *     (arch/x86/include/asm/qspinlock.h:14) of the qspinlock.h
 *     #ifndef default.
 *   - CONFIG_NR_CPUS: 64 (the reference .config — pinned by the
 *     generator).
 *   - Per-cpu: a static template (the frozen DEFINE_PER_CPU_ALIGNED
 *     line) + one aligned 64-byte copy per virtual cpu + the offset
 *     table — the per_cpu_ptr arithmetic
 *     (include/linux/percpu-defs.h's __per_cpu_ptr + pcpu_unit_
 *     offsets); this is the SAME model the Rust mirror's
 *     SlowpathContext encodes (delta + unit_off[cpu]).
 *     smp_processor_id(): the thread's virtual cpu id (the single
 *     `_Thread_local` per thread).
 *   - __this_cpu_dec: the per-cpu-owner plain decrement
 *     (this_cpu_ptr(...)->count--) — percpu-op semantics (count is
 *     owner-only-written; the other cpus never touch it — the
 *     decode_tail path touches only next/locked).
 *   - lockevent_inc/lockevent_cond_inc: no-ops (CONFIG_LOCK_EVENT_
 *     COUNTS unset — kernel/locking/qspinlock_stat.h's #else no-op
 *     macros; the args are DISCARDED so the stat enums never appear).
 *   - trace_contention_begin/trace_contention_end: no-ops (the
 *     tracepoints — kernel/locking/qspinlock.c:241/:396;
 *     include/trace/events/lock.h).
 *   - IS_ENABLED(x): 0 — the single frozen use is the
 *     CONFIG_QUEUED_SPINLOCKS_TRACE_CONTENDED_RELEASE gate in
 *     queued_spin_unlock (asm-generic/qspinlock.h:152-155) — unset in
 *     the reference .config (the generator's pin); queued_spin_
 *     release_traced: a never-reached declaration stub (its body is
 *     #if'd out of qspinlock.c:107-127 under the same config).
 *   - tracepoint_enabled(x): 0 (kernel/tracepoint.h — the operand of
 *     the dead IS_ENABLED branch).
 *   - virt_spin_lock(l): false — the x86 static key virt_spin_lock_key
 *     has NO enable path with CONFIG_PARAVIRT_SPINLOCKS unset
 *     (grep-verified: arch/x86 has only static_branch_disable sites),
 *     so the frozen qspinlock.c:163 branch never takes the lock; the
 *     mirror omits the call (the 2c record).
 *   - BUILD_BUG_ON: the sizeof(char[1-2*!!c]) classic (the constant
 *     CONFIG_NR_CPUS check).
 *   - __lockfunc/__pure/EXPORT_SYMBOL/__percpu: empty; __always_inline:
 *     always_inline.
 * The x86 queued_fetch_set_pending_acquire (GEN_BINARY_RMWcc btsl asm)
 * is NOT compiled; the GENERIC fetch_or_acquire form is (identical
 * semantics — the 2b record; the mirror models that form).
 */

#define _GNU_SOURCE
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>
#include <stdbool.h>
#include <stdatomic.h>
#include <pthread.h>
#include <time.h>

typedef uint8_t u8;
typedef uint16_t u16;
typedef uint32_t u32;

#if !defined(__BYTE_ORDER__) || __BYTE_ORDER__ != __ORDER_LITTLE_ENDIAN__
#error "the qspinlock union layout requires a little-endian host"
#endif
/* __LITTLE_ENDIAN comes from the host's bits/endian.h (the kernel's
 * uapi defines it identically for the union's #ifdef). */

/* ---- the kernel environment model (citations above) ---- */

#define CONFIG_NR_CPUS 64
#define _Q_PENDING_LOOPS (1 << 9)

typedef struct { int counter; } atomic_t;

#define atomic_read(v) \
	__atomic_load_n(&(v)->counter, __ATOMIC_RELAXED)
#define atomic_set(v, i) \
	__atomic_store_n(&(v)->counter, (i), __ATOMIC_RELAXED)
#define atomic_fetch_or_acquire(val, ptr) \
	__atomic_fetch_or((int *)&(ptr)->counter, (int)(val), __ATOMIC_ACQUIRE)
/* TYPE-ONLY casts (int counter vs the u32 operands — see header). */
#define atomic_try_cmpxchg_acquire(v, old, n) \
	__atomic_compare_exchange_n((int *)&(v)->counter, (int *)(void *)(old), \
				    (int)(n), 0, __ATOMIC_ACQUIRE, __ATOMIC_RELAXED)
#define atomic_try_cmpxchg_relaxed(v, old, n) \
	__atomic_compare_exchange_n((int *)&(v)->counter, (int *)(void *)(old), \
				    (int)(n), 0, __ATOMIC_RELAXED, __ATOMIC_RELAXED)
#define xchg_relaxed(p, v) \
	__atomic_exchange_n((p), (typeof(*(p)))(v), __ATOMIC_RELAXED)

#define WRITE_ONCE(x, val) \
	((void)__atomic_store_n(&(x), (val), __ATOMIC_RELAXED))
#define READ_ONCE(x) \
	__atomic_load_n(&(x), __ATOMIC_RELAXED)

#define barrier() asm volatile("" ::: "memory")
#define smp_wmb() asm volatile("" ::: "memory")
#define smp_rmb() asm volatile("" ::: "memory")
#define smp_mb() __atomic_thread_fence(__ATOMIC_SEQ_CST)
#define smp_store_release(p, v) \
	((void)__atomic_store_n((p), (v), __ATOMIC_RELEASE))

#define cpu_relax() asm volatile("pause" ::: "memory")

#define smp_cond_load_acquire(ptr, cond)				\
	({ typeof(*(ptr)) VAL;						\
	  for (;;) { VAL = READ_ONCE(*(ptr)); if (cond) break;		\
		     smp_rmb(); cpu_relax(); }				\
	  __atomic_thread_fence(__ATOMIC_ACQUIRE); VAL; })
#define smp_cond_load_relaxed(ptr, cond)				\
	({ typeof(*(ptr)) VAL;						\
	  for (;;) { VAL = READ_ONCE(*(ptr)); if (cond) break;		\
		     cpu_relax(); } VAL; })

#define atomic_cond_read_relaxed(v, cond)				\
	({ typeof((v)->counter) VAL;					\
	  for (;;) { VAL = atomic_read(v); if (cond) break;		\
		     cpu_relax(); } VAL; })
#define atomic_cond_read_acquire(v, cond)				\
	({ typeof((v)->counter) VAL;					\
	  for (;;) { VAL = atomic_read(v); if (cond) break;		\
		     cpu_relax(); }					\
	  __atomic_thread_fence(__ATOMIC_ACQUIRE); VAL; })

#define likely(x) __builtin_expect(!!(x), 1)
#define unlikely(x) __builtin_expect(!!(x), 0)
#ifndef __always_inline
#define __always_inline inline __attribute__((always_inline))
#endif
#define __pure
#define __lockfunc
#define EXPORT_SYMBOL(x)
#define __percpu
#define BUILD_BUG_ON(c) ((void)sizeof(char[1 - 2 * !!(c)]))
#define IS_ENABLED(x) 0
#define tracepoint_enabled(tp) 0
struct qspinlock;
static inline void queued_spin_release_traced(struct qspinlock *lock)
{ (void)lock; } /* the body is qspinlock.c:107-127 #if'd out (config). */
#define trace_contention_begin(l, f) do { (void)(l); (void)(f); } while (0)
#define trace_contention_end(l, r) do { (void)(l); (void)(r); } while (0)
#define LCB_F_SPIN 0
#define lockevent_inc(e) do { } while (0)
#define lockevent_cond_inc(e, c) do { (void)(c); } while (0)
#define prefetchw(p) __builtin_prefetch((const void *)(p), 1, 3)
#define virt_spin_lock(l) (false)

#define DEFINE_PER_CPU_ALIGNED(type, name) \
	type name __attribute__((aligned(64)))

/* ---- the per-cpu access model (citations above) ---- */

static _Thread_local int harness_vcpu;
#define smp_processor_id() (harness_vcpu)

static long harness_pcpu_off[8];

#define per_cpu_ptr(ptr, cpu) \
	((typeof(ptr))((char *)(ptr) + harness_pcpu_off[cpu]))
#define this_cpu_ptr(ptr) per_cpu_ptr(ptr, smp_processor_id())
#define __this_cpu_dec(var) ((*this_cpu_ptr(&(var)))--)

/* The frozen fragments (dependency-ordered; provenance.json). */
#include "oracle_generated.h"

/* ================================================================== */
/* The harness: the lock + the virtual cpus + the scenario runner.    */

#define HARNESS_VCPU 8

static struct qnode harness_pcpu_area[HARNESS_VCPU][_Q_MAX_NODES]
	__attribute__((aligned(64)));

static struct qspinlock g_lock = { .val = { .counter = 0 } };

/* per-vcpu critical-section counters (owner-only increments). */
static unsigned long g_cs[HARNESS_VCPU];

/* the max-concurrency gauge (stress invariant: a correct lock keeps
 * the peak at 1). */
static _Atomic int g_in_cs, g_max_cs;

/* the event log (staged scenarios: CS-entry order — the queue's FIFO
 * handoff order, forced by the rendezvous staging). */
static int g_log[64 * 1024];
static int g_log_n;

/* the A-op release flags. */
static int g_flag[HARNESS_VCPU]; /* driver: __atomic store; worker: load */

static FILE *g_dump;
static int g_nodes_on, g_events_on; /* the current scenario's dump flags */

static void cs_enter(void)
{
	int cur = __atomic_add_fetch(&g_in_cs, 1, __ATOMIC_RELAXED);
	int mx = __atomic_load_n(&g_max_cs, __ATOMIC_RELAXED);
	while (cur > mx &&
	       !__atomic_compare_exchange_n(&g_max_cs, &mx, cur, false,
					    __ATOMIC_RELAXED,
					    __ATOMIC_RELAXED))
		; /* mx reloaded by the CAS */
}

static void cs_exit(void)
{
	__atomic_sub_fetch(&g_in_cs, 1, __ATOMIC_RELAXED);
}

static void cs_body(int cpu)
{
	g_cs[cpu]++;
	if (g_log_n < (int)(sizeof(g_log) / sizeof(g_log[0])))
		g_log[g_log_n++] = cpu;
	cs_enter();
	cs_exit();
}

static void *thr_A(void *arg)
{
	int cpu = (int)(long)arg;
	harness_vcpu = cpu;
	queued_spin_lock(&g_lock);
	cs_body(cpu);
	while (!__atomic_load_n(&g_flag[cpu], __ATOMIC_ACQUIRE))
		cpu_relax();
	queued_spin_unlock(&g_lock);
	return NULL;
}

static void *thr_D(void *arg)
{
	int cpu = (int)(long)arg;
	harness_vcpu = cpu;
	queued_spin_lock(&g_lock);
	cs_body(cpu);
	queued_spin_unlock(&g_lock);
	return NULL;
}

static void *thr_B(void *arg)
{
	long pack = (long)arg;
	int cpu = (int)(pack & 0xffff);
	u32 val = (u32)(unsigned long)(pack >> 16);
	harness_vcpu = cpu;
	queued_spin_lock_slowpath(&g_lock, val);
	cs_body(cpu);
	queued_spin_unlock(&g_lock);
	return NULL;
}

static void *thr_L(void *arg)
{
	long pack = (long)arg;
	int cpu = (int)(pack & 0xffff);
	long iters = pack >> 16;
	long i;
	harness_vcpu = cpu;
	for (i = 0; i < iters; i++) {
		queued_spin_lock(&g_lock);
		cs_body(cpu);
		queued_spin_unlock(&g_lock);
	}
	return NULL;
}

/* driver helpers */

static void fail(const char *why)
{
	fprintf(stderr, "ORACLE FAIL: %s\n", why);
	exit(2);
}

/* the real wait with the loud-fail timeout */
static void wait_val(u32 expect)
{
	time_t start = time(NULL);
	for (;;) {
		if ((u32)atomic_read(&g_lock.val) == expect)
			break;
		if (time(NULL) - start > 10)
			fail("W rendezvous timeout");
		cpu_relax();
	}
	fprintf(g_dump, "W 0x%x\n", expect);
}

static void wait_count(int cpu, int cnt)
{
	time_t start = time(NULL);
	for (;;) {
		if (harness_pcpu_area[cpu][0].mcs.count == cnt)
			break;
		if (time(NULL) - start > 10)
			fail("WC rendezvous timeout");
		cpu_relax();
	}
	fprintf(g_dump, "WC %d %d\n", cpu, cnt);
}

int main(int argc, char **argv)
{
	FILE *scen;
	char line[256];
	pthread_t threads[64];
	int nthreads = 0;
	int maxcpu = -1, c, i;

	if (argc != 3) {
		fprintf(stderr, "usage: %s SCENARIOS.txt DUMP.txt\n", argv[0]);
		return 1;
	}
	scen = fopen(argv[1], "r");
	if (!scen)
		fail("cannot open scenarios");
	g_dump = fopen(argv[2], "w");
	if (!g_dump)
		fail("cannot open dump");

	for (c = 0; c < HARNESS_VCPU; c++)
		harness_pcpu_off[c] =
			(char *)&harness_pcpu_area[c][0] - (char *)&qnodes;

	while (fgets(line, sizeof(line), scen)) {
		char *tok;
		char *save = NULL;

		/* strip comment + newline */
		char *hash = strchr(line, '#');
		if (hash)
			*hash = '\0';
		tok = strtok_r(line, " \t\r\n", &save);
		if (!tok)
			continue;

		if (strcmp(tok, "S") == 0) {
			char *name = strtok_r(NULL, " \t\r\n", &save);
			char *nodes = strtok_r(NULL, " \t\r\n", &save);
			char *events = strtok_r(NULL, " \t\r\n", &save);

			/* reset */
			atomic_set(&g_lock.val, 0);
			memset(harness_pcpu_area, 0, sizeof(harness_pcpu_area));
			memset(g_cs, 0, sizeof(g_cs));
			memset(g_flag, 0, sizeof(g_flag));
			__atomic_store_n(&g_in_cs, 0, __ATOMIC_RELAXED);
			__atomic_store_n(&g_max_cs, 0, __ATOMIC_RELAXED);
			g_log_n = 0;
			nthreads = 0;
			maxcpu = -1;
			g_nodes_on = atoi(nodes);
			g_events_on = atoi(events);
			fprintf(g_dump, "S %s\n", name);
			continue;
		}

		if (strcmp(tok, "P") == 0) {
			unsigned v = (unsigned)strtoul(
				strtok_r(NULL, " \t\r\n", &save), NULL, 0);
			atomic_set(&g_lock.val, (int)v);
			continue;
		}
		if (strcmp(tok, "O") == 0) {
			unsigned v = (unsigned)strtoul(
				strtok_r(NULL, " \t\r\n", &save), NULL, 0);
			__atomic_fetch_or((int *)&g_lock.val.counter, (int)v,
					  __ATOMIC_RELAXED);
			continue;
		}
		if (strcmp(tok, "X") == 0) {
			unsigned v = (unsigned)strtoul(
				strtok_r(NULL, " \t\r\n", &save), NULL, 0);
			__atomic_fetch_and((int *)&g_lock.val.counter,
					   ~(int)v, __ATOMIC_RELAXED);
			continue;
		}
		if (strcmp(tok, "Z") == 0) {
			int cpu = atoi(strtok_r(NULL, " \t\r\n", &save));
			int cnt = atoi(strtok_r(NULL, " \t\r\n", &save));
			harness_pcpu_area[cpu][0].mcs.count = cnt;
			continue;
		}
		if (strcmp(tok, "W") == 0) {
			unsigned v = (unsigned)strtoul(
				strtok_r(NULL, " \t\r\n", &save), NULL, 0);
			wait_val((u32)v);
			continue;
		}
		if (strcmp(tok, "WC") == 0) {
			int cpu = atoi(strtok_r(NULL, " \t\r\n", &save));
			int cnt = atoi(strtok_r(NULL, " \t\r\n", &save));
			wait_count(cpu, cnt);
			continue;
		}
		if (strcmp(tok, "F") == 0) {
			int cpu = atoi(strtok_r(NULL, " \t\r\n", &save));
			__atomic_store_n(&g_flag[cpu], 1, __ATOMIC_RELEASE);
			continue;
		}
		if (strcmp(tok, "A") == 0 || strcmp(tok, "D") == 0 ||
		    strcmp(tok, "B") == 0 || strcmp(tok, "L") == 0) {
			int cpu = atoi(strtok_r(NULL, " \t\r\n", &save));
			long extra = 0;
			if (tok[0] == 'B' || tok[0] == 'L')
				extra = strtol(
					strtok_r(NULL, " \t\r\n", &save),
					NULL, 0);
			if (nthreads >= 64)
				fail("too many threads");
			pthread_create(&threads[nthreads++], NULL,
				       tok[0] == 'A' ? thr_A :
				       tok[0] == 'D' ? thr_D :
				       tok[0] == 'B' ? thr_B : thr_L,
				       (void *)(long)((cpu & 0xffff) |
						      (extra << 16)));
			if (cpu > maxcpu)
				maxcpu = cpu;
			continue;
		}
		if (strcmp(tok, "J") == 0) {
			int total = 0;
			int k;
			for (k = 0; k < nthreads; k++)
				pthread_join(threads[k], NULL);
			/* post-state dump */
			if (g_events_on) {
				for (i = 0; i < g_log_n; i++)
					fprintf(g_dump, "E %d\n", g_log[i]);
			}
			if (g_nodes_on) {
				for (c = 0; c <= maxcpu; c++) {
					for (i = 0; i < _Q_MAX_NODES; i++) {
						struct mcs_spinlock *n =
							&harness_pcpu_area[c][i].mcs;
						int ncpu = -1, nidx = -1;
						if (n->next) {
							long off = (char *)n->next -
								(char *)&harness_pcpu_area[0][0];
							ncpu = (int)(off / (long)sizeof(struct qnode) / _Q_MAX_NODES);
							nidx = (int)((off % ((long)sizeof(struct qnode) * _Q_MAX_NODES)) /
								     (long)sizeof(struct qnode));
						}
						fprintf(g_dump,
							"N %d %d %d %d %d %d\n",
							c, i, n->count,
							ncpu, nidx, n->locked);
					}
				}
			}
			for (c = 0; c <= maxcpu; c++) {
				if (g_cs[c])
					total += (int)g_cs[c];
				fprintf(g_dump, "C %d %lu\n", c, g_cs[c]);
			}
			fprintf(g_dump, "T %d %d 0x%x\n", total,
				__atomic_load_n(&g_max_cs, __ATOMIC_RELAXED),
				(unsigned)atomic_read(&g_lock.val));
			continue;
		}
		fprintf(stderr, "ORACLE FAIL: unknown record %s\n", tok);
		return 1;
	}

	fclose(g_dump);
	fclose(scen);
	return 0;
}
