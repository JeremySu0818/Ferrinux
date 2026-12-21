# `do_mprotect` (mm-mprotect)

Unit id `mm-mprotect`. Image `cae4d488…`
(`dist/build-record-mm-mprotect.json`).

## What landed

`do_mprotect()` in the `mm/mmap` crate
(mm/mprotect.c:871):

- Grow-bit conflict, alignment, zero-length,
  `PAGE_ALIGN` overflow, and `arch_validate_prot`
  gates; first-VMA coverage.
- Boundary splitting via `split_vma` (pgoff
  advanced on the right part), access-bit
  replacement, `MAY*` → `-EACCES` checks.

## Verification

- Host cells (`mm/mmap/tests/mmap_tests.rs`, 5/5).
- Matrix: `mm-mprotect pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`pkey_mprotect`, `PROT_GROWSDOWN` / `PROT_GROWSUP`
range expansion, `mprotect_fixup` VMA merging,
TLB flush and page-table updates.
