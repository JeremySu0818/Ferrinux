# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

The implementation skill now loads through context.py. Run
`python3 tools/tests/context.py --skills` before editing and after staging.
See docs/engineering/context.md for the workspace log and review gates.

Range audits now use tools/tests/audit.py and the whole review scope in
docs/engineering/ferrinux-impl/references/scope.md.

**Active ID `grace`**. M-B.29 (G-4c of
docs/design/rcu-grace-slice.md) landed the tick and its raise
sources: the C harness runs the frozen rcu_sched_clock_irq,
rcu_pending, rcu_flavor_sched_clock_irq (PREEMPT_RCU=y variant),
check_cpu_stall and rcu_stall_kick_kthreads (5 fragments, 91
total); the new op S <cpu> <user> is ONE scheduler tick on that
cpu (S, not T — T is the legacy entrain op); the P tail gained the
9th column tick (cpu0's ticks_this_gp — zeroed ONLY by the note's
new-GP leg; gp_init notes cpu0's rdp in place with need_qs FALSE).
The pin's rcu_seq_current (rcu.h:145-148) is RAW (no state-bit
mask — the first masked mirror was caught BOTH directions by the
corpus); the flavor hook always reports an immediate rcu_qs under
env depth 0 (user flag inert); pending legs A/B/E are observed
with R consumes between raised ticks (each raise an observable
0→1); LEG D's restempty is a tail deref (watches unaccelerated
NEXT) — __call_rcu's own accelerate drains NEXT so no scenario
staging reaches it — pinned by a construction-level unit test;
check_cpu_stall is inert at jiffies 0 and the printers are the
fail-loud stall_print seam. Probes P1-P8 all detected (P5 via the
seam panic, P8 via the unit — the two documented observation
classes), reverted byte-identical. 4 new scenarios (20 markers)
and 5 tests; dual corpora byte-identical x8: 8724 legacy + 1386 GP
lines; 40 rcu host tests, workspace 1783; fmt/clippy clean for
rcu+xarray. M-B.28 G-4b invoke machinery, M-B.27 G-4a FQS forcing
and the M-B.26 G-1 grace machine underlie it; evidence at
docs/evidence/grace/m29-tick-sources-20261225.log,
docs/evidence/grace/m28-invoke-machinery-20261225.log,
docs/evidence/grace/m27-fqs-forcing-20261225.log and
docs/evidence/grace/m26-grace-machine-20261225.log.

```sh
python3 tools/tests/context.py grace kernel/rcu/tree.c:2729-2756 rust/kernel/rcu/src/gp.rs:1810-1926 rust/kernel/rcu/tests/gp_tests.rs:610-727
```

Keep reclaim, discard and downstream gates open.
Blocked reclaim on grace <grace recheck is reclaim's closure input: its RcuQueue drains now run under the real G-1 machine with G-4a FQS forcing, G-4b callback-invoke machinery and G-4c rcu_pending/tick raise sources live, but the reader-spanning-enqueue retest needs G-2/G-3 PREEMPT_RCU per-task nesting; return when grace closes and the reclaim oracle reruns under it>. Grace closure
needs G-2/G-3 (PREEMPT_RCU per-task nesting — the newly
registered `task` row) and the G-4d consumer rechecks (the G-4c
tick/raise sources landed). IRQ depends on reclaim and flush
needs workers, offline, discard and IRQ. Earlier evidence for smp
(92e231d), offline (8e21dfe), backing (a04ea45), workers (8ccb9f7)
and reclaim retention is historical. Use QEMU 11.1.4 via FERRINUX_QEMU
for boot verification (37ab9f8). The original reclaim-retention and
backing-b3 runs lacked completion sentinels.
