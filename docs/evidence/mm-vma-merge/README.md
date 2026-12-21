# Adjacent-VMA merging after flag changes (mm-vma-merge)

Unit id `mm-vma-merge`. Image `3c833fc3…`
(`dist/build-record-mm-vma-merge.json`).

## What landed

`merge_adjacent()` pass in the `mm/mmap`
crate, run at the end of `do_mprotect`,
`do_mlock`, `do_madvise`, and the `do_brk`
grow path: adjacent VMAs with identical
flags and file, contiguous `pgoff`, and no
special flags coalesce (the `vma_merge` legs
of `mprotect_fixup` / `mlock_fixup`).

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 15/15).
- Matrix: `mm-vma-merge pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

Full `vma_mergeable` policy (`VM_LOCKONFAULT`,
hugetlb, `anon_vma` sharing, merge flags),
`vma_modify` in-place merge during `madvise`
instead of a post-pass.
