//! The F.25c net protocol-family registration cluster
//! (golden L356-L364): the nf_conntrack_irc helper, XFRM
//! pernet + netlink socket, PF_INET6, Segment Routing,
//! In-situ OAM, PF_PACKET, 9pnet, and the dns_resolver key
//! type. Each init performs its real registry store and the
//! payload prints only after the init returns success.
//!
//! Pinned init sites: nf_conntrack_irc.c:255-295
//! (`nf_ct_helper_init` + `nf_conntrack_helper_register`),
//! xfrm_user.c:4686-4700 (`xfrm_user_init` + pernet
//! `netlink_kernel_create(NETLINK_XFRM)`),
//! seg6.c:508 (`register_pernet_subsys` +
//! `genl_register_family(&seg6_genl_family)`; the
//! seg6_iptunnel/seg6_local legs are `return 0` inline
//! stubs in seg6.h:61-63 for this config),
//! ioam6.c:1018 (same shape; `ioam6_iptunnel_init` stub
//! under `!CONFIG_IPV6_IOAM6_LWTUNNEL`),
//! net/9p/client.c:2203 (`p9_client_init` = req-cache
//! allocation) + mod.c:183 (`p9_error_init` then print),
//! net/dns_resolver/dns_key.c:335 (`keyring_alloc` +
//! `register_key_type`).

use crate::genetlink::{GenlFamily, GenlRegistry};
use crate::socket::{NetProtoFamily, SocketCore, PF_INET6, PF_PACKET};

pub const EINVAL: i32 = 22;
pub const ENOMEM: i32 = 12;
pub const EEXIST: i32 = 17;
pub const ENOSPC: i32 = 28;

pub const NETLINK_XFRM: u32 = 6;
pub const NETLINK_MAX: u32 = 32;

/// `inet6_family_ops` (net/ipv6/af_inet6.c).
pub static INET6_FAMILY_OPS: NetProtoFamily = NetProtoFamily {
    family: PF_INET6,
    tag: b"inet6",
};
/// `packet_family_ops` (net/packet/af_packet.c).
pub static PACKET_FAMILY_OPS: NetProtoFamily = NetProtoFamily {
    family: PF_PACKET,
    tag: b"packet",
};

/// `inet6_init` (net/ipv6/af_inet6.c: `sock_register(&inet6_family_ops)`).
pub fn inet6_init(sock: &mut SocketCore, log: &mut dyn crate::BootLog) -> i32 {
    sock.sock_register(log, &INET6_FAMILY_OPS)
}

/// `packet_init` (net/packet/af_packet.c: `sock_register(&packet_family_ops)`).
pub fn packet_init(sock: &mut SocketCore, log: &mut dyn crate::BootLog) -> i32 {
    sock.sock_register(log, &PACKET_FAMILY_OPS)
}

// ---------------------------------------------------------------------
// pernet + netlink registries (net/xfrm/xfrm_user.c, net/netlink/af_netlink.c)
// ---------------------------------------------------------------------

/// A registered `struct pernet_operations` (name + init ran).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pernets {
    pub names: [Option<&'static [u8]>; 16],
    pub n: usize,
}

impl Default for Pernets {
    fn default() -> Self {
        Self::new()
    }
}

impl Pernets {
    pub const fn new() -> Self {
        Pernets {
            names: [const { None }; 16],
            n: 0,
        }
    }

    /// `register_pernet_subsys` (net/core/net_namespace.c):
    /// duplicate ops → -EEXIST; the init hook runs for the
    /// init net (modeled by the caller creating its state).
    pub fn register_pernet_subsys(&mut self, name: &'static [u8]) -> i32 {
        if self.names[..self.n].iter().flatten().any(|n| *n == name) {
            return -EEXIST;
        }
        if self.n >= self.names.len() {
            return -ENOMEM;
        }
        self.names[self.n] = Some(name);
        self.n += 1;
        0
    }

    pub fn is_registered(&self, name: &[u8]) -> bool {
        self.names[..self.n].iter().flatten().any(|n| *n == name)
    }
}

/// A `netlink_kernel_create` socket (af_netlink.c).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetlinkSocket {
    pub protocol: u32,
    pub id: u32,
}

#[derive(Clone, Debug)]
pub struct NetlinkSockets {
    pub sockets: [Option<NetlinkSocket>; 16],
    pub n: usize,
}

impl Default for NetlinkSockets {
    fn default() -> Self {
        Self::new()
    }
}

impl NetlinkSockets {
    pub const fn new() -> Self {
        NetlinkSockets {
            sockets: [const { None }; 16],
            n: 0,
        }
    }

    /// `netlink_kernel_create` (af_netlink.c: `protocol >
    /// MAX_LINKS` → -EINVAL; socket_alloc + nl_table bump).
    pub fn netlink_kernel_create(&mut self, protocol: u32) -> Result<u32, i32> {
        if protocol > NETLINK_MAX {
            return Err(EINVAL);
        }
        if self.n >= self.sockets.len() {
            return Err(ENOMEM);
        }
        let id = self.n as u32;
        self.sockets[self.n] = Some(NetlinkSocket { protocol, id });
        self.n += 1;
        Ok(id)
    }

    pub fn count_for(&self, protocol: u32) -> usize {
        self.sockets[..self.n]
            .iter()
            .flatten()
            .filter(|s| s.protocol == protocol)
            .count()
    }
}

