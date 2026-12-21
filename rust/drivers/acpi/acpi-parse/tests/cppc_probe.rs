//! `acpi_cppc_processor_probe` host cells
//! (drivers/acpi/cppc_acpi.c:777-1010).

use acpi_parse::cppc_probe::*;

fn seams() -> CppcProbeSeams {
    CppcProbeSeams {
        osc_sb_cppc2_support_acked: true,
        osc_cpc_flexible_adr_space_confirmed: true,
        cpc_supported_by_cpu: false,
        cpc_ffh_supported: false,
    }
}

fn gas(space_id: u8, access_width: u8, address: u64, bit_width: u8) -> CpcPkgEntry {
    CpcPkgEntry::Gas(CpcReg {
        descriptor: 0,
        length: 0,
        space_id,
        bit_width,
        bit_offset: 0,
        access_width,
        address,
    })
}

/// A valid v4 package: NumEntries=25, rev=4, 23 entries.
fn v4_pkg() -> Vec<CpcPkgEntry> {
    let mut pkg = vec![CpcPkgEntry::Integer(25), CpcPkgEntry::Integer(4)];
    pkg.push(CpcPkgEntry::Integer(100)); // HIGHEST_PERF
    pkg.push(CpcPkgEntry::Integer(50)); // NOMINAL_PERF
    pkg.extend(std::iter::repeat_n(CpcPkgEntry::Integer(0), 21));
    pkg
}

#[test]
fn short_and_bad_headers() {
    assert_eq!(
        acpi_cppc_processor_probe(&[CpcPkgEntry::Integer(25)], 0, true, seams()),
        Err(E_ENODEV)
    );
    let mut pkg = v4_pkg();
    pkg[0] = CpcPkgEntry::Integer(1);
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_ENODATA));
    pkg[0] = CpcPkgEntry::Integer(99);
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_ENODATA));
    pkg = v4_pkg();
    pkg[0] = gas(0, 0, 0, 0);
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_ENODATA));
    pkg = v4_pkg();
    pkg[1] = CpcPkgEntry::Integer(256);
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_EINVAL));
    pkg = v4_pkg();
    pkg[1] = CpcPkgEntry::Integer(1);
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_ENODATA));
}

#[test]
fn revision_num_ent_rules() {
    // v2 requires exactly 21.
    let mut pkg = v4_pkg();
    pkg[1] = CpcPkgEntry::Integer(2);
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_ENODATA));
    // rev 5 with num_ent 26 (superset) clamps to v4/25.
    let mut pkg = vec![CpcPkgEntry::Integer(26), CpcPkgEntry::Integer(5)];
    pkg.extend(std::iter::repeat_n(CpcPkgEntry::Integer(1), 24));
    let probe = acpi_cppc_processor_probe(&pkg, 3, true, seams()).unwrap();
    assert_eq!(probe.desc.version, CPPC_V4_REV);
    assert_eq!(probe.desc.num_entries, CPPC_V4_NUM_ENT);
    assert_eq!(probe.desc.cpu_id, 3);
    // rev 5 with num_ent <= 25 is rejected.
    let mut pkg = vec![CpcPkgEntry::Integer(25), CpcPkgEntry::Integer(5)];
    pkg.extend(std::iter::repeat_n(CpcPkgEntry::Integer(1), 23));
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_ENODATA));
}

#[test]
fn valid_v4_populates_regs() {
    let probe = acpi_cppc_processor_probe(&v4_pkg(), 0, true, seams()).unwrap();
    assert_eq!(probe.desc.cpc_regs[HIGHEST_PERF].int_value, 100);
    assert_eq!(probe.desc.cpc_regs[NOMINAL_PERF].int_value, 50);
    assert_eq!(probe.pcc_subspace_id, -1);
    // DESIRED_PERF is 0 and AUTO_SEL_ENABLE is 0: warn.
    assert!(probe.desired_perf_warn);
}

#[test]
fn pcc_subspace_extract_and_mismatch() {
    let mut pkg = v4_pkg();
    pkg[2] = gas(ACPI_ADR_SPACE_PLATFORM_COMM, 2, 0, 32);
    let probe = acpi_cppc_processor_probe(&pkg, 0, true, seams()).unwrap();
    assert_eq!(probe.pcc_subspace_id, 2);
    assert_eq!(
        probe.desc.cpc_regs[HIGHEST_PERF].obj_type,
        ACPI_TYPE_BUFFER
    );
    pkg[3] = gas(ACPI_ADR_SPACE_PLATFORM_COMM, 3, 0, 32);
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_ENODATA));
}

#[test]
fn epps_narrow_width_rejected() {
    let mut pkg = v4_pkg();
    pkg[2 + ENERGY_PERF] = gas(ACPI_ADR_SPACE_SYSTEM_MEMORY, 1, 0x1000, 4);
    assert_eq!(
        acpi_cppc_processor_probe(&pkg, 0, true, seams()),
        Err(E_EOPNOTSUPP)
    );
    // A null register is exempt from the width rule.
    pkg[2 + ENERGY_PERF] = gas(ACPI_ADR_SPACE_SYSTEM_MEMORY, 0, 0, 0);
    assert!(acpi_cppc_processor_probe(&pkg, 0, true, seams()).is_ok());
}

