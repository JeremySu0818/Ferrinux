//! F.15a host cells: the early ACPI table lifecycle (design
//! docs/design/f15-acpi-table-lifecycle.md §6). Byte-faithful
//! synthetic firmware built from the golden boot log VALUES
//! (tests/golden/reference-defconfig-boot.log L38-L53): the 17
//! rendered lines byte-exact, the descriptor-array endstate, the
//! index globals, plus the error legs (AE_NOT_FOUND, bad root
//! checksum, invalid root length, full-array silent path, XSDT
//! selection, NULL entries, the legacy tbxfroot scan, the
//! validation-ENABLED checksum/duplication legs, and the
//! printf/sanitization semantics.

use acpi_acpica::tbtables::{
    self, FadtAddrs, ACPI_MAX_TABLES, INVALID_TABLE_INDEX, ORIGIN_PHYSICAL, TABLE_IS_VERIFIED,
};
use acpi_acpica::AStatus;

/// Sparse physical image (the `TableSource` seam): (base, bytes)
/// ranges; a read not fully inside one range models the map
/// failure (`false` ⇒ the C `AE_NO_MEMORY` legs).
struct Image {
    ranges: Vec<(u64, Vec<u8>)>,
}

impl Image {
    fn new() -> Self {
        Self { ranges: Vec::new() }
    }
    fn put(&mut self, base: u64, bytes: Vec<u8>) {
        self.ranges.push((base, bytes));
    }
}

impl tbtables::TableSource for Image {
    fn read_phys(&mut self, addr: u64, out: &mut [u8]) -> bool {
        for (base, data) in self.ranges.iter() {
            if addr >= *base && addr + out.len() as u64 <= *base + data.len() as u64 {
                let off = (addr - *base) as usize;
                out.copy_from_slice(&data[off..off + out.len()]);
                return true;
            }
        }
        false
    }
}

/// LogSink recorder.
struct Sink {
    lines: Vec<String>,
}

impl Sink {
    fn new() -> Self {
        Self { lines: Vec::new() }
    }
}

impl tbtables::LogSink for Sink {
    fn line(&mut self, text: &[u8]) {
        self.lines.push(String::from_utf8_lossy(text).into_owned());
    }
}

fn csum_zero(t: &[u8], chk_off: usize, len: usize) -> u8 {
    // checksum = -(sum of all bytes EXCEPT the checksum slot),
    // correct even when the slot already holds an old value.
    let s = t[..len].iter().fold(0u8, |a, b| a.wrapping_add(*b));
    0u8.wrapping_sub(s.wrapping_sub(t[chk_off]))
}

/// 36-byte standard ACPI header.
fn header(sig: &[u8; 4], length: u32, revision: u8) -> Vec<u8> {
    let mut h = vec![0u8; 36];
    h[..4].copy_from_slice(sig);
    h[4..8].copy_from_slice(&length.to_le_bytes());
    h[8] = revision;
    h[10..16].copy_from_slice(b"BOCHS ");
    h[16..24].copy_from_slice(b"BXPC    ");
    h[24..28].copy_from_slice(&1u32.to_le_bytes()); // oem_revision
    h[28..32].copy_from_slice(b"BXPC");
    h[32..36].copy_from_slice(&1u32.to_le_bytes()); // asl rev
    h
}

fn fix_checksum(t: &mut [u8]) {
    let c = csum_zero(t, 9, t.len());
    t[9] = c;
}

/// A standard table at `addr`: header + zero body to `length`.
fn std_table(sig: &[u8; 4], length: u32, revision: u8) -> Vec<u8> {
    let mut t = header(sig, length, revision);
    t.resize(length as usize, 0);
    fix_checksum(&mut t);
    t
}

/// Header with NUL/control/high bytes in the string fields (the
/// sanitization cell).
fn std_table_dirty(sig: &[u8; 4], length: u32) -> Vec<u8> {
    let mut t = header(sig, length, 1);
    t[10..16].copy_from_slice(b"BO\x00H\xffS");
    t[16..24].copy_from_slice(b"BX\x07P\xff\x80  ");
    t.resize(length as usize, 0);
    fix_checksum(&mut t);
    t
}

