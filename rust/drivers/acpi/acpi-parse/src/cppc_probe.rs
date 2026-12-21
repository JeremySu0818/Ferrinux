//! `acpi_cppc_processor_probe()` (drivers/acpi/cppc_acpi.c:777-1010):
//! `_CPC` package validation and `struct cpc_desc`
//! population — NumEntries / revision gates, the
//! revision/num-ent superset rule, per-register
//! integer/GAS classification, PCC subspace extraction,
//! SystemIO width/address checks, the resource-priority
//! package leg, and the tail fill. The caller supplies
//! the evaluated `_CPC` package; `_PSD` parsing,
//! `pcc_data_alloc`, `ioremap`, the OSC ack state and
//! the CPU-capability probes are recorded seams.
//!
//! Errno mapping (upstream `ret`): `-ENODATA` is the
//! default failure, `-ENODEV` for a missing/short
//! package, `-EINVAL` for a revision over `U8_MAX`,
//! `-EOPNOTSUPP` for a narrow EPP register.

pub const CPPC_V2_REV: u64 = 2;
pub const CPPC_V3_REV: u64 = 3;
pub const CPPC_V4_REV: u64 = 4;
pub const CPPC_V2_NUM_ENT: u64 = 21;
pub const CPPC_V3_NUM_ENT: u64 = 23;
pub const CPPC_V4_NUM_ENT: u64 = 25;
pub const MAX_CPC_REG_ENT: usize = 23;

/// Register indices into `cpc_regs[]` (cppc_acpi.h).
pub const HIGHEST_PERF: usize = 0;
pub const NOMINAL_PERF: usize = 1;
pub const LOW_NON_LINEAR_PERF: usize = 2;
pub const LOWEST_PERF: usize = 3;
pub const GUARANTEED_PERF: usize = 4;
pub const DESIRED_PERF: usize = 5;
pub const MIN_PERF: usize = 6;
pub const MAX_PERF: usize = 7;
pub const PERF_REDUC_TOLERANCE: usize = 8;
pub const TIME_WINDOW: usize = 9;
pub const CTR_WRAP_TIME: usize = 10;
pub const REFERENCE_CTR: usize = 11;
pub const DELIVERED_CTR: usize = 12;
pub const PERF_LIMITED: usize = 13;
pub const ENABLE: usize = 14;
pub const AUTO_SEL_ENABLE: usize = 15;
pub const AUTO_ACT_WINDOW: usize = 16;
pub const ENERGY_PERF: usize = 17;
pub const REFERENCE_PERF: usize = 18;
pub const LOWEST_FREQ: usize = 19;
pub const NOMINAL_FREQ: usize = 20;
pub const OSPM_NOMINAL_PERF: usize = 21;
pub const RESOURCE_PRIORITY: usize = 22;

pub const ACPI_ADR_SPACE_SYSTEM_MEMORY: u8 = 0;
pub const ACPI_ADR_SPACE_SYSTEM_IO: u8 = 1;
pub const ACPI_ADR_SPACE_PLATFORM_COMM: u8 = 10;
pub const ACPI_ADR_SPACE_FIXED_HARDWARE: u8 = 0x7f;

/// `OVER_16BTS_MASK` (cppc_acpi.c:163).
pub const OVER_16BTS_MASK: u64 = !0xFFFF;

/// `ACPI_TYPE_INTEGER` / `ACPI_TYPE_BUFFER` /
/// `ACPI_TYPE_PACKAGE` (actypes.h).
pub const ACPI_TYPE_INTEGER: u32 = 1;
pub const ACPI_TYPE_BUFFER: u32 = 2;
pub const ACPI_TYPE_PACKAGE: u32 = 4;

/// Negative errnos returned by the probe.
/// `ACPI_PSD_REV0_ENTRIES` / `ACPI_PSD_REV0_REVISION`
/// (include/acpi/processor.h).
pub const ACPI_PSD_REV0_ENTRIES: u64 = 5;
pub const ACPI_PSD_REV0_REVISION: u64 = 0;
/// `DOMAIN_COORD_TYPE_*` (processor.h).
pub const DOMAIN_COORD_TYPE_SW_ALL: u64 = 0xfc;
pub const DOMAIN_COORD_TYPE_SW_ANY: u64 = 0xfd;
pub const DOMAIN_COORD_TYPE_HW_ALL: u64 = 0xfe;

