// SPDX-License-Identifier: GPL-2.0-only
//! F.8a — the kobject/kset core (`lib/kobject.c` + the state-flag
//! subset of `lib/kobject_uevent.c`, pinned v7.3.9; all cites
//! line-verified 2026-12-19).
//!
//! Design: docs/design/f8-kobject-base-notes.md. This is the REAL
//! kobject lifecycle state machine: `kobject_init` (:333-358),
//! `kobject_set_name_vargs` (:264-300), `kobject_add/_varg/_internal`
//! (:410-434, :360-372, :210-253), `kobj_kset_join/leave` (:174-195),
//! `kobject_get/get_unless_zero/put` (:636-647, :649-657, :730-740),
//! `kobject_release/cleanup` (:709-727 non-delayed — CONFIG_DEBUG_KOBJECT_RELEASE
//! is set-off in the pinned defconfig (CONFIG_DEBUG_KOBJECT is not set
//! :5326) — :663-702), `__kobject_del/kobject_del` (:585-641),
//! `kobject_create` (:764-775) / `kobject_create_and_add` (:789-806), `kset_init/register/
//! unregister` (:812-818, :861-888, :890-900), `kset_create` (:962-1000) /
//! `kset_create_and_add` (:1005-1025), `kset_find_obj`
//! (:908-930), `kset_release` (:927-934) and `kobject_get_path` +
//! `get_kobj_path_length` + `fill_kobj_path` (:107-172), plus the
//! kobject_uevent_env STATE legs (`state_remove_uevent_sent` at entry
//! :493-494, the kset walk :500-502, the no-kset `-EINVAL` :504-510,
//! `uevent_suppress` drop :516-521, `state_add_uevent_sent` in the
//! KOBJ_ADD switch :585-594).
//!
//! # Representation (recorded — docs/design/f8-kobject-base-notes.md §4)
//!
//! Upstream `struct kobject` is a 64-byte DWARF-pinned layout
//! (name/entry/parent/kset/ktype/sd/kref/state-bitfields). Nothing in
//! this era crosses a C boundary, so objects live in a fixed SLOT
//! TABLE (`Kid` handles) instead of free-standing pointers: slot ids
//! replace `kobject *`, the intrusive `entry` list_head is modelled
//! with `Kid` links (HEAD = the wrap-to-head sentinel ≙
//! INIT_LIST_HEAD self-link), and the name buffer is inline
//! (`NAME_MAX`, capacity overflow ≙ the `-ENOMEM` alloc-failure leg).
//! `kobj->sd` is CONSTANTLY absent: there is no kernfs yet — the
//! `create_dir`/`remove_dir` legs (sysfs_create_dir_ns, default_groups,
//! sysfs_get/put, sysfs_enable_ns) create no nodes. The lifecycle
//! STATE those legs drive (`state_in_sysfs`, the auto-cleanup branch,
//! the `(parent,name)` collision that upstream sees as the sysfs
//! `-EEXIST`) IS modelled faithfully — the collision check is the
//! recorded in-table substitute for the sysfs name collision.
//! `kobject_uevent`'s netlink broadcast is recorded absent (no net
//! core until F.12; upstream uevents with no listener are silent
//! drops): only the state flags the real function sets are modelled,
//! at their exact upstream placement. `dump_stack_lvl` companions of
//! the misuse `pr_err`s are out of model; the console rendering of
//! every misuse/error print lives with the CALLER (the init-crate
//! precedent): each leg raises a sticky `EV_*` event bit instead.
//! `kobject_rename` (no boot consumer pre-F.8b) and
//! `kobject_get_ownership`/namespace glue (sysfs-display-only) are
//! recorded deferrals.

#![no_std]

/// Slot handle (≙ `struct kobject *`).
pub type Kid = u32;
/// ≙ NULL.
pub const NIL: Kid = u32::MAX;
/// List-link sentinel ≙ "this link IS the head / self-linked"
/// (INIT_LIST_HEAD); list heads store it when empty.
pub const HEAD: Kid = u32::MAX - 1;

/// Name capacity; overflow takes the `-ENOMEM` leg (recorded — C's
/// kvasprintf allocation failure analogue; every boot-era name fits).
pub const NAME_MAX: usize = 64;
/// `kobject_get_path` caller buffer capacity.
pub const PATH_BUF: usize = 256;

/// Kobject slot capacity (boot era: kernel_kobj + the driver-model
/// kobjects; recorded capacity).
const NSLOT: usize = 256;
/// Kset slot capacity (recorded capacity).
const NKSET: usize = 64;

// errno (asm-generic/errno.h): ENOENT 2, ENOMEM 12, EEXIST 17, EINVAL 22.
const ENOENT: i32 = -2;
const ENOMEM: i32 = -12;
const EEXIST: i32 = -17;
const EINVAL: i32 = -22;

