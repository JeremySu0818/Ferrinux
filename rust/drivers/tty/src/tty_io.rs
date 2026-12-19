//! drivers/tty/tty_io.c + tty_drv.c slice: the `tty_class`,
//! `tty_driver` objects, `tty_alloc_driver`/`tty_register_driver`
//! and the per-port tty device creation. Pinned v7.3.9.
//!
//! - `tty_class_init` (tty_io.c, postcore_initcall — see the design
//!   §4 placement deviation: silent object, registered at the
//!   serial window head) → `class_create("tty")` over the base
//!   crate class registry.
//! - `tty_alloc_driver(count, flags)` (tty_drv.c): the
//!   TTY_DRIVER_REAL_RAW | TTY_DRIVER_DYNAMIC_DEV shape from
//!   `uart_register_driver` (serial_core.c:2806-2807).
//! - `tty_register_driver` (tty_io.c): the char-regions/cdev legs
//!   are RECORDED ABSENT (F.8 devtmpfs/cdev pending obligation);
//!   with TTY_DRIVER_DYNAMIC_DEV the per-minor `device_create`
//!   loop is skipped (devices arrive via
//!   `tty_port_register_device_attr_serdev` per uart port —
//!   serial_core.c:3194). Silent either way.
//! - `tty_port_register_device_attr_serdev`: the `ttyS%u` device
//!   (driver name + index) under the tty class, parented to the
//!   port's physical device (`uport->dev`) — the F.10b input-core
//!   class-device pattern over the base device core.

use base::class::class_register;
use base::devcore::DeviceInit;
use base::model::{ClassType, DeviceModel, Did, NONE};
use kobject::KobjectTable;

use crate::TtyErr;

/// `TTY_MAJOR` (uapi/linux/tty.h — 5).
pub const TTY_MAJOR: u32 = 5;
/// `enum tty_driver_type::TTY_DRIVER_TYPE_SERIAL`
/// (include/linux/tty_driver.h:95-101) — ordinal 2.
pub const TTY_DRIVER_TYPE_SERIAL: u32 = 2;
/// `TTY_DRIVER_REAL_RAW = BIT(2)` / `TTY_DRIVER_DYNAMIC_DEV =
/// BIT(3)` (tty_driver.h:85-86).
pub const TTY_DRIVER_REAL_RAW: u32 = 1 << 2;
pub const TTY_DRIVER_DYNAMIC_DEV: u32 = 1 << 3;
/// `enum serial_type::SERIAL_TYPE_NORMAL = 1` (include/linux/
/// tty_port.h) — the uart core's subtype (serial_core.c:2816).
pub const SERIAL_TYPE_NORMAL: u32 = 1;
/// The uart core's init_termios (serial_core.c:2818-2820):
/// `B9600 | CS8 | CREAD | HUPCL | CLOCAL` + ispeed/ospeed 9600.
/// Values pinned from uapi/asm-generic termbits (identity state —
/// no console observable until the open/termios era).
pub const INIT_C_CFLAG: u32 = 0o000010 | 0o00060 | 0o000200 | 0o002000 | 0o020000;
pub const INIT_SPEED: u32 = 9600;

/// ≙ the `tty_class` (class_create("tty")).
pub static TTY_CLASS: ClassType = ClassType { name: b"tty" };

/// `struct tty_driver` (the fields this era carries).
#[derive(Clone, Copy)]
pub struct TtyDriver {
    pub used: bool,
    pub registered: bool,
    /// `driver->driver_name` (uart: "serial_8250").
    pub driver_name: [u8; 16],
    pub driver_name_len: usize,
    /// `driver->name` (uart: "ttyS") — the device-name prefix.
    pub name: [u8; 8],
    pub name_len: usize,
    pub major: u32,
    pub minor_start: u32,
    pub num: u32,
    /// `name_base` — `tty_driver->name_base + line` names the
    /// ports (serial_core.c:3138-3139/:3169).
    pub name_base: u32,
    pub ty: u32,
    pub subtype: u32,
    pub init_c_cflag: u32,
    pub ispeed: u32,
    pub ospeed: u32,
    pub flags: u32,
}

