// F.9b-2 host differential cells: the PCI objects + scan layer
// (`rust/drivers/pci/src/probe.rs`) against the pinned v7.3.9
// semantics (line cites in the module sources; all re-verified
// 2026-12-19). The config backend is a PCI-BAR-SEMANTICS port
// emulator (CF8/CFGC + per-register (orig, writable) masks); the
// ResourceTree and the F.8 driver model are REAL. The device
// geometry reproduces this VM's q35 bus 0 (golden
// docs/evidence/f9b1-access-20261219/logs/flag-2048.log L119-#165):
// six devices, their exact BAR sizes/base/type bits, the e1000
// PM->MSI->EXP cap chain, the ICH-LPC quirk registers.
use base::model::DeviceModel;
use base::BaseRegistry;
use kobject::KobjectTable;
use pci::probe::*;
use pci::*;
use resource::{ResourceTree, Rid, NIL as RNIL};
use std::cell::Cell;

// --- the conf1 + BAR-semantics port emulator -------------------------------

thread_local! {
    static CF8: Cell<u32> = const { Cell::new(0) };
    /// [devfn*64 + reg/4] arrays: reset (power-on) value, current
    /// stored value, writable-bit mask. A read returns
    /// `(store & writable) | (orig & !writable)` — real PCI
    /// hardwired-bit behaviour, so sizing writes of ~0 read back
    /// the size mask | the fixed type bits, and base writes
    /// restore the live value.
    static ORIG: Cell<*mut u32> = const { Cell::new(std::ptr::null_mut()) };
    static STORE: Cell<*mut u32> = const { Cell::new(std::ptr::null_mut()) };
    static WR: Cell<*mut u32> = const { Cell::new(std::ptr::null_mut()) };
}

/// Fresh all-ones (absent) config space; leaks per test thread.
fn install() {
    let mut o = vec![0xffff_ffffu32; 256 * 64];
    let mut s = vec![0xffff_ffffu32; 256 * 64];
    let mut w = vec![0u32; 256 * 64];
    ORIG.with(|c| c.set(o.as_mut_ptr()));
    STORE.with(|c| c.set(s.as_mut_ptr()));
    WR.with(|c| c.set(w.as_mut_ptr()));
    CF8.with(|c| c.set(0));
    std::mem::forget((o, s, w));
}

/// Set a config dword's reset value + writable mask.
fn put(devfn: usize, reg: usize, orig: u32, wr: u32) {
    let i = devfn * 64 + (reg >> 2);
    unsafe {
        *ORIG.with(|c| c.get()).add(i) = orig;
        *STORE.with(|c| c.get()).add(i) = orig;
        *WR.with(|c| c.get()).add(i) = wr;
    }
}

/// The current dword read value (fixed bits re-ORed).
fn get(devfn: usize, reg: usize) -> u32 {
    let i = devfn * 64 + ((reg & !3) >> 2);
    unsafe {
        let o = *ORIG.with(|c| c.get()).add(i);
        let s = *STORE.with(|c| c.get()).add(i);
        let w = *WR.with(|c| c.get()).add(i);
        (s & w) | (o & !w)
    }
}

fn emu_in(port: u16, len: u8) -> u32 {
    match port {
        0xCF8 => CF8.with(|c| c.get()),
        0xCFC..=0xCFF => {
            let cf8 = CF8.with(|c| c.get());
            // Enable bit + domain-0/bus-0 only (single root).
            if cf8 & 0x8000_0000 == 0 || (cf8 >> 16) & 0xff != 0 {
                return 0xffff_ffff;
            }
            let devfn = ((cf8 >> 8) & 0xff) as usize;
            let dreg = (cf8 & 0xfc) as usize;
            let v = get(devfn, dreg);
            let shift = (port - 0xCFC) as u32 * 8;
            let mask = if len == 4 {
                0xffff_ffff
            } else {
                (1u32 << (8 * len as u32)) - 1
            };
            (v >> shift) & mask
        }
        _ => 0xffff_ffff,
    }
}

fn emu_out(port: u16, len: u8, val: u32) {
    match port {
        0xCF8 => CF8.with(|c| c.set(val)),
        0xCFC..=0xCFF => {
            let cf8 = CF8.with(|c| c.get());
            if cf8 & 0x8000_0000 == 0 || (cf8 >> 16) & 0xff != 0 {
                return;
            }
            let devfn = ((cf8 >> 8) & 0xff) as usize;
            let dreg = (cf8 & 0xfc) as usize;
            let i = devfn * 64 + (dreg >> 2);
            let shift = (port - 0xCFC) as u32 * 8;
            let mask = if len == 4 {
                0xffff_ffffu32
            } else {
                (1u32 << (8 * len as u32)) - 1
            };
            let m = mask << shift;
            unsafe {
                let p = STORE.with(|c| c.get());
                *p.add(i) = (*p.add(i) & !m) | ((val & mask) << shift);
            }
        }
        _ => {}
    }
}

fn io() -> PciIo {
    PciIo {
        rin: emu_in,
        rout: emu_out,
    }
}

// --- the golden q35 bus-0 geometry -----------------------------------------

/// A present device: vendor/device, CMD=IO|MEM|BusMaster, class
/// dword (24-bit class << 8 | revision), header-type byte.
fn present(devfn: usize, vid: u16, dev: u16, class24: u32, hdr: u8) {
    put(devfn, 0x00, ((dev as u32) << 16) | vid as u32, 0);
    put(devfn, 0x04, 0x0000_0007, 0x0000_ffff); // cmd 0x0007, RW; status 0
    put(devfn, 0x08, class24 << 8, 0);
    put(devfn, 0x0c, (hdr as u32) << 16, 0); // header type byte 0x0e
                                             // absent BAR/ROM/cap-list legs default to cleared.
    for r in [0x10usize, 0x14, 0x18, 0x1c, 0x20, 0x24, 0x30, 0x34] {
        put(devfn, r, 0, 0);
    }
}

