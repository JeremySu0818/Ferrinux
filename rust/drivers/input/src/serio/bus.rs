//! `drivers/input/serio/serio.c` — the v7.3.9 serio core slice the
//! F.11c i8042 pair consumes (pinned v7.3.9; design
//! docs/design/f11c-i8042-serio.md §3).
//!
//! v7.3.9 is the THIN-serio shape (older kernels' rx_queue/pause-
//! requeue and running-refcount models are NOT in this baseline):
//! - `serio_init_port` (:467-487): `device_initialize` + the
//!   `serio%lu` `dev_set_name` (`static atomic_t serio_no =
//!   ATOMIC_INIT(-1)` :469) + `dev->bus = &serio_bus` — invoked by
//!   `__serio_register_port` (:665-670), i.e. at REGISTRATION
//!   (the port-number order follows the register legs: the KBD
//!   port is serio0 although i8042 creates the AUX port first).
//! - `__serio_register_port` (:665-669): queues the
//!   `SERIO_REGISTER_PORT` event; `serio_add_port` (:498-517)
//!   executes it: `list_add_tail(&serio_list)`, `serio->start`
//!   (i8042_start — the `port->exists` leg, executed by the i8042
//!   module), then `device_add`. The async workqueue execution is
//!   modeled SYNCHRONOUS at register time (recorded deviation,
//!   design §4): no driver exists at i8042 register time, so the
//!   autoprobe finds nothing either way and the golden order
//!   (the `serio:` prints precede registration, i8042.c
//!   i8042_register_ports) survives.
//! - `serio_open` (:939-948): `serio_set_drv(serio, drv)` + the
//!   absent `serio->open` callback (i8042 ports set none).
//! - `serio_close` (:952-958): the `serio->close` callback (BOTH
//!   KBD and AUX ports carry `i8042_port_close` — the ctr
//!   disable/re-enable pair, executed by the i8042 module) then
//!   `serio_set_drv(NULL)`.
//! - `serio_interrupt` (:960-973): under the port lock (the
//!   `ChipOps::irq_save` discipline, shared with the libps2
//!   pause/continue legs): bound driver ⇒ `drv->interrupt` (the
//!   ps2_interrupt leg, dispatched by the port's drv slot);
//!   unbound ⇒ `!dfl && device_is_registered` ⇒ `serio_rescan`
//!   (workqueue leg — RECORDED absent, counted); else IRQ_NONE.
//! - `serio_match_port` (:65-76) via the generic base bus
//!   `match_fn` (the device id travels packed in `DeviceRec.id`,
//!   the platform `pname` precedent; the driver id_table travels
//!   in `DriverType.ids` as 4-byte `[type, proto, id, extra]`
//!   rows). `serio_bus.probe = serio_driver_probe` (:983) is the
//!   bus `.probe` (the base dd core preferred leg): the thunk
//!   resolves the bound Vid from the model `DeviceRec.driver`
//!   (really_probe's `device_set_driver` precedes
//!   `call_driver_probe`, dd.c:681) and dispatches to the
//!   driver's `connect` (serio.c:131-142 `serio_connect_driver`).
//! - `serio_pause_rx`/`serio_continue_rx` (include/linux/serio.h
//!   :155-163): `spin_lock_irqsave(&serio->lock)` pairs — pure IF
//!   masking this baseline (NO rx_queue), realized by the
//!   `ChipOps::irq_save/irq_restore` discipline at the libps2/i8042
//!   call sites.
//! - `serio_rescan`/`serio_reconnect` (:605-656): workqueue
//!   event legs — RECORDED obligations (counted only).
//!
//! # Concurrency
//!
//! `SERIO` is the module-global (`serio_port_list`/`serio_no`
//! file scope). Single boot CPU; every process-context mutation
//! runs inside the same `irq_save`/`irq_restore` critical sections
//! C takes under `serio->lock`; the interrupt-path core runs only
//! when IF=1, i.e. never concurrently with those sections. The
//! interrupt-dispatch read of a port slot uses `read_volatile`.

