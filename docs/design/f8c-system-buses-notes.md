# F.8c — the /sys/devices/system subsystems (memory/node/cpu/container)

Derived from the pinned upstream (linux v7.3.9 @
/home/jeremy/ferrinux-ref/linux) and the LIVE payload state. Records
the derivation BEFORE implementation (functional-first track).

## 1. Sequence slots (drivers/base/init.c:22-46)

After auxiliary_bus_init: `memory_dev_init(); node_dev_init();
cpu_dev_init(); container_dev_init();` — all four land inside
f8b_driver_init AFTER the F.8b-ii/iii members. The earlier slots
stay recorded obligations at their exact positions: bdi_init
(writeback era; NO boot log), devtmpfs_init (fs era; the golden
L153 "devtmpfs: initialized" window stays with its legacy capture
until the fs era re-earns it).

Reference config (docs pins: builds/defconfig-20261217T021654Z):
NUMA=y, SMP=y, HOTPLUG_CPU=y, SPARSEMEM(+VMEMMAP)=y,
GENERIC_CPU_DEVICES=y, GENERIC_CPU_VULNERABILITIES=y,
MEMORY_HOTPLUG=n, OF unset. Harness boot: q35, -m 2048, -smp 4.

## 2. Shared mechanism: subsys_system_register (bus.c:1310-1393)

`subsys_register(subsys, groups, parent_of_root)` = bus_register +
bus_to_subsys + kzalloc device, dev_set_name("%s", subsys->name),
**dev->kobj.parent = parent_of_root PRE-SET**, release =
system_root_device_release (kfree), device_register; sp->dev_root =
dev. Error chain: bus_unregister on every leg.
`subsys_system_register(subsys, groups)` -> parent =
&system_kset->kobj.

device_add interaction (core.c:3684-3701): get_device_parent(class
NULL, dev->parent NULL) returns NULL glue, so `if (kobj)
dev->kobj.parent = kobj` does NOT clobber the pre-set parent;
kobject_add(&kobj, &system_kobj, NULL) -> kobject_get(system_kobj)
+1 and kobj_kset_join(devices_kset) +1 (kset from
device_initialize). So the root devices are devices_kset members
whose PARENT is the system kset kobject — the payload registry gate
must expect the four new buses in bus_kset, four root devices under
system_kobj, and devices_kset refcount +1 each from the joins (the
pre-set-parent devices take NO devices_kobj parent-get, unlike the
fallback-leg plain devices).

## 3. container_dev_init (container.c:34-45) — smallest leg

subsys_system_register(&container_subsys, NULL); failure pr_err
"%s() failed: %d\n" (NOT panic — upstream continues; ours prints +
gate-diverges, faithful value, gate halts since the endstate dies).
container_subsys: .name/.dev_name "container" (bus.c registers it
as a bus_kset member — BUS_KTYPE, ADD uevent passes
bus_uevent_filter; drivers_autoprobe defaults 1 at bus_register
bus.c:977 — same as the F.8b-ii/iii buses, already host-pinned).
No devices attach at boot (pnp devices arrive F.10).

## 4. memory_dev_init (memory.c:952-986)

