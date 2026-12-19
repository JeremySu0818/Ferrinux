//! `drivers/input/serio/i8042.c` (+ the `i8042-io.h` port/irq
//! constants this family uses via `i8042-acpipnpio.h` with the
//! pinned literal resources 0x60/0x64 + irq 1/12) — the F.11c
//! controller driver (pinned v7.3.9).
//!
//! Leg map: `i8042_wait_read/write` (:230-250), `i8042_flush`
//! (:257-275), `__i8042_command`/`i8042_command` (:284-335),
//! `i8042_kbd_write`/`i8042_aux_write` (:340-373),
//! `i8042_port_close` (:381-413), `i8042_start`/`i8042_stop`
//! (:421-466), `i8042_filter` (:473-493), `i8042_handle_mux`
//! (:513-546, the mux-present branch is an explicit out-of-model
//! sentinel — see `mux_unsupported`), `i8042_handle_data`
//! (:554-601), `i8042_interrupt` (:603-610),
//! `i8042_enable_kbd_port`/`_aux_port` (:616-647),
//! `i8042_set_mux_mode` (:663-697), `i8042_check_mux` (:704-725),
//! the aux-test ISR (:733-750), `i8042_toggle_aux` (:758-780),
//! `i8042_check_aux` (:804-925), `i8042_controller_check`
//! (:931-938), `i8042_controller_selftest` (:940-975),
//! `i8042_controller_init` (:983-1064), `i8042_create_kbd_port`
//! /`_aux_port` (:1300-1382), `i8042_register_ports` (:1404-1421),
//! `i8042_setup_aux` (:1445-1485), `i8042_setup_kbd` (:1487-1513),
//! `i8042_probe` (:1514-1560), `i8042_init` (:1605-1640).
//!
//! Era parameters (defconfig, no boot params): `i8042_direct`,
//! `i8042_nomux`, `i8042_noloop`, `i8042_notimeout`,
//! `i8042_nokbd/noaux`, `i8042_unlock`, `i8042_kbdreset`,
//! `i8042_dritek`, `i8042_bypass_aux_irq_test` = false;
//! `i8042_reset = I8042_RESET_ON_S2RAM` (probe selftest leg is
//! boot-dead); `i8042_suppress_kbd_ack` only touched by panic
//! blink (state kept). The ACPI/PNP IO layer
//! (`i8042-acpipnpio.h`) contributes the LIVE register addresses
//! (0x60/0x64), the live IRQ numbers (1/12) and the KBD/MOU
//! firmware ids; the payload's PNP scan (main.rs) supplies the
//! golden L338 `PNP: PS/2 Controller [...]` print, so this module
//! renders only the `serio:` port lines (i8042.c:1413-1418).
//!
//! # Locks
//!
//! `i8042_lock` (the command/interrupt serialization) maps to the
//! `ChipOps::irq_save/irq_restore` pairs; `i8042_mutex` (the chip
//! writers' mutex behind `ps2_begin_command`) is the recorded
//! single-task no-op. `wait_read/wait_write` spin on the LIVE
//! status register (byte arrival needs no interrupt, so they are
//! correct under the masked critical section exactly as in C).
//! The completion (`i8042_aux_irq_delivered`) is a state flag the
//! aux-test ISR sets; the waiter busy-polls it (jiffies budget).
//!
//! # Mux
//!
//! The pinned QEMU contract (docs/evidence/f11c-
//! qemu-contract-20261219/ probes 6+7) shows the active-mux
//! three-byte loopback failing at leg 3 (`a4` echoes `a4`, mux
//! requires `param != val`) → legacy single-AUX mode on this
//! family. An unexpectedly SUCCESSFUL mux probe is the era's one
//! out-of-model input here → explicit fail-loud sentinel
//! ([`mux_unsupported`]), never a silent legacy fallthrough.

use super::bus::{self, DrvTag, SerioDelivery, SerioId};
use crate::keyboard::atkbd;
use crate::mouse::psmouse_base;
use crate::ChipOps;
use base::model::{DeviceModel, Did};
use kobject::KobjectTable;

/// `i8042-io.h:36-38` / `i8042-acpipnpio.h` pinned resources.
pub const I8042_DATA_REG: u16 = 0x60;
pub const I8042_COMMAND_REG: u16 = 0x64;
pub const I8042_KBD_IRQ: u32 = 1;
pub const I8042_AUX_IRQ: u32 = 12;

/// `i8042.h:166-168` port numbers; `I8042_NUM_MUX_PORTS = 4`
/// (i8042.h:54) — the mux ports are never created on this family
/// (module docs).
pub const I8042_KBD_PORT_NO: usize = 0;
pub const I8042_AUX_PORT_NO: usize = 1;

/// Status bits (include/linux/i8042.h:35-42).
pub const I8042_STR_PARITY: u8 = 0x80;
pub const I8042_STR_TIMEOUT: u8 = 0x40;
pub const I8042_STR_AUXDATA: u8 = 0x20;
pub const I8042_STR_KEYLOCK: u8 = 0x10;
pub const I8042_STR_MUXERR: u8 = 0x04;
pub const I8042_STR_IBF: u8 = 0x02;
pub const I8042_STR_OBF: u8 = 0x01;

/// CTR bits (include/linux/i8042.h:48-53).
pub const I8042_CTR_KBDINT: u8 = 0x01;
pub const I8042_CTR_AUXINT: u8 = 0x02;
pub const I8042_CTR_IGNKEYLOCK: u8 = 0x08;
pub const I8042_CTR_KBDDIS: u8 = 0x10;
pub const I8042_CTR_AUXDIS: u8 = 0x20;
pub const I8042_CTR_XLATE: u8 = 0x40;

/// Command encodings `send<<12 | receive<<8 | byte`
/// (include/linux/i8042.h:13-29).
pub const I8042_CMD_CTL_RCTR: u32 = 0x0120;
pub const I8042_CMD_CTL_WCTR: u32 = 0x1060;
pub const I8042_CMD_CTL_TEST: u32 = 0x01aa;
pub const I8042_CMD_KBD_DISABLE: u32 = 0x00ad;
pub const I8042_CMD_KBD_ENABLE: u32 = 0x00ae;
pub const I8042_CMD_AUX_DISABLE: u32 = 0x00a7;
pub const I8042_CMD_AUX_ENABLE: u32 = 0x00a8;
pub const I8042_CMD_AUX_TEST: u32 = 0x01a9;
pub const I8042_CMD_AUX_SEND: u32 = 0x10d4;
pub const I8042_CMD_AUX_LOOP: u32 = 0x11d3;
pub const I8042_RET_CTL_TEST: u8 = 0x55;

