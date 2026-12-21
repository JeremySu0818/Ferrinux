# Fan hwmon read / visibility

Unit id `fan-hwmon`. Image `b62f7bae…`
(`dist/build-record-fan-hwmon.json`).

## What landed

hwmon legs in `acpi-parse::fan_core`
(drivers/acpi/fan_hwmon.c:18-147): current-FPS
lookup, sysfs visibility (acpi4/fine-grain/power
validity gates), fan input/target and power reads
with mW→µW scaling and overflow gates.

## Verification

- Host cells (`acpi-parse/tests/fan_core.rs`, 11/11).
- Matrix: `fan-hwmon pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`devm_hwmon_device_register_with_info` chip
registration, notify handler.