/// A byte-faithful golden-value FACP (rev 3, len 244): legacy
/// facs@0x24, dsdt@0x28, Xfacs@0x84, Xdsdt@0x8C.
fn facp(dsdt: u32, facs: u32, xdsdt: u64, xfacs: u64) -> Vec<u8> {
    let mut t = std_table(b"FACP", 244, 3);
    t[0x24..0x28].copy_from_slice(&facs.to_le_bytes());
    t[0x28..0x2C].copy_from_slice(&dsdt.to_le_bytes());
    t[0x84..0x8C].copy_from_slice(&xfacs.to_le_bytes());
    t[0x8C..0x94].copy_from_slice(&xdsdt.to_le_bytes());
    fix_checksum(&mut t);
    t
}

/// The crate-cell FADT hook: reads the X/legacy pairs from the
/// window with the convert-selection rule the payload's pinned
/// `acpi-parse` model implements (Xdsdt non-zero wins, else
/// legacy dsdt; legacy facs; raw Xfacs).
fn hook<S: tbtables::TableSource>(_src: &mut S, win: &[u8], desc_len: u32) -> Option<FadtAddrs> {
    let len = win.len();
    if len < 0x2C || desc_len < 36 {
        return None;
    }
    let facs = u32::from_le_bytes(win[0x24..0x28].try_into().unwrap()) as u64;
    let dsdt_legacy = u32::from_le_bytes(win[0x28..0x2C].try_into().unwrap()) as u64;
    let (mut xdsdt, mut xfacs) = (0u64, 0u64);
    if len >= 0x94 {
        xdsdt = u64::from_le_bytes(win[0x8C..0x94].try_into().unwrap());
        xfacs = u64::from_le_bytes(win[0x84..0x8C].try_into().unwrap());
    }
    let dsdt = if xdsdt != 0 { xdsdt } else { dsdt_legacy };
    Some(FadtAddrs { dsdt, facs, xfacs })
}

/// RSDP, revision 0 (the golden QEMU ACPI-1.0 shape: golden line
/// prints `v00` with the fixed 20 length).
fn rsdp_v0(rsdt: u32) -> Vec<u8> {
    let mut r = vec![0u8; 36];
    r[..8].copy_from_slice(b"RSD PTR ");
    r[9..15].copy_from_slice(b"BOCHS ");
    r[16..20].copy_from_slice(&rsdt.to_le_bytes());
    r[20..24].copy_from_slice(&20u32.to_le_bytes()); // rsdp.length
    r[8] = csum_zero(&r, 8, 20);
    r
}

/// RSDT/XSDT root table over `entries`.
fn root_table(sig: &[u8; 4], entries: &[u64], is_xsdt: bool) -> Vec<u8> {
    let esize = if is_xsdt { 8 } else { 4 };
    let len = 36 + esize * entries.len();
    let mut t = header(sig, len as u32, 1);
    t.resize(len, 0);
    for (i, e) in entries.iter().enumerate() {
        let o = 36 + i * esize;
        if is_xsdt {
            t[o..o + 8].copy_from_slice(&e.to_le_bytes());
        } else {
            t[o..o + 4].copy_from_slice(&(*e as u32).to_le_bytes());
        }
    }
    t.resize(len, 0);
    fix_checksum(&mut t);
    t
}

/// The fixture firmware: the golden boot's table set + addresses.
fn golden_firmware() -> Image {
    let mut img = Image::new();
    img.put(0x000F_6500, rsdp_v0(0x7FFE_245C));
    img.put(
        0x7FFE_245C,
        root_table(
            b"RSDT",
            &[
                0x7FFE_223C,
                0x7FFE_2330,
                0x7FFE_23C0,
                0x7FFE_23F8,
                0x7FFE_2434,
            ],
            false,
        ),
    );
    img.put(0x7FFE_223C, facp(0x7FFE_0040, 0x7FFE_0000, 0x7FFE_0040, 0));
    img.put(0x7FFE_0040, std_table(b"DSDT", 0x21FC, 1));
    img.put(0x7FFE_0000, std_table(b"FACS", 0x40, 0));
    img.put(0x7FFE_2330, std_table(b"APIC", 0x90, 3));
    img.put(0x7FFE_23C0, std_table(b"HPET", 0x38, 1));
    img.put(0x7FFE_23F8, std_table(b"MCFG", 0x3C, 1));
    img.put(0x7FFE_2434, std_table(b"WAET", 0x28, 1));
    img
}

