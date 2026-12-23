# barn->lock spinlock + the allow_spin decline (smp leg)

Part of the `smp` obligation (active cycle entry). Follows
[smp-locking](../smp-locking/README.md) (the list_lock leg): the
row's remaining lock domain is the per-cache-node
`node_barn.lock` (slub.c:3152+) — previously UNMODELED, with
every barn operation's trylock recorded "outcome-inert
single-threaded" and `allow_spin` discarded
(`_allow_spin`, sheaf.rs).

## Upstream branch (pin v7.3.9)

`barn->lock` is a `spin_lock_irqsave` protecting both sheaf
lists. Seven operations: `barn_get_empty_sheaf` (:3142),
`barn_put_empty_sheaf` (:3178), `barn_put_full_sheaf` (:3190),
`barn_get_full_or_empty_sheaf` (:3206 — used only by the
out-of-slice `kmem_cache_prefill_sheaf` API),
`barn_replace_empty_sheaf` (:3231), `barn_replace_full_sheaf`
(:3265), `barn_shrink` (:3314); `barn_init` = `spin_lock_init`
(:3299). Three take `allow_spin` (:3151-3153, :3240-3242,
:3277-3278): the blocking callers `spin_lock_irqsave`; the ATOMIC
callers `spin_trylock_irqsave` and on failure DECLINE —
`barn_get_empty_sheaf`/`barn_replace_empty_sheaf` return NULL,
`barn_replace_full_sheaf` returns `ERR_PTR(-EBUSY)` (:3279).
Caller outcomes (`__pcs_replace_full_main`, slub.c:5965-6089):
the NULL from the get-empty site → `goto alloc_empty`; -EBUSY
skips the `-E2BIG && allow_spin` flush arm and joins the
`-ENOMEM` fall-through (`put_fail=true` → alloc_empty);
alloc_empty ends with `if (!allow_spin) return NULL` ("doesn't
support !allow_spin") — the atomic caller frees/allocates
directly WITHOUT sheaves.

## Rust mismatch (before)

`Barn` had no lock; the ops mutated the lists locklessly and
`replace_full_sheaf` ignored `allow_spin` — the atomic DECLINE
was UNREACHABLE: a held barn lock consumed sheaves exactly like
an uncontended one (no state a single-threaded caller could not
distinguish — but the DECLINE outcome, which upstream exposes on
every atomic barn touch, had no model surface at all).

## Fix

`Barn` gains `lock: CpuLock` + `irq_enabled` + `preempt_depth`
(the NodeLists `list_lock` pattern, slab.rs:904+) initialized by
`Barn::new` (the `spin_lock_init`); `lock_irqsave` fails loud on
held (the model-cannot-spin convention), `trylock_irqsave`
declines without touching state. All in-slice operations
(`get_empty_sheaf(allow_spin)`, `put_*`,
`replace_empty_sheaf(_, allow_spin)`, `replace_full_sheaf` (real
`allow_spin`), `take_all` = `barn_shrink`) run racy-gate →
lock/trylock-or-decline → locked-recheck → unlock, matching the
upstream lock windows. `BarnReplaceResult::Ebusy` added
(`ERR_PTR(-EBUSY)`) and routed with `-ENOMEM` in both
`__pcs_replace_full_main`-side callers (free.rs). Callers thread
the real `allow_spin` (the `__pcs_replace_full_main` atomic path
+ the two hard-true bulk/install sites).

## Tests (free_tests, smp section)

`smp_barn_trylock_decline_via_pcs_replace_full_main` — BOTH
sheaves full + barn populated, competing holder simulated via
`lock_irqsave`: the REAL caller with `allow_spin=false` returns
NULL with ZERO side effects (barn + pcs intact, holder's window
untouched); `allow_spin=true` while held fails loud
(`LocalLockContended`); after the release the same atomic call
takes the trylock and the exchange runs; balanced afterwards.
`smp_barn_lock_balances_through_barn_shrink` — held → `barn_shrink`
fails loud BEFORE the `list_splice`; uncontended → drains with
held/irq/preempt balanced. `smp_barn_ops_lock_discipline` —
per-op decline vs fail-loud branches with the state intact.

Pin discrimination: `mutation-inert-allow-spin-fails.log` —
restoring the pre-fix "outcome-inert" behavior (always
`lock_irqsave`) FAILS both decline pins (raw panic:
`unwrap()` on `Err(LocalLockContended)`), passes the balance pin
(contention-independent by design).

## Gates

`after-barn-lock-slub.log` (183 slub), `after-barn-lock-workspace.log`
(1728 workspace), fmt + clippy `-p slub` clean,
`tools/oracle/slub-init/run.sh` DIFF-PASS (1670 lines —
unchanged surface: the barn is not on the init-chain consumption
profile) (2026-12-23).

## Open

Payload-side contention (real remote holders) needs the SMP boot;
the `irq` recheck consumes the atomic decline through
`kfree_nolock`-side callers; smp cycle closure still needs the
`--verify` harness (see PROGRESS).
