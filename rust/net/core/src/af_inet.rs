// SPDX-License-Identifier: GPL-2.0-only
//! `net/ipv4/af_inet.c` boot orchestration (F.12a): the `inet_init`
//! leg order with this window's prints as the observable edges
//! (:2113-2240). MODELED: `proto_register` ×4 as registry-list
//! state (the sock.c:4265 slab legs are RECORDED — the socket-
//! creation era), `sock_register(&inet_family_ops)` (PF_INET line),
//! `inet_add_protocol` ×4 (the `inet_protos[protocol]` slots,
//! protocol.h:95), the `inetsw[]` INIT + the four
//! `inet_register_protosw` list_add inserts (:1948-1954,
//! af_inet.c:39-80's list_add-after-last-permanent semantics),
//! `ip_init → ip_rt_init` (IP idents line), `tcp_init` hash core
//! (four lines), `udp_init → udp_table_init` (UDP line).
//!
//! RECORDED silent legs (no golden edges; consumers are later
//! units): `raw_hashinfo_init`, `ip_static_sysctl_init`, `arp_init`,
//! `init_ipv4_mibs`, `raw_init`, `ping_init`, `icmp_init`, the udp
//! mem/lim state (`udp_init`'s `udp_mem` leg), `tcp_v4_init` et
//! al. (see tcp.rs docs).

use crate::hash::HashAllocErr;
use crate::inet_hashtables::InetHashinfo;
use crate::route::{ip_rt_init, IpIdents};
use crate::socket::{NetProtoFamily, SocketCore};
use crate::tcp::{tcp_init_hash, TcpBoot};
use crate::udp::{udp_table_init, UdpTable};
use crate::{BootInfo, BootLog, BootMem};

/// `MAX_INET_PROTOS` (include/net/protocol.h:34).
pub const MAX_INET_PROTOS: usize = 256;
/// `SOCK_MAX` (include/linux/net.h).
pub const SOCK_MAX: usize = 12;
/// IPPROTO_* (uapi/linux/in.h).
pub const IPPROTO_ICMP: usize = 1;
pub const IPPROTO_IGMP: usize = 2;
pub const IPPROTO_TCP: usize = 6;
pub const IPPROTO_UDP: usize = 17;
pub const IPPROTO_RAW: usize = 255;

/// The `static struct net_proto_family inet_family_ops`
/// (af_inet.c:2088). The payload compares slot identity.
pub static INET_FAMILY_OPS: NetProtoFamily = NetProtoFamily {
    family: crate::socket::PF_INET,
    tag: b"inet_family_ops",
};

/// A `struct net_protocol` slot identity (icmp/igmp/udp/tcp).
pub struct NetProtocol {
    pub tag: &'static [u8],
}
pub static ICMP_PROTOCOL: NetProtocol = NetProtocol { tag: b"icmp" };
pub static IGMP_PROTOCOL: NetProtocol = NetProtocol { tag: b"igmp" };
pub static UDP_PROTOCOL: NetProtocol = NetProtocol {
    tag: b"udp_protocol",
};
pub static TCP_PROTOCOL: NetProtocol = NetProtocol {
    tag: b"tcp_protocol",
};

/// A `struct proto` identity (tcp/udp/raw/ping protos).
pub struct Proto {
    pub tag: &'static [u8],
}
pub static TCP_PROT: Proto = Proto { tag: b"tcp_prot" };
pub static UDP_PROT: Proto = Proto { tag: b"udp_prot" };
pub static RAW_PROT: Proto = Proto { tag: b"raw_prot" };
pub static PING_PROT: Proto = Proto { tag: b"ping_prot" };

/// A `struct inet_protosw` identity (inetsw_array's four members,
/// af_inet.c inetsw_array order).
pub struct InetProtosw {
    pub tag: &'static [u8],
    pub sock_type: usize,
    pub protocol: usize,
}
pub static INETSWS: [InetProtosw; 4] = [
    InetProtosw {
        tag: b"tcp_protosw",
        sock_type: 1,
        protocol: IPPROTO_TCP,
    },
    InetProtosw {
        tag: b"udp_protosw",
        sock_type: 2,
        protocol: IPPROTO_UDP,
    },
    InetProtosw {
        tag: b"icmp_protosw",
        sock_type: 2,
        protocol: IPPROTO_ICMP,
    },
    InetProtosw {
        tag: b"raw_protosw",
        sock_type: 3,
        protocol: IPPROTO_RAW,
    },
];
/// SOCK_STREAM=1, SOCK_DGRAM=2, SOCK_RAW=3 (uapi asm-generic).
pub const SOCK_STREAM: usize = 1;
pub const SOCK_DGRAM: usize = 2;

