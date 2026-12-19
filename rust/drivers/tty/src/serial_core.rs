//! drivers/tty/serial/serial_core.c (+ serial_port.c/serial_ctrl.c
//! registration entry) subset. Pinned v7.3.9.
//!
//! The uart core state machine behind `serial8250_init`'s level-6
//! window: `uart_register_driver` (serial_core.c:2792-2853), the
//! `uart_add_one_port` (serial_port.c:141) → `serial_ctrl_register_port`
//! (serial_ctrl.c:39) → `serial_core_register_port` (:3331-3369) →
//! `serial_core_add_one_port` (:3122-3206) registration chain,
//! `uart_configure_port` (:2571-2650), `uart_get_ioinfos`
//! (:2535-2547) and `uart_report_port` (:2549-2569).
//!
//! Deviations (design docs/design/f11-serial-8250.md §4/§6, each
//! recorded where it runs):
//! - the `port->ops` vtable: this crate carries exactly ONE port
//!   type (univ8250), so the core calls the `serial8250_port`
//!   functions directly — the call graph (configure_port →
//!   config_port → request_std_resource → autoconfig) is preserved,
//!   a function-pointer table would be the artificial inversion
//!   AGENTS prohibits;
//! - the serial_base bus OBJECTS (ctrl/port devices,
//!   serial_core_register_port's `serial_core_ctrl_find/
//!   ctrl_device_add/port_device_add`, :3344-3357) are state flags
//!   (`ctrl_dev`/`port_dev`), not sysfs devices;
//! - locking (guard(mutex)/uart_port_lock/console_lock) is boot-era
//!   single-threaded here: ordering is preserved, the primitives are
//!   the recorded unmodeled legs;
//! - `serial_base_match_and_update_preferred_console` (:3360) is
//!   silent modelled state (the console registry state enters via
//!   `console_registered`/`cons_line` from the early registration).

use base::model::{DeviceModel, Did, NONE};
use kobject::KobjectTable;

use crate::serial8250_core::Uart8250Port;
use crate::serial8250_port;
use crate::tty_io::{self, TtyCore};
use crate::TtyErr;

/// `UART_NR` (drivers/tty/serial/8250/8250.h:97) — the
/// `serial8250_reg.nr` state array size (`drv->nr`).
pub const UART_NR: usize = 32;

// ---- enum uart_port_types (include/uapi/linux/serial.h:51-64) -----
pub const PORT_UNKNOWN: u32 = 0;
#[allow(dead_code)] // uart_config index (the C designated table)
pub const PORT_8250: u32 = 1;
#[allow(dead_code)]
pub const PORT_16450: u32 = 2;
#[allow(dead_code)]
pub const PORT_16550: u32 = 3;
pub const PORT_16550A: u32 = 4;
#[allow(dead_code)] // the IIR 0x80 branch
pub const PORT_RSA: u32 = 13;

// ---- enum uart_iotype (include/linux/serial_core.h:431-439) -------
pub const UPIO_PORT: u32 = 0; // SERIAL_IO_PORT (uapi serial.h:67)
#[allow(dead_code)] // uart_get_ioinfos HUB6 leg (HUB6=n)
pub const UPIO_HUB6: u32 = 1;
#[allow(dead_code)] // uart_iotype_mmio members
pub const UPIO_MEM: u32 = 2;
#[allow(dead_code)]
pub const UPIO_MEM32: u32 = 3;
#[allow(dead_code)]
pub const UPIO_MEM32BE: u32 = 6;
#[allow(dead_code)]
pub const UPIO_MEM16: u32 = 7;

/// `uart_iotype_io()` (serial_core.c): PORT/HUB6.
pub fn uart_iotype_io(iotype: u32) -> bool {
    iotype == UPIO_PORT || iotype == UPIO_HUB6
}
/// `uart_iotype_mmio()` (serial_core.c:1998-2010, MMIO members).
pub fn uart_iotype_mmio(iotype: u32) -> bool {
    matches!(iotype, UPIO_MEM | UPIO_MEM32 | UPIO_MEM32BE | UPIO_MEM16)
}

// ---- upf_t flags (include/linux/serial_core.h:515-550) ------------
pub const UPF_FOURPORT: u64 = 1 << 1; // ASYNC_FOURPORT
pub const UPF_SKIP_TEST: u64 = 1 << 6; // :525
pub const UPF_AUTO_IRQ: u64 = 1 << 7; // :526
#[allow(dead_code)] // the BUGGY_UART existence-test bypass
pub const UPF_BUGGY_UART: u64 = 1 << 14; // :530
#[allow(dead_code)] // the uart_report_port multiplier leg
pub const UPF_MAGIC_MULTIPLIER: u64 = 1 << 16; // :531
pub const UPF_FIXED_PORT: u64 = 1 << 26; // :548 (serial_pnp_probe CIR)
pub const UPF_SHARE_IRQ: u64 = 1 << 24; // :542
pub const UPF_FIXED_TYPE: u64 = 1 << 27; // :546
pub const UPF_BOOT_AUTOCONF: u64 = 1 << 28; // :547
pub const UPF_DEAD: u64 = 1 << 30; // :549
#[allow(dead_code)] // the UPF_IOREMAP mmio leg (absent fixture)
pub const UPF_IOREMAP: u64 = 1 << 31; // :550

