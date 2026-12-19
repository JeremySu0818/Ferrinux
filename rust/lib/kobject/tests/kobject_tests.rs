// F.8a host cells: the kobject/kset lifecycle state machine of
// lib/kobject.c (pinned v7.3.9). Every cell mirrors the C function's
// exact legs (cite line-verified in the crate docs).

use kobject::*;

fn table() -> KobjectTable {
    KobjectTable::NEW
}

/// A static ktype with a counting release, to observe the
/// `t->release(kobj)` leg (kobject.c:689-694).
static mut RELEASES: u32 = 0;
fn counting_release(_t: &mut KobjectTable, _kid: Kid) {
    unsafe { RELEASES += 1 };
}
static CT: KobjType = KobjType {
    name: "counting",
    release: Some(counting_release),
};
static NOREL: KobjType = KobjType {
    name: "no-release",
    release: None,
};

#[test]
fn kobject_init_internal_legs() {
    // :197-208: kref 1, self-linked entry, state flags cleared,
    // state_initialized=1; :352 ktype recorded.
    let mut t = table();
    let k = t.kobject_create();
    assert_ne!(k, NIL);
    let s = t.slot(k).unwrap();
    assert_eq!(s.refcount, 1);
    assert_eq!(s.entry_next, HEAD);
    assert_eq!(s.entry_prev, HEAD);
    assert!(s.state_initialized);
    assert!(!s.state_in_sysfs);
    assert!(!s.state_add_uevent_sent);
    assert!(!s.state_remove_uevent_sent);
    assert_eq!(s.ktype.unwrap().name, "dynamic_kobj_ktype"); // :748-751
    assert_eq!(t.events(), 0);
}

#[test]
fn init_reinit_raises_pr_err_leg() {
    // :345-349 "tried to init an initialized object" — event, no
    // panic; the object re-initializes to kref 1.
    let mut t = table();
    let k = t.kobject_create();
    t.kobject_put(k); // put to 0 -> cleanup frees the dynamic slot
    let k2 = t.kobject_create();
    t.kobject_init(k2, &CT);
    assert_eq!(t.take_events(), EV_INIT_REINIT);
    assert_eq!(t.refcount(k2), 1);
    assert_eq!(t.slot(k2).unwrap().ktype.unwrap().name, "counting"); // :352
}

#[test]
fn set_name_slash_replacement_and_keep_legs() {
    // :270-271 (name && !fmt -> 0) and :281-292 ('/' -> '!').
    let mut t = table();
    let k = t.kobject_create();
    assert_eq!(t.kobject_set_name(k, Some(b"a/b:c")), 0);
    assert_eq!(t.name(k), b"a!b:c");
    assert_eq!(t.kobject_set_name(k, None), 0); // keep the old name
    assert_eq!(t.name(k), b"a!b:c");
    assert_eq!(t.events(), 0);
}

#[test]
fn set_name_toolong_takes_enomem() {
    let mut t = table();
    let k = t.kobject_create();
    let long = [b'x'; NAME_MAX + 1];
    assert_eq!(t.kobject_set_name(k, Some(&long)), -12); // -ENOMEM
    assert_eq!(t.events(), EV_SET_NAME_TOOLONG);
}

#[test]
fn add_uninitialized_and_empty_name_error_legs() {
    // add_internal :219-223 (empty name WARN -> -EINVAL) and
    // kobject_add :417-421 (uninitialized -> -EINVAL).
    let mut t = table();
    let k = t.kobject_create();
    assert_eq!(t.kobject_add_internal(k), -22); // no set_name yet
    assert_eq!(t.take_events(), EV_ADD_EMPTY_NAME);
    assert!(!t.slot(k).unwrap().state_in_sysfs);

    // The uninitialized leg rides the kset pre-register window: the
    // kset's kobject slot is LIVE (name set, ktype set) but NOT yet
    // kobject_init_internal'd (that runs inside kset_register).
    let ks = t.kset_create(b"pre", NIL);
    let kobj = t.krec(ks).unwrap().kobj;
    assert!(!t.slot(kobj).unwrap().state_initialized);
    assert_eq!(t.kobject_add(kobj, NIL, Some(b"other")), -22);
    assert_eq!(t.take_events(), EV_ADD_UNINIT);
}

