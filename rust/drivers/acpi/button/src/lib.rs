//! Ferrinux ACPI button driver — the `drivers/acpi/button.c`
//! probe slice the F.10b golden pair consumes, pinned v7.3.9.
//!
//! Pinned producer chain (`acpi_button_probe`, button.c:672-768):
//! - `acpi_match_acpi_device(button_device_ids, device)` +
//!   `strcmp(acpi_device_hid(device), id->id)` (:683-685) — for the
//!   single-id device objects the table walk reduces to the exact
//!   hid lookup (the `__acpi_match_device` semantics modeled in
//!   `drivers/base` platform_match share this shape).
//! - the type switch (:704-732): LID ⇒ the proc-fs/lid_init_state
//!   machinery (NOT modeled — explicit `ButtonErr::LidNotModeled`,
//!   never a fake success); POWER ⇒ name `"Power Button"`
//!   (`ACPI_BUTTON_DEVICE_NAME_POWER` :32) + capabilities
//!   `EV_KEY/KEY_POWER`, `EV_KEY/KEY_WAKEUP` (:720-721); SLEEP ⇒
//!   `"Sleep Button"` (:36) + `EV_KEY/KEY_SLEEP` (:727).
//! - `devm_input_allocate_device` (:700) — the input core leg
//!   (crated `input` device); parent = the platform device.
//! - `snprintf(button->phys, "%s/button/input0", acpi_device_hid)`
//!   (:741-742) then `input->phys` (:743-744: the phys string),
//!   `input->id.bustype = BUS_HOST` and `input->id.product =
//!   button_type` (:745-746).
//! - `input_register_device` (:749) — the L300 `input: ` print
//!   event lives in the `input` crate.
//! - `devm_acpi_button_init_wakeup(dev)` (:753 → :573-577):
//!   `device_init_wakeup(dev, true)` — pure `dev->power` state with
//!   no consumer in this window (recorded absent, matching the
//!   base crate's PM-leg policy).
//! - `devm_acpi_button_add_event_handler` (:757 → :619-657): the
//!   fixed objects take `acpi_button_add_fixed_event_handler`
//!   (ACPI_EVENT_POWER_BUTTON/_SLEEP_BUTTON → the ACPICA table in
//!   `acpi_parse::fixed_events`; the PM1 enable register write is
//!   the F.10 events/SCI obligation); a control-method (DEVICE)
//!   button needs `acpi_install_notify_handler` + `_PRW` GPE state
//!   — `ButtonErr::NotifyNotModeled` (payload sentinel; the
//!   fixtures carry no control-method button, see
//!   docs/design/f10b-button-input.md §3.6).
//! - `pr_info("%s [%s]\n", input->name, acpi_device_bid(device))`
//!   (:766) — the L301 event (`"ACPI: button: "` pr_fmt applied by
//!   the renderer).
//!
//! `acpi_button_init` (device_initcall :811-836) is the payload's
//! `platform_driver_register` call (the DriverType literal + probe
//! trampoline live there — orchestration); `acpi_disabled` is
//! payload-gated. The remove/init/lid sysfs legs are recorded
//! absent.
//!
//! no_std; fixed capacity; no unsafe; no allocation.

#![deny(warnings)]
#![no_std]

use acpi_parse::devices::{BUS_TYPE_POWER_BUTTON, BUS_TYPE_SLEEP_BUTTON};
use acpi_parse::fixed_events::{
    FixedEventError, FixedEventTable, ACPI_EVENT_POWER_BUTTON, ACPI_EVENT_SLEEP_BUTTON,
};
use base::model::{DeviceModel, Did};
use input::{
    devm_input_allocate_device, input_register_device, input_report_key, input_set_capability,
    input_set_name, input_set_phys, input_sync, InputCore, InputErr, BUS_HOST, EV_KEY, KEY_POWER,
    KEY_SLEEP, KEY_WAKEUP,
};

