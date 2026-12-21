- **F.8 — device/driver model core** (rust/drivers/base):
  kobject/kset/class/bus/driver/device, probe/bind lifecycle —
  prerequisite for the device-era announcement replacements.
  **F.8a LANDED 2026-12-19** (new crate rust/lib/kobject — the full
  lib/kobject.c lifecycle state machine + the kobject_uevent state-
  flag subset, 17 host cells; payload ksysfs_init runs the REAL
  kobject_create_and_add("kernel", NULL) at the do_basic_setup
  position with the kernel_kobj endstate gate, stream byte-identical;
  evidence docs/evidence/f8a-kobject-20261219/). RECORDED sysfs
  containment (docs/design/f8-kobject-base-notes.md §4, tracked
  until the fs/VFS era): kernfs nodes ABSENT (sd constantly NULL —
  the state_in_sysfs/auto-collision lifecycle IS modeled, no
  attribute files); uevent netlink send absent (state flags live);
  dump_stack companions absent; kobject_rename/get_ownership
  deferred; slot-table representation vs the DWARF 64B layout
 recorded (§6). **F.8b-i LANDED 2026-12-19** (new crate
 rust/drivers/base — the kset/kobject-level driver_init members
 devices_init/buses_init/classes_init/firmware_init/
 hypervisor_init/software_node_init with exact rollback legs, 6
 host cells; payload f8b_driver_init at the init/main.c:1470
 position with the 11-object/5-kset registry gate — kernel_kobj
 gains swnode's parent ref, gate-pinned refcount 2; evidence
 docs/evidence/f8b-driver-init-20261219/). **F.8b-ii+iii LANDED
 2026-12-19** (bus_register/class_register/driver_register +
 subsys_private + device_initialize/device_add/device_register/
 put_device + the full match/probe/bind machine + the device/bus
 uevent filters + platform_bus device + platform_bus_type +
 faux_bus_init + auxiliary at their exact driver_init sequence
 slots; 14 new devcore host cells; payload f8b_driver_init
 endstate gates (bus_kset [faux,platform,auxiliary], devices_kset
 plain devices, faux drivers-kset, model shape 2/3/0/1, print-ring
 halt on any divergence print); boot matrix f8b-probe — see
 docs/evidence/f8b-probe-20261219/). **F.8c LANDED 2026-12-19**
 (memory_dev_init/node_dev_init/cpu_dev_init/container_dev_init at
 the init.c:39-42 sequence slots — subsys_system_register with the
 dev_root hierarchy (core.c:3366-3374 get/put net-zero), the
 memory block model over the LIVE sparse present-section walk,
 node 0 + zone/nid intersect over the F.3 zone objects, cpu
 devices with arch_cpu_is_hotpluggable (setup.c:1323-1326)
 offline_disabled, container pr_err leg; 10 system_tests cells;
 derivation docs/design/f8c-system-buses-notes.md; matrix f8c2
 20/20 DIFF-PASS on image 22e7479d — THREE gate-expectation fixes
 found by boot with the base crate correct throughout: per-bus
 drivers-kset refcounts, root-device refs 1+nmembers, and
 PHYSICAL (not dense) memory block ids at the 4 GiB MMIO hole
 (memory.c:172/:806); evidence docs/evidence/f8c-system-20261219/).
 Recorded
 F.8-era pending obligations: bdi_init/devtmpfs_init sequence
 slots, sysfs containment, kset uevent netlink (F.12),
 faux_device_create machinery, DEVID_AUTO, platform resources,
 register_node cache/CPU-under-node sysfs links, cpu
 vulnerabilities sysfs legs, do_register_memory_block_under_node
 link pair.
