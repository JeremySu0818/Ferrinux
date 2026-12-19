// Ferrinux — drivers/base/core.c device lifecycle (pinned v7.3.9).
//
// ≙ device_initialize / device_add / device_del / device_register /
// device_unregister / put_device / get_device / get_device_parent /
// virtual_device_parent / cleanup_glue_dir / class_dir_create_and_add
// / __root_device_register. Legs without state in this window
// (device PM, devres, devtmpfs/MAJOR(devt), fw_devlink/fwnode, NUMA,
// pinctrl, sysfs attribute files & links) are recorded absent per
// docs/design/f8-kobject-base-notes.md §4; every label of the
// upstream error chain is ported, including the fall-through that
// frees `dev->p` (core.c:3837-3846) on ANY device_add failure.

use crate::bus::{bus_add_device, bus_probe_device, bus_remove_device};
use crate::dd::device_release_driver_internal;
use crate::model::*;
use kobject::{Kid, KobjectTable, NIL};

/// The construction parameters of a device (≙ the caller-side
/// population of `struct device` fields before device_register:
/// init_name/dev_set_name, parent, bus, class, release).
pub struct DeviceInit<'a> {
    /// ≙ `dev_set_name()` / `init_name` (core.c:3667-3670). None
    /// keeps the device unnamed -> the -EINVAL name leg (:3677-3681,
    /// every bus_type here has dev_name == NULL).
    pub name: Option<&'a [u8]>,
    pub parent: Did,
    pub bus: Option<&'static BusType>,
    pub class: Option<&'static ClassType>,
    /// ≙ the surrounding `struct platform_device` (pdev->name).
    pub platform: Option<&'a [u8]>,
    /// ≙ `dev->release != NULL` (root_device_release etc.).
    pub has_release: bool,
    /// ≙ `dev->id` (pre-set before device_add's "%s%u" naming
    /// leg, core.c:3678-3679).
    pub id: u32,
    /// ≙ `dev->kobj.parent = parent_of_root` PRE-SET before
    /// device_register (subsys_register, bus.c:1334). Survives
    /// device_add when get_device_parent returns NULL glue
    /// (`if (kobj)` core.c:3693-3694 does not clobber it).
    pub kobj_parent: kobject::Kid,
    /// ≙ `dev_assign_offline` / `dev_assign_offline_disabled`
    /// pre-set (register_cpu cpu.c:425-426, __add_memory_block
    /// memory.c:699).
    pub offline: bool,
    pub offline_disabled: bool,
}

impl DeviceModel {
    /// ≙ `device_initialize()` (core.c:3233-3254): kobj.kset =
    /// devices_kset, kobject_init(&dev->kobj, &device_ktype) (the
    /// device_pm_init/links/dma legs are PM/devres/device-link state
    /// — recorded absent).
    pub fn device_initialize(&mut self, tab: &mut KobjectTable, init: &DeviceInit) -> Did {
        let did = self.alloc_dev();
        if did == NONE {
            return NONE; // kzalloc failure (the caller legs)
        }
        let kid = tab.alloc_kobject();
        if kid == NIL {
            self.free_dev_slot(did);
            return NONE;
        }
        {
            let d = &mut self.devices[did as usize];
            d.kobj = kid;
            d.parent = init.parent;
            d.bus = init.bus;
            d.class = init.class;
            d.has_dev_release = init.has_release;
            d.id = init.id;
            d.offline = init.offline;
            d.offline_disabled = init.offline_disabled;
            if let Some(pn) = init.platform {
                d.platform = true;
                let n = pn.len().min(kobject::NAME_MAX);
                d.pname[..n].copy_from_slice(&pn[..n]);
                d.pname_len = n as u8;
            }
        }
        tab.kobject_init(kid, &DEVICE_KTYPE);
        tab.slots[kid as usize].kset = self.devices_kset; // :3234
        if init.kobj_parent != kobject::NIL {
            // ≙ subsys_register's `dev->kobj.parent = parent_of_root`
            // (bus.c:1334) before device_register.
            tab.slots[kid as usize].parent = init.kobj_parent;
        }
        if let Some(name) = init.name {
            // ≙ dev_set_name (core.c:3528-3545): the kobject name.
            let _ = tab.kobject_set_name(kid, Some(name));
        }
        did
    }

