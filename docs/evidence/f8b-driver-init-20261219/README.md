# F.8b-i — driver-model registry via driver_init() (2026-12-19)

Crate `rust/drivers/base` (pkg `drivers-base`): the kset/kobject-level
members of the pinned `driver_init()` sequence
(`drivers/base/init.c:22-46`), running on the F8A_KOBTAB object
universe at their exact stream position —
`f8a_ksysfs_init -> f8b_driver_init -> f5_run_initcalls`
(`init/main.c:1469/1470/1473`). Design records:
`docs/design/f8-kobject-base-notes.md` §3 (corrected pins) + §7.

## What landed

* `devices_init` (core.c:4216-4243): devices_kset "devices" +
  dev_kobj "dev" + "block"/"char" under dev + the goto-rollback
  chain (device_link_wq recorded pending — workqueue consumer
  arrives with device links).
* `buses_init` (bus.c:1487-1502): bus_kset "bus" + system_kset
  "system" parented on devices_kset->kobj + the kset_unregister
  rollback leg (the pinned misnomer pr_err preserved as the caller's
  render text).
* `classes_init` (class.c:648-654) class_kset "class";
  `firmware_init` (firmware.c:20-27) firmware_kobj NULL-parented
  (the 7.3.9 shape); `hypervisor_init` (hypervisor.c:18-24);
  `software_node_init` (swnode.c:1218-1223) swnode_kset on
  kernel_kobj — kernel_kobj's FIRST downstream consumer, its
  refcount 2 gate-pinned.
* Honest absences: of_core_init compiled out (CONFIG_OF unset,
  defconfig :1682); bdi_init/devtmpfs_init/faux/auxiliary/platform/
  memory/node/cpu/container pending at their exact sequence slots
  (F.8b-ii/iii + F.8c); the golden devtmpfs L153 line stays with its
  existing window until the fs era.
* Payload gate: 11-object/5-kset registry endstate — names, parents,
  refcounts (parent transfers: dev=3, devices_kobj=2,
  kernel_kobj=2), in_sysfs everywhere, NO uevent flags (all six
  ksets' registration uevents take the REAL no-kset -EINVAL leg,
  kobject_uevent.c:504-510 — upstream-exact), events()==0. C failure
  prints render before a gate halt.

## Verification

- Host: `rust/drivers/base/tests/base_tests.rs` **6/6** (shapes,
  ref-transfer counts, the buses_init kset-exhaustion rollback with
  zero-residue checks, the full-sequence shape pin).
- Workspace 800/0; drivers-base + kobject clippy 0; payload clippy
  EXACTLY the 8 pre-existing sites; fmt-clean.
- Image sha256: `d67a8d5232db8700b190572dc1f8ec6eaafb03485f4142a154d059a0531ef38d`
  (milestone f8b).
- Boot matrix `f8b-base`: **20 pass / 0 fail** — `matrix-f8b-base/`
  (reg-256 took 2 attempts — the frozen pit-fail flake class only).
- Spot boot 239-line stream, zero PANIC — byte-identical shape.
