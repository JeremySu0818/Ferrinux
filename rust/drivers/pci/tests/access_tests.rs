// Host differential cells for the F.9b-1 access layer. Every
// expectation is derived from the pinned v7.3.9 source cited at the
// leg (arch/x86/pci/{direct,mmconfig-shared,mmconfig_64}.c line
// numbers line-verified 2026-12-19). The PciIo backend is an
// EMULATOR (CF8/CFB/CFA registers + a conf1 config array); the
// ResourceTree is REAL (crate `resource`).
use pci::direct;
use pci::*;
use resource::ResourceTree;
use std::cell::Cell;

thread_local! {
    static CF8: Cell<u32> = const { Cell::new(0) };
    static CFB: Cell<u8> = const { Cell::new(0) };
    static CFA: Cell<u8> = const { Cell::new(0) };
    /// conf1 accesses performed (sanity-loop proof).
    static CONFR: Cell<u32> = const { Cell::new(0) };
    /// when true, CF8 reads return 0 (type-1 loopback broken).
    static CF8_BROKEN: Cell<bool> = const { Cell::new(false) };
    /// config space [devfn][reg], default all-ones (absent).
    static CONF: Cell<(*mut u8, usize)> = const { Cell::new((std::ptr::null_mut(), 0)) };
}

fn conf_put(devfn: usize, reg: usize, val: u32, len: usize) {
    CONF.with(|c| {
        let (p, n) = c.get();
        assert!(!p.is_null(), "config array not installed");
        unsafe {
            let base = devfn * 256 + reg;
            assert!(base + len <= n);
            for i in 0..len {
                *p.add(base + i) = ((val >> (8 * i)) & 0xff) as u8;
            }
        }
    });
}

fn conf_read_raw(devfn: usize, reg: usize, len: usize) -> u32 {
    CONF.with(|c| {
        let (p, n) = c.get();
        if p.is_null() || devfn * 256 + reg + len > n {
            return 0xffff_ffff;
        }
        unsafe {
            let mut v = 0u32;
            for i in (0..len).rev() {
                v = (v << 8) | *p.add(devfn * 256 + reg + i) as u32;
            }
            v
        }
    })
}

fn install_conf() {
    let mut v = vec![0xffu8; 256 * 256];
    v.fill(0xff);
    let ptr = v.as_mut_ptr();
    let n = v.len();
    CONF.with(|c| c.set((ptr, n)));
    std::mem::forget(v); // thread-local lifetime; leaked per test thread (test-only)
}

fn emu_in(port: u16, len: u8) -> u32 {
    CONFR.with(|x| x.set(x.get() + 1));
    match port {
        0xCF8 if len == 4 => CF8.with(|c| {
            if CF8_BROKEN.with(|b| b.get()) {
                0
            } else {
                c.get()
            }
        }),
        0xCF8 => CF8.with(|c| c.get() & 0xff) & 0xff,
        0xCFA => CFA.with(|c| c.get() as u32),
        0xCFB => CFB.with(|c| c.get() as u32),
        0xCFC..=0xCFF => {
            // conf1 data: only meaningful when CF8 enable set.
            let cf8 = CF8.with(|c| c.get());
            if cf8 & 0x8000_0000 == 0 {
                0xffff_ffff
            } else {
                let devfn = ((cf8 >> 8) & 0xffff) as usize;
                let creg = (cf8 & 0xfc) as usize + (port - 0xCFC) as usize;
                conf_read_raw(devfn, creg, len as usize)
            }
        }
        // conf2 data space (and everything else): absent devices.
        _ => 0xffff_ffff,
    }
}

fn emu_out(port: u16, len: u8, val: u32) {
    match port {
        0xCF8 if len == 4 => CF8.with(|c| c.set(val)),
        0xCF8 => CF8.with(|c| c.set((c.get() & !0xff) | (val & 0xff))),
        0xCFA => CFA.with(|c| c.set(val as u8)),
        0xCFB => CFB.with(|c| c.set(val as u8)),
        _ => {}
    }
}

fn io() -> PciIo {
    PciIo {
        rin: emu_in,
        rout: emu_out,
    }
}

