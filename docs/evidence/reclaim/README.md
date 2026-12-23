# Reclaim retention (active ID `reclaim`, pin d88db0af)

The `pcs_flush_all` `rcu_free` handoff (mm/slub.c:3048-3073,
`call_rcu` at :3070) is infallible upstream: once detached from
`pcs->rcu_free`, ownership transfers exactly once. The bounded
model queue gave the handoff a failure mode with no matching
cleanup. Reproduction (five failing tests on HEAD `11a9ce1`
production code): `before-overflow-ownership.log` — overflow
cleared the pending slot (`4294967295 == SHEAF_NONE`), a failed
spare flush lost both detached sheaves, and a callback failure
silently emptied the queue (`left: []`).

Fixes (`rust/mm/slub/src/rcu.rs`, `rust/mm/slub/src/flush.rs`):

- `flush_rcu_free` returns the sheaf to its `pcs->rcu_free` slot
  when `call_rcu` rejects the handoff.
- `pcs_flush_all` returns both detached sheaves to their pcs
  slots when the spare flush/free fails, and the `rcu_free`
  sheaf when the handoff is rejected.
- `synchronize_rcu` dispatches the callbacks queued at
  grace-period start in place, removing each entry only after
  its callback succeeds; entries appended during the dispatch
  wait for the next period, and a failed callback keeps itself
  and the unrun remainder queued (no requeue-copy, so no
  overflow-loss window). `RcuQueue::remove_at` replaces `drain`.

Tests (internal ownership vs. external release/reuse traced
separately): `flush_rcu_free_overflow_retains_slot`,
`flush_rcu_free_overflow_retry_defers_and_frees_once`,
`sync_rcu_nested_slab_free_waits_next_gp` (nested
`free_slab_deferred` ← `__slab_free` slab_empty),
`sync_rcu_callback_failure_preserves_pending_fifo` (rcu_tests);
`shrink_flush_overflow_retains_and_retries` (through the real
caller `kmem_cache_shrink`),
`pcs_flush_all_failed_spare_flush_restores_slots` (flush_tests).

Results: `after-reclaim-retention-slub.log` (170 slub tests,
incl. the 6 new), `after-reclaim-retention-workspace.log`
(1715 workspace tests), fmt + clippy `-p slub` clean,
`payload-verify-20261223.log` and
`matrix-reclaim-retention-20261223.log` (image
`73abbaac9520e09ed20c3147dea8388a34676fc9762fcb8efd538ff8cccfd46f`,
build record `dist/build-record-reclaim-retention-20261223.json`).

`discard` recheck against the retained queue (`kmem_cache_free`
caller, the pfmemalloc slow path): the TYPESAFE last-object free
rejects on a full queue before the freelist merge/list detach/
`dec_slabs` (existing `__slab_free` capacity gate), retries into
a single deferral after a grace period, releases exactly once at
the next, and the page is re-taken by a later `new_slab`
(reuse); the plain-cache discard ignores queue capacity and
releases immediately (`discard_typesafe_last_free_queue_full_
rejects_then_defers_once`, `discard_plain_last_free_ignores_full_
queue` in free_tests; `after-discard-recheck-*.log`, 172 slub /
1717 workspace). The failed-detach direction is structurally
consistent (`remove_partial` precedes `dec_slabs`, both after
the gate; no in-consistent-state input reaches it). The barn
flush direction reuses the same deferred release and passes
unchanged (`shrink_barn_flush_uses_the_same_typesafe_discard_
gate`, `shrink_defers_typesafe_pages_and_preserves_ownership_on_
queue_failure`).

Open: the acceptance harness under `context.py --verify` has not
been run; grace periods, SMP and all-CPU flush remain unverified
(carried from the [cache-shrink handoff](../cache-shrink/README.md));
the failure-model limit where a mid-bulk free error leaves
earlier slab groups already applied (upstream corruption
territory, recorded in the RCU row of
[slub-locking-audit](../../inventory/slub-locking-audit.md)).
