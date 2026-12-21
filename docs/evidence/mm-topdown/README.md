# Top-down `get_unmapped_area` (mm-topdown)

Unit id `mm-topdown`. Image `585617ed…`
(`dist/build-record-mm-topdown.json`).

## What landed

`get_unmapped_area_topdown()` in the
`mm/mmap` crate (`__get_unmapped_area`,
`VM_UNMAPPED_AREA_TOPDOWN`): a zero hint
selects the highest page-aligned gap of at
least `len` below `mmap_base`, top-aligned
(the first mapping's end is `mmap_base`).
`mmap_region` also merges with the *next*
VMA, so top-down insertions below an
existing VMA coalesce when mergeable.

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 18/18).
- Matrix: `mm-topdown pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

Hint-failure fallback to the top-down search
(the hint path searches upward only),
`mmap_address_hint_valid`, `VM_UNMAPPED_AREA_
BOTTOMUP` / `STRICT` variants, `high_limit`
task-size handling for 32-bit syscalls.
