//! Processor `_OSC` (drivers/acpi/acpi_processor.c:520-635):
//! `processor_physically_present` and the
//! `acpi_processor_osc` context build. The `_OSC`
//! evaluation itself goes through the existing
//! `crate::osc` helpers (`guid_le`, `osc_error_check`)
//! with a caller-supplied eval leg (the AML dispatch
//! lives in `exec.rs`).

use crate::osc::{guid_le, osc_error_check, OSC_SUPPORT_DWORD};
use crate::processor_core::acpi_get_cpuid;

/// One `_OSC` input parameter (`union acpi_object`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OscParam {
    Buffer([u8; 16]),
    Integer(u64),
    CapBuffer([u32; 8]),
}

/// The `_OSC` response buffer (cap ≤ 8 dwords).
pub const OSC_RET_CAP: usize = 32;

/// The `_OSC` method evaluation leg.
pub type OscEval<'a> = dyn FnMut(&[OscParam], &mut [u8; OSC_RET_CAP]) -> Option<usize> + 'a;

/// `acpi_eval_osc()` (bus.c:199-238) over a caller-supplied
/// eval leg: pack the 4 parameters (guid buffer, revision,
/// dword count, cap buffer) and require a return buffer of
/// exactly `cap.len() * 4` bytes. The eval leg writes into
/// `out` and returns the byte count.
pub fn acpi_eval_osc(
    guid: &[u8; 16],
    rev: i32,
    cap: &[u32],
    out: &mut [u8; OSC_RET_CAP],
    eval: &mut OscEval,
) -> Result<usize, i32> {
    let mut cap_arr = [0u32; 8];
    let n = cap.len().min(8);
    cap_arr[..n].copy_from_slice(&cap[..n]);
    let params = [
        OscParam::Buffer(*guid),
        OscParam::Integer(rev as u64),
        OscParam::Integer(cap.len() as u64),
        OscParam::CapBuffer(cap_arr),
    ];
    let Some(n) = eval(&params, out) else {
        return Err(-61); // -ENODATA
    };
    if n != cap.len() * 4 {
        return Err(-61);
    }
    Ok(n)
}

/// `acpi_run_osc()` (bus.c:287-326) over a caller-supplied
/// eval leg, reusing `crate::osc::osc_error_check`.
pub fn acpi_run_osc(
    uuid_str: &str,
    rev: i32,
    cap: &mut [u32],
    out: &mut [u8; OSC_RET_CAP],
    eval: &mut OscEval,
) -> Result<usize, i32> {
    if cap.len() < 2 {
        return Err(-22); // AE_BAD_PARAMETER
    }
    let Some(guid) = guid_le(uuid_str) else {
        return Err(-22);
    };
    let n = acpi_eval_osc(&guid, rev, cap, out, eval)?;
    let mut cap_bytes = [0u8; 32];
    for (i, w) in cap.iter().take(8).enumerate() {
        cap_bytes[i * 4..i * 4 + 4].copy_from_slice(&w.to_le_bytes());
    }
    if osc_error_check(&cap_bytes, &out[..n]) {
        return Err(-5); // AE_ERROR
    }
    Ok(n)
}

/// The Intel platform-wide `_OSC` UUID
/// (acpi_processor.c:552).
pub const SB_UUID_STR: &str = "4077A616-290C-47BE-9EBD-D87058713953";

/// `acpi_processor_osc()` (acpi_processor.c:555-590):
/// build the OSC context (uuid, rev 1, capbuf with the
/// arch bits at `OSC_SUPPORT_DWORD`) and run it.
pub fn acpi_processor_osc(
    arch_cap_bits: u32,
    out: &mut [u8; OSC_RET_CAP],
    eval: &mut OscEval,
) -> Result<usize, i32> {
    let mut cap = [0u32; 2];
    cap[OSC_SUPPORT_DWORD] = arch_cap_bits;
    acpi_run_osc(SB_UUID_STR, 1, &mut cap, out, eval)
}

/// `processor_physically_present()` (acpi_processor.c:520-552):
/// resolve the processor id by object type and check the
/// logical cpuid is valid. `object_type` 0 = Processor,
/// 1 = Device; `proc_id`/`uid` are the evaluated ids.
pub fn processor_physically_present(
    object_type: u8,
    proc_id: Option<u32>,
    uid: Option<u32>,
    madt: &[u8],
    nr_cpu_ids: usize,
    cpu_physical_id: &[u32],
) -> bool {
    let (acpi_id, device_declaration) = match object_type {
        0 => (proc_id, false),
        1 => (uid, true),
        _ => return false,
    };
    let Some(acpi_id) = acpi_id else {
        return false;
    };
    let cpuid = acpi_get_cpuid(
        madt,
        device_declaration,
        acpi_id,
        nr_cpu_ids,
        cpu_physical_id,
    );
    // `!invalid_logical_cpuid(cpuid)` — the logical id is
    // valid iff it is non-negative.
    cpuid >= 0
}
