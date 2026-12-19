// SPDX-License-Identifier: GPL-2.0-only
//! `net/ipv4/tcp.c` boot legs (F.12a): the `tcp_init` hash core
//! (:5318-5415). MODELED legs, in the pinned order:
//! `inet_hashinfo2_init(&tcp_hashinfo, "tcp_listen_portaddr_hash",
//! thash_entries=0, 21, 0, 64K)` → the ehash
//! `alloc_large_system_hash("TCP established", 8, 0, 17, 0, NULL,
//! &ehash_mask, 0, 512K)` + the `INIT_HLIST_NULLS_HEAD(chain, i)`
//! loop (:5374-5375) → `inet_ehash_locks_alloc` → the bhash
//! `alloc_large_system_hash("TCP bind", 2*16, ehash_mask+1, 17, 0,
//! &shift_out, NULL, 0, 64K)` + `bhash_size = 1U << shift` +
//! `bhash2 = bhash + bhash_size` (:5389-5391) + the paired init
//! loops (:5392-5398) → `pernet = false` (:5400) →
//! `sysctl_tcp_max_orphans = cnt/2` (:5401-5403) → the "TCP: Hash
//! tables configured" pr_info (:5414) reading THE LIVE FIELDS.
//!
//! RECORDED legs (silent, later units): the tcp_bind_bucket /
//! tcp_bind2_bucket `kmem_cache_create`s (:5351-5361), tcp_init_mem
//! plus the wmem/rmem sysctl fills (:5404-5413 — the sysctl store
//! state is carried by a later netns unit), `tcp_v4_init`,
//! `tcp_metrics_init`, `tcp_register_congestion_control(&tcp_reno)`,
//! `tcp_tsq_work_init`, the percpu socket counters plus the orphan
//! timer (:5335-5339).

use crate::hash::{alloc_large_system_hash, HashAllocErr};
use crate::inet_hashtables::{
    inet_ehash_locks_alloc, inet_hashinfo2_init, InetHashinfo, SIZEOF_INET_BIND_HASHBUCKET,
    SIZEOF_INET_EHASH_BUCKET,
};
use crate::{BootInfo, BootLog, BootMem};

/// The post-`tcp_init` window state (the golden line reads these).
#[derive(Default)]
pub struct TcpBoot {
    pub sysctl_tcp_max_orphans: u64,
}

#[allow(clippy::too_many_arguments)]
pub fn tcp_init_hash(
    bi: &BootInfo,
    log: &mut dyn BootLog,
    mem: &mut dyn BootMem,
    h: &mut InetHashinfo,
    out: &mut TcpBoot,
) -> Result<(), HashAllocErr> {
    // :5340-5343 — lhash2 + Table-perturb (two pr_info lines).
    inet_hashinfo2_init(
        bi,
        log,
        mem,
        h,
        b"tcp_listen_portaddr_hash",
        0, // thash_entries (no cmdline — gated in the payload)
        21,
        0,
        64 * 1024,
    )?;

    // :5362-5370 — the ehash alloc (auto size; thash_entries == 0
    // ⇒ the high_limit 512K leg).
    let mut ehash_mask: u64 = 0;
    let e = alloc_large_system_hash(
        bi,
        log,
        mem,
        b"TCP established",
        SIZEOF_INET_EHASH_BUCKET,
        0,
        17,
        0,
        None,
        Some(&mut ehash_mask),
        0,
        512 * 1024,
    )?;
    h.ehash = e.virt;
    h.ehash_mask = ehash_mask;
    // :5374-5375 — INIT_HLIST_NULLS_HEAD(&ehash[i].chain, i).
    for i in 0..=h.ehash_mask {
        crate::init_hlist_nulls_head(mem, h.ehash + i * SIZEOF_INET_EHASH_BUCKET, i);
    }

    // :5377-5378 — inet_ehash_locks_alloc (kvmalloc + lock inits).
    inet_ehash_locks_alloc(bi, mem, h)?;

    // :5379-5389 — the bhash alloc (CALLER numentries =
    // ehash_mask+1; the shift OUT becomes bhash_size).
    let mut b_shift: u32 = 0;
    let b = alloc_large_system_hash(
        bi,
        log,
        mem,
        b"TCP bind",
        2 * SIZEOF_INET_BIND_HASHBUCKET,
        h.ehash_mask + 1,
        17,
        0,
        Some(&mut b_shift),
        None,
        0,
        64 * 1024,
    )?;
    h.bhash = b.virt;
    h.bhash_size = 1u64 << b_shift;
    // :5391 — bhash2 = bhash + bhash_size (element arithmetic).
    h.bhash2 = h.bhash + h.bhash_size * SIZEOF_INET_BIND_HASHBUCKET;
    // :5392-5398 — the paired init loops.
    for i in 0..h.bhash_size {
        crate::spin_lock_init(mem, h.bhash + i * SIZEOF_INET_BIND_HASHBUCKET);
        crate::init_hlist_head(mem, h.bhash + i * SIZEOF_INET_BIND_HASHBUCKET + 8);
        crate::spin_lock_init(mem, h.bhash2 + i * SIZEOF_INET_BIND_HASHBUCKET);
        crate::init_hlist_head(mem, h.bhash2 + i * SIZEOF_INET_BIND_HASHBUCKET + 8);
    }

    // :5400-5403.
    h.pernet = false;
    // `cnt = ehash_mask + 1; cnt / 2` == `ehash_mask.div_ceil(2)`.
    out.sysctl_tcp_max_orphans = h.ehash_mask.div_ceil(2);

    // :5414 — the golden line, FROM THE LIVE FIELDS.
    let mut buf = [0u8; 96];
    let head = b"TCP: Hash tables configured (established ";
    buf[0..head.len()].copy_from_slice(head);
    let mut n = head.len();
    n += crate::hash::put_dec(&mut buf[n..], h.ehash_mask + 1);
    let mid = b" bind ";
    buf[n..n + mid.len()].copy_from_slice(mid);
    n += mid.len();
    n += crate::hash::put_dec(&mut buf[n..], h.bhash_size);
    let tail = b")";
    buf[n..n + tail.len()].copy_from_slice(tail);
    n += tail.len();
    log.pr_info(&buf[..n]);
    Ok(())
}
