// Ferrinux — drivers/base/memory.c memory-block devices (pinned
// v7.3.9). ≙ memory_dev_init (memory.c:952-986) + add_memory_block
// (:790-828) + __add_memory_block (:692-710) + the memory_blocks
// xarray (:79, slot table here) + memory_block_add_nid_early
// (:763-786) + early_node_zone_for_memory_block (:716-748) +
// memory_block_get/put (:722-730 via get_device/put_device).
//
// The sysfs attribute groups (memory_root_attr_groups,
// memory_memblk_attr_groups) are the recorded §4 containment
// absences; memory hotplug (.online/.offline bus ops), groups and
// altmaps are recorded obligations.
//
// Design derivation: docs/design/f8c-system-buses-notes.md §4.

use crate::devcore::DeviceInit;
use crate::model::*;
use crate::subsys::subsys_system_register;
use kobject::KobjectTable;

/// include/linux/memory.h:82 `MIN_MEMORY_BLOCK_SIZE (1UL <<
/// SECTION_SIZE_BITS)`; x86_64 SECTION_SIZE_BITS 27 (already the
/// payload sparse constants: PAGES_PER_SECTION 1<<15, PFN_SECTION_
/// SHIFT 15).
pub const SECTION_SIZE_BITS: u64 = 27;
pub const MIN_MEMORY_BLOCK_SIZE: u64 = 1 << SECTION_SIZE_BITS;
pub const PAGES_PER_SECTION: u64 = 1 << 15;
pub const PFN_SECTION_SHIFT: u64 = 15;

/// enum memory_block_state (memory.h:69-77) — pinned VALUES
/// (sysfs-visible text index).
pub const MEM_ONLINE: u8 = 0;
pub const MEM_GOING_OFFLINE: u8 = 1;
#[allow(dead_code)]
pub const MEM_OFFLINE: u8 = 2;
#[allow(dead_code)]
pub const MEM_GOING_ONLINE: u8 = 3;
#[allow(dead_code)]
pub const MEM_CANCEL_ONLINE: u8 = 4;
#[allow(dead_code)]
pub const MEM_CANCEL_OFFLINE: u8 = 5;

pub const NUMA_NO_NODE: i32 = -1;

pub const MAX_NR_ZONES: usize = 4; // DMA, DMA32, Normal, Movable (x86_64)
pub const NO_ZONE: i32 = -1;

/// ≙ `const struct bus_type memory_subsys` (memory.c:67-72).
/// .online/.offline (memory_subsys_online/_offline) = hotplug-era
/// obligations (MEMORY_HOTPLUG=n in the reference config anyway —
/// `bus->online` is read only on the sysfs `state`/`online` paths).
pub static MEMORY_SUBSYS: BusType = BusType {
    name: b"memory",
    dev_name: Some(b"memory"),
    match_fn: None, // memory_subsys has no .match (bus_match fallback -> 0? NO: bus_match without .match returns 1 — bus.c:39-45 — but NO drivers ever register on this bus at boot)
    probe: None,
    remove: None,
    driver_override: false,
};

/// ≙ `struct memory_block` (memory.h:79-...) — the modeled fields.
#[derive(Clone, Copy)]
pub struct MemoryRec {
    pub used: bool,
    pub dev: Did,
    pub start_section_nr: u64,
    pub state: u8,
    pub nid: i32,
    /// ≙ mem->zone: single intersecting populated zone index,
    /// NO_ZONE for multi-zone or unset (memory.c:763-786).
    pub zone: i32,
}

pub const ZERO_MEMORY: MemoryRec = MemoryRec {
    used: false,
    dev: NONE,
    start_section_nr: 0,
    state: 0,
    nid: NUMA_NO_NODE,
    zone: NO_ZONE,
};

