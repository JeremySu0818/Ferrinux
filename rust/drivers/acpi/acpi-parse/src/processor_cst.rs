//! `_CST` C-state evaluation (drivers/acpi/acpi_processor.c:819-940):
//! the package-tree validation, per-state parsing, and
//! the `last_index` gap-fill for a missing C1.
//!
//! Recorded absences: `acpi_processor_ffh_cstate_probe`
//! (the caller supplies the FFH probe leg), the `_CST`
//! AML dispatch (the caller supplies the evaluated
//! object tree), and the `info->power` bookkeeping that
//! consumes the parsed states.

pub const ACPI_PROCESSOR_MAX_POWER: usize = 8;
pub const ACPI_STATE_C1: u32 = 1;
pub const ACPI_STATE_C2: u32 = 2;
pub const ACPI_STATE_C3: u32 = 3;
pub const ACPI_ADR_SPACE_FIXED_HARDWARE: u8 = 0x7f;
pub const ACPI_CSTATE_HALT: u32 = 2;
pub const ACPI_CSTATE_FFH: u32 = 1;
pub const IDLE_NOMWAIT: u8 = 3;

/// A minimal `union acpi_object` for `_CST` parsing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AcpiObj {
    Integer(u64),
    Buffer([u8; 16]),
    Other,
}

/// One C-state package (exactly 4 elements in C).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CstStatePackage {
    pub reg: AcpiObj,
    pub type_: AcpiObj,
    pub latency: AcpiObj,
    pub power: AcpiObj,
}

/// The top-level `_CST` package: element[0] is the
/// state count, followed by the state packages.
#[derive(Clone, Debug)]
pub struct CstPackage {
    pub count: AcpiObj,
    pub states: [Option<CstStatePackage>; ACPI_PROCESSOR_MAX_POWER - 1],
    pub state_count: usize,
}

/// `struct acpi_power_register` (acpi/acpi.h): the first
/// package element's buffer layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AcpiPowerRegister {
    pub space_id: u8,
    pub bit_width: u8,
    pub bit_offset: u8,
    pub access_width: u8,
    pub address: u64,
}

impl AcpiPowerRegister {
    pub fn from_buffer(buf: &[u8]) -> Option<AcpiPowerRegister> {
        if buf.len() < 11 {
            return None;
        }
        Some(AcpiPowerRegister {
            space_id: buf[0],
            bit_width: buf[1],
            bit_offset: buf[2],
            access_width: buf[3],
            address: u64::from_le_bytes([
                buf[4], buf[5], buf[6], buf[7], buf[8], buf[9], buf[10], 0,
            ]),
        })
    }
}

pub const ACPI_CSTATE_SYSTEMIO: u32 = 0;
pub const ACPI_ADR_SPACE_SYSTEM_IO: u8 = 1;

/// `struct acpi_processor_cx` (the parsed state).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CxEntry {
    pub type_: u32,
    pub address: u64,
    pub index: u32,
    pub entry_method: u32,
    pub latency: u64,
    pub power: u64,
    pub valid: bool,
    pub desc: [u8; 16],
    pub desc_len: usize,
}

/// Result of `acpi_processor_evaluate_cst`.
#[derive(Clone, Debug, Default)]
pub struct CstInfo {
    pub states: [Option<CxEntry>; ACPI_PROCESSOR_MAX_POWER - 1],
    pub state_count: usize,
    pub last_index: usize,
}

/// `acpi_processor_evaluate_cst()` (acpi_processor.c:819-940)
/// over an already-evaluated `_CST` object. `ffh_probe`
/// models `acpi_processor_ffh_cstate_probe` (returns true
/// when the FFH state is usable); `boot_option_idle_override`
/// models the `idle=` command-line override.
pub fn acpi_processor_evaluate_cst(
    cst: Option<&CstPackage>,
    boot_option_idle_override: u8,
    mut ffh_probe: impl FnMut(u32, &CxEntry, &AcpiPowerRegister) -> bool,
) -> Result<CstInfo, i32> {
    let Some(cst) = cst else {
        return Err(-19); // -ENODEV ("No _CST")
    };
    if cst.state_count + 1 < 2 {
        return Err(-14); // -EFAULT (Invalid _CST output)
    }
    let AcpiObj::Integer(count) = cst.count else {
        return Err(-14);
    };
    if count < 1 || count as usize != cst.state_count {
        return Err(-14); // Inconsistent _CST data
    }
    let mut info = CstInfo::default();
    for i in 0..(count as usize) {
        if info.last_index >= ACPI_PROCESSOR_MAX_POWER - 1 {
            break;
        }
        let Some(element) = &cst.states[i] else {
            continue;
        };
        let AcpiObj::Buffer(reg_buf) = &element.reg else {
            continue;
        };
        let Some(reg) = AcpiPowerRegister::from_buffer(reg_buf) else {
            continue;
        };
        let AcpiObj::Integer(cstate_type) = &element.type_ else {
            continue;
        };
        let mut cx = CxEntry {
            type_: *cstate_type as u32,
            ..Default::default()
        };
        if i == 0 && cx.type_ != ACPI_STATE_C1 {
            info.last_index = 1; // leave an empty slot for C1
        }
        cx.address = reg.address;
        cx.index = (info.last_index + 1) as u32;
        if reg.space_id == ACPI_ADR_SPACE_FIXED_HARDWARE {
            if !ffh_probe(cx.type_, &cx, &reg) {
                if cx.type_ == ACPI_STATE_C1 && boot_option_idle_override == IDLE_NOMWAIT {
                    cx.entry_method = ACPI_CSTATE_HALT;
                    cx.desc[..8].copy_from_slice(b"ACPI HLT");
                    cx.desc_len = 8;
                } else {
                    cx.entry_method = ACPI_CSTATE_FFH;
                }
            } else if cx.type_ == ACPI_STATE_C1 {
                cx.entry_method = ACPI_CSTATE_HALT;
                cx.desc[..8].copy_from_slice(b"ACPI HLT");
                cx.desc_len = 8;
            } else {
                continue; // unsupported FIXED_HARDWARE state
            }
        } else if reg.space_id == ACPI_ADR_SPACE_SYSTEM_IO {
            cx.entry_method = ACPI_CSTATE_SYSTEMIO;
        } else {
            continue; // unknown space_id
        }
        if cx.type_ == ACPI_STATE_C1 {
            cx.valid = true;
        }
        let AcpiObj::Integer(latency) = &element.latency else {
            continue;
        };
        let AcpiObj::Integer(power) = &element.power else {
            continue;
        };
        cx.latency = *latency;
        cx.power = *power;
        info.last_index += 1;
        if info.state_count < info.states.len() {
            info.states[info.state_count] = Some(cx);
            info.state_count += 1;
        }
    }
    Ok(info)
}