/// `UART_CONFIG_TYPE`/`UART_CONFIG_IRQ` (serial_core.h:410-411).
pub const UART_CONFIG_TYPE: u32 = 1 << 0;
pub const UART_CONFIG_IRQ: u32 = 1 << 1;

/// `enum uart_pm_state` (serial_core.h:826-830).
pub const UART_PM_STATE_ON: u32 = 0;
pub const UART_PM_STATE_OFF: u32 = 3;
pub const UART_PM_STATE_UNDEFINED: u32 = 4;

// ---- TIOCM_* (include/uapi/asm-generic/termios.h:33-45) -----------
pub const TIOCM_LE: u32 = 0x001;
pub const TIOCM_DTR: u32 = 0x002;
pub const TIOCM_RTS: u32 = 0x004;
#[allow(dead_code)] // serial8250_TIOCM_to_MCR inputs
pub const TIOCM_OUT1: u32 = 0x2000;
#[allow(dead_code)]
pub const TIOCM_OUT2: u32 = 0x4000;
#[allow(dead_code)]
pub const TIOCM_LOOP: u32 = 0x8000;

/// `struct uart_state` (serial_core.h:836-843).
#[derive(Clone, Copy)]
pub struct UartState {
    /// `state->uart_port` — the linked port's line (u32::MAX =
    /// NULL); `serial_core_add_one_port` :3156.
    pub line: u32,
    /// `atomic_set(&state->refcount, 1)` (:3153).
    pub refcount: u32,
    /// `state->pm_state` (:3167 init, `uart_change_pm` :2327-2337).
    pub pm_state: u32,
    /// `tty_port_link_device(port, drv->tty_driver, line)` (:3182):
    /// the tty_port↔tty_driver link (a `struct tty_port` field here;
    /// the cdev era arrives with F.8).
    pub tty_linked: bool,
    /// `port->console = uart_console(uport)` (:3186).
    pub console: bool,
}

impl UartState {
    const fn blank() -> Self {
        UartState {
            line: u32::MAX,
            refcount: 0,
            pm_state: UART_PM_STATE_UNDEFINED,
            tty_linked: false,
            console: false,
        }
    }
}

/// `struct uart_driver` — the fields the era reads (the
/// `serial8250_reg` instance is composed by `serial8250_core`).
pub struct UartDriver {
    pub driver_name: [u8; 16],
    pub driver_name_len: usize,
    pub dev_name: [u8; 8],
    pub dev_name_len: usize,
    /// `drv->major` = TTY_MAJOR, `drv->minor` = 64 (serial8250_reg,
    /// 8250_core.c:550-557).
    pub major: u32,
    pub minor: u32,
    /// `drv->nr` = UART_NR (`serial8250_reg.nr` :312).
    pub nr: usize,
    pub registered: bool,
    /// The `tty_alloc_driver` slot in the tty core.
    pub tty_idx: usize,
    /// `drv->cons` — the univ8250_console (its F.2-era registration
    /// is the state input; `uart_port_set_cons` copies presence to
    /// the ports).
    pub cons: bool,
    /// `console->index` — 0 for `console=ttyS0` (`uart_console`).
    pub cons_line: u32,
    /// `console_is_registered(port->cons)` — read from the early
    /// `printk: console [ttyS0] enabled` site's state (design §4).
    pub console_registered: bool,
    pub state: [UartState; UART_NR],
}

impl Default for UartDriver {
    fn default() -> Self {
        Self::new()
    }
}

impl UartDriver {
    pub const fn new() -> Self {
        UartDriver {
            driver_name: [0; 16],
            driver_name_len: 0,
            dev_name: [0; 8],
            dev_name_len: 0,
            major: 0,
            minor: 0,
            nr: 0,
            registered: false,
            tty_idx: usize::MAX,
            cons: false,
            cons_line: 0,
            console_registered: false,
            state: [UartState::blank(); UART_NR],
        }
    }
    /// `uart_console(port)` (serial_core.c): `port->cons &&
    /// port->line == port->cons->index`.
    pub fn uart_console(&self, port: &UartPort) -> bool {
        port.cons && port.line == self.cons_line
    }
    /// `uart_console_registered()` (serial_core.c): `cons &&
    /// console_is_registered(cons) && uart_console(port)`.
    pub fn uart_console_registered(&self, port: &UartPort) -> bool {
        port.cons && self.console_registered && self.uart_console(port)
    }
}

