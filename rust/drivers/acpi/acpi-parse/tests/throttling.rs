//! `_PTC` / `_TSS` / `_TSD` host cells
//! (drivers/acpi/processor_throttling.c:400-640).

use acpi_parse::cppc_probe::{
    CpcPkgEntry, NestedIntEntry, NestedIntPackage, DOMAIN_COORD_TYPE_HW_ALL,
    DOMAIN_COORD_TYPE_SW_ALL, DOMAIN_COORD_TYPE_SW_ANY,
};
use acpi_parse::throttling::*;

fn ptc_buf(bit_width: u8, bit_offset: u8, address: u64) -> PtcEntry {
    let mut buf = [0u8; 16];
    buf[1..3].copy_from_slice(&12u16.to_le_bytes());
    buf[4] = bit_width;
    buf[5] = bit_offset;
    buf[7..15].copy_from_slice(&address.to_le_bytes());
    PtcEntry::Buffer(buf)
}

#[test]
fn ptc_valid() {
    let regs = acpi_processor_get_throttling_control(Some(&[
        ptc_buf(8, 8, 0x4004),
        ptc_buf(32, 0, 0x4000),
    ]))
    .unwrap();
    assert_eq!(regs.control_register.bit_width, 8);
    assert_eq!(regs.control_register.address, 0x4004);
    assert_eq!(regs.status_register.bit_width, 32);
}

#[test]
fn ptc_rejections() {
    assert_eq!(acpi_processor_get_throttling_control(None), Err(-19));
    assert_eq!(
        acpi_processor_get_throttling_control(Some(&[ptc_buf(8, 0, 0)])),
        Err(-14)
    );
    // bit_width + bit_offset > 32.
    assert_eq!(
        acpi_processor_get_throttling_control(Some(&[
            ptc_buf(32, 1, 0),
            ptc_buf(8, 0, 0),
        ])),
        Err(-14)
    );
    assert_eq!(
        acpi_processor_get_throttling_control(Some(&[
            ptc_buf(8, 0, 0),
            PtcEntry::Other,
        ])),
        Err(-14)
    );
}

fn tx(freq: u64) -> TssEntry {
    TssEntry::Integers([freq, 200, 10, 0x21, 0x22])
}

#[test]
fn tss_valid() {
    let states = acpi_processor_get_throttling_states(
        Some(&[tx(100), tx(50), tx(12)]),
        true,
    )
    .unwrap();
    assert_eq!(states.state_count, 3);
    assert_eq!(states.states[0].freqpercentage, 100);
    assert_eq!(states.states[2].power, 200);
}

#[test]
fn tss_rejections() {
    assert_eq!(acpi_processor_get_throttling_states(None, true), Err(-19));
    assert_eq!(
        acpi_processor_get_throttling_states(Some(&[tx(0)]), true),
        Err(-14)
    );
    assert_eq!(
        acpi_processor_get_throttling_states(Some(&[TssEntry::Other]), true),
        Err(-14)
    );
    assert_eq!(
        acpi_processor_get_throttling_states(Some(&[tx(100)]), false),
        Err(-12)
    );
}

#[test]
fn reevaluate_tstate() {
    // Dead CPU: invalidated, no get/set.
    let mut t = TstateFlags {
        throttling_flag: true,
        state_count: 8,
        state: 2,
    };
    assert_eq!(
        acpi_processor_reevaluate_tstate(&mut t, true, || panic!("no get"), |_| panic!("no set")),
        0
    );
    assert!(!t.throttling_flag);
    // Zero state count: invalidated.
    t.state_count = 0;
    assert_eq!(
        acpi_processor_reevaluate_tstate(&mut t, false, || panic!("no get"), |_| panic!("no set")),
        0
    );
    // Live: re-read and reset to 0.
    let mut t = TstateFlags {
        throttling_flag: false,
        state_count: 8,
        state: 3,
    };
    let mut set_calls: Vec<i32> = Vec::new();
    assert_eq!(
        acpi_processor_reevaluate_tstate(&mut t, false, || 0, |s| {
            set_calls.push(s);
            0
        }),
        0
    );
    assert!(t.throttling_flag);
    assert_eq!(set_calls, vec![0]);
    // Get error clears the flag.
    let mut t = TstateFlags {
        throttling_flag: true,
        state_count: 8,
        state: 0,
    };
    assert_eq!(
        acpi_processor_reevaluate_tstate(&mut t, false, || -22, |_| panic!("no set")),
        -22
    );
    assert!(!t.throttling_flag);
    // Already at state 0: no set call.
    let mut t = TstateFlags {
        throttling_flag: true,
        state_count: 8,
        state: 0,
    };
    assert_eq!(
        acpi_processor_reevaluate_tstate(&mut t, false, || 0, |_| panic!("no set")),
        0
    );
}

#[test]
fn tstate_has_changed() {
    // ignore_tpc: no-op.
    assert_eq!(
        acpi_processor_tstate_has_changed(8, 3, true, || panic!("no get"), 0, 0, |_| panic!(
            "no set"
        )),
        0
    );
    // _TPC unsupported: -ENODEV.
    assert_eq!(
        acpi_processor_tstate_has_changed(8, 3, false, || Err(-19), 0, 0, |_| panic!("no set")),
        -19
    );
    // Limit >= state_count: -EINVAL.
    assert_eq!(
        acpi_processor_tstate_has_changed(8, 3, false, || Ok(8), 0, 0, |_| panic!("no set")),
        -22
    );
    // Current == limit: no set.
    assert_eq!(
        acpi_processor_tstate_has_changed(8, 3, false, || Ok(3), 0, 0, |_| panic!("no set")),
        0
    );
    // Current below limit: set to the limit.
    let mut set: Vec<i32> = Vec::new();
    assert_eq!(
        acpi_processor_tstate_has_changed(8, 1, false, || Ok(3), 0, 0, |s| {
            set.push(s);
            0
        }),
        0
    );
    assert_eq!(set, vec![3]);
    // Current above limit: thermal/user limits raise target.
    let mut set: Vec<i32> = Vec::new();
    assert_eq!(
        acpi_processor_tstate_has_changed(8, 6, false, || Ok(3), 5, 4, |s| {
            set.push(s);
            0
        }),
        0
    );
    assert_eq!(set, vec![5]);
    // Set error propagates.
    assert_eq!(
        acpi_processor_tstate_has_changed(8, 1, false, || Ok(3), 0, 0, |_| -22),
        -22
    );
}

