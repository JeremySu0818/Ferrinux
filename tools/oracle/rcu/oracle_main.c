// SPDX-License-Identifier: GPL-2.0-only
/*
 * M-B.21c RCU callback-slice oracle harness — the environment model
 * that lets the FROZEN baseline segcblist + call_rcu-enqueue
 * fragments (generate_oracle.py, out/frag_*.h) compile and run on the
 * host, driven by the shared corpus (out/corpus.txt).
 *
 * The determinism model here is SIMPLE (unlike the spinlock oracle's
 * rendezvous): the corpus is a CONCRETE op script, the system is
 * single-threaded, so every state dump is byte-exact by construction.
 * The Rust side (rust/kernel/rcu/tests/oracle_dump.rs) replays the identical
 * script through the mirror; run.sh diffs the dumps (x8 repeats).
 *
 * ENVIRONMENT MODEL (each entry cites the baseline it models):
 *  - READ_ONCE/WRITE_ONCE: the ACCESS_PRIVATE volatile pattern (the
 *    spinlock-oracle model).
 *  - smp_mb: __atomic_thread_fence(SEQ_CST) (barrier.h).
 *  - local_irq_save/restore + irqs_disabled_flags: the caller's irq
 *    state arrives via g_caller_irqs per op (tree.c:3181's
 *    `local_irq_save(flags)` capture; the frozen call_rcu_core's
 *    :3072 `irqs_disabled_flags(flags)` gate reads it back).
 *  - this_cpu_ptr(&rcu_data) -> &g_rcu_data (the single-CPU per-cpu
 *    model; the design §4 this_cpu seam).
 *  - struct rcu_data: ONLY the fields the frozen enqueue path names
 *    (tree.h: cblist, qlen_last_fqs_check :213, n_force_qs_snap :216,
 *    blimit :218, mynode, grpmask). GP-machinery fields are the GP
 *    slice's.
 *  - struct rcu_node: gp_seq + cbovldmask (the two fields the frozen
 *    rcu_gp_in_progress/check_cb_ovld/poll fragments name); the same
 *    fake node is both rdp->mynode and rcu_get_root().
 *  - rcu_state: gp_seq/expedited_sequence/n_force_qs (the fields the
 *    frozen fragments name). At this phase gp_seq == 0 — the baseline
 *    pre-first-GP value — so the frozen rcu_gp_in_progress is FALSE
 *    and check_cb_ovld takes its qovld_calc <= 0 early return (the
 *    :3142 "Early boot wildcard value").
 *  - rcu_scheduler_active = RCU_SCHEDULER_INACTIVE (0) — the phase
 *    premise of the __call_rcu_common early-boot branch WARNs.
 *  - rcu_is_watching() = true (the boot CPU in kernel context — the
 *    invoke_rcu_core gate never fires; the GP-slice dynticks model
 *    replaces this at its slice).
 *  - cpu_is_offline/smp_processor_id: the single online boot CPU.
 *  - rcu_async_should_hurry: the FROZEN !CONFIG_RCU_LAZY inline
 *    (rcu.h:532) — returns false.
 *  - enable_rcu_lazy: the FROZEN-definition it stands for (the
 *    tree.c:3230 `#define enable_rcu_lazy false` under !RCU_LAZY).
 *  - The GP-MACHINERY SEAM (design §3 — never entered by any corpus
 *    scenario at the reference qhimark=10000 except the explicit
 *    synthetic-kick scenarios, where the C stubs' counters vs the
 *    mirror's guard-flag are compared): note_gp_changes,
 *    rcu_accelerate_cbs_unlocked, rcu_force_quiescent_state,
 *    invoke_rcu_core count branches; call_rcu_nocb counts (must
 *    remain 0 — rcu_rdp_is_offloaded is the frozen tree_plugin.h
 *    function and reduces to false via the frozen
 *    rcu_segcblist_is_offloaded's IS_ENABLED(CONFIG_RCU_NOCB_CPU) ==
 *    0 path).
 *  - WARN_ON_ONCE: per-callsite counted ONCE (the WARN count is
 *    dumped); debug_rcu_head_queue is the FROZEN !DEBUG_OBJECTS
 *    variant (returns 0); pr_err/mem_dump_obj/kasan/tracepoints/
 *    lockdep/RCU_LOCKDEP_WARN/RCU_NOCB_LOCKDEP_WARN: no-ops (the
 *    tracepoints are runtime-gated observation hooks; the lockdep
 *    assertions are diagnostics whose arguments are discarded).
 *  - ULONG_CMP_LT/GE: the wrapping signed-difference semantics of the
 *    baseline macros (minmax.h) — the typecheck() debug half is
 *    dropped.
 *  - atomic_t/atomic_inc_return: only reachable through the dead
 *    double-free branch (debug_rcu_head_queue == 0).
 *  - qhimark: the tree.c:422 `static long qhimark =
 *    DEFAULT_RCU_QHIMARK;` model at the DEFAULT (the module_param
 *    0444 write path is never exercised). qovld_calc: 0 (the early
 *    return). DEFAULT_MAX_RCU_BLIMIT: tree.c:419.
 */