/// `struct uart_port` — the core-level fields (the 8250 container
/// `Uart8250Port` adds the driver-local ones).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct UartPort {
    pub line: u32,
    pub port_id: u32,
    pub iobase: u64,
    #[allow(dead_code)] // the MMIO legs (fixture is UPIO_PORT)
    pub mapbase: u64,
    #[allow(dead_code)]
    pub mapsize: u64,
    pub iotype: u32,
    pub regshift: u32,
    pub uartclk: u32,
    /// `port->custom_divisor` (serial_core.h:580) — the
    /// UPF_SPD_CUST legacy divisor (0 on this family; read only by
    /// `uart_get_divisor`'s cust leg).
    pub custom_divisor: u32,
    pub irq: u32,
    pub irqflags: u32,
    pub flags: u64,
    /// `port->type` (the autoconfig outcome).
    pub ty: u32,
    pub fifosize: u32,
    /// `uport->name` = `kasprintf("%s%u", drv->dev_name,
    /// name_base + line)` (:3137-3138) — "ttyS0".
    pub name: [u8; 16],
    pub name_len: u8,
    /// `uport->minor` = `tty_driver->minor_start + line` (:3170).
    pub minor: u32,
    /// `port->dev` — the physical device (the pnp 00:03 Did or the
    /// serial8250 legacy platform Did); NONE = NULL.
    pub dev: Did,
    /// `port->mctrl` — TIOCM_* shadow (`uart_configure_port`
    /// `port->mctrl &= TIOCM_DTR` :2628).
    pub mctrl: u32,
    /// `uart_port_set_cons(uport, drv->cons)` (:3168).
    pub cons: bool,
    /// `port->cons_flow` (serial_core.h:575).
    pub cons_flow: bool,
    /// `port->read_status_mask` (serial_core.h; set by
    /// `serial8250_set_errors_and_ignores`, 8250_port.c:2681-2704).
    pub read_status_mask: u8,
    /// `port->ignore_status_mask` (same setter).
    pub ignore_status_mask: u8,
    /// `port->frame_time` — frame timing in ns
    /// (`uart_update_timeout`, serial_core.c:448-456).
    pub frame_time: u32,
    /// `port->status` (`upstat_t`; the `UPSTAT_CTS_ENABLE` leg of
    /// `uart_set_options` :2300-2304).
    pub status: u32,
    /// `port->console_reinit` (serial_core.h:595) — FALSE for the
    /// isa/pnp family (only console_reinit drivers set it).
    pub console_reinit: bool,
    /// POD model of the `uart_port_spin_lock_init`/
    /// `spin_lock_init` state (lock semantics recorded unmodeled).
    pub lock_inited: bool,
    /// The serial_base ctrl/port DEVICE state flags (deviation: the
    /// sysfs objects themselves are recorded unmodeled, §6).
    pub ctrl_dev: bool,
    pub port_dev: bool,
    /// `tty_port_register_device_attr_serdev`'s device (:3194).
    pub tty_dev: Did,
    /// The live `request_region` slot (the std resource).
    pub region: resource::Rid,
    pub region_start: u64,
    pub region_size: u64,
}

impl UartPort {
    pub const fn blank() -> Self {
        UartPort {
            line: 0,
            port_id: 0,
            iobase: 0,
            mapbase: 0,
            mapsize: 0,
            iotype: UPIO_PORT,
            regshift: 0,
            uartclk: 0,
            custom_divisor: 0,
            irq: 0,
            irqflags: 0,
            flags: 0,
            ty: PORT_UNKNOWN,
            fifosize: 0,
            name: [0; 16],
            name_len: 0,
            minor: 0,
            dev: NONE,
            mctrl: 0,
            cons: false,
            cons_flow: false,
            read_status_mask: 0,
            ignore_status_mask: 0,
            frame_time: 0,
            status: 0,
            console_reinit: false,
            lock_inited: false,
            ctrl_dev: false,
            port_dev: false,
            tty_dev: NONE,
            region: resource::NIL,
            region_start: 0,
            region_size: 0,
        }
    }
    pub fn name_str(&self) -> &[u8] {
        &self.name[..self.name_len as usize]
    }
}

/// The golden-pair events (rendered byte-exactly by the payload at
/// the level-6 slot; the crate NEVER renders console text).
#[derive(Clone, Copy)]
pub enum SerialEvent {
    /// `pr_info("Serial: 8250/16550 driver, %d ports, IRQ sharing
    /// %s\n")` (8250_platform.c:306-307).
    Banner { ports: u32, sharing: bool },
    /// `uart_report_port`'s `pr_info("%s%s%s%s (irq = %u, base_baud
    /// = %u) is a %s\n")` (serial_core.c:2558-2562). The payload
    /// composes the `": "` and `" I/O:0x%lx"` spacers from
    /// `dev_name`/`iobase` exactly as uart_report_port does.
    Report {
        /// `port->dev ? dev_name(port->dev) : ""` — "00:03".
        dev_name: [u8; 16],
        dlen: u8,
        /// `port->name` — "ttyS0".
        name: [u8; 16],
        nlen: u8,
        /// The `uart_get_ioinfos` source (UPIO_PORT: `" I/O:0x%lx"`).
        iotype: u32,
        iobase: u64,
        irq: u32,
        base_baud: u32,
        /// `uart_type()` = `uart_config[type].name` — "16550A".
        ty_name: [u8; 16],
        tlen: u8,
    },
}

fn copy_name(dst: &mut [u8; 16], src: &[u8]) -> u8 {
    let l = src.len().min(16);
    dst[..l].copy_from_slice(&src[..l]);
    l as u8
}

