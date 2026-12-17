# Baseline inventory — syscall surface

- asm-generic `unistd.h`: `include/uapi/asm-generic/unistd.h` — **249** `__SYSCALL` entries (generic ABI baseline).

## Per-architecture syscall tables

| file | approx entries |
|---|---:|
| `arch/alpha/include/asm/syscall.h` | 0 |
| `arch/alpha/kernel/syscalls/syscall.tbl` | 500 |
| `arch/arc/include/asm/syscall.h` | 0 |
| `arch/arc/include/asm/syscalls.h` | 0 |
| `arch/arm/include/asm/syscall.h` | 0 |
| `arch/arm/include/asm/syscalls.h` | 0 |
| `arch/arm/tools/syscall.tbl` | 437 |
| `arch/arm64/include/asm/syscall.h` | 0 |
| `arch/arm64/include/asm/syscall_wrapper.h` | 0 |
| `arch/arm64/tools/syscall_32.tbl` | 425 |
| `arch/arm64/tools/syscall_64.tbl` | 396 |
| `arch/csky/include/asm/syscall.h` | 0 |
| `arch/csky/include/asm/syscalls.h` | 0 |
| `arch/hexagon/include/asm/syscall.h` | 0 |
| `arch/hexagon/include/asm/syscalls.h` | 0 |
| `arch/loongarch/include/asm/syscall.h` | 0 |
| `arch/m68k/include/asm/syscall.h` | 0 |
| `arch/m68k/include/asm/syscalls.h` | 0 |
| `arch/m68k/kernel/syscalls/syscall.tbl` | 444 |
| `arch/microblaze/include/asm/syscall.h` | 0 |
| `arch/microblaze/kernel/syscalls/syscall.tbl` | 465 |
| `arch/mips/include/asm/syscall.h` | 0 |
| `arch/mips/include/asm/syscalls.h` | 0 |
| `arch/mips/kernel/syscalls/syscall_n32.tbl` | 400 |
| `arch/mips/kernel/syscalls/syscall_n64.tbl` | 376 |
| `arch/mips/kernel/syscalls/syscall_o32.tbl` | 446 |
| `arch/nios2/include/asm/syscall.h` | 0 |
| `arch/nios2/include/asm/syscalls.h` | 0 |
| `arch/openrisc/include/asm/syscall.h` | 0 |
| `arch/openrisc/include/asm/syscalls.h` | 0 |
| `arch/parisc/include/asm/syscall.h` | 0 |
| `arch/parisc/kernel/syscalls/syscall.tbl` | 445 |
| `arch/powerpc/include/asm/syscall.h` | 0 |
| `arch/powerpc/include/asm/syscall_wrapper.h` | 0 |
| `arch/powerpc/include/asm/syscalls.h` | 0 |
| `arch/powerpc/include/asm/syscalls_32.h` | 0 |
| `arch/powerpc/kernel/syscalls/syscall.tbl` | 551 |
| `arch/riscv/include/asm/syscall.h` | 0 |
| `arch/riscv/include/asm/syscall_table.h` | 0 |
| `arch/riscv/include/asm/syscall_wrapper.h` | 0 |
| `arch/s390/include/asm/syscall.h` | 0 |
| `arch/s390/include/asm/syscall_wrapper.h` | 0 |
| `arch/s390/kernel/syscalls/syscall.tbl` | 391 |
| `arch/sh/include/asm/syscall.h` | 0 |
| `arch/sh/include/asm/syscall_32.h` | 0 |
| `arch/sh/include/asm/syscalls.h` | 0 |
| `arch/sh/include/asm/syscalls_32.h` | 0 |
| `arch/sh/kernel/syscalls/syscall.tbl` | 437 |
| `arch/sparc/include/asm/syscall.h` | 0 |
| `arch/sparc/include/asm/syscalls.h` | 0 |
| `arch/sparc/kernel/syscalls/syscall.tbl` | 508 |
| `arch/um/include/asm/syscall-generic.h` | 0 |
| `arch/x86/entry/syscalls/syscall_32.tbl` | 462 |
| `arch/x86/entry/syscalls/syscall_64.tbl` | 422 |
| `arch/x86/include/asm/syscall.h` | 0 |
| `arch/x86/include/asm/syscall_wrapper.h` | 0 |
| `arch/x86/include/asm/syscalls.h` | 0 |
| `arch/x86/um/asm/syscall.h` | 0 |
| `arch/xtensa/include/asm/syscall.h` | 0 |
| `arch/xtensa/kernel/syscalls/syscall.tbl` | 418 |