/// Sticky misuse/event bits — the caller renders the upstream prints
/// (init-crate precedent); the payload gates assert `events() == 0`.
pub const EV_INIT_REINIT: u32 = 1 << 0; // kobject_init on an initialized object (:345-349 pr_err)
pub const EV_ADD_UNINIT: u32 = 1 << 1; // kobject_add on an uninitialized object (:417-421 pr_err)
pub const EV_ADD_EMPTY_NAME: u32 = 1 << 2; // add_internal empty name (:219-223 WARN)
pub const EV_GET_UNINIT: u32 = 1 << 3; // kobject_get on an uninitialized object (:639-642 WARN)
pub const EV_PUT_UNINIT: u32 = 1 << 4; // kobject_put on an uninitialized object (:734-737 WARN)
pub const EV_REF_UNDERFLOW: u32 = 1 << 5; // kref_put on 0 (refcount_warn_saturate — no cleanup, kref.h)
pub const EV_ADD_DIR_ERROR: u32 = 1 << 6; // create_dir failure prints (:247-252 pr_err x2)
pub const EV_CREATE_ADD_FAIL: u32 = 1 << 7; // kobject_create_and_add pr_warn (:799-800)
pub const EV_KSET_NO_KTYPE: u32 = 1 << 8; // kset_register without ktype (:869-872 pr_err)
pub const EV_NO_RELEASE: u32 = 1 << 9; // cleanup with a release-less ktype (:672-675 pr_debug)
pub const EV_SET_NAME_NOMEM: u32 = 1 << 10; // kvasprintf_const failure (:273-276)
pub const EV_SET_NAME_TOOLONG: u32 = 1 << 11; // NAME_MAX capacity (recorded ≙ ENOMEM)
pub const EV_INIT_BAD_KOBJ: u32 = 1 << 12; // kobject_init on a dead slot (:336-338 "invalid kobject pointer!")

/// `enum kobject_action` (kobject_uevent.h) — the variants with legs
/// in the state machine.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum KobjAction {
    Add,
    Remove,
    Change,
    Offline,
    Online,
    Bind,
    Unbind,
}

/// The ktype legs this era consumes: `release` (kobject.c `t->release`).
/// `sysfs_ops`/`default_groups`/`child_ns_type`/`namespace`/
/// `get_ownership` are sysfs-display legs — recorded absent (§4).
pub struct KobjType {
    pub name: &'static str,
    pub release: Option<ReleaseFn>,
}

/// ≙ `void (*release)(struct kobject *)`; the slot table is passed
/// explicitly (the slot-id representation of the container_of idiom).
pub type ReleaseFn = fn(&mut KobjectTable, Kid);

/// One kobject (≙ `struct kobject`; `sd` is constantly NULL — the
/// kernfs record).
#[derive(Clone, Copy)]
pub struct KobjSlot {
    pub used: bool,
    pub name: [u8; NAME_MAX],
    pub name_len: u8,
    /// `struct list_head entry` (the kset membership link).
    pub entry_next: Kid,
    pub entry_prev: Kid,
    pub parent: Kid,
    /// The kset this kobject belongs to (slot id), NIL = none.
    pub kset: Kid,
    pub ktype: Option<&'static KobjType>,
    pub refcount: u32,
    pub state_initialized: bool,
    pub state_in_sysfs: bool,
    pub state_add_uevent_sent: bool,
    pub state_remove_uevent_sent: bool,
    pub uevent_suppress: bool,
}

const ZERO_SLOT: KobjSlot = KobjSlot {
    used: false,
    name: [0; NAME_MAX],
    name_len: 0,
    entry_next: HEAD,
    entry_prev: HEAD,
    parent: NIL,
    kset: NIL,
    ktype: None,
    refcount: 0,
    state_initialized: false,
    state_in_sysfs: false,
    state_add_uevent_sent: false,
    state_remove_uevent_sent: false,
    uevent_suppress: false,
};

/// One kset (≙ `struct kset` {list, list_lock, kobj, uevent_ops};
/// the list_lock regions are boot-order single-CPU — recorded, and
/// `uevent_ops` is reduced to the filter leg that can DROP an event;
/// the add_uevent_var `uevent` hook is env-content (broadcast absent)
/// — recorded).
#[derive(Clone, Copy)]
pub struct KsetRec {
    pub used: bool,
    /// ≙ `k->kobj` (its own kobject slot).
    pub kobj: Kid,
    /// ≙ `k->list` head.
    pub list_next: Kid,
    pub list_prev: Kid,
    /// ≙ `uevent_ops->filter` (returns false => event dropped,
    /// kobject_uevent.c:522-529).
    pub filter: Option<fn(&KobjectTable, Kid) -> bool>,
}

const ZERO_KSET: KsetRec = KsetRec {
    used: false,
    kobj: NIL,
    list_next: HEAD,
    list_prev: HEAD,
    filter: None,
};

/// The kobject universe for this boot era (one instance owned by the
/// consumer — the payload holds it as a static; host tests own
/// locals).
/// One `sysfs_create_link()` entry: a symlink named `name`
/// in `from`'s directory pointing at `to`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LinkRec {
    pub from: Kid,
    pub to: Kid,
    pub name: [u8; NAME_MAX],
    pub name_len: u8,
}

impl LinkRec {
    pub const ZERO: LinkRec = LinkRec {
        from: NIL,
        to: NIL,
        name: [0; NAME_MAX],
        name_len: 0,
    };
    pub fn name_bytes(&self) -> &[u8] {
        &self.name[..self.name_len as usize]
    }
}

pub const NLINK: usize = 64;

