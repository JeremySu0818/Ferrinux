// Ferrinux — drivers/base device model (pinned v7.3.9).
//
// ≙ the object stores of drivers/base: `struct device` +
// `struct device_private` (core.c), `struct subsys_private` (bus.c /
// class.c), `struct driver_private` (bus.c) and the `bus_type` /
// `device_driver` / `class` descriptions. The kobject identity of every
// object lives in the shared `KobjectTable` (rust/lib/kobject); each
// record here owns the device-model half, exactly like the C structs
// embed their `struct kobject` member. The release fns below are the
// `container_of` bridges: the kobject crate hands them (table, kid)
// and `table.owner` locates this model (safety invariant documented
// on `KobjectTable::owner`).
//
// Representation notes (docs/design/f8-kobject-base-notes.md §6/§7):
// - klists are the intrusive doubly-linked node pairs on each record
//   (≙ `knode_bus`/`knode_class`/`knode_parent`/`knode_driver`),
//   with the exact get/put membership refs of the upstream klist
//   get/put fns (klist_devices_get bus.c, klist_class_dev_get
//   class.c, klist_children_get core.c; the bus driver klist and the
//   driver device klist are `klist_init(..., NULL, NULL)` — NO
//   membership refs).
// - sysfs attributes/links/groups legs are recorded absent (the F.8a
//   §4 contract); only legs with state transitions are ported.
// - `bus_to_subsys`/`class_to_subsys` transient kset refs are
//   lookups here (net zero); the PERSISTENT bus subsys refs taken by
//   bus_add_device/bus_add_driver (bus.c:570-576/:762-766 comments)
//   are real kobject_get/put on the bus subsys kobject.

use kobject::{Kid, KobjType, KobjectTable, NIL};

/// ≙ `dev_t`-free ids into the model's slot arrays.
pub type Did = u32;
pub type Bid = u32;
pub type Cid = u32;
pub type Vid = u32;

/// ≙ NULL for the model ids.
pub const NONE: u32 = u32::MAX;

pub const NDEV: usize = 128;
pub const NBUS: usize = 24;
pub const NCLASS: usize = 24;
pub const NDRV: usize = 48;
/// memory_blocks table capacity: 64 x 128 MiB blocks (8 GiB per
/// boot section; the matrix boots 256 MiB..4 GiB = 2..32 blocks —
/// capacity overflow returns -ENOMEM LOUD like the kzalloc leg,
/// never silently).
pub const NMEM: usize = 64;
/// node_devices[] capacity for this boot model (reference boot:
/// 1 node; MAX_NUMNODES=1024 upstream, table-capped here with the
/// same loud -ENOMEM kzalloc-leg semantics).
pub const NNODE: usize = 16;
/// cpu_devices capacity — ≙ CONFIG_NR_CPUS = 64 (reference config).
pub const NCPUS: usize = 64;

pub const EBUSY: i32 = -16;
pub const EINVAL: i32 = -22;
pub const ENODEV: i32 = -19;
pub const EEXIST: i32 = -17;
pub const EPROBE_DEFER: i32 = -517;
pub const ENOMEM: i32 = -12;

/// ≙ `bus_type` (include/linux/device/bus.h) — the legs this era
//    consumes: name/match/probe/remove/driver_override. The uevent
//    env fns (platform_uevent …), shutdown, dma_configure/cleanup,
//    pm, groups and dev_name enumeration legs are sysfs/env/boot-
//    property legs recorded absent in the F.8 design note; dev_name
//    auto-numbering is the one that could reach state (dev_set_name
//    from bus->dev_name + dev->id) and every bus in this window has
//    dev_name == NULL, so the -EINVAL name leg of device_add stands.
pub struct BusType {
    pub name: &'static [u8],
    /// ≙ `.dev_name` — the SIMPLE DEVICE ENUMERATION prefix: an
    /// unnamed device on this bus is named "%s%u" (dev_name +
    /// dev->id) in device_add (core.c:3677-3679). NULL for
    /// platform/faux/auxiliary (verified literals — their devices
    /// always carry names); Some for the F.8c system subsystems
    /// (memory/node/cpu/container).
    pub dev_name: Option<&'static [u8]>,
    pub match_fn: Option<MatchFn>,
    pub probe: Option<ProbeFn>,
    pub remove: Option<RemoveFn>,
    /// ≙ `.driver_override = true` (platform_bus_type; gates the
    /// driver_override sysfs group — absent leg — and the
    /// device_match_driver_override() FIRST leg of platform_match,
    /// which keys off the per-device override string, not this flag).
    pub driver_override: bool,
}

/// ≙ `device_driver` description fields this era consumes.
/// `ids` ≙ the bus-specific id_table the match fns read
/// (platform_driver.id_table / auxiliary_driver.id_table).
pub struct DriverType {
    pub name: &'static [u8],
    pub bus: &'static BusType,
    /// ≙ `device_driver.probe` — the GENERIC fallback leg used by
    /// call_driver_probe (dd.c:626-628) only when the bus has no
    /// .probe, and the subject of the needs-updating pr_warn
    /// (driver.c:161-166). Platform/auxiliary/faux drivers leave
    /// this NULL: their driver-struct probe lives in `probe` below.
    pub dd_probe: Option<ProbeFn>,
    /// ≙ `device_driver.remove` — the generic fallback of
    /// __device_release_driver (dd.c:1352-1355) / the warning.
    pub dd_remove: Option<RemoveFn>,
    /// ≙ the BUS-SPECIFIC driver-struct probe (platform_driver.probe
    /// read by platform_probe, auxiliary_driver.probe read by
    /// auxiliary_bus_probe).
    pub probe: Option<ProbeFn>,
    /// ≙ the bus-specific driver-struct remove.
    pub remove: Option<RemoveFn>,
    pub ids: &'static [&'static [u8]],
    /// ≙ `device_driver.acpi_match_table` (the `struct
    /// acpi_device_id` array; only the `.id` strings are modelled —
    /// `.cls` class-code entries and `.driver_data` payloads live
    /// beside the table in the consumer, F.10b design §2). None ≙
    /// no table: acpi_driver_match_device takes the OF leg
    /// (bus.c:1112-1113), compiled to 0 without CONFIG_OF.
    pub acpi_ids: Option<&'static [&'static [u8]]>,
    /// ≙ `.suppress_bind_attrs` (faux_driver) — a bind/unbind-sysfs
    /// leg; recorded state: it only gates add_bind_files.
    pub suppress_bind_attrs: bool,
}

