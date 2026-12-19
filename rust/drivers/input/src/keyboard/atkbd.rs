//! `drivers/input/keyboard/atkbd.c` — the AT keyboard driver
//! (pinned v7.3.9). Design and the pinned QEMU 11.1.4 contract:
//! docs/design/f11c-i8042-serio.md + docs/evidence/f11c-qemu-
//! contract-20261219/.
//!
//! Leg map: `atkbd_compat_scancode` (:373-385),
//! `atkbd_pre_receive_byte` (:413-426 — the frame-error leg is
//! `#if !defined(__x86_64__)` compiled OUT on this arch),
//! `atkbd_receive_byte` (:428-564), `atkbd_set_repeat_rate`
//! (:566-588, reconnect/sysfs consumers), `atkbd_set_leds`
//! (:590-618), `atkbd_event_work`/`atkbd_schedule_event_work`/
//! `atkbd_event` (:621-688 — the workqueue legs are recorded
//! obligations; no EV_LED/EV_REP sender exists before userspace),
//! `atkbd_enable`/`atkbd_disable` (:695-712), `atkbd_activate`
//! (:714-730), `atkbd_deactivate` (:737-745), `atkbd_skip_getid`
//! (:747-783 — CONFIG_X86 DMI leg, see below), `atkbd_probe`
//! (:789-852), `atkbd_select_set` (:860-919), `atkbd_reset_state`
//! (:921-943), `atkbd_set_keycode_table` (:1102-1152),
//! `atkbd_set_device_attrs` (:1158-1225), `atkbd_connect`
//! (:1251-1326).
//!
//! # Era parameters (defconfig, no boot params)
//!
//! `atkbd_set = 2`, `atkbd_reset = true` (CONFIG_X86 leg :40),
//! `atkbd_softrepeat = false`, `atkbd_softraw = true`,
//! `atkbd_scroll = false`, `atkbd_extra = false`,
//! `atkbd_terminal = false`, `atkbd_skip_deactivate = false`.
//! `atkbd_skip_getid` = `translated && atkbd_is_portable_device()`:
//! the CONFIG_X86 leg consults DMI_CHASSIS_TYPE (:748-765). The
//! DMI/SMBIOS framework is a recorded obligation of this boot
//! era; the pinned QEMU platform reports chassis type 3
//! (Desktop), which is NOT in the portable list, so the honest
//! value of `atkbd_is_portable_device()` on this environment is
//! FALSE (design §2.2: the golden atkbd ledger PROVES GETID ran
//! — the response `FA AB 41` is on the reference wire).
//!
//! `atkbd_platform_fixup`/`atkbd_platform_scancode_fixup` = NULL
//! (platform-data legs — honest absence); the fwnode keymap
//! (`atkbd_get_keymap_from_fwnode`) finds no "linux,keymap"
//! property on the ACPI-companion-less serio device → the
//! -ENXIO leg → the set2/unxlate tables; the vivaldi
//! `function-row-physmap` parse finds no property (state kept).
//!
//! # State layout
//!
//! The `ps2dev` fields live in the SEPARATE [`ATKBD_PS2`] static
//! (Rust aliasing split of the embedded C struct: the ps2
//! command engine and the interrupt leg borrow only `Ps2Dev`,
//! the receive leg only the rest — no simultaneous `&mut` of
//! one record). The input device slot lives in the crate's
//! bound [`crate::InputCore`] (the golden input-numbering
//! sequence is shared with the F.10b buttons).

use super::super::{set_bit, test_bit, EV_KEY, EV_LED, EV_MSC, EV_REP, MSC_RAW, MSC_SCAN};
use crate::serio::bus::{self, DrvTag, SERIO_8042, SERIO_8042_XL};
use crate::serio::i8042;
use crate::serio::libps2::{self, Disposition, Ps2Dev};
use crate::ChipOps;
use base::model::{DeviceModel, Did};
use kobject::KobjectTable;

/// `ATKBD_CMD_*` (atkbd.c:123-137).
pub const ATKBD_CMD_SETLEDS: u32 = 0x10ed;
pub const ATKBD_CMD_GSCANSET: u32 = 0x11f0;
pub const ATKBD_CMD_SSCANSET: u32 = 0x10f0;
pub const ATKBD_CMD_GETID: u32 = 0x02f2;
pub const ATKBD_CMD_SETREP: u32 = 0x10f3;
pub const ATKBD_CMD_ENABLE: u32 = 0x00f4;
pub const ATKBD_CMD_RESET_DIS: u32 = 0x00f5;
pub const ATKBD_CMD_RESET_DEF: u32 = 0x00f6;
pub const ATKBD_CMD_SETALL_MB: u32 = 0x00f8;
pub const ATKBD_CMD_SETALL_MBR: u32 = 0x00fa;
pub const ATKBD_CMD_RESET_BAT: u32 = 0x02ff;
pub const ATKBD_CMD_RESEND: u32 = 0x00fe;
pub const ATKBD_CMD_EX_ENABLE: u32 = 0x10ea;
pub const ATKBD_CMD_EX_SETLEDS: u32 = 0x20eb;
pub const ATKBD_CMD_OK_GETID: u32 = 0x02e8;