/// `uart_register_driver` (serial_core.c:2792-2853): the state
/// array (fixed `UART_NR`), `tty_alloc_driver(drv->nr,
/// REAL_RAW|DYNAMIC_DEV)` (:2805-2807), the tty_driver field
/// assignments (:2811-2821, `tty_driver_fill`), the per-state
/// `tty_port_init` (blank states: the fixed arrays are born zeroed)
/// and `tty_register_driver` (silent with DYNAMIC_DEV).
pub fn uart_register_driver(
    drv: &mut UartDriver,
    tty: &mut TtyCore,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
) -> Result<(), TtyErr> {
    if drv.registered {
        // `BUG_ON(drv->state)` (:2798) — model misuse guard.
        return Err(TtyErr::Misuse);
    }
    let idx = tty_io::tty_alloc_driver(
        tty,
        drv.nr as u32,
        tty_io::TTY_DRIVER_REAL_RAW | tty_io::TTY_DRIVER_DYNAMIC_DEV,
    )?;
    drv.tty_idx = idx;
    tty_io::tty_driver_fill(
        tty,
        idx,
        &drv.driver_name[..drv.driver_name_len],
        &drv.dev_name[..drv.dev_name_len],
        drv.major,
        drv.minor,
    )?;
    // `normal->driver_state = drv` — the fixed arrays model the
    // link (state lookup is by index); tty_set_operations(uart_ops)
    // and `port->ops = &uart_port_ops` are the open-path fn tables
    // (recorded unmodeled, F.8/F.11b).
    tty_io::tty_register_driver(tty, model, tab, idx)?;
    drv.registered = true;
    Ok(())
}

/// `uart_get_ioinfos`-style I/O description availability: the
/// Report event carries `iotype`/`iobase`; the payload renders
/// `" I/O:0x%lx"` (the UPIO_PORT leg, :2542-2543). MMIO/HUB6 shapes
/// are the recorded fixture-absent legs.
pub fn uart_report_port(
    drv: &UartDriver,
    up: &Uart8250Port,
    model: &DeviceModel,
    tab: &KobjectTable,
) -> SerialEvent {
    let port = &up.port;
    // `dev_name(port->dev)` — the base model's name is the kobject
    // name (devcore's `init.name` ⇒ `kobject_set_name`).
    let dev_name = if port.dev != NONE {
        tab.name(model.dev_kobj(port.dev))
    } else {
        &[][..]
    };
    let mut dn = [0u8; 16];
    let dlen = copy_name(&mut dn, dev_name);
    let mut name = [0u8; 16];
    let nlen = copy_name(&mut name, port.name_str());
    let ty_name = crate::serial8250_core::uart_type_name(port.ty);
    let mut tn = [0u8; 16];
    let tlen = copy_name(&mut tn, ty_name);
    let _ = drv; // (the C signature carries drv; no field read)
    SerialEvent::Report {
        dev_name: dn,
        dlen,
        name,
        nlen,
        iotype: port.iotype,
        iobase: port.iobase,
        irq: port.irq,
        base_baud: port.uartclk / 16,
        ty_name: tn,
        tlen,
    }
}

/// `uart_change_pm` (serial_core.c:2327-2337): transition only when
/// the state changes; `ops->pm` = `serial8250_pm` (:2899-2908) →
/// `serial8250_do_pm` → `serial8250_set_sleep`
/// (8250_port.c:1993-2016) — the 16550A `uart_config` carries NO
/// `UART_CAP_SLEEP`, so the register legs are never entered; the
/// `pm_state` transition is the state change.
fn uart_change_pm(
    drv: &mut UartDriver,
    line: usize,
    up: &Uart8250Port,
    pm_state: u32,
) -> Result<(), TtyErr> {
    let st = &mut drv.state[line];
    if st.pm_state != pm_state {
        serial8250_port::serial8250_pm(up, pm_state)?;
        st.pm_state = pm_state;
    }
    Ok(())
}

/// `serial_core_register_port` (serial_core.c:3331-3369) — the body
/// behind `uart_add_one_port` (serial_port.c:141-144) →
/// `serial_ctrl_register_port` (serial_ctrl.c:39-42, the runtime-PM
/// legs recorded absent): the UPF_DEAD tag (:3342), the ctrl/port
/// device presence (:3344-3357, state-flag deviation), the silent
/// `serial_base_match_and_update_preferred_console` (:3360) and
/// `serial_core_add_one_port`.
#[allow(clippy::too_many_arguments)] // (the C `struct` pointers are
                                     // distinct fixed objects here)
pub fn uart_add_one_port(
    drv: &mut UartDriver,
    tty: &mut TtyCore,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    up: &mut Uart8250Port,
    io: &mut dyn crate::serial8250_port::PortIo,
    tree: &mut resource::ResourceTree,
    ioport_root: resource::Rid,
    ev: &mut dyn FnMut(SerialEvent),
) -> Result<(), TtyErr> {
    let line = up.port.line as usize;
    if line >= drv.nr {
        // `if (uport->line >= drv->nr) return -EINVAL` (:3127-3128).
        return Err(TtyErr::Misuse);
    }
    // :3342 — the dead tag until add_one_port completes.
    up.port.flags |= UPF_DEAD;
    // :3344-3357 — ctrl find/add + port device add (state flags;
    // a repeat registration on the same physical device would find
    // the EXISTING ctrl — the fixed model has one ctrl per driver,
    // recorded): the presence bits.
    up.port.ctrl_dev = true;
    up.port.port_dev = true;
    // :3360 serial_base_match_and_update_preferred_console: silent.
    serial_core_add_one_port(drv, tty, model, tab, up, io, tree, ioport_root, ev)?;
    Ok(())
}