/// `I8042_CTL_TIMEOUT` (i8042.h:34) and `I8042_BUFFER_SIZE`
/// (i8042.h:47).
const I8042_CTL_TIMEOUT: u32 = 10000;
const I8042_BUFFER_SIZE: i32 = 16;

/// `I8042_*_PHYS_DESC` (i8042-acpipnpio.h:16-17).
pub const I8042_KBD_PHYS_DESC: &[u8] = b"isa0060/serio0";
pub const I8042_AUX_PHYS_DESC: &[u8] = b"isa0060/serio1";

/// The `-errno` shorthands this module's C legs return.
pub const ENODEV: i32 = -19;
pub const EIO: i32 = -5;
pub const ENOMEM: i32 = -12;
pub const EBUSY: i32 = -16;

/// The `i8042_kbd_firmware_id`/`i8042_aux_firmware_id` file-scope
/// buffers (i8042.c:136-137), formatted by the ACPI/PNP layer's
/// `i8042_pnp_id_to_string` (`"PNP: <id>[ <id>...]"`) in
/// `i8042_pnp_kbd_probe`/`i8042_pnp_aux_probe` (i8042-acpipnpio.h
/// :1525, :1551). The payload's PNP scan installs them at the
/// platform-init cell (BEFORE `i8042_probe` creates the ports),
/// exactly where the C PNP probe runs; `psmouse_matches_pnp_id`
/// is the consumer.
pub const FIRMWARE_BYTES: usize = 40;

/// One `struct i8042_port` (mux-less era: `mux` is pinned -1 by
/// the module-doc contract; the field records it).
#[derive(Clone, Copy)]
pub struct Port {
    /// `port->serio` (crate port index; usize::MAX ≙ NULL).
    pub serio: usize,
    pub irq: u32,
    /// `i8042_start`/`i8042_stop` flip.
    pub exists: bool,
    pub mux: i32,
    /// `i8042_kbd_bind_notifier`'s `driver_bound` (filter_dbg
    /// consumer — state kept).
    pub driver_bound: bool,
}

const NO_PORT: Port = Port {
    serio: usize::MAX,
    irq: 0,
    exists: false,
    mux: -1,
    driver_bound: false,
};

/// The console-visible events this module renders into the boot
/// log (the golden family's `serio:` lines + the reachable
/// warning/error texts of the probe legs, so a failing leg can
/// never print NOTHING or fake success).
#[derive(Clone, Copy)]
pub enum I8042Event {
    /// `serio: %s at 0x60,0x64 irq %d` (i8042_register_ports).
    SerioPort {
        name: [u8; 32],
        name_len: usize,
        irq: u32,
    },
    /// `i8042: Warning: Keylock active` (controller_init).
    WarnKeylock,
    /// `i8042: Failed to disable AUX port, but continuing
    /// anyway... Is this a SiS?` + the follow-up option hint
    /// (check_aux, one entry renders both lines upstream-order).
    WarnAuxDisable,
    /// `i8042: Failed to enable KBD port` / `... AUX port`
    /// (the enable legs; `kbd` selects the text).
    ErrEnablePort { kbd: bool },
    /// `i8042: Can't write CTR while closing %s port` /
    /// `Can't reactivate %s port` (port_close legs).
    CtrClose { kbd: bool, reactivate: bool },
    /// `serio: i8042 ...` registration failed (device_add err —
    /// C `dev_err` inside serio_add_port).
    PortAddFailed {
        name: [u8; 32],
        name_len: usize,
        err: i32,
    },
    /// `i8042: PNP: PS/2 Controller [%s%s%s] at %#x,%#x irq %s%s%s`
    /// (i8042-acpipnpio.h:1672-1677). `both` selects the two
    /// comma legs; a zero-length name / zero irq means that half
    /// was absent (its irq_str was never built).
    PnpController {
        kbd_name: [u8; 32],
        kbd_len: usize,
        aux_name: [u8; 32],
        aux_len: usize,
        data_reg: u32,
        command_reg: u32,
        kbd_irq: u32,
        aux_irq: u32,
        both: bool,
    },
    /// `i8042: PNP: No PS/2 controller found.` (:1651).
    PnpNoController,
    /// `i8042: Probing ports directly.` (:1660).
    PnpProbingDirect,
    /// `i8042: PNP: PS/2 controller has invalid data port %#x;
    /// using default %#x` / the command-port twin (:1690/:1700).
    PnpWarnInvalid { data: bool, reg: u32, def: u32 },
    /// `i8042: PNP: PS/2 controller doesn't have KBD irq; using
    /// default %d` (:1708).
    PnpWarnNoKbdIrq { def: u32 },
    /// `i8042: PNP: PS/2 appears to have AUX port disabled, if
    /// this is incorrect please boot with i8042.nopnp` (:1713) —
    /// the `i8042_noaux = true` flip behind it is the crate's
    /// explicit out-of-model (see i8042_pnp).
    PnpWarnAuxDisabled,
    /// `i8042: PNP: PS/2 controller doesn't have AUX irq; using
    /// default %d` (:1717).
    PnpWarnNoAuxIrq { def: u32 },
}

/// The `i8042.c` file-scope state.
pub struct I8042Core {
    pub present: bool,
    /// `static unsigned char i8042_ctr` — the driver's shadow.
    pub ctr: u8,
    pub initial_ctr: u8,
    pub direct: bool,
    pub mux_present: bool,
    /// `i8042_kbd_irq`/`i8042_aux_irq` (i8042.c:123-124): seeded
    /// `I8042_MAP_IRQ(1)`/`(12)` by `i8042_platform_init`
    /// (i8042-acpipnpio.h:1815-1816), re-assigned from the PNP
    /// resources at `i8042_pnp_init`'s tail (:1725-1726).
    pub kbd_irq: u32,
    pub aux_irq: u32,
    pub kbd_irq_registered: bool,
    pub aux_irq_registered: bool,
    /// `i8042_aux_irq_delivered` completion + `i8042_irq_being_
    /// tested`.
    pub aux_test_complete: bool,
    pub irq_being_tested: bool,
    /// `i8042_suppress_kbd_ack` (panic-blink-only writer; state).
    pub suppress_kbd_ack: u32,
    pub ports: [Port; 2],
    /// ≙ `i8042_kbd_firmware_id` / `i8042_aux_firmware_id`.
    pub kbd_firmware: [u8; FIRMWARE_BYTES],
    pub kbd_fw_len: usize,
    pub aux_firmware: [u8; FIRMWARE_BYTES],
    pub aux_fw_len: usize,
    pub nevts: usize,
    pub events: [I8042Event; 8],
}

