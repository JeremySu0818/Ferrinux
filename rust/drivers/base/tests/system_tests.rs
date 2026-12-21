// F.8c host cells: the /sys/devices/system subsystems (memory/
// node/cpu/container) + subsys_system_register. Pinned v7.3.9 legs
// per docs/design/f8c-system-buses-notes.md.
//
// World mirrors devcore_tests' Box pattern EXACTLY — the model
// must hold a STABLE address because the kobject table's owner
// pointer (the release-bridge + uevent-filter contract) refers to
// it (the earlier stack-based draft silently failed the filters,
// caught by the ADD-flag cells below).

use drivers_base::container::*;
use drivers_base::cpudev::*;
use drivers_base::devcore::DeviceInit;
use drivers_base::memory::*;
use drivers_base::model::*;
use drivers_base::nodedev::*;
use drivers_base::BaseRegistry;
use kobject::KobjectTable;

struct World {
    tab: KobjectTable,
    reg: BaseRegistry,
    model: DeviceModel,
    system_kobj: kobject::Kid,
}

impl World {
    fn new() -> Box<World> {
        let mut w = Box::new(World {
            tab: KobjectTable::NEW,
            reg: BaseRegistry::NEW,
            model: DeviceModel::NEW,
            system_kobj: kobject::NIL,
        });
        DeviceModel::wire_owner(&mut w.tab, &mut w.model);
        assert_eq!(drivers_base::devices_init(&mut w.tab, &mut w.reg), 0);
        assert_eq!(drivers_base::buses_init(&mut w.tab, &mut w.reg), 0);
        assert_eq!(drivers_base::classes_init(&mut w.tab, &mut w.reg), 0);
        w.model.bind_registry(&w.reg, &w.tab);
        w.system_kobj = w.tab.krec(w.reg.system_kset).unwrap().kobj;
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

fn present_walk(present: &[u64]) -> impl FnMut(u64) -> Option<u64> + '_ {
    move |from| present.iter().copied().find(|&s| s >= from)
}

#[test]
fn f8c_container_init_shape() {
    let mut w = World::new();
    assert_eq!(
        container_dev_init(&mut w.model, &mut w.tab, w.system_kobj),
        0
    );
    assert_eq!(w.kset_names(w.reg.bus_kset), vec![b"container".to_vec()]);
    let bid = w.model.bus_to_subsys_ty(&w.tab, &CONTAINER_SUBSYS).unwrap();
    let root = w.model.bus(bid).unwrap().dev_root;
    assert_ne!(root, NONE);
    let rk = w.model.dev(root).unwrap().kobj;
    assert_eq!(w.tab.name(rk), b"container");
    // Root device: plain (NO bus) -> PRE-PARENTED on system_kobj;
    // refcount 1; NO parent-get on devices_kset kobj (the join is
    // the only devices_kset touch).
    let st = w.tab.slot(rk).unwrap();
    assert_eq!(st.parent, w.system_kobj);
    assert_eq!(w.tab.refcount(rk), 1);
    // Root devices are bus-less+class-less -> uevent filter DROPS.
    assert!(!st.state_add_uevent_sent);
    assert_eq!(w.tab.refcount(w.system_kobj), 1 + 1); // base + this device
    assert!(w.model.bus(bid).unwrap().autoprobe);
    assert_eq!(w.model.bus(bid).unwrap().dev_head, NONE);
    assert_eq!(w.model.print_count, 0);
}

#[test]
fn f8c_subsys_register_rollback_leaves_no_residue() {
    // Exhaust kobject slots so the root device_register fails ->
    // the bus must be FULLY unregistered; container_dev_init then
    // takes its pr_err leg (the ONLY faithful print).
    let mut w = World::new();
    let mut holders = Vec::new();
    loop {
        let k = w.tab.alloc_kobject();
        if k == kobject::NIL {
            break;
        }
        holders.push(k);
    }
    let e = container_dev_init(&mut w.model, &mut w.tab, w.system_kobj);
    assert_ne!(e, 0);
    assert!(w.kset_names(w.reg.bus_kset).is_empty());
    assert_eq!(w.model.buses.iter().filter(|b| b.used).count(), 0);
    assert_eq!(w.model.print_count, 1); // container.c:43 pr_err
    assert_eq!(w.model.prints[0].kind, PRINT_CONTAINER_ERR);
}

#[test]
fn f8c_memory_blocks_over_present_sections() {
    let mut w = World::new();
    let present = [0u64, 1];
    assert_eq!(
        memory_dev_init(
            &mut w.model,
            &mut w.tab,
            w.system_kobj,
            present_walk(&present)
        ),
        0
    );
    assert_eq!(w.model.sections_per_block, 1);
    let bid = w.model.bus_to_subsys_ty(&w.tab, &MEMORY_SUBSYS).unwrap();
    let root = w.model.bus(bid).unwrap().dev_root;
    let rk = w.model.dev(root).unwrap().kobj;

    let mut cur = w.model.bus(bid).unwrap().dev_head;
    let mut i = 0usize;
    let mut n = 0usize;
    while cur != NONE {
        n += 1;
        let d = w.model.dev(cur).unwrap();
        assert_eq!(d.parent, NONE); // kobject-level placement only
        assert!(d.kn_bus_att);
        assert!(!d.offline && !d.offline_disabled); // MEM_ONLINE
        let dk = d.kobj;
        // bus->dev_name enumeration name "%s%u".
        assert_eq!(
            w.tab.name(dk),
            if i == 0 {
                &b"memory0"[..]
            } else {
                &b"memory1"[..]
            }
        );
        // dev_root parenting (core.c:3366-3374).
        assert_eq!(w.tab.slot(dk).unwrap().parent, rk);
        // BUS device -> uevent filter PASSES -> ADD flag LIVE.
        assert!(w.tab.slot(dk).unwrap().state_add_uevent_sent);
        // refcounts: base 1 + bus klist membership 1.
        assert_eq!(w.tab.refcount(dk), 2);
        let mi = w.model.find_memory(i as u64).unwrap();
        let m = &w.model.memories[mi];
        assert!(m.used);
        assert_eq!(m.dev, cur);
        assert_eq!(m.start_section_nr, i as u64);
        assert_eq!(m.state, MEM_ONLINE);
        assert_eq!(m.nid, NUMA_NO_NODE); // until the node walk
        assert_eq!(m.zone, NO_ZONE);
        i += 1;
        cur = w.model.devices[cur as usize].kn_bus_next;
    }
    assert_eq!(n, 2);

    // Root device kobj: own 1 + 2 hierarchy child refs.
    assert_eq!(w.tab.refcount(rk), 1 + 2);
    // subsys kobj: base 1 + devices/drivers kset parent refs + 2
    // persistent bus refs (bus_add_device).
    assert_eq!(w.tab.refcount(w.model.bus(bid).unwrap().kobj), 3 + 2);
    // devices_kset kobj: base 1 + system_kset join 1 + root-device
    // join 1 + 2 child joins (joins only — the dev_root-placed
    // devices take NO devices_kobj parent-get).
    let devices_kobj = w.tab.krec(w.reg.devices_kset).unwrap().kobj;
    assert_eq!(w.tab.refcount(devices_kobj), 2 + 1 + 2);
    assert_eq!(w.model.print_count, 0);
}

#[test]
fn f8c_memory_dup_block_eexists() {
    let mut w = World::new();
    let present = [0u64];
    assert_eq!(
        memory_dev_init(
            &mut w.model,
            &mut w.tab,
            w.system_kobj,
            present_walk(&present)
        ),
        0
    );
    // The dup leg: memory_block_get(+ref) -> put -> -EEXIST, ref-
    // balanced (model EEXIST is already negative).
    assert_eq!(
        add_memory_block(&mut w.model, &mut w.tab, 0, NUMA_NO_NODE, MEM_ONLINE),
        EEXIST
    );
    assert_eq!(w.model.memories.iter().filter(|m| m.used).count(), 1);
    // ref balance: the root kobj keeps exactly its child ref.
    let bid = w.model.bus_to_subsys_ty(&w.tab, &MEMORY_SUBSYS).unwrap();
    let rk = w
        .model
        .dev(w.model.bus(bid).unwrap().dev_root)
        .unwrap()
        .kobj;
    assert_eq!(w.tab.refcount(rk), 1 + 1);
    assert_eq!(w.model.print_count, 0);
}

#[test]
fn memory_under_node_link_pair() {
    let mut w = World::new();
    let present = [0u64, 1, 2];
    assert_eq!(
        memory_dev_init(
            &mut w.model,
            &mut w.tab,
            w.system_kobj,
            present_walk(&present)
        ),
        0
    );
    let spans = vec![PopulatedZone {
        idx: 2,
        start_pfn: 0,
        end_pfn: 3 * PAGES_PER_SECTION - 1,
    }];
    let regions = vec![(0u64, 3 * MIN_MEMORY_BLOCK_SIZE, 0i32)];
    assert_eq!(
        node_dev_init(
            &mut w.model,
            &mut w.tab,
            w.system_kobj,
            &[0],
            &regions,
            |_| true,
            &spans
        ),
        0
    );
    let mem_idx = w.model.find_memory(0).unwrap();
    let mem_did = w.model.memories[mem_idx].dev;
    let node_did = w.model.node_devices[0].dev;
    assert_ne!(mem_did, NONE);
    assert_ne!(node_did, NONE);
    // The node_dev_init walk already linked the block
    // (do_register_memory_block_under_node).
    let nk = w.model.dev_kobj(node_did);
    let mk = w.model.dev_kobj(mem_did);
    let mem_name = w.tab.name(mk).to_vec();
    let node_links: Vec<&[u8]> = w.tab.links_of(nk).map(|l| l.name_bytes()).collect();
    let mem_links: Vec<&[u8]> = w.tab.links_of(mk).map(|l| l.name_bytes()).collect();
    assert!(node_links.contains(&mem_name.as_slice()));
    assert_eq!(mem_links, vec![b"node0"]);
    // Re-registering is nowarn-idempotent (EEXIST tolerated).
    let before = w.tab.nlinks;
    do_register_memory_block_under_node(&mut w.model, &mut w.tab, 0, mem_idx);
    assert_eq!(w.tab.nlinks, before);
    // Unregister removes this block's pair (the other
    // blocks' links remain).
    let before = w.tab.nlinks;
    unregister_memory_block_under_nodes(&mut w.model, &mut w.tab, mem_idx);
    assert_eq!(w.tab.nlinks, before - 2);
    assert!(!w.tab.links_of(nk).any(|l| l.name_bytes() == mem_name.as_slice()));
    assert_eq!(w.tab.links_of(mk).count(), 0);
}

#[test]
fn cpu_under_node_link_pair() {
    let mut w = World::new();
    // node_dev_init registers the node bus + node0 device.
    let regions: Vec<(u64, u64, i32)> = Vec::new();
    assert_eq!(
        node_dev_init(
            &mut w.model,
            &mut w.tab,
            w.system_kobj,
            &[0],
            &regions,
            |_| true,
            &[]
        ),
        0
    );
    let node_did = w.model.node_devices[0].dev;
    assert_ne!(node_did, NONE);
    assert_eq!(
        cpu_dev_init(
            &mut w.model,
            &mut w.tab,
            w.system_kobj,
            1,
            |i| i < 1,
            |_i| true,
            |_i| 0
        ),
        0
    );
    let cpu_did = w.model.cpus[0].dev;
    assert_ne!(cpu_did, NONE);
    // Offline node: no-op.
    assert_eq!(register_cpu_under_node(&mut w.model, &mut w.tab, 0, 0, false), 0);
    assert_eq!(w.tab.nlinks, 0);
    // Online: the two-way link pair.
    assert_eq!(register_cpu_under_node(&mut w.model, &mut w.tab, 0, 0, true), 0);
    assert_eq!(w.tab.nlinks, 2);
    let nk = w.model.dev_kobj(node_did);
    let ck = w.model.dev_kobj(cpu_did);
    let node_links: Vec<&[u8]> = w.tab.links_of(nk).map(|l| l.name_bytes()).collect();
    let cpu_links: Vec<&[u8]> = w.tab.links_of(ck).map(|l| l.name_bytes()).collect();
    assert_eq!(node_links, vec![b"cpu0"]);
    assert_eq!(cpu_links, vec![b"node0"]);
    // Duplicate create -> -EEXIST.
    assert_eq!(register_cpu_under_node(&mut w.model, &mut w.tab, 0, 0, true), -17);
    // Unregister removes the pair.
    assert_eq!(unregister_cpu_under_node(&mut w.model, &mut w.tab, 0, 0), 0);
    assert_eq!(w.tab.nlinks, 0);
}

#[test]
fn f8c_node_walk_sets_nid_and_zone() {
    let mut w = World::new();
    let present = [0u64, 1, 2];
    assert_eq!(
        memory_dev_init(
            &mut w.model,
            &mut w.tab,
            w.system_kobj,
            present_walk(&present)
        ),
        0
    );
    let spans = vec![PopulatedZone {
        idx: 2, // Normal
        start_pfn: 0,
        end_pfn: 3 * PAGES_PER_SECTION - 1,
    }];
    let regions = vec![(0u64, 3 * MIN_MEMORY_BLOCK_SIZE, 0i32)];
    assert_eq!(
        node_dev_init(
            &mut w.model,
            &mut w.tab,
            w.system_kobj,
            &[0],
            &regions,
            |_| true,
            &spans
        ),
        0
    );
    for i in 0..3usize {
        let m = &w.model.memories[w.model.find_memory(i as u64).unwrap()];
        assert_eq!(m.nid, 0);
        assert_eq!(m.zone, 2); // single intersecting zone (Normal)
    }
    // node0 device on the node bus, parented on the "node" root.
    let nbid = w.model.bus_to_subsys_ty(&w.tab, &NODE_SUBSYS).unwrap();
    let node_dev = w.model.node_devices[0].dev;
    assert_ne!(node_dev, NONE);
    let nk = w.model.dev(node_dev).unwrap().kobj;
    assert_eq!(w.tab.name(nk), b"node0");
    assert!(w.tab.slot(nk).unwrap().state_add_uevent_sent);
    let nroot = w.model.bus(nbid).unwrap().dev_root;
    assert_eq!(
        w.tab.slot(nk).unwrap().parent,
        w.model.dev(nroot).unwrap().kobj
    );
    // node bus klist: exactly node0.
    assert_eq!(w.model.bus(nbid).unwrap().dev_head, node_dev);
    assert_eq!(w.model.bus(nbid).unwrap().dev_tail, node_dev);
    // memory_block get/put walk ref-balanced: root kobj still
    // 1 + 3 children.
    let mbid = w.model.bus_to_subsys_ty(&w.tab, &MEMORY_SUBSYS).unwrap();
    let mrk = w
        .model
        .dev(w.model.bus(mbid).unwrap().dev_root)
        .unwrap()
        .kobj;
    assert_eq!(w.tab.refcount(mrk), 1 + 3);
    assert_eq!(w.model.print_count, 0);
}

#[test]
fn f8c_node_walk_multi_zone_and_missing_block_skip() {
    // Multi-zone block -> NO_ZONE; a region over a block with no
    // block device (memory_block_get NULL) is skipped silently.
    let mut w = World::new();
    let present = [0u64, 1];
    assert_eq!(
        memory_dev_init(
            &mut w.model,
            &mut w.tab,
            w.system_kobj,
            present_walk(&present)
        ),
        0
    );
    // Two zones that BOTH intersect block 0's span [0..32767] —
    // the "Spans multiple zones" leg (memory.c:742-744).
    let spans = vec![
        PopulatedZone {
            idx: 0, // DMA
            start_pfn: 0,
            end_pfn: PAGES_PER_SECTION / 2 - 1,
        },
        PopulatedZone {
            idx: 2, // Normal
            start_pfn: PAGES_PER_SECTION / 2,
            end_pfn: PAGES_PER_SECTION * 3 - 1,
        },
    ];
    let regions = vec![
        (0u64, MIN_MEMORY_BLOCK_SIZE * 2, 0i32),
        (MIN_MEMORY_BLOCK_SIZE * 2, MIN_MEMORY_BLOCK_SIZE, 1i32), // block 2: no device
    ];
    assert_eq!(
        node_dev_init(
            &mut w.model,
            &mut w.tab,
            w.system_kobj,
            &[0],
            &regions,
            |n| n == 0,
            &spans
        ),
        0
    );
    let m0 = &w.model.memories[w.model.find_memory(0).unwrap()];
    assert_eq!(m0.nid, 0);
    assert_eq!(m0.zone, NO_ZONE); // multiple intersecting zones
                                  // The offline-node region (nid 1) was skipped entirely.
    assert_eq!(w.model.print_count, 0);
}

#[test]
fn f8c_cpu_devices_hotplug_and_vuln_balance() {
    let mut w = World::new();
    assert_eq!(
        cpu_dev_init(
            &mut w.model,
            &mut w.tab,
            w.system_kobj,
            4,
            |i| i < 4,
            |_i| true,
            |_i| 0
        ),
        0
    );
    let bid = w.model.bus_to_subsys_ty(&w.tab, &CPU_SUBSYS).unwrap();
    let rk = w
        .model
        .dev(w.model.bus(bid).unwrap().dev_root)
        .unwrap()
        .kobj;
    for i in 0..4u32 {
        let c = &w.model.cpus[i as usize];
        assert!(c.used && c.enabled);
        assert_eq!(c.hotpluggable, i > 0); // arch_cpu_is_hotpluggable
        let ck = w.model.dev(c.dev).unwrap().kobj;
        let st = w.tab.slot(ck).unwrap();
        assert_eq!(st.parent, rk);
        assert!(st.state_add_uevent_sent);
        let d = w.model.dev(c.dev).unwrap();
        assert_eq!(d.offline_disabled, i == 0); // !hotpluggable
        assert!(!d.offline); // all online
        let want = format!("cpu{i}");
        assert_eq!(w.tab.name(ck), want.as_bytes());
    }
    // cpu_register_vulnerabilities get/put NET-ZERO on the root.
    assert_eq!(w.tab.refcount(rk), 1 + 4);
    assert_eq!(w.tab.refcount(w.model.bus(bid).unwrap().kobj), 3 + 4);
    assert_eq!(w.model.print_count, 0);
}

#[test]
fn f8c_root_device_plain_drop_vs_bus_member_set() {
    // The system ROOT device is plain (bus-less) — filter DROPS
    // its ADD; its bus MEMBERS get the flag (covered above, pinned
    // here together as the contrast pair).
    let mut w = World::new();
    assert_eq!(
        container_dev_init(&mut w.model, &mut w.tab, w.system_kobj),
        0
    );
    let bid = w.model.bus_to_subsys_ty(&w.tab, &CONTAINER_SUBSYS).unwrap();
    let rk = w
        .model
        .dev(w.model.bus(bid).unwrap().dev_root)
        .unwrap()
        .kobj;
    assert!(!w.tab.slot(rk).unwrap().state_add_uevent_sent);
}

#[test]
fn f8c_dev_root_absent_falls_back_to_kset_parent() {
    // Regression pin: a bus WITHOUT a dev_root (platform) keeps the
    // devices_kset kset-fallback parent for its members — the new
    // dev_root branch changed nothing for the F.8b-era buses.
    let mut w = World::new();
    drivers_base::platform::platform_bus_init(&mut w.model, &mut w.tab);
    let pid = w
        .model
        .bus_to_subsys_ty(&w.tab, &drivers_base::platform::PLATFORM_BUS_TYPE)
        .unwrap();
    assert_eq!(w.model.bus(pid).unwrap().dev_root, NONE);
    let (did, e) = w.model.device_register(
        &mut w.tab,
        &DeviceInit {
            name: Some(b"fallbackdev"), // platform has NO dev_name — names come from the caller
            parent: NONE,
            bus: Some(&drivers_base::platform::PLATFORM_BUS_TYPE),
            class: None,
            platform: None,
            has_release: true,
            id: 0,
            kobj_parent: kobject::NIL,
            offline: false,
            offline_disabled: false,
        },
    );
    assert_eq!(e, 0);
    let devices_kobj = w.tab.krec(w.reg.devices_kset).unwrap().kobj;
    assert_eq!(
        w.tab.slot(w.model.dev(did).unwrap().kobj).unwrap().parent,
        devices_kobj
    );
}

#[test]
fn f8c_memory_block_delete_frees_rec_and_refs() {
    let mut w = World::new();
    let present = [0u64];
    assert_eq!(
        memory_dev_init(
            &mut w.model,
            &mut w.tab,
            w.system_kobj,
            present_walk(&present)
        ),
        0
    );
    let idx = w.model.find_memory(0).unwrap();
    let did = w.model.memories[idx].dev;
    let bid = w.model.bus_to_subsys_ty(&w.tab, &MEMORY_SUBSYS).unwrap();
    let rk = w
        .model
        .dev(w.model.bus(bid).unwrap().dev_root)
        .unwrap()
        .kobj;
    assert_eq!(w.tab.refcount(rk), 2); // own + child hierarchy ref
    w.model.device_del(&mut w.tab, did);
    w.model.put_device(&mut w.tab, did); // -> memory_block_release shape
    assert!(w.model.find_memory(0).is_none());
    assert_eq!(w.tab.refcount(rk), 1); // hierarchy ref returned by kobject cleanup
    assert_eq!(w.model.print_count, 0);
}
