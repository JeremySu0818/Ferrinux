# `acpi_processor_get_info` PBLK + `_SUN` legs

Unit id `pblk`. Image `a9be4763…`
(`dist/build-record-pblk.json`).

## What landed

`acpi_processor_get_info_pblk` +
`acpi_processor_get_info_sun` in
`acpi-parse::processor_info` (acpi_processor.c:390-408):
NULL/length-6 PBLK gates, FADT duty publication,
`_SUN` slot fix.

## Verification

- Host cells (`acpi-parse/tests/processor_info.rs`, 4/4).
- Matrix: `pblk pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
