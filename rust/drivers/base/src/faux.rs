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

/// ≙ `struct faux_device_ops` (faux.c:20-30) — the per-device
/// init/exit callbacks, stored on the device record.
#[derive(Clone, Copy)]
pub struct FauxHooks {
    /// ≙ `faux_ops->init`.
    pub init: Option<ProbeFn>,
    /// ≙ `faux_ops->exit`.
    pub exit: Option<RemoveFn>,
}

/// ≙ `faux_probe()` (faux.c:40-60): run `faux_ops->init` on
/// the faux_object; no ops ⇒ success.
fn faux_bus_probe(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) -> i32 {
    match model.dev(did).and_then(|d| d.faux_hooks) {
        Some(hooks) => match hooks.init {
            Some(init) => init(model, tab, did),
            None => 0,
        },
        None => 0,
    }
}

/// ≙ `faux_remove()` (faux.c:62-90): run `faux_ops->exit`.
fn faux_bus_remove(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) {
    if let Some(hooks) = model.dev(did).and_then(|d| d.faux_hooks) {
        if let Some(exit) = hooks.exit {
            exit(model, tab, did);
        }
    }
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

/// ≙ `faux_device_create_with_groups()` (faux.c:126-199):
/// initialize + add a faux device under `parent` (or the
/// faux bus root), then verify the probe bound the driver.
/// `groups` (sysfs attribute groups) are a recorded
/// sysfs-era absence — the creation legs are unaffected.
/// Returns the device id on success, `NONE` on any failure
/// (the C NULL legs).
pub fn faux_device_create_with_groups(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    name: &[u8],
    parent: Option<Did>,
    hooks: Option<FauxHooks>,
) -> Did {
    if model.faux_bus_root == NONE {
        return NONE; // `if (!faux_bus_root) return NULL;`
    }
    let init = crate::devcore::DeviceInit {
        parent: parent.unwrap_or(model.faux_bus_root),
        bus: Some(&FAUX_BUS_TYPE),
        class: None,
        has_release: true,
        id: 0,
        offline: false,
        offline_disabled: false,
        name: Some(name),
        platform: None,
        kobj_parent: kobject::NIL,
    };
    let did = model.device_initialize(tab, &init);
    if did == NONE {
        return NONE; // kzalloc failure
    }
    model.devices[did as usize].faux_hooks = hooks;
    if model.device_add(tab, did) != 0 {
        model.put_device(tab, did); // :device_add failure put_device
        return NONE;
    }
    // Verify the probe bound the driver.
    if model.dev(did).map(|d| d.driver) == Some(NONE) {
        faux_device_destroy(model, tab, did);
        return NONE;
    }
    did
}

/// ≙ `faux_device_create()` (faux.c:207-216).
pub fn faux_device_create(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    name: &[u8],
    parent: Option<Did>,
    hooks: Option<FauxHooks>,
) -> Did {
    faux_device_create_with_groups(model, tab, name, parent, hooks)
}

/// ≙ `faux_device_destroy()` (faux.c:222-233).
pub fn faux_device_destroy(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) {
    model.device_del(tab, did);
    model.put_device(tab, did);
}
