# Fan DSM trip points

Unit id `fan-dsm`. Image `d62254dd…`
(`dist/build-record-fan-dsm.json`).

## What landed

DSM legs in `acpi-parse::fan_core`
(drivers/acpi/fan_core.c:333-455): granularity
overflow gate, `acpi_fan_speed_valid`, the two-range
`acpi_fan_dsm_start` sequence, and the
roundup/rounddown trip-window math.

## Verification

- Host cells (`acpi-parse/tests/fan_core.rs`, 9/9).
- Matrix: `fan-dsm pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`acpi_evaluate_dsm` transport, DSM feature-bit
check, notify handler.
