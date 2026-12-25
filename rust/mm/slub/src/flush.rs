// SPDX-License-Identifier: GPL-2.0-only
//! The all-sheaves flush family (mm/slub.c:3048-3093):
//! `pcs_flush_all` and `__pcs_flush_all_cpu` — plus the
//! `CPUHP_SLUB_DEAD` drivers `slub_cpu_setup` and
//! `slub_cpu_dead` (mm/slub.c:4206-4266, registered at
//! :8796-8797).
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
//! The `flush_all_cpus_locked` driver landed with the workqueue
//! FLATTENED (docs/design/flush-recheck.md §5): the module also
//! hosts `has_pcs_used`, the online-CPU drain drivers
//! `flush_all_cpus_locked`/`flush_all`, the rcu-sheaf barrier
//! family `flush_rcu_sheaf`/`flush_rcu_sheaves_on_cache`/
//! `deferred_work_barrier`/`flush_all_rcu_sheaves`, and the
//! memory-offline sweep `slab_mem_going_offline_callback`. The
//! cpu-hotplug side landed:
//! [`slub_cpu_dead`] is the `CPUHP_SLUB_DEAD` teardown callback
//! driving `__pcs_flush_all_cpu` across the cache registry (the
//! cpuhp core's dispatch is out of the window — init_chain step
//! 13 models the registration as
//! [`SlubState::cpuhp_slub_dead_registered`]). The `cache_has_sheaves` gate
//! (`sheaf_capacity != 0`) is applied at entry, as in the
//! upstream callers. A failed spare flush or a rejected
//! `rcu_free` handoff returns the detached sheaves to their
//! pcs slots (the retention rule, see [`crate::rcu`]).

use buddy::BuddyObjModel;

use crate::free::sheaf_flush_main;
use crate::rcu::RcuKind;
use crate::sheaf::{
    cache_snapshot, free_empty_sheaf, sheaf_flush_unused, SlubState, NR_POSSIBLE_CPUS, SHEAF_NONE,
};
use crate::slab::SlabError;

/// `pcs_flush_all(s)` (slub.c:3048-3073): detach and flush
/// every sheaf of the CURRENT cpu for the cache.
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
        let pcs = &mut state.cache_sheaves[cache_id as usize].percpu[state.current_cpu];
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
            let pcs = &mut state.cache_sheaves[cache_id as usize].percpu[state.current_cpu];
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
            state.cache_sheaves[cache_id as usize].percpu[state.current_cpu].rcu_free = rcu_free;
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

/// `struct slub_flush_work` (slub.c:514-517): the per-CPU flush
/// work slot — `s` is the cache the current flush work targets
/// ([`crate::init_chain::CACHE_NONE`] ≙ the zero-init NULL), and
/// `skip` is the `has_pcs_used` decision [`flush_all_cpus_locked`]
/// writes before the queue loop, visible after the driver returns
/// (the corpus's drained-cpu witness; `flush_rcu_sheaves_on_cache`
/// never touches it, as in the pin).
#[derive(Clone, Copy, Debug)]
pub struct SlubFlushWork {
    pub s: u32,
    pub skip: bool,
}

impl SlubFlushWork {
    /// The zero-initialized static slot.
    pub const NEW: SlubFlushWork = SlubFlushWork {
        s: crate::init_chain::CACHE_NONE,
        skip: false,
    };
}