/// The golden's six devices with exact sizing behaviour
/// (writable mask = ~(size-1) over the kind mask | the type bits).
fn q35_bus0() {
    install();
    // 00:00.0 host bridge [8086:29c0] 0x060000 — no BARs.
    present(0x00, 0x8086, 0x29c0, 0x060000, 0x00);
    // 00:01.0 video [1234:1111] 0x030000.
    present(0x08, 0x1234, 0x1111, 0x030000, 0x00);
    put(0x08, 0x10, 0xfd00_0008, 0xff00_0000); // BAR0 pref mem 16M
    put(0x08, 0x18, 0xfebd_4000, 0xffff_f000); // BAR2 mem 4K
    put(0x08, 0x30, 0xfebc_0001, 0xffff_0001); // ROM 64K, ENABLED
                                               // 00:02.0 e1000 [8086:10d3] 0x020000 — PCIe RCIE + EXT_TAG.
    present(0x10, 0x8086, 0x10d3, 0x020000, 0x00);
    put(0x10, 0x04, 0x0010_0007, 0x0000_ffff); // + STATUS cap-list
    put(0x10, 0x34, 0x40, 0); // cap ptr
    put(0x10, 0x40, 0x50_01, 0); // PM @0x40 -> next 0x50
    put(0x10, 0x50, 0x80_05, 0); // MSI @0x50 -> next 0x80
    put(0x10, 0x80, 0x0090_0010, 0x0000_0000); // EXP @0x80 next 0; FLAGS word 0x0090
    put(0x10, 0x84, 0x0000_0020, 0); // DEVCAP: EXT_TAG supported

    // DEVCTL: the LIVE q35-e1000 behaviour (2026-12-19 live-VM
    // measurement, dbg-f9b2g boot): QEMU's e1000 model MASKS the
    // EXT_TAG write — after pci_configure_extended_tags' RMW the
    // read-back keeps DEVCTL=0x0000 while the same-leg FLAGS/DEVCAP
    // reads return 0x0091/0x00008020. Model that: wmask 0.
    put(0x10, 0x88, 0x0000_0000, 0); // DEVCTL: write-masked (live fact)
    put(0x10, 0x10, 0xfeb8_0000, 0xfffe_0000); // BAR0 mem 128K
    put(0x10, 0x14, 0xfeba_0000, 0xfffe_0000); // BAR1 mem 128K
    put(0x10, 0x18, 0x0000_c041, 0xffff_ffe0); // BAR2 io 32
    put(0x10, 0x1c, 0xfebd_0000, 0xffff_c000); // BAR3 mem 16K
    put(0x10, 0x30, 0xfeb4_0000, 0xfffc_0001); // ROM 256K, disabled
                                               // 00:1f.0 LPC [8086:2918] 0x060100, multifunction.
    present(0xf8, 0x8086, 0x2918, 0x060100, 0x80);
    put(0xf8, 0x40, 0x0000_0601, 0); // PMBASE (io bit set)
    put(0xf8, 0x44, 0x0000_0080, 0); // ACPI_CNTL: ACPI_EN
    put(0xf8, 0x48, 0, 0); // GPIOBASE off
    put(0xf8, 0x4c, 0, 0); // GPIO_CNTL: GPIO_EN off
    put(0xf8, 0x84, 0, 0); // generic decodes 1..4: disabled
    put(0xf8, 0x88, 0, 0);
    put(0xf8, 0x8c, 0, 0);
    put(0xf8, 0x90, 0, 0);
    // 00:1f.2 AHCI [8086:2922] class 0x010601 (fn>0 — reached via
    // 1f.0's MFD; progif 0x01 rides the class dword's low byte).
    present(0xfa, 0x8086, 0x2922, 0x010601, 0x80);
    put(0xfa, 0x20, 0x0000_c061, 0xffff_ffe0); // BAR4 io 32
    put(0xfa, 0x24, 0xfebd_5000, 0xffff_f000); // BAR5 mem 4K
                                               // 00:1f.3 SMBus [8086:2930] 0x0c0500.
    present(0xfb, 0x8086, 0x2930, 0x0c0500, 0x80);
    put(0xfb, 0x20, 0x0000_0701, 0xffff_ffc0); // BAR4 io 64
}

/// The golden's six `_CRS` windows + the bus spec appended last.
fn golden_windows() -> Vec<WindowSpec> {
    q35_windows_for(0x8000_0000, 0x1_0000_0000)
}

/// The q35/SeaBIOS `_CRS` window list for a given VM memory size
/// (f9b2 matrix fact, 2026-12-19, docs/design/f9-pci-notes.md §10:
/// the 32-bit hole starts at the VM RAM top with the end fixed at
/// 0xafff_ffff, and the 64-bit hole is a fixed 32GiB window sliding
/// above RAM top; the four goldens fix every other entry).
fn q35_windows_for(hole32_start: u64, hole64_start: u64) -> Vec<WindowSpec> {
    let io_w = resource::IORESOURCE_IO | resource::IORESOURCE_WINDOW;
    let mem_w = resource::IORESOURCE_MEM | resource::IORESOURCE_WINDOW;
    vec![
        WindowSpec {
            flags: io_w,
            start: 0x0000,
            end: 0x0cf7,
        },
        WindowSpec {
            flags: io_w,
            start: 0x0d00,
            end: 0xffff,
        },
        WindowSpec {
            flags: mem_w,
            start: 0x000a_0000,
            end: 0x000b_ffff,
        },
        WindowSpec {
            flags: mem_w,
            start: hole32_start,
            end: 0xafff_ffff,
        },
        WindowSpec {
            flags: mem_w,
            start: 0xc000_0000,
            end: 0xfebf_ffff,
        },
        WindowSpec {
            flags: mem_w,
            start: hole64_start,
            end: hole64_start + 0x0007_ffff_ffff,
        },
        WindowSpec {
            flags: resource::IORESOURCE_BUS,
            start: 0x00,
            end: 0xff,
        },
    ]
}

// --- the F.8 world scaffolding (mirrors drivers/base tests) ----------------

struct World {
    tab: KobjectTable,
    reg: BaseRegistry,
    model: DeviceModel,
}

impl World {
    fn new() -> Box<World> {
        let mut w = Box::new(World {
            tab: KobjectTable::NEW,
            reg: BaseRegistry::NEW,
            model: DeviceModel::NEW,
        });
        DeviceModel::wire_owner(&mut w.tab, &mut w.model);
        assert_eq!(base::devices_init(&mut w.tab, &mut w.reg), 0);
        assert_eq!(base::buses_init(&mut w.tab, &mut w.reg), 0);
        assert_eq!(base::classes_init(&mut w.tab, &mut w.reg), 0);
        w.model.bind_registry(&w.reg, &w.tab);
        assert_eq!(w.model.print_count, 0);
        w
    }
    fn kset_names(&self, ksid: u32) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut cur = self.tab.ksets[ksid as usize].list_next;
        while cur != kobject::HEAD {
            out.push(self.tab.name(cur).to_vec());
            cur = self.tab.slots[cur as usize].entry_next;
        }
        out
    }
}

/// A full boot-era pipeline: postcore registrations, the root bus
/// with the golden windows, and the bus-0 scan (prints cleared to
/// the scan window).
struct Boot {
    w: Box<World>,
    t: PciTable,
    tree: ResourceTree,
    o: PciObjects,
}

fn boot_all() -> Boot {
    let mut w = World::new();
    // postcore_initcall order: pci_driver_init + pcibus_class_init
    // before any root bus / device_add.
    assert_eq!(pci_driver_init(&mut w.model, &mut w.tab), 0);
    assert_eq!(pcibus_class_init(&mut w.model, &mut w.tab), 0);
    q35_bus0();
    let mut t = PciTable::NEW;
    t.raw_pci_ops = RawOps::Conf1;
    let mut tree = ResourceTree::NEW;
    let mut o = PciObjects::NEW;
    assert_eq!(
        pci_create_root_bus(
            &mut o,
            &mut t,
            &mut tree,
            &mut w.model,
            &mut w.tab,
            0,
            0,
            0xff,
            &golden_windows(),
        ),
        0
    );
    t.clear_prints();
    // The golden's geometry gate: no header-1 devices, max == busnr.
    assert_eq!(
        pci_scan_child_bus_extend(
            &mut o,
            &mut t,
            &mut tree,
            &mut w.model,
            &mut w.tab,
            &io(),
            0
        ),
        0
    );
    Boot { w, t, tree, o }
}

impl Boot {
    /// subsys `pcibios_resource_survey` + the fs_initcall ROM pass
    /// (i386.c:358-370/391-408; System.map-verified order).
    fn survey(&mut self) {
        pcibios_resource_survey(&mut self.o, &mut self.t, &mut self.tree, &io(), 0);
        pcibios_allocate_rom_resources(&mut self.o, &self.t, &mut self.tree);
    }
    fn nth(&self, i: usize) -> PciPrint {
        self.t.prints()[i].expect("print slot")
    }
}

// --- print-matching helpers ------------------------------------------------

