# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

The implementation skill now loads through context.py. Run
`python3 tools/tests/context.py --skills` before editing and after staging.
See docs/engineering/context.md for the workspace log and review gates.

Range audits now use tools/tests/audit.py and the whole review scope in
docs/engineering/ferrinux-impl/references/scope.md.

**Active ID `grace`**. M-B.26 (G-1 of
docs/design/rcu-grace-slice.md) replaced the injected GP progress
with the frozen grace-period machine on BOTH sides: the C harness
(tools/oracle/rcu/oracle_main.c) runs the pinned rcu_gp_init,
rcu_gp_cleanup, __note_gp_changes, rcu_check_quiescent_state,
rcu_report_qs_* and call_rcu_core bodies; rust/kernel/rcu/src/gp.rs
mirrors them and the call_rcu GP-kick seam is now the real
request/kick body. Dual corpora via run.sh: 5832 legacy dump lines
(kick_fires_synthetic stamps change, the recorded stub→real
observable) + 377 GP dump lines (gp-basic, two-gen, spurious,
early-report, mid-spurious, quiet-nokick, qs-then-enqueue,
kthread-cpu-qs) all byte-identical x8; fail-loud seams silent.
Resolved from frozen sources: every cpu needs TWO quiescence events
per GP (the __note_gp_changes new-GP leg re-arms
cpu_no_qs.b.norm — design §6 FIRST-RUN). Mutations M1 first-Q
report, M2 endval+1, M3 guard `>=` all detected. New
gp_tests.rs (7 machine-transition tests) + call_rcu guard tests on
the real machine: 27 crate host tests pass. xarray, the only
external call_rcu consumer, now passes an env-global XA_GP_STATE
machine; its 41 tests and 21410-line oracle stay byte-identical.
Earlier reclaim M-B.25
evidence is at docs/evidence/reclaim/m25-callback-pressure-20261225.log
(byte-identical 2193-line dumps x8); SLUB/workqueue history at
docs/evidence/review-8ccb9f7/.

```sh
python3 tools/tests/context.py grace kernel/rcu/tree.c:1269-1335 rust/kernel/rcu/src/gp.rs:1100-1135 rust/kernel/rcu/tests/gp_tests.rs:146-185
```

Keep reclaim, discard and downstream gates open.
Blocked reclaim on grace <grace recheck is reclaim's closure input: its RcuQueue drains now run under the real G-1 machine, but the reader-spanning-enqueue retest needs G-2/G-3 PREEMPT_RCU per-task nesting and G-4 FQS/dynticks + rcu_core/rcu_do_batch; return when grace closes and the reclaim oracle reruns under it>. Grace closure
needs G-2/G-3 (PREEMPT_RCU per-task nesting — scheduler) and G-4
(FQS/dynticks, rcu_core/rcu_do_batch). IRQ depends on reclaim and flush
needs workers, offline, discard and IRQ. Earlier evidence for smp
(92e231d), offline (8e21dfe), backing (a04ea45), workers (8ccb9f7)
and reclaim retention is historical. Use QEMU 11.1.4 via FERRINUX_QEMU
for boot verification (37ab9f8). The original reclaim-retention and
backing-b3 runs lacked completion sentinels.
