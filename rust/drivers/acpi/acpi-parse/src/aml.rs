//! Static AML namespace parse — mirror of the acpica parse-state
//! widths actually exercised by the pinned VM's DSDT (QEMU AmlBuilder
//! blob, header revision 1).
//!
//! Widths/semantics are 1:1 with the frozen baseline:
//! - `acpi_ps_get_next_package_length` (psargs.c):
//!   byte_count = b0 >> 6; value = b0 & mask, mask = 0x3F when
//!   byte_count == 0 else 0x0F; byte k (k>=1) contributes
//!   `b[k] << (8*k - 4)` ("Byte1->[04:11]" comment).
//! - `acpi_ps_get_next_package_end`: exclusive end = pkg_start + value
//!   (value includes the PkgLength bytes, excludes the opcode).
//! - `acpi_ps_get_next_namestring` (psargs.c): ROOT 5C / PARENT 5E
//!   prefixes, DUAL 2E (2 segs), MULTI 2F + count, 0x00 = null_name,
//!   else one 4-char NameSeg.
//! - `acpi_ps_get_next_field` (psargs.c): 0x00 ReservedField (0x00 +
//!   PkgLength-encoded bits), 0x01 AccessField (+Type,Attribute),
//!   0x02 Connection (Buffer|NameString), 0x03 ExtAccess (+3 bytes),
//!   default NamedField = NameSeg + PkgLength-encoded bits.
//! - opcodes (amlcode.h): NAME=08 ALIAS=09 SCOPE=10 METHOD=14
//!   EXTERNAL=15 BUFFER=11 PACKAGE=12 ZERO=00 ONE=01 ONES=FF
//!   BYTE=0A WORD=0B DWORD=0C QWORD=0E STRING=0D
//!   5B:01 Mutex 02 Event 80 Region 81 Field 82 Device 83 Processor
//!   84 PowerResource 85 ThermalZone 86 IndexField 87 BankField
//!   88 DataRegion.
//! - ACPI-1.0 strings (table revision < 2): 0D + chars + NUL, no
//!   length. Revision >= 2 adds the 4-byte length (incl. NUL).
//!
//! Method bodies are OPAQUE (recorded, not executed) — no interpreter
//! in this slice (documented deferral, \_OSC legs).

use super::{le16, le32, le64, AcpiErr, AcpiResult};

/// Max recorded namespace entries (fail-loud beyond; VM records 241).
pub const NS_CAPACITY: usize = 512;
/// Max full dotted path length (fail-loud beyond).
pub const PATH_CAPACITY: usize = 48;

mod op {
    pub const ZERO: u16 = 0x00;
    pub const ONE: u16 = 0x01;
    pub const NAME: u16 = 0x08;
    pub const ALIAS: u16 = 0x09;
    pub const SCOPE: u16 = 0x10;
    pub const BUFFER: u16 = 0x11;
    pub const PACKAGE: u16 = 0x12;
    pub const METHOD: u16 = 0x14;
    pub const EXTERNAL: u16 = 0x15;
    pub const BYTE: u16 = 0x0A;
    pub const WORD: u16 = 0x0B;
    pub const DWORD: u16 = 0x0C;
    pub const STRING: u16 = 0x0D;
    pub const QWORD: u16 = 0x0E;
    pub const ONES: u16 = 0xFF;
    pub const MUTEX: u16 = 0x5B01;
    pub const EVENT: u16 = 0x5B02;
    pub const REGION: u16 = 0x5B80;
    pub const FIELD: u16 = 0x5B81;
    pub const DEVICE: u16 = 0x5B82;
    pub const PROCESSOR: u16 = 0x5B83;
    pub const POWERRES: u16 = 0x5B84;
    pub const THERMAL: u16 = 0x5B85;
    pub const INDEXFIELD: u16 = 0x5B86;
    pub const BANKFIELD: u16 = 0x5B87;
}

/// Object kind recorded for a namespace entry.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Scope,
    Device,
    Processor,
    PowerRes,
    Thermal,
    Method,
    Field,
    Region,
    Alias,
    External,
    Mutex,
    Event,
    Int,
    Str,
    Buf,
    Pkg,
}