#[test]
fn golden_early_lifecycle_17_lines_byte_exact() {
    let mut list = tbtables::RootTableList::default();
    let mut globals = tbtables::TbGlobals::default();
    let mut img = golden_firmware();
    let mut sink = Sink::new();
    let mut reserves: Vec<(u64, u64)> = Vec::new();
    let mut hook_fn = hook;
    tbtables::locate_initial_tables(
        &mut list,
        &mut globals,
        &mut img,
        &mut sink,
        false, // acpi_verify_table_checksum = 0 (golden L38)
        0x000F_6500,
        &mut hook_fn,
    )
    .expect("fixture lifecycle");
    tbtables::reserve_initial_tables(&list, &mut sink, &mut |s, sz| reserves.push((s, sz)));

    let common = "BOCHS  BXPC     00000001 BXPC 00000001";
    let expect: Vec<String> = vec![
        "ACPI: Early table checksum verification disabled".into(),
        "ACPI: RSDP 0x00000000000F6500 000014 (v00 BOCHS )".into(),
        format!("ACPI: RSDT 0x000000007FFE245C 000038 (v01 {common})"),
        format!("ACPI: FACP 0x000000007FFE223C 0000F4 (v03 {common})"),
        format!("ACPI: DSDT 0x000000007FFE0040 0021FC (v01 {common})"),
        "ACPI: FACS 0x000000007FFE0000 000040".into(),
        format!("ACPI: APIC 0x000000007FFE2330 000090 (v03 {common})"),
        format!("ACPI: HPET 0x000000007FFE23C0 000038 (v01 {common})"),
        format!("ACPI: MCFG 0x000000007FFE23F8 00003C (v01 {common})"),
        format!("ACPI: WAET 0x000000007FFE2434 000028 (v01 {common})"),
        "ACPI: Reserving FACP table memory at [mem 0x7ffe223c-0x7ffe232f]".into(),
        "ACPI: Reserving DSDT table memory at [mem 0x7ffe0040-0x7ffe223b]".into(),
        "ACPI: Reserving FACS table memory at [mem 0x7ffe0000-0x7ffe003f]".into(),
        "ACPI: Reserving APIC table memory at [mem 0x7ffe2330-0x7ffe23bf]".into(),
        "ACPI: Reserving HPET table memory at [mem 0x7ffe23c0-0x7ffe23f7]".into(),
        "ACPI: Reserving MCFG table memory at [mem 0x7ffe23f8-0x7ffe2433]".into(),
        "ACPI: Reserving WAET table memory at [mem 0x7ffe2434-0x7ffe245b]".into(),
    ];
    assert_eq!(sink.lines, expect, "rendered lifecycle lines");

    // Descriptor-array endstate: FACP, DSDT, FACS (FACP-hook
    // installs), then APIC, HPET, MCFG, WAET (RSDT loop order).
    assert_eq!(list.current_table_count, 7);
    assert_eq!(list.max_table_count, ACPI_MAX_TABLES as u32);
    let expect_desc: [(&[u8; 4], u64, u32); 7] = [
        (b"FACP", 0x7FFE_223C, 244),
        (b"DSDT", 0x7FFE_0040, 0x21FC),
        (b"FACS", 0x7FFE_0000, 0x40),
        (b"APIC", 0x7FFE_2330, 0x90),
        (b"HPET", 0x7FFE_23C0, 0x38),
        (b"MCFG", 0x7FFE_23F8, 0x3C),
        (b"WAET", 0x7FFE_2434, 0x28),
    ];
    for (i, (sig, addr, len)) in expect_desc.into_iter().enumerate() {
        let d = &list.tables[i];
        assert_eq!(d.signature, *sig, "descriptor {i} signature");
        assert_eq!(d.address, addr, "descriptor {i} address");
        assert_eq!(d.length, len, "descriptor {i} length");
        // Early era: ORIGIN_PHYSICAL only — NEVER VERIFIED
        // (validation disabled, tbdata.c:564).
        assert_eq!(d.flags, ORIGIN_PHYSICAL, "descriptor {i} flags");
        assert_eq!(d.validation_count, 0);
    }
    assert_eq!(list.tables[7], Default::default(), "slot 7 free");

    // Index globals (acglobal.h INIT_GLOBAL ⇒ INVALID until set).
    assert_eq!(globals.fadt_index, 0);
    assert_eq!(globals.dsdt_index, 1);
    assert_eq!(globals.facs_index, 2);
    assert_eq!(
        globals.xfacs_index, INVALID_TABLE_INDEX,
        "fixture Xfacs == 0"
    );
    // The width leg fired for the DSDT only (tbinstal.c:69-71).
    assert_eq!(globals.dsdt_revision, Some(1));

    // memblock seam: 7 ranges in descriptor order, exact spans.
    let expect_res: [(u64, u64); 7] = [
        (0x7FFE_223C, 244),
        (0x7FFE_0040, 0x21FC),
        (0x7FFE_0000, 0x40),
        (0x7FFE_2330, 0x90),
        (0x7FFE_23C0, 0x38),
        (0x7FFE_23F8, 0x3C),
        (0x7FFE_2434, 0x28),
    ];
    assert_eq!(reserves, expect_res);
}

