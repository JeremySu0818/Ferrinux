# F.25c — the net protocol-family cluster (evidence)

Unit id `f25c-netfam` (maps/upstream-map.toml unit 86). Design:
`docs/design/f25c-netfam.md`. Image `87e627bb…`.

## What landed

The golden L356-L364 cluster is FUNCTIONAL, in order:

- `rust/net/core` `families` module: `inet6_init` /
  `packet_init` (through the existing `SocketCore::sock_register`
  slot fill) + `xfrm_init` / `seg6_init` / `ioam_init` /
  `p9_client_init` / `dns_resolver_init` / `nf_ct_irc_init`
  (each performs its registration state transition).
- Payload `f25c_net_families` after `f25b_cluster`: the eight
  inits in golden order through the F.12a `F12aBootLog` seam
  into the live `F12A_NET` SocketCore, with an endstate gate
  re-reading both family slots.

## Functional witnesses (this run)

- m4096 reg boot: all nine lines byte-identical to the golden
  (irc deprecation ×2, XFRM, PF_INET6, SR, IOAM, PF_PACKET,
  9pnet, dns_resolver), zero sentinels, reached-model.
- All six spot boots: the cluster present, zero sentinels.
- compare_boot DIFF-PASS ×2; 8 window-checker runs rc=0 (no
  harness change); identity diffs vs the matrix-f25b
  baselines = permitted classes only.
- Matrix: label **f25c pass=20 fail=0 (of 20)** on image
  `87e627bb…` (`/tmp/opencode/matrix-f25c/`; all 8 boots
  reached-model on first attempt).

## Files

- `f25c-{reg,flag}{4096,2048}.log`, `f25c-reg{512,256}.log` —
  spot boots (flag = bare `ferrinux.meminfo`).
- `f25c-cmp-4096-compare_boot.txt`,
  `f25c-cmp-2048-compare_boot.txt` — DIFF-PASS ×2.
- `f25c-cmp-{4096,2048}-check_{meminfo,zonemap,rcu_window,cmdline_logbuf}.txt`
  — 8 window-checker runs rc=0.
- `f25c-reg{256,512}-identity.diff` — vs the matrix-f25b
  baselines, permitted classes only.

## Honest absences

The XFRM netlink handling, seg6/ioam FIB implementations,
packet socket runtime, 9P client transport, dns_resolver
query path, and irc helper matching — none is exercised at
boot; registration is the boot-visible surface.
