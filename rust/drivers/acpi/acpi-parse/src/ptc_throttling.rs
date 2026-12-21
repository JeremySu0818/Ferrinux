//! PTC throttling get/set
//! (drivers/acpi/processor_throttling.c:772-1050): the
//! SystemIO status/control register encode-decode,
//! control-value <-> state mapping, and the ptc
//! get/set wrappers with reset-on-invalid-state.
//! Port/MSR access is caller-supplied; the multi-CPU
//! coordination in `__acpi_processor_set_throttling`
//! is a recorded absence.
//!
//! Preserved quirk: `acpi_get_throttling_value` accepts
//! `state <= state_count` (one past the last state),
//! unlike the set wrapper's range check.
//!
//! Errno mapping: `-EINVAL` out-of-range state, `-ENODEV`
//! when throttling is not flagged, `-EPERM` below the
//! platform limit.

use crate::throttling::{AcpiPtcRegister, AcpiProcessorTxTss};

/// `ACPI_ADR_SPACE_SYSTEM_IO` / `_FIXED_HARDWARE`.
pub const ADR_SYSTEM_IO: u8 = 1;
pub const ADR_FIXED_HARDWARE: u8 = 0x7f;

/// The `pr->throttling` PTC state (value model).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PtcThrottling {
    pub control_register: AcpiPtcRegister,
    pub status_register: AcpiPtcRegister,
    pub state_count: u32,
    pub state: u32,
    pub throttling_flag: bool,
    pub platform_limit: i32,
    pub states: [AcpiProcessorTxTss; 16],
}

/// `acpi_read_throttling_status()` SystemIO leg: mask
/// the port value to `bit_width` bits at `bit_offset`.
/// Returns `Err(-1)` for an unsupported address space
/// (the C `ret` stays -1); the MSR leg is the caller's
/// `read_msr` seam returning `Ok(value)`.
pub fn ptc_read_status(
    reg: &AcpiPtcRegister,
    read_port: impl FnOnce(u32) -> u32,
    read_msr: impl FnOnce() -> Option<u64>,
) -> Result<u64, i32> {
    match reg.space_id {
        ADR_SYSTEM_IO => {
            let raw = read_port(reg.address as u32);
            let mask = (1u32 << reg.bit_width) - 1;
            Ok(((raw >> reg.bit_offset) & mask) as u64)
        }
        ADR_FIXED_HARDWARE => read_msr().ok_or(-1),
        _ => Err(-1),
    }
}

/// `acpi_write_throttling_state()` SystemIO leg: mask
/// the value to `bit_width` bits and shift to
/// `bit_offset`. The MSR leg is the caller's
/// `write_msr` seam; returns `Ok(())` on a handled
/// space, `Err(-1)` otherwise.
pub fn ptc_write_state(
    reg: &AcpiPtcRegister,
    value: u64,
    write_port: impl FnOnce(u32, u32),
    write_msr: impl FnOnce(u64) -> bool,
) -> Result<(), i32> {
    match reg.space_id {
        ADR_SYSTEM_IO => {
            let mask = (1u32 << reg.bit_width) - 1;
            write_port(reg.address as u32, ((value as u32) & mask) << reg.bit_offset);
            Ok(())
        }
        ADR_FIXED_HARDWARE => {
            if write_msr(value) {
                Ok(())
            } else {
                Err(-1)
            }
        }
        _ => Err(-1),
    }
}

/// `acpi_get_throttling_state()`: first state whose
/// `control` matches `value`, else -1.
pub fn ptc_get_state(th: &PtcThrottling, value: u64) -> i32 {
    for (i, state) in th.states.iter().take(th.state_count as usize).enumerate() {
        if state.control == value {
            return i as i32;
        }
    }
    -1
}

/// `acpi_get_throttling_value()`: `control` of `state`.
/// Accepts `state <= state_count` (upstream quirk) —
/// the caller must keep `state_count` within the
/// states array; an out-of-array index is `Err(-1)`.
pub fn ptc_get_value(th: &PtcThrottling, state: i32) -> Result<u64, i32> {
    if state >= 0 && state as u32 <= th.state_count && (state as usize) < 16 {
        return Ok(th.states[state as usize].control);
    }
    Err(-1)
}

/// `acpi_processor_get_throttling_ptc()`: read the
/// status register; decode to a state; an unknown
/// state resets to 0 via the caller's `reset` seam
/// (upstream `__acpi_processor_set_throttling(0, ...)`).
/// A status-read failure leaves `state = 0` and returns 0.
pub fn acpi_processor_get_throttling_ptc(
    th: &mut PtcThrottling,
    read_port: impl FnOnce(u32) -> u32,
    read_msr: impl FnOnce() -> Option<u64>,
    mut reset: impl FnMut() -> i32,
) -> i32 {
    if !th.throttling_flag {
        return -19; // -ENODEV
    }
    th.state = 0;
    if let Ok(value) = ptc_read_status(&th.status_register, read_port, read_msr) {
        let state = ptc_get_state(th, value);
        if state == -1 {
            let ret = reset();
            if ret != 0 {
                return ret;
            }
        } else {
            th.state = state as u32;
        }
    }
    0
}

/// `acpi_processor_set_throttling_ptc()`: range, flag,
/// no-op and platform-limit gates, then encode the
/// state's control value to the control register.
pub fn acpi_processor_set_throttling_ptc(
    th: &mut PtcThrottling,
    state: i32,
    force: bool,
    write_port: impl FnOnce(u32, u32),
    write_msr: impl FnOnce(u64) -> bool,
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
    if let Ok(value) = ptc_get_value(th, state) {
        let _ = ptc_write_state(&th.control_register, value, write_port, write_msr);
        th.state = state as u32;
    }
    0
}
