// Ferrinux — drivers/base/cpu.c cpu devices (pinned v7.3.9).
// ≙ cpu_dev_init (cpu.c:689-697) + cpu_dev_register_generic
// (:580-592) + arch_register_cpu (weak, :560-568) + register_cpu
// (:416-444) + cpu_register_vulnerabilities (:673-683) +
// per_cpu(cpu_sys_devices) + arch_cpu_is_hotpluggable (x86 setup.c
// :1323-1326: `cpu > 0`, CONFIG_HOTPLUG_CPU=y).
//
// Recorded legs: cpu_subsys_match's acpi_driver_match_device (F.10
// era); the attribute groups (sysfs §4); register_cpu_under_node's
// sysfs link pair; dev_pm_qos_expose_latency_limit (PM QoS era);
// of_node (CONFIG_OF unset — honest absence); cpu hotplug
// online/offline machinery.
//
// Design derivation: docs/design/f8c-system-buses-notes.md §6.

use crate::devcore::DeviceInit;
use crate::model::*;
use crate::subsys::subsys_system_register;
use kobject::KobjectTable;

/// ≙ `const struct bus_type cpu_subsys` (cpu.c:394-402).
/// .match = cpu_subsys_match — acpi_driver_match_device ONLY
/// (:29-37; the ACPI leg is the recorded F.10 obligation — no cpu
/// driver exists at boot, so the match never runs in this window).
pub static CPU_SUBSYS: BusType = BusType {
    name: b"cpu",
    dev_name: Some(b"cpu"),
    match_fn: None, // ≙ the acpi-only match, modeled inert (recorded)
    probe: None,
    remove: None,
    driver_override: false,
};

/// ≙ `struct cpu` (include/linux/cpu.h) — modeled fields (syscore,
/// cdev unmodeled legs).
#[derive(Clone, Copy)]
pub struct CpuRec {
    pub used: bool,
    pub dev: Did,
    pub hotpluggable: bool,
    pub node_id: i32,
    /// ≙ set_cpu_enabled(num, true) — the cpu enabled map bit.
    pub enabled: bool,
}

pub const ZERO_CPU: CpuRec = CpuRec {
    used: false,
    dev: NONE,
    hotpluggable: false,
    node_id: -1,
    enabled: false,
};

/// ≙ `register_cpu()` (cpu.c:416-444) minus recorded legs.
/// (cpu_device_release is an EMPTY function upstream (:339-346) —
/// warning-silencer; our release-owner bridge frees the slot
/// (never executed in this window: cpu devices are never deleted
/// at boot) — recorded micro-deviation.)
pub fn register_cpu(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    num: u32,
    hotpluggable: bool,
    online: bool,
    node_id: i32,
) -> (Did, i32) {
    // :420-430 node_id, dev.id/bus/release, offline_disabled =
    // !hotpluggable, offline = !cpu_online.
    let (did, e) = model.device_register(
        tab,
        &DeviceInit {
            name: None, // "cpu<num>" via bus->dev_name enumeration
            parent: NONE,
            bus: Some(&CPU_SUBSYS),
            class: None,
            platform: None,
            has_release: true, // cpu_device_release (empty upstream — recorded)
            id: num,
            kobj_parent: kobject::NIL,
            offline: !online,
            offline_disabled: !hotpluggable,
        },
    );
    if e != 0 {
        return (NONE, e); // :432-435 put_device already done
    }
    let ci = num as usize;
    model.cpus[ci] = CpuRec {
        used: true,
        dev: did,
        hotpluggable,
        node_id,
        enabled: true, // :441 set_cpu_enabled(num, true)
    };
    // :437 per_cpu(cpu_sys_devices, num) = &cpu->dev — modelled by
    // cpus[num].dev; :438 register_cpu_under_node (sysfs pair —
    // §4); :439 dev_pm_qos (recorded).
    (did, 0)
}

/// ≙ `cpu_dev_register_generic()` (cpu.c:580-592) + the weak
/// `arch_register_cpu` (:560-568) with the x86
/// arch_cpu_is_hotpluggable (setup.c:1323-1326 `cpu > 0`).
/// `is_present` ≙ the payload's live cpu_possible/present map;
/// `is_online` the live online map; `cpu_to_node` the live
/// per-cpu nid.
pub fn cpu_dev_register_generic(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    nr_cpus: u32,
    is_present: impl Fn(u32) -> bool,
    is_online: impl Fn(u32) -> bool,
    cpu_to_node: impl Fn(u32) -> i32,
) -> i32 {
    for i in 0..nr_cpus {
        if !is_present(i) {
            continue;
        }
        let hotplug = i > 0; // ≙ arch_cpu_is_hotpluggable
        let (_d, ret) = register_cpu(model, tab, i, hotplug, is_online(i), cpu_to_node(i));
        // :587-589 pr_warn "register_cpu %d failed (%d)\n" unless
        // -EPROBE_DEFER (no defer source here).
        if ret != 0 && ret != -EPROBE_DEFER {
            model.record_print(
                PRINT_CPU_WARN_REGISTER,
                b"cpu",
                b"",
                (i as i32) * 1000 + ret,
            );
        }
    }
    0
}

/// ≙ `cpu_register_vulnerabilities()` (cpu.c:673-683,
/// CONFIG_GENERIC_CPU_VULNERABILITIES=y): bus_get_dev_root
/// (+1/-1 REAL device refcount churn on the "cpu" root device,
/// gate-visible), then sysfs_create_group(vulnerabilities) — §4
/// sysfs absence (success silent; the pr_err leg is unreachable in
/// this model).
pub fn cpu_register_vulnerabilities(model: &mut DeviceModel, tab: &mut KobjectTable) {
    let bid = match model.bus_to_subsys_ty(tab, &CPU_SUBSYS) {
        Some(b) => b,
        None => return, // bus_get_dev_root's !sp NULL
    };
    let root = model.buses[bid as usize].dev_root;
    if root == NONE {
        return; // !dev -> skip
    }
    model.get_device(tab, root); // get_device(sp->dev_root)
                                 // sysfs_create_group — §4 absence (silent).
    model.put_device(tab, root); // put_device(dev)
}

/// ≙ `cpu_dev_init()` (cpu.c:689-697). The subsys-system panic is
/// a print record + nonzero return (payload halts).
pub fn cpu_dev_init(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    system_kobj: kobject::Kid,
    nr_cpus: u32,
    is_present: impl Fn(u32) -> bool,
    is_online: impl Fn(u32) -> bool,
    cpu_to_node: impl Fn(u32) -> i32,
) -> i32 {
    let (root, e) = subsys_system_register(model, tab, &CPU_SUBSYS, system_kobj);
    if e != 0 || root == NONE {
        model.record_print(PRINT_CPU_PANIC_SUBSYS, b"cpu", b"", 0);
        return e;
    }
    let e = cpu_dev_register_generic(model, tab, nr_cpus, is_present, is_online, cpu_to_node);
    if e != 0 {
        return e;
    }
    cpu_register_vulnerabilities(model, tab);
    0
}
