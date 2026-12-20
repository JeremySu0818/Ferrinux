# F.25c — the net protocol-family cluster (FINAL design)

Landed unit: `f25c-netfam` (maps/upstream-map.toml unit 86).
Golden witnesses: L356-L364 (nf_conntrack_irc deprecation,
XFRM netlink socket, PF_INET6, Segment Routing, In-situ OAM,
PF_PACKET, 9pnet, dns_resolver key type) after the i2c SPD
probe.

## 1. The C call chain (line-verified, 7.3.9)

Initcall order (link order, device_initcall level):

1. **nf_conntrack_irc** (`net/netfilter/nf_conntrack_irc.c:300`):
   `nf_conntrack_helper_deprecated("irc")` (pr_warn, two
   lines) + `nf_conntrack_helper_register`.
2. **XFRM** (`net/xfrm/xfrm_user.c:4688`): netlink socket
   creation + `printk(KERN_INFO "Initializing XFRM netlink
   socket")`.
3. **PF_INET6** (`net/ipv6/af_inet6.c` `inet6_init`):
   `sock_register(&inet6_family_ops)` → the `net_families`
   slot fill + `NET: Registered PF_INET6 protocol family`.
4. **Segment Routing** (`net/ipv6/seg6.c:528` `seg6_init`):
   seg6 FIB type registration + print.
5. **In-situ OAM** (`net/ipv6/ioam6.c:1041` `ioam_init`):
   ioam6 FIB type registration + print.
6. **PF_PACKET** (`net/packet/af_packet.c` `packet_init`):
   `sock_register(&packet_family_ops)`.
7. **9pnet** (`net/9p/mod.c:188` `p9_client_init`): 9P2000
   client registration + print.
8. **dns_resolver** (`net/dns_resolver/dns_key.c:348`):
   `register_key_type(&key_type_dns_resolver)` → `Key type
   dns_resolver registered`.

## 2. Implementation

- `rust/net/core` `families` module: `inet6_init` /
  `packet_init` (through the existing `SocketCore::sock_register`
  slot fill — the print re-earns from the real store),
  `xfrm_init` / `seg6_init` / `ioam_init` / `p9_client_init` /
  `dns_resolver_init` / `nf_ct_irc_init` (each performs its
  registration state transition and returns the print line(s)).
- Payload `f25c_net_families` after `f25b_cluster`: the eight
  inits in golden order (the PF_* ones through the F.12a
  `F12aBootLog` seam into the live `F12A_NET` SocketCore), with
  an endstate gate re-reading both family slots.

## 3. Honest absences (recorded)

- The XFRM netlink socket's message handling, the seg6/ioam
  FIB implementations, the packet socket runtime, the 9P
  client transport, the dns_resolver query path, and the irc
  conntrack helper's packet matching — none is exercised at
  boot; registration is the boot-visible surface.
- The `sched_clock: Marking stable` line (L367) belongs to a
  later timekeeping unit.

## 4. Harness impact: NONE

The cluster sits after the i2c SPD probe, outside every
checker window (verified: 8 window-checker runs +
compare_boot DIFF-PASS unchanged; identity diffs vs the
matrix-f25b baselines are permitted classes only).

## 5. Verification plan

- fmt clean; clippy exactly the 8 baseline payload sites + clean
  net-core; workspace tests.
- Spot boots (zero sentinels, reached-model, the nine lines in
  order): reg/flag × 4096 + 2048, reg × 512/256.
- compare_boot DIFF-PASS (m4096 + defconfig); 8 window-checker
  runs rc=0.
- Matrix f25c: 8 boots × {reg,flag} × {256,512,2048,4096},
  20 comparisons.
