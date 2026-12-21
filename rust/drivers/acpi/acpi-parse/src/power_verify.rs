//! C-state verification (drivers/acpi/processor_idle.c:322-470):
//! the C3 bus-mastering gate, the latency-order
//! (buggy_latency) detection, and the `acpi_cst_latency_sort`
//! workaround. The static `bm_check_flag` cache is
//! modeled as a caller-owned `BmCheckCache`; LAPIC timer
//! checks are a caller callback seam.

use crate::power_info::{AcpiProcessorCx, ACPI_PROCESSOR_MAX_POWER};

/// `ACPI_FADT_WBINVD` (acpi_local.h).
pub const ACPI_FADT_WBINVD: u32 = 1 << 4;

/// Inputs to the C3 gate.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct C3VerifyInput {
    pub piix4_fdma: bool,
    /// The `bm_check`/`bm_control` flags determined by
    /// `acpi_processor_power_init_bm_check` (first CPU).
    pub bm_check: bool,
    pub bm_control: bool,
    pub has_cst: bool,
    pub fadt_flags: u32,
}

/// The cached static `bm_check_flag`/`bm_control_flag`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BmCheckCache {
    Uninitialized,
    Cached { bm_check: bool, bm_control: bool },
}

/// `acpi_processor_power_verify_c3()` (processor_idle.c:322-398):
/// marks a C3 state valid only when its address is set,
/// the PIIX4 Type-F DMA erratum does not apply, and the
/// bus-mastering / WBINVD gates pass. Returns the
/// effective `(bm_check, bm_control)` flags written to
/// `pr->flags` on the first-CPU determination.
pub fn acpi_processor_power_verify_c3(
    cx: &mut AcpiProcessorCx,
    input: &C3VerifyInput,
    cache: &mut BmCheckCache,
) -> (bool, bool) {
    if cx.address == 0 {
        return (input.bm_check, input.bm_control);
    }
    if input.piix4_fdma {
        return (input.bm_check, input.bm_control);
    }
    let (bm_check, bm_control) = match *cache {
        BmCheckCache::Uninitialized => {
            *cache = BmCheckCache::Cached {
                bm_check: input.bm_check,
                bm_control: input.bm_control,
            };
            (input.bm_check, input.bm_control)
        }
        BmCheckCache::Cached {
            bm_check,
            bm_control,
        } => (bm_check, bm_control),
    };
    let ok = if bm_check {
        // Without bm_control, C3 needs a _CST table.
        bm_control || input.has_cst
    } else {
        input.fadt_flags & ACPI_FADT_WBINVD != 0
    };
    if ok {
        cx.valid = 1;
    }
    (bm_check, bm_control)
}

/// `acpi_cst_latency_sort()` (processor_idle.c:400-418):
/// sorts latencies of valid states ascending by swapping
/// `latency` fields only (types stay in place).
pub fn acpi_cst_latency_sort(states: &mut [AcpiProcessorCx]) {
    for i in 1..states.len() {
        if states[i].valid == 0 {
            continue;
        }
        let (mut j, mut k) = (i as i64 - 1, i as i64);
        while j >= 0 {
            if states[j as usize].valid == 0 {
                j -= 1;
                continue;
            }
            if states[j as usize].latency > states[k as usize].latency {
                // Only the latencies swap; types stay in place.
                let (a, b) = (states[j as usize].latency, states[k as usize].latency);
                states[j as usize].latency = b;
                states[k as usize].latency = a;
            }
            k = j;
            j -= 1;
        }
    }
}

/// `acpi_processor_power_verify()` (processor_idle.c:420-470):
/// walk states 1..=max_cstate; C1 always valid, C2 valid
/// iff address set, C3 via `verify_c3`; a non-decreasing
/// type with a decreasing latency marks `buggy_latency`
/// and triggers the latency sort over `states[1..max_cstate]`.
/// `timer_check` models `lapic_timer_check_state` /
/// `tsc_check_state` per valid state. Returns the working
/// state count.
pub fn acpi_processor_power_verify(
    states: &mut [AcpiProcessorCx; ACPI_PROCESSOR_MAX_POWER],
    max_cstate: usize,
    c3: &C3VerifyInput,
    cache: &mut BmCheckCache,
    mut timer_check: impl FnMut(usize, &AcpiProcessorCx),
) -> usize {
    let mut working = 0usize;
    let mut last_latency = 0u32;
    let mut last_type = 0u8;
    let mut buggy_latency = false;
    let end = max_cstate.min(ACPI_PROCESSOR_MAX_POWER - 1);
    for (offset, cx) in states.iter_mut().skip(1).take(end).enumerate() {
        let i = offset + 1;
        match cx.type_ {
            1 => cx.valid = 1, // ACPI_STATE_C1
            2 => {
                if cx.address != 0 {
                    cx.valid = 1; // ACPI_STATE_C2
                }
            }
            3 => {
                acpi_processor_power_verify_c3(cx, c3, cache);
            }
            _ => {}
        }
        if cx.valid == 0 {
            continue;
        }
        if cx.type_ >= last_type && cx.latency < last_latency {
            buggy_latency = true;
        }
        last_latency = cx.latency;
        last_type = cx.type_;
        timer_check(i, cx);
        working += 1;
    }
    if buggy_latency {
        // Sort states[1..max_cstate] (upstream `&states[1], max_cstate`).
        let len = end.min(states.len() - 1);
        acpi_cst_latency_sort(&mut states[1..=len]);
    }
    working
}
