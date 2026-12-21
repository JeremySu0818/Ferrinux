//! Scan-handler registry + processor glue host cells
//! (drivers/acpi/scan.c, drivers/acpi/acpi_processor.c).

use acpi_parse::scan_handlers::*;

#[test]
fn processor_ids_walk_callback() {
    let mut tracker = ProcessorIdTracker::default();
    tracker.processor_ids_walk(ACPI_TYPE_PROCESSOR, Some(0));
    tracker.processor_ids_walk(ACPI_TYPE_DEVICE, Some(1));
    tracker.processor_ids_walk(ACPI_TYPE_PROCESSOR, Some(0));
    assert_eq!(tracker.nr_unique(), 2);
    assert_eq!(tracker.nr_duplicate(), 1);
    assert!(tracker.duplicate_processor_id(0));
    // Other types and failed evaluations are skipped.
    tracker.processor_ids_walk(0x03, Some(2));
    tracker.processor_ids_walk(ACPI_TYPE_PROCESSOR, None);
    assert_eq!(tracker.nr_unique(), 2);
}

#[test]
fn registration_and_match_order() {
    let mut reg = ScanHandlerRegistry::default();
    assert!(reg.is_empty());
    assert_eq!(reg.acpi_scan_add_handler(None), -22);
    assert_eq!(reg.acpi_scan_add_handler_with_hotplug(processor_handler(), b"processor"), 0);
    assert_eq!(reg.acpi_scan_add_handler(Some(processor_container_handler())), 0);
    assert_eq!(reg.len(), 2);
    assert_eq!(reg.find_match(b"LNXCPU").map(|h| h.attach), Some(AttachKind::Processor));
    assert_eq!(reg.find_match(b"ACPI0007").map(|h| h.attach), Some(AttachKind::Processor));
    assert_eq!(
        reg.find_match(b"ACPI0010").map(|h| h.attach),
        Some(AttachKind::ProcessorContainer)
    );
    assert!(reg.find_match(b"PNP0000").is_none());
    // Hotplug profile recorded on the processor handler.
    let h = reg.handlers()[0].as_ref().expect("handler 0");
    assert_eq!(&h.hotplug_profile[..h.hotplug_profile_len as usize], b"processor");
    assert!(h.hotplug_enabled);
}

#[test]
fn duplicate_id_bookkeeping() {
    let mut t = ProcessorIdTracker::default();
    for id in [0, 1, 2, 1, 3, 1, 0] {
        t.validated_ids_update(id);
    }
    // 0,1,2,3 unique; second 1 and 0 -> duplicates; third 1
    // already duplicate -> no-op.
    assert_eq!(t.nr_unique(), 4);
    assert_eq!(t.nr_duplicate(), 2);
    assert!(t.duplicate_processor_id(1));
    assert!(t.duplicate_processor_id(0));
    assert!(!t.duplicate_processor_id(2));
    assert!(!t.duplicate_processor_id(99));
}

#[test]
fn processor_init_orchestration() {
    let mut reg = ScanHandlerRegistry::default();
    let mut tracker = ProcessorIdTracker::default();
    // The q35 fixture's four processors, ids 0..3.
    let probe = acpi_processor_init(&mut reg, &mut tracker, &[0, 1, 2, 3], false);
    assert_eq!(probe, PccProbe::NoPccHandle);
    assert_eq!(reg.len(), 2);
    assert_eq!(tracker.nr_unique(), 4);
    assert_eq!(tracker.nr_duplicate(), 0);
}
