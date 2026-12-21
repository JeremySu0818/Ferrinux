//! acpi_processor_evaluate_cst host cells
//! (drivers/acpi/acpi_processor.c:819-940).

use acpi_parse::processor_cst::*;

fn reg_buf(space_id: u8, address: u64) -> [u8; 16] {
    let mut b = [0u8; 16];
    b[0] = space_id;
    b[4..11].copy_from_slice(&address.to_le_bytes()[..7]);
    b
}

fn state(reg: [u8; 16], ty: u32, latency: u64, power: u64) -> Option<CstStatePackage> {
    Some(CstStatePackage {
        reg: AcpiObj::Buffer(reg),
        type_: AcpiObj::Integer(ty as u64),
        latency: AcpiObj::Integer(latency),
        power: AcpiObj::Integer(power),
    })
}

fn pkg(states: Vec<Option<CstStatePackage>>) -> CstPackage {
    let mut p = CstPackage {
        count: AcpiObj::Integer(states.len() as u64),
        states: [None; ACPI_PROCESSOR_MAX_POWER - 1],
        state_count: states.len(),
    };
    for (i, s) in states.into_iter().enumerate() {
        p.states[i] = s;
    }
    p
}

#[test]
fn two_states_systemio_and_ffh() {
    let p = pkg(vec![
        state(reg_buf(ACPI_ADR_SPACE_SYSTEM_IO, 0x40), ACPI_STATE_C1, 100, 10),
        state(reg_buf(ACPI_ADR_SPACE_FIXED_HARDWARE, 0), ACPI_STATE_C2, 200, 20),
    ]);
    let info = acpi_processor_evaluate_cst(Some(&p), 0, |_, _, _| false).expect("cst");
    assert_eq!(info.state_count, 2);
    let c1 = info.states[0].expect("c1");
    assert_eq!(c1.entry_method, ACPI_CSTATE_SYSTEMIO);
    assert!(c1.valid);
    let c2 = info.states[1].expect("c2");
    // FFH probe failure -> FFH entry (C polarity).
    assert_eq!(c2.entry_method, ACPI_CSTATE_FFH);
    assert_eq!(c2.latency, 200);
}

#[test]
fn missing_c1_leaves_gap() {
    let p = pkg(vec![state(reg_buf(ACPI_ADR_SPACE_SYSTEM_IO, 0x40), ACPI_STATE_C2, 100, 10)]);
    let info = acpi_processor_evaluate_cst(Some(&p), 0, |_, _, _| false).expect("cst");
    assert_eq!(info.state_count, 1);
    assert_eq!(info.states[0].expect("c2").index, 2); // slot 1 reserved
    assert_eq!(info.last_index, 2);
}

#[test]
fn ffh_probe_success_skips_non_c1() {
    let p = pkg(vec![state(reg_buf(ACPI_ADR_SPACE_FIXED_HARDWARE, 0), ACPI_STATE_C2, 100, 10)]);
    let info = acpi_processor_evaluate_cst(Some(&p), 0, |_, _, _| true).expect("cst");
    assert_eq!(info.state_count, 0);
    assert!(info.states.iter().all(|s| s.is_none()));
}

#[test]
fn validation_legs() {
    assert_eq!(
        acpi_processor_evaluate_cst(None, 0, |_, _, _| false).unwrap_err(),
        -19
    );
    let bad = CstPackage {
        count: AcpiObj::Integer(2),
        states: [None; ACPI_PROCESSOR_MAX_POWER - 1],
        state_count: 1,
    };
    assert_eq!(acpi_processor_evaluate_cst(Some(&bad), 0, |_, _, _| false).unwrap_err(), -14);
}
