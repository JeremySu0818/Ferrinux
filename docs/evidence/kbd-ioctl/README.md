# Keyboard ioctl legs

Unit id `kbd-ioctl`. Image `d5826c0f…`
(`dist/build-record-kbd-ioctl.json`).

## What landed

`drivers/tty/kbd.rs` (drivers/tty/vt/keyboard.c +
vt_ioctl.c:240-440):

- `KbdStruct` per console + `KbdTable` (`kbd_table`,
  `key_maps` with `K_ALLOCATED` markers, `func_table`,
  `key_down`, shift state, LED globals).
- `vt_do_kdskbmode` / `vt_do_kdgkbmode` /
  `vt_do_kdskbmeta` / `vt_do_kdgkbmeta`.
- `vt_kdgkbent` / `vt_kdskbent` with the full `max_vals`
  table, allocation/deallocation, `K_SAK` cap gate.
- `vt_do_kdskled` (KDGKBLED/KDSKBLED/KDGETLED/KDSETLED)
  with the synchronous `kbd_bh` LED recompute.
- `vt_kdsetmode` returning the blank/unblank side-effect
  action for the fg console.
- `do_compute_shiftstate` over the down-key bitmap.

## Verification

- Host cells (`drivers/tty/tests/kbd_ioctl.rs`, 9/9):
  mode/meta roundtrips, unallocated-map reads, allocation
  + deallocate, SAK cap, unicode high-type leg, shift
  recompute, LED flags/lights, kdsetmode legs.
- Matrix: `kbd-ioctl pass=20 fail=0 (of 20)`; workspace
  tests green; `drivers-tty` clippy-clean.

## Recorded absences

KDGETKEYCODE/KDSETKEYCODE (input-core keycode
translation, `-ENODEV` default), KIOCSOUND/KDMKTONE
(PIT speaker), KDADDIO/KDENABIO (ioperm), KDKBDREP
(`kbd_rate`), diacritical tables, `defkeymap` load
(map 0 starts all-`K_HOLE`), KDGKBSENT/KDSKBSENT
`func_table` string legs (model present; string copy
legs land with the user-copy era).
