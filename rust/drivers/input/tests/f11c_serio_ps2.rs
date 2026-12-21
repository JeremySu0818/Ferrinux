//! F.11c host cells: the i8042/serio/libps2/atkbd/psmouse stack
//! driven over the pinned QEMU 11.1.4 wire contract
//! (docs/design/f11c-i8042-serio.md §2,
//! docs/evidence/f11c-qemu-contract-20261219/ — probe3/5:
//! controller legs + kbd GETID; probe8: the full psmouse ladder
//! ledger; probe9: per-sequence mouse responses).
//!
//! One boot sequence, five stages, mirroring the golden family
//! (reference-defconfig-boot.log L338-348):
//!   T1 i8042 controller init/check_aux/check_mux + port setup
//!      (CTR trajectory 61→70→52→70→52→43, probe6/7);
//!   T2 atkbd binds KBD (serio0): the KBD ledger ff→FA AA, f2→FA
//!      AB 41, f5, ed+00, f3+00, f4; input1 "AT Translated Set 2
//!      keyboard", id 0xab41;
//!   T3 atkbd's doomed AUX attempt: f2→FA 00, `ps2_is_keyboard_id`
//!      rejects 0x00, the `ps2_adjust_timeout` non-keyboard leg
//!      fast-fails the command (libps2.c:230-239), serio_close
//!      executes the CTR 41→43 pair, input2's number is consumed
//!      (the golden input2 gap);
//!   T4 psmouse binds AUX (serio1): probe GETID→00 + RESET_DIS,
//!      the extensions ladder (syn/cypress/alps/ps2pp/trackpoint
//!      all -ENODEV on the QEMU wire), IMEX magic 200-100-80→id3
//!      then 200-200-80→id4 (QEMU's sticky detect state machine),
//!      initialize (rate 100, `e8 03` per the C params table,
//!      scale 1:1), input3 "ImExPS/2 Generic Explorer Mouse",
//!      activate f4;
//!   T5 packet injection through the SHARED delivery core
//!      (`i8042::interrupt`): IMEX 4-byte packet → the last_flush
//!      value batch; kbd make/break 0x1E/0x9E → MSC_SCAN + KEY_A.
//!
//! The emulator is the ChipOps host instantiation: a ZST over
//! module statics (the trait's associated-function seam). Device
//! responses are queued synchronously (QEMU's `ps2_queue` posts
//! under the command write); `poll_wait` models the level-
//! triggered IRQ line by draining every CTR-enabled pending byte
//! through the crate's real `i8042::interrupt`/`aux_test_irq`
//! cores — one delivery code path, no behavioral fork.

use base::bus::bus_register;
use base::drv::driver_register;
use base::model::{BusType, DeviceModel, DriverType, NONE};
use base::platform::{platform_bus_init, platform_device_register, PlatformDeviceInit};
use base::BaseRegistry;
use input::keyboard::atkbd;
use input::mouse::psmouse_base;
use input::serio::{bus, i8042};
use input::{ChipOps, InputCore, InputEvent};
use kobject::KobjectTable;
use resource::ResourceTree;

// =====================================================================
// The pinned QEMU 11.1.4 i8042 + ps2_kbd + ps2_mouse model.
// Semantics transcribed from the probe evidence and upstream QEMU
// hw/input/ps2.c (AUX_GET_SCALE queues the RAW resolution and
// sample-rate codes; the f3 rate machine sets a STICKY mouse_type
// returned by f2; unknown commands answer 0xFE; ps2_kbd GetID is
// `FA AB (translate ? 0x41 : 0x83)` with translate tracking the
// controller XLATE bit; kbd reset answers `FA AA` — the probe-out
// witness `KBD reset FF FA/st1D AA/st1D TIMEOUT`).
// =====================================================================

static mut CLOCK: u64 = 0;
static mut CTR: u8 = 0x61; // QEMU -kernel boot CTR (design §2.2)

const QCAP: usize = 64;
static mut OUTQ: [(u8, bool); QCAP] = [(0, false); QCAP]; // (byte, auxdata)
static mut QHEAD: usize = 0;
static mut QTAIL: usize = 0;

static mut PENDING_CTR: bool = false; // after the 0x60 command byte
static mut LOOP_PREFIX: bool = false; // 0xd3 armed
static mut AUX_PREFIX: bool = false; // 0xd4 armed

// ps2_mouse state (QEMU PS2MouseState).
static mut M_STATUS: u8 = 0; // bits 0x10 scale21, 0x20 enabled
static mut M_RES: u8 = 0; // RAW resolution code (QEMU raw storage)
static mut M_RATE: u8 = 0; // RAW sample rate
static mut M_TYPE: u8 = 0; // sticky detect result (0/3/4)
static mut M_DETECT: u8 = 0; // rate-machine state
static mut M_NEED: u8 = 0; // 0 none, 0xf3 rate param, 0xe8 res param

// ps2_kbd state (QEMU PS2KbdState, reduced to the boot legs).
static mut K_NEED: u8 = 0; // pending param for 0xed/0xf3/0xf0
static mut K_SET: u8 = 2;

