# register_cpu_under_node / sysfs links

Unit id `cpu-under-node`. Image `d5d40363…`
(`dist/build-record-cpu-under-node.json`).

## What landed

- `lib/kobject`: a sysfs link registry
  (`sysfs_create_link` / `sysfs_remove_link` /
  `links_of`, `-EEXIST` on duplicates).
- `drivers/base/nodedev`: `register_cpu_under_node`
  and `unregister_cpu_under_node` — the two-way
  node↔cpu link pair (node.c:690-714).

## Verification

- Host cells (`drivers/base/tests/system_tests.rs`,
  1 new): offline no-op, pair creation, duplicate
  `-EEXIST`, removal.
- Matrix: `cpu-under-node pass=20 fail=0 (of 20)`;
  workspace tests green; clippy clean.
