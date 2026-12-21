//! Throttling probing (drivers/acpi/processor_throttling.c:400-640):
//! `_PTC` control/status registers, `_TSS` throttling
//! states, and `_TSD` T-state dependencies. The caller
//! supplies the evaluated packages; `acpi_evaluate_object`
//! dispatch is a recorded seam. The `_TPC` platform
//! limit leg (`acpi_processor_get_platform_limit`) and
//! the FADT fallback orchestration stay out of scope.
//!
//! Errno mapping: `-ENODEV` when a package is absent,
//! `-EFAULT` for malformed packages, `-ENOMEM` when the
//! states array cannot be allocated (`alloc_ok` seam).

/// `ACPI_TSD_REV0_ENTRIES` / `ACPI_TSD_REV0_REVISION`
/// (processor.h).
pub const ACPI_TSD_REV0_ENTRIES: u64 = 5;
pub const ACPI_TSD_REV0_REVISION: u64 = 0;

/// `struct acpi_ptc_register` (processor.h): 15 bytes
/// packed (1 + 2 + 1 + 1 + 1 + 1 + 8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiPtcRegister {
    pub descriptor: u8,
    pub length: u16,
    pub space_id: u8,
    pub bit_width: u8,
    pub bit_offset: u8,
    pub reserved: u8,
    pub address: u64,
}

impl AcpiPtcRegister {
    pub fn from_bytes(buf: &[u8]) -> Option<AcpiPtcRegister> {
        if buf.len() < 15 {
            return None;
        }
        Some(AcpiPtcRegister {
            descriptor: buf[0],
            length: u16::from_le_bytes([buf[1], buf[2]]),
            space_id: buf[3],
            bit_width: buf[4],
            bit_offset: buf[5],
            reserved: buf[6],
            address: u64::from_le_bytes(buf[7..15].try_into().ok()?),
        })
    }
}

/// One evaluated `_PTC` element (buffer entries only).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PtcEntry {
    Buffer([u8; 16]),
    Other,
}

/// The `_PTC` result: control + status registers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PtcRegisters {
    pub control_register: AcpiPtcRegister,
    pub status_register: AcpiPtcRegister,
}

/// The throttling state for `acpi_processor_reevaluate_tstate`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TstateFlags {
    pub throttling_flag: bool,
    pub state_count: u32,
    pub state: u32,
}

/// `acpi_processor_reevaluate_tstate()`
/// (processor_throttling.c:356-390): a dead CPU or a
/// zero state count invalidates throttling; otherwise
/// re-read the state and crank it back to 0, clearing
/// the flag on any error.
pub fn acpi_processor_reevaluate_tstate(
    t: &mut TstateFlags,
    is_dead: bool,
    mut get_throttling: impl FnMut() -> i32,
    mut set_throttling: impl FnMut(i32) -> i32,
) -> i32 {
    if is_dead || t.state_count == 0 {
        t.throttling_flag = false;
        return 0;
    }
    t.throttling_flag = true;
    let mut result = get_throttling();
    if result == 0 && t.state != 0 {
        result = set_throttling(0);
    }
    if result != 0 {
        t.throttling_flag = false;
    }
    result
}

/// `acpi_processor_tstate_has_changed()`
/// (processor_throttling.c:291-340): enforce the `_TPC`
/// platform limit against the current state, raising
/// the target to the thermal/user limit when the
/// current state is above it. Returns the
/// `set_throttling` result.
pub fn acpi_processor_tstate_has_changed(
    state_count: u32,
    current_state: i32,
    ignore_tpc: bool,
    mut get_platform_limit: impl FnMut() -> Result<i32, i32>,
    thermal_tx: i32,
    user_tx: i32,
    mut set_throttling: impl FnMut(i32) -> i32,
) -> i32 {
    if ignore_tpc {
        return 0;
    }
    let Ok(throttling_limit) = get_platform_limit() else {
        return -19; // -ENODEV (unsupported _TPC)
    };
    if throttling_limit as u32 >= state_count {
        return -22; // -EINVAL
    }
    let target_state = if current_state > throttling_limit {
        let mut target = throttling_limit;
        if thermal_tx > target {
            target = thermal_tx;
        }
        if user_tx > target {
            target = user_tx;
        }
        target
    } else if current_state == throttling_limit {
        return 0;
    } else {
        throttling_limit
    };
    set_throttling(target_state)
}

/// One CPU's TSD record for coordination setup.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuTsd {
    pub present: bool,
    pub tsd_valid_flag: bool,
    pub domain: u64,
    pub num_processors: u64,
    pub coord_type: u64,
}

