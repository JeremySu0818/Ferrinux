# F.VTc — vt `con_init` + vgacon payload integration evidence

Unit: F.VTc (payload integration of the F.VTb crate slices: `con_init`
as the FIRST `.con_initcall` cell + the efi-gated `vgacon_register_screen`
install leg + `register_console(&vt_console_driver)` silent no-op +
functional endstate gates). Design: `docs/design/fvt-vt-console.md`.

## Spot boot with the live-state probe (throwaway, removed pre-commit)

`spot-boot-with-live-probe.log` — flag boot (`console=ttyS0 panic=-1
ferrinux.meminfo`, mem=2048, q35/qemu64/smp4, image sha256
`f2b5532a50bf6578ad4f609f46304cf34584f6749a3838a02684b8d01936f6f7`),
251 lines, ended `FERRINUX-MB5A: done, requesting orderly shutdown`.

The throwaway probe line (L67) captured the LIVE SeaBIOS-era VGA state
the model consumes, once, as evidence:

```
FERRINUX-PROBE fvt1: res0A=0d res0B=0e misc=67 cr06=bf ox=00 oy=0000 pts=0010 mode=00 bx=0003 vga=01 v0=0720 v1=0720
```

* `res0A=0d res0B=0e` — the FIRST CRTC 0x0A/0x0B data reads during
  `vgacon_set_cursor_size`'s read-modify-write: SeaBIOS leaves the
  cursor START=0x0D/END=0x0E (underline shape, upper bits clear).
  The endstate gate masks `(res0A&0xC0)|13 == 13`,
  `(res0B&0xE0)|14 == 14` against the CAPTURED values, never an
  assumption.
* `misc=0x67` — MISC output register 0x3CC (not gated; context).
* `ox=00 oy=0000` — LIVE `screen_info.orig_x/orig_y` (cursor at the
  origin; drives the CR 0E/0F pos_word gate = 0).
* `pts=0010` — orig_video_points = 16 (font height).
* `mode=00 bx=0003 vga=01` — the LIVE si fields the golden family
  pins: not mono (mode!=7), ega_bx low != 0x10 (color VGA branch),
  isVGA=1 (the VGA+ arm, not VLFB 0x23/EFI 0x70).
* `v0=0720 v1=0720` — VRAM[0..2) words = `' '`|attr 0x07: the
  SeaBIOS-cleared text buffer the save_screen copy seeds; the
  endstate gate asserts the full 2000-word VRAM == model shadow.

Golden-order confirmation at the REAL print site: L65 jiffies →
L66 `Console: colour VGA+ 80x25` (vt.c:3904 pr_info site inside the
f7 cell) → L69 `printk: console [ttyS0] enabled` → L70 ACPI — the
golden L115→L116→L117→L118 sequence (the FERRINUX-PROBE line and the
blank line it left are probe artifacts, removed with the probe).

All f7 endstate gates (0x1241/0x1242 CRTC readbacks, 0x1243 cursor
shape vs residue, 0x1245 VRAM==shadow, 0x1246 object endstate,
0x1247 ioport census, registry `n==0` after the silent
`register_console` NoMatch, `n==1` at the F.11b 0x1110 gate) passed
through the boot's end.

## Iteration findings (from the probe boots)

1. Gate 0x1206 fired on the first spot boot: the claim must be C's
   `request_resource(&ioport_resource, &vga_console_resource)` with
   the STATIC resource `flags = IORESOURCE_IO` (vgacon.c:275-285) —
   NOT `request_region` (no IORESOURCE_BUSY, no busy-split). The
   adapter + all three ioport censuses carry flags `IORESOURCE_IO`.
2. Gate 0x1233 fired on the second spot boot: `Console::new` defaults
   all three fn-presence flags true; `vt_console_driver` has NO
   `.match` — the payload + the printk host cell
   `vt_console_driver_nomatch_is_silent_noop` pin `has_match: false`.

## Matrix fvt1 — 20/20

`matrix.out` final line: `MATRIX fvt1 pass=20 fail=0` (image
`cd795b7243b4c140e6ebf472c83c3038282cddee6aa39e9c944ab3e6c921cfc2`,
`build-record-fvt1.json`). All seven boot configs (reg 256/512/2048/4096,
flag 256/512/2048) reached `FERRINUX-MB5A: done, requesting orderly
shutdown` with every checker DIFF-PASS. `attempts.txt`: flag256 took 3
attempts — both failed attempts (`logs/attempts/flag256.try{1,2}.log`)
are the known pre-existing host-side PIT flake
(`FERRINUX-PANIC-MODEL: tsc era pit-fail out of model 0x0`, the
sanctioned retry sentinel), unrelated to this unit; all other configs
first-try.
