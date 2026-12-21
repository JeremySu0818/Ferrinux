//! Runtime ACPI table registry lifecycle (tbdata.c / tbinstal.c /
//! tbxfload.c): the post-`acpi_initialize_tables` legs — acquire,
//! verify (checksum + duplication), install, get, uninstall,
//! unload. The F.15a initial install (RSDT/XSDT walk) lives in
//! `tbtables.rs`; this module is the `acpi_load_table` /
//! `acpi_unload_table` / `acpi_get_table` substrate every later
//! table consumer reads.
//!
//! Model boundaries (recorded, fail-loud where observable):
//! - Only `ACPI_TABLE_ORIGIN_INTERNAL_PHYSICAL` origins (the
//!   fixture's; virtual origins take the upstream
//!   `AE_BAD_PARAMETER` / `AE_NO_MEMORY` legs).
//! - `acpi_tb_resize_root_table_list` is `AE_SUPPORT` without
//!   `ACPI_ROOT_ALLOW_RESIZE` (the static list's flag state) —
//!   a full list refuses with `AStatus::Support`.
//! - `acpi_tb_notify_table` has no installed handlers this era
//!   (the handler-list era is the recorded `tbevent` absence);
//!   the notify leg is a no-op ledger.
//! - `acpi_tb_unload_table`'s namespace-unload leg is out of
//!   this slice (namespace runtime era); `unload_table` performs
//!   the registry removal + the DSDT-owner refusal.

use crate::tbtables::{TableDesc, TableSource, RootTableList, ACPI_HDR_LEN, TABLE_IS_VERIFIED};
use crate::AStatus;

/// `ACPI_TABLE_IS_LOADED` (actbl.h:366) — set by the
/// namespace-load completion seam (`mark_loaded`); the
/// duplication check distinguishes still-loaded tables
/// (AE_ALREADY_EXISTS) from verified-but-unloaded ones
/// (AE_CTRL_TERMINATE, reloadable).
pub const TABLE_IS_LOADED: u8 = 8;
/// `ACPI_TABLE_ORIGIN_INTERNAL_PHYSICAL` (actbl.h:362).
pub const ORIGIN_INTERNAL_PHYSICAL: u8 = 1;
/// `ACPI_TABLE_ORIGIN_INTERNAL_VIRTUAL` (actbl.h:363).
pub const ORIGIN_INTERNAL_VIRTUAL: u8 = 2;
/// `ACPI_TABLE_ORIGIN_EXTERNAL_VIRTUAL` (actbl.h:361).
pub const ORIGIN_EXTERNAL_VIRTUAL: u8 = 0;
/// `ACPI_TABLE_ORIGIN_MASK` (actbl.h:364).
pub const ORIGIN_MASK: u8 = 3;

/// `struct acpi_table_header` (actbl.h:288-303) — the
/// 36-byte common header the acquire leg reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableHeader {
    pub signature: [u8; 4],
    pub length: u32,
    pub revision: u8,
    pub checksum: u8,
    pub oemid: [u8; 6],
    pub oem_table_id: [u8; 8],
    pub oem_revision: u32,
    pub creator_id: u32,
    pub creator_revision: u32,
}

/// `acpi_tb_parse_table_header` (tbvalid.c): the header must
/// fit, declare a non-zero signature and a length that covers
/// the header and does not overrun the read window.
pub fn parse_table_header(data: &[u8]) -> Result<TableHeader, AStatus> {
    if data.len() < ACPI_HDR_LEN {
        return Err(AStatus::InvalidTableLength);
    }
    let mut sig = [0u8; 4];
    sig.copy_from_slice(&data[0..4]);
    if sig == [0; 4] {
        return Err(AStatus::BadSignature);
    }
    let length = u32::from_le_bytes([data[4], data[5], data[6], data[7]]);
    if length < ACPI_HDR_LEN as u32 {
        return Err(AStatus::InvalidTableLength);
    }
    // The upper bound applies only when the caller supplied the
    // full table window; the acquire leg maps just the header
    // (upstream maps `sizeof(struct acpi_table_header)` and
    // trusts the length field).
    if data.len() > ACPI_HDR_LEN && length as usize > data.len() {
        return Err(AStatus::InvalidTableLength);
    }
    let mut oemid = [0u8; 6];
    oemid.copy_from_slice(&data[10..16]);
    let mut oem_table_id = [0u8; 8];
    oem_table_id.copy_from_slice(&data[16..24]);
    Ok(TableHeader {
        signature: sig,
        length,
        revision: data[8],
        checksum: data[9],
        oemid,
        oem_table_id,
        oem_revision: u32::from_le_bytes([data[24], data[25], data[26], data[27]]),
        creator_id: u32::from_le_bytes([data[28], data[29], data[30], data[31]]),
        creator_revision: u32::from_le_bytes([data[32], data[33], data[34], data[35]]),
    })
}

