//! `_LPI` evaluation host cells
//! (drivers/acpi/acpi_processor.c:1006-1185).

use acpi_parse::lpi::*;

fn int(v: u64) -> LpiEntry {
    LpiEntry::Integer(v)
}

fn ffh_buf(address: u64, space_id: u8) -> LpiEntry {
    let mut buf = [0u8; 16];
    buf[3] = space_id;
    buf[4] = 64;
    buf[7..15].copy_from_slice(&address.to_le_bytes());
    LpiEntry::Buffer(buf)
}

fn desc_str(text: &[u8]) -> LpiEntry {
    let mut arr = [0u8; 32];
    arr[..text.len()].copy_from_slice(text);
    LpiEntry::String(arr)
}

/// A 10-element state package: residency, wake, flags,
/// arch_flags, res_cnt_freq, enable_parent, entry,
/// counters, desc.
fn state_pkg(entry: LpiEntry, residency: LpiEntry, wake: LpiEntry) -> LpiStatePackage {
    LpiStatePackage::from_slice(&[
        residency,
        wake,
        int(1),  // flags
        int(2),  // arch_flags
        int(3),  // res_cnt_freq
        int(0),  // enable_parent_state
        entry,
        int(0), // residency counter
        int(0), // usage counter
        desc_str(b"C3"),
    ])
}

#[test]
fn integer_entry_method() {
    let pkg = state_pkg(int(0x1234), int(100), int(50));
    let state = process_lpi_state_package(&pkg, 1, false).unwrap();
    assert_eq!(state.entry_method, ACPI_CSTATE_INTEGER);
    assert_eq!(state.address, 0x1234);
    assert_eq!(state.min_residency, 100);
    assert_eq!(state.wake_latency, 50);
    assert_eq!(state.flags, 1);
    assert_eq!(state.index, 1);
    assert_eq!(&state.desc[..2], b"C3");
}

#[test]
fn ffh_entry_method_and_space_gate() {
    let pkg = state_pkg(ffh_buf(0x2000, 0x7f), int(10), int(10));
    let state = process_lpi_state_package(&pkg, 2, false).unwrap();
    assert_eq!(state.entry_method, ACPI_CSTATE_FFH);
    assert_eq!(state.address, 0x2000);
    // Non-FFH space: state skipped.
    let pkg = state_pkg(ffh_buf(0x2000, 0), int(10), int(10));
    assert_eq!(process_lpi_state_package(&pkg, 2, false), None);
    // Bad entry-method type: skipped.
    let pkg = state_pkg(LpiEntry::Other, int(10), int(10));
    assert_eq!(process_lpi_state_package(&pkg, 2, false), None);
}

#[test]
fn strict_defaults() {
    // Non-strict: missing residency/wake default to 10.
    let mut pkg = state_pkg(int(0x1), LpiEntry::Other, LpiEntry::Other);
    pkg.entries[4] = LpiEntry::Other; // res_cnt_freq
    let state = process_lpi_state_package(&pkg, 1, false).unwrap();
    assert_eq!(state.min_residency, 10);
    assert_eq!(state.wake_latency, 10);
    assert_eq!(state.res_cnt_freq, 1);
    // Strict: missing residency or wake skips the state.
    assert_eq!(process_lpi_state_package(&pkg, 1, true), None);
    let pkg = state_pkg(int(0x1), int(5), LpiEntry::Other);
    assert_eq!(process_lpi_state_package(&pkg, 1, true), None);
    assert!(process_lpi_state_package(&pkg, 1, false).is_some());
}

#[test]
fn short_package_skipped() {
    let pkg = LpiStatePackage::from_slice(&[int(1), int(2), int(3), int(4), int(5), int(6)]);
    assert_eq!(process_lpi_state_package(&pkg, 1, false), None);
}

#[test]
fn first_level_filtering() {
    let ffh = state_pkg(ffh_buf(0x2000, 0x7f), int(10), int(10));
    let int_pkg = state_pkg(int(0x1), int(10), int(10));
    let pkg = [
        LpiTopEntry::Integer(0),
        LpiTopEntry::Integer(0),
        LpiTopEntry::Integer(2),
        LpiTopEntry::StatePackage(ffh),
        LpiTopEntry::StatePackage(int_pkg),
    ];
    let evaluated = acpi_processor_evaluate_lpi(Some(&pkg), true, false).unwrap();
    let mut out = [None; 8];
    // Integer-entry state is skipped; FFH state kept.
    assert_eq!(extract_lpi_first_level(&evaluated, &mut out), 1);
    assert_eq!(out[0].unwrap().entry_method, ACPI_CSTATE_FFH);
    // Disabled flag: skipped too.
    let mut disabled = ffh;
    disabled.entries[2] = int(0);
    let pkg = [
        LpiTopEntry::Integer(0),
        LpiTopEntry::Integer(0),
        LpiTopEntry::Integer(1),
        LpiTopEntry::StatePackage(disabled),
    ];
    let evaluated = acpi_processor_evaluate_lpi(Some(&pkg), true, false).unwrap();
    let mut out = [None; 8];
    assert_eq!(extract_lpi_first_level(&evaluated, &mut out), 0);
}

