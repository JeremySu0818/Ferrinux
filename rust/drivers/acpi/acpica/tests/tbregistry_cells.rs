//! Runtime table registry host cells (tbdata.c / tbinstal.c /
//! tbxfload.c): acquire -> verify (checksum, signature,
//! duplication) -> install -> get/get_with_length ->
//! uninstall/unload, over a sparse physical image with
//! checksum-correct synthetic tables.

use acpi_acpica::tbregistry as tb;
use acpi_acpica::tbtables::{self, RootTableList, TableDesc, ACPI_MAX_TABLES, TABLE_IS_VERIFIED};
use acpi_acpica::AStatus;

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

/// A checksum-correct table: 36-byte header + body bytes.
fn make_table(sig: &[u8; 4], body_len: u32, revision: u8) -> Vec<u8> {
    let len = 36 + body_len;
    let mut t = vec![0u8; len as usize];
    t[..4].copy_from_slice(sig);
    t[4..8].copy_from_slice(&len.to_le_bytes());
    t[8] = revision;
    t[10..16].copy_from_slice(b"BOCHS ");
    t[16..24].copy_from_slice(b"BXPC    ");
    t[24..28].copy_from_slice(&1u32.to_le_bytes());
    t[28..32].copy_from_slice(b"BXPC");
    t[32..36].copy_from_slice(&1u32.to_le_bytes());
    for (i, b) in t.iter_mut().enumerate().skip(36) {
        *b = (i as u8).wrapping_mul(7).wrapping_add(3);
    }
    // checksum: 8-bit sum over the whole table must be 0.
    let sum = t.iter().fold(0u8, |a, b| a.wrapping_add(*b));
    t[9] = 0u8.wrapping_sub(sum);
    t
}

fn new_list() -> RootTableList {
    let mut l = RootTableList::new();
    l.max_table_count = ACPI_MAX_TABLES as u32;
    l
}

#[test]
fn install_verify_get_roundtrip() {
    let mut img = Image::new();
    img.put(0x1000, make_table(b"SSDT", 64, 2));
    img.put(0x2000, make_table(b"HPET", 32, 1));
    let mut list = new_list();
    let i = tb::install_standard_table(&mut img, &mut list, 0x1000, tb::ORIGIN_INTERNAL_PHYSICAL, true, false)
        .expect("SSDT install");
    let j = tb::install_standard_table(&mut img, &mut list, 0x2000, tb::ORIGIN_INTERNAL_PHYSICAL, true, false)
        .expect("HPET install");
    assert_eq!((i, j), (0, 1));
    assert_eq!(list.current_table_count, 2);
    assert_eq!(list.tables[0].signature, *b"SSDT");
    assert_eq!(list.tables[0].flags & TABLE_IS_VERIFIED, TABLE_IS_VERIFIED);
    assert_eq!(list.tables[1].length, 36 + 32);
    assert_eq!(tb::get_table(&list, b"HPET", 0), Some(1));
    assert_eq!(tb::get_table(&list, b"SSDT", 1), None);
    assert_eq!(tb::get_table_with_length(&list, b"SSDT", 0, 100), Ok(0));
    assert_eq!(
        tb::get_table_with_length(&list, b"SSDT", 0, 99),
        Err(AStatus::BadParameter)
    );
    assert_eq!(tb::get_table_with_length(&list, b"XXXX", 0, 100), Err(AStatus::NotExist));
}

#[test]
fn bad_checksum_refused_and_not_installed() {
    let mut img = Image::new();
    let mut bad = make_table(b"DSDT", 48, 2);
    bad[40] ^= 0xFF; // break the checksum
    img.put(0x3000, bad);
    let mut list = new_list();
    assert_eq!(
        tb::install_standard_table(&mut img, &mut list, 0x3000, tb::ORIGIN_INTERNAL_PHYSICAL, true, false),
        Err(AStatus::BadChecksum)
    );
    assert_eq!(list.current_table_count, 0);
    assert_eq!(list.tables[0], TableDesc::new());
}

#[test]
fn duplication_loaded_is_already_exists_unloaded_is_terminate() {
    let mut img = Image::new();
    img.put(0x4000, make_table(b"SSDT", 16, 2));
    let mut list = new_list();
    let i = tb::install_standard_table(&mut img, &mut list, 0x4000, tb::ORIGIN_INTERNAL_PHYSICAL, true, false)
        .unwrap();
    // Verified but NOT loaded: reinstall returns the existing
    // index with Ok (the AE_CTRL_TERMINATE leg).
    let again = tb::install_standard_table(&mut img, &mut list, 0x4000, tb::ORIGIN_INTERNAL_PHYSICAL, true, false)
        .expect("reinstall of unloaded dup");
    assert_eq!(again, i);
    assert_eq!(list.current_table_count, 1);
    // Mark loaded: the same reinstall is now AE_ALREADY_EXISTS.
    tb::mark_loaded(&mut list, i).unwrap();
    assert_eq!(
        tb::install_standard_table(&mut img, &mut list, 0x4000, tb::ORIGIN_INTERNAL_PHYSICAL, true, false),
        Err(AStatus::Already)
    );
}

