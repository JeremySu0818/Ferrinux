# `MAP_ABOVE4G` low limit (mm-above4g)

Unit id `mm-above4g`. Image `a50a181a…`
(`dist/build-record-mm-above4g.json`).

## What landed

`do_mmap` address selection for
`MAP_ABOVE4G` (arch/x86 `__get_unmapped_area`):
a first fit below 4 GiB is retried from
`SZ_4G`, so the mapping never lands below
the low limit; hints already above 4 GiB
are honored.

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 18/18).
- Matrix: `mm-above4g pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

Top-down search from `mmap_base` down to
the low limit (the model searches upward
from the hint), `mmap_address_hint_valid`.