/// ≙ `struct class` (only the name leg is live until classes with
/// attributes/namespace semantics register in later units).
pub struct ClassType {
    pub name: &'static [u8],
}

/// ≙ `int (*match)(struct device *, struct device_driver *)` —
/// positive = match, 0 = no match, -EPROBE_DEFER = defer.
pub type MatchFn = fn(&DeviceModel, Did, Vid) -> i32;
/// ≙ `int (*probe)(struct device *)` / bus->probe half.
pub type ProbeFn = fn(&mut DeviceModel, &mut KobjectTable, Did) -> i32;
/// ≙ `void (*remove)(struct device *)` / bus->remove half.
pub type RemoveFn = fn(&mut DeviceModel, &mut KobjectTable, Did);

/// Model cap for `pdev->num_resources` — the largest fixture
/// consumer is the PNP0A08 host bridge at 8 entries (Bus + IO
/// windows + MEM windows). Larger arrays take the
/// `platform_device_alloc`-style -ENOMEM leg in
/// `platform_device_register` (the C `kzalloc(struct_size(pdev,
/// resource, num))` failure posture).
pub const MAX_DEV_RES: usize = 8;

/// ≙ one `struct resource` in `pdev->resource[]` as retained by
/// the platform layer: start/end/flags are the copied entry
/// (acpi_platform.c:178-191), `tree_rid` the live tree slot once
/// `insert_resource` linked it (platform.c:822) — NIL ≙
/// `r->parent == NULL` (the :812-820 routing legs never insert
/// non-mem/io types; the tree slot carries the dev_name filled at
/// :808-809, so no name is duplicated here).
#[derive(Clone, Copy)]
pub struct PlatResRec {
    pub start: u64,
    pub end: u64,
    pub flags: u64,
    pub tree_rid: resource::Rid,
}

const BLANK_PRES: PlatResRec = PlatResRec {
    start: 0,
    end: 0,
    flags: 0,
    tree_rid: resource::NIL,
};

/// One device (≙ `struct device` + its `struct device_private`;
/// the kref lives on the kobject slot).
#[derive(Clone, Copy)]
pub struct DeviceRec {
    pub used: bool,
    pub kobj: Kid,
    /// ≙ `dev->p` allocated (device_private_init / the
    /// `kfree(dev->p); dev->p = NULL` leg of device_add's error
    /// tail, core.c:3844-3846).
    pub p_live: bool,
    /// ≙ `p->dead` (kill_device, core.c:3900-3910).
    pub dead: bool,
    /// ≙ DEV_FLAG_READY_TO_PROBE (device.h:827; set in device_add
    /// core.c:3775, gates __driver_probe_device dd.c:846).
    pub ready_to_probe: bool,
    /// ≙ DEV_FLAG_CAN_MATCH (device.h:828; dev_set_can_match legs).
    pub can_match: bool,
    pub parent: Did,
    /// ≙ `dev->bus` (the raw bus_type pointer — may name a bus that
    /// was never registered; the bus_to_subsys lookup inside
    /// bus_add_device then takes the pr_err/-EINVAL leg, core.c
    /// callers/bus.c:561-566).
    pub bus: Option<&'static BusType>,
    /// ≙ `dev->class` (raw pointer semantics as above).
    pub class: Option<&'static ClassType>,
    /// ≙ `dev->driver` (device_set_driver, base.h:204).
    pub driver: Vid,
    /// ≙ `dev->id` — the bus enumeration number for the
    /// "%s%u" naming leg (core.c:3678-3679).
    pub id: u32,
    /// ≙ DEV_FLAG_OFFLINE / DEV_FLAG_OFFLINE_DISABLED
    /// (device.h:835-836, the dev_assign_* macros): set by
    /// __add_memory_block (state == MEM_OFFLINE) and register_cpu
    /// (!hotpluggable / !cpu_online).
    pub offline: bool,
    pub offline_disabled: bool,
    /// ≙ the `struct platform_device` shape (to_platform_device):
    /// pdev->name feeds platform_match. `pdev->id`: NONE ≙
    /// PLATFORM_DEVID_NONE, else the explicit id (DEVID_AUTO —
    /// the platform_devid_ida leg — is a recorded later-unit
    /// obligation; nothing allocates it in this window).
    pub platform: bool,
    pub pname: [u8; kobject::NAME_MAX],
    pub pname_len: u8,
    /// ≙ `dev->driver_override.name` ("" = unset; device_match_driver_override).
    pub override_len: u8,
    pub override_name: [u8; kobject::NAME_MAX],
    /// ≙ `ACPI_COMPANION(dev)` (the primary fwnode → `struct
    /// acpi_device`) restricted to the companion's FIRST hardware
    /// id (`acpi_device_hid`, scan.c:1388); len 0 = no companion.
    /// The companions this era carries (the fixed-button objects and
    /// acpi_create_platform_device's pdevinfo.fwnode) each consult
    /// `__acpi_match_device`'s id walk — a multi-id companion would
    /// need the full `pnp.ids` list (recorded limitation, F.10b
    /// design §3.3). Companion `status.present` is invariant-true
    /// (only present devices ever get companions here — pnpacpi's
    /// `!present` return and `acpi_default_enumeration`'s
    /// present-only enumeration), so
    /// `__acpi_match_device`'s `!status.present` early-out
    /// (bus.c:1009) needs no modeled state.
    pub acpi_hid_len: u8,
    pub acpi_hid: [u8; kobject::NAME_MAX],
    /// ≙ `pdev->num_resources` + `pdev->resource[]` — filled ONLY
    /// by `platform_device_add`'s resource loop (platform.c:
    /// 806-826) from `PlatformDeviceInit::res`; every other device
    /// keeps the blank entries (upstream: `pdev->num_resources
    /// == 0`).
    pub nres: u8,
    pub res: [PlatResRec; MAX_DEV_RES],
    /// ≙ `dev->release` set (root_device_release core.c:4338; a
    /// device with NO release takes the WARN leg of device_release).
    pub has_dev_release: bool,
    /// ≙ `dev->power.can_wakeup` (device_set_wakeup_capable,
    /// power/common.c) — set by `device_init_wakeup`
    /// (pm_wakeup.h:234; the rtc_cmos wake_setup leg).
    pub can_wakeup: bool,
    /// ≙ `dev->power.wakeup` attached (device_wakeup_enable,
    /// power/wakeup.c:325-345: wakeup_source_register under
    /// `dev_name(dev)` + device_wakeup_attach). The wakeup_source
    /// OBJECT (sysfs/debugfs visibility, event accounting) is a
    /// recorded PM-era obligation; the attach is the state edge the
    /// boot-era gates consult.
    pub wakeup_ws: bool,
    /// ≙ `p->klist_children` (this device's children list).
    pub child_head: Did,
    pub child_tail: Did,
    /// ≙ `p->knode_parent` (link in parent's children list).
    pub kn_par_next: Did,
    pub kn_par_prev: Did,
    /// ≙ `p->knode_bus` (link in bus klist_devices).
    pub kn_bus_next: Did,
    pub kn_bus_prev: Did,
    /// ≙ `p->knode_class` (link in class klist_devices).
    pub kn_cls_next: Did,
    pub kn_cls_prev: Did,
    /// ≙ `p->knode_driver` (link in driver klist_devices).
    pub kn_drv_next: Did,
    pub kn_drv_prev: Did,
    /// ≙ `faux_obj->faux_ops` (faux.c:43) — the per-device
    /// init/exit callbacks of a faux device; `None` for
    /// every non-faux device.
    pub faux_hooks: Option<crate::faux::FauxHooks>,
    /// ≙ `klist_node_attached()` (the head-vs-node comparison; see
    /// the representation note on the klist helpers).
    pub kn_bus_att: bool,
    pub kn_cls_att: bool,
    pub kn_par_att: bool,
    pub kn_drv_att: bool,
}

