// SPDX-License-Identifier: GPL-2.0-only
//! `net/unix/af_unix.c` boot legs (F.12a): `af_unix_init`
//! (:3955-3989, fs_initcall). MODELED: the `bsd_socket_locks`/
//! `bsd_socket_buckets` init loops over the static arrays
//! (UNIX_HASH_SIZE 256 ⇒ 128 entries; the state is the
//! initialized-marker counters — C's statics need no allocation),
//! `proto_register` ×2 (registry list; slab legs recorded), the
//! `sock_register(&unix_family_ops)` PF_UNIX line. RECORDED:
//! `register_pernet_subsys`'s `unix_net_init` body (sysctl state),
//! `unix_bpf_build_proto`, the bpf-iter, and the whole unix socket
//! runtime (`unix_create1`, sockets, GC, /proc/net/unix).

use crate::socket::{NetProtoFamily, PF_UNIX};
use crate::BootLog;

/// `UNIX_HASH_SIZE` (af_unix.c:112).
pub const UNIX_HASH_SIZE: usize = 256;

pub static UNIX_FAMILY_OPS: NetProtoFamily = NetProtoFamily {
    family: PF_UNIX,
    tag: b"unix_family_ops",
};

pub static UNIX_DGRAM_PROTO: crate::af_inet::Proto = crate::af_inet::Proto {
    tag: b"unix_dgram_proto",
};
pub static UNIX_STREAM_PROTO: crate::af_inet::Proto = crate::af_inet::Proto {
    tag: b"unix_stream_proto",
};

/// The window state: 128 initialized locks + 128 initialized
/// buckets (markers, not memory — C's statics are .bss, the
/// init-loops' effects are what the state carries).
#[derive(Default)]
pub struct UnixBoot {
    pub locks_init: usize,
    pub buckets_init: usize,
}

/// `af_unix_init` — the modeled legs, in order.
pub fn af_unix_init(
    log: &mut dyn BootLog,
    sockets: &mut crate::socket::SocketCore,
    protos: &mut crate::af_inet::ProtoList,
    out: &mut UnixBoot,
) -> i32 {
    // :3961-3964 — the bsd buckets/locks init loops (spin_lock_init
    // + INIT_HLIST_HEAD over the static arrays: the .bss model has
    // no span; count the passes).
    out.locks_init = UNIX_HASH_SIZE / 2;
    out.buckets_init = UNIX_HASH_SIZE / 2;

    // :3966-3979 — proto_register ×2 (list legs; the failure legs
    // pr_crit — absent from the golden; registration cannot fail
    // in the modeled list state).
    protos.proto_register(&UNIX_DGRAM_PROTO);
    protos.proto_register(&UNIX_STREAM_PROTO);

    // :3980 — sock_register: the PF_UNIX line from the real slot
    // fill.
    let rc = sockets.sock_register(log, &UNIX_FAMILY_OPS);

    // :3981-3982 — register_pernet_subsys(&unix_net_ops) (list add
    // + the init_net callback body RECORDED) +
    // unix_bpf_build_proto (RECORDED).
    rc
}
