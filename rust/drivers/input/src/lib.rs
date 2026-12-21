//! Ferrinux input core essentials — the `drivers/input/input.c`
//! slice the F.10b button pair consumes (F.10b), pinned v7.3.9.
//!
//! Pinned producer chain (button probe leg, button.c:739-749):
//! - `devm_input_allocate_device(dev)` (input.c): `
//!   input_allocate_device()` — `static atomic_t input_no =
//!   ATOMIC_INIT(-1)` (:1957) then `dev_set_name(&dev->dev,
//!   "input%lu", atomic_inc_return(&input_no))` (:1991-1992): the
//!   FIRST registered device is `input0` (golden L300) — plus the
//!   devm wrapper's `input->dev.parent = dev`.
//! - `device_initialize` runs at ALLOC time (`:1968` —
//!   `dev->dev.class = &input_class` :1965), `device_add` at
//!   register: `input_register_device` (:2395+): `__set_bit(EV_SYN,
//!   evbit)` (:2419), KEY_RESERVED clear + mask cleansing (:2422,
//!   :2425 — the fixture buttons carry only KEY_* rows, already
//!   clean), softrepeat init (:2437 — state, silent), then
//!   `device_add(&dev->dev)` (:2435): the class branch of
//!   `get_device_parent` (core.c:3316-3360) creates the class glue
//!   dir `input` under the class-less platform parent ⇒ the golden
//!   path `/devices/platform/LNXPWRBN:00/input/input0`.
//! - `pr_info("%s as %s\n", dev->name, kobject_get_path(&dev->dev.
//!   kobj))` (:2440-2443) with `pr_fmt KBUILD_BASENAME ": "` ⇒ the
//!   golden `input: ` prefix (L300).
//! - `input_attach_handler` walk (:2449+) over `input_handler_list`
//!   — EMPTY at this point in this config (evdev/mousedev register
//!   with later initcall eras; F.10/F.11 obligation tracked in
//!   docs/inventory/08).
//!
//! The input class: upstream `input_class` (name "input") is
//! registered by `input_init` (subsys_initcall, :2821 — a level-4
//! initcall; the payload models it in the same scan window as the
//! ACPI scan set per docs/design/f10b-button-input.md §3.1). The
//! input CLASS attributes, /proc/bus/input, the handler core, the
//! event device (evdev), repeat timers and the MT framework are
//! recorded absent.
//!
//! no_std; fixed capacity; no unsafe; no allocation.

#![deny(warnings)]
#![no_std]

pub mod keyboard;
pub mod mouse;
pub mod serio;

use base::class::class_register;
use base::devcore::DeviceInit;
use base::model::{ClassType, DeviceModel, Did, NONE};
use kobject::{KobjectTable, PATH_BUF};

/// The environment seam the F.11c stack (serio/libps2/i8042/atkbd/
/// psmouse) executes against. The payload instantiates this over
/// live PIO, the IF flag, the live jiffies counter, the busy-poll
/// wait idiom and the IRQ core (the timer-leg `setup_irq_first_-
/// action` precedent); the host differential tests instantiate it
/// over the pinned QEMU 11.1.4 i8042/PS/2 device model (docs/
/// evidence/f11c-qemu-contract-20261219/). One code path, two
/// monomorphizations — no behavioral fork between them.
pub trait ChipOps {
    /// `inb()`.
    fn inb(port: u16) -> u8;
    /// `outb()`.
    fn outb(port: u16, val: u8);
    /// `spin_lock_irqsave` on the era's single local CPU: returns
    /// the opaque saved-IF token (C `unsigned long flags`). The
    /// `serio->lock` / `i8042_lock` guards map to save/restore
    /// pairs (single-CPU boot era).
    fn irq_save() -> usize;
    /// `spin_unlock_irqrestore(flags)`.
    fn irq_restore(saved: usize);
    /// `get_jiffies_64()`.
    fn jiffies() -> u64;
    /// One busy-wait iteration of the `wait_event_timeout` poll
    /// loops of this era (the payload spins; the host model
    /// advances the virtual clock and pumps the controller's
    /// output byte through the SAME interrupt-path core the live
    /// IRQ1/IRQ12 flows enter — the delivery code path is shared).
    fn poll_wait();
    /// `msleep(ms)` / the `udelay` pacing legs (payload: busy
    /// poll; host model: virtual time).
    fn sleep_ms(ms: u64);
    /// `request_irq(irq, handler, IRQF_SHARED, "i8042", pdev)`.
    /// `aux_test` selects the `i8042_aux_test_irq` handler (the
    /// check_aux delivery test leg) over `i8042_interrupt`.
    fn request_irq(irq: u32, aux_test: bool) -> i32;
    /// `free_irq(irq, pdev)`.
    fn free_irq(irq: u32);
}