impl I8042Core {
    pub const fn new() -> Self {
        I8042Core {
            present: false,
            ctr: 0,
            initial_ctr: 0,
            direct: false,
            mux_present: false,
            kbd_irq: I8042_KBD_IRQ,
            aux_irq: I8042_AUX_IRQ,
            kbd_irq_registered: false,
            aux_irq_registered: false,
            aux_test_complete: false,
            irq_being_tested: false,
            suppress_kbd_ack: 0,
            ports: [NO_PORT; 2],
            kbd_firmware: [0; FIRMWARE_BYTES],
            kbd_fw_len: 0,
            aux_firmware: [0; FIRMWARE_BYTES],
            aux_fw_len: 0,
            nevts: 0,
            events: [I8042Event::WarnKeylock; 8],
        }
    }
}

impl Default for I8042Core {
    fn default() -> Self {
        Self::new()
    }
}

/// The module-global (C file scope). Access follows the
/// codebase `static mut` kernel-global discipline: every
/// process-context mutation happens inside the documented
/// `irq_save` critical sections; the ISR legs run only under
/// live-IF (never concurrent with those sections).
pub static mut I8042: I8042Core = I8042Core::new();

fn push_evt(e: I8042Event) {
    // SAFETY: module-global access per the documented discipline;
    // the queue is written from process (probe) context only.
    unsafe {
        if let Some(slot) = (*core::ptr::addr_of_mut!(I8042))
            .events
            .get_mut((*core::ptr::addr_of!(I8042)).nevts)
        {
            *slot = e;
            (*core::ptr::addr_of_mut!(I8042)).nevts += 1;
        } else {
            panic!(
                "i8042: event overflow ({} events)",
                (*core::ptr::addr_of!(I8042)).nevts
            );
        }
    }
}

/// Install the ACPI/PNP layer's firmware id strings (the payload's
/// PNP scan calls this at the `i8042_pnp_kbd_probe`/
/// `i8042_pnp_aux_probe` cell — `"PNP: PNP0303"` /
/// `"PNP: PNP0f13"`-style on this platform). Truncation follows
/// the C `strscpy` semantics (the buffer keeps a terminated
/// prefix; ids beyond it simply do not exist for the matcher).
///
/// # Safety
/// Process-context boot era; called once from the PNP probe cells
/// before `i8042_probe` creates the ports.
pub fn set_firmware_ids(kbd: &[u8], aux: &[u8]) {
    // SAFETY: as documented (set-before-use boot era).
    unsafe {
        let core = &mut *core::ptr::addr_of_mut!(I8042);
        core.kbd_fw_len = kbd.len().min(FIRMWARE_BYTES);
        core.kbd_firmware[..core.kbd_fw_len].copy_from_slice(&kbd[..core.kbd_fw_len]);
        core.aux_fw_len = aux.len().min(FIRMWARE_BYTES);
        core.aux_firmware[..core.aux_fw_len].copy_from_slice(&aux[..core.aux_fw_len]);
    }
}

fn read_status<O: ChipOps>() -> u8 {
    O::inb(I8042_COMMAND_REG)
}

/// The mux-present interrupt branch (i8042_handle_mux, :513-546)
/// and the mux port registry are NOT implemented: the pinned QEMU
/// contract shows mux detection failing (module docs). This is the
/// fail-loud out-of-model sentinel — never a silent fallthrough.
fn mux_unsupported() -> ! {
    unimplemented!(
        "i8042: active multiplexing detected — the mux mode is a tracked obligation (docs/inventory/08-functional-obligations.md); pinned QEMU contract shows it absent (f11c probes 6-9)"
    )
}

/// `i8042_wait_read` (i8042.c:230-240): spins on the LIVE status
/// register (see module docs — no interrupt needed to complete).
fn wait_read<O: ChipOps>() -> i32 {
    let mut i: u32 = 0;
    while read_status::<O>() & I8042_STR_OBF == 0 && i < I8042_CTL_TIMEOUT {
        i += 1;
    }
    -i32::from(i == I8042_CTL_TIMEOUT)
}

/// `i8042_wait_write` (:242-250).
fn wait_write<O: ChipOps>() -> i32 {
    let mut i: u32 = 0;
    while read_status::<O>() & I8042_STR_IBF != 0 && i < I8042_CTL_TIMEOUT {
        i += 1;
    }
    -i32::from(i == I8042_CTL_TIMEOUT)
}

/// `i8042_flush` (:257-275): drains every buffered byte; counts
/// toward the `-EIO` buffer-overflow leg.
pub fn flush<O: ChipOps>() -> i32 {
    let mut count: i32 = 0;
    while read_status::<O>() & I8042_STR_OBF != 0 {
        count += 1;
        if count >= I8042_BUFFER_SIZE {
            return EIO;
        }
        O::inb(I8042_DATA_REG); // the C read discards
    }
    0
}

/// `__i8042_command` (:284-330). `command` encodes
/// `send<<12 | receive<<8 | byte`; `param[0..max(send, receive)]`
/// carries params in / responses out. NO internal locking (the C
/// contract: callers hold `i8042_lock`).
fn command_locked<O: ChipOps>(param: &mut [u8], command: u32) -> i32 {
    let noloop = false; // i8042_noloop (module default)
    if noloop && command == I8042_CMD_AUX_LOOP {
        return -1;
    }
    let mut error = wait_write::<O>();
    if error != 0 {
        return error;
    }
    O::outb(I8042_COMMAND_REG, (command & 0xff) as u8);

    let send = ((command >> 12) & 0xf) as usize;
    for b in param.iter().take(send) {
        error = wait_write::<O>();
        if error != 0 {
            return error;
        }
        O::outb(I8042_DATA_REG, *b);
    }

    let receive = ((command >> 8) & 0xf) as usize;
    for out in param.iter_mut().take(receive) {
        error = wait_read::<O>();
        if error != 0 {
            return error;
        }
        if command == I8042_CMD_AUX_LOOP && read_status::<O>() & I8042_STR_AUXDATA == 0 {
            return -1; // auxerr leg
        }
        *out = O::inb(I8042_DATA_REG);
    }
    0
}

/// `i8042_command` (:332-339): present gate + the `i8042_lock`
/// guard.
pub fn i8042_command<O: ChipOps>(param: &mut [u8], command: u32) -> i32 {
    // SAFETY: file-scope flag read; set by i8042_init before any
    // command this era.
    if !unsafe { (*core::ptr::addr_of!(I8042)).present } {
        return -1;
    }
    let tok = O::irq_save();
    let rc = command_locked::<O>(param, command);
    O::irq_restore(tok);
    rc
}

/// `i8042_kbd_write` (:344-357): the guard + wait_write + data.
fn kbd_write<O: ChipOps>(c: u8) -> i32 {
    let tok = O::irq_save();
    let error = wait_write::<O>();
    if error == 0 {
        O::outb(I8042_DATA_REG, c);
    }
    O::irq_restore(tok);
    error
}

