# Irq-row out-of-slice legs (recorded at M-B.37)

Scope + results: docs/design/irq-recheck.md (§5 + §7). The M-B.37
differential unit landed `kfree_nolock`, the `deferred_percpu_work`
`objects`/`rcu_sheaves` queues and the irq_work-DELIVERY contract
(scripted); these legs stay open and are DEAD-LOUD on both sides
of the oracle (never silently dropped):

- **The batched `kvfree_call_rcu` subsystem** (slub.c:6570-6581
  `defer_kfree_rcu` producer + the `objects_by_rcu` drain leg of
  `deferred_percpu_work_fn` slub.c:6528-6534 →
  `kvfree_call_rcu` slab_common.c:2022 — `KVFREE_RCU_BATCHED`
  def_bool y: kfree_rcu_cpu, the page-cache workers, the
  monitor). Its producer domain — `kfree_call_rcu_nolock`'s
  vmalloc / no-slab / cross-NUMA gates (slab_common.c:1308-1333)
  and the batch caller `kfree_rcu_sheaf` (slab_common.c:1689,
  SLAB_FREE_DEFAULT) — is not an implemented input anywhere in
  the register. The C harness's drain stub is FATAL, rust's
  DeferredWork has no `objs_by_rcu` queue (documented at the
  defer.rs module), and the corpus `W` op's `fail:` fallback is
  FATAL. Closing it needs the kvfree_rcu batching subsystem as
  its own unit.
- **The real `irq_work` machinery** (`irq_work_queue` → the
  llist + raise, the IRQ-exit delivery hook, `irq_work_cancel`/
  `irq_work_sync`). The dpw contract is currently modeled as a
  per-cpu pending flag + the scripted `M` delivery (pending-
  gated: an unqueued `M` runs nothing — pinned in defer_tests
  and by the corpus D columns). The irq_work subsystem port is
  its own future row; `deferred_work_barrier`
  (irq_work_sync × nr_possible_cpu, slub.c:4182-4189) is the
  `flush` row's input, already register-tracked there.
- `kfree_nolock`'s `WARN_ONCE` large_kmalloc leg (virt_to_slab
  miss) is corpus-unreachable (the stack holds only live slab
  objects); rust keeps the leg and defer_tests pins the
  no-free-continue behavior, but the `WARN_ONCE` announcement
  itself awaits the diagnostic reporting substrate (cross-
  cutting, 2088 style).
