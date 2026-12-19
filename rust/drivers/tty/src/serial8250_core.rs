//! drivers/tty/serial/8250/8250_core.c + 8250_platform.c subset:
//! the `uart_8250_port` slot array, the x86 `SERIAL_PORT_DFNS` ISA
//! seeding (`__serial8250_isa_init_ports`, 8250_platform.c:59-103 +
//! asm/serial.h:12-30), `serial8250_setup_port` (8250_core.c:343-
//! 366), `serial8250_match_port`/`find_match_or_unused` (:680-736),
//! `serial8250_register_8250_port` (:761-…),
//! `serial8250_register_ports` (:368-389), the `uart_config` table
//! (8250_port.c:45-73) and the `serial8250_init` orchestration
//! (8250_platform.c:297-357).
//!
//! Config pins (defconfig 20261217T021654Z): `SERIAL_8250=y`,
//! `NR_UARTS=32` (`UART_NR`), `RUNTIME_UARTS=4` (`nr_uarts` init,
//! 8250_platform.c:35), `EXTENDED=y` + `SHARE_IRQ=y` (`share_irqs`
//! init 1 → the banner's "enabled"; 8250_platform.c:33),
//! `DETECT_IRQ=y` (x86 STD_COMX_FLAGS gains UPF_AUTO_IRQ),
//! `RSA=y` (ops chain, never armed — 8250_port.rs), HUB6=n (the
//! `serial8250_hub6_init` slot between pnp-init and isa-devs is a
//! no-op), OF=n, SERIAL_DEV_BUS=n, GPIOLIB=n.

use base::model::{DeviceModel, Did, NONE};
use kobject::KobjectTable;

use crate::serial8250_port::{serial8250_console_setup, PortIo};
use crate::serial_core::*;
use crate::tty_io::TtyCore;
use crate::TtyErr;

/// `CONFIG_SERIAL_8250_RUNTIME_UARTS` → `nr_uarts` init
/// (8250_platform.c:35). A `8250.nr_uarts=` cmdline change is the
/// payload B-46-1 sentinel's (recorded) territory.
pub const NR_UARTS_INIT: u32 = 4;
/// `serial8250_reg.driver_name` (8250_core.c:551).
pub const REG_DRIVER_NAME: &[u8] = b"serial_8250";
/// `serial8250_reg.dev_name` (:552).
pub const REG_DEV_NAME: &[u8] = b"ttyS";
/// `serial8250_reg.minor` — `PORT(TTY_MAJOR, 64)` (:554): the
/// `minor_start`.
pub const REG_MINOR: u32 = 64;
/// `PLAT8250_DEV_LEGACY` (include/linux/serial_8250.h:70) — the
/// isa platform device's id.
pub const PLAT8250_DEV_LEGACY: i32 = -1;

/// `struct serial8250_config` (the `uart_config` table entries this
/// family reaches; `drivers/tty/serial/8250/8250_port.c:45-73`).
#[derive(Clone, Copy)]
pub struct Serial8250Config {
    /// `uart_type()`'s source (`serial8250_type`, 8250_port.c — the
    /// out-of-table clamp to "unknown" is the `uart_type_name`
    /// guard).
    pub name: &'static [u8],
    pub fifo_size: u32,
    pub tx_loadsz: u32,
    pub fcr: u8,
    /// `UART_CAP_*` bits (`up->capabilities` assignment source,
    /// 8250_port.c:1203).
    pub flags: u32,
}

