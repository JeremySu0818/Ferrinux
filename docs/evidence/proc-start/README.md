# `__acpi_processor_start` orchestration

Unit id `proc-start`. Image `fe6e8d16…`
(`dist/build-record-proc-start.json`).

## What landed

`acpi_processor_start` in `acpi-parse::power_exit`
(processor_driver.c:154): CPPC probe (tolerated),
power/PSS/thermal init, notify install, thermal/
power exit unwind on failure, `previously_online`
on success.

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 12/12).
- Matrix: `proc-start pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
