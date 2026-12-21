# `close_range` (fs-close-range)

Unit id `fs-close-range`. Image `aca3b260…`
(`dist/build-record-fs-close-range.json`).

## What landed

`fs-core::close_range` (fs/file.c:761, 775, 818):

- Flag mask (`CLOSE_RANGE_UNSHARE` /
  `CLOSE_RANGE_CLOEXEC`) and `fd > max_fd`
  `-EINVAL` gates.
- `range_cloexec`: set close-on-exec on the
  allocated fds in range; `range_close`: clear
  them.

## Verification

- Host cells (`fs/core/tests/close_range.rs`, 3/3).
- Matrix: `fs-close-range pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`CLOSE_RANGE_UNSHARE` table duplication (single
model table), `filp_close` on cleared entries.
