# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

**Active ID `workers`** (cycle entry after `offline` closed:
kernel/workqueue + delayed_vfree_work — the queued per-CPU
execution, cancellation and completion the smp/offline closures
unblocked; the `vfree_deferred` wq is the landed consumer).

```sh
python3 tools/tests/context.py workers mm/vmalloc.c:3408-3445 rust/kernel/workqueue/src/lib.rs:1-119 rust/kernel/workqueue/tests/work_tests.rs:1-52
```

Cycle state: `grace` (needs smp ✓) is actionable but gated on the
scheduler/timers/softirq slice (rcu-callback-slice design §3);
`irq` needs `reclaim`; `discard` needs `reclaim`; `flush` needs
`workers offline(done) discard irq`. `registry` (needs
backing ✓) stays queued.

`offline` row **CLOSED (this commit)**: differential on the FROZEN
`slub_cpu_dead`/`__pcs_flush_all_cpu` (C1 `4dd8f2e` oracle: cpuhp
fragment family, CAPTURED cpuhp registration, LIVE call_rcu FIFO +
W-FIFO record, D/R corpus ops; C2 `522fc4e` corpus 6 distinct-state
legs + `tools/oracle/offline/run.sh`). Drain legs: populated
main/spare flush-retain + flush-free, rcu_free call_rcu handoff,
per-cpu isolation, idempotence, newest-first W walk order; the
drain executes on the UNPLUGGING cpu (a drafting probe proved the
current-cpu fast path re-enters the dead cpu's sheaf otherwise).
`--verify offline` green at 522fc4e; production src UNCHANGED
since the `smp-closure` matrix image (622f4c33, 20/20) — lineage
carries. No production bug: the model matched the pin first try.
Evidence `docs/evidence/offline-cpuhp/`.

`smp` row **CLOSED** (`92e231d`): real IRQ exclusion, lock order,
migration and atomic retries accepted by differential; the corpus
FOUND the bs37 lock-window production bug (fixed `5b6fa34`);
per-(cache,cpu) sheaf locks (C3 `fe35a56`); oracle REAL locks
(`5d2822b`) + percpu grammar (`0610e87`); matrix `smp-closure`
20/20. Evidence `docs/evidence/smp-locking/`.

Earlier: `backing` CLOSED (`a04ea45`, buddy-owned backing, pool/
caps DELETE); `ctor` in-place (`0dad3d7`); cpuhp callbacks
(c4e0ac1); `barn->lock` (`f07e37f`). BOOT DRIFT root-caused
(37ab9f8): pinned QEMU at `~/ferrinux-ref/qemu-11.1.4/`, every
boot gate sets `FERRINUX_QEMU`.

Matrix `reclaim-retention-20261223` + `backing-b3`: cmp PASS
20/20 but NO completion sentinel (drift) — boot gates OPEN;
2f0cd50's premature claim corrected forward in
`docs/evidence/reclaim/README.md`. (B3-image pinned re-run kept as
drift witness: `matrix-backing-b3-pin1114-attempts.txt`.)

Remaining gaps: sentinel-complete matrix for the reclaim
retention run; grace quiescence; `pool`/`large` rechecks ride
their `discard`/`ctor` legs, not `backing`; `registry`
(dynamic cache storage past CACHE_CAP) rides closed `backing`.

Next: run the workers context load above; the mismatch is recorded
in workqueue/src/lib.rs SCOPE — ONLY the INIT_WORK init subset
lands; the queue_work/worker-pool machinery (kernel/workqueue.c)
never ran a work item. Reproduce the distinguishing case: the
first schedule_work caller — the vfree_atomic leg
(mm/vmalloc.c:3408-3445, `vfree_deferred` llist_add +
`queue_work` on the per-cpu wq) then worker execution draining
`delayed_vfree_work` into vfree, cancel_work/flush leg, teardown
completion (KEV/workqueue teardown — flush_workqueue semantics).
Check the landed substrates first (rust/lib/llist, the
vfree_deferred struct in mm/vmalloc, defer.rs llist discipline);
reload full context at every HEAD change.

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers the earlier
simulated queue. Grace periods and all-CPU flush remain unverified.
