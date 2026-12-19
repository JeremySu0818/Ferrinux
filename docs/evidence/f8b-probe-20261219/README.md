# F.8b-ii/iii — device/driver core + platform/faux/auxiliary buses (2026-12-19)

## Scope

The device-core members of driver_init (init.c:24-46) LIVE at the
do_basic_setup stream position, on top of the F.8b-i registry:

- kobject crate extensions: `owner` release-owner ctx (documented
  wire_owner invariant), `alloc_kobject`, `kset_create_with`,
  `kset_alloc_bare`, `free_kset_rec`.
- rust/drivers/base device model (model.rs): DeviceModel slot
  arrays (128 dev / 24 bus / 24 class / 48 drv), klist slot-pair
  helpers WITH explicit kn_*_att attached flags (klist_node_attached
  fidelity — sole-member bug found by the cells and fixed), the
  five ktype release bridges, the uevent filters, the failure-print
  ring (kinds 1-11).
- devcore.rs: device_initialize/add/del/register/unregister/
  put_device/get_device + get_device_parent + glue dirs +
  kill_device + root devices.
- bus.rs / class.rs / drv.rs / dd.rs: bus_register/unregister,
  add/remove device/driver (persistent subsys refs), class and
  driver registries, the FULL match/probe/bind/release machine
  (really_probe, call_driver_probe with the dd_probe split,
  driver_override leg, device_release_driver_internal).
- platform.rs / faux.rs / auxiliary.rs: platform_bus device +
  platform_bus_type (+match/probe/remove) + platform_bus_init with
  the rollback legs; faux_bus_init (root_device + bus + driver);
  auxiliary_bus_init (WARN_ON leg -> print ring).
- Payload (main.rs): F8B_MODEL static, wire_owner + bind_registry,
  faux_bus_init BEFORE swnode + platform_bus_init +
  auxiliary_bus_init AFTER (exact init.c:35-38 order), the print-
  ring gate, the registry gate refcount updates (devices_kset 2->6,
  bus kset kobj 1->7), shape 11/5 -> 23/14, and the device-core
  endstate gates (bus_kset trio shapes/ADD-live, per-bus devices/
  drivers ksets ADD-dropped, devices_kset pair DEVICE_KTYPE
  filter-DROPPED parent devices_kobj refs 1 with full flag/
  klist-release checks, faux drivers-kset membership, model shape
  2/3/0/1).

## Verification

- Host: `rust/drivers/base/tests/devcore_tests.rs` **14/14**
  (bus_register shape, plain device placement, add-failure chains,
  platform_bus_init, match/bind incl. id_table/name-fallback/
  driver_override, probe-fail print leg, driver_register EBUSY/
  no-bus, faux shape, auxiliary shape, bus_unregister, class glue
  dirs create/reuse/cleanup, virtual_device_parent, full
  device_del/release accounting) + base_tests 6/6 + kobject 17/17.
- Workspace **814/0**; drivers-base + kobject clippy 0; payload
  clippy EXACTLY the 8 pre-existing sites; fmt-clean.

### Regression record — boot-stack overflow (found by matrix f8b-probe)

Image `3c32ed629f15cd711b68dae1dd6c4344819ce1f12c82eac60e69e289f7cb260c`
(milestone f8b2) FAILED matrix `f8b-probe` **16/20**: the 4 failing
legs were exactly the per-geometry `check_rcu_window` checks (12
hard-check failures each — the hung boots were missing the entire
[5]-[16] future-window region); the other 16 checks (4 reg-boot
compare_boot + meminfo/zonemap/cmdline_logbuf x 4 geometries) passed
because their windows precede the hang point. All four
`ferrinux.meminfo` boots HUNG (180 s qemu timeout) ~0.21 s after
`ACPI: PM: (supports S0 S3 S4 S5)` — the boot stream truncated at
116-119 lines (base-era stream continues with the IOAPIC-routing
window). attempts.txt still labelled the hung boots `reached-model`
— a known harness weakness (`boot_model` treats "not pit-fail" as
reached-model; strengthening tracked for the next matrix era). The
run artifacts under `matrix-f8b-probe/` (this directory) are
preserved as the raw evidence of this regression.

