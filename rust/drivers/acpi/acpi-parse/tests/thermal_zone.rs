//! Thermal zone temperature / trip host cells
//! (drivers/acpi/thermal.c:128-545).

use acpi_parse::thermal_zone::*;

#[test]
fn tmp_shifts_last() {
    let mut tz = AcpiThermal {
        temp_dk: 3000,
        ..Default::default()
    };
    assert_eq!(acpi_thermal_get_temperature(&mut tz, Some(3100)), 0);
    assert_eq!(tz.temp_dk, 3100);
    assert_eq!(tz.last_temp_dk, 3000);
    // Failure still shifts last, leaves temp.
    assert_eq!(acpi_thermal_get_temperature(&mut tz, None), -19);
    assert_eq!(tz.last_temp_dk, 3100);
    assert_eq!(tz.temp_dk, 3100);
    assert_eq!(acpi_thermal_get_polling_frequency(&mut tz, Some(100)), 0);
    assert_eq!(tz.polling_frequency, 100);
    assert_eq!(acpi_thermal_get_polling_frequency(&mut tz, None), -19);
}

#[test]
fn critical_and_hot_trips() {
    assert_eq!(celsius_to_deci_kelvin(100), 3732);
    assert_eq!(celsius_to_deci_kelvin(0), 2732);
    assert_eq!(acpi_thermal_get_critical_trip(100, None), 3732);
    assert_eq!(acpi_thermal_get_critical_trip(-1, Some(3400)), THERMAL_TEMP_INVALID);
    assert_eq!(acpi_thermal_get_critical_trip(0, Some(3400)), 3400);
    assert_eq!(acpi_thermal_get_critical_trip(0, None), THERMAL_TEMP_INVALID);
    assert_eq!(acpi_thermal_get_critical_trip(0, Some(2732)), THERMAL_TEMP_INVALID);
    assert_eq!(acpi_thermal_get_critical_trip(0, Some(2733)), 2733);
    assert_eq!(acpi_thermal_get_hot_trip(Some(3300)), 3300);
    assert_eq!(acpi_thermal_get_hot_trip(None), THERMAL_TEMP_INVALID);
    assert_eq!(
        acpi_thermal_get_hot_trip(Some(THERMAL_TEMP_INVALID)),
        THERMAL_TEMP_INVALID
    );
}

#[test]
fn temp_conversion() {
    let tz = AcpiThermal {
        kelvin_offset: 273150, // 273.15 C offset
        ..Default::default()
    };
    assert_eq!(deci_kelvin_to_millicelsius_with_offset(3000, 273150), 26850);
    assert_eq!(acpi_thermal_temp(&tz, 3000), 26850);
    assert_eq!(acpi_thermal_temp(&tz, THERMAL_TEMP_INVALID), THERMAL_TEMP_INVALID);
    // 2730 dK -> -150 mC: non-positive is invalid.
    assert_eq!(acpi_thermal_temp(&tz, 2730), THERMAL_TEMP_INVALID);
}

#[test]
fn trend_passive_and_active() {
    let tz = AcpiThermal {
        temp_dk: 3100,
        last_temp_dk: 3000,
        passive: PassiveTrip {
            tc1: 1,
            tc2: 1,
            ..Default::default()
        },
        ..Default::default()
    };
    // t = (3100-3000) + (3100-3200) = 0 -> stable.
    assert_eq!(thermal_get_trend(&tz, 0, 3200), Ok(ThermalTrend::Stable));
    assert_eq!(thermal_get_trend(&tz, 0, 3300), Ok(ThermalTrend::Dropping));
    assert_eq!(thermal_get_trend(&tz, 0, 3050), Ok(ThermalTrend::Raising));
    // Active: temp 3100 dK = 310000 mC (offset 0).
    assert_eq!(thermal_get_trend(&tz, 1, 300000), Ok(ThermalTrend::Raising));
    assert_eq!(thermal_get_trend(&tz, 1, 310000), Err(-22));
    assert_eq!(thermal_get_trend(&tz, 7, 0), Err(-22));
}

#[test]
fn aml_dependency_order() {
    let (len, seq) = acpi_thermal_aml_dependency_fix(3);
    assert_eq!(&seq[..len], ["_CRT", "_HOT", "_PSV", "_AC0", "_AC1", "_AC2", "_TMP"]);
    let (len, seq) = acpi_thermal_aml_dependency_fix(0);
    assert_eq!(&seq[..len], ["_CRT", "_HOT", "_PSV", "_TMP"]);
    let (len, seq) = acpi_thermal_aml_dependency_fix(10);
    assert_eq!(len, 14);
    assert_eq!(seq[12], "_AC9");
    assert_eq!(seq[13], "_TMP");
    assert_eq!(acpi_thermal_guess_offset(33001), 273100);
    assert_eq!(acpi_thermal_guess_offset(33000), 273200);
    assert_eq!(acpi_thermal_guess_offset(THERMAL_TEMP_INVALID), 273200);
}