fn tag(p: &PciPrint) -> &'static str {
    match p {
        PciPrint::HostBridgeToBus { .. } => "HostBridgeToBus",
        PciPrint::RootBusResource { .. } => "RootBusResource",
        PciPrint::DevAnnounce { .. } => "DevAnnounce",
        PciPrint::DevResource { .. } => "DevResource",
        PciPrint::ExtTagsEnabled { .. } => "ExtTagsEnabled",
        PciPrint::VideoRomShadow { .. } => "VideoRomShadow",
        PciPrint::QuirkClaimed { .. } => "QuirkClaimed",
        _ => "other",
    }
}

fn pname(p: &PciPrint) -> &[u8] {
    match p {
        PciPrint::DevAnnounce { name, name_len, .. }
        | PciPrint::DevResource { name, name_len, .. }
        | PciPrint::ExtTagsEnabled { name, name_len }
        | PciPrint::VideoRomShadow { name, name_len, .. }
        | PciPrint::QuirkClaimed { name, name_len, .. } => &name[..*name_len as usize],
        _ => &[],
    }
}

fn expect_announce(
    p: PciPrint,
    i: usize,
    name: &[u8],
    vid: u16,
    dev: u16,
    class: u32,
    ty: TypeStr,
) {
    match p {
        PciPrint::DevAnnounce {
            vendor,
            device,
            hdr_type,
            class: c,
            type_str,
            ..
        } => {
            assert_eq!(pname(&p), name, "print {i} name");
            assert_eq!(vendor, vid, "print {i} vendor");
            assert_eq!(device, dev, "print {i} device");
            assert_eq!(hdr_type, 0, "print {i} hdr");
            assert_eq!(c, class, "print {i} class");
            assert_eq!(type_str, ty, "print {i} type_str");
        }
        o => panic!("print {i}: expected DevAnnounce, got {}", tag(&o)),
    }
}

fn expect_res(p: PciPrint, i: usize, name: &[u8], label: &[u8], start: u64, end: u64, flags: u64) {
    match p {
        PciPrint::DevResource {
            res_name,
            res_name_len,
            start: s,
            end: e,
            flags: f,
            ..
        } => {
            assert_eq!(pname(&p), name, "print {i} name");
            assert_eq!(&res_name[..res_name_len as usize], label, "print {i} label");
            assert_eq!((s, e), (start, end), "print {i} range");
            assert_eq!(f, flags, "print {i} flags");
        }
        o => panic!("print {i}: expected DevResource, got {}", tag(&o)),
    }
}

const MEM_SA: u64 = resource::IORESOURCE_MEM | resource::IORESOURCE_SIZEALIGN;
const MP_SA: u64 = MEM_SA | resource::IORESOURCE_PREFETCH;
const ROM_FL: u64 = MP_SA | resource::IORESOURCE_READONLY;
const IO_SA: u64 = resource::IORESOURCE_IO | resource::IORESOURCE_SIZEALIGN;

fn kids(t: &ResourceTree, root: Rid) -> Vec<(u64, u64)> {
    let mut v = Vec::new();
    let mut c = t.child(root);
    while c != RNIL {
        let s = t.slot(c).unwrap();
        v.push((s.start, s.end));
        c = t.sibling(c);
    }
    v
}

// --- cells -----------------------------------------------------------------

/// pci_driver_init: bus_register(&pci_bus_type) (pci-driver.c:1769);
/// pcibus_class_init: class_register(&pcibus_class) (probe.c:89).
#[test]
fn f9b2_bus_and_class_registered() {
    let mut w = World::new();
    assert_eq!(pci_driver_init(&mut w.model, &mut w.tab), 0);
    assert_eq!(pcibus_class_init(&mut w.model, &mut w.tab), 0);
    assert!(w.model.bus_to_subsys_ty(&w.tab, &PCI_BUS_TYPE).is_some());
    assert!(w
        .model
        .class_to_subsys(&w.tab, Some(&PCIBUS_CLASS))
        .is_some());
    assert_eq!(w.kset_names(w.reg.bus_kset), vec![b"pci".to_vec()]);
    assert_eq!(w.model.print_count, 0);
    // Double registration hits the kset collision rollback.
    assert_ne!(pci_driver_init(&mut w.model, &mut w.tab), 0);
    assert_ne!(pcibus_class_init(&mut w.model, &mut w.tab), 0);
}

/// pci_create_root_bus ring (#8 + seven #9 lines) + the window/busn
/// tree state + the bridge/bus kobject placement.
#[test]
fn f9b2_create_root_bus_prints_and_tree() {
    let mut w = World::new();
    assert_eq!(pci_driver_init(&mut w.model, &mut w.tab), 0);
    assert_eq!(pcibus_class_init(&mut w.model, &mut w.tab), 0);
    let mut t = PciTable::NEW;
    t.raw_pci_ops = RawOps::Conf1;
    let mut tree = ResourceTree::NEW;
    let mut o = PciObjects::NEW;
    assert_eq!(
        pci_create_root_bus(
            &mut o,
            &mut t,
            &mut tree,
            &mut w.model,
            &mut w.tab,
            0,
            0,
            0xff,
            &golden_windows()
        ),
        0
    );
    assert!(o.ready);
    assert_eq!(o.nwin, 6);
    assert_eq!(o.busnr, 0);
    assert_eq!(o.bus_end, 0xff);
    assert_eq!(t.nprints(), 8);
    match t.prints()[0].unwrap() {
        PciPrint::HostBridgeToBus { domain, bus } => {
            assert_eq!((domain, bus), (0, 0));
        }
        o => panic!("#8 got {}", tag(&o)),
    }
    let io_w = resource::IORESOURCE_IO | resource::IORESOURCE_WINDOW;
    let mem_w = resource::IORESOURCE_MEM | resource::IORESOURCE_WINDOW;
    let want: [(u64, u64, u64); 7] = [
        (0x0000, 0x0cf7, io_w),
        (0x0d00, 0xffff, io_w),
        (0x000a_0000, 0x000b_ffff, mem_w),
        (0x8000_0000, 0xafff_ffff, mem_w),
        (0xc000_0000, 0xfebf_ffff, mem_w),
        (0x1_0000_0000, 0x8_ffff_ffff, mem_w),
        (0x00, 0xff, resource::IORESOURCE_BUS),
    ];
    for (k, (s, e, f)) in want.iter().enumerate() {
        match t.prints()[1 + k].unwrap() {
            PciPrint::RootBusResource { start, end, flags } => {
                assert_eq!((start, end, flags), (*s, *e, *f), "#9 line {k}")
            }
            o => panic!("#9 line {k} got {}", tag(&o)),
        }
    }
    // Tree state: six UNLINKED window slots (era fact: the global
    // roots gain no PCI children here), the busn slot BUS|PCI_FIXED.
    for (k, &rid) in o.wins[..6].iter().enumerate() {
        let sl = tree.slot(rid).unwrap();
        assert_eq!((sl.start, sl.end, sl.flags), want[k], "window {k}");
        assert_eq!(tree.parent(rid), RNIL, "window {k} parent");
        assert_eq!(tree.name(rid), b"PCI host bridge window");
    }
    let bn = tree.slot(o.busn_rid).unwrap();
    assert_eq!(bn.start, 0);
    assert_eq!(bn.end, 255);
    assert_eq!(
        bn.flags,
        resource::IORESOURCE_BUS | resource::IORESOURCE_PCI_FIXED
    );
    assert_eq!(tree.parent(o.busn_rid), RNIL); // domain busn root unmodelled
    assert_eq!(tree.events(), 0);
    // Kobject placement: bridge `pci0000:00` (parent-less), bus
    // `0000:00` with parent = bridge.
    assert_eq!(w.tab.name(w.model.dev_kobj(o.bridge_did)), b"pci0000:00");
    assert_eq!(w.tab.name(w.model.dev_kobj(o.bus_did)), b"0000:00");
    assert_eq!(w.model.dev(o.bus_did).unwrap().parent, o.bridge_did);
    assert!(w.model.dev(o.bus_did).unwrap().p_live);
    assert_eq!(w.model.print_count, 0);
}

