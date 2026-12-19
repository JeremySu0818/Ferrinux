# F.11b — the console registry + the univ8250 console lifecycle (golden L122 re-earned)

Date: 2026-12-19. Unit: F.11b (inventory 08 F.11). Replaces the
M-B.25-era console-desc SYNTHESIS of golden L122
(`printk: console [ttyS0] enabled`) with the real chain: the
`console_init()` CON_INITCALL walk, the kernel/printk console
registry (`register_console` + preferred-console matching), and the
8250 `univ8250_console` setup over the ports seeded by the DO_ONCE
`serial8250_isa_init_ports()`.

All citations verified line-by-line against the pinned reference
`/home/jeremy/ferrinux-ref/linux` @ d88db0afb (Linux 7.3.9), built
defconfig `builds/defconfig-20261217T021654Z/.config` (CONFIG_TTY=y
CONFIG_VT=y CONFIG_SERIAL_8250=y CONFIG_SERIAL_8250_CONSOLE=y
CONFIG_SERIAL_8250_RUNTIME_UARTS=4 CONFIG_SERIAL_8250_DETECT_IRQ=y,
# CONFIG_NULL_TTY is not set, CONFIG_VGA_CONSOLE=y).

## 1. Golden anchors

- L121 `[ 0.202167] Console: colour VGA+ 80x25` — PRODUCED by
  `con_init` (drivers/tty/vt/vt.c:3849, print at :3904-3906,
  `console_initcall(con_init)` at :3915). The VGA plane / vc_data /
  terminal layer behind it is NOT modeled (see §6); this line stays
  produced by the existing screen_info-driven model window
  (main.rs console-desc era, M-B.25), which becomes the section's
  *pre-walk* neighbour. NEW open obligation **F.VT** recorded in
  inventory 08.
- L122 `[ 0.205168] printk: console [ttyS0] enabled` — THE TARGET.
  Producer: `con_printk(KERN_INFO, newcon, "enabled\n")`
  (kernel/printk/printk.c:4219) inside `register_console` after a
  successful preferred-console enable of `univ8250_console`
  registered by `univ8250_console_init` (drivers/tty/serial/8250/
  8250_core.c:535-543, `console_initcall` :543).
- Byte shape: `con_printk` (kernel/printk/internal.h:17-21) =
  `printk(lvl pr_fmt("%s%sconsole [%s%d] enabled\n"))` — first `%s`
  is "" for CON_NBCON (univ8250 is nbcon — "legacy " ABSENT), second
  "" (no CON_BOOT — NO bootconsole in this family: the pre-L122
  bytes on the serial wire are the REPLAY done by the ttyS console
  itself at enable time, not a bootconsole; the golden contains NO
  `bootconsole` line); `pr_fmt` = "printk: ". So exactly
  `printk: console [ttyS0] enabled`.
- Position/ordering: the `.con_initcall.init` section order is
  [con_init, univ8250_console_init] (drivers/tty/vt links before
  drivers/tty/serial; golden 0.202 < 0.205 confirms). console_init()
  is called from start_kernel (init/main.c:1140), i.e. BEFORE
  do_basic_setup/do_initcalls (init/main.c:1477-1486 — the F.5
  engine era), and the console= cmdline was consumed by
  `parse_args("Booting kernel", ...)` at init/main.c:1039 (< 1140).
- Output-path contract (recorded, unchanged): the payload's F.2
  per-record print-to-serial model produces the byte stream in LOG
  order, which is exactly the order the enabled console's
  CON_PRINTBUFFER replay emits (L1..L121 then L122 then on) — the
  golden capture shows no duplication because on the reference NO
  record reached the wire before the enable (the enable itself is a
  record printed at its logbuf position). Registering the console
  therefore changes registry STATE, not the emitted bytes; the
  nbcon/legacy flush machinery stays a recorded-unmodeled seam.

## 2. The upstream chain (leg by leg)

1. `console_setup("ttyS0")` (printk.c:2626-2690, `__setup
   ("console=")` :2690): no ':' → ttyname buf; digits split → name
   `"ttyS"`, `idx=0`; `__add_preferred_console` (:2561-2608) stores
   `console_cmdline[0]` {name, idx, options=NULL, user_specified=
   true} (`set_user_specified` also sets `console_set_on_cmdline`
   :2547-2559) and `preferred_console=0` (:2590). MAX_CMDLINECONSOLES
   = 8 (:365); array :367; `preferred_console` :369.
2. `console_init()` (printk.c:4412-4438): CONFIG_NULL_TTY leg DEAD
   (not set); `n_tty_init()` (tty_ldisc N_TTY registration); then
   the `__con_initcall_start..__con_initcall_end` walk (its OWN
   loop — NOT `do_initcall_level`; no parse_args).
3. `con_init` (vt.c:3849) — §1, stays modeled.
4. `univ8250_console_init` (8250_core.c:535-543): `nr_uarts==0` gate
   (4) → `serial8250_isa_init_ports()` → `register_console
   (&univ8250_console)` → return 0.
5. `serial8250_isa_init_ports` (8250_platform.c:100-103) is
   **DO_ONCE**(`__serial8250_isa_init_ports` :59-97). The FIRST
   caller in the boot is THIS cell (the level-6 `serial8250_init`
   call at 8250_platform.c:306 is the no-op repeat — the F.11a
   head-ear model of isa init at level 6 relocates here; the
   level-6 call becomes the DO_ONCE no-op). Legs: `nr_uarts >
   UART_NR` clamp; `serial8250_setup_port(i)` for i<4 (8250_core.c
   :344-366: line/port_id, `serial8250_init_port`, first port pins
   `univ8250_port_base_ops = up->port.ops`, `up->port.ops =
   &univ8250_port_ops`, timer_setup, `up->ops = &univ8250_driver_
   ops`, `serial8250_set_defaults`); the RSA ops chain (:92-93 →
   F.11a's `rsa_autoconfig` hook, already modeled); then per-port
   DFNS writes (:95-97): iobase/irq (irq_canonicalize: irq<16
   identity)/`uartclk = baud_base*16` = 1843200/`flags`/hub6 0/
   membase/iotype UPIO_PORT/regshift, `share_irqs` leg (share_irqs=
   1 → `irqflags |= IRQF_SHARED` — THE golden family boots WITHOUT
   the share_irqs option on the 8250 module... the banner printed
   "IRQ sharing enabled", i.e. share_irqs==1: `register_8250_port`
   later overwrites irqflags from the pnp probe anyway; BOTH legs
   implemented); `serial8250_isa_config` NULL for x86 (no ISA
   configurator registered).
   DFNS table (arch/x86/include/asm/serial.h:25-28): 0x3F8/4,
   0x2F8/3, 0x3E8/4, 0x2E8/3, BASE_BAUD 1843200/16;
   CONFIG_SERIAL_8250_DETECT_IRQ=y (:16-17) → ports 0-2
   `flags = UPF_BOOT_AUTOCONF|UPF_SKIP_TEST|UPF_AUTO_IRQ` =
   BIT(28)|BIT(6)|BIT(7) = 0x100000C0, port 3 = 0x10000080.
   NOTE: isa init never sets `port.type` — it stays PORT_UNKNOWN
   (static zero) at the console era. `serial8250_set_defaults`
   (8250_port.c): UPF_FIXED_TYPE absent → NO fifosize/tx_loadsz/
   capabilities fill (all 0); `set_io_from_upio` selects the UPIO_
   PORT accessors (payload: the F11PortIo seam already IS real
   inb/outb).
6. `register_console(&univ8250_console)` (printk.c ~3990-4232):
   - console already-registered scan → not; `console_trylock` path;
     the early-braille/anytime legs;
   - `bootcon_registered` false (empty list, no bootcon);
     `try_enable_default_console` NOT taken (preferred_console 0 ≥
     0) :4116-4121;
   - `try_enable_preferred_console(newcon, true)` (:3908-3949):
     entry 0 user_specified match; `newcon->match` =
     `univ8250_console_match` (8250_core.c:484-517) returns -ENODEV
     for name "ttyS" (strncmp "uart" ≠ 0, :493-494) → default
     matching: strcmp("ttyS","ttyS")==0; co->index (-1, struct
     :519-533 `.index = -1`) < 0 → **co->index = 0** (:3931);
     `_braille_register_console` NULL-leg; `console_call_setup
     (newcon, NULL)` (:3888-3900) →
   - `univ8250_console_setup(co, NULL)` (8250_core.c:423-458):
     index clamp 0; the `for (i = nr_uarts; i <= co->index; i++)`
     extra-port leg is EMPTY (nr_uarts 4 > 0); `port =
     &serial8250_ports[0].port`; **`uart_port_set_cons(port, co)`**
     (port->cons = &univ8250_console — the console-binding that
     F.11a consumed as a witness becomes REAL state HERE);
     `serial8250_console_setup(port, NULL, probe=false)`
     (8250_port.c:3590-3627):
     - `!port->iobase && !membase` gate passes (0x3f8);
     - `up->console_line_ended = true; up->console_msr_work_allow =
       true; up->console_msr_work = IRQ_WORK_INIT_LAZY(...)` (state
       flags; the irq_work EXECUTION is runtime — recorded);
     - options NULL && !probe → defaults baud 9600 bits 8 parity n
       flow n (:3593-3596, :3611-3613);
     - `uart_set_options(port, port->cons, 9600,'n',8,'n')`
       (serial_core.c:2246-2318): `uart_console_registered_locked`
       false && !console_reinit → `uart_port_spin_lock_init(port)`
       (state); termios = CREAD|HUPCL|CLOCAL, CS8, encoded 9600/
       9600 (c_ispeed/c_ospeed); `port->mctrl |= TIOCM_DTR` (:2294);
       **`port->ops->set_termios(port, &termios, &dummy)`** →
       `serial8250_set_termios` (8250_port.c:2856-2865,
       port->set_termios default-NULL → `serial8250_do_set_termios`
       :2812-2854) — NO type guard: the FULL sequence runs on the
       UNKNOWN-type isa port: `set_mini` (OMCI checks false),
       `compute_lcr(CS8|no parity)` = 0x03, `get_baud_rate` 9600
       (termios B9600 → 9600 via uart_get_baud_rate over the
       UNKNOWN-config table: with old=&dummy (c_ospeed 0) the rate
       falls to the table's best — for PORT_UNKNOWN
       `uart_config[PORT_UNKNOWN]` has 0 bauds so
       `serial8250_get_baud_rate` returns the termios-derived
       9600... pinned by the host cell to the divisor-12 outcome),
       `quot = uartclk/16/9600 = 12` frac 0; under the (modeled
       silent) locks: `up->lcr = 0x03`; set_trigger_for_slow_speed
       (no CAP_FIFO → return); set_afe (no CAP_AFE → return);
       `uart_update_timeout` (port->timeout/state);
       set_errors_and_ignores (c_iflag 0 → read_status_mask =
       LSR_OE|LSR_DR = 0x03, ignore_status_mask 0); set_ier
       (ier &= ~MSI; UART_ENABLE_MS false (CLOCAL set); no CAP_UUE/
       RTOIE) → `serial_port_out(UART_IER, 0)`; set_efr (no
       CAP_EFR → return); **`set_divisor`**: LCR |= DLAB, out DLL
       12, out DLM 0, LCR &= ~DLAB (→ LCR **0x13** =
        WLEN8|EPAR — CORRECTION during implementation: upstream
        :2559-2560 `if (!(c_cflag & PARODD)) lcr |=
        UART_LCR_EPAR;` is a TOP-LEVEL leg (NOT nested under
        PARENB), so the console termios (PARODD clear) programs
        EPAR; the pre-implementation draft said 0x03 — superseded,
        pinned by the tty host cells + payload gates); set_fcr
       (capabilities 0 → up->fcr... pinned leg: the FCR byte
       written from up->fcr = 0 → out 0); console+CRTSCTS leg not
       taken (no CRTSCTS); **`set_mctrl(port, mctrl=1)`** → out
       MCR 0x01 (DTR);
     - `uart_set_cons_flow_enabled(port, false)` (flow 'n');
     - `port->dev` NULL → NO pm_runtime leg;
     - back in uart_set_options: `co->cflag/ispeed/ospeed` = the
       termios values (console cflag = CREAD|HUPCL|CLOCAL|CS8|B9600
       encoding, ispeed/ospeed 9600.0).
     - failure would `uart_port_set_cons(port, NULL)` (:455).
   - err==0 && !CON_BRL → proceed; the bootcon CLEAR-PRINTBUFFER leg
     dead (no bootcon); `newcon->dropped = 0`;
     `get_init_console_seq` → CON_PRINTBUFFER → `init_seq =
     syslog_seq` (:4165-4169, :3963-3972) — the replay start (see §1
     output contract; the payload records the seq state, replay
     itself is the direct-print equivalence);
     CON_NBCON → `have_nbcon_console = true` + nbcon_seq_force
     (state; the nbcon kthread machinery recorded-unmodeled);
     list insert: list empty → **CON_CONSDEV |= , hlist_add_head**
     (:4183-4187); (try_enable had already set CON_CONSDEV for
     `i == preferred_console` :3943-3944); `console_sysfs_notify`
     (sysfs leg — recorded absent); **`con_printk` → L122**; the
     bootcon-deregistration loop dead.
7. Level-6 consequences (F.11a re-anchors): ports seeded at console
   time with type UNKNOWN — the level-6 `find_match_or_unused` for
   the pnp probe matches line 0 on iobase 0x3f8; `register_8250_
   port` (:763-850) overwrites iobase/irq/uartclk/flags(= probe
   flags|UPF_BOOT_AUTOCONF)/iotype/... but NOT cons/mctrl/lcr/type
   (type only under UPF_FIXED_TYPE — absent → survives as UNKNOWN
   until autoconfig) → the isa DFNS flags 0x100000C0 are OVERWRITTEN
   by the probe flags at level 6 (functional ledger: the gate
   asserts the FINAL flags from the real chain). `port->cons`
   survives into `uart_add_one_port`/`uart_configure_port`/
   `autoconfig`: the F.11a boot-era endstate gates for the LIVE
   register end state gain the console-era writes: final MCR byte at
   0x3f8 = 0x01 (save_mcr saves 0x01, the post-detect restore
   writes it back), `up->mctrl = 1`, and ports[1..3] also enter the
   level-6 probes with the isa DFNS state (as before) but mctrl 0
   (no console binding). The F.11a gates asserting `mctrl 0`/MCR
   byte 0 migrate to the console-era truth — a STRICTENING (the
   asserted value becomes what the real two-era chain leaves),
   recorded as a verification-contract migration.

## 3. Payload implementation map

- **printk crate** (`rust/kernel/printk/src/console.rs` NEW): the
  registry mirror — `Console` (name[..10], index, flags bits
  CON_PRINTBUFFER=BIT0..CON_NBCON=BIT9 per console.h:185-195,
  dropped, seq, cflag/ispeed/ospeed, + fn-pointer seam
  setup/exit/match), `console_cmdline[8]`/`preferred_console`/
  `console_set_on_cmdline`, `console_setup`+`__add_preferred_
  console`, `register_console` (the §2.6 legs incl. the
  try_enable_preferred_console loop, the -ENOENT reject path, the
  CONSDEV head rules) and the `con_printk` EVENT
  (`ConsoleEvent::Enabled{name,index}` / `BootEnabled`) rendered by
  the payload. Fail-loud where the fixture family cannot express a
  leg (braille, CON_BRL, bootcon present, devname entries,
  second CONSDEV...).
- **tty crate**: `serial8250_core.rs` gains `univ8250_console`
  (the §2.6 static, flags = PRINTBUFFER|ANYTIME|NBCON = 0x111,
  index -1), `univ8250_console_init` + `univ8250_console_setup` +
  the console match leg; `U8250Core` gains the DO_ONCE isa init
  (relocated from the F.11a level-6 head — the level-6 caller
  becomes the DO_ONCE no-op) with the DFNS table; `serial8250_port
  .rs` gains `serial8250_console_setup` + the six set_* helpers of
  do_set_termios + `uart_set_options` (serial_core.rs), all over
  the PortIo seam; `TtyCore` gains `tty_register_ldisc(N_TTY)` for
  the n_tty_init leg (descriptor registration; ops runtime paths
  stay recorded-unmodeled from F.11a).
- **init crate**: `do_console_initcalls(section, env, on_warn)` —
  the console_init() walk shape (no parse_args, printk.c:4428-4437).
- **payload main.rs**: link.ld `.con_initcall` block +
  `__con_initcall_start/end`; the cell static
  `univ8250_console_init4`... (section `.con_initcall.init`, the
  ONLY cell — con_init stays modeled pre-walk, §6);
  `f5_run_console_initcalls()` runs at the console-desc window
  position: [L121 model print] → console_cmdline parse leg
  (console_setup over the live cmdline — replaces the ad-hoc
  "console=ttyS" search; the foreign-target sentinel migrates to
  the registry entry shape + a console= token census) →
  do_console_initcalls → the enable line renders from the EVENT →
  STATE GATES (§5). `F11_TTYS_CONSOLE_LINE` producer migrates from
  the model print to the EVENT render (same value semantics for
  the mb46f consumers, `f5_initcall_name` gains the console cell
  arm).
- **witness/liveness**: `uart_console_registered()` (mb46f
  configure leg) re-anchors from the witness to
  `console_is_registered(&univ8250_console)` over the REAL registry
  — the witness static retires once no consumer reads it.

## 4. Fail-loud out-of-model sentinels (never a fake success)

- console= target NOT the single ttyS<idx> (foreign name, devname
  ':' form, `null`, multiple tokens, options string): the parse leg
  records the shape and PANICS MODEL (B-F11B-1) — the golden family
  is exactly one `console=ttyS0`.
- A second REGISTER_CONSOLE of an nbcon console, or a registration
  matching with preferred_console >= 0 but err != 0 — PANIC.
- con_printk with CON_BOOT or non-nbcon (the "boot "/"legacy "
  prefixes): B-F11B-2.
- preferred_console pointing at an entry index the walk cannot
  reproduce: B-F11B-3.
- isa init re-run semantics: a second DO_ONCE invocation must be a
  NO-OP — asserted (if the level-6 path reinitializes state, panic).
- console_setup index ≥ nr_uarts (the extra-port setup leg) and
  console index ≥ UART_NR: B-F11B-4 (the fixture is idx 0).
- univ8250_console_setup with iobase 0 at console time: the real
  -ENODEV reject path (console not enabled) — host-cell pinned; a
  payload boot with an unseeded port panics (the seed order is the
  invariant under test).

## 5. In-payload endstate gates (fail-loud, LIVE state)

Registry: exactly 1 console registered {name ttyS, index 0, flags
== PRINTBUFFER|ANYTIME|NBCON|ENABLED|CONSDEV}; console_cmdline[0]
{"ttyS", 0, user_specified, options NULL}; preferred_console 0;
console_set_on_cmdline 1. TtyCore: ldisc N_TTY registered. Ports:
all 4 carry line/id/iobase/irq/uartclk/iotype/flags 0x100000C0,
0x100000C0, 0x100000C0, 0x10000080, type UNKNOWN and ops-identity
state from setup_port; ports[0].cons BOUND at console time,
mctrl TIOCM_DTR, up->lcr 0x13 (§2.6 EPAR correction),
read_status_mask 0x03, ignore 0, console_line_ended; LIVE 0x3f8
readback at the console era: IER 0x00, DLL 12, DLM 0, LCR 0x13,
MCR 0x01 (FCR per the set_fcr pinned leg — QEMU truth). No
pre-F.11b payload gates assert the 0x3f8 MCR/LCR BYTES (surveyed:
the F.11a endstate gates check model state, tree/line objects and
events — no live-MCR gate exists), so §2.7's "gate migration" is
vacuous for the payload: the console-era gates are purely NEW
assertions. The mb46f witness re-anchors from the retired
F11_TTYS_CONSOLE_LINE static to the registry
(console_find/console_registered_enabled) and gains the
isa_inited-already-true gate before serial8250_init_head.

## 6. RECORDED UNMODELED / open obligations

- **F.VT** (NEW, inventory 08): `con_init` (vt.c:3849) — the VT
  layer, vgacon_startup (the 0x3D4/0x3C0 register dance), vc_data/
  screen-buffer allocation, update_screen's VGA-plane (0xB8000)
  writes, the `Console: colour VGA+ 80x25` L121 re-earn. L121's
  producer stays the M-B.25 screen_info model (state-gated, no
  new synthesis added here).
- nbcon machinery: per-console printk threads, nbcon_alloc/
  nbcon_seq_force internals, console_flush_all/console_unlock
  handover, `console_sysfs_notify`; the replay-emit equivalence per
  §1.
- The console OUTPUT ops bodies (univ8250_console_write_atomic/
  thread, device_lock/unlock) — registered pointers; the payload's
  print path stays the F.2 direct writer (recorded contract).
- console exit/suspend/unregister, `console_force_preferred_locked`,
  braille, keep_bootcon, devicetree/ACPI SPCR preferred consoles,
  kgdboc, `printk_devkmsg`, ttynull.
- `uart_port_spin_lock_init` real lock semantics (POD flag modeled).
- n_tty line-discipline runtime paths (open/close/read/write/
  poll) — registration-only, per F.11a's recorded tty gap.
- serial8250_console_setup's `console_msr_work` irq_work execution,
  `port->dev` pm_runtime legs (dev NULL in this family),
  UART_CAP_UUE/RTOIE/AFE/EFR legs for the isa ports (caps 0).

## 7. Verification plan

- Host cells (`rust/drivers/tty/tests/f11b_console_cells.rs` +
  printk crate `tests/console_cells.rs`): (a) console_setup decode
  table (ttyS0 → name/idx; legacy "0,9600"? no — the numeric form
  rewrites to ttyS<idx> :2659-2661; foreign names pass through);
  (b) register_console decision table over a fake registry (ttyS
  match + setup; a nonmatching name; the default-enable gate when
  preferred_console<0; the -ENOENT reject); (c) the con_printk
  byte shapes (nbcon/legacy/boot combinations); (d) the FULL
  univ8250_console_init chain on the emulated 16550A register file
  (reusing the F.11a Emu16550): isa DO_ONCE seed, cons binding,
  termios register program (exact byte ledger: LCR/DLAB/DLL/DLM/
  IER/FCR/MCR sequence incl. the divisor-12 outcome), flags/caps
  state, and the register_console endstate; (e) the DO_ONCE second
  call no-op; (f) the setup-failure unbind leg (iobase 0).
- Payload: single 4096 + 256 model boots zero-panic; the four
  comparators; full matrix `f11b1` (20 boots) on the new image;
  clippy EXACTLY the 8 baseline payload sites + 0 on touched
  crates; fmt clean; workspace tests green (+ new cells).