/// Drive initialize_tables on an arbitrary image.
fn init_with(
    img: &mut Image,
    rsdp: u64,
    validation: bool,
) -> (
    tbtables::RootTableList,
    tbtables::TbGlobals,
    Vec<String>,
    Result<(), AStatus>,
) {
    let mut list = tbtables::RootTableList::default();
    let mut globals = tbtables::TbGlobals::default();
    let mut sink = Sink::new();
    let mut hook_fn = hook;
    let st = tbtables::initialize_tables(
        &mut list,
        &mut globals,
        validation,
        img,
        &mut sink,
        rsdp,
        &mut hook_fn,
    );
    (list, globals, sink.lines, st)
}

#[test]
fn rsdp_zero_is_not_found() {
    let mut img = golden_firmware();
    let (list, globals, lines, st) = init_with(&mut img, 0, false);
    assert_eq!(st, Err(AStatus::NotExist));
    assert_eq!(lines.len(), 0); // tbxface bails before printing
    assert_eq!(list.current_table_count, 0);
    assert_eq!(globals.fadt_index, INVALID_TABLE_INDEX);
}

#[test]
fn bad_root_checksum_fails_after_two_prints() {
    let mut img = golden_firmware();
    // Corrupt the RSDT body without fixing the checksum.
    let n = img.ranges[1].1.len() - 1;
    img.ranges[1].1[n] ^= 0xFF;
    let (list, globals, lines, st) = init_with(&mut img, 0x000F_6500, false);
    // RSDP + RSDT printed, THEN the unconditional root-checksum
    // failure (tbutils.c:303) — the caller's disable_acpi leg.
    assert_eq!(st, Err(AStatus::BadChecksum));
    assert_eq!(lines.len(), 2);
    assert_eq!(list.current_table_count, 0);
    assert_eq!(globals.fadt_index, INVALID_TABLE_INDEX);
}

#[test]
fn root_len_smaller_than_one_entry_is_invalid() {
    let mut img = golden_firmware();
    let r = &mut img.ranges[1].1;
    // length == ACPI_HDR_LEN (< header + one entry ⇒ the C gate;
    // 40 would be exactly one entry and VALID).
    r[4..8].copy_from_slice(&36u32.to_le_bytes());
    r.truncate(36);
    fix_checksum(r);
    let (list, _, lines, st) = init_with(&mut img, 0x000F_6500, false);
    assert_eq!(st, Err(AStatus::InvalidTableLength));
    assert_eq!(lines.len(), 2); // printed before the length gate
    assert_eq!(list.current_table_count, 0);
}

