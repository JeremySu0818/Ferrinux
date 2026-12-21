//! Processor thermal cooling state math
//! (drivers/acpi/processor_thermal.c:80-310): the
//! max-state composition, current-state sum, the
//! set-state split between cpufreq reduction steps
//! and throttling states, and the max-step derivation
//! from the reduction percentage. The cpufreq policy
//! and throttling setters are caller seams.

/// `CPUFREQ_THERMAL_MIN_STEP` (processor_thermal.c).
pub const CPUFREQ_THERMAL_MIN_STEP: i32 = 0;
/// Default `cpufreq_thermal_reduction_pctg`.
pub const CPUFREQ_THERMAL_REDUCTION_PCTG_DEFAULT: i32 = 20;
/// Default `cpufreq_thermal_max_step`.
pub const CPUFREQ_THERMAL_MAX_STEP_DEFAULT: i32 = 3;

/// The per-processor thermal inputs (value model).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThermalProcessor {
    pub throttling_flag: bool,
    pub throttling_state_count: u32,
    pub throttling_state: u32,
    /// `reduction_step(cpu)` — the cpufreq step.
    pub reduction_step: i32,
}

/// `cpufreq_get_max_state` with `CONFIG_CPU_FREQ`:
/// `cpufreq_thermal_max_step` when a policy exists,
/// else 0.
pub fn cpufreq_get_max_state(has_policy: bool, max_step: i32) -> i32 {
    if has_policy {
        max_step
    } else {
        0
    }
}

/// `acpi_processor_max_state` (processor_thermal.c:215):
/// cpufreq steps plus `throttling.state_count - 1`
/// when throttling is flagged.
pub fn acpi_processor_max_state(pr: &ThermalProcessor, cpufreq_max: i32) -> i32 {
    let mut max_state = cpufreq_max;
    if pr.throttling_flag {
        max_state += pr.throttling_state_count.wrapping_sub(1) as i32;
    }
    max_state
}

/// `processor_get_cur_state` (processor_thermal.c:235):
/// the reduction step plus the throttling state.
pub fn processor_get_cur_state(pr: &ThermalProcessor) -> u64 {
    let mut cur = pr.reduction_step.max(0) as u64;
    if pr.throttling_flag {
        cur += pr.throttling_state as u64;
    }
    cur
}

/// `processor_set_cur_state` (processor_thermal.c:255):
/// split `state` between the cpufreq reduction step
/// (≤ `max_pstate`) and the throttling state. The
/// setters are caller seams invoked in upstream order.
pub fn processor_set_cur_state(
    pr: &mut ThermalProcessor,
    state: u64,
    cpufreq_max: i32,
    mut set_cpufreq: impl FnMut(i32),
    mut set_throttling: impl FnMut(i32) -> i32,
) -> i32 {
    let max_pstate = cpufreq_max;
    if state as i64 > acpi_processor_max_state(pr, cpufreq_max) as i64 {
        return -22; // -EINVAL
    }
    if state as i64 <= max_pstate as i64 {
        if pr.throttling_flag && pr.throttling_state != 0 {
            set_throttling(0);
        }
        set_cpufreq(state as i32);
        0
    } else {
        set_cpufreq(max_pstate);
        set_throttling(state as i32 - max_pstate)
    }
}

/// `acpi_thermal_cpufreq_config` (processor_thermal.c):
/// derive `cpufreq_thermal_max_step = 100 / pctg - 2`
/// from the arch reduction percentage; a zero pctg
/// leaves the defaults untouched.
pub fn acpi_thermal_cpufreq_config(
    arch_pctg: i32,
) -> (i32, i32) {
    // (reduction_pctg, max_step)
    if arch_pctg == 0 {
        (
            CPUFREQ_THERMAL_REDUCTION_PCTG_DEFAULT,
            CPUFREQ_THERMAL_MAX_STEP_DEFAULT,
        )
    } else {
        (arch_pctg, 100 / arch_pctg - 2)
    }
}

/// `cpufreq_update_thermal_limit` frequency math
/// (processor_thermal.c:95): `max_freq * (100 -
/// step * pctg) / 100`.
pub fn cpufreq_thermal_limit(max_freq: u64, step: i32, pctg: i32) -> u64 {
    (max_freq * (100 - step * pctg) as u64) / 100
}
