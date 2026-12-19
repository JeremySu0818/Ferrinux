// Ferrinux — drivers/base/platform.c (pinned v7.3.9).
//
// ≙ platform_bus (platform.c:42-44 — a plain `struct device` with
// init_name "platform"), platform_bus_type (platform.c:1577-1590),
// platform_match (platform.c:1436-1460), platform_probe/
// platform_remove wrappers (platform.c:1481-1524), platform_bus_init
// (platform.c:1615-1628) and platform_device_add's registration
// essentials (platform.c:779-812). platform_dev_groups/
// driver_override sysfs group, resources/ida (DEVID_AUTO), ACPI/OF
// modalias uevent env, PM (platform_dev_pm_ops) and shutdown legs
// are recorded absent.

use crate::devcore::DeviceInit;
use crate::model::*;
use kobject::KobjectTable;

/// ≙ `const struct bus_type platform_bus_type` (platform.c:1577).
pub static PLATFORM_BUS_TYPE: BusType = BusType {
    name: b"platform",
    dev_name: None, // verified: the pinned literal has NO .dev_name (platform.c:1577-1589)
    match_fn: Some(platform_match),
    probe: Some(platform_bus_probe),
    remove: Some(platform_bus_remove),
    driver_override: true, // :1580
};

/// ≙ `struct device platform_bus = { .init_name = "platform" }`
/// (platform.c:42-44) — a plain device, NO bus, NO class, NO
/// release: its own uevent takes the dev_uevent_filter DROP leg
/// (core.c:2673-2686), and it is parented directly on devices_kset
/// by the kobject_add kset fallback (get_device_parent NULL leg,
/// core.c:3376-3378). The Did is stored in `DeviceModel::platform_bus`.
pub const PLATFORM_BUS_NAME: &[u8] = b"platform";

/// ≙ `platform_match()` (platform.c:1436-1460).
fn platform_match(model: &DeviceModel, did: Did, vid: Vid) -> i32 {
    let d = match model.dev(did) {
        Some(d) => d,
        None => return 0,
    };
    let v = match model.drv(vid) {
        Some(v) => v,
        None => return 0,
    };
    // :1442-1444 device_match_driver_override: with an override set,
    // only the matching driver binds.
    if d.override_len > 0 {
        return if name_eq(
            &d.override_name[..d.override_len as usize],
            &v.name[..v.name_len as usize],
        ) {
            1
        } else {
            0
        };
    }
    // :1447 of_driver_match_device — CONFIG_OF is NOT set in the
    // pinned defconfig (defconfig:1682): compiled-out inline 0
    // (honest absence).
    // :1450 acpi_driver_match_device (acpi/bus.c:1106-1117):
    // acpi_ids = drv->acpi_match_table; None ⇒ the OF leg
    // (acpi_of_match_device(companion, of_ids=NULL, NULL) — no
    // matches list ⇒ false) ⇒ 0. With a table:
    // __acpi_match_device(acpi_companion_match(dev), ids, ...)
    // (bus.c:998-1036): !device || !status.present ⇒ false (the
    // DeviceRec companion field is the device; present is
    // invariant-true per the DeviceRec::acpi_hid note), then for
    // each device hardware id the exact strcmp against every
    // id->id (:1017; the id->cls leg has no cls entries in this
    // era, and the PRP0001/DT leg never occurs on these fixtures —
    // recorded absent). The DeviceRec companion carries the single
    // (first) hardware id — the single-id restriction per the
    // DeviceRec note.
    if let Some(ids) = v.ty.and_then(|t| t.acpi_ids) {
        if d.acpi_hid_len > 0 {
            let hid = &d.acpi_hid[..d.acpi_hid_len as usize];
            for id in ids {
                if !id.is_empty() && name_eq(id, hid) {
                    return 1; // out_acpi_match (bus.c:1032-1035)
                }
            }
        }
        // No match: fall through to the id table / name legs
        // (platform.c:1450 returns 0, the walk CONTINUES).
    }
    // :1453-1454 the id table.
    let pname = &d.pname[..d.pname_len as usize];
    if let Some(ty) = v.ty {
        if !ty.ids.is_empty() {
            return if ty.ids.iter().any(|id| name_eq(id, pname)) {
                1
            } else {
                0
            };
        }
        // :1457 fall-back to driver name match
        return if name_eq(pname, &v.name[..v.name_len as usize]) {
            1
        } else {
            0
        };
    }
    0
}

