// Ferrinux — drivers/base subsys_register (pinned v7.3.9).
//
// ≙ subsys_register (bus.c:1310-1359) + subsys_system_register
// (bus.c:1380-1385). The root devices of the /sys/devices/system
// subsystems (memory/node/cpu/container, F.8c) are plain devices
// NAMED after the bus, PRE-PARENTED on the parent_of_root kobject:
// device_add's `if (kobj) dev->kobj.parent = kobj` (core.c:3694)
// does NOT clobber the pre-set parent when get_device_parent
// returns NULL glue (class-less, parentless device) — the mechanics
// derived in docs/design/f8c-system-buses-notes.md §2.

use crate::bus::bus_unregister;
use crate::devcore::DeviceInit;
use crate::model::*;
use kobject::KobjectTable;

/// ≙ `subsys_register(subsys, groups, &system_kset->kobj)` via
/// `subsys_system_register()` (bus.c:1380-1385). `groups` are the
/// sysfs-record absences (design f8 §4) — the root device carries
/// no modeled attributes. Returns (root Did, err); Did NONE on
/// failure. EVERY failure leg falls through to bus_unregister
/// (err_dev_reg/err_name/err_dev/err_sp, bus.c:1344-1358).
pub fn subsys_system_register(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    ty: &'static BusType,
    parent_kobj: kobject::Kid,
) -> (Did, i32) {
    // bus.c:1320 — subsys_register calls bus_register itself.
    let err = crate::bus::bus_register(model, tab, ty);
    if err < 0 {
        return (NONE, err); // bus.c:1320-1322 straight return
    }
    // bus.c:1324 bus_to_subsys. The !sp -EINVAL leg is the recorded
    // unmodeled-lookup deviation (a just-registered bus always
    // resolves in the slot model).
    let bid = match model.bus_to_subsys_ty(tab, ty) {
        Some(b) => b,
        None => {
            bus_unregister(model, tab, ty); // err_sp
            return (NONE, EINVAL);
        }
    };
    // kzalloc(struct device) + dev_set_name("%s", subsys->name) +
    // dev->kobj.parent = parent_of_root + release =
    // system_root_device_release (kfree) + device_register.
    let (did, e) = model.device_register(
        tab,
        &DeviceInit {
            name: Some(ty.name),
            parent: NONE,
            bus: None, // the root device is NOT a member of its own bus
            class: None,
            platform: None,
            has_release: true, // system_root_device_release (bus.c:1307-1310)
            id: 0,
            kobj_parent: parent_kobj,
            offline: false,
            offline_disabled: false,
        },
    );
    if e != 0 {
        // err_dev_reg: put_device is device_register's internal
        // failure contract; then bus_unregister.
        bus_unregister(model, tab, ty);
        return (NONE, e);
    }
    model.buses[bid as usize].dev_root = did; // sp->dev_root = dev (bus.c:1341)
    (did, 0)
}
