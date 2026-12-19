//! Fixed-event handling — `drivers/acpi/acpica/evevent.c`
//! (`acpi_ev_initialize_events`, `acpi_ev_fixed_event_initialize`,
//! `acpi_ev_fixed_event_detect`, `acpi_ev_fixed_event_dispatch`)
//! plus the `evxface.c` install/remove legs the button driver
//! reaches, pinned v7.3.9.
//!
//! The handler-slot table lives in `acpi_parse::fixed_events` (the
//! F.10b placement — the payload gates and the button crate consume
//! it); this module owns the HARDWARE legs: the boot disable-all
//! sweep, the detect/dispatch legs and the install-path enable.

use crate::bitregs::{self, FixedEventInfo, ACPI_NUM_FIXED_EVENTS, FIXED_EVENTS};
use crate::hw::{self, AcpiIo, Pm1Gas};
use crate::{AResult, AStatus};
use acpi_parse::fixed_events::FixedEventTable;

/// ≙ `acpi_gbl_fixed_event_count[]` — the per-event signal counter
/// `acpi_ev_fixed_event_detect` bumps before dispatching.
#[derive(Default)]
pub struct FixedEventCounters {
    pub counts: [u32; ACPI_NUM_FIXED_EVENTS],
}

/// `acpi_ev_fixed_event_initialize` (evevent.c:126-152): zero the
/// handler slots (the caller's `FixedEventTable` must start NEW —
/// the C loop writes NULL into `handler`/`specific`, which the
/// fresh `FixedEventTable::NEW` state already is) and disable every
/// fixed event: one `acpi_write_bit_register(enable_bitreg, 0)` per
/// event = five PM1-ENABLE read-modify-write pairs on the live
/// fixture (PM1b addr 0 skipped inside `write_multiple`).
pub fn fixed_event_initialize(io: &mut dyn AcpiIo, pm1: &Pm1Gas) -> AResult<()> {
    for (i, info) in FIXED_EVENTS.iter().enumerate() {
        // C's `enable_register_id != 0xFF` guard is always true here
        // (utglobal.c gives every event a real enable bitreg).
        let _ = i;
        hw::write_bit_register(io, pm1, info.enable_bitreg, 0)?;
    }
    Ok(())
}

/// `acpi_ev_initialize_events` (evevent.c:34-66): fixed-event init
/// then GPE init. The GPE half runs in the caller's sequence
/// (evgpeinit::create_fadt_gpe_blocks) between the two calls here —
/// the split exists so the payload interleaves the namespace walk
/// exactly where `acpi_ev_gpe_initialize` sits.
pub fn initialize_events(io: &mut dyn AcpiIo, pm1: &Pm1Gas) -> AResult<()> {
    fixed_event_initialize(io, pm1)
}

/// `acpi_gbl_use_global_lock` (acpixf.h:220 `ACPI_INIT_GLOBAL(u8,
/// …, TRUE)`) — no writer anywhere in the pinned tree → TRUE.
pub const ACPI_GBL_USE_GLOBAL_LOCK: bool = true;
/// Slot `handler_id` for `acpi_ev_global_lock_handler` (the button
/// era uses 1 = `acpi_button_event`).
pub const GLOBAL_LOCK_HANDLER_ID: u8 = 2;

/// ≙ `acpi_gbl_global_lock_present` (+ the pending-lock state) as
/// left by `acpi_ev_init_global_lock_handler`.
#[derive(Default)]
pub struct GlobalLock {
    pub initialized: bool,
    pub present: bool,
}

