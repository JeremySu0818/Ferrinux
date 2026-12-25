// SPDX-License-Identifier: GPL-2.0-only
//! M-B.13c.3 — the pcs-level free path (design §3.13).
//!
//! The single-object free flow of the sheaf era (the frozen baseline
//! `mm/slub.c`): `kmem_cache_free` → `virt_to_slab` → `slab_free` →
//! (`can_free_to_pcs` && `free_to_pcs` fast path | `__slab_free` slow
//! path) + the `__pcs_replace_full_main`/`__pcs_install_empty_sheaf`
//! replace family + the main-sheaf flush family (batch-32).
//!
//! DECOMPOSITION (the c.2 refinement — recorded at [`crate::sheaf`]):
//! c.3 = the pcs-level free path; the free core (`__slab_free`/
//! `build_detached_freelist`/`__kmem_cache_free_bulk`/
//! `__slab_try_return_freelist`) + the alloc side (`alloc_empty_sheaf`/
//! `refill_sheaf`/the barn) landed in c.2 ([`crate::sheaf`]).
//!
//! M-B.13f.4a — the BULK family LANDED here (design §3.16):
//! `kmem_cache_free_bulk`/`slab_free_bulk`/`slab_free_freelist_hook`/
//! `free_to_pcs_bulk`/`__free_to_pcs_batch` (this file) + the bulk
//! ALLOC side (`alloc_from_pcs_bulk`/`__kmem_cache_alloc_bulk`/
//! `kmem_cache_alloc_bulk` — [`crate::sheaf`]).
//!
//! `kfree_nolock` / `defer_free` / `deferred_percpu_work_fn`
//! LANDED in [`crate::defer`] (the NOLOCK free path: the
//! `can_free_to_pcs && free_to_pcs(allow_spin=false)` fast
//! path + the llist deferral drained at IRQ exit). M-B.37
//! (the irq row) GREW the `rcu_sheaves` queue + drain leg
//! there, and `__kfree_rcu_sheaf` (slub.c:6193-6315) LANDED
//! here (the rcu_free sheaf batching + the
//! `!allow_spin && irqs_disabled()` defer fork). The
//! `objects_by_rcu` drain stays out of slice (the BATCHED
//! kvfree_rcu subsystem, docs/design/irq-recheck.md §5).
//!
//! `pcs_flush_all` / `__pcs_flush_all_cpu` LANDED in
//! [`crate::flush`] (the spare/rcu_free detach + flush/free
//! plus call_rcu and main flush; the dead-CPU form without the
//! lock) together with the `slub_cpu_dead` cpuhp caller (the
//! `CPUHP_SLUB_DEAD` registry walk — the offline unit). The
//! `flush_all_cpus_locked` workqueue driver remains out of
//! slice (no workqueue/sysfs).
//!
//! DEFERRED (recorded — the consumer/out-of-slice inventory; the
//! M-B.13f.4c line-verified reachability — design §3.16):
//! - the BATCHED kvfree_rcu caller domain (`kfree_rcu_sheaf`'s
//!   SLAB_FREE_DEFAULT batching, slab_common.c:1689, and the
//!   `kfree_call_rcu_nolock` fallback to `defer_kfree_rcu`) — the
//!   kfree_rcu_cpu batching subsystem, not an implemented input
//!   (docs/inventory/08-functional-obligations.md). The callback
//!   bodies landed with the rcu machine: `rcu_free_sheaf`
//!   (slub.c:6121-6176) / `rcu_free_sheaf_nobarn` :3024-3037 /
//!   `rcu_free_slab` :3548-3553 in [`crate::rcu`]; the `rcu_free`
//!   pcs slot is LIVE (M-B.24 seeds, M-B.25 flush, M-B.37
//!   batching).
//!
//! (the `slab_ksize`/`__ksize`/`ksize` size-query surface LANDED
//!  M-B.13f.4b — [`crate::ksize`].)
//!
//! The recorded single-threaded reductions (the c.2 conventions):
//! the `local_trylock`/`local_lock` DECLINE branches dead (nothing
//! contends — but the acquire/release WINDOWS are modeled wherever the
//! baseline unlocks around nested work: a sheaf allocation can re-enter
//! the same cache's own kmalloc bucket, whose `alloc_from_pcs`/
//! `free_to_pcs` observe the lock — the smp bs37 differential); the
//! stats (SLUB_STATS off) dead; the
//! memcg/alloc_tagging/kasan/kfence/kcsan/rcu-debug hooks dead;
//! `slab_free_hook` ≡ true (slub.c:2668+ — the kfence/kasan/rcu-debug
//! branches dead; `init` = `slab_want_init_on_free` = false —
//! INIT_ON_FREE off); `can_free_to_pcs` ≡ true (single node:
//! `slab_nid` ≡ 0 == `numa_mem_id`; `!pfmemalloc` — the slab pfmemalloc
//! state false in the flow).
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`).

use buddy::BuddyObjModel;

use crate::gfp;
use crate::sheaf::{
    __kmem_cache_free_bulk, __slab_free, alloc_empty_sheaf, build_detached_freelist,
    cache_snapshot, free_empty_sheaf, sheaf_flush_unused, virt_to_slab, BarnReplaceResult,
    DetachedFreelist, SlubState, SHEAF_BOOTSTRAP, SHEAF_CAP, SHEAF_NONE,
};
use crate::slab::{
    free_flags_allow_spinning, object_index, to_alloc_flags, SlabError, MAX_OBJS_PER_SLAB,
    SLAB_ALLOC_DEFAULT,
};

use crate::rcu::RcuKind;

// ---------------------------------------------------------------------------
// The constants.
// ---------------------------------------------------------------------------

/// `PCS_BATCH_MAX` (slub.c:2903 — 32; the flush-family stack bound —
/// "To bound the stack usage, limit each batch to PCS_BATCH_MAX").
pub const PCS_BATCH_MAX: usize = 32;

// ---------------------------------------------------------------------------
// __pcs_install_empty_sheaf (slub.c:5925-5959).
// ---------------------------------------------------------------------------

/// `__pcs_install_empty_sheaf(s, pcs, empty, barn)` (slub.c:5925-5959)
/// — the empty-sheaf install (the `__pcs_replace_full_main` completion;
/// "pcs is locked. We should have get rid of the spare sheaf and
/// obtained an empty sheaf, while the current main sheaf is full").
///
/// The baseline flow (cited):
/// 1. `likely(!pcs->spare)` → `pcs->spare = pcs->main; pcs->main =
///    empty`; return ("This is what we expect to find if nobody
///    interrupted us").
/// 2. `pcs->main->size < s->sheaf_capacity` → `barn_put_empty_sheaf
///    (barn, empty)`; return (the main had space — "Unlikely because if
///    the main sheaf had space, we would have just freed to it").
/// 3. `pcs->spare->size < s->sheaf_capacity` → swap(main, spare) +
///    `barn_put_empty_sheaf(barn, empty)`; return (the spare had space
///    — "Also unlikely for the same reason").
/// 4. else (the `barn_replace_full_sheaf` `-ENOMEM` completion — "We
///    probably failed barn_replace_full_sheaf() due to no empty sheaf
///    available there, but we allocated one, so finish the job"):
///    `barn_put_full_sheaf(barn, pcs->main)` + [stat(BARN_PUT) — dead]
///    + `pcs->main = empty`.
pub fn __pcs_install_empty_sheaf(
    state: &mut SlubState,
    cache_id: u32,
    cpu: usize,
    empty: u32,
) -> Result<(), SlabError> {
    let capacity = state.registry.get(cache_id)?.sheaf_capacity;
    // 1. the expected case.
    if state.cache_sheaves[cache_id as usize].percpu[cpu].spare == SHEAF_NONE {
        let pcs = &mut state.cache_sheaves[cache_id as usize].percpu[cpu];
        let main = pcs.main;
        pcs.spare = main;
        pcs.main = empty;
        return Ok(());
    }
    // 2. the main has space (unlikely).
    let main_size = {
        let main = state.cache_sheaves[cache_id as usize].percpu[cpu].main;
        state.sheaf_pool.get(main)?.size
    };
    if main_size < capacity {
        state.barns[cache_id as usize].put_empty_sheaf(empty)?;
        return Ok(());
    }
    // 3. the spare has space (unlikely).
    let spare_size = {
        let spare = state.cache_sheaves[cache_id as usize].percpu[cpu].spare;
        state.sheaf_pool.get(spare)?.size
    };
    if spare_size < capacity {
        let pcs = &mut state.cache_sheaves[cache_id as usize].percpu[cpu];
        core::mem::swap(&mut pcs.main, &mut pcs.spare);
        state.barns[cache_id as usize].put_empty_sheaf(empty)?;
        return Ok(());
    }
    // 4. the barn_replace_full failure completion.
    let main = state.cache_sheaves[cache_id as usize].percpu[cpu].main;
    state.barns[cache_id as usize].put_full_sheaf(main)?;
    // [stat(BARN_PUT) — dead.]
    state.cache_sheaves[cache_id as usize].percpu[cpu].main = empty;
    Ok(())
}

