# Thermal zone temperature / trip-point legs

Unit id `thermal-zone`. Image `f48abdf0…`
(`dist/build-record-thermal-zone.json`).

## What landed

`acpi-parse::thermal_zone` (drivers/acpi/thermal.c):
`_TMP`/`_TZP` evaluation with `last_temp_dk` shift,
deci-Kelvin conversion, `thermal_get_trend`
(passive tc1/tc2, active threshold), and the
trip-point collection loop with tail invalidation.

## Verification

- Host cells (`acpi-parse/tests/thermal_zone.rs`,
  4/4): shift-on-failure, conversion/invalid, trends,
  trip loop + invalidation.
- Matrix: `thermal-zone pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.

## Recorded absences

`_PSV`/`_ACx` AML evaluation (`init_trip` seam),
`update_trip_devices`, polling workqueue, fan
control (`_FAN`), cooling-device registration.