/// The per-size `_CRS` contract (notes §10): pci_create_root_bus
/// renders EXACTLY the list it is given — no geometry assumption.
/// The -m 256/-m 512 RAM-top hole geometry and the -m 4096 slid
/// 64-bit hole produce the reference-m256/-m512/-m4096 goldens'
/// window lines (six uncoalesced windows + busn), identical tree
/// and kobject endstate. (The live proof is the f9b2b matrix
/// rendering each size's own geometry byte-exactly; this cell pins
/// the crate contract the payload gate cannot cover per-size.)
#[test]
fn f9b2_create_root_bus_per_size_geometry() {
    for &(hole32, hole64) in &[
        (0x1000_0000u64, 0x1_0000_0000u64), // -m 256
        (0x2000_0000, 0x1_0000_0000),       // -m 512
        (0x8000_0000, 0x1_8000_0000),       // -m 4096
    ] {
        let mut w = World::new();
        assert_eq!(pci_driver_init(&mut w.model, &mut w.tab), 0);
        assert_eq!(pcibus_class_init(&mut w.model, &mut w.tab), 0);
        let mut t = PciTable::NEW;
        t.raw_pci_ops = RawOps::Conf1;
        let mut tree = ResourceTree::NEW;
        let mut o = PciObjects::NEW;
        assert_eq!(
            pci_create_root_bus(
                &mut o,
                &mut t,
                &mut tree,
                &mut w.model,
                &mut w.tab,
                0,
                0,
                0xff,
                &q35_windows_for(hole32, hole64)
            ),
            0
        );
        assert_eq!(o.nwin, 6);
        assert_eq!(t.nprints(), 8);
        let mem_w = resource::IORESOURCE_MEM | resource::IORESOURCE_WINDOW;
        let want: [(u64, u64); 6] = [
            (0x0000, 0x0cf7),
            (0x0d00, 0xffff),
            (0x000a_0000, 0x000b_ffff),
            (hole32, 0xafff_ffff),
            (0xc000_0000, 0xfebf_ffff),
            (hole64, hole64 + 0x0007_ffff_ffff),
        ];
        for (k, (s, e)) in want.iter().enumerate() {
            match t.prints()[1 + k].unwrap() {
                PciPrint::RootBusResource { start, end, flags } => {
                    let f = if k < 2 {
                        resource::IORESOURCE_IO | resource::IORESOURCE_WINDOW
                    } else {
                        mem_w
                    };
                    assert_eq!(
                        (start, end, flags),
                        (*s, *e, f),
                        "hole {hole32:#x} line {k}"
                    )
                }
                o2 => panic!("hole {hole32:#x} line {k} got {}", tag(&o2)),
            }
            let sl = tree.slot(o.wins[k]).unwrap();
            assert_eq!((sl.start, sl.end), (*s, *e));
            assert_eq!(tree.parent(o.wins[k]), RNIL);
        }
        assert_eq!(tree.slot(o.busn_rid).unwrap().end, 255);
        assert_eq!(tree.events(), 0);
        assert_eq!(w.tab.name(w.model.dev_kobj(o.bridge_did)), b"pci0000:00");
        assert_eq!(w.tab.name(w.model.dev_kobj(o.bus_did)), b"0000:00");
    }
}

/// The :1089-1106 coalesce: full-flag equality + adjacency merge
/// INTO the next entry, runs of 3+ in the single forward pass;
/// different flags never merge.
#[test]
fn f9b2_window_coalesce() {
    let mut w = World::new();
    assert_eq!(pci_driver_init(&mut w.model, &mut w.tab), 0);
    assert_eq!(pcibus_class_init(&mut w.model, &mut w.tab), 0);
    let mut t = PciTable::NEW;
    t.raw_pci_ops = RawOps::Conf1;
    let mut tree = ResourceTree::NEW;
    let mut o = PciObjects::NEW;
    let io_w = resource::IORESOURCE_IO | resource::IORESOURCE_WINDOW;
    let mem_w = resource::IORESOURCE_MEM | resource::IORESOURCE_WINDOW;
    let ws = [
        WindowSpec {
            flags: io_w,
            start: 0x100,
            end: 0x1ff,
        },
        WindowSpec {
            flags: io_w,
            start: 0x200,
            end: 0x2ff,
        },
        WindowSpec {
            flags: io_w,
            start: 0x300,
            end: 0x3ff,
        },
        WindowSpec {
            flags: resource::IORESOURCE_IO,
            start: 0x400,
            end: 0x4ff,
        },
        WindowSpec {
            flags: mem_w,
            start: 0x1000_0000,
            end: 0x1000_0fff,
        },
    ];
    assert_eq!(
        pci_create_root_bus(
            &mut o,
            &mut t,
            &mut tree,
            &mut w.model,
            &mut w.tab,
            0,
            0,
            0xff,
            &ws
        ),
        0
    );
    // One coalesced io window [0x100-0x3ff] (the merged entry lives
    // at the LAST position), the different-flags io entry, the mem
    // window: 3 live, printed in list order.
    assert_eq!(o.nwin, 3);
    assert_eq!(t.nprints(), 4); // #8 + 3
    let ranges: Vec<(u64, u64)> = (0..3)
        .map(|k| {
            let sl = tree.slot(o.wins[k]).unwrap();
            (sl.start, sl.end)
        })
        .collect();
    assert_eq!(
        ranges,
        vec![(0x100, 0x3ff), (0x400, 0x4ff), (0x1000_0000, 0x1000_0fff)]
    );
    assert_eq!(o.busn_rid, RNIL); // no BUS spec — insert never ran
                                  // The merged entry carries the coalesced range in the print.
    match t.prints()[1].unwrap() {
        PciPrint::RootBusResource { start, end, flags } => {
            assert_eq!((start, end, flags), (0x100, 0x3ff, io_w));
        }
        x => panic!("got {}", tag(&x)),
    }
    assert_eq!(tree.events(), 0);
}

