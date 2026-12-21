//! F.10c host cells: `platform_device_add`'s resource loop against
//! the LIVE resource tree (drivers/base/platform.c:806-826 + the
//! :835-841 failure unwind) — the fixture-family endstate (the same
//! census the payload gate asserts, reproduced deterministically),
//! the conf1 ABSORPTION, and the -EBUSY rollback legs.

use drivers_base::model::*;
use drivers_base::platform::{
    platform_bus_init, platform_device_register, PlatResDesc, PlatformDeviceInit,
};
use drivers_base::BaseRegistry;
use kobject::KobjectTable;
use resource::ResourceTree;

struct World {
    tab: KobjectTable,
    _reg: BaseRegistry,
    model: DeviceModel,
    tree: ResourceTree,
    ioport_root: resource::Rid,
    iomem_root: resource::Rid,
}

impl World {
    fn new() -> Box<World> {
        let mut w = Box::new(World {
            tab: KobjectTable::NEW,
            _reg: BaseRegistry::NEW,
            model: DeviceModel::NEW,
            tree: ResourceTree::NEW,
            ioport_root: resource::NIL,
            iomem_root: resource::NIL,
        });
        DeviceModel::wire_owner(&mut w.tab, &mut w.model);
        assert_eq!(drivers_base::devices_init(&mut w.tab, &mut w._reg), 0);
        assert_eq!(drivers_base::buses_init(&mut w.tab, &mut w._reg), 0);
        assert_eq!(drivers_base::classes_init(&mut w.tab, &mut w._reg), 0);
        w.model.bind_registry(&w._reg, &w.tab);
        assert_eq!(platform_bus_init(&mut w.model, &mut w.tab), 0);
        // The roots as the payload created them (the F.9a names).
        w.ioport_root = w.tree.new_resource(
            0,
            0xffff,
            b"PCI IO",
            resource::IORESOURCE_IO,
            resource::IORES_DESC_NONE,
        );
        w.iomem_root = w.tree.new_resource(
            0,
            u64::MAX,
            b"PCI mem",
            resource::IORESOURCE_MEM,
            resource::IORES_DESC_NONE,
        );
        w.tree.iomem_root = w.iomem_root;
        w
    }

    fn register(&mut self, name: &'static [u8], res: &[PlatResDesc]) -> (Did, i32) {
        platform_device_register(
            &mut self.model,
            &mut self.tab,
            &mut self.tree,
            self.iomem_root,
            self.ioport_root,
            &PlatformDeviceInit {
                pname: name,
                id: None,
        id_auto: false,
                parent: NONE,
                companion: None,
                res,
            },
        )
    }

    /// (start, end, flags, name) chain of `parent`'s children.
    fn kids(&self, parent: resource::Rid) -> Vec<(u64, u64, u64, Vec<u8>)> {
        let mut out = Vec::new();
        let mut rid = self.tree.child(parent);
        while rid != resource::NIL {
            let sl = &self.tree.slots[rid as usize];
            out.push((sl.start, sl.end, sl.flags, self.tree.name(rid).to_vec()));
            rid = sl.sibling;
        }
        out
    }
}

const IO16: u64 = resource::IORESOURCE_IO | resource::IORESOURCE_IO_16BIT_ADDR;
const IO_WIN: u64 = IO16 | resource::IORESOURCE_WINDOW;
const MEM_WIN: u64 =
    resource::IORESOURCE_MEM | resource::IORESOURCE_MEM_WRITEABLE | resource::IORESOURCE_WINDOW;
const BUS_WIN: u64 = resource::IORESOURCE_BUS | resource::IORESOURCE_WINDOW;
const IRQ_HIGHEDGE: u64 = resource::IORESOURCE_IRQ | resource::IORESOURCE_IRQ_HIGHEDGE;

const fn r(start: u64, end: u64, flags: u64) -> PlatResDesc {
    PlatResDesc { start, end, flags }
}

