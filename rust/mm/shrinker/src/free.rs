//! `shrinker_put` / `shrinker_try_get` / `shrinker_free`
//! (mm/shrinker.c:774-825): the refcount + completion
//! drain, list removal, and RCU free transition over
//! the value-model `Shrinker`.

use super::{Shrinker, SHRINKER_MEMCG_AWARE, SHRINKER_REGISTERED};

/// `shrinker_put()` (shrinker.c:660-674): drop a ref;
/// when the count reaches 0, complete the `done`
/// completion (waking `shrinker_free`'s wait).
pub fn shrinker_put(sh: &mut Shrinker) -> bool {
    if sh.refcount == 0 {
        return false;
    }
    sh.refcount -= 1;
    if sh.refcount == 0 {
        sh.done.done = 1;
        return true;
    }
    false
}

/// `shrinker_try_get()` (shrinker.c:676-686): take a
/// ref iff the count is nonzero.
pub fn shrinker_try_get(sh: &mut Shrinker) -> bool {
    if sh.refcount == 0 {
        return false;
    }
    sh.refcount += 1;
    true
}

/// Outcome of `shrinker_free()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShrinkerFreeOutcome {
    /// NULL input — the C early return.
    Null,
    /// Registered: refcount dropped, completion waited,
    /// unlinked, REGISTERED cleared, RCU free queued.
    FreedRegistered,
    /// Not registered: debugfs name freed + RCU free
    /// queued (no list/completion legs).
    FreedUnregistered,
    /// Registered but the completion never completed
    /// (refcount stuck above 0) — the C `wait_for_completion`
    /// would block; modelled as an explicit refusal.
    WaitBlocked,
}

/// `shrinker_free()` (shrinker.c:782-825) over the value
/// model. `completion_done` models `wait_for_completion`
/// returning (the single-threaded model completes the
/// wait when the refcount reaches 0 via `shrinker_put`).
pub fn shrinker_free(slot: &mut Option<Shrinker>) -> ShrinkerFreeOutcome {
    let Some(sh) = slot.as_mut() else {
        return ShrinkerFreeOutcome::Null;
    };
    let was_registered = sh.flags & SHRINKER_REGISTERED != 0;
    if was_registered {
        shrinker_put(sh);
        if sh.done.done == 0 && sh.refcount != 0 {
            return ShrinkerFreeOutcome::WaitBlocked;
        }
        // list_del_rcu + clear REGISTERED.
        sh.list_next = 0;
        sh.list_prev = 0;
        sh.flags &= !SHRINKER_REGISTERED;
    }
    // debugfs name free + memcg remove are state-only
    // legs in the model; the flags record them.
    if sh.flags & SHRINKER_MEMCG_AWARE != 0 {
        sh.flags &= !SHRINKER_MEMCG_AWARE;
    }
    // call_rcu(shrinker_free_rcu_cb): nr_deferred + struct
    // freed — the value slot is dropped here.
    *slot = None;
    if was_registered {
        ShrinkerFreeOutcome::FreedRegistered
    } else {
        ShrinkerFreeOutcome::FreedUnregistered
    }
}
