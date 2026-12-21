//! Ferrinux in-tree Rust ACPI parsing (M-B.36-F).
//!
//! Functional mirror of the baseline ACPI parse path the golden-boot
//! lines depend on:
//!
//! - table root discovery + checksum validation
//!   (`drivers/acpi/acpica/tbxfroot.c`, `tbutils.c::acpi_tb_verify_checksum`),
//! - root-table entry walk + FADD special-casing
//!   (`tbutils.c::acpi_tb_parse_root_table`),
//! - AML namespace parse widths
//!   (`psargs.c::acpi_ps_get_next_package_length/_package_end/
//!   _get_next_namestring/_get_next_field`, `amlcode.h` opcode
//!   constants),
//! - ResourceTemplate descriptor decode
//!   (`acpi_dev_get_resources` + the `acpi_dev_resource_*` translations
//!   in the acpi_dev_resource path).
//!
//! Slice scope (namespace + static data; NO method execution — the
//! \_OSC legs stay deferred pending an AML interpreter, documented in
//! docs/inventory/07-implementation-classification.md). The parser
//! deliberately reproduces the kernel's *non-obvious* encodings:
//!
//! - multi-byte PkgLength uses byte0 bits [3:0] and byte k at bit
//!   `8k-4` (`psargs.c` "Byte1->[04:11]" comment); 1-byte PkgLength
//!   uses bits [5:0];
//! - PkgLength includes itself, excludes the opcode
//!   (`acpi_ps_get_next_package_end` returns `start + package_length`);
//! - ACPI-1.0 string encoding (DSDT revision 1): StringPrefix + chars +
//!   NUL with NO length field; revision >= 2 adds the 4-byte length.
//!
//! no_std; slice-based; no unsafe; every truncation/encoding failure
//! returns an explicit `AcpiErr` (fail-loud, ACPICA AE_*-shaped).

#![no_std]
#![deny(warnings)]

pub mod aml;
pub mod devices;
pub mod exec;
pub mod fadt;
pub mod fixed_events;
pub mod link;
pub mod osc;
pub mod pnpids;
pub mod processor_core;
pub mod processor_add;
pub mod ac_adapter;
pub mod battery;
pub mod bm_check;
pub mod cppc_probe;
pub mod perflib;
pub mod power_exit;
pub mod power_info;
pub mod power_verify;
pub mod processor_thermal;
pub mod thermal_zone;
pub mod ptc_throttling;
pub mod fan_core;
pub mod fadt_throttling;
pub mod lpi;
pub mod throttling;
pub mod processor_cst;
pub mod processor_info;
pub mod processor_osc;
pub mod processor_pdc;
pub mod resources;
pub mod scan_handlers;
pub mod tables;

/// ACPICA-shaped fatal parse errors (the baseline's AE_* equivalents
/// for every path this slice can fail).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AcpiErr {
    /// RSDP signature not found in the scan window (AE_AML_NO_ACPI_TABLES
    /// in acpi_tb_parse_memory_map).
    NoRsdp,
    /// RSDP extended checksum failure (acpi_tb_validate_rsdp).
    RsdpChecksum,
    /// Table checksum failure (acpi_tb_verify_checksum, AE_BAD_CHECKSUM).
    TableChecksum(&'static [u8; 4]),
    /// acpi_table_header length exceeds the available slice.
    TableTruncated,
    /// Root-table entry pointer walk out of range (AE_AML_BAD_HEADER
    /// family in acpi_tb_parse_root_table).
    RootEntryRange,
    /// AML byte stream truncated mid-term (AE_AML_STRING_LIMIT /
    /// AE_AML_PACKAGE_LIMIT family).
    AmlTruncated,
    /// PkgLength decodes past the enclosing boundary
    /// (AE_AML_PACKAGE_LIMIT, psloop/psargs).
    AmlPackageLimit,
    /// Unknown/unsupported opcode at the current position
    /// (AE_AML_BAD_OPCODE).
    AmlBadOpcode(u16),
    /// Namestring decode failure (AE_AML_BAD_NAME).
    AmlBadName,
    /// Invalid caller-supplied argument (AE_BAD_PARAMETER,
    /// e.g. an out-of-range link index or a zero IRQ).
    AmlBadParameter,
    /// Buffer declared a non-constant size object (AE_AML_OPERAND_TYPE
    /// family in the BufferOp argument path).
    AmlBadBufferSize,
    /// Operand class mismatch in an evaluated method (AE_AML_OPERAND_
    /// TYPE in acpi_ex_*, exec.rs: buffer in integer context, mixed
    /// LEqual classes, Store of a Buffer where the set stores
    /// integers).
    AmlOperandType,
    /// Local variable / method-scope name referenced before its first
    /// Store (AE_AML_UNINITIALIZED_LOCAL / AE_NOT_FOUND for CDW*
    /// before CreateDWordField).
    AmlNotInit,
    /// The method ran to its end without executing a Return
    /// (AE_AML_NO_RETURN_VALUE, psparse).
    AmlNoReturnValue,
    /// OperationRegion access outside the supported set (F.9c-2
    /// exec.rs: only PCI_Config space-2 regions with a fully
    /// resolved `_ADR` chain are touched; also every access through
    /// NoRegionOps) — explicit, never a silent zero.
    AmlUnsupportedRegion,
    /// A scan-time object needs interpreter-backed EVALUATION (a
    /// Method `_HID`/`_CID`/`_STA`, a Pkg `_CID`) — outside this
    /// slice's static-data scope (devices.rs), never a guess.
    DevMethodEval,
    /// A device ids list / per-HID BUS-ID counter set exceeds the
    /// modeled capacity (devices.rs) — explicit, never a truncation.
    DevIdsLimit,
}

pub type AcpiResult<T> = core::result::Result<T, AcpiErr>;

/// The 8-bit ACPI table checksum convention: sum of all bytes over the
/// table equals 0 (acpi_tb_verify_checksum: `ACPI_SUM8(table_length)`).
pub fn checksum_ok(table: &[u8]) -> bool {
    let mut sum: u8 = 0;
    for b in table {
        sum = sum.wrapping_add(*b);
    }
    sum == 0
}

/// Little-endian integer readers over byte slices (checked).
pub(crate) fn le16(b: &[u8], off: usize) -> AcpiResult<u16> {
    if off + 2 > b.len() {
        return Err(AcpiErr::AmlTruncated);
    }
    Ok(u16::from_le_bytes([b[off], b[off + 1]]))
}

pub(crate) fn le32(b: &[u8], off: usize) -> AcpiResult<u32> {
    if off + 4 > b.len() {
        return Err(AcpiErr::AmlTruncated);
    }
    Ok(u32::from_le_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
    ]))
}

pub(crate) fn le64(b: &[u8], off: usize) -> AcpiResult<u64> {
    if off + 8 > b.len() {
        return Err(AcpiErr::AmlTruncated);
    }
    let mut a = [0u8; 8];
    a.copy_from_slice(&b[off..off + 8]);
    Ok(u64::from_le_bytes(a))
}
