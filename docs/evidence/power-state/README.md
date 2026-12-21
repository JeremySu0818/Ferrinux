# `acpi_processor_power_state_has_changed` gate

Unit id `power-state`. Image `aa087f67…`
(`dist/build-record-power-state.json`).

## What landed

`acpi_processor_power_state_has_changed` in
`acpi-parse::power_exit` (processor_idle.c:1026):
boot-param / setup gates, CPU-0 + ACPI idle driver
dance selection.

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 9/9).
- Matrix: `power-state pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

Device unregister/re-register loop, idle driver
un/register, per-CPU power re-init.
