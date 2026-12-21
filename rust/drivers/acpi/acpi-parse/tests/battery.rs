//! Battery `_BIF`/`_BIX`/`_BST` host cells
//! (drivers/acpi/battery.c:414-660).
#![allow(clippy::field_reassign_with_default)]

use acpi_parse::battery::*;

fn int(v: u64) -> BatteryPkgEntry {
    BatteryPkgEntry::Integer(v)
}

fn str16(text: &[u8]) -> BatteryPkgEntry {
    let mut arr = [0u8; 16];
    arr[..text.len()].copy_from_slice(text);
    BatteryPkgEntry::String(arr)
}

fn bif_pkg() -> Vec<BatteryPkgEntry> {
    vec![
        int(1),      // power_unit
        int(5000),   // design_capacity
        int(4000),   // full_charge_capacity
        int(2),      // technology
        int(12000),  // design_voltage
        int(4000),   // design_capacity_warning
        int(3000),   // design_capacity_low
        int(1),      // capacity_granularity_1
        int(1),      // capacity_granularity_2
        str16(b"BATT1"),
        str16(b"SER1"),
        str16(b"LION"),
        str16(b"OEM"),
    ]
}

#[test]
fn bif_extraction() {
    let mut b = AcpiBattery::default();
    assert_eq!(extract_package(&mut b, &bif_pkg(), INFO_OFFSETS), 0);
    assert_eq!(b.power_unit, 1);
    assert_eq!(b.design_capacity, 5000);
    assert_eq!(b.full_charge_capacity, 4000);
    assert_eq!(&b.model_number[..5], b"BATT1");
    assert_eq!(&b.type_[..4], b"LION");
    // Short package: -EFAULT.
    assert_eq!(extract_package(&mut b, &bif_pkg()[..5], INFO_OFFSETS), -14);
    // Non-integer in an int field: -1.
    let mut pkg = bif_pkg();
    pkg[1] = BatteryPkgEntry::Other;
    assert_eq!(extract_package(&mut b, &pkg, INFO_OFFSETS), 0);
    assert_eq!(b.design_capacity, -1);
}

#[test]
fn bix_extraction() {
    // 20 entries: revision, the 9 info numerics, 5
    // extended numerics, granularities, 4 strings.
    let mut pkg = vec![int(1)]; // revision
    pkg.extend_from_slice(&bif_pkg()[..7]); // through design_capacity_low
    pkg.extend([int(10), int(1), int(100), int(50), int(200), int(20)]); // extended numerics
    pkg.extend_from_slice(&bif_pkg()[7..9]); // granularities
    pkg.extend_from_slice(&bif_pkg()[9..]); // strings
    assert_eq!(pkg.len(), EXTENDED_INFO_OFFSETS.len());
    let mut b = AcpiBattery::default();
    assert_eq!(extract_package(&mut b, &pkg, EXTENDED_INFO_OFFSETS), 0);
    assert_eq!(b.revision, 1);
    assert_eq!(b.power_unit, 1);
    assert_eq!(b.design_capacity, 5000);
    assert_eq!(b.cycle_count, 10);
    assert_eq!(&b.model_number[..5], b"BATT1");
}

#[test]
fn bst_extraction_and_rate_fix() {
    let mut b = AcpiBattery {
        power_unit: ACPI_BATTERY_POWER_UNIT_MA,
        ..Default::default()
    };
    let pkg = [int(2), int(0xFFFF_FFF0), int(2500), int(11500)];
    assert_eq!(extract_package(&mut b, &pkg, STATE_OFFSETS), 0);
    assert_eq!(b.rate_now, 0xFFFF_FFF0_i64);
    battery_apply_state_quirks(&mut b, &BatteryQuirks::default());
    assert_eq!(b.rate_now, 16); // (s16) -16 -> 16
}

#[test]
fn info_quirks() {
    let mut b = AcpiBattery::default();
    b.design_capacity = 5000;
    b.full_charge_capacity = 4000;
    battery_apply_info_quirks(
        &mut b,
        &BatteryQuirks {
            percentage_capacity: true,
            ..Default::default()
        },
    );
    assert_eq!(b.full_charge_capacity, 5000);
    // ThinkPad mAh: scale by 10000 / voltage.
    let mut b = AcpiBattery::default();
    b.power_unit = 1;
    b.design_voltage = 10000;
    b.design_capacity = 5000;
    b.full_charge_capacity = 4000;
    b.design_capacity_warning = 3000;
    battery_apply_info_quirks(
        &mut b,
        &BatteryQuirks {
            thinkpad_mah: true,
            ..Default::default()
        },
    );
    assert_eq!(b.design_capacity, 5000);
    assert_eq!(b.full_charge_capacity, 4000);
    b.design_voltage = 20000;
    battery_apply_info_quirks(
        &mut b,
        &BatteryQuirks {
            thinkpad_mah: true,
            ..Default::default()
        },
    );
    assert_eq!(b.design_capacity, 2500);
}

#[test]
fn state_quirks_percentage() {
    let mut b = AcpiBattery::default();
    b.full_charge_capacity = 4000;
    b.capacity_now = 50;
    battery_apply_state_quirks(
        &mut b,
        &BatteryQuirks {
            percentage_capacity: true,
            ..Default::default()
        },
    );
    assert_eq!(b.capacity_now, 2000);
    // Out of 0..=100: untouched.
    b.capacity_now = 101;
    battery_apply_state_quirks(
        &mut b,
        &BatteryQuirks {
            percentage_capacity: true,
            ..Default::default()
        },
    );
    assert_eq!(b.capacity_now, 101);
}

#[test]
fn info_method_selection() {
    // _BIX preferred when present.
    let (table, use_bix) = battery_info_method(true, true, true, false).unwrap();
    assert!(use_bix);
    assert_eq!(table.len(), EXTENDED_INFO_OFFSETS.len());
    // Broken _BIX package: skip the revision offset.
    let (table, use_bix) = battery_info_method(true, true, true, true).unwrap();
    assert!(use_bix);
    assert_eq!(table.len(), EXTENDED_INFO_OFFSETS.len() - 1);
    // _BIX unavailable: _BIF.
    let (table, use_bix) = battery_info_method(true, false, true, false).unwrap();
    assert!(!use_bix);
    assert_eq!(table.len(), INFO_OFFSETS.len());
    // Neither: -ENODEV.
    assert_eq!(battery_info_method(false, false, false, false), Err(-19));
}

#[test]
fn state_cache_window() {
    // update_time 1000, cache 1000 ms at 1000 Hz: hit
    // until jiffies 2000.
    assert!(battery_state_cache_hit(1000, 1500, 1000, 1000));
    assert!(!battery_state_cache_hit(1000, 2000, 1000, 1000));
    assert!(!battery_state_cache_hit(0, 1500, 1000, 1000));
}

#[test]
fn degraded_cap_and_is_full() {
    let mut b = AcpiBattery::default();
    b.full_charge_capacity = 4000;
    b.capacity_now = 4500;
    battery_apply_state_quirks(
        &mut b,
        &BatteryQuirks {
            degraded_full_charge: true,
            ..Default::default()
        },
    );
    assert_eq!(b.capacity_now, 4000);
    let mut b = AcpiBattery::default();
    assert!(!acpi_battery_is_full(&b));
    b.capacity_now = 4000;
    b.full_charge_capacity = 4000;
    assert!(acpi_battery_is_full(&b));
    b.full_charge_capacity = 5000;
    b.design_capacity = 4000;
    assert!(acpi_battery_is_full(&b));
}
