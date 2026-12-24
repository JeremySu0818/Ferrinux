// SPDX-License-Identifier: GPL-2.0-only
//! Legacy fallback map — mirror of the no-e820 branch of
//! `e820__memory_setup_default` (arch/x86/kernel/e820.c:1244-1259).
//!
//! Baseline (when `append_e820_table` fails):
//! ```c
//! if (boot_params.alt_mem_k < boot_params.screen_info.ext_mem_k) {
//!         mem_size = boot_params.screen_info.ext_mem_k;
//!         who = "BIOS-88";
//! } else {
//!         mem_size = boot_params.alt_mem_k;
//!         who = "BIOS-e801";
//! }
//! e820_table->nr_entries = 0;
//! e820__range_add(0, LOWMEMSIZE(), E820_TYPE_RAM);
//! e820__range_add(HIGH_MEMORY, mem_size << 10, E820_TYPE_RAM);
//! ```
//! "Fake a memory map; one section from 0k->640k, the next section from
//! 1mb->appropriate_mem_k" (e820.c:1237-1239 comment).

use crate::append::range_add;
use crate::types::E820Entry;
use crate::types::E820_TYPE_RAM;

/// LOWMEMSIZE() = 0x9f000 (arch/x86/include/asm/setup.h:107).
pub const LOWMEMSIZE: u64 = 0x9f000;

/// HIGH_MEMORY = 0x00100000 (arch/x86/include/asm/e820/types.h:99).
pub const HIGH_MEMORY: u64 = 0x00100000;

/// Build the fallback map into `entries` (mirror of e820.c:1245-1259).
///
/// The caller has NOT yet reset `nr` — the baseline resets
/// `e820_table->nr_entries = 0` inside this branch (e820.c:1253); the
/// mirror does the same. `alt_mem_k` is boot_params.alt_mem_k (__u32,
/// bootparam.h:135); `ext_mem_k` is boot_params.screen_info.ext_mem_k
/// (__u16 at screen_info+0x02, include/uapi/linux/screen_info.h:14).
/// The comparison promotes both to u64 (baseline integer promotion).
///
/// Returns the `who` label: "BIOS-88" (ext_mem_k wins) or "BIOS-e801".
/// Caller invariant: single-threaded early boot.
pub fn build_fallback_map(
    entries: &mut [E820Entry],
    nr: &mut u32,
    alt_mem_k: u32,
    ext_mem_k: u16,
) -> &'static str {
    let alt = alt_mem_k as u64;
    let ext = ext_mem_k as u64;

    // e820.c:1247-1252: compare and pick the source + label.
    let (mem_size, who) = if alt < ext {
        (ext, "BIOS-88")
    } else {
        (alt, "BIOS-e801")
    };

    // e820.c:1253-1256: reset, then the two fake RAM sections.
    *nr = 0;
    let _ = range_add(entries, nr, 0, LOWMEMSIZE, E820_TYPE_RAM);
    let _ = range_add(entries, nr, HIGH_MEMORY, mem_size << 10, E820_TYPE_RAM);

    who
}
