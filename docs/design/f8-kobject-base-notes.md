# F.8 — device/driver model core (design derivation)

Pinned reference: `/home/jeremy/ferrinux-ref/linux` v7.3.9
(defconfig build `/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z`,
CONFIG_SYSFS=y :4614, CONFIG_HOTPLUG_CPU=y :505, CONFIG_SYSFS_SYSCALL
unset :256; struct layouts DWARF-pinned from
`/home/jeremy/ferrinux-ref/builds/btf-20261218T135138Z/vmlinux`).
Scope per docs/inventory/08 F.8: kobject/kset/class/bus/driver/device,
probe/bind lifecycle — the prerequisite for the device-era
announcement-window replacements (pnp F.10, PCI F.9, tty F.11,
net F.12 consumers).

## 1. The position in boot (line-verified)

`do_basic_setup()` (init/main.c:1485-1493 region): `cpuset_init_smp;
ksysfs_init; driver_init; init_irq_proc; do_ctors; do_initcalls` —
so the driver-model init runs AFTER the payload's current engine
position's predecessors and BEFORE `do_initcalls()` (the F.5
engine call site). `driver_init` (drivers/base/init.c:22-46) order:
`bdi_init(&noop_backing_dev_info); devtmpfs_init(); devices_init();
buses_init(); classes_init(); firmware_init(); hypervisor_init();
faux_bus_init(); of_core_init(); software_node_init();
platform_bus_init(); auxiliary_bus_init(); memory_dev_init();
node_dev_init(); cpu_dev_init(); container_dev_init();`.
`ksysfs_init` (kernel/ksysfs.c) runs BEFORE driver_init and creates
`kernel_kobj = kobject_create_and_add("kernel", NULL)` + the
attribute groups — the kobject core's FIRST boot consumer (all legs
sysfs-visible only, zero boot-log output).

## 2. The kobject core (lib/kobject.c) — F.8a

Layouts (pahole): `struct kobject` 64 B {name 0, entry(list_head) 8,
parent 24, kset 32, ktype 40, sd(kernfs_node*) 48, kref 56(4),
state bitfield@60: initialized/in_sysfs/add_uevent_sent/
remove_uevent_sent/uevent_suppress}; `struct kset` 96 B {list 0,
list_lock 16, kobj 24, uevent_ops 88}; `struct kobj_type` 48 B
{release, sysfs_ops, default_groups, child_ns_type, namespace,
get_ownership}.

Engine legs to implement LIVE (cite: line):
* `kobject_init_internal` (:197-208): kref_init=1, INIT_LIST_HEAD
  (entry), the three state flags cleared, state_initialized=1.
* `kobject_init` (:333-358): NULL-kobj / NULL-ktype error prints +
  re-init pr_err+dump_stack (payload: state-machine legs live, the
  dump_stack stand-in recorded); sets ktype.
* `kobject_set_name_vargs` (:264-300): kvasprintf_const; the
  `strchr(s,'/')` → kstrdup + `strreplace '/'→'!'` leg; the
  `kobj->name && !fmt` early-0; kfree_const(old).
* `kobject_add` (:410-434): uninitialized → pr_err + **-EINVAL**;
  `kobject_add_varg` (:360-372) = set_name + parent + add_internal.
* `kobject_add_internal` (:210-253): empty-name WARN → -EINVAL;
  `parent = kobject_get(kobj->parent)` (ref TAKEN); kset fallback
  parent (:229-235: `if (!parent) parent = kobject_get(&kset->kobj)`);
  `kobj_kset_join` (:174-184: kset_get + list_add_tail under
  list_lock) THEN `kobj->parent = parent`; `create_dir(kobj)` —
  error → kobj_kset_leave + kobject_put(parent) + parent=NULL +
  noisy -EEXIST pr_err variant; success → `state_in_sysfs = 1`.