/// `ACPI_BUTTON_TYPE_*` (button.c:27-42).
pub const ACPI_BUTTON_TYPE_UNKNOWN: u8 = 0x00;
pub const ACPI_BUTTON_TYPE_POWER: u8 = 0x01;
pub const ACPI_BUTTON_TYPE_SLEEP: u8 = 0x03;
pub const ACPI_BUTTON_TYPE_LID: u8 = 0x05;

/// `ACPI_BUTTON_DEVICE_NAME_*` (button.c:32-41).
pub const NAME_POWER: &[u8] = b"Power Button";
pub const NAME_SLEEP: &[u8] = b"Sleep Button";
pub const NAME_LID: &[u8] = b"Lid Switch";

/// ≙ `static const struct acpi_device_id button_device_ids[]`
/// (button.c:62-68) in TABLE ORDER (the id leg only; the
/// `.driver_data` button types are this crate's, paired by
/// position). The control-method HIDs come from
/// include/acpi/acpi_drivers.h (`ACPI_BUTTON_HID_LID/_SLEEP/
/// _POWER` = "PNP0C0D"/"PNP0C0E"/"PNP0C0C"), the fixed ones from
/// :24-25.
pub static BUTTON_DEVICE_IDS: [(&[u8], u8); 5] = [
    (b"PNP0C0D", ACPI_BUTTON_TYPE_LID),
    (b"PNP0C0E", ACPI_BUTTON_TYPE_SLEEP),
    (b"LNXSLPBN", ACPI_BUTTON_TYPE_SLEEP),
    (b"PNP0C0C", ACPI_BUTTON_TYPE_POWER),
    (b"LNXPWRBN", ACPI_BUTTON_TYPE_POWER),
];

/// The same table as the `driver.acpi_match_table` id list for the
/// payload's `DriverType` literal.
pub static BUTTON_ACPI_IDS: [&[u8]; 5] =
    [b"PNP0C0D", b"PNP0C0E", b"LNXSLPBN", b"PNP0C0C", b"LNXPWRBN"];

/// ≙ `driver.name` (button.c:189 `.name = "acpi-button"`).
pub const DRIVER_NAME: &[u8] = b"acpi-button";

/// The `struct acpi_device` fields the probe reads (looked up by
/// the payload from its scan `DeviceSet`).
pub struct ButtonAdev<'a> {
    /// `device->device_type` (`acpi_parse::devices::BUS_TYPE_*`).
    pub device_type: u8,
    /// `acpi_device_bid(device)` (pnp.bus_id — "PWRF"/"SLPF" for
    /// the fixed objects).
    pub bus_id: &'a [u8],
    /// `acpi_device_hid(device)`.
    pub hid: &'a [u8],
}

/// One `struct acpi_button` (button.c:195-206; the
/// `gpe_enabled`/wakeup legs belong to the unmodeled control-
/// method paths).
#[derive(Clone, Copy)]
pub struct ButtonRec {
    pub used: bool,
    pub btype: u8,
    pub class: &'static [u8],
    /// the `input` crate slot (`button->input`).
    pub input_idx: usize,
    /// `button->phys` (the snprintf target).
    pub phys: [u8; 48],
    pub phys_len: usize,
    /// the bound platform device.
    pub pdev: Did,
    /// `button->pushed` (button.c:203 — the netlink event
    /// sequence counter).
    pub pushed: u64,
    /// `button->suspended` (button.c:204).
    pub suspended: bool,
}

const NO_BUTTON: ButtonRec = ButtonRec {
    used: false,
    btype: ACPI_BUTTON_TYPE_UNKNOWN,
    class: b"",
    input_idx: 0,
    phys: [0; 48],
    phys_len: 0,
    pdev: base::model::NONE,
    pushed: 0,
    suspended: false,
};

/// The console-visible event: button.c:766
/// `pr_info("%s [%s]\n", input->name, acpi_device_bid(device))`.
#[derive(Clone, Copy)]
pub enum ButtonEvent {
    Probed {
        input_name: [u8; 32],
        name_len: usize,
        bid: [u8; 16],
        bid_len: usize,
    },
}

