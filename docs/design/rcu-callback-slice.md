# M-B.21 — RCU callback slice (segcblist + call_rcu enqueue) design

Baseline: pinned v7.3.9 (`/home/jeremy/ferrinux-ref/linux`). This
slice implements the RCU callback-queuing infrastructure — the piece
the xarray x.4 mutation (xas_free_nodes → xa_node_free → `call_rcu
(&node->rcu_head, radix_tree_node_rcu_free)`, lib/xarray.c:256-260)
depends on. Grace-period *machinery* (kthread/tick driven) is a later
slice; the reduction and its justification are recorded below.

## 1. Baseline config reality (reference .config — the pin set)

| symbol | value | consequence for this slice |
|--------|-------|---------------------------|
| CONFIG_TREE_RCU | y | Tree RCU (kernel/rcu/tree.c), NOT tiny.c |
| CONFIG_TINY_RCU | unset | — |
| CONFIG_PREEMPT_RCU | y | read-side nesting lives in task_struct (later slice; rcu_read_lock stays the recorded boot no-op) |
| CONFIG_RCU_LAZY | unset (!RCU_EXPERT) | `enable_rcu_lazy` ≡ false (tree.c #else branch) → `call_rcu` ≡ `call_rcu_hurry`; the lazy/bypass path is INACTIVE |
| CONFIG_RCU_NOCB_CPU | unset | `rcu_rdp_is_offloaded` ≡ false → `call_rcu_nocb` INACTIVE; `struct rcu_segcblist.len` is a plain `long` (include/linux/rcu_segcblist.h), NOT atomic_long_t |
| CONFIG_RCU_EXPERT | unset | no SEGDEBUG knobs |
| CONFIG_RCU_TRACE | y | tracepoints compile in but are runtime static-key-gated and observation-only (behaviorally inert) → oracle stubs them, mirroring the spinlock-oracle precedent |
| CONFIG_NR_CPUS | 64 | per-cpu rcu_data count |
| CONFIG_PREEMPTION / PREEMPT_DYNAMIC | y | relevant to the GP slice, not to enqueue |

## 2. Baseline surface (source evidence)

- `struct callback_head` (include/linux/types.h:254, `#define
  rcu_head callback_head`): {next, func}, aligned(void*).
- `struct rcu_gp_seq` (include/linux/rcupdate.h:61): {norm, exp}.
- `struct rcu_cblist` + `struct rcu_segcblist`
  (include/linux/rcu_segcblist.h): head, tails[4], gp_seq[4], len
  (plain long — config row above), seglen[4], flags u8; segment
  indices DONE/WAIT/NEXT_READY/NEXT = 0..3; SEGCBLIST_ENABLED =
  BIT(0), SEGCBLIST_OFFLOADED = BIT(1).
- `kernel/rcu/rcu_segcblist.h` (147 LOC): the inline accessors
  (empty, n_cbs, n_pend_cbs, get/set gp_seq, first_cb/first_pend_cb
  live in .c, is_enabled, restempty, segempty, flags...).
- `kernel/rcu/rcu_segcblist.c` (679 LOC): cblist enqueue /
  flush_enqueue / dequeue; segcblist set/get len+seglen, add_len (the
  smp_mb-bracketed WRITE_ONCE — the rcu_barrier races documented at
  :145-207), inc_len, init (SETS SEGCBLIST_ENABLED), disable,
  ready_cbs, pend_cbs, first_cb, first_pend_cb, nextgp, enqueue,
  entrain, extract_done_cbs, extract_pend_cbs, insert_count,
  insert_done_cbs, insert_pend_cbs, advance_compact, advance,
  accelerate, merge. **Verified fully self-contained** — every
  function operates only on its rcu_segcblist/rcu_cblist/gp_seq
  arguments (no rcu_state, no rcu_data, no locks). Fully deterministic
  → byte-exact oracle diff, no rendezvous model needed.
- `call_rcu` → `__call_rcu_common(head, func, lazy)`
  (kernel/rcu/tree.c:3150+): WARN checks (alignment, !func), the
  debug_rcu_head_queue double-free check (!CONFIG_DEBUG_OBJECTS_RCU_HEAD
  → stub-true-invert semantics, see §4), `head->func = func;
  head->next = NULL;`, `local_irq_save`, `rdp = this_cpu_ptr
  (&rcu_data)`, lazy=false, the **early-boot branch**: if
  !rcu_segcblist_is_enabled(&rdp->cblist) → (WARNs elided) if empty →
  `rcu_segcblist_init`; then `call_rcu_core(rdp, head, flags)`.
- `call_rcu_core` (tree.c): `rcutree_enqueue(rdp, head)` (=
  rcu_segcblist_enqueue + trace) + the GP-kick heuristics
  (qhimark / note_gp_changes / rcu_accelerate_cbs_unlocked /
  rcu_force_quiescent_state) — **GP-machinery seam, §3**.
- The whole-tree GP machinery: rcu_state/rcu_node hierarchy +
  rcu_gp_kthread + force QS + softirq rcu_core + rcu_do_batch +
  note_gp_changes + synchronize_rcu (non-vacuous) + expedited + nocb +
  lazy + tasks-RCU + SRCU + stall detectors — **later slices (§3)**.
- Early-boot vacuous GP: `rcu_blocking_is_gp()` (tree.c:3310+) —
  while `rcu_scheduler_active == RCU_SCHEDULER_INACTIVE` the BASELINE
  itself treats a blocking wait as an implied GP; synchronize_rcu then
  just bumps rcu_state.gp_seq + rnp chains (tree.c:3417-3435, "Note
  well that this code runs with !PREEMPT && !SMP"). This is exactly
  our payload's phase — the baseline's own model justifies §3.

## 3. Scope reduction and its justification (recorded, tracked)

The Ferrinux boot payload is at the analogue of
`RCU_SCHEDULER_INACTIVE`: no scheduler, no timer tick, no softirq
dispatch, no kthreads. At that phase IN THE BASELINE:

1. `call_rcu()` takes the early-boot branch and ENQUEUES onto the
   per-cpu cblist (the observable state = the segcblist contents);
2. nothing invokes callbacks (rcu_core runs from softirq/rcuc —
   absent; the GP kthread doesn't exist yet);
3. a blocking synchronize_rcu implies a GP and only bumps the gp_seq
   counters.

This slice mirrors (1)-(3) exactly, verified against the frozen C
driven by the same event sequence. Grace-period *timing* (which GP a
callback joins, when rcu_do_batch runs) is a permitted-outcome
nondeterministic dimension per
`docs/design/concurrency-slice.md` §6 — the invariants (FIFO ordering
per list, segment accounting len == sum seglen, tail-pointer aliasing,
gp_seq assignments) carry the differential.

**Explicitly NOT in this slice — remains unimplemented baseline
scope, tracked in PROGRESS.md** (implementation of these is gated on
the scheduler/timers/softirq slice, same dependency as in the
baseline): rcu_state + rcu_node hierarchy + rcu_geometry; the
rcu_gp_kthread state machine (gp_init/cleanup, QS reporting, forcing);
softirq rcu_core/rcu_pending/rcu_do_batch invocation; note_gp_changes;
rcu_accelerate_cbs + call_rcu_core's qhimark kick (the seam below);
synchronize_rcu non-vacuous paths + expedited + polled APIs beyond the
vacuous bump; rcu_barrier; nocb offloading; RCU_LAZY; tasks RCU; SRCU;
stall detectors; debug_object rcu-head checks.

**The seam**: `call_rcu_core`'s post-enqueue heuristics need
`note_gp_changes`/`rcu_gp_in_progress`/`rcu_state` — unavailable at
this phase. In the baseline they are UNREACHABLE-relevant pre-scheduler
(the kick only mutates rcu_state/gp-kick bookkeeping and never touches
the cblist contents at this phase; rcu_accelerate_cbs_unlocked
requires rcu_state). The mirror implements enqueue + the state-machine
API (`advance`, `accelerate`, extract/insert — used by the GP slice to
mutate the cblist) so the GP slice plugs in without changing this one.

## 4. Mirror plan (rust/kernel/rcu)

- `RcuHead` {next: Option<NonNull>, func: fn(*mut)} — layout pin.
- `RcuCblist` {head, tail: *mut *mut…, len: i64} + the 3 .c fns.
- `SegCbList` {head, tails[4], gp_seq[4]: GpSeq{norm,exp}, len: i64,
  seglen[4]: i64, flags: u8} — layout/size pin hand-derived from the
  C struct (natural alignment: 8 + 4·8 + 4·16 + 8 + 4·8 + 1 → 152 B,
  align 8; verified by host test + oracle `offsetof`/sizeof pins).
- The full `rcu_segcblist.c` API mirrored 1:1 (names preserved:
  `rcu_segcblist_*` → `segcblist_*` methods/fns); `smp_mb` →
  `core::sync::atomic::fence(SeqCst)`; READ/WRITE_ONCE → volatile or
  relaxed atomics per the per-cpu crate precedent. Debug:
  `debug_rcu_head_queue` is CONFIG_DEBUG_OBJECTS_RCU_HEAD
  (unset → returns 0 = "not a double free") — mirror takes the same
  constant; WARN_ON_ONCE checks mirror as documented no-op assertions
  (the spinlock `debug_locks` precedent).
- `call_rcu` mirror: the __call_rcu_common sequence for the reference
  config (lazy=false, !offloaded, early-boot init branch) +
  `rcutree_enqueue` + per-cpu `RcuData { cblist }` via the per-cpu
  infrastructure (§5). The qhimark kick = the documented seam.
- Vacuous `synchronize_rcu` early-boot bump: DEFERRED to the GP slice
  (it mutates rcu_state/rnp, not the cblist — nothing in this slice's
  consumers needs it yet; x.4 only calls call_rcu).

## 5. Increments (execution order — my decomposition)

- **21a (this)**: design + pin set (file exists ⇒ done).
- **21b**: rust/kernel/rcu crate — types + RcuCblist + full SegCbList mirror
  + hand-derived layout pins + unit tests (init/enqueue/entrain/
  advance/accelerate/extract/insert/merge + invariant sweeps).
- **21c**: per-cpu RcuData + call_rcu enqueue path + the C-oracle
  differential (tools/oracle/rcu: frozen rcu_segcblist.{c,h} +
  include/linux/rcu_segcblist.h + the __call_rcu_common/call_rcu_core/
  rcutree_enqueue fragments; single-threaded driver → byte-exact
  state dumps: flags/len/seglen/tails-aliasing/gp_seq + the callback
  chain as ordinal ids; scripted op corpus + scripted-random corpus
  with seed pins + ×8 repeat determinism).
- **21d**: xarray x.4 mutation (xas_store/xas_create/xas_delete_node/
  xas_free_nodes + the node slab cache) on the RCU seam + the xarray
  oracle differential (exact tree contents + call_rcu enqueue order +
  node-cache reuse invariants).
- Boot sanity per convention when payload-linked; the x.4 consumers
  stay host/oracle-only until a payload consumer exists (rbtree/
  spinlock precedent).

## 6. Verification protocol (per unit)

1. Hand-derived constants/layout pins (cited line ranges).
2. Host unit tests (`cargo test -p rcu`).
3. C-oracle differential (tools/oracle/rcu, the spinlock-oracle
   template: generate_oracle.py anchor/sha256 pins + config pins +
   frozen fragments + oracle_main.c + shared scenarios + run.sh ×8
   determinism + byte-diff).
4. Workspace regression + clippy + x86_64-unknown-none check.
5. Boot sanity (reg/flag 2048 + compare/meminfo/zonemap) when the
   change reaches the payload image; else recorded crate-only.
6. Commit + PROGRESS.md update.