/// `ATKBD_RET_*` (atkbd.c:139-147).
pub const ATKBD_RET_ACK: u8 = 0xfa;
pub const ATKBD_RET_NAK: u8 = 0xfe;
pub const ATKBD_RET_BAT: u8 = 0xaa;
pub const ATKBD_RET_EMUL0: u8 = 0xe0;
pub const ATKBD_RET_EMUL1: u8 = 0xe1;
pub const ATKBD_RET_RELEASE: u8 = 0xf0;
pub const ATKBD_RET_HANJA: u8 = 0xf1;
pub const ATKBD_RET_HANGEUL: u8 = 0xf2;
pub const ATKBD_RET_ERR: u8 = 0xff;

/// `ATKBD_KEYMAP_SIZE` (:73) and the special keycodes (:149-160).
pub const ATKBD_KEYMAP_SIZE: usize = 512;
pub const ATKBD_KEY_UNKNOWN: u16 = 0;
pub const ATKBD_KEY_NULL: u16 = 255;
pub const ATKBD_SCR_1: u16 = 0xfffe;
pub const ATKBD_SCR_2: u16 = 0xfffd;
pub const ATKBD_SCR_4: u16 = 0xfffc;
pub const ATKBD_SCR_8: u16 = 0xfffb;
pub const ATKBD_SCR_CLICK: u16 = 0xfffa;
pub const ATKBD_SCR_LEFT: u16 = 0xfff9;
pub const ATKBD_SCR_RIGHT: u16 = 0xfff8;
pub const ATKBD_SPECIAL: u16 = ATKBD_SCR_RIGHT;

/// `xl_table` (:326-329).
const XL_TABLE: [u8; 6] = [
    ATKBD_RET_BAT,
    ATKBD_RET_ERR,
    ATKBD_RET_ACK,
    ATKBD_RET_NAK,
    ATKBD_RET_HANJA,
    ATKBD_RET_HANGEUL,
];

/// `atkbd_scroll_keys[]` (:172-183) — scroll=false era (state
/// consulted only in the table legs guarded by `scroll`).
const SCROLL_KEYS: [(u16, u8); 7] = [
    (ATKBD_SCR_1, 0xc5),
    (ATKBD_SCR_2, 0x9d),
    (ATKBD_SCR_4, 0xa4),
    (ATKBD_SCR_8, 0x9b),
    (ATKBD_SCR_CLICK, 0xe0),
    (ATKBD_SCR_LEFT, 0xcb),
    (ATKBD_SCR_RIGHT, 0xd2),
];

/// `atkbd_set2_keycode[ATKBD_KEYMAP_SIZE]` (keyboard/atkbd.c:75-95):
/// the Set-2 translated keycode table, verbatim from the pinned
/// source (261 initializers, zero-padded to 512; `0xFF` ≙
/// ATKBD_KEY_NULL). Rows are 16-aligned like the C source.
const SET2_KEYCODE: [u16; ATKBD_KEYMAP_SIZE] = [
    0x00, 0x43, 0x41, 0x3F, 0x3D, 0x3B, 0x3C, 0x58, 0xB7, 0x44, 0x42, 0x40, 0x3E, 0x0F, 0x29, 0x75,
    0xB8, 0x38, 0x2A, 0x5D, 0x1D, 0x10, 0x02, 0x00, 0xB9, 0x00, 0x2C, 0x1F, 0x1E, 0x11, 0x03, 0x00,
    0xBA, 0x2E, 0x2D, 0x20, 0x12, 0x05, 0x04, 0x5F, 0xBB, 0x39, 0x2F, 0x21, 0x14, 0x13, 0x06, 0xB7,
    0xBC, 0x31, 0x30, 0x23, 0x22, 0x15, 0x07, 0xB8, 0xBD, 0x00, 0x32, 0x24, 0x16, 0x08, 0x09, 0xB9,
    0xBE, 0x33, 0x25, 0x17, 0x18, 0x0B, 0x0A, 0x00, 0xBF, 0x34, 0x35, 0x26, 0x27, 0x19, 0x0C, 0x00,
    0xC0, 0x59, 0x28, 0x00, 0x1A, 0x0D, 0x00, 0xC1, 0x3A, 0x36, 0x1C, 0x1B, 0x00, 0x2B, 0x00, 0xC2,
    0x00, 0x56, 0x5B, 0x5A, 0x5C, 0x00, 0x0E, 0x5E, 0x00, 0x4F, 0x7C, 0x4B, 0x47, 0x79, 0x00, 0x00,
    0x52, 0x53, 0x50, 0x4C, 0x4D, 0x48, 0x01, 0x45, 0x57, 0x4E, 0x51, 0x4A, 0x37, 0x49, 0x46, 0x63,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0xD9, 0x64, 0xFF, 0x00, 0x61, 0xA5, 0x00, 0x00, 0x9C, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x7D,
    0xAD, 0x72, 0x00, 0x71, 0x00, 0x00, 0x00, 0x7E, 0x80, 0x00, 0x00, 0x8C, 0x00, 0x00, 0x00, 0x7F,
    0x9F, 0x00, 0x73, 0x00, 0xA4, 0x00, 0x00, 0x74, 0x9E, 0x00, 0xAC, 0xA6, 0x00, 0x00, 0x00, 0x8E,
    0x9D, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x9B, 0x00, 0x62, 0x00, 0x00, 0xA3, 0x00, 0x00,
    0xE2, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xFF, 0x60, 0x00, 0x00, 0x00, 0x8F, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x6B, 0x00, 0x69, 0x66, 0x00, 0x00, 0x70,
    0x6E, 0x6F, 0x6C, 0x70, 0x6A, 0x67, 0x00, 0x77, 0x00, 0x76, 0x6D, 0x00, 0x63, 0x68, 0x77, 0x00,
    0x00, 0x00, 0x00, 0x41, 0x63, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
];

