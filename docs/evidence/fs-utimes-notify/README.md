# `vfs_utimes` onto `notify_change` (fs-utimes-notify)

Unit id `fs-utimes-notify`. Image `edcf91a3…`
(`dist/build-record-fs-utimes-notify.json`).

## What changed

`vfs_utimes` now builds its `Iattr` (sentinel
handling unchanged) and hands it to the canonical
`notify_change`; its duplicated `may_setattr` /
`setattr_prepare` / direct-apply code is removed.
`notify_change`'s timestamp defaulting now only
fills fields whose base bit is still set, so
`UTIME_OMIT` correctly suppresses a stamp.
A touch stamps both times with a single `now`
(one tick past the newer stamp, no model clock).

## Verification

- Host cells: `utimes` 3/3 (touch expectations
  updated to the single-`now` shape), `notify`
  3/3, `chmod`/`chown`/`truncate`/`dentry_open`
  still pass.
- Matrix: `fs-utimes-notify pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.
