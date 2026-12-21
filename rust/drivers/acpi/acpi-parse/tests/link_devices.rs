//! Host differential cells for the ACPI PCI interrupt-link objects
//! (`link.rs`) and the F.9c-2 evaluator extensions (`exec.rs`) —
//! F.9c-2.
//!
//! The PRIMARY anchor is the LIVE captured DSDT fixtures
//! (tests/fixtures/acpi, one per VM memory size): the PNP0C0F link
//! devices, their `_PRS`/`_CRS`/`_DIS` methods over the live
//! `\_SB_.PCI0.SF8_.PIRQ` PCI_Config OperationRegion, and the IQCR/
//! IQST method-call programs are executed here exactly as the
//! payload will run them; expected link names/possible/current are
//! pinned against the reference goldens (the 16 "ACPI: PCI:
//! Interrupt link ... configured for IRQ N" lines, golden
//! L217-L232).

use acpi_parse::aml::{self, Kind, Namespace};
use acpi_parse::checksum_ok;
use acpi_parse::exec::RegionOps;
use acpi_parse::link::{self, LinkList};
use acpi_parse::AcpiResult;

/// Host stand-in for the live `\_SB_.PCI0.SF8_.PIRQ` PCI_Config
/// region (space 2, addr 0x60, len 0xc): bytes 0x60..0x63 = PIRQRC
/// A-D, 0x64..0x67 the reserved gap, 0x68..0x6b = PIRQRC E-H
/// (PRQE-H NamedFields sit at bit offsets 64..88). Boot fixture
/// values = the live q35 low nibbles {A,A,B,B,A,A,B,B} (golden
/// L217-L224), bit7 clear (no "disabled" golden lines).
struct FixtureRegs {
    cfg: [u8; 12],
    reads: usize,
    writes: usize,
}

impl FixtureRegs {
    fn boot() -> Self {
        FixtureRegs {
            cfg: [
                0x0A, 0x0A, 0x0B, 0x0B, 0x00, 0x00, 0x00, 0x00, 0x0A, 0x0A, 0x0B, 0x0B,
            ],
            reads: 0,
            writes: 0,
        }
    }
}

impl RegionOps for FixtureRegs {
    fn pci_cfg_read(&mut self, adrs: &[u32], reg: u64, bits: u8) -> AcpiResult<u64> {
        assert_eq!(adrs, &[0x001F_0000u32], "PIRQ region _ADR chain");
        assert_eq!(bits, 8, "PRQx NamedField width");
        assert!((0x60..0x6C).contains(&reg), "region window: {reg:#x}");
        self.reads += 1;
        Ok(self.cfg[reg as usize - 0x60] as u64)
    }
    fn pci_cfg_write(&mut self, adrs: &[u32], reg: u64, bits: u8, val: u64) -> AcpiResult<()> {
        assert_eq!(adrs, &[0x001F_0000u32]);
        assert_eq!(bits, 8);
        assert!((0x60..0x6C).contains(&reg), "region window: {reg:#x}");
        self.writes += 1;
        self.cfg[reg as usize - 0x60] = val as u8;
        Ok(())
    }
}

