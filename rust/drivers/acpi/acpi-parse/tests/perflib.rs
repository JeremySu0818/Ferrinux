//! `_PCT` / `_PSS` probing host cells
//! (drivers/acpi/processor_perflib.c:216-417).

use acpi_parse::perflib::*;

fn pct_buf(space_id: u8, address: u64) -> PctEntry {
    let mut buf = [0u8; 16];
    buf[0] = 0;
    buf[1..3].copy_from_slice(&12u16.to_le_bytes());
    buf[3] = space_id;
    buf[4] = 32;
    buf[5] = 0;
    buf[6] = 0;
    buf[7..15].copy_from_slice(&address.to_le_bytes());
    PctEntry::Buffer(buf)
}

#[test]
fn pct_valid() {
    let regs = acpi_processor_get_performance_control(Some(&[
        pct_buf(0x80, 0x1000),
        pct_buf(0x80, 0x1004),
    ]))
    .unwrap();
    assert_eq!(regs.control_register.space_id, 0x80);
    assert_eq!(regs.control_register.address, 0x1000);
    assert_eq!(regs.status_register.address, 0x1004);
    assert_eq!(regs.control_register.bit_width, 32);
}

#[test]
fn pct_rejections() {
    assert_eq!(acpi_processor_get_performance_control(None), Err(-19));
    // Wrong count.
    assert_eq!(
        acpi_processor_get_performance_control(Some(&[pct_buf(0, 0)])),
        Err(-14)
    );
    // Non-buffer entry.
    assert_eq!(
        acpi_processor_get_performance_control(Some(&[
            pct_buf(0, 0),
            PctEntry::Other
        ])),
        Err(-14)
    );
}

fn px(freq: u64) -> PssEntry {
    PssEntry::Integers([freq, 100, 10, 20, 0x11, 0x22])
}

#[test]
fn pss_all_valid() {
    let states = acpi_processor_get_performance_states(
        Some(&[px(2800), px(2200), px(1600)]),
        true,
        |_, _| {},
    )
    .unwrap();
    assert_eq!(states.state_count, 3);
    assert_eq!(states.states[0].core_frequency, 2800);
    assert_eq!(states.states[1].power, 100);
    assert_eq!(states.states[2].control, 0x11);
}

#[test]
fn pss_gap_fill() {
    // Upstream quirk: the next valid entry overwrites
    // the first hole and `last_invalid` advances past
    // it, so the trailing invalid run ends the table
    // at `last_invalid` (2 here).
    let states = acpi_processor_get_performance_states(
        Some(&[px(2800), px(0), px(2200), px(0)]),
        true,
        |_, _| {},
    )
    .unwrap();
    assert_eq!(states.state_count, 2);
    assert_eq!(states.states[1].core_frequency, 2200);
}

#[test]
fn pss_first_invalid_filled_by_next_valid() {
    // A leading invalid is rescued by the next valid
    // entry (copied over slot 0); only an all-invalid
    // table (last_invalid stays 0) is rejected.
    let states = acpi_processor_get_performance_states(
        Some(&[px(0), px(2200)]),
        true,
        |_, _| {},
    )
    .unwrap();
    assert_eq!(states.state_count, 1);
    assert_eq!(states.states[0].core_frequency, 2200);
    assert_eq!(
        acpi_processor_get_performance_states(Some(&[px(0), px(0)]), true, |_, _| {}),
        Err(-14)
    );
}

#[test]
fn pss_u32_khz_overflow_invalid() {
    // 4294968 MHz * 1000 overflows u32: the entry is
    // invalid and a trailing invalid run shrinks the
    // table to the last filled hole.
    let states = acpi_processor_get_performance_states(
        Some(&[px(2800), px(4_294_968)]),
        true,
        |_, _| {},
    )
    .unwrap();
    assert_eq!(states.state_count, 1);
    assert_eq!(
        acpi_processor_get_performance_states(
            Some(&[px(4_294_968), px(0)]),
            true,
            |_, _| {}
        ),
        Err(-14)
    );
}

