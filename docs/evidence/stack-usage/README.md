# Stack-usage accounting (evidence)

Unit id `stack` (recurrence-audit queue item 8).
Image `a35cbbbb…` (`dist/build-record-stack.json`).

## What landed

- New crate `rust/kernel/exit`: `StackUsageTracker`
  (`lowest_to_date` state machine, exit.c:853 — only a
  strictly lower free count reports) and
  `probe_stack_not_used` (exit.c:804 !STACK_GROWSUP
  scan from the stack base for the first non-pattern
  word).
- `entry64` pattern-fills the 64 KiB boot stack with
  `0xDEADBEEFDEADBEEF` before calling `rust_main`.
- The f26b seam measures the live BSP stack through
  the probe + tracker and prints only on a new low
  water. Retired `kernel-tail::check_stack_usage_line`.

## Honest deviation

Ferrinux has no task-exit path yet (no fork/kworkers),
so the BSP stack stands in for the first exiting
kworker the reference kernel reports (`kworker/u16:1`
(89), 15128 bytes). The measurement itself is live
(5160–6280 bytes free across spot boots); comm/pid
will re-earn from a real `do_exit` when the task
substrate lands. The tracker is seeded with the
64 KiB effective stack size (C seeds with THREAD_SIZE,
which is its stack size).

## Verification

- Matrix: label **stack pass=20 fail=0 (of 20)**.
- Host tests: kernel-exit 3/3 (strictly-lower rule,
  bottom-up probe with sparse frames, untouched span);
  workspace 1119 individual tests, 0 failures.
  fmt clean, clippy clean.
