//! F.12a host cells: the boot-era `inet_init`/`af_unix_init`
//! window against the golden captures (reference-defconfig m2048 —
//! `nr_kernel_pages = 524288`, the fixture all pow2 sizes) + the
//! `alloc_large_system_hash` branch legs over a fake page seam.

use net_core::af_inet;
use net_core::af_unix;
use net_core::hash::{alloc_large_system_hash, HashAllocErr};
use net_core::inet_hashtables::{
    LISTENING_NULLS_BASE, SIZEOF_INET_BIND_HASHBUCKET, SIZEOF_INET_EHASH_BUCKET,
    SIZEOF_INET_LISTEN_HASHBUCKET,
};
use net_core::socket::PF_INET;
use net_core::udp::SIZEOF_UDP_HSLOT;
use net_core::{BootInfo, BootLog, BootMem};

const PAGE: u64 = 4096;

fn bi() -> BootInfo {
    BootInfo {
        nr_kernel_pages: 524288,
        nr_all_pages: 524157,
        num_possible_cpus: 4,
        num_online_nodes: 1,
        page_size: PAGE,
        l1_cache_bytes: 64,
        max_page_order: 10,
    }
}

/// The golden nine lines (reference-defconfig L264-L272), in order.
fn golden_lines() -> Vec<&'static [u8]> {
    vec![
        b"NET: Registered PF_INET protocol family",
        b"IP idents hash table entries: 32768 (order: 6, 262144 bytes, linear)",
        b"tcp_listen_portaddr_hash hash table entries: 1024 (order: 2, 16384 bytes, linear)",
        b"Table-perturb hash table entries: 65536 (order: 6, 262144 bytes, linear)",
        b"TCP established hash table entries: 16384 (order: 5, 131072 bytes, linear)",
        b"TCP bind hash table entries: 16384 (order: 7, 524288 bytes, linear)",
        b"TCP: Hash tables configured (established 16384 bind 16384)",
        b"UDP hash table entries: 1024 (order: 4, 65536 bytes, linear)",
        b"NET: Registered PF_UNIX/PF_LOCAL protocol family",
    ]
}

struct FakeMem {
    mem: Vec<u8>,
    next: u64,
    /// (size, zero) per alloc_pages_exact call.
    pages_calls: Vec<(u64, bool)>,
    kv_calls: Vec<(u64, u64)>,
    fail: bool,
}

impl FakeMem {
    fn new() -> Self {
        Self {
            mem: vec![0u8; 64 << 20],
            next: PAGE, // leave 0 reserved (a NULL read is a bug)
            pages_calls: Vec::new(),
            kv_calls: Vec::new(),
            fail: false,
        }
    }
    fn idx(&self, addr: u64) -> usize {
        assert!(
            addr >= PAGE && (addr as usize) < self.mem.len(),
            "addr {addr:#x}"
        );
        addr as usize
    }
}

impl BootMem for FakeMem {
    fn alloc_pages_exact(&mut self, size: u64, zero: bool) -> Option<u64> {
        self.pages_calls.push((size, zero));
        if self.fail {
            return None;
        }
        // Every golden size is pow2 pages -> the make_alloc_exact
        // tail leg never runs here.
        assert_eq!(size % PAGE, 0);
        assert!(size.is_power_of_two() || size.is_multiple_of(PAGE * 1024));
        let a = self.next;
        self.next += size;
        if !zero {
            // Poison the span (the fake "buddy residue"): the init
            // loops MUST overwrite it.
            for b in &mut self.mem[a as usize..(a + size) as usize] {
                *b = 0xAA;
            }
        }
        Some(a)
    }
    fn kvmalloc_array(&mut self, n: u64, elem_size: u64, _zero: bool) -> Option<u64> {
        self.kv_calls.push((n, elem_size));
        let a = self.next;
        self.next += n * elem_size;
        for b in &mut self.mem[a as usize..(a + n * elem_size) as usize] {
            *b = 0xAA;
        }
        Some(a)
    }
    fn write_u64(&mut self, addr: u64, val: u64) {
        let i = self.idx(addr);
        self.mem[i..i + 8].copy_from_slice(&val.to_le_bytes());
    }
    fn write_u32(&mut self, addr: u64, val: u32) {
        let i = self.idx(addr);
        self.mem[i..i + 4].copy_from_slice(&val.to_le_bytes());
    }
    fn read_u64(&self, addr: u64) -> u64 {
        let i = self.idx(addr);
        u64::from_le_bytes(self.mem[i..i + 8].try_into().unwrap())
    }
    fn read_u32(&self, addr: u64) -> u32 {
        let i = self.idx(addr);
        u32::from_le_bytes(self.mem[i..i + 4].try_into().unwrap())
    }
}