#[test]
fn system_io_and_unsupported_space() {
    let mut pkg = v4_pkg();
    pkg[2] = gas(ACPI_ADR_SPACE_SYSTEM_IO, 4, 0x60, 32);
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_ENODATA));
    pkg[2] = gas(ACPI_ADR_SPACE_SYSTEM_IO, 2, 0x10000, 16);
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_ENODATA));
    pkg[2] = gas(ACPI_ADR_SPACE_SYSTEM_IO, 2, 0x60, 16);
    assert!(acpi_cppc_processor_probe(&pkg, 0, true, seams()).is_ok());
    pkg[2] = gas(9, 0, 0, 0);
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_ENODATA));
    pkg[2] = gas(ACPI_ADR_SPACE_FIXED_HARDWARE, 0, 0, 32);
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_ENODATA));
    let mut s = seams();
    s.cpc_ffh_supported = true;
    assert!(acpi_cppc_processor_probe(&pkg, 0, true, s).is_ok());
}

#[test]
fn resource_priority_package_leg() {
    let mut pkg = v4_pkg();
    pkg[2 + RESOURCE_PRIORITY] = CpcPkgEntry::Package;
    let probe = acpi_cppc_processor_probe(&pkg, 0, true, seams()).unwrap();
    assert_eq!(
        probe.desc.cpc_regs[RESOURCE_PRIORITY].obj_type,
        ACPI_TYPE_INTEGER
    );
    assert_eq!(probe.desc.cpc_regs[RESOURCE_PRIORITY].int_value, 0);
    // A package elsewhere is invalid.
    pkg[2] = CpcPkgEntry::Package;
    assert_eq!(acpi_cppc_processor_probe(&pkg, 0, true, seams()), Err(E_ENODATA));
}

fn psd_pkg(inner: &[NestedIntEntry]) -> Vec<CpcPkgEntry> {
    vec![CpcPkgEntry::Nested(NestedIntPackage::from_slice(inner))]
}

fn ni(v: u64) -> NestedIntEntry {
    NestedIntEntry::Integer(v)
}

#[test]
fn psd_optional_and_valid() {
    let mut info = AcpiPsdPackage::default();
    // AE_NOT_FOUND: optional, returns 0, info untouched.
    assert_eq!(acpi_get_psd(None, &mut info), 0);
    assert_eq!(info, AcpiPsdPackage::default());
    let pkg = psd_pkg(&[
        ni(5),
        ni(0),
        ni(0x1000),
        ni(DOMAIN_COORD_TYPE_HW_ALL),
        ni(2),
    ]);
    assert_eq!(acpi_get_psd(Some(&pkg), &mut info), 0);
    assert_eq!(info.domain, 0x1000);
    assert_eq!(info.coord_type, DOMAIN_COORD_TYPE_HW_ALL);
    assert_eq!(info.num_processors, 2);
}

#[test]
fn psd_rejections() {
    let mut info = AcpiPsdPackage::default();
    // Wrong outer count.
    assert_eq!(acpi_get_psd(Some(&[]), &mut info), E_EFAULT);
    // Non-package element.
    assert_eq!(
        acpi_get_psd(Some(&[CpcPkgEntry::Integer(5)]), &mut info),
        E_EFAULT
    );
    // Short inner package.
    let pkg = psd_pkg(&[ni(5), ni(0)]);
    assert_eq!(acpi_get_psd(Some(&pkg), &mut info), E_EFAULT);
    // Non-integer element.
    let pkg = psd_pkg(&[
        ni(5),
        ni(0),
        NestedIntEntry::Other,
        ni(0xfd),
        ni(1),
    ]);
    assert_eq!(acpi_get_psd(Some(&pkg), &mut info), E_EFAULT);
    // Wrong num_entries / revision / coord_type.
    let mk = |n: u64, r: u64, c: u64| {
        psd_pkg(&[ni(n), ni(r), ni(0), ni(c), ni(1)])
    };
    assert_eq!(acpi_get_psd(Some(&mk(4, 0, 0xfd)), &mut info), E_EFAULT);
    assert_eq!(acpi_get_psd(Some(&mk(5, 1, 0xfd)), &mut info), E_EFAULT);
    assert_eq!(acpi_get_psd(Some(&mk(5, 0, 0x10)), &mut info), E_EFAULT);
    assert_eq!(acpi_get_psd(Some(&mk(5, 0, 0xfc)), &mut info), 0);
    assert_eq!(acpi_get_psd(Some(&mk(5, 0, 0xfe)), &mut info), 0);
}

#[test]
fn v2_tail_fill() {
    let mut pkg = vec![CpcPkgEntry::Integer(21), CpcPkgEntry::Integer(2)];
    pkg.extend(std::iter::repeat_n(CpcPkgEntry::Integer(7), 19));
    let probe = acpi_cppc_processor_probe(&pkg, 0, true, seams()).unwrap();
    assert_eq!(probe.desc.num_entries, 21);
    // Regs 19..23 are tail-filled unsupported.
    for idx in 19..MAX_CPC_REG_ENT {
        assert_eq!(probe.desc.cpc_regs[idx].int_value, 0);
        assert!(!probe.desc.cpc_regs[idx].supported());
    }
}
