# `_LPI` evaluation

Unit id `lpi`. Image `d281e726…`
(`dist/build-record-lpi.json`).

## What landed

`acpi-parse::lpi` (drivers/acpi/acpi_processor.c:1006-1185):
`acpi_processor_evaluate_lpi` top-level gate (≥4
elements, count == len−3, nonzero) and
`process_lpi_state_package` (entry method first,
FFH/integer legs, strict/non-strict defaults,
desc string).

## Verification

- Host cells (`acpi-parse/tests/lpi.rs`, 5/5):
  integer/FFH entry methods, space gate, strict
  defaults, short package, evaluate gates.
- Matrix: `lpi pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`acpi_processor_extract_lpi_info` first-level
filtering, hierarchy flattening (`flatten_lpi_states`),
composite states, `_LPI` AML dispatch.