// ---------------------------------------------------------------------------
// can_free_to_pcs (slub.c:6319-6368).
// ---------------------------------------------------------------------------

/// `can_free_to_pcs(slab)` (slub.c:6319-6368) — the per-CPU-sheaf free
/// eligibility.
///
/// The baseline flow (cited): the CONFIG_NUMA node check —
/// `slab_node = slab_nid(slab)` vs `numa_mem_id()` (HAVE_MEMORYLESS_
/// NODES branch) / `numa_node_id()` + the memoryless-node fallback
/// (`node_state(numa_node, N_NORMAL_MEMORY)`) — mismatch → false;
/// `check_pfmemalloc`: `likely(!slab_test_pfmemalloc(slab))`.
///
/// The model: single node → `slab_nid` ≡ 0 == `numa_mem_id` ≡ 0 → the
/// node check passes (the memoryless-node branch — no memoryless nodes
/// in the slice — recorded); the result = `!pfmemalloc` (the slab
/// pfmemalloc state — false in the flow).
pub fn can_free_to_pcs(model: &BuddyObjModel<'_>, base_pfn: u64) -> Result<bool, SlabError> {
    // [The NUMA node check — single-node equivalence (recorded).]
    // check_pfmemalloc.
    Ok(!crate::slabmem::pfmemalloc(model, base_pfn)?)
}

// ---------------------------------------------------------------------------
// free_to_pcs (slub.c:6096-6118).
// ---------------------------------------------------------------------------

/// `free_to_pcs(s, object, allow_spin)` (slub.c:6096-6118) — the
/// single-object sheaf free.
///
/// The baseline flow (cited):
/// 1. the `local_trylock` (failure → false — dead single-threaded,
///    recorded).
/// 2. `pcs = this_cpu_ptr(s->cpu_sheaves)` (the BSP — recorded).
/// 3. `pcs->main->size == s->sheaf_capacity` → `__pcs_replace_full_
///    main(s, pcs, allow_spin)`; the failure → false.
/// 4. `pcs->main->objects[pcs->main->size++] = object` (the LIFO
///    push — the alloc pops from the tail).
/// 5. the lock release; [stat(FREE_FASTPATH) — dead]; true.
///
/// The model: the bootstrap main (the capacity-0 caches) — the size-0
/// special case (the c.2 `alloc_from_pcs` convention): `main->size` 0
/// == `sheaf_capacity` 0 → the replace → the cache_has_sheaves gate →
/// None → false (the slow path — faithful). The main RE-READ after the
/// replace (the replace may swap — the c.2 convention).
pub fn free_to_pcs(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
    object: u64,
    allow_spin: bool,
) -> Result<bool, SlabError> {
    // 1. the `local_trylock`: contention declines the fast path
    //    (the caller falls through to `__slab_free`).
    if !state.sheaf_trylock(cache_id) {
        return Ok(false);
    }
    // Convention (the alloc_from_pcs twin): the locked body returns
    // `Ok(false)` only when `__pcs_replace_full_main` released the
    // lock (the pin's contract — `free_to_pcs` returns false WITHOUT
    // unlocking when the replace returns NULL); `Ok(true)` and `Err`
    // leave it held for the caller to release.
    let result = free_to_pcs_locked(state, model, zonelist, cache_id, object, allow_spin);
    match result {
        Ok(true) => {
            state.sheaf_unlock(cache_id)?;
            Ok(true)
        }
        Ok(false) => Ok(false),
        Err(e) => {
            let _ = state.sheaf_unlock(cache_id);
            Err(e)
        }
    }
}

