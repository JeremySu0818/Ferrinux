# `vfs_poll` / `do_pollfd` (fs-poll)

Unit id `fs-poll`. Image `68bbf754…`
(`dist/build-record-fs-poll.json`).

## What landed

`fs-core::poll` (include/linux/poll.h:78,
fs/select.c:860):

- `vfs_poll`: no `f_op->poll` handler is
  `DEFAULT_POLLMASK`.
- `do_pollfd`: negative fd → 0, empty fd →
  `EPOLLNVAL`, filter = `demangle_poll(events)`
  plus forced `EPOLLERR` / `EPOLLHUP`, busy-flag
  reporting, mask filtering.
- `mangle_poll` / `demangle_poll` (identity on
  the union mask for this header pair).

## Verification

- Host cells (`fs/core/tests/poll.rs`, 3/3).
- Matrix: `fs-poll pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Wait-queue machinery (`poll_table_struct`),
`do_poll` timeout loop, `poll_schedule_timeout`.
