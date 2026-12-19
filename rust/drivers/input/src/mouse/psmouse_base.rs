//! `drivers/input/mouse/psmouse-base.c` — the PS/2 mouse core and
//! the standard-protocol detectors (pinned v7.3.9). Design and the
//! pinned QEMU 11.1.4 wire contract: docs/design/f11c-i8042-serio.md
//! and docs/evidence/f11c-qemu-contract-20261219/ (probe8: the full
//! probe ladder ledger; probe9: per-sequence QEMU responses).
//!
//! Leg map: `psmouse_report_standard_buttons/motion/packet`
//! (:123-149), `psmouse_process_byte` (:151-243 — the v7.3.9 base
//! handler has NO per-byte validation; BAD_DATA arrives only from
//! vendor handlers, a pinned-source fact), `__psmouse_set_state`/
//! `psmouse_set_state` (:244-266), `psmouse_handle_byte`
//! (:267-311), `psmouse_handle_oob_data` (:313-335),
//! `psmouse_pre_receive_byte` (:337-365), `psmouse_receive_byte`
//! (:366-427), `psmouse_reset` (:428-444),
//! `psmouse_set_resolution`/`set_rate`/`set_scale`/`poll`
//! (:446-503), `psmouse_check_pnp_id`/`psmouse_matches_pnp_id`
//! (:494-537), the standard detectors `genius_detect` (:539-569),
//! `intellimouse_detect` (:571-602), `im_explorer_detect`
//! (:604-648), `thinking_detect` (:650-682), `ps2bare_detect`
//! (:684-704), `cortron_detect` (:706-717), the protocol table
//! (:719-904), `psmouse_apply_defaults` (:949-981),
//! `psmouse_do_detect`/`psmouse_try_protocol` (:983-1031),
//! `psmouse_extensions` (:1033-1226), `psmouse_probe` (:1228-1262),
//! `psmouse_initialize` (:1264-1277), `psmouse_activate`/
//! `psmouse_deactivate` (:1279-1311), `psmouse_switch_protocol`
//! (:1493-1551), `psmouse_connect` (:1553-1649).
//!
//! # Era parameters (defconfig, no boot params)
//!
//! `psmouse_max_proto = PSMOUSE_AUTO`, `psmouse_rate = 100`,
//! `psmouse_resolution = 200`, `psmouse_resetafter = 5`,
//! `psmouse_resync_time = 0` (the switch_protocol poll gate and
//! the receive-leg idle-resync check are therefore dead),
//! `psmouse_smartscroll = true`, `psmouse_a4tech_2wheels = false`.
//!
//! # Configuration-shaped table
//!
//! The pinned defconfig enables LOGIPS2PP, SYNAPTICS(+SMBUS),
//! CYPRESS, ALPS, LIFEBOOK, TRACKPOINT, FOCALTECH, BYD and omits
//! TOUCHKIT, ELANTECH(+SMBUS), SENTELIC(FSP) and VMMOUSE: those
//! five entries are NOT in `psmouse_protocols[]` (Kconfig #ifdefs),
//! so `psmouse_try_protocol` returns false at the table lookup
//! WITHOUT applying defaults or touching the wire (`__psmouse_
//! protocol_by_type` -> NULL). BYD and CORTRON are in the table
//! but `psmouse_extensions` never reaches them (sysfs-forced
//! protocols); their records live in the vendor modules.
//!
//! # State layout
//!
//! Like atkbd, the embedded `ps2dev` lives in the separate
//! [`PSMOUSE_PS2`] static (Rust aliasing split: the command engine
//! borrows `Ps2Dev`, the receive leg the `Psmouse` record). The
//! input device slot lives in the crate's bound [`crate::InputCore`].
//!
//! # Recorded obligations (docs/inventory/08-functional-obligations)
//!
//! - `psmouse_resync` (the resync WORK, :1313-1406): the two
//!   `schedule_work` triggers in the receive leg are counted
//!   (`resync_sched`); the work body needs the resync timer
//!   era (resync_time=0 this era — the triggers are also gated
//!   by packet desync, which the differential tests exercise as
//!   counted).
//! - The vendor `*_init` bodies (synaptics/alps/cypress/…):
//!   fail-loud sentinels in the vendor modules — unreachable when
//!   the pinned QEMU contract shows every vendor DETECT failing.
//! - The `set_rate`/`set_resolution`/`set_scale`/`poll`/
//!   `protocol_handler` FN-POINTER fields: modeled by the base
//!   implementations (vendor overrides only ever installed by
//!   vendor inits — all unreachable, see above). The disconnect/
//!   cleanup/reconnect callbacks are later-era legs (recorded).

use super::super::{
    input_report_key, input_report_rel, input_set_capability, input_sync, set_bit, BTN_EXTRA,
    BTN_LEFT, BTN_MIDDLE, BTN_RIGHT, BTN_SIDE, EV_KEY, EV_REL, INPUT_PROP_POINTER, REL_HWHEEL,
    REL_WHEEL, REL_X, REL_Y,
};
use crate::serio::bus::{self, DrvTag, SERIO_PS_PSTHRU};
use crate::serio::i8042;
use crate::serio::libps2::{self, Disposition, Ps2Dev};
use crate::ChipOps;
use base::model::DeviceModel;
use kobject::KobjectTable;

/// `PSMOUSE_CMD_*` (psmouse.h:9-24).
pub const PSMOUSE_CMD_SETSCALE11: u32 = 0x00e6;
pub const PSMOUSE_CMD_SETSCALE21: u32 = 0x00e7;
pub const PSMOUSE_CMD_SETRES: u32 = 0x10e8;
pub const PSMOUSE_CMD_GETINFO: u32 = 0x03e9;
pub const PSMOUSE_CMD_SETSTREAM: u32 = 0x00ea;
pub const PSMOUSE_CMD_SETPOLL: u32 = 0x00f0;
pub const PSMOUSE_CMD_RESET_WRAP: u32 = 0x00ec;
pub const PSMOUSE_CMD_GETID: u32 = 0x02f2;
pub const PSMOUSE_CMD_SETRATE: u32 = 0x10f3;
pub const PSMOUSE_CMD_ENABLE: u32 = 0x00f4;
pub const PSMOUSE_CMD_DISABLE: u32 = 0x00f5;
pub const PSMOUSE_CMD_RESET_DIS: u32 = 0x00f6;
pub const PSMOUSE_CMD_RESET_BAT: u32 = 0x02ff;

/// `PSMOUSE_RET_*` (psmouse.h:26-29).
pub const PSMOUSE_RET_BAT: u8 = 0xaa;
pub const PSMOUSE_RET_ID: u8 = 0x00;
pub const PSMOUSE_RET_ACK: u8 = 0xfa;
pub const PSMOUSE_RET_NAK: u8 = 0xfe;

/// `enum psmouse_state` (psmouse.h:31-37) — order load-bearing
/// (`state <= PSMOUSE_RESYNCING` return in the receive leg).
pub const PSMOUSE_IGNORE: u8 = 0;
pub const PSMOUSE_INITIALIZING: u8 = 1;
pub const PSMOUSE_RESYNCING: u8 = 2;
pub const PSMOUSE_CMD_MODE: u8 = 3;
pub const PSMOUSE_ACTIVATED: u8 = 4;

/// `enum psmouse_type` (psmouse.h:46-70) — ordinals are the
/// `input_dev->id.product` values (userspace ABI), preserved.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[repr(u32)]
pub enum Proto {
    None = 0,
    Ps2 = 1,
    Ps2pp = 2,
    Thinkps = 3,
    Genps = 4,
    Imps = 5,
    Imex = 6,
    Synaptics = 7,
    Alps = 8,
    Lifebook = 9,
    Trackpoint = 10,
    TouchkitPs2 = 11,
    Cortron = 12,
    Hgpk = 13,
    Elantech = 14,
    Fsp = 15,
    SynapticsRelative = 16,
    Cypress = 17,
    Focaltech = 18,
    Vmmouse = 19,
    Byd = 20,
    SynapticsSmbus = 21,
    ElantechSmbus = 22,
    Auto = 23,
}

