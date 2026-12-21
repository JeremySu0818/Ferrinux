# `do_fcntl` + fd table (fs-fcntl)

Unit id `fs-fcntl`. Image `4d818195…`
(`dist/build-record-fs-fcntl.json`).

## What landed

- `fs-core::fdtable`: `FdTable` / `FdEntry`
  (file handle + per-fd `FD_CLOEXEC`),
  `alloc_fd` (`-EINVAL` past `RLIMIT_NOFILE`,
  `-EMFILE` when full), `install`,
  `get/set_close_on_exec`.
- `fs-core::fcntl` (fs/fcntl.c:39, 447): the
  fd/file-flag cases — `F_DUPFD` /
  `F_DUPFD_CLOEXEC`, `F_DUPFD_QUERY`, `F_GETFD` /
  `F_SETFD`, `F_GETFL`, `F_CREATED_QUERY`, and
  `setfl` with the append-only `O_APPEND`,
  `O_NOATIME` ownership, non-FIFO `O_DIRECT`
  gates and the `SETFL_MASK` assignment.
  Lock/lease/owner/pipe/memfd/rw-hint/delegation
  helpers are caller seams (`-EINVAL` when
  unmodeled).

## Verification

- Host cells (`fs/core/tests/fcntl.rs`, 3/3):
  dup/cloexec, setfl mask and gates, helper seams.
- Matrix: `fs-fcntl pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.
