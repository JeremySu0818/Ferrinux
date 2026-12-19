//! Host differential tests for the acpi-parse slice against the
//! captured firmware fixtures (tests/fixtures/acpi, see
//! PROVENANCE.md) plus synthetic tables pinning every offset/width
//! constant. Expected values were derived from the frozen baseline's
//! own struct layouts (offsetof via actbl.h) and the independent
//! offline AML walker — then cross-checked against the golden boot
//! lines (L183 GPE block 00-3F, L189-195 bus resources).

use acpi_parse::aml::{self, Elem, Kind, Namespace};
use acpi_parse::fadt::Fadt;
use acpi_parse::resources::{first_link_irq, walk_resources, ResType};
use acpi_parse::tables;
use acpi_parse::{checksum_ok, AcpiErr};

const FIX: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../../../tests/fixtures/acpi/"
);

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{FIX}{name}")).expect("fixture present")
}

/// Full DSDT table image -> (rev, AML body).
fn dsdt(name: &str) -> (Vec<u8>, u8) {
    let t = fixture(name);
    assert!(&t[..4] == b"DSDT", "fixture is a DSDT image");
    assert!(checksum_ok(&t), "fixture checksum");
    let len = u32::from_le_bytes([t[4], t[5], t[6], t[7]]) as usize;
    assert_eq!(len, t.len(), "declared length");
    let rev = t[8];
    (t, rev)
}

fn parse_size(mib: u32) -> Namespace<'static> {
    // Leak per-size fixture: tests need the AML to outlive the
    // borrow-free helper API; sizes are ~8.5 KiB.
    let (tbl, rev) = dsdt(&format!("dsdt-{mib}.aml"));
    let body: &'static [u8] = Box::leak(tbl[36..].to_vec().into_boxed_slice());
    let mut ns: Namespace<'static> = Namespace::new();
    let n = aml::parse_namespace(body, rev, &mut ns).expect("clean parse");
    assert_eq!(n, ns.len());
    ns
}

#[test]
fn fixtures_checksum_and_frame() {
    for m in [256u32, 512, 2048, 4096] {
        let (t, rev) = dsdt(&format!("dsdt-{m}.aml"));
        assert_eq!(rev, 1, "DSDT rev 1 (ACPI-1.0 strings)");
        assert_eq!(&t[28..32], b"BXPC", "creator id");
    }
    assert!(checksum_ok(&fixture("fadt-2048.bin")));
}

#[test]
fn namespace_count_and_structure_all_sizes() {
    // 267 (scope-re-entry dedup, F.10a): the historical pin was 279,
    // which double-counted the 12 re-entered Scope nodes (the DSDT
    // re-enters `\`, `_SB_` x5, `_SB_.PCI0` x5, `_GPE`; the old count
    // = 241 unique dict keys + 15 scope nodes + 23 ACPICA-model
    // nodes). ACPICA node identity (`acpi_ns_lookup`) makes a Scope/
    // Device redeclaration target the SAME node, so the namespace now
    // holds exactly the unique nodes: 267 total = 264 objects + 3
    // scope nodes (`\`, `_SB_`, `_GPE`).
    for m in [256u32, 512, 2048, 4096] {
        let ns = parse_size(m);
        assert_eq!(ns.len(), 267, "namespace entries for {m} MiB");
        let n = |k: Kind| ns.iter().filter(|e| e.kind == k).count();
        assert_eq!(n(Kind::Scope), 3, "unique scope nodes (`\\`, _SB_, _GPE)");
        assert_eq!(n(Kind::Device), 35);
        assert_eq!(n(Kind::Method), 80);
        assert_eq!(n(Kind::Processor), 4);
        assert_eq!(n(Kind::Region), 7);
        assert_eq!(n(Kind::Field), 24, "named fields (ACPICA nodes)");
        assert_eq!(n(Kind::Int), 60);
        assert_eq!(n(Kind::Str), 9);
        assert_eq!(n(Kind::Buf), 40);
        assert_eq!(n(Kind::Pkg), 5);
        assert_eq!(ns.find("").unwrap().kind, Kind::Scope);
        assert_eq!(ns.find("DBUG").unwrap().kind, Kind::Method);
        assert_eq!(ns.find("_SB_").unwrap().kind, Kind::Scope);
        assert_eq!(ns.find("_SB_.PCI0").unwrap().kind, Kind::Device);
        assert_eq!(ns.find("_SB_.PCI0._OSC").unwrap().kind, Kind::Method);
        assert_eq!(ns.find("_SB_.PCI0.EDSM").unwrap().kind, Kind::Method);
        assert_eq!(ns.find("_SB_.DRAC").unwrap().kind, Kind::Device);
        assert_eq!(ns.find("_PIC").unwrap().kind, Kind::Method);
        assert_eq!(ns.find("_SB_.PCI0._PRT").unwrap().kind, Kind::Method);
        assert_eq!(ns.find("_SB_.IQST").unwrap().kind, Kind::Method);
        assert_eq!(ns.find("_SB_.LNKA").unwrap().kind, Kind::Device);
        assert_eq!(ns.find("_SB_.LNKA._STA").unwrap().kind, Kind::Method);
        // Field objects attach to the existing region node (no
        // duplicate), and NamedFields carry their bit widths.
        assert_eq!(
            ns.iter()
                .filter(|e| e.path_str() == "_SB_.PCI0.PCST")
                .count(),
            1,
            "Field(PRST) attaches to region, no dup node"
        );
        assert_eq!(ns.find("_SB_.PCI0.PCST").unwrap().kind, Kind::Region);
        assert_eq!(ns.find("_SB_.PCI0.BNUM").unwrap().aux, 32);
        assert_eq!(ns.find("_SB_.PCI0.PIDX").unwrap().aux, 32);
        assert_eq!(ns.find("_SB_.PCI0.PRES.CPEN").unwrap().aux, 1);
        assert_eq!(ns.find("_SB_.PCI0.PRES.CSEL").unwrap().aux, 32);
        assert_eq!(ns.find("_SB_.PCI0.PRES.CDAT").unwrap().aux, 32);
        assert_eq!(ns.find("_SB_.PRQA").unwrap().aux, 8);
    }
}