/// The `proto_list` (net/core/sock.c's list, registration order).
#[derive(Default)]
pub struct ProtoList {
    pub entries: [Option<&'static Proto>; 16],
    pub n: usize,
}

impl ProtoList {
    /// `proto_register(prot, 1)` (sock.c:4265) — the modeled core:
    /// the `list_add(&prot->node, &proto_list)` HEAD insert (the
    /// slab + req/tw legs: RECORDED absences).
    pub fn proto_register(&mut self, prot: &'static Proto) {
        // list_add inserts at the head: shift right.
        let mut i = self.n;
        while i > 0 {
            self.entries[i] = self.entries[i - 1];
            i -= 1;
        }
        self.entries[0] = Some(prot);
        self.n += 1;
    }
}

/// The `static struct list_head inetsw[SOCK_MAX]` lists as fixed
/// ordered arrays (`inet_register_protosw`: the new entry goes
/// AFTER the permanent prefix — none here ⇒ a head insert).
#[derive(Default)]
pub struct Inetsw {
    pub lists: [[Option<&'static InetProtosw>; 8]; SOCK_MAX],
    pub lens: [usize; SOCK_MAX],
}

impl Inetsw {
    pub fn inet_register_protosw(&mut self, p: &'static InetProtosw) {
        if p.sock_type >= SOCK_MAX {
            return; // out_illegal pr_err — absent from the golden.
        }
        let n = &mut self.lens[p.sock_type];
        let mut i = *n;
        while i > 0 {
            self.lists[p.sock_type][i] = self.lists[p.sock_type][i - 1];
            i -= 1;
        }
        self.lists[p.sock_type][0] = Some(p);
        *n += 1;
    }
}

/// Everything the `inet_init` window fills (the gate source).
pub struct NetV4 {
    pub sock: SocketCore,
    pub protos: ProtoList,
    pub inet_protos: [Option<&'static NetProtocol>; MAX_INET_PROTOS],
    pub inetsw: Inetsw,
    pub hashinfo: InetHashinfo,
    pub tcp: TcpBoot,
    pub udp_table: UdpTable,
    pub idents: IpIdents,
}

impl Default for NetV4 {
    fn default() -> Self {
        Self::new()
    }
}

impl NetV4 {
    pub const fn new() -> Self {
        Self {
            sock: SocketCore::new(),
            protos: ProtoList {
                entries: [None; 16],
                n: 0,
            },
            inet_protos: [None; MAX_INET_PROTOS],
            inetsw: Inetsw {
                lists: [[None; 8]; SOCK_MAX],
                lens: [0; SOCK_MAX],
            },
            hashinfo: InetHashinfo {
                lhash2: 0,
                lhash2_mask: 0,
                table_perturb: 0,
                ehash: 0,
                ehash_mask: 0,
                ehash_locks: 0,
                ehash_locks_mask: 0,
                bhash: 0,
                bhash_size: 0,
                bhash2: 0,
                pernet: false,
            },
            tcp: TcpBoot {
                sysctl_tcp_max_orphans: 0,
            },
            udp_table: UdpTable {
                hash: 0,
                hash2: 0,
                hash4: 0,
                mask: 0,
                log: 0,
            },
            idents: IpIdents {
                idents: 0,
                tstamps: 0,
                mask: 0,
            },
        }
    }
}

/// `inet_add_protocol` (af_inet.c:1673-ish): the
/// `inet_protos[protocol]` slot fill (the `!= NULL → -EBUSY` leg
/// kept faithful).
fn inet_add_protocol(v4: &mut NetV4, prot: &'static NetProtocol, protocol: usize) -> i32 {
    if protocol >= MAX_INET_PROTOS {
        return -2; // -ENOENT
    }
    if v4.inet_protos[protocol].is_some() {
        return -16; // -EBUSY
    }
    v4.inet_protos[protocol] = Some(prot);
    0
}

/// `inet_init` (af_inet.c:2113) — the modeled leg order. Emits
/// exactly the golden window's eight PF_INET..UDP lines.
pub fn inet_init(
    bi: &BootInfo,
    log: &mut dyn BootLog,
    mem: &mut dyn BootMem,
    v4: &mut NetV4,
) -> Result<(), HashAllocErr> {
    // raw_hashinfo_init(&raw_v4_hashinfo) — recorded silent leg.
    // :2122-2134 proto_register ×4 (registry list; slab legs
    // recorded).
    v4.protos.proto_register(&TCP_PROT);
    v4.protos.proto_register(&UDP_PROT);
    v4.protos.proto_register(&RAW_PROT);
    v4.protos.proto_register(&PING_PROT);

    // :2143 sock_register — the PF_INET line (from the real slot
    // fill in socket.rs).
    let err = v4.sock.sock_register(log, &INET_FAMILY_OPS);
    if err != 0 {
        return Err(HashAllocErr::OutOfMemory); // payload-gated EEXIST
    }
    // ip_static_sysctl_init — recorded.

    // inet_add_protocol ×4 (:2152-2178).
    if inet_add_protocol(v4, &ICMP_PROTOCOL, IPPROTO_ICMP) != 0
        || inet_add_protocol(v4, &UDP_PROTOCOL, IPPROTO_UDP) != 0
        || inet_add_protocol(v4, &TCP_PROTOCOL, IPPROTO_TCP) != 0
        || inet_add_protocol(v4, &IGMP_PROTOCOL, IPPROTO_IGMP) != 0
    {
        // pr_crit lines the golden lacks — loud upstream (the
        // payload maps to its sentinel via the Err below).
        return Err(HashAllocErr::OutOfMemory);
    }

    // :2183-2187 inetsw INITs (arrays start empty) + the four
    // inet_register_protosw.
    for p in &INETSWS {
        v4.inetsw.inet_register_protosw(p);
    }

    // arp_init — recorded silent leg.
    // ip_init() → ip_rt_init (route.c:3772) — the IP idents line.
    ip_rt_init(bi, log, mem, &mut v4.idents)?;
    // init_ipv4_mibs — recorded.

    // tcp_init (:5318 hash core — four lines).
    tcp_init_hash(bi, log, mem, &mut v4.hashinfo, &mut v4.tcp)?;

    // udp_init → udp_table_init — the UDP line.
    udp_table_init(bi, log, mem, &mut v4.udp_table)?;

    // raw_init / ping_init / icmp_init / ip_mr_init — recorded.
    Ok(())
}