/// `serial_core_add_one_port` (serial_core.c:3122-3206).
#[allow(clippy::too_many_arguments)]
fn serial_core_add_one_port(
    drv: &mut UartDriver,
    tty: &mut TtyCore,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    up: &mut Uart8250Port,
    io: &mut dyn crate::serial8250_port::PortIo,
    tree: &mut resource::ResourceTree,
    ioport_root: resource::Rid,
    ev: &mut dyn FnMut(SerialEvent),
) -> Result<(), TtyErr> {
    let line = up.port.line as usize;
    // :3131 `guard(mutex)` + `if (state->uart_port) return -EINVAL`.
    if drv.state[line].line != u32::MAX {
        return Err(TtyErr::Misuse);
    }
    // :3137-3138 the `"%s%u"` name (name_base 0 + line).
    let mut nb = [0u8; 24];
    let nlen = {
        let d = &mut tty.drv[drv.tty_idx];
        // name_base is 0 for this family (tty_driver.name_base only
        // shifts with legacy alias minors; `tty_alloc_driver` gives 0).
        compose_line_name(d.name_str(), line as u32, &mut nb)
    };
    if nlen > up.port.name.len() {
        return Err(TtyErr::OutOfSpace);
    }
    up.port.name[..nlen].copy_from_slice(&nb[..nlen]);
    up.port.name_len = nlen as u8;
    // :3153-3158 the state↔port link.
    drv.state[line].refcount = 1;
    drv.state[line].line = line as u32;
    // :3163 `if (!uart_console_registered(uport)) spin_lock_init` —
    // the boot console already initialised its lock (state read).
    // :3165-3170.
    drv.state[line].pm_state = UART_PM_STATE_UNDEFINED;
    up.port.cons = drv.cons;
    up.port.minor = tty.drv[drv.tty_idx].minor_start + line as u32;
    // :3172-3174 `of_console_check` — OF not set (compiled out).
    // :3182 tty_port_link_device.
    drv.state[line].tty_linked = true;
    uart_configure_port(drv, up, model, &*tab, io, tree, ioport_root, ev)?;
    // :3186.
    let consoled = drv.uart_console(&up.port);
    drv.state[line].console = consoled;
    // :3188-3191 `uport->attr_group` (sysfs attr — recorded absent).
    // :3196 — UPF_DEAD cleared by the successful registration.
    // :3194-3205 `tty_port_register_device_attr_serdev(port,
    // drv->tty_driver, line, uport->dev, ...)`: the "ttyS0" class
    // device under the tty class, parented to the port's PHYSICAL
    // device (the failure leg would set UPF_DEAD + dev_err — a
    // capacity condition here).
    let parent = if up.port.dev != NONE {
        up.port.dev
    } else {
        NONE
    };
    let did = tty_io::tty_register_device(tty, model, tab, drv.tty_idx, line as u32, parent)?;
    up.port.tty_dev = did;
    up.port.flags &= !UPF_DEAD;
    Ok(())
}