/// thread-pool threads are reused across tests -> fresh emulator
/// state per test.
fn reset_emu() {
    CF8.with(|c| c.set(0));
    CFB.with(|c| c.set(0));
    CFA.with(|c| c.set(0));
    CONFR.with(|x| x.set(0));
    CF8_BROKEN.with(|b| b.set(false));
}

/// Install a q35-like bus 0: slot 0 = 8086:29c0 class 0x0600.
fn q35_bus0() {
    install_conf();
    conf_put(0, 0x00, 0x29c0_8086, 4);
    conf_put(0, 0x0e, 0x0000_0600, 3); // class 0x060000 bytes
}

fn ioport_root(t: &mut ResourceTree) -> resource::Rid {
    // resource.c:35-40 ioport_resource: "PCI IO" [0, 0xffff] IO.
    t.new_resource(
        0,
        0xffff,
        b"PCI IO",
        resource::IORESOURCE_IO,
        resource::IORES_DESC_NONE,
    )
}

fn io_children(t: &ResourceTree, root: resource::Rid) -> Vec<(u64, u64, Vec<u8>)> {
    let mut v = Vec::new();
    let mut c = t.child(root);
    while c != resource::NIL {
        v.push((
            t.slot(c).unwrap().start,
            t.slot(c).unwrap().end,
            t.name(c).to_vec(),
        ));
        c = t.sibling(c);
    }
    v
}

/// direct.c:17-18 — PCI_CONF1_ADDRESS bit layout (slot<<11|func<<8,
/// reg & 0xfc, the enable bit).
#[test]
fn conf1_address_layout() {
    reset_emu();
    assert_eq!(direct::conf1_address(0, 0, 0), 0x8000_0000);
    assert_eq!(direct::conf1_address(1, 0, 0), 0x8001_0000);
    assert_eq!(direct::conf1_address(0, 8, 0), 0x8000_0800); // slot 1 << 11
    assert_eq!(direct::conf1_address(0, 1, 0), 0x8000_0100); // fn 1 << 8
    assert_eq!(direct::conf1_address(0, 0, 0xfd), 0x8000_00fc); // reg & 0xfc
    assert_eq!(
        direct::conf1_address(0xff, 0xff, 0xff),
        0x80ff_fffc,
        "reg & 0xfc"
    );
}

/// direct.c:24-28 — the guards fill !0 and touch NO ports.
#[test]
fn conf1_guards() {
    reset_emu();
    let io = io();
    CONFR.with(|x| x.set(0));
    for (seg, bus, devfn, reg) in [
        (1u32, 0u32, 0u32, 0u32),
        (0, 256, 0, 0),
        (0, 0, 256, 0),
        (0, 0, 0, 4096),
    ] {
        let (rc, v) = direct::conf1_read(&io, seg, bus, devfn, reg, 4);
        assert_eq!(rc, -22, ":24-26 -EINVAL");
        assert_eq!(v, u32::MAX, ":27 *value = -1");
    }
    assert_eq!(CONFR.with(|x| x.get()), 0, "no port traffic on guards");
    assert_eq!(direct::conf1_write(&io, 1, 0, 0, 0, 4, 0), -22);
}

/// direct.c:31-44 — the len-1/2/4 data-port offsets (reg&3, reg&2).
#[test]
fn conf1_len_dispatch() {
    reset_emu();
    q35_bus0();
    CF8.with(|c| c.set(0));
    let io = io();
    let (_, v) = direct::conf1_read(&io, 0, 0, 0, 0x00, 4);
    assert_eq!(v, 0x29c0_8086);
    let (_, v) = direct::conf1_read(&io, 0, 0, 0, 0x02, 2);
    assert_eq!(v, 0x29c0, "inw(0xCFC + (reg & 2)) :36");
    let (_, v) = direct::conf1_read(&io, 0, 0, 0, 0x03, 1);
    assert_eq!(v, 0x29, "inb(0xCFC + (reg & 3)) :33");
    // the slot/func split survives the entry write:
    let (rc, v) = direct::conf1_read(&io, 0, 0, 0x11, 0, 4); // bus0 slot2 fn1
    assert_eq!(rc, 0);
    assert_eq!(v, 0xffff_ffff, "absent device reads ones");
}

