# `do_futimens` (fs-futimens)

Unit id `fs-futimens`. Image `dcd7dd0f…`
(`dist/build-record-fs-futimens.json`).

## What landed

`do_futimens()` in `fs-core::utimes`: the
fd form of `vfs_utimes`, resolving the
file's path from `f_path` (unknown file →
`-EBADF`).

## Verification

- Host cells (`fs/core/tests/utimes.rs`, 4/4).
- Matrix: `fs-futimens pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

None for this wrapper.