/// The `"%s%u"` composition (`tty_register_device` names the DEVICE
/// the same way; `kasprintf` for `uport->name`).
pub fn compose_line_name(prefix: &[u8], line: u32, buf: &mut [u8; 24]) -> usize {
    buf[..prefix.len()].copy_from_slice(prefix);
    let mut p = prefix.len();
    let mut digits = [0u8; 10];
    let mut dn = 0usize;
    let mut v = line;
    loop {
        digits[dn] = b'0' + (v % 10) as u8;
        dn += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    while dn > 0 {
        dn -= 1;
        buf[p] = digits[dn];
        p += 1;
    }
    p
}

/// `uart_configure_port` (serial_core.c:2571-2650). The console
/// registration state (`console_is_registered(port->cons)`) is read
/// from `drv.console_registered` — the state produced at the early
/// `printk: console [ttyS0] enabled` site (design §4; F.11b
/// re-earns that line from this registry).
#[allow(clippy::too_many_arguments)] // (the C `struct` pointers are
                                     // distinct fixed objects here)
fn uart_configure_port(
    drv: &mut UartDriver,
    up: &mut Uart8250Port,
    model: &DeviceModel,
    tab: &KobjectTable,
    io: &mut dyn crate::serial8250_port::PortIo,
    tree: &mut resource::ResourceTree,
    ioport_root: resource::Rid,
    ev: &mut dyn FnMut(SerialEvent),
) -> Result<(), TtyErr> {
    let line = up.port.line as usize;
    // :2576-2579 — no iobase/mapbase/membase on an io/mmio port:
    // return without configuring (the isa era always has iobase).
    if (uart_iotype_mmio(up.port.iotype) || uart_iotype_io(up.port.iotype))
        && up.port.iobase == 0
        && up.port.mapbase == 0
    {
        return Ok(());
    }
    // :2586-2589 flags.
    let mut cflags: u32 = 0;
    if up.port.flags & UPF_AUTO_IRQ != 0 {
        cflags |= UART_CONFIG_IRQ;
    }
    // :2590-2600 UPF_BOOT_AUTOCONF && !UPF_FIXED_TYPE ⇒ type =
    // PORT_UNKNOWN + UART_CONFIG_TYPE; console_lock around
    // config_port (boot-era single writer: no-ops, recorded).
    if up.port.flags & UPF_BOOT_AUTOCONF != 0 {
        if up.port.flags & UPF_FIXED_TYPE == 0 {
            up.port.ty = PORT_UNKNOWN;
            cflags |= UART_CONFIG_TYPE;
        }
        // ≙ `port->ops->config_port(port, flags)` (the univ8250
        // chain — deviation note in the module header).
        serial8250_port::serial8250_config_port(up, cflags, io, tree, ioport_root)?;
    }
    // :2602 — the report/power block gates on the LIVE type.
    if up.port.ty != PORT_UNKNOWN {
        ev(uart_report_port(drv, up, model, tab));
        // :2610 console_lock (no-op).
        // :2612 `uart_change_pm(state, UART_PM_STATE_ON)`.
        uart_change_pm(drv, line, up, UART_PM_STATE_ON)?;
        // :2620-2631 the mctrl block: mask = TIOCM_DTR
        // (uart_console_hwflow_active false: the cons_flow bit);
        // `port->mctrl &= mask`; rs485 not enabled ⇒ set_mctrl.
        let _mask = TIOCM_DTR;
        up.port.mctrl &= TIOCM_DTR;
        serial8250_port::serial8250_set_mctrl(up, up.port.mctrl, io)?;
        // :2633 `uart_rs485_config` — rs485 not enabled (the
        // SER_RS485_ENABLED check above skips the write leg).
        // :2640-2643 `port->cons && !console_is_registered` ⇒
        // `register_console` — the golden L122 proves the console
        // registered early; a re-registration print would diverge:
        // design §5 sentinel.
        if up.port.cons && !drv.console_registered {
            return Err(TtyErr::ConsoleNotRegistered);
        }
        // :2647 — non-console ports power off; the console stays up.
        if !drv.uart_console(&up.port) {
            uart_change_pm(drv, line, up, UART_PM_STATE_OFF)?;
        }
    }
    Ok(())
}

// ====================================================================
// F.11b — the console-setup termios machinery
// (design docs/design/f11b-console-lifecycle.md §2.6).
// ====================================================================

// ---- termios cflag values (uapi/asm-generic/termbits.h:95-108,
// ---- termbits-common.h:9-13,49-53) ---------------------------------
pub const CBAUD: u32 = 0x0000100f; // termbits.h:95
#[allow(dead_code)] // the CS5 case of tty_get_char_size
pub const CS5: u32 = 0x00000000; // :97
#[allow(dead_code)] // the CS6 case of tty_get_char_size
pub const CS6: u32 = 0x00000010; // :98
pub const CS7: u32 = 0x00000020; // :99
pub const CS8: u32 = 0x00000030; // :100
pub const CSIZE: u32 = 0x00000030; // :96
pub const CSTOPB: u32 = 0x00000040; // :101
pub const CREAD: u32 = 0x00000080; // :102
pub const PARENB: u32 = 0x00000100; // :103
pub const PARODD: u32 = 0x00000200; // :104
pub const HUPCL: u32 = 0x00000400; // :105
pub const CLOCAL: u32 = 0x00000800; // :106
pub const CBAUDEX: u32 = 0x00001000; // :107
pub const BOTHER: u32 = 0x00001000; // :108
#[allow(dead_code)] // the ADDRB leg of tty_get_frame_size (never set)
pub const ADDRB: u32 = 0x20000000; // termbits-common.h:49
pub const CMSPAR: u32 = 0x40000000; // :50
pub const CRTSCTS: u32 = 0x80000000; // :51
const IBSHIFT: u32 = 16; // :53
pub const IGNBRK: u32 = 0x001; // :9
pub const BRKINT: u32 = 0x002; // :10
pub const IGNPAR: u32 = 0x004; // :11
pub const PARMRK: u32 = 0x008; // :12
pub const INPCK: u32 = 0x010; // :13

// ---- UPF_SPD_* (include/linux/serial_core.h:520-528; ASYNC_SPD_*
// ---- uapi/linux/serial.h) — the uart_get_baud_rate kludge table,
// ---- the uart_get_divisor cust leg. Fixture ports carry NONE
// (isa/pnp flags 0x100000C0/0x10000080/0x0|AUTOCONF). -------------
const UPF_SPD_HI: u64 = 4; // serial_core.h:520
const UPF_SPD_VHI: u64 = 5; // :521
const UPF_SPD_CUST: u64 = 0x0030; // :522
const UPF_SPD_WARP: u64 = 0x1010; // :523
const UPF_SPD_MASK: u64 = 0x1030; // :524
const UPF_SPD_SHI: u64 = 12; // :528

/// `UPSTAT_CTS_ENABLE` (serial_core.h:567).
pub const UPSTAT_CTS_ENABLE: u32 = 1 << 0;

/// `-ENODEV` (errno.h) — the console-setup reject legs.
pub const ENODEV: i32 = 19;

/// `struct ktermios` — the fields the setup-era call graph
/// reads/writes (c_oflag/c_lflag/cc[] untouched here).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct Ktermios {
    pub c_iflag: u32,
    pub c_cflag: u32,
    pub c_ispeed: u32,
    pub c_ospeed: u32,
}

/// `baud_table[]` (drivers/tty/tty_baudrate.c:20-30, the non-sparc
/// branch :26-29).
const BAUD_TABLE: [u32; 31] = [
    0, 50, 75, 110, 134, 150, 200, 300, 600, 1200, 1800, 2400, 4800, 9600, 19200, 38400, 57600,
    115200, 230400, 460800, 500000, 576000, 921600, 1000000, 1152000, 1500000, 2000000, 2500000,
    3000000, 3500000, 4000000,
];

