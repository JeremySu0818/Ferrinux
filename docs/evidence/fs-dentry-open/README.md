# `do_dentry_open` / `handle_truncate` (fs-dentry-open)

Unit id `fs-dentry-open`. Image `a4332ee6…`
(`dist/build-record-fs-dentry-open.json`).

## What landed

`fs-core::dentry_open` (fs/open.c:934, fs/namei.c:4292):

- `do_dentry_open`: inode binding, `O_PATH` empty-fops
  path, readcount / write-access acquisition with
  `special_file` exemption, `FMODE_ATOMIC_POS`,
  `f_op` installation (`-ENODEV` cleanup), `->open`
  hook, `FMODE_OPENED` / `CAN_READ` / `CAN_WRITE` /
  `LSEEK` result bits, open-flag clearing, `O_DIRECT`
  gate, cleanup paths.
- `handle_truncate`: write access, `do_truncate`
  setsize (`i_size = 0`, suid/sgid priv-drop),
  access release.

## Verification

- Host cells (`fs/core/tests/dentry_open.rs`, 5/5):
  read regular, write access + flag clearing, O_PATH,
  `-ENODEV` / hook-error / `O_DIRECT` cleanups,
  truncate setsize, special-file detection.
- Matrix: `fs-dentry-open pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`security_file_open`, `fsnotify_open_perm_and_set_mode`,
`break_lease`, `file_ra_state_init` (0 seams),
`truncate_inode_pages` page-cache half of
`do_truncate`, `file_get_write_access` inode-tryget
failure modeling beyond the liveness check.
