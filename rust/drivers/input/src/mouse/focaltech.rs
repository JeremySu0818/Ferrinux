//! `drivers/input/mouse/focaltech.c` — the FocalTech touchpad
//! detector (pinned v7.3.9).
//!
//! Leg map: `focaltech_pnp_ids` (:22-27), `focaltech_detect`
//! (:35-46). `focaltech_init` (:60+) is the fail-loud sentinel
//! zone (docs/inventory/08-functional-obligations.md).
//!
//! # Pinned contract
//!
//! Detection is pure PNP-id matching on `serio->firmware_id` —
//! zero wire commands. The AUX port's id ("PNP: PNP0f13" on the
//! QEMU chassis, i8042-acpipnpio.h:136-137) never matches the
//! FLT01xx set → -ENODEV (design §2.4).

use super::psmouse_base::{matches_pnp_id, rec, set_str};

/// `focaltech_pnp_ids[]` (focaltech.c:22-27).
pub const FOCALTECH_PNP_IDS: [&[u8]; 3] = [b"FLT0101", b"FLT0102", b"FLT0103"];

/// `focaltech_detect` (focaltech.c:35-46).
pub fn focaltech_detect<O: crate::ChipOps>(slot: usize, set_properties: bool) -> i32 {
    let port = super::psmouse_base::rec(slot).serio_port;
    if !matches_pnp_id(port, &FOCALTECH_PNP_IDS) {
        return -19; // -ENODEV
    }

    if set_properties {
        let r = rec(slot);
        set_str(&mut r.vendor, &mut r.vendor_len, b"FocalTech");
        set_str(&mut r.name, &mut r.name_len, b"Touchpad");
    }

    0
}

/// `focaltech_init` (focaltech.c:60+): the `0xE6`-family PS/2
/// init sequence, the extended-mode setup and the ABS/input
/// registration. Fail-loud sentinel zone (module docs; the
/// extensions' `focaltech_init` leg at psmouse-base.c:1047 can
/// only be reached when the PNP match succeeded).
pub fn focaltech_init<O: crate::ChipOps>(_slot: usize) -> i32 {
    unimplemented!("focaltech_init (PS/2 init sequence + ABS setup) is a tracked functional obligation — docs/inventory/08-functional-obligations.md")
}
