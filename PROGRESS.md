# Current state

**Incomplete.** Linux v7.3.9 at
`d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5` in ../ferrinux-ref/linux.
The x86-64 payload and host models cover different subsets.

**Active ID `smp`** (cycle entry: SlubState, CPU sheaves, node
lists, freelist — real IRQ exclusion, lock order, migration,
atomic retries).

```sh
python3 tools/tests/context.py smp mm/slub.c:448-470 rust/mm/slub/src/lock.rs:1-116 rust/mm/slub/tests/lock_tests.rs:1-80
```

Blocked reclaim on smp <cycle closure needs real IRQ exclusion,
lock order and atomic retries exercised by these callers; return
when the smp gate closes>. Blocked discard on smp <IRQ-exclusion
and lock-order evidence for detach/counter claims; return when
smp exercises these callers>.

Done this session: `smp` locking audit + two caller-level
list_lock/IRQ-balance pins (docs/evidence/smp-locking/, 737c47c).
`ctor` work item: ctors run IN PLACE in the take/
`build_slab_freelist` interleave (slub.c:4503-4508, :3702-3722),
scratch bound + `CtorObjectTooLarge` removed, flat `SlabTable`
backing (docs/evidence/ctor-scratch/, 0dad3d7). `offline` work
item: `slub_cpu_dead`/`slub_cpu_setup` cpuhp callbacks landed —
newest-first registry walk (list_add head-insert,
slab_common.c:257), registration flag set at init_chain step 13,
four pins incl. the list-order mutation check
(docs/evidence/offline-cpuhp/, 180 slub + 1725 workspace, oracle
DIFF-PASS). `smp` barn leg: `barn->lock` spinlock modeled (the
NodeLists pattern) with the `allow_spin` lock/trylock split — the
atomic DECLINE (`None`/`-EBUSY`) reachable through
`__pcs_replace_full_main`; 3 pins incl. mutation check
(`docs/evidence/barn-smp-lock/`, 183 slub + 1728 workspace).

Matrix `reclaim-retention-20261223`: 20/20 cmp PASS but 8/8 boots
ended `portprobe device-drift out of model 0x2` no completion
sentinel — boot gate OPEN (cmp PASS ≠ reached-model); classified
environment-driven (inference-stack host load); commit 2f0cd50's
premature claim corrected forward in
`docs/evidence/reclaim/README.md` (e896036). A drift-free re-run
remains.

Remaining gaps: drift-free matrix completion for the retention
payload claim; grace quiescence; the `context.py --verify`
closure harness (smp cycle closes together); `ctor`/`pool`/
`large` closure waits on `backing`.

Next: `backing` B2 per the new design
(`docs/design/backing-owned-pages.md` — buddy-owned `PageData`
byte window; the 17xorder-3 `BackingPoolExhausted` distinguishing
input; retires the chunk pool; oracle DIFF-PASS gate) — closes
`ctor`'s last wait and gates `pool`/`large`; drift-free matrix
re-run when host load permits; the `--verify` closure harness
(oracle slub-init as the template) still required for smp-cycle
closure; `irq` needs the nolock-alloc family + irq_work infra;
`grace` stays gated on the scheduler/timers/softirq slice
(rcu-callback-slice design §3).

[SLUB evidence](docs/evidence/cache-shrink/README.md) covers the earlier
simulated queue. Grace periods, SMP and all-CPU flush remain unverified.
