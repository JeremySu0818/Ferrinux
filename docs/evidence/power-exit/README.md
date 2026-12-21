# `acpi_processor_power_init`/`power_exit` flags

Unit id `power-exit`. Image `d9e436a6…`
(`dist/build-record-power-exit.json`).

## What landed

`acpi_processor_power_init` / `acpi_processor_power_exit`
/ `acpi_processor_thermal_exit` flag legs in
`acpi-parse::power_exit` (processor_idle.c:1151-1185,
processor_thermal.c:349-362).

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 3/3).
- Matrix: `power-exit pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

cpuidle device registration/unregistration,
`acpi_processor_setup_cpuidle_dev`, sysfs link
operations.
