# Init identity syscalls (syscall-identity)

Unit id `syscall-identity`. Image `ee7ad6b2…`
(`dist/build-record-syscall-identity.json`).

## What landed

`kernel/syscall` dispatch: `SYS_GETEUID`
(107), `SYS_GETEGID` (108), `SYS_GETSID`
(124), `SYS_GETPGID` (121) — init is
effective root and its own session/process-
group leader (id 1).

## Verification

- Host cells (`kernel/syscall/tests/syscall_cells.rs`, 6/6).
- Matrix: `syscall-identity pass=20 fail=0 (of 20)`;
  workspace tests green; clippy-clean.

## Recorded absences

Non-init credential/session state (no task
model in the dispatch era).