impl Proto {
    /// The `enum psmouse_type` ordinal (the `id.product` encoding
    /// and the C `int` returned by `synaptics_init`).
    pub const fn from_ord(v: u32) -> Option<Proto> {
        match v {
            0 => Some(Proto::None),
            1 => Some(Proto::Ps2),
            2 => Some(Proto::Ps2pp),
            3 => Some(Proto::Thinkps),
            4 => Some(Proto::Genps),
            5 => Some(Proto::Imps),
            6 => Some(Proto::Imex),
            7 => Some(Proto::Synaptics),
            8 => Some(Proto::Alps),
            9 => Some(Proto::Lifebook),
            10 => Some(Proto::Trackpoint),
            11 => Some(Proto::TouchkitPs2),
            12 => Some(Proto::Cortron),
            13 => Some(Proto::Hgpk),
            14 => Some(Proto::Elantech),
            15 => Some(Proto::Fsp),
            16 => Some(Proto::SynapticsRelative),
            17 => Some(Proto::Cypress),
            18 => Some(Proto::Focaltech),
            19 => Some(Proto::Vmmouse),
            20 => Some(Proto::Byd),
            21 => Some(Proto::SynapticsSmbus),
            22 => Some(Proto::ElantechSmbus),
            23 => Some(Proto::Auto),
            _ => None,
        }
    }
}

/// `enum psmouse_scale` (psmouse.h:41-44).
pub const PSMOUSE_SCALE11: bool = false;
pub const PSMOUSE_SCALE21: bool = true;

/// One `struct psmouse_protocol` row (the era's config-shaped
/// table). `detect`/`init` dispatch by type in the ladder
/// (Rust: `match`, C: fn pointers — same call graph).
pub struct ProtoMeta {
    pub ty: Proto,
    pub maxproto: bool,
    pub ignore_parity: bool,
    pub try_passthru: bool,
    pub smbus_companion: bool,
    /// `proto->init` != NULL (`psmouse_try_protocol` :1013).
    pub init_fn: bool,
    pub name: &'static [u8],
}

/// `psmouse_protocols[]` (:719-904) as the pinned .config builds
/// it (touchkit/elantech/elantech-smbus/fsp/vmmouse ABSENT; the
/// order matches the upstream table for `__psmouse_protocol_by_
/// type`). SYNAPTICS_RELATIVE/SYNAPTICS_SMBUS share the synaptics
/// detect (`synaptics_detect`), never tried standalone this era.
pub const TABLE: &[ProtoMeta] = &[
    ProtoMeta {
        ty: Proto::Ps2,
        maxproto: true,
        ignore_parity: true,
        try_passthru: true,
        smbus_companion: false,
        init_fn: false,
        name: b"PS/2",
    },
    ProtoMeta {
        ty: Proto::Ps2pp,
        maxproto: false,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: false,
        init_fn: false,
        name: b"PS2++",
    },
    ProtoMeta {
        ty: Proto::Thinkps,
        maxproto: false,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: false,
        init_fn: false,
        name: b"ThinkPS/2",
    },
    ProtoMeta {
        ty: Proto::Cypress,
        maxproto: false,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: false,
        init_fn: true,
        name: b"CyPS/2",
    },
    ProtoMeta {
        ty: Proto::Genps,
        maxproto: false,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: false,
        init_fn: false,
        name: b"GenPS/2",
    },
    ProtoMeta {
        ty: Proto::Imps,
        maxproto: true,
        ignore_parity: true,
        try_passthru: true,
        smbus_companion: false,
        init_fn: false,
        name: b"ImPS/2",
    },
    ProtoMeta {
        ty: Proto::Imex,
        maxproto: true,
        ignore_parity: true,
        try_passthru: true,
        smbus_companion: false,
        init_fn: false,
        name: b"ImExPS/2",
    },
    ProtoMeta {
        ty: Proto::Synaptics,
        maxproto: false,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: false,
        init_fn: true,
        name: b"SynPS/2",
    },
    ProtoMeta {
        ty: Proto::SynapticsRelative,
        maxproto: false,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: false,
        init_fn: true,
        name: b"SynRelPS/2",
    },
    ProtoMeta {
        ty: Proto::SynapticsSmbus,
        maxproto: false,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: true,
        init_fn: true,
        name: b"SynSMBus",
    },
    ProtoMeta {
        ty: Proto::Alps,
        maxproto: false,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: false,
        init_fn: true,
        name: b"AlpsPS/2",
    },
    ProtoMeta {
        ty: Proto::Lifebook,
        maxproto: false,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: false,
        init_fn: true,
        name: b"LBPS/2",
    },
    ProtoMeta {
        ty: Proto::Trackpoint,
        maxproto: false,
        ignore_parity: false,
        try_passthru: true,
        smbus_companion: false,
        init_fn: false,
        name: b"TPPS/2",
    },
    ProtoMeta {
        ty: Proto::Cortron,
        maxproto: false,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: false,
        init_fn: false,
        name: b"CortronPS/2",
    },
    ProtoMeta {
        ty: Proto::Focaltech,
        maxproto: false,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: false,
        init_fn: true,
        name: b"FocalTechPS/2",
    },
    ProtoMeta {
        ty: Proto::Byd,
        maxproto: false,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: false,
        init_fn: true,
        name: b"BYDPS/2",
    },
    ProtoMeta {
        ty: Proto::Auto,
        maxproto: true,
        ignore_parity: false,
        try_passthru: false,
        smbus_companion: false,
        init_fn: false,
        name: b"auto",
    },
];

/// `__psmouse_protocol_by_type` (:906-915).
pub fn proto_by_type(ty: Proto) -> Option<&'static ProtoMeta> {
    TABLE.iter().find(|p| p.ty == ty)
}

/// `psmouse_protocol_by_type` (:917-927): the `WARN_ON(1)` +
/// `&psmouse_protocols[0]` fallback.
fn protocol_by_type(ty: Proto) -> &'static ProtoMeta {
    match proto_by_type(ty) {
        Some(p) => p,
        // The C WARN_ON is a console splat; the fallback is the
        // PS/2 row (table entry 0). A missing type would be an
        // era-impossible extension return — render the warn
        // event, then follow C.
        None => {
            push_evt(PsmouseEvent::WarnByType { ty: ty as u32 });
            &TABLE[0]
        }
    }
}

/// The console-visible texts of the live legs (psmouse_* print
/// macros; a failing leg can never print NOTHING).
#[derive(Clone, Copy)]
pub enum PsmouseEvent {
    /// `psmouse_warn "%s at %s lost sync at byte %d"` (handle_byte).
    LostSync { byte: u8 },
    /// `psmouse_notice "issuing reconnect request"` (handle_byte).
    ReconnectRequest,
    /// `psmouse_notice "%s at %s - driver resynced."` (handle_byte).
    DriverResynced,
    /// `psmouse_warn "bad data from KBC -%s%s"` (pre_receive).
    BadKbcData { timeout: bool, parity: bool },
    /// `psmouse_warn "unknown OOB_DATA type: 0x%02x"`.
    UnknownOob { ty: u8 },
    /// `psmouse_info "%s at %s lost synchronization, throwing %d
    /// bytes away."` (receive_byte).
    LostSynchronization { bytes: u8 },
    /// `psmouse_warn "Failed to reset mouse on %s: %d"` (probe).
    WarnResetMouse { err: i32 },
    /// `psmouse_warn "Failed to enable mouse on %s"` (activate).
    WarnEnableMouse,
    /// `psmouse_warn "Failed to deactivate mouse on %s: %d"`
    /// (deactivate).
    WarnDeactivateMouse { err: i32 },
    /// `WARN_ON(1)` of `psmouse_protocol_by_type` (era-impossible
    /// return types; never observed on the pinned contract).
    WarnByType { ty: u32 },
    /// `psmouse_warn "Detected unknown Logitech mouse model %d"`
    /// (ps2pp_detect, logips2pp.c).
    Ps2ppUnknownModel { model: u8 },
    /// `psmouse_warn "Unsupported ALPS V9 touchpad: E7=%3ph,
    /// EC=%3ph"` (alps_identify, alps.c).
    AlpsUnsupportedV9 { e7: [u8; 3], ec: [u8; 3] },
}