/// `i8042_aux_write` (:363-373): every legacy aux byte is routed
/// through the `I8042_CMD_AUX_SEND` (0xd4) command path (contract:
/// the D4-prefixed writes the probes observed); the mux `mux_cmd`
/// alternative is the fail-loud sentinel.
fn aux_write<O: ChipOps>(mux: i32, c: u8) -> i32 {
    let command = if mux == -1 {
        I8042_CMD_AUX_SEND
    } else {
        mux_unsupported()
    };
    let mut param = [c, 0, 0, 0];
    i8042_command::<O>(&mut param, command)
}

/// `serio->write` for the two ports (the libps2 engine's byte
/// exit, and atkbd's raw-write path).
pub fn serio_write<O: ChipOps>(port_idx: usize, byte: u8) -> i32 {
    // SAFETY: file-scope; the port table is written at probe only
    // (process context), read here (process or ISR-masked window).
    let (pd, mux) = unsafe {
        let core = &*core::ptr::addr_of!(I8042);
        let pd = bus::serio_port(port_idx).map_or(usize::MAX, |p| p.port_data);
        match core.ports.get(pd) {
            Some(p) => (pd, p.mux),
            None => return -1,
        }
    };
    if pd == I8042_KBD_PORT_NO {
        kbd_write::<O>(byte)
    } else {
        aux_write::<O>(mux, byte)
    }
}

/// `i8042_handle_data` (:554-601) + `i8042_interrupt` (:603-610):
/// the interrupt-path core, SHARED by the live IRQ1/IRQ12 flows
/// (main.rs IrqAction thunks) and the wait loops' poll-drain leg
/// (the payload Ops' `poll_wait`) — one delivery code path.
/// Returns the C irqreturn (true = HANDLED).
pub fn interrupt<O: ChipOps>() -> bool {
    if !handle_data::<O>() {
        // :606 dbg "Interrupt %d, without any data" (debug-only).
        return false; // IRQ_NONE
    }
    true // IRQ_HANDLED
}

/// `i8042_handle_data`: the lock-guarded byte pickup + port
/// routing, then the (unlocked) `serio_interrupt` hand-off —
/// dispatched to the bound driver's ps2_interrupt legs.
fn handle_data<O: ChipOps>() -> bool {
    let tok = O::irq_save(); // scoped_guard(spinlock_irqsave, &i8042_lock)
    let str0 = read_status::<O>();
    if str0 & I8042_STR_OBF == 0 {
        O::irq_restore(tok);
        return false;
    }
    let data = O::inb(I8042_DATA_REG);

    // SAFETY: file-scope read of (mux_present, notimeout, ports)
    // — probe-era writers only.
    let mux_present = unsafe { (*core::ptr::addr_of!(I8042)).mux_present };
    if mux_present && (str0 & I8042_STR_AUXDATA != 0 || str0 & I8042_STR_MUXERR != 0) {
        O::irq_restore(tok);
        mux_unsupported();
    }

    let mut dfl: u8 = 0;
    if str0 & I8042_STR_PARITY != 0 {
        dfl |= bus::SERIO_PARITY;
    }
    // i8042_notimeout=false (module default).
    if str0 & I8042_STR_TIMEOUT != 0 {
        dfl |= bus::SERIO_TIMEOUT;
    }
    let port_no = if str0 & I8042_STR_AUXDATA != 0 {
        I8042_AUX_PORT_NO
    } else {
        I8042_KBD_PORT_NO
    };

    // (filter: i8042_suppress_kbd_ack only nonzero from panic
    // blink; platform_filter absent — honest absence.)
    let suppress = unsafe { (*core::ptr::addr_of!(I8042)).suppress_kbd_ack };
    if suppress > 0 && (str0 & I8042_STR_AUXDATA == 0) && (data == 0xfa || data == 0xfe) {
        // SAFETY: file-scope decrement mirroring :477.
        unsafe {
            (*core::ptr::addr_of_mut!(I8042)).suppress_kbd_ack -= 1;
        }
        O::irq_restore(tok);
        return true; // filtered — but data WAS there (IRQ_HANDLED)
    }

    let exists = unsafe { (*core::ptr::addr_of!(I8042)).ports[port_no].exists };
    let port_idx = unsafe { (*core::ptr::addr_of!(I8042)).ports[port_no].serio };
    O::irq_restore(tok);

    if exists && port_idx != usize::MAX {
        // serio_interrupt (serio.c:960) dispatch — under the port
        // lock in C; the payload reaches it here already-IF-safe:
        // the ps2 legs below mutate ps2dev state and must not be
        // re-entered (single delivery owner per the era design:
        // the wait-loop poll-drain and the ISR serialize on the
        // controller status register + single CPU).
        let delivery = bus::interrupt(port_idx, data, dfl);
        match delivery {
            SerioDelivery::Ps2Atkbd(idx, data, dfl) => atkbd::ps2_interrupt(idx, data, dfl),
            SerioDelivery::Ps2Psmouse(idx, data, dfl) => {
                psmouse_base::ps2_interrupt(idx, data, dfl)
            }
            SerioDelivery::Rescan | SerioDelivery::Dropped => {}
        }
    }
    true
}

/// `i8042_aux_test_irq` (:733-750): the check_aux IRQ-delivery
/// test ISR. Returns the C irqreturn.
pub fn aux_test_irq<O: ChipOps>() -> bool {
    let tok = O::irq_save();
    let str0 = read_status::<O>();
    if str0 & I8042_STR_OBF == 0 {
        O::irq_restore(tok);
        return false; // IRQ_NONE
    }
    let data = O::inb(I8042_DATA_REG);
    // SAFETY: file-scope; the test flag pair is probe-era state.
    unsafe {
        let core = &mut *core::ptr::addr_of_mut!(I8042);
        if core.irq_being_tested && data == 0xa5 && (str0 & I8042_STR_AUXDATA != 0) {
            core.aux_test_complete = true; // complete()
        }
    }
    O::irq_restore(tok);
    true // IRQ_HANDLED
}

/// `i8042_enable_kbd_port` (:616-631).
fn enable_kbd_port<O: ChipOps>() -> i32 {
    // SAFETY: process context (probe), ctr is the driver shadow.
    let ctr = unsafe { &mut (*core::ptr::addr_of_mut!(I8042)).ctr };
    *ctr &= !I8042_CTR_KBDDIS;
    *ctr |= I8042_CTR_KBDINT;
    let mut param = [*ctr, 0, 0, 0];
    if i8042_command::<O>(&mut param, I8042_CMD_CTL_WCTR) != 0 {
        *ctr &= !I8042_CTR_KBDINT;
        *ctr |= I8042_CTR_KBDDIS;
        push_evt(I8042Event::ErrEnablePort { kbd: true });
        return EIO;
    }
    0
}

