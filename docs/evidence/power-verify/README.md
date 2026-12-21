# C-state verification

Unit id `power-verify`. Image `5dd1a1fc…`
(`dist/build-record-power-verify.json`).

## What landed

`acpi-parse::power_verify`
(drivers/acpi/processor_idle.c:322-470):
`acpi_processor_power_verify_c3` (PIIX4 erratum,
bm-check cache, bm_control/_CST, WBINVD gates),
`acpi_cst_latency_sort` (latency-only swaps),
`acpi_processor_power_verify` (C1/C2/C3 validity,
buggy-latency detection + sort, working count).

## Verification

- Host cells (`acpi-parse/tests/power_verify.rs`,
  6/6): count, C2-address skip, C3 gates, bm cache
  reuse, buggy-latency sort, invalid-skip sort.
- Matrix: `power-verify pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.

## Recorded absences

LAPIC timer / TSC state checks (callback seam),
`acpi_processor_power_init_bm_check` arch leg,
BM_RLD write, `lapic_timer_propagate_broadcast`.
