// SPDX-License-Identifier: GPL-2.0-only
//! Ferrinux net core — the pinned-v7.3.9 boot-era net subsystem
//! (F.12a).
//!
//! This crate owns the FUNCTIONAL semantics of the golden
//! "NET: Registered PF_INET … / six hash tables / TCP: Hash tables
//! configured / UDP / PF_UNIX" window: the `alloc_large_system_hash`
//! core (mm/mm_init.c:2307-2405 — the sizing math now DRIVES real
//! allocations through the caller's page seam), the socket registry
//! (net/socket.c `sock_register` + `net_families[]`, whose `pr_info`
//! is the sole producer of the PF_* lines), the `inet_init` /
//! `tcp_init` / `udp_init` / `ip_rt_init` / `af_unix_init` boot
//! bodies, and the `inet_hashtables` init loops writing the real
//! spans. Every print is emitted by THIS crate from the real
//! producer site (allocation success, slot fill, configured-state).
//!
//! The LIVE memory runs through [`BootMem`] (the payload mirrors
//! mm/page_alloc.c:alloc_pages_exact over the live buddy OBJECT
//! model + mm/util.c:kvmalloc_array over the live SLUB); logging
//! through [`BootLog`] (a formatted line per `pr_info`). The crate
//! is `no_std` and unsafe-free: all span access goes through the
//! seam.
//!
//! Explicit recorded OUT-OF-MODEL legs (silent on the golden family,
//! consumed by later units — never falsely reported): the proto/
//! request_sock SLAB creations (`proto_register`'s cache leg),
//! `get_random_bytes` seed fills (IP idents, Table-perturb, the
//! ehash secret — values unobservable on this corpus), the percpu
//! legs (rt_uncached, ipv4 mibs, ip_rt_acct, tcp/udp memcp), all
//! sysctl registrations, tcp_metrics, the congestion-control list,
//! `register_pernet_subsys` init-callback bodies, and the entire
//! socket() RUNTIME (sock_create/inet_create/unix_create, send/
//! recv, /proc/net/*).

#![no_std]
#![forbid(unsafe_code)]
#![warn(clippy::all)]

pub mod af_inet;
pub mod af_unix;
pub mod families;
pub mod genetlink;
pub mod hash;
pub mod inet_hashtables;
pub mod route;
pub mod socket;
pub mod tcp;
pub mod udp;

/// The boot-wide inputs `alloc_large_system_hash` and the
/// inet_ehash_locks sizing read as globals (mm_init.c:260-261
/// `nr_kernel_pages`/`nr_all_pages` — the payload passes its LIVE
/// snapshot; topology constants per the fixture).
pub struct BootInfo {
    /// `nr_kernel_pages` (mm_init.c:1253-1275 total_map_count).
    pub nr_kernel_pages: u64,
    /// `nr_all_pages`.
    pub nr_all_pages: u64,
    /// `num_possible_cpus()`.
    pub num_possible_cpus: u64,
    /// `num_online_nodes()`.
    pub num_online_nodes: u64,
    /// `PAGE_SIZE`.
    pub page_size: u64,
    /// `L1_CACHE_BYTES`.
    pub l1_cache_bytes: u64,
    /// `MAX_PAGE_ORDER` (the alloc branch gate).
    pub max_page_order: u32,
}

/// The `pr_info` seam: one fully formatted line (no trailing
/// newline) per call.
pub trait BootLog {
    fn pr_info(&mut self, line: &[u8]);
}

/// The live memory seam (see the module docs).
pub trait BootMem {
    /// `alloc_pages_exact(size, gfp [| __GFP_ZERO])`
    /// (mm/page_alloc.c — get_order + __alloc_pages +
    /// make_alloc_exact's split + the order-0 FPI_TO_TAIL tail
    /// frees). Returns the identity-mapped span address, or None
    /// (C's `panic("Failed to allocate %s hash table")` is the
    /// payload's loud seam).
    fn alloc_pages_exact(&mut self, size: u64, zero: bool) -> Option<u64>;
    /// `kvmalloc_array(n, elem_size, gfp [| zero])` (mm/util.c —
    /// the small-size kmalloc leg over the live SLUB).
    fn kvmalloc_array(&mut self, n: u64, elem_size: u64, zero: bool) -> Option<u64>;
    /// Write a machine word into a previously allocated span.
    fn write_u64(&mut self, addr: u64, val: u64);
    fn write_u32(&mut self, addr: u64, val: u32);
    /// Read back (the host cells' fake memory; the payload gates
    /// sample the live spans themselves).
    fn read_u64(&self, addr: u64) -> u64;
    fn read_u32(&self, addr: u64) -> u32;
}

/// `spin_lock_init` modeled effect: the qspinlock word at the
/// lock's first 4 bytes in the UNLOCKED state (0). The `owner`
/// identity byte a debug build carries is unobservable on this
/// corpus (recorded).
pub fn spin_lock_init(mem: &mut dyn BootMem, lock_addr: u64) {
    mem.write_u32(lock_addr, 0);
}

/// include/linux/list_nulls.h:28 `NULLS_MARKER(value)`.
pub const fn nulls_marker(value: u64) -> u64 {
    1 | (value << 1)
}

/// `INIT_HLIST_NULLS_HEAD(ptr, nulls)` (list_nulls.h:29-30): the
/// 8-byte head's `first` word = NULLS_MARKER(nulls).
pub fn init_hlist_nulls_head(mem: &mut dyn BootMem, head_addr: u64, nulls: u64) {
    mem.write_u64(head_addr, nulls_marker(nulls));
}

/// `INIT_HLIST_HEAD` (this tree's single-pointer hlist_head —
/// pinned by the sizeof consistency of the window:
/// inet_bind_hashbucket 16, inet_ehash_bucket 8, udp_hslot 16):
/// `first` = 0.
pub fn init_hlist_head(mem: &mut dyn BootMem, head_addr: u64) {
    mem.write_u64(head_addr, 0);
}