pub struct KobjectTable {
    pub slots: [KobjSlot; NSLOT],
    pub ksets: [KsetRec; NKSET],
    /// `sysfs_create_link` entries (the directory symlink
    /// layer; `kobject_add`'s file model has no link
    /// analogue upstream either — links live in the
    /// parent's dentry).
    pub links: [LinkRec; NLINK],
    pub nlinks: usize,
    events: u32,
    /// Opaque OWNER context for ktype release fns whose owner object
    /// lives outside this table (the drivers/base DeviceModel; the
    /// upstream analogue is `container_of` from the kobject to the
    /// embedding struct). SAFETY INVARIANT (reviewed per AGENTS
    /// unsafe rules): while any kobject with such a ktype is alive,
    /// `owner` points to the live object that OWNS the release
    /// contract for every table object (set once before those ktypes
    /// are first used; the default null is never dereferenced by the
    /// kobject crate itself — only by owner-crate releases, which
    /// halt loudly on a violation rather than mis-free).
    pub owner: *mut (),
}

impl KobjectTable {
    pub const NEW: KobjectTable = KobjectTable {
        slots: [ZERO_SLOT; NSLOT],
        ksets: [ZERO_KSET; NKSET],
        links: [LinkRec::ZERO; NLINK],
        nlinks: 0,
        events: 0,
        owner: core::ptr::null_mut(),
    };

    /// The sticky event bits (misuse legs reached since construction).
    pub fn events(&self) -> u32 {
        self.events
    }
    pub fn take_events(&mut self) -> u32 {
        let e = self.events;
        self.events = 0;
        e
    }
    fn evt(&mut self, bit: u32) {
        self.events |= bit;
    }

    /// A live slot, if any.
    pub fn slot(&self, kid: Kid) -> Option<&KobjSlot> {
        self.slots.get(kid as usize).filter(|s| s.used)
    }
    /// A live kset, if any.
    pub fn krec(&self, ksid: Kid) -> Option<&KsetRec> {
        self.ksets.get(ksid as usize).filter(|k| k.used)
    }
    /// ≙ `kobject_name()`.
    pub fn name(&self, kid: Kid) -> &[u8] {
        match self.slot(kid) {
            Some(s) => &s.name[..s.name_len as usize],
            None => b"",
        }
    }
    pub fn refcount(&self, kid: Kid) -> u32 {
        self.slot(kid).map_or(0, |s| s.refcount)
    }

    fn evt_str_eq(a: &[u8], b: &[u8]) -> bool {
        let al = a.iter().position(|&c| c == 0).unwrap_or(a.len());
        let bl = b.iter().position(|&c| c == 0).unwrap_or(b.len());
        al == bl && a[..al] == b[..bl]
    }

    fn alloc_slot(&mut self) -> Kid {
        for (i, s) in self.slots.iter_mut().enumerate() {
            if !s.used {
                *s = ZERO_SLOT;
                s.used = true;
                return i as Kid;
            }
        }
        NIL
    }
    /// ≙ `kfree(kobj)` from a ktype release (the dynamic-kobject leg
    /// `dynamic_kobj_release` :775-779, and every user release).
    pub fn free_slot(&mut self, kid: Kid) {
        if let Some(s) = self.slots.get_mut(kid as usize) {
            if s.used {
                *s = ZERO_SLOT;
            }
        }
    }
    fn alloc_kset(&mut self) -> Kid {
        for (i, k) in self.ksets.iter_mut().enumerate() {
            if !k.used {
                *k = ZERO_KSET;
                k.used = true;
                return i as Kid;
            }
        }
        NIL
    }
    fn free_kset(&mut self, ksid: Kid) {
        if let Some(k) = self.ksets.get_mut(ksid as usize) {
            *k = ZERO_KSET;
        }
    }

    /// ≙ the `kfree(kset)` legs owned by CUSTOM ktype releases
    /// (bus_release/class_release free the `struct subsys_private`
    /// that embeds the kset — the drivers-base bridges need this;
    /// `kset_release` covers the plain kset_ktype case internally).
    pub fn free_kset_rec(&mut self, ksid: Kid) {
        self.free_kset(ksid);
    }

    // ------------------------------------------------------------------
    // kobject core
    // ------------------------------------------------------------------

    /// ≙ `kobject_init()` (:333-358). The NULL-ktype leg is
    /// type-enforced; the dead-slot slot-NULL leg takes the
    /// "invalid kobject pointer!" event.
    pub fn kobject_init(&mut self, kid: Kid, ktype: &'static KobjType) {
        let live = matches!(self.slots.get(kid as usize), Some(s) if s.used);
        if !live {
            self.evt(EV_INIT_BAD_KOBJ); // :336-338 + pr_err
            return;
        }
        if self.slots[kid as usize].state_initialized {
            self.evt(EV_INIT_REINIT); // :345-349 pr_err (+dump_stack, out of model)
        }
        // kobject_init_internal (:197-208)
        let s = &mut self.slots[kid as usize];
        s.refcount = 1; // kref_init
        s.entry_next = HEAD; // INIT_LIST_HEAD(&kobj->entry)
        s.entry_prev = HEAD;
        s.state_in_sysfs = false;
        s.state_add_uevent_sent = false;
        s.state_remove_uevent_sent = false;
        s.state_initialized = true;
        s.ktype = Some(ktype);
    }

    /// ≙ `kobject_init_and_add()` (:448-462): init + set name +
    /// parent + add_internal.
    pub fn kobject_init_and_add(
        &mut self,
        kid: Kid,
        ktype: &'static KobjType,
        parent: Kid,
        name: &[u8],
    ) -> i32 {
        self.kobject_init(kid, ktype);
        self.kobject_add(kid, parent, Some(name))
    }