#[test]
fn pci_host_bridge_ids() {
    let ns = parse_size(2048);
    // EISA IDs per QEMU q35 DSDT (aml_build.c pci_host_bridge):
    // _HID 0x080AD041, _CID 0x030AD041.
    assert_eq!(ns.find("_SB_.PCI0._HID").unwrap().int(), Some(0x080A_D041));
    assert_eq!(ns.find("_SB_.PCI0._CID").unwrap().int(), Some(0x030A_D041));
    // Device objects in the extra Scope(\_SB_.PCI0):
    assert_eq!(ns.find("_SB_.PCI0.GPE0").unwrap().kind, Kind::Device);
    assert_eq!(ns.find("_SB_.PCI0.PHPR").unwrap().kind, Kind::Device);
    assert_eq!(ns.find("_SB_.PCI0.FWCF").unwrap().kind, Kind::Device);
    let hid = ns.find("_SB_.PCI0.GPE0._HID").unwrap();
    assert_eq!(hid.str_val(1), Some(&b"PNP0A06"[..]));
    let hid = ns.find("_SB_.PCI0.PHPR._HID").unwrap();
    assert_eq!(hid.str_val(1), Some(&b"PNP0A06"[..]));
    let hid = ns.find("_SB_.PCI0.FWCF._HID").unwrap();
    assert_eq!(hid.str_val(1), Some(&b"QEMU0002"[..]));
    let hid = ns.find("_GPE._HID").unwrap();
    assert_eq!(hid.str_val(1), Some(&b"ACPI0006"[..]));
    // Legacy devices under PCI0.SF8_ (isa bridge children).
    assert_eq!(ns.find("_SB_.PCI0.S00_._ADR").unwrap().int(), Some(0));
    assert_eq!(
        ns.find("_SB_.PCI0.SF8_.COM1._HID").unwrap().int(),
        Some(17158209)
    );
    assert_eq!(
        ns.find("_SB_.PCI0.SF8_.KBD_._HID").unwrap().int(),
        Some(50581569)
    );
    assert_eq!(ns.find("_SB_.HPET._HID").unwrap().int(), Some(50450497));
    assert_eq!(ns.find("_SB_.GSIA._HID").unwrap().int(), Some(252497985));
}