/// ≙ `struct subsys_private` for a bus_type (bus.c:955+).
#[derive(Clone, Copy)]
pub struct BusRec {
    pub used: bool,
    pub kobj: Kid,
    pub ksid: Kid,
    pub dev_ksid: Kid,
    pub drv_ksid: Kid,
    /// ≙ `priv->drivers_autoprobe` (set 1 at bus_register, bus.c:978).
    pub autoprobe: bool,
    /// ≙ `priv->dev_root` — populated by subsys_register
    /// (bus.c:1341, the F.8c system subsystems) or
    /// bus_register_dev_root (PCI era); consulted by
    /// bus_get_dev_root + the get_device_parent dev_root leg
    /// (core.c:3366-3374). NONE = no root device.
    pub dev_root: Did,
    pub name: [u8; kobject::NAME_MAX],
    pub name_len: u8,
    pub ty: Option<&'static BusType>,
    /// klist_devices (get/put = get_device/put_device).
    pub dev_head: Did,
    pub dev_tail: Did,
    /// klist_drivers (NULL get/put).
    pub drv_head: Vid,
    pub drv_tail: Vid,
}

/// ≙ `struct subsys_private` for a class (class.c:178+).
#[derive(Clone, Copy)]
pub struct ClassRec {
    pub used: bool,
    pub kobj: Kid,
    pub ksid: Kid,
    /// ≙ `cp->glue_dirs` — a bare kset (kset_init only, NO kobject).
    pub glue_ksid: Kid,
    pub name: [u8; kobject::NAME_MAX],
    pub name_len: u8,
    pub ty: Option<&'static ClassType>,
    /// klist_devices (klist_class_dev_get/put = get/put_device).
    pub dev_head: Did,
    pub dev_tail: Did,
}

/// ≙ `struct driver_private` (bus.c:80-86) + the driver's identity.
#[derive(Clone, Copy)]
pub struct DriverRec {
    pub used: bool,
    pub kobj: Kid,
    pub bus: Bid,
    pub name: [u8; kobject::NAME_MAX],
    pub name_len: u8,
    pub ty: Option<&'static DriverType>,
    /// ≙ `priv->klist_devices` (NULL get/put: bound devices carry no
    /// extra reference).
    pub bound_head: Did,
    pub bound_tail: Did,
    /// ≙ `priv->knode_bus` (link in bus klist_drivers).
    pub kn_bus_next: Vid,
    pub kn_bus_prev: Vid,
    /// ≙ `klist_node_attached()` (see the DeviceRec note).
    pub kn_bus_att: bool,
}

/// One recorded upstream console print from the device-core error
/// paths (dev_err/pr_err/dev_crit/WARN legs). Healthy boots produce
/// NONE (payload gate-asserts print_count == 0); a failing path
/// renders these verbatim before its halt, exactly like the C code.
#[derive(Clone, Copy)]
pub struct PrintRec {
    pub kind: u8,
    pub n1: [u8; 48],
    pub n1_len: u8,
    pub n2: [u8; 48],
    pub n2_len: u8,
    pub val: i32,
}

pub const PRINT_BUS_ADD_DEV: u8 = 1; // bus.c:561-563 pr_err unregistered bus
pub const PRINT_DEV_NO_RELEASE: u8 = 2; // core.c:2641-2643 WARN device_release
pub const PRINT_DRIVER_UPDATE: u8 = 3; // driver.c:163-165 pr_warn "needs updating"
pub const PRINT_DRIVER_DUP: u8 = 4; // driver.c:170-171 pr_err "already registered"
pub const PRINT_DRIVER_NO_BUS: u8 = 5; // driver.c:156-157 pr_err "bus was not initialized"
pub const PRINT_PROBE_FAIL: u8 = 6; // dd.c:644 dev_err "probe with driver ... failed"
pub const PRINT_DEV_NOT_READY: u8 = 7; // dd.c:846 dev_err_probe "Device not ready to probe"
pub const PRINT_AUX_WARN: u8 = 8; // auxiliary.c:511 WARN_ON(bus_register)
pub const PRINT_RESOURCES: u8 = 9; // dd.c:676 dev_crit "Resources present before probing"
pub const PRINT_F_PROBE_FAIL: u8 = 10; // driver.c "failed to create module links" / uevent attr legs — recorded, never reachable here
pub const PRINT_ALREADY_BOUND: u8 = 11; // dd.c:449-451 dev_warn "device already bound"
                                        // F.8c system-subsystem legs (memory.c/node.c/cpu.c/container.c).
