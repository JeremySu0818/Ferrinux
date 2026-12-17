# M-B.17b inc 2c evidence — the MCS slowpath + the qnodes (2026-12-17)

The qspinlock MCS slowpath mirror (kernel/locking/qspinlock.c:152-402)
+ the qnodes per-cpu variable (the payload section) + the contention
host tests (design `docs/design/concurrency-slice.md` §7).

## Result

**Boot matrix ×8 ALL DIFF-PASS** (image sha256
`34461222838794e665d59d88423fce2a960cc0e77b98d3ca0a67539a34d75e5d`,
record build-record-mb17b2c.json — this directory):

| # | files | comparison | verdict |
|---|-------|-----------|---------|
| 1-4 | ferrinux-mb17b2c-reg-{256,512,2048,4096} | compare_boot.py strict | DIFF-PASS ×4 |
| 5-8 | ferrinux-mb17b2c-flag-{256,512,2048,4096} | check_meminfo.py [1]-[4] + check_zonemap.py | DIFF-PASS ×4 |

- 8/8 RAN-TO-END; 0 `FERRINUX-PANIC-MODEL` / `MB5A: PANIC` markers —
  the f.2 section check (static_size 144 + the template containment) +
  the f.3 flow (the sizing/layout/copy/empirical check) all passed.
- Memory identity holds (m2048: 2090676K + 5952K = 2096628K; m4096:
  4184756K + 9024K = 4193780K) — the figures IDENTICAL to mb18f3 (the
  qnodes 64 B below the K granularity).

## The host tests (the contention verification)

- `rust/spinlock/tests/slowpath_tests.rs` 2/2: the 4-thread MCS
  queuing simulation (the start barrier — the guaranteed contention):
  the mutual exclusion (the counter == 200), the completion (no
  deadlock), the balanced per-cpu counts, the lock ends unlocked.
- The existing 16/16 (qnode 5 + helper 5 + qspinlock 6) unchanged.
- clippy 0.

## The slowpath mirror (the defconfig reduction)

- The pending fastpath (qspinlock.c:172-228) + the queue path
  (:234-401): the tail encoding, the waitqueue link, the node waits,
  the head handover, the successor unlock.
- The pv hooks (CONFIG_PARAVIRT_SPINLOCKS unset) + the lockevent
  stats (CONFIG_LOCK_STAT unset) + the tracepoints compile out.
- The McsSpinlock fields → atomics (the shared next/locked — the
  Relaxed + the fences = the C's WRITE_ONCE/READ_ONCE + the barriers;
  the layout preserved 16 B — the 2a layout pins unchanged).
- The SlowpathContext (the C's globals as parameters — qnodes/delta/
  unit_off/current_cpu; the no-global model, recorded).

## The qnodes per-cpu variable (the payload section)

- qspinlock.c:80 DEFINE_PER_CPU_ALIGNED(struct qnode, qnodes[4]) —
  4 × 16 = 64 B, ____cacheline_aligned = SMP_CACHE_BYTES 64 (the
  Mb18fQNodes wrapper carries the alignment).
- The lld placed the 64-aligned qnodes FIRST (offset 0) — the section
  layout: qnodes @0 (64), vmap_block_queue @64 (40), vfree_deferred
  @104 (40) → static_size = **144** (the f.2 check updated 80 → 144).
- The f.3 flow's empirical check: address-driven (the template_off
  from the address) — robust to the placement (passed).

## Files

- `ferrinux-mb17b2c-{reg,flag}-{256,512,2048,4096}-*.log[.meta]` — the
  boot captures.
- `build-record-mb17b2c.json` — the image build record.

## Notes

- The per-cpu wiring (the MB18F_PERCPU_STATE → the SlowpathContext
  builder): deferred to the consumer (the SMP slice — recorded; the
  payload is single-threaded — the slowpath never entered).
- The oracle (2d — the C differential — the invariants, not traces):
  the next sub-unit (open item (i)).