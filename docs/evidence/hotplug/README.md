# `acpi_processor_hotplug`

Unit id `hotplug`. Image `cc17edf1…`
(`dist/build-record-hotplug.json`).

## What landed

`acpi_processor_hotplug` in `acpi-parse::power_exit`
(processor_idle.c:1006): boot-param gate, setup/device
gates, power-info re-run and conditional enable.

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 8/8).
- Matrix: `hotplug pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

cpuidle pause/lock, device enable/disable.
