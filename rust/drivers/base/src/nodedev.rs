// Ferrinux — drivers/base/node.c node devices (pinned v7.3.9).
// ≙ node_dev_init (node.c:995-1019) + register_node (:880-915) +
// register_memory_blocks_under_nodes (:840-858) + the node_devices
//[] (slot table) + node_device_release (kfree).
//
// hugetlb_register_node / compaction_register_node /
// reclaim_register_node / node_init_caches are RECORDED absent
// legs (their subsystems have not landed — 08 inventory). The
// node<->memory-block and node<->cpu sysfs link pairs are §4
// sysfs absences (do_register_memory_block_under_node's ONLY model
// effect is the get/put balance + the nid transition, kept).
//
// Design derivation: docs/design/f8c-system-buses-notes.md §5.

use crate::devcore::DeviceInit;
use crate::memory::{
    memory_block_add_nid_early, memory_block_get, memory_block_put, PopulatedZone,
};
use crate::model::*;
use crate::subsys::subsys_system_register;
use kobject::KobjectTable;

/// ≙ `static const struct bus_type node_subsys` (node.c:63-65:
/// .name/.dev_name "node").
pub static NODE_SUBSYS: BusType = BusType {
    name: b"node",
    dev_name: Some(b"node"),
    match_fn: None,
    probe: None,
    remove: None,
    driver_override: false,
};

/// ≙ `struct node` (include/linux/node.h) — modeled fields;
/// access_list (sysfs leg absent) unmodeled.
#[derive(Clone, Copy)]
pub struct NodeRec {
    pub used: bool,
    pub dev: Did,
}

pub const ZERO_NODE: NodeRec = NodeRec {
    used: false,
    dev: NONE,
};

/// ≙ `register_node()` (node.c:880-915) WITHOUT the recorded
/// absent legs. Returns (Did, err).
pub fn register_node(model: &mut DeviceModel, tab: &mut KobjectTable, nid: u32) -> (Did, i32) {
    // kzalloc(struct node); dev.id = nid; dev.bus = &node_subsys;
    // release = node_device_release (kfree — has_release);
    // device_register; on error put_device (device_register's
    // internal contract) + return.
    let (did, e) = model.device_register(
        tab,
        &DeviceInit {
            name: None, // "node<nid>" via bus->dev_name enumeration
            parent: NONE,
            bus: Some(&NODE_SUBSYS),
            class: None,
            platform: None,
            has_release: true, // node_device_release (node.c)
            id: nid,
            kobj_parent: kobject::NIL,
            offline: false,
            offline_disabled: false,
        },
    );
    if e == 0 {
        model.node_devices[nid as usize] = NodeRec {
            used: true,
            dev: did,
        }; // node_devices[nid] = node (:900)
    }
    (did, e)
    // hugetlb/compaction/reclaim_register_node + the
    // for_each_present_cpu register_cpu_under_node link loop
    // (:906-909) + node_init_caches: recorded absent legs.
}

/// ≙ `register_cpu_under_node()` (node.c:690-714): the
/// two-way sysfs link pair between the node and cpu
/// devices. `node_online` models `node_online(nid)`.
pub fn register_cpu_under_node(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    cpu: u32,
    nid: u32,
    node_online: bool,
) -> i32 {
    if !node_online {
        return 0;
    }
    let cpu_dev = match model.cpus.get(cpu as usize) {
        Some(c) if c.used => c.dev,
        _ => return 0, // !get_cpu_device(cpu)
    };
    let node_dev = match model.node_devices.get(nid as usize) {
        Some(n) if n.used => n.dev,
        _ => return 0,
    };
    let cpu_kobj = model.dev_kobj(cpu_dev);
    let node_kobj = model.dev_kobj(node_dev);
    let mut cpu_name = [0u8; kobject::NAME_MAX];
    let mut node_name = [0u8; kobject::NAME_MAX];
    let cn = tab.name(cpu_kobj);
    cpu_name[..cn.len()].copy_from_slice(cn);
    let nn = tab.name(node_kobj);
    node_name[..nn.len()].copy_from_slice(nn);
    let cpu_name = &cpu_name[..cn.len()];
    let node_name = &node_name[..nn.len()];
    let ret = tab.sysfs_create_link(node_kobj, cpu_kobj, cpu_name);
    if ret != 0 {
        return ret;
    }
    tab.sysfs_create_link(cpu_kobj, node_kobj, node_name)
}

/// ≙ `unregister_cpu_under_node()` (node.c:763-785): the
/// pair removal.
pub fn unregister_cpu_under_node(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    cpu: u32,
    nid: u32,
) -> i32 {
    let cpu_dev = match model.cpus.get(cpu as usize) {
        Some(c) if c.used => c.dev,
        _ => return 0,
    };
    let node_dev = match model.node_devices.get(nid as usize) {
        Some(n) if n.used => n.dev,
        _ => return 0,
    };
    let cpu_kobj = model.dev_kobj(cpu_dev);
    let node_kobj = model.dev_kobj(node_dev);
    let (cpu_buf, cpu_len, node_buf, node_len) = {
        let mut cpu_buf = [0u8; kobject::NAME_MAX];
        let mut node_buf = [0u8; kobject::NAME_MAX];
        let cn = tab.name(cpu_kobj);
        cpu_buf[..cn.len()].copy_from_slice(cn);
        let nn = tab.name(node_kobj);
        node_buf[..nn.len()].copy_from_slice(nn);
        (cpu_buf, cn.len(), node_buf, nn.len())
    };
    tab.sysfs_remove_link(node_kobj, &cpu_buf[..cpu_len]);
    tab.sysfs_remove_link(cpu_kobj, &node_buf[..node_len]);
    0
}

