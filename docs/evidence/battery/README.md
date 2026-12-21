# Battery `_BIF`/`_BIX`/`_BST` extraction

Unit id `battery`. Image `4b57d5b8…`
(`dist/build-record-battery.json`).

## What landed

`acpi-parse::battery` (drivers/acpi/battery.c:414-660):
`extract_package` over the `_BIF`/`_BIX`/`_BST`
offset tables, info/state quirk legs (percentage
capacity, ThinkPad mAh, degraded full-charge, s16
rate fix), `acpi_battery_is_full`.

## Verification

- Host cells (`acpi-parse/tests/battery.rs`, 6/6).
- Matrix: `battery pass=20 fail=0 (of 20)`; workspace
  tests green; `acpi-parse` clippy-clean.

## Recorded absences

`_BIX`-broken fallback loop, `_BST` cache window,
`acpi_battery_clean_unprintable_chars`, power-supply
registration.
