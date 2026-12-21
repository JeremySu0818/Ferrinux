# Dependency audit at d3529e4

The [register](../inventory/dependency-tracking.md) owns status. This note
records the source checks behind its first rows. Compare Linux v7.3.9 from
[provenance](../provenance.md) against the named Rust paths. Scope is the
recent allocator changes and adjacent consumers. Other areas in the
[obligations index](../inventory/08-functional-obligations.md) still need review.

## Reclamation and execution

- Linux mm/slub.c free_slab selects call_rcu for SLAB_TYPESAFE_BY_RCU.
  Only the **slab pages** need this delay. Individual objects may be reused
  earlier. In rust/mm/slub/src, sheaf.rs __slab_free and shrink.rs
  __kmem_cache_do_shrink now reach rcu.rs free_slab_deferred. A sheaf
  callback can re-enter __slab_free through sheaf_flush_unused and
  __kmem_cache_free_bulk. Test callbacks queued during a drain separately.
  See [shrink evidence](../evidence/cache-shrink/README.md).
- rcu.rs drains the entire queue before fallible dispatch. An error can
  strand later callbacks. flush_rcu_free clears ownership before a fallible
  enqueue. Test full queues, mid-batch errors and retries for lost or double
  frees. kernel/rcu/tree.c requires a grace period covering pre-existing
  readers. synchronize_rcu does not guarantee draining all callbacks.
  rust/kernel/rcu accepts injected GpPollState. Revisit rust/lib/xarray
  node release and SLUB when real progress and callback dispatch exist.
- mm/slub.c slab_update_freelist and list_lock protect shared state.
  Exclusive mutable borrows and simulated contention cannot verify IRQ
  interleaving, atomic retries or SMP. defer.rs run_deferred_work calls
  del_all before fallible frees. Audit remaining ownership on failure,
  irq_work_queue delivery and the two RCU drains in deferred_percpu_work_fn.
- Distinguish CPUHP_SLUB_DEAD registration at mm/slub.c:8796 and
  slub_cpu_dead:4255 from flush_all_cpus_locked:4077 and memory offline
  at :8535. flush.rs has the per-CPU helpers. shrink.rs flushes the BSP.
  rust/kernel/workqueue provides INIT_WORK structures. Inspect actual worker
  scheduling and deferred vfree execution before claiming integration.

## Storage and consumers

- Linux mm/slub.c setup_object calls the constructor on the object during
  iteration. slab.rs alloc_from_new_slab uses a 4096-byte temporary after
  output, inuse and freelist writes. Test larger strides, embedded pointer
  placement, constructor writes and failure unwind through sheaf refill.
- pool.rs owns one slab. Check free_pool's direct final release against
  permitted cache flags and outstanding objects. kmalloc_api.rs and large.rs
  lack general buddy byte access. Compare growth and zeroing at the slab
  boundary to mm/slub.c __do_krealloc, including preservation on failure.
- FileStore supports backed opens, yet fs/core/src/dentry_open.rs still
  takes FileTable. Check fs/open.c do_dentry_open, fs/namei.c do_open and
  handle_truncate through both representations. Optional LsmHooks establish
  selected hook ordering only. Trace ACL, credentials, teardown and fd
  ownership against fs/file.c and fs/file_table.c.
- mm/mmap/src/lib.rs uses VmaStore but retains MAX_VMAS scratch arrays.
  slab_mm.rs still indexes bounded slots. Comparing two Rust stores can find
  disagreements but shares algorithmic errors. Use mm/vma.c and
  lib/maple_tree.c for independent range and failure checks.

## Reproduction

Run `python3 -m unittest discover -s tools/tests -p test_dependencies.py`
and `python3 tools/tests/check_docs.py`. From an exported tree, run
`python3 tools/tests/dependencies.py --reopen reclaim` and compare the
changed rows to the read-only query. Check that the register still passes
validation and the constructor and backing entries stay unchanged.
The tests cover cyclic reachability, indirect consumers, reactivation of
closed rows, invalid references, stalled cycles and missing evidence.

The clean index export passed all four graph tests and seven offline
shrink tests. After including the slab-free branch of krealloc, the
reclaim query returned ten IDs including itself. Reopening changed only
that set to recheck. Documentation checks passed before and after.
