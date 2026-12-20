//! The SCI interrupt handler core — `drivers/acpi/acpica/evsci.c`
//! (`acpi_ev_sci_dispatch`, `acpi_ev_sci_xrupt_handler`,
//! `acpi_ev_install_sci_handler`, `acpi_ev_remove_all_sci_handlers`)
//! pinned v7.3.9.

use crate::evevent::{self, FixedEventCounters};
use crate::evgpe::{self, GpeState};
use crate::hw::{AcpiIo, Pm1Gas};
use crate::osl::{self, OslSciState, SciIrqOps};
use crate::AResult;
use acpi_parse::fixed_events::FixedEventTable;

/// `acpi_sci_count` (evsci.c, global): the SCI entry counter.
/// `acpi_gbl_sci_handler_list` (host-installed SCI handlers —
/// `acpi_install_sci_handler`, evxface.c): no boot installer in
/// this tree (the EC/processor consumers are outside this era), so
/// the list is modelled by its count; the dispatch leg walks it.
#[derive(Default)]
pub struct SciCore {
    pub sci_count: u32,
    pub host_sci_handlers: usize,
}

/// `acpi_ev_sci_dispatch` (evsci.c:31-64): invoke every
/// host-installed SCI handler. Empty list ⇒ NOT_HANDLED without
/// touching anything (the LIVE boot state).
pub fn sci_dispatch(core: &SciCore, mut invoke: impl FnMut(usize) -> u32) -> u32 {
    let mut int_status = crate::ACPI_INTERRUPT_NOT_HANDLED;
    if core.host_sci_handlers == 0 {
        return int_status;
    }
    for i in 0..core.host_sci_handlers {
        int_status |= invoke(i);
    }
    int_status
}

/// `acpi_ev_sci_xrupt_handler` (evsci.c:76-105): fixed-event
/// detect, GPE detect, host SCI dispatch, `acpi_sci_count++`. The
/// GPE leg runs the REAL F.13d dispatch (`evgpe::GpeExec`); the
/// fixed-event handler sink stays a D-2 seam (the handler bodies —
/// `acpi_rtc_event_interrupt`/`acpi_button_event` — are the
/// button/RTC-runtime era). Both legs are boot-provably unreachable
/// because status ∧ enable is provably 0.
#[allow(clippy::too_many_arguments)] // the pinned handler context (evevent+evgpe+osl state) as ONE call
pub fn sci_xrupt_handler(
    io: &mut dyn AcpiIo,
    pm1: &Pm1Gas,
    fixed_table: &FixedEventTable,
    fixed_counters: &mut FixedEventCounters,
    gpe_state: &mut GpeState,
    core: &mut SciCore,
    mut fixed_dispatch: impl FnMut(u32) -> u32,
    gpe_exec: &mut dyn evgpe::GpeExec,
) -> u32 {
    let mut interrupt_handled = crate::ACPI_INTERRUPT_NOT_HANDLED;
    interrupt_handled |=
        evevent::fixed_event_detect(io, pm1, fixed_table, fixed_counters, |ev, _info| {
            fixed_dispatch(ev)
        });
    interrupt_handled |= evgpe::gpe_detect(io, gpe_state, gpe_exec);
    interrupt_handled |= sci_dispatch(core, |_| crate::ACPI_INTERRUPT_NOT_HANDLED);
    core.sci_count += 1;
    interrupt_handled
}

/// `acpi_ev_install_sci_handler` (evsci.c:150-166): the single
/// `acpi_os_install_interrupt_handler(FADT.sci_interrupt,
/// acpi_ev_sci_xrupt_handler, gpe_xrupt_list_head)` leg.
pub fn install_sci_handler(
    fadt_sci_interrupt: u32,
    state: &mut OslSciState,
    ops: &mut dyn SciIrqOps,
) -> AResult<osl::InstallSciOutcome> {
    // C passes FADT.sci_interrupt as BOTH the gsi argument and the
    // FADT compare — the leg is tautologically satisfied here.
    osl::install_interrupt_handler(fadt_sci_interrupt, fadt_sci_interrupt, state, ops)
}

/// `acpi_ev_remove_all_sci_handlers` (evsci.c:182-215): the
/// osl-remove leg then the (empty at boot) host-list free.
pub fn remove_all_sci_handlers(
    fadt_sci_interrupt: u32,
    state: &mut OslSciState,
    ops: &mut dyn SciIrqOps,
    core: &mut SciCore,
) -> AResult<()> {
    let status = osl::remove_interrupt_handler(fadt_sci_interrupt, fadt_sci_interrupt, state, ops);
    core.host_sci_handlers = 0;
    status
}