/// One `struct psmouse` (minus `ps2dev` — module docs; the
/// `private`/callback fields belong to the vendor-init bodies, all
/// unreachable this era — see the Recorded obligations).
#[derive(Clone, Copy)]
pub struct Psmouse {
    pub used: bool,
    /// `psmouse->ps2dev.serio` (crate port index).
    pub serio_port: usize,
    /// `psmouse->dev` (crate input slot).
    pub input_idx: usize,
    /// `psmouse->state` (`enum psmouse_state`).
    pub state: u8,
    /// `psmouse->protocol->type` (the selected row).
    pub protocol: Proto,
    pub model: u32,
    pub packet: [u8; 8],
    pub badbyte: u8,
    pub pktcnt: usize,
    pub pktsize: usize,
    pub oob_data_type: u8,
    pub extra_buttons: u8,
    pub rate: u32,
    pub resolution: u32,
    pub resetafter: u32,
    pub resync_time: u32,
    pub smartscroll: bool,
    pub out_of_sync_cnt: u64,
    pub num_resyncs: u64,
    /// `schedule_work(&resync_work)` count (module docs).
    pub resync_sched: u64,
    pub last: u64,
    /// `psmouse->vendor` / `psmouse->name` (copied from the
    /// literals the detectors assign).
    pub vendor: [u8; 24],
    pub vendor_len: usize,
    pub name: [u8; 32],
    pub name_len: usize,
    /// `pswitch_protocol`'s `snprintf(devname, "%s %s %s")`.
    pub devname: [u8; 64],
    pub devname_len: usize,
    /// `psmouse->phys` (`"%s/input0"`).
    pub phys: [u8; 32],
    pub phys_len: usize,
}

const NO_PSMOUSE: Psmouse = Psmouse {
    used: false,
    serio_port: usize::MAX,
    input_idx: usize::MAX,
    state: PSMOUSE_IGNORE,
    protocol: Proto::Ps2,
    model: 0,
    packet: [0; 8],
    badbyte: 0,
    pktcnt: 0,
    pktsize: 3,
    oob_data_type: 0,
    extra_buttons: 0,
    rate: 0,
    resolution: 0,
    resetafter: 0,
    resync_time: 0,
    smartscroll: false,
    out_of_sync_cnt: 0,
    num_resyncs: 0,
    resync_sched: 0,
    last: 0,
    vendor: [0; 24],
    vendor_len: 0,
    name: [0; 32],
    name_len: 0,
    devname: [0; 64],
    devname_len: 0,
    phys: [0; 32],
    phys_len: 0,
};

const NO_PS2: Ps2Dev = Ps2Dev {
    flags: 0,
    cmdbuf: [0; 8],
    cmdcnt: 0,
    nak: 0,
    serio_port: usize::MAX,
};

/// The `psmouse-base.c` file-scope instance table + the warning
/// queue (renderer in the payload; two ports is the era ceiling:
/// the single legacy AUX — the atkbd-attempted port).
pub static mut PSMOUSE: [Psmouse; 2] = [NO_PSMOUSE; 2];
pub static mut PSMOUSE_PS2: [Ps2Dev; 2] = [NO_PS2; 2];
pub static mut PSMOUSE_EVENTS: [PsmouseEvent; 16] = [PsmouseEvent::ReconnectRequest; 16];
pub static mut PSMOUSE_NEVTS: usize = 0;

pub(super) fn push_evt(e: PsmouseEvent) {
    // SAFETY: event queue discipline as documented on the
    // atkbd/i8042 siblings.
    unsafe {
        if let Some(slot) =
            (*core::ptr::addr_of_mut!(PSMOUSE_EVENTS)).get_mut(*core::ptr::addr_of!(PSMOUSE_NEVTS))
        {
            *slot = e;
            (*core::ptr::addr_of_mut!(PSMOUSE_NEVTS)) += 1;
        } else {
            panic!("psmouse: event overflow");
        }
    }
}

fn slot_of_port(port_idx: usize) -> Option<usize> {
    // SAFETY: boot-era slot table.
    unsafe {
        (*core::ptr::addr_of!(PSMOUSE))
            .iter()
            .position(|p| p.used && p.serio_port == port_idx)
    }
}

pub(super) fn set_str(dst: &mut [u8], len: &mut usize, s: &[u8]) {
    let n = s.len().min(dst.len());
    dst[..n].copy_from_slice(&s[..n]);
    *len = n;
}

fn append_str(dst: &mut [u8], len: &mut usize, s: &[u8]) {
    let n = s.len().min(dst.len() - *len);
    dst[*len..*len + n].copy_from_slice(&s[..n]);
    *len += n;
}

/// The record + its ps2dev, both as `&'static mut` from the
/// parallel statics (disjoint objects — the module aliasing note).
pub(super) fn rec(slot: usize) -> &'static mut Psmouse {
    // SAFETY: boot-era module-global discipline (process legs
    // sequential; ISR legs IF=1).
    unsafe { &mut (*core::ptr::addr_of_mut!(PSMOUSE))[slot] }
}

pub(super) fn dev_of(slot: usize) -> &'static mut Ps2Dev {
    // SAFETY: as [`rec`].
    unsafe { &mut (*core::ptr::addr_of_mut!(PSMOUSE_PS2))[slot] }
}

// =====================================================================
// psmouse_reset / set_resolution / set_rate / set_scale / poll
// =====================================================================

/// `psmouse_reset` (:428-444).
pub fn psmouse_reset<O: ChipOps>(slot: usize) -> i32 {
    let mut param = [0u8; 2];
    if libps2::ps2_command::<O>(dev_of(slot), Some(&mut param), PSMOUSE_CMD_RESET_BAT).is_err() {
        return -5; // the C error passthrough
    }
    if param[0] != PSMOUSE_RET_BAT || param[1] != PSMOUSE_RET_ID {
        return -5; // -EIO
    }
    0
}

/// `psmouse_set_resolution` (:446-460).
pub fn psmouse_set_resolution<O: ChipOps>(slot: usize, resolution: u32) {
    static PARAMS: [u8; 5] = [0, 1, 2, 2, 3];
    let mut resolution = resolution;
    if resolution == 0 || resolution > 200 {
        resolution = 200;
    }
    let p = PARAMS[(resolution / 50) as usize];
    let mut param = [p];
    let _ = libps2::ps2_command::<O>(dev_of(slot), Some(&mut param), PSMOUSE_CMD_SETRES);
    rec(slot).resolution = (25u32) << p;
}

/// `psmouse_set_rate` (:462-476).
pub fn psmouse_set_rate<O: ChipOps>(slot: usize, rate: u32) {
    static RATES: [u32; 8] = [200, 100, 80, 60, 40, 20, 10, 0];
    let mut i = 0usize;
    while RATES[i] > rate {
        i += 1;
    }
    let r = RATES[i] as u8;
    let mut param = [r];
    let _ = libps2::ps2_command::<O>(dev_of(slot), Some(&mut param), PSMOUSE_CMD_SETRATE);
    rec(slot).rate = r as u32;
}

/// `psmouse_set_scale` (:478-486): `scale21` = the `scale ==
/// PSMOUSE_SCALE21` test.
pub fn psmouse_set_scale<O: ChipOps>(slot: usize, scale21: bool) {
    let cmd = if scale21 {
        PSMOUSE_CMD_SETSCALE21
    } else {
        PSMOUSE_CMD_SETSCALE11
    };
    let _ = libps2::ps2_command::<O>(dev_of(slot), None, cmd);
}

/// `psmouse_poll` (:488-492): `PSMOUSE_CMD_POLL | (pktsize << 8)`
/// (0xeb receive pktsize). Dead this era (resync_time=0 gates the
/// only caller) but implemented.
pub fn psmouse_poll<O: ChipOps>(slot: usize) -> i32 {
    let pktsize = rec(slot).pktsize;
    let mut packet = [0u8; 8];
    let cmd = 0x00eb | ((pktsize as u32) << 8);
    match libps2::ps2_command::<O>(dev_of(slot), Some(&mut packet), cmd) {
        Ok(()) => 0,
        Err(e) => e,
    }
}

// =====================================================================
// psmouse_matches_pnp_id
// =====================================================================

/// `psmouse_check_pnp_id` (:494-506): case-insensitive prefix
/// match with `' '`/end boundary.
fn check_pnp_id(token: &[u8], ids: &[&[u8]]) -> bool {
    for id in ids {
        if token.len() < id.len() {
            continue;
        }
        let pref_ok = token[..id.len()]
            .iter()
            .zip(id.iter())
            .all(|(a, b)| a.eq_ignore_ascii_case(b));
        if pref_ok && (token.len() == id.len() || token[id.len()] == b' ') {
            return true;
        }
    }
    false
}

