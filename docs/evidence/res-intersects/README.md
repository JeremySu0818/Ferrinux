# `__region_intersects` / `resource_alignment`

Unit id `res-intersects`. Image `3790ee16…`
(`dist/build-record-res-intersects.json`).

## What landed

`resource::intersects` (kernel/resource.c:600-695,
1225-1238): `resource_overlaps` / `resource_intersection`
(ioport.h), `__region_intersects` with the descendant
coverage scan, `region_intersects` over `iomem_root`,
and `resource_alignment`.

## Verification

- Host cells (`resource/tests/intersects_tests.rs`, 4/4):
  disjoint/intersects, MIXED across RAM+plain, nested
  coverage, all three alignment legs.
- Matrix: `res-intersects pass=20 fail=0 (of 20)`; workspace
  tests green; `resource` clippy-clean.
