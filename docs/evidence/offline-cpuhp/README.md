# CPUHP_SLUB_DEAD lifecycle callbacks (offline)

Part of the `offline` obligation (dependency register, needs
`smp`). The register's work item — "Register lifecycle callbacks
and exercise `__pcs_flush_all_cpu` with populated sheaves" — is
implemented and CLOSED by the differential acceptance below.

## Upstream branch (pin v7.3.9)

`kmem_cache_init` ends with
`cpuhp_setup_state_nocalls(CPUHP_SLUB_DEAD, "slub:dead",
slub_cpu_setup, slub_cpu_dead)` (mm/slub.c:8796-8797).
`slub_cpu_dead(cpu)` (:4255-4266) takes `slab_mutex`, walks
`list_for_each_entry(s, &slab_caches, list)` — `list_add`
head-inserts (mm/slab_common.c:257), so the visit order is
NEWEST-created-first — and for each `cache_has_sheaves(s)` cache
calls `__pcs_flush_all_cpu(s, cpu)` (:3075-3093, no lock: the CPU
is not executing). `slub_cpu_setup(cpu)` (:4206-4253) returns 0 at
`node_isset(nid, slab_barn_nodes)` — always true here because
`slab_barn_nodes = {0}` (`for_each_node_state(N_MEMORY)`,
:8757-8761) and `cpu_to_node(cpu)` ≡ 0 (single-node convention).

## Reproduced mismatch (before)

`before-no-driver-callers.log` (git grep at HEAD e896036):
`slub_cpu_dead`/`slub_cpu_setup` existed ONLY in two comment
lines declaring the cpuhp caller "out of slice" —
`__pcs_flush_all_cpu` had zero production callers, so a CPU-death
event drained nothing: populated dead-CPU sheaves (main objects,
spare memory, `rcu_free` batching) were never returned to the
slabs, freed, or deferred.

## Fix

- `flush.rs`: `slub_cpu_dead(state, model, zonelist, cpu)` walks
  the cache registry ids DESCENDING (creation order ascending =
  list order descending), calling `__pcs_flush_all_cpu` per cache;
  the `cache_has_sheaves` gate is the callee's entry
  `sheaf_capacity == 0` check (the convention the module header
  already records). Fails loud (`SlubCpuhpNotRegistered`) before
  the registration exists; `slab_mutex` exclusion is the
  `&mut SlubState` discipline.
- `slub_cpu_setup(_cpu)`: the `node_isset` early-return branch is
  the whole function in this configuration — Ok, no state. The
  barn-install loop behind it is the multi-node path (recorded
  with the NUMA wiring).
- Registration: init_chain step 13 sets
  `SlubState::cpuhp_slub_dead_registered` (the modeled
  `cpuhp_setup_state_nocalls` side effect; the cpuhp core's
  dispatch is out of the window). Doc sites updated in
  init_chain (module list, kmem_cache_init step 13) and free.rs.
- Model-only failure semantics (upstream cannot fail): a bounded
  queue error mid-walk aborts with newer caches drained, the
  failing cache's slots intact (no-loss retention — each slot
  clears only after its handoff succeeds), older caches untouched
  — documented on the function, not hidden.

## Tests

`rust/mm/slub/tests/flush_tests.rs`:
`slub_cpu_dead_drains_every_cache_newest_first` (two sheaf caches
+ one capacity-0 cache, per-cpu[1] main/spare/rcu_free populated:
all drained — main retained empty, spare freed+cleared, rcu_free
deferred+cleared, slab `inuse` back to the rcu-held object; the
RCU pending queue shows cache B's handoff BEFORE cache A's — the
list-order pin), `slub_cpu_dead_before_registration_fails_loud`
(zero side effects, then dispatches after the flag),
`slub_cpu_dead_out_of_range_cpu_flushes_nothing` (bounds check
pre-mutation), `slub_cpu_setup_noop_single_node`;
`init_chain_tests::ic5_full_chain_registry` pins the flag set
after `kmem_cache_init`.

Pin discrimination: `mutation-ascending-walk-fails.log` — flipping
the walk to ascending makes
`slub_cpu_dead_drains_every_cache_newest_first` FAIL (queue order
a,b), confirming the newest-first pin is not decorative.

## Gates

`after-offline-cpuhp-slub.log` (180 slub),
`after-offline-cpuhp-workspace.log` (1725 workspace), fmt +
clippy `-p slub` clean, `tools/oracle/slub-init/run.sh`
DIFF-PASS (1670 lines) — the init-chain step-13 addition
preserves the frozen-fragment differential (2026-12-23).

## Open

The payload-side hotplug driver (cpu core issuing the callbacks)
and the multi-node `slub_cpu_setup` barn loop stay out of slice;
the `flush` recheck (all-online-CPU drain before node shrink)
consumes this unit.

## Acceptance offline

Reference d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5
Revision 522fc4e1c6f4dccc09e0c5221fc737e2d7c42ece
Command tools/oracle/offline/run.sh
Log docs/evidence/offline-cpuhp/verify-offline-closure.log
Gaps none