use base::devcore::DeviceInit;
use base::model::{DeviceModel, Did, Vid, NONE};
use kobject::KobjectTable;

/// `SERIO_*` port types (include/uapi/linux/serio.h:30-39 +
/// include/linux/device-id/serio.h:9 `SERIO_ANY`).
pub const SERIO_UNKNOWN: u8 = 0x00;
pub const SERIO_8042: u8 = 0x01;
pub const SERIO_RS232: u8 = 0x02;
pub const SERIO_PS_PSTHRU: u8 = 0x05;
pub const SERIO_8042_XL: u8 = 0x06;
pub const SERIO_ANY: u8 = 0xff;

/// `serio_interrupt` flags (uapi/linux/serio.h:21-22).
pub const SERIO_TIMEOUT: u8 = 0x01;
pub const SERIO_PARITY: u8 = 0x02;
/// `SERIO_FRAME` (uapi serio.h:23) — the atkbd frame-error leg is
/// compiled out on x86; flag constant retained for the dispatch.
pub const SERIO_FRAME: u8 = 0x04;
/// `SERIO_OOB_DATA` (uapi serio.h:24) — the psmouse OOB leg
/// (never set by this era's i8042 delivery — honest-false gate,
/// kept faithful).
pub const SERIO_OOB_DATA: u8 = 0x08;

/// One `struct serio_device_id` row (uapi serio.h:43-48).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SerioId {
    pub ty: u8,
    pub proto: u8,
    pub id: u8,
    pub extra: u8,
}

impl SerioId {
    /// Pack into the model `DeviceRec.id` match-data slot.
    pub const fn pack(&self) -> u32 {
        (self.ty as u32)
            | ((self.proto as u32) << 8)
            | ((self.id as u32) << 16)
            | ((self.extra as u32) << 24)
    }
    pub const fn unpack(v: u32) -> SerioId {
        SerioId {
            ty: (v & 0xff) as u8,
            proto: ((v >> 8) & 0xff) as u8,
            id: ((v >> 16) & 0xff) as u8,
            extra: ((v >> 24) & 0xff) as u8,
        }
    }
}

/// `serio_match_port` (serio.c:65-76) over a packed device id and
/// the driver's 4-byte id rows (the `DriverType.ids` transport;
/// the `{ 0 }` terminator ≙ the `{0,0,..}` row, matching the C
/// `while (ids->type || ids->proto)` condition).
pub fn serio_match_port(ids: &[&[u8]], port: &SerioId) -> bool {
    for row in ids {
        if row.len() < 4 {
            break;
        }
        let e = SerioId {
            ty: row[0],
            proto: row[1],
            id: row[2],
            extra: row[3],
        };
        if e.ty == 0 && e.proto == 0 {
            break; // `while (ids->type || ids->proto)` terminator
        }
        // :68-71: per-field SERIO_ANY wildcarding.
        if (e.ty == SERIO_ANY || e.ty == port.ty)
            && (e.proto == SERIO_ANY || e.proto == port.proto)
            && (e.extra == SERIO_ANY || e.extra == port.extra)
            && (e.id == SERIO_ANY || e.id == port.id)
        {
            return true;
        }
    }
    false
}

/// The bound driver's interrupt dispatch identity — the
/// `serio->drv` slot `serio_open`/`serio_close` maintain (the two
/// live `serio_driver`s both route to `ps2_interrupt` over their
/// own `ps2dev`, libps2.c ps2_interrupt + the atkbd/psmouse
/// pre/receive handlers).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DrvTag {
    None,
    Atkbd,
    Psmouse,
}

const NAME_BYTES: usize = 32;
const PHYS_BYTES: usize = 32;
const FIRMWARE_BYTES: usize = 40;

