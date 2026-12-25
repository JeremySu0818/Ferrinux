# M-B.37 — the irq row recheck (kfree_nolock + deferred_percpu_work)

Register row `irq` [recheck]: "kfree_nolock and deferred_percpu_work.
Connect irq_work delivery, drain object and RCU queues, test requeue
and contention." Prerequisites reclaim + smp are CLOSED (M-B.34 and
92e231d); this recheck is the last input of `flush`.

## 1. The pin's contract (d88db0af mm/slub.c, mm/slab_common.c)

The `deferred_percpu_work` (`struct deferred_percpu_work`,
slub.c:4114-4127) holds three llist queues — `objects`,
`objects_by_rcu`, `rcu_sheaves` — plus one `irq_work`.

Producers (every `llist_add` return is "the list WAS empty"; only
then is `irq_work_queue` called — a second add while queued does NOT
re-queue):

- `defer_free(s, head)` (slub.c:6557-6569): `guard(preempt)()`,
  `llist_add(head + s->offset, &dpw->objects)` — the link rides the
  object's FREERPOINTER slot.
- `defer_kfree_rcu(head)` (6571-6581): `llist_add(head,
  &dpw->objects_by_rcu)`. The only producer is
  `kfree_call_rcu_nolock`'s fallback (slab_common.c:1308-1333: the
  vmalloc / no-slab / cross-NUMA / `__kfree_rcu_sheaf`-decline
  legs).
- the `rcu_sheaves` arm inside `__kfree_rcu_sheaf` (6287-6301): when
  the full rcu_free sheaf is detached, `if (unlikely(!allow_spin &&
  irqs_disabled())) llist_add(&rcu_sheaf->llnode, &dpw->rcu_sheaves)`
  — ELSE `call_rcu(&rcu_sheaf->rcu_head, rcu_free_sheaf)`. The
  `allow_spin` bit is `free_flags & SLAB_FREE_NOLOCK` (slab.h:43-46).

Consumer `deferred_percpu_work_fn` (6509-6555), run from the irq_work
at IRQ exit: `llist_del_all` EACH queue (the llist order is
most-recent-first — `llist_add` prepends, so the drain runs the
newest deferral FIRST), then per queue:

- objects: `slab = virt_to_slab(x)`; `x -= s->offset` back to the
  object start; `set_freepointer(s, x, NULL)` (kill the llist link
  before it can read as freepointer corruption); `__slab_free(s,
  slab, x, x, 1, _THIS_IP_)` + `stat(s, FREE_SLOWPATH)`.
- objs_by_rcu: `kvfree_call_rcu(head, kvmalloc_obj_start_addr(head))`
  — see §5 (this pin's `CONFIG_KVFREE_RCU_BATCHED` is `def_bool y`
  (mm/Kconfig:168-171): that `kvfree_call_rcu` (slab_common.c:2022)
  is the kfree_rcu_cpu batching subsystem).
- rcu_sheaves: `lllist_for_each_entry_safe` → `call_rcu(&sheaf->
  rcu_head, rcu_free_sheaf)` — a SHEAF-kind enqueue into the real RCU
  callback queue.

