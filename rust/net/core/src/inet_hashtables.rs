// SPDX-License-Identifier: GPL-2.0-only
//! `net/ipv4/inet_hashtables.c` boot legs (F.12a):
//! `inet_hashinfo2_init` (:1291-1319) and `inet_ehash_locks_alloc`
//! (:1321-1359). The bucket-layout sizes are the PINNED v7.3.9
//! sizeofs, mutually consistent with the golden line arithmetic:
//! `inet_listen_hashbucket` = 16 (spinlock@0, hlist_nulls_head@8),
//! `inet_ehash_bucket` = 8, `inet_bind_hashbucket` = 16 (spinlock
//! @0, single-pointer hlist_head@8), `LISTENING_NULLS_BASE`
//! = 1<<29 (inet_hashtables.h:140), `NULLS_MARKER` per
//! list_nulls.h:28.

use crate::hash::{alloc_large_system_hash, HashAllocErr, HashTable};
use crate::{BootInfo, BootLog, BootMem};

/// `LISTENING_NULLS_BASE` (include/net/inet_hashtables.h:140).
pub const LISTENING_NULLS_BASE: u64 = 1 << 29;
/// sizeof(struct inet_listen_hashbucket) (v7.3.9).
pub const SIZEOF_INET_LISTEN_HASHBUCKET: u64 = 16;
/// sizeof(struct inet_ehash_bucket).
pub const SIZEOF_INET_EHASH_BUCKET: u64 = 8;
/// sizeof(struct inet_bind_hashbucket).
pub const SIZEOF_INET_BIND_HASHBUCKET: u64 = 16;
/// sizeof(spinlock_t) (qspinlock, !debug — kernel/locking).
pub const SIZEOF_SPINLOCK: u64 = 4;
/// `INET_TABLE_PERTURB_SIZE` = 1 << CONFIG_INET_TABLE_PERTURB_ORDER
/// = 1<<16 (include/net/ipv.h / inet_hashtables.h; the fixture's
/// built value, pinned by the golden "65536" line).
pub const INET_TABLE_PERTURB_SIZE: u64 = 1 << 16;

/// The `struct inet_hashinfo` fields the boot window fills
/// (include/net/inet_hashtables.h:150-). `tcp_hashinfo` is THE
/// instance on this path (`pernet = false`).
#[derive(Default)]
pub struct InetHashinfo {
    /// `lhash2` (+ `lhash2_mask`).
    pub lhash2: u64,
    pub lhash2_mask: u64,
    /// `table_perturb` (file-static in C; held here for gating).
    pub table_perturb: u64,
    pub ehash: u64,
    pub ehash_mask: u64,
    pub ehash_locks: u64,
    pub ehash_locks_mask: u64,
    pub bhash: u64,
    /// `1U << shift_out` AFTER the :5389 transform.
    pub bhash_size: u64,
    pub bhash2: u64,
    pub pernet: bool,
}

/// `inet_hashinfo2_init` (:1291): the lhash2
/// `alloc_large_system_hash(name, 16, numentries, scale, 0, NULL,
/// &lhash2_mask, low, high)` + the per-bucket `spin_lock_init` +
/// `INIT_HLIST_NULLS_HEAD(nulls_head, i + LISTENING_NULLS_BASE)` +
/// the fixed-size `Table-perturb` alloc (:1313-1319; the random
/// FILL of table_perturb is a later leg — recorded).
#[allow(clippy::too_many_arguments)]
pub fn inet_hashinfo2_init(
    bi: &BootInfo,
    log: &mut dyn BootLog,
    mem: &mut dyn BootMem,
    h: &mut InetHashinfo,
    name: &[u8],
    numentries: u64,
    scale: u32,
    low_limit: u64,
    high_limit: u64,
) -> Result<(HashTable, HashTable), HashAllocErr> {
    let mut mask: u64 = 0;
    let lhash2 = alloc_large_system_hash(
        bi,
        log,
        mem,
        name,
        SIZEOF_INET_LISTEN_HASHBUCKET,
        numentries,
        scale,
        0,
        None,
        Some(&mut mask),
        low_limit,
        high_limit,
    )?;
    h.lhash2 = lhash2.virt;
    h.lhash2_mask = mask;
    // :1306-1310 — the real per-bucket init over the live span.
    for i in 0..=mask {
        crate::spin_lock_init(mem, h.lhash2 + i * SIZEOF_INET_LISTEN_HASHBUCKET);
        crate::init_hlist_nulls_head(
            mem,
            h.lhash2 + i * SIZEOF_INET_LISTEN_HASHBUCKET + 8,
            i + LISTENING_NULLS_BASE,
        );
    }

    // :1313-1319 — `table_perturb` (fixed numentries, low = high).
    let perturb = alloc_large_system_hash(
        bi,
        log,
        mem,
        b"Table-perturb",
        4,
        INET_TABLE_PERTURB_SIZE,
        0,
        0,
        None,
        None,
        INET_TABLE_PERTURB_SIZE,
        INET_TABLE_PERTURB_SIZE,
    )?;
    h.table_perturb = perturb.virt;
    Ok((lhash2, perturb))
}

/// `inet_ehash_locks_alloc` (:1321): the nblocks computation
/// (2 cache lines or >=1 spinlock per possible cpu; >= a page of
/// locks per online node; pow2 round; min with ehash buckets), the
/// single-node `kvmalloc_array` leg (the vmalloc leg is a recorded
/// seam — never taken with `num_online_nodes() == 1`), the
/// `spin_lock_init` loop and `ehash_locks_mask`.
pub fn inet_ehash_locks_alloc(
    bi: &BootInfo,
    mem: &mut dyn BootMem,
    hashinfo: &mut InetHashinfo,
) -> Result<(), crate::hash::HashAllocErr> {
    let locksz = SIZEOF_SPINLOCK;
    if locksz == 0 {
        // :1326-1327 `goto set_mask` with nblocks = 1 → mask 0.
        // Faithful to the pinned guard; never taken (SIZEOF_SPINLOCK
        // is a nonzero constant).
        hashinfo.ehash_locks_mask = 0;
        return Ok(());
    }
    // :1331-1332.
    let a = (2 * bi.l1_cache_bytes / locksz).max(1) * bi.num_possible_cpus;
    // :1334-1335 — at least one page of locks per online node.
    let b = bi.num_online_nodes * bi.page_size / locksz;
    let mut nblocks: u64 = a.max(b);
    nblocks = crate::hash::roundup_pow_of_two(nblocks);
    // :1339 — no more locks than hash buckets.
    nblocks = nblocks.min(hashinfo.ehash_mask + 1);
    if bi.num_online_nodes > 1 {
        // vmalloc_array (:1341-1346) — recorded seam; the fixture
        // is single-node (the payload never reaches here).
        return Err(crate::hash::HashAllocErr::VmallocNotModeled);
    }
    let ptr = mem
        .kvmalloc_array(nblocks, locksz, false)
        .ok_or(crate::hash::HashAllocErr::OutOfMemory)?;
    // :1352-1353 — spin_lock_init over the real span.
    for i in 0..nblocks {
        crate::spin_lock_init(mem, ptr + i * locksz);
    }
    hashinfo.ehash_locks = ptr;
    hashinfo.ehash_locks_mask = nblocks - 1;
    Ok(())
}