#[test]
fn add_parent_reference_transfer_and_endstate() {
    // :224 parent = kobject_get(kobj->parent); child lands in_sysfs,
    // parent ref +1; del + put unwind exactly.
    let mut t = table();
    let p = t.kobject_create_and_add(b"parent", NIL);
    assert_eq!(t.refcount(p), 1);
    let c = t.kobject_create_and_add(b"child", p);
    assert_eq!(t.refcount(p), 2);
    assert!(t.slot(c).unwrap().state_in_sysfs);
    assert_eq!(t.slot(c).unwrap().parent, p);
    t.kobject_del(c);
    assert_eq!(t.refcount(p), 1); // kobject_del's put(parent) (:629)
    t.kobject_put(c); // cleanup: name freed, dynamic slot freed
    assert!(t.slot(c).is_none()); // dynamic_kobj_release (:742-746)
    assert_eq!(t.refcount(p), 1);
    assert_eq!(t.events(), 0);
}

#[test]
fn add_collision_is_the_recorded_sysfs_eexist_substitute() {
    // create_dir failure -> kobj_kset_leave + put(parent) +
    // parent=NULL + noisy print event (:241-252).
    let mut t = table();
    let p = t.kobject_create_and_add(b"bus", NIL);
    let a = t.kobject_create_and_add(b"same", p);
    assert_ne!(a, NIL);
    let b = t.kobject_create_and_add(b"same", p); // collision
    assert_eq!(b, NIL);
    assert_eq!(t.take_events(), EV_CREATE_ADD_FAIL | EV_ADD_DIR_ERROR);
    // p keeps its own base ref + the FIRST child's parent ref; the
    // colliding add's get/put round-tripped exactly.
    assert_eq!(t.refcount(p), 2);
    assert!(t.slot(a).unwrap().state_in_sysfs); // the first holder lives

    // A DIFFERENT name under the same parent is fine.
    let c = t.kobject_create_and_add(b"other", p);
    assert_ne!(c, NIL);
    // The SAME name under a DIFFERENT parent is fine (parent-keyed).
    let q = t.kobject_create_and_add(b"q", NIL);
    let d = t.kobject_create_and_add(b"same", q);
    assert_ne!(d, NIL);
    assert_eq!(t.take_events(), 0);
}

#[test]
fn cleanup_skips_parent_put_when_never_added() {
    // :680-686 "avoid dropping the parent reference unnecessarily":
    // an object that never entered sysfs must NOT drop a parent ref.
    let mut t = table();
    let p = t.kobject_create_and_add(b"p", NIL);
    let k = t.kobject_create(); // slot live, ktype set, never added
    t.slots[k as usize].parent = p; // the kset_create kobj.parent shape
    t.kobject_put(k); // 1 -> 0 -> cleanup
    assert_eq!(t.refcount(p), 1); // NO parent put happened
    assert!(t.slot(k).is_none());
    assert_eq!(t.events(), 0);
}

#[test]
fn cleanup_calls_release_and_frees_name() {
    let mut t = table();
    let k = t.kobject_create();
    t.kobject_init(k, &CT); // swap ktype (raises the re-init event)
    assert_eq!(t.kobject_set_name(k, Some(b"rel-me")), 0);
    t.take_events(); // clears the EV_INIT_REINIT from the swap
    unsafe { core::ptr::addr_of_mut!(RELEASES).write_volatile(0) };
    t.kobject_put(k);
    let rels = unsafe { core::ptr::addr_of!(RELEASES).read_volatile() };
    assert_eq!(rels, 1); // :689-694 calling ktype release
                         // The counting release does not free (a C leak-equivalent ktype):
                         // the kfree_const(name) leg (:696-700) is observable on the live
                         // slot as the name being dropped.
    let s = t.slot(k).unwrap();
    assert_eq!(s.name_len, 0);
    assert!(!s.state_in_sysfs);
}

