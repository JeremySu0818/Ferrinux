//! `_PDC` handshake (drivers/acpi/processor_pdc.c,
//! pinned v7.3.9): the 12-byte capability buffer,
//! `acpi_processor_alloc_pdc`, `acpi_processor_eval_pdc`,
//! `acpi_processor_set_pdc`.
//!
//! Recorded absences: `arch_acpi_set_proc_cap_bits`'s
//! Intel flag computation (the caller supplies the arch
//! bits), the `acpi_evaluate_object` AML dispatch (the
//! caller supplies the eval leg), and
//! `acpi_early_processor_set_pdc`'s namespace walk.

/// `ACPI_PDC_REVISION_ID` (acpi/processor.h).
pub const ACPI_PDC_REVISION_ID: u32 = 0x1;

/// The 12-byte `_PDC` input buffer (three u32 words).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PdcBuffer {
    pub words: [u32; 3],
}

impl PdcBuffer {
    /// `acpi_set_pdc_bits()` (processor_pdc.c:18-26):
    /// revision, count=1, then the arch capability bits.
    pub fn acpi_set_pdc_bits(arch_bits: u32) -> PdcBuffer {
        PdcBuffer {
            words: [ACPI_PDC_REVISION_ID, 1, arch_bits],
        }
    }
}

/// `struct acpi_object_list` for the single BUFFER
/// object `acpi_processor_alloc_pdc()` builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PdcObjectList {
    pub buffer: PdcBuffer,
}

/// `acpi_processor_alloc_pdc()` (processor_pdc.c:28-63):
/// allocate the one-element list wrapping the BUFFER.
pub fn acpi_processor_alloc_pdc(arch_bits: u32) -> Option<PdcObjectList> {
    Some(PdcObjectList {
        buffer: PdcBuffer::acpi_set_pdc_bits(arch_bits),
    })
}

/// `acpi_processor_eval_pdc()` (processor_pdc.c:71-82):
/// evaluate `_PDC` on `handle` with the list; returns
/// the eval result (false = failure, legacy fallback).
pub fn acpi_processor_eval_pdc(
    handle_present: bool,
    pdc_in: &PdcObjectList,
    eval: &mut dyn FnMut(&[u32]) -> bool,
) -> bool {
    if !handle_present {
        return false;
    }
    eval(&pdc_in.buffer.words)
}

/// `acpi_processor_set_pdc()` (processor_pdc.c:84-102):
/// gated on `arch_has_acpi_pdc()`; builds the list and
/// evaluates `_PDC`.
pub fn acpi_processor_set_pdc(
    handle_present: bool,
    arch_has_pdc: bool,
    arch_bits: u32,
    eval: &mut dyn FnMut(&[u32]) -> bool,
) -> bool {
    if !arch_has_pdc {
        return false;
    }
    let Some(obj_list) = acpi_processor_alloc_pdc(arch_bits) else {
        return false;
    };
    acpi_processor_eval_pdc(handle_present, &obj_list, eval)
}