/// Copy a kobject name into a fixed buffer (borrow-safe
/// across the subsequent table mutation).
fn name_copy(tab: &KobjectTable, kid: kobject::Kid) -> ([u8; kobject::NAME_MAX], usize) {
    let mut buf = [0u8; kobject::NAME_MAX];
    let n = tab.name(kid);
    buf[..n.len()].copy_from_slice(n);
    (buf, n.len())
}

/// ≙ `do_register_memory_block_under_node()` (node.c:783-805):
/// the two-way memory-block ↔ node link pair via
/// `sysfs_create_link_nowarn`.
pub fn do_register_memory_block_under_node(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    nid: u32,
    mem_idx: usize,
) {
    let node_dev = match model.node_devices.get(nid as usize) {
        Some(n) if n.used => n.dev,
        _ => return,
    };
    let mem_dev = model.memories[mem_idx].dev;
    let node_kobj = model.dev_kobj(node_dev);
    let mem_kobj = model.dev_kobj(mem_dev);
    let (mem_buf, mem_len) = name_copy(tab, mem_kobj);
    let (node_buf, node_len) = name_copy(tab, node_kobj);
    let _ = tab.sysfs_create_link_nowarn(node_kobj, mem_kobj, &mem_buf[..mem_len]);
    let _ = tab.sysfs_create_link_nowarn(mem_kobj, node_kobj, &node_buf[..node_len]);
}

/// ≙ `unregister_memory_block_under_nodes()` (node.c:823-836):
/// remove the pair for the block's node; `NUMA_NO_NODE`
/// blocks are skipped.
pub fn unregister_memory_block_under_nodes(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    mem_idx: usize,
) {
    let nid = model.memories[mem_idx].nid;
    if nid == crate::memory::NUMA_NO_NODE {
        return;
    }
    let node_dev = match model.node_devices.get(nid as usize) {
        Some(n) if n.used => n.dev,
        _ => return,
    };
    let mem_dev = model.memories[mem_idx].dev;
    let node_kobj = model.dev_kobj(node_dev);
    let mem_kobj = model.dev_kobj(mem_dev);
    let (mem_buf, mem_len) = name_copy(tab, mem_kobj);
    let (node_buf, node_len) = name_copy(tab, node_kobj);
    tab.sysfs_remove_link(node_kobj, &mem_buf[..mem_len]);
    tab.sysfs_remove_link(mem_kobj, &node_buf[..node_len]);
}

/// ≙ `register_memory_blocks_under_nodes()` (node.c:840-858) over
/// the caller-provided memblock MEMORY region list
/// (base, size, region nid). `is_node_online` ≙ node_online(nid)
/// (the payload's live node state). `spans` are node 0's populated
/// POPULATED zones (early_node_zone_for_memory_block input; a
/// single-node boot passes node 0's).
pub fn register_memory_blocks_under_nodes(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    regions: &[(u64, u64, i32)],
    is_node_online: impl Fn(i32) -> bool,
    zones: &[PopulatedZone],
) {
    let spb = model.sections_per_block;
    for &(base, size, nid) in regions {
        if !is_node_online(nid) {
            continue; // node.c:846-848
        }
        // ≙ phys_to_block_id(): paddr / memory_block_size_bytes()
        // (memory_block_size_bytes = MIN * sections_per_block).
        let blk_sz = crate::memory::MIN_MEMORY_BLOCK_SIZE * model.sections_per_block.max(1);
        let start_block = base / blk_sz;
        let end_block = (base + size - 1) / blk_sz;
        let mut block_id = start_block;
        while block_id <= end_block {
            if let Some(idx) = memory_block_get(model, tab, block_id) {
                memory_block_add_nid_early(model, idx, nid, zones);
                do_register_memory_block_under_node(model, tab, nid as u32, idx);
                memory_block_put(model, tab, idx);
            }
            block_id += 1;
        }
        let _ = spb; // phys_to_block_id already divides by sections_per_block via SECTION_SHIFT
    }
}

/// ≙ `node_dev_init()` (node.c:995-1019). PANIC legs (register
/// subsystem / add node) are print-ring records + nonzero return;
/// the payload halts.
pub fn node_dev_init(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    system_kobj: kobject::Kid,
    online_nodes: &[u32],
    regions: &[(u64, u64, i32)],
    is_node_online: impl Fn(i32) -> bool,
    zones: &[PopulatedZone],
) -> i32 {
    // subsys_system_register(&node_subsys, cpu_root_attr_groups).
    let (root, e) = subsys_system_register(model, tab, &NODE_SUBSYS, system_kobj);
    if e != 0 || root == NONE {
        model.record_print(PRINT_NODE_PANIC_SUBSYS, b"node", b"", 0);
        return e;
    }
    // for_each_online_node(i) register_node(i).
    for &nid in online_nodes {
        let (_d, e) = register_node(model, tab, nid);
        if e != 0 {
            model.record_print(PRINT_NODE_PANIC_ADD, b"node", b"", nid as i32);
            return e;
        }
    }
    // register_memory_blocks_under_nodes().
    register_memory_blocks_under_nodes(model, tab, regions, is_node_online, zones);
    0
}