/// One deferred `acpi_button_notify` (button.c:509-512
/// `acpi_button_notify_run` via `acpi_os_execute`).
#[derive(Clone, Copy)]
pub struct PendingNotify {
    pub rec_idx: usize,
    /// `ACPI_BUTTON_NOTIFY_STATUS` / `_WAKE`.
    pub event: u32,
}

/// `ACPI_BUTTON_NOTIFY_STATUS` (include/acpi/acpi_bus.h).
pub const ACPI_BUTTON_NOTIFY_STATUS: u32 = 1;
/// `ACPI_BUTTON_NOTIFY_WAKE`.
pub const ACPI_BUTTON_NOTIFY_WAKE: u32 = 2;

/// The file-scope `static LIST_HEAD(buttons)` era-slice + the
/// print-event queue (the vgaarb render pattern).
pub struct ButtonCore {
    pub recs: [ButtonRec; 4],
    pub n: usize,
    pub events: [ButtonEvent; 4],
    pub nevts: usize,
    /// Deferred notify queue (the `acpi_os_execute`
    /// OSL_NOTIFY_HANDLER legs, button.c:511-515).
    pub pending: [Option<PendingNotify>; 4],
    pub npending: usize,
    /// `acpi_pm_wakeup_event` count (button.c:491).
    pub wakeups: u64,
}

impl Default for ButtonCore {
    fn default() -> Self {
        Self::new()
    }
}

impl ButtonCore {
    pub const fn new() -> Self {
        ButtonCore {
            recs: [NO_BUTTON; 4],
            n: 0,
            events: [ButtonEvent::Probed {
                input_name: [0; 32],
                name_len: 0,
                bid: [0; 16],
                bid_len: 0,
            }; 4],
            nevts: 0,
            pending: [None; 4],
            npending: 0,
            wakeups: 0,
        }
    }

    pub fn drain_events(&mut self) {
        self.nevts = 0;
    }
}

/// `acpi_button_event` (button.c:511-515): queue the
/// deferred notify and return `ACPI_INTERRUPT_HANDLED`.
/// The boot fixture never dispatches (STS 0); this is
/// host-cell verified.
pub fn acpi_button_event(core: &mut ButtonCore, rec_idx: usize) -> u32 {
    if rec_idx < core.n && core.recs[rec_idx].used && core.npending < core.pending.len() {
        core.pending[core.npending] = Some(PendingNotify {
            rec_idx,
            event: ACPI_BUTTON_NOTIFY_STATUS,
        });
        core.npending += 1;
    }
    1 // ACPI_INTERRUPT_HANDLED
}

/// Drain the deferred notifies (the OSL_NOTIFY_HANDLER
/// execution): `acpi_button_notify_run` →
/// `acpi_button_notify(NULL, ACPI_BUTTON_NOTIFY_STATUS,
/// data)` (button.c:509-512).
pub fn drain_notifies(core: &mut ButtonCore, input: &mut InputCore) {
    while core.npending > 0 {
        let p = core.pending[0].take().unwrap();
        core.pending.copy_within(1..core.npending, 0);
        core.pending[core.npending - 1] = None;
        core.npending -= 1;
        acpi_button_notify(core, input, p.rec_idx, p.event);
    }
}

/// `acpi_button_notify` (button.c:473-507), power/sleep
/// buttons: wakeup event, suspended/WAKE gate, then the
/// key press/release + sync pair (KEY_SLEEP when the
/// device's keybit carries it, else KEY_POWER) and the
/// netlink event counter (`++button->pushed`).
/// LID buttons take the lid legs (unmodeled — the
/// caller never routes them here this era).
pub fn acpi_button_notify(
    core: &mut ButtonCore,
    input: &mut InputCore,
    rec_idx: usize,
    event: u32,
) {
    if event != ACPI_BUTTON_NOTIFY_STATUS && event != ACPI_BUTTON_NOTIFY_WAKE {
        return; // Unsupported event (debug leg, silent).
    }
    if rec_idx >= core.n || !core.recs[rec_idx].used {
        return;
    }
    core.wakeups += 1; // acpi_pm_wakeup_event
    if core.recs[rec_idx].suspended || event == ACPI_BUTTON_NOTIFY_WAKE {
        return;
    }
    let idx = core.recs[rec_idx].input_idx;
    let has_sleep = input.devs.get(idx).is_some_and(|d| {
        d.used && (d.keybit[(KEY_SLEEP / 64) as usize] & (1u64 << (KEY_SLEEP % 64))) != 0
    });
    let keycode = if has_sleep { KEY_SLEEP } else { KEY_POWER };
    input_report_key(input, idx, keycode, 1);
    input_sync(input, idx);
    input_report_key(input, idx, keycode, 0);
    input_sync(input, idx);
    core.recs[rec_idx].pushed += 1;
}