/// `acpi_ev_init_global_lock_handler` (evglock.c:33-80): with
/// `acpi_gbl_use_global_lock` TRUE (the pinned default), the REAL
/// `acpi_install_fixed_event_handler(ACPI_EVENT_GLOBAL, …)` leg —
/// a W1C write of PM1 STATUS bit5 + the PM1 ENABLE GLOBAL_LOCK
/// (0x0020) enable with read-back. `AE_NO_HARDWARE_RESPONSE` maps
/// to "not present" (AE_OK, the "No response from Global Lock
/// hardware" ERROR — absent in the golden, i.e. the LIVE fixture's
/// bit DOES stick). Then the pending-lock create (state-only).
pub fn init_global_lock_handler(
    io: &mut dyn AcpiIo,
    pm1: &Pm1Gas,
    table: &mut FixedEventTable,
    gl: &mut GlobalLock,
) -> AResult<()> {
    if !ACPI_GBL_USE_GLOBAL_LOCK {
        return Ok(()); // pinned-off leg (never taken here)
    }
    gl.present = false;
    match install_fixed_event_handler(
        io,
        pm1,
        table,
        crate::bitregs::ACPI_EVENT_GLOBAL,
        GLOBAL_LOCK_HANDLER_ID,
    ) {
        Ok(()) => gl.present = true,
        // C maps ONLY AE_NO_HARDWARE_RESPONSE to "absent lock"; any
        // other status propagates (unreachable here — the event id
        // is compile-constant, the slot zeroed by fixed-init).
        Err(crate::AStatus::NoHwResponse) => {}
        Err(e) => return Err(e),
    }
    gl.initialized = true; // create_lock legs: state-only
    Ok(())
}

/// `acpi_ev_install_xrupt_handlers` (evevent.c:80-118) completes in
/// the caller: `acpi_ev_install_sci_handler` (evsci.rs) then the
/// global-lock init, then `acpi_gbl_events_initialized = TRUE`.
#[derive(Default)]
pub struct XruptHandlers {
    pub global_lock: GlobalLock,
    /// `acpi_gbl_events_initialized`.
    pub events_initialized: bool,
}

/// `acpi_ev_fixed_event_detect` (evevent.c:166-220) +
/// `acpi_ev_fixed_event_dispatch` (:236-267).
///
/// `dispatch` is the seam for the installed-handler invoke (D-2):
/// the crate has no function pointers, so the payload passes a sink
/// that routes by the slot `handler_id` (button era:
/// `acpi_button_notify_fixed`'s wake-key leg). With NO handler
/// installed C clears the status bit, then DISABLES the event and
/// prints "No installed handler for fixed event - %s (%u),
/// disabling" — modelled here (the write legs run; the sink is not
/// invoked).
pub fn fixed_event_detect(
    io: &mut dyn AcpiIo,
    pm1: &Pm1Gas,
    handlers: &FixedEventTable,
    counters: &mut FixedEventCounters,
    mut dispatch: impl FnMut(u32, &FixedEventInfo) -> u32,
) -> u32 {
    let mut int_status = crate::ACPI_INTERRUPT_NOT_HANDLED;
    // "Ignore errors here" — the pair read (evevent.c:181-188).
    let fixed_status = hw::register_read(io, pm1, bitregs::REG_PM1_STATUS);
    let fixed_enable = hw::register_read(io, pm1, bitregs::REG_PM1_ENABLE);

    for (i, info) in FIXED_EVENTS.iter().enumerate() {
        if (fixed_status & info.status_bit_mask as u64) != 0
            && (fixed_enable & info.enable_bit_mask as u64) != 0
        {
            counters.counts[i] += 1;
            // acpi_ev_fixed_event_dispatch: clear the status bit.
            let _ = hw::write_bit_register(io, pm1, info.status_bitreg, 1);
            if !handlers.slots[i].installed {
                // No handler: disable the event (C's ACPI_ERROR
                // leg — the payload's dispatch sink never sees
                // it; a golden boot never reaches this branch).
                let _ = hw::write_bit_register(io, pm1, info.enable_bitreg, 0);
                continue;
            }
            int_status |= dispatch(i as u32, info);
        }
    }
    int_status
}

/// `acpi_clear_event` (evxfevnt.c:265-293): W1C of the event's
/// STATUS bit (`ACPI_CLEAR_STATUS` = 1, actypes.h:893).
pub fn clear_event(io: &mut dyn AcpiIo, pm1: &Pm1Gas, event: u32) -> AResult<()> {
    let info = FIXED_EVENTS
        .get(event as usize)
        .ok_or(AStatus::BadParameter)?;
    hw::write_bit_register(io, pm1, info.status_bitreg, bitregs_acpi_clear_status())
}

const fn bitregs_acpi_clear_status() -> u32 {
    crate::bitregs::ACPI_CLEAR_STATUS
}

