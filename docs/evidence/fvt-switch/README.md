# Console switching + scrollback

Unit id `fvt-switch`. Image `a5342edb…`
(`dist/build-record-fvt-switch.json`).

## What landed

- `drivers/tty/vt.rs`: `redraw_screen` (vt.c:957-1016, the
  is_switch arm extracted from `update_screen` into a shared
  `redraw_block`), `switch_screen`, `complete_change_console`,
  `change_console` (AUTO path), `set_console`,
  `scrolldelta`, and the full `console_callback` leg order
  (want_console switch, do_poke_blanked_console, scrollback,
  blank expiry).
- `drivers/tty/vgacon.rs`: `vgacon_scrolldelta`
  (vgacon.c:139-177) with the VRAM-wrap offset arithmetic.

## Verification

- Host cells (`drivers/tty/tests/fvt_switch.rs`, 5/5):
  unallocated-target refusal, fg/master-display switch
  both ways, guards (same/unallocated/graphics),
  scrollback origin movement with the clamp at the
  un-scrolled base, is_switch=FALSE stability.
- Matrix: `fvt-switch pass=20 fail=0 (of 20)`; workspace
  tests green; `drivers-tty` clippy-clean.

## Recorded absences

The VT_PROCESS handshake (`kill_pid` / `vt_pid` /
`VT_RELDISP` / `complete_change_console`'s acqsig leg —
process era; `vt_mode.mode` is always VT_AUTO here),
`vt_move_to_console` (suspend/resume), `vt_set_leds`
(keyboard), `vt_event_post` / `notify_update` consumers,
`tty0dev` sysfs notify, and the workqueue deferral
(`console_callback` runs synchronously).
