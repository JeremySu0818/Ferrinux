# `do_epoll_ctl` (fs-epoll-ctl)

Unit id `fs-epoll-ctl`. Image `dd3ee23b…`
(`dist/build-record-fs-epoll-ctl.json`).

## What landed

`fs-core::epoll_ctl` (fs/eventpoll.c:2654, 2741)
with the watch-list on `Eventpoll`:

- `file_can_poll` gate (`-EPERM`), epoll identity
  and self-nesting (`-EINVAL`), the
  `EPOLLEXCLUSIVE` rules (MOD forbidden; ADD
  rejects epoll targets and out-of-set bits).
- `EPOLL_CTL_ADD` (`-EEXIST`, events gain
  `EPOLLERR|EPOLLHUP`), `EPOLL_CTL_DEL`
  (`-ENOENT`), `EPOLL_CTL_MOD` (`-ENOENT`, and
  `-EINVAL` on exclusive watches).

## Verification

- Host cells (`fs/core/tests/epoll_ctl.rs`, 2/2).
- Matrix: `fs-epoll-ctl pass=20 fail=0 (of 20)`;
  workspace tests green; `fs-core` clippy-clean.

## Recorded absences

`ep_ctl_lock` nesting / deadlock checks,
`ep_insert` poll registration and the ready
list; `EPOLLWAKEUP` capability clearing.
