# F.VT — the VT console layer: con_init + vgacon re-earn golden L116

Status: DESIGN (drafted 2026-12-20, pinned rev v7.3.9, cites
line-verified against /home/jeremy/ferrinux-ref/linux 2026-12-20).

## 1. Purpose and golden surface

Golden line (reference-m256-boot.log L116):

    Console: colour VGA+ 80x25

produced by `con_init` (drivers/tty/vt/vt.c:3904-3907,
`console_initcall(con_init)` :3915). Today the line is the M-B.25
`mb25_console_announce` derivation (main.rs:5829): the vgacon
display_desc branch chain is computed over the RUNTIME zeropage
screen_info and the line is printed at the walk position with NO
console objects behind it — an announcement-only model, tracked in
docs/inventory/08 (F.VT). This unit replaces it with the REAL
con_init + vgacon_startup + the single-console init sequence and
re-earns the line from vt.c's pr_info site; the synthetic
derivation is removed only after the window is re-earned.

Everything else the CON_INITCALL walk prints stays as landed in
F.11b (the ttyS0 line from the real register_console in the walk);
the vt_console_driver's own register_console is SILENT on the
golden path (§5.7) and is verified by STATE gates.

## 2. Baseline configuration (line-verified from the golden build's .config)

`/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config`:
CONFIG_VT=y, CONFIG_VT_CONSOLE=y (vt.c:3910 `register_console
(&vt_console_driver)` leg LIVE), CONFIG_VGA_CONSOLE=y,
CONFIG_DUMMY_CONSOLE=y (fallback only — never taken on the golden
family), CONFIG_NULL_TTY not set. `MAX_NR_CONSOLES 63`,
`MIN_NR_CONSOLES 1` (include/uapi/linux/vt.h:12-13) → con_init
allocates EXACTLY ONE vc_data (:3887 loop). `MAX_NR_CON_DRIVER 16`
(vt.c:110). `static int blankinterval;` (vt.c:181) is 0 at boot →
the `mod_timer(&console_timer, ...)` leg (:3882-3885) is DEAD
(no timer-substrate dependency).

## 3. Inputs (all LIVE)

1. The runtime zeropage `screen_info` — captured by the boot stub's
   faithful `set_video`/`store_mode_params`/`probe_cards`
   reproduction (rust/arch/x86/boot/setup.S:367+, baseline
   video.c/video-bios.c legs). Fields per
   include/uapi/linux/screen_info.h (`orig_video_mode` @+6,
   `orig_video_cols` @+7, `orig_video_ega_bx` @+0xa,
   `orig_video_lines` @+0xe, `orig_video_isVGA` @+0xf,
   `orig_video_points` @+0x10). The SeaBIOS/QEMU family yields
   mode!=7, cols=80, lines=25, (ega_bx&0xff)!=0x10, isVGA!=0 →
   the VGA+ branch; the payload GATES these live values (drift =
   fail-loud, §6), never hardcodes.
2. The real VGA hardware (QEMU q35 std VGA = 1234:1111 at 00:01.0):
   legacy ports 0x3C0-0x3DF + VRAM window at 0xB8000 (identity
   mapped; SeaBIOS leaves the legacy window enabled — the golden C
   kernel performed the identical accesses at this era).
3. The F.11b console registry (printk::console) + the CON_INITCALL
   link.ld section (currently ONE cell: `f6_univ8250_console_init`;
   main.rs:11718-11728).

## 4. Leg map (what lands vs what stays recorded-unmodeled)

### 4.1 vgacon_startup (drivers/video/console/vgacon.c:184-369)

- no_vga gates :188-198 (VLFB/EFI/isVGA-null/cols/lines zero,
  VGA16 modes 0x0D/0x0E/0x10/0x12/0x6A) → the dummy_con path is
  out-of-model detection (S-1), NEVER a silent fallback.
- State assignment :216-218 (video_num_lines/cols from screen_info,
  vgabase NULL).
- The colour branch :258-317 (golden): `vga_can_do_color = true`,
  `vga_vram_base = 0xb8000`, ports 0x3D4/0x3D5
  (VGA_CRT_IC/VGA_CRT_DC); the `(ega_bx & 0xff) != 0x10` +
  `isVGA` arm → VIDEO_TYPE_VGAC, desc "VGA+" (:275-284); the
  request_resource legs (the LIVE F.10c resource tree — the "vga+"
  0x3C0-0x3DF ioport claim lands in the REAL tree, mirroring C).
