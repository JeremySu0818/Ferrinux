# `walk_system_ram_range` / `page_is_ram`

Unit id `walk-range`. Image `04875c2f…`
(`dist/build-record-walk-range.json`).

## What landed

`resource::walk::walk_system_ram_range` (kernel/resource.c:560-583):
PFN-based SYSTEM_RAM walk with PFN_UP/PFN_DOWN clipping and
the `-EINVAL` no-callback default, including the
`nr_pages == 0` unsigned-underflow walk-all leg; plus
`page_is_ram` (resource.c:590-598).

## Verification

- Host cells (`resource/tests/walk_tests.rs`, 9/9): PFN
  clipping both ranges, plain-MEM `-EINVAL`, nr_pages==0
  underflow, callback-error break, `page_is_ram` legs.
- Matrix: `walk-range pass=20 fail=0 (of 20)`; workspace
  tests green; `resource` clippy-clean.
