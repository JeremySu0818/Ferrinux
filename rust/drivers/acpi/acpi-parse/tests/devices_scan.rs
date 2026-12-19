//! Host differential cells for the scan-time device objects
//! (`devices.rs`) — F.10a.
//!
//! PRIMARY anchor: the LIVE captured DSDT fixtures (one per VM
//! memory size). The 35-row enumeration census (DFS order, BUS IDs,
//! scan-time `_STA`, ids) was derived from the fixtures through the
//! now-pinned engine paths — Method `_STA` evaluation (LNKA-H
//! `Return(IQST(PIRQ))` over the conf1 PIRQRC bytes, HPET VEND/PRD_
//! over the HPET ID register at 0xFED00000: VEND=0x8086a201,
//! PRD_=10000000, from QEMU hw/timer/hpet.c `hpet_realize`,
//! cross-checked against golden `ACPI: HPET id: 0x8086a201`) — and
//! the downstream consumers (golden #19 `found 4`, golden #18 link
//! lines, golden `PNP0C01:00`/`PNP0B00:00` BUS IDs).

use acpi_parse::aml::{self, Namespace};
use acpi_parse::checksum_ok;
use acpi_parse::devices;
use acpi_parse::exec::RegionOps;
use acpi_parse::AcpiErr;

const FIX: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../tests/fixtures/acpi/"
);

fn live_ns(mib: u32) -> Namespace<'static> {
    let t = std::fs::read(format!("{FIX}dsdt-{mib}.aml")).expect("fixture present");
    assert!(checksum_ok(&t));
    let len = u32::from_le_bytes([t[4], t[5], t[6], t[7]]) as usize;
    assert_eq!(len, t.len());
    let body: &'static [u8] = Box::leak(t[36..].to_vec().into_boxed_slice());
    let mut ns: Namespace<'static> = Namespace::new();
    assert!(aml::parse_namespace(body, t[8], &mut ns).is_ok());
    ns
}

/// Live-region state (F.9c-2 provenance): PIRQRC A-H boot bytes
/// {0A,0A,0B,0B,…} (golden L217-L232) + the HPET ID register halves
/// (QEMU hpet_realize; golden `HPET id: 0x8086a201`, 100 MHz).
struct LiveRegs {
    cfg: [u8; 12],
    hpet_id_lo: u64,
}

impl LiveRegs {
    fn boot() -> Self {
        LiveRegs {
            cfg: [
                0x0A, 0x0A, 0x0B, 0x0B, 0x00, 0x00, 0x00, 0x00, 0x0A, 0x0A, 0x0B, 0x0B,
            ],
            hpet_id_lo: 0x8086_a201,
        }
    }
}

impl RegionOps for LiveRegs {
    fn pci_cfg_read(&mut self, adrs: &[u32], reg: u64, bits: u8) -> Result<u64, AcpiErr> {
        assert_eq!(adrs, &[0x001F_0000u32], "PIRQ region _ADR chain");
        assert_eq!(bits, 8, "PRQx NamedField width");
        assert!((0x60..0x6C).contains(&reg), "region window: {reg:#x}");
        Ok(self.cfg[reg as usize - 0x60] as u64)
    }
    fn pci_cfg_write(&mut self, adrs: &[u32], reg: u64, bits: u8, val: u64) -> Result<(), AcpiErr> {
        assert_eq!(adrs, &[0x001F_0000u32]);
        assert_eq!(bits, 8);
        assert!((0x60..0x6C).contains(&reg), "region window: {reg:#x}");
        self.cfg[reg as usize - 0x60] = val as u8;
        Ok(())
    }
    fn sys_mem_read(&mut self, addr: u64, bits: u8) -> Result<u64, AcpiErr> {
        assert_eq!(bits, 32, "HPTM VEND/PRD_ NamedField width");
        match addr {
            0xFED0_0000 => Ok(self.hpet_id_lo), // VEND (HPET_ID low half)
            0xFED0_0004 => Ok(10_000_000),      // PRD_ (tick period fs)
            a => panic!("out-of-model sysmem read {a:#x}"),
        }
    }
}

