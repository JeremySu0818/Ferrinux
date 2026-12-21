// SPDX-License-Identifier: GPL-2.0-only
//! Deferred reclamation with a grace-period model
//! (`call_rcu` / `synchronize_rcu`, mm/slub.c
//! `rcu_free_sheaf` :6121, `rcu_free_sheaf_nobarn` :3024,
//! `rcu_free_slab` :3548, `free_slab` :3554).
//!
//! Upstream defers the reclamation of sheaves and
//! `SLAB_TYPESAFE_BY_RCU` slabs through `call_rcu` so RCU
//! readers can still observe the old objects until a grace
//! period elapses. The kernel `rcu` crate is unsafe-pointer
//! based and cannot be used from this `forbid(unsafe_code)`
//! crate, so this module models the observable semantics
//! safely: `call_rcu` enqueues a deferred callback with the
//! current grace-period generation, and `synchronize_rcu`
//! runs every pending callback in FIFO order after advancing
//! the generation. A deferred sheaf/slab remains fully
//! present (and its objects still flushed only at callback
//! time) until `synchronize_rcu` runs.

use buddy::BuddyObjModel;

use crate::cache::{KmemCache, SLAB_TYPESAFE_BY_RCU};
use crate::sheaf::{
    free_empty_sheaf, sheaf_flush_unused, SlubState, MAX_EMPTY_SHEAVES, MAX_FULL_SHEAVES,
    SHEAF_NONE,
};
use crate::slab::{free_slab, SlabError};

/// The deferred reclamation work: a sheaf or a slab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RcuKind {
    /// `rcu_free_sheaf`: (sheaf id, cache id).
    Sheaf(u32, u32),
    /// `rcu_free_sheaf_nobarn`: (sheaf id, cache id).
    SheafNoBarn(u32, u32),
    /// `rcu_free_slab`: (base pfn, cache id).
    Slab(u64, u32),
}

/// The pending-callback bound (fail-loud overflow).
pub const RCU_QUEUE_CAP: usize = 32;

/// The deferred callback queue + grace-period generation.
#[derive(Clone, Copy, Debug)]
pub struct RcuQueue {
    pending: [Option<(RcuKind, u64)>; RCU_QUEUE_CAP],
    len: usize,
    /// The number of completed grace periods.
    pub completed_gp: u64,
}

impl RcuQueue {
    /// The empty queue (grace period 0).
    pub const fn new() -> Self {
        Self {
            pending: [None; RCU_QUEUE_CAP],
            len: 0,
            completed_gp: 0,
        }
    }

    /// `call_rcu()`: defer `kind` until the next grace period.
    pub fn call_rcu(&mut self, kind: RcuKind) -> Result<(), SlabError> {
        if self.len >= RCU_QUEUE_CAP {
            return Err(SlabError::RcuQueueOverflow);
        }
        self.pending[self.len] = Some((kind, self.completed_gp));
        self.len += 1;
        Ok(())
    }

    /// The number of deferred callbacks awaiting a grace period.
    pub fn pending_len(&self) -> usize {
        self.len
    }

    /// Take the pending callbacks in FIFO order (the queue is
    /// cleared first, so callbacks enqueued during a grace
    /// period wait for the next one).
    fn drain(&mut self) -> [Option<RcuKind>; RCU_QUEUE_CAP] {
        let mut out = [None; RCU_QUEUE_CAP];
        for (i, slot) in self.pending.iter_mut().take(self.len).enumerate() {
            out[i] = core::mem::take(slot).map(|(kind, _)| kind);
        }
        self.len = 0;
        out
    }
}

impl Default for RcuQueue {
    fn default() -> Self {
        Self::new()
    }
}

