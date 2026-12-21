# Keyboard reset legs

Unit id `kbd-reset`. Image `6cf24a93…`
(`dist/build-record-kbd-reset.json`).

## What landed

`drivers/tty/kbd.rs`: `vt_reset_keyboard`,
`vt_reset_unicode`, `vt_get_kbd_mode_bit`,
`vt_set_kbd_mode_bit`, `vt_get_shift_state`
(keyboard.c:2207-2287).

## Verification

- Host cells (`drivers/tty/tests/kbd_ioctl.rs`, 15/15):
  reset defaults, mode-bit accessors, unicode reset.
- Matrix: `kbd-reset pass=20 fail=0 (of 20)`; workspace
  tests green; `drivers-tty` clippy-clean.