pub const PRINT_MEM_PANIC_SZ: u8 = 12; // memory.c:958 panic "Memory block size not suitable"
pub const PRINT_MEM_PANIC_SUBSYS: u8 = 13; // memory.c:962 panic "failed to register subsystem"
pub const PRINT_MEM_PANIC_ADD: u8 = 14; // memory.c:980 panic "failed to add memory block"
pub const PRINT_NODE_PANIC_SUBSYS: u8 = 15; // node.c:1004 panic (register subsystem)
pub const PRINT_NODE_PANIC_ADD: u8 = 16; // node.c:1013 panic (add node)
pub const PRINT_CPU_PANIC_SUBSYS: u8 = 17; // cpu.c:691 panic "Failed to register CPU subsystem"
pub const PRINT_CPU_WARN_REGISTER: u8 = 18; // cpu.c:588 pr_warn "register_cpu %d failed (%d)"
pub const PRINT_CONTAINER_ERR: u8 = 19; // container.c:43 pr_err "%s() failed: %d"

/// The device/driver core state (drivers/base globals: core.c devices
/// bookkeeping + the bus/class/driver/device registries).
pub struct DeviceModel {
    pub devices: [DeviceRec; NDEV],
    pub buses: [BusRec; NBUS],
    pub classes: [ClassRec; NCLASS],
    pub drivers: [DriverRec; NDRV],
    /// ≙ the core.c globals this unit touches.
    pub devices_kset: Kid,
    pub bus_kset: Kid,
    pub class_kset: Kid,
    /// ≙ core.c:4216 devices_kset's kobject (virtual_device_parent's
    /// parent, NIL until devices_init).
    pub devices_kobj: Kid,
    /// ≙ `virtual_device_parent()`'s static virtual_dir (NIL until
    /// the first class device with no parent creates it).
    pub virtual_kobj: Kid,
    /// ≙ `struct device platform_bus` (platform.c:42) — the Did once
    /// platform_bus_init registered it.
    pub platform_bus: Did,
    /// ≙ `static struct device *faux_bus_root` (faux.c:32).
    pub faux_bus_root: Did,
    /// ≙ `platform_devid_ida` (platform.c:47) — the
    /// PLATFORM_DEVID_AUTO allocator.
    pub devid_ida: crate::ida::Ida,
    /// ≙ the `memory_blocks` xarray (memory.c:79) — slot table.
    pub memories: [crate::memory::MemoryRec; NMEM],
    /// ≙ `static struct node *node_devices[MAX_NUMNODES]` (node.c)
    /// — indexed by nid (reference boot: 1 node; capacity head-
    /// room, never silently overflowed — register_node would need
    /// a free slot and fail loud -ENOMEM like the kzalloc leg).
    pub node_devices: [crate::nodedev::NodeRec; NNODE],
    /// ≙ `DEFINE_PER_CPU(struct cpu, cpu_devices)` +
    /// per_cpu(cpu_sys_devices) (cpu.c:557/:437) — indexed by cpu.
    pub cpus: [crate::cpudev::CpuRec; NCPUS],
    /// ≙ `static u8 sections_per_block` (memory.c:87), computed at
    /// memory_dev_init (memory.c:959). 1 until a block-size
    /// override changes it.
    pub sections_per_block: u64,
    /// probe_count / deferred_trigger_count legs — the deferred
    /// probe list machine is a recorded later-unit obligation
    /// (async/probe_queue era); these legs only matter once the
    /// list exists.
    pub print_count: usize,
    pub prints: [PrintRec; 8],
}

const ZERO_DEV: DeviceRec = DeviceRec {
    used: false,
    kobj: NIL,
    p_live: false,
    dead: false,
    ready_to_probe: false,
    can_match: false,
    parent: NONE,
    bus: None,
    class: None,
    driver: NONE,
    id: 0,
    offline: false,
    offline_disabled: false,
    platform: false,
    pname: [0; kobject::NAME_MAX],
    pname_len: 0,
    override_len: 0,
    override_name: [0; kobject::NAME_MAX],
    acpi_hid_len: 0,
    acpi_hid: [0; kobject::NAME_MAX],
    nres: 0,
    res: [BLANK_PRES; MAX_DEV_RES],
    has_dev_release: false,
    can_wakeup: false,
    wakeup_ws: false,
    child_head: NONE,
    child_tail: NONE,
    faux_hooks: None,
    kn_par_next: NONE,
    kn_par_prev: NONE,
    kn_bus_next: NONE,
    kn_bus_prev: NONE,
    kn_cls_next: NONE,
    kn_cls_prev: NONE,
    kn_drv_next: NONE,
    kn_drv_prev: NONE,
    kn_bus_att: false,
    kn_cls_att: false,
    kn_par_att: false,
    kn_drv_att: false,
};

const ZERO_BUS: BusRec = BusRec {
    used: false,
    kobj: NIL,
    ksid: NIL,
    dev_ksid: NIL,
    drv_ksid: NIL,
    autoprobe: false,
    dev_root: NONE,
    name: [0; kobject::NAME_MAX],
    name_len: 0,
    ty: None,
    dev_head: NONE,
    dev_tail: NONE,
    drv_head: NONE,
    drv_tail: NONE,
};

const ZERO_CLASS: ClassRec = ClassRec {
    used: false,
    kobj: NIL,
    ksid: NIL,
    glue_ksid: NIL,
    name: [0; kobject::NAME_MAX],
    name_len: 0,
    ty: None,
    dev_head: NONE,
    dev_tail: NONE,
};

const ZERO_DRV: DriverRec = DriverRec {
    used: false,
    kobj: NIL,
    bus: NONE,
    name: [0; kobject::NAME_MAX],
    name_len: 0,
    ty: None,
    bound_head: NONE,
    bound_tail: NONE,
    kn_bus_next: NONE,
    kn_bus_prev: NONE,
    kn_bus_att: false,
};

const ZERO_PRINT: PrintRec = PrintRec {
    kind: 0,
    n1: [0; 48],
    n1_len: 0,
    n2: [0; 48],
    n2_len: 0,
    val: 0,
};

impl DeviceModel {
    pub const NEW: DeviceModel = DeviceModel {
        devices: [ZERO_DEV; NDEV],
        buses: [ZERO_BUS; NBUS],
        classes: [ZERO_CLASS; NCLASS],
        drivers: [ZERO_DRV; NDRV],
        devices_kset: NIL,
        bus_kset: NIL,
        class_kset: NIL,
        devices_kobj: NIL,
        virtual_kobj: NIL,
        platform_bus: NONE,
        faux_bus_root: NONE,
        devid_ida: crate::ida::Ida {
            bits: [0; crate::ida::IDA_MAX / 64],
        },
        memories: [crate::memory::ZERO_MEMORY; NMEM],
        node_devices: [crate::nodedev::ZERO_NODE; NNODE],
        cpus: [crate::cpudev::ZERO_CPU; NCPUS],
        sections_per_block: 1,
        print_count: 0,
        prints: [ZERO_PRINT; 8],
    };

