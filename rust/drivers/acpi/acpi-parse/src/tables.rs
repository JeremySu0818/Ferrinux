//! Table root discovery + root-table walk (tbxfroot.c / tbutils.c mirror).
//!
//! The payload runs with physical identity mapping, so this module is
//! written against pure slices + a caller-supplied address reader,
//! keeping it host-testable against the captured fixtures.

use super::{checksum_ok, le32, le64, AcpiErr, AcpiResult};

/// RSDP signature "RSD PTR " (aclocal.h ACP_SIG_STRING_LENGTH=8).
const RSDP_SIG: &[u8; 8] = b"RSD PTR ";

/// tbxfroot.c::acpi_tb_scan_memory_for_rsdp — 16-byte stride search
/// over the given windows (`ACPI_RSDP_SCAN_STEP`); every 16-byte
/// candidate runs `acpi_tb_validate_rsdp` (signature AND checksums)
/// and failures keep searching. `windows` is a list of
/// (bytes, base_address) pairs (EBDA then 0xE0000 window, in order).
pub fn scan_rsdp<'a>(windows: &[(&'a [u8], usize)]) -> AcpiResult<(&'a [u8], usize)> {
    for (mem, base) in windows {
        let mut off = 0usize;
        // for (mem_rover = start; mem_rover < end; rover += 16) —
        // candidates whose validation view would exceed the mapping
        // cannot validate (bounded here; real windows always contain
        // the 36-byte RSDP well inside).
        while off + 20 <= mem.len() {
            if validate_rsdp(&mem[off..]).is_ok() {
                return Ok((&mem[off..], *base + off));
            }
            off += 16;
        }
    }
    // "A valid RSDP was not found" (AE_NOT_FOUND).
    Err(AcpiErr::NoRsdp)
}

/// tbxfroot.c::acpi_tb_validate_rsdp: "RSD PTR " signature, byte
/// 0-19 checksum always; revision > 0 additionally validates the
/// full-length extended checksum. Returns the revision.
pub fn validate_rsdp(rsdp: &[u8]) -> AcpiResult<u8> {
    if rsdp.len() < 20 || &rsdp[..8] != RSDP_SIG {
        return Err(AcpiErr::NoRsdp);
    }
    let rev = rsdp[15];
    if !checksum_ok(&rsdp[..20]) {
        return Err(AcpiErr::RsdpChecksum);
    }
    if rev > 0 {
        // acpi_table_rsdp (actbl.h, ACPI_OEM_ID_SIZE=6): length u32
        // at 20, xsdt u64 at 24, extended_checksum at 28.
        let len = le32(rsdp, 20).map_err(|_| AcpiErr::TableTruncated)? as usize;
        if len > rsdp.len() {
            return Err(AcpiErr::TableTruncated);
        }
        if !checksum_ok(&rsdp[..len]) {
            return Err(AcpiErr::RsdpChecksum);
        }
    }
    Ok(rev)
}

/// Parsed RSDP pointers (acpi_table_rsdp).
#[derive(Clone, Copy, Debug)]
pub struct Rsdp {
    pub revision: u8,
    pub rsdt_address: u32,
    pub xsdt_address: u64,
}

/// Extract the RSDT/XSDT addresses after validation.
pub fn rsdp_get(rsdp: &[u8]) -> AcpiResult<Rsdp> {
    let revision = validate_rsdp(rsdp)?;
    let rsdt_address = le32(rsdp, 16).map_err(|_| AcpiErr::TableTruncated)?;
    let mut xsdt_address = 0u64;
    if revision > 0 {
        // Extended checksum above covered len; read the 64-bit XSDT.
        xsdt_address = le64(rsdp, 24).map_err(|_| AcpiErr::TableTruncated)?;
    }
    Ok(Rsdp {
        revision,
        rsdt_address,
        xsdt_address,
    })
}

/// One root-table entry: signature + physical address + declared length
/// (acpi_get_entry_* / acpi_gbl_root_table_list.entries[]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableRef {
    pub sig: [u8; 4],
    pub address: u64,
    pub length: u32,
}

/// tbutils.c::acpi_tb_parse_root_table: walk the RSDT/XSDT entries
/// (stride 4/8 per acpi_get_entry_width), for each entry read the
/// 16-byte acpi_table_header prefix, record sig+length, then run the
/// caller's sink (the baseline verifies checksum + installs).
/// `read_at` fetches a physical window (None = unmapped/absent → the
/// baseline skips the entry with AE_AML_NO_MEMORY-equivalent handling:
/// acpi_tb_parse_root_table: `if (!ACPI_SUCCESS(status)) continue`
/// family for bad entries — here Err is propagated only for
/// malformed roots, skipped entries return from the walk as absent).
pub fn walk_root<'a, F>(root: &'a [u8], is_xsdt: bool, mut read_at: F) -> AcpiResult<VecRef>
where
    F: FnMut(u64) -> Option<&'a [u8]>,
{
    // VecRef kept as a concrete Vec via VecRef::finish(); see below.
    let step = if is_xsdt { 8 } else { 4 };
    let mut out = VecRef::new();
    let mut e = 36usize; // sizeof(acpi_table_header)
    while e + step <= root.len() {
        let addr = if is_xsdt {
            le64(root, e)?
        } else {
            le32(root, e)? as u64
        };
        e += step;
        if addr == 0 {
            continue; // acpi_tb_parse_root_table skips null entries
        }
        let Some(hdr) = read_at(addr) else { continue };
        if hdr.len() < 36 {
            return Err(AcpiErr::TableTruncated);
        }
        let length = le32(hdr, 4)?;
        let mut sig = [0u8; 4];
        sig.copy_from_slice(&hdr[..4]);
        out.push(TableRef {
            sig,
            address: addr,
            length,
        })?;
    }
    Ok(out)
}

/// Small indirection so this module stays alloc-free while the payload
/// and tests collect entries (fixed capacity — root tables are far
/// below this; overflow is a fail-loud AcpiErr).
pub struct VecRef {
    pub entries: [TableRef; 64],
    pub count: usize,
}

impl VecRef {
    fn new() -> Self {
        VecRef {
            // safe: fixed array, only `count` elements ever read
            entries: [TableRef {
                sig: [0; 4],
                address: 0,
                length: 0,
            }; 64],
            count: 0,
        }
    }
    fn push(&mut self, r: TableRef) -> AcpiResult<()> {
        if self.count >= self.entries.len() {
            return Err(AcpiErr::RootEntryRange);
        }
        self.entries[self.count] = r;
        self.count += 1;
        Ok(())
    }
    pub fn find(&self, sig: &[u8; 4]) -> Option<TableRef> {
        self.entries[..self.count]
            .iter()
            .find(|t| &t.sig == sig)
            .copied()
    }
}
