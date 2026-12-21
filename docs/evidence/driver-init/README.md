# `acpi_processor_driver_init` sequence

Unit id `driver-init`. Image `08162fa1…`
(`dist/build-record-driver-init.json`).

## What landed

`acpi_processor_driver_init` in `acpi-parse::power_exit`
(processor_driver.c:242): cpufreq notifier, idle
driver, driver/cpuhp registration, unwind on failure.

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 14/14).
- Matrix: `driver-init pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`acpi_processor_throttling_init`, invariance
calculations, SMT rescan, cpuhp registration.