/// The scope-declaring object kinds (`acpi_ns_lookup`'s container
/// set: Scope/Device/Processor/PowerResource/ThermalZone): a repeat
/// declaration of the same path refers to the SAME node.
const fn is_container(k: Kind) -> bool {
    matches!(
        k,
        Kind::Scope | Kind::Device | Kind::Processor | Kind::PowerRes | Kind::Thermal
    )
}

/// A recorded namespace entry. `raw` borrows the AML image (Buf
/// payload bytes / Pkg term after the PkgLength / Method body term
/// list after the flags byte / OperationRegion [space, addr, length]
/// payload / NamedField's owning Field-block region namestring; empty
/// otherwise).
/// `aux`: NamedField bit width in bits for `Kind::Field` entries
/// (acpi_ps_create_field/NamedField pkg-length-encoded width); the
/// MethodFlags byte (arg count in low 3 bits) for `Kind::Method`; the
/// OperationRegion AddressRange constant for `Kind::Region`; 0
/// otherwise. `aux2`: NamedField bit offset (bits) from its region
/// base for `Kind::Field` entries (sum of preceding NamedField +
/// ReservedField widths, per the fieldlist walk); 0 otherwise.
#[derive(Clone, Copy)]
pub struct NsEntry<'a> {
    pub path_len: usize,
    pub path: [u8; PATH_CAPACITY],
    pub kind: Kind,
    pub aux: u64,
    pub aux2: u64,
    pub raw: &'a [u8],
}

impl core::fmt::Debug for NsEntry<'_> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{:?} {}", self.kind, self.path_str())
    }
}

impl<'a> NsEntry<'a> {
    pub fn path_str(&self) -> &str {
        core::str::from_utf8(&self.path[..self.path_len]).unwrap_or("<bad>")
    }

    /// Decode an Int/Zero/One/Ones Name value.
    pub fn int(&self) -> Option<u64> {
        match self.kind {
            Kind::Int => decode_int(self.raw),
            _ => None,
        }
    }

    /// Decode a Str Name value.
    pub fn str_val(&self, rev: u8) -> Option<&'a [u8]> {
        match self.kind {
            Kind::Str => decode_string(self.raw, rev),
            _ => None,
        }
    }

    /// Buffer payload (descriptor bytes for ResourceTemplates).
    pub fn buf(&self) -> Option<&'a [u8]> {
        match self.kind {
            Kind::Buf => Some(self.raw),
            _ => None,
        }
    }

    /// Package view over the recorded raw term (starts at count byte).
    pub fn pkg(&self) -> Option<PkgView<'a>> {
        match self.kind {
            Kind::Pkg => PkgView::parse(self.raw).ok(),
            _ => None,
        }
    }

    /// Method flags byte (arg count = low 3 bits) + body term-list
    /// bytes for a Kind::Method entry.
    pub fn method(&self) -> Option<(u8, &'a [u8])> {
        match self.kind {
            Kind::Method => Some((self.aux as u8, self.raw)),
            _ => None,
        }
    }

    /// (space_id, address, length) for a Kind::Region entry recorded
    /// with the [space, addr const, len const] payload.
    pub fn region_info(&self) -> Option<(u8, u64, u64)> {
        match self.kind {
            Kind::Region => {
                let space = *self.raw.first()?;
                let mut j = 1usize;
                let addr = read_const(self.raw, &mut j).ok()?;
                let len = read_const(self.raw, &mut j).ok()?;
                Some((space, addr, len))
            }
            _ => None,
        }
    }

    /// (region namestring bytes, bit offset from region base, bit
    /// width) for a NamedField entry (Kind::Field with a recorded
    /// region name; the Field-block node carries an empty raw).
    pub fn field_info(&self) -> Option<(&'a [u8], u64, u64)> {
        match self.kind {
            Kind::Field if !self.raw.is_empty() => Some((self.raw, self.aux2, self.aux)),
            _ => None,
        }
    }
}

/// Fixed-capacity flat namespace (payload-safe; no allocator).
pub struct Namespace<'a> {
    entries: [NsEntry<'a>; NS_CAPACITY],
    count: usize,
}

