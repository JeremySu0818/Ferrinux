//! `drivers/input/mouse/lifebook.c` — the Fujitsu LifeBook
//! touchscreen detector (pinned v7.3.9).
//!
//! Leg map: `lifebook_present` (:27) set by `lifebook_module_
//! init`'s `dmi_check_system(lifebook_dmi_table)` (:127-130, table
//! :29-125), the `desired_serio_phys` module parameter (NULL this
//! era), `lifebook_detect` (:133-149). `lifebook_init` (:151+)
//! is the fail-loud sentinel zone (docs/inventory/08-functional-
//! obligations.md).
//!
//! # DMI presence model
//!
//! The crate has no DMI subsystem yet, so `LIFEBOOK_PRESENT` is
//! the honest-false default; the payload's DMI scan installs the
//! `dmi_check_system(lifebook_dmi_table)` verdict through
//! [`set_lifebook_present`] before driver binding (the
//! `i8042::set_firmware_ids` wiring precedent). On the pinned
//! QEMU chassis no table row matches → false → `lifebook_detect`
//! exits -ENXIO with ZERO wire commands (design §2.4).

use super::psmouse_base::{rec, set_str};

/// The `DMI_MATCH` fields of `lifebook_dmi_table` (lifebook.c:
/// 29-125): 0 = DMI_PRODUCT_NAME, 1 = DMI_BOARD_NAME,
/// 2 = DMI_SYS_VENDOR (+DMI_PRODUCT_NAME pair). Recorded here as
/// the payload DMI scan's matching contract.
pub const LIFEBOOK_DMI_MATCHES: &[(u8, &[u8])] = &[
    (0, b"FLORA-ie 55mi"),
    (0, b"Lifebook B Series"),
    (0, b"LifeBook B Series"),
    (0, b"LIFEBOOK B Series"),
    (1, b"ZEPHYR"),
    (0, b"LifeBook B2131/B2133/B2150"),
    (0, b"ZEPHYR"),
    (0, b"CF-18"), // + lifebook_limit_serio3 (desired_serio_phys)
    // (2, b"Matsushita") + (0, b"CF-28") pair, 6-byte proto:
    (0, b"CF-28"),
    (0, b"CF-29"),
    (0, b"CF-72"),
    (0, b"LifeBook B142"),
];

/// `lifebook_present` (lifebook.c:27).
static mut LIFEBOOK_PRESENT: bool = false;

/// The payload's DMI-scan install point for the
/// `dmi_check_system(lifebook_dmi_table)` verdict.
///
/// # Safety
/// Set-once, single boot CPU, before driver binding (the
/// `bind_input`/`set_firmware_ids` discipline).
pub fn set_lifebook_present(present: bool) {
    // SAFETY: as documented (set-once boot era).
    unsafe {
        LIFEBOOK_PRESENT = present;
    }
}

/// Reads [`LIFEBOOK_PRESENT`].
pub fn lifebook_present() -> bool {
    // SAFETY: boot-era state flag (reads follow the install).
    unsafe { LIFEBOOK_PRESENT }
}

/// `lifebook_detect` (lifebook.c:133-149). The
/// `desired_serio_phys` module parameter is NULL in this era
/// (defconfig, no `psmouse.lifebook` param) — modeled as the
/// honest-None option below.
pub fn lifebook_detect<O: crate::ChipOps>(slot: usize, set_properties: bool) -> i32 {
    if !lifebook_present() {
        return -6; // -ENXIO
    }

    // `desired_serio_phys && strcmp(serio->phys, desired_serio_phys)`
    // — the era's module parameter is NULL (recorded dead leg).
    let desired_serio_phys: Option<&[u8]> = None;
    if desired_serio_phys.is_some() {
        return -6; // -ENXIO
    }

    if set_properties {
        let r = rec(slot);
        set_str(&mut r.vendor, &mut r.vendor_len, b"Fujitsu");
        set_str(&mut r.name, &mut r.name_len, b"Lifebook TouchScreen");
    }

    0
}

/// `lifebook_init` (lifebook.c:151+): the 6-byte protocol setup
/// (`lifebook_set_input_device_props`, the smbus-style extras).
/// Fail-loud sentinel zone (module docs).
pub fn lifebook_init<O: crate::ChipOps>(_slot: usize) -> i32 {
    unimplemented!("lifebook_init (6-byte proto setup) is a tracked functional obligation — docs/inventory/08-functional-obligations.md")
}
