//! drivers/tty/serial/8250/8250_pnp.c subset: the FULL `pnp_dev_table`
//! (:28-…) with its `driver_data` flags, the `serial_pnp_driver`
//! identity and `serial_pnp_probe` (:433-490). Pinned v7.3.9.
//!
//! The table is the upstream list verbatim (151 entries + the NULL
//! terminator folded into the slice); `UNKNOWN_DEV` = 0x3000
//! (:25-26), `CIR_PORT` = 0x0800 (:26). The fixture (q35 q35 DSDT)
//! carries exactly ONE table-eligible device — COM1 `PNP0501`
//! (:203 area, driver_data 0, alongside `PNP0500`); KBD `PNP0303`,
//! MOU `PNP0f13` and LPT1 `PNP0400` run `match_device` and MISS
//! (their ids are in no table row — verified against the full list).
//!
//! A match with the `UNKNOWN_DEV` flag would run
//! `serial_pnp_guess_board` (:351-410, the port/memory/IRQ
//! brute-force guess) and a `CIR_PORT` match lands on the
//! `PORT_8250_CIR` fixed-type port — both are fixture-absent
//! shapes: explicit `TtyErr::IoTypeNotModeled`, never a silent skip
//! (design docs/design/f11-serial-8250.md §5).

use base::model::DeviceModel;
use kobject::KobjectTable;

use crate::serial8250_core::{serial8250_register_8250_port, U8250Core, Uart8250Port};
use crate::serial8250_port::PortIo;
use crate::serial_core::*;
use crate::tty_io::TtyCore;
use crate::TtyErr;

/// `UNKNOWN_DEV`/`CIR_PORT` (8250_pnp.c:25-26 — literal masks).
pub const UNKNOWN_DEV: u32 = 0x3000;
pub const CIR_PORT: u32 = 0x0800;

/// `serial_pnp_driver.driver.name` (:517).
pub const SERIAL_PNP_DRIVER_NAME: &[u8] = b"serial";

/// The `uart.port.uartclk` assignment (8250_pnp.c:459 — literal).
const PNP_UARTCLK: u32 = 1_843_200;

