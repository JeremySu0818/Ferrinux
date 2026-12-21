//! processor_core phys-id mapping host cells
//! (drivers/acpi/processor_core.c).

use acpi_parse::processor_core::*;

fn madt_with(entries: &[u8]) -> Vec<u8> {
    let mut m = vec![0u8; 44];
    m[4..8].copy_from_slice(&((44 + entries.len()) as u32).to_le_bytes());
    m.extend_from_slice(entries);
    m
}

fn lapic(acpi_id: u8, apic_id: u8, flags: u32) -> Vec<u8> {
    let mut e = vec![0, 8, acpi_id, apic_id];
    e.extend_from_slice(&flags.to_le_bytes());
    e
}

fn x2apic(uid: u32, apic_id: u32, flags: u32) -> Vec<u8> {
    let mut e = vec![9, 16, 0, 0];
    e.extend_from_slice(&apic_id.to_le_bytes());
    e.extend_from_slice(&flags.to_le_bytes());
    e.extend_from_slice(&uid.to_le_bytes());
    e
}

#[test]
fn lapic_first_entry_wins() {
    let mut entries = lapic(0, 0x00, 1);
    entries.extend_from_slice(&lapic(1, 0x01, 1));
    let m = madt_with(&entries);
    assert_eq!(map_madt_entry(&m, false, 0), 0);
    // C breaks at the first LAPIC entry: acpi_id 1 is
    // unreachable even though a second entry matches.
    assert_eq!(map_madt_entry(&m, false, 1), PHYS_CPUID_INVALID);
    // Disabled first entry also ends the walk.
    let mut entries = lapic(0, 0x00, 0);
    entries.extend_from_slice(&lapic(1, 0x01, 1));
    assert_eq!(map_madt_entry(&madt_with(&entries), false, 1), PHYS_CPUID_INVALID);
}

#[test]
fn x2apic_uid_match() {
    let m = madt_with(&x2apic(3, 0x2a, 1));
    assert_eq!(map_madt_entry(&m, true, 3), 0x2a);
    assert_eq!(map_madt_entry(&m, false, 3), 0x2a); // acpi_id < 255
    assert_eq!(map_madt_entry(&m, false, 300), PHYS_CPUID_INVALID);
    // Processor-declared (device_declaration=false) with
    // acpi_id >= 255 does not match.
    let m = madt_with(&x2apic(300, 0x2a, 1));
    assert_eq!(map_madt_entry(&m, false, 300), PHYS_CPUID_INVALID);
    assert_eq!(map_madt_entry(&m, true, 300), 0x2a);
}

#[test]
fn map_cpuid_legs() {
    assert_eq!(acpi_map_cpuid(PHYS_CPUID_INVALID, 0, 1, &[]), 0);
    assert_eq!(acpi_map_cpuid(PHYS_CPUID_INVALID, 1, 1, &[]), -22);
    assert_eq!(acpi_map_cpuid(0x11, 0, 4, &[0x10, 0x11, 0x12, 0x13]), 1);
    assert_eq!(acpi_map_cpuid(0x99, 0, 4, &[0x10, 0x11]), -19);
    // End-to-end through MADT.
    let entries = lapic(1, 0x11, 1);
    let m = madt_with(&entries);
    assert_eq!(acpi_get_cpuid(&m, false, 1, 4, &[0x10, 0x11, 0x12, 0x13]), 1);
}
