# F.8c — /sys/devices/system subsystems: memory/node/cpu/container (2026-12-19)

## Scope

The four remaining functional driver_init members (init.c:39-42)
LIVE at the do_basic_setup stream position, on top of the F.8b
registry + device/driver core:

- subsys.rs: `subsys_system_register` (bus.c:1310-1359) —
  bus_register + bus_to_subsys + kzalloc root device +
  `dev_set_name("%s")` + PRE-SET `dev->kobj.parent` (parent_of_root)
  + `system_root_device_release` + device_register +
  `sp->dev_root = root` + the full bus_unregister rollback chain.
- memory.rs: `memory_dev_init` (memory.c:952-986) over the LIVE
  sparse present-section walk (`SectionTable::next_present`),
  sections_per_block (memory.c:959), `add_memory_block`
  (memory.c:790-828) with the `memory_block_get` dup -EEXIST leg,
  the `__add_memory_block` device shape (bus=memory_subsys, id,
  memory_block_release, dev_assign_offline),
  `early_node_zone_for_memory_block` (memory.c:716-748) over
  `PopulatedZone` (true zone indices, populated_zone filter),
  `memory_block_add_nid_early` (memory.c:763-786); panic legs ->
  print-ring records + nonzero return (payload halts: out-of-model
  detection, never a false continue).
- nodedev.rs: `node_dev_init` (node.c:995-1019) — subsys_system_
  register(node_subsys) + `register_node` (node.c:880-915,
  recorded-absent cache/CPU-link legs) +
  `register_memory_blocks_under_nodes` (node.c:840-858) over the
  LIVE memblock MEMORY region list with the node_online skip.
- cpudev.rs: `cpu_dev_init` (cpu.c:689-697) + `register_cpu`
  (cpu.c:416-444) with offline_disabled = !arch_cpu_is_hotpluggable
  (setup.c:1323-1326 `cpu > 0`, HOTPLUG_CPU=y) +
  offline = !cpu_online + cpu_to_node; `cpu_register_
  vulnerabilities` (cpu.c:673-683) get/put churn on the cpu root
  (sysfs legs recorded absent); cpu_device_release EMPTY upstream —
  slot-frees-recorded deviation (never executes at boot).
- container.rs: `container_dev_init` (container.c:34-45) —
  subsys_system_register failure pr_err, return value IGNORED
  upstream — so the payload ignores it too (print-ring gate catches).
- model.rs/devcore.rs extensions: BusType.dev_name + the `%s%u`
  dev_name leg, DeviceRec id/offline/offline_disabled,
  BusRec.dev_root, the memories/node_devices/cpus slot tables,
  sections_per_block, the `get_device_parent` BUS dev_root branch
  (core.c:3366-3374: bus_get_dev_root get/put NET-ZERO + the
  kobject_add hierarchy ref; dev->parent stays NONE), print kinds
  12-19.
- Payload (main.rs): the four init calls at the init.c:39-42
  sequence slots over LIVE boot state (MB11_OBJ_MODEL sparse walk +
  zone objects, MB5C_MEMORY regions, acpi_topology pin with the
  multi-node honest halt), panic-leg halts, and the endstate gate
  set: independent expectation derivation (nmem from the sparse
  walk, ncpu from the MADT, nnodes pinned 1 by the SRAT), 7-bus
  bus_kset want table with refcounts `3+members` + klist_devices
  walks, devices_kset FULL membership plan (plain roots under
  system_kobj refs 1+nmembers ADD-dropped vs members
   dev_root-placed refs 2
  ADD-live with generated `%s%u` names, ids, cpu0
  offline_disabled), system_kset kobj 1+4, devices_kset kobj
  6+4+members, bus_kset kobj 7+8, subsystem table counts,
  BusRec.dev_root vs position-captured root dids, memory rec
  nid/state/live + cpu rec nid/enabled.

- `rust/drivers/base/tests/system_tests.rs`: 10 cells —
  container init shape + faithful PRINT_CONTAINER_ERR render;
  subsys_register rollback leaves no residue; memory blocks over
  present sections (dev_root parenting, ADD-live, refcounts);
  dup block -EEXIST; node walk nid+zone pinning; multi-zone
  NO_ZONE + missing-block skip + offline-node skip; cpu
  hotplug/offline_disabled + vulnerability get/put balance;
  plain-root DROP vs member SET contrast; dev_root-absent
  kset-fallback regression; memory delete frees rec+refs.