/// `struct pnp_device_id pnp_dev_table[]` (8250_pnp.c:28-…) — the
/// upstream rows verbatim, `id`/`driver_data`.
pub static PNP_DEV_TABLE: &[(&[u8; 7], u32)] = &[
    (b"AAC000F", 0),
    (b"ADC0001", 0),
    (b"ADC0002", 0),
    (b"AEI0250", 0),
    (b"AEI1240", 0),
    (b"ALI5123", 0),
    (b"AZT4001", 0),
    (b"BDP3336", 0),
    (b"BRI0A49", 0),
    (b"BRI1400", 0),
    (b"BRI3400", 0),
    (b"CPI4050", 0),
    (b"CTL3001", 0),
    (b"CTL3011", 0),
    (b"DAV0336", 0),
    (b"DMB1032", 0),
    (b"DMB2001", 0),
    (b"ETT0002", 0),
    (b"FUJ0202", 0),
    (b"FUJ0205", 0),
    (b"FUJ0206", 0),
    (b"FUJ0209", 0),
    (b"GVC000F", 0),
    (b"GVC0303", 0),
    (b"HAY0001", 0),
    (b"HAY000C", 0),
    (b"HAY000D", 0),
    (b"HAY5670", 0),
    (b"HAY5674", 0),
    (b"HAY5675", 0),
    (b"HAYF000", 0),
    (b"HAYF001", 0),
    (b"IBM0033", 0),
    (b"PNP4972", 0),
    (b"IXDC801", 0),
    (b"IXDC901", 0),
    (b"IXDD801", 0),
    (b"IXDD901", 0),
    (b"IXDF401", 0),
    (b"IXDF801", 0),
    (b"IXDF901", 0),
    (b"KOR4522", 0),
    (b"KORF661", 0),
    (b"LAS4040", 0),
    (b"LAS4540", 0),
    (b"LAS5440", 0),
    (b"MNP0281", 0),
    (b"MNP0336", 0),
    (b"MNP0339", 0),
    (b"MNP0342", 0),
    (b"MNP0500", 0),
    (b"MNP0501", 0),
    (b"MNP0502", 0),
    (b"MOT1105", 0),
    (b"MOT1111", 0),
    (b"MOT1114", 0),
    (b"MOT1115", 0),
    (b"MOT1190", 0),
    (b"MOT1501", 0),
    (b"MOT1502", 0),
    (b"MOT1505", 0),
    (b"MOT1509", 0),
    (b"MOT150A", 0),
    (b"MOT150F", 0),
    (b"MOT1510", 0),
    (b"MOT1550", 0),
    (b"MOT1560", 0),
    (b"MOT1580", 0),
    (b"MOT15B0", 0),
    (b"MOT15F0", 0),
    (b"MVX00A1", 0),
    (b"MVX00F2", 0),
    (b"PMC2430", 0),
    (b"PNP0500", 0),
    (b"PNP0501", 0),
    (b"PNPC000", 0),
    (b"PNPC001", 0),
    (b"PNPC031", 0),
    (b"PNPC032", 0),
    (b"PNPC100", 0),
    (b"PNPC101", 0),
    (b"PNPC102", 0),
    (b"PNPC103", 0),
    (b"PNPC104", 0),
    (b"PNPC105", 0),
    (b"PNPC106", 0),
    (b"PNPC107", 0),
    (b"PNPC108", 0),
    (b"PNPC109", 0),
    (b"PNPC10A", 0),
    (b"PNPC10B", 0),
    (b"PNPC10C", 0),
    (b"PNPC10D", 0),
    (b"PNPC10E", 0),
    (b"PNPC10F", 0),
    (b"PNP2000", 0),
    (b"ROK0030", 0),
    (b"ROK0100", 0),
    (b"ROK4120", 0),
    (b"ROK4920", 0),
    (b"RSS00A0", 0),
    (b"RSS0262", 0),
    (b"RSS0250", 0),
    (b"SUP1310", 0),
    (b"SUP1381", 0),
    (b"SUP1421", 0),
    (b"SUP1590", 0),
    (b"SUP1620", 0),
    (b"SUP1760", 0),
    (b"SUP2171", 0),
    (b"TEX0011", 0),
    (b"UAC000F", 0),
    (b"USR0000", 0),
    (b"USR0002", 0),
    (b"USR0004", 0),
    (b"USR0006", 0),
    (b"USR0007", 0),
    (b"USR0009", 0),
    (b"USR2002", 0),
    (b"USR2070", 0),
    (b"USR2080", 0),
    (b"USR3031", 0),
    (b"USR3050", 0),
    (b"USR3070", 0),
    (b"USR3080", 0),
    (b"USR3090", 0),
    (b"USR9100", 0),
    (b"USR9160", 0),
    (b"USR9170", 0),
    (b"USR9180", 0),
    (b"USR9190", 0),
    (b"WACFXXX", 0),
    (b"FPI2002", 0),
    (b"FUJ02B2", 0),
    (b"FUJ02B3", 0),
    (b"FUJ02B4", 0),
    (b"FUJ02B6", 0),
    (b"FUJ02B7", 0),
    (b"FUJ02B8", 0),
    (b"FUJ02B9", 0),
    (b"FUJ02BC", 0),
    (b"FUJ02E5", 0),
    (b"FUJ02E6", 0),
    (b"FUJ02E7", 0),
    (b"FUJ02E9", 0),
    (b"LTS0001", 0),
    (b"WCI0003", 0),
    (b"PNPCXXX", UNKNOWN_DEV),
    (b"PNPDXXX", UNKNOWN_DEV),
    (b"WEC1022", CIR_PORT),
    (b"SMCF010", CIR_PORT),
];

