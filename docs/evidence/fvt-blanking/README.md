# Console blanking: `do_blank_screen` / `do_unblank_screen` / `poke_blanked_console`

Unit id `fvt-blanking`. Image `ad929104…`
(`dist/build-record-fvt-blanking.json`).

## What landed

- `drivers/tty/vgacon.rs`: `vgacon_blank` (vgacon.c:802-830)
  with `vga_vesa_blank` / `vga_vesa_unblank` / `vga_pal_blank`
  and the `VgaState` register save block; the `VesaBlankMode`
  enum.
- `drivers/tty/vt.rs`: the `BlankState` machine,
  `do_blank_screen` / `do_unblank_screen` /
  `poke_blanked_console` / `blank_screen_t` /
  `console_callback_blank` (vt.c:4667-4821) over the
  `time-timer` wheel, `arm_console_timer` /
  `set_console_blank_time`, and the `con_init` blankinterval
  leg through the real `timer_setup` + arming path
  (blankinterval == 0 on the pinned config → disarmed,
  payload-gated).
- `drivers-tty` gains the `time-timer` dependency.

## Verification

- Host cells (`drivers/tty/tests/fvt_blanking.rs`, 8/8):
  timer-expiry palette blank, poke unblank + re-arm, poke
  when unblanked, ignore_poke, entering-gfx VRAM fill,
  vesa-off-interval wait, graphics-mode non-blank, no-op
  unblank, zero-interval no-arm.
- Matrix: `fvt-blanking pass=20 fail=0 (of 20)`.
- Workspace tests green; `drivers-tty` clippy-clean.

## Recorded absences

The workqueue itself (`schedule_work`/`console_work` run
synchronously in this model — same state transitions, no
console_lock era), `want_console` switching and scrollback
in `console_callback`, `console_blank_hook` consumers,
`vt_event_post`/`notify_update` consumers, `set_console_blank_time`
as a sysfs/ctl entry (the core_param parse is the payload
cmdline era), and `vga_vesa_blank`'s `raw_spin_lock_irq`
legs.