fn free_to_pcs_locked(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
    object: u64,
    allow_spin: bool,
) -> Result<bool, SlabError> {
    // 2. the BSP pcs.
    let main = state.cache_sheaves[cache_id as usize].percpu[state.current_cpu].main;
    if main == SHEAF_NONE {
        // The init discipline guard (the c.2 convention — fail-loud).
        return Err(SlabError::SheafIdInvalid(SHEAF_NONE));
    }
    let capacity = state.registry.get(cache_id)?.sheaf_capacity;
    // 3. the full gate (+ the bootstrap size-0 special case).
    let main_size = if main == SHEAF_BOOTSTRAP {
        0
    } else {
        state.sheaf_pool.get(main)?.size
    };
    let cpu = state.current_cpu;
    if main_size == capacity
        && __pcs_replace_full_main(state, model, zonelist, cache_id, cpu, allow_spin)?.is_none()
    {
        return Ok(false);
    }
    // 4. the LIFO push (the main RE-READ — the replace may have swapped).
    let main = state.cache_sheaves[cache_id as usize].percpu[state.current_cpu].main;
    {
        let sheaf = state.sheaf_pool.get_mut(main)?;
        if sheaf.size >= SHEAF_CAP as u32 {
            // The invariant: the replace guarantees the space
            //  (fail-loud — a model violation).
            return Err(SlabError::SheafPushOverflow(sheaf.size));
        }
        sheaf.objects[sheaf.size as usize] = object;
        sheaf.size += 1;
    }
    // 5. [stat — dead].
    Ok(true)
}

// ---------------------------------------------------------------------------
// __kfree_rcu_sheaf (slub.c:6193-6315) — M-B.37 (the irq row).
// ---------------------------------------------------------------------------

/// `__kfree_rcu_sheaf(s, obj, free_flags)` (slub.c:6193-6315): the
/// kfree_rcu sheaf batching — push `obj` onto the per-cpu
/// `rcu_free` sheaf, bootstrapping one when absent (empty-spare
/// take-over → `barn_get_empty_sheaf(allow_spin)` → unlocked
/// `alloc_empty_sheaf(__GFP_NOWARN, to_alloc_flags(free_flags))` +
/// re-trylock + busy-race recheck); at `sheaf_capacity` the full
/// sheaf detaches (`rcu_free = NULL`, `node = numa_node_id()`) and
/// the `!allow_spin && irqs_disabled()` fork routes it to
/// `dpw->rcu_sheaves` ([`crate::defer::defer_rcu_sheaf`]) or
/// directly to `call_rcu(rcu_free_sheaf)` — the sheaf flushes
/// BEFORE the unlock ("a racing flush_all_rcu_sheaves() doesn't
/// miss this sheaf"). `Ok(false)` is the pin's `fail:` (the
/// trylock decline / no-sheaves / no-barn / alloc-fail / re-
/// trylock decline) — the pin's caller falls back to
/// `defer_kfree_rcu`'s BATCHED-kvfree domain (out of slice,
/// docs/design/irq-recheck.md §5). The kasan/memcg legs and the
/// `stat`s are dead at the config; the lockdep
/// `lock_map_acquire_try(kfree_rcu_sheaf_map)` is inert (both
/// sides).
pub fn __kfree_rcu_sheaf(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
    object: u64,
    free_flags: u32,
) -> Result<bool, SlabError> {
    let capacity = cache_snapshot(state, cache_id)?.sheaf_capacity;
    if !state.sheaf_trylock(cache_id) {
        return Ok(false);
    }
    let cpu = state.current_cpu;
    // Allocation may temporarily drop this lock. Track ownership even
    // on a failed re-acquisition so cleanup never unlocks a winner.
    let mut held = true;
    let result = (|| {
        let allow_spin = free_flags_allow_spinning(free_flags);
        // `if (unlikely(!pcs->rcu_free))` — the bootstrap family.
        if state.cache_sheaves[cache_id as usize].percpu[cpu].rcu_free == SHEAF_NONE {
            let alloc_flags = to_alloc_flags(free_flags);
            // `if (unlikely(!cache_has_sheaves(s)))` (the bootstrap/
            // debug back off — the sheaf_capacity == 0 mirror):
            // unlock + fail.
            if capacity == 0 {
                return Ok(false);
            }
            // `if (pcs->spare && pcs->spare->size == 0)`: the
            // empty-spare take-over → `do_free`.
            let spare = state.cache_sheaves[cache_id as usize].percpu[cpu].spare;
            if spare != SHEAF_NONE && state.sheaf_pool.get(spare)?.size == 0 {
                state.cache_sheaves[cache_id as usize].percpu[cpu].rcu_free = spare;
                state.cache_sheaves[cache_id as usize].percpu[cpu].spare = SHEAF_NONE;
            } else {
                // `barn = get_barn(s); if (!barn)` (the NULL-until-
                // bootstrap back off): unlock + fail.
                if !state.barns[cache_id as usize].allocated {
                    return Ok(false);
                }
                // `empty = barn_get_empty_sheaf(barn, allow_spin)`.
                match state.barns[cache_id as usize].get_empty_sheaf(allow_spin)? {
                    Some(empty) => {
                        state.cache_sheaves[cache_id as usize].percpu[cpu].rcu_free = empty;
                    }
                    None => {
                        // BARN_GET_FAIL: `local_unlock`, then
                        // `alloc_empty_sheaf(s, __GFP_NOWARN,
                        // alloc_flags)` UNLOCKED ("Don't wake up
                        // kswapd, it will cause deadlock under
                        // pi_lock").
                        state.sheaf_unlock(cache_id)?;
                        held = false;
                        let empty = match alloc_empty_sheaf(
                            state,
                            model,
                            zonelist,
                            cache_id,
                            gfp::GFP_NOWARN,
                            alloc_flags,
                        )? {
                            Some(empty) => empty,
                            // `if (!empty) goto fail` (unlocked).
                            None => return Ok(false),
                        };
                        // Re-`local_trylock` (lock not held: the
                        // decline just frees the allocated sheaf —
                        // the pin's `__free_empty_sheaf(s, empty,
                        // free_flags)` NOLOCK→kfree_nolock arm is
                        // single-threaded dead here, design §5).
                        if !state.sheaf_trylock(cache_id) {
                            free_empty_sheaf(state, model, zonelist, empty)?;
                            return Ok(false);
                        }
                        held = true;
                        // Busy-race recheck: a winner filled the slot
                        // while unlocked → free ours; else install.
                        if state.cache_sheaves[cache_id as usize].percpu[cpu].rcu_free != SHEAF_NONE
                        {
                            free_empty_sheaf(state, model, zonelist, empty)?;
                        } else {
                            state.cache_sheaves[cache_id as usize].percpu[cpu].rcu_free = empty;
                        }
                    }
                }
            }
        }
        // `do_free:` — the `kasan_slab_pre_free` (false) /
        // `kasan_mark_rcu_free_pending` legs are dead config. The
        // push: `rcu_sheaf->objects[rcu_sheaf->size++] = obj`. The
        // pin's entry invariant ("we never reach this with size
        // already at capacity") is the model's fail-loud audit.
        let sheaf_id = state.cache_sheaves[cache_id as usize].percpu[cpu].rcu_free;
        let size = state.sheaf_pool.get(sheaf_id)?.size;
        if size >= capacity {
            return Err(SlabError::SheafPushOverflow(size));
        }
        // Commit the final object only when the destination has room.
        // Exclusive access keeps that reservation valid through publication.
        let full = size + 1 == capacity;
        let defer = !allow_spin && !state.cpus[cpu].interrupts_enabled;
        if full {
            if defer && state.deferred[cpu].sheaf_pending_len() >= crate::defer::DEFER_QUEUE_CAP {
                return Err(SlabError::SheafDeferQueueOverflow);
            }
            if !defer && state.rcu.pending_len() >= crate::rcu::RCU_QUEUE_CAP {
                return Err(SlabError::RcuQueueOverflow);
            }
        }
        let sheaf = state.sheaf_pool.get_mut(sheaf_id)?;
        sheaf.objects[size as usize] = object;
        sheaf.size += 1;
        if full {
            state.cache_sheaves[cache_id as usize].percpu[cpu].rcu_free = SHEAF_NONE;
            sheaf.node = 0;
            if defer {
                crate::defer::defer_rcu_sheaf(state, cache_id, sheaf_id)?;
            } else {
                state.rcu.call_rcu(RcuKind::Sheaf(sheaf_id, cache_id))?;
            }
        }
        Ok(true)
    })();
    if held {
        state.sheaf_unlock(cache_id)?;
    }
    result
}

