# `do_eventfd` (fs-eventfd)

Unit id `fs-eventfd`. Image `406e4153…`
(`dist/build-record-fs-eventfd.json`).

## What landed

`fs-core::eventfd` (fs/eventfd.c:379):

- `EventfdTable` registry with the `eventfd_ida`
  identity counter.
- `do_eventfd`: `EFD_FLAGS_SET` mask (`-EINVAL`),
  ctx allocation, `O_RDWR` file over an anon
  inode with `FMODE_NOWAIT`, fd install with the
  cloexec flag.

## Verification

- Host cells (`fs/core/tests/eventfd.rs`, 2/2).
- Matrix: `fs-eventfd pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Eventfd read/write/poll semantics (counter
arithmetic, semaphore mode, waitqueues).
