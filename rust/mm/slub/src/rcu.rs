// SPDX-License-Identifier: GPL-2.0-only
//! Deferred reclamation with a grace-period model
//! (`call_rcu` / `synchronize_rcu`, mm/slub.c
//! `rcu_free_sheaf` :6121, `rcu_free_sheaf_nobarn` :3024,
//! `rcu_free_slab` :3548, `free_slab` :3554).
//!
//! Upstream defers the reclamation of sheaves and
//! `SLAB_TYPESAFE_BY_RCU` slabs through `call_rcu` so RCU
//! readers can still observe the old objects until a grace
//! period elapses. The queue stores slab and sheaf identities, while
//! the kernel RCU machine gates dispatch through task::poll_grace_period.
//! An entry leaves the queue only after its
//! callback succeeds: a rejected enqueue or a failed callback
//! keeps the deferred work and its ownership queued (upstream
//! neither can fail). A deferred sheaf/slab remains fully
//! present (and its objects still flushed only at callback
//! time) until `synchronize_rcu` runs.

use buddy::BuddyObjModel;

use crate::cache::{KmemCache, SLAB_TYPESAFE_BY_RCU};
use crate::sheaf::{
    free_empty_sheaf, sheaf_flush_unused, SlubState, MAX_EMPTY_SHEAVES, MAX_FULL_SHEAVES,
    SHEAF_NONE,
};
use crate::slab::{free_slab, SlabError};
use crate::slabmem::{self, PARTIAL_NULL};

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

/// `tree.c:417 DEFAULT_RCU_BLIMIT` (non-`RCU_STRICT_GRACE_PERIOD`):
/// the boot `rdp->blimit`, the per-`rcu_do_batch` callback quantum.
pub const DEFAULT_RCU_BLIMIT: usize = rcu::DEFAULT_RCU_BLIMIT as usize;

/// `tree.c:438 rcu_divisor` (boot 7): the quantum scaling divisor of
/// `rcu_do_batch`'s `bl = rdp->blimit.max(pending >> div)`
/// (tree.c:2613-2615). Callback floods raising `rdp->blimit` are
/// softirq-pressure state the batch harness never carries.
const RCU_DIVISOR: usize = 7;

/// The deferred callback queue + grace-period generations.
///
/// Stamps count completed waits on this queue. The wait itself is
/// identified by the shared machine's wrap-safe sequence snapshot.
#[derive(Clone, Copy, Debug)]
pub struct RcuQueue {
    pending: [Option<(RcuKind, u64)>; RCU_QUEUE_CAP],
    len: usize,
    // A running sheaf can retire many slabs even when the FIFO is full.
    // Like slab->rcu_head, each detached slab owns its own continuation.
    dispatching: bool,
    first: u64,
    last: u64,
    linked: usize,
    /// The number of completed grace periods.
    pub completed_gp: u64,
    /// The `rdp->n_cbs_invoked` counterpart (kernel/rcu/tree.c:2685 —
    /// the cumulative dispatched-callback count, the debugfs
    /// `rcudata` observer): every `rcu_do_batch` step adds its
    /// `count`. The flush corpus's `r` echo reads its delta across
    /// the `rcu_barrier` window.
    pub n_cbs_invoked: u64,
    /// An in-flight normal GP, retained across blocked polls.
    waiting: Option<u64>,
}

impl RcuQueue {
    /// The empty queue (grace period 0).
    pub const fn new() -> Self {
        Self {
            pending: [None; RCU_QUEUE_CAP],
            len: 0,
            dispatching: false,
            first: PARTIAL_NULL,
            last: PARTIAL_NULL,
            linked: 0,
            completed_gp: 0,
            n_cbs_invoked: 0,
            waiting: None,
        }
    }

    /// A callback arriving after the wait started cannot share it.
    fn stamp(&self) -> u64 {
        self.completed_gp
            .wrapping_add(1 + u64::from(self.waiting.is_some()))
    }

    /// `call_rcu()`: defer `kind` until the grace period it stamps.
    pub fn call_rcu(&mut self, kind: RcuKind) -> Result<(), SlabError> {
        if self.pending_len() >= RCU_QUEUE_CAP {
            return Err(SlabError::RcuQueueOverflow);
        }
        let stamp = self.stamp();
        self.pending[self.len] = Some((kind, stamp));
        self.len += 1;
        Ok(())
    }