/// `rcu_free_sheaf` (slub.c:6121): put a full sheaf to the
/// barn when it has room; otherwise flush its objects and put
/// it to the empty barn, or free the sheaf memory.
pub fn rcu_free_sheaf(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    sheaf_id: u32,
    cache_id: u32,
) -> Result<(), SlabError> {
    // `__rcu_free_sheaf_prepare`: the hooks are dead in this
    // config (slab_free_hook ≡ true, pfmemalloc false), so
    // every object survives and `pfmemalloc` is false.
    if state.sheaf_pool.get(sheaf_id)?.size == 0 {
        // `empty:` — the barn empty put or the free.
        if state.barns[cache_id as usize].allocated
            && state.barns[cache_id as usize].nr_empty() < MAX_EMPTY_SHEAVES
        {
            return state.barns[cache_id as usize].put_empty_sheaf(sheaf_id);
        }
        return free_empty_sheaf(state, model, zonelist, sheaf_id);
    }
    if state.barns[cache_id as usize].allocated
        && state.barns[cache_id as usize].nr_full() < MAX_FULL_SHEAVES
    {
        return state.barns[cache_id as usize].put_full_sheaf(sheaf_id);
    }
    // `flush:` — flush the objects, then the empty put or free.
    sheaf_flush_unused(state, model, cache_id, sheaf_id)?;
    if state.barns[cache_id as usize].allocated
        && state.barns[cache_id as usize].nr_empty() < MAX_EMPTY_SHEAVES
    {
        return state.barns[cache_id as usize].put_empty_sheaf(sheaf_id);
    }
    free_empty_sheaf(state, model, zonelist, sheaf_id)
}

/// `rcu_free_sheaf_nobarn` (slub.c:3024): flush and free,
/// never using the barn.
pub fn rcu_free_sheaf_nobarn(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    sheaf_id: u32,
    cache_id: u32,
) -> Result<(), SlabError> {
    sheaf_flush_unused(state, model, cache_id, sheaf_id)?;
    free_empty_sheaf(state, model, zonelist, sheaf_id)
}

/// `rcu_free_slab` (slub.c:3548): the deferred `__free_slab`.
pub fn rcu_free_slab(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    cache_id: u32,
    base_pfn: u64,
) -> Result<(), SlabError> {
    let cache: KmemCache = *state.registry.get(cache_id)?;
    free_slab(model, &mut state.table, &mut state.vmstat, &cache, base_pfn)
}

/// `free_slab` (slub.c:3554): `SLAB_TYPESAFE_BY_RCU` slabs are
/// deferred through `call_rcu`; others are freed immediately.
pub fn free_slab_deferred(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    cache_id: u32,
    base_pfn: u64,
) -> Result<(), SlabError> {
    let flags = state.registry.get(cache_id)?.flags;
    if flags & SLAB_TYPESAFE_BY_RCU != 0 {
        state.rcu.call_rcu(RcuKind::Slab(base_pfn, cache_id))
    } else {
        rcu_free_slab(state, model, cache_id, base_pfn)
    }
}

/// `pcs_flush_all`'s `rcu_free` take (slub.c:3048-3073): move
/// `pcs->rcu_free` into the deferred queue (`call_rcu` with
/// `rcu_free_sheaf_nobarn`). Returns whether a sheaf was deferred.
pub fn flush_rcu_free(state: &mut SlubState, cache_id: u32) -> Result<bool, SlabError> {
    let rcu_free = state.cache_sheaves[cache_id as usize].percpu[0].rcu_free;
    if rcu_free == SHEAF_NONE {
        return Ok(false);
    }
    state.cache_sheaves[cache_id as usize].percpu[0].rcu_free = SHEAF_NONE;
    state
        .rcu
        .call_rcu(RcuKind::SheafNoBarn(rcu_free, cache_id))?;
    Ok(true)
}

/// `synchronize_rcu()`: advance one grace period and run all
/// pending callbacks in FIFO order, dispatching each kind to
/// its upstream callback.
pub fn synchronize_rcu(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
) -> Result<(), SlabError> {
    let pending = state.rcu.drain();
    state.rcu.completed_gp = state.rcu.completed_gp.saturating_add(1);
    for kind in pending.into_iter().flatten() {
        match kind {
            RcuKind::Sheaf(sheaf_id, cache_id) => {
                rcu_free_sheaf(state, model, zonelist, sheaf_id, cache_id)?;
            }
            RcuKind::SheafNoBarn(sheaf_id, cache_id) => {
                rcu_free_sheaf_nobarn(state, model, zonelist, sheaf_id, cache_id)?;
            }
            RcuKind::Slab(base_pfn, cache_id) => {
                rcu_free_slab(state, model, cache_id, base_pfn)?;
            }
        }
    }
    Ok(())
}
