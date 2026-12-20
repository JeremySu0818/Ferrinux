//! F.15a: the ACPI table MANAGER early lifecycle — the pinned legs
//! of `drivers/acpi/acpica/tbxface.c` (`acpi_initialize_tables`),
//! `tbutils.c` (`acpi_tb_parse_root_table`,
//! `acpi_tb_get_root_table_entry`), `tbinstal.c`
//! (`acpi_tb_install_standard_table`,
//! `acpi_tb_install_table_with_override`), `tbdata.c`
//! (`acpi_tb_acquire_temp_table`, `acpi_tb_init_table_descriptor`,
//! `acpi_tb_validate_temp_table`, `acpi_tb_validate_table`,
//! `acpi_tb_acquire_table`, `acpi_tb_verify_temp_table`,
//! `acpi_tb_check_duplication`,
//! `acpi_tb_get_next_table_descriptor`), `tbprint.c`
//! (`acpi_tb_print_table_header`, `acpi_tb_fix_string`), `tbfadt.c`
//! (`acpi_tb_parse_fadt`), `tbxfroot.c` (`acpi_find_root_pointer`,
//! `acpi_tb_validate_rsdp`), `utcksum.c` (`acpi_ut_verify_checksum`)
//! and `drivers/acpi/tables.c` (`acpi_locate_initial_tables`,
//! `acpi_reserve_initial_tables`) + `arch/x86/kernel/acpi/boot.c`
//! (`acpi_boot_table_init` — the caller) — MANY-TO-ONE into this
//! module (maps/upstream-map.toml `f15a-acpi-table-lifecycle`,
//! design docs/design/f15-acpi-table-lifecycle.md).
//!
//! Era configuration (pinned by the reference defconfig + golden
//! boot log):
//! * the static root-table array (`initial_tables[ACPI_MAX_TABLES]`,
//!   tables.c:32,37) ⇒ `acpi_initialize_tables(initial_tables,
//!   ACPI_MAX_TABLES, 0)`: `memset` + `max_table_count = 128` +
//!   `flags = ACPI_ROOT_ORIGIN_UNKNOWN`, NO `ACPI_ROOT_ALLOW_RESIZE`
//!   ⇒ `acpi_tb_resize_root_table_list` is out of the era (a full
//!   array makes `acpi_tb_install_table_with_override` — a `void`
//!   function — silently return, and `acpi_tb_install_standard_table`
//!   STILL returns AE_OK with the caller's `table_index`
//!   unmodified; mirrored faithfully below, including the RSDT
//!   loop's stale-`table_index` signature compare).
//! * `acpi_gbl_enable_table_validation`: the golden L37 line pins
//!   `acpi_verify_table_checksum == 0` ⇒ FALSE early ⇒ per-table
//!   CHECKSUMS and the DUPLICATION walk are skipped (tbdata.c
//!   verify_temp), and `ACPI_TABLE_IS_VERIFIED` is never set —
//!   faithful, not an omission. The root-table (RSDT/XSDT) checksum
//!   IS verified unconditionally (tbutils.c:303). The ENABLED
//!   branch (`acpi_verify_table_checksum=1` — a fixture-absent
//!   cmdline, design D-15-7) is still implemented at the data level
//!   (full-length map, `acpi_ut_verify_checksum`,
//!   `acpi_tb_check_duplication` + `acpi_tb_compare_tables`,
//!   VERIFIED flag, `AE_CTRL_TERMINATE` dup-hit ⇒ `*table_index`
//!   reused, no install) but its C `ACPI_EXCEPTION` console
//!   rendering is NOT (the ACPICA error-print pipeline is its own
//!   unit; the payload fail-louds on those statuses instead).
//! * `acpi_gbl_do_not_use_xsdt` = FALSE (zero-initialized global);
//!   `acpi_gbl_disable_ssdt_table_install` = FALSE early (set only
//!   by the `acpi_no_static_ssdt` cmdline — osl.c:1668 `__init`
//!   handler — absent on this family, design D-15-7); the
//!   `acpi_tb_override_table` host hook installs nothing without
//!   `CONFIG_ACPI_CUSTOM_DSDT` (design D-15-6);
//!   `acpi_tb_notify_table`'s handler is NULL until the
//!   `acpi_bus_init` era ⇒ no-op; the `acpi_gbl_CDAT` print branch
//!   is NULL-initialized (tbprint.c:129) and only set by later
//!   CEDT parsing ⇒ an invalid-nameseg signature falls through to
//!   the STANDARD branch and prints `????` sanitized, exactly like
//!   C with `acpi_gbl_CDAT == NULL`.
//!
//! `pointer`/`owner_id` (actbl.h:335-341) are represented by the
//! early-map model (design f15 D-15-5): bytes are read on demand
//! through [`TableSource`] (payload: the persistent identity map —
//! C's `acpi_os_map_memory` early stage on a flat map), so the
//! descriptor keeps address/length/signature/flags/validation_count
//! exactly; `owner_id` is pinned 0 for `ORIGIN_PHYSICAL` tables.
//!
//! Failure posture: every C error leg is preserved and surfaced
//! (`AE_NOT_FOUND` root pointer, `AE_NO_MEMORY` map/acquire/
//! array-full-`AE_SUPPORT`→silent, `AE_INVALID_TABLE_LENGTH`
//! root length, `AE_BAD_CHECKSUM` root checksum). Console error
//! rendering (`ACPI_ERROR`/`ACPI_EXCEPTION`) is NOT emitted here —
//! pinned out of the fixture era (design D-15-7), the payload's
//! panic sentinels are the honest observable behavior for those
//! legs on this family.

use crate::AStatus;

