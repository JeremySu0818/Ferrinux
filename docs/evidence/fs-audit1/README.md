# Fidelity audit round 1: errno + name caps (fs-audit1)

Unit id `fs-audit1`. Image `191e73f6…`
(`dist/build-record-fs-audit1.json`).

## Findings (verified against the pinned headers)

- `vfs_rmdir` returned `-95` (EOPNOTSUPP) for a
  non-empty directory; upstream is `-ENOTEMPTY`
  (39, errno.h:20).
- `do_open` returned `-61` for `__O_REGULAR` on a
  non-regular file; pinned `EFTYPE` is 134
  (errno.h:125).
- `Dentry.name` was `[u8; 64]` and `d_alloc`
  rejected names > 64, contradicting `NAME_MAX`
  (255, uapi/linux/limits.h:12).
- `Inode.link_target` was `[u8; 64]` with silent
  truncation; now `[u8; 256]` with an explicit
  `-ENAMETOOLONG` past the model capacity.
- Hardcoded errno literals (`-2`, `-9`, `-21`) in
  `chmod.rs`, `create.rs`, `llseek.rs` replaced by
  named constants.

## Verification

- Regression cells: `dentry_name_max_255`,
  `rmdir_nonempty_is_enotempty`, EFTYPE `-134`.
- Matrix: `fs-audit1 pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.
