# `acpi_processor_update_tsd_coord`

Unit id `tsd-coord`. Image `a02a58bb…`
(`dist/build-record-tsd-coord.json`).

## What landed

`acpi_processor_update_tsd_coord` in
`acpi-parse::throttling`
(drivers/acpi/processor_throttling.c:52-200): all-CPU
validity gate, domain grouping with
num_processors/coord_type agreement, mask copy to
members, self-only fallback on error.

## Verification

- Host cells (`acpi-parse/tests/throttling.rs`, 11/11).
- Matrix: `tsd-coord pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

cpumask allocation, per-CPU `pr` registry.
