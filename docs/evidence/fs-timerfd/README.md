# `timerfd_create` (fs-timerfd)

Unit id `fs-timerfd`. Image `2278211f…`
(`dist/build-record-fs-timerfd.json`).

## What landed

`fs-core::timerfd` (fs/timerfd.c:424):

- `TimerfdTable` registry carrying the clock id
  and flags.
- `timerfd_create`: `TFD_CREATE_FLAGS` mask and
  the five-clock set (`-EINVAL`), the alarm
  `CAP_WAKE_ALARM` gate (`-EPERM`), `O_RDWR`
  file over an anon inode with `FMODE_NOWAIT`.

## Verification

- Host cells (`fs/core/tests/timerfd.rs`, 2/2).
- Matrix: `fs-timerfd pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Arming / expiry (hrtimer and alarm backends),
settime / read semantics.
