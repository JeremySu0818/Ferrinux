# vc_selection entry + paste_selection assembly

Unit id `selection-entry`. Image `cce737f0…`
(`dist/build-record-selection-entry.json`).

## What landed

`drivers/tty/selection.rs`: `vc_selection`
(1-based coordinate clamping, SELCLEAR, ps/pe + swap,
console switch, mouse-report gate) and
`paste_selection`'s buffer assembly (bracketed-paste
wrappers).

## Verification

- Host cells (`drivers/tty/tests/selection_tests.rs`,
  7/7): dispatch clamping + selection, bracketed and
  raw paste, SELCLEAR.
- Matrix: `selection-entry pass=20 fail=0 (of 20)`;
  workspace tests green; `drivers-tty` clippy-clean.

## Recorded absences

`mouse_report` delivery, the tty ldisc receive loop /
throttle wait in `paste_selection`, `set_selection_kernel`'s
fg_console lookup.
