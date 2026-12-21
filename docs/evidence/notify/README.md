# `acpi_processor_notify` dispatch

Unit id `notify`. Image `aaff5e32…`
(`dist/build-record-notify.json`).

## What landed

`acpi_processor_notify` in `acpi-parse::power_exit`
(drivers/acpi/processor_driver.c:52): PERFORMANCE /
POWER / THROTTLING / HIGEST_PERF_CHANGED routing with
the limit-change netlink gate.

## Verification

- Host cells (`acpi-parse/tests/power_exit.rs`, 10/10).
- Matrix: `notify pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

Netlink event generation, notify-handler install.
