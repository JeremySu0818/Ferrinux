# `memfd_create` (fs-memfd)

Unit id `fs-memfd`. Image `b8fc4913…`
(`dist/build-record-fs-memfd.json`).

## What landed

`fs-core::memfd` (mm/memfd.c:415, 513):

- `sanitize_flags`: unknown bits (huge-page
  encoding only with `MFD_HUGETLB`), the
  `MFD_EXEC` / `MFD_NOEXEC_SEAL` conflict, and
  the `vm.memfd_noexec` scope defaulting /
  enforcement.
- `memfd_create`: `"memfd:<name>"` dentry,
  `O_LARGEFILE` file with the `FMODE_*` bits,
  `MFD_NOEXEC_SEAL` exec-bit clearing and
  initial `F_SEAL_EXEC`.

## Verification

- Host cells (`fs/core/tests/memfd.rs`, 2/2).
- Matrix: `fs-memfd pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Shmem/hugetlb backing, seal setting via
`F_ADD_SEALS` / `F_GET_SEALS`, the sysctl
namespace lookup (scope is a parameter).