/// (kind, min, max) expectations for \_SB_.PCI0._CRS per memory size.
/// The two size-dependent windows come from QEMU pci_host_bus_range
/// /pc_pci_device_resources; the payload's golden L189-195 window
/// lines are the differential consumer of exactly these values.
fn expected_crs(mib: u32) -> Vec<(ResType, u64, u64)> {
    let mem32_start = match mib {
        256 => 0x1000_0000u64,
        512 => 0x2000_0000,
        _ => 0x8000_0000,
    };
    let (q_start, q_end) = if mib == 4096 {
        (0x1_8000_0000u64, 0x9_7fff_ffffu64)
    } else {
        (0x1_0000_0000, 0x8_ffff_ffff)
    };
    vec![
        (ResType::Bus, 0x0, 0xff),
        (ResType::Io, 0xcf8, 0xcff),
        (ResType::Io, 0x0, 0xcf7),
        (ResType::Io, 0xd00, 0xffff),
        (ResType::Memory, 0xa_0000, 0xb_ffff),
        (ResType::Memory, mem32_start, 0xaf_ff_ff_ff),
        (ResType::Memory, 0xc000_0000, 0xfebf_ffff),
        (ResType::Memory, q_start, q_end),
    ]
}

#[test]
fn pci0_crs_descriptors_per_size() {
    for m in [256u32, 512, 2048, 4096] {
        let ns = parse_size(m);
        let crs = ns.find("_SB_.PCI0._CRS").expect("PCI0._CRS");
        let raw = crs.buf().expect("ResourceTemplate Buffer");
        let list = walk_resources(raw).unwrap_or_else(|e| panic!("{m}: {e:?}"));
        let got: Vec<(ResType, u64, u64)> = list
            .iter()
            .map(|d| (d.kind, d.min, d.min + d.len - 1))
            .collect();
        assert_eq!(got, expected_crs(m), "_CRS descriptors {m} MiB");
    }
}

#[test]
fn small_item_crs_legs() {
    let ns = parse_size(2048);
    for (path, min, max) in [
        ("_SB_.PCI0.GPE0._CRS", 0x620u64, 0x62fu64),
        ("_SB_.PCI0.PHPR._CRS", 0xcc0, 0xcd7),
        ("_SB_.PCI0.FWCF._CRS", 0x510, 0x51b),
    ] {
        let raw = ns.find(path).unwrap().buf().unwrap();
        let list = walk_resources(raw).unwrap();
        let d = &list.descs[..list.count];
        assert_eq!(d.len(), 1, "{path}: one descriptor");
        assert_eq!(d[0].kind, ResType::Io);
        assert_eq!((d[0].min, d[0].min + d[0].len - 1), (min, max));
    }
    // GPE0 io window must equal the FADT GPE0 block (0x620 + len 16).
    let f = Fadt::parse(&fixture("fadt-2048.bin")).unwrap();
    assert_eq!(f.gpe0_blk, 0x620);
    assert_eq!(f.gpe0_blk_len, 16);
    assert_eq!(f.gpe0_count(), 64, "golden L183 block 00 to 3F");
}

#[test]
fn sleep_state_packages() {
    let ns = parse_size(2048);
    for (path, want) in [
        ("_S3_", [1u64, 1, 0, 0]),
        ("_S4_", [2, 2, 0, 0]),
        ("_S5_", [0, 0, 0, 0]),
    ] {
        let e = ns.find(path).unwrap();
        let pkg = e.pkg().unwrap_or_else(|| panic!("{path} pkg"));
        assert_eq!(pkg.len(), 4);
        let vals: Vec<u64> = pkg
            .elements(1)
            .map(|r| match r.unwrap() {
                Elem::Int(v) => v,
                other => panic!("{path}: {other:?}"),
            })
            .collect();
        assert_eq!(vals, want.to_vec(), "{path}");
    }
}

#[test]
fn fadt_fixture_pins() {
    let f = Fadt::parse(&fixture("fadt-2048.bin")).unwrap();
    assert!(f.header_checksum_ok);
    assert_eq!(f.revision, 3);
    assert_eq!(f.table_len, 0xF4);
    // DSDT: Xdsdt (non-zero) supersedes legacy dsdt field — both
    // carry the same RAM address in the QEMU table.
    assert_eq!(f.dsdt_address, 0x7ffe_0040);
    assert_eq!(f.pm1a_evt_blk, 0x600);
    assert_eq!(f.pm1a_evt_len, 4);
    assert_eq!(f.pm1a_cnt_blk, 0x604);
    assert_eq!(f.pm_timer_blk, 0x608);
    assert_eq!(f.gpe0_blk, 0x620);
    assert_eq!(f.gpe0_blk_len, 16);
    assert_eq!(f.flags, 0x84A5);
    assert_eq!(f.boot_flags, 0x0002);
    assert!(!f.reduced_hardware);
    // Table is exactly 0xF4: no sleep_control GAS -> legacy PM1_CNT.
    assert!(!f.has_sleep_control);
    // F.14a fields on the LIVE q35 fixture (actbl.h offsets):
    // day/month alarm flags ZERO (=> cmos day_alrm/mon_alrm 0,
    // alarm_offset_max = SECS_PER_DAY-1, the read_alarm day/month
    // skip leg) and century byte @0x6C = 50 = the CMOS_CENTURY
    // register ADDRESS the F.6c decode consumes (rev 3 >=
    // FADT2_REVISION_ID=3 gate satisfied by the pinned revision
    // above).
    assert_eq!(f.day_alarm, 0);
    assert_eq!(f.month_alarm, 0);
    assert_eq!(f.century, 50);
}