/// `acpi_enable_event` (evxfevnt.c:142-199): write the ENABLE bit
/// (`ACPI_ENABLE_EVENT` = 1), read it back, `value != 1` ⇒
/// AE_NO_HARDWARE_RESPONSE ("Could not enable %s event").
pub fn enable_event(io: &mut dyn AcpiIo, pm1: &Pm1Gas, event: u32) -> AResult<()> {
    let info = FIXED_EVENTS
        .get(event as usize)
        .ok_or(AStatus::BadParameter)?;
    hw::write_bit_register(io, pm1, info.enable_bitreg, 1)?;
    if hw::read_bit_register(io, pm1, info.enable_bitreg)? != 1 {
        return Err(AStatus::NoHwResponse);
    }
    Ok(())
}

/// `acpi_disable_event` (evxfevnt.c:222-258): write 0, read back,
/// `value != 0` ⇒ AE_NO_HARDWARE_RESPONSE ("Could not disable %s
/// event").
pub fn disable_event(io: &mut dyn AcpiIo, pm1: &Pm1Gas, event: u32) -> AResult<()> {
    let info = FIXED_EVENTS
        .get(event as usize)
        .ok_or(AStatus::BadParameter)?;
    hw::write_bit_register(io, pm1, info.enable_bitreg, 0)?;
    if hw::read_bit_register(io, pm1, info.enable_bitreg)? != 0 {
        return Err(AStatus::NoHwResponse);
    }
    Ok(())
}

/// `acpi_install_fixed_event_handler` (evxface.c:584-638, the leg
/// the button driver reaches via button.c:610-618): bounds-check
/// (`event > ACPI_EVENT_MAX` ⇒ AE_BAD_PARAMETER), reject a slot
/// re-install (AE_ALREADY_EXISTS), store the slot BEFORE enabling,
/// then `acpi_clear_event` + `acpi_enable_event`. On enable failure
/// (AE_NO_HARDWARE_RESPONSE) the WARNING leg + slot rollback, and
/// the status propagates — this is the REAL PM1e enable path
/// (F.13a, replaces the F.10b slot-only model).
pub fn install_fixed_event_handler(
    io: &mut dyn AcpiIo,
    pm1: &Pm1Gas,
    table: &mut FixedEventTable,
    event: u32,
    handler_id: u8,
) -> AResult<()> {
    if FIXED_EVENTS.get(event as usize).is_none() {
        return Err(AStatus::BadParameter);
    }
    let idx = event as usize;
    if table.slots[idx].installed {
        return Err(AStatus::Already); // AE_ALREADY_EXISTS
    }
    table.slots[idx] = acpi_parse::fixed_events::FixedEventSlot {
        installed: true,
        handler_id,
        enabled: false, // set only after acpi_enable_event succeeds
    };
    let status = (|| -> AResult<()> {
        clear_event(io, pm1, event)?;
        enable_event(io, pm1, event)
    })();
    if let Err(status) = status {
        // "Could not enable fixed event - %s (%u)" WARNING + the
        // handler removal.
        table.slots[idx] = acpi_parse::fixed_events::NO_SLOT;
        return Err(status);
    }
    table.slots[idx].enabled = true;
    Ok(())
}

/// `acpi_remove_fixed_event_handler` (evxface.c) as the button
/// remove legs reach: free the slot then disable the event
/// (`ACPI_DISABLE_EVENT` write). Boot never unbinds — the leg
/// exists for state completeness and host cells.
pub fn remove_fixed_event_handler(
    io: &mut dyn AcpiIo,
    pm1: &Pm1Gas,
    table: &mut FixedEventTable,
    event: u32,
) -> AResult<()> {
    if FIXED_EVENTS.get(event as usize).is_none() {
        return Err(AStatus::BadParameter);
    }
    let idx = event as usize;
    if !table.slots[idx].installed {
        return Err(AStatus::NotExist); // AE_BAD_PARAMETER in C? no: AE_NOT_EXIST class
    }
    table.slots[idx] = acpi_parse::fixed_events::NO_SLOT;
    let _ = disable_event(io, pm1, event);
    Ok(())
}
