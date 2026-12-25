# M-B.38 — the flush row recheck (pcs_flush_all + kmem_cache_shrink + offline drain)

Historical predictions for the first flush experiment. The [repair record](../evidence/repair/README.md)
supersedes its barrier model, coverage limits and prerequisite status.

## 1. The pin's contract (d88db0af mm/slub.c, mm/slab_common.c)

`pcs_flush_all(s)` (slub.c:3048-3073): `local_lock`; detach
`pcs->spare` and `pcs->rcu_free` (NULL them); `local_unlock`; THEN
(beyond the lock) `spare` → `sheaf_flush_unused` +
`free_empty_sheaf`; `rcu_free` → `call_rcu(rcu_free_sheaf_nobarn)`;
FINALLY `sheaf_flush_main(s)` (it re-takes the lock). ORDER:
spare-then-rcu_free-then-main, all under one caller's
migration-disabled context.

`__pcs_flush_all_cpu(s, cpu)` (3075-3094): the DEAD-cpu path — "we
don't need pcs->lock": `sheaf_flush_unused(pcs->main)`; spare →
flush + `free_empty_sheaf` + clear; rcu_free →
`call_rcu(rcu_free_sheaf_nobarn)` + clear. Called from
`slub_cpu_dead` (4251-4262) for every `cache_has_sheaves` cache
(CPUHP_SLUB_DEAD) — the dead-cpu handling SEPARATE from the online
drain.

`has_pcs_used(cpu, s)` (4048-4055): false for `!cache_has_sheaves`;
else `pcs->spare || pcs->rcu_free || pcs->main->size`.

`flush_all_cpus_locked(s)` (4079-4104): `lockdep_assert_cpus_held` +
`mutex_lock(&flush_lock)`; `for_each_online_cpu`: skip (sfw->skip)
when `!has_pcs_used`, else `queue_work_on(cpu, flushwq,
flush_cpu_sheaves)`; then `for_each_online_cpu`: `flush_work` the
non-skipped. `flush_cpu_sheaves` (4064-4073) = the gate +
`pcs_flush_all`. `flush_all(s)` (4107-4111) = cpus_read_lock + that.
The register's "ALL ONLINE CPUs drain" is this iteration; DEAD cpus
are absent from it (their pcs were drained at death).

`__kmem_cache_shrink(s)` (8529-8533) = `flush_all(s)` THEN
`__kmem_cache_do_shrink(s)` — the ORDER is the row's central claim.
`__kmem_cache_do_shrink` (8464-8527): per-node `barn_shrink` FIRST
(all nodes), then per node under `list_lock`: walk `n->partial`,
`BUG_ON(free <= 0)`; `free == objects` → `discard` list +
`clear_node_partial_state` + `dec_slabs_node`; `free <=
SHRINK_PROMOTE_MAX (32)` → `promote[free-1]`; splice buckets
MOST-FILLED-FIRST (`for i = 31..0 list_splice(promote+i,
&n->partial)`); unlock; `free_slab` each discard; `ret = 1` iff any
node keeps slabs. `kmem_cache_shrink` (slab_common.c:618-624) = the
public wrapper.