impl<'a> Default for Namespace<'a> {
    fn default() -> Self {
        Self::new()
    }
}

impl<'a> Namespace<'a> {
    /// const so the payload can hold one in a `static mut` (no
    /// constructor runs at boot; every field starts inert).
    pub const fn new() -> Self {
        Namespace {
            entries: [NsEntry {
                path_len: 0,
                path: [0; PATH_CAPACITY],
                kind: Kind::Scope,
                aux: 0,
                aux2: 0,
                raw: &[],
            }; NS_CAPACITY],
            count: 0,
        }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn iter(&self) -> core::slice::Iter<'_, NsEntry<'a>> {
        self.entries[..self.count].iter()
    }

    /// First entry at exactly `path` (root = "", dot-joined).
    pub fn find(&self, path: &str) -> Option<&NsEntry<'a>> {
        self.iter().find(|e| e.path_str() == path)
    }

    /// Entries whose final segment equals `last`, located under
    /// `parent` ("" = root). Copies up to `out.len()` hits; count
    /// returned.
    pub fn find_children<'b>(
        &'b self,
        parent: &str,
        last: &str,
        out: &mut [&'b NsEntry<'a>],
    ) -> usize {
        let mut n = 0;
        for e in self.iter() {
            let p = e.path_str();
            let seg = match p.strip_prefix(parent) {
                Some(rest) if rest.len() == last.len() + 1 && rest.starts_with('.') => &rest[1..],
                _ => continue,
            };
            if seg == last {
                if n == out.len() {
                    break;
                }
                out[n] = e;
                n += 1;
            }
        }
        n
    }

    fn push(
        &mut self,
        path: &[u8],
        kind: Kind,
        aux: u64,
        aux2: u64,
        raw: &'a [u8],
    ) -> AcpiResult<()> {
        if self.count >= NS_CAPACITY {
            return Err(AcpiErr::AmlPackageLimit);
        }
        if path.len() > PATH_CAPACITY {
            return Err(AcpiErr::AmlBadName);
        }
        // ACPICA node identity (`acpi_ns_lookup`): a Scope/Device and
        // the other container redeclarations TARGET THE EXISTING
        // NODE — the live DSDT re-enters `_SB_`/`_SB_.PCI0`/`\`/`_GPE`
        // via Scope blocks, and only the first node is kept (its kind
        // and payload stand). A repeat of a NON-container name object
        // at an occupied path is a load failure (AE_ALREADY_EXISTS)
        // — loud here too, never a silent duplicate entry.
        if let Some(existing) = self.iter().find(|e| &e.path[..e.path_len] == path) {
            let both_containers = is_container(existing.kind) && is_container(kind);
            return if both_containers {
                Ok(())
            } else {
                Err(AcpiErr::AmlBadName)
            };
        }
        let mut p = [0u8; PATH_CAPACITY];
        p[..path.len()].copy_from_slice(path);
        self.entries[self.count] = NsEntry {
            path_len: path.len(),
            path: p,
            kind,
            aux,
            aux2,
            raw,
        };
        self.count += 1;
        Ok(())
    }

    /// True if an entry exists at exactly `path` (ACPICA node-exists
    /// test for the Field-attach semantics).
    fn exists(&self, path: &[u8]) -> bool {
        self.iter().any(|e| &e.path[..e.path_len] == path)
    }
}

/// Package element value (elements the namespace exposes statically;
/// acpi_ps_get_next_arg ARGP_OBJLIST paths).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Elem<'a> {
    Int(u64),
    Ones,
    /// 4-char NameSeg simple reference (is_leading_char path).
    NameSeg([u8; 4]),
    /// Nested package: raw term AFTER the PkgLength (count+elements).
    Nested(&'a [u8]),
    Str(&'a [u8]),
    /// Buffer payload bytes.
    Buf(&'a [u8]),
}

/// View over a Package term's content (raw starts AT the count byte).
pub struct PkgView<'a> {
    raw: &'a [u8],
}

impl<'a> PkgView<'a> {
    fn parse(raw: &'a [u8]) -> AcpiResult<Self> {
        if raw.is_empty() {
            return Err(AcpiErr::AmlTruncated);
        }
        Ok(PkgView { raw })
    }

    pub fn len(&self) -> usize {
        self.raw[0] as usize
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn elements(&self, rev: u8) -> ElemIter<'a> {
        ElemIter {
            b: self.raw,
            i: 1,
            rev,
            left: self.len(),
        }
    }
}

/// Element iterator (see Elem).
pub struct ElemIter<'a> {
    b: &'a [u8],
    i: usize,
    rev: u8,
    left: usize,
}

