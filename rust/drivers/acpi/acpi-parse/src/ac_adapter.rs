//! AC adapter `_PSR` state (drivers/acpi/ac.c:54-77):
//! the `ac_only` override and the unknown-state
//! fallback on `_PSR` failure. AML evaluation is a
//! caller-supplied seam.

/// `ACPI_AC_STATUS_UNKNOWN` (ac.c:28).
pub const ACPI_AC_STATUS_UNKNOWN: i64 = 0xFF;

/// `acpi_ac_get_state()`: returns `(state, rc)`. With
/// `ac_only` the state is forced online (1) without
/// evaluating `_PSR`; a failed evaluation marks the
/// state `ACPI_AC_STATUS_UNKNOWN` and returns `-ENODEV`.
pub fn acpi_ac_get_state(ac_only: bool, psr: Option<i64>) -> (i64, i32) {
    if ac_only {
        return (1, 0);
    }
    match psr {
        Some(state) => (state, 0),
        None => (ACPI_AC_STATUS_UNKNOWN, -19), // -ENODEV
    }
}
