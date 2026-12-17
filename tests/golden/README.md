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