/// `psmouse_matches_pnp_id` (:511-537) over the port's copied
/// `serio->firmware_id` (`"PNP: <id>[ <id>...]"`).
pub fn matches_pnp_id(port_idx: usize, ids: &[&[u8]]) -> bool {
    let port = match bus::serio_port(port_idx) {
        Some(p) => p,
        None => return false,
    };
    let p = &port.firmware[..port.firmware_len];
    if p.len() < 5 || !p[..5].eq_ignore_ascii_case(b"PNP: ") {
        return false;
    }
    let mut rest = &p[5..];
    while !rest.is_empty() {
        // `p = skip_spaces(p); if (!*p) break;`
        rest = match rest.iter().position(|&c| c != b' ') {
            Some(i) => &rest[i..],
            None => break,
        };
        let end = rest.iter().position(|&c| c == b' ').unwrap_or(rest.len());
        if check_pnp_id(&rest[..end], ids) {
            return true;
        }
        rest = &rest[end..];
    }
    false
}

// =====================================================================
// The standard detectors (base-module vendors)
// =====================================================================

pub(super) fn set_keybit(slot: usize, code: u32) {
    let core = crate::input_core();
    let idx = rec(slot).input_idx;
    set_bit(&mut core.devs[idx].keybit, code);
}

pub(super) fn set_relbit(slot: usize, code: u32) {
    let core = crate::input_core();
    let idx = rec(slot).input_idx;
    crate::set_bit(&mut core.devs[idx].relbit, code);
}

/// `genius_detect` (:539-569).
fn genius_detect<O: ChipOps>(slot: usize, set_properties: bool) -> i32 {
    let dev = dev_of(slot);
    let mut param = [0u8; 4];
    param[0] = 3;
    let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRES);
    let _ = libps2::ps2_command::<O>(dev, None, PSMOUSE_CMD_SETSCALE11);
    let _ = libps2::ps2_command::<O>(dev, None, PSMOUSE_CMD_SETSCALE11);
    let _ = libps2::ps2_command::<O>(dev, None, PSMOUSE_CMD_SETSCALE11);
    let mut param = [0u8; 4];
    if libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_GETINFO).is_err() {
        return -5;
    }
    if param[0] != 0x00 || param[1] != 0x33 || param[2] != 0x55 {
        return -19; // -ENODEV
    }
    if set_properties {
        set_keybit(slot, BTN_MIDDLE);
        set_keybit(slot, BTN_EXTRA);
        set_keybit(slot, BTN_SIDE);
        set_relbit(slot, REL_WHEEL);
        let r = rec(slot);
        set_str(&mut r.vendor, &mut r.vendor_len, b"Genius");
        set_str(&mut r.name, &mut r.name_len, b"Mouse");
        r.pktsize = 4;
    }
    0
}

/// `intellimouse_detect` (:571-602).
fn intellimouse_detect<O: ChipOps>(slot: usize, set_properties: bool) -> i32 {
    let dev = dev_of(slot);
    for r in [200u8, 100, 80] {
        let mut param = [r];
        let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRATE);
    }
    let mut param = [0u8; 2];
    if libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_GETID).is_err() {
        return -5;
    }
    if param[0] != 3 {
        return -19;
    }
    if set_properties {
        set_keybit(slot, BTN_MIDDLE);
        set_relbit(slot, REL_WHEEL);
        let r = rec(slot);
        if r.vendor_len == 0 {
            set_str(&mut r.vendor, &mut r.vendor_len, b"Generic");
        }
        if r.name_len == 0 {
            set_str(&mut r.name, &mut r.name_len, b"Wheel Mouse");
        }
        r.pktsize = 4;
    }
    0
}

/// `im_explorer_detect` (:604-648).
fn im_explorer_detect<O: ChipOps>(slot: usize, set_properties: bool) -> i32 {
    // The C leg runs the IMPS magic FIRST (result ignored) — its
    // rate sequence is state for the IMEX triple that follows.
    let _ = intellimouse_detect::<O>(slot, false);
    let dev = dev_of(slot);
    for r in [200u8, 200, 80] {
        let mut param = [r];
        let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRATE);
    }
    let mut param = [0u8; 2];
    if libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_GETID).is_err() {
        return -5;
    }
    if param[0] != 4 {
        return -19;
    }
    // Horizontal-scroll magic (:623-628).
    for r in [200u8, 80, 40] {
        let mut param = [r];
        let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRATE);
    }
    if set_properties {
        set_keybit(slot, BTN_MIDDLE);
        set_relbit(slot, REL_WHEEL);
        set_relbit(slot, REL_HWHEEL);
        set_keybit(slot, BTN_SIDE);
        set_keybit(slot, BTN_EXTRA);
        let r = rec(slot);
        if r.vendor_len == 0 {
            set_str(&mut r.vendor, &mut r.vendor_len, b"Generic");
        }
        if r.name_len == 0 {
            set_str(&mut r.name, &mut r.name_len, b"Explorer Mouse");
        }
        r.pktsize = 4;
    }
    0
}

/// `thinking_detect` (:650-682).
fn thinking_detect<O: ChipOps>(slot: usize, set_properties: bool) -> i32 {
    const SEQ: [u8; 9] = [20, 60, 40, 20, 20, 60, 40, 20, 20];
    let dev = dev_of(slot);
    let mut param = [10u8];
    let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRATE);
    let mut param = [0u8];
    let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRES);
    for r in SEQ {
        let mut param = [r];
        let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRATE);
    }
    let mut param = [0u8; 2];
    if libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_GETID).is_err() {
        return -5;
    }
    if param[0] != 2 {
        return -19;
    }
    if set_properties {
        set_keybit(slot, BTN_MIDDLE);
        set_keybit(slot, BTN_EXTRA);
        let r = rec(slot);
        set_str(&mut r.vendor, &mut r.vendor_len, b"Kensington");
        set_str(&mut r.name, &mut r.name_len, b"ThinkingMouse");
    }
    0
}

/// `ps2bare_detect` (:684-704): always succeeds.
fn ps2bare_detect(slot: usize, set_properties: bool) -> i32 {
    let _ = slot;
    if set_properties {
        let r = rec(slot);
        if r.vendor_len == 0 {
            set_str(&mut r.vendor, &mut r.vendor_len, b"Generic");
        }
        if r.name_len == 0 {
            set_str(&mut r.name, &mut r.name_len, b"Mouse");
        }
        // `input_set_capability(dev, EV_KEY, BTN_MIDDLE)`.
        let core = crate::input_core();
        let idx = r.input_idx;
        input_set_capability(&mut core.devs[idx], EV_KEY, BTN_MIDDLE);
    }
    0
}

/// `cortron_detect` (:706-717) — sysfs-forced protocol (the
/// extensions never try it); implemented for table fidelity.
fn cortron_detect(slot: usize, set_properties: bool) -> i32 {
    let _ = slot;
    if set_properties {
        let r = rec(slot);
        set_str(&mut r.vendor, &mut r.vendor_len, b"Cortron");
        set_str(&mut r.name, &mut r.name_len, b"PS/2 Trackball");
        set_keybit(slot, BTN_MIDDLE);
        set_keybit(slot, BTN_SIDE);
    }
    0
}

