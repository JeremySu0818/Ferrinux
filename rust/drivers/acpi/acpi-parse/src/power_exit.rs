//! `acpi_processor_power_init` / `acpi_processor_power_exit`
//! flag legs (drivers/acpi/processor_idle.c:1151-1185):
//! the cpuidle-driver and boot-param gates, the
//! `power_setup_done` bookkeeping, and the thermal
//! exit link removal order. cpuidle registration
//! itself is a caller seam.

/// The `pr->flags` power bookkeeping (value model).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PowerFlags {
    pub power: bool,
    pub power_setup_done: bool,
}

/// `acpi_processor_power_init` decision
/// (processor_idle.c:1151-1185): returns
/// `(setup_done, register_device)` — when the cpuidle
/// driver is the ACPI idle driver and idle is not
/// boot-disabled, a successful `get_power_info` marks
/// `power_setup_done` and (when `power` is set) a
/// device is registered; a registration failure
/// clears `power_setup_done`.
pub fn acpi_processor_power_init(
    flags: &mut PowerFlags,
    is_acpi_idle_driver: bool,
    disabled_by_idle_boot_param: bool,
    get_power_info_ok: bool,
    register_ok: bool,
) -> bool {
    // Returns whether a cpuidle device was registered.
    if !is_acpi_idle_driver || disabled_by_idle_boot_param {
        return false;
    }
    if get_power_info_ok {
        flags.power_setup_done = true;
    }
    if !flags.power {
        return false;
    }
    if register_ok {
        true
    } else {
        flags.power_setup_done = false;
        false
    }
}

/// `CPUIDLE_STATE_MAX` (cpuidle.h:19).
pub const CPUIDLE_STATE_MAX: usize = 10;
/// `ACPI_IDLE_STATE_START` (processor_idle.c:40) with
/// `CONFIG_ARCH_HAS_CPU_RELAX` (x86).
pub const ACPI_IDLE_STATE_START: usize = 1;

/// `acpi_processor_setup_cpuidle_cx()`
/// (processor_idle.c:1090): collect the valid C-states
/// in index order starting at `ACPI_IDLE_STATE_START`,
/// bounded by `max_cstate` (0 → 1) and
/// `CPUIDLE_STATE_MAX`. Returns the state indices.
pub fn acpi_processor_setup_cpuidle_cx(
    states: &[crate::power_info::AcpiProcessorCx],
    max_cstate: usize,
) -> [usize; CPUIDLE_STATE_MAX] {
    let max_cstate = if max_cstate == 0 { 1 } else { max_cstate };
    let mut out = [0usize; CPUIDLE_STATE_MAX];
    let mut count = ACPI_IDLE_STATE_START;
    for (offset, cx) in states
        .iter()
        .skip(1)
        .take(states.len().saturating_sub(1).min(crate::power_info::ACPI_PROCESSOR_MAX_POWER - 1))
        .enumerate()
    {
        let i = offset + 1;
        if i > max_cstate || count >= CPUIDLE_STATE_MAX {
            break;
        }
        if cx.valid == 0 {
            continue;
        }
        out[count] = i;
        count += 1;
    }
    out
}

/// One cpuidle state entry built from an LPI state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuidleLpiState {
    pub name: [u8; 16],
    pub desc: [u8; 32],
    pub exit_latency: u32,
    pub target_residency: u32,
    pub flags: u32,
}

