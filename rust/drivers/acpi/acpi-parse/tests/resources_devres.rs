//! F.10c host cells: the generic-device `_CRS` → `struct resource`
//! converter (`acpi_dev_get_resources`, drivers/acpi/resource.c) over
//! the LIVE DSDT fixtures.
//!
//! The expected tables below were derived INDEPENDENTLY of the Rust
//! converter: each fixture `_CRS` buffer was hex-dumped from the
//! namespace and decoded by a standalone script applying the pinned
//! upstream rules (acpi_decode_space / acpi_dev_get_ioresource /
//! acpi_dev_get_irqresource / the wire layouts from
//! drivers/acpi/acpica/amlresrc.h + the descriptor codes from
//! drivers/acpi/acpica/aclocal.h:1126-1137). The two agree; both are
//! pinned here (e.g. the RTC `22 00 01` IRQNoFlags(mask 0x0100) →
//! gsi 8 with the ACPICA no-flags defaults EDGE/HIGH/EXCLUSIVE →
//! IORESOURCE_IRQ|HIGHEDGE, register_gsi identity 8).

use acpi_parse::aml::{self, Namespace};
use acpi_parse::checksum_ok;
use acpi_parse::devices;
use acpi_parse::exec::RegionOps;
use acpi_parse::resources::{self, DevRes, DevResList};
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

/// Live-region state (identical to devices_scan.rs: the PIRQRC boot
/// bytes + the HPET ID halves — the `_STA`-evaluating devices).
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

/// The q35 override policy (identical posture to the pnp crate's
/// Q35Policy: MP identity rows edge/high, no DMI rows, no Zen).
struct Q35Policy;

impl resources::IrqOverridePolicy for Q35Policy {
    fn dmi_match(&self, _row: usize) -> bool {
        false
    }
    fn int_src_ovr(&self, _gsi: u32) -> bool {
        false
    }
    fn zen(&self) -> bool {
        false
    }
    fn override_irq(&self, gsi: u32) -> Option<(bool, bool)> {
        if gsi < 16 {
            Some((false, false)) // mp_INT identity row: edge, high
        } else {
            None
        }
    }
    fn register_gsi(&self, gsi: u32) -> Option<u64> {
        if gsi < 16 {
            Some(u64::from(gsi))
        } else {
            panic!("out-of-model acpi_register_gsi gsi {gsi}")
        }
    }
}

// Flag shorthands (resource crate values).
const IO16: u64 = resource::IORESOURCE_IO | resource::IORESOURCE_IO_16BIT_ADDR;
const IO_WIN: u64 = IO16 | resource::IORESOURCE_WINDOW;
const MEM_WIN: u64 =
    resource::IORESOURCE_MEM | resource::IORESOURCE_MEM_WRITEABLE | resource::IORESOURCE_WINDOW;
const MEM: u64 = resource::IORESOURCE_MEM;
const BUS_WIN: u64 = resource::IORESOURCE_BUS | resource::IORESOURCE_WINDOW;
const IRQ_HIGHEDGE: u64 = resource::IORESOURCE_IRQ | resource::IORESOURCE_IRQ_HIGHEDGE;

fn boot_set(
    ns: &'static Namespace<'static>,
) -> (devices::DeviceSet<'static>, LiveRegs, devices::HidCounters) {
    let mut regs = LiveRegs::boot();
    let mut counters = devices::HidCounters::new();
    let mut set = devices::DeviceSet::new();
    devices::enumerate_devices(ns, 1, &mut regs, &mut counters, &mut set).unwrap();
    (set, regs, counters)
}

fn fixture_crs(
    ns: &'static Namespace<'static>,
    set: &devices::DeviceSet<'_>,
    want: &[u8],
) -> Option<&'static [u8]> {
    let d = set.iter().find(|d| d.dev_name_str() == want)?;
    ns.find(&format!("{}.{}", d.path, "_CRS"))
        .and_then(|e| e.buf())
}

/// The per-mib host-bridge MEM window bounds (below-4G starts at
/// the e820 gap after the below-4G RAM + its reserved tail —
/// min(configured,2G) here; above-4G at 4G + above-4G RAM, 32
/// GiB long) — the fixture truth from the hex dumps.
fn windows(mib: u32) -> (u64, u64, u64) {
    match mib {
        256 => (0x1000_0000, 0x1_0000_0000, 0x8_FFFF_FFFF),
        512 => (0x2000_0000, 0x1_0000_0000, 0x8_FFFF_FFFF),
        2048 => (0x8000_0000, 0x1_0000_0000, 0x8_FFFF_FFFF),
        4096 => (0x8000_0000, 0x1_8000_0000, 0x9_7FFF_FFFF),
        _ => panic!("no fixture for {mib} MiB"),
    }
}