    /// The number of deferred callbacks awaiting a grace period.
    pub fn pending_len(&self) -> usize {
        self.len + self.linked
    }

    pub(crate) fn can_defer_slab(&self) -> bool {
        self.dispatching || self.pending_len() < RCU_QUEUE_CAP
    }

    fn defer_slab(
        &mut self,
        model: &mut BuddyObjModel<'_>,
        pfn: u64,
        cache: u32,
    ) -> Result<(), SlabError> {
        if self.len < RCU_QUEUE_CAP || !self.dispatching {
            return self.call_rcu(RcuKind::Slab(pfn, cache));
        }
        // The slab is off the partial list. Its two link words now store
        // the next PFN and the awaited grace period until promoted to
        // the FIFO.
        slabmem::set_list_next(model, pfn, PARTIAL_NULL)?;
        let stamp = self.stamp();
        slabmem::set_list_prev(model, pfn, stamp)?;
        if self.linked == 0 {
            self.first = pfn;
        } else {
            slabmem::set_list_next(model, self.last, pfn)?;
        }
        self.last = pfn;
        self.linked += 1;
        Ok(())
    }

    /// The inline prefix of the queued callbacks (FIFO order, with their
    /// enqueue-generation tags) — the ownership audit view for
    /// retention checks.
    pub fn pending_slice(&self) -> &[Option<(RcuKind, u64)>] {
        &self.pending[..self.len]
    }

    /// Include the slab-owned suffix in the ownership audit.
    pub fn pending<'a>(
        &'a self,
        model: &'a BuddyObjModel<'_>,
    ) -> impl Iterator<Item = Result<(RcuKind, u64), SlabError>> + 'a {
        let mut pfn = self.first;
        self.pending_slice()
            .iter()
            .flatten()
            .copied()
            .map(Ok)
            .chain((0..self.linked).map(move |_| {
                let item = (
                    RcuKind::Slab(pfn, slabmem::cache_id(model, pfn)?),
                    slabmem::list_prev(model, pfn)?,
                );
                pfn = slabmem::list_next(model, pfn)?;
                Ok(item)
            }))
    }

    /// The prefix of queued callbacks whose stamped grace period has
    /// completed (the DONE segment `rcu_segcblist_advance` produces
    /// and `rcu_do_batch` dispatches; stamps are non-decreasing, so
    /// the first stamp beyond the completed generation ends it).
    fn done_prefix(&self, model: &BuddyObjModel<'_>) -> Result<usize, SlabError> {
        let mut n = 0;
        for slot in &self.pending[..self.len] {
            match slot {
                Some((_, stamp)) if rcu::gp::ULONG_CMP_GE(self.completed_gp, *stamp) => n += 1,
                _ => return Ok(n),
            }
        }
        let mut pfn = self.first;
        for _ in 0..self.linked {
            if rcu::gp::ULONG_CMP_LT(self.completed_gp, slabmem::list_prev(model, pfn)?) {
                break;
            }
            n += 1;
            pfn = slabmem::list_next(model, pfn)?;
        }
        Ok(n)
    }

    fn pop_completed(&mut self, model: &BuddyObjModel<'_>) -> Result<(), SlabError> {
        self.pending.copy_within(1..self.len, 0);
        self.len -= 1;
        self.pending[self.len] = None;
        if self.linked != 0 {
            let pfn = self.first;
            let cache = slabmem::cache_id(model, pfn)?;
            let gp = slabmem::list_prev(model, pfn)?;
            self.first = slabmem::list_next(model, pfn)?;
            self.linked -= 1;
            if self.linked == 0 {
                self.last = PARTIAL_NULL;
            }
            self.pending[self.len] = Some((RcuKind::Slab(pfn, cache), gp));
            self.len += 1;
        }
        Ok(())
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
    free_slab(model, &mut state.vmstat, &cache, base_pfn)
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
        state.rcu.defer_slab(model, base_pfn, cache_id)
    } else {
        rcu_free_slab(state, model, cache_id, base_pfn)
    }
}