    /// ≙ `ACPI_COMPANION_SET(dev, adev)` (the set_primary_fwnode
    /// leg, drivers/base/property.c) restricted to the companion's
    /// first hardware id (see the `acpi_hid` note on `DeviceRec`).
    /// Called BETWEEN device_initialize and device_add, mirroring
    /// platform_device_register_full's `pdev->dev.fwnode =
    /// pdevinfo->fwnode` (platform.c) before platform_device_add —
    /// device_add's bus_probe_device autoprobe then sees the
    /// companion in the bus match.
    pub fn set_acpi_companion(&mut self, did: Did, hid: &[u8]) {
        let n = hid.len().min(kobject::NAME_MAX);
        let d = &mut self.devices[did as usize];
        d.acpi_hid[..n].copy_from_slice(&hid[..n]);
        d.acpi_hid_len = n as u8;
    }

    /// ≙ `device_register()` (core.c:3858-3862).
    pub fn device_register(&mut self, tab: &mut KobjectTable, init: &DeviceInit) -> (Did, i32) {
        let did = self.device_initialize(tab, init);
        if did == NONE {
            return (NONE, ENOMEM);
        }
        let err = self.device_add(tab, did);
        (did, err)
    }

    /// ≙ `device_init_wakeup(dev, enable)` (pm_wakeup.h:234-243):
    /// the enable leg = `device_set_wakeup_capable(dev, true)`
    /// (`dev->power.can_wakeup`) + `device_wakeup_enable`
    /// (power/wakeup.c:325-345: the `!can_wakeup → -EINVAL` gate,
    /// then the `dev_name(dev)`-named wakeup_source registered and
    /// attached — the wakeup_source OBJECT's sysfs/debugfs/event
    /// legs are the recorded PM-era obligation, inventory 08); the
    /// disable leg = `device_wakeup_disable` (detach + unregister)
    /// + capable(false). First consumer: rtc_cmos wake_setup
    ///   ("RTC always wakes from S1/S2/S3", rtc-cmos.c:895-897).
    pub fn device_init_wakeup(&mut self, did: Did, enable: bool) -> i32 {
        if self.dev(did).is_none() {
            return EINVAL;
        }
        let d = &mut self.devices[did as usize];
        d.can_wakeup = enable; // device_set_wakeup_capable
        if enable {
            if d.wakeup_ws {
                return -17; // -EEXIST (device_wakeup_attach :308-311)
            }
            d.wakeup_ws = true; // wakeup_source_register + attach
        } else {
            d.wakeup_ws = false; // device_wakeup_disable
        }
        0
    }

