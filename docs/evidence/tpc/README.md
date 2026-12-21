# `_TPC` platform limit

Unit id `tpc`. Image `27f7f7d0…`
(`dist/build-record-tpc.json`).

## What landed

`acpi_processor_get_platform_limit` in
`acpi-parse::throttling`: `_TPC` integer evaluation
truncated to `int`, `-ENODEV` when absent, `ignore_tpc`
skip.

## Verification

- Host cells (`acpi-parse/tests/throttling.rs`, 8/8
  total incl. truncation and ignore_tpc).
- Matrix: `tpc pass=20 fail=0 (of 20)`; workspace
  tests green.
