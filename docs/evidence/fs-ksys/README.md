# `ksys_read` / `ksys_write` / `ksys_pread64` / `ksys_pwrite64` (fs-ksys)

Unit id `fs-ksys`. Image `29c9e76d…`
(`dist/build-record-fs-ksys.json`).

## What landed

`fs-core::ksys` (fs/read_write.c:730, 741, 755, 776)
over the landed `vfs_read` / `vfs_write`:

- `ksys_read` / `ksys_write`: `-EBADF` gate,
  `f_pos` writeback only when seekable and the
  transfer succeeded (`file_ppos` NULL model).
- `ksys_pread64` / `ksys_pwrite64`: negative
  position `-EINVAL` first, `-EBADF`, the
  `FMODE_PREAD` / `FMODE_PWRITE` `-ESPIPE` gates;
  `f_pos` untouched.

## Verification

- Host cells (`fs/core/tests/ksys.rs`, 2/2):
  writeback / non-seekable / failure paths and
  the pread/pwrite gate ordering.
- Matrix: `fs-ksys pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`->read` / `->write` hooks and `access_ok`
(user-pointer validation) are caller seams, as in
`read_write`.