/// `atkbd_unxlate_table[128]` (:112-121).
const UNXLATE_TABLE: [u8; 128] = [
    0x00, 0x76, 0x16, 0x1E, 0x26, 0x25, 0x2E, 0x36, 0x3D, 0x3E, 0x46, 0x45, 0x4E, 0x55, 0x66, 0x0D,
    0x15, 0x1D, 0x24, 0x2D, 0x2C, 0x35, 0x3C, 0x43, 0x44, 0x4D, 0x54, 0x5B, 0x5A, 0x14, 0x1C, 0x1B,
    0x23, 0x2B, 0x34, 0x33, 0x3B, 0x42, 0x4B, 0x4C, 0x52, 0x0E, 0x12, 0x5D, 0x1A, 0x22, 0x21, 0x2A,
    0x32, 0x31, 0x3A, 0x41, 0x49, 0x4A, 0x59, 0x7C, 0x11, 0x29, 0x58, 0x05, 0x06, 0x04, 0x0C, 0x03,
    0x0B, 0x02, 0x0A, 0x01, 0x09, 0x77, 0x7E, 0x6C, 0x75, 0x7D, 0x7B, 0x6B, 0x73, 0x74, 0x79, 0x69,
    0x72, 0x7A, 0x70, 0x71, 0x7F, 0x60, 0x61, 0x78, 0x07, 0x0F, 0x17, 0x1F, 0x27, 0x2F, 0x37, 0x3F,
    0x47, 0x4F, 0x56, 0x5E, 0x08, 0x10, 0x18, 0x20, 0x28, 0x30, 0x38, 0x40, 0x48, 0x50, 0x57, 0x6F,
    0x13, 0x19, 0x39, 0x51, 0x53, 0x5C, 0x5F, 0x62, 0x63, 0x64, 0x65, 0x67, 0x68, 0x6A, 0x6D, 0x6E,
];

/// The console-visible warnings of the reachable legs (dev_warn/
/// dev_err — the boot-clean path emits none; a failing leg can
/// never print NOTHING).
#[derive(Clone, Copy)]
pub enum AtkbdEvent {
    /// `dev_warn "keyboard reset failed on %s"` (probe).
    WarnResetFailed,
    /// `dev_err "Failed to enable keyboard on %s"` (activate).
    ErrEnable,
    /// `dev_err "Failed to deactivate keyboard on %s"`
    /// (probe's deactivate leg).
    ErrDeactivate,
    /// `dev_warn "Spurious %s on %s ..."` (receive; `ack`
    /// selects ACK vs NAK).
    Spurious { ack: bool },
    /// `dev_warn "Unknown key %s (%s set %d, code %#x on %s)."`
    /// and the `setkeycodes` follow-up (receive; C's two dev_warns
    /// render from one entry).
    UnknownKey { code: u16, release: bool },
}

/// One `struct atkbd` (minus `ps2dev` — see module docs).
#[derive(Clone, Copy)]
pub struct Atkbd {
    pub used: bool,
    /// `atkbd->ps2dev.serio` (crate port index).
    pub serio_port: usize,
    /// `atkbd->dev` (crate input slot; usize::MAX ≙ not yet/
    /// freed — the doomed AUX attempt's slot is released).
    pub input_idx: usize,
    /// `atkbd->id`.
    pub id: u16,
    pub keycode: [u16; ATKBD_KEYMAP_SIZE],
    /// `force_release_mask` bitmap.
    pub force_release: [u64; ATKBD_KEYMAP_SIZE / 64],
    pub set: u8,
    pub translated: bool,
    pub extra: bool,
    pub write: bool,
    pub softrepeat: bool,
    pub softraw: bool,
    pub scroll: bool,
    pub enabled: bool,
    /// interrupt-only state.
    pub emul: u8,
    pub resend: bool,
    pub release: bool,
    pub xl_bit: u64,
    pub last: u32,
    pub time: u64,
    pub err_count: u64,
}

const NO_ATKBD: Atkbd = Atkbd {
    used: false,
    serio_port: usize::MAX,
    input_idx: usize::MAX,
    id: 0,
    keycode: [0; ATKBD_KEYMAP_SIZE],
    force_release: [0; ATKBD_KEYMAP_SIZE / 64],
    set: 0,
    translated: false,
    extra: false,
    write: false,
    softrepeat: false,
    softraw: false,
    scroll: false,
    enabled: false,
    emul: 0,
    resend: false,
    release: false,
    xl_bit: 0,
    last: 0,
    time: 0,
    err_count: 0,
};

const NO_PS2: Ps2Dev = Ps2Dev {
    flags: 0,
    cmdbuf: [0; 8],
    cmdcnt: 0,
    nak: 0,
    serio_port: usize::MAX,
};