#[test]
fn fadt_f14_fields_are_raw_length_gated() {
    // ACPICA `acpi_tb_parse_fadt` copies the FADT by declared
    // length: bytes BEYOND the table are never read; the
    // rev>=3 consumer gate (rtc-mc146818-lib.c:131-133) lives
    // downstream, NOT in the parse. A table ending at 0x6C must
    // leave century 0 even though the backing buffer carries a
    // nonzero byte there.
    let mut t = vec![0u8; 0x114];
    t[..4].copy_from_slice(b"FACP");
    t[4..8].copy_from_slice(&0x6Cu32.to_le_bytes()); // len ends AT 0x6C
    t[8] = 3;
    t[0x6A] = 1; // day_alarm inside the span
    t[0x6B] = 1; // month_alarm inside the span
    t[0x6C] = 0x32; // century OUTSIDE the span
    let f = Fadt::parse(&t).unwrap();
    assert_eq!(f.day_alarm, 1);
    assert_eq!(f.month_alarm, 1);
    assert_eq!(f.century, 0, "byte at 0x6C is NOT within a 0x6C-long table");
    // Full-length copy is raw: rev<3 does NOT zero it (the gate
    // is the consumer's).
    t[4..8].copy_from_slice(&0x114u32.to_le_bytes());
    t[8] = 2;
    let f = Fadt::parse(&t).unwrap();
    assert_eq!(f.century, 0x32);
}

#[test]
fn fadt_offset_pins_synthetic() {
    fn put32(t: &mut [u8], off: usize, v: u32) {
        t[off..off + 4].copy_from_slice(&v.to_le_bytes());
    }
    // Unique marker at every consumed legacy/GAS offset; parse must
    // extract each value from exactly its actbl.h offset, with X_*
    // (GAS.address) superseding legacy when non-zero.
    let mut t = vec![0u8; 0x114];
    t[..4].copy_from_slice(b"FACP");
    t[4..8].copy_from_slice(&0x114u32.to_le_bytes());
    t[8] = 6; // revision
    put32(&mut t, 0x28, 0xA1); // dsdt legacy
    put32(&mut t, 0x38, 0xA2); // pm1a evt
    put32(&mut t, 0x40, 0xA3); // pm1a cnt
    put32(&mut t, 0x4c, 0xA4); // pmtmr
    put32(&mut t, 0x50, 0xA5); // gpe0 blk
    t[0x58] = 0x21; // pm1 evt len
    t[0x5c] = 0x11; // gpe0 len (superseded by GAS below)
    t[0x6d] = 0xCD; // boot flags lo
    put32(&mut t, 0x70, 0xEF); // flags
    put32(&mut t, 0x8c, 0xB0); // Xdsdt low half (plain u64 @0x8c)
    put32(&mut t, 0x94 + 4, 0xB1); // xpm1a evt
    put32(&mut t, 0xac + 4, 0xB2); // xpm1a cnt
    put32(&mut t, 0xd0 + 4, 0xB3); // xpm timer
    put32(&mut t, 0xdc + 4, 0xB4); // xgpe0
    t[0xdc + 1] = 0x80; // xgpe0 bit_width 128 -> 16 bytes
    put32(&mut t, 0xf4 + 4, 0xB5); // sleep_control
    let f = Fadt::parse(&t).unwrap();
    assert_eq!(f.dsdt_address, 0xB0);
    assert_eq!(f.pm1a_evt_blk, 0xB1);
    assert_eq!(f.pm1a_cnt_blk, 0xB2);
    assert_eq!(f.pm_timer_blk, 0xB3);
    assert_eq!(f.gpe0_blk, 0xB4);
    assert_eq!(f.gpe0_blk_len, 16, "GAS bit_width/8 supersedes legacy");
    assert_eq!(f.pm1a_evt_len, 0x21);
    assert_eq!(f.flags, 0xEF);
    assert_eq!(f.boot_flags, 0xCD);
    assert!(f.has_sleep_control);
    // Zero X fields fall back to the legacy 32-bit values
    // (acpi_tb_select_address).
    for (off, is_gas) in [
        (0x8cusize, false),
        (0x94, true),
        (0xac, true),
        (0xd0, true),
        (0xdc, true),
    ] {
        let s = off + if is_gas { 4 } else { 0 };
        t[s..s + 8].fill(0);
    }
    t[0xdc + 1] = 0; // clear GAS bit_width too
    let f = Fadt::parse(&t).unwrap();
    assert_eq!(f.dsdt_address, 0xA1);
    assert_eq!(f.pm1a_evt_blk, 0xA2);
    assert_eq!(f.pm1a_cnt_blk, 0xA3);
    assert_eq!(f.pm_timer_blk, 0xA4);
    assert_eq!(f.gpe0_blk, 0xA5);
    assert_eq!(f.gpe0_blk_len, 0x11, "legacy byte length");
}