/// ≙ `platform_probe()` (platform.c:1481-1521): to_platform_driver
/// (dev->driver)->probe. The platform_probe_fail leg belongs to
/// __platform_driver_probe (not yet a consumer); of_clk_set_defaults
/// is the CONFIG_OF inline 0; dev_pm_domain_attach requires a
/// fwnode/PM domain (absent here).
fn platform_bus_probe(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) -> i32 {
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

/// ≙ `platform_remove()` (platform.c:1524-1530).
fn platform_bus_remove(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) {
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

/// ≙ `platform_bus_init()` (platform.c:1615-1628).
/// `early_platform_cleanup()` is the __weak empty body (platform.c:
/// 1613).
pub fn platform_bus_init(model: &mut DeviceModel, tab: &mut KobjectTable) -> i32 {
    let init = DeviceInit {
        name: Some(PLATFORM_BUS_NAME),
        parent: NONE,
        bus: None,
        class: None,
        platform: None,
        has_release: false,
        id: 0,
        kobj_parent: kobject::NIL,
        offline: false,
        offline_disabled: false,
    };
    let (did, error) = model.device_register(tab, &init); // :1620
    if error != 0 {
        model.put_device(tab, did); // :1621 put_device(&platform_bus)
        return error;
    }
    model.platform_bus = did;
    let error = crate::bus::bus_register(model, tab, &PLATFORM_BUS_TYPE); // :1624
    if error != 0 {
        model.device_unregister(tab, did); // :1626
    }
    error
}

/// A platform_device construction (the platform_device_alloc+add
/// essentials): name composition per platform_device_add
/// (platform.c:786-812). `id` None ≙ PLATFORM_DEVID_NONE;
/// Some(n) ≙ explicit id ("<name>.<n>"); DEVID_AUTO ("<name>.<n>
/// .auto", the platform_devid_ida leg) is a recorded obligation of
/// the first AUTO-id consumer.
pub struct PlatformDeviceInit<'a> {
    pub pname: &'a [u8],
    pub id: Option<u32>,
    /// ≙ `dev->parent`; NONE takes `&platform_bus` (platform.c:
    /// 780-781).
    pub parent: Did,
    /// ≙ `pdevinfo.fwnode` (platform_device_register_full,
    /// platform.c) — the ACPI companion's first hardware id (fed by
    /// acpi_create_platform_device's `acpi_fwnode_handle(adev)`);
    /// set on the device BETWEEN initialize and add.
    pub companion: Option<&'a [u8]>,
}

/// ≙ `platform_device_add()` (platform.c:775-830) MINUS the
/// resource-insertion loop (resource model — recorded, no in-tree
/// consumer in this window) — followed by device_register
/// (platform_device_register, platform.c:955-964: add; on failure
/// platform_device_put -> put_device).
pub fn platform_device_register(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    init: &PlatformDeviceInit,
) -> (Did, i32) {
    // name composition (:786-812)
    let mut buf = [0u8; kobject::NAME_MAX];
    let nlen = match init.id {
        None => {
            let l = init.pname.len().min(kobject::NAME_MAX);
            buf[..l].copy_from_slice(&init.pname[..l]);
            l
        }
        Some(id) => {
            let l = init.pname.len().min(kobject::NAME_MAX - 12);
            buf[..l].copy_from_slice(&init.pname[..l]);
            let mut p = l;
            buf[p] = b'.';
            p += 1;
            // decimal render
            let mut digits = [0u8; 10];
            let mut dn = 0;
            let mut v = id;
            loop {
                digits[dn] = b'0' + (v % 10) as u8;
                dn += 1;
                v /= 10;
                if v == 0 {
                    break;
                }
            }
            for i in (0..dn).rev() {
                buf[p] = digits[i];
                p += 1;
            }
            p
        }
    };
    let parent = if init.parent == NONE {
        model.platform_bus // :780-781
    } else {
        init.parent
    };
    let dev_init = DeviceInit {
        name: Some(&buf[..nlen]),
        parent,
        bus: Some(&PLATFORM_BUS_TYPE), // :783
        class: None,
        platform: Some(init.pname),
        // platform_device_alloc sets dev->release =
        // platform_device_release (platform.c:640) — the whole
        // platform_object kfree; the slot model frees record+slot.
        has_release: true,
        id: 0,
        kobj_parent: kobject::NIL,
        offline: false,
        offline_disabled: false,
    };
    // platform_device_register_full's `pdev->dev.fwnode =
    // pdevinfo->fwnode` happens BEFORE platform_device_add, so
    // device_add's autoprobe already matches on the companion.
    let did = model.device_initialize(tab, &dev_init);
    if did == NONE {
        return (NONE, ENOMEM);
    }
    if let Some(h) = init.companion {
        model.set_acpi_companion(did, h);
    }
    let err = model.device_add(tab, did);
    if err != 0 {
        model.put_device(tab, did); // platform_device_put's put_device
    }
    (did, err)
}