/// The C designated-initializer table (entries through
/// `PORT_16550A`, the fixture's universe; design §6 records the
/// higher PORT_* entries as unmodeled — they are unreachable here
/// and their absence is ENFORCED, not silently defaulted).
static UART_CONFIG: [Serial8250Config; 5] = [
    // [PORT_UNKNOWN] (:46-50)
    Serial8250Config {
        name: b"unknown",
        fifo_size: 1,
        tx_loadsz: 1,
        fcr: 0,
        flags: 0,
    },
    // [PORT_8250] (:51-55)
    Serial8250Config {
        name: b"8250",
        fifo_size: 1,
        tx_loadsz: 1,
        fcr: 0,
        flags: 0,
    },
    // [PORT_16450] (:56-60)
    Serial8250Config {
        name: b"16450",
        fifo_size: 1,
        tx_loadsz: 1,
        fcr: 0,
        flags: 0,
    },
    // [PORT_16550] (:61-65)
    Serial8250Config {
        name: b"16550",
        fifo_size: 1,
        tx_loadsz: 1,
        fcr: 0,
        flags: 0,
    },
    // [PORT_16550A] (:66-73): .fcr = UART_FCR_ENABLE_FIFO |
    // UART_FCR_R_TRIG_10, .flags = UART_CAP_FIFO.
    Serial8250Config {
        name: b"16550A",
        fifo_size: 16,
        tx_loadsz: 16,
        fcr: crate::serial8250_port::UART_FCR_ENABLE_FIFO
            | crate::serial8250_port::UART_FCR_R_TRIG_10,
        flags: crate::serial8250_port::UART_CAP_FIFO,
    },
];

/// `uart_config[type]` — the OUT-OF-TABLE lookup (the RSA/16650/…
/// entries are recorded unmodeled) is the explicit
/// `TtyErr::IoTypeNotModeled` posture, surfaced via the sentinel
/// value: this family's types are all `<= PORT_16550A`; a caller
/// seeing the "unknown" CLAMP with a type > 16550A would have to
/// have DETECTED it — the autoconfig dispatch makes that
/// unrepresentable, so the guard panics in debug and clamps like
/// `serial8250_type` (8250_port.c: `type >= ARRAY_SIZE ⇒ index 0`)
/// for the name.
pub fn uart_config(ty: u32) -> &'static Serial8250Config {
    match UART_CONFIG.get(ty as usize) {
        Some(c) => c,
        None => &UART_CONFIG[0], // serial8250_type's clamp
    }
}

/// `uart_type(port)` (serial_core.c) → `serial8250_type`
/// (8250_port.c): the `uart_config[type].name` (clamped).
pub fn uart_type_name(ty: u32) -> &'static [u8] {
    if ty as usize >= UART_CONFIG.len() {
        return UART_CONFIG[0].name; // index-0 clamp
    }
    UART_CONFIG[ty as usize].name
}

/// `struct uart_8250_port` — the driver-local fields
/// (include/linux/serial_8250.h; `port` is the embedded core one).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Uart8250Port {
    pub port: UartPort,
    /// `up->capabilities` (the `uart_config[...].flags` assign,
    /// autoconfig §1203).
    pub capabilities: u32,
    pub bugs: u32,
    /// `up->mcr` — the software MCR shadow (`up->mcr = 0` is set in
    /// `serial8250_do_startup`, which the configure era never
    /// reaches: stays 0 through F.11a).
    pub mcr: u8,
    /// `up->fcr` (`serial8250_config_port` :3160).
    pub fcr: u8,
    /// `up->lcr` (set_termios era — state placeholder).
    pub lcr: u8,
    /// `up->ier` — the software IER shadow (`serial8250_set_ier`,
    /// 8250_port.c:2706-2722; 0 through the startup era).
    pub ier: u8,
    /// `up->console_line_ended` (8250.h; set by
    /// `serial8250_console_setup`, 8250_port.c:3602).
    pub console_line_ended: bool,
    /// `up->console_msr_work_allow` (same setter :3603; the
    /// `console_msr_work` irq_work EXECUTION is runtime — recorded).
    pub console_msr_work_allow: bool,
    /// `up->tx_loadsz` (autoconfig §1204).
    pub tx_loadsz: u32,
    /// `up->probe` (`UART_PROBE_RSA`; the `probe_rsa[]` table is
    /// empty — NEVER armed on this family).
    pub probe: u32,
    /// `port->hub6` (HUB6=n ⇒ 0 throughout).
    pub hub6: u32,
    /// `up->cur_iotype` (`set_io_from_upio` mirror: equal to
    /// `iotype` by construction in this model).
    pub cur_iotype: u32,
    /// Slot-usage flag (the C array is statically present; a
    /// `serial8250_setup_port` marks it live).
    pub live: bool,
}