// Wiring witnesses.
const NWCTR_MAX: usize = 64;
static mut WCTR_TRAJ: [u8; NWCTR_MAX] = [0; NWCTR_MAX];
static mut NWCTR: usize = 0;
/// One ledger row per device byte (command or param):
/// (aux device, byte, was-param, responses pushed).
const NLEDGER_MAX: usize = 512;
static mut LEDGER: [(bool, u8, bool, [u8; 4], usize); NLEDGER_MAX] =
    [(false, 0, false, [0; 4], 0); NLEDGER_MAX];
static mut NLEDGE: usize = 0;

// IRQ wiring (the request_irq seam's records).
static mut IRQ1_REG: bool = false;
static mut IRQ12_REG: bool = false;
static mut AUX_TEST_MODE: bool = false; // check_aux's handler variant

fn q_clear() {
    unsafe {
        QHEAD = 0;
        QTAIL = 0;
    }
}
fn q_len() -> usize {
    unsafe { QTAIL - QHEAD }
}
fn q_front() -> (u8, bool) {
    unsafe { OUTQ[QHEAD % QCAP] }
}
fn q_push(b: u8, aux: bool) {
    unsafe {
        OUTQ[QTAIL % QCAP] = (b, aux);
        QTAIL += 1;
    }
}
fn q_pop() -> u8 {
    unsafe {
        if QHEAD == QTAIL {
            return 0; // QEMU's stale-byte leg is never observed by
                      // these drivers (every read is OBF-gated).
        }
        let v = OUTQ[QHEAD % QCAP].0;
        QHEAD += 1;
        v
    }
}
fn wctr_record(v: u8) {
    unsafe {
        if NWCTR < NWCTR_MAX {
            WCTR_TRAJ[NWCTR] = v;
            NWCTR += 1;
        }
    }
}
fn q_status() -> u8 {
    // QEMU i8042_get_status: the fixed 0x1C posture the probes
    // observed (bit4 "keylock" always set — the upstream keylock
    // warning never fires), plus OBF/AUXDATA.
    let mut s: u8 = 0x1C;
    if q_len() > 0 {
        s |= 0x01;
        if q_front().1 {
            s |= 0x20;
        }
    }
    s
}

/// ps2_write_mouse (QEMU ps2.c) — `resp` collects the queued
/// replies for the ledger.
fn mouse_byte(v: u8) -> Vec<u8> {
    let mut resp: Vec<u8> = Vec::new();
    unsafe {
        let mut is_param = false;
        if M_NEED == 0xf3 {
            M_RATE = v;
            // QEMU's IMPS/2-IMEX detect state machine.
            M_DETECT = match M_DETECT {
                0 => {
                    if v == 200 {
                        1
                    } else {
                        0
                    }
                }
                1 => {
                    if v == 100 {
                        2
                    } else if v == 200 {
                        3
                    } else {
                        0
                    }
                }
                2 => {
                    if v == 80 {
                        M_TYPE = 3; // IMPS/2
                    }
                    0
                }
                3 => {
                    if v == 80 {
                        M_TYPE = 4; // IMEX
                    }
                    0
                }
                _ => 0,
            };
            M_NEED = 0;
            resp.push(0xfa);
            is_param = true;
        } else if M_NEED == 0xe8 {
            M_RES = v; // RAW code, QEMU semantics
            M_NEED = 0;
            resp.push(0xfa);
            is_param = true;
        } else {
            match v {
                0xff => {
                    M_RATE = 100;
                    M_RES = 2;
                    M_STATUS = 0;
                    M_TYPE = 0;
                    M_DETECT = 0;
                    resp.extend([0xfa, 0xaa, M_TYPE]); // FA AA type
                }
                0xf6 => {
                    M_RATE = 100;
                    M_RES = 2;
                    M_STATUS = 0;
                    resp.push(0xfa);
                }
                0xf2 => resp.extend([0xfa, M_TYPE]),
                0xf3 => {
                    M_NEED = 0xf3;
                    resp.push(0xfa);
                }
                0xe8 => {
                    M_NEED = 0xe8;
                    resp.push(0xfa);
                }
                0xe9 => {
                    // AUX_GET_SCALE: ACK, status, RAW resolution,
                    // RAW sample rate.
                    resp.extend([0xfa, M_STATUS, M_RES, M_RATE]);
                }
                0xe6 => {
                    M_STATUS &= !0x10;
                    resp.push(0xfa);
                }
                0xe7 => {
                    M_STATUS |= 0x10;
                    resp.push(0xfa);
                }
                0xea => {
                    M_STATUS &= !0x40;
                    resp.push(0xfa);
                }
                0xf4 => {
                    M_STATUS |= 0x20;
                    resp.push(0xfa);
                }
                0xf5 => {
                    M_STATUS &= !0x20;
                    resp.push(0xfa);
                }
                _ => resp.push(0xfe), // every unknown command: RESEND
            }
        }
        if NLEDGE < NLEDGER_MAX {
            let mut r = [0u8; 4];
            let n = resp.len().min(4);
            r[..n].copy_from_slice(&resp[..n]);
            LEDGER[NLEDGE] = (true, v, is_param, r, resp.len());
            NLEDGE += 1;
        }
    }
    resp
}