/// A POPULATED zone (caller-filtered, `populated_zone()`
/// mmzone.h — managed > 0) with its TRUE zone index (the C loop
/// `for (i = 0; i < MAX_NR_ZONES; i++)` preserves i for the
/// matching_zone identity), and its span.
#[derive(Clone, Copy)]
pub struct PopulatedZone {
    pub idx: usize,
    pub start_pfn: u64,
    /// Inclusive last pfn of the span (zone_end_pfn - 1).
    pub end_pfn: u64,
}

/// ≙ `zone_intersects()` (mmzone.h:1379-1386).
pub fn zone_intersects(z: &PopulatedZone, start_pfn: u64, nr_pages: u64) -> bool {
    let last = start_pfn + nr_pages - 1;
    z.start_pfn <= last && start_pfn <= z.end_pfn
}

/// ≙ `early_node_zone_for_memory_block()` (memory.c:716-748):
/// Some(zone_idx) when exactly one populated zone intersects, None
/// when several do (or none -> None, upstream matching_zone stays
/// NULL). `zones` are the caller's POPULATED zones only (the C
/// `if (!populated_zone(zone)) continue` filter).
pub fn early_node_zone_for_memory_block(
    zones: &[PopulatedZone],
    start_section_nr: u64,
    sections_per_block: u64,
) -> Option<usize> {
    let start_pfn = start_section_nr << PFN_SECTION_SHIFT; // section_nr_to_pfn
    let nr_pages = PAGES_PER_SECTION * sections_per_block;
    let mut matching: Option<usize> = None;
    for z in zones {
        if !zone_intersects(z, start_pfn, nr_pages) {
            continue;
        }
        if matching.is_none() {
            matching = Some(z.idx);
            continue;
        }
        // "Spans multiple zones ..." -> NULL (memory.c:742-744).
        return None;
    }
    matching
}

/// ≙ the `memory_blocks` xarray lookup + `memory_block_get`
/// (memory.c:722-730: xa_load + get_device). None = not present.
pub fn memory_block_get(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    block_id: u64,
) -> Option<usize> {
    let idx = model.find_memory(block_id)?;
    model.get_device(tab, model.memories[idx].dev);
    Some(idx)
}

/// The matching `memory_block_put` (put_device may free via
/// memory_block_release when the last ref drops).
pub fn memory_block_put(model: &mut DeviceModel, tab: &mut KobjectTable, idx: usize) {
    let dev = model.memories[idx].dev;
    model.put_device(tab, dev);
}

/// ≙ `add_memory_block()` (memory.c:790-828). Returns 0 or -errno
/// (-EEXIST dup, -ENOMEM table). CONFIG_NUMA: the zone stays
/// NO_ZONE until memory_block_add_nid_early (memory.c:814-820 —
/// the !NUMA leg is compiled OUT in the reference config).
pub fn add_memory_block(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    block_id: u64,
    nid: i32,
    state: u8,
) -> i32 {
    // memory_block_get dup check (:801-804 -> -EEXIST).
    if memory_block_get(model, tab, block_id).is_some() {
        // memory_block_get took a ref; the -EEXIST path puts it.
        let idx = model.find_memory(block_id).unwrap();
        memory_block_put(model, tab, idx);
        return EEXIST;
    }
    let idx = match model.alloc_memory() {
        Some(i) => i,
        None => return ENOMEM, // kzalloc_obj(*mem)
    };
    {
        let m = &mut model.memories[idx];
        m.used = true;
        m.start_section_nr = block_id * model.sections_per_block;
        m.state = state;
        m.nid = nid;
        m.zone = NO_ZONE; // CONFIG_NUMA leg (memory.c:814)
    }
    // __add_memory_block (:692-710): dev.bus = &memory_subsys;
    // dev.id = start_section_nr / sections_per_block; release =
    // memory_block_release; dev_assign_offline(state ==
    // MEM_OFFLINE); device_register.
    let dev_id = (model.memories[idx].start_section_nr / model.sections_per_block) as u32;
    let (did, e) = model.device_register(
        tab,
        &DeviceInit {
            name: None, // bus->dev_name enumeration: "memory<id>"
            parent: NONE,
            bus: Some(&MEMORY_SUBSYS),
            class: None,
            platform: None,
            has_release: true, // memory_block_release (memory.c:101-107)
            id: dev_id,
            kobj_parent: kobject::NIL,
            offline: state == MEM_OFFLINE,
            offline_disabled: false,
        },
    );
    if e != 0 {
        model.free_memory_slot(idx); // device_register's put_device already released the device ref
        return e;
    }
    model.memories[idx].dev = did;
    // xa_store failure -> device_unregister (:703-709): the slot is
    // already visible in our table, so a successful register means
    // the "store" succeeded.
    0
}