/// `acpi_processor_update_tsd_coord()`
/// (processor_throttling.c:52-200): every present CPU
/// must have a valid TSD package; then group CPUs by
/// domain — a domain's `num_processors` and
/// `coord_type` must agree across members, and the
/// shared cpu mask is filled for each member. Returns
/// the per-CPU shared masks (bit `j` set when CPU `j`
/// shares CPU `i`'s domain) and the result.
fn tsd_coord_fail(shared: &mut [u32; 32], cpus: &[CpuTsd]) -> Result<[u32; 32], i32> {
    // Assume no coordination on any error.
    for (i, cpu) in cpus.iter().enumerate().take(32) {
        if cpu.present {
            shared[i] = 1 << i;
        }
    }
    Err(-22)
}

pub fn acpi_processor_update_tsd_coord(
    cpus: &[CpuTsd],
) -> Result<[u32; 32], i32> {
    let mut shared = [0u32; 32];
    for cpu in cpus.iter().take(32) {
        if cpu.present && !cpu.tsd_valid_flag {
            return tsd_coord_fail(&mut shared, cpus);
        }
    }
    let mut covered = [false; 32];
    for (i, cpu) in cpus.iter().enumerate().take(32) {
        if !cpu.present || covered[i] {
            continue;
        }
        covered[i] = true;
        shared[i] |= 1 << i;
        if cpu.num_processors <= 1 {
            continue;
        }
        // First pass: collect same-domain members.
        let mut members = [0u32; 32];
        for (j, match_cpu) in cpus.iter().enumerate().take(32) {
            if i == j || !match_cpu.present || match_cpu.domain != cpu.domain {
                continue;
            }
            if match_cpu.num_processors != cpu.num_processors
                || cpu.coord_type != match_cpu.coord_type
            {
                return tsd_coord_fail(&mut shared, cpus);
            }
            covered[j] = true;
            members[j] = 1;
            shared[i] |= 1 << j;
        }
        // Second pass: copy i's mask into every member.
        for (j, member) in members.iter().enumerate() {
            if *member != 0 {
                shared[j] = shared[i];
            }
        }
    }
    Ok(shared)
}

/// `acpi_processor_throttling_init()`
/// (processor_throttling.c:200): run the TSD
/// coordination setup; a failure only logs
/// "Assume no T-state coordination" (debug).
pub fn acpi_processor_throttling_init(
    cpus: &[CpuTsd],
) -> Result<[u32; 32], i32> {
    acpi_processor_update_tsd_coord(cpus)
}

/// `acpi_processor_get_throttling_control()`
/// (processor_throttling.c:400-476): exactly two buffer
/// entries of at least `sizeof(struct acpi_ptc_register)`,
/// each with `bit_width + bit_offset <= 32`.
pub fn acpi_processor_get_throttling_control(
    ptc: Option<&[PtcEntry]>,
) -> Result<PtcRegisters, i32> {
    let Some(pkg) = ptc else {
        return Err(-19); // -ENODEV
    };
    if pkg.len() != 2 {
        return Err(-14); // -EFAULT
    }
    let PtcEntry::Buffer(control) = pkg[0] else {
        return Err(-14);
    };
    let PtcEntry::Buffer(status) = pkg[1] else {
        return Err(-14);
    };
    let Some(control_register) = AcpiPtcRegister::from_bytes(&control[..]) else {
        return Err(-14);
    };
    let Some(status_register) = AcpiPtcRegister::from_bytes(&status[..]) else {
        return Err(-14);
    };
    if control_register.bit_width as u32 + control_register.bit_offset as u32 > 32 {
        return Err(-14);
    }
    if status_register.bit_width as u32 + status_register.bit_offset as u32 > 32 {
        return Err(-14);
    }
    Ok(PtcRegisters {
        control_register,
        status_register,
    })
}

/// `struct acpi_processor_tx_tss` (processor.h): one
/// `_TSS` state, five integers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiProcessorTxTss {
    pub freqpercentage: u64,
    pub power: u64,
    pub transition_latency: u64,
    pub control: u64,
    pub status: u64,
}

/// One evaluated `_TSS` element: a five-integer
/// sub-package ("NNNNN").
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TssEntry {
    Integers([u64; 5]),
    Other,
}

/// Result of `acpi_processor_get_throttling_states`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TssStates {
    pub states: [AcpiProcessorTxTss; 16],
    pub state_count: usize,
}