/// `has_pcs_used(cpu, s)` (slub.c:4048-4055): the drain gate —
/// false when the cache has no sheaves; else true when the CPU's
/// pcs owns anything: a spare, an `rcu_free`, or a NON-EMPTY main
/// sheaf (`pcs->main->size` — the object count, not the sheaf
/// identity). Every sheaves cache is bootstrapped on every possible
/// CPU (a NULL/absent main is unreachable; the guard reads it as
/// unused).
pub fn has_pcs_used(state: &SlubState, cache_id: u32, cpu: usize) -> bool {
    if cpu >= NR_POSSIBLE_CPUS {
        return false;
    }
    let Ok(s) = cache_snapshot(state, cache_id) else {
        return false;
    };
    if s.sheaf_capacity == 0 {
        return false;
    }
    let pcs = &state.cache_sheaves[cache_id as usize].percpu[cpu];
    pcs.spare != SHEAF_NONE
        || pcs.rcu_free != SHEAF_NONE
        || state.sheaf_pool.get(pcs.main).is_ok_and(|sh| sh.size != 0)
}

/// `flush_cpu_sheaves(w)` (slub.c:4064-4073): the workqueue handler —
/// the `cache_has_sheaves` gate plus `pcs_flush_all` on the CURRENT
/// cpu (the flattened [`queue_work_on`] leg runs it with
/// [`SlubState::current_cpu`] switched to the work's target cpu).
/// `pcs_flush_all`'s capacity-0 early return is the gate.
fn flush_cpu_sheaves(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
) -> Result<(), SlabError> {
    pcs_flush_all(state, model, zonelist, cache_id)
}

/// `flush_all_cpus_locked(s)` (slub.c:4079-4104): the online-CPU
/// drain driver — per online CPU the `has_pcs_used` gate sets
/// `sfw->skip` or queues `flush_cpu_sheaves`; the pin's second loop
/// `flush_work`s the queued ones. The workqueue is FLATTENED (the
/// harness discipline, docs/design/flush-recheck.md §5):
/// `queue_work_on` runs the handler immediately ON the target CPU,
/// so the pin's queue-loop then flush-loop reduces to running in
/// ascending CPU order; `flush_lock` + `lockdep_assert_cpus_held`
/// are the `&mut SlubState` discipline. DEAD cpus never see this
/// iteration — their sheaves drained at the `slub_cpu_dead`
/// teardown (the register's dead-CPU-separate claim). On a model
/// failure the walk stops after restoring the caller CPU.
pub fn flush_all_cpus_locked(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
) -> Result<(), SlabError> {
    let prev_cpu = state.current_cpu;
    for cpu in 0..NR_POSSIBLE_CPUS {
        if !state.cpu_online[cpu] {
            continue;
        }
        if !has_pcs_used(state, cache_id, cpu) {
            state.slub_flush[cpu].skip = true;
            continue;
        }
        state.slub_flush[cpu].skip = false;
        state.slub_flush[cpu].s = cache_id;
        state.current_cpu = cpu; // the work runs ON cpu (the flatten)
        let result = flush_cpu_sheaves(state, model, zonelist, cache_id);
        state.current_cpu = prev_cpu;
        result?;
    }
    Ok(())
}

/// `flush_all(s)` (slub.c:4107-4111): `cpus_read_lock` +
/// [`flush_all_cpus_locked`] — the hotplug-read exclusion is the
/// `&mut SlubState` discipline.
pub fn flush_all(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cache_id: u32,
) -> Result<(), SlabError> {
    flush_all_cpus_locked(state, model, zonelist, cache_id)
}

/// `flush_rcu_sheaf(w)` (slub.c:4130-4151): the per-CPU work
/// handler — detach `pcs->rcu_free` under the sheaf lock and hand
/// it to `call_rcu(rcu_free_sheaf_nobarn)` beyond the lock, on the
/// CURRENT cpu (the flatten switches it, as
/// [`flush_cpu_sheaves`]). NO gate: the caller queues it
/// unconditionally; a rejected handoff returns the sheaf to its
/// slot (the retention rule, [`pcs_flush_all`]).
fn flush_rcu_sheaf(state: &mut SlubState, cache_id: u32) -> Result<(), SlabError> {
    state.sheaf_lock(cache_id)?;
    let rcu_free = {
        let pcs = &mut state.cache_sheaves[cache_id as usize].percpu[state.current_cpu];
        let r = pcs.rcu_free;
        pcs.rcu_free = SHEAF_NONE;
        r
    };
    state.sheaf_unlock(cache_id)?;
    if rcu_free != SHEAF_NONE {
        if let Err(e) = state.rcu.call_rcu(RcuKind::SheafNoBarn(rcu_free, cache_id)) {
            state.cache_sheaves[cache_id as usize].percpu[state.current_cpu].rcu_free = rcu_free;
            return Err(e);
        }
    }
    Ok(())
}

