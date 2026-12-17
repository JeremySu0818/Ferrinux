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
//! DEFERRED (recorded — the consumer/out-of-slice inventory):
//! - the BULK family: `kmem_cache_free_bulk`/`slab_free_bulk`/
//!   `slab_free_freelist_hook`/`free_to_pcs_bulk`/`__free_to_pcs_batch`
//!   + the bulk ALLOC side (`alloc_from_pcs_bulk`/`__kmem_cache_alloc_
//!   bulk`) — the consumer-facing batch APIs (M-B.13f sequencing).
//! - `kfree_nolock` (slub.c:6935-6960 — the NOLOCK free path — the
//!   `defer_free` list; the kmalloc_nolock consumer — out of slice).
//! - `__pcs_flush_all_cpu`/the cpu-hotremove sheaf teardown
//!   (slub.c:3076+ — `sheaf_flush_main`'s in-slice caller; the
//!   mechanism modeled, the caller out of slice).
//! - the rcu sheaf batching (`rcu_free_sheaf`/`rcu_free` — the rcu
//!   subsystem; `rcu_free` stays [`SHEAF_NONE`] — recorded at
//!   [`crate::sheaf`]).
//! - `slab_ksize`/`__ksize` (the size-query APIs — the consumer
//!   surface, M-B.13f).
//!
//! The recorded single-threaded reductions (the c.2 conventions):
//! the `local_trylock`/`local_lock` disciplines outcome-inert (the
//! failure branches dead); the stats (SLUB_STATS off) dead; the
//! memcg/alloc_tagging/kasan/kfence/kcsan/rcu-debug hooks dead;
//! `slab_free_hook` ≡ true (slub.c:2668+ — the kfence/kasan/rcu-debug
//! branches dead; `init` = `slab_want_init_on_free` = false —
//! INIT_ON_FREE off); `can_free_to_pcs` ≡ true (single node:
//! `slab_nid` ≡ 0 == `numa_mem_id`; `!pfmemalloc` — the slab pfmemalloc
//! state false in the flow).
//!
//! Every item cites the frozen baseline (v7.3.9 `d88db0afbbce`).

use buddy::BuddyAllocModel;

