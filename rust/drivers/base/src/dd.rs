// Ferrinux — drivers/base/dd.c probe machine (pinned v7.3.9).
//
// ≙ really_probe / call_driver_probe / __driver_probe_device /
// driver_probe_device / driver_bound / device_bind_driver_locked /
// __device_attach / __device_attach_driver / device_initial_probe /
// __driver_attach / driver_attach / __device_release_driver /
// device_release_driver_internal / driver_detach.
// Recorded absent state (docs/design/f8-kobject-base-notes.md §4 +
// the obligations list): the deferred-probe list and trigger
// machine, the ASYNC probe machine (driver_allows_async_probing is
// false for every driver in this window — PROBE_DEFAULT with no
// module owner, or PROBE_FORCE_SYNCHRONOUS for faux_driver),
// device links (device_links_* — DL_DEV_NO_DRIVER, empty lists:
// check_suppliers 0), PM runtime/domain, pinctrl, devres,
// driver_sysfs_add/remove and the bus notifier chain. defer_all_probes
// is only ever set by device_block_probing (no caller in this
// window) — modelled false.

use crate::model::*;
use kobject::{KobjAction, KobjectTable};

/// ≙ `driver_match_device()` (base.h:170-174): `drv->bus->match ?
/// drv->bus->match(dev, drv) : 1`.
fn driver_match_device(model: &DeviceModel, did: Did, vid: Vid) -> i32 {
    let bus = match model.drv(vid).and_then(|d| model.bus(d.bus)) {
        Some(b) => b,
        None => return 1,
    };
    match bus.ty.and_then(|t| t.match_fn) {
        Some(f) => f(model, did, vid),
        None => 1,
    }
}

/// ≙ `driver_allows_async_probing()` (dd.c:963-975): PROBE_PREFER_
/// ASYNCHRONOUS -> true, PROBE_FORCE_SYNCHRONOUS -> false, default
/// -> module_requested_async_probing(owner) — every modelled driver
/// is default-without-module or force-sync -> false. Recorded: the
/// async machine arrives with the workqueue/probe_count consumers.
fn driver_allows_async_probing(_vid: Vid) -> bool {
    false
}

/// The dd.c:1020-1030 / :1281-1300 async-probe branches: with
/// driver_allows_async_probing() constant-false (all modelled
/// drivers sync), these legs are dead here and the async probe
/// machine (async_schedule_dev/probe_count waitqueues) is the
/// recorded obligation of the workqueue/probe-wait units.
fn async_probe_legs_recorded() {}

/// ≙ `device_is_bound()` (dd.c:1345-1350: klist_node_attached
/// (&dev->p->knode_driver)).
fn device_is_bound(model: &DeviceModel, did: Did) -> bool {
    model.devices[did as usize].kn_drv_att
}

/// ≙ `call_driver_probe()` (dd.c:622-651): bus->probe preferred
/// over drv->probe; only the default leg produces output (dev_err
/// "probe with driver %s failed with error %d") — recorded into the
/// print ring; -EPROBE_DEFER/-ENODEV/-ENXIO are dev_dbg legs.
fn call_driver_probe(model: &mut DeviceModel, tab: &mut KobjectTable, vid: Vid, did: Did) -> i32 {
    let drv_ty = match model.drv(vid).and_then(|d| d.ty) {
        Some(t) => t,
        None => return 0,
    };
    let bus_ty = model
        .bus(model.drivers[vid as usize].bus)
        .and_then(|b| b.ty);
    let ret = if let Some(p) = bus_ty.and_then(|t| t.probe) {
        p(model, tab, did)
    } else if let Some(p) = drv_ty.dd_probe {
        p(model, tab, did)
    } else {
        0
    };
    if ret != 0 && ret != -EPROBE_DEFER && ret != -ENODEV && ret != -ENXIO {
        model.record_print(PRINT_PROBE_FAIL, drv_ty.name, b"", ret);
    }
    ret
}

const ENXIO: i32 = -6;

/// ≙ `really_probe()` (dd.c:653-780).
fn really_probe(model: &mut DeviceModel, tab: &mut KobjectTable, vid: Vid, did: Did) -> i32 {
    // defer_all_probes == false (no device_block_probing caller).
    // device_links_check_suppliers: no links -> 0 (link_ret !=
    // -EPROBE_DEFER/-EAGAIN).
    // "Resources present before probing" (dd.c:675-679): the devres
    // list is empty until devres exists (recorded).
    // re_probe (:681): device_set_driver(dev, drv)
    model.devices[did as usize].driver = vid;
    // pinctrl_bind_pins / dma_configure / driver_sysfs_add /
    // pm_domain activate — recorded absent legs.

    let ret = call_driver_probe(model, tab, vid, did); // :707
    if ret != 0 {
        // link_ret == -EAGAIN -> EPROBE_DEFER: N/A.
        // :722 ret = -ret (probe errors as positive values)
        let r = -ret;
        // probe_failed (:766-778): driver_sysfs_remove, bus_notify,
        // dma_cleanup, device_links_no_driver absent;
        // device_unbind_cleanup (:602-609): device_set_driver(NULL)
        // + drvdata NULL.
        model.devices[did as usize].driver = NONE;
        return r;
    }
    // device_add_groups / dev_has_sync_state (no sync_state on any
    // bus/driver here -> false) / test_remove (CONFIG_
    // DEBUG_TEST_DRIVER_REMOVE unset, defconfig :5159) /
    // pinctrl_init_done / pm sync — absent legs.
    driver_bound(model, tab, did); // :758
    0
}