#[test]
fn full_array_installs_128_silently_rejects_the_rest() {
    // tbdata.c get_next silent-full path (tbinstal.c void return):
    // 130 RSDT entries + the FACP hook's DSDT = 131 install
    // attempts, 128 land; the overflow installs print NOTHING.
    const N: usize = 130;
    let mut img = Image::new();
    let mut entries: Vec<u64> = Vec::new();
    img.put(0x000F_6500, rsdp_v0(0x0100_0000));
    let base = 0x0200_0000u64;
    for i in 0..N {
        entries.push(base + (i as u64) * 0x100);
        let sig: [u8; 4] = if i == 0 {
            *b"FACP"
        } else {
            [b'T', b'A', b'B', b'0' + (i % 10) as u8]
        };
        let t = if i == 0 {
            facp(0x0300_0000, 0, 0x0300_0000, 0) // hook installs DSDT
        } else {
            std_table(&sig, 0x40, 1)
        };
        img.put(base + (i as u64) * 0x100, t);
    }
    img.put(0x0300_0000, std_table(b"DSDT", 0x40, 1));
    img.put(0x0100_0000, root_table(b"RSDT", &entries, false));

    let (list, globals, lines, st) = init_with(&mut img, 0x000F_6500, false);
    assert!(st.is_ok()); // parse completes: installs beyond 128 fail silently
    assert_eq!(list.current_table_count, 128);
    // Slot layout: FACP@0, DSDT@1 (hook), loop entries 1..=126
    // fill slots 2..=127; entries 127..129 are the silent rejects.
    assert_eq!(list.tables[1].signature, *b"DSDT");
    assert_eq!(list.tables[126].address, base + 125 * 0x100);
    assert_eq!(list.tables[127].address, base + 126 * 0x100);
    // Prints: RSDP + RSDT + exactly 128 table headers (the silent
    // rejects print NOTHING — with_override returns before its
    // print).
    assert_eq!(lines.len(), 2 + 128);
    // The stale-loop-index FACP compare (mirrored C) never
    // re-triggers the hook after the first install.
    assert_eq!(globals.dsdt_index, 1);
    assert_eq!(globals.fadt_index, 0);
}

#[test]
fn xsdt_selected_when_revision_gt_1() {
    let mut img = Image::new();
    // rev-2 RSDP with BOTH pointers: the XSDT must win; the RSDT
    // pointer is deliberately UNMAPPED so a wrong selection fails
    // loudly instead of silently succeeding.
    let mut r = vec![0u8; 36];
    r[..8].copy_from_slice(b"RSD PTR ");
    r[9..15].copy_from_slice(b"BOCHS ");
    r[15] = 2;
    r[16..20].copy_from_slice(&0x0AAA_0000u32.to_le_bytes()); // unmapped
    r[20..24].copy_from_slice(&36u32.to_le_bytes());
    r[24..32].copy_from_slice(&0x0BBB_0000u64.to_le_bytes());
    r[8] = csum_zero(&r, 8, 20);
    img.put(0x000F_6500, r);
    img.put(
        0x0BBB_0000,
        root_table(b"XSDT", &[0x0200_0000, 0x0201_0000], true),
    );
    img.put(0x0200_0000, facp(0x0300_0000, 0x0301_0000, 0x0300_0000, 0));
    img.put(0x0300_0000, std_table(b"DSDT", 0x40, 1));
    img.put(0x0301_0000, std_table(b"FACS", 0x40, 0));
    img.put(0x0201_0000, std_table(b"SRAT", 0x40, 1));

    let (list, globals, lines, st) = init_with(&mut img, 0x000F_6500, false);
    assert!(st.is_ok());
    assert!(
        lines[0].starts_with("ACPI: RSDP 0x00000000000F6500 000024 (v02 "),
        "{lines:?}"
    );
    assert!(
        lines[1].starts_with("ACPI: XSDT 0x000000000BBB0000 000034 (v01 "),
        "{lines:?}"
    );
    assert_eq!(list.current_table_count, 4); // FACP DSDT FACS SRAT
    assert_eq!(list.tables[3].signature, *b"SRAT");
    assert_eq!(globals.dsdt_index, 1);
    assert_eq!(globals.facs_index, 2);
    assert_eq!(globals.xfacs_index, INVALID_TABLE_INDEX);
}

