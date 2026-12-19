// SPDX-License-Identifier: GPL-2.0-only
//! `net/ipv4/route.c` boot legs (F.12a): `ip_rt_init`
//! (:3772-3820) — the "IP idents" `alloc_large_system_hash` (the
//! bucketsize is `sizeof(atomic_t) + sizeof(u32)` = 8 per the
//! pinned :463-464 declarations), the idents/tstamps span split
//! (:3790-3792) and the recorded seed leg.

use crate::hash::{alloc_large_system_hash, HashAllocErr, HashTable};
use crate::{BootInfo, BootLog, BootMem};

/// `sizeof(*ip_idents)` (`atomic_t`) + `sizeof(*ip_tstamps)`
/// (`u32`) (route.c:463-464).
pub const IDENT_BUCKETSIZE: u64 = 8;

/// The live `ip_idents`/`ip_tstamps` pair (route.c:463-464).
#[derive(Default)]
pub struct IpIdents {
    pub idents: u64,
    pub tstamps: u64,
    pub mask: u64,
}

/// `ip_rt_init` (:3772) — the modeled legs: the HASH_ZERO idents
/// alloc (`*ip_idents + *ip_tstamps` bucket, scale 16, low 2048,
/// high 256K), the tstamps pointer split. Recorded legs (no golden
/// edges, later units): the `get_random_bytes` seed over the
/// idents half (values unobservable), the per-cpu rt_uncached
/// list/lock init, `KMEM_CACHE(rtable)` + the blackhole alias +
/// dst_entries counters, `ip_rt_acct` (`__alloc_percpu`),
/// `devinet_init` (separate device_initcall — a later window).
pub fn ip_rt_init(
    bi: &BootInfo,
    log: &mut dyn BootLog,
    mem: &mut dyn BootMem,
    out: &mut IpIdents,
) -> Result<HashTable, HashAllocErr> {
    let mut mask: u64 = 0;
    let t = alloc_large_system_hash(
        bi,
        log,
        mem,
        b"IP idents",
        IDENT_BUCKETSIZE,
        0,
        16,
        crate::hash::HASH_ZERO,
        None,
        Some(&mut mask),
        2048,
        256 * 1024,
    )?;
    out.idents = t.virt;
    out.mask = mask;
    // :3792 — the pointer split (tstamps follows the idents half).
    out.tstamps = t.virt + (mask + 1) * 4;
    Ok(t)
}
