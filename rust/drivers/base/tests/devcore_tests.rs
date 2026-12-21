// F.8b-ii host cells: the drivers/base device/driver core against
// the pinned v7.3.9 semantics (all line cites in the module sources).

use drivers_base::auxiliary::auxiliary_bus_init;
use drivers_base::bus::{bus_register, bus_unregister};
use drivers_base::class::{class_register, class_unregister};
use drivers_base::devcore::DeviceInit;
use drivers_base::drv::{driver_register, driver_unregister};
use drivers_base::faux::{faux_bus_init, faux_device_create, faux_device_destroy, FauxHooks};
use drivers_base::model::*;
use drivers_base::platform::{
    platform_bus_init, platform_device_register, PlatformDeviceInit, PLATFORM_BUS_TYPE,
};
use drivers_base::BaseRegistry;
use kobject::{KobjectTable, NIL};
use std::cell::Cell;

thread_local! {
    static PROBES: Cell<usize> = const { Cell::new(0) };
    static REMOVES: Cell<usize> = const { Cell::new(0) };
}

fn probes() -> usize {
    PROBES.with(|c| c.get())
}
fn removes() -> usize {
    REMOVES.with(|c| c.get())
}
fn reset_counters() {
    PROBES.with(|c| c.set(0));
    REMOVES.with(|c| c.set(0));
}

fn probe_ok(_m: &mut DeviceModel, _t: &mut KobjectTable, _d: Did) -> i32 {
    PROBES.with(|c| c.set(c.get() + 1));
    0
}
fn probe_fail(_m: &mut DeviceModel, _t: &mut KobjectTable, _d: Did) -> i32 {
    PROBES.with(|c| c.set(c.get() + 1));
    -5 // -EIO
}
fn remove_count(_m: &mut DeviceModel, _t: &mut KobjectTable, _d: Did) {
    REMOVES.with(|c| c.set(c.get() + 1));
}

fn bk2_pre(w: &World) -> Bid {
    w.model.bus_to_subsys(&w.tab, b"platform").unwrap()
}

fn make_bus(name: &'static [u8]) -> &'static BusType {
    // leaked statics for the &'static bus/driver types (test-only).
    Box::leak(Box::new(BusType {
        name,
        dev_name: None,
        match_fn: None,
        probe: None,
        remove: None,
        driver_override: false,
    }) as Box<BusType>)
}

fn make_drv(
    name: &'static [u8],
    bus: &'static BusType,
    ids: &'static [&'static [u8]],
) -> &'static DriverType {
    Box::leak(Box::new(DriverType {
        name,
        bus,
        dd_probe: None,
        dd_remove: None,
        probe: Some(probe_ok),
        remove: None,
        ids,
        acpi_ids: None,
        suppress_bind_attrs: false,
    }))
}

fn make_drv_acpi(
    name: &'static [u8],
    bus: &'static BusType,
    ids: &'static [&'static [u8]],
    acpi_ids: &'static [&'static [u8]],
) -> &'static DriverType {
    Box::leak(Box::new(DriverType {
        name,
        bus,
        dd_probe: None,
        dd_remove: None,
        probe: Some(probe_ok),
        remove: None,
        ids,
        acpi_ids: Some(acpi_ids),
        suppress_bind_attrs: false,
    }))
}

struct World {
    tab: KobjectTable,
    reg: BaseRegistry,
    model: DeviceModel,
    /// The live resource tree (the payload's ioport/iomem roots are
    /// created in its own boot window; these cells never insert, so
    /// the roots stay NIL).
    tree: resource::ResourceTree,
}

impl World {
    fn new() -> Box<World> {
        let mut w = Box::new(World {
            tab: KobjectTable::NEW,
            reg: BaseRegistry::NEW,
            model: DeviceModel::NEW,
            tree: resource::ResourceTree::NEW,
        });
        DeviceModel::wire_owner(&mut w.tab, &mut w.model);
        assert_eq!(drivers_base::devices_init(&mut w.tab, &mut w.reg), 0);
        assert_eq!(drivers_base::buses_init(&mut w.tab, &mut w.reg), 0);
        assert_eq!(drivers_base::classes_init(&mut w.tab, &mut w.reg), 0);
        w.model.bind_registry(&w.reg, &w.tab);
        assert_eq!(w.model.print_count, 0);
        w
    }
    fn kset_names(&self, ksid: u32) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut cur = self.tab.ksets[ksid as usize].list_next;
        while cur != kobject::HEAD {
            out.push(self.tab.name(cur).to_vec());
            cur = self.tab.slots[cur as usize].entry_next;
        }
        out
    }
}

