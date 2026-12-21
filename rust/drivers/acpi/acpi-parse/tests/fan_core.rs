//! Fan core host cells (drivers/acpi/fan_core.c:72-330).

use acpi_parse::fan_core::*;

fn fif(fine: u8, step: u8) -> AcpiFanFif {
    AcpiFanFif {
        revision: 1,
        fine_grain_ctrl: fine,
        step_size: step,
        low_speed_notification: 0,
    }
}

fn fps_entry(control: u64, speed: u64) -> FpsEntry {
    FpsEntry {
        fields: [control, 0, speed, 0, 0],
        name: [0; ACPI_FPS_NAME_LEN],
    }
}

#[test]
fn fst_gate() {
    assert_eq!(acpi_fan_get_fst(None), Err(-5));
    assert_eq!(acpi_fan_get_fst(Some(&[1, 2])), Err(-71));
    assert_eq!(
        acpi_fan_get_fst(Some(&[1, 50, 3000])),
        Ok(AcpiFanFst {
            revision: 1,
            control: 50,
            speed: 3000
        })
    );
}

#[test]
fn fif_step_clamp() {
    assert_eq!(
        acpi_fan_get_fif(Some(&[1, 1, 0, 0])).unwrap().step_size,
        1
    );
    assert_eq!(
        acpi_fan_get_fif(Some(&[1, 1, 12, 0])).unwrap().step_size,
        9
    );
    assert_eq!(
        acpi_fan_get_fif(Some(&[1, 1, 5, 0])).unwrap().step_size,
        5
    );
    assert_eq!(acpi_fan_get_fif(None), Err(-5));
    assert_eq!(acpi_fan_get_fif(Some(&[1, 1, 5])), Err(-22));
}

#[test]
fn fps_sorted_by_speed() {
    let entries = [fps_entry(10, 3000), fps_entry(20, 1000), fps_entry(30, 2000)];
    let (fps, count) = acpi_fan_get_fps(Some(&entries), true).unwrap();
    assert_eq!(count, 3);
    assert_eq!(fps[0].speed, 1000);
    assert_eq!(fps[0].control, 20);
    assert_eq!(fps[2].speed, 3000);
    assert_eq!(acpi_fan_get_fps(Some(&entries), false), Err(-12));
    assert_eq!(acpi_fan_get_fps(None, true), Err(-5));
    assert_eq!(acpi_fan_get_fps(Some(&[]), true), Err(-22));
}

#[test]
fn get_state_acpi4() {
    let fst = AcpiFanFst {
        revision: 1,
        control: 45,
        speed: 0,
    };
    // Fine grain: 45 / 5 = 9.
    assert_eq!(fan_get_state_acpi4(&fst, &fif(1, 5), &[], 0), Ok(9));
    // Fine grain with control > 100 falls to fps match.
    let fst = AcpiFanFst {
        revision: 1,
        control: 120,
        speed: 0,
    };
    let mut fps = [AcpiFanFps::default(); 16];
    fps[0].control = 120;
    assert_eq!(fan_get_state_acpi4(&fst, &fif(1, 5), &fps, 1), Ok(0));
    // Discrete: match control.
    let fst = AcpiFanFst {
        revision: 1,
        control: 30,
        speed: 0,
    };
    let (sorted, count) = acpi_fan_get_fps(
        Some(&[fps_entry(10, 3000), fps_entry(30, 1000)]),
        true,
    )
    .unwrap();
    assert_eq!(fan_get_state_acpi4(&fst, &fif(0, 0), &sorted, count), Ok(0));
    assert_eq!(fan_get_state_acpi4(&fst, &fif(0, 0), &sorted, 0), Err(-22));
}

#[test]
fn get_state_d_mapping() {
    assert_eq!(fan_get_state(ACPI_STATE_D0), Ok(1));
    assert_eq!(fan_get_state(ACPI_STATE_D3_COLD), Ok(0));
    assert_eq!(fan_get_state(ACPI_STATE_D3_HOT), Ok(0));
    assert_eq!(fan_get_state(2), Err(-1));
}

#[test]
fn dsm_granularity_and_speed_valid() {
    assert_eq!(acpi_fan_dsm_granularity(u32::MAX as u64), Ok(u32::MAX));
    assert_eq!(acpi_fan_dsm_granularity(u32::MAX as u64 + 1), Err(-34));
    assert!(acpi_fan_speed_valid(u32::MAX as u64 - 1));
    assert!(!acpi_fan_speed_valid(u32::MAX as u64));
}

#[test]
fn dsm_start_sequence() {
    assert_eq!(acpi_fan_dsm_start(100), [(100, 0), (300, 200)]);
}

#[test]
fn dsm_update_trips_points() {
    // speed 250, g=100: upper roundup(350)=400, lower
    // rounddown(150)=100.
    assert_eq!(
        acpi_fan_dsm_update_trips_points(100, 250),
        Ok(Some((400, 100)))
    );
    // speed <= min_trip_distance: lower 0.
    assert_eq!(
        acpi_fan_dsm_update_trips_points(100, 50),
        Ok(Some((200, 0)))
    );
    assert_eq!(
        acpi_fan_dsm_update_trips_points(100, u32::MAX as u64),
        Err(-22)
    );
    assert_eq!(acpi_fan_dsm_update_trips_points(0, 250), Ok(None));
}

#[test]
fn set_state_acpi4() {
    // Fine grain: 9 * 10 = 90.
    assert_eq!(fan_set_state_acpi4(9, &fif(1, 10), &[], 0), Ok(90));
    // Last-step compensation: 10 * 10 = 100, +step > 100.
    assert_eq!(fan_set_state_acpi4(10, &fif(1, 10), &[], 0), Ok(100));
    // Out of range: max = 100 / 10 = 10.
    assert_eq!(fan_set_state_acpi4(11, &fif(1, 10), &[], 0), Err(-22));
    // Discrete: fps control.
    let (sorted, count) = acpi_fan_get_fps(
        Some(&[fps_entry(10, 1000), fps_entry(30, 2000)]),
        true,
    )
    .unwrap();
    assert_eq!(fan_set_state_acpi4(1, &fif(0, 0), &sorted, count), Ok(30));
    assert_eq!(fan_set_state_acpi4(2, &fif(0, 0), &sorted, count), Err(-22));
}
