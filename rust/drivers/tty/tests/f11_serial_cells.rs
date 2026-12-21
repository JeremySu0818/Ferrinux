//! F.11a host cells: the emulated-hardware contract of the
//! `drivers/tty` crate (design docs/design/f11-serial-8250.md §2-§4)
//! — the autoconfig register sequence against a QEMU-faithful 16550A
//! register file, the empty-port probe legs, the pnp-match
//! decision, and the FULL level-6 chain re-earning the golden pair
//! (banner + report) as EVENTS plus the live tree/device endstate.
//!
//! No payload here: the events/objects/state are asserted directly;
//! the byte-exact console rendering stays the payload f9c1-era
//! window checker (re-earned by the boot matrix).

use acpi_parse::resources::PnpRes;
use base::model::*;
use base::platform::{platform_bus_init, platform_device_register, PlatformDeviceInit};
use base::BaseRegistry;
use drivers_tty::serial8250_core::*;
use drivers_tty::serial8250_pnp::*;
use drivers_tty::serial8250_port::*;
use drivers_tty::serial_core::*;
use drivers_tty::tty_io;
use drivers_tty::tty_io::TtyCore;
use kobject::KobjectTable;
use pnp::{self, PnpDev};
use resource::ResourceTree;

// =====================================================================
// The emulated QEMU serial device (drivers-char/serial.c semantics
// as pinned by the design §3: IER bits 0-3 writable; DLAB-muxed
// offsets 0/1; IIR `0x01 | 0xC0` when FIFO enabled and idle, the
// THR-int arm when IER.THRI and LSR.THRE; LSR always THRE|TEMT;
// MSR reads 0 on the fixture's connector state; plain LCR/MCR/SCR;
// NO EFR — the mode-B "EFR" write lands in MCR (offset 4, NOT
// DLAB-muxed in QEMU) exactly as upstream's stray write does on the
// golden hardware).
// =====================================================================

const LSR_THRE_TEMT: u8 = 0x60;

struct Emu16550 {
    base: u16,
    dll: u8,
    dlm: u8,
    ier: u8,
    lcr: u8,
    mcr: u8,
    fifo_en: bool,
    scr: u8,
    /// every byte ever written to MCR (the loopback-leg order
    /// witness).
    mcr_writes: Vec<u8>,
}

impl Emu16550 {
    fn new(base: u16) -> Self {
        // QEMU serial_reset: IER/LCR/MCR/FCR 0, IIR-idle, LSR
        // THRE|TEMT, DLL/DLM 0 (0x0c/0 after baud init — irrelevant
        // to the probe).
        Emu16550 {
            base,
            dll: 0,
            dlm: 0,
            ier: 0,
            lcr: 0,
            mcr: 0,
            fifo_en: false,
            scr: 0,
            mcr_writes: Vec::new(),
        }
    }
    fn dlab(&self) -> bool {
        self.lcr & 0x80 != 0
    }
}

impl PortIo for Emu16550 {
    fn in8(&mut self, addr: u16) -> u8 {
        // Foreign addresses read 0 (QEMU unassigned-IO posture —
        // the isa-era probes against a single-port emu).
        let Some(off) = addr.checked_sub(self.base) else {
            return 0;
        };
        let off = match off {
            0..=7 => off,
            _ => return 0,
        };
        match off {
            0 => {
                if self.dlab() {
                    self.dll
                } else {
                    0 // RBR: no queued bytes
                }
            }
            1 => {
                if self.dlab() {
                    self.dlm
                } else {
                    self.ier & UART_IER_ALL_INTR
                }
            }
            2 => {
                // No modem/rx events ever; THR-int when armed
                // (LSR.THRE constant).
                let _base = self.base;
                let base: u8 = if self.fifo_en { 0xC0 } else { 0x00 };
                if self.ier & UART_IER_THRI != 0 && LSR_THRE_TEMT & 0x20 != 0 {
                    0x02 | base
                } else {
                    0x01 | base
                }
            }
            3 => self.lcr,
            4 => self.mcr,
            5 => LSR_THRE_TEMT,
            6 => 0, // fixture connector state (design §3)
            7 => self.scr,
            _ => 0,
        }
    }
    fn out8(&mut self, addr: u16, v: u8) {
        let Some(off) = addr.checked_sub(self.base) else {
            return;
        };
        let off = match off {
            0..=7 => off,
            _ => return,
        };
        match off {
            0 => {
                if self.dlab() {
                    self.dll = v;
                } // else: THR — xmit ignored (no console path)
            }
            1 => {
                if self.dlab() {
                    self.dlm = v;
                } else {
                    self.ier = v & UART_IER_ALL_INTR;
                }
            }
            2 => self.fifo_en = v & UART_FCR_ENABLE_FIFO != 0,
            3 => self.lcr = v,
            4 => {
                self.mcr = v & 0x1F;
                self.mcr_writes.push(v);
            }
            7 => self.scr = v,
            _ => {}
        }
    }
}

