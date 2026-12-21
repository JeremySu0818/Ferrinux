# `do_munmap` (mm-munmap)

Unit id `mm-munmap`. Image `0779292e…`
(`dist/build-record-mm-munmap.json`).

## What landed

`do_munmap()` in the `mm/mmap` crate
(mm/vma.c:1751):

- Unaligned start, out-of-task-size, or
  zero-length aligned range → `-EINVAL`.
- No overlapping VMA → successful no-op.
- Overlapping VMAs are removed or split/trimmed
  at the boundaries, with `vm_pgoff` advanced
  on the right remainder.

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 4/4).
- Matrix: `mm-munmap pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

Page-table teardown (`zap_page_range`), file
unmapping (`f_op->unmap`), userfaultfd
completion, VMA merge policy.
