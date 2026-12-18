# tests/asm-syntax — rustc inline/global assembly behavior probes

Compile-only probes recording the exact assembler behavior of rustc 1.99.1
(stable) `global_asm!`/`asm!` for target `x86_64-unknown-none`, on which the
M-B.1 boot slice depends. These are NOT runtime tests; the `.log` files are
the raw evidence, and the findings are baked into
`rust/arch/x86/kernel/kernel-x86-64/src/main.rs` (header syntax note). Re-run the probes
after any toolchain upgrade before trusting the recorded findings.

## Probe 1: `intel-syntax-probe.rs` (+ `.log`)

Command:

```sh
rustc --edition 2021 --target x86_64-unknown-none -C panic=abort \
  -C opt-level=2 -C relocation-model=static --crate-type lib \
  -o /tmp/syntaxtest.rlib intel-syntax-probe.rs
```

Findings (2026-12-17):

- The parser accepts **INTEL** syntax. AT&T tokens (`$imm`, `%reg`) are
  rejected with "unknown token in expression" (e.g. `movl $0x18, %eax`).
- **`.` is NOT accepted as a branch operand**: `jmp .` → "unknown token in
  expression" at the `.`. Spin loops must use named labels.
- `movzx {val:e}, eax` instantiates as `movzx edx, eax` → "invalid operand
  for instruction": **MOVZX has no 32-bit-source form** (8/16-bit only).
  Use `mov {val:e}, eax` for a 32-bit move instead.
- Accepted without error: `mov eax, imm`, `mov ds, ax`, `lgdt label`,
  `cli`, `hlt`, `mov {val}, rax` (u64 operand; `{val}` formats as a
  64-bit register name), `mov dx, {port:x}` (u16 operand).
- asm! operand formatting: `{reg:e}` yields 32-bit register names; the
  default `{reg}` formatting of a u32 operand yields 64-bit names, so
  mixed-size mov/movzx become "invalid operand".

## Probe 2: `lret-mnemonic-probe.rs` (+ `.log`)

Command: same rustc invocation.

Findings: `lret`, `lretl`, `lretw` are all "invalid instruction mnemonic"
in LLVM's integrated assembler; **`retf` is accepted**. The baseline GAS
spellings (head_64.S:124 `lretl`, head_64.S:277 `lret`) therefore map to
`retf` in the payload assembly. *(Superseded for the boot stubs by Probe 3:
under `.att_syntax` the AT&T spellings `lretl`/`lret` assemble directly —
this finding applies to Intel-mode parsing only.)*

## Probe 3: `att-syntax-probe.rs` (+ `.log`)

Command: same rustc invocation.

Findings (2026-12-17):

- rustc's default Intel parsing assembles **bare symbol operands as memory
  references**: `mov esp, sym` → `8B 25 [sym]` (load from the symbol's
  address); `pushl sym` → `FF 35 [sym]` (push the *value stored there*).
  This silently corrupted every address immediate in the first M-B.1
  payload build (triple fault: `lret` popped a garbage CS selector).
- A leading `.att_syntax` directive switches a `global_asm!` block to AT&T
  parsing: `$sym` operands encode as **immediates** (`movl $sym, %esp` →
  `BC imm32`; `pushl $sym` → `68 imm32`; `movl $sym, %edi` → `BF imm32`).
- `.code32`/`.code64` work under `.att_syntax` (`decl %ecx` → `49`, the
  32-bit single-byte form; `movabsq $imm, %rsp` → `48 BC` imm64).
- AT&T mnemonics `lretl`/`lret` (→ `CB`), `jmp .` (→ `EB FE`), `rep
  stosl`, `btsl $8, %eax`, `lldt %ax`, `ltr %ax`, `rdmsr`/`wrmsr`, `cpuid`
  are all accepted (the Probe 2 "invalid mnemonic" finding is
  Intel-mode-only).
- **No syntax leakage**: Intel `asm!()` templates after an AT&T
  `global_asm!` block still assemble as Intel (`mov dx, 0x3f8` →
  `66 BA F8 03`, immediate).
- `global_asm!(options(att_syntax), ...)` is **not supported** ("asm
  template must be a string literal") — `options()` is `asm!`-only. The
  directive is the mechanism for `global_asm!`; the resulting
  `bad_asm_style` warning is expected and deliberately not suppressed.

## Probe 4 (RUNTIME finding, 2026-12-17): implicit register clobbers in `asm!` templates

Not a compile probe — a boot-failure characterization, recorded here
because it is an assembly-usage rule for this codebase.

**Symptom** (M-B.1 first boot attempts): serial output garbled
(production build) or entirely absent (diagnostic build); QEMU monitor
`info registers` at the stall showed the CPU spinning in the inlined
`serial_puts` loop with `RCX=RDX=0x3fd` — character *writes* landing on
the LSR port (0x3fd) instead of THR (0x3f8) — and the string index
runaway (RAX=255, reading past the literal).

**Root cause**: `asm!` templates that hardcode registers (`mov dx,
{port}`, `in al, dx`, `out dx, al`) without declaring those registers as
operands. LLVM's register allocator does not model implicit clobbers in
inline asm: a value the allocator keeps live in DX/AX/EAX across the
asm is silently destroyed (or the asm reads a stale one). Isolated
compile probes cannot catch this — the generated code looks correct in
isolation; corruption appears only when values are live across the asm
(inlined loops).

**Fix rule (mandatory in this crate)**: every register a template
touches must be a declared operand — the fixture-proven named-register
style:

```rust
asm!("out dx, al", in("dx") port, in("al") val, options(nostack, preserves_flags));
asm!("in al, dx", in("dx") port, out("al") v,  options(nostack, preserves_flags));
```

(The earlier template-style I/O survived in `tests/initramfs/init.rs`
only by luck: its template asm sits at function exit with nothing live
across it; its `uart_drain` already used the safe named-register style.)

**Supporting evidence**: monitor register dumps and disassembly of the
failing builds are recorded in the session work log (PROGRESS.md); the
fixed I/O functions carry the rationale in-source.

## Why this matters

Exception E-001 (docs/exceptions.md) covers the assembly boot stubs. These
probes pin down the exact dialect the stubs must use, so future edits do
not regress into unsupported syntax and the choice of constructs stays
evidence-backed.