    /// ≙ `device_add()` (core.c:3645-3850).
    pub fn device_add(&mut self, tab: &mut KobjectTable, did: Did) -> i32 {
        let mut error: i32;
        let kid = match self.dev(did) {
            Some(d) => d.kobj,
            None => return EINVAL, // `get_device(dev)` -> NULL -> done
        };
        self.get_device(tab, did); // :3654 dev = get_device(dev)
        if !self.devices[did as usize].p_live {
            self.devices[did as usize].p_live = true; // device_private_init :3658-3661
        }

        // :3677-3681: named? else the bus's SIMPLE DEVICE
        // ENUMERATION `dev_set_name(dev, "%s%u", bus->dev_name,
        // dev->id)`; else -EINVAL. The F.8c system subsystems
        // (memory/node/cpu/container) carry dev_name; platform/
        // faux/auxiliary devices always arrive pre-named.
        let named = tab.slot(kid).is_some_and(|s| s.name_len > 0);
        if !named {
            let dn = self.devices[did as usize]
                .bus
                .and_then(|t| t.dev_name)
                .map(|dn| (dn, self.devices[did as usize].id));
            match dn {
                Some((prefix, id)) => {
                    // Build "%s%u" (dev_set_name vsprintf leg).
                    let mut buf = [0u8; kobject::NAME_MAX];
                    let n = prefix.len().min(kobject::NAME_MAX - 8);
                    buf[..n].copy_from_slice(&prefix[..n]);
                    let mut v = id;
                    let mut digits = [0u8; 10];
                    let mut nd = 0usize;
                    loop {
                        digits[nd] = b'0' + (v % 10) as u8;
                        nd += 1;
                        v /= 10;
                        if v == 0 {
                            break;
                        }
                    }
                    for k in 0..nd {
                        buf[n + k] = digits[nd - 1 - k];
                    }
                    let total = n + nd;
                    if tab.kobject_set_name(kid, Some(&buf[..total])) != 0 {
                        error = ENOMEM; // name-capacity leg
                        self.name_error(did);
                        self.put_device(tab, did); // done:
                        return error;
                    }
                }
                None => {
                    error = EINVAL;
                    self.name_error(did);
                    self.put_device(tab, did); // done:
                    return error;
                }
            }
        }

        let parent = self.devices[did as usize].parent;
        if parent != NONE {
            self.get_device(tab, parent); // :3688 parent = get_device(dev->parent)
        }

        // :3689 get_device_parent(dev, parent)
        let (glue, gerr) = self.get_device_parent(tab, did, parent);
        if gerr != 0 {
            error = gerr;
            if parent != NONE {
                self.put_device(tab, parent);
            }
            self.name_error(did);
            self.put_device(tab, did);
            return error;
        }
        if glue != NIL {
            tab.slots[kid as usize].parent = glue; // :3694 dev->kobj.parent = kobj
        }

        // :3703 kobject_add(&dev->kobj, dev->kobj.parent, NULL)
        let p = tab.slots[kid as usize].parent;
        error = tab.kobject_add(kid, p, None);
        if error != 0 {
            // Error: (glue_dir = kobj per :3705-3707)
            self.cleanup_glue_dir(tab, did, glue);
            if parent != NONE {
                self.put_device(tab, parent);
            }
            self.name_error(did);
            self.put_device(tab, did);
            return error;
        }

        // device_platform_notify, uevent file, class symlinks, attrs
        // — recorded absent legs (sysfs/OF).
        error = bus_add_device(self, tab, did); // :3726
        if error != 0 {
            // BusError/AttrsError/SymlinkError legs (absent sysfs
            // removals) then attrError (:3825-3830):
            let _ = tab.kobject_uevent(kid, kobject::KobjAction::Remove);
            let glue = tab.slots[kid as usize].parent; // get_glue_dir
            tab.kobject_del(kid);
            self.cleanup_glue_dir(tab, did, glue);
            if parent != NONE {
                self.put_device(tab, parent);
            }
            self.name_error(did);
            self.put_device(tab, did);
            return error;
        }
        // dpm_sysfs_add / device_pm_add / MAJOR(devt) legs absent.
        // bus_notify absent (notifiers).

        let _ = tab.kobject_uevent(kid, kobject::KobjAction::Add); // :3744

        // :3774-3776 device_lock; dev_set_ready_to_probe(dev); unlock
        self.devices[did as usize].ready_to_probe = true;

        bus_probe_device(self, tab, did); // :3778

        // :3788-3790 if (parent) klist_add_tail(knode_parent, ...)
        // (klist_children_get -> get_device(child))
        if parent != NONE {
            self.get_device(tab, did);
            self.children_klist_add(parent, did);
        }

        // :3792-3802 class klist (klist_class_dev_get -> get_device)
        if let Some(cid) = self.class_to_subsys(tab, self.devices[did as usize].class) {
            self.get_device(tab, did);
            self.class_klist_add_dev(cid, did);
            // interfaces legs absent (no class_interface registers in
            // this window).
        }

        error = 0;
        self.put_device(tab, did); // :3804 done: put_device(dev)
        error
    }

    /// The `name_error:` tail (core.c:3844-3846): kfree(dev->p);
    /// dev->p = NULL — reached by EVERY device_add failure leg
    /// (fall-through).
    fn name_error(&mut self, did: Did) {
        self.devices[did as usize].p_live = false;
    }