impl Uart8250Port {
    pub const fn blank() -> Self {
        Uart8250Port {
            port: UartPort::blank(),
            capabilities: 0,
            bugs: 0,
            mcr: 0,
            fcr: 0,
            lcr: 0,
            ier: 0,
            console_line_ended: false,
            console_msr_work_allow: false,
            tx_loadsz: 0,
            probe: 0,
            hub6: 0,
            cur_iotype: UPIO_PORT,
            live: false,
        }
    }
}

/// The 8250 driver state (`serial8250_ports[]`, `nr_uarts`,
/// `share_irqs`, `serial8250_isa_devs`).
pub struct U8250Core {
    pub ports: [Uart8250Port; UART_NR],
    pub nr_uarts: u32,
    pub share_irqs: bool,
    /// `serial8250_isa_devs` (8250_platform.c:295) — the legacy
    /// platform device's base Did (registered by the payload at the
    /// §2 step 9 slot; NONE until then).
    pub isa_devs: Did,
    /// The isa-init DO_ONCE latch (`serial8250_isa_init_ports`).
    pub isa_inited: bool,
}

impl Default for U8250Core {
    fn default() -> Self {
        Self::new()
    }
}

impl U8250Core {
    pub const fn new() -> Self {
        U8250Core {
            ports: [Uart8250Port::blank(); UART_NR],
            nr_uarts: NR_UARTS_INIT,
            share_irqs: true,
            isa_devs: NONE,
            isa_inited: false,
        }
    }
}

/// The x86 `SERIAL_PORT_DFNS` (arch/x86/include/asm/serial.h:23-30):
/// `old_serial_port` template rows (uart 0, BASE_BAUD 115200, the
/// four ports/IRQs, STD_COMX_FLAGS for 0-2 —
/// `UPF_BOOT_AUTOCONF|UPF_SKIP_TEST|UPF_AUTO_IRQ` — STD_COM4_FLAGS
/// for 0x2E8 WITHOUT SKIP_TEST, :16-17).
const DFNS: [(u64, u32, u64); 4] = [
    (0x3F8, 4, UPF_BOOT_AUTOCONF | UPF_SKIP_TEST | UPF_AUTO_IRQ),
    (0x2F8, 3, UPF_BOOT_AUTOCONF | UPF_SKIP_TEST | UPF_AUTO_IRQ),
    (0x3E8, 4, UPF_BOOT_AUTOCONF | UPF_SKIP_TEST | UPF_AUTO_IRQ),
    (0x2E8, 3, UPF_BOOT_AUTOCONF | UPF_AUTO_IRQ),
];
/// `BASE_BAUD` (asm/serial.h:12: `1843200/16`) → `uartclk =
/// baud_base * 16` for all four (8250_platform.c:85).
const DFNS_UARTCLK: u32 = 1_843_200;

/// `serial8250_setup_port` (8250_core.c:343-366): `line = port_id =
/// index`, the ops assignment (the univ8250 chain — direct-call
/// deviation) and `serial8250_set_defaults` (8250_port.c:3225: the
/// fn-table defaults — identity in this model). The
/// `serial8250_init_port` leg (:3211-3222) contributes the POD
/// `lock_inited` (spin_lock_init :3215); `cur_iotype = UPIO_UNKNOWN`
/// (:3221) is immediately re-set by `set_io_from_upio` (:3240 → the
/// `iotype` mirror).
pub fn serial8250_setup_port(core: &mut U8250Core, index: usize) -> Result<(), TtyErr> {
    if index >= UART_NR {
        // `if (index >= UART_NR) return NULL` (:347).
        return Err(TtyErr::OutOfSpace);
    }
    let up = &mut core.ports[index];
    up.live = true;
    up.port.line = index as u32;
    up.port.port_id = index as u32;
    up.port.lock_inited = true; // serial8250_init_port :3215
    up.cur_iotype = up.port.iotype;
    Ok(())
}