/// The full golden print stream (#10-#16 across six devices) + the
/// object/model/tree endstate after `pci_scan_child_bus_extend`.
#[test]
fn f9b2_scan_stream_and_objects() {
    let b = boot_all();
    // --- the byte-exact print sequence (golden L133-#165).
    assert_eq!(b.t.nprints(), 20);
    assert_eq!(b.t.events(), 0);
    expect_announce(
        b.nth(0),
        0,
        b"0000:00:00.0",
        0x8086,
        0x29c0,
        0x060000,
        TypeStr::ConventionalEndpoint,
    );
    expect_announce(
        b.nth(1),
        1,
        b"0000:00:01.0",
        0x1234,
        0x1111,
        0x030000,
        TypeStr::ConventionalEndpoint,
    );
    expect_res(
        b.nth(2),
        2,
        b"0000:00:01.0",
        b"BAR 0",
        0xfd00_0000,
        0xfdff_ffff,
        MP_SA,
    );
    expect_res(
        b.nth(3),
        3,
        b"0000:00:01.0",
        b"BAR 2",
        0xfebd_4000,
        0xfebd_4fff,
        MEM_SA,
    );
    expect_res(
        b.nth(4),
        4,
        b"0000:00:01.0",
        b"ROM",
        0xfebc_0000,
        0xfebc_ffff,
        ROM_FL | resource::IORESOURCE_ROM_ENABLE,
    );
    match b.nth(5) {
        PciPrint::VideoRomShadow { start, end, .. } => {
            assert_eq!(pname(&b.nth(5)), b"0000:00:01.0");
            assert_eq!((start, end), (0x000c_0000, 0x000d_ffff));
        }
        x => panic!("5: got {}", tag(&x)),
    }
    expect_announce(
        b.nth(6),
        6,
        b"0000:00:02.0",
        0x8086,
        0x10d3,
        0x020000,
        TypeStr::Pcie(9), // "PCIe Root Complex Integrated Endpoint"
    );
    expect_res(
        b.nth(7),
        7,
        b"0000:00:02.0",
        b"BAR 0",
        0xfeb8_0000,
        0xfeb9_ffff,
        MEM_SA,
    );
    expect_res(
        b.nth(8),
        8,
        b"0000:00:02.0",
        b"BAR 1",
        0xfeba_0000,
        0xfebb_ffff,
        MEM_SA,
    );
    expect_res(
        b.nth(9),
        9,
        b"0000:00:02.0",
        b"BAR 2",
        0x0000_c040,
        0x0000_c05f,
        IO_SA,
    );
    expect_res(
        b.nth(10),
        10,
        b"0000:00:02.0",
        b"BAR 3",
        0xfebd_0000,
        0xfebd_3fff,
        MEM_SA,
    );
    expect_res(
        b.nth(11),
        11,
        b"0000:00:02.0",
        b"ROM",
        0xfeb4_0000,
        0xfeb7_ffff,
        ROM_FL, // enable bit clear — no ROM_ENABLE
    );
    assert_eq!(pname(&b.nth(12)), b"0000:00:02.0");
    assert!(matches!(b.nth(12), PciPrint::ExtTagsEnabled { .. }));
    expect_announce(
        b.nth(13),
        13,
        b"0000:00:1f.0",
        0x8086,
        0x2918,
        0x060100,
        TypeStr::ConventionalEndpoint,
    );
    match b.nth(14) {
        PciPrint::QuirkClaimed {
            start,
            end,
            label,
            label_len,
            ..
        } => {
            assert_eq!(pname(&b.nth(14)), b"0000:00:1f.0");
            assert_eq!((start, end), (0x0600, 0x067f));
            assert_eq!(&label[..label_len as usize], b"ICH6 ACPI/GPIO/TCO");
        }
        x => panic!("14: got {}", tag(&x)),
    }
    expect_announce(
        b.nth(15),
        15,
        b"0000:00:1f.2",
        0x8086,
        0x2922,
        0x010601,
        TypeStr::ConventionalEndpoint,
    );
    expect_res(
        b.nth(16),
        16,
        b"0000:00:1f.2",
        b"BAR 4",
        0x0000_c060,
        0x0000_c07f,
        IO_SA,
    );
    expect_res(
        b.nth(17),
        17,
        b"0000:00:1f.2",
        b"BAR 5",
        0xfebd_5000,
        0xfebd_5fff,
        MEM_SA,
    );
    expect_announce(
        b.nth(18),
        18,
        b"0000:00:1f.3",
        0x8086,
        0x2930,
        0x0c0500,
        TypeStr::ConventionalEndpoint,
    );
    expect_res(
        b.nth(19),
        19,
        b"0000:00:1f.3",
        b"BAR 4",
        0x0000_0700,
        0x0000_073f,
        IO_SA,
    );

    // --- the object endstate.
    let o = &b.o;
    assert_eq!(o.ndev, 6);
    let order: Vec<u8> = (0..6).map(|k| o.devs[o.dev_order[k]].devfn).collect();
    assert_eq!(order, vec![0x00, 0x08, 0x10, 0xf8, 0xfa, 0xfb]);
    assert!(o.get_slot(0xf9).is_none()); // 1f.1 absent
    assert_eq!(o.fixups_run, 2); // video + ich7_lpc only
    let e1000 = o.get_slot(0x10).unwrap();
    assert_eq!(o.devs[e1000].pcie_cap, 0x80); // found via PM->MSI->EXP walk
    assert_eq!(o.devs[e1000].pcie_type, 9);
    assert!(o.devs[e1000].ext_tag_set);
    let host = o.get_slot(0x00).unwrap();
    assert_eq!(o.devs[host].pcie_cap, 0);
    assert_eq!(o.devs[host].cfg_size, 256);
    assert_eq!(o.devs[e1000].cfg_size, 4096);

    // --- the model: six devices parented on the bus, correct names.
    let names: Vec<Vec<u8>> = (0..6)
        .map(|k| {
            let d = o.devs[o.dev_order[k]].did;
            assert_eq!(b.w.model.dev(d).unwrap().parent, o.bus_did);
            assert!(b.w.model.dev(d).unwrap().p_live);
            b.w.tab.name(b.w.model.dev_kobj(d)).to_vec()
        })
        .collect();
    assert_eq!(
        names,
        vec![
            b"0000:00:00.0".to_vec(),
            b"0000:00:01.0".to_vec(),
            b"0000:00:02.0".to_vec(),
            b"0000:00:1f.0".to_vec(),
            b"0000:00:1f.2".to_vec(),
            b"0000:00:1f.3".to_vec(),
        ]
    );
    assert_eq!(b.w.model.print_count, 0);

    // --- real hardware side effects.
    // The DEVCTL EXT_TAG write does NOT stick: the live q35 e1000
    // measurement (2026-12-19, dbg-f9b2g boot) shows the read-back
    // keeping DEVCTL=0x0000 after the RMW while FLAGS/DEVCAP read
    // 0x0091/0x00008020, and the emulator now models that mask. The
    // observable endstate is therefore the masked read-back here
    // plus the kernel's belief bit (ext_tag_set, asserted above) —
    // precisely what the baseline keeps, since upstream never reads
    // the bit back.
    assert_eq!(get(0x10, 0x88) & 0xffff, 0x0000); // DEVCTL masked (live fact)
    assert_eq!(get(0x08, 0x30), 0xfebc_0000); // video ROM ENABLE cleared
    for d in [0x00usize, 0x08, 0x10, 0xf8, 0xfa, 0xfb] {
        assert_eq!(get(d, 0x04) & 0xffff, 0x0007, "cmd restore {d:#x}");
    }

    // --- the tree: unclaimed BAR slots are window-parentless; only
    // the 1f.0 quirk res[13] is claimed (under the low IO window)
    // by scan time; the video ROM slot is the SHADOW replacement.
    let video = o.get_slot(0x08).unwrap();
    let lpc = o.get_slot(0xf8).unwrap();
    for k in 0..o.ndev {
        let i = o.dev_order[k];
        for r in 0..=PCI_STD_RESOURCE_END {
            let res = o.devs[i].res[r];
            if res.rid != RNIL {
                assert_eq!(b.tree.parent(res.rid), RNIL, "pre-survey claim");
            }
        }
    }
    let q = o.devs[lpc].res[PCI_BRIDGE_RESOURCES];
    assert_eq!(
        (q.start, q.end, q.flags),
        (0x0600, 0x067f, resource::IORESOURCE_IO)
    );
    assert_eq!(b.tree.parent(q.rid), o.wins[0]);
    let vrom = o.devs[video].res[PCI_ROM_RESOURCE];
    assert_eq!(
        (vrom.start, vrom.end),
        (0x000c_0000, 0x000d_ffff),
        "video shadow ROM"
    );
    assert_eq!(
        vrom.flags,
        resource::IORESOURCE_MEM | resource::IORESOURCE_ROM_SHADOW | resource::IORESOURCE_PCI_FIXED
    );
    assert_eq!(b.tree.parent(vrom.rid), RNIL);
    assert_eq!(b.tree.name(vrom.rid), b"0000:00:01.0"); // res->name = pci_name
    let erom = o.devs[e1000].res[PCI_ROM_RESOURCE];
    assert_eq!((erom.start, erom.end), (0xfeb4_0000, 0xfeb7_ffff));
    assert_eq!(b.tree.parent(erom.rid), RNIL); // claimed only in the fs pass
    assert_eq!(b.tree.events(), 0);
}