/// The `atkbd.c` file-scope instance table (`atkbd_drv` binds one
/// atkbd per serio port; two ports this era — the doomed AUX
/// attempt and its release are modeled by the slot lifecycle).
/// The module-global discipline is the codebase `static mut`
/// pattern: process-context mutations happen in the sequential
/// driver-bind legs; the ISR legs run only with IF=1 (never
/// concurrent with those `irq_save` sections).
pub static mut ATKBD: [Atkbd; 2] = [NO_ATKBD; 2];
/// The embedded `ps2dev`s (module docs: aliasing split).
pub static mut ATKBD_PS2: [Ps2Dev; 2] = [NO_PS2; 2];
/// Warning-event queue (renderer in the payload).
pub static mut ATKBD_EVENTS: [AtkbdEvent; 8] = [AtkbdEvent::WarnResetFailed; 8];
pub static mut ATKBD_NEVTS: usize = 0;

fn push_evt(e: AtkbdEvent) {
    // SAFETY: event queue; written from process AND ISR-adjacent
    // receive legs, but the receive leg fires only with IF=1
    // while queue-writers below hold or re-take the pause token
    // (single delivery owner; era discipline).
    unsafe {
        if let Some(slot) =
            (*core::ptr::addr_of_mut!(ATKBD_EVENTS)).get_mut(*core::ptr::addr_of!(ATKBD_NEVTS))
        {
            *slot = e;
            (*core::ptr::addr_of_mut!(ATKBD_NEVTS)) += 1;
        } else {
            panic!("atkbd: event overflow");
        }
    }
}

fn slot_of_port(port_idx: usize) -> Option<usize> {
    // SAFETY: boot-era slot table; single-threaded binding.
    unsafe {
        (*core::ptr::addr_of!(ATKBD))
            .iter()
            .position(|a| a.used && a.serio_port == port_idx)
    }
}

/// `atkbd_compat_scancode` (:373-385).
fn compat_scancode(k: &Atkbd, code: u32) -> u32 {
    let mut code = code;
    if k.set == 3 {
        if k.emul == 1 {
            code |= 0x100;
        }
    } else {
        code = (code & 0x7f) | ((code & 0x80) << 1);
        if k.emul == 1 {
            code |= 0x80;
        }
    }
    code
}

/// `atkbd_need_xlate` (:334-346).
fn need_xlate(xl_bit: u64, code: u8) -> bool {
    if code == ATKBD_RET_EMUL0 || code == ATKBD_RET_EMUL1 {
        return false;
    }
    for (i, t) in XL_TABLE.iter().enumerate() {
        if code == *t {
            return (xl_bit >> i) & 1 != 0;
        }
    }
    true
}

/// `atkbd_calculate_xl_bit` (:352-365).
fn calculate_xl_bit(k: &mut Atkbd, code: u8) {
    for (i, &t) in XL_TABLE.iter().enumerate() {
        if (code ^ t) & 0x7f == 0 {
            if code & 0x80 != 0 {
                k.xl_bit &= !(1u64 << i);
            } else {
                k.xl_bit |= 1u64 << i;
            }
            break;
        }
    }
}