/// One `struct serio` (the fields this era reads).
#[derive(Clone, Copy)]
pub struct SerioPort {
    pub used: bool,
    /// `serio_add_port` ran (`serio->node` in `serio_list` +
    /// `device_add` ⇒ `device_is_registered`).
    pub registered: bool,
    /// the `serio%lu` number (`atomic_inc_return(&serio_no)`).
    pub number: u32,
    pub id: SerioId,
    pub name: [u8; NAME_BYTES],
    pub name_len: usize,
    pub phys: [u8; PHYS_BYTES],
    pub phys_len: usize,
    /// `serio->firmware_id` (the i8042 ACPI/PNP layer's
    /// `"PNP: <id>..."` string; read by
    /// `psmouse_matches_pnp_id`).
    pub firmware: [u8; FIRMWARE_BYTES],
    pub firmware_len: usize,
    /// `serio->port_data` — the i8042 port index (KBD 0, AUX 1).
    pub port_data: usize,
    /// `serio->write` present (KBD: `i8042_kbd_write`, AUX:
    /// `i8042_aux_write` — the atkbd `write` leg keys off this).
    pub write: bool,
    /// `serio->close` present (`i8042_port_close` on KBD+AUX).
    pub close_cb: bool,
    /// `serio->drv` (set at open, cleared at close).
    pub drv: DrvTag,
    /// the model device (`serio%lu` node under i8042; assigned at
    /// the register/add leg — C's `serio_init_port` runs inside
    /// `__serio_register_port`, serio.c:667).
    pub dev: Did,
    /// the `dev.parent` carried from creation to the register leg.
    pub parent: Did,
    /// the bound driver's model Vid (dd-core bookkeeping mirror).
    pub drv_vid: Vid,
}

const NO_PORT: SerioPort = SerioPort {
    used: false,
    registered: false,
    number: 0,
    id: SerioId {
        ty: SERIO_UNKNOWN,
        proto: 0,
        id: 0,
        extra: 0,
    },
    name: [0; NAME_BYTES],
    name_len: 0,
    phys: [0; PHYS_BYTES],
    phys_len: 0,
    firmware: [0; FIRMWARE_BYTES],
    firmware_len: 0,
    port_data: 0,
    write: false,
    close_cb: false,
    drv: DrvTag::None,
    dev: NONE,
    parent: NONE,
    drv_vid: NONE,
};

/// The driver-slot registry: each live `serio_driver`'s
/// `DriverType` identity ⇄ its `connect` identity (the
/// `serio_bus_probe` dispatch table — C's `to_serio_driver` +
/// `drv->connect`; the model's bus-`.probe` thunk is one shared
/// fn, so the driver-struct discrimination lives here). Bound at
/// wiring time, BEFORE `driver_register` (the base dd core's
/// `bus_add_driver` runs `driver_attach` INSIDE
/// `driver_register`, so the dispatch must already resolve when
/// the connect leg first fires).
#[derive(Clone, Copy)]
pub struct DrvSlot {
    pub used: bool,
    pub ty: Option<&'static base::model::DriverType>,
    pub tag: DrvTag,
}

const NO_SLOT: DrvSlot = DrvSlot {
    used: false,
    ty: None,
    tag: DrvTag::None,
};

/// The `serio.c` file-scope state this era consumes.
pub struct SerioCore {
    /// ≙ `static atomic_t serio_no = ATOMIC_INIT(-1)`.
    next_no: i64,
    pub ports: [SerioPort; 4],
    pub drivers: [DrvSlot; 4],
    /// The `serio_rescan` invocations (the unbound-port byte leg;
    /// the rescan WORK is a recorded obligation).
    pub rescans: u32,
    /// The `serio_reconnect` invocations (the atkbd BAT-leg
    /// `serio_reconnect`; the reconnect WORK is a recorded
    /// obligation).
    pub reconnects: u32,
}

impl Default for SerioCore {
    fn default() -> Self {
        Self::new()
    }
}

