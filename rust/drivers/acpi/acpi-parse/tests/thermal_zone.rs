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