/// ≙ `driver_bound()` (dd.c:447-473).
fn driver_bound(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) {
    if device_is_bound(model, did) {
        // :449-451 dev_warn "device already bound"
        let name = tab.name(model.dev_kobj(did));
        let mut n = [0u8; 48];
        let l = name.len().min(48);
        n[..l].copy_from_slice(&name[..l]);
        model.record_print(PRINT_ALREADY_BOUND, &n, b"", 0);
        return;
    }
    let vid = model.devices[did as usize].driver;
    // klist_add_tail(&dev->p->knode_driver, &dev->driver->p->
    // klist_devices) (NULL get/put).
    model.bound_klist_add(vid, did);
    // device_links_driver_bound / device_pm_check_callbacks /
    // driver_deferred_probe_del / _trigger / bus_notify — absent.
    let _ = tab.kobject_uevent(model.dev_kobj(did), KobjAction::Bind); // :471
}

/// ≙ `device_bind_driver_locked()` (dd.c:559-579): the already-
/// assigned dev->driver completion leg used by __device_attach.
fn device_bind_driver_locked(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) -> i32 {
    let vid = model.devices[did as usize].driver;
    model.bound_klist_add(vid, did);
    // deferred legs / bus_notify absent.
    let _ = tab.kobject_uevent(model.dev_kobj(did), KobjAction::Bind);
    0
}

/// ≙ `__driver_probe_device()` (dd.c:828-880).
fn __driver_probe_device(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    vid: Vid,
    did: Did,
) -> i32 {
    let d = match model.dev(did) {
        Some(d) => d,
        None => return ENODEV,
    };
    let kid = d.kobj;
    if d.dead || !tab.slot(kid).is_some_and(|s| s.state_in_sysfs) {
        // device_is_registered (device.h:1019-1022) ==
        // kobj.state_in_sysfs.
        return ENODEV;
    }
    if d.driver != NONE {
        return EBUSY;
    }
    if !d.ready_to_probe {
        // dd.c:846 dev_err_probe(-EPROBE_DEFER, "Device not ready
        // to probe") — dev_err_probe SILENTLY skips the print for
        // -EPROBE_DEFER (lib/devres.c:144-146); the deferred-list
        // leg is the recorded absent one.
        return -EPROBE_DEFER;
    }
    model.devices[did as usize].can_match = true; // :857
                                                  // pm_runtime legs absent.
    really_probe(model, tab, vid, did)
}

/// ≙ `driver_probe_device()` (dd.c:893-916).
fn driver_probe_device(model: &mut DeviceModel, tab: &mut KobjectTable, vid: Vid, did: Did) -> i32 {
    let ret = __driver_probe_device(model, tab, vid, did);
    if ret == -EPROBE_DEFER {
        // driver_deferred_probe_add — recorded absent (deferred
        // list machine); probe still returns the defer.
    }
    ret
}

/// ≙ `__device_attach_driver()` (dd.c:990-1035).
fn __device_attach_driver(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    did: Did,
    vid: Vid,
    _check_async: bool,
) -> i32 {
    let ret = driver_match_device(model, did, vid);
    if ret == 0 {
        return 0; // no match
    } else if ret == -EPROBE_DEFER {
        // :1001-1008 dev_set_can_match + driver_deferred_probe_add
        // (absent); "Device can't match ... don't attempt ... other
        // drivers" -> propagate (stops the walk).
        model.devices[did as usize].can_match = true;
        return ret;
    } else if ret < 0 {
        return ret;
    }
    // positive match (:1020-1030):
    if driver_allows_async_probing(vid) {
        async_probe_legs_recorded();
    }
    // :1032-1035 "Ignore errors returned by ->probe so that the
    // next driver can try its luck."
    let rc = driver_probe_device(model, tab, vid, did);
    if rc < 0 {
        return rc;
    }
    if rc != 0 {
        0
    } else {
        1
    }
}

/// ≙ `__device_attach()` (dd.c:1101-1180) — `bus_for_each_drv`
/// walked inline over the bus klist_drivers.
fn __device_attach(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    bid: Bid,
    did: Did,
    _allow_async: bool,
) -> i32 {
    let d = match model.dev(did) {
        Some(d) => d,
        None => return 0,
    };
    if d.dead {
        return 0; // :1106-1108 out_unlock
    }
    if d.driver != NONE {
        if device_is_bound(model, did) {
            return 1; // :1110-1113
        }
        let ret = device_bind_driver_locked(model, tab, did); // :1114
        if ret == 0 {
            return 1;
        }
        model.devices[did as usize].driver = NONE; // :1117
        return 0;
    }
    // :1126-1135 bus_for_each_drv(dev->bus, NULL, &data,
    // __device_attach_driver) — inline:
    let mut ret = 0;
    let mut cur = model.buses[bid as usize].drv_head;
    while cur != NONE && ret == 0 {
        let next = model.drivers[cur as usize].kn_bus_next;
        ret = __device_attach_driver(model, tab, did, cur, _allow_async);
        cur = next;
    }
    // :1136-1146 async scheduling (have_async false) else
    // pm_runtime_put_suppliers (absent); out_unlock.
    ret
}