/// flush_rcu_sheaf (mm/slub.c:4130-4149). Detach under the local
/// lock and enqueue after unlocking. A rejected enqueue retains ownership.
pub fn flush_rcu_free(state: &mut SlubState, cache_id: u32) -> Result<bool, SlabError> {
    let cpu = state.current_cpu;
    state.sheaf_lock(cache_id)?;
    let slot = &mut state.cache_sheaves[cache_id as usize].percpu[cpu].rcu_free;
    let sheaf = core::mem::replace(slot, SHEAF_NONE);
    state.sheaf_unlock(cache_id)?;
    if sheaf == SHEAF_NONE {
        return Ok(false);
    }
    if let Err(e) = state.rcu.call_rcu(RcuKind::SheafNoBarn(sheaf, cache_id)) {
        state.sheaf_lock(cache_id)?;
        state.cache_sheaves[cache_id as usize].percpu[cpu].rcu_free = sheaf;
        state.sheaf_unlock(cache_id)?;
        return Err(e);
    }
    Ok(true)
}

/// `synchronize_rcu()`: advance one grace period and run the DONE
/// batch (callbacks whose stamped GP completed) in FIFO order, up to
/// the `rcu_do_batch` quantum, dispatching each kind to its upstream
/// callback. An entry is removed only after
/// its callback succeeds; entries enqueued during the dispatch
/// wait for the next grace period. On a callback failure the
/// failed entry and the unrun remainder stay queued (upstream
/// callbacks run from the infallible RCU core list — the model
/// must not discard their deferred work).
///
/// Returns the dispatched callback count — the `rcu_do_batch()`
/// return leg (tree.c `static int rcu_do_batch`, whose `count` of
/// invoked callbacks feeds `rdp->n_cbs_invoked` and the caller's
/// reschedule decision, tree.c:2684). The quantum excess stays
/// queued and is NOT counted.
pub fn synchronize_rcu(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
) -> Result<usize, SlabError> {
    dispatch_batch(state, model, zonelist, usize::MAX)
}

fn dispatch_batch(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
    limit: usize,
) -> Result<usize, SlabError> {
    // An entrained barrier can drain a DONE prefix without waiting
    // through another GP. A synchronize request still needs a full GP.
    if limit == usize::MAX || state.rcu.done_prefix(model)? == 0 {
        if !task::poll_grace_period(&mut state.rcu.waiting) {
            return Err(SlabError::RcuGracePending);
        }
        state.rcu.completed_gp = state.rcu.completed_gp.wrapping_add(1);
    }
    // The rcu_do_batch quantum (tree.c:2613-2615
    // `bl = blimit.max(pending >> div)`): the quantum excess stays
    // DONE for the next pass (this op IS the scripted raise). The
    // count is snapshotted before the first callback — the
    // extraction precedes invocation, so a nested call_rcu joins a
    // later batch.
    let done = state.rcu.done_prefix(model)?;
    let quantum = DEFAULT_RCU_BLIMIT.max(done >> RCU_DIVISOR);
    let mut dispatched = 0usize;
    for _ in 0..done.min(quantum).min(limit) {
        let (kind, _) = state.rcu.pending[0].expect("dense RCU queue");
        state.rcu.dispatching = true;
        let ran = match kind {
            RcuKind::Sheaf(sheaf_id, cache_id) => {
                rcu_free_sheaf(state, model, zonelist, sheaf_id, cache_id)
            }
            RcuKind::SheafNoBarn(sheaf_id, cache_id) => {
                rcu_free_sheaf_nobarn(state, model, zonelist, sheaf_id, cache_id)
            }
            RcuKind::Slab(base_pfn, cache_id) => rcu_free_slab(state, model, cache_id, base_pfn),
        };
        // On failure the failed callback and everything behind it
        // stay queued; the error stays loud for the next attempt.
        state.rcu.dispatching = false;
        ran?;
        state.rcu.pop_completed(model)?;
        dispatched += 1;
        state.rcu.n_cbs_invoked += 1;
    }
    Ok(dispatched)
}

/// The FIFO position of Linux's barrier callback (tree.c:3830).
/// Enqueues by earlier callbacks land behind that position.
pub fn rcu_barrier(
    state: &mut SlubState,
    model: &mut BuddyObjModel<'_>,
    zonelist: &[usize],
) -> Result<(), SlabError> {
    let mut remaining = state.rcu.pending_len();
    while remaining != 0 {
        // A late first arrival can be stamped one GP beyond an
        // interrupted wait. Only that earlier wait may finish empty.
        let resuming = state.rcu.waiting.is_some();
        let ran = dispatch_batch(state, model, zonelist, remaining)?;
        if ran == 0 && !resuming {
            return Err(SlabError::RcuBarrierStall);
        }
        remaining -= ran;
    }
    Ok(())
}