#[test]
fn no_release_ktype_raises_debug_leg_event() {
    // :672-675 pr_debug "does not have a release() function".
    let mut t = table();
    let k = t.kobject_create();
    t.kobject_init(k, &NOREL);
    t.take_events(); // clears the re-init event
    t.kobject_put(k);
    assert_eq!(t.events(), EV_NO_RELEASE);
    assert!(t.slot(k).is_some()); // nobody freed it (C would leak too)
}

#[test]
fn kset_join_list_order_find_and_leave() {
    // kobj_kset_join :174-184 (kset_get + list_add_tail => INSERTION
    // ORDER), kset_find_obj :908-930, kobject_del leave + kset_put.
    let mut t = table();
    let ks = t.kset_create_and_add(b"ksetA", NIL);
    assert_ne!(ks, NIL);
    let kobj = t.krec(ks).unwrap().kobj;
    assert_eq!(t.refcount(kobj), 1);
    // kset_register's own KOBJ_ADD: the kset's kobject belongs to NO
    // kset and has no parent chain -> the REAL -EINVAL leg
    // (kobject_uevent.c:504-510): no add_uevent flag is set.
    assert!(!t.slot(kobj).unwrap().state_add_uevent_sent);

    let mut kids = [NIL; 3];
    for (i, n) in [b"one".as_slice(), b"two".as_slice(), b"three".as_slice()]
        .into_iter()
        .enumerate()
    {
        let k = t.kobject_create();
        t.slots[k as usize].kset = ks; // C: kobj.kset = &kset (pre-add)
        assert_eq!(t.kobject_add(k, NIL, Some(n)), 0);
        // The kset became the parent (:229-231).
        assert_eq!(t.slot(k).unwrap().parent, kobj);
        kids[i] = k;
    }
    // Each member holds TWO refs on the kset's kobject: the fallback
    // parent (add_internal :230) and the kset_get (kobj_kset_join).
    assert_eq!(t.refcount(kobj), 1 + 3 * 2);
    // list order (list_add_tail): one -> two -> three
    assert_eq!(t.ksets[ks as usize].list_next, kids[0]);
    assert_eq!(t.slots[kids[0] as usize].entry_next, kids[1]);
    assert_eq!(t.slots[kids[1] as usize].entry_next, kids[2]);
    assert_eq!(t.slots[kids[2] as usize].entry_next, HEAD);

    let f = t.kset_find_obj(ks, b"two");
    assert_eq!(f, kids[1]);
    assert_eq!(t.refcount(kids[1]), 2); // get_unless_zero took a ref
    assert_eq!(t.kset_find_obj(ks, b"missing"), NIL);
    t.kobject_put(f); // drop the find ref

    t.kobject_del(kids[0]);
    // del: parent put (:629) + kset_put (kobj_kset_leave) = -2.
    assert_eq!(t.refcount(kobj), 1 + 2 * 2);
    assert_eq!(t.ksets[ks as usize].list_next, kids[1]);
    t.kobject_del(kids[1]);
    t.kobject_del(kids[2]);
    t.kobject_put(kids[0]);
    t.kobject_put(kids[1]);
    t.kobject_put(kids[2]);
    assert_eq!(t.ksets[ks as usize].list_next, HEAD);
    assert_eq!(t.refcount(kobj), 1);
    // kset_unregister: kobject_del + kobject_put -> kset_release
    // frees both slots (:890-900, :927-934).
    t.kset_unregister(ks);
    assert!(t.krec(ks).is_none());
    assert!(t.slot(kobj).is_none());
    assert_eq!(t.events(), 0);
}

