# The workers row — the workqueue + deferred-vfree oracle differential

The C-oracle differential for register row **workers** ("kernel/
workqueue and delayed_vfree_work. Demonstrate queued per-CPU
execution, cancellation and completion before teardown."): the frozen
baseline (kernel/workqueue.c core + kernel/workqueue_internal.h +
include/linux/{workqueue,workqueue_types,list,list_hlist,hashtable,
llist}.h + the mm/vmalloc.c deferred-vfree family) compiled VERBATIM
on the host and driven through the SAME scenario corpus as the Rust
production mirrors (`rust/kernel/workqueue/` — the W1 substrate;
`rust/mm/vmalloc/src/vfree.rs` — the W2 consumer).

## Determinism model (how a byte-diff of a threaded primitive works)

There are NO threads on either side. The driver never runs
concurrently with a worker: a worker executes ONLY when the corpus
issues a `W` op (`worker_run` reproduces `worker_thread`'s bookkeeping
around the FROZEN `assign_work`/`process_scheduled_works`/
`process_one_work` — the `manage_workers()` worker-CREATION leg is the
scheduler slice, the shared recorded reduction: the oracle records it
on stderr and continues with the awake worker serving the pool alone,
the pin's `manage_workers() == false` continuation). A `F` flush's
`wait_for_completion` is the driver-rendezvous: it drives the pools
(cpu order) until the FROZEN barrier func completes, fail-loud on no
forward progress. Between ops the model is quiescent, so every dump
after an op is a forced, byte-exact state transition. Addresses never
appear: works/areas/chain-works symbolize and the `work_data` pwq
POINTER is symbolized to its pwq index on both sides (the dumps are
reproducible across ASLR runs).

The corpus additionally enforces the pin's llist-ALIASING contract:
an address is chain-owned until drained (never `V` twice before a
draining `W`) — the oracle self-cycles and the walker asserts on both
sides if violated.

## Files

- `generate_oracle.py` — the frozen-fragment extractor (anchor +
  brace-balance/span/macro/line modes; the ACTIVE-branch must_contain
  pins; the reference-.config pin set: LOCKDEP=0 SMP=1 PREEMPT_RT=0
  DEBUG_OBJECTS=0 DEBUG_LIST=0 SYSFS=1 NUMA=1 NR_CPUS=64, asserted
  against the reference `.config`; `hash_min` intentionally harness-
  provided — bucket placement is unobservable for unique-pointer
  keys).
- `oracle_main.c` — the harness (the kernel-environment model with
  citations, the percpu model (`DEFINE_PER_CPU` → cpu-indexed array;
  `wq->cpu_pwq` the `alloc_percpu(struct pool_workqueue *)` model),
  the boot model (`workqueue_init_early` + `alloc_workqueue("events",
  WQ_PERCPU, 0)` + `create_worker` end states), the lock/irq no-ops
  (single-threaded corpus; the mirror tests its lock witnesses in
  unit), the harness vfree release table (the pin's reduced legs, the
  W2-shared recorded reduction), the scenario runner and the dump
  emitter. Grammar authority (O/D/Q/P/S/R/B record shapes + the
  S/M/A/N/X/Q/V/W/C/F/D/E/R op grammar).
- `scenarios.txt` — the shared corpus (19 scenarios: queue coalescing,
  per-cpu routing, pool FIFO, cancel queued/after-exec, the
  WORK_OFFQ_DISABLE gate + queued grab, flush idle/queued (barrier
  rendezvous)/after-cancel, the in-exec re-queue (`keep_working`
  serves the fresh queue in the SAME drain) and its unarmed
  negative, vfree LIFO drain, the add-time coalesce gate re-arm, the
  cancel-stuck-chain, the nonexistent-area WARN leg, cross-cpu chain
  isolation, flush/disable of the CHAIN work).
- `run.sh` — generate → gcc (-fms-extensions) → oracle →
  `cargo test -p vmalloc --test workqueue_oracle_dump` → byte-diff →
  observations JSONL.
- `observations.py` — the row-specific dump→JSONL converter (the
  context-verifier contract).

## Result

DIFF-PASS: 1931 dump lines byte-identical, 19 scenarios, 3 repeat
runs per side bit-identical (ASLR-independent). The corpus carries
the pin discoveries of the W1/W2 unit derivations (the ADD-TIME
coalescing gate `:3437 !first` + the cancel-stuck chain; the
`:3338`-before-`:3360` in-exec re-queue; the POOL_DISASSOCIATED cpu
leg; the `get_pwq` refcnt 1→2 queue accounting) — every one of them
confirmed a SECOND time through the frozen C path.