    /// ≙ `kobject_set_name_vargs()` (:264-300). `fmt: None` models
    /// `fmt == NULL` (the keep-the-old-name leg :270-271; without an
    /// existing name it is kvasprintf_const's failure path).
    pub fn kobject_set_name(&mut self, kid: Kid, fmt: Option<&[u8]>) -> i32 {
        let live = matches!(self.slots.get(kid as usize), Some(s) if s.used);
        if !live {
            return EINVAL;
        }
        if self.slots[kid as usize].name_len > 0 && fmt.is_none() {
            return 0; // :270-271 "kobj->name && !fmt"
        }
        let src = match fmt {
            Some(n) => n,
            None => {
                self.evt(EV_SET_NAME_NOMEM); // kvasprintf_const(NULL) failure
                return ENOMEM;
            }
        };
        let src = {
            // C strings: strlen stops at the first NUL.
            let l = src.iter().position(|&c| c == 0).unwrap_or(src.len());
            &src[..l]
        };
        if src.len() > NAME_MAX {
            self.evt(EV_SET_NAME_TOOLONG); // recorded capacity ≙ -ENOMEM
            return ENOMEM;
        }
        let s = &mut self.slots[kid as usize];
        // The strchr(s, '/') leg (:281-292): C re-dups the string when
        // it may alias .rodata and strreplaces '/' with '!'; the
        // inline-buffer copy below always owns its bytes, so the
        // replacement applies to the copy — the SAME final name.
        for (d, &c) in s.name.iter_mut().zip(src.iter()) {
            *d = if c == b'/' { b'!' } else { c };
        }
        s.name_len = src.len() as u8;
        // kfree_const(kobj->name) is subsumed by the overwrite.
        0
    }

    /// ≙ `kobject_add()` (:410-434) + `kobject_add_varg()` (:360-372).
    pub fn kobject_add(&mut self, kid: Kid, parent: Kid, name: Option<&[u8]>) -> i32 {
        if self.slot(kid).is_none() {
            return EINVAL; // the !kobj leg (:414-415)
        }
        if !self.slots[kid as usize].state_initialized {
            self.evt(EV_ADD_UNINIT); // :417-421 pr_err (+dump_stack)
            return EINVAL;
        }
        let retval = self.kobject_set_name(kid, name);
        if retval != 0 {
            // kobject_add_varg's pr_err("can not set name properly!")
            // — the event was already raised by set_name.
            return retval;
        }
        self.slots[kid as usize].parent = parent; // :370 kobj->parent = parent
        self.kobject_add_internal(kid)
    }

    /// ≙ `kobject_add_internal()` (:210-253).
    pub fn kobject_add_internal(&mut self, kid: Kid) -> i32 {
        if self.slot(kid).is_none() {
            return ENOENT; // the !kobj leg (:215-216)
        }
        if self.slots[kid as usize].name_len == 0 {
            self.evt(EV_ADD_EMPTY_NAME); // :219-223 WARN, empty name
            return EINVAL;
        }

        let parent = self.kobject_get(self.slots[kid as usize].parent); // :224

        if self.slots[kid as usize].kset != NIL {
            // :226-232 join kset if set, use it as parent if we do
            // not already have one.
            let ks = self.slots[kid as usize].kset;
            let parent = if parent == NIL {
                let kk = self.ksets[ks as usize].kobj;
                self.kobject_get(kk)
            } else {
                parent
            };
            self.kobj_kset_join(kid);
            self.slots[kid as usize].parent = parent;
        }

        let error = self.create_dir(kid);
        if error != 0 {
            self.kobj_kset_leave(kid); // :241-244 rollback
            let p = self.slots[kid as usize].parent;
            self.kobject_put(p);
            self.slots[kid as usize].parent = NIL;
            self.evt(EV_ADD_DIR_ERROR); // the :247-252 noisy pr_errs
        } else {
            self.slots[kid as usize].state_in_sysfs = true; // :253
        }
        error
    }

    /// ≙ `create_dir()` (:67-105) MINUS the kernfs node legs (recorded
    /// §4): the only failure upstream can observe here in this boot
    /// is the sysfs name collision (`sysfs_create_dir_ns` ->
    /// `-EEXIST`); the in-table `(parent, name)` uniqueness check is
    /// the recorded substitute.
    fn create_dir(&self, kid: Kid) -> i32 {
        let me = &self.slots[kid as usize];
        for (i, s) in self.slots.iter().enumerate() {
            if i != kid as usize
                && s.used
                && s.state_in_sysfs
                && s.parent == me.parent
                && Self::evt_str_eq(
                    &s.name[..s.name_len as usize],
                    &me.name[..me.name_len as usize],
                )
            {
                return EEXIST;
            }
        }
        0
    }

    /// ≙ `kobj_kset_join()` (:174-184): kset_get + list_add_tail.
    fn kobj_kset_join(&mut self, kid: Kid) {
        let ks = self.slots[kid as usize].kset;
        if ks == NIL {
            return;
        }
        let kk = self.ksets[ks as usize].kobj;
        self.kobject_get(kk); // kset_get (kset.h: kobject_get(&k->kobj))
                              // list_add_tail(&kobj->entry, &k->list)
        let tail = self.ksets[ks as usize].list_prev;
        self.slots[kid as usize].entry_prev = tail;
        self.slots[kid as usize].entry_next = HEAD;
        self.ksets[ks as usize].list_prev = kid;
        if tail == HEAD {
            self.ksets[ks as usize].list_next = kid;
        } else {
            self.slots[tail as usize].entry_next = kid;
        }
    }

