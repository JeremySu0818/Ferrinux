//! _PDC handshake host cells (processor_pdc.c).

use acpi_parse::processor_pdc::*;

#[test]
fn pdc_buffer_layout() {
    let buf = PdcBuffer::acpi_set_pdc_bits(0x0000_0001);
    assert_eq!(buf.words, [ACPI_PDC_REVISION_ID, 1, 0x0000_0001]);
    assert_eq!(ACPI_PDC_REVISION_ID, 0x1);
    let list = acpi_processor_alloc_pdc(0x8000).expect("alloc");
    assert_eq!(list.buffer.words, [0x1, 1, 0x8000]);
}

#[test]
fn set_pdc_gates_and_evals() {
    // No arch PDC support: no eval.
    let mut called = false;
    assert!(!acpi_processor_set_pdc(true, false, 0, &mut |_| {
        called = true;
        true
    }));
    assert!(!called);
    // Supported: eval receives the built buffer.
    let mut seen: Option<[u32; 3]> = None;
    assert!(acpi_processor_set_pdc(true, true, 0x42, &mut |w| {
        seen = Some(w.try_into().unwrap());
        true
    }));
    assert_eq!(seen, Some([0x1, 1, 0x42]));
    // Missing handle: eval not called.
    let mut called = false;
    assert!(!acpi_processor_set_pdc(false, true, 0, &mut |_| {
        called = true;
        true
    }));
    assert!(!called);
    // Eval failure propagates.
    assert!(!acpi_processor_set_pdc(true, true, 0, &mut |_| false));
}