/// direct.c:95-137 — conf2 legs: reg>255 -EINVAL, dev&0x10 ->
/// PCIBIOS_DEVICE_NOT_FOUND (0x86), the CF8=0xF0|fn<<1 / CFA=bus
/// addressing + the outb(0, CF8) restore.
#[test]
fn conf2_legs() {
    reset_emu();
    install_conf();
    let io = io();
    assert_eq!(direct::conf2_read(&io, 0, 0, 0, 256, 4).0, -22, ":103-106");
    let (rc, _) = direct::conf2_read(&io, 0, 0, 0x90, 0, 4); // dev 18
    assert_eq!(rc, PCIBIOS_DEVICE_NOT_FOUND, ":115-116");
    let (rc, v) = direct::conf2_read(&io, 0, 5, 0x01, 0x04, 4);
    assert_eq!(rc, 0);
    assert_eq!(v, 0xffff_ffff, "conf2 data space absent -> ones");
    assert_eq!(CF8.with(|c| c.get()) & 0xff, 0, ":133 outb(0, 0xCF8)");
}

/// direct.c:197-224 — sanity legs: NO_CHECKS short-circuit,
/// year>=2001 short-circuit WITHOUT reads, the q35 class hit at
/// devfn 0 for year<2001, the exhausted loop -> false.
#[test]
fn sanity_check_legs() {
    reset_emu();
    let t = PciTable::NEW;
    q35_bus0();

    let mut t2 = PciTable::NEW;
    t2.pci_probe |= PCI_NO_CHECKS;
    CONFR.with(|x| x.set(0));
    assert!(
        pci::direct::pci_sanity_check(&t2, &io(), false, -1),
        ":200-201"
    );
    assert_eq!(CONFR.with(|x| x.get()), 0);

    CONFR.with(|x| x.set(0));
    assert!(
        pci::direct::pci_sanity_check(&t, &io(), false, 2014),
        ":204-205"
    );
    assert_eq!(
        CONFR.with(|x| x.get()),
        0,
        "new-BIOS short-circuit reads nothing"
    );

    let before = CONFR.with(|x| x.get());
    assert!(
        pci::direct::pci_sanity_check(&t, &io(), false, -1),
        "q35 class 0x0600 at devfn 0 (:207-212)"
    );
    assert_eq!(
        CONFR.with(|x| x.get()) - before,
        1,
        "hit on the FIRST devfn"
    );

    install_conf(); // all ones
    let before = CONFR.with(|x| x.get());
    assert!(
        !pci::direct::pci_sanity_check(&t, &io(), false, -1),
        "exhausted loop -> false (:222-223, DBG silent)"
    );
    assert_eq!(CONFR.with(|x| x.get()) - before, 0x200, "512 reads");
}

/// direct.c:283-313 — the type-1 SUCCESS leg: the REAL conf1
/// resource lands on the ioport root; direct_init then prints +
/// selects (no ext line: PCI_HAS_IO_ECS unset, :274-276).
#[test]
fn direct_probe_type1_success() {
    reset_emu();
    let io = io();
    q35_bus0();
    let mut t = PciTable::NEW;
    let mut tree = ResourceTree::NEW;
    let root = ioport_root(&mut tree);

    let typ = direct::pci_direct_probe(&mut t, &io, root, &mut tree, -1);
    assert_eq!(typ, 1, ":293");
    assert_eq!(t.raw_pci_ops, RawOps::Conf1, ":291");
    assert!(t.port_cf9_safe, ":292");
    assert_eq!(
        io_children(&tree, root),
        vec![(0xCF8, 0xCFF, b"PCI conf1".to_vec())],
        ":287 request_region(0xCF8, 8, \"PCI conf1\")"
    );

    direct::pci_direct_init(&mut t, typ);
    let prints: Vec<_> = t
        .prints()
        .iter()
        .take(t.nprints())
        .map(|p| match p.unwrap() {
            PciPrint::DirectInitType(x) => x,
            _ => panic!("unexpected print"),
        })
        .collect();
    assert_eq!(prints, vec![1], ":267-268");
    assert_eq!(
        t.nprints(),
        1,
        ":274-276 no extended-access line (no PCI_HAS_IO_ECS)"
    );
    tree.take_events();
    assert_eq!(t.events(), 0);
}

