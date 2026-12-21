//! `_LPI` evaluation (drivers/acpi/acpi_processor.c:1006-1210):
//! the top-level `_LPI` package gate and per-state
//! package processing — entry-method extraction first,
//! strict/non-strict defaults, and the optional desc
//! string. The first-level filtering and hierarchy
//! flattening of `acpi_processor_extract_lpi_info`
//! are recorded follow-ons.
//!
//! Errno mapping: `-ENODEV` when `_LPI` is absent,
//! `-ENODATA` for a short/miscounted package, `-ENOMEM`
//! when the states array cannot be allocated.

pub const ACPI_CSTATE_FFH: u8 = 1;
pub const ACPI_CSTATE_INTEGER: u8 = 3;
/// `ACPI_LPI_STATE_FLAGS_ENABLED` (acpi_processor.c).
pub const ACPI_LPI_STATE_FLAGS_ENABLED: u32 = 1;
pub const ACPI_CX_DESC_LEN: usize = 32;

/// `struct acpi_power_register` (processor.h): 15 bytes
/// packed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiPowerRegister {
    pub descriptor: u8,
    pub length: u16,
    pub space_id: u8,
    pub bit_width: u8,
    pub bit_offset: u8,
    pub access_size: u8,
    pub address: u64,
}

impl AcpiPowerRegister {
    pub fn from_bytes(buf: &[u8]) -> Option<AcpiPowerRegister> {
        if buf.len() < 15 {
            return None;
        }
        Some(AcpiPowerRegister {
            descriptor: buf[0],
            length: u16::from_le_bytes([buf[1], buf[2]]),
            space_id: buf[3],
            bit_width: buf[4],
            bit_offset: buf[5],
            access_size: buf[6],
            address: u64::from_le_bytes(buf[7..15].try_into().ok()?),
        })
    }
}

/// `struct acpi_lpi_state` (processor.h), value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiLpiState {
    pub min_residency: u32,
    pub wake_latency: u32,
    pub flags: u32,
    pub arch_flags: u32,
    pub res_cnt_freq: u32,
    pub enable_parent_state: u32,
    pub address: u64,
    pub index: u8,
    pub entry_method: u8,
    pub desc: [u8; ACPI_CX_DESC_LEN],
}

/// One evaluated `_LPI` state-package element.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LpiEntry {
    Integer(u64),
    Buffer([u8; 16]),
    String([u8; 32]),
    Other,
}

/// A state package, fixed capacity 12 with an explicit
/// length (upstream checks `package.count`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LpiStatePackage {
    pub entries: [LpiEntry; 12],
    pub len: usize,
}

impl LpiStatePackage {
    pub fn from_slice(entries: &[LpiEntry]) -> LpiStatePackage {
        let mut arr = [LpiEntry::Other; 12];
        let n = entries.len().min(12);
        arr[..n].copy_from_slice(&entries[..n]);
        LpiStatePackage {
            entries: arr,
            len: entries.len(),
        }
    }
}

/// One top-level `_LPI` element.
#[derive(Clone, Copy, Debug, PartialEq)]
#[allow(clippy::large_enum_variant)]
pub enum LpiTopEntry {
    Integer(u64),
    StatePackage(LpiStatePackage),
    Other,
}

/// `process_lpi_state_package()` (acpi_processor.c:1018-1105):
/// returns `Some(state)` when the state survives; the
/// entry method (element 6) is decoded first and a bad
/// method skips the state. Non-integer numeric fields
/// fall back to upstream defaults; strict mode skips
/// on a missing residency or wake latency.
pub fn process_lpi_state_package(
    pkg: &LpiStatePackage,
    state_idx: u8,
    strict: bool,
) -> Option<AcpiLpiState> {
    let entries = &pkg.entries;
    let count = pkg.len;
    if count < 7 {
        return None;
    }
    let mut state = AcpiLpiState {
        index: state_idx,
        ..Default::default()
    };
    match entries[6] {
        LpiEntry::Buffer(buf) => {
            let reg = AcpiPowerRegister::from_bytes(&buf[..])?;
            if reg.space_id != 0x7f {
                // Not ACPI_ADR_SPACE_FIXED_HARDWARE.
                return None;
            }
            state.entry_method = ACPI_CSTATE_FFH;
            state.address = reg.address;
        }
        LpiEntry::Integer(v) => {
            state.entry_method = ACPI_CSTATE_INTEGER;
            state.address = v;
        }
        _ => return None,
    }
    let int_field = |i: usize| match entries[i] {
        LpiEntry::Integer(v) => Some(v as u32),
        _ => None,
    };
    match int_field(0) {
        Some(v) => state.min_residency = v,
        None if strict => return None,
        None => state.min_residency = 10,
    }
    match int_field(1) {
        Some(v) => state.wake_latency = v,
        None if strict => return None,
        None => state.wake_latency = 10,
    }
    state.flags = int_field(2).unwrap_or(0);
    state.arch_flags = int_field(3).unwrap_or(0);
    state.res_cnt_freq = int_field(4).unwrap_or(1);
    state.enable_parent_state = int_field(5).unwrap_or(0);
    // Residency/usage counters [7-8] are skipped.
    if count >= 10 {
        if let LpiEntry::String(s) = entries[9] {
            let n = s.iter().position(|&b| b == 0).unwrap_or(ACPI_CX_DESC_LEN);
            state.desc[..n].copy_from_slice(&s[..n]);
        }
    }
    Some(state)
}

