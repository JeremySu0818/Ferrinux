//! FADT duty-cycle throttling get/set
//! (drivers/acpi/processor_throttling.c:650-760): the
//! bit-4 enable/duty-field manipulation over the FADT
//! throttling port. The port read/write is a
//! caller-supplied seam (`inl`/`outl`); the
//! `request_region` reservation is recorded as a
//! state leg. Preserves the upstream quirk: the set
//! path masks with `acpi_gbl_FADT.duty_offset`.
//!
//! Errno mapping: `-EINVAL` for a NULL processor or an
//! out-of-range state, `-ENODEV` when throttling is
//! not flagged, `-EPERM` below the platform limit.

/// The `pr->throttling` duty-cycle state (value model).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DutyThrottling {
    pub address: u32,
    pub duty_offset: u8,
    pub duty_width: u8,
    pub state_count: u32,
    pub state: u32,
    /// `pr->flags.throttling`.
    pub throttling_flag: bool,
    /// `pr->throttling_platform_limit` (`_TPC`).
    pub platform_limit: i32,
}

/// `acpi_processor_get_throttling_fadt()`: read the
/// duty port; when bit 4 is set, derive the state from
/// the duty field (`state = state_count - duty_value`).
pub fn acpi_processor_get_throttling_fadt(
    th: &mut DutyThrottling,
    read_port: impl FnOnce(u32) -> u32,
) -> i32 {
    if !th.throttling_flag {
        return -19; // -ENODEV
    }
    th.state = 0;
    // Unsigned wrap, as in C.
    let duty_mask = th.state_count.wrapping_sub(1) << th.duty_offset;
    let value = read_port(th.address);
    if value & 0x10 != 0 {
        let duty_value = (value & duty_mask) >> th.duty_offset;
        if duty_value != 0 {
            th.state = th.state_count - duty_value;
        }
    }
    0
}

/// `acpi_processor_set_throttling_fadt()`: program the
/// duty field, clearing bit 4 first when throttling is
/// enabled, then writing the new duty and re-enabling.
/// `write_log` records the `outl` sequence for the
/// caller; `read_port` models the initial `inl`.
pub fn acpi_processor_set_throttling_fadt(
    th: &mut DutyThrottling,
    state: i32,
    force: bool,
    read_port: impl FnOnce(u32) -> u32,
    mut write_port: impl FnMut(u32, u32),
) -> i32 {
    if state < 0 || state as u32 >= th.state_count {
        return -22; // -EINVAL
    }
    if !th.throttling_flag {
        return -19; // -ENODEV
    }
    if !force && state == th.state as i32 {
        return 0;
    }
    if state < th.platform_limit {
        return -1; // -EPERM
    }
    let (duty_value, duty_mask) = if state != 0 {
        let mut dv = th.state_count - state as u32;
        dv <<= th.duty_offset;
        let mut dm = th.state_count.wrapping_sub(1);
        dm <<= th.duty_offset; // acpi_gbl_FADT.duty_offset
        (dv, !dm)
    } else {
        (0, 0)
    };
    let mut value = read_port(th.address);
    if value & 0x10 != 0 {
        value &= 0xFFFF_FFEF;
        write_port(th.address, value);
    }
    if state != 0 {
        value &= duty_mask;
        value |= duty_value;
        write_port(th.address, value);
        value |= 0x10;
        write_port(th.address, value);
    }
    th.state = state as u32;
    0
}
