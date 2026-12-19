//! The OS-layer SCI interrupt install legs — `drivers/acpi/osl.c`
//! (`acpi_os_install_interrupt_handler` :563-597,
//! `acpi_os_remove_interrupt_handler` :599-608, `acpi_sci_irq` :72,
//! `acpi_irq` :550-560) pinned v7.3.9, plus `include/linux/acpi.h:
//! 369-372` (`INVALID_ACPI_IRQ`, `acpi_sci_irq_valid`).
//!
//! The `SciIrqOps` seam is the payload's IRQ layer
//! (`acpi_gsi_to_irq` + `request_threaded_irq` + `free_irq`).
//! RECORDED DEVIATION D-1 (design §7): the pinned
//! `request_threaded_irq(irq, NULL, acpi_irq, IRQF_SHARED |
//! IRQF_ONESHOT, "acpi", acpi_irq)` registers PRIMARY NULL + a
//! forced-THREAD; this no-kthreads era lands the handler as the
//! primary action (F.11c precedent) with the SAME flag set.

use crate::{AResult, AStatus};

/// `INVALID_ACPI_IRQ` (include/linux/acpi.h:369).
pub const INVALID_ACPI_IRQ: u32 = u32::MAX;

/// ≙ `acpi_sci_irq_valid()` (include/linux/acpi.h:370-372).
pub const fn acpi_sci_irq_valid(sci_irq: u32) -> bool {
    sci_irq != INVALID_ACPI_IRQ
}

/// The osl SCI state: `acpi_sci_irq` (:72, init INVALID),
/// `acpi_irq_handler` non-null (`Option`) and `acpi_irq_context`
/// (the gpe_xrupt list — presence-only model, `sci_context_set`).
#[derive(Clone, Copy)]
pub struct OslSciState {
    pub acpi_sci_irq: u32,
    pub handler_installed: bool,
    /// `acpi_irq_context` (the GPE xrupt list passed by
    /// acpi_ev_install_sci_handler) — installed together with the
    /// handler; modelled by the flag because the payload's action
    /// already binds the handler closure to the list.
    pub context_set: bool,
}

impl Default for OslSciState {
    fn default() -> Self {
        OslSciState {
            acpi_sci_irq: INVALID_ACPI_IRQ,
            handler_installed: false,
            context_set: false,
        }
    }
}

/// The payload's IRQ layer.
pub trait SciIrqOps {
    /// `acpi_gsi_to_irq(gsi, &irq)` (irq.c): `None` = < 0.
    fn acpi_gsi_to_irq(&mut self, gsi: u32) -> Option<u32>;
    /// `request_threaded_irq(...)` : `false` = nonzero return.
    fn request_sci_irq(&mut self, irq: u32) -> bool;
    /// `free_irq(acpi_sci_irq, acpi_irq)`.
    fn free_sci_irq(&mut self, irq: u32);
}

/// The AE_OK outcomes of `acpi_os_install_interrupt_handler`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InstallSciOutcome {
    /// Handler stored + `acpi_sci_irq = irq` (osl.c:593).
    Installed(u32),
    /// `acpi_gsi_to_irq` failed: C prints
    /// `pr_err("SCI (ACPI GSI %d) not registered\n", gsi)` and
    /// returns AE_OK WITHOUT a handler — the payload's gate then
    /// proves the LIVE fixture never takes this leg (sci==9 is
    /// registered by the mb42f-era IOAPIC mapping).
    GsiNotRegistered,
}

/// `acpi_os_install_interrupt_handler` (osl.c:563-597).
/// `fadt_sci_interrupt` is the LIVE `acpi_gbl_FADT.sci_interrupt`
/// the osl compares against; the pinned `evsci.c` call site passes
/// that same value as `gsi` (so the boot compare always passes),
/// but the leg is REAL here for any other caller.
pub fn install_interrupt_handler(
    gsi: u32,
    fadt_sci_interrupt: u32,
    state: &mut OslSciState,
    ops: &mut dyn SciIrqOps,
) -> AResult<InstallSciOutcome> {
    // (acpi_irq_stats_init(): debugfs counters — recorded honest
    // absence, no /proc/debugfs consumers in this era.)
    if gsi != fadt_sci_interrupt {
        return Err(AStatus::BadParameter); // "SCI ... different from the FADT"
    }
    if state.handler_installed {
        return Err(AStatus::Already); // AE_ALREADY_ACQUIRED
    }
    let irq = match ops.acpi_gsi_to_irq(gsi) {
        Some(irq) => irq,
        None => return Ok(InstallSciOutcome::GsiNotRegistered),
    };
    state.handler_installed = true;
    state.context_set = true;
    if !ops.request_sci_irq(irq) {
        // "SCI (IRQ%d) allocation failed" + handler rollback.
        state.handler_installed = false;
        state.context_set = false;
        return Err(AStatus::NotAcquired);
    }
    state.acpi_sci_irq = irq;
    Ok(InstallSciOutcome::Installed(irq))
}

/// `acpi_os_remove_interrupt_handler` (osl.c:599-608): the guard is
/// `gsi != acpi_gbl_FADT.sci_interrupt || !acpi_sci_irq_valid()`.
pub fn remove_interrupt_handler(
    gsi: u32,
    fadt_sci_interrupt: u32,
    state: &mut OslSciState,
    ops: &mut dyn SciIrqOps,
) -> AResult<()> {
    if gsi != fadt_sci_interrupt || !acpi_sci_irq_valid(state.acpi_sci_irq) {
        return Err(AStatus::BadParameter);
    }
    let irq = state.acpi_sci_irq;
    ops.free_sci_irq(irq);
    state.handler_installed = false;
    state.context_set = false;
    state.acpi_sci_irq = INVALID_ACPI_IRQ;
    Ok(())
}
