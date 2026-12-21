# `acpi_processor_setup_cpuidle_states` dispatcher

Unit id `cpuidle-states`. Image `0fb9ba87…`
(`dist/build-record-cpuidle-states.json`).

## What landed

`acpi_processor_setup_cpuidle_states` in
`acpi-parse::power_exit` (processor_idle.c:949):
power-flag gate, LPI vs C-state branch selection.

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 7/7).
- Matrix: `cpuidle-states pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.
