# F.8a — the kobject core + ksysfs_init (2026-12-19)

First real consumer of the new kobject/kset core (crate
`rust/lib/kobject`, upstream `lib/kobject.c` + the
`lib/kobject_uevent.c` state-flag subset, pinned v7.3.9). Design +
representation records: `docs/design/f8-kobject-base-notes.md` §2/§4/§6.

## What landed

* `KobjectTable` runs the FULL lifecycle state machine with the C
  function names: init/init_internal, set_name (the `'/'→'!'` and
  keep-name legs), add/add_varg/add_internal (empty-name WARN
  `-EINVAL`, `parent = kobject_get()`, the kset fallback-parent,
  `kobj_kset_join` BEFORE `create_dir`, the error rollback
  list-leave + parent-put + `parent=NULL`), get/get_unless_zero/put,
  the NON-DELAYED release path (CONFIG_DEBUG_KOBJECT_RELEASE set-off
  — DEBUG_KOBJECT is not set, defconfig :5326), cleanup (auto
  `__kobject_del` ONLY when in_sysfs, the parent-put skip, the
  `t->release` call, the name free), del/`__kobject_del` (the
  auto-REMOVE uevent leg), create/create_and_add, the kset family
  (init/register with the no-ktype leg + name-free-on-err + own
  KOBJ_ADD, create/create_and_add, unregister, find_obj with
  `kobject_get_unless_zero`, kset_release), and
  `kobject_get_path`/`get_kobj_path_length`/`fill_kobj_path` incl.
  the retry loop.
* `kobject_uevent` STATE legs at the exact upstream placements: the
  REMOVE flag at entry (:493-494), the kset walk (:500-502) with the
  REAL no-kset `-EINVAL` (:504-510 — which is why the kset's own
  registration uevent is a silent -EINVAL), `uevent_suppress`
  (:515-520), filter drop (:522-529), the KOBJ_ADD flag (:594).
  Env/netlink broadcast: recorded absent (no net core until F.12).
* Misuse/error prints = sticky `EV_*` event bits (engine-crate print
  model); the payload gate asserts events == 0.
* The `(parent, name)` collision check is the LIVE recorded
  substitute for the sysfs `-EEXIST` (kernfs nodes absent — the §4
  sysfs containment record; `sd` constantly NULL).
* Payload: `f8a_ksysfs_init` (kernel/ksysfs.c:217-250) at the
  do_basic_setup position (init/main.c:1469, before driver_init and
  before the `f5_run_initcalls` engine call = do_initcalls :1473):
  `kernel_kobj = kobject_create_and_add("kernel", NULL)` for real;
  `F8A_KOBTAB`/`F8A_KERNEL_KOBJ` become the load-bearing object state
  for F.8b/F.8c and the fs era. Zero golden output by design.

## Verification

- Host: `rust/lib/kobject/tests/kobject_tests.rs` **17/17** (list
  ORDER via list_add_tail, refcount/parent-ref transfers, the
  auto-del branch both ways, the kset-join error rollback leaving the
  list clean, unless-zero, the uevent flag machine, capacity legs).
- Payload gates (boot, inside `f8a_ksysfs_init`): kernel_kobj slot
  live, name "kernel", parent NIL, kref 1, initialized + in_sysfs,
  NO uevent flags, no kset, `events() == 0` — divergence halts loudly
  (`FERRINUX-PANIC-GATE: f8a ksysfs ...`).
- Spot boot (256 M `ferrinux.meminfo`): 239-line full stream, zero
  `FERRINUX-PANIC`, same line positions (L190 Switched-to as f5b).
- Workspace 794/0 (777 baseline + the 17 new cells); kobject clippy
  0 (all targets); payload clippy EXACTLY the 8 pre-existing main.rs
  sites; fmt-clean.
- Image sha256: `48912ac376b4945333fea444ae14cc58cd8c81e2d6c49841f0e2a08e45416435`
  (milestone f8a).
- Boot matrix `f8a-kobject`: **20 pass / 0 fail** —
  `matrix-f8a-kobject/` (raw per-boot logs, attempts ledger, compare
  outputs all PASS; flag-4096 took 2 attempts — the frozen pit-fail
  flake class only; the other boots 1-attempt).