Upstream mm/slub.c:4255-4266 slub_cpu_dead
Implementation rust/mm/slub/src/flush.rs:104-136 __pcs_flush_all_cpu
Consumer rust/mm/slub/src/flush.rs:176-189 slub_cpu_dead

Configuration the offline corpus (tools/oracle/offline/
scenarios.txt, 6 scenarios, 6 distinct internal states) drives
BOTH sides unchanged: the frozen pin fragments compiled from the
reference tree (generate_oracle.py — now including the cpuhp
family: `__rcu_free_sheaf_prepare`, `rcu_free_sheaf_nobarn`,
`__pcs_flush_all_cpu` :3075-3093, `slub_cpu_dead` :4255-4266)
with the harness main's captured
`cpuhp_setup_state_nocalls(CPUHP_SLUB_DEAD)` registration (the
real `slub_cpu_dead` behind the D record) and its LIVE call_rcu
FIFO (cap = the model's `RCU_QUEUE_CAP` 32; no advance op — the
callbacks stay pending, the W FIFO is the handoff witness), and
the Rust production mirror whose D executor drives the PRODUCTION
`slub_cpu_dead` (registration armed by the mirror's init-chain
step 13 — the model's `cpuhp_slub_dead_registered`).

Lifecycle registration: the corpus's init chain is the FROZEN
`kmem_cache_init` — its :8797 registration call is captured by the
harness stub; the mirror's init_chain step 13 arms the production
gate; a D before registration fails loud on both sides (oracle
abort / the `SlubCpuhpNotRegistered` flush_tests pin).

Counterexample the drain legs are outcome-live: with the dead
cpu2's kmalloc-256 at main PARTIAL + spare FULL, `D 2` flushes and
RETAINS main (`__pcs_flush_all_cpu` :3081 — main keeps the emptied
sheaf), flushes + `free_empty_sheaf`-frees + CLEARS spare, and
after the R promotion (the pin's `__kfree_rcu_sheaf`
:6216-6224 FULL-spare transition, the family itself the irq
row's) hands the rcu_free sheaf to `call_rcu` (the W record —
`W nobarn kmalloc-256 28`). A corpus-drafting probe PROVED the
drain's executing-cpu identity matters: leaving the CURRENT cpu
on the dead cpu2 made the flush frees re-enter the just-drained
cpu2 sheaf through the current-cpu `free_to_pcs_bulk` fast path
(main landed at 1); real teardown executes on the UNPLUGGING cpu,
so every drain leg runs `T 0` first — cpu0's S pair then absorbs
the flushed objects while cpu2 drains to (0, -1), and
offline-dead-othercpu shows cpu1's drain leaving cpu2's populated
(3, 28) slots UNTOUCHED (per-cpu isolation). offline-walk-order
seeds TWO caches (kmalloc-512 created after kmalloc-256): the W
FIFO order 512-then-256 IS the newest-first `slab_caches` walk
(`list_add` head-insert — mirror id-descending), byte-equal.

Failure the R seed against an rcu_free-busy or not-FULL-spare
slot aborts fail-loud (observed in drafting); `D cpu` beyond
`nr_cpu_ids` aborts (mirror: `CpuOutOfRange` checked before any
mutation); the model-only Err family (`SlubCpuhpNotRegistered`,
`RcuQueueOverflow`) is pinned in flush_tests — upstream cannot
fail there (recorded; the mid-walk abort retains the failing
cache's slots).

Internal both sides emit the identical record stream (Q/V/L/N/S
state + the new W FIFO + the O/D/R/T echoes) — byte-identical
cmp; the JSONL internal.path per scenario is distinct across all
6 scenarios (drain routes visible in the S per-(cache,cpu) pairs
and the W order).

External every kmem_cache_alloc/kfree object identity (O records)
and every D/R/T echo match C vs Rust; the drain returns objects
through `__kmem_cache_free_bulk` (the pin's batch free — sheaf
bypass semantics identical on both sides, conservation checks
green after each D).

Constants no new production constants: the harness `H_RCU_CAP`
= the existing `RCU_QUEUE_CAP` 32 (mm/slub.c's unbounded queue is
the recorded model bound); the fixture geometry (order-0 seeds
3200..3310, the 28-slot kmalloc-256/512 sheaf charge) is the
bs-grid profile cross-checked against the pin's
`calculate_sheaf_capacity`.

Result the row's gate — lifecycle callbacks REGISTERED (frozen
registration captured on the C side, the model flag on the Rust
side) and `__pcs_flush_all_cpu` EXERCISED WITH POPULATED SHEAVES
(populated main/spare drain, rcu_free handoff, isolation,
idempotence, walk order) through the production caller on both
sides; register `offline` flips work→closed. Production source is
UNCHANGED since the `smp-closure` image (git diff f817729..HEAD
over rust/mm/slub/src empty) — the boot-matrix lineage (20/20
sentinel-complete, image 622f4c33) carries; only tooling/tests
changed for this row.