fn lpi_state(entry_method: u8, address: u64, flags: u32) -> AcpiLpiState {
    AcpiLpiState {
        min_residency: 100,
        wake_latency: 20,
        flags,
        arch_flags: 1,
        res_cnt_freq: 1,
        enable_parent_state: 2,
        address,
        index: 1,
        entry_method,
        desc: [0; 32],
    }
}

#[test]
fn combine_states_merging() {
    let local = lpi_state(ACPI_CSTATE_FFH, 0x1000, 1);
    // Integer parent: addresses add.
    let mut parent = lpi_state(ACPI_CSTATE_INTEGER, 0x80, 3);
    parent.index = 2;
    let mut result = AcpiLpiState::default();
    assert!(combine_lpi_states(&local, &parent, &mut result));
    assert_eq!(result.address, 0x1080);
    assert_eq!(result.entry_method, ACPI_CSTATE_FFH);
    assert_eq!(result.index, 2);
    assert_eq!(result.flags, 3);
    // Autopromotable (address 0): refuse.
    parent.address = 0;
    assert!(!combine_lpi_states(&local, &parent, &mut result));
    // FFH parent: parent address wins.
    let parent = lpi_state(ACPI_CSTATE_FFH, 0x3000, 1);
    assert!(combine_lpi_states(&local, &parent, &mut result));
    assert_eq!(result.address, 0x3000);
}

#[test]
fn flatten_states_hierarchy() {
    let mut local = lpi_state(ACPI_CSTATE_FFH, 0x1000, 1);
    local.desc[..2].copy_from_slice(b"C1");
    let mut parent = lpi_state(ACPI_CSTATE_INTEGER, 0x80, 1);
    parent.index = 1;
    parent.desc[..2].copy_from_slice(b"P1");
    let prev_entries = [Some(local), None, None, None, None, None, None, None];
    let mut out = [None; 8];
    let count = flatten_lpi_states(&prev_entries, &[0], &[Some(parent)], &mut out, 0);
    assert_eq!(count, 1);
    assert_eq!(out[0].unwrap().address, 0x1080);
    assert_eq!(&out[0].unwrap().desc[..5], b"C1+P1");
    // Parent index above enable_parent_state: skipped.
    parent.index = 3;
    let count = flatten_lpi_states(&prev_entries, &[0], &[Some(parent)], &mut out, 0);
    assert_eq!(count, 0);
    // Disabled parent: skipped.
    parent.index = 1;
    parent.flags = 0;
    let count = flatten_lpi_states(&prev_entries, &[0], &[Some(parent)], &mut out, 0);
    assert_eq!(count, 0);
}

#[test]
fn evaluate_lpi_gate() {
    let good = state_pkg(int(0x1), int(10), int(10));
    let pkg = [
        LpiTopEntry::Integer(0),
        LpiTopEntry::Integer(0),
        LpiTopEntry::Integer(1),
        LpiTopEntry::StatePackage(good),
    ];
    let states = acpi_processor_evaluate_lpi(Some(&pkg), true, false).unwrap();
    assert_eq!(states.size, 1);
    assert_eq!(states.entries[0].unwrap().address, 0x1);
    // Absent.
    assert_eq!(acpi_processor_evaluate_lpi(None, true, false), Err(-19));
    // Short package.
    assert_eq!(
        acpi_processor_evaluate_lpi(Some(&pkg[..3]), true, false),
        Err(-61)
    );
    // Count mismatch.
    let bad = [
        LpiTopEntry::Integer(0),
        LpiTopEntry::Integer(0),
        LpiTopEntry::Integer(2),
        LpiTopEntry::StatePackage(good),
    ];
    assert_eq!(acpi_processor_evaluate_lpi(Some(&bad), true, false), Err(-61));
    // Zero count.
    let bad = [
        LpiTopEntry::Integer(0),
        LpiTopEntry::Integer(0),
        LpiTopEntry::Integer(0),
    ];
    assert_eq!(acpi_processor_evaluate_lpi(Some(&bad), true, false), Err(-61));
    // Alloc failure.
    assert_eq!(acpi_processor_evaluate_lpi(Some(&pkg), false, false), Err(-12));
}
