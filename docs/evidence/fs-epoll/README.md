# `epoll_create` / `epoll_create1` (fs-epoll)

Unit id `fs-epoll`. Image `55e95ebd…`
(`dist/build-record-fs-epoll.json`).

## What landed

`fs-core::epoll` (fs/eventpoll.c:2509, 2545):

- `EpollTable` registry (`ep_alloc`).
- `do_epoll_create`: `EPOLL_CLOEXEC`-only flag
  mask, `O_RDWR` file over an anon inode.
- `epoll_create`: the legacy size must be
  positive, then `do_epoll_create(0)`.

## Verification

- Host cells (`fs/core/tests/epoll.rs`, 2/2).
- Matrix: `fs-epoll pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

Watch-list management (`epoll_ctl`), waiting
(`epoll_pwait`), and the event queue.
