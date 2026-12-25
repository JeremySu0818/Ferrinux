# Dependency closure

This is the authoritative register of known dependency work. It covers
audited paths, not all of Linux. See [PLAN](../../PLAN.md) for the update
rule. New findings belong here. Keep long explanations and logs in linked
records. A row names a consumer and the prerequisites it needs for closure.
Use `python3 tools/tests/dependencies.py ID` to preview consumers and
`python3 tools/tests/dependencies.py --reopen ID` to invalidate that set.
Review IDs against the actual call graph. No file change detector can
infer every semantic dependency.

`recheck` means changed input or newly available integration to review first.
`work` has a feasible next operation, even inside a cycle. `wait` requires
an unresolved ID. `closed` requires all inputs closed and a repository-relative
evidence file covering integration, configuration and consumer checks.
Keep closed rows for future invalidation. A dash means no recorded input
or proof. IDs are stable. Separate prerequisites with spaces.

| ID | State | Needs | Affected path and required check | Proof |
|---|---|---|---|---|
| ctor | recheck | backing | alloc_from_new_slab and sheaf refill. Remove 4096-byte scratch limit, verify constructor ordering and failure unwind before committing freelist state. | docs/evidence/ctor-scratch/README.md |
| reclaim | recheck | grace discard | RcuQueue, flush_rcu_free and sheaf callbacks. Preserve pending work and ownership on overflow, callback failure and requeue. | docs/evidence/reclaim/README.md (M-B.34 recheck LANDED: synchronize_rcu now returns the dispatched count (the rcu_do_batch return leg, tree.c:2684) retiring the mirror's snapshot-echo drift; rc-quantum-carry/edge pin the DONE-prefix blimit split (X 10/3/0, 10/1/0) from the reclaim side with conflict R-1 (harness no-merge fixture precondition, even-pfn reseed); probes P-A/P-B/P-C all DETECTED; all obligation legs keep their unit pins; corpus 2193->4390 prefix-preserved; the row closes with the grace/discard cycle) |
| discard | recheck | reclaim smp | __slab_free, barn flush and shrink. Retest flagged and plain caches, failed detach, page reuse and counters through actual callers. | docs/evidence/reclaim/README.md (M-B.35 recheck LANDED: historical free/shrink units + the rc-bulk-defer-drain leg re-pass unchanged; corpus now crosses the quantum with MIXED kinds — rc-quantum-mixed (X 10/2/0, pending 12) and rc-quantum-interleave (kind transition INSIDE the quantum batch, P=16, X 10/6/0); audit correction R-1 (nested-advance already pinned the uniform wrong-arm class; the big-batch kind shortcut was the corpus-inert one — PROBE-CONFIRMED VACUOUS on 8 scenarios then DETECTED by interleave); probes P-A/P-B2/P-C/P-D all DETECTED, production diff ZERO; shrink call legs stay unit-pinned — no shrink op in the grammar, recorded slice boundary) |
| grace | recheck | smp task | kernel/rcu, SLUB and XArray. Replace injected progress with real quiescence and test a reader spanning enqueue. | docs/evidence/grace/m29-tick-sources-20261225.log (M-B.26 G-1 + M-B.27 G-4a + M-B.28 G-4b + M-B.29 G-4c landed the real gp machine, FQS/watching-snap forcing, the rcu_core/rcu_do_batch/invoke_rcu_core callback-invoke machinery with the softirq raise bit, and the tick raise sources rcu_sched_clock_irq/rcu_pending/check_cpu_stall; M-B.30 G-4d(i) xarray call_rcu end-to-end, M-B.31 the task-row reader state, M-B.32 the G-2/G-3 blocked-reader machinery and M-B.33 G-4d(ii) the slub RcuQueue machine binding (machine-shape replay + model upgrade to seq_snap stamps and DONE-gated blimit quanta, head-built byte identity on slub-init/backing/reclaim, reader-spanning-enqueue observed in corpus-task) have landed; the row now closes with its cycle partners (reclaim, discard) running under the full machine; earlier detail in docs/evidence/grace/m28-invoke-machinery-20261225.log, docs/evidence/grace/m27-fqs-forcing-20261225.log and docs/evidence/grace/m26-grace-machine-20261225.log) |
| task | recheck | smp | task_struct storage, current-task access and the per-task rcu_read_lock_nesting + rcu_read_unlock_special fields. The per-task state prerequisite of the grace row's G-2/G-3 reader machinery; establish task identity, migration-safe fields and reader nesting transitions through real callers. | docs/evidence/task/m31-corpus-task-20261225.log (M-B.31 landed the sched.h:951-954 field block + the frozen tree_plugin.h reader pair + the current/pool model over the corpus-task differential (predictions P1-P5 verified, probes clamp-union-dswap detected); closure review belongs to the grace recheck that consumes it — the G-2 block path and G-3 rcu_read_unlock_special landed on top of this storage in M-B.32) |
| smp | closed | - | SlubState, CPU sheaves, node lists and freelist. Exercise real IRQ exclusion, lock ordering, CPU migration and atomic retries. | docs/evidence/smp-locking/README.md |
| irq | recheck | smp reclaim | kfree_nolock and deferred_percpu_work. Connect irq_work delivery, drain object and RCU queues, test requeue and contention. | - |
| workers | closed | smp | kernel/workqueue and delayed_vfree_work. Demonstrate queued per-CPU execution, cancellation and completion before teardown. | docs/evidence/review-8ccb9f7/README.md |
| offline | closed | smp | CPUHP_SLUB_DEAD and slub_cpu_dead. Register lifecycle callbacks and exercise __pcs_flush_all_cpu with populated sheaves. | docs/evidence/offline-cpuhp/README.md |
| flush | recheck | workers offline discard irq | pcs_flush_all, kmem_cache_shrink and memory offline. Verify all online CPUs drain before node shrink, and dead CPUs are handled separately. | - |
| backing | closed | - | Buddy and SlabTable. Replace bounded chunk and metadata pools with owned page storage. Verify mapping, fallback and release under pressure. | docs/evidence/backing-owned-pages/README.md |
| registry | work | backing | kmem_cache, the all-slabs/cache lists and kmem_cache_create. Replace the bounded CACHE_CAP registry array with dynamic cache storage. Verify creation, iteration, destruction and counts beyond the cap. | docs/design/backing-owned-pages.md |
| large | recheck | backing discard | kmalloc_large, kzalloc, kcalloc, krealloc and kfree. Verify zeroing, copy, old allocation on failure and charge reversal across size classes. | - |
| pool | recheck | backing ctor discard | BackedObjectPool. Audit direct free_pool release, cache flags, multi-slab growth, exhaustion and reuse. | - |
| files | recheck | pool grace | SlabFileTable, FileStore, fd growth, dentry names and final fput. Exercise reference transfer, release and stale handles through VFS. | - |
| policy | recheck | files | Cred and LSM callbacks in permission, open and truncate. Integrate real credentials, ACLs, fsnotify and denial cleanup. | - |
| vmas | recheck | pool grace | SlabMmStruct and VmaStore. Replace fixed index and scratch arrays with Maple Tree semantics. Verify splits, failure, accounting and TLB effects. | - |
| dispatch | recheck | files policy vmas | Syscall entry, devtmpfs and process address spaces. Exercise the migrated stores from actual userspace and compare pinned outcomes. | - |

## Audit basis

- [Allocation and consumers](foundations.md), [locking](slub-locking-audit.md)
  and [shrink evidence](../evidence/cache-shrink/README.md). For the
  `reclaim` / `discard` cycle, sheaf callbacks can bulk-free objects,
  triggering another deferred slab release. Verify both directions.
- [Source comparison and remaining limits](../engineering/dependency-audit.md).
  [Earlier subsystem records](08-functional-obligations.md) remain in scope.
  Promote actionable dependencies as their callers are traced.