/// The `input.c` file-scope core (`input_dev_list`/`input_no`/
/// the values pipeline). The payload binds its `F10B_INPUT`
/// static here (the `bus::bind_bus` precedent) so the F.11c
/// driver modules reach the SAME core the F.10b cells render
/// (one core, one numbering sequence: input0 = buttons,
/// input1 = atkbd, input2 = the doomed atkbd-AUX alloc,
/// input3 = psmouse — the golden numbering).
static mut INPUT: *mut InputCore = core::ptr::null_mut();

/// Install the payload's input core (called once before the
/// driver initcall cells).
///
/// # Safety
/// Set-once, single boot CPU, before any driver binding.
pub fn bind_input(core: &'static mut InputCore) {
    // SAFETY: as documented (set-once boot era).
    unsafe {
        INPUT = core as *mut InputCore;
    }
}

/// The bound core (panic sentinel on ordering violation — never
/// a silently-skipped registration).
///
/// # Safety
/// [`bind_input`] precedes every access; single boot CPU; ISR-
/// path callers (the atkbd/psmouse receive legs) run with IF=1,
/// never concurrently with the process-context command legs.
#[allow(static_mut_refs)]
pub fn input_core() -> &'static mut InputCore {
    // SAFETY: as documented.
    unsafe {
        if INPUT.is_null() {
            panic!("input: core not bound before driver use");
        }
        &mut *INPUT
    }
}

/// ≙ `struct class input_class` (input.c, name "input").
pub static INPUT_CLASS: ClassType = ClassType { name: b"input" };

/// The 64-bit `jiffies` source for the legs that are NOT
/// `ChipOps`-generic — the ISR-era receive paths (the atkbd
/// Toshiba multiple-keypress workaround reads `jiffies` outside
/// any command context). The payload installs a reader of the
/// live counter (the `clocksource` crate's `jiffies_64`); the
/// host tests install their virtual clock.
static mut JIFFIES_FN: Option<fn() -> u64> = None;

/// Install the jiffies reader (called once at driver-init wiring,
/// the `bind_input`/`bind_bus` precedent).
///
/// # Safety
/// Set-once, single boot CPU, before any driver receives bytes.
pub fn bind_jiffies(f: fn() -> u64) {
    // SAFETY: as documented (set-once boot era).
    unsafe {
        JIFFIES_FN = Some(f);
    }
}

/// `jiffies` (the 64-bit boot clock). The panic is the ordering
/// sentinel — an ISR receive leg can never silently fabricate a
/// timestamp.
pub fn jiffies() -> u64 {
    // SAFETY: `bind_jiffies` precedes every receive-path access
    // (the driver cells bind before registering drivers, hence
    // before any port can carry a bound driver).
    unsafe {
        match JIFFIES_FN {
            Some(f) => f(),
            None => panic!("input: jiffies source not bound before ISR-path use"),
        }
    }
}

/// `input_init`'s modeled leg: `class_register(&input_class)`
/// (input.c, subsys_initcall). Silent.
pub fn input_init(model: &mut DeviceModel, tab: &mut KobjectTable) -> i32 {
    class_register(model, tab, &INPUT_CLASS)
}

