# Deferred free review of 11a9ce1..8ccb9f7

Reference Linux v7.3.9 d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5.
Host models use x86-64, one node and serialized execution. No closure
claim. The original gates and historical proofs remain in the register.

## SLUB

- Linux mm/slub.c 3024–3037 and 3548–3570 enqueue through the slab's
  embedded rcu_head. With 31 pending entries, a two-slab flush used to
  publish one slab, fail on the second and retry both. With 32, the head
  callback could never progress. Keep the external admission check.
  While dispatching, detached slabs beyond the inline FIFO use their
  two former list words for next PFN and enqueue generation. The cache
  comes from the still-live head page. Only the initial count runs.
  The pending iterator exposes both parts. The 40-slab case checks all
  identities in order and zero charge after the second grace period.
- Each successful detached group commits the remaining compacted sheaf
  prefix. Outside dispatch, a forced overflow after one group leaves
  exactly one pending object and retry frees it once.
- Linux flush_rcu_sheaf at 4130–4149 detaches this_cpu_ptr under local
  lock. Test CPU 1 with both slots populated, lock contention and a
  rejected handoff. CPU 0 must keep its original sheaf.
- Linux list_move at 8502 puts each empty slab first. Partial walk
  3051,3050 must enqueue 3050,3051. The first fixture lacked a main
  sheaf and now uses a capacity-zero cache to isolate the discard path.
- Linux clears PageLargeKmalloc at 6836. On 8ccb9f7 three release
  tests fail because debug_assert skipped the removal. Execute it
  unconditionally. The model still returns pages before clearing the
  mark to preserve its buddy error semantics.

Run from rust with cargo test --locked -p slub --no-fail-fast
--test shrink_tests --test rcu_tests. See before.log for the failures
and base-release.log for cargo test --release --locked -p slub
--test large_tests on an archive of the original rust tree.
The combined review also runs the original backing, smp and offline
differentials. Their existing corpus covers adjacent consumers.
The new failure cases are Rust regressions against source-derived
expectations. Actual reader quiescence and all-CPU flushing remain open.

## Workqueue and deferred vfree

Linux kernel/workqueue.c 2501–2518 restores local IRQ flags after
the pending-bit gate. On the old model a rejected CPU left IRQs off
and PENDING set, blocking retry. Admission now validates CPU first,
preserves the incoming pool lock and restores the claimed bit on
failure. The first vfree add unwinds its list on scheduling error.
Disabled and cancelled work retain the pin's distinct chain behavior.

The workqueue owner requires Pin and has no Clone or public mutable
pool state. Its Cell list heads stay in the pinned allocation outside
the RefCell used for counters. A worker drops that borrow around the
indirect call so a callback can queue work again. The embedded Work
retains the 32-byte layout. Its UnsafeCell link can only be written
through raw pointers under serialized queue access or exclusive
initialization. Sync permits immutable per-CPU templates. Safe shared
methods access atomic data and immutable fields. A barrier exposes
the whole parent for container_of and uses Cell for completion.
A self-flush cannot progress on the single worker, so it fails before
linking a stack barrier.

mm/vmalloc.c 3424–3439 overwrites the first word of the supplied area.
The raw entry and drain now require unsafe callers. They must keep
the aligned mapping and embedded work alive at fixed addresses and
serialize callbacks. Area accounting uses cells to avoid borrowing
the whole owner exclusively while an embedded work is linked.
Compile-fail tests check pinning and the unsafe call boundary.
The handler test compares against the actual INIT_WORK argument
because distinct casts of the same function can yield different addresses.

## Verification of the combined working tree

Logs with .gz retain the original output via gzip -n. The tests include
the paired changes atop 8ccb9f7. The standalone harness revision
headers identify the checkout before the two implementation commits.
The repository format gate also reformatted older files in these crates.

From rust, with the locked dependencies and the existing fixtures:

- cargo test --workspace --locked passed 1762 tests (workspace.log.gz).
- cargo test --release --locked -p slub -p vmalloc -p workqueue
  passed 291 tests (release-final.log.gz). release.log.gz and
  release-all.log.gz preserve the earlier large-free failures.
- cargo fmt --check -p workqueue -p vmalloc -p slub -p kernel-x86-64
  passed. cargo clippy --locked -p workqueue -p vmalloc -p slub
  --all-targets passed cleanly. For kernel-x86-64 use --all-targets
  --target x86_64-unknown-none. The host target lacks no_std panic
  support. The target's 25 payload warnings match the original rust
  archive with the same generated build_info_gen.rs. Compare sorted
  diagnostic headings in base-lint.txt and payload-lint.txt.
