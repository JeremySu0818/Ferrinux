// SPDX-License-Identifier: GPL-2.0-only
//! F.8b — the driver-model foundation (drivers/base, pinned v7.3.9;
//! all cites line-verified 2026-12-19).
//!
//! Design: docs/design/f8-kobject-base-notes.md (§3 corrected to the
//! pinned bodies, §4/§6 representation records). F.8b-i lands the
//! kset/kobject-level members of the `driver_init()` sequence
//! (drivers/base/init.c:22-46), which build the registry skeleton
//! every later bus/class/device hangs from:
//!
//! * `devices_init` (core.c:4216-4243): devices_kset "devices" +
//!   dev_kobj "dev" + sysfs_dev_block_kobj "block" +
//!   sysfs_dev_char_kobj "char" (the alloc_workqueue("device_link_wq")
//!   leg recorded pending — no device_link consumer until the device
//!   core eras); the goto-rollback chain mirrored exactly.
//!   `device_uevent_ops` (core.c:2793-2797) rides devices_kset — its
//!   dev_uevent_filter keys on `device_ktype`, which only exists with
//!   the device core (F.8b-ii): the filter slot stays unset until the
//!   leg lands (RECORDED; no uevent can traverse these ksets before
//!   devices exist).
//! * `buses_init` (bus.c:1487-1502): bus_kset "bus" + system_kset
//!   "system" parented on devices_kset->kobj, with the
//!   kset_unregister(bus_kset) rollback leg (the upstream pr_err
//!   prints 'bus' on the system failure — an upstream misnomer,
//!   preserved for the caller's rendering).
//!   `bus_uevent_ops.filter` (bus.c:221-228, ktype == &bus_ktype)
//!   lands with bus_register (F.8b-ii) — recorded.
//! * `classes_init` (class.c:648-654): class_kset "class".
//! * `firmware_init` (firmware.c:20-27): firmware_kobj "firmware"
//!   (NULL parent — the 7.3.9 shape, NOT kernel_kobj).
//! * `hypervisor_init` (hypervisor.c:18-24): hypervisor_kobj
//!   "hypervisor".
//! * `software_node_init` (swnode.c:1218-1223): swnode_kset
//!   "software_nodes" parented on kernel_kobj (the failure leg is
//!   pr_err + CONTINUE — the function is void).
//!
//! driver_init() itself ignores every failure (void), and
//! `of_core_init` is compiled OUT (CONFIG_OF is not set, pinned
//! defconfig :1682) — honestly absent, not modeled. bdi_init +
//! devtmpfs_init (the sequence's two MM/VFS members), faux_bus_init
//! (:faux.c:236)/platform_bus_init (platform.c:1613)/
//! auxiliary_bus_init and the memory/node/cpu/container dev inits
//! need the device core and land in F.8b-ii/iii + F.8c; their
//! absence here changes no boot output (the golden devtmpfs line is
//! covered by its existing window until the fs era).
//!
//! The uevent flags: every kset here belongs to NO kset
//! (kset_create: kobj.kset = NULL) and no parent chain reaches one,
//! so each kset_register's own KOBJ_ADD takes the REAL silent
//! `-EINVAL` leg (lib/kobject_uevent.c:504-510) — no add_uevent flag
//! anywhere, exactly as upstream.

#![no_std]

pub mod auxiliary;
pub mod bus;
pub mod class;
pub mod container;
pub mod cpudev;
pub mod dd;
pub mod devcore;
pub mod devtmpfs;
pub mod devtmpfs_mount;
pub mod devtmpfs_worker;
pub mod drv;
pub mod faux;
pub mod ida;
pub mod memory;
pub mod model;
pub mod nodedev;
pub mod platform;
pub mod subsys;

use kobject::{Kid, KobjectTable, NIL};

const ENOMEM: i32 = -12;

/// The driver-model registry handles (drivers/base globals:
/// core.c:devices_kset/dev_kobj/sysfs_dev_block_kobj/
/// sysfs_dev_char_kobj, bus.c:bus_kset/system_kset, class.c:
/// class_kset, firmware.c:firmware_kobj, hypervisor.c:
/// hypervisor_kobj, swnode.c:swnode_kset). F.8b-ii/iii extend it
/// with the bus/class/driver/device registries.
pub struct BaseRegistry {
    pub devices_kset: Kid,
    pub dev_kobj: Kid,
    pub sysfs_dev_block_kobj: Kid,
    pub sysfs_dev_char_kobj: Kid,
    pub bus_kset: Kid,
    pub system_kset: Kid,
    pub class_kset: Kid,
    pub firmware_kobj: Kid,
    pub hypervisor_kobj: Kid,
    pub swnode_kset: Kid,
}

impl BaseRegistry {
    pub const NEW: BaseRegistry = BaseRegistry {
        devices_kset: NIL,
        dev_kobj: NIL,
        sysfs_dev_block_kobj: NIL,
        sysfs_dev_char_kobj: NIL,
        bus_kset: NIL,
        system_kset: NIL,
        class_kset: NIL,
        firmware_kobj: NIL,
        hypervisor_kobj: NIL,
        swnode_kset: NIL,
    };
}

