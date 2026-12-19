//! The ACPICA bit-register/fixed-event info tables —
//! `drivers/acpi/acpica/utglobal.c:100-191`
//! (`acpi_gbl_bit_register_info`, `acpi_gbl_fixed_event_info`) with
//! the bit masks/positions from `drivers/acpi/acpica/aclocal.h:
//! 998-1050` and the event ids from `include/acpi/actypes.h:721-727`.

/// `enum acpi_register_types` (drivers/acpi/acpica/aclocal.h — the
/// parent-register ids the bit regs belong to).
pub const REG_PM1_STATUS: u8 = 0;
pub const REG_PM1_ENABLE: u8 = 1;
pub const REG_PM1_CONTROL: u8 = 2;

/// `enum acpi_bit_register_names` (aclocal.h, in-table order — only
/// the ids this era touches are numbered; unused ids never appear).
pub const BITREG_TIMER_STATUS: u8 = 0;
pub const BITREG_GLOBAL_LOCK_STATUS: u8 = 2;
pub const BITREG_POWER_BUTTON_STATUS: u8 = 3;
pub const BITREG_SLEEP_BUTTON_STATUS: u8 = 4;
pub const BITREG_RT_CLOCK_STATUS: u8 = 5;
pub const BITREG_TIMER_ENABLE: u8 = 8;
pub const BITREG_GLOBAL_LOCK_ENABLE: u8 = 9;
pub const BITREG_POWER_BUTTON_ENABLE: u8 = 10;
pub const BITREG_SLEEP_BUTTON_ENABLE: u8 = 11;
pub const BITREG_RT_CLOCK_ENABLE: u8 = 12;
pub const BITREG_SCI_ENABLE: u8 = 14;

/// One `struct acpi_bit_register_info`.
#[derive(Clone, Copy)]
pub struct BitRegInfo {
    pub parent_register: u8,
    pub bit_position: u8,
    pub access_bit_mask: u16,
}

/// The RT_CLOCK PM1 STS/EN bit (aclocal.h `ACPI_BITMASK_RT_CLOCK`
/// = bit10 = 0x0400; the utglobal.c:150-160 RTC entries below).
/// F.14a's `acpi_rtc_event_setup` net-zero gate reads PM1e with
/// this mask.
pub const RTC_STATUS_BIT: u16 = 0x0400;

/// `acpi_gbl_bit_register_info` (utglobal.c:100-167) — the
/// positions/masks are the pinned aclocal.h values: PM1 STS/EN
/// TIMER bit0 (0x0001), GLOBAL_LOCK bit5 (0x0020), POWER_BUTTON
/// bit8 (0x0100), SLEEP_BUTTON bit9 (0x0200), RT_CLOCK bit10
/// (0x0400); SCI_ENABLE = PM1_CONTROL bit0 (0x0001).
pub const BITREGS: [BitRegInfo; 15] = [
    BitRegInfo {
        parent_register: REG_PM1_STATUS,
        bit_position: 0,
        access_bit_mask: 0x0001,
    },
    BitRegInfo {
        parent_register: REG_PM1_STATUS,
        bit_position: 1,
        access_bit_mask: 0x0002,
    },
    BitRegInfo {
        parent_register: REG_PM1_STATUS,
        bit_position: 5,
        access_bit_mask: 0x0020,
    },
    BitRegInfo {
        parent_register: REG_PM1_STATUS,
        bit_position: 8,
        access_bit_mask: 0x0100,
    },
    BitRegInfo {
        parent_register: REG_PM1_STATUS,
        bit_position: 9,
        access_bit_mask: 0x0200,
    },
    BitRegInfo {
        parent_register: REG_PM1_STATUS,
        bit_position: 10,
        access_bit_mask: 0x0400,
    },
    BitRegInfo {
        parent_register: REG_PM1_STATUS,
        bit_position: 15,
        access_bit_mask: 0x8000,
    },
    BitRegInfo {
        parent_register: REG_PM1_STATUS,
        bit_position: 13,
        access_bit_mask: 0x2000,
    },
    BitRegInfo {
        parent_register: REG_PM1_ENABLE,
        bit_position: 0,
        access_bit_mask: 0x0001,
    },
    BitRegInfo {
        parent_register: REG_PM1_ENABLE,
        bit_position: 5,
        access_bit_mask: 0x0020,
    },
    BitRegInfo {
        parent_register: REG_PM1_ENABLE,
        bit_position: 8,
        access_bit_mask: 0x0100,
    },
    BitRegInfo {
        parent_register: REG_PM1_ENABLE,
        bit_position: 9,
        access_bit_mask: 0x0200,
    },
    BitRegInfo {
        parent_register: REG_PM1_ENABLE,
        bit_position: 10,
        access_bit_mask: 0x0400,
    },
    BitRegInfo {
        parent_register: REG_PM1_ENABLE,
        bit_position: 13,
        access_bit_mask: 0x2000,
    },
    BitRegInfo {
        parent_register: REG_PM1_CONTROL,
        bit_position: 0,
        access_bit_mask: 0x0001,
    },
];

