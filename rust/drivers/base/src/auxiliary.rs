// Ferrinux — drivers/base/auxiliary.c (pinned v7.3.9).
//
// ≙ auxiliary_bus_init (auxiliary.c:509-512, `WARN_ON(bus_register
// (&auxiliary_bus_type))`), auxiliary_bus_type (auxiliary.c:249-
// 255), auxiliary_match (auxiliary.c:191-197) and the bus
// probe/remove wrappers. auxiliary_device_create/init/add and
// auxiliary_driver_register's sysfs legs belong to the first
// auxiliary producer/consumer units (recorded obligations).

use crate::model::*;
use kobject::KobjectTable;

/// ≙ `static const struct bus_type auxiliary_bus_type`.
pub static AUXILIARY_BUS_TYPE: BusType = BusType {
    name: b"auxiliary",
    dev_name: None, // verified (auxiliary.c:249-256)
    match_fn: Some(auxiliary_match),
    probe: Some(auxiliary_bus_probe),
    remove: Some(auxiliary_bus_remove),
    driver_override: false,
};

/// ≙ `auxiliary_match()` (auxiliary.c:191-197):
/// `!!auxiliary_match_id(auxdrv->id_table, auxdev)` — id_table
/// entries match on the device's (pdev-style) name, the same
/// shape the auxiliary_device name carries in this model. An empty
/// id_table never matches (no name fallback — unlike platform).
fn auxiliary_match(model: &DeviceModel, did: Did, vid: Vid) -> i32 {
    let d = match model.dev(did) {
        Some(d) => d,
        None => return 0,
    };
    let ty = match model.drv(vid).and_then(|v| v.ty) {
        Some(t) => t,
        None => return 0,
    };
    let pname = &d.pname[..d.pname_len as usize];
    if ty.ids.iter().any(|id| name_eq(id, pname)) {
        1
    } else {
        0
    }
}

/// ≙ `auxiliary_bus_probe()` (auxiliary.c:166-176):
/// to_auxiliary_driver(dev->driver)->probe(auxdev).
fn auxiliary_bus_probe(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) -> i32 {
    let drv_ty = match model
        .dev(did)
        .and_then(|d| model.drv(d.driver))
        .and_then(|v| v.ty)
    {
        Some(t) => t,
        None => return 0,
    };
    match drv_ty.probe {
        Some(p) => p(model, tab, did),
        None => 0,
    }
}

/// ≙ `auxiliary_bus_remove()` (auxiliary.c:178-189).
fn auxiliary_bus_remove(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) {
    let drv_ty = match model
        .dev(did)
        .and_then(|d| model.drv(d.driver))
        .and_then(|v| v.ty)
    {
        Some(t) => t,
        None => return,
    };
    if let Some(r) = drv_ty.remove {
        r(model, tab, did);
    }
}

/// ≙ `auxiliary_bus_init()` (auxiliary.c:509-512): the WARN_ON
/// wrapper — a failed bus_register renders (into the print ring;
/// the payload prints it) but returns 0 upstream (WARN_ON's value
/// is discarded by the void init fn).
pub fn auxiliary_bus_init(model: &mut DeviceModel, tab: &mut KobjectTable) -> i32 {
    let ret = crate::bus::bus_register(model, tab, &AUXILIARY_BUS_TYPE);
    if ret != 0 {
        model.record_print(PRINT_AUX_WARN, b"", b"", ret);
    }
    0
}