struct CollectLog(Vec<Vec<u8>>);
impl BootLog for CollectLog {
    fn pr_info(&mut self, line: &[u8]) {
        self.0.push(line.to_vec());
    }
}

#[test]
fn inet_window_prints_the_golden_nine_in_order() {
    let mut mem = FakeMem::new();
    let mut log = CollectLog(Vec::new());
    let mut v4 = af_inet::NetV4::new();
    af_inet::inet_init(&bi(), &mut log, &mut mem, &mut v4).expect("inet_init");
    let mut unix = af_unix::UnixBoot::default();
    let rc = af_unix::af_unix_init(&mut log, &mut v4.sock, &mut v4.protos, &mut unix);
    assert_eq!(rc, 0);
    let got: Vec<&[u8]> = log.0.iter().map(|l| l.as_slice()).collect();
    assert_eq!(got, golden_lines());
}

#[test]
fn inet_window_init_loops_wrote_the_live_spans() {
    let mut mem = FakeMem::new();
    let mut log = CollectLog(Vec::new());
    let mut v4 = af_inet::NetV4::new();
    af_inet::inet_init(&bi(), &mut log, &mut mem, &mut v4).unwrap();
    let h = &v4.hashinfo;

    // The table shapes (golden-pinned).
    assert_eq!(h.ehash_mask, 16384 - 1);
    assert_eq!(h.bhash_size, 16384);
    assert_eq!(h.lhash2_mask, 1024 - 1);
    assert_eq!(v4.udp_table.mask, 1024 - 1);
    assert_eq!(v4.idents.mask, 32768 - 1);
    assert_eq!(v4.tcp.sysctl_tcp_max_orphans, 8192);
    assert!(!h.pernet);

    // ehash: every INIT_HLIST_NULLS_HEAD(chain, i).
    for i in [0u64, 1, 4096, 16383] {
        let m = mem.read_u64(h.ehash + i * SIZEOF_INET_EHASH_BUCKET);
        assert_eq!(m, 1 | (i << 1), "ehash[{i}]");
    }
    // lhash2: nulls i + LISTENING_NULLS_BASE at +8, lock word at +0.
    for i in [0u64, 1, 1023] {
        let m = mem.read_u64(h.lhash2 + i * SIZEOF_INET_LISTEN_HASHBUCKET + 8);
        assert_eq!(m, 1 | ((i + LISTENING_NULLS_BASE) << 1), "lhash2[{i}]");
        assert_eq!(
            mem.read_u32(h.lhash2 + i * SIZEOF_INET_LISTEN_HASHBUCKET),
            0
        );
    }
    // bhash/bhash2: locks 0, chain.first 0.
    for i in [0u64, 8192, 16383] {
        let a = h.bhash + i * SIZEOF_INET_BIND_HASHBUCKET;
        assert_eq!((mem.read_u32(a), mem.read_u64(a + 8)), (0, 0), "bhash[{i}]");
        let a = h.bhash2 + i * SIZEOF_INET_BIND_HASHBUCKET;
        assert_eq!(
            (mem.read_u32(a), mem.read_u64(a + 8)),
            (0, 0),
            "bhash2[{i}]"
        );
    }
    // bhash2 is the SECOND half of the bind span.
    assert_eq!(h.bhash2, h.bhash + 16384 * SIZEOF_INET_BIND_HASHBUCKET);

    // ehash_locks (the kvmalloc leg).
    assert_eq!(h.ehash_locks_mask, 1024 - 1);
    assert_eq!(mem.kv_calls, vec![(1024, 4)]);
    for i in [0u64, 511, 1023] {
        assert_eq!(mem.read_u32(h.ehash_locks + i * 4), 0, "lock[{i}]");
    }

    // UDP: the three-array split of the 64B-slot span.
    let u = &v4.udp_table;
    assert_eq!(u.hash2, u.hash + (u.mask + 1) * SIZEOF_UDP_HSLOT);
    assert_eq!(u.hash4, u.hash2 + (u.mask + 1) * 32);
    for i in [0u64, 1, 1023] {
        assert_eq!(mem.read_u64(u.hash + i * 16), 0, "udp hash[{i}]");
        assert_eq!(mem.read_u32(u.hash + i * 16 + 8), 0);
        assert_eq!(mem.read_u32(u.hash + i * 16 + 12), 0);
        assert_eq!(mem.read_u64(u.hash2 + i * 32), 0, "udp hash2[{i}]");
        assert_eq!(mem.read_u32(u.hash2 + i * 32 + 16), 0, "hash4_cnt[{i}]");
        assert_eq!(
            mem.read_u64(u.hash4 + i * 16),
            1 | (i << 1),
            "udp hash4[{i}]"
        );
    }

    // IP idents: HASH_ZERO (no poisoning happened) + tstamps split.
    assert_eq!(v4.idents.tstamps, v4.idents.idents + 32768 * 4);
    assert_eq!(mem.read_u64(v4.idents.idents), 0);
    assert_eq!(mem.read_u32(v4.idents.idents + 32768 * 4), 0);
}