- THE PALETTE PROGRAM (real device traffic, :291-307): 16 x
  {inb 0x3DA (VGA_IS1_RC); outb i,0x3C0 x2}; outb 0x20,0x3C0;
  then 16 x
  {outb color_table[i],0x3C8; outb r/g/b,0x3C9 x3} with the pinned
  color_table/default_red/grn/blu arrays (vgacon.c:53-147).
- `VGA_MAP_MEM` (:327) = the direct 0xB8000 identity in the
  payload's [0,4 GiB) identity map (recorded: no ioremap era).
- THE VRAM PRESENCE PROBE (:335-357): 2 u16 reads, AA55/55AA
  pattern pair writes + readback x2, restore — REAL 0xB8000
  accesses; a probe failure = the dummy_con path = out-of-model
  (S-2).
- :359-367 (VGAC family): `vga_hardscroll_enabled =
  vga_hardscroll_user_enable` (module default TRUE per
  :110-118 — verify at implement time), font height =
  screen_info.orig_video_points (LIVE), scan_lines = font*lines,
  xres = cols*VGA_FONTWIDTH (8 — vgacon.c:63), yres = scan_lines.
- return "VGA+".

### 4.2 con_init (vt.c:3849-3913) — the golden slice

- console_lock()/console_unlock(): the payload token model
  (F.11b precedent), state-gated (lock depth).
- conswitchp: installed by `vgacon_register_screen` in the
  setup_arch era (R-1 RESOLVED, §10). con_init :3856-3858
  `if (!conswitchp) conswitchp = &dummy_con;` must NOT fire on the
  golden family — if conswitchp is NULL here it is a broken
  install leg = fail-loud (S-1), never the silent dummy fallback.
- `display_desc = conswitchp->con_startup()` (:3859) = §4.1.
- the registered_con_driver[] first-free-slot fill (:3865-3877):
  con=conswitchp, desc, flag=CON_DRIVER_FLAG_INIT, first=0,
  last=MAX_NR_CONSOLES-1 (62); table[16] static (slab deviation,
  §5.9).
- con_driver_map[63] fill (:3879-3880).
- the blankinterval leg (:3882-3885): INERT (blankinterval 0) —
  the console_timer itself is the recorded unmodeled obligation.
- the single-vc loop (:3887-3896): `vc_cons[0].d = kzalloc
  (struct vc_data)` + INIT_WORK(SAK) + tty_port_init +
  visual_init(vc,0,true) + vc_screenbuf = kzalloc(vc_screenbuf_size)
  + vc_init(vc, 0 || !con_save_screen → do_clear=FALSE because
  vga_con HAS con_save_screen).
- fg_console=0; master_display_fg = vc (:3897-3898).
- set_origin(vc) (:901-913 → vgacon_set_origin :1105-1113: NO CR
  reads in v7.3.9 — origin = visible_origin = vga_vram_base, then
  vga_set_mem_top write_vga(12,0); vga_rolled_over = 0; returns
  TRUE. vc layer then: visible_origin=origin,
  scr_end=origin+screenbuf_size, vc_pos=origin+size_row·y+2x).
  NOTE: inside vc_init the vc is NOT yet visible (master_
  display_fg assigned only after the loop) → the con_set_origin
  leg is skipped there and origin = the SHADOW; the first DEVICE
  leg is the explicit set_origin below.
- save_screen(vc) (:915-921) → vgacon_save_screen (:1116-1135:
  FIRST-call hack state.x/y = LIVE si->orig_x/orig_y; REAL
  scr_memcpyw shadow ← VRAM min(screenbuf_size, vga_vram_size)).
- gotoxy(vc, vc->state.x, vc->state.y) (:1430-1457): STATE-ONLY —
  clamps + vc_pos recompute; NO device leg (R-2).
- csi_J(vc, CSI_J_CURSOR_TO_END) (:1537-1575): uni-scrollback
  legs no-op (NULL guard); REAL VRAM `scr_memsetw` of the erase
  char 0x0720 from vc_pos (INSIDE VRAM — set_origin moved origin
  to 0xB8000) to scr_end; then the device-inert
  do_update_region walk (R-4).