/// `i8042_enable_aux_port` (:636-651).
fn enable_aux_port<O: ChipOps>() -> i32 {
    let ctr = unsafe { &mut (*core::ptr::addr_of_mut!(I8042)).ctr };
    *ctr &= !I8042_CTR_AUXDIS;
    *ctr |= I8042_CTR_AUXINT;
    let mut param = [*ctr, 0, 0, 0];
    if i8042_command::<O>(&mut param, I8042_CMD_CTL_WCTR) != 0 {
        *ctr &= !I8042_CTR_AUXINT;
        *ctr |= I8042_CTR_AUXDIS;
        push_evt(I8042Event::ErrEnablePort { kbd: false });
        return EIO;
    }
    0
}

/// `i8042_toggle_aux` (:758-780): enable/disable command + the
/// CTR-readback retry loop (100 × udelay(50) — the pacing count
/// is kept, the `udelay` itself is the era's busy-spin).
fn toggle_aux<O: ChipOps>(on: bool) -> i32 {
    let mut param = [0u8; 4];
    if i8042_command::<O>(
        &mut param,
        if on {
            I8042_CMD_AUX_ENABLE
        } else {
            I8042_CMD_AUX_DISABLE
        },
    ) != 0
    {
        return -1;
    }
    for _ in 0..100 {
        O::poll_wait(); // udelay(50) era-pacing stand-in
        let mut param = [0u8; 4];
        if i8042_command::<O>(&mut param, I8042_CMD_CTL_RCTR) != 0 {
            return -1;
        }
        if (param[0] & I8042_CTR_AUXDIS == 0) == on {
            return 0;
        }
    }
    -1
}

/// `i8042_set_mux_mode` (:663-697): the three-byte internal
/// loopback dance. Returns Ok(version) when the mux REPORTS
/// ITSELF (the third byte echoing DIFFERENT from the probe byte);
/// Err when it behaves like plain loopback (the pinned QEMU
/// result: the `a4` echo equals the sent `a4`).
fn set_mux_mode<O: ChipOps>(multiplex: bool) -> Option<u8> {
    let _ = multiplex;
    flush::<O>();

    let mut param = [0xf0u8; 4];
    if i8042_command::<O>(&mut param, I8042_CMD_AUX_LOOP) != 0 || param[0] != 0xf0 {
        return None;
    }
    let mut param = [0x56u8; 4];
    if i8042_command::<O>(&mut param, I8042_CMD_AUX_LOOP) != 0 || param[0] != 0x56 {
        return None;
    }
    let mut param = [0xa4u8; 4];
    if i8042_command::<O>(&mut param, I8042_CMD_AUX_LOOP) != 0 || param[0] == 0xa4 {
        return None;
    }
    if param[0] == 0xac {
        return None; // the USB-legacy v10.12 workaround
    }
    Some(param[0])
}

/// `i8042_check_mux` (:704-725). Ok(true) would mean mux present
/// (out-of-model — the caller must never see it; see below).
fn check_mux<O: ChipOps>() -> bool /*mux found*/ {
    match set_mux_mode::<O>(true) {
        None => false,
        Some(mux_version) => {
            // C prints "Detected active multiplexing controller,
            // rev %d.%d" and flips the chip into mux mode. On
            // this family the contract says unreachable; if the
            // hardware disagrees with the contract, fail loud.
            let _ = mux_version;
            mux_unsupported()
        }
    }
}

/// `i8042_check_aux` (:804-928): the C `goto out` tail (CTR
/// disable, WCTR write — a failure flips retval — then the
/// conditional free_irq) is the single `out` block below; every
/// `goto out` reaches it with the SAME retval semantics as C.
fn check_aux<O: ChipOps>() -> i32 {
    flush::<O>();

    // AUX loopback (the AT-filter leg).
    let mut param = [0x5au8; 4];
    let mut retval = i8042_command::<O>(&mut param, I8042_CMD_AUX_LOOP);
    let mut aux_loop_broken = false;
    if retval != 0 || param[0] != 0x5a {
        // External connection test.
        let mut param = [0u8; 4];
        if i8042_command::<O>(&mut param, I8042_CMD_AUX_TEST) != 0
            || (param[0] != 0 && param[0] != 0xfa && param[0] != 0xff)
        {
            return -1; // C `return -1` (no out legs)
        }
        if retval == 0 {
            aux_loop_broken = true;
        }
    }

    // Bit assignment test.
    if toggle_aux::<O>(false) != 0 {
        push_evt(I8042Event::WarnAuxDisable);
    }
    if toggle_aux::<O>(true) != 0 {
        return -1; // C `return -1`
    }

    // i8042_kbdreset == false (module default): the KBD reset
    // leg is honest-absent (pr_warn + raw 0xff write).

    // i8042_noloop / i8042_bypass_aux_irq_test false; the IRQ
    // delivery test is gated only by aux_loop_broken here.
    let mut irq_registered = false;
    if aux_loop_broken {
        // "Without LOOP command we can't test AUX IRQ delivery.
        // Assume the port is working and hope we are right."
        retval = 0;
    } else if O::request_irq(unsafe { (*core::ptr::addr_of!(I8042)).aux_irq }, true) == 0 {
        // :883-887
        irq_registered = true;
        if enable_aux_port::<O>() == 0 {
            // The delivery test: scoped_guard(spinlock_irqsave,
            // &lock) + init_completion + being_tested + the
            // D3-prefixed a5 echo (`I8042_CMD_AUX_LOOP & 0xf0ff`
            // = send-only 0xd3 a5).
            let tok = O::irq_save();
            unsafe {
                let core = &mut *core::ptr::addr_of_mut!(I8042);
                core.aux_test_complete = false;
                core.irq_being_tested = true;
            }
            let mut param = [0xa5u8; 4];
            retval = command_locked::<O>(&mut param, I8042_CMD_AUX_LOOP & 0xf0ff);
            O::irq_restore(tok);
            if retval == 0 {
                // wait_for_completion_timeout(250ms) == 0 leg:
                let deadline = O::jiffies() + crate::serio::libps2::msecs_to_jiffies(250);
                let mut timed_out = true;
                loop {
                    // SAFETY: the ISR sets this flag (IF-live
                    // window); busy-poll volatile read (C
                    // waitqueue read).
                    let done = unsafe {
                        core::ptr::read_volatile(core::ptr::from_ref(
                            &(*core::ptr::addr_of!(I8042)).aux_test_complete,
                        ))
                    };
                    if done {
                        timed_out = false;
                        break;
                    }
                    if O::jiffies() >= deadline {
                        break;
                    }
                    O::poll_wait();
                }
                if timed_out {
                    flush::<O>(); // get the echo byte out of the
                                  // controller ("otherwise the
                                  // keyboard may not work")
                    retval = -1;
                }
            }
        }
    }

    // out: (:913-927) — disable leg FIRST, then the conditional
    // free_irq, in the C order.
    if out_aux_disable::<O>() != 0 {
        retval = -1;
    }
    if irq_registered {
        O::free_irq(unsafe { (*core::ptr::addr_of!(I8042)).aux_irq });
    }
    retval
}