- MIRIFLAGS="-Zmiri-ignore-leaks" cargo +nightly miri test --locked
  -p workqueue -p vmalloc --test pool_tests --test work_tests
  --test vfree_tests --test percpu_var_tests passed 31 tests.
  Fixtures intentionally leak boxes for static lifetime. Miri caught
  stale pool pointer permissions, callback provenance and aliased
  mutable references during development. The passing logs retain its
  integer-to-pointer warnings. Exposed provenance limits detection.
- The same Miri run with --test workqueue_oracle_dump, file access
  enabled via -Zmiri-disable-isolation, FERRINUX_WORKQUEUE_SCENARIOS
  set to tools/oracle/workqueue/scenarios.txt and FERRINUX_WORKQUEUE_DUMP
  set to a temporary file also passed. Comparing with the pinned C
  oracle gave 1931 identical lines, SHA256
  aef2440e4db612081cc6c95f93c52077f3cde0bb5973dd7a81fcc763c309112e.

From the root, tools/oracle/{backing,smp,offline,workqueue}/run.sh
passed 4, 7, 6 and 19 scenarios respectively with identical dumps.
The worker model remains serialized. Scheduler-driven concurrency,
unbound pools, BH and rescuer execution remain outside these tests.

For each label review-8ccb9f7 and review-final-8ccb9f7, ran
cargo run --locked -p xtask -- build --milestone "$label"
--record "build-record-$label.json", then cargo run --locked -p xtask
-- verify dist/ferrinux-mb1-x86_64.bin and bash tools/tests/run_matrix.sh
"$label" with FERRINUX_QEMU set to the pinned 11.1.4 binary.
Both matrices passed 20/20 with all eight completion markers. The first
image needed one PIT retry on flag4096. The final image includes the
release removal and self-flush guard and passed without retries.
See dist build records, build logs, matrix ledgers and flag4096.try1.log.gz.

## Acceptance workers
Reference d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5
Revision 7e91a2fbb23ea70d99c6e66d9fd6282cda01139a
Configuration x86-64 four CPU system_percpu_wq model, frozen workqueue corpus, serialized worker dispatch with the scope described above
Upstream kernel/workqueue.c:2501-2518 queue_work_on saves IRQ state and claims PENDING before enqueue
Implementation rust/kernel/workqueue/src/pool.rs:1545-1589 queue_work_on owns admission and IRQ recovery while the pinned owner retains the heads
Consumer rust/mm/vmalloc/src/vfree.rs:187-231 vfree_atomic schedules its embedded work on the first add to the local chain
Counterexample Two areas on CPU 1 predict one pending work and a reverse chain. Both observations for flush-chainwork show returns 1 then 0 and one queued vq1. See verify-workers-desc.log observations and miri-dump.txt.gz lines 1734–1769.
Failure In vfree-cancel-stuck, cancel removes the work and the second add leaves both nodes pending with zero executions. Explicit rescheduling drains them in cancel_work_sync_leaves_areas_pending. The model-only invalid CPU error preserves the original data word and allows retry in rejected_cpu_leaves_work_and_irq_reusable.
Command tools/oracle/workqueue/run.sh
Internal Q, P and R records for flush-chainwork show CPU 1 refcount 2 and AR2 before AR1, then refcount 1 and an empty chain after completion. See miri-dump.txt.gz lines 1752–1787 and both JSON paths.
External Flush returns 1 with two areas and three pages released, then 0. The per-CPU routing, cancellation and in-exec requeue cases agree on both sides.
Constants WORKER_DESC_LEN = 32 (include/linux/workqueue.h:99) and WQ_NAME_LEN = 32 (kernel/workqueue.c:130)
Result All 19 Linux observations match the 19 Rust observations including queued per-CPU execution, cancellation and completion before teardown. After updating WORKER_DESC_LEN and WQ_NAME_LEN to 32 (strscpy NUL-terminated copy in copy_cstr) and syncing stale worker_run comments, 1763 workspace tests (workspace-desc-fix.log.gz), 292 release tests (workqueue/vmalloc/slub), 32 Miri tests and the 19-scenario oracle all pass. The scheduler and all-CPU SLUB flush retain separate obligations.
Log docs/evidence/review-8ccb9f7/verify-workers-desc.log
Gaps none
