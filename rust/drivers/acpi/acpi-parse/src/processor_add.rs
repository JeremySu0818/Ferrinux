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

/// `acpi_processor_add()` (acpi_processor.c:419-472)
/// binding shell: allocate the processor record, run
/// `acpi_processor_get_info`'s identity half, publish
/// per-cpu state, bind to the cpu device. Returns 1
/// when the probe attached (the C success contract).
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
