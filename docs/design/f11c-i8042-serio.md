# F.11c — i8042 controller, serio bus, libps2, atkbd, psmouse

Status: DESIGN (2026-12-19). Pinned baseline: Linux v7.3.9 @ `d88db0afb`
(`/home/jeremy/ferrinux-ref/linux`, immutable). Golden: `tests/golden/reference-defconfig-boot.log`
(x86_64 defconfig; MOUSE_PS2 set: ALPS, BYD, LOGIPS2PP, SYNAPTICS, SYNAPTICS_SMBUS,
CYPRESS, LIFEBOOK, TRACKPOINT, FOCALTECH, SMBUS — NOT ThinkPS/GenPS/Elantech/FSP/Touchkit/Vmmouse/Sentelic).
QEMU contract evidence: `docs/evidence/f11c-qemu-contract-20261219/` (probe harness sources +
serial logs, QEMU 11.1.4, q35, `-kernel` PVH probes; probes 6–9 are the authoritative ledgers).

## §1 Golden contract (5-line family)

| # | golden line (defconfig) | producer |
|---|---|---|
| G1 | `i8042: PNP: PS/2 Controller [PNP0303:KBD,PNP0f13:MOU] at 0x60,0x64 irq 1,12` | `i8042-acpipnpio.h:1672` `pr_info("PNP: PS/2 Controller [%s%s%s] at %#x,%#x irq %s%s%s")` in `i8042_pnp_dev_up`/pnp init |
| G2 | `serio: i8042 KBD port at 0x60,0x64 irq 1` | `i8042.c:1413` `printk(KERN_INFO "serio: %s at %#lx,%#lx irq %d")` loop i=0 (KBD) |
| G3 | `serio: i8042 AUX port at 0x60,0x64 irq 12` | same loop i=1 (AUX) |
| G4 | `input: AT Translated Set 2 keyboard as /devices/platform/i8042/serio0/input/input1` | `atkbd_connect` → `input_register_device` → `input.c` `pr_info("%s as %s")` |
| G5 | `input: ImExPS/2 Generic Explorer Mouse as /devices/platform/i8042/serio1/input/input3` | `psmouse_connect` → `psmouse_switch_protocol` (IMEX) → `input_register_device` |

Ordering constraints (golden defconfig: G1 0.995429, G2 0.997962, G3 0.998172, G4
1.003257, G5 1.008929; kbd/mouse lines interleave with rtc_cmos/e1000e etc.):
- G2 before G3 (register_ports loop, port order KBD(0), AUX(1)).
- G1 before G2 (pnp init before platform probe; probe body runs synchronously in cell [207]).
- G4 after atkbd_init (initcall cell [211]); G5 after psmouse_init (cell [212]).
- Permitted-outcome comparison: upstream registers serio ports via kseriod (async work),
  so the relative placement of G4/G5 against *neighbour* lines of other drivers varies
  across goldens (kbd/rtc order flips between reference logs); the invariant is
  G1<G2<G3<G4<G5 and the `input1`/`input3` numbering. The payload reproduces G4 in cell
  [211] and G5 in cell [212] (synchronous drain; §3.5), which satisfies every golden's family order.
- Input numbering: `input0` = Power Button (already landed, payload L241); `input1` = atkbd
  KBD alloc; `input2` = **consumed and abandoned** by the atkbd AUX-attempt alloc (§2.7);
  `input3` = psmouse alloc. `input_no` is never reused (`dev_set_name("input%lu",
  atomic_inc_return(&input_no))` at ALLOC time, `input.c`).

## §2 Upstream call graph + pinned ledgers

### 2.1 Platform registration (`i8042-acpipnpio.h`, PNP path)
`i8042_init` (i8042.c:1605, initcall6 cell [207]) → `i8042_acpi_init`/`i8042_pnp_init`:
pnp card ids `PNP0303`(KBD)/`PNP0f13`(MOU) probed from the PNP bus era (both present on
q35; resource decode io 0x60/0x64, irq 1/12) → `i8042_i8042_add` → G1 print (acpipnpio.h:1672)
→ `i8042_platform_device = platform_device_register_full("i8042", …)` → platform-bus match
runs `i8042_probe` synchronously (i8042.c:1530). A20 handling
(`i8042_controller_check` era, acpipnpio `i8042_platform_init`): `i8042_set_kbd_lock` not
run; the D1 write path: `i8042_command(&tst, I8042_CMD_CTL_TEST)`… A20 gate leg:
`i8042_command(&param, I8042_CMD_PORT1_READ/WRITE)` — empirically on QEMU `0xD1` param
`0xDF` accepted, read-back `0xD0` → `CF` (probe evidence A20-D1 / probe1); null command
`0xFF` (controller) unsupported on QEMU (TIMEOUT, probe3/6 `CMD NULL FF TIMEOUT`) — see
§4 for how the payload treats the unsupported null leg (it is NOT on the boot path:
`i8042_controller_selftest` runs only for `i8042_reset == RESET_ALWAYS`; defconfig default is
`I8042_RESET_DEFAULT` → skipped, i8042.c:1537-1541).