/// The `detect` dispatch of a table row (C fn pointer). Vendor
/// rows reach their modules.
fn detect_by_type<O: ChipOps>(ty: Proto, slot: usize, set_properties: bool) -> i32 {
    use super::{alps, cypress_ps2, focaltech, lifebook, logips2pp, synaptics, trackpoint};
    match ty {
        Proto::Ps2 => ps2bare_detect(slot, set_properties),
        Proto::Ps2pp => logips2pp::ps2pp_detect::<O>(slot, set_properties),
        Proto::Thinkps => thinking_detect::<O>(slot, set_properties),
        Proto::Cypress => cypress_ps2::cypress_detect::<O>(slot, set_properties),
        Proto::Genps => genius_detect::<O>(slot, set_properties),
        Proto::Imps => intellimouse_detect::<O>(slot, set_properties),
        Proto::Imex => im_explorer_detect::<O>(slot, set_properties),
        Proto::Synaptics | Proto::SynapticsRelative | Proto::SynapticsSmbus => {
            synaptics::synaptics_detect::<O>(slot, set_properties)
        }
        Proto::Alps => alps::alps_detect::<O>(slot, set_properties),
        Proto::Lifebook => lifebook::lifebook_detect::<O>(slot, set_properties),
        Proto::Trackpoint => trackpoint::trackpoint_detect::<O>(slot, set_properties),
        Proto::Focaltech => focaltech::focaltech_detect::<O>(slot, set_properties),
        Proto::Cortron => cortron_detect(slot, set_properties),
        // BYD is in the table but `psmouse_extensions` never
        // tries it; the sysfs `protocol` writer is a later-era
        // leg. BYD never reaches this dispatch this era.
        _ => {
            unimplemented!(
                "psmouse: protocol {:?} has no era boot-path detect dispatch",
                ty
            )
        }
    }
}

/// The `init` dispatch (`proto->init`, called by `try_protocol`
/// and `switch_protocol`). All vendor inits are the fail-loud
/// sentinels in the vendor modules (module docs: every vendor
/// DETECT fails on the pinned QEMU contract, so these legs only
/// execute on hardware outside the pinned behavior baseline —
/// tracked obligations). `BYD` has a table init (`byd_init`) but
/// `psmouse_extensions` never tries the row; its dispatch lands
/// on the same fail-loud sentinel.
fn init_by_type<O: ChipOps>(ty: Proto, slot: usize) -> i32 {
    use super::{alps, cypress_ps2, focaltech, lifebook, synaptics};
    let _ = slot;
    match ty {
        Proto::Synaptics => synaptics::synaptics_init_absolute::<O>(slot),
        Proto::SynapticsRelative => synaptics::synaptics_init_relative::<O>(slot),
        Proto::SynapticsSmbus => synaptics::synaptics_init_smbus::<O>(slot),
        Proto::Alps => alps::alps_init::<O>(slot),
        Proto::Cypress => cypress_ps2::cypress_init::<O>(slot),
        Proto::Lifebook => lifebook::lifebook_init::<O>(slot),
        Proto::Focaltech => focaltech::focaltech_init::<O>(slot),
        _ => {
            unimplemented!("psmouse: no init for protocol {:?}", ty)
        }
    }
}

// =====================================================================
// apply_defaults / do_detect / try_protocol
// =====================================================================

/// `psmouse_apply_defaults` (:949-981).
pub fn psmouse_apply_defaults(slot: usize) {
    let core = crate::input_core();
    let idx = rec(slot).input_idx;
    for w in core.devs[idx].evbit.iter_mut() {
        *w = 0;
    }
    for w in core.devs[idx].keybit.iter_mut() {
        *w = 0;
    }
    for w in core.devs[idx].relbit.iter_mut() {
        *w = 0;
    }
    for w in core.devs[idx].mscbit.iter_mut() {
        *w = 0;
    }
    for w in core.devs[idx].propbit.iter_mut() {
        *w = 0;
    }
    input_set_capability(&mut core.devs[idx], EV_KEY, BTN_LEFT);
    input_set_capability(&mut core.devs[idx], EV_KEY, BTN_RIGHT);
    input_set_capability(&mut core.devs[idx], EV_REL, REL_X);
    input_set_capability(&mut core.devs[idx], EV_REL, REL_Y);
    set_bit(&mut core.devs[idx].propbit, INPUT_PROP_POINTER);

    let r = rec(slot);
    r.protocol = Proto::Ps2;
    r.pktsize = 3;
    // The C assignments to the set_rate/set_resolution/set_scale/
    // poll/protocol_handler fn pointers map to the base impls
    // directly (module docs); vendor overrides are unreachable.
}

/// `psmouse_do_detect` (:983-996).
fn psmouse_do_detect<O: ChipOps>(
    ty: Proto,
    slot: usize,
    allow_passthrough: bool,
    set_properties: bool,
) -> bool {
    if let Some(p) = bus::serio_port(rec(slot).serio_port) {
        if p.id.ty == SERIO_PS_PSTHRU && !allow_passthrough {
            return false;
        }
    }
    if set_properties {
        psmouse_apply_defaults(slot);
    }
    detect_by_type::<O>(ty, slot, set_properties) == 0
}

/// `psmouse_try_protocol` (:998-1031).
fn psmouse_try_protocol<O: ChipOps>(
    slot: usize,
    ty: Proto,
    max_proto: &mut Proto,
    set_properties: bool,
    init_allowed: bool,
) -> bool {
    let proto = match proto_by_type(ty) {
        Some(p) => p,
        // Config-absent row (touchkit/elantech/fsp/vmmouse): the
        // NULL lookup exit — NO apply_defaults, NO wire traffic.
        None => return false,
    };
    if !psmouse_do_detect::<O>(proto.ty, slot, proto.try_passthru, set_properties) {
        return false;
    }
    // `proto->init` — the table field (:1013).
    if set_properties && proto.init_fn && init_allowed && init_by_type::<O>(ty, slot) != 0 {
        if *max_proto > Proto::Imex {
            *max_proto = Proto::Imex;
        }
        return false;
    }
    true
}

// =====================================================================
// psmouse_extensions
// =====================================================================