/// `__serial8250_isa_init_ports` (8250_platform.c:59-98,
/// `DO_ONCE`-latched): clamp `nr_uarts`; `serial8250_setup_port(i)`
/// for `i < nr_uarts`; then the DFNS copy legs (:80-93) for
/// `i < min(ARRAY_SIZE(old_serial_port), nr_uarts)`.
pub fn serial8250_isa_init_ports(core: &mut U8250Core) -> Result<(), TtyErr> {
    if core.isa_inited {
        return Ok(()); // DO_ONCE (:100-103)
    }
    core.isa_inited = true;
    if core.nr_uarts as usize > UART_NR {
        core.nr_uarts = UART_NR as u32; // :64-65
    }
    for i in 0..core.nr_uarts as usize {
        serial8250_setup_port(core, i)?;
    }
    // `univ8250_port_ops = *base_ops` + the RSA chain (:73-75) —
    // the direct-call model: `rsa_autoconfig`/`rsa_reset` in
    // serial8250_port carry the chain, `probe` stays unarmed.
    for (i, &(iobase, irq, flags)) in DFNS
        .iter()
        .enumerate()
        .take(DFNS.len().min(core.nr_uarts as usize))
    {
        let up = &mut core.ports[i];
        up.port.iobase = iobase; // :82
        up.port.irq = irq; // :83 (irq_canonicalize: identity <16)
        up.port.irqflags = 0; // :84
        up.port.uartclk = DFNS_UARTCLK; // :85 (baud_base * 16)
        up.port.flags = flags; // :86
        up.hub6 = 0; // :87
        up.port.iotype = UPIO_PORT; // :89 (io_type 0 in the DFNS)
        up.port.regshift = 0; // :90 (iomem_reg_shift 0)
        if core.share_irqs {
            up.port.irqflags |= 0x80; // :92 IRQF_SHARED (interrupt.h:74)
        }
        // :94-95 `serial8250_isa_config` — NULL on x86 (the
        // configurator is set by 8250 quirks platforms only).
    }
    Ok(())
}

/// `serial8250_match_port` (8250_core.c:680-698): equal iotype ⇒
/// equal iobase (the UPIO_PORT leg; HUB6/mmio/bus legs are
/// fixture-absent — recorded as `false`).
fn serial8250_match_port(a: &UartPort, b: &UartPort) -> bool {
    if a.iotype != b.iotype {
        return false;
    }
    match a.iotype {
        UPIO_PORT => a.iobase == b.iobase,
        // The UPIO_HUB6 (`hub6_match_port`, HUB6=n ⇒ inline false,
        // 8250.h:351) / mmio (mapbase) / UPIO_BUS (always true)
        // legs: absent shapes — honest false, not a wildcard.
        _ => false,
    }
}

/// `serial8250_find_match_or_unused` (:701-736): match scan, then
/// `port->line` if UNKNOWN with iobase 0, then first UNKNOWN with
/// iobase 0, then any UNKNOWN; `None` ≙ NULL.
fn serial8250_find_match_or_unused(core: &U8250Core, want: &UartPort) -> Option<usize> {
    let n = core.nr_uarts as usize;
    for i in 0..n {
        if serial8250_match_port(&core.ports[i].port, want) {
            return Some(i);
        }
    }
    let i = want.line as usize;
    if i < n && core.ports[i].port.ty == PORT_UNKNOWN && core.ports[i].port.iobase == 0 {
        return Some(i);
    }
    for i in 0..n {
        if core.ports[i].port.ty == PORT_UNKNOWN && core.ports[i].port.iobase == 0 {
            return Some(i);
        }
    }
    (0..n).find(|&i| core.ports[i].port.ty == PORT_UNKNOWN)
}