    /// Adopt the F.8b-i registry's kset handles (the drivers/base
    /// globals the device core consults: devices_kset/bus_kset/
    /// class_kset and devices_kset's kobject).
    pub fn bind_registry(&mut self, reg: &crate::BaseRegistry, tab: &KobjectTable) {
        self.devices_kset = reg.devices_kset;
        self.bus_kset = reg.bus_kset;
        self.class_kset = reg.class_kset;
        self.devices_kobj = tab.krec(reg.devices_kset).map_or(NIL, |k| k.kobj);
    }

    /// Wire this model as the release-owner of the shared kobject
    /// table. SAFETY: must be called before any device/bus/class/
    /// driver/class-dir kobject is created on `tab`, and the table
    /// must not outlive the model (AGENTS unsafe invariant, the
    /// `KobjectTable::owner` contract).
    pub fn wire_owner(tab: &mut KobjectTable, model: &mut DeviceModel) {
        tab.owner = core::ptr::from_mut::<DeviceModel>(model).cast::<()>();
    }

    /// Record an upstream console print from a failure leg.
    pub fn record_print(&mut self, kind: u8, n1: &[u8], n2: &[u8], val: i32) {
        if self.print_count < self.prints.len() {
            let i = self.print_count;
            let mut rec = ZERO_PRINT;
            rec.kind = kind;
            rec.n1_len = n1.len().min(48) as u8;
            rec.n1[..rec.n1_len as usize].copy_from_slice(&n1[..rec.n1_len as usize]);
            rec.n2_len = n2.len().min(48) as u8;
            rec.n2[..rec.n2_len as usize].copy_from_slice(&n2[..rec.n2_len as usize]);
            rec.val = val;
            self.prints[i] = rec;
        }
        self.print_count += 1;
    }

    // ------------------------------------------------------------------
    // allocation
    // ------------------------------------------------------------------

    pub(crate) fn alloc_dev(&mut self) -> Did {
        for (i, d) in self.devices.iter_mut().enumerate() {
            if !d.used {
                *d = ZERO_DEV;
                d.used = true;
                return i as Did;
            }
        }
        NONE
    }

    pub fn free_dev_slot(&mut self, did: Did) {
        if let Some(d) = self.devices.get_mut(did as usize) {
            *d = ZERO_DEV;
        }
    }

    pub(crate) fn alloc_bus(&mut self) -> Bid {
        for (i, b) in self.buses.iter_mut().enumerate() {
            if !b.used {
                *b = ZERO_BUS;
                b.used = true;
                return i as Bid;
            }
        }
        NONE
    }

    pub(crate) fn alloc_class(&mut self) -> Cid {
        for (i, c) in self.classes.iter_mut().enumerate() {
            if !c.used {
                *c = ZERO_CLASS;
                c.used = true;
                return i as Cid;
            }
        }
        NONE
    }

    pub(crate) fn alloc_drv(&mut self) -> Vid {
        for (i, d) in self.drivers.iter_mut().enumerate() {
            if !d.used {
                *d = ZERO_DRV;
                d.used = true;
                return i as Vid;
            }
        }
        NONE
    }

    pub fn free_bus_slot(&mut self, bid: Bid) {
        if let Some(b) = self.buses.get_mut(bid as usize) {
            *b = ZERO_BUS;
        }
    }

    pub fn free_class_slot(&mut self, cid: Cid) {
        if let Some(c) = self.classes.get_mut(cid as usize) {
            *c = ZERO_CLASS;
        }
    }

    pub fn free_drv_slot(&mut self, vid: Vid) {
        if let Some(d) = self.drivers.get_mut(vid as usize) {
            *d = ZERO_DRV;
        }
    }

    // ------------------------------------------------------------------
    // lookups
    // ------------------------------------------------------------------

    pub fn dev(&self, did: Did) -> Option<&DeviceRec> {
        self.devices.get(did as usize).filter(|d| d.used)
    }

    pub fn bus(&self, bid: Bid) -> Option<&BusRec> {
        self.buses.get(bid as usize).filter(|b| b.used)
    }

    pub fn class(&self, cid: Cid) -> Option<&ClassRec> {
        self.classes.get(cid as usize).filter(|c| c.used)
    }

    pub fn drv(&self, vid: Vid) -> Option<&DriverRec> {
        self.drivers.get(vid as usize).filter(|d| d.used)
    }

    pub fn find_dev_by_kobj(&self, kid: Kid) -> Option<Did> {
        self.devices
            .iter()
            .position(|d| d.used && d.kobj == kid)
            .map(|i| i as Did)
    }

    pub fn find_bus_by_kobj(&self, kid: Kid) -> Option<Bid> {
        self.buses
            .iter()
            .position(|b| b.used && b.kobj == kid)
            .map(|i| i as Bid)
    }

    pub fn find_class_by_kobj(&self, kid: Kid) -> Option<Cid> {
        self.classes
            .iter()
            .position(|c| c.used && c.kobj == kid)
            .map(|i| i as Cid)
    }

    pub fn find_drv_by_kobj(&self, kid: Kid) -> Option<Vid> {
        self.drivers
            .iter()
            .position(|d| d.used && d.kobj == kid)
            .map(|i| i as Vid)
    }

    /// ≙ `bus_to_subsys()` (bus.c:60-92): kset_find_obj on bus_kset
    /// by name + to_subsys. The transient kset reference is net-zero
    /// (paired subsys_put at every caller) — recorded unmodelled per
    /// the header note; the persistent per-device/driver refs live
    /// in bus_add_device/bus_add_driver.
    pub fn bus_to_subsys(&self, tab: &KobjectTable, name: &[u8]) -> Option<Bid> {
        if self.bus_kset == NIL {
            return None;
        }
        // kset_find_obj walks the kset list (insertion order).
        let mut cur = tab.ksets[self.bus_kset as usize].list_next;
        while cur != kobject::HEAD {
            if tab.slots[cur as usize].used && name_eq(tab.name(cur), name) {
                if let Some(bid) = self.find_bus_by_kobj(cur) {
                    return Some(bid);
                }
            }
            cur = tab.slots[cur as usize].entry_next;
        }
        None
    }

