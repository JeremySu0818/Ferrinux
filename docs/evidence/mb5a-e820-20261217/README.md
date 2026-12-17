# M-B.5a e820 processing — verification evidence — 2026-12-17

Evidence for `rust/e820/` (the e820 memory-map processing crate) + its
payload integration. Design note: `docs/design/x86-memory-slice.md`
(§3.2 algorithm analysis, §4 sub-unit decomposition). Implementation
mirror decisions carry baseline citations in-line; this directory holds
the verification artifacts.

## Verdict summary

| leg | result | artifact |
|---|---|---|
| host unit tests | 7/7 PASS | `test-output.log` |
| C-oracle differential (37 scenarios) | **DIFF-PASS, 842 dump lines identical** | `oracle-run.log`, `oracle-dump.txt`, `rust-dump.txt`, `oracle-provenance.json` |
| no_std bare-target build | OK | `test-output.log` |
| boot, -m 2048 (fixed conditions) | RAN-TO-END + **DIFF-PASS** (14 protocol lines byte-exact) | `boot-compare-report.txt` |
| boot, -m 512 (variation) | RAN-TO-END + **DIFF-PASS** (14 lines byte-exact) | `boot-compare-m512-report.txt` |
| boot, -m 4096 (variation, >4G entries) | RAN-TO-END + **DIFF-PASS** (15 lines byte-exact) | `boot-compare-m4096-report.txt` |

Image: `rust/dist/ferrinux-mb1-x86_64.bin` sha256
`e6557b3be846c31c5b2c9ff70d99477afe75ed60563d13c73b40d15e5c74d641`,
record `build-record-mb5a.json` (milestone M-B.5a).

## The C-oracle differential (host-side)

`tools/oracle/e820/run.sh` extracts the baseline fragments (unmodified
frozen v7.3.9 e820.c functions + statics block; real lib/sort.c) via
anchor + brace-balanced matching, compiles them host-side against
minimal stub headers, and runs the SHARED 37-scenario corpus
(`tools/oracle/e820/scenarios.txt`) through both the baseline C and the
Rust crate; the canonical dumps must be byte-identical. Fragment
provenance (line ranges + sha256 per fragment): `oracle-provenance.json`
(machine-readable; generator: `tools/oracle/e820/generate_oracle.py`).

Coverage: QEMU real map (identity sanitize), unsorted maps, overlaps
(all type pairs, three-way max-wins, full coverage), adjacent merges +
PRAM/SOFT_RESERVED no-merge, zero-size entries, 64-bit overflow
(append -EINVAL partial / update skip), same-address change-point ties
(cpcompare end>start ordering — validates the Rust stable-insertion-sort
tie-order invariance argument against the REAL lib/sort.c),
bounds-break truncation (320-entry staircase), table-full message
widths (1..16 digits), fallback comparison combinations, nr overrides.

### Finding: glibc-vs-kernel printf divergence (caught by this differential)

First run: one byte mismatch on value zero in `%#010llx`. Authority:
the KERNEL printf — `lib/vsprintf.c number()`: base-16 SPECIAL prefix
is UNCONDITIONAL (`need_pfx` :466; prefix output :535-543; `is_zero`
only suppresses the OCTAL prefix; field_width -= 2 :490-495). glibc
omits `0x` for zero. The Rust formatter mirrors the KERNEL; the
zero-value behavior is pinned by the Rust-only literal test
(`table_full_message_literals`, hand-computed from vsprintf.c); the
scenario corpus avoids the zero edge (documented in scenarios.txt,
NOT normalized away). All non-zero values agreed byte-identically.

## Boot-side differentials (QEMU, fixed harness)

- `-m 2048` (golden conditions): replacement vs
  `tests/golden/reference-defconfig-boot.log` — strict protocol
  comparison, all 14 BIOS-e820 protocol lines byte-exact (the M-B.3
  DIFF-PASS is maintained: on QEMU's clean map, sanitized == raw, as
  the design note predicted).
- `-m 512` / `-m 4096` (variation runs, design note §5.3): FRESH
  baseline goldens captured under identical harness conditions
  (`tests/golden/reference-m512-boot.log{,.meta}`,
  `reference-m4096-boot.log{,.meta}` — baseline boots, RAN-TO-END),
  replacement runs at the same sizes
  (`ferrinux-m5a512-boot.log{,.meta}`, `ferrinux-m4096-boot.log{,.meta}`).
  -m 4096 exercises >4G map entries (0x100000000-0x17fffffff System
  RAM): 15 protocol lines byte-exact. The payload prints the map
  without touching high memory (page tables cover 4 GiB; no access).
- Conditions per run: recorded in each capture's .meta (qemu 11.1.4,
  q35, qemu64, mem per run, smp 4, initramfs, append
  `console=ttyS0 panic=-1`, marker per side). Variation runs are
  differential-only; the canonical golden remains the -m 2048 capture.

## Not covered here (tracked elsewhere)

- sanitize_boot_params differential (M-B.5b — next sub-unit; oracle =
  the real bootparam_utils.h).
- Reservation model + "Memory:" accounting (M-B.5c).
- Multi-node NUMA topology (single-node q35 only; design note §4
  M-B.5c reduction recorded).