- drivers-base 30/30 (6 base + 14 devcore + 10 system); workspace
  824/0; drivers-base+kobject clippy 0; fmt clean; payload clippy
  EXACTLY the 8 baseline sites.

## Derivation

docs/design/f8c-system-buses-notes.md (sequence, dev_root
hierarchy finding, zone model, gate math).

## Live gate fixes (boot verification found THREE gate-expectation
errors of the F.8b drivers-kset class; the BASE CRATE was right in
all three — host cells :166/:268/:360 prove the hierarchy refs and
m4096 proves the block-id naming):

1. Per-bus drivers_kset refcount (same fix as F.8b-ii/iii, which
   the F.8c gate copy inherited): faux = 3 (faux_driver priv kobject
   takes the kset-as-parent + kobj_kset_join pair — faux.c:247,
   bus.c:776-779, kobject.c:227-233), all other buses 1. The F.8c
   want_bus gained a 4th column consumed by the child-kset loop.
   Image cda5c78b (milestone f8c1) HALTED at `bus child kset shape`
   (the honest out-of-model halt doing its job); fixed before the
   matrix.
2. System root-device refcount: `system root device shape` expected
   refs 1, but kobject_add_internal takes kobject_get(parent) per
   member dev_root-placed under the root kobj — correct endstate
   refs = 1 + members (memory 1+nmem, node 1+nnode, cpu 1+ncpu,
   container 1). Host-verified system_tests.rs:166 (root 1+2),
   :268 (1+3), :360 (1+4); the system_kobj 1+4 gate already encoded
   the same rule at the level above.
3. GEOMETRY: memory device names use PHYSICAL block ids, not a
   dense position counter. Matrix f8c (image 0816d7f5) = 19/20:
   flag4096 halted at `member name` while flag-256/512/2048 passed.
   At 4 GiB the 3-4 GiB MMIO hole means present sections map to
   blocks 0..23 + 32..39, so the live set is memory0..23 +
   memory32..39 (upstream memory_block_id(start_section_nr),
   memory.c:172; mem->start_section_nr = block_id *
   sections_per_block, :806; base crate memory.rs:180 agrees) —
   the gate's dense (i-3) plan was wrong. Fix: the independent
   sparse-walk expectation now COLLECTS the ascending physical
   block ids (want_mem_ids) and the member plan indexes them. The
   reg-4096 leg had passed because reg boots are protocol-only —
   the flag boots are the model window (a reminder that the
   geometry matrix must be read per-leg, not per-boot).
   Smoke m4096 flag boot on `22e7479d` (milestone f8c3): 242 lines
   = the base-era flag-4096 shape, zero PANIC, `FERRINUX-MB5A: done`.

## Boot matrix (COMPLETE — f8c2 20/20)

- image: `22e7479d3fcc481994c16db95a56bb1378e444eee5e6ab70fbc80ac54d1cf42e`
  (milestone f8c3; supersedes f8c2 0816d7f5 [19/20,
  member-name gate] and f8c1 cda5c78b [halted at gate-fix 1]).
  The stack fixes from the F.8b regression (#[inline(never)] x3 +
  boot_stack 32 KiB) are re-applied on top of the F.8c payload;
  the 20-check matrix is the overflow-sensitive gate — hung/short
  streams fail check_rcu_window (first-tick watermark method:
  f8b-probe-20261219 README).
- matrix f8c (image 0816d7f5): 19/20 — the single FAIL was
  flag4096 check_rcu_window (boot halted at the member-name gate;
  preserved under matrix-f8c/ in the /tmp workspace, summarized
  here). Superseded by matrix f8c2 below.
- matrix f8c2 (image 22e7479d): **20/20 DIFF-PASS** — all 8 boots
  reached-model on the FIRST attempt (no pit retries needed); all
  4 compare_boot legs + 16 flag-window checks DIFF-PASS across
  m256/m512/m2048/m4096. Raw artifacts: matrix-f8c2/ here.