    /// ≙ `class_to_subsys()` (class.c:42-64): same shape on
    /// class_kset; a NULL class or missing class_kset is NULL.
    pub fn class_to_subsys(
        &self,
        tab: &KobjectTable,
        class: Option<&'static ClassType>,
    ) -> Option<Cid> {
        let cls = class?;
        if self.class_kset == NIL {
            return None;
        }
        let mut cur = tab.ksets[self.class_kset as usize].list_next;
        while cur != kobject::HEAD {
            if tab.slots[cur as usize].used {
                if let Some(cid) = self.find_class_by_kobj(cur) {
                    if matches!(self.classes[cid as usize].ty, Some(t) if core::ptr::eq(t, cls)) {
                        return Some(cid);
                    }
                }
            }
            cur = tab.slots[cur as usize].entry_next;
        }
        None
    }

    /// ≙ `bus_to_subsys()` with a bus_type POINTER (the C form —
    /// kset_find_obj by bus->name then to_subsys; equivalent).
    pub fn bus_to_subsys_ty(&self, tab: &KobjectTable, ty: &'static BusType) -> Option<Bid> {
        self.bus_to_subsys(tab, ty.name)
            .filter(|bid| matches!(self.buses[*bid as usize].ty, Some(t) if core::ptr::eq(t, ty)))
    }

    /// ≙ `bus_is_registered()` (bus.c:1449-1459): a live
    /// subsys_private exists for this bus_type.
    pub fn bus_is_registered(&self, ty: &'static BusType) -> bool {
        self.buses
            .iter()
            .any(|b| b.used && matches!(b.ty, Some(t) if core::ptr::eq(t, ty)))
    }

    /// ≙ `bus_find`/name scan of a bus's drivers_kset — the
    /// `driver_find()` core (bus.c:1423-1443): kset_find_obj
    /// (name, get_unless_zero, immediately put) → to_driver.
    pub fn driver_find(&self, tab: &KobjectTable, name: &[u8], bus: Bid) -> Option<Vid> {
        let sp = self.bus(bus)?;
        let mut cur = tab.ksets[sp.drv_ksid as usize].list_next;
        while cur != kobject::HEAD {
            if tab.slots[cur as usize].used && name_eq(tab.name(cur), name) {
                return self.find_drv_by_kobj(cur);
            }
            cur = tab.slots[cur as usize].entry_next;
        }
        None
    }

    // ------------------------------------------------------------------
    // kref helpers (device.h get_device/put_device = kobject
    // get/put on dev->kobj; NULL-safe)
    // ------------------------------------------------------------------

    pub fn get_device(&self, tab: &mut KobjectTable, did: Did) {
        if let Some(d) = self.dev(did) {
            let k = d.kobj;
            tab.kobject_get(k);
        }
    }

    /// put_device (core.c:3882-3888): may drive the release bridge,
    /// which frees the DeviceRec + kobject slot.
    pub fn put_device(&self, tab: &mut KobjectTable, did: Did) {
        if let Some(d) = self.dev(did) {
            let k = d.kobj;
            tab.kobject_put(k);
        }
    }

    // ------------------------------------------------------------------
    // F.8c system-subsystem tables
    // ------------------------------------------------------------------

    /// ≙ xa_alloc-style: first free memory slot (kzalloc failure
    /// leg of add_memory_block -> -ENOMEM).
    pub fn alloc_memory(&mut self) -> Option<usize> {
        self.memories.iter().position(|m| !m.used)
    }

    /// ≙ `xa_load(&memory_blocks, block_id)` — block_id derived
    /// from start_section_nr / sections_per_block (memory.c's
    /// block identity).
    pub fn find_memory(&self, block_id: u64) -> Option<usize> {
        let spb = self.sections_per_block.max(1);
        (0..NMEM)
            .find(|&i| self.memories[i].used && self.memories[i].start_section_nr / spb == block_id)
    }

    pub fn free_memory_slot(&mut self, idx: usize) {
        self.memories[idx] = crate::memory::ZERO_MEMORY;
    }

    /// The release-bridge helper: the memory rec owning a device,
    /// if any (≙ memory_block_release's container_of).
    pub fn find_memory_by_dev(&self, did: Did) -> Option<usize> {
        (0..NMEM).find(|&i| self.memories[i].used && self.memories[i].dev == did)
    }

    /// node_devices[nid] free-slot allocation ≙ kzalloc(struct
    /// node) — None on capacity failure (-ENOMEM leg).
    pub fn alloc_node_slot(&mut self, nid: u32) -> Option<()> {
        if (nid as usize) < NNODE && !self.node_devices[nid as usize].used {
            Some(())
        } else {
            None
        }
    }

    // ------------------------------------------------------------------
    // klists
    // ------------------------------------------------------------------

    /// ≙ `klist_add_tail` + `klist_devices_get` (get_device): insert
    /// a device into a bus's klist_devices.
    pub fn bus_klist_add_dev(&mut self, bid: Bid, did: Did) {
        {
            let tail = self.buses[bid as usize].dev_tail;
            if tail != NONE {
                self.devices[tail as usize].kn_bus_next = did;
            } else {
                self.buses[bid as usize].dev_head = did;
            }
            self.buses[bid as usize].dev_tail = did;
            let d = &mut self.devices[did as usize];
            d.kn_bus_att = true;
            d.kn_bus_next = NONE;
            d.kn_bus_prev = tail;
        }
    }

    pub fn bus_klist_del_dev(&mut self, bid: Bid, did: Did) {
        let (n, p) = {
            let d = &self.devices[did as usize];
            (d.kn_bus_next, d.kn_bus_prev)
        };
        if p == NONE {
            self.buses[bid as usize].dev_head = n;
        } else {
            self.devices[p as usize].kn_bus_next = n;
        }
        if n == NONE {
            self.buses[bid as usize].dev_tail = p;
        } else {
            self.devices[n as usize].kn_bus_prev = p;
        }
        let d = &mut self.devices[did as usize];
        d.kn_bus_att = false;
        d.kn_bus_next = NONE;
        d.kn_bus_prev = NONE;
    }

    /// ≙ bus klist_drivers (klist_init NULL,NULL — no refs).
    pub fn bus_klist_add_drv(&mut self, bid: Bid, vid: Vid) {
        let tail = self.buses[bid as usize].drv_tail;
        if tail != NONE {
            self.drivers[tail as usize].kn_bus_next = vid;
        } else {
            self.buses[bid as usize].drv_head = vid;
        }
        self.buses[bid as usize].drv_tail = vid;
        let v = &mut self.drivers[vid as usize];
        v.kn_bus_att = true;
        v.kn_bus_next = NONE;
        v.kn_bus_prev = tail;
    }

