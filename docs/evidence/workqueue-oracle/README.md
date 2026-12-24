# The workers row — workqueue + deferred-vfree oracle differential (workers)

Part of the `workers` obligation (dependency register, needs
`smp`). The register's work item — "kernel/workqueue and
delayed_vfree_work. Demonstrate queued per-CPU execution,
cancellation and completion before teardown." — is implemented (W1
`a8fef4a`, W2 `a2364e6`) and CLOSED by the differential acceptance
below.

## Upstream branch (pin v7.3.9)

`vfree_deferred` (mm/vmalloc.c:313) is a `DEFINE_PER_CPU` pair
(`llist + work_struct`, `INIT_WORK(&p->wq, delayed_vfree_work)`
:5551). `vfree_atomic(addr)` (:3424-3439) takes `raw_cpu_ptr`, then
`if (addr && llist_add((struct llist_node *)addr, &p->list))
schedule_work(&p->wq)` — the node IS the area address (llist
aliasing) and only the FIRST add of an empty chain schedules.
`delayed_vfree_work` (:3408-3415) `container_of`s back,
`llist_del_all` + `llist_for_each_safe` → `vfree(llnode)` — the
LIFO drain. `schedule_work` = `queue_work(system_percpu_wq, …)` :
kernel/workqueue.c `queue_work_on` :2501 → `__queue_work` :2331
(test-and-set `WORK_STRUCT_PENDING` coalescing, per-cpu pool +
`get_pwq` refcount, `insert_work` :2276 `list_add_tail` FIFO) →
`worker_thread` → `process_scheduled_works` → `process_one_work`
:3295 (PENDING cleared BEFORE `func`). Cancel:
`try_to_grab_pending` :2136 / `__cancel_work` :4543;
`cancel_work_sync`, `disable_work`/`enable_work` (the
`WORK_OFFQ_DISABLE` gate); flush: `insert_wq_barrier` :3974 +
`wq_barrier_func` `complete()` — `wait_for_completion` is the
completion-before-teardown leg.

## Reproduced mismatch (before)

`rust/kernel/workqueue/src/lib.rs` SCOPE recorded it: only the
`INIT_WORK` init subset landed; the `queue_work`/worker-pool
machinery never ran a work item — `schedule_work` from the landed
`vfree_deferred` consumer had nothing to drain into. Owner:
register row `workers`.

## Fix

- **W1 `a8fef4a`** `rust/kernel/workqueue/src/pool.rs` (1877
  lines): `WorkqueueState` — the `system_percpu_wq` substrate
  (`WorkqueueStruct`, per-cpu `WorkerPool`s, the pwq/worker web),
  `queue_work_on`/`__queue_work`/`insert_work`, the worker drain
  `worker_run` → `assign_work`/`process_scheduled_works`/
  `process_one_work`, `try_to_grab_pending`/`cancel_work(_sync)`/
  `enable_work`/`disable_work`, `flush_work` with the
  `insert_wq_barrier` completion. The `manage_workers` worker-
  CREATION leg is the scheduler slice — recorded-and-suppressed
  (documented reductions, never silent).
- **W2 `a2364e6`** `rust/mm/vmalloc/src/vfree.rs`:
  `VfreeDeferredState` — per-cpu `vfree_deferred` instances,
  `vfree_atomic`'s ALIASED-llist first-add gate (the pin's
  `(llist_node *)addr` aliasing reproduced: the node pointer IS
  the area), `delayed_vfree_work`'s LIFO `llist_del_all` drain
  through the production `vfree()`, the `vbq_init` legs.

## Tests

`cargo test -p vmalloc` (8) + `-p workqueue` (9 + 3) + the closure
mirror `mm/vmalloc/tests/workqueue_oracle_dump.rs` (1) green; the
W1/W2 unit suites pin the constants (work_tests
`no_pool_value`: `WORK_OFFQ_POOL_SHIFT` 21, `WORK_STRUCT_NO_POOL`
`0xFFFFFE00000`), the layout (`work_struct_layout`: 32/8), the
queue/cancel/flush returns and the lock witnesses.

## Gates

Host `cargo check --workspace --exclude kernel-x86_64` and payload
`cargo check -p kernel-x86_64 --target x86_64-unknown-none` clean;
clippy + rustfmt clean on the closure files; boot matrix
`workers-closure` **20/20** sentinel-complete
(`matrix-workers-closure.log`, `matrix-workers-closure-attempts.txt`
— all 8 models attempts=1, image `dist/ferrinux-mb1-x86_64.bin`
sha256 87ed0193…, built at `018bc33` which carries W1/W2; the
later `b0bd030` touched tooling only — lineage carries).

## Open

Worker-kthread creation/management (`manage_workers`, the
idle-timeout reaper), unbound pools + `wq_unbound` workers, the
BH pool, rescuers and `destroy_workqueue` remain the
scheduler/kthread slice (shared with `grace`); every such leg is
fail-loud in the substrate (`WorkqueueError`, the harness stderr
records), never a silent success. The `flush` recheck consumes
this row's execution substrate.

## Acceptance workers

Reference d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5
Revision b0bd03058dec2902c6dfbc58f0a6ad8034240cb3
Command tools/oracle/workqueue/run.sh
Log docs/evidence/workqueue-oracle/verify-workers-closure.log
Gaps none

Upstream mm/vmalloc.c:3408-3445 vfree_atomic
Implementation rust/mm/vmalloc/src/vfree.rs:166-216 vfree_atomic
Consumer rust/kernel/workqueue/src/pool.rs:1255-1344 process_one_work

