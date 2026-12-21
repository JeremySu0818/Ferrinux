//! C-state power-info legs (drivers/acpi/processor_idle.c:218-330):
//! the FADT P_LVL2/P_LVL3 IOPORT states, the C1/HLT
//! default, and the `_CST` dispatch wrapper. The
//! `_CST` evaluation itself lives in `processor_cst`;
//! the `acpi_processor_power_verify` count and the
//! cpuidle registration stay recorded seams.
//!
//! Constants (include/acpi/processor.h): C2 latency
//! cap 100 µs, C3 cap 1000 µs, desc length 32.

pub const ACPI_STATE_C0: usize = 0;
pub const ACPI_STATE_C1: usize = 1;
pub const ACPI_STATE_C2: usize = 2;
pub const ACPI_STATE_C3: usize = 3;
pub const ACPI_PROCESSOR_MAX_POWER: usize = 8;
pub const ACPI_PROCESSOR_MAX_C2_LATENCY: u32 = 100;
pub const ACPI_PROCESSOR_MAX_C3_LATENCY: u32 = 1000;
pub const ACPI_CX_DESC_LEN: usize = 32;
/// `ACPI_CSTATE_HALT` (processor.h).
pub const ACPI_CSTATE_HALT: u8 = 2;
/// `ACPI_FADT_C2_MP_SUPPORTED` (acpi_local.h).
pub const ACPI_FADT_C2_MP_SUPPORTED: u32 = 1 << 6;

/// `struct acpi_processor_cx` (processor.h), value model.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AcpiProcessorCx {
    pub valid: u8,
    pub type_: u8,
    pub address: u32,
    pub entry_method: u8,
    pub index: u8,
    pub latency: u32,
    pub bm_sts_skip: u8,
    pub desc: [u8; ACPI_CX_DESC_LEN],
}

impl AcpiProcessorCx {
    fn set_desc(&mut self, text: &[u8]) {
        self.desc = [0; ACPI_CX_DESC_LEN];
        let n = text.len().min(ACPI_CX_DESC_LEN - 1);
        self.desc[..n].copy_from_slice(&text[..n]);
    }
}

/// Render `0x%x` (lowercase hex, no leading zeros).
fn hex32(v: u32, out: &mut [u8]) -> usize {
    const DIGITS: &[u8] = b"0123456789abcdef";
    let mut tmp = [0u8; 8];
    let mut n = 0;
    let mut x = v;
    if x == 0 {
        tmp[n] = b'0';
        n = 1;
    }
    while x != 0 {
        tmp[n] = DIGITS[(x & 0xf) as usize];
        x >>= 4;
        n += 1;
    }
    out[0] = b'0';
    out[1] = b'x';
    for (i, b) in tmp[..n].iter().rev().enumerate() {
        out[2 + i] = *b;
    }
    n + 2
}

/// `acpi_processor_get_power_info_fadt()`
/// (processor_idle.c:218-284): C2/C3 states at
/// `pblk + 4` / `pblk + 5` with FADT latencies; a
/// latency over its cap invalidates that state; both
/// invalid → `-ENODEV`. The SMP C2_MP check applies
/// only when `CONFIG_HOTPLUG_CPU` is off (`check_c2_mp`).
pub fn acpi_processor_get_power_info_fadt(
    states: &mut [AcpiProcessorCx; ACPI_PROCESSOR_MAX_POWER],
    pblk: u32,
    fadt_flags: u32,
    c2_latency: u32,
    c3_latency: u32,
    num_online_cpus: u32,
    check_c2_mp: bool,
) -> i32 {
    if pblk == 0 {
        return -19; // -ENODEV
    }
    states[ACPI_STATE_C2].type_ = ACPI_STATE_C2 as u8;
    states[ACPI_STATE_C3].type_ = ACPI_STATE_C3 as u8;
    if check_c2_mp && num_online_cpus > 1 && fadt_flags & ACPI_FADT_C2_MP_SUPPORTED == 0 {
        return -19;
    }
    states[ACPI_STATE_C2].address = pblk.wrapping_add(4);
    states[ACPI_STATE_C3].address = pblk.wrapping_add(5);
    states[ACPI_STATE_C2].latency = c2_latency;
    states[ACPI_STATE_C3].latency = c3_latency;
    if c2_latency > ACPI_PROCESSOR_MAX_C2_LATENCY {
        states[ACPI_STATE_C2].address = 0;
    }
    if c3_latency > ACPI_PROCESSOR_MAX_C3_LATENCY {
        states[ACPI_STATE_C3].address = 0;
    }
    let mut buf = [0u8; 48];
    let prefix = b"ACPI P_LVL2 IOPORT ";
    buf[..prefix.len()].copy_from_slice(prefix);
    let hn = hex32(states[ACPI_STATE_C2].address, &mut buf[prefix.len()..]);
    states[ACPI_STATE_C2].set_desc(&buf[..prefix.len() + hn]);
    let prefix = b"ACPI P_LVL3 IOPORT ";
    buf[..prefix.len()].copy_from_slice(prefix);
    let hn = hex32(states[ACPI_STATE_C3].address, &mut buf[prefix.len()..]);
    states[ACPI_STATE_C3].set_desc(&buf[..prefix.len() + hn]);
    if states[ACPI_STATE_C2].address == 0 && states[ACPI_STATE_C3].address == 0 {
        return -19;
    }
    0
}

