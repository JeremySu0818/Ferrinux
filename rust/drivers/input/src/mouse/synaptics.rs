//! `drivers/input/mouse/synaptics.c` — the Synaptics touchpad
//! detector and the ladder's compound init entry (pinned v7.3.9).
//!
//! Leg map: `synaptics_mode_cmd` (:80-94), `synaptics_detect`
//! (:96-116), `synaptics_reset` (:118-122). The init family
//! (`synaptics_init` :1908-1947, `synaptics_init_absolute`/:1718,
//! `synaptics_init_relative`/:1723, `synaptics_init_smbus`/:1869)
//! is the tracked fail-loud sentinel zone (see the per-fn notes
//! and docs/inventory/08-functional-obligations.md).
//!
//! # Pinned contract
//!
//! `synaptics_detect` sends 4×`SETRES 00` then `GETINFO(3)`; the
//! QEMU 11.1.4 identity byte (E9 arrival #2) is never 0x47, so
//! the detect exits `-ENODEV` on the behavior baseline (design
//! §2.4, probe8). `synaptics_mode_cmd` maps onto the real
//! `ps2_sliced_command` engine (libps2), not a stub.

use super::psmouse_base::{
    dev_of, rec, set_str, PSMOUSE_CMD_GETINFO, PSMOUSE_CMD_SETRATE, PSMOUSE_CMD_SETRES,
};
use crate::serio::libps2;
use crate::ChipOps;

/// `SYN_PS_SET_MODE2` (synaptics.h:134).
pub const SYN_PS_SET_MODE2: u8 = 0x14;

/// `synaptics_mode_cmd` (synaptics.c:80-94): the sliced mode byte
/// then `SETRATE SET_MODE2`.
fn synaptics_mode_cmd<O: ChipOps>(slot: usize, mode: u8) -> i32 {
    let dev = dev_of(slot);
    let error = libps2::ps2_sliced_command::<O>(dev, mode);
    if error != 0 {
        return error;
    }
    let dev = dev_of(slot);
    let mut param = [SYN_PS_SET_MODE2];
    match libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRATE) {
        Ok(()) => 0,
        Err(e) => e,
    }
}

/// `synaptics_detect` (synaptics.c:96-116). The four SETRES and
/// the GETINFO results are IGNORED by C (the param check decides);
/// the pinned wire model answers every command.
pub fn synaptics_detect<O: ChipOps>(slot: usize, set_properties: bool) -> i32 {
    let dev = dev_of(slot);
    let mut param = [0u8; 4];
    // The C legs pass `param` with send=1 (param[0]=0) — the
    // received response would land in cmdbuf, not `param` (the
    // receive count of SETRES is 0): only the GETINFO (3 receives)
    // deposits.
    let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRES);
    let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRES);
    let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRES);
    let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_SETRES);
    let _ = libps2::ps2_command::<O>(dev, Some(&mut param), PSMOUSE_CMD_GETINFO);

    if param[1] != 0x47 {
        return -19; // -ENODEV
    }

    if set_properties {
        let r = rec(slot);
        set_str(&mut r.vendor, &mut r.vendor_len, b"Synaptics");
        set_str(&mut r.name, &mut r.name_len, b"TouchPad");
    }
    0
}

/// `synaptics_reset` (synaptics.c:118-122): back to relative
/// mode, gestures enabled (`mode_cmd(0)`). The C return value is
/// ignored by every caller (the ladder leg + the cleanup fn
/// pointer).
pub fn synaptics_reset<O: ChipOps>(slot: usize) {
    let _ = synaptics_mode_cmd::<O>(slot, 0);
}

/// `synaptics_init` (synaptics.c:1908-1947) — the ladder's
/// compound entry (`psmouse-base.c:1105`): full reset,
/// `synaptics_query_hardware` (ext-capability 0x0C/0x0F probes),
/// the intertouch/SMBus branch or `synaptics_setup_ps2` (mode,
/// capabilities, ABS setup, RMI fallback). Fail-loud sentinel:
/// unreachable while `synaptics_detect` exits -ENODEV on the
/// pinned QEMU contract; genuine Synaptics hardware lands here —
/// tracked functional obligation, never a fake success.
pub fn synaptics_init<O: ChipOps>(_slot: usize) -> i32 {
    unimplemented!("synaptics_init (query/intertouch/ps2 setup) is a tracked functional obligation — docs/inventory/08-functional-obligations.md")
}

/// `synaptics_init_absolute` (synaptics.c:1718-1721 →
/// `__synaptics_init(true)`): the table-init leg for
/// PSMOUSE_SYNAPTICS — the same sentinel zone (only a
/// `try_protocol(PSMOUSE_SYNAPTICS)` ever called it; the era
/// ladder uses `synaptics_init`).
pub fn synaptics_init_absolute<O: ChipOps>(_slot: usize) -> i32 {
    unimplemented!("synaptics_init_absolute is a tracked functional obligation — docs/inventory/08-functional-obligations.md")
}

/// `synaptics_init_relative` (synaptics.c:1723-1726,
/// `__synaptics_init(false)`): sentinel zone as
/// [`synaptics_init_absolute`].
pub fn synaptics_init_relative<O: ChipOps>(_slot: usize) -> i32 {
    unimplemented!("synaptics_init_relative is a tracked functional obligation — docs/inventory/08-functional-obligations.md")
}

/// `synaptics_init_smbus` (synaptics.c:1869-1886, the
/// CONFIG_MOUSE_PS2_SYNAPTICS_SMBUS variant — enabled in the
/// pinned config): sentinel zone as [`synaptics_init`].
pub fn synaptics_init_smbus<O: ChipOps>(_slot: usize) -> i32 {
    unimplemented!("synaptics_init_smbus is a tracked functional obligation — docs/inventory/08-functional-obligations.md")
}