/// `ACPI_MAX_TABLES` (drivers/acpi/tables.c:32).
pub const ACPI_MAX_TABLES: usize = 128;
/// `ACPI_INVALID_TABLE_INDEX` (aclocal.h:199); the index globals
/// are `ACPI_INIT_GLOBAL(u32, ..., ACPI_INVALID_TABLE_INDEX)`
/// (acglobal.h:28-31) and `DEFINE_ACPI_GLOBALS` is defined in
/// utglobal.c ⇒ STATICALLY initialized to this value before the
/// early era (NOT zero, NOT 128 — corrected during F.15a forensics).
pub const INVALID_TABLE_INDEX: u32 = u32::MAX;
/// `ACPI_ROOT_ORIGIN_UNKNOWN` (aclocal.h:186; the tbxface.c:94
/// init value with `allow_resize = 0`).
pub const ROOT_ORIGIN_UNKNOWN: u8 = 0;
/// `ACPI_TABLE_ORIGIN_INTERNAL_PHYSICAL` (actbl.h:362) — the flags
/// value every early-installed descriptor carries (acquire_table
/// outputs `table_desc->flags` unchanged, tbdata.c:165).
pub const ORIGIN_PHYSICAL: u8 = 1;
/// `ACPI_TABLE_IS_VERIFIED` (actbl.h:364). Set ONLY when
/// validation is enabled (tbdata.c:564) — never in the pinned era.
pub const TABLE_IS_VERIFIED: u8 = 4;
/// `sizeof(struct acpi_table_header)` (actbl.h:86-98): signature
/// [4], length u32, revision u8, checksum u8, oem_id [6],
/// oem_table_id [8], oem_revision u32, asl_compiler_id [4],
/// asl_compiler_revision u32.
pub const ACPI_HDR_LEN: usize = 36;
/// Capacity for the root-table body read (design f15 §3: the
/// fixture RSDT is 0x38; exceeding the capacity models the C map
/// failure as AE_NO_MEMORY, never a silent truncation).
pub const ROOT_TABLE_CAP: usize = 4096;
/// Capacity for the FADT window handed to the hook:
/// `acpi_tb_parse_fadt` maps the full FADT but
/// `acpi_tb_create_local_fadt` only consumes
/// `min(length, sizeof(struct acpi_table_fadt))` (= 0x110-class,
/// < this); the fixture FACP is 244. A larger FACP body is
/// honestly truncated at the window and the hook's own parse
/// fails loud — never silently accepted.
pub const FADT_CAP: usize = 512;

/// `struct acpi_table_desc` (actbl.h:335-341) minus `pointer`
/// (D-15-5 above) and `owner_id` (pinned 0 for the physical
/// origin; tbxface.c memset ⇒ all-zero default;
/// `signature.ascii == [0,0,0,0]` ⇔ C's `signature.integer == 0`
/// "slot free" test used by the reserve loop's `!start || !size`
/// break — the break is on address/length, mirrored directly).
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub struct TableDesc {
    pub address: u64,
    pub length: u32,
    pub signature: [u8; 4],
    pub flags: u8,
    pub validation_count: u16,
}

impl TableDesc {
    /// Const all-zero (tbxface.c memset semantics) for `static
    /// mut` placement in the payload.
    pub const fn new() -> Self {
        Self {
            address: 0,
            length: 0,
            signature: [0; 4],
            flags: 0,
            validation_count: 0,
        }
    }
}

/// `struct acpi_table_list` (actbl.h; the static-array half).
#[derive(Clone, Copy)]
pub struct RootTableList {
    pub tables: [TableDesc; ACPI_MAX_TABLES],
    pub current_table_count: u32,
    pub max_table_count: u32,
    pub flags: u8,
}

impl Default for RootTableList {
    fn default() -> Self {
        Self {
            tables: [TableDesc::default(); ACPI_MAX_TABLES],
            current_table_count: 0,
            max_table_count: 0,
            flags: ROOT_ORIGIN_UNKNOWN,
        }
    }
}

impl RootTableList {
    /// Const empty (pre-`acpi_initialize_tables` state; `initialize_
    /// tables` performs the C memset + field setup regardless) for
    /// `static mut` placement in the payload.
    pub const fn new() -> Self {
        Self {
            tables: [TableDesc::new(); ACPI_MAX_TABLES],
            current_table_count: 0,
            max_table_count: 0,
            flags: ROOT_ORIGIN_UNKNOWN,
        }
    }
}

/// The table-index globals (`acpi_gbl_fadt_index` /
/// `acpi_gbl_dsdt_index` / `acpi_gbl_facs_index` /
/// `acpi_gbl_xfacs_index`, acglobal.h:28-31) plus the
/// `acpi_ut_set_integer_width` leg (tbinstal.c:69-71): C stores
/// the DSDT header revision (the payload derives
/// `acpi_gbl_integer_bit_width` = 32 if revision < 2 else 64,
/// utnumeric.c:70-90).
#[derive(Clone, Copy)]
pub struct TbGlobals {
    pub fadt_index: u32,
    pub dsdt_index: u32,
    pub facs_index: u32,
    pub xfacs_index: u32,
    /// `Some(revision)` once the DSDT install leg ran the width
    /// leg (the `i == acpi_gbl_dsdt_index` compare inside
    /// `acpi_tb_install_table_with_override` — see
    /// `install_standard_table`).
    pub dsdt_revision: Option<u8>,
}

impl Default for TbGlobals {
    fn default() -> Self {
        Self {
            fadt_index: INVALID_TABLE_INDEX,
            dsdt_index: INVALID_TABLE_INDEX,
            facs_index: INVALID_TABLE_INDEX,
            xfacs_index: INVALID_TABLE_INDEX,
            dsdt_revision: None,
        }
    }
}

