# Fan core `_FST`/`_FIF`/`_FPS` + state math

Unit id `fan-core`. Image `e994568c…`
(`dist/build-record-fan-core.json`).

## What landed

`acpi-parse::fan_core` (drivers/acpi/fan_core.c:72-330):
`acpi_fan_get_fst` (3-integer gate), `acpi_fan_get_fif`
(NNNN + step clamp 1..9), `acpi_fan_get_fps`
(NNNNN sub-packages, sort by speed), ACPI4 get/set
state math with last-step compensation, D0/D3 mapping.

## Verification

- Host cells (`acpi-parse/tests/fan_core.rs`, 6/6).
- Matrix: `fan-core pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`_FSL` execution, DSM trip points, hwmon attrs,
cooling-device registration.