### 2.2 `i8042_probe` (i8042.c:1530)
1. `i8042_controller_selftest` — skipped (not RESET_ALWAYS).
2. `i8042_controller_init` (i8042.c:986): flush; `RCTR` ×2 until stable → **0x61**
   (XLATE|AUXDIS|KBDINT; QEMU `-kernel` boot ctr, probes RCTR1/RCTR2 `61`); KEYLOCK check
   via status bit `0x10` (QEMU status `1C` → keylock set → no warning ✓); then
   `ctr |= KBDDIS; ctr &= ~KBDINT` → **WCTR 0x70**.
3. `i8042_setup_aux` (i8042.c:1445) — order note: **aux before kbd**:
   - `i8042_check_aux` (i8042.c:804): flush;
     `AUX_LOOP`: `__i8042_command(param=0x5a, I8042_CMD_AUX_LOOP & 0xf0ff = 0xD3)` — route
     write; QEMU echoes `5A` with AUXDATA (status `3D`) → passes, `aux_loop_broken=false`
     (probe6/7: `CMDP AUXLOOP-D3 5A → 5A/st3D`).
     (fallback legs AUX_TEST `0xA9`→`00` etc. not taken on QEMU; implemented for
     completeness: they exist in code but QEMU never reaches them given loop pass.)
     `toggle_aux(false)`: `0xA7`; RCTR → `70` (AUXDIS set ✓); `toggle_aux(true)`: `0xA8`;
     RCTR → `50` (AUXDIS clear ✓) (probe6/7).
     `request_irq(12, i8042_aux_test_irq, …)`; `i8042_enable_aux_port()`: **WCTR 0x52**
     (=0x50 &~AUXDIS |AUXINT); arm completion; `__i8042_command(param=0xa5, 0xD3)`;
     **QEMU raises the aux IRQ and delivers `A5` with AUXDATA** (probe6/7:
     `IRQ12cnt=01 ring12[0]=A5` at ctr 0x52 with cascade unmasked; the earlier failed probes
     were harness bugs: master IMR masking IRQ2 cascade, wrong CTR state).
     out: **WCTR 0x70** (`|=AUXDIS; &=~AUXINT`); `free_irq(12)`.
   - `i8042_check_mux` (set_mux_mode active legs): flush; `D3 f0`→`f0` ✓; `D3 f6`→`f6` ✓;
     `D3 a5` → QEMU echoes `a5` but mux version requires `param != val` → **-1** → no
     active mux (probe7 `MUX-D3-f0 F0`, `MUX-D3-f6 F6`, `MUX-D3-a5 A5`). No mux print ✓.
     `i8042_create_aux_port(-1)`; `request_irq(12, i8042_interrupt, IRQF_SHARED, "i8042", …)`;
     `aux_enable = i8042_enable_aux_port` → **WCTR 0x52**.
4. `i8042_setup_kbd` (i8042.c:1487): `create_kbd_port` (id.type `SERIO_8042_XL` since ctr
   XLATE; name `"i8042 KBD port"`, phys `i8042-isa01/…`); `request_irq(1, i8042_interrupt,
   IRQF_SHARED, …)`; `i8042_enable_kbd_port`: **WCTR 0x43** (=0x52 &~KBDDIS |KBDINT).
5. `i8042_register_ports` (i8042.c:1404): G2 print, `serio_register_port(kbd)`; G3 print,
   `serio_register_port(aux)`. Dev names `serio0`/`serio1` (`serio%lu`, serio.c:479),
   children of platform device `i8042`.

CTR trajectory (QEMU-pinned, probe6/7): `61 → 70 → (a7→hw 70, a8→hw 50) → 52 → 70 → 52 → 43`.
Status register observed: `1C` idle / `1D` post-op (KEYLOCK bit `0x10` always set → upstream
keylock warning path never fires; IBF never stuck).

