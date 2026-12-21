# `do_mmap` file-mapping legs (mm-mmap-file)

Unit id `mm-mmap-file`. Image `0b047b04…`
(`dist/build-record-mm-mmap-file.json`).

## What landed

`do_mmap_inner` + `do_mmap_file` in the
`mm/mmap` crate (mm/mmap.c `mmap_region`
file legs), with a `FileMap` state model
(`f_mode`, append/swapfile, `path_noexec`,
`can_mmap_file`, `memfd_check_seals_mmap`):

- `MAP_SHARED`: swapfile → `-ETXTBSY`,
  append + `FMODE_WRITE` → `-EACCES`,
  `VM_SHARED`/`VM_MAYSHARE` set, cleared
  with `VM_MAYWRITE` when `!FMODE_WRITE`.
- `MAP_PRIVATE`: `!FMODE_READ` → `-EACCES`,
  `noexec` + `VM_EXEC` → `-EPERM` (else
  `VM_MAYEXEC` cleared), `!can_mmap` →
  `-ENODEV`, `VM_GROWSDOWN` → `-EINVAL`.
- Unknown type → `-EINVAL`; seals error
  propagates.
- Anonymous `MAP_SHARED` ignores `pgoff`.

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 11/11).
- Matrix: `mm-mmap-file pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`f_op->mmap` invocation, `hugetlb` / `MAP_DENYWRITE`
legs, `MAP_FIXED` unmapping of existing VMAs,
`mmap_prepare` / arch `__get_unmapped_area`
refinements, `VM_GROWSUP` (no such VMA bit in
this kernel).
