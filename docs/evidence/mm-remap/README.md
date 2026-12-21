# `remap_file_pages` emulation (mm-remap)

Unit id `mm-remap`. Image `40ac1fcf…`
(`dist/build-record-mm-remap.json`).

## What landed

`remap_file_pages()` in the `mm/mmap` crate
(mm/mmap.c:1101): non-zero `prot`, size wrap,
and `pgoff` wrap → `-EINVAL`; the target must
be a shared file VMA, with contiguous
same-file/same-flags VMAs extending the range;
re-mapped at `pgoff` with `MAP_SHARED |
MAP_FIXED | MAP_POPULATE` (plus `MAP_LOCKED`
when the source was locked) via
`do_mmap_file`.

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 16/16).
- Matrix: `mm-remap pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`security_mmap_file` hook, `mm_populate`
after remap, the `pr_warn_once` deprecation
warning, read-lock/recheck protocol.