### 2.3 serio bus (serio.c)
- `serio_register_port`: idr add, `dev_set_name("serio%lu", atomic_inc_return(&serio_no))`
  (`serio.c:479`), device_add → match only against already-registered drivers (none yet →
  port idle).
- `serio_register_driver` (cell [211]/[212]): `driver_register` → `driver_attach` →
  `serio_match_port` (strict per-entry match of `serio_device_id` {type, proto, id, extra})
  then `serio_driver::probe`→`connect`.
- Port i/o primitives: `serio_read_id`, `serio_write` (i8042 `aux_write` = per byte
  `i8042_command(&byte, I8042_CMD_AUX_SEND=0x10d4)`; `kbd_write` = raw 0x60 data write),
  `serio_pause_rx/resume_rx` (per-port lock + requeue ring), `serio_activate` →
  `port->start` (`i8042_start`: ctr |= irq_bit, &= ~disable_bit, WCTR; port stop/port_close
  tails per i8042.c:379/447).

### 2.4 IRQ plumbing contract (i8042.c:603 `i8042_interrupt`)
Handler reads status once; for each pending OBF byte (kbd or aux per AUXDATA) dispatches
`serio_interrupt(port_serio, data, flags)` → port's `int_handler` = `ps2_interrupt`
(libps2.c:591). Level-triggered ISA lines: the 0x60 read *is* the deassert; payload EOI
after handler (mirrors probe harness ISR ordering: IRQ12 → EOI 0xA0 then 0x20).
`i8042_status_check`/tx-timeout logic and the `i8042_lock` spinlock span the reads.

### 2.5 libps2 engine (libps2.c — v7.3.9 shape, all ported verbatim)
- `ps2_do_sendbyte` (:44): `nak=1; flags|=ACK; serio_write; wait !(ACK)` timeout 200ms,
  up to `max_attempts=2`; result mapping: 0 ok, `0xfe`=NAK→-EAGAIN, `0xfc`=ERR→-EPROTO,
  other→-EIO.
- `__ps2_command` (:262): `send=(cmd>>12)&0xf`, `receive=(cmd>>8)&0xf`; flags: GETID→
  `WAITID`; SETLEDS/EX_SETLEDS/SETREP→`PASS_NOACK`; preload cmdbuf; send byte + params;
  `wait_event_timeout(!(CMD1), 4000ms reset / 500ms)`; then if `cmdcnt && !CMD1`:
  `ps2_adjust_timeout` + second wait for `!(CMD)`; residual `cmdcnt` → -EPROTO.
- `ps2_adjust_timeout` (:200): on GETID/RESET with `cmdbuf[1] == 0xaa` → zero flags
  (AA-bounce); `!ps2_is_keyboard_id(cmdbuf[1])` → `flags=cmdcnt=0; timeout=0` — **this is
  the atkbd AUX-steal fast-fail**: atkbd GETID to the AUX port receives `fa 00`; `00` is not
  a keyboard id (`ab`) → immediate completion with 1 byte, `atkbd_probe` sees id != 0xab →
  `-ENODEV` in ms (no 500ms stall). Also the mouse-GETID 1-byte completion path.
- `ps2_handle_response` (:476) fills `cmdbuf[--cmdcnt]`; `ps2_handle_ack` (:498): ACK→nak=0;
  NAK(`0xfe`)→nak=NAK(+NAK flag); ERR(`0xfc`) only after NAK; ids `00/03/04` with WAITID →
  treated as ACK-with-response (mice that skip GetID ACK); unexpected byte in ACK phase →
  left to `receive_handler` if PASS_NOACK, else dropped w/o clearing ACK;
  ACK of non-ACK byte feeds `ps2_handle_response`.
- `ps2_interrupt` (:591): `pre_receive_handler` gate (PS2_ERROR→`ps2_cleanup`; IGNORE;
  PROCESS → ACK-phase→handle_ack / CMD-phase→handle_response / else `receive_handler`).