/// `input_set_capability(dev, EV_KEY, code)` (include/linux/input.h
/// :308): `__set_bit(EV_KEY, evbit); __set_bit(code, keybit)`.
pub const EV_SYN: u32 = 0; // uapi/linux/input-event-codes.h:39
pub const EV_KEY: u32 = 1; // :40
pub const EV_REL: u32 = 2; // :41
pub const EV_MSC: u32 = 3; // :42
pub const KEY_POWER: u32 = 116; // input-event-codes.h:192
pub const KEY_SLEEP: u32 = 142; // :221
pub const KEY_WAKEUP: u32 = 143; // :222
/// `KEY_HANGEUL` / `KEY_HANJA` (:199, :201 — the atkbd forced-
/// release pair, top KEY_* reachability for the widened keybit).
pub const KEY_HANGEUL: u32 = 122;
pub const KEY_HANJA: u32 = 123;
/// `BUS_HOST` (uapi/linux/input.h:270) — button.c:744.
pub const BUS_HOST: u16 = 0x19;
/// `BUS_I8042` (uapi/linux/input.h:259) — atkbd/psmouse
/// `input_dev->id.bustype`.
pub const BUS_I8042: u16 = 0x11;
/// `EV_LED` / `EV_REP` (uapi/linux/input-event-codes.h:45, :48).
pub const EV_LED: u32 = 0x11;
pub const EV_REP: u32 = 0x20;
/// `MSC_RAW` / `MSC_SCAN` (uapi/linux/input-event-codes.h:
/// 615, :616).
pub const MSC_RAW: u32 = 3;
pub const MSC_SCAN: u32 = 4;
/// `INPUT_PROP_POINTER` / `INPUT_PROP_POINTING_STICK`
/// (uapi/linux/input.h:241, :242).
pub const INPUT_PROP_POINTER: u32 = 0;
pub const INPUT_PROP_POINTING_STICK: u32 = 1;
/// `BTN_*` (uapi/linux/input-event-codes.h:119-123).
pub const BTN_LEFT: u32 = 0x110;
pub const BTN_RIGHT: u32 = 0x111;
pub const BTN_MIDDLE: u32 = 0x112;
pub const BTN_SIDE: u32 = 0x113;
pub const BTN_EXTRA: u32 = 0x114;
/// `LED_NUML/LED_CAPSL/LED_SCROLLL` (uapi/linux/input-event-codes.h:
/// 525, :527, :526 — the atkbd `ledbit` trio).
pub const LED_NUML: u32 = 1;
pub const LED_CAPSL: u32 = 2;
pub const LED_SCROLLL: u32 = 3;
/// `REL_X/REL_Y/REL_WHEEL/REL_HWHEEL` (input-event-codes.h:
/// 844-852).
pub const REL_X: u32 = 0x00;
pub const REL_Y: u32 = 0x01;
pub const REL_WHEEL: u32 = 0x08;
pub const REL_HWHEEL: u32 = 0x06;

/// The F.11c-era event-code space widened per the drivers'
/// declarations: KEY_HANGEUL (688) is the top defconfig-reachable
/// code (atkbd_set_keycode_table) → 12 words cover the uapi KEY_*
/// space; REL_*/MSC_* fit 2.
const CODE_WORDS: usize = 12;
const SMALL_WORDS: usize = 2;