#[test]
fn null_root_entries_are_skipped() {
    let mut img = Image::new();
    img.put(0x000F_6500, rsdp_v0(0x0100_0000));
    img.put(
        0x0100_0000,
        root_table(b"RSDT", &[0x0200_0000, 0, 0x0201_0000], false),
    );
    img.put(0x0200_0000, std_table(b"BOOT", 0x40, 1));
    img.put(0x0201_0000, std_table(b"WAET", 0x40, 1));
    let (list, _, lines, st) = init_with(&mut img, 0x000F_6500, false);
    assert!(st.is_ok());
    assert_eq!(list.current_table_count, 2);
    assert_eq!(list.tables[0].signature, *b"BOOT");
    assert_eq!(list.tables[1].signature, *b"WAET");
    assert_eq!(lines.len(), 4); // RSDP RSDT BOOT WAET
}

#[test]
fn legacy_find_root_pointer_scan_legs() {
    // EBDA paragraph leg first (pointer u16 @0x40E, <<4).
    let mut img = Image::new();
    img.put(0x0000_040E, (0x09FCu16).to_le_bytes().to_vec()); // ⇒ 0x9FC0
    img.put(0x0000_9FC0 + 16 * 7, rsdp_v0(0x7FFE_245C));
    assert_eq!(
        tbtables::find_root_pointer(&mut img),
        Some(0x0000_9FC0 + 16 * 7)
    );

    // EBDA below ACPI_EBDA_PTR_LOW (0x400) ⇒ skipped; 0xE0000
    // window: a bad-checksum candidate is skipped, the next taken.
    let mut img = Image::new();
    img.put(0x0000_040E, (0x003Fu16).to_le_bytes().to_vec()); // ⇒ 0x3F0 < 0x400
    let mut bad = rsdp_v0(0x7FFE_245C);
    bad[8] ^= 0x11;
    img.put(0x000E_0000, bad);
    img.put(0x000E_0000 + 0x30, rsdp_v0(0x7FFE_245C));
    assert_eq!(
        tbtables::find_root_pointer(&mut img),
        Some(0x000E_0000 + 0x30)
    );

    // Nothing present ⇒ None.
    let mut img = Image::new();
    img.put(0x0000_040E, (0u16).to_le_bytes().to_vec());
    assert_eq!(tbtables::find_root_pointer(&mut img), None);
}

fn a36(v: &[u8]) -> &[u8; 36] {
    v.try_into().unwrap()
}

#[test]
fn validate_rsdp_legs_exact() {
    // rev 0: 20-byte checksum only (tail irrelevant):
    let mut good = vec![0u8; 36];
    good[..8].copy_from_slice(b"RSD PTR ");
    good[9..15].copy_from_slice(b"BXPC  ");
    good[20..24].copy_from_slice(&36u32.to_le_bytes()); // non-zero tail
    good[8] = csum_zero(&good, 8, 20);
    good[15] = 0;
    assert!(tbtables::validate_rsdp(a36(&good)));
    // broken 20-checksum:
    let mut b0 = good.clone();
    b0[8] ^= 0xFF;
    assert!(!tbtables::validate_rsdp(a36(&b0)));
    // rev 2 ⇒ the 36-sum must also be zero; the non-zero tail
    // (36 = 0x24) breaks it with the 20-sum byte fixed:
    let mut b2 = good.clone();
    b2[15] = 2;
    assert!(!tbtables::validate_rsdp(a36(&b2)));
    // rev 2 zero-tail fixture ⇒ both sums shared byte fixes both:
    let mut ok2 = vec![0u8; 36];
    ok2[..8].copy_from_slice(b"RSD PTR ");
    ok2[9..15].copy_from_slice(b"BXPC  ");
    ok2[15] = 2;
    ok2[8] = csum_zero(&ok2, 8, 36);
    assert!(tbtables::validate_rsdp(a36(&ok2)));
    // wrong signature:
    let mut w = ok2.clone();
    w[5] = b'X';
    assert!(!tbtables::validate_rsdp(a36(&w)));
}

