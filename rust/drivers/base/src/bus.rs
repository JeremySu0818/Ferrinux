// Ferrinux — drivers/base/bus.c bus registry (pinned v7.3.9).
//
// ≙ bus_register / bus_unregister / bus_to_subsys (model side) /
// bus_add_device / bus_remove_device / bus_add_driver /
// bus_remove_driver / bus_probe_device / bus_for_each_dev /
// bus_for_each_drv. The uevent_attr / probe / autoprobe / bind
// sysfs files, bus notifier chains and subsys_interface lists are
// recorded absent legs; drivers_autoprobe and the persistent
// bus-subsys references are real state.

use crate::dd::{device_initial_probe, driver_attach};
use crate::model::*;
use kobject::{KobjectTable, NIL};

/// ≙ `bus_register()` (bus.c:955-1027).
pub fn bus_register(model: &mut DeviceModel, tab: &mut KobjectTable, ty: &'static BusType) -> i32 {
    let bid = model.alloc_bus();
    if bid == NONE {
        return ENOMEM; // kzalloc_obj(priv)
    }
    // priv->bus = bus; bus_kobj->kset = bus_kset; ktype = bus_ktype;
    // drivers_autoprobe = 1 (:978).
    let ksid = tab.kset_create_with(ty.name, NIL, Some(&BUS_KTYPE), model.bus_kset);
    if ksid == NIL {
        model.free_bus_slot(bid);
        return ENOMEM; // kobject_set_name / slot legs
    }
    {
        let b = &mut model.buses[bid as usize];
        b.ksid = ksid;
        b.kobj = tab.ksets[ksid as usize].kobj;
        let n = ty.name.len().min(kobject::NAME_MAX);
        b.name[..n].copy_from_slice(&ty.name[..n]);
        b.name_len = n as u8;
        b.ty = Some(ty);
        b.autoprobe = true;
    }
    let mut retval = tab.kset_register(ksid); // :981 (its own KOBJ_ADD
                                              // passes bus_uevent_filter — the bus subsys IS bus_ktype — so the
                                              // ADD state flag lands, kobject_uevent.c:594.)
    if retval != 0 {
        let ko = tab.ksets[ksid as usize].kobj;
        tab.free_kset_rec(ksid);
        tab.free_slot(ko);
        model.free_bus_slot(bid);
        return retval; // out: kfree(priv)
    }
    // bus_create_file(bus_attr_uevent) — sysfs leg absent (:985).
    model.buses[bid as usize].dev_ksid =
        tab.kset_create_and_add(b"devices", model.buses[bid as usize].kobj);
    if model.buses[bid as usize].dev_ksid == NIL {
        retval = ENOMEM; // :991-994 bus_devices_fail (bus_remove_files/
                         // remove_probe_files absent). The rollback kset_unregister's
                         // final put drives bus_release_bridge, which frees the
                         // BusRec, the subsys kset record and the kobject slot —
                         // ≙ kfree(priv) including the embedded kset/kobject.
        tab.kset_unregister(ksid);
        return retval;
    }
    model.buses[bid as usize].drv_ksid =
        tab.kset_create_and_add(b"drivers", model.buses[bid as usize].kobj);
    if model.buses[bid as usize].drv_ksid == NIL {
        retval = ENOMEM; // :997-1000 bus_drivers_fail
        tab.kset_unregister(model.buses[bid as usize].dev_ksid);
        tab.kset_unregister(ksid);
        return retval;
    }
    // klist_init klist_devices/klist_drivers: the intrusive heads
    // above are initialized empty by alloc_bus. add_probe_files
    // (probe/autoprobe sysfs files, :1015) — absent.
    0
}