// ---------------------------------------------------------------------------
// __pcs_replace_full_main (slub.c:5965-6089) + the install.
// ---------------------------------------------------------------------------

/// `__pcs_replace_full_main(s, pcs, allow_spin)` (slub.c:5965-6089) —
/// the full-main replacement.
///
/// The baseline flow (cited — the `restart:` loop; the lock discipline
/// (MEASURED by the smp bs37 differential — the caller holds the sheaf
/// lock on entry; `Ok(Some(()))` keeps it held, `Ok(None)` ALWAYS
/// returns with the lock released (every NULL leg unlocks first — the
/// pin's `free_to_pcs` returns false WITHOUT unlocking). The unlocked
/// legs are NOT outcome-inert: `alloc_empty_sheaf`/the flush legs can
/// re-enter this cache's own kmalloc bucket (a capacity-28 sheaf is
/// 256 bytes — kmalloc-256's own sheaf allocation), and the nested
/// `alloc_from_pcs`/`free_to_pcs` observe the lock):
/// 1. `restart:` — `!cache_has_sheaves(s)` → unlock + NULL.
/// 2. `barn = get_barn(s)`; `!barn` → unlock + NULL.
/// 3. `put_fail = false`.
/// 4. `!pcs->spare` → `empty = barn_get_empty_sheaf(barn, allow_spin)`;
///    the empty → `pcs->spare = pcs->main; pcs->main = empty` + return
///    pcs; else → `goto alloc_empty`.
/// 5. `pcs->spare->size < s->sheaf_capacity` → swap(main, spare) +
///    return pcs.
/// 6. `empty = barn_replace_full_sheaf(barn, pcs->main, allow_spin)`:
///    - success (the empty sheaf) → `pcs->main = empty` + return pcs.
///    - `-E2BIG && allow_spin` → `to_flush = pcs->spare`;
///      `pcs->spare = NULL`; unlock; `sheaf_flush_unused(to_flush)`;
///      `empty = to_flush`; `goto got_empty`.
///    - else (`-E2BIG && !allow_spin`, `-ENOMEM` or `-EBUSY` (the
///      trylock decline)) → `put_fail = true` → alloc_empty.
/// 7. `alloc_empty:` — unlock; `!allow_spin` → NULL ("alloc_empty_sheaf
///    doesn't support !allow_spin"); `empty = alloc_empty_sheaf(s,
///    __GFP_NOWARN, SLAB_ALLOC_DEFAULT)` ("Don't wake up kswapd, it
///    will cause deadlock under pi_lock"); the empty → `goto got_empty`;
///    the failure → [put_fail stat — dead] + `sheaf_try_flush_main(s)`
///    (false → NULL) + the relock (false → NULL — dead) +
///    `pcs->main->size == s->sheaf_capacity` → `goto restart` (the
///    preemption/migration guard — dead single-threaded: the try-flush
///    emptied main) + return pcs.
/// 8. `got_empty:` — the relock (false → `barn_put_empty_sheaf(barn,
///    empty)` + NULL);
///    `__pcs_install_empty_sheaf(s, pcs, empty, barn)`; return pcs.
pub fn __pcs_replace_full_main(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
    cpu: usize,
    allow_spin: bool,
) -> Result<Option<()>, SlabError> {
    let s = cache_snapshot(state, cache_id)?;
    let cpu_idx = cpu;

    'restart: loop {
        // 1. the bootstrap/debug back off: unlock + NULL (the pin's
        //    contract — the caller does NOT unlock again on None).
        if s.sheaf_capacity == 0 {
            state.sheaf_unlock(cache_id)?;
            return Ok(None);
        }
        // 2. the barn NULL back off: unlock + NULL.
        if !state.barns[cache_id as usize].allocated {
            state.sheaf_unlock(cache_id)?;
            return Ok(None);
        }
        let capacity = s.sheaf_capacity;
        // [put_fail — the BARN_PUT_FAIL stat input (SLUB_STATS off —
        //  dead — recorded); the flag itself dropped (the stat was its
        //  only consumer).]

        let (main0, spare0) = {
            let pcs = &state.cache_sheaves[cache_id as usize].percpu[cpu_idx];
            (pcs.main, pcs.spare)
        };

        if spare0 == SHEAF_NONE {
            // 4. barn_get_empty_sheaf(barn, allow_spin).
            if let Some(empty) = state.barns[cache_id as usize].get_empty_sheaf(allow_spin)? {
                let pcs = &mut state.cache_sheaves[cache_id as usize].percpu[cpu_idx];
                pcs.spare = main0;
                pcs.main = empty;
                return Ok(Some(()));
            }
            // goto alloc_empty (put_fail = false).
        } else {
            // 5. the spare-size gate.
            if state.sheaf_pool.get(spare0)?.size < capacity {
                let pcs = &mut state.cache_sheaves[cache_id as usize].percpu[cpu_idx];
                core::mem::swap(&mut pcs.main, &mut pcs.spare);
                return Ok(Some(()));
            }
            // 6. barn_replace_full_sheaf(barn, pcs->main, allow_spin).
            match state.barns[cache_id as usize].replace_full_sheaf(main0, allow_spin)? {
                BarnReplaceResult::Empty(empty) => {
                    let pcs = &mut state.cache_sheaves[cache_id as usize].percpu[cpu_idx];
                    pcs.main = empty;
                    return Ok(Some(()));
                }
                BarnReplaceResult::E2Big if allow_spin => {
                    // The spare flush path (pin: unlock before the
                    //  flush — the flushed objects re-enter this
                    //  cache's sheaves through the nested free).
                    let to_flush = spare0;
                    state.cache_sheaves[cache_id as usize].percpu[cpu_idx].spare = SHEAF_NONE;
                    state.sheaf_unlock(cache_id)?;
                    sheaf_flush_unused(state, model, cache_id, to_flush)?;
                    // got_empty: the relock (failure → the (now empty)
                    //  sheaf to the barn + NULL, the lock NOT held).
                    if !state.sheaf_trylock(cache_id) {
                        state.barns[cache_id as usize].put_empty_sheaf(to_flush)?;
                        return Ok(None);
                    }
                    __pcs_install_empty_sheaf(state, cache_id, cpu_idx, to_flush)?;
                    return Ok(Some(()));
                }
                // -E2BIG && !allow_spin, -ENOMEM or -EBUSY (the
                //  trylock decline) → the alloc_empty fall-through
                //  (the put_fail stat dead — recorded).
                BarnReplaceResult::E2Big | BarnReplaceResult::Enomem | BarnReplaceResult::Ebusy => {
                }
            }
        }

        // 7. alloc_empty: the unlock (the sheaf allocation and the
        //  flush legs run WITHOUT the lock — the nested kmalloc of a
        //  self-charging bucket sees the lock FREE, exactly like the
        //  pin). !allow_spin → NULL (the lock already released).
        state.sheaf_unlock(cache_id)?;
        if !allow_spin {
            return Ok(None);
        }
        match alloc_empty_sheaf(
            state,
            model,
            zonelist,
            cache_id,
            gfp::GFP_NOWARN,
            SLAB_ALLOC_DEFAULT,
        )? {
            Some(empty) => {
                // 8. got_empty: the relock (failure → the empty sheaf
                //  to the barn + NULL, the lock NOT held).
                if !state.sheaf_trylock(cache_id) {
                    state.barns[cache_id as usize].put_empty_sheaf(empty)?;
                    return Ok(None);
                }
                __pcs_install_empty_sheaf(state, cache_id, cpu_idx, empty)?;
                return Ok(Some(()));
            }
            None => {
                // [if (put_fail) stat(BARN_PUT_FAIL) — dead.]
                // The try-flush takes the lock itself and returns
                //  with it RELEASED (the batch discipline); false →
                //  the decline — NULL with the lock NOT held.
                if !sheaf_try_flush_main(state, model, cache_id)? {
                    return Ok(None);
                }
                // The relock (false → NULL, the lock NOT held).
                if !state.sheaf_trylock(cache_id) {
                    return Ok(None);
                }
                // The restart guard: main->size == capacity (the
                //  preemption/migration re-check — the loop shape
                //  modeled; with the flush's nested frees this is a
                //  live re-check, not a formality).
                let main = state.cache_sheaves[cache_id as usize].percpu[cpu_idx].main;
                let main_size = if main == SHEAF_BOOTSTRAP {
                    0
                } else {
                    state.sheaf_pool.get(main)?.size
                };
                if main_size == capacity {
                    continue 'restart;
                }
                return Ok(Some(()));
            }
        }
    }
}