/// One `struct input_dev` (the fields this era reads; the ev/key
/// bitmasks widened at F.11c for the psmouse REL_*/BTN_* and the
/// atkbd translated keymap declarations).
#[derive(Clone, Copy)]
pub struct InputDev {
    pub used: bool,
    /// `input->name` — a borrowed literal in the baseline; copied.
    pub name: [u8; NAME_BYTES],
    pub name_len: usize,
    /// `input->phys` (button.c:743 `input->phys = button->phys`).
    pub phys: [u8; PHYS_BYTES],
    pub phys_len: usize,
    pub evbit: [u64; 4],
    pub keybit: [u64; CODE_WORDS],
    /// `input->key[BITS_TO_LONGS(KEY_CNT)]` (input.h:184) — the
    /// KEY_* STATE slots consumed by `input_get_disposition`
    /// (input.c:244-247) and atkbd's repeat ternary (atkbd.c:539).
    pub key: [u64; CODE_WORDS],
    /// `input->relbit` (psmouse protocol legs).
    pub relbit: [u64; SMALL_WORDS],
    /// `input->mscbit` (atkbd_set_device_attrs: softraw era =
    /// `BIT_MASK(MSC_SCAN)`).
    pub mscbit: [u64; SMALL_WORDS],
    /// `input->propbit` (`INPUT_PROP_POINTER` — psmouse_apply_
    /// defaults).
    pub propbit: [u64; 1],
    /// `input->ledbit` (atkbd_set_device_attrs `write` leg).
    pub ledbit: [u64; 1],
    /// `input->rep[REP_DELAY/REP_PERIOD]` (atkbd_set_device_attrs
    /// `!softrepeat` leg: 250/33).
    pub rep: [i32; 2],
    /// `input->id.bustype` / `input->id.product` (button.c:744-745:
    /// BUS_HOST / the button_type byte).
    pub bustype: u16,
    pub product: u16,
    /// `input->id.vendor` / `input->id.version` (atkbd:
    /// 0x0001/atkbd->id; psmouse: 0x0002/psmouse->model).
    pub vendor: u16,
    pub version: u16,
    /// the `dev_set_name("input%lu")` number (from `input_no`).
    pub number: u32,
    /// ≙ `input->dev.parent` (the devm wrapper's assignment).
    pub parent: Did,
    /// the device slot (`device_initialize` ran at alloc; the
    /// `struct device` lives in the base crate's model).
    pub dev: Did,
    pub registered: bool,
    /// `input->inhibited` (input.c:2296): softrepeat is
    /// suppressed while inhibited.
    pub inhibited: bool,
    /// `input->repeat_key` + the armed `dev->timer` state
    /// (input.c:92-94): `Some((code, expires_jiffies))`
    /// while the repeat timer is pending.
    pub repeat: Option<(u32, u64)>,
    /// `input->timer.function != NULL` (input_enable_softrepeat).
    pub softrepeat: bool,
}

const NO_INPUT: InputDev = InputDev {
    used: false,
    name: [0; NAME_BYTES],
    name_len: 0,
    phys: [0; PHYS_BYTES],
    phys_len: 0,
    evbit: [0; 4],
    keybit: [0; CODE_WORDS],
    key: [0; CODE_WORDS],
    relbit: [0; SMALL_WORDS],
    mscbit: [0; SMALL_WORDS],
    propbit: [0; 1],
    ledbit: [0; 1],
    rep: [0; 2],
    bustype: 0,
    product: 0,
    vendor: 0,
    version: 0,
    number: 0,
    parent: NONE,
    dev: NONE,
    registered: false,
    inhibited: false,
    repeat: None,
    softrepeat: false,
};

const NAME_BYTES: usize = 32;
const PHYS_BYTES: usize = 40;
const NINPUT: usize = 8;

/// The console-visible event: input.c:2440-2443
/// `pr_info("%s as %s\n", dev->name ?: "Unspecified device", path)`
/// with the `input: ` pr_fmt prefix applied by the renderer.
#[derive(Clone, Copy)]
pub enum InputEvent {
    Registered {
        name: [u8; NAME_BYTES],
        name_len: usize,
        path: [u8; PATH_BUF],
        path_len: usize,
    },
}

/// One `struct input_value` (uapi input.h: `__u16 type, code;
/// __s32 value`) in the `input_event` -> values-array pipeline.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct InputValue {
    pub ev: u32,
    pub code: u32,
    pub value: i32,
}

/// The F.11c-era values pipeline capacity (upstream `INPUT_MAX_
/// EVENTS` batching; the atkbd/psmouse per-packet batches are
/// far below this).
const NVALS: usize = 16;