impl TbGlobals {
    /// Const ACPI_INVALID_TABLE_INDEX init (acglobal.h
    /// ACPI_INIT_GLOBAL static init, module header) for `static
    /// mut` placement in the payload.
    pub const fn new() -> Self {
        Self {
            fadt_index: INVALID_TABLE_INDEX,
            dsdt_index: INVALID_TABLE_INDEX,
            facs_index: INVALID_TABLE_INDEX,
            xfacs_index: INVALID_TABLE_INDEX,
            dsdt_revision: None,
        }
    }
}

/// The physical read seam (`acpi_os_map_memory` early stage + the
/// direct derefs): the payload identity-maps and range-checks;
/// `false` models the map failure (every `AE_NO_MEMORY` leg).
pub trait TableSource {
    fn read_phys(&mut self, addr: u64, out: &mut [u8]) -> bool;
}

/// The console seam (`acpi_os_printf` ⇒ `printk`: the kernel's
/// osl.c:556-566 prints the vsnprintf'd buffer with KERN_CONT;
/// `ACPI_INFO`/`pr_info` carry the `"ACPI: "` PREFIX). One call =
/// one complete line, no trailing newline (printk line semantics).
pub trait LogSink {
    fn line(&mut self, text: &[u8]);
}

/// The addresses the FADT hook resolves — the converted
/// `acpi_gbl_FADT.Xdsdt` / `.facs` / `.Xfacs` (tbfadt.c:314-330
/// install legs). The payload supplies the hook backed by the
/// EXISTING `acpi-parse::fadt` model (=
/// `acpi_tb_create_local_fadt` + `acpi_tb_convert_fadt` +
/// `acpi_tb_select_address`, pinned at F.13); `None` = the hook
/// could not parse the window (out-of-model — the payload
/// fail-louds, nothing is installed).
#[derive(Clone, Copy, Default)]
pub struct FadtAddrs {
    pub dsdt: u64,
    pub facs: u64,
    pub xfacs: u64,
}

// The FADT hook contract (see [`FadtAddrs`]): an `FnMut` generic
// over the table-source type — the seams are deliberately generic
// (`?Sized` bound so `&mut dyn Trait` still passes) so the no_std
// payload monomorphizes them; a `dyn` call site in the payload
// binary requires unwinding, which `x86_64-unknown-none` core (panic
// = abort) cannot provide.

/* ---- header rendering (tbprint.c:66-151) ----------------------------- */

/// `acpi_tb_fix_string` (tbprint.c:40-55): every non-`isprint`
/// byte (kernel isprint = 0x20..=0x7e, incl. NUL and 0x7F+)
/// becomes `b'?'`.
fn fix_printable(b: u8) -> u8 {
    if (0x20..=0x7e).contains(&b) {
        b
    } else {
        b'?'
    }
}

/// Minimal printf mirror for the pinned formats. All ACPICA hex is
/// `%X` (uppercase); the tables.c "Reserving" line uses printk
/// `%llx` (lowercase) — hence the case flag.
struct Fmt<'a> {
    buf: &'a mut [u8],
    n: usize,
}

impl<'a> Fmt<'a> {
    fn byte(&mut self, b: u8) {
        if self.n < self.buf.len() {
            self.buf[self.n] = b;
        }
        self.n += 1;
    }
    fn bytes(&mut self, s: &[u8]) {
        for &b in s {
            self.byte(b);
        }
    }
    /// `%N.NX` zero-padded hex, upper or lower.
    fn hex(&mut self, v: u64, n: usize, upper: bool) {
        const HU: &[u8; 16] = b"0123456789ABCDEF";
        const HL: &[u8; 16] = b"0123456789abcdef";
        let d = if upper { HU } else { HL };
        for i in 0..n {
            let sh = 4 * (n - 1 - i);
            self.byte(d[((v >> sh) & 0xf) as usize]);
        }
    }
    /// `%llx` (printk): lowercase, MINIMUM digit count (no zero
    /// padding, no uppercase); 0 renders "0".
    fn hex_min(&mut self, v: u64) {
        const HL: &[u8; 16] = b"0123456789abcdef";
        if v == 0 {
            self.byte(b'0');
            return;
        }
        let mut started = false;
        for i in (0..16).rev() {
            let nib = ((v >> (4 * i)) & 0xf) as usize;
            if nib != 0 || started {
                self.byte(HL[nib]);
                started = true;
            }
        }
    }
    /// `%.2d`: minimum width 2, zero-padded (table revisions;
    /// larger values render naturally like C).
    fn dec2(&mut self, v: u32) {
        if v >= 100 {
            let (s, n) = itoa(v);
            self.bytes(&s[..n]);
            return;
        }
        self.byte(b'0' + (v / 10) as u8);
        self.byte(b'0' + (v % 10) as u8);
    }
    /// `%-N.Ns` over a SANITIZED (fix_string'd) or exact-match
    /// field: exactly N bytes, each `fix_printable`d (post-sanitize
    /// the field can no longer contain NUL, so C's string-width vs
    /// field-width distinction collapses).
    fn field(&mut self, s: &[u8], n: usize) {
        for i in 0..n {
            self.byte(fix_printable(*s.get(i).unwrap_or(&b' ')));
        }
    }
    /// `%4s` (right-justified width N) over a RAW (unsanitized)
    /// 4-char union field: bytes up to the first NUL (C string
    /// semantics), space-padded on the LEFT to N.
    fn raw_field(&mut self, s: &[u8], n: usize) {
        let mut content = 0;
        for &b in s.iter().take(n) {
            if b == 0 {
                break;
            }
            content += 1;
        }
        for _ in content..n {
            self.byte(b' ');
        }
        for &b in s.iter().take(content) {
            self.byte(b);
        }
    }
}

fn itoa(v: u32) -> ([u8; 10], usize) {
    let mut b = [0u8; 10];
    if v == 0 {
        b[0] = b'0';
        return (b, 1);
    }
    let mut n = 0;
    let mut v = v;
    while v > 0 {
        b[n] = b'0' + (v % 10) as u8;
        v /= 10;
        n += 1;
    }
    b[..n].reverse();
    (b, n)
}

