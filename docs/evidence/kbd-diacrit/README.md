# Diacritical accent table ioctls

Unit id `kbd-diacrit`. Image `ccba23c3…`
(`dist/build-record-kbd-diacrit.json`).

## What landed

`drivers/tty/kbd.rs`: `accent_table` state + all four
`vt_do_kdgkbdiacr` / `vt_do_kdgkbdiacruc` /
`vt_do_kdskbdiacr` / `vt_do_kdskbdiacruc` legs and the
`vt_do_diacrit` dispatch (keyboard.c:1735-1882), with
`conv_8bit_to_uni` / `conv_uni_to_8bit` over the
consolemap `USER_MAP` translations table (identity
default).

## Verification

- Host cells (`drivers/tty/tests/kbd_ioctl.rs`, 13/13):
  8-bit roundtrip, unicode roundtrip + dispatch,
  translation remap, perm/count-cap refusals.
- Matrix: `kbd-diacrit pass=20 fail=0 (of 20)`; workspace
  tests green; `drivers-tty` clippy-clean.

## Recorded absences

Real `def_font` / user-map loading into `translations`
(consolemap unit); the keypress-time accent composition
in `kbd_bh` / `do_receive`.
