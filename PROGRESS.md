# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

**Active ID `reclaim`** (cycle entry after `workers` closed:
RcuQueue, `flush_rcu_free` and the sheaf callbacks — the retention
obligation that `irq`/`discard` (and through them `flush`)
require; the workqueue substrate closed this commit serves the
`deferred`/`kfree_rcu` scheduling legs).

```sh
python3 tools/tests/context.py reclaim mm/slub.c:3024-3093 rust/mm/slub/src/rcu.rs:74-190 rust/mm/slub/tests/rcu_tests.rs:1-52
```

Cycle state: `grace` (needs smp ✓) is actionable but gated on the
scheduler/timers/softirq slice (rcu-callback-slice design §3);
`irq` needs `reclaim`; `discard` needs `reclaim`; `flush` needs
`workers(done) offline(done) discard irq`. `registry` (needs
backing ✓) stays queued.

`workers` row **CLOSED (this commit)**: differential on the FROZEN
workqueue core + the mm/vmalloc.c deferred-vfree family (124
fragments; oracle tooling `018bc33`, converter `b0bd030`; corpus
19 scenarios, 19 distinct outcomes; W1 `a8fef4a` substrate + W2
`a2364e6` consumer). Legs: per-cpu routing + pool FIFO,
add-time coalescing (llist aliasing + first-add schedule gate),
cancel queued/after-exec/disable-gate/stuck-chain, flush barrier
rendezvous (idle/queued/after-cancel/chain-work), the in-exec
re-queue (`keep_working`), cross-cpu chain isolation, the
nonexistent-WARN leg. `--verify workers` green at `b0bd030`; DIFF-
PASS 1931 lines byte-identical; matrix `workers-closure` 20/20
(image 87ed0193 — production src unchanged since, lineage
carries). No production bug: the model matched the pin first try.
The worker-kthread/unbound/BH/rescuer legs stay the scheduler
slice (fail-loud recorded). Evidence `docs/evidence/
workqueue-oracle/`.

`offline` row **CLOSED** (`8e21dfe`): differential on the FROZEN
`slub_cpu_dead`/`__pcs_flush_all_cpu` (C1 `4dd8f2e` oracle: cpuhp
fragment family, CAPTURED cpuhp registration, LIVE call_rcu FIFO +
W-FIFO record, D/R corpus ops; C2 `522fc4e` corpus 6 distinct-state
legs + `tools/oracle/offline/run.sh`). Drain legs: populated
main/spare flush-retain + flush-free, rcu_free call_rcu handoff,
per-cpu isolation, idempotence, newest-first W walk order; the
drain executes on the UNPLUGGING cpu. `--verify offline` green at
522fc4e. Evidence `docs/evidence/offline-cpuhp/`.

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

Next: run the reclaim context load above. `reclaim` is a
`recheck` row — the landed rcu.rs models `call_rcu` FIFO with the
RCU_QUEUE_CAP 32 bound (fail-loud overflow, retention on rejected
enqueue/failed callback — "upstream neither can fail"); the gate
is "Preserve pending work and ownership on overflow, callback
failure and requeue." Verify the model against the pin's
`rcu_free_sheaf` :6121 / `rcu_free_sheaf_nobarn` :3024 /
`rcu_free_slab` :3548 / `free_slab` :3554 legs (the offline row's
W-FIFO already exercises the nobarn handoff — the CLOSED offline/smp
differentials are inputs, prior proof is historical: re-verify the
retention legs and the flush_rcu_free consumer through the live
caller); the docs/evidence/reclaim README already corrects the
2f0cd50 overclaim — close the remaining sentinel-matrix drift as
its boot gate allows. Reload full context at every HEAD change.