pub fn bitreg_info(id: u8) -> Option<&'static BitRegInfo> {
    BITREGS.get(id as usize)
}

/// `ACPI_EVENT_PMTIMER..ACPI_EVENT_RTC`, `ACPI_NUM_FIXED_EVENTS =
/// ACPI_EVENT_MAX + 1` (actypes.h:721-728 — 5 events, PMTIMER 0,
/// GLOBAL 1, POWER_BUTTON 2, SLEEP_BUTTON 3, RTC 4).
pub const ACPI_EVENT_PMTIMER: u32 = 0;
pub const ACPI_EVENT_GLOBAL: u32 = 1;
pub const ACPI_EVENT_POWER_BUTTON: u32 = 2;
pub const ACPI_EVENT_SLEEP_BUTTON: u32 = 3;
pub const ACPI_EVENT_RTC: u32 = 4;
pub const ACPI_NUM_FIXED_EVENTS: usize = 5;

/// `ACPI_CLEAR_STATUS` / `ACPI_ENABLE_EVENT` / `ACPI_DISABLE_EVENT`
/// (actypes.h:893-898).
pub const ACPI_CLEAR_STATUS: u32 = 1;
pub const ACPI_ENABLE_EVENT: u32 = 1;
pub const ACPI_DISABLE_EVENT: u32 = 0;

/// One `struct acpi_fixed_event_info` (utglobal.c:168-191): the
/// status/enable BITREG ids + masks. (C also carries
/// `enable_register_id`; every event's enable bitreg is REAL here,
/// so the evevent.c:141 `!= 0xFF` guard is always-true and folded.)
pub struct FixedEventInfo {
    pub status_bitreg: u8,
    pub enable_bitreg: u8,
    pub status_bit_mask: u16,
    pub enable_bit_mask: u16,
}

pub const FIXED_EVENTS: [FixedEventInfo; ACPI_NUM_FIXED_EVENTS] = [
    // PMTIMER
    FixedEventInfo {
        status_bitreg: BITREG_TIMER_STATUS,
        enable_bitreg: BITREG_TIMER_ENABLE,
        status_bit_mask: 0x0001,
        enable_bit_mask: 0x0001,
    },
    // GLOBAL
    FixedEventInfo {
        status_bitreg: BITREG_GLOBAL_LOCK_STATUS,
        enable_bitreg: BITREG_GLOBAL_LOCK_ENABLE,
        status_bit_mask: 0x0020,
        enable_bit_mask: 0x0020,
    },
    // POWER_BUTTON
    FixedEventInfo {
        status_bitreg: BITREG_POWER_BUTTON_STATUS,
        enable_bitreg: BITREG_POWER_BUTTON_ENABLE,
        status_bit_mask: 0x0100,
        enable_bit_mask: 0x0100,
    },
    // SLEEP_BUTTON
    FixedEventInfo {
        status_bitreg: BITREG_SLEEP_BUTTON_STATUS,
        enable_bitreg: BITREG_SLEEP_BUTTON_ENABLE,
        status_bit_mask: 0x0200,
        enable_bit_mask: 0x0200,
    },
    // RTC
    FixedEventInfo {
        status_bitreg: BITREG_RT_CLOCK_STATUS,
        enable_bitreg: BITREG_RT_CLOCK_ENABLE,
        status_bit_mask: RTC_STATUS_BIT,
        enable_bit_mask: RTC_STATUS_BIT,
    },
];