/// Independent transcription of `acpi_get_name(ACPI_SINGLE_NAME)` +
/// the `acpi_device_get_busid` default leg's underscore cleanup
/// (scan.c:1235-1272): the 4-byte AML name (fixture segments are
/// stored padded), then `for (i = 3; i > 1; i--)` popping at most
/// two trailing '_' bytes. Deliberately separate from the model's
/// implementation so the census pins the model against C, not
/// against itself.
fn c_bus_id(path: &str) -> String {
    let seg = path.rsplit('.').next().unwrap();
    let mut buf = seg.as_bytes().to_vec();
    buf.resize(4, b'_'); // AML name padding (fixture segments are already 4)
    let mut len = 4usize;
    for i in (2..=3).rev() {
        if buf[i] == b'_' {
            len = i;
        } else {
            break;
        }
    }
    String::from_utf8_lossy(&buf[..len]).into_owned()
}

/// The 35-row census (path, bid, scan-time _STA, ids) — identical on
/// all four fixture sizes (verified offline: the sizes only vary
/// memory-device entries, none of which is a namespace Device here).
const CENSUS: [(&str, &str, u64, &[&str]); 35] = [
    ("_SB_.PCI0", "PNP0A08:00", 0xf, &["PNP0A08", "PNP0A03"]),
    ("_SB_.PCI0.PRES", "PNP0A06:00", 0xf, &["PNP0A06"]),
    ("_SB_.PCI0.GPE0", "PNP0A06:01", 0xb, &["PNP0A06"]),
    ("_SB_.PCI0.PHPR", "PNP0A06:02", 0xb, &["PNP0A06"]),
    ("_SB_.PCI0.FWCF", "QEMU0002:00", 0xb, &["QEMU0002"]),
    ("_SB_.PCI0.S00_", "device:00", 0xf, &[]),
    ("_SB_.PCI0.S08_", "device:01", 0xf, &[]),
    ("_SB_.PCI0.S10_", "device:02", 0xf, &[]),
    ("_SB_.PCI0.SF8_", "device:03", 0xf, &[]),
    ("_SB_.PCI0.SF8_.KBD_", "PNP0303:00", 0xf, &["PNP0303"]),
    ("_SB_.PCI0.SF8_.MOU_", "PNP0F13:00", 0xf, &["PNP0F13"]),
    ("_SB_.PCI0.SF8_.LPT1", "PNP0400:00", 0xf, &["PNP0400"]),
    ("_SB_.PCI0.SF8_.COM1", "PNP0501:00", 0xf, &["PNP0501"]),
    ("_SB_.PCI0.SF8_.RTC_", "PNP0B00:00", 0xf, &["PNP0B00"]),
    ("_SB_.PCI0.SFA_", "device:04", 0xf, &[]),
    ("_SB_.PCI0.SFB_", "device:05", 0xf, &[]),
    ("_SB_.DRAC", "PNP0C01:00", 0xf, &["PNP0C01"]),
    ("_SB_.LNKA", "PNP0C0F:00", 0xb, &["PNP0C0F"]),
    ("_SB_.LNKB", "PNP0C0F:01", 0xb, &["PNP0C0F"]),
    ("_SB_.LNKC", "PNP0C0F:02", 0xb, &["PNP0C0F"]),
    ("_SB_.LNKD", "PNP0C0F:03", 0xb, &["PNP0C0F"]),
    ("_SB_.LNKE", "PNP0C0F:04", 0xb, &["PNP0C0F"]),
    ("_SB_.LNKF", "PNP0C0F:05", 0xb, &["PNP0C0F"]),
    ("_SB_.LNKG", "PNP0C0F:06", 0xb, &["PNP0C0F"]),
    ("_SB_.LNKH", "PNP0C0F:07", 0xb, &["PNP0C0F"]),
    ("_SB_.GSIA", "PNP0C0F:08", 0xf, &["PNP0C0F"]),
    ("_SB_.GSIB", "PNP0C0F:09", 0xf, &["PNP0C0F"]),
    ("_SB_.GSIC", "PNP0C0F:0a", 0xf, &["PNP0C0F"]),
    ("_SB_.GSID", "PNP0C0F:0b", 0xf, &["PNP0C0F"]),
    ("_SB_.GSIE", "PNP0C0F:0c", 0xf, &["PNP0C0F"]),
    ("_SB_.GSIF", "PNP0C0F:0d", 0xf, &["PNP0C0F"]),
    ("_SB_.GSIG", "PNP0C0F:0e", 0xf, &["PNP0C0F"]),
    ("_SB_.GSIH", "PNP0C0F:0f", 0xf, &["PNP0C0F"]),
    ("_SB_.HPET", "PNP0103:00", 0xf, &["PNP0103"]),
    ("_SB_.CPUS", "ACPI0010:00", 0xf, &["ACPI0010", "PNP0A05"]),
];

