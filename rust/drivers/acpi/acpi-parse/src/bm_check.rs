//! `acpi_processor_power_init_bm_check()`
//! (arch/x86/kernel/acpi/cstate.c:32-108): the
//! bus-mastering check/control determination from
//! CPU vendor, family/model, and feature flags.

pub const X86_VENDOR_INTEL: u32 = 0;
pub const X86_VENDOR_CENTAUR: u32 = 5;
pub const X86_VENDOR_ZHAOXIN: u32 = 10;
/// `INTEL_CORE2_MEROM` = IFM(6, 0x0F).
pub const INTEL_CORE2_MEROM: u32 = 0x60f;
/// `INTEL_FAM6_LAST` = IFM(6, 0xFF).
pub const INTEL_FAM6_LAST: u32 = 0x6ff;

/// The CPU inputs to the determination.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BmCheckCpu {
    pub vendor: u32,
    pub family: u32,
    pub model: u32,
    pub stepping: u32,
    /// `x86_vfm` = family << 8 | model.
    pub vfm: u32,
    pub has_zen: bool,
}

/// `struct acpi_processor_flags` bm fields.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BmFlags {
    pub bm_check: bool,
    pub bm_control: bool,
}

/// `acpi_processor_power_init_bm_check()` over the
/// value model. `bm_control` starts true in upstream
/// (the flags are zeroed by the caller only for
/// `bm_check`; the C code only ever clears
/// `bm_control`).
pub fn acpi_processor_power_init_bm_check(
    cpu: &BmCheckCpu,
    num_online_cpus: u32,
    mut flags: BmFlags,
) -> BmFlags {
    flags.bm_check = false;
    if num_online_cpus == 1 || cpu.vendor == X86_VENDOR_INTEL {
        flags.bm_check = true;
    }
    if cpu.vendor == X86_VENDOR_INTEL
        && (cpu.family > 15 || (cpu.vfm >= INTEL_CORE2_MEROM && cpu.vfm <= INTEL_FAM6_LAST))
    {
        flags.bm_control = false;
    }
    if cpu.vendor == X86_VENDOR_CENTAUR
        && (cpu.family > 6 || (cpu.family == 6 && cpu.model == 0x0f && cpu.stepping >= 0x0e))
    {
        flags.bm_check = true;
        flags.bm_control = false;
    }
    if cpu.vendor == X86_VENDOR_ZHAOXIN {
        flags.bm_check = true;
        flags.bm_control = false;
    }
    if cpu.has_zen {
        flags.bm_check = true;
        flags.bm_control = false;
    }
    flags
}