#[test]
fn rsdp_rsdt_walk_synthetic() {
    // Synthesize: RSDP (rev 2) at EBDA+0x40, RSDT, DSDT, FACP.
    let mut mem = vec![0u8; 0x1000];
    let rsdt_addr = 0x100u32;
    let dsdt_addr = 0x200u32;
    let facp_addr = 0x400u32;

    // DSDT stub (len 36) + FACP stub: fill so checksum lands on 0.
    let mk_table = |mem: &mut Vec<u8>, off: usize, sig: &[u8; 4], len: u32| {
        mem[off..off + 4].copy_from_slice(sig);
        mem[off + 4..off + 8].copy_from_slice(&len.to_le_bytes());
        let sum: u8 = mem[off..off + len as usize]
            .iter()
            .fold(0u8, |a, b| a.wrapping_add(*b));
        mem[off + 8] = sum.wrapping_neg();
    };
    mk_table(&mut mem, 0x200, b"DSDT", 36);
    mk_table(&mut mem, 0x400, b"FACP", 36);

    // RSDT: header (36) + two u32 entries at 0x124/0x128, total 44.
    mem[0x100..0x104].copy_from_slice(b"RSDT");
    mem[0x104..0x108].copy_from_slice(&44u32.to_le_bytes());
    mem[0x124..0x128].copy_from_slice(&dsdt_addr.to_le_bytes());
    mem[0x128..0x12c].copy_from_slice(&facp_addr.to_le_bytes());
    let sum: u8 = mem[0x100..0x12c]
        .iter()
        .fold(0u8, |a, b| a.wrapping_add(*b));
    mem[0x109] = sum.wrapping_neg();

    // RSDP at 0x40 (16-byte boundary).
    let r = 0x40usize;
    mem[r..r + 8].copy_from_slice(b"RSD PTR ");
    mem[r + 15] = 2; // revision
    mem[r + 16..r + 20].copy_from_slice(&rsdt_addr.to_le_bytes());
    mem[r + 20..r + 24].copy_from_slice(&36u32.to_le_bytes());
    mem[r + 24..r + 32].copy_from_slice(&(rsdt_addr as u64).to_le_bytes()); // xsdt = same table for the stub
                                                                            // checksum1 over 20, ext checksum over 36.
    mem[r + 8] = 0;
    let c1: u8 = mem[r..r + 20].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    mem[r + 8] = c1.wrapping_neg();
    mem[r + 32] = 0;
    let c2: u8 = mem[r..r + 36].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    mem[r + 32] = c2.wrapping_neg();

    let (rsdp, phys) = tables::scan_rsdp(&[(&mem[..], 0x9fc00)]).expect("rsdp found");
    assert_eq!(phys, 0x9fc00 + 0x40);
    assert_eq!(tables::validate_rsdp(rsdp).unwrap(), 2);
    let rsdp_v = tables::rsdp_get(rsdp).unwrap();
    assert_eq!(rsdp_v.rsdt_address, 0x100);
    assert_eq!(rsdp_v.xsdt_address, 0x100);

    let roots = tables::walk_root(&mem[0x100..0x12c], false, |a| {
        mem.get(a as usize..).map(|s| &s[..36])
    })
    .unwrap();
    assert_eq!(roots.count, 2);
    assert_eq!(&roots.entries[0].sig, b"DSDT");
    assert_eq!(roots.entries[0].address, 0x200);
    assert_eq!(roots.entries[0].length, 36);
    assert_eq!(&roots.entries[1].sig, b"FACP");
    assert_eq!(&roots.find(b"FACP").unwrap().sig, b"FACP");

    // Corrupting the extended checksum makes the RSDP invisible
    // (scan continues, nothing found -> NoRsdp).
    mem[r + 32] ^= 0xFF;
    assert_eq!(
        tables::scan_rsdp(&[(&mem[..], 0x9fc00)]).err(),
        Some(AcpiErr::NoRsdp)
    );
}