/// One entry of a nested integer package: only the
/// `acpi_extract_package` "NNNNN" shape is modeled.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum NestedIntEntry {
    Integer(u64),
    Other,
}

/// A nested evaluated integer package, fixed capacity 8.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NestedIntPackage {
    pub entries: [NestedIntEntry; 8],
    pub len: usize,
}

impl NestedIntPackage {
    pub fn from_slice(entries: &[NestedIntEntry]) -> NestedIntPackage {
        let mut arr = [NestedIntEntry::Other; 8];
        let n = entries.len().min(8);
        arr[..n].copy_from_slice(&entries[..n]);
        NestedIntPackage {
            entries: arr,
            len: entries.len(),
        }
    }
}

/// `struct acpi_psd_package` (processor.h): the
/// `domain_info` of `struct cpc_desc`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiPsdPackage {
    pub num_entries: u64,
    pub revision: u64,
    pub domain: u64,
    pub coord_type: u64,
    pub num_processors: u64,
}

/// `acpi_get_psd()` (cppc_acpi.c:479-545) over the value
/// model. `psd_pkg` is the evaluated `_PSD` package:
/// `None` models `AE_NOT_FOUND` (optional → 0); the
/// package must hold exactly one sub-package of five
/// integers (`acpi_extract_package` "NNNNN"). On
/// success `domain_info` is filled; every rejection is
/// `-EFAULT` (upstream `result` stays `-EFAULT` on all
/// validation failures).
pub fn acpi_get_psd(
    psd_pkg: Option<&[CpcPkgEntry]>,
    domain_info: &mut AcpiPsdPackage,
) -> i32 {
    let Some(pkg) = psd_pkg else {
        return 0;
    };
    if pkg.len() != 1 {
        return E_EFAULT;
    }
    let CpcPkgEntry::Nested(inner) = pkg[0] else {
        return E_EFAULT;
    };
    // The "NNNNN" extract: the sub-package must hold
    // exactly five integers.
    if inner.len != 5 {
        return E_EFAULT;
    }
    let mut vals = [0u64; 5];
    for (slot, entry) in vals.iter_mut().zip(inner.entries.iter().take(5)) {
        let NestedIntEntry::Integer(v) = entry else {
            return E_EFAULT;
        };
        *slot = *v;
    }
    *domain_info = AcpiPsdPackage {
        num_entries: vals[0],
        revision: vals[1],
        domain: vals[2],
        coord_type: vals[3],
        num_processors: vals[4],
    };
    if domain_info.num_entries != ACPI_PSD_REV0_ENTRIES {
        return E_EFAULT;
    }
    if domain_info.revision != ACPI_PSD_REV0_REVISION {
        return E_EFAULT;
    }
    if domain_info.coord_type != DOMAIN_COORD_TYPE_SW_ALL
        && domain_info.coord_type != DOMAIN_COORD_TYPE_SW_ANY
        && domain_info.coord_type != DOMAIN_COORD_TYPE_HW_ALL
    {
        return E_EFAULT;
    }
    0
}

pub const E_ENODATA: i32 = -61;
pub const E_EFAULT: i32 = -14;
pub const E_ENODEV: i32 = -19;
pub const E_ENOMEM: i32 = -12;
pub const E_EINVAL: i32 = -22;
pub const E_EOPNOTSUPP: i32 = -95;

/// `struct cpc_reg` (cppc_acpi.h): the 12-byte GAS
/// descriptor carried by a buffer entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpcReg {
    pub descriptor: u8,
    pub length: u16,
    pub space_id: u8,
    pub bit_width: u8,
    pub bit_offset: u8,
    pub access_width: u8,
    pub address: u64,
}

