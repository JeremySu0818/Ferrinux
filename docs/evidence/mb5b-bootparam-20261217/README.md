# M-B.5b bootparam sanitize — verification evidence — 2026-12-17

Evidence for `rust/bootparam/` (the zeropage `sanitize_boot_params`
mirror) + its payload integration (retirement of the M-B.2 fail-loud
sentinel check = tracked deviation #1 resolved). Design note:
`docs/design/x86-memory-slice.md` §3.1/§4. Oracle details + the
eddbuf-length finding: `tools/oracle/bootparam/README.md`.

## Verdict summary

| leg | result | artifact |
|---|---|---|
| host unit tests | 5/5 PASS | `test-output.log` |
| C-oracle differential (6 scenarios, REAL sanitize_boot_params on the REAL struct boot_params) | **DIFF-PASS, 12 dump lines identical** (full 4096-byte results) | `oracle-run.log`, `oracle-dump.txt`, `rust-dump.txt` |
| no_std bare-target build | OK | `test-output.log` |
| boot, -m 2048 (fixed conditions) | RAN-TO-END + **DIFF-PASS** (14 protocol lines byte-exact — sanitize is a no-op on QEMU's spec-compliant zeropage, as predicted) | `boot-compare-report.txt` |

Image: `rust/dist/ferrinux-mb1-x86_64.bin` sha256
`66ae10f2105b00f869bd3e219b2fe1d9d5f8efb4026c99bb67949d8fdb329722`,
record `build-record-mb5b.json` (milestone M-B.5b).

## The finding (caught by the oracle, fixed, recorded)

First run: 275 bytes diverged starting exactly at 0xdd8 (= 0xd00+216)
— the Rust preserve list carried `eddbuf = (0xd00, 216)` from a
circular arithmetic "check" (492 − 276 = 216; the subtraction was
invalid — eddbuf and `_pad9` are adjacent, not overlapping). Truth:
`sizeof(struct edd_info) = 82` → eddbuf = 6×82 = **492**, ending
0xeec. All 19 other preserve fields matched byte-exactly in the first
run. Fix + design-note correction (with the wrong-derivation record):
`docs/design/x86-memory-slice.md` §3.1 row 19. Re-run: DIFF-PASS.

## Payload integration note

The fail-loud sentinel check (M-B.2) is replaced by the real rebuild at
the same position (early, before protocol output — mirroring
head64.c:206's placement before setup_arch). On QEMU the constructed
zeropage has sentinel == 0 (setup.S copies hdr only — the boot-spec
contract), so sanitize is a no-op; the M-B.3/M-B.5a/M-B.5b boots are
the regression gate (all DIFF-PASS).

## Unverified (recorded, not claimed)

- Boot-path differential with a NON-COMPLIANT loader (sentinel set in
  the real zeropage): requires a custom loader image — future work;
  the oracle leg covers the rebuild semantics exhaustively.