`flush_rcu_sheaf` work handler (4130-4151) +
`flush_rcu_sheaves_on_cache(s)` (4154-4182): `for_each_online_cpu`
queue it UNCONDITIONALLY ("we don't check if rcu_free exists -
racing __kfree_rcu_sheaf() might have just removed it - by
executing flush_rcu_sheaf() on the cpu we make sure
__kfree_rcu_sheaf() finished its call_rcu()"); the handler detaches
`pcs->rcu_free` under the lock and `call_rcu(rcu_free_sheaf_nobarn)`
beyond it. `flush_all_rcu_sheaves(void)` (4185-4202):
`deferred_work_barrier()` FIRST (comment at 6581: "Must be called
before flush_rcu_sheaves_on_cache()" — the per-cpu dpw `rcu_sheaves`
llist entries must reach `call_rcu` BEFORE the per-cpu `rcu_free`
drain, else a sheaf that `__kfree_rcu_sheaf` just detached from a
cpu would be missed), then `for_each_cache` (sheaves)
`flush_rcu_sheaves_on_cache`, then `rcu_barrier()`. Caller:
slab_common.c:2184 (the kvfree_rcu barrier path — see §5).
`deferred_work_barrier()` (slub.c:6582-6588):
`for_each_possible_cpu irq_work_sync(&per_cpu_ptr(&deferred_percpu_work,
cpu)->work)`.

Memory offline: `slab_mem_going_offline_callback` (8536-8547): for
EVERY cache (no sheaves gate!): `flush_all_cpus_locked(s)` +
`__kmem_cache_shrink`'s do_shrink half. (Node-online: barn/node
allocation — the backing row's, §5.) Other `deferred_work_barrier`
callers (slab_common.c:562/1354/1360/2198) are the kvfree_rcu/
teardown domain (§5). `kmem_cache_shrink` external callers
(e.g. slub.c:9529 debug store) ride the same pair.

## 2. The current state and its gaps

Rust (rust/mm/slub/src/): `flush.rs:46 pcs_flush_all` (BSP-only by
construction — the model's `current_cpu`), `flush.rs:103
__pcs_flush_all_cpu`, `flush.rs:175 slub_cpu_dead` (registry walk +
the cpuph registration flag; offline row CLOSED 8e21dfe);
`shrink.rs:79 barn_shrink`, `shrink.rs:166 __kmem_cache_do_shrink`
(the promote buckets + discard — landed bounded, 05abeaf),
`shrink.rs:272 kmem_cache_shrink` = the BSP `pcs_flush_all`
STAND-IN + do_shrink ("the workqueue driver is out of slice" —
flush.rs:20, shrink.rs:9-10). UNMODELED: `flush_all_cpus_locked`'s
multi-cpu iteration (the per-cache `CacheSheaves.percpu` array and
the `T <cpu>` corpus switch EXIST), `has_pcs_used`,
`flush_rcu_sheaves_on_cache`, `flush_all_rcu_sheaves`,
`deferred_work_barrier` (the data structure landed with M-B.37; the
barrier itself is this row's consumer), and
`slab_mem_going_offline_callback`.

C oracle (tools/oracle/slub-init/oracle_main.c): ZERO shrink/flush
machinery (grep `shrink` — no hits). The shrink family has NEVER
been in the differential: shrink_tests.rs + flush_tests.rs are the
only proofs (unit-pinned, M-B.35 kept them as "re-pass" evidence).
This is exactly the recheck row's target: the row's claims
("ALL online CPUs drain BEFORE node shrink", "dead CPUs handled
SEPARATELY") are ordering claims over per-cpu state that a
stand-in-BSP implementation cannot express.

Corpus home: tools/oracle/reclaim/scenarios.txt (the superset
grammar S/B/I/A/E/F/G/H/K/C/P/U/T/D/R/X + the M-B.37 J/W/Y/M; the
multi-cpu `T <cpu>` switch and the offline `D <cpu>` DEAD echo live
there; the `defer` family landed there).

## 3. The differential unit

Commit A (C oracle): frozen extractions `__kmem_cache_do_shrink`
(SHRINK_PROMOTE_MAX + barn_shrink legs), `pcs_flush_all`,
`flush_cpu_sheaves`/`flush_all_cpus_locked` (the workqueue
FLATTENED — the harness runs single-threaded: queue+flush_work =
run-in-order over `for_each_online_cpu`, the documented model
fidelity; `has_pcs_used` gate + `sfw->skip`), `flush_rcu_sheaf`/
`flush_rcu_sheaves_on_cache` (UNCONDITIONAL per-cpu leg) +
`flush_all_rcu_sheaves` (barrier-first + the `rcu_barrier` leg
= the scripted X-style full dispatch of the open gen? — see §4 P6)
+ `deferred_work_barrier` (run the per-cpu dpw delivery for every
possible cpu, M-gated by `irq_work_pending` — the M-B.37 machinery)
+ `__kmem_cache_shrink` = flush_all + do_shrink;
`slab_mem_going_offline_callback`. Grammar ops (free letters via
the token-shape-sharing precedent, like D/S/W): `L <name>` —
`kmem_cache_shrink` on a cache (the Q/N/L records after the echo);
`O <name>`? — (O is the alloc echo prefix; letters fixed at
implementation): the plan is a SHRINK op, a FLUSH_RCU_SHEAVES op
and a MEM_OFFLINE op; state witnesses stay the existing Q/V/L/N/S
records (+ the D dpw record) — no new records expected.

Commit B (rust mirror + scenarios): the `flush_all_cpus_locked`
model (iterate online cpus via the cpu state, `has_pcs_used` gate,
run the per-cpu `pcs_flush_all` legs for each — the CURRENT-cpu
lock legs are per-cpu `CacheSheaves.percpu` entries + the per-cache
`CpuLock` — plus a `FLUSH-ALL` op echo `<drained-cpu-count>` (the
skip decisions are visible ONLY through this echo — see P3));
`__kmem_cache_shrink` REPLACES the BSP stand-in composition
(flush-all THEN do_shrink); `flush_rcu_sheaves_on_cache` +
`flush_all_rcu_sheaves` (barrier = per-cpu pending-gated
deliveries, unconditional per-cpu rcu_free drain, then the
`rcu_barrier` model = advance/dispatch to quiescence);
`slab_mem_going_offline_callback` over the existing cpu machinery;
the interpreter legs; the shrink/flush units adapt.

Scenarios (draft — slub-init corpus or the reclaim corpus, per the
letter audit; family tag `flush`):
- `fl-drain-before-shrink` — fill partial slabs + park the LAST
  free objects in cpu1's (T 1) main sheaf (and cpu2's spare);
  SHRINK: the drain returns the objects, the slabs become EMPTY and
  are DISCARDED (the Q/V/N witnesses) — the drain-after-shrink
  mutant discards NOTHING at the first pass (inuse=N blocks the
  free==objects leg).
- `fl-dead-cpu-separate` — D <cpu> first (the dead callback drains
  cpu1's pcs — the offline corpus re-pass shape), fill cpu0's
  sheaves, SHRINK: the L/N records show only cpu0's objects
  returned (the dead cpu contributes nothing twice); vs the
  drain-includes-dead-cpu mutant (double-return → conservation
  FAIL or different freelist).
- `fl-promote-order` — partials with free=1..4 (drained from
  sheaves so the counts are scripted by A/F + T); SHRINK: the L/N
  partial order witnesses the MOST-FILLED-FIRST splice (already
  unit-pinned in shrink_tests — this is the corpus lift).
- `fl-skip-unused` — cpu2 never allocated (pcs all empty/zero-size
  main): the FLUSH-ALL echo counts the drained cpus (2 not 3);
  AUDIT NOTE candidate: the skip may otherwise be corpus-inert —
  the echo is the observation (if the harness can't see the work
  queue at all, this leg is UNIT-pinned and the probe pre-recorded
  VACUOUS per the P3 pattern).
- `fl-rcu-sheaves-barrier` — M-B.37's rd-rcu-sheaf-defer prefix
  (Y 0, W-loop, detached sheaf QUEUED in dpw, M NOT run) then
  FLUSH_RCU_SHEAVES: the barrier delivers the dpw sheaf (D 0 0 0
  after) and the per-cpu rcu_free drain + the rcu_barrier leg
  return the sheaf objects (the Q/N witnesses) — the barrier-last
  mutant leaves the dpw sheaf queued past the dispatch (D 0 1 1
  survives; the object count differs).
- `fl-mem-offline` — MEM_OFFLINE: every cache flushed +
  do-shrinked; the N records collapse to min_partial/empty for the
  scripted caches; the sheaves-less cache is STILL flushed
  (the callback has no `cache_has_sheaves` gate — the gated
  mutant diverges its echo/L records... audit: `flush_all_cpus_locked`
  itself gates inside `flush_cpu_sheaves` (`if
  (cache_has_sheaves(s)) pcs_flush_all`) — so the visible
  difference is only the do_shrink leg; predicted VACUOUS, unit-
  pinned — pre-record).

## 4. Predictions (recorded BEFORE the first run)

P1 order: `fl-drain-before-shrink` — drain-FREE slabs reach
`free == objects` and are discarded at THIS shrink; the
drain-after-shrink (or current BSP-stand-in with cpu1 parked)
prediction: no discard, N keeps the slab. First divergence: the N
record right after the shrink op.
P2 dead-cpu: `fl-dead-cpu-separate` — conservation PASS + the
freelist heads identical to the dead-drained-then-online-drained
sequence; the include-dead mutant double-frees (conservation 3-leg
FAIL, fail-loud).
P3 skip visibility: the `has_pcs_used` skip is corpus-visible ONLY
through the FLUSH-ALL drained-cpu echo (predicted: without the
echo, a no-skip mutant is VACUOUS — pre-record; with the echo,
`fl-skip-unused` DETECTS it).
P4 promote: MOST-FILLED-FIRST splice — the L-order of a free=1..4
set after shrink; a FIFO bucket walk diverges the L order (a Rust
`rev()` mutant predicted DETECTED).
P5 barrier-first: `fl-rcu-sheaves-barrier` — the D record goes
0 0 0 DURING the FLUSH_RCU_SHEAVES op (barrier leg) BEFORE the
rcu dispatch returns the sheaf objects; the barrier-last mutant
predicts the sheaf still queued (D 0 1 1) with fewer objects
returned. Swapping the fork inside `__kfree_rcu_sheaf` was already
probe-killed (M-B.37 P4) — this probe targets the BARRIER order.
P6 rcu_barrier leg: the model's rcu_barrier = dispatch EVERY
pending callback to quiescence (the GP machine X-advance loop to
empty, quantum applies); predicted: the FLUSH_RCU_SHEAVES op echo
carries the total dispatched and the queue is empty after (X 0
control).
P7 first-run: Rust-vs-C ZERO lines; the existing corpora
(slub-init 2583, reclaim 8063, xa/rcu trio, task corpus) stay
byte-identical (ops never appear in them); debug==release==C.

## 5. Out of slice (recorded, not narrowed)

- The REAL workqueue machinery (`flushwq`, `queue_work_on`,
  `flush_work`, `flush_lock`, `cpus_read_lock`): the harness
  FLATTENS the driver (run-to-completion per op, in cpu order —
  the single-threaded model's documented discipline; the workqueue
  port's own row: `workers` is CLOSED for the DELAYED_WORK shape,
  the flushwq allocator driver is this harness's stand-in, recorded
  here as the fidelity bound).
- `rcu_barrier` vs the modeled advance-to-quiescence (no callback
  re-arming across barriers in the corpus; the real
  `rcu_barrier`'s `rcu_barrier_func` IPI round is the rcu row's
  multi-cpu machinery).
- The kvfree_rcu barrier caller (slab_common.c:2176-2204) and the
  `kfree_call_rcu_nolock` teardown barriers (1354/1360) +
  slab_common.c:562 (`__kmem_cache_shutdown`-era teardown): the
  batched-kvfree subsystem (obligations/2089) + the cache-destroy
  row (registry consumers; `pcs_destroy` stays unit-pinned).
- Node online/offline MEMORY hotplug (`slab_mem_going_online/
  offline_callback`'s node bookkeeping: `slab_barn_nodes`,
  kmem_cache_node allocation): the harness is single-node (the
  register's "memory offline" leg is the flush+shrink sweep, which
  the MEM_OFFLINE op models over the one node; the node hotplug
  object lifecycle awaits a multi-node model — recorded gap, not
  narrowed).
- `kmem_cache_shrink`'s public callers (slub.c:9529 debugfs store,
  drivers): corpus ops are the caller stand-ins (the slub-init
  discipline).
- lockdep legs (`lockdep_assert_cpus_held`), `SHRINK_PROMOTE_MAX`
  overflow past 32 free (the `free > 32` slabs simply stay —
  covered by unit pins).

## 6. Implementation order

A (C oracle): frozen `__kmem_cache_do_shrink` + `barn_shrink` +
`pcs_flush_all`/`__pcs_flush_all_cpu` (already-frozen parts reused
via the R/D offline legs) + the flattened `flush_all_cpus_locked`
with `has_pcs_used` + `flush_rcu_sheaf`(+on_cache) +
`flush_all_rcu_sheaves` + `deferred_work_barrier` (the M-B.37 dpw
delivery per cpu) + `__kmem_cache_shrink` + MEM_OFFLINE + the new
ops (letters fixed by the token-shape audit) + the grammar header;
regression: every existing corpus byte-identical.
B (rust + mirror): `flush_all_cpus_locked` production model + the
`__kmem_cache_shrink` RECOMPOSITION (replace the BSP stand-in —
AUDIT: keep the capacity-0 cache gate) + the rcu-sheaves barrier
family + MEM_OFFLINE + interpreter legs + shrink/flush units +
the scenarios + FIRST-RUN vs P1-P7 + probes (drain-order swap,
skip-drop, promote-rev, barrier-last) + runner gates +
debug==release==C + the row closure through --verify (the slub-init
runner's ID gate widens for `flush` if the corpus lands there —
the reclaim-corpus home needs no new runner).

## 7. First run

The first fixture failed during bootstrap because seed blocks followed init.
Moving them before init exposed a second error. Four adjacent dfr460 pages
coalesced in the Rust buddy. The old C FIFO only served exact orders and
returned 8-object slabs where split or merged blocks allowed 17. The fixture
now tracks buddy order, merge placement, splitting and all-order conservation
for the single-zone, single-migratetype seeds.

The 21-case comparison agreed. Mutations detected drain after shrink (P1),
draining unused CPUs (P3), reversed promotion (P4) and delaying the deferred
barrier (P5/P6, one callback instead of two). Two predictions failed.
Including a drained dead CPU did nothing (P2). Skipping sheafless caches was
invisible with one partial per cache (P7). See [2090](../inventory/obligations/live-2090-flush-mem-offline-witness-gap.md)
for the subsequent distinguishing case.
