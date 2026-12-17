# Golden captures

Curated reference outputs from the **pinned baseline** under fixed harness
conditions. Each `.log` ships with a `.meta` recording exact conditions
(qemu version, kernel hash, machine/cpu/mem/smp, cmdline, initramfs, date).

These are comparison baselines for the Rust replacement — see
`tests/README.md` (equivalence contract) and `docs/reference-builds.md`.

Regeneration is always possible:
`tools/qemu/run_kernel.sh --kernel <ref bzImage> --tag <t> --append "console=ttyS0 panic=-1"`
then copy log+meta here (and record the new conditions).

## Index

- `reference-defconfig-boot.log` — first golden capture (2026-12-17):
  baseline v7.3.9 defconfig bzImage, q35/qemu64/2048M/4smp, initramfs test
  fixture; verdict RAN-TO-END; 398 lines / 27,433 bytes.
  Key comparable facts: kernel version line, command-line echo, BIOS-e820
  System RAM entries, Memory summary, `Run /init`, FERRINUX-INIT banner +
  uname (sysname=Linux release=7.3.9 machine=x86_64) + completion marker.
- `ferrinux-mb1-boot.log` (+ `.meta`) — **replacement-side** capture, NOT a
  baseline reference (2026-12-17): Ferrinux M-B.1 boot image under the same
  fixed conditions (q35/qemu64/2048M/4smp, `-initrd`, append
  `console=ttyS0 panic=-1 quiet`); verdict RAN-TO-END (isa-debug-exit).
  Milestone evidence: Rust payload reaches 64-bit entry, observes the
  zeropage (hdr/cmdline/ramdisk/legacy-memory/e820 fields), exits orderly.
  Superseded by `ferrinux-mb2-boot.log` (the M-B.1 capture's e820 output
  carried two display/ABI defects fixed in M-B.2 — see below).
- `ferrinux-mb2-boot.log` (+ `.meta`) — **replacement-side** differential
  capture, NOT a baseline reference (2026-12-17): M-B.2 image (sha256
  `0b386bf8c4ed8a681f4731c398c5e8a8f6dacf34625f49f0bba21842838ac98f`,
  record `rust/dist/build-record-mb2.json`) under the **golden's exact
  conditions** (append `console=ttyS0 panic=-1`, no `quiet`); verdict
  RAN-TO-END. Compared with `reference-defconfig-boot.log` by
  `tools/tests/compare_boot.py`: **DIFF-PASS** — conditions equivalence,
  command-line echo, 9/9 e820 entries (start/end/type) and 5/5 gap ranges
  identical. Report: `docs/evidence/mb2-diff-20261217/report.txt`.
  Legacy raw-entry format (superseded by the M-B.3 protocol format).
- `ferrinux-mb3-boot.log` (+ `.meta`) — **replacement-side** differential
  capture, NOT a baseline reference (2026-12-17): M-B.3 image (sha256
  `dd4140367096388994294b989c01b39ff13550119b5907b39048aa25008a0789`,
  record `rust/dist/build-record-mb3.json`) under the **golden's exact
  conditions**; verdict RAN-TO-END. The payload now emits the baseline
  early-output *protocol* (banner / Command line / RAM-map / BIOS-e820
  records, `[    0.000000] ` prefixes, CRLF). Compared by
  `tools/tests/compare_boot.py`: **DIFF-PASS** including the byte-exact
  line-protocol check [6] (all 14 e820 protocol lines byte-identical).
  Report: `docs/evidence/mb3-diff-20261217/report.txt`.
- `ferrinux-mb5a-boot.log` (+ `.meta`) — **replacement-side** differential
  capture, NOT a baseline reference (2026-12-17): M-B.5a image (sha256
  `e6557b3be846c31c5b2c9ff70d99477afe75ed60563d13c73b40d15e5c74d641`,
  record `rust/dist/build-record-mb5a.json`) under the **golden's exact
  conditions**; verdict RAN-TO-END. The payload now runs the real e820
  sanitize pipeline (rust/e820: append + fallback + update_table mirror)
  before printing the RAM map, with the baseline's `who` label as line
  prefix. M-B.3 strict DIFF-PASS maintained (sanitized == raw on QEMU's
  clean map, as predicted). Reports:
  `docs/evidence/mb5a-e820-20261217/boot-compare-report.txt` (+ m512/m4096).
- `reference-m512-boot.log` (+ `.meta`) and `reference-m4096-boot.log`
  (+ `.meta`) — **baseline-side** variation goldens (2026-12-17): the
  reference bzImage under identical harness conditions at `-m 512` /
  `-m 4096` (fresh captures for the multi-config memory-map differential,
  design note x86-memory-slice.md §5.3); verdicts RAN-TO-END. The -m 4096
  map includes >4G System RAM entries (0x100000000-0x17fffffff).
- `ferrinux-m5a512-boot.log` / `ferrinux-m4096-boot.log` (+ `.meta`) —
  **replacement-side** variation captures (same M-B.5a image as
  `ferrinux-mb5a-boot.log`) at `-m 512` / `-m 4096`; verdicts
  RAN-TO-END; compared against the variation goldens: **DIFF-PASS**
  (14 / 15 protocol lines byte-exact respectively).