/// `acpi_tb_acquire_temp_table` (tbdata.c:223-263) for the
/// physical origin: read the header from `address` through the
/// `TableSource` seam and fill the temp descriptor (state
/// "INSTALLED", unvalidated). Virtual origins take the
/// upstream refusals: INTERNAL_VIRTUAL without a supplied
/// table → `AE_BAD_PARAMETER`; unknown origin → `AE_NO_MEMORY`.
pub fn acquire_temp_table(
    src: &mut dyn TableSource,
    address: u64,
    flags: u8,
) -> Result<TableDesc, AStatus> {
    match flags & ORIGIN_MASK {
        ORIGIN_INTERNAL_PHYSICAL => {
            let mut hdr = [0u8; ACPI_HDR_LEN];
            if !src.read_phys(address, &mut hdr) {
                return Err(AStatus::NoMemory); // map failure
            }
            let h = parse_table_header(&hdr)?;
            Ok(TableDesc {
                address,
                length: h.length,
                signature: h.signature,
                flags,
                validation_count: 0,
            })
        }
        ORIGIN_INTERNAL_VIRTUAL => Err(AStatus::BadParameter),
        ORIGIN_EXTERNAL_VIRTUAL => Err(AStatus::BadParameter),
        _ => Err(AStatus::NoMemory),
    }
}

/// `acpi_tb_check_duplication` (tbdata.c:405-458) over the
/// installed list: only VERIFIED entries are compared; an
/// identical signature+length+address (the content compare
/// degrades to header identity in this model — the full-body
/// `memcmp` needs a mapped body seam, recorded) is
/// `AE_ALREADY_EXISTS` when still loaded, `AE_CTRL_TERMINATE`
/// (carrying the existing index) when verified-but-unloaded.
pub fn check_duplication(list: &RootTableList, desc: &TableDesc) -> Result<Option<u32>, AStatus> {
    for i in 0..list.current_table_count as usize {
        let e = &list.tables[i];
        if e.flags & TABLE_IS_VERIFIED == 0 {
            continue;
        }
        if e.signature != desc.signature || e.length != desc.length || e.address != desc.address {
            continue;
        }
        if e.flags & TABLE_IS_LOADED != 0 {
            return Err(AStatus::Already);
        }
        return Ok(Some(i as u32));
    }
    Ok(None)
}

/// Streaming `acpi_ut_verify_checksum` (utcksum.c:40-70) over a
/// physical table: the 8-bit sum must be 0. Reads in fixed
/// 256-byte windows (allocation-free, the crate's no_std shape).
fn verify_checksum_chunked(
    src: &mut dyn TableSource,
    address: u64,
    length: u32,
) -> Result<(), AStatus> {
    const CHUNK: usize = 256;
    let mut sum = 0u8;
    let mut off = 0u32;
    while off < length {
        let n = (length - off).min(CHUNK as u32) as usize;
        let mut buf = [0u8; CHUNK];
        if !src.read_phys(address + off as u64, &mut buf[..n]) {
            return Err(AStatus::NoMemory);
        }
        for &b in &buf[..n] {
            sum = sum.wrapping_add(b);
        }
        off += n as u32;
    }
    if sum == 0 {
        Ok(())
    } else {
        Err(AStatus::BadChecksum)
    }
}

/// `acpi_tb_verify_temp_table` (tbdata.c:495-570): validate
/// the header length, enforce an expected signature, verify
/// the table checksum (the `acpi_gbl_enable_table_validation`
/// gate is on in this era), run the duplication check, and
/// set `TABLE_IS_VERIFIED` on success.
pub fn verify_temp_table(
    src: &mut dyn TableSource,
    list: &RootTableList,
    desc: &mut TableDesc,
    signature: Option<&[u8; 4]>,
) -> Result<(), AStatus> {
    if desc.length < ACPI_HDR_LEN as u32 {
        return Err(AStatus::InvalidTableLength);
    }
    if let Some(want) = signature {
        if &desc.signature != want {
            return Err(AStatus::BadSignature);
        }
    }
    verify_checksum_chunked(src, desc.address, desc.length)?;
    if let Some(_dup_index) = check_duplication(list, desc)? {
        // AE_CTRL_TERMINATE leg: the caller maps this to the
        // reinstall path (uninstall temp, return the index).
        return Err(AStatus::CtrlTerminate);
    }
    desc.flags |= TABLE_IS_VERIFIED;
    Ok(())
}

/// `acpi_tb_get_next_table_descriptor` (tbdata.c:660-693) with
/// the resize refusal: a full static list without
/// `ACPI_ROOT_ALLOW_RESIZE` returns `AE_SUPPORT`.
fn next_table_descriptor(list: &mut RootTableList) -> Result<u32, AStatus> {
    if list.current_table_count >= list.max_table_count {
        return Err(AStatus::Support);
    }
    let i = list.current_table_count;
    list.current_table_count += 1;
    Ok(i)
}

