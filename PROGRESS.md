# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

**Active ID `offline`** (cycle entry after `smp` closed:
CPUHP_SLUB_DEAD + slub_cpu_dead, `__pcs_flush_all_cpu` with
populated sheaves — now rideable on the per-cpu model).

```sh
python3 tools/tests/context.py offline mm/slub.c:4206-4266 rust/mm/slub/src/flush.rs:104-189 rust/mm/slub/tests/flush_tests.rs:196-315
```

`workers` (workqueue) and `grace` (real quiescence) are newly
actionable (needed only `smp`); `irq` needs `reclaim`, `discard`
needs `reclaim`, `flush` needs `workers offline discard irq`.
Cycle: work offline → workers → irq/discard/reclaim → flush;
`grace` stays gated on the scheduler/timers/softirq slice
(rcu-callback-slice design §3).

`smp` row **CLOSED (this commit)**: the five-cycle differential.
C1 `5d2822b` oracle REAL locks (local_trylock/spinlock + IRQ
mirror, decline + nesting witnesses); C2 `0610e87` percpu-aware
oracle (`h_cpu`/`this_cpu_ptr`/`H_PCS_LOCK`), P/U/T records +
S dump records, mirror + grammar; production fix `5b6fa34`
(the corpus FOUND a live bug: `__pcs_replace_full_main` must
DROP the sheaf lock at the pin's `alloc_empty:`/flush points —
the self-charging kmalloc-256 nested alloc pops main 28→27,
install branch 2; lock contract Ok(None)=released); C3 `fe35a56`
model grows `current_cpu`, per-(cache,cpu) `sheaf_locks` +
`cpus` (mm/slub.c:448-453 `this_cpu_ptr` identity); C4 `f817729`
corpus 7 distinct-state scenarios + `tools/oracle/smp/run.sh`.
Verify log byte-identical C==Rust dumps + oracle witness
counters; matrix `smp-closure` 20/20 sentinel-complete (image
622f4c33, one retryable pit-fail flake). Evidence
`docs/evidence/smp-locking/`.

Earlier: `smp` locking audit (737c47c); `ctor` ctors IN PLACE
(0dad3d7); `offline` cpuhp callbacks + 4 pins (c4e0ac1);
`barn->lock` allow_spin split (f07e37f); `backing` B2-B4
(4fb55e1, f601258, …). `backing` row CLOSED (B5 `a04ea45`):
slab bytes = buddy-owned page window (`PageData`), metadata =
memmap record (`slabmem`), partial chain on `slab_list`
`PARTIAL_NULL` links; chunk pool/`SlabTable`/caps DELETE.
Narrative `docs/evidence/backing-owned-pages/`.

BOOT DRIFT ROOT-CAUSED (37ab9f8, `docs/evidence/qemu-atapi-identify-drift/`): host QEMU 11.1.4 -> 11.2.0 changed ATAPI IDENTIFY words 80/93; the portprobe guard fail-louds correctly. Host untouched: pinned binary at `~/ferrinux-ref/qemu-11.1.4/`; `run_kernel.sh` honors `FERRINUX_QEMU`; every boot gate must set it.

Matrix `reclaim-retention-20261223` + `backing-b3`: cmp PASS
20/20 but NO completion sentinel (drift) — boot gates OPEN;
2f0cd50's premature claim corrected forward in
`docs/evidence/reclaim/README.md`. (B3-image pinned re-run kept as
drift witness: `matrix-backing-b3-pin1114-attempts.txt`.)

Remaining gaps: sentinel-complete matrix for the reclaim
retention run; grace quiescence; `pool`/`large` rechecks ride
their `discard`/`ctor` legs, not `backing`; `registry`
(dynamic cache storage past CACHE_CAP) rides the closed
`backing`.

Next: run the offline context load above, reproduce the gate's
distinguishing case (dead cpu with populated main/spare sheaves
+ barn queues), then extend the differential — the `__pcs_
flush_all_cpu` lock-FREE walk of a dead cpu's pcs (pin :3075-
3093) across the registry walk under `slab_mutex`, per-cpu
states from the C3 model; reload full context at every HEAD
change.

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers the earlier
simulated queue. Grace periods and all-CPU flush remain unverified.
