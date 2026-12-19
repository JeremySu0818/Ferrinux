# F.11a — real tty/serial-core + 8250 + pnp-driver chain (golden L309-L310 re-earned functionally)

Date: 2026-12-19. Unit: F.11a (inventory 08 F.11). Replaces the
M-B.46-F PARTIAL serial pair (pinned banner + "pnp leg replay" +
ad-hoc abbreviated scratch probe) with the real chain over the new
crate `rust/drivers/tty` + the pnp/base driver-core integration.
Design: `docs/design/f11-serial-8250.md` (three corrections applied
at implementation time: configure-time MCR is 0, not OUT2; the QEMU
offset-4 "EFR" write lands in MCR; pnp devices have NO parent
device — core.c:147 names them, pnp_alloc_dev never sets one).

## What landed

- **New crate `rust/drivers/tty`** (`drivers-tty`): `tty_io`
  (tty_class via base `class_register`, `tty_alloc_driver`/
  `tty_register_driver` DYNAMIC_DEV, the ttyS device creation
  through base `device_initialize`/`device_add` parented to the
  pnp device), `serial_core` (`uart_driver`/`uart_state`/
  `uart_port`, `uart_register_driver`, the register-port/add-one-
  port/configure slices, `uart_get_ioinfos`/`uart_report_port`
  events, `uart_change_pm` state), `serial8250_core` (DFNS table,
  setup/set_defaults/uart_config, `find_match_or_unused`/
  `register_8250_port`, request/release_std_resource against the
  resource crate, the init head/tail sequence with the live banner
  event), `serial8250_port` (`config_port` + `autoconfig` +
  `autoconfig_16550a` + `rsa_autoconfig` over the injected `PortIo`
  seam — the FULL SCR test implemented), `serial8250_pnp` (the
  complete 151-row `PNP_DEV_TABLE` with driver_data flags,
  `serial_pnp_probe`).
- **pnp crate** (F.10a base): the pure driver.c logic
  (`compare_pnp_id` 'X'-wildcard + toupper + ANYDEVS,
  `match_device`, `pnp_bus_match`, `pnp_device_attach`/`_detach`
  status states, `pnp_port_index`/`pnp_port_start`/`pnp_irq` with
  -ENXIO) + `PnpDev.{did,status,driver_bound,drvdata}`.
- **Payload**: the REAL initcall engine grows two cells —
  `tty_class_init2` (third level-2 cell, System.map @...3358) and
  `pnp_init4` (level-4 `bus_register(&pnp_bus_type)` over the
  payload `F11_PNP_BUS` shim) — with the engine gates re-pinned
  (3 level-2 cells decoded + span shape, 1 subsys cell decoded,
  whole-table 6 cells, call counts, tty-class/pnp-bus LIVENESS
  gates). mb42f leg 2 registers each pnp object as a base device
  named `"%02x:%02x"` (core.c:147) on the pnp bus (parent NONE,
  pnp_alloc_dev never sets one) and records the Did on the object.
  The console-desc window's golden-L122 print site is now the
  PRODUCER of the `F11_TTYS_CONSOLE_LINE` witness consumed (never
  a hardcoded "console registered"). The mb46f serial slot runs
  `serial8250_init_head` (DFNS + banner event + uart_register_
  driver) → `pnp_register_driver` ("serial") → REAL
  `pnp_bus_match` over the four fixture devices (only 00:03
  PNP0501 binds; KBD/MOU/LPT1 miss incl. the PNP050X wildcard
  arms) → `pnp_device_probe` (active gate, PNP_READY→ATTACHED,
  direct-call vtable deviation) → `serial_pnp_probe` (pnp_port_-
  start 0x3f8, uartclk 1843200, `pnp_irq` GSI-identity 4,
  UPF_SHARE_IRQ) → `serial8250_register_8250_port` → the uart-core
  registration (state link, name "ttyS0", minor 64, cons set) →
  `uart_configure_port` with `request_region(0x3f8,8,"serial")`
  against the LIVE tree + the LIVE `autoconfig` over REAL
  inb/outb → the Report event → legacy "serial8250" platform
  device → `serial8250_register_ports` (slots 1-3 run their REAL
  failed probes on the unassigned QEMU ports 0x2f8/0x3e8/0x2e8 —
  IER-existence test + slot 3's MSR loopback leg — release and go
  silent) → silent isa platform driver. The old scratch-probe and
  replay-scan are DELETED.

## Endstate gates (in-payload, fail-loud)