Configuration the corpus (tools/oracle/workqueue/scenarios.txt, 19
scenarios) drives BOTH sides unchanged: 124 FROZEN fragments
(kernel/workqueue.c core + workqueue_internal.h + include/linux
workqueue/workqueue_types/list/hashtable/llist headers + the
mm/vmalloc.c deferred-vfree family) compiled verbatim from the
reference tree under the config pins LOCKDEP=0 SMP=1 PREEMPT_RT=0
DEBUG_OBJECTS=0 DEBUG_LIST=0 SYSFS=1 NUMA=1 NR_CPUS=64 (asserted
against the reference `.config`), the harness environment model
(atomics via GCC builtins, locks/irqs as no-ops — the corpus is
single-threaded — NO threads either side: a worker executes ONLY
on `W` ops reproducing `worker_thread` bookkeeping around the
frozen assign/process legs; the `F` flush `wait_for_completion`
is the driver-rendezvous that drives the pools in cpu order,
fail-loud on no progress), the boot model
(`workqueue_init_early` + `alloc_workqueue("events", WQ_PERCPU,
0)` + `create_worker` end states) and the Rust production mirror
(`WorkqueueState` + `VfreeDeferredState`) driven by the SAME
corpus via `workqueue_oracle_dump.rs`.

Counterexample the corpus legs are pin-discriminating, each a
distinct observable outcome (19 distinct across 19 scenarios):
queue-coalesce-drain shows the second `Q` of a queued work
returning 0 with the Q worklist UNCHANGED (`test_and_set
WORK_STRUCT_PENDING`); vfree-rearm shows the ADD-TIME coalescing
gate — the second `V` of a still-queued address makes `llist_add`
return false so NO `schedule_work` runs (the chain grows only
after a `W` empties it — `:3437` is add-time, not queue-time, a
first-pass drafting mutation proved the distinction);
requeue-in-exec vs requeue-not-armed shows the in-exec re-queue
landing in the SAME drain via `keep_working` (`W` returns 2 vs
1); vfree-cancel-stuck shows `C` of the CHAIN work `vq<cpu>` with
a NON-EMPTY chain failing to grab (`try_to_grab_pending` on an
executing/queued chain work leaves the list STUCK — no drain);
flush-queued shows the barrier rendezvous (`P` flush_color 1)
completing only when the worker REACHES `wq_barrier_func`.

Failure the nonexistent-address `V` takes the pin's WARN leg (the
`N` echo + `B` `nonexistent_warn` increment, not a silent drop);
a foreign pwq word is `WorkqueueError::ForeignPwq`, the
`WARN_ON(!list_empty(&work->entry))` (`:2407`) leg is
`AlreadyLinked`; a `queue` onto a disabled work shows the
`clear_pending_if_disabled`/`WORK_OFFQ_DISABLE` gate (returns
false, no link); the suppressed spawn leg and the flush
rendezvous FAIL LOUD (oracle stderr / no-progress abort) rather
than fake progress.

Internal both sides emit the identical O/D/Q/P/S/R/B record
stream, byte-identical cmp; the JSONL internal.path per scenario
is distinct across all 19. The `D` records decompose each work's
`work_data` (initial NO_POOL `000fffffe00000`, queued lo4 `5`,
the pwq POINTER symbolized to its table index — ASLR-free); `Q`
is the pool worklist FIFO, `P` the pwq accounting (the `get_pwq`
refcnt 1→2 on queue), `S` the pool/worker bookkeeping (boot idle
flags `c`, the post-exec `id<cpu>` CPU_OFFQ id), `R` the per-cpu
deferred chains walked newest-first through the aliasing, `B` the
release counters.

External every op return matches C vs Rust byte-for-byte:
queue_work 1/0 (fresh/coalesced), worker_run executed counts,
cancel 1/0, disable/enable, flush completion witnesses, the
`vfree_atomic` first-add gate echoes, the area/raw registrations
and the `B` freed_areas/freed_pages counters — the consumer-
visible behavior of the vmalloc leg through the production
workqueue caller.

Constants no new production constants at closure: the W1/W2
values are the pinned ones (`WORK_STRUCT_*` flags `:27-34`,
`WORK_OFFQ_POOL_SHIFT` 21 / `WORK_STRUCT_NO_POOL` `0xFFFFFE00000`
`:61-107`, `WORKER_IDLE` 1<<2 / `WORKER_PREP` 1<<3,
`WQ_NAME_LEN`/`WQ_ID` from the frozen workqueue.c enum — the
harness must NOT redefine them); the fixture geometry (4-cpu
model, pool/pwq/worker tables) is the corpus's; `hash_min` is
intentionally harness-provided (bucket placement is unobservable
for unique-pointer keys).

Result the row's gate — QUEUED PER-CPU EXECUTION (`queue_work_on`
per-cpu routing, pool FIFO, `worker_run` drains, cross-cpu chain
isolation), CANCELLATION (cancel-queued/-after-exec, the
disable-gate + queued grab, the stuck-chain leg) and
COMPLETION BEFORE TEARDOWN (`flush_work` idle/queued/after-cancel
barrier completions, flush/disable of the CHAIN work, the release
counters settled before teardown) through the LIVE consumer chain
`vfree_atomic` → `schedule_work` → worker exec →
`delayed_vfree_work` → `vfree` — demonstrated on the FROZEN pin
and the production mirrors: DIFF-PASS 1931 dump lines
byte-identical, 19 scenarios, 3 bit-identical repeats per side,
`--verify workers` green at this revision; matrix
`workers-closure` 20/20 (image 87ed0193, production src unchanged
since — lineage carries). Register `workers` flips work→closed.
