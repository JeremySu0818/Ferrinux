# `acpi_processor_setup_cpuidle_cx` collection

Unit id `cpuidle-cx`. Image `9f8646d6…`
(`dist/build-record-cpuidle-cx.json`).

## What landed

`acpi_processor_setup_cpuidle_cx` in
`acpi-parse::power_exit` (processor_idle.c:1090):
valid-state collection from `ACPI_IDLE_STATE_START`,
`max_cstate` bound (0 → 1), `CPUIDLE_STATE_MAX` cap.

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 4/4).
- Matrix: `cpuidle-cx pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`acpi_processor_setup_cpuidle_dev` LPI branch,
cpuidle state entry/exit, per-CPU `acpi_cstate` store.