/// ≙ `devices_init()` (core.c:4216-4243). The device_link_wq leg is
/// recorded pending (workqueue consumer arrives with device links).
pub fn devices_init(tab: &mut KobjectTable, reg: &mut BaseRegistry) -> i32 {
    reg.devices_kset = tab.kset_create_and_add(b"devices", NIL);
    if reg.devices_kset == NIL {
        return ENOMEM; // no print upstream
    }
    // core.c:4218 passes &device_uevent_ops at creation; the filter
    // (dev_uevent_filter, core.c:2673-2686) is applied at the
    // kobject-uevent walk, only for DEVICE_KTYPE kobjects — set the
    // field here (same state by the time any device uevent runs).
    tab.ksets[reg.devices_kset as usize].filter = Some(model::dev_uevent_filter);
    reg.dev_kobj = tab.kobject_create_and_add(b"dev", NIL);
    if reg.dev_kobj == NIL {
        goto_dev_kobj_err(tab, reg);
        return ENOMEM;
    }
    reg.sysfs_dev_block_kobj = tab.kobject_create_and_add(b"block", reg.dev_kobj);
    if reg.sysfs_dev_block_kobj == NIL {
        tab.kobject_put(reg.dev_kobj); // block_kobj_err
        goto_dev_kobj_err(tab, reg);
        return ENOMEM;
    }
    reg.sysfs_dev_char_kobj = tab.kobject_create_and_add(b"char", reg.dev_kobj);
    if reg.sysfs_dev_char_kobj == NIL {
        tab.kobject_put(reg.sysfs_dev_block_kobj); // char_kobj_err
        tab.kobject_put(reg.dev_kobj);
        goto_dev_kobj_err(tab, reg);
        return ENOMEM;
    }
    0
}

/// the `dev_kobj_err:` label (core.c:4239): kset_unregister.
fn goto_dev_kobj_err(tab: &mut KobjectTable, reg: &mut BaseRegistry) {
    tab.kset_unregister(reg.devices_kset);
    reg.devices_kset = NIL;
}

/// ≙ `buses_init()` (bus.c:1487-1502). The caller renders the
/// upstream pr_err("%s: failed to create and add kset 'bus'\n") on
/// the system_kset leg (note: the upstream message names 'bus' for a
/// 'system' failure — preserved misnomer).
pub fn buses_init(tab: &mut KobjectTable, reg: &mut BaseRegistry) -> i32 {
    reg.bus_kset = tab.kset_create_and_add(b"bus", NIL);
    if reg.bus_kset == NIL {
        return ENOMEM; // "Do error handling here as devices_init() do"
    }
    // bus.c:1489 passes &bus_uevent_ops (bus_uevent_filter,
    // bus.c:221-227): only bus_ktype kobjects (the bus subsys
    // ksets) pass the bus_kset filter.
    tab.ksets[reg.bus_kset as usize].filter = Some(model::bus_uevent_filter);
    let devices_kobj = match tab.krec(reg.devices_kset) {
        Some(k) => k.kobj,
        None => return ENOMEM,
    };
    reg.system_kset = tab.kset_create_and_add(b"system", devices_kobj);
    if reg.system_kset == NIL {
        tab.kset_unregister(reg.bus_kset); // the rollback leg
        reg.bus_kset = NIL;
        return ENOMEM;
    }
    0
}

/// ≙ `classes_init()` (class.c:648-654).
pub fn classes_init(tab: &mut KobjectTable, reg: &mut BaseRegistry) -> i32 {
    reg.class_kset = tab.kset_create_and_add(b"class", NIL);
    if reg.class_kset == NIL {
        return ENOMEM;
    }
    0
}

/// ≙ `firmware_init()` (firmware.c:20-27).
pub fn firmware_init(tab: &mut KobjectTable, reg: &mut BaseRegistry) -> i32 {
    reg.firmware_kobj = tab.kobject_create_and_add(b"firmware", NIL);
    if reg.firmware_kobj == NIL {
        return ENOMEM;
    }
    0
}

/// ≙ `hypervisor_init()` (hypervisor.c:18-24).
pub fn hypervisor_init(tab: &mut KobjectTable, reg: &mut BaseRegistry) -> i32 {
    reg.hypervisor_kobj = tab.kobject_create_and_add(b"hypervisor", NIL);
    if reg.hypervisor_kobj == NIL {
        return ENOMEM;
    }
    0
}

/// ≙ `software_node_init()` (swnode.c:1218-1223) — VOID upstream:
/// the failure leg is the pr_err (rendered by the caller) and boot
/// CONTINUES with a NULL swnode_kset.
pub fn software_node_init(tab: &mut KobjectTable, reg: &mut BaseRegistry, kernel_kobj: Kid) {
    reg.swnode_kset = tab.kset_create_and_add(b"software_nodes", kernel_kobj);
    // failure: caller renders pr_err("failed to register software
    // nodes\n") — the ONLY action upstream takes.
}