#[test]
fn f10a_namespace_device_dfs_order() {
    for mib in [256u32, 512, 2048, 4096] {
        let ns = live_ns(mib);
        let mut i = 0usize;
        devices::namespace_device_dfs(&ns, |e| {
            assert_eq!(e.path_str(), CENSUS[i].0, "{mib}: DFS entry {i}");
            i += 1;
            Ok(())
        })
        .unwrap();
        assert_eq!(i, 35, "{mib}: namespace Device objects");
    }
}

#[test]
fn f10a_enumeration_census_all_sizes() {
    for mib in [256u32, 512, 2048, 4096] {
        let ns = live_ns(mib);
        let mut regs = LiveRegs::boot();
        let mut set = devices::DeviceSet::new();
        let mut counters = devices::HidCounters::new();
        let n = devices::enumerate_devices(&ns, 1, &mut regs, &mut counters, &mut set)
            .expect("enumerate");
        assert_eq!(n, 35, "{mib}: enumerated count");
        for (i, d) in set.iter().enumerate() {
            let (path, bid, sta, ids) = CENSUS[i];
            assert_eq!(d.path, path, "{mib}: entry {i} path");
            assert_eq!(d.dev_name_str(), bid.as_bytes(), "{mib}: {path} dev name",);
            assert_eq!(
                d.bus_id_str(),
                c_bus_id(path).as_bytes(),
                "{mib}: {path} bus id (SINGLE_NAME)",
            );
            assert_eq!(
                d.device_type,
                devices::BUS_TYPE_DEVICE,
                "{mib}: {path} type"
            );
            assert_eq!(d.sta, sta, "{mib}: {path} scan-time _STA");
            assert!(d.present, "{mib}: {path} present");
            assert_eq!(d.enabled, sta & 1 != 0, "{mib}: {path} enabled");
            assert_eq!(d.ids.n, ids.len(), "{mib}: {path} id count");
            for (k, want) in ids.iter().enumerate() {
                assert_eq!(d.ids.id(k), want.as_bytes(), "{mib}: {path} id {k}");
            }
        }
    }
}

/// Method `_STA` legs run through the interpreter (not skipped):
/// - LNKA `_STA` = `Return(IQST(PIRQ))`: PIRQRC byte 0x0A ⇒ bit7
///   clear ⇒ IQST returns 0x0B (QEMU `build_irq_status_method`).
/// - HPET `_STA`: VEND/PRD_ over SystemMemory — with VEND=0 (an
///   absent/broken HPET per the QEMU method) the device is NOT
///   enumerated and consumes no PNP0103 BUS-ID instance.
#[test]
fn f10a_sta_method_evaluation() {
    let ns = live_ns(256);
    let mut regs = LiveRegs::boot();
    let mut set = devices::DeviceSet::new();
    let mut counters = devices::HidCounters::new();
    devices::enumerate_devices(&ns, 1, &mut regs, &mut counters, &mut set).expect("enumerate");
    let lnka = set.iter().find(|d| d.path == "_SB_.LNKA").expect("LNKA");
    assert_eq!(lnka.sta, 0xb, "IQST over live PIRQRC bytes");
    let hpet = set.iter().find(|d| d.path == "_SB_.HPET").expect("HPET");
    assert_eq!(hpet.sta, 0xf, "VEND=0x8086a201 PRD_=1e7 => 0x0F");

    // Negative leg: VEND = 0 => the QEMU method returns 0 => the
    // device is !present and never enumerated.
    let mut dead = LiveRegs::boot();
    dead.hpet_id_lo = 0;
    let mut set2 = devices::DeviceSet::new();
    let mut counters2 = devices::HidCounters::new();
    let n = devices::enumerate_devices(&ns, 1, &mut dead, &mut counters2, &mut set2)
        .expect("enumerate");
    assert_eq!(n, 34, "HPET !_STA with VEND=0");
    assert!(set2.iter().all(|d| d.path != "_SB_.HPET"), "no HPET entry");
}

