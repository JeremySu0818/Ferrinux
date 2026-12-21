//! `acpi_processor_get_info()`'s identity half
//! (drivers/acpi/acpi_processor.c:276-415): HID dispatch
//! (Processor object vs Device `_UID`), the duplicate
//! gate, `acpi_get_phys_id` → `acpi_map_cpuid`, the UP
//! no-MADT fallback, and the PBLK/throttling + `_SUN`
//! legs. The `_PDC`/`_OSC` probes, idle-state probing,
//! and the cpu-device binding (`acpi_processor_add`)
//! are recorded absences.

use crate::processor_core::{acpi_get_phys_id, acpi_map_cpuid, invalid_phys_cpuid};
use crate::scan_handlers::{
    ProcessorIdTracker, ACPI_PROCESSOR_DEVICE_HID, ACPI_PROCESSOR_OBJECT_HID,
};

/// Evaluated inputs to `acpi_processor_get_info` (the
/// AML legs the caller resolves: Processor-object
/// `proc_id`, Device `_UID`, PBLK fields, `_SUN`).
#[derive(Clone, Copy, Debug, Default)]
pub struct ProcessorProbe {
    /// `acpi_device_hid(device)`.
    pub hid: &'static [u8],
    /// Processor-object `proc_id` (LNXCPU leg); `None`
    /// models the `acpi_evaluate_object` failure.
    pub proc_id: Option<u32>,
    /// Device `_UID` (ACPI0007 leg); `None` models the
    /// `acpi_evaluate_integer` failure.
    pub uid: Option<u32>,
    /// `object.processor.pblk_address` / `pblk_length`.
    pub pblk_address: u64,
    pub pblk_length: u32,
    /// `acpi_evaluate_integer("_SUN")` result.
    pub sun: Option<u32>,
    /// `acpi_has_method(handle, "_PCT")`.
    pub has_pct: bool,
}

/// `struct acpi_processor` identity state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ProcessorInfo {
    pub acpi_id: u32,
    pub device_declaration: bool,
    pub phys_id: u32,
    pub id: i32,
    pub throttling_address: u64,
    pub duty_offset: u8,
    pub duty_width: u8,
    pub pblk: u64,
    pub sun: Option<u32>,
    /// The first-processor `_PCT` cpufreq registration
    /// leg fired (only on the first call).
    pub cpufreq_add_device: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProcessorInfoErr {
    /// Processor-object / `_UID` evaluation failed.
    EvaluateFailed,
    /// `acpi_duplicate_processor_id()` gate.
    Duplicate,
}

/// The throttling register inputs from the processor
/// object + FADT (acpi_processor.c:390-408).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ThrottlingPblk {
    pub address: u32,
    pub duty_offset: u8,
    pub duty_width: u8,
    pub pblk: u32,
}

/// `acpi_processor_get_info` PBLK leg: a NULL
/// `pblk_address` leaves throttling unset; a length
/// other than 6 is an error; otherwise publish the
/// address and the FADT duty field. Returns the
/// diagnostic class (`None` = published).
pub fn acpi_processor_get_info_pblk(
    pblk_address: u32,
    pblk_length: u32,
    fadt_duty_offset: u8,
    fadt_duty_width: u8,
) -> Option<ThrottlingPblk> {
    if pblk_address == 0 {
        return None;
    }
    if pblk_length != 6 {
        return None;
    }
    Some(ThrottlingPblk {
        address: pblk_address,
        duty_offset: fadt_duty_offset,
        duty_width: fadt_duty_width,
        pblk: pblk_address,
    })
}

/// `acpi_processor_get_info` `_SUN` leg: when `_SUN`
/// evaluates, the physical package id is fixed from
/// the slot number.
pub fn acpi_processor_get_info_sun(sun: Option<u64>) -> Option<u64> {
    sun
}

/// `acpi_processor_get_info()` identity half. `tracker`
/// is the duplicate-id bookkeeping; `cpu0_initialized`
/// models the static first-processor flag.
#[allow(clippy::too_many_arguments)] // the pinned get_info context
pub fn acpi_processor_get_info(
    probe: &ProcessorProbe,
    madt: &[u8],
    tracker: &ProcessorIdTracker,
    nr_cpu_ids: usize,
    cpu_physical_id: &[u32],
    num_online_cpus: usize,
    has_cpu_in_madt: bool,
    fadt_duty: (u8, u8),
    cpu0_initialized: &mut bool,
) -> Result<ProcessorInfo, ProcessorInfoErr> {
    let (acpi_id, device_declaration) = if probe.hid == ACPI_PROCESSOR_OBJECT_HID {
        (probe.proc_id.ok_or(ProcessorInfoErr::EvaluateFailed)?, false)
    } else if probe.hid == ACPI_PROCESSOR_DEVICE_HID {
        (probe.uid.ok_or(ProcessorInfoErr::EvaluateFailed)?, true)
    } else {
        return Err(ProcessorInfoErr::EvaluateFailed);
    };
    if tracker.duplicate_processor_id(acpi_id as i32) {
        return Err(ProcessorInfoErr::Duplicate);
    }
    let phys_id = acpi_get_phys_id(madt, device_declaration, acpi_id);
    let mut id = acpi_map_cpuid(phys_id, acpi_id, nr_cpu_ids, cpu_physical_id);
    let mut cpufreq_add_device = false;
    if !*cpu0_initialized {
        *cpu0_initialized = true;
        if !has_cpu_in_madt
            && id < 0
            && num_online_cpus == 1
            && invalid_phys_cpuid(phys_id)
        {
            id = 0;
        }
        if probe.has_pct {
            cpufreq_add_device = true;
        }
    }
    let (duty_offset, duty_width) = if probe.pblk_length == 6 {
        fadt_duty
    } else {
        (0, 0)
    };
    Ok(ProcessorInfo {
        acpi_id,
        device_declaration,
        phys_id,
        id,
        throttling_address: if probe.pblk_length == 6 {
            probe.pblk_address
        } else {
            0
        },
        duty_offset,
        duty_width,
        pblk: if probe.pblk_length == 6 {
            probe.pblk_address
        } else {
            0
        },
        sun: probe.sun,
        cpufreq_add_device,
    })
}
