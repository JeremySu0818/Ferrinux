// Ferrinux — drivers/base/driver.c driver registry (pinned v7.3.9).
//
// ≙ driver_register (driver.c:150-189) / driver_unregister
// (driver.c:196-211). driver_create_file/remove_file/add_groups and
// deferred_probe_extend_timeout are recorded absent legs.

use crate::bus::{bus_add_driver, bus_remove_driver};
use crate::model::*;
use kobject::{KobjAction, KobjectTable};

/// ≙ `driver_register()`. Returns (Vid, err); Vid NONE on failure.
pub fn driver_register(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    ty: &'static DriverType,
) -> (Vid, i32) {
    // :155-159 bus_is_registered gate.
    if !model.bus_is_registered(ty.bus) {
        // pr_err "Driver '%s' was unable to register with bus_type
        // '%s' because the bus was not initialized."
        model.record_print(PRINT_DRIVER_NO_BUS, ty.name, ty.bus.name, 0);
        return (NONE, EINVAL);
    }
    // :161-166 needs-updating pr_warn (bus->shutdown leg absent —
    // no shutdown fn in this model).
    if (ty.bus.probe.is_some() && ty.dd_probe.is_some())
        || (ty.bus.remove.is_some() && ty.dd_remove.is_some())
    {
        model.record_print(PRINT_DRIVER_UPDATE, ty.name, b"", 0);
    }
    // :168-173 driver_find(drv->name, drv->bus) duplicate gate.
    let bid = match model.bus_to_subsys_ty(tab, ty.bus) {
        Some(b) => b,
        None => return (NONE, EINVAL),
    };
    if model.driver_find(tab, ty.name, bid).is_some() {
        // pr_err "Error: Driver '%s' is already registered,
        // aborting..."
        model.record_print(PRINT_DRIVER_DUP, ty.name, b"", 0);
        return (NONE, EBUSY);
    }
    let vid = model.alloc_drv();
    if vid == NONE {
        return (NONE, ENOMEM);
    }
    model.drivers[vid as usize].ty = Some(ty);
    let ret = bus_add_driver(model, tab, vid); // :176
    if ret != 0 {
        return (NONE, ret); // priv freed by the bus_add_driver rollback
    }
    // :180 driver_add_groups(drv, drv->groups) — sysfs, absent.
    let kid = model.drivers[vid as usize].kobj;
    let _ = tab.kobject_uevent(kid, KobjAction::Add); // :184 — the walk
                                                      // finds the driver's kset = the bus drivers_kset (plain
                                                      // KSET_KTYPE kset, NO uevent filter) -> the ADD state flag lands.
                                                      // :185 deferred_probe_extend_timeout — absent (timer/probe era).
    (vid, 0)
}

/// ≙ `driver_unregister()` (driver.c:196-211):
/// driver_remove_groups (absent) + bus_remove_driver + sysfs put.
pub fn driver_unregister(model: &mut DeviceModel, tab: &mut KobjectTable, vid: Vid) {
    if model.drv(vid).is_none() {
        return;
    }
    bus_remove_driver(model, tab, vid);
}
