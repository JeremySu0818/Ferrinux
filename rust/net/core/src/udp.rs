// SPDX-License-Identifier: GPL-2.0-only
//! `net/ipv4/udp.c` boot legs (F.12a): `udp_table_init`
//! (:3705-3733). Slot geometry per the pinned v7.3.9 headers
//! (include/net/udp.h:57-82, `__aligned(2*sizeof(long))`):
//! `udp_hslot` = 16 (head@0/count@8/lock@12), `udp_hslot_main` =
//! 32 (hslot@0, hash4_cnt@16), `udp_hash4_slot_size()` =
//! `sizeof(udp_hslot)` = 16 ⇒ slot_size 64 (pinned by the golden
//! "1024 ... 65536 bytes"). The three arrays are CONTIGUOUS:
//! `hash2 = (void *)(hash + (mask+1))` (hslot pointer math ⇒ the
//! byte offset `(mask+1)*16`) and `hash4 = (void *)(hash2 +
//! (mask+1))` (hslot_main math ⇒ `+ (mask+1)*32`)
//! (udp_table_hash4_init, udp.h:159-169).

use crate::hash::{alloc_large_system_hash, HashAllocErr};
use crate::{BootInfo, BootLog, BootMem};

pub const SIZEOF_UDP_HSLOT: u64 = 16;
pub const SIZEOF_UDP_HSLOT_MAIN: u64 = 32;
/// `UDP_HTABLE_SIZE_MIN/MAX` (include/net/udp.h).
pub const UDP_HTABLE_SIZE_MIN: u64 = 256;
pub const UDP_HTABLE_SIZE_MAX: u64 = 65536;

/// `struct udp_table` (the boot instance `udp_table`).
#[derive(Default)]
pub struct UdpTable {
    pub hash: u64,
    pub hash2: u64,
    pub hash4: u64,
    pub mask: u64,
    pub log: u32,
}

/// `udp_table_init(&udp_table, "UDP")` + the three init loops
/// (:3710-3732, udp.h:159-169).
pub fn udp_table_init(
    bi: &BootInfo,
    log: &mut dyn BootLog,
    mem: &mut dyn BootMem,
    table: &mut UdpTable,
) -> Result<(), HashAllocErr> {
    let slot_size = SIZEOF_UDP_HSLOT + SIZEOF_UDP_HSLOT_MAIN + SIZEOF_UDP_HSLOT;
    let mut log_shift: u32 = 0;
    let mut mask: u64 = 0;
    let t = alloc_large_system_hash(
        bi,
        log,
        mem,
        b"UDP",
        slot_size,
        0, // uhash_entries (no cmdline — payload-gated)
        21,
        0,
        Some(&mut log_shift),
        Some(&mut mask),
        UDP_HTABLE_SIZE_MIN,
        UDP_HTABLE_SIZE_MAX,
    )?;
    table.hash = t.virt;
    table.log = log_shift;
    table.mask = mask;
    table.hash2 = t.virt + (mask + 1) * SIZEOF_UDP_HSLOT;
    // :3713-3718 — the hash[] loop (stride 16).
    for i in 0..=mask {
        crate::init_hlist_head(mem, table.hash + i * SIZEOF_UDP_HSLOT);
        mem.write_u32(table.hash + i * SIZEOF_UDP_HSLOT + 8, 0);
        crate::spin_lock_init(mem, table.hash + i * SIZEOF_UDP_HSLOT + 12);
    }
    // :3719-3724 — the hash2[] loop over udp_hslot_main (stride 32).
    for i in 0..=mask {
        crate::init_hlist_head(mem, table.hash2 + i * SIZEOF_UDP_HSLOT_MAIN);
        mem.write_u32(table.hash2 + i * SIZEOF_UDP_HSLOT_MAIN + 8, 0);
        crate::spin_lock_init(mem, table.hash2 + i * SIZEOF_UDP_HSLOT_MAIN + 12);
    }
    // udp_table_hash4_init (udp.h:159-169): hash4 base + per-slot
    // nulls-head(i), count, lock, and the hash4_cnt clears.
    table.hash4 = table.hash2 + (mask + 1) * SIZEOF_UDP_HSLOT_MAIN;
    for i in 0..=mask {
        mem.write_u32(table.hash2 + i * SIZEOF_UDP_HSLOT_MAIN + 16, 0);
        crate::init_hlist_nulls_head(mem, table.hash4 + i * SIZEOF_UDP_HSLOT, i);
        mem.write_u32(table.hash4 + i * SIZEOF_UDP_HSLOT + 8, 0);
        crate::spin_lock_init(mem, table.hash4 + i * SIZEOF_UDP_HSLOT + 12);
    }
    Ok(())
}