/// ps2_write_keyboard (QEMU ps2.c).
fn kbd_byte(v: u8) -> Vec<u8> {
    let mut resp: Vec<u8> = Vec::new();
    unsafe {
        let mut is_param = false;
        if K_NEED != 0 {
            match K_NEED {
                0xf0 => {
                    if v == 0 {
                        resp.extend([0xfa, 0x41]); // translate_table[2]
                    } else if (1..=3).contains(&v) {
                        K_SET = v;
                        resp.push(0xfa);
                    } else {
                        resp.push(0xfe);
                    }
                }
                _ => resp.push(0xfa), // ed/f3 params
            }
            K_NEED = 0;
            is_param = true;
        } else {
            match v {
                0x00 => resp.push(0xfa),
                0x05 => resp.push(0xfe),
                0xee => resp.push(0xee),
                0xf2 => resp.extend([0xfa, 0xab, if CTR & 0x40 != 0 { 0x41 } else { 0x83 }]),
                0xed | 0xf3 | 0xf0 | 0xfc => {
                    K_NEED = v;
                    resp.push(0xfa);
                }
                0xf4 | 0xf5 | 0xf6 | 0xfa => resp.push(0xfa),
                0xff => {
                    K_SET = 2;
                    resp.extend([0xfa, 0xaa]); // probe-out witness
                }
                _ => resp.push(0xfe),
            }
        }
        if NLEDGE < NLEDGER_MAX {
            let mut r = [0u8; 4];
            let n = resp.len().min(4);
            r[..n].copy_from_slice(&resp[..n]);
            LEDGER[NLEDGE] = (false, v, is_param, r, resp.len());
            NLEDGE += 1;
        }
    }
    resp
}

/// Drain every controller-enabled pending byte through the crate's
/// REAL delivery cores (the level-triggered IRQ model; see the
/// module docs).
fn pump() {
    loop {
        if q_len() == 0 {
            break;
        }
        let (_b, aux) = q_front();
        let consumed = unsafe {
            if aux {
                if !(IRQ12_REG && CTR & i8042::I8042_CTR_AUXINT != 0) {
                    break;
                }
                if AUX_TEST_MODE {
                    i8042::aux_test_irq::<EmuOps>()
                } else {
                    i8042::interrupt::<EmuOps>()
                }
            } else {
                if !(IRQ1_REG && CTR & i8042::I8042_CTR_KBDINT != 0) {
                    break;
                }
                i8042::interrupt::<EmuOps>()
            }
        };
        if !consumed {
            break; // never spin on an unconsumed byte
        }
    }
}

struct EmuOps;

fn now() -> u64 {
    unsafe { CLOCK }
}

impl ChipOps for EmuOps {
    fn inb(port: u16) -> u8 {
        match port {
            0x60 => q_pop(),
            0x64 => q_status(),
            _ => 0, // unassigned-IO posture
        }
    }

    fn outb(port: u16, v: u8) {
        unsafe {
            if port == 0x64 {
                match v {
                    0x20 => q_push(CTR, false), // RCTR (non-aux queue)
                    0x60 => PENDING_CTR = true,
                    0xaa => q_push(0x55, false), // controller selftest
                    0xa9 => q_push(0x00, false), // aux test: passes
                    0xa7 => CTR |= i8042::I8042_CTR_AUXDIS,
                    0xa8 => CTR &= !i8042::I8042_CTR_AUXDIS,
                    0xad => CTR |= i8042::I8042_CTR_KBDDIS,
                    0xae => CTR &= !i8042::I8042_CTR_KBDDIS,
                    0xd3 => LOOP_PREFIX = true,
                    0xd4 => AUX_PREFIX = true,
                    _ => {} // d1/d5/...: accepted silently (QEMU legs
                            // the era drivers never send here)
                }
                return;
            }
            if port != 0x60 {
                return; // 0x80 iodelay etc.
            }
            if PENDING_CTR {
                PENDING_CTR = false;
                CTR = v;
                wctr_record(v);
            } else if LOOP_PREFIX {
                LOOP_PREFIX = false;
                q_push(v, true); // D3 echo arrives with AUXDATA
                                 // (probe3: 5A/st3D)
            } else if AUX_PREFIX {
                AUX_PREFIX = false;
                for b in mouse_byte(v) {
                    q_push(b, true);
                }
            } else {
                for b in kbd_byte(v) {
                    q_push(b, false);
                }
            }
        }
    }

    fn irq_save() -> usize {
        0
    }
    fn irq_restore(_saved: usize) {}

    fn jiffies() -> u64 {
        now()
    }

    fn poll_wait() {
        unsafe { CLOCK += 1 };
        pump();
    }

    fn sleep_ms(ms: u64) {
        unsafe { CLOCK += ms };
        pump();
    }

    fn request_irq(irq: u32, aux_test: bool) -> i32 {
        unsafe {
            match irq {
                1 => IRQ1_REG = true,
                12 => {
                    IRQ12_REG = true;
                    AUX_TEST_MODE = aux_test;
                }
                _ => return -22,
            }
        }
        0
    }