/// `acpi_ex_eisa_id_to_string` pinned on the fixture EISA dwords
/// (the ids_probe values): HPET _HID = 50450497 ⇒ "PNP0103".
#[test]
fn f10a_eisa_id_decoding() {
    // fixture _HID dwords (hidints_probe values on dsdt-256).
    assert_eq!(&devices::eisa_id_to_string(50450497), b"PNP0103");
    assert_eq!(&devices::eisa_id_to_string(50581569), b"PNP0303");
    assert_eq!(&devices::eisa_id_to_string(134926401), b"PNP0A08");
}

/// The scope-re-entry node identity (AML parse, fixed with F.10a):
/// a Device re-entered via `Scope` keeps ONE node; the DFS never
/// visits a device twice.
#[test]
fn f10a_no_duplicate_device_visits() {
    let ns = live_ns(256);
    let mut seen = std::collections::HashSet::new();
    devices::namespace_device_dfs(&ns, |e| {
        assert!(
            seen.insert(e.path_str().to_string()),
            "duplicate visit {}",
            e.path_str()
        );
        Ok(())
    })
    .unwrap();
    assert_eq!(seen.len(), 35);
}

/// F.10b: the fixed-hardware button objects — the scan.c:2869-2877
/// gates, the shared `acpi_bus_id_list` instance counters and the
/// `get_busid`/`acpi_set_pnp_ids` switch literals. Also the live
/// FADT decode of §1 of docs/design/f10b-button-input.md (flags
/// 0x84A5: power bit CLEAR, sleep bit SET ⇒ exactly one fixed
/// object on this VM family).
#[test]
fn f10b_fixed_button_scan() {
    for mib in [256u32, 512, 2048, 4096] {
        let ns = live_ns(mib);
        let mut regs = LiveRegs::boot();
        let mut set = devices::DeviceSet::new();
        let mut counters = devices::HidCounters::new();
        let n = devices::enumerate_devices(&ns, 1, &mut regs, &mut counters, &mut set)
            .expect("enumerate");
        assert_eq!(n, 35);

        // Live FADT flags for this VM family (fixture-identical).
        let fadt_bytes = std::fs::read(format!("{}fadt-2048.bin", FIX)).expect("fadt fixture");
        let fadt = acpi_parse::fadt::Fadt::parse(&fadt_bytes).expect("fadt parse");
        assert_eq!(fadt.flags, 0x84A5);
        let create_power = fadt.flags & acpi_parse::fadt::FADT_POWER_BUTTON == 0;
        let create_sleep = fadt.flags & acpi_parse::fadt::FADT_SLEEP_BUTTON == 0;
        assert!(create_power, "bit4 CLEAR: fixed power object created");
        assert!(!create_sleep, "bit5 SET: NO fixed sleep object");

        // acpi_bus_scan_fixed over the live gates.
        if create_power {
            let i = devices::add_fixed_device(&mut set, &mut counters, devices::FixedButton::Power)
                .expect("fixed power");
            assert_eq!(i, 35);
        }
        if create_sleep {
            devices::add_fixed_device(&mut set, &mut counters, devices::FixedButton::Sleep)
                .expect("fixed sleep");
        }
        assert_eq!(set.n, 36, "one fixed object on this family");
        let b = &set.devs[35];
        assert_eq!(b.path, "", "handle == NULL");
        assert_eq!(b.dev_name_str(), b"LNXPWRBN:00", "dev name via shared ida");
        assert_eq!(b.bus_id_str(), b"PWRF", "pnp.bus_id switch leg");
        assert_eq!(b.ids.n, 1, "single forced acpi_add_id");
        assert_eq!(b.ids.hid(), b"LNXPWRBN", "ACPI_BUTTON_HID_POWERF");
        assert_eq!(b.device_type, devices::BUS_TYPE_POWER_BUTTON);
        assert!(b.present && b.enabled, "ACPI_STA_DEFAULT");
        assert_eq!(b.sta, 0xF);
    }
}