/// direct.c:295-313 — the type-1 FAIL leg (CF8 loopback broken):
/// conf1 region RELEASED, conf2 regions requested and (type2 also
/// failing) all released — the ioport tree is left empty.
#[test]
fn direct_probe_falls_through_to_zero() {
    reset_emu();
    let io = io();
    q35_bus0();
    CF8_BROKEN.with(|b| b.set(true));
    let mut t = PciTable::NEW;
    let mut tree = ResourceTree::NEW;
    let root = ioport_root(&mut tree);

    let typ = direct::pci_direct_probe(&mut t, &io, root, &mut tree, -1);
    assert_eq!(typ, 0, ":313 return 0");
    assert_eq!(t.raw_pci_ops, RawOps::None);
    assert_eq!(
        io_children(&tree, root),
        vec![],
        ":295/:311-312 all released"
    );

    // direct_init(0) prints nothing (:266).
    direct::pci_direct_init(&mut t, 0);
    assert_eq!(t.nprints(), 0);
    CF8_BROKEN.with(|b| b.set(false));
}

/// mmconfig-shared.c:75-141 — sorted inserts + the per-add print.
#[test]
fn mmcfg_sorted_add_prints() {
    reset_emu();
    let mut t = PciTable::NEW;
    t.pci_mmconfig_add(1, 10, 20, 0x2000_0000);
    t.pci_mmconfig_add(0, 0, 255, 0xb000_0000);
    t.pci_mmconfig_add(0, 16, 31, 0xc000_0000);
    let order: Vec<(u16, u8)> = t
        .regions
        .iter()
        .filter(|r| r.used)
        .map(|r| (r.segment, r.start_bus))
        .collect();
    assert_eq!(order, vec![(0, 0), (0, 16), (1, 10)], ":127-141 sorted");
    // res math :89-90:
    let r = &t.regions[0];
    assert_eq!(
        (r.segment, r.res_start, r.res_end),
        (0, 0xb000_0000, 0xbfff_ffff)
    );
    let r = &t.regions[1];
    assert_eq!(
        (r.segment, r.res_start, r.res_end),
        (0, 0xc100_0000, 0xc1ff_ffff),
        "base + bus<<20 (start), base + (end+1)<<20 - 1"
    );
    let r = &t.regions[2];
    assert_eq!((r.segment, r.res_start), (1, 0x2000_0000 + (10u64 << 20)));
    assert_eq!(t.nprints(), 3, ":113 EcamAdded per add");
    match t.prints()[0].unwrap() {
        PciPrint::EcamAdded(s) => {
            assert_eq!(
                (s.segment, s.start_bus, s.end_bus, s.address),
                (1, 10, 20, 0x2000_0000)
            );
        }
        _ => panic!(),
    }
}

/// mmconfig-shared.c:467-513 — the q35 happy leg: 256 MiB fully
/// E820-reserved -> NO shrink, print "reserved as E820 entry".
#[test]
fn is_mmconf_reserved_q35_happy() {
    reset_emu();
    let mut t = PciTable::NEW;
    t.pci_mmconfig_add(0, 0, 255, 0xb000_0000);
    t.clear_prints();
    let e820: fn(u64, u64) -> bool = |s, e| s >= 0xb000_0000 && e <= 0xc000_0000;
    let m = ReservedMethod::E820Entry;
    assert!(
        pci::mmcfg::is_mmconf_reserved(&mut t, 0, e820, m),
        ":484 pass (size == old_size)"
    );
    assert_eq!(t.nprints(), 1);
    match t.prints()[0].unwrap() {
        PciPrint::EcamReservedAs(sp, meth) => {
            assert_eq!(meth, ReservedMethod::E820Entry, ":540 method string");
            assert_eq!(
                (sp.res_start, sp.res_end),
                (0xb000_0000, 0xbfff_ffff),
                "no shrink"
            );
        }
        _ => panic!(),
    }
    assert_eq!(t.regions[0].end_bus, 255, ":493 leg skipped");
}

// Thin wrappers reaching the crate fns (module-level fns are pub in
// `pci::mmcfg`; kept explicit for clarity).
fn is_mmconf_reserved_pub(t: &mut PciTable, i: usize, f: fn(u64, u64) -> bool) -> bool {
    pci::mmcfg::is_mmconf_reserved(t, i, f, ReservedMethod::E820Entry)
}