/// `acpi_processor_extract_lpi_info` first-level copy
/// (acpi_processor.c:1277-1300): skip disabled states
/// and integer entry methods; stop at
/// `ACPI_PROCESSOR_MAX_POWER` (8). Returns the count;
/// zero is `-ENODATA` in the caller.
pub fn extract_lpi_first_level(
    evaluated: &LpiStates,
    out: &mut [Option<AcpiLpiState>; 8],
) -> usize {
    let mut state_count = 0usize;
    for entry in evaluated.entries.iter().take(evaluated.size) {
        let Some(lpi) = entry else {
            continue;
        };
        if lpi.flags & ACPI_LPI_STATE_FLAGS_ENABLED == 0
            || lpi.entry_method == ACPI_CSTATE_INTEGER
        {
            continue;
        }
        if state_count >= 8 {
            break;
        }
        out[state_count] = Some(*lpi);
        state_count += 1;
    }
    state_count
}

/// `combine_lpi_states()` (acpi_processor.c:1198-1225):
/// merge a local (child) state with a parent state.
/// An integer parent entry adds its address offset
/// (0 = autopromotable → refuse); otherwise the
/// parent address wins. Desc becomes `local+parent`.
pub fn combine_lpi_states(
    local: &AcpiLpiState,
    parent: &AcpiLpiState,
    result: &mut AcpiLpiState,
) -> bool {
    if parent.entry_method == ACPI_CSTATE_INTEGER {
        if parent.address == 0 {
            return false;
        }
        result.address = local.address.wrapping_add(parent.address);
    } else {
        result.address = parent.address;
    }
    result.min_residency = local.min_residency.max(parent.min_residency);
    result.wake_latency = local.wake_latency.wrapping_add(parent.wake_latency);
    result.enable_parent_state = parent.enable_parent_state;
    result.entry_method = local.entry_method;
    result.flags = parent.flags;
    result.arch_flags = parent.arch_flags;
    result.index = parent.index;
    // "%s+%s" into the 32-byte desc.
    let mut out = [0u8; ACPI_CX_DESC_LEN];
    let mut n = 0usize;
    for src in [&local.desc[..], b"+" as &[u8], &parent.desc[..]] {
        for &b in src.iter() {
            if b == 0 || n >= ACPI_CX_DESC_LEN - 1 {
                break;
            }
            out[n] = b;
            n += 1;
        }
    }
    result.desc = out;
    true
}

/// `flatten_lpi_states()` (acpi_processor.c:1227-1270):
/// combine each enabled `curr` (parent-level) state
/// with every `prev` composite state whose
/// `enable_parent_state >= parent.index`, appending
/// results to `out` until `ACPI_PROCESSOR_MAX_POWER`.
/// `prev_composite` indexes `prev_entries`. Returns
/// the new state count.
pub fn flatten_lpi_states(
    prev_entries: &[Option<AcpiLpiState>],
    prev_composite: &[usize],
    curr_entries: &[Option<AcpiLpiState>],
    out: &mut [Option<AcpiLpiState>; 8],
    state_count: usize,
) -> usize {
    let mut state_count = state_count;
    for parent_opt in curr_entries.iter() {
        let Some(parent) = parent_opt else {
            continue;
        };
        if parent.flags & ACPI_LPI_STATE_FLAGS_ENABLED == 0 {
            continue;
        }
        if state_count >= 8 {
            break;
        }
        for &local_idx in prev_composite {
            let Some(local) = prev_entries.get(local_idx).copied().flatten() else {
                continue;
            };
            if parent.index as u32 > local.enable_parent_state {
                continue;
            }
            let mut combined = AcpiLpiState::default();
            if !combine_lpi_states(&local, parent, &mut combined) {
                continue;
            }
            out[state_count] = Some(combined);
            state_count += 1;
            if state_count >= 8 {
                break;
            }
        }
    }
    state_count
}

/// Result of `acpi_processor_evaluate_lpi`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LpiStates {
    pub entries: [Option<AcpiLpiState>; 16],
    pub size: usize,
}

/// `acpi_processor_evaluate_lpi()` (acpi_processor.c:1115-1185):
/// at least 4 top-level elements; element 2 is the
/// state count and must equal `count - 3` and be
/// nonzero. State packages start at index 3 and are
/// numbered from 1.
pub fn acpi_processor_evaluate_lpi(
    pkg: Option<&[LpiTopEntry]>,
    alloc_ok: bool,
    strict: bool,
) -> Result<LpiStates, i32> {
    let Some(pkg) = pkg else {
        return Err(-19); // -ENODEV
    };
    if pkg.len() < 4 {
        return Err(-61); // -ENODATA
    }
    let LpiTopEntry::Integer(lpi_pkg_count) = pkg[2] else {
        return Err(-61);
    };
    if lpi_pkg_count == 0 || lpi_pkg_count != (pkg.len() - 3) as u64 {
        return Err(-61);
    }
    if !alloc_ok {
        return Err(-12); // -ENOMEM
    }
    if lpi_pkg_count > 16 {
        return Err(-61);
    }
    let mut entries = [None; 16];
    for (i, top) in pkg.iter().skip(3).enumerate() {
        let LpiTopEntry::StatePackage(state_pkg) = top else {
            return Err(-61);
        };
        entries[i] = process_lpi_state_package(state_pkg, (i + 1) as u8, strict);
    }
    Ok(LpiStates {
        entries,
        size: lpi_pkg_count as usize,
    })
}
