# Phase 3.2 design — concurrency primitives (the vmalloc_init unlock +
the locking/atomics bedrock)

> Slice rule (PLAN §4 Phase 3+): design note citing baseline source
> paths → implementation → unit tests → differential tests →
> `status-map.json` update. All baseline citations below were read and
> line-verified against the frozen tree `/home/jeremy/ferrinux-ref/linux`
> (v7.3.9, `d88db0afbbce`) on 2026-12-17. Baseline = specification;
> this note is analysis, not code.

## 1. Trigger + scope

PLAN item 2: **interrupts/timers → concurrency primitives (atomics,
locking, RCU semantics)**. Phase 3.1 (boot/memory-map → buddy → page
tables/VM) is COMPLETE (M-B.5–M-B.16; the page-tables/VM slice's
modelable content — the ptlock + vmap_area caches — exhausted at
M-B.16c, design §3.19). The recorded decision defers the M-B.5d IDT
bridge (interrupts) to "the first exception-safe unit" (PROGRESS
M-B.11c record) — so the immediate Phase 3.2 focus is the CONCURRENCY
PRIMITIVES half, which:

- UNLOCKS the deferred rest of vmalloc_init (design §3.19:
  vmap_init_nodes/vmap_init_free_space/per-cpu vbq+vfree/shrinker —
  spinlock/rbtree/xarray/workqueue/kmalloc_objs).
- Is the bedrock for the entire remaining kernel (locking underpins
  the task model, scheduler, VFS, net — PLAN items 3–6).

