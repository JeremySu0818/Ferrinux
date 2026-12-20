# Keyring + compiled-in cert parsing (evidence)

Unit id `certs-keyring` (recurrence-audit queue item 3).
Image `a294d4c2…` (`dist/build-record-certs.json`).

## What landed

The F.26a cert Boolean-flag legs are FUNCTIONAL:

- `rust/crypto/asymmetric_keys` — X.509 DER parser
  (`x509_cert_parser.c` subset: outer SEQUENCE,
  tbsCertificate with the issuer/validity/subject order,
  RDN name fabrication, serial + subjectKeyIdentifier
  extraction, SPKI algorithm OID), keyring registry
  (`keyring_alloc` + `key_create_or_update`), and
  `x509_load_certificate_list` (0x30 0x82 framing).
  `certs.rs` embeds the two shipped regdb certs
  byte-for-byte from the pinned `net/wireless/certs/*.hex`.
- Payload: `load_system_certificate_list` loads the
  (empty) compiled-in system list into
  `.builtin_trusted_keys`; `load_builtin_regdb_keys`
  parses both shipped certs into `.builtin_regdb_keys`
  and prints each `Loaded X.509 cert '<subject>:
  <hex(serial)>'` from the parsed description.

## Verification

- Matrix: label **certs pass=20 fail=0 (of 20)** on the
  pre-clippy-cleanup image `138c72f7…` (semantics-identical
  rebuild `a294d4c2…` spot-verified: 2 Loaded lines, zero
  sentinels); all 8 boots reached-model on first attempt.
- Host tests: `cargo test -p asymmetric-keys` 4/4
  (both shipped certs parse; descriptions byte-exact;
  truncated/empty list legs); workspace 1096/0.
- fmt clean, clippy clean (asymmetric-keys, kernel-tail).

## Honest absences

Public-key math, signature verification, the blacklist
check, and keyring link/restriction semantics are not
modeled — boot-invisible: nothing verifies a signature
before userspace. The retired `kernel-tail::certs_init`
and `cfg80211_reg_init` announcement functions were
removed with this unit.