/// F.9c-2 anchor: the full `acpi_pci_link_init` + DFS-attach chain
/// over the LIVE fixtures. Expected state is pinned against golden
/// L217-L232 (reference-{m256,m512,defconfig,m4096}-boot.log): 16
/// "Interrupt link LNKA..GSIA… configured for IRQ N" lines, order
/// LNKA..H then GSIA..H; LNKA-H active = And(live PIRQRC, 0xF) =
/// {10,10,11,11,10,10,11,11}; GSIA-H 16..23 static. `_PRS`: LNKA-H
/// ExtIRQ {5,10,11}, GSIA-H {16+i}.
#[test]
fn f9c2_live_link_objects() {
    for mib in [256u32, 512, 2048, 4096] {
        let ns = live_ns(mib);
        let mut regs = FixtureRegs::boot();
        let mut list = LinkList::new();
        // (name, active, enabled, registered-at-render) per pr_info.
        let mut rendered: Vec<([u8; 8], u32, bool, bool)> = Vec::new();
        let n = link::acpi_pci_link_init_all(&ns, &mut regs, &mut list, &mut |l| {
            rendered.push((l.name, l.active, l.enabled, l.registered));
        })
        .unwrap_or_else(|e| panic!("{mib}: link init failed: {e:?}"));
        assert_eq!(n, 16, "{mib}: acpi_link_list length (golden 16)");
        assert_eq!(list.count, 16);
        assert_eq!(rendered.len(), 16, "{mib}: one pr_info pair per link");

        let expect = [
            ("LNKA", 10u32),
            ("LNKB", 10),
            ("LNKC", 11),
            ("LNKD", 11),
            ("LNKE", 10),
            ("LNKF", 10),
            ("LNKG", 11),
            ("LNKH", 11),
            ("GSIA", 16),
            ("GSIB", 17),
            ("GSIC", 18),
            ("GSID", 19),
            ("GSIE", 20),
            ("GSIF", 21),
            ("GSIG", 22),
            ("GSIH", 23),
        ];
        for (i, (name, active)) in expect.into_iter().enumerate() {
            let l = &list.links[i];
            assert_eq!(l.name_str(), name, "{mib}: link {i} name (bid)");
            assert_eq!(l.active, active, "{mib}: {name} irq.active");
            assert!(l.enabled, "{mib}: {name} status.enabled (_STA bit1)");
            assert!(l.registered, "{mib}: {name} list_add_tail");
            assert!(l.dis_evaluated, "{mib}: {name} _DIS evaluated (:752)");
            let uid = if i < 8 { i as u64 } else { 0x10 + i as u64 - 8 };
            assert_eq!(l.uid, uid, "{mib}: {name} _UID");
            // Render happens INSIDE add(): before list_add_tail.
            assert_eq!(rendered[i].0, l.name);
            assert_eq!(rendered[i].1, active);
            assert!(rendered[i].2, "{mib}: {name} render enabled");
            assert!(!rendered[i].3, "{mib}: {name} render precedes register");
            // possible[]: LNKA-H ExtIRQ {5,10,11}; GSIA-H {16+i}.
            if i < 8 {
                assert_eq!(l.possible_count, 3, "{mib}: {name} _PRS count");
                assert_eq!(&l.possible[..3], &[5, 10, 11], "{mib}: {name} possible");
            } else {
                assert_eq!(l.possible_count, 1, "{mib}: {name} _PRS count");
                assert_eq!(l.possible[0], 16 + i as u32 - 8, "{mib}: {name} possible");
            }
        }

        // Hardware side effects: `_DIS` = Or(PRQx, 0x80, PRQx) set
        // bit7 on all eight live PIRQRC registers (indices 0..4 =
        // PIRQRC A-D, 8..12 = E-H; 4..8 is the reserved gap and is
        // never written), low nibble kept; the GSI links' `_DIS`
        // bodies are inert (no access).
        let boot = FixtureRegs::boot();
        for k in 0..4usize {
            assert_eq!(
                regs.cfg[k],
                boot.cfg[k] | 0x80,
                "{mib}: PIRQRC A-D {k} post-_DIS"
            );
            assert_eq!(
                regs.cfg[8 + k],
                boot.cfg[8 + k] | 0x80,
                "{mib}: PIRQRC E-H {k} post-_DIS"
            );
            assert_eq!(
                regs.cfg[4 + k],
                boot.cfg[4 + k],
                "{mib}: gap byte untouched"
            );
        }
        // Region access census: per LNKA-H link _STA read + _CRS
        // (IQCR arg) read + _DIS RMW (1 read + 1 write) = 3 reads +
        // 1 write; GSIA-H touch nothing (default _STA 15, static
        // _PRS/_CRS, inert _DIS).
        assert_eq!(regs.reads, 24, "{mib}: config reads");
        assert_eq!(regs.writes, 8, "{mib}: config writes");
    }
}

/// The `!status.enabled` leg: bit7 in a live PIRQRC register makes
/// `_STA` = IQST → 9 (present, functioning, NOT enabled) — the link
/// still gets BOTH pr_info lines (:736 then :746), still registers
/// with its active IRQ, still gets `_DIS`; the golden logs have no
/// disabled lines because all bits read clear at boot.
#[test]
fn f9c2_live_link_disabled_status() {
    let ns = live_ns(256);
    let mut regs = FixtureRegs::boot();
    regs.cfg[2] |= 0x80; // LNKC's PIRQRC disabled bit set pre-boot
    let mut list = LinkList::new();
    let mut rendered: Vec<([u8; 8], bool)> = Vec::new();
    let names = [
        "LNKA", "LNKB", "LNKC", "LNKD", "LNKE", "LNKF", "LNKG", "LNKH", "GSIA", "GSIB", "GSIC",
        "GSID", "GSIE", "GSIF", "GSIG", "GSIH",
    ];
    let n = link::acpi_pci_link_init_all(&ns, &mut regs, &mut list, &mut |l| {
        rendered.push((l.name, l.enabled));
    })
    .unwrap();
    assert_eq!(n, 16);
    for (i, name) in names.iter().enumerate() {
        assert_eq!(
            core::str::from_utf8(&rendered[i].0[..4]).unwrap(),
            *name,
            "render order"
        );
        let want_enabled = *name != "LNKC";
        assert_eq!(list.links[i].enabled, want_enabled, "{name} enabled");
        assert_eq!(rendered[i].1, want_enabled, "{name} render flag");
    }
    assert_eq!(list.links[2].active, 11, "disabled link still reads _CRS");
}

