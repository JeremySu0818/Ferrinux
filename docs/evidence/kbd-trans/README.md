# USER_MAP trans_new ioctls

Unit id `kbd-trans`. Image `21d17251…`
(`dist/build-record-kbd-trans.json`).

## What landed

`drivers/tty/kbd.rs`: `con_set_trans_new` /
`con_get_trans_new` (consolemap.c:390-413) over the
`USER_MAP` translations table — wholesale replace /
copy-out, feeding the existing `conv_8bit_to_uni` /
`conv_uni_to_8bit` legs.

## Verification

- Host cells (`drivers/tty/tests/kbd_ioctl.rs`, 14/14):
  default 0xf000|c marker, replace + conversion legs,
  readback.
- Matrix: `kbd-trans pass=20 fail=0 (of 20)`; workspace
  tests green; `drivers-tty` clippy-clean.

## Recorded absences

`update_user_maps` inverse pagedict rebuilds (font
era), `con_set_trans_old` / `con_get_trans_old`
(`conv_uni_to_pc` font lookup), font load/set
(`PIO_FONTSET`).