/// `psmouse_extensions` (:1033-1226) — the era's ladder (the
/// pinned QEMU contract ends at PSMOUSE_IMEX; design §2.4).
/// `max_proto` is the era's `psmouse_max_proto` (AUTO); the C
/// focaltech leg can lower the GLOBAL — the global is the era
/// constant here, the local lowering is what feeds the rest of
/// the ladder.
fn psmouse_extensions<O: ChipOps>(slot: usize, max_proto: Proto, set_properties: bool) -> Proto {
    use super::{focaltech, synaptics};
    let mut max_proto = max_proto;
    let mut synaptics_hardware = false;

    // FocalTech (pnp-id gated, always safe) (:1038-1058).
    if psmouse_do_detect::<O>(Proto::Focaltech, slot, false, set_properties) {
        if max_proto > Proto::Imex {
            if set_properties {
                if focaltech::focaltech_init::<O>(slot) == 0 {
                    return Proto::Focaltech;
                }
            } else {
                return Proto::Focaltech;
            }
        }
        // "restrict psmouse_max_proto" leg.
        max_proto = Proto::Ps2;
    }

    // LifeBook (DMI-gated) (:1064-1066).
    let init_allowed = max_proto > Proto::Imex;
    if psmouse_try_protocol::<O>(
        slot,
        Proto::Lifebook,
        &mut max_proto,
        set_properties,
        init_allowed,
    ) {
        return Proto::Lifebook;
    }

    // VMMouse (config-absent this era: table-lookup false) (:1068).
    let init_allowed = max_proto > Proto::Imex;
    if psmouse_try_protocol::<O>(
        slot,
        Proto::Vmmouse,
        &mut max_proto,
        set_properties,
        init_allowed,
    ) {
        return Proto::Vmmouse;
    }

    // Kensington ThinkingMouse first (the synaptics probe upsets
    // it) (:1074-1079).
    if max_proto > Proto::Imex
        && psmouse_try_protocol::<O>(slot, Proto::Thinkps, &mut max_proto, set_properties, true)
    {
        return Proto::Thinkps;
    }

    // Synaptics touchpad: detected even beyond the protocol
    // config, for the reset-after-IM probe knowledge (:1086-1116).
    if max_proto > Proto::Ps2
        && psmouse_do_detect::<O>(Proto::Synaptics, slot, false, set_properties)
    {
        synaptics_hardware = true;
        if max_proto > Proto::Imex {
            // CONFIG_MOUSE_PS2_SYNAPTICS/SMBUS are enabled in the
            // pinned config — the config gate is honest-true.
            if !set_properties {
                return Proto::Synaptics;
            }
            // `ret = synaptics_init(psmouse); if (ret >= 0) return
            // ret;` — the C entry returns the selected psmouse_type
            // (SYNAPTICS / SYNAPTICS_SMBUS / SYNAPTICS_RELATIVE).
            let ret = synaptics::synaptics_init::<O>(slot);
            if ret >= 0 {
                match Proto::from_ord(ret as u32) {
                    Some(p) => return p,
                    None => {
                        push_evt(PsmouseEvent::WarnByType { ty: ret as u32 });
                        return Proto::Synaptics; // era-unreachable
                    }
                }
            }
            max_proto = Proto::Imex;
        }
        synaptics::synaptics_reset::<O>(slot);
    }

    // Cypress before FSP (C's comment: FSP upsets Cypress) (:1122-1127).
    if max_proto > Proto::Imex
        && psmouse_try_protocol::<O>(slot, Proto::Cypress, &mut max_proto, set_properties, true)
    {
        return Proto::Cypress;
    }

    // ALPS (with the RESET_DIS preamble) (:1129-1135).
    if max_proto > Proto::Imex {
        let _ = libps2::ps2_command::<O>(dev_of(slot), None, PSMOUSE_CMD_RESET_DIS);
        if psmouse_try_protocol::<O>(slot, Proto::Alps, &mut max_proto, set_properties, true) {
            return Proto::Alps;
        }
    }

    // Elantech (config-absent: table-lookup false) (:1137-1145).
    if max_proto > Proto::Imex
        && psmouse_try_protocol::<O>(slot, Proto::Elantech, &mut max_proto, set_properties, false)
    {
        if !set_properties {
            return Proto::Elantech;
        }
        // `elantech_init` (the SMBus-aware wrapper) — config
        // absent; unreachable.
        unimplemented!("psmouse: elantech init is unreachable with the pinned config")
    }

    if max_proto > Proto::Imex {
        if psmouse_try_protocol::<O>(slot, Proto::Genps, &mut max_proto, set_properties, true) {
            return Proto::Genps;
        }
        if psmouse_try_protocol::<O>(slot, Proto::Ps2pp, &mut max_proto, set_properties, true) {
            return Proto::Ps2pp;
        }
        if psmouse_try_protocol::<O>(
            slot,
            Proto::Trackpoint,
            &mut max_proto,
            set_properties,
            true,
        ) {
            return Proto::Trackpoint;
        }
        if psmouse_try_protocol::<O>(
            slot,
            Proto::TouchkitPs2,
            &mut max_proto,
            set_properties,
            true,
        ) {
            return Proto::TouchkitPs2;
        }
    }

    // FSP (config-absent: table-lookup false) (:1166-1170).
    if max_proto > Proto::Imex
        && psmouse_try_protocol::<O>(slot, Proto::Fsp, &mut max_proto, set_properties, true)
    {
        return Proto::Fsp;
    }

    // Confusion-reset pair (:1176-1181): RESET_DIS, then the full
    // reset (some mice sleep on f6).
    let _ = libps2::ps2_command::<O>(dev_of(slot), None, PSMOUSE_CMD_RESET_DIS);
    psmouse_reset::<O>(slot);

    if max_proto >= Proto::Imex
        && psmouse_try_protocol::<O>(slot, Proto::Imex, &mut max_proto, set_properties, true)
    {
        return Proto::Imex;
    }
    if max_proto >= Proto::Imps
        && psmouse_try_protocol::<O>(slot, Proto::Imps, &mut max_proto, set_properties, true)
    {
        return Proto::Imps;
    }

    // Bare PS/2 fallback (:1197-1199).
    psmouse_try_protocol::<O>(slot, Proto::Ps2, &mut max_proto, set_properties, true);

    if synaptics_hardware {
        // Synaptics hardware that ignored the IM probes gets a
        // final reset (the passthrough-trackstick leg).
        psmouse_reset::<O>(slot);
    }

    Proto::Ps2
}

// =====================================================================
// probe / initialize / activate / deactivate / switch_protocol
// =====================================================================

/// `psmouse_probe` (:1228-1262).
fn psmouse_probe<O: ChipOps>(slot: usize) -> i32 {
    let mut param = [0xa5u8; 2];
    if libps2::ps2_command::<O>(dev_of(slot), Some(&mut param), PSMOUSE_CMD_GETID).is_err() {
        return -5; // the C error passthrough
    }
    if param[0] != 0x00 && param[0] != 0x03 && param[0] != 0x04 && param[0] != 0xff {
        return -19; // -ENODEV
    }
    if libps2::ps2_command::<O>(dev_of(slot), None, PSMOUSE_CMD_RESET_DIS).is_err() {
        push_evt(PsmouseEvent::WarnResetMouse { err: -5 });
    }
    0
}

/// `psmouse_initialize` (:1264-1277). `max_proto` is the era
/// global (AUTO).
fn psmouse_initialize<O: ChipOps>(slot: usize) {
    if Proto::Auto != Proto::Ps2 {
        let r = rec(slot);
        let rate = r.rate;
        let resolution = r.resolution;
        psmouse_set_rate::<O>(slot, rate);
        psmouse_set_resolution::<O>(slot, resolution);
        psmouse_set_scale::<O>(slot, PSMOUSE_SCALE11);
    }
}

/// `psmouse_activate` (:1279-1293).
pub fn psmouse_activate<O: ChipOps>(slot: usize) -> i32 {
    if libps2::ps2_command::<O>(dev_of(slot), None, PSMOUSE_CMD_ENABLE).is_err() {
        push_evt(PsmouseEvent::WarnEnableMouse);
        return -1;
    }
    psmouse_set_state::<O>(slot, PSMOUSE_ACTIVATED);
    0
}

/// `psmouse_deactivate` (:1295-1311).
pub fn psmouse_deactivate<O: ChipOps>(slot: usize) -> i32 {
    if let Err(e) = libps2::ps2_command::<O>(dev_of(slot), None, PSMOUSE_CMD_DISABLE) {
        push_evt(PsmouseEvent::WarnDeactivateMouse { err: e });
        return e;
    }
    psmouse_set_state::<O>(slot, PSMOUSE_CMD_MODE);
    0
}

/// `__psmouse_set_state` (:244-255): set state + reset counters,
/// the ps2dev flags and `last`. Short-borrow style (one static's
/// `&mut` at a time — the parallel-statics discipline).
fn psmouse_set_state_inner(slot: usize, new_state: u8) {
    rec(slot).state = new_state;
    rec(slot).pktcnt = 0;
    rec(slot).out_of_sync_cnt = 0;
    dev_of(slot).flags = 0;
    rec(slot).last = crate::jiffies();
}

/// `psmouse_set_state` (:257-265): the `guard(serio_pause_rx)`
/// mapping (`O::irq_save` pair — the thin-serio pause model).
pub fn psmouse_set_state<O: ChipOps>(slot: usize, new_state: u8) {
    let tok = O::irq_save();
    psmouse_set_state_inner(slot, new_state);
    O::irq_restore(tok);
}

/// `psmouse_switch_protocol` (:1493-1551). `proto = None` = the
/// auto-select leg (the era's path).
fn psmouse_switch_protocol<O: ChipOps>(slot: usize) {
    // C :1500 `input_dev->dev.parent = &serio->dev` — the crate's
    // alloc leg already stored the same parent (identity here).
    // The era calls with `proto = NULL` — only the auto-select
    // branch is reachable (the sysfs-forced leg is a later-era
    // consumer, recorded).
    psmouse_apply_defaults(slot);
    let selected = protocol_by_type(psmouse_extensions::<O>(slot, Proto::Auto, true));
    rec(slot).protocol = selected.ty;

    // The resync-time gates (:1516-1531): the pktsize==3 reset of
    // resync_time (era value already 0) + the initial POLL
    // (`psmouse->poll` — gated dead by resync_time 0; implemented
    // in `psmouse_poll`).
    let r = rec(slot);
    if r.pktsize == 3 {
        r.resync_time = 0;
    }
    if r.resync_time != 0 && psmouse_poll::<O>(slot) != 0 {
        r.resync_time = 0;
    }

    // `snprintf(devname, "%s %s %s", name, vendor, name)` (:1533).
    let r = rec(slot);
    r.devname_len = 0;
    append_str(&mut r.devname, &mut r.devname_len, selected.name);
    append_str(&mut r.devname, &mut r.devname_len, b" ");
    append_str(
        &mut r.devname,
        &mut r.devname_len,
        &r.vendor[..r.vendor_len],
    );
    append_str(&mut r.devname, &mut r.devname_len, b" ");
    append_str(&mut r.devname, &mut r.devname_len, &r.name[..r.name_len]);

    // The input attrs (:1536-1541): name/phys/bustype/vendor/
    // product/version.
    let (devname, dnlen) = (r.devname, r.devname_len);
    let (phys, pl) = (r.phys, r.phys_len);
    let model = r.model;
    let ty = selected.ty as u16;
    let core = crate::input_core();
    let idx = r.input_idx;
    crate::input_set_name(&mut core.devs[idx], &devname[..dnlen]);
    crate::input_set_phys(&mut core.devs[idx], &phys[..pl]);
    core.devs[idx].bustype = crate::BUS_I8042;
    core.devs[idx].vendor = 0x0002;
    core.devs[idx].product = ty;
    core.devs[idx].version = model as u16;
}