#[test]
fn f8b_bus_register_shape() {
    let mut w = World::new();
    let bus = make_bus(b"probebus");
    assert_eq!(bus_register(&mut w.model, &mut w.tab, bus), 0);
    let bid = w.model.bus_to_subsys(&w.tab, b"probebus").unwrap();
    let rec = w.model.bus(bid).unwrap();
    let kobj = rec.kobj;
    assert_eq!(w.tab.name(kobj), b"probebus");
    assert!(std::ptr::eq(
        w.tab.slot(kobj).unwrap().ktype.unwrap(),
        &BUS_KTYPE
    ));
    // bus_register's kset_register KOBJ_ADD passes bus_uevent_filter
    // (ktype == bus_ktype) -> the ADD flag lands.
    assert!(w.tab.slot(kobj).unwrap().state_add_uevent_sent);
    // refcounts: base 1 + the "devices"/"drivers" ksets' parent refs.
    assert_eq!(w.tab.refcount(kobj), 3);
    assert_eq!(w.kset_names(w.reg.bus_kset), vec![b"probebus".to_vec()]);
    assert_eq!(
        w.tab.name(w.tab.ksets[rec.dev_ksid as usize].kobj),
        b"devices"
    );
    assert_eq!(
        w.tab.name(w.tab.ksets[rec.drv_ksid as usize].kobj),
        b"drivers"
    );
    // their own ADD uevents hit the bus_kset filter as KSET_KTYPE ->
    // dropped (no flags).
    assert!(
        !w.tab
            .slot(w.tab.ksets[rec.dev_ksid as usize].kobj)
            .unwrap()
            .state_add_uevent_sent
    );
    assert!(
        !w.tab
            .slot(w.tab.ksets[rec.drv_ksid as usize].kobj)
            .unwrap()
            .state_add_uevent_sent
    );
    assert!(rec.autoprobe);
    assert_eq!(rec.dev_head, NONE);
    assert_eq!(rec.drv_head, NONE);
    assert_eq!(w.model.print_count, 0);
    // double register: the kset_register collision rolls back.
    assert_ne!(bus_register(&mut w.model, &mut w.tab, bus), 0);
    assert_eq!(w.kset_names(w.reg.bus_kset).len(), 1);
    assert_eq!(w.model.print_count, 0);
}

#[test]
fn f8b_plain_device_placement() {
    let mut w = World::new();
    let dev_kobj0 = w.tab.ksets[w.reg.devices_kset as usize].kobj;
    let base = w.tab.refcount(dev_kobj0); // devices base 1 + system parent 1
    assert_eq!(base, 2);
    let init = DeviceInit {
        name: Some(b"mydev"),
        parent: NONE,
        bus: None,
        class: None,
        platform: None,
        has_release: true,
        id: 0,
        kobj_parent: kobject::NIL,
        offline: false,
        offline_disabled: false,
    };
    let (did, err) = w.model.device_register(&mut w.tab, &init);
    assert_eq!(err, 0);
    let kid = w.model.dev_kobj(did);
    let dev_kobj = w.tab.ksets[w.reg.devices_kset as usize].kobj;
    // no class/no parent -> NULL glue -> kobject_add kset fallback
    // parents it on devices_kset (how /sys/devices/platform happens).
    assert_eq!(w.tab.slot(kid).unwrap().parent, dev_kobj);
    assert_eq!(w.kset_names(w.reg.devices_kset), vec![b"mydev".to_vec()]);
    assert!(std::ptr::eq(
        w.tab.slot(kid).unwrap().ktype.unwrap(),
        &DEVICE_KTYPE
    ));
    // dev_uevent_filter: no bus, no class -> the ADD uevent DROPS.
    assert!(!w.tab.slot(kid).unwrap().state_add_uevent_sent);
    // refcount: init 1 + add-get 1 - done-put 1 = 1.
    assert_eq!(w.tab.refcount(kid), 1);
    // devices_kset kobj gained BOTH kobject_add_internal refs
    // (kobj_kset_join's kset_get + the parent reference,
    // kobject.c:224-232).
    assert_eq!(w.tab.refcount(dev_kobj), base + 2);
    let d = w.model.dev(did).unwrap();
    assert!(d.ready_to_probe);
    assert!(!d.can_match);
    assert!(!d.dead);
    assert!(d.p_live);
    assert_eq!(w.model.virtual_kobj, NIL); // NO "virtual" for plain devices
    assert_eq!(w.model.print_count, 0);
}