impl SerioCore {
    pub const fn new() -> Self {
        SerioCore {
            next_no: -1,
            ports: [NO_PORT; 4],
            drivers: [NO_SLOT; 4],
            rescans: 0,
            reconnects: 0,
        }
    }

    /// The i8042 port-object CREATION leg (`i8042_create_*_port`:
    /// the bare `struct serio` fields only). The number, the
    /// `serio%lu` name and `device_initialize` (bus = serio) run at
    /// [`SerioCore::add_port`] — C's `serio_init_port` inside
    /// `__serio_register_port` (serio.c:665-670). The
    /// `serio_prepare_port`-era `state` fields are NOT in this
    /// baseline (thin serio).
    // The `struct serio` init fields as arguments (C: kzalloc +
    // the i8042_create_*_port field assignments).
    #[allow(clippy::too_many_arguments)]
    pub fn create_port(
        &mut self,
        _model: &mut DeviceModel,
        _tab: &mut KobjectTable,
        parent: Did,
        id: SerioId,
        name: &[u8],
        phys: &[u8],
        firmware: &[u8],
        port_data: usize,
        write: bool,
        close_cb: bool,
    ) -> Result<usize, i32> {
        let idx = match self.ports.iter().position(|p| !p.used) {
            Some(i) => i,
            None => return Err(-12), // -ENOMEM (kzalloc failure leg)
        };
        // C creates the BARE `struct serio` here (kzalloc + the
        // i8042 field assignments). The `serio_no` number, the
        // `serio%lu` dev_set_name and the device_initialize run at
        // the REGISTER leg (`serio_init_port` inside
        // `__serio_register_port`, serio.c:665-670) — which is why
        // the KBD port is serio0 although i8042 CREATES the AUX
        // port first (setup_aux before setup_kbd).
        let p = &mut self.ports[idx];
        *p = NO_PORT;
        p.used = true;
        p.id = id;
        p.name_len = name.len().min(NAME_BYTES);
        p.name[..p.name_len].copy_from_slice(&name[..p.name_len]);
        p.phys_len = phys.len().min(PHYS_BYTES);
        p.phys[..p.phys_len].copy_from_slice(&phys[..p.phys_len]);
        p.firmware_len = firmware.len().min(FIRMWARE_BYTES);
        p.firmware[..p.firmware_len].copy_from_slice(&firmware[..p.firmware_len]);
        p.port_data = port_data;
        p.write = write;
        p.close_cb = close_cb;
        p.parent = parent;
        Ok(idx)
    }

    /// `serio_add_port`'s `device_add` (serio.c:510-516): the
    /// `serio->start` leg BEFORE add (:507-508 — i8042_start marks
    /// the i8042 port `exists`; executed by the i8042 module at
    /// this point of its register leg). `device_add` runs the
    /// autoprobe (`bus_probe_device` → `device_initial_probe`):
    /// no serio driver is registered yet in the boot era, so
    /// nothing binds here (the drivers bind via their own
    /// `driver_register` → `driver_attach` walks later).
    pub fn add_port(&mut self, model: &mut DeviceModel, tab: &mut KobjectTable, idx: usize) -> i32 {
        let p = match self.ports.get_mut(idx) {
            Some(p) if p.used && !p.registered => p,
            _ => return -22, // model misuse (C has no such leg)
        };
        // `serio_init_port` (serio.c:467-487) at the register leg:
        // the number, the `serio%lu` dev_set_name and the
        // device_initialize.
        if p.dev == NONE {
            self.next_no += 1; // atomic_inc_return(&serio_no)
            let number = self.next_no as u32;
            let mut num_buf = [0u8; 14];
            let nname = format_serio_no(number, &mut num_buf);
            let nlen = nname.len();
            let mut copy = [0u8; 14];
            copy[..nlen].copy_from_slice(nname);
            p.number = number;
            let did = model.device_initialize(
                tab,
                &DeviceInit {
                    name: Some(&copy[..nlen]),
                    parent: p.parent,
                    bus: Some(bus_type()),
                    class: None,
                    platform: None,
                    has_release: true, // serio_release_port
                    id: p.id.pack(),   // the match-data slot
                    kobj_parent: kobject::NIL,
                    offline: false,
                    offline_disabled: false,
                },
            );
            if did == NONE {
                return -12; // -ENOMEM (the C idr/devinit failure legs)
            }
            p.dev = did;
        }
        let err = model.device_add(tab, p.dev);
        if err == 0 {
            p.registered = true;
        }
        err
    }

