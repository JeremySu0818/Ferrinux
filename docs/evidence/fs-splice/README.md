# `do_splice` + pipe ring (fs-splice)

Unit id `fs-splice`. Image `e0493a8d…`
(`dist/build-record-fs-splice.json`).

## What landed

`fs-core::splice` (fs/splice.c:1303):

- Real pipe-buffer ring (`Pipe`, 16 buffers)
  with `splice_pipe_to_pipe` buffer moves and
  head-buffer splitting; no readers →
  `-EPIPE`, empty + `NONBLOCK` → `-EAGAIN`.
- `do_splice` dispatch: mode gates, offsets
  on pipes → `-ESPIPE`, self-splice →
  `-EINVAL`, `O_APPEND` → `-EINVAL`,
  `FMODE_PREAD`/`FMODE_PWRITE` checks,
  `rw_verify_area` on file legs, position
  advance on success.
- `splice_file_to_pipe` / `do_splice_from`
  via content hooks; missing ring/hook →
  `-ENOSYS`.

## Verification

- Host cells (`fs/core/tests/splice.rs`, 3/3).
- Matrix: `fs-splice pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

Blocking waits (`pipe_wait_*`), `SPLICE_F_*`
page-gift / move semantics, `PIPE_BUF`
atomicity, `fsnotify` / accounting, fd-table
lookup (handles are `FileTable` indices).
