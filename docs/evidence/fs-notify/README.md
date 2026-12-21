# `notify_change` canonical path (fs-notify)

Unit id `fs-notify`. Image `8ac4fd8f…`
(`dist/build-record-fs-notify.json`).

## What landed

`fs-core::notify` (fs/attr.c:427, fs/libfs.c:887):

- `notify_change`: `may_setattr`, symlink mode
  gate, timestamp defaulting from a caller
  `now`, `ATTR_KILL_PRIV` seam, `ATTR_KILL_SUID` /
  `ATTR_KILL_SGID` → `ATTR_MODE` translation, the
  kill-only early return, then the `i_op->setattr`
  seam or `simple_setattr`.
- `simple_setattr` / `setattr_copy`: the
  `setattr_prepare` + `ia_valid` field apply.
- `chmod_common` and `chown_common` refactored
  onto `notify_change` (their duplicated
  `may_setattr` / `setattr_prepare` / apply code
  removed). `Iattr` gained `ia_ctime`.

## Verification

- Host cells: `notify` 3/3 (new); `chmod` 4/4 and
  `chown` 3/3 still pass after the refactor
  (the `CAP_CHOWN`-only stranger case now
  correctly needs `CAP_FOWNER` for the mode
  re-check, matching pinned `setattr_prepare`).
- Matrix: `fs-notify pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`i_op->setattr`, `security_inode_need_killpriv`,
uid/gid user-namespace mapping checks, delegation
retry; `now` is caller-supplied (no model clock).
`vfs_utimes` and `do_truncate_setsize` still apply
through their landed gate legs.
