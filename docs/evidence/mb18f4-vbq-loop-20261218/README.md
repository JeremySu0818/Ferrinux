# M-B.18f.4b/c evidence — the vbq loop body (2026-12-18)

The vmap_init per-cpu loop (mm/vmalloc.c:5542-5552 — the
vmap_block_queue/vfree_deferred initializer between the vmap_area cache
:5540 (mb16c) and vmap_init_nodes :5558 (mb19b)) + the primitive crates
it lands: `rust/list` (ListHead/INIT_LIST_HEAD — list.h:27/:51-55) and
`rust/workqueue` (Work/INIT_WORK — workqueue_types.h:16-23 +
workqueue.h:293-312, the !LOCKDEP/!DEBUG_OBJECTS legs), the spinlock
crate's `spin_lock_init` (spinlock.h:336-340 → __ARCH_SPIN_LOCK_
UNLOCKED val 0, qspinlock_types.h:49), and the xarray `xa_init_flags`
spin-leg store performed faithfully. The vmalloc layout types
(`VmapBlockQueue`/`VfreeDeferred`) now EMBED the real primitive types
(xarray::XArray / llist::LlistHead / workqueue::Work / list::ListHead —
byte-identical layouts, re-pinned by the layout tests).

## Result

**Boot matrix ×8 ALL DIFF-PASS** (image sha256
`d7358ccfc230d6e1f3ec5b54358d12a34b434277bf2703de29c6c731dcb1c5f2`,
record `build-record-mb18f4.json` — this directory):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb18f4-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 (cmp-reg-*.txt) |
| 5-8 | ferrinux-mb18f4-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] + check_zonemap.py | DIFF-PASS ×4 (cmp-flag-*-*.txt) |

- 8/8 RAN-TO-END; 0 `PANIC` lines in any capture — the loop ran
  SILENTLY on all 4 flag configs (the golden emits nothing here) and
  the boot verification pass (every stored field re-read + pinned per
  cpu) passed. The flag-256 log carries the 041218Z stamp (the other
  7 041216/041219Z) — the matrix ran 04:12 UTC.
- Memory identity holds: m2048 2090672K available + 5956K reserved =
  2096628K total (the [3] hard check); the available/reserved split
  shifted -4K vs the mb18f3 captures (the image-specific §3.4 policy —
  payload data growth from the x.5/18f.4 code; total + identity
  invariants unaffected).

## The empirical check (the boot-level verification)

`mb18f4_vbq_init` (payload) runs the C five-store sequence per possible
cpu over the f.3 embed-chunk instances (`per_cpu_ptr` via the published
MB18F_PERCPU_STATE layout+delta), then re-reads every field and pins:
`lock.val == 0`; `free.next == free.prev == &vbq->free` (the EMBEDDED
list_head address — offset 8); `list.first == 0`; `wq.data ==
WORK_STRUCT_NO_POOL = 0xFFFFFE00000` (the hand-derived encoding:
POOL_SHIFT 21 = FLAG_BITS 4 + OFFQ_FLAG 1 + DISABLE 16; POOL_BITS 31;
workqueue.h:61-107); `wq.entry` self-link at offset 8+8; `wq.func ==
the stored handler`; `vmap_blocks` xa 0/0/0. PASSED on all 4 flag
configs (any mismatch → the fail-loud `FERRINUX-PANIC-MODEL: vbq init
verification failed` sentinel — fired 0 times).

## Host tests (hand-derived pins)

- `rust/list/tests/list_tests.rs` (3) — layout 16 B, the self-link +
  the EMBEDDED-field address identity.
- `rust/workqueue/tests/work_tests.rs` (3) — Work 32 B (data 0/entry
  8/func 24), the NO_POOL bit-derivation (0xFFFFFE00000, flags clear),
  the INIT_WORK store matrix.
- `rust/spinlock/tests/helper_tests.rs` `spin_lock_init_writes_
  unlocked` — trylock val 1 → re-init writes 0 (the store observed).
- `rust/vmalloc/tests/percpu_var_tests.rs` — layout pins re-pinned on
  the embedded primitive types + `vbq_loop_body_stores` (the exact
  vmalloc.c:5546-5552 sequence over zeroed instances, all expected
  values hand-derived).
- Gates: workspace 68 suites ok; clippy `--no-deps` 0 for list/
  workqueue/spinlock/xarray/vmalloc; kernel-x86-64 no-std check clean
  (its clippy warning set byte-identical to the HEAD baseline —
  verified via a HEAD worktree: 8 pre-existing, +0 new).

## The delayed_vfree_work boundary (recorded)

`INIT_WORK(&p->wq, delayed_vfree_work)` (:5551) STORES only the
handler pointer (the INIT_WORK chain is pure stores — workqueue.h:302-
312); the loop never queues. The handler body (vmalloc.c:3408-3416 —
container_of + llist_del_all + the vfree loop) belongs to the vfree
unit; the payload carries the pointer of a panic-model sentinel
(`FERRINUX-PANIC-MODEL: delayed_vfree_work fired` — fired 0 times,
unreachable pre-workqueue-machinery). Trigger recorded: the first
vfree_atomic caller (the scheduler-phase workqueue unit).

## The no-std/oracle scope note

No C oracle for this unit: the loop body is five scalar stores + the
self-address semantics — verified by the hand pins (above), the
layout-identity tests against the primitive crates, and the boot gate
(the per-cpu instances live in memory the golden observes only via
these invariants). The WORK_DATA_INIT/INIT_LIST_HEAD/xa_init encodings
were pinned directly from the frozen headers (cited line-by-line in
`rust/{list,workqueue}/src/lib.rs`).
