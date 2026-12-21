# `do_mlock` / `do_munlock` (mm-mlock)

Unit id `mm-mlock`. Image `7b2f3dbb…`
(`dist/build-record-mm-mlock.json`).

## What landed

`do_mlock()` / `do_munlock()` in the
`mm/mmap` crate (mm/mlock.c:619):

- `can_do_mlock` → `-EPERM`; start aligned
  down, length aligned up by the page offset.
- `RLIMIT_MEMLOCK` accounting with
  already-locked pages in the range discounted
  and `CAP_IPC_LOCK` bypass; over-limit →
  `-ENOMEM`.
- Boundary splits, `VM_LOCKED` set/clear,
  `locked_vm` adjusted only for pages whose
  flag actually changes. `VM_SPECIAL` VMAs
  are skipped (`vma_supports_mlock` leg).

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 13/13).
- Matrix: `mm-mlock pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`VM_LOCKONFAULT` / `MCL_ONFAULT` handling,
`__mm_populate`, `mlock_fixup` merging,
`count_mm_mlocked_page_nr` precision for
partial overlaps beyond the page count,
secretmem / `vma_is_secretmem` leg.