fn le16(h: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([h[o], h[o + 1]])
}

fn le32(h: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(h[o..o + 4].try_into().unwrap_or([0; 4]))
}

fn le64(h: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(h[o..o + 8].try_into().unwrap_or([0; 8]))
}

/// `acpi_tb_print_table_header` (tbprint.c:93-151): the FACS /
/// RSDP / STANDARD branches in C order (the CDAT branch is pinned
/// NULL — module header). `hdr` >= 36 bytes (the mapped header or
/// the 36-byte RSDP). C renders via `acpi_info` =
/// KERN_INFO `"ACPI: "` prefix + body + newline
/// (aclinux.h:165-168, utxferror.c acpi_info) through
/// `acpi_os_vprintf`'s untruncated 512-byte buffer — the sink
/// receives one complete line, prefix included, no newline.
fn print_table_header<L: LogSink + ?Sized>(sink: &mut L, address: u64, hdr: &[u8]) {
    let mut buf = [0u8; 128];
    let mut f = Fmt {
        buf: &mut buf,
        n: 0,
    };
    f.bytes(b"ACPI: ");
    if hdr[..4] == *b"FACS" {
        // FACS only has signature and length fields:
        // `"%-4.4s 0x%8.8X%8.8X %06X"`.
        f.field(&hdr[..4], 4);
        f.byte(b' ');
        f.bytes(b"0x");
        f.hex(address >> 32, 8, true);
        f.hex(address & 0xffff_ffff, 8, true);
        f.byte(b' ');
        f.hex(u64::from(le32(hdr, 4)), 6, true);
    } else if hdr[..8] == *b"RSD PTR " {
        // RSDP has no common fields:
        // `"RSDP 0x%8.8X%8.8X %06X (v%.2d %-6.6s)"`; length field
        // = `revision > 0 ? rsdp->length(offset 20) : 20`.
        f.bytes(b"RSDP 0x");
        f.hex(address >> 32, 8, true);
        f.hex(address & 0xffff_ffff, 8, true);
        f.byte(b' ');
        let revision = hdr[15] as u32;
        let len = if revision > 0 {
            u64::from(le32(hdr, 20))
        } else {
            20
        };
        f.hex(len, 6, true);
        f.bytes(b" (v");
        f.dec2(revision);
        f.byte(b' ');
        f.field(&hdr[9..15], 6); // oem_id (fix_string'd)
        f.byte(b')');
    } else {
        // Standard ACPI table with full common header
        // (`acpi_tb_cleanup_table_header` sanitization mirrored by
        // `field()`): `"%-4.4s 0x%8.8X%8.8X %06X (v%.2d %-6.6s
        // %-8.8s %08X %-4.4s %08X)"`.
        f.field(&hdr[..4], 4);
        f.byte(b' ');
        f.bytes(b"0x");
        f.hex(address >> 32, 8, true);
        f.hex(address & 0xffff_ffff, 8, true);
        f.byte(b' ');
        f.hex(u64::from(le32(hdr, 4)), 6, true);
        f.bytes(b" (v");
        f.dec2(hdr[8] as u32);
        f.byte(b' ');
        f.field(&hdr[10..16], 6); // oem_id
        f.byte(b' ');
        f.field(&hdr[16..24], 8); // oem_table_id
        f.byte(b' ');
        f.hex(u64::from(le32(hdr, 24)), 8, true); // oem_revision
        f.byte(b' ');
        f.field(&hdr[28..32], 4); // asl_compiler_id
        f.byte(b' ');
        f.hex(u64::from(le32(hdr, 32)), 8, true); // asl_compiler_rev
        f.byte(b')');
    }
    let n = f.n;
    if n > buf.len() {
        // Unreachable for the pinned formats (max ~80); C's
        // renderer is `static char buffer[512]` + vsprintf
        // (osl.c:158-163, no truncation). A model overflow must
        // never silently drop the line.
        debug_assert!(false, "tbtables: rendered line overflow");
        sink.line(&buf[..]);
    } else {
        sink.line(&buf[..n]);
    }
}

/* ---- checksum (utcksum.c:40-70) --------------------------------------- */

/// `acpi_ut_checksum`/`acpi_ut_verify_checksum`: 8-bit sum over
/// the mapped table must be 0 (`AE_BAD_CHECKSUM` on failure).
pub fn ut_verify_checksum(data: &[u8]) -> Result<(), AStatus> {
    let mut sum = 0u8;
    for &b in data {
        sum = sum.wrapping_add(b);
    }
    if sum == 0 {
        Ok(())
    } else {
        Err(AStatus::BadChecksum)
    }
}

/* ---- descriptor array (tbdata.c:606-640) ------------------------------ */

/// `acpi_tb_get_next_table_descriptor` (tbdata.c, static path):
/// with `current_table_count >= max_table_count` C calls
/// `acpi_tb_resize_root_table_list`, which returns AE_SUPPORT
/// without `ACPI_ROOT_ALLOW_RESIZE`; the ONLY caller
/// (`acpi_tb_install_table_with_override`, `void`) SILENTLY
/// returns — modeled as `None` (the install "succeeds" with
/// AE_OK and no write to `*table_index` — the C quirk, mirrored
/// at the call sites below).
fn get_next_table_descriptor(list: &mut RootTableList) -> Option<usize> {
    if list.current_table_count < list.max_table_count {
        let i = list.current_table_count;
        list.current_table_count += 1;
        return Some(i as usize);
    }
    None
}

/* ---- install (tbinstal.c:40-181) -------------------------------------- */

