// Ferrinux — drivers/base/faux.c (pinned v7.3.9).
//
// ≙ faux_bus_init (faux.c:236-262): root_device_register("faux") +
// bus_register(&faux_bus_type) + driver_register(&faux_driver).
// faux_device_create/destroy (the ONLY producers of faux-bus
// devices) build the faux_object/faux_device_ops machinery — the
// consumers of faux_bus_type's probe/remove live there (recorded
// obligation; those legs carry explicit out-of-model detection
// below rather than a fake success).

use crate::drv::driver_register;
use crate::model::*;
use kobject::KobjectTable;

/// ≙ `static const struct bus_type faux_bus_type` (faux.c:76-81).
pub static FAUX_BUS_TYPE: BusType = BusType {
    name: b"faux",
    dev_name: None, // verified (faux.c:76-81)
    match_fn: Some(faux_match),
    probe: Some(faux_bus_probe),
    remove: Some(faux_bus_remove),
    driver_override: false,
};

/// ≙ `static struct device_driver faux_driver` (faux.c:83-88):
/// no .probe (the bus's .probe serves), PROBE_FORCE_SYNCHRONOUS
/// (consistent with driver_allows_async_probing == false),
/// suppress_bind_attrs (sysfs bind-attr gate).
pub static FAUX_DRIVER: DriverType = DriverType {
    name: b"faux_driver",
    bus: &FAUX_BUS_TYPE,
    dd_probe: None,
    dd_remove: None,
    probe: None,
    remove: None,
    ids: &[],
    acpi_ids: None,
    suppress_bind_attrs: true,
};

/// ≙ `faux_match()` (faux.c:34-38): "Match always succeeds, we only
/// have one driver".
fn faux_match(_model: &DeviceModel, _did: Did, _vid: Vid) -> i32 {
    1
}

/// ≙ `faux_probe()` (faux.c:40-...): runs faux_ops->init on the
/// faux_object. The ONLY devices on this bus come from
/// faux_device_create (faux.c:100+), not implemented until its
/// first in-tree consumer unit — explicit out-of-model detection
/// (never a false success):
fn faux_bus_probe(_model: &mut DeviceModel, _tab: &mut KobjectTable, _did: Did) -> i32 {
    panic!(
        "faux_probe entered before faux_device_create (the faux object machinery) is implemented"
    )
}

/// ≙ `faux_remove()` (faux.c): faux_ops->exit companion — same
/// explicit detection.
fn faux_bus_remove(_model: &mut DeviceModel, _tab: &mut KobjectTable, _did: Did) {
    panic!(
        "faux_remove entered before faux_device_create (the faux object machinery) is implemented"
    )
}

/// ≙ `faux_bus_init()` (faux.c:236-262).
pub fn faux_bus_init(model: &mut DeviceModel, tab: &mut KobjectTable) -> i32 {
    let (root, err) = model.root_device_register(tab, b"faux"); // :240
    if root == NONE {
        return err; // PTR_ERR leg
    }
    let ret = crate::bus::bus_register(model, tab, &FAUX_BUS_TYPE); // :243
    if ret != 0 {
        model.root_device_unregister(tab, root); // err_deregister_root
        return ret;
    }
    let (_vid, ret) = driver_register(model, tab, &FAUX_DRIVER); // :247
    if ret != 0 {
        crate::bus::bus_unregister(model, tab, &FAUX_BUS_TYPE); // err_deregister_bus
        model.root_device_unregister(tab, root);
        return ret;
    }
    model.faux_bus_root = root; // :251 faux_bus_root = root
    0
}
