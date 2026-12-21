//! FADT duty-cycle get/set host cells
//! (drivers/acpi/processor_throttling.c:650-760).

use acpi_parse::fadt_throttling::*;

fn th() -> DutyThrottling {
    DutyThrottling {
        address: 0x4004,
        duty_offset: 0,
        duty_width: 3,
        state_count: 8,
        state: 0,
        throttling_flag: true,
        platform_limit: 0,
    }
}

#[test]
fn get_disabled_and_enabled() {
    let mut t = th();
    // Bit 4 clear: state stays 0.
    assert_eq!(acpi_processor_get_throttling_fadt(&mut t, |_| 0x00), 0);
    assert_eq!(t.state, 0);
    // Bit 4 set, duty field 6 (offset 0):
    // state = 8 - 6 = 2.
    assert_eq!(
        acpi_processor_get_throttling_fadt(&mut t, |_| 0x10 | 6),
        0
    );
    assert_eq!(t.state, 2);
    // Duty value 0 with bit 4 set: state 0.
    assert_eq!(acpi_processor_get_throttling_fadt(&mut t, |_| 0x10), 0);
    assert_eq!(t.state, 0);
}

#[test]
fn fadt_info_builds_linear_states() {
    let (count, states) = acpi_processor_get_fadt_info(0x4004, 0, 3).unwrap();
    assert_eq!(count, 8);
    assert_eq!(states[0].performance, 1000);
    assert_eq!(states[1].performance, 875);
    assert_eq!(states[7].performance, 125);
    assert_eq!(states[7].power, 125);
    assert_eq!(acpi_processor_get_fadt_info(0, 0, 3), Err(-22));
    assert_eq!(acpi_processor_get_fadt_info(0x4004, 0, 0), Err(-22));
    // Duty field spanning bit 4.
    assert_eq!(acpi_processor_get_fadt_info(0x4004, 2, 3), Err(-22));
    assert!(acpi_processor_get_fadt_info(0x4004, 1, 3).is_ok());
}

#[test]
fn get_unflagged() {
    let mut t = th();
    t.throttling_flag = false;
    assert_eq!(acpi_processor_get_throttling_fadt(&mut t, |_| 0x10), -19);
}

#[test]
fn set_enable_sequence() {
    let mut t = th();
    let mut writes: Vec<u32> = Vec::new();
    let rc = acpi_processor_set_throttling_fadt(
        &mut t,
        6,
        false,
        |_| 0x00,
        |_, v| writes.push(v),
    );
    assert_eq!(rc, 0);
    assert_eq!(t.state, 6);
    // duty_value = 8 - 6 = 2; then enable bit.
    assert_eq!(writes, vec![0x02, 0x12]);
}

#[test]
fn set_disable_clears_bit4_first() {
    let mut t = th();
    t.state = 6;
    let mut writes: Vec<u32> = Vec::new();
    let rc = acpi_processor_set_throttling_fadt(
        &mut t,
        0,
        false,
        |_| 0x12,
        |_, v| writes.push(v),
    );
    assert_eq!(rc, 0);
    assert_eq!(t.state, 0);
    assert_eq!(writes, vec![0x02]); // bit 4 cleared
}

#[test]
fn set_noop_and_force() {
    let mut t = th();
    t.state = 3;
    let mut writes: Vec<u32> = Vec::new();
    assert_eq!(
        acpi_processor_set_throttling_fadt(&mut t, 3, false, |_| 0, |_, v| writes.push(v)),
        0
    );
    assert!(writes.is_empty());
    // force rewrites the same state.
    assert_eq!(
        acpi_processor_set_throttling_fadt(&mut t, 3, true, |_| 0, |_, v| writes.push(v)),
        0
    );
    assert_eq!(writes.len(), 2);
}

#[test]
fn set_rejections() {
    let mut t = th();
    assert_eq!(
        acpi_processor_set_throttling_fadt(&mut t, -1, false, |_| 0, |_, _| {}),
        -22
    );
    assert_eq!(
        acpi_processor_set_throttling_fadt(&mut t, 8, false, |_| 0, |_, _| {}),
        -22
    );
    t.throttling_flag = false;
    assert_eq!(
        acpi_processor_set_throttling_fadt(&mut t, 1, false, |_| 0, |_, _| {}),
        -19
    );
    let mut t = th();
    t.platform_limit = 4;
    assert_eq!(
        acpi_processor_set_throttling_fadt(&mut t, 2, false, |_| 0, |_, _| {}),
        -1
    );
    assert_eq!(
        acpi_processor_set_throttling_fadt(&mut t, 4, false, |_| 0, |_, _| {}),
        0
    );
}