use crate::gfp;
use crate::sheaf::{
    __kmem_cache_free_bulk, __slab_free, alloc_empty_sheaf, cache_snapshot,
    sheaf_flush_unused, virt_to_slab, BarnReplaceResult, DetachedFreelist,
    BSP_CPU, SHEAF_BOOTSTRAP, SHEAF_CAP, SHEAF_NONE, SlubState,
};
use crate::slab::{object_index, SlabError, MAX_OBJS_PER_SLAB, SLAB_ALLOC_DEFAULT};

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
pub fn can_free_to_pcs(state: &SlubState, slab_idx: usize) -> Result<bool, SlabError> {
    // [The NUMA node check — single-node equivalence (recorded).]
    let e = state.table.entry(slab_idx)?;
    // check_pfmemalloc.
    Ok(!e.pfmemalloc)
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
pub fn free_to_pcs<const CAP: usize>(
    state: &mut SlubState,
    model: &mut BuddyAllocModel<CAP>,
    zonelist: &[usize],
    cache_id: u32,
    object: u64,
    allow_spin: bool,
) -> Result<bool, SlabError> {
    // 1./2. [the trylock — recorded dead] the BSP pcs.
    let main = state.cache_sheaves[cache_id as usize].percpu[BSP_CPU].main;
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
    if main_size == capacity
        && __pcs_replace_full_main(state, model, zonelist, cache_id, BSP_CPU, allow_spin)?
            .is_none()
    {
        return Ok(false);
    }
    // 4. the LIFO push (the main RE-READ — the replace may have swapped).
    let main = state.cache_sheaves[cache_id as usize].percpu[BSP_CPU].main;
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
    // 5. [the lock release — recorded] [stat — dead].
    Ok(true)
}

// ---------------------------------------------------------------------------
// __pcs_replace_full_main (slub.c:5965-6089) + the install.
// ---------------------------------------------------------------------------

/// `__pcs_replace_full_main(s, pcs, allow_spin)` (slub.c:5965-6089) —
/// the full-main replacement.
///
/// The baseline flow (cited — the `restart:` loop; the lock discipline:
/// the caller holds the `cpu_sheaves` lock; the unlock/relock points
/// outcome-inert single-threaded — recorded per site):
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
///    - else (`-E2BIG && !allow_spin` or `-ENOMEM`) → `put_fail = true`
///      → alloc_empty.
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
///    empty)` + NULL — dead single-threaded, recorded);
///    `__pcs_install_empty_sheaf(s, pcs, empty, barn)`; return pcs.
pub fn __pcs_replace_full_main<const CAP: usize>(
    state: &mut SlubState,
    model: &mut BuddyAllocModel<CAP>,
    zonelist: &[usize],
    cache_id: u32,
    cpu: usize,
    allow_spin: bool,
) -> Result<Option<()>, SlabError> {
    let s = cache_snapshot(state, cache_id)?;
    let cpu_idx = cpu;

    'restart: loop {
        // 1. the bootstrap/debug back off.
        if s.sheaf_capacity == 0 {
            return Ok(None);
        }
        // 2. the barn NULL back off.
        if !state.barns[cache_id as usize].allocated {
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
            if let Some(empty) = state.barns[cache_id as usize].get_empty_sheaf() {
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
                    // The spare flush path: to_flush = spare; spare =
                    //  NULL; [unlock]; sheaf_flush_unused; empty =
                    //  to_flush; goto got_empty.
                    let to_flush = spare0;
                    state.cache_sheaves[cache_id as usize].percpu[cpu_idx].spare = SHEAF_NONE;
                    sheaf_flush_unused(state, model, cache_id, to_flush)?;
                    // got_empty: [the relock — dead] the install.
                    __pcs_install_empty_sheaf(state, cache_id, cpu_idx, to_flush)?;
                    return Ok(Some(()));
                }
                // -E2BIG && !allow_spin, or -ENOMEM → the alloc_empty
                //  fall-through (the put_fail stat dead — recorded).
                BarnReplaceResult::E2Big | BarnReplaceResult::Enomem => {}
            }
        }

        // 7. alloc_empty: [unlock] !allow_spin → NULL.
        if !allow_spin {
            return Ok(None);
        }
        match alloc_empty_sheaf(state, model, zonelist, cache_id, gfp::GFP_NOWARN, SLAB_ALLOC_DEFAULT)? {
            Some(empty) => {
                // 8. got_empty: [the relock — dead] the install.
                __pcs_install_empty_sheaf(state, cache_id, cpu_idx, empty)?;
                return Ok(Some(()));
            }
            None => {
                // [if (put_fail) stat(BARN_PUT_FAIL) — dead.]
                if !sheaf_try_flush_main(state, model, cache_id)? {
                    return Ok(None);
                }
                // [the relock — dead single-threaded.]
                // The restart guard: main->size == capacity (the
                //  preemption/migration re-check — dead single-threaded:
                //  the try-flush emptied main; the loop shape modeled).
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
/// The model: the lock discipline recorded (the batch under the lock —
/// the model's single-threaded sequence equivalent).
pub fn __sheaf_flush_main_batch<const CAP: usize>(
    state: &mut SlubState,
    model: &mut BuddyAllocModel<CAP>,
    cache_id: u32,
) -> Result<u32, SlabError> {
    let main = state.cache_sheaves[cache_id as usize].percpu[BSP_CPU].main;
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
        objects[..batch].copy_from_slice(
            &state.sheaf_pool.get(main)?.objects[remaining..remaining + batch],
        );
    }
    // [the lock release — recorded.]
    __kmem_cache_free_bulk(state, model, cache_id, &mut objects[..batch])?;
    // [stat(SHEAF_FLUSH, batch) — dead.]
    Ok(remaining as u32)
}

/// `sheaf_flush_main(s)` (slub.c:2946-2958) — the full main flush
/// (the lock → batch → loop while remaining).
///
/// The in-slice caller: NONE (the baseline's caller —
/// `__pcs_flush_all_cpu` slub.c:3072+ — is the cpu-hotremove teardown,
/// out of slice — recorded). The mechanism modeled (the flush family
/// completeness — `sheaf_try_flush_main` shares the batch).
pub fn sheaf_flush_main<const CAP: usize>(
    state: &mut SlubState,
    model: &mut BuddyAllocModel<CAP>,
    cache_id: u32,
) -> Result<(), SlabError> {
    loop {
        // [the local_lock — recorded.]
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
pub fn sheaf_try_flush_main<const CAP: usize>(
    state: &mut SlubState,
    model: &mut BuddyAllocModel<CAP>,
    cache_id: u32,
) -> Result<bool, SlabError> {
    // The trylock failure branch (return the initial false) — dead
    //  single-threaded (recorded); the model hoists `ret = true` (the
    //  baseline's first-iteration assignment — semantically identical
    //  single-threaded).
    let ret = true;
    loop {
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
pub fn slab_free<const CAP: usize>(
    state: &mut SlubState,
    model: &mut BuddyAllocModel<CAP>,
    zonelist: &[usize],
    cache_id: u32,
    base_pfn: u64,
    object: u64,
) -> Result<(), SlabError> {
    // 1./2. [the hooks — dead/≡true (recorded).]
    let idx = state.table.find_by_pfn(base_pfn)?;
    // 3. the fast path.
    if can_free_to_pcs(state, idx)?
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
pub fn kmem_cache_free<const CAP: usize>(
    state: &mut SlubState,
    model: &mut BuddyAllocModel<CAP>,
    zonelist: &[usize],
    cache_id: u32,
    object: u64,
) -> Result<(), SlabError> {
    // 1. virt_to_slab.
    let (idx, base_pfn) = virt_to_slab(state, object)?;
    // 2. [the guard — dead (recorded).] The model's cache-match
    //    discipline (fail-loud).
    let e = state.table.entry(idx)?;
    if e.cache_id != cache_id {
        return Err(SlabError::ObjectCacheMismatch(object, cache_id, e.cache_id));
    }
    // 3. [trace — dead.]
    // 4. slab_free.
    slab_free(state, model, zonelist, cache_id, base_pfn, object)
}