/// `acpi_processor_setup_lpi_states()`
/// (processor_idle.c:924): map each LPI state to a
/// cpuidle state (`LPI-%d`, wake/min residency,
/// arch flags, RCU_IDLE for non-zero FFH states).
/// `arch_flags_to_flags` models
/// `arch_get_idle_state_flags`. Returns
/// `(state_count, safe_state_index, states)`.
pub fn acpi_processor_setup_lpi_states(
    lpi_states: &[Option<crate::lpi::AcpiLpiState>],
    count: usize,
    arch_flags_to_flags: impl Fn(u32) -> u32,
) -> (usize, i32, [CpuidleLpiState; CPUIDLE_STATE_MAX]) {
    let mut states = [CpuidleLpiState::default(); CPUIDLE_STATE_MAX];
    let mut i = 0usize;
    let mut safe_state_index: i32 = -1;
    while i < count && i < CPUIDLE_STATE_MAX {
        let Some(lpi) = lpi_states.get(i).copied().flatten() else {
            break;
        };
        let mut name = [0u8; 16];
        let label = b"LPI-";
        name[..label.len()].copy_from_slice(label);
        let mut digit = i;
        let mut pos = label.len();
        if digit == 0 {
            name[pos] = b'0';
            pos += 1;
        }
        let mut tmp = [0u8; 4];
        let mut d = 0;
        while digit != 0 {
            tmp[d] = b'0' + (digit % 10) as u8;
            digit /= 10;
            d += 1;
        }
        tmp[..d].reverse();
        name[pos..pos + d].copy_from_slice(&tmp[..d]);
        let mut flags = arch_flags_to_flags(lpi.arch_flags);
        if i != 0 && lpi.entry_method == crate::lpi::ACPI_CSTATE_FFH {
            flags |= 1 << 6; // CPUIDLE_FLAG_RCU_IDLE
        }
        let mut desc = [0u8; 32];
        let n = lpi.desc.iter().position(|&b| b == 0).unwrap_or(32);
        desc[..n].copy_from_slice(&lpi.desc[..n]);
        states[i] = CpuidleLpiState {
            name,
            desc,
            exit_latency: lpi.wake_latency,
            target_residency: lpi.min_residency,
            flags,
        };
        safe_state_index = i as i32;
        i += 1;
    }
    (i, safe_state_index, states)
}

/// One cpuidle state entry built from a C-state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuidleCxState {
    pub name: [u8; 16],
    pub desc: [u8; 32],
    pub exit_latency: u32,
    pub target_residency: u32,
    pub flags: u32,
    pub has_s2idle: bool,
}

/// `acpi_processor_setup_cstates()` (processor_idle.c:760):
/// map each valid C-state to a cpuidle state starting
/// at index 1 (poll state), `C%d` naming,
/// `target_residency = latency * latency_factor`,
/// safe_state_index for C1/C2, s2idle for non-C1
/// (unless `fallback_to_c1`), TIMER_STOP when
/// `needs_broadcast`, TLB_FLUSHED + RCU_IDLE for C3.
/// Returns `(state_count, safe_state_index, states)`.
pub fn acpi_processor_setup_cstates(
    states: &[crate::power_info::AcpiProcessorCx],
    max_cstate: usize,
    latency_factor: u32,
    bm_check: bool,
    fallback_to_c1: bool,
    needs_broadcast: impl Fn(&crate::power_info::AcpiProcessorCx) -> bool,
) -> (usize, i32, [CpuidleCxState; CPUIDLE_STATE_MAX]) {
    let max_cstate = if max_cstate == 0 { 1 } else { max_cstate };
    let mut out = [CpuidleCxState::default(); CPUIDLE_STATE_MAX];
    let mut count = ACPI_IDLE_STATE_START;
    let mut safe_state_index: i32 = -1;
    for (offset, cx) in states
        .iter()
        .skip(1)
        .take(states.len().saturating_sub(1).min(crate::power_info::ACPI_PROCESSOR_MAX_POWER - 1))
        .enumerate()
    {
        let i = offset + 1;
        if i > max_cstate || count >= CPUIDLE_STATE_MAX {
            break;
        }
        if cx.valid == 0 {
            continue;
        }
        let mut name = [0u8; 16];
        name[..1].copy_from_slice(b"C");
        let mut digit = i;
        let mut pos = 1;
        if digit == 0 {
            name[pos] = b'0';
            pos += 1;
        }
        let mut tmp = [0u8; 4];
        let mut d = 0;
        while digit != 0 {
            tmp[d] = b'0' + (digit % 10) as u8;
            digit /= 10;
            d += 1;
        }
        tmp[..d].reverse();
        name[pos..pos + d].copy_from_slice(&tmp[..d]);
        let mut desc = [0u8; 32];
        let n = cx.desc.iter().position(|&b| b == 0).unwrap_or(32);
        desc[..n].copy_from_slice(&cx.desc[..n]);
        let mut flags = 0u32;
        if needs_broadcast(cx) {
            flags |= 1 << 2; // CPUIDLE_FLAG_TIMER_STOP
        }
        if cx.type_ == 3 {
            flags |= 1 << 5; // CPUIDLE_FLAG_TLB_FLUSHED
            if bm_check {
                flags |= 1 << 6; // CPUIDLE_FLAG_RCU_IDLE
            }
        }
        if cx.type_ == 1 || cx.type_ == 2 {
            safe_state_index = count as i32;
        }
        out[count] = CpuidleCxState {
            name,
            desc,
            exit_latency: cx.latency,
            target_residency: cx.latency.wrapping_mul(latency_factor),
            flags,
            has_s2idle: cx.type_ != 1 && !fallback_to_c1,
        };
        count += 1;
    }
    (count, safe_state_index, out)
}

