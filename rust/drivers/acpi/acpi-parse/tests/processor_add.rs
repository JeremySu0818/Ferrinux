//! acpi_processor_set_per_cpu / acpi_processor_add
//! binding-shell host cells (acpi_processor.c:199-224,
//! 419-472).

use acpi_parse::processor_add::*;
use acpi_parse::processor_info::*;
use acpi_parse::scan_handlers::{ProcessorIdTracker, ACPI_PROCESSOR_OBJECT_HID};

fn madt_lapic(acpi_id: u8, apic_id: u8) -> Vec<u8> {
    let mut m = vec![0u8; 44];
    m[4..8].copy_from_slice(&52u32.to_le_bytes());
    m.extend_from_slice(&[0, 8, acpi_id, apic_id, 1, 0, 0, 0]);
    m
}

fn probe_for(id: u8) -> ProcessorProbe {
    ProcessorProbe {
        hid: ACPI_PROCESSOR_OBJECT_HID,
        proc_id: Some(id as u32),
        ..Default::default()
    }
}

#[test]
fn set_per_cpu_duplicate_device_refused() {
    let mut reg = ProcessorRegistry::default();
    assert_eq!(acpi_processor_set_per_cpu(&mut reg, 7, 1, 10), 0);
    assert_eq!(reg.processors[1], Some(7));
    assert_eq!(reg.device_array[1], Some(10));
    // Same device again: idempotent success.
    assert_eq!(acpi_processor_set_per_cpu(&mut reg, 7, 1, 10), 0);
    // A different device for the same cpu: -EINVAL.
    assert_eq!(acpi_processor_set_per_cpu(&mut reg, 8, 1, 11), -22);
    assert_eq!(acpi_processor_set_per_cpu(&mut reg, 7, 99, 10), -22);
}

#[test]
fn processor_add_binds_when_cpu_device_exists() {
    let mut reg = ProcessorRegistry::default();
    reg.cpu_devices[1] = true;
    let tracker = ProcessorIdTracker::default();
    let mut first = false;
    let info = acpi_processor_add(
        &mut reg,
        &probe_for(1),
        &madt_lapic(1, 0x11),
        &tracker,
        4,
        &[0x10, 0x11, 0x12, 0x13],
        4,
        true,
        (0, 8),
        &mut first,
        5,
    )
    .expect("add");
    assert_eq!(info.id, 1);
    assert!(reg.bound[1]);
    assert_eq!(reg.processors[1], Some(5));
}

#[test]
fn processor_add_without_cpu_device_is_hotadd_absence() {
    let mut reg = ProcessorRegistry::default();
    let tracker = ProcessorIdTracker::default();
    let mut first = false;
    assert_eq!(
        acpi_processor_add(
            &mut reg,
            &probe_for(1),
            &madt_lapic(1, 0x11),
            &tracker,
            4,
            &[0x10, 0x11, 0x12, 0x13],
            4,
            true,
            (0, 8),
            &mut first,
            5,
        ),
        Err(-19)
    );
}