impl<'a> Iterator for ElemIter<'a> {
    type Item = AcpiResult<Elem<'a>>;
    fn next(&mut self) -> Option<Self::Item> {
        if self.left == 0 {
            return None;
        }
        self.left -= 1;
        Some(read_data_object(self.b, &mut self.i, self.rev))
    }
}

pub(crate) fn peek_op(b: &[u8], i: usize) -> AcpiResult<u16> {
    if i >= b.len() {
        return Err(AcpiErr::AmlTruncated);
    }
    if b[i] == 0x5B {
        if i + 1 >= b.len() {
            return Err(AcpiErr::AmlTruncated);
        }
        Ok(0x5B00 | b[i + 1] as u16)
    } else {
        Ok(b[i] as u16)
    }
}

fn is_name_char(c: u8) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit() || c == b'_'
}

/// `acpi_ps_get_next_package_length`: consume the pkglen field at
/// `at`; return (offset-after-field, content-end = at + value).
fn pkg_len_at(b: &[u8], at: usize) -> AcpiResult<(usize, usize)> {
    if at >= b.len() {
        return Err(AcpiErr::AmlTruncated);
    }
    let b0 = b[at];
    let bc = (b0 >> 6) as usize; // 0..=3 additional bytes
    if bc > 3 || at + 1 + bc > b.len() {
        return Err(AcpiErr::AmlPackageLimit);
    }
    let mut v = (b0 & if bc == 0 { 0x3F } else { 0x0F }) as usize;
    for k in 1..=bc {
        v |= (b[at + k] as usize) << (8 * k - 4);
    }
    Ok((at + 1 + bc, at + v))
}

/// Consume pkglen at `*i`; return content end.
pub(crate) fn pkg_end(b: &[u8], i: &mut usize) -> AcpiResult<usize> {
    let (after, end) = pkg_len_at(b, *i)?;
    if end > b.len() || end < after {
        return Err(AcpiErr::AmlPackageLimit);
    }
    *i = after;
    Ok(end)
}

/// Decode an integer data object starting at the op byte.
pub fn decode_int(b: &[u8]) -> Option<u64> {
    match *b.first()? {
        0x00 => Some(0),
        0x01 => Some(1),
        0xFF => Some(u64::MAX),
        0x0A if b.len() >= 2 => Some(b[1] as u64),
        0x0B if b.len() >= 3 => Some(u16::from_le_bytes([b[1], b[2]]) as u64),
        0x0C if b.len() >= 5 => Some(u32::from_le_bytes([b[1], b[2], b[3], b[4]]) as u64),
        0x0E if b.len() >= 9 => {
            let mut a = [0u8; 8];
            a.copy_from_slice(&b[1..9]);
            Some(u64::from_le_bytes(a))
        }
        _ => None,
    }
}

/// Decode a string data object starting at the 0D op byte.
pub fn decode_string(b: &[u8], rev: u8) -> Option<&[u8]> {
    if b.is_empty() || b[0] != 0x0D {
        return None;
    }
    let rest = &b[1..];
    if rev < 2 {
        let mut j = 0;
        while j < rest.len() && rest[j] != 0 {
            j += 1;
        }
        if j >= rest.len() {
            return None;
        }
        Some(&rest[..j])
    } else {
        if rest.len() < 4 {
            return None;
        }
        let ln = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        if ln == 0 || rest.len() < 4 + ln {
            return None;
        }
        Some(&rest[4..4 + ln - 1]) // ln includes the NUL
    }
}