/// The shared-counter threading: a SECOND instance of a hid already
/// in the namespace list continues the count (baseline
/// `acpi_bus_id_list` + `ida_alloc` lowest-free).
#[test]
fn f10b_fixed_instance_shares_id_list() {
    let ns = live_ns(256);
    let mut regs = LiveRegs::boot();
    let mut set = devices::DeviceSet::new();
    let mut counters = devices::HidCounters::new();
    devices::enumerate_devices(&ns, 1, &mut regs, &mut counters, &mut set).unwrap();
    // PNP0C01 instances 0..=N already exist (DRAC is PNP0C01:00;
    // the fixture has more PNP0C01 system devices) — a hypothetical
    // fixed button reusing an existing hid would append: use the
    // never-present SLEEP hid for the base case, then a second
    // POWER to show increment.
    devices::add_fixed_device(&mut set, &mut counters, devices::FixedButton::Power).unwrap();
    let i =
        devices::add_fixed_device(&mut set, &mut counters, devices::FixedButton::Sleep).unwrap();
    assert_eq!(set.devs[i].dev_name_str(), b"LNXSLPBN:00");
    assert_eq!(set.devs[i].bus_id_str(), b"SLPF");
    assert_eq!(set.devs[i].device_type, devices::BUS_TYPE_SLEEP_BUTTON);
    let i =
        devices::add_fixed_device(&mut set, &mut counters, devices::FixedButton::Power).unwrap();
    assert_eq!(
        set.devs[i].dev_name_str(),
        b"LNXPWRBN:01",
        "second instance"
    );
    assert_eq!(set.devs[i].bus_id_str(), b"PWRF");
}

/// The ACPICA fixed-event table: slot bookkeeping + the error legs
/// (evxface.c bounds/duplicate checks — the button probe's ENODEV
/// shapes).
#[test]
fn f10b_fixed_event_table() {
    use acpi_parse::fixed_events::{
        FixedEventError, FixedEventTable, ACPI_EVENT_POWER_BUTTON, ACPI_EVENT_SLEEP_BUTTON,
        ACPI_NUM_FIXED_EVENTS,
    };
    let mut t = FixedEventTable::NEW;
    for s in t.slots.iter() {
        assert!(!s.installed && !s.enabled);
    }
    t.install(ACPI_EVENT_POWER_BUTTON, 1).unwrap();
    t.install(ACPI_EVENT_SLEEP_BUTTON, 1).unwrap();
    // (F.13a enum re-pin: POWER=2, SLEEP=3 per actypes.h:721-727 —
    // the slot binds to the EVENT ID, not table order.)
    assert!(t.slots[ACPI_EVENT_POWER_BUTTON as usize].installed
        && t.slots[ACPI_EVENT_POWER_BUTTON as usize].enabled
        && t.slots[ACPI_EVENT_POWER_BUTTON as usize].handler_id == 1);
    assert_eq!(
        t.install(ACPI_EVENT_POWER_BUTTON, 1),
        Err(FixedEventError::AlreadyExists)
    );
    assert_eq!(
        t.install(ACPI_NUM_FIXED_EVENTS as u32, 1),
        Err(FixedEventError::BadParameter)
    );
    t.remove(ACPI_EVENT_POWER_BUTTON).unwrap();
    assert!(!t.slots[ACPI_EVENT_POWER_BUTTON as usize].installed);
    assert_eq!(
        t.remove(ACPI_EVENT_POWER_BUTTON),
        Err(FixedEventError::NotInstalled)
    );
}