    /// `serio_open` (serio.c:939-948): `serio_set_drv(serio, drv)`
    /// (no port `open` callback on i8042 ports ⇒ always 0). The
    /// i8042 `driver_bound` mirror (`i8042_kbd_bind_notifier`'s
    /// state, consumed by the filter_dbg leg only) is NOT modeled
    /// — recorded absent.
    pub fn open(&mut self, idx: usize, tag: DrvTag) -> Result<(), i32> {
        let p = match self.ports.get_mut(idx) {
            Some(p) if p.used => p,
            _ => return Err(-16), // -EBUSY shape (never hit: used ports)
        };
        p.drv = tag;
        Ok(())
    }

    /// `serio_close` (serio.c:952-958): the `port->close` callback
    /// (`i8042_port_close` — executed by the i8042 module via the
    /// port's `close_cb` flag at its `port_close` leg) then
    /// `serio_set_drv(NULL)`.
    pub fn close(&mut self, idx: usize) {
        if let Some(p) = self.ports.get_mut(idx) {
            p.drv = DrvTag::None;
        }
    }

    /// `serio_set_drvdata`/`serio_get_drvdata` (serio.h): the
    /// ps2dev back-link. Modeled as the drv tag (exactly one
    /// ps2dev per live port this era — the tag identifies which
    /// module static owns it).
    pub fn drv_tag(&self, idx: usize) -> DrvTag {
        self.ports.get(idx).map_or(DrvTag::None, |p| p.drv)
    }

    /// The port index a model `Did` maps to (`to_serio_port`).
    pub fn port_of_did(&self, did: Did) -> Option<usize> {
        self.ports.iter().position(|p| p.used && p.dev == did)
    }

    /// Bind a live `serio_driver`'s `DriverType` identity to its
    /// `connect` dispatch tag (see [`DrvSlot`]).
    pub fn bind_driver(
        &mut self,
        ty: &'static base::model::DriverType,
        tag: DrvTag,
    ) -> Result<(), i32> {
        if self.drivers.iter().any(|d| d.used && d.tag == tag) {
            // Duplicate registration of the same driver identity
            // (C's driver_find dup gate lands in the base model).
            return Err(-16); // -EBUSY
        }
        let s = match self.drivers.iter_mut().find(|d| !d.used) {
            Some(s) => s,
            // Modeled fixed driver slots (C's list is dynamic):
            // exhaustion ≙ a driver_register failure.
            None => return Err(-28), // -ENOSPC
        };
        s.used = true;
        s.ty = Some(ty);
        s.tag = tag;
        Ok(())
    }

    pub fn driver_tag(&self, ty: &base::model::DriverType) -> Option<DrvTag> {
        self.drivers
            .iter()
            .find(|d| d.used && d.ty.is_some_and(|t| core::ptr::eq(t, ty)))
            .map(|d| d.tag)
    }