/// Total consumed span of a string data object from its 0D byte.
fn string_total(rev: u8, rest: &[u8]) -> Option<usize> {
    if rev < 2 {
        let mut j = 0;
        while j < rest.len() && rest[j] != 0 {
            j += 1;
        }
        if j >= rest.len() {
            return None;
        }
        Some(1 + j + 1)
    } else {
        if rest.len() < 4 {
            return None;
        }
        let ln = u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize;
        Some(1 + 4 + ln)
    }
}

/// Consume a constant data object (Zero/One/Ones/Byte/Word/DWord/
/// QWord) at `*i`.
pub(crate) fn read_const(b: &[u8], i: &mut usize) -> AcpiResult<u64> {
    let op = peek_op(b, *i)?;
    *i += if op > 0xFF { 2 } else { 1 };
    let (v, w) = match op {
        0x00 => (0u64, 0usize),
        0x01 => (1u64, 0usize),
        0xFF => (u64::MAX, 0usize),
        0x0A => (b[*i] as u64, 1),
        0x0B => (le16(b, *i)? as u64, 2),
        0x0C => (le32(b, *i)? as u64, 4),
        0x0E => (le64(b, *i)?, 8),
        _ => return Err(AcpiErr::AmlBadOpcode(op)),
    };
    *i += w;
    Ok(v)
}

/// Parse `b[*i..]` as a data object (reachable Package-element /
/// Name-value forms); advance `*i`.
fn read_data_object<'a>(b: &'a [u8], i: &mut usize, rev: u8) -> AcpiResult<Elem<'a>> {
    let op = peek_op(b, *i)?;
    *i += if op > 0xFF { 2 } else { 1 };
    match op {
        op::ZERO => Ok(Elem::Int(0)),
        op::ONE => Ok(Elem::Int(1)),
        op::ONES => Ok(Elem::Ones),
        op::BYTE | op::WORD | op::DWORD | op::QWORD => {
            *i -= if op > 0xFF { 2 } else { 1 };
            Ok(Elem::Int(read_const(b, i)?))
        }
        op::STRING => {
            let span = string_total(rev, &b[*i..]).ok_or(AcpiErr::AmlTruncated)?;
            let s = decode_string(&b[*i - 1..], rev).ok_or(AcpiErr::AmlTruncated)?;
            *i += span;
            Ok(Elem::Str(s))
        }
        op::PACKAGE => {
            let end = pkg_end(b, i)?;
            Ok(Elem::Nested(&b[*i..end]))
        }
        op::BUFFER => {
            let end = pkg_end(b, i)?;
            read_const(b, i)?; // BufferSize
            Ok(Elem::Buf(&b[*i..end]))
        }
        _ => {
            if is_name_char((op & 0xFF) as u8) && op <= 0xFF {
                // op byte is already consumed; 3 more NameSeg chars.
                if *i + 3 > b.len() {
                    return Err(AcpiErr::AmlTruncated);
                }
                let seg = [b[*i - 1], b[*i], b[*i + 1], b[*i + 2]];
                *i += 3;
                Ok(Elem::NameSeg(seg))
            } else {
                Err(AcpiErr::AmlBadOpcode(op))
            }
        }
    }
}

/// Parse a NameString at `*i`, advance past it, return its raw bytes.
pub(crate) fn namestring<'a>(b: &'a [u8], i: &mut usize) -> AcpiResult<&'a [u8]> {
    let start = *i;
    while *i < b.len() && (b[*i] == 0x5C || b[*i] == 0x5E) {
        *i += 1;
    }
    if *i >= b.len() {
        return Err(AcpiErr::AmlBadName);
    }
    match b[*i] {
        0x00 => *i += 1,
        0x2E => *i += 1 + 8,
        0x2F => {
            if *i + 1 >= b.len() {
                return Err(AcpiErr::AmlBadName);
            }
            let n = b[*i + 1] as usize;
            *i += 2 + 4 * n;
        }
        _ => *i += 4,
    }
    if *i > b.len() {
        return Err(AcpiErr::AmlBadName);
    }
    Ok(&b[start..*i])
}