fn cpu(domain: u64, nproc: u64, coord: u64) -> CpuTsd {
    CpuTsd {
        present: true,
        tsd_valid_flag: true,
        domain,
        num_processors: nproc,
        coord_type: coord,
    }
}

#[test]
fn tsd_coord_domains() {
    // Two domains of two + a singleton.
    let cpus = [
        cpu(1, 2, 0xfc),
        cpu(1, 2, 0xfc),
        cpu(2, 2, 0xfd),
        cpu(2, 2, 0xfd),
        cpu(3, 1, 0xfc),
    ];
    let shared = acpi_processor_update_tsd_coord(&cpus).unwrap();
    assert_eq!(shared[0], 0b00011);
    assert_eq!(shared[1], 0b00011);
    assert_eq!(shared[2], 0b01100);
    assert_eq!(shared[3], 0b01100);
    assert_eq!(shared[4], 0b10000);
    // Invalid tsd flag: self-only masks.
    let mut bad = cpus;
    bad[1].tsd_valid_flag = false;
    assert_eq!(acpi_processor_update_tsd_coord(&bad), Err(-22));
    // Mismatched num_processors in a domain: error.
    let mut bad = cpus;
    bad[1].num_processors = 3;
    assert_eq!(acpi_processor_update_tsd_coord(&bad), Err(-22));
    // Mismatched coord_type: error.
    let mut bad = cpus;
    bad[1].coord_type = 0xfd;
    assert_eq!(acpi_processor_update_tsd_coord(&bad), Err(-22));
    // Absent CPU is skipped.
    let mut sparse = cpus;
    sparse[1].present = false;
    let shared = acpi_processor_update_tsd_coord(&sparse).unwrap();
    assert_eq!(shared[1], 0);
    assert_eq!(shared[0], 0b00001);
}

#[test]
fn throttling_init_wrapper() {
    let cpus = [cpu(1, 1, 0xfc)];
    assert!(acpi_processor_throttling_init(&cpus).is_ok());
    let mut bad = cpus;
    bad[0].tsd_valid_flag = false;
    assert_eq!(acpi_processor_throttling_init(&bad), Err(-22));
}

#[test]
fn tpc_platform_limit() {
    assert_eq!(acpi_processor_get_platform_limit(Some(42), false), Ok(42));
    // Truncated to int, as upstream.
    assert_eq!(
        acpi_processor_get_platform_limit(Some(0x1_0000_0005), false),
        Ok(5)
    );
    assert_eq!(acpi_processor_get_platform_limit(None, false), Err(-19));
    // ignore_tpc: no evaluation, limit stays 0.
    assert_eq!(acpi_processor_get_platform_limit(None, true), Ok(0));
}

fn ni(v: u64) -> NestedIntEntry {
    NestedIntEntry::Integer(v)
}

fn tsd_pkg(inner: &[NestedIntEntry]) -> Vec<CpcPkgEntry> {
    vec![CpcPkgEntry::Nested(NestedIntPackage::from_slice(inner))]
}

#[test]
fn tsd_valid_coord_types() {
    for coord in [
        DOMAIN_COORD_TYPE_SW_ALL,
        DOMAIN_COORD_TYPE_SW_ANY,
        DOMAIN_COORD_TYPE_HW_ALL,
    ] {
        let out = acpi_processor_get_tsd(Some(&tsd_pkg(&[
            ni(5),
            ni(0),
            ni(0x2000),
            ni(coord),
            ni(4),
        ])))
        .unwrap();
        assert_eq!(out.tsd_valid_flag, 1);
        assert_eq!(out.shared_type, coord);
        assert_eq!(out.domain_info.domain, 0x2000);
    }
}

#[test]
fn tsd_unknown_coord_falls_back() {
    let out = acpi_processor_get_tsd(Some(&tsd_pkg(&[
        ni(5),
        ni(0),
        ni(0),
        ni(0x10),
        ni(1),
    ])))
    .unwrap();
    assert_eq!(out.tsd_valid_flag, 0);
    assert_eq!(out.shared_type, DOMAIN_COORD_TYPE_SW_ALL);
}

#[test]
fn tsd_rejections() {
    assert_eq!(acpi_processor_get_tsd(None), Err(-19));
    assert_eq!(acpi_processor_get_tsd(Some(&[])), Err(-14));
    assert_eq!(
        acpi_processor_get_tsd(Some(&[CpcPkgEntry::Integer(5)])),
        Err(-14)
    );
    let pkg = tsd_pkg(&[ni(5), ni(0)]);
    assert_eq!(acpi_processor_get_tsd(Some(&pkg)), Err(-14));
    let pkg = tsd_pkg(&[ni(4), ni(0), ni(0), ni(0xfd), ni(1)]);
    assert_eq!(acpi_processor_get_tsd(Some(&pkg)), Err(-14));
    let pkg = tsd_pkg(&[ni(5), ni(1), ni(0), ni(0xfd), ni(1)]);
    assert_eq!(acpi_processor_get_tsd(Some(&pkg)), Err(-14));
}
