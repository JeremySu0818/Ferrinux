# `chdir` / `fchdir` (fs-chdir)

Unit id `fs-chdir`. Image `c1118936…`
(`dist/build-record-fs-chdir.json`).

## What landed

`fs-core::chdir` (fs/open.c:550, 571) with an
`FsPwd` cwd model: `do_chdir` (lookup hook with
`LOOKUP_FOLLOW | LOOKUP_DIRECTORY`, permission
check, `-ESTALE` retry) and `do_fchdir`
(`-EBADF` / `-ENOTDIR` gates, permission
check, pwd update).

## Verification

- Host cells (`fs/core/tests/chdir.rs`, 2/2).
- Matrix: `fs-chdir pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

Userspace-string `filename_lookup` (hook),
`failfs` root special case, `path_put`
refcounting.