/// `link_possible` unit semantics (pci_link.c:82-151 + the
// acpi_rs_decode_bitmask bit-index fill): small-IRQ mask holes and
/// the terminate-on-first-non-blank rule.
#[test]
fn f9c2_link_possible_descriptor_legs() {
    use acpi_parse::resources;

    // START_DEPENDENT (0x08 = code 1 len 0) then small IRQ mask
    // 0x0C20 = {5,10,11} ((4<<3)|2 = 0x22 + LE16 mask), EndTag 0x79.
    let buf = [0x08u8, 0x22, 0x20, 0x0C, 0x79, 0x00];
    let mut out = [0u32; 16];
    assert_eq!(resources::link_possible(&buf, &mut out).unwrap(), 3);
    assert_eq!(&out[..3], &[5, 10, 11]);

    // mask 0 is blank → continue; a LATER ExtIRQ descriptor fills.
    let buf = [
        0x22u8, 0x00, 0x00, 0x89, 0x0A, 0x00, 0x09, 0x02, 16, 0, 0, 0, 23, 0, 0, 0, 0x79, 0x00,
    ];
    let mut out = [0u32; 16];
    assert_eq!(resources::link_possible(&buf, &mut out).unwrap(), 2);
    assert_eq!(&out[..2], &[16, 23]);

    // IRQ-0 hole: mask 0x0009 → interrupts {0,3}; upstream keeps the
    // index alignment (continue on zero) → possible = {hole, 3},
    // count 1.
    let buf = [0x22u8, 0x09, 0x00, 0x79, 0x00];
    let mut out = [0u32; 16];
    assert_eq!(resources::link_possible(&buf, &mut out).unwrap(), 1);
    assert_eq!(out[0], 0); // untouched hole slot
    assert_eq!(out[1], 3);

    // Terminate on FIRST non-BLANK descriptor even when all its
    // entries are invalid: mask 0x0001 (interrupt_count 1, not
    // blank) → the ExtIRQ is never examined; count 0.
    let buf = [
        0x22u8, 0x01, 0x00, 0x89, 0x06, 0x00, 0x09, 0x01, 22, 0, 0, 0, 0x79, 0x00,
    ];
    let mut out = [0u32; 16];
    assert_eq!(resources::link_possible(&buf, &mut out).unwrap(), 0);
    assert_eq!(out[0], 0);
}

/// `acpi_pci_link_allocate` (pci_link.c:534-599) over the
/// live fixtures: GSIA/GSIG (single possible, empty _SRS)
/// enable at their static IRQs; LNKA keeps its _CRS-active
/// 10 on the penalty tie (reverse iteration, strict-better
/// only). The _SRS evaluation must not fail and the active
/// IRQ must be re-read from _CRS.
#[test]
fn f9c2_allocate_irq_gsia_gsig_lnka() {
    for mib in [256u32, 512, 2048, 4096] {
        let ns = live_ns(mib);
        let mut regs = FixtureRegs::boot();
        let mut list = LinkList::new();
        let n = link::acpi_pci_link_init_all(&ns, &mut regs, &mut list, &mut |_| {})
            .unwrap_or_else(|e| panic!("{mib}: link init failed: {e:?}"));
        assert_eq!(n, 16);
        let mut isa_penalty = link::isa_irq_penalty();
        let mut resbuf = [0u8; 256];
        let mut out = [0u8; 64];
        // GSIA (index 8) -> 16; GSIG (index 14) -> 22.
        assert_eq!(
            link::allocate_irq(&ns, &mut regs, &mut list, 8, 9, 4096, &mut isa_penalty, &mut resbuf, &mut out).unwrap(),
            16,
            "{mib}: GSIA"
        );
        assert!(list.links[8].initialized);
        assert_eq!(list.links[8].active, 16);
        assert_eq!(
            link::allocate_irq(&ns, &mut regs, &mut list, 14, 9, 4096, &mut isa_penalty, &mut resbuf, &mut out).unwrap(),
            22,
            "{mib}: GSIG"
        );
        assert!(list.links[14].initialized);
        // LNKA: possible [5,10,11], active 10 (PIRQRC
        // bit) — penalty tie between 10 and 11 keeps 10.
        assert_eq!(
            link::allocate_irq(&ns, &mut regs, &mut list, 0, 9, 4096, &mut isa_penalty, &mut resbuf, &mut out).unwrap(),
            10,
            "{mib}: LNKA keeps active on penalty tie"
        );
        // _PRS flag decode: GSIA is an EXTENDED_IRQ
        // descriptor (flag 0x09: level, active-low).
        assert_eq!(list.links[8].resource_type, 2);
        assert_eq!(list.links[8].triggering, 1);
        assert_eq!(list.links[8].polarity, 2);
    }
}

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

