# F.11a — real tty/serial-core + 8250 + pnp-driver chain re-earning the serial pair (golden L309-L310 ref numbering)

Date: 2026-12-19. Unit: F.11a (inventory 08 F.11). Replaces the
M-B.46-F PARTIAL serial pair (banner pinned + "pnp leg replay" over
the pnpacpi registry with an ad-hoc abbreviated live probe) with
the real chain: pnp bus + driver match → `serial_pnp_probe` →
`serial8250_register_8250_port` → uart core port registration →
`uart_configure_port` → real `autoconfig` hardware probe →
`uart_report_port`. Pinned tree `/home/jeremy/ferrinux-ref/linux`
(v7.3.9), defconfig
`/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/.config`.

## 1. Golden targets (reference-m4096 line numbers)

- L309 `Serial: 8250/16550 driver, 4 ports, IRQ sharing enabled`
- L310 `00:03: ttyS0 I/O:0x3f8 (irq = 4, base_baud = 115200) is a 16550A`

Config pins: SERIAL_8250=y, _PNP=y, _CONSOLE=y, _NR_UARTS=32
(UART_NR, 8250.h:97), _RUNTIME_UARTS=4 (nr_uarts,
8250_platform.c:35), _EXTENDED=y, _SHARE_IRQ=y (share_irqs :33 →
banner "enabled"), _DETECT_IRQ=y (asm/serial.h STD_COMX_FLAGS gains
UPF_AUTO_IRQ), _RSA=y (rsa_autoconfig LIVE leg, 8250_rsa.c:191),
_16550A_VARIANTS **not set** (autoconfig_16550a early-return),
GPIOLIB **not set** (mctrl_gpio_init → inline NULL,
serial_mctrl_gpio.h:130-135 — NOT an error), OF not set
(of_console_check compiled out, defconfig :1682 precedent),
SERIAL_DEV_BUS **not set**.

## 2. Pinned producer chain (initcall level 6 — the mb46f window)