    fn free_irq(irq: u32) {
        unsafe {
            match irq {
                1 => IRQ1_REG = false,
                12 => {
                    IRQ12_REG = false;
                    AUX_TEST_MODE = false;
                }
                _ => {}
            }
        }
    }
}

// =====================================================================
// The bus/driver descriptions (the payload's main.rs wiring will
// mirror these tables — C's atkbd_serio_ids (atkbd.c:1382-1402) and
// psmouse_serio_ids (psmouse-base.c:1733-1747), rows packed as
// [type, proto, id, extra]).
// =====================================================================

static SERIO_BUS: BusType = BusType {
    name: b"serio",
    dev_name: None,
    match_fn: Some(bus::serio_bus_match),
    probe: Some(i8042::serio_bus_probe::<EmuOps>),
    remove: None,
    driver_override: false,
};

static ATKBD_DRIVER: DriverType = DriverType {
    name: b"atkbd",
    bus: &SERIO_BUS,
    dd_probe: None,
    dd_remove: None,
    probe: None,
    remove: None,
    ids: &[
        &[0x01, 0xff, 0xff, 0xff], // SERIO_8042
        &[0x06, 0xff, 0xff, 0xff], // SERIO_8042_XL
        &[0x02, 0x22, 0xff, 0xff], // SERIO_RS232/SERIO_PS2SER
        &[0, 0, 0, 0],
    ],
    acpi_ids: None,
    suppress_bind_attrs: false,
};

static PSMOUSE_DRIVER: DriverType = DriverType {
    name: b"psmouse",
    bus: &SERIO_BUS,
    dd_probe: None,
    dd_remove: None,
    probe: None,
    remove: None,
    ids: &[
        &[0x01, 0xff, 0xff, 0xff], // SERIO_8042
        &[0x05, 0xff, 0xff, 0xff], // SERIO_PS_PSTHRU
        &[0, 0, 0, 0],
    ],
    acpi_ids: None,
    suppress_bind_attrs: false,
};

static mut INPUT_CORE: InputCore = InputCore::new();

struct World {
    tab: KobjectTable,
    _reg: BaseRegistry,
    model: DeviceModel,
    tree: ResourceTree,
    ioport_root: resource::Rid,
    iomem_root: resource::Rid,
}

impl World {
    fn new() -> Box<World> {
        let mut w = Box::new(World {
            tab: KobjectTable::NEW,
            _reg: BaseRegistry::NEW,
            model: DeviceModel::NEW,
            tree: ResourceTree::NEW,
            ioport_root: resource::NIL,
            iomem_root: resource::NIL,
        });
        DeviceModel::wire_owner(&mut w.tab, &mut w.model);
        assert_eq!(base::devices_init(&mut w.tab, &mut w._reg), 0);
        assert_eq!(base::buses_init(&mut w.tab, &mut w._reg), 0);
        assert_eq!(base::classes_init(&mut w.tab, &mut w._reg), 0);
        w.model.bind_registry(&w._reg, &w.tab);
        assert_eq!(platform_bus_init(&mut w.model, &mut w.tab), 0);
        // input_init's class leg (input.c subsys_initcall).
        assert_eq!(input::input_init(&mut w.model, &mut w.tab), 0);
        // The serio bus: registered + handed to the crate (the
        // bind_bus precedent), then the two driver identities bound
        // BEFORE driver_register (bus_add_driver's driver_attach
        // fires the connect legs INSIDE driver_register — the
        // bus::DrvSlot note).
        assert_eq!(bus_register(&mut w.model, &mut w.tab, &SERIO_BUS), 0);
        bus::bind_bus(&SERIO_BUS);
        // SAFETY: set-once boot-era bindings, before any driver use.
        unsafe {
            input::bind_input(&mut *core::ptr::addr_of_mut!(INPUT_CORE));
        }
        input::bind_jiffies(now);
        assert_eq!(
            i8042::bind_serio_driver(&ATKBD_DRIVER, bus::DrvTag::Atkbd),
            Ok(())
        );
        assert_eq!(
            i8042::bind_serio_driver(&PSMOUSE_DRIVER, bus::DrvTag::Psmouse),
            Ok(())
        );
        w.ioport_root = w.tree.new_resource(
            0,
            0xffff,
            b"PCI IO",
            resource::IORESOURCE_IO,
            resource::IORES_DESC_NONE,
        );
        w.iomem_root = w.tree.new_resource(
            0,
            u64::MAX,
            b"PCI mem",
            resource::IORESOURCE_MEM,
            resource::IORES_DESC_NONE,
        );
        w.tree.iomem_root = w.iomem_root;
        w
    }

    /// The golden's input0 (the F.10b Power Button — the era's one
    /// pre-existing input device; the golden numbering input1 =
    /// atkbd / input2 gap / input3 = mouse depends on it).
    fn power_button(&mut self) {
        let idx = input::devm_input_allocate_device(
            unsafe { &mut *core::ptr::addr_of_mut!(INPUT_CORE) },
            &mut self.model,
            &mut self.tab,
            NONE,
        )
        .unwrap();
        {
            let core = unsafe { &mut *core::ptr::addr_of_mut!(INPUT_CORE) };
            let d = &mut core.devs[idx];
            d.name[..12].copy_from_slice(b"Power Button");
            d.name_len = 12;
            input::input_set_capability(d, input::EV_KEY, input::KEY_POWER);
        }
        input::input_register_device(
            unsafe { &mut *core::ptr::addr_of_mut!(INPUT_CORE) },
            &mut self.model,
            &mut self.tab,
            idx,
        )
        .unwrap();
    }