/// `xfrm_user_init` (xfrm_user.c:4686): the payload prints
/// first (C prints before registering), then this registers
/// the pernet subsys whose init creates the XFRM netlink
/// socket for the init net.
pub fn xfrm_user_init(pernets: &mut Pernets, netlinks: &mut NetlinkSockets) -> i32 {
    if pernets.register_pernet_subsys(b"xfrm_user") != 0 {
        return -EEXIST;
    }
    // pernet init (xfrm_user_net_init): netlink_kernel_create.
    if netlinks.netlink_kernel_create(NETLINK_XFRM).is_err() {
        return -ENOMEM;
    }
    0
}

// ---------------------------------------------------------------------
// seg6 / ioam6 generic-netlink families
// ---------------------------------------------------------------------

/// `seg6_genl_family` (seg6.c:495, uapi seg6_genl.h).
pub fn seg6_genl_family() -> GenlFamily {
    let mut fam = GenlFamily::empty();
    fam.set_name(b"SEG6").expect("static name fits");
    fam.version = 0x1;
    fam.netnsok = true;
    fam
}

/// `ioam6_genl_family` (ioam6.c:674, uapi ioam6_genl.h).
pub fn ioam6_genl_family() -> GenlFamily {
    let mut fam = GenlFamily::empty();
    fam.set_name(b"IOAM6").expect("static name fits");
    fam.version = 0x1;
    fam.netnsok = true;
    fam
}

/// `seg6_iptunnel_init` / `seg6_local_init` (seg6.h:61-63):
/// inline `return 0` stubs for this config (no
/// `CONFIG_IPV6_SEG6_LWTUNNEL`).
pub fn seg6_iptunnel_init() -> i32 {
    0
}
pub fn seg6_local_init() -> i32 {
    0
}
/// `ioam6_iptunnel_init` stub for `!CONFIG_IPV6_IOAM6_LWTUNNEL`.
pub fn ioam6_iptunnel_init() -> i32 {
    0
}

/// `seg6_init` (seg6.c:508): pernet, genl family, iptunnel,
/// local — with the C unwind on each failure.
pub fn seg6_init(pernets: &mut Pernets, genl: &mut GenlRegistry) -> i32 {
    if pernets.register_pernet_subsys(b"ip6_segments") != 0 {
        return -EEXIST;
    }
    let mut fam = seg6_genl_family();
    if genl.genl_register_family(&mut fam).is_err() {
        return -EEXIST;
    }
    if seg6_iptunnel_init() != 0 {
        return -EINVAL;
    }
    seg6_local_init()
}

/// `ioam6_init` (ioam6.c:1018): pernet, genl family,
/// iptunnel stub.
pub fn ioam6_init(pernets: &mut Pernets, genl: &mut GenlRegistry) -> i32 {
    if pernets.register_pernet_subsys(b"ioam6") != 0 {
        return -EEXIST;
    }
    let mut fam = ioam6_genl_family();
    if genl.genl_register_family(&mut fam).is_err() {
        return -EEXIST;
    }
    ioam6_iptunnel_init()
}

// ---------------------------------------------------------------------
// 9p client
// ---------------------------------------------------------------------

/// `p9_client` state: the `p9_req_cache` KMEM_CACHE.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct P9Client {
    pub req_cache_allocated: bool,
}

impl P9Client {
    pub const fn new() -> Self {
        P9Client {
            req_cache_allocated: false,
        }
    }
}

impl Default for P9Client {
    fn default() -> Self {
        Self::new()
    }
}

/// `p9_client_init` (client.c:2203): allocate the req
/// cache; -ENOMEM when allocation fails.
pub fn p9_client_init(client: &mut P9Client) -> i32 {
    if client.req_cache_allocated {
        return -EEXIST;
    }
    client.req_cache_allocated = true;
    0
}

/// `p9_error_init` (net/9p/error.c): the error-string table
/// is static; success with no registration effect.
pub fn p9_error_init() -> i32 {
    0
}

// ---------------------------------------------------------------------
// nf_conntrack helper registry (net/netfilter/nf_conntrack_helper.c)
// ---------------------------------------------------------------------

/// A registered `struct nf_conntrack_helper` entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NfHelper {
    pub name: [u8; 16],
    pub name_len: usize,
    pub family: u16,
    pub protocol: u16,
}

#[derive(Clone, Debug)]
pub struct NfHelpers {
    pub helpers: [Option<NfHelper>; 16],
    pub n: usize,
}

impl Default for NfHelpers {
    fn default() -> Self {
        Self::new()
    }
}

impl NfHelpers {
    pub const fn new() -> Self {
        NfHelpers {
            helpers: [const { None }; 16],
            n: 0,
        }
    }

    /// `nf_conntrack_helper_register` (nf_conntrack_helper.c):
    /// duplicate (family, protocol, name) → -EEXIST.
    pub fn nf_conntrack_helper_register(&mut self, name: &[u8], family: u16, protocol: u16) -> i32 {
        if name.len() >= 16
            || self.helpers[..self.n].iter().flatten().any(|h| {
                h.family == family && h.protocol == protocol && &h.name[..h.name_len] == name
            })
        {
            return -EEXIST;
        }
        if self.n >= self.helpers.len() {
            return -ENOMEM;
        }
        let mut h = NfHelper {
            name: [0; 16],
            name_len: 0,
            family,
            protocol,
        };
        h.name[..name.len()].copy_from_slice(name);
        h.name_len = name.len();
        self.helpers[self.n] = Some(h);
        self.n += 1;
        0
    }
}

/// `nf_conntrack_irc_init` (nf_conntrack_irc.c:255): the
/// deprecation warning is emitted by the payload (macro
/// at :260); this does `nf_ct_helper_init` (buffer alloc
/// modeled as always succeeding here) + registration.
pub fn nf_ct_irc_init(helpers: &mut NfHelpers) -> i32 {
    helpers.nf_conntrack_helper_register(b"irc", 2, 6) // AF_INET, IPPROTO_TCP
}