#[test]
fn kset_register_without_ktype_takes_pr_err_leg() {
    // :869-872 "must have a ktype to be initialized properly!" — the
    // STATIC-kset shape (a bare kset whose kobject was never given a
    // ktype): a zero-initialized kset slot.
    let mut t = table();
    t.ksets[0] = KsetRec {
        used: true,
        kobj: NIL,
        list_next: HEAD,
        list_prev: HEAD,
        filter: None,
    };
    assert_eq!(t.kset_register(0), -22);
    assert_eq!(t.events(), EV_KSET_NO_KTYPE);
}

#[test]
fn get_unless_zero_and_uninit_legs_and_underflow() {
    // :649-657 (NIL + live legs; the zero-resurrection branch is
    // defensive — a dead slot handle cannot be dereferenced in the
    // slot model), kref_get's uninit WARN (:639-642), kobject_put's
    // (:734-737) and the kref underflow guard (refcount_warn_saturate
    // — no decrement, no release).
    let mut t = table();
    assert_eq!(t.kobject_get_unless_zero(NIL), NIL);
    let k = t.kobject_create();
    assert_eq!(t.kobject_get_unless_zero(k), k);
    assert_eq!(t.refcount(k), 2);
    t.kobject_put(k);
    assert_eq!(t.refcount(k), 1);
    t.kobject_put(k); // -> 0 -> cleanup -> the dynamic slot is freed
    assert!(t.slot(k).is_none());
    assert_eq!(t.kobject_get_unless_zero(k), NIL); // cannot resurrect
    assert_eq!(t.take_events(), 0);

    // Uninit get/put WARN legs ride the kset pre-register window (the
    // only live-but-uninitialized kobject the surface produces): the
    // kset's kobject has refcount 0 until kset_init.
    let ks = t.kset_create(b"pre2", NIL);
    let kobj = t.krec(ks).unwrap().kobj;
    assert_eq!(t.kobject_get(kobj), kobj);
    assert_eq!(t.refcount(kobj), 1);
    t.kobject_put(kobj); // 1 -> 0 -> cleanup -> kset_release frees
    assert_eq!(t.events(), EV_GET_UNINIT | EV_PUT_UNINIT);
    assert!(t.krec(ks).is_none());
    t.take_events();

    // Underflow: ANOTHER pre-register window at refcount 0 -> put
    // raises the saturate event and changes NOTHING (no decrement,
    // no cleanup — the slot stays).
    let ks2 = t.kset_create(b"pre3", NIL);
    let kobj2 = t.krec(ks2).unwrap().kobj;
    t.kobject_put(kobj2);
    assert_eq!(t.events(), EV_PUT_UNINIT | EV_REF_UNDERFLOW);
    assert!(t.krec(ks2).is_some());
    assert!(t.slot(kobj2).is_some());
    assert_eq!(t.refcount(kobj2), 0);
}

#[test]
fn auto_del_branch_and_uevent_state_flags() {
    // __kobject_del :597-602 auto-fires REMOVE only when ADD was
    // SENT; the uevent flag legs sit at their exact placements
    // (kobject_uevent.c :493-494, :504-510, :515-520, :594).
    let mut t = table();
    let ks = t.kset_create_and_add(b"ksetB", NIL);
    let kobj = t.krec(ks).unwrap().kobj;

    // A kobject belonging to ksetB: its uevent ADD now has a kset
    // (membership) -> the :594 flag leg fires. CT keeps the slot
    // alive past cleanup so the post-cleanup flags are observable.
    let k = t.kobject_create();
    t.slots[k as usize].kset = ks;
    t.kobject_init(k, &CT); // (re-init event cleared below)
    assert_eq!(t.kobject_add(k, NIL, Some(b"flagged")), 0);
    t.take_events(); // clears EV_INIT_REINIT
    assert!(!t.slot(k).unwrap().state_add_uevent_sent); // kobject_add does NOT uevent
    assert_eq!(t.kobject_uevent(k, KobjAction::Add), 0);
    assert!(t.slot(k).unwrap().state_add_uevent_sent); // :594
    assert!(!t.slot(k).unwrap().state_remove_uevent_sent);

    // cleanup with add SENT: the auto __kobject_del fires REMOVE
    // (:597-602) -> the remove flag at entry (:493-494).
    t.kobject_put(k); // 1 -> 0: cleanup auto-dels (state_in_sysfs)
    assert!(t.slot(k).unwrap().state_remove_uevent_sent);
    assert!(!t.slot(k).unwrap().state_in_sysfs);
    assert_eq!(t.refcount(kobj), 1); // the leave + parent put drained both refs

    // uevent_suppress drop (:515-520): flag NOT set, return 0.
    let k2 = t.kobject_create();
    t.slots[k2 as usize].kset = ks;
    assert_eq!(t.kobject_add(k2, NIL, Some(b"suppressed")), 0);
    t.kobject_uevent_suppress(k2, true);
    assert_eq!(t.kobject_uevent(k2, KobjAction::Add), 0);
    assert!(!t.slot(k2).unwrap().state_add_uevent_sent);

    // A kset-less kobject: the -EINVAL leg (:504-510), no flags.
    let k3 = t.kobject_create_and_add(b"alone", NIL);
    assert_eq!(t.kobject_uevent(k3, KobjAction::Add), -22);
    assert!(!t.slot(k3).unwrap().state_add_uevent_sent);
    assert_eq!(t.events(), 0);
}

