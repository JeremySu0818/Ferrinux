# Privilege-bit drop correction (fs-attr-privs)

Unit id `fs-attr-privs`. Image `e9b25db2…`
(`dist/build-record-fs-attr-privs.json`).

## What changed (fidelity audit correction)

`do_truncate_setsize` previously cleared suid/sgid
unconditionally, and `chown_common` cleared sgid
unconditionally on non-directories. Upstream drops
them conditionally:

- New `fs-core::attr_privs`:
  `setattr_should_drop_sgid` (group-exec rule, group
  membership or `CAP_FSETID`),
  `setattr_should_drop_suidgid` (regular files only,
  caller without `CAP_FSETID`),
  `dentry_needs_remove_privs` (`IS_NOSEC` gate,
  `security_inode_need_killpriv` seam).
- `do_truncate_setsize` / `handle_truncate` /
  `do_ftruncate` now take the caller cred and drop
  only the indicated bits.
- `chown_common`: suid always killed on
  non-directories; sgid via
  `setattr_should_drop_sgid`.

## Verification

- Host cells: `attr_privs` 3/3 (new), `truncate`,
  `dentry_open` (incl. root-retains-privs), `chown`
  (incl. sgid kept for group member) all pass.
- Matrix: `fs-attr-privs pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.