#[test]
fn error_paths_fail_loud() {
    let (tbl, rev) = dsdt("dsdt-2048.aml");
    let body = &tbl[36..];
    // Sanity: clean.
    {
        let mut ns = Namespace::new();
        aml::parse_namespace(body, rev, &mut ns).unwrap();
    }
    // Corrupt a PkgLength continuation byte of the top Scope(\) term:
    // claim the package ends past the body (PACKAGE_LIMIT family).
    {
        let mut bad = body.to_vec();
        bad[0] = 0x40; // PkgLength: 1 continuation byte, huge span
        bad.insert(1, 0xFF);
        let mut ns = Namespace::new();
        assert!(aml::parse_namespace(&bad, rev, &mut ns).is_err());
    }
    // Truncate mid-term.
    {
        let mut ns = Namespace::new();
        assert!(aml::parse_namespace(&body[..body.len() - 2], rev, &mut ns).is_err());
    }
    // Bad opcode at top level (replace first Scope op 0x10 with 0x23).
    {
        let mut bad = body.to_vec();
        bad[0] = 0x23;
        let mut ns = Namespace::new();
        assert_eq!(
            aml::parse_namespace(&bad, rev, &mut ns).err(),
            Some(AcpiErr::AmlBadOpcode(0x23))
        );
    }
    // ResourceTemplate without EndTag.
    assert_eq!(
        walk_resources(&[0x47, 0x01, 0x10, 0x05, 0x10, 0x05, 0x01, 0x0c]).err(),
        Some(AcpiErr::AmlTruncated)
    );
    // Large item lying about its length.
    assert_eq!(
        walk_resources(&[0x87, 0xFF, 0x00, 0x00, 0x0c, 0x03, 0, 0, 0, 0]).err(),
        Some(AcpiErr::AmlTruncated)
    );
    // FADT wrong signature.
    assert!(Fadt::parse(&[0u8; 0x80]).is_err());
}

#[test]
fn pkglen_encoding_matches_acpica() {
    // Direct checks of the decode widths per
    // acpi_ps_get_next_package_length: value = b0 & mask(bc==0 ?
    // 0x3F : 0x0F) | byte_k << (8k-4); end = pkg_start + value
    // (covers the PkgLength bytes themselves, not the opcode).
    //
    // 1-byte form: Name(PKG1) then 0x12 with pkglen = 3 (self 1 +
    // count 1 + One 1).
    let mut ns = Namespace::new();
    aml::parse_namespace(
        &[0x08, b'P', b'K', b'G', b'1', 0x12, 0x03, 0x01, 0x01],
        1,
        &mut ns,
    )
    .expect("1-byte pkglen");
    assert_eq!(ns.find("PKG1").unwrap().pkg().unwrap().len(), 1);
    // 2-byte form: bc=1, mask 0x0F: value 4 encoded as [0x44, 0x00]
    // (4 = self 2 + count 1 + One 1; end = pkg_start + 4).
    let term = [0x08u8, b'P', b'K', b'G', b'2', 0x12, 0x44, 0x00, 0x01, 0x01];
    let mut ns = Namespace::new();
    aml::parse_namespace(&term, 1, &mut ns).expect("2-byte pkglen");
    assert_eq!(ns.find("PKG2").unwrap().pkg().unwrap().len(), 1);
    // 4-byte form bc=3: value = (0xC4&0xF) | 0x23<<4 | 1<<20 —
    // claims an end past the stream, so it must fail loud.
    let mut ns = Namespace::new();
    assert_eq!(
        aml::parse_namespace(
            &[0x08, b'P', b'K', b'G', b'3', 0x12, 0xC4, 0x23, 0x01, 0x01, 0x01],
            1,
            &mut ns
        )
        .err(),
        Some(AcpiErr::AmlPackageLimit)
    );
}

