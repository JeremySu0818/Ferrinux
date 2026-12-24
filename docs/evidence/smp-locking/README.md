# SMP locking legs of the SLUB slice

Part of the `smp` obligation (dependency register). This record
covers the locking disciplines: IRQ exclusion around node list
operations, the sheaf-lock trylock/blocking split, lock ordering
and the atomic retry loops — closed by the differential acceptance
below (CPU *hotplug execution* remains a live code path with
[`offline`](../../inventory/dependency-tracking.md); this row's
migration gate — per-cpu sheaf/lock identity — is exercised).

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
- `__pcs_replace_full_main` (:5971-6089): the sheaf lock is
  DROPPED around the `alloc_empty:` leg (label :6042, unlock
  :6043 — the pin has NO `SLAB_ALLOC_NO_RECURSE` gate on
  `alloc_from_pcs`'s main-pop :4833-4883, so a self-charging
  cache's nested alloc runs the FAST path and pops this cache's
  main), around the -E2BIG spare flush (:6027) and around the
  main try-flush (:6061 — `__sheaf_flush_main_batch` unlocks
  :2937 around the bulk free and the route returns UNLOCKED).
  Every leg RE-ACQUIRES via `local_trylock` (:6064, :6080) with
  the pin's decline legs (barn_put_empty_sheaf + NULL), and the
  bootstrap/barn-NULL back-offs unlock before returning NULL
  (:5984, :5990) — NULL return means NO re-unlock by the
  caller. The lock window is outcome-live, not inert.

## Model state (Rust)

- `crate::lock::CpuLock` + `SlubState::sheaf_locks` implement the
  per-(cache,cpu) `local_lock` family with real preemption-depth
  and IRQ save/restore accounting — the pin's lock is a member of
  the per-cpu `struct slub_percpu_sheaves` (mm/slub.c:448-453)
  and every `local_*` macro resolves the CURRENT cpu, so
  `sheaf_locks: [[CpuLock; NR_POSSIBLE_CPUS]; CACHE_CAP]`,
  `cpus: [CpuState; NR_POSSIBLE_CPUS]` and `current_cpu`
  (sheaf.rs:868-876) carry the identity; the lock methods
  (sheaf.rs:959-995) resolve `(cache_id, current_cpu)` exactly as
  the pin's `this_cpu_ptr` does. `NodeLists` carries `list_lock`
  with `lock_irqsave`/`unlock_irqrestore` around every partial
  operation.
- Production callers: `free_to_pcs`/`__free_to_pcs_batch`
  (free.rs) decline on contention; `alloc_from_pcs`/
  `alloc_from_pcs_bulk` decline and back off through `barn_put`;
  `sheaf_try_flush_main` implements the do/while retry loop
  (`ret` set after the trylock — the empty-sheaf `true`
  contract); `pcs_flush_all` matches the upstream detach-under-
  lock / flush-unlocked split.
- `__pcs_replace_full_main` (free.rs:313-449, fixed at 5b6fa34
  after the bs37 differential) models the pin's lock contract:
  `Ok(None)` = the sheaf lock is RELEASED (the pin's free_to_pcs
  callers never re-unlock a NULL return), `Ok(Some)` = held,
  `Err` = the caller unwinds; the alloc_empty/flush legs run
  UNLOCKED and re-acquire via trylock with the pin's decline
  legs (barn_put_empty + NULL). `free_to_pcs` (free.rs:195-225)
  entry-trylocks and every free_tests caller asserts the
  contract.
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
- The closure corpus (below): `tools/oracle/smp/scenarios.txt`
  drives the mirror `rust/mm/slub/tests/slub_init_oracle_dump.rs`
  (generic-corpus mode) and the C oracle identically; the P/U
  (lock pre-hold/release) and T (current-cpu switch) records
  exercise decline and migration on both sides.

Gates: 187 `slub` (23 suites) + 1732 workspace tests, `clippy -p
slub --all-targets` clean, host + payload checks green
(2026-12-24).

## Acceptance smp

Reference d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5
Revision f81772985f58e5b277d3594b1ce48ccd76ee06c6
Command tools/oracle/smp/run.sh
Log docs/evidence/smp-locking/verify-smp-closure.log
Gaps none

Upstream mm/slub.c:5971-6089 __pcs_replace_full_main
Implementation rust/mm/slub/src/free.rs:313-432 __pcs_replace_full_main
Consumer rust/mm/slub/src/free.rs:195-225 free_to_pcs

Configuration the smp corpus (tools/oracle/smp/scenarios.txt,
7 scenarios, 7 distinct internal states) drives BOTH sides
unchanged: the frozen pin fragments compiled from the reference
tree (generate_oracle.py) with the harness main's REAL locks
(the C1 local_trylock/spinlock with the IRQ mirror and the
discipline witnesses — acquires, DECLINES, irq_windows,
acq:<class> and nest-pair counters, all in the log's stderr
block per scenario) and the Rust production mirror with
per-(cache,cpu) sheaf locks and the T-switchable current cpu.

