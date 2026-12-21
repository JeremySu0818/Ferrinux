# FADT duty-cycle throttling get/set

Unit id `fadt-throttle`. Image `1d1fc850…`
(`dist/build-record-fadt-throttle.json`).

## What landed

`acpi-parse::fadt_throttling`
(drivers/acpi/processor_throttling.c:650-760):
`acpi_processor_get_throttling_fadt` (bit-4 enable +
duty-field decode) and
`acpi_processor_set_throttling_fadt` (range/flag/
platform-limit gates, clear-bit-4-first programming
sequence), preserving the upstream
`acpi_gbl_FADT.duty_offset` mask quirk. Port I/O is a
caller-supplied seam; writes are recorded in order.

## Verification

- Host cells (`acpi-parse/tests/fadt_throttling.rs`,
  6/6): get decode, unflagged, enable sequence,
  disable bit-4 clear, noop/force, rejection gates.
- Matrix: `fadt-throttle pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.