#[test]
fn validation_enabled_legs_checksum_dup_and_flag() {
    // acpi_verify_table_checksum = 1 branch (data level, D-15-7):
    // VERIFIED flags, duplication collapse, no second print.
    let mut img = Image::new();
    img.put(0x000F_6500, rsdp_v0(0x0100_0000));
    img.put(
        0x0100_0000,
        root_table(b"RSDT", &[0x0200_0000, 0x0202_0000, 0x0203_0000], false),
    );
    // T1/T2: identical signature/length/body at different
    // addresses (compare_tables = full-body memcmp, > 256 bytes:
    // multi-chunk leg).
    let t1 = std_table(b"DUPP", 40 + 300, 1);
    img.put(0x0200_0000, t1);
    img.put(0x0202_0000, std_table(b"DUPP", 40 + 300, 1));
    let mut t3 = std_table(b"OTHR", 0x40, 1);
    t3[36] = 0xAB;
    fix_checksum(&mut t3);
    img.put(0x0203_0000, t3);

    let (list, _, lines, st) = init_with(&mut img, 0x000F_6500, true);
    assert!(st.is_ok());
    // T1 installed (VERIFIED), T2 collapsed onto index 0 (no new
    // slot, NO second print), T3 installed.
    assert_eq!(list.current_table_count, 2);
    assert_eq!(list.tables[0].signature, *b"DUPP");
    assert_eq!(list.tables[0].flags, ORIGIN_PHYSICAL | TABLE_IS_VERIFIED);
    assert_eq!(list.tables[1].signature, *b"OTHR");
    assert_eq!(list.tables[1].flags, ORIGIN_PHYSICAL | TABLE_IS_VERIFIED);
    assert_eq!(lines.len(), 2 + 2); // RSDP RSDT DUPP OTHR
}

#[test]
fn validation_enabled_bad_checksum_rejects_table() {
    let mut img = Image::new();
    img.put(0x000F_6500, rsdp_v0(0x0100_0000));
    img.put(0x0100_0000, root_table(b"RSDT", &[0x0200_0000], false));
    let mut bad = std_table(b"BADT", 0x40, 1);
    let n = bad.len() - 1;
    bad[n] ^= 0x55;
    img.put(0x0200_0000, bad);
    let (list, _, lines, st) = init_with(&mut img, 0x000F_6500, true);
    assert!(st.is_ok()); // the RSDT loop ignores per-table failures
    assert_eq!(list.current_table_count, 0);
    // The header NEVER printed: tbinstal.c installs (and prints)
    // only after verify.
    assert_eq!(lines.len(), 2);
}

#[test]
fn sanitize_and_printf_semantics() {
    // Standard branch: NUL/control/high bytes → '?' (fix_string);
    // the Reserving `%4s` uses RAW C-string semantics (NUL stops,
    // right-align space-pad to 4).
    let mut img = Image::new();
    img.put(0x000F_6500, rsdp_v0(0x0100_0000));
    img.put(0x0100_0000, root_table(b"RSDT", &[0x0200_0000], false));
    img.put(0x0200_0000, std_table_dirty(b"A\x00CD", 0x40));
    let (list, _, mut lines, st) = init_with(&mut img, 0x000F_6500, false);
    assert!(st.is_ok());
    assert_eq!(
        lines[2],
        "ACPI: A?CD 0x0000000002000000 000040 (v01 BO?H?S BX?P??   00000001 BXPC 00000001)"
    );
    let mut reserves = Vec::new();
    tbtables::reserve_initial_tables(&list, &mut SinkRecorder(&mut lines), &mut |s, z| {
        reserves.push((s, z))
    });
    // "%4s" over b"A\x00CD": stops after 'A' ⇒ 3-space pad + "A".
    assert_eq!(
        lines[3],
        "ACPI: Reserving    A table memory at [mem 0x2000000-0x200003f]"
    );
    assert_eq!(reserves, [(0x0200_0000, 0x40)]);
}

/// Adapter: keep appending to an existing Vec via the LogSink.
struct SinkRecorder<'a>(&'a mut Vec<String>);

impl tbtables::LogSink for SinkRecorder<'_> {
    fn line(&mut self, text: &[u8]) {
        self.0.push(String::from_utf8_lossy(text).into_owned());
    }
}

#[test]
fn checksum_utility_leg() {
    let mut t = vec![1u8, 2, 3, 0];
    let s: u8 = t.iter().fold(0, |a, b| a.wrapping_add(*b));
    t[3] = 0u8.wrapping_sub(s);
    assert_eq!(tbtables::ut_verify_checksum(&t), Ok(()));
    t[2] ^= 8;
    assert_eq!(tbtables::ut_verify_checksum(&t), Err(AStatus::BadChecksum));
}