    /// ≙ `kobj_kset_leave()` (:186-195): list_del_init + kset_put.
    fn kobj_kset_leave(&mut self, kid: Kid) {
        let ks = self.slots[kid as usize].kset;
        if ks == NIL {
            return;
        }
        // list_del_init(&kobj->entry)
        let p = self.slots[kid as usize].entry_prev;
        let n = self.slots[kid as usize].entry_next;
        if p == HEAD && n == HEAD {
            self.ksets[ks as usize].list_next = HEAD;
            self.ksets[ks as usize].list_prev = HEAD;
        } else {
            if p == HEAD {
                self.ksets[ks as usize].list_next = n;
            } else {
                self.slots[p as usize].entry_next = n;
            }
            if n == HEAD {
                self.ksets[ks as usize].list_prev = p;
            } else {
                self.slots[n as usize].entry_prev = p;
            }
        }
        self.slots[kid as usize].entry_next = HEAD;
        self.slots[kid as usize].entry_prev = HEAD;
        let kk = self.ksets[ks as usize].kobj;
        self.kobject_put(kk); // kset_put
    }

    /// ≙ `kobject_get()` (:636-647).
    pub fn kobject_get(&mut self, kid: Kid) -> Kid {
        if kid == NIL {
            return NIL;
        }
        if self.slot(kid).is_none() {
            return NIL; // defensive: the slot model has no dangling pointers
        }
        if !self.slots[kid as usize].state_initialized {
            self.evt(EV_GET_UNINIT); // :639-642 WARN
        }
        self.slots[kid as usize].refcount += 1; // kref_get
        kid
    }

    /// ≙ `kobject_get_unless_zero()` (:649-657): zero-refcount
    /// objects are NOT resurrected.
    pub fn kobject_get_unless_zero(&mut self, kid: Kid) -> Kid {
        if kid == NIL || self.slot(kid).is_none() {
            return NIL;
        }
        if self.slots[kid as usize].refcount == 0 {
            return NIL; // kref_get_unless_zero failed
        }
        self.slots[kid as usize].refcount += 1;
        kid
    }

    /// ≙ `kobject_put()` (:730-740) -> `kref_put(&kobj->kref,
    /// kobject_release)` -> `kobject_cleanup` (non-delayed: the
    /// CONFIG_DEBUG_KOBJECT_RELEASE branch is compiled out in the
    /// pinned build).
    pub fn kobject_put(&mut self, kid: Kid) {
        if kid == NIL || self.slot(kid).is_none() {
            return;
        }
        if !self.slots[kid as usize].state_initialized {
            self.evt(EV_PUT_UNINIT); // :734-737 WARN
        }
        if self.slots[kid as usize].refcount == 0 {
            self.evt(EV_REF_UNDERFLOW); // refcount_warn_saturate: no decrement, no release
            return;
        }
        self.slots[kid as usize].refcount -= 1;
        if self.slots[kid as usize].refcount == 0 {
            self.kobject_cleanup(kid);
        }
    }

    /// ≙ `kobject_cleanup()` (:663-702).
    fn kobject_cleanup(&mut self, kid: Kid) {
        let mut parent = self.slots[kid as usize].parent; // :665
        let ktype = self.slots[kid as usize].ktype; // :666
        let had_name = self.slots[kid as usize].name_len > 0; // :667 (C saves the pointer)

        if let Some(t) = ktype {
            if t.release.is_none() {
                // :672-675 pr_debug "does not have a release() function"
                self.evt(EV_NO_RELEASE);
            }
        }

        // :677-687 remove from sysfs if the caller did not do it
        if self.slots[kid as usize].state_in_sysfs {
            self.kobject_del_inner(kid);
        } else {
            // "avoid dropping the parent reference unnecessarily"
            parent = NIL;
        }

        // :689-694 calling ktype release
        if let Some(t) = ktype {
            if let Some(rel) = t.release {
                rel(self, kid); // may free the slot (dynamic/kset releases)
            }
        }

        // :696-700 free name if we allocated it (kfree_const); a slot
        // freed by the release already dropped the name with it.
        if let Some(s) = self.slots.get_mut(kid as usize) {
            if s.used && had_name {
                s.name = [0; NAME_MAX];
                s.name_len = 0;
            }
        }

        self.kobject_put(parent); // :701
    }

    /// ≙ `__kobject_del()` (:585-614).
    fn kobject_del_inner(&mut self, kid: Kid) {
        // :592-595 sysfs_remove_groups(ktype->default_groups) —
        // recorded absent (no default groups exist without kernfs).
        // :597-602 send "remove" if the caller did not do it but sent
        // "add"
        if self.slots[kid as usize].state_add_uevent_sent
            && !self.slots[kid as usize].state_remove_uevent_sent
        {
            let _ = self.kobject_uevent(kid, KobjAction::Remove);
        }
        // :604-605 sysfs_remove_dir + sysfs_put(sd) — recorded absent
        // (sd is constantly NULL).
        self.slots[kid as usize].state_in_sysfs = false; // :606
        self.kobj_kset_leave(kid); // :607
        self.slots[kid as usize].parent = NIL; // :608
    }