/// The `out:` disable leg of check_aux (:919-923); returns the
/// CTR-write error (the `retval = -1` flip input).
fn out_aux_disable<O: ChipOps>() -> i32 {
    // SAFETY: process context (probe); ctr is the driver shadow.
    let ctr = unsafe { &mut (*core::ptr::addr_of_mut!(I8042)).ctr };
    *ctr |= I8042_CTR_AUXDIS;
    *ctr &= !I8042_CTR_AUXINT;
    let mut param = [*ctr, 0, 0, 0];
    i8042_command::<O>(&mut param, I8042_CMD_CTL_WCTR)
}

/// `i8042_controller_check` (:931-938) — the presence probe (runs
/// in the `i8042_init` cell, before `present` is set).
pub fn controller_check<O: ChipOps>() -> i32 {
    if flush::<O>() != 0 {
        return ENODEV; // pr_info "No controller found"
    }
    0
}

/// `i8042_controller_selftest` (:940-975) — boot-dead under
/// `i8042_reset = RESET_ON_S2RAM` (kept for the resume/shutdown
/// consumers; returns the C codes).
pub fn controller_selftest<O: ChipOps>() -> i32 {
    let mut i = 0;
    loop {
        let mut param = [0u8; 4];
        if i8042_command::<O>(&mut param, I8042_CMD_CTL_TEST) != 0 {
            return ENODEV; // pr_err "i8042 controller selftest timeout"
        }
        if param[0] == I8042_RET_CTL_TEST {
            return 0;
        }
        O::sleep_ms(50); // msleep(50)
        i += 1;
        if i > 5 {
            // CONFIG_X86 leg: give up, continue anyway.
            return 0;
        }
    }
}

/// `i8042_controller_init` (:983-1064).
fn controller_init<O: ChipOps>() -> i32 {
    let mut ctr = [0u8; 2];
    let mut n = 0usize;
    loop {
        if n >= 10 {
            return EIO; // "Unable to get stable CTR read"
        }
        if n != 0 {
            O::poll_wait(); // udelay(50)
        }
        let mut param = [0u8; 4];
        if i8042_command::<O>(&mut param, I8042_CMD_CTL_RCTR) != 0 {
            return EIO; // "Can't read CTR while initializing i8042"
        }
        ctr[n % 2] = param[0];
        n += 1;
        if n >= 2 && ctr[0] == ctr[1] {
            break;
        }
    }

    unsafe {
        let core = &mut *core::ptr::addr_of_mut!(I8042);
        core.initial_ctr = ctr[0];
        core.ctr = ctr[0];
    }

    // Disable the keyboard interface and interrupt.
    let ctr = unsafe { &mut (*core::ptr::addr_of_mut!(I8042)).ctr };
    *ctr |= I8042_CTR_KBDDIS;
    *ctr &= !I8042_CTR_KBDINT;

    // Keylock.
    {
        let tok = O::irq_save(); // scoped_guard(spinlock_irqsave)
        let locked = read_status::<O>() & I8042_STR_KEYLOCK != 0;
        O::irq_restore(tok);
        if !locked {
            // i8042_unlock=false → the warning leg (else the
            // IGNKEYLOCK bit would be set).
            push_evt(I8042Event::WarnKeylock);
        }
    }

    // "configured into nontranslated mode by the BIOS" → direct.
    if *ctr & I8042_CTR_XLATE == 0 {
        unsafe {
            (*core::ptr::addr_of_mut!(I8042)).direct = true;
        }
    }
    if unsafe { (*core::ptr::addr_of!(I8042)).direct } {
        *ctr &= !I8042_CTR_XLATE;
    }

    let ctr = unsafe { (*core::ptr::addr_of!(I8042)).ctr };
    let mut param = [ctr, 0, 0, 0];
    if i8042_command::<O>(&mut param, I8042_CMD_CTL_WCTR) != 0 {
        return EIO; // "Can't write CTR while initializing i8042"
    }

    flush::<O>();
    0
}

/// `i8042_create_kbd_port` (:1300-1337) — the bus-side port
/// creation (the `i8042_start` exists-leg runs at register time).
fn create_kbd_port(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    parent: Did,
) -> Result<(), i32> {
    let direct = unsafe { (*core::ptr::addr_of!(I8042)).direct };
    let id = SerioId {
        // :1330 `serio->id.type = i8042_direct ? SERIO_8042 : SERIO_8042_XL`
        ty: if direct {
            bus::SERIO_8042
        } else {
            bus::SERIO_8042_XL
        },
        proto: 0,
        id: 0,
        extra: 0,
    };
    let idx = bus::create_port(
        model,
        tab,
        parent,
        id,
        b"i8042 KBD port", // :1339 strscpy(serio->name, "i8042 KBD port")
        I8042_KBD_PHYS_DESC,
        // :1341 strscpy(serio->firmware_id, i8042_kbd_firmware_id)
        &unsafe { (*core::ptr::addr_of!(I8042)).kbd_firmware }
            [..unsafe { (*core::ptr::addr_of!(I8042)).kbd_fw_len }],
        I8042_KBD_PORT_NO,
        true, // :1331 serio->write = i8042_kbd_write (dumbkbd=false)
        true, // :1334 serio->close = i8042_port_close
    )?; // the -ENOMEM legs carry through
    unsafe {
        let core = &mut *core::ptr::addr_of_mut!(I8042);
        core.ports[I8042_KBD_PORT_NO].serio = idx;
        core.ports[I8042_KBD_PORT_NO].irq = core.kbd_irq;
    }
    Ok(())
}

fn free_kbd_port() {
    unsafe {
        (*core::ptr::addr_of_mut!(I8042)).ports[I8042_KBD_PORT_NO].serio = usize::MAX;
    }
}