#[test]
fn string_rev2_form() {
    // Revision >= 2 strings: 0D + u32 length(incl NUL) + chars.
    use acpi_parse::aml::decode_string;
    let s = [0x0Du8, 0x05, 0, 0, 0, b'A', b'C', b'P', b'I', 0];
    assert_eq!(decode_string(&s, 2), Some(&b"ACPI"[..]));
    // rev 1: NUL terminated, no length.
    let s1 = [0x0Du8, b'A', b'C', b'P', b'I', 0];
    assert_eq!(decode_string(&s1, 1), Some(&b"ACPI"[..]));
}

// ---- M-B.38-F: ACPI PCI interrupt-link window --------------------------
// The L217-L234 producers (drivers/acpi/pci_link.c acpi_pci_link_add):
// per link device _HID PNP0C0F the "configured" IRQ is the first
// interrupt of the evaluated _CRS; the LNK family builds it live from
// the PIRQRC PCI_Config register via the IQCR( )/IQST( ) methods.

#[test]
fn link_method_bodies_retained_verbatim() {
    let ns = parse_size(2048);
    let (flags, iqst) = ns.find("_SB_.IQST").expect("IQST").method().expect("body");
    assert_eq!(flags & 7, 1, "IQST takes Arg0");
    // If(BitAnd(0x80, Arg0, null)) { Return(9) } Return(11)
    assert_eq!(
        iqst,
        &[0xa0u8, 0x09, 0x7b, 0x0a, 0x80, 0x68, 0x00, 0xa4, 0x0a, 0x09, 0xa4, 0x0a, 0x0b][..]
    );
    let (flags, iqcr) = ns.find("_SB_.IQCR").expect("IQCR").method().expect("body");
    assert_eq!(flags & 7, 1, "IQCR takes Arg0");
    // Name(PRR0, Buffer(){ExtIRQ template w/ placeholder IRQ dword})
    assert_eq!(
        &iqcr[..20],
        &[
            0x08, b'P', b'R', b'R', b'0', //  Name PRR0
            0x11, 0x0e, 0x0a, 0x0b, //        Buffer, pkglen 14, size 11
            0x89, 0x06, 0x00, 0x09, 0x01, 0x00, 0x00, 0x00, 0x00, 0x79, 0x00
        ][..]
    );
    // CreateDWordField(PRR0, 5, PRRI); Store(BitAnd(Arg0, 0x0f, null), PRRI); Return(PRR0)
    assert_eq!(
        &iqcr[20..31],
        &[0x8a, b'P', b'R', b'R', b'0', 0x0a, 0x05, b'P', b'R', b'R', b'I'][..]
    );
    assert_eq!(
        &iqcr[31..41],
        &[0x70, 0x7b, 0x68, 0x0a, 0x0f, 0x00, b'P', b'R', b'R', b'I'][..]
    );
    assert_eq!(&iqcr[41..], &[0xa4, b'P', b'R', b'R', b'0'][..]);
    // Call legs: Return(IQST(PRQx)) / Return(IQCR(PRQx)) — AML calls
    // are NameString followed directly by the arg NameSeg.
    let sta = ns
        .find("_SB_.LNKA._STA")
        .expect("LNKA._STA")
        .method()
        .expect("body")
        .1;
    assert_eq!(
        sta,
        &[0xa4, b'I', b'Q', b'S', b'T', b'P', b'R', b'Q', b'A'][..]
    );
    let crs = ns
        .find("_SB_.LNKA._CRS")
        .expect("LNKA._CRS")
        .method()
        .expect("body")
        .1;
    assert_eq!(
        crs,
        &[0xa4, b'I', b'Q', b'C', b'R', b'P', b'R', b'Q', b'A'][..]
    );
    // _DIS: BitOr(PRQA, 0x80, PRQA) — the config-write side effect
    // acpi_pci_link_add runs (acpi_evaluate_object "_DIS").
    let dis = ns
        .find("_SB_.LNKA._DIS")
        .expect("LNKA._DIS")
        .method()
        .expect("body")
        .1;
    assert_eq!(
        dis,
        &[0x7d, b'P', b'R', b'Q', b'A', 0x0a, 0x80, b'P', b'R', b'Q', b'A'][..]
    );
    // _SRS: CreateDWordField(Arg0, 5, PRRI); Store(PRRI, PRQA).
    let srs = ns
        .find("_SB_.LNKA._SRS")
        .expect("LNKA._SRS")
        .method()
        .expect("body")
        .1;
    assert_eq!(
        srs,
        &[
            0x8a, 0x68, 0x0a, 0x05, b'P', b'R', b'R', b'I', 0x70, b'P', b'R', b'R', b'I', b'P',
            b'R', b'Q', b'A'
        ][..]
    );
}