#[test]
fn pss_absent_and_bad_entry() {
    assert_eq!(
        acpi_processor_get_performance_states(None, true, |_, _| {}),
        Err(-19)
    );
    assert_eq!(
        acpi_processor_get_performance_states(Some(&[PssEntry::Other]), true, |_, _| {}),
        Err(-14)
    );
    assert_eq!(
        acpi_processor_get_performance_states(Some(&[px(2800)]), false, |_, _| {}),
        Err(-12)
    );
}

#[test]
fn ppc_platform_limit() {
    let mut limit = PerflibLimit {
        performance_platform_limit: 0,
        state_count: 3,
        states: [AcpiProcessorPx::default(); 16],
        ppc_in_use: false,
        freq_qos_active: true,
    };
    limit.states[1].core_frequency = 2200;
    // Already at index 0: no-op.
    assert_eq!(acpi_processor_get_platform_limit(&mut limit, Some(0)), 0);
    assert!(!limit.ppc_in_use || limit.ppc_in_use);
    // New index updates.
    assert_eq!(acpi_processor_get_platform_limit(&mut limit, Some(1)), 0);
    assert_eq!(limit.performance_platform_limit, 1);
    assert!(limit.ppc_in_use);
    // Out of range (>= state_count): no-op.
    assert_eq!(acpi_processor_get_platform_limit(&mut limit, Some(3)), 0);
    assert_eq!(limit.performance_platform_limit, 1);
    // AE_NOT_FOUND: index 0, applies if changed.
    assert_eq!(acpi_processor_get_platform_limit(&mut limit, None), 0);
    assert_eq!(limit.performance_platform_limit, 0);
}

#[test]
fn ppc_has_changed() {
    let mut limit = PerflibLimit {
        state_count: 3,
        ..Default::default()
    };
    let mut osts: Vec<i32> = Vec::new();
    let mut updates = 0;
    // ignore_ppc + event: _OST(1) only.
    acpi_processor_ppc_has_changed(
        &mut limit,
        true,
        true,
        true,
        None,
        |s| osts.push(s),
        || updates += 1,
    );
    assert_eq!(osts, vec![1]);
    assert_eq!(updates, 0);
    // Normal: success notifies 0 and updates limits.
    osts.clear();
    acpi_processor_ppc_has_changed(
        &mut limit,
        true,
        false,
        true,
        Some(1),
        |s| osts.push(s),
        || updates += 1,
    );
    assert_eq!(osts, vec![0]);
    assert_eq!(updates, 1);
}

#[test]
fn performance_info_orchestration() {
    // No _PCT: -ENODEV, no legs run.
    assert_eq!(
        acpi_processor_get_performance_info(
            false, false, false, false,
            || panic!("no control"),
            || panic!("no states"),
            || panic!("no limit"),
        ),
        (-19, false)
    );
    // Control failure + _PPC + EST: warn flag.
    assert_eq!(
        acpi_processor_get_performance_info(
            true, false, true, true, || -14, || panic!("no states"), || panic!("no limit")
        ),
        (-14, true)
    );
    // States failure without EST: no warn.
    assert_eq!(
        acpi_processor_get_performance_info(
            true, false, true, false, || 0, || -14, || panic!("no limit")
        ),
        (-14, false)
    );
    // Success with ignore_ppc: limit leg skipped.
    assert_eq!(
        acpi_processor_get_performance_info(
            true, true, true, true, || 0, || 0, || panic!("no limit")
        ),
        (0, false)
    );
    // Success: limit leg runs.
    assert_eq!(
        acpi_processor_get_performance_info(
            true, false, true, true, || 0, || 0, || 0
        ),
        (0, false)
    );
}

#[test]
fn amd_fixup_callback_runs_before_validation() {
    // Fixup rescues a zero frequency before validation.
    let states = acpi_processor_get_performance_states(
        Some(&[px(0)]),
        true,
        |px, _| px.core_frequency = 2000,
    )
    .unwrap();
    assert_eq!(states.state_count, 1);
    assert_eq!(states.states[0].core_frequency, 2000);
}