/// C's `u32 *table_index` out-param targets: the RSDT loop's
/// loop-local (`Scratch`, tbutils.c:324 `&table_index`) or the
/// globals (tbfadt.c:314-330 `&acpi_gbl_dsdt_index` /
/// `&acpi_gbl_facs_index` / `&acpi_gbl_xfacs_index`). Written ONLY
/// when the override leg completes (never on map-failure errors,
/// never on the array-full silent path).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum IndexTarget {
    Scratch,
    Dsdt,
    Facs,
    Xfacs,
}

fn write_table_index(globals: &mut TbGlobals, target: IndexTarget, loop_index: &mut u32, i: u32) {
    match target {
        IndexTarget::Scratch => *loop_index = i,
        IndexTarget::Dsdt => globals.dsdt_index = i,
        IndexTarget::Facs => globals.facs_index = i,
        IndexTarget::Xfacs => globals.xfacs_index = i,
    }
}

/// `acpi_tb_install_standard_table` + `acpi_tb_verify_temp_table`
/// (+ the full `acpi_tb_check_duplication` walk when validation
/// is enabled) + `acpi_tb_install_table_with_override`. `address`
/// is the table's physical address. `acpi_gbl_disable_ssdt_table_install`
/// is the pinned FALSE (module header); the `override=TRUE` host
/// hook installs nothing (D-15-6); `signature` param is NULL at
/// all early callers ⇒ the AE_BAD_SIGNATURE leg is out of the era.
// The 8-arg shape mirrors the C call graph's ambient state
// (root list + globals + validation flag + OSL seams + address +
// out-param target) with one explicit parameter per C global.
#[allow(clippy::too_many_arguments)]
fn install_standard_table<S: TableSource + ?Sized, L: LogSink + ?Sized>(
    list: &mut RootTableList,
    globals: &mut TbGlobals,
    validation_enabled: bool,
    src: &mut S,
    sink: &mut L,
    address: u64,
    target: IndexTarget,
    loop_index: &mut u32,
) -> Result<(), AStatus> {
    // --- acpi_tb_acquire_temp_table (PHYSICAL origin): map the
    // 36-byte header to read length/signature (failure ⇒
    // AE_NO_MEMORY + C's "Could not acquire table length" error
    // print — rendering out of era, D-15-7).
    let mut hdr = [0u8; ACPI_HDR_LEN];
    if !src.read_phys(address, &mut hdr) {
        return Err(AStatus::NoMemory);
    }
    let real_length = le32(&hdr, 4);
    let signature = [hdr[0], hdr[1], hdr[2], hdr[3]];

    // --- acpi_tb_validate_temp_table: !pointer && !validation ⇒
    // the acquire maps only the 36-byte header (the read above);
    // validation ON ⇒ the acquire maps the FULL table.
    let mut verified = false;
    if validation_enabled {
        // acpi_tb_verify_temp_table: checksum over the full table.
        let len_us = usize::try_from(real_length).unwrap_or(usize::MAX);
        let mut sum = 0u8;
        let mut off = 0usize;
        let mut chunk = [0u8; 256];
        while off < len_us {
            let n = core::cmp::min(chunk.len(), len_us - off);
            if !src.read_phys(address + off as u64, &mut chunk[..n]) {
                // full-table map failure (acquire_table AE_NO_MEMORY).
                return Err(AStatus::NoMemory);
            }
            for &b in &chunk[..n] {
                sum = sum.wrapping_add(b);
            }
            off += n;
        }
        if sum != 0 {
            // AE_BAD_CHECKSUM + "Attempted table install failed"
            // (rendering out of era, D-15-7).
            return Err(AStatus::BadChecksum);
        }
        // acpi_tb_check_duplication over VERIFIED descriptors
        // (tbdata.c:420-475). C's acpi_tb_compare_tables: lengths
        // equal AND full-body memcmp equal. A hit can only be
        // AE_CTRL_TERMINATE (dup ⇒ *table_index = existing,
        // install_standard_table returns AE_OK WITHOUT installing)
        // — the LOADED-flag AE_ALREADY_EXISTS leg is unreachable
        // early (ACPI_TABLE_IS_LOADED is set only by the
        // namespace-load era).
        'dup: for i in 0..list.current_table_count as usize {
            let td = &list.tables[i];
            if td.flags & TABLE_IS_VERIFIED == 0 {
                continue;
            }
            if td.signature != signature || td.length != real_length {
                continue;
            }
            let mut off = 0u64;
            let mut chunk_a = [0u8; 256];
            let mut chunk_b = [0u8; 256];
            while (off as usize) < len_us {
                let n = core::cmp::min(256, len_us - off as usize);
                if !src.read_phys(address + off, &mut chunk_a[..n])
                    || !src.read_phys(td.address + off, &mut chunk_b[..n])
                {
                    // C: compare_tables map failure ⇒ not
                    // identical ⇒ continue scanning.
                    continue 'dup;
                }
                if chunk_a[..n] != chunk_b[..n] {
                    continue 'dup;
                }
                off += n as u64;
            }
            // identical VERIFIED table: AE_CTRL_TERMINATE leg.
            write_table_index(globals, target, loop_index, i as u32);
            return Ok(());
        }
        verified = true;
    }

    // --- acpi_tb_install_table_with_override (tbinstal.c:40-72):
    let i = match get_next_table_descriptor(list) {
        Some(i) => i,
        None => return Ok(()), // full static array: C silently
                               // returns from the VOID override leg; install_standard_table
                               // returns AE_OK, *table_index UNWRITTEN (stale) — the RSDT
                               // loop then compares tables[stale].signature (C UB-adjacent
                               // behavior mirrored at the caller).
    };
    // acpi_tb_override_table: no-op (D-15-6).
    // acpi_tb_init_table_descriptor(&tables[i], address, flags,
    // pointer): memset 0, length READ FROM THE MAPPED HEADER (the
    // real full length), physical origin ⇒ stored pointer NULL
    // (represented by D-15-5), flags = ORIGIN_PHYSICAL (+VERIFIED
    // when validation passed).
    list.tables[i] = TableDesc {
        address,
        length: real_length,
        signature,
        flags: ORIGIN_PHYSICAL | if verified { TABLE_IS_VERIFIED } else { 0 },
        validation_count: 0,
    };
    // acpi_tb_print_table_header (the mapped header bytes).
    print_table_header(sink, address, &hdr);
    // "This synchronizes acpi_gbl_dsdt_index": *table_index = i —
    // for the FADT-hook legs the target IS the global
    // (tbfadt.c:314-330 `&acpi_gbl_dsdt_index` etc.), so the
    // global is written BEFORE the width compare, exactly like C.
    write_table_index(globals, target, loop_index, i as u32);
    // "Set the global integer width (based upon revision of the
    // DSDT)": `if (i == acpi_gbl_dsdt_index)
    // acpi_ut_set_integer_width(pointer->revision)`.
    if i as u32 == globals.dsdt_index {
        globals.dsdt_revision = Some(hdr[8]);
    }
    // acpi_tb_notify_table(ACPI_TABLE_EVENT_INSTALL): handler NULL
    // early ⇒ no-op.
    Ok(())
}

