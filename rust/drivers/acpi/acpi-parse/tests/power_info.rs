//! FADT / default / CST power-info host cells
//! (drivers/acpi/processor_idle.c:218-330).

use acpi_parse::power_info::*;

fn states() -> [AcpiProcessorCx; ACPI_PROCESSOR_MAX_POWER] {
    [AcpiProcessorCx::default(); ACPI_PROCESSOR_MAX_POWER]
}

#[test]
fn fadt_states() {
    let mut s = states();
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0x4000, 0, 50, 500, 1, false),
        0
    );
    assert_eq!(s[ACPI_STATE_C2].address, 0x4004);
    assert_eq!(s[ACPI_STATE_C3].address, 0x4005);
    assert_eq!(s[ACPI_STATE_C2].latency, 50);
    assert_eq!(s[ACPI_STATE_C3].latency, 500);
    assert_eq!(&s[ACPI_STATE_C2].desc[..25], b"ACPI P_LVL2 IOPORT 0x4004");
    assert_eq!(&s[ACPI_STATE_C3].desc[..25], b"ACPI P_LVL3 IOPORT 0x4005");
}

#[test]
fn fadt_latency_invalidation() {
    let mut s = states();
    // C2 latency over cap: C2 invalid, C3 kept.
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0x4000, 0, 101, 500, 1, false),
        0
    );
    assert_eq!(s[ACPI_STATE_C2].address, 0);
    assert_eq!(s[ACPI_STATE_C3].address, 0x4005);
    // Both over cap: -ENODEV.
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0x4000, 0, 101, 1001, 1, false),
        -19
    );
    // Boundary values are kept.
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0x4000, 0, 100, 1000, 1, false),
        0
    );
}

#[test]
fn fadt_gates() {
    let mut s = states();
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0, 0, 50, 500, 1, false),
        -19
    );
    // SMP without C2_MP_SUPPORTED (no HOTPLUG_CPU).
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0x4000, 0, 50, 500, 4, true),
        -19
    );
    assert_eq!(
        acpi_processor_get_power_info_fadt(
            &mut s,
            0x4000,
            ACPI_FADT_C2_MP_SUPPORTED,
            50,
            500,
            4,
            true
        ),
        0
    );
    // HOTPLUG_CPU configured: the check is compiled out.
    assert_eq!(
        acpi_processor_get_power_info_fadt(&mut s, 0x4000, 0, 50, 500, 4, false),
        0
    );
}

#[test]
fn default_c1_and_c0() {
    let mut s = states();
    acpi_processor_get_power_info_default(&mut s);
    assert_eq!(s[ACPI_STATE_C1].type_, ACPI_STATE_C1 as u8);
    assert_eq!(s[ACPI_STATE_C1].valid, 1);
    assert_eq!(s[ACPI_STATE_C1].entry_method, ACPI_CSTATE_HALT);
    assert_eq!(&s[ACPI_STATE_C1].desc[..8], b"ACPI HLT");
    assert_eq!(s[ACPI_STATE_C0].valid, 1);
    // A pre-existing valid C1 is preserved.
    s[ACPI_STATE_C1].entry_method = 99;
    acpi_processor_get_power_info_default(&mut s);
    assert_eq!(s[ACPI_STATE_C1].entry_method, 99);
}

#[test]
fn get_cstate_info_paths() {
    // _CST success: verify runs, has_cst path.
    let mut s = states();
    let fadt = FadtPowerInput {
        pblk: 0x4000,
        fadt_flags: 0,
        c2_latency: 50,
        c3_latency: 500,
        num_online_cpus: 1,
        check_c2_mp: false,
    };
    let rc = acpi_processor_get_cstate_info(
        &mut s,
        fadt,
        false,
        |st| {
            st[ACPI_STATE_C2] = AcpiProcessorCx {
                type_: 2,
                address: 0x4004,
                latency: 50,
                ..Default::default()
            };
            (0, 2)
        },
        |_| 2,
    );
    assert_eq!(rc, Ok(2));
    assert_eq!(s[ACPI_STATE_C1].valid, 1); // default applied

    // nocst: FADT fallback.
    let mut s = states();
    let rc = acpi_processor_get_cstate_info(
        &mut s,
        fadt,
        true,
        |_| panic!("no eval"),
        |_| 3,
    );
    assert_eq!(rc, Ok(3));
    assert_eq!(s[ACPI_STATE_C2].address, 0x4004);

    // _CST absent (-ENODEV): FADT fallback.
    let mut s = states();
    let fadt = FadtPowerInput {
        pblk: 0x4000,
        fadt_flags: 0,
        c2_latency: 50,
        c3_latency: 500,
        num_online_cpus: 1,
        check_c2_mp: false,
    };
    let rc = acpi_processor_get_cstate_info(
        &mut s,
        fadt,
        false,
        |_| (-19, 0),
        |_| 3,
    );
    assert_eq!(rc, Ok(3));

    // _CST eval error other than -ENODEV propagates.
    let mut s = states();
    assert_eq!(
        acpi_processor_get_cstate_info(
            &mut s,
            fadt,
            false,
            |_| (-22, 0),
            |_| panic!("no verify"),
        ),
        Err(-22)
    );
    // FADT fallback failure propagates.
    let mut s = states();
    assert_eq!(
        acpi_processor_get_cstate_info(
            &mut s,
            FadtPowerInput {
                pblk: 0,
                fadt_flags: 0,
                c2_latency: 50,
                c3_latency: 500,
                num_online_cpus: 1,
                check_c2_mp: false,
            },
            true,
            |_| panic!("no eval"),
            |_| 0,
        ),
        Err(-19)
    );
}

#[test]
fn cst_dispatch() {
    assert_eq!(acpi_processor_get_power_info_cst(true, 0, 2), Err(-19));
    assert_eq!(acpi_processor_get_power_info_cst(false, -19, 0), Err(-19));
    assert_eq!(acpi_processor_get_power_info_cst(false, 0, 0), Err(-14));
    assert_eq!(acpi_processor_get_power_info_cst(false, 0, 3), Ok(true));
}
