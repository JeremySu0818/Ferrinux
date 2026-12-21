//! Processor physical-id mapping (drivers/acpi/processor_core.c,
//! pinned v7.3.9): the MADT subtable walk, `acpi_get_phys_id`,
//! `acpi_map_cpuid`, `acpi_get_cpuid`.
//!
//! Recorded absences: the `_MAT` (memory-affinity) fallback
//! (`map_mat_entry`) — the MADT leg is the live one on the
//! q35 fixture; GICC/RINTC/CorePIC/GICD arms (ARM/RISC-V/
//! LoongArch, x86-irrelevant); `get_madt_table()` caching
//! (the caller supplies the table bytes).

pub const PHYS_CPUID_INVALID: u32 = u32::MAX;
pub const ACPI_MADT_ENABLED: u32 = 1;

const MADT_TYPE_LOCAL_APIC: u8 = 0;
const MADT_TYPE_LOCAL_SAPIC: u8 = 7;
const MADT_TYPE_LOCAL_X2APIC: u8 = 9;

/// `sizeof(struct acpi_table_madt)` (actbl2.h).
const MADT_HEADER_LEN: usize = 44;

fn rd_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn map_lapic_id(entry: &[u8], acpi_id: u32) -> Result<u32, i32> {
    // struct acpi_madt_local_apic: header(2) + processor_id
    // (1) + id(1) + lapic_flags(4).
    if rd_u32(entry, 4) & ACPI_MADT_ENABLED == 0 {
        return Err(-19); // -ENODEV
    }
    if entry[2] as u32 != acpi_id {
        return Err(-22); // -EINVAL
    }
    Ok(entry[3] as u32)
}

fn map_x2apic_id(entry: &[u8], device_declaration: bool, acpi_id: u32) -> Result<u32, i32> {
    // struct acpi_madt_local_x2apic: header(2) + reserved(2)
    // + local_apic_id(4) + lapic_flags(4) + uid(4).
    if rd_u32(entry, 8) & ACPI_MADT_ENABLED == 0 {
        return Err(-19);
    }
    if rd_u32(entry, 12) == acpi_id && (device_declaration || acpi_id < 255) {
        Ok(rd_u32(entry, 4))
    } else {
        Err(-22)
    }
}

fn map_lsapic_id(entry: &[u8], device_declaration: bool, acpi_id: u32) -> Result<u32, i32> {
    // struct acpi_madt_local_sapic: header(2) + processor_id
    // (1) + id(1) + eid(1) + reserved[3](3) + lapic_flags(4)
    // + uid(4).
    if rd_u32(entry, 8) & ACPI_MADT_ENABLED == 0 {
        return Err(-19);
    }
    if device_declaration {
        if entry.len() < 16 || rd_u32(entry, 12) != acpi_id {
            return Err(-22);
        }
    } else if entry[2] as u32 != acpi_id {
        return Err(-22);
    }
    Ok(((entry[3] as u32) << 8) | entry[4] as u32)
}

/// `map_madt_entry()` (processor_core.c:160-200): walk the
/// MADT subtable area for the first LAPIC/X2APIC/SAPIC
/// entry matching `acpi_id`.
pub fn map_madt_entry(madt: &[u8], device_declaration: bool, acpi_id: u32) -> u32 {
    if madt.len() < MADT_HEADER_LEN {
        return PHYS_CPUID_INVALID;
    }
    let madt_end = (rd_u32(madt, 4) as usize).min(madt.len());
    let mut entry = MADT_HEADER_LEN;
    while entry + 2 < madt_end {
        let ty = madt[entry];
        let len = madt[entry + 1] as usize;
        if len < 2 || entry + len > madt_end {
            break;
        }
        let sub = &madt[entry..entry + len];
        // C breaks on the first entry of each type
        // (`if (!map_*_id(...)) break;`) — a mismatch or
        // disabled first entry ends the walk.
        match ty {
            MADT_TYPE_LOCAL_APIC if len >= 8 => return map_lapic_id(sub, acpi_id).unwrap_or(PHYS_CPUID_INVALID),
            MADT_TYPE_LOCAL_X2APIC if len >= 16 => {
                return map_x2apic_id(sub, device_declaration, acpi_id).unwrap_or(PHYS_CPUID_INVALID);
            }
            MADT_TYPE_LOCAL_SAPIC if len >= 16 => {
                return map_lsapic_id(sub, device_declaration, acpi_id).unwrap_or(PHYS_CPUID_INVALID);
            }
            _ => {}
        }
        entry += len;
    }
    PHYS_CPUID_INVALID
}

/// `acpi_get_phys_id()` (processor_core.c:270-280) over the
/// MADT leg only (`map_mat_entry` is a recorded absence).
pub fn acpi_get_phys_id(madt: &[u8], device_declaration: bool, acpi_id: u32) -> u32 {
    map_madt_entry(madt, device_declaration, acpi_id)
}

/// `invalid_phys_cpuid()` (processor.h).
pub const fn invalid_phys_cpuid(phys_id: u32) -> bool {
    phys_id == PHYS_CPUID_INVALID
}

/// `acpi_map_cpuid()` (processor_core.c:282-322):
/// `cpu_physical_id(i)` over the possible-CPU map.
pub fn acpi_map_cpuid(phys_id: u32, acpi_id: u32, nr_cpu_ids: usize, cpu_physical_id: &[u32]) -> i32 {
    if invalid_phys_cpuid(phys_id) {
        if nr_cpu_ids <= 1 && acpi_id == 0 {
            return acpi_id as i32;
        }
        return -22; // -EINVAL
    }
    for (i, &pid) in cpu_physical_id.iter().enumerate() {
        if pid == phys_id {
            return i as i32;
        }
    }
    -19 // -ENODEV
}

/// `acpi_get_cpuid()` (processor_core.c:328-336).
pub fn acpi_get_cpuid(
    madt: &[u8],
    device_declaration: bool,
    acpi_id: u32,
    nr_cpu_ids: usize,
    cpu_physical_id: &[u32],
) -> i32 {
    let phys = acpi_get_phys_id(madt, device_declaration, acpi_id);
    acpi_map_cpuid(phys, acpi_id, nr_cpu_ids, cpu_physical_id)
}