/// `i8042_create_aux_port(idx)` (:1342-1382). `idx < 0` is the
/// legacy port (`port->mux = -1`, direct AUX_SEND writes); the
/// mux-port creation (`idx >= 0`, mux_cmd 0xd4+2*idx) is the
/// fail-loud out-of-model leg (setup_aux docs).
fn create_aux_port(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    parent: Did,
    mux: i32,
) -> Result<(), i32> {
    if mux >= 0 {
        mux_unsupported();
    }
    let id = SerioId {
        ty: bus::SERIO_8042, // :1351
        proto: 0,
        id: 0,
        extra: 0,
    };
    let idx = bus::create_port(
        model,
        tab,
        parent,
        id,
        b"i8042 AUX port",
        I8042_AUX_PHYS_DESC,
        // :1371 strscpy(serio->firmware_id, i8042_aux_firmware_id)
        &unsafe { (*core::ptr::addr_of!(I8042)).aux_firmware }
            [..unsafe { (*core::ptr::addr_of!(I8042)).aux_fw_len }],
        I8042_AUX_PORT_NO,
        true, // :1352 serio->write = i8042_aux_write
        true, // :1369 serio->close = i8042_port_close (idx < 0)
    )?; // the -ENOMEM legs carry through
        // SAFETY: process context port table.
    unsafe {
        let core = &mut *core::ptr::addr_of_mut!(I8042);
        core.ports[I8042_AUX_PORT_NO].serio = idx;
        core.ports[I8042_AUX_PORT_NO].irq = core.aux_irq;
        core.ports[I8042_AUX_PORT_NO].mux = -1;
    }
    Ok(())
}

fn free_aux_ports() {
    unsafe {
        (*core::ptr::addr_of_mut!(I8042)).ports[I8042_AUX_PORT_NO].serio = usize::MAX;
    }
}

/// `i8042_register_ports` (:1404-1421): the `serio:` prints in
/// port order (KBD i=0 first), then `serio_register_port` — the
/// `serio_add_port` order is `serio->start` (i8042_start, the
/// `exists` leg) BEFORE `device_add` (serio.c:507-511); the
/// sync-registered model of the async queue is the bus module
/// docs' recorded deviation.
fn register_ports<O: ChipOps>(model: &mut DeviceModel, tab: &mut KobjectTable) {
    for i in 0..2 {
        let port_idx = unsafe { (*core::ptr::addr_of!(I8042)).ports[i].serio };
        if port_idx == usize::MAX {
            continue;
        }
        let (name, name_len, irq) = {
            let p = bus::serio_port(port_idx).expect("created port present");
            (p.name, p.name_len, unsafe {
                (*core::ptr::addr_of!(I8042)).ports[i].irq
            })
        };
        push_evt(I8042Event::SerioPort {
            name,
            name_len,
            irq,
        });

        // i8042_start (:421-438): `port->exists = true` under the
        // lock (the wakeup/s2idle legs are PM-era honest absence;
        // pm_suspend_default_s2idle is false in this era).
        let tok = O::irq_save();
        // SAFETY: file-scope port table; the ISR reads `exists`
        // only under the same mask (the era lock mapping).
        unsafe {
            (*core::ptr::addr_of_mut!(I8042)).ports[i].exists = true;
        }
        O::irq_restore(tok);

        // serio_add_port's device_add (serio.c:511): the autoprobe
        // leg runs through the base dd core (no serio driver is
        // registered yet this early — nothing binds here).
        let err = bus::add_port(model, tab, port_idx);
        if err != 0 {
            // C dev_err "device_add() failed for %s (%s), error:
            // %d" (phys, name) — the name slot renders it.
            push_evt(I8042Event::PortAddFailed {
                name,
                name_len,
                err,
            });
        }
    }
}

/// `i8042_setup_aux` (:1445-1485). The mux-port branch (`idx >=
/// 0`) is the fail-loud out-of-model leg (module docs): the pinned
/// contract's check_mux always fails here, and `i8042_nomux` is
/// false, so the legacy single-AUX-port branch is the live one —
/// if the hardware ever disagrees, `check_mux` hits the sentinel
/// before this function could take the mux branch. C's junction is
/// `i8042_nomux || i8042_check_mux()` where check_mux returns 0 on
/// FOUND (:719-743) — the crate's `check_mux` is the positive-form
/// bool, so the legacy condition is the negation.
fn setup_aux<O: ChipOps>(model: &mut DeviceModel, tab: &mut KobjectTable, parent: Did) -> i32 {
    if check_aux::<O>() != 0 {
        return ENODEV;
    }

    if i8042_nomux() || !check_mux::<O>() {
        if create_aux_port(model, tab, parent, -1).is_err() {
            return ENOMEM; // goto err_free_ports
        }
        // aux_enable = i8042_enable_aux_port
    } else {
        // i8042.c:1459-1466: the four mux ports +
        // i8042_enable_mux_ports — out-of-model (see above).
        mux_unsupported()
    }

    let aux_irq = unsafe { (*core::ptr::addr_of!(I8042)).aux_irq };
    if O::request_irq(aux_irq, false) != 0 {
        free_aux_ports(); // err_free_ports
        return EBUSY;
    }
    if enable_aux_port::<O>() != 0 {
        O::free_irq(aux_irq); // err_free_irq
        free_aux_ports();
        return EIO;
    }
    // SAFETY: process context.
    unsafe {
        (*core::ptr::addr_of_mut!(I8042)).aux_irq_registered = true;
    }
    0
}

/// `i8042_nomux` module parameter (false this era; kept explicit
/// for the branch above).
fn i8042_nomux() -> bool {
    false
}

/// `i8042_setup_kbd` (:1487-1513).
fn setup_kbd<O: ChipOps>(model: &mut DeviceModel, tab: &mut KobjectTable, parent: Did) -> i32 {
    let kbd_irq = unsafe { (*core::ptr::addr_of!(I8042)).kbd_irq };
    if create_kbd_port(model, tab, parent).is_err() {
        return ENOMEM;
    }
    if O::request_irq(kbd_irq, false) != 0 {
        free_kbd_port();
        return EIO;
    }
    if enable_kbd_port::<O>() != 0 {
        O::free_irq(kbd_irq);
        free_kbd_port();
        return EIO;
    }
    unsafe {
        (*core::ptr::addr_of_mut!(I8042)).kbd_irq_registered = true;
    }
    0
}

/// `i8042_port_close` (:381-413): the CTR disable/re-enable pair
/// and the post-drain. Driver `serio_close` legs reach this BEFORE
/// clearing the bus drv slot (serio.c:953-957 order).
pub fn port_close<O: ChipOps>(port_idx: usize) {
    let pd = match bus::serio_port(port_idx) {
        Some(p) => p.port_data,
        None => return,
    };
    let (irq_bit, disable_bit, kbd) = if pd == I8042_AUX_PORT_NO {
        (I8042_CTR_AUXINT, I8042_CTR_AUXDIS, false)
    } else {
        (I8042_CTR_KBDINT, I8042_CTR_KBDDIS, true)
    };
    let ctr = unsafe { &mut (*core::ptr::addr_of_mut!(I8042)).ctr };
    *ctr &= !irq_bit;
    let mut param = [*ctr, 0, 0, 0];
    if i8042_command::<O>(&mut param, I8042_CMD_CTL_WCTR) != 0 {
        push_evt(I8042Event::CtrClose {
            kbd,
            reactivate: false,
        });
    }
    O::poll_wait(); // udelay(50) era pacing
    *ctr &= !disable_bit;
    *ctr |= irq_bit;
    let mut param = [*ctr, 0, 0, 0];
    if i8042_command::<O>(&mut param, I8042_CMD_CTL_WCTR) != 0 {
        push_evt(I8042Event::CtrClose {
            kbd,
            reactivate: true,
        });
    }
    // "See if there is any data appeared while we were messing
    // with port state": i8042_handle_data(0).
    handle_data::<O>();
}