/// Everything the probe touches: passed explicitly (no crate
/// globals), assembled by the payload's trampoline.
pub struct ButtonCtx<'a> {
    pub core: &'a mut ButtonCore,
    pub input: &'a mut InputCore,
    pub fixed_events: &'a mut FixedEventTable,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ButtonErr {
    /// :683-685 — `!id || strcmp(hid, id->id)` (dd.c would print
    /// the probe-failure line; never occurs on the goldens).
    NoDevice,
    /// The lid machinery (`acpi_lid_*`, proc-fs, `_LID`
    /// evaluation, dmi quirks) — explicit unmodeled baseline
    /// functionality (docs/inventory/08).
    LidNotModeled,
    /// Control-method button (`ACPI_BUS_TYPE_DEVICE`): notify
    /// handler + `_PRW`/GPE legs — explicit unmodeled baseline
    /// functionality.
    NotifyNotModeled,
    /// `acpi_install_fixed_event_handler` failure (:614-616
    /// -ENODEV).
    EventInstall,
    /// The input core legs.
    InputCore(InputErr),
    /// Fixed-array exhaustion (model capacity).
    OutOfSpace,
}

impl From<InputErr> for ButtonErr {
    fn from(e: InputErr) -> Self {
        ButtonErr::InputCore(e)
    }
}

impl From<FixedEventError> for ButtonErr {
    fn from(_: FixedEventError) -> Self {
        ButtonErr::EventInstall
    }
}

