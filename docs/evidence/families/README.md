# F.25c family registrations (evidence)

Unit id `families` (recurrence-audit queue item 6).
Image `414ce28d…` (`dist/build-record-families.json`).

## What landed

The Boolean-flag legs are FUNCTIONAL registries:

- `net/core` families: `Pernets` (register_pernet_subsys,
  duplicate → -EEXIST) + `NetlinkSockets`
  (netlink_kernel_create; xfrm pernet init creates the
  NETLINK_XFRM socket); `seg6_init`/`ioam6_init` register
  pernet subsys + genl families `SEG6`/`IOAM6` (v1) in the
  real `GenlRegistry` (iptunnel/local legs are the pinned
  `return 0` stubs for this config); `p9_client_init`
  allocates the req cache; `nf_ct_irc_init` registers the
  `irc` helper (AF_INET/TCP) in `NfHelpers`.
- New crate `security/keys`: `KeyTypes` registry
  (register_key_type, duplicate → -EEXIST) + keyring
  allocation; `dns_resolver_init` allocates
  `.dns_resolver` and registers `dns_resolver`.
- The payload prints each line only after the
  corresponding init succeeds, and the endstate gate
  checks every registry store.

## Verification

- Matrix: label **families pass=20 fail=0 (of 20)**.
- Host tests: families_cells 4/4, keys_cells 2/2,
  genetlink 6/6; workspace 1114 individual tests,
  0 failures. fmt clean, clippy clean.
