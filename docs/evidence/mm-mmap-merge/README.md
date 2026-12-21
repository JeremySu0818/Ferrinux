# `mmap_region` merging + `MAP_FIXED` unmap (mm-mmap-merge)

Unit id `mm-mmap-merge`. Image `f6d5a02e…`
(`dist/build-record-mm-mmap-merge.json`).

## What landed

- `mmap_region` merges with an adjacent
  previous (and then next) VMA when flags,
  file, `pgoff` contiguity, and non-special
  status match (`vma_merge_new_range` leg).
  A gap-filling mapping merges both sides.
- `do_mmap` with `MAP_FIXED` unmaps the
  target range first (`unmap_region` leg)
  instead of rejecting the overlap.
- `MAP_FIXED_NOREPLACE` over an occupied
  range returns `-EEXIST` (was previously
  silently converted to `MAP_FIXED`).

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 14/14).
- Matrix: `mm-mmap-merge pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

Full `vma_mergeable` policy (merge flags,
`VM_LOCKONFAULT`, hugetlb, `anon_vma` sharing),
`MAP_FIXED` page-table teardown semantics,
`mmap_prepare` / `__get_unmapped_area` arch
refinements.