- update_screen(vc) = redraw_screen(vc, 0) (:957-1020):
  hide_cursor (vgacon_cursor(false): CR 0x0E/0x0F write_vga pair +
  set_cursor_size(31,30) with LIVE CR 0x0A/0x0B RMW), set_origin
  (CR 0x0C/0x0D pair), `con_switch` = vgacon_switch (:619-649 —
  ports-free: the 2000×u16 shadow→VRAM scr_memcpyw + the
  xres/yres no-doresize check; returns false → do_update_region
  SKIPPED, R-3), set_palette (:4827-4833 → vgacon_set_palette
  :664-670 visible-gate → vga_set_palette :651-662: 0x3C6=0xff +
  16×(0x3C8/0x3C9 DAC stream)), set_cursor (vgacon_cursor(true):
  CR 0x0E/0x0F pair again + set_cursor_size(h−3,h−2) RMW).
- pr_info "Console: %s %s %dx%d" (:3904-3907) — THE golden line.
- register_console(&vt_console_driver) under CONFIG_VT_CONSOLE
  (:3910-3912) → the F.11b registry (see §5.7).

### 4.3 Helpers to port (vt.c)

visual_init (:1027-1060: default 80x25 for init, size_row,
screenbuf_size, hi_font_mask 0x08, complement/half, color_table
copy, state defaults), reset_vc (:1062+ — state), vc_init
(:3823-3842: set_origin first, vc_pos, reset_vc, palette triples
from the default_rgb arrays, def/ul/it/half colors, wait-queue
RECORDED absent), reset_terminal (do_clear=false path),
set_palette (:491-499: GRFC outb), set_cursor/hide_cursor
(:847-900 via con cursor ops), gotoxy/csi_J, set_origin/
save_screen/redraw_screen per §4.2, do_update_region (vt.c:630-657
attrib-run walk over scr_readw + per-run con_putcs dispatch —
vgacon_putcs EMPTY per R-4: the walk + read stream is real, the
device leg is genuinely absent in v7.3.9).

### 4.4 RECORDED UNMODELED (stays open after this unit)

The vt RUNTIME layer: tty write/ioctl (vt_io/consysfs), the
conmouse/KDMODE/set_console paths, vc_allocate for consoles 1..62,
the SAK work queue, console_timer/blanking, vc_SAK, the
VT-reassignment/notifier machinery, fg-console switching, the
vt_console_print OUTPUT leg body (registered but only reached by
post-boot panics — pinned contract: never called on the golden
family; gate: console-list state), unimap/unicode,
KD_GRAPHICS/resize. Each remains an inventory-08 line, NOT silently
covered.

## 5. Object model + deviations (recorded, not hidden)

1. `struct vc_data` + the 4000-byte screen shadow + vc_cons[]:
   STATIC storage (slab `kzalloc` has no live in-payload alloc
   path yet — the F.4 consumer obligation); the ONE vc_data the
   pinned config actually allocates is fully live-state. Deviation
   recorded (same precedent as the F.11c/mb42f statics).