#[test]
fn pirq_region_and_prq_fields() {
    let ns = parse_size(2048);
    let reg = ns.find("_SB_.PCI0.SF8_.PIRQ").expect("PIRQ region");
    assert_eq!(
        reg.region_info(),
        Some((2, 0x60, 0xc)),
        "PCI_Config @ LPC(1f.0) offset 0x60, 12 bytes"
    );
    let offs = [0u64, 8, 16, 24, 64, 72, 80, 88]; // ReservedField 32 between D and E
    for (i, name) in [
        "PRQA", "PRQB", "PRQC", "PRQD", "PRQE", "PRQF", "PRQG", "PRQH",
    ]
    .iter()
    .enumerate()
    {
        let p = format!("_SB_.{name}");
        let (region, off, width) = ns
            .find(&p)
            .expect("PRQ field")
            .field_info()
            .expect("geometry");
        assert_eq!(width, 8, "{name} bit width");
        assert_eq!(off, offs[i], "{name} bit offset");
        assert_eq!(
            region,
            &[
                0x2fu8, 0x03, b'P', b'C', b'I', b'0', b'S', b'F', b'8', b'_', b'P', b'I', b'R',
                b'Q'
            ][..],
            "{name}: MultiName PCI0.SF8_.PIRQ"
        );
    }
}

#[test]
fn link_crs_and_prs_first_irq() {
    for m in [256u32, 512, 2048, 4096] {
        let ns = parse_size(m);
        // GSI links: static _CRS ExtIRQ buffers — golden L226-L233.
        for (i, name) in [
            "GSIA", "GSIB", "GSIC", "GSID", "GSIE", "GSIF", "GSIG", "GSIH",
        ]
        .iter()
        .enumerate()
        {
            let p = format!("_SB_.{name}._CRS");
            let irq =
                first_link_irq(ns.find(&p).expect("GSI _CRS").buf().expect("buf")).expect("walk");
            assert_eq!(irq, 16 + i as u32, "golden {name} configured IRQ");
        }
        // LNK _PRS: the possible set {5,10,11} (debug-only in the
        // baseline; pins the multi-IRQ descriptor decode).
        let prs = ns.find("_SB_.LNKA._PRS").expect("_PRS").buf().expect("buf");
        assert_eq!(first_link_irq(prs).expect("walk"), 5);
    }
}

#[test]
fn first_link_irq_semantics() {
    // Blank small IRQ (mask 0) passes; the ExtIRQ below is first-set.
    let b = [
        0x22u8, 0x00, 0x00, 0x89, 0x06, 0x00, 0x09, 0x01, 20, 0, 0, 0, 0x79, 0x00,
    ];
    assert_eq!(first_link_irq(&b).expect("walk"), 20);
    // Small IRQ mask 0x0c00 → lowest bit 10 terminates the walk.
    let b = [0x22u8, 0x00, 0x0c, 0x22, 0x00, 0x03, 0x79, 0x00];
    assert_eq!(first_link_irq(&b).expect("walk"), 10);
    // START_DEPENDENT passes; count==0 ExtIRQ blank passes; mask 0x0800 → 11.
    let b = [
        0x30u8, 0x01, 0x00, 0x89, 0x06, 0x00, 0x09, 0x00, 0x60, 0, 0, 0, 0x23, 0x00, 0x08, 0x03,
        0x28, 0x00, 0x79, 0x00,
    ];
    assert_eq!(first_link_irq(&b).expect("walk"), 11);
    // EndTag with no IRQ → 0 (the baseline still prints "for IRQ 0").
    assert_eq!(first_link_irq(&[0x79u8, 0x00]).expect("walk"), 0);
    // Fail-loud legs: missing EndTag, EndTag not last, ext-irq count
    // overrunning the descriptor length.
    assert!(first_link_irq(&[0x89, 0x06, 0x00, 0x09, 0x01, 1, 0, 0, 0]).is_err());
    assert!(first_link_irq(&[0x79, 0x00, 0x79, 0x00]).is_err());
    assert!(first_link_irq(&[0x89, 0x06, 0x00, 0x09, 0x02, 1, 0, 0, 0, 0x79, 0x00]).is_err());
}