/// `acpi_tb_install_table_with_override` (tbinstal.c:34-71) minus
/// the override leg (no host override handler this era — the
/// `acpi_tb_override_table` seam is recorded absent): append
/// the verified descriptor at the next free slot.
pub fn install_table(list: &mut RootTableList, desc: &TableDesc) -> Result<u32, AStatus> {
    let i = next_table_descriptor(list)?;
    list.tables[i as usize] = *desc;
    Ok(i)
}

/// `acpi_tb_install_standard_table` (tbinstal.c:104-175) minus
/// the table lock + notify legs: acquire the temp descriptor,
/// verify, and install. The `AE_CTRL_TERMINATE` duplication
/// leg uninstalls the temp descriptor and returns the existing
/// index with `Ok` (the C `*table_index = i; return AE_OK`).
/// `disable_ssdt` models `acpi_gbl_disable_ssdt_table_install`
/// (the !reload SSDT-skip leg).
pub fn install_standard_table(
    src: &mut dyn TableSource,
    list: &mut RootTableList,
    address: u64,
    flags: u8,
    reload: bool,
    disable_ssdt: bool,
) -> Result<u32, AStatus> {
    let mut desc = acquire_temp_table(src, address, flags)?;
    if !reload && disable_ssdt && &desc.signature == b"SSDT" {
        return Err(AStatus::NotExist); // the C goto release_and_exit
    }
    match verify_temp_table(src, list, &mut desc, None) {
        Ok(()) => install_table(list, &desc),
        Err(AStatus::CtrlTerminate) => {
            // The temp descriptor is uninstalled; find the
            // existing entry (the duplication check's index).
            match check_duplication(list, &desc)? {
                Some(i) => Ok(i),
                None => Err(AStatus::NoMemory),
            }
        }
        Err(e) => Err(e),
    }
}

/// `acpi_tb_get_table` / `acpi_get_table` (tbxfload.c): the
/// `instance`-th entry whose signature matches (instance 0 =
/// first), skipping empty slots.
pub fn get_table(list: &RootTableList, signature: &[u8; 4], instance: u32) -> Option<u32> {
    let mut seen = 0u32;
    for i in 0..list.current_table_count as usize {
        let e = &list.tables[i];
        if e.address == 0 || &e.signature != signature {
            continue;
        }
        if seen == instance {
            return Some(i as u32);
        }
        seen += 1;
    }
    None
}

/// `acpi_get_table_with_length` (tbxfload.c): `get_table` plus
/// the exact-length requirement (`AE_BAD_PARAMETER` on a
/// length mismatch).
pub fn get_table_with_length(
    list: &RootTableList,
    signature: &[u8; 4],
    instance: u32,
    length: u32,
) -> Result<u32, AStatus> {
    let i = get_table(list, signature, instance).ok_or(AStatus::NotExist)?;
    if list.tables[i as usize].length != length {
        return Err(AStatus::BadParameter);
    }
    Ok(i)
}

/// `acpi_tb_invalidate_table` (tbdata.c:341): clear the
/// descriptor (address/length/signature/flags — the slot
/// itself is retained; `current_table_count` is untouched).
pub fn invalidate_table(desc: &mut TableDesc) {
    *desc = TableDesc::new();
}

/// `acpi_tb_uninstall_table` (tbinstal.c:283-306): no-op when
/// the descriptor has no address; otherwise invalidate and
/// clear the address. Virtual-origin bodies are freed in C
/// (`ACPI_FREE(pointer)`); this model has no owned body.
pub fn uninstall_table(list: &mut RootTableList, index: u32) {
    if let Some(e) = list.tables.get_mut(index as usize) {
        if e.address == 0 {
            return;
        }
        invalidate_table(e);
    }
}

/// The namespace-load completion seam: mark an installed
/// entry `ACPI_TABLE_IS_LOADED` (the `acpi_tb_load_namespace`
/// outcome — namespace runtime era).
pub fn mark_loaded(list: &mut RootTableList, index: u32) -> Result<(), AStatus> {
    let e = list.tables.get_mut(index as usize).ok_or(AStatus::NotExist)?;
    if e.address == 0 {
        return Err(AStatus::NotExist);
    }
    e.flags |= TABLE_IS_LOADED;
    Ok(())
}

/// `acpi_unload_table` (tbxfload.c:437-450): index 1 is the
/// DSDT owner and cannot be unloaded (`AE_TYPE`); otherwise
/// uninstall the entry. The namespace-unload leg
/// (`acpi_tb_unload_table`) is the recorded namespace-era
/// absence — the registry removal is modeled.
pub fn unload_table(list: &mut RootTableList, index: u32) -> Result<(), AStatus> {
    if index == 1 {
        return Err(AStatus::Type);
    }
    if index as usize >= list.tables.len() {
        return Err(AStatus::NotExist);
    }
    uninstall_table(list, index);
    Ok(())
}

/// `acpi_tb_notify_table` (tbdata.c:1089): no handlers are
/// installed this era (the `acpi_gbl_table_handler` era is the
/// recorded absence) — the event is a no-op ledger.
pub fn notify_table(_event: u32, _signature: &[u8; 4]) {}
