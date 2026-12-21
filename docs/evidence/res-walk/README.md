# Resource walk family: `find_next_res` / `walk_*_res`

Unit id `res-walk`. Image `6d685f42…`
(`dist/build-record-res-walk.json`).

## What landed

`resource::walk` (kernel/resource.c:326-560):

- `is_type_match` (flags superset + desc test).
- `next_resource` + the `for_each_resource` pre-order
  traversal (children skipped until the first top-level
  overlap).
- `find_next_res`: lowest-overlap search with the
  `[start, end]` clip.
- `walk_res_desc` + `walk_iomem_res_desc`,
  `walk_system_ram_res`, `walk_mem_res`,
  `walk_soft_reserve_res`, `walk_system_ram_res_rev`
  (collect-then-reverse, fixed-capacity buffer).

Payload: the F.9b-2 enumeration window cross-checks
`walk_mem_res` over the LIVE iomem tree against the
direct sibling census (`f9b2_kids`).

## Verification

- Host cells (`resource/tests/walk_tests.rs`, 7/7):
  clipping/flags/desc matching, descent-after-overlap,
  ordered walk, early termination, MEM census, reverse
  walk, soft-reserve desc filter.
- Matrix: `res-walk pass=20 fail=0 (of 20)`; workspace
  tests green; `resource` clippy-clean.

## Recorded absences

`walk_system_ram_range` (PFN-based), `__adjust_resource`,
`expand_to_fit` (CXL), `release_mem_region_adjustable`,
and the procfs `seq` dump (`r_start`/`r_next`).