/// F.9c-2 groundwork: pin the LIVE namespace shapes the link walk
/// consumes — the 16 PNP0C0F devices in namespace order, the PRQx
/// Field objects (region namestring bytes, bit offsets), the PIRQ
/// OperationRegion and the SF8_ `_ADR`.
#[test]
fn f9c2_live_link_shapes() {
    for mib in [256u32, 512, 2048, 4096] {
        let ns = live_ns(mib);

        // PIRQ region.
        let r = ns
            .find("_SB_.PCI0.SF8_.PIRQ")
            .unwrap_or_else(|| panic!("{mib}: PIRQ region missing"));
        assert_eq!(r.kind, Kind::Region);
        let (space, addr, len) = r.region_info().unwrap();
        println!(
            "mib{mib} region space={space} addr={addr:#x} len={len:#x} raw={:02x?}",
            r.raw
        );

        // SF8_ device _ADR.
        let adr = ns
            .find("_SB_.PCI0.SF8_._ADR")
            .unwrap_or_else(|| panic!("{mib}: SF8_._ADR missing"));
        println!("mib{mib} _ADR={:#x}", adr.int().unwrap());

        // PRQA field: raw region namestring bytes + bit off/width.
        for (name, off) in [
            ("PRQA", 0u64),
            ("PRQB", 8),
            ("PRQC", 16),
            ("PRQD", 24),
            ("PRQE", 64),
            ("PRQF", 72),
            ("PRQG", 80),
            ("PRQH", 88),
        ] {
            let e = ns
                .find(&format!("_SB_.{name}"))
                .unwrap_or_else(|| panic!("{mib}: {name} missing"));
            assert_eq!(e.kind, Kind::Field);
            let (raw, bit_off, bits) = e
                .field_info()
                .unwrap_or_else(|| panic!("{mib}: {name} field_info missing (raw={:02x?})", e.raw));
            println!("mib{mib} {name} region-raw={raw:02x?} off={bit_off} bits={bits}");
            assert_eq!(bit_off, off, "{mib}: {name} bit offset");
            assert_eq!(bits, 8, "{mib}: {name} bit width");
        }

        // IQCR: flags + body.
        let iqcr = ns.find("_SB_.IQCR").expect("IQCR");
        let (flags, body) = iqcr.method().unwrap();
        println!("mib{mib} IQCR flags={flags:#x} body={body:02x?}");

        // LNKA._CRS: method, body = Return(IQCR(PRQA)).
        let crs = ns.find("_SB_.LNKA._CRS").expect("LNKA._CRS");
        let (flags, body) = crs.method().unwrap();
        println!("mib{mib} LNKA._CRS flags={flags:#x} body={body:02x?}");

        // LNKA._DIS: Or(PRQA, 0x80, PRQA).
        let dis = ns.find("_SB_.LNKA._DIS").expect("LNKA._DIS");
        let (_, body) = dis.method().unwrap();
        println!("mib{mib} LNKA._DIS body={body:02x?}");

        // GSIA._CRS: static Buf NAME.
        let g = ns.find("_SB_.GSIA._CRS").expect("GSIA._CRS");
        println!(
            "mib{mib} GSIA._CRS kind={:?} buf={:02x?}",
            g.kind,
            g.buf().unwrap_or(&[])
        );
    }
}
