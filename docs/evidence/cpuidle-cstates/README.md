# `acpi_processor_setup_cstates` mapping

Unit id `cpuidle-cstates`. Image `4631cb3f…`
(`dist/build-record-cpuidle-cstates.json`).

## What landed

`acpi_processor_setup_cstates` in
`acpi-parse::power_exit` (processor_idle.c:760):
`C%d` naming, latency × factor, safe_state_index
(C1/C2), s2idle gating, TIMER_STOP/TLB/RCU flags.

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 6/6).
- Matrix: `cpuidle-cstates pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.

## Recorded absences

`lapic_timer_needs_broadcast` (seam), idle entry
routines, poll-state init.
