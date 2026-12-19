//! The ACPICA fixed-event handler table —
//! `drivers/acpi/acpica/evxface.c::acpi_install_fixed_event_handler`
//! + `evgpeblk.c`'s enable leg (F.10b).
//!
//! Pinned producer/consumer chain:
//! - `acpi_button_add_event_handler` (button.c:619-630) routes the
//!   fixed-hardware button objects to
//!   `acpi_button_add_fixed_event_handler` (:610-618) →
//!   `acpi_install_fixed_event_handler(ACPI_EVENT_POWER_BUTTON |
//!   _SLEEP_BUTTON, acpi_button_event, button)`.
//! - ACPICA (evxface.c `acpi_install_fixed_event_handler`):
//!   bounds-check the event, reject a re-install of the same event
//!   (`AE_ALREADY_EXISTS` when the slot is occupied), store
//!   `acpi_gbl_fixed_event_handlers[event].handler/specific`, then
//!   `acpi_enable_event(event)` (evgpe/hwregs: OR the event's bit
//!   into the PM1 event-enable register). Failure ⇒ the button
//!   probe returns -ENODEV (dd.c would print the probe-failure
//!   line — the goldens have none ⇒ the install must succeed).
//! - The PM1 event-enable REGISTER WRITE is the F.10 events/SCI
//!   runtime obligation (inventory 08): this model records the
//!   handler slots, the enabled-event mask and the per-event
//!   handler identity; the PM1e I/O access lands with the SCI
//!   dispatch era that consumes it.

/// `enum acpi_fixed_event_type` (include/acpi/actypes.h:721-728,
/// verified against the pinned tree): `ACPI_EVENT_PMTIMER = 0,
/// ACPI_EVENT_GLOBAL = 1, ACPI_EVENT_POWER_BUTTON = 2,
/// ACPI_EVENT_SLEEP_BUTTON = 3, ACPI_EVENT_RTC = 4,
/// ACPI_EVENT_MAX = ACPI_EVENT_RTC, ACPI_NUM_FIXED_EVENTS =
/// ACPI_EVENT_MAX + 1 = 5`. (The F.10b note here previously claimed
/// a Power/Sleep/… ordering — a latent mispin, corrected with
/// F.13a: the button slots bind to indices 2/3 and their enable
/// bits (0x0100/0x0200, utglobal.c:168-191) bind to the real PM1e
/// positions once the enable routes through `acpi-acpica`'s
/// `write_bit_register`. `bitregs.rs` carries the same constants in
/// the ACPICA crate.)
pub const ACPI_EVENT_POWER_BUTTON: u32 = 2;
pub const ACPI_EVENT_SLEEP_BUTTON: u32 = 3;
pub const ACPI_NUM_FIXED_EVENTS: usize = 5;

/// One `struct acpi_fixed_event_handler` slot: the handler identity
/// (the button era has exactly one handler fn —
/// `acpi_button_event` — tagged by the button id) and the enabled
/// state (`acpi_enable_event`/`acpi_disable_event`).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FixedEventSlot {
    pub installed: bool,
    /// The consumer id (button era: 1 = acpi_button_event), 0 =
    /// none — enough to model `AE_ALREADY_EXISTS` and the remove
    /// leg without function pointers.
    pub handler_id: u8,
    pub enabled: bool,
}

pub const NO_SLOT: FixedEventSlot = FixedEventSlot {
    installed: false,
    handler_id: 0,
    enabled: false,
};

/// ≙ `acpi_gbl_fixed_event_handlers[]` + the enable bookkeeping.
#[derive(Clone, Copy)]
pub struct FixedEventTable {
    pub slots: [FixedEventSlot; ACPI_NUM_FIXED_EVENTS],
}

impl FixedEventTable {
    pub const NEW: FixedEventTable = FixedEventTable {
        slots: [NO_SLOT; ACPI_NUM_FIXED_EVENTS],
    };

    /// ≙ `acpi_install_fixed_event_handler` (evxface.c): the event
    /// must be in range and free (`AE_BAD_PARAMETER` /
    /// `AE_ALREADY_EXISTS`), the slot stores the handler, and the
    /// success path enables the event.
    pub fn install(&mut self, event: u32, handler_id: u8) -> Result<(), FixedEventError> {
        let idx = match usize::try_from(event) {
            Ok(i) if i < ACPI_NUM_FIXED_EVENTS => i,
            _ => return Err(FixedEventError::BadParameter),
        };
        if self.slots[idx].installed {
            return Err(FixedEventError::AlreadyExists);
        }
        self.slots[idx] = FixedEventSlot {
            installed: true,
            handler_id,
            enabled: true, // the install path's acpi_enable_event
        };
        Ok(())
    }

    /// ≙ `acpi_remove_fixed_event_handler` (button.c's remove legs
    /// → evxface.c): disables the event and frees the slot.
    pub fn remove(&mut self, event: u32) -> Result<(), FixedEventError> {
        let idx = match usize::try_from(event) {
            Ok(i) if i < ACPI_NUM_FIXED_EVENTS => i,
            _ => return Err(FixedEventError::BadParameter),
        };
        if !self.slots[idx].installed {
            return Err(FixedEventError::NotInstalled);
        }
        self.slots[idx] = NO_SLOT;
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FixedEventError {
    BadParameter,
    AlreadyExists,
    NotInstalled,
}
