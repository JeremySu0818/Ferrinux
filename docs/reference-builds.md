# Reference builds record

Index of reproducible builds of the **pinned baseline** (C reference), used as
the differential-testing reference. Each build is recorded by
`tools/reference/build_reference.sh` with full environment, config, command,
timing and artifact hashes under
`/home/jeremy/ferrinux-ref/builds/<config>-<stamp>/` (outside the repo).

Baseline: Linux stable v7.3.9 @ `d88db0afbbce4f1e9d73fcd16ec4ed872b6a5bc5`
(see `docs/provenance.md`).

## Builds

| stamp | config | status | seconds | artifacts (sha256, short) | notes |
|---|---|---|---|---|---|
| 20261217T021654Z | x86_64 defconfig | BUILD-OK | 86 (-j24) | bzImage `eed554fa…e78d` (15,488,000 B); vmlinux `991db68a…1ff13` (54,937,032 B) | first reference build |

Build dir: `/home/jeremy/ferrinux-ref/builds/defconfig-20261217T021654Z/`
(`build.log`, `environment.txt`, `.config`, `result.txt`).

## Host environment (recorded per build in environment.txt)

First recorded build (2026-12-17T02:16:54Z):

- Host kernel: Linux 7.3.8-arch1-1 x86_64 (jeremy-desktop; 24 cores, 62 GiB RAM)
- gcc (GCC) 16.2.1 20260810
- clang 23.1.7
- GNU Make 4.4.1
- GNU ld (GNU Binutils) 2.47
- Reference tree: `d88db0afbbce` (v7.3.9), read-only
- Command: `make -C <ref> O=<build> defconfig && make -C <ref> O=<build> -j24`

## QEMU harness environment (fixed conditions)

- qemu-system-x86_64 11.1.4 (TCG; `-machine q35 -cpu qemu64 -m 2048 -smp 4`)
- runner: `tools/qemu/run_kernel.sh`; initramfs fixture
  `initramfs-test.cpio.gz` (sha256 `702d6942…a5b3`, rebuilt 2026-12-17 with
  UART-drain fix; earlier `3fa15baa…9519` superseded)

_(This file is updated by commit as builds complete; raw logs stay outside the
repo, summaries here.)_