fn check_rows(mib: u32, dev: &str, got: &DevResList, want: &[(u64, u64, u64)]) {
    assert_eq!(got.nres, want.len(), "{mib}: {dev} nres");
    for (i, (s, e, f)) in want.iter().enumerate() {
        let DevRes { start, end, flags } = got.res[i];
        assert_eq!(
            (start, end, flags),
            (*s, *e, *f),
            "{mib}: {dev} res[{i}] = [{start:#x}-{end:#x} flags {flags:#x}], want [{s:#x}-{e:#x} {f:#x}]"
        );
    }
}

#[test]
fn f10c_devres_fixture_tables() {
    for mib in [256u32, 512, 2048, 4096] {
        let ns: &'static Namespace<'static> = Box::leak(Box::new(live_ns(mib)));
        let (set, _regs, _cnt) = boot_set(ns);
        let (mem_lo, q_lo, q_hi) = windows(mib);

        let pci0 = fixture_crs(ns, &set, b"PNP0A08:00").expect("PCI0 _CRS");
        let got = resources::acpi_dev_resources(pci0, &Q35Policy).expect("PCI0 convert");
        let want: [(u64, u64, u64); 8] = [
            (0x0, 0xFF, BUS_WIN),
            (0xCF8, 0xCFF, IO16),
            (0x0, 0xCF7, IO_WIN),
            (0xD00, 0xFFFF, IO_WIN),
            (0xA_0000, 0xB_FFFF, MEM_WIN),
            (mem_lo, 0xAFFF_FFFF, MEM_WIN),
            (0xC000_0000, 0xFEBF_FFFF, MEM_WIN),
            (q_lo, q_hi, MEM_WIN),
        ];
        check_rows(mib, "PNP0A08:00", &got, &want);
        assert_eq!(got.nwarn, 0, "{mib}: PCI0 warns");

        let fwcfg = fixture_crs(ns, &set, b"QEMU0002:00").expect("FWCFG _CRS");
        let got = resources::acpi_dev_resources(fwcfg, &Q35Policy).unwrap();
        check_rows(mib, "QEMU0002:00", &got, &[(0x510u64, 0x51Bu64, IO16)]);
        assert_eq!(got.nwarn, 0);

        let rtc = fixture_crs(ns, &set, b"PNP0B00:00").expect("RTC _CRS");
        let got = resources::acpi_dev_resources(rtc, &Q35Policy).unwrap();
        check_rows(
            mib,
            "PNP0B00:00",
            &got,
            &[(0x70u64, 0x77u64, IO16), (0x8u64, 0x8u64, IRQ_HIGHEDGE)],
        );
        assert_eq!(got.nwarn, 0, "{mib}: RTC gsi 8 matches the mp row");

        let hpet = fixture_crs(ns, &set, b"PNP0103:00").expect("HPET _CRS");
        let got = resources::acpi_dev_resources(hpet, &Q35Policy).unwrap();
        check_rows(
            mib,
            "PNP0103:00",
            &got,
            &[(0xFED0_0000u64, 0xFED0_03FFu64, MEM)],
        );
        assert_eq!(got.nwarn, 0);

        let drac = fixture_crs(ns, &set, b"PNP0C01:00").expect("DRAC _CRS");
        let got = resources::acpi_dev_resources(drac, &Q35Policy).unwrap();
        check_rows(
            mib,
            "PNP0C01:00",
            &got,
            &[(0xB000_0000u64, 0xBFFF_FFFFu64, MEM_WIN)],
        );
        assert_eq!(got.nwarn, 0);

        // The fixed power button: NO _CRS child (the fixed objects
        // carry handle == NULL; upstream skips the walk by
        // device_type anyway) — the enum leg's count-0 leg.
        assert!(fixture_crs(ns, &set, b"LNXPWRBN:00").is_none());
    }
}

/// `acpi_platform_adjust_resources` over the fixture tables: the
/// union leg NEVER fires here (merged == 0, table + count unchanged)
/// — the payload sentinel posture (merge > 0 ⇒ out-of-model) is
/// honest precisely because of this cell.
#[test]
fn f10c_adjust_noop_on_fixtures() {
    for mib in [256u32, 512, 2048, 4096] {
        let ns: &'static Namespace<'static> = Box::leak(Box::new(live_ns(mib)));
        let (set, _regs, _cnt) = boot_set(ns);
        for dev in [
            b"PNP0A08:00".as_slice(),
            b"QEMU0002:00".as_slice(),
            b"PNP0B00:00".as_slice(),
            b"PNP0103:00".as_slice(),
            b"PNP0C01:00".as_slice(),
        ] {
            let crs = fixture_crs(ns, &set, dev).expect("fixture _CRS");
            let mut list = resources::acpi_dev_resources(crs, &Q35Policy).unwrap();
            let before: Vec<(u64, u64, u64)> = list
                .res
                .iter()
                .take(list.nres)
                .map(|r| (r.start, r.end, r.flags))
                .collect();
            let mut cnt = list.nres;
            let merged = resources::adjust_resources(&mut list.res, &mut cnt);
            assert_eq!(merged, 0, "{mib}: {dev:?} merged");
            assert_eq!(cnt, before.len(), "{mib}: {dev:?} count");
            let after: Vec<(u64, u64, u64)> = list
                .res
                .iter()
                .take(cnt)
                .map(|r| (r.start, r.end, r.flags))
                .collect();
            assert_eq!(before, after, "{mib}: {dev:?} table");
        }
    }
}