/// ≙ `bus_unregister()` (bus.c:1042-1064). sp->dev_root is the
/// bus_register_dev_root (bus.c:1325-1352) PCI-era leg — never
/// populated by this window's buses (honest absence).
pub fn bus_unregister(model: &mut DeviceModel, tab: &mut KobjectTable, ty: &'static BusType) {
    let bid = match model.bus_to_subsys_ty(tab, ty) {
        Some(b) => b,
        None => return, // the !sp leg
    };
    let (ksid, dev_ksid, drv_ksid) = (
        model.buses[bid as usize].ksid,
        model.buses[bid as usize].dev_ksid,
        model.buses[bid as usize].drv_ksid,
    );
    // sysfs group/file removals absent.
    tab.kset_unregister(drv_ksid);
    tab.kset_unregister(dev_ksid);
    tab.kset_unregister(ksid); // final put -> bus_release_bridge frees the rec
}

/// ≙ `bus_add_device()` (bus.c:545-604). The persistent bus-subsys
/// reference (bus.c:570-576 comment "Reference in sp is now
/// incremented and will be dropped when the device is removed from
/// the bus") is a real kobject_get on the subsys kobject; the
/// klist_devices membership adds one device reference
/// (klist_devices_get).
pub fn bus_add_device(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) -> i32 {
    let ty = match model.dev(did).and_then(|d| d.bus) {
        Some(t) => t,
        None => return 0, // :550-556 "normal operation ... all went well"
    };
    let bid = match model.bus_to_subsys_ty(tab, ty) {
        Some(b) => b,
        None => {
            // :561-563 pr_err("%s: cannot add device '%s' to
            // unregistered bus '%s'")
            let name = tab.name(model.dev_kobj(did));
            let mut n = [0u8; 48];
            let l = name.len().min(48);
            n[..l].copy_from_slice(&name[..l]);
            model.record_print(PRINT_BUS_ADD_DEV, &n, ty.name, 0);
            return EINVAL;
        }
    };
    // device_add_groups / driver_override group / sysfs links —
    // absent legs.
    tab.kobject_get(model.buses[bid as usize].kobj); // persistent ref
    model.get_device(tab, did); // klist_devices_get
    model.bus_klist_add_dev(bid, did);
    0
}

/// ≙ `bus_remove_device()` (bus.c:654-699).
pub fn bus_remove_device(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) {
    let ty = match model.dev(did).and_then(|d| d.bus) {
        Some(t) => t,
        None => return, // bus_to_subsys(NULL) -> !sp -> return
    };
    let bid = match model.bus_to_subsys_ty(tab, ty) {
        Some(b) => b,
        None => return,
    };
    // interfaces / sysfs link / group removals absent.
    if model.devices[did as usize].kn_bus_att {
        model.bus_klist_del_dev(bid, did);
        model.put_device(tab, did); // klist_devices_put
    }
    model.device_release_driver(tab, did); // :688
                                           // :695-696 double subsys_put: the bus_to_subsys() transient
                                           // (unmodelled lookup) + the bus_add_device persistent ref — the
                                           // modelled net decrement is the persistent one:
    tab.kobject_put(model.buses[bid as usize].kobj);
}

/// ≙ `bus_add_driver()` (bus.c:746-830) with the priv kobject.
pub fn bus_add_driver(model: &mut DeviceModel, tab: &mut KobjectTable, vid: Vid) -> i32 {
    let ty = match model.drv(vid).and_then(|d| d.ty) {
        Some(t) => t,
        None => return EINVAL,
    };
    let bid = match model.bus_to_subsys_ty(tab, ty.bus) {
        Some(b) => b,
        None => return EINVAL, // :751-752 (!sp)
    };
    let kid = tab.alloc_kobject();
    if kid == NIL {
        return ENOMEM; // :767-771 out_put_bus (transient unmodelled)
    }
    {
        let v = &mut model.drivers[vid as usize];
        v.kobj = kid;
        v.bus = bid;
        let n = ty.name.len().min(kobject::NAME_MAX);
        v.name[..n].copy_from_slice(&ty.name[..n]);
        v.name_len = n as u8;
    }
    tab.slots[kid as usize].kset = model.buses[bid as usize].drv_ksid; // :776
    let error = tab.kobject_init_and_add(kid, &DRIVER_KTYPE, NIL, ty.name); // :777-779
    if error != 0 {
        tab.kobject_put(kid); // out_unregister: kobject_put (driver_release)
        model.free_drv_slot(vid);
        return error;
    }
    tab.kobject_get(model.buses[bid as usize].kobj); // persistent (bus.c:762-766)
    model.bus_klist_add_drv(bid, vid); // :782
    if model.buses[bid as usize].autoprobe {
        let error = driver_attach(model, tab, vid); // :784
        if error != 0 {
            crate::dd::driver_detach(model, tab, vid); // out_detach
            model.bus_klist_del_drv(bid, vid); // out_del_list
            tab.kobject_put(kid); // out_unregister
            model.free_drv_slot(vid);
            tab.kobject_put(model.buses[bid as usize].kobj); // out_put_bus net
            return error;
        }
    }
    // module_add_driver / driver_create_file(uevent) /
    // driver_add_groups / add_bind_files — recorded absent legs.
    0
}