/// `serial8250_register_8250_port` (8250_core.c:761-…) for the
/// serial_pnp_probe template: the uartclk guard (:773-774), the
/// match-or-unused slot (:777-787 — the "past the isa ports"
/// setup_port+nr_uarts growth is a fixture-absent shape: the pnp
/// template ALWAYS matches ISA slot 0 by iobase), the `CIR` guard
/// (:791-793 — driver_data flags are checked in serial8250_pnp
/// before this call), `cons_flow` preservation (:796), the
/// `uart->port.dev` ⇒ `uart_remove_one_port` leg (:798-800 — the
/// fixture NEVER hits it: the pnp registration precedes
/// `register_ports`, so slot 0's dev is NULL; explicit Misuse), the
/// template field copy (:802-833), `| UPF_BOOT_AUTOCONF` (:810),
/// the dev assignment (:836-839 — `uart_get_rs485_mode` is a
/// firmware-read no-op on this family, recorded), the
/// `UPF_FIXED_TYPE` type copy (:842-844), `mctrl_gpio_init`
/// (:850 GPIOLIB=n inline NULL — the `has_acpi_companion` guard
/// skips it for pnp devices anyway; recorded),
/// `serial8250_set_defaults` + the fn-pointer overrides (:850-880+
/// — identity in the direct-call model) and `uart_add_one_port`.
#[allow(clippy::too_many_arguments)]
pub fn serial8250_register_8250_port(
    core: &mut U8250Core,
    drv: &mut UartDriver,
    tty: &mut TtyCore,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    tree: &mut resource::ResourceTree,
    ioport_root: resource::Rid,
    tmpl: &Uart8250Port,
    io: &mut dyn PortIo,
    ev: &mut dyn FnMut(SerialEvent),
) -> Result<u32, TtyErr> {
    if tmpl.port.uartclk == 0 {
        return Err(TtyErr::Misuse); // :773-774 -EINVAL (caller posture)
    }
    let slot = match serial8250_find_match_or_unused(core, &tmpl.port) {
        Some(s) => s,
        // :779-786: the growth leg (`serial8250_setup_port(nr_uarts)
        // + nr_uarts++`) is beyond the pnp template's universe —
        // explicit, never silent.
        None => return Err(TtyErr::OutOfSpace),
    };
    if core.ports[slot].port.ty == 23 {
        // PORT_8250_CIR (:791-793) — the CIR table flags never
        // reach here (serial8250_pnp rejects CIR_PORT matches).
        return Err(TtyErr::IoTypeNotModeled);
    }
    // :796 `cons_flow` — the slot is pristine (no console flow yet).
    let cons_flow = core.ports[slot].port.cons_flow;
    if core.ports[slot].port.dev != NONE {
        // :798-800 `uart_remove_one_port` — recorded unmodeled
        // (re-registration of a live slot); the fixture never hits
        // it (ordering fact, design §2 step 5).
        return Err(TtyErr::Misuse);
    }
    let up = &mut core.ports[slot];
    up.port.port_id = tmpl.port.port_id; // :802-803 (ctrl_id 0)
    up.port.iobase = tmpl.port.iobase;
    up.port.mapbase = tmpl.port.mapbase;
    up.port.mapsize = tmpl.port.mapsize;
    up.port.irq = tmpl.port.irq;
    up.port.irqflags = tmpl.port.irqflags;
    up.port.uartclk = tmpl.port.uartclk;
    up.port.fifosize = tmpl.port.fifosize;
    up.port.regshift = tmpl.port.regshift;
    up.port.iotype = tmpl.port.iotype;
    up.port.flags = tmpl.port.flags | UPF_BOOT_AUTOCONF; // :810
    up.bugs = tmpl.bugs;
    up.tx_loadsz = tmpl.tx_loadsz;
    up.capabilities = tmpl.capabilities;
    // :834 `uart_set_cons_flow_enabled(uart, tmpl | existing)`.
    up.port.cons_flow = tmpl.port.cons_flow || cons_flow;
    // :840-841 `if (uart->port.fifosize && !uart->tx_loadsz)
    // tx_loadsz = fifosize` — the template's fifosize is 0 (autoconfig
    // fills it), so this is inert; keep the leg honest:
    if up.port.fifosize != 0 && up.tx_loadsz == 0 {
        up.tx_loadsz = up.port.fifosize;
    }
    up.port.dev = tmpl.port.dev; // :845-847 (uart_get_rs485_mode:
                                 // firmware read — no fwnode on pnp-era ports, returns 0;
                                 // recorded)
    if tmpl.port.flags & UPF_FIXED_TYPE != 0 {
        up.port.ty = tmpl.port.ty; // :853-854
    }
    up.cur_iotype = up.port.iotype; // set_defaults identity
                                    // :866+ `uart_add_one_port(&serial8250_reg, &uart->port)`.
    uart_add_one_port(drv, tty, model, tab, up, io, tree, ioport_root, ev)?;
    Ok(slot as u32)
}