/// `serial_pnp_probe` (8250_pnp.c:433-490) — the probe body behind
/// `pnp_device_probe` (driver.c:82-124, whose attach/active legs the
/// payload runs first: `pnp_device_attach` PNP_READY→PNP_ATTACHED;
/// the fixture's four candidates are all `active` (via `_STA`) so
/// the `pnp_activate_dev` (`_SRS`-needing) leg never fires — a
/// `!active` MATCH is the design §5 sentinel, decided by the
/// payload). `dev_id->driver_data` arrives as `flags`.
///
/// The template build (:444-462): `memset` (the blank slot), the
/// iobase/mapbase selection from the pnp resources (:445-457),
/// uartclk, `dev`, `flags |= UPF_SKIP_TEST | UPF_BOOT_AUTOCONF`;
/// then `uart_read_port_properties` (serial_port.c:199-287 via
/// :91): regshift 0, `iotype = iobase ? UPIO_PORT : UPIO_MEM`, the
/// pnp irq leg `pnp_irq(dev, 0)` — the GSI through the x86
/// `acpi_register_gsi` identity (<16 — the F.10c-pinned policy; a
/// `>= 16` GSI is the design §5 sentinel), the `-ENXIO`
/// "no interrupt → fall back to polling" arm (`irq` stays 0,
/// :466-468) — and `flags |= UPF_SHARE_IRQ` (:284). Then
/// `serial8250_register_8250_port`; on success the `uart_console`
/// ⇒ `PNP_CONSOLE` capability bit (:485-486) and
/// `pnp_set_drvdata(dev, line)` (:488).
#[allow(clippy::too_many_arguments)]
pub fn serial_pnp_probe(
    core: &mut U8250Core,
    drv: &mut UartDriver,
    tty: &mut TtyCore,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    tree: &mut resource::ResourceTree,
    ioport_root: resource::Rid,
    dev: &mut pnp::PnpDev,
    flags: u32,
    io: &mut dyn PortIo,
    ev: &mut dyn FnMut(SerialEvent),
) -> Result<u32, TtyErr> {
    // :440-443 UNKNOWN_DEV ⇒ serial_pnp_guess_board — fixture-absent
    // brute-force guessing (its port/irq probing writes real
    // registers beyond the claimed model): explicit out-of-model.
    if flags & UNKNOWN_DEV != 0 {
        return Err(TtyErr::IoTypeNotModeled);
    }
    let mut tmpl = Uart8250Port::blank();
    // :445-457 resource selection.
    if flags & CIR_PORT != 0 {
        // The CIR leg forces PORT_8250_CIR + FIXED_PORT/FIXED_TYPE
        // (:446-448/:471-474) — a consumer-IR hardware shape absent
        // from the family: never claim silently.
        return Err(TtyErr::IoTypeNotModeled);
    } else if let Some(base) = pnp::pnp_port_start(dev, 0) {
        tmpl.port.iobase = base;
    } else if pnp_port_mem_present(dev) {
        // :452-455 the mapbase/UPF_IOREMAP leg: MMIO claim is the
        // recorded fixture-absent shape (serial8250_port request).
        return Err(TtyErr::IoTypeNotModeled);
    } else {
        return Err(TtyErr::Misuse); // :456 `-ENODEV` (no match ran)
    }
    tmpl.port.uartclk = PNP_UARTCLK; // :459
    tmpl.port.dev = dev.did; // :460 (&dev->dev — the base Did)
    tmpl.port.flags |= UPF_SKIP_TEST | UPF_BOOT_AUTOCONF; // :461
                                                          // :463 uart_read_port_properties (the subset above).
    tmpl.port.regshift = 0;
    tmpl.port.iotype = if tmpl.port.iobase != 0 {
        UPIO_PORT
    } else {
        UPIO_MEM
    };
    match pnp::pnp_irq(dev, 0) {
        Ok(gsi) if gsi < 16 => tmpl.port.irq = gsi, // acpi_register_gsi identity
        Ok(_) => return Err(TtyErr::IoTypeNotModeled), // §5 sentinel
        Err(_) => tmpl.port.irq = 0,                // -ENXIO → polling (:465-468)
    }
    tmpl.port.flags |= UPF_SHARE_IRQ; // serial_port.c:284
                                      // :477 serial8250_register_8250_port.
    let line = serial8250_register_8250_port(
        core,
        drv,
        tty,
        model,
        tab,
        tree,
        ioport_root,
        &tmpl,
        io,
        ev,
    )?;
    // :484-486 `uart_console(&port->port)` ⇒ PNP_CONSOLE.
    let port = &core.ports[line as usize].port;
    if port.cons && port.line == drv.cons_line {
        dev.capabilities |= pnp::PNP_CONSOLE;
    }
    // :488 `pnp_set_drvdata(dev, line)`.
    dev.drvdata = line as i32;
    Ok(line)
}

/// The `pnp_mem_valid(dev, 0)` test of :452.
fn pnp_port_mem_present(dev: &pnp::PnpDev) -> bool {
    dev.res[..dev.nres]
        .iter()
        .any(|r| r.kind == acpi_parse::resources::PnpResKind::Mem && !r.disabled)
}