Root cause (gdb, image f8b2 ELF): a `#GP` storm at
`f7c_tick_handle_periodic+11` (pc 0x103f5fb) — `GLOBAL_CLOCK_EVENT`
(bss 0x12c0c48, immediately BELOW the 16 KiB `boot_stack` floor
0x12c0c50) had been overwritten with `0x107d750` (a clock-event
device pointer / console-flush text bytes region). QEMU `-d int`
logged `check_exception old: 0xffffffff new 0xd` repeatedly. Stack
watermark (fill boot_stack with 0xCC at `rust_main`, sample at first
tick entry): **peak 12304 B of 16384 (75%)** at the FIRST periodic
tick — F.8b's inlined era megafn (`mb5c_memory_accounting` grew a
5.1 KiB frame absorbing the F.8b gates) + the mb36f console-flush
frame (>2 KiB locals) + pt_regs + the tick chain left no headroom;
a tick at a deep moment under-ran the floor. The M-B.11b comment's
"latent-benign by layout luck" was exactly this class of failure.

Fix (this commit): `#[inline(never)]` on `f8b_driver_init`,
`f8a_ksysfs_init`, `f5_run_initcalls` (era frames live only while
their fn runs) + `boot_stack` 0x4000 -> **0x8000** with the recorded
deviation rationale in the entry-asm comment (the payload runs the
entire boot on ONE stack where the baseline spreads it over
boot_stack 16 KiB + init_stack/THREAD_SIZE 16 KiB with thin C
frames — 2x is the honest capacity of the unified-stack design, not
a mask). Post-fix watermark re-measured on image `47035745...`
(f8b3): **12176 of 32768 (37%)** at the first tick.

### Gate-expectation correction — per-bus drivers kset refcount

The stack fix let the stream reach the F.8b endstate gates for the
first time (image f8b3, 188 lines) where `FERRINUX-PANIC-GATE: f8b
driver-init bus child kset shape` halted. Temporary live state dump
(throwaway record print, reverted before commit): the FAUX bus's
`drivers` kset measured **refcount 3**, gate expected 1 — the LIVE
state is correct per the pinned source and the GATE was wrong:
`faux_bus_init` runs `driver_register(&faux_driver)` (faux.c:247);
`bus_add_driver` sets `priv->kobj.kset = sp->drivers_kset` with
parent NULL (bus.c:776-779) so `kobject_add_internal` takes BOTH
the kset-as-parent reference and the `kobj_kset_join`/kset_get
reference (kobject.c:227-233): 1 + 2 = 3. The other buses have no
drivers in this window (1). Consistency check: the same +2-pair is
already required by the devices_kset want-table entry (ref 6 =
1 + system_kset join + 2 plain devices x (join+parent), live-PASS)
and the faux subsys kobj 4 = base + 2 child-kset parents + the
bus_add_driver persistent bus ref (bus.c:762-766, live-PASS).
Fix: `want_bus` gained the per-bus drivers-kset refcount and the
child-kset loop consumes it; all other gate expectations unchanged.

### Matrix re-runs

- Image `47035745a3aa3c52ade85da06328da95f79111006c1a12a186cd3753a2089f1d`
  (milestone f8b3): stack fix only — replaced by f8b4 below when the
  gate expectation landed.
- Image `93e59033a18b9024bf837d633dc5190336414411a6fda2a8cf04abcdca92a58a`
  (milestone f8b4) — matrix **`f8b-stack`: 20/20 DIFF-PASS**
  (4 reg compare_boot + 4 x {meminfo, zonemap, rcu_window,
  cmdline_logbuf}; all 8 boots reached-model on the FIRST attempt,
  attempts.txt in matrix-f8b-stack/):
  - pre-run spot boot (`smoke-f8b4`, 2048M flag boot): 239 lines,
    zero PANIC, structurally identical to the base-era `flag-2048`
    golden (diff = timestamps/TSC/BogoMIPS/Memory-footprint only).
  - the re-earned check_rcu_window legs now PASS from the live
    model (16 future-window anchors x 4 geometries).
- Live gate evidence (f8b-stack): see attempts.txt; gate shape is
  geometry-independent in this unit (23 kobjects / 14 ksets /
  2 devices / 3 buses / 1 driver are static per boot).
