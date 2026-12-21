# timer_list wheel core + `iopl` shutdown fix

Unit id `timer-wheel`. Image `0035324f…`
(`dist/build-record-timer-wheel.json`).

## What landed

`time-timer::wheel` (kernel/time/timer.c, pinned v7.3.9):
`timer_setup`, `add_timer`, `del_timer`, `del_timer_sync`,
`mod_timer`, `run_timer_softirq`, `timer_pending` over a
fixed-capacity registry (single boot CPU, allocation-free).
Expiry is the wrap-safe `time_after_eq` test; firing order
is by expiry. The registry is the pendingness source of
truth; handle state is a mirror synced on every op.

Payload: `run_init` exercises the wheel against the live
`JIFFIES_64` (arm, early-run no-fire, mod/reschedule,
ordered fire, del-no-fire) with fail-loud gates.

## Defect found by verification

`SYS_GETPID` was mislabeled 172 (that is `SYS_IOPL`); the
dispatch returned 1 for `iopl(3)` without ever setting the
IOPL bits, so init's `uart_drain` `in` #GP'd in ring 3 on
every boot — QEMU exit 0 via triple-fault reset, and the
printk chunk completeness depended on a chardev flush race.
Fixed properly: `SYS_GETPID = 39`, `SYS_IOPL = 172`, a real
`SyscallSink::iopl` (root, level ≤ 3), and the saved-r11
IOPL patch in `syscall_dispatch_struct` (r11 slot at
`syscall_saved_rsp + 24`). Shutdown now exits via the
isa-debug-exit port (99) deterministically.

## Verification

- Host cells: `time-timer` wheel 10/10, `kernel-syscall`
  4/4 (iopl level/out-param legs).
- Matrix: `timer-wheel pass=20 fail=0 (of 20)`.
- Workspace tests green; `time-timer` + `kernel-syscall`
  clippy-clean.

## Recorded absences

Per-CPU `timer_base` hash wheel (256-slot `timer_vec`,
`next_expiry` maintenance, `timer_stats`), IRQ-context
`del_timer_sync` waiting, `__do_softirq` TIMER_SOFTIRQ
dispatch (the exercise calls `run_timer_softirq` directly),
and `calc_global_load` (the `do_timer` second leg).
