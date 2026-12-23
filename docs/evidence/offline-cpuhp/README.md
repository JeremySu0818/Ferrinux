# CPUHP_SLUB_DEAD lifecycle callbacks (offline)

Part of the `offline` obligation (dependency register, needs
`smp`). The register's work item — "Register lifecycle callbacks
and exercise `__pcs_flush_all_cpu` with populated sheaves" — is
implemented; closure still waits on the smp-cycle `--verify`
harness (see PROGRESS).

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
the `flush` recheck (all-online-CPU drain before node shrink) and
the smp-cycle closure consume this unit.
