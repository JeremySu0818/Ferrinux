# `release_mem_region_adjustable`

Unit id `res-adjustable`. Image `3c87d99c…`
(`dist/build-record-res-adjustable.json`).

## What landed

`resource::adjustable` (kernel/resource.c:1491-1590,
CONFIG_MEMORY_HOTREMOVE): whole-entry free, front/back
`__adjust_resource` trims, and the split leg with
`reparent_children_after_split` child reassignment,
plus the out-of-root / not-found / non-MEM outcomes.

## Verification

- Host cells (`resource/tests/adjustable_tests.rs`, 4/4):
  whole free, both trims, split + child reparenting,
  out-of-root and gap.
- Matrix: `res-adjustable pass=20 fail=0 (of 20)`;
  workspace tests green; `resource` clippy-clean.