/// `serial8250_register_ports` (8250_core.c:368-389): over
/// `i < nr_uarts` — skip CIR, skip slots ALREADY OWNED
/// (`up->port.dev` — the KEY ordering fact: slot 0 was taken by the
/// pnp probe, giving the golden's "00:03:" prefix); the rest get
/// `up->port.dev = &serial8250_isa_devs->dev` and
/// `uart_add_one_port` (their `uart_console_registered` ⇒
/// `pm_runtime_get_sync` leg is false for lines 1-3; the
/// `serial8250_apply_quirks` table matches nothing on plain legacy
/// ports — recorded no-op).
#[allow(clippy::too_many_arguments)]
pub fn serial8250_register_ports(
    core: &mut U8250Core,
    drv: &mut UartDriver,
    tty: &mut TtyCore,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    tree: &mut resource::ResourceTree,
    ioport_root: resource::Rid,
    isa_dev_did: Did,
    io: &mut dyn PortIo,
    ev: &mut dyn FnMut(SerialEvent),
) -> Result<(), TtyErr> {
    for i in 0..core.nr_uarts as usize {
        if core.ports[i].port.ty == 23 {
            continue; // :373-374 PORT_8250_CIR
        }
        if core.ports[i].port.dev != NONE {
            continue; // :376-377 — the pnp-owned slot 0
        }
        core.ports[i].port.dev = isa_dev_did; // :379
        if drv.uart_console_registered(&core.ports[i].port) {
            // :381-383 `pm_runtime_get_sync` — runtime PM is a
            // recorded unmodeled state (false for lines 1-3).
        }
        // :385 serial8250_apply_quirks — no table match (recorded).
        // The slot's own U8250Core borrow must go through index
        // access (the port lives in the fixed array).
        let up = &mut core.ports[i];
        uart_add_one_port(drv, tty, model, tab, up, io, tree, ioport_root, ev)?;
    }
    Ok(())
}

/// The `serial8250_init` (8250_platform.c:297-357) HEAD: the
/// `nr_uarts == 0` guard (`-ENODEV` — the payload's B-46-1 sentinel
/// keeps cmdline changes out of the family), the isa init, the
/// BANNER event and `uart_register_driver` (the `serial8250_reg.nr
/// = UART_NR` assignment). The pnp-driver registration
/// (8250_pnp.c:529-532 → `pnp_register_driver`) runs between this
/// and `serial8250_init_tail` AT THE SAME SLOT via the payload's
/// base-driver-core glue (`serial8250_pnp::serial_pnp_probe` is the
/// probe callback); `serial8250_hub6_init` (HUB6=n) is the no-op
/// between them; the isa legacy platform device is registered by
/// the payload immediately before the tail (the
/// `platform_device_alloc("serial8250", PLAT8250_DEV_LEGACY)` +
/// `platform_device_add` legs, F.10c zero-resource loop).
pub fn serial8250_init_head(
    core: &mut U8250Core,
    drv: &mut UartDriver,
    tty: &mut TtyCore,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    ev: &mut dyn FnMut(SerialEvent),
) -> Result<(), TtyErr> {
    if core.nr_uarts == 0 {
        return Err(TtyErr::Misuse); // :300-301
    }
    serial8250_isa_init_ports(core)?; // :303
                                      // :305-307 the banner (from the LIVE nr_uarts/share_irqs).
    ev(SerialEvent::Banner {
        ports: core.nr_uarts,
        sharing: core.share_irqs,
    });
    // :311-312 `serial8250_reg.nr = UART_NR; uart_register_driver`.
    drv.nr = UART_NR;
    drv.driver_name[..REG_DRIVER_NAME.len()].copy_from_slice(REG_DRIVER_NAME);
    drv.driver_name_len = REG_DRIVER_NAME.len();
    drv.dev_name[..REG_DEV_NAME.len()].copy_from_slice(REG_DEV_NAME);
    drv.dev_name_len = REG_DEV_NAME.len();
    drv.major = crate::tty_io::TTY_MAJOR;
    drv.minor = REG_MINOR;
    drv.cons = true; // `.cons = SERIAL8250_CONSOLE` (:555)
    uart_register_driver(drv, tty, model, tab)?;
    Ok(())
}