#[test]
fn registry_slots_and_list_orders() {
    let mut mem = FakeMem::new();
    let mut log = CollectLog(Vec::new());
    let mut v4 = af_inet::NetV4::new();
    af_inet::inet_init(&bi(), &mut log, &mut mem, &mut v4).unwrap();
    let mut unix = af_unix::UnixBoot::default();
    assert_eq!(
        af_unix::af_unix_init(&mut log, &mut v4.sock, &mut v4.protos, &mut unix),
        0
    );

    // net_families slots.
    assert_eq!(v4.sock.families[PF_INET as usize].unwrap().family, PF_INET);
    assert_eq!(
        v4.sock.families[PF_INET as usize].unwrap().tag,
        b"inet_family_ops"
    );
    assert_eq!(v4.sock.families[1].unwrap().tag, b"unix_family_ops");
    // EEXIST (and C prints again — faithful, socket.c:3352).
    let rc = v4.sock.sock_register(&mut log, &af_inet::INET_FAMILY_OPS);
    assert_eq!(rc, -17);
    assert_eq!(
        log.0.last().unwrap().as_slice(),
        b"NET: Registered PF_INET protocol family"
    );

    // inet_protos slots.
    assert_eq!(v4.inet_protos[1].unwrap().tag, b"icmp");
    assert_eq!(v4.inet_protos[2].unwrap().tag, b"igmp");
    assert_eq!(v4.inet_protos[6].unwrap().tag, b"tcp_protocol");
    assert_eq!(v4.inet_protos[17].unwrap().tag, b"udp_protocol");

    // proto_list (list_add HEAD order).
    let order: Vec<&[u8]> = v4.protos.entries[..v4.protos.n]
        .iter()
        .map(|p| p.unwrap().tag)
        .collect();
    assert_eq!(
        order,
        vec![
            b"unix_stream_proto".as_slice(),
            b"unix_dgram_proto".as_slice(),
            b"ping_prot".as_slice(),
            b"raw_prot".as_slice(),
            b"udp_prot".as_slice(),
            b"tcp_prot".as_slice(),
        ]
    );

    // inetsw lists (head inserts; dgram = [icmp, udp]).
    assert_eq!(v4.inetsw.lens[1], 1);
    assert_eq!(v4.inetsw.lists[1][0].unwrap().tag, b"tcp_protosw");
    assert_eq!(v4.inetsw.lens[2], 2);
    assert_eq!(v4.inetsw.lists[2][0].unwrap().tag, b"icmp_protosw");
    assert_eq!(v4.inetsw.lists[2][1].unwrap().tag, b"udp_protosw");
    assert_eq!(v4.inetsw.lists[3][0].unwrap().tag, b"raw_protosw");
}