/// The boot-era survey: pass0/pass1 claims under the WINDOWS (never
/// the global roots) + the fs ROM pass, in address order.
#[test]
fn f9b2_survey_claims_tree() {
    let mut b = boot_all();
    let w0 = b.o.wins[0];
    let w1 = b.o.wins[1];
    let w2 = b.o.wins[2];
    let w3 = b.o.wins[3];
    let w4 = b.o.wins[4];
    let w5 = b.o.wins[5];
    // The era's global roots (resource.c:35-40 ioport_resource,
    // :32-34 iomem_resource): NOTHING PCI attaches under them this
    // era (windows stay unlinked; claims nest in the windows).
    let ioport_root = b.tree.new_resource(
        0,
        0xffff,
        b"PCI IO",
        resource::IORESOURCE_IO,
        resource::IORES_DESC_NONE,
    );
    let iomem_root = b.tree.new_resource(
        0,
        !0,
        b"System RAM",
        resource::IORESOURCE_MEM,
        resource::IORES_DESC_NONE,
    );
    b.survey();
    // [io 0x0000-0x0cf7]: the quirk (claimed at add time) + the
    // SMBus BAR; [io 0x0d00-0xffff]: the two 0xc0xx BARs —
    // __request_resource keeps the lists address-sorted.
    assert_eq!(kids(&b.tree, w0), vec![(0x0600, 0x067f), (0x0700, 0x073f)]);
    assert_eq!(kids(&b.tree, w1), vec![(0xc040, 0xc05f), (0xc060, 0xc07f)]);
    assert!(kids(&b.tree, w2).is_empty());
    assert!(kids(&b.tree, w3).is_empty());
    // [mem 0xc0000000-0xfebfffff]: six BAR claims + the e1000 ROM
    // from the fs_initcall pass.
    assert_eq!(
        kids(&b.tree, w4),
        vec![
            (0xfd00_0000, 0xfdff_ffff), // video BAR0
            (0xfeb4_0000, 0xfeb7_ffff), // e1000 ROM (fs pass)
            (0xfeb8_0000, 0xfeb9_ffff), // e1000 BAR0
            (0xfeba_0000, 0xfebb_ffff), // e1000 BAR1
            (0xfebd_0000, 0xfebd_3fff), // e1000 BAR3
            (0xfebd_4000, 0xfebd_4fff), // video BAR2
            (0xfebd_5000, 0xfebd_5fff), // 1f.2 BAR5
        ]
    );
    assert!(kids(&b.tree, w5).is_empty());
    assert!(kids(&b.tree, ioport_root).is_empty()); // global roots untouched
    assert!(kids(&b.tree, iomem_root).is_empty());

    // Every claimed resource reports its window as parent; the
    // shadow ROM's claim is the ROM_SHADOW silent leg (flag set,
    // NEVER linked); no UNSET anywhere; busn stays parentless.
    let o = &b.o;
    for k in 0..o.ndev {
        let i = o.dev_order[k];
        for r in 0..NRES {
            let res = o.devs[i].res[r];
            if res.rid == RNIL {
                continue;
            }
            assert_eq!(res.flags & resource::IORESOURCE_UNSET, 0, "unset flag");
            assert_eq!(
                b.tree.slot(res.rid).unwrap().flags & resource::IORESOURCE_UNSET,
                0
            );
        }
        let rom = o.devs[i].res[PCI_ROM_RESOURCE];
        if rom.flags & resource::IORESOURCE_ROM_SHADOW != 0 {
            assert_eq!(b.tree.parent(rom.rid), RNIL, "shadow never linked");
        }
    }
    let video = o.get_slot(0x08).unwrap();
    assert_eq!(
        o.devs[video].res[PCI_ROM_RESOURCE].flags & resource::IORESOURCE_ROM_ENABLE,
        0
    );
    let e1000 = o.get_slot(0x10).unwrap();
    assert_eq!(b.tree.parent(o.devs[e1000].res[PCI_ROM_RESOURCE].rid), w4);
    assert_eq!(b.tree.parent(o.busn_rid), RNIL);
    assert_eq!(b.tree.events(), 0);
    // Re-survey: every BAR is now `already allocated` (i386.c:268)
    // — the pass is a no-op.
    let before: Vec<Rid> = (0..NWIN).map(|k| b.o.wins[k]).collect();
    let n4 = kids(&b.tree, w4).len();
    pcibios_resource_survey(&mut b.o, &mut b.t, &mut b.tree, &io(), 0);
    pcibios_allocate_rom_resources(&mut b.o, &b.t, &mut b.tree);
    assert_eq!(kids(&b.tree, w4).len(), n4);
    assert_eq!((0..NWIN).map(|k| b.o.wins[k]).collect::<Vec<Rid>>(), before);
    assert_eq!(b.tree.events(), 0);
}

/// The pass-0 ROM turn-off (i386.c:313-326) with a LIVE enable:
/// the e1000 ROM at enable=1 — flag cleared, the ROM register
/// actually cleared, and the fs pass still claims it.
#[test]
fn f9b2_rom_enable_turn_off() {
    let mut b = boot_all();
    // Only this cell runs the leg: golden devices carry no ROM with
    // a live enable into the survey (video's flag was replaced by
    // the shadow fixup).
    assert_eq!(get(0x10, 0x30) & 1, 0);
    let e1000 = b.o.get_slot(0x10).unwrap();
    assert_eq!(
        b.o.devs[e1000].res[PCI_ROM_RESOURCE].flags & resource::IORESOURCE_ROM_ENABLE,
        0
    );
    // Re-program the live device to enable=1 and re-fill the ROM
    // resource (the scan-time state pre-fixup).
    put(0x10, 0x30, 0xfeb4_0001, 0xfffc_0001);
    {
        let r = &mut b.o.devs[e1000].res[PCI_ROM_RESOURCE];
        r.flags |= resource::IORESOURCE_ROM_ENABLE;
        b.tree.set_flags(r.rid, r.flags);
    }
    assert_eq!(
        b.o.devs[e1000].res[PCI_ROM_RESOURCE].flags & resource::IORESOURCE_ROM_ENABLE,
        1
    );
    b.survey();
    let r = b.o.devs[e1000].res[PCI_ROM_RESOURCE];
    // Flag cleared (device flag + tree slot), the register write
    // happened, and the ROM still claims under [mem c0000000-...].
    assert_eq!(r.flags & resource::IORESOURCE_ROM_ENABLE, 0);
    assert_eq!(
        b.tree.slot(r.rid).unwrap().flags & resource::IORESOURCE_ROM_ENABLE,
        0
    );
    assert_eq!(get(0x10, 0x30), 0xfeb4_0000);
    assert_eq!(
        (r.start, r.end),
        (0xfeb4_0000, 0xfeb7_ffff),
        "range survived"
    );
    assert_eq!(b.tree.parent(r.rid), b.o.wins[4]);
    assert_eq!(b.tree.events(), 0);
}

