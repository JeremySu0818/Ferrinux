# `acpi_processor_driver_exit` sequence

Unit id `driver-exit`. Image `d027af13…`
(`dist/build-record-driver-exit.json`).

## What landed

`acpi_processor_driver_exit` in `acpi-parse::power_exit`
(processor_driver.c:297): cpufreq/cpuhp/driver/idle
teardown order.

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 15/15).
- Matrix: `driver-exit pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
