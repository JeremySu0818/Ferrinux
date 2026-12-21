//! FADT / default / CST power-info host cells
//! (drivers/acpi/processor_idle.c:218-330).

use acpi_parse::power_info::*;

fn states() -> [AcpiProcessorCx; ACPI_PROCESSOR_MAX_POWER] {
    [AcpiProcessorCx::default(); ACPI_PROCESSOR_MAX_POWER]
}

#[test]
fn fadt_states() {
    let mut s = states();
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0x4000, 0, 50, 500, 1, false),
        0
    );
    assert_eq!(s[ACPI_STATE_C2].address, 0x4004);
    assert_eq!(s[ACPI_STATE_C3].address, 0x4005);
    assert_eq!(s[ACPI_STATE_C2].latency, 50);
    assert_eq!(s[ACPI_STATE_C3].latency, 500);
    assert_eq!(&s[ACPI_STATE_C2].desc[..25], b"ACPI P_LVL2 IOPORT 0x4004");
    assert_eq!(&s[ACPI_STATE_C3].desc[..25], b"ACPI P_LVL3 IOPORT 0x4005");
}

#[test]
fn fadt_latency_invalidation() {
    let mut s = states();
    // C2 latency over cap: C2 invalid, C3 kept.
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0x4000, 0, 101, 500, 1, false),
        0
    );
    assert_eq!(s[ACPI_STATE_C2].address, 0);
    assert_eq!(s[ACPI_STATE_C3].address, 0x4005);
    // Both over cap: -ENODEV.
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0x4000, 0, 101, 1001, 1, false),
        -19
    );
    // Boundary values are kept.
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0x4000, 0, 100, 1000, 1, false),
        0
    );
}

#[test]
fn fadt_gates() {
    let mut s = states();
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0, 0, 50, 500, 1, false),
        -19
    );
    // SMP without C2_MP_SUPPORTED (no HOTPLUG_CPU).
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0x4000, 0, 50, 500, 4, true),
        -19
    );
    assert_eq!(
        acpi_processor_get_power_info_fadt(
            &mut s,
            0x4000,
            ACPI_FADT_C2_MP_SUPPORTED,
            50,
            500,
            4,
            true
        ),
        0
    );
    // HOTPLUG_CPU configured: the check is compiled out.
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0x4000, 0, 50, 500, 4, false),
        0
    );
}

#[test]
fn default_c1_and_c0() {
    let mut s = states();
    acpi_processor_get_power_info_default(&mut s);
    assert_eq!(s[ACPI_STATE_C1].type_, ACPI_STATE_C1 as u8);
    assert_eq!(s[ACPI_STATE_C1].valid, 1);
    assert_eq!(s[ACPI_STATE_C1].entry_method, ACPI_CSTATE_HALT);
    assert_eq!(&s[ACPI_STATE_C1].desc[..8], b"ACPI HLT");
    assert_eq!(s[ACPI_STATE_C0].valid, 1);
    // A pre-existing valid C1 is preserved.
    s[ACPI_STATE_C1].entry_method = 99;
    acpi_processor_get_power_info_default(&mut s);
    assert_eq!(s[ACPI_STATE_C1].entry_method, 99);
}

#[test]
fn cst_dispatch() {
    assert_eq!(acpi_processor_get_power_info_cst(true, 0, 2), Err(-19));
    assert_eq!(acpi_processor_get_power_info_cst(false, -19, 0), Err(-19));
    assert_eq!(acpi_processor_get_power_info_cst(false, 0, 0), Err(-14));
    assert_eq!(acpi_processor_get_power_info_cst(false, 0, 3), Ok(true));
}
