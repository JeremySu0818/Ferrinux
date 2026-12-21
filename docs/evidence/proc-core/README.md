# processor_core phys-id mapping

Unit id `proc-core`. Image `86d3f194…`
(`dist/build-record-proc-core.json`).

## What landed

`acpi-parse::processor_core` (drivers/acpi/processor_core.c):
MADT subtable walk with the first-entry-break semantics,
`map_lapic_id` / `map_x2apic_id` / `map_lsapic_id`,
`acpi_get_phys_id`, `acpi_map_cpuid`, `acpi_get_cpuid`.

## Verification

- Host cells (`acpi-parse/tests/processor_core.rs`, 3/3):
  first-entry break, X2APIC uid gates, cpuid legs.
- Matrix: `proc-core pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`map_mat_entry` (_MAT fallback), GICC/RINTC/CorePIC
arms, `get_madt_table()` caching.