    /// ≙ `kobject_del()` (:619-630).
    /// `sysfs_create_link()` (fs/sysfs/link.c): a symlink
    /// named `name` in `from`'s directory pointing at
    /// `to`. `-EEXIST` on a duplicate (from, name) pair,
    /// `-ENOMEM` at capacity.
    pub fn sysfs_create_link(&mut self, from: Kid, to: Kid, name: &[u8]) -> i32 {
        if self.links_of(from).any(|l| l.name_bytes() == name) {
            return -17; // -EEXIST
        }
        if self.nlinks >= NLINK {
            return -12; // -ENOMEM
        }
        let mut rec = LinkRec::ZERO;
        rec.from = from;
        rec.to = to;
        let n = name.len().min(NAME_MAX);
        rec.name[..n].copy_from_slice(&name[..n]);
        rec.name_len = n as u8;
        self.links[self.nlinks] = rec;
        self.nlinks += 1;
        0
    }

    /// `sysfs_create_link_nowarn()` (fs/sysfs/link.c): like
    /// `sysfs_create_link` but `-EEXIST` is tolerated.
    pub fn sysfs_create_link_nowarn(&mut self, from: Kid, to: Kid, name: &[u8]) -> i32 {
        let ret = self.sysfs_create_link(from, to, name);
        if ret == -17 {
            0
        } else {
            ret
        }
    }

    /// `sysfs_remove_link()` (fs/sysfs/link.c).
    pub fn sysfs_remove_link(&mut self, from: Kid, name: &[u8]) {
        if let Some(i) = self
            .links
            .iter()
            .position(|l| l.from == from && l.name_bytes() == name)
        {
            self.links[..self.nlinks].copy_within(i + 1..self.nlinks, i);
            self.nlinks -= 1;
            self.links[self.nlinks] = LinkRec::ZERO;
        }
    }

    /// The links whose `from` is `kid`.
    pub fn links_of(&self, kid: Kid) -> impl Iterator<Item = &LinkRec> {
        self.links[..self.nlinks].iter().filter(move |l| l.from == kid)
    }

    pub fn kobject_del(&mut self, kid: Kid) {
        if self.slot(kid).is_none() {
            return; // :624-625 the !kobj leg
        }
        let parent = self.slots[kid as usize].parent;
        self.kobject_del_inner(kid);
        self.kobject_put(parent); // :629
    }

    /// ≙ `kobject_create()` (:764-775): a zeroed slot + kobject_init
    /// with `dynamic_kobj_ktype` (its release ≙ the `kfree(kobj)` at
    /// :742-746 -> `free_slot`).
    /// Allocate a RAW slot for the object cores whose structs embed
    /// the kobject (device_initialize's `kobject_init(&dev->kobj,
    /// &device_ktype)`; bus/class/driver private kobjects): the
    /// caller owns the slot from here; kobject_init is the caller's
    /// own step.
    pub fn alloc_kobject(&mut self) -> Kid {
        self.alloc_slot()
    }

    pub fn kobject_create(&mut self) -> Kid {
        let kid = self.alloc_slot();
        if kid == NIL {
            return NIL; // kzalloc_obj failure
        }
        self.kobject_init(kid, &DYNAMIC_KOBJ_KTYPE);
        kid
    }

    /// ≙ `kobject_create_and_add()` (:789-806).
    pub fn kobject_create_and_add(&mut self, name: &[u8], parent: Kid) -> Kid {
        let kid = self.kobject_create();
        if kid == NIL {
            return NIL;
        }
        let retval = self.kobject_add(kid, parent, Some(name));
        if retval != 0 {
            self.evt(EV_CREATE_ADD_FAIL); // :800 pr_warn "%s: kobject_add error: %d"
            self.kobject_put(kid); // frees the dynamic slot via the ktype release
            return NIL;
        }
        kid
    }

    // ------------------------------------------------------------------
    // ksets
    // ------------------------------------------------------------------

    /// ≙ `kset_init()` (:812-818): kobject_init_internal on `k->kobj`,
    /// INIT_LIST_HEAD(k->list) and spin_lock_init (boot-order no-op,
    /// recorded).
    pub fn kset_init(&mut self, ksid: Kid) {
        if self.krec(ksid).is_none() {
            return;
        }
        let kobj = self.ksets[ksid as usize].kobj;
        let s = match self.slots.get_mut(kobj as usize) {
            Some(s) if s.used => s,
            _ => return,
        };
        s.refcount = 1;
        s.entry_next = HEAD;
        s.entry_prev = HEAD;
        s.state_in_sysfs = false;
        s.state_add_uevent_sent = false;
        s.state_remove_uevent_sent = false;
        s.state_initialized = true;
        self.ksets[ksid as usize].list_next = HEAD;
        self.ksets[ksid as usize].list_prev = HEAD;
    }

    /// Allocate a BARE kset record with NO kobject (≙ the
    /// `kset_init()`-only `cp->glue_dirs` member of
    /// `struct subsys_private`, class.c:207 — a list head + lock that
    /// class-directory kobjects join via `kobj->kset`, never itself
    /// registered). `kobject_get`/`kobject_put` of its NIL kobj are
    /// no-ops (the recorded micro-deviation of the F.8b design note:
    /// upstream glue-dir joins take no kset reference because the
    /// glue_dirs "kset" has no kobject to hold one).
    pub fn kset_alloc_bare(&mut self) -> Kid {
        let ksid = self.alloc_kset();
        if ksid != NIL {
            self.ksets[ksid as usize].kobj = NIL;
            self.ksets[ksid as usize].list_next = HEAD;
            self.ksets[ksid as usize].list_prev = HEAD;
        }
        ksid
    }

