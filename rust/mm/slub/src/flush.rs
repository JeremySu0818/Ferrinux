// SPDX-License-Identifier: GPL-2.0-only
//! The all-sheaves flush family (mm/slub.c:3048-3093):
//! `pcs_flush_all` and `__pcs_flush_all_cpu`.
//!
//! `pcs_flush_all` (the `flush_cpu_sheaves` work handler,
//! slub.c:4055-4064) takes the `cpu_sheaves` lock, detaches
//! `pcs->spare` and `pcs->rcu_free`, unlocks, flushes the
//! spare to the slabs directly (skipping the barn) and frees
//! its memory, defers the `rcu_free` sheaf through
//! `call_rcu(rcu_free_sheaf_nobarn)`, then flushes the main
//! sheaf. `__pcs_flush_all_cpu` (the `slub_cpu_dead`
//! hot-remove teardown, slub.c:4255-4266) does the same for
//! a dead CPU without the lock: main and spare are flushed,
//! the spare is freed and cleared, and `rcu_free` is
//! deferred and cleared.
//!
//! The workqueue/`flush_all_cpus_locked` driver and the
//! cpu-hotplug notifier remain out of slice (no workqueue,
//! no hotplug): this module is the per-CPU flush mechanism
//! those drivers call. The `cache_has_sheaves` gate
//! (`sheaf_capacity != 0`) is applied at entry, as in the
//! upstream callers. A failed spare flush or a rejected
//! `rcu_free` handoff returns the detached sheaves to their
//! pcs slots (the retention rule, see [`crate::rcu`]).

use buddy::BuddyObjModel;

use crate::free::sheaf_flush_main;
use crate::rcu::RcuKind;
use crate::sheaf::{
    cache_snapshot, free_empty_sheaf, sheaf_flush_unused, SlubState, BSP_CPU, NR_POSSIBLE_CPUS,
    SHEAF_NONE,
};
use crate::slab::SlabError;

/// `pcs_flush_all(s)` (slub.c:3048-3073): detach and flush
/// every sheaf of the current (BSP) CPU for the cache.
/// Returns `Ok(())` without work for a capacity-0 cache
/// (`!cache_has_sheaves`).
pub fn pcs_flush_all(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
) -> Result<(), SlabError> {
    let s = cache_snapshot(state, cache_id)?;
    if s.sheaf_capacity == 0 {
        return Ok(());
    }
    // `local_lock` + the spare/rcu_free detach.
    state.sheaf_lock(cache_id)?;
    let (spare, rcu_free) = {
        let pcs = &mut state.cache_sheaves[cache_id as usize].percpu[BSP_CPU];
        let spare = pcs.spare;
        let rcu_free = pcs.rcu_free;
        pcs.spare = SHEAF_NONE;
        pcs.rcu_free = SHEAF_NONE;
        (spare, rcu_free)
    };
    state.sheaf_unlock(cache_id)?;
    // The spare flushes to the slabs directly (skipping the
    // barn), then its memory is freed.
    if spare != SHEAF_NONE {
        let reclaimed = sheaf_flush_unused(state, model, cache_id, spare)
            .and_then(|()| free_empty_sheaf(state, model, zonelist, spare));
        if let Err(e) = reclaimed {
            // Upstream has no failure branch here (the flush and
            // the free are void). The detached sheaves were not
            // reclaimed, so both return to their pcs slots
            // before the error propagates — dropping them would
            // lose the pending objects and the rcu_free deferral.
            let pcs = &mut state.cache_sheaves[cache_id as usize].percpu[BSP_CPU];
            pcs.spare = spare;
            pcs.rcu_free = rcu_free;
            return Err(e);
        }
    }
    // The rcu_free sheaf defers through RCU (nobarn).
    if rcu_free != SHEAF_NONE {
        if let Err(e) = state.rcu.call_rcu(RcuKind::SheafNoBarn(rcu_free, cache_id)) {
            // The bounded queue rejected the handoff (the spare
            // flush can nest `free_slab_deferred` enqueues): the
            // sheaf was never enqueued, so the slot keeps owning
            // it (the retention rule, `rcu::flush_rcu_free`).
            state.cache_sheaves[cache_id as usize].percpu[BSP_CPU].rcu_free = rcu_free;
            return Err(e);
        }
    }
    sheaf_flush_main(state, model, cache_id)
}

/// `__pcs_flush_all_cpu(s, cpu)` (slub.c:3075-3093): flush
/// every sheaf of a dead CPU. No lock is taken (the CPU is
/// not executing). The main sheaf is flushed but its id is
/// retained (upstream leaves `pcs->main` pointing at the
/// now-empty sheaf); spare and `rcu_free` are cleared.
pub fn __pcs_flush_all_cpu(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
    cpu: usize,
) -> Result<(), SlabError> {
    if cpu >= NR_POSSIBLE_CPUS {
        return Err(SlabError::CpuOutOfRange(cpu));
    }
    let s = cache_snapshot(state, cache_id)?;
    if s.sheaf_capacity == 0 {
        return Ok(());
    }
    let main = state.cache_sheaves[cache_id as usize].percpu[cpu].main;
    if main != SHEAF_NONE {
        sheaf_flush_unused(state, model, cache_id, main)?;
    }
    let spare = state.cache_sheaves[cache_id as usize].percpu[cpu].spare;
    if spare != SHEAF_NONE {
        sheaf_flush_unused(state, model, cache_id, spare)?;
        free_empty_sheaf(state, model, zonelist, spare)?;
        state.cache_sheaves[cache_id as usize].percpu[cpu].spare = SHEAF_NONE;
    }
    let rcu_free = state.cache_sheaves[cache_id as usize].percpu[cpu].rcu_free;
    if rcu_free != SHEAF_NONE {
        state
            .rcu
            .call_rcu(RcuKind::SheafNoBarn(rcu_free, cache_id))?;
        state.cache_sheaves[cache_id as usize].percpu[cpu].rcu_free = SHEAF_NONE;
    }
    Ok(())
}
