# `dup` / `dup2` / `dup3` (fs-dup)

Unit id `fs-dup`. Image `ef4c6d40…`
(`dist/build-record-fs-dup.json`).

## What landed

`fs-core::dup` (fs/file.c:1296, 1427, 1466, 1485)
over the `FdTable`, plus `FdTable::install_replace`:

- `dup_fd`: lowest free fd for the same file.
- `ksys_dup3`: `O_CLOEXEC`-only flag mask,
  same-fd `-EINVAL`, `newfd >= nofile` and
  missing source `-EBADF`, replace semantics.
- `dup2`: the `newfd == oldfd` corner case.

## Verification

- Host cells (`fs/core/tests/dup.rs`, 3/3).
- Matrix: `fs-dup pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`filp_close` / file refcounting on the replaced
entry, `expand_files` growth (bounded by the
fixed table capacity).