/// `baud_bits[]` (tty_baudrate.c:32-42; the B-code values from
/// termbits.h:109-124/termbits-common.h:31-46).
const BAUD_BITS: [u32; 31] = [
    0x0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 0x1001, 0x1002, 0x1003, 0x1004, 0x1005,
    0x1006, 0x1007, 0x1008, 0x1009, 0x100a, 0x100b, 0x100c, 0x100d, 0x100e, 0x100f,
];

/// `tty_termios_baud_rate` (tty_baudrate.c:58-73).
pub fn tty_termios_baud_rate(ts: &Ktermios) -> u32 {
    let mut cbaud = ts.c_cflag & CBAUD;
    if cbaud == BOTHER {
        return ts.c_ospeed; // :65-66
    }
    if cbaud & CBAUDEX != 0 {
        cbaud &= !CBAUDEX;
        cbaud += 15; // :68-71
    }
    if (cbaud as usize) < BAUD_TABLE.len() {
        BAUD_TABLE[cbaud as usize]
    } else {
        0 // :72 `cbaud >= n_baud_table ? 0`
    }
}

/// `tty_termios_encode_baud_rate` (tty_baudrate.c:129-197) — the
/// full double-sided window walk, pinned by the host cell for the
/// (9600, 9600) input ⇒ `c_cflag |= B9600` with the IBSHIFT leg
/// SKIPPED (`ofound == i && !ibinput`, :180-182).
pub fn tty_termios_encode_baud_rate(ts: &mut Ktermios, ibaud: u32, obaud: u32) {
    let mut ibaud = ibaud; // obaud is never reassigned
    let mut i: usize = 0;
    let mut ifound: i32 = -1;
    let mut ofound: i32 = -1;
    let mut iclose = ibaud / 50;
    let mut oclose = obaud / 50;
    let mut ibinput = 0;

    if obaud == 0 {
        ibaud = 0; // :137-138 CD dropped
    }
    ts.c_ispeed = ibaud;
    ts.c_ospeed = obaud; // :140-141

    if ((ts.c_cflag >> IBSHIFT) & CBAUD) != 0 {
        ibinput = 1; // :143-144
    }
    if (ts.c_cflag & CBAUD) == BOTHER {
        oclose = 0; // :151-155
        if ibinput == 0 {
            iclose = 0;
        }
    }
    if ((ts.c_cflag >> IBSHIFT) & CBAUD) == BOTHER {
        iclose = 0; // :156-157
    }

    ts.c_cflag &= !CBAUD; // :159-160
    ts.c_cflag &= !(CBAUD << IBSHIFT);

    loop {
        // :169-187 (the C `do {} while (++i < n_baud_table)`).
        let b = BAUD_TABLE[i] as i64;
        if obaud as i64 - oclose as i64 <= b && obaud as i64 + oclose as i64 >= b {
            ts.c_cflag |= BAUD_BITS[i];
            ofound = i as i32;
        }
        if ibaud as i64 - iclose as i64 <= b && ibaud as i64 + iclose as i64 >= b {
            if ofound == i as i32 && ibinput == 0 {
                ifound = i as i32; // :180-181 no IBAUD bits
            } else {
                ifound = i as i32;
                ts.c_cflag |= BAUD_BITS[i] << IBSHIFT; // :184
            }
        }
        i += 1;
        if i >= BAUD_TABLE.len() {
            break;
        }
    }

    if ofound == -1 {
        ts.c_cflag |= BOTHER; // :190-191
    }
    if ifound == -1 && (ibaud != obaud || ibinput != 0) {
        ts.c_cflag |= BOTHER << IBSHIFT; // :195-196
    }
}

/// `tty_get_char_size` (drivers/tty/tty_ioctl.c:268-281).
pub fn tty_get_char_size(cflag: u32) -> u8 {
    match cflag & CSIZE {
        CS5 => 5, // :271-272
        CS6 => 6, // :273-274
        CS7 => 7, // :275-277
        _ => 8,   // :277-279 CS8 + default
    }
}

/// `tty_get_frame_size` (tty_ioctl.c:294-307) — `ADDRB` (never set
/// here) is the modelled-absent third term.
pub fn tty_get_frame_size(cflag: u32) -> u8 {
    let mut bits = 2 + tty_get_char_size(cflag); // :298
    if cflag & CSTOPB != 0 {
        bits += 1; // :300-301
    }
    if cflag & PARENB != 0 {
        bits += 1; // :302-303
    }
    bits
}

/// `uart_get_baud_rate` (serial_core.c:480-553) — the kludge alt-
/// baud switch (:488-502) and the two-try loop are faithful; the
/// fixture (9600 in range) returns at the :525-526 leg.
pub fn uart_get_baud_rate(
    port: &UartPort,
    ts: &mut Ktermios,
    mut old: Option<&Ktermios>,
    min: u32,
    max: u32,
) -> u32 {
    let altbaud = match port.flags & UPF_SPD_MASK {
        UPF_SPD_HI => 57600,    // :490-491
        UPF_SPD_VHI => 115200,  // :492-493
        UPF_SPD_SHI => 230400,  // :494-495
        UPF_SPD_WARP => 460800, // :496-497
        _ => 38400,             // :498-499
    };
    for try_no in 0..2u32 {
        let mut baud = tty_termios_baud_rate(ts); // :503-504
        if try_no == 0 && baud == 38400 {
            baud = altbaud; // :509-510
        }
        if baud == 0 {
            return min.max(9600); // :515-516 max(min, 9600)
        }
        if baud >= min && baud <= max {
            return baud; // :518-519 — the fixture leg
        }
        ts.c_cflag &= !CBAUD; // :524
        if let Some(o) = old.take() {
            let b = tty_termios_baud_rate(o); // :525-529
            tty_termios_encode_baud_rate(ts, b, b);
            continue;
        }
        // :534-540 clip to the nearest supported rate.
        baud = if baud <= min { min + 1 } else { max - 1 };
        tty_termios_encode_baud_rate(ts, baud, baud);
    }
    // :544-545 `WARN_ON(1); return 0` — the C "should never
    // happen"; the loop shape makes it unreachable.
    0
}