`kfree_nolock(object)` (6903-6960): `ZERO_OR_NULL_PTR` no-op;
`virt_to_slab` miss → `WARN_ONCE` + return (large_kmalloc
unsupported); the memcg/kmsan/kasan-without-quarantine legs; then
`if (likely(can_free_to_pcs(slab)) && likely(free_to_pcs(s, x,
false))) return;` — on decline `defer_free(s, x)` ("__slab_free can
... take spin_lock ... avoid the complexity and simply add to a
deferred list"). `free_to_pcs(s, x, allow_spin=false)` (6096-6120)
declines via (a) the `local_trylock` failure or (b) main-sheaf-full +
`__pcs_replace_full_main(s, pcs, false)` failure (the
`barn_get_empty_sheaf(allow_spin=false)` trylock/racy-gate decline).

`__kfree_rcu_sheaf(s, obj, free_flags)` (6193-6315): trylock decline
→ `fail:` false; no `pcs->rcu_free` → bootstrap: `cache_has_sheaves`
gate → fail; empty `spare` take-over → `do_free`;
`barn_get_empty_sheaf(barn, allow_spin)` → `do_free`; else unlock,
`alloc_empty_sheaf(s, __GFP_NOWARN, ...)`, re-`local_trylock` (fail →
`__free_empty_sheaf(s, empty, free_flags)` (2846: NOLOCK arm →
`kfree_nolock(sheaf)`) + fail), busy-race recheck; `do_free`: push
obj; if `size < sheaf_capacity` keep; else detach
(`pcs->rcu_free = NULL`, `node = numa_node_id()`) and the §1
`irqs_disabled()` fork; `stat(s, FREE_RCU_SHEAF)`; `fail:` →
`stat(s, FREE_RCU_SHEAF_FAIL)` + false (the pin's callers fall back —
slab_common.c:1325 `defer_kfree_rcu`, :1689 the batch caller
`kfree_rcu_sheaf`).

Callers of `deferred_work_barrier` (`irq_work_sync` per cpu):
slub.c:4189 `flush_rcu_sheaves_on_cache` (before
`flush_all_rcu_sheaves`), slab_common.c:562/1354/1360/2198 (teardown/
barrier legs) — the flush row's own input, §5.

## 2. The current state and its gaps

C oracle (tools/oracle/slub-init/oracle_main.c): `kfree_nolock` is a
FATAL dead-branch stub (:2930, "the d.1 corpus never passes
SLAB_FREE_NOLOCK"); no `deferred_percpu_work`, no llist ops (only the
minimal `struct llist_node` at :543 and the sheaf `llnode` union
member at :821), no `__kfree_rcu_sheaf` family (the `R` op pre-seeds
the rcu_free promotion and says "the `__kfree_rcu_sheaf` family
itself is the irq row's, recorded out of slice"); `free_to_pcs` is
the frozen kernel body (shared by both flag domains — the
allow_spin=false decline arms were only reached by the smp row's
`P`/`U` pre-holds through the DEFAULT-flag callers).

Rust production (rust/mm/slub/src/defer.rs): `DeferredWork` models
ONLY the `objects` queue (bounded `DEFER_QUEUE_CAP` stack —
`llist_add` prepend, `del_all` newest-first, `irq_work_pending`);
`defer_free`/`kfree_nolock` exist (the `free_to_pcs(false)` leg + the
deferred fallback); `run_deferred_work` drains `objects` only. No
`rcu_sheaves` queue, no `defer_rcu_sheaf`, NO `__kfree_rcu_sheaf`
family at all (sheaf.rs:373 "rcu_free stays SHEAF_NONE — out of
slice"), and `run_deferred_work` has NO production caller — only
defer_tests.rs. `CpuState::interrupts_enabled` (lock.rs:25) is the
real `irqs_disabled()` source; `preempt_depth` brackets are live
state.

Corpus: ZERO coverage of every leg above (slub-init 2583 + reclaim
7178 lines never touch NOLOCK discipline; `rc-bulk-defer-drain`
exercises the RCU queue, not the dpw).

## 3. The differential unit

Both sides grow the same legs; the mirror interpreter
(rust/mm/slub/tests/slub_init_oracle_dump.rs, the generic-corpus
binary the reclaim runner already drives via
FERRINUX_SLUBINIT_SCENARIOS) calls the PRODUCTION slub operations.

Grammar (oracle_main.c authoritative; shared slub-init/reclaim
family; ops `J W Y M` — free in the input alphabet — and the new
per-op state record `D` follow the S-marker record-sharing
precedent):

- `J <name> <count>` — `kfree_nolock` on the stack TOP count objects
  (the H/F LIFO discipline). O echo per object (the free audit).
- `W <name> <count>` — `__kfree_rcu_sheaf(s, obj, SLAB_FREE_NOLOCK)`
  on the stack TOP count objects (the `kfree_call_rcu_nolock` sheaf
  leg minus the vmalloc/no-slab/NUMA gates — the harness domain is
  slab-local). A `fail:` return is FATAL in the corpus (the pin's
  fallback is §5's dead leg); the rust `Ok(false)` leg keeps its
  unit pin.
- `Y <0|1>` — script the CPU's irq state (the harness `h_irqs_on` /
  the mirror `CpuState::interrupts_enabled`) — the `irqs_disabled()`
  source for the 6287 fork. Echo `Y <v>`.
- `M` — the irq_work DELIVERY: run `deferred_percpu_work_fn` when
  `irq_work_pending` (the pin's delivery model — the fn runs at IRQ
  exit only if the work was queued); echo `M <objs> <sheaves>` (the
  per-queue drain counts; the objs_by_rcu loop is the §5 dead leg).
- Record `D <objects_len> <irq_work_pending> <rcu_sheaves_len>` —
  the dpw state, emitted after every `J`/`W`/`M` op. The
  `objects_len` is the llist WALK length (not a counter) and the
  `rcu_sheaves_len` likewise.
- Scenario home: tools/oracle/reclaim/scenarios.txt (the rcu machine
  verbs X/D/R live there; the new family tag is `defer`).

Scenarios (draft — the W-loop counts are the cache's
`s->sheaf_capacity`, fixed after the geometry is read from a witness
run):

- `rd-nolock-fast` — alloc, uncontended `J`: the `free_to_pcs(false)`
  fast path takes every object; `D 0 0 0` after each; a re-`A`
  re-earns the addresses (the sheaf push leg).
- `rd-defer-drain` — fill main-full + exhaust barn, `P` pre-hold the
  sheaf lock, `J ×2` → both decline → `D 1 1 0`, `D 2 1 0`; `U`;
  `M` → `M 2 0`, `D 0 0 0` — the `__slab_free(cnt=1)` legs (the V/L/N
  witnesses move at DELIVERY, not at defer); a trailing `A ×2` echoes
  the freelist-top addresses.
- `rd-requeue` — `P`, `J`, `M`, `J`, `M` (the pending flag clears at
  `del_all` and the next first-add re-arms — the drain-then-re-queue
  leg).
- `rd-rcu-sheaf-callrcu` — W-loop a sheaf cache to `sheaf_capacity`
  with `Y 1`: the detached sheaf takes the `call_rcu(rcu_free_sheaf)`
  arm — an rcu-queue entry (its kind is the SHEAF variant — the X
  dispatch count and the `rcu_free_sheaf` barn legs are the
  witnesses); `X` dispatches it.
- `rd-rcu-sheaf-defer` — the same W-loop with `Y 0`: the full sheaf
  defers (`D 0 1 1`, the rcu-queue does NOT grow); `M` → `M 0 1`;
  only then does the rcu queue hold the sheaf; `X` dispatches.
- `rd-bootstrap-empty` — a cache whose pcs has no spare and an EMPTY
  barn: the first `W` takes the `alloc_empty_sheaf(GFP_NOWARN)`
  bootstrap leg (the Q buddy witness moves); the barn-empty leg
  follows from the `P`-free fast state.

## 4. Predictions (recorded BEFORE the first run)

P1 fast-vs-defer split: `rd-nolock-fast` — every J object lands in
the sheaf, `D 0 0 0` throughout; a model that defers unconditionally
diverges at the FIRST `D` line.
P2 drain ORDER (the llist LIFO): `rd-defer-drain` defers o_a then
o_b (stack-top J order: o_b is freed first → llist [o_b]; o_a
prepends → llist [o_a, o_b]); `del_all` drains o_a FIRST;
`__slab_free` pushes both objects onto the slab freelist LIFO — the
trailing `A` pops o_b FIRST. The FIFO-pop mutation drains o_b first
→ the trailing `A` pops o_a first: the O address line discriminates.
(The same LIFO is ALREADY pinned for the rcu queue by rc-quantum-
carry dump line 3282 — that leg's probe stays VACUOUS by design:
M-B.35 P-D precedent.)
P3 irq_work queued-on-first-add-only: `rd-defer-drain`'s pending
column is 1 after BOTH defers; `rd-requeue`'s second `J` shows
pending 0→1 again only AFTER a delivery. AUDIT NOTE (recorded like
M-B.35 §2 R-1): an "always queue" mutant is observationally
EQUIVALENT in this grammar (the pending flag is already set; the
pin's `irq_work_queue` re-queue no-op is invisible) — the
was-empty-only queue leg is UNIT-pinned (rust `defer_free` returns
`Ok(false)` on the second add — defer_tests; the C leg is the same
`if (llist_add(...))` shape frozen verbatim). I predict the
always-queue probe VACUOUS; if it is DETECTED the record is wrong.
P4 the irqs fork: `rd-rcu-sheaf-defer` (Y 0) — `D 0 1 1` with the rcu
queue EMPTY at capacity; `rd-rcu-sheaf-callrcu` (Y 1) — `D 0 0 0`
with the rcu queue +1 at capacity. Swapping the arms diverges the D
line immediately after the capacity W record.
P5 delivery-then-dispatch: after `M` in `rd-rcu-sheaf-defer`, `X`
dispatches exactly 1 (the SHEAF-kind entry, stamped at the open GP)
and `rcu_free_sheaf` returns its objects (the V/L witnesses); before
`M`, the same `X` dispatches 0 — the scenario orders this pair.
P6 bootstrap: `rd-bootstrap-empty`'s first W allocates an empty
sheaf from the seeded buddy (the Q o0 count drops by the sheaf
order); the no-sheaf cache (capacity 0) would `goto fail` — FATAL in
the corpus, never scripted.
P7 conservation: every scenario passes `harness_check_conservation`
mid-scenario — the deferred objects still belong to their slabs
(in-use bit set), no block-level change until delivery (the
block-level conservation-3 legs are unaffected).
P8 first-run diff: Rust-vs-C ZERO lines on all six scenarios (the
M-B.33/34/35 pattern); the existing 9 reclaim + 22 slub-init dumps
stay byte-identical (the grammar grows, the scripts do not).

## 5. Out of slice (recorded, not narrowed)

- `defer_kfree_rcu` + the `objs_by_rcu` drain leg: the pin's drain
  hands each entry to `kvfree_call_rcu` = the BATCHED kvfree_rcu
  subsystem (slab_common.c:2022 — kfree_rcu_cpu, page-cache workers,
  the monitor; `KVFREE_RCU_BATCHED` def_bool y), whose producer
  domain (`kfree_call_rcu_nolock`'s vmalloc/no-slab/cross-NUMA gates
  and the batched queue) is not an implemented input anywhere in the
  register yet. Both sides keep the loop DEAD-LOUD (the harness's
  frozen-drain `kvfree_call_rcu` stub aborts, as its
  free_new_slab_nolock stub does; rust's DeferredWork has no
  objs_by_rcu producer — `defer_kfree_rcu` is not implemented and
  the drain loop's absence is documented at the module). Tracked in
  docs/inventory/08-functional-obligations.md; no corpus op reaches
  it (W's `fail:` fallback is FATAL in the corpus).
- `kfree_nolock`'s `ZERO_OR_NULL_PTR` and `virt_to_slab`-miss
  (`WARN_ONCE` large_kmalloc) legs: corpus-unreachable (the stack
  holds only live slab objects); rust keeps both legs (defer.rs) and
  defer_tests pins them.
- `__free_empty_sheaf`'s NOLOCK→`kfree_nolock(sheaf)` arm (the
  post-`alloc_empty_sheaf` re-trylock decline): single-threaded
  unreachable (the re-trylock cannot lose to anyone); frozen verbatim
  both sides, dead.
- `deferred_work_barrier` (irq_work_sync × nr_cpu) and its five
  callers: the flush row's own input (slub.c:4189 precedes
  `flush_all_rcu_sheaves`; the slab_common teardown legs belong to
  the close/shrink consumers) — the `flush` row's register text
  covers them. Not a gap here (the M-B.36 discard precedent).
- the kvfree_rcu batch caller `kfree_rcu_sheaf` (slab_common.c:1689,
  SLAB_FREE_DEFAULT): the batching subsystem caller, same domain as
  the first bullet.
- lockdep legs (`lock_map_acquire_try(kfree_rcu_sheaf_map)`,
  `VM_WARN_ON_ONCE(CONFIG_PREEMPT_RT && allow_spin)`): PREEMPT_RT is
  off (the harness config; the defer arm's `!allow_spin` gate already
  reflects the NOLOCK discipline).

## 6. Implementation order

A (C oracle): llist ops + the `deferred_percpu_work` instance +
frozen `defer_free`/`kfree_nolock`/`__kfree_rcu_sheaf`/
`deferred_percpu_work_fn` (objs_by_rcu loop → FATAL stub) +
`irqs_disabled()` + ops J/W/Y/M + the D record + grammar header +
`observations.py` classifier; regression: all existing corpora
byte-identical (the ops never appear).
B (rust production + mirror): `DeferredWork.rcu_sheaves` (+
`defer_rcu_sheaf`, llist order) + `run_deferred_work` grows the
rcu_sheaves leg (→ `RcuKind::Sheaf` — the `rcu_free_sheaf` callback,
per the pin's `call_rcu(&sheaf->rcu_head, rcu_free_sheaf)`; note
`flush_rcu_free` keeps `SheafNoBarn` per slub.c:4149); the
`__kfree_rcu_sheaf` family (free.rs — the trylock/bootstrap/do_free/
detach/`irqs_disabled`-fork legs over sheaf.rs's `alloc_empty_sheaf`
:1139 and `Barn::get_empty_sheaf(allow_spin)`); the interpreter's
J/W/Y/M legs; defer_tests units for the new legs (was-empty-only
queue, second-add false, the drain order, the Ok(false) decline);
the six scenarios; FIRST-RUN vs P1-P8; probes; three runner gates;
debug==release==C; registry irq row de-stale.

## 7. Results (Commit A `bd0047d`, Commit B this commit)

### Geometry witness (settled the §3 draft counts)

`dfr460` (C-created, size 460 flags 0): NOT a kmalloc bucket —
460 aliases to nothing (a size-512 probe silently landed on
kmalloc-512 and died at the FATAL "cache not found" gate — the
corpus cache MUST avoid the bucket table). 8 objects per order-0
slab, `min_partial` 3, **`sheaf_capacity` 28**: the first
`__kfree_rcu_sheaf` detach lands at the 28th push (witness run +
first run agree). The W-loops run 29 — the 29th push
re-bootstraps a second `rcu_free` sheaf (a second
`alloc_empty_sheaf` leg with the queue/irq state still held —
the Q/N witnesses of that re-alloc are the extra discrimination
the 28-exact loop would not reach).

### Predictions (all recorded before the first run)

- P1 VERIFIED first run: `rd-nolock-fast`, every J lands via
  `free_to_pcs(false)`, `D 0 0 0` through the scenario.
- P2 CORRECTED from observation (the pre-recorded claim was
  half wrong): the trailing `A 2` pops a FRESH third-slab pair —
  the replenishment does NOT re-serve the deferred objects — so
  the O address lines do NOT discriminate the drain order. The
  witness is instead the `L 3204 … dfr460 <head>` line's
  freelist-HEAD index (newest-first drain leaves the OLDEST
  deferral at the head). Probe P1 (FIFO-drain mutant) DETECTED
  on exactly that line (`head 4` true vs `5` mutant), reverted
  byte-identical. The unit
  `objects_drain_order_is_llist_newest_first` pins the full
  two-link chain additionally.
  AUDIT FINDING (fixed in this commit's `defer.rs`): the
  pre-existing Rust `del_all` drained FIFO (oldest-first) — a
  real drift from the pin's llist head order, never corpus-hit
  before this unit. Production fixed to newest-first
  (`out[n - len - 1]`); both sides' first runs agreed only
  AFTER the fix reached the mirror and the C extraction (frozen
  verbatim, correct) was re-read.
- P3 audit CONFIRMED: probe P3 (always-queue mutant on both
  queue legs) VACUOUS exactly as pre-predicted — the pending
  flag is already set; the was-empty-only QUEUE leg stays
  UNIT-pinned (`defer_free`/`defer_rcu_sheaf` return
  `Ok(false)` on the second add).
- P4 VERIFIED and probe-DETECTED: probe P2 (swap the
  `!allow_spin && irqs_disabled()` fork arms) DETECTED on 8
  lines (D/Y/X/M/S divergence across BOTH rcu-sheaf scenarios),
  reverted byte-identical.
- P5 VERIFIED first run: `X 0` before `M`, `X 1` after in
  `rd-rcu-sheaf-defer`; `X 1`/`X 0` in the callrcu scenario.
- P6 VERIFIED first run: `rd-bootstrap-empty` Q moves
  (`Q 21 34 0` vs the `24 31 0` control geometry — the sheaf's
  kmalloc slab appears), `X 0` (the capacity-1 sheaf not yet
  full).
- P7 VERIFIED: conservation passes in every scenario run
  (the deferred objects keep their in-use bits until delivery).
- P8 VERIFIED: FIRST-RUN Rust-vs-C diff ZERO lines over all 15
  reclaim scenarios (8063 lines); the prior 9-scenario prefix
  byte-preserved (7178); slub-init 2583 byte-identical; the
  existing corpora unaffected by the harness growth.

Probes P1/P2 DETECTED, P3 VACUOUS-as-predicted; all reverted
byte-identical (`md5sum -c` on the backup copies).

### The `__kmalloc_nolock_noprof` fold (C harness)

The dead FATAL stub is REPLACED by a modeled body (oracle_main.c,
after the gfp-bits block, forward-declaring the generated
`__do_kmalloc_node`): `gfp |= NOWARN|NOMEMALLOC` (INERT in the
harness buddy — no reclaim-reserve distinction, seeded-domain
outcome equality), `can_spin_trylock` TRUE, the
`__CMPXCHG_DOUBLE` gate PASSES on the modeled x86-64, the
larger-bucket RETRY arm single-threaded DEAD, the alloc sequence
IS the frozen `__do_kmalloc_node` chain with the NOLOCK flags
riding `ac->alloc_flags` — each leg cited at the site. This made
the `rd-bootstrap-empty` + re-bootstrap legs live on BOTH sides
with zero diff; the rust side takes the same chain through
`to_alloc_flags`/`alloc_empty_sheaf`.

### Retention deviation (documented model discipline)

On a sheaves-leg `call_rcu` Err (queue overflow) the entry stays
QUEUED and `irq_work_pending` is RE-ARMED — the pin's
`call_rcu` is infallible there, so the deviation follows the
M-B.33/34 retention precedent (never lose ownership); pinned by
`retention_on_rcu_queue_overflow` + `requeue_after_delivery`.

### Added to §5 (out of slice)

- The REAL `irq_work` raise/delivery machinery (`irq_work_queue`
  → llist + raise, the IRQ-exit hook, `irq_work_sync`): the
  corpus SCRIPTS delivery with `M` (pending-gated — an
  unqueued `M` runs nothing, pinned by the `rd-*` D columns).
  The irq_work subsystem port is its own future row (tracked in
  docs/inventory/08-functional-obligations.md).