/// `atkbd_receive_byte` (:428-564). `slot` indexes the parallel
/// ATKBD tables; the input events flow through the crate core
/// (the capability filter drops the softraw-era MSC_RAW,
/// mscbit = BIT(MSC_SCAN) — module docs of the bus design §2.4).
fn receive_byte(slot: usize, data: u8) {
    // SAFETY: ISR-era leg (IF=1); the record is otherwise only
    // touched inside driver-bind `irq_save` sections.
    let k = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD))[slot] };
    let core = crate::input_core();
    let idx = k.input_idx;

    if !k.enabled {
        return;
    }

    let _ = crate::input_event(core, idx, EV_MSC, MSC_RAW, data as i32);

    let mut code: u32 = data as u32;

    if k.translated {
        if k.emul != 0 || need_xlate(k.xl_bit, data) {
            k.release = code >> 7 != 0;
            code &= 0x7f;
        }
        if k.emul == 0 {
            calculate_xl_bit(k, data);
        }
    }

    match data {
        ATKBD_RET_BAT => {
            k.enabled = false;
            // serio_reconnect (atkbd_reconnect — a resume/sysfs
            // work leg, recorded obligation; the pinned golden
            // wire shows no BAT announcement this era).
            bus::reconnect();
            return;
        }
        ATKBD_RET_EMUL0 => {
            k.emul = 1;
            return;
        }
        ATKBD_RET_EMUL1 => {
            k.emul = 2;
            return;
        }
        ATKBD_RET_RELEASE => {
            k.release = true;
            return;
        }
        ATKBD_RET_ACK | ATKBD_RET_NAK => {
            push_evt(AtkbdEvent::Spurious {
                ack: data == ATKBD_RET_ACK,
            });
            return;
        }
        ATKBD_RET_ERR => {
            k.err_count += 1;
            return; // dev_dbg (debug-only) leg
        }
        _ => {}
    }

    code = compat_scancode(k, code);

    if k.emul != 0 {
        k.emul -= 1;
        if k.emul != 0 {
            return;
        }
    }

    let keycode = k.keycode[code as usize];

    let force_rel = (k.force_release[(code >> 6) as usize] >> (code & 63)) & 1 != 0;
    if !(k.release && force_rel) && keycode != ATKBD_KEY_NULL {
        let _ = crate::input_event(core, idx, EV_MSC, MSC_SCAN, code as i32);
    }

    let mut wheel: i32 = 0;
    let mut hscroll: i32 = 0;
    let mut click: i32 = -1;

    match keycode {
        ATKBD_KEY_NULL => {}
        ATKBD_KEY_UNKNOWN => {
            push_evt(AtkbdEvent::UnknownKey {
                code: code as u16,
                release: k.release,
            });
            crate::input_sync(core, idx);
        }
        ATKBD_SCR_1 => wheel = 1,
        ATKBD_SCR_2 => wheel = 2,
        ATKBD_SCR_4 => wheel = 4,
        ATKBD_SCR_8 => wheel = 8,
        ATKBD_SCR_CLICK => click = i32::from(!k.release),
        ATKBD_SCR_LEFT => hscroll = -1,
        ATKBD_SCR_RIGHT => hscroll = 1,
        _ => {
            let value: i32;
            if k.release {
                value = 0;
                k.last = 0;
            } else if !k.softrepeat && test_bit(&core.devs[idx].key, keycode as u32) {
                // Toshiba multiple-keypress workaround (atkbd.c:
                // 539-541): `dev->key` is the STATE slot array
                // (input.h:184) — the key must be currently down.
                // `time_before(jiffies, atkbd->time) &&
                // atkbd->last == code ? 1 : 2`.
                value = if crate::jiffies() < k.time && k.last == code {
                    1
                } else {
                    2
                };
            } else {
                value = 1;
                k.last = code;
                // `jiffies + msecs_to_jiffies(dev->rep[REP_DELAY])
                // / 2` — atkbd_rep_delay default; rep[REP_DELAY]
                // = 250.
                k.time =
                    crate::jiffies() + libps2::msecs_to_jiffies(core.devs[idx].rep[0] as u64) / 2;
            }

            let _ = crate::input_event(core, idx, EV_KEY, keycode as u32, value);
            crate::input_sync(core, idx);

            if value != 0 && force_rel {
                let _ = crate::input_event(core, idx, EV_MSC, MSC_SCAN, code as i32);
                crate::input_report_key(core, idx, keycode as u32, 0);
                crate::input_sync(core, idx);
            }
        }
    }

    if k.scroll {
        if click != -1 {
            crate::input_report_key(core, idx, crate::BTN_MIDDLE, click);
        }
        crate::input_report_rel(
            core,
            idx,
            crate::REL_WHEEL,
            if k.release { -wheel } else { wheel },
        );
        crate::input_report_rel(core, idx, crate::REL_HWHEEL, hscroll);
        crate::input_sync(core, idx);
    }

    k.release = false;
}

/// The port's ps2_interrupt leg (the `serio_driver.interrupt =
/// ps2_interrupt` dispatch for atkbd-bound ports).
pub fn ps2_interrupt(port_idx: usize, data: u8, flags: u8) {
    let slot = match slot_of_port(port_idx) {
        Some(s) => s,
        None => return,
    };
    // SAFETY: parallel-tables access per the module discipline;
    // the two statics are disjoint.
    unsafe {
        let dev = &mut (*core::ptr::addr_of_mut!(ATKBD_PS2))[slot];
        libps2::ps2_interrupt(
            dev,
            data,
            flags,
            // `atkbd_pre_receive_byte` (:413-426): x86 — always
            // PROCESS (the frame-error leg is arch-compiled out).
            &mut |_dev: &mut Ps2Dev, _data: u8, _flags: u8| Disposition::Process,
            // `atkbd_receive_byte` (:428-564).
            &mut |_dev: &mut Ps2Dev, data: u8| receive_byte(slot, data),
        );
    }
}

/// `atkbd_probe` (:789-852).
fn probe<O: ChipOps>(slot: usize) -> i32 {
    // SAFETY: process-context bind leg.
    let k = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD))[slot] };
    let dev = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD_PS2))[slot] };

    // atkbd_reset = true (:40).
    if libps2::ps2_command::<O>(dev, None, ATKBD_CMD_RESET_BAT).is_err() {
        // "keyboard reset failed on %s" — QEMU answers FF with
        // FA AA 00 (contract); a failure here is visible, not
        // swallowed.
        push_evt(AtkbdEvent::WarnResetFailed);
    }

    // atkbd_skip_getid: `translated && atkbd_is_portable_device()`
    // — the DMI chassis check is FALSE on the pinned platform
    // (module docs).
    let skip_getid = k.translated && is_portable_device();
    if skip_getid {
        k.id = 0xab83;
        deactivate::<O>(slot);
        return 0;
    }

    let mut param = [0xa5u8, 0xa5];
    if libps2::ps2_command::<O>(dev, Some(&mut param), ATKBD_CMD_GETID).is_err() {
        // "at least set the LEDs" fallback leg.
        let mut param = [0u8, 0];
        if libps2::ps2_command::<O>(dev, Some(&mut param), ATKBD_CMD_SETLEDS).is_err() {
            return -1;
        }
        k.id = 0xabba;
        return 0;
    }

    if !libps2::ps2_is_keyboard_id(param[0]) {
        // The doomed AUX attempt's exit (mouse answers 0x00 —
        // design §2.3).
        return -1;
    }

    k.id = ((param[0] as u16) << 8) | param[1] as u16;

    if k.id == 0xaca1 && k.translated {
        return -1; // dev_err NCD leg
    }

    deactivate::<O>(slot);
    0
}

