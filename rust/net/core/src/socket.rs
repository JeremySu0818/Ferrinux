// SPDX-License-Identifier: GPL-2.0-only
//! `net/socket.c` boot-era registry: `net_families[]` +
//! `sock_register` (:3330-3355, the SOLE producer of the golden
//! "NET: Registered %s protocol family" lines) + the
//! `pf_family_names[]` table (:176-223) + `NPROTO`
//! (include/uapi/linux/net.h:25 = AF_MAX = 46).
//!
//! The slot fill is the functional fact behind each print: the
//! print fires only on the success path after the real
//! `net_families[ops->family] = ops` store (the C print is below
//! the spinlock section and also fires on the EEXIST leg — kept
//! faithful). The `sock_create` RUNTIME is a later unit (recorded).

/// `NPROTO` (uapi net.h:25).
pub const NPROTO: usize = 46;

/// The PF ids this window registers (include/linux/socket.h).
pub const PF_UNSPEC: u32 = 0;
pub const PF_UNIX: u32 = 1;
pub const PF_INET: u32 = 2;
pub const PF_INET6: u32 = 10;
/// `PF_PACKET` (include/linux/socket.h).
pub const PF_PACKET: u32 = 17;

/// asm-generic/errno.h: EEXIST 17, ENOBUFS 105.
pub const EEXIST: i32 = 17;
pub const ENOBUFS: i32 = 105;

/// The `struct net_proto_family` (include/linux/net.h) as the boot
/// era needs it: the family id (the slot key) + an identity tag
/// for the gates (the C sites are the statics `inet_family_ops` /
/// `unix_family_ops`; the payload's gate compares slot identity).
pub struct NetProtoFamily {
    pub family: u32,
    /// Gate identity ("inet"/"unix").
    pub tag: &'static [u8],
}

/// `static const char * const pf_family_names[]` (socket.c:176-223).
pub fn pf_family_name(family: u32) -> Option<&'static [u8]> {
    Some(match family {
        PF_UNSPEC => b"PF_UNSPEC",
        PF_UNIX => b"PF_UNIX/PF_LOCAL",
        PF_INET => b"PF_INET",
        3 => b"PF_AX25",
        4 => b"PF_IPX",
        5 => b"PF_APPLETALK",
        6 => b"PF_NETROM",
        7 => b"PF_BRIDGE",
        8 => b"PF_ATMPVC",
        9 => b"PF_X25",
        PF_INET6 => b"PF_INET6",
        11 => b"PF_ROSE",
        12 => b"PF_DECnet",
        13 => b"PF_NETBEUI",
        14 => b"PF_SECURITY",
        15 => b"PF_KEY",
        16 => b"PF_NETLINK/PF_ROUTE",
        17 => b"PF_PACKET",
        18 => b"PF_ASH",
        19 => b"PF_ECONET",
        20 => b"PF_ATMSVC",
        21 => b"PF_RDS",
        22 => b"PF_SNA",
        23 => b"PF_IRDA",
        24 => b"PF_PPPOX",
        25 => b"PF_WANPIPE",
        26 => b"PF_LLC",
        27 => b"PF_IB",
        28 => b"PF_MPLS",
        29 => b"PF_CAN",
        30 => b"PF_TIPC",
        31 => b"PF_BLUETOOTH",
        32 => b"PF_IUCV",
        33 => b"PF_RXRPC",
        34 => b"PF_ISDN",
        35 => b"PF_PHONET",
        36 => b"PF_IEEE802154",
        37 => b"PF_CAIF",
        38 => b"PF_ALG",
        39 => b"PF_NFC",
        40 => b"PF_VSOCK",
        41 => b"PF_KCM",
        42 => b"PF_QIPCRTR",
        43 => b"PF_SMC",
        44 => b"PF_XDP",
        45 => b"PF_MCTP",
        _ => return None,
    })
}

/// The `static DEFINE_SPINLOCK(net_family_lock)` +
/// `static const struct net_proto_family __rcu
/// *net_families[NPROTO]` (socket.c:228-229).
pub struct SocketCore {
    pub families: [Option<&'static NetProtoFamily>; NPROTO],
}

impl Default for SocketCore {
    fn default() -> Self {
        Self::new()
    }
}

impl SocketCore {
    pub const fn new() -> Self {
        Self {
            families: [None; NPROTO],
        }
    }

    /// `sock_register` (socket.c:3330): the family<NPROTO gate
    /// (-ENOBUFS), the EEXIST leg, the real slot fill, then the
    /// `pr_info` (line emitted from the SUCCESS state — the C
    /// print is unconditional after the section; a duplicate would
    /// print the name again, modeled identically).
    pub fn sock_register(
        &mut self,
        log: &mut dyn crate::BootLog,
        ops: &'static NetProtoFamily,
    ) -> i32 {
        if ops.family >= NPROTO as u32 {
            // pr_crit("protocol %d >= NPROTO(%d)") — absent from
            // the golden family; a registered family beyond 46 is
            // out of model (the payload fails loud on the Err
            // return).
            return -ENOBUFS;
        }
        let err = if self.families[ops.family as usize].is_some() {
            -EEXIST
        } else {
            self.families[ops.family as usize] = Some(ops);
            0
        };
        if let Some(name) = pf_family_name(ops.family) {
            let mut buf = [0u8; 96];
            let head = b"NET: Registered ";
            buf[0..head.len()].copy_from_slice(head);
            let mut n = head.len();
            buf[n..n + name.len()].copy_from_slice(name);
            n += name.len();
            let tail = b" protocol family";
            buf[n..n + tail.len()].copy_from_slice(tail);
            n += tail.len();
            log.pr_info(&buf[..n]);
        }
        err
    }
}
