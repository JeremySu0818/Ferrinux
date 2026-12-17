# M-B.1 boot bring-up debug record — 2026-12-17

Raw evidence for the x86_64 boot-slice bring-up (M-B.1, achieved). The
narrative lives in `PROGRESS.md` (work log) and
`docs/design/x86-boot-slice.md` (milestone); this directory holds the raw
artifacts. Toolchain: rustc/cargo 1.99.1, gcc 16.2.1, binutils 2.47,
QEMU 11.1.4 (TCG), fixed harness conditions (q35/qemu64/2048M/4smp,
`-initrd`, append `console=ttyS0 panic=-1 quiet`).

## Files

| file | what it is |
|---|---|
| `mb1-trace.log` | QEMU `-d int,cpu_reset` trace, build #1 (Intel-encoded payload + **unfixed GDTR**): triple fault — #GP at the PM far jump (`check_exception old: 0xd new 0xd`, v=08, then Triple fault). Register dump showed `GDT=00000000 00000027` (base 0 = the bug: relocated base stored to a dead bss symbol instead of the `lgdt` operand) with ESI=0x10780 (zeropage) proving the real-mode setup ran (A20 enabled: `A20=1`). |
| `mb1-trace2.log` | Trace after the GDTR fix, payload still Intel-encoded: #GP e=0x38 at payload offset 0x2b (`lret`) — ESP=0xfffffff8 because `mov esp, boot_stack_top` had encoded as a *memory load* (`8B 25 [0x10a000]`, Intel bare-symbol semantics) instead of an immediate. GDT base 0x102060 (payload GDT) proved entry32's `lgdt` ran. |
| `diag-run.log`, `diag-noinitrd.log` | Diagnostic-build runs (staged raw-asm I/O): ZERO output, timeout — with and without `-initrd` (initrd cleared as a factor; QEMU places it at ~0x7ffcf000 per `x86_load_linux` line 892: `initrd_addr = (initrd_max - initrd_size) & ~4095`). |
| `mon-run.log` | QEMU monitor run (telnet) during the stall. |
| `fmtprobe.rs` | Compile probe: `{port:x}`/`{v:x}` operand formatting = 16-bit register-name formatting (`mov dx, di`); isolated codegen looked correct — the corruption only appears when values are live across the asm. |
| `xtask-build-final.log` | Final successful build (image sha `b9af9fef…38f`, ABI checks, header dump). |

## The stall that cracked case 5 (implicit clobbers)

Monitor `info registers` during the diagnostic stall (CPU actively
spinning, `HLT=0`), vCPU0:

```
RIP=00000000001006a0  RSP=0000000000107ff8  R15=0000000000010780
RCX=00000000000003fd  RDX=00000000000003fd  RAX=00000000000000ff
CS=0010 CS64  CR0=80050033  CR3=0000000000101000  CR4=00000020
EFER=0000000000000500  GDT=0000000000100750 0000002f  TR=0020  A20=1
```

Reading: full long-mode success (CR0_STATE, PAE, LME|LMA, payload GDT,
TSS, zeropage in R15, boot stack) — the CPU was spinning inside the
inlined `serial_puts` loop with **DX = 0x3fd (LSR)** where the character
*write* expected **0x3f8 (THR)**, and a runaway string index (RAX=255,
reading NULs past the 27-byte literal). Disassembly of the loop showed
the spin path's undeclared `mov dx, cx` (0x3fd) silently destroying the
allocator's live `dx=0x3f8` across the asm — LLVM does not model implicit
register clobbers in `asm!` templates. Fix: named-register operands
(`in("dx")`/`out("al")`, the fixture-proven style); rule recorded in
`tests/asm-syntax/README.md` "Probe 4".

## Outcome

After the fix: verdict RAN-TO-END; capture `tests/golden/ferrinux-mb1-boot.log`
(+ `.meta`). Preliminary differential: e820 entries [0..3] match
`tests/golden/reference-defconfig-boot.log` semantics (System RAM
0x0–0x9fc00; EBDA reserved; BIOS reserved; System RAM
0x100000–0x7ffdefff — our `0x100000 + 0x7fedf000` lands on the same end
address).