/// Split a raw namestring into (segments<=4, rooted, parent-count).
pub(crate) fn name_segments(raw: &[u8]) -> ([[u8; 4]; 4], usize, bool, usize) {
    let mut rooted = false;
    let mut parents = 0usize;
    let mut j = 0usize;
    while j < raw.len() {
        match raw[j] {
            0x5C => {
                rooted = true;
                j += 1;
            }
            0x5E => {
                parents += 1;
                j += 1;
            }
            _ => break,
        }
    }
    let mut segs = [[0u8; 4]; 4];
    let mut n = 0usize;
    match raw.get(j) {
        Some(0x00) | None => {}
        Some(0x2E) => {
            j += 1;
            n = 2;
        }
        Some(0x2F) => {
            j += 1;
            n = *raw.get(j).unwrap_or(&0) as usize;
            j += 1;
        }
        _ => n = 1,
    }
    let mut got = 0;
    for _ in 0..n {
        if j + 4 <= raw.len() && got < 4 {
            segs[got].copy_from_slice(&raw[j..j + 4]);
            got += 1;
        }
        j += 4;
    }
    (segs, got, rooted, parents)
}

/// Join `segs` onto the current scope path; return the new length.
/// Restores nothing on error (caller aborts).
fn join_path(
    path: &mut [u8; PATH_CAPACITY],
    plen: &mut usize,
    segs: &[[u8; 4]; 4],
    nseg: usize,
    rooted: bool,
    parents: usize,
) -> AcpiResult<usize> {
    let mut base = if rooted { 0 } else { *plen };
    if !rooted {
        for _ in 0..parents {
            base = (0..base)
                .rev()
                .find(|&k| path[k] == b'.')
                .ok_or(AcpiErr::AmlBadName)?;
        }
    }
    let mut len = base;
    for s in &segs[..nseg] {
        if len > 0 {
            if len >= PATH_CAPACITY {
                return Err(AcpiErr::AmlBadName);
            }
            path[len] = b'.';
            len += 1;
        }
        if len + 4 > PATH_CAPACITY {
            return Err(AcpiErr::AmlBadName);
        }
        path[len..len + 4].copy_from_slice(s);
        len += 4;
    }
    *plen = len;
    Ok(len)
}

/// Field list — widths per `acpi_ps_get_next_field` (psargs.c); the
/// list is length-bound to the enclosing Field term (no terminator is
/// assumed — QEMU AmlBuilder omits it, ACPICA accepts length-bound).
/// NamedFields become namespace nodes in ACPICA
/// (acpi_ps_create_field_named_field); recorded at the enclosing
/// scope path with the bit-width in `aux`, the bit offset from the
/// region base (accumulated NamedField + ReservedField widths, as
/// ACPICA's BitOffset accumulation) in `aux2`, and the owning Field
/// block's region namestring bytes in `raw`.
fn fieldlist<'a>(
    b: &[u8],
    i: &mut usize,
    end: usize,
    ns: &mut Namespace<'a>,
    path: &[u8; PATH_CAPACITY],
    plen: usize,
    region_name: &'a [u8],
) -> AcpiResult<()> {
    let mut bit_off = 0u64;
    while *i < end {
        match b[*i] {
            0x00 => {
                // ReservedField: contributes to the bit offset.
                *i += 1;
                let at = *i;
                let (after, endw) = pkg_len_at(b, at)?;
                bit_off += (endw - at) as u64;
                *i = after;
            }
            0x01 => *i += 3, // AccessField
            0x03 => *i += 4, // ExtendedAccessField
            0x02 => {
                // Connection: Buffer | NameString
                *i += 1;
                if peek_op(b, *i)? == 0x11 {
                    *i += 1;
                    let end2 = pkg_end(b, i)?;
                    read_const(b, i)?;
                    *i = end2;
                } else {
                    namestring(b, i)?;
                }
            }
            c if is_name_char(c) => {
                // NamedField: NameSeg + PkgLength-encoded bit width.
                let seg = [b[*i], b[*i + 1], b[*i + 2], b[*i + 3]];
                *i += 4;
                let at = *i;
                let (after, endw) = pkg_len_at(b, at)?;
                let width = (endw - at) as u64;
                *i = after;
                let mut fp = [0u8; PATH_CAPACITY];
                let mut n = 0usize;
                if plen > 0 {
                    fp[..plen].copy_from_slice(&path[..plen]);
                    n = plen;
                    fp[n] = b'.';
                    n += 1;
                }
                fp[n..n + 4].copy_from_slice(&seg);
                n += 4;
                ns.push(&fp[..n], Kind::Field, width, bit_off, region_name)?;
                bit_off += width;
            }
            c => return Err(AcpiErr::AmlBadOpcode(c as u16)),
        }
        if *i > end {
            return Err(AcpiErr::AmlPackageLimit);
        }
    }
    Ok(())
}