#[test]
fn check_count_gate() {
    let mut gate = ThermalCheckCount { count: 1 };
    assert!(!gate.run_check(|| panic!("no update")));
    gate.count = 2;
    let mut ran = false;
    assert!(gate.run_check(|| ran = true));
    assert!(ran);
    assert_eq!(gate.count, 2);
    // Concurrent instance (count 1) bails while one runs.
    gate.count = 1;
    assert!(!gate.run_check(|| panic!("no update")));
}

#[test]
fn probe_trip_table_order() {
    let mut tz = AcpiThermal {
        kelvin_offset: 273150,
        ..Default::default()
    };
    tz.passive.trip.temp_dk = 3200;
    tz.active[0].temp_dk = 3000;
    tz.active[1].temp_dk = 3100;
    tz.active[2].temp_dk = THERMAL_TEMP_INVALID;
    tz.active[3].temp_dk = 3300; // after a hole: not reached
    let (count, delay, table) = acpi_thermal_probe_trip_table(&tz, 3400, 3300, 7);
    assert_eq!(count, 5);
    assert_eq!(delay, 7);
    assert_eq!(table[0].type_, THERMAL_TRIP_CRITICAL);
    assert_eq!(table[0].temperature, 66850);
    assert_eq!(table[1].type_, THERMAL_TRIP_HOT);
    assert_eq!(table[2].type_, THERMAL_TRIP_PASSIVE);
    assert_eq!(table[3].type_, THERMAL_TRIP_ACTIVE);
    assert_eq!(table[3].active_index, 0);
    assert_eq!(table[4].active_index, 1);
}

#[test]
fn probe_trip_table_empty() {
    // All trips invalidated, as after get_trip_points.
    let mut tz = AcpiThermal {
        kelvin_offset: 273150,
        ..Default::default()
    };
    tz.passive.trip.temp_dk = THERMAL_TEMP_INVALID;
    for trip in tz.active.iter_mut() {
        trip.temp_dk = THERMAL_TEMP_INVALID;
    }
    let (count, _, _) = acpi_thermal_probe_trip_table(
        &tz,
        THERMAL_TEMP_INVALID,
        THERMAL_TEMP_INVALID,
        0,
    );
    assert_eq!(count, 0);
}

#[test]
fn passive_params() {
    let p = passive_trip_params_init(Some(2), Some(3), Some(100), None).unwrap();
    assert_eq!((p.tc1, p.tc2, p.delay), (2, 3, 100));
    // _TFP missing: _TSP * 100.
    let p = passive_trip_params_init(Some(2), Some(3), None, Some(5)).unwrap();
    assert_eq!(p.delay, 500);
    assert_eq!(passive_trip_params_init(None, Some(3), Some(1), Some(1)), None);
    assert_eq!(passive_trip_params_init(Some(2), Some(3), None, None), None);
}

#[test]
fn init_trip_legs() {
    let mut tz = AcpiThermal::default();
    // Passive via psv override.
    assert!(acpi_thermal_init_trip(&mut tz, -1, 60, 0, None, None, || true));
    assert_eq!(tz.passive.trip.temp_dk, 3332);
    // psv disabled.
    assert!(!acpi_thermal_init_trip(&mut tz, -1, -1, 0, Some(3200), None, || true));
    assert_eq!(tz.passive.trip.temp_dk, THERMAL_TEMP_INVALID);
    // Active with act override cap.
    assert!(acpi_thermal_init_trip(&mut tz, 0, 0, 50, None, Some(3400), || true));
    assert_eq!(tz.active[0].temp_dk, 3232);
    // Device binding failure invalidates.
    assert!(!acpi_thermal_init_trip(&mut tz, 1, 0, 0, None, Some(3100), || false));
    assert_eq!(tz.active[1].temp_dk, THERMAL_TEMP_INVALID);
}

#[test]
fn trip_points_loop() {
    let mut tz = AcpiThermal::default();
    let mut calls: Vec<i32> = Vec::new();
    acpi_thermal_get_trip_points(&mut tz, |tz, index| {
        calls.push(index);
        if index < 0 {
            tz.passive.trip.temp_dk = 3200;
            true
        } else if index < 3 {
            tz.active[index as usize].temp_dk = 3000 + index as i64;
            true
        } else {
            false
        }
    });
    assert_eq!(calls, vec![-1, 0, 1, 2, 3]);
    assert_eq!(tz.active[2].temp_dk, 3002);
    assert_eq!(tz.active[3].temp_dk, THERMAL_TEMP_INVALID);
    assert_eq!(tz.active[9].temp_dk, THERMAL_TEMP_INVALID);
}