/// `acpi_processor_get_power_info_default()`
/// (processor_idle.c:286-301): guarantee a C1 HLT
/// state and mark the C0 filler valid.
pub fn acpi_processor_get_power_info_default(states: &mut [AcpiProcessorCx; ACPI_PROCESSOR_MAX_POWER]) {
    if states[ACPI_STATE_C1].valid == 0 {
        states[ACPI_STATE_C1].type_ = ACPI_STATE_C1 as u8;
        states[ACPI_STATE_C1].valid = 1;
        states[ACPI_STATE_C1].entry_method = ACPI_CSTATE_HALT;
        states[ACPI_STATE_C1].set_desc(b"ACPI HLT");
    }
    states[ACPI_STATE_C0].valid = 1;
}

/// `acpi_processor_get_cstate_info()`
/// (processor_idle.c:972-990) over the value model:
/// zero the states, try the `_CST` leg; on `-ENODEV`
/// fall back to the FADT leg; then apply the default
/// and run `power_verify`. The `_CST` eval and the
/// verify walk are caller seams. Returns 0 with
/// `power` set on success.
/// The FADT inputs to the power-info fallback leg.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FadtPowerInput {
    pub pblk: u32,
    pub fadt_flags: u32,
    pub c2_latency: u32,
    pub c3_latency: u32,
    pub num_online_cpus: u32,
    pub check_c2_mp: bool,
}

pub fn acpi_processor_get_cstate_info(
    states: &mut [AcpiProcessorCx; ACPI_PROCESSOR_MAX_POWER],
    fadt: FadtPowerInput,
    nocst: bool,
    cst_eval: impl FnOnce(&mut [AcpiProcessorCx; ACPI_PROCESSOR_MAX_POWER]) -> (i32, usize),
    verify: impl FnOnce(&mut [AcpiProcessorCx; ACPI_PROCESSOR_MAX_POWER]) -> usize,
) -> Result<usize, i32> {
    *states = [AcpiProcessorCx::default(); ACPI_PROCESSOR_MAX_POWER];
    let cst = if nocst {
        Err(-19)
    } else {
        let (eval_result, count) = cst_eval(states);
        acpi_processor_get_power_info_cst(false, eval_result, count)
    };
    let has_cst = match cst {
        Ok(_) => true,
        Err(-19) => false, // fall back to the FADT leg
        Err(rc) => return Err(rc),
    };
    if !has_cst {
        // Fall back to the FADT leg on -ENODEV.
        let rc = acpi_processor_get_power_info_fadt(
            states,
            fadt.pblk,
            fadt.fadt_flags,
            fadt.c2_latency,
            fadt.c3_latency,
            fadt.num_online_cpus,
            fadt.check_c2_mp,
        );
        if rc != 0 {
            return Err(rc);
        }
    }
    acpi_processor_get_power_info_default(states);
    let working = verify(states);
    Ok(working)
}

/// `acpi_processor_get_power_info_cst()`
/// (processor_idle.c:303-319) over the value model:
/// `nocst` → `-ENODEV`; propagate the `_CST` eval
/// result; a zero count is `-EFAULT`; success sets
/// `has_cst`.
pub fn acpi_processor_get_power_info_cst(
    nocst: bool,
    eval_result: i32,
    count: usize,
) -> Result<bool, i32> {
    if nocst {
        return Err(-19);
    }
    if eval_result != 0 {
        return Err(eval_result);
    }
    if count == 0 {
        return Err(-14);
    }
    Ok(true) // has_cst = 1
}