    /// `serio_interrupt` (serio.c:960-973): the dispatch legs —
    /// see the enum. The port-lock guard is the CALLER's
    /// `irq_save` (the i8042 interrupt-path core holds it, as in
    /// C's `i8042_handle_data` scoped_guard).
    pub fn interrupt(&mut self, idx: usize, data: u8, dfl: u8) -> SerioDelivery {
        let p = match self.ports.get_mut(idx) {
            Some(p) if p.used => p,
            _ => return SerioDelivery::Dropped,
        };
        match p.drv {
            // :964-965 `if (likely(serio->drv)) return
            // serio->drv->interrupt(...)` — the ps2_interrupt
            // dispatch (both live drivers).
            DrvTag::Atkbd => SerioDelivery::Ps2Atkbd(idx, data, dfl),
            DrvTag::Psmouse => SerioDelivery::Ps2Psmouse(idx, data, dfl),
            DrvTag::None => {
                if dfl == 0 && p.registered {
                    // :967-970: serio_rescan (the workqueue leg is
                    // a recorded obligation — counted).
                    self.rescans += 1;
                    SerioDelivery::Rescan
                } else {
                    SerioDelivery::Dropped // IRQ_NONE
                }
            }
        }
    }
}

/// The `serio_interrupt` outcome for the i8042 interrupt-path
/// core to dispatch (the `usize` is the port slot — the drivers'
/// ps2_interrupt legs locate their per-port device through it).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SerioDelivery {
    Ps2Atkbd(usize, u8, u8),
    Ps2Psmouse(usize, u8, u8),
    /// the rescan leg — IRQ_HANDLED.
    Rescan,
    /// the IRQ_NONE leg.
    Dropped,
}

/// The `serio.c` file-scope global (`serio_port_list`/`serio_no`/
/// driver list). Access follows the codebase `static mut` kernel-
/// global discipline: process-context mutations happen inside the
/// documented `irq_save` sections; the interrupt-dispatch legs run
/// only with IF=1 (never concurrently with those sections).
pub static mut SERIO: SerioCore = SerioCore::new();

/// `serio_register_port`-side port creation for the i8042 module
/// (`i8042_create_*_port` → `kzalloc` + `serio_init_port`).
///
/// # Safety
/// Process-context boot era (probe); single boot CPU; the port
/// table is only mutated by the sequential initcall legs.
// The `struct serio` init fields as arguments (see the method).
#[allow(clippy::too_many_arguments)]
pub fn create_port(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    parent: Did,
    id: SerioId,
    name: &[u8],
    phys: &[u8],
    firmware: &[u8],
    port_data: usize,
    write: bool,
    close_cb: bool,
) -> Result<usize, i32> {
    // SAFETY: as documented (sequential boot-era mutation).
    unsafe {
        (*core::ptr::addr_of_mut!(SERIO)).create_port(
            model, tab, parent, id, name, phys, firmware, port_data, write, close_cb,
        )
    }
}

/// `serio_add_port`'s `device_add` leg (the CALLER executes the
/// `serio->start`/i8042_start leg first, serio.c:507-511 order).
///
/// # Safety
/// As [`create_port`].
pub fn add_port(model: &mut DeviceModel, tab: &mut KobjectTable, idx: usize) -> i32 {
    // SAFETY: as documented.
    unsafe { (*core::ptr::addr_of_mut!(SERIO)).add_port(model, tab, idx) }
}

/// `serio_open` (the driver core's port open — atkbd/psmouse
/// `serio_open` legs).
///
/// # Safety
/// Process-context bind path; `irq_save`-bracketed by the era
/// lock mapping.
pub fn open(idx: usize, tag: DrvTag) -> Result<(), i32> {
    // SAFETY: as documented.
    unsafe { (*core::ptr::addr_of_mut!(SERIO)).open(idx, tag) }
}

/// `serio_close` — clears the drv slot. The `serio->close`
/// callback (`i8042_port_close`) is executed by the i8042 module
/// BEFORE this (serio.c:952-958 order: callback, then set_drv).
///
/// # Safety
/// As [`open`].
pub fn close(idx: usize) {
    // SAFETY: as documented.
    unsafe {
        (*core::ptr::addr_of_mut!(SERIO)).close(idx);
    }
}