/// QEMU's unassigned-IO posture: every read returns 0.
struct EmuNull {
    mcr_writes: Vec<u8>,
}

impl PortIo for EmuNull {
    fn in8(&mut self, _addr: u16) -> u8 {
        0
    }
    fn out8(&mut self, addr: u16, v: u8) {
        if addr == 0x2F8 + 4 || addr == 0x2E8 + 4 || addr == 0x3E8 + 4 {
            self.mcr_writes.push(v);
        }
    }
}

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
        assert_eq!(tty_io::tty_class_init(&mut w.model, &mut w.tab), 0);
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

    /// A physical device (the pnp `00:03` stand-in): name only.
    fn phys_dev(&mut self, name: &[u8]) -> Did {
        let mut buf = [0u8; kobject::NAME_MAX];
        let l = name.len().min(kobject::NAME_MAX);
        buf[..l].copy_from_slice(&name[..l]);
        let did = self.model.device_initialize(
            &mut self.tab,
            &base::devcore::DeviceInit {
                name: Some(&buf[..l]),
                parent: NONE,
                bus: None,
                class: None,
                platform: None,
                has_release: false,
                id: 0,
                kobj_parent: kobject::NIL,
                offline: false,
                offline_disabled: false,
            },
        );
        assert_ne!(did, NONE);
        assert_eq!(self.model.device_add(&mut self.tab, did), 0);
        did
    }

    fn kids(&self, parent: resource::Rid) -> Vec<(u64, u64, u64, Vec<u8>)> {
        let mut out = Vec::new();
        let mut rid = self.tree.child(parent);
        while rid != resource::NIL {
            let sl = &self.tree.slots[rid as usize];
            out.push((sl.start, sl.end, sl.flags, self.tree.name(rid).to_vec()));
            rid = sl.sibling;
        }
        out
    }
}

fn blank_port(iobase: u64, irq: u32, flags: u64) -> Uart8250Port {
    let mut up = Uart8250Port::blank();
    up.port.iobase = iobase;
    up.port.irq = irq;
    up.port.flags = flags;
    up.port.uartclk = 1_843_200;
    up.port.iotype = UPIO_PORT;
    up.live = true;
    up
}

// =====================================================================
// §3 autoconfig contract cells
// =====================================================================