- `ferrinux-mb5b-boot.log` (+ `.meta`) — **replacement-side**
  differential capture, NOT a baseline reference (2026-12-17): M-B.5b
  image (sha256
  `66ae10f2105b00f869bd3e219b2fe1d9d5f8efb4026c99bb67949d8fdb329722`,
  record `rust/dist/build-record-mb5b.json`) under the **golden's exact
  conditions**; verdict RAN-TO-END. The payload now runs the real
  `sanitize_boot_params` rebuild (rust/bootparam; the M-B.2 fail-loud
  sentinel check retired — tracked deviation #1 resolved) before the
  protocol output; no-op on QEMU's spec-compliant zeropage (sentinel
  == 0), protocol parity maintained. Report:
  `docs/evidence/mb5b-bootparam-20261217/boot-compare-report.txt`.
- `reference-m256-boot.log` (+ `.meta`) — **baseline-side** variation
  golden (2026-12-17): reference bzImage at `-m 256` (completes the
  design-note §5.3 variation matrix 256/512/2048/4096); verdict
  RAN-TO-END. RAMDISK `[mem 0x0ffcf000-0x0ffcffff]`; Memory: total
  261620K.
- `ferrinux-mb5c-reg.log` (+ `.meta`) — **replacement-side** capture, NOT
  a baseline reference (2026-12-17): M-B.5c image (sha256
  `7837d37b9ccefef6c70f772ab8ab7f956c8d9ac712c4916cf7c3ba9278f4973b`,
  record `rust/dist/build-record-mb5c.json`) under the **golden's exact
  conditions** (append `console=ttyS0 panic=-1`, NO `ferrinux.meminfo`
  flag — the regression gate); verdict RAN-TO-END; strict
  **DIFF-PASS** (14 e820 protocol lines byte-exact; zero RAMDISK/Memory:
  lines — the gated emission block is a true no-op without the flag).
  Report: `docs/evidence/mb5c-memblock-20261217/boot-compare-report.txt`.
- `ferrinux-mb5c-flag.log` / `-m256` / `-m512` / `-m4096` (+ `.meta`) —
  **replacement-side** differential captures, NOT baseline references
  (2026-12-17): the same M-B.5c image at `-m 256/512/2048/4096` WITH the
  `ferrinux.meminfo` flag (append `console=ttyS0 panic=-1
  ferrinux.meminfo`); verdicts RAN-TO-END. The gated block emits the
  `RAMDISK:` + `Memory:` lines; content parity vs the variation goldens
  via `tools/tests/check_meminfo.py`: **DIFF-PASS ×4** (RAMDISK content
  identical incl. per-config placement; format structure identical;
  Memory: totals identical 261620K/523764K/2096628K/4193780K; totals ==
  e820-derived physpages on BOTH sides of every capture). Reports:
  `docs/evidence/mb5c-memblock-20261217/meminfo-compare-m*.txt`.
- `ferrinux-mb6c-comp-2048.log` (+ `.meta`) — **replacement-side**
  capture, NOT a baseline reference (2026-12-17): M-B.6c compressed-layout
  image (sha256 `e10d0a538ff0493feb2afa1e703399f5be4ee356e9c6791f52390fa296866ac0`,
  record `rust/dist/build-record-mb6c.json`; stub at 0x100000 + piggy
  payload, payload relinked at 0x1000000) under the **golden's exact
  conditions**; verdict RAN-TO-END; strict **DIFF-PASS** — conditions
  equivalence (7/7 meta fields), 9/9 e820 entries, 5/5 gaps, banner +
  Command line + RAM-map + all 14 protocol lines byte-exact; stub
  silence confirmed (zero extra lines). Report:
  `docs/evidence/mb6-compressed-boot-20261217/boot-compare-report.txt`.
- `ferrinux-mb6c-flag-2048.log` / `-m256` / `-m512` / `-m4096` (+ `.meta`) —
  **replacement-side** differential captures, NOT baseline references
  (2026-12-17): the same M-B.6c image at `-m 2048/256/512/4096` WITH the
  `ferrinux.meminfo` flag; verdicts RAN-TO-END; content parity via
  `tools/tests/check_meminfo.py`: **DIFF-PASS ×4** (RAMDISK content
  identical incl. per-config placement; format identical; totals
  identical 2096628K/261620K/523764K/4193780K == e820-derived physpages
  on BOTH sides of every capture; replacement av+res==total invariant
  holds, reserved 140K). The compressed layout preserves every M-B.5c
  content result. Reports:
  `docs/evidence/mb6-compressed-boot-20261217/meminfo-compare-m*.txt`.
- `ferrinux-mb6c-uncomp-reg.log` (+ `.meta`) — **replacement-side**
  capture, NOT a baseline reference (2026-12-17): M-B.6c **uncompressed**
  regression image (sha256
  `cf46cca31845d8e4c3572537fba9badde33e739da4adb9fd43605f2a47f02c8d`,
  record `rust/dist/build-record-mb6c-uncompressed.json`; payload.bin
  direct at 0x1000, no stub/piggy) under the **golden's exact
  conditions**; verdict RAN-TO-END; strict **DIFF-PASS** (conditions
  7/7, e820 9/9 + gaps 5/5, all 14 protocol lines byte-exact). The
  M-B.6 pipeline changes did not perturb the uncompressed layout.
  Report: `docs/evidence/mb6-compressed-boot-20261217/uncomp-reg-compare-report.txt`.
- `ferrinux-mb6c-uncomp-flag-2048.log` (+ `.meta`) — **replacement-side**
  differential capture, NOT a baseline reference (2026-12-17): the same
  uncompressed image WITH the `ferrinux.meminfo` flag; verdict
  RAN-TO-END; content parity **DIFF-PASS** (RAMDISK identical; format
  identical; total 2096628K == 524157 pages both sides). Report:
  `docs/evidence/mb6-compressed-boot-20261217/uncomp-flag-meminfo-m2048.txt`.