### 2.6 atkbd (atkbd.c; keyboard at serio0)
`atkbd_init` (cell [211]) → `serio_register_driver` → connect(KBD):
`atkbd_probe` (:789): GETID (via libps2 WAITID; QEMU kbd id **`fa ab 41`** at ctr 0x43 with
CTR-XLATE → translated device id 0x41 — probes: ring1 `FA AB 41`; at ctr 0x23 (no XLATE)
QEMU returns `fa ab 83`; the boot ctr is 0x43 so **id=0x41**);
`atkbd_select_set` (:860): `CMD(0xF0) READ` → id → already set 2 → **no HW writes**
(QEMU translated kbd: `0xF0 00 → fa 02` — pinned from earlier ps2.c contract; select returns
target 2 unchanged); `atkbd_set_device_attrs`: name `"AT Translated Set 2 keyboard"` from
`SERIO_8042_XL`; `atkbd_activate`/`serio_activate` → `i8042_start` (ctr already 0x43) +
`atkbd_write_mode`/leds: `SETLEDS(ed 00)`, `SETREP(f3 00)`, `CMD(f4) enable` — the 7-write
console-era ledger is superseded: F.11b console pins stay (they never touched the real
controller; this unit is the first live HW path); `input_register_device` → G4.
Doomed AUX attempt: `driver_attach` tries AUX too (atkbd table has `SERIO_8042`):
`atkbd_connect(AUX)` allocates `ps2` + input device (**input2 consumed**) → GETID →
`fa 00` → adjust_timeout fast completion → id!=0xab → `-ENODEV` → free. (No print.)
`x86`: `atkbd_reset=false` default → no `RESET_BAT` on connect.

### 2.7 psmouse (psmouse-base.c; mouse at serio1, ctr 0x43 era)
`psmouse_init` (cell [212]) → `serio_register_driver` → connect(AUX) (:1553):
alloc psmouse + **input3**; `serio_open` (→ `i8042_start`, no ctr change 0x43);
`psmouse_probe` (:1228): `GETID 0x02f2` → `fa 00` ✓ (id 00 accepted); `RESET_DIS 0x00f6`
(Set-Defaults-and-disable) → `fa`.
`psmouse_switch_protocol(psmouse, NULL)` (:1493) → `psmouse_extensions(AUTO, set=true)`
(:1033) — enabled-config ladder with QEMU results (all bytes via 0xD4; every response
pinned by probes 7–9; QEMU unknown commands → `0xfe` NAK fast-fail):
1. `focaltech_detect`: PNP-id match only (`PNP0fb1`… family; QEMU MOU id `PNP0f13` →
   `-ENODEV`, no HW bytes).
2. `lifebook_detect`: DMI match only → false (no HW bytes).
3. vmmouse/thinkps/genps/touchkit/elantech/fsp/sentelic: **not registered** (config) →
   `__psmouse_protocol_by_type` NULL → skipped, no bytes.
4. `synaptics_detect`: `e8 00` ×4 (each ACK; C sends as 4 `ps2_command(e8,param)`),
   `GETINFO 0x03e9` → QEMU `fa 00 00 64` → `param[1]=00 != 0x47` → `-ENODEV`.
   `synaptics_hardware=false` → no init.
5. `cypress_detect`: 3× [4×(`e8 00`) + `GETINFO` read3] → signature `33 CC` never matches →
   `-EIO` (probe8: all `fa 00 00 64`).
6. ALPS block (max>IMEX): `RESET_DIS f6` → `fa`; `alps_detect`→`alps_identify`:
   E6-rpt [`e8 00`; `e6`×3; `GETINFO` → `fa 00 00 64`; check `(e6[0]&0xf8)==0 &&
   e6[1]==0 && e6[2]∈{10,100}` → **passes** (0x64=100)]; E7-rpt [`e8 00`; `e7`×3;
   `GETINFO` → `fa 10 00 64`]; EC-rpt [`e8 00`; `ec`→**`fe`** (QEMU NAKs wrap mode,
   probe9) → rpt_cmd → -EIO] → `alps_identify` `-EIO` → `-ENXIO`-class failure, **fast**,
   no wrap contamination. (probe9 pins: all three `ec` → FE.)
7. `ps2pp_detect`: `e8 00`; `e6`×3; `GETINFO` → `fa 00 00 64` → `model=0` → `-ENXIO`
   (no "Detected unknown Logitech" warn since model==0 returns before the warn path).
8. `trackpoint_detect`: `TP_READ_ID 0x02e2` → QEMU **`fe`** NAK → -EIO (probe8/9
   `CMD e2 … !TO FE`).
9. tails: `RESET_DIS f6`; `psmouse_reset`: `ff` → `fa aa 00`.
10. IMEX `im_explorer_detect` (:604): IMPS magic [`f3 200`→`fa`; `f3 100`; `f3 80`;
    `GETID`→`fa 03`]; **[`f3 200`;`f3 200`;`f3 80`;`GETID`→`fa 04` ✓]** (probe8
    `imex-id2(EXPECT 04) FA 04`); hscroll magic [`f3 200`;`f3 80`;`f3 40`];
    set_properties: vendor "Generic", name "Explorer Mouse", pktsize 4 → **PSMOUSE_IMEX**.