// ---------------------------------------------------------------------------
// The main-sheaf flush family (slub.c:2905-2982).
// ---------------------------------------------------------------------------

/// `__sheaf_flush_main_batch(s)` (slub.c:2918-2944) — the batched main
/// flush.
///
/// The baseline flow (cited — "Must be called with s->cpu_sheaves->lock
/// locked, returns with the lock unlocked"):
/// 1. `sheaf = pcs->main`; `batch = min(PCS_BATCH_MAX, sheaf->size)`.
/// 2. `sheaf->size -= batch`; `memcpy(objects, sheaf->objects +
///    sheaf->size, batch * sizeof(void *))` (the TAIL batch — the
///    LIFO order: the last-allocated objects flush first).
/// 3. `remaining = sheaf->size`; the lock release;
///    `__kmem_cache_free_bulk(s, batch, &objects[0])`;
///    [stat(SHEAF_FLUSH, batch) — dead].
/// 4. return `remaining`.
///
/// Precondition: the caller holds the sheaf lock. The batch copy
/// happens under the lock; the lock is released before
/// `__kmem_cache_free_bulk` (which may sleep) and the function
/// returns with the lock unlocked.
pub fn __sheaf_flush_main_batch(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    cache_id: u32,
) -> Result<u32, SlabError> {
    let main = state.cache_sheaves[cache_id as usize].percpu[state.current_cpu].main;
    if main == SHEAF_NONE {
        return Err(SlabError::SheafIdInvalid(SHEAF_NONE));
    }
    let size = if main == SHEAF_BOOTSTRAP {
        0
    } else {
        state.sheaf_pool.get(main)?.size
    };
    let batch = if PCS_BATCH_MAX < size as usize {
        PCS_BATCH_MAX
    } else {
        size as usize
    };
    let remaining = size as usize - batch;
    if main != SHEAF_BOOTSTRAP {
        state.sheaf_pool.get_mut(main)?.size = remaining as u32;
    }
    // The TAIL batch copy (objects[remaining..remaining+batch]).
    let mut objects = [0u64; PCS_BATCH_MAX];
    if batch > 0 {
        objects[..batch]
            .copy_from_slice(&state.sheaf_pool.get(main)?.objects[remaining..remaining + batch]);
    }
    // Release before the bulk free.
    state.sheaf_unlock(cache_id)?;
    __kmem_cache_free_bulk(state, model, cache_id, &mut objects[..batch])?;
    // [stat(SHEAF_FLUSH, batch) — dead.]
    Ok(remaining as u32)
}

/// `sheaf_flush_main(s)` (slub.c:2946-2958) — the full main flush
/// (the lock → batch → loop while remaining).
///
/// The in-slice caller: NONE (the baseline's caller — `pcs_flush_all`
/// slub.c:3048-3073 (:3072) ← `slub_flush_work_fn` :4067-4074 ←
/// `flush_all_cpus_locked` :4077-4105 — the workqueue/sysfs flush
/// path, out of slice — the M-B.13f.4c line-verified reachability,
/// recorded). The mechanism modeled (the flush family completeness —
/// `sheaf_try_flush_main` shares the batch).
pub fn sheaf_flush_main(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    cache_id: u32,
) -> Result<(), SlabError> {
    loop {
        // `local_lock` (blocking in upstream; the model fails loud
        // if the lock is already held).
        state.sheaf_lock(cache_id)?;
        let remaining = __sheaf_flush_main_batch(state, model, cache_id)?;
        if remaining == 0 {
            break;
        }
    }
    Ok(())
}