    /// ≙ `get_device_parent()` (core.c:3316-3379). Returns
    /// (glue kobject, err); NIL glue with err 0 ≙ NULL (the
    /// kobject_add kset fallback then parents the device on
    /// devices_kset — how plain no-class devices like platform_bus
    /// land directly under /sys/devices).
    fn get_device_parent(&mut self, tab: &mut KobjectTable, did: Did, parent: Did) -> (Kid, i32) {
        let class = self.devices[did as usize].class;
        if let Some(cid) = self.class_to_subsys(tab, class) {
            // class branch
            let parent_kobj: Kid = if parent == NONE {
                self.virtual_device_parent(tab) // :3330
            } else if self.devices[parent as usize].used
                && self.devices[parent as usize].class.is_some()
            {
                // :3332-3335 parent has a class (no ns_type on any
                // class in this window) -> live directly in it.
                return (self.devices[parent as usize].kobj, 0);
            } else {
                self.devices[parent as usize].kobj
            };
            // :3343-3354 find our class-directory at the parent
            let glue_ks = self.classes[cid as usize].glue_ksid;
            let mut cur = tab.ksets[glue_ks as usize].list_next;
            while cur != kobject::HEAD {
                if tab.slots[cur as usize].used && tab.slots[cur as usize].parent == parent_kobj {
                    return (tab.kobject_get(cur), 0);
                }
                cur = tab.slots[cur as usize].entry_next;
            }
            // :3357-3361 or create a new class-directory
            let k = self.class_dir_create_and_add(tab, cid, parent_kobj);
            match k {
                Ok(kid) => (kid, 0),
                Err(e) => (NIL, e),
            }
        } else {
            // :3364-3374 "subsystems can specify a default root
            // directory for their devices": a parentless device on
            // a bus WITH a dev_root (populated by subsys_register
            // for the F.8c system subsystems; bus_register_dev_root
            // is the PCI-era leg, still absent) lives under the
            // ROOT DEVICE KOBJ. bus_get_dev_root = get_device
            // (sp->dev_root) then the caller's put_device — net
            // zero; the hierarchy ref is taken later by
            // kobject_add's kobject_get(parent).
            if parent == NONE {
                if let Some(ty) = self.devices[did as usize].bus {
                    if let Some(bid) = self.bus_to_subsys_ty(tab, ty) {
                        let root = self.buses[bid as usize].dev_root;
                        if root != NONE {
                            let rk = self.devices[root as usize].kobj;
                            self.get_device(tab, root); // get_device(sp->dev_root)
                            self.put_device(tab, root); // the caller's put
                            return (rk, 0); // kobj = &dev_root->kobj
                        }
                    }
                }
            }
            if parent != NONE {
                return (self.devices[parent as usize].kobj, 0); // :3376-3377 borrow
            }
            (NIL, 0) // :3378 return NULL
        }
    }

    /// ≙ `virtual_device_parent()` (core.c:3256-3264): the static
    /// "virtual" kobject under devices_kset, created on first use.
    fn virtual_device_parent(&mut self, tab: &mut KobjectTable) -> Kid {
        if self.virtual_kobj == NIL {
            self.virtual_kobj = tab.kobject_create_and_add(b"virtual", self.devices_kobj);
        }
        self.virtual_kobj
    }

    /// ≙ `class_dir_create_and_add()` (core.c:3291-3313): a
    /// class_dir_ktype kobject in the class's glue_dirs list named
    /// after the class. The uevent legs: a class dir's KOBJ_ADD
    /// happens inside kobject_add — none exists (kobject_add never
    /// sends uevents upstream), matching "do not emit an uevent for
    /// this simple glue directory" (core.c:3359-3360).
    fn class_dir_create_and_add(
        &mut self,
        tab: &mut KobjectTable,
        cid: Cid,
        parent_kobj: Kid,
    ) -> Result<Kid, i32> {
        let kid = tab.alloc_kobject();
        if kid == NIL {
            return Err(ENOMEM);
        }
        let glue_ks = self.classes[cid as usize].glue_ksid;
        tab.kobject_init(kid, &CLASS_DIR_KTYPE);
        tab.slots[kid as usize].kset = glue_ks;
        let name_len = self.classes[cid as usize].name_len as usize;
        let cname: &[u8] = &self.classes[cid as usize].name[..name_len];
        let retval = tab.kobject_add(kid, parent_kobj, Some(cname));
        if retval < 0 {
            tab.kobject_put(kid); // frees via class_dir_release
            return Err(retval);
        }
        Ok(kid)
    }

