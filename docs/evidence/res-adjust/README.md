# Resource adjust / expand-to-fit

Unit id `res-adjust`. Image `35542671…`
(`dist/build-record-res-adjust.json`).

## What landed

`resource::adjust` (kernel/resource.c:1027-1147):

- `insert_resource_expand_to_fit`: retry `__insert_resource`
  after growing `new` to cover each conflict; no-op when
  already linked; expansions recorded as `EV_EXPAND` with a
  count (`pr_info` leg).
- `__adjust_resource` / `adjust_resource`: parent-escape,
  next/previous-sibling, and child-escape `-EBUSY` legs;
  parentless resources skip the parent/sibling checks.

## Verification

- Host cells (`resource/tests/adjust_tests.rs`, 5/5):
  in-bounds shrink, child-escape refusal, parent-escape
  refusals both ends, expand-over-conflict, linked no-op,
  clean insert.
- Matrix: `res-adjust pass=20 fail=0 (of 20)`; workspace
  tests green; `resource` clippy-clean.

## Recorded absences

`release_mem_region_adjustable` (MEMORY_HOTREMOVE) and
`__reserve_region_with_split` remain absent.
