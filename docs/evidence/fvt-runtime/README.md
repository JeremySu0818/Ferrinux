# F.VT runtime layer: `vc_allocate` / `con_install` / `con_shutdown` / `con_cleanup`

Unit id `fvt-runtime`. Image `73caa8e1…`
(`dist/build-record-fvt-runtime.json`).

## What landed

The post-`con_init` console lifecycle in `drivers/tty/vt.rs`:

- `visual_init` / `vc_init` / `reset_terminal` / `set_origin` /
  `reset_vc` / `reset_palette` / `set_palette` / `set_cursor` /
  `hide_cursor` / `update_screen` / `csi_j` generalized from the
  single `vt.vc` to a target `&mut VcData` (visibility facts
  passed explicitly), so one implementation serves console 0
  (`con_init`) and runtime consoles alike.
- `VtCore::cons` (`vc_cons[num].d`, num >= 1) + `port_tty`
  (`vc->port.tty` presence) runtime tables.
- `vc_allocate` (vt.c:1086-1145): range check (-ENXIO),
  already-allocated return, slot claim (the `kzalloc_obj` static
  shape), `visual_init`, geometry bounds (-EINVAL), static
  screenbuf capacity (-ENOMEM) + zeroing, `global_cursor_default`
  defaulting, `vc_init(vc, 1)`.
- `con_install` (vt.c:3742-3770 vc lifecycle): allocate-or-reuse
  + "still being freed" check (-ERESTARTSYS) + install ledger;
  `con_close` (no-op, defer to shutdown), `con_shutdown`
  (port.tty clear), `con_cleanup` (visual_deinit + slot free).

Payload: the f7 `con_init` cell exercises console 1 end-to-end
over the LIVE VGA device — allocate, geometry/state gates,
erase-fill gate, install, double-install refusal, close,
shutdown, cleanup — then leaves the endstate exactly as the
golden (console 0 only). Upstream is silent here; the gates
are fail-loud state checks (0x1251-0x1259).

## Verification

- Host cells (`drivers/tty/tests/fvt_runtime.rs`, 4/4):
  console-1 geometry/complement/palette/tab-stop state,
  idempotence + range, install/shutdown/cleanup lifecycle,
  multi-console independence.
- Matrix: `fvt-runtime pass=20 fail=0 (of 20)`; workspace
  tests green; `drivers-tty` and `acpi-parse` clippy-clean.

## Recorded absences (unchanged)

`tty_port_init` / `INIT_WORK(SAK_work)` / `tty_port_install` /
winsize / termios legs (tty-substrate era), `con_set_default_unimap`
(consolemap), `vcs_make_sysfs` + `vt_notifier_call_chain`
(sysfs/notifier era), `con_deinit` (vgacon crate has no deinit
leg), the console_timer blank/restore legs, selection/SAK
workqueues, `con_switch`/`con_scroll`/`vc_scrollback`, and
`vt_ioctl` keyboard legs remain open follow-ons.