#[test]
fn get_path_builds_the_anchored_path() {
    // :107-172: 1 + sum(strlen+1) walking to the root; a nameless
    // participant takes the C length-0 -> NULL leg.
    let mut t = table();
    let a = t.kobject_create_and_add(b"kernel", NIL);
    let b = t.kobject_create_and_add(b"mm", a);
    let c = t.kobject_create_and_add(b"slab", b);
    let mut buf = [0u8; PATH_BUF];
    let n = t.kobject_get_path(c, &mut buf).unwrap();
    assert_eq!(&buf[..n], b"/kernel/mm/slab");
    assert_eq!(buf[n], 0); // C string
    let n = t.kobject_get_path(a, &mut buf).unwrap();
    assert_eq!(&buf[..n], b"/kernel");
    // A nameless kobject -> the 0-length leg.
    let e = t.kobject_create(); // live, initialized, NO name
    assert_eq!(t.kobject_get_path(e, &mut buf), None);
}

#[test]
fn slot_capacity_exhaustion_is_nil_not_panic() {
    // The recorded boot-era capacity: exhaustion takes the
    // kzalloc-NULL legs.
    let mut t = table();
    let mut last = NIL;
    for _ in 0..256 {
        last = t.kobject_create();
    }
    assert_ne!(last, NIL);
    assert_eq!(t.kobject_create(), NIL);
    assert_eq!(t.kobject_create_and_add(b"overflow", NIL), NIL);
}

#[test]
fn collision_error_path_leaves_kset_membership_clean() {
    // kobj_kset_join runs BEFORE create_dir (:232 before :240), so
    // the error rollback's kobj_kset_leave (:241-244) is LIVE: a
    // colliding member must not stay on the kset list, and the
    // kset/parent refs it took must be dropped.
    let mut t = table();
    let ks = t.kset_create_and_add(b"ksetC", NIL);
    let kobj = t.krec(ks).unwrap().kobj;
    let mk = |t: &mut KobjectTable, n: &[u8]| -> i32 {
        let k = t.kobject_create();
        t.slots[k as usize].kset = ks;
        t.kobject_add(k, NIL, Some(n))
    };
    assert_eq!(mk(&mut t, b"dup"), 0);
    assert_eq!(mk(&mut t, b"dup"), -17); // the -EEXIST substitute
    assert_eq!(t.take_events(), EV_ADD_DIR_ERROR);
    // The failed join unwound: exactly ONE member, refcount back to
    // kset-self 1 + first member 2.
    assert_eq!(t.refcount(kobj), 3);
    let mut n = 0;
    let mut cur = t.ksets[ks as usize].list_next;
    while cur != HEAD {
        n += 1;
        cur = t.slots[cur as usize].entry_next;
    }
    assert_eq!(n, 1);
}
