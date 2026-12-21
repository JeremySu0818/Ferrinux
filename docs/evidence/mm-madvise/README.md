# `do_madvise` (mm-madvise)

Unit id `mm-madvise`. Image `9f6b4370…`
(`dist/build-record-mm-madvise.json`).

## What landed

`do_madvise()` in the `mm/mmap` crate
(mm/madvise.c:2007):

- `madvise_behavior_valid` for the pinned
  config (`CONFIG_KSM` / `CONFIG_TRANSPARENT_HUGEPAGE`
  unset): KSM / THP / collapse / guard /
  poison behaviors → `-EINVAL`.
- `check_input_range` gates: unaligned start,
  `PAGE_ALIGN` wrap, `start + len` overflow;
  `len == 0` is success.
- Coverage walk: no overlapping VMA →
  `-ENOMEM`; a gap inside the range applies
  the behavior then returns `-ENOMEM`.
- Flag behaviors: `NORMAL` / `SEQUENTIAL` /
  `RANDOM`, `DONTFORK` / `DOFORK` (`VM_SPECIAL`
  gate), `WIPEONFORK` (file/shared gate) /
  `KEEPONFORK`, `DONTDUMP` / `DODUMP`.
- `MADV_REMOVE` unmaps via `do_munmap`;
  page-level behaviors (`WILLNEED` /
  `DONTNEED` / `DONTNEED_LOCKED` / `FREE` /
  `COLD` / `PAGEOUT` / `POPULATE_*`) do
  coverage only, with no VMA effect.

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 10/10).
- Matrix: `mm-madvise pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

Page-table effects of the page-level
behaviors, `VM_DROPPABLE` / `VM_MIXEDMAP`
legs of `VM_SPECIAL`, `can_madvise_modify`
(`-EPERM`) checks, `MADV_REMOVE` per-VMA
subrange splitting, `madvise_dontneed_free`
lock handling.
