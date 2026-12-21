# `_LPI` hierarchy flattening

Unit id `lpi-flatten`. Image `ca39aa72…`
(`dist/build-record-lpi-flatten.json`).

## What landed

`combine_lpi_states` + `flatten_lpi_states` in
`acpi-parse::lpi` (acpi_processor.c:1198-1270):
integer-parent address addition (autopromotable
refusal), parent-address win, latency max/sum, desc
`local+parent`, enable_parent_state gating, the
`ACPI_PROCESSOR_MAX_POWER` cap.

## Verification

- Host cells (`acpi-parse/tests/lpi.rs`, 8/8 incl.
  combine legs and flatten gates).
- Matrix: `lpi-flatten pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.

## Recorded absences

`acpi_processor_extract_lpi_info` parent-walk loop
(ACPI namespace traversal), `acpi_processor_get_lpi_info`
orchestration, FFH LPI probe.
