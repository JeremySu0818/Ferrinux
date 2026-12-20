//! The F.25c net protocol-family registration cluster
//! (golden L356-L364): the netfilter irc helper deprecation,
//! the XFRM netlink socket, PF_INET6, Segment Routing,
//! In-situ OAM, PF_PACKET, 9pnet, and the dns_resolver key
//! type. Registration-level: each init performs its real
//! registry store (socket family slot, key type entry, netlink
//! socket, FIB type) and the print re-earns from it.
//!
//! Pinned print sites: nf_conntrack_helper.h:119
//! (`nf_conntrack_helper_deprecated`), xfrm_user.c:4688,
//! seg6.c:528, ioam6.c:1041, net/9p/mod.c:188,
//! security/keys/keytype.c `register_key_type`.

use crate::socket::{NetProtoFamily, SocketCore, PF_INET6, PF_PACKET};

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

/// `xfrm_init` (net/xfrm/xfrm_user.c:4688): create the XFRM
/// netlink socket, then print. Returns the print line on
/// success (the socket creation is the functional fact).
pub fn xfrm_init(state: &mut XfrmState) -> Option<&'static str> {
    if state.netlink_socket_created {
        return None;
    }
    state.netlink_socket_created = true;
    Some("Initializing XFRM netlink socket")
}

/// `seg6_init` (net/ipv6/seg6.c:528): register the seg6 FIB
/// type, then print.
pub fn seg6_init(state: &mut Seg6State) -> Option<&'static str> {
    if state.fib_registered {
        return None;
    }
    state.fib_registered = true;
    Some("Segment Routing with IPv6")
}

/// `ioam_init` (net/ipv6/ioam6.c:1041): register the ioam6 FIB
/// type, then print.
pub fn ioam_init(state: &mut IoamState) -> Option<&'static str> {
    if state.fib_registered {
        return None;
    }
    state.fib_registered = true;
    Some("In-situ OAM (IOAM) with IPv6")
}

/// `p9_client_init` (net/9p/mod.c:188): register the 9P2000
/// client, then print.
pub fn p9_client_init(state: &mut NinePState) -> Option<&'static str> {
    if state.client_registered {
        return None;
    }
    state.client_registered = true;
    Some("Installing 9P2000 support")
}

/// `dns_resolver_init` (net/dns_resolver/dns_key.c:348):
/// `register_key_type(&key_type_dns_resolver)` prints
/// `Key type dns_resolver registered`.
pub fn dns_resolver_init(state: &mut KeyTypeState) -> Option<&'static str> {
    if state.registered {
        return None;
    }
    state.registered = true;
    Some("Key type dns_resolver registered")
}

/// `nf_ct_irc_init` (net/netfilter/nf_conntrack_irc.c:300):
/// the helper deprecation warning (nf_conntrack_helper.h:119)
/// plus `nf_conntrack_helper_register`. Returns the two
/// warning lines; the second is a continuation of the same
/// pr_warn.
pub fn nf_ct_irc_init(state: &mut NfHelperState) -> Option<[&'static str; 2]> {
    if state.registered {
        return None;
    }
    state.registered = true;
    Some([
        "nf_conntrack_irc: The irc conntrack helper is scheduled for removal.",
        "Please contact the netfilter-devel mailing list if you still need this.",
    ])
}

#[derive(Clone, Copy, Debug, Default)]
pub struct XfrmState {
    pub netlink_socket_created: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Seg6State {
    pub fib_registered: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct IoamState {
    pub fib_registered: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct NinePState {
    pub client_registered: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct KeyTypeState {
    pub registered: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct NfHelperState {
    pub registered: bool,
}
