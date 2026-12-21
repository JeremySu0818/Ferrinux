# Fan attr `show_state` formatting

Unit id `fan-attr`. Image `de36e3f8…`
(`dist/build-record-fan-attr.json`).

## What landed

`fan_attr_show_state` in `acpi-parse::fan_core`
(drivers/acpi/fan_attr.c:19): the
`control:trip:speed:noise*100:power\n` rendering with
`not-defined` sentinels.

## Verification

- Host cells (`acpi-parse/tests/fan_core.rs`, 12/12).
- Matrix: `fan-attr pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`fan_speed_rpm` / `fine_grain_control` show legs
(trivial wrappers over `_FST`/`fif`), sysfs file
creation/teardown.