/// The LIVE COM1 probe: type 16550A + CAP_FIFO + the uart_config
/// merge + `fcr` 0x81 + the surviving IO|BUSY "serial" claim, and
/// the register endstate IER-restored / LCR-restored / MCR-restored
/// / FIFO-enabled (design §3 "Final LIVE register state").
#[test]
fn autoconfig_live_16550a_contract() {
    let mut w = World::new();
    let mut up = blank_port(0x3F8, 4, UPF_BOOT_AUTOCONF | UPF_SKIP_TEST | UPF_SHARE_IRQ);
    up.port.line = 0;
    let mut emu = Emu16550::new(0x3F8);
    serial8250_config_port(
        &mut up,
        UART_CONFIG_TYPE,
        &mut emu,
        &mut w.tree,
        w.ioport_root,
    )
    .expect("configure");
    assert_eq!(up.port.ty, PORT_16550A);
    assert_eq!(up.capabilities, UART_CAP_FIFO);
    assert_eq!(up.port.fifosize, 16);
    assert_eq!(up.tx_loadsz, 16);
    assert_eq!(up.fcr, UART_FCR_ENABLE_FIFO | UART_FCR_R_TRIG_10);
    // The claim survived, parent-type IO|BUSY (F.10c derivation).
    assert_eq!(
        w.kids(w.ioport_root),
        vec![(
            0x3F8,
            0x3FF,
            resource::IORESOURCE_IO | resource::IORESOURCE_BUSY,
            b"serial".to_vec()
        )]
    );
    // The hardware endstate.
    assert_eq!(emu.ier, 0); // clear_IER after the restore cycle
    assert_eq!(emu.lcr, 0); // save_lcr round-trip
    assert_eq!(emu.mcr, 0); // save_mcr restore (SUCCESS path)
    assert!(emu.fifo_en); // FCR left enabled + resets
    assert_eq!(emu.scr, 0); // untouched by the 16550A path
                            // MCR was written exactly twice, both 0: the `out(EFR, 0)` at
                            // offset 4 LANDS IN MCR on QEMU (offset 4 is NOT DLAB-muxed in
                            // the emulator — the design §3 "QEMU ignores the EFR write"
                            // note was wrong about the side effect; the golden is unaffected
                            // because save_mcr is taken FIRST and restored post-detect), and
                            // the second is the post-detect save_mcr restore. No loopback
                            // leg under SKIP_TEST.
    assert_eq!(emu.mcr_writes, vec![0u8, 0u8]);
}

/// The empty 0x2F8 (DFNS flags, SKIP_TEST): the IER-existence test
/// kills the probe (QEMU unassigned reads 0 ⇒ `scratch3 != ALL`),
/// the resource is claimed-then-RELEASED, fcr = uart_config[0] = 0,
/// and NOTHING reaches the modem/IIR legs (no MCR writes at all).
#[test]
fn autoconfig_empty_port_is_silent_and_releases() {
    let mut w = World::new();
    let mut up = blank_port(0x2F8, 3, UPF_BOOT_AUTOCONF | UPF_SKIP_TEST | UPF_AUTO_IRQ);
    up.port.line = 1;
    let mut emu = EmuNull {
        mcr_writes: Vec::new(),
    };
    serial8250_config_port(
        &mut up,
        UART_CONFIG_TYPE, // configure_port derives IRQ from AUTO_IRQ,
        // but the UNKNOWN gate suppresses it
        &mut emu,
        &mut w.tree,
        w.ioport_root,
    )
    .expect("configure");
    assert_eq!(up.port.ty, PORT_UNKNOWN);
    assert_eq!(up.fcr, 0);
    assert_eq!(up.port.region, resource::NIL);
    assert!(emu.mcr_writes.is_empty(), "IER gate must precede all legs");
    assert!(w.kids(w.ioport_root).is_empty(), "claim released");
}

/// The 0x2E8 slot (STD_COM4_FLAGS — NO SKIP_TEST) against a
/// register-real but connector-silent port: the IER test PASSES
/// (writable IER), the MSR loopback leg RUNS (the 0x1E write) and
/// FAILS (`MSR & 0xF0 = 0 != DCD|CTS`), restoring save_mcr, landing
/// on UNKNOWN with the region released.
#[test]
fn autoconfig_slot4_msr_loopback_leg() {
    let mut w = World::new();
    let mut up = blank_port(0x2E8, 3, UPF_BOOT_AUTOCONF | UPF_AUTO_IRQ);
    up.port.line = 3;
    let mut emu = Emu16550::new(0x2E8);
    serial8250_config_port(
        &mut up,
        UART_CONFIG_TYPE,
        &mut emu,
        &mut w.tree,
        w.ioport_root,
    )
    .expect("configure");
    assert_eq!(up.port.ty, PORT_UNKNOWN);
    assert_eq!(up.fcr, 0);
    assert_eq!(up.port.region, resource::NIL);
    // Loopback write then the :1161 restore — and NOTHING after
    // (the ICR/FCR legs never run).
    assert_eq!(
        emu.mcr_writes,
        vec![UART_MCR_LOOP | UART_MCR_OUT2 | UART_MCR_RTS, 0]
    );
    assert!(!emu.fifo_en); // the FCR leg never ran
    assert!(w.kids(w.ioport_root).is_empty());
}

