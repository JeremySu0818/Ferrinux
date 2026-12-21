//! `acpi_processor_power_init_bm_check` host cells
//! (arch/x86/kernel/acpi/cstate.c:32-108).

use acpi_parse::bm_check::*;

fn flags() -> BmFlags {
    BmFlags {
        bm_check: false,
        bm_control: true,
    }
}

#[test]
fn up_cpu_always_checks() {
    let cpu = BmCheckCpu {
        vendor: 2, // AMD
        family: 15,
        model: 0,
        stepping: 0,
        vfm: 0xf00,
        has_zen: false,
    };
    let f = acpi_processor_power_init_bm_check(&cpu, 1, flags());
    assert!(f.bm_check);
    assert!(f.bm_control);
}

#[test]
fn intel_smp_and_modern_control() {
    let cpu = BmCheckCpu {
        vendor: X86_VENDOR_INTEL,
        family: 6,
        model: 0x1a,
        stepping: 0,
        vfm: 0x61a,
        has_zen: false,
    };
    let f = acpi_processor_power_init_bm_check(&cpu, 4, flags());
    assert!(f.bm_check);
    assert!(!f.bm_control); // Merom..FAM6_LAST range
    // Old Intel (family 6, model 0x06): bm_control stays.
    let cpu = BmCheckCpu {
        vfm: 0x606,
        ..cpu
    };
    let f = acpi_processor_power_init_bm_check(&cpu, 4, flags());
    assert!(f.bm_check);
    assert!(f.bm_control);
    // Family > 15 clears bm_control.
    let cpu = BmCheckCpu {
        family: 16,
        vfm: 0x1000,
        ..cpu
    };
    let f = acpi_processor_power_init_bm_check(&cpu, 4, flags());
    assert!(!f.bm_control);
}

#[test]
fn centaur_and_zhaoxin() {
    let cpu = BmCheckCpu {
        vendor: X86_VENDOR_CENTAUR,
        family: 6,
        model: 0x0f,
        stepping: 0x0e,
        vfm: 0x60f,
        has_zen: false,
    };
    let f = acpi_processor_power_init_bm_check(&cpu, 4, flags());
    assert!(f.bm_check);
    assert!(!f.bm_control);
    let cpu = BmCheckCpu {
        stepping: 0x0d,
        ..cpu
    };
    let f = acpi_processor_power_init_bm_check(&cpu, 4, flags());
    assert!(!f.bm_check);
    let cpu = BmCheckCpu {
        vendor: X86_VENDOR_ZHAOXIN,
        ..cpu
    };
    let f = acpi_processor_power_init_bm_check(&cpu, 4, flags());
    assert!(f.bm_check);
    assert!(!f.bm_control);
}

#[test]
fn zen_feature() {
    let cpu = BmCheckCpu {
        vendor: 2,
        family: 25,
        model: 1,
        stepping: 0,
        vfm: 0x1901,
        has_zen: true,
    };
    let f = acpi_processor_power_init_bm_check(&cpu, 4, flags());
    assert!(f.bm_check);
    assert!(!f.bm_control);
}
