//! `acpi_processor_set_per_cpu` + the binding shell of
//! `acpi_processor_add()` (drivers/acpi/acpi_processor.c:
//! 199-224, 419-472). The `_PDC`/`_OSC` probes, idle
//! states, and the processor driver's `.probe()` body
//! are recorded absences; the binding edge (get_cpu_device
//! → acpi_bind_one → device_attach) is modelled as a
//! `bound` flag + the C return-value contract.

use crate::processor_info::{acpi_processor_get_info, ProcessorInfo, ProcessorInfoErr, ProcessorProbe};
use crate::scan_handlers::{ProcessorIdTracker, NR_CPUS};

/// Per-cpu processor publication (processor_core.c's
/// `processor_device_array` + `processors` DEFINE_PER_CPU).
#[derive(Clone, Debug)]
pub struct ProcessorRegistry {
    /// `per_cpu(processor_device_array, cpu)` — the
    /// acpi_device slot bound to this cpu.
    pub device_array: [Option<usize>; NR_CPUS],
    /// `per_cpu(processors, cpu)` — the acpi_processor.
    pub processors: [Option<usize>; NR_CPUS],
    /// The cpu device exists (`get_cpu_device(id) != NULL`).
    pub cpu_devices: [bool; NR_CPUS],
    /// `acpi_bind_one(dev, device)` succeeded.
    pub bound: [bool; NR_CPUS],
}

impl Default for ProcessorRegistry {
    fn default() -> Self {
        ProcessorRegistry {
            device_array: [None; NR_CPUS],
            processors: [None; NR_CPUS],
            cpu_devices: [false; NR_CPUS],
            bound: [false; NR_CPUS],
        }
    }
}

/// `acpi_processor_set_per_cpu()` (acpi_processor.c:199-224):
/// publish `device`/`pr` for `pr->id`, refusing a second
/// distinct device for the same cpu.
pub fn acpi_processor_set_per_cpu(
    reg: &mut ProcessorRegistry,
    pr_slot: usize,
    id: i32,
    device: usize,
) -> i32 {
    if id < 0 || id as usize >= NR_CPUS {
        return -22; // BUG_ON(id >= nr_cpu_ids) modelled loud
    }
    if let Some(existing) = reg.device_array[id as usize] {
        if existing != device {
            return -22; // -EINVAL (wrong ACPI id warning leg)
        }
    }
    reg.device_array[id as usize] = Some(device);
    reg.processors[id as usize] = Some(pr_slot);
    0
}

/// `acpi_processor_hotadd_init()` (acpi_processor.c:227):
/// map the CPU, publish per-cpu state, and register
/// the arch CPU. Failures unwind in reverse:
/// `set_per_cpu` failure unmaps; `arch_register_cpu`
/// failure clears the processors slot and unmaps.
/// `invalid_phys_cpuid` short-circuits to `-ENODEV`.
/// Callback bundle for `acpi_processor_hotadd_init`.
pub struct HotaddOps<'a> {
    pub acpi_map_cpu: &'a mut dyn FnMut() -> Result<i32, i32>,
    pub set_per_cpu: &'a mut dyn FnMut(i32) -> i32,
    pub arch_register_cpu: &'a mut dyn FnMut(i32) -> i32,
    pub acpi_unmap_cpu: &'a mut dyn FnMut(i32),
}

pub fn acpi_processor_hotadd_init(
    reg: &mut ProcessorRegistry,
    _pr_slot: usize,
    _phys_id: u32,
    invalid_phys_cpuid: bool,
    ops: &mut HotaddOps<'_>,
) -> i32 {
    if invalid_phys_cpuid {
        return -19; // -ENODEV
    }
    let Ok(id) = (ops.acpi_map_cpu)() else {
        return -19;
    };
    let ret = (ops.set_per_cpu)(id);
    if ret != 0 {
        (ops.acpi_unmap_cpu)(id);
        return ret;
    }
    let ret = (ops.arch_register_cpu)(id);
    if ret != 0 {
        // Leave the device array in place to detect
        // buggy BIOS; clear the processors slot.
        if id >= 0 && (id as usize) < NR_CPUS {
            reg.processors[id as usize] = None;
        }
        (ops.acpi_unmap_cpu)(id);
        return ret;
    }
    0
}

/// `acpi_processor_add()` (acpi_processor.c:419-472)
/// binding shell: allocate the processor record, run
/// `acpi_processor_get_info`'s identity half, publish
/// per-cpu state, bind to the cpu device. Returns 1
/// when the probe attached (the C success contract).
/// `acpi_processor_claim_cst_control()`
/// (acpi_processor.c:798): claim `_CST` control via
/// the FADT SMI command. A NULL `cst_control` or an
/// already-claimed state returns true without writing;
/// a failed port write returns false.
pub fn acpi_processor_claim_cst_control(
    smi_command: u32,
    cst_control: u8,
    claimed: &mut bool,
    write_port: impl FnOnce(u32, u8) -> bool,
) -> bool {
    if cst_control == 0 || *claimed {
        return true;
    }
    if !write_port(smi_command, cst_control) {
        return false;
    }
    *claimed = true;
    true
}