/* ---- the RSDP legacy fallback (tbxfroot.c) ---------------------------- */

/// `acpi_tb_validate_rsdp` (tbxfroot.c:44-80): signature
/// `ACPI_VALIDATE_RSDP_SIG` (plain `"RSD PTR "` on this baseline,
/// actypes.h:530), 20-byte checksum == 0, and `revision > 0` ⇒
/// 36-byte extended checksum == 0. (Kernel variant: the tbxfroot
/// `acpi_tb_simple_validate_rsdp`/`acpi_tb_validate_rsdp` pair —
/// this mirrors the `revision > 0` variant; the decompressor's
/// compressed/acpi.c uses `revision >= 2` — both pinned where
/// they run, design f15 D-15-4.)
pub fn validate_rsdp(c: &[u8; 36]) -> bool {
    if c[..8] != *b"RSD PTR " {
        return false;
    }
    if c[..20].iter().fold(0u8, |a, b| a.wrapping_add(*b)) != 0 {
        return false;
    }
    if c[15] > 0 {
        return c.iter().fold(0u8, |a, b| a.wrapping_add(*b)) == 0;
    }
    true
}

fn scan_window<S: TableSource + ?Sized>(src: &mut S, base: u64, size: u64) -> Option<u64> {
    let mut a = base;
    while a < base + size {
        let mut c = [0u8; 36];
        if src.read_phys(a, &mut c) && validate_rsdp(&c) {
            return Some(a);
        }
        a += 16;
    }
    None
}

/// `acpi_find_root_pointer` (tbxfroot.c:141-195,
/// CONFIG_ACPI_LEGACY_TABLES_LOOKUP=y): EBDA paragraph first
/// (pointer u16 @0x40E, used when `(u64)<<4 > ACPI_EBDA_PTR_LOW`
/// (0x400), window = 1024 bytes), then the 0xE0000..0xFFFFF BIOS
/// window, 16-byte steps. The kernel-side fallback — the stub
/// fills boot_params.acpi_rsdp_addr so the live path never takes
/// it (design f15 D-15-4); mirrored + host-cell verified.
pub fn find_root_pointer<S: TableSource + ?Sized>(src: &mut S) -> Option<u64> {
    let mut lo = [0u8; 2];
    if !src.read_phys(0x40e, &mut lo) {
        return None; // C: the EBDA u16 read is via a direct deref
                     // on the identity map — a seam failure means low memory is
                     // unreadable; C would fault. Model as no RSDP (the payload
                     // seam never fails for < 1 MiB reads — pinned).
    }
    let ebda = u64::from(le16(&lo, 0)) << 4;
    if ebda > 0x400 {
        if let Some(a) = scan_window(src, ebda, 1024) {
            return Some(a);
        }
    }
    scan_window(src, 0x000e_0000, 0x0002_0000)
}

/* ---- the root-table parse (tbutils.c:216-340) ------------------------- */

/// `acpi_tb_get_root_table_entry` (tbutils.c:344-362).
fn root_table_entry(entry: &[u8], is_xsdt: bool) -> u64 {
    if is_xsdt {
        le64(entry, 0)
    } else {
        u64::from(le32(entry, 0))
    }
}

/// `acpi_tb_parse_fadt` (tbfadt.c:276-332). The
/// `acpi_tb_get_table` map = the hook's `read_phys` window: map
/// failure ⇒ C returns from the VOID function (install legs
/// SKIPPED, no error surfaced) — mirrored. The FADT checksum is
/// computed and IGNORED (tbfadt.c:303-307 comment
/// "Ignore checksum error as we want to try to get the DSDT and
/// FACS") — mirrored (computed, discarded).
/// `acpi_tb_create_local_fadt` + `acpi_tb_convert_fadt` +
/// `acpi_tb_select_address` run in the payload's `acpi-parse`
/// model (the hook, pinned at F.13). The three install legs run
/// here in exact C order: Xdsdt UNCONDITIONALLY (no non-zero
/// guard in C), legacy facs if non-zero, Xfacs if non-zero.
fn parse_fadt<
    S: TableSource + ?Sized,
    L: LogSink + ?Sized,
    H: FnMut(&mut S, &[u8], u32) -> Option<FadtAddrs> + ?Sized,