/// The full fixture endstate: the 2048-MiB windows (mem_lo
/// 0x80000000, qword [0x100000000-0x8FFFFFFFF]) with the PCI-era
/// busy conf1 pre-claimed, the four platform devices registered in
/// enum order, then the DRAC claim (request_mem_region + BUSY
/// clear) — reproducing the exact tree the payload's mb42f
/// endstate gate asserts.
#[test]
fn f10c_platform_add_fixture_endstate() {
    let mut w = World::new();
    // PCI-era claim: the busy "PCI conf1" child of the ioport root.
    let conf1 = w
        .tree
        .__request_region(w.ioport_root, 0xCF8, 8, b"PCI conf1", 0);
    assert_ne!(conf1, resource::NIL);

    let pci0_res = [
        r(0x0, 0xFF, BUS_WIN),
        r(0xCF8, 0xCFF, IO16),
        r(0x0, 0xCF7, IO_WIN),
        r(0xD00, 0xFFFF, IO_WIN),
        r(0xA_0000, 0xB_FFFF, MEM_WIN),
        r(0x8000_0000, 0xAFFF_FFFF, MEM_WIN),
        r(0xC000_0000, 0xFEBF_FFFF, MEM_WIN),
        r(0x1_0000_0000, 0x8_FFFF_FFFF, MEM_WIN),
    ];
    let (pci0_did, err) = w.register(b"PNP0A08:00", &pci0_res);
    assert_eq!(err, 0);
    let (_d, err) = w.register(b"QEMU0002:00", &[r(0x510, 0x51B, IO16)]);
    assert_eq!(err, 0);
    let (_d, err) = w.register(
        b"PNP0B00:00",
        &[r(0x70, 0x77, IO16), r(0x8, 0x8, IRQ_HIGHEDGE)],
    );
    assert_eq!(err, 0);
    let (_d, err) = w.register(
        b"PNP0103:00",
        &[r(0xFED0_0000, 0xFED0_03FF, resource::IORESOURCE_MEM)],
    );
    assert_eq!(err, 0);

    // The claim leg (acpi_scan_claim_resources): DRAC's producer
    // MEM window claims via request_mem_region; BUSY cleared.
    let drac = w
        .tree
        .__request_region(w.iomem_root, 0xB000_0000, 0x1000_0000, b"PNP0C01:00", 0);
    assert_ne!(drac, resource::NIL);
    w.tree.slots[drac as usize].flags &= !resource::IORESOURCE_BUSY;

    assert_eq!(w.tree.events(), 0);

    // ---- ioport census (start-sorted, nesting by name).
    let io = w.kids(w.ioport_root);
    assert_eq!(
        io,
        vec![
            (0x0, 0xCF7, IO_WIN, b"PNP0A08:00".to_vec()),
            (0xCF8, 0xCFF, IO16, b"PNP0A08:00".to_vec()),
            (0xD00, 0xFFFF, IO_WIN, b"PNP0A08:00".to_vec()),
        ]
    );
    let win0 = w.tree.child(w.ioport_root);
    let conf1e = w.tree.sibling(win0);
    let hiwin = w.tree.sibling(conf1e);
    assert_eq!(
        w.kids(win0),
        vec![
            (0x70, 0x77, IO16, b"PNP0B00:00".to_vec()),
            (0x510, 0x51B, IO16, b"QEMU0002:00".to_vec()),
        ]
    );
    assert_eq!(
        w.kids(conf1e),
        vec![(
            0xCF8,
            0xCFF,
            resource::IORESOURCE_IO | resource::IORESOURCE_BUSY,
            b"PCI conf1".to_vec()
        )],
        "the conf1 entry absorbed the busy PCI-era claim as a CHILD"
    );
    assert_eq!(w.kids(hiwin), vec![]); // [0xD00-0xFFFF] empty

    // ---- iomem census.
    let mem = w.kids(w.iomem_root);
    assert_eq!(
        mem,
        vec![
            (0xA_0000, 0xB_FFFF, MEM_WIN, b"PNP0A08:00".to_vec()),
            (0x8000_0000, 0xAFFF_FFFF, MEM_WIN, b"PNP0A08:00".to_vec()),
            (
                0xB000_0000,
                0xBFFF_FFFF,
                resource::IORESOURCE_MEM,
                b"PNP0C01:00".to_vec()
            ),
            (0xC000_0000, 0xFEBF_FFFF, MEM_WIN, b"PNP0A08:00".to_vec()),
            (
                0xFED0_0000,
                0xFED0_03FF,
                resource::IORESOURCE_MEM,
                b"PNP0103:00".to_vec()
            ),
            (
                0x1_0000_0000,
                0x8_FFFF_FFFF,
                MEM_WIN,
                b"PNP0A08:00".to_vec()
            ),
        ]
    );

    // ---- the DeviceRec stores (pdev->resource[]): PCI0 keeps all
    // 8 entries; the BUS entry has NO tree link (platform.c:812-816
    // routes only mem/io), the mem/io entries do; RTC's IRQ entry
    // is unlinked.
    let d = w.model.dev(pci0_did).expect("PCI0 device");
    assert_eq!(d.nres, 8);
    assert_eq!(d.res[0].tree_rid, resource::NIL, "BUS entry never inserted");
    for (i, want) in pci0_res.iter().enumerate().skip(1) {
        assert_ne!(d.res[i].tree_rid, resource::NIL, "res[{i}] linked");
        assert_eq!(d.res[i].start, want.start);
        assert_eq!(d.res[i].end, want.end);
        assert_eq!(d.res[i].flags, want.flags);
    }
}

