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
`payload-verify-20261223.log` — see below for the matrix, which
is NOT a clean pass (image
`73abbaac9520e09ed20c3147dea8388a34676fc9762fcb8efd538ff8cccfd46f`,
build record `dist/build-record-reclaim-retention-20261223.json`).

Matrix `reclaim-retention-20261223`
(`matrix-reclaim-retention-20261223.log`): all 20 golden
comparisons PASS, but ALL 8 boots (reg/flag × 256/512/2048/4096)
ended `FERRINUX-PANIC-MODEL: portprobe device-drift out of model
0x2` before the init completion marker (`attempts.txt` ledger: 8×
`final=no-completion-sentinel`). Per the script's 2026-12-19
hardening rule a cmp PASS is not proof of reaching the model end,
so the boot gate stays OPEN — the retention change is host-model
failure-path only and the protocol-line equivalence passing is
consistent with that, but the payload was never observed booting
to completion on this image. Root cause (established in commit
`37ab9f8`, `docs/evidence/qemu-atapi-identify-drift/README.md`):
the host upgrade from QEMU 11.1.4 to 11.2.0 altered ATAPI IDENTIFY
words 80/93 so `ata_id_is_sata` became true and `ata_dev_knobble`
became false, causing the `portprobe device-drift out of model 0x2`
guard (`rust/arch/x86/kernel/kernel-x86-64/src/main.rs:2335-2343`,
fixture census) to fire — not a payload regression and not host
load (the earlier `~20-load` hypothesis was disproved by the
fixed-binary QEMU 11.2.0 vs 11.1.4 control pair). Disposition: the
`reclaim-retention-20261223` run on image
`73abbaac9520e09ed20c3147dea8388a34676fc9762fcb8efd538ff8cccfd46f`
was never re-run under pinned QEMU 11.1.4 and remains formally open
on record, while later pinned-QEMU (`FERRINUX_QEMU` 11.1.4) matrices
on successor images carrying the retention code (including
`review-final-8ccb9f7`, 20/20 with 8/8 completion markers and zero
retries in `docs/evidence/review-8ccb9f7/README.md`) passed cleanly.
Commit `2f0cd50` recorded a premature "20/20, exit 0, no retries"
claim for a truncated 0-byte log and is corrected by this record
(history preserved).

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

## M-B.25 — live sheaf flush + callback path under pressure (2026-12-25)

The differential slice PROGRESS queued as "compare the live sheaf
flush and callback path under reclamation pressure against the pin".
Until now the oracle's `call_rcu` (M-B.24) only ENQUEUED: no advance op
ever ran a callback, so the frozen `rcu_free_sheaf_nobarn` /
`rcu_free_slab` bodies — `__rcu_free_sheaf_prepare` →
`sheaf_flush_unused` → `__kmem_cache_free_bulk` → `__slab_free` →
`discard_slab` → deferred/inline `free_slab` → `free_empty_sheaf` —
were a recorded dead body on the C side while the Rust model's
`synchronize_rcu` dispatched them: never compared.

This unit adds the grace-period ADVANCE (`X`) to both sides: the
harness extracts the FIFO snapshot (pop-before-invoke, the pin's
`rcu_do_batch` ready-batch extraction, kernel/rcu/tree.c) and invokes
the FROZEN callbacks; a `call_rcu` from a running callback joins a
LATER advance. The mirror drives the production
`slub::rcu::synchronize_rcu` (snapshot-count FIFO loop + the
dispatch-time linked slab suffix). Corpus
`tools/oracle/reclaim/scenarios.txt` (5 scenarios, `run.sh` = the
closure-shape driver, `observations.py` = the JSONL converter with the
X record): the nobarn callback body (flush + slab discards + sheaf
`kfree`), the DIRECT `rcu_free_slab` deferral leg (bulk-free fallback
past the saturated sheaf, `__free_to_pcs_batch` no_empty,
`__slab_free` min_partial-gated discards), and the pressure cycle
where the dispatched sheaf flush defers ANOTHER slab mid-advance
(echo `X 2` then `X 1` — the survivor is the next batch;
`rc-nested-advance` ENDS with it queued, the `W slab rcu120 3215`
witness; `rc-nested-drain` advances to quiescence and re-allocates
through the returned blocks).

Result: C vs Rust dumps BYTE-IDENTICAL (2193 lines,
`m25-callback-dump-20261225.txt`), oracle ×8 and mirror ×8
deterministic, observations pair identical
(`m25-observations-20261225.jsonl`); full log
`m25-callback-pressure-20261225.log`. Pre-change oracle vs new on the
closed corpora (slub-init 2583, offline 1639, backing 799 lines): all
byte-identical — the X op is additive, no closed-row behavior moved.
Counterexamples (scratch mutations, reverted): drain-all dispatch
prematurely frees the survivor (`Q 29`, lost `L 3215`); skipping the
TYPESAFE deferral drops the batch (`X 0` vs `X 2`). Both detected.

Still open: `--verify` closure needs the discard + grace rechecks
(grace needs real quiescence; the injected-progress GP is unchanged
here — X models only the dispatch leg); the 32-cap external-admission
limit and the mid-bulk applied-groups failure-model limit stand.
