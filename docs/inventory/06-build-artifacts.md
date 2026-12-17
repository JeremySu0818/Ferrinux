# Baseline inventory — build surface & retained-format candidates

Per AGENTS.md, assembly/linker scripts/build tooling/firmware may remain in their native formats, but each must be inventoried and justified. This file is the seed inventory.

- Assembly files (.S/.s/.asm): **1,288**
- Linker scripts: **75**
- Makefiles/Kbuild/*.mk: **3,360**
- uapi headers (include/uapi): **960**
- Rust files already in baseline: **496**

## Assembly files by architecture

| tree | asm files |
|---|---:|
| `arm` | 226 |
| `powerpc` | 129 |
| `sparc` | 126 |
| `x86` | 125 |
| `lib` | 86 |
| `m68k` | 74 |
| `riscv` | 64 |
| `tools` | 62 |
| `arm64` | 57 |
| `sh` | 52 |
| `mips` | 52 |
| `alpha` | 44 |
| `loongarch` | 28 |
| `xtensa` | 27 |
| `drivers` | 20 |
| `parisc` | 20 |
| `s390` | 18 |
| `hexagon` | 17 |
| `arc` | 17 |
| `csky` | 15 |
| `microblaze` | 14 |
| `nios2` | 4 |
| `openrisc` | 4 |
| `rust` | 3 |
| `certs` | 2 |
| `usr` | 1 |
| `um` | 1 |