/// ≙ `memory_block_add_nid_early()` (memory.c:763-786).
pub fn memory_block_add_nid_early(
    model: &mut DeviceModel,
    idx: usize,
    nid: i32,
    zones: &[PopulatedZone],
) {
    let m = &model.memories[idx];
    if m.nid == nid {
        return;
    }
    let first = m.nid == NUMA_NO_NODE;
    let spb = model.sections_per_block;
    let ssn = m.start_section_nr;
    let zone = if first {
        early_node_zone_for_memory_block(zones, ssn, spb).map_or(NO_ZONE, |z| z as i32)
    } else {
        NO_ZONE
    };
    model.memories[idx].zone = zone; // multi-node -> invalidate
    model.memories[idx].nid = nid;
}

/// ≙ `memory_dev_init()` (memory.c:952-986). `next_present` walks
/// the PRESENT sections (the payload's live sparse table —
/// SectionTable::next_present over the mem_section markers);
/// `system_kobj` is the system_kset kobject (the caller resolves
/// it — registry boundary). PANIC legs upstream
/// ("Memory block size not suitable", "failed to register
/// subsystem", "failed to add memory block") are returned as
/// negative errnos carrying print-ring records; the payload halts
/// (out-of-model detection, never a false success).
///
/// Returns 0 on success. `sections_per_block` (memory.c:959) is
/// computed and stored on the model.
pub fn memory_dev_init(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    system_kobj: kobject::Kid,
    mut next_present: impl FnMut(u64) -> Option<u64>,
) -> i32 {
    // :956-959 validate the block size (weak memory_block_size_
    // bytes = MIN_MEMORY_BLOCK_SIZE; the check can only fail with a
    // non-weak override — modeled constant, kept faithful).
    let block_sz = MIN_MEMORY_BLOCK_SIZE;
    if !block_sz.is_power_of_two() || block_sz < MIN_MEMORY_BLOCK_SIZE {
        model.record_print(PRINT_MEM_PANIC_SZ, b"", b"", block_sz as i32);
        return EINVAL; // payload: panic("Memory block size not suitable: 0x%lx\n")
    }
    model.sections_per_block = block_sz / MIN_MEMORY_BLOCK_SIZE;

    // :961-964 subsys_system_register -> panic leg.
    let (root, e) = subsys_system_register(model, tab, &MEMORY_SUBSYS, system_kobj);
    if e != 0 || root == NONE {
        model.record_print(PRINT_MEM_PANIC_SUBSYS, b"memory", b"", 0);
        return e;
    }

    // :973-985 the present-section walk.
    let mut block_id: u64 = u64::MAX;
    let mut nr_opt = next_present(0);
    while let Some(nr) = nr_opt {
        let spb = model.sections_per_block;
        let id = nr / spb; // memory_block_id()
        if block_id != u64::MAX && id == block_id {
            nr_opt = next_present(nr + 1);
            continue;
        }
        block_id = id;
        let e = add_memory_block(model, tab, id, NUMA_NO_NODE, MEM_ONLINE);
        if e != 0 {
            model.record_print(PRINT_MEM_PANIC_ADD, b"memory", b"", id as i32);
            return e;
        }
        nr_opt = next_present(nr + 1);
    }
    0
}