/// `sheaf_try_flush_main(s)` (slub.c:2961-2982) — the opportunistic
/// main flush ("Returns true if the main sheaf was at least partially
/// flushed").
///
/// The baseline flow (cited): the do/while: `!local_trylock` → return
/// ret (the initial false — dead single-threaded, recorded); `ret =
/// true`; `remaining = __sheaf_flush_main_batch`; `while (remaining)`.
/// NOTE: `ret = true` is set BEFORE the batch → the empty main returns
/// true (the caller's contract — faithful).
pub fn sheaf_try_flush_main(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    cache_id: u32,
) -> Result<bool, SlabError> {
    let mut ret = false;
    loop {
        if !state.sheaf_trylock(cache_id) {
            return Ok(ret);
        }
        ret = true;
        // The batch releases the lock before the bulk free.
        let remaining = __sheaf_flush_main_batch(state, model, cache_id)?;
        if remaining == 0 {
            break;
        }
    }
    Ok(ret)
}

// ---------------------------------------------------------------------------
// slab_free + kmem_cache_free (slub.c:6591-6605, 6704-6725).
// ---------------------------------------------------------------------------

/// `slab_free(s, slab, object, addr)` (slub.c:6591-6605) — the free
/// entry (the hooks processed).
///
/// The baseline flow (cited):
/// 1. [memcg_slab_free_hook / alloc_tagging_slab_free_hook — dead
///    (MEMCG off).]
/// 2. `slab_free_hook(s, object, slab_want_init_on_free(s), false)` —
///    ≡ true (slub.c:2668+ — the kfence/kasan/rcu-debug branches dead;
///    `init` = slab_want_init_on_free = false — INIT_ON_FREE off; the
///    debug-check/kcsan compiled but config-off) — the false branch
///    (the delayed reuse) dead, recorded.
/// 3. `can_free_to_pcs(slab) && free_to_pcs(s, object, true)` → return
///    (the fast path).
/// 4. else `__slab_free(s, slab, object, object, 1, addr)` (the
///    single-object chain — head = tail = object) + [stat(FREE_SLOWPATH)
///    — dead].
pub fn slab_free(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
    base_pfn: u64,
    object: u64,
) -> Result<(), SlabError> {
    // 1./2. [the hooks — dead/≡true (recorded).]
    // 3. the fast path.
    if can_free_to_pcs(model, base_pfn)?
        && free_to_pcs(state, model, zonelist, cache_id, object, true)?
    {
        return Ok(());
    }
    // 4. the slow path: the single-object detached chain.
    let s = cache_snapshot(state, cache_id)?;
    let obj_idx = object_index(base_pfn, s.size, object)?;
    let mut chain = [0u32; MAX_OBJS_PER_SLAB];
    chain[0] = obj_idx;
    let df = DetachedFreelist {
        cache_id,
        base_pfn,
        chain,
        chain_len: 1,
    };
    __slab_free(state, model, df)?;
    // [stat(FREE_SLOWPATH) — dead.]
    Ok(())
}

/// `kmem_cache_free(s, x)` (slub.c:6704-6725) — the public free entry.
///
/// The baseline flow (cited):
/// 1. `slab = virt_to_slab(x)`.
/// 2. [the `SLAB_FREELIST_HARDENED || kmem_cache_debug_flags(s,
///    SLAB_CONSISTENCY_CHECKS)` guard → `warn_free_bad_obj` + the
///    intentional leak — DEAD (HARDENED off + the debug key false —
///    recorded). The model's cache-match discipline: the fail-loud on
///    the slab/cache mismatch (the baseline trusts the caller — a
///    mismatched free is a model violation — recorded).]
/// 3. [trace_kmem_cache_free — dead.]
/// 4. `slab_free(s, slab, x, _RET_IP_)`.
pub fn kmem_cache_free(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
    object: u64,
) -> Result<(), SlabError> {
    // 1. virt_to_slab.
    let base_pfn = virt_to_slab(model, object)?;
    // 2. [the guard — dead (recorded).] The model's cache-match
    //    discipline (fail-loud).
    let rec_cache = crate::slabmem::cache_id(model, base_pfn)?;
    if rec_cache != cache_id {
        return Err(SlabError::ObjectCacheMismatch(object, cache_id, rec_cache));
    }
    // 3. [trace — dead.]
    // 4. slab_free.
    slab_free(state, model, zonelist, cache_id, base_pfn, object)
}

// ---------------------------------------------------------------------------
// The BULK free family (M-B.13f.4a — design §3.16; slub.c:6377-6502,
// 6622-6635, 7333-7357).
// ---------------------------------------------------------------------------

/// `__free_to_pcs_batch(s, size, p)` (slub.c:6377-6437) — the bulk
/// sheaf-free batch (the `free_to_pcs` counterpart for the batch
/// path: no `__pcs_replace_full_main` fallback — the batch-0 signals
/// the caller's [`__kmem_cache_free_bulk`] fallback).
///
/// The baseline flow (cited):
/// 1. the `local_trylock` (single-threaded → always succeeds —
///    recorded).
/// 2. `pcs->main->size < s->sheaf_capacity` → do_free (the bootstrap
///    sentinel → the size-0 special case — the c.2 convention).
/// 3. `barn = get_barn(s)`; `!barn` → no_empty (the batch-0 — the
///    c.4 barn-allocated discipline: [`crate::sheaf::Barn::allocated`]).
/// 4. `!pcs->spare` → `barn_get_empty_sheaf(barn, true)`; `!empty` →
///    no_empty; else `spare = main; main = empty` → do_free.
/// 5. `pcs->spare->size < s->sheaf_capacity` → swap(main, spare) →
///    do_free.
/// 6. `barn_replace_full_sheaf(barn, pcs->main, true)`; IS_ERR →
///    no_empty ([stat(BARN_PUT_FAIL) — dead]); else `main = empty`
///    ([stat(BARN_PUT) — dead]).
/// 7. do_free: `batch = min(size, sheaf_capacity - main->size)`; the
///    objects push at `main->objects + main->size`; `main->size +=
///    batch`; [the lock release + stat(FREE_FASTPATH) — dead]; batch.
///
/// The model: the do_free push requires a pool sheaf — the
/// [`SHEAF_BOOTSTRAP`] sentinel fails loud (the post-init corpus never
/// bulk-frees into a bootstrap main — `init_percpu_sheaves` replaces
/// it, c.4 — recorded). The room invariant: every exit into do_free
/// leaves `main->size < sheaf_capacity` (the gate / the empty sheaf
/// size 0 / the spare gate / the barn empty sheaf) — fail-loud on
/// violation.
pub fn __free_to_pcs_batch(
    state: &mut SlubState,
    cache_id: u32,
    p: &mut [u64],
) -> Result<u32, SlabError> {
    // 1. the `local_trylock`: contention signals the caller
    //    (batch 0) to fall back to the slow path.
    if !state.sheaf_trylock(cache_id) {
        return Ok(0);
    }
    let result = __free_to_pcs_batch_locked(state, cache_id, p);
    state.sheaf_unlock(cache_id)?;
    result
}