impl TtyDriver {
    const fn blank() -> Self {
        TtyDriver {
            used: false,
            registered: false,
            driver_name: [0; 16],
            driver_name_len: 0,
            name: [0; 8],
            name_len: 0,
            major: 0,
            minor_start: 0,
            num: 0,
            name_base: 0,
            ty: 0,
            subtype: 0,
            init_c_cflag: 0,
            ispeed: 0,
            ospeed: 0,
            flags: 0,
        }
    }
    pub fn name_str(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
}

/// The tty-driver registry (this config: one — serial8250; the
/// PTY/console driver families are recorded OPEN) + the line-
/// discipline table (`tty_ldiscs[]`, tty_ldisc.c:31).
pub struct TtyCore {
    pub drv: [TtyDriver; 4],
    /// `tty_ldiscs[NR_LDISCS]` — registered descriptors (the ops
    /// BODIES — open/close/read/write/poll — are the recorded
    /// unmodeled runtime seam, F.11a tty gap).
    pub ldiscs: [Option<&'static TtyLdiscOps>; NR_LDISCS],
}

impl Default for TtyCore {
    fn default() -> Self {
        Self::new()
    }
}

impl TtyCore {
    pub const fn new() -> Self {
        TtyCore {
            drv: [TtyDriver::blank(); 4],
            ldiscs: [None; NR_LDISCS],
        }
    }
}

// ---- line disciplines (drivers/tty/tty_ldisc.c, n_tty.c) ----------

/// `NR_LDISCS` (include/linux/tty_ldisc.h — the `tty_ldiscs[]`
/// bound, tty_ldisc.c:62).
pub const NR_LDISCS: usize = 16;
/// `N_TTY` (include/uapi/linux/tty.h:10) — 0.
pub const N_TTY: usize = 0;
/// `-EINVAL` (errno.h).
const EINVAL: i32 = 22;

/// `struct tty_ldisc_ops` — the descriptor identity (num + name);
/// the fn-ptrs are recorded unmodeled (module note).
pub struct TtyLdiscOps {
    pub num: usize,
    pub name: &'static [u8],
}

/// `n_tty_ops` (drivers/tty/n_tty.c:2500-2503): `.num = N_TTY`,
/// `.name = "n_tty"`.
pub static N_TTY_OPS: TtyLdiscOps = TtyLdiscOps {
    num: N_TTY,
    name: b"n_tty",
};

/// `tty_register_ldisc` (tty_ldisc.c:58-70): the range gate
/// (`num < N_TTY || num >= NR_LDISCS ⇒ -EINVAL`, :62-63 — N_TTY is
/// 0, so the low leg is statically false) and the
/// `tty_ldiscs[num] = new_ldisc` store (:66).
pub fn tty_register_ldisc(core: &mut TtyCore, new_ldisc: &'static TtyLdiscOps) -> Result<(), i32> {
    if new_ldisc.num >= NR_LDISCS {
        return Err(-EINVAL); // :62-63
    }
    core.ldiscs[new_ldisc.num] = Some(new_ldisc); // :66
    Ok(())
}

/// `n_tty_init` (n_tty.c:2532-2535): `tty_register_ldisc(
/// &n_tty_ops)` — C returns void (the register of a statically
/// in-range num cannot fail); the Result carries the honest leg.
/// Called by `console_init()` (printk.c:4421) BEFORE the
/// CON_INITCALL walk.
pub fn n_tty_init(core: &mut TtyCore) -> Result<(), i32> {
    tty_register_ldisc(core, &N_TTY_OPS)
}

/// `tty_class_init` — `class_create("tty")` over the base class
/// registry (silent).
pub fn tty_class_init(model: &mut DeviceModel, tab: &mut KobjectTable) -> i32 {
    class_register(model, tab, &TTY_CLASS)
}

/// `tty_alloc_driver(count, flags)` (tty_drv.c): the object +
/// table leg (fixed capacity; the names-array/kref legs are
/// identity state).
pub fn tty_alloc_driver(core: &mut TtyCore, num: u32, flags: u32) -> Result<usize, TtyErr> {
    let idx = match core.drv.iter().position(|d| !d.used) {
        Some(i) => i,
        None => return Err(TtyErr::OutOfSpace),
    };
    let d = &mut core.drv[idx];
    *d = TtyDriver::blank();
    d.used = true;
    d.num = num;
    d.flags = flags;
    Ok(idx)
}

/// Fill the uart core's tty_driver assignments
/// (serial_core.c:2811-2821: driver_name/dev_name/major/
/// minor_start/type/subtype/init_termios/driver_state link).
pub fn tty_driver_fill(
    core: &mut TtyCore,
    idx: usize,
    driver_name: &[u8],
    dev_name: &[u8],
    major: u32,
    minor_start: u32,
) -> Result<(), TtyErr> {
    if idx >= core.drv.len() || !core.drv[idx].used {
        return Err(TtyErr::Misuse);
    }
    if driver_name.len() > 16 || dev_name.len() > 8 {
        return Err(TtyErr::OutOfSpace);
    }
    let d = &mut core.drv[idx];
    d.driver_name[..driver_name.len()].copy_from_slice(driver_name);
    d.driver_name_len = driver_name.len();
    d.name[..dev_name.len()].copy_from_slice(dev_name);
    d.name_len = dev_name.len();
    d.major = major;
    d.minor_start = minor_start;
    d.ty = TTY_DRIVER_TYPE_SERIAL;
    d.subtype = SERIAL_TYPE_NORMAL;
    d.init_c_cflag = INIT_C_CFLAG;
    d.ispeed = INIT_SPEED;
    d.ospeed = INIT_SPEED;
    Ok(())
}

/// `tty_register_driver` (tty_io.c): char regions + cdev RECORDED
/// ABSENT (F.8 obligation); TTY_DRIVER_DYNAMIC_DEV set (the uart
/// shape) ⇒ the per-minor device loop is skipped; silent success.
pub fn tty_register_driver(
    core: &mut TtyCore,
    _model: &mut DeviceModel,
    _tab: &mut KobjectTable,
    idx: usize,
) -> Result<(), TtyErr> {
    if idx >= core.drv.len() || !core.drv[idx].used || core.drv[idx].registered {
        return Err(TtyErr::Misuse);
    }
    core.drv[idx].registered = true;
    Ok(())
}

/// `tty_port_register_device_attr_serdev`/`tty_register_device_attr`
/// (tty_io.c:3185-3260): the `"%s%u"` (driver->name + index) class
/// device under the tty class, parented to the port's physical
/// device; the attr groups are sysfs-only (recorded absent). The
/// device numbers are the modelled (major, minor_start+index)
/// identity fields (no cdev exists yet — F.8 recorded).
pub fn tty_register_device(
    core: &TtyCore,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    drv_idx: usize,
    index: u32,
    parent: Did,
) -> Result<Did, TtyErr> {
    if drv_idx >= core.drv.len() || !core.drv[drv_idx].registered {
        return Err(TtyErr::Misuse);
    }
    let d = &core.drv[drv_idx];
    let mut buf = [0u8; 24];
    let nlen = d.name_len;
    buf[..nlen].copy_from_slice(&d.name[..nlen]);
    let mut p = nlen;
    // %u: minimal decimal.
    if index == 0 {
        buf[p] = b'0';
        p += 1;
    } else {
        let mut digits = [0u8; 10];
        let mut dn = 0usize;
        let mut v = index;
        while v > 0 {
            digits[dn] = b'0' + (v % 10) as u8;
            dn += 1;
            v /= 10;
        }
        while dn > 0 {
            dn -= 1;
            buf[p] = digits[dn];
            p += 1;
        }
    }
    let did = model.device_initialize(
        tab,
        &DeviceInit {
            name: Some(&buf[..p]),
            parent,
            bus: None,
            class: Some(&TTY_CLASS),
            platform: None,
            // tty_driver's release (tty_release_struct era) — state
            // flag only.
            has_release: true,
            id: 0,
            kobj_parent: kobject::NIL,
            offline: false,
            offline_disabled: false,
        },
    );
    if did == NONE {
        return Err(TtyErr::OutOfSpace);
    }
    let err = model.device_add(tab, did);
    if err != 0 {
        return Err(TtyErr::DeviceAdd(err));
    }
    Ok(did)
}
