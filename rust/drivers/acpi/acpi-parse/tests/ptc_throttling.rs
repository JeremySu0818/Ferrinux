//! PTC throttling host cells
//! (drivers/acpi/processor_throttling.c:772-1050).

use acpi_parse::ptc_throttling::*;
use acpi_parse::throttling::{AcpiPtcRegister, AcpiProcessorTxTss};

fn reg(space_id: u8, bit_width: u8, bit_offset: u8, address: u64) -> AcpiPtcRegister {
    AcpiPtcRegister {
        descriptor: 0,
        length: 12,
        space_id,
        bit_width,
        bit_offset,
        reserved: 0,
        address,
    }
}

fn tx(control: u64) -> AcpiProcessorTxTss {
    AcpiProcessorTxTss {
        freqpercentage: 100,
        power: 0,
        transition_latency: 0,
        control,
        status: 0,
    }
}

fn th() -> PtcThrottling {
    PtcThrottling {
        control_register: reg(ADR_SYSTEM_IO, 8, 0, 0x4000),
        status_register: reg(ADR_SYSTEM_IO, 8, 0, 0x4004),
        state_count: 3,
        state: 0,
        throttling_flag: true,
        platform_limit: 0,
        states: [tx(0x11), tx(0x22), tx(0x33), tx(0), tx(0), tx(0), tx(0), tx(0), tx(0), tx(0), tx(0), tx(0), tx(0), tx(0), tx(0), tx(0)],
    }
}

#[test]
fn status_decode_and_encode() {
    // Status: bits 4..=7 (width 4, offset 4).
    let r = reg(ADR_SYSTEM_IO, 4, 4, 0x4004);
    assert_eq!(
        ptc_read_status(&r, |_| 0xA5, || None),
        Ok(0xA)
    );
    // Control: mask to 4 bits, shift by 2.
    let mut written: Option<(u32, u32)> = None;
    let c = reg(ADR_SYSTEM_IO, 4, 2, 0x4000);
    assert_eq!(
        ptc_write_state(&c, 0xFF, |a, v| written = Some((a, v)), |_| true),
        Ok(())
    );
    assert_eq!(written, Some((0x4000, 0x3C)));
    // Unsupported space.
    assert_eq!(
        ptc_read_status(&reg(9, 8, 0, 0), |_| 0, || None),
        Err(-1)
    );
}

#[test]
fn msr_seams() {
    let r = reg(ADR_FIXED_HARDWARE, 32, 0, 0);
    assert_eq!(ptc_read_status(&r, |_| 0, || Some(0x77)), Ok(0x77));
    assert_eq!(ptc_read_status(&r, |_| 0, || None), Err(-1));
    assert_eq!(ptc_write_state(&r, 5, |_, _| {}, |v| v == 5), Ok(()));
    assert_eq!(ptc_write_state(&r, 5, |_, _| {}, |_| false), Err(-1));
}

#[test]
fn state_value_mapping() {
    let t = th();
    assert_eq!(ptc_get_state(&t, 0x22), 1);
    assert_eq!(ptc_get_state(&t, 0x99), -1);
    assert_eq!(ptc_get_value(&t, 2), Ok(0x33));
    // Upstream quirk: state == state_count is accepted
    // (reads the next slot).
    assert_eq!(ptc_get_value(&t, 3), Ok(0));
    assert_eq!(ptc_get_value(&t, -1), Err(-1));
    assert_eq!(ptc_get_value(&t, 4), Err(-1));
}

#[test]
fn get_decodes_and_resets_on_unknown() {
    let mut t = th();
    assert_eq!(
        acpi_processor_get_throttling_ptc(&mut t, |_| 0x22, || None, || panic!("no reset")),
        0
    );
    assert_eq!(t.state, 1);
    // Unknown control value: reset seam runs, state 0.
    let mut t = th();
    assert_eq!(
        acpi_processor_get_throttling_ptc(&mut t, |_| 0x99, || None, || 0),
        0
    );
    assert_eq!(t.state, 0);
    // Reset failure propagates.
    let mut t = th();
    assert_eq!(
        acpi_processor_get_throttling_ptc(&mut t, |_| 0x99, || None, || -22),
        -22
    );
    // Status-read failure: state 0, return 0.
    let mut t = th();
    t.status_register = reg(9, 8, 0, 0);
    assert_eq!(
        acpi_processor_get_throttling_ptc(&mut t, |_| 0, || None, || panic!("no reset")),
        0
    );
    assert_eq!(t.state, 0);
}

#[test]
fn set_writes_control_and_gates() {
    let mut t = th();
    let mut written: Option<(u32, u32)> = None;
    assert_eq!(
        acpi_processor_set_throttling_ptc(&mut t, 2, false, |a, v| written = Some((a, v)), |_| true),
        0
    );
    assert_eq!(t.state, 2);
    assert_eq!(written, Some((0x4000, 0x33)));
    // Range / flag / platform-limit gates.
    assert_eq!(
        acpi_processor_set_throttling_ptc(&mut t, 3, false, |_, _| {}, |_| true),
        -22
    );
    t.throttling_flag = false;
    assert_eq!(
        acpi_processor_set_throttling_ptc(&mut t, 1, false, |_, _| {}, |_| true),
        -19
    );
    let mut t = th();
    t.platform_limit = 2;
    assert_eq!(
        acpi_processor_set_throttling_ptc(&mut t, 1, false, |_, _| {}, |_| true),
        -1
    );
    // No-op when state unchanged and !force.
    let mut t = th();
    t.state = 1;
    assert_eq!(
        acpi_processor_set_throttling_ptc(&mut t, 1, false, |_, _| panic!("no write"), |_| true),
        0
    );
}