/// `pci_size` (probe.c:94-115), `pci_find_capability` (pci.c:467 +
/// pci.h:139-171), `pci_find_parent_resource` (pci.c:754-784) and
/// the `pci_claim_resource` (setup-res.c) failure state legs.
#[test]
fn f9b2_size_cap_parent_claim() {
    // --- pci_size: the golden BAR computations + the all-1s guard.
    let cases: [(u64, u64, u64, u64); 9] = [
        (0xc040, 0xffff_ffe0, 0xfffc, 0x20), // e1000 BAR2
        (0xc060, 0xffff_ffe0, 0xfffc, 0x20), // 1f.2 BAR4
        (0x0700, 0xffff_ffc0, 0xfffc, 0x40), // 1f.3 BAR4
        (0xfd00_0000, 0xff00_0008, 0xffff_fff0, 0x0100_0000), // video BAR0
        (0xfebd_4000, 0xffff_f000, 0xffff_fff0, 0x1000), // video BAR2
        (0xfeb4_0000, 0xfffc_0000, 0xffff_f000, 0x0004_0000), // e1000 ROM
        (0xfebc_0000, 0xffff_0000, 0xffff_f000, 0x0001_0000), // video ROM
        (0x1000, 0, 0xffff_f000, 0),         // !size
        (0x0000_1100, 0x0000_1100, 0xffff, 0), // base==maxbase, not all-1s
    ];
    for (base, maxb, mask, want) in cases {
        assert_eq!(pci_size(base, maxb, mask), want, "pci_size {base:#x}");
    }
    // base == maxbase IS valid when the BAR was all-1s across mask
    // (the decode size is the mask's lowest bit — the min granule).
    assert_eq!(pci_size(0xffff_ffff, 0xffff_ffff, 0xffff_fff0), 0x10);

    // --- find_cap: the real PCI_FIND_NEXT_CAP walk (ttl, ALIGN_DOWN,
    // id 0xff bail, header-type start register).
    q35_bus0();
    put(0x30, 0x00, 0x0000_0001, 0);
    put(0x30, 0x04, 0x0010_0000, 0); // STATUS cap-list
    put(0x30, 0x0c, 0x02 << 8, 0); // CardBus header
    put(0x30, 0x14, 0x40, 0); // PCI_CB_CAPABILITY_LIST = 0x14
    put(0x30, 0x40, 0x0010, 0); // EXP at 0x40
    put(0x38, 0x00, 0x0000_0001, 0);
    put(0x38, 0x04, 0x0010_0000, 0);
    put(0x38, 0x0c, 0, 0);
    put(0x38, 0x34, 0x30, 0); // cap ptr points below the header
    let mut t = PciTable::NEW;
    t.raw_pci_ops = RawOps::Conf1;
    let ioref = io();
    assert_eq!(find_cap(&t, &ioref, 0, 0x10, 0, PCI_CAP_ID_EXP), 0x80);
    assert_eq!(find_cap(&t, &ioref, 0, 0x10, 0, 0x01 /* PM */), 0x40);
    assert_eq!(find_cap(&t, &ioref, 0, 0x10, 0, 0x05 /* MSI */), 0x50);
    assert_eq!(find_cap(&t, &ioref, 0, 0x10, 0, 0x03 /* VPD */), 0);
    assert_eq!(find_cap(&t, &ioref, 0, 0x00, 0, PCI_CAP_ID_EXP), 0); // no STATUS bit
    assert_eq!(find_cap(&t, &ioref, 0, 0x30, 0x02, PCI_CAP_ID_EXP), 0x40); // CB start
    assert_eq!(find_cap(&t, &ioref, 0, 0x38, 0, PCI_CAP_ID_EXP), 0); // pos < 64 bail
    assert_eq!(find_cap(&t, &ioref, 0, 0x10, 0x05, PCI_CAP_ID_EXP), 0); // bad hdr

    // --- pci_find_parent_resource: type equality, containment, the
    // prefetch-window-parents-non-prefetch NULL leg.
    let mut w = World::new();
    assert_eq!(pci_driver_init(&mut w.model, &mut w.tab), 0);
    assert_eq!(pcibus_class_init(&mut w.model, &mut w.tab), 0);
    let mut tree = ResourceTree::NEW;
    let mut o = PciObjects::NEW;
    let mut ws = golden_windows();
    ws.insert(
        6,
        WindowSpec {
            flags: resource::IORESOURCE_MEM
                | resource::IORESOURCE_PREFETCH
                | resource::IORESOURCE_WINDOW,
            start: 0xc_0000_0000,
            end: 0xc_ffff_ffff,
        },
    );
    assert_eq!(
        pci_create_root_bus(
            &mut o,
            &mut t,
            &mut tree,
            &mut w.model,
            &mut w.tab,
            0,
            0,
            0xff,
            &ws
        ),
        0
    );
    assert_eq!(o.nwin, 7);
    let io_ = resource::IORESOURCE_IO | resource::IORESOURCE_SIZEALIGN;
    let mem_ = resource::IORESOURCE_MEM | resource::IORESOURCE_SIZEALIGN;
    let pref_ = mem_ | resource::IORESOURCE_PREFETCH;
    assert_eq!(
        pci_find_parent_resource(&o, &tree, 0xc040, 0xc05f, io_),
        o.wins[1]
    ); // 0xc040 > 0x0cf7 — the SECOND io window
    assert_eq!(
        pci_find_parent_resource(&o, &tree, 0xc060, 0xc07f, io_),
        o.wins[1]
    );
    assert_eq!(
        pci_find_parent_resource(&o, &tree, 0xfd00_0000, 0xfdff_ffff, mem_),
        o.wins[4]
    );
    // A prefetch BAR inside a NON-prefetch window: allowed.
    assert_eq!(
        pci_find_parent_resource(&o, &tree, 0xfebd_0000, 0xfebd_3fff, pref_),
        o.wins[4]
    );
    // A non-prefetch BAR contained ONLY by the prefetch window:
    // the :761-766 NULL leg.
    assert_eq!(
        pci_find_parent_resource(&o, &tree, 0xc_0000_0000, 0xc_0000_1000, mem_),
        RNIL
    );
    assert_eq!(
        pci_find_parent_resource(&o, &tree, 0xc_0000_0000, 0xc_0000_1000, pref_),
        o.wins[6]
    );
    assert_eq!(
        pci_find_parent_resource(&o, &tree, 0x2_0000, 0x2_0010, io_),
        RNIL
    ); // above every IO window
    assert_eq!(
        pci_find_parent_resource(&o, &tree, 0xb000_0000, 0xb000_0010, mem_),
        RNIL
    ); // the 0xb0000000 gap between windows
       // The BUS window never parents (type inequality).
    assert_eq!(
        pci_find_parent_resource(&o, &tree, 0x00, 0xff, resource::IORESOURCE_BUS),
        RNIL
    );

    // --- pci_claim_resource failure legs (no parent → -EINVAL +
    // IORESOURCE_UNSET; conflict → -EBUSY + UNSET, still unlinked).
    let fake = tree.new_resource(0xfff0_0000, 0xfff0_0fff, b"fake", mem_, 0);
    o.devs[0].used = true;
    o.devs[0].res[0] = DevRes {
        rid: fake,
        flags: mem_,
        start: 0xfff0_0000,
        end: 0xfff0_0fff,
    };
    assert_eq!(pci_claim_resource(&mut o, &t, &mut tree, 0, 0), -22);
    assert_ne!(o.devs[0].res[0].flags & resource::IORESOURCE_UNSET, 0);
    assert_ne!(
        tree.slot(fake).unwrap().flags & resource::IORESOURCE_UNSET,
        0
    );
    assert_eq!(tree.parent(fake), RNIL);
    // A real claim first, then an overlapping fake: conflict.
    let ok = tree.new_resource(0xfebd_8000, 0xfebd_8fff, b"ok", mem_, 0);
    o.devs[1].used = true;
    o.devs[1].res[0] = DevRes {
        rid: ok,
        flags: mem_,
        start: 0xfebd_8000,
        end: 0xfebd_8fff,
    };
    assert_eq!(pci_claim_resource(&mut o, &t, &mut tree, 1, 0), 0);
    assert_eq!(tree.parent(ok), o.wins[4]);
    let dup = tree.new_resource(0xfebd_8800, 0xfebd_8bff, b"dup", mem_, 0);
    o.devs[2].used = true;
    o.devs[2].res[0] = DevRes {
        rid: dup,
        flags: mem_,
        start: 0xfebd_8800,
        end: 0xfebd_8bff,
    };
    assert_eq!(pci_claim_resource(&mut o, &t, &mut tree, 2, 0), -16); // -EBUSY
    assert_ne!(o.devs[2].res[0].flags & resource::IORESOURCE_UNSET, 0);
    assert_eq!(tree.parent(dup), RNIL); // conflicts never link
}

