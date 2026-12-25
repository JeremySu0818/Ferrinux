# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

The implementation skill now loads through context.py. Run
`python3 tools/tests/context.py --skills` before editing and after staging.
See docs/engineering/context.md for the workspace log and review gates.

Range audits now use tools/tests/audit.py and the whole review scope in
docs/engineering/ferrinux-impl/references/scope.md.

**Active ID `grace`**. M-B.27 (G-4a of
docs/design/rcu-grace-slice.md) landed FQS forcing + the watching-snap
scan: the C harness runs the frozen rcu_gp_fqs, force_qs_rnp,
rcu_watching_snap_save/recheck/in_eqs/stopped_since and the REAL
rcu_force_quiescent_state (the g_fqs fail-loud seam retired — the
call_rcu_core kick sets RCU_GP_FLAG_FQS, P-observable); new F (fqs
wake + round) and D (context_tracking counter env, bit0) ops, per-cpu
watching_snap/ct P columns, the seam column became n_force_qs, and
resched_cpu/irq_work_queue_on/rcu_initiate_boost joined the fail-loud
set. gp.rs mirrors them. 4 new scenarios: idle EQS save-credits (odd
rdps stay un-noted), recheck credits a progressed ODD watcher
(snap!=current, not parity), never-changing counters are NEVER
credited (C stays gated), and the production kick sets the FQS flag
that one F round clears. Dual corpora byte-identical x8: 5832 legacy
+ 553 GP lines. Mutations M1 in_eqs parity flip, M2
stopped_since->always-false, M3 dropped FQS-flag clear all detected in
corpus-gp only; gp.rs reverted byte-identical. 31 rcu host tests
(4 new FQS), workspace 1774; fmt/clippy clean for rcu+xarray. The
M-B.26 G-1 grace machine (frozen gp_init/cleanup/note/qs, 7 tests,
xarray env-global machine) underlies it; evidence at
docs/evidence/grace/m27-fqs-forcing-20261225.log and
docs/evidence/grace/m26-grace-machine-20261225.log.

```sh
python3 tools/tests/context.py grace kernel/rcu/tree.c:2765-2854 rust/kernel/rcu/src/gp.rs:1286-1370 rust/kernel/rcu/tests/gp_tests.rs:252-360
```

Keep reclaim, discard and downstream gates open.
Blocked reclaim on grace <grace recheck is reclaim's closure input: its RcuQueue drains now run under the real G-1 machine with G-4a FQS forcing live, but the reader-spanning-enqueue retest needs G-2/G-3 PREEMPT_RCU per-task nesting and G-4b rcu_pending/rcu_core/rcu_do_batch; return when grace closes and the reclaim oracle reruns under it>. Grace closure
needs G-2/G-3 (PREEMPT_RCU per-task nesting — scheduler) and G-4b
(`rcu_pending`/`rcu_core`/`rcu_do_batch` invoke integration, then the
consumer rechecks). IRQ depends on reclaim and flush
needs workers, offline, discard and IRQ. Earlier evidence for smp
(92e231d), offline (8e21dfe), backing (a04ea45), workers (8ccb9f7)
and reclaim retention is historical. Use QEMU 11.1.4 via FERRINUX_QEMU
for boot verification (37ab9f8). The original reclaim-retention and
backing-b3 runs lacked completion sentinels.
