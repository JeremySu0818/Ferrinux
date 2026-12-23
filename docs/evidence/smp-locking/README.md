# SMP locking legs of the SLUB slice

Part of the `smp` obligation (dependency register). This record
covers the locking disciplines: IRQ exclusion around node list
operations, the sheaf-lock trylock/blocking split, lock ordering
and the atomic retry loops. CPU migration remains open with
[`offline`](../../inventory/dependency-tracking.md) and real
grace quiescence with `grace`.

## Upstream branches audited (pin v7.3.9)

- `__slab_free` (mm/slub.c:5801-5905): the cmpxchg loop
  (:5817-5855) speculatively acquires `spin_lock_irqsave(&n->list_lock)`
  (:5850) when the free can change list membership; a single
  unlock covers `add_partial(n, slab, ADD_TO_TAIL)` (:5886,
  :5889), the no-manipulation early return (:5869-5872) and the
  `slab_empty` path (`remove_partial` :5898, unlock :5902,
  `discard_slab` :5904).
- `pcs_flush_all` (:3048-3073): `local_lock` only around the
  spare/rcu_free detach; unlock at :3063; the spare flush/free,
  the `call_rcu` handoff and `sheaf_flush_main` run UNLOCKED.
- The sheaf fast paths use `local_trylock` and decline:
  `free_to_pcs` :4850/:4794, `alloc_from_pcs` :5225-; the
  blocking `local_lock` appears only in the flush/defer sites
  (:2951, :3053, :4140, :5225, :5288).

## Model state (Rust)

- `crate::lock::CpuLock` + `SlubState::sheaf_locks` implement the
  per-cache `local_lock` family with real preemption-depth and
  IRQ save/restore accounting; `NodeLists` carries `list_lock`
  with `lock_irqsave`/`unlock_irqrestore` around every partial
  operation.
- Production callers: `free_to_pcs`/`__free_to_pcs_batch`
  (free.rs) decline on contention; `alloc_from_pcs`/
  `alloc_from_pcs_bulk` decline and back off through `barn_put`;
  `sheaf_try_flush_main` implements the do/while retry loop
  (`ret` set after the trylock — the empty-sheaf `true`
  contract); `pcs_flush_all` matches the upstream detach-under-
  lock / flush-unlocked split.
- Lock order: the sheaf lock is never taken under `list_lock`
  (the `NodeLists` helpers lock fully internally, so no caller
  window exists from which the inversion could run); nested
  sheaf→list acquisition happens in the alloc slow path refills
  (upstream order). Section-window difference recorded: upstream
  holds `list_lock` across the whole `__slab_free` section, the
  model per list operation — externally equal single-threaded
  ([locking audit](../../inventory/slub-locking-audit.md)).
- The cmpxchg retry loop is first-iteration-only single-threaded
  (recorded); the trylock retry loops are live and declined by
  tests.

## Tests

- `rust/mm/slub/tests/lock_tests.rs`: primitives (contention,
  preemption depth, irqsave restore-when-off, unlock discipline,
  nesting).
- `free_tests`: `sf11` (free fast-path decline), `sf12`
  (bulk-alloc and try-flush decline + the retry loop), and the
  two caller-level list-lock pins:
  - `smp_slab_free_add_partial_balances_list_lock_and_irq` —
    the `kmem_cache_free` pfmemalloc slow path on a full slab
    lands it at the partial TAIL (upstream :5886) and closes the
    IRQ-exclusion window: list lock released, saved interrupt
    state restored, sheaf trylock balanced, preempt depth back
    to 0.
  - `smp_add_partial_overflow_via_caller_keeps_locks_balanced` —
    the model-only CAP=64 boundary (upstream list is unbounded)
    fails loud through the same caller with the list unmutated
    and both locks balanced (the merge-before-list order matches
    :5828-before-:5886).
- `sheaf_tests`, `slab_tests` (`nl1`), `defer_tests`: the other
  lock-discipline pins listed in the audit rows.

Gates: 174 `slub` + 1719 workspace tests, `cargo fmt --check`,
`clippy -p slub --all-targets -D warnings` (2026-12-23).

## Open

- Real multi-CPU execution and CPU migration (`offline`,
  `workers`), the `context.py --verify` acceptance harness, and
  grace quiescence (`grace`) — the cycle closes together.

Follow-up leg: the `barn->lock` spinlock with the `allow_spin`
lock/trylock split and the atomic DECLINE
([barn-smp-lock](../barn-smp-lock/README.md), incl. the
`slub_cpu_dead` walk in [offline-cpuhp](../offline-cpuhp/README.md)).
