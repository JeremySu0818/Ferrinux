// SPDX-License-Identifier: GPL-2.0-only
/* Keep the two frozen translation units' kernel environments separate. */
#define main rcu_corpus_main
#include "oracle_main.c"
#undef main

static void boot(void)
{
	if (rcu_state.ncpus)
		return;
	reset_scenario_task(1);
	/* Serialized BSP. Other SLUB CPUs run their work on this domain. */
	rcu_get_root()->qsmaskinitnext = rcu_data.grpmask;
	rcu_state.ncpus = rcu_state.n_online_cpus = 1;
}

void slub_call_rcu(struct rcu_head *head, rcu_callback_t func)
{
	boot();
	call_rcu(head, func);
}

struct rcu_head *slub_pending(void)
{
	return rcu_data.cblist.head;
}

void slub_reader(int enter)
{
	boot();
	if (enter)
		__rcu_read_lock();
	else
		__rcu_read_unlock();
}

int slub_batch(void)
{
	struct rcu_node *root;
	unsigned long before;
	int flags;

	boot();
	root = rcu_get_root();
	before = rcu_data.n_cbs_invoked;
	if (rcu_preempt_depth() > 0)
		rcu_note_context_switch(true);
	if (!rcu_gp_in_progress())
		rcu_accelerate_cbs(root, &rcu_data);
	if (rcu_gp_in_progress() || rcu_gp_init()) {
		flags = rcu_state.gp_flags;
		if (!rcu_gp_fqs_check_wake(&flags) || root->qsmask ||
		    rcu_preempt_blocked_readers_cgp(root))
			return -1;
		rcu_gp_cleanup();
	}
	g_si_pending = 0;
	rcu_core();
	if (g_nocb || g_warn_count || g_dump_blkd || g_kthread || g_dqs)
		abort();
	return rcu_data.n_cbs_invoked - before;
}

static bool reached;
static void mark(struct rcu_head *head)
{
	(void)head;
	reached = true;
}

int slub_barrier(void)
{
	struct rcu_head marker = { .func = mark };
	int total = 0;

	boot();
	reached = false;
	if (!rcu_segcblist_entrain(&rcu_data.cblist, &marker))
		return 0;
	while (!reached) {
		int n = slub_batch();

		if (n <= 0)
			abort();
		total += n;
	}
	return total - 1; /* omit the marker itself */
}