* `create_dir` (:67-105): sysfs_create_dir_ns + default_groups +
  sysfs_get(sd) + ns enable — see §4 sysfs deviation (the payload
  models THIS leg's lifecycle state, not the kernfs nodes).
* `kobject_get/put` (:709-806 region): kref_get / kref_put →
  `kobject_release` (:709-727, non-delayed: CONFIG_DEBUG_KOBJECT_RELEASE
  unset in the pinned config — verify) → `kobject_cleanup`
  (:663-702): auto `__kobject_del` ONLY when state_in_sysfs (else
  parent-ref drop is SKIPPED — ":680-686 avoid dropping the parent
  reference unnecessarily"); `t->release(kobj)` call; kfree_const
  (name); kobject_put(parent).
* `kobject_del/__kobject_del` (:585-640): kobj_kset_leave (:186-195
  list_del_init + kset_put), remove_dir leg, state_in_sysfs=0.
* `kobject_create_and_add` (:789-806): kzalloc + kobject_init +
  kobject_add (failure → kobject_put frees).
* `kset_init/kset_register/kset_unregister` (:812-832, :861-888,
  :890-900): kset_init = kobject_init_internal + INIT_LIST_HEAD +
  spin_lock_init; kset_register = ktype check + kset_init +
  kobject_add_internal (+name kfree on err) + `kobject_uevent(&k->
  kobj, KOBJ_ADD)` (uevent leg → §4); kset_unregister = kobject_del +
  kobject_put.
* `kset_find_obj` (:908-930): list walk under list_lock, name match →
  `kobject_get_unless_zero` (zero-refcount objects NOT resurrected).

## 3. Decomposition (dependency order)

* **F.8a — the kobject core** → new crate `rust/lib/kobject` (package
  `kobject`; upstream `lib/kobject.c` 1:1 dir boundary; deps: `list`
  (existing list_head model)). Everything in §2 + `kobject_rename`?
  (no boot consumer pre-F.8b — defer with a recorded note),
  `kobject_get_path/get_kobj_path_length` (:108-172 — used by uevent
  and devtmpfs; host-testable pure logic, land in F.8a).
  Host verification: state-machine differential cells (add/get/put/
  del refcount + parent-ref transfer + kset membership order +
  find_obj unless-zero + name '/'→'!' + error legs) + a C-oracle
  transcript port (synthesize the reference behaviour table from the
  C source semantics).
  Payload integration: `ksysfs_init` runs at the kernel_init_freeable
  position (zero stream output; boot gates assert the LIVE kernel_kobj
  state: name "kernel", parent NULL, refcount, initialized) — the
  kobject core becomes LOAD-BEARING for the later sysfs eras; its
  attribute-group legs (sysfs_create_group kernel_attr_group...) stay
  in the §4 sysfs record until the fs era.
* **F.8b — driver-model foundation** → crate `rust/drivers/base`
  (upstream drivers/base/). CORRECTED 2026-12-19 against the pinned
  7.3.9 bodies (the older v6.x-era line-cites of this note's first
  draft are SUPERSEDED by these): `devices_init`
  (core.c:4216-4243: devices_kset = kset_create_and_add("devices",
  &device_uevent_ops, NULL) + dev_kobj "dev" + sysfs_dev_block_kobj
  "block" + sysfs_dev_char_kobj "char" + device_link_wq, error
  rollback chain); `buses_init` (bus.c:1487-1502: bus_kset =
  kset_create_and_add("bus", &bus_uevent_ops, NULL) + system_kset =
  kset_create_and_add("system", NULL, &devices_kset->kobj), the
  pr_err + kset_unregister rollback); `classes_init` (class.c:648-
  654: class_kset = kset_create_and_add("class", NULL, NULL));
  `firmware_init` (firmware.c:20) + `hypervisor_init`
  (hypervisor.c:18); faux_bus_init (faux.c:236) / of_core_init
  (of/base.c:201) / software_node_init (swnode.c:1218) /
  auxiliary_bus_init / memory_dev_init (memory.c:952) / node_dev_init
  (node.c:995) / cpu_dev_init (cpu.c:689) / container_dev_init
  (container.c:34); `platform_bus_init` (platform.c:1613-1628:
  early_platform_cleanup + device_register(&platform_bus) +
  bus_register(&platform_bus_type)), `bus_register`
  (bus.c:497-560: kset/subsys/private "drivers" kset +
  kobject_add(&b->subsys.kobj,"buses") + CONFIG_NET netlink notifiers
  — recorded absent until F.12), `class_register`,
  `driver_register`/`bus_add_driver`/`driver_attach` +
  `device_add`/`device_register` + the match/probe state machine
  (`driver_match_device` — of/dev_id/acpi match order,
  `__driver_probe_device` → `drv->probe`), the `dev_set_name`
  varargs chain, `put_device`/`kobject_put(dev->p)` + release,
  `bus_notify`/`device_init_call` legs. The uevent legs
  (`device_add` → kobject_uevent KOBJ_ADD; kset_register) land as
  STATE flags with the send recorded §4.
  Consumers at landing: the FIRST real driver-core consumers are the
  F.9/F.10 device windows; the payload's `driver_init` sequence runs
  at the stream position (zero output; end-state gates: bus/class/
  kset registry shape — buses: platform/faux/auxiliary/pci(held for
  F.9)/..., classes: the pinned set).
* **F.8c — CPU devices** (CONFIG_HOTPLUG_CPU=y: the cpu online path's
  `cpu_device_create` — register_cpu + cpu_dev_init) ties into the
  payload's smpbringup era (currently announcement-only, M-B.33) —
  sequenced AFTER F.8b, adjacent to the smp era re-earn.

## 4. Recorded deviations (F.8a scope)

* **kernfs/sysfs nodes ABSENT**: the payload has no VFS/kernfs yet —
  the `create_dir`/`remove_dir` legs create NO nodes; `kobj->sd`
  stays NULL. The LIFECYCLE STATE that C derives from those legs
  (`state_in_sysfs`, the default_groups existence checks, the
  auto-cleanup branch in `kobject_cleanup`) IS modelled faithfully so
  the object state machine behaves as upstream; sysfs attribute files,
  `sysfs_create_group(s)`, `kernfs` hashprocs, `sysfs_enable_ns` are
  explicitly NOT implemented (honest absence — nothing in this boot
  era mounts or reads sysfs; the fs/VFS era re-earns them). This is a
  RECORDED representation deviation, tracked here and in 08; it is
  NOT counted as sysfs-compatible.
* `kobject_uevent`/netlink broadcast (kset_register KOBJ_ADD,
  device_add later): the net core (F.12) is absent; upstream pre-net
  uevents with no listener socket are silent drops — the payload
  models the STATE flags (`state_add_uevent_sent` per
  kobject_uevent.c:594/:494 send-success semantics — exact
  placement verified at implementation) and records the netlink send
  absent.
* Allocation: `kobject_create_and_add`/`kset_create` use
  `kzalloc(GFP_KERNEL)` — the payload allocates from the boot slab /
  memblock backing available at this era (same substitution the
  existing payload objects use; recorded at the call sites).
  `kvasprintf_const` name formatting → the payload's fmt-into-slab
  equivalent (names are heap-owned like C's, freed via the
  `kfree_const` leg).
* `dump_stack_lvl` companions on the misuse pr_errs: the print
  payload-legs exist but stack unwinding is out of model (recorded;
  these legs never fire in golden — the payload's misuse paths are
  loud sentinels, never silent).
* `kobject_namespace`/`child_ns_type`/`get_ownership` (net/user ns):
  the CONFIG_NET ns glue is F.12 territory — legs land as the
  init-namespace no-op EXCEPT where they change ownership values
  sysfs would display (sysfs absent → nothing observes; recorded).

## 5. Verification plan

* Host: `rust/lib/kobject/tests/kobject_tests.rs` — layout pins
  (size/offset via transmute checks are NOT portable to host: the
  LAYOUT gate stays payload-side or is dropped — decide at
  implementation: pin via const_assert on the payload target crate),
  add/get/put lifecycle refcounts + parent ref transfer + auto-del
  branch both ways, kset join/leave list order (list_add_tail) +
  kset_get/put, kset_find_obj unless-zero, name legs incl. '/'→'!',
  empty-name -EINVAL, uninitialized -EINVAL, create_and_add + del +
  put full cycle (release fn called, name freed, parent put).
* Payload: ksysfs_init at its position; kernel_kobj end-state gate
  (name/parent/refcount/state); the boot stream MUST be
  byte-identical (zero new output) — matrix f8a re-earn.
* Maps: new `[[unit]] crate-lib-kobject`; 08 F.8 gains the F.8a
  LANDED paragraph with the sysfs record.

## 6. F.8a implementation addendum (landed 2026-12-19)

* Crate `rust/lib/kobject` (pkg `kobject`, `#![no_std]`, no deps).
  The §2 legs are ALL live in `KobjectTable` methods bearing the C
  names (`kobject_init`/`_set_name`/`_add`/`_add_internal`/`_get`/
  `_get_unless_zero`/`_put`/`_del`/`_create`/`_create_and_add`,
  `kobj_kset_join/leave`, `kset_init/register/create/create_and_add/
  unregister/find_obj/release`, `kobject_get_path` +
  `get_kobj_path_length` + `fill_kobj_path`, `kobject_uevent` STATE
  subset).
* **Slot-table representation** (recorded, §4 class): `Kid` handles
  replace `kobject *`; the DWARF-pinned 64-B layout is the pin for the
  FIELD SET and state bitfields (all preserved 1:1, `sd` constantly
  absent), not for Rust memory layout; the `entry` list_head is
  Kid-linked (HEAD sentinel ≙ the INIT_LIST_HEAD self-link, so
  list_add_tail/list_del_init/iteration order are exact); names are
  inline `NAME_MAX=64` buffers (overflow takes a recorded `-ENOMEM`
  capacity leg ≙ kvasprintf allocation failure — every boot-era name
  fits; the kfree_const legs are the buffer drops).
* **Print model**: the engine-crate precedent — the core has no
  console; every upstream misuse/error print (`kobject_init` re-init
  pr_err, `kobject_add` uninit pr_err, empty-name WARN, create_dir
  noisy pr_errs, `kobject_create_and_add` pr_warn, `kset_register`
  no-ktype pr_err, the release-less pr_debug, the uninit get/put
  WARNs, the kref-underflow saturate, the name-set failures) raises
  a sticky `EV_*` bit the caller renders/gates. The payload gate
  asserts `events() == 0`.
* **Collision substitute live**: `create_dir` fails `-EEXIST` on an
  existing live `(parent, name)` pair — the recorded sysfs-collision
  stand-in (kernfs nodes stay absent §4; `state_in_sysfs`, the
  auto-`__kobject_del` branch, the parent-put skip and the
  `(parent,name)` keying all behave as upstream).
* **uevent legs**: entry REMOVE flag (kobject_uevent.c:493-494), the
  kset walk (:500-502) with the REAL `-EINVAL` no-kset return
  (:504-510 — so a kset's OWN kset_register KOBJ_ADD is the silent
  -EINVAL leg upstream), `uevent_suppress` drop (:515-520), the
  `filter` hook drop (:522-529, the uevent_ops `uevent` env-hook is
  recorded absent), the `state_add_uevent_sent` KOBJ_ADD flag (:594),
  and `__kobject_del`'s auto-REMOVE (:597-602). Broadcast/netlink:
  recorded absent (silent upstream drops without listeners).
* **Payload**: `f8a_ksysfs_init` (kernel/ksysfs.c:217-250,
  do_basic_setup position init/main.c:1469 — before driver_init
  :1470 and do_initcalls :1473) runs at the stream position
  immediately before the f5 engine call. LIVE:
  `kernel_kobj = kobject_create_and_add("kernel", NULL)` through the
  real core + the C failure pr_err (:245) render before the gate
  halts a diverged boot. Gate: slot live, name "kernel", parent NIL,
  kref 1, initialized + in_sysfs, NO uevent flags, no kset, events
  0. Zero golden output (stream byte-identical, 239 lines). The
  attribute-group/notes legs are §4 sysfs records; `F8A_KERNEL_KOBJ`
  + `F8A_KOBTAB` are the load-bearing state for F.8b/F.8c and the fs
  era.

## 7. F.8b-i implementation addendum (landed 2026-12-19)

* Crate `rust/drivers/base` (pkg `drivers-base`, dep: kobject).
  `BaseRegistry` mirrors the drivers/base globals; the six pinned
  kobject-level inits run with their exact legs, including the
  devices_init goto-rollback chain and the buses_init
  kset_unregister(bus_kset) rollback (upstream's misnomer pr_err
  "failed to create and add kset 'bus'" on the system_kset leg is
  the caller's render text, preserved).
* Sequence fidelity (init/main.c:1469-1473): f8a_ksysfs_init ->
  f8b_driver_init -> f5_run_initcalls (do_initcalls). Pending
  members keep their EXACT sequence slots inside f8b_driver_init as
  the device core lands (bdi_init, devtmpfs_init [golden L153 line
  stays with its window until the fs era], faux_bus_init
  faux.c:236, platform_bus_init platform.c:1613, auxiliary,
  memory/node/cpu/container [F.8c eras]); of_core_init is compiled
  OUT upstream (CONFIG_OF unset, defconfig :1682) — honest absence.
* Firmware/hypervisor kobjects hang on NULL (the 7.3.9 shape — NOT
  kernel_kobj); swnode_kset hangs on kernel_kobj (the first F.8a
  object's first downstream consumer — kernel_kobj's refcount 2 is
  gate-pinned).
* All six ksets' registration uevents take the REAL silent -EINVAL
  no-kset leg (kobject_uevent.c:504-510) — zero state flags,
  upstream-exact (host cell asserts the full-sequence 11-object/
  5-kset shape + zero flags; the payload gate asserts the same
  endstate + events()==0 live).

## 8. F.8b-ii/iii device-core implementation addendum (landed 2026-12-19)

* Model (rust/drivers/base/src/model.rs): fixed slot arrays
  DeviceModel { devices: 128, buses: 24, classes: 24, drivers: 48 }
  with Did/Bid/Cid/Vid handles mirroring the subsys_private
  lifecycles. DeviceRec holds `bus`/`class` as Option<&'static
  BusType/ClassType> — faithful to dev->bus being a raw bus_type
  pointer (bus_to_subsys's pr_err -EINVAL "no private" leg keys on
  it; ours is a recorded unmodeled-lookup micro-deviation).
* klists: intrusive next/prev slot pairs PLUS explicit `kn_*_att`
  bool flags. Rationale: upstream klist_node_attached() compares
  n_node.n_next against the list head — a SOLE member is
  distinguishable from a detached node because the head is a
  separate object; NONE-sentinels alone cannot express that (bug
  found by the host cells: sole-member devices looked detached).
* klist ref-holding fidelity: klist_devices (bus), class->p->klist_
  devices and the parent children-list hold a device kref
  (klist_add_tail klist_get); klist_drivers (bus) and the driver
  probes/bound lists are klist_init(NULL get, NULL put) — hold NO
  refs (driver.c/bus.c pins). The persistent bus-subsys refs from
  bus_add_device/bus_add_driver are real kobject_get/put on the bus
  subsys kobject (sp->subsys.kobj), gate-visible in the refcounts.
* ktype release bridges (model.rs): DEVICE/BUS/CLASS/DRIVER/
  CLASS_DIR ktypes free their model slot + kobject slot via the
  documented KobjectTable::owner invariant (`owner: *mut ()` set by
  wire_owner to F8B_MODEL before any such ktype exists; static
  outlives every consumer). device_release dispatch: has_release
  -> free, else PRINT_DEV_NO_RELEASE ("device '%s': does not have
  a release() function attached" — upstream LEAKS there; our slot
  model frees, recorded micro-deviation).
* uevent outcomes pinned live at boot (all silent, no stream):
  bus subsys kobjects ADD SET (bus_uevent_filter passes BUS_KTYPE);
  plain no-bus/no-class devices (faux root, platform_bus) ADD
  DROPPED (device_uevent_filter core.c:2673-2686); per-bus
  "devices"/"drivers" ksets ADD DROPPED (KSET_KTYPE fails the bus
  filter); driver kobjects ADD SET (drivers_kset has no filter);
  registry ksets unchanged (-EINVAL walk).
* get_device_parent tail (core.c:3376-3378): no-class/no-parent
  devices fall to NULL glue -> kobject_add kset fallback parents on
  devices_kset (+2 refs: kset_get + parent get). Glue dirs: reuse
  scan by parent == class_kobj (kobject_get on hit) else
  class_dir_create_and_add named after the class; cleanup_glue_dir
  `if kref-1==0 -> kobject_del; kobject_put`. kobject_has_children
  is always false (sd NULL, §4 kernfs absence) — cleanup_glue_dir
  behaves identically upstream in this model window; recorded.
* DriverType split: `dd_probe/dd_remove` ≙ device_driver.probe/.
  remove (the GENERIC fallbacks: call_driver_probe dd.c:626-628,
  __device_release_driver dd.c:1352-1355, and the subject of the
  needs-updating pr_warn driver.c:161-166) vs `probe/remove` ≙ the
  bus-specific driver-struct ops read by platform_bus_probe/
  auxiliary_bus_probe. Platform drivers leave dd_* NULL — the
  warning never fires for them (upstream-exact), and the
  host cell pins that.
* device_add failure chain: ANY error falls through name_error
  p_live=false (kfree(dev->p) ≙ our p_live flag); kobject_add
  EEXIST = (parent,name) collision; put_device-on-failure is the
  caller contract — platform_device_register/root_device_register
  do it internally (root returns (NONE, err)). device_initialize
  sets kobj.kset = devices_kset and the callers apply dev_set_name.
* Console prints from device-core failure legs (pr_err/WARN/dev_err
  subjects) land in a DeviceModel.prints ring (kinds 1-11); the
  payload gate asserts print_count == 0 at the endstate — any
  golden-stream divergence from these legs halts loudly instead of
  silently printing.
* Recorded obligations (08-functional-obligations): async probe
  machine + deferred-probe list + device links + devres + PM (driver
 _allows_async_probing modeled false — no async callers exist in
  this window); faux_device_create machinery (faux_bus_probe/
  remove = explicit panic legs; UNREACHABLE here: the faux root
  device is bus-less in 7.3.9 — roots bus removed upstream);
  DEVID_AUTO naming + platform resource insertion; bus_to_subsys/
  class_to_subsys transient kset-find legs (persistent refs ARE
  modeled at their acquisition sites).