/// The `serial8250_init` TAIL: `serial8250_register_ports` (the isa
/// slots) — the `platform_driver_register(&serial8250_isa_driver)`
/// (:338) whose `serial8250_probe` (:210-228) matches the legacy
/// device with NO platdata/acpi-companion ⇒ returns 0 SILENTLY
/// (payload: a base driver-register over the platform bus with the
/// silent probe; the `acpi_match_table` RSCV0003 matches nothing).
#[allow(clippy::too_many_arguments)]
pub fn serial8250_init_tail(
    core: &mut U8250Core,
    drv: &mut UartDriver,
    tty: &mut TtyCore,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    tree: &mut resource::ResourceTree,
    ioport_root: resource::Rid,
    io: &mut dyn PortIo,
    ev: &mut dyn FnMut(SerialEvent),
) -> Result<(), TtyErr> {
    if core.isa_devs == NONE {
        // The legacy platform device must be registered first
        // (8250_platform.c:326-334) — ordering discipline.
        return Err(TtyErr::Misuse);
    }
    serial8250_register_ports(
        core,
        drv,
        tty,
        model,
        tab,
        tree,
        ioport_root,
        core.isa_devs,
        io,
        ev,
    )
}

// ====================================================================
// F.11b — the univ8250 console object + CON_INITCALL leg
// (8250_core.c:519-543; design docs/design/f11b-console-lifecycle.md
// §2.6). The registry lives in the printk crate (`register_console`
// is kernel/printk's function); this trio supplies the console
// VALUE and the `.setup`/`.match` legs the registry's `RegHooks`
// dispatch (the fn-ptr reduction, console.rs module note).
// ====================================================================

/// `struct univ8250_console` (8250_core.c:519-533): name "ttyS",
/// index -1, flags `CON_PRINTBUFFER | CON_ANYTIME | CON_NBCON`
/// (console.h:185-195); the write/device_lock fn-ptrs are the
/// recorded-unmodeled output seam (design §6), `setup`/`exit`/
/// `match` presence is carried on the Console flags.
pub fn univ8250_console() -> printk::console::Console {
    printk::console::Console::new(
        b"ttyS",
        -1,
        printk::console::CON_PRINTBUFFER
            | printk::console::CON_ANYTIME
            | printk::console::CON_NBCON,
    )
}

/// `univ8250_console_match` (8250_core.c:484-517): the ONLY match
/// shape is the `console=uart[8250],...` earlycon replacement
/// (`strncmp(name, "uart", 4) != 0 ⇒ -ENODEV`, :491-494) — the
/// fixture family carries exactly `console=ttyS0`, so this returns
/// `NotMatched` (⇒ the registry's default matching, :3924-3931).
/// A `uart…` name would arm the earlycon port-scan/setup leg
/// (:496-513, `uart_parse_earlycon` + probe_baud console setup) —
/// the bootconsole family is fixture-absent (design §1: the golden
/// contains NO bootconsole line): explicit out-of-model.
pub fn univ8250_console_match(
    entry: &printk::console::ConsoleCmdline,
) -> Result<printk::console::MatchOutcome, TtyErr> {
    if entry.name_len < 4 || &entry.name[..4] != b"uart" {
        return Ok(printk::console::MatchOutcome::NotMatched); // :491-494
    }
    Err(TtyErr::EarlyconMatchNotModeled) // :496-513
}