No `poll` leg (`resync_time=0` default `psmouse_resync_time=0`).
devname `"%s %s %s"` = `"ImExPS/2 Generic Explorer Mouse"` ✓ G5.
`psmouse_initialize` (:1264): `set_rate(psmouse->rate=100)` → `f3 64`;
`set_resolution(200→u8 0xC8)` → `e8 c8`; `set_scale(1:1)` → `e6`.
`input_register_device` → G5. `psmouse_activate`: `f4` → `fa`; state ACTIVATED.
(Reconnect paths exist in code; not on the boot ledger — `serio_reconnect` is async, unused
until PM/resume.)
Final QEMU status `E9` → `fa 20 c8 64` (probe8: res=200, rate=100 latched).

### 2.8 QEMU controller contract summary (all empirically pinned; evidence dir)
| item | value |
|---|---|
| boot CTR | `0x61` (XLATE\|AUXDIS\|KBDINT) |
| status | `1C` idle / `1D` post-op; KEYLOCK always set; OBF/IBF normal |
| selftest `AA` | `55` ✓; AUX_TEST `AB`/`A9` → `00` ✓; `A8/A7` toggle `50/70` |
| `0x9F` (raw) | unsupported (param leaks to KBD); `0xD3`=AUX_LOOP route, `0xD4`=AUX_SEND route |
| loop echo | `D3`+p → p echoed with AUXDATA (status `3D`); IRQ12 delivered iff AUXDIS=0 & AUXINT=1 |
| A20 | `D1` `DF` accepted; `D0` → `CF` |
| kbd GETID @ctr43 | `fa ab 41`; kbd bytes = raw 0x60; IRQ1 delivery verified (ring `FA AB 41`) |
| mouse | getid `fa 00`; reset `fa aa 00`; f6/f5/f4/f3/e8/e6/e7 `fa`; E9 `fa st res rate`; unknown (`e2`,`ec`) → `fe`; IMPS magic→id 3; **200,200,80→id 4**; byte pacing ≈100µs (golden psmouse era ≈11ms) |
| IRQ delivery | IRQ1: master vector direct; IRQ12: slave→cascade — payload routes via F.7b IOAPIC RTEs (vectors per `isa_irq_vector`) |

## §3 Payload implementation map

All new code under the existing `rust/drivers/input` crate (single crate, upstream-aligned
module tree mirroring upstream directories):
- `src/serio/mod.rs` ← `drivers/input/serio/serio.c` (port registry, `serio%lu`, strict
  match, driver list, pause_rx/requeue ring, activate/start/stop/close wrappers).
- `src/serio/i8042.rs` ← `i8042.c` + `i8042-acpipnpio.h` subset (pnp resource leg, G1 print,
  platform device node, controller init ladder, port objects, `i8042_interrupt`,
  enable/start/stop/close, A20 D1/D0 legs).
- `src/serio/libps2.rs` ← `libps2.c` state machine (§2.5 semantics verbatim).
- `src/keyboard/atkbd.rs` ← `keyboard/atkbd.c` (probe/select_set/device_attrs/activate/
  led-set/rep legs; the `serio_device_id` table incl. `SERIO_8042` for the AUX doomed
  attempt; input0-consumed numbering).
- `src/mouse/psmouse_base.rs` ← `mouse/psmouse-base.c` (+ `intellimouse_detect`/
  `im_explorer_detect` which live in that upstream file; protocol table for the defconfig
  set; extensions ladder; probe; initialize; activate).
- vendor detect legs (port-faithful, each in its own module mirroring upstream files):
  `mouse/focaltech.rs` (pnp-id only), `mouse/lifebook.rs` (DMI stub = honest no-match:
  payload DMI inventory is the pinned table from F.7a; QEMU has no LifeBook DMI → false),
  `mouse/synaptics.rs` (detect only), `mouse/cypress_agent.rs` (detect),
  `mouse/alps.rs` (identify up to first failure ladder), `mouse/logips2pp.rs` (detect),
  `mouse/trackpoint.rs` (start_protocol). Vendor **init** handlers are NOT reachable on
  QEMU (detect fails) → §4 obligations, fail-loud sentinel if a detect ever passes.

Integration:
- **IRQ**: live `request_irq` equivalent on the F.7b descriptor layer for isa irq 1 and 12
  (`isa_irq_vector` gates already mapped in `main.rs` vector matrix; level flow EOI after
  handler); test handler for the check_aux leg and `free_irq` reproduced (desc first-action
  slot via `setup_irq_first_action`).
