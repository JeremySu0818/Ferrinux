//! AC adapter `_PSR` host cells (drivers/acpi/ac.c:54-77).

use acpi_parse::ac_adapter::*;

#[test]
fn psr_states() {
    assert_eq!(acpi_ac_get_state(false, Some(1)), (1, 0));
    assert_eq!(acpi_ac_get_state(false, Some(0)), (0, 0));
    assert_eq!(acpi_ac_get_state(false, None), (ACPI_AC_STATUS_UNKNOWN, -19));
    // ac_only forces online without evaluating.
    assert_eq!(acpi_ac_get_state(true, None), (1, 0));
    assert_eq!(acpi_ac_get_state(true, Some(0)), (1, 0));
}