/// The `UART_CONFIG_IRQ` reachability sentinel: with a LIVE type
/// and the flag, `autoconfig_irq` (provably unreachable on the
/// family) fails LOUD, never silently skips.
#[test]
fn autoconfig_irq_leg_fails_loud_when_reached() {
    let mut w = World::new();
    let mut up = blank_port(0x3F8, 4, UPF_BOOT_AUTOCONF | UPF_SKIP_TEST);
    let mut emu = Emu16550::new(0x3F8);
    let e = serial8250_config_port(
        &mut up,
        UART_CONFIG_TYPE | UART_CONFIG_IRQ,
        &mut emu,
        &mut w.tree,
        w.ioport_root,
    );
    match e {
        Err(drivers_tty::TtyErr::AutoIrqLeg) => {}
        other => panic!("expected AutoIrqLeg, got {other:?}"),
    }
}

// =====================================================================
// §2 step 4: the pnp id-table decision
// =====================================================================

fn fake_pnp_dev(did: u32, id: &[u8; 7], io: Option<(u64, u64)>, gsi: Option<u32>) -> PnpDev {
    let mut d = PnpDev {
        name: [0; 16],
        name_len: 0,
        number: 3,
        active: true,
        capabilities: pnp::PNP_READ,
        ids: [[0; 8]; 4],
        id_lens: [0; 4],
        nids: 0,
        res: [PnpRes {
            kind: acpi_parse::resources::PnpResKind::Bus,
            start: 0,
            end: 0,
            gsi: 0,
            trig: 0,
            pol: 0,
            share: 0,
            disabled: false,
        }; 16],
        nres: 0,
        did,
        status: pnp::PNP_READY,
        driver_bound: false,
        drvdata: -1,
    };
    d.ids[0][..7].copy_from_slice(id);
    d.id_lens[0] = 7;
    d.nids = 1;
    if let Some((s, e)) = io {
        d.res[0].kind = acpi_parse::resources::PnpResKind::Io;
        d.res[0].start = s;
        d.res[0].end = e;
        d.nres = 1;
    }
    if let Some(g) = gsi {
        let i = d.nres;
        d.res[i].kind = acpi_parse::resources::PnpResKind::Irq;
        d.res[i].gsi = g;
        d.nres += 1;
    }
    d
}

/// The fixture family's table decision: ONLY `PNP0501` matches
/// (driver_data 0); the KBD/MOU/LPT1 ids MISS; the `PNP050X`
/// wildcard rows (`'X'` arms) must NOT capture PNP0303/PNP0f13.
#[test]
fn pnp_id_table_fixture_decision() {
    let com1 = fake_pnp_dev(1, b"PNP0501", Some((0x3F8, 0x3FF)), Some(4));
    let idx = pnp::match_device(PNP_DEV_TABLE, &com1).expect("PNP0501 matches");
    assert_eq!(PNP_DEV_TABLE[idx].1, 0, "no UNKNOWN_DEV/CIR_PORT");
    assert_eq!(PNP_DEV_TABLE[idx].0, b"PNP0501");

    for miss in [b"PNP0303", b"PNP0f13", b"PNP0400", b"PNP0C0C"] {
        let d = fake_pnp_dev(2, miss, None, None);
        assert!(
            pnp::match_device(PNP_DEV_TABLE, &d).is_none(),
            "{miss:?} must miss"
        );
    }
}

// =====================================================================
// §2 full level-6 chain: the golden pair as events + endstate
// =====================================================================

