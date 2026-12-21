//! shrinker_put / try_get / shrinker_free host cells
//! (mm/shrinker.c:660-686, 774-825).

use shrinker::free::*;
use shrinker::{Shrinker, SHRINKER_MEMCG_AWARE, SHRINKER_REGISTERED};

fn registered() -> Shrinker {
    let mut sh = Shrinker::new();
    sh.refcount = 1;
    sh.flags = SHRINKER_REGISTERED;
    sh.list_next = 0x1000;
    sh.list_prev = 0x2000;
    sh
}

#[test]
fn put_completes_at_zero() {
    let mut sh = registered();
    assert!(shrinker_put(&mut sh)); // refcount 1 -> 0 completes
    assert_eq!(sh.refcount, 0);
    assert_eq!(sh.done.done, 1);
    // Second put is a no-op.
    assert!(!shrinker_put(&mut sh));
    assert_eq!(sh.refcount, 0);
}

#[test]
fn try_get_refuses_at_zero() {
    let mut sh = Shrinker::new();
    assert!(!shrinker_try_get(&mut sh));
    sh.refcount = 1;
    assert!(shrinker_try_get(&mut sh));
    assert_eq!(sh.refcount, 2);
}

#[test]
fn free_registered_drains_and_unlinks() {
    let mut slot = Some(registered());
    assert_eq!(shrinker_free(&mut slot), ShrinkerFreeOutcome::FreedRegistered);
    assert!(slot.is_none());
}

#[test]
fn free_unregistered() {
    let mut sh = Shrinker::new();
    sh.flags = SHRINKER_MEMCG_AWARE;
    let mut slot = Some(sh);
    assert_eq!(shrinker_free(&mut slot), ShrinkerFreeOutcome::FreedUnregistered);
    assert!(slot.is_none());
    assert_eq!(shrinker_free(&mut None), ShrinkerFreeOutcome::Null);
}

#[test]
fn free_waits_for_outstanding_refs() {
    let mut sh = registered();
    sh.refcount = 2; // a lookup holds a ref
    let mut slot = Some(sh);
    assert_eq!(shrinker_free(&mut slot), ShrinkerFreeOutcome::WaitBlocked);
    assert!(slot.is_some());
}