/// `flush_rcu_sheaves_on_cache(s)` (slub.c:4154-4182): queue
/// [`flush_rcu_sheaf`] on EVERY online cpu UNCONDITIONALLY —
/// "we don't check if rcu_free sheaf exists - racing
/// __kfree_rcu_sheaf() might have just removed it - by executing
/// flush_rcu_sheaf() on the cpu we make sure the
/// __kfree_rcu_sheaf() finished its call_rcu()" (slub.c:4163-4167).
/// `sfw->skip` stays untouched (the pin's `INIT_WORK` writes only
/// the work and `sfw->s`). The flatten runs each work in ascending
/// cpu order.
pub fn flush_rcu_sheaves_on_cache(state: &mut SlubState, cache_id: u32) -> Result<(), SlabError> {
    let prev_cpu = state.current_cpu;
    for cpu in 0..NR_POSSIBLE_CPUS {
        if !state.cpu_online[cpu] {
            continue;
        }
        state.slub_flush[cpu].s = cache_id;
        state.current_cpu = cpu;
        let result = flush_rcu_sheaf(state, cache_id);
        state.current_cpu = prev_cpu;
        result?;
    }
    Ok(())
}

/// `deferred_work_barrier()` (slub.c:6581-6588): `for_each_possible_cpu
/// irq_work_sync(&per_cpu_ptr(&deferred_percpu_work, cpu)->work)` —
/// POSSIBLE cpus, not online (a dead cpu's queued work is also
/// waited for). Single-threaded flatten: each cpu's SYNC performs
/// that cpu's gated delivery — [`crate::defer::run_deferred_work`]
/// takes the pending flag before its body (the same clear-before-run
/// the scripted M delivery uses), so an idle cpu is a no-op.
pub fn deferred_work_barrier(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
) -> Result<(), SlabError> {
    let prev_cpu = state.current_cpu;
    for cpu in 0..NR_POSSIBLE_CPUS {
        state.current_cpu = cpu;
        let result = crate::defer::run_deferred_work(state, model, zonelist);
        state.current_cpu = prev_cpu;
        result?;
    }
    Ok(())
}

/// `flush_all_rcu_sheaves()` (slub.c:4185-4202, the
/// kvfree_rcu barrier driver): the [`deferred_work_barrier`] FIRST
/// ("Must be called before flush_rcu_sheaves_on_cache()" —
/// slub.c:6580: a sheaf `__kfree_rcu_sheaf` just detached from a
/// cpu must reach `call_rcu` BEFORE the per-cpu `rcu_free` drain,
/// else it is missed), then the unconditional per-cpu drain for
/// every sheaves cache (registry walk newest-first, the
/// [`slub_cpu_dead`] order), then [`crate::rcu::rcu_barrier`] to
/// wait for preceding handoffs only. `slab_mutex`/
/// `cpus_read_lock` are the `&mut SlubState` discipline.
pub fn flush_all_rcu_sheaves(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
) -> Result<(), SlabError> {
    deferred_work_barrier(state, model, zonelist)?;
    for id in (0..state.registry.len()).rev() {
        let s = cache_snapshot(state, id as u32)?;
        if s.sheaf_capacity == 0 {
            continue;
        }
        flush_rcu_sheaves_on_cache(state, id as u32)?;
    }
    crate::rcu::rcu_barrier(state, model, zonelist)
}