>(
    list: &mut RootTableList,
    globals: &mut TbGlobals,
    validation_enabled: bool,
    src: &mut S,
    sink: &mut L,
    fadt_hook: &mut H,
) {
    let fi = match usize::try_from(globals.fadt_index) {
        Ok(i) if i < ACPI_MAX_TABLES => i,
        _ => return, // INVALID index: C's tables[0xFFFFFFFF] is UB;
                     // unreachable — the RSDT loop always sets the index first.
    };
    let desc = list.tables[fi];
    // acpi_tb_get_table: map desc.length bytes. The hook consumes
    // min(length, FADT_CAP) — `acpi_tb_create_local_fadt` copies
    // only min(length, sizeof(struct acpi_table_fadt)) (module
    // header). Map failure ⇒ silent return (C).
    let win = core::cmp::min(desc.length as usize, FADT_CAP);
    let mut buf = [0u8; FADT_CAP];
    if win == 0 || !src.read_phys(desc.address, &mut buf[..win]) {
        return;
    }
    // Checksum computed and ignored (over the FULL length when
    // readable within capacity; larger FADPs: C computes over the
    // whole mapped table — value discarded either way, so a
    // capacity-truncated read cannot change any observable).
    if (desc.length as usize) <= FADT_CAP {
        let _ = ut_verify_checksum(&buf[..desc.length as usize]);
    }
    let addrs = match fadt_hook(src, &buf[..win], desc.length) {
        Some(a) => a,
        None => return, // out-of-model FADT: the payload
                        // fail-louds INSIDE its hook; the crate surfaces nothing
                        // extra (the payload never reaches here on failure).
    };
    // tbfadt.c:314-321: install(Xdsdt) — UNCONDITIONAL (C has no
    // guard; a zero address would install the contents of physical
    // 0 — mirrored; the fixture FADT's Xdsdt is non-zero).
    let _ = install_standard_table(
        list,
        globals,
        validation_enabled,
        src,
        sink,
        addrs.dsdt,
        IndexTarget::Dsdt,
        &mut 0u32, // target is the global; scratch unused
    );
    // tbfadt.c:323-326: if (acpi_gbl_FADT.facs) install(facs).
    if addrs.facs != 0 {
        let _ = install_standard_table(
            list,
            globals,
            validation_enabled,
            src,
            sink,
            addrs.facs,
            IndexTarget::Facs,
            &mut 0u32, // target is the global; scratch unused
        );
    }
    // tbfadt.c:327-330: if (acpi_gbl_FADT.Xfacs) install(Xfacs).
    if addrs.xfacs != 0 {
        let _ = install_standard_table(
            list,
            globals,
            validation_enabled,
            src,
            sink,
            addrs.xfacs,
            IndexTarget::Xfacs,
            &mut 0u32, // target is the global; scratch unused
        );
    }
}

/// `acpi_tb_parse_root_table` (tbutils.c:216-340).
fn parse_root_table<
    S: TableSource + ?Sized,
    L: LogSink + ?Sized,
    H: FnMut(&mut S, &[u8], u32) -> Option<FadtAddrs> + ?Sized,
>(
    list: &mut RootTableList,
    globals: &mut TbGlobals,
    validation_enabled: bool,
    src: &mut S,
    sink: &mut L,
    rsdp_address: u64,
    fadt_hook: &mut H,
) -> Result<(), AStatus> {
    // Map the entire RSDP (36 bytes) + print. The RSDP checksum is
    // NOT re-verified on this path (acpi_os_get_root_pointer
    // consumed a provider that validated it — the stub scan;
    // tbxfroot validated it for the fallback; the EFI leg has its
    // own check — D-15-3 absent) — faithful: tbutils.c maps and
    // prints without any validate call.
    let mut rsdp = [0u8; 36];
    if !src.read_phys(rsdp_address, &mut rsdp) {
        return Err(AStatus::NoMemory);
    }
    print_table_header(sink, rsdp_address, &rsdp);

    // Use XSDT if (revision > 1 && xsdt != 0 &&
    // !acpi_gbl_do_not_use_xsdt) else RSDT (tbutils.c:246-257).
    let revision = rsdp[15];
    let xsdt = le64(&rsdp, 24);
    let (address, entry_size) = if revision > 1 && xsdt != 0 {
        (xsdt, 8usize)
    } else {
        (u64::from(le32(&rsdp, 16)), 4usize)
    };

    // Map the root-table header, print, validate length, map all.
    let mut rhdr = [0u8; ACPI_HDR_LEN];
    if !src.read_phys(address, &mut rhdr) {
        return Err(AStatus::NoMemory);
    }
    print_table_header(sink, address, &rhdr);
    let length = match usize::try_from(le32(&rhdr, 4)) {
        Ok(l) => l,
        Err(_) => usize::MAX,
    };
    if length < ACPI_HDR_LEN + entry_size {
        // "Invalid table length 0x%X in RSDT/XSDT" BIOS error —
        // rendering out of era (D-15-7); the status is the
        // faithful observable (payload fail-loud sentinel).
        return Err(AStatus::InvalidTableLength);
    }
    if length > ROOT_TABLE_CAP {
        return Err(AStatus::NoMemory); // map-capacity model (D-15-5)
    }
    let mut root = [0u8; ROOT_TABLE_CAP];
    if !src.read_phys(address, &mut root[..length]) {
        return Err(AStatus::NoMemory);
    }
    // "Validate the root table checksum" — UNCONDITIONAL
    // (tbutils.c:303), NOT governed by enable_table_validation.
    ut_verify_checksum(&root[..length])?;

    // Get the number of entries and pointer to first entry.
    let table_count = (length - ACPI_HDR_LEN) / entry_size;

    // Initialize the root table array from the RSDT/XSDT. C's
    // loop-local `u32 table_index;` starts UNINITIALIZED (UB only
    // observable when the array fills before any successful
    // install); seeded with the C-invalid index so the
    // stale-index signature compare below stays in-bounds
    // (honest documentation: C would read
    // acpi_gbl_root_table_list.tables[garbage]).
    let mut table_index = INVALID_TABLE_INDEX;
    for i in 0..table_count {
        let eoff = ACPI_HDR_LEN + i * entry_size;
        let address = root_table_entry(&root[eoff..eoff + entry_size], entry_size == 8);
        // "Skip NULL entries in RSDT/XSDT" (tbutils.c:320-322).
        if address == 0 {
            continue;
        }
        // tbutils.c:324-325 ignores install failures — mirrored.
        let _ = install_standard_table(
            list,
            globals,
            validation_enabled,
            src,
            sink,
            address,
            IndexTarget::Scratch,
            &mut table_index,
        );
        // The install "succeeded" (AE_OK) — including the
        // array-full SILENT path, where table_index keeps its
        // previous value and C compares THAT descriptor (mirrored
        // literally; only reachable with >128 tables).
        if (table_index as usize) < ACPI_MAX_TABLES
            && list.tables[table_index as usize].signature == *b"FACP"
        {
            // tbutils.c:327-331.
            globals.fadt_index = table_index;
            parse_fadt(list, globals, validation_enabled, src, sink, fadt_hook);
        }
    }
    Ok(())
}