2. `struct vc_data` fields: port fields this slice does not touch
   are OMITTED with recorded obligations (no tty line discipline
   binding yet — tty_port_init's counters exist as inert fields).
3. con_state / consw dispatch: Rust enum dispatch keyed on the
   DrvTag model (F.11c precedent) — no dyn.
4. console_lock/unlock: the payload token (F.11b precedent), depth
   state real.
5. VGA_MAP_MEM: direct identity (no ioremap layer yet; recorded).
6. workqueue legs (SAK_work, the console-blank timer): recorded
   absent; the objects are inert state, the INIT_WORK is modeled
   as "pending=false" (never enqueued on the golden path).
7. vt_console_driver: passed to the REAL
   printk::console::register_console (F11_CONSOLE_REGISTRY) at the
   f7 cell — but on the console=ttyS0 family the name "tty" NEVER
   matches the "ttyS" cmdline entry (try_enable_preferred_console
   default matching, printk.c:3926-3927, returns -ENOENT :3947) and
   register_console takes `goto unlock` (:4140-4145): the VT console
   is SILENTLY NOT REGISTERED (the crate returns
   ConsoleErr::NoMatch with the registry untouched — the golden
   expected path, pinned by the printk host cell
   vt_console_driver_nomatch_is_silent_noop). Endstate STATE gates:
   registry n==0 immediately after the f7 leg, n==1 (ttyS0) at the
   F.11b 0x1110 gate. [Corrected 2026-12-20: the first draft of this
   section claimed the VT console enters the registry
   CONS_INITIALIZED-not-enabled — WRONG per the pinned C; §6's
   "2 consoles" gate wording corrected with it.]
8. The `.con_initcall` section gains the `f7_vt_con_init` cell
   BEFORE the univ8250 cell (link order = vt.o-before-8250_core.o
   = the golden print order); `mb25_console_announce` RETIRES its
   desc computation + print (its console_setup census/walk/n_tty
   legs MOVE to the window prologue, unchanged semantics).
9. `vgacon_startup`'s request_resource legs insert into the LIVE
   F.10c ioport tree (REAL claims, same as C).

## 6. Fail-loud sentinels

S-1 no_vga/dummy_con selection (any gate in :188-198 taken) — the
   golden family always registers vgacon.
S-2 VRAM probe failure (pattern mismatch at 0xB8000).
S-3 screen_info drift from the VGA+ branch (desc != "VGA+",
   mode/points/font-height geometry outside the pinned SeaBIOS
   contract — values remain LIVE inputs, never synthesized).
S-4 any port-write outside the pinned register ledger (device-model
   cell asserts the EXACT sequence, QEMU-probe pinned).
S-5 registry drift: the vt console must NEVER enter the registry
   on this family (the corrected §5.7 NoMatch no-op); the ttyS0
   enabled console unchanged.
S-6 walk-order drift: `Console:` line must come from the f7 cell
   BEFORE the ttyS0 con_printk (the checker section pins order).
Endstate gates (panic codes 0x12xx): registered_con_driver[0]
state, con_driver_map[0..63], conswitchp==vga, fg_console==0,
master_display_fg, vc state (80x25, origin, pos, cursor size),
CR 0x0C/0x0D/0x0E/0x0F LIVE readback == the model origin/cursor,
cursor-size MISC bits, the shadow buffer == the csi_J-cleared
erase-char fill, the VRAM first-row bytes == the shadow (post
do_update_region), console registry: n==0 immediately after the f7
NoMatch leg, n==1 (ttyS0 ONLY — the VT console never enters the
list on this family) at the post-walk F.11b gate.

## 7. Research items (resolve BEFORE/DURING implement, cites first)

R-1 the vgacon INSTALL leg: how conswitchp becomes &vga_con before
    con_init (the `vga_console_init`/`take_over_console` vs
    con_driver registration order in v7.3.9 — vgacon.c tail +
    Kconfig; DO NOT assume the model's current shape).
R-2 the EXACT vgacon_cursor register ledger for gotoxy + hide/
    set (CR 0x0A/0x0B/0x0E/0x0F + the MISC cursor-size RMW)
    as executed by QEMU std VGA (probe run + disasm pinning).
R-3 the vgacon_switch ledger (sequencer 0x3C4/0x3C5 + the
    monochrome test + hardscroll decision :390-476).
R-4 the do_update_region write stream (vt.c exact: which offsets,
    whether `vc_vram_page_start` shortcuts apply here).
R-5 the con_driver `CON_DRIVER_FLAG_INIT` consumer legs
    (con_driver_register vs the direct con_init table fill —
    v7.3.9 shape re-verified).

## 8. Verification plan

1. Host device-model cells: QEMU-faithful VGA register file
   (CR/GRFC/sequencer/MISC/palette/DAC + the 0xB8000 VRAM array);
   the EXACT port-write + VRAM-write ledgers (startup palette:
   16 inb 0x3DA + 33 out 0x3C0 + 64 DAC port writes; the probe;
   CR/cursor sequences; the 2000-word shadow flush).
2. Pure-state cells: con_init object endstate (driver table,
   map[63], vc fields), csi_J fill, set_origin clamp math.
3. Live boot: the golden L116 line byte-exact from the REAL
   pr_info; check_rcu_window section re-anchored; ALL matrix
   checkers unchanged (the line itself is in window [12]-era
   regions — the historical windows already cover the line; no
   new window opens).
4. Live readback gates (gdb was proven impossible for VGA IO
   inspection — see the abandoned SeaBIOS-probe attempts): the
   f7 cell's own endstate gates read the CR 0x0C/0x0D/0x0E/0x0F
   pair + 0x0A/0x0B cursor shapes OFF THE LIVE DEVICE
   (0x3D4/0x3D5) and compare against the model endstate, with
   the SeaBIOS-era 0x0A/0x0B residue CAPTURED from the first
   RMW reads (never assumed), plus VRAM[0..4000) == the model
   shadow (0x1241-0x1247).
5. Payload clippy exactly-8; input/tty/printk/apic/matrix gates.

## 9. Sequencing

F.VTa: R-1..R-5 research → addendum §10. LANDED (this revision).
F.VTb: vt crate module (vt.rs + vgacon.rs in rust/drivers/tty,
   upstream dir mapping recorded in maps/upstream-map.toml) +
   host cells. LANDED 2026-12-20 (`543c8fc`, 7/7 host cells,
   workspace 953 green).
F.VTc: payload: the f7_vt_con_init cell + walk-order +
   mb25_console_announce retirement (census/walk legs preserved) +
   endstate gates + registry integration. LANDED 2026-12-20:
   spot boot byte-exact L116 at the real pr_info site; TWO fixes
   re-earned from the live substrate (documented in
   docs/evidence/fvt-vt-console-payload/README.md): the claim is
   request_resource with the STATIC IORESOURCE_IO resource (gate
   0x1206 caught a request_region/IORESOURCE_BUSY mistake), and
   vt_console_driver carries NO .match (gate 0x1233 caught
   Console::new's all-true defaults).
F.VTd: matrix + evidence + inventory flip. IN PROGRESS: matrix
   fvt1 (image cd795b7243b4c140…, record
   docs/evidence/fvt-vt-console-payload/build-record-fvt1.json);
   inventory 08 + maps/upstream-map.toml updated in this unit
   (the F.VT obligation closes for the con_init slice; the vt
   runtime layer stays OPEN).

## 10. F.VTa research addendum (resolved 2026-12-20, all cites
line-verified against /home/jeremy/ferrinux-ref/linux @ d88db0afb)

### R-1 RESOLVED — the vgacon install leg
`conswitchp` is NULL until `vgacon_register_screen()` (vgacon.c:
1217-1225: `conswitchp = &vga_con; vga_si = si;`, idempotent on
re-call or NULL si). Its x86 caller is `setup_arch`
(arch/x86/kernel/setup.c:1263-1267, CONFIG_VT+CONFIG_VGA_CONSOLE +
the `!efi_enabled(EFI_BOOT) || efi_mem_type(0xa0000) != EFI_
CONVENTIONAL_MEMORY` gate — the QEMU -kernel family takes the
non-EFI arm). The `si` is `&sysfb_primary_display.screen`, assigned
from `boot_params.screen_info` by `parse_boot_params`
(setup.c:531-534; sysfb_primary_display declared :217). Payload
placement: an early setup_arch-era call (before the initcall
region; message-free in C, so position within the pre-CON_INITCALL
era is non-observable); the efi gate is genuinely false for our
boot (no EFI) — LIVE gate, fail-loud S-1 if it would ever take the
other arm.

### R-2 RESOLVED — the vgacon_cursor ledger (vgacon.c:479-573)
`vgacon_cursor(c, enable)` (:510): gate `vc_mode != KD_TEXT`
(KD_TEXT=reset_vc-set); `vgacon_restore_screen` (:177-182) NO-OP
whenever `vc_origin == vc_visible_origin` (always here);
`write_vga(14, (vc_pos - vga_vram_base)/2)` — `write_vga`
(:120-131) is TWO `outw`s at vga_video_port_reg: `outw(reg +
(val & 0xff00), 0x3D4)` then `outw(reg+1 + ((val << 8) & 0xff00),
0x3D4)` — byte-split at the 2-port pair gives CR[14]←val>>8,
CR[15]←val&0xff (reproduce the EXACT access width; do not
"fix" the byte order — parity with C byte-for-byte).
`vgacon_set_cursor_size(from,to)` (:479-508): static memo
`cursor_size_lastfrom/lastto` INITIALLY 0/0 (:55-56); when
(from,to) != memo: `outb_p(0x0A,0x3D4); curs=inb_p(0x3D5);
outb_p(0x0B,0x3D4); cure=inb_p(0x3D5); curs=(curs&0xc0)|from;
cure=(cure&0xe0)|to; outb_p(0x0A,0x3D4); outb_p(curs,0x3D5);
outb_p(0x0B,0x3D4); outb_p(cure,0x3D5)` — the 0x0A/0x0B READS are
LIVE (SeaBIOS/setup-era residue; never assumed — the model RMWs
live values exactly like C).
The golden path executes cursor ops ONLY inside redraw_screen
(hide then set — see R-3 ledger); con_init's `gotoxy` (:1430-1457)
is STATE-ONLY (clamps + recomputes vc_pos; NO device leg).
`set_cursor` (vt.c:887-899) gate chain: con_is_fg && !blanked &&
mode != KD_GRAPHICS && vc_deccm (= global_cursor_default, set by
vgacon_init :408-410 from LIVE `vga_si->flags &
VIDEO_FLAGS_NOCURSOR` (screen_info flags @+0x08 — u8;
VIDEO_FLAGS_NOCURSOR = 1<<0, screen_info.h:71) — QEMU family → 1);
`add_softcursor` (:843+) is VRAM-inert without CUR_SW.
CUR_UNDERLINE (cur_default, reset_terminal :2301) with
c_height=vc_cell_height=font height → `set_cursor_size(h-3, h-2)`
(h>=10 arm, :547-550).

### R-3 RESOLVED — vgacon_switch ledger (vgacon.c:619-649)
NO register ports at all in switch (the earlier §4.2 guess about a
sequencer leg was WRONG — the 0x3C4/0x3C5 hardscroll leg belongs to
vgacon_scroll, runtime-era). Body: vga_video_num_columns/rows =
vc_cols/rows; `!vga_is_gfx` → `scr_memcpyw(vc_origin ←
vc_screenbuf, min(vc_screenbuf_size, vga_vram_size))` — REAL 2000×
u16 VRAM WRITES restoring the boot content that save_screen
copied out (see ledger below — this lands AFTER csi_J cleared
VRAM, so the golden visible screen ends as the BOOT content);
the doresize check: x=cols*8, y=rows*cell_height vs startup's
vgacon_xres=orig_video_cols*8 / vgacon_yres=vga_scan_lines —
LIVE-EQUAL on the pinned SeaBIOS family → vgacon_doresize NOT
executed (recorded; doresize stays runtime-unmodeled). Returns
FALSE → redraw_screen SKIPS its do_update_region leg
(vt.c:1014-1015 `if (update && ...)`).

### R-4 RESOLVED — do_update_region is DEVICE-INERT here (vt.c:630-657)
The walk reads the region words (attrib runs over scr_readw) and
dispatches EVERY run to `vc->vc_sw->con_putcs` — and
`vgacon_putcs` is the EMPTY function in v7.3.9
(vgacon.c:1192-1193 `(...) { }`). So the do_update_region legs
(csi_J's, and redraw_screen's would-be leg — skipped anyway per
R-3) produce NO device writes; the csi_J leg still performs its
REAL VRAM writes via `scr_memsetw(vc_pos → scr_end, 0x0720, ...)`
BEFORE the update call (vc->vc_pos points into VRAM once
set_origin ran — see the ledger), and the attribute-run walk's
VRAM READ stream is modeled faithfully (the host cell counts it)
even though putcs no-ops.

### R-5 RESOLVED — CON_DRIVER_FLAG_INIT consumers
Set by con_init's direct table fill (vt.c:3872; NOT via
do_register_con_driver). Consumers: do_bind_con_driver (:3994,
:4021-4023), do_unbind_con_driver (:4097, :4156/:4165),
do_register_con_driver (:4431, :4470) — ALL runtime VT_BIND-era
paths, never executed in this era. STATE gate only:
flag == CON_DRIVER_FLAG_INIT(2) stays set.

### The exact golden device ledger (absolute execution order)
`vgacon_register_screen` (setup era): no device access.
`vgacon_startup` (con_init's con_startup leg, in C order):
1. `request_resource(&ioport_resource, "vga+" 0x3C0-0x3DF)` into
   the LIVE F.10c tree (vgacon.c:284-285, static resource :275-280).
2. attr normalize (:291-296): 16 × { inb_p(0x3DA); outb_p(i,0x3C0);
   outb_p(i,0x3C0) } then outb_p(0x20,0x3C0).
3. DAC restore (:302-307): 16 × { outb_p(color_table[i],0x3C8);
   outb_p(default_red[i]/grn/blu,0x3C9) } (arrays vt.c:1399-1424).
4. VRAM probe (:335-357): rd16×2, wr AA55/55AA, rd×2, wr
   55AA/AA55, rd×2, wr restore×2 at 0xB8000.
5. font/scan/xres state (:359-367, LIVE orig_video_points).
`con_init` after the table fill + single-vc loop (see §4.2; the
vc_init set_origin is SHADOW-origin — not yet visible
(master_display_fg set only at :3898) → NO port legs inside the
loop; reset_palette's set_palette is likewise visible-gated
SILENT (vgacon.c:664-670 early-return) — one fewer palette flush
than §4.2's earlier sketch assumed):
6. set_origin (:3900): CR writes W:0x3D4=0x0C, 0x3D5=0x00,
   0x3D4=0x0D, 0x3D5=0x00 (write_vga(12,0)).
7. save_screen (:3901 → vgacon.c:1116-1135): FIRST call sets
   state.x/y = LIVE orig_x/orig_y (screen_info @+0x00/+0x01 —
   NOT @+0x51); scr_memcpyw shadow ← VRAM 2000 rd16.
8. gotoxy (:3902): state-only; vc_pos = 0xB8000+160·y+2·x.
9. csi_J(CURSOR_TO_END) (:3903): uni-scrollback legs NO-OP
   (vc_uni_lines NULL guard, :419-430); VRAM wr (2000−80y−x) ×
   0x0720; then do_update_region rd-walk + 1 empty con_putcs call.
10. update_screen (:3904): hide_cursor → [CR 0x0E/0x0F hi/lo pair,
    cursor-size RMW (31,30) with LIVE 0x0A/0x0B reads]; set_origin
    AGAIN (same 4 writes); vgacon_switch → 2000× wr16 VRAM ←
    shadow (boot content RESTORED over the csi_J field); no
    doresize; set_palette → out 0x3C6=0xff + 16×(0x3C8=color_table
    [i]; 3× 0x3C9=vc_palette>>2); set_cursor → [CR 0x0E/0x0F pair
    again, cursor-size RMW (h−3,h−2)].
11. pr_info golden line; console_unlock; register_console
    (silent, §5.7).
Endstate invariants to gate LIVE (inb/inw readbacks): CR[0x0C/
0x0D]=0 (origin), CR[0x0E/0x0F]=80·y+x bytes (write_vga order per
R-2), CR[0x0A/0x0B]=(live0A&0xC0)|(h−3) / (live0B&0xE0)|(h−2),
VRAM[0..4000) == the shadow copy == the ORIGINAL boot content
(probe-restored + switch-restored; the csi_J region overwritten),
VRAM[0]/[2] == probe-restored saved1/saved2, registry state per
§5.7, ioport tree "vga+" claim present.
Host cell inputs: SeaBIOS+setup-era CR/attr/DAC/MISC initial
state — the payload prints the live 0x0A/0x0B/MISC/VRAM[0..4]
pre-startup values in a throwaway DEBUG spot boot (evidence;
removed before commit — the same access sequence runs
identically in the reference kernel since both execute the
baseline setup.S video era, so live parity is structural).

### Corrections applied to §4 (from §10 findings)
- §4.2's "do_update_region ... REAL 0xB8000 writes" → device-
  inert (empty con_putcs); the REAL clear is csi_J's scr_memsetw.
- §4.2's vgacon_switch sequencer/hardscroll guess → switch is
  ports-free; sequencer belongs to vgacon_scroll (runtime).
- §4.2's "gotoxy → vgacon_cursor" → gotoxy is state-only.
- §4.2's cursor ledger now R-2-exact (memo statics 0/0, live
  0x0A/0x0B reads, write_vga byte-split semantics for 0x0E/0x0F).