    /// ≙ `kset_create()` (:962-1000): kzalloc kset + kobject_set_name
    /// (on failure kfree the kset) + kobj.parent + ktype = kset_ktype
    /// + kobj.kset = NULL ("belong to no kset itself", :984-988).
    pub fn kset_create(&mut self, name: &[u8], parent_kobj: Kid) -> Kid {
        self.kset_create_with(name, parent_kobj, Some(&KSET_KTYPE), NIL)
    }

    /// ≙ the MANUAL subsys shape (bus_register bus.c:969-978 /
    /// class_register class.c:212-215): the kset's kobject gets a
    /// CUSTOM ktype and KSET MEMBERSHIP (bus_kset/class_kset) before
    /// kset_register, instead of kset_create's fixed kset_ktype with
    /// no kset. `parent_kset` = the kset slot this kset's kobject
    /// joins (the kobj_kset_join membership + kset_get ref land in
    /// kset_register's add_internal leg).
    pub fn kset_create_with(
        &mut self,
        name: &[u8],
        parent_kobj: Kid,
        ktype: Option<&'static KobjType>,
        parent_kset: Kid,
    ) -> Kid {
        let ksid = self.alloc_kset();
        if ksid == NIL {
            return NIL;
        }
        let kid = self.alloc_slot();
        if kid == NIL {
            self.free_kset(ksid);
            return NIL;
        }
        self.ksets[ksid as usize].kobj = kid;
        let retval = self.kobject_set_name(kid, Some(name));
        if retval != 0 {
            self.free_slot(kid); // kfree(kset) covers both (C composes them)
            self.free_kset(ksid);
            return NIL;
        }
        self.slots[kid as usize].parent = parent_kobj;
        self.slots[kid as usize].ktype = ktype;
        self.slots[kid as usize].kset = parent_kset;
        ksid
    }

    /// ≙ `kset_register()` (:861-888). The kset's own KOBJ_ADD uevent
    /// runs at :882 (its result is discarded upstream — a kset's
    /// kobject belongs to no kset, so the real function returns
    /// -EINVAL there unless an ancestor chain reaches one).
    pub fn kset_register(&mut self, ksid: Kid) -> i32 {
        if self.krec(ksid).is_none() {
            return EINVAL; // the !k leg (:865-867)
        }
        let kobj = self.ksets[ksid as usize].kobj;
        let has_ktype = self.slot(kobj).is_some_and(|s| s.ktype.is_some());
        if !has_ktype {
            self.evt(EV_KSET_NO_KTYPE); // :869-872 pr_err "must have a ktype"
            return EINVAL;
        }
        self.kset_init(ksid);
        let err = self.kobject_add_internal(kobj);
        if err != 0 {
            // :877-881 kfree_const(name) + name = NULL
            let s = &mut self.slots[kobj as usize];
            s.name = [0; NAME_MAX];
            s.name_len = 0;
            return err;
        }
        let _ = self.kobject_uevent(kobj, KobjAction::Add);
        0
    }

    /// ≙ `kset_create_and_add()` (:1005-1025).
    pub fn kset_create_and_add(&mut self, name: &[u8], parent_kobj: Kid) -> Kid {
        let ksid = self.kset_create(name, parent_kobj);
        if ksid == NIL {
            return NIL;
        }
        let error = self.kset_register(ksid);
        if error != 0 {
            return NIL; // upstream returns NULL (the kobject_put contract of the caller era)
        }
        ksid
    }

    /// ≙ `kset_unregister()` (:890-900).
    pub fn kset_unregister(&mut self, ksid: Kid) {
        if self.krec(ksid).is_none() {
            return; // the !k leg
        }
        let kobj = self.ksets[ksid as usize].kobj;
        self.kobject_del(kobj);
        self.kobject_put(kobj);
    }

    /// ≙ `kset_find_obj()` (:908-930): list walk (insertion order),
    /// name match -> `kobject_get_unless_zero`.
    pub fn kset_find_obj(&mut self, ksid: Kid, name: &[u8]) -> Kid {
        if self.krec(ksid).is_none() {
            return NIL;
        }
        let mut cur = self.ksets[ksid as usize].list_next;
        while cur != HEAD {
            let next = self.slots[cur as usize].entry_next;
            if self.slots[cur as usize].name_len > 0
                && Self::evt_str_eq(
                    &self.slots[cur as usize].name[..self.slots[cur as usize].name_len as usize],
                    name,
                )
            {
                return self.kobject_get_unless_zero(cur);
            }
            cur = next;
        }
        NIL
    }

    /// ≙ `kset_release()` (:927-934): the kset's ktype release —
    /// `kfree(kset)` (the kobject slot is part of "the kset").
    pub fn kset_release(table: &mut KobjectTable, kid: Kid) {
        let mut ksid = NIL;
        for (i, k) in table.ksets.iter().enumerate() {
            if k.used && k.kobj == kid {
                ksid = i as Kid;
                break;
            }
        }
        table.free_slot(kid);
        if ksid != NIL {
            table.free_kset(ksid);
        }
    }

    // ------------------------------------------------------------------
    // paths + uevent state legs
    // ------------------------------------------------------------------

