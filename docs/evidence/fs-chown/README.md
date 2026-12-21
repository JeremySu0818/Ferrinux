# `chown_common` / `do_fchownat` (fs-chown)

Unit id `fs-chown`. Image `6fe39561…`
(`dist/build-record-fs-chown.json`).

## What landed

`fs-core::chown` (fs/open.c:788, 836):

- `chown_common`: `-1` keep sentinels, `may_setattr`
  + `setattr_prepare` gates, setuid/setgid clearing
  on non-directories.
- `do_fchownat`: flag validation and lookup.

## Verification

- Host cells (`fs/core/tests/chown.rs`, 2/2):
  owner/cap rules, suid clearing, flags/lookup.
- Matrix: `fs-chown pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`setattr_should_drop_sgid` group-executable rule
(model: unconditional sgid clearing on
non-directories), user-namespace uid mapping
(nop idmap), delegation retry.