`serial8250_init` (8250_platform.c:297-357, module_init) — order
IS the design (§4's deviation notes reference these numbers):

1. `serial8250_isa_init_ports` (DO_ONCE, :100-103) →
   `__serial8250_isa_init_ports` (:59-98): nr_uarts=4 ≤ UART_NR=32;
   `serial8250_setup_port(i)` (8250_core.c:343-366) for i<4:
   line/port_id = i, ops = univ8250_port_ops (chained with the RSA
   ops, :74-76), `serial8250_set_defaults` (8250_port.c:3225). Then
   the x86 `SERIAL_PORT_DFNS` (asm/serial.h:23-30): ports
   0x3F8/4, 0x2F8/3, 0x3E8/4, 0x2E8/3, uartclk = BASE_BAUD*16 =
   **1843200** for all four, flags STD_COMX_FLAGS =
   UPF_BOOT_AUTOCONF|UPF_SKIP_TEST|UPF_AUTO_IRQ for 0-2,
   STD_COM4_FLAGS = BOOT_AUTOCONF|AUTO_IRQ for slot 3 (NO
   SKIP_TEST). io_type unset ⇒ 0 = UPIO_PORT (serial_core.h:432
   SERIAL_IO_PORT). iotype stays 0 ⇒ match logic sees UPIO_PORT
   both sides (§ step 6).
2. **BANNER** `pr_info("Serial: 8250/16550 driver, %d ports, IRQ
   sharing %s\n", nr_uarts, str_enabled_disabled(share_irqs))`
   (:306-307) — 4 / "enabled".
3. `serial8250_reg.nr = UART_NR` (=32; :312 — the uart_state array
   size; the BANNER's 4 is nr_uarts, NOT drv->nr) →
   `uart_register_driver(&serial8250_reg)` (serial_core.c:2792-2853):
   state[32] kzalloc; `tty_alloc_driver(32, REAL_RAW|DYNAMIC_DEV)`;
   tty_driver{driver_name "serial_8250", name "ttyS", major 5
   (TTY_MAJOR), minor_start 64 (serial8250_reg.minor :555), type
   SERIAL, subtype NORMAL, init_termios B9600|CS8|CREAD|HUPCL|CLOCAL,
   ispeed/ospeed 9600}; tty_set_operations(uart_ops); per-state
   tty_port_init + port.ops = uart_port_ops; `tty_register_driver`
   (DYNAMIC_DEV ⇒ NO per-minor devices here; silent). serial8250_reg
   (8250_core.c:550-557): driver_name "serial_8250", dev_name
   "ttyS", major TTY_MAJOR, minor 64, cons SERIAL8250_CONSOLE.
4. `serial8250_pnp_init` (8250_pnp.c:529-532) →
   `pnp_register_driver(&serial_pnp_driver)` (pnp/driver.c:294-302:
   driver.name="serial", bus=&pnp_bus_type) → driver_register →
   driver_attach over the pnp bus:
   - `pnp_bus_match` (driver.c:171-179) = `match_device`
     (:44-58): driver id_table walk vs the device `id` list
     (`compare_pnp_id`, 3-char prefix fast path + exact strcmp).
     Fixture: ONLY 00:03 COM1 `PNP0501` matches (PNP0500/PNP0501 at
     8250_pnp.c:203/205, driver_data 0 — no UNKNOWN_DEV/CIR_PORT
     flags). KBD PNP0303/MOU PNP0f13/LPT1 PNP0400 match nothing.
   - `pnp_device_probe` (driver.c:82-124): `pnp_device_attach`
     (:60-70, PNP_READY→PNP_ATTACHED); dev->active (fixture: all
     four enabled via _STA) ⇒ NO pnp_activate_dev leg (a !active
     match would need `_SRS` — explicit sentinel, §5);
     `match_device` ⇒ `serial_pnp_probe(dev, dev_id)`; success ⇒
     `pnp_dev->driver = drv`.
   - `serial_pnp_probe` (8250_pnp.c:434-490): driver_data 0 ⇒ no
     guess leg; `pnp_port_valid(dev,0)` ⇒ iobase = pnp_port_start
     = **0x3f8** (the pnpacpi _CRS Io resource, F.10a era);
     uartclk = 1843200 (:459); dev = &pnp dev; flags =
     UPF_SKIP_TEST|UPF_BOOT_AUTOCONF (:461);
     `uart_read_port_properties` (serial_port.c:199-287):
     regshift 0; iotype = UPIO_PORT (iobase ≠ 0); irq =
     `pnp_irq(dev,0)` = **4** (the _CRS Irq gsi<16 identity);
     `port->flags |= UPF_SHARE_IRQ` (:284). (The dev_dbg :475 is
     below console level.)
5. `serial8250_register_8250_port` (8250_core.c:761-…):
   `serial8250_find_match_or_unused` (:701-736):
   `serial8250_match_port` (iotype equal ⇒ iobase equal) matches
   the ISA-seeded slot 0 (0x3f8, UPIO_PORT — seeded in step 1);
   slot 0 `port.dev == NULL` (register_ports has NOT run) ⇒ no
   uart_remove_one_port; field copy + `flags | UPF_BOOT_AUTOCONF`
   (pnp template ⇒ no UPF_AUTO_IRQ survives on slot 0);
   `uart->port.dev = pnp dev`; `serial8250_set_defaults`; then
   `uart_add_one_port(&serial8250_reg, &uart->port)`.
6. `uart_add_one_port` (serial_port.c:141) → `serial_ctrl_register_port`
   (serial_ctrl.c:39) → `serial_core_register_port`
   (serial_core.c:3331-3383): UPF_DEAD; ctrl device find/add; port
   device add; `serial_base_match_and_update_preferred_console`;
   `serial_core_add_one_port` (:3122-3206): state=line 0 link
   (refcount 1, state->uart_port, uport->state);
   `uport->name = "ttyS" + (name_base 0 + line 0)` = **"ttyS0"**
   (:3138); spin-lock init skip (`uart_console_registered` — our
   console [ttyS0] registered early, L122 era — state-gated);
   pm_state UNDEFINED; `uart_port_set_cons(uport, drv->cons)`
   (:3168); minor = 64+line; `tty_port_link_device`; then:
7. `uart_configure_port` (serial_core.c:2571-2650): iobase ok;
   flags: UPF_BOOT_AUTOCONF && !UPF_FIXED_TYPE ⇒ type=PORT_UNKNOWN
   + UART_CONFIG_TYPE; UART_CONFIG_IRQ NOT set (no UPF_AUTO_IRQ on
   the pnp-copied flags — line-verified above); `config_port` =
   `serial8250_config_port` (8250_port.c:3130-3161):
   `serial8250_request_std_resource` (:2924-2949):
   `request_region(0x3f8, 8<<regshift=8, "serial")` against the
   LIVE ioport tree (nests under the PCI0 [0x0000-0x0CF7] window,
   IO|BUSY — F.9a `__request_region` descent; RTC [0x70-0x77] and
   FWCFG [0x510-0x51B] do not overlap); `autoconfig` (§3);
   type != UNKNOWN && UART_CONFIG_IRQ ⇒ autoconfig_irq NEVER here
   (:3153 — the isa slots carry AUTO_IRQ but their autoconfig
   fails ⇒ UNKNOWN); type UNKNOWN ⇒ release (isa slots claim then
   release 0x2f8/0x3e8/0x2e8); `up->fcr = uart_config[type].fcr`.
   Back in configure_port: type != PORT_UNKNOWN ⇒
   **`uart_report_port`** (:2551-2569): ioinfos = `" I/O:0x3f8"`
   (`uart_get_ioinfos` :2535-2547, `%s I/O:0x%lx` minimal digits);
   `pr_info("%s%s%s%s (irq = %u, base_baud = %u) is a %s\n",
   dev_name(port->dev)="00:03", ": ", "ttyS0", " I/O:0x3f8", 4,
   uartclk/16=115200, uart_type→serial8250_type→
   uart_config[PORT_16550A].name="16550A")` — golden L310 byte
   shape. Then pm ON (`uart_change_pm` — ops->pm on an unstarted
   port: NO register ops); `mctrl &= TIOCM_DTR` (mctrl 0 ⇒ 0);
   `set_mctrl(port, 0)` → serial8250_set_mctrl writes the MCR
   byte from `up->mcr` — 0 here: OUT2 is set by
   `serial8250_init_mctrl` at STARTUP (.startup), which never ran
   for this never-opened console port (correction 2026-12-19,
   host-cell pinned: `Emu16550.mcr == 0` after configure; this
   doc's original "MCR = UART_MCR_OUT2" claim was wrong).
   rs485 not enabled; `port->cons && !console_is_registered` ⇒
   FALSE (console [ttyS0] registered early — state-gated, no
   second "printk: console [ttyS0] enabled" per golden); uart_console
   ⇒ NOT powered off (:2647).
8. tty device: `tty_port_register_device_attr_serdev` (:3194) →
   device "ttyS0" (major 5, minor 64+0, parent = the pnp device —
   golden L344 sysfs path `/devices/platform/i8042/serio0/...` is
   NOT ours; here the ttyS0 device hangs off 00:03). Silent.
9. `serial8250_isa_devs = platform_device_alloc("serial8250",
   PLAT8250_DEV_LEGACY)` + add (:326-334) — a platform device in
   the base model (F.10c resource loop: zero resources).
10. `serial8250_register_ports` (:368-389): slot 0 skipped
    (`up->port.dev` set by the pnp probe — the KEY ordering fact
    giving "00:03:" not the bare isa prefix); slots 1-3 get
    dev = the isa platform device and `uart_add_one_port` →
    configure → config_port → request_region(0x2f8/0x3e8/0x2e8,8)
    ok → autoconfig §3 → NO port there: IER-existence test fails
    (QEMU unassigned IO returns 0 ⇒ scratch3 != IER_ALL_INTR) ⇒
    UNKNOWN (slot 3 first FAILS the MSR loopback test: no
    SKIP_TEST ⇒ MCR=LOOP|OUT2|RTS, MSR&0xF8 != DCD|CTS=0x90...
    (MCR bit4 clear maintained) ⇒ return UNKNOWN) →
    release_region → **silent** (the `if (port->type !=
    PORT_UNKNOWN)` gate skips report/pm/set_mctrl).
11. `platform_driver_register(&serial8250_isa_driver)` (:338,
    driver "serial8250"): platform_match hits the serial8250
    legacy device ⇒ `serial8250_probe` (:210-228): no platdata, no
    acpi companion ⇒ return 0 — SILENT. (acpi_match_table
    RSCV0003 matches nothing.)

## 3. autoconfig (8250_port.c:1085-1225) — the LIVE hardware contract

With UPF_SKIP_TEST (COM1; slots 0-2 after DFNS) the MSR loopback
leg (:1158-1166) is SKIPPED; slot 3 (0x2E8) takes it. Sequence:

1. IER existence (:1121-1143): read IER; `out 0`; read&0xF →
   expect 0; `out 0xF`; read&0xF → expect 0xF; restore. Any
   deviation ⇒ type UNKNOWN (this is what kills the empty
   0x2f8/0x3e8/0x2e8 probes on QEMU). (The `outb(0xff,0x80)`
   legs are `#if defined(__i386__)` — NOT compiled on x86-64.)
2. `save_mcr` (:1146) + `save_lcr` (:1147).
3. LCR = UART_LCR_CONF_MODE_B (0xBF); EFR (offset 4) = 0;
   LCR = 0 (:1177-1179) — correction 2026-12-19, emu-proven: QEMU
   offset 4 is NOT DLAB-muxed (hw/char/serial.c), so the "EFR" write
   LANDS IN MCR (0 → 0 here, invisible in state; the host cell's
   mcr-write ledger records both bytes). The golden is unaffected:
   `save_mcr` (:1146) predates it and the post-detect restore writes
   the saved byte back. (The original "QEMU ignores the EFR write"
   note mis-described the side effect.)
4. **FCR = UART_FCR_ENABLE_FIFO** (0x01) (:1181).
5. `IIR & 0xC0`: 0 ⇒ autoconfig_8250; 0x40 ⇒ PORT_16550;
   **0xC0 ⇒ autoconfig_16550a** (:1190); 0x80 ⇒ UNKNOWN.
6. `autoconfig_16550a` (16550A_VARIANTS=n && !UPF_FULL_PROBE ⇒
   EARLY RETURN): type = PORT_16550A, capabilities |=
   UART_CAP_FIFO. (None of the EFR/16650/16750/SuperIO legs run —
   the LCR 0xE0 / EXCR probes NEVER touch our hardware.)
7. `rsa_autoconfig` (8250_rsa.c:191-201, RSA=y): type==16550A,
   but the chained `univ8250_config_port` (:51-73) only sets
   UART_PROBE_RSA when `up->port.iobase` is in the `probe_rsa[]`
   module-param table — EMPTY without `uart8250=` on the cmdline
   (token already fail-loud-gated by the B-46-1 sentinel) ⇒
   `up->probe & UART_PROBE_RSA == 0` ⇒ rsa_autoconfig returns
   after the type check — NO RSA register accesses (the golden
   boots identically; the port−8=0x3f0 access NEVER runs).
8. LCR = save_lcr (:1200); fifosize = uart_config[16550A] = 16;
   capabilities merge (:1202-1204). IER stays RESTORED (:1136);
   MCR is NOT restored (no leg needed — :1161 restore runs only
   in the loopback-test path; slot 3 restores it there after the
   failed MSR check).

Final LIVE register state of 0x3f8 after the run (gate-worthy):
IER = original (restored), LCR = original, FCR = FIFO enabled,
MCR = 0 (the §2-step-7 set_mctrl write of `up->mcr` — see the
correction there), IRQ line stays silent (IER 0).

## 4. Ferrinux implementation map

- NEW crate `rust/drivers/tty` (drivers-tty) — upstream
  drivers/tty hierarchy, modules: `tty_io` (tty_driver object,
  tty_class, tty_alloc_driver/tty_register_driver DYNAMIC_DEV leg,
  tty_port_register_device device creation via base), `tty_port`
  (link/register state), `serial_core` (uart_driver/uart_state/
  uart_port/uart_ops fn table, uart_register_driver,
  serial_core_register_port/add_one_port slices,
  uart_configure_port, uart_get_ioinfos/uart_report_port,
  uart_change_pm state), `serial8250_core` (uart_8250_port +
  UART_NR slots, DFNS table, setup_port/set_defaults/uart_config,
  find_match_or_unused/register_8250_port,
  request/release_std_resource via the resource crate,
  serial8250_init sequence), `serial8250_port` (config_port +
  autoconfig + autoconfig_16550a + rsa_autoconfig over an injected
  `PortIo` trait — host cells drive an emulated 16550A register
  file, the payload implements it with the real inb/outb),
  `serial8250_pnp` (FULL pnp_dev_table 154 entries + driver_data
  flags, serial_pnp_probe). Console-registry check via an
  injected `console_registered` bool (state produced at the early
  "printk: console [ttyS0] enabled" site).
- `rust/drivers/pnp`: add `PnpDriver`/`pnp_register_driver`
  (match_device/compare_pnp_id semantics), `pnp_device_attach/
  detach` status states, `pnp_bus_match` + `pnp_device_probe`
  driven through the BASE driver core (BusType/DriverType with
  payload-registered static shims — the F.10b trampoline pattern;
  base crate UNCHANGED); PnpDev gains `did` + `status`
  (PNP_READY/ATTACHED) + `driver_bound`.
- payload (main.rs): the REAL initcall engine gains two cells:
  `tty_class_init2` third in `.initcall2.init` (System.map
  ...3358 → the tty class lands at the postcore walk, live-gated)
  and `pnp_init4` in `.initcall4.init` (`bus_register
  (&pnp_bus_type)` — the payload BusType shim
  `F11_PNP_BUS`, `pnp_alloc_dev` never sets a parent: the devices
  hang off the bus root, NOT a "pnp0" device — that correction
  landed at implementation time; the pnp0/pnp-protocol-class
  devices remain recorded absent). mb42f leg-2 registers each pnp
  device in the base device model as "%02x:%02x" (core.c:147,
  protocol number 0) on the pnp bus, silent; the mb46f lines-14-15 block is DELETED
  and replaced by the drivers-tty orchestration at the same slot:
  isa-init → banner (from the crate's nr_uarts/share_irqs state) →
  uart_register_driver → pnp driver register (REAL match: exactly
  one PNP0501; the KBD/MOU/LPT1 legs run match and fail) → probe →
  8250 registration → configure with the LIVE autoconfig (this
  replaces the abbreviated scratch probe; IER is only ever
  read-masked/written-then-restored by the §3 sequence) → the
  report line rendered from the crate's event queue → isa platform
  device + register_ports (empty-port probes run and go silent) →
  isa platform driver. Endstate gates: ports[0] {line 0, type
  PORT_16550A, uartclk 1843200, irq 4, iobase 0x3f8, fifosize 16,
  CAP_FIFO, dev = the 00:03 pnp Did, state linked, cons set};
  ports[1..3] {type UNKNOWN, dev = serial8250 legacy dev, regions
  claimed+RELEASED}; ioport tree: [0x3f8-0x3ff] IO|BUSY "serial"
  under the PCI0 window (the ONLY surviving 8250 claim),
  events()==0; pnp 00:03 {ATTACHED, driver bound}; tty {class,
  driver "ttyS" major 5 base 64, device "ttyS0" registered}; the
  exact 2-line golden bytes still pinned by the f9c1-era window
  checker (re-earned from the functional path).

## 5. Explicit out-of-model (fail-loud sentinels, never fake success)

- a pnp device matching the serial table while `!active`
  (pnp_activate_dev needs `_SRS`/PNP_CONFIGURABLE — absent);
- an `uart8250=`/`8250.` param enabling a probe_rsa entry (the RSA
  register-access leg, port−8, is then reachable — recorded
  unmodeled, sentinel via the existing B-46-1 cmdline gates);
- a pnp-eligible device with a second PNP05xx (second ttyS line
  the goldens lack) or a match with UNKNOWN_DEV/CIR_PORT flags;
- an autoconfig outcome other than {0x3f8 ⇒ 16550A, empty ⇒
  UNKNOWN} (e.g. a 16650/16750/PCI-serial on the fixture);
- gsi ≥ 16 from the _CRS irq (register_gsi identity already pins);
- a console NOT registered at configure time (golden L122 proves
  it registered early);
- a cmdline touching 8250.*/console=/noacpi/pnpacpi (the existing
  B-46-1 sentinel set carries over).

## 6. Recorded unmodeled (no console observability on this family)

- the serial_base bus OBJECTS (ctrl/port devices + "port" driver,
  serial_base_bus.c:132/186 device_add, runtime PM state machines):
  modeled as direct state transitions on the uart_port
  (`port_dev`/`ctrl` presence flags + UPF_DEAD dance), NOT as
  sysfs device objects; the tty device IS modeled (base device).
- tty cdev/chrdev regions + devtmpfs nodes (F.8 recorded pending);
  ldisc/open/read/write runtime paths; uart_ops beyond
  set_mctrl/type/request_port/startup-free configure legs;
  serial8250 console driver lifecycle (univ8250_console, bootcon
  handover — the early "console [ttyS0] enabled" line stays the
  F.2-era producer; F.11b re-earns it here);
- autoconfig_8250's deep 8250-vs-16450 scratch legs (never entered:
  QEMU IIR returns 0xC0), autoconfig_irq (provably never reached,
  §2 step 7), the isa `outb(0xff,0x80)` i386-only legs, mctrl
  gpio (GPIOLIB=n), serdev, hub6 init (HUB6=n stub), 8250 PCI/
  LPSS/MID/EXAR/MOXA/PERICOM sub-drivers (no matching hardware;
  their module inits are silent — recorded OPEN for PCI-serial
  hardware), uart_config entries beyond UNKNOWN/8250/16550/16550A/
  RSA, tty_register_device attr groups (sysfs), pnp root driver
  ("pnp" driver object behind the pnp0 device — sysfs only), pnp
  suspend/resume/shutdown, platform serial8250 remove/suspend.
- The two adjacent ANNOUNCEMENT lines in the same window
  (`Non-volatile memory driver v1.3` = drivers/char/nvram.c:518 —
  NOT nvdimm — and `ACPI: bus type drm_connector registered` =
  drm_sysfs.c:87→glue.c:40) stay as-is in this unit (they belong
  to the nvram/drm obligations already recorded under mb46f).