// =====================================================================
// psmouse_connect
// =====================================================================

/// `psmouse_connect` (:1553-1649) — the `serio_bus.probe`-driven
/// connect leg for psmouse-bound ports (the pass-through parent
/// legs are an honest absence: no PS_PSTHRU ports this family).
pub fn psmouse_connect<O: ChipOps>(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    port_idx: usize,
) -> i32 {
    let slot = match unsafe {
        (*core::ptr::addr_of_mut!(PSMOUSE))
            .iter()
            .position(|p| !p.used)
    } {
        Some(s) => s,
        None => return -12, // -ENOMEM (kzalloc)
    };
    let port = match bus::serio_port(port_idx) {
        Some(p) => p,
        None => return -19,
    };
    let parent = port.dev;
    let input_idx = match crate::devm_input_allocate_device(crate::input_core(), model, tab, parent)
    {
        Ok(i) => i,
        Err(_) => return -12,
    };

    {
        let r = rec(slot);
        *r = NO_PSMOUSE;
        r.used = true;
        r.serio_port = port_idx;
        r.input_idx = input_idx;
        // `scnprintf(psmouse->phys, "%s/input0", serio->phys)`.
        r.phys_len = 0;
        append_str(&mut r.phys, &mut r.phys_len, &port.phys[..port.phys_len]);
        append_str(&mut r.phys, &mut r.phys_len, b"/input0");
        let dev = dev_of(slot);
        *dev = NO_PS2;
        libps2::ps2_init(dev, port_idx);
    }
    psmouse_set_state::<O>(slot, PSMOUSE_INITIALIZING);

    if bus::open(port_idx, DrvTag::Psmouse).is_err() {
        release_slot(slot);
        return -16;
    }

    if psmouse_probe::<O>(slot) < 0 {
        i8042::port_serio_close::<O>(port_idx); // err_close_serio
        release_slot(slot); // err_clear_drvdata/err_free
        return -19;
    }

    {
        // Era parameters (:1596-1600): rate/resolution/
        // resetafter/resync_time/smartscroll (no pass-through
        // parent: `parent ? 0 : psmouse_resync_time` is the
        // param value).
        let r = rec(slot);
        r.rate = 100; // psmouse_rate
        r.resolution = 200; // psmouse_resolution
        r.resetafter = 5; // psmouse_resetafter
        r.resync_time = 0; // psmouse_resync_time
        r.smartscroll = true; // psmouse_smartscroll
    }

    // `psmouse_switch_protocol(psmouse, NULL)` — C IGNORES the
    // return (the ladder always ends on a selected protocol).
    psmouse_switch_protocol::<O>(slot);

    let smbus_companion = match proto_by_type(rec(slot).protocol) {
        Some(p) => p.smbus_companion,
        None => false,
    };

    if !smbus_companion {
        psmouse_set_state::<O>(slot, PSMOUSE_CMD_MODE);
        psmouse_initialize::<O>(slot);
        if let Err(e) = crate::input_register_device(crate::input_core(), model, tab, input_idx) {
            let _ = e;
            // err_protocol_disconnect: the disconnect callback
            // (None for the standard protocols — era fn-pointer
            // fields) + IGNORE state + close + free.
            psmouse_set_state::<O>(slot, PSMOUSE_IGNORE);
            i8042::port_serio_close::<O>(port_idx);
            release_slot(slot);
            return -12; // the input_register_device error
        }
    } else {
        // The SMBus companion exit (:1622-1625): the PS/2-side
        // device is unregistered (the SMBus part reports). The
        // smbus companion core is a tracked obligation; the IMEX-
        // selected era device never takes this leg.
        crate::input_core().devs[input_idx].used = false;
        crate::input_core().devs[input_idx].registered = false;
    }

    // The SMBus-companion stays-disabled rule: not the era path.
    if !smbus_companion {
        psmouse_activate::<O>(slot);
    }

    // The i8042 driver_bound mirror for this port's bind.
    i8042::mark_driver_bound(port_idx, true);

    0
}

/// err_free: release the psmouse record + its (unregistered)
/// input slot (numbering never rewinds — the golden sequence).
fn release_slot(slot: usize) {
    let input_idx = {
        let r = rec(slot);
        let idx = r.input_idx;
        *r = NO_PSMOUSE;
        dev_of(slot).flags = 0;
        idx
    };
    if input_idx != usize::MAX {
        crate::input_core().devs[input_idx].used = false;
    }
}

// =====================================================================
// The interrupt-path core (pre/receive, handle_byte, process_byte)
// =====================================================================

/// `psmouse_process_byte` (:151-243): the FULL-packet dispatch
/// (the pinned base handler performs no per-byte validation —
/// module docs). Returns the `psmouse_ret_t`: 0 = BAD_DATA,
/// 1 = GOOD_DATA, 2 = FULL_PACKET.
fn psmouse_process_byte(slot: usize) -> i32 {
    let (pktcnt, pktsize) = {
        let r = rec(slot);
        (r.pktcnt, r.pktsize)
    };
    if pktcnt < pktsize {
        return 1;
    }
    let (mut packet, protocol, idx, extra_buttons) = {
        let r = rec(slot);
        (r.packet, r.protocol, r.input_idx, r.extra_buttons)
    };
    let a4tech = false; // psmouse_a4tech_2wheels (era)
    let core = crate::input_core();

    match protocol {
        Proto::Imps => {
            input_report_rel(core, idx, REL_WHEEL, -(packet[3] as i8 as i32));
        }
        Proto::Imex => {
            match packet[3] & 0xC0 {
                0x80 => {
                    // vertical scroll on IntelliMouse Explorer 4.0
                    input_report_rel(core, idx, REL_WHEEL, -sign_extend32(packet[3], 5));
                }
                0x40 => {
                    // horizontal scroll on IntelliMouse Explorer 4.0
                    input_report_rel(core, idx, REL_HWHEEL, -sign_extend32(packet[3], 5));
                }
                _ => {
                    // 0x00 / 0xC0
                    let wheel = sign_extend32(packet[3], 3);
                    if a4tech && wheel.abs() > 1 {
                        input_report_rel(core, idx, REL_HWHEEL, wheel / 2);
                    } else {
                        input_report_rel(core, idx, REL_WHEEL, -wheel);
                    }
                    input_report_key(core, idx, BTN_SIDE, i32::from(packet[3] & (1 << 4) != 0));
                    input_report_key(core, idx, BTN_EXTRA, i32::from(packet[3] & (1 << 5) != 0));
                }
            }
        }
        Proto::Genps => {
            input_report_rel(core, idx, REL_WHEEL, -(packet[3] as i8 as i32));
            input_report_key(core, idx, BTN_SIDE, i32::from(packet[0] & (1 << 6) != 0));
            input_report_key(core, idx, BTN_EXTRA, i32::from(packet[0] & (1 << 7) != 0));
        }
        Proto::Thinkps => {
            input_report_key(core, idx, BTN_EXTRA, i32::from(packet[0] & (1 << 3) != 0));
            // "Without this bit of weirdness moving up gives
            // wildly high Y changes."
            packet[1] |= (packet[0] & 0x40) << 1;
        }
        Proto::Cortron => {
            input_report_key(core, idx, BTN_SIDE, i32::from(packet[0] & (1 << 3) != 0));
            packet[0] |= 1 << 3;
        }
        _ => {}
    }

    // Generic PS/2 report (`packet[0] |= extra_buttons`, then
    // the standard packet, then the sync).
    packet[0] |= extra_buttons;
    psmouse_report_standard_packet(core, idx, packet);
    input_sync(core, idx);
    2
}