- **IO**: 0x60/0x64/0x64-status via the existing pio helpers; `i8042_lock` = payload
  spinlock crate.
- **Waits**: `wait_event_timeout` = bounded busy-poll of the spinlock-protected flag with
  the same jiffies budget (500/400/200ms legs never approach budget on QEMU since every
  leg completes on delivery; deviation recorded: no scheduler at this era, C's process
  wait also degenerates to run-loop until wake).
- **Device tree**: `platform/i8042` device node (new; feeds G4/G5 devpath strings through
  the existing DeviceModel/kobject path builder used by Power Button); serio0/serio1
  children; input children via existing `input_register_device`.
- **Execution order**: cell [207] `i8042_init`: pnp lookup (from existing PNP era) → G1 →
  platform device add → `i8042_probe` ladder → G2/G3 prints + port objects created
  (`serio_no` 0/1). Cell [211] `atkbd_init`: driver register → attach over {KBD,AUX}: KBD
  connect ledger + G4; AUX doomed attempt (input2 consumed, `-ENODEV`). Cell [212]
  `psmouse_init`: driver register → attach AUX → psmouse ledger + G5 + activate.
  (Synchronous drain replaces kseriod FIFO; visible order identical, §1.)

## §4 Sentinels, fail-loud, and explicit out-of-model
- Vendor `init()` never invoked (detectors fail on QEMU): the ladder code paths that would
  call an unimplemented init hit a fail-loud panic sentinel (never fake success); recorded
  obligations: synaptics/alps/cypress/focaltech/ps2pp/trackpoint/lifebook init+event
  handling, byd, smbus companions, `serio` mux ports (mux never present on QEMU —
  `check_mux` fails per ledger), PM/suspend ops, sysfs serio/input attributes,
  atkbd quirks/softtranslate/force-release, `i8042` module-parameter plumbing
  (`nomux`,`notimeout`,`noloop`,`direct` … defaults compiled; the param *interface* is a
  later obligation), kseriod workqueue async model (recorded deviation: synchronous drain
  at initcall cells; permitted-outcome equivalence argued in §1).
- The controller null-command (`0xFF`) timeout and `0x9F` leak behavior are NOT on the
  implemented boot path (no selftest in default config); the payload never issues them.
- i8042 `i8042_port_close`/`i8042_stop` port-teardown legs: implemented (state transitions
  + WCTR) though unreached at boot.
- QEMU `fa ab 83` vs `fa ab 41` translate mode: payload boot is XLATE-on (ctr 0x43) → 0x41
  path implemented; non-XL `SERIO_8042` kbd name variant ("translated" attrs) compiled
  per upstream branch on `id.type`.

## §5 Verification plan
1. **Host cells** (new `rust/drivers/input/tests/f11c_*.rs`): libps2 state machine vs the
   pinned QEMU byte ledger (sendbyte retry/NAK/ERR tables, adjust_timeout legs, handle_ack
   branches); `check_aux`/`check_mux` ladder over an emulated controller ledger (probe6/7
   byte-for-byte replay incl. the input2-consuming doomed atkbd attempt and input
   numbering 0/1/2/3); psmouse extensions replay (probe8/9 ledgers) ending IMEX + devname
   `"ImExPS/2 Generic Explorer Mouse"`; G1 print formatting; CTR trajectory assert.
2. **Boot**: window extension in `tools/tests/check_rcu_window.py` for G1–G5; payload
   ledger self-check via existing debug-flag channel optional; spot boots (flag 2048)
   then `sh tools/tests/run_matrix.sh f11c1` (20 boots, background) — era windows and the
   5-line family with `input1`/`input3` numbering asserts.
3. Gates unchanged: payload clippy exactly the 8 baseline sites; touched crates clippy 0 +
   fmt; no golden-window regressions.

## §6 Upstream symbol/line map (machine-readable additions in maps/upstream-map.toml)
serio: serio.c:479 (naming), i8042.c:804/931/986/1404/1413/1445/1487/1530/1605/603/379/447,
acpipnpio.h:1672; libps2.c:44/200/262/398/476/498/566/591; atkbd.c:789/860/1251;
psmouse-base.c:571/604/998/1033/1228/1264/1493/1553, psmouse.h cmds; input.c:2440 print +
alloc-time naming (already mapped F.10b); Kconfig MOUSE_PS2*/SERIO* defconfig set per §0.