    /// ≙ `get_kobj_path_length()` (:107-122): 1 (the NUL) + 1 per
    /// level; 0 when any ancestor has no name.
    fn get_kobj_path_length(&self, kid: Kid) -> usize {
        let mut length = 1;
        let mut cur = kid;
        loop {
            let s = match self.slot(cur) {
                Some(s) => s,
                None => return 0,
            };
            if s.name_len == 0 {
                return 0; // kobject_name == NULL
            }
            length += s.name_len as usize + 1;
            if s.parent == NIL {
                break;
            }
            cur = s.parent;
        }
        length
    }

    /// ≙ `fill_kobj_path()` (:124-146) into a zeroed `buf[..length]`;
    /// returns 0 / -EINVAL exactly like C.
    fn fill_kobj_path(&self, kid: Kid, path: &mut [u8], length: usize) -> i32 {
        let mut length = length as i32 - 1; // skip the NUL
        let mut cur = kid;
        loop {
            let s = match self.slot(cur) {
                Some(s) => s,
                None => return EINVAL,
            };
            let cur_len = s.name_len as i32;
            length -= cur_len;
            if length <= 0 {
                return EINVAL;
            }
            path[length as usize..(length + cur_len) as usize]
                .copy_from_slice(&s.name[..s.name_len as usize]);
            length -= 1;
            path[length as usize] = b'/';
            if s.parent == NIL {
                break;
            }
            cur = s.parent;
        }
        0
    }

    /// ≙ `kobject_get_path()` (:156-172): compute the length, allocate
    /// (the caller's `buf` is the recorded allocation stand-in —
    /// capacity overflow takes the kzalloc-NULL leg), fill, and RETRY
    /// on the fill race exactly like C. Returns the path length
    /// WITHOUT the NUL (`buf` holds a C string).
    pub fn kobject_get_path(&self, kid: Kid, buf: &mut [u8; PATH_BUF]) -> Option<usize> {
        loop {
            // "retry:"
            let len = self.get_kobj_path_length(kid);
            if len == 0 {
                return None;
            }
            if len > PATH_BUF {
                return None; // kzalloc(len) failure analogue (recorded capacity)
            }
            for b in buf[..len].iter_mut() {
                *b = 0;
            }
            if self.fill_kobj_path(kid, &mut buf[..len], len) != 0 {
                continue; // kfree(path); goto retry
            }
            return Some(len - 1);
        }
    }

    /// The kobject_uevent_env STATE subset (kobject_uevent.c): the
    /// `state_remove_uevent_sent` entry leg (:491-494), the kset walk
    /// (:500-502), the no-kset `-EINVAL` (:504-510), the
    /// `uevent_suppress` drop (:515-520), the filter drop (:522-529)
    /// and the `state_add_uevent_sent` KOBJ_ADD switch leg (:585-594).
    /// The env construction and the netlink broadcast are RECORDED
    /// ABSENT (no net core until F.12 — upstream uevents with no
    /// listener are silent drops, so the flag legs are exactly what
    /// this boot observes).
    pub fn kobject_uevent(&mut self, kid: Kid, action: KobjAction) -> i32 {
        if self.slot(kid).is_none() {
            return EINVAL;
        }
        if action == KobjAction::Remove {
            // :493-494 mark "remove" event done regardless of result
            self.slots[kid as usize].state_remove_uevent_sent = true;
        }
        // :500-502 search the kset we belong to
        let mut top = kid;
        loop {
            if self.slots[top as usize].kset != NIL {
                break;
            }
            let p = self.slots[top as usize].parent;
            if p == NIL {
                // :504-510 attempted to send uevent without kset
                return EINVAL;
            }
            top = p;
        }
        if self.slots[kid as usize].uevent_suppress {
            return 0; // :515-520 uevent_suppress caused the event to drop
        }
        let ksid = self.slots[top as usize].kset;
        if let Some(f) = self.ksets[ksid as usize].filter {
            if !f(self, kid) {
                return 0; // :522-529 filter caused the event to drop
            }
        }
        // :531-598 the subsystem/env legs and the switch (:585;
        // BIND/UNBIND zap_modalias_env :598; the KOBJ_ADD flag at :594 is
        // the only state this era observes.
        match action {
            KobjAction::Add => {
                self.slots[kid as usize].state_add_uevent_sent = true; // :594
            }
            KobjAction::Bind | KobjAction::Unbind => {
                // zap_modalias_env — env-only, recorded absent.
            }
            _ => {}
        }
        // kobject_event_send / netlink broadcast: RECORDED ABSENT.
        0
    }

    /// ≙ `uevent_suppress` setter (`kobject_uevent.h`'s inline; F.8b
    /// device creation consumes it).
    pub fn kobject_uevent_suppress(&mut self, kid: Kid, suppress: bool) {
        if let Some(s) = self.slots.get_mut(kid as usize) {
            if s.used {
                s.uevent_suppress = suppress;
            }
        }
    }
}

/// ≙ `dynamic_kobj_release()` (:742-746): `kfree(kobj)` -> free_slot.
pub fn dynamic_kobj_release(table: &mut KobjectTable, kid: Kid) {
    table.free_slot(kid);
}

/// ≙ `dynamic_kobj_ktype` (:748-751; `sysfs_ops` recorded absent).
pub static DYNAMIC_KOBJ_KTYPE: KobjType = KobjType {
    name: "dynamic_kobj_ktype",
    release: Some(dynamic_kobj_release),
};

/// ≙ `kset_ktype` (:941-945; `sysfs_ops`/`get_ownership` recorded
/// absent).
pub static KSET_KTYPE: KobjType = KobjType {
    name: "kset_ktype",
    release: Some(KobjectTable::kset_release),
};
