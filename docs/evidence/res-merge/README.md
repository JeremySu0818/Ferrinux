# `lookup_resource` / `merge_system_ram_resource` / sanity + exclusivity

Unit id `res-merge`. Image `a4cd6b5c…`
(`dist/build-record-res-merge.json`).

## What landed

`resource::merge` (kernel/resource.c:900-925, 1600-1660,
1839-1945): `lookup_resource`, `merge_system_ram_resource`
(including the upstream mark-before-compare quirk),
`iomem_map_sanity_check`, `resource_is_exclusive`,
`iomem_is_exclusive`.

## Verification

- Host cells (`resource/tests/merge_tests.rs`, 5/5):
  lookup, two-call merge sequence, non-SYSRAM gate,
  sanity PFN-span legs, exclusivity.
- Matrix: `res-merge pass=20 fail=0 (of 20)`; workspace
  tests green; `resource` clippy-clean.
