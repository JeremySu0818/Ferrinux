# `_CST` control claim + PCC cpufreq init

Unit id `cst-claim`. Image `9cd8e5bd…`
(`dist/build-record-cst-claim.json`).

## What landed

`acpi_processor_claim_cst_control` +
`acpi_pcc_cpufreq_init` in `acpi-parse::processor_add`
(acpi_processor.c:180, 798): NULL/already-claimed
short-circuits, SMI write, PCCH device gate.

## Verification

- Host cells (`acpi-parse/tests/processor_add.rs`, 6/6).
- Matrix: `cst-claim pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.
