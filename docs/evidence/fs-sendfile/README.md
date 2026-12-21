# `do_sendfile` (fs-sendfile)

Unit id `fs-sendfile`. Image `9052cadf…`
(`dist/build-record-fs-sendfile.json`).

## What landed

`fs-core::sendfile::do_sendfile`
(fs/read_write.c:1305): input/output mode
gates, `FMODE_PREAD` for an explicit position
(`-ESPIPE`), `rw_verify_area` on both sides,
`MAX_RW_COUNT` clamp, `s_maxbytes` cap
(`pos >= max` → `-EOVERFLOW`, else shorten),
transfer-hook dispatch, `f_pos` / `*ppos`
advance on success, final `pos > max` →
`-EOVERFLOW`.

## Verification

- Host cells (`fs/core/tests/sendfile.rs`, 2/2).
- Matrix: `fs-sendfile pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`do_splice_direct` / `splice_file_to_pipe`
implementations (hook), `SPLICE_F_NONBLOCK`
handling, `MAX_NON_LFS` for 32-bit compat,
`add_rchar`/`add_wchar` accounting, fd-table
lookup (handles are `FileTable` indices).
