# Permission differential oracle (fs-perm-oracle)

Unit id `fs-perm-oracle`. Image `d8642650…`
(`dist/build-record-fs-perm-oracle.json`).

## What landed

`tools/differential/perm_oracle.c`: a verbatim C
transcription of `acl_permission_check` /
`generic_permission` from the pinned `fs/namei.c`
(nop idmap, no POSIX ACLs, capability bit model).
`rust/fs/core/tests/permission_oracle.rs`: 3276
generated cases (13 modes × 3 uids × 3 gids × 4
capability sets × 7 masks) asserted against the
Rust `generic_permission`.

## Verification

- Oracle test: 3276/3276 cases pass.
- Matrix: `fs-perm-oracle pass=20 fail=0 (of 20)`;
  workspace tests green.

This is independent differential verification of
the permission walk, not a self-referential unit
test: expected values come from the upstream C
logic compiled separately.
