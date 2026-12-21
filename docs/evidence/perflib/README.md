# `_PCT` / `_PSS` probing

Unit id `perflib`. Image `30a679e5…`
(`dist/build-record-perflib.json`).

## What landed

`acpi-parse::perflib`
(drivers/acpi/processor_perflib.c:216-417):
`acpi_processor_get_performance_control` (`_PCT`:
exactly two ≥15-byte buffer entries → control/status
`acpi_pct_register`s) and
`acpi_processor_get_performance_states` (`_PSS`:
six-integer states, the upstream `last_invalid`
gap-fill quirk — next valid overwrites the first hole
and `last_invalid` advances; all-invalid rejected,
trailing invalid run shrinks `state_count`). The AMD
MSR fixup is a caller-supplied callback, run before
validation as upstream.

## Verification

- Host cells (`acpi-parse/tests/perflib.rs`, 8/8):
  `_PCT` valid/rejections, `_PSS` all-valid, gap-fill
  quirk, leading-invalid rescue, u32-KHz overflow,
  absent/bad entry, fixup ordering.
- Matrix: `perflib pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`_PCT`/`_PSS` AML dispatch, `amd_fixup_frequency` MSR
leg (callback seam), `acpi_processor_get_performance_info`
orchestration, cpufreq governor consumption.