/// The HEADER-section match table (quirks.c:159-164 semantics):
/// the video CLASS entry + exactly the 13 declared quirk_ich7_lpc
/// ids; across this VM's six devices exactly two matches (video,
/// 0x2918) — the golden's fixup pair.
#[test]
fn f9b2_fixup_match_matrix() {
    let dev = |vendor: u16, device: u16, class: u32| PciDevRec {
        vendor,
        device,
        class,
        ..PCIDEV_ZERO
    };
    let six = [
        (b"00:00.0".as_slice(), dev(0x8086, 0x29c0, 0x060000)),
        (b"00:01.0".as_slice(), dev(0x1234, 0x1111, 0x030000)),
        (b"00:02.0".as_slice(), dev(0x8086, 0x10d3, 0x020000)),
        (b"00:1f.0".as_slice(), dev(0x8086, 0x2918, 0x060100)),
        (b"00:1f.2".as_slice(), dev(0x8086, 0x2922, 0x010601)),
        (b"00:1f.3".as_slice(), dev(0x8086, 0x2930, 0x0c0500)),
    ];
    assert_eq!(HEADER_FIXUPS.len(), 14);
    assert_eq!(ICH7_LPC_DECLARED[11], 0x2918); // this VM's LPC
    assert_eq!(ICH7_LPC_DECLARED[12], 0x3a16); // ICH10_1
    let mut total = 0usize;
    let mut per = Vec::new();
    for (nm, d) in &six {
        let hits: Vec<&Fixup> = HEADER_FIXUPS.iter().filter(|f| f.matches(d)).collect();
        total += hits.len();
        per.push((*nm, hits.iter().map(|h| h.hook).collect::<Vec<u8>>()));
    }
    assert_eq!(
        per,
        vec![
            (b"00:00.0".as_slice(), vec![]),
            (b"00:01.0".as_slice(), vec![FIXUP_VIDEO]),
            (b"00:02.0".as_slice(), vec![]),
            (b"00:1f.0".as_slice(), vec![FIXUP_ICH7_LPC]),
            (b"00:1f.2".as_slice(), vec![]),
            (b"00:1f.3".as_slice(), vec![]),
        ]
    );
    assert_eq!(total, 2);
    // Wildcards: an all-PCI_ANY_ID entry matches everything; the
    // class entry never matches the ICH class even at vendor+device.
    let any = Fixup {
        vendor: 0xffff,
        device: 0xffff,
        class: 0xffff_ffff,
        class_shift: 0,
        hook: 1,
    };
    assert!(any.matches(&six[0].1));
    assert!(!HEADER_FIXUPS[0].matches(&dev(0x8086, 0x2918, 0x060100)));
    // The class leg: match at >>class_shift.
    assert!(HEADER_FIXUPS[0].matches(&dev(0xffff, 0xffff, 0x030000)));
    assert!(!HEADER_FIXUPS[0].matches(&dev(0xffff, 0xffff, 0x030100)));
    // Each declared ICH id matches its own entry.
    for (k, id) in ICH7_LPC_DECLARED.iter().enumerate() {
        assert!(
            HEADER_FIXUPS[1 + k].matches(&dev(0x8086, *id, 0x060100)),
            "{id:#x}"
        );
        assert!(!HEADER_FIXUPS[1 + k].matches(&dev(0x10de, *id, 0x060100)));
    }
}

/// F.9c-1: `pci_init_host_bridge` native-control defaults (all six
/// = 1, probe.c:672-677) then the OSC_OWNER decode
/// (pci_root.c:996-1000,1064-1070) CLEARS the ungranted bits. The
/// golden #10 case is the q35 grant 0x14: only PME stays native
/// ("SHPCHotplug- PCIeHotplug- PME+ AER- DPC- LTR-").
#[test]
fn f9c1_host_bridge_native_bits_osc_owner() {
    let mut w = World::new();
    assert_eq!(pci_driver_init(&mut w.model, &mut w.tab), 0);
    assert_eq!(pcibus_class_init(&mut w.model, &mut w.tab), 0);
    let mut t = PciTable::NEW;
    t.raw_pci_ops = RawOps::Conf1;
    let mut tree = ResourceTree::NEW;
    let mut o = PciObjects::NEW;
    // Pre-registration: no bridge exists, all flags false (the NEW
    // initializer is not the upstream 1-defaults; they are set by
    // pci_create_root_bus with the bridge itself).
    assert!(!o.native_pme);
    assert_eq!(
        pci_create_root_bus(
            &mut o,
            &mut t,
            &mut tree,
            &mut w.model,
            &mut w.tab,
            0,
            0,
            0xff,
            &golden_windows()
        ),
        0
    );
    // pci_init_host_bridge defaults.
    assert!(o.native_aer);
    assert!(o.native_pcie_hotplug);
    assert!(o.native_shpc_hotplug);
    assert!(o.native_pme);
    assert!(o.native_ltr);
    assert!(o.native_dpc);
    // q35 grant 0x14 (PME|PCIeCapability): PCIeCapability has no
    // field; everything else clears except PME.
    o.host_bridge_osc_owner(0x14);
    assert!(o.native_pme);
    assert!(!o.native_shpc_hotplug);
    assert!(!o.native_pcie_hotplug);
    assert!(!o.native_aer);
    assert!(!o.native_ltr);
    assert!(!o.native_dpc);
    // The decode is CLEAR-ONLY: re-running it with a full grant
    // never restores cleared flags.
    o.host_bridge_osc_owner(0xbf); /* SHPC|HP|PME|AER|CAP|LTR|DPC all granted */
    assert!(o.native_pme);
    assert!(!o.native_shpc_hotplug);
    assert!(!o.native_pcie_hotplug);
    assert!(!o.native_aer);
    assert!(!o.native_ltr);
    assert!(!o.native_dpc);
    // A fresh all-native bridge (the post-pci_init_host_bridge
    // state pinned above) keeps every flag under a full grant.
    let mut o2 = PciObjects::NEW;
    o2.native_shpc_hotplug = true;
    o2.native_pcie_hotplug = true;
    o2.native_pme = true;
    o2.native_aer = true;
    o2.native_ltr = true;
    o2.native_dpc = true;
    o2.host_bridge_osc_owner(0xbf);
    assert!(o2.native_pme && o2.native_aer && o2.native_ltr && o2.native_dpc);
    assert!(o2.native_pcie_hotplug && o2.native_shpc_hotplug);
}
