//! Ferrinux ACPI event/hardware subsystem core — the pinned-v7.3.9
//! counterparts of `drivers/acpi/acpica/{evxfevnt,hwacpi,hwxface,
//! hwregs,hwgpe,evevent,evgpe,evgpeblk,evgpeinit,evsci}.c` plus the
//! `drivers/acpi/osl.c` SCI-install legs (`acpi_os_install/remove_
//! interrupt_handler`, `acpi_irq`, `acpi_sci_irq`).
//!
//! Design: `docs/design/f13-acpi-sci-pm1-gpe.md`. All state models
//! are `no_std`, allocation-free (fixed-capacity arrays sized above
//! the LIVE q35 fixture needs) and driven through the [`hw::AcpiIo`]
//! device seam so host tests pin the exact I/O ledgers; the payload
//! supplies the real port operations and the live IRQ layer.
//!
//! Explicit OUT-OF-MODEL seams (fail-loud, never silent):
//! - GPE dispatch types WITHOUT a model target (HANDLER/RAW/NOTIFY/
//!   NONE) — DISPATCH_METHOD EXEC is REAL (F.13d: the payload runs
//!   the `_Lxx`/`_Exx` bodies through `acpi-parse::exec` over the
//!   live namespace; structurally unreachable on this family: only
//!   METHOD events are auto-enabled).
//! - PM1b / GPE1 hardware (fixture-absent: legs compile, never taken).
//! - `acpi_hw_reduce`/mode LEGACY transitions (boot goes TO ACPI only).

#![no_std]
#![warn(clippy::all)]

pub mod bitregs;
pub mod evevent;
pub mod evgpe;
pub mod evgpeinit;
pub mod evsci;
pub mod hw;
pub mod hwxface;
pub mod osl;
pub mod tbtables;
pub mod tbregistry;

/// `ACPI_INTERRUPT_NOT_HANDLED` / `ACPI_INTERRUPT_HANDLED`
/// (include/acpi/acenv.h: 0/1).
pub const ACPI_INTERRUPT_NOT_HANDLED: u32 = 0;
pub const ACPI_INTERRUPT_HANDLED: u32 = 1;

/// ACPICA status codes this crate surfaces at its seams (subset of
/// `ACPI_STATUS`; each site documents the pinned origin).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AStatus {
    Ok,
    Support,
    NoHwResponse,
    Already,
    NotAcquired,
    BadParameter,
    NoMemory,
    NotExist,
    Limit,
    /// `AE_AML_OPERAND_TYPE` (hwxface.rs; a non-Integer package
    /// element / non-Package `\_Sx_` object — a graceful C failure,
    /// the state simply is not supported).
    OperandType,
    /// "While decoding _Lxx/_Exx methods"-class walk failure (an
    /// unmodelled namespace shape — the payload fail-louds).
    OutOfModel,
    /// `AE_BAD_CHECKSUM` (utcksum.c:66 `acpi_ut_verify_checksum`):
    /// 8-bit table sum non-zero (F.15a root-table verify; the
    /// per-table leg with validation enabled).
    BadChecksum,
    /// `AE_INVALID_TABLE_LENGTH` (tbutils.c:290): RSDT/XSDT length
    /// below header + one entry.
    InvalidTableLength,
    /// `AE_BAD_SIGNATURE` (tbdata.c:524): the acquired table's
    /// signature does not match the expected one.
    BadSignature,
    /// `AE_CTRL_TERMINATE` (tbdata.c:447): the table is already
    /// registered (verified, not loaded) — the reinstall leg.
    CtrlTerminate,
    /// `AE_TYPE` (tbxfload.c:443): `acpi_unload_table(1)` — the
    /// DSDT owner cannot be unloaded.
    Type,
}

impl AStatus {
    pub fn is_ok(self) -> bool {
        matches!(self, AStatus::Ok)
    }
}

pub type AResult<T = ()> = Result<T, AStatus>;