/// A descriptor-sized buffer: header + `dlen` bytes (the `head`
/// three bytes exactly, zero padding).
fn sized(head: [u8; 3], dlen: usize) -> Vec<u8> {
    let mut v = head.to_vec();
    v.resize(3 + dlen, 0);
    v
}

/// The out-of-model descriptor shapes: fail loud (never a silent
/// continue with a wrong entry list). Descriptor codes per
/// drivers/acpi/acpica/aclocal.h:1126-1137.
#[test]
fn f10c_out_of_model_shapes() {
    let cases: &[(Vec<u8>, AcpiErr)] = &[
        // ExtInterrupt 0x89 (Consumer, one GSI).
        (sized([0x89, 0x06, 0x00], 6), AcpiErr::AmlBadOpcode(0x89)),
        // GenericRegister 0x82 (NOT an EndTag — ACPI_RESOURCE_NAME_-
        // GENERIC_REGISTER; the frozen walk_pnp_crs 0x82-EndTag
        // convention is NOT reproduced here: the fixture family
        // never contains 0x82, so mis-decoding it is forbidden).
        (sized([0x82, 0x00, 0x00], 0), AcpiErr::AmlBadOpcode(0x82)),
        // Memory32 0x85.
        (sized([0x85, 0x0c, 0x00], 12), AcpiErr::AmlBadOpcode(0x85)),
        // Memory24 small-form is type 4… the LARGE Memory24 0x81:
        (sized([0x81, 0x09, 0x00], 9), AcpiErr::AmlBadOpcode(0x81)),
        // Vendor large 0x84.
        (sized([0x84, 0x04, 0x00], 4), AcpiErr::AmlBadOpcode(0x84)),
        // WordBusNumber 0x83 (fixture uses the 0x88 Address16 form
        // for the bus window; the 0x83 leg is unmodeled).
        (sized([0x83, 0x0d, 0x00], 13), AcpiErr::AmlBadOpcode(0x83)),
        // ExtAddressSpace 0x8B.
        (sized([0x8b, 0x2c, 0x00], 44), AcpiErr::AmlBadOpcode(0x8b)),
        // GPIO 0x8C / PinFunction 0x8D / SerialBus 0x8E.
        (sized([0x8c, 0x0b, 0x00], 11), AcpiErr::AmlBadOpcode(0x8c)),
        // Truncated small IO (len 7, two data bytes present).
        (vec![0x47, 0x01, 0x10], AcpiErr::AmlTruncated),
        // No EndTag at all (one complete small IO).
        (
            vec![0x47, 0x01, 0x10, 0x05, 0x10, 0x05, 0x01, 0x0c],
            AcpiErr::AmlTruncated,
        ),
        // Empty buffer.
        (vec![], AcpiErr::AmlTruncated),
    ];
    for (bytes, want) in cases {
        match resources::acpi_dev_resources(bytes, &Q35Policy) {
            Err(g) => assert_eq!(&g, want, "bytes {bytes:02x?}"),
            Ok(l) => panic!("bytes {bytes:02x?} accepted: nres={}", l.nres),
        }
    }
    // EndTag not last: the walk_pnp_crs posture (position check) is
    // the error leg.
    let bad = &[
        0x47u8, 0x01, 0x10, 0x05, 0x10, 0x05, 0x01, 0x0c, 0x79, 0x00, 0x79, 0x00,
    ];
    match resources::acpi_dev_resources(bad, &Q35Policy) {
        Err(AcpiErr::AmlPackageLimit) => {}
        Err(other) => panic!("end-tag position: bad error {other:?}"),
        Ok(_) => panic!("end-tag position: wrongly accepted"),
    }
}

/// The valid_IRQ leg: gsi 0/2 in an IRQ mask yield the
/// `irqresource_disabled` entries (COUNTED, flags DISABLED|UNSET,
/// register_gsi never run) — not silent drops. (The DISABLED mem/io
/// drops are the acpi_dev_resource_* return-false legs, exercised on
/// the fixture family by the absence of such entries above.)
#[test]
fn f10c_disabled_irq_leg_counted() {
    // small IRQ (0x22 = type 4, len 2) mask bits 0 and 2.
    let bytes = &[0x22u8, 0x05, 0x00, 0x79, 0x00];
    let list = resources::acpi_dev_resources(bytes, &Q35Policy).unwrap();
    assert_eq!(list.nres, 2);
    assert_eq!(list.nwarn, 0);
    for (i, gsi) in [0u64, 2].iter().enumerate() {
        assert_eq!(list.res[i].start, *gsi);
        assert_eq!(list.res[i].end, *gsi);
        assert_eq!(
            list.res[i].flags,
            resource::IORESOURCE_IRQ | resource::IORESOURCE_DISABLED | resource::IORESOURCE_UNSET,
            "gsi {gsi} flags"
        );
    }
}