impl CpcReg {
    /// `IS_NULL_REG` (cppc_acpi.c:132).
    pub fn is_null_reg(&self) -> bool {
        self.space_id == ACPI_ADR_SPACE_SYSTEM_MEMORY
            && self.address == 0
            && self.bit_width == 0
            && self.bit_offset == 0
            && self.access_width == 0
    }
}

/// One evaluated `_CPC` package element (caller-supplied).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CpcPkgEntry {
    Integer(u64),
    /// A buffer entry carrying a `struct cpc_reg`.
    Gas(CpcReg),
    /// Any other package (the RESOURCE_PRIORITY leg).
    Package,
    /// A nested integer package (the `_PSD` single
    /// element), fixed-capacity with an explicit length.
    Nested(NestedIntPackage),
    /// Any other object type.
    Other,
}

/// `struct cpc_register_resource` (cppc_acpi.h), value
/// model: the `sys_mem_vaddr` `ioremap` result is
/// recorded as the mapped address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CpcRegisterResource {
    pub obj_type: u32,
    pub int_value: u64,
    pub reg: CpcReg,
    /// `sys_mem_vaddr != NULL` (SystemMemory + address).
    pub sys_mem_mapped: bool,
}

impl CpcRegisterResource {
    pub fn integer(v: u64) -> Self {
        CpcRegisterResource {
            obj_type: ACPI_TYPE_INTEGER,
            int_value: v,
            reg: CpcReg {
                descriptor: 0,
                length: 0,
                space_id: 0,
                bit_width: 0,
                bit_offset: 0,
                access_width: 0,
                address: 0,
            },
            sys_mem_mapped: false,
        }
    }
    pub fn buffer(reg: CpcReg, sys_mem_mapped: bool) -> Self {
        CpcRegisterResource {
            obj_type: ACPI_TYPE_BUFFER,
            int_value: 0,
            reg,
            sys_mem_mapped,
        }
    }
    /// `CPC_SUPPORTED` (cppc_acpi.c:140).
    pub fn supported(&self) -> bool {
        if self.obj_type == ACPI_TYPE_INTEGER {
            self.int_value != 0
        } else {
            !self.reg.is_null_reg()
        }
    }
}

/// `struct cpc_desc` (cppc_acpi.h), value model (no
/// `rmw_lock`, `domain_info` `_PSD`, or `kobj`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CpcDesc {
    pub num_entries: u64,
    pub version: u64,
    pub cpu_id: u32,
    pub cpc_regs: [CpcRegisterResource; MAX_CPC_REG_ENT],
}

/// Result of a successful probe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CppProbe {
    pub desc: CpcDesc,
    /// `per_cpu(cpu_pcc_subspace_idx, cpu)` — -1 if no
    /// PCC register was seen.
    pub pcc_subspace_id: i32,
    /// The `pr_warn` leg: DESIRED_PERF mandatory but
    /// unsupported.
    pub desired_perf_warn: bool,
}

/// Probe seams: the OSC ack / flexible-address state
/// and the CPU capability probes.
#[derive(Clone, Copy, Debug)]
pub struct CppcProbeSeams {
    pub osc_sb_cppc2_support_acked: bool,
    pub osc_cpc_flexible_adr_space_confirmed: bool,
    pub cpc_supported_by_cpu: bool,
    pub cpc_ffh_supported: bool,
}