#[test]
fn uninstall_and_unload() {
    let mut img = Image::new();
    img.put(0x5000, make_table(b"SSDT", 16, 2));
    img.put(0x6000, make_table(b"SSDT", 16, 2));
    let mut list = new_list();
    let a = tb::install_standard_table(&mut img, &mut list, 0x5000, tb::ORIGIN_INTERNAL_PHYSICAL, true, false)
        .unwrap();
    let b = tb::install_standard_table(&mut img, &mut list, 0x6000, tb::ORIGIN_INTERNAL_PHYSICAL, true, false)
        .unwrap();
    assert_eq!(tb::get_table(&list, b"SSDT", 0), Some(a));
    assert_eq!(tb::get_table(&list, b"SSDT", 1), Some(b));
    // uninstall invalidates in place (slot retained, count unchanged).
    tb::uninstall_table(&mut list, a);
    assert_eq!(list.tables[a as usize], TableDesc::new());
    assert_eq!(list.current_table_count, 2);
    assert_eq!(tb::get_table(&list, b"SSDT", 0), Some(b));
    // unload refuses index 1 (DSDT owner) and out-of-range.
    assert_eq!(tb::unload_table(&mut list, 1), Err(AStatus::Type));
    assert_eq!(tb::unload_table(&mut list, 999), Err(AStatus::NotExist));
    // unload of a valid entry invalidates it.
    let mut img2 = Image::new();
    img2.put(0x7000, make_table(b"HPET", 16, 1));
    let c = tb::install_standard_table(&mut img2, &mut list, 0x7000, tb::ORIGIN_INTERNAL_PHYSICAL, true, false)
        .unwrap();
    assert_eq!(tb::unload_table(&mut list, c), Ok(()));
    assert_eq!(list.tables[c as usize], TableDesc::new());
}

#[test]
fn header_and_acquire_error_legs() {
    let mut img = Image::new();
    img.put(0x8000, make_table(b"SSDT", 16, 2));
    // Short window / bad origin / unmapped address.
    assert_eq!(
        tb::acquire_temp_table(&mut img, 0x8000, tb::ORIGIN_INTERNAL_VIRTUAL),
        Err(AStatus::BadParameter)
    );
    assert_eq!(
        tb::acquire_temp_table(&mut img, 0x8000, 3),
        Err(AStatus::NoMemory)
    );
    assert_eq!(
        tb::acquire_temp_table(&mut img, 0x9000, tb::ORIGIN_INTERNAL_PHYSICAL),
        Err(AStatus::NoMemory)
    );
    // Zero-signature header is refused at parse time.
    let mut zero_sig = make_table(b"SSDT", 16, 2);
    zero_sig[..4].copy_from_slice(&[0; 4]);
    let mut img2 = Image::new();
    img2.put(0xA000, zero_sig);
    assert_eq!(
        tb::acquire_temp_table(&mut img2, 0xA000, tb::ORIGIN_INTERNAL_PHYSICAL),
        Err(AStatus::BadSignature)
    );
    // Expected-signature mismatch in verify.
    let list = new_list();
    let mut desc = tb::acquire_temp_table(&mut img, 0x8000, tb::ORIGIN_INTERNAL_PHYSICAL).unwrap();
    assert_eq!(
        tb::verify_temp_table(&mut img, &list, &mut desc, Some(b"HPET")),
        Err(AStatus::BadSignature)
    );
    assert_eq!(
        tb::verify_temp_table(&mut img, &list, &mut desc, Some(b"SSDT")),
        Ok(())
    );
    assert_eq!(desc.flags & TABLE_IS_VERIFIED, TABLE_IS_VERIFIED);
}

#[test]
fn ssdt_disable_leg() {
    let mut img = Image::new();
    img.put(0xB000, make_table(b"SSDT", 16, 2));
    let mut list = new_list();
    // !reload + disable_ssdt skips SSDT installs (the C goto).
    assert_eq!(
        tb::install_standard_table(&mut img, &mut list, 0xB000, tb::ORIGIN_INTERNAL_PHYSICAL, false, true),
        Err(AStatus::NotExist)
    );
    assert_eq!(list.current_table_count, 0);
    // reload=true installs it despite the disable flag.
    tb::install_standard_table(&mut img, &mut list, 0xB000, tb::ORIGIN_INTERNAL_PHYSICAL, true, true)
        .unwrap();
    assert_eq!(list.current_table_count, 1);
}