/// `acpi_processor_get_throttling_states()`
/// (processor_throttling.c:483-555): every state is
/// five integers with a nonzero `freqpercentage`.
pub fn acpi_processor_get_throttling_states(
    tss: Option<&[TssEntry]>,
    alloc_ok: bool,
) -> Result<TssStates, i32> {
    let Some(pkg) = tss else {
        return Err(-19); // -ENODEV
    };
    if !alloc_ok {
        return Err(-12); // -ENOMEM
    }
    if pkg.len() > 16 {
        return Err(-14);
    }
    let mut states = [AcpiProcessorTxTss::default(); 16];
    for (i, entry) in pkg.iter().enumerate() {
        let TssEntry::Integers(vals) = entry else {
            return Err(-14);
        };
        states[i] = AcpiProcessorTxTss {
            freqpercentage: vals[0],
            power: vals[1],
            transition_latency: vals[2],
            control: vals[3],
            status: vals[4],
        };
        if states[i].freqpercentage == 0 {
            return Err(-14);
        }
    }
    Ok(TssStates {
        states,
        state_count: pkg.len(),
    })
}

/// `acpi_processor_get_platform_limit()`
/// (processor_throttling.c): evaluate `_TPC` as an
/// integer and store it truncated to `int` in
/// `throttling_platform_limit`. `tpc` is `None` when
/// `_TPC` is absent (`-ENODEV`); `ignore_tpc` skips
/// evaluation entirely (limit stays 0).
pub fn acpi_processor_get_platform_limit(
    tpc: Option<u64>,
    ignore_tpc: bool,
) -> Result<i32, i32> {
    if ignore_tpc {
        return Ok(0);
    }
    let Some(tpc) = tpc else {
        return Err(-19); // -ENODEV
    };
    Ok(tpc as i32)
}

/// `struct acpi_tsd_package` (processor.h).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiTsdPackage {
    pub num_entries: u64,
    pub revision: u64,
    pub domain: u64,
    pub coord_type: u64,
    pub num_processors: u64,
}

/// The `_TSD` outcome recorded on `pr->throttling`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TsdOutcome {
    pub domain_info: AcpiTsdPackage,
    pub tsd_valid_flag: u8,
    pub shared_type: u64,
}

/// `acpi_processor_get_tsd()` (processor_throttling.c:557-640):
/// exactly one five-integer sub-package; `num_entries
/// == 5`, `revision == 0`; an unknown `coord_type`
/// clears `tsd_valid_flag` and forces
/// `DOMAIN_COORD_TYPE_SW_ALL` (still returns 0).
/// `DOMAIN_COORD_TYPE_*` values are in `cppc_probe`.
pub fn acpi_processor_get_tsd(
    tsd: Option<&[crate::cppc_probe::CpcPkgEntry]>,
) -> Result<TsdOutcome, i32> {
    let Some(pkg) = tsd else {
        return Err(-19); // -ENODEV
    };
    if pkg.len() != 1 {
        return Err(-14); // -EFAULT
    }
    let crate::cppc_probe::CpcPkgEntry::Nested(inner) = pkg[0] else {
        return Err(-14);
    };
    if inner.len != 5 {
        return Err(-14);
    }
    let mut vals = [0u64; 5];
    for (slot, entry) in vals.iter_mut().zip(inner.entries.iter().take(5)) {
        let crate::cppc_probe::NestedIntEntry::Integer(v) = entry else {
            return Err(-14);
        };
        *slot = *v;
    }
    let domain_info = AcpiTsdPackage {
        num_entries: vals[0],
        revision: vals[1],
        domain: vals[2],
        coord_type: vals[3],
        num_processors: vals[4],
    };
    if domain_info.num_entries != ACPI_TSD_REV0_ENTRIES {
        return Err(-14);
    }
    if domain_info.revision != ACPI_TSD_REV0_REVISION {
        return Err(-14);
    }
    let known = matches!(
        domain_info.coord_type,
        crate::cppc_probe::DOMAIN_COORD_TYPE_SW_ALL
            | crate::cppc_probe::DOMAIN_COORD_TYPE_SW_ANY
            | crate::cppc_probe::DOMAIN_COORD_TYPE_HW_ALL
    );
    Ok(TsdOutcome {
        tsd_valid_flag: if known { 1 } else { 0 },
        shared_type: if known {
            domain_info.coord_type
        } else {
            crate::cppc_probe::DOMAIN_COORD_TYPE_SW_ALL
        },
        domain_info,
    })
}