#[test]
fn f8b_device_add_failures() {
    let mut w = World::new();
    let dev_kobj = w.tab.ksets[w.reg.devices_kset as usize].kobj;
    let base_parent_refs = w.tab.refcount(dev_kobj);
    assert_eq!(base_parent_refs, 2); // devices_kset base 1 + system_kset parent ref
                                     // unnamed device -> the -EINVAL name leg (bus->dev_name NULL).
    let init = DeviceInit {
        name: None,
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
    let (did, err) = w.model.device_register(&mut w.tab, &init);
    assert_eq!(err, EINVAL);
    assert!(!w.model.dev(did).unwrap().p_live); // kfree(dev->p) leg
                                                // caller put_device (upstream contract):
    w.model.put_device(&mut w.tab, did);
    assert!(
        w.model
            .find_dev_by_kobj(w.model.devices[did as usize].kobj)
            .is_none()
            || !w.model.dev(did).unwrap().used
    );
    assert_eq!(w.model.prints[0].kind, PRINT_DEV_NO_RELEASE); // no release fn WARN
    assert_eq!(w.model.print_count, 1);
    assert_eq!(w.tab.refcount(dev_kobj), base_parent_refs); // nothing dangled

    // duplicate name under devices_kset -> kobject_add EEXIST -> the
    // Error chain frees p and returns the parent ref.
    let mut w2 = World::new();
    let first = DeviceInit {
        name: Some(b"dup"),
        parent: NONE,
        bus: None,
        class: None,
        platform: None,
        has_release: true,
        id: 0,
        kobj_parent: kobject::NIL,
        offline: false,
        offline_disabled: false,
    };
    let (_d1, e1) = w2.model.device_register(&mut w2.tab, &first);
    assert_eq!(e1, 0);
    let base2 = w2
        .tab
        .refcount(w2.tab.ksets[w2.reg.devices_kset as usize].kobj);
    let (d2, e2) = w2.model.device_register(&mut w2.tab, &first);
    assert_eq!(e2, -17); // -EEXIST
    assert!(!w2.model.dev(d2).unwrap().p_live);
    w2.model.put_device(&mut w2.tab, d2); // release (has_release: clean)
    assert_eq!(
        w2.tab
            .refcount(w2.tab.ksets[w2.reg.devices_kset as usize].kobj),
        base2
    );
    assert_eq!(w2.model.print_count, 0);
}

#[test]
fn f8b_platform_bus_init_and_devices() {
    let mut w = World::new();
    assert_eq!(platform_bus_init(&mut w.model, &mut w.tab), 0);
    assert_eq!(w.model.print_count, 0);
    // devices_kset gained "platform" BEFORE the bus (init order);
    // the plain platform_bus device takes the filter-DROP leg.
    assert_eq!(w.kset_names(w.reg.devices_kset), vec![b"platform".to_vec()]);
    let pbus = w.model.platform_bus;
    let pk = w.model.dev_kobj(pbus);
    assert!(!w.tab.slot(pk).unwrap().state_add_uevent_sent);
    assert_eq!(w.tab.refcount(pk), 1); // static object, no children
    assert!(w.model.dev(pbus).unwrap().bus.is_none()); // plain struct device
                                                       // the platform bus subsys:
    let bid = w.model.bus_to_subsys(&w.tab, b"platform").unwrap();
    let bk = w.model.bus(bid).unwrap().kobj;
    assert!(w.tab.slot(bk).unwrap().state_add_uevent_sent);
    assert_eq!(w.tab.refcount(bk), 3);
    // "virtual" NOT created (no class devices).
    assert_eq!(w.model.virtual_kobj, NIL);

    // a platform device (dev_uevent_filter: bus set -> ADD lands);
    let pinit = PlatformDeviceInit {
        pname: b"testled",
        id: None,
        id_auto: false,
        parent: NONE, // defaults to platform_bus
        companion: None,
        res: &[],
    };
    let (did, err) = platform_device_register(
        &mut w.model,
        &mut w.tab,
        &mut w.tree,
        resource::NIL,
        resource::NIL,
        &pinit,
    );
    assert_eq!(err, 0);
    let dk = w.model.dev_kobj(did);
    assert_eq!(w.tab.name(dk), b"testled");
    assert!(w.tab.slot(dk).unwrap().state_add_uevent_sent); // PASS filter
    assert_eq!(w.tab.slot(dk).unwrap().parent, pk); // parent = platform_bus
    assert_eq!(w.tab.refcount(pk), 1 + 2); // one device => +2 refs on parent
                                           // device: base 1 + bus klist membership + parent-children klist
                                           // (each list holds a device reference, klist_*_get).
    assert_eq!(w.tab.refcount(dk), 3);
    assert_eq!(w.tab.refcount(bk), 4); // +1 persistent bus ref
    let busrec = w.model.bus(bid).unwrap();
    assert_eq!(busrec.dev_head, did);
    let d = w.model.dev(did).unwrap();
    assert!(d.platform);
    assert_eq!(&d.pname[..d.pname_len as usize], b"testled");
    assert_eq!(d.driver, NONE);
}

#[test]
fn f8b_platform_match_and_bind() {
    let mut w = World::new();
    assert_eq!(platform_bus_init(&mut w.model, &mut w.tab), 0);
    reset_counters();
    // driver registers FIRST with an id_table; autoprobe walk finds
    // the existing "testled" device (registered below) — here we
    // test the device-first order (bus_probe_device path).
    let pinit = PlatformDeviceInit {
        pname: b"testled",
        id: Some(3),
        id_auto: false,
        parent: NONE,
        companion: None,
        res: &[],
    };
    let (did, err) = platform_device_register(
        &mut w.model,
        &mut w.tab,
        &mut w.tree,
        resource::NIL,
        resource::NIL,
        &pinit,
    );
    assert_eq!(err, 0);
    assert_eq!(w.tab.name(w.model.dev_kobj(did)), b"testled.3");
    assert_eq!(probes(), 0); // no drivers yet

    // non-matching driver (no ids, different name) -> no bind.
    let miss = make_drv(b"otherdrv", &PLATFORM_BUS_TYPE, &[]);
    let (vid_m, err) = driver_register(&mut w.model, &mut w.tab, miss);
    assert_eq!(err, 0);
    assert_eq!(w.model.dev(did).unwrap().driver, NONE);
    assert_eq!(probes(), 0);

    // matching driver via id_table -> bind through really_probe.
    let hit = make_drv(b"hitledrv", &PLATFORM_BUS_TYPE, &[b"testled"]);
    let (vid, err) = driver_register(&mut w.model, &mut w.tab, hit);
    assert_eq!(err, 0);
    assert_eq!(probes(), 1);
    let d = w.model.dev(did).unwrap();
    assert_eq!(d.driver, vid);
    assert!(d.can_match); // __driver_probe_device :857
    assert_eq!(w.model.drv(vid).unwrap().bound_head, did);
    let kid = w.model.dev_kobj(did);
    // KOBJ_BIND sets no state flags (kobject.c switch).
    assert!(w.tab.slot(kid).unwrap().state_add_uevent_sent);
    // refcounts: driver kobj 1 (bound list holds no refs); bus subsys
    // 3 + device + driver = 5.
    assert_eq!(w.tab.refcount(w.model.drv(vid).unwrap().kobj), 1);
    let bk = w.model.bus(w.model.drv(vid).unwrap().bus).unwrap().kobj;
    // 3 base + device + hit driver + the still-registered "otherdrv"
    assert_eq!(w.tab.refcount(bk), 6);
    // duplicate driver name -> -EBUSY + print.
    let dup = make_drv(b"hitledrv", &PLATFORM_BUS_TYPE, &[]);
    let (_v, e) = driver_register(&mut w.model, &mut w.tab, dup);
    assert_eq!(e, EBUSY);
    assert_eq!(
        w.model.prints[w.model.print_count - 1].kind,
        PRINT_DRIVER_DUP
    );

    // driver_unregister detaches (remove leg none here) and frees.
    let bk_before = w.tab.refcount(w.model.bus(bk2_pre(&w)).unwrap().kobj);
    driver_unregister(&mut w.model, &mut w.tab, vid);
    assert_eq!(w.model.dev(did).unwrap().driver, NONE);
    assert!(w.model.drv(vid).is_none()); // driver_release freed the rec
    let bk2 = w.model.bus_to_subsys(&w.tab, b"platform").unwrap();
    assert_eq!(
        w.tab.refcount(w.model.bus(bk2).unwrap().kobj),
        bk_before - 1,
        "bus ref before {} after {}",
        bk_before,
        w.tab.refcount(w.model.bus(bk2).unwrap().kobj)
    ); // hit-driver ref gone
    driver_unregister(&mut w.model, &mut w.tab, vid_m);
    assert_eq!(w.tab.refcount(w.model.bus(bk2).unwrap().kobj), 4); // miss-driver ref gone
    assert_eq!(w.model.print_count, 1); // only the dup pr_err
}

/// F.10b: the platform_match ACPI-companion leg
/// (platform.c:1450 acpi_driver_match_device + bus.c:1106-1117/
/// 998-1036 __acpi_match_device exact-strcmp semantics).
#[test]
fn f10b_platform_match_acpi_companion_leg() {
    let mut w = World::new();
    assert_eq!(platform_bus_init(&mut w.model, &mut w.tab), 0);
    reset_counters();

    // A platform device carrying the fixed-button companion
    // (acpi_create_platform_device's pdevinfo.fwnode leg).
    let pinit = PlatformDeviceInit {
        pname: b"LNXPWRBN:00",
        id: None,
        id_auto: false,
        parent: NONE,
        companion: Some(b"LNXPWRBN"),
        res: &[],
    };
    let (did, err) = platform_device_register(
        &mut w.model,
        &mut w.tab,
        &mut w.tree,
        resource::NIL,
        resource::NIL,
        &pinit,
    );
    assert_eq!(err, 0);
    assert_eq!(w.tab.name(w.model.dev_kobj(did)), b"LNXPWRBN:00");
    let d = w.model.dev(did).unwrap();
    assert_eq!(d.acpi_hid_len, 8);
    assert_eq!(&d.acpi_hid[..8], b"LNXPWRBN");
    assert_eq!(probes(), 0);

    // Driver whose acpi_match_table lists the hid (not first) ->
    // match through the walk (bus.c:1015-1018).
    let hit = make_drv_acpi(
        b"acpi-button",
        &PLATFORM_BUS_TYPE,
        &[],
        &[b"PNP0C0D", b"PNP0C0E", b"LNXSLPBN", b"PNP0C0C", b"LNXPWRBN"],
    );
    let (vid, err) = driver_register(&mut w.model, &mut w.tab, hit);
    assert_eq!(err, 0);
    assert_eq!(probes(), 1);
    assert_eq!(w.model.dev(did).unwrap().driver, vid);

    // Companion mismatch -> no bind (acpi leg 0, empty id table,
    // name differs from the pdev name).
    driver_unregister(&mut w.model, &mut w.tab, vid);
    assert_eq!(w.model.dev(did).unwrap().driver, NONE);
    let miss = make_drv_acpi(b"otherbtn", &PLATFORM_BUS_TYPE, &[], &[b"PNP0C0D"]);
    let (vid_m, e) = driver_register(&mut w.model, &mut w.tab, miss);
    assert_eq!(e, 0);
    assert_eq!(probes(), 1); // the single hit probe total — no new probe
    assert_eq!(w.model.dev(did).unwrap().driver, NONE);
    driver_unregister(&mut w.model, &mut w.tab, vid_m);

    // No-companion device + acpi driver -> the acpi leg is skipped
    // (bus.c:1009 !device), the name fall-back leg matches; the
    // companion device's hid is NOT in this table -> stays unbound.
    let p2 = PlatformDeviceInit {
        pname: b"plain",
        id: None,
        id_auto: false,
        parent: NONE,
        companion: None,
        res: &[],
    };
    let (did2, err) = platform_device_register(
        &mut w.model,
        &mut w.tab,
        &mut w.tree,
        resource::NIL,
        resource::NIL,
        &p2,
    );
    assert_eq!(err, 0);
    assert_eq!(w.model.dev(did2).unwrap().acpi_hid_len, 0);
    let namehit = make_drv_acpi(b"plain", &PLATFORM_BUS_TYPE, &[], &[b"LNXSLPBN"]);
    let (_v3, _) = driver_register(&mut w.model, &mut w.tab, namehit);
    assert_eq!(probes(), 2);
    assert_ne!(w.model.dev(did2).unwrap().driver, NONE); // name leg (platform.c:1457)
    assert_eq!(w.model.dev(did).unwrap().driver, NONE); // acpi table no-match
}

#[test]
fn f8b_platform_driver_before_device() {
    let mut w = World::new();
    assert_eq!(platform_bus_init(&mut w.model, &mut w.tab), 0);
    reset_counters();
    // name-fallback match (strcmp(pdev->name, drv->name)).
    let drv = make_drv(b"serial8250", &PLATFORM_BUS_TYPE, &[]);
    let (vid, err) = driver_register(&mut w.model, &mut w.tab, drv);
    assert_eq!(err, 0);
    assert_eq!(probes(), 0); // bus empty at attach
    let pinit = PlatformDeviceInit {
        pname: b"serial8250",
        id: None,
        id_auto: false,
        parent: NONE,
        companion: None,
        res: &[],
    };
    let (did, err) = platform_device_register(
        &mut w.model,
        &mut w.tab,
        &mut w.tree,
        resource::NIL,
        resource::NIL,
        &pinit,
    );
    assert_eq!(err, 0);
    // device_add -> bus_probe_device -> __device_attach -> bound.
    assert_eq!(probes(), 1);
    assert_eq!(w.model.dev(did).unwrap().driver, vid);
    // probe failure leg: device stays unbound, PROBE_FAIL print.
    reset_counters();
    let failbus = make_bus(b"failbus");
    // failbus with bus-probe None & driver probe failing:
    assert_eq!(bus_register(&mut w.model, &mut w.tab, failbus), 0);
    let fdrv = Box::leak(Box::new(DriverType {
        name: b"faildrv",
        bus: failbus,
        dd_probe: Some(probe_fail),
        dd_remove: None,
        probe: None,
        remove: None,
        ids: &[],
        acpi_ids: None,
        suppress_bind_attrs: false,
    }));
    let (fvid, err) = driver_register(&mut w.model, &mut w.tab, fdrv);
    assert_eq!(err, 0);
    let fdev_init = DeviceInit {
        name: Some(b"fdev"),
        parent: NONE,
        bus: Some(failbus),
        class: None,
        platform: None,
        has_release: true,
        id: 0,
        kobj_parent: kobject::NIL,
        offline: false,
        offline_disabled: false,
    };
    let (fdid, err) = w.model.device_register(&mut w.tab, &fdev_init);
    assert_eq!(err, 0);
    assert_eq!(probes(), 1);
    assert_eq!(w.model.dev(fdid).unwrap().driver, NONE); // unbound
    let last = w.model.prints[w.model.print_count - 1];
    assert_eq!(last.kind, PRINT_PROBE_FAIL);
    assert_eq!(last.val, -5);
    assert_eq!(
        w.model
            .driver_find(
                &w.tab,
                b"faildrv",
                w.model.bus_to_subsys(&w.tab, b"failbus").unwrap()
            )
            .unwrap(),
        fvid
    );
}

#[test]
fn f8b_driver_override_leg() {
    let mut w = World::new();
    assert_eq!(platform_bus_init(&mut w.model, &mut w.tab), 0);
    reset_counters();
    let drv = make_drv(b"special", &PLATFORM_BUS_TYPE, &[]);
    let (vid, _) = driver_register(&mut w.model, &mut w.tab, drv);
    // device name does NOT match "special" -> would stay unbound,
    // but the driver_override forces the bind.
    let pinit = PlatformDeviceInit {
        pname: b"generic",
        id: None,
        id_auto: false,
        parent: NONE,
        companion: None,
        res: &[],
    };
    let (did, _) = platform_device_register(
        &mut w.model,
        &mut w.tab,
        &mut w.tree,
        resource::NIL,
        resource::NIL,
        &pinit,
    );
    assert_eq!(w.model.dev(did).unwrap().driver, NONE);
    w.model.device_set_driver_override(did, b"special");
    // Re-walk via device_driver_attach is the sysfs-bind era; the
    // upstream-legal path here: a second matching driver registers
    // nothing — instead verify the MATCH leg directly:
    assert_eq!(probes(), 0);
    // (match function leg verified through __driver_attach when a
    // driver registers after the override is set:)
    let _drv2 = make_drv(b"special", &PLATFORM_BUS_TYPE, &[]);
    // duplicate name -> EBUSY; use distinct name + override match:
    w.model.device_set_driver_override(did, b"second");
    let drv2 = Box::leak(Box::new(DriverType {
        name: b"second",
        bus: &PLATFORM_BUS_TYPE,
        dd_probe: None,
        dd_remove: None,
        probe: Some(probe_ok),
        remove: Some(remove_count),
        ids: &[b"nothing"],
        acpi_ids: None,
        suppress_bind_attrs: false,
    }));
    let (_v2, err) = driver_register(&mut w.model, &mut w.tab, drv2);
    assert_eq!(err, 0);
    // id_table [nothing] would miss "generic", but the OVERRIDE
    // (== "second") matches first (platform.c:1442-1444 precedes the
    // id table at :1453).
    assert_eq!(probes(), 1);
    assert_eq!(w.model.dev(did).unwrap().driver, _v2);
    let _ = vid;
}

#[test]
fn f8b_faux_bus_init_shape() {
    let mut w = World::new();
    reset_counters();
    assert_eq!(faux_bus_init(&mut w.model, &mut w.tab), 0);
    assert_eq!(w.model.print_count, 0);
    // root device "faux" in devices_kset, NO bus (so its own probe
    // machinery never runs: PROBES stays 0).
    assert_eq!(w.kset_names(w.reg.devices_kset), vec![b"faux".to_vec()]);
    let root = w.model.faux_bus_root;
    assert!(w.model.dev(root).unwrap().has_dev_release);
    assert!(
        !w.tab
            .slot(w.model.dev_kobj(root))
            .unwrap()
            .state_add_uevent_sent
    );
    assert_eq!(probes(), 0);
    // the faux bus + its driver.
    assert_eq!(w.kset_names(w.reg.bus_kset), vec![b"faux".to_vec()]);
    let bid = w.model.bus_to_subsys(&w.tab, b"faux").unwrap();
    let bk = w.model.bus(bid).unwrap().kobj;
    assert!(w.tab.slot(bk).unwrap().state_add_uevent_sent);
    // base 1 + devices + drivers kset parents + faux_driver ref = 4.
    assert_eq!(w.tab.refcount(bk), 4);
    let busrec = w.model.bus(bid).unwrap();
    assert_eq!(busrec.dev_head, NONE); // NO device joined the faux bus
    assert_ne!(busrec.drv_head, NONE);
    let vid = busrec.drv_head;
    assert_eq!(w.tab.name(w.model.drv(vid).unwrap().kobj), b"faux_driver");
    assert!(
        w.tab
            .slot(w.model.drv(vid).unwrap().kobj)
            .unwrap()
            .state_add_uevent_sent
    );
    assert_eq!(w.model.drv(vid).unwrap().bound_head, NONE);
    // bus_kset order with platform: faux registered first.
    assert_eq!(platform_bus_init(&mut w.model, &mut w.tab), 0);
    assert_eq!(
        w.kset_names(w.reg.bus_kset),
        vec![b"faux".to_vec(), b"platform".to_vec()]
    );
    assert_eq!(
        w.kset_names(w.reg.devices_kset),
        vec![b"faux".to_vec(), b"platform".to_vec()]
    );
}

#[test]
fn f8b_auxiliary_bus_init_shape() {
    let mut w = World::new();
    assert_eq!(auxiliary_bus_init(&mut w.model, &mut w.tab), 0);
    assert_eq!(w.kset_names(w.reg.bus_kset), vec![b"auxiliary".to_vec()]);
    let bid = w.model.bus_to_subsys(&w.tab, b"auxiliary").unwrap();
    let bk = w.model.bus(bid).unwrap().kobj;
    assert!(w.tab.slot(bk).unwrap().state_add_uevent_sent);
    assert_eq!(w.tab.refcount(bk), 3);
    assert_eq!(w.model.print_count, 0); // no WARN
}

#[test]
fn f8b_driver_no_bus_leg() {
    let w0 = World::new();
    let bus = Box::leak(Box::new(BusType {
        dev_name: None,
        name: b"ghostbus",
        match_fn: None,
        probe: None,
        remove: None,
        driver_override: false,
    }));
    let mut w = w0;
    let drv = Box::leak(Box::new(DriverType {
        name: b"ghostdrv",
        bus,
        dd_probe: None,
        dd_remove: None,
        probe: None,
        remove: None,
        ids: &[],
        acpi_ids: None,
        suppress_bind_attrs: false,
    }));
    let (vid, err) = driver_register(&mut w.model, &mut w.tab, drv);
    assert_eq!(err, EINVAL);
    assert_eq!(vid, NONE);
    assert_eq!(w.model.prints[0].kind, PRINT_DRIVER_NO_BUS);
    assert_eq!(w.model.print_count, 1);
}

#[test]
fn f8b_bus_unregister_shape() {
    let mut w = World::new();
    let bus = make_bus(b"tempbus");
    assert_eq!(bus_register(&mut w.model, &mut w.tab, bus), 0);
    assert_eq!(w.kset_names(w.reg.bus_kset), vec![b"tempbus".to_vec()]);
    bus_unregister(&mut w.model, &mut w.tab, bus);
    assert_eq!(w.kset_names(w.reg.bus_kset), Vec::<Vec<u8>>::new());
    assert!(w.model.bus_to_subsys(&w.tab, b"tempbus").is_none());
    // all kobject slots for the bus + its two ksets returned:
    // (spot check: name gone from the table)
    let any =
        (0..w.tab.slots.len()).any(|i| w.tab.slots[i].used && w.tab.name(i as u32) == b"tempbus");
    assert!(!any);
}

#[test]
fn f8b_class_glue_dirs() {
    let mut w = World::new();
    let cls = Box::leak(Box::new(ClassType { name: b"tclass" }));
    assert_eq!(class_register(&mut w.model, &mut w.tab, cls), 0);
    assert_eq!(w.kset_names(w.reg.class_kset), vec![b"tclass".to_vec()]);
    let cid = w.model.classes.iter().position(|c| c.used).unwrap() as u32;
    assert!(
        w.tab
            .slot(w.model.class(cid).unwrap().kobj)
            .unwrap()
            .state_add_uevent_sent
    );
    let glue_ks = w.model.class(cid).unwrap().glue_ksid;
    assert_eq!(w.tab.ksets[glue_ks as usize].list_next, kobject::HEAD);

    // two devices (with a parent device) sharing a class-directory.
    let pinit = DeviceInit {
        name: Some(b"parentdev"),
        parent: NONE,
        bus: None,
        class: None,
        platform: None,
        has_release: true,
        id: 0,
        kobj_parent: kobject::NIL,
        offline: false,
        offline_disabled: false,
    };
    let (parent, _) = w.model.device_register(&mut w.tab, &pinit);
    let cinit = DeviceInit {
        name: Some(b"cdev1"),
        parent,
        bus: None,
        class: Some(cls),
        platform: None,
        has_release: true,
        id: 0,
        kobj_parent: kobject::NIL,
        offline: false,
        offline_disabled: false,
    };
    let (d1, err) = w.model.device_register(&mut w.tab, &cinit);
    assert_eq!(err, 0);
    let p1 = w.tab.slot(w.model.dev_kobj(d1)).unwrap().parent;
    assert_eq!(w.tab.name(p1), b"tclass"); // the glue dir
    assert!(std::ptr::eq(
        w.tab.slot(p1).unwrap().ktype.unwrap(),
        &CLASS_DIR_KTYPE
    ));
    assert_eq!(w.tab.ksets[glue_ks as usize].list_next, p1);
    // glue dir refcount: the create reference IS d1's own (held for
    // cleanup_glue_dir) + the kobject_add hierarchy reference.
    assert_eq!(w.tab.refcount(p1), 2);
    let mut cinit2 = cinit;
    cinit2.name = Some(b"cdev2");
    let (d2, err) = w.model.device_register(&mut w.tab, &cinit2);
    assert_eq!(err, 0);
    let p2 = w.tab.slot(w.model.dev_kobj(d2)).unwrap().parent;
    assert_eq!(p1, p2); // REUSED existing class-dir (kobject_get)
    assert_eq!(w.tab.refcount(p1), 4); // +d2 own +d2 hierarchy
                                       // class klist: both devices (class_to_subsys leg).
    assert_eq!(w.model.class(cid).unwrap().dev_head, d1);
    // device refs: base + class klist + parent-children klist
    assert_eq!(w.tab.refcount(w.model.dev_kobj(d1)), 3);
    // device uevents: class set -> filter PASSES -> ADD flags.
    assert!(
        w.tab
            .slot(w.model.dev_kobj(d1))
            .unwrap()
            .state_add_uevent_sent
    );

    // device_del d1: cleanup_glue_dir keeps the dir (d2 still lives).
    w.model.device_del(&mut w.tab, d1);
    assert!(w.tab.slot(p1).unwrap().used); // d2 still lives in it
    assert_eq!(w.tab.refcount(p1), 2);
    w.model.put_device(&mut w.tab, d1);
    // device_del d2: glue dir hits ref-1 == 0 -> kobject_del + put.
    w.model.device_del(&mut w.tab, d2);
    assert!(w.tab.slot(p1).is_none()); // class_dir_release freed it
    w.model.put_device(&mut w.tab, d2);
    assert_eq!(w.tab.ksets[glue_ks as usize].list_next, kobject::HEAD);
    class_unregister(&mut w.model, &mut w.tab, cls);
    assert_eq!(w.kset_names(w.reg.class_kset), Vec::<Vec<u8>>::new());
    assert_eq!(w.model.print_count, 0);
}

#[test]
fn f8b_class_device_no_parent_uses_virtual() {
    let mut w = World::new();
    let cls = Box::leak(Box::new(ClassType { name: b"vclass" }));
    assert_eq!(class_register(&mut w.model, &mut w.tab, cls), 0);
    let init = DeviceInit {
        name: Some(b"vdev"),
        parent: NONE,
        bus: None,
        class: Some(cls),
        platform: None,
        has_release: true,
        id: 0,
        kobj_parent: kobject::NIL,
        offline: false,
        offline_disabled: false,
    };
    let (did, err) = w.model.device_register(&mut w.tab, &init);
    assert_eq!(err, 0);
    // virtual_device_parent(): "virtual" kobject created once.
    assert_ne!(w.model.virtual_kobj, NIL);
    assert_eq!(w.tab.name(w.model.virtual_kobj), b"virtual");
    let glue = w.tab.slot(w.model.dev_kobj(did)).unwrap().parent;
    assert_eq!(w.tab.name(glue), b"vclass");
    assert_eq!(w.tab.slot(glue).unwrap().parent, w.model.virtual_kobj);
    // second class device reuses; the "virtual" kobj holds a single
    // static-dir reference (created with kobject_create_and_add) —
    // devices hang on the CLASS DIR, not on "virtual" repeatedly:
    let init2 = DeviceInit {
        name: Some(b"vdev2"),
        parent: NONE,
        bus: None,
        class: Some(cls),
        platform: None,
        has_release: true,
        id: 0,
        kobj_parent: kobject::NIL,
        offline: false,
        offline_disabled: false,
    };
    let (d2, _) = w.model.device_register(&mut w.tab, &init2);
    let glue2 = w.tab.slot(w.model.dev_kobj(d2)).unwrap().parent;
    assert_eq!(glue, glue2);
    assert_eq!(
        w.tab.refcount(w.model.virtual_kobj),
        1 /*create*/ + 1 /*glue parent*/
    );
}

#[test]
fn f8b_device_release_via_put_removes_everything() {
    let mut w = World::new();
    assert_eq!(platform_bus_init(&mut w.model, &mut w.tab), 0);

    let bus = &PLATFORM_BUS_TYPE;
    let bid = w.model.bus_to_subsys(&w.tab, b"platform").unwrap();
    // A driver WITH bus-level remove: platform bus remove -> driver
    // (ty.remove) via platform_bus_remove.
    let drv = Box::leak(Box::new(DriverType {
        name: b"rmtest",
        bus,
        dd_probe: None,
        dd_remove: None,
        probe: Some(probe_ok),
        remove: Some(remove_count),
        ids: &[],
        acpi_ids: None,
        suppress_bind_attrs: false,
    }));
    let (vid, _) = driver_register(&mut w.model, &mut w.tab, drv);
    let (did, _) = platform_device_register(
        &mut w.model,
        &mut w.tab,
        &mut w.tree,
        resource::NIL,
        resource::NIL,
        &PlatformDeviceInit {
            pname: b"rmtest",
            id: None,
        id_auto: false,
            parent: NONE,
            companion: None,
            res: &[],
        },
    );
    assert_eq!(w.model.dev(did).unwrap().driver, vid); // bound
    let pk = w.model.dev_kobj(w.model.platform_bus);
    let bk = w.model.bus(bid).unwrap().kobj;
    assert_eq!(w.tab.refcount(pk), 1 + 2);
    assert_eq!(w.tab.refcount(bk), 5);

    w.model.device_del(&mut w.tab, did);
    assert_eq!(removes(), 1); // platform_bus_remove -> drv remove
    assert_eq!(w.model.dev(did).unwrap().driver, NONE);
    assert_eq!(w.model.bus(bid).unwrap().dev_head, NONE);
    assert!(
        w.tab
            .slot(w.model.dev_kobj(did))
            .unwrap()
            .state_remove_uevent_sent
    );
    assert_eq!(w.tab.refcount(bk), 4); // bus_remove_device persistent put
    w.model.put_device(&mut w.tab, did); // platform_device_release
    assert!(w.model.dev(did).is_none()); // slot freed by the bridge
    assert_eq!(w.tab.refcount(pk), 1); // parent refs fully returned
    assert_eq!(w.model.print_count, 0);
}

#[test]
fn platform_devid_auto_allocates_lowest_free() {
    let mut w = World::new();
    reset_counters();
    assert_eq!(platform_bus_init(&mut w.model, &mut w.tab), 0);
    let reg = |w: &mut World| {
        platform_device_register(
            &mut w.model,
            &mut w.tab,
            &mut w.tree,
            resource::NIL,
            resource::NIL,
            &PlatformDeviceInit {
                pname: b"auto-dev",
                id: None,
                id_auto: true,
                parent: NONE,
                companion: None,
                res: &[],
            },
        )
    };
    let (d1, e1) = reg(&mut w);
    let (d2, e2) = reg(&mut w);
    assert_eq!((e1, e2), (0, 0));
    assert_ne!(d1, NONE);
    assert_ne!(d2, NONE);
    // Names carry ".<id>.auto" with the lowest-free ids 0, 1.
    let n1 = w.tab.name(w.model.dev_kobj(d1));
    let n2 = w.tab.name(w.model.dev_kobj(d2));
    assert_eq!(n1, b"auto-dev.0.auto");
    assert_eq!(n2, b"auto-dev.1.auto");
    assert!(w.model.devid_ida.is_allocated(0));
    assert!(w.model.devid_ida.is_allocated(1));
}

#[test]
fn faux_device_create_binds_driver() {
    let mut w = World::new();
    reset_counters();
    assert_eq!(faux_bus_init(&mut w.model, &mut w.tab), 0);
    let hooks = FauxHooks {
        init: Some(probe_ok),
        exit: Some(remove_count),
    };
    let did = faux_device_create(&mut w.model, &mut w.tab, b"myfaux", None, Some(hooks));
    assert_ne!(did, NONE);
    assert_eq!(probes(), 1);
    assert_ne!(w.model.dev(did).unwrap().driver, NONE);
    // Destroy runs the exit hook, unlinks, and frees the slot
    // (device_release via put_device).
    faux_device_destroy(&mut w.model, &mut w.tab, did);
    assert_eq!(removes(), 1);
    assert!(w.model.dev(did).is_none());
}

#[test]
fn faux_device_create_probe_failure_tears_down() {
    let mut w = World::new();
    reset_counters();
    assert_eq!(faux_bus_init(&mut w.model, &mut w.tab), 0);
    let hooks = FauxHooks {
        init: Some(probe_fail),
        exit: Some(remove_count),
    };
    let did = faux_device_create(&mut w.model, &mut w.tab, b"badfaux", None, Some(hooks));
    assert_eq!(did, NONE);
    assert_eq!(probes(), 1);
}

#[test]
fn faux_device_create_without_bus_root_fails() {
    let mut w = World::new();
    reset_counters();
    // faux_bus_init never ran: no root, NULL.
    assert_eq!(
        faux_device_create(&mut w.model, &mut w.tab, b"orphan", None, None),
        NONE
    );
}
