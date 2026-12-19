//! `drivers/input/mouse/trackpoint.c` — the TrackPoint detector
//! (pinned v7.3.9).
//!
//! Leg map: `MAKE_PS2_CMD` (trackpoint.h:148), `TP_READ_ID`
//! (trackpoint.h:20), the variant ids (trackpoint.h:27-33),
//! `trackpoint_start_protocol` (trackpoint.c:275-296),
//! `trackpoint_detect` (:440-520) up to the set-properties zone.
//! The set-properties body (the `TP_EXT_BTN` read,
//! `trackpoint_defaults`/`trackpoint_sync` register writes,
//! `trackpoint_power_on_reset`, the sysfs attribute group, the
//! DT-capable doubletap write and the variant-name announcement)
//! is the fail-loud sentinel zone (docs/inventory/08-functional-
//! obligations.md): the pinned QEMU contract's `0xE1` reads NAK
//! (probe8), so `trackpoint_start_protocol` exits before any of
//! it runs.

use super::psmouse_base::dev_of;
use crate::serio::libps2;
use crate::ChipOps;

/// `MAKE_PS2_CMD(params, results, cmd)` (trackpoint.h:148) —
/// also consumed by `alps.c`'s cs19 probe.
pub const fn make_ps2_cmd(params: u32, results: u32, cmd: u8) -> u32 {
    (params << 12) | (results << 8) | cmd as u32
}

/// `TP_READ_ID` (trackpoint.h:20).
pub const TP_READ_ID: u8 = 0xE1;

/// The `TP_VARIANT_*` ids (trackpoint.h:27-33).
pub const TP_VARIANT_IBM: u8 = 0x01;
pub const TP_VARIANT_ALPS: u8 = 0x02;
#[allow(dead_code)] // consumers live in the sentinel-zone setup body
pub const TP_VARIANT_ELAN: u8 = 0x03;
#[allow(dead_code)]
pub const TP_VARIANT_NXP: u8 = 0x04;
#[allow(dead_code)]
pub const TP_VARIANT_JYT_SYNAPTICS: u8 = 0x05;
#[allow(dead_code)]
pub const TP_VARIANT_SYNAPTICS: u8 = 0x06;
#[allow(dead_code)]
pub const TP_VARIANT_JYT_NDT: u8 = 0x07;

/// `trackpoint_variants[]` (trackpoint.c:21-29) — the names the
/// sentinel-zone body assigns to `psmouse->vendor` (kept for the
/// record of the mapping).
#[allow(dead_code)]
const TRACKPOINT_VARIANTS: [&[u8]; 8] = [
    b"",              // index 0 unused
    b"IBM",           // TP_VARIANT_IBM
    b"ALPS",          // TP_VARIANT_ALPS
    b"Elan",          // TP_VARIANT_ELAN
    b"NXP",           // TP_VARIANT_NXP
    b"JYT_Synaptics", // TP_VARIANT_JYT_SYNAPTICS
    b"Synaptics",     // TP_VARIANT_SYNAPTICS
    b"JYT_NDT",       // TP_VARIANT_JYT_NDT
];

/// `trackpoint_start_protocol` (trackpoint.c:275-296): the
/// 2-response `TP_READ_ID` read and the variant whitelist.
fn trackpoint_start_protocol<O: ChipOps>(
    slot: usize,
    variant_id: &mut u8,
    firmware_id: &mut u8,
) -> i32 {
    let mut param = [0u8; 2];
    let error = match libps2::ps2_command::<O>(
        dev_of(slot),
        Some(&mut param),
        make_ps2_cmd(0, 2, TP_READ_ID),
    ) {
        Ok(()) => 0,
        Err(e) => e,
    };
    if error != 0 {
        return error;
    }

    if matches!(
        param[0],
        TP_VARIANT_IBM
            | TP_VARIANT_ALPS
            | TP_VARIANT_ELAN
            | TP_VARIANT_NXP
            | TP_VARIANT_JYT_SYNAPTICS
            | TP_VARIANT_SYNAPTICS
            | TP_VARIANT_JYT_NDT
    ) {
        *variant_id = param[0];
        *firmware_id = param[1];
        return 0;
    }

    -19 // -ENODEV
}

/// `trackpoint_detect` (trackpoint.c:440-520).
pub fn trackpoint_detect<O: ChipOps>(_slot: usize, set_properties: bool) -> i32 {
    let mut variant_id = 0u8;
    let mut firmware_id = 0u8;
    let error = trackpoint_start_protocol::<O>(_slot, &mut variant_id, &mut firmware_id);
    if error != 0 {
        return error;
    }

    if !set_properties {
        return 0;
    }

    // The C set-properties body: priv alloc, variant name, the
    // IBM `TP_EXT_BTN` button-info read, `trackpoint_sync`
    // register writes when the power-on-reset probe fails, the
    // sysfs group, the `%s TrackPoint firmware: ...` info line
    // and the DT doubletap write. Fail-loud sentinel (module
    // docs) — never reached on the pinned NAK contract.
    unimplemented!("trackpoint set-properties (EXT_BTN read, defaults sync, sysfs, doubletap) is a tracked functional obligation — docs/inventory/08-functional-obligations.md")
}