/// The complete `serial8250_init` window (head → pnp probe → tail):
/// the banner event (4/enabled), the pnp match+attach+probe chain
/// onto ISA slot 0 (the "00:03"-owned 16550A), the report event
/// byte-fields of golden L310, the isa slots 1-3 going SILENT after
/// their failed probes, the surviving ioport claim, the ttyS0
/// device parenting, and the pnp state (ATTACHED, PNP_CONSOLE,
/// drvdata line).
#[test]
fn serial_chain_reearns_golden_pair() {
    let mut w = World::new();
    let mut core = U8250Core::new();
    let mut drv = UartDriver::new();
    drv.cons_line = 0;
    drv.console_registered = true; // golden L122 era
    let mut tty = TtyCore::new();
    let mut events: Vec<SerialEvent> = Vec::new();

    // ---- head (isa init, banner, uart_register_driver) ----------
    {
        let ev = &mut events;
        serial8250_init_head(
            &mut core,
            &mut drv,
            &mut tty,
            &mut w.model,
            &mut w.tab,
            &mut |e| ev.push(e),
        )
        .expect("init head");
    }
    assert_eq!(events.len(), 1);
    match events[0] {
        SerialEvent::Banner {
            ports,
            sharing: true,
        } => assert_eq!(ports, 4),
        _ => panic!("banner first"),
    }
    // DFNS seeding.
    assert_eq!(core.ports[0].port.iobase, 0x3F8);
    assert_eq!(core.ports[3].port.flags, UPF_BOOT_AUTOCONF | UPF_AUTO_IRQ);
    assert_eq!(
        core.ports[1].port.flags,
        UPF_BOOT_AUTOCONF | UPF_SKIP_TEST | UPF_AUTO_IRQ
    );
    for i in 0..4 {
        assert_eq!(core.ports[i].port.uartclk, 1_843_200);
    }

    // ---- the pnp device (00:03) + match + attach -----------------
    let did = w.phys_dev(b"00:03");
    let mut pnpdev = fake_pnp_dev(did, b"PNP0501", Some((0x3F8, 0x3FF)), Some(4));
    assert!(pnp::pnp_bus_match(PNP_DEV_TABLE, &pnpdev));
    let idx = pnp::match_device(PNP_DEV_TABLE, &pnpdev).unwrap();
    assert_eq!(pnp::pnp_device_attach(&mut pnpdev), 0);
    assert_eq!(pnpdev.status, pnp::PNP_ATTACHED);

    // ---- the probe (LIVE emulated COM1) --------------------------
    let mut emu = Emu16550::new(0x3F8);
    {
        let ev = &mut events;
        let line = serial_pnp_probe(
            &mut core,
            &mut drv,
            &mut tty,
            &mut w.model,
            &mut w.tab,
            &mut w.tree,
            w.ioport_root,
            &mut pnpdev,
            PNP_DEV_TABLE[idx].1,
            &mut emu,
            &mut |e| ev.push(e),
        )
        .expect("pnp probe");
        assert_eq!(line, 0, "matched ISA slot 0");
    }
    pnpdev.driver_bound = true; // pnp_device_probe :108-111 (payload glue)
    assert_eq!(events.len(), 2);
    match &events[1] {
        SerialEvent::Report {
            dev_name,
            dlen,
            name,
            nlen,
            iotype,
            iobase,
            irq,
            base_baud,
            ty_name,
            tlen,
        } => {
            assert_eq!(&dev_name[..*dlen as usize], b"00:03");
            assert_eq!(&name[..*nlen as usize], b"ttyS0");
            assert_eq!(*iotype, UPIO_PORT);
            assert_eq!(*iobase, 0x3F8);
            assert_eq!(*irq, 4);
            assert_eq!(*base_baud, 115200);
            assert_eq!(&ty_name[..*tlen as usize], b"16550A");
        }
        _ => panic!("report event"),
    }

    // Slot 0 state (the design §4 endstate gate fields).
    let p0 = &core.ports[0].port;
    assert_eq!(p0.ty, PORT_16550A);
    assert_eq!(p0.uartclk, 1_843_200);
    assert_eq!(p0.irq, 4);
    assert_eq!(p0.iobase, 0x3F8);
    assert_eq!(p0.fifosize, 16);
    assert_eq!(core.ports[0].capabilities, UART_CAP_FIFO);
    assert_eq!(p0.dev, did);
    assert_eq!(p0.name_str(), b"ttyS0");
    assert_eq!(p0.minor, 64);
    assert_eq!(p0.minor, REG_MINOR + p0.line);
    assert!(p0.cons);
    assert!(p0.ctrl_dev && p0.port_dev);
    assert_eq!(p0.flags & UPF_DEAD, 0, "registration completed");
    assert_eq!(drv.state[0].line, 0);
    assert_eq!(drv.state[0].refcount, 1);
    assert_eq!(drv.state[0].pm_state, UART_PM_STATE_ON);
    assert!(drv.state[0].console);
    // set_mctrl(port, 0) with up->mcr 0 ⇒ the LIVE MCR byte is 0
    // (design §2 step 7 correction).
    assert_eq!(p0.mctrl & !TIOCM_DTR, 0);
    assert_eq!(emu.mcr, 0);
    assert!(emu.fifo_en);
    assert_eq!(pnpdev.capabilities & pnp::PNP_CONSOLE, pnp::PNP_CONSOLE);
    assert_eq!(pnpdev.drvdata, 0);

    // The tty driver + the ttyS0 class device.
    assert!(tty.drv[0].registered);
    assert_eq!(tty.drv[0].name_str(), b"ttyS");
    assert_eq!(tty.drv[0].major, 5);
    assert_eq!(tty.drv[0].minor_start, 64);
    let tty_dev = p0.tty_dev;
    assert_ne!(tty_dev, NONE);
    {
        let nm = w.tab.name(w.model.dev_kobj(tty_dev));
        assert_eq!(nm, b"ttyS0");
    }

    // The serial claim is the ONLY ioport child.
    assert_eq!(
        w.kids(w.ioport_root),
        vec![(
            0x3F8,
            0x3FF,
            resource::IORESOURCE_IO | resource::IORESOURCE_BUSY,
            b"serial".to_vec()
        )]
    );

    // ---- the tail: legacy platform device + isa slots ------------
    // `platform_device_alloc("serial8250", PLAT8250_DEV_LEGACY)`:
    // the C `id = -1` composes the name WITHOUT a suffix
    // (platform.c:786-812) — the base model's `id: None` arm is the
    // exact same shape (the -1 lives in the model only as the
    // no-suffix rule; PLAT8250_DEV_LEGACY stays the doc-pinned C
    // constant).
    let (isa_did, err) = platform_device_register(
        &mut w.model,
        &mut w.tab,
        &mut w.tree,
        w.iomem_root,
        w.ioport_root,
        &PlatformDeviceInit {
            pname: b"serial8250",
            id: None,
        id_auto: false,
            parent: NONE,
            companion: None,
            res: &[],
        },
    );
    assert_eq!(err, 0);
    core.isa_devs = isa_did;
    {
        let ev = &mut events;
        serial8250_init_tail(
            &mut core,
            &mut drv,
            &mut tty,
            &mut w.model,
            &mut w.tab,
            &mut w.tree,
            w.ioport_root,
            &mut emu, // (only ever touched at 0x2f8/0x3e8/0x2e8 —
            // the emu ignores foreign addrs)
            &mut |e| ev.push(e),
        )
        .expect("init tail");
    }
    // The isa probes produced NO events (the golden's silence).
    assert_eq!(events.len(), 2);
    for i in 1..4 {
        assert_eq!(core.ports[i].port.ty, PORT_UNKNOWN);
        assert_eq!(core.ports[i].port.dev, isa_did);
        assert_eq!(core.ports[i].port.region, resource::NIL);
        assert_eq!(drv.state[i].line, i as u32, "linked");
        assert_eq!(drv.state[i].pm_state, UART_PM_STATE_UNDEFINED);
    }
    // Slot 0's claim survived untouched; nothing else claimed.
    assert_eq!(
        w.kids(w.ioport_root),
        vec![(
            0x3F8,
            0x3FF,
            resource::IORESOURCE_IO | resource::IORESOURCE_BUSY,
            b"serial".to_vec()
        )]
    );
    // The tty core carries exactly the one registered driver and
    // the ONE tty device (DYNAMIC_DEV: no per-minor creations at
    // register time).
    assert_eq!(tty.drv.iter().filter(|d| d.registered).count(), 1);
}
