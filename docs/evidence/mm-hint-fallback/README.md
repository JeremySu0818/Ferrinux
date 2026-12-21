# Hint-failure fallback (mm-hint-fallback)

Unit id `mm-hint-fallback`. Image `84099fd4…`
(`dist/build-record-mm-hint-fallback.json`).

## What landed

`get_unmapped_area` hint handling now matches
`__get_unmapped_area`: a hint that overlaps
the next VMA (or exceeds `task_size`) goes
directly to the top-down search instead of
scanning upward.

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 19/19).
- Matrix: `mm-hint-fallback pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`vm_start_gap` / `stack_guard_gap` handling in
the hint check, `mmap_address_hint_valid`.
