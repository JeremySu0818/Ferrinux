# `acpi_soft_cpu_online` / `acpi_soft_cpu_dead`

Unit id `soft-cpu`. Image `0cdad8a1…`
(`dist/build-record-soft-cpu.json`).

## What landed

`acpi_soft_cpu_online` + `acpi_soft_cpu_dead` in
`acpi-parse::power_exit` (processor_driver.c:94-135):
first-time start vs re-online sequence ordering,
dead-CPU re-evaluation.

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 11/11).
- Matrix: `soft-cpu pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