/// ≙ `device_initial_probe()` (dd.c:1181-1195).
pub fn device_initial_probe(model: &mut DeviceModel, _tab: &mut KobjectTable, bid: Bid, did: Did) {
    if model.buses[bid as usize].autoprobe {
        let ret = __device_attach(model, _tab, bid, did, true);
        if ret == 2 {
            __device_attach(model, _tab, bid, did, false);
        }
    }
    // subsys_put: transient (unmodelled lookup).
}

/// ≙ `__driver_attach()` (dd.c:1240-1305) — the bus_for_each_dev
/// iterator from driver_attach.
fn __driver_attach(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did, vid: Vid) -> i32 {
    let ret = driver_match_device(model, did, vid);
    if ret == 0 {
        return 0;
    } else if ret == -EPROBE_DEFER {
        model.devices[did as usize].can_match = true;
        // driver_deferred_probe_add absent; "Driver could not match
        // ... may match with another device" -> keep walking.
        return 0;
    } else if ret < 0 {
        return 0;
    }
    // positive match (:1281-1300):
    if driver_allows_async_probing(vid) {
        async_probe_legs_recorded();
    }
    // __device_driver_lock / driver_probe_device (errors ignored —
    // the walk continues) / unlock.
    let _ = driver_probe_device(model, tab, vid, did);
    0
}

/// ≙ `driver_attach()` (dd.c:1315-1319): bus_for_each_dev
/// (drv->bus, NULL, drv, __driver_attach).
pub fn driver_attach(model: &mut DeviceModel, tab: &mut KobjectTable, vid: Vid) -> i32 {
    let bus = match model.drv(vid) {
        Some(d) => d.bus,
        None => return EINVAL,
    };
    crate::bus::bus_for_each_dev(model, tab, bus, |m, t, did| __driver_attach(m, t, did, vid))
}

/// ≙ `__device_release_driver()` (dd.c:1326-1370): bus->remove
/// preferred over drv->remove; knode_driver klist_del; KOBJ_UNBIND;
/// device_set_driver(NULL). (PM/device-links/devres legs absent.)
fn __device_release_driver(model: &mut DeviceModel, tab: &mut KobjectTable, did: Did) {
    let vid = match model.dev(did) {
        Some(d) => d.driver,
        None => return,
    };
    if vid == NONE {
        return;
    }
    // dd.c:1352-1355: dev->bus->remove preferred over drv->remove
    // (the device_driver-level fallback; bus wrappers such as
    // platform_bus_remove dispatch to the bus-specific driver-struct
    // remove themselves).
    let bus_remove = model
        .bus(model.drivers[vid as usize].bus)
        .and_then(|b| b.ty)
        .and_then(|t| t.remove);
    let drv_remove = model.drivers[vid as usize].ty.and_then(|t| t.dd_remove);
    if let Some(r) = bus_remove {
        r(model, tab, did);
    } else if let Some(r) = drv_remove {
        r(model, tab, did);
    }
    // device_links_supplier_sync_state legs / devres_release_all absent.
    if device_is_bound(model, did) {
        model.bound_klist_del(vid, did); // :1358 klist_del
    }
    // bus_notify(UNBOUND) absent.
    let _ = tab.kobject_uevent(model.dev_kobj(did), KobjAction::Unbind); // :1360
    model.devices[did as usize].driver = NONE; // :1361 device_set_driver(NULL)
}

/// ≙ `device_release_driver_internal()` (dd.c:1402-1420): the
/// `drv` argument is the "only release this driver" filter (NONE =
/// any — the device_release_driver() wrapper).
pub fn device_release_driver_internal(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    did: Did,
    drv: Vid,
) {
    if let Some(d) = model.dev(did) {
        if d.driver == NONE {
            return; // :1409-1410 (!dev->driver)
        }
        if drv != NONE && d.driver != drv {
            return; // :1411-1413 driver mismatch
        }
    }
    __device_release_driver(model, tab, did);
}

/// ≙ `driver_detach()` (dd.c:1395-1400 + 1372-1393): walk the
/// driver's bound klist_devices, releasing each.
pub fn driver_detach(model: &mut DeviceModel, tab: &mut KobjectTable, vid: Vid) {
    if model.drv(vid).is_none() {
        return;
    }
    let mut cur = model.drivers[vid as usize].bound_head;
    while cur != NONE {
        let next = model.devices[cur as usize].kn_drv_next;
        device_release_driver_internal(model, tab, cur, vid);
        cur = next;
    }
    // driver_deferred_probe_trigger absent.
}