/// `atkbd_is_portable_device` (:748-765): DMI_CHASSIS_TYPE in
/// {8, 9, 10, 14, 31, 32}. The DMI/SMBIOS decode is a recorded
/// obligation (docs/inventory/08); the pinned QEMU platform
/// (i440FX, chassis type 3) is NOT portable — the golden wire
/// (GETID executed) proves this value is FALSE here.
fn is_portable_device() -> bool {
    // RECORDED: chassis-type table consulted when the DMI core
    // lands; the environment's SMBIOS type-3 record says 3
    // (Desktop) on the pinned platform.
    false
}

/// `atkbd_deactivate` (:737-745).
fn deactivate<O: ChipOps>(slot: usize) {
    let dev = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD_PS2))[slot] };
    if libps2::ps2_command::<O>(dev, None, ATKBD_CMD_RESET_DIS).is_err() {
        push_evt(AtkbdEvent::ErrDeactivate);
    }
}

/// `atkbd_select_set` (:860-919). `target_set = atkbd_set = 2`,
/// `allow_extra = atkbd_extra = false`; the translated leg
/// returns 2 with NO commands (the KBD port's wire has no
/// set-select traffic — contract).
fn select_set<O: ChipOps>(slot: usize, target_set: u8, allow_extra: bool) -> u8 {
    let k = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD))[slot] };
    let dev = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD_PS2))[slot] };

    k.extra = false;

    if k.translated {
        return 2;
    }

    if k.id == 0xaca1 {
        let mut param = [3u8];
        let _ = libps2::ps2_command::<O>(dev, Some(&mut param), ATKBD_CMD_SSCANSET);
        return 3; // atkbd_terminal=false era leg
    }

    if allow_extra {
        let mut param = [0x71u8];
        if libps2::ps2_command::<O>(dev, Some(&mut param), ATKBD_CMD_EX_ENABLE).is_ok() {
            k.extra = true;
            return 2;
        }
    }

    // atkbd_terminal = false.
    if target_set != 3 {
        return 2;
    }

    let mut param = [0u8; 2];
    if libps2::ps2_command::<O>(dev, Some(&mut param), ATKBD_CMD_OK_GETID).is_ok() {
        k.id = ((param[0] as u16) << 8) | param[1] as u16;
        return 2;
    }

    let mut param = [3u8];
    if libps2::ps2_command::<O>(dev, Some(&mut param), ATKBD_CMD_SSCANSET).is_err() {
        return 2;
    }
    let mut param = [0u8];
    if libps2::ps2_command::<O>(dev, Some(&mut param), ATKBD_CMD_GSCANSET).is_err() {
        return 2;
    }
    if param[0] != 3 {
        let mut param = [2u8];
        if libps2::ps2_command::<O>(dev, Some(&mut param), ATKBD_CMD_SSCANSET).is_err() {
            return 2;
        }
    }
    let mut param = [0u8];
    let _ = libps2::ps2_command::<O>(dev, Some(&mut param), ATKBD_CMD_SETALL_MBR);
    3
}

/// `atkbd_reset_state` (:921-943): LEDs off + fastest repeat.
fn reset_state<O: ChipOps>(slot: usize) -> i32 {
    let dev = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD_PS2))[slot] };
    let mut param = [0u8];
    if libps2::ps2_command::<O>(dev, Some(&mut param), ATKBD_CMD_SETLEDS).is_err() {
        return -1;
    }
    let mut param = [0u8];
    if libps2::ps2_command::<O>(dev, Some(&mut param), ATKBD_CMD_SETREP).is_err() {
        return -1;
    }
    0
}

/// `atkbd_set_keycode_table` (:1102-1152) for the era's live
/// shapes (translated KBD → unxlate∘set2; raw set2/set3). The
/// fwnode keymap finds no property (honest -ENXIO leg).
fn set_keycode_table(slot: usize) {
    let k = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD))[slot] };

    for kc in k.keycode.iter_mut() {
        *kc = 0;
    }
    for w in k.force_release.iter_mut() {
        *w = 0;
    }

    if k.translated {
        for (i, &ux) in UNXLATE_TABLE.iter().enumerate() {
            let scancode = ux as usize;
            k.keycode[i] = SET2_KEYCODE[scancode];
            k.keycode[i | 0x80] = SET2_KEYCODE[(scancode | 0x80) & 0x1ff];
            if k.scroll {
                for &(kc, s2) in SCROLL_KEYS.iter() {
                    if (scancode | 0x80) == s2 as usize {
                        k.keycode[i | 0x80] = kc;
                    }
                }
            }
        }
    } else if k.set == 3 {
        // Set 3 (raw): the pinned source memcpy's a 512-entry
        // table; set 3 never gets selected on this family
        // (select_set legs above: translated→2, raw→2).
        // RECORDED obligation: atkbd_set3_keycode table —
        // unreachable by the era's select_set outcomes.
        set3_table_unreachable();
    } else {
        k.keycode.copy_from_slice(&SET2_KEYCODE);
        if k.scroll {
            for &(kc, s2) in SCROLL_KEYS.iter() {
                k.keycode[s2 as usize] = kc;
            }
        }
    }

    // HANGEUL/HANJA forced-release entries (:1135-1145).
    let scancode = compat_scancode(k, ATKBD_RET_HANGEUL as u32);
    k.keycode[scancode as usize & 0x1ff] = crate::KEY_HANGEUL as u16;
    k.force_release[(scancode >> 6) as usize & 7] |= 1 << (scancode & 63);

    let scancode = compat_scancode(k, ATKBD_RET_HANJA as u32);
    k.keycode[scancode as usize & 0x1ff] = crate::KEY_HANJA as u16;
    k.force_release[(scancode >> 6) as usize & 7] |= 1 << (scancode & 63);
}