/// `slab_mem_going_offline_callback()` (slub.c:8535-8547): the
/// memory-offline sweep — EVERY registry cache gets the online drain
/// plus the node shrink (NO `cache_has_sheaves` gate on the calls:
/// a sheaves-less cache drains zero cpus through `has_pcs_used` and
/// shrinks its node lists normally). The pin ignores the per-cache
/// `__kmem_cache_do_shrink` returns and always returns 0; the model
/// propagates a bounded-model failure instead (the `slub_cpu_dead`
/// abort-walk precedent).
pub fn slab_mem_going_offline_callback(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
) -> Result<i32, SlabError> {
    for id in (0..state.registry.len()).rev() {
        flush_all_cpus_locked(state, model, zonelist, id as u32)?;
        crate::shrink::__kmem_cache_do_shrink(state, model, zonelist, id as u32)?;
    }
    Ok(0)
}

/// `slub_cpu_setup(cpu)` (slub.c:4206-4253): the `CPUHP_SLUB_DEAD`
/// STARTING callback — it installs a node barn into every sheaf
/// cache for a booting CPU's node when that node has none yet.
/// `cpu_to_node(cpu)` is node 0 for every CPU (the single-node
/// convention) and the `slab_barn_nodes` mask is `{0}` (the
/// `for_each_node_state(node, N_MEMORY)` init, slub.c:8757-8761 —
/// the init_chain step-4 recorded mask), so upstream's
/// `if (node_isset(nid, slab_barn_nodes)) return 0;` (:4216-4218)
/// is the ENTIRE function in this configuration: no state, no
/// failure. The barn-install loop behind that early return is the
/// multi-node path (recorded out of slice with the NUMA wiring).
pub fn slub_cpu_setup(_cpu: usize) -> Result<(), SlabError> {
    Ok(())
}

/// `slub_cpu_dead(cpu)` (slub.c:4255-4266): the `CPUHP_SLUB_DEAD`
/// teardown callback — drain the dead CPU's sheaves from EVERY
/// cache. Upstream takes `slab_mutex` and
/// `list_for_each_entry(s, &slab_caches, list)`; `list_add`
/// head-inserts (slab_common.c:257), so the walk visits the
/// NEWEST cache first — the registry's ids follow creation order,
/// so the model walks them descending. The `cache_has_sheaves(s)`
/// gate is applied at the [`__pcs_flush_all_cpu`] entry (the same
/// gate, as the module header records). `slab_mutex` exclusion is
/// the `&mut SlubState` discipline (every registry mutator holds
/// it — the lock-order audit, docs/inventory/slub-locking-audit.md);
/// the CPU is not executing, so no sheaf lock is taken (the
/// upstream :3081 comment).
///
/// Upstream cannot fail (every callee is void); the model `Err`
/// paths are the bounded queues (`RcuQueueOverflow`, the flush
/// charging) and the out-of-range CPU (checked before any
/// mutation at the [`__pcs_flush_all_cpu`] entry). A model
/// failure aborts the walk: newer caches are already drained, the
/// failing cache keeps every slot it owns (`__pcs_flush_all_cpu`
/// clears a slot only after its handoff succeeded), and older
/// caches are untouched — a state upstream cannot reach, recorded
/// rather than hidden.
pub fn slub_cpu_dead(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    cpu: usize,
) -> Result<(), SlabError> {
    if !state.cpuhp_slub_dead_registered {
        return Err(SlabError::SlubCpuhpNotRegistered);
    }
    if cpu >= NR_POSSIBLE_CPUS {
        return Err(SlabError::CpuOutOfRange(cpu));
    }
    // CPUHP_SLUB_DEAD runs after the core has removed the CPU
    // from the online set. A failed drain must not schedule it.
    state.cpu_online[cpu] = false;
    for id in (0..state.registry.len()).rev() {
        __pcs_flush_all_cpu(state, model, zonelist, id as u32, cpu)?;
    }
    Ok(())
}