#[test]
fn alloc_hash_branch_legs() {
    // VmallocNotModeled: a caller numentries forcing order > 10.
    let mut mem = FakeMem::new();
    let mut log = CollectLog(Vec::new());
    let e = alloc_large_system_hash(
        &bi(),
        &mut log,
        &mut mem,
        b"huge",
        8,
        0x8000_0000,
        0,
        0,
        None,
        None,
        0,
        0x8000_0000,
    );
    assert_eq!(e.unwrap_err(), HashAllocErr::VmallocNotModeled);

    // HASH_EARLY is explicit.
    let e = alloc_large_system_hash(
        &bi(),
        &mut log,
        &mut mem,
        b"early",
        8,
        1024,
        0,
        net_core::hash::HASH_EARLY,
        None,
        None,
        0,
        0,
    );
    assert_eq!(e.unwrap_err(), HashAllocErr::EarlyNotModeled);

    // OutOfMemory + the faithful --log2qty retry loop: the fake
    // allocator fails EVERY size; the attempts descend by halves
    // from the first try down to the one-page floor.
    let mut mem = FakeMem::new();
    mem.fail = true;
    let mut log = CollectLog(Vec::new());
    let e = alloc_large_system_hash(
        &bi(),
        &mut log,
        &mut mem,
        b"IP idents",
        8,
        0,
        16,
        0,
        None,
        None,
        2048,
        256 * 1024,
    );
    assert_eq!(e.unwrap_err(), HashAllocErr::OutOfMemory);
    // log2qty 15 (32768) -> sizes 262144, 131072, ..., 4096.
    let sizes: Vec<u64> = mem.pages_calls.iter().map(|c| c.0).collect();
    assert_eq!(sizes, (0..=6).map(|i| 262144 >> i).collect::<Vec<_>>());
    // Nothing printed on the failed path.
    assert!(log.0.iter().all(|l| !l.starts_with(b"IP idents")));

    // The adapt-scale leg (high_limit == 0) + the 1/16-of-memory
    // default max: with nr_all_pages 524157, bucketsize 8:
    // max = (524157*4096 >> 4)/8 = 16773024>>3? -> clamp check.
    let mut mem = FakeMem::new();
    let mut log = CollectLog(Vec::new());
    let mut shift = 0u32;
    let mut mask = 0u64;
    let t = alloc_large_system_hash(
        &bi(),
        &mut log,
        &mut mem,
        b"adapt",
        8,
        0,
        16,
        0,
        Some(&mut shift),
        Some(&mut mask),
        0,
        0,
    )
    .unwrap();
    // high_limit==0: the adapt loop scales 16 -> 19 (adapt
    // 16384,65536,262144 < 524288 -> 1048576 stops); numentries =
    // 524288 >> (19-12) = 4096; max = ((524157*4096)>>4)/8 =
    // 16772976 — no clamp; 4096 entries.
    assert_eq!(t.entries, 4096);
    assert_eq!(t.size, 32768);
    assert_eq!(t.order, 3);
    assert_eq!(mask, 4095);
    assert_eq!(
        log.0.last().unwrap().as_slice(),
        b"adapt hash table entries: 4096 (order: 3, 32768 bytes, linear)"
    );

    // The one-PAGE floor: 4-byte buckets, huge scale.
    let mut mem = FakeMem::new();
    let mut log = CollectLog(Vec::new());
    let t = alloc_large_system_hash(
        &bi(),
        &mut log,
        &mut mem,
        b"floor",
        4,
        0,
        40,
        0,
        None,
        None,
        0,
        1 << 30,
    )
    .unwrap();
    // 524288 << (12-40) saturates to 0 in C (shift >= width ⇒ 0),
    // the floor 4096/4 = 1024 kicks in.
    assert_eq!(t.entries, 1024);
    assert_eq!(t.size, 4096);
}

#[test]
fn zero_flag_only_for_hash_zero_sites() {
    // The window's ONLY HASH_ZERO site is IP idents: the alloc
    // calls carry (32768*8, true) first, the rest non-zero.
    let mut mem = FakeMem::new();
    let mut log = CollectLog(Vec::new());
    let mut v4 = af_inet::NetV4::new();
    af_inet::inet_init(&bi(), &mut log, &mut mem, &mut v4).unwrap();
    let zero_flags: Vec<(u64, bool)> = mem.pages_calls.clone();
    assert_eq!(zero_flags[0], (262144, true), "IP idents HASH_ZERO");
    assert!(zero_flags[1..].iter().all(|(_, z)| !*z));
    assert_eq!(
        zero_flags.iter().map(|(s, _)| *s).collect::<Vec<_>>(),
        vec![262144, 16384, 262144, 131072, 524288, 65536]
    );
}