/// `serio_close` (serio.c:952-958) as the i8042 backend executes
/// it: the `serio->close` callback (`i8042_port_close`, present
/// on both era ports) FIRST, then the drv-slot clear. The driver
/// fail paths (atkbd fail3, psmouse err_disconnect) reach this.
///
/// # Safety
/// Process-context driver bind/unbind leg (sequential).
pub fn port_serio_close<O: ChipOps>(port_idx: usize) {
    if let Some(p) = bus::serio_port(port_idx) {
        if p.close_cb {
            port_close::<O>(port_idx);
        }
    }
    bus::close(port_idx);
}

/// `i8042_probe` (:1514-1560) — the ladder over the era's live
/// parameters (module docs). `i8042_reset = ON_S2RAM` → the probe
/// selftest leg is boot-dead; `i8042_dritek` false.
pub fn probe<O: ChipOps>(model: &mut DeviceModel, tab: &mut KobjectTable, parent: Did) -> i32 {
    let err = controller_init::<O>();
    if err != 0 {
        return err;
    }

    if !i8042_noaux() {
        let err = setup_aux::<O>(model, tab, parent);
        if err != 0 && err != ENODEV && err != EBUSY {
            out_fail::<O>(model, tab);
            return err;
        }
    }
    if !i8042_nokbd() {
        let err = setup_kbd::<O>(model, tab, parent);
        if err != 0 {
            out_fail::<O>(model, tab);
            return err;
        }
    }

    register_ports::<O>(model, tab);
    0
}

fn out_fail<O: ChipOps>(_model: &mut DeviceModel, _tab: &mut KobjectTable) {
    // :1551-1555: free aux ports, free irqs, controller_reset.
    free_aux_ports();
    unsafe {
        let core = &mut *core::ptr::addr_of_mut!(I8042);
        if core.aux_irq_registered {
            O::free_irq(core.aux_irq);
            core.aux_irq_registered = false;
        }
        if core.kbd_irq_registered {
            O::free_irq(core.kbd_irq);
            core.kbd_irq_registered = false;
        }
    }
    controller_reset::<O>();
}

/// `i8042_controller_reset(false)` (:1074-1100): the disable-all,
/// mux-off and restore-initial-CTR legs (no `i8042_reset` selftest
/// at s2r_wants_reset=false).
fn controller_reset<O: ChipOps>() {
    flush::<O>();
    let ctr = unsafe { &mut (*core::ptr::addr_of_mut!(I8042)).ctr };
    *ctr |= I8042_CTR_KBDDIS | I8042_CTR_AUXDIS;
    *ctr &= !(I8042_CTR_KBDINT | I8042_CTR_AUXINT);
    let mut param = [*ctr, 0, 0, 0];
    let _ = i8042_command::<O>(&mut param, I8042_CMD_CTL_WCTR); // pr_warn leg recorded
    if unsafe { (*core::ptr::addr_of!(I8042)).mux_present } {
        mux_unsupported();
    }
    let initial = unsafe { (*core::ptr::addr_of!(I8042)).initial_ctr };
    let mut param = [initial, 0, 0, 0];
    let _ = i8042_command::<O>(&mut param, I8042_CMD_CTL_WCTR); // "Can't restore CTR"
}

fn i8042_noaux() -> bool {
    false
}
fn i8042_nokbd() -> bool {
    false
}

/// `i8042_init` (:1605-1640) — the initcall cell body up to the
/// platform probe: platform_init (the payload's PNP scan + the
/// golden L338 print, main.rs), controller_check, `present =
/// true`; the `platform_driver_register`/`platform_device_add`
/// pair runs the `probe` ladder through the base dd core
/// (main.rs wiring), so the crate exposes the two steps.
pub fn init_controller_check<O: ChipOps>() -> i32 {
    let err = controller_check::<O>();
    if err != 0 {
        return err;
    }
    unsafe {
        (*core::ptr::addr_of_mut!(I8042)).present = true;
    }
    0
}

/// DrvTag helper: the i8042 port the drivers bind to records the
/// `driver_bound` mirror (i8042_kbd_bind_notifier — the filter_dbg
/// consumer; state kept).
pub fn mark_driver_bound(port_idx: usize, bound: bool) {
    let pd = match bus::serio_port(port_idx) {
        Some(p) => p.port_data,
        None => return,
    };
    // SAFETY: process-context bind event (the dd-core bind
    // notifier consumer leg).
    unsafe {
        let core = &mut *core::ptr::addr_of_mut!(I8042);
        if let Some(p) = core.ports.get_mut(pd) {
            p.driver_bound = bound;
        }
    }
}

/// Bind one live `serio_driver`'s `DriverType` identity to its
/// `connect` dispatch tag (see `bus::DrvSlot`; called at wiring
/// time, BEFORE `driver_register` — the base dd core's
/// `bus_add_driver` runs `driver_attach` INSIDE
/// `driver_register`).
pub fn bind_serio_driver(ty: &'static base::model::DriverType, tag: DrvTag) -> Result<(), i32> {
    bus::bind_driver(ty, tag)
}

/// `serio_bus.probe = serio_driver_probe` (serio.c:131-142 +
/// :983): resolve the bound driver from the model device
/// (dd-core `device_set_driver` precedes the call), then dispatch
/// to the driver's `connect` leg.
pub fn serio_bus_probe<O: ChipOps>(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    did: base::model::Did,
) -> i32 {
    let vid = match model.dev(did) {
        Some(d) => d.driver,
        None => return -19,
    };
    let dty = match model.drv(vid).and_then(|d| d.ty) {
        Some(t) => t,
        None => return -19,
    };
    let port_idx = match bus::port_of_did(did) {
        Some(i) => i,
        None => return -19,
    };
    match bus::driver_tag(dty) {
        Some(DrvTag::Atkbd) => atkbd::atkbd_connect::<O>(model, tab, port_idx),
        Some(DrvTag::Psmouse) => psmouse_base::psmouse_connect::<O>(model, tab, port_idx),
        Some(DrvTag::None) | None => -19,
    }
}
