// F.8b-i host cells: the kset/kobject-level driver_init members
// (drivers/base core.c:4216, bus.c:1487, class.c:648, firmware.c:20,
// hypervisor.c:18, swnode.c:1218 — pinned v7.3.9).

use drivers_base::*;
use kobject::*;

fn pair() -> (KobjectTable, BaseRegistry) {
    (KobjectTable::NEW, BaseRegistry::NEW)
}

#[test]
fn devices_init_builds_the_registry_shape() {
    let (mut t, mut r) = pair();
    assert_eq!(devices_init(&mut t, &mut r), 0);
    let dev_kobj = t.krec(r.devices_kset).unwrap().kobj;
    assert_eq!(t.name(dev_kobj), b"devices");
    assert!(t.slot(dev_kobj).unwrap().state_in_sysfs);
    assert_eq!(t.refcount(dev_kobj), 1); // no children hang on the kset
    assert_eq!(t.name(r.dev_kobj), b"dev");
    assert_eq!(t.slot(r.dev_kobj).unwrap().parent, NIL);
    assert_eq!(t.refcount(r.dev_kobj), 3); // self + block + char parent refs
    assert_eq!(t.name(r.sysfs_dev_block_kobj), b"block");
    assert_eq!(t.slot(r.sysfs_dev_block_kobj).unwrap().parent, r.dev_kobj);
    assert_eq!(t.name(r.sysfs_dev_char_kobj), b"char");
    assert_eq!(t.events(), 0);
}

#[test]
fn buses_init_parents_system_under_devices() {
    let (mut t, mut r) = pair();
    assert_eq!(devices_init(&mut t, &mut r), 0);
    assert_eq!(buses_init(&mut t, &mut r), 0);
    let devices_kobj = t.krec(r.devices_kset).unwrap().kobj;
    let bus_kobj = t.krec(r.bus_kset).unwrap().kobj;
    assert_eq!(t.name(bus_kobj), b"bus");
    assert_eq!(t.slot(bus_kobj).unwrap().parent, NIL);
    let system_kobj = t.krec(r.system_kset).unwrap().kobj;
    assert_eq!(t.name(system_kobj), b"system");
    assert_eq!(t.slot(system_kobj).unwrap().parent, devices_kobj);
    assert_eq!(t.refcount(devices_kobj), 2); // system's parent ref
    assert_eq!(t.refcount(bus_kobj), 1);
    assert_eq!(t.events(), 0);
}

#[test]
fn buses_init_rolls_back_bus_kset_on_system_failure() {
    // bus.c:1494-1499: ksets exhausted after bus_kset took the last
    // slot -> system_kset fails -> kset_unregister(bus_kset) + NIL.
    let (mut t, mut r) = pair();
    assert_eq!(devices_init(&mut t, &mut r), 0); // 1 kset used
    for i in 0..62 {
        // fill the kset table down to ONE free slot
        let nm = [b'k', b'a' + (i / 26) as u8, b'a' + (i % 26) as u8];
        assert_ne!(t.kset_create_and_add(&nm, NIL), NIL);
    }
    assert_eq!(buses_init(&mut t, &mut r), -12);
    assert_eq!(r.bus_kset, NIL); // rolled back
    assert_eq!(r.system_kset, NIL);
    // No residue: back to devices + 62 fillers.
    let live = t.ksets.iter().filter(|k| k.used).count();
    assert_eq!(live, 63);
    let objs = t.slots.iter().filter(|s| s.used).count();
    assert_eq!(objs, 4 + 62); // devices_init's 4 + 62 filler kobjs
    assert_eq!(t.events() & EV_ADD_DIR_ERROR, 0);
}

#[test]
fn classes_firmware_hypervisor_shapes() {
    let (mut t, mut r) = pair();
    assert_eq!(classes_init(&mut t, &mut r), 0);
    let class_kobj = t.krec(r.class_kset).unwrap().kobj;
    assert_eq!(t.name(class_kobj), b"class");
    assert_eq!(t.slot(class_kobj).unwrap().parent, NIL);
    assert_eq!(firmware_init(&mut t, &mut r), 0);
    assert_eq!(t.name(r.firmware_kobj), b"firmware");
    assert_eq!(t.slot(r.firmware_kobj).unwrap().parent, NIL); // 7.3.9 shape
    assert_eq!(hypervisor_init(&mut t, &mut r), 0);
    assert_eq!(t.name(r.hypervisor_kobj), b"hypervisor");
    assert_eq!(t.refcount(r.firmware_kobj), 1);
    assert_eq!(t.refcount(r.hypervisor_kobj), 1);
    assert_eq!(t.events(), 0);
}

#[test]
fn software_node_attaches_under_kernel_kobj() {
    let (mut t, mut r) = pair();
    let kk = t.kobject_create_and_add(b"kernel", NIL);
    software_node_init(&mut t, &mut r, kk);
    assert_ne!(r.swnode_kset, NIL);
    let sw_kobj = t.krec(r.swnode_kset).unwrap().kobj;
    assert_eq!(t.name(sw_kobj), b"software_nodes");
    assert_eq!(t.slot(sw_kobj).unwrap().parent, kk);
    assert_eq!(t.refcount(kk), 2); // the parent ref the kset took
    assert_eq!(t.events(), 0);
}

#[test]
fn full_sequence_shape_and_events() {
    let (mut t, mut r) = pair();
    let kk = t.kobject_create_and_add(b"kernel", NIL);
    assert_eq!(devices_init(&mut t, &mut r), 0);
    assert_eq!(buses_init(&mut t, &mut r), 0);
    assert_eq!(classes_init(&mut t, &mut r), 0);
    assert_eq!(firmware_init(&mut t, &mut r), 0);
    assert_eq!(hypervisor_init(&mut t, &mut r), 0);
    software_node_init(&mut t, &mut r, kk);
    assert_ne!(r.swnode_kset, NIL);

    // Shape pins: 11 live kobjects (kernel + 5 kset-kobjs + dev/
    // block/char/firmware/hypervisor), 5 live ksets.
    let objs = t.slots.iter().filter(|s| s.used).count();
    let ksets = t.ksets.iter().filter(|k| k.used).count();
    assert_eq!(objs, 11);
    assert_eq!(ksets, 5);
    for kid in [
        r.sysfs_dev_block_kobj,
        r.sysfs_dev_char_kobj,
        r.firmware_kobj,
        r.hypervisor_kobj,
    ] {
        assert!(t.slot(kid).unwrap().state_in_sysfs);
        assert_eq!(t.refcount(kid), 1);
    }
    assert_eq!(t.refcount(r.dev_kobj), 3);
    // + swnode's parent ref on kernel_kobj.
    assert_eq!(t.refcount(kk), 2);
    // NONE of the ksets' own registration uevents ever set a flag:
    // every one took the real no-kset -EINVAL leg
    // (kobject_uevent.c:504-510) — upstream fidelity, zero flags.
    for krec in t.ksets.iter().filter(|k| k.used) {
        assert!(!t.slot(krec.kobj).unwrap().state_add_uevent_sent);
    }
    assert_eq!(t.events(), 0);
}