/// `sign_extend32` (kernel.h) on a byte at bit `nr`.
fn sign_extend32(v: u8, nr: u32) -> i32 {
    let shift = 31 - nr;
    ((v as u32) << shift) as i32 >> shift
}

/// `psmouse_report_standard_buttons` (:123-128).
fn psmouse_report_standard_buttons(core: &mut crate::InputCore, idx: usize, buttons: u8) {
    input_report_key(core, idx, BTN_LEFT, i32::from(buttons & (1 << 0) != 0));
    input_report_key(core, idx, BTN_MIDDLE, i32::from(buttons & (1 << 2) != 0));
    input_report_key(core, idx, BTN_RIGHT, i32::from(buttons & (1 << 1) != 0));
}

/// `psmouse_report_standard_motion` (:130-139).
fn psmouse_report_standard_motion(core: &mut crate::InputCore, idx: usize, packet: [u8; 8]) {
    let x = if packet[1] != 0 {
        packet[1] as i32 - (((packet[0] as u32) << 4) & 0x100) as i32
    } else {
        0
    };
    let y = if packet[2] != 0 {
        packet[2] as i32 - (((packet[0] as u32) << 3) & 0x100) as i32
    } else {
        0
    };
    input_report_rel(core, idx, REL_X, x);
    input_report_rel(core, idx, REL_Y, -y);
}

/// `psmouse_report_standard_packet` (:141-149).
fn psmouse_report_standard_packet(core: &mut crate::InputCore, idx: usize, packet: [u8; 8]) {
    psmouse_report_standard_buttons(core, idx, packet[0]);
    psmouse_report_standard_motion(core, idx, packet);
}

/// `psmouse_handle_byte` (:267-311). Returns the C -EIO leg
/// (reconnect requested).
fn psmouse_handle_byte(slot: usize) -> bool {
    let rc = psmouse_process_byte(slot);
    match rc {
        0 => {
            // PSMOUSE_BAD_DATA — the base handler never returns
            // it (vendor-handler override: recorded obligation).
            if rec(slot).state == PSMOUSE_ACTIVATED {
                let byte = rec(slot).pktcnt as u8;
                push_evt(PsmouseEvent::LostSync { byte });
                rec(slot).out_of_sync_cnt += 1;
                let oosc = rec(slot).out_of_sync_cnt;
                if oosc == rec(slot).resetafter as u64 {
                    psmouse_set_state_inner(slot, PSMOUSE_IGNORE);
                    push_evt(PsmouseEvent::ReconnectRequest);
                    bus::reconnect();
                    return true; // -EIO
                }
            }
            rec(slot).pktcnt = 0;
        }
        2 => {
            rec(slot).pktcnt = 0;
            if rec(slot).out_of_sync_cnt != 0 {
                rec(slot).out_of_sync_cnt = 0;
                push_evt(PsmouseEvent::DriverResynced);
            }
        }
        _ => {}
    }
    false
}

/// `psmouse_handle_oob_data` (:313-335).
fn psmouse_handle_oob_data(slot: usize, data: u8) {
    let oob = rec(slot).oob_data_type;
    match oob {
        0 => {
            // PSMOUSE_OOB_NONE: the byte IS the oob type.
            rec(slot).oob_data_type = data;
        }
        1 => {
            // PSMOUSE_OOB_EXTRA_BTNS.
            let idx = rec(slot).input_idx;
            let core = crate::input_core();
            psmouse_report_standard_buttons(core, idx, data);
            input_sync(core, idx);
            rec(slot).extra_buttons = data;
            rec(slot).oob_data_type = 0;
        }
        other => {
            push_evt(PsmouseEvent::UnknownOob { ty: other });
            rec(slot).oob_data_type = 0;
        }
    }
}

/// The port's `ps2_interrupt` leg (both psmouse-bound driver
/// bytes): `psmouse_pre_receive_byte` (:337-365) +
/// `psmouse_receive_byte` (:366-427) closures over the statics.
pub fn ps2_interrupt(port_idx: usize, data: u8, flags: u8) {
    let slot = match slot_of_port(port_idx) {
        Some(s) => s,
        None => return,
    };
    let dev = dev_of(slot);
    libps2::ps2_interrupt(
        dev,
        data,
        flags,
        // `psmouse_pre_receive_byte`:
        &mut |_dev: &mut Ps2Dev, data: u8, flags: u8| -> Disposition {
            let state = rec(slot).state;
            if state == PSMOUSE_IGNORE {
                return Disposition::Ignore;
            }
            let ignore_parity = match proto_by_type(rec(slot).protocol) {
                Some(p) => p.ignore_parity,
                None => false,
            };
            if flags & bus::SERIO_TIMEOUT != 0 || (flags & bus::SERIO_PARITY != 0 && !ignore_parity)
            {
                if state == PSMOUSE_ACTIVATED {
                    push_evt(PsmouseEvent::BadKbcData {
                        timeout: flags & bus::SERIO_TIMEOUT != 0,
                        parity: flags & bus::SERIO_PARITY != 0,
                    });
                }
                return Disposition::Error;
            }
            if flags & bus::SERIO_OOB_DATA != 0 {
                psmouse_handle_oob_data(slot, data);
                return Disposition::Ignore;
            }
            Disposition::Process
        },
        // `psmouse_receive_byte`:
        &mut |_dev: &mut Ps2Dev, data: u8| receive_byte(slot, data),
    );
}

/// `psmouse_receive_byte` (:366-427). (The C `pm_wakeup_event` is
/// a PM-era leg — recorded honest absence this era.)
fn receive_byte(slot: usize, data: u8) {
    let now = crate::jiffies();

    // :371 `if (psmouse->state <= PSMOUSE_RESYNCING) return;`
    if rec(slot).state <= PSMOUSE_RESYNCING {
        return;
    }

    // :374-384 mid-packet desynchronization (HZ/2 stale-window).
    let desync = {
        let r = rec(slot);
        r.state == PSMOUSE_ACTIVATED && r.pktcnt != 0 && now > r.last + libps2::HZ / 2
    };
    if desync {
        let bytes = rec(slot).pktcnt as u8;
        push_evt(PsmouseEvent::LostSynchronization { bytes });
        let bad = rec(slot).packet[0];
        rec(slot).badbyte = bad;
        psmouse_set_state_inner(slot, PSMOUSE_RESYNCING);
        // schedule_work(&psmouse->resync_work) — the work body is
        // a recorded obligation (module docs).
        rec(slot).resync_sched += 1;
        return;
    }

    // :386 packet accumulate.
    let pc = rec(slot).pktcnt;
    rec(slot).packet[pc] = data;
    rec(slot).pktcnt = pc + 1;

    // :389-404 new-device announcement check (0xAA 0x00).
    let bat = {
        let r = rec(slot);
        if r.packet[0] == PSMOUSE_RET_BAT && r.pktcnt <= 2 {
            Some(r.pktcnt)
        } else {
            None
        }
    };
    if let Some(pc) = bat {
        if pc == 1 {
            rec(slot).last = now;
            return;
        }
        if rec(slot).packet[1] == PSMOUSE_RET_ID {
            psmouse_set_state_inner(slot, PSMOUSE_IGNORE);
            bus::reconnect();
            return;
        }
        // "Not a new device, try processing first byte normally".
        rec(slot).pktcnt = 1;
        if psmouse_handle_byte(slot) {
            return;
        }
        let pc = rec(slot).pktcnt;
        rec(slot).packet[pc] = data;
        rec(slot).pktcnt = pc + 1;
    }

    // :409-418 idle-resync gate (resync_time=0 era — kept).
    let idle = {
        let r = rec(slot);
        r.state == PSMOUSE_ACTIVATED
            && r.pktcnt == 1
            && r.resync_time != 0
            && now > r.last + (r.resync_time as u64) * libps2::HZ
    };
    if idle {
        let bad = rec(slot).packet[0];
        rec(slot).badbyte = bad;
        psmouse_set_state_inner(slot, PSMOUSE_RESYNCING);
        rec(slot).resync_sched += 1;
        return;
    }

    rec(slot).last = now;
    psmouse_handle_byte(slot);
}

// =====================================================================
// Tests are in the crate's tests/ directory (payload crate
// convention: host cells under `rust/drivers/input/tests/`).
// =====================================================================
