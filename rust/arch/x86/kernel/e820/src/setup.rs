// SPDX-License-Identifier: GPL-2.0-only
//! Composition mirror of `e820__memory_setup_default`
//! (arch/x86/kernel/e820.c:1234-1265).
//!
//! Baseline:
//! ```c
//! __init char * e820__memory_setup_default(void)
//! {
//!         char *who = "BIOS-e820";
//!         if (append_e820_table(boot_params.e820_table,
//!                               boot_params.e820_entries) < 0) {
//!                 ...fallback (see crate::fallback)...
//!         }
//!         /* We just appended a lot of ranges, sanitize the table: */
//!         e820__update_table(e820_table);
//!         return who;
//! }
//! ```
//!
//! NOT mirrored here (payload protocol layer / later slices):
//! - the kexec/firmware table copies of `e820__memory_setup`
//!   (e820.c:1281-1282) — runtime functionality, no consumer in this
//!   slice; recorded in the design note.
//! - the "BIOS-provided physical RAM map:" header + table print
//!   (e820.c:1284-1285) — the payload prints from the sanitized table
//!   with the returned `who` as the line prefix (e820.c:205-232:
//!   `"%s: [mem/gap ...]"`).

use crate::append::append_e820_table;
use crate::fallback::build_fallback_map;
use crate::sanitize::{update_table, UpdateOutcome, UpdateScratch};
use crate::types::E820Entry;

/// Run the default memory setup (mirror of e820.c:1234-1265): append the
/// boot table, fall back to the legacy map on failure, sanitize.
///
/// `entries`/`nr` are the kernel table (the baseline's `e820_table`,
/// capacity E820_MAX_ENTRIES); `boot`/`boot_nr` the zeropage table
/// (`boot_params.e820_table`/`e820_entries`); `alt_mem_k`/`ext_mem_k`
/// feed the fallback comparison. Returns the `who` label
/// ("BIOS-e820" / "BIOS-88" / "BIOS-e801").
///
/// The baseline ignores `e820__update_table`'s return value
/// (e820.c:1262); mirrored — a Skipped outcome leaves the table
/// untouched and `nr` unchanged.
///
/// Caller invariant: single-threaded early boot; `entries.len() <=
/// E820_MAX_ENTRIES` (scratch capacity).
pub fn memory_setup_default(
    entries: &mut [E820Entry],
    nr: &mut u32,
    boot: &[E820Entry],
    boot_nr: u32,
    alt_mem_k: u32,
    ext_mem_k: u16,
    scratch: &mut UpdateScratch,
) -> &'static str {
    // e820.c:1238: default label.
    let mut who = "BIOS-e820";

    // e820.c:1244: append the BIOS map; < 0 (ENOENT/EINVAL) → fallback.
    if append_e820_table(entries, nr, boot, boot_nr).is_err() {
        // e820.c:1246-1257: legacy map + label change.
        who = build_fallback_map(entries, nr, alt_mem_k, ext_mem_k);
    }

    // e820.c:1261-1262: sanitize (return value ignored by baseline).
    if let UpdateOutcome::Done { new_nr } = update_table(entries, *nr, scratch) {
        *nr = new_nr;
    }

    who
}