/// `acpi_processor_setup_cpuidle_states()`
/// (processor_idle.c:949): clear the driver state
/// table, reset `safe_state_index`, then dispatch to
/// the LPI or C-state mapping. Returns `None` when
/// the power flags do not permit setup; otherwise the
/// branch taken.
pub fn acpi_processor_setup_cpuidle_states(
    flags: &PowerFlags,
    has_lpi: bool,
) -> Option<&'static str> {
    if !flags.power_setup_done || !flags.power {
        return None;
    }
    if has_lpi {
        Some("lpi")
    } else {
        Some("cstates")
    }
}

/// `acpi_processor_hotplug()` (processor_idle.c:1006):
/// no-op when idle is boot-disabled; `-ENODEV` when
/// `power_setup_done` is clear or no cpuidle device
/// exists; otherwise re-run power info and, when
/// `power` is set, enable the device.
pub fn acpi_processor_hotplug(
    flags: &mut PowerFlags,
    has_device: bool,
    disabled_by_idle_boot_param: bool,
    mut get_power_info: impl FnMut() -> i32,
    mut enable_device: impl FnMut() -> i32,
) -> i32 {
    if disabled_by_idle_boot_param {
        return 0;
    }
    if !flags.power_setup_done || !has_device {
        return -19; // -ENODEV
    }
    let ret = get_power_info();
    if ret == 0 && flags.power {
        enable_device()
    } else {
        ret
    }
}

/// `acpi_processor_power_state_has_changed()`
/// (processor_idle.c:1026): boot-disabled → 0;
/// `!power_setup_done` → `-ENODEV`; the re-registration
/// dance runs only for CPU 0 under the ACPI idle
/// driver. Returns whether the dance ran.
pub fn acpi_processor_power_state_has_changed(
    id: u32,
    flags: &PowerFlags,
    is_acpi_idle_driver: bool,
    disabled_by_idle_boot_param: bool,
) -> Result<bool, i32> {
    if disabled_by_idle_boot_param {
        return Ok(false);
    }
    if !flags.power_setup_done {
        return Err(-19); // -ENODEV
    }
    Ok(id == 0 && is_acpi_idle_driver)
}

/// `ACPI_PROCESSOR_NOTIFY_*` event codes (acpi.h).
pub const ACPI_PROCESSOR_NOTIFY_PERFORMANCE: u32 = 0x80;
pub const ACPI_PROCESSOR_NOTIFY_POWER: u32 = 0x81;
pub const ACPI_PROCESSOR_NOTIFY_THROTTLING: u32 = 0x82;
pub const ACPI_PROCESSOR_NOTIFY_HIGEST_PERF_CHANGED: u32 = 0x85;

