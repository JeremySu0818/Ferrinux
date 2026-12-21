//! acpi_processor_set_per_cpu / acpi_processor_add
//! binding-shell host cells (acpi_processor.c:199-224,
//! 419-472).

use acpi_parse::processor_add::*;
use std::cell::RefCell;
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
fn hotadd_unwind_paths() {
    let mut reg = ProcessorRegistry::default();
    let mut map: Box<dyn FnMut() -> Result<i32, i32>> = Box::new(|| panic!("no map"));
    let mut set: Box<dyn FnMut(i32) -> i32> = Box::new(|_| panic!("no set"));
    let mut register: Box<dyn FnMut(i32) -> i32> = Box::new(|_| panic!("no register"));
    let mut unmap = |_: i32| panic!("no unmap");
    // Invalid phys_id: immediate -ENODEV.
    assert_eq!(
        acpi_processor_hotadd_init(
            &mut reg,
            1,
            0xFF,
            true,
            &mut HotaddOps {
                acpi_map_cpu: &mut map,
                set_per_cpu: &mut set,
                arch_register_cpu: &mut register,
                acpi_unmap_cpu: &mut unmap,
            },
        ),
        -19
    );
    // Map failure.
    map = Box::new(|| Err(-22));
    assert_eq!(
        acpi_processor_hotadd_init(
            &mut reg,
            1,
            0,
            false,
            &mut HotaddOps {
                acpi_map_cpu: &mut map,
                set_per_cpu: &mut set,
                arch_register_cpu: &mut register,
                acpi_unmap_cpu: &mut unmap,
            },
        ),
        -19
    );
    // set_per_cpu failure unmaps.
    map = Box::new(|| Ok(2));
    let mut unmapped = false;
    set = Box::new(|_| -22);
    assert_eq!(
        acpi_processor_hotadd_init(
            &mut reg,
            1,
            0,
            false,
            &mut HotaddOps {
                acpi_map_cpu: &mut map,
                set_per_cpu: &mut set,
                arch_register_cpu: &mut register,
                acpi_unmap_cpu: &mut |_| unmapped = true,
            },
        ),
        -22
    );
    assert!(unmapped);
    // arch_register_cpu failure clears the slot + unmaps.
    reg.processors[2] = Some(1);
    set = Box::new(|_| 0);
    register = Box::new(|_| -22);
    let mut unmapped = false;
    assert_eq!(
        acpi_processor_hotadd_init(
            &mut reg,
            1,
            0,
            false,
            &mut HotaddOps {
                acpi_map_cpu: &mut map,
                set_per_cpu: &mut set,
                arch_register_cpu: &mut register,
                acpi_unmap_cpu: &mut |_| unmapped = true,
            },
        ),
        -22
    );
    assert!(unmapped);
    assert_eq!(reg.processors[2], None);
    // Success.
    register = Box::new(|_| 0);
    assert_eq!(
        acpi_processor_hotadd_init(
            &mut reg,
            1,
            0,
            false,
            &mut HotaddOps {
                acpi_map_cpu: &mut map,
                set_per_cpu: &mut set,
                arch_register_cpu: &mut register,
                acpi_unmap_cpu: &mut |_| panic!("no unmap"),
            },
        ),
        0
    );
}

#[test]
fn add_error_paths() {
    assert_eq!(
        acpi_processor_add_paths(false, true, true, true, true, true, true),
        (-19, ["", "", "", "", "", ""])
    );
    assert_eq!(
        acpi_processor_add_paths(true, false, true, true, true, true, true),
        (-12, ["", "", "", "", "", ""])
    );
    assert_eq!(
        acpi_processor_add_paths(true, true, false, true, true, true, true),
        (-12, ["free_pr", "", "", "", "", ""])
    );
    assert_eq!(
        acpi_processor_add_paths(true, true, true, false, true, true, true),
        (-19, ["clear_driver_data", "free_cpumask", "free_pr", "", "", ""])
    );
    assert_eq!(
        acpi_processor_add_paths(true, true, true, true, false, true, true),
        (
            -19,
            [
                "clear_per_cpu",
                "clear_driver_data",
                "free_cpumask",
                "free_pr",
                "",
                ""
            ]
        )
    );
    assert_eq!(
        acpi_processor_add_paths(true, true, true, true, true, true, false),
        (
            -19,
            [
                "unbind_one",
                "clear_per_cpu",
                "clear_driver_data",
                "free_cpumask",
                "free_pr",
                ""
            ]
        )
    );
    assert_eq!(
        acpi_processor_add_paths(true, true, true, true, true, true, true),
        (1, ["", "", "", "", "", ""])
    );
}

#[test]
fn claim_cst_control() {
    let mut claimed = false;
    // NULL cst_control: true without writing.
    assert!(acpi_processor_claim_cst_control(0xB004, 0, &mut claimed, |_, _| panic!(
        "no write"
    )));
    // Successful write claims.
    assert!(acpi_processor_claim_cst_control(0xB004, 0x02, &mut claimed, |a, v| {
        assert_eq!((a, v), (0xB004, 0x02));
        true
    }));
    assert!(claimed);
    // Already claimed: no second write.
    assert!(acpi_processor_claim_cst_control(0xB004, 0x02, &mut claimed, |_, _| panic!(
        "no write"
    )));
    // Failed write: false, not claimed.
    let mut claimed = false;
    assert!(!acpi_processor_claim_cst_control(0xB004, 0x02, &mut claimed, |_, _| false));
    assert!(!claimed);
    assert!(acpi_pcc_cpufreq_init(true, true));
    assert!(!acpi_pcc_cpufreq_init(true, false));
    assert!(!acpi_pcc_cpufreq_init(false, true));
}

#[test]
fn processor_init_sequence() {
    let calls = RefCell::new(Vec::<&'static str>::new());
    let steps = acpi_processor_init(
        || calls.borrow_mut().push("check_duplicates"),
        || calls.borrow_mut().push("add_processor_handler"),
        || calls.borrow_mut().push("add_container_handler"),
        || calls.borrow_mut().push("pcc_cpufreq_init"),
    );
    assert_eq!(
        steps,
        [
            "check_duplicates",
            "add_processor_handler",
            "add_container_handler",
            "pcc_cpufreq_init"
        ]
    );
    assert_eq!(
        calls.borrow().as_slice(),
        [
            "check_duplicates",
            "add_processor_handler",
            "add_container_handler",
            "pcc_cpufreq_init"
        ]
    );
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