    fn i8042_platform_dev(&mut self) -> base::model::Did {
        let (did, err) = platform_device_register(
            &mut self.model,
            &mut self.tab,
            &mut self.tree,
            self.iomem_root,
            self.ioport_root,
            &PlatformDeviceInit {
                pname: b"i8042",
                id: None,
        id_auto: false,
                parent: NONE,
                companion: None,
                res: &[],
            },
        );
        assert_eq!(err, 0);
        did
    }
}

fn input_events() -> Vec<(Vec<u8>, Vec<u8>)> {
    let core = unsafe { &*core::ptr::addr_of_mut!(INPUT_CORE) };
    (0..core.nevts)
        .map(|i| match core.events[i] {
            InputEvent::Registered {
                name,
                name_len,
                path,
                path_len,
            } => (name[..name_len].to_vec(), path[..path_len].to_vec()),
        })
        .collect()
}

fn ends_with(hay: &[u8], needle: &[u8]) -> bool {
    hay.len() >= needle.len() && &hay[hay.len() - needle.len()..] == needle
}

fn mouse_ledger() -> Vec<(u8, Vec<u8>)> {
    unsafe {
        (0..NLEDGE)
            .filter_map(|i| {
                let (aux, b, param, resp, n) = LEDGER[i];
                aux.then(|| {
                    let _ = param;
                    (b, resp[..n].to_vec())
                })
            })
            .collect()
    }
}

fn kbd_ledger() -> Vec<(u8, Vec<u8>)> {
    unsafe {
        (0..NLEDGE)
            .filter_map(|i| {
                let (aux, b, param, resp, n) = LEDGER[i];
                (!aux).then(|| {
                    let _ = param;
                    (b, resp[..n].to_vec())
                })
            })
            .collect()
    }
}

// =====================================================================
// The pure-table cells (no global state — safe alongside the
// sequence test).
// =====================================================================

#[test]
fn id_tables_match_the_pinned_c_rows() {
    let kbd_xl = bus::SerioId {
        ty: bus::SERIO_8042_XL,
        proto: 0,
        id: 0,
        extra: 0,
    };
    let aux = bus::SerioId {
        ty: bus::SERIO_8042,
        proto: 0,
        id: 0,
        extra: 0,
    };
    // atkbd matches both ports (8042 + 8042_XL rows); psmouse
    // matches only SERIO_8042 (no XL row — the golden asymmetry
    // that keeps the XLATE keyboard port keyboard-only).
    assert!(bus::serio_match_port(ATKBD_DRIVER.ids, &kbd_xl));
    assert!(bus::serio_match_port(ATKBD_DRIVER.ids, &aux));
    assert!(!bus::serio_match_port(PSMOUSE_DRIVER.ids, &kbd_xl));
    assert!(bus::serio_match_port(PSMOUSE_DRIVER.ids, &aux));
}

#[test]
fn serioname_format() {
    let mut b = [0u8; 14];
    assert_eq!(bus::format_serio_no(0, &mut b), b"serio0");
    assert_eq!(bus::format_serio_no(1, &mut b), b"serio1");
}

// =====================================================================
// The boot sequence.
// =====================================================================

