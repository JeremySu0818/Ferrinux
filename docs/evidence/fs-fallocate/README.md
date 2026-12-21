# `vfs_fallocate` / `ksys_fallocate` (fs-fallocate)

Unit id `fs-fallocate`. Image `1c11fe94…`
(`dist/build-record-fs-fallocate.json`).

## What landed

`fs-core::fallocate` (fs/open.c:256, 351) with all
gates over the landed tables:

- offset/len validity, mode-mask and mode
  exclusivity (`PUNCH_HOLE` needs `KEEP_SIZE`;
  `COLLAPSE`/`INSERT`/`WRITE_ZEROES` forbid it),
  `FMODE_WRITE`, append-only and immutable
  `-EPERM`, swapfile `-ETXTBSY`, FIFO `-ESPIPE`,
  directory `-EISDIR`, non-reg/non-blk `-ENODEV`,
  `offset + len` overflow and `s_maxbytes`
  `-EFBIG`, absent handler `-EOPNOTSUPP`.
- `ksys_fallocate`: `-EBADF` gate.

## Verification

- Host cells (`fs/core/tests/fallocate.rs`, 2/2):
  mode/overflow/size gates and type/state gates.
- Matrix: `fs-fallocate pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`f_op->fallocate` handler (caller seam);
`security_file_permission`, `fsnotify_file_area_perm`
and `fsnotify_modify` recorded as 0 / no-op.
