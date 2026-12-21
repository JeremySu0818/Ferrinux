# SLUB locking, IRQ and RCU audit (pin v7.3.9 `d88db0afbbce`)

Scope: `rust/mm/slub` (`slab.rs`, `sheaf.rs`, `free.rs`, `pool.rs`)
against `mm/slub.c` at the pin. This audit records what the Rust
model does and does not guarantee; it is not a concurrency claim.

## Upstream disciplines traced

| Mechanism | Upstream site | Model today |
|---|---|---|
| Per-CPU sheaf lock (`cpu_sheaves->lock`, `local_trylock`/`local_lock`) | alloc_from_pcs, free_to_pcs, `__pcs_replace_full_main`, flush family (slub.c:2951, 2967, 6100, 6384) | **Implemented** (`crate::lock`): per-cache `CpuLock` + per-CPU preempt/IRQ state in `SlubState`. `free_to_pcs` and `__free_to_pcs_batch` take the real trylock and decline on contention (tests `lock_tests`, `sf11`). `alloc_from_pcs`/`alloc_from_pcs_bulk` still record the trylock dead — their replace helpers assume the caller holds the lock, so they need the unlock/relock discipline next. |
| Node partial-list lock (`n->list_lock`, `spin_lock_irqsave`) | `get_from_partial_node`, `alloc_from_new_slab`, `__slab_free`, `__slab_try_return_freelist` (slub.c:3792, 4346, 4514, 5850) | No lock state. `NodeLists` mutations take `&mut`; the trylock-discard path is recorded dead. |
| Lock-free slab freelist update | `slab_update_freelist` cmpxchg loop (slub.c:703, 3941, 5855) | Single-threaded read-modify-write; first-iteration success recorded. No atomic freelist is modeled. |
| IRQ / NOLOCK context | `SLAB_ALLOC_NOLOCK` (slub.c:5609), `kfree_nolock`, `defer_free` + `irq_work_queue` (slub.c:6557, 6298) | `allow_spin=false` paths map to the canonical buddy walk (outcome-equivalent, recorded in `alloc_slab_page`). `kfree_nolock`/`defer_free` are unimplemented; `BackedObjectPool` is sleeping-only by design. |
| RCU reclamation | `rcu_free_sheaf`/`rcu_free_slab` via `call_rcu` (slub.c:3070, 3566, 6300), `SLAB_TYPESAFE_BY_RCU` freepointer placement | Unimplemented. `rcu_free` stays `SHEAF_NONE`; slabs are reclaimed synchronously via `free_slab`. No grace period is claimed. |
| Freelist hardening / randomisation | `SLAB_FREELIST_HARDENED`, `SLAB_FREELIST_RANDOM` | Config-off at the pin; freepointers are plain addresses in backing at `s->offset`. |

## Model guarantee

All SLUB state mutation requires an exclusive `&mut SlubState` or
`&mut SlabTable` borrow. Rust therefore enforces, at compile time,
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
sleeping-only store behind `&mut self`, intended for the slow path
after the PCS fast paths have declined.
