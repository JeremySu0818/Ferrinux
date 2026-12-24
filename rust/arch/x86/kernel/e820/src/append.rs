// SPDX-License-Identifier: GPL-2.0-only
//! Append-side e820 operations — mirror of e820.c:165-188 and :449-473.

use crate::types::E820Entry;
use crate::types::E820Type;

/// Append one range to a table (mirror of `__e820__range_add`,
/// e820.c:165-183).
///
/// Append-only: no dedup/merge happens here — merging is entirely
/// [`crate::sanitize::update_table`]'s job. On a full table the baseline
/// prints `pr_err("E820 table full; ignoring [mem %#010llx-%#010llx]\n",
/// start, start + size-1)` (e820.c:174-175) and DROPS the entry without
/// propagating an error; this mirror returns `false` so the caller can
/// emit the message (see [`format_table_full`]).
///
/// Caller invariant: single-threaded early boot.
pub fn range_add(
    entries: &mut [E820Entry],
    nr: &mut u32,
    start: u64,
    size: u64,
    r#type: E820Type,
) -> bool {
    let idx = *nr as usize;
    if idx >= entries.len() {
        // e820.c:170-177: table full — pr_err + drop, no error propagation.
        return false;
    }
    entries[idx] = E820Entry {
        addr: start,
        size,
        r#type,
    };
    *nr += 1;
    true
}

/// Error classes of `append_e820_table` (e820.c:449-473).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AppendError {
    /// `nr_entries == 0` → baseline `-ENOENT` (e820.c:455-456). The
    /// caller falls back to the legacy map
    /// ([`crate::fallback::build_fallback_map`]).
    NoEntries,
    /// 64-bit overflow on an entry (`start > end && size`, e820.c:465-466)
    /// → baseline `-EINVAL`; the REMAINING entries are ignored (the loop
    /// returns immediately).
    Overflow,
}

/// Copy the BIOS-supplied e820 map into a kernel table (mirror of
/// `append_e820_table`, e820.c:449-473).
///
/// Per entry: `end = start + size - 1` computed in wrapping u64
/// arithmetic (baseline u64 semantics); if `start > end && size != 0`
/// (wrap detected) → [`AppendError::Overflow`], remaining entries
/// ignored. Each surviving entry goes through [`range_add`].
///
/// Contract (baseline): `boot_nr` must not exceed `boot.len()` — the
/// baseline would read out of bounds on violation (e.g. a broken
/// bootloader setting `e820_entries` > 128 against the 128-slot
/// zeropage table); this mirror fails loud via the slice bounds check
/// instead. The payload path cannot violate it (setup.S caps the
/// detected count at 128, mirroring memory.c:67).
///
/// Caller invariant: single-threaded early boot.
pub fn append_e820_table(
    entries: &mut [E820Entry],
    nr: &mut u32,
    boot: &[E820Entry],
    boot_nr: u32,
) -> Result<(), AppendError> {
    // e820.c:455-456: no entries → fall back to another source.
    if boot_nr == 0 {
        return Err(AppendError::NoEntries);
    }
    let mut i = 0usize;
    while i < boot_nr as usize {
        // Direct indexing: bounds-check panic is the fail-loud mirror of
        // the baseline's OOB read on contract violation (see above).
        let e = boot[i];
        let start = e.addr;
        let size = e.size;
        // e820.c:459: end = start + size - 1 (wrapping u64).
        let end = start.wrapping_add(size).wrapping_sub(1);
        // e820.c:465-466: 64-bit overflow — ignore the remaining entries.
        if start > end && size != 0 {
            return Err(AppendError::Overflow);
        }
        // e820.c:468: e820__range_add(start, size, type). Table-full
        // drops are not errors here (baseline: pr_err + continue); the
        // caller emits the message when range_add returns false.
        let _ = range_add(entries, nr, start, size, e.r#type);
        i += 1;
    }
    Ok(())
}

/// Maximum length of the baseline table-full message
/// (e820.c:174-175): "E820 table full; ignoring [mem " (31) +
/// `%#010llx` (max "0x" + 16 = 18) + "-" (1) + `%#010llx` (18) +
/// "]\n" (2) = 70 bytes.
pub const TABLE_FULL_MSG_MAX: usize = 70;

/// Format the baseline table-full `pr_err` text into `buf`
/// (e820.c:174-175: `"E820 table full; ignoring [mem %#010llx-%#010llx]\n"`).
///
/// `%#010llx` = "0x" prefix, zero-padded to a minimum width of 10
/// total characters (8 digits + "0x"); u64 values wider than that use
/// all their digits (max 16). Returns the bytes written; `buf` must be
/// at least [`TABLE_FULL_MSG_MAX`] bytes (truncation would misrepresent
/// the baseline text — callers get a compile-time-checked constant).
pub fn format_table_full(start: u64, size: u64, buf: &mut [u8]) -> usize {
    // end = start + size - 1, wrapping (e820.c:461 computes the same way).
    let end = start.wrapping_add(size).wrapping_sub(1);
    let mut out = 0usize;
    let mut put = |b: u8| {
        if out < buf.len() {
            buf[out] = b;
        }
        out += 1;
    };
    for &b in b"E820 table full; ignoring [mem " {
        put(b);
    }
    put_hash_010llx(start, &mut put);
    put(b'-');
    put_hash_010llx(end, &mut put);
    put(b']');
    put(b'\n');
    out
}

/// `%#010llx` field: "0x" + zero-padded hex, minimum width 10 overall.
fn put_hash_010llx<F: FnMut(u8)>(v: u64, put: &mut F) {
    put(b'0');
    put(b'x');
    // Digit count of v in hex (minimum 1).
    let mut digits = [0u8; 16];
    let mut n = 0usize;
    let mut x = v;
    loop {
        digits[n] = b"0123456789abcdef"[(x & 0xf) as usize];
        n += 1;
        x >>= 4;
        if x == 0 {
            break;
        }
    }
    // Width 10 total => at least 8 digits (zero-padded); wider values
    // print all their digits (no truncation by the width flag).
    let width = if n < 8 { 8 } else { n };
    for _ in n..width {
        put(b'0');
    }
    for i in (0..n).rev() {
        put(digits[i]);
    }
}