#[test]
fn f11c_full_boot_sequence() {
    let w = World::new();
    // Box<World> -> stable borrows via raw (single-threaded).
    let w = Box::leak(w);
    w.power_button();
    let i8042_did = w.i8042_platform_dev();

    // ---------------- T1: controller ----------------
    assert_eq!(i8042::init_controller_check::<EmuOps>(), 0);
    assert_eq!(
        i8042::probe::<EmuOps>(&mut w.model, &mut w.tab, i8042_did),
        0
    );
    // SAFETY: the crate's module globals, host-side read-only asserts.
    let core = unsafe { &*core::ptr::addr_of!(i8042::I8042) };
    assert!(core.present);
    assert_eq!(core.initial_ctr, 0x61, "QEMU boot CTR (probe3)");
    assert_eq!(core.ctr, 0x43, "post-setup CTR (probe6/7)");
    assert!(!core.direct, "XLATE set -> not direct");
    assert!(!core.mux_present, "the a4-echo mux probe fails (probe7)");
    assert!(core.kbd_irq_registered && core.aux_irq_registered);
    // The golden CTR trajectory (design §2.2): 61 -> WCTR 70
    // (controller_init) -> 52 (enable aux) -> 70 (check_aux exit)
    // -> 52 (aux_enable) -> 43 (enable kbd). The a7/a8 toggle legs
    // flip AUXDIS in the HW without a WCTR (probe6/7 witnesses).
    assert_eq!(
        unsafe { &WCTR_TRAJ[..NWCTR] },
        &[0x70, 0x52, 0x70, 0x52, 0x43]
    );
    assert_eq!(unsafe { CTR }, 0x43);
    // No events on the healthy init (QEMU status 0x1C never trips
    // the keylock warning; mux absent; no failures).
    assert_eq!(core.nevts, 2, "only the two SerioPort prints");
    for (i, (name, irq)) in [
        (b"i8042 KBD port".to_vec(), 1u32),
        (b"i8042 AUX port".to_vec(), 12u32),
    ]
    .into_iter()
    .enumerate()
    {
        let I8042Event::SerioPort {
            name: n,
            name_len,
            irq: q,
        } = core.events[i]
        else {
            panic!("expected SerioPort at {i}");
        };
        assert_eq!(&n[..name_len], &name[..]);
        assert_eq!(q, irq);
    }
    // Port identity: AUX was CREATED first (setup_aux precedes
    // setup_kbd) but the KBD port must take serio0 — the C
    // register-time numbering (serio.c:665-670, golden paths).
    let kbd_idx = core.ports[i8042::I8042_KBD_PORT_NO].serio;
    let aux_idx = core.ports[i8042::I8042_AUX_PORT_NO].serio;
    assert_ne!(kbd_idx, aux_idx);
    assert_eq!(bus::serio_port(kbd_idx).unwrap().number, 0, "KBD = serio0");
    assert_eq!(bus::serio_port(aux_idx).unwrap().number, 1, "AUX = serio1");
    assert_eq!(
        bus::serio_port(kbd_idx).unwrap().id.ty,
        bus::SERIO_8042_XL,
        "XLATE ctr -> XL id"
    );
    assert_eq!(bus::serio_port(aux_idx).unwrap().id.ty, bus::SERIO_8042);
    use i8042::I8042Event;

    // ---------------- T2: atkbd binds KBD ----------------
    let (vid, err) = driver_register(&mut w.model, &mut w.tab, &ATKBD_DRIVER);
    assert_ne!(vid, NONE);
    assert_eq!(err, 0, "probe failures don't fail the registration");
    // The KBD port carries atkbd (driver_attach walk order: the
    // KBD port device was added first).
    assert_eq!(bus::drv_tag(kbd_idx), bus::DrvTag::Atkbd);

    let kbd = kbd_ledger();
    let cmds: Vec<u8> = kbd.iter().map(|(b, _)| *b).collect();
    assert_eq!(
        cmds,
        vec![0xff, 0xf2, 0xf5, 0xed, 0x00, 0xf3, 0x00, 0xf4],
        "the atkbd connect ledger (ff; f2; deactivate f5; reset_state ed+00 f3+00; activate f4)"
    );
    assert_eq!(
        kbd[0].1,
        vec![0xfa, 0xaa],
        "QEMU kbd reset (probe-out witness)"
    );
    assert_eq!(kbd[1].1, vec![0xfa, 0xab, 0x41], "translated kbd id @XLATE");
    // The KBD connect ends clean: no events.
    let ak = unsafe { &*core::ptr::addr_of!(atkbd::ATKBD) };
    let kbd_slot = ak.iter().position(|a| a.used).expect("atkbd slot");
    assert_eq!(ak[kbd_slot].id, 0xab41);
    assert!(ak[kbd_slot].translated);
    assert_eq!(unsafe { *core::ptr::addr_of!(atkbd::ATKBD_NEVTS) }, 0);

    // The doomed AUX attempt already ran inside driver_register:
    // the mouse answered f2 with 00 (non-keyboard id -> the
    // adjust-timeout fast fail -> -ENODEV). The AUX port must be
    // back UNBOUND with the input2 number consumed.
    assert_eq!(bus::drv_tag(aux_idx), bus::DrvTag::None);
    {
        let mouse_cmds: Vec<u8> = mouse_ledger().iter().map(|(b, _)| *b).collect();
        assert_eq!(
            mouse_cmds,
            vec![0xff, 0xf2],
            "the doomed attempt: kbd-style reset + GetID, then the id-table exit"
        );
    }
    // The serio_close CTR pair (design: port_close disable +
    // re-enable) — WCTR 41 then 43.
    assert_eq!(
        unsafe { &WCTR_TRAJ[..NWCTR] },
        &[0x70, 0x52, 0x70, 0x52, 0x43, 0x41, 0x43]
    );
    {
        let ic = unsafe { &*core::ptr::addr_of!(INPUT_CORE) };
        assert_eq!(
            ic.devs.iter().filter(|d| d.used).count(),
            2,
            "the doomed atkbd attempt left no live input device"
        );
    }

    let evs = input_events();
    assert_eq!(evs[1].0, b"AT Translated Set 2 keyboard");
    assert!(
        ends_with(&evs[1].1, b"/serio0/input/input1"),
        "path {}",
        String::from_utf8_lossy(&evs[1].1)
    );
    {
        let ic = unsafe { &*core::ptr::addr_of!(INPUT_CORE) };
        assert_eq!(ic.devs[1].bustype, input::BUS_I8042);
        assert_eq!(ic.devs[1].vendor, 0x0001);
        assert_eq!(ic.devs[1].product, 1, "translated -> product 1");
        assert_eq!(ic.devs[1].version, 0xab41);
    }
    assert!(
        unsafe { (*core::ptr::addr_of!(i8042::I8042)).ports[i8042::I8042_KBD_PORT_NO] }
            .driver_bound
    );

    // ---------------- T4: psmouse binds AUX ----------------
    q_clear(); // focus the mouse ledger on the psmouse era
    unsafe {
        NLEDGE = 0;
    }
    let (vid2, err2) = driver_register(&mut w.model, &mut w.tab, &PSMOUSE_DRIVER);
    assert_ne!(vid2, NONE);
    assert_eq!(err2, 0);
    assert_eq!(bus::drv_tag(aux_idx), bus::DrvTag::Psmouse);

    let m = mouse_ledger();
    let mcmds: Vec<u8> = m.iter().map(|(b, _)| *b).collect();
    // probe GETID + RESET_DIS, then the extensions ladder, the
    // IMEX machine and initialize/activate — the golden ladder's
    // command skeleton (per-protocol details are in the vendor
    // module cells' wire assertions below).
    assert_eq!(mcmds[0], 0xf2, "probe GetID");
    assert_eq!(m[0].1, vec![0xfa, 0x00]);
    assert_eq!(mcmds[1], 0xf6, "probe RESET_DIS");
    // The IMEX detection legs with the pinned answers — the full
    // GetID chronology of the C ladder (psmouse_extensions order
    // with the era's CONFIG_MOUSE_PS2 matrix): psmouse_probe, then
    // the unconditional thinking_detect (THINKPS, no config gate),
    // then im_explorer_detect's internal IMPS magic + final IMEX
    // GETID (QEMU's sticky detect machine answers 3 then 4).
    let id_answers: Vec<Vec<u8>> = m
        .iter()
        .filter(|(b, _)| *b == 0xf2)
        .map(|(_, r)| r.clone())
        .collect();
    assert_eq!(
        id_answers,
        vec![
            vec![0xfa, 0x00],
            vec![0xfa, 0x00],
            vec![0xfa, 0x03],
            vec![0xfa, 0x04]
        ],
        "GetID 00 (probe), 00 (thinking_detect fail), IMEX magic 200-100-80 -> 03, 200-200-80 -> 04"
    );
    // The ladder ENDED on IMEX: the tail is initialize (f3 100,
    // e8 03 — the C params table, NOT the probe's raw-200
    // shortcut) + scale11 + enable.
    let tail = &mcmds[mcmds.len() - 6..];
    assert_eq!(
        tail,
        &[0xf3, 0x64, 0xe8, 0x03, 0xe6, 0xf4],
        "tail[:6] == rate100, res-200 (e8 03 per psmouse-base.c:448), scale11"
    );
    // Vendor legs that MUST have run (and failed) on the wire:
    // synaptics GETINFO answered [fa, status, res, rate] with
    // param[1] != 0x47 -> -ENODEV; the trackpoint TP_COMMAND
    // (e1 ff) NAKs with FE and libps2's FE-retransmit produces the
    // second e1 — the C ladder never reaches the e2 READ_ID leg
    // (probe8's direct-e2 script predated the e1-prefixed C path).
    // synaptics_detect legs per synaptics.c:96-110 (4x SETRES 0 +
    // GETINFO; the same-shape cypress READ_CYPRESS_ID leg follows
    // later, so the FIRST such leg is the synaptics one): answer
    // [status, res, rate] with param[1] != 0x47 -> -ENODEV.
    let syn_leg = m
        .iter()
        .enumerate()
        .find(|(i, (b, _))| {
            *b == 0xe9
                && *i >= 8
                && (0..4).all(|k| m[i - 8 + 2 * k].0 == 0xe8 && m[i - 8 + 2 * k + 1].0 == 0x00)
        })
        .expect("synaptics detect legs (4x e8 00, e9) per synaptics.c:96-110");
    assert_eq!(
        syn_leg.1 .1,
        vec![0xfa, 0x00, 0x00, 0x14],
        "synaptics GETINFO [status, res, rate] -> param[1] != 0x47 -> -ENODEV"
    );
    let tp_e1: Vec<&Vec<u8>> = m
        .iter()
        .filter(|(b, _)| *b == 0xe1)
        .map(|(_, r)| r)
        .collect();
    assert_eq!(tp_e1.len(), 2, "e1 + the libps2 FE retransmit");
    assert!(
        tp_e1.iter().all(|r| **r == vec![0xfe]),
        "QEMU NAKs the trackpoint command"
    );
    assert!(!mcmds.contains(&0xe2), "the ladder dies at the e1 NAK");

    // Final functional state (independent of the log):
    let pm = unsafe { &*core::ptr::addr_of!(psmouse_base::PSMOUSE) };
    let slot = pm.iter().position(|p| p.used).expect("psmouse slot");
    assert_eq!(pm[slot].protocol, psmouse_base::Proto::Imex);
    assert_eq!(pm[slot].pktsize, 4);
    assert_eq!(pm[slot].state, psmouse_base::PSMOUSE_ACTIVATED);
    assert_eq!(
        &pm[slot].devname[..pm[slot].devname_len],
        b"ImExPS/2 Generic Explorer Mouse"
    );
    assert_eq!(
        unsafe { *core::ptr::addr_of!(psmouse_base::PSMOUSE_NEVTS) },
        0
    );
    // The QEMU-side device state after initialize+activate:
    assert_eq!(unsafe { M_RATE }, 100, "init rate");
    assert_eq!(unsafe { M_RES }, 3, "init resolution code");
    assert_eq!(unsafe { M_STATUS }, 0x20, "enabled, 1:1");
    assert_eq!(unsafe { M_TYPE }, 4, "sticky IMEX");

    let evs = input_events();
    let n = evs.len() - 1;
    assert_eq!(evs[n].0, b"ImExPS/2 Generic Explorer Mouse");
    assert!(
        ends_with(&evs[n].1, b"/serio1/input/input3"),
        "path {}",
        String::from_utf8_lossy(&evs[n].1)
    );
    {
        let ic = unsafe { &*core::ptr::addr_of!(INPUT_CORE) };
        // The devs[] SLOT index is crate-internal (the doomed
        // atkbd-AUX attempt's freed slot may be reused); the
        // observable contract is the input NUMBER (asserted via
        // the path above). Locate the device by name.
        let find = |nm: &[u8]| -> usize {
            ic.devs
                .iter()
                .position(|d| d.used && d.name_len == nm.len() && &d.name[..nm.len()] == nm)
                .expect("input device")
        };
        let midx = find(b"ImExPS/2 Generic Explorer Mouse");
        assert_eq!(ic.devs[midx].bustype, input::BUS_I8042);
        assert_eq!(ic.devs[midx].vendor, 0x0002);
        assert_eq!(ic.devs[midx].product, 6, "IMEX product 6");
    }
    assert!(
        unsafe { (*core::ptr::addr_of!(i8042::I8042)).ports[i8042::I8042_AUX_PORT_NO] }
            .driver_bound
    );

    // ---------------- T5: packet injection ----------------
    // IMEX 4-byte packet through the SHARED ISR core (the same
    // code path the live IRQ12 takes): [0x09, 1, 1, 0x00] -> the
    // full psmouse_process_byte report order (wheel/side buttons
    // then standard buttons then motion, then SYN).
    let ic = unsafe { &mut *core::ptr::addr_of_mut!(INPUT_CORE) };
    ic.last_flush_n = 0;
    for b in [0x09u8, 0x01, 0x01, 0x00] {
        q_push(b, true);
        pump();
    }
    {
        let ic = unsafe { &*core::ptr::addr_of!(INPUT_CORE) };
        let f = &ic.last_flush[..ic.last_flush_n];
        // psmouse_process_byte + the input core dispositions
        // (input.c:239-247,267): the zero-valued REL_WHEEL/BTN_SIDE/
        // BTN_EXTRA/BTN_MIDDLE/BTN_RIGHT reports all IGNORE (REL
        // value-gate; KEY slots already up), leaving the state
        // changes BTN_LEFT 1 plus the two REL motions.
        let want: &[(u32, u32, i32)] = &[
            (input::EV_KEY, input::BTN_LEFT, 1),
            (input::EV_REL, input::REL_X, 1),
            (input::EV_REL, input::REL_Y, -1),
        ];
        let got: Vec<(u32, u32, i32)> = f.iter().map(|v| (v.ev, v.code, v.value)).collect();
        assert_eq!(&got, want, "last_flush batch");
    }
    // Keyboard make/break through the same core (translated set-2
    // 0x1E/0x9E -> MSC_SCAN + KEY_A down/up + SYN per event).
    q_push(0x1e, false);
    pump();
    {
        let ic = unsafe { &*core::ptr::addr_of!(INPUT_CORE) };
        let got: Vec<(u32, u32, i32)> = ic
            .last_flush
            .iter()
            .take(ic.last_flush_n)
            .map(|v| (v.ev, v.code, v.value))
            .collect();
        assert_eq!(
            got,
            vec![
                (input::EV_MSC, 4 /* MSC_SCAN */, 0x1e),
                // atkbd.c:537-545: the Toshiba branch tests the KEY
                // STATE slot (dev->key) — the key is up, so the
                // make reports value 1 (and arms last/time).
                (input::EV_KEY, 30 /* KEY_A */, 1),
            ],
            "kbd make 0x1E"
        );
    }
    q_push(0x9e, false);
    pump();
    {
        let ic = unsafe { &*core::ptr::addr_of!(INPUT_CORE) };
        let got: Vec<(u32, u32, i32)> = ic
            .last_flush
            .iter()
            .take(ic.last_flush_n)
            .map(|v| (v.ev, v.code, v.value))
            .collect();
        assert_eq!(
            got,
            vec![
                // The translated break 0x9E takes the need_xlate mask
                // leg (atkbd.c:452-456): release bit extracted, so
                // MSC_SCAN carries the masked code 0x1E.
                (input::EV_MSC, 4 /* MSC_SCAN */, 0x1e),
                (input::EV_KEY, 30, 0),
            ],
            "kbd break 0x9E"
        );
    }
}
