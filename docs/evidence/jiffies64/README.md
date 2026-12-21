# `get_jiffies_64` seqcount read loop

Unit id `jiffies64`. Image `7effb12b…`
(`dist/build-record-jiffies64.json`).

## What landed

`time_timer::get_jiffies_64` (kernel/time/jiffies.c:47-57):
the `read_seqcount_begin` → read `jiffies_64` →
`read_seqcount_retry` loop, over the existing
`jiffies_seq_read_begin` / `jiffies_seq_retry` helpers. A
generic `get_jiffies_64_from` reader seam keeps the retry
loop host-testable against a scripted writer interleaving.

## Verification

- Host cells (`time-timer/tests/jiffies64_cells.rs`, 2/2):
  clean read, retry when the sequence moves mid-read.
- Payload gate in `f7c_timer_irq_works`: the seqcount read
  equals the direct `JIFFIES_64` read between ticks.
- Matrix: `jiffies64 pass=20 fail=0 (of 20)`; workspace
  tests green; `time-timer` clippy-clean.
