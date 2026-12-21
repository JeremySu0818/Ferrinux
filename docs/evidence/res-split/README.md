# `__reserve_region_with_split`

Unit id `res-split`. Image `7f37d336…`
(`dist/build-record-res-split.json`).

## What landed

`resource::split` (kernel/resource.c:1149-1215):
conflict-split reservation over `__request_resource`
(truncate / trim / covered-free legs, deferred second
piece), plus the root-clamp/abort wrapper with a
`ReserveFix` outcome enum for the C `pr_err` legs.

## Verification

- Host cells (`resource/tests/split_tests.rs`, 5/5):
  free insert, straddle split into two pieces,
  fully-covered no-op, start-conflict trim, clamp and
  abort.
- Matrix: `res-split pass=20 fail=0 (of 20)`; workspace
  tests green; `resource` clippy-clean.
