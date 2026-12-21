# CPPC `_PSD` parse

Unit id `cppc-psd`. Image `779922a3…`
(`dist/build-record-cppc-psd.json`).

## What landed

`acpi_get_psd` in `acpi-parse::cppc_probe`
(drivers/acpi/cppc_acpi.c:479-545): optional `_PSD`
(`AE_NOT_FOUND` → 0), single-element package, the
"NNNNN" extract into `struct acpi_psd_package`, and
the `num_entries == 5` / `revision == 0` /
`coord_type ∈ {SW_ALL, SW_ANY, HW_ALL}` gates; all
rejections return `-EFAULT`.

## Verification

- Host cells (`acpi-parse/tests/cppc_probe.rs`, 10/10
  total): optional + valid fill, outer-count,
  non-package, short inner, non-integer, and each
  field gate.
- Matrix: `cppc-psd pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