/// `acpi_processor_notify()` (processor_driver.c:52):
/// route the event; PERFORMANCE re-reads the platform
/// limit and emits a netlink event only when it
/// changed. Returns `Some(ev_data)` when a netlink
/// event is generated, `None` otherwise.
pub fn acpi_processor_notify(
    event: u32,
    saved_limit: i64,
    ppc_has_changed: impl FnOnce() -> i64,
    power_state_has_changed: impl FnOnce(),
    tstate_has_changed: impl FnOnce(),
    update_limits: impl FnOnce(),
) -> Option<i64> {
    match event {
        ACPI_PROCESSOR_NOTIFY_PERFORMANCE => {
            let ev_data = ppc_has_changed();
            if saved_limit == ev_data {
                return None;
            }
            Some(ev_data)
        }
        ACPI_PROCESSOR_NOTIFY_POWER => {
            power_state_has_changed();
            Some(0)
        }
        ACPI_PROCESSOR_NOTIFY_THROTTLING => {
            tstate_has_changed();
            Some(0)
        }
        ACPI_PROCESSOR_NOTIFY_HIGEST_PERF_CHANGED => {
            update_limits();
            Some(0)
        }
        _ => None,
    }
}

/// Callback bundle for `acpi_soft_cpu_online`.
pub struct SoftOnlineOps<'a> {
    pub start: &'a mut dyn FnMut() -> i32,
    pub ppc: &'a mut dyn FnMut(),
    pub hotplug: &'a mut dyn FnMut(),
    pub reevaluate: &'a mut dyn FnMut(),
    pub tstate: &'a mut dyn FnMut(),
}

/// `acpi_soft_cpu_online()` (processor_driver.c:94):
/// first-time hotplug goes through `__acpi_processor_start`;
/// a normal re-online runs ppc_has_changed(0), hotplug,
/// reevaluate_tstate(false), then tstate_has_changed.
/// Returns `Some("start")` / `Some("reonline")` / `None`
/// (no processor or no device).
pub fn acpi_soft_cpu_online(
    has_processor: bool,
    has_device: bool,
    previously_online: bool,
    ops: &mut SoftOnlineOps<'_>,
) -> Option<&'static str> {
    if !has_processor || !has_device {
        return None;
    }
    if !previously_online {
        (ops.start)();
        Some("start")
    } else {
        (ops.ppc)();
        (ops.hotplug)();
        (ops.reevaluate)();
        (ops.tstate)();
        Some("reonline")
    }
}

/// `acpi_soft_cpu_dead()` (processor_driver.c:127):
/// reevaluate T-state for a dead CPU.
pub fn acpi_soft_cpu_dead(
    has_processor: bool,
    has_device: bool,
    mut reevaluate: impl FnMut(),
) -> bool {
    if !has_processor || !has_device {
        return false;
    }
    reevaluate();
    true
}

/// `__acpi_processor_start()` (processor_driver.c:154):
/// CPPC probe, power init, PSS perf init, thermal
/// init, then notify-handler install. Any thermal or
/// notify failure unwinds power (and thermal). Returns
/// the result; `previously_online` is set only on
/// success.
/// Callback bundle for `acpi_processor_start`.
pub struct ProcessorStartOps<'a> {
    pub cppc_probe: &'a mut dyn FnMut() -> i32,
    pub power_init: &'a mut dyn FnMut(),
    pub pss_perf_init: &'a mut dyn FnMut(),
    pub thermal_init: &'a mut dyn FnMut() -> i32,
    pub power_exit: &'a mut dyn FnMut(),
    pub thermal_exit: &'a mut dyn FnMut(),
    pub install_notify: &'a mut dyn FnMut() -> i32,
}

pub fn acpi_processor_start(
    previously_online: &mut bool,
    ops: &mut ProcessorStartOps<'_>,
) -> i32 {
    let _cppc_ret = (ops.cppc_probe)(); // dev_dbg only; tolerated
    (ops.power_init)();
    (ops.pss_perf_init)();
    let mut result = (ops.thermal_init)();
    if result != 0 {
        (ops.power_exit)();
        return result;
    }
    result = (ops.install_notify)();
    if result != 0 {
        result = -19; // -ENODEV
        (ops.thermal_exit)();
        (ops.power_exit)();
        return result;
    }
    *previously_online = true;
    0
}

