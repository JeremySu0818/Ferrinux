# backing_dev_info init (bdi_init / wb_init)

Unit id `bdi`. Image `35a94b59…`
(`dist/build-record-bdi.json`).

## What landed

New crate `mm/backing-dev` (mm/backing-dev.c):
`bdi_init` field initialization, `cgwb_bdi_init`,
`wb_init` bandwidth seeding, `bdi_alloc` defaults,
`default_bdi_init` workqueue seam, `bdi_class_init`
seam.

## Verification

- Host cells (`mm/backing-dev/tests/bdi_tests.rs`, 3/3):
  bdi_init fields + wb state, bdi_alloc defaults, seams.
- Matrix: `bdi pass=20 fail=0 (of 20)`; workspace tests
  green; `backing-dev` clippy-clean.

## Recorded absences

Writeback workfn/dirty-throttling engine, cgroup
writeback tree operations, fprop/percpu init bodies
(seams), bdi sysfs/debugfs groups.