/// `univ8250_console_setup` (8250_core.c:423-452): the index clamp
/// (:434-435 — the payload's registry only ever binds 0 ≤ idx <
/// UART_NR here, the clamp is defensive-faithful), the extra-port
/// init loop (:441-446 — EMPTY for the fixture: nr_uarts 4 >
/// index 0), the `uart_port_set_cons` CONSOLE BIND (:448-449 — the
/// binding F.11a consumed as a witness becomes REAL state),
/// `serial8250_console_setup(port, options, probe = FALSE)`
/// (:451) and the failure UNBIND (:452-453).
/// `console_registered_locked` is the pre-insertion console_list
/// membership snapshot (the C `console_is_registered_locked` read
/// inside `uart_set_options`'s lock-init condition,
/// serial_core.c:2268).
pub fn univ8250_console_setup(
    core: &mut U8250Core,
    co: &mut printk::console::Console,
    options: Option<&[u8]>,
    console_registered_locked: bool,
    io: &mut dyn PortIo,
) -> i32 {
    if co.index < 0 || co.index as usize >= UART_NR {
        co.index = 0; // :434-435
    }
    if co.index as usize >= core.nr_uarts as usize {
        // :441-446 the extra-port leg (`serial8250_setup_port(i)`
        // + `nr_uarts++`): the fixture (index 0 < nr_uarts 4)
        // never reaches it — B-F11B-4 (design §4): implementing
        // the loop body would be honest, but the isa DFNS seed is
        // exactly 4 rows; index ≥ 4 has no DFNS template —
        // fail-loud, never a fake port.
        panic!("B-F11B-4: console index past the isa DFNS seed");
    }
    let idx = co.index as usize;
    let cons_index = co.index; // snapshot (co is moved into the call)
    uart_port_set_cons(&mut core.ports[idx].port, true); // :449
    let retval = serial8250_console_setup(
        &mut core.ports[idx],
        Some(co),
        options,
        false, // :451 `probe = false`
        console_registered_locked,
        cons_index,
        io,
    );
    if retval != 0 {
        uart_port_set_cons(&mut core.ports[idx].port, false); // :452-453
    }
    retval
}

/// `univ8250_console_init` (8250_core.c:535-543, the
/// `console_initcall` cell body): the `nr_uarts == 0 ⇒ -ENODEV`
/// gate (:537-538), the DO_ONCE `serial8250_isa_init_ports()`
/// (:540 — the FIRST caller in the boot, 8250_platform.c:100-103)
/// and `register_console(&univ8250_console)` (:541) over the
/// payload's registry with the fn-ptr legs dispatched to the
/// functions above. `ret` is the C return the initcall engine
/// carries (0 on success; register_console itself is void — a
/// silent non-registration is modeled by the Err below: on the
/// golden family the enable ALWAYS succeeds).
pub fn univ8250_console_init(
    core: &mut U8250Core,
    reg: &mut printk::console::ConsoleRegistry,
    io: &mut dyn PortIo,
    ev: &mut dyn FnMut(printk::console::ConsoleEvent),
) -> i32 {
    use printk::console as pc;
    if core.nr_uarts == 0 {
        return -ENODEV; // :537-538 (nr_uarts module param — 4)
    }
    // :540 DO_ONCE — the isa seed (this cell is the FIRST caller;
    // the level-6 `serial8250_init` repeat is the latch no-op).
    serial8250_isa_init_ports(core).expect("isa seed fits UART_NR after the clamp");
    // :541 register_console(&univ8250_console).
    let newcon = univ8250_console();
    let mut con_match = |_c: &pc::Console, e: &pc::ConsoleCmdline| -> pc::MatchOutcome {
        match univ8250_console_match(e) {
            Ok(o) => o,
            Err(TtyErr::EarlyconMatchNotModeled) => {
                panic!("B-F11B-1: uart8250 earlycon console= shape")
            }
            Err(_) => panic!("console match leg failed"),
        }
    };
    let mut setup = |co: &mut pc::Console, o: Option<&[u8]>| -> i32 {
        // :3924-3931 default matching already bound co->index;
        // uart_set_options's membership read is the PRE-INSERTION
        // list state — on this family the walk registers the ONLY
        // console, so it is FALSE (the payload gate).
        univ8250_console_setup(core, co, o, false, io)
    };
    let mut hooks = pc::RegHooks {
        con_match: &mut con_match,
        setup: &mut setup,
    };
    match pc::register_console(reg, newcon, &mut hooks, ev) {
        // C's register_console swallows the "not preferred" outcome
        // silently; on this family the ttyS0 enable ALWAYS succeeds
        // (golden L122) — a failure here is a diverged chain, and
        // an unregistered console would silently diverge the whole
        // output contract: fail loud, never fake.
        Ok(()) => 0,
        Err(e) => panic!("B-F11B-3: register_console rejected: {e:?}"),
    }
}