/// Parse a full table AML body (DSDT: bytes after the 36-byte
/// header), recording the namespace flat-list.
pub fn parse_namespace<'a>(aml: &'a [u8], rev: u8, ns: &mut Namespace<'a>) -> AcpiResult<usize> {
    let mut i = 0usize;
    let mut path = [0u8; PATH_CAPACITY];
    let mut plen = 0usize;
    body(aml, rev, ns, &mut i, aml.len(), &mut path, &mut plen)?;
    Ok(ns.count)
}

fn body<'a>(
    b: &'a [u8],
    rev: u8,
    ns: &mut Namespace<'a>,
    i: &mut usize,
    end: usize,
    path: &mut [u8; PATH_CAPACITY],
    plen: &mut usize,
) -> AcpiResult<()> {
    while *i < end {
        let before = *i;
        term(b, rev, ns, i, path, plen)?;
        if *i <= before {
            return Err(AcpiErr::AmlBadOpcode(peek_op(b, before)?));
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn term<'a>(
    b: &'a [u8],
    rev: u8,
    ns: &mut Namespace<'a>,
    i: &mut usize,
    path: &mut [u8; PATH_CAPACITY],
    plen: &mut usize,
) -> AcpiResult<()> {
    let op = peek_op(b, *i)?;
    *i += if op > 0xFF { 2 } else { 1 };

    // Containers: Scope/Device/Processor/PowerResource/ThermalZone.
    let container = match op {
        op::SCOPE => Some(Kind::Scope),
        op::DEVICE => Some(Kind::Device),
        op::PROCESSOR => Some(Kind::Processor),
        op::POWERRES => Some(Kind::PowerRes),
        op::THERMAL => Some(Kind::Thermal),
        _ => None,
    };
    if let Some(kind) = container {
        let end = pkg_end(b, i)?;
        let raw = namestring(b, i)?;
        let (segs, nseg, rooted, parents) = name_segments(raw);
        let saved = *plen;
        join_path(path, plen, &segs, nseg, rooted, parents)?;
        ns.push(&path[..*plen], kind, 0, 0, &[])?;
        match op {
            op::PROCESSOR => {
                // ProcID Byte, Address Dword, AccessWidth Byte.
                if *i + 6 > end {
                    return Err(AcpiErr::AmlTruncated);
                }
                *i += 6;
            }
            op::POWERRES => {
                // SystemContext Byte, ResourceOffset Word, BitWidth Byte.
                if *i + 4 > end {
                    return Err(AcpiErr::AmlTruncated);
                }
                *i += 4;
            }
            _ => {}
        }
        body(b, rev, ns, i, end, path, plen)?;
        if *i != end {
            return Err(AcpiErr::AmlPackageLimit);
        }
        *plen = saved;
        return Ok(());
    }

    match op {
        op::METHOD => {
            let end = pkg_end(b, i)?;
            let raw = namestring(b, i)?;
            let (segs, nseg, rooted, parents) = name_segments(raw);
            if *i >= end {
                return Err(AcpiErr::AmlTruncated);
            }
            *i += 1; // MethodFlags (arg count; named ArgList unused by this firmware)
            let saved = *plen;
            join_path(path, plen, &segs, nseg, rooted, parents)?;
            ns.push(
                &path[..*plen],
                Kind::Method,
                b[*i - 1] as u64,
                0,
                &b[*i..end],
            )?;
            *plen = saved;
            *i = end; // body retained (raw); evaluation is the consumer's job
            Ok(())
        }
        op::NAME => {
            let raw = namestring(b, i)?;
            let (segs, nseg, rooted, parents) = name_segments(raw);
            // Value data object: capture kind + payload slice.
            let vstart = *i;
            let vop = peek_op(b, *i)?;
            let (kind, val): (Kind, &[u8]) = match vop {
                0x11 => {
                    *i += 1;
                    let end = pkg_end(b, i)?;
                    read_const(b, i)?;
                    let val = &b[*i..end];
                    *i = end;
                    (Kind::Buf, val)
                }
                0x12 => {
                    *i += 1;
                    let end = pkg_end(b, i)?;
                    // PkgView reads from the count byte (after PkgLength).
                    let val = &b[*i..end];
                    *i = end;
                    (Kind::Pkg, val)
                }
                0x0D => {
                    let span = string_total(rev, &b[vstart + 1..]).ok_or(AcpiErr::AmlTruncated)?;
                    let val = &b[vstart..vstart + span];
                    *i = vstart + span;
                    (Kind::Str, val)
                }
                0x00 | 0x01 | 0xFF | 0x0A | 0x0B | 0x0C | 0x0E => {
                    read_const(b, i)?;
                    (Kind::Int, &b[vstart..*i])
                }
                _ => return Err(AcpiErr::AmlBadOpcode(vop)),
            };
            let saved = *plen;
            join_path(path, plen, &segs, nseg, rooted, parents)?;
            ns.push(&path[..*plen], kind, 0, 0, val)?;
            *plen = saved;
            Ok(())
        }
        op::ALIAS => {
            namestring(b, i)?;
            namestring(b, i)?;
            ns.push(&path[..*plen], Kind::Alias, 0, 0, &[])?;
            Ok(())
        }
        op::EXTERNAL => {
            namestring(b, i)?;
            if *i < b.len() {
                *i += 1; // ObjectType
            }
            Ok(())
        }
        op::MUTEX | op::EVENT => {
            namestring(b, i)?;
            if *i >= b.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            *i += 1;
            Ok(())
        }
        op::REGION => {
            let raw = namestring(b, i)?;
            let (segs, nseg, rooted, parents) = name_segments(raw);
            if *i >= b.len() {
                return Err(AcpiErr::AmlTruncated);
            }
            let payload_at = *i;
            *i += 1; // RegionSpace
            let addr = read_const(b, i)?; // AddressRange (const form)
            read_const(b, i)?; // RegionLength (const form; kept in raw)
            let saved = *plen;
            join_path(path, plen, &segs, nseg, rooted, parents)?;
            ns.push(&path[..*plen], Kind::Region, addr, 0, &b[payload_at..*i])?;
            *plen = saved;
            Ok(())
        }
        op::FIELD | op::INDEXFIELD | op::BANKFIELD => {
            let end = pkg_end(b, i)?;
            let raw = namestring(b, i)?;
            let (segs, nseg, rooted, parents) = name_segments(raw);
            match op {
                op::INDEXFIELD => {
                    namestring(b, i)?;
                    if *i >= end {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    *i += 1; // AccessAttrib
                }
                op::BANKFIELD => {
                    namestring(b, i)?; // BankName
                    read_const(b, i)?; // BankValue
                    read_const(b, i)?; // BankSelect
                    if *i >= end {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    *i += 1; // AccessAttrib
                }
                _ => {
                    if *i >= end {
                        return Err(AcpiErr::AmlTruncated);
                    }
                    *i += 1; // FieldFlags
                }
            }
            fieldlist(b, i, end, ns, path, *plen, raw)?;
            *i = end; // length-bound list; baseline skips to pkg end
            let saved = *plen;
            join_path(path, plen, &segs, nseg, rooted, parents)?;
            // ACPICA attaches a Field object to the existing region
            // node (no duplicate entry); only a standalone Field
            // creates its own node.
            if !ns.exists(&path[..*plen]) {
                ns.push(&path[..*plen], Kind::Field, 0, 0, &[])?;
            }
            *plen = saved;
            Ok(())
        }
        _ => Err(AcpiErr::AmlBadOpcode(op)),
    }
}