/// `serio_interrupt` (serio.c:960-973) — the dispatch outcome;
/// the port-lock guard is the caller's (see [`SerioCore::
/// interrupt`]).
///
/// # Safety
/// Interrupt-path leg: runs only with IF=1, never concurrently
/// with the process-context `irq_save` sections (era single-CPU
/// discipline); the only mutation is the rescan counter.
pub fn interrupt(idx: usize, data: u8, dfl: u8) -> SerioDelivery {
    // SAFETY: as documented.
    unsafe { (*core::ptr::addr_of_mut!(SERIO)).interrupt(idx, data, dfl) }
}

/// `to_serio_port`-style slot read (a COPY — the port fields are
/// written only in the sequential create/add legs; copying avoids
/// aliasing a static mut across the returned lifetime).
///
/// # Safety
/// Single-word reads of boot-era state; interrupt-path readers
/// observe only post-creation values (the `exists` gate precedes).
pub fn serio_port(idx: usize) -> Option<SerioPort> {
    // SAFETY: as documented.
    unsafe { (*core::ptr::addr_of!(SERIO)).ports.get(idx).copied() }.filter(|p| p.used)
}

/// `to_serio_port` from a model Did.
///
/// # Safety
/// As [`serio_port`].
pub fn port_of_did(did: Did) -> Option<usize> {
    // SAFETY: as documented.
    unsafe { (*core::ptr::addr_of!(SERIO)).port_of_did(did) }
}

/// Bind a live `serio_driver`'s `DriverType` identity to its
/// `connect` dispatch tag (see [`DrvSlot`]; wiring-time call,
/// before `driver_register`).
///
/// # Safety
/// Process-context driver_register path (sequential).
pub fn bind_driver(ty: &'static base::model::DriverType, tag: DrvTag) -> Result<(), i32> {
    // SAFETY: as documented.
    unsafe { (*core::ptr::addr_of_mut!(SERIO)).bind_driver(ty, tag) }
}

/// The driver-identity lookup for the `serio_bus_probe` dispatch.
///
/// # Safety
/// As [`serio_port`].
pub fn driver_tag(ty: &base::model::DriverType) -> Option<DrvTag> {
    // SAFETY: as documented.
    unsafe { (*core::ptr::addr_of!(SERIO)).driver_tag(ty) }
}

/// The port's current `serio->drv` tag (`ps2_interrupt` dispatch
/// identity; also the "already owned" probe gate).
///
/// # Safety
/// As [`serio_port`].
pub fn drv_tag(idx: usize) -> DrvTag {
    // SAFETY: as documented.
    unsafe { (*core::ptr::addr_of!(SERIO)).drv_tag(idx) }
}

/// `serio_reconnect` (serio.c:630-656): queues the reconnect
/// work — RECORDED obligation (counted only; the workqueue
/// consumer is a later-era leg). The atkbd BAT byte reaches it
/// from the receive path (IF=1, counter-only mutation).
///
/// # Safety
/// Single counter increment (era single-CPU discipline).
pub fn reconnect() {
    // SAFETY: as documented.
    unsafe {
        (*core::ptr::addr_of_mut!(SERIO)).reconnects += 1;
    }
}

/// The `serio_bus` bus-type identity for `DeviceInit.bus` — the
/// static lives in the payload (its `.probe` thunk monomorphizes
/// over the era's `ChipOps`); this pointer accessor is set once
/// by `bind_bus` so `create_port` can stamp `dev->bus`
/// (C: `serio->dev.bus = &serio_bus` at init_port time).
static mut SERIO_BUS_PTR: Option<&'static base::model::BusType> = None;

/// Install the payload's `serio_bus` BusType reference (called
/// once at the i8042 initcall cell before any port is created).
///
/// # Safety
/// Single boot CPU; set-once before first use; the referent is a
/// `'static` payload static that outlives every port device.
pub fn bind_bus(ty: &'static base::model::BusType) {
    // SAFETY: as documented (set-once, single-threaded boot era).
    unsafe {
        SERIO_BUS_PTR = Some(ty);
    }
}