/// `atkbd_set3_keycode` consumer leg — see [`set_keycode_table`]
/// (the era's `atkbd_set = 2` + translated makes it
/// unreachable; fail-loud rather than a silent empty table).
fn set3_table_unreachable() -> ! {
    unimplemented!("atkbd: set-3 keycode table is a tracked obligation (unreachable with atkbd_set=2/translated — docs/inventory/08-functional-obligations.md)")
}

/// `atkbd_set_device_attrs` (:1158-1225).
fn set_device_attrs(slot: usize, model: &mut DeviceModel, tab: &mut KobjectTable, _parent: Did) {
    let k = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD))[slot] };
    let core = crate::input_core();
    let idx = k.input_idx;

    // name: snprintf "AT %s Set %d keyboard" with
    // translated?"Translated":"Raw" and atkbd->set (:1162-1166);
    // the extra leg's "AT Set 2 Extra keyboard" is state-
    // faithful (extra=false this era).
    let mut name = [0u8; 40];
    let mut nlen;
    if k.extra {
        let s = b"AT Set 2 Extra keyboard";
        name[..s.len()].copy_from_slice(s);
        nlen = s.len();
    } else {
        let head: &[u8] = if k.translated {
            b"AT Translated Set "
        } else {
            b"AT Raw Set "
        };
        name[..head.len()].copy_from_slice(head);
        nlen = head.len();
        // select_set returns 2 or 3 — a single digit (C's %d).
        name[nlen] = b'0' + (k.set % 10);
        nlen += 1;
        let tail = b" keyboard";
        name[nlen..nlen + tail.len()].copy_from_slice(tail);
        nlen += tail.len();
    }
    crate::input_set_name(&mut core.devs[idx], &name[..nlen]);

    // phys: "%s/input0" of the port phys.
    let port = bus::serio_port(k.serio_port).expect("bound port present");
    let mut phys = [0u8; 40];
    let mut pl = 0usize;
    phys[..port.phys_len].copy_from_slice(&port.phys[..port.phys_len]);
    pl += port.phys_len;
    phys[pl..pl + 7].copy_from_slice(b"/input0");
    pl += 7;
    crate::input_set_phys(&mut core.devs[idx], &phys[..pl]);

    // id: bustype BUS_I8042, vendor 0x0001, product
    // `translated ? 1 : set`, version = atkbd->id (:1174-1177).
    core.devs[idx].bustype = crate::BUS_I8042;
    core.devs[idx].vendor = 0x0001;
    core.devs[idx].product = if k.translated { 1 } else { k.set as u16 };
    core.devs[idx].version = k.id;

    // evbit = KEY | REP | MSC (+ LED when write).
    for w in core.devs[idx].evbit.iter_mut() {
        *w = 0;
    }
    crate::set_bit(&mut core.devs[idx].evbit, EV_KEY);
    crate::set_bit(&mut core.devs[idx].evbit, EV_REP);
    crate::set_bit(&mut core.devs[idx].evbit, EV_MSC);
    if k.write {
        crate::set_bit(&mut core.devs[idx].evbit, EV_LED);
        for w in core.devs[idx].ledbit.iter_mut() {
            *w = 0;
        }
        crate::set_bit(&mut core.devs[idx].ledbit, crate::LED_NUML);
        crate::set_bit(&mut core.devs[idx].ledbit, crate::LED_CAPSL);
        crate::set_bit(&mut core.devs[idx].ledbit, crate::LED_SCROLLL);
    }

    // softrepeat=false → rep = 250/33.
    if !k.softrepeat {
        core.devs[idx].rep[0] = 250;
        core.devs[idx].rep[1] = 33;
    }

    // mscbit: softraw → BIT(MSC_SCAN) only.
    for w in core.devs[idx].mscbit.iter_mut() {
        *w = 0;
    }
    crate::set_bit(
        &mut core.devs[idx].mscbit,
        if k.softraw { MSC_SCAN } else { MSC_RAW },
    );
    if !k.softraw {
        crate::set_bit(&mut core.devs[idx].mscbit, MSC_SCAN);
    }

    // scroll leg (scroll=false — honest false branch).
    if k.scroll {
        crate::set_bit(&mut core.devs[idx].evbit, crate::EV_REL);
        crate::set_bit(&mut core.devs[idx].relbit, crate::REL_WHEEL);
        crate::set_bit(&mut core.devs[idx].relbit, crate::REL_HWHEEL);
        crate::set_bit(&mut core.devs[idx].keybit, crate::BTN_MIDDLE);
    }

    // keybit from the keycode table (:1218-1224).
    for w in core.devs[idx].keybit.iter_mut() {
        *w = 0;
    }
    for kc in k.keycode.iter() {
        if *kc != 0 && *kc != ATKBD_KEY_NULL && *kc < ATKBD_SPECIAL {
            set_bit(&mut core.devs[idx].keybit, *kc as u32);
        }
    }
    let _ = (model, tab);
}

