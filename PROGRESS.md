# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

The implementation skill now loads through context.py. Run
`python3 tools/tests/context.py --skills` before editing and after staging.
See docs/engineering/context.md for the workspace log and review gates.

Range audits now use tools/tests/audit.py and the whole review scope in
docs/engineering/ferrinux-impl/references/scope.md.

**Active ID `grace`**. M-B.28 (G-4b of
docs/design/rcu-grace-slice.md) landed the callback-invoke machinery:
the C harness runs the frozen rcu_core, rcu_do_batch,
do_batch_check_time, invoke_rcu_core, rcu_check_gp_start_stall and the
tree_plugin.h deferred-QS pair (7 fragments, 86 total); invoke_rcu_core
retired from fail-loud to the RCU_SOFTIRQ raise-bit env model
(g_si_pending; P tail gained the cpu0 columns sw blimit invk qlen);
the new op R is ONE softirq dispatch + the frozen rcu_core on cpu0;
call_rcu's !rcu_is_watching leg became reachable via a watching seam
parameter (the D-op ct env read); rcu_do_batch's batch quantum,
re-queue, blimit recovery (10000->10) and qlen-reset legs are OBSERVABLE
through the new per-op V invoke record (the
trace_rcu_invoke_callback position). Boot: GP resets set
rdp->blimit=DEFAULT_RCU_BLIMIT (tree.c:4327). Corpus grammar hardened:
markers are EXACTLY one-token `# scenario[-gp] NAME` in BOTH parsers
(a wrapped comment silently legacy-reset quantum under the old prefix
test — the corpus-gp DIFF-FAIL root cause); scenarios basic/kick2/
quantum corrected to C-confirmed behavior. Dual corpora byte-identical
x8: 8724 legacy + 1067 GP lines. Mutation probes M1 stop off-by-one,
M2 stop leg dropped, M3 re-raise dropped, M4 qlen reset dropped,
M5 recovery bound, M6 watching raise dropped, M7 invoke order reversed
— all corpus-gp detected, reverted byte-identical. 35 rcu host tests
(4 new G-4b replays: eqs raise, invoke_rcu_core bit, quantum 10/5
split + FIFO V + re-raise, kick blimit recovery + strict advance),
workspace 1778; fmt/clippy clean for rcu+xarray. M-B.27 G-4a FQS
forcing and the M-B.26 G-1 grace machine underlie it; evidence at
docs/evidence/grace/m28-invoke-machinery-20261225.log,
docs/evidence/grace/m27-fqs-forcing-20261225.log and
docs/evidence/grace/m26-grace-machine-20261225.log.

```sh
python3 tools/tests/context.py grace kernel/rcu/tree.c:2868-2932 rust/kernel/rcu/src/gp.rs:1665-1734 rust/kernel/rcu/tests/gp_tests.rs:452-571
```

Keep reclaim, discard and downstream gates open.
Blocked reclaim on grace <grace recheck is reclaim's closure input: its RcuQueue drains now run under the real G-1 machine with G-4a FQS forcing and G-4b callback-invoke machinery live, but the reader-spanning-enqueue retest needs G-2/G-3 PREEMPT_RCU per-task nesting and G-4c rcu_pending/tick; return when grace closes and the reclaim oracle reruns under it>. Grace closure
needs G-2/G-3 (PREEMPT_RCU per-task nesting — scheduler), G-4c
(`rcu_pending`/tick raise sources — the G-4b rcu_core/rcu_do_batch
invoke machinery landed) and the consumer rechecks. IRQ depends on reclaim and flush
needs workers, offline, discard and IRQ. Earlier evidence for smp
(92e231d), offline (8e21dfe), backing (a04ea45), workers (8ccb9f7)
and reclaim retention is historical. Use QEMU 11.1.4 via FERRINUX_QEMU
for boot verification (37ab9f8). The original reclaim-retention and
backing-b3 runs lacked completion sentinels.