/// The `input.c` file-scope state this era consumes: the
/// `input_no` counter, the `input_dev_list` (fixed array) and the
/// ordered print-event queue (the vgaarb render pattern).
pub struct InputCore {
    /// ≙ `static atomic_t input_no = ATOMIC_INIT(-1)`; the NEXT
    /// alloc uses `+1` (the inc_return value).
    next_no: i64,
    pub devs: [InputDev; NINPUT],
    pub nevts: usize,
    pub events: [InputEvent; NINPUT],
    /// The `input_handle_event` values accumulation (input.c
    /// `dev->vals`): entries since the last EV_SYN flush.
    pub vals: [InputValue; NVALS],
    pub nvals: usize,
    /// The batch content of the LAST `input_pass_values` leg (the
    /// flush dispatch itself is the no-handler honest absence —
    /// `input_handler_list` is empty this era — but the batch is
    /// genuine subsystem state and the differential tests read
    /// it).
    pub last_flush: [InputValue; NVALS],
    pub last_flush_n: usize,
    /// The current `jiffies` the autorepeat legs arm from
    /// (the timer wheel's clock seam; tests drive it).
    pub now_jiffies: u64,
}

impl Default for InputCore {
    fn default() -> Self {
        Self::new()
    }
}

const NO_VAL: InputValue = InputValue {
    ev: 0,
    code: 0,
    value: 0,
};

impl InputCore {
    pub const fn new() -> Self {
        InputCore {
            next_no: -1,
            devs: [NO_INPUT; NINPUT],
            nevts: 0,
            events: [InputEvent::Registered {
                name: [0; NAME_BYTES],
                name_len: 0,
                path: [0; PATH_BUF],
                path_len: 0,
            }; NINPUT],
            vals: [NO_VAL; NVALS],
            nvals: 0,
            last_flush: [NO_VAL; NVALS],
            last_flush_n: 0,
            now_jiffies: 0,
        }
    }

    fn push_evt(&mut self, e: InputEvent) -> Result<(), InputErr> {
        if self.nevts >= self.events.len() {
            return Err(InputErr::OutOfSpace);
        }
        self.events[self.nevts] = e;
        self.nevts += 1;
        Ok(())
    }