/// mmconfig-shared.c:477-486 — the shrink walk: an 8 MiB E820
/// window under a 256 MiB region shrinks to the 16 MiB floor, the
/// end_bus/res rewrite fires (:493-508).
#[test]
fn is_mmconf_reserved_shrink() {
    reset_emu();
    let mut t = PciTable::NEW;
    t.pci_mmconfig_add(0, 0, 255, 0xb000_0000);
    t.clear_prints();
    // window end 0xb1800000: the 32 MiB probe (end 0xb2000000)
    // misses, the 16 MiB probe (end 0xb1000000) hits -> floor.
    let e820: fn(u64, u64) -> bool = |s, e| s >= 0xb000_0000 && e <= 0xb180_0000;
    assert!(
        is_mmconf_reserved_pub(&mut t, 0, e820),
        "16 MiB floor covered"
    );
    // prints: reserved-as THEN size-reduced (:486-491 then :493+).
    assert_eq!(t.nprints(), 2);
    match t.prints()[1].unwrap() {
        PciPrint::EcamSizeReduced(_, size) => assert_eq!(size, 16 << 20, ":477-483 floor"),
        _ => panic!(),
    }
    assert_eq!(
        t.regions[0].end_bus, 15,
        ":494 end_bus = 0 + (16MB>>20) - 1"
    );
    assert_eq!(t.regions[0].res_end, 0xb0ff_ffff, ":495-496 +0x1000000-1");

    // A 16 MiB EXACT entry: the 16 MiB probe (addr+size = 0xb1000000)
    // misses, the walk drops below the floor -> FALSE, no prints.
    let mut t2 = PciTable::NEW;
    t2.pci_mmconfig_add(0, 0, 255, 0xb000_0000);
    t2.clear_prints();
    let e820b: fn(u64, u64) -> bool = |s, e| s >= 0xb000_0000 && e <= 0xb0ff_ffff;
    assert!(!is_mmconf_reserved_pub(&mut t2, 0, e820b), ":484-486 false");
    assert_eq!(t2.nprints(), 0);
}

/// mmconfig-shared.c:581-595 — reject_broken: the failing region
/// prints "not using ECAM" and ALL regions are freed.
#[test]
fn reject_broken_frees_all() {
    reset_emu();
    let mut t = PciTable::NEW;
    t.raw_pci_ops = RawOps::Conf1; // gate :537-538
    t.pci_mmconfig_add(0, 0, 255, 0x8000_0000);
    t.pci_mmconfig_add(0, 16, 31, 0x9000_0000);
    t.clear_prints();
    let none: fn(u64, u64) -> bool = |_s, _e| false;
    pci::mmcfg::pci_mmcfg_reject_broken(&mut t, true, 2014, none);
    assert_eq!(t.nregions(), 0, ":589 free_all_mmcfg()");
    assert_eq!(t.nprints(), 1, ":586-588 one print");
    match t.prints()[0].unwrap() {
        PciPrint::NotUsingEcam(s) => assert_eq!(s.address, 0x8000_0000),
        _ => panic!(),
    }
}