    pub fn bus_klist_del_drv(&mut self, bid: Bid, vid: Vid) {
        let (n, p) = {
            let v = &self.drivers[vid as usize];
            (v.kn_bus_next, v.kn_bus_prev)
        };
        if p == NONE {
            self.buses[bid as usize].drv_head = n;
        } else {
            self.drivers[p as usize].kn_bus_next = n;
        }
        if n == NONE {
            self.buses[bid as usize].drv_tail = p;
        } else {
            self.drivers[n as usize].kn_bus_prev = p;
        }
        let v = &mut self.drivers[vid as usize];
        v.kn_bus_att = false;
        v.kn_bus_next = NONE;
        v.kn_bus_prev = NONE;
    }

    /// ≙ class klist_devices + klist_class_dev_get (get_device).
    pub fn class_klist_add_dev(&mut self, cid: Cid, did: Did) {
        let tail = self.classes[cid as usize].dev_tail;
        if tail != NONE {
            self.devices[tail as usize].kn_cls_next = did;
        } else {
            self.classes[cid as usize].dev_head = did;
        }
        self.classes[cid as usize].dev_tail = did;
        let d = &mut self.devices[did as usize];
        d.kn_cls_att = true;
        d.kn_cls_next = NONE;
        d.kn_cls_prev = tail;
    }

    pub fn class_klist_del_dev(&mut self, cid: Cid, did: Did) {
        let (n, p) = {
            let d = &self.devices[did as usize];
            (d.kn_cls_next, d.kn_cls_prev)
        };
        if p == NONE {
            self.classes[cid as usize].dev_head = n;
        } else {
            self.devices[p as usize].kn_cls_next = n;
        }
        if n == NONE {
            self.classes[cid as usize].dev_tail = p;
        } else {
            self.devices[n as usize].kn_cls_prev = p;
        }
        let d = &mut self.devices[did as usize];
        d.kn_cls_att = false;
        d.kn_cls_next = NONE;
        d.kn_cls_prev = NONE;
    }

    /// ≙ parent p->klist_children + klist_children_get (get_device).
    pub fn children_klist_add(&mut self, parent: Did, did: Did) {
        let tail = self.devices[parent as usize].child_tail;
        if tail != NONE {
            self.devices[tail as usize].kn_par_next = did;
        } else {
            self.devices[parent as usize].child_head = did;
        }
        self.devices[parent as usize].child_tail = did;
        let d = &mut self.devices[did as usize];
        d.kn_par_att = true;
        d.kn_par_next = NONE;
        d.kn_par_prev = tail;
    }

    pub fn children_klist_del(&mut self, parent: Did, did: Did) {
        let (n, p) = {
            let d = &self.devices[did as usize];
            (d.kn_par_next, d.kn_par_prev)
        };
        if p == NONE {
            self.devices[parent as usize].child_head = n;
        } else {
            self.devices[p as usize].kn_par_next = n;
        }
        if n == NONE {
            self.devices[parent as usize].child_tail = p;
        } else {
            self.devices[n as usize].kn_par_prev = p;
        }
        let d = &mut self.devices[did as usize];
        d.kn_par_att = false;
        d.kn_par_next = NONE;
        d.kn_par_prev = NONE;
    }

    /// ≙ driver priv->klist_devices (NULL get/put) — driver_bound's
    /// `klist_add_tail(&dev->p->knode_driver, &dev->driver->p->klist_devices)`.
    pub fn bound_klist_add(&mut self, vid: Vid, did: Did) {
        let tail = self.drivers[vid as usize].bound_tail;
        if tail != NONE {
            self.devices[tail as usize].kn_drv_next = did;
        } else {
            self.drivers[vid as usize].bound_head = did;
        }
        self.drivers[vid as usize].bound_tail = did;
        let d = &mut self.devices[did as usize];
        d.kn_drv_att = true;
        d.kn_drv_next = NONE;
        d.kn_drv_prev = tail;
    }

    pub fn bound_klist_del(&mut self, vid: Vid, did: Did) {
        let (n, p) = {
            let d = &self.devices[did as usize];
            (d.kn_drv_next, d.kn_drv_prev)
        };
        if p == NONE {
            self.drivers[vid as usize].bound_head = n;
        } else {
            self.devices[p as usize].kn_drv_next = n;
        }
        if n == NONE {
            self.drivers[vid as usize].bound_tail = p;
        } else {
            self.devices[n as usize].kn_drv_prev = p;
        }
        let d = &mut self.devices[did as usize];
        d.kn_drv_att = false;
        d.kn_drv_next = NONE;
        d.kn_drv_prev = NONE;
    }

    /// ≙ `device_set_driver_override()` (device.h:883-886) — the
    /// state half of the sysfs `driver_override` store (the sysfs
    /// file itself is the recorded absent leg); platform_match's
    /// device_match_driver_override() leg reads this.
    pub fn device_set_driver_override(&mut self, did: Did, name: &[u8]) {
        let d = &mut self.devices[did as usize];
        let n = name.len().min(kobject::NAME_MAX);
        d.override_name[..n].copy_from_slice(&name[..n]);
        d.override_len = n as u8;
    }

    pub fn dev_kobj(&self, did: Did) -> Kid {
        self.dev(did).map_or(NIL, |d| d.kobj)
    }
}

/// Name equality (the kobject table's byte compare is private; the
/// device core compares device names as raw bytes throughout, e.g.
/// strcmp(pdev->name, drv->name)).
pub fn name_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b.iter()).all(|(x, y)| x == y)
}

// ------------------------------------------------------------------
// ktypes (the release bridges)
// ------------------------------------------------------------------

/// ≙ `device_ktype` (core.c:2665-2670): release = device_release.
/// sysfs_ops/namespace/get_ownership are sysfs legs (§4).
pub static DEVICE_KTYPE: KobjType = KobjType {
    name: "device",
    release: Some(device_release_bridge),
};

/// ≙ `bus_ktype` (bus.c:216-219): release = bus_release (kfree of
/// the subsys_private — the kset+kobject storage in our table).
pub static BUS_KTYPE: KobjType = KobjType {
    name: "bus",
    release: Some(bus_release_bridge),
};

/// ≙ `class_ktype` (class.c:123-127): release = class_release
/// (class.c:95-107: class_release companion + lockdep key +
/// kfree(cp)).
pub static CLASS_KTYPE: KobjType = KobjType {
    name: "class",
    release: Some(class_release_bridge),
};

