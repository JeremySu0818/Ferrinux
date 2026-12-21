# `vfs_copy_file_range` (fs-copy-range)

Unit id `fs-copy-range`. Image `e8824315…`
(`dist/build-record-fs-copy-range.json`).

## What landed

`fs-core::copy_file_range` (fs/read_write.c:1557):

- Flag mask (`COPY_FILE_SPLICE` only).
- `generic_copy_file_checks`: dirs → `-EISDIR`,
  non-regular → `-EINVAL`, mode / `O_APPEND`
  → `-EBADF`; cross-sb rules (SPLICE allowed,
  copy-op identity, else `-EXDEV`); immutable
  → `-EPERM`, swapfile → `-ETXTBSY`, offset
  wrap → `-EOVERFLOW`, EOF shortening,
  `generic_write_check_limits`, same-file
  overlap → `-EINVAL`.
- `rw_verify_area` on both sides, zero-count
  success, `MAX_RW_COUNT` clamp for splice /
  hook-less copies, then the `->copy_file_range`
  hook (missing → `-ENOSYS`).

## Verification

- Host cells (`fs/core/tests/copy_file_range.rs`, 2/2).
- Matrix: `fs-copy-range pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`do_splice_direct` fallback, `remap_file_range`
(clone) path, `i_size_max` leg of
`generic_write_check_limits`, `f_pos` advance
in the syscall wrapper, `security_file_permission`
(seam: always ok).