/* ---- the lifecycle entry points (tbxface.c + tables.c) ---------------- */

/// `acpi_initialize_tables(initial_tables, ACPI_MAX_TABLES, 0)`
/// (tbxface.c:68-117, static-array path). The rsdp address is
/// `acpi_os_get_root_pointer()` — resolved by the PAYLOAD
/// (arch/x86 kernel/osl.c: `boot_params.acpi_rsdp_addr` via
/// `acpi_arch_get_root_pointer` first, the kexec `acpi_rsdp`
/// param is D-15-2 absent, the EFI leg is D-15-3 absent, then the
/// crate's [`find_root_pointer`] legacy fallback).
pub fn initialize_tables<
    S: TableSource + ?Sized,
    L: LogSink + ?Sized,
    H: FnMut(&mut S, &[u8], u32) -> Option<FadtAddrs> + ?Sized,
>(
    list: &mut RootTableList,
    globals: &mut TbGlobals,
    validation_enabled: bool,
    src: &mut S,
    sink: &mut L,
    rsdp_address: u64,
    fadt_hook: &mut H,
) -> Result<(), AStatus> {
    // Root Table Array setup: the static array is the model
    // storage; memset ⇒ Default; max_table_count = the caller's
    // ACPI_MAX_TABLES; flags = ROOT_ORIGIN_UNKNOWN (allow_resize
    // = 0, hardcoded by tables.c:728).
    *list = RootTableList {
        tables: [TableDesc::default(); ACPI_MAX_TABLES],
        current_table_count: 0,
        max_table_count: ACPI_MAX_TABLES as u32,
        flags: ROOT_ORIGIN_UNKNOWN,
    };
    if rsdp_address == 0 {
        return Err(AStatus::NotExist); // AE_NOT_FOUND (tbxface.c:107)
    }
    parse_root_table(
        list,
        globals,
        validation_enabled,
        src,
        sink,
        rsdp_address,
        fadt_hook,
    )
}

/// `acpi_locate_initial_tables` (tables.c:713-733): the
/// `acpi_verify_table_checksum` pr_info pair + set
/// `acpi_gbl_enable_table_validation` + `acpi_initialize_tables`.
/// `Err` ⇒ the caller (`acpi_boot_table_init`, boot.c) runs
/// `disable_acpi()` — the payload's fail-loud sentinel
/// (`panic_model_f15_tables`) carries that leg on this family
/// since the disable_acpi console/behavior era is F.15's next
/// window; `Ok` ⇒ the caller proceeds to
/// [`reserve_initial_tables`].
pub fn locate_initial_tables<
    S: TableSource + ?Sized,
    L: LogSink + ?Sized,
    H: FnMut(&mut S, &[u8], u32) -> Option<FadtAddrs> + ?Sized,
>(
    list: &mut RootTableList,
    globals: &mut TbGlobals,
    src: &mut S,
    sink: &mut L,
    verify_table_checksum: bool,
    rsdp_address: u64,
    fadt_hook: &mut H,
) -> Result<(), AStatus> {
    let line: &[u8] = if verify_table_checksum {
        b"ACPI: Early table checksum verification enabled"
    } else {
        b"ACPI: Early table checksum verification disabled"
    };
    sink.line(line);
    initialize_tables(
        list,
        globals,
        verify_table_checksum,
        src,
        sink,
        rsdp_address,
        fadt_hook,
    )
}

/// `acpi_reserve_initial_tables` (tables.c:735-752): loop the
/// descriptor array in order; stop at the first descriptor with
/// `!address || !length`; render
/// `"Reserving %4s table memory at [mem 0x%llx-0x%llx]\n"` and
/// call the memblock seam. C IGNORES `memblock_reserve`'s return
/// — mirrored by the infallible seam (the payload's seam panics
/// on real memblock failure, never silently).
pub fn reserve_initial_tables<L: LogSink + ?Sized, R: FnMut(u64, u64) + ?Sized>(
    list: &RootTableList,
    sink: &mut L,
    reserve: &mut R,
) {
    for td in list.tables.iter() {
        let start = td.address;
        let size = u64::from(td.length);
        if start == 0 || size == 0 {
            break;
        }
        let mut buf = [0u8; 128];
        let mut f = Fmt {
            buf: &mut buf,
            n: 0,
        };
        f.bytes(b"ACPI: Reserving ");
        // `%4s` over signature.ascii (RAW u32-union field, C
        // string semantics — no fix_string; see raw_field).
        f.raw_field(&td.signature, 4);
        f.bytes(b" table memory at [mem 0x");
        f.hex_min(start);
        f.bytes(b"-0x");
        f.hex_min(start + size - 1);
        f.byte(b']');
        let n = f.n;
        debug_assert!(n <= buf.len());
        sink.line(&buf[..core::cmp::min(n, buf.len())]);
        reserve(start, size);
    }
}
