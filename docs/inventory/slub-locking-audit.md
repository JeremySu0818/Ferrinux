# SLUB locking, IRQ and RCU audit (pin v7.3.9 `d88db0afbbce`)

Scope: `rust/mm/slub` (`slab.rs`, `sheaf.rs`, `free.rs`, `pool.rs`)
against `mm/slub.c` at the pin. This audit records what the Rust
model does and does not guarantee; it is not a concurrency claim.

Current follow-up work is tracked in the [register](dependency-tracking.md).
See the [source audit](../engineering/dependency-audit.md) for later
caller integration, remaining failure paths and reader limitations.

## Upstream disciplines traced

| Mechanism | Upstream site | Model today |
|---|---|---|
| Per-CPU sheaf lock (`cpu_sheaves->lock`, `local_trylock`/`local_lock`) | alloc_from_pcs, free_to_pcs, `__pcs_replace_full_main`, flush family (slub.c:2951, 2967, 6100, 6384) | **Implemented** (`crate::lock`): per-cache `CpuLock` + per-CPU preempt/IRQ state in `SlubState`. `free_to_pcs`, `__free_to_pcs_batch`, `alloc_from_pcs` and `alloc_from_pcs_bulk` take the real trylock and decline on contention (tests `lock_tests`, `sf11`, `sh13`, `sf12`); `alloc_from_pcs_bulk` re-acquires per batch. `__pcs_replace_empty_main` implements the unlock/relock discipline: `Ok(Some)` = lock held, `Ok(None)` = helper released it (back-off, `!allow_spin`, alloc/refill failure, relock failure after `barn_put` — diverging from upstream's return-`pcs`-then-unlock). The flush family is wired too: `__sheaf_flush_main_batch` unlocks before `__kmem_cache_free_bulk`, `sheaf_flush_main` takes the blocking lock, `sheaf_try_flush_main` trylocks and returns false on contention. `__pcs_replace_full_main` keeps the caller-unlocks convention (its alloc-empty path still calls `sheaf_try_flush_main` while the caller holds the lock — recorded). `pcs_flush_all` / `__pcs_flush_all_cpu` landed in `crate::flush` (detach under the lock, unlock, spare flush/free, `rcu_free` → `call_rcu` nobarn, main flush; dead-CPU form lock-free). Failed spare flush/rejected handoff in `pcs_flush_all` returns the detached sheaves to their pcs slots before propagating (`pcs_flush_all_failed_spare_flush_restores_slots`, `shrink_flush_overflow_retains_and_retries`). |
| Node partial-list lock (`n->list_lock`, `spin_lock_irqsave`) | `get_from_partial_node`, `alloc_from_new_slab`, `__slab_free`, `__slab_try_return_freelist` (slub.c:3792, 4346, 4514, 5850) | **Primitive implemented**: `NodeLists::list_lock` with `lock_irqsave`/`unlock_irqrestore`; the B4b chain ops — `add_partial`/`add_partial_tail`/`remove_partial`/`bulk_move_partial_prefix`/`splice_partial_tail` — acquire/release it (tests `nl1`, `smp_slab_free_add_partial_balances_list_lock_and_irq` — the `kmem_cache_free` was-full slow path lands the slab at the partial TAIL with the lock released and the saved IRQ state restored, mirroring `__slab_free` :5850/:5886/:5889; `smp_slab_free_partial_add_beyond_old_cap_keeps_locks_balanced` — with 100 members on the chain the same slow path SUCCEEDS (the pin has no capacity) and both lock windows stay balanced, the merge-before-list order matching :5828-before-:5886). Upstream holds the lock speculatively across the whole cmpxchg section; the model's windows are per list operation (single-threaded — recorded). The trylock-discard path in `alloc_from_new_slab` remains recorded dead. |
| Lock-free slab freelist update | `slab_update_freelist` cmpxchg loop (slub.c:703, 3941, 5855) | Single-threaded read-modify-write; first-iteration success recorded. No atomic freelist is modeled. |
| IRQ / NOLOCK context | `SLAB_ALLOC_NOLOCK` (slub.c:5609), `kfree_nolock`, `defer_free` + `irq_work_queue` (slub.c:6557, 6298) | `allow_spin=false` paths map to the canonical buddy walk (outcome-equivalent, recorded in `alloc_slab_page`). **Implemented** (`crate::defer`): `kfree_nolock` tries `free_to_pcs(allow_spin=false)` then `defer_free` onto the BSP `deferred_percpu_work` llist model (first add queues the irq_work); `run_deferred_work` drains most-recent-first, clears freepointers and `__slab_free`s each. `objects_by_rcu`/`rcu_sheaves` drains remain out of scope; `BackedObjectPool` is sleeping-only by design. |
| RCU reclamation | `rcu_free_sheaf`/`rcu_free_slab` via `call_rcu` (slub.c:3070, 3566, 6300), `SLAB_TYPESAFE_BY_RCU` freepointer placement | **Implemented as a grace-period queue** (`crate::rcu`): `call_rcu` defers `Sheaf`/`SheafNoBarn`/`Slab` kinds; `synchronize_rcu` runs the callbacks queued at the grace-period start FIFO after advancing the generation, removing each entry only after its callback succeeds (entries enqueued during the dispatch wait for the next period; a failing callback keeps itself and the unrun remainder queued — tests `sync_rcu_callback_failure_preserves_pending_fifo`, `sync_rcu_nested_slab_free_waits_next_gp`). `free_slab_deferred` defers `SLAB_TYPESAFE_BY_RCU` slabs; `flush_rcu_free` defers `pcs->rcu_free` (nobarn) and returns it to the slot when the bounded queue rejects the handoff (`flush_rcu_free_overflow_retains_slot`, `flush_rcu_free_overflow_retry_defers_and_frees_once`). No real RCU readers/grace-period polling yet — the queue is the observable deferral model. Failure-model limit: upstream `call_rcu` and the callbacks are infallible; a mid-bulk free error can leave earlier slab groups already applied when the sheaf returns to its slot (reachable only via non-slab object addresses — upstream corruption territory; recorded at the `reclaim` unit). |
| Freelist hardening / randomisation | `SLAB_FREELIST_HARDENED`, `SLAB_FREELIST_RANDOM` | Config-off at the pin; freepointers are plain addresses in backing at `s->offset`. |

## Model guarantee

All SLUB state mutation requires an exclusive `&mut SlubState` or
`&mut BuddyObjModel` borrow (B4a: the slab record state lives in
the buddy memmap owned by the model — `slabmem` accessors take the
model per call; the deleted `SlabTable`'s whole-table `&mut` is
replaced by whole-model exclusion). Rust therefore enforces, at compile time,
the exclusion the upstream locks provide at run time — for the
single-threaded BSP model only. There is no second thread, no IRQ
interleaving, and no RCU reader in the model, so no interleaving
can be observed or tested here. Concurrent use requires re-earning
each lock above with real primitives (per-CPU sheaf lock, node
`list_lock` ordering, atomic freelist cmpxchg, NOLOCK deferral,
and call_rcu reclamation), in that dependency order.

## Lock ordering (upstream, for the port)

1. `cpu_sheaves->lock` (per-CPU, preemption-disabled) — outermost
   for sheaf/PCS operations; node `list_lock` is taken only after
   the PCS lock is released in the flush/replace paths.
2. `n->list_lock` (`spin_lock_irqsave`) — guards `n->partial` and
   slab list membership; never held while sleeping on the buddy.
3. The slab freelist is updated atomically (`slab_update_freelist`)
   under neither lock for the free path; the cmpxchg loop retries
   on contention, which the single-threaded model never observes.

`BackedObjectPool` takes no locks of its own: it is a single-slab,
sleeping-only store behind `&mut self` plus a `&mut BuddyObjModel`
argument on every object/record operation (B4a), intended for the
slow path after the PCS fast paths have declined.
