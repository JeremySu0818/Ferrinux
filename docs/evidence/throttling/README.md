# `_PTC` / `_TSS` / `_TSD` throttling probing

Unit id `throttling`. Image `969e2285…`
(`dist/build-record-throttling.json`).

## What landed

`acpi-parse::throttling`
(drivers/acpi/processor_throttling.c:400-640):
`acpi_processor_get_throttling_control` (`_PTC`: two
15-byte buffer entries, `bit_width + bit_offset <= 32`),
`acpi_processor_get_throttling_states` (`_TSS`:
five-integer states, nonzero `freqpercentage`), and
`acpi_processor_get_tsd` (`_TSD`: single five-integer
package, `num_entries == 5` / `revision == 0`, unknown
`coord_type` clears `tsd_valid_flag` and forces
`SW_ALL`).

## Verification

- Host cells (`acpi-parse/tests/throttling.rs`, 7/7):
  `_PTC` valid/width/count/non-buffer, `_TSS`
  valid/zero-freq/bad entry/alloc, `_TSD` all coord
  types, unknown-coord fallback, field gates.
- Matrix: `throttling pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`_TPC` platform limit, FADT fallback orchestration,
throttling get/set duty-cycle legs, `_TSD` shared
cpumask population (value-model flag/type only).
