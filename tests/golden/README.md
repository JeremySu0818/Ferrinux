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