    pub fn drain_events(&mut self) {
        self.nevts = 0;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum InputErr {
    OutOfSpace,
    /// input_allocate_device's kzalloc failure leg.
    NoMemory,
    /// device_add failed (the register error legs).
    DeviceAdd(i32),
}

/// `input_allocate_device()` + the `devm_input_allocate_device`
/// wrapper's `input->dev.parent = dev` leg (input.c:1955-1997):
/// the `input_no` increment, the "input%lu" `dev_set_name` and the
/// `device_initialize` (with `dev->dev.class = &input_class`).
pub fn devm_input_allocate_device(
    core: &mut InputCore,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    parent: Did,
) -> Result<usize, InputErr> {
    let idx = match core.devs.iter().position(|d| !d.used) {
        Some(i) if i < NINPUT => i,
        _ => return Err(InputErr::OutOfSpace),
    };
    core.next_no += 1; // atomic_inc_return
    let number = core.next_no as u32;
    let mut num_buf = [0u8; 14];
    let name = format_input_no(number, &mut num_buf);
    let name_len = name.len();
    let mut copy = [0u8; 14];
    copy[..name_len].copy_from_slice(name);
    let did = model.device_initialize(
        tab,
        &DeviceInit {
            name: Some(&copy[..name_len]), // dev_set_name :1991
            parent,
            bus: None, // input devices carry NO bus
            class: Some(&INPUT_CLASS),
            platform: None,
            // input_device_release (the device_initialize era):
            // the devres/devm era frees via put; state flag only.
            has_release: true,
            id: 0,
            kobj_parent: kobject::NIL,
            offline: false,
            offline_disabled: false,
        },
    );
    if did == NONE {
        return Err(InputErr::NoMemory);
    }
    let d = &mut core.devs[idx];
    *d = InputDev {
        used: true,
        name: [0; NAME_BYTES],
        name_len: 0,
        phys: [0; PHYS_BYTES],
        phys_len: 0,
        evbit: [0; 4],
        keybit: [0; CODE_WORDS],
        key: [0; CODE_WORDS],
        relbit: [0; SMALL_WORDS],
        mscbit: [0; SMALL_WORDS],
        propbit: [0; 1],
        ledbit: [0; 1],
        rep: [0; 2],
        bustype: 0,
        product: 0,
        vendor: 0,
        version: 0,
        number,
        parent,
        dev: did,
        registered: false,
        inhibited: false,
        repeat: None,
        softrepeat: false,
    };
    Ok(idx)
}

/// ≙ `input_set_capability(dev, ev, code)`.
pub fn input_set_capability(d: &mut InputDev, ev: u32, code: u32) {
    set_bit(&mut d.evbit, ev);
    if ev == EV_KEY {
        set_bit(&mut d.keybit, code);
    } else if ev == EV_REL {
        set_bit(&mut d.relbit, code);
    } else if ev == EV_MSC {
        set_bit(&mut d.mscbit, code);
    }
}

pub(crate) fn set_bit(w: &mut [u64], b: u32) {
    let (i, m) = ((b >> 6) as usize, 1u64 << (b & 63));
    if i < w.len() {
        w[i] |= m;
    }
}

pub(crate) fn test_bit(w: &[u64], b: u32) -> bool {
    let (i, m) = ((b >> 6) as usize, 1u64 << (b & 63));
    i < w.len() && w[i] & m != 0
}

pub(crate) fn clear_bit(w: &mut [u64], b: u32) {
    let (i, m) = ((b >> 6) as usize, 1u64 << (b & 63));
    if i < w.len() {
        w[i] &= !m;
    }
}

/// ≙ the `input->name = ...` assignments (button.c:719/:726): the
/// baseline assigns a static literal; copied here.
pub fn input_set_name(d: &mut InputDev, name: &[u8]) {
    let n = name.len().min(NAME_BYTES);
    d.name[..n].copy_from_slice(&name[..n]);
    d.name_len = n;
}

/// ≙ the `input->phys` assignment.
pub fn input_set_phys(d: &mut InputDev, phys: &[u8]) {
    let n = phys.len().min(PHYS_BYTES);
    d.phys[..n].copy_from_slice(&phys[..n]);
    d.phys_len = n;
}

/// `input_report_key(dev, code, value)` (include/linux/input.h:
/// `input_event(dev, EV_KEY, code, !!value)`).
pub fn input_report_key(core: &mut InputCore, idx: usize, code: u32, value: i32) {
    let _ = input_event(core, idx, EV_KEY, code, i32::from(value != 0));
}

/// `input_report_rel(dev, code, value)` (`input_event(dev, EV_REL,
/// code, value)`).
pub fn input_report_rel(core: &mut InputCore, idx: usize, code: u32, value: i32) {
    let _ = input_event(core, idx, EV_REL, code, value);
}

/// `input_sync(dev)` (`input_event(dev, EV_SYN, SYN_REPORT, 0)`).
pub fn input_sync(core: &mut InputCore, idx: usize) {
    let _ = input_event(core, idx, EV_SYN, 0, 0);
}

/// `input_event()` + `input_get_disposition` (input.c:209-285):
/// the EV_KEY `dev->key` state-slot filter (a value 0/1 event
/// whose slot state doesn't change is IGNOREd — silent,
/// `-EINVAL`-free), the value-2 auto-repeat bypass (input.c:
/// 239-242: passes with no state update), and the `value`-gated
/// EV_REL leg (:267: zero-valued REL events are IGNOREd);
/// `EV_SYN` flushes the values batch (`input_pass_values` — the
/// `input_handler_list` is EMPTY this era, so the dispatch is the
/// honest no-op leg while the batch itself lands in `last_flush`);
/// events whose EV_* bit is absent from `evbit` or whose code bit
/// is absent from the type's bitmap are IGNOREd (`-EINVAL`-free
/// in C — e.g. the atkbd softraw-era `EV_MSC/MSC_RAW` reports,
/// `mscbit = BIT(MSC_SCAN)` only; the `Err(-22)` return keeps the
/// model-misuse distinction for unsupported codes).
pub fn input_event(
    core: &mut InputCore,
    idx: usize,
    ev: u32,
    code: u32,
    value: i32,
) -> Result<(), i32> {
    match core.devs.get(idx) {
        Some(d) if d.used => {}
        _ => return Err(-22), // -EINVAL (model misuse ≙ no device)
    }
    if ev == EV_SYN {
        // input_event -> flush path: pass (no handlers) + reset.
        core.last_flush_n = core.nvals;
        core.last_flush[..core.nvals].copy_from_slice(&core.vals[..core.nvals]);
        // `input_pass_values` autorepeat trigger (input.c:136-145):
        // value-1 presses arm, value-0 releases disarm.
        if test_bit(&core.devs[idx].evbit, EV_REP) && test_bit(&core.devs[idx].evbit, EV_KEY) {
            let batch: [InputValue; NVALS] = core.vals;
            let n = core.nvals;
            for v in &batch[..n] {
                if v.ev == EV_KEY && v.value != 2 {
                    if v.value != 0 {
                        input_start_autorepeat(core, idx, v.code);
                    } else {
                        input_stop_autorepeat(core, idx);
                    }
                }
            }
        }
        core.nvals = 0;
        return Ok(());
    }
    let (ev_ok, keybit_ok, relbit_ok, mscbit_ok, key_down) = {
        let d = &core.devs[idx];
        (
            test_bit(&d.evbit, ev),
            test_bit(&d.keybit, code),
            test_bit(&d.relbit, code),
            test_bit(&d.mscbit, code),
            test_bit(&d.key, code),
        )
    };
    if !ev_ok {
        return Err(-22); // -EINVAL (the handle_event filter)
    }
    let pass = match ev {
        EV_KEY => {
            if !keybit_ok {
                return Err(-22);
            }
            if value == 2 {
                true // auto-repeat bypasses state updates
            } else if key_down != (value != 0) {
                if value != 0 {
                    set_bit(&mut core.devs[idx].key, code);
                } else {
                    clear_bit(&mut core.devs[idx].key, code);
                }
                true
            } else {
                false // duplicate state: INPUT_IGNORE_EVENT
            }
        }
        EV_REL => {
            if !relbit_ok {
                return Err(-22);
            }
            value != 0
        }
        EV_MSC => {
            if !mscbit_ok {
                return Err(-22);
            }
            true // PASS_TO_ALL
        }
        EV_SYN => false,
        _ => false, // EV_REP/EV_LED codes: no in-kernel sender this era
    };
    if !pass {
        return Ok(()); // INPUT_IGNORE_EVENT (C's input_event: 0)
    }
    if core.nvals < NVALS {
        core.vals[core.nvals] = InputValue { ev, code, value };
        core.nvals += 1;
    }
    Ok(())
}

/// `input_enable_softrepeat()` (input.c:2313-2323): arm the
/// timer function and store the delay/period.
pub fn input_enable_softrepeat(core: &mut InputCore, idx: usize, delay: i32, period: i32) {
    if let Some(d) = core.devs.get_mut(idx) {
        if d.used {
            d.softrepeat = true;
            d.rep[0] = delay; // REP_DELAY
            d.rep[1] = period; // REP_PERIOD
        }
    }
}

/// `input_start_autorepeat()` (input.c:87-96): arm the
/// repeat timer at `jiffies + msecs_to_jiffies(REP_DELAY)`
/// (CONFIG_HZ=1000: ms == jiffies).
pub fn input_start_autorepeat(core: &mut InputCore, idx: usize, code: u32) {
    let d = &core.devs[idx];
    if test_bit(&d.evbit, EV_REP)
        && d.rep[1] != 0
        && d.rep[0] != 0
        && d.softrepeat
    {
        core.devs[idx].repeat = Some((code, core.now_jiffies + d.rep[0] as u64));
    }
}

/// `input_stop_autorepeat()` (input.c:98-101): cancel the
/// pending repeat timer.
pub fn input_stop_autorepeat(core: &mut InputCore, idx: usize) {
    core.devs[idx].repeat = None;
}

/// `input_repeat_key()` (input.c:2288-2311): the timer
/// callback — when `now >= expires`, re-report the key
/// (value 2) + SYN, then re-arm at +REP_PERIOD. Returns
/// true when it fired.
pub fn input_repeat_key(core: &mut InputCore, idx: usize, now: u64) -> bool {
    let Some((code, expires)) = core.devs[idx].repeat else {
        return false;
    };
    if now < expires {
        return false;
    }
    let d = &core.devs[idx];
    if d.inhibited || !test_bit(&d.key, code) || !test_bit(&d.keybit, code) {
        core.devs[idx].repeat = None;
        return false;
    }
    let period = d.rep[1];
    // Report the repeat through the normal event path.
    let _ = input_event(core, idx, EV_KEY, code, 2);
    let _ = input_event(core, idx, EV_SYN, 0, 0);
    if period != 0 {
        core.devs[idx].repeat = Some((code, now + period as u64));
    } else {
        core.devs[idx].repeat = None;
    }
    true
}

/// `input_register_device(dev)` (input.c:2395+): the EV_SYN set,
/// `device_add` (the class glue-dir leg lives in the base crate),
/// then the :2440 `"%s as %s"` print event. The
/// `input_device_tune_vals` / absinfo legs are EV_ABS-only
/// (honest absence for this era); `input_attach_handler` walks the
/// EMPTY `input_handler_list` (recorded).
pub fn input_register_device(
    core: &mut InputCore,
    model: &mut DeviceModel,
    tab: &mut KobjectTable,
    idx: usize,
) -> Result<(), InputErr> {
    if idx >= NINPUT || !core.devs[idx].used || core.devs[idx].registered {
        return Err(InputErr::OutOfSpace); // model misuse guard
    }
    // __set_bit(EV_SYN, dev->evbit) (:2419).
    set_bit(&mut core.devs[idx].evbit, EV_SYN);
    let did = core.devs[idx].dev;
    let err = model.device_add(tab, did);
    if err != 0 {
        model.put_device(tab, did); // err_devres_free/err_put legs
        core.devs[idx].used = false;
        return Err(InputErr::DeviceAdd(err));
    }
    // kobject_get_path(&dev->dev.kobj) — the golden's sysfs-style
    // absolute path.
    let kid = model.dev_kobj(did);
    let mut path = [0u8; PATH_BUF];
    let plen = tab
        .kobject_get_path(kid, &mut path)
        .ok_or(InputErr::OutOfSpace)?;
    let mut name = [0u8; NAME_BYTES];
    // dev->name ? dev->name : "Unspecified device" — the pr_info
    // renders the struct input_dev's `name` field (NOT the device
    // kobject name), input.c:2441.
    let src = if core.devs[idx].name_len > 0 {
        &core.devs[idx].name[..core.devs[idx].name_len]
    } else {
        b"Unspecified device"
    };
    let nlen = src.len().min(NAME_BYTES);
    name[..nlen].copy_from_slice(&src[..nlen]);
    core.push_evt(InputEvent::Registered {
        name,
        name_len: nlen,
        path,
        path_len: plen,
    })?;
    core.devs[idx].registered = true;
    Ok(())
}

/// The `"input%lu"` render (the dev_set_name vsprintf leg).
fn format_input_no(n: u32, buf: &mut [u8; 14]) -> &[u8] {
    let prefix = b"input";
    buf[..prefix.len()].copy_from_slice(prefix);
    let mut p = prefix.len();
    if n == 0 {
        buf[p] = b'0';
        p += 1;
    } else {
        let mut digits = [0u8; 10];
        let mut dn = 0;
        let mut v = n;
        while v > 0 {
            digits[dn] = b'0' + (v % 10) as u8;
            dn += 1;
            v /= 10;
        }
        while dn > 0 {
            dn -= 1;
            buf[p] = digits[dn];
            p += 1;
        }
    }
    &buf[..p]
}

impl InputDev {
    pub fn keyset(&self) -> &[u64; CODE_WORDS] {
        &self.keybit
    }
    pub fn has_key(&self, code: u32) -> bool {
        test_bit(&self.keybit, code)
    }
    pub fn has_rel(&self, code: u32) -> bool {
        test_bit(&self.relbit, code)
    }
    pub fn name_str(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
    pub fn phys_str(&self) -> &[u8] {
        &self.phys[..self.phys_len]
    }
    pub fn ev_has(&self, ev: u32) -> bool {
        let (i, m) = ((ev >> 6) as usize, 1u64 << (ev & 63));
        i < 4 && self.evbit[i] & m != 0
    }
}
