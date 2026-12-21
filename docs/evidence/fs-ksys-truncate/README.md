# `ksys_truncate` (fs-ksys-truncate)

Unit id `fs-ksys-truncate`. Image `47bd1464…`
(`dist/build-record-fs-ksys-truncate.json`).

## What landed

`ksys_truncate()` in `fs-core::truncate`
(fs/open.c:129): negative length → `-EINVAL`,
`filename_lookup` via a caller hook with
`LOOKUP_FOLLOW`, `vfs_truncate`, single
`-ESTALE` retry with `LOOKUP_REVAL`.

## Verification

- Host cells (`fs/core/tests/truncate.rs`, 4/4).
- Matrix: `fs-ksys-truncate pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

Userspace-string `filename_lookup` (no
pathname resolver yet); the `-ESTALE` retry
is unreachable while `vfs_truncate` never
returns `-ESTALE` in the model.