fn __free_to_pcs_batch_locked(
    state: &mut SlubState,
    cache_id: u32,
    p: &mut [u64],
) -> Result<u32, SlabError> {
    let s = cache_snapshot(state, cache_id)?;
    let capacity = s.sheaf_capacity;
    let size = p.len() as u32;

    // 1. [the trylock — taken by the caller] the BSP pcs.
    let gate_main = state.cache_sheaves[cache_id as usize].percpu[state.current_cpu].main;
    if gate_main == SHEAF_NONE {
        return Err(SlabError::SheafIdInvalid(SHEAF_NONE));
    }
    // 2. the main-size gate (the bootstrap → size 0).
    let main_size0 = if gate_main == SHEAF_BOOTSTRAP {
        0
    } else {
        state.sheaf_pool.get(gate_main)?.size
    };

    if main_size0 < capacity {
        // goto do_free.
    } else {
        // 3. get_barn — the NULL-until-c.4 back off (batch 0).
        if !state.barns[cache_id as usize].allocated {
            return Ok(0);
        }
        let (main0, spare0) = {
            let pcs = &state.cache_sheaves[cache_id as usize].percpu[state.current_cpu];
            (pcs.main, pcs.spare)
        };
        if spare0 == SHEAF_NONE {
            // 4. barn_get_empty_sheaf(barn, true).
            match state.barns[cache_id as usize].get_empty_sheaf(true)? {
                Some(empty) => {
                    let pcs = &mut state.cache_sheaves[cache_id as usize].percpu[state.current_cpu];
                    pcs.spare = main0;
                    pcs.main = empty;
                }
                None => return Ok(0), // no_empty
            }
        } else if state.sheaf_pool.get(spare0)?.size < capacity {
            // 5. the spare-size gate → swap.
            let pcs = &mut state.cache_sheaves[cache_id as usize].percpu[state.current_cpu];
            core::mem::swap(&mut pcs.main, &mut pcs.spare);
        } else {
            // 6. barn_replace_full_sheaf(barn, pcs->main, true).
            match state.barns[cache_id as usize].replace_full_sheaf(main0, true)? {
                BarnReplaceResult::Empty(empty) => {
                    state.cache_sheaves[cache_id as usize].percpu[state.current_cpu].main = empty;
                    // [stat(BARN_PUT) — dead.]
                }
                // IS_ERR (-E2BIG / -ENOMEM / -EBUSY the trylock
                //  decline) → no_empty ([stat(BARN_PUT_FAIL) — dead]).
                BarnReplaceResult::E2Big | BarnReplaceResult::Enomem | BarnReplaceResult::Ebusy => {
                    return Ok(0);
                }
            }
        }
    }

    // 7. do_free: the batch push (the main RE-READ — the dance may have
    //    swapped/replaced).
    let main = state.cache_sheaves[cache_id as usize].percpu[state.current_cpu].main;
    if main == SHEAF_BOOTSTRAP {
        // The sentinel — no pool slot; the recorded unreachability.
        return Err(SlabError::SheafIdInvalid(SHEAF_BOOTSTRAP));
    }
    let sheaf_size = state.sheaf_pool.get(main)?.size;
    let room = capacity.saturating_sub(sheaf_size);
    if room == 0 && sheaf_size != 0 {
        // The room invariant violation (fail-loud — a model violation).
        return Err(SlabError::SheafPushOverflow(sheaf_size));
    }
    let batch = core::cmp::min(size, room) as usize;
    {
        let sheaf = state.sheaf_pool.get_mut(main)?;
        let start = sheaf.size as usize;
        if start + batch > SHEAF_CAP {
            // The invariant: the room/dance guarantees the space
            //  (fail-loud — a model violation).
            return Err(SlabError::SheafPushOverflow((start + batch) as u32));
        }
        // The memcpy counterpart (the objects push at main->size).
        sheaf.objects[start..start + batch].copy_from_slice(&p[..batch]);
        sheaf.size += batch as u32;
    }
    // [the lock release + stat(FREE_FASTPATH) — dead.]
    Ok(batch as u32)
}

/// `free_to_pcs_bulk(s, size, p)` (slub.c:6444-6502) — the bulk sheaf
/// free (the hook partitioning + the remote partitioning + the batch
/// loop + the slow-path fallbacks).
///
/// The baseline flow (cited):
/// 1. `init = slab_want_init_on_free(s)` (false — INIT_ON_FREE off).
/// 2. the partitioning loop over `p`: the memcg/alloc_tagging hooks
///    (DEAD — MEMCG/PROFILING off); `slab_free_hook` ≡ true (recorded)
///    → the false branch's `p[i] = p[--size]; continue` (the delayed
///    reuse) DEAD; `!can_free_to_pcs(slab)` → the remote partitioning
///    (the `remote_objects[remote_nr]` ↔ `p[i]` swap + `remote_nr++`)
///    — `can_free_to_pcs` ≡ true in the slice (pfmemalloc false + the
///    single node) → `remote_nr` ≡ 0 (the code shape modeled; the
///    partitioning inert).
/// 3. `p += remote_nr; size -= remote_nr`; the batch loop:
///    `__free_to_pcs_batch`; `!batch_freed` → `__kmem_cache_free_bulk
///    (s, size, p)` + [stat(FREE_SLOWPATH) — dead] + break; else
///    `p += batch_freed; size -= batch_freed`.
/// 4. `remote_nr` → `__kmem_cache_free_bulk(s, remote_nr,
///    remote_objects)` + [stat(FREE_SLOWPATH) — dead] (the remote
///    objects last — the locality comment).
pub fn free_to_pcs_bulk(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    cache_id: u32,
    p: &mut [u64],
) -> Result<(), SlabError> {
    // [1. init = false (recorded).] 2. the partitioning loop.
    let mut i = 0usize;
    // The baseline's `size` mutation (the hook-false `p[i] = p[--size]`
    // delayed-reuse swap) — DEAD (slab_free_hook ≡ true — recorded).
    let size = p.len();
    let mut remote_nr = 0usize;
    while i < size {
        let base_pfn = virt_to_slab(model, p[i])?;
        // [the memcg/alloc_tagging hooks — dead; slab_free_hook ≡ true
        //  (the false branch dead — recorded).]
        if !can_free_to_pcs(model, base_pfn)? {
            if i != remote_nr {
                p.swap(remote_nr, i);
            }
            remote_nr += 1;
        }
        i += 1;
    }

    // 3. the local region + the batch loop.
    let (remote, local) = p.split_at_mut(remote_nr);
    let mut off = 0usize;
    let mut local_size = local.len();
    while local_size != 0 {
        let batch_freed = __free_to_pcs_batch(state, cache_id, &mut local[off..])?;
        if batch_freed == 0 {
            __kmem_cache_free_bulk(state, model, cache_id, &mut local[off..])?;
            // [stat(FREE_SLOWPATH) — dead.]
            break;
        }
        off += batch_freed as usize;
        local_size -= batch_freed as usize;
    }

    // 4. the remote objects (≡ empty in the slice — recorded).
    if remote_nr != 0 {
        __kmem_cache_free_bulk(state, model, cache_id, remote)?;
        // [stat(FREE_SLOWPATH) — dead.]
    }
    Ok(())
}