Explicitly NOT in this slice (tracked, dependency-ordered later):
interrupts/timers proper (the IDT bridge — "first exception-safe
unit"), the task model/scheduler (Phase 3.3), the higher-level locks
(mutex/rwlock/semaphore) + RCU (later Phase 3.2 sub-units).

## 2. The concurrency-primitive landscape (scope gauge, LOC)

The baseline locking/concurrency surface (frozen tree):

- **spinlock**: include/linux/spinlock.h (701) + spinlock_types.h (78)
  + kernel/locking/spinlock.c (458) + the qspinlock core:
  kernel/locking/qspinlock.c (432) + qspinlock.h (201) +
  include/asm-generic/qspinlock.h (184) + qspinlock_types.h; x86:
  arch/x86/include/asm/spinlock.h (44) + asm/qspinlock.h +
  asm/spinlock_types.h. The x86 spinlock IS the generic qspinlock
  (arch/x86/include/asm/spinlock.h:26 `#include <asm/qspinlock.h>` —
  "fair FIFO ticket locks" comment is stale; the impl is queued).
- **lockdep**: kernel/locking/lockdep*.c — COMPILED OUT (CONFIG_
  DEBUG_LOCK_ALLOC unset, defconfig).
- **mutex/rwlock/semaphore/percpu-rwsem/osq**: kernel/locking/*.c —
  higher-level (later sub-units).
- **atomics/barriers**: include/linux/atomic.h (84) +
  include/asm-generic/barrier.h (306) — the memory-ordering bedrock.
- **RCU**: include/linux/rcupdate.h + kernel/rcu/ — later sub-unit.

## 3. The defconfig reduction (the faithful core)

The defconfig (builds/defconfig-20261217T021654Z/.config) compiles out
the debug/lockdep variants:

- CONFIG_DEBUG_LOCK_ALLOC unset → NO lockdep (the `__key`/`LD_WAIT_*`
  lockdep args in raw_spin_lock_init, spinlock.h:102-109, are compiled
  out — the simple path spinlock.h:113/336).
- CONFIG_DEBUG_SPINLOCK unset → no magic/owner fields (raw_spinlock =
  arch_spinlock_t only — spinlock_types.h; the ptlock object_size = 4
  derivation, M-B.16b).
- CONFIG_PREEMPT_RT unset → spinlock_t = raw_spinlock (spinlock_types.
  h:14-30 — the non-RT mapping).
- CONFIG_LOCKDEP support symbol present but the lockdep MACHINERY is
  gated off (LOCKDEP_SUPPORT=y is the arch capability, not the enable).

So the faithful spinlock core = the **qspinlock** (arch_spinlock_t =
the qspinlock union, include/asm-generic/qspinlock_types.h:14-44 —
atomic_t val 4 bytes; the locked/pending/tail/locked_pending union
views) + the queued_spin_lock acquire/release (x86 asm/qspinlock.h →
kernel/locking/qspinlock.c) + the spin_lock_init/spin_lock/spin_unlock
API (the simple defconfig path).

## 4. Dependency order + the first sub-unit

The concurrency-primitive dependency order (derived from source):

1. **atomics/barriers** — the memory-ordering bedrock. In Rust these
   map to `core::sync::atomic` (the language's atomics, correct
   orderings) + the compiler fence intrinsics. Modeling = a thin
   wrapper + the memory-ordering verification (the smp_mb/read/write
   semantics). FOUNDATIONAL, BOUNDED.
2. **spinlock (qspinlock)** — THE FIRST SUB-UNIT (M-B.17). The locking
   foundation; the vmalloc_init unlock (spin_lock_init for the per-cpu
   vbq). Bounded core (~817 LOC qspinlock + the x86 arch hooks) → a
   `rust/kernel/locking/spinlock` crate (library, host unit tests — the slub/buddy
   pattern), integrated into the payload when a consumer lands (the
   vmalloc_init per-cpu init).
3. mutex/rwlock/semaphore — higher-level locks (later sub-units; built
   on the spinlock).
4. RCU — read-copy-update (later sub-unit).

**The first sub-unit (M-B.17)**: the `rust/kernel/locking/spinlock` crate — the
qspinlock core model (the arch_spinlock_t 4-byte union + the
queued_spin_lock acquire/release + the memory orderings) over the
defconfig core (no lockdep/debug), with host unit tests (the
lock/unlock semantics + the memory-ordering invariants + the 4-byte
layout). The atomics bedrock (Rust core::sync::atomic) is used
directly (no wrapper needed initially — recorded as a decision).

## 5. The vmalloc_init integration trigger

The deferred rest of vmalloc_init (design §3.19) consumes:
- spinlock (spin_lock_init for the per-cpu vmap_block_queue) — M-B.17.
- rbtree (vmap_init_free_space — free_vmap_area_root) — a data-
  structure primitive (lib/rbtree.c — a later sub-unit/slice).
- xarray (xa_init for vbq->vmap_blocks) — lib/xarray.c (later).
- workqueue (INIT_WORK for vfree_deferred) — kernel/workqueue.c (later
  Phase 3.2+ — large).
- kmalloc_objs (vmap_init_nodes) — the SLUB crate (kmalloc_objs API —
  a small SLUB extension).

So the vmalloc_init completion spans M-B.17 (spinlock) + the data-
structure/workqueue primitives (later). Recorded as the integration
trigger (the slice does NOT complete vmalloc_init alone).

## 6. Verification strategy (slice-level)

1. **Rust host tests** (the `rust/kernel/locking/spinlock` crate): the lock/unlock
   semantics, the memory-ordering invariants, the 4-byte qspinlock
   layout, the single-CPU no-contention path + the multi-CPU contention
   path (the queued handoff) — crafted-input matrices.
2. **C oracle harness** (tools/oracle/spinlock/ — if feasible): the
   frozen qspinlock core compiled on host with stubs; deterministic
   lock/unlock sequences; raw outputs as evidence. (The qspinlock is
   timing/contention-sensitive — the oracle compares permitted outcomes
   + invariants, not arbitrary traces, per PLAN §5.)
3. **Payload integration**: the spinlock crate integrated when a
   consumer lands (the vmalloc_init per-cpu init) — the boot matrix
   regression gate (the reg ×4 strict protocol unaffected — the
   primitive is silent).
4. Evidence classes per sub-unit in PROGRESS.md; `unverified` never
   counted as done.

## 7. Decomposition (each = one commit)

- M-B.17a: this design analysis (the slice scope + the first sub-unit).
  **LANDED 2026-12-17** (commit 08d169f).
- M-B.17b: the `rust/kernel/locking/spinlock` crate — the qspinlock core (the
  arch_spinlock_t layout + the queued_spin_lock acquire/release + the
  memory orderings) + host unit tests. **INCREMENT 1 LANDED
  2026-12-17** (commit cbae020): the crate scaffold (no_std lib +
  workspace member) + the COMPLETE bitfield layout (qspinlock_types.h:
  46-92) + the constants + the FAST PATH (asm-generic/qspinlock.h:46-
  162 over core::sync::atomic) + 6 host unit tests (the non-contended
  path) + clippy clean + the x86_64-unknown-none build.
  **INCREMENT 2 (the MCS slowpath — qspinlock.c:152)**: the per-cpu
  runtime landed (M-B.18f.2/.3 — the section + the embed flow + the
  delta producer) → the slowpath UNBLOCKED; decomposed:
  - **2a LANDED 2026-12-17**: the qnode models (McsSpinlock 16 B —
    mcs_spinlock.h:4-8; QNode 16 B — qspinlock.h:40-45,
    PARAVIRT_SPINLOCKS unset) + _Q_MAX_NODES 4 (qspinlock.h:16) +
    encode_tail/decode_tail/grab_mcs_node (qspinlock.h:52-75) + 5 host
    tests (qnode_tests.rs) + clippy clean. The qnodes per-cpu variable
    (qspinlock.c:80 DEFINE_PER_CPU_ALIGNED) lands with 2c (the first
    consumer — the queue path).
  - **2b LANDED 2026-12-17**: the atomic helpers (queued_fetch_set_
    pending_acquire — qspinlock.h:183-187/the arch qspinlock.h:16-31;
    clear_pending :86-89; clear_pending_set_locked :99-102; xchg_tail
    :158-173; set_locked :196-199) + _Q_LOCKED_PENDING_MASK (qspinlock.
    h:77) + 5 host tests (helper_tests.rs) + clippy clean. The
    byte-store helpers map to the atomic fetch_and/fetch_or (the
    observably equivalent — the queued_spin_unlock precedent).
  - **2c LANDED 2026-12-17**: the MCS slowpath mirror (qspinlock.c:
    152-402 — the pending fastpath :172-228 + the queue path :234-401;
    the pv hooks/lockevent stats/tracepoints compile out — the
    defconfig reduction) + the SlowpathContext (the C's globals as
    parameters — qnodes/delta/unit_off/current_cpu) + the McsSpinlock
    fields → atomics (the shared next/locked — the Relaxed + the
    fences = the C's WRITE_ONCE/READ_ONCE + the barriers; the layout
    preserved 16 B) + the qnodes per-cpu variable (the payload section
    — qspinlock.c:80 DEFINE_PER_CPU_ALIGNED — 4 × 16 = 64 B, 64-aligned
    via the Mb18fQNodes wrapper) + the f.2 check update (static_size
    80 → 144 — the lld placed the 64-aligned qnodes first) + the
    contention host tests (slowpath_tests.rs 2/2 — the 4-thread MCS
    queuing simulation with the start barrier: the mutual exclusion +
    the completion + the balanced counts) + the boot matrix ×8 ALL
    DIFF-PASS (image 34461222…5d). The per-cpu wiring (the state →
    the context builder): deferred to the consumer (the SMP slice —
    recorded). NEXT: **2d** (the oracle — the C differential).
- M-B.17c: the payload integration hook (the spin_lock_init primitive
  exposed; the vmalloc_init per-cpu consumer — gated on the data-
  structure/workqueue primitives). **RESOLVED via M-B.18f.4b/c
  2026-12-18 (11ba724 — docs/evidence/mb18f4-vbq-loop-20261218/)**:
  the spin_lock_init primitive is exposed (spinlock crate — the
  spinlock.h:336 leg) and consumed per-cpu (vbq->lock — vmalloc.c:
  5547, boot-verified ×4 configs). The SlowpathContext qnodes runtime
  wiring STAYS deferred: the queued_spin_lock_slowpath runs only
  under CONTENTION — the baseline early boot (pre-smp_init, payload
  scope) queues zero times (the golden boots execute the slowpath 0
  times; the paths are covered by the 2c contention host tests + the
  2d C-oracle DIFF-PASS). Trigger: the first contended consumer (the
  SMP bring-up / scheduler slice).
- **The llist primitive LANDED 2026-12-17** (rust/lib/llist — include/linux/
  llist.h 317 LOC + lib/llist.c): the LlistHead/LlistNode (8 B each —
  llist.h:56-62) + the operations (init_llist_head :71-74 /
  init_llist_node :84-87 / llist_on_list :98-101 / llist_empty :216-
  219 / llist_next :221-224 / llist_add_batch :234-245 / llist_add
  :263-266 / llist_del_all :281-284 / llist_del_first lib/llist.c /
  llist_del_first_init :303-310 / llist_del_first_this lib/llist.c /
  llist_reverse_order lib/llist.c) + 9 host tests (llist_tests.rs —
  the single-threaded + the concurrent add/del — the lockless cmpxchg
  loops) + clippy 0. The raw-pointer model (the C's pointer API — the
  node addresses as u64). The payload integration (the vfree_deferred
  list vmalloc.c:5550): deferred (the vbq loop — blocked on
  workqueue/xarray).
- **The xarray FOUNDATION (x.1) LANDED 2026-12-17** (rust/lib/xarray —
  include/linux/xarray.h 1915 LOC + lib/xarray.c 2486 LOC): the
  constants (XA_CHUNK_SHIFT 6/SIZE 64/MASK 63 — BASE_SMALL unset;
  XA_MAX_MARKS 3/XA_MARK_LONGS 1; XA_ZERO_ENTRY 1030/RETRY 1026;
  XARRAY_MULTI=y — reference defconfig .config:5108) + the entry
  encoding (value :60-86 / internal :149-176 / node :1256-1271 /
  sibling :1274-1295 / pointer-tag :101-134 / err :205-229) + the
  struct models (XArray 16 B — xarray.h:300-305; XaNode 576 B —
  xarray.h:1168-1184, offsets pinned) + xa_init/xa_init_flags/xa_empty
  :382-412 + the RCU pointer helpers (rcu_assign_pointer/rcu_dereference/
  rcu_dereference_protected — rcupdate.h:567-576/barrier.h:171-203) +
  11 host tests (xarray_tests.rs) + clippy 0. The tagged-pointer model
  (entries as u64 — the llist raw-pointer precedent). The tree ops are
  the later sub-units (x.2 traversal / x.3 mutation / x.4 API).
- **The xarray xas TRAVERSAL (x.2) LANDED 2026-12-17** (rust/lib/xarray):
  the XaState model (xarray.h:1354-1365 — 56 B, offsets pinned) +
  XA_STATE/XA_STATE_ORDER + the read-path traversal (xas_start
  xarray.c:182-203 / xas_descend :204-220 / xas_load :237-251 +
  xas_reload xarray.h:1614-1632) + the helpers (xas_valid/invalid/
  error/set_err/reset/retry xarray.h:1435-1540 + get_offset
  xarray.c:145-148 + xa_entry/xa_is_retry/xa_zero_to_null) + XAS_BOUNDS/
  XAS_RESTART + 7 host tests (the single-entry/empty/two-level/sibling
  trees + the helpers) + clippy 0. The node derefs are the unsafe (the
  caller's invariant).
- **The xarray READ-PATH API (x.3) LANDED 2026-12-17** (rust/lib/xarray):
  xa_load xarray.c:1617-1630 + xas_find :1396-1444 + xas_move_index/
  xas_next_offset :156-167 + xa_parent xarray.h:1240-1245 + xas_not_node
  :1488-1491 + the rcu_read_lock/unlock no-ops (rcupdate.h:110-120 —
  the early-boot no-scheduler reduction, recorded) + 5 host tests +
  clippy 0. The mutation (xas_store/xas_create/node cache) is DEFERRED
  to x.4 (blocked on the RCU call_rcu node-free + the slub node cache).
- Later sub-units: mutex/rwlock/semaphore; RCU; the data-structure
  primitives (rbtree ✓ / xarray foundation ✓ + traversal ✓ + read-path
  ✓) + kmalloc_objs (the vmalloc_init unlock).

## 8. Open items

- (i) the qspinlock memory-ordering fidelity (the smp_load_acquire/
  smp_store_release + the cpu_relax pauses — verify against the frozen
  qspinlock.c; the oracle compares invariants, not traces).
- (ii) the x86 arch hooks (asm/qspinlock.h — the queued_spin_lock
  inline asm vs the generic C) — model the generic C core (the x86
  asm is an optimization; the semantics are the generic qspinlock).
- (iii) the contention path (the MCS-like queuing slowpath) — the
  single-CPU early-boot payload never contends; the multi-CPU path is
  unit-tested (host) but not boot-exercised (single-threaded boot).
- (iv) the atomics-wrapper decision (Rust core::sync::atomic used
  directly vs a thin wrapper) — recorded: direct (the language
  atomics are correct; a wrapper adds no fidelity).
- (v) the vmalloc_init completion sequencing (spinlock M-B.17 → the
  data-structure/workqueue primitives → vmalloc_init integration).
- (vi) **THE MCS SLOWPATH PER-CPU/SMP BLOCKER (M-B.17b increment 2 —
    recorded 2026-12-17)**: the slowpath queue path (qspinlock.c:234-
    348) is DEEPLY tied to the per-cpu/SMP infrastructure the payload/
    crate does not yet have: `qnodes` (a `struct qnode __percpu` array
    — qspinlock.h:41 — `struct qnode { struct mcs_spinlock mcs; int
    count; }`), `this_cpu_ptr(&qnodes[0].mcs)` + `node->count++`
    (qspinlock.c:237-238), `smp_processor_id()` (:239), `decode_tail`
    → `per_cpu_ptr(&qnodes[idx].mcs, cpu)` (qspinlock.h:62-68),
    `grab_mcs_node` (qspinlock.h:72 — the per-cpu node selection),
    `xchg_tail` (:299), `arch_mcs_spin_lock_contended` (:313 — x86
    smp_cond_load on node->locked), the `mcs_spinlock` struct
    (mcs_spinlock.h). The defconfig reduction HELPS but does not
    remove the core dependency: CONFIG_PARAVIRT_SPINLOCKS unset → the
    pv hooks (pv_enabled/pv_queue/pv_init_node/pv_wait_node/pv_wait_
    head_or_lock) compile out; CONFIG_LOCK_STAT unset → the lockevent
    stats compile out. What REMAINS is the per-cpu node allocator +
    smp_processor_id + the MCS struct — the per-cpu allocator
    (mm/percpu.c ~3200 LOC — the M-B.15 analysis covered the sizing/
    window; the ALLOCATOR mechanism is unbuilt). The per-cpu allocator
    is a KEY PREREQUISITE for: the slowpath (qnodes), vmalloc_init's
    per-cpu vmap_block_queue (per_cpu(vmap_block_queue, i)), + SMP
    generally. ALTERNATIVES considered: (a) model per-cpu nodes as a
    host-side representation (thread-local/array) for host tests —
    REJECTED (not faithful to the kernel's per_cpu_ptr/this_cpu_ptr
    semantics); (b) defer the slowpath until the per-cpu allocator
    exists — CHOSEN (honest; the fastpath covers single-threaded use).
    CONSEQUENCE: the spinlock crate is "fastpath complete (increment
    1); slowpath blocked on per-cpu (increment 2)". The per-cpu
    allocator is a future dependency-ready unit (it unblocks the
    slowpath + the vmalloc_init vbq + SMP).