IRQ exclusion: the oracle's local_trylock_irqsave/unlock_
irqrestore windows run with the real h_irqs_on mirror (226-235
irq windows per scenario counted); the Rust CpuLock carries the
same save/restore accounting; the S dumps and observations match.

Lock order: declined frees run `__slab_free` list surgery UNDER
the held sheaf lock — the sheaf<-list nesting witnesses (x1/x2/
x5 per scenario); the self-charging install legs witness
sheaf<-barn (acq:barn + the nesting pair) — upstream order, no
inversion on either side.

CPU migration: the T record switches the current cpu; cpu2's
per-cpu pcs and locks then serve allocs/frees while cpu0's
slots sit idle (smp-migrate; the S per-slot records diverge per
cpu and agree C vs Rust), and smp-migrate-decline holds cpu0's
lock (2 declines) while the MIGRATED cpu allocates on its own
UNaffected lock — the per-(cache,cpu) identity of
mm/slub.c:448-453 + this_cpu_ptr, the C3 model leg.

Atomic retries: the P pre-hold makes the frozen trylock fast
paths DECLINE allocs, single frees and the bulk pair exactly as
under contention — the slow-path service route with the sheaf
untouched (smp-decl-*; the decline counters 2/2/2 in the log).

Counterexample (production bug found by this corpus): the
self-charging kmalloc-256 install pair (smp-charge-install =
bs37, smp-charge-barn = bs60). A capacity-28 sheaf is 256 bytes,
so kmalloc-256's own sheaf charging RE-ENTERS alloc_from_pcs of
the SAME cache with no NO_RECURSE gate on the main-pop
(:4833-4883); the pin unlocks at alloc_empty: (:6043) so the
nested alloc POPS main (28→27, install branch 2), while the
pre-fix mirror kept the lock, DECLINED to the slow path and took
install branch 4 — the whole S record diverged. Fix 5b6fa34
(free.rs:313-449, contract above); the legs agree byte-for-byte
after.

Failure the P-hold declines route through the pin's failure
legs: the got_empty trylock decline returns the empty sheaf to
the barn (`barn_put_empty_sheaf`) and the operation continues
via `__slab_free`/slow path with the sheaf untouched; the oracle
asserts per-scenario object conservation and a balanced lock/IRQ
witness state (acquires − releases, no held lock at scenario
end) and the mirror's `Err`/`Ok(None)` contract legs unwind with
the lock RELEASED (11 free_tests call sites assert the entry
trylock + contract; no panic, no leaked object, no error
surface visible to callers — declines are internal).

Constants no new production constants: `NR_POSSIBLE_CPUS` and
`CACHE_CAP` are pre-existing (the harness's `nr_cpu_ids` = 4
matches the model array); the fixture geometry (order-0 seed
pfns 3200-3260, kmalloc-256's 28-slot sheaf =
`SLAB_SHEAF_OBJECTS_OFFSET` + 28·8 = 256 bytes self-charging,
`T 2`) is cross-checked against the pin's `sheaf_capacity`
computation and `calculate_slab_order`.

Internal both sides emit the identical record stream (S per-cpu
sheaf/barn states, O alloc/free identities, P/U/T op echoes) —
byte-identical cmp — and the JSONL internal.path per scenario is
distinct across all 7 scenarios.

External every kmem_cache_alloc/kfree/bulk object identity
matches C vs Rust, including the declined-route slow-path
objects and the split-cpu frees.

Result the row's gate — real IRQ exclusion, lock ordering, CPU
migration and atomic retries — exercised through live
production callers on BOTH sides (the frozen pin fragments
themselves, not a reimplementation); register `smp` flips
work→closed, unblocking `offline`, `workers` and `grace`; 23
`slub` suites + 1732 workspace tests, clippy, host + payload
checks and the boot matrix green at the verified revision.

Boot matrix `smp-closure` (image 622f4c33, xtask verify ok):
20/20 checks reached-model sentinel-complete —
matrix-smp-closure-attempts.txt + matrix-smp-closure.log
(flag2048 retryable TSC pit-fail flake on attempt 1, witness
preserved in the qemu-logs tree).

## Open

- Real multi-CPU EXECUTION: hotplug teardown
  (`__pcs_flush_all_cpu` under `slub_cpu_dead`, the `offline`
  row), irq_work delivery (`irq`), per-CPU workers
  (`workers`) and grace quiescence (`grace`) — these consume the
  per-cpu identity and lock contracts this row closed.

Follow-up leg: the `barn->lock` spinlock with the `allow_spin`
lock/trylock split and the atomic DECLINE
([barn-smp-lock](../barn-smp-lock/README.md), incl. the
`slub_cpu_dead` walk in [offline-cpuhp](../offline-cpuhp/README.md)).
