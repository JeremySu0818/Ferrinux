# do_register_memory_block_under_node

Unit id `mem-under-node`. Image `48076d32…`
(`dist/build-record-mem-under-node.json`).

## What landed

- `lib/kobject::sysfs_create_link_nowarn` (-EEXIST
  tolerated).
- `drivers/base/nodedev`:
  `do_register_memory_block_under_node` (two-way pair
  via nowarn) and `unregister_memory_block_under_nodes`
  (node.c:783-836), wired into
  `register_memory_blocks_under_nodes`.

## Verification

- Host cells (`drivers/base/tests/system_tests.rs`,
  1 new): pair creation from the walk, nowarn
  idempotence, selective unregister.
- Matrix: `mem-under-node pass=20 fail=0 (of 20)`;
  workspace tests green; clippy clean.
