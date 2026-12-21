//! Ferrinux tty core + serial core + 8250 family — the drivers/tty
//! slice re-earning the golden serial pair (F.11a), pinned v7.3.9.
//!
//! Counterparts (design `docs/design/f11-serial-8250.md` §2-§4):
//! - `tty_io`: the `tty_driver` object, `tty_class` registration,
//!   `tty_alloc_driver`/`tty_register_driver` (the DYNAMIC_DEV legs
//!   — no per-minor devices at driver register) and the
//!   `tty_port_register_device_attr_serdev` device creation
//!   (drivers/tty/tty_io.c, tty_drv.c slices).
//! - `serial_core`: `uart_driver`/`uart_state`/`uart_port`,
//!   `uart_register_driver` (serial_core.c:2792-2853), the
//!   `serial_core_register_port`/`serial_core_add_one_port`
//!   (:3122-3206/:3331-3383) slices, `uart_configure_port`
//!   (:2571-2650) and `uart_get_ioinfos`/`uart_report_port`
//!   (:2535-2569).
//! - `serial8250_core`: the `uart_8250_port` array, the x86
//!   `SERIAL_PORT_DFNS` ISA setup (8250_platform.c:59-98 +
//!   asm/serial.h:23-30), `serial8250_register_8250_port`
//!   (8250_core.c:761+) with `serial8250_find_match_or_unused`
//!   (:701-736), `serial8250_register_ports` (:368-389) and the
//!   `serial8250_init` orchestration (8250_platform.c:297-357).
//! - `serial8250_port`: `serial8250_config_port`
//!   (8250_port.c:3130-3161), the resource claim/release
//!   (:2924-2969) and the LIVE hardware `autoconfig`
//!   (:1085-1225 / autoconfig_16550a / rsa_autoconfig) over the
//!   injected `PortIo` (host cells drive an emulated register
//!   file; the payload wires the real inb/outb).
//! - `serial8250_pnp`: the full `pnp_dev_table` (8250_pnp.c:28+,
//!   151 entries with `driver_data` flags) and `serial_pnp_probe`
//!   (:434-490).
//! - `vt` + `vgacon` (F.VT): the `con_init` CON_INITCALL slice
//!   (drivers/tty/vt/vt.c:3849-3915 + the vc init/csi_J/redraw
//!   legs) and drivers/video/console/vgacon.c: the startup probe/
//!   palette legs, the cursor CR ledgers, switch/save_screen/
//!   set_origin/set_palette — upstream dir mapping recorded in
//!   maps/upstream-map.toml (design docs/design/fvt-vt-console.md).
//!
//! The golden pair is emitted as `SerialEvent`s drained and
//! rendered by the payload at the level-6 slot:
//! - `Serial: 8250/16550 driver, %d ports, IRQ sharing %s`
//!   (8250_platform.c:306);
//! - the `uart_report_port` pr_info "%s%s%s%s (irq = %u, base_baud
//!   = %u) is a %s" — the `00:03: ttyS0 I/O:0x3f8 (irq = 4,
//!   base_baud = 115200) is a 16550A` shape.
//!
//! Modelled-vs-recorded scope (design §5-§6): the serial_base bus
//! OBJECTS (ctrl/port devices + runtime PM, serial_base_bus.c) are
//! direct state transitions on `UartPort` (`dead`, `port_dev`,
//! `ctrl_dev` flags), not sysfs objects; tty cdev/devtmpfs nodes,
//! ldisc/open paths, the univ8250_console lifecycle, autoconfig_irq
//! (provably unreachable: the AUTO_IRQ isa slots never pass
//! autoconfig, design §2 step 7), autoconfig_8250's deep legs (the
//! fixture IIR never selects them — the impl is still faithful),
//! the RSA register-access leg (`uart8250=` param — empty
//! probe_rsa table ⇒ never set; explicit error otherwise), hub6
//! (HUB6=n), the 8250 PCI/LPSS/MID/... sub-drivers (no matching
//! hardware), and mctrl gpio (GPIOLIB=n ⇒ NULL leg) are recorded
//! unmodeled. Explicit out-of-model errors, never fake success.
//!
//! no_std; fixed capacity; the ONLY unsafe lives in the payload's
//! `PortIo` implementation, never here.

#![deny(warnings)]
#![no_std]

pub mod consolemap;
pub mod selection;
pub mod kbd;
pub mod serial8250_core;
pub mod serial8250_pnp;
pub mod serial8250_port;
pub mod serial_core;
pub mod tty_io;
pub mod vgacon;
pub mod vt;

/// Crate-level errors: every one is an EXPLICIT out-of-model or
/// capacity condition (functional-first: never a fake success).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TtyErr {
    /// fixed-capacity exhaustion (≙ a kzalloc -ENOMEM leg).
    OutOfSpace,
    /// `device_add` failed (payload model) — the code is carried.
    DeviceAdd(i32),
    /// A console was NOT registered at `uart_configure_port` time
    /// (golden L122 proves the early console registered; a
    /// re-registration print would diverge — design §5).
    ConsoleNotRegistered,
    /// `probe_rsa[]` was populated (`uart8250=` cmdline): the RSA
    /// register-access leg (port−8) is recorded unmodeled —
    /// fail loud rather than skip (design §5).
    RsaProbeLeg,
    /// an iotype beyond UPIO_PORT (MMIO/HUB6/...) reached the
    /// configure path: fixture-absent shape.
    IoTypeNotModeled,
    /// `autoconfig_irq` was reached (8250_port.c:3153) — provably
    /// impossible on this family (design §2 step 7); reaching it
    /// means the fixture model broke.
    AutoIrqLeg,
    /// `autoconfig`'s caps-assign compare mismatched
    /// (8250_port.c:1226-1229 `dev_warn "detected caps"`): a
    /// fixture-out-of-model detection print.
    DetectedCapsMismatch,
    /// A `console=uart[8250],…` earlycon-replacement entry reached
    /// `univ8250_console_match` (8250_core.c:496-513): the
    /// bootconsole family is fixture-absent (design
    /// f11b-console-lifecycle.md §1/§4) — fail loud rather than
    /// skip the earlycon port-scan/setup leg.
    EarlyconMatchNotModeled,
    /// model misuse guard (double registration, dead index...).
    Misuse,
}
