# `exit` + init identity syscalls (syscall-exit)

Unit id `syscall-exit`. Image `285e226b…`
(`dist/build-record-syscall-exit.json`).

## What landed

- `kernel/syscall`: `SYS_EXIT` (60),
  `SYS_GETUID` (102), `SYS_GETGID` (104),
  `SYS_GETPPID` (110), `SYS_GETTID` (186).
  `exit` routes to a new `SyscallSink::exit`
  (the init task cannot exit); identity
  syscalls return the root/init values.
- Payload `InitSyscallSink::exit`: prints
  `Attempted to kill init! exitcode=0x%08x`
  (kernel/exit.c) and halts.

## Verification

- Host cells (`kernel/syscall/tests/syscall_cells.rs`, 6/6).
- Matrix: `syscall-exit pass=20 fail=0 (of 20)`;
  workspace tests green; payload clippy adds
  no warnings.

## Recorded absences

Non-init task exit (`do_exit` lifecycle),
`exit_group`, `getsid`/`getpgid`.