#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdbool.h>

/* ---- the environment model (citations above) ---- */

typedef long long ll_t; /* printf casts only */
typedef unsigned char u8; /* linux/types.h (the segcblist flags field) */

#define WRITE_ONCE(x, val)                                                   \
	({ *(volatile __typeof__(x) *)&(x) = (val); })
#define READ_ONCE(x)                                                         \
	({                                                                     \
		const volatile __typeof__(x) *__p = &(x);                      \
		*__p;                                                          \
	})
#define smp_mb() __atomic_thread_fence(__ATOMIC_SEQ_CST)
#define likely(x) __builtin_expect(!!(x), 1)
#define unlikely(x) __builtin_expect(!!(x), 0)
#define barrier() __atomic_thread_fence(__ATOMIC_ACQUIRE)
#define typecheck(a, b) 1
#define ULONG_CMP_LT(a, b) ((long)((a) - (b)) < 0)
#define ULONG_CMP_GE(a, b) ((long)((a) - (b)) >= 0)
#define IS_ENABLED(cfg) 0
#define TPS(x) x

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
#define raw_lockdep_assert_held_rcu_node(rnp) ((void)0)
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

typedef struct { int counter; } atomic_t;
#define atomic_inc_return(a) (++(a)->counter)

/* ---- the frozen fragments (generate_oracle.py) — first the layout
 * types (the environment structs below name them) ---- */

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
#define irqs_disabled_flags(f) (!!(f))
#define cpu_is_offline(c) (false)
#define smp_processor_id() (0)
static inline bool rcu_is_watching(void) { return true; }
#define this_cpu_ptr(p) (&g_rcu_data)
#define enable_rcu_lazy false /* the tree.c:3230 !RCU_LAZY define */

#define DEFAULT_RCU_QHIMARK 10000  /* tree.c:421 */
#define DEFAULT_MAX_RCU_BLIMIT 10000 /* tree.c:419 */
static long qhimark = DEFAULT_RCU_QHIMARK; /* tree.c:422 model */
static long qovld_calc; /* 0: the check_cb_ovld early return */

#define RCU_SCHEDULER_INACTIVE 0
static int rcu_scheduler_active = RCU_SCHEDULER_INACTIVE;

struct rcu_node {
	unsigned long gp_seq;      /* the root-node counter (poll) */
	unsigned long cbovldmask;  /* check_cb_ovld */
};
static struct rcu_node g_rnp; /* BOTH mynode and rcu_get_root() */
#define rcu_get_root() (&g_rnp)

static struct rcu_state_env {
	unsigned long gp_seq;               /* rcu_gp_in_progress */
	unsigned long expedited_sequence;   /* poll_full */
	unsigned long n_force_qs;           /* call_rcu_core kick */
} rcu_state;

struct rcu_data {
	struct rcu_segcblist cblist;
	struct rcu_node *mynode;
	unsigned long grpmask;
	long qlen_last_fqs_check;  /* tree.h:213 */
	unsigned long n_force_qs_snap; /* tree.h:216 */
	long blimit;               /* tree.h:218 */
};
static struct rcu_data g_rcu_data;

/* The GP-machinery seam stubs (design §3). Counters dumped; the
 * corpus's only kick-firing scenarios are the synthetic qlen ones,
 * and the dump compares the counters vs the mirror's guard flag. */
static int g_note_gp, g_accel_unlocked, g_fqs, g_invoke_core, g_nocb;
static void note_gp_changes(struct rcu_data *rdp)
{
	(void)rdp; g_note_gp++;
}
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
#include "frag_rcutree_enqueue.h"
#include "frag_call_rcu_core.h"
#include "frag_call_rcu_common.h"
#include "frag_call_rcu.h"

