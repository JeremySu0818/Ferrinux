//! Processor _OSC host cells (acpi_processor.c:520-590,
//! bus.c:199-326).

use acpi_parse::processor_osc::*;

fn madt_lapic(acpi_id: u8, apic_id: u8) -> Vec<u8> {
    let mut m = vec![0u8; 44];
    m[4..8].copy_from_slice(&52u32.to_le_bytes());
    m.extend_from_slice(&[0, 8, acpi_id, apic_id, 1, 0, 0, 0]);
    m
}

#[test]
fn physically_present_by_type() {
    let m = madt_lapic(1, 0x11);
    assert!(processor_physically_present(0, Some(1), None, &m, 4, &[0x10, 0x11, 0x12, 0x13]));
    assert!(!processor_physically_present(0, Some(2), None, &m, 4, &[0x10, 0x11, 0x12, 0x13]));
    assert!(!processor_physically_present(2, Some(1), Some(1), &m, 4, &[0x10]));
    assert!(!processor_physically_present(0, None, None, &m, 4, &[0x10]));
}

#[test]
fn processor_osc_packs_params() {
    let mut out = [0u8; OSC_RET_CAP];
    let mut seen: Option<Vec<OscParam>> = None;
    let n = acpi_processor_osc(0x8000, &mut out, &mut |params, out| {
        seen = Some(params.to_vec());
        // Return a clean response (no error bits).
        out[..8].copy_from_slice(&[0, 0, 0, 0, 0x80, 0, 0, 0]);
        Some(8)
    })
    .expect("osc");
    assert_eq!(n, 8);
    let params = seen.expect("eval called");
    assert_eq!(params.len(), 4);
    assert_eq!(params[1], OscParam::Integer(1)); // rev
    assert_eq!(params[2], OscParam::Integer(2)); // dword count
    assert_eq!(params[3], OscParam::CapBuffer([0, 0x8000, 0, 0, 0, 0, 0, 0]));
}

#[test]
fn osc_error_bits_gate() {
    let mut out = [0u8; OSC_RET_CAP];
    // INVALID_UUID in the response -> AE_ERROR even with
    // query-enable clear.
    assert_eq!(
        acpi_processor_osc(0, &mut out, &mut |_, out| {
            out[..8].copy_from_slice(&[4, 0, 0, 0, 0, 0, 0, 0]);
            Some(8)
        }),
        Err(-5)
    );
    // REQUEST_ERROR with query-enable clear: tolerated.
    assert_eq!(
        acpi_processor_osc(0, &mut out, &mut |_, out| {
            out[..8].copy_from_slice(&[2, 0, 0, 0, 0, 0, 0, 0]);
            Some(8)
        }),
        Ok(8)
    );
}