/// The -EBUSY leg (platform.c:822-826 + the :835-841 unwind): a
/// PARTIAL overlap against a BUSY region is "Bad, and unfixable"
/// (resource.c:949-950) — the device is NOT added, the earlier
/// successful insertions of the same device are RELEASED, and the
/// failed entry never links.
#[test]
fn f10c_platform_add_ebusy_rollback() {
    let mut w = World::new();
    // A busy anchor the later device partially overlaps.
    let busy = w
        .tree
        .__request_region(w.ioport_root, 0x370, 4, b"floppy ports", 0);
    assert_ne!(busy, resource::NIL);

    let res = [
        r(0x1234_0000, 0x1234_0FFF, resource::IORESOURCE_MEM), // claims fine
        r(0x372, 0x379, IO16),                                 // partial vs busy
    ];
    let (did, err) = w.register(b"late-test", &res);
    assert_eq!(err, EBUSY);
    // The device never survives: the record was released (the C
    // failed leg skips device_add; the caller's put_device frees).
    assert!(
        !w.model.dev(did).is_some_and(|d| d.used),
        "device not added"
    );
    // res[0] was inserted then RELEASED on the unwind (:836-841):
    // the ioport keeps ONLY the pre-existing busy anchor, the iomem
    // root nothing at all — no residue of the failed device.
    assert_eq!(
        w.kids(w.ioport_root),
        vec![(
            0x370,
            0x373,
            resource::IORESOURCE_IO | resource::IORESOURCE_BUSY,
            b"floppy ports".to_vec()
        )]
    );
    assert_eq!(w.kids(w.iomem_root), vec![]);
    assert_eq!(w.tree.events(), 0);
}

/// Resource-less registration is the pre-F.10c behavior (num_
/// resources 0: the loop never runs; the golden #20 buttons).
#[test]
fn f10c_platform_add_no_resources_unchanged() {
    let mut w = World::new();
    let (did, err) = w.register(b"PNP0C0C:00", &[]);
    assert_eq!(err, 0);
    let d = w.model.dev(did).unwrap();
    assert_eq!(d.nres, 0);
    assert_eq!(d.res[0].tree_rid, resource::NIL);
    assert_eq!(w.kids(w.ioport_root).len(), 0);
    assert_eq!(w.kids(w.iomem_root).len(), 0);
}

/// Capacity beyond MAX_DEV_RES takes the platform_device_alloc
/// kzalloc-leg -ENOMEM posture BEFORE any device/tree state changes.
#[test]
fn f10c_platform_add_capacity_enomem() {
    let mut w = World::new();
    let many = [r(0x0, 0xF, IO16); MAX_DEV_RES + 1];
    let (did, err) = w.register(b"too-big", &many);
    assert_eq!(did, NONE);
    assert_eq!(err, ENOMEM);
    assert_eq!(w.kids(w.ioport_root).len(), 0);
}
