//! `acpi_processor_power_init`/`power_exit` host cells
//! (processor_idle.c:1151-1185, processor_thermal.c:349).

use acpi_parse::power_exit::*;

#[test]
fn init_gates() {
    let mut f = PowerFlags {
        power: true,
        ..Default::default()
    };
    // Wrong cpuidle driver: no-op.
    assert!(!acpi_processor_power_init(&mut f, false, false, true, true));
    assert!(!f.power_setup_done);
    // Boot-disabled: no-op.
    assert!(!acpi_processor_power_init(&mut f, true, true, true, true));
    // get_power_info failure: no setup_done, but the
    // device is still registered when `power` is set.
    assert!(acpi_processor_power_init(&mut f, true, false, false, true));
    assert!(!f.power_setup_done);
    // power flag clear: setup_done set, no device.
    f.power = false;
    assert!(!acpi_processor_power_init(&mut f, true, false, true, true));
    assert!(f.power_setup_done);
    // Success: registered.
    f.power = true;
    assert!(acpi_processor_power_init(&mut f, true, false, true, true));
    // Registration failure clears setup_done.
    assert!(!acpi_processor_power_init(&mut f, true, false, true, false));
    assert!(!f.power_setup_done);
}

#[test]
fn exit_flag() {
    let mut f = PowerFlags {
        power: true,
        power_setup_done: true,
    };
    assert!(acpi_processor_power_exit(&mut f, false));
    assert!(!f.power_setup_done);
    let mut f = PowerFlags {
        power: false,
        power_setup_done: true,
    };
    assert!(!acpi_processor_power_exit(&mut f, false));
    assert!(!f.power_setup_done);
    // Boot-disabled: untouched.
    let mut f = PowerFlags {
        power: true,
        power_setup_done: true,
    };
    assert!(!acpi_processor_power_exit(&mut f, true));
    assert!(f.power_setup_done);
}

#[test]
fn thermal_exit_sequence() {
    assert_eq!(
        acpi_processor_thermal_exit(true),
        ["thermal_cooling", "device", "unregister"]
    );
    assert_eq!(acpi_processor_thermal_exit(false), ["", "", ""]);
}
