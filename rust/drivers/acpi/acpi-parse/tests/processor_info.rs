//! acpi_processor_get_info identity-half host cells
//! (drivers/acpi/acpi_processor.c:276-415).

use acpi_parse::processor_core::PHYS_CPUID_INVALID;
use acpi_parse::processor_info::*;
use acpi_parse::scan_handlers::{ProcessorIdTracker, ACPI_PROCESSOR_DEVICE_HID, ACPI_PROCESSOR_OBJECT_HID};

fn madt_lapic(acpi_id: u8, apic_id: u8) -> Vec<u8> {
    let mut m = vec![0u8; 44];
    m[4..8].copy_from_slice(&52u32.to_le_bytes());
    m.extend_from_slice(&[0, 8, acpi_id, apic_id, 1, 0, 0, 0]);
    m
}

#[test]
fn pblk_leg() {
    assert_eq!(acpi_processor_get_info_pblk(0, 6, 2, 3), None);
    assert_eq!(acpi_processor_get_info_pblk(0x4004, 5, 2, 3), None);
    assert_eq!(
        acpi_processor_get_info_pblk(0x4004, 6, 2, 3),
        Some(ThrottlingPblk {
            address: 0x4004,
            duty_offset: 2,
            duty_width: 3,
            pblk: 0x4004,
        })
    );
    assert_eq!(acpi_processor_get_info_sun(Some(7)), Some(7));
    assert_eq!(acpi_processor_get_info_sun(None), None);
}

#[test]
fn processor_object_leg() {
    let tracker = ProcessorIdTracker::default();
    let mut first = false;
    let probe = ProcessorProbe {
        hid: ACPI_PROCESSOR_OBJECT_HID,
        proc_id: Some(1),
        pblk_address: 0xFED0_0000,
        pblk_length: 6,
        sun: Some(2),
        ..Default::default()
    };
    let info = acpi_processor_get_info(
        &probe,
        &madt_lapic(1, 0x11),
        &tracker,
        4,
        &[0x10, 0x11, 0x12, 0x13],
        4,
        true,
        (0, 8),
        &mut first,
    )
    .expect("info");
    assert_eq!(info.acpi_id, 1);
    assert!(!info.device_declaration);
    assert_eq!(info.phys_id, 0x11);
    assert_eq!(info.id, 1);
    assert_eq!(info.pblk, 0xFED0_0000);
    assert_eq!(info.duty_offset, 0);
    assert_eq!(info.duty_width, 8);
    assert_eq!(info.sun, Some(2));
}

#[test]
fn device_uid_leg_and_duplicate_gate() {
    let mut tracker = ProcessorIdTracker::default();
    tracker.validated_ids_update(3);
    tracker.validated_ids_update(3); // now a duplicate
    let mut first = false;
    let probe = ProcessorProbe {
        hid: ACPI_PROCESSOR_DEVICE_HID,
        uid: Some(3),
        ..Default::default()
    };
    assert_eq!(
        acpi_processor_get_info(
            &probe, &[], &tracker, 4, &[0, 1, 2, 3], 4, true, (0, 8), &mut first
        ),
        Err(ProcessorInfoErr::Duplicate)
    );
    // Missing _UID -> evaluate failure.
    let probe = ProcessorProbe {
        hid: ACPI_PROCESSOR_DEVICE_HID,
        ..Default::default()
    };
    assert_eq!(
        acpi_processor_get_info(
            &probe, &[], &tracker, 4, &[0, 1, 2, 3], 4, true, (0, 8), &mut first
        ),
        Err(ProcessorInfoErr::EvaluateFailed)
    );
}

#[test]
fn up_no_madt_fallback() {
    let tracker = ProcessorIdTracker::default();
    let mut first = false;
    let probe = ProcessorProbe {
        hid: ACPI_PROCESSOR_OBJECT_HID,
        proc_id: Some(0),
        has_pct: true,
        ..Default::default()
    };
    let info = acpi_processor_get_info(
        &probe, &[], &tracker, 1, &[], 1, false, (0, 8), &mut first
    )
    .expect("info");
    assert_eq!(info.phys_id, PHYS_CPUID_INVALID);
    assert_eq!(info.id, 0);
    assert!(info.cpufreq_add_device);
    // Second call: first-processor legs do not refire.
    let info2 = acpi_processor_get_info(
        &probe, &[], &tracker, 1, &[], 1, false, (0, 8), &mut first
    )
    .expect("info2");
    assert!(!info2.cpufreq_add_device);
}
