# `ksys_ftruncate` (fs-ksys-ftruncate)

Unit id `fs-ksys-ftruncate`. Image `48cb9d6e…`
(`dist/build-record-fs-ksys-ftruncate.json`).

## What landed

`ksys_ftruncate()` in `fs-core::truncate`
(fs/open.c:198): negative length → `-EINVAL`,
empty fd → `-EBADF`, else `do_ftruncate`
through the `FdTable` entry.

## Verification

- Host cells (`fs/core/tests/truncate.rs`, 3/3).
- Matrix: `fs-ksys-ftruncate pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

None for this wrapper.