fn bus_type() -> &'static base::model::BusType {
    // SAFETY: `bind_bus` precedes every `create_port` call at the
    // initcall cell; the panic below is the sentinel for that
    // ordering violation (never a silent None-bus device).
    unsafe {
        match SERIO_BUS_PTR {
            Some(t) => t,
            None => panic!("serio: bus not bound before port creation"),
        }
    }
}

/// `serio_bus.match = serio_bus_match` (serio.c:980 +
/// serio_match_port): the base-`BusType` match thunk reading the
/// packed device id and the driver's 4-byte id rows.
pub fn serio_bus_match(model: &DeviceModel, did: Did, vid: Vid) -> i32 {
    let d = match model.dev(did) {
        Some(d) => d,
        None => return 0,
    };
    let v = match model.drv(vid) {
        Some(v) => v,
        None => return 0,
    };
    // C: serio_bus_match reads `drv->id_table` — the crate model
    // carries it on the DriverType (NULL table ≙ empty slice ≙
    // no match rows).
    let ids = match v.ty {
        Some(t) => t.ids,
        None => return 0,
    };
    if serio_match_port(ids, &SerioId::unpack(d.id)) {
        1
    } else {
        0
    }
}

/// The `"serio%lu"` render (`dev_set_name` vsprintf leg).
pub fn format_serio_no(n: u32, buf: &mut [u8; 14]) -> &[u8] {
    let prefix = b"serio";
    buf[..prefix.len()].copy_from_slice(prefix);
    let mut p = prefix.len();
    if n == 0 {
        buf[p] = b'0';
        p += 1;
    } else {
        let mut digits = [0u8; 10];
        let mut dn = 0;
        let mut v = n;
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
    &buf[..p]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn match_strict() {
        let kbd = SerioId {
            ty: SERIO_8042_XL,
            proto: 0,
            id: 0,
            extra: 0,
        };
        let aux = SerioId {
            ty: SERIO_8042,
            proto: 0,
            id: 0,
            extra: 0,
        };
        let any = SERIO_ANY;
        // atkbd_serio_ids: {SERIO_8042, ANY, ANY, ANY},
        // {SERIO_8042_XL, ...}, {SERIO_RS232, SERIO_PS2SER, ANY, ANY}.
        let atkbd_ids: [&[u8]; 4] = [
            &[0x01u8, 0xff, 0xff, 0xff][..],
            &[0x06u8, 0xff, 0xff, 0xff][..],
            &[0x02u8, 0x10, any, any][..],
            &[0u8, 0, 0, 0][..],
        ];
        // atkbd matches BOTH ports (the doomed AUX attempt's root
        // cause — pinned design §2.3).
        assert!(serio_match_port(&atkbd_ids, &kbd));
        assert!(serio_match_port(&atkbd_ids, &aux));
        // psmouse_serio_ids: {SERIO_8042, ANY...}, {SERIO_PS_PSTHRU...}.
        let psmouse_ids: [&[u8]; 3] = [
            &[0x01u8, 0xff, 0xff, 0xff][..],
            &[0x05u8, 0xff, 0xff, 0xff][..],
            &[0u8, 0, 0, 0][..],
        ];
        // psmouse does NOT match the translated KBD port.
        assert!(!serio_match_port(&psmouse_ids, &kbd));
        assert!(serio_match_port(&psmouse_ids, &aux));
    }

    #[test]
    fn pack_roundtrip_and_naming() {
        let id = SerioId {
            ty: 0x01,
            proto: 0x02,
            id: 0x03,
            extra: 0x04,
        };
        assert_eq!(SerioId::unpack(id.pack()), id);
        let mut b = [0u8; 14];
        assert_eq!(format_serio_no(0, &mut b), b"serio0");
        assert_eq!(format_serio_no(1, &mut b), b"serio1");
        assert_eq!(format_serio_no(12, &mut b), b"serio12");
    }
}