ports[0] {PORT_16550A, uartclk 1843200, irq 4, iobase 0x3f8,
fifosize 16, CAP_FIFO, minor 64, cons, dev = the 00:03 pnp Did,
region surviving, ttyS0 device live and parented to 00:03};
ports[1..3] {UNKNOWN, dev = the legacy platform device, regions
claimed-then-released (NIL)}; uart_state[0] {line 0, refcount 1,
console, PM ON}; state[1..3] {linked, PM UNDEFINED}; pnp 00:03
{exactly one driver_bound, ATTACHED, drvdata 0, PNP_CONSOLE};
tty {exactly one registered driver, "ttyS" major 5 minor 64}; isa
legacy device {named "serial8250", driver bound}; ioport census:
the [0x0000-0x0CF7] window holds EXACTLY RTC + the IO|BUSY
"serial" [0x3F8-0x3FF] claim + FWCFG; console witness == line 0.

## Verification

- Host cells `rust/drivers/tty/tests/f11_serial_cells.rs` (6):
  the LIVE 16550A autoconfig contract against a QEMU-faithful
  emulated register file (type/caps/fcr/claim + the register
  endstate incl. the mcr-write ledger that DISPROVED the design's
  EFR note and OUT2 claim); the empty-port probe (silent, claim
  released, IER gate precedes every leg); the slot-4 MSR-loopback
  leg (0x1E write then restore, UNKNOWN); the `autoconfig_irq`
  fail-loud sentinel; the pnp id-table fixture decision
  (PNP0501 hits, PNP0303/PNP0f13/PNP0400/PNP0C0C miss); the FULL
  chain re-earning the banner+report EVENTS plus the complete
  tree/device endstate. All 6 pass; workspace `cargo test`:
  910 results, 0 failed.
- Clippy: drivers-tty + pnp lib + `--all-targets` 0; payload
  clippy EXACTLY the 8 baseline sites; fmt clean (drivers-tty,
  pnp, kernel-x86-64).
- Build: `f11a-build.json` (this dir, copy of the xtask record),
  image sha256
  `e5086b7c0fb44171291bdb53a72b5d7188f8327fe0b85d9959ce2d05644941d9`
  (carries the F.10c gate fix + F.11a).
- Spot boots: `boot-f11a-check4096.log` (model boot at 4096: zero
  panic sentinels, banner + `00:03: ttyS0 I/O:0x3f8 (irq = 4,
  base_baud = 115200) is a 16550A` from the real chain, all
  endstate gates passed, MB5A completion) — all four model
  comparators rc=0 against reference-m4096; the 256 model boot
  likewise reached-model.
- Full boot matrix **f11a1** (this dir, `matrix-f11a1.out` +
  `matrix-f11a1/`): **`MATRIX f11a1 pass=20 fail=0 (of 20)`** —
  all 4 reg strict comparisons + all 4×4 flag comparator groups
  rc=0 at the image above. All 8 boots reached-model; flag2048
  needed 2 and flag4096 3 attempts in the documented `tsc era
  pit-fail` flake class (ledger `matrix-f11a1/attempts.txt`, raw
  attempt logs under `matrix-f11a1/logs/attempts/`). This is also
  the full-matrix 20/20 verdict carried for the F.10c gate fix
  (see `docs/evidence/f10c-crs-resources-20261219/README.md`).

## Honest status

FUNCTIONAL for the modeled slice: the banner and report lines are
byproducts of genuine port registration, resource claiming, LIVE
hardware probing and tty device creation, each asserted
independently by the endstate gates; the empty-port probes execute
for real. RECORDED UNMODELED (design §6, inventory 08 F.11a): the
serial_base bus objects (ctrl/port devices + runtime PM), tty
cdev/devtmpfs nodes and all ldisc/open/read/write runtime paths,
the univ8250_console driver lifecycle (the early console line's
re-earning is F.11b), autoconfig_8250's deep scratch legs,
autoconfig_irq (provably unreachable), the rsa probe_regs leg,
uart_config rows beyond UNKNOWN/8250/16550/16550A/RSA, pnp root
objects, PCI/LPSS/MID/… 8250 sub-drivers (no matching fixture
hardware — their silent module inits are inventory-open), serial
suspend/resume/remove. A pnp-eligible second PNP05xx, UNKNOWN_DEV/
CIR_PORT matches, !active matches, non-16550A autoconfig outcomes
and gsi≥16 are fail-loud sentinels, never silent.
