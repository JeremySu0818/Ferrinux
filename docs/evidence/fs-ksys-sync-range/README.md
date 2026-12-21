# `ksys_sync_file_range` (fs-ksys-sync-range)

Unit id `fs-ksys-sync-range`. Image `e7a2e71c…`
(`dist/build-record-fs-ksys-sync-range.json`).

## What landed

`ksys_sync_file_range()` in `fs-core::sync_range`
(fs/sync.c): fd lookup through the `FdTable`,
empty fd → `-EBADF`, then `sync_file_range`.

## Verification

- Host cells (`fs/core/tests/sync_range.rs`, 3/3).
- Matrix: `fs-ksys-sync-range pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

None for this wrapper.