/// `acpi_cppc_processor_probe()` over the value model.
/// `alloc_ok` models `pcc_data_alloc` / `kzalloc_obj`
/// success. Returns the negative errno on failure.
pub fn acpi_cppc_processor_probe(
    pkg: &[CpcPkgEntry],
    cpu_id: u32,
    alloc_ok: bool,
    seams: CppcProbeSeams,
) -> Result<CppProbe, i32> {
    // `out_obj->package.count < 2` -> -ENODEV.
    if pkg.len() < 2 {
        return Err(E_ENODEV);
    }
    if !alloc_ok {
        return Err(E_ENOMEM);
    }
    // First entry: NumEntries.
    let CpcPkgEntry::Integer(num_entries) = pkg[0] else {
        return Err(E_ENODATA);
    };
    if num_entries < 2 || num_entries > pkg.len() as u64 {
        return Err(E_ENODATA);
    }
    // Second entry: revision.
    let CpcPkgEntry::Integer(cpc_rev) = pkg[1] else {
        return Err(E_ENODATA);
    };
    if cpc_rev > u8::MAX as u64 {
        return Err(E_EINVAL);
    }
    if cpc_rev < CPPC_V2_REV {
        return Err(E_ENODATA);
    }
    let mut num_ent = num_entries;
    let mut rev = cpc_rev;
    if (rev == CPPC_V2_REV && num_ent != CPPC_V2_NUM_ENT)
        || (rev == CPPC_V3_REV && num_ent != CPPC_V3_NUM_ENT)
        || (rev == CPPC_V4_REV && num_ent != CPPC_V4_NUM_ENT)
        || (rev > CPPC_V4_REV && num_ent <= CPPC_V4_NUM_ENT)
    {
        return Err(E_ENODATA);
    }
    if rev > CPPC_V4_REV {
        num_ent = CPPC_V4_NUM_ENT;
        rev = CPPC_V4_REV;
    }

    let mut regs = [CpcRegisterResource::integer(0); MAX_CPC_REG_ENT];
    let mut pcc_subspace_id: i32 = -1;
    for i in 2..num_ent as usize {
        match pkg[i] {
            CpcPkgEntry::Integer(v) => {
                regs[i - 2] = CpcRegisterResource::integer(v);
            }
            CpcPkgEntry::Gas(gas) => {
                if i - 2 == ENERGY_PERF && gas.bit_width < 8 && !gas.is_null_reg() {
                    return Err(E_EOPNOTSUPP);
                }
                let mut sys_mem_mapped = false;
                if gas.space_id == ACPI_ADR_SPACE_PLATFORM_COMM {
                    if pcc_subspace_id < 0 {
                        pcc_subspace_id = gas.access_width as i32;
                        if !alloc_ok {
                            return Err(E_ENODATA);
                        }
                    } else if pcc_subspace_id != gas.access_width as i32 {
                        return Err(E_ENODATA);
                    }
                } else if gas.space_id == ACPI_ADR_SPACE_SYSTEM_MEMORY {
                    if gas.address != 0 {
                        if !seams.osc_cpc_flexible_adr_space_confirmed
                            && !seams.cpc_supported_by_cpu
                        {
                            return Err(E_ENODATA);
                        }
                        sys_mem_mapped = true;
                    }
                } else if gas.space_id == ACPI_ADR_SPACE_SYSTEM_IO {
                    if !(1..=3).contains(&gas.access_width) {
                        return Err(E_ENODATA);
                    }
                    if gas.address & OVER_16BTS_MASK != 0 {
                        return Err(E_ENODATA);
                    }
                    if !seams.osc_cpc_flexible_adr_space_confirmed
                        && !seams.cpc_supported_by_cpu
                    {
                        return Err(E_ENODATA);
                    }
                } else if gas.space_id != ACPI_ADR_SPACE_FIXED_HARDWARE
                    || !seams.cpc_ffh_supported
                {
                    return Err(E_ENODATA);
                }
                regs[i - 2] = CpcRegisterResource::buffer(gas, sys_mem_mapped);
            }
            CpcPkgEntry::Package if i - 2 == RESOURCE_PRIORITY => {
                // Resource Priority: unsupported, integer 0.
                regs[i - 2] = CpcRegisterResource::integer(0);
            }
            _ => return Err(E_ENODATA),
        }
    }
    // Tail fill: remaining regs are unsupported integers.
    for reg in regs.iter_mut().skip(num_ent as usize - 2) {
        *reg = CpcRegisterResource::integer(0);
    }
    let desired_perf_warn = !regs[DESIRED_PERF].supported()
        && (!seams.osc_sb_cppc2_support_acked || !regs[AUTO_SEL_ENABLE].supported());
    Ok(CppProbe {
        desc: CpcDesc {
            num_entries: num_ent,
            version: rev,
            cpu_id,
            cpc_regs: regs,
        },
        pcc_subspace_id,
        desired_perf_warn,
    })
}