/// `acpi_button_probe(pdev)` (button.c:672-768) for the device
/// object `adev` bound to platform device `pdev`.
pub fn acpi_button_probe(
    ctx: &mut ButtonCtx,
    model: &mut DeviceModel,
    tab: &mut kobject::KobjectTable,
    pdev: Did,
    adev: &ButtonAdev<'_>,
) -> Result<(), ButtonErr> {
    // :683-685: acpi_match_acpi_device + the exact hid leg (single
    // hardware id per companion — the base-crate DeviceRec
    // companion restriction).
    let mut button_type = ACPI_BUTTON_TYPE_UNKNOWN;
    let mut matched = false;
    for (id, dtype) in BUTTON_DEVICE_IDS.iter() {
        if *id == adev.hid {
            button_type = *dtype;
            matched = true;
            break;
        }
    }
    if !matched {
        return Err(ButtonErr::NoDevice);
    }

    // The :704-732 type switch (LID returns early — unmodeled).
    if button_type == ACPI_BUTTON_TYPE_LID {
        return Err(ButtonErr::LidNotModeled);
    }

    let slot = match ctx.core.recs.iter().position(|b| !b.used) {
        Some(i) => i,
        None => return Err(ButtonErr::OutOfSpace),
    };

    // devm_input_allocate_device(dev) (:700): parent = pdev.
    let input_idx = devm_input_allocate_device(ctx.input, model, tab, pdev)?;

    // name + capabilities (:719-728).
    let class: &'static [u8];
    {
        let idev = &mut ctx.input.devs[input_idx];
        match button_type {
            ACPI_BUTTON_TYPE_POWER => {
                class = b"button/power"; // ACPI_BUTTON_CLASS_POWER :31
                input_set_name(idev, NAME_POWER);
                input_set_capability(idev, EV_KEY, KEY_POWER);
                input_set_capability(idev, EV_KEY, KEY_WAKEUP);
            }
            ACPI_BUTTON_TYPE_SLEEP => {
                class = b"button/sleep"; // ACPI_BUTTON_CLASS_SLEEP :35
                input_set_name(idev, NAME_SLEEP);
                input_set_capability(idev, EV_KEY, KEY_SLEEP);
            }
            _ => return Err(ButtonErr::NoDevice), // :731 unrecognized
        }
        // :741-746: phys "<hid>/button/input0", BUS_HOST, product.
        let mut phys = [0u8; 48];
        let suff = b"/button/input0";
        let hl = adev.hid.len().min(48 - suff.len());
        phys[..hl].copy_from_slice(&adev.hid[..hl]);
        phys[hl..hl + suff.len()].copy_from_slice(suff);
        input_set_phys(idev, &phys[..hl + suff.len()]);
        idev.bustype = BUS_HOST;
        idev.product = button_type as u16;
    }

    // input_register_device (:749) — emits the L300 event.
    input_register_device(ctx.input, model, tab, input_idx)?;

    // :753 device_init_wakeup — recorded absent (pure PM state).

    // :757 acpi_button_add_event_handler (:619-657): fixed types
    // install the ACPICA fixed handler; a DEVICE (control-method)
    // button needs the notify/GPE legs. On ANY failure here the
    // devm unwinding releases the devm-managed input
    // (devm_release_action → devm_input_device_unREGISTER: the
    // console line already printed at :2440 STAYS — modeled by
    // releasing only the slot state).
    let ev = match adev.device_type {
        BUS_TYPE_POWER_BUTTON => Some(ACPI_EVENT_POWER_BUTTON),
        BUS_TYPE_SLEEP_BUTTON => Some(ACPI_EVENT_SLEEP_BUTTON),
        _ => None,
    };
    match ev {
        Some(e) => {
            if let Err(err) = ctx.fixed_events.install(e, BUTTON_HANDLER_ID) {
                ctx.input.devs[input_idx].used = false; // devm unwind
                return Err(err.into());
            }
        }
        None => {
            ctx.input.devs[input_idx].used = false; // devm unwind
            return Err(ButtonErr::NotifyNotModeled);
        }
    }

    // button state (devm-managed upstream; recorded here).
    let phys = &ctx.input.devs[input_idx].phys;
    let plen = ctx.input.devs[input_idx].phys_len;
    let rec = &mut ctx.core.recs[slot];
    rec.used = true;
    rec.btype = button_type;
    rec.class = class;
    rec.input_idx = input_idx;
    rec.phys[..plen].copy_from_slice(&phys[..plen]);
    rec.phys_len = plen;
    rec.pdev = pdev;
    ctx.core.n += 1;

    // :766 pr_info("%s [%s]", input->name, acpi_device_bid) —
    // emitted AFTER input_register_device, matching the golden's
    // L300-then-L301 order.
    let src = ctx.input.devs[input_idx].name_str();
    let mut input_name = [0u8; 32];
    let nl = src.len().min(32);
    input_name[..nl].copy_from_slice(&src[..nl]);
    let mut bid = [0u8; 16];
    let bl = adev.bus_id.len().min(16);
    bid[..bl].copy_from_slice(&adev.bus_id[..bl]);
    if ctx.core.nevts >= ctx.core.events.len() {
        return Err(ButtonErr::OutOfSpace);
    }
    ctx.core.events[ctx.core.nevts] = ButtonEvent::Probed {
        input_name,
        name_len: nl,
        bid,
        bid_len: bl,
    };
    ctx.core.nevts += 1;
    Ok(())
}

/// The handler identity tagging `acpi_gbl_fixed_event_handlers[]`
/// slots for `acpi_button_event` (button.c:579).
pub const BUTTON_HANDLER_ID: u8 = 1;

impl ButtonRec {
    pub fn phys_str(&self) -> &[u8] {
        &self.phys[..self.phys_len]
    }
}
