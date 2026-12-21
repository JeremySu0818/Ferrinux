# `acpi_processor_get_cstate_info` dispatcher

Unit id `cstate-info`. Image `edc5b33e…`
(`dist/build-record-cstate-info.json`).

## What landed

`acpi_processor_get_cstate_info` in
`acpi-parse::power_info` (processor_idle.c:972-990):
zero states → `_CST` leg (reusing
`acpi_processor_get_power_info_cst`) → `-ENODEV`
FADT fallback → default → verify walk. `_CST` eval
and verify are caller seams.

## Verification

- Host cells (`acpi-parse/tests/power_info.rs`, 6/6):
  CST path, nocst fallback, absent fallback, eval
  error propagation, FADT failure propagation.
- Matrix: `cstate-info pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.