/// `slab_free_freelist_hook(s, head, tail, cnt)` (slub.c:2753-2794) —
/// the reconstructed-freelist hook (the `slab_free_bulk` consumer).
///
/// The baseline flow (cited):
/// 1. `is_kfence_address(next)` → the hook + false (DEAD — KFENCE off).
/// 2. `*head = *tail = NULL`; `init = slab_want_init_on_free(s)`
///    (false — INIT_ON_FREE off).
/// 3. the walk (head→tail via `get_freepointer`): `slab_free_hook` ≡
///    true (recorded) → the prepend rebuild (`set_freepointer(object,
///    *head); *head = object; !*tail → *tail = object`); the false
///    branch's `--(*cnt)` DEAD. The walk head→tail + the prepend
///    rebuild = the list REVERSAL (the new head = the old tail; the
///    new tail = the old head).
/// 4. return `*head != NULL` (≡ true — the cnt ≥ 1).
///
/// The model: the [`DetachedFreelist`] chain — the take order =
/// `chain[0]` (tail) .. `chain[len-1]` (head); the rebuild's reversal =
/// the chain array reversed in place (the new head = `chain[0]`, the new
/// tail = `chain[len-1]` — the mirror representation). The freepointer
/// rewrites materialize at the [`__slab_free`] merge (the
/// `build_detached_freelist` lazy-materialization discipline).
pub fn slab_free_freelist_hook(
    state: &mut SlubState,
    df: &mut DetachedFreelist,
) -> Result<bool, SlabError> {
    // [1. the kfence check — dead; 2. init = false — recorded.] The
    // model acts on the chain only (the `s` reads — the hook inputs —
    // dead: the reduction recorded above).
    let _ = state;
    // 3. the ≡true walk → the reversal (the cnt ≥ 1 invariant: the
    //    build_detached_freelist guarantee — fail-loud).
    if df.chain_len == 0 {
        return Err(SlabError::FreelistEmpty);
    }
    let len = df.chain_len as usize;
    df.chain[..len].reverse();
    // 4. *head != NULL — true (the cnt ≥ 1).
    Ok(true)
}

/// `slab_free_bulk(s, slab, head, tail, p, cnt, addr)` (slub.c:
/// 6622-6635) — the non-sheaf bulk free (the hook + the slow path).
///
/// The baseline flow (cited):
/// 1. the memcg/alloc_tagging hooks (DEAD — MEMCG/PROFILING off; the
///    `p` array — their only consumer — inert in the reference config).
/// 2. `slab_free_freelist_hook(s, &head, &tail, &cnt)` → ≡ true
///    (recorded — the reversal) → `__slab_free(s, slab, head, tail,
///    cnt, addr)` + [stat(FREE_SLOWPATH) — dead].
///
/// The REACH (recorded — design §3.16): corpus-UNREACHABLE —
/// `kmem_cache_free_bulk`'s non-sheaf branch requires
/// `!cache_has_sheaves(s)` (`sheaf_capacity == 0` — the debug-flag/
/// NO_SHEAVES/NOLEAKTRACE caches; the corpus discipline: production
/// geometries only). The code shape modeled faithfully (the hook +
/// the `__slab_free` merge); the unit-test surface exercises it
/// directly.
pub fn slab_free_bulk(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    df: &mut DetachedFreelist,
) -> Result<(), SlabError> {
    // [1. the hooks — dead (the `p` array inert — recorded).]
    // 2. the hook (≡ true — the reversal) + the slow path.
    if slab_free_freelist_hook(state, df)? {
        __slab_free(state, model, *df)?;
        // [stat(FREE_SLOWPATH) — dead.]
    }
    Ok(())
}

/// `kmem_cache_free_bulk(s, size, p)` (slub.c:7333-7357) — the public
/// bulk free entry.
///
/// The baseline flow (cited):
/// 1. `!size` → return.
/// 2. `s && cache_has_sheaves(s)` → `free_to_pcs_bulk(s, size, p)` +
///    return ("freeing to sheaves is so incompatible with the detached
///    freelist" — the comment).
/// 3. the non-sheaf loop: `build_detached_freelist`; `!df.slab` →
///    continue (DEAD — s given: the virt_to_slab fail-loud);
///    `slab_free_bulk(df.s, df.slab, df.freelist, df.tail, &p[size],
///    df.cnt, _RET_IP_)` (the `p` — the compacted remaining region —
///    inert: the hooks dead — recorded); `while (size)`.
///
/// The model: the sheaf branch ≡ the corpus path (every cache post-
/// init has sheaves — recorded); the non-sheaf branch modeled
/// faithfully (the `slab_free_bulk` reach note above).
pub fn kmem_cache_free_bulk(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    cache_id: u32,
    p: &mut [u64],
) -> Result<(), SlabError> {
    // 1. the size gate.
    if p.is_empty() {
        return Ok(());
    }
    let s = cache_snapshot(state, cache_id)?;
    // 2. the sheaf branch (cache_has_sheaves ≡ sheaf_capacity != 0 —
    //    slab.h:1384 harness counterpart).
    if s.sheaf_capacity != 0 {
        free_to_pcs_bulk(state, model, cache_id, p)?;
        return Ok(());
    }
    // 3. the non-sheaf loop (the detached-freelist path).
    let mut size = p.len();
    loop {
        let mut df = DetachedFreelist::NONE;
        size = build_detached_freelist(state, model, cache_id, p, size, &mut df)?;
        // [the !df.slab branch — dead (s given: the virt_to_slab
        //  fail-loud — recorded); the kfence_free(df.freelist) branch —
        //  dead (KFENCE off — recorded).]
        slab_free_bulk(state, model, &mut df)?;
        if size == 0 {
            break;
        }
    }
    Ok(())
}
