# `do_pipe` / `do_pipe2` (fs-pipe)

Unit id `fs-pipe`. Image `e87c9c44…`
(`dist/build-record-fs-pipe.json`).

## What landed

`fs-core::pipe` (fs/pipe.c:1009, 1065, 1100, 1115):

- `create_pipe_files`: one shared FIFO inode,
  write end (`O_WRONLY`) and read end
  (`O_RDONLY`), `O_NONBLOCK` / `O_DIRECT` from
  the flags, `FMODE_NOWAIT` / `FMODE_NONOTIFY_PERM`.
- `do_pipe_flags`: the flag mask
  (`O_CLOEXEC` / `O_NONBLOCK` / `O_DIRECT` /
  `O_NOTIFICATION_PIPE`), two `alloc_fd`s with
  the error-path fd release.
- `FdTable::alloc_fd` now reserves the slot
  immediately (upstream `get_unused_fd_flags`
  semantics) with an `is_installed` distinction;
  `dup` / `fcntl` query paths use it.

## Verification

- Host cells: `pipe` 2/2; `fcntl` 3/3, `dup` 3/3,
  `close_range` 3/3 still pass after the
  reservation change.
- Matrix: `fs-pipe pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`pipe_inode_info` readers/writers bookkeeping,
watch-queue init for `O_NOTIFICATION_PIPE`,
`filp_close` / refcounts.