- block_sz = memory_block_size_bytes() (weak =
  MIN_MEMORY_BLOCK_SIZE = 128 MiB @ x86_64: PAGES_PER_SECTION
  1<<15, PFN_SECTION_SHIFT 15, MAX_PHYSMEM_BITS 46 — ALREADY the
  payload's sparse.rs constants); panic "Memory block size not
  suitable: 0x%lx\n" if !pow2 || < MIN.
- sections_per_block = block_sz / MIN = **1** — one block per
  present section.
- subsys_system_register(&memory_subsys, memory_root_attr_groups)
  -> panic "%s() failed to register subsystem: %d\n". Root device
  "memory".
- for_each_present_section_nr(0, nr) (memory_hotplug.h — walks
  mem_sections up to __highest_present_section_nr; the payload
  sparse table ALREADY provides the present-marked walk + the
  highest pin) skipping blocks already covered; add_memory_block(
  block_id, NUMA_NO_NODE, MEM_ONLINE, NULL, NULL) -> panic "%s()
  failed to add memory block: %d\n".
- add_memory_block (memory.c:790-828): duplicate -> -EEXIST;
  kzalloc; start_section_nr = block_id * sections_per_block;
  state; nid = NUMA_NO_NODE; with CONFIG_NUMA the zone stays NULL
  here (set later via memory_block_add_nid_early);
  __add_memory_block (:692-709): dev.bus = &memory_subsys, dev.id =
  start_section_nr / sections_per_block (=> device named
  "memory<id>" via bus->dev_name enumeration in device_add),
  release = memory_block_release, groups (sysfs-record absent),
  device_register; xa_store failure -> device_unregister (the xarray
  = our memory_blocks table).
- For -m 2048: present sections cover RAM up to the e820 top —
  blocks "memory0".."memoryN" (16 for 2 GiB; the holes BELOW
  128 MiB: present-section coverage comes from memory_present over
  the memblock MEMORY regions ALREADY modeled — the walk is the
  payload's, NOT recomputed).
- MEM_ONLINE devices: `dev_assign_offline(dev, state ==
  MEM_OFFLINE)` -> offline=false; cpu/memory devices carry the
  two bools (upstream bitfields) — add to DeviceRec.

## 5. node_dev_init (node.c:995-1019)

- subsys_system_register(&node_subsys, cpu_root_attr_groups) ->
  panic on failure. Root device "node".
- for_each_online_node(i) register_node(i) (node.c:880-915):
  kzalloc struct node; dev.id = nid, bus = &node_subsys, release =
  node_device_release (kfree), groups (attrs sysfs-absent record);
  device_register + put-on-error (kfree path — our release frees
  the slot); node_devices[nid] = node. hugetlb/compaction/
  reclaim_register_node + node_init_caches = RECORDED absent legs
  (their subsystems have not landed; honest obligation entries in
  08).
- register_memory_blocks_under_nodes (node.c:840-858): walk the
  memblock MEMORY regions (payload has the LIVE region list +
  region nodes): start/end block ids; skip !node_online(nid);
  memory_block_get (xa_load + get_device — ref transfer!) ->
  memory_block_add_nid_early(mem, nid) (nid transition + zone
  logic: single-node machine -> zone =
  early_node_zone_for_memory_block — zone INTERSECTION needs the
  zone span state (present in the payload F.4 zone model); if the
  block intersects exactly one populated zone -> that zone, multi
  -> NULL) + do_register_memory_block_under_node (BOTH DIRECTIONS
  of the sysfs link = sysfs-record absent — no model effect, the
  dev_err_ratelimited legs absent too; the memory_block_put
  balances the get) — so under our model the walk's OBSERVABLE
  effect is mem->nid transitions NUMA_NO_NODE -> 0 per block.
- -smp 4 single-node: node_devices[0], "node0" on node_subsys.

## 6. cpu_dev_init (cpu.c:689-697)

- subsys_system_register(&cpu_subsys, cpu_root_attr_groups) ->
  panic("Failed to register CPU subsystem"). Root device "cpu".
- cpu_dev_register_generic (:580-592): for_each_present_cpu ->
  arch_register_cpu (weak, :560-568): c = per_cpu cpu_devices;
  c->hotpluggable = arch_cpu_is_hotpluggable (x86:
  arch/x86/kernel/smpboot.c `return cpu > 0;`); register_cpu
  (:416-444): node_id = cpu_to_node(num); dev.id = num, bus =
  &cpu_subsys, release = cpu_device_release; offline_disabled =
  !hotpluggable; offline = !cpu_online(num); groups
  common/hotplugable (attrs sysfs-absent); device_register
  (failure put_device + pr_warn "register_cpu %d failed (%d)\n"
  unless -EPROBE_DEFER); per_cpu cpu_sys_devices = &c->dev (payload
  cpu->device map); register_cpu_under_node (sysfs link pair —
  recorded absent); dev_pm_qos_expose_latency_limit (PM era —
  recorded obligation); set_cpu_enabled(num, true) (cpu maps state
  — the payload's per-cpu enabled bits).
- cpu_register_vulnerabilities (:673-683, GENERIC_CPU_VULNERABILITIES
  =y): bus_get_dev_root(&cpu_subsys) (+1/-1 on the root device via
  get_device/put_device — REAL refcount churn, gate-visible), then
  sysfs_create_group(vulnerabilities) — sysfs-record absent; the
  pr_err("Unable to register CPU vulnerabilities\n") fires only on
  group failure.
- cpu_subsys: .name/.dev_name "cpu" -> devices "cpu0".."cpu3"
  (present == online == 4 at this point — the payload's pinned
  topology state).
- cpu_hotpluged CPU sysfs online/offline machinery, cpu_subsys_online/
  _offline = hotplug-era obligations (HOTPLUG_CPU=y but no offline
  at boot).

## 7. Verification plan

- Host cells (drivers-base): subsys_system_register shape (pre-set
  parent survives, sp->dev_root set, devices_kset join + system_kobj
  parent-ref counts, rollback on device_register failure =
  bus_unregister full teardown residue); memory block enumeration
  over a mock present-section table (dup -EEXIST, name "memory<id>",
  state MEM_ONLINE -> !offline, walk skip logic for shared blocks);
  register_node + register_memory_blocks_under_nodes over a mock
  region list (nid transition, get/put balance); cpu devices
  (hotpluggable cpu>0 -> offline_disabled flags, enabled bits,
  vulnerabilities get/put net-zero); container minimal shape.
- Payload endstate gates at the driver_init position: bus_kset now
  7 members (faux, platform, auxiliary, memory, node, cpu,
  container) each with devices+drivers ksets; 4 root devices under
  system_kobj (names, parent, refs); devices_kset membership:
  root-device joins (+1 each on devices_kset kobj WITHOUT parent-
  get) vs the two plain devices (unchanged); memory<0..15>/node0/
  cpu0..3 devices on their bus root devices (bus->dev_name
  enumeration naming — a NEW device_add leg: "%s%u" dev_name+id);
  model shape counts + events()==0; print ring 0.
- Stream must stay byte-identical (239 lines) — zero success-path
  printks in all four members.

## 8. Recorded obligations from this unit (08 inventory)

bdi_init(noop_backing_dev_info) slot (writeback era); devtmpfs_init
(fs era, keeps its golden window); hugetlb/compaction/reclaim_
register_node + node_init_caches; dev_pm_qos cpu latency leg; cpu
hotplug online/offline; sysfs attribute groups + link pairs on all
system devices (fs/sysfs era re-earn — already the §4 containment
record); memory_block zone assignment uses the F.4 zone span state;
xarray memory_blocks = slot table.

## 9. Implementation status (WIP, untracked drafts — do not count
as complete until wired, compiled, tested and gate-verified)

* Drafted (NOT yet in lib.rs, NOT compiled): src/subsys.rs
  (subsys_system_register), src/memory.rs (memory_dev_init +
  add_memory_block + zone-intersect + MemoryRec), src/nodedev.rs
  (node_dev_init + register_node + register_memory_blocks_under_
  nodes), src/cpudev.rs (cpu_dev_init + register_cpu +
  vulnerabilities get/put), src/container.rs.
* CRITICAL wiring finding (missed by the F.8b get_device_parent
  tail — no F.8b bus had a dev_root): core.c:3366-3374 parents
  bus devices WITHOUT a device-parent on `bus_get_dev_root`
  (get/put NET-ZERO on the root device ref, kobj parent = root
  kobj -> kobject_add takes the +1 hierarchy ref per child).
  dev->parent STAYS NULL => NO children-klist, NO parent-device
  get for memory/cpu/node members.
* Required shared-file edits at wiring time (AFTER the F.8b-ii/iii
  commit, coherent F.8c commit): model.rs (BusType.dev_name;
  DeviceRec id/offline/offline_disabled + DeviceInit id/kobj_
  parent/offline/offline_disabled; BusRec.dev_root; memories/
  node_devices/cpus tables + alloc/find/free; sections_per_block;
  PRINT_* kinds 12-19 with the 4-arg record_print signature);
  devcore.rs (get_device_parent dev_root branch; device_add
  naming leg "%s%u" via bus->dev_name + decimal id); the device
  ktype release bridge frees the MemoryRec/NodeRec/CpuRec slot
  (or explicit frees at add-failure sites — pick ONE and pin);
  faux/platform/auxiliary BusType literals + test make_bus.
* Endstate-gate math (2 GiB boot, 4 cpus, node 0):
  devices_kset kobj = 6 (F.8b) + 4 root joins + (Nmem+1+4) child
  joins; system_kset kobj = 1 + 4 root parent-gets + Nmem/Ncpu/
  Nnode child refs live on the ROOT DEVICE kobjs (1 + children);
  bus subsys kobjs = 3 + members; uevent ADD flags: SET for every
  BUS device (filter passes bus != NULL — memory<N>/cpu<N>/node0),
  DROPPED for the root devices (plain, no bus/class); events()==0;
  Nmem derived LIVE from the sparse walk (16 @ 2GiB, 8 @ 1GiB...
  never hardcoded — the matrix boots 256/512/2048/4096 variants).
* Input sources resolved: memblock region nids = ALL 0 (SRAT
  single-domain pin, NUMA_MEMBLKS=y upstream — payload Regions are
  address-only, caller passes nid 0); zone spans from the F.4
  ZoneSpans (zone_start/zone_spanned, populated = spanned > 0);
  present-section walk from SectionTable::next_present over the
  payload's live sparse arena; cpu present/online = the smpbringup
  pin (== 4, == 4); NR_CPUS = 64 (table cap).
