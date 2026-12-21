# VMA model + `do_mmap` (mm-mmap)

Unit id `mm-mmap`. Image `a6c89bf3…`
(`dist/build-record-mm-mmap.json`).

## What landed

New crate `rust/mm/mmap` (`no_std`,
`forbid(unsafe_code)`):

- `VmArea` / `MmStruct` value models with
  `find_vma` / `find_vma_intersection`.
- `get_unmapped_area` first-fit from
  `mmap_base` (zero hint = `mmap_base`).
- `mmap_region` sorted insertion with overlap
  and capacity rejection.
- `vm_flags_from` (`calc_vm_prot_bits` /
  `calc_vm_flag_bits` + the MAY* / SHARED legs).
- `do_mmap` validation: `len == 0` `-EINVAL`,
  `PAGE_ALIGN` overflow `-ENOMEM`, `pgoff`
  overflow `-EOVERFLOW`, `map_count` limit
  `-ENOMEM`, `MAP_FIXED_NOREPLACE` →
  `MAP_FIXED`, `READ_IMPLIES_EXEC`.

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 3/3).
- Matrix: `mm-mmap pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

RB + interval tree (sorted array stands in),
`f_op->mmap` / file-mapping gates, `MAP_FIXED`
unmapping of existing VMAs, `mmap_prepare` /
`__get_unmapped_area` arch refinements,
page-fault handling.
