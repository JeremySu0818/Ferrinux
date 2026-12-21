# Battery `_BIX` fallback + `_BST` cache window

Unit id `battery-fallback`. Image `ebca32da…`
(`dist/build-record-battery-fallback.json`).

## What landed

`battery_info_method` + `battery_state_cache_hit`
in `acpi-parse::battery` (drivers/acpi/battery.c:570-623):
`_BIX`-first selection with broken-package revision
skip, `_BST` cache window check.

## Verification

- Host cells (`acpi-parse/tests/battery.rs`, 8/8).
- Matrix: `battery-fallback pass=20 fail=0 (of 20)`;
  workspace tests green; `acpi-parse` clippy-clean.