/// `acpi_pcc_cpufreq_init()` (acpi_processor.c:180):
/// when `\ _SB` resolves and exposes `PCCH`, register
/// the pcc-cpufreq device.
pub fn acpi_pcc_cpufreq_init(sb_handle_ok: bool, has_pcch: bool) -> bool {
    sb_handle_ok && has_pcch
}

/// `acpi_processor_init()` (acpi_processor.c:788): check
/// duplicate processor IDs, register the processor and
/// container scan handlers, then init PCC cpufreq.
/// Returns the step sequence executed.
pub fn acpi_processor_init(
    mut check_duplicates: impl FnMut(),
    mut add_processor_handler: impl FnMut(),
    mut add_container_handler: impl FnMut(),
    mut pcc_cpufreq_init: impl FnMut(),
) -> [&'static str; 4] {
    check_duplicates();
    add_processor_handler();
    add_container_handler();
    pcc_cpufreq_init();
    [
        "check_duplicates",
        "add_processor_handler",
        "add_container_handler",
        "pcc_cpufreq_init",
    ]
}

/// `acpi_processor_add` error-path ladder
/// (acpi_processor.c:419-472): the unwind sequence on
/// each failure, returning `(result, steps)`.
pub fn acpi_processor_add_paths(
    device_enabled: bool,
    alloc_ok: bool,
    cpumask_ok: bool,
    get_info_ok: bool,
    has_cpu_device: bool,
    bind_ok: bool,
    attach_ok: bool,
) -> (i32, [&'static str; 6]) {
    let mut steps = ["", "", "", "", "", ""];
    let mut n = 0usize;
    let mut push = |s: &'static str| {
        if n < steps.len() {
            steps[n] = s;
            n += 1;
        }
    };
    if !device_enabled {
        return (-19, steps);
    }
    if !alloc_ok {
        return (-12, steps);
    }
    if !cpumask_ok {
        push("free_pr");
        return (-12, steps);
    }
    if !get_info_ok {
        push("clear_driver_data");
        push("free_cpumask");
        push("free_pr");
        return (-19, steps);
    }
    if !has_cpu_device {
        push("clear_per_cpu");
        push("clear_driver_data");
        push("free_cpumask");
        push("free_pr");
        return (-19, steps);
    }
    if !bind_ok {
        push("clear_per_cpu");
        push("clear_driver_data");
        push("free_cpumask");
        push("free_pr");
        return (-22, steps);
    }
    if !attach_ok {
        push("unbind_one");
        push("clear_per_cpu");
        push("clear_driver_data");
        push("free_cpumask");
        push("free_pr");
        return (-19, steps);
    }
    (1, steps) // attached: the C success contract
}

#[allow(clippy::too_many_arguments)] // the pinned acpi_processor_add context
pub fn acpi_processor_add(
    reg: &mut ProcessorRegistry,
    probe: &ProcessorProbe,
    madt: &[u8],
    tracker: &ProcessorIdTracker,
    nr_cpu_ids: usize,
    cpu_physical_id: &[u32],
    num_online_cpus: usize,
    has_cpu_in_madt: bool,
    fadt_duty: (u8, u8),
    cpu0_initialized: &mut bool,
    device_slot: usize,
) -> Result<ProcessorInfo, i32> {
    // kzalloc_obj(struct acpi_processor) — slot model:
    // the caller supplies the record slot.
    let info = acpi_processor_get_info(
        probe,
        madt,
        tracker,
        nr_cpu_ids,
        cpu_physical_id,
        num_online_cpus,
        has_cpu_in_madt,
        fadt_duty,
        cpu0_initialized,
    )
    .map_err(|e| match e {
        ProcessorInfoErr::EvaluateFailed => -19, // -ENODEV
        ProcessorInfoErr::Duplicate => -19,
    })?;
    if !reg.cpu_devices.get(info.id as usize).copied().unwrap_or(false) {
        // hotadd path (acpi_processor_hotadd_init) — the
        // CPU is not yet registered; recorded absence,
        // honest -ENODEV rather than a fake success.
        return Err(-19);
    }
    if acpi_processor_set_per_cpu(reg, device_slot, info.id, device_slot) != 0 {
        return Err(-22);
    }
    reg.bound[info.id as usize] = true; // acpi_bind_one + device_attach
    Ok(info)
}
