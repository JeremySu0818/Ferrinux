# `do_getcwd` (fs-getcwd)

Unit id `fs-getcwd`. Image `0a5d636b…`
(`dist/build-record-fs-getcwd.json`).

## What landed

`do_getcwd()` in `fs-core::chdir` (fs/d_path.c:
414): walk the dentry parent chain from the
process cwd to the root, build the absolute
path, return the length including the NUL;
`size` too small → `-ERANGE`, unlinked /
missing pwd → `-ENOENT`.

## Verification

- Host cells (`fs/core/tests/chdir.rs`, 3/3).
- Matrix: `fs-getcwd pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

`prepend_path` mount-crossing (`(unreachable)`
fallback), `PATH_MAX` truncation path,
`d_unlinked` via `d_flags` (model: `d_inode
== NIL`).