/// `acpi_processor_stop()` (processor_driver.c:186):
/// remove the notify handler, then exit power, CPPC,
/// and thermal in that order. Returns `None` when
/// there is no ACPI companion device, else `Some(())`.
pub fn acpi_processor_stop(
    has_device: bool,
    mut remove_notify: impl FnMut(),
    mut power_exit: impl FnMut(),
    mut cppc_exit: impl FnMut(),
    mut thermal_exit: impl FnMut(),
) -> Option<()> {
    if !has_device {
        return None;
    }
    remove_notify();
    power_exit();
    cppc_exit();
    thermal_exit();
    Some(())
}

/// `acpi_processor_driver_init()` (processor_driver.c:242):
/// the initcall sequence — cpufreq notifier, idle
/// driver, driver registration, cpuhp states,
/// throttling init, invariance, SMT rescan — with the
/// unwind on `driver_register` / `cpuhp_setup_state`
/// failure. Returns the step sequence executed and
/// the result.
pub fn acpi_processor_driver_init(
    acpi_disabled: bool,
    cpufreq_register_ok: bool,
    mut driver_register: impl FnMut() -> i32,
    mut cpuhp_setup: impl FnMut() -> i32,
) -> (i32, [&'static str; 8]) {
    let mut steps = ["", "", "", "", "", "", "", ""];
    let mut n = 0usize;
    let mut push = |s: &'static str| {
        if n < steps.len() {
            steps[n] = s;
            n += 1;
        }
    };
    if acpi_disabled {
        return (0, steps);
    }
    if cpufreq_register_ok {
        push("cpufreq_notifier");
        push("ignore_ppc_init");
    }
    push("register_idle_driver");
    if driver_register() < 0 {
        push("unregister_idle_driver");
        if cpufreq_register_ok {
            push("unregister_cpufreq");
        }
        return (-19, steps);
    }
    push("driver_register");
    if cpuhp_setup() < 0 {
        push("driver_unregister");
        push("unregister_idle_driver");
        if cpufreq_register_ok {
            push("unregister_cpufreq");
        }
        return (-19, steps);
    }
    push("cpuhp_setup");
    push("throttling_init");
    push("init_invariance_cppc");
    push("rescan_dead_smt_siblings");
    (0, steps)
}

/// `acpi_processor_driver_exit()` (processor_driver.c:297):
/// cpufreq notifier removal (when initialized), cpuhp
/// state removal, driver unregister, idle driver
/// unregister. ACPI-disabled is a no-op.
pub fn acpi_processor_driver_exit(
    acpi_disabled: bool,
    cpufreq_initialized: bool,
) -> [&'static str; 5] {
    if acpi_disabled {
        return ["", "", "", "", ""];
    }
    let mut steps = ["", "", "", "", ""];
    let mut n = 0usize;
    if cpufreq_initialized {
        steps[n] = "unregister_cpufreq";
        n += 1;
    }
    steps[n] = "remove_cpuhp_online";
    n += 1;
    steps[n] = "remove_cpuhp_dead";
    n += 1;
    steps[n] = "driver_unregister";
    n += 1;
    steps[n] = "unregister_idle_driver";
    steps
}

/// `acpi_processor_power_exit` (processor_idle.c:1179):
/// unregister the cpuidle device when `power` is set
/// and clear `power_setup_done` (unless boot-disabled).
pub fn acpi_processor_power_exit(
    flags: &mut PowerFlags,
    disabled_by_idle_boot_param: bool,
) -> bool {
    // Returns whether a device was unregistered.
    if disabled_by_idle_boot_param {
        return false;
    }
    let unregister = flags.power;
    flags.power_setup_done = false;
    unregister
}

/// `acpi_processor_thermal_exit` link removal order
/// (processor_thermal.c:349-362): when a cooling
/// device exists, remove `thermal_cooling`, then
/// `device`, then unregister the cdev. Returns the
/// sequence executed.
pub fn acpi_processor_thermal_exit(has_cdev: bool) -> [&'static str; 3] {
    if has_cdev {
        ["thermal_cooling", "device", "unregister"]
    } else {
        ["", "", ""]
    }
}