/// ≙ `bus_remove_driver()` (bus.c:832-859).
pub fn bus_remove_driver(model: &mut DeviceModel, tab: &mut KobjectTable, vid: Vid) {
    let ty = match model.drv(vid).and_then(|d| d.ty) {
        Some(t) => t,
        None => return,
    };
    let kid = model.drv(vid).map(|d| d.kobj).unwrap_or(NIL);
    let bid = match model.bus_to_subsys_ty(tab, ty.bus) {
        Some(b) => b,
        None => return, // !sp
    };
    // bind files / groups / uevent attr removals absent.
    if model.drivers[vid as usize].kn_bus_att {
        model.bus_klist_del_drv(bid, vid); // klist_remove :846
    }
    crate::dd::driver_detach(model, tab, vid); // :847
                                               // module_remove_driver absent.
    tab.kobject_put(kid); // :848 -> driver_release (frees the rec)
    tab.kobject_put(model.buses[bid as usize].kobj); // persistent put
}

/// ≙ `bus_probe_device()`/`__bus_probe_device()` (bus.c:606-633):
/// bus_to_subsys; device_initial_probe; subsys_interface legs absent;
/// transient subsys_put unmodelled.
pub fn bus_probe_device(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) {
    let ty = match model.dev(did).and_then(|d| d.bus) {
        Some(t) => t,
        None => return, // !sp
    };
    let bid = match model.bus_to_subsys_ty(tab, ty) {
        Some(b) => b,
        None => return,
    };
    device_initial_probe(model, tab, bid, did);
}

/// ≙ `bus_for_each_dev()` (bus.c:369-390) — walk klist_devices in
/// insertion order; the first non-zero fn result aborts and is
/// returned.
pub fn bus_for_each_dev<F>(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    bus: Bid,
    mut f: F,
) -> i32
where
    F: FnMut(&mut DeviceModel, &mut KobjectTable, Did) -> i32,
{
    if model.bus(bus).is_none() {
        return EINVAL; // the !sp leg
    }
    let mut cur = model.buses[bus as usize].dev_head;
    let mut error = 0;
    while cur != NONE && error == 0 {
        let next = model.devices[cur as usize].kn_bus_next;
        error = f(model, tab, cur);
        cur = next;
    }
    error
}

/// ≙ `bus_for_each_drv()` (bus.c:486-508).
pub fn bus_for_each_drv<F>(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    bus: Bid,
    mut f: F,
) -> i32
where
    F: FnMut(&mut DeviceModel, &mut KobjectTable, Vid) -> i32,
{
    if model.bus(bus).is_none() {
        return EINVAL;
    }
    let mut cur = model.buses[bus as usize].drv_head;
    let mut error = 0;
    while cur != NONE && error == 0 {
        let next = model.drivers[cur as usize].kn_bus_next;
        error = f(model, tab, cur);
        cur = next;
    }
    error
}

// NOTE: a kset's own KOBJ_ADD (inside kset_register) is subject to
// its CONTAINER kset's filter — the per-bus "devices"/"drivers"
// ksets inside bus_kset are KSET_KTYPE and bus_uevent_filter drops
// them (no ADD flag); asserted by the F.8b host cells and the
// payload gate.