/// ≙ `driver_ktype` (bus.c:142-145): release = driver_release
/// (kfree(priv)).
pub static DRIVER_KTYPE: KobjType = KobjType {
    name: "driver",
    release: Some(driver_release_bridge),
};

/// ≙ `class_dir_ktype` (core.c:3285-3289): release =
/// class_dir_release (kfree(dir)).
pub static CLASS_DIR_KTYPE: KobjType = KobjType {
    name: "class_dir",
    release: Some(class_dir_release_bridge),
};

/// SAFETY (all bridges): `tab.owner` points to the live DeviceModel
/// that created every kobject carrying these ktypes (the
/// `wire_owner` invariant above); a null/violated owner halts loudly
/// rather than mis-freeing (AGENTS unsafe rule).
unsafe fn model_of<'a>(tab: &KobjectTable) -> &'a mut DeviceModel {
    let p = tab.owner as *mut DeviceModel;
    assert!(
        !p.is_null(),
        "drivers-base ktype release with unowned kobject table"
    );
    &mut *p
}

/// ≙ `device_release()` (core.c:2616-2646): devres_release_all +
/// kfree maps (devres absent, recorded); the dev->release /
/// dev->type->release / dev->class->dev_release dispatch (only the
/// has_dev_release / NONE-release legs exist in this unit —
/// device_type cpu/memory arrive with F.8c); kfree(dev->p).
fn device_release_bridge(tab: &mut KobjectTable, kid: Kid) {
    let model = unsafe { model_of(tab) };
    let Some(did) = model.find_dev_by_kobj(kid) else {
        panic!("device_release on a non-device kobject");
    };
    let has_release = model.devices[did as usize].has_dev_release;
    let pname_len = model.devices[did as usize].pname_len as usize;
    let pname = model.devices[did as usize].pname;
    if !has_release {
        // core.c:2641-2643 WARN "Device '%s' does not have a
        // release() function, it is broken and must be fixed." —
        // upstream leaks the device struct; the table model frees
        // the slot (recorded: unreachable on every healthy path,
        // it is the broken-driver leg).
        model.record_print(PRINT_DEV_NO_RELEASE, &pname[..pname_len], b"", 0);
    }
    // root_device_release (kfree(to_root_device)) and
    // platform_device_release (kfree(pa)) both free the WHOLE
    // object including dev->p — the same shape here. F.8c: the
    // memory_block/node/cpu WRAPPER objects are embedded with the
    // device (container_of), so releasing the device frees the
    // wrapper — memory_block_release even WARNs on a live altmap
    // (memory.c:101-107, altmaps recorded absent).
    if let Some(mi) = model.find_memory_by_dev(did) {
        model.free_memory_slot(mi);
    }
    for nid in 0..NNODE {
        if model.node_devices[nid].used && model.node_devices[nid].dev == did {
            model.node_devices[nid] = crate::nodedev::ZERO_NODE;
        }
    }
    for ci in 0..NCPUS {
        if model.cpus[ci].used && model.cpus[ci].dev == did {
            model.cpus[ci] = crate::cpudev::ZERO_CPU;
        }
    }
    model.free_dev_slot(did);
    tab.free_slot(kid);
}

/// ≙ `bus_release()` (bus.c:190-213 area: kfree of the priv's
/// dirs + kfree(priv)); the drivers/devices ksets are already
/// kset_unregister'd by bus_unregister before the final put.
fn bus_release_bridge(tab: &mut KobjectTable, kid: Kid) {
    let model = unsafe { model_of(tab) };
    let Some(bid) = model.find_bus_by_kobj(kid) else {
        panic!("bus_release on a non-bus kobject");
    };
    let ksid = model.buses[bid as usize].ksid;
    model.free_bus_slot(bid);
    tab.free_kset_rec(ksid);
    tab.free_slot(kid);
}

/// ≙ `class_release()` (class.c:95-107).
fn class_release_bridge(tab: &mut KobjectTable, kid: Kid) {
    let model = unsafe { model_of(tab) };
    let Some(cid) = model.find_class_by_kobj(kid) else {
        panic!("class_release on a non-class kobject");
    };
    let (ksid, glue) = (
        model.classes[cid as usize].ksid,
        model.classes[cid as usize].glue_ksid,
    );
    model.free_class_slot(cid);
    tab.free_kset_rec(ksid);
    if glue != NIL {
        tab.free_kset_rec(glue);
    }
    tab.free_slot(kid);
}

/// ≙ `driver_release()` (bus.c:126-140: kfree(priv)).
fn driver_release_bridge(tab: &mut KobjectTable, kid: Kid) {
    let model = unsafe { model_of(tab) };
    let Some(vid) = model.find_drv_by_kobj(kid) else {
        panic!("driver_release on a non-driver kobject");
    };
    model.free_drv_slot(vid);
    tab.free_slot(kid);
}

/// ≙ `class_dir_release()` (core.c:3273-3277): kfree(dir).
fn class_dir_release_bridge(tab: &mut KobjectTable, kid: Kid) {
    // A class_dir is a bare dynamic object (kzalloc(class_dir) —
    // just the kobject slot).
    tab.free_slot(kid);
}

// ------------------------------------------------------------------
// kset uevent filters (device.h kset_uevent_ops legs)
// ------------------------------------------------------------------

/// ≙ `dev_uevent_filter()` (core.c:2673-2686): only device_ktype
/// kobjects whose device has a bus or a class pass.
pub fn dev_uevent_filter(tab: &KobjectTable, kid: Kid) -> bool {
    let Some(s) = tab.slot(kid) else { return false };
    let is_device = matches!(s.ktype, Some(t) if core::ptr::eq(t, &DEVICE_KTYPE));
    if !is_device {
        return false;
    }
    if tab.owner.is_null() {
        return false; // no model wired -> the filter can only drop
    }
    let model = unsafe { &*(tab.owner as *const DeviceModel) };
    match model.find_dev_by_kobj(kid) {
        Some(did) => {
            model.devices[did as usize].bus.is_some() || model.devices[did as usize].class.is_some()
        }
        None => false,
    }
}

/// ≙ `bus_uevent_filter()` (bus.c:221-227): only bus_ktype
/// kobjects pass (the bus subsys ksets inside bus_kset).
pub fn bus_uevent_filter(tab: &KobjectTable, kid: Kid) -> bool {
    matches!(tab.slot(kid).and_then(|s| s.ktype), Some(t) if core::ptr::eq(t, &BUS_KTYPE))
}