/// `uart_get_divisor` (serial_core.c:569-583): the SPD_CUST legacy
/// leg (:576-577) and `DIV_ROUND_CLOSEST(uartclk, 16*baud)` (:579).
pub fn uart_get_divisor(port: &UartPort, baud: u32) -> u32 {
    if baud == 38400 && port.flags & UPF_SPD_MASK == UPF_SPD_CUST {
        return port.custom_divisor;
    }
    let d = 16 * baud as u64;
    ((port.uartclk as u64 + d / 2) / d) as u32
}

/// `uart_update_timeout` (serial_core.c:447-456): `frame_time =
/// DIV64_U64_ROUND_UP(frame_size * NSEC_PER_SEC, baud)`.
pub fn uart_update_timeout(port: &mut UartPort, cflag: u32, baud: u32) {
    let mut temp = tty_get_frame_size(cflag) as u64; // :451
    temp *= 1_000_000_000; // :453 NSEC_PER_SEC
                           // :455 do_div — a 0 baud is the C oops path; `uart_get_baud_rate`
                           // floors every caller's baud at >= 9600 (B0 special case), so
                           // reaching 0 is state corruption, not a supported leg.
    assert!(
        baud != 0,
        "uart_update_timeout: zero baud (state corruption)"
    );
    port.frame_time = temp.div_ceil(baud as u64) as u32; // :455
}

/// `uart_port_set_cons` (serial_core.h:634-641): the `port->cons`
/// bind under the port lock (lock POD — the binding identity is
/// the `cons` presence; the registry holds the console object).
pub fn uart_port_set_cons(port: &mut UartPort, cons: bool) {
    // __uart_port_lock_irqsave/unlock (:638-640) — boot-era single
    // writer, recorded.
    port.cons = cons;
}

/// `uart_set_cons_flow_enabled` (serial_core.h:1170-1175):
/// `port->cons_flow = enabled` (the `uart_console_hwflow_active`
/// companion state).
pub fn uart_set_cons_flow_enabled(port: &mut UartPort, enabled: bool) {
    port.cons_flow = enabled;
}

/// `uart_parse_options` (serial_core.c:2216-2232):
/// `<baud><parity><bits><flow>` after the defaults the CALLER
/// carries (`serial8250_console_setup` starts 9600/'n'/8/'n').
pub fn uart_parse_options(
    options: &[u8],
    baud: &mut u32,
    parity: &mut u8,
    bits: &mut u8,
    flow: &mut u8,
) {
    let mut s = 0usize; // :2223
                        // `simple_strtoul(s, NULL, 10)` (:2225): the digit prefix,
                        // 0 when none (C returns 0).
    let mut b: u32 = 0;
    while s < options.len() && options[s].is_ascii_digit() {
        b = b * 10 + (options[s] - b'0') as u32;
        s += 1;
    }
    *baud = b;
    while s < options.len() && options[s].wrapping_sub(b'0') <= 9 {
        s += 1; // :2226-2227 (already past the digits)
    }
    if s < options.len() {
        *parity = options[s]; // :2228-2229
        s += 1;
    }
    if s < options.len() {
        *bits = options[s] - b'0'; // :2230-2231
        s += 1;
    }
    if s < options.len() {
        *flow = options[s]; // :2232-2233 `*flow = *s`
    }
}

/// The termios BUILD segment of `uart_set_options`
/// (serial_core.c:2251-2290): `memset` zero, `CREAD|HUPCL|CLOCAL`,
/// `tty_termios_encode_baud_rate(baud, baud)` (:2263), CS7/CS8
/// (:2265-2269), the parity fallthrough switch (:2271-2278) and the
/// flow `'r'` CRTSCTS leg (:2280-2281).
pub fn uart_options_termios(baud: u32, parity: u8, bits: u8, flow: u8) -> Ktermios {
    let mut ts = Ktermios::default(); // :2261 memset
    ts.c_cflag |= CREAD | HUPCL | CLOCAL; // :2262
    tty_termios_encode_baud_rate(&mut ts, baud, baud); // :2263
    if bits == 7 {
        ts.c_cflag |= CS7; // :2265-2266
    } else {
        ts.c_cflag |= CS8; // :2267-2268
    }
    match parity {
        b'o' | b'O' => {
            ts.c_cflag |= PARODD; // :2272-2273
            ts.c_cflag |= PARENB; // :2274-2275 fallthrough
        }
        b'e' | b'E' => ts.c_cflag |= PARENB, // :2274-2275
        _ => {}
    }
    if flow == b'r' {
        ts.c_cflag |= CRTSCTS; // :2280-2281
    }
    ts
}
