# `devtmpfs_init` payload wiring (devtmpfs-init)

Unit id `devtmpfs-init`. Image `86d2ba36…`
(`dist/build-record-devtmpfs-init.json`).

## What landed

The golden L153 `devtmpfs: initialized` line is no
longer an unconditional announcement: the payload
runs the real `drivers_base::devtmpfs_mount::devtmpfs_init`
over fresh fs-core tables (kern-mount + registration
+ thread gate) and prints only from actual success,
with the three upstream `pr_err` legs on failure.

Supporting changes:

- `devtmpfs_init` now returns a stage-specific
  `DevtmpfsInitOutcome` (`Initialized` /
  `MountFailed` / `RegisterFailed` / `ThreadFailed`);
  a thread failure unregisters the type, as upstream
  does.
- `fs-core::FileSystemRegistry::unregister_filesystem`
  (fs/super.c).
- Payload gains the `fs-core` dependency.

## Verification

- Host cells: `drivers-base` devtmpfs_mount 4/4,
  `fs-core` vfs_core 7/7 (incl. new
  register/unregister cell).
- Matrix: `devtmpfs-init pass=20 fail=0 (of 20)`;
  workspace tests green; no new payload clippy sites.

## Recorded absences

The payload-local tables do not persist past init
(upstream keeps the global `mnt` for `devtmpfs_mount`
/ `init_mount`); the kthread is the `thread_ok`
seam; `setup_done` completion wait is unmodeled.