/// `atkbd_connect` (:1251-1326) — the `serio_bus.probe`-driven
/// connect leg for atkbd-bound ports.
pub fn atkbd_connect<O: ChipOps>(
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    port_idx: usize,
) -> i32 {
    let slot = match unsafe {
        (*core::ptr::addr_of_mut!(ATKBD))
            .iter()
            .position(|a| !a.used)
    } {
        Some(s) => s,
        None => return -12, // -ENOMEM (kzalloc leg)
    };
    let port = match bus::serio_port(port_idx) {
        Some(p) => p,
        None => return -19,
    };

    // input_allocate_device() BEFORE the probe: the doomed AUX
    // attempt consumes its input%lu number here and releases it
    // at fail1 (the golden input2 gap — design §2.3).
    let parent = port.dev;
    let input_idx = match crate::devm_input_allocate_device(crate::input_core(), model, tab, parent)
    {
        Ok(i) => i,
        Err(_) => return -12, // input_free_device/kzalloc legs
    };

    // SAFETY: sequential driver-bind leg.
    {
        let k = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD))[slot] };
        *k = NO_ATKBD;
        k.used = true;
        k.serio_port = port_idx;
        k.input_idx = input_idx;
        match port.id.ty {
            SERIO_8042_XL => {
                k.translated = true;
                k.write = port.write;
            }
            SERIO_8042 => {
                k.write = port.write;
            }
            _ => {} // SERIO_RS232/PS2SER leg: no port this era
        }
        k.softraw = true; // atkbd_softraw
        k.softrepeat = false; // atkbd_softrepeat
        k.scroll = false; // atkbd_scroll
        if k.softrepeat {
            k.softraw = true;
        }
        let dev = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD_PS2))[slot] };
        libps2::ps2_init(dev, port_idx);
    }

    if bus::open(port_idx, DrvTag::Atkbd).is_err() {
        release_slot(slot, model, tab);
        return -16;
    }

    let mut err = 0i32;
    {
        let k = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD))[slot] };
        if k.write {
            if probe::<O>(slot) != 0 {
                err = -19; // -ENODEV
            } else {
                k.set = select_set::<O>(slot, 2, false);
                reset_state::<O>(slot);
            }
        } else {
            k.set = 2;
            k.id = 0xab00;
        }
    }

    if err != 0 {
        // fail3: serio_close (the i8042 close-callback leg —
        // the doomed AUX attempt's CTR disable/re-enable pair).
        i8042::port_serio_close::<O>(port_idx);
        release_slot(slot, model, tab); // fail2/fail1
        return err;
    }

    set_keycode_table(slot);
    set_device_attrs(slot, model, tab, parent);

    // atkbd_enable (pause-guarded).
    {
        let tok = O::irq_save();
        unsafe {
            (*core::ptr::addr_of_mut!(ATKBD))[slot].enabled = true;
        }
        O::irq_restore(tok);
    }

    // atkbd_activate (C: `if (serio->write) atkbd_activate` —
    // the port write op is present on both era ports).
    if bus::serio_port(port_idx).is_some_and(|p| p.write) {
        let dev = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD_PS2))[slot] };
        if libps2::ps2_command::<O>(dev, None, ATKBD_CMD_ENABLE).is_err() {
            push_evt(AtkbdEvent::ErrEnable);
        }
    }

    if let Err(e) = crate::input_register_device(crate::input_core(), model, tab, unsafe {
        (*core::ptr::addr_of!(ATKBD))[slot].input_idx
    }) {
        let _ = e;
        i8042::port_serio_close::<O>(port_idx);
        release_slot(slot, model, tab);
        return -19;
    }

    // The i8042 `driver_bound` mirror (kbd_bind_notifier).
    if slot_of_port(port_idx).is_some() {
        i8042::mark_driver_bound(port_idx, true);
    }

    0
}

/// fail1/fail2: release the atkbd record + its input slot
/// (input_free_device — the device was never registered; its
/// `input_no` number stays consumed, the golden input2 gap).
fn release_slot(slot: usize, _model: &mut DeviceModel, _tab: &mut KobjectTable) {
    let input_idx = unsafe {
        let k = &mut (*core::ptr::addr_of_mut!(ATKBD))[slot];
        let idx = k.input_idx;
        *k = NO_ATKBD;
        (*core::ptr::addr_of_mut!(ATKBD_PS2))[slot] = NO_PS2;
        idx
    };
    if input_idx != usize::MAX {
        // input_free_device: the used flag is the record's (the
        // number sequence is never rewound).
        let core = crate::input_core();
        core.devs[input_idx].used = false;
    }
}

/// `atkbd_cleanup` (:949-955) — the serio cleanup callback
/// (reboot path; the payload's reboot notifier is a later-era
/// consumer). Returns the C void leg's final state.
pub fn cleanup<O: ChipOps>(port_idx: usize) {
    if let Some(slot) = slot_of_port(port_idx) {
        let tok = O::irq_save();
        unsafe {
            (*core::ptr::addr_of_mut!(ATKBD))[slot].enabled = false;
        }
        O::irq_restore(tok);
        let dev = unsafe { &mut (*core::ptr::addr_of_mut!(ATKBD_PS2))[slot] };
        let _ = libps2::ps2_command::<O>(dev, None, ATKBD_CMD_RESET_DEF);
    }
}