/// The FULL q35 early chain (init.c:11-47 order): ECAM print,
/// E820-reserved print, pcibios_last_bus, ECAM ext-ops + mapped,
/// conf1 busy region, the type-1 print last.
#[test]
fn arch_init_full_q35() {
    reset_emu();
    let io = io();
    q35_bus0();
    let mut t = PciTable::NEW;
    let mut tree = ResourceTree::NEW;
    let root = ioport_root(&mut tree);
    let entries = [McfgEntry {
        address: 0xb000_0000,
        pci_segment: 0,
        start_bus: 0,
        end_bus: 255,
    }];
    let e820: fn(u64, u64) -> bool = |s, e| s >= 0xb000_0000 && e <= 0xc000_0000;

    let typ = pci_arch_init(
        &mut t,
        &mut tree,
        ArchInit {
            io: &io,
            ioport_root: root,
            bios_year: -1,
            is_e820_reserved: e820,
            mcfg_entries: &entries,
            oem_sgi: false,
            header_revision: 0,
            bios_found: false,
        },
    );
    assert_eq!(typ, 1);

    let kinds: Vec<&'static str> = t
        .prints()
        .iter()
        .take(t.nprints())
        .map(|p| match p.unwrap() {
            PciPrint::EcamAdded(_) => "ecam-added",
            PciPrint::EcamReservedAs(..) => "ecam-e820",
            PciPrint::DirectInitType(_) => "type1",
            _ => "other",
        })
        .collect();
    assert_eq!(
        kinds,
        vec!["ecam-added", "ecam-e820", "type1"],
        "golden order: #1 :113, #2 :489, #3 :267"
    );
    assert_eq!(t.raw_pci_ops, RawOps::Conf1);
    assert_eq!(t.raw_pci_ext_ops, RawOps::Mmcfg, "mmconfig_64.c:143");
    assert!(t.regions[0].mapped, "arch_map leg");
    assert_eq!(t.pcibios_last_bus, 255, ":696");
    assert!(t.msi_default_domain, "msi.c:276 leg");
    assert!(!t.known_bridge, "q35 misses the legacy probe table");
    assert!(!t.pci_bios_present, "no $PCI on SeaBIOS");
    assert_eq!(t.pci_probe & PCI_PROBE_MMCONF, PCI_PROBE_MMCONF, ":701-702");
    assert_eq!(
        io_children(&tree, root),
        vec![(0xCF8, 0xCFF, b"PCI conf1".to_vec())]
    );
    assert_eq!(t.events(), 0);
}

/// mmconfig-shared.c:340-372 — the hostbridge probe leg: 5 reads on
/// an empty-CF8 ops state are SKIPPED (:347-348); with ops set the
/// 5 reads happen and nothing matches q35.
#[test]
fn check_hostbridge_reads() {
    reset_emu();
    let io = io();
    q35_bus0();
    let mut t = PciTable::NEW;
    assert!(
        !pci::mmcfg::pci_mmcfg_check_hostbridge(&mut t, &io),
        ":347-348 no ops"
    );

    t.raw_pci_ops = RawOps::Conf1;
    let before = CONFR.with(|x| x.get());
    assert!(!pci::mmcfg::pci_mmcfg_check_hostbridge(&mut t, &io));
    assert_eq!(CONFR.with(|x| x.get()) - before, 5, ":360 five raw reads");
    assert_eq!(t.events(), 0, "q35 misses every probe entry");
}

/// lib.rs pci_parse_mcfg — the :640 no-entries leg and the :650
/// capacity leg (8-slot table vs 9 entries).
#[test]
fn parse_mcfg_failure_legs() {
    reset_emu();
    let mut t = PciTable::NEW;
    assert_eq!(t.pci_parse_mcfg(&[], false, 0, -1), -19);
    match t.prints()[0].unwrap() {
        PciPrint::McfgNoEntries => {}
        _ => panic!(),
    }
    t.clear_prints();

    let big: Vec<McfgEntry> = (0..9u16)
        .map(|i| McfgEntry {
            address: 0x1000_0000 * (i as u64 + 1),
            pci_segment: i,
            start_bus: 0,
            end_bus: 0,
        })
        .collect();
    assert_eq!(t.pci_parse_mcfg(&big, false, 0, -1), -12);
    assert_eq!(t.nregions(), 0, ":651 free_all");
    let last = t.prints()[t.nprints() - 1].unwrap();
    assert!(matches!(last, PciPrint::NoMemoryForMcfg));

    // above-4GB gate (:601-616): address >= 0xFFFFFFFF fails unless
    // SGI or rev>=1 && year>=2010.
    let mut t2 = PciTable::NEW;
    let above = [McfgEntry {
        address: 0x1_0000_0000,
        pci_segment: 0,
        start_bus: 0,
        end_bus: 255,
    }];
    assert_eq!(
        t2.pci_parse_mcfg(&above, false, 0, 2014),
        -19,
        ":607 pr_err leg"
    );
    let mut t3 = PciTable::NEW;
    assert_eq!(
        t3.pci_parse_mcfg(&above, true, 0, -1),
        0,
        ":605-606 SGI leg"
    );
    let mut t4 = PciTable::NEW;
    assert_eq!(
        t4.pci_parse_mcfg(&above, false, 1, 2010),
        0,
        ":608-610 rev/year leg"
    );
}