/* ---- the corpus driver + the dump emitter ---- */

#define POOL 512
static struct rcu_head pool[POOL];

static void reset_scenario(void)
{
	memset(&g_rcu_data, 0, sizeof(g_rcu_data));
	memset(pool, 0, sizeof(pool));
	g_warn_count = 0;
	g_note_gp = g_accel_unlocked = g_fqs = g_invoke_core = g_nocb = 0;
	g_caller_irqs = false;
	g_rnp.gp_seq = 0;
	g_rnp.cbovldmask = 0;
	rcu_state.gp_seq = 0;
	rcu_state.expedited_sequence = 0;
	rcu_state.n_force_qs = 0;
	qhimark = DEFAULT_RCU_QHIMARK;
}

static void cb_a(struct rcu_head *h) { (void)h; }
static void cb_b(struct rcu_head *h) { (void)h; }

/* The list under test is g_rcu_data.cblist (E/I/U reach it through
 * the frozen call_rcu path; T/A/C/M/N/X address it directly). */
static struct rcu_segcblist *lst(void) { return &g_rcu_data.cblist; }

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
		int id = (int)(p - pool);
		for (int i = 0; i < 4; i++)
			if (found[i] < 0 && s->tails[i] == &p->next)
				found[i] = id + 1;
		k++;
		if (k > POOL) { fprintf(stderr, "chain cycle\n"); exit(2); }
	}
	memcpy(out, found, sizeof(found));
}

static void dump_state(int i, const char *op, int ret)
{
	struct rcu_segcblist *s = lst();
	int b[4];

	bounds(b);
	printf("O %d %c %lld %lld %lld %lld %lld %d %d %d %d %d %llu %llu %d %d %d\n",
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
	struct rcu_head *p = s->head;
	if (!p) {
		printf(" -");
	} else {
		for (; p; p = p->next)
			printf(" %d:%d", (int)(p - pool),
			       p->func == cb_a ? 0 : (p->func == cb_b ? 1 : 2));
	}
	printf("\n");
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
	f = fopen(argv[1], "r");
	if (!f) {
	 perror("corpus");
		return 1;
	}
	while (fgets(line, sizeof(line), f)) {
		char op[16];
		long long a = 0, bb = 0, c = 0;
		int nf;

		line[strcspn(line, "\n")] = 0;
		if (!line[0])
			continue;
		if (line[0] == '#') {
			printf("%s\n", line);
			if (strncmp(line, "# scenario", 10) == 0)
				reset_scenario();
			op_i = 0;
			continue;
		}
		nf = sscanf(line, "%15s %lld %lld %lld", op, &a, &bb, &c);
		int ret = -1;

		if (strcmp(op, "W") == 0) {
			g_rcu_data.qlen_last_fqs_check = (long)a;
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
			g_rnp.gp_seq = (unsigned long)a;
			rcu_state.expedited_sequence = (unsigned long)bb;
			rcu_segcblist_advance(lst());
		} else if (strcmp(op, "C") == 0) {
			struct rcu_gp_seq gs;

			gs.norm = (unsigned long)a;
			gs.exp = (nf >= 3) ? (unsigned long)bb
					   : RCU_GET_STATE_NOT_TRACKED;
			ret = rcu_segcblist_accelerate(lst(), &gs);
		} else if (strcmp(op, "M") == 0) {
			struct rcu_segcblist t;

			rcu_segcblist_init(&t);
			rcu_segcblist_merge(&t, lst());
			rcu_segcblist_merge(lst(), &t);
		} else {
			fprintf(stderr, "unknown op: %s\n", op);
			return 1;
		}
		dump_state(op_i, op, ret);
		op_i++;
	}
	fclose(f);
	if (g_nocb || g_invoke_core || g_fqs) {
		fprintf(stderr, "BAD: nocb=%d invoke=%d fqs=%d\n", g_nocb,
			g_invoke_core, g_fqs);
		return 3;
	}
	if (g_accel_unlocked != g_note_gp) {
		fprintf(stderr, "BAD: accel %d != note_gp %d (gp_in_progress\n"
			"must be FALSE at this phase)\n", g_accel_unlocked,
			g_note_gp);
		return 3;
	}
	return 0;
}