    /// ≙ `live_in_glue_dir()` + `cleanup_glue_dir()` (core.c:3480-
    /// 3490): `ref = kref_read; if (!kobject_has_children(glue_dir)
    /// && !--ref) kobject_del; kobject_put`. kobject_has_children
    /// (core.c:3414-3421) reads `kobj->sd->dir.subdirs` — sd is
    /// constantly NULL in this model (§4), so it is always false —
    /// the faithful reading of our kernfs-absent state.
    fn cleanup_glue_dir(&mut self, tab: &mut KobjectTable, did: Did, glue: Kid) {
        if glue == NIL {
            return; // :3439
        }
        let class = self.devices[did as usize].class;
        let cid = match self.class_to_subsys(tab, class) {
            Some(c) => c,
            None => return, // !live_in_glue_dir
        };
        let glue_ks = self.classes[cid as usize].glue_ksid;
        if tab.slot(glue).is_none_or(|s| s.kset != glue_ks) {
            return; // !live_in_glue_dir
        }
        let refc = tab.refcount(glue);
        if refc >= 1 && refc - 1 == 0 {
            tab.kobject_del(glue);
        }
        tab.kobject_put(glue);
    }

    /// ≙ `kill_device()` (core.c:3900-3912, called from device_del
    /// under device_lock) + `device_del()` (core.c:3921-3996).
    pub fn device_del(&mut self, tab: &mut KobjectTable, did: Did) {
        let kid = match self.dev(did) {
            Some(d) => d.kobj,
            None => return,
        };
        self.devices[did as usize].dead = true; // kill_device
                                                // fwnode detach / bus_notify(DEL) / dpm_sysfs_remove absent.

        let parent = self.devices[did as usize].parent;
        if parent != NONE && self.kn_attached_par(did) {
            self.children_klist_del(parent, did);
            self.put_device(tab, did); // klist_children_put
        }
        // MAJOR(devt) legs absent.

        if let Some(cid) = self.class_to_subsys(tab, self.devices[did as usize].class) {
            // device_remove_class_symlinks absent (sysfs);
            // interfaces absent.
            if self.kn_attached_cls(did) {
                self.class_klist_del_dev(cid, did);
                self.put_device(tab, did); // klist_class_dev_put
            }
        }
        // device_remove_file(uevent)/device_remove_attrs absent.
        // device_pm_remove / driver_deferred_probe_del /
        // device_platform_notify_remove / device_links_purge /
        // devres_release_all / bus_notify(REMOVED) absent.
        bus_remove_device(self, tab, did); // :3969 (free fn in bus.rs)

        let _ = tab.kobject_uevent(kid, kobject::KobjAction::Remove); // :3990
        let glue = tab.slots[kid as usize].parent; // :3991 get_glue_dir
        tab.kobject_del(kid); // :3992
        self.cleanup_glue_dir(tab, did, glue); // :3993
        if parent != NONE {
            self.put_device(tab, parent); // :3995
        }
    }

    /// ≙ `device_unregister()` (core.c:4004-4008).
    pub fn device_unregister(&mut self, tab: &mut KobjectTable, did: Did) {
        self.device_del(tab, did);
        self.put_device(tab, did);
    }

    fn kn_attached_par(&self, did: Did) -> bool {
        self.devices[did as usize].kn_par_att
    }

    fn kn_attached_cls(&self, did: Did) -> bool {
        self.devices[did as usize].kn_cls_att
    }

    /// ≙ `__root_device_register()` (core.c:4366-4403):
    /// kzalloc(root_device) + dev_set_name + dev->release =
    /// root_device_release + device_register (the module link leg is
    /// sysfs/module era — recorded absent).
    pub fn root_device_register(&mut self, tab: &mut KobjectTable, name: &[u8]) -> (Did, i32) {
        let init = DeviceInit {
            name: Some(name),
            parent: NONE,
            bus: None,
            class: None,
            platform: None,
            has_release: true,
            id: 0,
            kobj_parent: kobject::NIL,
            offline: false,
            offline_disabled: false,
        };
        let (did, err) = self.device_register(tab, &init);
        if err != 0 {
            // :4386-4389: put_device(&root->dev); return ERR_PTR —
            // the caller only ever sees an error pointer (never a
            // live-but-unadded Did), so the put here balances the
            // initialize reference.
            self.put_device(tab, did);
            return (NONE, err);
        }
        (did, 0)
    }

    /// ≙ `root_device_unregister()` (core.c:4412-4416):
    /// device_unregister.
    pub fn root_device_unregister(&mut self, tab: &mut KobjectTable, did: Did) {
        self.device_unregister(tab, did);
    }

    /// ≙ `device_release_driver()` (dd.c:1417-1423) — the
    /// bus_remove_device caller (any driver).
    pub fn device_release_driver(&mut self, tab: &mut KobjectTable, did: Did) {
        device_release_driver_internal(self, tab, did, NONE);
    }
}
