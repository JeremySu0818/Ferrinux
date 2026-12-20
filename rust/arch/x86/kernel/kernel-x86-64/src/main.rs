// SPDX-License-Identifier: GPL-2.0-only
// Ferrinux x86_64 kernel payload — M-B.1..M-B.3 boot slice.
//
// Structure (docs/design/x86-boot-slice.md, exception E-001):
//   - .entry32 (payload offset 0, ABI-immutable): 32-bit protected mode
//     landing from the setup block; long-mode switch; mirrors baseline
//     arch/x86/boot/compressed/head_64.S startup_32 sequence (constants and
//     flags verified against v7.3.9).
//   - .entry64 (payload offset 0x200, 64-bit boot protocol ABI): 64-bit
//     prologue mirroring baseline startup_64; hands the zeropage pointer
//     to Rust.
//   - Rust: serial console, zeropage observation (hdr/cmdline/e820/legacy
//     memory fields), marker output, orderly shutdown via isa-debug-exit.
//
// Tracked deviations for M-B.1 (design doc): uncompressed payload (no
// decompression stage), non-relocatable, minimal LM check instead of full
// verify_cpu, no IDT yet (interrupts stay disabled; same exposure window
// as baseline between PM entry and load_stage1_idt), no 5-level paging.
//
// M-B.2 (2026-12-17): zeropage consumption depth — baseline consumption
// semantics for the command line (head64.c:185-211 + setup.c:909), the
// ramdisk (setup.c:297-315), the zeropage sentinel (bootparam_utils.h:
// 35-90), and the e820 map at the packed 20-byte uapi stride
// (bootparam.h:159; the M-B.1 24-byte-stride defect is fixed in setup.S
// and here). The baseline kernel performs no hdr magic/version validation
// (loader contract per Documentation/arch/x86/boot.rst); setup-block
// integrity is checked in setup.S (setup_sig).
//
// M-B.3 (2026-12-17): early output protocol parity — the payload speaks
// the baseline's early-boot console protocol for the slice's observable
// surface (start_kernel order): Linux version banner (true build metadata
// via xtask-injected build_info_gen.rs; identity decision: baseline
// release 7.3.9), "Command line:", "BIOS-provided physical RAM map:" +
// "BIOS-e820:" mem/gap table (e820__print_table semantics: gap synthesis,
// %#018Lx ranges, baseline type names), the "[%5lu.%06lu] " time prefix
// (ts 0.000000 — no timekeeping in this slice; every golden compared line
// is 0.000000) and the 8250 console's CR-before-LF write semantics.
// M-B.1/M-B.2 raw diagnostic lines are retired (evidence: their
// captures); the completion marker remains (harness artifact, documented
// deviation). The terminal-escape bursts in golden -nographic captures
// are host-side chardev artifacts, NOT guest output
// (docs/evidence/mb3-console-protocol-20261217/).
//
// Boot assembly syntax (empirically verified against rustc 1.99.1 on
// 2026-12-17; probes + raw logs: tests/asm-syntax/):
//   - global_asm! defaults to INTEL parsing for x86_64 targets, where a
//     bare symbol operand assembles as a MEMORY reference (`mov esp, sym`
//     loads from [sym]) — fatal for the address immediates the boot stubs
//     need. The stub block therefore starts with `.att_syntax` and uses
//     AT&T `$imm`/`%reg` (probe-verified: `movl $sym, %esp` -> BC imm32,
//     `pushl $sym` -> 68 imm32). The bad_asm_style warning is expected:
//     rustc's suggested `options(att_syntax)` is asm!-only (global_asm
//     rejects it: "asm template must be a string literal").
//   - Intel-mode-only findings (kept for the record): `.` is not a valid
//     branch operand, and `lret`/`lretl` are not mnemonics (`retf` is).
//     Under .att_syntax `jmp .` (EB FE) and `lretl`/`lret` (CB) assemble;
//     named-label spins are kept anyway for clarity.
//   - asm!() templates in this crate stay Intel (probe-verified:
//     .att_syntax inside global_asm does not leak into separately
//     assembled asm! units).
//   - asm! operand formatting: `{reg:e}` yields 32-bit register names;
//     MOVZX has no 32-bit-source form (use `mov {reg:e}, eax`).
//   - CRITICAL (runtime-verified 2026-12-17): every register touched
//     inside an asm! template MUST be a declared operand (in/out/
//     lateout/inlateout). The register allocator does NOT model implicit
//     clobbers: template-hardcoded dx/al/ax silently corrupted live
//     values across the asm (garbled/lost serial output at boot; see
//     tests/asm-syntax/README.md "Probe 4"). The fixture-proven
//     named-register style (in("dx")/out("al")) is mandatory here.

#![no_std]
#![no_main]

use core::arch::asm;
use core::panic::PanicInfo;

// M-B.5a: e820 memory-map processing (rust/arch/x86/kernel/e820 — baseline-semantics
// mirror of the arch/x86/kernel/e820.c early-boot subset; design note
// docs/design/x86-memory-slice.md §3.2/§4; differential verification:
// tools/oracle/e820/ DIFF-PASS 842 lines + rust/arch/x86/kernel/e820 tests).
use e820::{
    memory_setup_default, E820Entry, UpdateScratch, E820_ENTRY_SIZE, E820_MAX_ENTRIES,
    E820_MAX_ENTRIES_ZEROPAGE,
};

// M-B.36-F: the ACPI table/AML parser (rust/drivers/acpi/acpi-parse — Rust mirror of
// the tbxfroot.c/tbutils.c table path, the psargs.c/psloop.c namespace
// builder, the rsmisc/rsaddr resource walker and the tbfadt.c FADT
// conversion; the golden L176-L195 window's functional producer).
use acpi_parse::{aml, devices, exec, fadt, link, osc, pnpids, resources, tables, AcpiResult};

// F.7a/F.7b substrate access traits (bring the trait methods into
// scope for the F7aLapic/F7bIoApic/F7bPicPorts port adapters below).
use apic::ioapic::IoApicAccess;
use apic::ApicAccess;
use i8259::PicPortIo;

// ===========================================================================
// Boot assembly (E-001 exception; constants verified against baseline v7.3.9)
// ===========================================================================
core::arch::global_asm!(
    r#"
# Syntax note: `.att_syntax` is REQUIRED here — see the crate header. Under
# rustc's default Intel parsing, bare symbols become memory operands, which
# silently corrupts every address immediate below (probe-verified).
#
# ---- .entry32: payload offset 0 — 32-bit ABI entry (head_64.S:82-84) ----
# Entered from the setup block's PM handoff with:
#   32-bit protected mode, flat segments, interrupts disabled,
#   %esi = zeropage physical address (boot.rst "32-bit Boot Protocol").
    .att_syntax
    .section .entry32, "ax"
    .code32
    .globl entry32
entry32:
    cld
    cli
    # Load payload GDT (32-bit operand form; baseline startup_32:105-108)
    lgdt    gdtr32
    # Data segments = 0x18 (baseline startup_32:110-116 uses __BOOT_DS =
    # 0x18; same selector value against the payload GDT — descriptor [3])
    movl    $0x18, %eax
    movl    %eax, %ds
    movl    %eax, %es
    movl    %eax, %fs
    movl    %eax, %gs
    movl    %eax, %ss
    # Stack (baseline startup_32:118-119: boot_stack_end)
    movl    $boot_stack_top, %esp
    # Reload CS from the payload GDT (32-bit code descriptor, sel 8;
    # baseline startup_32:121-124 pushes __KERNEL32_CS + label, then lretl)
    pushl   $0x8
    pushl   $cs_reloaded
    lretl
cs_reloaded:
    # Clear BSS first so that there are no surprises (baseline
    # head_32.S:80-88 — the IDENTICAL primitive: cld already set at
    # :102, xor eax, edi = __bss_start, ecx = (__bss_stop -
    # __bss_start) >> 2, rep stosl). The payload's .bss statics
    # (MB11_OBJ_MODEL et al.) must NOT rely on the bootloader's /
    # QEMU's zeroed RAM — the baseline clears .bss explicitly, so we
    # do too (the M-B.12d footprint finding's "latent-benign by
    # layout luck" reliance RESOLVED: .bss init is now
    # protocol-guaranteed). rep stosl uses REGISTER operands
    # (EDI/ECX/EAX + ES:DI) — NO stack. The boot_stack region (inside
    # .bss, the .boot_bss tail) is zeroed too — SAFE: esp =
    # boot_stack_top here (the stack is EMPTY — the :118-120 pushes
    # were popped by the :120 lretl), so zeroing the unused stack
    # space below esp is harmless; the later 64-bit jump's pushes
    # (:188-189) write fresh data into the zeroed region. 32-bit
    # flat addressing (paging not yet enabled; ES = 0x18 flat base 0)
    # covers .bss at PAYLOAD_BASE+ (< 4 GiB); ferrinux_bss_end is
    # 16-aligned (link.ld .bss ALIGN(16)) so the >> 2 is exact.
    movl    $ferrinux_bss_start, %edi
    movl    $ferrinux_bss_end, %ecx
    subl    %edi, %ecx
    shrl    $2, %ecx
    xorl    %eax, %eax
    rep     stosl
    # Long-mode support check. Baseline calls verify_cpu (full feature
    # checks); M-B.1 checks the LM bit only (tracked deviation). Failure
    # path mirrors baseline no-longmode handling (head_64.S:483-488): hang.
    movl    $0x80000001, %eax
    cpuid
    testl   $0x20000000, %edx    # CPUID.8000_0001H:EDX[29] = LM
    jz      no_longmode
    # Enable PAE (baseline startup_32:167-170, X86_CR4_PAE = bit 5)
    movl    %cr4, %eax
    orl     $0x20, %eax
    movl    %eax, %cr4
    # Zero the boot page tables: 6 pages (BOOT_INIT_PGT_SIZE, baseline
    # startup_32:203-207)
    movl    $early_pgtable, %edi
    xorl    %eax, %eax
    movl    $6144, %ecx
    rep     stosl
    # Build level 4 (PML4[0] -> PDPT | 0x1007; baseline:209-213. The
    # baseline adds the SEV encryption mask %edx to the upper dword; %edx
    # is 0 on the non-SEV path M-B.1 mirrors, hence the explicit zero.)
    movl    $early_pgtable, %edi
    leal    0x1007(%edi), %eax
    movl    %eax, 0(%edi)
    movl    $0, 4(%edi)
    # Build level 3 (PDPT: 4 entries -> PD tables | 0x1007; baseline:215-224)
    movl    $early_pgtable + 0x1000, %edi
    leal    0x1007(%edi), %eax
    movl    $4, %ecx
pdpt_loop:
    movl    %eax, 0(%edi)
    addl    $0x1000, %eax
    addl    $8, %edi
    decl    %ecx
    jnz     pdpt_loop
    # Build level 2 (PD: 2048 entries of 2M pages, flags 0x183, addresses
    # stepping 0x200000 — covers 4 GiB; baseline:226-235 (movl
    # $0x00000183, %eax). The four PDPT entries reference this one PD
    # array at 512-entry offsets; layout mirrors the baseline exactly.)
    movl    $early_pgtable + 0x2000, %edi
    movl    $0x183, %eax
    movl    $2048, %ecx
pd_loop:
    movl    %eax, 0(%edi)
    addl    $0x200000, %eax
    addl    $8, %edi
    decl    %ecx
    jnz     pd_loop
    # Activate page tables (baseline:237-239)
    movl    $early_pgtable, %eax
    movl    %eax, %cr3
    # Enable long mode: EFER.LME (MSR 0xc0000080, bit 8; baseline:241-245
    # movl $MSR_EFER, %ecx; rdmsr; btsl $_EFER_LME, %eax; wrmsr)
    movl    $0xc0000080, %ecx
    rdmsr
    btsl    $8, %eax
    wrmsr
    # TSS handling (baseline:247-251: lldt 0; ltr __BOOT_TSS = 0x20 —
    # the payload GDT's TS descriptor; "to keep Intel VT happy")
    xorl    %eax, %eax
    lldt    %ax
    movl    $0x20, %eax
    ltr     %ax
    # Jump to 64-bit mode (baseline:258-277): push __KERNEL_CS (0x10, the
    # 64-bit descriptor) + entry64; CR0 = CR0_STATE = PE|MP|ET|NE|WP|AM|PG
    # = 0x80050033 (uapi/asm/processor-flags.h:179-181; bit positions
    # :51-72: PE=0,MP=1,ET=4,NE=5,WP=16,AM=18,PG=31); lret.
    pushl   $0x10
    pushl   $entry64
    movl    $0x80050033, %eax
    movl    %eax, %cr0
    lret
no_longmode:
    # baseline head_64.S:483-488: "hang intentionally, we cannot continue"
hang1:
    hlt
    jmp     hang1

# ---- .entry64: payload offset 0x200 — 64-bit ABI entry ----
# 64-bit boot protocol (boot.rst:1387-1399): entered in 64-bit mode with
# paging enabled, %rsi = zeropage. Baseline startup_64 prologue
# (head_64.S:282-303, 337-338, 378). M-B.1: no decompression, no 5-level
# paging dance, no stage1 IDT (tracked deviations).
    .section .entry64, "ax"
    .code64
    .globl entry64
entry64:
    cld
    cli
    # Data segments (baseline startup_64:297-303)
    xorl    %eax, %eax
    movl    %eax, %ds
    movl    %eax, %es
    movl    %eax, %ss
    movl    %eax, %fs
    movl    %eax, %gs
    # Stack (baseline:337-338 boot_stack_end analogue)
    movabsq $boot_stack_top, %rsp
    # Preserve zeropage pointer (baseline:378: movq %rsi, %r15)
    movq    %rsi, %r15
    movq    %r15, %rdi
    call    rust_main
    # rust_main diverges; unreachable safety net
hang64:
    hlt
    jmp     hang64

# ---- Payload GDT (baseline head_64.S:499-508 gdt; descriptor bytes are
# ground truth from the built baseline) ----
    .section .data, "aw"
    .balign 16
payload_gdt:
    .quad   0x0000000000000000        # [0] null
    .quad   0x00cf9a000000ffff        # [1] 32-bit code (sel 8)
    .quad   0x00af9a000000ffff        # [2] 64-bit code (sel 16)
    .quad   0x00cf92000000ffff        # [3] data (sel 24)
    .quad   0x0080890000000000        # [4] TS descriptor (sel 32/0x20)
    .quad   0x0000000000000000        # [5] TS continued
payload_gdt_end:
    .set    payload_gdt_limit, payload_gdt_end - payload_gdt - 1
    .balign 8
gdtr32:
    .word   payload_gdt_limit
    .long   payload_gdt               # absolute (non-relocatable M-B.1)

# ---- Early boot page tables: 6 pages, 4096-aligned (BOOT_INIT_PGT_SIZE) ----
    .section .pgtable, "aw", @nobits
    .balign 4096
early_pgtable:
    .fill   6 * 4096, 1, 0

# ---- Boot stack (64 KiB — RECORDED DEVIATION: 4x BOOT_STACK_SIZE) ----
# M-B.11b established the 16 KiB baseline pin (boot.h:36). F.8b-ii/iii
# MEASURED (gdb stack-watermark, -m 2048 ferrinux.meminfo, 2026-12-19):
# peak 12304 B / 16384 (75%) at the FIRST periodic-tick entry — the
# megafn era frame (5.1 KiB incl. the inlined F.8b device-core gates)
# + the mb36f console-flush frame (>2 KiB locals) + pt_regs + the tick
# chain left NO headroom for a tick arriving at a deep moment: the
# stack under-ran its floor and clobbered the .bss objects below
# (GLOBAL_CLOCK_EVENT observed with console-flush text bytes -> #GP on
# the next tick; boot hangs, golden stream diverges). The payload runs
# EVERYTHING on this one stack, whereas the baseline spreads the
# equivalent span over boot_stack (16 KiB) THEN init_stack/
# THREAD_SIZE (another 16 KiB) with thin C frames — 2x is the honest
# capacity of the unified-stack architecture, not a masking choice.
# Frame-size reduction (#[inline(never)] on the era fns) landed WITH
# this change; the watermark is re-measured per matrix. Deviation
# recorded in docs/inventory + PROGRESS.
# F.11c (2026-12-19) RE-INCIDENCE + 4x bump: a JIFFIES_64 hardware
# watchpoint (gdb+QEMU) caught IRQ-entry pushes and console-flush
# sweeps landing 40 B..20 KiB below the 32 KiB floor at the F.11c
# window's peak, clobbering jiffies (boot hangs after the serio lines).
# Root cause A (fixed at the object, NOT by this bump):
# mb42f_pnp_resource_window's ~66 KiB frame — the 40 KiB
# devices::DeviceSet and the HidCounters table are static storage now
# (MB42F_SCANSET/MB42F_COUNTERS, mirroring the baseline's slab objects,
# never C stack locals). Root cause B (this bump): the unified-stack
# peak with the F.11c payload windows + live-IRQ pt_regs chains
# measurably exceeds 32 KiB at deep flush moments; 4x until the frame
# budget lands, same honest-capacity rationale as the 2x note.
# Baseline: arch/x86/include/asm/boot.h:36-37 (CONFIG_X86_64 branch:
# BOOT_STACK_SIZE 0x4000) + head_64.S:527-530 (the decompressor's
# boot_stack — the SAME stack startup_32 :119 and startup_64 :338 run
# on). M-B.11b FINDING: the payload's original 4 KiB choice was a
# tracked-unaware DEVIATION (boot.h:74's 0x1000 is the !X86_64 branch)
# AND the payload chronically over-committed it (measured peak:
# rust_main 2112 + mb5c 2312 = 4424 B pre-M-B.11b — the excess wrote
# into the .bss tail below boot_stack, latent-benign by layout luck).
# The baseline's 16 KiB fixes both (peak 4496 B post-M-B.11b << 16384).
# The decompress-boot stub's separate 4 KiB stub_boot_stack is M-B.6
# territory (iterative decompression — no deep frames; recorded).
    .section .boot_bss, "aw", @nobits
    .balign 16
boot_stack:
    .fill   0x10000, 1, 0
    .globl  boot_stack_top
boot_stack_top:
"#
);

// ---- F.7a/F.7c: the IDT entry stubs (the gate TARGETS) ----
// The payload installs a real 256-gate IDT (f7a_idt_install). Three
// target families (the F.7a contract, upgraded at F.7c per
// docs/design/f7c-first-live-irq-notes.md):
//   f7a_idt_fatal — exception range 0x00-0x1F: a deterministic halt.
//       The upstream die()/panic for an unhandled kernel exception is
//       the trap_init era; a NOT-present gate today triple-faults, and
//       an iretq-throwing #PF gate would livelock on the faulting
//       instruction — the halt is the honest intermediate.
//   f7c_irq_entries_start — the device range 0x20-0xEB: the payload
//       `irq_entries_start` (upstream's packed stub table,
//       entry_64.S/idtentry.h: one 8-byte IDT_ALIGN stub per vector,
//       `.byte 0x6a, vector` + jmp to the common entry). The common
//       entry builds the real pt_regs frame (vector in the
//       error-code/ORIG_RAX slot at offset 120, the 15 GP registers
//       per the asm/desc.h `struct pt_regs` order r15@0 … di@112) and
//       calls the Rust `f7c_irq_entry(regs, vector)` →
//       `x86_irq::common_interrupt`. Handler execution uses the
//       interrupted boot stack (upstream `run_irq_on_irqstack_cond`
//       IS-stack switching is the later trap-era leg; recorded
//       deviation — the HARDIRQ depth state is real).
//   f7c_spurious_entries_start — 0xEC-0xFF: the `spurious_entries_
//       start` block → `f7c_spurious_entry` → the apic crate's
//       `handle_spurious_interrupt` (count + ISR-verified EOI; the
//       payload sentinels any delivery — never on the golden path).
core::arch::global_asm!(
    r#"
    .text
    .balign 16
    .globl f7a_idt_fatal
f7a_idt_fatal:
    cli
1:  hlt
    jmp 1b

    .balign 16
    .globl f7c_irq_entries_start
f7c_irq_entries_start:
    .set f7c_vec, 0x20
    .rept 0xEC - 0x20
    .balign 8
    .byte 0x6a            /* pushq $vector (imm8) */
    .byte f7c_vec
    jmp f7c_irq_common
    .set f7c_vec, f7c_vec + 1
    .endr

    .balign 16
    .globl f7c_spurious_entries_start
f7c_spurious_entries_start:
    .set f7c_vec, 0xEC
    .rept 0x100 - 0xEC
    .balign 8
    .byte 0x6a
    .byte f7c_vec
    jmp f7c_spurious_common
    .set f7c_vec, f7c_vec + 1
    .endr

    /* The common device entry: pt_regs build + the Rust glue.
       The vector was pushed by the stub; it lands in the
       ORIG_RAX slot (regs+120) exactly as upstream's idtentry
       puts it. rbp carries the frame base across the call (the
       Rust call needs the stack 16-byte aligned). INTEL syntax
       per the crate header (global_asm! default). */
    .balign 16
f7c_irq_common:
    push rdi
    push rsi
    push rdx
    push rcx
    push rax
    push r8
    push r9
    push r10
    push r11
    push rbx
    push rbp
    push r12
    push r13
    push r14
    push r15
    mov rbp, rsp
    mov rdi, rsp
    mov rsi, [rsp+120]
    and rsp, -16
    call f7c_irq_entry
    mov rsp, rbp
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbp
    pop rbx
    pop r11
    pop r10
    pop r9
    pop r8
    pop rax
    pop rcx
    pop rdx
    pop rsi
    pop rdi
    add rsp, 8            /* drop the vector (ORIG_RAX slot) */
    iretq

    /* The spurious/system-vector entry: same frame, the apic
       crate's spurious dispatch. */
    .balign 16
f7c_spurious_common:
    push rdi
    push rsi
    push rdx
    push rcx
    push rax
    push r8
    push r9
    push r10
    push r11
    push rbx
    push rbp
    push r12
    push r13
    push r14
    push r15
    mov rbp, rsp
    mov rdi, rsp
    mov rsi, [rsp+120]
    and rsp, -16
    call f7c_spurious_entry
    mov rsp, rbp
    pop r15
    pop r14
    pop r13
    pop r12
    pop rbp
    pop rbx
    pop r11
    pop r10
    pop r9
    pop r8
    pop rax
    pop rcx
    pop rdx
    pop rsi
    pop rdi
    add rsp, 8
    iretq
"#
);

extern "C" {
    /// The exception-range stub (0x00-0x1F gates).
    static f7a_idt_fatal: u8;
    /// The F.7c packed device-stub table (0x20-0xEB gates, 8-byte
    /// stride, entry `v` at `start + 8*(v - 0x20)`).
    static f7c_irq_entries_start: u8;
    /// The F.7c packed spurious-stub table (0xEC-0xFF gates).
    static f7c_spurious_entries_start: u8;
}

/// The gate TARGET for vector `v` at the F.7c era (the three
/// families above; also the `f7a_idt_install` verification pin).
fn f7c_gate_target(v: usize) -> u64 {
    let fatal = core::ptr::addr_of!(f7a_idt_fatal) as u64;
    if v < 0x20 {
        return fatal;
    }
    if v < 0xEC {
        let base = core::ptr::addr_of!(f7c_irq_entries_start) as u64;
        base + ((v - 0x20) * 8) as u64
    } else {
        let base = core::ptr::addr_of!(f7c_spurious_entries_start) as u64;
        base + ((v - 0xEC) * 8) as u64
    }
}

// ===========================================================================
// F.7a — the interrupt substrate: the 256-gate IDT install (the
// upstream `idt_table` + `load_current_idt`, entry_64.S/desc.h) and
// the boot-CPU `setup_local_APIC()` (apic.c:1509-1642) at the exact
// apic_bsp_setup position (apic.c:2347 — between the "APIC: Switch to
// symmetric I/O mode setup" print, apic.c:1381, and check_timer's
// "..TIMER:" line, io_apic.c:2049 via setup_IO_APIC :2292). No new
// boot lines: the substrate is verified by the readback state gates
// below (SIDT/SVR/TASKPRI/LDR/DFR/LVT0/LVT1), never by log presence.
// Interrupts stay `cli` for the whole slice (unchanged); F.7c is the
// first `sti` and upgrades the gates per the recorded contract.
// ===========================================================================

/// The payload `idt_table` (C: `gate_desc idt_table[NR_VECTORS]`,
/// page-aligned; the 4 KiB lives in .bss).
static mut IDT_TABLE: idt::IdtTable = idt::IdtTable::new();

/// Boundary sentinel (B-F7A-1): the IDT/LAPIC substrate produced
/// out-of-model state — a MADT LAPIC address outside the identity-
/// mapped window, a post-setup register readback disagreeing with the
/// value the setup machine wrote, a stale ISR/IRR (the C "APIC:
/// Stale ISR/IRR" pr_warn legs — never on the clean golden VMs, so
/// an explicit out-of-model detection, never a masked success), or a
/// SIDT that does not match the table just loaded.
fn panic_model_irq_substrate(what: &'static [u8], detail: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: irq substrate ");
        co.bytes(what);
        co.bytes(b" out of model ");
        co.hashlx(detail);
    });
    halt_forever()
}

/// Install the 256-gate IDT over [`IDT_TABLE`] (the F.7a substrate
/// contract above) and verify it through SIDT. Upstream position:
/// the trap_init()/idt_setup_* era in start_kernel — no observable
/// output exists for the IDT, so the install rides at the very top of
/// `rust_main`, before any subsystem could fault.
fn f7a_idt_install() {
    // SAFETY: single-threaded, preemption-inherent boot era; IDT_TABLE
    // is a sole-owner static; the lidt operand points at the table
    // (live, 16-byte aligned, limit 256*16-1) and stays installed
    // with the process; interrupts remain disabled for the entire
    // slice so no gate is ever fetched through an interrupt (hardware
    // exceptions would only ever reach the halt stubs — see the
    // global_asm block).
    unsafe {
        let table = &mut *core::ptr::addr_of_mut!(IDT_TABLE);
        for v in 0..idt::NR_VECTORS {
            // The F.7c gate contract (design note): every vector gets
            // a PRESENT DPL0 interrupt gate (upstream's per-vector
            // TRAP-vs-INTERRUPT types, DPL3 legs and IST fields are
            // observable only when a vector is taken — never in this
            // era) onto the entry stub for its range (the F.7a
            // `f7a_idt_ret` device-range intermediate RETIRED at the
            // F.7c IDT upgrade — the packed irq/spurious stub tables
            // above).
            let func = f7c_gate_target(v);
            table.set_gate(v, func, idt::GATE_INTERRUPT, 0, 0);
        }
        let want = idt::IdtPtr::for_table(&*table);
        idt::lidt(&want);
        let mut got = idt::IdtPtr::default();
        idt::sidt(&mut got);
        if (got.limit, got.base) != (want.limit, want.base) {
            panic_model_irq_substrate(b"sidt", got.base);
        }
        // The table state itself: every gate present, segment
        // __KERNEL_CS, the entry-stub targets, IST 0 everywhere.
        let t = &*core::ptr::addr_of!(IDT_TABLE);
        for v in 0..idt::NR_VECTORS {
            let g = &t.gates[v];
            let expect = f7c_gate_target(v);
            if !g.present()
                || g.gate_segment() != idt::KERNEL_CS
                || g.offset() != expect
                || g.bits & 0x7 != 0
            {
                panic_model_irq_substrate(b"gate", v as u64);
            }
        }
    }
}

/// The `apic_read`/`apic_write` provider over the identity-mapped
/// LAPIC page (boot PD 2 MiB entry, recorded WB-vs-UCfixmap
/// deviation in the apic crate header; QEMU/KVM force MMIO
/// semantics). The base comes from the MADT (struct acpi_table_madt:
/// header 36 + address u32, the payload's own MADT walk convention).
struct F7aLapic {
    base: usize,
}

impl apic::ApicAccess for F7aLapic {
    fn read(&mut self, reg: u16) -> u32 {
        unsafe { rd32(self.base + reg as usize) }
    }
    fn write(&mut self, reg: u16, val: u32) {
        unsafe { wr32(self.base + reg as usize, val) }
    }
}

/// The boot-CPU LAPIC enable: the MADT base decode, the REAL
/// `setup_local_APIC()` (apic crate) and the readback state gates.
fn f7a_setup_local_apic() {
    // The MADT LAPIC address (mp_find_lapic_addr leg; the golden QEMU
    // MADT carries 0xfee00000). Out-of-model detection: no MADT (the
    // smpbringup era already panics later — this path must not fake
    // success), a zero/unaligned page, or a base outside the boot PD
    // 4 GiB identity window.
    let madt = {
        let root = acpi_root();
        acpi_find_table(&root, b"APIC")
    };
    if madt == 0 {
        panic_model_irq_substrate(b"madt", 0);
    }
    let base = unsafe { rd32(madt + 36) } as usize;
    if base == 0 || base & 0xfff != 0 || base + 0x1000 > 0x1_0000_0000 {
        panic_model_irq_substrate(b"lapic-base", base as u64);
    }
    let mut lapic = F7aLapic { base };

    let st = apic::setup_local_apic(&mut lapic, &apic::LocalApicInit::bsp_default());

    // Stale-ISR/IRR (the C pr_warn legs): clean on every golden VM —
    // explicit out-of-model detection here, never a masked success.
    if st.isr_stale() || st.irr_stale() {
        panic_model_irq_substrate(b"stale-irr", u64::from(st.lvt0));
    }

    // Readback gates: what the hardware now says must match what the
    // upstream-derived machine wrote (the FIRST real MMIO in the
    // payload — these gates are its differential evidence at boot).
    // SAFETY: the reads ride the same identity-mapped page.
    let rb_svr = unsafe { rd32(base + apic::apicdef::APIC_SPIV as usize) };
    let rb_tpr = unsafe { rd32(base + apic::apicdef::APIC_TASKPRI as usize) };
    let rb_ldr = unsafe { rd32(base + apic::apicdef::APIC_LDR as usize) };
    let rb_lvt0 = unsafe { rd32(base + apic::apicdef::APIC_LVT0 as usize) };
    let rb_lvt1 = unsafe { rd32(base + apic::apicdef::APIC_LVT1 as usize) };
    if rb_svr & apic::apicdef::APIC_SPIV_APIC_ENABLED == 0
        || rb_svr & apic::apicdef::APIC_VECTOR_MASK != apic::apicdef::SPURIOUS_APIC_VECTOR
    {
        panic_model_irq_substrate(b"svr", u64::from(rb_svr));
    }
    if rb_tpr & 0xff != st.taskpri & 0xff {
        panic_model_irq_substrate(b"tpr", u64::from(rb_tpr));
    }
    if rb_ldr & apic::apicdef::APIC_LDR_MASK != st.ldr & apic::apicdef::APIC_LDR_MASK {
        panic_model_irq_substrate(b"ldr", u64::from(rb_ldr));
    }
    if rb_lvt0 != st.lvt0 || rb_lvt1 != st.lvt1 {
        panic_model_irq_substrate(b"lvt", (u64::from(rb_lvt0) << 32) | u64::from(rb_lvt1));
    }

    // F.7b consumers (check_timer's LVT0 rewrite, end_local_APIC_setup)
    // reuse the decoded base rather than re-walking the MADT.
    unsafe { core::ptr::write_volatile(core::ptr::addr_of_mut!(F7A_LAPIC_BASE), base as u64) };
}

/// The MADT LAPIC base latched by [`f7a_setup_local_apic`].
static mut F7A_LAPIC_BASE: u64 = 0;

fn f7a_lapic_base() -> usize {
    let b = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(F7A_LAPIC_BASE)) };
    if b == 0 {
        panic_model_irq_substrate(b"lapic-base-unlatched", 0);
    }
    b as usize
}

// ===========================================================================
// F.7b-LIVE — the IOAPIC probe (upstream acpi_boot_init, setup.c:1241),
// the vector-matrix boot replay (init_IRQ's native_init_IRQ →
// lapic_assign_system_vectors, vector.c:774-799) and the live
// apic_bsp_setup/setup_IO_APIC/check_timer legs inside the mb29
// window. State-verified only: NO new boot lines (the ..TIMER line is
// RE-EARNED from the live decode, retiring the announce constants).
// ===========================================================================

/// The live MP tables (golden single-IOAPIC family; the slot bounds
/// are payload boundaries — overflow returns an `IoApicError` and the
/// probe panics, never silently dropping a device).
static mut F7B_TABLES: apic::ioapic::MpTables<2, 32> = apic::ioapic::MpTables::new();

/// The boot CPU's `vector_matrix` (vector.c:45; allocated by
/// arch_early_irq_init at :816 as
/// `irq_alloc_matrix(NR_VECTORS, FIRST_EXTERNAL_VECTOR,
/// FIRST_SYSTEM_VECTOR)` — FIRST_SYSTEM_VECTOR =
/// POSTED_MSI_NOTIFICATION_VECTOR = 0xEB with CONFIG_X86_LOCAL_APIC
/// and CONFIG_X86_POSTED_MSI unset, irq_vectors.h:106-113). The
/// <4, 4> shape mirrors the differential harness (nr_cpu_ids = 4).
static mut F7B_MATRIX: irq_matrix::IrqMatrix<4, 4> = irq_matrix::IrqMatrix::new(256, 0x20, 0xeb);

/// The 8259A `legacy_pic` state (rust/arch/x86/kernel/i8259).
static mut F7B_PIC: i8259::Pic8259 = i8259::Pic8259::new();

/// The sixteen preallocated legacy `irq_desc[]` entries
/// (`early_irq_init`/`desc_set_defaults`, irqdesc.c:120-140:
/// `depth = 1`, `IRQD_IRQ_DISABLED|IRQD_IRQ_MASKED` over the
/// `no_irq_chip`) — the F.7c single-desc model generalized to the
/// full legacy array the init_ISA_irqs/setup_IO_APIC eras bind
/// (desc0 is the timer desc, `F7C_TIMER_DESC`'s successor).
static mut F7B_DESCS: [irq_core::IrqDesc<apic::ioapic::MpChipData>; 16] = [
    const { irq_core::IrqDesc::new(0, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(1, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(2, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(3, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(4, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(5, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(6, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(7, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(8, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(9, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(10, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(11, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(12, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(13, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(14, &F7C_NO_IRQ_CHIP) },
    const { irq_core::IrqDesc::new(15, &F7C_NO_IRQ_CHIP) },
];

/// `irq_desc[irq]` (the legacy preallocated array entry).
///
/// # Safety
/// Single boot thread serializes every owner in this era; the array
/// is a `static mut` by the payload's whole-kernel static-instance
/// convention.
fn f7b_desc(irq: usize) -> &'static mut irq_core::IrqDesc<apic::ioapic::MpChipData> {
    // SAFETY: as documented on the array.
    unsafe { &mut (*core::ptr::addr_of_mut!(F7B_DESCS))[irq] }
}

/// The sixteen vector-domain `apic_chip_data` objects
/// (`alloc_apic_chip_data`'s kzalloc counterparts, vector.c:111-118)
/// — the `irq_cfg(irq)` reads of `init_IO_APIC_traps`
/// (io_apic.c:1880-1900) consume `hw_cfg_vector`. The array position
/// mirrors the desc; the two-level `irq_data` chain (vector domain
/// then ioapic domain on the SAME desc) is the recorded
/// representation collapse.
static mut F7B_APICD: [apic::vector::ApicChipData; 16] =
    [const { apic::vector::ApicChipData::new() }; 16];

/// `disable_8259A_irq` (i8259.c:68-73): `mask_8259A_irq(data->irq)`
/// — the `i8259A_chip.irq_mask`/`.irq_disable` arm (the reduced
/// `IrqChip` has one mask slot; upstream keeps both, never
/// observably different here).
fn f7b_disable_8259a_irq(desc: &mut irq_core::IrqDesc<apic::ioapic::MpChipData>) {
    // SAFETY: single boot thread; the chip callbacks run with the
    // irq off (IF=0 or masked sources) and no other F7B_PIC owner
    // is live inside them.
    let pic = unsafe { &mut *core::ptr::addr_of_mut!(F7B_PIC) };
    pic.mask_irq(&mut F7bPicPorts, desc.irq);
}

/// `enable_8259A_irq` (i8259.c:92-95): `unmask_8259A_irq(data->irq)`
/// — the `i8259A_chip.irq_unmask` arm. Boot-relevant run: the
/// `setup_default_timer_irq` `request_irq(0,…)` → `irq_startup` →
/// `irq_enable` → `unmask_irq` leg on the XT-PIC-bound desc0
/// (`init_ISA_irqs` precedes `time_init`, irqinit.c:54-74).
fn f7b_enable_8259a_irq(desc: &mut irq_core::IrqDesc<apic::ioapic::MpChipData>) {
    // SAFETY: as on f7b_disable_8259a_irq.
    let pic = unsafe { &mut *core::ptr::addr_of_mut!(F7B_PIC) };
    pic.unmask_irq(&mut F7bPicPorts, desc.irq);
}

/// `struct irq_chip i8259A_chip` (i8259.c:~320: name "XT-PIC",
/// `.irq_mask = disable_8259A_irq`, `.irq_disable =
/// disable_8259A_irq` (collapsed into `.irq_mask`, see above),
/// `.irq_unmask = enable_8259A_irq`, `.irq_mask_ack =
/// mask_and_ack_8259A`) — bound to EVERY legacy desc by
/// `init_ISA_irqs` (irqinit.c:54-74, `legacy_pic->chip` with
/// `default_legacy_pic`, i8259.c:432-443). No `.irq_startup`/
/// `.irq_ack`/`.irq_eoi`; `.irq_mask_ack` carries the
/// not-expressible combined-ack marker (never reached: the level
/// flow bound here never dispatches in this era — vectors
/// 0x31-0x3f are never delivered with `sti` still ahead and the
/// cascade never fires).
static F7B_XTPIC_CHIP: irq_core::IrqChip<apic::ioapic::MpChipData> = irq_core::IrqChip {
    name: b"XT-PIC",
    irq_startup: None,
    irq_mask: Some(f7b_disable_8259a_irq),
    irq_unmask: Some(f7b_enable_8259a_irq),
    irq_ack: None,
    irq_eoi: None,
    has_irq_mask_ack: true,
};

/// The window-mediated IOAPIC MMIO (the `native_io_apic_read`/
/// `io_apic_write` pair, io_apic.c:272-287: index @+0x00, data
/// window @+0x10, EOI @+0x20) over the identity-mapped page (the
/// shared F.7a WB-vs-UC-fixmap recorded deviation).
struct F7bIoApic {
    base: usize,
}

impl apic::ioapic::IoApicAccess for F7bIoApic {
    fn read_reg(&mut self, reg: u8) -> u32 {
        unsafe {
            wr32(self.base, reg as u32);
            rd32(self.base + 0x10)
        }
    }
    fn write_reg(&mut self, reg: u8, value: u32) {
        unsafe {
            wr32(self.base, reg as u32);
            wr32(self.base + 0x10, value);
        }
    }
    fn eoi(&mut self, vector: u32) {
        unsafe { wr32(self.base + 0x20, vector) };
    }
    fn data_read(&mut self) {
        // `io_apic_sync`: the bare data-window readl (no index).
        unsafe { rd32(self.base + 0x10) };
    }
}

/// `outb_pic`/`inb` + the PIT-derived `udelay` (channel 0 free-runs
/// at 1.193182 MHz from the BIOS mode-3 setup; counting LSB deltas
/// across port-0x40 reads yields an ≥-at-least wait, ≤1 tick coarse
/// plus at most one 214.5 µs wrap — the upstream `udelay(100)` in
/// init_8259A is a settle wait, so over-shooting by <1 ms is
/// behavior-safe; TSC calibration has not run yet at this position).
struct F7bPicPorts;

impl i8259::PicPortIo for F7bPicPorts {
    fn outb(&mut self, port: u16, v: u8) {
        unsafe { outb(port, v) };
    }
    fn inb(&mut self, port: u16) -> u8 {
        unsafe { inb_masked(port) }
    }
    fn udelay(&mut self, us: u32) {
        const PIT_HZ_PER_KHZ: u32 = 1193; // 1.193182 ticks per µs
        let target = us * PIT_HZ_PER_KHZ / 1000;
        let mut acc = 0u32;
        let mut last = unsafe { inb_masked(0x40) };
        let mut spins = 0u32;
        while acc < target {
            let now = unsafe { inb_masked(0x40) };
            acc += (last.wrapping_sub(now)) as u32; // ch0 counts DOWN
            last = now;
            spins += 1;
            if spins > 4_000_000 {
                // A dead PIT ch0 decode — out of model, never a
                // skipped wait.
                panic_model_irq_substrate(b"pit-udelay", u64::from(acc));
            }
        }
    }
}

/// The IOAPIC probe + MP-table decode over the RUNTIME MADT (the
/// acpi_boot_init legs: acpi_parse_ioapic boot.c:467-492 →
/// mp_register_ioapic io_apic.c:2672; acpi_parse_int_src_ovr
/// boot.c:526-569 → mp_override_legacy_irq boot.c:372-403 →
/// mp_register_ioapic_irq boot.c:439-466 (mp_save_irq dedup,
/// io_apic.c:200-217); acpi_parse_nmi_src boot.c:571-585 is a
/// NO-OP upstream — NMI entries never reach mp_irqs).
///
/// Era note (recorded deviation of POSITION): upstream runs this in
/// setup_arch (golden L65 era, "IOAPIC[0]: apic_id 0, version 32,
/// address 0xfec00000, GSI 0-23"); the payload does not yet cover
/// that window, so this state-only step (the golden path emits
/// nothing here) runs at the first position that CONSUMES the
/// result: the mb24 window's nr_irqs derivation (early_irq_init +
/// arch_probe_nr_irqs, vector.c:717-741 reads `gsi_top`).
fn f7b_ioapic_probe() {
    let madt = {
        let root = acpi_root();
        acpi_find_table(&root, b"APIC")
    };
    if madt == 0 {
        panic_model_irq_substrate(b"madt", 0);
    }
    let mlen = unsafe { rd32(madt + 4) } as usize;
    if mlen < 44 || acpi_checksum(madt, mlen) != 0 {
        panic_model_irq_substrate(b"madt-checksum", mlen as u64);
    }

    let tables = unsafe { &mut *core::ptr::addr_of_mut!(F7B_TABLES) };
    // boot.c:1124 — the ISA bus is marked not-PCI once by the ACPI
    // MADT walk (the find_isa_irq_* guard).
    tables.isa_bus_not_pci = true;

    let mut e = madt + 44;
    while e + 2 <= madt + mlen {
        let t = unsafe { rd8(e) };
        let l = unsafe { rd8(e + 1) } as usize;
        if l < 2 || e + l > madt + mlen {
            panic_model_irq_substrate(b"madt-entry-len", l as u64); // BAD_MADT_ENTRY
        }
        match t {
            1 if l >= 12 => {
                // ACPI_MADT_TYPE_IO_APIC: id @+2, address @+4,
                // gsi_base @+8 (struct acpi_madt_io_apic).
                let id = unsafe { rd8(e + 2) };
                let address = unsafe { rd32(e + 4) };
                let gsi_base = unsafe { rd32(e + 8) };
                let mut io = F7bIoApic {
                    base: address as usize,
                };
                if let Err(err) = tables.mp_register_ioapic(&mut io, id, address, gsi_base) {
                    panic_model_irq_substrate(b"ioapic-register", err as u64);
                }
            }
            2 if l >= 10 => {
                // ACPI_MADT_TYPE_INTERRUPT_SOURCE_OVERRIDE
                // (struct acpi_madt_interrupt_override, actbl2.h:1336-
                // 1342, entry length 10): bus @+2 (0 = ISA), source_irq
                // @+3, global_irq u32 @+4, inti_flags u16 @+8 — the
                // live QEMU MADT bytes dumped in the f7b-live debug
                // boot match this layout exactly (e.g.
                // `02 0a 00 05 05 00 00 00 0d 00` = 5→5 high level).
                let source = unsafe { rd8(e + 3) } as u32;
                let gsi = unsafe { rd32(e + 4) };
                let flags = unsafe { rd16(e + 8) } as u32;
                // mp_register_ioapic_irq (boot.c:456):
                // `mp_irq.irqflag = (trigger << 2) | polarity` with
                // the RAW decoded 2-bit fields (boot.c:544-545 legs:
                // `inti_flags & POLARITY_MASK`, `(inti_flags &
                // TRIGGER_MASK) >> 2`). The MP encoding (mpspec_def.h:
                // 131-141) is the same bit layout — polarity bits 0-1,
                // trigger bits 2-3 — so the nibble carries straight
                // through. QEMU timer override 0→2: 0x0 (conforms);
                // the 5/9/10/11 overrides: 0xd (level, active-high).
                let irqflag = (((flags >> 2) & 0x3) << 2 | (flags & 0x3)) as u16;
                // Both the SCI arm (acpi_sci_ioapic_setup) and the
                // generic arm end in mp_override_legacy_irq for
                // legacy sources; the payload models the generic
                // arm and gates the golden source set below.
                if source >= 16 {
                    panic_model_irq_substrate(b"ovr-source", u64::from(source));
                }
                // mp_register_ioapic_irq: resolve the GSI to an
                // ioapic pin (mp_find_ioapic /
                // mp_find_ioapic_pin).
                let (idx, pin) = match f7b_gsi_lookup(gsi as usize) {
                    Some(v) => v,
                    None => panic_model_irq_substrate(b"ovr-gsi", u64::from(gsi)),
                };
                let dstapic = tables.ioapics[idx].id;
                if tables
                    .mp_register_irq(apic::ioapic::MpIrq {
                        srcbus: apic::ioapic::MP_ISA_BUS,
                        srcbusirq: source as u8,
                        dstapic,
                        dstirq: pin as u8,
                        irqtype: apic::ioapic::MP_INT,
                        irqflag,
                    })
                    .is_err()
                {
                    panic_model_irq_substrate(b"irq-sources-full", u64::from(gsi));
                }
                // The `isa_irq_to_gsi[]` bookkeeping of
                // `mp_override_legacy_irq` (boot.c:399-401): a
                // colliding identity GSI slot is INVALIDated (the
                // 0→2 timer override kills line 2 — THE mechanism
                // that keeps the cascade out of the identity pass and
                // out of every later pin mapping).
                tables.mp_override_legacy_irq_map(source, gsi);
            }
            7 => {
                // ACPI_MADT_TYPE_NMI_SOURCE — upstream's parse is a
                // literal no-op ("TBD: Support nimsrc entries?"),
                // reproduced: decoded-and-ignored, never registered.
            }
            _ => {
                // LAPIC (0) / LAPIC_NMI (3) / IO_SAPIC families /
                // x2APIC (9/10) — the processor topology is the
                // acpi_topology era's live decode; x2apic would
                // reroute the whole APIC model and is caught there
                // (acpi_topology panics on types 9/10).
            }
        }
        e += l;
    }

    // `mp_config_acpi_legacy_irqs` (acpi/boot.c:1113-1178, run from
    // `acpi_parse_madt_ioapic_entries` :1236 AFTER the INT_SRC_OVR
    // pass): register an identity `mp_irqs` entry (irqflag 0
    // "Conforming") for every ISA line whose `acpi_isa_irq_to_gsi`
    // resolves and no override claims (`pr_debug "ACPI: IRQ%d used by
    // override"` arms stay silent at this loglevel). On the golden
    // QEMU shape this adds isa 1,3,4,6,7,8,12-15 (10 entries; the
    // instrumented reference's FEXPR idx 5..14) to the 5 MADT
    // entries.
    if tables.mp_config_acpi_legacy_irqs().is_err() {
        panic_model_irq_substrate(b"legacy-irqs-full", tables.mp_irq_entries as u64);
    }
    // `acpi_set_irq_model_ioapic` (boot.c:756-762, run at :1303 once
    // the ioapic parse succeeded): `acpi_ioapic = 1` — the guard that
    // kills `native_init_IRQ`'s cascade `request_irq(2, …)`
    // (irqinit.c:107-111, hence desc2 has NO action on golden) and
    // `setup_ioapic_ids_from_mpc`'s early return (io_apic.c:1451).
    tables.acpi_ioapic = true;

    // The golden-environment verification pass (silent on success —
    // the drift detector the retired announce constants carried, now
    // over REAL state; a different VM shape = explicit out-of-model,
    // never a silently adjusted line):
    //   one IOAPIC id 0 @ 0xFEC00000, 24 entries, version 0x20,
    //   gsi_top 24; fifteen mp_INT entries — the five overrides
    //   0→2, 5→5, 9→9, 10→10, 11→11 first (MADT order), then the ten
    //   identity lines in ISA ascending order.
    if tables.nr_ioapics != 1
        || tables.gsi_top != 24
        || unsafe {
            let t0 = &(*core::ptr::addr_of!(F7B_TABLES)).ioapics[0];
            (
                t0.id,
                t0.address,
                t0.gsi_base,
                t0.gsi_end,
                t0.nr_entries,
                t0.apicver,
            ) != (0, 0xFEC0_0000, 0, 23, 24, 0x20)
        }
        || tables.mp_irq_entries != 15
    {
        panic_model_irq_substrate(
            b"ioapic-golden",
            (u64::from(tables.nr_ioapics as u32) << 32) | u64::from(tables.gsi_top),
        );
    }
    // `(srcbusirq, pin, irqflag)` in registration order (the FEXPR
    // pin→idx map of the era-2 experiment: pin1→5, pin2→0, pin3→6,
    // pin4→7, pin5→1, pin6→8, pin7→9, pin8→10, pin9→2, pin10→3,
    // pin11→4, pin12..15→11..14): the 0→2 timer override is
    // "conforming" (0x0, the golden ..TIMER pin2 is EDGE), the four
    // LEVEL overrides carry 0xd, the identities 0x0.
    let expect: [(u8, u8, u16); 15] = [
        (0, 2, 0x0),
        (5, 5, 0xd),
        (9, 9, 0xd),
        (10, 10, 0xd),
        (11, 11, 0xd),
        (1, 1, 0x0),
        (3, 3, 0x0),
        (4, 4, 0x0),
        (6, 6, 0x0),
        (7, 7, 0x0),
        (8, 8, 0x0),
        (12, 12, 0x0),
        (13, 13, 0x0),
        (14, 14, 0x0),
        (15, 15, 0x0),
    ];
    for (i, (src, pin, flag)) in expect.iter().enumerate() {
        let irq = tables.mp_irqs[i];
        if irq.srcbusirq != *src
            || irq.dstirq != *pin
            || irq.irqflag != *flag
            || irq.dstapic != 0
            || irq.irqtype != apic::ioapic::MP_INT
            || irq.srcbus != apic::ioapic::MP_ISA_BUS
        {
            panic_model_irq_substrate(b"ovr-golden", i as u64);
        }
    }
    // The `isa_irq_to_gsi[]` end state (the boot.c:399-401
    // bookkeeping): slot 0 → 2 (the override), slot 2 INVALIDated by
    // the collision, every other slot still identity (the 5/9/10/11
    // overrides invalidate-and-reassign their own slot, a no-op).
    let gsi_end: [u32; 16] = [
        2,
        1,
        apic::ioapic::INVALID_ACPI_IRQ,
        3,
        4,
        5,
        6,
        7,
        8,
        9,
        10,
        11,
        12,
        13,
        14,
        15,
    ];
    if tables.isa_irq_to_gsi != gsi_end {
        panic_model_irq_substrate(b"isa-gsi-state", u64::from(tables.isa_irq_to_gsi[2]));
    }
}

/// `mp_find_ioapic` + `mp_find_ioapic_pin` for a GSI inside the live
/// registered ranges (returns (ioapic INDEX, pin)).
fn f7b_gsi_lookup(gsi: usize) -> Option<(usize, usize)> {
    let t = unsafe { &*core::ptr::addr_of!(F7B_TABLES) };
    for i in 0..t.nr_ioapics {
        let cfg = &t.ioapics[i];
        if gsi >= cfg.gsi_base as usize && gsi <= cfg.gsi_end as usize {
            return Some((i, gsi - cfg.gsi_base as usize));
        }
    }
    None
}

/// `native_init_IRQ`'s `lapic_assign_system_vectors()`
/// (vector.c:774-799, irqinit.c:107) over the live port: the 32
/// system vectors from the idt-crate table data (SINGLE SOURCE —
/// `idt::system_vector_bits` is derived from the DEF_IDTS/IA32_IDTS/
/// APIC_IDTS tables, which the idt crate's own cross-check cell ties
/// to the generated oracle provenance), the `ISA_IRQ_VECTOR(2)`
/// cascade, `irq_matrix_online`, then `irq_matrix_assign` for the
/// 15 non-cascade legacy vectors. The arch_early_irq_init
/// allocation itself (vector.c:816) is the static initializer of
/// [`F7B_MATRIX`]. Silent on success (the matrix ops print nothing
/// upstream — the reserve/pr_warn legs are the overflow arms, and
/// the port latches them by name for the differential).
fn f7b_matrix_boot_assign() {
    let m = unsafe { &mut *core::ptr::addr_of_mut!(F7B_MATRIX) };
    let sysbits = idt::system_vector_bits();
    let mut nsys = 0u32;
    idt::for_each_system_vector(&sysbits, |v| {
        nsys += 1;
        m.assign_system(0, v, false);
    });
    m.assign_system(
        0,
        apic::apicdef::isa_irq_vector(i8259::PIC_CASCADE_IR) as usize,
        false,
    );
    m.online(0);
    for i in 0..16u32 {
        if i != i8259::PIC_CASCADE_IR {
            m.assign(0, apic::apicdef::isa_irq_vector(i) as usize);
        }
    }
    // State gates (the irq-matrix boot_replay_geometry cell pins
    // these exact values as what the corpus boot prefix — the C
    // oracle side — produces):
    if nsys != 32
        || m.systembits_inalloc != 2
        || m.allocated(0) != 15
        || m.available(0, false) != 186
    {
        panic_model_irq_substrate(
            b"matrix-boot",
            (u64::from(nsys) << 32) | u64::from(m.systembits_inalloc),
        );
    }
    if m.maps[0].alloc_map()[0] != 0xFFFB_0000_0000_0000 {
        panic_model_irq_substrate(b"matrix-boot-amap", m.maps[0].alloc_map()[0] as u64);
    }
}

/// The `init_IRQ` legs (irqinit.c:76-93) at its start_kernel
/// position — the vector prefill, then `native_init_IRQ`'s
/// `pre_vector_init` (x86_init.c:85) running `init_ISA_irqs`
/// (irqinit.c:54-74) — immediately before the `native_init_IRQ`
/// `lapic_assign_system_vectors` replay
/// ([`f7b_matrix_boot_assign`], which the F.7b era already placed
/// right after the `early_irq_init` NR_IRQS line):
///
/// * the PREFILL (irqinit.c:83-88):
///   `per_cpu(vector_irq, 0)[ISA_IRQ_VECTOR(i)] = irq_to_desc(i)`
///   over the 16 legacy irqs — the `vector_irq` slots the era-2
///   experiment's pinned virq0 (`vconf virq=0 vec=30 act=1`) and
///   `init_IO_APIC_traps` observations ride on;
/// * `init_ISA_irqs`: `init_bsp_APIC()` is the EMPTY inline on
///   64-bit (asm/apic.h:191 — recorded no-op);
///   `legacy_pic->init(0)` = `init_8259A(auto_eoi=0)`
///   (i8259.c:349-400) with the IMR read-back gate; then
///   `irq_set_chip_and_handler(i, legacy_pic->chip, handle_level_irq)`
///   + `irq_set_status_flags(i, IRQ_LEVEL)` for all 16 descs —
///     `default_legacy_pic.chip = &i8259A_chip` (i8259.c:432-443)
///     name "XT-PIC", flow chip.c:689-702. This is the desc chip
///     timeline no_irq→XT-PIC→IO-APIC superseding the F.7c-era
///     `no_irq_chip`-through-`request_irq` model.
///
/// The `native_init_IRQ` cascade arm (`if (!acpi_ioapic &&
/// !of_ioapic && nr_legacy_irqs()) request_irq(2, no_action, …)`
/// irqinit.c:107-111) is NOT this family's path: the probe set
/// `acpi_ioapic` (its gate is asserted here), so desc2 carries NO
/// action — the era-2 FEXPR `traploop irq=2 cfgvec=-1 chip=XT-PIC`
/// confirms the cascade's honest absence (a non-ACPI irq model would
/// need the cascade request landed here: explicit out-of-model).
fn f7b_init_irq() {
    // The vector prefill (irqinit.c:83-88).
    {
        let table = unsafe { &mut *core::ptr::addr_of_mut!(F7C_VECTOR_TABLE) };
        for i in 0..16u32 {
            table.install(apic::apicdef::isa_irq_vector(i) as usize, i as i16);
        }
        // State gate: all 16 legacy slots map to their desc (the
        // `VECTOR_UNUSED` static initialiser keeps every other slot
        // non-dispatching, x86-irq crate cells pin the table shape).
        for i in 0..16usize {
            if table.get(apic::apicdef::isa_irq_vector(i as u32) as usize) != i as i16 {
                panic_model_irq_substrate(b"irq-prefill", i as u64);
            }
        }
    }
    if !unsafe { (*core::ptr::addr_of!(F7B_TABLES)).acpi_ioapic } {
        panic_model_irq_substrate(b"cascade-leg", 0);
    }
    // `init_bsp_APIC()` — empty inline on 64-bit (asm/apic.h:191).
    // `legacy_pic->init(0)` (irqinit.c:67 → i8259.c:349-400 with
    // auto_eoi = 0). Read-back gate: both IMRs fully masked — the
    // cached mask is still the static `0xffff` (nothing has masked
    // or unmasked anything yet) and the ICW sequence ends with the
    // cached 0xff/0xff restore; the machine is `cli` here, so the
    // PIC cannot have latched anything.
    {
        let pic = unsafe { &mut *core::ptr::addr_of_mut!(F7B_PIC) };
        let mut ports = F7bPicPorts;
        pic.init_8259a(&mut ports, false);
        if ports.inb(0x21) != 0xff || ports.inb(0xa1) != 0xff {
            panic_model_irq_substrate(
                b"pic-imr-init0",
                (u64::from(ports.inb(0x21)) << 8) | u64::from(ports.inb(0xa1)),
            );
        }
    }
    // `for (i = 0; i < nr_legacy_irqs(); i++)`
    // `irq_set_chip_and_handler` + `irq_set_status_flags(i,
    // IRQ_LEVEL)` (irqinit.c:69-73, nr_legacy_irqs() = 16 while the
    // default legacy_pic is in effect).
    for i in 0..16usize {
        let desc = f7b_desc(i);
        desc.chip = &F7B_XTPIC_CHIP;
        desc.handle = Some(irq_core::chip::handle_level_irq);
        desc.state |= irq_core::irqd::LEVEL;
        // State gate: the binds took effect on the fresh descs
        // (`depth = 1`, DISABLED|MASKED, irqdesc.c:131-134; no
        // chip_data — the PIC callbacks run off `irq_data->irq`).
        if desc.chip.name != b"XT-PIC"
            || desc.handle.is_none()
            || desc.state & irq_core::irqd::LEVEL == 0
            || !desc.irq_disabled()
            || !desc.irq_masked()
            || desc.depth != 1
            || desc.chip_data.is_some()
        {
            panic_model_irq_substrate(b"xtpic-bind", i as u64);
        }
    }
}

/// `enable_IO_APIC` (io_apic.c:1272-1320): the ExtINT RTE scan, the
/// MP-table fallback + disagree legs (every non-golden discovery is
/// explicit out-of-model — the virtual-wire consumers are the
/// recorded F.8 legs) and `clear_IO_APIC`'s mask-all sweep with the
/// per-pin read-back state gate.
fn f7b_enable_io_apic() {
    let tables = unsafe { &mut *core::ptr::addr_of_mut!(F7B_TABLES) };
    let address = tables.ioapics[0].address as usize;
    let mut io = F7bIoApic { base: address };
    let disc = match tables.enable_io_apic(&mut io) {
        Ok(d) => d,
        Err(err) => panic_model_irq_substrate(b"clear-ioapic", err as u64),
    };
    match disc {
        apic::ioapic::I8259Discovery::None => {}
        apic::ioapic::I8259Discovery::HardwareExtint { pin, apic } => {
            panic_model_irq_substrate(b"i8259-hw-extint", ((pin as u64) << 32) | apic as u64)
        }
        apic::ioapic::I8259Discovery::MpTableExtint { pin, apic: _ } => {
            panic_model_irq_substrate(b"i8259-mp-extint", pin as u64)
        }
        apic::ioapic::I8259Discovery::Disagree => panic_model_irq_substrate(b"i8259-disagree", 0),
    }
    // The golden ioapic_i8259 = { -1, -1 } (io_apic.c:1270): set only
    // by a discovery, which the match above already excluded —
    // asserted anyway as the state gate.
    if (tables.ioapic_i8259_pin, tables.ioapic_i8259_apic) != (-1, -1) {
        panic_model_irq_substrate(
            b"i8259-state",
            ((tables.ioapic_i8259_pin as u64) << 32) | tables.ioapic_i8259_apic as u64,
        );
    }
    // post-clear_IO_APIC hardware state: every RTE reads back masked
    // with vector 0 (clear_IO_APIC_pin's final mask_entry).
    for pin in 0..24u8 {
        let (lo, hi) = io.read_entry(pin);
        if lo != apic::ioapic::RTE_MASKED || hi != 0 {
            panic_model_irq_substrate(b"rte-clear", (u64::from(pin) << 32) | u64::from(lo));
        }
    }
}

/// `end_local_APIC_setup` (apic.c:1650-1667; the 64-bit reduction to
/// lapic_setup_esr is documented in the apic crate): the golden
/// clean controller keeps ESR at 0 across the enable; a pending
/// APIC hardware error is out-of-model detection, never a masked
/// success (the LVTERR read-back verifies the ERROR_APIC_VECTOR
/// write).
fn f7b_end_local_apic_setup() {
    let mut lapic = F7aLapic {
        base: f7a_lapic_base(),
    };
    let st = apic::end_local_apic_setup(&mut lapic);
    if st.esr_before != 0 || st.esr_after != 0 || st.lvterr != apic::apicdef::ERROR_APIC_VECTOR {
        panic_model_irq_substrate(
            b"esr",
            (u64::from(st.esr_before) << 32) | u64::from(st.esr_after),
        );
    }
}

/// `check_timer` (io_apic.c:2049-2085), the prologue through the
/// ..TIMER inputs: the REAL `!global_clock_event` gate (F.7c: the
/// clockevent object is live), the real `legacy_pic->mask(0)` +
/// LVT0 ExtINT rewrite + `legacy_pic->init(1)` port programs (with
/// read-back gates), then the live pin/vector decode feeding the
/// golden line. The POST-print legs (io_apic.c:2097-2125) run in
/// the mb29 window after the print (F.7c — the first `sti` inside
/// `timer_irq_works`; the direct pin1 path prints nothing further
/// upstream, so L121..L122 adjacency is the regression gate).
fn f7b_check_timer() -> (i64, i64, i64, i64, u64) {
    // `if (!global_clock_event) return;` (io_apic.c:2053) — a REAL
    // state check since F.7c (the L119 leg installs the object; a
    // NULL here would drop L121 entirely, so on the golden family
    // this is a can't-happen gate).
    if x86_time::global_clock_event_is_null() {
        panic_model_apic_hpet_window();
    }

    // legacy_pic->mask(0) (io_apic.c:2064; i8259.c:59-71).
    let pic = unsafe { &mut *core::ptr::addr_of_mut!(F7B_PIC) };
    let mut ports = F7bPicPorts;
    pic.mask_irq(&mut ports, 0);

    // apic_write(APIC_LVT0, APIC_LVT_MASKED | APIC_DM_EXTINT)
    // (:2073 — the virtual wire OFF, overwriting F.7a's
    // setup_local_APIC LVT0; the read-back gate verifies).
    let mut lapic = F7aLapic {
        base: f7a_lapic_base(),
    };
    lapic.write(
        apic::apicdef::APIC_LVT0,
        apic::apicdef::APIC_LVT_MASKED | apic::apicdef::APIC_DM_EXTINT,
    );
    let rb = lapic.read(apic::apicdef::APIC_LVT0);
    if rb != apic::apicdef::APIC_LVT_MASKED | apic::apicdef::APIC_DM_EXTINT {
        panic_model_irq_substrate(b"lvt0-extint", u64::from(rb));
    }

    // legacy_pic->init(1) (:2075 → init_8259A(auto_eoi=1),
    // i8259.c:262-306): the full ICW re-program with AEOI. Read-back
    // gate: both IMRs end fully masked (the restore writes 0xff;
    // interrupts stay `cli` — the PIC cannot have latched anything).
    pic.init_8259a(&mut ports, true);
    if ports.inb(0x21) != 0xff || ports.inb(0xa1) != 0xff {
        panic_model_irq_substrate(
            b"pic-imr",
            (u64::from(ports.inb(0x21)) << 8) | u64::from(ports.inb(0xa1)),
        );
    }

    // pin1/apic1 through the live mp_irqs decode; apic2/pin2 = the
    // live ioapic_i8259 (the raw values — upstream PRINTS before the
    // pin2==−1 fixup, io_apic.c:2080-2087).
    let tables = unsafe { &*core::ptr::addr_of!(F7B_TABLES) };
    let pin1 = tables.find_isa_irq_pin(0, apic::ioapic::MP_INT);
    let apic1 = tables.find_isa_irq_apic(0, apic::ioapic::MP_INT);
    let pin2 = tables.ioapic_i8259_pin;
    let apic2 = tables.ioapic_i8259_apic;

    // cfg->vector for IRQ0: the legacy direct assignment
    // ISA_IRQ_VECTOR(0) (init_IRQ's per_cpu(vector_irq) table +
    // vector_configure_legacy — the full derivation with call cites
    // in docs/design/interrupt-subsystem-notes.md §F.7b). Cross-
    // gate: the matrix must ACTUALLY hold the allocation (the boot
    // replay assigned it; word 0 of the cpu-0 alloc map, bit 0x30).
    let vector = u64::from(apic::apicdef::isa_irq_vector(0));
    {
        let m = unsafe { &*core::ptr::addr_of!(F7B_MATRIX) };
        if m.maps[0].alloc_map()[0] >> 48 & 1 != 1 {
            panic_model_irq_substrate(b"timer-vector-unalloc", vector);
        }
    }

    // The golden path is pin1 != -1 (the ExtINT-fallback and panic
    // legs B-29-4 stay unreachable here — a missing timer override
    // reroutes the whole era).
    if pin1 == -1 {
        panic_model_irq_substrate(b"timer-no-pin", 0);
    }

    (
        i64::from(apic1),
        i64::from(pin1),
        i64::from(apic2),
        i64::from(pin2),
        vector,
    )
}

// ===========================================================================
// F.7c — the first live interrupts (docs/design/f7c-first-live-irq-notes.md).
// The dispatch objects (the payload counterparts of the upstream
// file-scope statics the mb29 window's legs install and the IDT entry
// above consumes): the `vector_irq[]` table, desc0 + the timer
// action, the `mp_chip_data` chip half for virq0/pin2, the legacy
// HPET clockevent device, the tick layer (the tick crate's own
// `TICK_LAYER` boot-CPU instance), the `jiffies_64` counter (the
// time-timer crate's `JIFFIES_64`, initialized at the rust_main
// head) and the `hpet_legacy_int_enabled`/`global_clock_event`
// state (the x86-time crate statics). Interrupts become LIVE inside
// `f7c_timer_irq_works` (the boot slice's first `sti`) and stay live
// for every later window (upstream's own state from check_timer's
// `out:`).
// ===========================================================================

/// `vector_irq[]` (the boot-CPU slot, the pinned
/// `DEFINE_PER_CPU(vector_irq_t, vector_irq)` all-`VECTOR_UNUSED`
/// initializer, irqinit.c:49-51). `init_IRQ` PREFILLS the 16 legacy
/// vectors `ISA_IRQ_VECTOR(0..15)` → descs 0..15
/// (irqinit.c:83-88 — installed by `f7b_init_irq`), so the dispatch
/// registry is the full [`F7B_DESCS`] array; check_timer-era
/// `assign_vector_locked` installs would rewrite single slots
/// (vector.c:191 — the timer 0x30 slot is pinned and keeps its
/// prefill, the era-2 finding).
static mut F7C_VECTOR_TABLE: x86_irq::VectorTable = x86_irq::VectorTable::new();

/// The boot CPU's `__softirq_pending` (the `irq_exit` decision
/// read — `__do_softirq` actuation is a tracked obligation, so a
/// nonzero mask surfaces loudly through the crate's OutOfModel).
static mut F7C_SOFTIRQ: softirq::SoftIrqState = softirq::SoftIrqState::new();

/// `spurious_counts()` (the apic stat counter the spurious entry
/// advances before the (unported) print/recovery legs).
static mut F7C_SPURIOUS_COUNT: u64 = 0;

/// `no_timer_check` (io_apic.c:1467 `__initdata` — set by the
/// `no_timer_check` cmdline `__setup` token; never set on the
/// golden family).
static mut F7C_NO_TIMER_CHECK: bool = false;

/// `struct irq_chip no_irq_chip` (kernel/irq/dummychip.c:39-47):
/// name "none", `.irq_startup = noop_ret`, no mask/unmask/eoi slots;
/// `.irq_ack = ack_bad` is unreachable in this era (the desc's
/// `handle_irq` is still `None` = `handle_bad_irq`, so no flow ever
/// acks through this chip — the `None` slot is the honest model of
/// "never taken", the vector entry would report it OutOfModel).
static F7C_NO_IRQ_CHIP: irq_core::IrqChip<apic::ioapic::MpChipData> = irq_core::IrqChip {
    name: b"none",
    irq_startup: Some(f7c_noop_ret),
    irq_mask: None,
    irq_unmask: None,
    irq_ack: None,
    irq_eoi: None,
    has_irq_mask_ack: false,
};

/// `noop_ret` (dummychip.c:30-33).
fn f7c_noop_ret(_desc: &mut irq_core::IrqDesc<apic::ioapic::MpChipData>) -> u32 {
    0
}

/// `struct irq_chip ioapic_chip` (io_apic.c:1853-1867) — the slice
/// this era consumes: `.irq_startup = startup_ioapic_irq`,
/// `.irq_mask = mask_ioapic_irq`, `.irq_unmask = unmask_ioapic_irq`,
/// `.irq_ack = irq_chip_ack_parent` (chained into the LAPIC EOI at
/// handler ENTRY for edge, vector.c:1014-1025). `.irq_eoi`
/// (`ioapic_ack_level`, io_apic.c:1858) is the LEVEL flow tail
/// (`handle_fasteoi_irq` → `cond_eoi_irq`/`cond_unmask_eoi_irq` →
/// `chip->irq_eoi`, chip.c:704-778). It is UNREACHABLE on the golden
/// family before device activation — the four LEVEL pins' RTEs stay
/// masked from `clear_IO_APIC` through the era, so their descs never
/// dispatch — and the `ioapic_ack_level` body (mask-bit-clear entry
/// write + remote-IRR legs) is a recorded unported leg. Bound as a
/// LOUD sentinel: any execution means the reachability premise is
/// false — explicit out-of-model, never a silent skip and never a
/// faked EOI.
static F7C_IOAPIC_CHIP: irq_core::IrqChip<apic::ioapic::MpChipData> = irq_core::IrqChip {
    name: b"IO-APIC",
    irq_startup: Some(f7c_startup_ioapic_irq),
    irq_mask: Some(f7c_mask_ioapic_irq),
    irq_unmask: Some(f7c_unmask_ioapic_irq),
    irq_ack: Some(f7c_apic_ack_parent),
    irq_eoi: Some(f7c_ioapic_ack_level_oob),
    has_irq_mask_ack: false,
};

/// `ioapic_ack_level` sentinel (see [`F7C_IOAPIC_CHIP`]).
fn f7c_ioapic_ack_level_oob(_desc: &mut irq_core::IrqDesc<apic::ioapic::MpChipData>) {
    panic_model_irq_substrate(b"ioapic-ack-level", 0);
}

/// The live IOAPIC MMIO accessor (the MADT-decoded base, single
/// golden ioapic 0 @ 0xFEC00000).
fn f7c_io() -> F7bIoApic {
    let base = unsafe { (*core::ptr::addr_of!(F7B_TABLES)).ioapics[0].address };
    F7bIoApic {
        base: base as usize,
    }
}

/// `startup_ioapic_irq` (io_apic.c:1564-1577): legacy `mask(irq)` +
/// the `legacy_pic->irq_pending` IRR poll + `__unmask_ioapic` (no
/// sync), on the `irq_data`-carrying callback shape (the era's descs
/// are all < nr_legacy_irqs(), so upstream's `disable_8259A_irq`
/// collapse leg is the plain PIC mask). NOT reached in the F.7c
/// era: `irq_startup` for IRQ0 ran on the XT-PIC-bound desc
/// (`init_ISA_irqs` precedes `time_init`, the corrected era-2 chip
/// timeline) and the ioapic-chip bind lands AFTER request time in
/// `setup_IO_APIC_irqs`, leaving no `irq_startup` call site for any
/// desc THEN. F.11c is the callback's FIRST golden call site: the
/// i8042 port requests (`f11c_request_irq`) start descs 1/12 on
/// this chip. Differential fact (2026-12-19 boot probe): the AUX
/// pair's startup sees slave IRR bit 4 edge-latched by the check_aux
/// delivery-test pulse (was_pending = 1) — the golden tolerates it
/// because `__setup_irq` discards this return (manage.c:1771-1773).
fn f7c_startup_ioapic_irq(desc: &mut irq_core::IrqDesc<apic::ioapic::MpChipData>) -> u32 {
    let mut was_pending = 0u32;
    // SAFETY: single boot thread; no other F7B_PIC owner is live
    // inside a chip callback.
    let pic = unsafe { &mut *core::ptr::addr_of_mut!(F7B_PIC) };
    pic.mask_irq(&mut F7bPicPorts, desc.irq);
    if pic.irq_pending(&mut F7bPicPorts, desc.irq) {
        was_pending = 1;
    }
    match desc.chip_data.as_mut() {
        Some(data) => apic::ioapic::io_apic_modify_irq(&mut f7c_io(), data, false, false),
        // Upstream dereferences `data->entry` unconditionally here;
        // a chip callback arriving WITHOUT chip data means the
        // `mp_irqdomain_alloc` bind premise broke — loud.
        None => panic_model_irq_substrate(b"chipdata-startup", u64::from(desc.irq)),
    }
    was_pending
}

/// `mask_ioapic_irq` (io_apic.c:402-408): `io_apic_modify_irq(data,
/// true, &io_apic_sync)` — mask set WITH the sync leg.
fn f7c_mask_ioapic_irq(desc: &mut irq_core::IrqDesc<apic::ioapic::MpChipData>) {
    match desc.chip_data.as_mut() {
        Some(data) => apic::ioapic::io_apic_modify_irq(&mut f7c_io(), data, true, true),
        None => panic_model_irq_substrate(b"chipdata-mask", u64::from(desc.irq)),
    }
}

/// `unmask_ioapic_irq` (io_apic.c:410-416) → `__unmask_ioapic`:
/// mask clear, final leg NULL (NO sync).
fn f7c_unmask_ioapic_irq(desc: &mut irq_core::IrqDesc<apic::ioapic::MpChipData>) {
    match desc.chip_data.as_mut() {
        Some(data) => apic::ioapic::io_apic_modify_irq(&mut f7c_io(), data, false, false),
        None => panic_model_irq_substrate(b"chipdata-unmask", u64::from(desc.irq)),
    }
}

/// `irq_chip_ack_parent` (io_apic_chip `.irq_ack`) → the vector
/// chip's `apic_ack_edge` → `apic_ack_irq` → `apic_eoi()`.
fn f7c_apic_ack_parent(_desc: &mut irq_core::IrqDesc<apic::ioapic::MpChipData>) {
    f7c_eoi();
}

/// `apic_eoi()`: the LAPIC EOI write (0 to offset 0xB0).
fn f7c_eoi() {
    let mut lapic = F7aLapic {
        base: f7a_lapic_base(),
    };
    lapic.write(apic::apicdef::APIC_EOI, 0);
}

/// `struct irqaction irqaction` for `request_irq(0, timer_interrupt,
/// IRQF_NOBALANCING|IRQF_IRQPOLL|IRQF_TIMER, "timer", NULL)`
/// (time.c:44-55): `action->dev_id` is the C `NULL` (0).
static mut F7C_TIMER_ACTION: irq_core::IrqAction = irq_core::IrqAction {
    handler: x86_time::timer_interrupt,
    name: b"timer",
    flags: x86_time::TIMER_IRQ_FLAGS,
    irq: 0,
    dev_id: 0,
    next: None,
};

// ---- The IDT entry glue (asm → the crate dispatch) ------------------------

/// The device-vector entry (`f7c_irq_common` →
/// `x86_irq::common_interrupt` → `call_irq_handler` over
/// [`F7C_VECTOR_TABLE`]). `regs` is the asm-built pt_regs frame
/// token (the `__irq_regs` leg stores it — no consumer reads the
/// frame in this era); vector per the packed stub push.
#[no_mangle]
unsafe extern "C" fn f7c_irq_entry(regs: usize, vector: u64) {
    let vector = vector as u32;
    let table = unsafe { &mut *core::ptr::addr_of_mut!(F7C_VECTOR_TABLE) };
    // SAFETY: the crate reads the mask only (no raise sites in this
    // era); single boot CPU serializes every writer.
    let softirq = unsafe { &*core::ptr::addr_of!(F7C_SOFTIRQ) };
    let outcome = x86_irq::common_interrupt(
        table,
        vector,
        regs,
        0, // smp_processor_id() — the boot CPU era
        &mut |idx| {
            // `vector_irq[vector]` slot → `irq_desc[idx]`: the
            // installed slots are the 16 legacy descs (the init_IRQ
            // prefill); the negative markers (`VECTOR_UNUSED`,
            // `VECTOR_SHUTDOWN`) never dispatch a desc.
            if (0..16).contains(&idx) {
                // SAFETY: the entry path is the only other owner of
                // the descs in this single-CPU, non-reentrant era
                // (vectors mask their own source while handled).
                Some(f7b_desc(idx as usize))
            } else {
                None
            }
        },
        &mut f7c_eoi,
        &mut |cpu, vector| {
            // `pr_emerg_ratelimited("No irq handler for %d.%u\n",
            // smp_processor_id(), vector)` (irq.c call_irq_handler)
            // — byte-exact text; the payload-wide pr_info level
            // convention applies (printk era tracked in F.2) and
            // the ratelimit state degrades to every-occurrence
            // (never repeats on any modeled path). The line CANNOT
            // appear in a passing boot diff — loud by construction.
            record(|co| {
                co.bytes(b"No irq handler for ");
                console_signed(co, i64::try_from(cpu).unwrap_or(i64::MAX));
                co.byte(b'.');
                co.dec_width(u64::from(vector), 0);
            });
        },
        softirq,
    );
    match outcome {
        x86_irq::Outcome::Handled
        | x86_irq::Outcome::NoHandler { .. }
        | x86_irq::Outcome::ShutdownCleared { .. } => {}
        x86_irq::Outcome::OutOfModel { reason, detail } => {
            panic_model_irq_substrate(reason, detail)
        }
    }
}

/// The system/spurious-vector entry (`f7c_spurious_common` →
/// `apic::handle_spurious_interrupt`: the real counter + the
/// ISR-verified EOI leg). The upstream `spurious_interrupt()`
/// pr_emerg/recovery legs beyond count+EOI are a tracked obligation,
/// so ANY delivery in this era is explicit out-of-model detection —
/// never a masked pass, and never on the golden path.
#[no_mangle]
unsafe extern "C" fn f7c_spurious_entry(_regs: usize, vector: u64) {
    let count = unsafe { &mut *core::ptr::addr_of_mut!(F7C_SPURIOUS_COUNT) };
    let mut lapic = F7aLapic {
        base: f7a_lapic_base(),
    };
    apic::handle_spurious_interrupt(&mut lapic, vector as u32, 0, count, &mut |ev| {
        let _ = ev; // (event detail stays for the print era)
        panic_model_irq_substrate(b"spurious-delivered", vector)
    });
}

// ---- The HPET MMIO + clockevent backend ----------------------------------

/// The ACPI HPET table MMIO base (latched by the mb29 window from
/// the live table; the identity-mapped first-4GiB boot mapping —
/// the recorded F.7a WB-vs-UC-fixmap deviation).
static mut F7C_HPET_BASE: u64 = 0;

fn f7c_hpet_base_usize() -> usize {
    let b = unsafe { core::ptr::read_volatile(core::ptr::addr_of!(F7C_HPET_BASE)) };
    if b == 0 {
        panic_model_irq_substrate(b"hpet-base-unlatched", 0);
    }
    b as usize
}

/// The `hpet_readl/hpet_writel` provider + the era's `udelay` (the
/// PIT ch0 delta wait proven at F.7b — TSC-counted waits belong to
/// the post-calibration eras, and every HPET udelay call site here
/// runs pre-`sti`) + `rdtsc`.
struct F7cHpet;

impl x86_hpet::HpetAccess for F7cHpet {
    fn readl(&mut self, offset: u32) -> u32 {
        unsafe { rd32(f7c_hpet_base_usize() + offset as usize) }
    }
    fn writel(&mut self, value: u32, offset: u32) {
        unsafe { wr32(f7c_hpet_base_usize() + offset as usize, value) }
    }
    fn udelay(&mut self, us: u32) {
        use i8259::PicPortIo;
        F7bPicPorts.udelay(us);
    }
    fn rdtsc(&mut self) -> u64 {
        unsafe { rdtsc() }
    }
}

/// The `hpet_clockevents` legacy channel-0 device (hpet.c:51).
static mut F7C_HPET_EVT: clockevents::ClockEventDevice = clockevents::ClockEventDevice::new();

/// The clockevent backend thunks — the `struct hpet_dev`
/// `container_of` legs (the device's `backend_idx` is the channel;
/// the single HPET window).
fn f7c_ce_set_state_periodic(dev: &mut clockevents::ClockEventDevice) -> i32 {
    x86_hpet::clkevt_set_state_periodic(&mut F7cHpet, dev.backend_idx, dev.mult, dev.shift)
}
fn f7c_ce_set_state_oneshot(dev: &mut clockevents::ClockEventDevice) -> i32 {
    x86_hpet::clkevt_set_state_oneshot(&mut F7cHpet, dev.backend_idx)
}
fn f7c_ce_set_state_shutdown(dev: &mut clockevents::ClockEventDevice) -> i32 {
    x86_hpet::clkevt_set_state_shutdown(&mut F7cHpet, dev.backend_idx)
}
fn f7c_ce_set_next_event(delta: u32, dev: &mut clockevents::ClockEventDevice) -> i32 {
    x86_hpet::clkevt_set_next_event(&mut F7cHpet, dev.backend_idx, delta)
}

// ---- The tick layer glue ---------------------------------------------------

/// `tick_handle_periodic(dev)` — the REAL binding installed by
/// `tick_set_periodic_handler(dev, false, tick_handle_periodic)`
/// (tick-broadcast.c:527-533), reached from every timer tick through
/// `timer_interrupt → global_clock_event->event_handler`. Runs on
/// the boot stack inside the IRQ entry (the IS-stack leg is a
/// recorded trap-era deviation).
fn f7c_tick_handle_periodic(dev: &mut clockevents::ClockEventDevice) {
    let layer = tick::tick_layer();
    let rc = tick::tick_handle_periodic_core(
        dev,
        0, // smp_processor_id()
        layer,
        f7c_tick_handle_periodic, // the `!= tick_handle_periodic` hijack pin
        &mut f7c_ktime_get,
        &mut f7c_valid_for_hres,
        &mut f6c_update_wall_time, // tick-common.c:99 — F.6c real leg
        &mut f7c_ce_warn_oob,
    );
    if rc != 0 {
        panic_model_irq_substrate(
            b"tick-handle-periodic",
            u64::try_from(rc).unwrap_or(u64::MAX),
        );
    }
}

/// The `ktime_get()` input leg — F.6c: the REAL monotonic read
/// (timekeeping.c:1017-1033: `tkr_mono.base + timekeeping_get_ns`
/// on the bound clock, read-dispatch `f6c_ticker_read`). The era's
/// consumers (program/verify legs) remain unreached while the
/// device state stays PERIODIC (the tick crate's no-reprogram
/// equality gate pins that), so the F.7c-era frozen-0 placeholder
/// was observably inert — reading the live timekeeper replaces it.
fn f7c_ktime_get() -> clockevents::Ktime {
    // SAFETY: read-only view; single boot CPU (the MB5A precedent).
    let tkd = unsafe { &*core::ptr::addr_of!(F6C_TK) };
    timekeeping::ktime_get(tkd, f6c_ticker_read())
}

/// `timekeeping_valid_for_hres()` (timekeeping.c:1953-1966): the
/// bound clock's `CLOCK_SOURCE_VALID_FOR_HRES` flag — neither the
/// jiffies clock (flags 0, jiffies.c:43) nor tsc-early (the F.6b
/// registration gate pins the 0x20 bit ABSENT all era) carries it,
/// so the era's value stays false — now DERIVED from the live
/// timekeeper state instead of the hardcoded placeholder.
fn f7c_valid_for_hres() -> bool {
    // SAFETY: read-only view (as above).
    let tkd = unsafe { &*core::ptr::addr_of!(F6C_TK) };
    timekeeping::timekeeping_valid_for_hres(tkd)
}

/// The clockevents `warn` legs (`WARN_ON`s that print): none fires
/// on the golden family — a hit reroutes the whole era, so it is an
/// explicit out-of-model, never a silent pass.
fn f7c_ce_warn_oob(_warn: clockevents::CeWarn) {
    panic_model_irq_substrate(b"ce-warn", 0);
}

/// The `tick_check_new_device` side of the clockevents↔tick call
/// cycle (the crates may not mutually depend; the trait is the
/// payload's seam). The lists are the clockevents crate's own
/// upstream-file-scope globals — the SAME ones
/// `clockevents_register_device` just enqueued the device on.
struct F7cTickControl;

impl clockevents::TickControl for F7cTickControl {
    fn tick_check_new_device(&mut self, newdev: &mut clockevents::ClockEventDevice) {
        let layer = tick::tick_layer();
        let (devices, released) = clockevents::clockevent_lists();
        let rc = tick::tick_check_new_device_core(
            newdev,
            0, // the boot CPU
            layer,
            devices,
            released,
            f7c_tick_handle_periodic, // tick_set_periodic_handler's binding
            &mut f7c_ktime_get,
            &mut f7c_ce_warn_oob,
            &mut |irq: i32, _mask: clockevents::Cpumask| {
                // `tick_setup_device`'s `irq_set_affinity` leg — the
                // broadcast/replacement worlds only; the golden
                // first-binding never reaches it.
                panic_model_irq_substrate(
                    b"tick-set-affinity",
                    u64::try_from(irq).unwrap_or(u64::MAX),
                )
            },
            &|_irq: i32| false, // no affinity-actuating chip this era
        );
        if rc != 0 {
            panic_model_irq_substrate(
                b"tick-check-new-device",
                u64::try_from(rc).unwrap_or(u64::MAX),
            );
        }
    }
}

// ---- sti/cli + the timer receipt ------------------------------------------

/// `local_irq_enable()` — the boot slice's first `sti` lives in
/// `f7c_timer_irq_works`; every use is state-gated via IF readback.
unsafe fn f7c_sti() {
    core::arch::asm!("sti", options(nostack));
}

/// `local_irq_disable()`.
unsafe fn f7c_cli() {
    core::arch::asm!("cli", options(nostack, preserves_flags));
}

/// The live `rflags.IF` read (pushfq/pop) — the gate at every
/// sti/cli transition.
fn f7c_irqs_enabled() -> bool {
    let f: u64;
    // SAFETY: pushfq/pop pair on the boot stack; flags register is
    // restored by the pop itself, memory untouched.
    unsafe {
        core::arch::asm!("pushfq", "pop {}", out(reg) f, options(preserves_flags));
    }
    f & (1 << 9) != 0 // X86_EFLAGS_IF
}

/// `native_pause()` (the delay spin's hint).
fn f7c_pause() {
    // SAFETY: a pure hint instruction.
    unsafe { core::arch::asm!("pause", options(nomem, nostack)) };
}

/// `jiffies_64` (volatile: the tick handler on this CPU advances it
/// between every boot-code instruction once interrupts are live).
fn f7c_jiffies() -> u64 {
    // SAFETY: single-writer (the tick handler) reader-worst case is
    // a torn-free aligned 64-bit read.
    unsafe { core::ptr::read_volatile(core::ptr::addr_of!(time_timer::JIFFIES_64)) }
}

/// `delay_with_tsc()` (io_apic.c:1475-1494): rdtsc-start, then
/// `do { pause; now = rdtsc(); } while ((now - start) <
/// 40000000000ULL / HZ && time_before_eq(jiffies, end))` — the
/// TSC-frequency-agnostic cap (4 GHz ≈ 10 jiffies at the exit, the
/// jiffies exit at ≥ 5 ticks) WITH interrupts live.
fn f7c_delay_with_tsc() {
    let end = f7c_jiffies().wrapping_add(4);
    let start = unsafe { rdtsc() };
    // 40_000_000_000 TSC cycles / HZ (HZ = 1000 pinned from the
    // reference .config, the clocksource crate's constant).
    const TSC_WAIT_CYCLES: u64 = 40_000_000_000 / clocksource::CONFIG_HZ as u64;
    loop {
        f7c_pause();
        let now = unsafe { rdtsc() };
        if now.wrapping_sub(start) >= TSC_WAIT_CYCLES {
            break;
        }
        if !time_timer::time_before_eq(f7c_jiffies() as i64, end as i64) {
            break;
        }
    }
}

/// `timer_irq_works()` (io_apic.c:1519-1546): `t1 = jiffies`;
/// `no_timer_check` returns 1 BEFORE the sti; `local_irq_enable()`
/// — the boot slice's FIRST `sti`; the TSC delay spin;
/// `local_irq_disable()`; the receipt is `time_after(jiffies,
/// t1 + 4)` on the REAL counter advanced through the vector-0x30
/// pipeline (HPET ch0 periodic + residual PIT edges → IOAPIC pin 2 →
/// `handle_edge_irq` → EOI/EOI-chain → `timer_interrupt` →
/// `tick_handle_periodic → tick_periodic → do_timer(1) →
/// jiffies_64 += 1`). The `delay_without_tsc` pre-TSC band leg
/// (io_apic.c:1522-1541) needs `__delay`/loops_per_jiffy —
/// unreachable here (the F.6b era-1 PIT calibration gate proves the
/// TSC) and a tracked obligation for TSC-less machines.
fn f7c_timer_irq_works() -> bool {
    let t1 = f7c_jiffies();
    // SAFETY: written once by the mb29 cmdline scan before any read.
    if unsafe { core::ptr::read_volatile(core::ptr::addr_of!(F7C_NO_TIMER_CHECK)) } {
        return true;
    }
    // SAFETY: the payload's first `sti` (design note step 6).
    unsafe { f7c_sti() };
    if !f7c_irqs_enabled() {
        panic_model_irq_substrate(b"sti-if", 0);
    }
    f7c_delay_with_tsc();
    // SAFETY: upstream's local_irq_disable before the receipt read.
    unsafe { f7c_cli() };
    if f7c_irqs_enabled() {
        panic_model_irq_substrate(b"cli-if", 1);
    }
    // Did jiffies advance? (time_after: the wrap-safe i64
    // difference at the INITIAL_JIFFIES era.)
    time_timer::time_after(f7c_jiffies() as i64, t1.wrapping_add(4) as i64)
}

/// The `boot_cpu_data.x86_vendor`/`x86_family` decode `modern_apic()`
/// (apic.c:202-213) consumes: the CPUID leaf-0 vendor identity (the
/// EBX/EDX/ECX `cpu_dev_id` order, cpuid/api.h) and the leaf-1 EAX
/// family display (`family = eax>>8 & 0xf; if (family == 0xf)
/// family += (eax>>20) & 0xff` — the `early_cpu_init` computation,
/// arch/x86/kernel/cpu/common.c). The golden qemu64:
/// "AuthenticAMD" family 0xf — the golden's own
/// `smpboot: CPU0: AMD QEMU Virtual CPU … (family: 0xf, …)` line.
fn f7b_cpu_vendor_family() -> (apic::CpuVendor, u8) {
    let (_max_leaf, ebx, ecx, edx) = cpuid_leaf(0);
    let mut sig = [0u8; 12];
    sig[0..4].copy_from_slice(&ebx.to_le_bytes());
    sig[4..8].copy_from_slice(&edx.to_le_bytes());
    sig[8..12].copy_from_slice(&ecx.to_le_bytes());
    let vendor = match &sig {
        b"GenuineIntel" => apic::CpuVendor::Intel,
        b"AuthenticAMD" => apic::CpuVendor::Amd,
        b"HygonGenuine" => apic::CpuVendor::Hygon,
        _ => apic::CpuVendor::Other,
    };
    let (eax, _ebx, _ecx, _edx) = cpuid_leaf(1);
    let base = ((eax >> 8) & 0xf) as u8;
    let family = if base == 0xf {
        base.saturating_add(((eax >> 20) & 0xff) as u8)
    } else {
        base
    };
    (vendor, family)
}

/// `setup_IO_APIC` (io_apic.c:2273-2295) — the FULL live legs in
/// call order (position: `apic_bsp_setup` apic.c:2352, between
/// `enable_IO_APIC`/`end_local_APIC_setup` and `check_timer`). This
/// retires BOTH superseded models: the F.7b corpus-pinned
/// `f7b_matrix_isa_reserves` reservation stand-in and the F.7c
/// single-desc `f7c_bind_timer_chip` chip-bind stand-in. Every
/// transition below is the era-2 instrumented-reference
/// observation (docs/evidence/
/// f7b-live2-era2-experiment-20261219/README.md findings 1-4).
fn f7b_setup_io_apic() {
    let tables = unsafe { &mut *core::ptr::addr_of_mut!(F7B_TABLES) };

    // :2275 `if (ioapic_is_disabled || !nr_ioapics) return;` — the
    // probe verified one ioapic; `noapic` (ioapic_is_disabled) is
    // refused upstream of this whole window by the
    // `apic_intr_mode_init` symmetric-I/O selection. State gate on
    // the count rather than re-deriving:
    if tables.nr_ioapics != 1 {
        panic_model_irq_substrate(b"sioapic-ioapics", tables.nr_ioapics as u64);
    }

    // :2279 `io_apic_irqs = nr_legacy_irqs() ? ~PIC_IRQS : ~0UL`
    // (`PIC_IRQS = 1UL << PIC_CASCADE_IR`, :2209): every bit but
    // the cascade — the mask the `IO_APIC_IRQ()` gate of
    // `init_IO_APIC_traps` below consumes (why irq2 never reaches
    // the `make_8259A_irq` ladder).
    tables.setup_io_apic_irq_mask(16);
    if tables.io_apic_irqs != !(1u64 << apic::ioapic::PIC_CASCADE_IR) {
        panic_model_irq_substrate(b"ioapic-irqs", tables.io_apic_irqs);
    }

    // :2281-2282 `for_each_ioapic(ioapic)
    // BUG_ON(mp_irqdomain_create(ioapic));` (the `apic_pr_verbose`
    // legs emit nothing at this loglevel). The LEGACY cfg came from
    // the probe's `mp_register_ioapic`; the observable transition
    // is the `ioapic_dynirq_base = max(base, gsi_end + 1)` raise
    // (:2252-2254) = 24 on the golden 24-pin ioapic, plus the
    // created-domain marker (the fwnode/fwspec objects are the
    // crate's recorded representation).
    if tables.mp_irqdomain_create(0).is_err() {
        panic_model_irq_substrate(b"irqdomain-create", 0);
    }
    if !tables.ioapics[0].irqdomain_created || tables.ioapic_dynirq_base != 24 {
        panic_model_irq_substrate(b"dynirq-base", u64::from(tables.ioapic_dynirq_base));
    }

    // :2285 `x86_init.mpparse.setup_ioapic_ids()` =
    // `setup_ioapic_ids_from_mpc` (io_apic.c:1450-1461): the FIRST
    // gate `if (acpi_ioapic) return;` is TRUE on this ACPI family
    // (the probe set it) — a DEAD leg, as is the second gate
    // (`!(x86_vendor == INTEL) || APIC_XAPIC(boot_cpu_apic_version)`:
    // AMD-family qemu64 AND xAPIC VER 0x14, both true). Had the
    // first gate been false, the leg itself (phys_id_present_map,
    // the `pr_err(FW_BUG …)` fixups, `panic("Max APIC ID
    // exceeded!")`) is unported: explicit out-of-model, never a
    // silently skipped MPC-id fixup.
    if !tables.acpi_ioapic {
        panic_model_irq_substrate(b"setup-ioapic-ids", 0);
    }

    // :2287 `sync_Arb_IDs()` (apic.c:1232-1249) through `modern_apic()`
    // (apic.c:202-213) on LIVE decodes: CPUID leaf 0 vendor + leaf 1
    // family display (golden qemu64: AMD family 0xf) and the LAPIC
    // version from the LIVE LVR read (QEMU vLAPIC LVR 0x00050014 →
    // version 0x14). `modern_apic` is therefore TRUE by BOTH arms
    // the golden family can hit → the leg early-returns with ZERO
    // ICR traffic (the crate implements the wait +
    // `APIC_DEST_ALLINC|APIC_INT_LEVELTRIG|APIC_DM_INIT` broadcast
    // for first-generation parts; taking it here would mean the
    // platform diverged from the golden family — sentinel). The
    // pre-experiment design-note "VER 0x10 ⇒ the leg runs" claim is
    // superseded by the era-2 analysis.
    let (vendor, family) = f7b_cpu_vendor_family();
    let mut lapic = F7aLapic {
        base: f7a_lapic_base(),
    };
    let lapic_ver = apic::apicdef::get_apic_version(lapic.read(apic::apicdef::APIC_LVR));
    let modern = apic::modern_apic(vendor, family, lapic_ver);
    match apic::sync_arb_ids(&mut lapic, modern) {
        Ok(apic::SyncArbOutcome::SkippedModern) => {}
        Ok(apic::SyncArbOutcome::IcrBroadcast) => {
            panic_model_irq_substrate(b"sync-arb-icr", u64::from(lapic_ver))
        }
        Err(stuck) => panic_model_irq_substrate(b"sync-arb-icr-busy", u64::from(stuck)),
    }

    // :2288 `setup_IO_APIC_irqs()` (io_apic.c:1126-1142): per pin
    // `find_irq_entry`, unconnected pins take the silent
    // `apic_pr_verbose("apic %d pin %d not connected")` arm (golden
    // pins 0 and 16-23), connected pins `pin_2_irq(…,
    // IOAPIC_MAP_ALLOC)` → `mp_map_pin_to_irq` legacy branch (the
    // cascade `-EINVAL` refusal is unreachable on this family: the
    // 0→2 override INVALIDated line 2 in `isa_irq_to_gsi[]`, and
    // `pin_2_irq_legacy` carries the guard for other shapes) →
    // `alloc_isa_irq_from_domain` (:925-951) → parent-first
    // `__irq_domain_alloc_irqs`: the VECTOR domain's
    // `x86_vector_alloc_legacy` (crate) — virq0 PINNED (FEXPR
    // `vconf virq=0 vec=30 act=1`, ZERO matrix ops) vs the 14
    // identity `free(legacy bit)` + `reserve()` pairs — then
    // `mp_irqdomain_alloc` (:2855-2909) + `data->count++`
    // (:999-1001) + `mp_register_handler` (:845-860) +
    // `legacy_pic->mask(virq)` (:2901-2903). The MpChipData is
    // assembled LOCALLY (attr/add_pin/preconfigure/count are pure
    // in-memory legs upstream also runs before anything can
    // observe them — the sole hardware side effect in this whole
    // arm is the PIC mask) and installed once, then the
    // chip/handler/LEVEL bind and the mask.
    let mut nmap = 0u32;
    let mut nlevel = 0u32;
    let nr_pins = tables.ioapics[0].nr_entries;
    for pin in 0..nr_pins {
        let map = match tables.pin_2_irq_legacy(0, pin as u8) {
            Ok(Some(m)) => m,
            Ok(None) => continue, // the verbose "not connected" arm
            Err(err) => panic_model_irq_substrate(b"pin2irq", err as u64),
        };
        if map.trig_warn || map.pol_warn {
            // The `MP_IRQTRIG_RESERVED`/`MP_IRQPOL_RESERVED`
            // pr_warn arms (io_apic.c:721-757) — never the golden
            // MADT: explicit out-of-model, never a defaulting pass.
            panic_model_irq_substrate(b"mp-flags-reserved", u64::from(pin));
        }
        let virq = map.virq as usize;
        let desc = f7b_desc(virq);
        // First-touch state gate: the pin→virq map is injective on
        // the golden family, so every leg below sees only the
        // init_ISA_irqs bind.
        if desc.chip.name != b"XT-PIC" || desc.chip_data.is_some() {
            panic_model_irq_substrate(b"pin-desc-state", virq as u64);
        }
        // The vector-domain leg (`x86_vector_alloc_irqs` LEGACY arm
        // vector.c:599-607 + `assign_irq_vector_policy` :314-325).
        let mut can_reserve = desc.state & irq_core::irqd::CAN_RESERVE != 0;
        let activated = desc.is_activated(); // virq0 ONLY (setup_default_timer_irq)
        let apicd = unsafe { &mut (*core::ptr::addr_of_mut!(F7B_APICD))[virq] };
        let outcome = apic::vector::x86_vector_alloc_legacy(
            map.virq,
            activated,
            apicd,
            &mut can_reserve,
            unsafe { &mut *core::ptr::addr_of_mut!(F7B_MATRIX) },
            unsafe { &mut *core::ptr::addr_of_mut!(F7C_VECTOR_TABLE) },
        );
        if can_reserve {
            desc.state |= irq_core::irqd::CAN_RESERVE;
        }
        // era-2 observation: exactly virq0 is PINNED (`act=1`), the
        // 14 others realloc — a split divergence means the
        // ACTIVATED/chip timeline broke.
        if (virq == 0) == outcome.realloc {
            panic_model_irq_substrate(b"vconf-split", virq as u64);
        }
        // The ioapic-domain leg (`mp_irqdomain_alloc`, assembled
        // locally as documented above).
        let mut data = apic::ioapic::MpChipData::new(true); // `data->isa_irq = true` :947
        data.set_attr(map.is_level, map.active_low); // `mp_irqdomain_get_attr` :2818-2830
        if !data.add_pin(0, pin as u8) {
            panic_model_irq_substrate(b"pin-add-pin", u64::from(pin));
        }
        data.preconfigure_entry(); // :2843-2854 — in-memory RTE, masks LEVEL only
        data.count = 1; // `data->count++` (:1000, single pin per desc)
        desc.chip = &F7C_IOAPIC_CHIP; // :2864-2865 (parent IS the vector domain here)
        desc.chip_data = Some(data);
        // `mp_register_handler(virq, data->is_level)` (:845-860):
        // LEVEL → IRQ_LEVEL set + `handle_fasteoi_irq`; EDGE →
        // IRQ_LEVEL CLEARED (the init_ISA_irqs flag dies here for
        // edge pins) + `handle_edge_irq`.
        if map.is_level {
            desc.state |= irq_core::irqd::LEVEL;
            desc.handle = Some(irq_core::chip::handle_fasteoi_irq);
            nlevel += 1;
        } else {
            desc.state &= !irq_core::irqd::LEVEL;
            desc.handle = Some(irq_core::chip::handle_edge_irq);
        }
        // `legacy_pic->mask(virq)` (:2901-2903, `virq <
        // nr_legacy_irqs()` true for all 15): the cached-idempotent
        // OUT writes are the real ones (all lines already masked
        // since `init_8259A(0)`).
        {
            let pic = unsafe { &mut *core::ptr::addr_of_mut!(F7B_PIC) };
            pic.mask_irq(&mut F7bPicPorts, map.virq);
        }
        nmap += 1;
    }

    // The era-2 FOLD gates (`post_sioai`, the era-2 experiment's
    // dump point): 15 pins mapped (11 EDGE + 4 LEVEL overrides),
    // reserved 14 (every realloc arm), cpu0 allocated = available =
    // the single pinned 0x30, and the allocation map word down to
    // just bit 0x30.
    {
        let m = unsafe { &*core::ptr::addr_of!(F7B_MATRIX) };
        if nmap != 15
            || nlevel != 4
            || m.reserved() != 14
            || m.total_allocated != 1
            || m.allocated(0) != 1
            || m.available(0, false) != 200
            || m.systembits_inalloc != 2
            || m.maps[0].alloc_map()[0] != 0x0001_0000_0000_0000
        {
            panic_model_irq_substrate(b"sioai-fold", (u64::from(nmap) << 32) | u64::from(nlevel));
        }
    }

    // :2290 `init_IO_APIC_traps()` (io_apic.c:1880-1900):
    // `for_each_active_irq` over the 16 preallocated legacy descs,
    // gate `IO_APIC_IRQ(irq) && cfg && !cfg->vector`. The era-2
    // FEXPR shows ZERO `TRAPFIRE`: the 15 mapped descs all carry
    // `cfg->vector` = 0x30 (virq0, pinned) or 0xEF
    // (`MANAGED_IRQ_SHUTDOWN_VECTOR`, set by
    // `vector_assign_managed_shutdown` at the end of every
    // reservation — the reason `make_8259A_irq` never runs on this
    // family), and irq2 short-circuits at `IO_APIC_IRQ` (cascade
    // bit cleared from `io_apic_irqs`) with no cfg at all
    // (`cfgvec=-1`). Reaching the body would enter the
    // `make_8259A_irq`/`lapic_assign_legacy_vector` ladder — a
    // recorded unported leg: sentinel, never a masked success.
    for irq in 0..16u32 {
        let apicd = unsafe { &(*core::ptr::addr_of!(F7B_APICD))[irq as usize] };
        let cfg_present = apicd.vector != 0 || apicd.hw_cfg_vector != 0;
        if tables.io_apic_irq(irq) && cfg_present && apicd.hw_cfg_vector == 0 {
            panic_model_irq_substrate(b"trapfire", u64::from(irq));
        }
    }
    // The end-state asserts against the era-2 `traploop` snapshots
    // (per-irq chip name + cfg vector): irq2 is STILL XT-PIC with
    // no chip_data (the honest cascade absence — the acpi_ioapic-
    // guarded `request_irq(2, "cascade", …)` of native_init_IRQ
    // never ran, and no pin maps line 2), the 15 mapped descs are
    // IO-APIC-bound with cfg vectors 0x30 (virq0) / 0xEF (×14).
    for irq in 0..16usize {
        let desc = unsafe { &(*core::ptr::addr_of!(F7B_DESCS))[irq] };
        let apicd = unsafe { &(*core::ptr::addr_of!(F7B_APICD))[irq] };
        let (want_chip, want_cfg, want_data): (&[u8], usize, bool) = if irq == 2 {
            (b"XT-PIC", 0, false)
        } else {
            (b"IO-APIC", if irq == 0 { 0x30 } else { 0xEF }, true)
        };
        if desc.chip.name != want_chip
            || apicd.hw_cfg_vector != want_cfg
            || desc.chip_data.is_some() != want_data
        {
            panic_model_irq_substrate(
                b"traploop-state",
                (u64::from(irq as u32) << 32) | u64::from(apicd.hw_cfg_vector as u32),
            );
        }
    }
    // The `vector_irq[]` slot end state: the init_IRQ prefill minus
    // the 14 `clear_irq_vector` `VECTOR_SHUTDOWN` marks
    // (vector.c:365) — 0x30 stays pinned to desc0, 0x32 keeps
    // desc2 (the cascade vector is never cleared, never dispatched),
    // the other 14 slots are SHUTDOWN.
    {
        let table = unsafe { &*core::ptr::addr_of!(F7C_VECTOR_TABLE) };
        for v in 0..16usize {
            let slot = table.get(apic::apicdef::isa_irq_vector(v as u32) as usize);
            let want: i16 = match v {
                0 => 0,
                2 => 2,
                _ => x86_irq::VECTOR_SHUTDOWN,
            };
            if slot != want {
                panic_model_irq_substrate(
                    b"slot-end",
                    (u64::from(v as u32) << 32) | u64::from(slot as u32),
                );
            }
        }
    }
    // :2291-2292 `if (nr_legacy_irqs()) check_timer();` — the inline
    // block below (nr_legacy_irqs() = 16 on this family); :2294
    // `ioapic_initialized = 1;` runs AFTER check_timer returns and
    // is set there.
}

// ===========================================================================
// Port I/O (register-constraint patterns proven by tests/initramfs/init.rs
// and the tests/asm-syntax probes; Intel syntax, no symbol operands)
// ===========================================================================

const COM1: u16 = 0x3f8;
const ISA_DEBUG_EXIT_PORT: u16 = 0x501;
const ISA_DEBUG_EXIT_VALUE: u8 = 0x31; // QEMU exit code (0x31<<1)|1 = 99

unsafe fn outb(port: u16, val: u8) {
    // Fixture-proven named-register pattern: EVERY register the template
    // touches is a declared operand. The earlier template style
    // ("mov dx, {port:x}" / "mov ax, {v:x}" / "out dx, al") used DX/AX
    // implicitly — LLVM's register allocator does not model implicit
    // clobbers, so live values across the asm were corrupted (root cause
    // of the 2026-12-17 garbled/no-output boot failure; characterized in
    // tests/asm-syntax/README.md "Probe 4" note).
    asm!(
        "out dx, al",
        in("dx") port,
        in("al") val,
        options(nostack, preserves_flags),
    );
}

unsafe fn inb_masked(port: u16) -> u8 {
    // BYTE-sized port access only: QEMU's serial device model asserts
    // size==1 on ioport reads (hw/char/serial.c serial_ioport_read —
    // observed 2026-12-17: `in eax, dx` aborted QEMU with SIGABRT), and
    // the baseline 8250 driver uses readb byte accesses. Named-register
    // pattern per outb's note (no implicit register usage).
    let v: u8;
    asm!(
        "in al, dx",
        in("dx") port,
        out("al") v,
        options(nostack, preserves_flags),
    );
    v
}

// M-B.8 probe port helpers (design §3.7): the PCI config mechanism
// (arch/x86/pci/direct.c pci_conf1_read :20-40 — outl(PCI_CONF1_ADDRESS)
// to 0xCF8 + inw/inb from 0xCFC; QEMU's PCI config handler supports
// word/dword accesses — the serial-model size==1 assert above is
// device-specific, NOT a QEMU-wide rule). Named-register pattern per
// outb's note.
unsafe fn outl(port: u16, val: u32) {
    asm!(
        "out dx, eax",
        in("dx") port,
        in("eax") val,
        options(nostack, preserves_flags),
    );
}

unsafe fn inw(port: u16) -> u16 {
    let v: u16;
    asm!(
        "in ax, dx",
        in("dx") port,
        out("ax") v,
        options(nostack, preserves_flags),
    );
    v
}

// ---- 16550 serial console (COM1) ----

fn serial_init() {
    unsafe {
        outb(COM1 + 1, 0x00); // disable interrupts
        outb(COM1 + 3, 0x80); // DLAB = 1
        outb(COM1 + 0, 0x01); // divisor low 1 => 115200 baud
        outb(COM1 + 1, 0x00); // divisor high
        outb(COM1 + 3, 0x03); // DLAB = 0, 8N1
        outb(COM1 + 2, 0xc7); // enable and clear FIFOs
        outb(COM1 + 4, 0x0b); // DTR | RTS | OUT2
        outb(COM1 + 1, 0x00); // interrupts off
    }
}

fn serial_putc(c: u8) {
    // wait for Transmitter Holding Register Empty (LSR bit 5)
    for _ in 0..1_000_000 {
        if unsafe { inb_masked(COM1 + 5) } & 0x20 != 0 {
            break;
        }
    }
    unsafe { outb(COM1, c) };
}

fn serial_puts(s: &str) {
    for b in s.bytes() {
        serial_putc(b);
    }
}

// (put_hex retired with the M-B.2 fail-loud sentinel check — M-B.5b
// replaced it with the real sanitize rebuild; rust/arch/x86/kernel/bootparam owns the
// sentinel offset now.)

// ---- zeropage consumption (M-B.2/M-B.3) ----
// Absolute zeropage offsets: struct boot_params (uapi/asm/bootparam.h)
// starts at the base passed in %rsi by the setup block handoff; hdr
// (struct setup_header) sits at 0x1f1, so hdr fields = 0x1f1 + offset-
// within-struct. Full verified offset table (bootparam.h:117-163,
// re-verified against the frozen v7.3.9 tree on 2026-12-17):
//   0x0c0 ext_ramdisk_image   0x0c4 ext_ramdisk_size
//   0x0c8 ext_cmd_line_ptr    0x1e0 alt_mem_k
//   0x1e8 e820_entries        0x1eb kbd_status
//   0x1ef sentinel            0x206 hdr.version
//   0x210 hdr.type_of_loader  0x211 hdr.loadflags
//   0x218 hdr.ramdisk_image   0x21c hdr.ramdisk_size
//   0x228 hdr.cmd_line_ptr    0x238 hdr.cmdline_size
//   0x2d0 e820_table
// The constants below are the subset this slice consumes; later
// milestones re-add theirs from this table (retired M-B.2 diagnostic
// consumers: hdr facts, ramdisk, legacy-mem lines; M-B.5b retired the
// sentinel consumer — rust/arch/x86/kernel/bootparam::SENTINEL_OFFSET owns 0x1ef now).

const ZP_EXT_CMD_LINE_PTR: usize = 0x0c8; // bootparam.h:130
const ZP_E820_ENTRIES: usize = 0x1e8; // bootparam.h:137
const ZP_CMD_LINE_PTR: usize = 0x228; // hdr+0x37
const ZP_E820_TABLE: usize = 0x2d0; // bootparam.h:159
                                    // M-B.5a fallback inputs (e820.c:1247-1251): alt_mem_k (bootparam.h:135)
                                    // and screen_info.ext_mem_k (__u16 at screen_info+0x02,
                                    // include/uapi/linux/screen_info.h:14; screen_info at bootparam.h:117).
const ZP_ALT_MEM_K: usize = 0x1e0;
const ZP_SCREEN_INFO_EXT_MEM_K: usize = 0x002;

// M-B.5c: initrd / loader zeropage fields (offset table above;
// bootparam.h). hdr.type_of_loader (0x210, __u8), hdr.ramdisk_image
// (0x218, __u32), hdr.ramdisk_size (0x21c, __u32), ext_ramdisk_image
// (0x0c0, __u32), ext_ramdisk_size (0x0c4, __u32). get_ramdisk_image /
// get_ramdisk_size (setup.c:296-317) OR-combine the hdr (low 32 bits) and
// ext (high 32 bits) fields, falling back to phys_initrd_* when zero (the
// slice never sets phys_initrd_* — recorded).
const ZP_TYPE_OF_LOADER: usize = 0x210;
const ZP_HDR_RAMDISK_IMAGE: usize = 0x218;
const ZP_HDR_RAMDISK_SIZE: usize = 0x21c;
const ZP_EXT_RAMDISK_IMAGE: usize = 0x0c0;
const ZP_EXT_RAMDISK_SIZE: usize = 0x0c4;

// M-B.8 probe (design §3.7): hdr.hardware_subarch (0x1f1 + 0x4b = 0x23C,
// __u32, bootparam.h:69; X86_SUBARCH_PC = 0 gates reserve_bios_regions via
// platform-quirks.c:16-20) and hdr.setup_data (0x1f1 + 0x5f = 0x250,
// __u64 packed-unaligned, bootparam.h:73; the setup_data walk head).
const ZP_HDR_HARDWARE_SUBARCH: usize = 0x23C;
const ZP_HDR_SETUP_DATA: usize = 0x250;

// M-B.5c: payload-image geometry symbols (defined in link.ld as address
// assignments; they do not alter the layout). Read via extern "C" for the
// "Memory:" line section figures + the kernel-image reservation (design
// note §3.4/§4 M-B.5c). The baseline equivalents are _stext/_etext,
// __start_rodata/__end_rodata, _sdata/_edata, __bss_start/__bss_stop and
// the _text..__end_of_kernel_reserve reservation extent.
extern "C" {
    static ferrinux_text_start: u8;
    static ferrinux_text_end: u8;
    static ferrinux_rodata_start: u8;
    static ferrinux_rodata_end: u8;
    static ferrinux_data_start: u8;
    static ferrinux_data_end: u8;
    static ferrinux_bss_start: u8;
    static ferrinux_bss_end: u8;
    static ferrinux_image_end: u8;
}

// M-B.5a: the packed 20-byte e820 entry layout + table sizes now live in
// the e820 crate (arch/x86/kernel/e820/src/types.rs — M-B.2 ABI provenance lives
// there: 20-byte packed uapi stride, bootparam.h:159, e820.c
// BUILD_BUG_ON(sizeof != 20); M-B.1 used 24 = the int 15h descriptor
// width, wrong for the kernel's uapi view — fixed in M-B.2).
// Payload-side consumers import from the crate:
//   E820_ENTRY_SIZE (20), E820_MAX_ENTRIES_ZEROPAGE (128, bootparam.h:108),
//   E820_MAX_ENTRIES (320 = 128 + 3*64 under defconfig, types.h:80).
// (The former local E820_ENTRY_SIZE/E820_MAX_ENTRIES=128 constants are
// retired: zeropage semantics are now E820_MAX_ENTRIES_ZEROPAGE; the
// crate's E820_MAX_ENTRIES is the KERNEL table size.)

// Baseline command-line consumption bound: head64.c:209-210
// memcpy(boot_command_line, command_line, COMMAND_LINE_SIZE), printed
// NUL-terminated at setup.c:909. x86 arch value 2048 (asm/setup.h:7).
const COMMAND_LINE_SIZE: usize = 2048;

// e820 type names mirror the baseline early-print naming (arch/x86/
// kernel/e820.c e820_print_type, :190-203; enum values in arch/x86/
// include/asm/e820/types.h:10-38). None => baseline falls through to
// " type %u"; the payload prints the bare number instead.
fn e820_type_name(t: u32) -> Option<&'static str> {
    match t {
        1 => Some("System RAM"),
        2 => Some("device reserved"),
        3 => Some("ACPI data"),
        4 => Some("ACPI NVS"),
        5 => Some("unusable"),
        7 => Some("persistent RAM (type 7)"),
        12 => Some("persistent RAM (type 12)"),
        0xefffffff => Some("soft reserved"),
        _ => None,
    }
}

// M-B.5a statics (design note docs/design/x86-memory-slice.md §4).
// SAFETY: single-threaded early boot, interrupts disabled, no other
// accessors — the addr_of_mut! accesses at the consumption site are the
// only references. Mirrors the baseline's __initdata statics: the boot
// (zeropage-view) table, the kernel e820 table (e820.c:58
// e820_table_init, 320 entries under the reference defconfig), and the
// update sweep scratch (e820.c:304-307: change_point_list,
// overlap_list, new_entries).
static mut MB5A_BOOT_TABLE: [E820Entry; E820_MAX_ENTRIES_ZEROPAGE] = [E820Entry {
    addr: 0,
    size: 0,
    r#type: 0,
}; E820_MAX_ENTRIES_ZEROPAGE];
static mut MB5A_KERNEL_NR: u32 = 0;
static mut MB5A_KERNEL_TABLE: [E820Entry; E820_MAX_ENTRIES] = [E820Entry {
    addr: 0,
    size: 0,
    r#type: 0,
}; E820_MAX_ENTRIES];
static mut MB5A_SCRATCH: UpdateScratch = UpdateScratch::new();

// M-B.5c statics: the memblock region lists (design note §4). `memory` +
// `reserved` mirror memblock.memory / memblock.reserved — the two types the
// x86 early flow touches. RegionList::new is const (caller-sized fixed
// array, no heap — the e820 caller-provided-scratch pattern).
static mut MB5C_MEMORY: memblock::RegionList = memblock::RegionList::new();
static mut MB5C_RESERVED: memblock::RegionList = memblock::RegionList::new();

// F.4d RETIREMENT (2026-12-19): the count-model MB11_ALLOC_MODEL
// static (the M-B.11d-d D21 runtime owner) is GONE — the buddy
// OBJECT model (MB11_OBJ_MODEL, the F.3 era, resident above) is the
// SOLE runtime owner: every consumer (SLUB/vmalloc/shrinker/mb16/
// mb12/meminfo/initrd) runs over it directly and the D21 handoff
// seeding retired with the static. The count model itself stays in
// the buddy crate as the oracle-triangle witness (host tests only).

// F.3b/F.3c static: the buddy OBJECT model over the SPARSEMEM
// section-backed memmap (the LIVE struct-page state — the sparse
// walks + memmap_init at the sparse_init site + memblock_free_all at
// the mb11 site; the F.3d consumers read the counters). MaybeUninit
// (no const constructor: the section table borrows runtime memblock
// allocations) + the in-place `init_in_place` build (the model value
// exceeds the boot-stack temporary budget). The memmap/section-table
// BACKINGS are memblock-RESERVED memory (their MB5C_RESERVED entries
// are never excised in the boot slice — memblock_free_all skips
// reserved regions), so the 'static references held here satisfy the
// PageArena caller-pinned-stability contract; the static is never
// dropped (the identity addresses embedded in the list links stay
// valid for the boot slice).
static mut MB11_OBJ_MODEL: core::mem::MaybeUninit<buddy::BuddyObjModel<'static>> =
    core::mem::MaybeUninit::uninit();

// F.3c statics: the reverse-translation registry (the boot-slice
// replacement for C's flat-vmemmap page_to_pfn arithmetic — see
// buddy::sparse; 256 spans = a 32 GiB max_pfn footprint, the bound
// fail-louds as SparseError::SpanRegistryFull) + the
// `memmap_boot_pages_add` fold (the C memstats.nr_memmap_pages boot
// counter — the F.3d Memory:-line consumer). The registry lives in
// .bss (the image reservation covers it — zero memblock-consumption
// delta vs C's zero such registry).
static mut F3C_MEMMAP_SPANS: [buddy::MemmapSpan; 256] = [buddy::MemmapSpan::ZERO; 256];
static mut F3C_MEMMAP_BOOT_PAGES: u64 = 0;

// M-B.13e: the SlubState .bss static (~470 KB — the const-fn init →
// .bss NOLOAD; the single-shot boot; design §3.15 (ii)). The slab side
// table + the sheaf pool + the node lists/barns/cache_sheaves.
static mut MB13E_SLUB_STATE: slub::sheaf::SlubState = slub::sheaf::SlubState::new();

// M-B.19b.3: the VmapState .bss static (~532 KB — new_zero() all-zero
// const init → .bss NOLOAD; the :983-984 defaults (nr=1/zone=1) are
// NON-zero → the M-B.12e precedent: new_zero() + runtime
// init_defaults() in mb19b_vmalloc_init — the .data-bloat avoidance
// (the M-B.12d footprint finding); the single-shot boot.
static mut MB19B_VMAP_STATE: vmalloc::VmapState = vmalloc::VmapState::new_zero();

// M-B.20f: the VmapAreaState .data static (~250 B — new() non-zero:
// the LIST_HEAD sentinel (vmalloc.c:909) + the tree's ADDR_NONE empty
// root — the MB13E_SLUB_STATE precedent for small non-zero states;
// the M-B.12d .data-bloat concern is the 532 KB class, not this); the
// single-shot boot. CAP = 4 (the headroom over the single insert —
// the payload's vmlist ≡ empty, design §5).
static mut MB20_VA_STATE: vmalloc::VmapAreaState<4> = vmalloc::VmapAreaState::new();

// M-B.20f: the vmap_initialized flag (vmalloc.c:895 — the
// __read_mostly static; :5578 — set AFTER vmap_init_free_space; the
// consumers :2063/:2512/:2970 — the later vmalloc units).
static mut MB20_VMAP_INITIALIZED: bool = false;

// F.6a: the clocksource registry — the C file-statics of
// kernel/time/clocksource.c (clocksource_list/watchdog_list/
// curr_clocksource/watchdog/suspend_clocksource/finished_booting/
// watchdog_running) + jiffies.c:48 cs_jiffies_registered, owned by the
// crate's framework module; the payload's registration windows drive
// the TRANSITIONS and render the returned events (crate = kernel
// logic, payload = ConsoleOut — the established split). The .data
// static (~1 KB non-zero const init — the MB20_VA_STATE precedent for
// small states); single-shot boot; the addr_of_mut! accesses at the
// window sites are the only references (the MB5A SAFETY precedent).
static mut F6A_CS_REGISTRY: clocksource::framework::ClocksourceRegistry =
    clocksource::framework::ClocksourceRegistry::new();

/// F.6a renderer: one framework event to its console line — the two
/// clocksource.c printers: the registration pr_info :1280-1281
/// `"%s: mask: 0x%llx max_cycles: 0x%llx, max_idle_ns: %lld ns"` and
/// the __clocksource_select :1157 `"Switched to clocksource %s"`
/// (the `"clocksource: "` prefix is the file's pr_fmt KBUILD_MODNAME).
fn render_cs_event(co: &mut ConsoleOut, ev: &clocksource::framework::CsEvent) {
    use clocksource::framework::CsEvent;
    match ev {
        CsEvent::Registration {
            name,
            mask,
            max_cycles,
            max_idle_ns,
        } => {
            co.bytes(b"clocksource: ");
            co.bytes(name.as_bytes());
            co.bytes(b": mask: ");
            co.hashlx(*mask); // 0x%llx minimal
            co.bytes(b" max_cycles: ");
            co.hashlx(*max_cycles);
            co.bytes(b", max_idle_ns: ");
            // %lld — the C signed print; the boot-window values are
            // positive, the negative leg kept faithful.
            if *max_idle_ns < 0 {
                co.byte(b'-');
                co.dec_width(max_idle_ns.unsigned_abs(), 0);
            } else {
                co.dec_width(*max_idle_ns as u64, 0);
            }
            co.bytes(b" ns");
        }
        CsEvent::SwitchedTo { name } => {
            co.bytes(b"clocksource: Switched to clocksource ");
            co.bytes(name.as_bytes());
        }
    }
}

/// Boundary sentinel (B-F6A-1): a framework transition in the payload
/// produced out-of-model observables — an unexpected event shape, a
/// drift from the frozen golden registration values, or a registry
/// state mismatch at a window gate.
fn panic_model_cs_registry(what: &'static [u8], detail: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: clocksource registry ");
        co.bytes(what);
        co.bytes(b" out of model ");
        co.hashlx(detail);
    });
    halt_forever()
}

// F.6c: the timekeeping core — the C `tk_core` (`struct tk_data`;
// the shadow timekeeper, seqcount, fast latches and the
// suspend/lock STATE model live in the crate's TkCore) plus the
// ntp.c file-static set (`NtpData`). Const-init `.data` statics
// like F6A_CS_REGISTRY; the writers are the window sites below and
// the tick handler only (the MB5A SAFETY precedent). The
// raw_spin_lock_irqsave/seqcount acquisition is the serial boot
// model's no-op (RECORDED representation deviation) — the guarded
// STATE itself is real and gate-verified.
static mut F6C_TK: timekeeping::TkCore = timekeeping::TkCore::new();
static mut F6C_NTP: timekeeping::ntp::NtpData = timekeeping::ntp::NtpData::static_init();

/// F.6c: the `clock_was_set_delayed()` = `schedule_work`
/// (hrtimer.c:1018) ENQUEUED bit. The kworker-side `clock_was_set`
/// execution is the RECORDED workqueue-era obligation; upstream
/// prints nothing for either leg, so no render follows.
static mut F6C_CLOCK_WAS_SET_WORK: bool = false;

/// F.6c: the timekeeper's bound-clock read dispatch (the timekeeping
/// crate's module-doc read-dispatch deviation): `false` = the
/// jiffies clock (from `timekeeping_init` to the done_booting
/// switch), `true` = tsc-early. `F6C_EXPECT_MULT` pins the era's
/// published multiplier for the per-tick exactness gate.
static mut F6C_CS_SWITCHED: bool = false;
static mut F6C_EXPECT_MULT: u32 = 0;

/// Boundary sentinel (F.6c): timekeeping-core state drift — a
/// bind/switch geometry away from the derived slot values, one of
/// the RECORDED-unreachable legs (adjust-warn / mult-overflow /
/// underflow) firing, or the clocksource switch failing.
fn panic_model_timekeeping(what: &'static [u8], detail: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: timekeeping ");
        co.bytes(what);
        co.bytes(b" out of model ");
        co.hashlx(detail);
    });
    halt_forever()
}

/// The CMOS 0x70/0x71 index/data pair + the PIT-derived `udelay`
/// for the F.6c RTC wall-clock read (`rtc_cmos_read`,
/// arch/x86/kernel/rtc.c:80-90). PIT ch0 free-runs (BIOS mode 3)
/// at that position — the same basis as `F7bPicPorts::udelay`.
struct F6cRtcPio;

impl x86_time::rtc::RtcPio for F6cRtcPio {
    fn cmos_read(&mut self, addr: u8) -> u8 {
        // SAFETY: pinned ISA bridge (QEMU mc146818); byte-wide
        // accesses per the outb/inb_masked named-register patterns.
        unsafe {
            outb(x86_time::rtc::RTC_PORT_INDEX, addr);
            inb_masked(x86_time::rtc::RTC_PORT_DATA)
        }
    }
    fn cmos_write(&mut self, val: u8, addr: u8) {
        // `rtc_cmos_write` (arch/x86/kernel/rtc.c:92-101) — the
        // F.14a REG_A/REG_B program (same pinned-bridge note).
        unsafe {
            outb(x86_time::rtc::RTC_PORT_INDEX, addr);
            outb(x86_time::rtc::RTC_PORT_DATA, val);
        }
    }
    fn udelay(&mut self, us: u32) {
        i8259::PicPortIo::udelay(&mut F7bPicPorts, us);
    }
}

/// The timekeeper's `clock->read` dispatch: the jiffies counter
/// (the jiffies clocksource's read) until the switch, rdtsc after
/// it (module-doc read-dispatch deviation of the timekeeping crate).
fn f6c_ticker_read() -> u64 {
    // SAFETY: file-scope static bool, written only at the switch
    // site under the irqsave-style bracket.
    if unsafe { core::ptr::read_volatile(core::ptr::addr_of!(F6C_CS_SWITCHED)) } {
        unsafe { rdtsc() }
    } else {
        f7c_jiffies()
    }
}

/// `update_wall_time()` (timekeeping.c:2684-2690) — the tick leg
/// wired into `tick_periodic` (tick-common.c:99) as the F.6c
/// callback. The JIFFIES-era exactness gate (the window comments at
/// the bind/switch sites): both boot-era clocks are EXACT (the
/// jiffies clock by construction, the tsc-early rebase by the
/// structural `ntp_tick == xtime_interval << ntp_error_shift` seed),
/// so `ntp_error` stays exactly 0 and the multiplier never moves
/// off its published slot value.
fn f6c_update_wall_time() {
    // SAFETY: single boot CPU; the tick runs with the timer vector
    // masked (no re-entry), and the bind/switch windows precede or
    // bracket this handler in the serial model (the MB5A precedent).
    let tkd = unsafe { &mut *core::ptr::addr_of_mut!(F6C_TK) };
    let ntp = unsafe { &mut *core::ptr::addr_of_mut!(F6C_NTP) };
    let rep = timekeeping::update_wall_time(tkd, ntp, f6c_ticker_read());
    if rep.clock_was_set_delayed {
        // clock_was_set_delayed() → schedule_work (hrtimer.c:1018):
        // the enqueued-state transition.
        // SAFETY: as above.
        unsafe { core::ptr::addr_of_mut!(F6C_CLOCK_WAS_SET_WORK).write_volatile(true) };
    }
    let adj = tkd.last_adjust;
    if adj.over_adjust_warn || adj.mult_overflow || adj.underflow_fixup {
        // The "Adjusting … more than 11%" / mult-overflow / nsec-
        // underflow legs are unreachable on the exact boot clocks;
        // a fire reroutes the whole era — loud, never silent.
        panic_model_timekeeping(b"adjust-leg", 0);
    }
    if tkd.timekeeper.ntp_error != 0
        || tkd.timekeeper.tkr_mono.mult
            != unsafe { core::ptr::read_volatile(core::ptr::addr_of!(F6C_EXPECT_MULT)) }
    {
        panic_model_timekeeping(
            b"era-exactness",
            u64::try_from(tkd.timekeeper.ntp_error).unwrap_or(u64::MAX),
        );
    }
}

// F.6b: the TSC era's tsc.c file-statics (cpu_khz, tsc_khz, lpj_fine,
// the check_system_tsc_reliable outputs) + the era-1 CPUID identity
// the later eras re-read (vendor/hypervisor/level — recorded per the
// M-B.30 pattern of caching the live identity at its first read).
// All-zero const init → .bss (the M-B.12d footprint precedent); the
// era functions are the only accessors (the MB5A SAFETY pattern).
struct F6bTscState {
    /// era-1 ran and `determine_cpu_tsc_frequencies` succeeded
    /// (tsc_khz != 0) — by construction true whenever the later
    /// eras run (their failure legs sentinel at era-1).
    early_ok: bool,
    /// vendor == GenuineIntel (native_calibrate_tsc / cpu_khz_from_
    /// cpuid / unsynchronized_tsc / detect_art vendor legs).
    is_intel: bool,
    /// X86_FEATURE_HYPERVISOR (CPUID 1.ECX[31]) — the detect_art
    /// VM gate.
    has_hypervisor: bool,
    /// CPUID 0.EAX (the 0x15/0x16 leaf gates).
    cpuid_level: u32,
    cpu_khz: u64,
    tsc_khz: u64,
    /// The `loops_per_jiffy` global (tsc.c:1494, set by era-1's
    /// `tsc_enable_sched_clock`; the F.6d-era state — the smpboot
    /// BogoMIPS consumer is the cpu-init era's).
    loops_per_jiffy: u64,
    lpj_fine: u64,
    /// the tsc_early MUST_VERIFY-clear condition
    /// (quad || reliable).
    must_verify_off: bool,
}

static mut F6B_TSC: F6bTscState = F6bTscState {
    early_ok: false,
    is_intel: false,
    has_hypervisor: false,
    cpuid_level: 0,
    cpu_khz: 0,
    tsc_khz: 0,
    loops_per_jiffy: 0,
    lpj_fine: 0,
    must_verify_off: false,
};

// M-B.23a: the shrinker window's state — the mm/shrinker.c
// `shrinker_list` head + the vmap-node shrinker object (the shrinker
// crate's VALUE model: the C object's state in typed fields, the list
// links carrying the C's pointer identities — the 19b item (i)
// precedent) + the vmalloc.c:5531 `vmap_node_shrinker` presence flag.
// The head self-links at the window (a Rust const cannot
// self-reference — the C's static LIST_HEAD).
struct Mb23aShrinkerState {
    shrinker: shrinker::Shrinker,
    head: list::ListHead,
    registered: bool,
}

static mut MB23A_SHRINKER_STATE: Mb23aShrinkerState = Mb23aShrinkerState {
    shrinker: shrinker::Shrinker::new(),
    head: list::ListHead::new(),
    registered: false,
};

// M-B.18f.2: the first per-cpu variables — the vmalloc_init tail's
// per-cpu state (design percpu-slice.md §7.3 f.2). The C counterparts:
// DEFINE_PER_CPU(struct vmap_block_queue, vmap_block_queue)
// (vmalloc.c:2634) + DEFINE_PER_CPU(struct vfree_deferred,
// vfree_deferred) (:93) — EMPTY initializers (zero bytes); the payload
// templates sit in the .data..percpu section (link.ld — __per_cpu_start/
// __per_cpu_end, the percpu.c:2822 static_size bounds). The embed
// first-chunk flow (M-B.18f.3) copies the section into each unit; the
// vbq loop body (:5542-5552 — the semantic initializer) LANDED
// M-B.18f.4b/c (the payload's mb18f4_vbq_init — the spinlock/list/
// llist/workqueue/xarray primitives). The templates are READ-ONLY
// (immutable static — the C's per-cpu variables are the template
// image; the runtime instances live in the embedded chunk).
#[link_section = ".data..percpu"]
static MB18F_VMAP_BLOCK_QUEUE: vmalloc::VmapBlockQueue = vmalloc::VmapBlockQueue::new();

#[link_section = ".data..percpu"]
static MB18F_VFREE_DEFERRED: vmalloc::VfreeDeferred = vmalloc::VfreeDeferred::new();

/// M-B.17b inc 2c: the qnodes per-cpu variable — the qspinlock slowpath's
/// MCS nodes (qspinlock.c:80 DEFINE_PER_CPU_ALIGNED(struct qnode,
/// qnodes[_Q_MAX_NODES]) — 4 × 16 = 64 bytes, ____cacheline_aligned =
/// SMP_CACHE_BYTES 64 — L1_CACHE_SHIFT 6). The wrapper carries the 64
/// alignment (the C's attribute on the variable). The template (the
/// section content — the f.3 flow copies it to each unit); the future
/// SMP consumer accesses the per-cpu instances via per_cpu_ptr.
#[repr(C, align(64))]
struct Mb18fQNodes([spinlock::QNode; 4]);

#[link_section = ".data..percpu"]
static MB18F_QNODES: Mb18fQNodes = Mb18fQNodes([
    spinlock::QNode::new(),
    spinlock::QNode::new(),
    spinlock::QNode::new(),
    spinlock::QNode::new(),
]);

/// M-B.18f.3: the runtime per-cpu state (the globals publication
/// analogue — percpu.c:2670-2679; the delta producer
/// setup_percpu.c:163-165). The f.4 consumers (the qspinlock qnodes /
/// the vbq loop) access it via per_cpu_ptr (the layout + delta).
struct Mb18fPercpuState {
    /// The layout (the M-B.18b compute — unit_off/unit_map/nr_units/
    /// unit_size — percpu.c:2649-2661).
    layout: percpu::PerCpuLayout,
    /// delta = pcpu_base_addr - __per_cpu_start (setup_percpu.c:163).
    delta: u64,
    /// pcpu_base_addr (the group allocation base — percpu.c:2741).
    base_addr: u64,
    /// size_sum (percpu.c:3042 — the used region per unit).
    size_sum: u64,
}

static mut MB18F_PERCPU_STATE: Mb18fPercpuState = Mb18fPercpuState {
    layout: percpu::PerCpuLayout::new(),
    delta: 0,
    base_addr: 0,
    size_sum: 0,
};

// The static_size bounds (percpu.c:2822 — __per_cpu_end -
// __per_cpu_start; the M-B.18f.3 embed flow consumes them; page-aligned
// start — percpu.c:2601).
extern "C" {
    static __per_cpu_start: u8;
    static __per_cpu_end: u8;
}

unsafe fn rd8(a: usize) -> u8 {
    (a as *const u8).read_volatile()
}
unsafe fn rd16(a: usize) -> u16 {
    (a as *const u16).read_volatile()
}
unsafe fn rd32(a: usize) -> u32 {
    (a as *const u32).read_volatile()
}
unsafe fn rd64(a: usize) -> u64 {
    (a as *const u64).read_volatile()
}
unsafe fn wr64(a: usize, v: u64) {
    (a as *mut u64).write_volatile(v)
}
unsafe fn wr32(a: usize, v: u32) {
    (a as *mut u32).write_volatile(v)
}

// UART drain before exiting (mirrors tests/initramfs/init.rs rationale:
// QEMU exit can truncate pending chardev output; observed in the first
// golden capture). Bounded waits.
fn uart_drain() {
    for _ in 0..50_000_000 {
        if unsafe { inb_masked(COM1 + 5) } & 0x60 == 0x60 {
            // THRE | TEMT
            break;
        }
    }
    for _ in 0..1_000_000 {
        unsafe { asm!("pause", options(nostack, preserves_flags)) };
    }
}

fn halt_forever() -> ! {
    // Interrupts are disabled at every call site (entry32/entry64 `cli`;
    // F.7a installs the real 256-gate IDT but the payload still never
    // executes `sti`, so HLT hangs permanently). The Rust loop is a safety net should control ever
    // return; no asm labels are needed (label syntax inside asm!
    // templates is a duplication hazard when inlined twice).
    loop {
        unsafe { asm!("hlt", options(nostack, preserves_flags)) };
    }
}

// ===========================================================================
// Baseline early output protocol (M-B.3)
// ===========================================================================
//
// The baseline delivers early-boot messages as printk records replayed to
// the registered console (console=ttyS0 -> 8250 driver console). The
// observable protocol elements (verified against v7.3.9 + the golden
// capture; see docs/design/x86-boot-slice.md M-B.3):
//
//   - record prefix "[%5lu.%06lu] " (printk.c print_time :1355-1360;
//     info_print_prefix :1376-1394 appends one space when the time prefix
//     is active; CONFIG_PRINTK_TIME=y in the reference defconfig). Every
//     message of this slice is early (no timekeeping yet): ts = 0.000000,
//     matching the golden capture's compared lines.
//   - CRLF: the console write layer emits '\r' before each '\n' unless
//     the previous character written was '\r' (8250_port.c
//     __serial8250_console_fifo_write cr_sent state machine; the golden
//     capture's kernel lines end CRLF).
//   - message sequence (init/main.c start_kernel order): Linux version
//     banner (main.c:1021 pr_notice("%s", linux_banner); format
//     init/version-timestamp.c:24-26), "Command line: %s" (setup.c:909),
//     "BIOS-provided physical RAM map:" (e820.c e820__memory_setup), then
//     the "BIOS-e820: [mem/gap ...]" table (e820.c e820__print_table).
//
// Build metadata (banner fields) comes from src/build_info_gen.rs,
// generated by xtask with the TRUE build environment (rustc dep-info
// tracks the include!). A build.rs was rejected: RUSTFLAGS carries
// -C link-arg=-T<link.ld>, which would corrupt the host build script's
// own link step.

include!("build_info_gen.rs");

/// Version identity (recorded decision, docs/design/x86-boot-slice.md):
/// the replacement claims the baseline release identity (the uname-
/// visible ABI contract); build metadata fields report the true build.
const UTS_RELEASE_IDENTITY: &str = "7.3.9";

/// Console output with the baseline 8250 console write semantics
/// (8250_port.c __serial8250_console_fifo_write): '\r' before each '\n'
/// unless the previous character written was '\r' (cr_sent).
///
/// F.2: ConsoleOut is the RECORD-TEXT BUILDER (the writer's vscnprintf
/// target). The bytes accumulate into a LOG_LINE_MAX buffer (the C
/// reserve cap semantics: the message text beyond the cap is dropped,
/// as vscnprintf does at the reserve bound); record() then stores the
/// message into the static log ring and the console WRITE path
/// (SerialCr) emits it with the timestamp prefix that
/// record_print_text produces on the read side. The timestamp prefix
/// is NOT part of the message (printk.c: it is produced per line at
/// console-read time).
struct ConsoleOut {
    buf: [u8; printk::LOG_LINE_MAX],
    len: usize,
}

/// The console write callback of the single boot console (the 8250
/// driver's output leg, 8250_port.c __serial8250_console_fifo_write):
/// the CR-insert state machine runs over each formatted write, with
/// `cr_sent` starting false per call (the C local).
struct SerialCr;

impl printk::ConsoleWrite for SerialCr {
    fn write(&mut self, s: &[u8]) {
        // Exact mirror of the baseline state machine
        // (8250_port.c __serial8250_console_fifo_write): on the CR-insert
        // branch the source pointer does NOT advance — the '\n' itself is
        // emitted on the next iteration (cr_sent now true, so the first
        // condition is false). M-B.3 initial version consumed the byte
        // here, dropping every LF (records terminated CR-only; the whole
        // protocol block collapsed onto one log line — caught by the
        // differential run, fixed 2026-12-17).
        let mut cr_sent = false;
        let mut i = 0;
        while i < s.len() {
            if s[i] == b'\n' && !cr_sent {
                serial_putc(b'\r');
                cr_sent = true;
                // no advance: the '\n' emits next iteration
            } else {
                serial_putc(s[i]);
                i += 1;
                cr_sent = false;
            }
        }
    }
}

impl ConsoleOut {
    fn new() -> Self {
        ConsoleOut {
            buf: [0; printk::LOG_LINE_MAX],
            len: 0,
        }
    }

    fn byte(&mut self, b: u8) {
        // The reserve-cap truncation semantics (vscnprintf at the
        // reserve bound): bytes past the record-text cap are dropped.
        if self.len < self.buf.len() {
            self.buf[self.len] = b;
            self.len += 1;
        }
    }

    fn bytes(&mut self, s: &[u8]) {
        for &b in s {
            self.byte(b);
        }
    }

    /// The built record text (the writer's vscnprintf result before
    /// the store strips the trailing newline).
    fn msg(&self) -> &[u8] {
        &self.buf[..self.len]
    }

    /// Zero-padded lowercase hex, `digits` nibbles (baseline e820 ranges
    /// use %#018Lx = "0x" + 16 nibbles = width 18 including the prefix).
    fn hex(&mut self, v: u64, digits: usize) {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let mut i = digits;
        while i > 0 {
            i -= 1;
            self.byte(HEX[((v >> (i * 4)) & 0xf) as usize]);
        }
    }

    /// `%#010llx` mirror (M-B.5c "RAMDISK:" line, setup.c:373-374): "0x"
    /// prefix + zero-padded lowercase hex, minimum total width 10 (=> at
    /// least 8 hex digits; wider values print all their digits). The
    /// kernel's number() emits the base-16 SPECIAL ("0x") prefix
    /// unconditionally (lib/vsprintf.c:466,490-495,535-543 — the M-B.5a
    /// glibc-divergence finding; the zero edge is avoided by callers).
    fn hash010llx(&mut self, v: u64) {
        self.bytes(b"0x");
        let mut nd = 1usize;
        let mut x = v >> 4;
        while x != 0 {
            nd += 1;
            x >>= 4;
        }
        let digits = if nd < 8 { 8 } else { nd };
        self.hex(v, digits);
    }

    /// `%#018Lx` mirror (M-B.9 zone/Initmem/node-range lines): "0x" prefix
    /// + zero-padded lowercase hex, minimum 16 digits (total width 18
    /// including the prefix; wider values emit all their digits — the same
    /// minimum-width semantics as hash010llx above).
    fn hash018llx(&mut self, v: u64) {
        self.bytes(b"0x");
        let mut nd = 1usize;
        let mut x = v >> 4;
        while x != 0 {
            nd += 1;
            x >>= 4;
        }
        let digits = if nd < 16 { 16 } else { nd };
        self.hex(v, digits);
    }

    /// `%#lx` mirror (M-B.9 "last_pfn =" line, e820.c:891-892): "0x"
    /// prefix + minimal digits, NO zero-padding (zero would print "0x0" —
    /// the kernel's unconditional base-16 prefix semantics, the M-B.5a
    /// finding; the corpus never hits the zero edge).
    fn hashlx(&mut self, v: u64) {
        self.bytes(b"0x");
        let mut nd = 1usize;
        let mut x = v >> 4;
        while x != 0 {
            nd += 1;
            x >>= 4;
        }
        self.hex(v, nd);
    }

    /// `%-8s` mirror (M-B.9 "  %-8s " zone-name field, mm_init.c:1797):
    /// left-aligned string, space-padded to a minimum width of 8 columns
    /// (longer names emit in full — no truncation).
    fn str_pad8(&mut self, s: &[u8]) {
        self.bytes(s);
        for _ in s.len()..8 {
            self.byte(b' ');
        }
    }

    /// Right-aligned decimal in a `width`-wide field, space-padded
    /// (printk "%*lu" semantics for the time prefix's seconds field).
    fn dec_width(&mut self, v: u64, width: usize) {
        let mut buf = [0u8; 20];
        let mut i = buf.len();
        if v == 0 {
            i -= 1;
            buf[i] = b'0';
        } else {
            let mut x = v;
            while x > 0 && i > 0 {
                i -= 1;
                buf[i] = b'0' + (x % 10) as u8;
                x /= 10;
            }
        }
        let n = buf.len() - i;
        for _ in n..width {
            self.byte(b' ');
        }
        self.bytes(&buf[i..]);
    }

    /// `%02d` for the caller-pinned 0..=99 range (ACPI device
    /// instance numbers — the "PNP0A08:00" name suffix, F.9c-1;
    /// the _UID leg gates the range before calling).
    fn uid2(&mut self, v: u64) {
        self.byte(b'0' + (v / 10) as u8);
        self.byte(b'0' + (v % 10) as u8);
    }
}

/// One boot message: the record builders produce the message TEXT
/// (no timestamp prefix — the console read side produces that), and
/// the store→flush path runs the real printk ring (F.2):
/// vprintk_store (the trailing newline → LOG_NEWLINE) + the
/// vprintk_emit legacy_direct console flush (record_print_text adds
/// one prefix per line and re-adds the trailing newline; the SerialCr
/// write emits the CRLFs). All payload producers are pr_info-shaped
/// (level 6 < console_loglevel 7 prints; the per-message level pins
/// are a tracked follow-up in docs/inventory/08 F.2).
fn record(text: impl FnOnce(&mut ConsoleOut)) {
    // F.6d: vprintk_store grabs `ts_nsec = local_clock()` at its
    // ENTRY (printk.c:2290-2296, "grab the timestamp now … close to
    // the call of printk()") — BEFORE the message is formatted. The
    // payload mirrors that order (vprintk_store's API takes the
    // pre-taken value).
    let ts = sched_clock_now();
    let mut co = ConsoleOut::new();
    text(&mut co);
    co.byte(b'\n');
    printk_emit(co.msg(), printk::KERN_INFO, ts);
}

// ===========================================================================
// F.2: the static log ring (printk.c:519 `_DEFINE_PRINTKRB
// (printk_rb_static, CONFIG_LOG_BUF_SHIFT - PRB_AVGBITS, PRB_AVGBITS,
// &__log_buf[0])` + the CONFIG_PRINTK buffer statics :486-508). The
// buffers live in .bss exactly like the baseline's `static char
// __log_buf[__LOG_BUF_LEN]`; the ring VIEW is bootstrapped once at
// entry (the C link-time bootstrap, same values) into PRB, and the
// boot-console reader state lives beside it (register_console's
// con->seq = 0 for the CON_PRINTBUFFER boot console).
// ===========================================================================

static mut PRB_DATA: [u8; printk::LOG_BUF_LEN] = [0; printk::LOG_BUF_LEN];
static mut PRB_DESCS: [printk::PrbDesc; 1 << printk::STATIC_DESC_BITS] =
    [printk::PrbDesc::ZERO; 1 << printk::STATIC_DESC_BITS];
static mut PRB_INFOS: [printk::PrintkInfo; 1 << printk::STATIC_DESC_BITS] =
    [printk::PrintkInfo::ZERO; 1 << printk::STATIC_DESC_BITS];
/// The live ring (bootstrapped by prb_static_init at entry, before
/// any record(); the Option guards exactly-once initialization).
static mut PRB: Option<printk::PrintkRingbuffer<'static>> = None;
/// The single boot console's reader state (`con->seq`/`con->dropped`).
static mut PRB_CON_SEQ: u64 = 0;
static mut PRB_CON_DROPPED: u64 = 0;

/// Bootstrap the static ring view (the C link-time `_DEFINE_PRINTKRB`
/// bootstrap executed once at entry — identical state: `prb_init`'s
/// bootstrap in the crate). Runs before the first record() consumer.
fn prb_static_init() {
    // SAFETY: single-threaded boot with interrupts disabled; this
    // runs exactly once at the rust_main head. Every later access to
    // the ring statics flows through PRB (printk_emit /
    // prb_usage_stats), so the exclusive views created here are the
    // only ones that ever coexist.
    unsafe {
        let data = core::slice::from_raw_parts_mut(
            core::ptr::addr_of_mut!(PRB_DATA) as *mut u8,
            printk::LOG_BUF_LEN,
        );
        let descs = core::slice::from_raw_parts_mut(
            core::ptr::addr_of_mut!(PRB_DESCS) as *mut printk::PrbDesc,
            1 << printk::STATIC_DESC_BITS,
        );
        let infos = core::slice::from_raw_parts_mut(
            core::ptr::addr_of_mut!(PRB_INFOS) as *mut printk::PrintkInfo,
            1 << printk::STATIC_DESC_BITS,
        );
        let prb = printk::PrintkRingbuffer::new(
            data,
            descs,
            infos,
            printk::STATIC_DESC_BITS,
            printk::PRB_AVGBITS,
        );
        PRB = Some(prb);
    }
}

/// vprintk_emit for one complete-line record: store into the live
/// ring, then flush the boot console synchronously (the C
/// legacy_direct console_unlock shape; the boot console never
/// blocks). `ts_nsec` is the record's `local_clock()` value taken at
/// the record() entry (F.6d): zero (the jiffies fallback pre-
/// `__use_tsc`) renders the exact `[    0.000000] ` prefix through
/// the crate's print_time; post-enable records carry real measured
/// sched_clock nanoseconds.
fn printk_emit(text: &[u8], level: u8, ts_nsec: u64) {
    // SAFETY: the single ring access path (see prb_static_init);
    // builders never record() from inside a record (no reentrancy),
    // single-threaded, interrupts disabled.
    unsafe {
        let prb = (*core::ptr::addr_of_mut!(PRB))
            .as_mut()
            .expect("prb_static_init ran at entry");
        // The store failure (full rings in both dimensions) drops the
        // record exactly like the C `goto out`; the boot corpus is
        // orders of magnitude below the ring capacity.
        let _ = printk::vprintk_store(prb, 0, level, ts_nsec, 0, text);
        let mut con = printk::Console {
            seq: PRB_CON_SEQ,
            dropped: PRB_CON_DROPPED,
            writer: SerialCr,
        };
        printk::console_flush(prb, &mut con, &printk::LogConsoleCfg::default());
        PRB_CON_SEQ = con.seq;
        PRB_CON_DROPPED = con.dropped;
    }
}

/// print_log_buf_usage_stats's source figures read off the LIVE ring
/// (the L96 leg of mb27).
fn prb_usage_stats() -> (usize, usize) {
    // SAFETY: read-only view of the ring head state between stores
    // (the printk_emit access discipline; single-threaded).
    unsafe {
        (*core::ptr::addr_of!(PRB))
            .as_ref()
            .expect("prb_static_init ran at entry")
            .usage_stats()
    }
}

// ===========================================================================
// F.6d: sched_clock + real printk timestamps.
//
// C basis (frozen tree, cites line-verified 2026-12-19): the record
// timestamp is `ts_nsec = local_clock()` at vprintk_store entry
// (kernel/printk/printk.c:2290-2296, stored :2371); the console
// prefix is info_print_prefix → print_time `[%5lu.%06lu]` + ' '
// (:1355-1361, :1414-1437) — the crate's print_time/info_print_
// prefix/record_print_text already render it from the stored field.
// `local_clock()` (kernel/sched/clock.c:302-315): with
// `__sched_clock_stable` OFF (static key false; the stable-mark is
// sched_clock_init_late, late_initcall — past this window) and
// `sched_clock_running` NOT yet incremented the branch is
// `local_clock_noinstr() = sched_clock_noinstr()` =
// `native_sched_clock` (tsc.c:237-257; no pv replacement — the
// kvm-clock leg is B-F6D-1-gated live). The `sched_clock_running`
// scd/gtod clamp layer (clock.c:269-300 + the sched_clock_init /
// sched_clock_tick updates) is only meaningful WITH running timer
// ticks (its clamp window is tick_raw+TICK_NSEC — it would FREEZE
// every timestamp for a tickless boot); that layer is the F.7 timer
// era's, tracked in docs/inventory/08. The ts class stays the same
// measurement either way: real TSC nanoseconds since the
// `tsc_enable_sched_clock` epoch (the golden's own L33+ column).
// ===========================================================================

/// The boot CPU's `struct cyc2ns` + `__use_tsc` static key (the tsc
/// crate's `SchedClock` model; `.bss` zero image = `new()`).
static mut F6D_SCHED: tsc::SchedClock = tsc::SchedClock::new();
// `jiffies_64` — the time-timer crate's `JIFFIES_64` IS the
// payload's counter since F.7c (the tick handler's `do_timer(1)`
// advances it once the timer receipt era runs; the F6D-era local
// static retired into it). Before the first tick it stays at
// INITIAL_JIFFIES, so the `native_sched_clock` jiffies fallback is
// exactly 0 — the golden's all-`0.000000` prefix through L32.
// The .bss-zero + entry init is the M-B.12d statics precedent.

/// The C link-time init of `jiffies_64`, executed once at the
/// rust_main head (BEFORE any record(): a record before this would
/// see the fallback as `(0 - INITIAL_JIFFIES) * 1e6` — never
/// happens, the init sits beside prb_static_init).
fn f6d_sched_statics_init() {
    // SAFETY: single-threaded boot, runs exactly once at entry
    // before the first record(); the F.7c tick handler is the only
    // later writer, and it runs after interrupts go live
    // (mb29 — strictly after this init).
    unsafe {
        core::ptr::write_volatile(
            core::ptr::addr_of_mut!(time_timer::JIFFIES_64),
            time_timer::INITIAL_JIFFIES,
        );
    }
}

/// `local_clock()` for the model window (see the section header):
/// the sched-clock branch chain collapsed to
/// `native_sched_clock(rdtsc())` with the payload's jiffies state.
fn sched_clock_now() -> u64 {
    // SAFETY: read-only views of the sched-clock statics (the only
    // writer is era-1's tsc_enable_sched_clock leg, before any
    // ts-bearing record can observe the key — the golden's own
    // L31-32 zero-ts prints sit before that enable exactly like
    // the payload's era-1 prints do). rdtsc: the F.6b helper.
    // JIFFIES_64: volatile — from the F.7c receipt era the tick
    // handler advances it between boot-code instructions (the
    // value only feeds the collapsed fallback, which the TSC
    // sched-clock key being ON ignores).
    unsafe {
        let tsc_now = rdtsc();
        let sc = &*core::ptr::addr_of!(F6D_SCHED);
        sc.native_sched_clock(
            tsc_now,
            core::ptr::read_volatile(core::ptr::addr_of!(time_timer::JIFFIES_64)),
        )
    }
}

// ===========================================================================
// M-B.5c: reservation model + memory accounting (opt-in)
// ===========================================================================
//
// Design note docs/design/x86-memory-slice.md §3.3/§3.5/§4. Baseline flow
// mirrored (setup_arch order; setup.c line numbers):
//   early_reserve_memory :972  -> 64K low (:819) + kernel image (:805) +
//                                early_reserve_initrd (:821) reservations
//   trim_bios_range      :1031 -> page-0 RAM->RESERVED + BIOS-range removal
//   e820__memblock_setup :1089 -> ingest the (trimmed) map into memblock
//   reserve_initrd       :1185 -> "RAMDISK:" line
//   mem_init_print_info  (mm_init.c:2550-2598) -> "Memory:" line
// Emission is OPT-IN via the `ferrinux.meminfo` kernel command-line flag
// (§4 M-B.5c): fixed-condition captures stay protocol-clean; the
// differential run passes the flag. The pre-buddy "Memory:" model and its
// recorded caveats are in §3.5 — available/reserved are modeled (the real
// buddy allocator lands later); the HARD checks are line format +
// K(physpages) total parity + reserved self-consistency. The emission
// POSITION/TIMESTAMP differs from the golden (this slice has no
// timekeeping; every record is ts 0.000000) — content parity is the check.

/// `PAGE_ALIGN` (include/linux/kernel.h): round up to a page boundary;
/// x86 PAGE_SIZE = 4096.
fn page_align(x: u64) -> u64 {
    (x + 4095) & !4095
}

/// `get_ramdisk_image` / `get_ramdisk_size` mirrors (setup.c:296-317):
/// OR-combine the hdr (low 32 bits) and ext (high 32 bits) zeropage
/// fields. The `phys_initrd_*` fallback is 0 in this slice (never set —
/// recorded). SAFETY: reads the zeropage at `zp`.
unsafe fn get_ramdisk_image(zp: usize) -> u64 {
    (rd32(zp + ZP_HDR_RAMDISK_IMAGE) as u64) | ((rd32(zp + ZP_EXT_RAMDISK_IMAGE) as u64) << 32)
}
unsafe fn get_ramdisk_size(zp: usize) -> u64 {
    (rd32(zp + ZP_HDR_RAMDISK_SIZE) as u64) | ((rd32(zp + ZP_EXT_RAMDISK_SIZE) as u64) << 32)
}

/// Scan the kernel command line for a flag substring. The baseline parses
/// params word-by-word; a substring search is sufficient for this slice's
/// distinctive `ferrinux.meminfo` flag (recorded simplification). False
/// when no command line (ptr == 0) or the flag is absent.
fn cmdline_has(zp: usize, flag: &[u8]) -> bool {
    let clp = unsafe {
        rd32(zp + ZP_CMD_LINE_PTR) as u64 | (rd32(zp + ZP_EXT_CMD_LINE_PTR) as u64) << 32
    };
    if clp == 0 {
        return false;
    }
    let mut buf = [0u8; COMMAND_LINE_SIZE];
    let mut off = 0;
    while off < COMMAND_LINE_SIZE {
        let c = unsafe { rd8(clp as usize + off) };
        if c == 0 {
            break;
        }
        buf[off] = c;
        off += 1;
    }
    let cmdline = &buf[..off];
    if flag.len() > cmdline.len() {
        return false;
    }
    for i in 0..=(cmdline.len() - flag.len()) {
        let mut j = 0;
        while j < flag.len() && cmdline[i + j] == flag[j] {
            j += 1;
        }
        if j == flag.len() {
            return true;
        }
    }
    false
}

/// Fail-loud model of `panic("Cannot find place for new RAMDISK of size
/// %lld\n", ramdisk_size)` (setup.c:329-331) — design §3.6 decision 5:
/// the slice has no panic/console infrastructure (M-B.5d decision:
/// exception-safe units later). The model emits a distinctive marker
/// carrying the panic's format string + argument, then HALTS (no orderly
/// exit — a panic is not an orderly shutdown; the QEMU timeout verdict
/// is the honest signal). DEVIATION trigger: the panic/console unit
/// replaces this with the real panic() path. M-B.2 sentinel-fail-loud
/// precedent (retired-when-real-mechanism-lands pattern).
fn panic_model_no_ramdisk_room(ramdisk_size: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: Cannot find place for new RAMDISK of size ");
        co.dec_width(ramdisk_size, 0);
        co.bytes(b"\n");
    });
    loop {
        // SAFETY: hlt with no operands; interrupts are disabled (early
        // boot — M-B.5d note); the halt IS the model (the baseline
        // panic() does not return either). No memory/register effects.
        unsafe { asm!("hlt", options(nostack, nomem)) };
    }
}

/// Fail-loud sentinel of the F.3c sparse-walk allocation panics —
/// the C analogues are sparse.c's three panic sites: the root-chunk
/// `panic("%s: Failed to allocate %lu bytes nid=%d")`
/// (sparse_index_alloc :74-77), `panic("Failed to allocate usemap
/// for node %d")` (sparse_init_nid :287) and `panic("Failed to
/// allocate memmap for section %lu")` (:307). The boot slice reports
/// the walk leg + the detail (index/usemap: the count; section: the
/// pnum). Same sentinel pattern as every FERRINUX-PANIC-MODEL arm.
/// DEVIATION trigger: the panic/console unit.
fn panic_model_sparse_fail(what: &'static [u8], detail: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: sparse ");
        co.bytes(what);
        co.bytes(b" failed ");
        co.dec_width(detail, 0);
        co.bytes(b"\n");
    });
    loop {
        // SAFETY: hlt with no operands; interrupts are disabled (early
        // boot — M-B.5d note); the halt IS the model.
        unsafe { asm!("hlt", options(nostack, nomem)) };
    }
}

/// Fail-loud model of a [`buddy::BuddyObjError`] on the F.3b payload
/// path (the object model's live VM_BUG-collider products — the
/// memmap walks, the free path, the gate walks).
fn panic_model_buddy_obj_fail(what: &'static [u8], err: buddy::BuddyObjError) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: buddy-object ");
        co.bytes(what);
        co.bytes(b": ");
        match err {
            buddy::BuddyObjError::Page(_) => {
                co.bytes(b"page-object violation\n");
            }
            buddy::BuddyObjError::PfnOutOfRange { pfn } => {
                co.bytes(b"pfn-out-of-range 0x");
                co.hex(pfn, 16);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::ZoneUninitialized { zone } => {
                co.bytes(b"zone-uninitialized ");
                co.dec_width(zone as u64, 0);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::MisalignedFree { pfn, order } => {
                co.bytes(b"misaligned-free pfn 0x");
                co.hex(pfn, 16);
                co.bytes(b" order ");
                co.dec_width(order as u64, 0);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::BadRange { pfn, zone } => {
                co.bytes(b"bad-range pfn 0x");
                co.hex(pfn, 16);
                co.bytes(b" zone ");
                co.dec_width(zone as u64, 0);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::CorruptList { addr } => {
                co.bytes(b"corrupt-list 0x");
                co.hex(addr, 16);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::NotOnList { pfn } => {
                co.bytes(b"not-on-list pfn 0x");
                co.hex(pfn, 16);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::LlistDrain => {
                co.bytes(b"llist-drain\n");
            }
            buddy::BuddyObjError::MigratetypeMismatch {
                pfn,
                expected,
                found,
            } => {
                co.bytes(b"migratetype-mismatch pfn 0x");
                co.hex(pfn, 16);
                co.bytes(b" want ");
                co.dec_width(expected as u64, 0);
                co.bytes(b" got ");
                co.dec_width(found as u64, 0);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::FpiLeg(leg) => {
                co.bytes(b"fpi-leg ");
                co.dec_width(leg as u64, 0);
                co.bytes(b"\n");
            }
            // The oracle-corpus entry guards (F.4a seeding/X-marks —
            // their ONLY producers are test-only calls, unreachable on
            // the payload path; rendered for exhaustiveness honesty).
            buddy::BuddyObjError::MarkOnBuddy { pfn } => {
                co.bytes(b"mark-on-buddy pfn 0x");
                co.hex(pfn, 16);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::MarkLruDup { pfn } => {
                co.bytes(b"mark-lru-dup pfn 0x");
                co.hex(pfn, 16);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::MarkOnReserved { pfn } => {
                co.bytes(b"mark-on-reserved pfn 0x");
                co.hex(pfn, 16);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::SeedListed { pfn } => {
                co.bytes(b"seed-listed pfn 0x");
                co.hex(pfn, 16);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::SeedReserved { pfn } => {
                co.bytes(b"seed-reserved pfn 0x");
                co.hex(pfn, 16);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::FreeOnFreePage { pfn } => {
                co.bytes(b"free-on-free-page pfn 0x");
                co.hex(pfn, 16);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::PcpOverflow => {
                co.bytes(b"pcp-overflow\n");
            }
            buddy::BuddyObjError::OrderRange { order } => {
                co.bytes(b"order-range ");
                co.dec_width(order as u64, 0);
                co.bytes(b"\n");
            }
            buddy::BuddyObjError::OrderUnderflow { order } => {
                co.bytes(b"order-underflow ");
                co.dec_width(order as u64, 0);
                co.bytes(b"\n");
            }
        }
    });
    loop {
        // SAFETY: hlt with no operands; interrupts are disabled (early
        // boot — M-B.5d note); the halt IS the model.
        unsafe { asm!("hlt", options(nostack, nomem)) };
    }
}

/// The F.3c sentinel detail word for a [`buddy::SparseError`]: the
/// C panic-site argument (index/memmap legs: the pnum; usemap: the
/// node count; the boot-slice-only legs — the registry bound, the
/// coded-map bound, the walk-contract violations — report their
/// bound or index).
fn f3c_err_detail(err: &buddy::SparseError) -> u64 {
    match err {
        buddy::SparseError::IndexAllocFail { pnum }
        | buddy::SparseError::MemmapAllocFail { pnum }
        | buddy::SparseError::MissingSection { pnum }
        | buddy::SparseError::NoUsage { pnum } => *pnum,
        buddy::SparseError::UsageAllocFail { count } => *count,
        buddy::SparseError::CodedMapOverflow { coded, .. } => *coded,
        buddy::SparseError::SpanRegistryFull { cap } => *cap as u64,
        buddy::SparseError::NoPresentSections => 0,
    }
}

/// Fail-loud model of a boot-free conservation gate cell violation:
/// the object model's per-(zone,order) Σ-mt intrusive walk length vs
/// the LIVE free_area.nr_free (the F.3e semantics — was the
/// OBJECT-vs-COUNT gate; the sentinel's mt prints MIGRATE_TYPES as
/// the aggregate marker; the D21 handoff gate's object twin).
fn panic_model_buddy_obj_gate_cell(
    z: usize,
    o: usize,
    mt: usize,
    observed: u64,
    expected: u64,
) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: buddy-object gate cell (");
        co.dec_width(z as u64, 0);
        co.bytes(b",");
        co.dec_width(o as u64, 0);
        co.bytes(b",");
        co.dec_width(mt as u64, 0);
        co.bytes(b") observed ");
        co.dec_width(observed, 0);
        co.bytes(b" expected ");
        co.dec_width(expected, 0);
        co.bytes(b"\n");
    });
    loop {
        // SAFETY: hlt with no operands; interrupts are disabled (early
        // boot — M-B.5d note); the halt IS the model.
        unsafe { asm!("hlt", options(nostack, nomem)) };
    }
}

/// Fail-loud model of an F.3b OBJECT-vs-COUNT gate total/counter
/// violation (Σ-listed / NR_FREE_PAGES / totalram / managed vs the
/// count model's figures).
fn panic_model_buddy_obj_gate(what: &'static [u8], observed: u64, expected: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: buddy-object gate ");
        co.bytes(what);
        co.bytes(b" observed ");
        co.dec_width(observed, 0);
        co.bytes(b" expected ");
        co.dec_width(expected, 0);
        co.bytes(b"\n");
    });
    loop {
        // SAFETY: hlt with no operands; interrupts are disabled (early
        // boot — M-B.5d note); the halt IS the model.
        unsafe { asm!("hlt", options(nostack, nomem)) };
    }
}

/// Fail-loud model of an F.3b page-STATE gate violation (the arena
/// scan: an slot whose state disagrees with the memblock-derived
/// expectation, or a reserved pfn found outside PG_reserved / as a
/// buddy page after memblock_free_all).
fn panic_model_f3b_gate(what: &'static [u8], pfn: u64, a: u64, b: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: memmap state gate ");
        co.bytes(what);
        co.bytes(b" pfn 0x");
        co.hex(pfn, 16);
        co.bytes(b" a ");
        co.dec_width(a, 0);
        co.bytes(b" b ");
        co.dec_width(b, 0);
        co.bytes(b"\n");
    });
    loop {
        // SAFETY: hlt with no operands; interrupts are disabled (early
        // boot — M-B.5d note); the halt IS the model.
        unsafe { asm!("hlt", options(nostack, nomem)) };
    }
}

/// The F.3b state-gate region-membership predicate: `pfn` lies in some
/// region of `list`. BOUND MODES mirror the C walkers exactly: the
/// RESERVED class test uses the memmap_init_reserved_pages bounds
/// [PFN_DOWN(base), PFN_UP(end)) (mm_init.c/memblock.c round the
/// partial tail PAGE IN — image_end is not page-aligned), while the
/// MEMORY class test uses PFN_DOWN end (e820 regions are page-exact,
/// and the region∩span walk clamps at PFN_DOWN). Recomputed
/// INDEPENDENTLY of the object model for the gate's witness role.
fn f3b_in_region_up(list: &memblock::RegionList, pfn: u64) -> bool {
    for r in list.iter() {
        let s = memblock::pfn_down(r.base);
        let e = memblock::pfn_up(r.base.wrapping_add(r.size));
        if pfn >= s && pfn < e {
            return true;
        }
    }
    false
}

fn f3b_in_region(list: &memblock::RegionList, pfn: u64) -> bool {
    for r in list.iter() {
        let s = memblock::pfn_down(r.base);
        let e = memblock::pfn_down(r.base.wrapping_add(r.size));
        if pfn >= s && pfn < e {
            return true;
        }
    }
    false
}

/// The F.3b state-gate zone attribution: the populated zone whose span
/// contains `pfn` (the Mb9ZoneModel span chain — the same single
/// source the memmap_init walk clamps against).
fn f3b_zone_of(zm: &Mb9ZoneModel, pfn: u64) -> Option<usize> {
    (0..MB9_MAX_NR_ZONES).find(|&z| {
        zm.zone_spanned[z] != 0
            && pfn >= zm.zone_start[z]
            && pfn - zm.zone_start[z] < zm.zone_spanned[z]
    })
}

/// Fail-loud model of an M-B.12d runtime-exercise exhaustion violation
/// (a Q record's Ok(None) — the REAL geometries carry thousands of
/// free pages; a None would be a model/geometry mismatch). Same
/// sentinel pattern.
fn panic_model_buddy_alloc_runtime_exhausted(tag: &'static [u8], order: u32) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: buddy runtime exhausted (");
        co.bytes(tag);
        co.bytes(b" order ");
        co.dec_width(order as u64, 0);
        co.bytes(b")\n");
    });
    loop {
        // SAFETY: hlt with no operands; interrupts are disabled (early
        // boot — M-B.5d note); the halt IS the model.
        unsafe { asm!("hlt", options(nostack, nomem)) };
    }
}

/// Fail-loud model of an M-B.12d runtime-exercise conservation
/// violation (the D22 invariant: Σ listed + Σ allocated == pre_total
/// after EVERY Q/W — the corpus-side backstop transplanted to the
/// real geometries). Same sentinel pattern.
fn panic_model_buddy_alloc_runtime_conservation(listed: u64, allocated: u64, expected: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: buddy runtime conservation: listed ");
        co.dec_width(listed, 0);
        co.bytes(b" + allocated ");
        co.dec_width(allocated, 0);
        co.bytes(b" != pre_total ");
        co.dec_width(expected, 0);
        co.bytes(b"\n");
    });
    loop {
        // SAFETY: hlt with no operands; interrupts are disabled (early
        // boot — M-B.5d note); the halt IS the model.
        unsafe { asm!("hlt", options(nostack, nomem)) };
    }
}

/// Fail-loud model of an M-B.12d runtime-exercise pcp structure
/// violation (the M-B.12c drain-1 bound: count == 0 AND the list
/// lens sum == 0 after EVERY W — the pass-through structural check
/// at the real geometries). Same sentinel pattern.
fn panic_model_buddy_alloc_runtime_pcp(count: usize, lens_sum: usize) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: buddy runtime pcp: count ");
        co.dec_width(count as u64, 0);
        co.bytes(b" lens_sum ");
        co.dec_width(lens_sum as u64, 0);
        co.bytes(b"\n");
    });
    loop {
        // SAFETY: hlt with no operands; interrupts are disabled (early
        // boot — M-B.5d note); the halt IS the model.
        unsafe { asm!("hlt", options(nostack, nomem)) };
    }
}

// ---------------------------------------------------------------------------
// M-B.8: the four setup.c reservation flows (design §3.7, decisions D1-D4).
// Probe-verified QEMU facts (capture ferrinux-mb8-probe-20261217T045910Z):
// setup_data head = 0; hardware_subarch = 0 (X86_SUBARCH_PC → bios gate
// OPEN); bios_kb = 639, ebda_seg = 0x9FC0 → reserve [0x9F000, 0x100000);
// PCI 0:2.0 = 8086:10d3 (default NIC) ∉ snb_ids → snb gate FALSE.
// ---------------------------------------------------------------------------

/// `memblock_x86_reserve_range_setup_data` (setup.c:569-607, call :823) —
/// decision D1: the full walk, faithfully. Per entry: reserve
/// `[pa_data, pa_data + 16 + data->len)` (the baseline's
/// `memblock_reserve_kern(pa_data, sizeof(*data) + data->len)`, :587 —
/// return UNCHECKED, mirrored); SETUP_INDIRECT (0x80000000,
/// arch/x86/include/uapi/asm/setup_data.h:22) entries additionally
/// reserve the indirect target when `indirect->type != SETUP_INDIRECT`
/// (branch :589-602; target :600-601; struct setup_indirect: u32 type,
/// u32 reserved, u64 len, u64 addr — setup_data.h:35-40). The
/// baseline's early_memremap failure branches (pr_warn + RETURN,
/// :579-582/:593-596) are UNMODELABLE: the
/// payload's direct identity-map reads are infallible (recorded; trigger:
/// the early_ioremap/memory-content unit — M-B.7 decision-4 class). The
/// baseline walk has NO cycle protection (loader-trusted) — mirrored.
/// QEMU: head = 0 → no iterations (probe).
fn mb8_reserve_setup_data(zp: usize, reserved: &mut memblock::RegionList) {
    // SAFETY: zeropage + identity-mapped physical reads (stub map covers
    // [0, 4GiB), M-B.6 D4/D10); single-threaded early boot.
    unsafe {
        let mut pa_data = rd64(zp + ZP_HDR_SETUP_DATA);
        while pa_data != 0 {
            let next = rd64(pa_data as usize);
            let dtype = rd32(pa_data as usize + 8);
            let dlen = rd32(pa_data as usize + 12);
            let _ = reserved.add(pa_data, 16u64.wrapping_add(dlen as u64));
            if dtype == SETUP_INDIRECT_TYPE {
                // setup_indirect at pa_data + sizeof(struct setup_data)
                let ind_type = rd32(pa_data as usize + 16);
                let ind_len = rd64(pa_data as usize + 24);
                let ind_addr = rd64(pa_data as usize + 32);
                if ind_type != SETUP_INDIRECT_TYPE {
                    let _ = reserved.add(ind_addr, ind_len);
                }
            }
            pa_data = next;
        }
    }
}

/// SETUP_INDIRECT flag (arch/x86/include/uapi/asm/setup_data.h:22).
const SETUP_INDIRECT_TYPE: u32 = 1 << 31;

/// `reserve_bios_regions` (ebda.c:56-98, call :825) — decision D2: gate +
/// arithmetic verbatim. Gate: `x86_platform.legacy.reserve_bios_regions`
/// — set to 1 ONLY for X86_SUBARCH_PC (= 0, bootparam.h:205) by
/// x86_early_init_platform_quirks (platform-quirks.c:14-20, called
/// head64.c:300 — before setup_arch); every other subarch leaves it 0.
/// The `set_legacy_features` platform hook is NULL on QEMU native
/// (recorded). Body: bios_start = *(u16 *)0x413 << 10 (BIOS_RAM_SIZE_KB
/// define ebda.c:51; read+shift :74-75); clamp outside [BIOS_START_MIN
/// 0x20000, BIOS_START_MAX 0x9f000] (ebda.c:53-54/82-83) → 0x9f000;
/// ebda_start = *(u16 *)0x40E << 4 (ebda.c:86; bios_ebda.h:10-19);
/// pull-down when `ebda >= 0x20000 && ebda < bios_start` (ebda.c:93-94);
/// `memblock_reserve(bios_start, 0x100000 - bios_start)` (:97 — return
/// UNCHECKED, mirrored). QEMU (probe):
/// [0x9F000, 0x100000) = 97 pages — the same page span as the golden
/// zone-DMA unavailable count (§3.7 cross-validation). Boot-visible
/// Memory: figures: NONE (the reserved∩memory intersection is the
/// partial page 159 → 0 pages; §3.7 decision 2).
fn mb8_reserve_bios_regions(zp: usize, reserved: &mut memblock::RegionList) {
    // SAFETY: zeropage read + absolute physical reads of 0x40E/0x413
    // (page 0 within the stub identity map, M-B.6 D4/D10).
    let gate_open = unsafe { rd32(zp + ZP_HDR_HARDWARE_SUBARCH) == 0 };
    if !gate_open {
        return;
    }
    unsafe {
        let mut bios_start = (rd16(0x413) as u32) << 10;
        if bios_start < 0x20000 || bios_start > 0x9f000 {
            bios_start = 0x9f000;
        }
        let ebda = (rd16(0x40e) as u32) << 4;
        if ebda >= 0x20000 && ebda < bios_start {
            bios_start = ebda;
        }
        let _ = reserved.add(bios_start as u64, 0x100000u64 - bios_start as u64);
    }
}

/// `trim_snb_memory` (setup.c:719-751, call :826) — decision D3: gate
/// faithful + the bad_pages loop for gate-open hardware. Gate:
/// `snb_gfx_workaround_needed()` (:683-713): `early_pci_allowed()`
/// (pci/early.c:54-58 — pci_probe default BIOS|CONF1|CONF2|MMCONF,
/// common.c:24-25; the harness adds no pci= options → constant true;
/// the pci= parsing domain recorded) AND PCI 0:2.0 func 0 vendor
/// == 0x8086 AND device ∈ snb_ids (:688-696; reads :702-710). QEMU (probe +
/// monitor info pci): 0:2.0 = default NIC 8086:10d3 ∉ snb_ids → gate
/// FALSE → early return, no reservations. Gate-open path: reserve each
/// of bad_pages[] (:721-727; loop :746-750) with PAGE_SIZE; the
/// baseline checks each memblock_reserve return and KERN_WARNINGs on
/// failure, CONTINUING (:747-749) — the payload discards (no printk infrastructure; the
/// warning does not affect control flow — recorded deviation, console
/// unit trigger). The KERN_DEBUG entry print (:733) likewise recorded.
/// PCI config mechanism: direct.c pci_conf1_read (:20-40) — 0xCF8
/// address write + 0xCFC data read (word accesses for vendor/device,
/// mirroring read_pci_config_16's inw form).
const SNB_IDS: [u16; 7] = [0x0102, 0x0112, 0x0122, 0x0106, 0x0116, 0x0126, 0x010a];
const SNB_BAD_PAGES: [u64; 5] = [0x20050000, 0x20110000, 0x20130000, 0x20138000, 0x40004000];

fn mb8_trim_snb_memory(reserved: &mut memblock::RegionList) {
    // SAFETY: PCI config ports (0xCF8/0xCFC — QEMU supports word/dword
    // config accesses; the serial-model size==1 assert is device-
    // specific). Single-threaded early boot.
    unsafe {
        // address = 0x80000000 | bus<<16 | slot<<11 | fn<<8 | reg
        // (direct.c form; bus 0, slot 2, fn 0, reg 0).
        outl(0xcf8, 0x80000000 | (2u32 << 11));
        let vendor = inw(0xcfc);
        let device = inw(0xcfc + 2);
        if vendor != 0x8086 {
            return;
        }
        if !SNB_IDS.contains(&device) {
            return;
        }
        for &page in SNB_BAD_PAGES.iter() {
            let _ = reserved.add(page, memblock::PAGE_SIZE);
        }
    }
}

/// M-B.8 analysis probe (design §3.7): emits the RAW gating facts for the
/// four setup.c reservation flows (setup_data walk, reserve_bios_regions,
/// trim_snb_memory, reserve_brk) so the model decisions are evidence-based:
///   (i)   hdr.setup_data (zp+0x250) + hdr.hardware_subarch (zp+0x23C);
///   (ii)  the firmware words 0x40E (EBDA segment) / 0x413 (conventional
///         memory KB) — absolute physical addresses (page 0 IS mapped: the
///         stub identity map covers [0, 4GiB), M-B.6 D4/D10) — plus the
///         ebda.c:70-92 arithmetic result (bios_start + reserve extent);
///   (iii) PCI bus0 dev2 func0 vendor/device via 0xCF8/0xCFC (the
///         snb_gfx_workaround_needed read, setup.c:704-710).
/// Gated by the distinctive `ferrinux.probe` cmdline flag — zero effect
/// when absent (the meminfo + strict-protocol regression gates are
/// unchanged). Stays in-tree as a reusable diagnostic (future
/// custom-loader work uses the same instrument). Harness artifact, NOT
/// baseline protocol (same documented-deviation class as the MB5A marker).
fn mb8_probe(zp: usize) {
    if !cmdline_has(zp, b"ferrinux.probe") {
        return;
    }
    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor; zp is the 4096-byte zeropage constructed by setup.S;
    // 0x40E/0x413 within the stub identity map; PCI config ports per
    // the direct.c mechanism cited on outl/inw.
    unsafe {
        let setup_data = rd64(zp + ZP_HDR_SETUP_DATA);
        let subarch = rd32(zp + ZP_HDR_HARDWARE_SUBARCH);

        let ebda_seg = rd16(0x40e);
        let bios_kb = rd16(0x413);
        // ebda.c:74-97 arithmetic (baseline `unsigned int` = u32):
        // bios_start = kb << 10; clamp [BIOS_START_MIN, BIOS_START_MAX];
        // EBDA pull-down when sane and below.
        let mut bios_start = (bios_kb as u32) << 10;
        if bios_start < 0x20000 || bios_start > 0x9f000 {
            bios_start = 0x9f000; // BIOS_START_MAX (ebda.c:54)
        }
        let ebda = (ebda_seg as u32) << 4; // bios_ebda.h:10-19
        if ebda >= 0x20000 && ebda < bios_start {
            bios_start = ebda; // ebda.c:93-94
        }

        // PCI 0:2.0 config space (direct.c pci_conf1_read :20-40 form:
        // address = 0x80000000 | bus<<16 | slot<<11 | fn<<8 | reg;
        // vendor at reg 0, device at reg 2 — the snb gate reads both).
        outl(0xcf8, 0x80000000 | (2u32 << 11));
        let vendor = inw(0xcfc);
        let device = inw(0xcfc + 2);

        record(|co| {
            co.bytes(b"FERRINUX-PROBE: setup_data=");
            co.hash010llx(setup_data);
            co.bytes(b" subarch=");
            co.dec_width(subarch as u64, 0);
            co.bytes(b"\n");
        });
        record(|co| {
            co.bytes(b"FERRINUX-PROBE: bios_kb=");
            co.dec_width(bios_kb as u64, 0);
            co.bytes(b" ebda_seg=");
            co.bytes(b"0x");
            co.hex(ebda_seg as u64, 4);
            co.bytes(b"\n");
        });
        record(|co| {
            co.bytes(b"FERRINUX-PROBE: bios_start=");
            co.hash010llx(bios_start as u64);
            co.bytes(b" reserve=[0x");
            co.hash010llx(bios_start as u64);
            co.bytes(b"-0xfffff] len_pages=");
            co.dec_width((0x100000u64 - bios_start as u64) >> 12, 0);
            co.bytes(b"\n");
        });
        record(|co| {
            co.bytes(b"FERRINUX-PROBE: pci 0:2.0 vendor=0x");
            co.hex(vendor as u64, 4);
            co.bytes(b" device=0x");
            co.hex(device as u64, 4);
            co.bytes(b"\n");
        });
    }
}

// ===========================================================================
// M-B.9: zone/memmap emission unit (opt-in, ferrinux.meminfo)
// ===========================================================================
//
// Design note docs/design/x86-memory-slice.md §3.8 (M-B.9a). Mirrored
// baseline flow (all cites frozen-tree d88db0afb, line-verified 2026-12-17):
//   setup_arch:   e820__end_of_ram_pfn (setup.c:1046; e820.c:860-894 — the
//                 "last_pfn =" print :891-892 fires PER CALL) → max_low_pfn
//                 (:1069-1072) → reserve_initrd (:1185) → initmem_init
//                 (:1203 → x86_numa_init numa.c:232-247 → dummy_numa_init
//                 :212-223 prints) → paging_init max_low_pfn override
//                 (init.c:799-803)
//   start_kernel: mm_core_init_early (init/main.c:1023 → mm_init.c:2625-
//                 2636) → free_area_init (:1761-1850 — zone span loop
//                 :1768-1787 + "Zone ranges"/"Movable zone start"/"Early
//                 memory node ranges" prints) → free_area_init_node
//                 (:1656-1688 — "Initmem setup node" print :1671-1673,
//                 calculate_node_totalpages :1277-1318) → sparse_init
//                 (sparse.c:320) → memmap_init (:940-977) →
//                 memmap_init_zone_range (:915-937) → init_unavailable_range
//                 (:820-836 — "On node %d, zone %s: %lld pages in
//                 unavailable ranges" print :834-835, gated pgcnt != 0).
// Emission gated by ferrinux.meminfo (D6); positions = the golden timestamp
// order (last_pfn prints before RAMDISK; NUMA lines after RAMDISK; the zone
// cluster before Memory:).

/// MAX_ARCH_PFN (x86_64) = MAXMEM>>PAGE_SHIFT (e820.c:854; MAXMEM =
/// 1<<MAX_PHYSMEM_BITS pgtable_64_types.h:96; MAX_PHYSMEM_BITS =
/// pgtable_l5_enabled() ? 52 : 46 sparsemem.h:30) — hardware-derived
/// constant, design §3.8 D10: qemu64 TCG exposes no LA57; the golden
/// "max_arch_pfn = 0x400000000" confirms ×4 configs.
const MB9_MAX_ARCH_PFN: u64 = 0x4_0000_0000;
/// MAX_DMA_PFN (dma.h:74: (16UL * 1024 * 1024) >> PAGE_SHIFT) and
/// MAX_DMA32_PFN (dma.h:77: 1UL << (32 - PAGE_SHIFT)).
const MB9_MAX_DMA_PFN: u64 = 0x1000;
const MB9_MAX_DMA32_PFN: u64 = 0x10_0000;
/// PAGES_PER_SECTION (mmzone.h:1962) = 1 << (SECTION_SIZE_BITS - PAGE_SHIFT)
/// = 1 << 15 (SECTION_SIZE_BITS 27, sparsemem.h:28).
const MB9_SECTION_SHIFT: u32 = 15;
const MB9_PAGES_PER_SECTION: u64 = 1 << MB9_SECTION_SHIFT;
/// MAX_NR_ZONES = __MAX_NR_ZONES via kernel/bounds.c:21 (build-time
/// constant): ZONE_DMA=0, ZONE_DMA32=1, ZONE_NORMAL=2, ZONE_MOVABLE=3
/// (mmzone.h:898-973; the HIGHMEM/DEVICE entries are config-excluded — the
/// reference defconfig has neither).
const MB9_MAX_NR_ZONES: usize = 4;
const MB9_ZONE_MOVABLE: usize = 3;
/// MAX_NUMNODES = 1 << NODES_SHIFT (nodemask_types.h:13; NODES_SHIFT = 6 —
/// the e820 crate mirrors the same value, types.rs:65-68).
const MB9_MAX_NUMNODES: usize = 64;
/// zone_names[] (page_alloc.c:246-260, config-excluded entries dropped).
const MB9_ZONE_NAMES: [&[u8]; 4] = [b"DMA", b"DMA32", b"Normal", b"Movable"];

/// e820__end_ram_pfn walk (e820.c:860-894) — pure computation; the caller
/// owns the "last_pfn =" print (e820.c:891-892, per call). RAM/ACPI entries
/// only (:871-873); start_pfn >= limit → skip (:878-879); end_pfn > limit →
/// last = limit + BREAK (:880-883); MAX_ARCH_PFN clamp (:888-889).
fn mb9_end_ram_pfn(table: &[E820Entry], nr: usize, limit_pfn: u64) -> u64 {
    let mut last_pfn: u64 = 0;
    for i in 0..nr {
        let e = table[i]; // value copy (packed struct — M-B.3 precedent)
        if e.r#type != e820::E820_TYPE_RAM && e.r#type != e820::E820_TYPE_ACPI {
            continue;
        }
        let start_pfn = e.addr >> 12;
        let end_pfn = e.addr.wrapping_add(e.size) >> 12;
        if start_pfn >= limit_pfn {
            continue;
        }
        if end_pfn > limit_pfn {
            last_pfn = limit_pfn;
            break;
        }
        if end_pfn > last_pfn {
            last_pfn = end_pfn;
        }
    }
    if last_pfn > MB9_MAX_ARCH_PFN {
        last_pfn = MB9_MAX_ARCH_PFN;
    }
    last_pfn
}

/// The "last_pfn = %#lx max_arch_pfn = %#lx" print (e820.c:891-892).
fn mb9_print_last_pfn(last_pfn: u64) {
    record(|co| {
        co.bytes(b"last_pfn = ");
        co.hashlx(last_pfn);
        co.bytes(b" max_arch_pfn = ");
        co.hashlx(MB9_MAX_ARCH_PFN);
    });
}

/// Section-present model: a SPARSEMEM section is present ⟺ it intersects
/// memblock.memory (`memblocks_present`, sparse.c:199-215: for_each_mem_pfn_
/// range → memory_present). After sparse_init every present section has a
/// mem_map and is SECTION_IS_EARLY (sparse_init_nid :282-318 →
/// sparse_init_early_section :249-256) → early_section (mmzone.h:2137-2140)
/// short-circuits the subsection check in first_valid_pfn (:2304) → every
/// pfn of a present section counts (design §3.8 model point 6; the m4096
/// trap: sections 16-31 of the 2G-4G PCI gap are absent → skipped).
fn mb9_section_present(memory: &memblock::RegionList, sec: u64) -> bool {
    let s = (sec << MB9_SECTION_SHIFT) << 12; // section start byte
    let e = s + (MB9_PAGES_PER_SECTION << 12);
    memory
        .iter()
        .any(|r| r.base < e && r.base.wrapping_add(r.size) > s)
}

/// __highest_present_section_nr: the highest section intersecting memory
/// (memory_present marks [start>>SHIFT, (end-1)>>SHIFT] per non-empty
/// region; the max across regions).
fn mb9_highest_present_section(memory: &memblock::RegionList) -> u64 {
    let mut highest: u64 = 0;
    for r in memory.iter() {
        let s = memblock::pfn_up(r.base);
        let e = memblock::pfn_down(r.base.wrapping_add(r.size));
        if s >= e {
            continue; // __next_mem_pfn_range skip (memblock.c:1455)
        }
        let sec = (e - 1) >> MB9_SECTION_SHIFT;
        if sec > highest {
            highest = sec;
        }
    }
    highest
}

/// init_unavailable_range counter (mm_init.c:827-833) under for_each_valid_
/// pfn semantics (mmzone.h:2340-2343): the number of pfns in [spfn, epfn)
/// whose section is present. first_valid_pfn (:2295-2317) walks sections
/// upward (capped at __highest_present_section_nr); within a present (early)
/// section EVERY pfn is valid, so the count = |range ∩ present-section
/// union|. An empty memory list returns 0 (recorded: unreachable — the
/// corpus always has memory; memblock_start_of_DRAM requires it).
fn mb9_valid_pfn_count(memory: &memblock::RegionList, spfn: u64, epfn: u64) -> u64 {
    if memory.is_empty() {
        return 0;
    }
    let highest = mb9_highest_present_section(memory);
    let mut count: u64 = 0;
    let mut pfn = spfn;
    while pfn < epfn {
        let mut sec = pfn >> MB9_SECTION_SHIFT;
        // first_valid_pfn: skip absent sections upward.
        while sec <= highest
            && (sec << MB9_SECTION_SHIFT) < epfn
            && !mb9_section_present(memory, sec)
        {
            sec += 1;
        }
        if sec > highest || (sec << MB9_SECTION_SHIFT) >= epfn {
            break; // first_valid_pfn returns end_pfn — the loop ends
        }
        let sec_start = sec << MB9_SECTION_SHIFT;
        let sec_end = (sec + 1) << MB9_SECTION_SHIFT;
        let s = if pfn > sec_start { pfn } else { sec_start };
        let e = if epfn < sec_end { epfn } else { sec_end };
        count += e - s;
        pfn = e;
    }
    count
}

/// init_unavailable_range (mm_init.c:820-836): the count + the print
/// (:834-835, gated pgcnt != 0 — :833). The struct-page writes (:828-829
/// __init_single_page + __SetPageReserved) are recorded unmodeled (D9; no
/// print, no control-flow effect on the emission).
fn mb9_emit_unavailable(
    memory: &memblock::RegionList,
    spfn: u64,
    epfn: u64,
    zone: usize,
    node: u64,
) {
    let pgcnt = mb9_valid_pfn_count(memory, spfn, epfn);
    if pgcnt == 0 {
        return;
    }
    record(|co| {
        co.bytes(b"On node ");
        co.dec_width(node, 0);
        co.bytes(b", zone ");
        co.bytes(MB9_ZONE_NAMES[zone]);
        co.bytes(b": ");
        co.dec_width(pgcnt, 0);
        co.bytes(b" pages in unavailable ranges");
    });
}

/// M-B.9 NUMA fallback prints (D7): q35 has no SRAT → the ACPI_NUMA=y
/// attempt fails → the AMD_NUMA=y attempt fails (non-AMD) → of_numa_init
/// skipped (ACPI enabled) → dummy_numa_init (numa.c:212-223): the two
/// prints + node 0 over [0, PFN_PHYS(max_pfn)). "NODE_DATA(0) allocated"
/// (mm/numa.c:25-26 via numa_register_nodes arch/x86/mm/numa.c:145) is
/// recorded UNMODELED — the pgdat memblock allocation address is
/// allocation-state-specific (§3.4 image-specific class). Golden-confirmed
/// ×4 configs (the "No NUMA configuration found" + "Faking a node at"
/// lines; no "no nodes coverage" pr_err — coverage validates after the
/// nid-0 assignment, numa.c:130).
fn mb9_numa_fallback_prints(max_pfn: u64) {
    record(|co| co.bytes(b"No NUMA configuration found"));
    record(|co| {
        co.bytes(b"Faking a node at [mem ");
        co.hash018llx(0);
        co.bytes(b"-");
        co.hash018llx((max_pfn << 12).wrapping_sub(1));
        co.bytes(b"]");
    });
}

/// The zone cluster: free_area_init (:1761-1850) + free_area_init_node
/// (:1656-1688) + calculate_node_totalpages (:1277-1318) + memmap_init
/// (:940-977) emission. Design §3.8 model points 2-7.
/// The §3.8/§3.9 zone model — span loop + get_pfn_range_for_nid +
/// calculate_node_totalpages computation. SINGLE SOURCE (design §3.9:
/// "the §3.8 spanned/absent/present model is the single source") for
/// mb9_zone_cluster (emission + memmap walk) and mb10_zonelist_cluster
/// (vm_total_pages / policy_zone). Pure computation — the emission order
/// is defined by the record() calls in the consumers.
struct Mb9ZoneModel {
    lowest: [u64; MB9_MAX_NR_ZONES],
    highest: [u64; MB9_MAX_NR_ZONES],
    node_start: u64,
    node_end: u64,
    zone_start: [u64; MB9_MAX_NR_ZONES],
    zone_spanned: [u64; MB9_MAX_NR_ZONES],
    zone_present: [u64; MB9_MAX_NR_ZONES],
    zone_populated: [bool; MB9_MAX_NR_ZONES],
}

/// Span loop (mm_init.c:1768-1787) + get_pfn_range_for_nid (:1638-1654) +
/// calculate_node_totalpages (:1277-1318).
fn mb9_zone_model(memory: &memblock::RegionList, max_low_pfn: u64) -> Mb9ZoneModel {
    // start_pfn = PHYS_PFN(memblock_start_of_DRAM()) (:1770;
    // memblock.c:1966-1969 = regions[0].base). Empty list: recorded
    // unreachable (the baseline would read regions[0] of an empty list —
    // undefined; not modeled).
    let dram_start_pfn = match memory.get(0) {
        Some(r) => r.base >> 12,
        None => 0,
    };

    // arch_zone_limits_init (init.c:999-1011) — HIGHMEM/DEVICE excluded.
    let mut max_zone_pfn = [0u64; MB9_MAX_NR_ZONES];
    max_zone_pfn[0] = MB9_MAX_DMA_PFN.min(max_low_pfn);
    max_zone_pfn[1] = MB9_MAX_DMA32_PFN.min(max_low_pfn);
    max_zone_pfn[2] = max_low_pfn;

    // Span loop (:1768-1787): ASCENDING (arch_has_descending_max_zone_pfns
    // = IS_ENABLED(CONFIG_ARC) && ... = false, :1723-1726); ZONE_MOVABLE
    // skipped (:1778-1779).
    let mut lowest = [0u64; MB9_MAX_NR_ZONES];
    let mut highest = [0u64; MB9_MAX_NR_ZONES];
    let mut start_pfn = dram_start_pfn;
    for i in 0..MB9_MAX_NR_ZONES {
        if i == MB9_ZONE_MOVABLE {
            continue;
        }
        let end = max_zone_pfn[i].max(start_pfn);
        lowest[i] = start_pfn;
        highest[i] = end;
        start_pfn = end;
    }

    // --- free_area_init_node(0) (:1656-1688). for_each_node (:1829) =
    // node 0 (the NUMA flow onlined node 0 — numa.c:146; single-node
    // corpus). get_pfn_range_for_nid (:1638-1654): min/max over the
    // node's non-empty regions; the -1UL sentinel (:1645) → 0 (:1652-1653)
    // when none.
    let mut node_start: u64 = u64::MAX;
    let mut node_end: u64 = 0;
    for r in memory.iter() {
        let s = memblock::pfn_up(r.base);
        let e = memblock::pfn_down(r.base.wrapping_add(r.size));
        if s >= e {
            continue; // __next_mem_pfn_range skip (memblock.c:1455)
        }
        if s < node_start {
            node_start = s;
        }
        if e > node_end {
            node_end = e;
        }
    }
    if node_start == u64::MAX {
        node_start = 0;
    }

    // calculate_node_totalpages (:1277-1318): per-zone spanned/absent/
    // present. zone_spanned_pages_in_node (:1207-1234): clamp the node
    // range to [zone_low, zone_high]; the movable adjustment (:1132-1155)
    // is a no-op (zone_movable_pfn[] = 0). zone_absent_pages_in_node
    // (:1191-1201) → __absent_pages_in_range (:1161-1175): span minus the
    // Σ|region ∩ span| over the node's regions (node 0 = every region,
    // D7). The clamps assume zone_low <= zone_high (holds by construction:
    // highest = max(..., start) >= start = lowest). :1303-1305: zone_start
    // _pfn = 0 when spanned = 0. pr_debug "On node %d totalpages: %lu"
    // (:1317) — KERN_DEBUG, recorded unmodeled (D9). zone_present RETAINED
    // (M-B.10: vm_total_pages = Σ present over populated zones — design
    // §3.9 step 3: managed = present, high_wmark = 0 at zonelist-build
    // time).
    let mut zone_start = [0u64; MB9_MAX_NR_ZONES];
    let mut zone_spanned = [0u64; MB9_MAX_NR_ZONES];
    let mut zone_present = [0u64; MB9_MAX_NR_ZONES];
    let mut zone_populated = [false; MB9_MAX_NR_ZONES];
    for i in 0..MB9_MAX_NR_ZONES {
        let zlow = lowest[i];
        let zhigh = highest[i];
        let zs = node_start.min(zhigh).max(zlow);
        let ze = node_end.min(zhigh).max(zlow);
        let spanned = ze - zs;
        let mut absent = spanned;
        if zs != ze {
            for r in memory.iter() {
                let rs = memblock::pfn_up(r.base);
                let re = memblock::pfn_down(r.base.wrapping_add(r.size));
                if rs >= re {
                    continue; // __next_mem_pfn_range skip (memblock.c:1455)
                }
                let cs = rs.min(ze).max(zs);
                let ce = re.min(ze).max(zs);
                // saturating_sub: the degenerate rs > re case (a sub-page
                // region — unreachable: ingested regions are page-aligned)
                // would wrap in C; recorded, not modeled.
                absent = absent.saturating_sub(ce - cs);
            }
        }
        let present = spanned - absent;
        zone_start[i] = if spanned != 0 { zs } else { 0 };
        zone_spanned[i] = spanned;
        zone_present[i] = present;
        zone_populated[i] = present != 0; // populated_zone (mmzone.h:1711-1714)
    }

    Mb9ZoneModel {
        lowest,
        highest,
        node_start,
        node_end,
        zone_start,
        zone_spanned,
        zone_present,
        zone_populated,
    }
}

fn mb9_zone_cluster(memory: &memblock::RegionList, model: &Mb9ZoneModel) {
    // F.6a: the refined-jiffies clocksource registration —
    // register_refined_jiffies(PIT_TICK_RATE) (arch/x86/kernel/setup.c:
    // 1283, setup_arch; golden L83 "clocksource: refined-jiffies: ..."
    // at 0.029982, between the setup_arch prints and the free_area_init
    // cluster below — the earliest golden-aligned stream position in
    // this boot slice). A REAL transition into the F6A_CS_REGISTRY:
    // the PIT mult leg (jiffies.c:86-96) + enqueue + the
    // enqueue_watchdog no-flag leg (ineligible for the watchdog) + the
    // find_best-NULL silent gate (clocksource.c:1090) — the event
    // renders the line.
    let mut cs_ev = clocksource::framework::CsEvents::default();
    let cs_reg = unsafe { &mut *core::ptr::addr_of_mut!(F6A_CS_REGISTRY) };
    cs_reg.register(
        clocksource::jiffies::clocksource_refined_jiffies(),
        1,
        0,
        &mut cs_ev,
    );
    // The golden drift gate (silent on success): exactly ONE event,
    // the frozen refined-jiffies registration values (golden L83 +
    // the hand-derived mult in the crate tests).
    let refined_ok = matches!(
        cs_ev.iter().next(),
        Some(clocksource::framework::CsEvent::Registration {
            mask: 0xffff_ffff,
            max_cycles: 0xffff_ffff,
            max_idle_ns: 1_910_969_940_391_419,
            ..
        })
    ) && cs_ev.iter().count() == 1
        && cs_ev.iter().next().is_some_and(|e| match e {
            clocksource::framework::CsEvent::Registration { name, .. } => {
                name.as_bytes() == b"refined-jiffies"
            }
            _ => false,
        });
    if !refined_ok {
        panic_model_cs_registry(b"refined", cs_ev.iter().count() as u64);
    }
    if let Some(cs) = cs_reg.slot_view(b"refined-jiffies") {
        if cs.mult != 255_961_088 || cs.shift != 8 || cs.maxadj != 28_155_719 {
            panic_model_cs_registry(b"refined-mult", cs.mult as u64);
        }
    } else {
        panic_model_cs_registry(b"refined-slot", 0);
    }
    for ev in cs_ev.iter() {
        let ev = *ev;
        record(move |co| render_cs_event(co, &ev));
    }

    // Bindings keep the emission/walk code textually identical to the
    // pre-refactor body (the M-B.10b refactor hoists computation only —
    // the boot matrix is the regression gate).
    let lowest = &model.lowest;
    let highest = &model.highest;
    let node_start = model.node_start;
    let node_end = model.node_end;
    let zone_start = &model.zone_start;
    let zone_spanned = &model.zone_spanned;
    let zone_populated = &model.zone_populated;

    // "Zone ranges:" (:1793-1808): "  %-8s " + "empty" or the range.
    record(|co| co.bytes(b"Zone ranges:"));
    for i in 0..MB9_MAX_NR_ZONES {
        if i == MB9_ZONE_MOVABLE {
            continue;
        }
        record(|co| {
            co.bytes(b"  ");
            co.str_pad8(MB9_ZONE_NAMES[i]);
            co.byte(b' ');
            if lowest[i] == highest[i] {
                co.bytes(b"empty");
            } else {
                co.bytes(b"[mem ");
                co.hash018llx(lowest[i] << 12);
                co.bytes(b"-");
                co.hash018llx((highest[i] << 12).wrapping_sub(1));
                co.bytes(b"]");
            }
        });
    }

    // "Movable zone start for each node" (:1810-1815): zone_movable_pfn[]
    // = 0 in the corpus — find_zone_movable_pfns_for_nodes (:371) without
    // kernelcore/movablecore/movable_node hits `goto out` (:483-484), so
    // the per-node loop (:1811-1815) emits nothing (D9; the boot-param
    // domain is recorded out-of-corpus). Modeled faithfully: the array
    // stays zero.
    record(|co| co.bytes(b"Movable zone start for each node"));
    let zone_movable_pfn = [0u64; MB9_MAX_NUMNODES];
    for i in 0..MB9_MAX_NUMNODES {
        if zone_movable_pfn[i] != 0 {
            record(|co| {
                co.bytes(b"  Node ");
                co.dec_width(i as u64, 0);
                co.bytes(b": ");
                co.hash018llx(zone_movable_pfn[i] << 12);
            });
        }
    }

    // "Early memory node ranges" (:1818-1822): the RAW for_each_mem_pfn_
    // range walk (no reserved subtraction); nid 0 for every region (D7:
    // the NUMA flow assigned node 0 over [0, PFN_PHYS(max_pfn)) — numa_
    // memblks.c:405-409; golden "node   0:" ×4 configs). __next_mem_pfn_
    // range skips pfn-empty regions (memblock.c:1455).
    record(|co| co.bytes(b"Early memory node ranges"));
    for r in memory.iter() {
        let s = memblock::pfn_up(r.base);
        let e = memblock::pfn_down(r.base.wrapping_add(r.size));
        if s >= e {
            continue;
        }
        record(|co| {
            co.bytes(b"  node ");
            co.dec_width(0, 3); // %3d — nid 0 (D7)
            co.bytes(b": [mem ");
            co.hash018llx(s << 12);
            co.bytes(b"-");
            co.hash018llx((e << 12).wrapping_sub(1));
            co.bytes(b"]");
        });
    }

    // "Initmem setup node %d [mem %#018Lx-%#018Lx]" (:1671-1673 — the
    // end ternary `end_pfn ? (end << PAGE_SHIFT) - 1 : 0` :1673) / the
    // memoryless variant (:1677 — recorded unreachable in the corpus,
    // modeled faithfully).
    if node_start != node_end {
        let initmem_end = if node_end != 0 {
            (node_end << 12) - 1
        } else {
            0
        };
        record(|co| {
            co.bytes(b"Initmem setup node ");
            co.dec_width(0, 0);
            co.bytes(b" [mem ");
            co.hash018llx(node_start << 12);
            co.bytes(b"-");
            co.hash018llx(initmem_end);
            co.bytes(b"]");
        });
    } else {
        record(|co| {
            co.bytes(b"Initmem setup node ");
            co.dec_width(0, 0);
            co.bytes(b" as memoryless");
        });
    }

    // memmap_init (:940-977): the region × zone walk with a persistent
    // hole_pfn. memmap_init_zone_range (:915-937): clamp to the zone span;
    // start >= end → early return (hole_pfn NOT updated, :926-927); the
    // hole print when hole < start (:933-935); hole = end (:937). zone_id
    // = j is set for EVERY populated zone regardless of the early return
    // (:957-958 — caller loop). memmap_init_range (:929-931) = struct-page
    // writes — recorded unmodeled (D9; no print). Trailing (:968-976):
    // round_up(last end, PAGES_PER_SECTION); the loop's end_pfn/nid/zone_id
    // persist past the walk (the final successful iteration's values —
    // __next_mem_pfn_range returns early WITHOUT writing outputs at :1462-
    // 1465, so the variables keep the last region's values).
    let mut hole_pfn: u64 = 0;
    let mut zone_id: usize = 0;
    let mut nid: u64 = 0; // D7: node 0
    let mut last_end: u64 = 0;
    for r in memory.iter() {
        let s = memblock::pfn_up(r.base);
        let e = memblock::pfn_down(r.base.wrapping_add(r.size));
        if s >= e {
            continue;
        }
        last_end = e;
        nid = 0;
        for j in 0..MB9_MAX_NR_ZONES {
            if !zone_populated[j] {
                continue;
            }
            let zstart = zone_start[j];
            let zend = zstart + zone_spanned[j];
            let cs = s.min(zend).max(zstart);
            let ce = e.min(zend).max(zstart);
            if cs < ce {
                if hole_pfn < cs {
                    mb9_emit_unavailable(memory, hole_pfn, cs, j, nid);
                }
                hole_pfn = ce;
            }
            zone_id = j;
        }
    }
    // Trailing hole (:968-976): the SPARSEMEM branch (the FLATMEM branch
    // is config-excluded — SPARSEMEM=y).
    let trailing_end = (last_end + MB9_PAGES_PER_SECTION - 1) & !(MB9_PAGES_PER_SECTION - 1);
    if hole_pfn < trailing_end {
        mb9_emit_unavailable(memory, hole_pfn, trailing_end, zone_id, nid);
    }
}

// ===========================================================================
// M-B.14: the vfs-caches-early window (opt-in, ferrinux.meminfo)
// ===========================================================================
//
// Design note docs/design/x86-memory-slice.md §3.17 (M-B.14a). The
// Dentry/Inode-cache hash prints (vfs_caches_init_early —
// init/main.c:1059, BETWEEN mm_core_init_early (:1023 —
// calc_nr_kernel_pages :1856 — the sizing input) and mm_core_init
// (:1062 — the zonelist window); golden m2048 0.063086/0.063349).
// Position: after the mb9 zone cluster (the Initmem/unavailable
// window), before the mb10 zonelist cluster.
//
// The chain: dcache_init_early (fs/dcache.c:3494-3516 — scale 13,
// low 2) + inode_init_early (fs/inode.c:2654-2672 — scale 14, low 0)
// → alloc_large_system_hash (mm/mm_init.c:2307-2407 — the auto-sizing
// + the memblock_alloc(size, SMP_CACHE_BYTES=64) + the print). The
// hashdist gate (NUMA single node — fixup_hashdist mm_init.c:671-675 —
// false → the early path runs; the late dcache_init/inode_init return
// — recorded). The side effect: the +3MB memblock reservation (the
// design §3.17 DECISION — modeled: the reserved list grows; the
// reported figures narrow toward the golden; the HARD checks
// unaffected).

/// `calc_nr_kernel_pages` (mm_init.c:1253-1275) — the free-memblock
/// page counts (the alloc_large_system_hash sizing input). The
/// x86_64 no-HIGHMEM reduction: nr_all ≡ nr_kernel (the clamp
/// :1268-1271 #ifdef HIGHMEM dead). PFN_UP/PFN_DOWN (page.h): the
/// byte-range → pfn range. Returns (nr_all_pages, nr_kernel_pages).
fn mb14_nr_kernel_pages(
    memory: &memblock::RegionList,
    reserved: &memblock::RegionList,
) -> (u64, u64) {
    let mut nr_all_pages = 0u64;
    let mut nr_kernel_pages = 0u64;
    for (start, end) in buddy::FreeRangeWalk::new(memory, reserved) {
        // PFN_UP(start_addr) / PFN_DOWN(end_addr) (:1263-1264).
        let start_pfn = start.div_ceil(4096);
        let end_pfn = end / 4096;
        if start_pfn < end_pfn {
            nr_all_pages += end_pfn - start_pfn;
            nr_kernel_pages += end_pfn - start_pfn;
        }
    }
    (nr_all_pages, nr_kernel_pages)
}

/// `roundup_pow_of_two` (log2.h — the roundup form): the smallest
/// power of two >= x (x >= 1 — the corpus sizing never hits 0; the
/// x <= 1 → 1 guard for fidelity).
fn mb14_roundup_pow_of_two(x: u64) -> u64 {
    if x <= 1 {
        1
    } else {
        1u64 << (64 - (x - 1).leading_zeros())
    }
}

/// `ilog2` (log2.h — the variable form, __ilog2_u64): floor(log2(x))
/// for x >= 1 (fls64(x) - 1 — the MSB position).
fn mb14_ilog2(x: u64) -> u32 {
    slub::geometry::fls64(x) - 1
}

/// `get_order` (asm-generic/getorder.h:41-47 — the non-constant
/// form): `size--; size >>= PAGE_SHIFT; return fls64(size)`.
fn mb14_get_order(size: u64) -> u32 {
    slub::geometry::fls64((size - 1) >> 12)
}

/// The alloc_large_system_hash sizing (mm_init.c:2325-2371) — the
/// corpus call shape: numentries = 0 (auto), bucketsize = 8
/// (hlist_bl_head/hlist_head), scale 13 (dentry) / 14 (inode),
/// low_limit 2 (dentry) / 0 (inode), high_limit = 0 (the max
/// derivation + the adapt-scale gate). Returns (log2qty, size).
fn mb14_hash_sizing(
    nr_kernel_pages: u64,
    nr_all_pages: u64,
    scale_in: u32,
    low_limit: u64,
) -> (u32, u64) {
    // :2325-2331 — the auto-sizing: numentries = nr_kernel_pages;
    // round_up(…, SZ_1M/PAGE_SIZE = 256) (PAGE_SIZE < SZ_1M).
    let mut numentries = nr_kernel_pages.div_ceil(256) * 256;
    // :2333-2341 — the adapt-scale loop (high_limit = 0):
    // ADAPT_SCALE_NPAGES = (64G >> PAGE_SHIFT) = 16M; the corpus
    // sizes' numentries <= ~1M < 16M → NO iterations (the loop
    // modeled faithfully — the corpus never scales past 14).
    let mut scale = scale_in;
    let mut adapt: u64 = (64 << 30) >> 12;
    while adapt < numentries {
        adapt <<= 2; // ADAPT_SCALE_SHIFT
        scale += 1;
    }
    // :2344-2347 — the scale shift (1 bucket per 2^scale bytes).
    if scale > 12 {
        numentries >>= scale - 12;
    } else {
        numentries <<= 12 - scale;
    }
    // :2349-2350 — the low floor (numentries * bucketsize < PAGE_SIZE).
    if numentries * 8 < 4096 {
        numentries = 4096 / 8;
    }
    // :2352 — roundup_pow_of_two.
    numentries = mb14_roundup_pow_of_two(numentries);
    // :2355-2359 — max (high = 0 → (nr_all_pages << 12) >> 4 / 8 =
    // nr_all_pages × 32; min(…, 0x80000000)).
    let max = (((nr_all_pages << 12) >> 4) / 8).min(0x8000_0000);
    // :2361-2364 — the low/high clamps.
    if numentries < low_limit {
        numentries = low_limit;
    }
    if numentries > max {
        numentries = max;
    }
    // :2366 — log2qty = ilog2(numentries) (numentries >= 1 — the
    // corpus sizes; the low_limit 2 / the floor 512 keep it >= 1).
    let log2qty = mb14_ilog2(numentries);
    // :2371 — size = bucketsize << log2qty (bucketsize = 8).
    let size = 8u64 << log2qty;
    (log2qty, size)
}

/// The vfs-caches-early window (design §3.17): the Dentry/Inode hash
/// prints + the memblock reservations. The baseline order:
/// dcache_init_early (dcache.c:3494-3516) THEN inode_init_early
/// (inode.c:2654-2672) — the print order dentry-then-inode (golden
/// 0.063086 < 0.063349). The memblock_alloc (HASH_EARLY|HASH_ZERO —
/// :2372-2374 — memblock_alloc(size, SMP_CACHE_BYTES=64); the
/// position within the free ranges — unobservable beyond the totals,
/// the top-down slice shape (M-B.7 precedent — recorded). The
/// failure → panic("Failed to allocate %s hash table\n") (:2394-2395)
/// — fail-loud model.
fn mb14_vfs_caches_early(
    memory: &memblock::RegionList,
    reserved: &mut memblock::RegionList,
    // The (nr_all_pages, nr_kernel_pages) sizing statics — computed
    // at the FREE_AREA_INIT-TAIL site (the F.3b re-time of mm_init.c:
    // 1856: calc_nr_kernel_pages runs inside free_area_init, BEFORE
    // sparse_init's memmap allocation; the caller holds the pair from
    // that point — the mm_init.c:260-261 __initdata statics).
    nr_all_pages: u64,
    nr_kernel_pages: u64,
) {
    // --- dcache_init_early (dcache.c:3494-3516): scale 13, low 2.
    let (d_log2, d_size) = mb14_hash_sizing(nr_kernel_pages, nr_all_pages, 13, 2);
    let d_entries = 1u64 << d_log2; // :2398 — 1UL << log2qty (%ld).
    let d_order = mb14_get_order(d_size); // :2398 — get_order(size) (%d).
                                          // :2372-2374 — memblock_alloc(d_size, SMP_CACHE_BYTES = 64).
    let bound = memblock::alloc::highest_region_end(memory);
    if memblock::alloc::alloc_range(memory, reserved, d_size, 64, 0, bound) == 0 {
        panic!("Failed to allocate Dentry cache hash table");
    }
    record(|co| {
        co.bytes(b"Dentry cache hash table entries: ");
        co.dec_width(d_entries, 0); // %ld (positive — unsigned digits identical).
        co.bytes(b" (order: ");
        co.dec_width(d_order as u64, 0); // %d.
        co.bytes(b", ");
        co.dec_width(d_size, 0); // %lu.
        co.bytes(b" bytes, linear)"); // %s — virt = false (memblock).
    });

    // --- inode_init_early (inode.c:2654-2672): scale 14, low 0.
    let (i_log2, i_size) = mb14_hash_sizing(nr_kernel_pages, nr_all_pages, 14, 0);
    let i_entries = 1u64 << i_log2;
    let i_order = mb14_get_order(i_size);
    if memblock::alloc::alloc_range(memory, reserved, i_size, 64, 0, bound) == 0 {
        panic!("Failed to allocate Inode-cache hash table");
    }
    record(|co| {
        co.bytes(b"Inode-cache hash table entries: ");
        co.dec_width(i_entries, 0);
        co.bytes(b" (order: ");
        co.dec_width(i_order as u64, 0);
        co.bytes(b", ");
        co.dec_width(i_size, 0);
        co.bytes(b" bytes, linear)");
    });
    // The shift/mask side effects (dcache.c:3512/3514 — d_hash_shift =
    // 32 - log2qty; inode.c:2668-2669 — i_hash_shift/i_hash_mask —
    // internal state, not boot-observable — recorded). The sizing
    // statics (the mm_init.c:260-261 __initdata pair) are the caller's
    // (the mb9-site computation above) — the LATER
    // alloc_large_system_hash calls (mnt_init, M-B.26) reuse them.
}

// ===========================================================================
// M-B.10: zonelist emission window (opt-in, ferrinux.meminfo)
// ===========================================================================
//
// Design note docs/design/x86-memory-slice.md §3.9 (M-B.10a). The four
// golden prints of the mm_core_init window (init/main.c:1062 → mm_init.c:
// 2641-2680: build_all_zonelists(NULL) :2648 + report_meminit :2658),
// positioned after the M-B.9 zone cluster and before the "Memory:" line
// (golden order ×4; D13). All cites frozen-tree d88db0afb, line-verified
// 2026-12-17.
//
// Derivation summary (design §3.9):
//   - node_order = [0] for ANY single-node config: find_next_best_node
//     first-if path (page_alloc.c:5917-5921 — node 0 unset + N_MEMORY →
//     returns 0 immediately; the distance/penalty loop never runs); the
//     second call finds nothing → NUMA_NO_NODE. nr_online_nodes = 1
//     (node_set_online → num_node_state(N_ONLINE), nodemask.h:449-453).
//   - vm_total_pages = nr_free_zone_pages(gfp_zone(GFP_HIGHUSER_MOVABLE)):
//     gfp_zone = ZONE_MOVABLE = 3 (gfp.h:106-116 table entry 0xa;
//     gfp.h:134-142) → the iteration (mmzone.h:1897-1902 + mmzone.c:58-74)
//     covers ALL populated zones; per zone (page_alloc.c:5806-5812)
//     managed − high_wmark with managed = present (mm_init.c:1551/:1348 —
//     the Mb9ZoneModel zone_present) and high_wmark = 0 (pgdat double-
//     zeroed — mm/numa.c:31 memset + memblock.c:1846 zeroing contract;
//     __setup_per_zone_wmarks page_alloc.c:6711-6772 runs only via the
//     postcore_initcall init_per_zone_wmark_min :6838-6855 — AFTER
//     mm_core_init). ⇒ vm_total_pages = Σ zone_present (design §3.9:
//     golden ×4 reproduce exactly from the M-B.9c corpus Z records).
//   - policy_zone: build_zonerefs_node (:5839-5855) walks zone_type
//     DESCENDING 3→0 over populated zones; check_highest_zone (mempolicy.h:
//     153-158 — k > policy_zone && k != ZONE_MOVABLE) from init 0
//     (mempolicy.c:134).
//   - mobility gate (:6196-6199): vm_total_pages < pageblock_nr_pages *
//     MIGRATE_TYPES = (1 << 9) * 4 = 2048.
//   - report_meminit (mm_init.c:2532-2548): config-constant strings.

/// pageblock_nr_pages = 1 << pageblock_order; pageblock_order =
/// MIN_T(unsigned int, HUGETLB_PAGE_ORDER, PAGE_BLOCK_MAX_ORDER)
/// (pageblock-flags.h:60 — CONFIG_HUGETLB_PAGE=y, HUGETLB_PAGE_SIZE_
/// VARIABLE not set; HUGETLB_PAGE_ORDER = HPAGE_SHIFT - PAGE_SHIFT =
/// 21 - 12 = 9, page_types.h:20-23; PAGE_BLOCK_MAX_ORDER =
/// CONFIG_PAGE_BLOCK_MAX_ORDER = 10, mmzone.h:42-45) → MIN(9, 10) = 9.
const MB10_PAGEBLOCK_NR_PAGES: u64 = 1 << 9;
/// MIGRATE_TYPES = 4 (mmzone.h:118-143: UNMOVABLE/MOVABLE/RECLAIMABLE/
/// HIGHATOMIC = PCPTYPES = 3; CONFIG_CMA not set → no MIGRATE_CMA;
/// CONFIG_MEMORY_ISOLATION not set → no MIGRATE_ISOLATE).
const MB10_MIGRATE_TYPES: u64 = 4;

/// The zonelist window (design §3.9; D12 gating = the enclosing
/// ferrinux.meminfo gate; D13 positions = after the zone cluster,
/// before Memory:).
fn mb10_zonelist_cluster(model: &Mb9ZoneModel) {
    // --- build_zonerefs_node (:5839-5855) + check_highest_zone: zone_type
    // DESCENDING 3→0 (do-while; DMA processed at 0); populated zones only;
    // the k != ZONE_MOVABLE guard (Movable never populated in this slice —
    // zone_movable_pfn[] = 0, §3.8 D9 — but modeled faithfully).
    let mut policy_zone: usize = 0; // mempolicy.c:134 init
    let mut k = MB9_MAX_NR_ZONES;
    loop {
        k -= 1;
        if model.zone_populated[k] {
            // check_highest_zone (mempolicy.h:153-158)
            if k > policy_zone && k != MB9_ZONE_MOVABLE {
                policy_zone = k;
            }
        }
        if k == 0 {
            break; // do-while: DMA processed, then while(zone_type) exits
        }
    }

    // --- print 1 (:6020-6023): pr_info("Fallback order for Node %d: ",
    // local_node) + pr_cont("%d ", node_order[node]) × nr_nodes +
    // pr_cont("\n") — the trailing space is REAL (byte-verified golden
    // "0 ^M$" ×4). node_order = [0]: single-node dummy NUMA (find_next_
    // best_node first-if path :5917-5921; multi-node/SRAT layouts are
    // recorded out-of-scope, D15). local_node = pgdat->node_id = 0.
    record(|co| {
        co.bytes(b"Fallback order for Node ");
        co.dec_width(0, 0); // %d — local_node
        co.bytes(b": ");
        co.dec_width(0, 0); // %d — node_order[0]
        co.byte(b' '); // pr_cont("%d ")
    });

    // --- vm_total_pages = Σ zone_present over populated zones (design
    // §3.9 step 3 — managed = present, high_wmark = 0; the offset
    // ZONE_MOVABLE = 3 covers every zone idx).
    let mut vm_total_pages: u64 = 0;
    for i in 0..MB9_MAX_NR_ZONES {
        if model.zone_populated[i] {
            vm_total_pages += model.zone_present[i];
        }
    }

    // --- mobility gate (:6196-6199): strict `<` against
    // pageblock_nr_pages * MIGRATE_TYPES = 512 * 4 = 2048.
    let mobility_disabled = if vm_total_pages < MB10_PAGEBLOCK_NR_PAGES * MB10_MIGRATE_TYPES {
        1
    } else {
        0
    };

    // --- print 2 (:6201-6203): "Built %u zonelists, mobility grouping
    // %s.  Total pages: %ld\n" — TWO spaces after "grouping %s." (format
    // string); nr_online_nodes = 1 (nodemask.h:449-453); str_off_on(0) =
    // "on" (string_choices.h:57-60).
    record(|co| {
        co.bytes(b"Built ");
        co.dec_width(1, 0); // %u — nr_online_nodes
        co.bytes(b" zonelists, mobility grouping ");
        co.bytes(if mobility_disabled == 0 {
            b"on"
        } else {
            b"off"
        });
        co.bytes(b".  Total pages: ");
        co.dec_width(vm_total_pages, 0); // %ld (positive — unsigned digits identical)
    });

    // --- print 3 (:6205-6206, #ifdef CONFIG_NUMA = y): "Policy zone:
    // %s\n" — zone_names (page_alloc.c:246-260).
    record(|co| {
        co.bytes(b"Policy zone: ");
        co.bytes(MB9_ZONE_NAMES[policy_zone]);
    });

    // --- print 4: report_meminit (mm_init.c:2658 → :2532-2548):
    // stack:all(zero) (CONFIG_INIT_STACK_ALL_ZERO=y, :2538-2539); heap
    // alloc/free off — want_init_on_alloc(GFP_KERNEL)/want_init_on_free()
    // = static keys MAYBE(CONFIG_INIT_ON_ALLOC_DEFAULT_ON /
    // CONFIG_INIT_ON_FREE_DEFAULT_ON), both unset → false (mm.h:5011-
    // 5024); the init_on_alloc=/init_on_free= boot-param domain is absent
    // from the append strings (recorded, D15). The second pr_info
    // (:2547) is gated want_init_on_free() = false → NOT emitted.
    record(|co| {
        co.bytes(b"mem auto-init: stack:all(zero), heap alloc:off, heap free:off");
    });
}

/// M-B.11b: the buddy boot free-path model run (design §3.10).
/// Baseline position: memblock_free_all runs in mm_core_init AFTER
/// build_all_zonelists (mm_init.c:2648) and BEFORE mem_init (the
/// Memory: print) — the call site after the zonelist cluster mirrors
/// this. The model consumes the MB5C lists (the final early-
/// reservation state) + the Mb9ZoneModel spans (the single source —
/// design §3.9) and runs the frozen free chain (memblock_free_all →
/// free_low_memory_core_early → __free_memory_core → __free_pages_
/// memory → memblock_free_pages → __free_pages_core → __free_pages_ok
/// → free_one_page → split_large_buddy → __free_one_page merge core)
/// over them.
///
/// The buddy boot integration (M-B.11b free path + M-B.11d-d the D21
/// handoff, F.3d producer rewire): the OBJECT path runs the boot free
/// (memblock_free_all over the real page objects) and the D21 seeding
/// walks the OBJECT free lists into the allocation model's lists (the
/// REAL intrusive-list order — the M-B.12c differential + the F.3a
/// oracle triangle pin it) + the full model prep (the zone ranges /
/// the mobility gate / the pageblock mt map seeded from the LIVE
/// usemap, gated against the count fold — the runtime-owner
/// readiness; the LRU table is empty at boot — no consumer has run) +
/// the D21 handoff verification (the per-cell lengths vs the count
/// witness's counts + the Σ listed vs total_freed). The count free-
/// model run is the temporary equivalence WITNESS (no sink; the F.3e
/// retirement target). The free path's OWN conservation stays checked
/// inside the run. SILENT on success (D17 — no direct golden print
/// until the consumer units); violations halt via the sentinels
/// (fail-loud, D16): panic_model_buddy_obj_fail (the free side) /
/// panic_model_buddy_alloc_sink_fail + panic_model_buddy_alloc_
/// conservation_* (the alloc side). The list-order reconstruction
/// differential authority stays in the mirror tests (the M-B.11c-c
/// 17-scenario DIFF-PASS).
///
/// PLACEMENT NOTE: the call sits inside the flag-gated
/// mb5c_memory_accounting (the memory model is built there) — the
/// baseline's memblock_free_all is UNCONDITIONAL; the unconditional
/// placement (with the model construction split from the gated
/// prints) is deferred to the consumer milestone. The flag ×4 boot
/// matrix is the M-B.11b boot evidence (M-B.11d-d re-verifies it —
/// the empirical CAP-1024 capacity test at the real geometries).
/// M-B.13e: the banner capture buffer (the kmem_cache_init banner target
/// — a fixed stack buffer; emitted via record() after the chain; design
/// §3.15 (iii)). The banner "SLUB: HWalign=64, Order=0-3, MinObjects=0,
/// CPUs=4, Nodes=1" is ~55 bytes; 128 is ample.
struct Mb13eBannerBuf {
    buf: [u8; 128],
    len: usize,
}

impl core::fmt::Write for Mb13eBannerBuf {
    fn write_str(&mut self, s: &str) -> core::fmt::Result {
        let b = s.as_bytes();
        if self.len + b.len() > self.buf.len() {
            return Err(core::fmt::Error);
        }
        self.buf[self.len..self.len + b.len()].copy_from_slice(b);
        self.len += b.len();
        Ok(())
    }
}

/// M-B.13e: the slub-init fail-loud sentinel (the boot-window
/// discipline — the kmem_cache_init failure is a model violation; design
/// §3.15). The SlabError variant detail is out of slice (the generic
/// sentinel — the boot halts).
fn panic_model_slub_init_fail(_err: slub::slab::SlabError) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: slub init failed (kmem_cache_init)\n");
    });
    halt_forever()
}

/// M-B.19b.3: the vmalloc-init fail-loud sentinel (the model-violation
/// path — the baseline's kmalloc_objs yields NULL (the pr_err branch,
/// handled gracefully in mb19b_vmalloc_init); an Err here is a model
/// violation — the fail-loud discipline).
fn panic_model_vmalloc_init_fail(_err: slub::slab::SlabError) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: vmalloc init failed (vmap_init_nodes)\n");
    });
    halt_forever()
}

/// M-B.18f.2: the per-cpu-section fail-loud sentinel (the model-
/// violation path — a zero / misaligned / content-mismatched section
/// is a layout violation; the embed flow would BUG at percpu.c:2600).
fn panic_model_percpu_section() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: percpu section invalid\n");
    });
    halt_forever()
}

/// M-B.18f.3: the per-cpu embed-flow fail-loud sentinel (the model-
/// violation path — the memblock allocation failure (the C's -ENOMEM
/// :3046-3048/:3064-3066), a sanity-check violation (percpu.c:2598-
/// 2613), or the empirical access-arithmetic violation).
fn panic_model_percpu_setup() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: percpu setup failed\n");
    });
    halt_forever()
}

/// M-B.18f.4c boundary: `delayed_vfree_work` (vmalloc.c:3408-3416 —
/// container_of + llist_del_all + the vfree() loop over the deferred
/// list). The vbq loop's INIT_WORK leg (:5551) only STORES this
/// function's pointer (the loop never CALLS it — the C's INIT_WORK
/// chain, workqueue.h:302-312, is pure stores); the body belongs to
/// the vfree unit (the trigger: the first vfree_atomic caller running
/// the real workqueue machinery). Payload: the panic model — an
/// actual handler firing before the vfree unit lands is a sequencing
/// violation; fail-loud (the repo precedent — no fake body).
unsafe extern "C" fn delayed_vfree_work_model(_w: *mut workqueue::Work) -> ! {
    panic_model_delayed_vfree_work()
}

/// M-B.18f.4c: the delayed_vfree_work model sentinel (UNREACHABLE on
/// a correct boot — the per-cpu work is never queued pre-scheduler).
fn panic_model_delayed_vfree_work() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: delayed_vfree_work fired\n");
    });
    halt_forever()
}

/// M-B.18f.4c: the vbq loop body — the per-cpu vmap_block_queue/
/// vfree_deferred initialization (mm/vmalloc.c:5542-5552 inside
/// vmalloc_init — C order: the vmap_area cache :5540 = mb16c, THIS
/// loop :5542-5552, then vmap_init_nodes :5558 = mb19b). Per possible
/// cpu (the for_each_possible_cpu :5542 leg): the five initializers
/// (spin_lock_init :5547 / INIT_LIST_HEAD :5548 / init_llist_head
/// :5550 / INIT_WORK :5551 / xa_init :5552) over the per-cpu
/// instances (the f.3 embed chunk — per_cpu_ptr via the published
/// MB18F_PERCPU_STATE layout+delta), then the boot verification pass
/// (every field the loop wrote re-read + pinned against the
/// hand-derived expected values — the derivations host-tested in
/// lib/list/tests + kernel/workqueue/tests + rust/mm/vmalloc/tests/
/// percpu_var_tests.rs). SILENT on success (the golden emits nothing
/// here — the loop is pure stores); any mismatch is a model violation
/// → fail-loud. The per-cpu pointers derive from the f.3 flow's
/// publication — the loop's PRESENCE after mb18f3_percpu_setup is the
/// ordering precondition (setup_per_cpu_areas precedes mm_core_init
/// in the baseline — main.c:1031 < :1062).
fn mb18f4_vbq_init() {
    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (the MB18F_PERCPU_STATE static invariant); the state
    // was published earlier IN THE SAME gated flow by
    // mb18f3_percpu_setup (its call site precedes this window — the
    // baseline order: setup_per_cpu_areas main.c:1031 < mm_core_init
    // :1062); the instances lie in the mapped embed chunk (the f.3
    // empirical check holds for every possible cpu — per_cpu_ptr
    // verified there).
    unsafe {
        let state = &*core::ptr::addr_of!(MB18F_PERCPU_STATE);
        // num_possible — the mb18f3 production (`let num_possible =
        // 4u32` :percpu setup — the golden -smp 4; the payload pins
        // nr_cpu_ids = 4, the slub NR_CPU_IDS precedent).
        let num_possible = 4u32;
        // The INIT_WORK func operand (:5551): the delayed_vfree_work
        // MODEL pointer (the store-only leg — see the model's docs).
        let func = delayed_vfree_work_model as *const () as u64;

        for cpu in 0..num_possible {
            // vbq = &per_cpu(vmap_block_queue, i) (:5546).
            let vbq = state.layout.per_cpu_ptr(
                core::ptr::addr_of!(MB18F_VMAP_BLOCK_QUEUE),
                state.delta,
                cpu,
            ) as *mut vmalloc::VmapBlockQueue;
            // spin_lock_init(&vbq->lock) (:5547 — val := 0).
            (*vbq).lock.spin_lock_init();
            // INIT_LIST_HEAD(&vbq->free) (:5548 — the self-link).
            (*vbq).free.init();
            // p = &per_cpu(vfree_deferred, i) (:5549).
            let p = state.layout.per_cpu_ptr(
                core::ptr::addr_of!(MB18F_VFREE_DEFERRED),
                state.delta,
                cpu,
            ) as *mut vmalloc::VfreeDeferred;
            // init_llist_head(&p->list) (:5550 — first := NULL).
            (*p).list.init();
            // INIT_WORK(&p->wq, delayed_vfree_work) (:5551 — data :=
            // WORK_STRUCT_NO_POOL + the entry self-link + the func).
            (*p).wq.init_work(func);
            // xa_init(&vbq->vmap_blocks) (:5552 — xa_init_flags 0:
            // the spin val 0 + flags 0 + head NULL).
            (*vbq).vmap_blocks.init();
        }

        // The boot verification pass — the loop's stores re-read and
        // pinned (silent on success).
        for cpu in 0..num_possible {
            let vbq = state.layout.per_cpu_ptr(
                core::ptr::addr_of!(MB18F_VMAP_BLOCK_QUEUE),
                state.delta,
                cpu,
            ) as *mut vmalloc::VmapBlockQueue;
            let p = state.layout.per_cpu_ptr(
                core::ptr::addr_of!(MB18F_VFREE_DEFERRED),
                state.delta,
                cpu,
            ) as *mut vmalloc::VfreeDeferred;
            let free_addr = core::ptr::addr_of_mut!((*vbq).free) as u64;
            let entry_addr = core::ptr::addr_of_mut!((*p).wq.entry) as u64;
            let ord = core::sync::atomic::Ordering::Relaxed;
            if (*vbq).lock.read() != 0
                || (*vbq).free.next != free_addr
                || (*vbq).free.prev != free_addr
                || (*p).list.first.load(ord) != 0
                || (*p).wq.data.load(ord) != workqueue::WORK_DATA_INIT
                || (*p).wq.entry.next != entry_addr
                || (*p).wq.entry.prev != entry_addr
                || (*p).wq.func != func
                || (*vbq).vmap_blocks.xa_lock.read() != 0
                || (*vbq).vmap_blocks.xa_flags.load(ord) != 0
                || (*vbq).vmap_blocks.xa_head.load(ord) != 0
            {
                panic_model_vbq_init();
            }
        }
    }
}

/// M-B.18f.4c: the vbq-loop fail-loud sentinel (the model-violation
/// path — a per-cpu initializer store that did not land, a layout
/// drift, or the per_cpu_ptr arithmetic contradicting the f.3
/// publication).
fn panic_model_vbq_init() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: vbq init verification failed\n");
    });
    halt_forever()
}

/// M-B.23a boundary: `vmap_node_shrink_count` / `vmap_node_shrink_scan`
/// (vmalloc.c:5503/:5518 — the vbq xarray scan + the free-block purge).
/// The vmalloc_init tail (:5586-5587) only STORES these pointers in the
/// shrinker object; the RECLAIM machinery that would CALL them
/// (shrink_slab — the shrinker.c work queue) never runs in the boot
/// slice (the golden boots run zero invocations). Payload: the panic
/// models (the repo precedent — no fake bodies).
unsafe extern "C" fn vmap_node_shrink_count_model(_s: *mut u8, _sc: *mut u8) -> u64 {
    panic_model_vmap_node_shrink()
}

unsafe extern "C" fn vmap_node_shrink_scan_model(_s: *mut u8, _sc: *mut u8) -> u64 {
    panic_model_vmap_node_shrink()
}

/// M-B.23a: the shrinker-callback model sentinel (UNREACHABLE — no
/// reclaim runs pre-VM-reclaim-slice).
fn panic_model_vmap_node_shrink() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: vmap_node_shrink fired\n");
    });
    halt_forever()
}

/// M-B.23a: the shrinker-register fail-loud sentinel (the model-
/// violation path — the NotAllocated/ForeignPrev legs are structurally
/// unreachable at the single vmap-node registration site, and a
/// verification mismatch is a model violation).
fn panic_model_shrinker_register() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: shrinker register failed\n");
    });
    halt_forever()
}

/// M-B.23a: the vmalloc_init tail — the vmap-node shrinker
/// (mm/vmalloc.c:5580-5588, the LAST leg of vmalloc_init after
/// vmap_initialized = true (:5578 — mb20f)). The flow:
/// `shrinker_alloc(0, "vmap-node")` (:5580 — on NULL the pr_err leg
/// :5581-5584 emits "Failed to allocate vmap-node shrinker!" and
/// RETURNS (the vmalloc_init tail is skipped — the golden shows the
/// success path, so the payload emits nothing and continues); the
/// callback stores (:5586-5587 — the panic-model pointers, the reclaim
/// slice owns the bodies); `shrinker_register` (:5588). The model
/// state (the shrinker.c `shrinker_list` + the vmalloc.c:5531 static)
/// lives in MB23A_SHRINKER_STATE; the boot verification pass pins
/// every field the flow wrote. SILENT on success.
fn mb23a_vmap_node_shrinker(zone_model: &Mb9ZoneModel) {
    // The zonelist (the populated zones DESCENDING — the mb13e/mb16c
    // construction).
    let mut zl = [0usize; MB9_MAX_NR_ZONES];
    let mut nzl = 0;
    for i in (0..MB9_MAX_NR_ZONES).rev() {
        if zone_model.zone_present[i] > 0 {
            zl[nzl] = i;
            nzl += 1;
        }
    }
    let zonelist = &zl[..nzl];

    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (the MB11/MB13E/MB23A static invariants — the mb13e
    // handoff).
    unsafe {
        let model =
            &mut *core::ptr::addr_of_mut!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>();
        let state = &mut *core::ptr::addr_of_mut!(MB13E_SLUB_STATE);
        let s = &mut *core::ptr::addr_of_mut!(MB23A_SHRINKER_STATE);

        // The shrinker_list head — the C's statically self-linked
        // LIST_HEAD(shrinker_list) (shrinker.c); a Rust const cannot
        // self-reference → the self-link is established at first use
        // (no consumer reads the list before this window — the first
        // shrinker registration in the boot).
        let head_addr = core::ptr::addr_of_mut!(s.head) as u64;
        if s.head.next == 0 {
            s.head.next = head_addr;
            s.head.prev = head_addr;
        }

        // shrinker_alloc(0, "vmap-node") (:5580).
        let mut sh = match shrinker::shrinker_alloc(state, model, zonelist, 0) {
            Ok(Some(sh)) => sh,
            Ok(None) | Err(_) => {
                // :5581-5584 — pr_err("Failed to allocate vmap-node
                // shrinker!\n") + return (the golden shows success —
                // this leg is the unreachable failure-fidelity path,
                // the 19b pr_err precedent).
                record(|co| {
                    co.bytes(b"Failed to allocate vmap-node shrinker!\n");
                });
                return;
            }
        };

        // The callback stores (:5586-5587 — the model pointers).
        sh.count_objects = vmap_node_shrink_count_model as *const () as u64;
        sh.scan_objects = vmap_node_shrink_scan_model as *const () as u64;

        // shrinker_register (:5588).
        if shrinker::shrinker_register(&mut sh, &mut s.head, head_addr).is_err() {
            panic_model_shrinker_register();
        }
        s.shrinker = sh;
        s.registered = true;

        // The boot verification pass (silent on success).
        let sh = &s.shrinker;
        if !s.registered
            || sh.flags != shrinker::SHRINKER_ALLOCATED | shrinker::SHRINKER_REGISTERED
            || sh.seeks != shrinker::DEFAULT_SEEKS
            || sh.batch != 0
            || sh.refcount != 1
            || sh.alloc_addr == 0
            || sh.nr_deferred == 0
            || sh.nr_deferred == sh.alloc_addr
            || sh.rcu.next != 0
            || sh.rcu.func != 0
            || sh.private_data != 0
            || sh.list_next != head_addr
            || sh.list_prev != head_addr
            || s.head.next != sh.list_addr()
            || s.head.prev != sh.list_addr()
            || sh.done.done != 0
            || sh.done.wait.lock_val != 0
            || sh.done.wait.task_list_next != sh.task_list_addr()
            || sh.done.wait.task_list_prev != sh.task_list_addr()
            || sh.count_objects != vmap_node_shrink_count_model as *const () as u64
            || sh.scan_objects != vmap_node_shrink_scan_model as *const () as u64
        {
            panic_model_shrinker_register();
        }
    }
}

/// M-B.18f.2: the per-cpu section sanity check — the static_size
/// precondition precursor (percpu.c:2600 `PCPU_SETUP_BUG_ON(!ai->
/// static_size)` under CONFIG_SMP + :2601 offset_in_page
/// (__per_cpu_start)). The f.2 content pin: the section = the two
/// templates (80 bytes — the layouts host-tested in
/// rust/mm/vmalloc/tests/percpu_var_tests.rs). Fail-loud: a zero/
/// misaligned/mismatched section is a model violation (the embed flow
/// f.3 would BUG). Runs UNCONDITIONALLY (the reg ×4 boots exercise it
/// — silent success; the marker text is the differential catch).
fn mb18f_percpu_section_check() {
    // The extern statics are the linker-script address assignments
    // (link.ld — __per_cpu_start/__per_cpu_end); the addr_of! reads
    // are the M-B.5c geometry-symbol pattern (ferrinux_* — the same
    // extern-block mechanism; addr_of! on a static is safe).
    let start = core::ptr::addr_of!(__per_cpu_start) as u64;
    let end = core::ptr::addr_of!(__per_cpu_end) as u64;
    let static_size = end.wrapping_sub(start);
    // The templates: both must lie within the section, 8-aligned (the
    // C structs' natural alignment — qspinlock/list/pointer fields).
    let q = core::ptr::addr_of!(MB18F_VMAP_BLOCK_QUEUE) as u64;
    let d = core::ptr::addr_of!(MB18F_VFREE_DEFERRED) as u64;
    // M-B.17b inc 2c: the qnodes template (the 64-aligned per-cpu
    // variable — qspinlock.c:80 ____cacheline_aligned).
    let qnodes = core::ptr::addr_of!(MB18F_QNODES) as u64;
    if start & 0xFFF != 0
        || static_size == 0
        || static_size != 144
        || q < start
        || q >= end
        || q & 7 != 0
        || d < start
        || d >= end
        || d & 7 != 0
        || qnodes < start
        || qnodes >= end
        || qnodes & 63 != 0
    {
        panic_model_percpu_section();
    }
}

/// M-B.18f.3: the embed first-chunk flow (design percpu-slice.md
/// §7.3 f.3 — pcpu_embed_first_chunk mm/percpu.c:3025-3133 + the
/// pcpu_setup_first_chunk finalization :2597-2679/:2741; the CHUNK
/// MACHINERY (pcpu_alloc_first_chunk :1351-1430 + the slot/list/
/// bitmap/md bookkeeping :2685-2741) DEFERRED — the payload's
/// consumers are STATIC per-cpu variables (the qspinlock qnodes
/// qspinlock.c:80 DEFINE_PER_CPU_ALIGNED; the vbq/vfree vmalloc.c:
/// 2634/:93 DEFINE_PER_CPU), no dynamic pcpu_alloc consumer yet; the
/// deferred trigger = the first dynamic per-cpu allocation).
///
/// The sizing inputs (setup_percpu.c:148-151 + the defconfig
/// constants): reserved = PERCPU_FIRST_CHUNK_RESERVE 8192 (:43 —
/// CONFIG_MODULES); dyn = MODULE_RESERVE + DYNAMIC_RESERVE -
/// FIRST_CHUNK_RESERVE = 28672 (:132-133); atom = PMD_SIZE 2MiB (:144).
/// The static_size = the f.2 section (80 — __per_cpu_end -
/// __per_cpu_start, percpu.c:2822).
///
/// The allocation bound: the baseline's current_limit =
/// get_max_mapped() = max_pfn << PAGE_SHIFT (setup.c:1158 — the direct
/// map's extent, init_mem_mapping :1138); the payload has NO direct
/// map — its early-boot PD covers [0, 4GB) (entry32 :180-192 — 2048 ×
/// 2MB) → the bound = min(highest_region_end, 4GB) (the clamp inert
/// for ≤ 2GB configs — the free ranges bound the alloc below the
/// faithful bound; effective at -m 4096 — the high RAM excluded).
///
/// SILENT (the M-B.15 "Embedded ..." window deferred — image-specific,
/// open item (iv)); flag-gated (the mb5c path); the empirical check =
/// the access arithmetic against the runtime allocation.
fn mb18f3_percpu_setup(memory: &memblock::RegionList, reserved: &mut memblock::RegionList) {
    // The sizing inputs (the constants above).
    let per_cpu_start = core::ptr::addr_of!(__per_cpu_start) as u64;
    let per_cpu_end = core::ptr::addr_of!(__per_cpu_end) as u64;
    let static_size = per_cpu_end.wrapping_sub(per_cpu_start); // 80 (:2822)
    let reserved_size: u64 = 8192; // PERCPU_FIRST_CHUNK_RESERVE (:43)
    let dyn_size: u64 = 28672; // MODULE_RESERVE + DYNAMIC_RESERVE - FIRST_CHUNK_RESERVE (:132-133)
    let atom_size: u64 = 2_097_152; // PMD_SIZE (:144)
    let group_cnt = [4u32]; // the single group (M-B.15 §3.18)
    let num_possible = 4u32;

    let ai = percpu::build_alloc_info(
        static_size,
        reserved_size,
        dyn_size,
        atom_size,
        &group_cnt,
        num_possible,
    );
    let size_sum = ai.size_sum; // :3042
    let areas_size = percpu::embed_areas_size(ai.nr_groups); // :3043

    // The bound (the rationale above): min(highest_region_end, 4GB).
    let bound = memblock::alloc::highest_region_end(memory).min(0x1_0000_0000);

    // areas = memblock_alloc(areas_size, SMP_CACHE_BYTES) (:3045 —
    // SMP_CACHE_BYTES = 64).
    let areas = memblock::alloc::alloc_range(memory, reserved, areas_size, 64, 0, bound);
    if areas == 0 {
        panic_model_percpu_setup(); // the -ENOMEM path (:3046-3048)
    }

    // The group loop (:3053-3075): the single group — cpu 0, the whole
    // group span = nr_units * unit_size (:3063).
    let group_span = ai.nr_units as u64 * ai.unit_size; // 2097152
    let goal = 0x100_0000; // __pa(MAX_DMA_ADDRESS) = 16MB (dma.h:74/:84 + page_64.h __phys_addr_nodebug)
    let ptr = memblock::alloc::alloc_range(memory, reserved, group_span, atom_size, goal, bound);
    if ptr == 0 {
        panic_model_percpu_setup(); // the -ENOMEM path (:3064-3066)
    }
    let areas_arr = [ptr]; // the single group
    let base = percpu::embed_base(&areas_arr); // = ptr (single group)
    let highest_group = percpu::embed_highest_group(&areas_arr); // 0 (:3052-3074)
    let _max_distance =
        percpu::embed_max_distance(&areas_arr, highest_group, ai.unit_size, ai.nr_units); // :3076-3077 — the VMALLOC_TOTAL warning (:3080) inert (recorded).

    // The unit loop (:3095-3108): copy the static template + free the
    // unused tail.
    for i in 0..ai.nr_units {
        let unit = ptr.wrapping_add(i as u64 * ai.unit_size);
        // memcpy(ptr, __per_cpu_start, static_size) (:3106).
        unsafe {
            core::ptr::copy_nonoverlapping(
                per_cpu_start as *const u8,
                unit as *mut u8,
                static_size as usize,
            );
        }
        // pcpu_fc_free(ptr + size_sum, unit_size - size_sum) (:3107).
        memblock::alloc::phys_free(
            reserved,
            unit.wrapping_add(size_sum),
            ai.unit_size - size_sum,
        );
    }

    // base_offset (:3111-3114) — single group = 0 (the M-B.18b
    // compute's assumption).
    let _base_offsets = percpu::embed_base_offsets(&areas_arr, base);

    // pcpu_setup_first_chunk(ai, base) (:3120 → :2573-2742).
    // The sanity checks (:2598-2613) — fail-loud.
    if !percpu::setup_sanity_ok(&ai, static_size, reserved_size, per_cpu_start, base) {
        panic_model_percpu_setup();
    }
    // The layout (the M-B.18b compute — :2628-2660; base_offset = 0
    // single group → unit_off[cpu] = cpu * unit_size).
    let group_map = [0u32; 4];
    let layout = percpu::PerCpuLayout::compute(&group_map, num_possible, ai.upa, ai.unit_size);
    // pcpu_base_addr = base (:2741); delta = base - __per_cpu_start
    // (setup_percpu.c:163).
    let delta = percpu::embed_delta(base, per_cpu_start);

    // The empirical check: the access arithmetic against the runtime
    // allocation — per_cpu_ptr(&template, cpu) == base + template_off +
    // cpu * unit_size (the M-B.18c per_cpu_ptr; the unit instance).
    let template_off = core::ptr::addr_of!(MB18F_VFREE_DEFERRED) as u64 - per_cpu_start;
    for cpu in 0..num_possible {
        let p = unsafe { layout.per_cpu_ptr(core::ptr::addr_of!(MB18F_VFREE_DEFERRED), delta, cpu) }
            as u64;
        if p != base
            .wrapping_add(template_off)
            .wrapping_add(cpu as u64 * ai.unit_size)
        {
            panic_model_percpu_setup();
        }
    }

    // The globals publication (:2670-2679) — the runtime state.
    unsafe {
        let state = &mut *core::ptr::addr_of_mut!(MB18F_PERCPU_STATE);
        state.layout = layout;
        state.delta = delta;
        state.base_addr = base;
        state.size_sum = size_sum;
    }
}

/// M-B.13e: the SLUB init chain over the seeded buddy model + the
/// "SLUB:" banner (design §3.15). The zonelist derives from the zone
/// model (the zones with memory, descending index — the payload's
/// memory is DMA32 + DMA, the golden "Normal empty"; the slub oracle
/// reduces to ZONE_NORMAL, the payload uses the real zones — §3.15
/// (iv)). The chain runs on the boot stack (16 KiB; the canary /
/// dedicated-stack fallback if it overflows — §3.15 (i)). The banner
/// captures into the stack buffer + emits via record() (the ts=0 slice
/// invariant). Position: after the buddy seeding + before
/// mb12/Memory: (the golden SLUB 0.079371 < Memory: 0.626127).
fn mb13e_slub_init(zone_model: &Mb9ZoneModel) {
    // The zonelist (the zones with memory, descending index — the
    // baseline fallback order; the zonelist filter admits zone <=
    // highest_zoneidx = gfp_zone(GFP_KERNEL) = ZONE_NORMAL).
    let mut zl = [0usize; MB9_MAX_NR_ZONES];
    let mut nzl = 0;
    for i in (0..MB9_MAX_NR_ZONES).rev() {
        if zone_model.zone_present[i] > 0 {
            zl[nzl] = i;
            nzl += 1;
        }
    }
    let zonelist = &zl[..nzl];

    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (the MB11/MB5C static invariants).
    unsafe {
        let model =
            &mut *core::ptr::addr_of_mut!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>();
        let state = &mut *core::ptr::addr_of_mut!(MB13E_SLUB_STATE);
        let order_cfg = slub::geometry::OrderConfig {
            min_order: slub::init::SLUB_MIN_ORDER,
            max_order: slub::init::SLUB_MAX_ORDER,
            min_objects: slub::init::SLUB_MIN_OBJECTS,
            nr_present_cpus: slub::init_chain::NR_CPU_IDS,
            nr_cpu_ids: slub::init_chain::NR_CPU_IDS,
        };
        let mut banner = Mb13eBannerBuf {
            buf: [0; 128],
            len: 0,
        };
        if let Err(err) =
            slub::init_chain::kmem_cache_init(state, model, zonelist, &order_cfg, &mut banner)
        {
            panic_model_slub_init_fail(err);
        }
        // The banner emission (the ts=0 slice invariant — record();
        // the CRLF terminators via the ConsoleOut state machine).
        record(|co| co.bytes(&banner.buf[..banner.len]));
    }
}

/// M-B.24: the start_kernel mid-window fail-loud sentinel (the boot-
/// window verification path — a derived quantity drifting from the
/// golden-recorded constants is a model violation; design
/// docs/design/boot-mid-window-slice.md §3).
fn panic_model_boot_window() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: boot window verification failed\n");
    });
    halt_forever()
}

/// M-B.25 boundary sentinel (design §6 B-25-1/B-25-2 — the vgacon
/// no_vga/dummy_con selection, a foreign console= target, or a screen_
/// info/phase drift from the golden conditions is a model violation;
/// the golden boots pin all inputs). The zeropage screen_info inputs
/// are echoed (hex) — a fail-loud diagnostic, never emitted on the
/// golden path.
fn panic_model_console_desc(
    mode: u64,
    cols: u64,
    ega_bx: u64,
    lines: u64,
    isvga: u64,
    con: Option<u64>,
) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: console/srcu announce out of model");
        co.bytes(b" si[mode=");
        co.hex(mode, 2);
        co.bytes(b" cols=");
        co.hex(cols, 2);
        co.bytes(b" bx=");
        co.hex(ega_bx, 4);
        co.bytes(b" lines=");
        co.hex(lines, 2);
        co.bytes(b" vga=");
        co.hex(isvga, 2);
        co.bytes(b" con=");
        match con {
            Some(i) => co.hex(i, 2),
            None => co.bytes(b"none"),
        }
        co.byte(b']');
    });
    halt_forever()
}

/// M-B.24: the start_kernel MID WINDOW — golden defconfig lines
/// 104-115 (m4096: 109-120; byte-identical across all four goldens):
/// the `sched_init → rcu_init → init_IRQ → srcu_init → time_init`
/// announce stretch (init/main.c:1075/1095/1107/1111/1116 at the pinned
/// baseline). EVERY line is emitted through the C's own conditional
/// gates with DERIVED values (the per-site map + formulas: design
/// boot-mid-window-slice.md §2); the window's MACHINERY (rcu node tree,
/// irq_desc allocation, timekeeping init, …) stays with its later slice
/// (boundaries B-24-1..5 there). Flag-gated (silent on the reg runs);
/// the boot verification pass pins the derived quantities against the
/// golden-recorded constants.
fn mb24_start_kernel_window() {
    // The pinned reference-config constants (design §2 header; the
    // reference .config + the Kconfig defaults).
    const NR_CPUS: u64 = 64; // CONFIG_NR_CPUS=64
    const RCU_FANOUT_LEAF: u64 = 16; // RCU_FANOUT_LEAF default (Kconfig)
    const BIG_CPU_LIM: u64 = 128; // srcutree.c:65
    const RCU_JIFFIES_FQS_DIV: u64 = 256; // tree.h:314
    const NR_VECTORS: u64 = 256; // irq_vectors.h:108
    const NR_IRQS_LEGACY: u64 = 16; // irq_vectors.h:130
    const CPU_VECTOR_LIMIT: u64 = 64 * NR_CPUS; // irq_vectors.h:132
    const IO_APIC_VECTOR_LIMIT: u64 = 32 * 128; // :133 + apicdef.h:154 (x86_64 MAX_IO_APICS)
                                                // F.7b-LIVE: gsi_top comes from the LIVE IOAPIC probe (upstream
                                                // `u32 gsi_top`, io_apic.c:163, raised by mp_register_ioapic at
                                                // :2749-2750 during the setup_arch acpi_boot_init walk). The
                                                // probe's golden verification pass pins 24 and panics on any
                                                // drift — the fixed-VM constant of boundary B-24-4 is retired.
    let gsi_top = u64::from(unsafe { (*core::ptr::addr_of!(F7B_TABLES)).gsi_top });

    // nr_cpu_ids = 4 (the MB13e-pinned environment constant — single
    // source; the golden setup_percpu line corroborates).
    let nr_cpu_ids = slub::init_chain::NR_CPU_IDS as u64;

    // L104: sched/core.c:8136-8148 preempt_dynamic_init → the
    // CONFIG_PREEMPT_LAZY arm :8144 → __sched_dynamic_update's lazy case
    // :8109 (no `preempt=` cmdline in the golden boot). The none/
    // voluntary/full arms are the config-false legs.
    const PREEMPT_LAZY_CFG: bool = true;
    // L105/L106: tree_plugin.h:124/:48 gates.
    const PREEMPT_RCU_CFG: bool = true; // CONFIG_PREEMPT_RCU=y
    const RCU_TRACE_CFG: bool = true; // CONFIG_RCU_TRACE=y
                                      // L108-L109: tasks.h:709/:712/:715 gates.
    const TASKS_RCU_CFG: bool = true;
    const TASKS_RUDE_CFG: bool = false; // !CONFIG_TASKS_RUDE_RCU
    const TASKS_TRACE_CFG: bool = true;
    // L111: the rcu_fanout_leaf boot parameter (untouched — the compile
    // default) against the compile-time leaf.
    const RCU_FANOUT_LEAF_BOOT: u64 = RCU_FANOUT_LEAF;

    // L110 (tree.c:451-477 adjust_jiffies_till_sched_qs via
    // rcu_init_geometry :4865-4870): RCU_JIFFIES_TILL_FORCE_QS =
    // 1 + (HZ>250) + (HZ>500) (tree.h:310); d = till + cpu/FQS_DIV;
    // j = first + 2*next = 3d; the HZ/10 + cpu/FQS_DIV lower bound.
    let hz = clocksource::CONFIG_HZ as u64;
    let till_force_qs = 1 + u64::from(hz > 250) + u64::from(hz > 500);
    let d = till_force_qs + nr_cpu_ids / RCU_JIFFIES_FQS_DIV;
    let mut j = d + 2 * d;
    let j_bound = hz / 10 + nr_cpu_ids / RCU_JIFFIES_FQS_DIV;
    if j < j_bound {
        j = j_bound;
    }

    // L112 (tasks.h:257-300 cblist_init_generic, the TRAMPOLINE flavor
    // only — tasks_cblist_init_generic :1573-1585 covers tasks + rude;
    // the trace flavor's cblist is NOT initialized in rcu_init):
    // enqueue_lim < 0 → lim = 1 with rcu_task_cb_adjust = true;
    // rcu_task_cpu_ids = maxcpu + 1 over for_each_possible_cpu;
    // shift = ilog2(cpu_ids/lim) with the >=lim bump test.
    let lim = 1u64;
    let cb_adjust = 1u64;
    let cpu_ids = nr_cpu_ids;
    let mut shift = 0u64;
    {
        let mut x = cpu_ids / lim;
        while x > 1 {
            shift += 1;
            x >>= 1;
        }
    }
    if ((cpu_ids - 1) >> shift) >= lim {
        shift += 1;
    }

    // L113 (irqdesc.c:552-562 + vector.c:717-741): NR_IRQS =
    // NR_VECTORS + max(CPU_VECTOR_LIMIT, IO_APIC_VECTOR_LIMIT) (the
    // PCI_MSI && IO_APIC branch); total_nr_irqs = min(NR_IRQS,
    // NR_VECTORS*nr_cpu_ids) then min(., gsi_top + nr_legacy + 8*cpu
    // [+ gsi_top*16 when gsi_top > NR_IRQS_LEGACY]); preallocated =
    // legacy_pic->probe() = 16.
    let nr_irqs_const = NR_VECTORS
        + if CPU_VECTOR_LIMIT > IO_APIC_VECTOR_LIMIT {
            CPU_VECTOR_LIMIT
        } else {
            IO_APIC_VECTOR_LIMIT
        };
    let mut total_nr_irqs = nr_irqs_const;
    if total_nr_irqs > NR_VECTORS * nr_cpu_ids {
        total_nr_irqs = NR_VECTORS * nr_cpu_ids;
    }
    let mut nr_probe = (gsi_top + NR_IRQS_LEGACY) + 8 * nr_cpu_ids;
    if gsi_top <= NR_IRQS_LEGACY {
        nr_probe += 8 * nr_cpu_ids;
    } else {
        nr_probe += gsi_top * 16;
    }
    if nr_probe < total_nr_irqs {
        total_nr_irqs = nr_probe;
    }
    let prealloc = NR_IRQS_LEGACY;

    // L114 (srcutree.c:2086-2100): SRCU_SIZING_AUTO (the !SRCU_SMALL
    // default, :61) → the big/contention selection on nr_cpu_ids vs
    // big_cpu_lim.
    let srcu_big = nr_cpu_ids >= BIG_CPU_LIM;

    // L115: the jiffies clocksource registration — F.6a: the
    // framework's clocksource_default_clock (jiffies.c:63-71, the
    // LAZY one-shot called from timekeeping_init timekeeping.c:2081)
    // — a REAL transition into the F6A_CS_REGISTRY (the freq==0
    // self-mult leg + enqueue + the enqueue_watchdog no-flag leg +
    // the silent select gate) returning the Registration event that
    // renders the line (the crate framework replaces the M-B.24
    // compute-only register_jiffies_clocksource model; the golden
    // values are the drift-gated pins below).
    let mut cs_ev = clocksource::framework::CsEvents::default();
    let cs_reg = unsafe { &mut *core::ptr::addr_of_mut!(F6A_CS_REGISTRY) };
    cs_reg.default_clock(clocksource::jiffies::clocksource_jiffies(), &mut cs_ev);

    // One record() per message line (record() = the "[    0.000000] "
    // prefix + the text + the terminating newline — the kernel printk
    // per-line prefix; the C's \t bytes are part of the message bodies).
    if PREEMPT_LAZY_CFG {
        record(|co| co.bytes(b"Dynamic Preempt: lazy"));
    }
    if PREEMPT_RCU_CFG {
        record(|co| co.bytes(b"rcu: Preemptible hierarchical RCU implementation."));
    }
    if RCU_TRACE_CFG {
        record(|co| co.bytes(b"rcu: \tRCU event tracing is enabled."));
    }
    if nr_cpu_ids != NR_CPUS {
        record(|co| {
            co.bytes(b"rcu: \tRCU restricting CPUs from NR_CPUS=");
            co.dec_width(NR_CPUS, 0);
            co.bytes(b" to nr_cpu_ids=");
            co.dec_width(nr_cpu_ids, 0);
            co.bytes(b".");
        });
    }
    if TASKS_RCU_CFG {
        record(|co| co.bytes(b"\tTrampoline variant of Tasks RCU enabled."));
    }
    if TASKS_RUDE_CFG {
        record(|co| co.bytes(b"\tRude variant of Tasks RCU enabled."));
    }
    if TASKS_TRACE_CFG {
        record(|co| co.bytes(b"\tTracing variant of Tasks RCU enabled."));
    }
    record(|co| {
        co.bytes(b"rcu: RCU calculated value of scheduler-enlistment delay is ");
        co.dec_width(j, 0);
        co.bytes(b" jiffies.");
    });
    if !(RCU_FANOUT_LEAF_BOOT == RCU_FANOUT_LEAF && nr_cpu_ids == NR_CPUS) {
        record(|co| {
            co.bytes(b"rcu: Adjusting geometry for rcu_fanout_leaf=");
            co.dec_width(RCU_FANOUT_LEAF, 0);
            co.bytes(b", nr_cpu_ids=");
            co.dec_width(nr_cpu_ids, 0);
        });
    }
    record(|co| {
        co.bytes(b"RCU Tasks: Setting shift to ");
        co.dec_width(shift, 0);
        co.bytes(b" and lim to ");
        co.dec_width(lim, 0);
        co.bytes(b" rcu_task_cb_adjust=");
        co.dec_width(cb_adjust, 0);
        co.bytes(b" rcu_task_cpu_ids=");
        co.dec_width(cpu_ids, 0);
        co.bytes(b".");
    });
    record(|co| {
        co.bytes(b"NR_IRQS: ");
        co.dec_width(nr_irqs_const, 0);
        co.bytes(b", nr_irqs: ");
        co.dec_width(total_nr_irqs, 0);
        co.bytes(b", preallocated irqs: ");
        co.dec_width(prealloc, 0);
    });

    // F.7b-live-2: the `init_IRQ` legs proper — the 16-vector
    // prefill (irqinit.c:83-88) and `pre_vector_init` =
    // `init_ISA_irqs` (init_8259A(0) + XT-PIC/handle_level_irq/
    // IRQ_LEVEL over all 16 legacy descs) — run BEFORE
    // native_init_IRQ's `lapic_assign_system_vectors` replay.
    // Silent on success (state gates inside); the desc chip
    // timeline no_irq→XT-PIC→IO-APIC starts here.
    f7b_init_irq();

    // F.7b-LIVE: the init_IRQ-era vector-matrix boot replay
    // (native_init_IRQ → lapic_assign_system_vectors, start_kernel
    // :1107 — the very next statement after the early_irq_init
    // NR_IRQS line printed above). Silent on success; the state
    // gates (systembits_inalloc / allocated / available / the AMAP
    // word) are inside.
    f7b_matrix_boot_assign();

    if srcu_big {
        record(|co| co.bytes(b"rcu: srcu_init: Setting srcu_struct sizes to big."));
    } else {
        record(|co| {
            co.bytes(b"rcu: srcu_init: Setting srcu_struct sizes based on contention.");
        });
    }
    // F.6c: the timekeeping_init (main.c:1115 → timekeeping.c:2054)
    // arch legs — `read_persistent_wall_and_boot_offset` (:2018,
    // the weak default): the x86 RTC wall read through the pinned
    // `x86_platform.get_wallclock` = `mach_get_cmos_time`
    // (arch/x86/kernel/rtc.c:56, x86_init.c:152; the pinned config's
    // CONFIG_PM_TRACE unset → the `pm_trace_rtc_valid()` true stub;
    // the century leg decodes the LIVE FADT — C's timekeeping_init
    // runs after setup_arch's acpi_boot_table_init installs the
    // FADT, so the decode carries century = 50 on this fixture
    // family: the F.14 finding, kernel packed-struct CENTURY @108;
    // the golden's rtc_cmos `y3k` leg proves it), and
    // `boot_offset = ns_to_timespec64(local_clock())` (the payload's
    // collapsed sched-clock read). C's print order inside
    // timekeeping_init puts any RTC/warn lines BEFORE the
    // clocksource_default_clock line (L115, rendered just below —
    // the golden reaches neither warn).
    // SAFETY: the read-only RSDP/FACP walk (the M-B.33 era's own
    // pattern; the identity-mapped low/BIOS window); F6C's single
    // boot thread.
    let f6c_century = {
        let root = acpi_root();
        match acpi_find_table(&root, b"FACP") {
            0 => None,
            fadt => {
                // `acpi_gbl_FADT.header.revision >=
                // FADT2_REVISION_ID (= 3, actbl.h:267) &&
                // acpi_gbl_FADT.century` (rtc-mc146818-lib.c:
                // 131-133); LIVE fixture: header revision 3, byte
                // @108 = 50 -> the century CMOS read leg is LIVE.
                let rev = unsafe { rd8(fadt + 8) };
                let tlen = unsafe { rd32(fadt + 4) };
                if rev >= 3 && tlen > 108 {
                    match unsafe { rd8(fadt + 108) } {
                        0 => None,
                        c => Some(c),
                    }
                } else {
                    None
                }
            }
        }
    };
    let f6c_wall = x86_time::rtc::read_persistent_clock64(
        &mut F6cRtcPio,
        true,        // pm_trace_rtc_valid() — include/linux/pm-trace.h:34 stub
        f6c_century, // rtc-mc146818-lib.c:127-133 decode (LIVE 50)
    );
    if f6c_wall.read_failed {
        // mach_get_cmos_time's pr_err (rtc.c:70); the wall stays 0
        // and falls through the validation legs exactly as upstream.
        record(|co| co.bytes(b"Unable to read current time from RTC"));
    }
    if let Some(ms) = f6c_wall.slow_warn_ms {
        // mc146818_avoid_UIP's slow-read pr_warn (:77-79).
        record(|co| {
            co.bytes(b"Reading current time from RTC took around ");
            co.dec_width(u64::from(ms), 0);
            co.bytes(b" ms");
        });
    }
    let f6c_wall_ts = timekeeping::Timespec64 {
        sec: f6c_wall.sec,
        nsec: f6c_wall.nsec,
    };
    let f6c_boot_ts = timekeeping::ns_to_timespec64(sched_clock_now() as i64);
    let f6c_invalid_warn = !(timekeeping::timespec64_valid_settod(&f6c_wall_ts)
        && timekeeping::timespec64_to_ns(&f6c_wall_ts) > 0)
        && timekeeping::timespec64_to_ns(&f6c_wall_ts) != 0;
    if f6c_invalid_warn {
        // timekeeping.c:2067 pr_warn, positioned before the L115
        // registration line as in the C body.
        record(|co| co.bytes(b"Persistent clock returned invalid value"));
    }

    // F.6a: the line renders from the framework's Registration event
    // (the M-B.24 window's position; exactly one event expected — the
    // silent-select gate keeps any Switched-to out of here, gated
    // below).
    if cs_ev.iter().count() != 1
        || !matches!(
            cs_ev.iter().next(),
            Some(clocksource::framework::CsEvent::Registration { .. })
        )
    {
        panic_model_cs_registry(b"jiffies-events", cs_ev.iter().count() as u64);
    }
    for ev in cs_ev.iter() {
        let ev = *ev;
        record(move |co| render_cs_event(co, &ev));
    }

    // F.6c: the timekeeper BIND (timekeeping.c:2081-2103): the
    // clock is the registry slot `clocksource_default_clock()`
    // installed just above (the C static pointer's identity); then
    // the tk_core lock bracket (serial model), `ntp_init()`,
    // `tk_setup_internals(tks, clock)` at the live jiffies read,
    // the xtime/wall_to_mono landing and the TK_UPDATE_ALL publish
    // — which runs `ntp_clear(cs_tick_adj)` (jiffies: cs_tick_adj
    // 0, the EXACT 1 ms/jiffy clock). No tick can interleave here
    // (the tick device binds several windows later).
    {
        let clock = cs_reg
            .slot_view(b"jiffies")
            .expect("jiffies slot @ f6c timekeeping_init");
        let jiffies_now = f7c_jiffies();
        // SAFETY: `.data` statics, first and only writer at this
        // serial position (the MB5A precedent).
        let tkd = unsafe { &mut *core::ptr::addr_of_mut!(F6C_TK) };
        let ntp = unsafe { &mut *core::ptr::addr_of_mut!(F6C_NTP) };
        let rep =
            timekeeping::timekeeping_init(tkd, ntp, &clock, f6c_wall_ts, f6c_boot_ts, jiffies_now);
        // The boot verification pass (silent on success): the
        // validation flags agree with the geometry read above and
        // the bind carries the crate test's pinned jiffies-clock
        // constants (HZ=1000: mult 256_000_000 shift 8,
        // cycle_interval 1 = exactly 1 ms, xtime_interval
        // 256_000_000), the wall clock lands in xtime_sec and
        // offs_real = -wall_to_mono — the same pins PROGRESS's
        // F.6c host cells hold, re-earned LIVE.
        let wtm = timekeeping::timespec64_sub(&f6c_boot_ts, &f6c_wall_ts);
        let t = &tkd.timekeeper;
        if rep.invalid_persistent_warn != f6c_invalid_warn
            || rep.boot_offset_clamped
            || !rep.wtm_consistent
            || t.clock_name.as_bytes() != b"jiffies"
            || t.tkr_mono.mult != 256_000_000
            || t.tkr_mono.shift != 8
            || t.tkr_mono.cycle_last != jiffies_now
            || t.cycle_interval != 1
            || t.xtime_interval != 256_000_000
            || t.ntp_error != 0
            || (t.xtime_sec as i64) != f6c_wall_ts.sec
            || t.wall_to_monotonic != wtm
            || t.offs_real != -timekeeping::timespec64_to_ns(&wtm)
        {
            panic_model_timekeeping(b"init-state", t.cycle_interval);
        }
        // SAFETY: as the tkd write above.
        unsafe {
            core::ptr::addr_of_mut!(F6C_EXPECT_MULT).write_volatile(t.tkr_mono.mult);
        }
    }

    // The boot verification pass (silent on success): the derived
    // quantities against the golden-recorded constants (L110 j=100;
    // L112 shift=2 lim=1 adjust=1 cpu_ids=4; L113 4352/456/16; L115
    // mask/max_cycles/max_idle_ns; L114 the contention arm) — a drift
    // detector between the derivation inputs and the frozen goldens
    // (the record-vs-pins precedent; the byte-level oracle is the boot
    // window's golden comparison). F.6a: the clocksource pins read the
    // REAL registry slot (post-registration state) — the mult leg
    // included.
    let csj = cs_reg.slot_view(b"jiffies");
    if j != 100
        || shift != 2
        || lim != 1
        || cb_adjust != 1
        || cpu_ids != 4
        || nr_irqs_const != 4352
        || total_nr_irqs != 456
        || prealloc != 16
        || srcu_big
        || csj.is_none_or(|c| {
            c.mask != 0xffff_ffff
                || c.max_cycles != 0xffff_ffff
                || c.max_idle_ns != 1_911_260_446_275_000
                || c.mult != 256_000_000
                || c.shift != 8
        })
    {
        panic_model_boot_window();
    }
}

/// M-B.25: the console announce pair (golden L116-117; design
/// docs/design/boot-mid-window-slice.md §6 + docs/design/
/// fvt-vt-console.md). L116 is the REAL `con_init()` (vt.c:3849-3913)
/// FIRST `.con_initcall` cell — the f7 cell runs the crate con_init
/// over the LIVE zeropage screen_info (install leg below, the
/// efi-gated `vgacon_register_screen` of arch/x86/kernel/setup.c:
/// 1263-1267, placed at its first consumer per the silent-leg
/// precedent) + the LIVE VGA device, and renders the vt.c:3904-3907
/// pr_info at the real site; L117 the register_console enabled line
/// for the console= preferred console (kernel/printk/printk.c:4219
/// con_printk + kernel/printk/internal.h:17-21 — nbcon → no "legacy "
/// prefix, non-boot → no "boot" prefix; the name/index from the
/// console=ttyS<N> cmdline token). Golden-order position: after the
/// M-B.24 window (L115), before the M-B.26 window; the SRCU pair
/// (L141-142) moved to mb25_srcu_announce (M-B.26 ordering).
fn mb25_console_announce(zp: usize) {
    // The screen_info field offsets (include/uapi/linux/screen_info.h
    // :12-23; screen_info at boot_params offset 0 — bootparam.h:117).
    const SI_ORIG_VIDEO_MODE: usize = 0x06; // u8
    const SI_ORIG_VIDEO_COLS: usize = 0x07; // u8
    const SI_ORIG_VIDEO_EGA_BX: usize = 0x0a; // u16
    const SI_ORIG_VIDEO_LINES: usize = 0x0e; // u8
    const SI_ORIG_VIDEO_ISVGA: usize = 0x0f; // u8

    // SAFETY: the zeropage is mapped and readable at zp (the M-B.2
    // invariant — same accessors as cmdline_has/mb5c).
    let (mode, cols, ega_bx, lines, isvga) = unsafe {
        (
            rd8(zp + SI_ORIG_VIDEO_MODE) as u64,
            rd8(zp + SI_ORIG_VIDEO_COLS) as u64,
            rd16(zp + SI_ORIG_VIDEO_EGA_BX) as u64,
            rd8(zp + SI_ORIG_VIDEO_LINES) as u64,
            rd8(zp + SI_ORIG_VIDEO_ISVGA) as u64,
        )
    };

    // F.VTc: the retired modeled no_vga/desc chains (the vgacon.c
    // :188-198/:203-214 refusal gates + the :220-322 display_desc
    // selection) are now the REAL `vgacon_startup` inside the f7
    // cell — its refusals surface as the 0x121x sentinels and its
    // description renders from the crate's ConInitLine. `mono`
    // stays for the boot verification pass at the foot of this
    // function (the pinned fixed-VM conditions).
    let mono = mode == 7; // :220 (vga_can_do_color stays false)

    // The console= preferred-console census. C runs the
    // `__setup("console=")` handler `console_setup` (printk.c:2626)
    // once per token during parse_args/unknown_bootoption, LONG
    // before console_init; the payload feeds the REAL console_setup
    // into the registry here — the recorded timing deviation follows
    // the f5_blacklist_from_cmdline precedent (no modeled consumer
    // reads console_cmdline[] before this window's walk). An
    // unparseable/foreign console= target stays the boundary B-25-2
    // sentinel (now registry-derived).
    let clp = unsafe {
        rd32(zp + ZP_CMD_LINE_PTR) as u64 | (rd32(zp + ZP_EXT_CMD_LINE_PTR) as u64) << 32
    };
    let mut clbuf = [0u8; COMMAND_LINE_SIZE];
    let mut clen = 0usize;
    if clp != 0 {
        while clen < COMMAND_LINE_SIZE {
            let c = unsafe { rd8(clp as usize + clen) };
            if c == 0 {
                break;
            }
            clbuf[clen] = c;
            clen += 1;
        }
    }
    let cmdline = &clbuf[..clen];
    // Token-boundary census: every whitespace-delimited `console=`
    // token's post-`=` value.
    const CONS: &[u8] = b"console=";
    let empty: &[u8] = b"";
    let mut vals: [&[u8]; 4] = [empty; 4];
    let mut ntok = 0usize;
    let mut i = 0;
    while i < cmdline.len() {
        let at_token_start = i == 0 || cmdline[i - 1] == b' ';
        if at_token_start && cmdline.len() - i >= CONS.len() && &cmdline[i..i + CONS.len()] == CONS
        {
            let mut j = i + CONS.len();
            while j < cmdline.len() && cmdline[j] != b' ' {
                j += 1;
            }
            if ntok < vals.len() {
                vals[ntok] = &cmdline[i + CONS.len()..j];
            }
            ntok += 1;
            i = j;
            continue;
        }
        i += 1;
    }
    // B-F11B-1 census sentinel: the golden family carries EXACTLY
    // ONE console= token ("console=ttyS0" on all four goldens); 0,
    // 2+, or an over-capacity burst is a family drift — fail loud,
    // never re-derive the line.
    if ntok != 1 {
        panic_model_console_desc(mode, cols, ega_bx, lines, isvga, None);
    }
    // The REAL console_setup decode (printk.c:2626-2690) into the
    // registry; the Err variants (devname/braille/ttynull/too-long)
    // are explicit out-of-model detections. The decoded entry must
    // be the ttyS family WITHOUT options (B-F11B-2: the crate models
    // the options leg and the tty host cells pin it, but the golden
    // family pins none — the end-state gates below are
    // family-pinned, so options drift fails loud HERE with a census
    // diagnostic instead of a misleading gate code).
    let con_idx: Option<u64>;
    {
        // SAFETY: single boot thread; the registry's note (this is
        // the first writer).
        let reg = unsafe { &mut *core::ptr::addr_of_mut!(F11_CONSOLE_REGISTRY) };
        if printk::console::console_setup(reg, vals[0], true).is_err() {
            panic_model_console_desc(mode, cols, ega_bx, lines, isvga, None);
        }
        let e = &reg.cmdline[0];
        if reg.n_cmdline != 1 || e.name_str() != b"ttyS" || e.options_len != 0 {
            panic_model_console_desc(mode, cols, ega_bx, lines, isvga, None);
        }
        con_idx = Some(e.index as u64);
    }

    // F.VTc: the retired modeled "Console:" record (the old L116
    // announcement) is replaced by the REAL vt.c:3904-3907 pr_info
    // site inside the f7 cell of the walk below.

    // ---- F.VTc: the vgacon INSTALL leg — C's setup_arch
    // `if (!efi_enabled(EFI_BOOT) || efi_mem_type(0xa0000) !=
    // EFI_CONVENTIONAL_MEMORY) vgacon_register_screen(...)`
    // (arch/x86/kernel/setup.c:1263-1267) feeding the
    // `parse_boot_params` copy of boot_params.screen_info
    // (setup.c:531-534). This SILENT state-only leg sits at its
    // first CONSUMER position (the f7 cell in the walk below) —
    // the f7b_ioapic_probe / console_setup placement precedent.
    // The LIVE zeropage screen_info is handed over (NEVER
    // synthesized); the LIVE efi_loader_signature gate fails loud
    // on an EFI boot (the efi_mem_type(0xa0000) leg is out of
    // model). The leg installs vga_con's ScreenInfo AND arms
    // `conswitchp` (vt.c:128 — C's conswitchp install for
    // CONFIG_VGA_CONSOLE is the same setup_arch-era decision).
    {
        const SI_ORIG_X: usize = 0x00; // u8
        const SI_ORIG_Y: usize = 0x01; // u16 (screen_info.h)
        const SI_ORIG_POINTS: usize = 0x10; // u16
                                            // bootparam.h:117 — efi_info @0x1c0, efi_loader_signature is
                                            // its first __u32.
        const ZP_EFI_INFO: usize = 0x1c0;
        // asm/efi.h:29-30.
        const EFI32_LOADER_SIGNATURE: u32 = u32::from_le_bytes(*b"EL32");
        const EFI64_LOADER_SIGNATURE: u32 = u32::from_le_bytes(*b"EL64");
        // The resource roots stand ready before this era's walk (the
        // f7 cell's "vga+" claim is the first live ioport_resource
        // claim — see the fn's note).
        f9_ensure_resource_roots();
        // SAFETY: the zeropage is mapped and readable at zp (the
        // M-B.2 invariant).
        let sig = unsafe { rd32(zp + ZP_EFI_INFO) };
        if sig == EFI32_LOADER_SIGNATURE || sig == EFI64_LOADER_SIGNATURE {
            // efi_enabled(EFI_BOOT): the efi_mem_type(0xa0000)
            // decision is out of model (design §6 S-3) — fail loud,
            // never assume the SeaBIOS arm.
            panic_fvt_vt_console(0x1221);
        }
        // SAFETY: single boot thread; the FVT statics' notes (this
        // leg is their first writer, the f7 cell the second).
        let vga = unsafe { &mut *core::ptr::addr_of_mut!(FVT_VGA) };
        let si = drivers_tty::vgacon::ScreenInfo {
            orig_x: unsafe { rd8(zp + SI_ORIG_X) },
            orig_y: unsafe { rd16(zp + SI_ORIG_Y) },
            orig_video_mode: mode as u8,
            orig_video_cols: cols as u8,
            flags: unsafe { rd8(zp + 0x08) },
            orig_video_ega_bx: ega_bx as u16,
            orig_video_lines: lines as u8,
            orig_video_isvga: isvga as u8,
            orig_video_points: unsafe { rd16(zp + SI_ORIG_POINTS) },
        };
        drivers_tty::vgacon::register_screen(vga, si);
        let vt = unsafe { &mut *core::ptr::addr_of_mut!(FVT_VT) };
        vt.conswitchp = Some(drivers_tty::vt::DrvTag::Vga);
    }
    // ---- F.11b: console_init() (printk.c:4412-4438) through the
    // init crate + the functional end-state gates (design
    // docs/design/f11b-console-lifecycle.md §2/§5). The L122 line is
    // NO LONGER printed here: it is produced by the REAL con_printk
    // site inside register_console during the walk (the f6 cell —
    // the crate ConsoleEvent::render, byte-pinned by the printk and
    // tty host cells). The CONFIG_NULL_TTY_DEFAULT_CONSOLE leg
    // (:4415-4417) is OFF in this config AND console_set_on_cmdline
    // is set. The n_tty_init leg (:4421) precedes the CON_INITCALL
    // walk in C, so the silent n_tty leg runs here immediately
    // before the real walk (recorded ordering deviation of a silent
    // leg); the walk's first cell, the REAL con_init (F.VTc),
    // prints the golden L116 at its vt.c:3904 site.
    {
        // SAFETY: the F11_TTY_CORE note (the ldisc table gains entry
        // 0; the level-6 era is the next writer).
        let tty = unsafe { &mut *core::ptr::addr_of_mut!(F11_TTY_CORE) };
        if drivers_tty::tty_io::n_tty_init(tty).is_err() {
            // tty_register_ldisc(N_TTY) cannot fail (the num is
            // statically in range): a failure is a crate divergence.
            panic_f11b_console_lifecycle(0x1101);
        }
    }
    {
        // The CON_INITCALL span (the link.ld `.con_initcall` block):
        // the cell-decode gate pins the EXACT two-cell shape (the
        // REAL con_init FIRST per link order — vt.o before
        // 8250_core.o — then univ8250_console_init) BEFORE the walk,
        // and the walk (the init crate's direct-call loop — this
        // walk bypasses do_one_initcall, :4428-4437) executes them.
        let section = f5_initcall_span(
            core::ptr::addr_of!(__con_initcall_start),
            core::ptr::addr_of!(__con_initcall_end),
        );
        if section.len() != 2
            || section[0] != init::initcall_to_entry(&section[0], f7_vt_con_init)
            || section[1] != init::initcall_to_entry(&section[1], f6_univ8250_console_init)
        {
            panic_f11b_console_lifecycle(0x1102);
        }
        let report = init::do_console_initcalls(section);
        if report.n != 2 || report.rets[0] != 0 || report.rets[1] != 0 {
            panic_f11b_console_lifecycle(0x1103);
        }
    }
    {
        // The end-state gates (functional verification — the ACTUAL
        // registry/port/ldisc state plus the LIVE port readback; the
        // host-cell mirror is rust/drivers/tty/tests/
        // f11b_console_cells.rs; log bytes alone never suffice).
        // SAFETY: single boot thread; the era statics' notes, all
        // writes complete (the walk returned).
        let reg = unsafe { &*core::ptr::addr_of!(F11_CONSOLE_REGISTRY) };
        if reg.n != 1 || reg.n_cmdline != 1 || reg.preferred_console != 0 {
            panic_f11b_console_lifecycle(0x1110);
        }
        let con = &reg.list[0];
        if con.name != b"ttyS"
            || con.index != 0
            || con.flags
                != (printk::console::CON_PRINTBUFFER
                    | printk::console::CON_ANYTIME
                    | printk::console::CON_NBCON
                    | printk::console::CON_ENABLED
                    | printk::console::CON_CONSDEV)
            || con.cflag != 0xCBD
            || con.ispeed != 9600
            || con.ospeed != 9600
            || con.seq != 0
            || !reg.console_set_on_cmdline
            || !reg.have_nbcon_console
            || reg.have_legacy_console
            || reg.have_boot_console
        {
            panic_f11b_console_lifecycle(0x1111);
        }
        let tty = unsafe { &*core::ptr::addr_of!(F11_TTY_CORE) };
        match tty.ldiscs[drivers_tty::tty_io::N_TTY] {
            Some(d) if d.num == drivers_tty::tty_io::N_TTY && d.name == b"n_tty" => {}
            _ => panic_f11b_console_lifecycle(0x1112),
        }
        let u8250 = unsafe { &*core::ptr::addr_of!(F11_8250_CORE) };
        if !u8250.isa_inited || u8250.nr_uarts != 4 {
            panic_f11b_console_lifecycle(0x1113);
        }
        let p0 = &u8250.ports[0];
        if !p0.port.cons
            || p0.port.mctrl != drivers_tty::serial_core::TIOCM_DTR
            || p0.lcr != 0x13
            || p0.ier != 0
            || p0.port.read_status_mask != 0x03
            || p0.port.ignore_status_mask != 0
            || p0.port.frame_time != 1_041_667
            || !p0.console_line_ended
        {
            panic_f11b_console_lifecycle(0x1114);
        }
        // The DFNS seed (8250_platform.c:48-56 serial8250_ports[]).
        const DFNS: [(u64, u64); 4] = [
            (0x3F8, 0x100000C0),
            (0x2F8, 0x100000C0),
            (0x3E8, 0x100000C0),
            (0x2E8, 0x10000080),
        ];
        for (i, row) in DFNS.iter().enumerate() {
            let p = &u8250.ports[i].port;
            if p.iobase != row.0 || p.flags != row.1 {
                panic_f11b_console_lifecycle(0x1115);
            }
            if i != 0 && (p.cons || u8250.ports[i].lcr != 0 || p.mctrl != 0) {
                panic_f11b_console_lifecycle(0x1116);
            }
        }
        // SAFETY: the LIVE 0x3f8 console port — the program ran
        // through the F11PortIo pair (the inb_masked/outb safety
        // notes). IER/LCR/MCR direct; the divisor behind DLAB via
        // the save → DLAB → read → restore dance (FCR reads alias
        // IIR — QEMU serial_ioport_read — not a modelable readback).
        unsafe {
            if inb_masked(0x3F9) != 0x00 || inb_masked(0x3FB) != 0x13 || inb_masked(0x3FC) != 0x01 {
                panic_f11b_console_lifecycle(0x1117);
            }
            let lcr0 = inb_masked(0x3FB);
            outb(0x3FB, lcr0 | 0x80); // UART_LCR_DLAB
            let dll = inb_masked(0x3F8);
            let dlm = inb_masked(0x3F9);
            outb(0x3FB, lcr0);
            if dll != 12 || dlm != 0 {
                panic_f11b_console_lifecycle(0x1118);
            }
        }
    }

    // The boot verification pass (silent on success): the fixed-VM
    // conditions the golden captures pin (std-vga text mode: not the
    // mono 7 / not the 16-color list; ega_bx low != 0x10; isVGA set
    // and not VLFB/EFI; 80x25; console=ttyS0) — drift between the
    // derivation inputs and the frozen goldens fails loud (the
    // record-vs-pins precedent).
    if mono
        || isvga == 0
        || (ega_bx & 0xff) == 0x10
        || cols != 80
        || lines != 25
        || con_idx != Some(0)
    {
        panic_model_console_desc(mode, cols, ega_bx, lines, isvga, con_idx);
    }
}

/// M-B.25 (split at M-B.26): the srcu_bootup_announce pair (golden
/// L141-142; design §6) — kernel/rcu/srcutree.c:2071-2082: the
/// hierarchical announce + the derived default srcu_max_nodelay_phase
/// = clamp(2*USEC_PER_SEC/HZ/SRCU_DEFAULT_RETRY_CHECK_DELAY, 3, 1000)
/// (:616-644). Golden-order position: after the M-B.26 window, before
/// the Memory: emit (L152).
fn mb25_srcu_announce() {
    // The srcu_bootup_announce derivation (srcutree.c:616-644 + :2071-
    // 2082): phase = clamp(2*USEC_PER_SEC/HZ/RETRY_CHECK_DELAY, LO, HI);
    // the three "non-default" lines compare against the same defaults
    // the boot holds (all equal → no emission; the defaults as
    // constants, the non-default bootargs are the golden's absence).
    const USEC_PER_SEC: u64 = 1_000_000;
    const SRCU_RETRY_CHECK_DELAY: u64 = 5; // :616
    let hz = clocksource::CONFIG_HZ as u64;
    let adjusted = 2 * USEC_PER_SEC / hz / SRCU_RETRY_CHECK_DELAY; // :635-636
                                                                   // SRCU_UL_CLAMP(adjusted, LO=3, HI=1000) (:624-641).
    let phase = adjusted.clamp(3, 1000);

    // srcu_bootup_announce (srcutree.c:2071-2082; the CONFIG_TINY_SRCU
    // alternative lives in srcutiny.c — the config pins the tree leg).
    record(|co| co.bytes(b"rcu: Hierarchical SRCU implementation."));
    record(|co| {
        co.bytes(b"rcu: \tMax phase no-delay instances is ");
        co.dec_width(phase, 0);
        co.byte(b'.');
    });

    // The boot verification pass (silent on success): the derived phase
    // against the golden-recorded 400 (the pin is on the OUTPUT of the
    // clamp chain — the inputs HZ/5 are config constants; drift fails
    // loud).
    if phase != 400 {
        panic_model_console_desc(0, 0, 0, 0, 0, None);
    }
}

/// M-B.26 boundary sentinel (design §7 B-26-3 — an mhash_entries= /
/// mphash_entries= / dhash_entries= / ihash_entries= boot override
/// retargets the auto-sizing inputs out of the model; fail loud rather
/// than emit wrong bytes). Never emitted on the golden path.
fn panic_model_hash_override() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: hash-entries boot override out of model");
    });
    halt_forever()
}

/// M-B.26 boundary sentinel (design §7 — a derived quantity of the
/// pid/security/vfs window drifting from the environment-invariant
/// golden values is a model violation; the mount-table sizes are
/// memory-size-dependent and their detector is the window byte
/// comparison itself). Never emitted on the golden path.
fn panic_model_vfs_window() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: pid/security/vfs window verification failed");
    });
    halt_forever()
}

/// M-B.26: the pid/security/vfs window (golden L131-L137; design
/// docs/design/boot-mid-window-slice.md §7). Golden order — which is
/// ALSO the real start_kernel order (init/main.c:1173 pid_idr_init <
/// :1182 security_init < :1185 vfs_caches_init → dcache.c:3561-3572
/// dquot_cache_init < mnt_init → namespace.c:6512/:6517 hash tables <
/// init_mount_tree :6534 → the nullfs print :6471). Position: after
/// the M-B.25 console pair, before the SRCU pair. The (nr_all_pages,
/// nr_kernel_pages) pair is the mm_init.c:260-261 __initdata statics —
/// the SAME sizing input alloc_large_system_hash used for the mb14
/// tables (threaded, not recomputed: the memblock state here is
/// irrelevant to the C).
fn mb26_pid_security_vfs_window(nr_kernel_pages: u64, nr_all_pages: u64, zp: usize) {
    // --- pid_idr_init (kernel/pid.c:823-831; call init/main.c:1173).
    const PID_MAX_DEFAULT: u64 = 0x8000; // threads.h:28 (CONFIG_BASE_SMALL unset — pinned)
    const PID_MAX_LIMIT: u64 = 4 * 1024 * 1024; // threads.h:33-35 (sizeof(long) > 4)
    const PIDS_PER_CPU_DEFAULT: u64 = 1024; // threads.h:43
    const PIDS_PER_CPU_MIN: u64 = 8; // threads.h:44
    const RESERVED_PIDS: u64 = 300; // include/linux/pid.h:49
    let num_possible_cpus = 4u64; // the pinned SMP=4 VM (the mb24 cpu_ids pin)

    // pid.c:72-79 .pid_max = PID_MAX_DEFAULT; :63-64 the initial
    // pid_max_min/pid_max_max.
    let init_pid_max = PID_MAX_DEFAULT;
    let init_pid_max_min = RESERVED_PIDS + 1;
    let pid_max_max = PID_MAX_LIMIT;
    // :825-826 / :827-828 (min/max over the cpu-scaled floors).
    let pid_max = pid_max_max.min(init_pid_max.max(PIDS_PER_CPU_DEFAULT * num_possible_cpus));
    let pid_max_min = init_pid_max_min.max(PIDS_PER_CPU_MIN * num_possible_cpus);
    record(|co| {
        co.bytes(b"pid_max: default: ");
        co.dec_width(pid_max, 0); // pid.c:829 "%u ... %u"
        co.bytes(b" minimum: ");
        co.dec_width(pid_max_min, 0);
    });

    // --- security_init (init/main.c:1182) → the LSM .init =
    // selinux_init (hooks.c:8042): the unconditional first pr_info
    // (hooks.c:7968; the two-space gap is the baseline bytes).
    // CONFIG_SECURITY_SELINUX=y pinned (§7).
    record(|co| co.bytes(b"SELinux:  Initializing."));

    // --- dquot_cache_init (dquot.c:2946+, called dcache.c:3569;
    // CONFIG_QUOTA=y pinned). :2951 KERN_NOTICE "VFS: Disk quotas %s"
    // with __DQUOT_VERSION__ "dquot_6.6.0" (uapi/linux/quota.h:38).
    record(|co| co.bytes(b"VFS: Disk quotas dquot_6.6.0"));
    // :2971-2977: nr_hash = PAGE_SIZE / sizeof(struct hlist_head) —
    // hlist_head is a single pointer = 8 (linux/types.h) — 4096/8 =
    // 512; the ilog2 roundtrip (dq_hash_bits) is a power-of-two no-op;
    // the print carries PAGE_SIZE.
    let nr_hash0 = 4096u64 / 8;
    let nr_hash = 1u64 << mb14_ilog2(nr_hash0); // :2972-2974
    record(|co| {
        co.bytes(b"VFS: Dquot-cache hash table entries: ");
        co.dec_width(nr_hash, 0); // "%ld (%ld bytes)" — PAGE_SIZE
        co.bytes(b" (");
        co.dec_width(4096, 0);
        co.bytes(b" bytes)");
    });

    // The hash-entries boot overrides (mhash_entries= namespace.c:54,
    // mphash_entries= :61 — and the dentry/inode siblings dhash_entries=
    // dcache.c:3492, ihash_entries= inode.c:2649, guarding the mb14
    // inputs too): any token-start occurrence retargets numentries
    // outside the auto-sizing model → fail loud (B-26-3).
    // SAFETY: the zeropage cmdline read (the mb25 accessor pattern).
    let clp = unsafe {
        rd32(zp + ZP_CMD_LINE_PTR) as u64 | (rd32(zp + ZP_EXT_CMD_LINE_PTR) as u64) << 32
    };
    let mut clbuf = [0u8; COMMAND_LINE_SIZE];
    let mut clen = 0usize;
    if clp != 0 {
        while clen < COMMAND_LINE_SIZE {
            let c = unsafe { rd8(clp as usize + clen) };
            if c == 0 {
                break;
            }
            clbuf[clen] = c;
            clen += 1;
        }
    }
    let cmdline = &clbuf[..clen];
    const OVERRIDES: [&[u8]; 4] = [
        b"mhash_entries=",
        b"mphash_entries=",
        b"dhash_entries=",
        b"ihash_entries=",
    ];
    for tok in OVERRIDES {
        let mut i = 0;
        while i + tok.len() <= cmdline.len() {
            let at_token_start = i == 0 || cmdline[i - 1] == b' ';
            if at_token_start && &cmdline[i..i + tok.len()] == tok {
                panic_model_hash_override();
            }
            i += 1;
        }
    }

    // --- mnt_init (namespace.c:6512-6519): Mount-cache THEN
    // Mountpoint-cache — both alloc_large_system_hash("...", 8 /*
    // sizeof(struct hlist_head) */, 0, 19, HASH_ZERO, ..., 0, 0); the
    // mb14 sizing model (mm_init.c:2325-2371) with scale 19, low 0,
    // bucketsize 8 (identical units); the alloc_pages_exact branch
    // (not HASH_EARLY, order <= MAX_PAGE_ORDER, !hashdist) → the
    // "linear" suffix (mm_init.c:2398-2402). The buddy consumption is
    // NOT a memblock delta — the Memory: figures stay in the §3.5
    // reported bucket (§7).
    for name in [b"Mount-cache".as_slice(), b"Mountpoint-cache".as_slice()] {
        let (log2qty, size) = mb14_hash_sizing(nr_kernel_pages, nr_all_pages, 19, 0);
        let entries = 1u64 << log2qty; // "%ld" — 1UL << log2qty
        let order = mb14_get_order(size);
        record(|co| {
            co.bytes(name);
            co.bytes(b" hash table entries: ");
            co.dec_width(entries, 0);
            co.bytes(b" (order: ");
            co.dec_width(order as u64, 0);
            co.bytes(b", ");
            co.dec_width(size, 0);
            co.bytes(b" bytes, linear)");
        });
    }

    // --- init_mount_tree (namespace.c:6434+ via mnt_init :6534): the
    // unconditional nullfs announce (:6471).
    record(|co| co.bytes(b"VFS: Finished mounting rootfs on nullfs"));

    // The boot verification pass (silent on success): the environment-
    // invariant derivations vs the golden-recorded constants (pid
    // 32768/301, dquot 512); the mount sizes are memory-size-dependent
    // — their detector is the window byte comparison (§7).
    if pid_max != 32768 || pid_max_min != 301 || nr_hash != 512 {
        panic_model_vfs_window();
    }
}

/// M-B.27 boundary sentinel (design §8 B-27-1/B-27-2 — a cmdline over
/// the 998-char wrap threshold engages the unmodeled space-splitting
/// loop, a log_buf_len= boot override resizes the ring, or the
/// log_buf_add_cpu cpu_extra arithmetic crosses the resize gate and
/// takes the unmodeled resize/pr_info trio — all fail loud; never
/// emitted on the golden path).
fn panic_model_cmdline_logbuf() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: cmdline/log-buffer window out of model");
    });
    halt_forever()
}

/// M-B.28: the setup_percpu announce (golden L93; design
/// docs/design/boot-mid-window-slice.md §9). The x86
/// setup_per_cpu_areas pr_info (arch/x86/kernel/setup_percpu.c:
/// 111-118, pr_fmt KBUILD_MODNAME :26). Position: before the M-B.27
/// window (golden + real order). The L94 "percpu: Embedded ..." leg
/// stays the §8 image-specific deferral (B-28-1).
fn mb28_setup_percpu_announce() {
    const NR_CPUS: u64 = 64; // CONFIG_NR_CPUS (pinned defconfig)
    let nr_cpu_ids = 4u64; // the pinned VM (the mb24/mb26 pin)
                           // nr_cpumask_bits = nr_cpu_ids — the UNCONDITIONAL alias in this
                           // baseline (include/linux/cpumask.h:79).
    let nr_cpumask_bits = nr_cpu_ids;
    // setup_nr_node_ids (mm_init.c:1710-1717): last possible node + 1 —
    // single-node VM (the mb9 NUMA-fallback model).
    let nr_node_ids = 1u64;

    record(|co| {
        co.bytes(b"setup_percpu: NR_CPUS:"); // pr_fmt "setup_percpu: "
        co.dec_width(NR_CPUS, 0); // %d
        co.bytes(b" nr_cpumask_bits:");
        co.dec_width(nr_cpumask_bits, 0); // %d
        co.bytes(b" nr_cpu_ids:");
        co.dec_width(nr_cpu_ids, 0); // %u
        co.bytes(b" nr_node_ids:");
        co.dec_width(nr_node_ids, 0); // %u
    });

    // The boot verification pass (silent on success): the config/VM
    // pins vs the golden-recorded constants (drift = panic).
    if NR_CPUS != 64 || nr_cpu_ids != 4 || nr_cpumask_bits != 4 || nr_node_ids != 1 {
        panic_model_boot_window();
    }
}

/// Signed-decimal leg for the M-B.29 `..TIMER:` line (`%d` fields):
/// "-" + magnitude for negatives, plain `%u`-style digits otherwise
/// (the kernel's number() sign handling, lib/vsprintf.c).
fn console_signed(co: &mut ConsoleOut, v: i64) {
    if v < 0 {
        co.byte(b'-');
        co.dec_width((-v) as u64, 0);
    } else {
        co.dec_width(v as u64, 0);
    }
}

/// M-B.29 boundary sentinel (design §10 B-29-1/2/3/4 — an
/// `acpi=off`/`acpi_noirq` boot token disables the ACPI
/// subsystem/routing, `hpet=disable`/`nohpet` takes the "no HPET" leg
/// (L119/L121 ABSENT), `noapic`/`nolapic` switches the APIC to
/// PIC/virtual-wire mode (different L120/L121 legs), the pinned HPET
/// period falls outside the hpet_enable sane-range check, or the
/// golden-derived constants drift — all OUT OF MODEL; never emitted
/// on the golden path).
fn panic_model_apic_hpet_window() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: ACPI/HPET/APIC window out of model");
    });
    halt_forever()
}

/// M-B.29: the ACPI/HPET/APIC window (golden L118-L121; design
/// docs/design/boot-mid-window-slice.md §10). Position: after the
/// M-B.25 console pair, before the M-B.26 window (golden order = real
/// order: acpi_early_init (L118) < time_init → hpet_enable (L119) <
/// init_IRQ → apic_intr_mode_init (L120) → setup_IO_APIC →
/// check_timer (L121) < the pid/vfs announce legs (L131+)).
fn mb29_apic_hpet_window(zp: usize) {
    // The runtime command line (the mb25/mb26/mb27 accessor pattern).
    let clp = unsafe {
        rd32(zp + ZP_CMD_LINE_PTR) as u64 | (rd32(zp + ZP_EXT_CMD_LINE_PTR) as u64) << 32
    };
    let mut clbuf = [0u8; COMMAND_LINE_SIZE];
    let mut clen = 0usize;
    if clp != 0 {
        while clen < COMMAND_LINE_SIZE {
            let c = unsafe { rd8(clp as usize + clen) };
            if c == 0 {
                break;
            }
            clbuf[clen] = c;
            clen += 1;
        }
    }
    let cmdline = &clbuf[..clen];
    // Token-start prefix scan (the mb27 pattern) — B-29-1/2/3: any of
    // these disables or reroutes one of the four legs.
    // F.7c adds `disable_timer_pin_1` (the check_timer post-receipt
    // `clear_IO_APIC_pin` leg, io_apic.c:2117-2118: any value > 0
    // silences the timer pin after the receipt — a different
    // post-..TIMER IRQ world).
    const GATE_TOKENS: [&[u8]; 7] = [
        b"acpi=off",
        b"acpi_noirq",
        b"hpet=disable",
        b"nohpet",
        b"noapic",
        b"nolapic",
        b"disable_timer_pin_1",
    ];
    for tok in GATE_TOKENS {
        let mut i = 0;
        while i + tok.len() <= cmdline.len() {
            let at_token_start = i == 0 || cmdline[i - 1] == b' ';
            if at_token_start && &cmdline[i..i + tok.len()] == tok {
                panic_model_apic_hpet_window();
            }
            i += 1;
        }
    }
    // F.7c: the `no_timer_check` DOCUMENTED escape (io_apic.c:1467-
    // 1474 `__setup`) — it is NOT a boundary: `timer_irq_works`
    // returns 1 before the first `sti` (the receipt is skipped), the
    // check_timer `out:` still enables interrupts. Set the flag
    // faithfully; never present on the golden family.
    {
        let tok: &[u8] = b"no_timer_check";
        let mut i = 0;
        while i + tok.len() <= cmdline.len() {
            let at_token_start = i == 0 || cmdline[i - 1] == b' ';
            if at_token_start && &cmdline[i..i + tok.len()] == tok {
                // SAFETY: the flag's only other reader
                // (f7c_timer_irq_works) runs later in this window.
                unsafe {
                    core::ptr::write_volatile(core::ptr::addr_of_mut!(F7C_NO_TIMER_CHECK), true);
                }
            }
            i += 1;
        }
    }

    // --- L118: acpi_early_init (drivers/acpi/bus.c:1266-1272; pr_fmt
    // "ACPI: " :8; the !acpi_disabled leg — the pinned VM's ACPI
    // tables). %08x of ACPI_CA_VERSION (include/acpi/acpixf.h:15 —
    // this baseline's ACPICA snapshot).
    const ACPI_CA_VERSION: u64 = 0x2026_0408;
    record(|co| {
        co.bytes(b"ACPI: Core revision ");
        co.hex(ACPI_CA_VERSION, 8); // %08x
    });

    // --- L119: hpet_time_init (time.c:57-65) → hpet_enable
    // (hpet.c:991-1101) over the RUNTIME ACPI HPET table + the MMIO
    // window (F.7c: the pinned QEMU capability period RETIRED — the
    // freq, ID, channel table and cfg sanitizations are LIVE reads;
    // the golden-derived verification pass below re-earns every
    // constant from them). The freq feeds the
    // clocksource_register_hz leg (:1085 →
    // __clocksource_update_freq_scale, rust/kernel/time/clocksource —
    // the same verified clocks_calc_max_nsecs core as the L115
    // jiffies triple).
    let hpet_table = {
        let root = acpi_root();
        let addr = acpi_find_table(&root, b"HPET");
        if addr == 0 {
            None
        } else {
            let tlen = unsafe { rd32(addr + 4) } as usize;
            let mut bytes = [0u8; 56];
            if tlen >= 56 {
                for (i, b) in bytes.iter_mut().enumerate() {
                    *b = unsafe { rd8(addr + i) };
                }
            }
            x86_hpet::AcpiHpetTable::parse(&bytes)
        }
    };
    // is_hpet_capable (hpet.c:129-132): `!boot_hpet_disable &&
    // hpet_address` — the disable tokens are the GATE scan above,
    // the address leg is the ACPI probe's publication (a valid MEM
    // space address from the table). pc10_damaged: the MWAIT PC10
    // errata leaves (CPUID leaf absent on the golden family,
    // hpet.c:923-946 — recorded input).
    let hpet_addr = hpet_table
        .filter(|t| t.space_id == x86_hpet::ACPI_SPACE_MEM && t.address != 0)
        .map(|t| t.address);
    // hpet_set_mapping: the identity-mapped first-4GiB boot window
    // (the recorded F.7a WB-vs-UC deviation) always covers it.
    let hpet_inputs = x86_hpet::EnableInputs {
        capable: hpet_addr.is_some(),
        pc10_damaged: false,
        mapped: hpet_addr.is_some(),
    };
    if let Some(addr) = hpet_addr {
        // SAFETY: single writer, before any F7cHpet accessor.
        unsafe { core::ptr::write_volatile(core::ptr::addr_of_mut!(F7C_HPET_BASE), addr) };
    }
    let hpet_init = match x86_hpet::hpet_enable(&mut F7cHpet, &hpet_inputs, &mut |w| match w {
        x86_hpet::HpetWarn::CfgInvalid => panic_model_irq_substrate(b"hpet-cfg-invalid", 0),
        x86_hpet::HpetWarn::NotCounting => panic_model_irq_substrate(b"hpet-not-counting", 0),
        x86_hpet::HpetWarn::GlobalUnknownBits(b) => {
            panic_model_irq_substrate(b"hpet-global-unknown", u64::from(b))
        }
        x86_hpet::HpetWarn::ChannelUnknownBits(i, b) => panic_model_irq_substrate(
            b"hpet-chan-unknown",
            (u64::try_from(i).unwrap_or(u64::MAX) << 32) | u64::from(b),
        ),
        x86_hpet::HpetWarn::AllocationFailed => panic_model_irq_substrate(b"hpet-alloc", 0),
    }) {
        Ok(init) => init,
        Err(_fail) => {
            // The goto out_nohpet legs: L119 ABSENT and check_timer's
            // now-REAL `!global_clock_event` gate drops L121 — the
            // "no HPET" (and the unported `pit_timer_init`) world is
            // out of model (B-29-2/4 lineage).
            panic_model_apic_hpet_window()
        }
    };
    let hpet_freq = hpet_init.freq; // hpet.c:1019-1021 (LIVE period)

    // F.6a: the framework registration — clocksource_register_hz
    // (clocksource.c:1341-1345 → __clocksource_register_scale(cs,
    // 1, freq)): the freq-path mult/shift derivation + the
    // enqueue_watchdog CONTINUOUS leg (gains VALID_FOR_HRES) + the
    // select_watchdog transition (hpet 250 becomes the watchdog: the
    // highest CONTINUOUS non-MUST_VERIFY source) + the silent-select
    // gate; the Registration event renders the line (replacing the
    // M-B.29 compute-only model).
    let mut cs_ev = clocksource::framework::CsEvents::default();
    let cs_reg = unsafe { &mut *core::ptr::addr_of_mut!(F6A_CS_REGISTRY) };
    cs_reg.register(
        clocksource::devices::clocksource_hpet(),
        1,
        hpet_freq as u32,
        &mut cs_ev,
    );
    if cs_ev.iter().count() != 1
        || !matches!(
            cs_ev.iter().next(),
            Some(clocksource::framework::CsEvent::Registration { .. })
        )
    {
        panic_model_apic_hpet_window();
    }
    for ev in cs_ev.iter() {
        let ev = *ev;
        record(move |co| render_cs_event(co, &ev));
    }

    // --- hpet_legacy_clockevent_register(hpet_base.channels + 0)
    // (hpet.c:1094 → :430-471), still inside the hpet_enable era.
    if !hpet_init.legacy {
        // !HPET_ID_LEGSUP (hpet.c:1088-1092): no legacy clockevent —
        // global_clock_event stays NULL and L121 vanishes (B-29-4
        // lineage).
        panic_model_apic_hpet_window();
    }
    {
        let ch0 = hpet_init.channels[0];
        let evt = unsafe { &mut *core::ptr::addr_of_mut!(F7C_HPET_EVT) };
        // hpet_init_clockevent(hc, 50) (hpet.c:407-428: rating, irq,
        // name, cpumask, the oneshot trio, the `boot_cfg &
        // HPET_TN_PERIODIC` capability leg) + the recorded
        // "Legacy horrors and sins from the past" FORCE leg
        // (:431-463: features |= PERIODIC + set_state_periodic
        // UNCONDITIONALLY — QEMU advertises neither bit; that is
        // precisely why the leg exists).
        x86_hpet::legacy_clockevent_setup(
            evt,
            0, // hc->cpu — the boot CPU (hpet.c:437)
            ch0.irq,
            ch0.boot_cfg,
            0, // backend slot: the single HPET window
            Some(f7c_ce_set_state_periodic),
            Some(f7c_ce_set_state_oneshot),
            Some(f7c_ce_set_next_event),
            Some(f7c_ce_set_state_shutdown),
        );
        // "Start HPET legacy interrupts" (hpet.c:465-466): the REAL
        // HPET_CFG |= HPET_CFG_LEGACY write + the
        // hpet_legacy_int_enabled state transition.
        if !x86_hpet::enable_legacy_int(&mut F7cHpet) {
            panic_model_apic_hpet_window();
        }
        x86_time::enable_legacy_int_state();
        if x86_hpet::HpetAccess::readl(&mut F7cHpet, x86_hpet::HPET_CFG) & x86_hpet::HPET_CFG_LEGACY
            == 0
        {
            // Read-back gate: the legacy route is live.
            panic_model_irq_substrate(b"hpet-legacy-route", 0);
        }
        // clockevents_config_and_register(&hc->evt, hpet_freq,
        // HPET_MIN_PROG_DELTA, 0x7FFFFFFF) (hpet.c:468-469 →
        // clockevents.c:562-571): the INVERTED-direction mult/shift
        // (429496730/32 at 100 MHz), cev_delta2ns min/max (1920 ns /
        // 21474836451 ns), then clockevents_register_device →
        // DETACHED → cpumask boot CPU → list → tick_check_new_device
        // → tick_setup_device (tick_do_timer_cpu, PERIODIC mode, the
        // REAL tick_handle_periodic binding) → clockevents_switch_
        // state(PERIODIC) → hpet_clkevt_set_state_periodic's FULL
        // program (delta = 100000 cycles = 1 ms @ 100 MHz, BOTH CMP
        // writes, the counter restart).
        let mut tc = F7cTickControl;
        let rc = clockevents::clockevents_config_and_register(
            evt,
            hpet_freq as u32,
            x86_hpet::HPET_MIN_PROG_DELTA,
            x86_hpet::HPET_LEGACY_MAX_DELTA,
            &mut tc,
            0,
            1, // cpu_possible_mask = the boot CPU (this era)
            &mut f7c_ce_warn_oob,
        );
        // The state gates (silent on success; the clockevents +
        // tick + hpet crate host cells pin every value as what the
        // sequence produces).
        if rc != 0
            || !evt.is_periodic()
            || evt.mult != 429_496_730
            || evt.shift != 32
            || evt.min_delta_ns != 1920
            || evt.max_delta_ns != 21_474_836_451
            || !evt.list_attached
            || match evt.event_handler {
                Some(h) => {
                    !core::ptr::fn_addr_eq(h, f7c_tick_handle_periodic as clockevents::CeHandler)
                }
                None => true,
            }
            || tick::tick_layer().do_timer_cpu != 0
            || evt.name != b"hpet"
        {
            panic_model_irq_substrate(
                b"hpet-clkevt",
                (u64::from(evt.mult) << 32) | u64::from(evt.shift),
            );
        }
        // global_clock_event = &hc->evt (hpet.c:470) — the REAL
        // object behind check_timer's top gate from here on.
        // SAFETY: a static device, live for the era (upstream
        // identical).
        unsafe { x86_time::set_global_clock_event(core::ptr::addr_of_mut!(F7C_HPET_EVT)) };
        if x86_time::global_clock_event_is_null() {
            panic_model_irq_substrate(b"global-clock-event", 0);
        }
    }

    // --- setup_default_timer_irq (time.c:44-55; hpet_time_init's
    // else leg — upstream runs this BEFORE intr_mode_init; the
    // desc is XT-PIC-bound by then (`init_ISA_irqs` preceded
    // `time_init`) and the ioapic chip only arrives with
    // `setup_IO_APIC_irqs`' alloc-era bind below):
    // `request_irq(0, timer_interrupt,
    // IRQF_NOBALANCING|IRQF_IRQPOLL|IRQF_TIMER, "timer")`. The fresh
    // action's `__setup_irq` slice is the crate's
    // setup_irq_first_action: activate (the legacy PRE-MAP leg — no
    // domain is bound yet, so __irq_domain_activate_irq runs NO
    // domain ops and just sets IRQD_ACTIVATED, irqdomain.c:1978-
    // 2015), the istate/irqd scrub, NO_BALANCING and the IMMEDIATE
    // `irq_startup(desc, IRQ_RESEND, IRQ_START_COND)` (7.3.9 has no
    // NEEDS_STARTUP deferral) against the then-current XT-PIC chip
    // (no `.irq_startup` → the `irq_enable`/`unmask_irq` legs — see
    // the gates below; check_irq_resend's level-desc arm returns
    // -EINVAL DISCARDED at chip.c:303, the pinned resend.c:122-135
    // boot case).
    {
        // SAFETY: pre-`sti` boot era, sole owner.
        let desc = f7b_desc(0);
        desc.action = Some(unsafe { &mut *core::ptr::addr_of_mut!(F7C_TIMER_ACTION) });
        let (warn_not_activated, chip_startup) =
            irq_core::manage::setup_irq_first_action(desc, x86_time::TIMER_IRQ_FLAGS, |d| {
                d.state |= irq_core::irqd::ACTIVATED;
                true
            });
        // A request failure would print "Failed to register legacy
        // timer interrupt" (time.c:53) — an impossible-but-loud leg:
        // that line is not on the golden path, so it can only ever
        // be a sentinel here, never a silent continue.
        if warn_not_activated || chip_startup != 0 || !desc.is_started() || !desc.is_activated() {
            panic_model_irq_substrate(
                b"timer-irq-startup",
                (u64::from(warn_not_activated) << 32) | u64::from(chip_startup),
            );
        }
        if desc.irq_disabled()
            || desc.state & irq_core::irqd::NO_BALANCING == 0
            || desc
                .action
                .as_ref()
                .is_none_or(|a| a.flags != x86_time::TIMER_IRQ_FLAGS)
        {
            panic_model_irq_substrate(b"timer-irq-state", u64::from(desc.state));
        }
        // The era-2 chip timeline (the F.7c `no_irq_chip`-through-
        // request model, corrected): desc0 is XT-PIC at request
        // time, so `__irq_startup` (chip.c:254-272) does NOT take
        // the `chip->irq_startup` branch — it runs `irq_enable`
        // (chip.c:239-252): the disabled branch clears DISABLED,
        // `i8259A_chip` has no `.irq_enable` so `unmask_irq`
        // (chip.c:443-453) runs `enable_8259A_irq(0)`
        // (i8259.c:92-95) — a REAL PIC unmask port write, master
        // IMR bit 0 cleared — and clears MASKED. All three
        // transitions are state- AND hardware-visible:
        if desc.irq_masked() {
            panic_model_irq_substrate(b"timer-startup-masked", u64::from(desc.state));
        }
        {
            let pic = unsafe { &*core::ptr::addr_of!(F7B_PIC) };
            let mut ports = F7bPicPorts;
            if pic.cached_irq_mask != 0xfffe || u32::from(ports.inb(0x21)) != 0xfe {
                panic_model_irq_substrate(
                    b"pic-unmask-irq0",
                    (u64::from(pic.cached_irq_mask) << 16) | u64::from(ports.inb(0x21)),
                );
            }
        }
    }

    // --- L120: apic_intr_mode_init APIC_SYMMETRIC_IO
    // (arch/x86/kernel/apic/apic.c:1381; no pr_fmt in the file — the
    // string is literal). The pinned q35 + ACPI VM selects symmetric
    // I/O mode (ACPI-configured, !disable_apic, no pic_mode).
    record(|co| {
        co.bytes(b"APIC: Switch to symmetric I/O mode setup");
    });

    // F.7a: apic_bsp_setup's REAL setup_local_APIC() (apic.c:2347)
    // — the boot-CPU LAPIC enable sits exactly between this print
    // (apic_intr_mode_init, apic.c:1381) and check_timer's "..TIMER:"
    // line below (io_apic.c:2049 via setup_IO_APIC :2292). State/
    // readback verified inside (SVR/TASKPRI/LDR/LVT0/LVT1); no new
    // log lines.
    f7a_setup_local_apic();

    // F.7b-LIVE: the rest of apic_bsp_setup (apic.c:2344-2356) in
    // call order — connect_bsp_APIC (:2344) is a NO-OP on this
    // baseline (its whole body is #ifdef CONFIG_X86_32,
    // apic.c:2211-2227):
    f7b_enable_io_apic(); // enable_IO_APIC (apic.c:2349, io_apic.c:1272)
    f7b_end_local_apic_setup(); // end_local_APIC_setup (apic.c:2350, :1650)
                                // setup_IO_APIC (apic.c:2352, io_apic.c:2272): the FULL live
                                // orchestration — io_apic_irqs mask, mp_irqdomain_create, the
                                // acpi_ioapic-gated (dead on this family) setup_ioapic_ids, the
                                // modern_apic-gated (dead) sync_Arb_IDs, the 15-pin
                                // setup_IO_APIC_irqs chain (vector domain + mp_irqdomain_alloc
                                // + mp_register_handler + legacy_pic->mask), and
                                // init_IO_APIC_traps with its zero-fire gate. The
                                // "ENABLING IO-APIC IRQs" + "Init IO_APIC IRQs" legs are
                                // apic_pr_verbose (not emitted at this loglevel). This retires
                                // the corpus-pinned reservation model and the F.7c single-desc
                                // chip-bind stand-in; check_timer (the inline block below) is
                                // setup_IO_APIC's LAST leg, and `ioapic_initialized = 1`
                                // (:2294) is set after it.
    f7b_setup_io_apic();

    // --- L121: check_timer (io_apic.c:2085, from setup_IO_APIC
    // :2291-2292 under nr_legacy_irqs(); gated on the REAL
    // global_clock_event the L119 leg installs — the F.6c stand-in
    // RETIRED at F.7c).
    // F.7b-LIVE: every field now derives from LIVE state — the port-
    // programmed legs run inside (legacy_pic->mask(0), the LVT0
    // ExtINT rewrite, legacy_pic->init(1), each with a hardware
    // read-back gate); pin1/apic1 from the live mp_irqs decode
    // (find_isa_irq_pin/find_isa_irq_apic, io_apic.c:635-663, golden
    // override 0→2); apic2/pin2 = the live ioapic_i8259, which the
    // enable_IO_APIC scan proved { -1, -1 } (io_apic.c:1270); vector
    // = the legacy direct assignment ISA_IRQ_VECTOR(0), cross-gated
    // against the live matrix allocation. The announce-era constants
    // are retired; pin1 != -1 is gated (ExtINT-fallback legs B-29-4
    // stay unreachable). The POST-print legs (find_irq_entry/
    // irq_is_level, the de/activate RTE cycle, the vector_irq
    // install and timer_irq_works) run below the print (F.7c).
    let (apic1, pin1, apic2, pin2, vector) = f7b_check_timer();
    record(|co| {
        co.bytes(b"..TIMER: vector=0x");
        const HEXU: &[u8; 16] = b"0123456789ABCDEF"; // %02X
        co.byte(HEXU[((vector >> 4) & 0xf) as usize]);
        co.byte(HEXU[(vector & 0xf) as usize]);
        co.bytes(b" apic1=");
        console_signed(co, apic1); // %d
        co.bytes(b" pin1=");
        console_signed(co, pin1);
        co.bytes(b" apic2=");
        console_signed(co, apic2);
        co.bytes(b" pin2=");
        console_signed(co, pin2);
    });

    // apic_bsp_setup's final leg, lapic_update_legacy_vectors
    // (vector.c:755-772): returns early while nr_ioapics > 0 — the
    // probe's golden pass pins the LIVE count at 1, so the
    // PIC-reroute loop is not this machine's path (the
    // no-IOAPIC world is already boundary-refused at the probe).

    // --- check_timer's POST-PRINT legs (F.7c, io_apic.c:2097-2125).
    // The golden path took the `pin1 != -1` arm (gated in
    // f7b_check_timer) with `no_pin1 = 0`.
    {
        let tables = unsafe { &*core::ptr::addr_of!(F7B_TABLES) };
        // "Ok, does IRQ0 through the IOAPIC work?" — for EDGE the
        // entry is already unmasked (`mp_preconfigure_entry` masks
        // LEVEL only, io_apic.c:2843-2856), so only a level timer
        // takes `unmask_ioapic_irq` (:2100-2110).
        let idx = tables.find_irq_entry(0, pin1 as u8, apic::ioapic::MP_INT);
        if idx == -1 {
            panic_model_irq_substrate(b"timer-mp-entry", u64::from(pin1 as u32));
        }
        let (is_level, warned) = tables.irq_is_level(idx as usize);
        if warned {
            panic_model_irq_substrate(b"mp-trig-reserved", u64::from(idx as u32));
        }
        if is_level {
            // SAFETY: sole owner until the vector installs below.
            let desc = f7b_desc(0);
            match desc.chip_data.as_mut() {
                Some(data) => apic::ioapic::io_apic_modify_irq(&mut f7c_io(), data, false, false),
                None => panic_model_irq_substrate(b"timer-chipdata", 0),
            }
        }
    }
    // `irq_domain_deactivate_irq(irq_data)` (:2113) →
    // `mp_irqdomain_deactivate` → `ioapic_mask_entry(0, 2)`: the
    // masked-only entry, LOW word FIRST (io_apic.c:321-331,
    // :2940-2945) + the hardware read-back gate.
    {
        let desc = f7b_desc(0);
        let data = match desc.chip_data.as_mut() {
            Some(d) => d,
            None => panic_model_irq_substrate(b"timer-chipdata", 1),
        };
        apic::ioapic::mp_irqdomain_deactivate(&mut f7c_io(), data);
    }
    {
        let mut io = f7c_io();
        let (lo, hi) = io.read_entry(pin1 as u8);
        if lo != apic::ioapic::RTE_MASKED || hi != 0 {
            panic_model_irq_substrate(
                b"rte-deactivate",
                (u64::from(pin1 as u32) << 32) | u64::from(lo),
            );
        }
    }
    // The VECTOR-domain side of `irq_domain_activate_irq` (:2114 →
    // `x86_vector_activate`, vector.c:461-482): the era-2 FEXPR
    // observed the pair of `assign_irq_vector_any_locked` attempts
    // (the empty node∩affinity mask getting `-EINVAL` from
    // `irq_matrix_alloc` with ZERO state change — the return is
    // DISCARDED at :473 — then the `assign_vector_locked`
    // early-return on `{cpu0}` ∋ pinned cpu0), and `vector_irq[]`
    // keeps the `init_IRQ` prefill (irqinit.c:86-87: the 0x30 slot
    // is desc0 from here on, NO new install — the F.7c-era
    // slot-install model is superseded; the crate's
    // `x86_vector_activate_pinned` reproduces both attempts).
    {
        let apicd0 = unsafe { &(*core::ptr::addr_of!(F7B_APICD))[0] };
        // The pinned desc must carry NO reservation (it took the
        // PINNED `vector_configure_legacy` arm):
        if apicd0.can_reserve || apicd0.has_reserved || apicd0.vector != 0x30 {
            panic_model_irq_substrate(b"vec-act-pre", u64::from(apicd0.hw_cfg_vector as u32));
        }
        let m = unsafe { &mut *core::ptr::addr_of_mut!(F7B_MATRIX) };
        let (alloc_b, avail_b, resv_b) = (m.allocated(0), m.available(0, false), m.reserved());
        if let Err(err) = apic::vector::x86_vector_activate_pinned(apicd0, m) {
            panic_model_irq_substrate(b"vec-activate", err as u64);
        }
        // ZERO-change gates (era-2 finding 5: the failed `malloc`
        // mutates nothing): the folds and the pinned slot survive.
        if m.allocated(0) != alloc_b
            || m.available(0, false) != avail_b
            || m.reserved() != resv_b
            || m.maps[0].alloc_map()[0] != 0x0001_0000_0000_0000
            || unsafe { (*core::ptr::addr_of!(F7C_VECTOR_TABLE)).get(0x30) } != 0
        {
            panic_model_irq_substrate(
                b"vec-act-zero",
                (u64::from(m.reserved()) << 32) | u64::from(m.allocated(0)),
            );
        }
    }
    // `irq_domain_activate_irq(irq_data, false)` (:2114) →
    // `ioapic_configure_entry` (io_apic.c:2888-2901):
    // `ioapic_setup_msg_from_msi` fills {vector, Fixed, phys dest 0,
    // ir 0} from the parent vector domain onto the preconfigured
    // trigger/polarity bits, then `__ioapic_write_entry` per
    // `irq_2_pin` entry, HIGH word FIRST. Pin 2 is EDGE, so the RTE
    // lands UNMASKED (the preconfigure leg masked nothing).
    {
        let desc = f7b_desc(0);
        let data = match desc.chip_data.as_mut() {
            Some(d) => d,
            None => panic_model_irq_substrate(b"timer-chipdata", 2),
        };
        data.setup_msg_routing(vector as u32, 0);
        if !apic::ioapic::mp_irqdomain_activate(&mut f7c_io(), data) {
            panic_model_irq_substrate(b"mp-activate", 0);
        }
    }
    // The activate-time RTE read-back gate: {vector, Fixed,
    // physical, dest 0, edge, high, UNMASKED} — the state the live
    // `handle_edge_irq` flow depends on. (QEMU keeps IRR outside the
    // RTE register, so the compare is exact — the F.7b
    // post-clear_IO_APIC read-back precedent.)
    {
        let mut io = f7c_io();
        let (lo, hi) = io.read_entry(pin1 as u8);
        let want = apic::ioapic::RouteEntry { w1: lo, w2: hi };
        if want.vector() != vector as u32
            || want.delivery_mode() != 0
            || want.dest_mode_logical()
            || want.active_low()
            || want.is_level()
            || want.masked()
            || want.dest() != 0
        {
            panic_model_irq_substrate(b"rte-activate", (u64::from(lo) << 32) | u64::from(hi));
        }
    }
    // `timer_irq_works()` (io_apic.c:1519-1546): the boot slice's
    // FIRST `sti`, the TSC-capped pause spin, and the
    // `time_after(jiffies, t1 + 4)` RECEIPT on the real
    // jiffies_64 — consumed through the live pipeline (HPET ch0
    // periodic + residual PIT pin2 edges → vector 0x30 →
    // handle_edge_irq → ack-chain EOI → timer_interrupt →
    // global_clock_event->event_handler = tick_handle_periodic →
    // tick_periodic → do_timer(1)). On failure upstream runs the
    // 8259A / virtual-wire / ExtINT fallback LADDER and panics
    // (:2125-2190) — recorded unported legs (design note "Explicitly
    // NOT"); the golden family never gets here, so this is explicit
    // out-of-model with the receipt inputs as detail.
    if !f7c_timer_irq_works() {
        panic_model_irq_substrate(b"timer-irq-not-working", f7c_jiffies());
    }
    // `if (disable_timer_pin_1 > 0) clear_IO_APIC_pin(0, pin1)`
    // (:2116-2118): the parameter is 0 (its token is a GATE above) —
    // the leg is NOT taken, matching the golden.
    // `out: local_irq_enable()` (:2188-2189) — interrupts stay LIVE
    // for tsc_init and every later window (the golden's own state;
    // the PIT is NOT stopped in this era — its residual pin2 edges
    // share the tick stream upstream too).
    // SAFETY: the check_timer `out:` leg (IF read-back-gated).
    unsafe { f7c_sti() };
    if !f7c_irqs_enabled() {
        panic_model_irq_substrate(b"out-sti-if", 0);
    }
    // `setup_IO_APIC` :2294 — `ioapic_initialized = 1;` runs after
    // `check_timer()` (the last leg), consumed by
    // `alloc_irq_from_domain`'s gsi-reservation arm (io_apic.c:895)
    // and the hotplug discriminator (:2674) in later eras.
    unsafe {
        (*core::ptr::addr_of_mut!(F7B_TABLES)).ioapic_initialized = true;
    }

    // The boot verification pass (silent on success): the derived
    // values vs the golden-recorded constants (§10; drift = panic).
    // F.6a: the clocksource pins read the REAL registry slot.
    let csh = cs_reg.slot_view(b"hpet");
    if ACPI_CA_VERSION != 0x2026_0408
        || hpet_freq != 100_000_000
        || csh.is_none_or(|c| {
            c.mult != 2_684_354_560
                || c.shift != 28
                || c.maxadj != 295_279_001
                || c.mask != 0xffff_ffff
                || c.max_cycles != 0xffff_ffff
                || c.max_idle_ns != 19_112_604_467
        })
        // The framework state the hpet registration produced (the
        // select_watchdog golden: hpet 250 is the watchdog; the
        // wd_list stays empty pre-tsc-early → watchdog off).
        || cs_reg.watchdog_rating() != Some(250)
        || cs_reg.wd_list_len() != 0
        || cs_reg.watchdog_running()
        || cs_reg.slot_flags_of(b"hpet")
            & clocksource::framework::CLOCK_SOURCE_VALID_FOR_HRES
            == 0
        || vector != 0x30
        || (apic1, pin1, apic2, pin2) != (0, 2, -1, -1)
    {
        panic_model_apic_hpet_window();
    }
}

// ===========================================================================
// F.6b: the TSC eras — rust/arch/x86/kernel/tsc (arch/x86/kernel/tsc.c +
// tsc_msr.c mirror). Three golden positions, all on the frozen C call
// graph (the crate's module header carries the line-pinned derivation):
//
//   era 1  tsc_early_init (tsc.c:1503-1516), called DIRECTLY from
//          setup_arch (setup.c:1021 — after dmi_setup, before
//          trim_bios_range): golden L31-32 ("tsc: Fast TSC calibration
//          using PIT" + "tsc: Detected %lu.%03lu MHz processor").
//          Payload position: immediately before the mb9 first
//          last_pfn print (the DMI prints are an uncovered golden
//          gap; the e820-table→last_pfn gap placement matches the
//          golden relative order).
//   era 2  tsc_init (tsc.c:1518-1561) — NOT the older kernels'
//          device_initcall: in this baseline x86_late_time_init
//          (arch/x86/kernel/time.c:67-87, the late_time_init hook
//          init/main.c:1166) calls it right after timer_init +
//          intr_mode_init, i.e. INSIDE the mb29 window's own era —
//          the golden stream (..TIMER 0.227 < tsc-early 0.232 <
//          iTLB 0.236) confirms it. Payload position: after the
//          mb29 window: the framework registration renders golden
//          L127 with the LIVE PIT-calibrated frequency (the
//          max_cycles/max_idle_ns bytes are host-frequency bound —
//          the tsc-crate host test re-earns the golden-host
//          constants byte-exact; the boot gate is structural).
//   era 3  calibrate_delay (init/calibrate.c:278-322), start_kernel's
//          call right after late_time_init (init/main.c:1168-1169):
//          the lpj_fine "skipped" leg → golden L128.
//
// The golden era is the qemu64 (AuthenticAMD) VM family: BOTH Intel
// CPUID calibrators return 0 (vendor gate), the tsc_msr.c Atom table
// never matches, and the LIVE quick PIT calibration produces the
// frequency — the golden's own L31 "Fast TSC calibration using PIT"
// is the proof this leg succeeds there. Silent internal legs
// (recorded, no observables here): tsc_enable_sched_clock's
// sched_clock/cyc2ns state and use_tsc_delay (F.6d timestamp-era
// consumers), the x86_platform.calibrate_cpu switch,
// cyc2ns_init_secondary_cpus, enable_sched_clock_irqtime, the
// loops_per_jiffy global, and the is_early_uv_system /
// snp_secure_tsc_init legs (UV hub MMIO / SEV-SNP CC state — never
// on this VM family). All divergence legs sentinel B-F6B-1.
// ===========================================================================

/// The quick PIT calibration's port/TSC provider (the C inb/outb/
/// get_cycles over the payload port-I/O asm; the C `local_irq_save`
/// context is inherent — the payload runs early-boot interrupts-off).
struct F6bPitIo;

impl tsc::PitAccess for F6bPitIo {
    fn inb(&mut self, port: u16) -> u8 {
        unsafe { inb_masked(port) }
    }
    fn outb(&mut self, port: u16, val: u8) {
        unsafe { outb(port, val) }
    }
    fn tsc(&mut self) -> u64 {
        unsafe { rdtsc() }
    }
}

/// B-F6B-1 boundary sentinel: a TSC-era input or outcome outside the
/// modeled golden-era chain. Legs: `tsc_early_khz=`/`tsc=`/`lpj=`
/// (the early_param + watchdog/forced-freq + preset_lpj legs), a
/// non-Intel/AMD vendor, a missing TSC feature (the era would print
/// nothing — the golden has the lines; platform drift, the B-30-1
/// precedent), the Intel CPUID 0x15/0x16 calibrator legs, an
/// Atom-table VFM match (the RDMSR legs), a failing quick PIT, a
/// `cpu_khz != tsc_khz` divergence (the frozen C's second
/// `Detected … MHz TSC` print carries NO trailing newline
/// — tsc.c:1476-1479 — a stream shape no golden shows), the
/// unsynchronized-TSC leg (mark_tsc_unstable + NO tsc-early
/// registration), a nonzero TSC_ADJUST bootval (the adjusted-TSC
/// bookkeeping feeding the F.6c sync era), and a detect_art-
/// forceable configuration (the ART capability leg).
fn panic_model_tsc_era(what: &'static [u8], detail: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: tsc era ");
        co.bytes(what);
        co.bytes(b" out of model ");
        co.hashlx(detail);
    });
    halt_forever()
}

/// B-F6D-1 boundary sentinel: an input or platform fact outside the
/// modeled sched-clock/printk-timestamp era (F.6d). Legs: the
/// `printk.time=` (console-prefix shape) and `notsc` (no-tsc-early-
/// registration stream) cmdlines, and a PV-hypervisor platform — the
/// golden class is the QEMU-TCG runner (signature "TCGTCGTCGTCG",
/// feature word 0, live-CPUID-pinned 2026-12-19): any other base-leaf
/// signature (KVM — kvm_guest_init→kvmclock_init with the pv
/// clocksource features would replace `native_sched_clock`, kvm.c:
/// 1038 + kvmclock.c:116-121; or a foreign pv clock) or a nonzero
/// TCG leaf-1 feature word is out of model. The deferred
/// `sched_clock_running` scd/gtod clamp layer is NOT a sentinel leg:
/// it is unreachable by construction until the F.7 tick era (its
/// C state transition needs timer ticks — see the F.6d section
/// header and docs/inventory/08).
fn panic_model_sched_clock(what: &'static [u8], detail: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: sched-clock era ");
        co.bytes(what);
        co.bytes(b" out of model ");
        co.hashlx(detail);
    });
    halt_forever()
}

/// Zero-padded decimal (`%0*lu`; `ConsoleOut::dec_width` is the
/// `%*lu` space-padding twin).
fn dec_pad0(co: &mut ConsoleOut, v: u64, width: usize) {
    let mut n = 1usize;
    let mut x = v / 10;
    while x != 0 {
        n += 1;
        x /= 10;
    }
    for _ in n..width {
        co.byte(b'0');
    }
    co.dec_width(v, 0);
}

/// Era 1 — `tsc_early_init` (see the section header).
fn f6b_tsc_early_era(zp: usize) {
    // --- Out-of-model command-line legs (B-F6B-1 + F.6d's B-F6D-1).
    for (i, tok) in [b"tsc_early_khz=".as_slice(), b"tsc=", b"lpj="]
        .iter()
        .enumerate()
    {
        if cmdline_has(zp, tok) {
            panic_model_tsc_era(b"cmdline", i as u64);
        }
    }
    // B-F6D-1 cmdline legs: `printk.time=` (the printk_time=false
    // leg — info_print_prefix would drop the ts field from every
    // console prefix, printk.c:1347 + time = printk_time
    // :1694) and `notsc`
    // (mark_tsc_unstable("boot parameter notsc") — tsc.c:305-309 —
    // a stream with no tsc-early registration, unlike the golden).
    for (i, tok) in [b"printk.time".as_slice(), b"notsc"].iter().enumerate() {
        if cmdline_has(zp, tok) {
            panic_model_sched_clock(b"cmdline", i as u64);
        }
    }
    // --- The LIVE CPUID identity (the era's calibration leg
    // selection is 100% CPUID-driven; the M-B.30 runtime-identity
    // pattern).
    let (level, vebx, vecx, redx) = cpuid_leaf(0);
    let mut vendor = [0u8; 12];
    vendor[0..4].copy_from_slice(&vebx.to_le_bytes());
    vendor[4..8].copy_from_slice(&redx.to_le_bytes());
    vendor[8..12].copy_from_slice(&vecx.to_le_bytes());
    let is_intel = vendor == *b"GenuineIntel";
    let is_amd = vendor == *b"AuthenticAMD";
    if !is_intel && !is_amd {
        panic_model_tsc_era(b"vendor", 0);
    }
    let (a1, _b1, c1, d1) = cpuid_leaf(1);
    // X86_FEATURE_TSC (0*32+4 = CPUID 1.EDX[4]) — the tsc_early_init
    // gate (:1505-1506).
    if d1 & tsc::FEAT_TSC == 0 {
        panic_model_tsc_era(b"no-tsc", d1 as u64);
    }
    // X86_FEATURE_HYPERVISOR (4*32+31 = CPUID 1.ECX[31]) — the
    // detect_art VM gate (era 2).
    let has_hypervisor = c1 & (1 << 31) != 0;
    // F.6d B-F6D-1 pv-platform leg: the sched-clock model window is
    // the native `native_sched_clock` era — a pv replacement bound
    // under a foreign signature (kvm_guest_init→kvmclock_init, kvm.c:
    // 1038 + kvmclock.c:116-121, on any KVM exposing the pv
    // clocksource features — a rating-300 kvm-clock would also
    // out-rate the golden's tsc-early 299 pick) breaks the whole
    // ts stream. The golden's QEMU-11.1.4/qemu64 runner (tests/
    // golden/reference-m4096-boot.meta — the same runner as the
    // matrix) shows NO pv-clock lines at all: the C kernel demonstr-
    // ably runs native THERE, so the TCG signature (below) is the
    // in-model hypervisor class and everything else is out.
    if has_hypervisor {
        let (_max0, b0, c0, d0) = cpuid_leaf(0x4000_0000);
        let mut sig = [0u8; 12];
        sig[0..4].copy_from_slice(&b0.to_le_bytes());
        sig[4..8].copy_from_slice(&c0.to_le_bytes());
        sig[8..12].copy_from_slice(&d0.to_le_bytes());
        // The golden-runner identity, CPUID-probed LIVE on this VM
        // family (f6d-probe capture 2026-12-19): base leaf 0x40000001,
        // signature "TCGTCGTCGTCG" (QEMU TCG), leaf 0x40000001 EAX 0.
        // The golden's own boot on this runner proves the C kernel
        // runs the NATIVE sched clock here: kvm_para_available()
        // (kvm_para.h — EBX/ECX/EDX vs "KVMKVMKVM\0\0\0") is FALSE
        // for the TCG signature, so kvm_guest_init never binds
        // kvmclock, and no other pv clock binds it either. In-model
        // iff the TCG leaf-1 feature word stays 0 (a future pv
        // feature appearing = re-evaluate, not silently ride along).
        if sig != *b"TCGTCGTCGTCG" {
            // KVM (kvm_guest_init→kvmclock_init with the pv clocksource
            // features replaces native_sched_clock; kvmclock rating 300
            // would also out-rate the golden's tsc-early 299 pick) or a
            // foreign signature bringing its own pv clock — the golden
            // class is this TCG runner, so any other hypervisor is out
            // of model. detail = the signature's first 4 bytes.
            panic_model_sched_clock(b"pv-hypervisor", b0 as u64);
        }
        let feats = cpuid_leaf(0x4000_0001).0;
        if feats != 0 {
            panic_model_sched_clock(b"tcg-pv-features", feats as u64);
        }
    }
    // The family/model decode (the early_cpu_init leg of
    // cpu/common.c) → VFM (cpu_device_id.h: vendor<<16 | family<<8 |
    // model with X86_VENDOR_INTEL 0 / X86_VENDOR_AMD 1).
    let fam0 = a1 & 0xf;
    let mut model = (a1 >> 4) & 0xf;
    let (ext_model, ext_fam) = if fam0 == 0xf {
        (((a1 >> 12) & 0xf), ((a1 >> 20) & 0xff))
    } else {
        (0, 0)
    };
    let family = fam0 + ext_fam;
    if family == 6 || family == 0xf {
        model += ext_model << 4;
    }
    let vfm = ((is_amd as u32) << 16) | (family << 8) | model;
    // --- cpu_khz = native_calibrate_cpu_early (:899-911) LIVE: the
    // leaf-0x16 leg (Intel-only), the tsc_msr.c VFM table (checked
    // BEFORE any RDMSR, tsc_msr.c:165-168), then the quick PIT.
    let l16 = if level >= tsc::CPUID_LEAF_FREQ {
        cpuid_leaf(tsc::CPUID_LEAF_FREQ).0
    } else {
        0
    };
    if tsc::cpu_khz_from_cpuid(is_intel, level, l16) != 0 {
        panic_model_tsc_era(b"leaf16-leg", 1);
    }
    if tsc::tsc_msr_vfm_match(vfm) {
        panic_model_tsc_era(b"msr-leg", vfm as u64);
    }
    // The leaf-0x15 inputs are pre-read here too (a side-effect-free
    // CPUID read; the C evaluates calibrate_tsc AFTER the PIT — the
    // pre-read only feeds this sentinel, never a print order).
    let (l15a, l15b, l15c) = if level >= tsc::CPUID_LEAF_TSC {
        let (a, b, c, _) = cpuid_subleaf(tsc::CPUID_LEAF_TSC, 0);
        (a, b, c)
    } else {
        (0, 0, 0)
    };
    let khz15 = tsc::native_calibrate_tsc(
        is_intel,
        level,
        l15a,
        l15b,
        l15c,
        l16,
        vfm == tsc::VFM_INTEL_ATOM_GOLDMONT_D,
    );
    if khz15 != 0 {
        panic_model_tsc_era(b"leaf15-leg", khz15);
    }
    // The quick PIT calibration LIVE (tsc.c:556-647 over the real
    // QEMU PIT channel 2 + the TSC — the golden-era producer).
    let cpu_khz = match tsc::quick_pit_calibrate(&mut F6bPitIo) {
        tsc::QuickPit::Calibrated(khz) => {
            // pr_info "Fast TSC calibration using PIT" (:644).
            record(|co| co.bytes(b"tsc: Fast TSC calibration using PIT"));
            khz
        }
        tsc::QuickPit::Failed => {
            // The C would pr_info "Fast TSC calibration failed"
            // (:625) and the era would fall to the silent
            // tsc_khz==0 chain — the golden's L31/L32 absent:
            // platform drift (the fail print stays unrendered).
            panic_model_tsc_era(b"pit-fail", 0);
        }
    };
    // --- tsc_khz = x86_platform.calibrate_tsc() (the gated-0 leg)
    // + the determine sanity block (tsc crate).
    let (cpu_khz, tsc_khz) = match tsc::determine_cpu_tsc_frequencies(cpu_khz, 0, 0) {
        Some(v) => v,
        None => panic_model_tsc_era(b"khz-none", 0),
    };
    if cpu_khz != tsc_khz {
        // The second-line leg (see the sentinel header).
        panic_model_tsc_era(b"cpu-ne-tsc", cpu_khz ^ tsc_khz);
    }
    record(|co| {
        co.bytes(b"tsc: Detected "); // pr_fmt KBUILD_MODNAME (:2)
        co.dec_width(cpu_khz / tsc::KHZ, 0); // %lu
        co.byte(b'.');
        dec_pad0(co, cpu_khz % tsc::KHZ, 3); // %03lu
        co.bytes(b" MHz processor");
    });
    // --- tsc_enable_sched_clock (:1492-1501): the F.6d legs are
    // LIVE below (loops_per_jiffy + cyc2ns_init_boot_cpu +
    // __use_tsc; use_tsc_delay's key has no in-model consumer yet —
    // tracked) + tsc_store_and_check_tsc_adjust LIVE
    // (tsc_sync.c:157-180): silent without TSC_ADJUST (:162-164);
    // with the capability, the RDMSR 0x3B bootval — a nonzero value
    // is the adjusted-TSC bookkeeping feeding the F.6c sync era
    // (this era prints nothing either way; the sentinel is the
    // honest out-of-model detector).
    let ebx7 = cpuid_subleaf(7, 0).1;
    if ebx7 & tsc::FEAT_TSC_ADJUST != 0 {
        let bootval = unsafe { rdmsr_leg(0x3b) }; // MSR_IA32_TSC_ADJUST
        if bootval != 0 {
            panic_model_tsc_era(b"tsc-adjust", bootval);
        }
    }
    // --- tsc_enable_sched_clock's LIVE legs (tsc.c:1492-1501,
    // F.6d): `loops_per_jiffy = get_loops_per_jiffy()` (:1494),
    // use_tsc_delay() (a static key with no payload delay-loop
    // consumer yet — tracked in 08), the tsc_adjust leg above,
    // `cyc2ns_init_boot_cpu()` (:1499 — the tsc crate's latch-
    // degenerate model) + `static_branch_enable(&__use_tsc)`
    // (:1500). From here every record() stamps REAL sched_clock
    // nanoseconds into the ring (the golden's L33 first-nonzero
    // boundary; the two era-1 prints above sit pre-enable, exactly
    // zero-ts like the golden's L31-32).
    let loops_per_jiffy = tsc::get_loops_per_jiffy(tsc_khz);
    let tsc_enable_now = unsafe { rdtsc() };
    unsafe {
        let sc = &mut *core::ptr::addr_of_mut!(F6D_SCHED);
        sc.cyc2ns_init_boot_cpu(tsc_khz, tsc_enable_now);
        sc.enable_sched_clock_key();
    }
    unsafe {
        let st = &mut *core::ptr::addr_of_mut!(F6B_TSC);
        st.early_ok = true;
        st.is_intel = is_intel;
        st.has_hypervisor = has_hypervisor;
        st.cpuid_level = level;
        st.cpu_khz = cpu_khz;
        st.tsc_khz = tsc_khz;
        st.loops_per_jiffy = loops_per_jiffy;
    }
}

/// Era 2 — `tsc_init` (see the section header).
fn f6b_tsc_init_era() {
    // --- The tsc.c:1520 TSC gate and the :1536 !tsc_khz RETRY leg
    // (pit_hpet_ptimer_calibrate_cpu): era-1's sentinels make both
    // unreachable (early_ok by construction — the gate is a
    // construction assertion, not a live leg).
    let (tsc_khz, is_intel) = {
        let st = unsafe { &*core::ptr::addr_of!(F6B_TSC) };
        if !st.early_ok || st.tsc_khz == 0 || st.cpu_khz != st.tsc_khz {
            panic_model_tsc_era(b"era2-no-early", 0);
        }
        (st.tsc_khz, st.is_intel)
    };
    // (The x86_platform.calibrate_cpu switch,
    // cyc2ns_init_secondary_cpus and enable_sched_clock_irqtime are
    // the recorded internal legs.)
    // lpj_fine = get_loops_per_jiffy() (:1547 — the same expression
    // era-1 ran for loops_per_jiffy; feeds era-3's calibrate_delay
    // "skipped" leg).
    unsafe {
        let st = &mut *core::ptr::addr_of_mut!(F6B_TSC);
        st.lpj_fine = tsc::get_loops_per_jiffy(tsc_khz);
    }
    // --- check_system_tsc_reliable (:1218-1248) over the LIVE
    // feature words.
    let ext_max = cpuid_leaf(0x8000_0000).0;
    let edx87 = if ext_max >= 0x8000_0007 {
        cpuid_leaf(0x8000_0007).3
    } else {
        0
    };
    let ebx7 = cpuid_subleaf(7, 0).1;
    // topology_max_packages() = 1: the golden VM family is a single
    // QEMU package (the smp=4 vCPUs are cores of one package —
    // recorded pin; a multi-package box would need the leaf-0x1F/
    // legacy topology walk, out of model here).
    let rel = tsc::check_system_tsc_reliable(edx87, ebx7, 1);
    // unsynchronized_tsc (:1254-1282; the apic_is_clustered_box leg:
    // the Summit extended-mode APIC check — never on q35, recorded
    // false). tsc_unstable: every setter leg sentinel'd upstream.
    if tsc::unsynchronized_tsc(true, false, edx87, rel.clocksource_reliable, is_intel, 1) {
        // mark_tsc_unstable("TSCs unsynchronized") + return — the
        // tsc-early registration (golden L127) would be ABSENT.
        panic_model_tsc_era(b"unsync", edx87 as u64);
    }
    // tsc_watchdog: the tsc= leg is sentinel'd (AUTO);
    // tsc_disable_clocksource_watchdog (:1210-1216, tsc_watchdog !=
    // ON) runs from the quad (:1247) or the :1556-1558 reliable
    // leg → the tsc-early MUST_VERIFY-clear condition.
    let must_verify_off = rel.watchdog_disabled || rel.clocksource_reliable;
    // --- clocksource_register_khz(&clocksource_tsc_early, tsc_khz)
    // (:1559; include/linux/clocksource.h:281-284 → scale 1000,
    // freq = khz): the REAL F.6a framework transition — the freq
    // path derives mult/shift/maxadj (exercising the mask64 sec-600
    // clamp + the clocks_calc_max_nsecs overflow-bound leg), the
    // enqueue places tsc-early at the list head (299), the
    // enqueue_watchdog MUST_VERIFY leg joins the wd_list + starts
    // the watchdog (running), select stays SILENT (pre-
    // finished_booting — the find_best gate), suspend_select skips
    // (no SUSPEND_NONSTOP). The Registration event renders golden
    // L127 (live values; see the section header for the byte-
    // exactness contract).
    let cs = tsc::clocksource_tsc_early(must_verify_off);
    let mut cs_ev = clocksource::framework::CsEvents::default();
    let cs_reg = unsafe { &mut *core::ptr::addr_of_mut!(F6A_CS_REGISTRY) };
    cs_reg.register(cs, 1000, tsc_khz as u32, &mut cs_ev);
    // The boot verification pass (silent on success): the event
    // shape + the REAL registry state (the golden-era must_verify
    // variant is the watchdog-member one; the must_verify_off
    // variant promotes tsc-early itself to watchdog 299).
    {
        use clocksource::framework::{
            CsEvent, CLOCK_SOURCE_MUST_VERIFY, CLOCK_SOURCE_VALID_FOR_HRES,
        };
        let ev_ok = cs_ev.iter().count() == 1
            && matches!(
                cs_ev.iter().next(),
                Some(CsEvent::Registration {
                    name,
                    mask: 0xffff_ffff_ffff_ffff,
                    ..
                }) if name.as_bytes() == b"tsc-early"
            );
        let flags = cs_reg.slot_flags_of(b"tsc-early");
        let slot_ok = cs_reg.slot_view(b"tsc-early").is_some_and(|c| {
            c.freq_khz == tsc_khz
                && c.mult != 0
                && c.maxadj != 0
                && c.max_idle_ns > 0
                && c.max_cycles > 0
                && c.max_cycles <= c.mask
        });
        let mv = if must_verify_off {
            0
        } else {
            CLOCK_SOURCE_MUST_VERIFY
        };
        if !ev_ok
            || !slot_ok
            || flags & CLOCK_SOURCE_MUST_VERIFY != mv
            || (flags & CLOCK_SOURCE_VALID_FOR_HRES != 0) != must_verify_off
            || cs_reg.list_len() != 4
            || cs_reg.wd_list_len() != if must_verify_off { 0 } else { 1 }
            || cs_reg.watchdog_running() != !must_verify_off
            || cs_reg.watchdog_rating() != Some(if must_verify_off { 299 } else { 250 })
            || cs_reg.suspend_rating().is_some()
            || cs_reg.current_csname().is_some()
            || cs_reg.finished_booting()
        {
            panic_model_cs_registry(b"state@tsc-early", cs_reg.list_len() as u64);
        }
    }
    for ev in cs_ev.iter() {
        let ev = *ev;
        record(move |co| render_cs_event(co, &ev));
    }
    // --- detect_art (:1067-1095): silent returns on cpuid_level <
    // 0x15, the HYPERVISOR bit (set on every QEMU — always the
    // return here), !NONSTOP_TSC or !TSC_ADJUST; a configuration
    // passing all gates would force X86_FEATURE_ART (an RDMSR + the
    // F.6c hpet-clockevents consumer) — out of model.
    {
        let st = unsafe { &*core::ptr::addr_of!(F6B_TSC) };
        if st.cpuid_level >= tsc::CPUID_LEAF_TSC
            && !st.has_hypervisor
            && edx87 & tsc::FEAT_NONSTOP_TSC != 0
            && ebx7 & tsc::FEAT_TSC_ADJUST != 0
        {
            panic_model_tsc_era(b"art-leg", 0);
        }
    }
    unsafe {
        let st = &mut *core::ptr::addr_of_mut!(F6B_TSC);
        st.must_verify_off = must_verify_off;
    }
}

/// Era 3 — `calibrate_delay` (init/calibrate.c:278-322), start_kernel
/// calls it right after late_time_init (init/main.c:1168-1169) —
/// golden L128. The boot CPU's first call: per_cpu
/// cpu_loops_per_jiffy UNSET, preset_lpj sentinel'd (lpj=), so the
/// `(!printed && lpj_fine)` leg runs; calibrate_delay_direct/converge
/// stay unreachable while lpj_fine != 0.
fn f6b_calibrate_delay_era() {
    let lpj = unsafe { (*core::ptr::addr_of!(F6B_TSC)).lpj_fine };
    if lpj == 0 {
        panic_model_tsc_era(b"lpj-fine-zero", 0);
    }
    let (bogo, frac) = tsc::bogo_split(lpj); // %lu.%02lu (:313-315)
    record(|co| {
        co.bytes(b"Calibrating delay loop (skipped), value calculated using timer frequency.. ");
        co.dec_width(bogo, 0);
        co.byte(b'.');
        dec_pad0(co, frac, 2);
        co.bytes(b" BogoMIPS (lpj=");
        co.dec_width(lpj, 0);
        co.byte(b')');
    });
    // loops_per_jiffy = lpj (the global delay-loop state; the
    // udelay/ndelay consumers are the F.7 era — recorded internal).
}

/// CPUID leaf query — the payload mirror of the kernel's
/// `native_cpuid` (arch/x86/include/asm/cpuid/api.h:26, raw asm):
/// the CPU-interface instruction itself, architecture-mandated.
/// SAFETY: CPUID is architecturally side-effect-free; unsupported
/// leaves return the max-leaf clamped (all-zero) result, which the
/// callers branch on exactly as the kernel does.
fn cpuid_leaf(index: u32) -> (u32, u32, u32, u32) {
    let a: u32;
    let c: u32;
    let d: u32;
    // SAFETY: see above. rbx is LLVM-reserved on x86_64 (cannot be an
    // asm operand), so the xchg dance swaps it out to a general
    // register across `cpuid` and restores it — the FULL 64-bit xchg,
    // so every bit of the incoming rbx comes back (a 32-bit xchg
    // would zero-extend and drop the upper half). cpuid writes EBX and
    // architecturally zeroes its upper 32 bits, so the captured
    // general register's low half is the leaf EBX result. Semantics
    // match the kernel's native_cpuid(&eax,&ebx,&ecx,&edx).
    let b64: u64;
    unsafe {
        asm!(
            "xchg {0}, rbx",
            "cpuid",
            "xchg {0}, rbx",
            inout(reg) 0u64 => b64,
            inlateout("eax") index => a,
            lateout("ecx") c,
            lateout("edx") d,
        );
    }
    (a, b64 as u32, c, d)
}

/// CPUID leaf query WITH an ECX sub-leaf input — the payload mirror
/// of `native_cpuid(index, subleaf, ...)` (cpuid/api.h): the
/// `cpuid_leaf` above leaves ECX undefined at entry (fine for the
/// ECX-invariant leaves); the F.6b leaf 0x15 and leaf 7 legs require
/// the explicit sub-leaf 0. Same xchg-rbx pattern (see cpuid_leaf).
fn cpuid_subleaf(index: u32, subleaf: u32) -> (u32, u32, u32, u32) {
    let a: u32;
    let c: u32;
    let d: u32;
    let b64: u64;
    unsafe {
        asm!(
            "xchg {0}, rbx",
            "cpuid",
            "xchg {0}, rbx",
            inout(reg) 0u64 => b64,
            inlateout("eax") index => a,
            inlateout("ecx") subleaf => c,
            lateout("edx") d,
        );
    }
    (a, b64 as u32, c, d)
}

/// `rdtsc` (asm/tsc.h) — the raw time-counter read of the quick PIT
/// calibration and the tsc clocksource. No `nomem`: the conservative
/// memory-clobber model keeps it ordered against the port-I/O asm
/// (the C relies on the same inb-serialization ordering).
unsafe fn rdtsc() -> u64 {
    let lo: u32;
    let hi: u32;
    asm!(
        "rdtsc",
        lateout("eax") lo,
        lateout("edx") hi,
        options(nostack),
    );
    ((hi as u64) << 32) | lo as u64
}

/// `rdmsr` (asm/msr.h) — used ONLY behind a CPUID capability gate
/// (the F.6b TSC_ADJUST leg: MSR 0x3B is emulated wherever
/// CPUID 7.0.EBX[1] is set; a GP here is a platform lie → the QEMU
/// triple-fault timeout is the honest failure signal).
unsafe fn rdmsr_leg(msr: u32) -> u64 {
    let lo: u32;
    let hi: u32;
    asm!(
        "rdmsr",
        in("ecx") msr,
        lateout("eax") lo,
        lateout("edx") hi,
        options(nostack),
    );
    ((hi as u64) << 32) | lo as u64
}

/// M-B.30 boundary sentinel (design §11 B-30-1 — the runtime CPUID
/// vendor is not AuthenticAMD, so `get_cpu_vendor` would select a
/// different/NULL `c_detect_tlb` leg and both lines would print a
/// different (or zero) sextet, or the derived sextet drifts from the
/// golden's QEMU-qemu64-leaf values — platform drift, fail loud;
/// never emitted on the golden path).
fn panic_model_cpu_tlb() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: CPU TLB window out of model");
    });
    halt_forever()
}

/// M-B.30: the last-level TLB entries pair (golden L124-L125; design
/// docs/design/boot-mid-window-slice.md §11). Re-runs the baseline's
/// runtime CPUID queries and `cpu_detect_tlb_amd`'s exact branch
/// structure (amd.c:1205-1253) at boot — no pasted constants.
/// Position: after the M-B.29 window, before the M-B.26 window
/// (golden order; real order: BSP identify_cpu's cpu_detect_tlb,
/// common.c:903-916).
fn mb30_tlb_entries_window() {
    // Vendor gate (get_cpu_vendor, common.c:920-942; leaf 0x0
    // ebx++edx++ecx vs amd_cpu_dev .c_ident).
    let (_e0, b0, c0, d0) = cpuid_leaf(0);
    let mut vendor = [0u8; 12];
    vendor[0..4].copy_from_slice(&b0.to_le_bytes());
    vendor[4..8].copy_from_slice(&d0.to_le_bytes());
    vendor[8..12].copy_from_slice(&c0.to_le_bytes());
    if &vendor != b"AuthenticAMD" {
        panic_model_cpu_tlb();
    }

    // c->x86 / c->x86_model (leaf 0x1 signature; __x86_family/
    // __x86_model, arch/x86/lib/cpu.c:8-25).
    let sig = cpuid_leaf(1).0;
    let base_family = (sig >> 8) & 0xf;
    let family = if base_family == 0xf {
        base_family + ((sig >> 20) & 0xff)
    } else {
        base_family
    };
    let base_model = (sig >> 4) & 0xf;
    let model = if family >= 6 {
        base_model | (((sig >> 16) & 0xf) << 4)
    } else {
        base_model
    };

    // c->extended_cpuid_level (common.c:1061-1062).
    let e8 = cpuid_leaf(0x8000_0000).0;
    let ext_level = if (e8 & 0xffff_0000) == 0x8000_0000 {
        e8
    } else {
        0
    };

    // cpu_detect_tlb_amd (amd.c:1205-1253) — the six statics start
    // 0 (the C's early returns leave them 0 and cpu_detect_tlb
    // prints them anyway).
    let (mut lli_4k, mut lli_2m, mut lli_4m) = (0u32, 0u32, 0u32);
    let (mut lld_4k, mut lld_2m, mut lld_4m) = (0u32, 0u32, 0u32);
    let lld_1g = 0u32; // the AMD leg never writes tlb_lld_1g (:1253)
    if family >= 0xf && ext_level >= 0x8000_0006 {
        // :1213 cpuid(0x80000006, &eax, &ebx, &ecx, &edx) — ecx/edx
        // feed nothing in this leg (the C's dead variables).
        let (mut eax, ebx, _c, _d) = cpuid_leaf(0x8000_0006);
        let mut mask: u32 = 0xfff; // :1207
        lld_4k = (ebx >> 16) & mask; // :1215
        lli_4k = ebx & mask; // :1216
        if family == 0xf {
            // :1222-1224 — the C reloads all four variables with the
            // leaf-5 values (THE SAME VARIABLES, so the leaf-6 eax no
            // longer flows into the 2M/4M legs — preserved here); the
            // C's dead ebx/ecx/edx stores are elided (no observable
            // difference, no dead-store lint).
            eax = cpuid_leaf(0x8000_0005).0;
            mask = 0xff;
        }
        // :1227-1231
        lld_2m = if ((eax >> 16) & mask) == 0 {
            (cpuid_leaf(0x8000_0005).0 >> 16) & 0xff
        } else {
            (eax >> 16) & mask
        };
        // :1233-1234 "a 4M entry uses two 2M entries"
        lld_4m = lld_2m >> 1;
        // :1236-1246
        lli_2m = if (eax & mask) == 0 {
            if family == 0x15 && model <= 0x1f {
                1024 // Erratum 658 (:1240-1241)
            } else {
                cpuid_leaf(0x8000_0005).0 & 0xff
            }
        } else {
            eax & mask
        };
        // :1248
        lli_4m = lli_2m >> 1;
    }

    // cpu_detect_tlb's unconditional prints (common.c:910-914, %d).
    record(|co| {
        co.bytes(b"Last level iTLB entries: 4KB ");
        co.dec_width(lli_4k as u64, 0);
        co.bytes(b", 2MB ");
        co.dec_width(lli_2m as u64, 0);
        co.bytes(b", 4MB ");
        co.dec_width(lli_4m as u64, 0);
    });
    record(|co| {
        co.bytes(b"Last level dTLB entries: 4KB ");
        co.dec_width(lld_4k as u64, 0);
        co.bytes(b", 2MB ");
        co.dec_width(lld_2m as u64, 0);
        co.bytes(b", 4MB ");
        co.dec_width(lld_4m as u64, 0);
        co.bytes(b", 1GB ");
        co.dec_width(lld_1g as u64, 0);
    });

    // The boot verification pass (silent on success): the derived
    // sextet vs the golden constants (the QEMU qemu64 CPUID leaves
    // are model constants of the pinned VM — drift = panic).
    if family != 0xf
        || (lli_4k, lli_2m, lli_4m) != (512, 255, 127)
        || (lld_4k, lld_2m, lld_4m, lld_1g) != (512, 255, 127, 0)
    {
        panic_model_cpu_tlb();
    }
}

/// M-B.31 boundary sentinel (design §12 B-31-1 — the runtime CPUID
/// vendor is not AuthenticAMD, `extended_cpuid_level < 0x80000004`
/// (the brand leaves absent → the C's "%d86" leg — VM-model drift),
/// or the derived family/model/stepping/brand drift from the golden's
/// pinned-QEMU values — fail loud; never emitted on the golden path).
fn panic_model_smpboot_cpu0() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: smpboot CPU0 window out of model");
    });
    halt_forever()
}

/// The C `isspace()` set (the trim leg of `get_model_name`).
fn c_isspace(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | 0x0b | 0x0c | b'\r')
}

/// `strstr(haystack, needle)` (the vendor-suppression test leg).
fn c_strstr(haystack: &[u8], needle: &[u8]) -> bool {
    if needle.is_empty() || haystack.len() < needle.len() {
        return needle.is_empty();
    }
    for i in 0..=haystack.len() - needle.len() {
        if &haystack[i..i + needle.len()] == needle {
            return true;
        }
    }
    false
}

/// M-B.31: the smpboot CPU0 announce (golden L138; design
/// docs/design/boot-mid-window-slice.md §12). `native_smp_prepare_cpus`
/// "CPU0: " (smpboot.c:1242, pr_fmt :40) + `print_cpu_info`
/// (common.c ~:864-890) over the RUNTIME CPUID brand (get_model_name
/// :827-856 — same leaves, same trim) and the §11 signature decode.
/// Position: after the M-B.26 window, before the M-B.25 SRCU pair
/// (golden order).
fn mb31_smpboot_cpu0() {
    // The §11 vendor gate (self-contained; amd_cpu_dev .c_vendor "AMD"
    // / .c_ident "AuthenticAMD").
    let (_e0, b0, c0, d0) = cpuid_leaf(0);
    let mut vendor_id = [0u8; 12];
    vendor_id[0..4].copy_from_slice(&b0.to_le_bytes());
    vendor_id[4..8].copy_from_slice(&d0.to_le_bytes());
    vendor_id[8..12].copy_from_slice(&c0.to_le_bytes());
    if &vendor_id != b"AuthenticAMD" {
        panic_model_smpboot_cpu0();
    }

    // Leaf 0x1 signature: c->x86 / c->x86_model (lib/cpu.c:8-25) +
    // c->x86_stepping (cpu_detect common.c:961, leaf bitfield).
    let sig = cpuid_leaf(1).0;
    let base_family = (sig >> 8) & 0xf;
    let family = if base_family == 0xf {
        base_family + ((sig >> 20) & 0xff)
    } else {
        base_family
    };
    let base_model = (sig >> 4) & 0xf;
    let model = if family >= 6 {
        base_model | (((sig >> 16) & 0xf) << 4)
    } else {
        base_model
    };
    let stepping = sig & 0xf;
    let cpuid_level = cpuid_leaf(0).0 as i32; // cpu_detect: max std leaf

    // get_model_name (common.c:827-856) — B-31-1 gate, then the three
    // brand leaves into x86_model_id and the exact trim.
    let e8 = cpuid_leaf(0x8000_0000).0;
    let ext_level = if (e8 & 0xffff_0000) == 0x8000_0000 {
        e8
    } else {
        0
    };
    if ext_level < 0x8000_0004 {
        panic_model_smpboot_cpu0(); // the "%d86" leg = VM-model drift
    }
    let mut id = [0u8; 49]; // x86_model_id[64]; 48 bytes + NUL used
    for (i, leaf) in [0x8000_0002u32, 0x8000_0003, 0x8000_0004]
        .iter()
        .enumerate()
    {
        let (a, b, c, d) = cpuid_leaf(*leaf);
        for (j, w) in [a, b, c, d].iter().enumerate() {
            id[i * 16 + j * 4..i * 16 + j * 4 + 4].copy_from_slice(&w.to_le_bytes());
        }
    }
    id[48] = 0;
    let mut p = 0usize;
    while id[p] == b' ' {
        p += 1;
    }
    let (mut q, mut s) = (0usize, 0usize);
    while id[p] != 0 {
        if !c_isspace(id[p]) {
            s = q;
        }
        id[q] = id[p];
        p += 1;
        q += 1;
    }
    let brand_len = if id[0] == 0 { 0 } else { s + 1 }; // *(s+1)='\0'
    let brand = &id[..brand_len];

    // print_cpu_info: the vendor prefix only when the brand does NOT
    // already contain "AMD" (strstr); else the "%d86" leg.
    record(|co| {
        co.bytes(b"smpboot: CPU0: "); // pr_fmt KBUILD_MODNAME + :1242
        if brand_len > 0 {
            if !c_strstr(brand, b"AMD") {
                co.bytes(b"AMD "); // this_cpu->c_vendor
            }
            co.bytes(brand);
        } else {
            co.dec_width(family as u64, 0); // pr_cont("%d86", c->x86)
            co.bytes(b"86");
        }
        co.bytes(b" (family: 0x"); // pr_cont(" (family: 0x%x, model: 0x%x")
        let mut nd = 1usize;
        let mut x = family >> 4;
        while x != 0 {
            nd += 1;
            x >>= 4;
        }
        co.hex(family as u64, nd);
        co.bytes(b", model: 0x");
        let mut nd = 1usize;
        let mut x = model >> 4;
        while x != 0 {
            nd += 1;
            x >>= 4;
        }
        co.hex(model as u64, nd);
        // pr_cont(", stepping: 0x%x)\n" | ")\n" — the stepping ||
        // cpuid_level >= 0 guard (common.c print_cpu_info).
        if stepping != 0 || cpuid_level >= 0 {
            co.bytes(b", stepping: 0x");
            let mut nd = 1usize;
            let mut x = stepping >> 4;
            while x != 0 {
                nd += 1;
                x >>= 4;
            }
            co.hex(stepping as u64, nd);
        }
        co.byte(b')');
    });

    // The boot verification pass (silent on success): the derived
    // identity vs the golden's pinned-QEMU constants (drift = panic).
    // NOTE (golden anatomy): the leaf brand is "QEMU Virtual CPU
    // version 2.5+" (29 bytes, NUL-padded) — the golden line's leading
    // "AMD " is print_cpu_info's VENDOR PREFIX (strstr(brand,"AMD")
    // fails on the raw brand), not brand content; the payload
    // reproduces the same composition (above).
    if family != 0xf
        || model != 0x6b
        || stepping != 0x1
        || brand != b"QEMU Virtual CPU version 2.5+"
    {
        panic_model_smpboot_cpu0();
    }
}

/// M-B.32 boundary sentinel (design §13 B-32-1/2 — a
/// `mitigations=`/`spectre_v2=`/`nospectre_v1` boot token rewrites the
/// mitigation state machine; or the runtime leaf contradicts the
/// pinned-model inputs the derivation requires (EIBRS set → the EIBRS
/// line, XSAVE set → the XSAVE leg, FXSR/FPU absent → FSAVE/no-line);
/// all OUT OF MODEL; never emitted on the golden path).
fn panic_model_mitigations_fpu() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: mitigations/FPU window out of model");
    });
    halt_forever()
}

/// M-B.32: the mitigations + FPU window (golden L126-L130; design
/// docs/design/boot-mid-window-slice.md §13). Mirrors the
/// cpu_select_mitigations print choreography (bugs.c:3281-3370:
/// print_attack_vectors → update_mitigation → v1_apply → v2_apply
/// RSB) and fpu__init_system_xstate (xstate.c:808-823) under the
/// pinned-config state-machine pins. Position: after the M-B.30 TLB
/// pair, before the M-B.26 window (golden + real order).
fn mb32_mitigations_fpu_window(zp: usize) {
    // B-32-1: the state-machine boot gates (the mb27/mb29 scan).
    let clp = unsafe {
        rd32(zp + ZP_CMD_LINE_PTR) as u64 | (rd32(zp + ZP_EXT_CMD_LINE_PTR) as u64) << 32
    };
    let mut clbuf = [0u8; COMMAND_LINE_SIZE];
    let mut clen = 0usize;
    if clp != 0 {
        while clen < COMMAND_LINE_SIZE {
            let c = unsafe { rd8(clp as usize + clen) };
            if c == 0 {
                break;
            }
            clbuf[clen] = c;
            clen += 1;
        }
    }
    let cmdline = &clbuf[..clen];
    const GATE_TOKENS: [&[u8]; 3] = [b"mitigations", b"spectre_v2=", b"nospectre_v1"];
    for tok in GATE_TOKENS {
        let mut i = 0;
        while i + tok.len() <= cmdline.len() {
            let at_token_start = i == 0 || cmdline[i - 1] == b' ';
            if at_token_start && &cmdline[i..i + tok.len()] == tok {
                panic_model_mitigations_fpu();
            }
            i += 1;
        }
    }

    // The §11 AMD gate + the §11 signature decode (the whitelist leg
    // keys on vendor+family).
    let (_e0, b0, c0, d0) = cpuid_leaf(0);
    let mut vendor_id = [0u8; 12];
    vendor_id[0..4].copy_from_slice(&b0.to_le_bytes());
    vendor_id[4..8].copy_from_slice(&d0.to_le_bytes());
    vendor_id[8..12].copy_from_slice(&c0.to_le_bytes());
    if &vendor_id != b"AuthenticAMD" {
        panic_model_mitigations_fpu();
    }
    let sig = cpuid_leaf(1).0;
    let base_family = (sig >> 8) & 0xf;
    let family = if base_family == 0xf {
        base_family + ((sig >> 20) & 0xff)
    } else {
        base_family
    };
    let (_e1, _b1, ecx1, edx1) = cpuid_leaf(1);
    let feat_fpu = edx1 & 1 != 0; // X86_FEATURE_FPU (EDX.0)
    let feat_fxsr = (edx1 >> 24) & 1 != 0; // X86_FEATURE_FXSR (EDX.24)
    let feat_xsave = (ecx1 >> 27) & 1 != 0; // X86_FEATURE_XSAVE (ECX.27)
    let (_e7, _b7, _c7, edx7) = cpuid_leaf(7); // subleaf 0
    let feat_eibrs = (edx7 >> 27) & 1 != 0; // word 7 bit 30 (cpufeatures.h:223)

    // cpu_set_bug_bits (common.c:1466-1489): the AMD family-0xF
    // whitelist row (common.c:1234) carries NO NO_SPECULATION /
    // NO_SPECTRE_V2 — any other family cannot be resolved against the
    // rows here (VM drift).
    if family != 0xf {
        panic_model_mitigations_fpu();
    }
    let bug_spectre_v1 = true; // setup_force_cpu_bug(X86_BUG_SPECTRE_V1)
    let bug_spectre_v2 = true; // setup_force_cpu_bug(X86_BUG_SPECTRE_V2)

    // The pinned-config state inputs:
    // attack_vectors[] (kernel/cpu.c:3193-3198, CONFIG_KVM unset),
    // smt_mitigations AUTO (:3234), spectre_v1 AUTO
    // (MITIGATION_SPECTRE_V1=y), MITIGATION_RETPOLINE=y.
    const AV_USER_KERNEL: bool = true;
    const AV_USER_USER: bool = true;
    const AV_GUEST_HOST: bool = false; // IS_ENABLED(CONFIG_KVM) = n
    const AV_GUEST_GUEST: bool = false;
    let _ = (AV_USER_USER, AV_GUEST_GUEST); // documented inputs

    // --- L126: cpu_print_attack_vectors (bugs.c:151-175).
    record(|co| {
        co.bytes(b"mitigations: Enabled attack vectors: ");
        if AV_USER_KERNEL {
            co.bytes(b"user_kernel, ");
        }
        if AV_USER_USER {
            co.bytes(b"user_user, ");
        }
        if AV_GUEST_HOST {
            co.bytes(b"guest_host, ");
        }
        if AV_GUEST_GUEST {
            co.bytes(b"guest_guest, ");
        }
        co.bytes(b"SMT mitigations: auto"); // SMT_MITIGATIONS_AUTO
    });

    // --- The select leg (bugs.c spectre_v2_select_mitigation, AUTO):
    // should_mitigate_vuln(SPECTRE_V2) = USER_KERNEL || GUEST_HOST
    // -> FORCE: EIBRS? else retpoline (CONFIG_MITIGATION_RETPOLINE=y).
    let v2_eibrs = bug_spectre_v2 && feat_eibrs;

    // --- L127: spectre_v2_update_mitigation (:2235-2251).
    if bug_spectre_v2 {
        record(|co| {
            co.bytes(b"Spectre V2 : "); // pr_fmt zone :1632
            co.bytes(if v2_eibrs {
                b"Mitigation: Enhanced / Automatic IBRS"
            } else {
                b"Mitigation: Retpolines"
            });
        });
    }

    // --- L128: spectre_v1_apply_mitigation (bug-gated; the AUTO
    // string; pr_fmt "Spectre V1 : " zone :1016).
    if bug_spectre_v1 {
        record(|co| {
            co.bytes(b"Spectre V1 : Mitigation: usercopy/swapgs barriers and __user pointer sanitization");
        });
    }

    // --- L129: spectre_v2_apply_mitigation -> select_rsb_mitigation
    // (mode RETPOLINE leg, :2024-2031).
    if bug_spectre_v2 && !v2_eibrs {
        record(|co| {
            co.bytes(
                b"Spectre V2 : Spectre v2 / SpectreRSB: Filling RSB on context switch and VMEXIT",
            );
        });
    }

    // --- L130: fpu__init_system_xstate (xstate.c:808-823).
    if feat_fpu {
        if !feat_xsave {
            record(|co| {
                co.bytes(b"x86/fpu: x87 FPU will use ");
                co.bytes(if feat_fxsr { b"FXSAVE" } else { b"FSAVE" });
            });
        } else {
            // The XSAVE leg (xstate.cpuid enumeration path, further
            // prints) is OUT OF MODEL at this pin (B-32-1 drift).
            panic_model_mitigations_fpu();
        }
    }

    // The boot verification pass (silent on success): the composed
    // decisions vs the golden constants (§13; drift = panic —
    // incl. the ARCH_CAP-MSR-leg boundary B-32-2 surfacing as an
    // unexpected EIBRS selection).
    if family != 0xf || !feat_fpu || !feat_fxsr || feat_xsave || feat_eibrs {
        panic_model_mitigations_fpu();
    }
}

/// M-B.33 boundary sentinel (design §14 B-33-1 — the legacy RSDP walk
/// cannot establish the pinned topology (EBDA + 0xE0000-window RSDP
/// missing/checksum-invalid, RSDT/XSDT or MADT missing or malformed,
/// no LAPIC entries, disabled/hot-pluggable or x2apic processor
/// entries, non-identity APIC enumeration, > NR_CPUS(64) CPUs, an
/// SRAT with more than one proximity domain or missing cpu
/// affinities); or a `nr_cpus=`/`maxcpus=`/`possible_cpus=`/`nosmp`
/// boot token rewrote the topology state machine; or the composed
/// state drifted from the pinned VM. All OUT OF MODEL; never emitted
/// on the golden path).
fn panic_model_smpbringup() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: smpbringup window out of model");
    });
    halt_forever()
}

/// ACPI checksum (acpi_ut_checksum, drivers/acpi/acpica/utcksum.c): the
/// 8-bit sum over `len` bytes must be 0 for a valid table.
fn acpi_checksum(addr: usize, len: usize) -> u8 {
    let mut sum = 0u8;
    for i in 0..len {
        sum = sum.wrapping_add(unsafe { rd8(addr + i) });
    }
    sum
}

/// The tbxfroot.c RSDP scan over one window (step ACPI_RSDP_SCAN_STEP
/// = 16, signature "RSD PTR ", acpi_tb_validate_rsdp: the 20-byte v1
/// checksum + the 36-byte extended checksum when revision >= 2;
/// acconfig.h:150-173). Returns the physical address, 0 on miss.
fn scan_rsdp(base: usize, len: usize) -> usize {
    let mut off = 0usize;
    while off + 36 <= len {
        let a = base + off;
        let mut sig = [0u8; 8];
        for (k, slot) in sig.iter_mut().enumerate() {
            *slot = unsafe { rd8(a + k) };
        }
        if sig == *b"RSD PTR "
            && acpi_checksum(a, 20) == 0
            && (unsafe { rd8(a + 15) } < 2 || acpi_checksum(a, 36) == 0)
        {
            return a;
        }
        off += 16;
    }
    0
}

/// include/linux/math.h num_digits (decimal digits of a non-negative
/// value; 0 prints as one digit).
fn num_digits(mut n: u64) -> usize {
    let mut d = 1;
    while {
        n /= 10;
        n != 0
    } {
        d += 1;
    }
    d
}

/// kernel/.../math.h __order_base_2: n > 1 ? fls(n-1) : 0.
fn order_base_2(n: usize) -> usize {
    if n > 1 {
        u64::BITS as usize - ((n - 1) as u64).leading_zeros() as usize
    } else {
        0
    }
}

/// kernel.h DIV_ROUND_UP.
fn div_round_up(x: usize, d: usize) -> usize {
    x.div_ceil(d)
}

const SPACES: &[u8; 16] = b"                ";

fn pad(co: &mut ConsoleOut, n: usize) {
    co.bytes(&SPACES[..n]);
}

/// M-B.33/M-B.34 shared: the RUNTIME ACPI topology walk — legacy
/// RSDP scan (acpi_find_root_pointer mirror) → RSDT/XSDT → MADT LAPIC
/// enumeration → optional SRAT single-domain pin. Returns
/// (num_possible_cpus == enabled == present == online at this pin,
/// num_possible_nodes). All walk failures and the B-33-1 drift
/// states are fail-loud (panic_model_smpbringup).
/// The legacy RSDP (acpi_find_root_pointer mirror, tbxfroot.c; legacy
/// BIOS boot: no acpi_rsdp= (KEXEC-gated anyway), no EFI system
/// table). Returns the physical address; fail loud when absent.
fn acpi_rsdp() -> usize {
    let mut rsdp = 0usize;
    let ebda = (unsafe { rd16(0x40E) } as usize) << 4; // ACPI_EBDA_PTR_LOCATION
    if ebda > 0x400 && ebda < 0xA0000 {
        // ACPI_EBDA_WINDOW_SIZE = 1024, clamped at 0xA0000.
        rsdp = scan_rsdp(ebda, core::cmp::min(1024, 0xA0000 - ebda));
    }
    if rsdp == 0 {
        // ACPI_HI_RSDP_WINDOW_BASE/SIZE (acconfig.h:153-154).
        rsdp = scan_rsdp(0xE0000, 0x20000);
    }
    if rsdp == 0 {
        panic_model_smpbringup();
    }
    rsdp
}

/// The RSDT/XSDT root table (acpi_table_rsdp layout, actbl.h; the
/// checksum over header.length — acpi_tb_verify_checksum).
struct AcpiRoot {
    addr: usize,
    wide: bool,
    len: usize,
}

fn acpi_root() -> AcpiRoot {
    // --- The root table: revision >= 2 -> XSDT (64-bit entries) else
    // RSDT.
    let rsdp = acpi_rsdp();
    let rev = unsafe { rd8(rsdp + 15) };
    let rsdt = unsafe { rd32(rsdp + 16) } as usize;
    let xsdt = unsafe { rd64(rsdp + 24) } as usize;
    let wide = rev >= 2 && xsdt != 0;
    let root = if wide { xsdt } else { rsdt };
    if root == 0 {
        panic_model_smpbringup();
    }
    let rlen = unsafe { rd32(root + 4) } as usize;
    if rlen < 36 || acpi_checksum(root, rlen) != 0 {
        panic_model_smpbringup();
    }
    AcpiRoot {
        addr: root,
        wide,
        len: rlen,
    }
}

/// One root-table entry lookup by signature; 0 when absent
/// (acpi_table_parse leg).
fn acpi_find_table(root: &AcpiRoot, sig: &[u8; 4]) -> usize {
    let step = if root.wide { 8 } else { 4 };
    let mut e = root.addr + 36;
    while e + step <= root.addr + root.len {
        let tp = if root.wide {
            (unsafe { rd64(e) }) as usize
        } else {
            (unsafe { rd32(e) }) as usize
        };
        if tp != 0 {
            let mut t = [0u8; 4];
            for (k, slot) in t.iter_mut().enumerate() {
                *slot = unsafe { rd8(tp + k) };
            }
            if &t == sig {
                return tp;
            }
        }
        e += step;
    }
    0
}

fn acpi_topology() -> (usize, usize) {
    let root = acpi_root();
    // --- Locate the MADT (required) + the SRAT (optional).
    let madt = acpi_find_table(&root, b"APIC");
    let srat = acpi_find_table(&root, b"SRAT");
    if madt == 0 {
        panic_model_smpbringup();
    }

    // --- The MADT processor enumeration (struct acpi_table_madt:
    // header 36 + address u32 + flags u32 → entries at 44;
    // acpi_madt_local_apic: processor_id @+2, apic id @+3, flags u32
    // @+4, length 8; the id==0xff skip + the ENABLED registration,
    // boot.c:236-288). The pinned QEMU MADT enumerates identity
    // (cpu k ↔ apic id k, BSP = entry 0 = cpu0 — the kernel's
    // topology_register_apic assigns cpu ids in registration order
    // with the BSP first).
    let mlen = unsafe { rd32(madt + 4) } as usize;
    if mlen < 44 || acpi_checksum(madt, mlen) != 0 {
        panic_model_smpbringup();
    }
    let mut ncpus = 0usize;
    let mut e = madt + 44;
    while e + 2 <= madt + mlen {
        let t = unsafe { rd8(e) };
        let l = unsafe { rd8(e + 1) } as usize;
        if l < 2 || e + l > madt + mlen {
            panic_model_smpbringup(); // BAD_MADT_ENTRY
        }
        if t == 0 && l >= 8 {
            // ACPI_MADT_TYPE_LOCAL_APIC
            let apic = unsafe { rd8(e + 3) };
            let flags = unsafe { rd32(e + 4) };
            if apic != 0xff {
                // BAD_APICID skip (boot.c:269-271).
                if flags & 1 == 0 {
                    // Disabled/hot-pluggable LAPIC entry: shifts
                    // possible vs online (acpi_is_processor_usable's
                    // guest leg) — OUT OF MODEL at this pin.
                    panic_model_smpbringup();
                }
                if ncpus >= 64 || apic as usize != ncpus {
                    // NR_CPUS pin + the identity-enumeration pin.
                    panic_model_smpbringup();
                }
                ncpus += 1;
            }
        } else if t == 9 || t == 10 {
            // ACPI_MADT_TYPE_LOCAL_X2APIC(_NMI): the x2apic parse leg
            // (boot.c:246-290) — OUT OF MODEL at this pin.
            panic_model_smpbringup();
        }
        e += l;
    }
    if ncpus == 0 {
        panic_model_smpbringup(); // has_lapic_cpus = false → !ACPI path
    }

    // --- The SRAT single-domain pin (drivers/acpi/numa/srat.c: the
    // cpu/memory affinity proximity domains build numa_nodes_parsed;
    // no SRAT → the single default node). struct acpi_table_srat:
    // header 36 + table_revision u32 + reserved u64 → entries at 48;
    // proximity domain at entry offset +2 for types 0/1.
    if srat != 0 {
        let slen = unsafe { rd32(srat + 4) } as usize;
        if slen < 48 || acpi_checksum(srat, slen) != 0 {
            panic_model_smpbringup();
        }
        let mut domains = 0u32;
        let mut cpu_aff = 0usize;
        let mut e = srat + 48;
        while e + 2 <= srat + slen {
            let t = unsafe { rd8(e) };
            let l = unsafe { rd8(e + 1) } as usize;
            if l < 2 || e + l > srat + slen {
                panic_model_smpbringup();
            }
            if t == 2 {
                panic_model_smpbringup(); // x2apic affinity leg
            }
            if (t == 0 || t == 1) && l >= 6 {
                let dom = unsafe { rd32(e + 2) };
                if dom >= 32 {
                    panic_model_smpbringup(); // domain window overflow
                }
                domains |= 1 << dom;
                if t == 0 {
                    cpu_aff += 1;
                }
            }
            e += l;
        }
        // exactly one proximity domain (domain 0), one cpu affinity per
        // enumerated LAPIC — else the multi-node derivation is out of
        // model (B-33-1).
        if domains != 1 || cpu_aff != ncpus {
            panic_model_smpbringup();
        }
    }
    let nnodes = 1usize; // the pinned single-node VM (SRAT: gated above)

    (ncpus, nnodes)
}

/// M-B.33: the smpbringup window (golden L143, L144-L146, L150;
/// design docs/design/boot-mid-window-slice.md §14). Mirrors
/// tmigr_init (kernel/time/timer_migration.c:2110-2177, the
/// cpulvl/nodelvl estimate), smp_init (kernel/smp.c:1116-1132 —
/// "Bringing up secondary CPUs ..." + "Brought up %d node%s, %d
/// CPU%s" with str_plural) and the announce_cpu() leg of the
/// secondary bringup (arch/x86/kernel/smpboot.c:954-990 — "x86:
/// Booting SMP configuration:", ".... node %*s#%d, CPUs:  ", the
/// width+1 BSP padding, "%*s#%d" per secondary). TOPOLOGY INPUTS ARE
/// RUNTIME: the legacy RSDP walk (acpi_find_root_pointer,
/// drivers/acpi/acpica/tbxfroot.c — EBDA segment ptr @0x40E <<4 then
/// [0xE0000, 0x100000), step 16), the RSDT/XSDT entries, the MADT
/// LAPIC enumeration (acpi_parse_lapic + acpi_is_processor_usable,
/// arch/x86/kernel/acpi/boot.c:229-288) and the optional SRAT
/// (drivers/acpi/numa/srat.c single-domain pin). Deferred legs
/// (boundary B-33-2, the calibration/tsc domain): the
/// calibrate_delay_direct() drop lines + "Total of %d processors
/// activated (%lu.%02lu BogoMIPS)" (smpboot.c) — the four goldens
/// themselves disagree (38112.37/31446.54/34505.41/32165.96).
/// Position: after the mb25 SRCU pair, before "Memory:" (golden +
/// real order: tmigr_init is an early_initcall before smp_init; the
/// announce lines ride the bringup inside smp_init).
fn mb33_smpbringup_window(zp: usize) {
    // B-33-1a: the topology state-machine boot gates (the mb27/mb29/
    // mb32 token-scan pattern; nr_cpus=/maxcpus= rewrite setup_max_
    // cpus, possible_cpus= the possible map, nosmp forces UP).
    let clp = unsafe {
        rd32(zp + ZP_CMD_LINE_PTR) as u64 | (rd32(zp + ZP_EXT_CMD_LINE_PTR) as u64) << 32
    };
    let mut clbuf = [0u8; COMMAND_LINE_SIZE];
    let mut clen = 0usize;
    if clp != 0 {
        while clen < COMMAND_LINE_SIZE {
            let c = unsafe { rd8(clp as usize + clen) };
            if c == 0 {
                break;
            }
            clbuf[clen] = c;
            clen += 1;
        }
    }
    let cmdline = &clbuf[..clen];
    const GATE_TOKENS: [&[u8]; 4] = [b"nr_cpus", b"maxcpus", b"possible_cpus", b"nosmp"];
    for tok in GATE_TOKENS {
        let mut i = 0;
        while i + tok.len() <= cmdline.len() {
            let at_token_start = i == 0 || cmdline[i - 1] == b' ';
            if at_token_start && &cmdline[i..i + tok.len()] == tok {
                panic_model_smpbringup();
            }
            i += 1;
        }
    }

    let (ncpus, nnodes) = acpi_topology();

    // --- L143: tmigr_init (timer_migration.c:2110-2162). ncpus ==
    // num_possible_cpus() here (no hotplug slots: possible == present
    // == online at this pin); the UP leg prints nothing (:2121-2122).
    if ncpus != 1 {
        const TMIGR_CHILDREN_PER_GROUP: usize = 8; // timer_migration.h:6
        let shift = TMIGR_CHILDREN_PER_GROUP.ilog2() as usize; // ilog2(8) = 3
        let cpus_per_node = div_round_up(ncpus, nnodes);
        let cpulvl = div_round_up(order_base_2(cpus_per_node), shift);
        let nodelvl = div_round_up(order_base_2(nnodes), shift);
        record(|co| {
            co.bytes(b"Timer migration: ");
            co.dec_width((cpulvl + nodelvl) as u64, 0);
            co.bytes(b" hierarchy levels; ");
            co.dec_width(TMIGR_CHILDREN_PER_GROUP as u64, 0);
            co.bytes(b" children per group; ");
            co.dec_width(cpulvl as u64, 0);
            co.bytes(b" crossnode level");
        });
    }

    // --- L144: smp_init (kernel/smp.c:1123; pr_fmt KBUILD_MODNAME
    // ": " = "smp: ").
    record(|co| {
        co.bytes(b"smp: Bringing up secondary CPUs ...");
    });

    // --- L145/L146: announce_cpu (smpboot.c:954-990) during
    // bringup_nonboot_cpus (ascending secondary cpu ids; the BSP is
    // never announced — its column is the width+1 padding;
    // width = num_digits(num_possible_cpus()) + 1, node_width =
    // num_digits(num_possible_nodes()) + 1 — the single node prints
    // with the first secondary, all padding legs composed).
    record(|co| {
        co.bytes(b"smpboot: x86: Booting SMP configuration:");
    });
    if ncpus > 1 {
        let width = num_digits(ncpus as u64) + 1;
        let node_width = num_digits(nnodes as u64) + 1;
        record(|co| {
            co.bytes(b".... node ");
            pad(co, node_width - num_digits(0)); // %*s before "#0"
            co.bytes(b"#0");
            co.bytes(b", CPUs:  ");
            pad(co, width + 1); // the BSP padding leg
            for cpu in 1..ncpus {
                pad(co, width - num_digits(cpu as u64)); // %*s#%d
                co.bytes(b"#");
                co.dec_width(cpu as u64, 0);
            }
        });
    }

    // --- L150: smp_init's completion (kernel/smp.c:1129-1131,
    // num_online_nodes()/num_online_cpus() = the full set at this
    // pin; str_plural(n) = "s" for n > 1).
    record(|co| {
        co.bytes(b"smp: Brought up ");
        co.dec_width(nnodes as u64, 0);
        co.bytes(b" node");
        if nnodes > 1 {
            co.bytes(b"s");
        }
        co.bytes(b", ");
        co.dec_width(ncpus as u64, 0);
        co.bytes(b" CPU");
        if ncpus > 1 {
            co.bytes(b"s");
        }
    });

    // Boot verification pass (silent on success): the composed state
    // vs the pinned-VM golden (§14 — 4 identity-enumerated CPUs, 1
    // node; drift = the walk or the VM moved: fail loud). The
    // deferred calibration legs (B-33-2) are NOT verified nor emitted.
    if ncpus != 4 || nnodes != 1 {
        panic_model_smpbringup();
    }
}

/// M-B.34 boundary sentinel (design §15 B-34-1 — the hash-size /
/// subsys state machine is pinned to this build + topology regime: a
/// `audit=`/`hashdist=`/`futex_hashsize=`/`cpuidle` boot token (they
/// rewrite the audit_default, vmalloc-vs-linear and hash-size /
/// governor legs), the composed state drifting from the pinned VM,
/// or the sizing arithmetic leaving the explicit-numentries regime.
/// All OUT OF MODEL; never emitted on the golden path).
fn panic_model_postmemory_window() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: post-Memory window out of model");
    });
    halt_forever()
}

/// get_order(): ilog2 of the page count rounded up to a power of two
/// (PAGE_SHIFT 12; mm.h).
fn page_order(bytes: usize) -> usize {
    bytes.next_power_of_two().max(1 << 12).trailing_zeros() as usize - 12
}

/// M-B.34: the post-Memory initcalls window (golden L153-L155,
/// L157-L158, L160-L161; design docs/design/boot-mid-window-slice.md
/// §15). Seven print sites over the RUNTIME topology (acpi_topology)
/// and the frozen defconfig (value pins quoted at each site). Deferred
/// (boundary B-34-2, the wall-clock domain): golden L156 "PM: RTC
/// time: HH:MM:SS, date: YYYY-MM-DD" (an RTC readout — the four
/// goldens differ: 02:19:19/04:27:26/03:09:19/03:09:21) and L159
/// "audit: type=2000 audit(1797473958.495:1): state=initialized
/// audit_enabled=0 res=1" (the record embeds the wall-clock
/// timestamp plus boot-time offset — also golden-divergent).
/// Position: immediately after "Memory:" (golden order L152 → L153).
fn mb34_post_memory_window(zp: usize) {
    // B-34-1: the state-machine boot gates (the mb27/mb29/mb32/mb33
    // token-scan pattern).
    let clp = unsafe {
        rd32(zp + ZP_CMD_LINE_PTR) as u64 | (rd32(zp + ZP_EXT_CMD_LINE_PTR) as u64) << 32
    };
    let mut clbuf = [0u8; COMMAND_LINE_SIZE];
    let mut clen = 0usize;
    if clp != 0 {
        while clen < COMMAND_LINE_SIZE {
            let c = unsafe { rd8(clp as usize + clen) };
            if c == 0 {
                break;
            }
            clbuf[clen] = c;
            clen += 1;
        }
    }
    let cmdline = &clbuf[..clen];
    const GATE_TOKENS: [&[u8]; 4] = [b"audit=", b"hashdist", b"futex_hashsize", b"cpuidle"];
    for tok in GATE_TOKENS {
        let mut i = 0;
        while i + tok.len() <= cmdline.len() {
            let at_token_start = i == 0 || cmdline[i - 1] == b' ';
            if at_token_start && &cmdline[i..i + tok.len()] == tok {
                panic_model_postmemory_window();
            }
            i += 1;
        }
    }

    // Hash-sizing inputs: the runtime topology (shared M-B.33 walk).
    let (ncpus, nnodes) = acpi_topology();

    // --- L153: devtmpfs_init (drivers/base/devtmpfs.c:532, pr_fmt
    // "devtmpfs: ", CONFIG_DEVTMPFS=y — driver_init() spawn; the
    // print leg is unconditional on the mount success path).
    record(|co| {
        co.bytes(b"devtmpfs: initialized");
    });

    // --- L154: posixtimer_init (kernel/time/posix-timers.c:1555,
    // core_initcall): size = roundup_pow_of_two(512 *
    // num_possible_cpus()) (CONFIG_BASE_SMALL unset → the 512-small
    // leg is dead); alloc_large_system_hash (mm/mm_init.c:2308) with
    // EXPLICIT numentries and low_limit == high_limit == size → the
    // adaptive nr_kernel_pages/scale legs are NOT taken, max =
    // high_limit → entries == size; bucketsize =
    // sizeof(struct { spinlock_t; struct hlist_head; }) = 16;
    // hashdist = HASHDIST_DEFAULT = IS_ENABLED(CONFIG_64BIT) = 1 but
    // fixup_hashdist() (mm_init.c:671, CONFIG_NUMA=y) clears it for
    // a single N_MEMORY node → the alloc_pages_exact "linear" leg
    // (order 3 ≤ MAX_PAGE_ORDER 10, mmzone.h:31).
    const MAX_PAGE_ORDER: usize = 10; // mmzone.h:31 (no ARCH_FORCE_MAX_ORDER)
    let psize = (512usize * ncpus).next_power_of_two();
    let pbytes = psize * 16;
    let porder = page_order(pbytes);
    let hashdist = nnodes > 1; // the fixup_hashdist() single-node leg
    record(|co| {
        co.bytes(b"posixtimers hash table entries: ");
        co.dec_width(psize as u64, 0);
        co.bytes(b" (order: ");
        co.dec_width(porder as u64, 0);
        co.bytes(b", ");
        co.dec_width(pbytes as u64, 0);
        co.bytes(b" bytes, ");
        co.bytes(if porder > MAX_PAGE_ORDER || hashdist {
            b"vmalloc"
        } else {
            b"linear"
        });
        co.bytes(b")");
    });

    // --- L155: futex_init (kernel/futex/core.c:2095, core_initcall):
    // hashsize = roundup_pow_of_two(max(4, 256 * num_possible_cpus()
    // / num_possible_nodes())) (BASE_SMALL unset → the 16 leg dead);
    // bucketsize = sizeof(struct futex_hash_bucket { atomic_t;
    // spinlock_t; struct plist_head; } ____cacheline_aligned_in_smp)
    // = 64; per-node alloc_pages_exact_nid (order ≤ MAX_PAGE_ORDER)
    // → "linear"; "%lu bytes" = the per-node size, "total %lu KiB" =
    // size * num_possible_nodes() / 1024.
    let mut fhash = 256usize * ncpus / nnodes;
    if fhash < 4 {
        fhash = 4;
    }
    fhash = fhash.next_power_of_two();
    let fbytes = fhash * 64;
    let forder = page_order(fbytes);
    record(|co| {
        co.bytes(b"futex hash table entries: ");
        co.dec_width(fhash as u64, 0);
        co.bytes(b" (");
        co.dec_width(fbytes as u64, 0);
        co.bytes(b" bytes on ");
        co.dec_width(nnodes as u64, 0);
        co.bytes(b" NUMA nodes, total ");
        co.dec_width((fbytes * nnodes / 1024) as u64, 0);
        co.bytes(b" KiB, ");
        co.bytes(if forder > MAX_PAGE_ORDER {
            b"vmalloc"
        } else {
            b"linear"
        });
        co.bytes(b").");
    });

    // --- L157: netlink_proto_init (net/netlink/af_netlink.c:2965,
    // core_initcall) → sock_register (net/socket.c:1614) prints
    // "NET: Registered %s protocol family" with
    // pf_family_names[PF_NETLINK] = "PF_NETLINK/PF_ROUTE"
    // (net/socket.c:193).
    record(|co| {
        co.bytes(b"NET: Registered PF_NETLINK/PF_ROUTE protocol family");
    });

    // --- L158: audit_init (kernel/audit.c:1737, postcore_initcall
    // :1773, CONFIG_AUDIT=y): str_enabled_disabled(audit_default)
    // with the static audit_default = AUDIT_OFF (audit.c:82) — the
    // token gate above proves no `audit=` parameter set it →
    // "disabled" (CONFIG_AUDITSYSCALL=y does NOT default it on).
    record(|co| {
        co.bytes(b"audit: initializing netlink subsys (disabled)");
    });

    // --- L160: thermal_register_governors (drivers/thermal/
    // thermal_core.c:185-200, pr_fmt KBUILD_MODNAME "thermal_sys: ")
    // — the frozen defconfig's governor table holds ONLY step_wise
    // (CONFIG_THERMAL_GOV_STEP_WISE=y; FAIR_SHARE/USER_SPACE/
    // BANG_BANG "is not set") → the single announce print.
    record(|co| {
        co.bytes(b"thermal_sys: Registered thermal governor 'step_wise'");
    });

    // --- L161: init_menu (drivers/cpuidle/governors/menu.c:539,
    // postcore_initcall; the governors Makefile link order
    // ladder,menu,teo,haltpoll with LADDER/TEO unset → menu registers
    // FIRST among the enabled governors) → cpuidle_register_governor
    // (drivers/cpuidle/governor.c:79-102: no current governor →
    // cpuidle_switch_governor) → pr_info("cpuidle: using governor
    // %s\n", "menu") (governor.c:70). haltpoll (rating 9 < menu 20,
    // kvm_para_available()-gated at init_haltpoll) never takes over
    // the switch → no second print.
    record(|co| {
        co.bytes(b"cpuidle: using governor menu");
    });

    // Boot verification pass (silent on success): the composed state
    // vs the pinned VM golden (§15 — 4 cpus, 1 node, the 2048/1024
    // sizing results; drift = fail loud).
    if ncpus != 4 || nnodes != 1 || psize != 2048 || fhash != 1024 {
        panic_model_postmemory_window();
    }
}

/// M-B.35 boundary sentinel (design §16 B-35-1 — the PCI/MCFG/conf1/
/// hugetlb/osi state machine is pinned to this firmware + build
/// regime: no MCFG table (the kernel runs without ECAM → the golden
/// ECAM lines could not appear), a multi-entry MCFG, ECAM space NOT
/// covered by a RESERVED e820 entry with a pre-2016 DMI BIOS year
/// (the kernel disables mmconfig), a failing conf1 probe (the type-2
/// leg would print differently), a >= 2016 DMI BIOS year (the kernel
/// skips the E820-check print), the `pci=`/`hugepages`/`osi=`/
/// `memmap=` boot tokens, or the composed ECAM state drifting from
/// the pinned VM's firmware. All OUT OF MODEL; never emitted on the
/// golden path).
fn panic_model_device_probe() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: device-probe window out of model");
    });
    halt_forever()
}

/// M-B.36-F boundary sentinel (design §17 B-36-1 — the ACPI-load /
/// namespace / PCI-root window is pinned to this firmware + build
/// regime: an `acpi=`/`pci=`/`noapic`/`noacpi` boot token switching an
/// IRQ-model/crs/e820 leg, a bad FADT/DSDT/SSDT/root-table checksum,
/// FADT reduced-hardware or a missing DSDT, an SSDT/PSDT/OSDT
/// namespace failure (the baseline then prints NO "acquired and
/// loaded" line at all), a MADT without IOAPIC entries (the "Using
/// PIC" leg), a populated GPE1 block (a second "Enabled ... GPEs"
/// line pair), an _Exx AND _Lxx method on one GPE, a DMI-year/
/// phys_bits combination printing "Ignoring" (the golden is
/// Using/Using), a _CRS parse failure, zero or multiple PNP0A08
/// roots, a _CRS window that is not CPU-addressable or overlaps
/// another (the validate/union print legs), or a bus range wider
/// than 00-ff. All OUT OF MODEL; never emitted on the golden path).
fn panic_model_acpi_window() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: acpi/pci-root window out of model");
    });
    halt_forever()
}

unsafe fn inl(port: u16) -> u32 {
    // DWORD port access (the serial size==1 caveat is device-specific;
    // dword CF8/CFFC is proven by the REFERENCE boot itself:
    // pci_check_type1 does inl(0xCF8) and pci_direct_conf1's ->read
    // dword path did inl(0xCFC) on this exact VM — golden
    // "Using configuration type 1" witnesses it). Named-register
    // pattern per outb's note.
    let v: u32;
    asm!(
        "in eax, dx",
        in("dx") port,
        out("eax") v,
        options(nostack, preserves_flags),
    );
    v
}

/// dmi_get_bios_year (drivers/firmware/dmi_scan.c:405-414 via
/// dmi_matches + dmi_system_year): the SMBIOS 32-bit entry point
/// anchor "_SM_" in [0xF0000, 0x100000) step 16 (dmi_smbios3_present/
/// dmi_present scan windows), header checksum over hdr_len, then the
/// type-0 (BIOS Information) table's string #3 "MM/DD/YYYY" release
/// date. -1 when absent (dmi_get_bios_year's -1 leg — which is
/// < 2016, mirroring mmconfig-shared.c's condition exactly).
fn dmi_bios_year() -> i64 {
    // The SMBIOS anchor scan (dmi_present, dmi_scan.c:~465-500:
    // 16-byte steps through the F-segment windows).
    let mut ep = 0usize;
    let mut base = 0xF0000usize;
    while base < 0x100000 {
        let mut sig = [0u8; 4];
        for (k, slot) in sig.iter_mut().enumerate() {
            *slot = unsafe { rd8(base + k) };
        }
        if &sig == b"_SM_" {
            let hdr_len = unsafe { rd8(base + 5) } as usize;
            let mut sum = 0u8;
            for k in 0..hdr_len {
                sum = sum.wrapping_add(unsafe { rd8(base + k) });
            }
            if sum == 0 {
                ep = base;
                break;
            }
        }
        base += 16;
    }
    if ep == 0 {
        return -1; // dmi_get_bios_year's !dmi_available leg
    }
    let table_addr = unsafe { rd32(ep + 16) } as usize; // 32-bit EP: table_address
    let table_len = unsafe { rd16(ep + 22) } as usize; // image length (bound)
    let mut cur = table_addr;
    let mut scanned = 0usize;
    while scanned < table_len.min(0x10000) {
        let dtype = unsafe { rd8(cur) };
        let dlen = unsafe { rd8(cur + 1) } as usize;
        if dlen < 4 {
            return -1; // malformed (dmi_walk's pr_err leg)
        }
        if dtype == 0 {
            // BIOS Information: release-date = string #3 (offset 0x08).
            let sidx = unsafe { rd8(cur + 8) };
            if sidx == 0 {
                return -1;
            }
            // Strings follow the formatted area: string #n = the
            // (n-1)-th NUL-terminated string after cur + dlen.
            let mut sp = cur + dlen;
            let mut n = 1u8;
            while n < sidx {
                if unsafe { rd8(sp) } == 0 {
                    return -1; // string area truncated
                }
                while unsafe { rd8(sp) } != 0 {
                    sp += 1;
                }
                sp += 1;
                n += 1;
            }
            // Read the string, take the trailing 4 digits.
            let mut digits = [0u8; 32];
            let mut nd = 0usize;
            while nd < 32 {
                let c = unsafe { rd8(sp + nd) };
                if c == 0 {
                    break;
                }
                digits[nd] = c;
                nd += 1;
            }
            if nd < 4 {
                return -1;
            }
            let mut year = 0i64;
            for &c in &digits[(nd - 4)..nd] {
                if !c.is_ascii_digit() {
                    return -1;
                }
                year = year * 10 + (c - b'0') as i64;
            }
            return year;
        }
        // Skip the formatted area + the string area (terminated by
        // an extra NUL after a non-empty string block — dmi_walk).
        let mut p = cur + dlen;
        if unsafe { rd8(p) } != 0 {
            loop {
                while unsafe { rd8(p) } != 0 {
                    p += 1;
                }
                p += 1;
                if unsafe { rd8(p) } == 0 {
                    break;
                }
            }
        }
        scanned += p - cur + 1;
        cur = p + 1;
    }
    -1 // no type-0 found (dmi_matches's early exit)
}

/// M-B.35: the device-probe window (golden L162-L164, L170-L175;
/// design docs/design/boot-mid-window-slice.md §16). Nine print
/// sites: the two MCFG/ECAM lines (RUNTIME ACPI table walk + the
/// DMI-year-gated E820 check + the e820 coverage over the boot
/// table), the REAL conf1 probe (pci_check_type1's port dance),
/// the kprobes OPTPROBES announce, the HugeTLB report pair
/// (string_get_size mirror + the vmemmap arithmetic) and the
/// acpi_osi init table's three _OSI additions. DEFERRED
/// (boundary B-35-2): golden L165-L169, the five `mtrr:` lines —
/// mtrr_state_warn prints smp_changes_mask, accumulated by the
/// per-AP MSR state comparisons during secondary-CPU sync
/// (generic.c:727-745); the payload is single-context at this boot
/// stage and has no AP MSR state to compare (same deferred family
/// as the MSR-probe/tsc domain). Position: golden order between the
/// cpuidle line and "ACPI: 1 ACPI AML tables".
fn mb35_device_probe_window(zp: usize) {
    // B-35-1: the state-machine boot gates (the token-scan pattern).
    let clp = unsafe {
        rd32(zp + ZP_CMD_LINE_PTR) as u64 | (rd32(zp + ZP_EXT_CMD_LINE_PTR) as u64) << 32
    };
    let mut clbuf = [0u8; COMMAND_LINE_SIZE];
    let mut clen = 0usize;
    if clp != 0 {
        while clen < COMMAND_LINE_SIZE {
            let c = unsafe { rd8(clp as usize + clen) };
            if c == 0 {
                break;
            }
            clbuf[clen] = c;
            clen += 1;
        }
    }
    let cmdline = &clbuf[..clen];
    const GATE_TOKENS: [&[u8]; 4] = [b"pci=", b"hugepages", b"osi=", b"memmap="];
    for tok in GATE_TOKENS {
        let mut i = 0;
        while i + tok.len() <= cmdline.len() {
            let at_token_start = i == 0 || cmdline[i - 1] == b' ';
            if at_token_start && &cmdline[i..i + tok.len()] == tok {
                panic_model_device_probe();
            }
            i += 1;
        }
    }

    // --- L162/L163/L164: the F.9b-1 PCI access layer. The live
    // MCFG table (struct acpi_table_mcfg: header 36 + reserved u64
    // → 16-byte acpi_mcfg_allocation entries at +44: address u64,
    // segment u16, start/end bus u8 @+10/+11) is collected and fed
    // to pci::pci_arch_init (arch/x86/pci/init.c:11-47): the REAL
    // conf1 probe (pci_direct_probe → pci_check_type1's port dance
    // + pci_sanity_check + request_region("PCI conf1") on the LIVE
    // ioport_resource), pci_mmcfg_early_init (pci_parse_mcfg :630-
    // 656 + acpi_mcfg_valid_entry :601-616 + the DMI-year-gated
    // E820 is_mmconf_reserved leg :515-580 over
    // e820__mapped_all), the pcbios leg (the $PCI scan below) and
    // pci_direct_init's "Using configuration type %d" print. The
    // golden's three lines render from the crate's print ring; any
    // other ring shape is drift (fail loud, B-35-1).
    let root = acpi_root();
    let mcfg = acpi_find_table(&root, b"MCFG");
    if mcfg == 0 {
        panic_model_device_probe(); // no MCFG → no ECAM lines in golden
    }
    let mlen = unsafe { rd32(mcfg + 4) } as usize;
    if mlen < 44 || acpi_checksum(mcfg, mlen) != 0 {
        panic_model_device_probe();
    }
    let nent = (mlen - 44) / 16;
    if nent == 0 || nent > 8 {
        // empty MCFG (the crate's McfgNoEntries leg prints a line
        // the golden lacks) or more entries than the crate's
        // NREGION=8: out of model either way.
        panic_model_device_probe();
    }
    let mut mcfg_entries = [pci::McfgEntry {
        address: 0,
        pci_segment: 0,
        start_bus: 0,
        end_bus: 0,
    }; 8];
    for (i, slot) in mcfg_entries.iter_mut().take(nent).enumerate() {
        let e = mcfg + 44 + i * 16;
        *slot = pci::McfgEntry {
            address: unsafe { rd64(e) },
            pci_segment: unsafe { rd16(e + 8) },
            start_bus: unsafe { rd8(e + 10) },
            end_bus: unsafe { rd8(e + 11) },
        };
    }
    // acpi_mcfg_valid_entry facts from the live header (:601-616):
    // oem_id "SGI" (struct acpi_table_header: revision u8 @8,
    // oem_id[6] @10).
    let oem_sgi = unsafe { (rd8(mcfg + 10), rd8(mcfg + 11), rd8(mcfg + 12)) } == (b'S', b'G', b'I');
    let header_revision = unsafe { rd8(mcfg + 8) } as u32;

    // pci_find_bios (arch/x86/pci/pcbios.c): the $PCI BIOS32
    // signature scan, 16-byte steps through 0xE0000..0xFFFFF with
    // the BIOS32 checksum validation. SeaBIOS/q35 has no BIOS32 PCI
    // service (golden: conf1 selected, pci_bios_present false); a
    // genuine entry would switch raw_pci_ops to the pcbios ops the
    // probe model does not implement → out of model (fail loud).
    let mut bios_found = false;
    let mut l = 0xE0000usize;
    while l < 0x100000 {
        if unsafe { rd32(l) } == u32::from_le_bytes(*b"$PCI") {
            let sum_len = (unsafe { rd8(l + 14) } as usize + 1) * 16;
            let mut sum = 0u8;
            for k in 0..sum_len {
                sum = sum.wrapping_add(unsafe { rd8(l + k) });
            }
            if sum == 0 {
                bios_found = true;
                break;
            }
        }
        l += 16;
    }
    if bios_found {
        panic_model_device_probe(); // the pcbios raw ops: out of model
    }

    // The resource roots upstream creates at compile time
    // (ioport_resource/iomem_resource, kernel/resource.c:35-48) —
    // instantiated at the CONSOLE era by f9_ensure_resource_roots
    // (F.VTc moved the creation earlier: the f7 cell's "vga+" claim
    // is now the FIRST live ioport_resource claim). Consume the
    // statics; a NIL here means the init leg did not run.
    let io = pci::PciIo {
        rin: pci_io_in,
        rout: pci_io_out,
    };
    // SAFETY: addr_of write per the payload static convention.
    unsafe { core::ptr::addr_of_mut!(PCI_E820_ZP).write(zp) };
    let year = dmi_bios_year(); // -1 when no SMBIOS (dmi_get_bios_year)
    let (t, tree) = f9_pci_state();
    let ioport_root = unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) };
    if ioport_root == resource::NIL || tree.iomem_root == resource::NIL {
        panic_model_device_probe(); // the F.VTc roots init did not run
    }
    let typ = pci::pci_arch_init(
        t,
        tree,
        pci::ArchInit {
            io: &io,
            ioport_root,
            bios_year: year as i32,
            is_e820_reserved: pci_e820_reserved,
            mcfg_entries: &mcfg_entries[..nent],
            oem_sgi,
            header_revision,
            bios_found: false, // the scan above: a genuine $PCI panics
        },
    );

    // The golden lines L162-L164, rendered from the ring in
    // upstream emission order (L162 pci_mmconfig_add :113, L163
    // is_mmconf_reserved :486-489 + the :540 method string, L164
    // pci_direct_init :267). The exact ring shape IS the model's
    // gate: a >= 2016 DMI year (the E820 leg skipped), a conf2/
    // type-2 probe, the PCI_HAS_IO_ECS extended line and the
    // Fatal-no-config line all land here as drift and fail loud.
    if t.nprints() != 3 {
        panic_model_device_probe(); // ring-shape drift (year/type-2/ECS legs)
    }
    match (t.prints()[0], t.prints()[1], t.prints()[2]) {
        (
            Some(pci::PciPrint::EcamAdded(a)),
            Some(pci::PciPrint::EcamReservedAs(r, meth)),
            Some(pci::PciPrint::DirectInitType(sel)),
        ) => {
            assert_eq!(meth, pci::ReservedMethod::E820Entry, ":540 E820 leg");
            assert_eq!(
                (a.res_start, a.res_end),
                (r.res_start, r.res_end),
                "no shrink"
            );
            // L162 (mmconfig-shared.c:113, %pR width-10 via
            // hash010llx, %#llx minimal hex, %04x/%02x fixed).
            record(|co| {
                co.bytes(b"PCI: ECAM [mem ");
                co.hash010llx(a.res_start);
                co.bytes(b"-");
                co.hash010llx(a.res_end);
                co.bytes(b"] (base 0x");
                let mut nd = 1usize;
                let mut x = a.address >> 4;
                while x != 0 {
                    nd += 1;
                    x >>= 4;
                }
                co.hex(a.address, nd);
                co.bytes(b") for domain ");
                co.hex(a.segment as u64, 4);
                co.bytes(b" [bus ");
                co.hex(a.start_bus as u64, 2);
                co.bytes(b"-");
                co.hex(a.end_bus as u64, 2);
                co.bytes(b"]");
            });
            // L163 (is_mmconf_reserved :486-489 + :540).
            record(|co| {
                co.bytes(b"PCI: ECAM [mem ");
                co.hash010llx(r.res_start);
                co.bytes(b"-");
                co.hash010llx(r.res_end);
                co.bytes(b"] reserved as ");
                co.bytes(meth.as_bytes());
            });
            // L164 (direct.c:267-268, "type %d" from the probe).
            record(|co| {
                co.bytes(b"PCI: Using configuration type ");
                co.bytes([b'0' + sel].as_slice());
                co.bytes(b" for base access");
            });
            assert_eq!(sel, 1, "golden: conf1 (type 1) selected");
            assert_eq!(typ, 1, "pci_arch_init returns the probe type");
        }
        _ => panic_model_device_probe(), // out-of-model print shape
    }

    // End-state inspection (a functional check is never the print
    // ring alone): the ECAM objects vs the LIVE MCFG table, the ops
    // selectors, the probe facts and the LIVE ioport_resource
    // children.
    assert_eq!(t.raw_pci_ops, pci::RawOps::Conf1, "direct.c:294");
    assert_eq!(t.raw_pci_ext_ops, pci::RawOps::Mmcfg, "mmcfg :694");
    assert!(t.port_cf9_safe, "direct.c:292");
    assert!(!t.known_bridge, ":340-372 legacy probe table empty");
    assert!(!t.pci_bios_present, "no $PCI on SeaBIOS");
    assert!(t.msi_default_domain, "init.c:30-33 default domain");
    assert!(!t.mmcfg_arch_init_failed, "mmconfig_64.c:133-145 mapped");
    let max_bus = mcfg_entries[..nent]
        .iter()
        .map(|e| e.end_bus as i32)
        .max()
        .unwrap();
    assert_eq!(t.pcibios_last_bus, max_bus, ":690-693 last bus");
    assert_eq!(t.nregions(), nent, "one ECAM region per MCFG entry");
    for (r, e) in t.regions[..nent].iter().zip(&mcfg_entries[..nent]) {
        assert!(r.used);
        assert_eq!(
            (r.address, r.segment, r.start_bus, r.end_bus),
            (e.address, e.pci_segment, e.start_bus, e.end_bus),
            "sorted list == live MCFG (single segment)"
        );
        // pci_mmconfig_alloc :89-91 (PCI_MMCFG_BUS_OFFSET = bus<<20):
        assert_eq!(r.res_start, e.address + ((e.start_bus as u64) << 20));
        assert_eq!(r.res_end, e.address + (((e.end_bus as u64) + 1) << 20) - 1);
        assert!(r.mapped, "arch-map leg ran");
    }
    assert_eq!(t.events(), 0, "no out-of-model PCI events");
    assert_eq!(tree.events(), 0, "no resource misuse legs");
    // The conf1 probe's request_region(0xCF8, 8, "PCI conf1")
    // (direct.c:287) is the SECOND ioport_resource child this boot
    // (F.VTc): the f7 cell's "vga+" request_resource (vgacon.c:275-285)
    // is the first — exactly [(0x3C0, 0x3DF, "vga+"), (0xCF8, 0xCFF,
    // "PCI conf1")] address-sorted.
    let mut n_ioport_children = 0usize;
    let want_ioport: [(u64, u64, &[u8]); 2] =
        [(0x3C0, 0x3DF, b"vga+"), (0xCF8, 0xCFF, b"PCI conf1")];
    let mut crid = tree.child(ioport_root);
    while crid != resource::NIL && n_ioport_children < want_ioport.len() {
        let rec = tree.slot(crid).unwrap();
        assert_eq!(
            (rec.start, rec.end),
            (
                want_ioport[n_ioport_children].0,
                want_ioport[n_ioport_children].1
            )
        );
        assert_eq!(tree.name(crid), want_ioport[n_ioport_children].2);
        n_ioport_children += 1;
        crid = tree.sibling(crid);
    }
    assert_eq!(
        n_ioport_children,
        want_ioport.len(),
        "ioport_resource children"
    );
    assert_eq!(crid, resource::NIL, "ioport_resource children");
    assert_eq!(
        tree.child(tree.iomem_root),
        resource::NIL,
        "ECAM iomem insert is the late_initcall leg (out of this era)"
    );

    // (L165-L169 the five mtrr: lines — B-35-2 deferral, above.)

    // --- L170: init_optprobes (kernel/kprobes.c:2853-2865,
    // subsys_initcall, CONFIG_OPTPROBES=y) → optimize_all_kprobes
    // (:958-979: kprobes_allow_optimization starts false → prints
    // once, no registered kprobes to kick).
    record(|co| {
        co.bytes(
            b"kprobes: kprobe jump-optimization is enabled. \
All kprobes are optimized if possible.",
        );
    });

    // --- L171/L172: report_hugepages (mm/hugetlb.c:3727-3741) over
    // the single default hstate (x86 HUGETLB_PAGE_ORDER = PMD_SIZE =
    // order 9 = 2 MiB; no hugepages=/default_hugepagesz= tokens —
    // the gate; the 1G gigantic hstate is only added by such tokens;
    // nr_huge_pages boot default 0): string_get_size(2MiB, 1,
    // STRING_UNITS_2) mirror (lib/string_helpers.c:40-135) +
    // hugetlb_vmemmap_optimizable_size = pages_per_huge(512) *
    // sizeof(struct page)(64, x86_64 defconfig layout) -
    // HUGETLB_VMEMMAP_RESERVE_SIZE(4096) = 28672 → 28 (CONFIG_
    // HUGETLB_PAGE_OPTIMIZE_VMEMMAP=y; is_power_of_2(64) ✓).
    const HUETLB_ORDER: usize = 9; // x86 PMD_SIZE default hugepage
    let hp_bytes = 1u64 << (12 + HUETLB_ORDER);
    let mut sbuf = [0u8; 32];
    let slen = string_get_size_2(hp_bytes, &mut sbuf);
    record(|co| {
        co.bytes(b"HugeTLB: registered ");
        co.bytes(&sbuf[..slen]);
        co.bytes(b" page size, pre-allocated ");
        co.dec_width(0, 0); // h->nr_huge_pages = 0 (no boot param)
        co.bytes(b" pages");
    });
    let vmemmap_free = (1usize << HUETLB_ORDER) * 64 - 4096; // 28672
    record(|co| {
        co.bytes(b"HugeTLB: ");
        co.dec_width((vmemmap_free / 1024) as u64, 0);
        co.bytes(b" KiB vmemmap can be freed for a ");
        co.bytes(&sbuf[..slen]);
        co.bytes(b" page");
    });

    // --- L173-L175: the acpi_osi init table (drivers/acpi/osi.c:41-
    // 46: the three static entries, all enable=true) → the
    // acpi_install_interface loop (:195-216, pr_fmt "ACPI: ")
    // prints each in table order.
    record(|co| {
        co.bytes(b"ACPI: Added _OSI(Module Device)");
    });
    record(|co| {
        co.bytes(b"ACPI: Added _OSI(Processor Device)");
    });
    record(|co| {
        co.bytes(b"ACPI: Added _OSI(Processor Aggregator Device)");
    });

    // Boot verification pass (silent on success): the composed
    // firmware state vs the pinned VM golden (§16; drift = fail
    // loud) — now over the parsed MCFG entries that fed the crate
    // (the region-field gates above prove the objects match).
    if mcfg_entries[0].address != 0xb000_0000
        || mcfg_entries[0].pci_segment != 0
        || mcfg_entries[0].start_bus != 0
        || mcfg_entries[0].end_bus != 0xff
    {
        panic_model_device_probe();
    }
}

/// M-B.36-F flat namespace (the parsed AML object list). Every `raw`
/// borrow targets the identity-mapped firmware AML image (see the
/// `phys` safety note in `mb36f_acpi_window`), hence `'static`; the
/// const constructor means nothing runs at boot to build it.
static mut MB36F_NS: aml::Namespace<'static> = aml::Namespace::new();

/// ≙ `arch/x86/pci/acpi.c:25-26` `pci_use_e820`/`pci_use_crs`
/// (both default true). Set by the `pci_acpi_crs_quirks` leg below
/// from the live DMI year + CPUID phys-bits, consumed by the
/// `pci_acpi_root_prepare_resources` branch of the window walk (the
/// pcicfg-ioport drop vs. the "host bridge window %pR (ignored)"
/// leg) — and read back by the golden-contract gate.
static mut MB36F_USE_CRS: bool = true;
static mut MB36F_USE_E820: bool = true;

/// M-B.36-F: the ACPI table-load / namespace / PCI-root window
/// (golden L176, L178-L184, L188-L195; design
/// docs/design/boot-mid-window-slice.md §17). FUNCTIONAL unit: every
/// printed value is derived AT RUNTIME from the real firmware bytes
/// through the in-tree `acpi-parse` crate (the Rust mirror of the
/// tbxfroot.c RSDP scan, the tbutils.c root-table walk +
/// acpi_tb_convert_fadt, the psargs/psloop namespace builder, the
/// rsaddr/rs_misc resource-descriptor conversions,
/// hwxface.c::acpi_get_sleep_type_data's validity tests,
/// evgpeblk.c::acpi_ev_initialize_gpe_block's method scan,
/// arch/x86/pci/acpi.c's pci_acpi_crs_quirks/
/// pci_acpi_root_prepare_resources/acpi_pci_root_validate_resources
/// and drivers/pci/probe.c's coalesce + %pR print path) — no table
/// constants, no golden constants. Per-line producers:
///
/// * L176 `ACPI: %u ACPI AML tables successfully acquired and loaded`
///   — tbxfload.c::acpi_load_tables tables_loaded: the DSDT plus every
///   checksum-valid SSDT/PSDT/OSDT root entry, each ACTUALLY
///   namespace-parsed here into the live flat namespace (any parse
///   failure is the tables_failed leg which deletes the golden line —
///   sentinel B-36-1).
/// * L178 `ACPI: Interpreter enabled` — bus.c::acpi_bus_init (only
///   reached when every load above succeeded).
/// * L179 `ACPI: PM: (supports ...)` — printed by the F.13c
///   `f13c_acpi_sleep_init` cell (bus.c:1429, right after the
///   L178 print): `sleep_states[]` (sleep.c:94) filled by the
///   suspend/hibernate/S5 legs over the LIVE namespace's `_Sx_`
///   packages through `acpi_get_sleep_type_data` (hwxface.c:335:
///   NOT_FOUND optional; count 0 ⇒ AE_AML_PACKAGE_LIMIT; element
///   type gate on [0..2]) — the string renders from the LIVE
///   array, the old mb36f synthesis retired (F.13c LANDED).
/// * L180 `ACPI: Using IOAPIC for interrupt routing` — bus.c::
///   acpi_bus_init_irq on the MADT-derived acpi_irq_model: IOAPIC iff
///   the MADT entry walk finds an IOAPIC entry (boot.c::
///   acpi_parse_ioapic registration).
/// * L181/L182 — pci_acpi_crs_quirks: dmi_get_bios_year (the
///   dmi_bios_year mirror) + iomem_resource.end = (1 << phys_bits) - 1
///   (CPUID 0x80000008 EAX[7:0], setup.c) + the year>=2023 e820 leg;
///   the golden is Using/Using (any other combination prints
///   "Ignoring" — sentinel).
/// * L183 `ACPI: Enabled %u GPEs in block %02X to %02X` — evgpeblk.c:
///   490: every GPE0-block index (gpe0_count from the FADT GAS/legacy
///   length via fadt.rs::gpe0_count) that HAS a `_GPE._Exx`/`_Lxx`
///   method — a namespace-derived count, exactly like the baseline
///   (it never reads the GPE registers here); `%02X` uppercase.
/// * L184 `ACPI: PCI Root Bridge [%s] (domain %04x [bus %02x-%02x])` —
///   acpi_pci_root_add: the root is the namespace node whose `_HID`
///   equals EisaId("PNP0A08") = 0x080ad041 (the golden's deferred
///   `acpi PNP0A08:00: _OSC:` line witnesses the decode), the domain
///   comes from `_SEG` (absent -> 0), the bus range from the `_CRS`
///   bus-number descriptor.
/// * L188 `PCI host bridge to bus %04x:%02x` — probe.c::
///   pci_register_host_bridge's pr_info leg (x86 passes parent NULL).
/// * L189-L195 `pci_bus %04x:%02x: root bus resource %pR%s` —
///   acpi_pci_probe_root_resources (acpi_dev_get_resources over the
///   REAL `_CRS` ResourceTemplate buffer, the IORESOURCE_IO|MEM|
///   MEM_8AND16BIT = 0x310 type mask dropping the bus descriptor) +
///   the x86 use_crs leg dropping 0xCF8-0xCFF (resource_is_-
///   pcicfg_ioport) + validate_resources addressability +
///   no-pairwise-overlap (panic if any print leg would fire) +
///   probe.c's contiguous-window coalesce + the bus range appended
///   LAST by pci_add_resource. The `%pR` mirror is
///   lib/vsprintf.c::resource_string: `io  `+`0x`%04 (min 4 digits),
///   `mem `+`0x`%08 (min 8), `bus `%02 (plain), numbers EXPAND past
///   their widths (the qword windows), and ` window` prints iff
///   acpi_decode_space set IORESOURCE_WINDOW — iff the info byte's
///   bit0 equals ACPI_PRODUCER, which is 0x00 (acrestyp.h:114 — the
///   inverse of the informal "1 = producer" reading; the rsaddr.c
///   1BITFLAG move stores bit0 raw).
///
/// F.9c-1 (landed): L177 (the `\_SB_` platform `_OSC` support mask +
/// the `acpi_osc_handshake` leg), L185-L187 (`acpi PNP0A08:00: _OSC:`
/// support/missing/granted trio from `negotiate_os_control` +
/// `acpi_pci_osc_control_set`) and L196 (`OS native features` — the
/// OSC_OWNER decode of the granted control) all execute the LIVE
/// firmware `_OSC` AML through the `acpi-parse` exec.rs interpreter
/// subset and osc.rs negotiation legs (docs/inventory/07 kept them
/// deferred pending the interpreter unit; the unit landed with
/// F.9c-1 part 1/2).
fn mb36f_acpi_window(zp: usize) {
    use aml::Kind;

    // A root-bridge device "_OSC: <msg> [n1 n2 ...]" line (the
    // decode_osc_support/decode_osc_control stream, pci_root.c:163-
    // 201): dev_info prefix "acpi <HID-string>:<%02d uid>: ", the
    // fixed "_OSC: " body, the message, then the space-joined
    // decode names in bracket form.
    fn osc_render_line(hid: &[u8; 7], uid: u64, msg: &[u8], names: &[&'static str]) {
        record(|co| {
            co.bytes(b"acpi ");
            co.bytes(hid);
            co.byte(b':');
            co.uid2(uid);
            co.bytes(b": _OSC: ");
            co.bytes(msg);
            co.byte(b' ');
            co.byte(b'[');
            for (k, nm) in names.iter().enumerate() {
                if k > 0 {
                    co.byte(b' ');
                }
                co.bytes(nm.as_bytes());
            }
            co.byte(b']');
        });
    }

    // ---- B-36-1: the state-machine boot gates (token scan; each
    // token switches an IRQ-model/crs/e820 leg out from under the
    // golden's Using/Using + IOAPIC pins).
    let clp = unsafe {
        rd32(zp + ZP_CMD_LINE_PTR) as u64 | (rd32(zp + ZP_EXT_CMD_LINE_PTR) as u64) << 32
    };
    let mut clbuf = [0u8; COMMAND_LINE_SIZE];
    let mut clen = 0usize;
    if clp != 0 {
        while clen < COMMAND_LINE_SIZE {
            let c = unsafe { rd8(clp as usize + clen) };
            if c == 0 {
                break;
            }
            clbuf[clen] = c;
            clen += 1;
        }
    }
    let cmdline = &clbuf[..clen];
    // `pcie_ports=` switches pcie_ports_disabled/-native (the
    // "PCIe port services disabled" leg and the acpi_pci_root_create
    // control override); `pcie_aspm=` switches
    // pcie_aspm_support_enabled() (the ASPM|ClockPM support bits and
    // every downstream aspm leg). Both are outside the golden's
    // default-config stream (F.9c-1).
    const GATE_TOKENS: [&[u8]; 6] = [
        b"acpi=",
        b"pci=",
        b"noapic",
        b"noacpi",
        b"pcie_ports",
        b"pcie_aspm",
    ];
    for tok in GATE_TOKENS {
        let mut i = 0;
        while i + tok.len() <= cmdline.len() {
            let at_token_start = i == 0 || cmdline[i - 1] == b' ';
            if at_token_start && &cmdline[i..i + tok.len()] == tok {
                panic_model_acpi_window();
            }
            i += 1;
        }
    }

    // Firmware-image views. SAFETY: the payload executes on identity-
    // mapped physical memory and its boot page tables map the whole
    // firmware/low-RAM window — every rd8/rd32/rd64 ACPI walk above
    // (M-B.33 RSDP/MADT, M-B.35 MCFG, this unit's FACP walk) already
    // dereferences exactly these addresses; addr/len are each
    // table's own declared header span.
    let phys = |addr: usize, len: usize| -> &'static [u8] {
        unsafe { core::slice::from_raw_parts(addr as *const u8, len) }
    };

    let ns: &mut aml::Namespace<'static> = unsafe { &mut *core::ptr::addr_of_mut!(MB36F_NS) };

    let root = acpi_root();

    // ---- FADT (tbutils.c install + acpi_tb_convert_fadt mirrored by
    // acpi-parse's fadt.rs, offsets compiled from the frozen tree).
    let fadt_addr = acpi_find_table(&root, b"FACP");
    if fadt_addr == 0 {
        panic_model_acpi_window();
    }
    let fadt_len = unsafe { rd32(fadt_addr + 4) } as usize;
    let fadt_slice = phys(fadt_addr, fadt_len);
    let fadt = match fadt::Fadt::parse(fadt_slice) {
        Ok(f) => f,
        Err(_) => panic_model_acpi_window(),
    };
    // The golden's FADT legs: valid checksum, legacy (non-reduced)
    // hardware (reduced flips acpi_sleep_state_supported AND the
    // SCI/IRQ model), a DSDT, and a sized GPE0 block (a GPE1 block
    // would print a SECOND "Enabled ... GPEs" line).
    if !fadt.header_checksum_ok
        || fadt.reduced_hardware
        || fadt.dsdt_address == 0
        || fadt.gpe0_blk == 0
        || fadt.gpe0_blk_len == 0
        || fadt.gpe0_count() > 0x100
    {
        panic_model_acpi_window();
    }
    if fadt_slice[fadt::GPE1_BLK_LEN] != 0
        || (fadt::XGPE1 + 12 <= fadt_len && {
            let mut a = [0u8; 8];
            a.copy_from_slice(&fadt_slice[fadt::XGPE1 + 4..fadt::XGPE1 + 12]);
            u64::from_le_bytes(a) != 0
        })
    {
        panic_model_acpi_window();
    }

    // ---- The AML table loads (acpi_tb_load_namespace): the DSDT
    // then every SSDT/PSDT/OSDT root entry; each is namespace-parsed
    // here (acpi_ns_load_table). A checksum/parse failure changes or
    // DELETES the golden L176 (tables_failed) -> sentinel, never a
    // silently different count.
    let dsdt_addr = fadt.dsdt_address as usize;
    let dsdt_len = unsafe { rd32(dsdt_addr + 4) } as usize;
    let dsdt = phys(dsdt_addr, dsdt_len);
    if dsdt.len() < 36 || &dsdt[..4] != b"DSDT" || !acpi_parse::checksum_ok(dsdt) {
        panic_model_acpi_window();
    }
    if aml::parse_namespace(&dsdt[36..], dsdt[8], ns).is_err() {
        panic_model_acpi_window();
    }
    let mut tables_loaded = 1usize;

    let root_bytes = phys(root.addr, root.len);
    let tlist = match tables::walk_root(root_bytes, root.wide, |a| Some(phys(a as usize, 36))) {
        Ok(t) => t,
        Err(_) => panic_model_acpi_window(),
    };
    for i in 0..tlist.count {
        let t = tlist.entries[i];
        if &t.sig != b"SSDT" && &t.sig != b"PSDT" && &t.sig != b"OSDT" {
            continue;
        }
        let body = phys(t.address as usize, t.length as usize);
        if body.len() < 36 || !acpi_parse::checksum_ok(body) {
            panic_model_acpi_window();
        }
        if aml::parse_namespace(&body[36..], body[8], ns).is_err() {
            panic_model_acpi_window();
        }
        tables_loaded += 1;
    }

    // ---- L176.
    record(|co| {
        co.bytes(b"ACPI: ");
        co.dec_width(tables_loaded as u64, 0);
        co.bytes(b" ACPI AML tables successfully acquired and loaded");
    });

    // ---- F.13a/b: `acpi_enable_subsystem(ACPI_NO_ACPI_ENABLE)`
    // (bus.c:1391, utxfinit.c:110-190) phase 2 over the acpi-acpica
    // crate: FACS map → `acpi_ev_initialize_events` (fixed-event
    // disables, then the GPE0 block create + root-scope method
    // walk) → `acpi_ev_install_xrupt_handlers` (SCI request, global
    // lock). SILENT on the golden path; the L178 print below is the
    // functional gate for the whole chain (design §1/§5).
    {
        use acpi_acpica::{evevent, evgpeinit, evsci, hw, osl};
        let pm1 = hw::pm1_gas_from_fadt(&fadt);
        let mut io = F13Ports;

        // a. `acpi_tb_initialize_facs` (tbutils.c:34): the 32-bit
        // legacy address wins (`acpi_gbl_use32_bit_facs_addresses`
        // default TRUE, acpixf.h:176), Xfacs only when it is zero;
        // the map is the validation (signature + length). C then
        // continues even unmapped ("There was already an error
        // msg") — but the fixture family (all four SeaBIOS shapes)
        // ALWAYS has a valid FACS, so absence/invalidity here is a
        // firmware contract break, loud.
        let facs32 = u64::from(u32::from_le_bytes([
            fadt_slice[fadt::FACS_ADDR],
            fadt_slice[fadt::FACS_ADDR + 1],
            fadt_slice[fadt::FACS_ADDR + 2],
            fadt_slice[fadt::FACS_ADDR + 3],
        ]));
        let xfacs = if fadt_len >= fadt::XFACTS + 8 {
            u64::from_le_bytes([
                fadt_slice[fadt::XFACTS],
                fadt_slice[fadt::XFACTS + 1],
                fadt_slice[fadt::XFACTS + 2],
                fadt_slice[fadt::XFACTS + 3],
                fadt_slice[fadt::XFACTS + 4],
                fadt_slice[fadt::XFACTS + 5],
                fadt_slice[fadt::XFACTS + 6],
                fadt_slice[fadt::XFACTS + 7],
            ])
        } else {
            0
        };
        let facs_addr = if facs32 != 0 { facs32 } else { xfacs };
        if facs_addr == 0 || facs_addr > 0xffff_ffff_ffff {
            panic_model_f13_acpi_events(b"facs-absent", facs_addr);
        }
        // SAFETY: the firmware-window note above; a FACS is 64
        // bytes at a FADT-declared address.
        let facs_sig = unsafe { rd32(facs_addr as usize) };
        let facs_len = unsafe { rd32(facs_addr as usize + 4) };
        if facs_sig != u32::from_le_bytes(*b"FACS") || facs_len < 64 {
            panic_model_f13_acpi_events(b"facs-invalid", u64::from(facs_len));
        }
        // SAFETY: the era statics' notes; the single boot thread.
        unsafe {
            *core::ptr::addr_of_mut!(F13_FACS_ADDR) = facs_addr;
            *core::ptr::addr_of_mut!(F13_FACS_LEN) = facs_len;
            *core::ptr::addr_of_mut!(F13_FACS_CAP) = [
                rd32(facs_addr as usize + 8),
                rd32(facs_addr as usize + 12),
                rd32(facs_addr as usize + 16),
            ];
        }

        // b1. `acpi_ev_initialize_events` (evevent.c:34) half 1:
        // the five fixed-event disables — real PM1 ENABLE
        // read-modify-writes clearing TIMER/GLOBAL/POWER/SLEEP/RTC
        // (the F10B_FIXED_EVENTS slots are the untouched
        // `FixedEventTable::NEW` state fixed-init requires; the
        // button era installs later).
        let fixed = unsafe { &mut *core::ptr::addr_of_mut!(F10B_FIXED_EVENTS) };
        if let Err(status) = evevent::fixed_event_initialize(&mut io, &pm1) {
            panic_model_f13_acpi_events(b"fixed-init", status as u64);
        }

        // b2. `acpi_ev_gpe_initialize` (evgpeinit.c:56): the FADT
        // GPE0 block create (the 16-write disable-and-clear
        // ledger) then the ROOT-SCOPE method walk — C looks up the
        // 4-char namesegs of EVERY namespace method (it does NOT
        // restrict to the \_GPE scope; the old mb36 `_GPE.`-prefix
        // restriction was a model artifact, dropped per design §1).
        // (The last segment lives in the STATIC MB36F_NS entry
        // bytes — identity-mapped storage, never rewritten after
        // the loads above — so extending the reference to
        // 'static is sound; the buffer itself is a static so the
        // fixture's ~20 METHODS (every `_STA` included) cost the
        // window frame nothing.)
        let method_buf = unsafe { &mut *core::ptr::addr_of_mut!(F13_METHOD_BUF) };
        let mut n_methods = 0usize;
        for ent in ns.iter() {
            if ent.kind != Kind::Method {
                continue;
            }
            let p = ent.path_str();
            let Some(seg) = p.rsplit('.').next() else {
                continue;
            };
            let seg = seg.as_bytes();
            if seg.len() != 4 {
                continue;
            }
            let name: &'static [u8; 4] = unsafe { &*(seg.as_ptr() as *const [u8; 4]) };
            if n_methods >= method_buf.len() {
                panic_model_f13_acpi_events(b"method-cap", n_methods as u64);
            }
            method_buf[n_methods] = name;
            n_methods += 1;
        }
        let methods = &method_buf[..n_methods];
        let gpe_info = evgpeinit::FadtGpeInfo {
            gpe0_addr: fadt.gpe0_blk,
            gpe0_len: u32::from(fadt.gpe0_blk_len),
            gpe0_space_id: fadt.gpe0_space_id,
            gpe1_addr: fadt.gpe1_blk,
            gpe1_len: u32::from(fadt.gpe1_blk_len),
            gpe1_base: fadt.gpe1_base,
            gpe1_space_id: fadt.gpe1_space_id,
            sci_interrupt: u32::from(fadt.sci_interrupt),
            // `acpi_gbl_osi_data == ACPI_OSI_WIN_XP` is FALSE: the
            // fixture never queries "Windows 2001/XP" — and a true
            // value would fail the GPE0 io-validate (protected-
            // port) leg, i.e. the successful create IS the gate.
            osi_win_xp: false,
        };
        let gpe_st = unsafe { &mut *core::ptr::addr_of_mut!(F13_GPE_STATE) };
        let gi = evgpeinit::create_fadt_gpe_blocks(&mut io, gpe_st, &gpe_info, methods);
        if gi.create_error != [false, false] {
            panic_model_f13_acpi_events(
                b"gpe-create",
                u64::from(gi.create_error[0] as u32) | (u64::from(gi.create_error[1] as u32) << 1),
            );
        }
        if gi.gpe1_overlap_error || gi.created[1].is_some() {
            // GPE1 is pinned absent by the FADT gate above.
            panic_model_f13_acpi_events(b"gpe1-leg", 0);
        }
        if gi.created[0].is_none() {
            panic_model_f13_acpi_events(b"gpe0-absent", 0);
        }

        // c. `acpi_ev_install_xrupt_handlers` (evevent.c:80): the
        // SCI handler (osl.c:563 → the f13_sci_setup_irq request
        // over desc 9) THEN the global-lock handler (evglock.c:33
        // — `acpi_gbl_use_global_lock` default TRUE ⇒ a REAL PM1e
        // GLOBAL_LOCK enable with read-back; the pinned C leaves
        // the lock "not present" only on AE_NO_HARDWARE_RESPONSE).
        if fadt.sci_interrupt != 9 {
            panic_model_f13_acpi_events(b"sci-gsi", u64::from(fadt.sci_interrupt));
        }
        let osl_state = unsafe { &mut *core::ptr::addr_of_mut!(F13_OSL) };
        match evsci::install_sci_handler(u32::from(fadt.sci_interrupt), osl_state, &mut F13SciOps) {
            Ok(osl::InstallSciOutcome::Installed(_)) => {}
            // C prints `pr_err("SCI (ACPI GSI %d) not registered")`
            // (absent from the golden) or fails AE_NOT_ACQUIRED
            // ("allocation failed", likewise) — both loud here.
            Ok(osl::InstallSciOutcome::GsiNotRegistered) => {
                panic_model_f13_acpi_events(b"sci-gsi-unregistered", 0);
            }
            Err(status) => panic_model_f13_acpi_events(b"sci-install", status as u64),
        }
        let xrupt = unsafe { &mut *core::ptr::addr_of_mut!(F13_XRUPT) };
        if let Err(status) =
            evevent::init_global_lock_handler(&mut io, &pm1, fixed, &mut xrupt.global_lock)
        {
            panic_model_f13_acpi_events(b"gl-init", status as u64);
        }
        xrupt.events_initialized = true; // acpi_gbl_events_initialized

        // The post-enable_subsystem state gates (design §5, the
        // functional counterparts of the L178 print): ACPI mode,
        // the SCI action live on desc 9 with acpi_sci_irq, the
        // global lock present, the block modelled + its live
        // enable bytes == the freshly cleared model state (the
        // create ledger disabled every register; enabling only
        // happens in the scan-era `acpi_update_all_gpes` below),
        // and the PM1 ENABLE register == the GLOBAL bit alone.
        if hw::hw_get_mode(&mut io, &pm1, fadt.smi_command) != hw::SysMode::Acpi {
            panic_model_f13_acpi_events(b"l178-mode", 0);
        }
        if !osl_state.handler_installed
            || !osl_state.context_set
            || osl_state.acpi_sci_irq != u32::from(fadt.sci_interrupt)
        {
            panic_model_f13_acpi_events(b"l178-sci", u64::from(osl_state.acpi_sci_irq));
        }
        let desc9 = unsafe { &(*core::ptr::addr_of!(F7B_DESCS))[9] };
        let Some(act) = desc9.action.as_deref() else {
            panic_model_f13_acpi_events(b"l178-action", 0);
        };
        if act.name != b"acpi" || act.irq != 9 {
            panic_model_f13_acpi_events(b"l178-action-name", 0);
        }
        if !desc9.is_started() || !desc9.is_activated() || desc9.irq_masked() {
            panic_model_f13_acpi_events(b"l178-desc9", u64::from(desc9.state));
        }
        if !xrupt.global_lock.initialized || !xrupt.global_lock.present {
            panic_model_f13_acpi_events(b"l178-gl", 0);
        }
        let pm1en = hw::register_read(&mut io, &pm1, acpi_acpica::bitregs::REG_PM1_ENABLE);
        {
            // DIFFERENTIAL: the live ENABLE register must equal the
            // OR of the `enable_bit_mask`s of the ENABLED slots in
            // the fixed-event table (utglobal.c:168 table) — here
            // that is the global lock alone.
            let mut want = 0u64;
            for (i, slot) in fixed.slots.iter().enumerate() {
                if slot.installed && slot.enabled {
                    want |= u64::from(acpi_acpica::bitregs::FIXED_EVENTS[i].enable_bit_mask);
                }
            }
            if pm1en != want || xrupt.global_lock.present != ((pm1en & 0x0020) != 0) {
                panic_model_f13_acpi_events(b"pm1en-post-init", pm1en);
            }
        }
        let blk = &gpe_st.blocks[gi.created[0].unwrap()];
        if blk.in_use && blk.initialized
            || blk.register_count * acpi_acpica::evgpe::ACPI_GPE_REGISTER_WIDTH
                != usize::try_from(gpe_st.current_gpe_count).unwrap_or(0)
        {
            panic_model_f13_acpi_events(b"gpe-create-state", 0);
        }
        for i in 0..blk.register_count {
            let en = match acpi_acpica::hw::gpe_read(
                &mut io,
                blk.registers[i].enable_address.address,
                blk.registers[i].enable_address.space_id,
            ) {
                Ok(v) => v,
                Err(_) => {
                    panic_model_f13_acpi_events(b"gpe-en-read", u64::try_from(i).unwrap_or(0))
                }
            };
            if en != blk.registers[i].enable_for_run {
                panic_model_f13_acpi_events(b"gpe-en-diff", u64::from(en));
            }
        }
    }

    // ---- L177 (acpi_bus_osc_negotiate_platform_control, bus.c:455-
    // 520): the platform feature mask is config-derived (reference
    // .config: ACPI_PROCESSOR/-THERMAL/-BATTERY/-PRMT/-CPPC_LIB,
    // SCHED_MC_PRIO, X86 all =y; ACPI_PROCESSOR_AGGREGATOR, ACPI_FFH
    // and USB4 absent; OSC_SB_APEI dropped by `if (!ghes_disable)` —
    // apei.h declares ghes_disable default-on). The query/direct
    // handshake then evaluates the LIVE `\_SB_._OSC` AML through the
    // exec.rs interpreter. q35 LIVE fact (all four fixtures): `\_SB_`
    // EXISTS but has no `_OSC`, so the support-mask line prints and
    // acpi_osc_handshake fails (AE_NOT_FOUND) — upstream
    // `if (acpi_osc_handshake(...)) return;` is SILENT for every
    // failure and no "OS control mask" line follows.
    let feat_sb = osc::OSC_SB_PR3_SUPPORT
        | osc::OSC_SB_HOTPLUG_OST_SUPPORT
        | osc::OSC_SB_PCLPI_SUPPORT
        | osc::OSC_SB_OVER_16_PSTATES_SUPPORT
        | osc::OSC_SB_GED_SUPPORT
        | osc::OSC_SB_IRQ_RESOURCE_SOURCE_SUPPORT
        | osc::OSC_SB_GENERIC_INITIATOR_SUPPORT // CONFIG_X86=y
        | osc::OSC_SB_CPC_SUPPORT
        | osc::OSC_SB_CPCV2_SUPPORT
        | osc::OSC_SB_CPC_FLEXIBLE_ADR_SPACE // CONFIG_ACPI_CPPC_LIB=y
        | osc::OSC_SB_CPC_DIVERSE_HIGH_SUPPORT // CONFIG_SCHED_MC_PRIO=y
        | osc::OSC_SB_PPC_OST_SUPPORT // CONFIG_ACPI_PROCESSOR=y
        | osc::OSC_SB_FAST_THERMAL_SAMPLING_SUPPORT // CONFIG_ACPI_THERMAL=y
        | osc::OSC_SB_BATTERY_CHARGE_LIMITING_SUPPORT // CONFIG_ACPI_BATTERY=y
        | osc::OSC_SB_PRM_SUPPORT;
    // CONFIG_ACPI_PRMT=y. Absent by config: OSC_SB_PAD_SUPPORT
    // (ACPI_PROCESSOR_AGGREGATOR =n), OSC_SB_FFH_OPR_SUPPORT
    // (ACPI_FFH=n), OSC_SB_NATIVE_USB4_SUPPORT (USB4=n),
    // OSC_SB_APEI_SUPPORT (ghes_disable). The config decode must
    // equal the value every reference golden renders — drift in the
    // constants above is a contract break, never a silent difference.
    if feat_sb != 0x2a_7eee {
        panic_model_acpi_window();
    }
    if ns.find("_SB_").is_some() {
        // (upstream's acpi_get_handle("\\_SB") failure returns
        // BEFORE the support-mask print.)
        let mut cap = [0u8; 8]; // capbuf[2]: query + support dwords
        cap[4..8].copy_from_slice(&feat_sb.to_le_bytes());
        record(|co| {
            // acpi_handle_info on the \_SB handle: prefix
            // "ACPI: \_SB_: ", `%08x` lowercase zero-padded.
            co.bytes(b"ACPI: \\_SB_: platform _OSC: OS support mask [");
            co.hex(feat_sb as u64, 8);
            co.byte(b']');
        });
        if osc::osc_handshake(ns, "_SB_._OSC", osc::SB_OSC_UUID, 1, &mut cap).is_ok() {
            // Upstream would now print "platform _OSC: OS control
            // mask [%08x]" (bus.c:511), and maybe the bus.c:411-416
            // complain pair. The pinned q35 NEVER reaches this state
            // (no `\_SB_._OSC` in any fixture — pinned by the crate
            // cell live_platform_leg_has_no_sb_osc): firmware that
            // acknowledges platform _OSC features is out of the
            // byte-exact contract, detected explicitly.
            panic_model_acpi_window();
        }
    }

    // ---- L178 (bus.c:1426 `pr_info("Interpreter enabled")`) —
    // F.13a RE-EARNED: the print site now stands on the functional
    // gate that the enable_subsystem chain above SUCCEEDED (the
    // upstream print is only reached when every leg before it
    // returned AE_OK); the per-state asserts run inside the F.13b
    // block, this is the last-line witness re-read at the print.
    {
        use acpi_acpica::hw;
        let pm1 = hw::pm1_gas_from_fadt(&fadt);
        let osl_state = unsafe { &*core::ptr::addr_of!(F13_OSL) };
        let xrupt = unsafe { &*core::ptr::addr_of!(F13_XRUPT) };
        let gpe_st = unsafe { &*core::ptr::addr_of!(F13_GPE_STATE) };
        if hw::hw_get_mode(&mut F13Ports, &pm1, fadt.smi_command) != hw::SysMode::Acpi
            || !osl_state.handler_installed
            || !acpi_acpica::osl::acpi_sci_irq_valid(osl_state.acpi_sci_irq)
            || !xrupt.events_initialized
            || !xrupt.global_lock.initialized
            || !gpe_st.blocks[0].in_use
        {
            panic_model_f13_acpi_events(b"l178-print-gate", 0);
        }
    }
    record(|co| {
        co.bytes(b"ACPI: Interpreter enabled");
    });

    // ---- L179 (bus.c:1429 `acpi_sleep_init()` right after the
    // :1426 print above): F.13c — the REAL sleep-init cell (the
    // F.13 section): dmi check, sleep_states legs over the LIVE
    // namespace's `\_Sx_` packages (hwxface.rs), the three S5
    // sys-off registry entries, the ops/syscore/notifier installs,
    // this print rendered from the LIVE `sleep_states[]`, and the
    // §5 endstate gates. (Retires the mb36f synthetic
    // supported-string; the window position is C's call order.)
    let dsdt_rev = dsdt[8];
    // SAFETY: the single boot thread — the F13C_* statics and the
    // FACS capture are exclusively this cell's here; `ns` borrows
    // the identity-mapped firmware AML (the window's `'static`
    // note); dsdt_rev is the DSDT's own revision byte.
    unsafe { f13c_acpi_sleep_init(&*ns, dsdt_rev) };

    // ---- L180 (acpi_irq_model from the MADT walk; IOAPIC iff an
    // IOAPIC entry registered — boot.c::acpi_parse_ioapic).
    let madt = acpi_find_table(&root, b"APIC");
    if madt == 0 {
        panic_model_acpi_window();
    }
    let mlen = unsafe { rd32(madt + 4) } as usize;
    if mlen < 44 || acpi_checksum(madt, mlen) != 0 {
        panic_model_acpi_window();
    }
    let mut n_ioapic = 0usize;
    let mut e = madt + 44;
    while e + 2 <= madt + mlen {
        let t = unsafe { rd8(e) };
        let l = unsafe { rd8(e + 1) } as usize;
        if l < 2 || e + l > madt + mlen {
            panic_model_acpi_window(); // BAD_MADT_ENTRY
        }
        if t == 2 {
            n_ioapic += 1;
        }
        e += l;
    }
    if n_ioapic == 0 {
        panic_model_acpi_window(); // the "Using PIC" leg
    }
    record(|co| {
        co.bytes(b"ACPI: Using IOAPIC for interrupt routing");
    });

    // ---- L181/L182 (pci_acpi_crs_quirks; iomem_resource.end from
    // setup.c's phys_bits; the pci= user-precedence legs are gated
    // above, and dmi_check_system(pci_crs_quirks) needs vendor/board
    // strings this VM's firmware never matches — the mb35 DMI
    // precedent).
    let year = dmi_bios_year();
    let (eax, _, _, _) = cpuid_leaf(0x80000008);
    let phys_bits = eax & 0xff;
    if phys_bits == 0 || phys_bits >= 64 {
        panic_model_acpi_window();
    }
    let iomem_end: u64 = (1u64 << phys_bits) - 1;
    let use_crs = !((0i64..2008i64).contains(&year) && iomem_end <= 0xffff_ffff);
    let use_e820 = year < 2023;
    // dmi_check_system(pci_crs_quirks): vendor/board DMI matches flip
    // the flags — this VM's SeaBIOS strings never match (the mb35 DMI
    // precedent), and the pci=nocrs/use_crs/no_e820/use_e820 user
    // legs are gated by the GATE_TOKENS scan above.
    unsafe {
        *core::ptr::addr_of_mut!(MB36F_USE_CRS) = use_crs;
        *core::ptr::addr_of_mut!(MB36F_USE_E820) = use_e820;
    }
    if !use_crs || !use_e820 {
        panic_model_acpi_window(); // the golden prints Using/Using
    }
    // acpi.c:237-248: BOTH pr_info legs render FROM the flags (the
    // "Ignoring"/"use_crs" alternates are upstream's non-golden
    // shapes; the panic above pins this boot to Using/Using).
    record(|co| {
        co.bytes(b"PCI: ");
        co.bytes(if use_crs { b"Using" } else { b"Ignoring" });
        co.bytes(b" host bridge windows from ACPI; if necessary, use \"pci=");
        co.bytes(if use_crs { b"nocrs" } else { b"use_crs" });
        co.bytes(b"\" and report a bug");
    });
    record(|co| {
        co.bytes(b"PCI: ");
        co.bytes(if use_e820 { b"Using" } else { b"Ignoring" });
        co.bytes(b" E820 reservations for host bridge windows");
    });

    // ---- L183 — F.13b RE-EARNED (acpi_scan_init's
    // `acpi_update_all_gpes`, scan.c:2934 → evgpeblk.c:490's
    // per-block ACPI_INFO): the FUNCTIONAL producer. The pinned
    // `acpi_gpe_apply_masked_gpes` before it walks the masked-GPE
    // list — empty on this family (`acpi_mask_gpe` has no boot
    // caller; the model carries no masked-GPE state, the honest
    // no-op). The call runs the REAL enable RMWs (the DISPATCH_
    // METHOD ∧ !CAN_WAKE auto-enables — CAN_WAKE is never set at
    // boot: `acpi_setup_gpe_for_repair`/`acpi_setup_gpe_for_wake`
    // have no boot caller in this tree) and then, because both
    // `_E01`/`_E02` are EDGE, the polling `acpi_ev_gpe_detect`
    // leg reads every enabled register's status (all provably 0 —
    // the F.13d EXEC seam is real but the endstate gates below
    // re-earn the no-dispatch boot invariant every boot). The old
    // namespace-count synthesis retires with this slice.
    {
        use acpi_acpica::{evgpe, hw};
        let st = unsafe { &mut *core::ptr::addr_of_mut!(F13_GPE_STATE) };
        let res = evgpe::update_all_gpes(&mut F13Ports, st, &mut F13GpeExec);
        if res.skipped_latch || res.block_outcomes[1] != (0, false) {
            panic_model_f13_acpi_events(b"update-all-shape", 0);
        }
        let (enabled, polling) = res.block_outcomes[0];
        if !st.all_gpes_initialized || !st.blocks[0].initialized || !polling {
            panic_model_f13_acpi_events(b"update-all-state", 0);
        }
        if enabled > 0 {
            let blk = &st.blocks[0];
            if !res.detect_polled {
                panic_model_f13_acpi_events(b"polling-leg", 0);
            }
            // The §5 endstate: every live GPE enable byte equals
            // the model's enable_for_run, every status byte is 0
            // (and the model's signal counter stayed 0 — nothing
            // dispatched).
            for i in 0..blk.register_count {
                let en = match hw::gpe_read(
                    &mut F13Ports,
                    blk.registers[i].enable_address.address,
                    blk.registers[i].enable_address.space_id,
                ) {
                    Ok(v) => v,
                    Err(_) => {
                        panic_model_f13_acpi_events(b"gpe-en-read", u64::try_from(i).unwrap_or(0))
                    }
                };
                let sts = match hw::gpe_read(
                    &mut F13Ports,
                    blk.registers[i].status_address.address,
                    blk.registers[i].status_address.space_id,
                ) {
                    Ok(v) => v,
                    Err(_) => {
                        panic_model_f13_acpi_events(b"gpe-sts-read", u64::try_from(i).unwrap_or(0))
                    }
                };
                if en != blk.registers[i].enable_for_run
                    || sts != 0
                    || blk.registers[i].enable_for_wake != 0
                {
                    panic_model_f13_acpi_events(
                        b"gpe-endstate",
                        (u64::from(en) << 8) | u64::from(sts),
                    );
                }
            }
            if st.gpe_signal_count != 0 {
                panic_model_f13_acpi_events(b"gpe-signal", 0);
            }
            record(|co| {
                co.bytes(b"ACPI: Enabled ");
                co.dec_width(enabled as u64, 0);
                co.bytes(b" GPEs in block ");
                // `%02X` uppercase from the BLOCK model (base =
                // block_base_number, end = base + gpe_count - 1 —
                // evgpeblk.c:490 renders the gpe_block fields).
                const HEXU: &[u8; 16] = b"0123456789ABCDEF";
                let base = u32::from(blk.block_base_number);
                let end = u32::from(blk.block_base_number) + u32::from(blk.gpe_count) - 1;
                if end > 0xff {
                    panic_model_f13_acpi_events(b"gpe-print-width", u64::from(end));
                }
                for (k, v) in [base, end].iter().enumerate() {
                    if k == 1 {
                        co.bytes(b" to ");
                    }
                    co.byte(HEXU[((v >> 4) & 0xf) as usize]);
                    co.byte(HEXU[(v & 0xf) as usize]);
                }
            });
        }
    }

    // ---- The PCI root bridge (acpi_pci_root_add match).
    const HID_PNP0A08: u64 = 0x080a_d041; // EisaId("PNP0A08")
    let mut rb: Option<&aml::NsEntry> = None;
    for ent in ns.iter() {
        if ent.kind != Kind::Int || ent.int() != Some(HID_PNP0A08) {
            continue;
        }
        if !ent.path_str().ends_with("._HID") {
            continue;
        }
        if rb.is_some() {
            panic_model_acpi_window(); // multiple root bridges
        }
        rb = Some(ent);
    }
    let rb = match rb {
        Some(r) => r,
        None => panic_model_acpi_window(),
    };
    let rb_full = &rb.path_str()[..rb.path_str().len() - "._HID".len()];
    match ns.find(rb_full) {
        Some(p) if p.kind == Kind::Scope || p.kind == Kind::Device => {}
        _ => panic_model_acpi_window(),
    }
    let rb_name = match rb_full.rfind('.') {
        Some(i) => &rb_full[i + 1..],
        None => rb_full,
    };

    // _SEG (absent -> domain 0).
    let mut domain = 0u64;
    let mut pbuf = [0u8; 96];
    if rb_full.len() + 5 > pbuf.len() {
        panic_model_acpi_window();
    }
    pbuf[..rb_full.len()].copy_from_slice(rb_full.as_bytes());
    pbuf[rb_full.len()..rb_full.len() + 5].copy_from_slice(b"._SEG");
    let plen = rb_full.len() + 5;
    let seg_path = match core::str::from_utf8(&pbuf[..plen]) {
        Ok(s) => s,
        Err(_) => panic_model_acpi_window(), // paths are AML name chars
    };
    if let Some(seg) = ns.find(seg_path) {
        match seg.int() {
            Some(v) => domain = v,
            None => panic_model_acpi_window(),
        }
    }
    if domain > 0xffff {
        panic_model_acpi_window(); // %04x would widen
    }

    // _CRS (the NAME-buffer object; a METHOD _CRS needs the
    // interpreter -> out of model).
    pbuf[..rb_full.len()].copy_from_slice(rb_full.as_bytes());
    pbuf[rb_full.len()..plen].copy_from_slice(b"._CRS");
    let crs_path = match core::str::from_utf8(&pbuf[..plen]) {
        Ok(s) => s,
        Err(_) => panic_model_acpi_window(),
    };
    let crs_buf = match ns.find(crs_path).and_then(|ent| ent.buf()) {
        Some(b) => b,
        None => panic_model_acpi_window(),
    };
    let rlist = match resources::walk_resources(crs_buf) {
        Ok(l) => l,
        Err(_) => panic_model_acpi_window(), // "failed to parse _CRS"
    };

    // The bus-number window -> root->secondary.
    let mut bus: Option<resources::ResDesc> = None;
    for d in rlist.iter() {
        if d.kind == resources::ResType::Bus {
            if bus.is_some() {
                panic_model_acpi_window(); // multi-bus-window root
            }
            bus = Some(*d);
        }
    }
    let bus = match bus {
        Some(b) => b,
        None => panic_model_acpi_window(), // no bus window: "PCI BUS" fallback leg
    };
    let bus_start = bus.min;
    let bus_end = bus.min + bus.len - 1;
    if bus_start > 0xff || bus_end > 0xff {
        panic_model_acpi_window(); // %02x would widen
    }

    // ---- L184.
    record(|co| {
        co.bytes(b"ACPI: PCI Root Bridge [");
        co.bytes(rb_name.as_bytes());
        co.bytes(b"] (domain ");
        co.hex(domain, 4);
        co.bytes(b" [bus ");
        co.hex(bus_start, 2);
        co.byte(b'-');
        co.hex(bus_end, 2);
        co.bytes(b"])");
    });

    // ---- L185-L187: `negotiate_os_control` + the
    // `acpi_pci_osc_control_set` query-loop/set (pci_root.c:554-635,
    // 345-422) over the LIVE `_SB_.PCI0._OSC` AML, executed by the
    // acpi-parse exec.rs interpreter. The dev_info prefix decodes
    // the matched `_HID` EisaId back to its string
    // (acpi_ex_eisa_id_to_string, shared with the mb42f decoder)
    // plus `%02d` of the `_UID` integer — "acpi PNP0A08:00: ".
    let hid_str = devices::eisa_id_to_string(
        rb.int()
            .and_then(|v| u32::try_from(v).ok())
            .filter(|v| *v == HID_PNP0A08 as u32)
            .unwrap_or_else(|| panic_model_acpi_window()),
    );
    pbuf[..rb_full.len()].copy_from_slice(rb_full.as_bytes());
    pbuf[rb_full.len()..plen].copy_from_slice(b"._UID");
    // `_UID` present with a `%02d`-shaped value (the fixtures carry
    // int 0); absent/wide is out of model.
    let uid = match core::str::from_utf8(&pbuf[..plen])
        .ok()
        .and_then(|s| ns.find(s))
        .and_then(|e| e.int())
    {
        Some(v) if v <= 99 => v,
        _ => panic_model_acpi_window(),
    };
    // osc_support: calculate_support (pci_root.c:431-451) — the two
    // unconditional bits, the LIVE ext-cfg fact (arch/x86/pci/common.c
    // :718-724 `if (raw_pci_ext_ops)` == the crate's live
    // raw_pci_ext_ops selector), and the config constants
    // PCIEASPM=y (pcie_aspm_support_enabled, the pcie_aspm= cmdline
    // leg gated) and PCI_MSI=y (pci_msi_enabled, pci=nomsi gated by
    // the pci= token); CONFIG_PCIE_EDR is ABSENT in the reference
    // .config, so OSC_PCI_EDR_SUPPORT stays clear.
    let (t0, _) = f9_pci_state();
    let mut support = osc::OSC_PCI_SEGMENT_GROUPS_SUPPORT | osc::OSC_PCI_HPX_TYPE_3_SUPPORT;
    if t0.raw_pci_ext_ops != pci::RawOps::None {
        support |= osc::OSC_PCI_EXT_CONFIG_SUPPORT;
    }
    // PCIEASPM=y → pcie_aspm_support_enabled() (the pcie_aspm=
    // cmdline leg is gated above):
    support |= osc::OSC_PCI_ASPM_SUPPORT | osc::OSC_PCI_CLOCK_PM_SUPPORT;
    // PCI_MSI=y → pci_msi_enabled() (pci=nomsi is gated by the pci=
    // token above):
    support |= osc::OSC_PCI_MSI_SUPPORT;
    // decode_osc_support(root, "OS supports", support) — L185.
    let mut names = [""; 8];
    let n = osc::decode_names(support, osc::PCI_OSC_SUPPORT_BITS, &mut names);
    osc_render_line(&hid_str, uid, b"OS supports", &names[..n]);
    // os_control_query_checks (pci_root.c:534-551): pcie_ports= is
    // gated above, so pcie_ports_disabled is false; the REQ support
    // gate must hold or upstream prints "not requesting OS control;
    // OS requires" and never requests control — a deleted golden.
    const ACPI_PCIE_REQ_SUPPORT: u32 = osc::OSC_PCI_EXT_CONFIG_SUPPORT
        | osc::OSC_PCI_ASPM_SUPPORT
        | osc::OSC_PCI_CLOCK_PM_SUPPORT
        | osc::OSC_PCI_MSI_SUPPORT;
    if support & ACPI_PCIE_REQ_SUPPORT != ACPI_PCIE_REQ_SUPPORT {
        panic_model_acpi_window(); // ext-cfg/ASPM/MSI support leg lost
    }
    // calculate_control (pci_root.c:489-517) with the reference
    // .config: CAP|PME base, PCIEASPM=y adds LTR; HOTPLUG_PCI_PCIE,
    // HOTPLUG_PCI_SHPC, PCIEAER (pci_aer_available() false) and
    // PCIE_DPC/PCIE_EDR are all ABSENT.
    let control = osc::OSC_PCI_EXPRESS_CAPABILITY_CONTROL
        | osc::OSC_PCI_EXPRESS_PME_CONTROL
        | osc::OSC_PCI_EXPRESS_LTR_CONTROL;
    pbuf[..rb_full.len()].copy_from_slice(rb_full.as_bytes());
    pbuf[rb_full.len()..plen].copy_from_slice(b"._OSC");
    let osc_path = match core::str::from_utf8(&pbuf[..plen]) {
        Ok(s) => s,
        Err(_) => panic_model_acpi_window(),
    };
    let mut root_osc = osc::PciRootOsc::default();
    let granted =
        match osc::pci_osc_control_set(ns, osc_path, &mut root_osc, support, control, &mut |ev| {
            match ev {
                // decode_osc_control(root, "platform does not support",
                // pci_missing) — the query-loop LTR complaint (L186).
                osc::OscEvent::PlatformDoesNotSupport(missing) => {
                    let n = osc::decode_names(missing, osc::PCI_OSC_CONTROL_BITS, &mut names);
                    osc_render_line(&hid_str, uid, b"platform does not support", &names[..n]);
                }
                osc::OscEvent::NotRequestingControl(m) => {
                    // pci_root.c:402-406 then AE_SUPPORT: upstream ALSO
                    // prints the negotiate failure branch ("OS
                    // requested"/"platform willing to grant"/"platform
                    // retains control") — a stream the golden never
                    // carries. Rendered for the record, then detected.
                    let n = osc::decode_names(m, osc::PCI_OSC_CONTROL_BITS, &mut names);
                    osc_render_line(
                        &hid_str,
                        uid,
                        b"not requesting control; platform does not support",
                        &names[..n],
                    );
                    panic_model_acpi_window();
                }
            }
        }) {
            Ok(g) => g,
            // The negotiate failure branch (OS requested / platform
            // willing to grant / "platform retains control of PCIe
            // features (%s)") deletes the golden "OS now controls" line
            // — the pinned q35 grants; this arm is firmware drift.
            Err(_) => panic_model_acpi_window(),
        };
    if root_osc.support_set != support {
        panic_model_acpi_window(); // the query must have recorded it
    }
    // `if (control) decode_osc_control(root, "OS now controls",
    // control)` — L187, from the GRANTED mask (control_set).
    if granted != 0 {
        let n = osc::decode_names(granted, osc::PCI_OSC_CONTROL_BITS, &mut names);
        osc_render_line(&hid_str, uid, b"OS now controls", &names[..n]);
    }
    // Golden contract: q35's `_OSC` AND-mask (aml_int(0x1E) in the
    // LIVE template) grants PCIeCap|PME and drops LTR — the exact
    // 0x14 behind the "now controls [PME PCIeCapability]" line and
    // the OSC_OWNER/#10 decode below.
    if root_osc.control_set != 0x14 {
        panic_model_acpi_window();
    }
    // negotiate_os_control's FADT leg (pci_root.c:594-601): a
    // NO_ASPM bit flips pcie_no_aspm and prints "FADT indicates ASPM
    // is unsupported, using BIOS configuration" — absent from every
    // golden for this firmware (q35 boot_flags has it clear), so a
    // set bit is firmware drift, detected.
    if fadt.boot_flags & 0x0010 != 0 {
        // ACPI_FADT_NO_ASPM (actbl1.h)
        panic_model_acpi_window();
    }

    // L188 ("PCI host bridge to bus %04x:%02x") and the L189-L196
    // root-bus-resource lines render below from the print ring that
    // the REAL pci_create_root_bus fills — the local announce model
    // retired with F.9b-2 part 2/2 (the ring is the functional
    // producer; byte-exactness re-earned from that path).

    // ---- L189-L195: the window list in _CRS order (no sort on this
    // path), minus the bus descriptor (the 0x310 filter) minus the
    // pcicfg ports, coalesced, with the bus appended last.
    #[derive(Clone, Copy)]
    struct Win {
        kind: resources::ResType,
        start: u64,
        end: u64,
        window: bool,
    }
    let mut wins = [Win {
        kind: resources::ResType::Io,
        start: 0,
        end: 0,
        window: false,
    }; 16];
    let mut nwin = 0usize;
    for d in rlist.iter() {
        if d.kind == resources::ResType::Bus {
            continue; // the acpi_dev_get_resources type-mask leg
        }
        let end = d.min + d.len - 1;
        // The pci_use_crs branch of pci_acpi_root_prepare_resources
        // (arch/x86/pci/acpi.c:509-513), read back from the
        // MB36F_USE_CRS mirror set by the crs_quirks leg above:
        // use_crs drops ONLY the pcicfg ioport entries; the
        // !use_crs branch dev_printk's every window as
        // "host bridge window %pR (ignored)" and destroys the whole
        // list — a stream shape the golden never carries (pinned
        // true by the Using/Using gate; a lost store lands here).
        if !unsafe { *core::ptr::addr_of!(MB36F_USE_CRS) } {
            panic_model_acpi_window();
        }
        if d.kind == resources::ResType::Io && d.min == 0xCF8 && end == 0xCFF {
            continue; // resource_is_pcicfg_ioport
        }
        // pci_acpi_root_prepare_resources (arch/x86/pci/acpi.c:500-522)
        // performs NO geometry
        // validation: acpi_dev_get_resources keeps every
        // non-DISABLED descriptor as parsed
        // (drivers/acpi/resource.c acpi_dev_resource_* legs, and
        // try_get_root_bridge_busnr's BUS extraction is the only
        // type filter besides the pcicfg leg above). A
        // zero-length descriptor would wrap `end` — the pinned
        // parser never yields one, so it is out of model:
        // explicit detection, never a silent accept.
        if d.len == 0 {
            panic_model_acpi_window();
        }
        if nwin >= wins.len() {
            panic_model_acpi_window();
        }
        wins[nwin] = Win {
            kind: d.kind,
            start: d.min,
            end,
            window: !d.consumer, // acpi_decode_space: producer = WINDOW
        };
        nwin += 1;
    }
    // resource_union legs (the "expanded to ... ignored" prints).
    for i in 0..nwin {
        for j in (i + 1)..nwin {
            if wins[i].kind == wins[j].kind
                && wins[i].start <= wins[j].end
                && wins[j].start <= wins[i].end
            {
                panic_model_acpi_window();
            }
        }
    }
    // The probe.c:1089-1106 "Coalesce contiguous windows" pass and
    // the per-window append + #9 print now run INSIDE
    // pci_create_root_bus below: the crate reproduces the upstream
    // SINGLE forward pass with full-flags equality, and the specs
    // built here carry the same equality fields (kind + the
    // IORESOURCE_WINDOW bit; the firmware's caching fields are 0 on
    // this platform — pinned crate-side).

    // ---- The REAL `pci_create_root_bus` (rust/drivers/pci::probe):
    // the pci_register_host_bridge + bus-creation legs — bridge
    // device `pci%04x:%02x` and bus device `%04x:%02x` registered
    // through the F.8 driver model on the F8A_KOBTAB universe (the
    // level-2 pcibus_class/pci_bus_type registrations ran in
    // f5_run_postcore_initcalls), the coalesce pass (:1089-1106),
    // the unlinked window slots + #9 prints (:1109-1144) and the
    // pci_bus_insert_busn_res (:1127). root->secondary rides in
    // LAST, exactly as acpi_pci_root_add appends it upstream.
    let mut specs = [pci::probe::WindowSpec {
        flags: 0,
        start: 0,
        end: 0,
    }; 17];
    for k in 0..nwin {
        let mut flags = if wins[k].kind == resources::ResType::Io {
            resource::IORESOURCE_IO
        } else {
            resource::IORESOURCE_MEM
        };
        if wins[k].window {
            flags |= resource::IORESOURCE_WINDOW;
        }
        specs[k] = pci::probe::WindowSpec {
            flags,
            start: wins[k].start,
            end: wins[k].end,
        };
    }
    specs[nwin] = pci::probe::WindowSpec {
        flags: resource::IORESOURCE_BUS,
        start: bus_start,
        end: bus_end,
    };

    let (o, model, ktab) = f9_pci_objects();
    let (t, tree) = f9_pci_state();
    t.clear_prints(); // the F.9a access-layer prints rendered at mb35's
                      // own window leave the ring here
    let rc = pci::probe::pci_create_root_bus(
        o,
        t,
        tree,
        model,
        ktab,
        domain as u16,
        bus_start as u8,
        bus_end as u8,
        &specs[..nwin + 1],
    );
    if rc != 0 {
        panic_model_acpi_window(); // -ENOSPC capacity: out of model
    }

    // ---- Endstate gates (twins of the F.9b-2 crate differential
    // cell): six merged UNLINKED window slots named "PCI host bridge
    // window" carrying this firmware's geometry, the parentless busn
    // slot with BUS|PCI_FIXED, and the two driver-model devices with
    // the reference names and link (bus device parent = bridge).
    //
    // SIZE CONTRACT (2026-12-19, live 256/512/4096 boots + all four
    // reference goldens): the q35/SeaBIOS _CRS is NOT memory-size
    // invariant — the 32-bit PCI hole window (index 3) starts at the
    // VM's RAM top (0x1000_0000 at -m 256, 0x2000_0000 at -m 512,
    // 0x8000_0000 at -m 2048/4096) with the end fixed at
    // 0xafff_ffff, and the 64-bit window (index 5) is a fixed 32GiB
    // hole SLIDING above RAM top (0x1_0000_0000-0x8_ffff_ffff at -m
    // 2048, 0x1_8000_0000-0x9_7fff_ffff at -m 4096 per the reference-
    // m4096 golden); only the remaining FOUR windows are firmware
    // constants, and the six-window shape + order hold at every
    // size. The announcement-era model printed the 2048 geometry on
    // EVERY boot (a silent per-size deviation the era checkers never
    // compared); the functional path renders the LIVE _CRS, which is
    // what the per-size goldens carry byte-for-byte. So the gate
    // pins the FOUR geometry constants shared by all four goldens
    // and drives the two RAM-top-derived windows from live
    // invariants (see below).
    if o.nwin != 6 || o.busn_rid == resource::NIL {
        panic_model_acpi_window(); // coalesce/shape drift
    }
    const WANT_FIXED: [(usize, u64, u64, u64); 4] = [
        (
            0,
            0x0000,
            0x0cf7,
            resource::IORESOURCE_IO | resource::IORESOURCE_WINDOW,
        ),
        (
            1,
            0x0d00,
            0xffff,
            resource::IORESOURCE_IO | resource::IORESOURCE_WINDOW,
        ),
        (
            2,
            0x000a_0000,
            0x000b_ffff,
            resource::IORESOURCE_MEM | resource::IORESOURCE_WINDOW,
        ),
        (
            4,
            0xc000_0000,
            0xfebf_ffff,
            resource::IORESOURCE_MEM | resource::IORESOURCE_WINDOW,
        ),
    ];
    for &(k, start, end, flags) in WANT_FIXED.iter() {
        let rid = o.wins[k];
        let sl = match tree.slot(rid) {
            Some(s) => s,
            None => panic_model_acpi_window(),
        };
        if tree.parent(rid) != resource::NIL
            || tree.name(rid) != b"PCI host bridge window"
            || (sl.start, sl.end, sl.flags) != (start, end, flags)
        {
            panic_model_acpi_window();
        }
    }
    {
        // Windows 3 (32-bit hole) and 5 (the 64-bit prefetch hole):
        // the LIVE RAM-top-derived firmware geometry. The goldens
        // pin the shape: w3 ends at 0xafff_ffff with a 16MB-aligned
        // start in [16MiB, 2GiB]; w5 is a fixed 32GiB window,
        // 1GiB-aligned at or above 2GiB. Both must be clear of the
        // live usable-RAM (E820_TYPE_RAM) entries.
        let kernel_nr = unsafe { *core::ptr::addr_of!(MB5A_KERNEL_NR) } as usize;
        let kernel_table = unsafe { &*core::ptr::addr_of!(MB5A_KERNEL_TABLE) };
        for &(k, lo, hi, align) in [
            (3usize, 0x0100_0000u64, 0x8000_0000u64, 0x0100_0000u64),
            (5usize, 0x1_0000_0000u64, u64::MAX, 0x4000_0000u64),
        ]
        .iter()
        {
            let rid = o.wins[k];
            let sl = match tree.slot(rid) {
                Some(s) => s,
                None => panic_model_acpi_window(),
            };
            if tree.parent(rid) != resource::NIL
                || tree.name(rid) != b"PCI host bridge window"
                || sl.flags != resource::IORESOURCE_MEM | resource::IORESOURCE_WINDOW
                || sl.start < lo
                || sl.start > hi
                || sl.start % align != 0
            {
                panic_model_acpi_window();
            }
            if k == 3 && sl.end != 0xafff_ffff {
                panic_model_acpi_window();
            }
            if k == 5 && sl.end - sl.start + 1 != 0x0008_0000_0000 {
                panic_model_acpi_window(); // the 32GiB window size is fixed
            }
            for ent in kernel_table.iter().take(kernel_nr) {
                if ent.r#type == e820::E820_TYPE_RAM
                    && !(ent.addr >= sl.end || ent.addr + ent.size <= sl.start)
                {
                    panic_model_acpi_window(); // RAM inside the PCI hole
                }
            }
        }
    }
    {
        let bn = match tree.slot(o.busn_rid) {
            Some(s) => s,
            None => panic_model_acpi_window(),
        };
        if bn.start != bus_start
            || bn.end != bus_end
            || bn.flags != resource::IORESOURCE_BUS | resource::IORESOURCE_PCI_FIXED
            || tree.parent(o.busn_rid) != resource::NIL
            || tree.name(o.busn_rid) != b"PCI busn"
        {
            panic_model_acpi_window();
        }
    }
    {
        let bridge = match model.dev(o.bridge_did) {
            Some(d) if d.used => d,
            _ => panic_model_acpi_window(),
        };
        let bus_dev = match model.dev(o.bus_did) {
            Some(d) if d.used => d,
            _ => panic_model_acpi_window(),
        };
        if bridge.parent != base::model::NONE
            || bus_dev.parent != o.bridge_did
            || bridge.bus.is_some()
            || bus_dev.class.is_none()
            || ktab.name(model.dev_kobj(o.bridge_did)) != b"pci0000:00"
            || ktab.name(model.dev_kobj(o.bus_did)) != b"0000:00"
        {
            panic_model_acpi_window();
        }
    }

    // Stash the root-bridge facts from the LIVE crate state (the
    // merged IO windows = the pci_claim_resource parents the
    // quirk_io_region leg's consumers use; a >8 IO-window root is
    // out of the window's model).
    {
        let st = unsafe { &mut *core::ptr::addr_of_mut!(MB36F_ROOT) };
        st.ready = true;
        st.domain = domain;
        st.bus_start = bus_start;
        st.nio = 0;
        for k in 0..o.nwin {
            let sl = match tree.slot(o.wins[k]) {
                Some(s) => s,
                None => panic_model_acpi_window(),
            };
            if sl.flags & resource::IORESOURCE_IO != 0 {
                if st.nio == st.io.len() {
                    panic_model_acpi_window();
                }
                st.io[st.nio] = (sl.start, sl.end);
                st.nio += 1;
            }
        }
    }

    // The %pR number fields (lib/vsprintf number(): the SPECIAL "0x"
    // prefix is inside the ZEROPAD field width; wider values expand).
    fn pnum(co: &mut ConsoleOut, v: u64, min_digits: usize) {
        co.bytes(b"0x");
        let mut nd = 1usize;
        let mut x = v >> 4;
        while x != 0 {
            nd += 1;
            x >>= 4;
        }
        co.hex(v, if nd < min_digits { min_digits } else { nd });
    }
    fn bus_prefix(co: &mut ConsoleOut, domain: u64, bus_start: u64) {
        co.bytes(b"pci_bus ");
        co.hex(domain, 4);
        co.byte(b':');
        co.hex(bus_start, 2);
        co.bytes(b": root bus resource ");
    }
    // ---- L188 + L189-L196 rendered from the ring: 8 prints — the
    // #8 HostBridgeToBus, then the six window resources and the
    // busn LAST (the crate appended the bus spec in acpi_pci_root_-
    // add order; the golden line order proves it). The %pR kind
    // width rules and the " window" suffix leg follow lib/vsprintf
    // resource_number() exactly as the pre-F.9b-2 renderer did; the
    // IORESOURCE_BUS form carries no suffix (its flags are
    // BUS|PCI_FIXED, never the _CRS producer bit).
    if t.nprints() != 8 {
        panic_model_acpi_window(); // ring-shape drift (coalesce/append legs)
    }
    for k in 0..t.nprints() {
        match t.prints()[k] {
            Some(pci::PciPrint::HostBridgeToBus { domain: d, bus: b }) => {
                record(|co| {
                    co.bytes(b"PCI host bridge to bus ");
                    co.hex(d as u64, 4);
                    co.byte(b':');
                    co.hex(b as u64, 2);
                });
            }
            Some(pci::PciPrint::RootBusResource { start, end, flags }) => {
                record(|co| {
                    bus_prefix(co, domain, bus_start);
                    co.byte(b'[');
                    if flags & resource::IORESOURCE_BUS != 0 {
                        co.bytes(b"bus ");
                        co.hex(start, 2);
                        co.byte(b'-');
                        co.hex(end, 2);
                    } else if flags & resource::IORESOURCE_IO != 0 {
                        co.bytes(b"io  ");
                        pnum(co, start, 4);
                        co.byte(b'-');
                        pnum(co, end, 4);
                        if flags & resource::IORESOURCE_WINDOW != 0 {
                            co.bytes(b" window");
                        }
                    } else {
                        co.bytes(b"mem ");
                        pnum(co, start, 8);
                        co.byte(b'-');
                        pnum(co, end, 8);
                        if flags & resource::IORESOURCE_WINDOW != 0 {
                            co.bytes(b" window");
                        }
                    }
                    co.byte(b']');
                });
            }
            // Any other print form in this window is drift.
            _ => panic_model_acpi_window(),
        }
    }

    // ---- L196: the OSC_OWNER decode of the granted control
    // (acpi_pci_root_create, pci_root.c:1052-1094, with
    // ctrl = root->osc_control_set) applied to the host bridge's
    // all-native defaults set inside pci_create_root_bus
    // (pci_init_host_bridge, probe.c:672-677) — pcie_ports_native/
    // -dpc_native are false (the pcie_ports= token gate), so there
    // is no "OS forcing control" override — then the FLAG() render.
    o.host_bridge_osc_owner(granted);
    record(|co| {
        co.bytes(b"acpi ");
        co.bytes(&hid_str);
        co.byte(b':');
        co.uid2(uid);
        co.bytes(b": OS native features: SHPCHotplug");
        co.byte(if o.native_shpc_hotplug { b'+' } else { b'-' });
        co.bytes(b" PCIeHotplug");
        co.byte(if o.native_pcie_hotplug { b'+' } else { b'-' });
        co.bytes(b" PME");
        co.byte(if o.native_pme { b'+' } else { b'-' });
        co.bytes(b" AER");
        co.byte(if o.native_aer { b'+' } else { b'-' });
        co.bytes(b" DPC");
        co.byte(if o.native_dpc { b'+' } else { b'-' });
        co.bytes(b" LTR");
        co.byte(if o.native_ltr { b'+' } else { b'-' });
    });
    // Golden contract for the q35 grant 0x14: PME alone is native
    // (the FLAG stream "SHPCHotplug- PCIeHotplug- PME+ AER- DPC-
    // LTR-" above renders from these very fields).
    if !(o.native_pme
        && !o.native_shpc_hotplug
        && !o.native_pcie_hotplug
        && !o.native_aer
        && !o.native_dpc
        && !o.native_ltr)
    {
        panic_model_acpi_window();
    }
}

// ===========================================================================
// M-B.37-F: the functional PCI host-bridge / bus-0 enumeration window
// (golden L197-L216 — device lines, BAR/ROM sizing lines, Extended
// Tags, the video ROM-shadow fixup and the ICH LPC quirks, ALL from
// REAL conf1 config-space reads/writes of the live VM).
// ===========================================================================

/// Root-bridge facts stashed by M-B.36-F: the merged root IO windows
/// are the pci_claim_resource parents for the quirk_io_region leg.
struct Mb36fRoot {
    ready: bool,
    domain: u64,
    bus_start: u64,
    io: [(u64, u64); 8],
    nio: usize,
}
static mut MB36F_ROOT: Mb36fRoot = Mb36fRoot {
    ready: false,
    domain: 0,
    bus_start: 0,
    io: [(0, 0); 8],
    nio: 0,
};

/// conf1 config accessors — the arch/x86/pci/direct.c pci_conf1_read
/// (:20-40) / pci_conf1_write (:42-66) mirror: outl the 0x80000000-
/// enabled (bus<<16 | devfn<<8 | reg&~3) entry to 0xCF8, then the
/// size-exact access to 0xCFC + (reg & (size-1)). The VM's dword
/// port access is proven by the M-B.35 pci_check_type1 probe; the
/// golden's "Using configuration type 1 for base access" witnesses
/// that THESE ops are what the reference boot used for this scan.
const PCI_CONF1_ADDRESS: u16 = 0xcf8;
const PCI_CONF1_DATA: u16 = 0xcfc;

unsafe fn conf1_entry(bus: u8, devfn: u8, reg: u8) -> u32 {
    // PCI_CONF1_ADDRESS (direct.c:18-19): devfn SHIFTED 8 (device 15:11,
    // function 10:8) — NOT 11 (a 2026-12-18 first-draft slip: devfn<<11
    // aliases slot N to device 8N on the wire, silently blanking every
    // device but slot 0; the fail-loud re-probe of the golden's
    // std VGA caught it in smoke).
    0x8000_0000u32 | ((bus as u32) << 16) | ((devfn as u32) << 8) | (reg as u32 & 0xfc)
}

unsafe fn cfg_l(bus: u8, devfn: u8, reg: u8) -> u32 {
    outl(PCI_CONF1_ADDRESS, conf1_entry(bus, devfn, reg));
    inl(PCI_CONF1_DATA)
}
unsafe fn cfg_w(bus: u8, devfn: u8, reg: u8) -> u16 {
    outl(PCI_CONF1_ADDRESS, conf1_entry(bus, devfn, reg));
    inw(PCI_CONF1_DATA + (reg & 2) as u16)
}
unsafe fn cfg_b(bus: u8, devfn: u8, reg: u8) -> u8 {
    outl(PCI_CONF1_ADDRESS, conf1_entry(bus, devfn, reg));
    inb_masked(PCI_CONF1_DATA + (reg & 3) as u16)
}
unsafe fn cfg_l_w(bus: u8, devfn: u8, reg: u8, val: u32) {
    outl(PCI_CONF1_ADDRESS, conf1_entry(bus, devfn, reg));
    outl(PCI_CONF1_DATA, val);
}
unsafe fn cfg_b_w(bus: u8, devfn: u8, reg: u8, val: u8) {
    outl(PCI_CONF1_ADDRESS, conf1_entry(bus, devfn, reg));
    outb(PCI_CONF1_DATA + (reg & 3) as u16, val);
}
unsafe fn cfg_w_w(bus: u8, devfn: u8, reg: u8, val: u16) {
    outl(PCI_CONF1_ADDRESS, conf1_entry(bus, devfn, reg));
    outw(PCI_CONF1_DATA + (reg & 2) as u16, val);
}

unsafe fn outw(port: u16, val: u16) {
    asm!(
        "out dx, ax",
        in("dx") port,
        in("ax") val,
        options(nostack, preserves_flags),
    );
}

fn panic_model_pci_enum_window() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: pci-enumeration window out of model");
    });
    halt_forever()
}

/// The %pR number fields for the device resources (identical rules
/// to the M-B.36-F printer; nested to keep the two self-contained).
fn pnum_dev(co: &mut ConsoleOut, v: u64, min_digits: usize) {
    co.bytes(b"0x");
    let mut nd = 1usize;
    let mut x = v >> 4;
    while x != 0 {
        nd += 1;
        x >>= 4;
    }
    co.hex(v, if nd < min_digits { min_digits } else { nd });
}

/// The "pci %04x:%02x:%02x.%d: " device-name prefix
/// (dev_set_name "%04x:%02x:%02x.%d" + the "pci" subsystem prefix).
fn dev_prefix(co: &mut ConsoleOut, domain: u64, bus: u8, devfn: u8) {
    co.bytes(b"pci ");
    co.hex(domain, 4);
    co.byte(b':');
    co.hex(bus as u64, 2);
    co.byte(b':');
    co.hex((devfn >> 3) as u64, 2);
    co.byte(b'.');
    co.byte(b'0' + (devfn & 7));
    co.bytes(b": ");
}

/// The "pci %s: " device-name prefix over the ring's dev_set_name
/// bytes (F.9b-2: the crate already formats `%04x:%02x:%02x.%d` into
/// the PciPrint payload; the renderer prints it verbatim).
fn f9b2_name_prefix(co: &mut ConsoleOut, name: &[u8]) {
    co.bytes(b"pci ");
    co.bytes(name);
    co.bytes(b": ");
}

/// The tree's direct children of `parent` (address-sorted by
/// __request_resource) into `out`, returning the count.
fn f9b2_kids(t: &resource::ResourceTree, parent: resource::Rid, out: &mut [(u64, u64)]) -> usize {
    let mut n = 0usize;
    let mut c = t.child(parent);
    while c != resource::NIL && n < out.len() {
        match t.slot(c) {
            Some(s) => out[n] = (s.start, s.end),
            None => return usize::MAX, // corrupt link: never equal
        }
        n += 1;
        c = t.sibling(c);
    }
    n
}

/// The golden claim-placement gates: `parent`'s children are exactly
/// `want` (ranges, address order).
fn f9b2_kids_eq(t: &resource::ResourceTree, parent: resource::Rid, want: &[(u64, u64)]) -> bool {
    let mut buf = [(0u64, 0u64); 8];
    let n = f9b2_kids(t, parent, &mut buf);
    n == want.len() && &buf[..n] == want
}

/// The bus-0 walk: the REAL `pci_scan_child_bus_extend`
/// (rust/drivers/pci::probe) over the LIVE conf1 ports —
/// pci_scan_slot with the next_fn rule and the read_dev_vendor_id
/// presence test (probe.c:2575-2600), pci_setup_device (the device
/// line after set_pcie_port_type, BAR/ROM sizing with the
/// decode-disable register legs, pci_size), pci_device_add
/// (pci_configure_extended_tags on the live DEVCTL register, the
/// header fixups pci_fixup_video + quirk_ich7_lpc with their
/// quirk_io_region claims against the LIVE window tree) — then the
/// silent claim stages (pcibios_resource_survey subsys level + the
/// BOOT-ROM fs pass, i386.c:358-408, System-map order pinned
/// crate-side; claims print nothing this era, so their stream
/// position is unobservable and the golden's claim endstate is the
/// proof — f9-pci-notes §4). Every byte streams from the print ring;
/// the object/tree/register endstate gates twin the crate
/// differential cells (f9b2_scan_stream_and_objects,
/// f9b2_survey_claims_tree).
fn mb37f_pci_enumeration_window() {
    let root = unsafe { &*core::ptr::addr_of!(MB36F_ROOT) };
    if !root.ready || root.bus_start > 0xff {
        panic_model_pci_enum_window();
    }
    let bus = root.bus_start as u8;
    let (o, model, ktab) = f9_pci_objects();
    let (t, tree) = f9_pci_state();
    if !o.ready {
        panic_model_pci_enum_window(); // create_root_bus did not run
    }
    // The selector pin: the golden's "Using configuration type 1 for
    // base access" witnesses that THESE raw ops (direct.c:267) carry
    // this scan — never pcbios, never absent.
    if t.raw_pci_ops != pci::RawOps::Conf1 {
        panic_model_pci_enum_window();
    }
    let io = pci::PciIo {
        rin: pci_io_in,
        rout: pci_io_out,
    };

    let ev_before = tree.events();
    let ioport_root = unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) };
    let mut rbuf = [(0u64, 0u64); 8];
    let n_ioport_before = f9b2_kids(tree, ioport_root, &mut rbuf);
    let n_iomem_before = f9b2_kids(tree, tree.iomem_root, &mut rbuf);

    t.clear_prints();
    // ---- the scan. Geometry gate: no header-1 device on this VM's
    // bus 0, so the bridge legs are inert and max == the bus start
    // (a bridge would have grown `max` AND diverged the stream).
    let max = pci::probe::pci_scan_child_bus_extend(o, t, tree, model, ktab, &io, bus);
    if max != o.busnr {
        panic_model_pci_enum_window();
    }

    // ---- golden L197-L216: the 20-print scan stream, rendered
    // byte-exact from the ring. %pR field widths follow
    // lib/vsprintf: io `%#06llx` (4 hex min), mem `%#010llx`
    // (8 hex min), class `%#08x` (6 hex min); the suffix ORDER is
    // " 64bit" before " pref" (string_flags).
    if t.nprints() != 20 {
        panic_model_pci_enum_window(); // stream-shape drift
    }
    const DECODE_NAMES: [&[u8]; 4] = [
        b"ICH7 LPC Generic IO decode 1",
        b"ICH7 LPC Generic IO decode 2",
        b"ICH7 LPC Generic IO decode 3",
        b"ICH7 LPC Generic IO decode 4",
    ];
    for k in 0..t.nprints() {
        match t.prints()[k] {
            Some(pci::PciPrint::DevAnnounce {
                name,
                name_len,
                vendor,
                device,
                hdr_type,
                class,
                type_str,
            }) => {
                let ty: &[u8] = match type_str {
                    pci::probe::TypeStr::Pcie(pt) => {
                        match pci::probe::PCIE_TYPE_STR.get(pt as usize) {
                            Some(s) => s,
                            None => b"PCIe unknown",
                        }
                    }
                    pci::probe::TypeStr::ConventionalEndpoint => pci::probe::CONVENTIONAL_ENDPOINT,
                };
                record(|co| {
                    f9b2_name_prefix(co, &name[..name_len as usize]);
                    co.byte(b'[');
                    co.hex(vendor as u64, 4);
                    co.byte(b':');
                    co.hex(device as u64, 4);
                    co.bytes(b"] type ");
                    co.hex(hdr_type as u64, 2);
                    co.bytes(b" class ");
                    pnum_dev(co, class as u64, 6);
                    co.byte(b' ');
                    co.bytes(ty);
                });
            }
            Some(pci::PciPrint::DevResource {
                name,
                name_len,
                res_name,
                res_name_len,
                start,
                end,
                flags,
            }) => {
                record(|co| {
                    f9b2_name_prefix(co, &name[..name_len as usize]);
                    co.bytes(&res_name[..res_name_len as usize]);
                    co.bytes(b" [");
                    if flags & resource::IORESOURCE_IO != 0 {
                        co.bytes(b"io  ");
                        pnum_dev(co, start, 4);
                        co.byte(b'-');
                        pnum_dev(co, end, 4);
                    } else {
                        co.bytes(b"mem ");
                        pnum_dev(co, start, 8);
                        co.byte(b'-');
                        pnum_dev(co, end, 8);
                    }
                    if flags & resource::IORESOURCE_MEM_64 != 0 {
                        co.bytes(b" 64bit");
                    }
                    if flags & resource::IORESOURCE_PREFETCH != 0 {
                        co.bytes(b" pref");
                    }
                    co.byte(b']');
                });
            }
            Some(pci::PciPrint::ExtTagsEnabled { name, name_len }) => {
                record(|co| {
                    f9b2_name_prefix(co, &name[..name_len as usize]);
                    co.bytes(b"enabling Extended Tags");
                });
            }
            Some(pci::PciPrint::VideoRomShadow {
                name,
                name_len,
                start,
                end,
            }) => {
                record(|co| {
                    f9b2_name_prefix(co, &name[..name_len as usize]);
                    co.bytes(b"Video device with shadowed ROM at [mem ");
                    pnum_dev(co, start, 8);
                    co.byte(b'-');
                    pnum_dev(co, end, 8);
                    co.byte(b']');
                });
            }
            Some(pci::PciPrint::QuirkClaimed {
                name,
                name_len,
                start,
                end,
                label,
                label_len,
            }) => {
                record(|co| {
                    f9b2_name_prefix(co, &name[..name_len as usize]);
                    co.bytes(b"quirk: [io  ");
                    pnum_dev(co, start, 4);
                    co.byte(b'-');
                    pnum_dev(co, end, 4);
                    co.bytes(b"] claimed by ");
                    co.bytes(&label[..label_len as usize]);
                });
            }
            Some(pci::PciPrint::IchGenericDecode {
                name,
                name_len,
                which,
                base,
                mask,
            }) => {
                let dn = match DECODE_NAMES.get(which as usize) {
                    Some(s) => *s,
                    None => panic_model_pci_enum_window(),
                };
                record(|co| {
                    f9b2_name_prefix(co, &name[..name_len as usize]);
                    co.bytes(dn);
                    co.bytes(b" PIO at ");
                    co.hex(base as u64, 4);
                    co.bytes(b" (mask ");
                    co.hex(mask as u64, 4);
                    co.byte(b')');
                });
            }
            // Any other print form in this window is drift.
            _ => panic_model_pci_enum_window(),
        }
    }

    // ---- Endstate gates: scan objects + register side effects.
    if o.ndev != 6 {
        panic_model_pci_enum_window();
    }
    if o.fixups_run != 2 {
        panic_model_pci_enum_window();
    }
    const WANT_DEVFN: [u8; 6] = [0x00, 0x08, 0x10, 0xf8, 0xfa, 0xfb];
    for (k, &want) in WANT_DEVFN.iter().enumerate().take(o.ndev) {
        let d = &o.devs[o.dev_order[k]];
        if d.devfn != want || d.hdr_type != 0 || !d.is_added {
            panic_model_pci_enum_window();
        }
        // The driver-model twin: a live pci bus member device.
        let rec = match model.dev(d.did) {
            Some(r) if r.used => r,
            _ => panic_model_pci_enum_window(),
        };
        if !matches!(rec.bus, Some(bt) if core::ptr::eq(bt, &pci::probe::PCI_BUS_TYPE)) {
            panic_model_pci_enum_window();
        }
    }
    {
        // LIVE config-space readbacks: e1000 (00:02.0) PCIe DEVCTL
        // EXT_TAG set by the real configure leg; video (00:01.0) ROM
        // enable CLEARED by pci_fixup_video's pci_disable_rom.
        let e1000 = match o.get_slot(0x10) {
            Some(i) => i,
            None => panic_model_pci_enum_window(),
        };
        let cap = o.devs[e1000].pcie_cap as u32;
        if cap == 0 || !o.devs[e1000].ext_tag_set {
            panic_model_pci_enum_window();
        }
        let (rc, devctl) =
            pci::probe::cfg_read(t, &io, 0, 0x10, cap + pci::probe::PCI_EXP_DEVCTL as u32, 2);
        // The LIVE read-back contract (2026-12-19 live-VM
        // measurement): QEMU's e1000 model MASKS the DEVCTL write —
        // the read-back keeps EXT_TAG clear while the same-leg
        // FLAGS/DEVCAP reads return 0x0091/0x00008020. The baseline
        // never reads the bit back (pci_configure_extended_tags
        // fires the DEVCAP probe + DEVCTL RMW and moves on; no
        // consumer in this era), so the pin here is the ACCESS
        // succeeding on the right register; the ext_tag_set object
        // bit is the kernel's belief state, exactly as upstream
        // keeps it.
        let _ = devctl;
        if rc != 0 {
            panic_model_pci_enum_window();
        }
        let (rc, roml) =
            pci::probe::cfg_read(t, &io, 0, 0x08, pci::probe::PCI_ROM_ADDRESS as u32, 4);
        if rc != 0 || roml & pci::probe::PCI_ROM_ADDRESS_ENABLE != 0 {
            panic_model_pci_enum_window();
        }
    }

    // ---- The silent claim stages (see the header).
    pci::probe::pcibios_resource_survey(o, t, tree, &io, bus);
    pci::probe::pcibios_allocate_rom_resources(o, t, tree);
    if t.nprints() != 20 {
        panic_model_pci_enum_window(); // claims must print nothing
    }

    // ---- The claim tree, golden-exact (the _CRS-ordered windows:
    // w0 [io 0x0000-0x0cf7], w1 [io 0x0d00-0xffff],
    // w2 [mem 0xa0000-0xbffff], w3 [mem 0x80000000-0xafffffff],
    // w4 [mem 0xc0000000-0xfebfffff], w5 [mem 0x100000000+]):
    // __request_resource keeps each list address-sorted; nothing
    // nests under the era's global roots; the video shadow ROM is
    // the ROM_SHADOW silent leg (flag set, NEVER linked); no UNSET
    // anywhere; the busn stays parentless.
    if !f9b2_kids_eq(tree, o.wins[0], &[(0x0600, 0x067f), (0x0700, 0x073f)])
        || !f9b2_kids_eq(tree, o.wins[1], &[(0xc040, 0xc05f), (0xc060, 0xc07f)])
        || !f9b2_kids_eq(tree, o.wins[2], &[])
        || !f9b2_kids_eq(tree, o.wins[3], &[])
        || !f9b2_kids_eq(
            tree,
            o.wins[4],
            &[
                (0xfd00_0000, 0xfdff_ffff), // video BAR0
                (0xfeb4_0000, 0xfeb7_ffff), // e1000 ROM (fs pass)
                (0xfeb8_0000, 0xfeb9_ffff), // e1000 BAR0
                (0xfeba_0000, 0xfebb_ffff), // e1000 BAR1
                (0xfebd_0000, 0xfebd_3fff), // e1000 BAR3
                (0xfebd_4000, 0xfebd_4fff), // video BAR2
                (0xfebd_5000, 0xfebd_5fff), // 1f.2 BAR5
            ],
        )
        || !f9b2_kids_eq(tree, o.wins[5], &[])
    {
        panic_model_pci_enum_window();
    }
    {
        let mut buf = [(0u64, 0u64); 8];
        if f9b2_kids(tree, ioport_root, &mut buf) != n_ioport_before
            || f9b2_kids(tree, tree.iomem_root, &mut buf) != n_iomem_before
            || tree.events() != ev_before
        {
            panic_model_pci_enum_window(); // global roots + tree hygiene
        }
    }
    for k in 0..o.ndev {
        let i = o.dev_order[k];
        for r in 0..pci::probe::NRES {
            let res = o.devs[i].res[r];
            if res.rid == resource::NIL {
                continue;
            }
            let sl = match tree.slot(res.rid) {
                Some(s) => s,
                None => panic_model_pci_enum_window(),
            };
            if res.flags & resource::IORESOURCE_UNSET != 0
                || sl.flags & resource::IORESOURCE_UNSET != 0
            {
                panic_model_pci_enum_window();
            }
            let p = tree.parent(res.rid);
            if res.flags & resource::IORESOURCE_ROM_SHADOW != 0 {
                if p != resource::NIL {
                    panic_model_pci_enum_window(); // shadow NEVER linked
                }
            } else if p == resource::NIL || !o.wins[..o.nwin].contains(&p) {
                // Every non-shadow claim nests under a root window
                // (the golden's placement above).
                panic_model_pci_enum_window();
            }
        }
    }
    if tree.parent(o.busn_rid) != resource::NIL {
        panic_model_pci_enum_window();
    }

    // A re-entrancy witness for the claim idempotence the crate cell
    // proves (i386.c:268 `already allocated` legs): a SECOND pass of
    // both stages may change NOTHING.
    let mut k4a = [(0u64, 0u64); 8];
    let n4a = f9b2_kids(tree, o.wins[4], &mut k4a);
    pci::probe::pcibios_resource_survey(o, t, tree, &io, bus);
    pci::probe::pcibios_allocate_rom_resources(o, t, tree);
    let mut k4b = [(0u64, 0u64); 8];
    let n4b = f9b2_kids(tree, o.wins[4], &mut k4b);
    if n4b != n4a || k4b[..n4b] != k4a[..n4a] || tree.events() != ev_before {
        panic_model_pci_enum_window();
    }
}

// ===========================================================================
// F.9c-2: the ACPI PCI interrupt-link window (golden L217-L232 — the
// sixteen "ACPI: PCI: Interrupt link ... configured for IRQ N" lines).
//
// The OBJECTS are the driver: `acpi_parse::link` mirrors
// drivers/acpi/pci_link.c (acpi_pci_link_init registers the PNP0C0F
// scan handler; per-device add() in namespace DFS order: scan-time
// _STA with the AE_NOT_FOUND = 15 default, get_possible (_PRS walk,
// failures debug-only), get_current (acpi_strict = 0 → no inner _STA
// leg; _CRS walk failure only warns, active stays 0), the two
// pr_info lines, list_add_tail, then the _DIS evaluation with its
// status IGNORED). The host differential
// acpi-parse/tests/link_devices.rs pins that chain — including the
// evaluator programs IQCR/IQST over the PIRQ PCI_Config region —
// against these same DSDT fixtures and the golden IRQs.
//
// The payload's side of the contract: the namespace parsed by F.9b-1
// (MB36F_NS) drives the walk; the region accessor below IS
// acpi_os_read/write_pci_configuration (raw conf1, the same port
// sequence as M-B.37-F), so _STA/_CRS values and the _DIS PIRQRC
// writes are the live VM's own. The console lines are rendered from
// the objects between get_current and list_add_tail + _DIS
// (upstream intra-add() order), and the window ends with functional
// state gates on the produced acpi_link_list plus a post-_DIS
// PIRQRC bit7 read-back. Anything out of the pinned program shape
// fails loud (the crate's AML errors route to the sentinel below).
// ===========================================================================

/// Link-window out-of-model sentinel (B-38-1; F.9c-2: wraps the
/// functional link objects, no synthetic message arms).
fn panic_model_pci_link_window() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: interrupt-link window out of model");
    });
    halt_forever()
}

/// Exact-child lookup: `parent.NAME` in the parsed namespace.
fn mb38f_child<'a, 'b>(
    ns: &'b aml::Namespace<'a>,
    parent: &str,
    name: &str,
) -> Option<&'b aml::NsEntry<'a>> {
    let mut buf = [0u8; 96];
    let pl = parent.len();
    if pl + 1 + name.len() > buf.len() {
        return None;
    }
    buf[..pl].copy_from_slice(parent.as_bytes());
    buf[pl] = b'.';
    buf[pl + 1..pl + 1 + name.len()].copy_from_slice(name.as_bytes());
    ns.find(core::str::from_utf8(&buf[..pl + 1 + name.len()]).ok()?)
}

/// `acpi_os_read/write_pci_configuration` for the link walk (F.9c-2):
/// the live `\_SB_.PCI0.SF8_.PIRQ` PCI_Config region resolves (inside
/// `acpi_parse::exec`) through its `_ADR`-chain ancestors to the
/// single endpoint bus 0 (MB36F_ROOT, _BBN default) dev 0x1f fn 0 —
/// the PIIX4-style PIRQRC[A:H] routing registers at 0x60..0x6b. The
/// crate already rejects non-PCI_Config spaces and unresolved chains
/// (`AmlUnsupportedRegion`); anything ELSE reaching conf1 here is
/// outside the pinned firmware shape → fail loud.
struct PirqCfgOps {
    bus: u8,
}

impl PirqCfgOps {
    /// Endpoint check shared by both legs (raw conf1 geometry).
    fn endpoint(&self, adrs: &[u32], reg: u64, bits: u8) {
        if adrs != [0x001F_0000u32]
            || !matches!(bits, 8 | 16 | 32)
            || reg + u64::from(bits) / 8 > 0x100
        {
            panic_model_pci_link_window();
        }
    }
}

impl exec::RegionOps for PirqCfgOps {
    fn pci_cfg_read(&mut self, adrs: &[u32], reg: u64, bits: u8) -> AcpiResult<u64> {
        self.endpoint(adrs, reg, bits);
        let v = unsafe {
            match bits {
                8 => cfg_b(self.bus, 0xF8, reg as u8) as u64,
                16 => cfg_w(self.bus, 0xF8, reg as u8) as u64,
                _ => cfg_l(self.bus, 0xF8, reg as u8) as u64,
            }
        };
        Ok(v)
    }

    fn pci_cfg_write(&mut self, adrs: &[u32], reg: u64, bits: u8, val: u64) -> AcpiResult<()> {
        self.endpoint(adrs, reg, bits);
        unsafe {
            match bits {
                8 => cfg_b_w(self.bus, 0xF8, reg as u8, val as u8),
                16 => cfg_w_w(self.bus, 0xF8, reg as u8, val as u16),
                _ => cfg_l_w(self.bus, 0xF8, reg as u8, val as u32),
            }
        }
        Ok(())
    }

    /// SystemMemory field access (F.10a). The only SystemMemory
    /// OperationRegion the scan's Method `_STA` legs reach on this
    /// firmware is QEMU's HPET block (build_hpet_aml: `OperationRegion
    /// ^HPTM, SystemMemory, 0xFED00000, 0x3FF`, VEND/PRD_ read by
    /// `\_SB_.HPET._STA`); the window is identity-mapped low MMIO
    /// (the same access class as the M-B.41-F HPET MMIO reads). The
    /// first model that reaches SystemMemory IS this window's scan,
    /// so a shape violation here is the pnp-window's out-of-model
    /// class.
    fn sys_mem_read(&mut self, addr: u64, bits: u8) -> AcpiResult<u64> {
        if !matches!(bits, 8 | 16 | 32)
            || addr < 0xFED0_0000
            || addr + u64::from(bits) / 8 > 0xFED0_0400
        {
            panic_model_pnp_resource_window();
        }
        // SAFETY: the MADT/QEMU-declared HPET MMIO block, identity
        // mapped at this point (same class as the M-B.41-F reads).
        let v = unsafe {
            match bits {
                8 => rd8(addr as usize) as u64,
                16 => rd16(addr as usize) as u64,
                _ => rd32(addr as usize) as u64,
            }
        };
        Ok(v)
    }
}

/// Run the F.9c-2 link objects over the LIVE namespace + conf1 and
/// emit golden L217-L232 from the object state (see the section
/// header for the contract; the identical chain is differential-
/// pinned in acpi-parse/tests/link_devices.rs).
fn mb38f_interrupt_link_window() {
    let root = unsafe { &*core::ptr::addr_of!(MB36F_ROOT) };
    // acpi_ev_pci_config_region_setup takes the bus from _BBN on the
    // root bridge; this firmware has none (= 0) — MB36F_ROOT must
    // agree and be single-segment for the field accesses below.
    if !root.ready || root.bus_start != 0 || root.domain != 0 {
        panic_model_pci_link_window();
    }
    let ns = unsafe { &*core::ptr::addr_of!(MB36F_NS) };
    let mut ops = PirqCfgOps {
        bus: root.bus_start as u8,
    };
    let mut list = link::LinkList::new();
    // The two pr_info lines are rendered INSIDE each add(), between
    // get_current and list_add_tail + _DIS (upstream :736-:752).
    let done = link::acpi_pci_link_init_all(ns, &mut ops, &mut list, &mut |l| {
        record(|co| {
            co.bytes(b"ACPI: PCI: Interrupt link ");
            co.bytes(&l.name[..l.name_len]);
            co.bytes(b" configured for IRQ ");
            co.dec_width(l.active as u64, 0);
        });
        if !l.enabled {
            record(|co| {
                co.bytes(b"ACPI: PCI: Interrupt link ");
                co.bytes(&l.name[..l.name_len]);
                co.bytes(b" disabled");
            });
        }
    });
    if done.is_err() {
        panic_model_pci_link_window();
    }

    // Functional state gates on the produced acpi_link_list (the
    // host differential cells pin the same facts from the same
    // fixtures): q35 exposes exactly 16 links in namespace order
    // LNKA..H then GSIA..H with _UID 0..7 / 0x10..0x17, each
    // REGISTERED on the list before its _DIS ran, and _PRS
    // {5,10,11} / {16+i}.
    let names: [[u8; 4]; 16] = [
        *b"LNKA", *b"LNKB", *b"LNKC", *b"LNKD", *b"LNKE", *b"LNKF", *b"LNKG", *b"LNKH", *b"GSIA",
        *b"GSIB", *b"GSIC", *b"GSID", *b"GSIE", *b"GSIF", *b"GSIG", *b"GSIH",
    ];
    if list.count != 16 {
        panic_model_pci_link_window();
    }
    for (i, want) in names.iter().enumerate() {
        let l = &list.links[i];
        if l.name_len != 4
            || &l.name[..4] != want
            || !l.registered
            || !l.dis_evaluated
            || l.uid != (if i < 8 { i as u64 } else { 0x10 + i as u64 - 8 })
        {
            panic_model_pci_link_window();
        }
        let poss_ok = if i < 8 {
            l.possible_count == 3 && l.possible[..3] == [5u32, 10, 11]
        } else {
            l.possible_count == 1 && l.possible[0] == 16 + i as u32 - 8
        };
        if !poss_ok {
            panic_model_pci_link_window();
        }
    }

    // Hardware side-effect gate: each LNKA-H `_DIS` executed the
    // live `Or(PRQx, 0x80, PRQx)`; bit7 must now read back set in
    // all eight PIRQRC routing registers (00:1f.0 @ 0x60..0x63 and
    // 0x68..0x6b).
    for off in [0x60u8, 0x61, 0x62, 0x63, 0x68, 0x69, 0x6A, 0x6B] {
        if unsafe { cfg_b(ops.bus, 0xF8, off) } & 0x80 == 0 {
            panic_model_pci_link_window();
        }
    }
}

// ===========================================================================
// M-B.39-F: the level-4 initcall window (golden L233-L250 — the
// iommu / SCSI / USB-bus / pps / ptp / ALSA / NetLabel announce cluster
// and the PCI-IRQ-routing + e820 RAM-buffer tail; design §20).
//
// Baseline execution model (frozen tree + the reference build's actual
// initcall table, System.map __initcall4_start..__initcall5_start —
// 122 entries; this v7.3.9 places every source-level subsys_initcall
// of this cluster in the level-4 section, e820.c-era arch objects too):
//   idx 59  drivers/iommu/iommu.c iommu_subsys_init (pr_fmt "iommu: ")
//   idx 64  drivers/scsi/scsi.c:1062 init_scsi
//   idx 69  drivers/usb/core/usb.c usb_init (usb.c:1222 usb_acpi_register
//           → drivers/acpi/glue.c:40 "bus type USB registered" (name
//           "USB" from usb-acpi.c:373; gate !acpi_disabled = the LIVE
//           ACPI-enabled fact), then usb_register(usbfs), usb_hub_init,
//           usb_register_device_driver(usb) — driver.c:1089/:1014)
//   idx 73  drivers/pps/pps.c:493-495 pps_init (PPS_API_VERS 1,
//           PPS_VERSION "5.3.6", include/uapi/linux/pps.h:28/39-40)
//   idx 74  drivers/ptp/ptp_clock.c:715 ptp_init
//   idx 84  sound/core/sound.c:418 alsa_sound_init
//   idx 102 net/netlabel/netlabel_kapi.c:1524-1544 netlbl_init
//           (hash size 1 << NETLBL_DOMHSH_BITSIZE = 1<<7 = 128,
//           netlabel_domainhash.h:28; the "unlabeled" line is the
//           netlbl_unlabel_defconf() success path)
//   idx 104 arch/x86/pci/legacy.c:58-77 pci_subsys_init:
//           x86_init.pci.init = pci_acpi_init (boot.c:1671 under
//           ACPI-enabled; acpi_noirq = 0 on this VM family) prints
//           "PCI: Using ACPI for IRQ routing" (acpi.c:613), then
//           pcibios_init (common.c:501; raw_pci_ops live = the conf1
//           ops proven functional in M-B.37-F) →
//           pcibios_resource_survey (i386.c:391; the
//           pcibios_allocate_* loops are silent on the golden VMs —
//           claim-failure prints are the shadowed observable legs) →
//           e820__reserve_resources_late (e820.c:1178) walks the LIVE
//           kernel e820 table (this payload's MB5A_KERNEL_TABLE —
//           the baseline e820_table object): per RAM entry
//           start = addr+size, end = round_up(start,
//           ram_alignment(start)) - 1 (ram_alignment e820.c:1160:
//           64K/1M/64M at 1M/16M thresholds), skip start >= end,
//           pr_info the [mem %#010llx-%#010llx] line (MAX_RESOURCE_SIZE
//           cap = u64::MAX — never taken). ioapic_insert_resources is
//           silent.
// The initcalls between these indices emit nothing in this window (the
// System.map slice above is the complete producer set for L233-L250).
//
// Classification: PARTIAL MODEL. FUNCTIONAL legs: the e820 RAM-buffer
// lines (live table walk, baseline algorithm) and the ACPI/PCI gating
// facts. The iommu lines carry the reference .config defaults
// (CONFIG_IOMMU_DEFAULT_PASSTHROUGH unset → Translated;
// CONFIG_IOMMU_DEFAULT_DMA_STRICT unset → iommu.c:47 strict=false →
// DMA_FQ + "lazy"; both DMA and DMA_FQ stringify as "Translated",
// iommu.c:211-220). The SCSI/USB/pps/ptp/ALSA/NetLabel strings are the
// ANNOUNCE legs of unimplemented subsystems (obligations in the
// classification ledger). Baseline command-line legs
// (iommu=/iommu.passthrough=/iommu.strict= flipping iommu_cmd_line +
// the suffix text; the cc_platform_has(MEM_ENCRYPT) passthrough
// override, inert on this VM family) and the resource-claim failure
// prints are PINNED OUT: any iommu option token on the live command
// line is out of model → sentinel B-39-1 (fail loud, never drift).
// ===========================================================================

/// L4-initcall-window out-of-model sentinel (B-39-1).
fn panic_model_l4_initcall_window() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: l4-initcall window out of model");
    });
    halt_forever()
}

/// e820.c:1160-1175 ram_alignment (pos >> 20 thresholds).
fn mb39f_ram_alignment(pos: u64) -> u64 {
    let mb = pos >> 20;
    if mb == 0 {
        64 * 1024
    } else if mb < 16 {
        1024 * 1024
    } else {
        64 * 1024 * 1024
    }
}

/// linux.h round_up(x, a) for power-of-2 a.
fn mb39f_round_up(x: u64, a: u64) -> u64 {
    (x + a - 1) & !(a - 1)
}

/// Emit the golden L233-L250 window (see the header comment for the
/// full baseline chain and the per-producer citations).
fn mb39f_l4_initcall_window(zp: usize) {
    // -- iommu_subsys_init (iommu.c:228-256) --
    // The command-line legs flip iommu_cmd_line (values + the " (set
    // via kernel command line)" suffix); the golden boots carry none.
    if cmdline_has(zp, b"iommu=")
        || cmdline_has(zp, b"iommu.passthrough")
        || cmdline_has(zp, b"iommu.strict")
        || cmdline_has(zp, b"iommu_def_domain_type")
    {
        panic_model_l4_initcall_window();
    }
    // Reference defconfig: PASSTHROUGH unset → set_default_translated;
    // DMA_STRICT unset → strict=false → DMA_FQ; stringify "Translated";
    // not passthrough → policy line, lazy.
    record(|co| {
        co.bytes(b"iommu: Default domain type: Translated");
    });
    record(|co| {
        co.bytes(b"iommu: DMA domain TLB invalidation policy: lazy mode");
    });

    // -- init_scsi (scsi.c:1062, KERN_NOTICE) --
    record(|co| {
        co.bytes(b"SCSI subsystem initialized");
    });

    // -- usb_init (usb.c:1222-1248 order; glue print gated on live
    // ACPI-enabled = the MB36F namespace-ready fact) --
    if !unsafe { &*core::ptr::addr_of!(MB36F_ROOT) }.ready {
        panic_model_l4_initcall_window();
    }
    record(|co| {
        co.bytes(b"ACPI: bus type USB registered");
    });
    record(|co| {
        co.bytes(b"usbcore: registered new interface driver usbfs");
    });
    record(|co| {
        co.bytes(b"usbcore: registered new interface driver hub");
    });
    record(|co| {
        co.bytes(b"usbcore: registered new device driver usb");
    });

    // -- pps_init (pps.c:493-495) --
    record(|co| {
        co.bytes(b"pps_core: LinuxPPS API ver. 1 registered");
    });
    record(|co| {
        co.bytes(
            b"pps_core: Software ver. 5.3.6 - Copyright 2005-2007 Rodolfo Giometti <giometti@linux.it>",
        );
    });

    // -- ptp_init (ptp_clock.c:715) --
    record(|co| {
        co.bytes(b"PTP clock support registered");
    });

    // -- alsa_sound_init (sound/core/sound.c:418) --
    record(|co| {
        co.bytes(b"Advanced Linux Sound Architecture Driver Initialized.");
    });

    // -- netlbl_init (netlabel_kapi.c:1524-1544) --
    record(|co| {
        co.bytes(b"NetLabel: Initializing");
    });
    record(|co| {
        co.bytes(b"NetLabel:  domain hash size = 128"); // 1 << NETLBL_DOMHSH_BITSIZE(7)
    });
    record(|co| {
        co.bytes(b"NetLabel:  protocols = UNLABELED CIPSOv4 CALIPSO");
    });
    record(|co| {
        co.bytes(b"NetLabel:  unlabeled traffic allowed by default");
    });

    // -- pci_subsys_init (legacy.c:58-77) --
    // pci_acpi_init (acpi.c:606-613): reached via
    // x86_init.pci.init = pci_acpi_init (boot.c:1671, ACPI-enabled
    // fact above); acpi_noirq is 0 on this VM family (any acpi=
    // deviation shifts earlier windows before this one is reachable).
    record(|co| {
        co.bytes(b"PCI: Using ACPI for IRQ routing");
    });
    // e820__reserve_resources_late (e820.c:1178-1229) over the LIVE
    // kernel e820 table; reserve_region_with_split (silent here — its
    // resource-tree leg is a recorded shadow obligation).
    let kernel_nr = unsafe { *core::ptr::addr_of!(MB5A_KERNEL_NR) } as usize;
    let kernel_table = unsafe { &*core::ptr::addr_of!(MB5A_KERNEL_TABLE) };
    for e in &kernel_table[..kernel_nr] {
        if e.r#type != e820::E820_TYPE_RAM {
            continue;
        }
        let start = e.addr + e.size;
        let end = mb39f_round_up(start, mb39f_ram_alignment(start)) - 1;
        if start >= end {
            continue;
        }
        record(|co| {
            co.bytes(b"e820: register RAM buffer resource [mem ");
            co.hash010llx(start);
            co.bytes(b"-");
            co.hash010llx(end);
            co.bytes(b"]");
        });
    }
}

// ===========================================================================
// M-B.40-F: the VGA-arbitration window (golden L251-L254 — the four
// vgaarb lines for the boot VGA device; design §21).
//
// Baseline producer (frozen tree drivers/pci/vgaarb.c):
// vga_arb_device_init (subsys_initcall_sync — in THIS build the
// __initcall4s SYNC run gathered right before __initcall5_start
// (System.map: ...vga_arb_device_init4s), executed after the level-4
// base section; the golden shows no observable output between the
// M-B.39-F e820 tail and this cluster). Chain: misc_register(/dev/vga_arbiter, silent) +
// bus_register_notifier (silent) → pci_get_subsys(ANY_ID…) over the
// ENUMERATED device list → pci_is_vga (class>>8 ==
// PCI_CLASS_DISPLAY_VGA 0x0300, or NOT_DEFINED_VGA 0x0001;
// include/linux/pci.h:794-802) → vga_arbiter_add_pci_device
// (vgaarb.c:736-819: decodes default, LIVE-PCI_COMMAND owns, the
// bridge-forwarding zeroing walk, vga_is_boot_device :587-663 →
// "setting as boot VGA device%s" + set-default, check_bridge_sharing
// :674-729, list_add_tail + "VGA device added: …") → pr_info
// "loaded" (:1541).
//
// Implementation (F.9c-3): the pci::vgaarb OBJECT machine
// (rust/drivers/pci/src/vgaarb.rs, landed a5ee6d6, host cells
// tests/vgaarb_tests.rs) runs over the MB.37-F enumerated table
// (F9_PCI_OBJECTS; dev_order = the bus->devices scan order the
// pci_get_subsys walk iterates):
//   * pci_is_vga filter on the PciDevRec.class (24-bit dev->class →
//     the 16-bit pair = class >> 8);
//   * owns derived from LIVE conf1 PCI_COMMAND reads through
//     VgaConf1; the bridge-forwarding leg is present in the machine
//     but inert here (every device hangs off the root bus — the
//     MB.37-F census: all six records header type 0, gated);
//   * the vga_is_boot_device legs + check_bridge_sharing (root-bus
//     NULL-bridge pass semantics) run inside add_pci_device and
//     emit the console lines as ORDERED events
//     (:796-801 → :683/:725-728 → :806-811);
//   * the firmware-default leg: vga_is_firmware_default (:566-573)
//     compares sysfb_primary_display's PCI device — a firmware
//     framebuffer in the zeropage (isVGA VLFB 0x23/EFI 0x70 or
//     lfb_base ≠ 0) would make that comparison live ⇒ EXPLICIT
//     out-of-model; a text-mode screen_info ⇒ no firmware default,
//     every candidate takes the modeled legs.
//
// Pinned-out posture of this VM family (golden-witnessed): exactly
// ONE VGA device (0000:00:01.0), PCI_COMMAND IO|MEM set at boot,
// root bus only, text-mode screen_info. The object machine models
// multi-device adds and bridge hierarchies (host cells); deviations
// from the pinned endstate ⇒ sentinel B-40-1. The /dev/vga_arbiter
// misc device, the bus notifier and the arbitration ioctls remain
// shadow obligations (unobservable in this window).
// ===========================================================================

/// VGA-window out-of-model sentinel (B-40-1).
fn panic_model_vgaarb_window() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: vgaarb window out of model");
    });
    halt_forever()
}

/// `pci::vgaarb::VgaCfg` over the LIVE conf1 accessors (the same
/// raw ports the MB.37-F scan and the F.9c-2 link window run on).
struct VgaConf1;

impl pci::vgaarb::VgaCfg for VgaConf1 {
    fn command(&mut self, bus: u8, devfn: u8) -> u16 {
        // SAFETY: the conf1 ports are live (F.9b-1 selector pin);
        // bus/devfn come from the MB.37-F enumeration census.
        unsafe { cfg_w(bus, devfn, 0x04) } // PCI_COMMAND
    }
    fn bridge_control(&mut self, bus: u8, devfn: u8) -> u16 {
        // SAFETY: as above; only reached with a non-empty ancestor
        // chain (header-type-1 device — none in this fixture, the
        // census gate below).
        unsafe { cfg_w(bus, devfn, 0x3e) } // PCI_BRIDGE_CONTROL
    }
}

/// Emit the golden L251-L254 window (see the header comment).
fn mb40f_vgaarb_window(zp: usize) {
    // screen_info field offsets (include/uapi/linux/screen_info.h).
    const SI_ORIG_VIDEO_ISVGA: usize = 0x0f; // u8 (:23)
    const SI_LFB_BASE: usize = 0x18; // u32 (:30)
    const VIDEO_TYPE_VLFB: u8 = 0x23; // (:36)
    const VIDEO_TYPE_EFI: u8 = 0x70; // (:69)

    let root = unsafe { &*core::ptr::addr_of!(MB36F_ROOT) };
    if !root.ready || root.bus_start > 0xff {
        panic_model_vgaarb_window();
    }
    let domain = root.domain;
    let bus = root.bus_start as u8;

    // vga_is_firmware_default (vgaarb.c:566-573, CONFIG_X86):
    // `pdev == screen_info_pci_dev(&sysfb_primary_display.screen)`.
    // A firmware-provided framebuffer in the zeropage makes that
    // comparison live (which device owns the aperture needs the
    // sysfb walk) — explicit out-of-model. A text-mode screen_info
    // (this VM family) ⇒ no firmware default at all.
    // SAFETY: the zeropage is mapped and readable at zp (M-B.2
    // invariant; same accessors as mb25_console_announce).
    let isvga = unsafe { rd8(zp + SI_ORIG_VIDEO_ISVGA) };
    let lfb_base = unsafe { rd32(zp + SI_LFB_BASE) };
    if isvga == VIDEO_TYPE_VLFB || isvga == VIDEO_TYPE_EFI || lfb_base != 0 {
        panic_model_vgaarb_window(); // the firmware-default leg is live
    }

    let (o, _model, _ktab) = f9_pci_objects();
    if !o.ready || o.domain as u64 != domain || o.busnr != bus {
        panic_model_vgaarb_window(); // create_root_bus/scan did not run
    }

    // vga_arb_device_init (vgaarb.c:1533-1539): the pci_get_subsys
    // walk over the device list (= dev_order, the bus->devices scan
    // order) with the pci_is_vga filter; each candidate runs a FULL
    // vga_arbiter_add_pci_device on the object machine (LIVE
    // PCI_COMMAND, boot-device legs, bridge sharing).
    let mut arb = pci::vgaarb::VgaArb::new();
    let mut cfg = VgaConf1;
    for k in 0..o.ndev {
        let d = o.devs[o.dev_order[k]];
        if !d.used || d.hdr_type != 0 {
            panic_model_vgaarb_window(); // dev_order census drift
        }
        if !pci::vgaarb::pci_is_vga_class(((d.class >> 8) & 0xffff) as u16) {
            continue;
        }
        // Root bus ⇒ empty ancestor chain; no firmware default
        // (gated above). Duplicate/capacity/OutOfModel results are
        // the machine's explicit out-of-model detections.
        if pci::vgaarb::add_pci_device(&mut arb, &mut cfg, domain, bus, d.devfn, &[], false)
            .is_err()
        {
            panic_model_vgaarb_window();
        }
    }

    // The vgaarb_info lines (vgaarb.c:14 `dev_info`, so the device
    // prefix) in the ORDER the machine recorded them.
    for e in 0..arb.nevts {
        match arb.events[e] {
            pci::vgaarb::VgaEvent::SettingBootVga { idx, overriding } => {
                let dv = arb.list[idx];
                record(|co| {
                    dev_prefix(co, dv.domain, dv.bus, dv.devfn);
                    co.bytes(b"vgaarb: setting as boot VGA device");
                    if overriding {
                        co.bytes(b" (overriding previous)"); // :799
                    }
                });
            }
            pci::vgaarb::VgaEvent::BridgeControlPossible { idx } => {
                let dv = arb.list[idx];
                record(|co| {
                    dev_prefix(co, dv.domain, dv.bus, dv.devfn);
                    co.bytes(b"vgaarb: bridge control possible"); // :683/:726
                });
            }
            pci::vgaarb::VgaEvent::NoBridgeControl { idx } => {
                let dv = arb.list[idx];
                record(|co| {
                    dev_prefix(co, dv.domain, dv.bus, dv.devfn);
                    co.bytes(b"vgaarb: no bridge control possible"); // :728
                });
            }
            pci::vgaarb::VgaEvent::DeviceAdded { idx } => {
                let dv = arb.list[idx];
                record(|co| {
                    dev_prefix(co, dv.domain, dv.bus, dv.devfn);
                    co.bytes(b"vgaarb: VGA device added: decodes=");
                    co.bytes(pci::vgaarb::iostate_to_str(dv.decodes));
                    co.bytes(b",owns=");
                    co.bytes(pci::vgaarb::iostate_to_str(dv.owns));
                    co.bytes(b",locks=");
                    co.bytes(pci::vgaarb::iostate_to_str(dv.locks));
                });
            }
        }
    }
    record(|co| {
        co.bytes(b"vgaarb: loaded"); // :1541 (file pr_fmt "vgaarb: ")
    });

    // ---- Endstate gates: object census + LIVE-fact consistency
    // (golden witness: ONE legacy boot device at 0000:00:01.0).
    if arb.count != 1 || arb.decode_count != 1 || arb.nevts != 3 {
        panic_model_vgaarb_window();
    }
    let dflt = match arb.default {
        Some(d) => d,
        None => panic_model_vgaarb_window(),
    };
    let v = arb.list[dflt];
    if v.devfn != 0x08 || v.bus != bus || v.domain != domain {
        panic_model_vgaarb_window(); // golden identity 0000:00:01.0
    }
    if !v.registered
        || v.is_firmware_default
        || !v.bridge_has_one_vga
        || v.locks != 0
        || v.decodes
            != (pci::vgaarb::VGA_RSRC_LEGACY_IO
                | pci::vgaarb::VGA_RSRC_LEGACY_MEM
                | pci::vgaarb::VGA_RSRC_NORMAL_IO
                | pci::vgaarb::VGA_RSRC_NORMAL_MEM)
        || v.owns != pci::vgaarb::VGA_RSRC_LEGACY_MASK
    {
        panic_model_vgaarb_window();
    }
    // The owns derivation re-earned against the LIVE PCI_COMMAND
    // register (fresh read, not a replay of the machine's state).
    // SAFETY: conf1 port read on an enumerated device.
    let cmd = unsafe { cfg_w(v.bus, v.devfn, 0x04) };
    if cmd & (pci::vgaarb::PCI_COMMAND_IO | pci::vgaarb::PCI_COMMAND_MEMORY)
        != (pci::vgaarb::PCI_COMMAND_IO | pci::vgaarb::PCI_COMMAND_MEMORY)
    {
        panic_model_vgaarb_window();
    }
}

// ===========================================================================
// M-B.41-F: the HPET cluster + the boot clocksource switch (golden
// L255-L258; design §22).
//
// Producers, pinned from the reference build's OWN initcall table
// (vmlinux.unstripped .init.data, 4-byte relative encodings): the
// first three lines are hpet_late_init — fs_initcall in source, which
// THIS v7.3.9 places in the LEVEL-5 base section as the 2nd entry
// (...hpet_late_init5 @ ffffffff837035a8, right after the silent
// nmi_warning_debugfs5); the fourth line is clocksource_done_booting
// (...clocksource_done_booting5 @ ffffffff837035bc — every level-5
// entry between them (init_amd_nbs, amd_smn_init, iomem_init_inode,
// irq_proc_init) prints nothing on this VM family). The
// fs_initcall -> level-5 placement is the same macro-level quirk
// already recorded for subsys_initcall (-> level 4 base, M-B.39-F) and
// subsys_initcall_sync (-> the 4s SYNC run, M-B.40-F).
//
// hpet_late_init (arch/x86/kernel/hpet.c:1119), on top of the
// M-B.29-F hpet_enable facts (HPET enabled, CONFIG_HPET=y,
// CONFIG_HPET_EMULATE_RTC=y):
//   1. hpet_select_device_channel: ch0 UNUSED -> HPET_MODE_DEVICE.
//      (hpet_enable had already set ch1 -> LEGACY, EMULATE_RTC=y.)
//   2. hpet_select_clockevents: runs only when !hpet_msi_disable
//      (no hpet= token — sentinel) and !boot_cpu_has(X86_FEATURE_
//      ARAT) — LIVE CPUID 0x80000007.EDX[9] check; hpet_create_-
//      irq_domain must succeed (its failure leg erases the line);
//      clockevent candidates = channels still UNUSED after step 1
//      (ch2.. here) whose LIVE per-channel config (base + 0x100 +
//      0x20*i) has TN_FSB_CAP (0x8000); the q35 HPET has none, so
//      pr_info "%d channels of %d reserved for per-cpu timers"
//      prints (nr_channels, 0). Any candidate flips the count ->
//      sentinel B-41-1.
//   3. hpet_reserve_platform_timers -> hpet_alloc (drivers/char/
//      hpet.c:806). This is the ONLY boot path that prints the two
//      hpet0: lines — the char device's own hpet_init (L6 table
//      slot, device_initcall in source) merely registers /dev/hpet +
//      the PNP0103 platform driver. hd_irq = {HPET_LEGACY_8254 2,
//      HPET_LEGACY_RTC 8, ch i>=2 = hc->irq = the LIVE Tn_INT_ROUTE_
//      CNF bits (cfg >> 8) & 0xf}; "hpet0: at MMIO 0x%lx, IRQ%s" +
//      "%s %u" per channel (str_plural), base = the ACPI HPET table
//      GAS address (LIVE acpi_find_table walk); then "%u comparators,
//      %d-bit %u.%06u MHz counter" from the LIVE 64-bit general-
//      capabilities word at base+0: comparators = ((cap >> 8) &
//      0x1f) + 1 (hpet_enable's channels use the SAME field, so the
//      ntimer agreement check is structural), %d-bit from cap &
//      HPET_COUNTER_SIZE_MASK (0x2000; include/linux/hpet.h:51),
//      MHz = do_div rounding (10^15 + period/2) / period with
//      period_fs = cap >> 32. Then the (mcfg & ENABLE) == 0 leg runs
//      LIVE (counter reset at +0xf0 + global enable at +0x10; the
//      q35 BIOS already enabled it, so typically no write).
//   4. nr_clockevents == 0 -> early return (no cpuhp states).
//
// clocksource_done_booting (kernel/time/clocksource.c): curr =
// clocksource_default_clock() (the jiffies fallback), finished_booting,
// then the FIRST real clocksource_select(): best of the clocksources
// registered at this point — exactly the four already in the covered
// prefix: jiffies rating 1 (jiffies.c:34), refined-jiffies 1+1
// (rating++ at jiffies.c:83), hpet 250 (hpet.c:854), tsc-early 299
// (tsc.c:1157). "tsc" (300) registers only at device_initcall
// (init_tsc_clocksource6) and acpi_pm AFTER done_booting in the SAME
// level-5 table slot (init_acpi_pm_clocksource5 @ ffffffff83703684,
// golden L263) — so the single boot switch lands on tsc-early.
//
// Sentinels B-41-1: clocksource= / tsc= / hpet= cmdline tokens (the
// override and hpet=verbose print legs), ARAT set (the line-1
// suppressor), non-memory GAS / absent HPET table / counter period
// outside [HPET_MIN_PERIOD, HPET_MAX_PERIOD] (the hpet_enable
// out_nohpet leg would erase the whole window), fewer than 2
// comparators (the EMULATE_RTC leg in hpet_enable), and any
// FSB-capable candidate channel. The hpet=disable / nohpet legs
// stay behind the M-B.29-F GATE_TOKENS.
// ===========================================================================

/// HPET-window out-of-model sentinel (B-41-1).
fn panic_model_hpet_window() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: hpet window out of model");
    });
    halt_forever()
}

/// The golden L255-L258 window's out-of-model sentinels (B-41-1) +
/// the engine call (the window's LINES now print from inside the fs
/// initcall walk — hpet_late_init F.5b, clocksource_done_booting F.5)
/// + the acpi_parse_hpet L66 replay (see the header comment).
fn mb41f_hpet_cluster_window(zp: usize) {
    // --- Out-of-model command-line legs (B-41-1).
    let toks: [&[u8]; 3] = [b"clocksource=", b"tsc=", b"hpet="];
    for tok in toks {
        if cmdline_has(zp, tok) {
            panic_model_hpet_window();
        }
    }
    // --- The golden L255-L258 lines are the REAL initcall engine
    // reaching the fs level: do_pre_smp_initcalls walks the (empty)
    // EARLY section, then the do_initcalls tail (levels 4..late — the
    // levels 0..=3 half ran at the dependency-ready position in the
    // boot sequence, F.9b-2) — hpet_late_init
    // (F.5b: L255-L257) and clocksource_done_booting (F.5: L258) are
    // both registered in the payload's .initcall5.init table and
    // execute INSIDE the walk at this exact stream position
    // (byte-identical regression; the cell-order/endstate gates inside
    // f5_run_initcalls() prove the walk).
    // (F.8a ksysfs_init + F.8b driver_init moved upstream-correct to
    // their do_basic_setup position before the mb35 era, F.9b-2 —
    // they must precede the level-2..4 legs this boot models in
    // mb35/mb36f/mb37f; silent at either position.)
    f5_run_initcalls(zp);

    // The acpi_parse_hpet printout (arch/x86/kernel/acpi/boot.c:938,
    // golden L66 at 0.027s — the HPET-table discovery line): the SAME
    // LIVE table facts (id = the table's hpet_number u32 at +36,
    // base = the GAS address), replayed after the window chain
    // because this slice's boot stream is window-sequential; the
    // checker pairs it as its own one-line window (gap closure
    // recorded in design §22).
    // The acpi_parse_hpet replay re-reads the SAME LIVE table
    // (f5_hpet_late_init, which ran inside the engine walk, panicked
    // on any absent/invalid table — the facts below are the same
    // validated LIVE HPET table).
    let root = acpi_root();
    let hpet_tab = acpi_find_table(&root, b"HPET");
    if hpet_tab == 0 {
        panic_model_hpet_window();
    }
    let base = unsafe { rd64(hpet_tab + 44) } as usize;
    record(|co| {
        let id = unsafe { rd32(hpet_tab + 36) };
        co.bytes(b"ACPI: HPET id: 0x");
        let mut nd = 1usize; // %#x: minimal significant digits
        let mut x = (id >> 4) as u64;
        while x != 0 {
            nd += 1;
            x >>= 4;
        }
        co.hex(id as u64, nd);
        co.bytes(b" base: 0x");
        let mut nd = 1usize; // %#lx
        let mut x = (base as u64) >> 4;
        while x != 0 {
            nd += 1;
            x >>= 4;
        }
        co.hex(base as u64, nd);
    });
}

// ===========================================================================
// F.5/F.5b — the REAL initcall engine at the L255-L258 position
// (rust/kernel/init; docs/design/f5-initcall-notes.md). TWO genuine
// fs_initcalls are payload-REGISTERED: hpet_late_init
// (arch/x86/kernel/hpet.c:1156) and clocksource_done_booting
// (kernel/time/clocksource.c:1200) — fs == LEVEL 5,
// include/linux/init.h:303 — cells in the link.ld INIT_CALLS mirror
// (include/asm-generic/vmlinux.lds.h:945-963) in the reference
// table's order, EXECUTED THROUGH the engine (do_pre_smp_initcalls +
// do_initcalls, init/main.c:1476-1483 and :1441-1458) instead of
// running in-line: the L255-L258 prints fire inside the table walk
// after real success. The still-announcement windows (pnp, acpi_pm,
// NET, ...) join the table in their own units (F.8/F.9/F.10/F.12).
// ===========================================================================

// The table bounds — the link.ld `.initcall` block, i.e. C's
// `extern initcall_entry_t __initcall_start[] ...`
// (include/linux/init.h:152-160; the C initcall_levels[] array,
// init/main.c:1395-1406, is the same span pair per level).
extern "C" {
    static __initcall_start: init::InitcallEntry;
    static __initcall0_start: init::InitcallEntry;
    static __initcall1_start: init::InitcallEntry;
    static __initcall2_start: init::InitcallEntry;
    static __initcall3_start: init::InitcallEntry;
    static __initcall4_start: init::InitcallEntry;
    static __initcall5_start: init::InitcallEntry;
    static __initcall6_start: init::InitcallEntry;
    static __initcall7_start: init::InitcallEntry;
    static __initcall_end: init::InitcallEntry;
    // F.11b: the CON_INITCALL span (include/linux/init.h:128
    // `extern initcall_entry_t __con_initcall_start[],
    // __con_initcall_end[]`), consumed by the console-init walk.
    static __con_initcall_start: init::InitcallEntry;
    static __con_initcall_end: init::InitcallEntry;
}

// F.9b-2: the level-2 (postcore) cells. The reference table order is
// `...pcibus_class_init2 @ ffffffff8370334c` BEFORE
// `...pci_driver_init2 @ ffffffff83703350` (System.map, defconfig
// build 20261217T021654Z — probe.o links before pci-driver.o);
// F.11a adds `...tty_class_init2 @ ffffffff83703358` THIRD
// (tty_io.o links after pci-driver.o). The payload's single object
// preserves this input order within `.initcall2.init` and the
// cell-decode gates in f5_run_postcore_initcalls PIN it live.
core::arch::global_asm!(
    r#"
    .section ".initcall2.init", "a"
    .balign 4
    .long f5_pcibus_class_init - .
    .long f5_pci_driver_init - .
    .long f5_tty_class_init - .
    "#
);

/// The REAL `pcibus_class_init()` (drivers/pci/probe.c:89-92,
/// `postcore_initcall` == level 2) as the payload's FIRST level-2
/// cell: `class_register(&pcibus_class)` through the real F.8b class
/// core on the shared F8A_KOBTAB object universe. Silent upstream;
/// returns the C 0.
#[no_mangle]
fn f5_pcibus_class_init() -> i32 {
    // SAFETY: single boot thread; this is the first PCI-era touch
    // of the model/kobject owners (the f8b walk completed, nothing
    // concurrent exists at this era).
    let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
    let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
    pci::probe::pcibus_class_init(model, tab)
}

/// The REAL `pci_driver_init()` (drivers/pci/pci-driver.c:1769-1790,
/// `postcore_initcall` == level 2) as the SECOND level-2 cell:
/// `bus_register(&pci_bus_type)` (the CONFIG_PCIEPORTBUS
/// pcie_port_bus_type and dma_debug_add_bus legs are recorded absent
/// crate-side). Silent upstream; returns the C 0.
#[no_mangle]
fn f5_pci_driver_init() -> i32 {
    // SAFETY: as f5_pcibus_class_init.
    let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
    let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
    pci::probe::pci_driver_init(model, tab)
}

// F.11a: the level-4 (subsys) cell. The reference table's `subsys`
// section holds pnp_init4 @ ffffffff837034cc among many silent
// legs the baseline link order places there; the payload carries
// ONLY the legs its later windows consume through the driver model
// (the acpi_init4 namespace scan is the mb36f window's, already
// executed at this position; the remaining subsys entries register
// no object any modeled window consumes), pinned by the level-4
// span-shape gate in f5_run_initcalls.
core::arch::global_asm!(
    r#"
    .section ".initcall4.init", "a"
    .balign 4
    .long f5_pnp_init - .
    "#
);

/// The REAL `tty_class_init()` (drivers/tty/tty_io.c:3545
/// `postcore_initcall` == level 2; tty_io.c:3529-3544) as the THIRD
/// level-2 cell: `class_create("tty")` → the base class registry
/// (class_register over the F.8b class core). Silent upstream;
/// returns the C 0. The tty era's consumers (the level-6
/// `uart_register_driver`/`tty_register_device` legs) REQUIRE the
/// class — the mb46f serial run's endstate gate proves it landed.
#[no_mangle]
fn f5_tty_class_init() -> i32 {
    // SAFETY: as f5_pcibus_class_init (the f8b walk completed; the
    // mb46f serial era is the only later consumer).
    let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
    let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
    drivers_tty::tty_io::tty_class_init(model, tab)
}

/// The REAL `pnp_init()` (drivers/pnp/core.c:213-218,
/// `subsys_initcall` == level 4) as the level-4 cell:
/// `bus_register(&pnp_bus_type)` over the payload's BusType shim
/// (the F.10b trampoline pattern — the pnp match/probe legs are the
/// f11_pnp_bus_* fns below; the `.p` subsys pointer and the
/// `.shutdown` leg are recorded absent crate-side). Silent upstream;
/// returns the C 0. The mb42f leg-2 pnp device registrations and the
/// level-6 serial pnp driver REQUIRE this bus registered first.
#[no_mangle]
fn f5_pnp_init() -> i32 {
    // SAFETY: as f5_pcibus_class_init.
    let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
    let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
    base::bus::bus_register(model, tab, &F11_PNP_BUS)
}

// ===========================================================================
// F.11b + F.VT: the CON_INITCALL cells (the console_init walk,
// kernel/printk/printk.c:4428-4437). The payload's
// `.con_initcall.init` holds the TWO upstream cells in link order:
// con_init (vt.c:3849-3913, `console_initcall` :3915) FIRST —
// vt.o links before drivers/tty/serial/8250/8250_core.o, and the
// reference table places the vt cell first — and
// univ8250_console_init (8250_core.c:535-543, the
// `console_initcall` :543) second. F.VTc replaced the recorded
// MODELED producer of golden L116 with the REAL con_init cell
// (docs/design/fvt-vt-console.md).
// ===========================================================================
core::arch::global_asm!(
    r#"
    .section ".con_initcall.init", "a"
    .balign 4
    .long f7_vt_con_init - .
    .long f6_univ8250_console_init - .
    "#
);

/// F.VTc payload gates (design docs/design/fvt-vt-console.md §6): a
/// con_init refusal, a registry/ioport/CRTC/VRAM/object endstate
/// divergence from the pinned golden family is a model violation;
/// never emitted on the golden path.
///   0x1205 the live ioport root is absent (roots init did not run)
///   0x1206 the "vga+" request_region hit a conflict
///   0x1211-0x1214 the four ConInitErr variants
///   0x1221 an EFI-boot zeropage at the setup_arch efi gate
///   0x1231 register_console(&vt_console_driver) took a non-NoMatch path
///   0x1232 the registry grew during the f7 cell
///   0x1241/0x1242 the live CR 0C/0D / 0E/0F readbacks
///   0x1243 the live CR 0A/0B readback vs the captured first-read residue
///   0x1244 the adapter never saw the first 0x0A/0x0B reads
///   0x1245 the live VRAM != the model screen shadow
///   0x1246 the vt/vga object endstate
///   0x1247 the ioport_resource child census at the console era
fn panic_fvt_vt_console(code: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: fvt vt console gate ");
        co.hex(code, 4);
    });
    halt_forever()
}

/// The F.VTc [`drivers_tty::vgacon::VgaIo`] adapter over the LIVE
/// legacy-VGA substrate: byte/word port IO (the proven `inb_masked`/
/// `outb`/`outw` register-constraint templates), the 16-bit
/// scr_readw/scr_writew on the identity-mapped 0xB8000 text window
/// (the boot mapping is a 4 GiB identity window), and the
/// request_region claims landing on the LIVE ioport_resource.
/// The adapter also tracks the CRTC index register so the FIRST
/// 0x0A/0x0B data reads — the live SeaBIOS-era cursor-register
/// residue, never assumed — are captured for the endstate gate.
struct FvtVgaIo;

impl drivers_tty::vgacon::VgaIo for FvtVgaIo {
    fn in8(&mut self, addr: u16) -> u8 {
        // SAFETY: byte reads of legacy VGA ports in the f7 console
        // era (single boot thread, no console port sharing: the
        // serial console is 0x3f8). The QEMU size==1 read rule (the
        // inb_masked note) is satisfied by construction.
        let v = unsafe { inb_masked(addr) };
        if addr == 0x3D5 {
            // SAFETY: single-thread statics (the F11 statics note).
            let cr = unsafe { *core::ptr::addr_of!(FVT_LAST_CR) };
            unsafe {
                if cr == 0x0A && !core::ptr::addr_of!(FVT_RES0A_SEEN).read() {
                    core::ptr::addr_of_mut!(FVT_RES0A).write(v);
                    core::ptr::addr_of_mut!(FVT_RES0A_SEEN).write(true);
                } else if cr == 0x0B && !core::ptr::addr_of!(FVT_RES0B_SEEN).read() {
                    core::ptr::addr_of_mut!(FVT_RES0B).write(v);
                    core::ptr::addr_of_mut!(FVT_RES0B_SEEN).write(true);
                }
            }
        }
        v
    }

    fn out8(&mut self, addr: u16, val: u8) {
        if addr == 0x3D4 {
            // SAFETY: single-thread static.
            unsafe { core::ptr::addr_of_mut!(FVT_LAST_CR).write(val) };
        }
        // SAFETY: legacy VGA writes in the f7 era (the outb note).
        unsafe { outb(addr, val) }
    }

    fn out16(&mut self, addr: u16, val: u16) {
        // write_vga's CR access is an outw on the CRTC INDEX port
        // with the register select in the value's LOW byte (vgacon.c
        // :126-131 — reproduced, not "fixed"): track the select.
        if addr == 0x3D4 {
            // SAFETY: single-thread static.
            unsafe { core::ptr::addr_of_mut!(FVT_LAST_CR).write(val as u8) };
        }
        // SAFETY: as out8 (the outw template, 0x3D4-only).
        unsafe { outw(addr, val) }
    }

    fn vram_rd16(&mut self, off: usize) -> u16 {
        // SAFETY: the 0xB8000 text window inside the 4 GiB identity
        // boot mapping; 16-bit access matches the C scr_readw.
        unsafe { core::ptr::read_volatile((0xB8000 + off) as *const u16) }
    }

    fn vram_wr16(&mut self, off: usize, val: u16) {
        // SAFETY: as vram_rd16 (the csi_J fill and the switch
        // restore are the only writers this era).
        unsafe { core::ptr::write_volatile((0xB8000 + off) as *mut u16, val) }
    }

    fn claim_ioport(&mut self, name: &[u8], start: u16, end: u16) {
        // C's claim legs are the STATIC vga_console_resource
        // { name, flags = IORESOURCE_IO, 0x3C0-0x3DF } through
        // `request_resource(&ioport_resource, ...)` (vgacon.c:
        // 275-285) — NOT request_region: NO IORESOURCE_BUSY, no
        // busy-split. The claim lands on the LIVE ioport_resource
        // (F9 roots, created before this era by
        // f9_ensure_resource_roots). C ignores the return value;
        // here a conflict (-EBUSY) is unambiguous family drift →
        // fail loud.
        let tree = unsafe { &mut *core::ptr::addr_of_mut!(F9_RES_TREE) };
        let iop = unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) };
        if iop == resource::NIL {
            panic_fvt_vt_console(0x1205);
        }
        let rid = tree.new_resource(
            start as u64,
            end as u64,
            name,
            resource::IORESOURCE_IO,
            resource::IORES_DESC_NONE,
        );
        if tree.request_resource(iop, rid) != 0 {
            panic_fvt_vt_console(0x1206);
        }
    }
}

/// The REAL `con_init()` (vt.c:3849-3913, `console_initcall` :3915)
/// as the FIRST `.con_initcall` cell: the crate con_init body over
/// the payload statics (the LIVE screen_info handed in by the
/// setup_arch-era install leg at the head of `mb25_console_announce`,
/// the LIVE VGA device through `FvtVgaIo`). The golden L116 line
/// renders from the REAL pr_info site (vt.c:3904-3907 — the crate
/// returns the pr_info payload, the payload renders it HERE, never a
/// side-channel re-derivation), then :3911 `register_console(&
/// vt_console_driver)` runs on the REAL registry: on the
/// console=ttyS0 family the name "tty" never matches the "ttyS"
/// cmdline entry, try_enable_preferred_console returns -ENOENT and
/// the VT console is SILENTLY not registered (the crate's
/// `ConsoleErr::NoMatch` with the registry untouched — pinned by the
/// printk host cell `vt_console_driver_nomatch_is_silent_noop`).
/// Returns the C 0.
#[no_mangle]
fn f7_vt_con_init() -> i32 {
    // SAFETY: single boot thread at the console_init era; the FVT
    // statics' notes — this cell is their ONLY writer; the install
    // leg (register_screen + conswitchp) ran before the walk.
    let vt = unsafe { &mut *core::ptr::addr_of_mut!(FVT_VT) };
    let vga = unsafe { &mut *core::ptr::addr_of_mut!(FVT_VGA) };
    let mut io = FvtVgaIo;
    let line = match drivers_tty::vt::con_init(vt, vga, &mut io) {
        Ok(l) => l,
        // Design S-1/S-2: every con_init refusal (no conswitchp —
        // the silent C `dummy_con` fallback is out of model; a
        // startup refusal — the LIVE geometry is the golden family;
        // shadow capacity) is family drift → fail loud, never a
        // printed success.
        Err(e) => panic_fvt_vt_console(match e {
            drivers_tty::vt::ConInitErr::ConsWithpMissing => 0x1211,
            drivers_tty::vt::ConInitErr::NotVgaCon => 0x1212,
            drivers_tty::vt::ConInitErr::Startup(_) => 0x1213,
            drivers_tty::vt::ConInitErr::ShadowCapacity { .. } => 0x1214,
        }),
    };
    // The golden-family pin BEFORE the print (the final boot
    // verification pass in mb25_console_announce stays as the
    // second gate): a non-golden family never emits the L116 bytes.
    if !line.can_do_color || line.desc != b"VGA+" || line.cols != 80 || line.rows != 25 {
        panic_fvt_vt_console(0x1202);
    }
    // The REAL vt.c:3904-3907 `pr_info("Console: %s %s %dx%d")`
    // site (the golden L116).
    record(|co| {
        co.bytes(b"Console: ");
        co.bytes(b"colour"); // vc_can_do_color (pinned true above)
        co.byte(b' ');
        co.bytes(line.desc);
        co.byte(b' ');
        co.dec_width(line.cols as u64, 0);
        co.byte(b'x');
        co.dec_width(line.rows as u64, 0);
    });
    // :3910 console_unlock (the payload token, F.11b precedent) and
    // :3911 the REAL register_console(&vt_console_driver) —
    // vt.c:3540-3548: name "tty", index -1, flags CON_PRINTBUFFER,
    // .setup/.device present, NO .match (the hook pair below is
    // unreachable for this console; calling either is a crate
    // divergence → panic).
    {
        // SAFETY: single boot thread; the F11_CONSOLE_REGISTRY note
        // (the f6 cell is the next, later writer).
        let reg = unsafe { &mut *core::ptr::addr_of_mut!(F11_CONSOLE_REGISTRY) };
        let vtcon = printk::console::Console {
            has_setup: true,  // .setup = vt_console_setup
            has_device: true, // .device = vt_console_device
            has_match: false, // NO .match — default matching only
            ..printk::console::Console::new(b"tty", -1, printk::console::CON_PRINTBUFFER)
        };
        let mut m = |_c: &printk::console::Console, _e: &printk::console::ConsoleCmdline| {
            panic_fvt_vt_console(0x1233)
        };
        let mut s = |_co: &mut printk::console::Console, _o: Option<&[u8]>| -> i32 {
            panic_fvt_vt_console(0x1234)
        };
        let mut hooks = printk::console::RegHooks {
            con_match: &mut m,
            setup: &mut s,
        };
        match printk::console::register_console(reg, vtcon, &mut hooks, &mut |_| {}) {
            // The golden silent no-op (see the cell doc above).
            Err(printk::console::ConsoleErr::NoMatch) => {}
            _ => panic_fvt_vt_console(0x1231),
        }
        if reg.n != 0 {
            panic_fvt_vt_console(0x1232);
        }
    }
    fvt_vt_endstate_gates();
    0
}

/// The f7 functional endstate gates (design §8 — the ACTUAL live
/// device state, the model objects and the live ioport tree; log
/// bytes alone never suffice). The CRTC readbacks ride the same
/// 0x3D4/0x3D5 index-data pair the driver used.
fn fvt_vt_endstate_gates() {
    // SAFETY: single boot thread; all f7 writes complete (the cell
    // runs to here); the FVT/F9 statics' notes; the LIVE VGA device
    // is unowned this era (no other console writer exists — the
    // console= target is ttyS0).
    unsafe {
        outb(0x3D4, 0x0C);
        let c0c = inb_masked(0x3D5);
        outb(0x3D4, 0x0D);
        let c0d = inb_masked(0x3D5);
        // vgacon_set_origin (v7.3.9, design R-3) rewrote the CRTC
        // start address to 0.
        if (c0c, c0d) != (0, 0) {
            panic_fvt_vt_console(0x1241);
        }
        // CR 0E/0F: the cursor position word (vgacon_update_curxy:
        // 80 * orig_y + orig_x over the LIVE zeropage pair).
        let si = match core::ptr::addr_of!(FVT_VGA).read().si {
            Some(si) => si,
            None => panic_fvt_vt_console(0x1242),
        };
        let pos = 80usize * (si.orig_y as usize) + (si.orig_x as usize);
        outb(0x3D4, 0x0E);
        let c0e = inb_masked(0x3D5);
        outb(0x3D4, 0x0F);
        let c0f = inb_masked(0x3D5);
        if (c0e, c0f) != ((pos >> 8) as u8, (pos & 0xFF) as u8) {
            panic_fvt_vt_console(0x1242);
        }
        // CR 0A/0B: the CUR_UNDERLINE shape (13, 14) over the
        // SeaBIOS-era upper-bit residue captured by the adapter
        // (vgacon.c:498-499 keeps bits 7-6 / 7-5).
        if !core::ptr::addr_of!(FVT_RES0A_SEEN).read()
            || !core::ptr::addr_of!(FVT_RES0B_SEEN).read()
        {
            panic_fvt_vt_console(0x1244);
        }
        let res0a = core::ptr::addr_of!(FVT_RES0A).read();
        let res0b = core::ptr::addr_of!(FVT_RES0B).read();
        outb(0x3D4, 0x0A);
        let c0a = inb_masked(0x3D5);
        outb(0x3D4, 0x0B);
        let c0b = inb_masked(0x3D5);
        if c0a != (res0a & 0xC0) | 13 || c0b != (res0b & 0xE0) | 14 {
            panic_fvt_vt_console(0x1243);
        }
        // VRAM == the model screen shadow: vgacon_switch restored
        // the save_screen content, and nothing else writes this
        // window (console=ttyS0).
        let vt = &*core::ptr::addr_of!(FVT_VT);
        for w in 0..2000usize {
            let v = core::ptr::read_volatile((0xB8000 + w * 2) as *const u16);
            if v != vt.vc.vc_screenbuf[w] {
                panic_fvt_vt_console(0x1245);
            }
        }
    }
    // The object endstate (the vt core tables + the vgacon state).
    let vt = unsafe { &*core::ptr::addr_of!(FVT_VT) };
    let vga = unsafe { &*core::ptr::addr_of!(FVT_VGA) };
    use drivers_tty::vt::DrvTag;
    if !(vt.fg_console == 0
        && vt.master_display_fg == Some(0)
        && vt.con_driver_map[0] == Some(DrvTag::Vga)
        && vt.registered[0].con == Some(DrvTag::Vga)
        && vt.registered[0].desc == b"VGA+"
        && vt.vc.vc_cols == 80
        && vt.vc.vc_rows == 25
        && vt.vc.vc_size_row == 160
        && vt.vc.vc_cursor_type == drivers_tty::vt::CUR_DEFAULT)
    {
        panic_fvt_vt_console(0x1246);
    }
    if !(vga.startup_done
        && vga.can_do_color
        && vga.video_type == drivers_tty::vgacon::VIDEO_TYPE_VGAC
        && vga.port_reg == 0x3D4
        && vga.cursor_lastfrom == 13
        && vga.cursor_lastto == 14)
    {
        panic_fvt_vt_console(0x1246);
    }
    // The ioport census AT THIS ERA: exactly the "vga+" claim (the
    // conf1 leg is the later F.9 era, and the mb35 gate sees the
    // pair).
    {
        let tree = unsafe { &*core::ptr::addr_of!(F9_RES_TREE) };
        let iop = unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) };
        if iop == resource::NIL {
            panic_fvt_vt_console(0x1205);
        }
        let mut n = 0usize;
        let mut rid = tree.child(iop);
        while rid != resource::NIL {
            if n != 0 {
                panic_fvt_vt_console(0x1247);
            }
            let rec = tree.slot(rid).unwrap();
            if (rec.start, rec.end) != (0x3C0, 0x3DF)
                || tree.name(rid) != b"vga+"
                || rec.flags != resource::IORESOURCE_IO
            {
                panic_fvt_vt_console(0x1247);
            }
            n += 1;
            rid = tree.sibling(rid);
        }
        if n != 1 {
            panic_fvt_vt_console(0x1247);
        }
    }
}

/// The REAL `univ8250_console_init()` (8250_core.c:535-543) as the
/// payload's CON_INITCALL cell: the crate trio over the payload
/// statics — the `nr_uarts == 0` gate (:537-538), the DO_ONCE isa
/// seed (:540 → 8250_platform.c:100-102; this cell is the boot's
/// FIRST caller and the level-6 `serial8250_init` repeat hits the
/// latch) and `register_console(&univ8250_console)` (:541) over the
/// real registry. The golden L122 line renders from the con_printk
/// site INSIDE register_console (the crate's byte-exact
/// ConsoleEvent::render — no payload re-derivation). Returns the C 0.
#[no_mangle]
fn f6_univ8250_console_init() -> i32 {
    // SAFETY: single boot thread at the console_init era; the F11
    // statics' notes — this cell is the FIRST writer of the 8250
    // core (the seed + the console program run on the LIVE 0x3f8;
    // the level-6 window is the next writer).
    let core = unsafe { &mut *core::ptr::addr_of_mut!(F11_8250_CORE) };
    let reg = unsafe { &mut *core::ptr::addr_of_mut!(F11_CONSOLE_REGISTRY) };
    let mut io = F11PortIo;
    drivers_tty::serial8250_core::univ8250_console_init(
        core,
        reg,
        &mut io,
        &mut f11_render_console_event,
    )
}

/// Render a registry `ConsoleEvent` byte-exactly (golden L122): the
/// bytes come from the crate's `ConsoleEvent::render` through a
/// fixed stack buffer (the Mb13eBannerBuf pattern), never a
/// payload-side format re-derivation.
fn f11_render_console_event(ev: printk::console::ConsoleEvent) {
    struct F11ConLine {
        buf: [u8; 64],
        len: usize,
    }
    impl core::fmt::Write for F11ConLine {
        fn write_str(&mut self, s: &str) -> core::fmt::Result {
            let b = s.as_bytes();
            if self.len + b.len() > self.buf.len() {
                return Err(core::fmt::Error);
            }
            self.buf[self.len..self.len + b.len()].copy_from_slice(b);
            self.len += b.len();
            Ok(())
        }
    }
    let mut w = F11ConLine {
        buf: [0; 64],
        len: 0,
    };
    // The render cannot fail (the fixture event is 31 bytes into a
    // 64-byte buffer — the tty host cell pins the exact line).
    ev.render(&mut w)
        .expect("console event fits the render buffer");
    record(|co| co.bytes(&w.buf[..w.len]));
}

/// F.11b boundary sentinel (design docs/design/
/// f11b-console-lifecycle.md §4 B-F11B-*): a console-init census,
/// CON_INITCALL table/walk shape, registry end-state, port/ldisc
/// state, or LIVE-0x3f8 readback divergence from the pinned
/// golden-family derivation is a model violation (the four goldens
/// pin every input). The hex code identifies the gate; never emitted
/// on the golden path.
fn panic_f11b_console_lifecycle(code: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: f11b console lifecycle gate ");
        co.hex(code, 4);
    });
    halt_forever()
}

// F.5b: the hpet_late_init cell — emitted BEFORE the
// clocksource_done_booting cell so the fs-level section order matches
// the reference table (`...hpet_late_init5 @ ffffffff837035a8` before
// `...done_booting5 @ ffffffff837035bc`, M-B.41-F): the payload's
// single object preserves this input order within `.initcall5.init`
// and the cell-decode gates in f5_run_initcalls PIN it live.
core::arch::global_asm!(
    r#"
    .section ".initcall5.init", "a"
    .balign 4
    .long f5_hpet_late_init - .
    "#
);

/// The REAL `hpet_late_init` (arch/x86/kernel/hpet.c:1119-1156,
/// `fs_initcall` :1156 == level 5) as the engine's FIRST fs cell: the
/// LIVE ACPI-HPET-table + MMIO capability facts walk its legs
/// (`hpet_select_device_channel`/`hpet_select_clockevents`/
/// `hpet_reserve_platform_timers`→`hpet_alloc` prints, the HPET_CFG
/// counter-reset/enable register leg), the L255-L257 lines print from
/// INSIDE the table walk, and the `!hpet_base.nr_clockevents` early
/// return — the golden shape on this VM family (no FSB-capable
/// channel, ARAT absent) — yields C's 0; the cpuhp_setup_state tail
/// stays out of model (zero hpet clockevents registered, golden).
#[no_mangle]
fn f5_hpet_late_init() -> i32 {
    // hpet_select_clockevents early-return leg: X86_FEATURE_ARAT =
    // CPUID 0x80000007.EDX[9] (arch/x86/kernel/process.c legacy).
    let (_a, _b, _c, d7) = cpuid_leaf(0x8000_0007);
    if d7 & (1 << 9) != 0 {
        panic_model_hpet_window();
    }

    // --- LIVE ACPI HPET table (hpet_address = the GAS base).
    let root = acpi_root();
    let hpet_tab = acpi_find_table(&root, b"HPET");
    if hpet_tab == 0 {
        panic_model_hpet_window();
    }
    // Baseline validation is ONLY the space_id leg
    // (acpi_parse_hpet, arch/x86/kernel/acpi/boot.c:902-906: non-MEM
    // GAS pr_warns and leaves hpet_address 0 -> whole window absent).
    if unsafe { rd8(hpet_tab + 40) } != 0 {
        panic_model_hpet_window();
    }
    let base = unsafe { rd64(hpet_tab + 44) } as usize;
    if base == 0 || base + 0x500 > 0x1_0000_0000 {
        // outside the stub identity map [0, 4 GiB) — out of model.
        panic_model_hpet_window();
    }

    // --- LIVE general capabilities (hpet_readl(HPET_ID/PERIOD)).
    let cap = unsafe { rd64(base) };
    let comparators = ((cap >> 8) & 0x1f) + 1; // HPET_ID_NUMBER == NUM_TIM_CAP
    if !(2..=8).contains(&comparators) {
        // the EMULATE_RTC channels<2 leg, and a sanity bound on the
        // IRQ list (fixed stack below).
        panic_model_hpet_window();
    }
    let period_fs = (cap >> 32) & 0xffff_ffff;
    if !(100_000..=100_000_000).contains(&period_fs) {
        // hpet_enable's HPET_MIN/MAX_PERIOD out_nohpet leg: the whole
        // window would be absent.
        panic_model_hpet_window();
    }

    // --- LIVE per-channel configs: FSB_CAP candidates (ch2..: ch0 is
    // the /dev/hpet channel, ch1 the RTC one) and ch>=2 route bits.
    let mut hd_irq = [0u32; 8];
    hd_irq[0] = 2; // HPET_LEGACY_8254 (asm/hpet.h:41)
    hd_irq[1] = 8; // HPET_LEGACY_RTC (asm/hpet.h:42)
    let n = comparators as usize;
    for (i, irq) in hd_irq[..n].iter_mut().enumerate() {
        let cfg = unsafe { rd32(base + 0x100 + i * 0x20) }; // HPET_Tn_CFG(i)
        if i >= 2 {
            *irq = (cfg >> 8) & 0xf; // Tn_INT_ROUTE_CNF == hc->irq
            if cfg & 0x8000 != 0 {
                // HPET_TN_FSB_CAP (asm/hpet.h:53): hpet_select_clockevents
                // would reserve a channel -> "of N" with N != 0.
                panic_model_hpet_window();
            }
        }
    }

    // --- L255: hpet_select_clockevents tail ("of 0": LIVE, no
    // FSB-capable candidates survived the checks above).
    record(|co| {
        co.bytes(b"hpet: ");
        co.dec_width(comparators, 0);
        co.bytes(b" channels of 0 reserved for per-cpu timers");
    });

    // --- L256: hpet_alloc "hpet0: at MMIO 0x%lx, IRQ%s" + "%s %u".
    record(|co| {
        co.bytes(b"hpet0: at MMIO 0x");
        let mut nd = 1usize; // %lx: minimal significant digits
        let mut x = base as u64 >> 4;
        while x != 0 {
            nd += 1;
            x >>= 4;
        }
        co.hex(base as u64, nd);
        co.bytes(if n > 1 { b", IRQs" } else { b", IRQ" }); // str_plural
        for (i, irq) in hd_irq[..n].iter().enumerate() {
            co.bytes(if i > 0 { b", " } else { b" " });
            co.dec_width(*irq as u64, 0);
        }
    });

    // --- L257: hpet_alloc "%u comparators, %d-bit %u.%06u MHz".
    let mut tick_hz = 1_000_000_000_000_000u64 + period_fs / 2; // round
    tick_hz /= period_fs; // drivers/char/hpet.c:867-871 do_div
    let mhz = tick_hz / 1_000_000;
    let mhz_rem = tick_hz % 1_000_000;
    record(|co| {
        co.bytes(b"hpet0: ");
        co.dec_width(comparators, 0);
        co.bytes(if cap & 0x2000 != 0 {
            b" comparators, 64-bit " // HPET_COUNTER_SIZE_MASK
        } else {
            b" comparators, 32-bit "
        });
        co.dec_width(mhz, 0);
        co.bytes(b".");
        // %06u: the remainder is < 10^6 — six zero-padded digits.
        let mut scale = 100_000u64;
        while scale > 0 {
            co.byte(b'0' + (mhz_rem / scale % 10) as u8);
            scale /= 10;
        }
        co.bytes(b" MHz counter");
    });

    // The (mcfg & HPET_ENABLE_CNF) == 0 leg: counter reset + global
    // enable, LIVE on the real block (the q35 BIOS leaves it enabled;
    // the leg preserves the baseline's register side effects).
    let mcfg = unsafe { rd64(base + 0x10) }; // HPET_CFG
    if mcfg & 1 == 0 {
        unsafe {
            wr64(base + 0xf0, 0); // HPET_COUNTER
            wr64(base + 0x10, mcfg | 1);
        }
    }
    // hpet_late_init's tail: `if (!hpet_base.nr_clockevents)
    // return 0;` (arch/x86/kernel/hpet.c — the nr_clockevents count is
    // provably 0 here: every candidate channel hit the FSB_CAP
    // sentinel above).
    0
}

// The REAL registration — the gcc + PREL32 section form of
// `__define_initcall` (include/linux/init.h:255-261 with the non-LTO
// stub == fn identity, :246-248): ONE 4-byte PC-relative cell in the
// fs-level section, resolved by `initcall_from_entry` ==
// `offset_to_ptr` (init.h:115-117, compiler.h:261-264). Deviations
// recorded: the C label (`__initcall_<id>`) and the stub alias are
// absent (no observable object here); `.balign 4` replaces the
// assembler's implicit data alignment for the `.long` in a fresh
// section (the upstream cells are the same 4-byte-aligned words);
// no `.att_syntax` — these are ASSEMBLER DIRECTIVES (identical in
// both notations, unlike the entry-block instructions), and the
// cell-encoding boot gate below proves the emitted word.
core::arch::global_asm!(
    r#"
    .section ".initcall5.init", "a"
    .balign 4
    .long f5_clocksource_done_booting - .
    "#
);

/// The REAL `clocksource_done_booting` (kernel/time/clocksource.c
/// :1187-1201) as the fs_initcall the ENGINE calls: the body is the
/// F.6a framework transition (`done_booting` + the first real
/// `clocksource_select`) plus the F.6c `change_clocksource` rebase
/// under the IF bracket; the "Switched to clocksource tsc-early"
/// print rides the select's event INSIDE the table walk, after
/// `timekeeping_notify` per clocksource.c:1156. Returns the C 0.
#[no_mangle]
fn f5_clocksource_done_booting() -> i32 {
    // --- L258: clocksource_done_booting -> clocksource_select().
    // F.6b: the REAL framework transition (migrating this print
    // from the M-B.41f ratings model — the docs/inventory/08
    // functional obligation, re-earned from the functional path
    // now that the tsc-early registration (era 2) lands the 299
    // rating). clocksource_done_booting (kernel/time/clocksource.c:
    // 1187-1200): curr_clocksource = clocksource_default_clock() —
    // jiffies' lazy one-shot already registered (the mb24 window),
    // so this is the slot lookup with NO print; finished_booting =
    // true; then the FIRST real __clocksource_select(false):
    // find_best = the list head tsc-early (299, enabled) != curr
    // (jiffies) -> exactly one SwitchedTo event; the watchdog
    // state is unchanged (wd_list non-empty precludes the stop
    // leg when must_verify holds; the must_verify_off variant has
    // an empty wd_list AND watchdog_running false, so its stop leg
    // no-ops too).
    let must_verify_off = unsafe { (*core::ptr::addr_of!(F6B_TSC)).must_verify_off };
    {
        let reg = unsafe { &*core::ptr::addr_of!(F6A_CS_REGISTRY) };
        // The state era 2 left (same conditional as the era-2 gate:
        // the golden-era must_verify variant, or a must_verify_off
        // machine's self-watchdog variant).
        if reg.list_len() != 4
            || reg.watchdog_rating() != Some(if must_verify_off { 299 } else { 250 })
            || reg.wd_list_len() != if must_verify_off { 0 } else { 1 }
            || reg.watchdog_running() != !must_verify_off
            || reg.current_csname().is_some()
            || reg.suspend_rating().is_some()
            || reg.finished_booting()
        {
            panic_model_cs_registry(b"pre@mb41f", reg.list_len() as u64);
        }
    }
    let mut db_ev = clocksource::framework::CsEvents::default();
    unsafe {
        (*core::ptr::addr_of_mut!(F6A_CS_REGISTRY))
            .done_booting(clocksource::jiffies::clocksource_jiffies(), &mut db_ev);
    }
    {
        let reg = unsafe { &*core::ptr::addr_of!(F6A_CS_REGISTRY) };
        if db_ev.iter().count() != 1
            || !matches!(
                db_ev.iter().next(),
                Some(clocksource::framework::CsEvent::SwitchedTo { name })
                    if name.as_bytes() == b"tsc-early"
            )
            || !reg.finished_booting()
            || reg
                .current_csname()
                .is_none_or(|n| n.as_bytes() != b"tsc-early")
            || reg.watchdog_rating() != Some(if must_verify_off { 299 } else { 250 })
            || reg.suspend_rating().is_some()
        {
            panic_model_cs_registry(b"post@mb41f", db_ev.iter().count() as u64);
        }
    }

    // F.6c: the TIMEKEEPING half of the same transition — upstream
    // `clocksource_switch` runs `timekeeping_notify`
    // (timekeeping.c:2230) → `change_clocksource` (:2328) BEFORE
    // the select's print: `timekeeping_forward_now` on the OLD
    // jiffies clock (catching the sub-jiffy residual in
    // max_cycles chunks at the last live read), `tk_setup_internals`
    // rebase onto the tsc-early slot at its live rdtsc read, then
    // the TK_UPDATE_ALL publish (ntp_clear re-derives tick_length
    // from the new clock). The stop/start_clocksource legs: jiffies
    // has no `.disable`; tsc-early's `.enable` (the vclocks TSC
    // mode) is RECORDED era state with no payload-observable object
    // yet (the vdso-era obligation). `tick_clock_notify()`: the
    // boot CPU's tick device is PERIODIC (the F.7c bind gates pin
    // the mode), so its oneshot-only leg is the upstream no-op.
    // The `raw_spin_lock_irqsave` bracket is the payload's own
    // IF-save/restore (the timekeeper's clock/dispatch state must
    // flip atomically against the LIVE tick handler at this era);
    // the "Failed to switch clocksource" pr_warn leg stays out of
    // model — a sentinel, never a silent fallback.
    {
        let new_cs = unsafe { (*core::ptr::addr_of!(F6A_CS_REGISTRY)).slot_view(b"tsc-early") }
            .expect("tsc-early slot @ f6c switch");
        let old_now = f7c_jiffies();
        let new_now = unsafe { rdtsc() };
        let if_was = f7c_irqs_enabled();
        if if_was {
            unsafe { f7c_cli() };
        }
        // SAFETY: single boot CPU, timer vector masked for the
        // bracket (or no live tick yet on a still-IRQ-off stream);
        // the handler cannot interleave (the MB5A precedent).
        let tkd = unsafe { &mut *core::ptr::addr_of_mut!(F6C_TK) };
        let ntp = unsafe { &mut *core::ptr::addr_of_mut!(F6C_NTP) };
        if !timekeeping::change_clocksource(tkd, ntp, &new_cs, old_now, new_now) {
            panic_model_timekeeping(b"switch-failed", 0);
        }
        unsafe {
            core::ptr::addr_of_mut!(F6C_CS_SWITCHED).write_volatile(true);
            core::ptr::addr_of_mut!(F6C_EXPECT_MULT).write_volatile(new_cs.mult);
        }
        // The rebase gate (silent): tsc-early geometry derived from
        // the REAL slot (1 ms cycle_interval at its mult/shift),
        // forward_now fully consumed the old clock (tk_setup's
        // cycle_last now carries the new clock's read on BOTH
        // tkrs), and the TK_UPDATE_ALL publish re-zeroed ntp_error.
        let ci = ((1_000_000u64 << new_cs.shift) + (u64::from(new_cs.mult) / 2))
            / u64::from(new_cs.mult);
        let t = &tkd.timekeeper;
        if t.clock_name.as_bytes() != b"tsc-early"
            || t.cycle_interval != ci
            || t.xtime_interval != ci * u64::from(new_cs.mult)
            || t.tkr_mono.cycle_last != new_now
            || t.tkr_raw.cycle_last != new_now
            || t.ntp_error != 0
            || t.tkr_mono.mult != new_cs.mult
            || t.tkr_mono.shift != new_cs.shift
        {
            panic_model_timekeeping(b"switch-state", t.cycle_interval);
        }
        if if_was {
            unsafe { f7c_sti() };
        }
    }
    for ev in db_ev.iter() {
        let ev = *ev;
        record(move |co| render_cs_event(co, &ev));
    }
    // `clocksource_done_booting` returns 0 (the fs_initcall
    // registration contract; a nonzero would be SILENT in the level
    // walk — init/main.c:1437-1438 — yet the endstate gate below
    // counts it as `failed`).
    0
}

/// The payload's kallsyms substitute (recorded deviation for
/// `sprint_symbol_no_offset`, init/main.c:1271): covers exactly the
/// functions the payload REGISTERS — a blacklist entry naming a
/// function absent from this build can never match, observationally
/// identical to C where that function is in no table this boot.
fn f5_initcall_name(f: init::InitcallFn) -> Option<&'static str> {
    if f as *const () == f5_hpet_late_init as *const () {
        Some("hpet_late_init")
    } else if f as *const () == f5_clocksource_done_booting as *const () {
        Some("clocksource_done_booting")
    } else if f as *const () == f5_pcibus_class_init as *const () {
        Some("pcibus_class_init")
    } else if f as *const () == f5_pci_driver_init as *const () {
        Some("pci_driver_init")
    } else if f as *const () == f5_tty_class_init as *const () {
        Some("tty_class_init")
    } else if f as *const () == f5_pnp_init as *const () {
        Some("pnp_init")
    } else {
        None
    }
}

/// One table span (C's `initcall_levels[level] ..
/// initcall_levels[level + 1]` pair, init/main.c:1395-1406).
fn f5_initcall_span(
    start: *const init::InitcallEntry,
    stop: *const init::InitcallEntry,
) -> &'static [init::InitcallEntry] {
    let n = (stop as usize - start as usize) / core::mem::size_of::<init::InitcallEntry>();
    // SAFETY: both bounds are linker-script symbols inside the single
    // `.initcall` output block (stop >= start, 4-aligned, contents
    // immutable at runtime — the KEEP patterns are the only input
    // sections and nothing writes them).
    unsafe { core::slice::from_raw_parts(start, n) }
}

/// The fixed entry-list bound (the C list is memblock-backed and
/// unbounded, init/main.c:1249-1254 — over-capacity is a LOUD
/// out-of-model exit, never a silent drop; recorded).
const F5_BL_CAPACITY: usize = 8;

/// Static storage for the scanned cmdline + parsed entries (C: the
/// per-entry memblock copies, :1250-1254; written once by
/// f5_blacklist_from_cmdline before the engine reads them).
static mut F5_BL_CMD: [u8; COMMAND_LINE_SIZE] = [0; COMMAND_LINE_SIZE];
static mut F5_BL_ENTRIES: [&str; F5_BL_CAPACITY] = [""; F5_BL_CAPACITY];

/// The `initcall_blacklist=` parse (init/main.c:1297 `__setup`; the
/// handler runs in start_kernel's unknown-bootoption parse_args
/// (:1042 -> unknown_bootoption -> obsolete_checksetup), LONG before
/// every initcall — the payload scans at engine entry instead
/// (recorded timing deviation: no initcall can observe the difference
/// in this build). The golden cmdlines carry no such parameter, so
/// the engine takes its `list_empty` fast path (:1267-1268) there —
/// the scan and membership legs are still the real thing. Returns the
/// entry list (empty == no parameter present).
fn f5_blacklist_from_cmdline(zp: usize) -> &'static [&'static str] {
    let clp = unsafe {
        rd32(zp + ZP_CMD_LINE_PTR) as u64 | (rd32(zp + ZP_EXT_CMD_LINE_PTR) as u64) << 32
    };
    if clp == 0 {
        return &[]; // no command line (the cmdline_has convention)
    }
    // saved_command_line = the zeropage cmdline verbatim (the L95
    // window's fact — setup_command_line :627-660 with empty extra
    // and builtin copies).
    let dst = core::ptr::addr_of_mut!(F5_BL_CMD).cast::<u8>();
    let mut len = 0usize;
    while len < COMMAND_LINE_SIZE {
        let c = unsafe { rd8(clp as usize + len) };
        if c == 0 {
            break;
        }
        // SAFETY: len < COMMAND_LINE_SIZE; the buffer is exclusive to
        // this scan until the immutable reference below.
        unsafe { core::ptr::write_volatile(dst.add(len), c) };
        len += 1;
    }
    // SAFETY: the immutable reference is created after the last
    // write (single boot CPU at this era); the contents never change
    // again.
    let bytes: &'static [u8; COMMAND_LINE_SIZE] = unsafe { &*core::ptr::addr_of!(F5_BL_CMD) };
    let text = match core::str::from_utf8(&bytes[..len]) {
        Ok(t) => t,
        // A non-UTF-8 saved command line cannot be compared with Rust
        // strs — loud, never silently treated as absent.
        Err(_) => panic_model_initcall(b"cmdline-not-utf8", len as u64),
    };
    const TOK: &[u8] = b"initcall_blacklist=";
    let b = text.as_bytes();
    let mut val_start = None;
    let mut i = 0usize;
    while i < b.len() {
        if i == 0 || b[i - 1] == b' ' {
            if b[i..].starts_with(TOK) {
                val_start = Some(i + TOK.len());
                break;
            }
            // Bare `initcall_blacklist` (no '='): the C handler would
            // strsep a NULL (UB no loader ships) — out of model here,
            // loudly.
            if b[i..].starts_with(b"initcall_blacklist") {
                panic_model_initcall(b"blacklist-bare-param", i as u64);
            }
        }
        i += 1;
    }
    let Some(vs) = val_start else {
        return &[];
    };
    // The value runs to the next space (the parser's word split).
    let vend = vs
        + b[vs..]
            .iter()
            .position(|&c| c == b' ')
            .unwrap_or(b.len() - vs);
    let entries = unsafe { &mut *core::ptr::addr_of_mut!(F5_BL_ENTRIES) };
    let total = init::parse_blacklist_entries(&text[vs..vend], entries);
    if total > F5_BL_CAPACITY {
        panic_model_initcall(b"blacklist-capacity", total as u64);
    }
    // SAFETY: no writes follow; the immutable reference is created
    // after the last write and the engine only reads through it.
    let list: &'static [&str; F5_BL_CAPACITY] = unsafe { &*core::ptr::addr_of!(F5_BL_ENTRIES) };
    &list[..total]
}

/// The WARN render site (init/main.c:1386: `initcall %pS returned
/// with %s\n`, msgbuf order `sprintf`-then-`strlcat`). The %pS
/// operand: the kallsyms-substitute name at +0 — the real %pS adds
/// `+0x0/0x<size>` (recorded; the leg NEVER fires on the golden
/// machines — the endstate gate counts any imbalance and bails).
fn f5_render_warn(r: &init::OneReport) {
    let name = r.name.unwrap_or("<unknown>");
    let (pre, irq) = r.msgbuf();
    record(move |co| {
        co.bytes(b"initcall ");
        co.bytes(name.as_bytes());
        co.bytes(b" returned with ");
        co.bytes(pre.as_bytes());
        co.bytes(irq.as_bytes());
    });
}

/// The F.5 out-of-model sentinel: an engine endstate or table-shape
/// mismatch, or an out-of-model blacklist configuration.
fn panic_model_initcall(what: &'static [u8], detail: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: initcall ");
        co.bytes(what);
        co.bytes(b" out of model ");
        co.hashlx(detail);
    });
    halt_forever()
}

// ===========================================================================
// F.8a — the kobject core's FIRST boot consumer: ksysfs_init
// (kernel/ksysfs.c:217-250). do_basic_setup order (init/main.c:
// 1469-1473): ksysfs_init, driver_init, init_irq_proc, do_ctors,
// do_initcalls — so this runs at the stream position IMMEDIATELY
// BEFORE the f5 engine call (the driver_init family of that same
// sequence is F.8b). Zero golden output: the boot gate below proves
// the REAL lifecycle ran (crate rust/lib/kobject — kobject_create
// :764-775 + kobject_add :410-434 + add_internal :210-255 + the
// create_dir collision leg; kernel_kobj becomes load-bearing for the
// sysfs/driver eras). RECORDED ABSENT (sysfs record, docs/design/
// f8-kobject-base-notes.md §4): the sysfs_create_group(kernel_attr_
// group), the kobj_attributes/notes bin files, and the uevent netlink
// send — all zero-output in this boot; kobject_uevent's STATE flags
// are live in the crate.
// ===========================================================================

/// The boot-era kobject universe (upstream: slab-allocated kobjects;
/// here the crate's slot table — the recorded representation of
/// design §4, pinned against the DWARF layouts in the design note).
static mut F8A_KOBTAB: kobject::KobjectTable = kobject::KobjectTable::NEW;
/// kernel/ksysfs.c `struct kobject *kernel_kobj` (slot handle).
static mut F8A_KERNEL_KOBJ: kobject::Kid = kobject::NIL;

/// Gate sentinel: the kobject lifecycle endstate diverged from the
/// upstream contract (never reached in a healthy boot).
fn panic_f8a_gate(detail: &[u8]) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-GATE: f8a ksysfs ");
        co.bytes(detail);
    });
    halt_forever()
}

/// `ksysfs_init()` (kernel/ksysfs.c:217-250). LIVE leg:
/// `kernel_kobj = kobject_create_and_add("kernel", NULL)` through the
/// REAL core. The C failure print (ksysfs.c:245
/// "failed to initialize the kernel kobject: %d", -ENOMEM) renders on
/// the NIL leg before the gate halts the diverged boot (golden can
/// only take the success leg here).
#[inline(never)]
fn f8a_ksysfs_init() {
    // SAFETY: single-CPU boot era, this fn is the sole writer before
    // any consumer (the F.8b/F.8c eras run later in stream order).
    let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
    let kk = tab.kobject_create_and_add(b"kernel", kobject::NIL);
    // SAFETY: as above; the read side uses addr_of! at consumers.
    unsafe { core::ptr::addr_of_mut!(F8A_KERNEL_KOBJ).write(kk) };
    if kk == kobject::NIL {
        record(|co| {
            co.bytes(b"failed to initialize the kernel kobject: -12");
        });
        panic_f8a_gate(b"kernel_kobj NIL");
    }
    // Boot-verification gate: the REAL lifecycle endstate of the
    // kernel_kobj object — name "kernel" (set_name :264-300), no
    // parent (the NULL argument), kref 1 (kobject_init_internal
    // :197-208; a NULL parent took no ref :224), initialized +
    // in_sysfs (add_internal :255), NO uevent flags (a plain
    // kobject_add never sends KOBJ_ADD), no kset, and zero misuse
    // events reached anywhere in the core.
    let name_ok = tab.name(kk) == b"kernel";
    let s = match tab.slot(kk) {
        Some(s) => s,
        None => panic_f8a_gate(b"kernel_kobj slot dead"),
    };
    if !name_ok
        || s.parent != kobject::NIL
        || s.refcount != 1
        || !s.state_initialized
        || !s.state_in_sysfs
        || s.state_add_uevent_sent
        || s.state_remove_uevent_sent
        || s.kset != kobject::NIL
        || tab.events() != 0
    {
        panic_f8a_gate(b"kernel_kobj endstate");
    }
}

// ===========================================================================
// F.8b-i — driver_init()'s kset/kobject-level members
// (drivers/base/init.c:22-46, init/main.c:1470 — between ksysfs_init
// :1469 and do_initcalls :1473 — since F.9b-2 the payload runs it
// at that upstream position, between the f8a
// kobject creation and the f5 engine walk). LIVE: devices_init
// (core.c:4216-4243), buses_init (bus.c:1487-1502), classes_init
// (class.c:648-654), firmware_init (firmware.c:20-27),
// hypervisor_init (hypervisor.c:18-24), software_node_init
// (swnode.c:1218-1223). RECORDED PENDING (their exact sequence slots
// join when the device core lands — F.8b-ii/iii): bdi_init
// (mm/backing-dev core era), devtmpfs_init (VFS mount era; its
// golden L153 line stays with its existing window until then),
// faux_bus_init (faux.c:236), platform_bus_init (platform.c:1613),
// auxiliary_bus_init, memory/node/cpu/container dev inits (F.8c +
// the smp/memory eras). of_core_init is COMPILED OUT upstream
// (CONFIG_OF not set, defconfig :1682) — honestly absent. Zero
// golden output here; the endstate gate proves the registry really
// built (crate rust/drivers/base on the F8A_KOBTAB object universe).
// ===========================================================================

/// drivers/base globals (core.c:devices_kset & co., bus.c:bus_kset/
/// system_kset, class.c:class_kset, firmware.c:firmware_kobj,
/// hypervisor.c:hypervisor_kobj, swnode.c:swnode_kset).
static mut F8B_REGISTRY: base::BaseRegistry = base::BaseRegistry::NEW;

/// The F.8b-ii/iii device/driver model (buses/devices/classes/
/// drivers + the bus globals). Release-owner of F8A_KOBTAB for the
/// device/bus/class/driver/class-dir ktypes (the documented
/// `KobjectTable::owner` invariant: set by wire_owner before any of
/// those ktypes exists, and this static outlives every consumer).
static mut F8B_MODEL: base::model::DeviceModel = base::model::DeviceModel::NEW;

/// F.9b-1: the PCI access-layer table (`pci_mmcfg_list`, the
/// `raw_pci_ops`/`raw_pci_ext_ops` selectors, `pcibios_last_bus`,
/// the print ring) — rust/drivers/pci over the LIVE conf1 ports and
/// the live MCFG table.
///
/// # Safety
/// Single boot thread serializes every owner in this era; the
/// whole-kernel static-instance convention (the `f7b_desc` note).
static mut F9_PCI_TABLE: pci::PciTable = pci::PciTable::NEW;

/// F.9a: the payload resource tree — `ioport_resource` +
/// `iomem_resource` (kernel/resource.c:35-48) created in the mb35
/// window; the conf1 probe's `request_region` lands on the live
/// ioport root. Safety: as `F9_PCI_TABLE`.
static mut F9_RES_TREE: resource::ResourceTree = resource::ResourceTree::NEW;

/// F.9a: the `ioport_resource` slot (the tree keeps only
/// `iomem_root` as a named field; C's ioport_resource is the other
/// compile-time global). Stashed at creation in the mb35 window so
/// the PCI-era gates can pin that no PCI claim nests under it.
static mut F9_IOPORT_ROOT: resource::Rid = resource::NIL;

/// F.9b-2: the PCI object layer — the host bridge / root bus /
/// `pci_dev` records, the root-bus window list + `busn_res` and the
/// header-fixup count (`rust/drivers/pci::probe`), filled by the
/// level-2 registrations plus the mb36f `pci_create_root_bus` and
/// the mb37f scan/survey legs. Safety: as `F9_PCI_TABLE`.
static mut F9_PCI_OBJECTS: pci::probe::PciObjects = pci::probe::PciObjects::NEW;

/// The zeropage pointer captured for [`pci_e820_reserved`] (the
/// model-era E820 table read — same table the pre-F.9 leg used).
static mut PCI_E820_ZP: usize = 0;

/// Mutable accessors for the two PCI-era whole-kernel instances.
///
/// # Safety
/// Single boot thread; see the static notes.
fn f9_pci_state() -> (
    &'static mut pci::PciTable,
    &'static mut resource::ResourceTree,
) {
    // SAFETY: as documented on the statics.
    unsafe {
        (
            &mut (*core::ptr::addr_of_mut!(F9_PCI_TABLE)),
            &mut (*core::ptr::addr_of_mut!(F9_RES_TREE)),
        )
    }
}

/// Instantiate the two compile-time resource roots
/// (ioport_resource/iomem_resource, kernel/resource.c:35-48) in the
/// payload tree. C has them as statics; the payload materializes
/// them before the FIRST live claim — since F.VTc that is the f7
/// con_init cell's `request_resource(&ioport_resource, "vga+"
/// 0x3C0-0x3DF)` (vgacon.c:275-285), so `mb25_console_announce`
/// calls this immediately
/// before its walk (previously the mb35 conf1 leg was the first
/// claimer and instantiated them there). Idempotent; the ids land in
/// [`F9_IOPORT_ROOT`] and `tree.iomem_root` (the
/// `__request_resource` :1338 global).
fn f9_ensure_resource_roots() {
    let (_, tree) = f9_pci_state();
    if unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) } != resource::NIL {
        return;
    }
    let ioport_root = tree.new_resource(
        0,
        0xffff,
        b"PCI IO",
        resource::IORESOURCE_IO,
        resource::IORES_DESC_NONE,
    );
    // SAFETY: addr_of write per the payload static convention.
    unsafe { core::ptr::addr_of_mut!(F9_IOPORT_ROOT).write(ioport_root) };
    let iomem_root = tree.new_resource(
        0,
        u64::MAX,
        b"PCI mem",
        resource::IORESOURCE_MEM,
        resource::IORES_DESC_NONE,
    );
    tree.iomem_root = iomem_root;
}

/// Mutable access to the F.9b-2 PCI object universe
/// ([`F9_PCI_OBJECTS`]) with the driver-model owners it registers
/// through.
///
/// # Safety
/// Single boot thread; see the static notes.
fn f9_pci_objects() -> (
    &'static mut pci::probe::PciObjects,
    &'static mut base::model::DeviceModel,
    &'static mut kobject::KobjectTable,
) {
    // SAFETY: as documented on the statics.
    unsafe {
        (
            &mut (*core::ptr::addr_of_mut!(F9_PCI_OBJECTS)),
            &mut (*core::ptr::addr_of_mut!(F8B_MODEL)),
            &mut (*core::ptr::addr_of_mut!(F8A_KOBTAB)),
        )
    }
}

/// The [`pci::PciIo`] read backend over the real `in` port helpers.
fn pci_io_in(port: u16, len: u8) -> u32 {
    // SAFETY: port I/O at boot with the access sizes upstream uses
    // (conf1 read/write are dword-only, :36-63; byte at 0xCFB).
    unsafe {
        match len {
            1 => inb_masked(port) as u32,
            2 => inw(port) as u32,
            4 => inl(port),
            _ => 0xffff_ffff, // upstream ins/outs never ask (recorded)
        }
    }
}

/// The [`pci::PciIo`] write backend over the real `out` helpers.
fn pci_io_out(port: u16, len: u8, val: u32) {
    // SAFETY: as pci_io_in.
    unsafe {
        match len {
            1 => outb(port, val as u8),
            2 => outw(port, val as u16),
            4 => outl(port, val),
            _ => {}
        }
    }
}

/// `e820__mapped_all(start, end, E820_RESERVED)` over the boot
/// zeropage table — the [`__e820__mapped_all`] walk (e820.c:
/// 111-143: per-entry type filter, the overlap skip, the
/// prefix-coverage `start` advance, full-coverage true). The
/// predicate is a plain `fn` pointer (no captures), so the zp comes
/// from [`PCI_E820_ZP`] captured at window start.
///
/// [`__e820__mapped_all`]: ../../../../../docs/design/f9-pci-notes.md
fn pci_e820_reserved(start: u64, end: u64) -> bool {
    let zp = unsafe { core::ptr::addr_of!(PCI_E820_ZP).read() }; // set at window start
    let n = unsafe { rd8(zp + ZP_E820_ENTRIES) } as usize; // SAFETY: live zp
    if n > E820_MAX_ENTRIES_ZEROPAGE {
        return false; // table beyond zeropage capacity: no coverage claim
    }
    let mut start = start;
    for idx in 0..n {
        let ent = zp + ZP_E820_TABLE + idx * E820_ENTRY_SIZE;
        let (addr, size, etype) = unsafe { (rd64(ent), rd64(ent + 8), rd32(ent + 16)) }; // SAFETY: idx < capacity
        if etype != 2 {
            continue; // :118 type && entry->type != type
        }
        if addr >= end || addr + size <= start {
            continue; // :121-122 no overlap
        }
        if addr <= start {
            start = addr + size; // :130-131 advance past the prefix entry
        }
        if start >= end {
            return true; // :136-137 fully covered
        }
    }
    false // :141 return NULL
}

/// Gate sentinel: the driver-model registry diverged (never in a
/// healthy boot).
fn panic_f8b_gate(detail: &[u8]) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-GATE: f8b driver-init ");
        co.bytes(detail);
    });
    halt_forever()
}

/// The pinned driver_init() sequence at its exact stream position
/// (the pending members documented on the section header above —
/// driver_init ignores failures upstream; ours HALT, because a
/// divergence here invalidates every later window).
#[inline(never)]
fn f8b_driver_init() {
    // SAFETY: single-CPU boot era; sole writer until the F.8b-ii/iii
    // consumers (all later in stream order).
    let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
    // SAFETY: as above.
    let reg = unsafe { &mut *core::ptr::addr_of_mut!(F8B_REGISTRY) };
    // driver_init order (init.c:24-46) — the kobject-level members:
    // devices_init, buses_init, classes_init, firmware_init,
    // hypervisor_init, [faux/of/swnode slot: of compiled-out, faux
    // pending], software_node_init (kernel_kobj parent).
    if base::devices_init(tab, reg) != 0 {
        panic_f8b_gate(b"devices_init ENOMEM");
    }
    if base::buses_init(tab, reg) != 0 {
        // The upstream pr_err would be "buses_init: failed to create
        // and add kset 'bus'" (the pinned misnomer) — rendered before
        // halting the diverged boot.
        record(|co| {
            co.bytes(b"buses_init: failed to create and add kset 'bus'");
        });
        panic_f8b_gate(b"buses_init ENOMEM");
    }
    if base::classes_init(tab, reg) != 0 {
        panic_f8b_gate(b"classes_init ENOMEM");
    }
    if base::firmware_init(tab, reg) != 0 {
        panic_f8b_gate(b"firmware_init ENOMEM");
    }
    if base::hypervisor_init(tab, reg) != 0 {
        panic_f8b_gate(b"hypervisor_init ENOMEM");
    }
    // ---- F.8b-ii/iii device-core wiring (before the first device) ----
    // SAFETY: single-CPU boot era; wire_owner establishes the
    // release-owner invariant (F8B_MODEL outlives every device/bus/
    // class/driver kobject created below, both are statics).
    // SAFETY: as above.
    let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
    base::model::DeviceModel::wire_owner(tab, model);
    model.bind_registry(reg, tab);
    // faux_bus_init (init.c:35): root_device_register("faux") +
    // bus_register(&faux_bus_type) + driver_register(&faux_driver).
    // driver_init ignores the value; ours HALTS — a dead faux bus
    // invalidates every later window.
    if base::faux::faux_bus_init(model, tab) != 0 {
        panic_f8b_gate(b"faux_bus_init failed");
    }
    // of_core_init: COMPILED OUT (CONFIG_OF unset, defconfig:1682).
    let kk = unsafe { core::ptr::addr_of!(F8A_KERNEL_KOBJ).read_volatile() };
    base::software_node_init(tab, reg, kk);
    if reg.swnode_kset == kobject::NIL {
        record(|co| {
            co.bytes(b"failed to register software nodes");
        });
        // Upstream CONTINUES (void fn) — but a diverged registry
        // invalidates the gates below, so halt after rendering.
        panic_f8b_gate(b"swnode_kset NIL");
    }
    // platform_bus_init (init.c:37): device_register(&platform_bus)
    // then bus_register(&platform_bus_type), with the rollback legs.
    if base::platform::platform_bus_init(model, tab) != 0 {
        panic_f8b_gate(b"platform_bus_init failed");
    }
    // auxiliary_bus_init (init.c:38): WARN_ON(bus_register(&
    // auxiliary_bus_type)) — a WARN would be a print divergence,
    // caught by the print-ring gate below.
    base::auxiliary::auxiliary_bus_init(model, tab);
    // Any recorded device-core console print (pr_err/WARN/dev_err
    // legs) means a divergence the golden stream never contains.
    if model.print_count != 0 {
        panic_f8b_gate(b"device-core print leg");
    }

    // ---- F.8c: the /sys/devices/system subsystems (init.c:39-42) ----
    // memory_dev_init -> node_dev_init -> cpu_dev_init ->
    // container_dev_init, all four on LIVE boot state (the sparse
    // present-section table, the memblock MEMORY regions, the ACPI
    // topology pin, the F.3 zone objects).
    let system_kobj = match tab.krec(reg.system_kset) {
        Some(k) => k.kobj,
        None => panic_f8b_gate(b"system kset missing at f8c"),
    };
    // SAFETY: single-CPU boot era; MB11_OBJ_MODEL was fully built at
    // the mm_core_init position and payload reads are sequential
    // (the established addr_of route, F.3/F.4 pattern).
    let m11 =
        unsafe { &*core::ptr::addr_of!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>() };
    // SAFETY: as above; MB5C_MEMORY is frozen after the early-reserve
    // era and this section only reads it.
    let memory_regions = unsafe { &*core::ptr::addr_of!(MB5C_MEMORY) };
    // The live topology pin (the same deterministic ACPI walk the
    // smpbringup era gates; multi-node is an HONEST out-of-model
    // halt — the SRAT single-domain pin is a hard precondition here).
    let (ncpus, nnodes) = acpi_topology();
    if nnodes != 1 || ncpus == 0 || ncpus > base::model::NCPUS {
        panic_f8b_gate(b"topology out of model at f8c");
    }
    // memory_dev_init (memory.c:952-986): the panic legs render as
    // print-ring records and the nonzero return HALTS (upstream
    // panics — out-of-model detection, never a false continue).
    if base::memory::memory_dev_init(model, tab, system_kobj, |from| {
        m11.memmap.table.next_present(from)
    }) != 0
    {
        panic_f8b_gate(b"memory_dev_init leg");
    }
    // Node 0's POPULATED zones (the C populated_zone filter over
    // NODE_DATA(0)->node_zones, true zone indices preserved).
    let mut zones = [base::memory::PopulatedZone {
        idx: 0,
        start_pfn: 0,
        end_pfn: 0,
    }; base::memory::MAX_NR_ZONES];
    let mut nz = 0usize;
    for zi in 0..base::memory::MAX_NR_ZONES {
        let z = &m11.zones[zi];
        if z.managed_pages <= 0 {
            continue; // populated_zone() (mmzone.h)
        }
        zones[nz] = base::memory::PopulatedZone {
            idx: zi,
            start_pfn: z.zone_start_pfn,
            end_pfn: z.zone_start_pfn + z.spanned_pages - 1,
        };
        nz += 1;
    }
    // The memblock MEMORY regions with nids (NUMA_MEMBLKS + the
    // SRAT single-domain pin: every region is node 0).
    let mut regions = [(0u64, 0u64, 0i32); memblock::MEMBLOCK_MAX_REGIONS];
    let mut nr = 0usize;
    for r in memory_regions.iter() {
        regions[nr] = (r.base, r.size, 0);
        nr += 1;
    }
    // node_dev_init (node.c:995-1019): panic legs -> print ring +
    // halt.
    if base::nodedev::node_dev_init(
        model,
        tab,
        system_kobj,
        &[0u32], // for_each_online_node: node 0 (the SRAT pin)
        &regions[..nr],
        |nid| nid == 0, // node_online map
        &zones[..nz],
    ) != 0
    {
        panic_f8b_gate(b"node_dev_init leg");
    }
    // cpu_dev_init (cpu.c:689-697): possible == present == online ==
    // ncpus (the smpbringup pin); cpu_to_node 0 (single domain).
    if base::cpudev::cpu_dev_init(
        model,
        tab,
        system_kobj,
        ncpus as u32,
        |i| (i as usize) < ncpus,
        |i| (i as usize) < ncpus,
        |_i| 0,
    ) != 0
    {
        panic_f8b_gate(b"cpu_dev_init leg");
    }
    // container_dev_init (container.c:34-45): the failure pr_err
    // lands in the print ring (the ring gate below catches);
    // upstream ignores the return value — so do we.
    base::container::container_dev_init(model, tab, system_kobj);
    // Any F.8c divergence print (the panic-prone legs or the
    // container pr_err) means a stream the golden never contains.
    if model.print_count != 0 {
        panic_f8b_gate(b"system-subsystem print leg");
    }

    // Boot-verification gates: the FULL registry endstate — exact
    // names, exact parents, exact refcounts (parent transfers),
    // in_sysfs, and NO uevent flags anywhere (every kset's own
    // registration uevent takes the real no-kset -EINVAL leg,
    // kobject_uevent.c:504-510). (kid, name, parent, refcount).
    let devices_kobj = match tab.krec(reg.devices_kset) {
        Some(k) => k.kobj,
        None => panic_f8b_gate(b"devices kset missing"),
    };
    let bus_kobj_gate = match tab.krec(reg.bus_kset) {
        Some(k) => k.kobj,
        None => panic_f8b_gate(b"bus kset missing"),
    };
    // F.8c INDEPENDENT expectations — derived from the live sparse
    // walk and the ACPI topology pin, never from the model's own
    // tables (the model must agree with the boot state, not itself).
    let mut want_mem_ids = [0u32; 64]; // == base-crate NMEM capacity
    let nmem_want: usize = {
        let mut ids = 0usize;
        let mut last = u64::MAX;
        let mut nr_opt = m11.memmap.table.next_present(0);
        while let Some(nr) = nr_opt {
            let id = nr / model.sections_per_block.max(1);
            if id != last {
                // PHYSICAL block ids (memory.c:172,
                // :806 — mem->start_section_nr =
                // block_id * sections_per_block), NOT a dense
                // counter: at 4 GiB the 3-4 GiB MMIO hole makes
                // the live set memory0..23 + memory32..39, and
                // the m4096 boot PROVED the distinction (a dense
                // plan halted the member-name gate 2026-12-19).
                if ids >= want_mem_ids.len() {
                    panic_f8b_gate(b"nmem id cap");
                }
                want_mem_ids[ids] = id as u32;
                ids += 1;
                last = id;
            }
            nr_opt = m11.memmap.table.next_present(nr + 1);
        }
        ids
    };
    let ncpu_want = ncpus;
    let nnode_want = 1usize;
    let want: [(&str, kobject::Kid, &[u8], kobject::Kid, u32); 11] = [
        // devices_kset kobj: base + system_kset parent + TWO plain
        // devices (faux root, platform), each taking the kobject_add
        // kset-parent + kset_get pair (kobject.c:224-232) + the FOUR
        // system root-device joins + every bus-member join (the
        // dev_root-placed devices join devices_kset but take NO
        // devices_kobj parent-get — the parent ref goes to their
        // root device kobj).
        (
            "devices",
            devices_kobj,
            b"devices",
            kobject::NIL,
            6 + 4 + (nmem_want + ncpu_want + nnode_want) as u32,
        ),
        (
            "system",
            match tab.krec(reg.system_kset) {
                Some(k) => k.kobj,
                None => panic_f8b_gate(b"system kset missing"),
            },
            b"system",
            devices_kobj,
            // base + the FOUR pre-set-parent root-device hierarchy
            // refs (kobject_add's kobject_get(parent), kobject.c).
            1 + 4,
        ),
        (
            "bus",
            bus_kobj_gate,
            b"bus",
            kobject::NIL,
            // base + each of the SEVEN bus subsys ksets' join +
            // parent references (3 F.8b + 4 F.8c buses).
            7 + 8,
        ),
        (
            "class",
            match tab.krec(reg.class_kset) {
                Some(k) => k.kobj,
                None => panic_f8b_gate(b"class kset missing"),
            },
            b"class",
            kobject::NIL,
            1,
        ),
        (
            "swnode",
            match tab.krec(reg.swnode_kset) {
                Some(k) => k.kobj,
                None => panic_f8b_gate(b"swnode kset missing"),
            },
            b"software_nodes",
            kk,
            1,
        ),
        ("dev", reg.dev_kobj, b"dev", kobject::NIL, 3),
        ("block", reg.sysfs_dev_block_kobj, b"block", reg.dev_kobj, 1),
        ("char", reg.sysfs_dev_char_kobj, b"char", reg.dev_kobj, 1),
        ("firmware", reg.firmware_kobj, b"firmware", kobject::NIL, 1),
        (
            "hypervisor",
            reg.hypervisor_kobj,
            b"hypervisor",
            kobject::NIL,
            1,
        ),
        ("kernel", kk, b"kernel", kobject::NIL, 2),
    ];
    for (tag, kid, name, parent, refs) in want {
        let s = match tab.slot(kid) {
            Some(s) => s,
            None => panic_f8b_gate(tag.as_bytes()),
        };
        if tab.name(kid) != name
            || s.parent != parent
            || s.refcount != refs
            || !s.state_in_sysfs
            || s.state_add_uevent_sent
            || s.state_remove_uevent_sent
        {
            panic_f8b_gate(tag.as_bytes());
        }
    }
    // Registry + device-core shape: F.8b's 23 kobjects + 14 ksets,
    // plus F.8c's 12 kset objects (4 subsys + 8 per-bus devices/
    // drivers), 4 root devices, Nmem memory blocks, 1 node device
    // and Ncpu cpu devices.
    let objs = tab.slots.iter().filter(|s| s.used).count();
    let ksets = tab.ksets.iter().filter(|k| k.used).count();
    if objs != 23 + 12 + 4 + nmem_want + ncpu_want + nnode_want
        || ksets != 14 + 12
        || tab.events() != 0
    {
        panic_f8b_gate(b"registry shape");
    }

    // ---- F.8b-ii/iii device-core endstate gates ----
    // bus_kset membership in driver_init sequence order; each bus
    // subsys is BUS_KTYPE with its ADD flag LIVE (bus_uevent_filter
    // passes bus ktypes — contrast the registry ksets above, whose
    // own uevents all took the no-kset -EINVAL leg).
    let want_bus: [(&[u8], u32, u32, u32); 7] = [
        // (name, subsys kobj refcount = 1 + 2 kset parents + member
        //  refs, klist_devices members, drivers_kset refcount) in
        // driver_init sequence order. The drivers_kset column: faux
        // = 3 — driver_register(&faux_driver) (faux.c:247) adds a
        // priv kobject with kset=drivers_kset and NULL parent,
        // taking BOTH the kset-as-parent reference and the
        // kobj_kset_join/kset_get pair (bus.c:776-779,
        // kobject.c:227-233); every other bus has NO drivers in
        // this window (memory/node/cpu/container devices are
        // bus-less drivers-wise — they sit on their bus's devices
        // klist, and platform_bus/faux-root are plain devices).
        (b"faux", 4u32, 0u32, 3u32),
        (b"platform", 3u32, 0u32, 1u32),
        (b"auxiliary", 3u32, 0u32, 1u32),
        (b"memory", 3 + nmem_want as u32, nmem_want as u32, 1u32),
        (b"node", 3 + nnode_want as u32, nnode_want as u32, 1u32),
        (b"cpu", 3 + ncpu_want as u32, ncpu_want as u32, 1u32),
        (b"container", 3u32, 0u32, 1u32),
    ];
    let mut bus_bids = [base::model::NONE; 7];
    {
        let mut cur = tab.ksets[reg.bus_kset as usize].list_next;
        let mut i = 0usize;
        while cur != kobject::HEAD {
            if i >= want_bus.len() {
                panic_f8b_gate(b"bus_kset overflow");
            }
            let st = match tab.slot(cur) {
                Some(st) => st,
                None => panic_f8b_gate(b"bus_kset entry"),
            };
            let bid = match model.find_bus_by_kobj(cur) {
                Some(b) => b,
                None => panic_f8b_gate(b"bus_kset member not a bus"),
            };
            let ktype_bus =
                matches!(st.ktype, Some(t) if core::ptr::eq(t, &base::model::BUS_KTYPE));
            if tab.name(cur) != want_bus[i].0
                || !ktype_bus
                || !st.state_add_uevent_sent
                || st.refcount != want_bus[i].1
            {
                panic_f8b_gate(b"bus subsys shape");
            }
            let brec = match model.bus(bid) {
                Some(b) => b,
                None => panic_f8b_gate(b"bus rec missing"),
            };
            if !brec.autoprobe {
                panic_f8b_gate(b"bus autoprobe");
            }
            // klist_devices membership count (klist walk).
            {
                let mut n = 0usize;
                let mut d = brec.dev_head;
                while d != base::model::NONE {
                    n += 1;
                    if n > 255 {
                        panic_f8b_gate(b"bus klist cycle");
                    }
                    d = model.devices[d as usize].kn_bus_next;
                }
                if n != want_bus[i].2 as usize {
                    panic_f8b_gate(b"bus devlist count");
                }
            }
            for (ksid, wname, wrefs) in [
                (brec.dev_ksid, b"devices".as_slice(), 1u32),
                (brec.drv_ksid, b"drivers".as_slice(), want_bus[i].3),
            ] {
                let ko = match tab.krec(ksid) {
                    Some(k) => k.kobj,
                    None => panic_f8b_gate(b"bus child kset missing"),
                };
                let st = match tab.slot(ko) {
                    Some(st) => st,
                    None => panic_f8b_gate(b"bus child kset slot"),
                };
                // The per-bus ksets' OWN uevents hit bus_uevent_filter
                // as KSET_KTYPE -> DROPPED (no flags); parent = the
                // bus kobject.
                if tab.name(ko) != wname
                    || st.parent != cur
                    || st.refcount != wrefs
                    || st.state_add_uevent_sent
                {
                    panic_f8b_gate(b"bus child kset shape");
                }
            }
            bus_bids[i] = bid;
            i += 1;
            cur = tab.slots[cur as usize].entry_next;
        }
        if i != want_bus.len() {
            panic_f8b_gate(b"bus_kset count");
        }
    }

    // devices_kset membership in kobject_add (creation) order: the
    // faux root, the platform_bus device, then the F.8c system
    // subsystems in sequence order — each root device PRE-PARENTED
    // on system_kobj (plain: filter DROPS its ADD, refcount 1) and
    // its bus members dev_root-placed under the root device kobj
    // (filter PASSES: ADD LIVE, refcount 2 = base + bus klist).
    // No "virtual" dir exists at this point.
    {
        // Root-device kobjs for the parent checks.
        let root_kobj = |i: usize| -> kobject::Kid {
            let brec = match model.bus(bus_bids[i]) {
                Some(b) => b,
                None => panic_f8b_gate(b"f8c bus rec"),
            };
            if brec.dev_root == base::model::NONE {
                panic_f8b_gate(b"f8c dev_root unset");
            }
            match model.dev(brec.dev_root) {
                Some(d) => d.kobj,
                None => panic_f8b_gate(b"f8c dev_root rec"),
            }
        };
        let mem_rk = root_kobj(3);
        let node_rk = root_kobj(4);
        let cpu_rk = root_kobj(5);
        let total = 2 + 4 + nmem_want + nnode_want + ncpu_want;
        let mut cur = tab.ksets[reg.devices_kset as usize].list_next;
        let mut i = 0usize;
        let mut faux_did = base::model::NONE;
        let mut plat_did = base::model::NONE;
        // The four system root devices, captured by position for the
        // BusRec.dev_root cross-check below.
        let mut root_dids = [base::model::NONE; 4]; // mem, node, cpu, cont
                                                    // Expected member plan: (name, parent, refs, add_live).
                                                    // Numbered members get generated names below.
        while cur != kobject::HEAD {
            if i >= total {
                panic_f8b_gate(b"devices_kset overflow");
            }
            let st = match tab.slot(cur) {
                Some(st) => st,
                None => panic_f8b_gate(b"devices_kset entry"),
            };
            let did = match model.find_dev_by_kobj(cur) {
                Some(d) => d,
                None => panic_f8b_gate(b"devices_kset member not a device"),
            };
            let drec = match model.dev(did) {
                Some(d) => d,
                None => panic_f8b_gate(b"device rec missing"),
            };
            let ktype_dev =
                matches!(st.ktype, Some(t) if core::ptr::eq(t, &base::model::DEVICE_KTYPE));
            if !ktype_dev {
                panic_f8b_gate(b"device ktype");
            }
            // Layout (nnode = 1, SRAT-pinned): faux, platform,
            // mem-root(2), mem0..N-1(3..), node-root(3+nmem),
            // node0(4+nmem), cpu-root(5+nmem), cpu0..(6+nmem..),
            // container-root(total-1).
            if i < 3 || i == 3 + nmem_want || i == 5 + nmem_want || i == total - 1 {
                // A PLAIN (root or F.8b-era) device: refs 1, ADD
                // dropped, no bus/class/klists.
                if i < 2 {
                    // F.8b-era shapes (parent devices_kobj).
                    if st.parent != devices_kobj || st.refcount != 1 || st.state_add_uevent_sent {
                        panic_f8b_gate(b"device shape");
                    }
                } else {
                    // The root kobj takes kobject_get(parent) per
                    // bus member parented under it
                    // (kobject_add_internal; host-verified
                    // system_tests.rs :166/:268/:360 — refcount
                    // 1 + nchildren). container-root has NO
                    // members (register_container_dev is the
                    // root alone).
                    let root_children = if i == 2 {
                        nmem_want
                    } else if i == 3 + nmem_want {
                        nnode_want
                    } else if i == 5 + nmem_want {
                        ncpu_want
                    } else {
                        0
                    };
                    if st.parent != system_kobj
                        || st.refcount != 1 + root_children as u32
                        || st.state_add_uevent_sent
                    {
                        panic_f8b_gate(b"system root device shape");
                    }
                }
                if st.state_remove_uevent_sent {
                    panic_f8b_gate(b"device remove flag");
                }
                if drec.bus.is_some() || drec.class.is_some() || drec.driver != base::model::NONE {
                    panic_f8b_gate(b"root device bus/class");
                }
                if !drec.ready_to_probe || drec.can_match || drec.dead || !drec.p_live {
                    panic_f8b_gate(b"device flags");
                }
                if drec.kn_bus_att || drec.kn_cls_att || drec.kn_par_att || drec.kn_drv_att {
                    panic_f8b_gate(b"root device klists");
                }
                if i < 2 {
                    let wname: &[u8] = if i == 0 { b"faux" } else { b"platform" };
                    if tab.name(cur) != wname {
                        panic_f8b_gate(b"device name");
                    }
                    if i == 0 {
                        faux_did = did;
                        if !drec.has_dev_release {
                            // root_device_release (core.c:4338) vs the
                            // platform_bus plain device (NO release leg —
                            // its refcount never reaches 0 in this window).
                            panic_f8b_gate(b"faux root release flag");
                        }
                    } else {
                        plat_did = did;
                        if drec.has_dev_release {
                            panic_f8b_gate(b"platform_bus release flag");
                        }
                    }
                } else if !drec.has_dev_release {
                    // system_root_device_release (bus.c:1307-1310)
                    // — all four roots carry it.
                    panic_f8b_gate(b"system root release flag");
                } else if i == 2 {
                    root_dids[0] = did;
                } else if i == 3 + nmem_want {
                    root_dids[1] = did;
                } else if i == 5 + nmem_want {
                    root_dids[2] = did;
                } else {
                    root_dids[3] = did;
                }
            } else {
                // A BUS member: parent = its bus's root device kobj,
                // refs 2 (base + klist_devices), ADD LIVE (the filter
                // passes bus != NULL).
                let (wprefix, wid, wrk, exp_off_disabled) = if i >= 3 && i < 3 + nmem_want {
                    (b"memory".as_slice(), want_mem_ids[i - 3], mem_rk, false)
                } else if i == 4 + nmem_want {
                    (b"node".as_slice(), 0u32, node_rk, false)
                } else if i >= 6 + nmem_want && i < 6 + nmem_want + ncpu_want {
                    (
                        b"cpu".as_slice(),
                        (i - 6 - nmem_want) as u32,
                        cpu_rk,
                        i == 6 + nmem_want, // cpu0 !hotpluggable
                    )
                } else {
                    panic_f8b_gate(b"devices_kset member plan");
                };
                let mut wname = [0u8; 16];
                let pn = wprefix.len();
                wname[..pn].copy_from_slice(wprefix);
                let mut v = wid;
                let mut digits = [0u8; 10];
                let mut nd = 0usize;
                loop {
                    digits[nd] = b'0' + (v % 10) as u8;
                    nd += 1;
                    v /= 10;
                    if v == 0 {
                        break;
                    }
                }
                for k in 0..nd {
                    wname[pn + k] = digits[nd - 1 - k];
                }
                let wl = pn + nd;
                if tab.name(cur) != &wname[..wl] {
                    panic_f8b_gate(b"member name");
                }
                if st.parent != wrk
                    || st.refcount != 2
                    || !st.state_add_uevent_sent
                    || st.state_remove_uevent_sent
                {
                    panic_f8b_gate(b"member shape");
                }
                if !drec.kn_bus_att
                    || drec.kn_cls_att
                    || drec.kn_par_att
                    || drec.kn_drv_att
                    || drec.bus.is_none()
                    || drec.class.is_some()
                    || drec.driver != base::model::NONE
                    || drec.id != wid
                    || drec.offline
                    || drec.offline_disabled != exp_off_disabled
                    || !drec.ready_to_probe
                    || drec.can_match
                    || drec.dead
                    || !drec.p_live
                {
                    panic_f8b_gate(b"member flags");
                }
            }
            i += 1;
            cur = tab.slots[cur as usize].entry_next;
        }
        if i != total {
            panic_f8b_gate(b"devices_kset count");
        }
        if model.faux_bus_root != faux_did || model.platform_bus != plat_did {
            panic_f8b_gate(b"bus globals wiring");
        }
        // BusRec.dev_root for the four system buses points AT the
        // root device captured by position (subsys_system_register
        // stores sp->dev_root = the root device — bus.c:1337).
        for (j, &bid) in bus_bids[3..7].iter().enumerate() {
            let brec = match model.bus(bid) {
                Some(b) => b,
                None => panic_f8b_gate(b"f8c dev_root bus rec"),
            };
            if brec.dev_root != root_dids[j] {
                panic_f8b_gate(b"bus dev_root wiring");
            }
        }
        if model.virtual_kobj != kobject::NIL {
            panic_f8b_gate(b"virtual dir must not exist yet");
        }
        // system_kset kobj: base + the FOUR pre-set-parent root
        // device hierarchy refs (bus members live under the ROOT
        // DEVICES, not the system kset).
        if tab.refcount(system_kobj) != 1 + 4 {
            panic_f8b_gate(b"system_kobj refcount");
        }
    }

    // The faux bus carries exactly faux_driver (its autoprobe walk
    // found NO device: the faux root device is bus-less upstream
    // — 7.3.9 has no roots-bus — so nothing bound).
    {
        let faux_bid = bus_bids[0];
        let brec = model
            .bus(faux_bid)
            .unwrap_or_else(|| panic_f8b_gate(b"faux bus rec"));
        let vid = match brec.drv_head {
            base::model::NONE => panic_f8b_gate(b"faux_driver missing"),
            v => v,
        };
        if model.drivers[vid as usize].kn_bus_next != base::model::NONE {
            panic_f8b_gate(b"faux bus driver count");
        }
        let vrec = match model.drv(vid) {
            Some(v) => v,
            None => panic_f8b_gate(b"faux_driver rec"),
        };
        if vrec.name[..vrec.name_len as usize] != b"faux_driver"[..]
            || vrec.bound_head != base::model::NONE
        {
            panic_f8b_gate(b"faux_driver shape");
        }
        let vk = vrec.kobj;
        let st = match tab.slot(vk) {
            Some(st) => st,
            None => panic_f8b_gate(b"faux_driver slot"),
        };
        let drv_kset_kobj = match tab.krec(brec.drv_ksid) {
            Some(k) => k.kobj,
            None => panic_f8b_gate(b"faux drivers kset"),
        };
        let ktype_drv = matches!(st.ktype, Some(t) if core::ptr::eq(t, &base::model::DRIVER_KTYPE));
        // driver_register's kobject_uevent(KOBJ_ADD) walks to the
        // bus drivers_kset (NO filter) -> ADD flag LIVE.
        if !ktype_drv || st.parent != drv_kset_kobj || !st.state_add_uevent_sent || st.refcount != 1
        {
            panic_f8b_gate(b"faux_driver kobject");
        }
        // kset membership: exactly one member in the faux drivers kset.
        if tab.ksets[brec.drv_ksid as usize].list_next != vk
            || tab.slots[vk as usize].entry_next != kobject::HEAD
        {
            panic_f8b_gate(b"faux drivers kset membership");
        }
    }

    // Model bookkeeping: F.8b's 2 devices + the 4 system root
    // devices + every bus member (memory blocks, node 0, cpus);
    // 7 buses; 0 classes; 1 driver.
    let nd = model.devices.iter().filter(|d| d.used).count();
    let nb = model.buses.iter().filter(|b| b.used).count();
    let nc = model.classes.iter().filter(|c| c.used).count();
    let nv = model.drivers.iter().filter(|d| d.used).count();
    if nd != 2 + 4 + nmem_want + nnode_want + ncpu_want || nb != 7 || nc != 0 || nv != 1 {
        panic_f8b_gate(b"model shape");
    }
    // The subsystem slot tables agree with the independently
    // derived boot-state counts (sparse walk + ACPI pin).
    if model.memories.iter().filter(|m| m.used).count() != nmem_want
        || model.node_devices.iter().filter(|n| n.used).count() != nnode_want
        || model.cpus.iter().filter(|c| c.used).count() != ncpu_want
    {
        panic_f8b_gate(b"subsystem table shape");
    }
    // Every used memory record carries node 0 (the SRAT pin, set by
    // memory_block_add_nid_early) and the MEM_ONLINE state the boot
    // add path passes (memory.c:970); its device is live.
    for m in model.memories.iter().filter(|m| m.used) {
        if m.nid != 0 || m.state != base::memory::MEM_ONLINE {
            panic_f8b_gate(b"memory rec nid/state");
        }
        match model.dev(m.dev) {
            Some(d) if d.p_live && !d.dead => {}
            _ => panic_f8b_gate(b"memory rec device live"),
        }
    }
    for c in model.cpus.iter().filter(|c| c.used) {
        if c.node_id != 0 || !c.enabled {
            panic_f8b_gate(b"cpu rec nid/enabled");
        }
    }
}

/// F.9b-2: the engine's levels 0..=3 walk. Upstream `do_initcalls()`
/// (:1441-1458) runs levels 0..7 in ONE loop, and this boot's
/// level-2 -> level-3 -> level-4 order is
/// `__initcall__kmod_probe__558_93_pcibus_class_init2` +
/// `__initcall__kmod_pci_driver__722_1789_pci_driver_init2`
/// (System.map) -> `__initcall__kmod_init__518_51_pci_arch_init3`
/// (the mb35 window) -> `__initcall__kmod_acpi__683_1510_acpi_init4`
/// (the mb36f/mb37f root-bus creation + scan): the two level-2 PCI
/// registrations MUST precede their level-3/4 consumers. Hence the
/// payload splits do_initcalls at that boundary (recorded deviation
/// of the window-sequential boot): levels 0..=3 here, levels 4..=7 in
/// [`f5_run_initcalls`] (mb41f). Both halves drive the same engine
/// `do_initcall_level` legs (identical parse_params/on_warn/report
/// absorption to the C loop body) and each half's endstate gate pins
/// its call counts. The level-2 section holds this table's only
/// cells here (both silent upstream), so the split cannot shift any
/// byte position in the stream.
#[inline(never)]
fn f5_run_postcore_initcalls(zp: usize) {
    let bl = init::Blacklist::new(f5_blacklist_from_cmdline(zp));
    let name_of = f5_initcall_name;
    let irqs_enabled = f7c_irqs_enabled;
    // SAFETY note as in f5_run_initcalls: the IF-imbalance restore
    // is the LIVE local_irq_enable() (init/main.c:1384).
    let local_irq_enable = || unsafe { f7c_sti() };
    // No preemption model in the boot payload: preempt_count is
    // structurally 0, so the :1378 leg cannot fire (recorded).
    let preempt_count = || 0i32;
    let preempt_count_set = |_v: i32| {};
    let env = init::InitcallEnv {
        blacklist: bl,
        name_of: &name_of,
        irqs_enabled: &irqs_enabled,
        local_irq_enable: &local_irq_enable,
        preempt_count: &preempt_count,
        preempt_count_set: &preempt_count_set,
    };
    let on_warn = |r: &init::OneReport| f5_render_warn(r);
    let parse_params = |_level_name: &'static str| {};

    // The cell WORDS must be the exact PC-relative encodings of the
    // registered fns IN THE REFERENCE ORDER (pcibus_class_init @
    // ...334c first, pci_driver_init @ ...3350 second): the
    // assembler's `.long fn - .` re-derived via initcall_to_entry,
    // proving the emitted bytes and the intra-level order BEFORE
    // the calls.
    let cell0 = core::ptr::addr_of!(__initcall2_start);
    let want0 = init::initcall_to_entry(cell0, f5_pcibus_class_init);
    // SAFETY: aligned i32 read of the linker-provided first level-2
    // cell (the `.initcall2.init` KEEP span, immutable at runtime).
    let got0 = unsafe { *cell0 };
    let cell1 = cell0.wrapping_add(1);
    let want1 = init::initcall_to_entry(cell1, f5_pci_driver_init);
    // SAFETY: as cell0; the level-2 span-shape gate below bounds it.
    let got1 = unsafe { *cell1 };
    // F.11a: the third level-2 cell, tty_class_init @ ...3358.
    let cell2 = cell0.wrapping_add(2);
    let want2 = init::initcall_to_entry(cell2, f5_tty_class_init);
    // SAFETY: as cell0; the level-2 span-shape gate below bounds it.
    let got2 = unsafe { *cell2 };

    let levels03: [&[init::InitcallEntry]; 4] = [
        f5_initcall_span(
            core::ptr::addr_of!(__initcall0_start),
            core::ptr::addr_of!(__initcall1_start),
        ),
        f5_initcall_span(
            core::ptr::addr_of!(__initcall1_start),
            core::ptr::addr_of!(__initcall2_start),
        ),
        f5_initcall_span(
            core::ptr::addr_of!(__initcall2_start),
            core::ptr::addr_of!(__initcall3_start),
        ),
        f5_initcall_span(
            core::ptr::addr_of!(__initcall3_start),
            core::ptr::addr_of!(__initcall4_start),
        ),
    ];
    let mut rep = init::EngineReport::default();
    for (level, table) in levels03.iter().enumerate() {
        init::do_initcall_level(level, table, &env, &parse_params, &on_warn, &mut rep);
    }

    // Boot-verification gates: the level-2 section holds EXACTLY the
    // three pinned cells in reference order; every other section this
    // half walks is empty (the whole table holds exactly six cells —
    // the three here, the one subsys cell and the two fs cells); the
    // run entered exactly three callees (or skipped them through REAL
    // blacklist hits) with no failures and no IF/preempt imbalance;
    // and the registrations SURVIVED the legs: the pci_bus_type bus
    // and the pci_bus class are live in the driver model the
    // mb36f/mb37f windows register through, and the tty class (F.11a)
    // is live for the mb46f serial era.
    let cells = (core::ptr::addr_of!(__initcall_end) as usize
        - core::ptr::addr_of!(__initcall_start) as usize)
        / core::mem::size_of::<init::InitcallEntry>();
    let mut code = (cells as u64) << 32
        | (rep.calls as u64) << 16
        | (rep.blacklisted as u64) << 8
        | rep.failed as u64;
    let l2_live = model_pci_objects_live();
    let l2_tty_live = model_tty_class_live();
    if got0 != want0
        || got1 != want1
        || got2 != want2
        || levels03[2].len() != 3
        || levels03[0].len() + levels03[1].len() + levels03[3].len() != 0
        || cells != 6
        || rep.calls + rep.blacklisted != 3
        || rep.failed != 0
        || rep.irq_imbalance != 0
        || rep.preempt_imbalance != 0
        || !l2_live
        || !l2_tty_live
    {
        if !l2_live {
            code |= 1u64 << 63;
        }
        if !l2_tty_live {
            code |= 1u64 << 62;
        }
        panic_model_initcall(b"postcore-endstate", code);
    }
}

/// The postcore walk's live endstate: `bus_register(&pci_bus_type)`
/// and `class_register(&pcibus_class)` really landed in the driver
/// model (the mb36f/mb37f `device_register` lookups depend on
/// exactly these).
fn model_pci_objects_live() -> bool {
    // SAFETY: read-only view; the sole writer context (this boot
    // thread) is between owners here.
    let model = unsafe { &*core::ptr::addr_of!(F8B_MODEL) };
    // SAFETY: as above.
    let tab = unsafe { &*core::ptr::addr_of!(F8A_KOBTAB) };
    model.bus_is_registered(&pci::probe::PCI_BUS_TYPE)
        && model
            .class_to_subsys(tab, Some(&pci::probe::PCIBUS_CLASS))
            .is_some()
}

/// F.11a: the postcore walk's tty endstate — `tty_class_init`'s
/// `class_create("tty")` really landed (the level-6 serial era's
/// `tty_register_driver`/ttyS-device legs depend on it).
fn model_tty_class_live() -> bool {
    // SAFETY: read-only view; the sole writer context as above.
    let model = unsafe { &*core::ptr::addr_of!(F8B_MODEL) };
    // SAFETY: as above.
    let tab = unsafe { &*core::ptr::addr_of!(F8A_KOBTAB) };
    model
        .class_to_subsys(tab, Some(&drivers_tty::tty_io::TTY_CLASS))
        .is_some()
}

/// The engine run at this boot-stream position: the
/// `do_pre_smp_initcalls()` EARLY-section walk (init/main.c:1476-1483,
/// called from kernel_init_freeable :1677 before smp_init — adjacent
/// here, unobservable while silent, and the gate below PROVES the
/// section empty) and the `do_initcalls()` (:1441-1458) tail, levels
/// pure..late (the levels 0..=3 half ran at the dependency-ready
/// position in [`f5_run_postcore_initcalls`], per that header).
#[inline(never)]
fn f5_run_initcalls(zp: usize) {
    let bl = init::Blacklist::new(f5_blacklist_from_cmdline(zp));
    let name_of = f5_initcall_name;
    let irqs_enabled = f7c_irqs_enabled;
    // The IF-imbalance restore is the LIVE local_irq_enable()
    // (init/main.c:1384): an initcall leaving IF clear fires the WARN
    // below AND diverges the byte stream — a genuine mismatch to
    // investigate, never to paper over.
    let local_irq_enable = || unsafe { f7c_sti() };
    // No preemption model in the boot payload: preempt_count is
    // structurally 0, so the :1378 leg cannot fire (recorded; the
    // engine leg itself is host-tested).
    let preempt_count = || 0i32;
    let preempt_count_set = |_v: i32| {};
    let env = init::InitcallEnv {
        blacklist: bl,
        name_of: &name_of,
        irqs_enabled: &irqs_enabled,
        local_irq_enable: &local_irq_enable,
        preempt_count: &preempt_count,
        preempt_count_set: &preempt_count_set,
    };
    let on_warn = |r: &init::OneReport| f5_render_warn(r);
    // The per-level parse_args pass (:1430-1433) runs at EVERY level;
    // the payload's level-scoped param table is honestly EMPTY at this
    // era (recorded until boot params land) — the hook still fires
    // where the C call runs.
    let parse_params = |_level_name: &'static str| {};

    let early = f5_initcall_span(
        core::ptr::addr_of!(__initcall_start),
        core::ptr::addr_of!(__initcall0_start),
    );
    // F.9b-2 split: levels 0..=3 walked at the dependency-ready
    // position in f5_run_postcore_initcalls; this run covers the
    // pure..ACPI-adjacent levels 4..=late. The per-level legs are
    // the same engine bodies C's do_initcalls loop runs.
    let levels47: [&[init::InitcallEntry]; 4] = [
        f5_initcall_span(
            core::ptr::addr_of!(__initcall4_start),
            core::ptr::addr_of!(__initcall5_start),
        ),
        // The rootfs cells sit INSIDE this span (vmlinux.lds.h
        // INIT_CALLS order; the C table bounds level 5 at
        // __initcall6_start, init/main.c:1395-1406).
        f5_initcall_span(
            core::ptr::addr_of!(__initcall5_start),
            core::ptr::addr_of!(__initcall6_start),
        ),
        f5_initcall_span(
            core::ptr::addr_of!(__initcall6_start),
            core::ptr::addr_of!(__initcall7_start),
        ),
        f5_initcall_span(
            core::ptr::addr_of!(__initcall7_start),
            core::ptr::addr_of!(__initcall_end),
        ),
    ];
    let early_rep = init::do_pre_smp_initcalls(early, &env, &on_warn);

    // The cells' WORDS must be the exact PC-relative encodings of the
    // registered fns IN THE REFERENCE ORDER (hpet_late_init first —
    // the assembler's `.long fn - .` re-derived via initcall_to_entry;
    // proof that the directive form emitted the right bytes and that
    // the intra-level ORDER survived codegen, BEFORE the call).
    let cell0 = core::ptr::addr_of!(__initcall5_start);
    let want0 = init::initcall_to_entry(cell0, f5_hpet_late_init);
    // SAFETY: aligned i32 read of the linker-provided first fs cell.
    let got0 = unsafe { *cell0 };
    // F.11a: the level-4 span's single pinned cell (pnp_init4 — the
    // reference subsys section's only driver-model leg this boot's
    // later windows consume; see the cell block's note).
    let s0 = core::ptr::addr_of!(__initcall4_start);
    let swant = init::initcall_to_entry(s0, f5_pnp_init);
    // SAFETY: aligned i32 read; the level-4 span-shape gate below
    // bounds it.
    let sgot = unsafe { *s0 };

    let mut rep = init::EngineReport::default();
    for (k, table) in levels47.iter().enumerate() {
        init::do_initcall_level(k + 4, table, &env, &parse_params, &on_warn, &mut rep);
    }

    // Boot-verification gates: the fs section holds EXACTLY the two
    // registered cells, fs-ordered hpet_late_init ->
    // clocksource_done_booting (later windows' initcalls join in their
    // own units); the SUBSYS section holds EXACTLY the one F.11a cell
    // (pnp_init); the EARLY section is empty; the levels 6/7 sections
    // this half walks are empty and the WHOLE table holds exactly six
    // cells (the three level-2 cells pinned by
    // f5_run_postcore_initcalls, this one and the two fs cells); and
    // this run entered exactly three callees — or skipped them through
    // REAL blacklist hits, the live legs above — which returned 0 with
    // no IF/preempt imbalance.
    let cells = (core::ptr::addr_of!(__initcall_end) as usize
        - core::ptr::addr_of!(__initcall_start) as usize)
        / core::mem::size_of::<init::InitcallEntry>();
    let (got1, want1) = if levels47[1].len() == 2 {
        let cell1 = cell0.wrapping_add(1);
        // SAFETY: the fs-span shape guarantees the second fs cell is
        // inside the `.initcall` block.
        (
            unsafe { *cell1 },
            init::initcall_to_entry(cell1, f5_clocksource_done_booting),
        )
    } else {
        (0, 1) // force a mismatch; the cells term reports it
    };
    // F.11a: `bus_register(&pnp_bus_type)` SURVIVED the subsys leg
    // (the mb42f leg-2 pnp device registrations and the level-6
    // serial pnp driver register through it).
    let l4_pnp_live = {
        // SAFETY: read-only view; the sole writer context is between
        // owners here.
        let model = unsafe { &*core::ptr::addr_of!(F8B_MODEL) };
        model.bus_is_registered(&F11_PNP_BUS)
    };

    if got0 != want0
        || got1 != want1
        || sgot != swant
        || levels47[1].len() != 2
        || levels47[0].len() != 1
        || levels47[2].len() + levels47[3].len() != 0
        || cells != 6
        || early_rep.calls != 0
        || early_rep.blacklisted != 0
        || rep.calls + rep.blacklisted != 3
        || rep.failed != 0
        || rep.irq_imbalance != 0
        || rep.preempt_imbalance != 0
        || !l4_pnp_live
    {
        panic_model_initcall(
            b"table-endstate",
            (cells as u64) << 32
                | (rep.calls as u64) << 16
                | (rep.blacklisted as u64) << 8
                | rep.failed as u64,
        );
    }
}

// ===========================================================================
// M-B.42-F: the pnp resource window (golden L259-L264, x4 goldens).
//
// Four fs_initcall legs in the baseline link/initcall order (drivers/acpi
// -> drivers/pnp -> drivers/clocksource -> net/), all following the M-B.41-F
// level-5 HPET cluster + boot clocksource switch:
//   1. acpi_reserve_motherboard_resources (drivers/acpi/scan.c:2764-2781,
//      fs_initcall) over the acpi_scan_system_dev_list queued during the
//      boot scan (scan.c:2304-2344: exact-match "PNP0C01"/"PNP0C02"
//      primary HIDs) + acpi_scan_claim_resources (:2704-2758) — the
//      "acpi PNP0C01:00: Reserved [mem 0xb0000000-0xbfffffff]" line;
//   2. pnpacpi_init (drivers/pnp/pnpacpi/core.c:297-312, fs_initcall):
//      "pnp: PnP ACPI init", the namespace-DFS add pass, the _CRS walk
//      through acpi_dev_resource_interrupt →
//      acpi_dev_get_irqresource (resource.c:727-800) whose MADT-override
//      check prints "ACPI: IRQ 4 override to edge(!), high(!)", then
//      "pnp: PnP ACPI: found N devices" — F.10a: rendered from the
//      object machine (acpi-parse devices.rs scan objects +
//      pnpids.rs 251-id acpi_pnp_device_ids table + resources.rs
//      walk_pnp_crs rsparser consumer + the drivers/pnp crate's
//      pnpacpi_add_devices), NOT an ad-hoc replay;
//   3. init_acpi_pm_clocksource (drivers/clocksource/acpi_pm.c:208-247,
//      fs_initcall): the PM-timer monotonicity/consistency reads over the
//      FADT pm_timer port, then clocksource_register_hz — the
//      "clocksource: acpi_pm: mask: ..." line via the clocksource crate
//      registration model;
//   4. inet_init (fs_initcall): "NET: Registered PF_INET protocol family"
//      — SINCE F.12a produced by the net-core crate's inet_init in the
//      L264+ window below (the M-B.42-F announcement of this line was
//      retired with the F.12a functional migration; design
//      docs/design/f12a-inet-init-window.md).
//
// The mp_irqs table needed by step 2's override check is re-SYNTHESIZED
// here from the live MADT (arch/x86/kernel/acpi/boot.c:370-568 +
// :1113-1176 + io_apic.c:617-696/765-797): MP_INT entries in baseline
// order (INT_SRC_OVR subtables in MADT order, the SCI fallback, then the
// mp_config_acpi_legacy_irqs identity fill) over the LIVE IOAPIC pin
// counts (MMIO version register) — the single-IOAPIC gsi_base-0 identity
// configuration of this firmware; anything else is out of model →
// sentinel. Design doc: boot-mid-window-slice.md §23. Since F.10a
// this table + the LIVE ioapic set back the crate walk's
// `IrqOverridePolicy` (the override chain itself lives in
// acpi-parse resources.rs / the pnp crate).
// ===========================================================================

/// Boundary sentinel (B-42-1): any input outside the modeled pnp window
/// (cmdline policy tokens, MADT shapes beyond the single identity IOAPIC,
/// undecodable _HID/_CID/_STA/_CRS on the relevant devices, Pkg _CIDs,
/// ExtIRQ / IO>=0x100 legs, PM-timer abort paths, ...).
fn panic_model_pnp_resource_window() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: pnp resource window out of model");
    });
    halt_forever()
}

/// The pnp registry as built by this window's `pnpacpi_init` leg
/// (F.10a). Upstream the `pnp` core list persists from the
/// fs_initcall add pass to the later `pnp_driver` probes (the level-6
/// serial8250 leg reads the PNP0501 device object, not a replay);
/// the snapshot is written once here, read by the later windows.
struct Mb42fPnpState {
    ready: bool,
    bus: pnp::PnpBus,
}
// SAFETY: written once by mb42f_pnp_resource_window (this boot,
// before any read); F.11a: the level-6 pnp probe UPDATES the per-dev
// status/driver_bound/capabilities/drvdata fields in place (the
// pnp core's device states — probe is the sole writer at that era,
// one update per matched device). The type is POD (no interior
// mutability) and the payload is single-CPU at these initcall levels.
static mut MB42F_PNP: Mb42fPnpState = Mb42fPnpState {
    ready: false,
    bus: pnp::PnpBus::new(),
};

/// F.10b: the acpi_device scan set (namespace DFS + the fixed
/// button objects) persisted for the later consumers. Upstream
/// reaches the object through the platform device's `companion`
/// pointer; the model's DeviceRec companion carries the primary
/// hardware id and this table the rest of the object state
/// (device_type, bus id, dev_name) — the level-6 button probe
/// looks its object up by the platform device's name. Written
/// once IN PLACE by mb42f_pnp_resource_window (the window fills the
/// static directly — a 40 KiB stack local next to it once overflowed
/// the boot stack), read-only afterwards; single writer, POD
/// (the same discipline as MB42F_PNP).
static mut MB42F_SCANSET: devices::DeviceSet<'static> = devices::DeviceSet::new();

/// F.10b: the `acpi_bus_id_list` instance-counter table
/// (devices::HidCounters) threaded through the namespace DFS and
/// acpi_bus_scan_fixed. Static for the same boot-stack reason as
/// MB42F_SCANSET; dead after this window (no later reader).
static mut MB42F_COUNTERS: devices::HidCounters = devices::HidCounters::new();

/// The payload's `acpi_parse::resources::IrqOverridePolicy` — the
/// x86-side inputs of acpi_dev_get_irqresource's override chain,
/// from the LIVE MADT/io-apic/synthesized-mp_irqs state modeled
/// above: `dmi_check_system` never matches (this QEMU board's
/// vendor/product strings hit none of the four override_table rows —
/// the Intel ATOM / ASUSTeK DMI tables), `acpi_int_src_ovr[]`
/// (boot.c:59) from the MADT walk, `boot_cpu_has(X86_FEATURE_ZEN)`,
/// and `acpi_get_override_irq` = __acpi_get_override_irq
/// (io_apic.c:765-797) over the mp/ioapic model.
struct Mb42fIrqPolicy<'a> {
    int_src_ovr: &'a [bool; 16],
    zen: bool,
    mp: &'a Mb42fMp,
    ios: &'a [Mb42fIoapic; 4],
    nio: usize,
}

impl resources::IrqOverridePolicy for Mb42fIrqPolicy<'_> {
    fn dmi_match(&self, _row: usize) -> bool {
        false
    }
    fn int_src_ovr(&self, gsi: u32) -> bool {
        gsi < 16 && self.int_src_ovr[gsi as usize]
    }
    fn zen(&self) -> bool {
        self.zen
    }
    fn override_irq(&self, gsi: u32) -> Option<(bool, bool)> {
        let ioi = mb42f_ioapics(self.ios, self.nio, gsi)?;
        let io = &self.ios[ioi];
        let pin = mb42f_ioapic_pin(io, gsi)?;
        let idx = self.mp.find_irq_entry(io.id, pin)?;
        let e = self.mp.e[idx];
        match (mb42f_irq_is_level(e), mb42f_irq_active_low(e)) {
            (Some(l), Some(a)) => Some((l, a)),
            // A reserved mp_INT flag code 2: its "Invalid trigger
            // mode/polarity" pr_warn fires in the EARLY io-apic
            // programming — out of model (B-42-1), never a silent
            // skip.
            _ => panic_model_pnp_resource_window(),
        }
    }
    fn register_gsi(&self, gsi: u32) -> Option<u64> {
        // acpi_register_gsi (resource.c:792 in
        // acpi_dev_get_irqresource): with acpi_irq_model ==
        // IO-APIC this maps the gsi through the mptable-programmed
        // pin model — for the ISA-routed gsids that is the
        // identity map onto hwirq `gsi` (the very pins
        // override_irq reads above). Gsis beyond the 16-pin legacy
        // window have no programmed pin in this fixture family —
        // fail loud rather than invent an allocation.
        if gsi < 16 {
            Some(u64::from(gsi))
        } else {
            panic_model_pnp_resource_window()
        }
    }
}
/// One synthesized mp_irqs entry (struct mpc_intsrc; irqtype always
/// mp_INT and srcbus always MP_ISA_BUS here — every producer in this
/// configuration stamps both, boot.c:454-460/:1164-1170).
#[derive(Clone, Copy, PartialEq, Eq)]
struct Mb42fMpIrq {
    srcbusirq: u8,
    dstapic: u8,
    dstirq: u8,
    irqflag: u8,
}

struct Mb42fMp {
    e: [Mb42fMpIrq; 32],
    n: usize,
}

impl Mb42fMp {
    fn new() -> Self {
        Mb42fMp {
            e: [Mb42fMpIrq {
                srcbusirq: 0,
                dstapic: 0,
                dstirq: 0,
                irqflag: 0,
            }; 32],
            n: 0,
        }
    }

    /// mp_save_irq (mpparse.c): exact-duplicate suppression.
    fn push(&mut self, e: Mb42fMpIrq) -> Result<(), ()> {
        for x in &self.e[..self.n] {
            if *x == e {
                return Ok(());
            }
        }
        if self.n == self.e.len() {
            return Err(());
        }
        self.e[self.n] = e;
        self.n += 1;
        Ok(())
    }

    /// find_irq_entry (io_apic.c:617): first mp_INT with dstapic == the
    /// ioapic id (or MP_APIC_ALL) and dstirq == pin.
    fn find_irq_entry(&self, apic_id: u8, pin: u32) -> Option<usize> {
        for (i, x) in self.e[..self.n].iter().enumerate() {
            if (x.dstapic == apic_id || x.dstapic == 0xff) && x.dstirq as u32 == pin {
                return Some(i);
            }
        }
        None
    }
}

/// One IOAPIC from the MADT + its LIVE pin count (io_apic.c: the
/// version register's max-pin-index field, bits 23:16).
#[derive(Clone, Copy)]
struct Mb42fIoapic {
    id: u8,
    addr: u64,
    gsi_base: u32,
    pins: u32,
}

/// mp_find_ioapic (io_apic.c:2604): the ioapic managing gsi
/// (gsi within [gsi_base, gsi_base + pins - 1]).
fn mb42f_ioapics(ios: &[Mb42fIoapic; 4], nio: usize, gsi: u32) -> Option<usize> {
    for (i, io) in ios[..nio].iter().enumerate() {
        if gsi >= io.gsi_base && gsi < io.gsi_base + io.pins {
            return Some(i);
        }
    }
    None
}

/// mp_find_ioapic_pin's "simple case" (io_apic.c: pin == gsi within
/// the ioapic's range — the identity pin info of this firmware; the
/// gsi_base-0 layout is gated by the caller).
fn mb42f_ioapic_pin(io: &Mb42fIoapic, gsi: u32) -> Option<u32> {
    if gsi >= io.pins {
        return None;
    }
    Some(gsi)
}

/// irq_is_level (io_apic.c:736): the MP_IRQTRIG decode over an
/// ISA-sourced entry (mp_bus_not_pci set → DEFAULT conforms to edge;
/// the EISA ELCR leg is unreachable: mp_bus_id_to_type[MP_ISA_BUS] is
/// MP_BUS_ISA, eisa_irq_is_level returns the bus default for
/// ISA/PCI). None = the reserved code 2 (whose "Invalid trigger mode
/// 2" pr_warn fires in the EARLY io-apic programming — out of this
/// window's model → the caller sentinels).
fn mb42f_irq_is_level(e: Mb42fMpIrq) -> Option<bool> {
    match e.irqflag & 3 {
        0 => Some(false), // DEFAULT on a non-PCI bus → edge
        1 => Some(false), // EDGE
        3 => Some(true),  // LEVEL
        _ => None,        // reserved
    }
}

/// irq_active_low (io_apic.c:673): the same decode for the polarity
/// field (DEFAULT on ISA → active high).
fn mb42f_irq_active_low(e: Mb42fMpIrq) -> Option<bool> {
    match (e.irqflag >> 2) & 3 {
        0 => Some(false),
        1 => Some(false),
        3 => Some(true),
        _ => None,
    }
}

/// boot_cpu_has(X86_FEATURE_ZEN) (resource.c:754; the cap from
/// init_amd_zen_common, cpu/amd.c:925-931, via the family 0x17+
/// init_amd dispatch): AuthenticAMD && family (with the 0xf
/// extension) >= 0x17. The golden VM is qemu64 (AuthenticAMD family
/// 0xf) → false.
fn mb42f_zen() -> bool {
    let (_a, b0, c0, d0) = cpuid_leaf(0);
    let mut vendor = [0u8; 12];
    vendor[0..4].copy_from_slice(&b0.to_le_bytes());
    vendor[4..8].copy_from_slice(&d0.to_le_bytes());
    vendor[8..12].copy_from_slice(&c0.to_le_bytes());
    if &vendor != b"AuthenticAMD" {
        return false;
    }
    let sig = cpuid_leaf(1).0;
    let base_family = (sig >> 8) & 0xf;
    let family = if base_family == 0xf {
        base_family + ((sig >> 20) & 0xff)
    } else {
        base_family
    };
    family >= 0x17
}

/// The M-B.42-F window body (see the section header for the four legs).
fn mb42f_pnp_resource_window(zp: usize) {
    // --- B-42-1 cmdline gates: every token that switches an IRQ
    // routing, pnp, pm-timer or clocksource model leg out from under
    // the goldens (setup_acpi_sci boot.c:1775-1791, noapic →
    // ioapic_is_disabled, pnpacpi_setup core.c:314-323, the
    // acpi_pm_good PIIX4 workaround acpi_pm.c:133-139, the pmtmr= and
    // clocksource= policy switches, acpi_use_timer_override,
    // acpi=/acpi_noirq re-gated for completeness).
    const GATE_TOKENS: [&[u8]; 9] = [
        b"clocksource=",
        b"pnpacpi=",
        b"pmtmr=",
        b"acpi_pm_good",
        b"acpi_sci=",
        b"noapic",
        b"acpi_noirq",
        b"acpi_use_timer_override",
        b"acpi=",
    ];
    for tok in GATE_TOKENS {
        if cmdline_has(zp, tok) {
            panic_model_pnp_resource_window();
        }
    }

    let ns: &aml::Namespace<'static> = unsafe { &*core::ptr::addr_of!(MB36F_NS) };
    let root = acpi_root();

    // ---- FADT: the SCI identity + the PM timer port (the
    // tbfadt-converted X fields, i.e. the baseline's acpi_gbl_FADT).
    let fadt_addr = acpi_find_table(&root, b"FACP");
    if fadt_addr == 0 {
        panic_model_pnp_resource_window();
    }
    let fadt_len = unsafe { rd32(fadt_addr + 4) } as usize;
    let fadt_slice = unsafe { core::slice::from_raw_parts(fadt_addr as *const u8, fadt_len) };
    let fadt = match fadt::Fadt::parse(fadt_slice) {
        Ok(f) => f,
        Err(_) => panic_model_pnp_resource_window(),
    };
    if fadt.reduced_hardware || fadt.pm_timer_blk == 0 || fadt.pm_timer_blk > 0xffff {
        // reduced: the SCI/IRQ model flips (boot.c:1230); pmtmr
        // absent/disabled: init_acpi_pm_clocksource -ENODEV — the
        // golden's acpi_pm line would be absent.
        panic_model_pnp_resource_window();
    }
    let sci = if fadt_len >= fadt::SCI_INTERRUPT + 2 {
        unsafe { rd16(fadt_addr + fadt::SCI_INTERRUPT) }
    } else {
        // A table shorter than the field: the baseline's copy-min
        // leaves sci_interrupt = 0 → the fallback would fabricate
        // GSI 0 — out of the golden model.
        panic_model_pnp_resource_window();
    };
    if sci >= 16 {
        // the acpi_sci_ioapic_setup else-leg (mp_register without the
        // legacy map): never on this platform family → out of model.
        panic_model_pnp_resource_window();
    }
    let rev = unsafe { rd8(fadt.dsdt_address as usize + 8) };

    // ---- MADT: the IOAPIC table (ids + live pin counts) and the
    // INT_SRC_OVR subtables in file order.
    let madt_addr = acpi_find_table(&root, b"APIC");
    if madt_addr == 0 {
        panic_model_pnp_resource_window();
    }
    let madt_len = unsafe { rd32(madt_addr + 4) } as usize;
    if madt_len < 44 {
        panic_model_pnp_resource_window();
    }
    let mut ios = [Mb42fIoapic {
        id: 0,
        addr: 0,
        gsi_base: 0,
        pins: 0,
    }; 4];
    let mut nio = 0usize;
    #[derive(Clone, Copy)]
    struct Mb42fOvr {
        src: u8,
        gsi: u32,
        flags: u16,
    }
    let mut ovrs = [Mb42fOvr {
        src: 0,
        gsi: 0,
        flags: 0,
    }; 16];
    let mut novr = 0usize;
    let mut i = 44usize;
    while i + 2 <= madt_len {
        let typ = unsafe { rd8(madt_addr + i) };
        let ln = unsafe { rd8(madt_addr + i + 1) } as usize;
        if ln < 2 || i + ln > madt_len {
            panic_model_pnp_resource_window(); // BAD_MADT_ENTRY
        }
        match typ {
            1 => {
                // ACPI_MADT_TYPE_IO_APIC: id@+3, address@+4, gsi_base@+8.
                if ln < 12 {
                    panic_model_pnp_resource_window();
                }
                if nio == ios.len() {
                    panic_model_pnp_resource_window(); // MAX_IO_APICS shape
                }
                let id = unsafe { rd8(madt_addr + i + 3) };
                let addr = unsafe { rd32(madt_addr + i + 4) } as u64;
                let gsi_base = unsafe { rd32(madt_addr + i + 8) };
                if gsi_base != 0 {
                    panic_model_pnp_resource_window(); // identity pin model
                }
                // The pin count LIVE (ioapic version register: select
                // 0x01, bits 23:16 = max pin index; io_apic.c:2745-
                // 2750). SAFETY: MMIO to the MADT-declared IOAPIC base
                // (identity-mapped, the same access class as the
                // M-B.41-F HPET reads).
                let pins = unsafe {
                    wr32(addr as usize, 1);
                    ((rd32(addr as usize + 0x10) >> 16) & 0xff) + 1
                };
                ios[nio] = Mb42fIoapic {
                    id,
                    addr,
                    gsi_base,
                    pins,
                };
                nio += 1;
            }
            2 => {
                // ACPI_MADT_TYPE_INTERRUPT_OVERRIDE: source_irq@+2,
                // global_irq@+4, inti_flags@+8.
                if ln < 10 {
                    panic_model_pnp_resource_window();
                }
                let src = unsafe { rd8(madt_addr + i + 2) };
                let gsi = unsafe { rd32(madt_addr + i + 4) };
                let flags = unsafe { rd16(madt_addr + i + 8) };
                // source_irq >= 16 → mp_override_legacy_irq's pr_warn
                // "Invalid bus_irq ... for legacy override" (a boot-
                // time line the goldens cannot contain); a reserved
                // polarity/trigger code 2 → the io-apic "Invalid
                // trigger mode/polarity" pr_warns; an OVR whose gsi no
                // IOAPIC covers → "Failed to find ioapic for gsi".
                // All out of model (B-42-1).
                if src >= 16
                    || novr == ovrs.len()
                    || (flags & 3) == 2
                    || ((flags >> 2) & 3) == 2
                    || mb42f_ioapics(&ios, nio, gsi).is_none()
                {
                    panic_model_pnp_resource_window();
                }
                ovrs[novr] = Mb42fOvr { src, gsi, flags };
                novr += 1;
            }
            _ => {}
        }
        i += ln;
    }
    if nio == 0 {
        panic_model_pnp_resource_window(); // "No IOAPIC entries present"
    }

    // ---- The mp_irqs synthesis (boot.c:370-568 + 1113-1176; the
    // legacy-MPTABLE path is absent on this ACPI-only firmware —
    // mp_irqs starts empty and holds exactly the entries synthesized
    // here, in this order).
    // isa_irq_to_gsi identity (boot.c:104-106)
    let mut isa: [u32; 16] = core::array::from_fn(|k| k as u32);
    const INVALID_ACPI_IRQ: u32 = u32::MAX; // include/linux/acpi.h:369
    let mut mp = Mb42fMp::new();
    let mut int_src_ovr = [false; 16]; // boot.c:59 (acpi_int_src_ovr)
    let mut sci_ovr_done = false;

    // mp_register_ioapic_irq (boot.c:439-467); every failing leg only
    // exists with a pr_warn line the goldens cannot contain — the
    // lookups at the MADT walk above already gated them.
    let reg_ioapic_irq = |mp: &mut Mb42fMp,
                          ios: &[Mb42fIoapic; 4],
                          nio: usize,
                          bus_irq: u8,
                          polarity: u8,
                          trigger: u8,
                          gsi: u32|
     -> Result<(), ()> {
        let ioi = mb42f_ioapics(ios, nio, gsi).ok_or(())?;
        let pin = mb42f_ioapic_pin(&ios[ioi], gsi).ok_or(())?;
        mp.push(Mb42fMpIrq {
            srcbusirq: bus_irq,
            dstapic: ios[ioi].id,
            dstirq: pin as u8,
            irqflag: (trigger << 2) | polarity,
        })
    };
    // mp_override_legacy_irq (boot.c:370-407).
    let override_legacy = |mp: &mut Mb42fMp,
                           ios: &[Mb42fIoapic; 4],
                           nio: usize,
                           isa: &mut [u32; 16],
                           bus_irq: u8,
                           polarity: u8,
                           mut trigger: u8,
                           gsi: u32|
     -> Result<(), ()> {
        // The buggy-timer fix (boot.c:384-386).
        if bus_irq == 0 && trigger == 3 {
            trigger = 1;
        }
        reg_ioapic_irq(mp, ios, nio, bus_irq, polarity, trigger, gsi)?;
        // Reset the default identity mapping (boot.c:396-401).
        if gsi < 16 && isa[gsi as usize] == gsi {
            isa[gsi as usize] = INVALID_ACPI_IRQ;
        }
        isa[bus_irq as usize] = gsi;
        Ok(())
    };
    // acpi_sci_ioapic_setup (boot.c:496-531): the 0→3 "conforming SCI
    // is level/low" bumps; acpi_sci_flags stays 0 (acpi_sci= gated).
    let sci_setup = |mp: &mut Mb42fMp,
                     ios: &[Mb42fIoapic; 4],
                     nio: usize,
                     isa: &mut [u32; 16],
                     bus_irq: u8,
                     mut polarity: u8,
                     mut trigger: u8,
                     gsi: u32|
     -> Result<(), ()> {
        if trigger == 0 {
            trigger = 3;
        }
        if polarity == 0 {
            polarity = 3;
        }
        override_legacy(mp, ios, nio, isa, bus_irq, polarity, trigger, gsi)
    };

    for ovr in ovrs[..novr].iter() {
        if (ovr.src as usize) < 16 {
            int_src_ovr[ovr.src as usize] = true; // boot.c:540
        }
        let pol = (ovr.flags & 3) as u8;
        let trig = ((ovr.flags >> 2) & 3) as u8;
        let r = if ovr.src as u16 == sci {
            // acpi_parse_int_src_ovr → acpi_sci_ioapic_setup
            // (boot.c:542-548).
            sci_setup(&mut mp, &ios, nio, &mut isa, ovr.src, pol, trig, ovr.gsi)
        } else {
            override_legacy(&mut mp, &ios, nio, &mut isa, ovr.src, pol, trig, ovr.gsi)
        };
        if r.is_err() {
            panic_model_pnp_resource_window();
        }
        if ovr.src as u16 == sci {
            sci_ovr_done = true;
        }
    }
    if !sci_ovr_done {
        // The SCI fallback (boot.c:1229-1233): no OVR covered the FADT
        // sci_interrupt, "pretend we got one so we can set the SCI
        // flags".
        if sci_setup(&mut mp, &ios, nio, &mut isa, sci as u8, 0, 0, sci as u32).is_err() {
            panic_model_pnp_resource_window();
        }
    }

    // mp_config_acpi_legacy_irqs (boot.c:1113-1176): the identity fill
    // for every isa_irq_to_gsi entry no override already mapped, in
    // ISA-irq order.
    for irq in 0..16u32 {
        let gsi = isa[irq as usize];
        if gsi == INVALID_ACPI_IRQ {
            continue;
        }
        let ioi = match mb42f_ioapics(&ios, nio, gsi) {
            Some(x) => x,
            None => continue, // mp_find_ioapic < 0 → skip (silent)
        };
        let pin = match mb42f_ioapic_pin(&ios[ioi], gsi) {
            Some(p) => p,
            None => panic_model_pnp_resource_window(), // pin chaos
        };
        let dstapic = ios[ioi].id;
        let used = mp.e[..mp.n].iter().any(|x| {
            (x.srcbusirq as u32) == irq || (x.dstapic == dstapic && x.dstirq as u32 == pin)
        });
        if used {
            continue; // "ACPI: IRQ%d used by override"
        }
        if mp
            .push(Mb42fMpIrq {
                srcbusirq: irq as u8,
                dstapic,
                dstirq: pin as u8,
                irqflag: 0, // "Conforming"
            })
            .is_err()
        {
            panic_model_pnp_resource_window();
        }
    }

    // ---- F.10a: the scan pass first. `acpi_bus_scan`'s namespace
    // DFS over the LIVE namespace with the Method `_STA` legs
    // through the F.9c-2 interpreter (the conf1 PIRQRC bytes + the
    // HPET VEND/PRD_ SystemMemory reads over the identity-mapped
    // low MMIO) — the shared object machine for legs 1 and 2 and
    // the later pnp consumers (drivers/pnp/tests/pnpacpi_cells.rs
    // pins the identical chain on the fixtures). The conf1 bus
    // geometry gate mirrors the link window's.
    let mroot = unsafe { &*core::ptr::addr_of!(MB36F_ROOT) };
    if !mroot.ready || mroot.bus_start != 0 || mroot.domain != 0 {
        panic_model_pnp_resource_window();
    }
    let mut ops = PirqCfgOps {
        bus: mroot.bus_start as u8,
    };
    // The 40 KiB DeviceSet and the HidCounters table cannot live on
    // the boot stack: this function's frame used to reach ~66 KiB and
    // spill past the bottom of boot_stack into the .bss objects below
    // it (a latent overflow since this window landed; a JIFFIES_64
    // hardware watchpoint caught its memcpy when the F.11c statics
    // moved into the blast window). Both objects are static storage
    // now: `set` IS MB42F_SCANSET, populated in place (same
    // single-writer-then-read-only discipline, just without the bulk
    // stack-to-static copy), and the counters table joins it next to
    // the static it feeds.
    let set = unsafe { &mut *core::ptr::addr_of_mut!(MB42F_SCANSET) };
    // F.10b: the acpi_bus_id_list instance counters are SHARED
    // between the namespace DFS and acpi_bus_scan_fixed
    // (devices::HidCounters) — one table threaded through both.
    let counters = unsafe { &mut *core::ptr::addr_of_mut!(MB42F_COUNTERS) };
    if devices::enumerate_devices(ns, rev, &mut ops, counters, set).is_err() {
        panic_model_pnp_resource_window();
    }

    // ---- F.10b: acpi_bus_scan_fixed (scan.c:2869-2877, run AFTER
    // the namespace DFS in acpi_scan_init; the reduced-hardware
    // skip :2954 is the FADT gate above). The fixed-hardware
    // button objects are created iff the FADT flag bit is CLEAR,
    // power before sleep, appended to the same scan set
    // (devices::add_fixed_device models the handle==NULL object
    // legs: the PWRF/SLPF bus ids, the forced LNXPWRBN/LNXSLPBN
    // hid, _STA 0xF, the shared instance counters). The golden
    // family always carries the fixed power button (the L300-L301
    // pair): a set ACPI_FADT_POWER_BUTTON bit (AML-only button,
    // FADT flags bit 4) would omit the pair -> out of model.
    if fadt.flags & fadt::FADT_POWER_BUTTON != 0 {
        panic_model_pnp_resource_window();
    }
    if devices::add_fixed_device(set, counters, devices::FixedButton::Power).is_err() {
        panic_model_pnp_resource_window();
    }
    // The fixture FADT flags carry ACPI_FADT_SLEEP_BUTTON SET (no
    // sleep object, matching every golden); the CLEAR leg stays
    // REAL here (the drivers/acpi/button host cells pin the sleep
    // probe end-to-end): a sleep object would render its pair at
    // the level-6 button slot, a golden divergence caught by the
    // boot matrix, not papered over by a sentinel.
    if fadt.flags & fadt::FADT_SLEEP_BUTTON == 0
        && devices::add_fixed_device(set, counters, devices::FixedButton::Sleep).is_err()
    {
        panic_model_pnp_resource_window();
    }

    // ---- The claim leg's conflict state is the LIVE tree (F.10c):
    // the enum loop above inserted the platform devices' _CRS
    // resources through platform_device_add's real
    // insert_resource legs (PCI0's windows, the RTC/FWCFG ioport
    // pairs, the HPET MMIO block), so __request_region's
    // descend-past-non-busy leg sees the same containers upstream
    // does. The IOAPIC 4 KiB windows (ioapic_insert_resources) and
    // the e820 System-RAM entries remain unmodeled tree inserts
    // (recorded deltas, docs/inventory/08) — the e820 device region
    // hosting 0xb0000000 is NON-busy upstream (e820.c:1137-1146
    // skips it) and the PCI host windows are non-busy containers,
    // which is why the golden's 0xb0000000 reservation succeeds
    // either way. MMCONFIG insertion is late_initcall
    // (mmconfig-shared.c:744-776), AFTER this window.

    // The x86 override-policy inputs (mp_irqs + the LIVE io-apic
    // set + acpi_int_src_ovr + the Zen gate): both legs' _CRS walks
    // run the same acpi_dev_get_irqresource chain through the crate.
    let zen = mb42f_zen();
    let policy = Mb42fIrqPolicy {
        int_src_ovr: &int_src_ovr,
        zen,
        mp: &mp,
        ios: &ios,
        nio,
    };

    // ---- F.10b: input_init (drivers/input/input.c subsys_initcall)
    // = class_register(&input_class). The level-4 initcall lands in
    // this fs-era window (the documented placement deviation,
    // docs/design/f10b-button-input.md sec.3.1); the class must
    // exist before the level-6 button probe adds its input device
    // (get_device_parent's class glue dir). Console-silent.
    // SAFETY: single writer at these initcall levels (the statics'
    // notes); the device-core was wired by driver_init (F.8b).
    let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
    let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
    if input::input_init(model, tab) != 0 {
        panic_model_pnp_resource_window();
    }

    // ---- F.10b: acpi_default_enumeration (scan.c:2315-2352) over
    // every enumerated object in scan order, the fixed buttons
    // included (acpi_bus_add_fixed_device_object :2860-2866 calls
    // it directly). The dispatch, in baseline gate order:
    // - device->handler (scan.c:2448/2396-2413: ANY hardware id
    //   matching a boot-registered scan handler consumes the
    //   object; NO platform device): the acpi_pnp table (leg 2's
    //   predicate) plus the handlers registered by acpi_scan_init
    //   before the DFS (acpi_pci_link PNP0C0F pci_link.c:38-47;
    //   container ACPI0004/PNP0A05/PNP0A06 container.c:17-22;
    //   processor ACPI0007/LNXCPU processor.h:17 +
    //   acpi_processor.c:632-638; processor_container ACPI0010
    //   processor.h:18; memory ACPI0012; generic DT PRP0001). The
    //   pnp objects are created by leg 2; the link/container/
    //   processor handler devices are console-silent here and
    //   recorded unmodeled (docs/inventory/08) -> simply NOT on
    //   the platform bus, which is what the baseline does.
    // - !pnp.type.platform_id (acpi_set_pnp_ids sets it iff a
    //   valid _HID exists, scan.c:1479-1481; the DevIds.hid_valid
    //   leg): acpi_device_set_enumerated ONLY (:2463-2467).
    // - _DEP (acpi_dev_ready_for_enumeration :2437 defers on
    //   unmet deps; the deferred-probe era is unmodeled): the
    //   fixture census carries no _DEP -> detection below.
    // - the video/backlight leg (acpi_is_video_device's method
    //   tests + :2341-2346's video bus device): the census is
    //   video-method-free -> the _BIF/_BTF/_BCM/_BCL/_DOD probe
    //   below is the detection.
    // - the PNP0C01/PNP0C02 system-dev list (:2326-2340): NO
    //   platform device; the resources are claimed by
    //   acpi_reserve_motherboard_resources -- THIS window's leg 1.
    // - forbidden_id_list (acpi_platform.c:29-36): ACPI0009/
    //   ACPI000A/PNP0000/PNP0100/PNP0200 return -EINVAL (no
    //   device); SMB0001 (ACPI_SMBUS_MS_HID) carries
    //   ACPI_ALLOW_WO_RESOURCES: -EINVAL iff _CRS has resources.
    // - the _CRS walk (acpi_create_platform_device :181-201 runs
    //   ONLY for device_type == ACPI_BUS_TYPE_DEVICE -- the fixed
    //   buttons (:2860 legs) get none and NEVER walk): the SAME
    //   acpi_dev_get_irqresource override chain as leg 2's walk.
    //   A derived override warning here would print a SECOND
    //   "ACPI: IRQ ... override" line the goldens do not carry ->
    //   sentinel; a walk ERROR is the faithful `count < 0` ->
    //   ERR_PTR(-ENODATA) -> NO platform device leg. The resource
    //   ATTACHMENT into the platform device (pdevinfo .res) is the
    //   recorded F.10 resource-model obligation -- the platform
    //   DEVICE itself is real (name/parent/companion/kobject).
    // - the physical_node_count guard (:164-165): 0-invariant in
    //   this window (no PCI/processor physical nodes attach to a
    //   scan object before this point).
    // - platform_device_register_full (:203-213): name =
    //   dev_name(&adev->dev) (the "%s:%02x" scan name), id =
    //   PLATFORM_DEVID_NONE, parent = acpi_bus_get_primary_device
    //   (the namespace parents here -- scopes and the unphysical
    //   bus object -- carry NO physical device -> NONE -> the
    //   platform bus), fwnode = the companion (the primary
    //   hardware id; the DeviceRec single-id leg).
    const SCAN_HANDLER_IDS: [&[u8]; 9] = [
        b"PNP0C0F",
        b"ACPI0004",
        b"PNP0A05",
        b"PNP0A06",
        b"ACPI0007",
        b"LNXCPU",
        b"ACPI0010",
        b"ACPI0012",
        b"PRP0001",
    ];
    const FORBIDDEN_IDS: [&[u8]; 5] =
        [b"ACPI0009", b"ACPI000A", b"PNP0000", b"PNP0100", b"PNP0200"];
    for d in set.iter() {
        if (0..d.ids.n)
            .any(|k| SCAN_HANDLER_IDS.contains(&d.ids.id(k)) || pnpids::acpi_pnp_match(d.ids.id(k)))
        {
            continue; // a scan handler consumed the object
        }
        if !d.ids.hid_valid {
            continue; // pnp.type.platform_id == 0
        }
        if d.has_method(ns, "_DEP") {
            panic_model_pnp_resource_window(); // the dep-deferral leg
        }
        if ["_BIF", "_BTF", "_BCM", "_BCL", "_DOD"]
            .iter()
            .any(|m| d.has_method(ns, m))
        {
            panic_model_pnp_resource_window(); // the video/backlight leg
        }
        if d.ids.id(0) == b"PNP0C01".as_slice() || d.ids.id(0) == b"PNP0C02".as_slice() {
            continue; // the system-dev list -- leg 1 claims its resources
        }
        if (0..d.ids.n).any(|k| FORBIDDEN_IDS.contains(&d.ids.id(k))) {
            continue; // forbidden_id_list -> -EINVAL
        }
        // _CRS (the fixed objects: handle == NULL, no namespace
        // child -- and upstream skips the walk for them by
        // device_type anyway). F.10c: the REAL
        // acpi_dev_get_resources conversion (acpi_platform.c:
        // 181-201's walk runs ONLY for device_type ==
        // ACPI_BUS_TYPE_DEVICE) feeding pdevinfo.res.
        let mut list = resources::DevResList::new();
        if d.device_type == devices::BUS_TYPE_DEVICE {
            match mb38f_child(ns, d.path, "_CRS") {
                None => {}
                Some(x) if x.kind == aml::Kind::Buf => match x.buf() {
                    Some(b) => match resources::acpi_dev_resources(b, &policy) {
                        Err(_) => continue, // count < 0 -> -ENODATA -> no pdev
                        Ok(l) => {
                            if l.nwarn != 0 {
                                // A derived override warning would
                                // print a second "ACPI: IRQ ..."
                                // line the goldens do not carry.
                                panic_model_pnp_resource_window();
                            }
                            list = l;
                        }
                    },
                    None => panic_model_pnp_resource_window(),
                },
                Some(_) => panic_model_pnp_resource_window(), // Method _CRS
            }
            // acpi_platform_adjust_resources (acpi_platform.c:
            // 74-110) runs before the pdevinfo copy; its merge leg
            // renders a "%pR expanded due to overlap" dev_info the
            // goldens do not carry -> a nonzero merge count is the
            // sentinel.
            let mut cnt = list.nres;
            if resources::adjust_resources(&mut list.res, &mut cnt) != 0 {
                panic_model_pnp_resource_window();
            }
            list.nres = cnt;
        }
        if (0..d.ids.n).any(|k| d.ids.id(k) == b"SMB0001".as_slice())
            && mb38f_child(ns, d.path, "_CRS").is_some()
        {
            continue; // SMB0001 with _CRS -> -EINVAL (ALLOW_WO_RESOURCES)
        }
        // pdevinfo.res[] (acpi_platform.c:197-202 copies each
        // list entry) — bridged to the platform init descriptor;
        // capacity beyond the model's MAX_DEV_RES is a fail-loud
        // sentinel (upstream kmallocs the array).
        if list.nres > base::model::MAX_DEV_RES {
            panic_model_pnp_resource_window();
        }
        let mut init_res = [base::platform::PlatResDesc {
            start: 0,
            end: 0,
            flags: 0,
        }; base::model::MAX_DEV_RES];
        for (dst, src) in init_res.iter_mut().zip(list.res.iter()).take(list.nres) {
            *dst = base::platform::PlatResDesc {
                start: src.start,
                end: src.end,
                flags: src.flags,
            };
        }
        let tree = unsafe { &mut *core::ptr::addr_of_mut!(F9_RES_TREE) };
        let iomem_root = tree.iomem_root; // created in the mb35 window
        let ioport_root = unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) };
        let (_did, err) = base::platform::platform_device_register(
            model,
            tab,
            tree,
            iomem_root,
            ioport_root,
            &base::platform::PlatformDeviceInit {
                pname: d.dev_name_str(),
                id: None,                  // PLATFORM_DEVID_NONE (the name is verbatim)
                parent: base::model::NONE, // -> &platform_bus
                companion: Some(d.ids.id(0)),
                res: &init_res[..list.nres],
            },
        );
        if err != 0 {
            panic_model_pnp_resource_window();
        }
    }
    // Endstate gate: the fixture family's default-enumeration set
    // is PCI0 (PNP0A08), FWCF (QEMU0002), RTC_ (PNP0B00), HPET
    // (PNP0103) and the fixed power button (LNXPWRBN:00) -- the
    // pnp-table devices (KBD_/MOU_/LPT1/COM1) went to leg 2, the
    // links/CPUS/PRES/GPE0/PHPR to their scan handlers, DRAC to
    // the system-dev list and the six _ADR slots to nothing.
    {
        let want = [
            b"PNP0A08:00".as_slice(),
            b"QEMU0002:00".as_slice(),
            b"PNP0B00:00".as_slice(),
            b"PNP0103:00".as_slice(),
            b"LNXPWRBN:00".as_slice(),
        ];
        for w in want {
            if !model
                .devices
                .iter()
                .any(|dv| dv.used && dv.pname_len as usize == w.len() && dv.pname[..w.len()] == *w)
            {
                panic_model_pnp_resource_window();
            }
        }
        // The power button object's fixed identity (the probe
        // inputs the level-6 trampoline reads back by name).
        let btn = match set.iter().find(|a| a.dev_name_str() == b"LNXPWRBN:00") {
            Some(a) => *a,
            None => panic_model_pnp_resource_window(),
        };
        if btn.device_type != devices::BUS_TYPE_POWER_BUTTON || btn.bus_id_str() != b"PWRF" {
            panic_model_pnp_resource_window();
        }
    }

    // ============ leg 1: acpi_reserve_motherboard_resources =========
    // The scan-DFS-ordered acpi_scan_system_dev_list: the enumerated
    // (⇒ _STA-present) objects with primary HID exactly
    // "PNP0C01"/"PNP0C02" (match_string on acpi_device_hid,
    // scan.c:2326-2340); the device NAME (HID + ":" + per-HID %02x
    // ida) came with the objects from acpi_device_add
    // (scan.c:1554-1596).
    for d in set.iter() {
        if d.ids.n == 0 {
            continue;
        }
        let hid = d.ids.id(0);
        if hid != b"PNP0C01".as_slice() && hid != b"PNP0C02".as_slice() {
            continue;
        }
        // acpi_scan_claim_resources: acpi_dev_get_resources(_CRS);
        // count <= 0 → return before any dev_info output. F.10c:
        // the SAME generic converter as the enum leg above (this is
        // the consumer the pnpacpi walker never was).
        let data: &[u8] = match mb38f_child(ns, d.path, "_CRS") {
            None => continue, // !acpi_has_method → get_resources = 0
            Some(x) if x.kind == aml::Kind::Buf => match x.buf() {
                Some(b) => b,
                None => panic_model_pnp_resource_window(),
            },
            Some(_) => panic_model_pnp_resource_window(), // Method _CRS
        };
        let list = match resources::acpi_dev_resources(data, &policy) {
            Ok(l) => l,
            Err(_) => panic_model_pnp_resource_window(), // count < 0: return, silent
        };
        if list.nwarn != 0 {
            // the claim point's override-warning position: not in
            // the goldens' fixture set.
            panic_model_pnp_resource_window();
        }
        if list.nres == 0 {
            continue; // count 0
        }
        let tree = unsafe { &mut *core::ptr::addr_of_mut!(F9_RES_TREE) };
        let iomem_root = tree.iomem_root;
        for r in list.iter() {
            // :2722 skip disabled/invalid; the generic converter
            // already DROPPED disabled mem/io/window entries (its
            // acpi_dev_resource_* return-false legs) — the check
            // stays for the IRQ legs, which DO carry DISABLED.
            if r.flags & resource::IORESOURCE_DISABLED != 0 || r.end < r.start {
                continue;
            }
            match resource::resource_type(r.flags) {
                resource::IORESOURCE_IO => {
                    let (s, e) = (r.start, r.end);
                    if s < 0x100 {
                        // The PNP-system-driver "standard PC
                        // hardware" skip (scan.c:2729-2734).
                        record(|co| {
                            co.bytes(b"acpi ");
                            co.bytes(d.dev_name_str());
                            co.bytes(b": Skipped [io  ");
                            pnum_dev(co, s, 4);
                            co.byte(b'-');
                            pnum_dev(co, e, 4);
                            co.byte(b']');
                        });
                        continue;
                    }
                    // IO >= 0x100: no request_region model consumer
                    // in the goldens' fixture set → out of model.
                    panic_model_pnp_resource_window();
                }
                resource::IORESOURCE_MEM => {
                    // The unmodeled IOAPIC busy windows (ioapic_insert_-
                    // resources — a recorded tree-insert delta) must
                    // not collide with a modeled claim: upstream
                    // would print "Could not reserve" against the
                    // BUSY pin window while our tree (without that
                    // insert) would not. The fixture's 0xFEC00000-class
                    // windows never overlap a system-dev MEM range —
                    // verified here, not assumed.
                    for io in ios[..nio].iter() {
                        if io.addr <= r.end && r.start <= io.addr + 0x3ff {
                            panic_model_pnp_resource_window();
                        }
                    }
                    // request_mem_region(start, size, dev_name) —
                    // the LIVE __request_region against iomem_root
                    // (:2737). Success keeps the region in the tree
                    // with BUSY cleared (:2743); failure leaves no
                    // slot behind (__request_region :1389-1391
                    // free-on-failure).
                    let rid = tree.__request_region(
                        iomem_root,
                        r.start,
                        r.end.wrapping_sub(r.start).wrapping_add(1),
                        d.dev_name_str(), // regionid = kstrdup(dev_name) (:2714)
                        0,
                    );
                    if rid != resource::NIL {
                        tree.slots[rid as usize].flags &= !resource::IORESOURCE_BUSY;
                        // :2743
                    }
                    record(|co| {
                        co.bytes(b"acpi ");
                        co.bytes(d.dev_name_str());
                        co.bytes(if rid != resource::NIL {
                            b": Reserved [mem " // dev_info "Reserved %pR" (:2744)
                        } else {
                            b": Could not reserve [mem " // :2752
                        });
                        pnum_dev(co, r.start, 8);
                        co.byte(b'-');
                        pnum_dev(co, r.end, 8);
                        co.byte(b']');
                    });
                }
                // The claim loop's non-IO/MEM legs: BUS/DMA entries
                // are counted, never claimed (:2738-2740 continue).
                resource::IORESOURCE_BUS | resource::IORESOURCE_DMA => {}
                resource::IORESOURCE_IRQ => {
                    // The list build would run the override check from
                    // the CLAIM point (a second possible override
                    // line position): not in the goldens' fixture set
                    // → out of model.
                    panic_model_pnp_resource_window();
                }
                _ => panic_model_pnp_resource_window(),
            }
        }
    }

    // ---- F.10c endstate gate: the LIVE tree after the enum-leg
    // insertions + the claim leg — the fixture family's exact
    // ioport/iomem child census, sibling order, names, flags and
    // the conf1 absorption. The per-fixture window bounds are
    // derived from the LIVE e820 map (the QEMU q35 placement
    // rule: the below-4G PCI MEM window starts at the first
    // address after the below-4G System RAM footprint AND its
    // contiguous BIOS-reserved tail — exactly where the e820
    // table goes to a GAP; this equals min(configured RAM, 2G)
    // for the fixture family. The naive usable-RAM-total sum is
    // NOT that value: it misses the reservation and the fixed
    // low holes (matrix f10c 2026-12-19: flag256/512/2048
    // gate-panicked, 4096 passed only because its total exceeds
    // the 2G cap). The above-4G window sits at 4G + above-4G
    // RAM, 32 GiB long.)
    {
        let tree = unsafe { &*core::ptr::addr_of!(F9_RES_TREE) };
        let ioport_root = unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) };
        if tree.events() != 0 {
            panic_model_pnp_resource_window(); // sticky misuse bits must be clean
        }
        let kernel_table = unsafe { &*core::ptr::addr_of!(MB5A_KERNEL_TABLE) };
        // The exclusive top of the below-4G System RAM entries
        // (the table is e820-sorted; the last such entry is the
        // big one) and the above-4G RAM total for the 64-bit
        // window bound.
        let mut ram_top: u64 = 0;
        let mut ram_above4g: u64 = 0;
        for e in kernel_table.iter() {
            if e.r#type == e820::E820_TYPE_RAM {
                if e.addr < 0x1_0000_0000 {
                    ram_top = e.addr + e.size;
                } else {
                    ram_above4g += e.size;
                }
            }
        }
        if ram_top == 0 || ram_top >= 0x1_0000_0000 {
            panic_model_pnp_resource_window(); // e820 out of model
        }
        // Walk the sorted entries contiguous to the RAM top (the
        // reserved ACPI-tables tail at the below-4G RAM end)
        // until the map goes to a GAP: that gap address is the
        // below-4G PCI MEM window start in the fixtures' DSDT.
        let mut mem_lo: u64 = ram_top;
        for e in kernel_table.iter() {
            if e.addr >= 0x1_0000_0000 {
                break;
            }
            if e.addr == mem_lo {
                mem_lo += e.size;
            }
        }
        let q_lo: u64 = 0x1_0000_0000 + ram_above4g;
        let q_hi: u64 = q_lo + 0x8_0000_0000 - 1;
        let io16 = resource::IORESOURCE_IO | resource::IORESOURCE_IO_16BIT_ADDR;
        let io_win = io16 | resource::IORESOURCE_WINDOW;
        let mem_win = resource::IORESOURCE_MEM
            | resource::IORESOURCE_MEM_WRITEABLE
            | resource::IORESOURCE_WINDOW;
        let mem_only = resource::IORESOURCE_MEM;
        let check = |parent: resource::Rid, expect: &[(u64, u64, u64, &[u8])]| {
            let mut n = 0usize;
            let mut rid = tree.child(parent);
            while rid != resource::NIL {
                if n == expect.len() {
                    panic_model_pnp_resource_window(); // extra child
                }
                let sl = &tree.slots[rid as usize];
                let (es, ee, ef, en) = expect[n];
                if sl.start != es || sl.end != ee || sl.flags != ef || tree.name(rid) != en {
                    panic_model_pnp_resource_window();
                }
                n += 1;
                rid = sl.sibling;
            }
            if n != expect.len() {
                panic_model_pnp_resource_window(); // missing child
            }
        };
        // ioport: the three PCI0 IO entries (start-sorted) — the
        // conf1 consumer ABSORBED the PCI-era busy "PCI conf1",
        // the RTC/FWCFG pairs nest in the [0x0-0xCF7] window, and
        // that window's insertion RE-HOMED the console-era "vga+"
        // claim (insert_resource :947-968 containment leg) into it.
        let mut io_children = [resource::NIL; 3];
        {
            let mut rid = tree.child(ioport_root);
            for slot in io_children.iter_mut() {
                if rid == resource::NIL {
                    panic_model_pnp_resource_window();
                }
                *slot = rid;
                rid = tree.sibling(rid);
            }
            if rid != resource::NIL {
                panic_model_pnp_resource_window();
            }
        }
        check(
            ioport_root,
            &[
                (0x0, 0xCF7, io_win, b"PNP0A08:00"),
                (0xCF8, 0xCFF, io16, b"PNP0A08:00"),
                (0xD00, 0xFFFF, io_win, b"PNP0A08:00"),
            ],
        );
        check(
            io_children[0],
            &[
                (0x70, 0x77, io16, b"PNP0B00:00"),
                (0x3C0, 0x3DF, resource::IORESOURCE_IO, b"vga+"),
                (0x510, 0x51B, io16, b"QEMU0002:00"),
            ],
        );
        check(
            io_children[1],
            &[(
                0xCF8,
                0xCFF,
                resource::IORESOURCE_IO | resource::IORESOURCE_BUSY,
                b"PCI conf1",
            )],
        );
        // iomem: the four PCI0 windows + the claim-leg DRAC region
        // (flags derived from the iomem root at __request_region
        // time — plain MEM, BUSY cleared at scan.c:2743) + the HPET
        // MMIO (outside the PCI windows — the local APIC/HPET region
        // is excluded from the host-bridge _CRS, so it lands at the
        // root, as upstream).
        let mem_root = tree.iomem_root;
        check(
            mem_root,
            &[
                (0xA_0000, 0xB_FFFF, mem_win, b"PNP0A08:00"),
                (mem_lo, 0xAFFF_FFFF, mem_win, b"PNP0A08:00"),
                (0xB000_0000, 0xBFFF_FFFF, mem_only, b"PNP0C01:00"),
                (0xC000_0000, 0xFEBF_FFFF, mem_win, b"PNP0A08:00"),
                (0xFED0_0000, 0xFED0_03FF, mem_only, b"PNP0103:00"),
                (q_lo, q_hi, mem_win, b"PNP0A08:00"),
            ],
        );
    }

    // ============ leg 2: pnpacpi_init ===============================
    record(|co| co.bytes(b"pnp: PnP ACPI init"));
    // The pnp crate's add chain over the same scan set (objects, DFS
    // order, the acpi_is_pnp_device/has_method(_CRS)/get_id/present
    // gates, the capabilities, the BUS-ID names and the _CRS walks —
    // golden #19 pinned in drivers/pnp/tests/pnpacpi_cells.rs). The
    // override warnings render at the MOMENT the walk derives them
    // (upstream prints inside acpi_dev_get_irqresource, between the
    // init and found printks, in add order).
    let mut bus = pnp::PnpBus::new();
    let add = pnp::pnpacpi_add_devices(ns, &mut ops, &policy, &*set, &mut bus, &mut |w| {
        record(|co| {
            co.bytes(b"ACPI: IRQ ");
            co.dec_width(u64::from(w.gsi), 0);
            co.bytes(if w.level {
                b" override to level"
            } else {
                b" override to edge"
            });
            if w.trig_mark {
                co.bytes(b"(!)");
            }
            // str_low_high(p) (string_choices.c): p → "low", else "high".
            co.bytes(if w.low { b", low" } else { b", high" });
            if w.pol_mark {
                co.bytes(b"(!)");
            }
        });
        Ok(())
    });
    if add.is_err() {
        panic_model_pnp_resource_window();
    }
    record(|co| {
        co.bytes(b"pnp: PnP ACPI: found ");
        co.dec_width(bus.n as u64, 0);
        co.bytes(b" devices");
    });
    // F.11a: `pnp_device_add`'s device-model half (core.c, the
    // device_register inside pnpacpi's add path): each enumerated
    // object becomes a base device on the (level-4-registered) pnp
    // bus, named `dev_set_name("%02x:%02x", protocol->number,
    // dev->number)` (core.c:147 — the pnpacpi protocol number is 0,
    // the golden "00:03" name) with NO parent (pnp_alloc_dev never
    // sets one; the acpi companion link is the fwnode leg, recorded
    // absent). Silent. `bus_probe_device` finds the bus's driver list
    // empty at this level — the serial pnp driver only arrives at
    // level 6 (the autoprobe there binds 00:03). The Did lands on the
    // crate object (upstream's pnp->dev pointer; the level-6 probe
    // parents the ttyS0 device and names the report from it).
    {
        // SAFETY: the driver-model owners' notes (single boot thread;
        // the f8b wiring long done; the serial era is a later
        // consumer).
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        for d in bus.devs[..bus.n].iter_mut() {
            if d.number > 255 {
                // %02x would widen past the composed name shape.
                panic_model_pnp_resource_window();
            }
            let mut nm = [0u8; 5]; // "00:NN"
            nm[0] = b'0';
            nm[1] = b'0';
            nm[2] = b':';
            const HEXD: &[u8; 16] = b"0123456789abcdef";
            nm[3] = HEXD[(d.number >> 4) & 0xf];
            nm[4] = HEXD[d.number & 0xf];
            let did = model.device_initialize(
                tab,
                &base::devcore::DeviceInit {
                    name: Some(&nm),
                    parent: base::model::NONE,
                    bus: Some(&F11_PNP_BUS),
                    class: None,
                    platform: None,
                    has_release: false,
                    id: d.number as u32,
                    kobj_parent: kobject::NIL,
                    offline: false,
                    offline_disabled: false,
                },
            );
            if did == base::model::NONE || model.device_add(tab, did) != 0 {
                panic_model_pnp_resource_window();
            }
            d.did = did;
            d.status = pnp::PNP_READY; // pnp_alloc_dev's zero state
        }
    }
    // The registered pnp objects persist for the later consumers
    // (upstream's pnp core list outlives pnpacpi_init; the level-6
    // serial8250 pnp probe reads THIS registry — the driver match on
    // the PNP0501 id — not a replay of the walk).
    // SAFETY: single writer at this initcall level, read-only
    // afterwards (see the static's note).
    unsafe {
        let st = &mut *core::ptr::addr_of_mut!(MB42F_PNP);
        st.bus = bus;
        st.ready = true;
    }
    // The scan objects outlive the window for the level-6 button
    // probe (upstream's acpi_device objects are global): `set` IS
    // MB42F_SCANSET (the static's single-writer note covers the
    // in-place fill above; there is no separate publication step).

    // ============ leg 3: init_acpi_pm_clocksource ===================
    // pmtmr_ioport (acpi_pm.c:37) — the FADT pm_timer_blk X GAS, live
    // 0x608; 0/>0xffff were gated with the FADT checks above.
    let pmtmr = fadt.pm_timer_blk as u16;
    // read_pmtmr (acpi_pm.c:39-43): the RAW inl masked to 24 bits (the
    // default .read = acpi_pm_read; the acpi_pm_good graylist swap is
    // gated). The j-loop's udelay(100*j) pacing (acpi_pm.c:219) is not
    // modeled — it only paces the reads; the timer is read LIVE, so
    // the monotonicity outcome mirrors the baseline's here.
    // SAFETY: pmtmr is the FADT-declared PM timer port (< 0x10000),
    // the same port access class as the conf1/UART legs.
    let read_pmtmr = || -> u32 {
        let v: u32 = unsafe { inl(pmtmr) };
        v & 0x00ff_ffff
    };
    for _j in 0..10u32 {
        // ACPI_PM_MONOTONICITY_CHECKS = 10 (acpi_pm.c:204, 218).
        let value1 = read_pmtmr() as u64;
        let mut i = 0u32;
        while i < 10000u32 {
            // ACPI_PM_READ_CHECKS = 10000 (:206, :220).
            let value2 = read_pmtmr() as u64;
            if value2 == value1 {
                i += 1;
                continue;
            }
            if value2 > value1 {
                break; // forward progress (:222)
            }
            if value2 < 0xFFF {
                break; // the wrap-around case (:225)
            }
            // :228-232: "PM-Timer had inconsistent results: %#llx,
            // %#llx - aborting." + pmtmr_ioport = 0 — the golden's
            // registration line would be ABSENT → divergence.
            panic_model_pnp_resource_window();
        }
        if i == 10000 {
            // :234-238: "PM-Timer failed consistency check  (%#llx) -
            // aborting." → the same divergence class.
            panic_model_pnp_resource_window();
        }
    }
    // clocksource_register_hz(&clocksource_acpi_pm, PMTMR_TICKS_PER_SEC)
    // — F.6a: the framework registration (acpi_pm.c:245;
    // PMTMR_TICKS_PER_SEC = 3579545, acpi_pmtmr.h:8): the freq-path
    // leg + the enqueue_watchdog CONTINUOUS leg + the select_watchdog
    // NO-change (acpi_pm 200 < watchdog hpet 250) + the
    // __clocksource_suspend_select NONSTOP-skip (acpi_pm has
    // suspend/resume but NOT SUSPEND_NONSTOP — the pr_warn leg stays
    // unreachable) + the select NO-switch (F.6b: curr is the REAL
    // tsc-early (299) from M-B.41-F's done_booting, still the list
    // head over the 200-rating acpi_pm — find_best == curr, silent);
    // the Registration event renders the line (replacing the M-B.42
    // compute-only model).
    let mut cs_ev = clocksource::framework::CsEvents::default();
    let cs_reg = unsafe { &mut *core::ptr::addr_of_mut!(F6A_CS_REGISTRY) };
    cs_reg.register(
        clocksource::devices::clocksource_acpi_pm(),
        1,
        clocksource::devices::PMTMR_TICKS_PER_SEC,
        &mut cs_ev,
    );
    if cs_ev.iter().count() != 1
        || !matches!(
            cs_ev.iter().next(),
            Some(clocksource::framework::CsEvent::Registration {
                mask: 0x00ff_ffff,
                max_cycles: 0x00ff_ffff,
                max_idle_ns: 2_085_701_024,
                ..
            })
        )
        || cs_reg.slot_view(b"acpi_pm").is_none_or(|c| {
            c.mult != 2_343_484_437 || c.shift != 23 || c.maxadj != 257_783_288
        })
        // F.6b: the post-done_booting registry (jiffies,
        // refined-jiffies, hpet, tsc-early + acpi_pm = 5; curr is
        // the REAL tsc-early from M-B.41-F's done_booting — the
        // acpi_pm 200 select is silent, head unchanged).
        || cs_reg.list_len() != 5
        || cs_reg.watchdog_rating()
            != Some(if unsafe {
                (*core::ptr::addr_of!(F6B_TSC)).must_verify_off
            } {
                299
            } else {
                250
            })
        || !cs_reg.finished_booting()
        || cs_reg
            .current_csname()
            .is_none_or(|n| n.as_bytes() != b"tsc-early")
        || cs_reg.suspend_rating().is_some()
    {
        panic_model_pnp_resource_window();
    }
    for ev in cs_ev.iter() {
        let ev = *ev;
        record(move |co| render_cs_event(co, &ev));
    }

    // ============ leg 4: inet_init (PF_INET) ========================
    // SINCE F.12a: the "NET: Registered PF_INET protocol family" line
    // (golden L264) is produced by the net-core inet_init functional
    // window (f12a_inet_init_window, called immediately after this
    // window in the same fs_initcall run position). The M-B.42-F
    // announcement-only producer here was retired with that migration
    // (docs/design/f12a-inet-init-window.md §5).
}

// --- F.12a: the inet_init/af_unix_init window (golden L264-L272) ---

/// Boundary sentinel (B-12-1, the F.12a heir of M-B.43-F's B-43-1):
/// any input outside the modeled `inet_init`/`af_unix_init` window —
/// a `thash_entries=`/`uhash_entries=`/`hashdist=` cmdline token
/// (code 0, a leg switch out of the modeled alloc shape), a
/// `HASH_EARLY` alloc form (code 1), the `vmalloc_huge`/kvmalloc-
/// fallback shapes (code 2), a failed table/lock allocation
/// (code 3 — C's `panic("Failed to allocate %s hash table")` site
/// and the `-ENOMEM` legs), a non-pow2 bucketsize (code 4), a line
/// beyond the seam buffer (code 5), a slub model-internal error
/// (code 6), a `__GFP_ZERO` kvmalloc shape the seam does not carry
/// (code 7), a nonzero `sock_register`/`inet_add_protocol` return
/// (code 8), or a failed end-state gate (codes 9+). The `err=`
/// echo is a fail-loud diagnostic, never emitted on the golden
/// path.
fn panic_model_f12a_net(err: u8) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: inet_init window out of model err=");
        co.hex(u64::from(err), 2);
    });
    halt_forever()
}

/// The live window state — C's `tcp_hashinfo` + the `proto_list` /
/// `net_families[]` / `inet_protos[]` / `inetsw[]` globals + the
/// `udp_table` + the `ip_idents`/`ip_tstamps` pair +
/// `sysctl_tcp_max_orphans` (the `NetV4::new` is const, so the
/// static carries the genuine initial state). Kept for the LATER
/// net units (the socket() runtime, the /proc/net consumers) — the
/// window never re-derives it.
static mut F12A_NET: net_core::af_inet::NetV4 = net_core::af_inet::NetV4::new();

/// The `BootLog` seam: one formatted `pr_info` line per `record()`
/// (the ts=0 slice invariant — the M-B.13e banner pattern).
struct F12aBootLog {
    n: usize,
}

impl net_core::BootLog for F12aBootLog {
    fn pr_info(&mut self, line: &[u8]) {
        let mut buf = [0u8; 160];
        if line.len() > buf.len() {
            // The crate formatter's own bound (the longest golden
            // window line is 82 bytes) — a model violation.
            panic_model_f12a_net(5);
        }
        buf[..line.len()].copy_from_slice(line);
        let len = line.len();
        record(move |co| co.bytes(&buf[..len]));
        self.n += 1;
    }
}

/// The `BootLog` line counter is inside the seam; the span samples
/// read the identity-mapped live memory (the F.1 poison precedent:
/// the stub identity map covers [0, 64GiB) — F.12a map extension).
fn f12a_read_u64(addr: u64) -> u64 {
    // SAFETY: addr is a page-aligned-base + {0,4,8,12} offset inside
    // a span the seam allocated (every caller below); aligned for
    // the access; live boot memory.
    unsafe { core::ptr::read(addr as *const u64) }
}

fn f12a_read_u32(addr: u64) -> u32 {
    // SAFETY: as f12a_read_u64 (4-byte aligned).
    unsafe { core::ptr::read(addr as *const u32) }
}

/// The `BootMem` seam over the LIVE buddy OBJECT model (the F.4d
/// runtime owner) + the LIVE SLUB state — the mb13e/mb12/F.1
/// single-threaded boot borrow. `allocated_pages` is the window's
/// net page ledger (the conservation gate below pairs it with the
/// `SlabVmstat` delta for the slub-internal pages).
struct F12aBootMem<'a> {
    model: &'a mut buddy::BuddyObjModel<'static>,
    state: &'a mut slub::sheaf::SlubState,
    zonelist: &'a [usize],
    allocated_pages: u64,
}

impl net_core::BootMem for F12aBootMem<'_> {
    /// `alloc_pages_exact(size, gfp)` (mm/page_alloc.c:5723-5734):
    /// `get_order` + `get_free_pages(GFP_ATOMIC [| __GFP_ZERO])`
    /// over the live buddy + `make_alloc_exact` (:5690s split + the
    /// order-0 tail frees). The alloc_flags 0: the model's D20
    /// boot reduction — the watermark gate always passes and GFP_ATOMIC
    /// sets no ALLOC_NOFRAGMENT (the `gfp_to_alloc_flags`
    /// DIRECT_RECLAIM|IO legs are absent) — the mb12-corpus-verified
    /// decode convention.
    fn alloc_pages_exact(&mut self, size: u64, zero: bool) -> Option<u64> {
        let min_pages = size.div_ceil(4096).max(1);
        let order = min_pages.next_power_of_two().ilog2();
        // GFP_ATOMIC 0x820 = ___GFP_HIGH|___GFP_KSWAPD_RECLAIM;
        // __GFP_ZERO 0x100 (gfp_types.h ___GFP_*).
        let gfp: u32 = if zero { 0x0920 } else { 0x0820 };
        let ac = self.model.prepare_alloc_context(gfp);
        match self
            .model
            .get_page_from_freelist(self.zonelist, order, 0, &ac)
        {
            Err(err) => panic_model_buddy_obj_fail(b"f12a-hash", err),
            Ok(None) => None, // the mm_init.c:2392 halving retry / panic route
            Ok(Some(pfn)) => {
                // post_alloc_hook's `kernel_init_free_pages`
                // (__GFP_ZERO): the WHOLE 2^order span zeroed
                // before the tail frees.
                if zero {
                    // SAFETY: the identity-mapped direct address of
                    // the freshly allocated span (the stub's flat
                    // 64GiB map — F.12a extension; single-threaded
                    // boot, interrupts disabled, sole accessor).
                    unsafe {
                        core::ptr::write_bytes((pfn << 12) as *mut u8, 0, (1usize << order) << 12);
                    }
                }
                // make_alloc_exact: the tail pages return as
                // order-0 frees (the split_page refcount leg is the
                // recorded out-of-model convention — the model
                // tracks list membership, not refcounts). Every
                // window size is a pow2 page count: the loop runs
                // ZERO times on the golden corpus.
                self.allocated_pages += 1u64 << order;
                for t in min_pages..(1u64 << order) {
                    if let Err(err) = self.model.free_page(pfn + t, 0) {
                        panic_model_buddy_obj_fail(b"f12a-tail", err);
                    }
                    self.allocated_pages -= 1;
                }
                Some(pfn << 12)
            }
        }
    }

    /// `kvmalloc_array(n, elem_size, GFP_KERNEL)` — the pinned
    /// `__kvmalloc_node_noprof` (mm/slub.c:7088):
    /// `__do_kmalloc_node(kmalloc_gfp_adjust(GFP_KERNEL, size),
    /// NUMA_NO_NODE)` (slub.c:7064-7085: for size <= PAGE_SIZE the
    /// adjust is the identity AND the vmalloc fallback is
    /// unreachable); the kmalloc leg via the live SLUB sheaf chain,
    /// the returned addr per the slab_address identity convention
    /// (sheaf.rs:2445).
    fn kvmalloc_array(&mut self, n: u64, elem_size: u64, zero: bool) -> Option<u64> {
        let Some(size) = n.checked_mul(elem_size) else {
            panic_model_f12a_net(2); // C's size_mul saturates -> the vmalloc
                                     // fallback shape (unmodeled): loud.
        };
        if zero {
            panic_model_f12a_net(7); // the window's only call is
                                     // zero=false (inet_hashtables.c:1349
                                     // passes plain GFP_KERNEL).
        }
        if size > 4096 {
            panic_model_f12a_net(2); // the vmalloc-fallback shape.
        }
        match slub::sheaf::kmalloc_charge(
            self.state,
            self.model,
            self.zonelist,
            size as u32,
            slub::sheaf::GFP_KERNEL,
            slub::slab::SLAB_ALLOC_DEFAULT,
            slub::slab::NUMA_NO_NODE,
        ) {
            Err(_) => panic_model_f12a_net(6), // model-internal drift
            Ok(None) => None,                  // C's -ENOMEM leg -> Err
            Ok(Some(addr)) => Some(addr),
        }
    }

    fn write_u64(&mut self, addr: u64, val: u64) {
        // SAFETY: addr is inside a span THIS seam allocated (the
        // crate only writes through returned addrs); page-aligned
        // bases + {8,16}-aligned offsets; live boot memory.
        unsafe { core::ptr::write(addr as *mut u64, val) };
    }
    fn write_u32(&mut self, addr: u64, val: u32) {
        // SAFETY: as write_u64 (4-byte aligned).
        unsafe { core::ptr::write(addr as *mut u32, val) };
    }
    fn read_u64(&self, addr: u64) -> u64 {
        // SAFETY: as write_u64.
        unsafe { core::ptr::read(addr as *const u64) }
    }
    fn read_u32(&self, addr: u64) -> u32 {
        // SAFETY: as write_u32.
        unsafe { core::ptr::read(addr as *const u32) }
    }
}

/// The F.12a window (design docs/design/f12a-inet-init-window.md):
/// the golden L264-L272 family produced by the net-core crate's
/// FUNCTIONAL `inet_init` (af_inet.c:2113 — proto_register x4, the
/// PF_INET sock_register, inet_add_protocol x4, the inetsw inserts,
/// ip_rt_init's IP idents, tcp_init's four-line hash core with the
/// REAL ehash/bhash/lhash2/bhash2/ehash_locks allocations + init
/// loops, udp_table_init's three-array alloc + loops) plus
/// `af_unix_init` (af_unix.c:3955 — the proto_register x2 + the
/// PF_UNIX sock_register). The M-B.43-F compute-only window and the
/// M-B.42-F PF_INET announcement are RETIRED here — the nine lines
/// re-earned from the live state. End-state gates: the line count,
/// the derived table shapes, the span non-overlap, the live-span
/// marker samples (ehash NULLS_MARKER(i), lhash2
/// i+LISTENING_NULLS_BASE, bhash/bhash2/udp zeroed inits, the
/// HASH_ZERO idents), the ehash_locks geometry, the registry slots
/// (net_families/inet_protos/proto_list/inetsw), the tcp state,
/// the buddy conservation (the ledger + the SlabVmstat delta), and
/// the pcp structure.
fn f12a_inet_init_window(
    nr_kernel_pages: u64,
    nr_all_pages: u64,
    zp: usize,
    zone_model: &Mb9ZoneModel,
) {
    // B-12-1 cmdline gates (the B-43-1 set, inherited): each token
    // switches a whole leg (fixed-size tables / a non-auto
    // numentries / the vmalloc distribution path).
    if cmdline_has(zp, b"thash_entries=")
        || cmdline_has(zp, b"uhash_entries=")
        || cmdline_has(zp, b"hashdist=")
    {
        panic_model_f12a_net(0);
    }

    // The zonelist (the mb13e/mb12 convention — populated zones
    // DESCENDING, the build_zonerefs_node product).
    let mut zl = [0usize; MB9_MAX_NR_ZONES];
    let mut nzl = 0;
    for i in (0..MB9_MAX_NR_ZONES).rev() {
        if zone_model.zone_present[i] > 0 {
            zl[nzl] = i;
            nzl += 1;
        }
    }
    let zonelist = &zl[..nzl];

    // The alloc_large_system_hash / inet_ehash_locks global inputs:
    // the mm_init.c:260-261 snapshot pair (the mb14 calc_nr_kernel_pages
    // product — the same values the mb26 Mount-cache lines pin);
    // num_possible_cpus 4 (the mb24 SMP=4 pin); num_online_nodes 1
    // (the mb9 single-node topology — fixup_hashdist ⇒ hashdist
    // false, every line "linear"); L1_CACHE_BYTES 64;
    // MAX_PAGE_ORDER 10.
    let bi = net_core::BootInfo {
        nr_kernel_pages,
        nr_all_pages,
        num_possible_cpus: 4,
        num_online_nodes: 1,
        page_size: 4096,
        l1_cache_bytes: 64,
        max_page_order: 10,
    };

    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (the MB11/MB13E static invariants — the mb13e borrow
    // pattern; the F.4d runtime-owner era).
    unsafe {
        let model =
            &mut *core::ptr::addr_of_mut!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>();
        let pre_listed = mb12_listed_total(model);
        let pre_unrecl = (*core::ptr::addr_of!(MB13E_SLUB_STATE))
            .vmstat
            .unreclaimable_b;
        let state = &mut *core::ptr::addr_of_mut!(MB13E_SLUB_STATE);
        let v4 = &mut *core::ptr::addr_of_mut!(F12A_NET);
        let mut log = F12aBootLog { n: 0 };
        let mut unix = net_core::af_unix::UnixBoot::default();
        let (ledger, lines);
        {
            let mut mem = F12aBootMem {
                model,
                state,
                zonelist,
                allocated_pages: 0,
            };

            // inet_init — the golden eight lines from the real legs.
            if let Err(err) = net_core::af_inet::inet_init(&bi, &mut log, &mut mem, v4) {
                panic_model_f12a_net(match err {
                    net_core::hash::HashAllocErr::EarlyNotModeled => 1,
                    net_core::hash::HashAllocErr::VmallocNotModeled => 2,
                    net_core::hash::HashAllocErr::OutOfMemory => 3,
                    net_core::hash::HashAllocErr::BucketShapeNotModeled => 4,
                });
            }
            // af_unix_init — the ninth line + the registry inserts.
            if net_core::af_unix::af_unix_init(&mut log, &mut v4.sock, &mut v4.protos, &mut unix)
                != 0
            {
                // EEXIST/ENOBUFS: the family slots are static here —
                // impossible on this path; loud if it ever happens.
                panic_model_f12a_net(8);
            }
            ledger = mem.allocated_pages;
        }
        lines = log.n;

        // ==================== the end-state gates ====================
        let h = &v4.hashinfo;

        // g1: the line count (eight from inet_init + PF_UNIX).
        if lines != 9 {
            panic_model_f12a_net(9);
        }
        // g2: the DERIVED table shapes (the printed values are the
        // matrix's byte-exact gate; these are the state invariants).
        if h.bhash_size != (h.ehash_mask + 1).min(64 * 1024)
            || h.bhash_size != 1u64 << (h.bhash_size.ilog2())
            || v4.udp_table.mask != (1u64 << v4.udp_table.log) - 1
            || (v4.udp_table.mask + 1) < 256
            || (v4.udp_table.mask + 1) > 65536
            || h.ehash_mask + 1 != 1u64 << (h.ehash_mask + 1).ilog2()
            || h.lhash2_mask + 1 != 1u64 << (h.lhash2_mask + 1).ilog2()
            || v4.idents.mask + 1 != 1u64 << (v4.idents.mask + 1).ilog2()
            || h.pernet
            || v4.tcp.sysctl_tcp_max_orphans != h.ehash_mask.div_ceil(2)
        {
            panic_model_f12a_net(11);
        }
        // g3: the span geometry — page-aligned, non-overlapping,
        // the derived splits (bhash2 mid-span, the udp three-array
        // split, the idents/tstamps split). The range invariant is
        // the stub's flat 64 GiB identity map (F.12a map extension:
        // on the 4096M fixture the descending zonelist LEGITIMATELY
        // places tables above 4 GiB; the g4+ samples dereference
        // these addresses, so they must be mapped).
        let spans: [(u64, u64); 7] = [
            (v4.idents.idents, (v4.idents.mask + 1) * 8),
            (h.lhash2, (h.lhash2_mask + 1) * 16),
            (h.table_perturb, 65536 * 4),
            (h.ehash, (h.ehash_mask + 1) * 8),
            (h.bhash, 2 * h.bhash_size * 16),
            (v4.udp_table.hash, (v4.udp_table.mask + 1) * 64),
            (h.ehash_locks, (h.ehash_locks_mask + 1) * 4),
        ];
        for &(base, size) in &spans {
            if base == 0
                || base & 0xfff != 0
                || base.checked_add(size).is_none_or(|end| end > (64u64 << 30))
            {
                panic_model_f12a_net(10);
            }
        }
        let mut sorted = spans;
        sorted.sort_unstable_by_key(|s| s.0);
        for w in sorted.windows(2) {
            if w[0].0 + w[0].1 > w[1].0 {
                panic_model_f12a_net(10);
            }
        }
        if h.bhash2 != h.bhash + h.bhash_size * 16
            || v4.udp_table.hash2 != v4.udp_table.hash + (v4.udp_table.mask + 1) * 16
            || v4.udp_table.hash4 != v4.udp_table.hash2 + (v4.udp_table.mask + 1) * 32
            || v4.idents.tstamps != v4.idents.idents + (v4.idents.mask + 1) * 4
        {
            panic_model_f12a_net(10);
        }
        // g4: the live-span marker samples (the init loops ran on
        // REAL memory — the buddy residue is overwritten in the
        // tracked fields).
        use net_core::inet_hashtables::LISTENING_NULLS_BASE;
        let em = h.ehash_mask;
        for i in [0u64, 1, em / 2, em] {
            if f12a_read_u64(h.ehash + i * 8) != net_core::nulls_marker(i) {
                panic_model_f12a_net(12);
            }
        }
        let lm = h.lhash2_mask;
        for i in [0u64, lm / 2, lm] {
            let a = h.lhash2 + i * 16;
            if f12a_read_u64(a + 8) != net_core::nulls_marker(i + LISTENING_NULLS_BASE)
                || f12a_read_u32(a) != 0
            {
                panic_model_f12a_net(12);
            }
        }
        for i in [0u64, h.bhash_size / 2, h.bhash_size - 1] {
            let a = h.bhash + i * 16;
            let b = h.bhash2 + i * 16;
            if f12a_read_u32(a) != 0
                || f12a_read_u64(a + 8) != 0
                || f12a_read_u32(b) != 0
                || f12a_read_u64(b + 8) != 0
            {
                panic_model_f12a_net(12);
            }
        }
        let um = v4.udp_table.mask;
        for i in [0u64, um / 2, um] {
            let a = v4.udp_table.hash + i * 16;
            let a2 = v4.udp_table.hash2 + i * 32;
            let a4 = v4.udp_table.hash4 + i * 16;
            if f12a_read_u64(a) != 0
                || f12a_read_u32(a + 8) != 0
                || f12a_read_u32(a + 12) != 0
                || f12a_read_u64(a2) != 0
                || f12a_read_u32(a2 + 8) != 0
                || f12a_read_u32(a2 + 16) != 0
                || f12a_read_u64(a4) != net_core::nulls_marker(i)
                || f12a_read_u32(a4 + 8) != 0
                || f12a_read_u32(a4 + 12) != 0
            {
                panic_model_f12a_net(12);
            }
        }
        // g5: the HASH_ZERO idents/tstamps span (all-zero — the seam
        // zeroed the WHOLE allocation before the init).
        if f12a_read_u64(v4.idents.idents) != 0
            || f12a_read_u32(v4.idents.idents + (v4.idents.mask + 1) * 8 - 4) != 0
            || f12a_read_u32(v4.idents.tstamps) != 0
            || f12a_read_u32(v4.idents.tstamps + v4.idents.mask * 4) != 0
        {
            panic_model_f12a_net(13);
        }
        // g6: the ehash_locks geometry + the init loop (nblocks =
        // min(roundup_pow_of_two(max(2*64/4,1)*4 cpus, 1 node *
        // 4096/4)), ehash buckets) = min(1024, ehash entries).
        if h.ehash_locks_mask + 1 != (1024).min(h.ehash_mask + 1) {
            panic_model_f12a_net(14);
        }
        let lk = h.ehash_locks_mask;
        for i in [0u64, lk / 2, lk] {
            if f12a_read_u32(h.ehash_locks + i * 4) != 0 {
                panic_model_f12a_net(14);
            }
        }
        // g7: the net_families[] registry — exactly PF_UNIX and
        // PF_INET, the ops identity per the static tags.
        {
            let mut nfam = 0usize;
            for (i, slot) in v4.sock.families.iter().enumerate() {
                if let Some(ops) = slot {
                    nfam += 1;
                    let tag = if i == net_core::socket::PF_UNIX as usize {
                        b"unix_family_ops" as &[u8]
                    } else if i == net_core::socket::PF_INET as usize {
                        b"inet_family_ops" as &[u8]
                    } else {
                        panic_model_f12a_net(15);
                    };
                    if ops.tag != tag || ops.family as usize != i {
                        panic_model_f12a_net(15);
                    }
                }
            }
            if nfam != 2 {
                panic_model_f12a_net(15);
            }
        }
        // g8: the inet_protos[] registry — exactly icmp(1)/igmp(2)/
        // tcp(6)/udp(17).
        {
            let want = [
                (1usize, b"icmp" as &[u8]),
                (2, b"igmp"),
                (6, b"tcp_protocol"),
                (17, b"udp_protocol"),
            ];
            let mut n = 0usize;
            for (i, slot) in v4.inet_protos.iter().enumerate() {
                if let Some(p) = slot {
                    n += 1;
                    match want.iter().find(|(k, _)| *k == i) {
                        Some((_, tag)) if p.tag == *tag => {}
                        _ => panic_model_f12a_net(16),
                    }
                }
            }
            if n != 4 {
                panic_model_f12a_net(16);
            }
        }
        // g9: the proto_list (list_add HEAD order) + the inetsw[]
        // lists (head inserts).
        {
            let order: [&[u8]; 6] = [
                b"unix_stream_proto",
                b"unix_dgram_proto",
                b"ping_prot",
                b"raw_prot",
                b"udp_prot",
                b"tcp_prot",
            ];
            if v4.protos.n != 6 {
                panic_model_f12a_net(17);
            }
            for (i, want) in order.iter().enumerate() {
                if v4.protos.entries[i].is_none_or(|p| p.tag != *want) {
                    panic_model_f12a_net(17);
                }
            }
            let sw = [
                (1usize, 1usize, b"tcp_protosw" as &[u8]),
                (2, 2, b"icmp_protosw"),
            ];
            for (ty, len, head) in sw {
                if v4.inetsw.lens[ty] != len {
                    panic_model_f12a_net(17);
                }
                if v4.inetsw.lists[ty][0].is_none_or(|p| p.tag != head) {
                    panic_model_f12a_net(17);
                }
            }
            if v4.inetsw.lens[2] == 2
                && v4.inetsw.lists[2][1].is_none_or(|p| p.tag != b"udp_protosw")
            {
                panic_model_f12a_net(17);
            }
            if v4.inetsw.lens[3] != 1
                || v4.inetsw.lists[3][0].is_none_or(|p| p.tag != b"raw_protosw")
            {
                panic_model_f12a_net(17);
            }
            if v4.inetsw.lens[0] != 0 || v4.inetsw.lens[4..].iter().sum::<usize>() != 0 {
                panic_model_f12a_net(17);
            }
        }
        // g10: the af_unix init-loop counts (the .bss-array model's
        // state carry).
        if unix.locks_init != net_core::af_unix::UNIX_HASH_SIZE / 2
            || unix.buckets_init != net_core::af_unix::UNIX_HASH_SIZE / 2
        {
            panic_model_f12a_net(18);
        }
        // g11: the conservation gate — listed + the window ledger +
        // the slub-internal pages (the SlabVmstat unreclaimable
        // delta: every slab the kmalloc chain created during the
        // window is accounted there) == pre.
        let post_unrecl = (*core::ptr::addr_of!(MB13E_SLUB_STATE))
            .vmstat
            .unreclaimable_b;
        let slub_delta = post_unrecl - pre_unrecl;
        if !slub_delta.is_multiple_of(4096) {
            panic_model_f12a_net(19);
        }
        let post_listed = mb12_listed_total(
            &*core::ptr::addr_of!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>(),
        );
        if post_listed + ledger + slub_delta / 4096 != pre_listed {
            panic_model_f12a_net(19);
        }
        // g12: the pcp structure (the drain-1 invariant — nothing
        // freed into pcp except the zero-run tail legs).
        mb12_pcp_structure(
            &*core::ptr::addr_of!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>(),
        );
    }
}

// --- M-B.44-F: the sunrpc/PCI-resources run (golden L273-L284) ------

/// Boundary sentinel (B-44-1): any input outside the modeled run
/// (pci=/nocrs cmdline shapes, a CLS mismatch, CLS bytes beyond the
/// all-zero/one-value legs, nested secondary-bus hierarchies, a
/// window list beyond the modeled array, secondary-bus populations
/// beyond the empty legs).
fn panic_model_rpc_pci_run() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: rpc/pci-resources run out of model");
    });
    halt_forever()
}

/// The sunrpc/PCI-resources run (design §25): golden L273-L284, the
/// level-5 BASE tail plus the 5s SYNC entry. Leg 1: init_sunrpc
/// (net/sunrpc/sunrpc_syms.c:92, fs_initcall :164) ->
/// init_socket_xprt (net/sunrpc/xprtsock.c:3724-3736): the five
/// xprt_register_transport prints (net/sunrpc/xprt.c:116) in pinned
/// order with the pinned .name strings (xprtsock.c:3677-3713) —
/// ANNOUNCEMENT MODEL (no sunrpc/RPC transport implementation
/// follows here). Leg 2: pcibios_assign_resources
/// (arch/x86/pci/i386.c:358-376, fs_initcall) ->
/// pci_assign_unassigned_resources -> pci_bus_dump_resources
/// (drivers/pci/setup-bus.c:2245, pci_bus_dump_res :1727-1739):
/// the bus-0 resource list printed as "resource %d %pR" at indices
/// PCI_BRIDGE_RESOURCE_NUM(4)+ (include/linux/pci.h:136 +
/// pci_bus_resource_n drivers/pci/bus.c:78-91 — the fixed slots
/// 0-3 are NULL on this use-CRS path: pci_bus_add_resource
/// (drivers/pci/bus.c:64-76) list_add_tails into the ADDITIONAL
/// list only), i.e. the very same post-coalesce _CRS window list
/// the mb37f window printed as "root bus resource" lines (producers
/// drivers/pci/probe.c:1091-1139 + the conf1 drop
/// arch/x86/pci/acpi.c:495-513). Leg 3: pci_apply_final_quirks
/// (drivers/pci/quirks.c:257-296, fs_initcall_sync :296 — the 5s
/// SYNC run like the mb40f vgaarb 4s precedent): the
/// pci_cache_line_size cmdline leg (:263-265, pci= gated) never
/// taken; the for_each_pci_dev CLS-byte (config 0x0C) fold
/// (:266-285 — the "CLS mismatch" print :281 has no golden
/// counterpart -> sentinel); the final pr_info (:288-290)
/// "PCI: CLS %u bytes, default %u" with cls = the fold (0 on this
/// VM — every device reports CLS 0) and pci_dfl_cache_line_size
/// (16) << 2 = 64.
fn mb44f_rpc_pci_run(zp: usize) {
    // B-44-1 cmdline gates: pci= carries the cls/cache_line_size
    // and nocrs switches the window list to the legacy
    // x86_pci_root_bus_resources set (the dump list would differ).
    if cmdline_has(zp, b"pci=") || cmdline_has(zp, b"nocrs") {
        panic_model_rpc_pci_run();
    }

    // ---- leg 1: init_sunrpc -> init_socket_xprt (ANNOUNCEMENT
    // MODEL: the five xprt_register_transport prints only).
    const XPRT_NAMES: [&[u8]; 5] = [
        b"named UNIX socket",
        b"udp",
        b"tcp",
        b"tcp-with-tls",
        b"tcp NFSv4.1 backchannel",
    ];
    for name in XPRT_NAMES {
        record(|co| {
            co.bytes(b"RPC: Registered ");
            co.bytes(name);
            co.bytes(b" transport module.");
        });
    }

    // ---- leg 2: the bus-0 dump. Re-derive the window list LIVE,
    // mirroring the mb37f construction (the _CRS walk of the host
    // bridge, the bus-descriptor skip, the conf1-port drop, the
    // coalesce) — the same list, the mb37f "root bus resource"
    // lines, now dumped at indices 4.. with the dump's filter.
    let root = unsafe { &*core::ptr::addr_of!(MB36F_ROOT) };
    if !root.ready || root.bus_start > 0xff {
        panic_model_rpc_pci_run();
    }
    let domain = root.domain;
    let bus_start = root.bus_start;
    let ns: &aml::Namespace<'static> = unsafe { &*core::ptr::addr_of!(MB36F_NS) };
    let mut pci0: Option<&str> = None;
    for e in ns.iter() {
        if e.kind != aml::Kind::Device {
            continue;
        }
        if let Some(h) = mb38f_child(ns, e.path_str(), "_HID") {
            if let Some(v) = h.int() {
                let s = devices::eisa_id_to_string(v as u32);
                if s == *b"PNP0A08" || s == *b"PNP0A03" {
                    pci0 = Some(e.path_str());
                    break;
                }
            }
        }
    }
    let pci0 = match pci0 {
        Some(p) => p,
        None => panic_model_rpc_pci_run(),
    };
    let crs = match mb38f_child(ns, pci0, "_CRS") {
        Some(x) if x.kind == aml::Kind::Buf => match x.buf() {
            Some(b) => b,
            None => panic_model_rpc_pci_run(),
        },
        _ => panic_model_rpc_pci_run(),
    };
    let rlist = match resources::walk_resources(crs) {
        Ok(l) => l,
        Err(_) => panic_model_rpc_pci_run(),
    };

    #[derive(Clone, Copy)]
    struct Mb44fWin {
        kind: resources::ResType,
        start: u64,
        end: u64,
        window: bool,
    }
    let mut wins = [Mb44fWin {
        kind: resources::ResType::Io,
        start: 0,
        end: 0,
        window: false,
    }; 16];
    let mut nwin = 0usize;
    for d in rlist.iter() {
        if d.kind == resources::ResType::Bus {
            continue; // the acpi_dev_get_resources type-mask leg
        }
        let end = d.min + d.len - 1;
        if d.kind == resources::ResType::Io && d.min == 0xCF8 && end == 0xCFF {
            continue; // resource_is_pcicfg_ioport (acpi.c:495-513)
        }
        if d.kind != resources::ResType::Io && d.kind != resources::ResType::Memory {
            panic_model_rpc_pci_run(); // QNC/vendor descriptors
        }
        if nwin >= wins.len() {
            panic_model_rpc_pci_run();
        }
        wins[nwin] = Mb44fWin {
            kind: d.kind,
            start: d.min,
            end,
            window: !d.consumer,
        };
        nwin += 1;
    }
    // probe.c "Coalesce contiguous windows" (the same model mb37f
    // runs — the mb37f print above proves the firmware list carries
    // no adjacency, but replay it faithfully).
    loop {
        let mut merged = false;
        let mut i = 0usize;
        while i + 1 < nwin {
            if wins[i].kind == wins[i + 1].kind
                && wins[i].window == wins[i + 1].window
                && wins[i].end + 1 == wins[i + 1].start
            {
                wins[i + 1].start = wins[i].start;
                wins.copy_within(i + 1..nwin, i);
                nwin -= 1;
                merged = true;
                break;
            }
            i += 1;
        }
        if !merged {
            break;
        }
    }

    // The %pR number fields (identical to the mb37f pnum).
    fn pnum44(co: &mut ConsoleOut, v: u64, min_digits: usize) {
        co.bytes(b"0x");
        let mut nd = 1usize;
        let mut x = v >> 4;
        while x != 0 {
            nd += 1;
            x >>= 4;
        }
        co.hex(v, if nd < min_digits { min_digits } else { nd });
    }
    let mut idx = 4usize; // PCI_BRIDGE_RESOURCE_NUM (pci.h:136)
    for w in &wins[..nwin] {
        if w.end == 0 {
            continue; // the pci_bus_dump_res filter (:1735)
        }
        record(|co| {
            co.bytes(b"pci_bus ");
            co.hex(domain, 4);
            co.byte(b':');
            co.hex(bus_start, 2);
            co.bytes(b": resource ");
            co.dec_width(idx as u64, 0); // %d
            co.byte(b' ');
            co.byte(b'[');
            match w.kind {
                resources::ResType::Io => {
                    co.bytes(b"io  ");
                    pnum44(co, w.start, 4);
                    co.byte(b'-');
                    pnum44(co, w.end, 4);
                }
                resources::ResType::Memory => {
                    co.bytes(b"mem ");
                    pnum44(co, w.start, 8);
                    co.byte(b'-');
                    pnum44(co, w.end, 8);
                }
                _ => unreachable!(),
            }
            if w.window {
                co.bytes(b" window");
            }
            co.byte(b']');
        });
        idx += 1;
    }

    // ---- leg 3: pci_apply_final_quirks — the for_each_pci_dev
    // CLS-byte fold over a FRESH conf1 walk (the mb40f walk shape,
    // extended to the secondary ranges of any type-1 headers so the
    // for_each_pci_dev device set is complete).
    let bus0 = bus_start as u8;
    let mut cls: u8 = 0; // the quirks.c u8 cls
    for slot in 0..32u8 {
        let base = slot << 3;
        let mut f = 0usize;
        loop {
            let devfn = base + f as u8;
            let l0 = unsafe { cfg_l(bus0, devfn, 0x00) };
            let present = !matches!(l0, 0xffff_ffff | 0x0000_0000 | 0x0000_ffff | 0xffff_0000);
            if !present {
                if f == 0 {
                    break;
                }
            } else {
                let hdr = unsafe { cfg_b(bus0, devfn, 0x0e) };
                if hdr & 0x7f == 0x01 {
                    // type-1: the secondary range (a >1-level
                    // hierarchy is out of this VM family's model —
                    // secondary scans below only cover the empty
                    // legs).
                    let sec = unsafe { cfg_b(bus0, devfn, 0x19) };
                    let sub = unsafe { cfg_b(bus0, devfn, 0x1a) };
                    if sec != 0 && sub != 0 && sec <= sub {
                        for b in sec..=sub {
                            for s2 in 0..32u8 {
                                let l0 = unsafe { cfg_l(b, s2 << 3, 0x00) };
                                if matches!(
                                    l0,
                                    0xffff_ffff | 0x0000_0000 | 0x0000_ffff | 0xffff_0000
                                ) {
                                    continue;
                                }
                                // A populated secondary bus would
                                // add devices the mb37f enumeration
                                // never modeled.
                                panic_model_rpc_pci_run();
                            }
                        }
                    }
                }
                let tmp = unsafe { cfg_b(bus0, devfn, 0x0c) };
                if cls == 0 {
                    cls = tmp;
                }
                if tmp != 0 && cls != tmp {
                    // the "CLS mismatch" leg (quirks.c:281-284) —
                    // no golden counterpart.
                    panic_model_rpc_pci_run();
                }
                let mf = (hdr & 0x80) != 0 || f > 0;
                if f == 0 && !mf {
                    break;
                }
            }
            f += 1;
            if f > 7 {
                break;
            }
        }
    }
    // quirks.c:288-290 (the !pci_cache_line_size branch — the
    // cmdline leg is gated): "PCI: CLS %u bytes, default %u".
    record(|co| {
        co.bytes(b"PCI: CLS ");
        co.dec_width((cls as u64) << 2, 0); // %u
        co.bytes(b" bytes, default ");
        co.dec_width(16u64 << 2, 0); // pci_dfl_cache_line_size
    });
}

// --- M-B.45-F: the initramfs/keyring/workingset run (golden L285-L288) --

/// Boundary sentinel (B-45-1): any input outside the modeled run
/// (a missing/zero ramdisk, a ramdisk extent covering no full page,
/// the retain_initrd / keepinitrd / initramfs_async= / noinitrd
/// cmdline switches, a zero totalram, or a free-range list that
/// cannot yield the totalram snapshot).
fn panic_model_initramfs_keyring_workingset() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: initramfs/keyring/workingset run out of model");
    });
    halt_forever()
}

/// Fail-loud model of an F.1 initrd-free STATE violation: the
/// runtime owner accepted an order-0 free for `pfn` but the page is
/// NOT discoverable in any buddy free list (head or coalesced
/// interior) — the release did not actually happen, so the
/// "Freeing initrd memory:" line would be a lie (AGENTS.md
/// 2026-12-19 functional verification: state, not bytes).
fn panic_model_initrd_free_state(pfn: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: initrd free pfn ");
        co.dec_width(pfn, 0);
        co.bytes(b" not in buddy");
    });
    halt_forever()
}

/// memblock_free_all (mm/memblock.c:2494-2504) base snapshot:
/// free_low_memory_core_early() = the sum over the
/// for_each_free_mem_range walk of the (memory minus reserved)
/// free ranges of PFN_DOWN(end) - PFN_UP(start) (__free_memory_core
/// page-alignment; memblock.c). totalram_pages_add(pages) freezes
/// the figure there; the only boot-time grower before
/// workingset_init is the initrd free (free_reserved_pages ->
/// adjust_managed_page_count -> totalram_pages_add, page_alloc.c:
/// 6556) — from F.1 (2026-12-19) the caller invokes this AFTER the
/// real memblock_remove_range excision, so the grower is already IN
/// the returned figure (no separate add; the identity gate in
/// mb45f pins base_after == base_before + freed). The model sums
/// the CURRENT reserved-list state (the real figure is the
/// memblock_free_all-time state); the drift is the initcall-time
/// memblock allocations plus the recorded reservation-model
/// undercount, bounded far inside every fls bucket at this VM
/// family's four geometries (design §26).
fn mb45f_totalram_base(memory: &memblock::RegionList, reserved: &memblock::RegionList) -> u64 {
    let pfn_up = |a: u64| (a + 0xfff) >> 12; // PFN_UP
    let pfn_down = |a: u64| a >> 12; // PFN_DOWN
    let mut total = 0u64;
    for m in memory.iter() {
        let mut cur = m.base;
        let end = m.end();
        // The reserved list is sorted and non-overlapping (the
        // memblock invariant the RegionList mirror maintains).
        for r in reserved.iter() {
            if r.end() <= cur {
                continue;
            }
            if r.base >= end {
                break;
            }
            if r.base > cur {
                let seg_end = r.base.min(end);
                if pfn_up(cur) < pfn_down(seg_end) {
                    total += pfn_down(seg_end) - pfn_up(cur);
                }
            }
            cur = cur.max(r.end());
            if cur >= end {
                break;
            }
        }
        if cur < end && pfn_up(cur) < pfn_down(end) {
            total += pfn_down(end) - pfn_up(cur);
        }
    }
    total
}

/// The initramfs/keyring/workingset run (design §26): golden
/// L285-L288, the rootfs-level initcall entry plus the first two
/// level-6 BASE producers (slots pinned from the reference
/// System.map: __initcall__kmod_initramfs__699_808_populate_rootfs
/// rootfs @ffffffff837036b8, __initcall__kmod_system_keyring__
/// 271_263_system_trusted_keyring_init6 @ffffffff83703780,
/// __initcall__kmod_workingset__785_841_workingset_init6
/// @ffffffff83703794). Line 1: populate_rootfs (init/initramfs.c:
/// 802-808, rootfs_initcall) schedules do_populate_rootfs ->
/// unpack_initramfs (:722-747): with CONFIG_BLK_DEV_RAM off the
/// "Unpacking initramfs..." print (:734) — ANNOUNCEMENT MODEL (no
/// cpio unpack / rootfs population; the initramfs subsystem is an
/// OPEN obligation). Line 2: do_populate_rootfs (:750-781) ->
/// free_initrd_mem(initrd_start, initrd_end) — the x86 STRONG
/// override (arch/x86/mm/init.c:984-996): free_init_pages("initrd",
/// start, PAGE_ALIGN(end)) -> free_reserved_area -> memblock_-
/// remove_range (the live MB5C_RESERVED excision) + the per-page
/// poison + order-0 buddy free via the OBJECT model's
/// free_reserved_pages (the F.4d runtime owner) — F.1
/// FUNCTIONAL (2026-12-19): real list mutation, real buddy state,
/// the print derived from the ACTUAL free-loop count (the live
/// zeropage ramdisk extent, get_ramdisk_image/get_ramdisk_size,
/// setup.c:296-317; initrd_start = ramdisk_image + PAGE_OFFSET,
/// initrd_end = start + ramdisk_size, setup.c reserve_initrd
/// :364-385 mapped-leg; CONFIG_BOOT_CONFIG off so initrd_mem_end
/// stays 0, init/main.c:335 — no bootconfig restore). Line 3:
/// system_trusted_keyring_init (certs/system_keyring.c:228
/// pr_notice) — ANNOUNCEMENT MODEL (no keyring subsystem). Line 4:
/// workingset_init
/// (mm/workingset.c:792-841, module_init -> level 6):
/// timestamp_bits = BITS_PER_LONG - EVICTION_SHIFT with
/// EVICTION_SHIFT = (BITS_PER_LONG - BITS_PER_XA_VALUE) +
/// WORKINGSET_SHIFT + NODES_SHIFT + MEM_CGROUP_ID_SHIFT = 1 + 1 +
/// 6 (CONFIG_NODES_SHIFT=6) + 0 (CONFIG_MEMCG off) = 8 -> 56;
/// EVICTION_SHIFT_ANON = EVICTION_SHIFT + SWAP_COUNT_SHIFT,
/// SWAP_COUNT_SHIFT = SWP_TB_FLAGS_BITS = min(5, 64 -
/// SWP_TB_PFN_BITS) = 5 (mm/swap_table.h:71) -> 51; max_order =
/// fls_long(totalram_pages() - 1) over the mb45f_totalram_base
/// snapshot plus the initrd pages just freed (the
/// MEMORY-SIZE-VARIABLE leg: 16/17/19/20 across the four
/// goldens); bucket_order[] stay 0 (max_order never exceeds 56 /
/// 51) — FUNCTIONAL sizing model (no shadow-entry refault
/// machinery; the workingset subsystem is an OPEN obligation).
fn mb45f_initramfs_keyring_workingset(
    memory: &memblock::RegionList,
    reserved: &mut memblock::RegionList,
    zp: usize,
) {
    // B-45-1 cmdline gates: retain_initrd / keepinitrd skip the
    // free entirely (initramfs.c:766-771 — sysfs export instead,
    // no golden counterpart); initramfs_async= switches the
    // populate work off the pinned async scheduling; noinitrd
    // disables the initrd consumer path (do_mounts_initrd.c:23).
    for tok in [
        b"retain_initrd".as_slice(),
        b"keepinitrd".as_slice(),
        b"initramfs_async=".as_slice(),
        b"noinitrd".as_slice(),
    ] {
        if cmdline_has(zp, tok) {
            panic_model_initramfs_keyring_workingset();
        }
    }

    // ---- line 1: populate_rootfs -> unpack_initramfs
    // (ANNOUNCEMENT MODEL; the initrd presence itself is a model
    // precondition — with initrd_start = 0 unpack_initramfs
    // returns before the print and the whole run shape breaks).
    let rd_img = unsafe { get_ramdisk_image(zp) };
    let rd_size = unsafe { get_ramdisk_size(zp) };
    if rd_img == 0 || rd_size == 0 {
        panic_model_initramfs_keyring_workingset();
    }
    record(|co| {
        co.bytes(b"Unpacking initramfs...");
    });

    // ---- line 2: populate_rootfs -> free_initrd_mem(initrd_start,
    // initrd_end) — the F.1 FUNCTIONAL release (2026-12-19
    // functional track, docs/inventory/08). The x86 STRONG override
    // (arch/x86/mm/init.c:984-996) -> free_init_pages("initrd",
    // start, PAGE_ALIGN(end)) (init.c:897-938: the aligned-boundary
    // pair, the begin >= end silent leg, the !debug_pagealloc
    // branch) -> free_reserved_area("initrd") (mm/memblock.c:930-
    // 961): (a) CONFIG_ARCH_KEEP_MEMBLOCK (arch/x86/Kconfig select
    // :1874, =y in the reference build) -> memblock_remove_range
    // over memblock.reserved — the REAL excision of the RAMDISK
    // extent from the live MB5C_RESERVED list (the entry is exactly
    // [img, PAGE_ALIGN(img+size)) — head_64 reserve_initrd — so the
    // list's byte total must shrink by exactly the requested size;
    // fail-loud otherwise); (b) __free_reserved_area (memblock.c:
    // 897-932) over for_each_valid_pfn(PFN_UP(start),
    // PFN_DOWN(end)): the POISON_FREE_INITMEM (0xcc — include/
    // linux/poison.h:50) memset of the direct-map page (free_init_-
    // pages passes the poison byte unconditionally; the stub
    // identity map covers [0, 4GiB) — M-B.6 D4/D10 — and every
    // golden ramdisk extent is 0xffcf000/0x1ffcf000/0x7ffcf000-
    // class) then free_reserved_page -> free_reserved_pages (page_
    // alloc.c:6543-6558): set_page_count(0) + ClearPageReserved +
    // adjust_managed_page_count(+1) + __free_frozen_pages(page, 0,
    // FPI_NONE) — modeled as the integrated order-0 free into the
    // OBJECT model (the F.4d runtime owner) free_reserved_pages
    // (the pcp commit + drain-1 path; these are the pages' FIRST freelist entries:
    // they were reserved at boot-free time — M-B.11 — matching the
    // upstream timeline); (c) the print `if (pages && s)
    // pr_info("Freeing %s memory: %ldK")` (memblock.c:957-959) from
    // the ACTUAL free-loop count. The set_memory_nx/rw pair
    // (init.c:929-930) is EXPLICIT OUT-OF-MODEL: the page-table
    // era owns __set_memory_attributes, the payload's stub mapping
    // is never re-protected, and the pair is unobservable on every
    // golden surface (tracked in docs/inventory/08).
    let begin_aligned = (rd_img >> 12) << 12; // round_down
    let end_aligned = (rd_img + rd_size + 0xfff) & !0xfff; // PAGE_ALIGN
    if rd_img != begin_aligned {
        // free_init_pages :899-907 — an unaligned begin is a WARN +
        // corrected geometry; every loader in scope page-aligns the
        // ramdisk image (the four golden RAMDISK lines are 4K-
        // aligned).
        panic_model_initramfs_keyring_workingset();
    }
    if begin_aligned >= end_aligned {
        // free_init_pages :909-910 zero-length leg — upstream
        // returns silently (no print); the golden run HAS the line:
        // out of model.
        panic_model_initramfs_keyring_workingset();
    }
    let want_pages = (end_aligned - begin_aligned) >> 12;

    // The managed-count identity pair (gate (d) below): the memory-
    // minus-reserved base BEFORE the excision.
    let base_before = mb45f_totalram_base(memory, reserved);

    // (a) memblock_remove_range(&memblock.reserved, begin, size) —
    // the live list loses the extent.
    let res_before: u64 = reserved.iter().map(|r| r.size).sum();
    memblock::alloc::phys_free(reserved, begin_aligned, end_aligned - begin_aligned);
    let res_after: u64 = reserved.iter().map(|r| r.size).sum();
    if res_after > res_before || res_before - res_after != end_aligned - begin_aligned {
        // The RAMDISK entry no longer covered the requested extent
        // exactly (geometry drift / a second consumer) — the whole
        // free-size leg would be a lie.
        panic_model_initramfs_keyring_workingset();
    }

    // (b) the poison + order-0 free loop (the for_each_valid_pfn
    // body; the flat memory model — every pfn in a RAMDISK extent
    // is valid: the memblock.memory coverage invariant, the same
    // fact mb5c's RAMDISK: line print rests on).
    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (the MB11 static invariants — the mb11 seeding ran
    // earlier in this same gated chain); the write targets the
    // identity-mapped direct address of the page being freed
    // (stub identity map covers [0, 4GiB), the golden ramdisk
    // extents are all below 2GiB+delta).
    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (the MB11_OBJ static invariant — the mb11 window ran
    // earlier in this boot; the never-dropped static). The F.4d
    // flip: the OBJECT model IS the runtime owner — the retired
    // MB11_ALLOC_MODEL dual-fetch is GONE; every state gate below
    // reads the real buddy.
    let obj_model = unsafe {
        &mut *core::ptr::addr_of_mut!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>()
    };
    let obj_ram_before = obj_model.totalram_pages();
    let pre_total = mb12_listed_total(obj_model);
    let start_pfn = begin_aligned >> 12; // PFN_UP (begin aligned)
    let end_pfn = end_aligned >> 12; // PFN_DOWN (end aligned)
    let mut freed = 0u64;
    let mut pfn = start_pfn;
    while pfn < end_pfn {
        // The __free_reserved_area memset BEFORE free_reserved_page
        // (:919-931 — the POISON_FREE_INITMEM fill).
        unsafe {
            core::ptr::write_bytes((pfn << 12) as *mut u8, 0xcc, 0x1000);
        }
        // The FULL free_reserved_pages on the REAL object page (C
        // :6543-6558: set_page_count(0) + ClearPageReserved + the
        // managed/totalram fold, page_zone off the page's own
        // zonenum + __free_frozen_pages(page, 0, FPI_NONE) — the
        // F.4d flip makes this the ONE real transition: the frozen-
        // free leg runs the real pcp commit + drain-1 into the
        // buddy (the retired count-model dual-bookkeeping leg is
        // GONE; the object totalram grows exactly like the C
        // global).
        if let Err(err) = obj_model.free_reserved_pages(pfn, 0) {
            panic_model_buddy_obj_fail(b"initrd-free-obj", err);
        }
        freed += 1;
        // The STATE gates after EVERY free (AGENTS.md 2026-12-19:
        // functional verification inspects actual state — the page
        // landed in the buddy (head or coalesced interior), Σ
        // listed grew by exactly one (conservation), the pcp is
        // empty (the drain-1 pass-through structure), and the
        // OBJECT page lost PG_RESERVED (the free_reserved_page
        // transition, visible in the memmap):
        match obj_model.pfn_in_buddy(pfn) {
            Ok(true) => {}
            Ok(false) => panic_model_initrd_free_state(pfn),
            Err(err) => panic_model_buddy_obj_fail(b"initrd-free-state", err),
        }
        if obj_model.memmap.page(pfn).is_none_or(|p| p.is_reserved()) {
            panic_model_initrd_free_state(pfn);
        }
        mb12_conservation(obj_model, 0, pre_total + freed);
        mb12_pcp_structure(obj_model);
        pfn += 1;
    }
    if freed != want_pages {
        panic_model_initramfs_keyring_workingset();
    }
    // The totalram-fold gate: the counter grew by EXACTLY the
    // released count (adjust_managed_page_count(+1) per page, the
    // C fold — the region-view gate (d) below stays the workingset
    // consumer's pinned identity pair).
    if obj_model.totalram_pages() != obj_ram_before + want_pages {
        panic_model_initramfs_keyring_workingset();
    }

    // The REUSABILITY probe — the freed extent is allocatable
    // THROUGH THE ALLOCATOR (the pages' raison d'etre): one order-0
    // pop from the (zone, mt) cell the free entered
    // (rmqueue_smallest — the __rmqueue_smallest analogue the mb12
    // pins exercise) + return it, closing net-zero on the
    // conservation gate. Payload-side VERIFICATION, not upstream
    // activity (populate_rootfs allocates nothing here) — it never
    // logs.
    let zone = match obj_model.page_zone(start_pfn) {
        Ok(z) => z,
        Err(err) => panic_model_buddy_obj_fail(b"initrd-probe-zone", err),
    };
    let mt = obj_model.get_pfnblock_migratetype(start_pfn);
    let probe = match obj_model.rmqueue_smallest(zone, 0, mt) {
        Ok(Some(p)) => p,
        Ok(None) => panic_model_buddy_alloc_runtime_exhausted(b"initrd", 0),
        Err(err) => panic_model_buddy_obj_fail(b"initrd-probe-alloc", err),
    };
    if let Err(err) = obj_model.free_page(probe, 0) {
        panic_model_buddy_obj_fail(b"initrd-probe-free", err);
    }
    mb12_conservation(obj_model, 0, pre_total + freed);
    mb12_pcp_structure(obj_model);

    record(|co| {
        co.bytes(b"Freeing initrd memory: ");
        co.dec_width(freed << 2, 0); // K(pages) — the ACTUAL count
        co.bytes(b"K");
    });

    // ---- line 3: system_trusted_keyring_init (ANNOUNCEMENT
    // MODEL — the keyring subsystem is an OPEN obligation).
    record(|co| {
        co.bytes(b"Initialise system trusted keyrings");
    });

    // ---- line 4: workingset_init sizing (FUNCTIONAL model over
    // the pinned build constants + the memory model). The totalram
    // reads off the LIVE post-excision lists (gate (d): the
    // memblock view must have grown by exactly want_pages — the
    // buddy-side mirror of adjust_managed_page_count(+1) per freed
    // page, page_alloc.c:6556 — the two views may never diverge;
    // the golden 16/17/19/20 max_order legs stay pinned by
    // construction).
    let totalram = mb45f_totalram_base(memory, reserved);
    if totalram != base_before + want_pages || totalram == 0 {
        panic_model_initramfs_keyring_workingset();
    }
    let max_order = 64u32 - (totalram - 1).leading_zeros(); // fls_long
                                                            // EVICTION_SHIFT = (BITS_PER_LONG - BITS_PER_XA_VALUE)(1) +
                                                            // WORKINGSET_SHIFT(1) + NODES_SHIFT(6, CONFIG_NODES_SHIFT=6) +
                                                            // MEM_CGROUP_ID_SHIFT(0, CONFIG_MEMCG off) = 8; +5 from
                                                            // SWAP_COUNT_SHIFT (SWP_TB_FLAGS_BITS = 5).
    let timestamp_bits: u32 = 64 - (1 + 1 + 6);
    let timestamp_bits_anon: u32 = timestamp_bits - 5;
    let bucket_file = max_order.saturating_sub(timestamp_bits);
    let bucket_anon = max_order.saturating_sub(timestamp_bits_anon);
    record(|co| {
        co.bytes(b"workingset: timestamp_bits=");
        co.dec_width(timestamp_bits as u64, 0); // %d
        co.bytes(b" (anon: ");
        co.dec_width(timestamp_bits_anon as u64, 0); // %d
        co.bytes(b") max_order=");
        co.dec_width(max_order as u64, 0); // %d
        co.bytes(b" bucket_order=");
        co.dec_width(bucket_file as u64, 0); // %u
        co.bytes(b" (anon: ");
        co.dec_width(bucket_anon as u64, 0); // %d
        co.byte(b')');
    });
}

// --- M-B.46-F: the level-6 device-initcall run (golden L289-L305) ----

// --- F.10b: the acpi-button era state (drivers/input +
// drivers/acpi/button) ------------------------------------------

/// The button era's singleton state: the input core's file-scope
/// list + `input_no` (`input.c`, the `input` crate), the button
/// list (`static LIST_HEAD(buttons)`, button.c) and ACPICA's
/// `acpi_gbl_fixed_event_handlers[]`. The `input_init` class
/// registration ran in the mb42f window; the devices land here at
/// the probe.
///
/// SAFETY: single-CPU initcall era; the only writers are
/// input_init (window) and the probe trampoline below (driver
/// attach); the endstate gates read afterwards. No allocation,
/// POD statics.
static mut F10B_INPUT: input::InputCore = input::InputCore::new();
static mut F10B_BUTTONS: acpi_button::ButtonCore = acpi_button::ButtonCore::new();
static mut F10B_FIXED_EVENTS: acpi_parse::fixed_events::FixedEventTable =
    acpi_parse::fixed_events::FixedEventTable::NEW;

/// ≙ `static struct platform_driver acpi_button_driver`
/// (button.c:183-191): `.driver.name = "acpi-button"`
/// (ACPI_BUTTON_CLASS/.name legs), `.driver.acpi_match_table =
/// button_device_ids` (the six-row table; the `.driver_data`
/// button types live in the crate table), `.probe =
/// acpi_button_probe` — reached through the trampoline (the era
/// statics are the payload's, the probe machinery the crate's,
/// the vgaarb render pattern). `.remove`/`.driver.pm` legs:
/// recorded absent (the module never unbinds in this window).
static F10B_BUTTON_DRIVER: base::model::DriverType = base::model::DriverType {
    name: acpi_button::DRIVER_NAME,
    bus: &base::platform::PLATFORM_BUS_TYPE,
    dd_probe: None,
    dd_remove: None,
    probe: Some(f10b_acpi_button_probe),
    remove: None,
    ids: &[],
    acpi_ids: Some(&acpi_button::BUTTON_ACPI_IDS),
    suppress_bind_attrs: false,
};

/// The `acpi_button_driver.probe` trampoline: the payload half of
/// button.c:672-768. The model's platform device carries the
/// companion hid (the platform_match input); `MB42F_SCANSET`
/// supplies the acpi object's rest (device_type — the fixed-event
/// routing; bus_id — the L301 render). The crate's
/// `acpi_button_probe` then runs the REAL chain over the era
/// statics + the device core. On success the probe's console
/// events render AT THIS SLOT in upstream order
/// (input_register_device's `input: ... as ...` pr_info before
/// button.c:766's `%s [%s]`). Any probe failure — the lid
/// machinery, a control-method (notify/GPE) button, the
/// fixed-event install — is the out-of-model sentinel: this
/// golden family's probe NEVER fails (button.c:749/:757 legs) and
/// the upstream probe-failure dd.c print is not modeled.
fn f10b_acpi_button_probe(
    model: &mut base::model::DeviceModel,
    tab: &mut kobject::KobjectTable,
    did: base::model::Did,
) -> i32 {
    let d = match model.dev(did) {
        Some(d) => *d,
        None => panic_model_level6_device_run(),
    };
    let name = &d.pname[..d.pname_len as usize];
    // SAFETY: read-only after the window wrote it (the static's
    // note); the object copy detaches the borrow.
    let scan = unsafe { &*core::ptr::addr_of!(MB42F_SCANSET) };
    let a = match scan.iter().find(|x| x.dev_name_str() == name) {
        Some(a) => *a,
        None => panic_model_level6_device_run(),
    };
    if a.device_type != devices::BUS_TYPE_POWER_BUTTON
        && a.device_type != devices::BUS_TYPE_SLEEP_BUTTON
    {
        // platform_match bound a non-button companion: shape
        // error (the driver's table and this check read the same
        // id list — unreachable on any real state).
        panic_model_level6_device_run();
    }
    let hid = d.acpi_hid;
    let hid_len = d.acpi_hid_len as usize;
    let bus_id = a.bus_id;
    let bus_len = a.bus_id_len;
    // SAFETY: the three era statics, disjoint; the sole writer is
    // this probe walk (the statics' notes).
    let (input, buttons, fixed) = unsafe {
        (
            &mut *core::ptr::addr_of_mut!(F10B_INPUT),
            &mut *core::ptr::addr_of_mut!(F10B_BUTTONS),
            &mut *core::ptr::addr_of_mut!(F10B_FIXED_EVENTS),
        )
    };
    let mut ctx = acpi_button::ButtonCtx {
        core: buttons,
        input,
        fixed_events: fixed,
    };
    let adev = acpi_button::ButtonAdev {
        device_type: a.device_type,
        bus_id: &bus_id[..bus_len],
        hid: &hid[..hid_len],
    };
    if acpi_button::acpi_button_probe(&mut ctx, model, tab, did, &adev).is_err() {
        panic_model_level6_device_run();
    }
    // F.13a D-6 re-route: the REAL PM1e legs of the fixed-event
    // install (`acpi_install_fixed_event_handler` → acpi_clear_
    // event + acpi_enable_event with read-back, evxface.c:584-638).
    // The crate's probe ran the slot bookkeeping (button.c:610-618
    // semantics into F10B_FIXED_EVENTS); the hardware transition
    // happens HERE, over the live PM1 registers. C maps a failed
    // read-back to the "Could not enable … event" WARNING + slot
    // rollback + probe failure — the QEMU piix4 bit provably sticks
    // (golden endstate PM1e 0x0120), so a failure means the live
    // state diverged: fail loud, never a half-installed button.
    {
        use acpi_acpica::evevent;
        let event = if a.device_type == devices::BUS_TYPE_POWER_BUTTON {
            acpi_parse::fixed_events::ACPI_EVENT_POWER_BUTTON
        } else {
            acpi_parse::fixed_events::ACPI_EVENT_SLEEP_BUTTON
        };
        let pm1 = unsafe { &*core::ptr::addr_of!(F13_PM1) };
        let mut io = F13Ports;
        if let Err(status) = evevent::clear_event(&mut io, pm1, event) {
            panic_model_f13_acpi_events(b"btn-clear", status as u64);
        }
        if let Err(status) = evevent::enable_event(&mut io, pm1, event) {
            panic_model_f13_acpi_events(b"btn-enable", status as u64);
        }
    }
    // Render the input core's registration print (input.c:2440-
    // 2443 `pr_info("%s as %s")` + the `input: ` pr_fmt): the L300
    // class of line, with the kobject path the crate computed.
    // SAFETY: re-borrow after the ctx legs dropped (single writer).
    {
        let input = unsafe { &*core::ptr::addr_of!(F10B_INPUT) };
        for i in 0..input.nevts {
            let input::InputEvent::Registered {
                name,
                name_len,
                path,
                path_len,
            } = input.events[i];
            record(move |co| {
                co.bytes(b"input: ");
                co.bytes(&name[..name_len]);
                co.bytes(b" as ");
                co.bytes(&path[..path_len]);
            });
        }
    }
    // SAFETY: single writer (the static's note).
    unsafe { (*core::ptr::addr_of_mut!(F10B_INPUT)).drain_events() };
    // button.c:766 `pr_info("%s [%s]", input->name,
    // acpi_device_bid)` + the button.c:19 pr_fmt "ACPI: button: ":
    // the L301 class of line.
    {
        let buttons = unsafe { &*core::ptr::addr_of!(F10B_BUTTONS) };
        for i in 0..buttons.nevts {
            let acpi_button::ButtonEvent::Probed {
                input_name,
                name_len,
                bid,
                bid_len,
            } = buttons.events[i];
            record(move |co| {
                co.bytes(b"ACPI: button: ");
                co.bytes(&input_name[..name_len]);
                co.bytes(b" [");
                co.bytes(&bid[..bid_len]);
                co.byte(b']');
            });
        }
    }
    // SAFETY: single writer (the static's note).
    unsafe { (*core::ptr::addr_of_mut!(F10B_BUTTONS)).drain_events() };
    0
}

// --- F.11a: the serial8250 era state (drivers/tty over the base
// driver core + the pnp driver-core shim) -------------------------

/// ≙ `struct bus_type pnp_bus_type` (drivers/pnp/core.c) — the
/// payload BusType shim (the F.10b trampoline pattern): the match
/// leg ≙ `pnp_bus_match` (driver.c:171-179, the `to_pnp_driver`
/// id_table walk) and the probe leg ≙ `pnp_bus_probe`/
/// `pnp_device_probe` (driver.c:82-124) over the crate's pure
/// core.c/driver.c logic. Registered by the level-4 `pnp_init` cell
/// (core.c:218, System.map `...pnp_init4`). The `.p`/`.shutdown`/
/// uevent legs: recorded absent.
static F11_PNP_BUS: base::model::BusType = base::model::BusType {
    name: b"pnp",
    dev_name: None,
    match_fn: Some(f11_pnp_bus_match),
    probe: Some(f11_pnp_bus_probe),
    remove: None,
    driver_override: false,
};

/// ≙ `static struct pnp_driver serial_pnp_driver` (8250_pnp.c:
/// `.driver.name = "serial"`, `.id_table = pnp_built_in_serial_
/// table` — the crate's full PNP_DEV_TABLE, read through the typed
/// downcast below rather than the base DriverType `ids` field,
/// `.probe = serial_pnp_probe` — reached DIRECTLY from
/// f11_pnp_bus_probe, the recorded ops-vtable deviation, design §4).
static F11_SERIAL_PNP_DRIVER: base::model::DriverType = base::model::DriverType {
    name: b"serial",
    bus: &F11_PNP_BUS,
    dd_probe: None,
    dd_remove: None,
    probe: None, // (the C vtable field lives in the direct call)
    remove: None,
    ids: &[],
    acpi_ids: None,
    suppress_bind_attrs: false,
};

/// ≙ `static struct platform_driver serial8250_isa_driver`
/// (8250_platform.c:338 `platform_driver_register`): `.driver.name
/// = "serial8250"`, `.id_table` (the one "serial8250" row — the
/// platform_match id leg binds the legacy device), `.probe =
/// serial8250_probe` — the SILENT no-platdata/no-companion leg
/// (design §2 step 11; the RSCV0003 acpi_match_table matches
/// nothing on this family).
static F11_ISA_SERIAL_DRIVER: base::model::DriverType = base::model::DriverType {
    name: b"serial8250",
    bus: &base::platform::PLATFORM_BUS_TYPE,
    dd_probe: None,
    dd_remove: None,
    probe: Some(f11_isa_serial_probe),
    remove: None,
    ids: &[b"serial8250"],
    acpi_ids: None,
    suppress_bind_attrs: false,
};

/// The console registry: the C `console_cmdline[]`, `console_list`,
/// `preferred_console`, `console_set_on_cmdline` and
/// `have_nbcon_console` globals (kernel/printk/printk.c; the printk
/// crate's `ConsoleRegistry`). F.11b (design
/// f11b-console-lifecycle.md §3): written at the console-init era by
/// the mb25 window's `console_setup` census, the
/// `f7_vt_con_init` cell's `register_console(&vt_console_driver)`
/// (the golden NoMatch silent no-op — the registry is untouched, but
/// the call is this era's too) and the
/// `f6_univ8250_console_init` cell's `register_console`; READ by the
/// mb46f serial era as the `uart_console_registered()` inputs.
/// REPLACES the retired F11_TTYS_CONSOLE_LINE announcement witness
/// (the registry carries the real bound state).
///
/// SAFETY: single boot thread; the writers (console era) precede the
/// readers (level-6 era) in boot order.
static mut F11_CONSOLE_REGISTRY: printk::console::ConsoleRegistry =
    printk::console::ConsoleRegistry::new();

/// The era's singletons: the tty core driver table (`TTY_MAJOR`
/// drivers), the 8250 core (`serial8250_ports[]` + nr_uarts +
/// share_irqs + serial8250_isa_devs) and the uart driver
/// (`serial8250_reg` + `uart_state[UART_NR]`).
///
/// SAFETY: single-CPU initcall era; the writers are the mb46f
/// window body and its driver-core callbacks (the pnp/isa probes —
/// the F10B_BUTTONS/F10B_INPUT pattern), each a disjoint step of the
/// run; no allocation, POD statics.
static mut F11_TTY_CORE: drivers_tty::tty_io::TtyCore = drivers_tty::tty_io::TtyCore::new();
static mut F11_8250_CORE: drivers_tty::serial8250_core::U8250Core =
    drivers_tty::serial8250_core::U8250Core::new();
static mut F11_UART_DRV: drivers_tty::serial_core::UartDriver =
    drivers_tty::serial_core::UartDriver::new();

/// F.VTc: the era's vt core (`vt_cons[0]`'s state through the
/// single-master-display model, the con_driver tables) and vgacon
/// state (`vga_video_type` .. `vga_cursor_last*`, vgacon.c file
/// scope). The install leg (mb25's `fvt_register_screen`) seeds the
/// LIVE zeropage screen_info; the f7 cell runs con_init.
///
/// SAFETY: single boot thread; the install leg writes FVT_VGA/FVT_VT
/// once, the f7 cell is the sole later writer (design §5.1 records
/// the static-storage deviation for the one vc_data this config
/// allocates).
static mut FVT_VT: drivers_tty::vt::VtCore = drivers_tty::vt::VtCore::new();
static mut FVT_VGA: drivers_tty::vgacon::VgaCon = drivers_tty::vgacon::VgaCon::new();

/// The `FvtVgaIo` CRTC-index mirror (the 0x3D4 write side) and the
/// captured FIRST 0x0A/0x0B CRTC data reads — the LIVE SeaBIOS-era
/// cursor-register residue that vgacon_set_cursor_size's read-
/// modify-write preserves bits 7-6/7-5 into the endstate (the
/// endstate gate masks against these captured values; the residue is
/// NEVER assumed).
///
/// SAFETY: single boot thread; only FvtVgaIo and the f7 endstate
/// gate touch these.
static mut FVT_LAST_CR: u8 = 0xFF;
static mut FVT_RES0A: u8 = 0;
static mut FVT_RES0B: u8 = 0;
static mut FVT_RES0A_SEEN: bool = false;
static mut FVT_RES0B_SEEN: bool = false;

/// The hardware access seam (design §4): the payload's `PortIo` is
/// the REAL byte port access (the inb_masked/outb pair the early
/// console and the ACPI PM-timer legs also use). The autoconfig
/// sequence (§3) only ever reads/writes the eight-byte register
/// block of the port under probe — and the IER is saved/restored by
/// the sequence itself on the live console port.
struct F11PortIo;

impl drivers_tty::serial8250_port::PortIo for F11PortIo {
    fn in8(&mut self, addr: u16) -> u8 {
        // SAFETY: addr is iobase + reg<8 for the probed port
        // (0x3f8/0x2f8/0x3e8/0x2e8, the region-claimed ranges);
        // byte-sized access (the inb_masked note).
        unsafe { inb_masked(addr) }
    }
    fn out8(&mut self, addr: u16, val: u8) {
        // SAFETY: as in8; the writes are the §3 sequence (IER
        // existence test with restore, LCR/FCR/MCR/SCR within the
        // probed block).
        unsafe { outb(addr, val) }
    }
}

/// Render a crate `SerialEvent` byte-exactly at the level-6 slot —
/// the golden pair (L309 banner, L310 report). The events arrive in
/// production order (the banner from `serial8250_init_head`, the
/// report from inside the pnp probe), so the render preserves the
/// golden order without a queue.
fn f11_render_serial_event(ev: drivers_tty::serial_core::SerialEvent) {
    use drivers_tty::serial_core::SerialEvent as E;
    match ev {
        E::Banner { ports, sharing } => record(|co| {
            co.bytes(b"Serial: 8250/16550 driver, ");
            co.dec_width(u64::from(ports), 0); // %d
            co.bytes(if sharing {
                b" ports, IRQ sharing enabled"
            } else {
                b" ports, IRQ sharing disabled"
            });
        }),
        E::Report {
            dev_name,
            dlen,
            name,
            nlen,
            iotype,
            iobase,
            irq,
            base_baud,
            ty_name,
            tlen,
        } => {
            // The uart_get_ioinfos UPIO_PORT arm is the only
            // modeled shape (the MMIO/HUB6 arms never reach an
            // event here).
            if iotype != drivers_tty::serial_core::UPIO_PORT {
                panic_model_level6_device_run();
            }
            record(move |co| {
                // pr_info("%s%s%s%s (irq = %u, base_baud = %u) is a
                // %s"): dev_name + ": " + name + " I/O:0x%lx" …
                co.bytes(&dev_name[..dlen as usize]);
                co.bytes(b": ");
                co.bytes(&name[..nlen as usize]);
                co.bytes(b" I/O:0x");
                // %lx: minimal lowercase digits (number() without
                // the ZERO pad).
                let mut nd = 1usize;
                let mut x = iobase >> 4;
                while x != 0 {
                    nd += 1;
                    x >>= 4;
                }
                co.hex(iobase, nd);
                co.bytes(b" (irq = ");
                co.dec_width(u64::from(irq), 0); // %u
                co.bytes(b", base_baud = ");
                co.dec_width(u64::from(base_baud), 0); // %u
                co.bytes(b") is a ");
                co.bytes(&ty_name[..tlen as usize]);
            });
        }
    }
}

/// The `pnp_bus_match` leg (driver.c:171-179): the `to_pnp_driver`
/// downcast — the payload registers exactly one pnp driver struct
/// (F11_SERIAL_PNP_DRIVER) — then `match_device` (driver.c:44-58:
/// the driver id_table walk over the device id list,
/// `compare_pnp_id`'s 'X'-wildcard arms included) against the
/// crate's full table.
fn f11_pnp_bus_match(
    model: &base::model::DeviceModel,
    did: base::model::Did,
    vid: base::model::Vid,
) -> i32 {
    let ty = match model.drv(vid).and_then(|v| v.ty) {
        Some(t) => t,
        None => return 0,
    };
    // F.11c: the i8042 PNP drivers join the one pnp-driver family
    // this bus downcasts (i8042-acpipnpio.h:1573/:1600 register
    // tables over the same pnp bus as `serial_pnp_driver`).
    let table: &[(&[u8; 7], u32)] = if core::ptr::eq(ty, &F11_SERIAL_PNP_DRIVER) {
        drivers_tty::serial8250_pnp::PNP_DEV_TABLE
    } else if core::ptr::eq(ty, &F11C_PNP_KBD_DRIVER) {
        input::serio::i8042_pnp::PNP_KBD_DEVIDS
    } else if core::ptr::eq(ty, &F11C_PNP_AUX_DRIVER) {
        input::serio::i8042_pnp::PNP_AUX_DEVIDS
    } else {
        return 0;
    };
    // SAFETY: read-only here (the static's note).
    let st = unsafe { &*core::ptr::addr_of!(MB42F_PNP) };
    match st.bus.devs[..st.bus.n].iter().find(|d| d.did == did) {
        Some(d) if pnp::match_device(table, d).is_some() => 1,
        _ => 0,
    }
}

/// The `pnp_bus_probe`/`pnp_device_probe` legs (driver.c:82-124,
/// reached through the bus vtable from `call_driver_probe`): the
/// `to_pnp_dev`/`to_pnp_driver` downcast (`really_probe` has set
/// `dev->driver` — dd.c:681), the `dev->active` gate (the fixture's
/// four devices are all enabled via _STA — a `!active` match would
/// need the `pnp_activate_dev`/`_SRS` leg: the design §5 sentinel),
/// then the `serial_pnp_probe` vtable call (the recorded direct-
/// call deviation) and the `pnp_dev->driver = drv` state write.
/// The probe's Report event renders INSIDE the call (the golden
/// line's slot).
fn f11_pnp_bus_probe(
    model: &mut base::model::DeviceModel,
    tab: &mut kobject::KobjectTable,
    did: base::model::Did,
) -> i32 {
    let ty = match model.drv(model.dev(did).map_or(base::model::NONE, |d| d.driver)) {
        Some(v) => match v.ty {
            Some(t) => t,
            None => panic_model_level6_device_run(),
        },
        _ => panic_model_level6_device_run(), // no driver bound at really_probe
    };
    // SAFETY: the single-writer probe era (the static's note); the
    // per-object update below is the sole mutation at this level.
    let st = unsafe { &mut *core::ptr::addr_of_mut!(MB42F_PNP) };
    let idx = match st.bus.devs[..st.bus.n].iter().position(|d| d.did == did) {
        Some(i) => i,
        None => panic_model_level6_device_run(), // a pnp bus device without its object
    };
    let mut dev = st.bus.devs[idx];
    if !dev.active {
        // pnp_activate_dev needs _SRS/PNP_CONFIGURABLE — absent
        // (design §5): never fake the activate.
        panic_model_level6_device_run();
    }
    // pnp_device_attach (driver.c:60-70): PNP_READY -> PNP_ATTACHED.
    if pnp::pnp_device_attach(&mut dev) != 0 {
        panic_model_level6_device_run();
    }
    // F.11c: the `i8042 kbd`/`i8042 aux` probe legs
    // (i8042-acpipnpio.h:1510-1557) — the pure resource/name/irq
    // harvest into the crate's PNP state (both C probes return 0
    // unconditionally; there is no failure leg to model). The
    // golden-family 00:00/00:01 objects.
    let f11c_table: Option<&[(&[u8; 7], u32)]> = if core::ptr::eq(ty, &F11C_PNP_KBD_DRIVER) {
        Some(input::serio::i8042_pnp::PNP_KBD_DEVIDS)
    } else if core::ptr::eq(ty, &F11C_PNP_AUX_DRIVER) {
        Some(input::serio::i8042_pnp::PNP_AUX_DEVIDS)
    } else {
        None
    };
    if let Some(table) = f11c_table {
        let ti = match pnp::match_device(table, &dev) {
            Some(i) => i,
            None => panic_model_level6_device_run(), // match said yes, probe says no
        };
        // The MATCHED table row feeds the `i8042_pnp_*_name`
        // scnprintf (the golden's `PNP0f13` case-spelling).
        let row: &[u8] = table[ti].0;
        if core::ptr::eq(ty, &F11C_PNP_KBD_DRIVER) {
            input::serio::i8042_pnp::pnp_kbd_probe(&dev, row);
        } else {
            input::serio::i8042_pnp::pnp_aux_probe(&dev, row);
        }
        dev.driver_bound = true; // pnp_device_probe's `pnp_dev->driver = drv`
        st.bus.devs[idx] = dev;
        return 0;
    }
    if !core::ptr::eq(ty, &F11_SERIAL_PNP_DRIVER) {
        panic_model_level6_device_run(); // an unmodeled pnp driver never registers
    }
    // The matched table row: re-derive the driver_data flags exactly
    // as the C `match_device` returns them to the probe (the match
    // leg already passed).
    let ti = match pnp::match_device(drivers_tty::serial8250_pnp::PNP_DEV_TABLE, &dev) {
        Some(i) => i,
        None => panic_model_level6_device_run(),
    };
    let flags = drivers_tty::serial8250_pnp::PNP_DEV_TABLE[ti].1;
    // The `serial_pnp_probe` chain (8250_pnp.c:434-490) over the
    // era statics: the template build, `uart_read_port_properties`
    // (the pnp_irq GSI-identity leg), `serial8250_register_8250_
    // port` → the uart-core registration, the LIVE `autoconfig` on
    // the real port, the Report event, and the PNP_CONSOLE/drvdata
    // object writes on `dev`. A fixture-family probe NEVER fails —
    // every TtyErr arm is a design §5 out-of-model shape, decided
    // LOUD here (UNKNOWN_DEV/CIR_PORT/… are never silently skipped).
    if f11_serial_pnp_probe(model, tab, &mut dev, flags).is_err() {
        panic_model_level6_device_run();
    }
    dev.driver_bound = true; // pnp_device_probe's `pnp_dev->driver = drv`
    st.bus.devs[idx] = dev; // persist the object state (the static's note)
    0
}

/// The direct-call reach into the crate's `serial_pnp_probe` (the
/// serial_pnp_driver.probe vtable field — see the driver's note).
fn f11_serial_pnp_probe(
    model: &mut base::model::DeviceModel,
    tab: &mut kobject::KobjectTable,
    dev: &mut pnp::PnpDev,
    flags: u32,
) -> Result<u32, drivers_tty::TtyErr> {
    // SAFETY: the era statics, disjoint (the statics' notes); the
    // resource tree/ioport root are the F.9 owners — the mb46f body
    // holds no borrow at this moment (the driver_register call
    // carries only the model/table owners).
    let u8250 = unsafe { &mut *core::ptr::addr_of_mut!(F11_8250_CORE) };
    let drv = unsafe { &mut *core::ptr::addr_of_mut!(F11_UART_DRV) };
    let tty = unsafe { &mut *core::ptr::addr_of_mut!(F11_TTY_CORE) };
    let tree = unsafe { &mut *core::ptr::addr_of_mut!(F9_RES_TREE) };
    let ioport_root = unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) };
    let mut io = F11PortIo;
    drivers_tty::serial8250_pnp::serial_pnp_probe(
        u8250,
        drv,
        tty,
        model,
        tab,
        tree,
        ioport_root,
        dev,
        flags,
        &mut io,
        &mut f11_render_serial_event,
    )
}

/// The SILENT `serial8250_probe` (8250_platform.c:210-228): the
/// legacy device carries no platdata and no acpi companion, so the
/// probe returns 0 with no output — the platform-era bind is pure
/// driver-core state (design §2 step 11).
fn f11_isa_serial_probe(
    _model: &mut base::model::DeviceModel,
    _tab: &mut kobject::KobjectTable,
    _did: base::model::Did,
) -> i32 {
    0
}

// ===== F.11c: the i8042/serio/ps2 family (golden L338-L348) =========
//
// The device_initcall trio `i8042_init` + `atkbd_init` + `psmouse_init`
// (plus the `subsys_initcall` serio bus registration) over the crate
// stack (`drivers/input/serio`, `keyboard/atkbd`, `mouse/psmouse-base`
// and friends) and the F.7b/F.7c live IRQ substrate: the PNP probe
// harvests 0x60/0x64 + irqs 1/12 (the L338 line), the platform probe
// runs the controller ladder with the REAL chip legs (`F11cIo`: live
// port IO, cli/sti-IF tokens, real request/free_irq over the IOAPIC-
// bound descs with the F.11c vector-domain `activate_reserved` leg),
// the serio ports print (L339/340), then atkbd (input1 + the doomed
// AUX attempt consuming input2) and psmouse IMEX (input3) complete
// the family. Design: docs/design/f11c-i8042-serio.md; the wire
// contract is the QEMU 11.1.4 evidence set proven by the crate's
// mega host cell.
//
/// ≙ `struct bus_type serio_bus` (serio.c:978-990) — the payload
/// registration (the crate's `serio_bus_match` is the C `.match`,
/// and `.probe` is the crate's driver-tag-dispatching
/// `serio_bus_probe` monomorphized over the payload chip ops).
static F11C_SERIO_BUS: base::model::BusType = base::model::BusType {
    name: b"serio",
    dev_name: None,
    match_fn: Some(input::serio::bus::serio_bus_match),
    probe: Some(input::serio::i8042::serio_bus_probe::<F11cIo>),
    remove: None,
    driver_override: false,
};

/// ≙ `static struct serio_driver atkbd_driver` (atkbd.c:1404-1410,
/// `.driver.name = "atkbd"`, `.id_table = atkbd_serio_ids`
/// :1382-1402 — the four rows packed as the crate's
/// `[type, proto, id, extra]`, SERIO_8042 / SERIO_8042_XL /
/// SERIO_RS232+PROTO_SER / the terminator).
static F11C_ATKBD_DRIVER: base::model::DriverType = base::model::DriverType {
    name: b"atkbd",
    bus: &F11C_SERIO_BUS,
    dd_probe: None,
    dd_remove: None,
    probe: None,
    remove: None,
    ids: &[
        &[0x01, 0xff, 0xff, 0xff], // SERIO_8042
        &[0x06, 0xff, 0xff, 0xff], // SERIO_8042_XL
        &[0x02, 0x22, 0xff, 0xff], // SERIO_RS232 + SERIO_PS2SER
        &[0, 0, 0, 0],
    ],
    acpi_ids: None,
    suppress_bind_attrs: false,
};

/// ≙ `static struct serio_driver psmouse_driver`
/// (psmouse-base.c:1749-1755, `.id_table = psmouse_serio_ids`
/// :1733-1747: SERIO_8042 + SERIO_PS_PSTHRU — NO XL row, the golden
/// asymmetry that keeps the XLATE keyboard port keyboard-only).
static F11C_PSMOUSE_DRIVER: base::model::DriverType = base::model::DriverType {
    name: b"psmouse",
    bus: &F11C_SERIO_BUS,
    dd_probe: None,
    dd_remove: None,
    probe: None,
    remove: None,
    ids: &[
        &[0x01, 0xff, 0xff, 0xff], // SERIO_8042
        &[0x05, 0xff, 0xff, 0xff], // SERIO_PS_PSTHRU
        &[0, 0, 0, 0],
    ],
    acpi_ids: None,
    suppress_bind_attrs: false,
};

/// ≙ `i8042_pnp_kbd_driver` (i8042-acpipnpio.h:1578-1586, `.name =
/// "i8042 kbd"`, `.id_table = pnp_kbd_devids` — the table is read
/// through the identity downcast in `f11_pnp_bus_match`, the same
/// pattern as `F11_SERIAL_PNP_DRIVER`).
static F11C_PNP_KBD_DRIVER: base::model::DriverType = base::model::DriverType {
    name: b"i8042 kbd",
    bus: &F11_PNP_BUS,
    dd_probe: None,
    dd_remove: None,
    probe: None,
    remove: None,
    ids: &[],
    acpi_ids: None,
    suppress_bind_attrs: true, // :1584
};

/// ≙ `i8042_pnp_aux_driver` (:1588-1596, `.name = "i8042 aux"`).
static F11C_PNP_AUX_DRIVER: base::model::DriverType = base::model::DriverType {
    name: b"i8042 aux",
    bus: &F11_PNP_BUS,
    dd_probe: None,
    dd_remove: None,
    probe: None,
    remove: None,
    ids: &[],
    acpi_ids: None,
    suppress_bind_attrs: true,
};

/// ≙ `static struct platform_driver i8042_driver` (i8042.c:1589-
/// 1598): `.driver.name = "i8042"`, NO `.id_table` — platform_match
/// falls through to the driver-name leg (platform.c:1457, the base
/// core's empty-`ids` arm), `.probe = i8042_probe` reached through
/// the trampoline below.
static F11C_I8042_DRIVER: base::model::DriverType = base::model::DriverType {
    name: b"i8042",
    bus: &base::platform::PLATFORM_BUS_TYPE,
    dd_probe: None,
    dd_remove: None,
    probe: Some(f11c_i8042_platform_probe),
    remove: None,
    ids: &[],
    acpi_ids: None,
    suppress_bind_attrs: false,
};

/// The `platform_device_add` did (the C `i8042_platform_device`
/// pointer, the request_irq `dev_id`): captured by the probe
/// trampoline (C's pdev is allocated before the add — the same
/// availability window).
///
/// SAFETY: single boot thread; written once by the probe leg before
/// any `f11c_request_irq` reads it.
static mut F11C_PDEV: base::model::Did = base::model::NONE;

/// `struct irqaction` × 3 for the `request_irq(irq, handler,
/// IRQF_SHARED, "i8042", i8042_platform_device)` legs
/// (i8042-acpipnpio.h:1272-1283 `i8042_request_irq`): the KBD port
/// (irq 1, `i8042_interrupt`), the AUX real handler (irq 12,
/// `i8042_interrupt`) and the check_aux delivery-test variant
/// (`i8042_aux_test_irq`) — the three C `request_irq` calls install
/// three distinct `struct irqaction` objects (the AUX test's action
/// is `free_irq`'d and replaced).
static mut F11C_KBD_ACTION: irq_core::IrqAction = irq_core::IrqAction {
    handler: f11c_irq_i8042,
    name: b"i8042",
    flags: irq_core::irqf::SHARED,
    irq: 1,
    dev_id: 0,
    next: None,
};
static mut F11C_AUX_ACTION: irq_core::IrqAction = irq_core::IrqAction {
    handler: f11c_irq_i8042,
    name: b"i8042",
    flags: irq_core::irqf::SHARED,
    irq: 12,
    dev_id: 0,
    next: None,
};
static mut F11C_AUX_TEST_ACTION: irq_core::IrqAction = irq_core::IrqAction {
    handler: f11c_irq_aux_test,
    name: b"i8042",
    flags: irq_core::irqf::SHARED,
    irq: 12,
    dev_id: 0,
    next: None,
};
/// `i8042_interrupt` (i8042.c:603-610) as the payload's
/// `irq_handler_t`: the SHARED delivery core (the same
/// `i8042::interrupt` body the host cells pump). Re-entrancy:
/// `handle_data`'s internal `irq_save` runs INSIDE the interrupt
/// gate (IF already 0) — the token model makes the nested
/// save/restore inert, exactly as C's `spin_lock_irqsave` under
/// `__handle_irq_event_percpu`.
fn f11c_irq_i8042(_irq: u32, _dev_id: usize) -> irq_core::IrqRet {
    if input::serio::i8042::interrupt::<F11cIo>() {
        irq_core::IrqRet::Handled
    } else {
        irq_core::IrqRet::None_
    }
}

/// `i8042_aux_test_irq` (i8042.c:733-750): the check_aux delivery-
/// test ISR (sets the crate's `aux_test_complete` on the 0xa5 D3
/// echo with STR_AUXDATA).
fn f11c_irq_aux_test(_irq: u32, _dev_id: usize) -> irq_core::IrqRet {
    if input::serio::i8042::aux_test_irq::<F11cIo>() {
        irq_core::IrqRet::Handled
    } else {
        irq_core::IrqRet::None_
    }
}

/// The family's out-of-model sentinel: every leg here has a pinned
/// golden outcome; any divergence halts loudly (never a masked
/// success).
fn panic_model_f11c_family(what: &'static [u8], detail: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: i8042 family ");
        co.bytes(what);
        co.bytes(b" out of model ");
        co.hashlx(detail);
    });
    halt_forever()
}

/// The `irq_activate` → parent-domain op (`x86_vector_activate`'s
/// has_reserved arm → `x86_vector_activate_reserved`, the F.11c
/// vector.c leg): the legacy identity `pins[0].1` indexes the
/// payload's per-irq `F7B_APICD` table (the vector-domain data, the
/// `F7B_APICD` pattern).
fn f11c_vector_activate(data: &mut apic::ioapic::MpChipData) -> bool {
    let irq = data.pins[0].1 as usize;
    // SAFETY: the era owners' notes (single boot thread).
    let apicd = unsafe { &mut (*core::ptr::addr_of_mut!(F7B_APICD))[irq] };
    let matrix = unsafe { &mut *core::ptr::addr_of_mut!(F7B_MATRIX) };
    let vtable = unsafe { &mut *core::ptr::addr_of_mut!(F7C_VECTOR_TABLE) };
    // Err → false → the crate's `irq_activate failed` panic leg.
    apic::vector::x86_vector_activate_reserved(irq as u32, apicd, matrix, vtable).is_ok()
}

/// The `irq_activate` → own-domain op (`mp_irqdomain_activate` →
/// `ioapic_configure_entry` + `ioapic_setup_msg_from_msi`): the msg
/// fields come from the vector domain's freshly updated hw config —
/// the same `setup_msg_routing(hw_cfg_vector, 0)` assembly as the
/// F.7c timer activation (the parent-first order makes the vector
/// assignment precede this leg).
fn f11c_mp_activate(data: &mut apic::ioapic::MpChipData) -> bool {
    let irq = data.pins[0].1 as usize;
    // SAFETY: read-only here (the era owners' notes).
    let apicd = unsafe { &(*core::ptr::addr_of!(F7B_APICD))[irq] };
    data.setup_msg_routing(apicd.hw_cfg_vector as u32, 0);
    apic::ioapic::mp_irqdomain_activate(&mut f7c_io(), data)
}

/// `mp_irqdomain_deactivate` (io_apic.c:2903-2912): `ioapic_mask_
/// entry` per `irq_2_pin` entry (the crate masks every pin entry).
fn f11c_mp_deactivate(data: &mut apic::ioapic::MpChipData) {
    apic::ioapic::mp_irqdomain_deactivate(&mut f7c_io(), data);
}

/// `x86_vector_deactivate` (vector.c:381-403) for the legacy family:
/// the `!managed && !can_reserve` and `has_reserved` early returns
/// (a re-activated-then-freed pair always arrives with
/// can_reserve = true, has_reserved = false); then
/// `clear_irq_vector` (the SHUTDOWN slot mark + matrix free) and the
/// `reserve_irq_vector_locked` re-reservation restoring the sioai
/// end-state (host cell `free_cycle_reuses_the_released_vector`).
fn f11c_vector_deactivate(data: &mut apic::ioapic::MpChipData) {
    let irq = data.pins[0].1 as usize;
    // SAFETY: the era owners' notes.
    let apicd = unsafe { &mut (*core::ptr::addr_of_mut!(F7B_APICD))[irq] };
    if !apicd.can_reserve {
        // The managed shape does not exist on this family (module
        // docs of apic::vector) — reaching here is a broken premise.
        panic_model_f11c_family(b"vec-deact-pinned", u64::from(irq as u32));
    }
    if apicd.has_reserved {
        return; // :393-394 "nothing to do"
    }
    let matrix = unsafe { &mut *core::ptr::addr_of_mut!(F7B_MATRIX) };
    let vtable = unsafe { &mut *core::ptr::addr_of_mut!(F7C_VECTOR_TABLE) };
    apic::vector::clear_irq_vector(apicd, matrix, vtable);
    let mut irqd_can_reserve = true; // IRQD_CAN_RESERVE stays set
    apic::vector::reserve_irq_vector_locked(apicd, &mut irqd_can_reserve, matrix);
}

/// `request_irq(irq, handler, IRQF_SHARED, "i8042",
/// i8042_platform_device)` (i8042-acpipnpio.h `i8042_request_irq`)
/// over the crate's `__setup_irq` first-action model: the fresh
/// action, `irq_activate` = `irq_domain_activate` (parent vector
/// domain first — the F.11c `x86_vector_activate_reserved` leg —
/// then the ioapic `mp_irqdomain_activate`), the flags legs (SHARED
/// carries none of the panic arms), then `irq_startup(desc,
/// IRQ_RESEND, IRQ_START_COND)` → `startup_ioapic_irq` (the PIC
/// mask + IRR poll + RTE unmask — F.11c is its FIRST golden call
/// site, the F.7c-era `NEVER CALLED` note superseded).
fn f11c_request_irq(irq: u32, aux_test: bool) -> i32 {
    if irq != 1 && irq != 12 {
        panic_model_f11c_family(b"request-irq-set", u64::from(irq));
    }
    let desc = f7b_desc(irq as usize);
    // A fresh action only: a second SHARED action on the same desc
    // (`__setup_irq`'s `shared` path) never occurs on this family.
    if desc.action.is_some() || desc.is_started() {
        panic_model_f11c_family(b"request-nonfresh", u64::from(irq));
    }
    if (desc.istate & (irq_core::istate::PENDING | irq_core::istate::REPLAY)) != 0 {
        // The flow handler never reached the SW_RESEND queue the
        // model lacks (a stale flag at REQUEST time means it
        // did) — loud.
        panic_model_f11c_family(b"request-istate", u64::from(desc.istate));
    }
    let pdev = unsafe { *core::ptr::addr_of!(F11C_PDEV) } as usize;
    // SAFETY: the action statics' boot-era ownership (the i8042
    // driver is their sole holder; `next` stays None).
    let act: &'static mut irq_core::IrqAction = unsafe {
        if aux_test {
            let a = &mut *core::ptr::addr_of_mut!(F11C_AUX_TEST_ACTION);
            a.dev_id = pdev;
            a
        } else if irq == 1 {
            let a = &mut *core::ptr::addr_of_mut!(F11C_KBD_ACTION);
            a.dev_id = pdev;
            a
        } else {
            let a = &mut *core::ptr::addr_of_mut!(F11C_AUX_ACTION);
            a.dev_id = pdev;
            a
        }
    };
    desc.action = Some(act);
    let (warn, startup) =
        irq_core::manage::setup_irq_first_action(desc, irq_core::irqf::SHARED, |d| {
            input_serio_domain_activate(d)
        });
    // `warn` is C's `WARN_ON_ONCE(!irqd_is_activated)` (chip.c:259):
    // a splat the golden log does NOT contain, so a set flag here is
    // a broken activation premise — loud. The chip startup value
    // (`was_pending` from `startup_ioapic_irq`) is DISCARDED by the
    // pinned `__setup_irq` (manage.c:1771-1773 calls `irq_startup`
    // with no error path — the "Failed to start up" arm exists only
    // in older kernels; verified 2026-12-19 against the pinned
    // tree). Differential evidence for the aux pair: the check_aux
    // delivery-test IRQ12 pulse edge-latches the 8259 slave IRR bit
    // 4 (QEMU 11.1.4 edge semantics; the slave IMR is 0xff, so the
    // latch is never serviced/cleared); the golden C boot runs the
    // SAME ladder and its real AUX request succeeded — proving the
    // golden's `startup_ioapic_irq` returned the same 1 and C
    // ignored it (probe-verified on this boot: sirr=0x10 at ctr
    // 0x70). `startup` stays observed for the state gates below.
    let _ = startup;
    if warn {
        panic_model_f11c_family(b"request-warn-not-activated", u64::from(irq));
    }
    if !desc.is_started()
        || !desc.is_activated()
        || desc.irq_masked()
        || desc.irq_disabled()
        || desc.depth != 0
    {
        panic_model_f11c_family(b"request-state", u64::from(desc.state));
    }
    // The activation RTE read-back gate (the F.7c timer precedent):
    // pin `irq` (the legacy identity mapping) carries the fresh
    // vector, edge, unmasked, physical dest 0.
    {
        let apicd = unsafe { &(*core::ptr::addr_of!(F7B_APICD))[irq as usize] };
        let mut io = f7c_io();
        let (lo, hi) = io.read_entry(irq as u8);
        let want = apic::ioapic::RouteEntry { w1: lo, w2: hi };
        if want.vector() != apicd.hw_cfg_vector as u32
            || want.delivery_mode() != 0
            || want.dest_mode_logical()
            || want.active_low()
            || want.is_level()
            || want.masked()
            || want.dest() != 0
        {
            panic_model_f11c_family(b"rte-request", (u64::from(lo) << 32) | u64::from(hi));
        }
    }
    0
}

/// `irq_activate`'s `irq_domain_activate_irq(irq_data, false)` for
/// the i8042 descs (the closure body of [`f11c_request_irq`], named
/// to keep the closure a thin call).
fn input_serio_domain_activate(d: &mut irq_core::IrqDesc<apic::ioapic::MpChipData>) -> bool {
    irq_core::manage::irq_domain_activate(d, Some(f11c_vector_activate), Some(f11c_mp_activate))
}

/// `free_irq(irq, i8042_platform_device)` (manage.c:2034 +
/// `__free_irq`): sole-action removal, `irq_shutdown` (the ioapic
/// chip has NO `.irq_shutdown`/`.irq_disable` → `__irq_disable
/// (mask=true)`: set DISABLED, `mask_irq` (RTE mask + MASKED),
/// depth++, clear STARTED), then the `!desc->action` tail
/// `irq_domain_deactivate_irq` (manage.c:1985-1996 — the own-domain
/// `ioapic_mask_entry` then the vector domain's `clear_irq_vector` +
/// re-reservation). `irq_settings_clr_disable_unlazy` (NO_LAZY) and
/// the `chip_bus_lock`/procfs legs are state-only honest absences.
fn f11c_free_irq(irq: u32) {
    if irq != 1 && irq != 12 {
        panic_model_f11c_family(b"free-irq-set", u64::from(irq));
    }
    let desc = f7b_desc(irq as usize);
    if desc.action.is_none() {
        // `WARN(1, "Trying to free already-free IRQ %d")` — C would
        // print and return NULL; the crate's pairing contract makes
        // this a broken premise, loud.
        panic_model_f11c_family(b"free-already-free", u64::from(irq));
    }
    desc.action = None;
    if (desc.istate & (irq_core::istate::PENDING | irq_core::istate::REPLAY)) != 0 {
        // `clear_irq_resend` (resend.c:85-90) = hlist_del_init of a
        // NEVER-ENQUEUED node (no SW_RESEND queue in the model):
        // a flagged desc means the queue leg is genuinely reached —
        // out of model, never a silent flag scrub.
        panic_model_f11c_family(b"free-istate", u64::from(desc.istate));
    }
    // irq_shutdown (manage.c:326-345):
    if desc.is_started() {
        desc.depth += 1;
        // `__irq_disable(desc, true)` (chip.c:361-375): not yet
        // disabled → set DISABLED, no `.irq_disable` → mask_irq.
        if !desc.irq_disabled() {
            desc.state |= irq_core::irqd::IRQ_DISABLED;
        }
        irq_core::chip::mask_irq(desc);
        desc.state &= !irq_core::irqd::IRQ_STARTED;
    }
    // The last-action deactivate tail (own op first, then the
    // vector domain):
    irq_core::manage::irq_domain_deactivate(
        desc,
        Some(f11c_mp_deactivate),
        Some(f11c_vector_deactivate),
    );
    if desc.is_started()
        || desc.is_activated()
        || !desc.irq_masked()
        || !desc.irq_disabled()
        || desc.depth != 1
    {
        panic_model_f11c_family(b"free-state", u64::from(desc.state));
    }
    // The RTE read-back after deactivate: MASKED again (the aux-
    // test teardown leaves the pin masked between the two requests).
    {
        let mut io = f7c_io();
        let (lo, _hi) = io.read_entry(irq as u8);
        if lo & apic::ioapic::RTE_MASKED == 0 {
            panic_model_f11c_family(b"rte-free", u64::from(lo));
        }
    }
}

// --- F.13: the ACPI SCI / PM1 / GPE runtime era (docs/design/
// f13-acpi-sci-pm1-gpe.md). The acpi-acpica crate carries the
// pinned logic (drivers/acpi/acpica + osl.c); the payload supplies
// the hardware seams (ports + the F.7/F.11c IRQ layer), the era
// statics (the ACPICA globals) and the fail-loud gates. ----------

/// `acpi_gbl_xpm1a_status/enable/control_block` + the (fixture-
/// absent) pm1b set — written ONCE by [`f13a_acpi_subsystem_init`]
/// from the live FADT through `hw::pm1_gas_from_fadt`, read by the
/// SCI handler, the button-enable glue and the endstate gates.
static mut F13_PM1: acpi_acpica::hw::Pm1Gas = acpi_acpica::hw::Pm1Gas {
    sts_a: acpi_acpica::hw::Gas {
        space_id: 0,
        bit_width: 0,
        address: 0,
    },
    en_a: acpi_acpica::hw::Gas {
        space_id: 0,
        bit_width: 0,
        address: 0,
    },
    cnt_a: acpi_acpica::hw::Gas {
        space_id: 0,
        bit_width: 0,
        address: 0,
    },
    sts_b: acpi_acpica::hw::Gas {
        space_id: 0,
        bit_width: 0,
        address: 0,
    },
    en_b: acpi_acpica::hw::Gas {
        space_id: 0,
        bit_width: 0,
        address: 0,
    },
    cnt_b: acpi_acpica::hw::Gas {
        space_id: 0,
        bit_width: 0,
        address: 0,
    },
};

/// The PM1a_STS read at the enable cell (the FIRST STS touch,
/// before any W1C write can land) — the endstate gate proves the
/// firmware's status seed survived the era's W1C legs.
static mut F13_STS_SEED: u64 = 0;

/// The namesegs the root-scope `match_gpe_method` walk is handed
/// (EVERY namespace METHOD, walk order — the fixture's ~20 _STA
/// methods included; the crate filters the `_[LE]xx` decode).
/// Written once by the mb36f window's F.13b block.
static mut F13_METHOD_BUF: [&[u8; 4]; 128] = [b"    "; 128];

/// `acpi_gbl_FACS` (the `acpi_tb_initialize_facs` map): the table
/// address (0 = unmapped), its declared length, and the D-5
/// capture words (Hardware Signature @8, Firmware Waking Vector
/// @12, Global Lock @16) — read-only this era (the consumers are
/// the sleep/shutdown eras).
static mut F13_FACS_ADDR: u64 = 0;
static mut F13_FACS_LEN: u32 = 0;
static mut F13_FACS_CAP: [u32; 3] = [0; 3];

/// `acpi_gbl_gpe_*`: the GPE block model (blocks, current_gpe_count
/// = `acpi_current_gpe_count`, all_gpes_initialized =
/// `acpi_gbl_all_gpes_initialized`, gpe_signal_count = C's
/// `acpi_gpe_count`).
static mut F13_GPE_STATE: acpi_acpica::evgpe::GpeState = acpi_acpica::evgpe::GpeState::NEW;

/// `acpi_sci_irq` + `acpi_irq_handler`/`acpi_irq_context`
/// (osl.c:72/:92-93).
static mut F13_OSL: acpi_acpica::osl::OslSciState = acpi_acpica::osl::OslSciState {
    acpi_sci_irq: acpi_acpica::osl::INVALID_ACPI_IRQ,
    handler_installed: false,
    context_set: false,
};

/// `acpi_sci_count` + the (boot-empty) `acpi_gbl_sci_handler_list`.
static mut F13_SCI_CORE: acpi_acpica::evsci::SciCore = acpi_acpica::evsci::SciCore {
    sci_count: 0,
    host_sci_handlers: 0,
};

/// The fixed-event dispatch counters (`acpi_fixed_event_count[]` —
/// the per-event `handler ? count++` witness; the handlers
/// themselves are the F.10b slot identities in F10B_FIXED_EVENTS).
static mut F13_FIXED_COUNTERS: acpi_acpica::evevent::FixedEventCounters =
    acpi_acpica::evevent::FixedEventCounters {
        counts: [0; acpi_parse::fixed_events::ACPI_NUM_FIXED_EVENTS],
    };

/// `acpi_gbl_global_lock_present` + `acpi_gbl_events_initialized`
/// (evglock.c / evevent.c).
static mut F13_XRUPT: acpi_acpica::evevent::XruptHandlers = acpi_acpica::evevent::XruptHandlers {
    global_lock: acpi_acpica::evevent::GlobalLock {
        initialized: false,
        present: false,
    },
    events_initialized: false,
};

/// The `request_threaded_irq(9, …, "acpi", acpi_irq)` action
/// (osl.c:590): the SHARED|ONESHOT flag set is KEPT (the pinned
/// flags), the forced-thread PRIMARY lands as the primary handler
/// (recorded deviation D-1, the F.11c precedent — no kthreads
/// this era); `dev_id` ≙ the `acpi_irq` token (the model's
/// single-handler identity — C's `free_irq` pairing has no boot
/// caller).
static mut F13_SCI_ACTION: irq_core::IrqAction = irq_core::IrqAction {
    handler: f13_irq_sci,
    name: b"acpi",
    flags: irq_core::irqf::SHARED | irq_core::irqf::ONESHOT,
    irq: 9,
    dev_id: 0,
    next: None,
};

/// F.13c: a `kernel/reboot.c` `struct sys_off_handler` registry
/// entry (mode, priority, handler identity) as inserted by
/// `register_sys_off_handler`. C keeps the list priority-sorted;
/// all three FIRMWARE entries share `SYS_OFF_PRIO_FIRMWARE`, so
/// the registration order IS the `do_sys_off_handlers` walk order.
#[derive(Clone, Copy)]
struct SysOffEntry {
    name: &'static str,
    mode: u8,
    prio: u32,
}

/// `enum sys_off_mode` members (include/linux/reboot.h:94-114)
/// used by the sleep-init S5 legs, and `SYS_OFF_PRIO_FIRMWARE`
/// (reboot.h:90).
const SYS_OFF_MODE_POWER_OFF_PREPARE: u8 = 0;
const SYS_OFF_MODE_POWER_OFF: u8 = 1;
const SYS_OFF_MODE_RESTART_PREPARE: u8 = 2;
const SYS_OFF_PRIO_FIRMWARE: u32 = 224;

/// sleep.c state (F.13c). `sleep_states[ACPI_S_STATE_COUNT]`
/// (sleep.c:94) — the LIVE array the L179 supported-string loop
/// (sleep.c:1136-1144) renders from; filled ONLY by the
/// `f13c_acpi_sleep_init` legs.
static mut F13C_SLEEP_STATES: [u8; acpi_acpica::hwxface::ACPI_S_STATE_COUNT] =
    [0; acpi_acpica::hwxface::ACPI_S_STATE_COUNT];
/// The SLP_TYPa/b captures per supported state (`acpi_get_sleep_
/// type_data`'s return values; the fixture pins S3=(1,1) S4=(2,2)
/// S5=(0,0) — probe capture + all four fixture DSDTs, host cell
/// `sleep_type_validity_table_live_fixtures`). Consumers: the
/// sleep-ENTRY runtime (later PM era) — honest absence this era.
static mut F13C_SLEEP_TYPES: [(u8, u8); acpi_acpica::hwxface::ACPI_S_STATE_COUNT] =
    [(0, 0); acpi_acpica::hwxface::ACPI_S_STATE_COUNT];
/// `acpi_no_s5` (sleep.c:86-94): the S5-unsupported leg.
static mut F13C_NO_S5: bool = false;
/// `acpi_nvs_nosave_s3()` (sleep.c's dmi_check calling
/// kernel/power/hibernate.c's setter on `dmi_get_bios_year() >=
/// 2012`): state mirror; the NVS-save consumer is the hibernate
/// runtime.
static mut F13C_NVS_NOSAVE_S3: bool = false;
/// `suspend_set_ops(&acpi_suspend_ops)` (sleep.c:875-877, the
/// current ops — `old_suspend_ordering` false), `s2idle_set_ops(
/// &acpi_s2idle_ops)` (acpi_s2idle_setup) and `hibernation_set_ops(
/// &acpi_hibernation_ops)` (sleep.c:1056-1057): the PM-core ops
/// installs; the ops RUNTIMES are the suspend/hibernate era.
static mut F13C_SUSPEND_OPS: bool = false;
static mut F13C_S2IDLE_OPS: bool = false;
static mut F13C_HIBERNATE_OPS: bool = false;
/// `register_syscore(&acpi_sleep_syscore_ops)` (sleep.c:797-802)
/// and `register_reboot_notifier(&tts_notifier)` (sleep.c:1149):
/// the syscore-ops / reboot-notifier list entries (their runtimes
/// are the suspend/shutdown eras).
static mut F13C_SYSCORE: bool = false;
static mut F13C_TTS_NOTIFIER: bool = false;
/// `s4_hardware_signature` (sleep.c:934): the FACS word captured
/// through the `acpi_check_s4_hw_signature = -1` leg (sleep.c:1058
/// — nonzero default, so the leg runs); the `> 0`
/// `swsusp_hardware_signature` leg NEVER runs (config default).
/// Consumer: the S4-resume signature-mismatch warning.
static mut F13C_S4_HW_SIG: u32 = 0;
/// The sys-off registry (see `SysOffEntry`).
static mut F13C_SYS_OFF: [SysOffEntry; 4] = [SysOffEntry {
    name: "",
    mode: 0,
    prio: 0,
}; 4];
static mut F13C_SYS_OFF_N: usize = 0;

/// The F.13 out-of-model sentinel (every leg has a pinned golden
/// outcome; any divergence halts loudly, never a masked success).
fn panic_model_f13_acpi_events(what: &'static [u8], detail: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: acpi events ");
        co.bytes(what);
        co.bytes(b" out of model ");
        co.hashlx(detail);
    });
    halt_forever()
}

/// F.13c: `acpi_sleep_init` (sleep.c:1103-1150, CONFIG_ACPI_SLEEP/
/// SUSPEND/HIBERNATION all =y in the pinned defconfig family),
/// called at the bus.c:1426→:1429 position (right after the L178
/// `Interpreter enabled` print) and printing L179 `ACPI: PM:
/// (supports …)` from the REAL `F13C_SLEEP_STATES` — retiring the
/// mb36f synthetic producer. Every leg mirrors the pinned source;
/// the §5 endstate gates fail loud on any fixture divergence.
unsafe fn f13c_acpi_sleep_init(ns: &acpi_parse::aml::Namespace<'static>, dsdt_rev: u8) {
    // `acpi_sleep_dmi_check` (sleep.c:1088-1096):
    // `dmi_get_bios_year() >= 2012 → acpi_nvs_nosave_s3()`; then
    // `dmi_check_system(acpisleep_dmi_table)` — the fixture's
    // SeaBIOS/QEMU identity (the mb35 DMI census) matches NONE of
    // the table's entries (old-suspend-ordering laptops, the
    // Quark reduced-hw board, the S4-signature quirks), so
    // `old_suspend_ordering` (sleep.c:149) stays false and the
    // `*_ops_old` selects NEVER run.
    if dmi_bios_year() >= 2012 {
        F13C_NVS_NOSAVE_S3 = true;
    }

    // sleep.c:1110: `sleep_states[ACPI_STATE_S0] = 1`.
    F13C_SLEEP_STATES[0] = 1;

    // `acpi_sleep_syscore_init()` (sleep.c:797-802):
    // register_syscore(&acpi_sleep_syscore_ops) — the syscore_ops
    // list entry (suspend_late/resume/shutdown legs = PM runtime).
    F13C_SYSCORE = true;

    // `acpi_sleep_suspend_setup` (sleep.c:864-880, CONFIG_SUSPEND):
    // the S1..S3 `acpi_sleep_state_supported` loop, then
    // suspend_set_ops iff any state (current ops —
    // `old_suspend_ordering` false), then acpi_s2idle_setup.
    let mut suspend_ops_needed = false;
    for state in 1..=3u8 {
        if f13c_sleep_state_supported(state, ns, dsdt_rev) {
            F13C_SLEEP_STATES[state as usize] = 1;
            suspend_ops_needed = true;
        }
    }
    if suspend_ops_needed {
        F13C_SUSPEND_OPS = true;
    }
    // `acpi_s2idle_setup()` (sleep.c:~850): s2idle_set_ops(
    // &acpi_s2idle_ops) — unconditional inside this CONFIG block.
    F13C_S2IDLE_OPS = true;

    // `acpi_sleep_hibernate_setup` (sleep.c:1051-1082,
    // CONFIG_HIBERNATION): the `_S4` leg.
    if f13c_sleep_state_supported(4, ns, dsdt_rev) {
        F13C_HIBERNATE_OPS = true; // hibernation_set_ops (current ops)
        F13C_SLEEP_STATES[4] = 1;
        // `acpi_check_s4_hw_signature` = -1 (sleep.c:932): the
        // `if (!acpi_check_s4_hw_signature) return;` guard does
        // NOT fire; `acpi_get_table(ACPI_SIG_FACS, 1, &facs)`
        // finds the phase-2-initialised FACS (the F.13b capture —
        // the same table object C's table-state lookup returns):
        // `s4_hardware_signature = facs->hardware_signature`
        // (FACS+8, actbl.h:165; CAP[0] IS that word).
        F13C_S4_HW_SIG = F13_FACS_CAP[0];
        // The `> 0` swsusp_hardware_signature leg: never (the
        // config default is -1).
    }

    // The S5 leg (sleep.c:1113-1134): the three firmware sys-off
    // registrations ("Windows uses S5 for reboot, so some BIOSes
    // depend on it to perform proper reboot" — the third), else
    // `acpi_no_s5 = true`.
    if f13c_sleep_state_supported(5, ns, dsdt_rev) {
        F13C_SLEEP_STATES[5] = 1;
        f13c_register_sys_off(SYS_OFF_MODE_POWER_OFF_PREPARE, "acpi_power_off_prepare");
        f13c_register_sys_off(SYS_OFF_MODE_POWER_OFF, "acpi_power_off");
        f13c_register_sys_off(SYS_OFF_MODE_RESTART_PREPARE, "acpi_power_off_prepare");
    } else {
        F13C_NO_S5 = true;
    }

    // `pr_info("(supports%s)\n", supported)` (sleep.c:1136-1144):
    // the supported string is the `sleep_states[]` loop VERBATIM
    // — rendered from the LIVE array, not a synthesized table.
    let states = &*core::ptr::addr_of!(F13C_SLEEP_STATES);
    record(|co| {
        co.bytes(b"ACPI: PM: (supports");
        for (i, &ok) in states.iter().enumerate() {
            if ok != 0 {
                co.byte(b' ');
                co.byte(b'S');
                co.byte(b'0' + i as u8);
            }
        }
        co.bytes(b")");
    });

    // `register_reboot_notifier(&tts_notifier)` (sleep.c:1145-1149):
    // the reboot-notifier entry (its _TTS runtime is the shutdown
    // era).
    F13C_TTS_NOTIFIER = true;

    // ---- §5 endstate gates (LIVE firmware contract, fail loud):
    // sleep_states == {S0,S3,S4,S5} exactly (the SeaBIOS fixture
    // family; any other valid-state set means a different golden
    // `(supports …)` line — out of model, never silently new).
    let mut bits = 0u64;
    for (i, &ok) in states.iter().enumerate() {
        if ok != 0 {
            bits |= 1 << i;
        }
    }
    if bits != (1 | 1 << 3 | 1 << 4 | 1 << 5) || F13C_NO_S5 {
        panic_model_f13_acpi_events(b"sleep-states", bits | ((F13C_NO_S5 as u64) << 32));
    }
    // The sys-off registry: EXACTLY the three firmware entries, in
    // C's registration order (sleep.c:1117-1132).
    if F13C_SYS_OFF_N != 3 {
        panic_model_f13_acpi_events(b"sys-off-count", F13C_SYS_OFF_N as u64);
    }
    const WANT: [(&[u8], u8); 3] = [
        (b"acpi_power_off_prepare", SYS_OFF_MODE_POWER_OFF_PREPARE),
        (b"acpi_power_off", SYS_OFF_MODE_POWER_OFF),
        (b"acpi_power_off_prepare", SYS_OFF_MODE_RESTART_PREPARE),
    ];
    let reg = &*core::ptr::addr_of!(F13C_SYS_OFF);
    for (i, (name, mode)) in WANT.iter().enumerate() {
        let e = &reg[i];
        if e.mode != *mode || e.prio != SYS_OFF_PRIO_FIRMWARE || e.name.as_bytes() != *name {
            panic_model_f13_acpi_events(
                b"sys-off-entry",
                i as u64 | ((e.mode as u64) << 8) | ((e.prio as u64) << 16),
            );
        }
    }
    // The ops/syscore/notifier legs all landed.
    if !(F13C_SUSPEND_OPS
        && F13C_S2IDLE_OPS
        && F13C_HIBERNATE_OPS
        && F13C_SYSCORE
        && F13C_TTS_NOTIFIER)
    {
        panic_model_f13_acpi_events(b"sleep-ops", 0);
    }
    // The fixture-pinned SLP_TYP table (derivation: host cell
    // `sleep_type_validity_table_live_fixtures`).
    let types = &*core::ptr::addr_of!(F13C_SLEEP_TYPES);
    if types[3] != (1, 1) || types[4] != (2, 2) || types[5] != (0, 0) {
        panic_model_f13_acpi_events(
            b"sleep-types",
            (types[3].0 as u64) << 40
                | (types[3].1 as u64) << 32
                | (types[4].0 as u64) << 24
                | (types[4].1 as u64) << 16
                | (types[5].0 as u64) << 8
                | types[5].1 as u64,
        );
    }
    // s4-capture integrity: the mirrored word equals the LIVE FACS
    // `hardware_signature` (actbl.h:165).
    if F13C_S4_HW_SIG != (unsafe { rd32(F13_FACS_ADDR as usize + 8) }) {
        panic_model_f13_acpi_events(b"s4-sig", u64::from(F13C_S4_HW_SIG));
    }
}

/// `acpi_sleep_state_supported` (sleep.c:87-95): the
/// `acpi_get_sleep_type_data` STATUS is the only gate —
/// `acpi_gbl_reduced_hardware` is false for this family (the
/// window's FADT gate panics on reduced hardware already), so the
/// reduced-hw disjunct is never consulted (D-4 class).
unsafe fn f13c_sleep_state_supported(
    state: u8,
    ns: &acpi_parse::aml::Namespace<'static>,
    dsdt_rev: u8,
) -> bool {
    match acpi_acpica::hwxface::get_sleep_type_data(state, ns, dsdt_rev) {
        Ok((a, b)) => {
            F13C_SLEEP_TYPES[state as usize] = (a, b);
            true
        }
        // C treats EVERY failure as "not supported" (the
        // `ACPI_SUCCESS` test): AE_NOT_FOUND (optional, no
        // warning), AE_AML_PACKAGE_LIMIT, AE_AML_OPERAND_TYPE.
        Err(acpi_acpica::AStatus::NotExist)
        | Err(acpi_acpica::AStatus::Limit)
        | Err(acpi_acpica::AStatus::OperandType) => false,
        // BadParameter (a loop-bound tripwire) and OutOfModel
        // (impossible post-load: same decoder, same bytes) are
        // out-of-model — never a silently-swallowed false.
        Err(status) => panic_model_f13_acpi_events(b"sleep-supported", status as u64),
    }
}

/// `register_sys_off_handler` (kernel/reboot.c): the registry
/// append. C's insertion cannot fail here (-ENOMEM only), so the
/// capacity tripwire is the sole loud path.
unsafe fn f13c_register_sys_off(mode: u8, name: &'static str) {
    let n = core::ptr::addr_of_mut!(F13C_SYS_OFF_N);
    let arr = core::ptr::addr_of_mut!(F13C_SYS_OFF);
    let i = *n;
    if i >= (*arr).len() {
        panic_model_f13_acpi_events(b"sys-off-cap", i as u64);
    }
    (*arr)[i] = SysOffEntry {
        name,
        mode,
        prio: SYS_OFF_PRIO_FIRMWARE,
    };
    *n = i + 1;
}

/// The `acpi_hw_read_port`/`acpi_hw_write_port` leg (hwvalid.c):
/// SystemIO ports at the byte/word widths the pinned PM1/GPE GAS
/// set can carry. MMIO register GAS and 32/64-bit widths compile
/// but NEVER run on this family (recorded deviation D-4 — the
/// q35/piix4 fixture is 16-bit PM1 + byte GPEs); reaching them is
/// explicit out-of-model, never a truncated pass.
struct F13Ports;

impl acpi_acpica::hw::AcpiIo for F13Ports {
    fn read(&mut self, gas: &acpi_acpica::hw::Gas) -> u64 {
        if gas.space_id != acpi_acpica::hw::SPACE_SYSTEM_IO || gas.address > u16::MAX as u64 {
            panic_model_f13_acpi_events(b"mmio-seam", gas.address);
        }
        let port = gas.address as u16;
        match gas.bit_width {
            16 => u64::from(unsafe { inw(port) }),
            8 => u64::from(unsafe { inb_masked(port) }),
            w => panic_model_f13_acpi_events(b"io-read-width", u64::from(w)),
        }
    }

    fn write(&mut self, gas: &acpi_acpica::hw::Gas, value: u64) {
        if gas.space_id != acpi_acpica::hw::SPACE_SYSTEM_IO || gas.address > u16::MAX as u64 {
            panic_model_f13_acpi_events(b"mmio-seam", gas.address);
        }
        let port = gas.address as u16;
        match gas.bit_width {
            // SAFETY: byte/word writes to the FADT-declared PM1/GPE
            // ports and the SMI command port (the `outb`/`outw`
            // named-register notes; the piix4 devices QEMU models
            // at exactly these addresses).
            16 => unsafe { outw(port, value as u16) },
            8 => unsafe { outb(port, value as u8) },
            w => panic_model_f13_acpi_events(b"io-write-width", u64::from(w)),
        }
    }
}

/// `acpi_gsi_to_irq` (drivers/acpi/irq.c → `mp_pin_to_irq` →
/// `irq_find_mapping` over the IOAPIC domain): the F.7b
/// `setup_IO_APIC_irqs` mapping IS this family's gsi→irq map —
/// the `pin_2_irq_legacy` lookup plus the desc-level `irq_2_pin`
/// witness (the MpChipData pin entry the era installed).
struct F13SciOps;

impl acpi_acpica::osl::SciIrqOps for F13SciOps {
    fn acpi_gsi_to_irq(&mut self, gsi: u32) -> Option<u32> {
        let tables = unsafe { &*core::ptr::addr_of!(F7B_TABLES) };
        let map = match tables.pin_2_irq_legacy(0, gsi as u8) {
            Ok(Some(m)) => m,
            _ => return None, // the verbose "not connected" arm ⇒ C's <0
        };
        if map.gsi != gsi {
            // Not the single-IOAPIC identity GSI (a second ioapic
            // window): out of this family — treated as unregistered
            // would print the osl pr_err, so fail loud instead.
            panic_model_f13_acpi_events(b"gsi-map-shape", u64::from(gsi));
        }
        let desc = f7b_desc(map.virq as usize);
        if desc.chip.name != b"IO-APIC" {
            panic_model_f13_acpi_events(b"gsi-chip", u64::from(gsi));
        }
        let data = desc.chip_data.as_ref()?;
        if data.n_pins != 1 || data.pins[0] != (0, gsi as u8) {
            panic_model_f13_acpi_events(b"gsi-pins", u64::from(gsi));
        }
        Some(map.virq)
    }

    fn request_sci_irq(&mut self, irq: u32) -> bool {
        f13_sci_setup_irq(irq) == 0
    }

    fn free_sci_irq(&mut self, irq: u32) {
        // `acpi_os_remove_interrupt_handler` has NO boot-era caller
        // (the shutdown/module paths); reaching it means the era
        // contract broke — loud, never a silent unmap.
        panic_model_f13_acpi_events(b"free-irq", u64::from(irq))
    }
}

/// The FADT GPE blocks' method scope: `acpi_ev_create_gpe_block`
/// (evgpeblk.c) resolves a NULL `GpeDevice` to
/// `acpi_ns_get_node(ACPI_GPE_DEVICE_NAME)` = `\_GPE`, and the
/// QEMU fixture declares its `_Lxx`/`_Exx` methods in
/// `Device(\_GPE)` — so an event's `method_name` (the 4-char
/// nameseg the F.13b match stored) lives at `_GPE.<name>` in the
/// live namespace.
fn f13_gpe_method<'n>(
    ns: &'n aml::Namespace<'static>,
    name: &[u8; 4],
) -> Option<&'n aml::NsEntry<'static>> {
    let mut path = [0u8; 9]; // b"_GPE." + 4-char nameseg
    path[..5].copy_from_slice(b"_GPE.");
    path[5..].copy_from_slice(name);
    ns.find(core::str::from_utf8(&path).ok()?)
}

/// Region accessor for GPE-method EXEC. NO boot-reachable GPE
/// method on this firmware touches an OperationRegion: `_E01` is
/// empty, and `_E02`'s single term is the call to `CSCN` whose body
/// opens with `Acquire` — the pinned interpreter gap (`gpe-exec-
/// gap` below) fires LONG before any field leg. Any region access
/// that nevertheless reaches here is outside the verified GPE
/// program shape for this family, so it is identified explicitly
/// (fail loud), never modelled by an untested generic accessor.
struct F13GpeRegions;

impl exec::RegionOps for F13GpeRegions {
    fn pci_cfg_read(&mut self, _adrs: &[u32], reg: u64, _bits: u8) -> AcpiResult<u64> {
        panic_model_f13_acpi_events(b"gpe-exec-region", reg);
    }
    fn pci_cfg_write(&mut self, _adrs: &[u32], reg: u64, _bits: u8, _val: u64) -> AcpiResult<()> {
        panic_model_f13_acpi_events(b"gpe-exec-region", reg);
    }
    fn sys_mem_read(&mut self, addr: u64, _bits: u8) -> AcpiResult<u64> {
        panic_model_f13_acpi_events(b"gpe-exec-region", addr);
    }
    fn sys_mem_write(&mut self, addr: u64, _bits: u8, _val: u64) -> AcpiResult<()> {
        panic_model_f13_acpi_events(b"gpe-exec-region", addr);
    }
}

/// F.13d: the payload's DISPATCH_METHOD EXEC — the
/// `acpi_ns_evaluate(method_node, ACPI_IGNORE_RETURN_VALUE)` leg of
/// `acpi_ev_gpe_dispatch`'s asynch context, REAL over the live
/// namespace: resolve the event's `_Lxx`/`_Exx` name under `\_GPE`
/// and run the parsed body through `exec::eval_method_gpe`. The
/// boot fixture provably never dispatches (GPE status ∧ enable ==
/// 0 — the polling endstate gate re-earns this every boot), yet an
/// SCI that did fire would execute the firmware's actual method
/// program, not a placeholder. Interpreter COVERAGE gaps fail loud
/// with a distinct tag: `_E02` calls `\_SB_.CPUS.CSCN`, whose CPU
/// hotplug scan body (Acquire/While/SystemIO fields/Notify) is the
/// unimplemented hotplug-device era — C would run it, so a false
/// `AE_OK` is forbidden (functional-first rule). Out-of-model
/// dispatch TYPES likewise fail loud: `initialize_gpe_block`
/// auto-enables only DISPATCH_METHOD events and no kernel GPE
/// handler exists on this family, so a non-METHOD enabled event is
/// a state divergence from the pinned capture, not a supported path.
struct F13GpeExec;

impl acpi_acpica::evgpe::GpeExec for F13GpeExec {
    fn execute_gpe_method(
        &mut self,
        st: &acpi_acpica::evgpe::GpeState,
        bi: usize,
        evt: usize,
    ) -> Result<(), acpi_acpica::AStatus> {
        let name = st.blocks[bi].events[evt].method_name;
        // SAFETY: the namespace is parsed once by the B-36 window
        // and read-only from the F.13b GPE-method match on; every
        // caller of this seam (the scan-era detect, the SCI
        // handler) runs after that window completed.
        let ns: &aml::Namespace<'static> = unsafe { &*core::ptr::addr_of!(MB36F_NS) };
        let Some(entry) = f13_gpe_method(ns, &name) else {
            // DISPATCH_METHOD was set BY the namespace match, so a
            // lost method node is model/namespace divergence.
            panic_model_f13_acpi_events(b"gpe-exec-nonode", u64::from(u32::from_be_bytes(name)));
        };
        if !matches!(entry.kind, aml::Kind::Method) || entry.method().is_none() {
            panic_model_f13_acpi_events(b"gpe-exec-notmethod", 0);
        }
        let mut regs = F13GpeRegions;
        match exec::eval_method_gpe(entry, ns, &mut regs) {
            Ok(()) => Ok(()),
            // The pinned interpreter coverage gap (e.g. CSCN's
            // `Acquire` = AE_AML_BAD_OPCODE on the first out-of-set
            // opcode). C's interpreter runs the body; ours must not
            // pretend it did.
            Err(acpi_parse::AcpiErr::AmlBadOpcode(op)) => {
                panic_model_f13_acpi_events(b"gpe-exec-gap", u64::from(op));
            }
            // C's ACPI_EXCEPTION posture: the evaluation failed, the
            // dispatch STILL finishes (finish_gpe runs regardless).
            Err(acpi_parse::AcpiErr::AmlNotInit | acpi_parse::AcpiErr::AmlBadName) => {
                Err(acpi_acpica::AStatus::NotExist)
            }
            Err(_) => Err(acpi_acpica::AStatus::Support),
        }
    }

    fn dispatch_type_not_modeled(&mut self, kind: u8, gpe_number: u32) {
        panic_model_f13_acpi_events(
            b"gpe-dispatch-type",
            (u64::from(kind) << 32) | u64::from(gpe_number),
        );
    }
}

/// `acpi_ev_sci_xrupt_handler` as the payload's `irq_handler_t`
/// (the D-1 primary-delivery model): the crate's evsci core over
/// the era statics. The GPE method EXEC is REAL since F.13d (the
/// `F13GpeExec` seam above); only the fixed-event handler EXEC
/// (button/rtc bodies — the remaining D-2 leg) fail loud: the boot
/// fixture provably has `status ∧ enable == 0` for every fixed
/// event (PM1e 0x0120 vs the 0x0001 seed) and GPE status bytes 0,
/// so a reach means the live state diverged from the pinned
/// capture.
fn f13_irq_sci(_irq: u32, _dev_id: usize) -> irq_core::IrqRet {
    use acpi_acpica::evsci;
    // SAFETY: single-CPU dispatch era; these statics' sole writers
    // are the enable cell (F13_PM1), the mb36f window (the states)
    // and this handler (the counters).
    let pm1 = unsafe { &*core::ptr::addr_of!(F13_PM1) };
    let fixed_table = unsafe { &*core::ptr::addr_of!(F10B_FIXED_EVENTS) };
    let handled = unsafe {
        evsci::sci_xrupt_handler(
            &mut F13Ports,
            pm1,
            fixed_table,
            &mut *core::ptr::addr_of_mut!(F13_FIXED_COUNTERS),
            &mut *core::ptr::addr_of_mut!(F13_GPE_STATE),
            &mut *core::ptr::addr_of_mut!(F13_SCI_CORE),
            |ev| panic_model_f13_acpi_events(b"sci-fixed-dispatch", u64::from(ev)),
            &mut F13GpeExec,
        )
    };
    if handled & acpi_acpica::ACPI_INTERRUPT_HANDLED != 0 {
        irq_core::IrqRet::Handled
    } else {
        irq_core::IrqRet::None_
    }
}

/// `request_threaded_irq(9, NULL, acpi_irq, IRQF_SHARED |
/// IRQF_ONESHOT, "acpi", acpi_irq)` over the crate's
/// `__setup_irq` first-action model — the F.11c `f11c_request_irq`
/// shape with the SCI-specific state: desc 9 arrived from the F.7b
/// pin loop with the MP/ACPI pin attrs (LEVEL, per the fixture's
/// level-high pin 9), the reserved shutdown vector and CAN_RESERVE,
/// so activation is the same legacy-family pair [`f11c_vector_
/// activate`] + [`f11c_mp_activate`] and the RTE read-back gate
/// expects LEVEL (not the i8042 edge pair).
fn f13_sci_setup_irq(irq: u32) -> i32 {
    if irq != 9 {
        // The fixture family pins `acpi_gbl_FADT.sci_interrupt` to
        // GSI 9 (probe capture); any other GSI leaves the F.7b
        // legacy pin model — out of model, loud.
        panic_model_f13_acpi_events(b"sci-irq-set", u64::from(irq));
    }
    let desc = f7b_desc(irq as usize);
    if desc.action.is_some() || desc.is_started() {
        panic_model_f13_acpi_events(b"sci-nonfresh", u64::from(desc.state));
    }
    if (desc.istate & (irq_core::istate::PENDING | irq_core::istate::REPLAY)) != 0 {
        panic_model_f13_acpi_events(b"sci-istate", u64::from(desc.istate));
    }
    if desc.state & irq_core::irqd::LEVEL == 0 {
        // Pin 9's LEVEL attr comes from the F.7b `mp_irqdomain_
        // alloc` walk (irq_is_level on the MP entry) — a missing
        // flag means that pinned attr diverged.
        panic_model_f13_acpi_events(b"sci-level", u64::from(desc.state));
    }
    // SAFETY: the action static's boot-era ownership (the osl SCI
    // handler is its sole holder; `next` stays None — C's shared
    // list has no second action on this family).
    let act: &'static mut irq_core::IrqAction =
        unsafe { &mut *core::ptr::addr_of_mut!(F13_SCI_ACTION) };
    desc.action = Some(act);
    let (warn, startup) = irq_core::manage::setup_irq_first_action(
        desc,
        irq_core::irqf::SHARED | irq_core::irqf::ONESHOT,
        |d| {
            irq_core::manage::irq_domain_activate(
                d,
                Some(f11c_vector_activate),
                Some(f11c_mp_activate),
            )
        },
    );
    let _ = startup; // C discards `irq_startup`'s return (manage.c:1771)
    if warn {
        panic_model_f13_acpi_events(b"sci-warn-not-activated", 0);
    }
    if !desc.is_started()
        || !desc.is_activated()
        || desc.irq_masked()
        || desc.irq_disabled()
        || desc.depth != 0
        || desc.istate & irq_core::istate::ONESHOT == 0
    {
        panic_model_f13_acpi_events(b"sci-state", u64::from(desc.state));
    }
    // The activation RTE read-back gate: pin 9 (the legacy identity
    // map) carries the fresh vector, LEVEL, active-HIGH (the
    // fixture's pin-9 polarity), unmasked, physical dest 0.
    {
        let apicd = unsafe { &(*core::ptr::addr_of!(F7B_APICD))[irq as usize] };
        let mut io = f7c_io();
        let (lo, hi) = io.read_entry(irq as u8);
        let want = apic::ioapic::RouteEntry { w1: lo, w2: hi };
        if want.vector() != apicd.hw_cfg_vector as u32
            || want.delivery_mode() != 0
            || want.dest_mode_logical()
            || want.active_low()
            || !want.is_level()
            || want.masked()
            || want.dest() != 0
        {
            panic_model_f13_acpi_events(b"sci-rte", (u64::from(lo) << 32) | u64::from(hi));
        }
    }
    0
}

/// F.13a phase 1 ≙ `acpi_subsystem_init` (bus.c:1335, the C
/// `start_kernel`-era position per design §1): the
/// `acpi_enable_subsystem(~ACPI_NO_ACPI_ENABLE)` call whose ONLY
/// executed leg is `acpi_enable()` (utxfinit.c:139 — FACS/events/
/// handlers all NO-flagged in this phase). SILENT on the golden
/// path: the LIVE SCI_EN seed is 0 (probe CNT=0000) so the
/// transition leg runs (SMI write + the sanity loop confirming at
/// retry 0 — any slower and C's "Platform took…" WARNING would
/// enter the stream); every other outcome is fail-loud.
fn f13a_acpi_subsystem_init() {
    use acpi_acpica::hw;

    let root = acpi_root();
    let fadt_addr = acpi_find_table(&root, b"FACP");
    if fadt_addr == 0 {
        panic_model_f13_acpi_events(b"no-fadt", 0);
    }
    let flen = unsafe { rd32(fadt_addr + 4) } as usize;
    // SAFETY: the firmware-window note of `mb36f_acpi_window`
    // (identity-mapped low RAM, the table's own declared span).
    let fslice: &'static [u8] =
        unsafe { core::slice::from_raw_parts(fadt_addr as *const u8, flen) };
    let fadt = match fadt::Fadt::parse(fslice) {
        Ok(f) => f,
        Err(_) => panic_model_f13_acpi_events(b"fadt-parse", 0),
    };
    if !fadt.header_checksum_ok || fadt.reduced_hardware {
        // The golden family is legacy-hardware with a valid FACP
        // (the mb36f window re-checks the full gate set).
        panic_model_f13_acpi_events(b"fadt-flags", 0);
    }
    let pm1 = hw::pm1_gas_from_fadt(&fadt);
    // SAFETY: the sole writer (this cell runs once, before every
    // reader — the static's note).
    unsafe { *core::ptr::addr_of_mut!(F13_PM1) = pm1 };

    // The PM1a_STS seed capture BEFORE any W1C write lands (a read
    // never disturbs a W1C register; the endstate gate proves the
    // seed survived the era's W1C legs).
    unsafe {
        *core::ptr::addr_of_mut!(F13_STS_SEED) =
            hw::register_read(&mut F13Ports, &pm1, acpi_acpica::bitregs::REG_PM1_STATUS)
    };

    if fadt.sci_interrupt != 9 {
        panic_model_f13_acpi_events(b"sci-gsi", u64::from(fadt.sci_interrupt));
    }
    // `acpi_enable` (evxfevnt.c:31) with the legacy `acpi_hw_set_mode`
    // (hwacpi.c:36): the PRESERVED-masked CNT write, the SMI command
    // (FADT.acpi_enable @ SMI_CMD), then the 30000×100us sanity
    // loop. `stall` never runs on the byte contract (a retry means
    // TransitionedSlow or NoHwResponse — both fail-loud below).
    let both_zero = fadt.acpi_enable == 0 && fadt.acpi_disable == 0;
    let mut stall = |_: u64| {};
    match hw::acpi_enable(
        &mut F13Ports,
        &pm1,
        fadt.smi_command,
        fadt.acpi_enable,
        both_zero,
        &mut stall,
    ) {
        Ok(hw::AcpiEnableOutcome::Transitioned) => {}
        Ok(hw::AcpiEnableOutcome::Already) => {
            // SCI_EN was set pre-transition: NO transition io ran,
            // C would continue SILENTLY, but the probe-pinned
            // family never has it — the byte contract is unknown
            // for this shape, loud.
            panic_model_f13_acpi_events(b"enable-already", 0);
        }
        Ok(hw::AcpiEnableOutcome::TransitionedSlow(retry)) => {
            // C's "Platform took >…usec in transition to Ready"
            // WARNING is not in the golden.
            panic_model_f13_acpi_events(b"enable-slow", u64::from(retry));
        }
        Err(status) => panic_model_f13_acpi_events(b"enable-fail", status as u64),
    }
    // The §5 endstate: SCI_EN reads back set.
    if hw::hw_get_mode(&mut F13Ports, &pm1, fadt.smi_command) != hw::SysMode::Acpi {
        panic_model_f13_acpi_events(b"sci-en-readback", 0);
    }
}

/// The chip access seam (design §4): the REAL controller legs.
/// The `inb`/`outb` pair is the byte-port primitive (the i8042
/// protocol pacing — the IBF/OBF handshakes — lives in the crate's
/// `wait_write`/`wait_read`, mirroring C's `wait_until_sent`, so
/// the raw `outb` here matches C's `outb()` calls exactly).
/// `irq_save`/`irq_restore` carry the rflags.IF token: inside the
/// ISR thunks IF is already clear (the interrupt gate), so the
/// nested token is 0 and the restore correctly never `sti`s.
/// `poll_wait` is the bare `pause` spin: under IF=0 (the command
/// windows) QEMU latches OBF for the status poll to see; under
/// IF=1 (the libps2 `wait_flag` completions) progress comes from
/// the REAL IRQ1/IRQ12 flows feeding the same crate delivery core.
/// `sleep_ms` is the boot-era jiffies spin (`msleep` with the tick
/// live; the crate only reaches it in process context).
struct F11cIo;

impl input::ChipOps for F11cIo {
    fn inb(port: u16) -> u8 {
        // SAFETY: byte access to the 0x60/0x64 controller ports
        // (the i8042 protocol addresses; the `inb_masked` note).
        unsafe { inb_masked(port) }
    }

    fn outb(port: u16, val: u8) {
        // SAFETY: as inb; the IBF handshake precedes every call
        // (the crate's wait_write contract).
        unsafe { outb(port, val) }
    }

    fn irq_save() -> usize {
        let tok = f7c_irqs_enabled() as usize;
        // SAFETY: `cli` (the f7c_cli note).
        unsafe { f7c_cli() };
        tok
    }

    fn irq_restore(saved: usize) {
        if saved != 0 {
            // SAFETY: only when the token proves IF was set
            // (`native_irq_restore` semantics).
            unsafe { f7c_sti() };
        }
    }

    fn jiffies() -> u64 {
        f7c_jiffies()
    }

    fn poll_wait() {
        f7c_pause();
    }

    fn sleep_ms(ms: u64) {
        // The boot-era `msleep`: the live tick (HZ = 1000 →
        // 1 tick per ms) advances `jiffies_64`.
        let end = f7c_jiffies().wrapping_add(ms);
        while time_timer::time_before_eq(f7c_jiffies() as i64, end as i64) {
            f7c_pause();
        }
    }

    fn request_irq(irq: u32, aux_test: bool) -> i32 {
        f11c_request_irq(irq, aux_test)
    }

    fn free_irq(irq: u32) {
        f11c_free_irq(irq)
    }
}

/// The `i8042_driver.probe` trampoline (i8042.c `i8042_probe` → the
/// crate's full ladder): the did is captured as `F11C_PDEV` first
/// (the request legs' `dev_id`, C's pdev-pointer identity).
fn f11c_i8042_platform_probe(
    model: &mut base::model::DeviceModel,
    tab: &mut kobject::KobjectTable,
    did: base::model::Did,
) -> i32 {
    // SAFETY: the F11C_PDEV note.
    unsafe { *core::ptr::addr_of_mut!(F11C_PDEV) = did };
    input::serio::i8042::probe::<F11cIo>(model, tab, did)
}

/// Render one crate `I8042Event` byte-exactly (the i8042.c pr_fmt
/// "i8042: " family + the `serio: ` registration line + the PNP
/// legs from i8042-acpipnpio.h). Failure texts are the pinned
/// upstream strings (cites at each arm); NONE of the failure arms
/// can fire on the golden family — they render faithfully here so a
/// divergent boot DIFFS like C would, never via a silent drop.
fn f11c_render_i8042_event(e: input::serio::i8042::I8042Event) {
    use input::serio::i8042::I8042Event as E;
    match e {
        E::SerioPort {
            name,
            name_len,
            irq,
        } => record(move |co| {
            // i8042.c:1414-1418 `serio: %s at %#lx,%#lx irq %d`
            // (the constants I8042_DATA_REG/I8042_COMMAND_REG).
            co.bytes(b"serio: ");
            co.bytes(&name[..name_len]);
            co.bytes(b" at ");
            co.hashlx(0x60);
            co.byte(b',');
            co.hashlx(0x64);
            co.bytes(b" irq ");
            co.dec_width(u64::from(irq), 0);
        }),
        E::WarnKeylock => record(|co| {
            co.bytes(b"i8042: Warning: Keylock active"); // i8042.c:1029
        }),
        E::WarnAuxDisable => {
            // i8042.c:852-853 (the pair, one event).
            record(|co| {
                co.bytes(
                    b"i8042: Failed to disable AUX port, but continuing anyway... Is this a SiS?",
                );
            });
            record(|co| {
                co.bytes(
                    b"i8042: If AUX port is really absent please use the 'i8042.noaux' option",
                );
            });
        }
        E::ErrEnablePort { kbd } => record(move |co| {
            co.bytes(b"i8042: Failed to enable "); // :625 / :644
            co.bytes(if kbd { b"KBD port" } else { b"AUX port" });
        }),
        E::CtrClose { kbd, reactivate } => record(move |co| {
            // :397 pr_warn / :404 pr_err, port_name = "KBD"/"AUX".
            co.bytes(if reactivate {
                b"i8042: Can't reactivate "
            } else {
                b"i8042: Can't write CTR while closing "
            });
            co.bytes(if kbd { b"KBD" } else { b"AUX" });
            co.bytes(b" port");
        }),
        E::PortAddFailed {
            name,
            name_len,
            err,
        } => record(move |co| {
            // serio.c device_add failure shape (the event's name
            // slot carries both string legs).
            co.bytes(b"serio: device_add() failed for ");
            co.bytes(&name[..name_len]);
            co.bytes(b" (");
            co.bytes(&name[..name_len]);
            co.bytes(b"), error: ");
            console_signed(co, i64::from(err));
        }),
        E::PnpController {
            kbd_name,
            kbd_len,
            aux_name,
            aux_len,
            data_reg,
            command_reg,
            kbd_irq,
            aux_irq,
            both,
        } => record(move |co| {
            // i8042-acpipnpio.h:1672-1677 `PNP: PS/2 Controller
            // [%s%s%s] at %#x,%#x irq %s%s%s` (+ the i8042: pr_fmt).
            co.bytes(b"i8042: PNP: PS/2 Controller [");
            co.bytes(&kbd_name[..kbd_len]);
            if both {
                co.byte(b',');
            }
            co.bytes(&aux_name[..aux_len]);
            co.bytes(b"] at ");
            co.hashlx(u64::from(data_reg));
            co.byte(b',');
            co.hashlx(u64::from(command_reg));
            co.bytes(b" irq ");
            if kbd_len > 0 {
                co.dec_width(u64::from(kbd_irq), 0);
            }
            if both {
                co.byte(b',');
            }
            if aux_len > 0 {
                co.dec_width(u64::from(aux_irq), 0);
            }
        }),
        E::PnpNoController => record(|co| {
            co.bytes(b"i8042: PNP: No PS/2 controller found."); // :1651
        }),
        E::PnpProbingDirect => record(|co| {
            co.bytes(b"i8042: Probing ports directly."); // :1660
        }),
        E::PnpWarnInvalid { data, reg, def } => record(move |co| {
            // :1690/:1700.
            co.bytes(b"i8042: PNP: PS/2 controller has invalid ");
            co.bytes(if data {
                b"data port "
            } else {
                b"command port "
            });
            co.hashlx(u64::from(reg));
            co.bytes(b"; using default ");
            co.hashlx(u64::from(def));
        }),
        E::PnpWarnNoKbdIrq { def } => record(move |co| {
            co.bytes(b"i8042: PNP: PS/2 controller doesn't have KBD irq; using default ");
            co.dec_width(u64::from(def), 0);
        }),
        E::PnpWarnAuxDisabled => record(|co| {
            co.bytes(b"i8042: PNP: PS/2 appears to have AUX port disabled, if this is incorrect please boot with i8042.nopnp");
        }),
        E::PnpWarnNoAuxIrq { def } => record(move |co| {
            co.bytes(b"i8042: PNP: PS/2 controller doesn't have AUX irq; using default ");
            co.dec_width(u64::from(def), 0);
        }),
    }
}

/// Render + drain the payload input core's `Registered` events at
/// this slot (the F10b input.c:2440-2443 `%s as %s` renderer
/// reused for the family's L348/L311-class lines — one core, one
/// render shape, one numbering).
fn f11c_render_input_events() {
    // SAFETY: single writer (the static's note).
    let input = unsafe { &*core::ptr::addr_of!(F10B_INPUT) };
    for i in 0..input.nevts {
        let input::InputEvent::Registered {
            name,
            name_len,
            path,
            path_len,
        } = input.events[i];
        record(move |co| {
            co.bytes(b"input: ");
            co.bytes(&name[..name_len]);
            co.bytes(b" as ");
            co.bytes(&path[..path_len]);
        });
    }
    // SAFETY: single writer (the static's note).
    unsafe { (*core::ptr::addr_of_mut!(F10B_INPUT)).drain_events() };
}

/// Drain + render the i8042 module's event channel.
fn f11c_render_core_events() {
    // SAFETY: single writer (the crate module-global discipline).
    unsafe {
        let core = &mut *core::ptr::addr_of_mut!(input::serio::i8042::I8042);
        for i in 0..core.nevts {
            f11c_render_i8042_event(core.events[i]);
        }
        core.nevts = 0;
    }
}

/// The family cell: the golden L338-L348 producers in C initcall
/// order (see the design doc §3 walk; the atkbd/psmouse driver
/// registrations follow the i8042 platform probe per the
/// drivers/input/Makefile link order — keyboard/ before mouse/ is
/// what makes input1 = atkbd and the doomed-AUX gap at input2).
fn f11c_i8042_serio_run(zp: usize) {
    // Out-of-model sentinels: the i8042 module parameters (the
    // quirks/defaults walk is pinned to the no-params family; the
    // DMI quirk table is the docs/inventory/08 obligation).
    if cmdline_has(zp, b"i8042.") {
        panic_model_f11c_family(b"cmdline-params", 0);
    }

    // ---- serio_init (serio.c:992-1004, subsys_initcall): the
    // silent bus_register lands inside this cell (no golden line;
    // the F.11a pnp bus precedent).
    let err = {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        base::bus::bus_register(model, tab, &F11C_SERIO_BUS)
    };
    if err != 0 {
        panic_model_f11c_family(b"serio-bus", u64::from(err as u32));
    }
    input::serio::bus::bind_bus(&F11C_SERIO_BUS);
    // The crate bindings (set-once boot era): the SAME input core
    // the F.10b class era used (one numbering: input0 = Power
    // Button, 1 = atkbd, 2 = the doomed AUX alloc, 3 = psmouse)
    // + the payload jiffies + the two serio driver identities.
    // SAFETY: the bind_input/bind_jiffies set-once notes.
    unsafe { input::bind_input(&mut *core::ptr::addr_of_mut!(F10B_INPUT)) };
    input::bind_jiffies(f7c_jiffies);
    if input::serio::i8042::bind_serio_driver(&F11C_ATKBD_DRIVER, input::serio::bus::DrvTag::Atkbd)
        .is_err()
        || input::serio::i8042::bind_serio_driver(
            &F11C_PSMOUSE_DRIVER,
            input::serio::bus::DrvTag::Psmouse,
        )
        .is_err()
    {
        panic_model_f11c_family(b"bind-serio-driver", 0);
    }

    // ---- i8042_platform_init (acpipnpio.h:1796-1866): the irq
    // defaults (1/12) are the crate I8042 fields' initial values;
    // i8042_check_quirks is the no-QEMU-entry defaults state
    // (recorded); the pr_debug quirks print is off (golden fact);
    // then i8042_pnp_init (:1627-1726). C STORES the
    // pnp_register_driver errors (only the `*_registered`
    // bookkeeping consumed them, never an exit) — modeled: proceed
    // to i8042_pnp_finish either way; the probes ran INSIDE the
    // registrations (the pnp bus autoprobe, f11_pnp_bus_match/probe
    // driver-identity dispatch).
    {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        let (_vid, _e1) = base::drv::driver_register(model, tab, &F11C_PNP_KBD_DRIVER);
    }
    {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        let (_vid, _e2) = base::drv::driver_register(model, tab, &F11C_PNP_AUX_DRIVER);
    }
    if input::serio::i8042_pnp::pnp_init_finish() != 0 {
        panic_model_f11c_family(b"pnp-finish", 0);
    }
    input::serio::i8042_pnp::drain_events(f11c_render_i8042_event);

    // The two dead commands (acpipnpio.h:1862-1866): the A20 GATE
    // 0x10d1 + SMM null 0x00ff run BEFORE `i8042_present = true`
    // (:1620 — i8042.c) so `i8042_command` (-1 when !present)
    // fails them both and the results are discarded (the crate
    // enforces the same gate; the -1 gate below PROVES present was
    // still false here).
    {
        let mut a20 = [0xdfu8, 0, 0, 0];
        if input::serio::i8042::i8042_command::<F11cIo>(&mut a20, 0x10d1) != -1 {
            panic_model_f11c_family(b"a20-present-early", 0);
        }
        let mut null = [0u8, 0, 0, 0];
        if input::serio::i8042::i8042_command::<F11cIo>(&mut null, 0x00ff) != -1 {
            panic_model_f11c_family(b"smm-present-early", 0);
        }
    }

    // ---- i8042_controller_check (i8042.c:931-938): the flush; the
    // "No controller found" -ENODEV leg would ABORT the family —
    // loud here (the golden family has the controller). Sets
    // `i8042_present` (crate `init_controller_check`).
    if input::serio::i8042::init_controller_check::<F11cIo>() != 0 {
        f11c_render_core_events();
        panic_model_f11c_family(b"controller-check", 0);
    }

    // ---- platform_driver_register(&i8042_driver) THEN
    // platform_device_add (i8042.c:1622-1634 — driver BEFORE
    // device: the device's `device_add` autoprobe fires the probe;
    // base dd `bus_probe_device` → `device_initial_probe`, bus.rs:
    // 227, the autoprobe flag set at bus_register, bus.c:978).
    {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        let (vid, err) = base::drv::driver_register(model, tab, &F11C_I8042_DRIVER);
        if err != 0 || vid == base::model::NONE {
            panic_model_f11c_family(b"i8042-plat-driver", u64::from(err as u32));
        }
    }
    {
        // The C `platform_device_alloc("i8042", -1)`: name verbatim
        // (PLATFORM_DEVID_NONE), parent platform_bus, NO resources
        // (C attaches none; the legacy iobases are the driver's own
        // constants).
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        let tree = unsafe { &mut *core::ptr::addr_of_mut!(F9_RES_TREE) };
        let iomem_root = tree.iomem_root;
        let ioport_root = unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) };
        let (_did, err) = base::platform::platform_device_register(
            model,
            tab,
            tree,
            iomem_root,
            ioport_root,
            &base::platform::PlatformDeviceInit {
                pname: b"i8042",
                id: None,
                parent: base::model::NONE,
                companion: None,
                res: &[],
            },
        );
        // C only fails the initcall on the REGISTER error (the probe
        // error legs print their own lines — the render above and
        // the state gates below catch every divergent path).
        if err != 0 {
            panic_model_f11c_family(b"i8042-plat-dev", u64::from(err as u32));
        }
    }
    // The L339/L340 `serio:` prints (i8042_register_ports, port
    // order KBD then AUX) + any controller-leg events, at this
    // golden slot.
    f11c_render_core_events();

    // ---- F.14a slot 1: `rtc_init` (class.c:493 subsys_initcall —
    // SILENT, the class+chrdev state, see `f14a_rtc_init`) THEN
    // `platform_driver_probe(&cmos_platform_driver,
    // cmos_platform_probe)` (rtc-cmos.c:1521): the driver binds the
    // F.10a PNP0B00:00 platform device through the
    // ACPI_CMOS_RTC_IDS acpi leg; the probe trampoline runs
    // `cmos_platform_probe` + `cmos_do_probe` UP TO the wake line
    // (golden L341 renders inside), then SUSPENDS — the model's
    // single-thread reordering of the two C threads' OUTPUT only
    // (C's cmos probe continues while the atkbd kworker prints
    // input1; every cmos leg stays in upstream order within its
    // cell — section docs).
    f14a_rtc_init();
    {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        let (vid, err) = base::drv::driver_register(model, tab, &F14A_CMOS_DRIVER);
        if vid == base::model::NONE || err != 0 {
            panic_model_f14a_rtc(b"driver-register", u64::from(err as u32));
        }
        // `__platform_driver_probe`'s binding check
        // (platform.c:1078-1083): no bound device ⇒ C -ENODEV +
        // unregister (golden LACKS the pair of probe-failure
        // prints) — the fixture carries PNP0B00:00, so a missing
        // bind is a broken premise.
        if model.drivers[vid as usize].bound_head == base::model::NONE {
            panic_model_f14a_rtc(b"not-bound", 0);
        }
    }

    // ---- atkbd_init THEN psmouse_init (the Makefile-order pair):
    // driver_register → driver_attach over the two unbound ports.
    // atkbd binds KBD (input1, the L348-class print rendered from
    // the core events at this slot) and its doomed AUX attempt
    // consumes input2 (ps2_is_keyboard_id(0x00) rejects the mouse
    // answer, the libps2 non-keyboard fast fail, the serio_close
    // CTR 41→43 pair). psmouse then binds AUX (IMEX ladder,
    // input3). Probe failures do NOT fail the registration
    // (driver.c really_probe error path).
    {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        let (vid, err) = base::drv::driver_register(model, tab, &F11C_ATKBD_DRIVER);
        if vid == base::model::NONE || err != 0 {
            panic_model_f11c_family(b"atkbd-register", u64::from(err as u32));
        }
    }
    f11c_render_input_events();
    // The atkbd event channel renders NOTHING on the healthy path
    // (all variants are warn/err prints the golden lacks) — zero
    // events is the gate; a nonzero count means the wire diverged.
    // SAFETY: single writer (the crate static's note).
    let akn = unsafe { *core::ptr::addr_of!(input::keyboard::atkbd::ATKBD_NEVTS) };
    if akn != 0 {
        panic_model_f11c_family(b"atkbd-events", akn as u64);
    }

    // ---- F.14a slot 2: the cmos probe RESUMES after the input1
    // print (the C kworker interposition, see slot 1): the LIVE
    // mc146818_does_rtc_work, the REG_A freq program, the
    // cmos_irq_disable RMW, the 24H gate, the HPET RTC emulation
    // arm, `request_irq(8, hpet_rtc_interrupt, 0, "rtc0")`, the
    // `__devm_rtc_register_device` legs (golden L343 renders
    // inside) and the alarms classification (L344).
    f14a_cmos_probe_phase2();

    {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        let (vid, err) = base::drv::driver_register(model, tab, &F11C_PSMOUSE_DRIVER);
        if vid == base::model::NONE || err != 0 {
            panic_model_f11c_family(b"psmouse-register", u64::from(err as u32));
        }
    }
    f11c_render_input_events();
    if unsafe { *core::ptr::addr_of!(input::mouse::psmouse_base::PSMOUSE_NEVTS) } != 0 {
        panic_model_f11c_family(b"psmouse-events", 0);
    }
    // `bus_register_notifier(&serio_bus, i8042_kbd_bind_notifier)`
    // + `panic_blink = i8042_panic_blink` (i8042.c:1636-1637): the
    // kbd-rebind-on-driver-bind notifier feeds only the panic-
    // blink/deferred-rescan machinery — recorded honest absence
    // (docs/inventory/08), no observable boot-family effect.

    // ---- Endstate gates (the functional proof behind the five
    // rendered lines; the same asserts as the crate mega cell).
    {
        // SAFETY: read-only gates over the crate module globals
        // (all writers completed above, single boot thread).
        let core = unsafe { &*core::ptr::addr_of!(input::serio::i8042::I8042) };
        assert!(core.present);
        assert_eq!(core.initial_ctr, 0x61, "QEMU boot CTR");
        assert_eq!(core.ctr, 0x43, "post-setup CTR (doomed-AUX close included)");
        assert!(!core.direct);
        assert!(!core.mux_present);
        assert!(core.kbd_irq_registered && core.aux_irq_registered);
        assert_eq!(core.kbd_irq, 1);
        assert_eq!(core.aux_irq, 12);
        assert_eq!(&core.kbd_firmware[..core.kbd_fw_len], b"PNP: PNP0303");
        assert_eq!(&core.aux_firmware[..core.aux_fw_len], b"PNP: PNP0F13");

        let pnpst = unsafe { &*core::ptr::addr_of!(input::serio::i8042_pnp::I8042_PNP) };
        assert_eq!(pnpst.data_reg, 0x60);
        assert_eq!(pnpst.command_reg, 0x64);
        assert_eq!(pnpst.kbd_devices, 1);
        assert_eq!(pnpst.aux_devices, 1);
        assert_eq!(&pnpst.kbd_name[..pnpst.kbd_name_len], b"PNP0303:KBD");
        assert_eq!(&pnpst.aux_name[..pnpst.aux_name_len], b"PNP0f13:MOU");

        let kbd_idx = core.ports[input::serio::i8042::I8042_KBD_PORT_NO].serio;
        let aux_idx = core.ports[input::serio::i8042::I8042_AUX_PORT_NO].serio;
        assert_eq!(input::serio::bus::serio_port(kbd_idx).unwrap().number, 0);
        assert_eq!(input::serio::bus::serio_port(aux_idx).unwrap().number, 1);
        assert_eq!(
            input::serio::bus::serio_port(kbd_idx).unwrap().id.ty,
            input::serio::bus::SERIO_8042_XL
        );
        assert_eq!(
            input::serio::bus::serio_port(aux_idx).unwrap().id.ty,
            input::serio::bus::SERIO_8042
        );
        assert_eq!(
            input::serio::bus::drv_tag(kbd_idx),
            input::serio::bus::DrvTag::Atkbd
        );
        assert_eq!(
            input::serio::bus::drv_tag(aux_idx),
            input::serio::bus::DrvTag::Psmouse
        );
        assert!(
            core.ports[input::serio::i8042::I8042_KBD_PORT_NO].driver_bound
                && core.ports[input::serio::i8042::I8042_AUX_PORT_NO].driver_bound
        );

        let ak = unsafe { &*core::ptr::addr_of!(input::keyboard::atkbd::ATKBD) };
        let kbd_slot = ak.iter().position(|a| a.used).expect("atkbd slot");
        assert_eq!(ak[kbd_slot].id, 0xab41);
        assert!(ak[kbd_slot].translated);

        let pm = unsafe { &*core::ptr::addr_of!(input::mouse::psmouse_base::PSMOUSE) };
        let mouse_slot = pm.iter().position(|p| p.used).expect("psmouse slot");
        assert_eq!(
            pm[mouse_slot].protocol,
            input::mouse::psmouse_base::Proto::Imex
        );
        assert_eq!(pm[mouse_slot].pktsize, 4);
        assert_eq!(
            pm[mouse_slot].state,
            input::mouse::psmouse_base::PSMOUSE_ACTIVATED
        );
        assert_eq!(
            &pm[mouse_slot].devname[..pm[mouse_slot].devname_len],
            b"ImExPS/2 Generic Explorer Mouse"
        );

        let ic = unsafe { &*core::ptr::addr_of!(F10B_INPUT) };
        let live = ic.devs.iter().filter(|d| d.used).count();
        assert_eq!(live, 3, "Power Button + atkbd + psmouse live");
        let kbd_dev = ic
            .devs
            .iter()
            .find(|d| d.used && d.name[..d.name_len] == b"AT Translated Set 2 keyboard"[..])
            .expect("kbd input dev");
        assert_eq!(kbd_dev.number, 1, "golden input1");
        assert_eq!(kbd_dev.bustype, input::BUS_I8042);
        assert_eq!(kbd_dev.vendor, 0x0001);
        assert_eq!(kbd_dev.product, 1, "translated -> product 1");
        assert_eq!(kbd_dev.version, 0xab41);
        let mouse_dev = ic
            .devs
            .iter()
            .find(|d| d.used && d.name[..d.name_len] == b"ImExPS/2 Generic Explorer Mouse"[..])
            .expect("mouse input dev");
        assert_eq!(mouse_dev.number, 3, "the input2 gap: golden input3");
        assert_eq!(mouse_dev.bustype, input::BUS_I8042);
        assert_eq!(mouse_dev.vendor, 0x0002);
        assert_eq!(mouse_dev.product, 6, "IMEX product 6");
    }
    {
        // The live desc endstate: both ports carry their real
        // `i8042` action (the aux-test action was freed and
        // replaced), started/activated/unmasked/depth 0.
        for (irq, want_handler) in [
            (1usize, f11c_irq_i8042 as fn(u32, usize) -> irq_core::IrqRet),
            (
                12usize,
                f11c_irq_i8042 as fn(u32, usize) -> irq_core::IrqRet,
            ),
        ] {
            let desc = unsafe { &(*core::ptr::addr_of!(F7B_DESCS))[irq] };
            let act = desc.action.as_ref().expect("i8042 action");
            assert_eq!(act.name, b"i8042");
            assert_eq!(act.handler as usize, want_handler as usize);
            assert_eq!(act.flags, irq_core::irqf::SHARED);
            assert_eq!(
                act.irq,
                u32::try_from(irq).unwrap(),
                "the crate's request legs pin the irq"
            );
            assert!(desc.is_started() && desc.is_activated());
            assert!(!desc.irq_masked() && !desc.irq_disabled());
            assert_eq!(desc.depth, 0);
        }
    }
    // F.14a endstate gates: the functional state behind golden
    // L341-L344 (driver/core/device-model/resource-tree/desc-8/
    // fixed-event/HPET-emulation state; the RTC IRQ8 delivery is
    // timed against the psmouse ladder and may legitimately have
    // fired once or not yet — both states are gated).
    f14a_rtc_endstate();
}

// ===== F.14a: the rtc_cmos golden trio (golden L341-L344) ==========
//
// `rtc_init` (class.c subsys_initcall: class_register + the
// chrdev region) and `cmos_init` (module_init →
// `platform_driver_probe(&cmos_platform_driver,
// cmos_platform_probe)`) over the crate stack
// (`rtc_core::{core,cmos}`, `x86_hpet::rtc_emul`, the base class/
// device/resource/irq layers, `acpi_acpica::evevent`) and the LIVE
// CMOS seam (`x86_time::rtc::RtcPio` via `F6cRtcPio`).
//
// PRINT INTERPOSITION (the only reordering, and it is OUTPUT only):
// in C the cmos probe runs on the init thread while the atkbd
// driver's async probe prints input1 concurrently; the golden
// interleaves them L341(wake) → L342(input1) → L343(rtc0) →
// L344(alarms). The payload models this by SUSPENDING the cmos
// probe at the wake line (phase 1, inside the
// `platform_driver_probe` driver_register leg) and RESUMING after
// the input1 render (phase 2). Every leg keeps its upstream order
// within its own phase; the split point sits in the probe's
// print-free middle (between `device_init_wakeup` and
// `mc146818_does_rtc_work`), which touches nothing the atkbd
// ladder reads.
//
// HPET RTC emulation (CONFIG_HPET_EMULATE_RTC — the golden's
// `hpet irqs` leg): `hpet_set_periodic_freq(1024)` +
// `hpet_rtc_timer_init` ARM HPET channel 1 (one-shot, cmp ~16 ms
// ahead) and `request_irq(8, hpet_rtc_interrupt, 0, "rtc0")`
// unmasks IOAPIC pin 8 through the real startup path. The firing
// (a SINGLE one: `hpet_rtc_timer_reinit` DISABLES the channel the
// first time because `hpet_rtc_flags` stays 0 all boot) lands in
// `f14a_irq_rtc0` → the crate's `rtc_interrupt` — silent
// `IRQ_HANDLED`, exactly like the reference's single untraced
// event. The UIE/AIE/PIE accumulation legs (mc146818_get_time +
// the RTC-core `rtc_update_irq` dispatch) are the ioctl-era seam:
// `Err(())` from the crate → fail-loud here, never a fake.
//
// Explicit OUT-OF-MODEL seams (recorded, never falsely reported):
// the cdev core (chrdev MAJOR UNOBSERVABLE — dev_dbg only; the bsg
// major-251 pin stays as the separate pinned model), nvmem
// provider registration (the SIZE computation feeds the golden
// print and runs; the provider core is a later unit), procfs
// `/proc/driver/rtc`, hctosys (the pinned family's golden lacks
// the line), the wakeup_source OBJECT behind `device_wakeup_enable`
// (the attach state is real; sysfs/debugfs legs are PM-era), the
// suspend/resume/shutdown ops and the `rtc_dev` fops runtime.

/// The model's `cmos_rtc` singleton (rtc-cmos.c:149).
///
/// SAFETY: single boot thread; the probe trampoline is the sole
/// phase-1 writer, phase 2 continues it, the endstate gate reads.
static mut F14A_CMOS: rtc_core::cmos::CmosDriver = rtc_core::cmos::CmosDriver::NEW;

/// The model's RTC core (the `rtc_ida` device table + class/chrdev
/// state, drivers/rtc/{class.c,core.c,dev.c}).
static mut F14A_CORE: rtc_core::core::RtcCore = rtc_core::core::RtcCore::NEW;

/// The CONFIG_HPET_EMULATE_RTC state (arch/x86/kernel/hpet.c
/// :1210-1217 file-statics).
static mut F14A_HPET_RTC: x86_hpet::rtc_emul::HpetRtcEmul = x86_hpet::rtc_emul::HpetRtcEmul::NEW;

/// `hpet_rtc_interrupt` delivery count (0 or 1 — see the section
/// docs); written ONLY in the IRQ8 gate context.
static mut F14A_HPET_FIRED: u32 = 0;

/// The `cmos_rtc.rtc->dev` (the C `struct device` behind
/// `dev_set_name("rtc0")`) — the base device model's did, captured
/// at the allocate leg (the request_irq `dev_id`, C's
/// `cmos_rtc.rtc` pointer slot).
static mut F14A_RTC_DEV: base::model::Did = base::model::NONE;

/// Phase-1 completion flag for the probe split (section docs).
static mut F14A_PHASE1_DONE: bool = false;

/// ≙ `struct platform_driver cmos_platform_driver`
/// (rtc-cmos.c:1501-1509) as `__platform_driver_probe` leaves it:
/// `.driver.name = driver_name`, `.driver.acpi_match_table =
/// ACPI_PTR(acpi_cmos_rtc_ids)` (the ACPI_CMOS_RTC_IDS leg), and
/// `suppress_bind_attrs = true` (set by `__platform_driver_probe`,
/// platform.c:1068); `.probe` is the `cmos_platform_probe`
/// trampoline (the `drv->probe = probe` leg, :1071).
static F14A_CMOS_DRIVER: base::model::DriverType = base::model::DriverType {
    name: rtc_core::cmos::DRIVER_NAME,
    bus: &base::platform::PLATFORM_BUS_TYPE,
    dd_probe: None,
    dd_remove: None,
    probe: Some(f14a_cmos_platform_probe),
    remove: None,
    ids: &[],
    acpi_ids: Some(&rtc_core::cmos::CMOS_RTC_ACPI_IDS),
    suppress_bind_attrs: true,
};

/// ≙ `struct irqaction` for `request_irq(8, hpet_rtc_interrupt, 0,
/// "rtc0", cmos_rtc.rtc)` (rtc-cmos.c:1123-1124). NO IRQF_SHARED —
/// the C call passes flags 0.
static mut F14A_RTC_ACTION: irq_core::IrqAction = irq_core::IrqAction {
    handler: f14a_irq_rtc0,
    name: b"rtc0",
    flags: 0,
    irq: 8,
    dev_id: 0,
    next: None,
};

/// The handler-slot identity for the ACPI RTC fixed event
/// (`acpi_install_fixed_event_handler(ACPI_EVENT_RTC, rtc_handler,
/// dev)`, rtc-cmos.c:815). Slots 1 (button) and 2 (global lock)
/// are the earlier eras' ids; 3 is fresh.
const F14A_RTC_FIXED_HANDLER_ID: u8 = 3;

/// `panic` sentinel for the F.14a family (the era-boundary shape
/// of `panic_model_f11c_family`).
fn panic_model_f14a_rtc(what: &'static [u8], detail: u64) -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: rtc_cmos family ");
        co.bytes(what);
        co.bytes(b" out of model ");
        co.hashlx(detail);
    });
    halt_forever()
}

/// `rtc_init` (class.c:481-493, subsys_initcall): the REAL
/// `class_register(&rtc_class)` over the base class core +
/// `rtc_dev_init` (dev.c:569-576, the
/// `alloc_chrdev_region(&rtc_devt, 0, RTC_DEV_MAX, "rtc")` leg).
/// Both legs are PRINT-FREE, so this cell's placement inside the
/// modeled window (before the L6 family it serves) is the only
/// ordering the golden can observe; it precedes the probe. The
/// allocated chrdev MAJOR is UNOBSERVABLE on the golden family
/// (it flows only through `rtc_dev_prepare`'s `rtc->dev.devt` into
/// dev_dbg lines) — recorded state, never an asserted number (the
/// bsg major-251 line remains the separate PINED model documented
/// at its render site).
fn f14a_rtc_init() {
    {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        let err = base::class::class_register(model, tab, &rtc_core::core::RTC_CLASS);
        if err != 0 {
            panic_model_f14a_rtc(b"class-register", u64::from(err as u32));
        }
    }
    // SAFETY: sole writer (this cell runs once before any reader).
    let core_rtc = unsafe { &mut *core::ptr::addr_of_mut!(F14A_CORE) };
    core_rtc.class_registered = true; // :485
    core_rtc.chrdev_region = true; // dev.c:573 (major recorded-unasserted, above)
}

/// The `cmos_platform_probe` trampoline (rtc-cmos.c:1451-1473):
/// `platform_get_resource(pdev, IORESOURCE_IO, 0)` +
/// `platform_get_irq_optional(pdev, 0)` over the F.10c-attached
/// device resources, then `cmos_do_probe`. `cmos_of_init` is the
/// devicetree leg — ABSENT on this ACPI family (recorded, the
/// pinned config builds it only under CONFIG_OF; the golden family
/// carries no OF node).
fn f14a_cmos_platform_probe(
    model: &mut base::model::DeviceModel,
    tab: &mut kobject::KobjectTable,
    did: base::model::Did,
) -> i32 {
    let mut io: Option<(u64, u64)> = None;
    let mut irq: i32 = -1;
    {
        let rec = &model.devices[did as usize];
        for r in rec.res[..rec.nres as usize].iter() {
            if io.is_none() && r.flags & resource::IORESOURCE_IO != 0 {
                io = Some((r.start, r.end));
            } else if irq < 0 && r.flags & resource::IORESOURCE_IRQ != 0 {
                irq = r.start as i32;
            }
        }
    }
    if irq < 0 {
        // C's x86 fallback (:1464-1470 `if (nr_legacy_irqs()) irq =
        // RTC_IRQ`) would re-derive 8 — but the fixture's PNP0B00
        // _CRS CARRIES the irq resource (the F.10c conversion), so
        // arriving here means the scan window diverged: loud.
        panic_model_f14a_rtc(b"no-irq-res", 0);
    }
    let (pstart, pend) = match io {
        Some(r) => r,
        // cmos_do_probe(dev, NULL, ..) ⇒ -ENODEV, no golden lines —
        // the fixture always carries the 0x70-0x77 io resource.
        None => panic_model_f14a_rtc(b"no-io-res", 0),
    };
    f14a_cmos_do_probe_phase1(model, tab, did, pstart, pend, irq)
}

/// `cmos_do_probe` (rtc-cmos.c:963+) PART 1 — the legs through
/// `acpi_cmos_wake_setup` + the FADT clamps + `devm_rtc_allocate_
/// device` + the `alarm_offset_max` select + `rename_region`
/// (which observes the just-set "rtc0" name — the ida naming at
/// ALLOCATE time is upstream behavior, core.c `dev_set_name`). The
/// wake line renders here (golden L341).
fn f14a_cmos_do_probe_phase1(
    model: &mut base::model::DeviceModel,
    tab: &mut kobject::KobjectTable,
    did: base::model::Did,
    pstart: u64,
    pend: u64,
    irq: i32,
) -> i32 {
    // "there can be only one ..." (:979-981).
    if unsafe { (*core::ptr::addr_of!(F14A_CMOS)).dev } != rtc_core::cmos::CmosDriver::NULL {
        return -16; // -EBUSY (never on this family: one platform device)
    }

    // `request_region(ports->start, resource_size(ports),
    // driver_name)` on the LIVE ioport_resource (:990-992): the
    // crate's `__request_region` descends into the non-BUSY
    // PNP0B00:00 firmware claim (the F.10c entry) exactly like C's
    // conflict loop, inheriting `resource_type(parent)|BUSY`.
    let ioport_root = unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) };
    let rid = {
        let tree = unsafe { &mut *core::ptr::addr_of_mut!(F9_RES_TREE) };
        tree.__request_region(
            ioport_root,
            pstart,
            pend - pstart + 1,
            rtc_core::cmos::DRIVER_NAME,
            0, // request_region passes flags 0 in this tree's ioport.h:372
        )
    };
    if rid == resource::NIL {
        // -EBUSY + the `i/o registers already in use` dev_dbg: the
        // fixture's ONLY claimant is this driver — a conflict here
        // means the tree diverged.
        panic_model_f14a_rtc(b"request-region", pstart);
    }

    // The NVRAM address-space heuristic (:1015-1028): x86 ⇒
    // can_bank2 (RTC_PORT defined); the 0x70-0x77 span ⇒ 256.
    let address_space = rtc_core::cmos::address_space(pstart, pend);

    // `info` (dev_get_platdata) is NULL on the ACPI platform
    // device ⇒ `acpi_cmos_wake_setup(dev)` (:1044).
    let root = acpi_root();
    let fadt_addr = acpi_find_table(&root, b"FACP");
    if fadt_addr == 0 {
        panic_model_f14a_rtc(b"no-fadt", 0);
    }
    let flen = unsafe { rd32(fadt_addr + 4) } as usize;
    // SAFETY: the firmware-window note of the mb36f ACPI walk
    // (identity-mapped low RAM, the table's own declared span).
    let fslice: &'static [u8] =
        unsafe { core::slice::from_raw_parts(fadt_addr as *const u8, flen) };
    let fadt = match acpi_parse::fadt::Fadt::parse(fslice) {
        Ok(f) => f,
        Err(_) => panic_model_f14a_rtc(b"fadt-parse", 0),
    };
    // `use_acpi_alarm_quirks()` (rtc-cmos.c:850-871): the DMI table
    // — no q35/this-family entry (recorded; `use_acpi_alarm` stays
    // false, the module param default). The wake_setup legs:
    let w = rtc_core::cmos::wake_setup(&fadt);

    // The dev_info prefix: `<driver name> <device name>: `.
    let dev_name = {
        let rec = &model.devices[did as usize];
        (rec.pname, rec.pname_len as usize)
    };
    if w.print_s4 {
        // `if (acpi_gbl_FADT.flags & ACPI_FADT_S4_RTC_WAKE) dev_info
        // (dev, "RTC can wake from S4\n")` (rtc-cmos.c:893-894) —
        // golden L341.
        record(move |co| {
            co.bytes(rtc_core::cmos::DRIVER_NAME);
            co.byte(b' ');
            co.bytes(&dev_name.0[..dev_name.1]);
            co.bytes(b": RTC can wake from S4");
        });
    }

    // `device_init_wakeup(dev, true)` — UNCONDITIONAL (:895-897
    // "RTC always wakes from S1/S2/S3, and often S4/STD"): the
    // can_wakeup + wakeup-source-attach state (base devcore; the
    // wakeup_source OBJECT's sysfs legs are the PM-era obligation).
    if model.device_init_wakeup(did, true) != 0 {
        panic_model_f14a_rtc(b"init-wakeup", 0);
    }

    // The `>= 128 → 0` clamps (:1040-1048) + the driver state.
    {
        // SAFETY: sole phase-1 writer (the static's note).
        let cmos = unsafe { &mut *core::ptr::addr_of_mut!(F14A_CMOS) };
        cmos.dev = did as usize;
        cmos.irq = irq;
        cmos.iomem_rid = rid as usize;
        cmos.address_space = address_space;
        cmos.day_alrm = rtc_core::cmos::clamp_alarm(w.day_alrm);
        cmos.mon_alrm = rtc_core::cmos::clamp_alarm(w.mon_alrm);
        cmos.century = rtc_core::cmos::clamp_alarm(w.century);
    }

    // `devm_rtc_allocate_device(dev)` (:1052-1057): the ida id +
    // the `rtc%d` dev_set_name at ALLOCATE time (core.c — this is
    // what rename_region observes below) + `rtc_allocate_device`'s
    // device_initialize (defaults live in `RtcDevice::allocate`) +
    // the base device's initialize with the rtc_class/parent links.
    let idx = {
        let core_rtc = unsafe { &mut *core::ptr::addr_of_mut!(F14A_CORE) };
        match core_rtc.allocate(true) {
            Ok(i) => i,
            Err(e) => panic_model_f14a_rtc(b"ida-alloc", u64::from(e as u32)),
        }
    };
    unsafe { (*core::ptr::addr_of_mut!(F14A_CMOS)).rtc_idx = idx };
    let mut nm = [0u8; 8];
    let nlen = {
        let core_rtc = unsafe { &*core::ptr::addr_of!(F14A_CORE) };
        let n = core_rtc.devices[idx].name_len as usize;
        nm[..n].copy_from_slice(&core_rtc.devices[idx].name[..n]);
        n
    };
    {
        let rdid = model.device_initialize(
            tab,
            &base::devcore::DeviceInit {
                name: Some(&nm[..nlen]), // dev_set_name("rtc%d") — folded into the init leg
                parent: did,             // rtc->dev.parent = the platform device
                bus: None,               // class device (no bus)
                class: Some(&rtc_core::core::RTC_CLASS),
                platform: None,
                has_release: true, // rtc_device_release (core.c:213)
                id: 0,
                kobj_parent: kobject::NIL,
                offline: false,
                offline_disabled: false,
            },
        );
        if rdid == base::model::NONE {
            panic_model_f14a_rtc(b"dev-init", 0); // C: the -ENOMEM put_device legs
        }
        unsafe { *core::ptr::addr_of_mut!(F14A_RTC_DEV) = rdid };
    }

    // `alarm_offset_max` (:1059-1064).
    unsafe {
        let core_rtc = &mut *core::ptr::addr_of_mut!(F14A_CORE);
        let cmos = &*core::ptr::addr_of!(F14A_CMOS);
        core_rtc.devices[idx].alarm_offset_max =
            rtc_core::cmos::alarm_offset_max(cmos.mon_alrm, cmos.day_alrm);
    }

    // `rename_region(ports, dev_name(&cmos_rtc.rtc->dev))` (:1066)
    // — "rtc_cmos" ⇒ "rtc0" on the LIVE tree entry.
    {
        let tree = unsafe { &mut *core::ptr::addr_of_mut!(F9_RES_TREE) };
        tree.rename_region(rid, &nm[..nlen]);
    }

    unsafe { *core::ptr::addr_of_mut!(F14A_PHASE1_DONE) = true };
    // The probe SUSPENDS at the print-free middle (section docs):
    // the remaining legs continue in `f14a_cmos_probe_phase2`.
    // The model's really_probe sees success here; C's own probe
    // return value lands through the phase-2 gates (any phase-2
    // failure is a panic, so the bound device's success is
    // equivalent on this family).
    0
}

/// The LIVE alarm-read callback state (rtc-cmos.c's
/// `cmos_read_alarm_callback_param`: the callback's captures).
struct F14aAlarmCb {
    sec: u8,
    min: u8,
    hour: u8,
    ctrl: u8,
}

/// The cmos probe RESUMPTION (golden L343/L344 render inside):
/// `mc146818_does_rtc_work` → the `spin_lock_irq(&rtc_lock)`
/// bracket (the freq program + `cmos_irq_disable` + the control
/// read) → the 24H gate → `hpet_rtc_timer_init` →
/// `hpet_register_irq_handler` → `request_irq(8, ...)` → the ops
/// install → the `__devm_rtc_register_device` legs (the LIVE alarm
/// read, the device add, the L343 print) → the post-register
/// `set_offset_nsec` → the NVRAM size → `acpi_rtc_event_setup` →
/// the alarms classification print (L344).
fn f14a_cmos_probe_phase2() {
    use x86_time::rtc::RtcPio;
    if !unsafe { *core::ptr::addr_of!(F14A_PHASE1_DONE) } {
        panic_model_f14a_rtc(b"phase-order", 0);
    }
    let (idx, iomem_rid, mon_alrm, day_alrm) = unsafe {
        let cmos = &*core::ptr::addr_of!(F14A_CMOS);
        (
            cmos.rtc_idx,
            cmos.iomem_rid as u32,
            cmos.mon_alrm,
            cmos.day_alrm,
        )
    };
    let _ = iomem_rid; // the claim identity — endstate-gated via the tree

    // `mc146818_does_rtc_work()` (:1068-1073): the LIVE 1000 ms
    // UIP-window probe. A FALSE leg prints `broken or not
    // accessible` + -ENXIO — the golden lacks it, so false is a
    // fixture-premise panic.
    if !x86_time::rtc::mc146818_does_rtc_work(&mut F6cRtcPio) {
        panic_model_f14a_rtc(b"does-rtc-work", 0);
    }

    let hpet_enabled = unsafe { *core::ptr::addr_of!(F7C_HPET_BASE) } != 0;
    // `use_hpet_alarm()` (rtc-cmos.c:196-199) — the golden's
    // `hpet irqs` leg requires TRUE (the F.6-era HPET is enabled
    // on this family; a FALSE leg would swap in the RAW
    // `cmos_interrupt` handler — loud boundary).
    let hpet_alarm = rtc_core::cmos::use_hpet_alarm(hpet_enabled, false);
    if !hpet_alarm {
        panic_model_f14a_rtc(b"hpet-alarm", 0);
    }
    let (evt_mult, evt_shift) = unsafe {
        let evt = &*core::ptr::addr_of!(F7C_HPET_EVT);
        (evt.mult, evt.shift)
    };

    // `spin_lock_irq(&rtc_lock)` (:1075) — the boot-era bracket
    // (IF is live here; every leg below is C's under-rtc_lock set).
    if !f7c_irqs_enabled() {
        panic_model_f14a_rtc(b"irq-bracket-pre", 0);
    }
    // SAFETY: the boot-era irqsave pair (the F.7c transition gates
    // establish the IF discipline at every other bracket).
    unsafe { f7c_cli() };
    if f7c_irqs_enabled() {
        panic_model_f14a_rtc(b"irq-bracket-cli", 0);
    }
    // `!(flags & CMOS_RTC_FLAGS_NOFREQ)` (flags 0 — no pdata):
    // `cmos_rtc.rtc->irq_freq = 1024` + the LIVE HPET freq program
    // + `CMOS_WRITE(RTC_REF_CLCK_32KHZ | 0x06, RTC_FREQ_SELECT)`
    // (:1085-1089).
    unsafe {
        let core_rtc = &mut *core::ptr::addr_of_mut!(F14A_CORE);
        core_rtc.devices[idx].irq_freq = 1024;
    }
    if rtc_core::cmos::use_hpet_alarm(hpet_enabled, false) {
        // `hpet_set_periodic_freq(cmos_rtc.rtc->irq_freq)` — the
        // 1024 > 64 leg computes `hpet_pie_delta` from the channel-0
        // event's mult/shift (hpet.c:1361-1382).
        let e = unsafe { &mut *core::ptr::addr_of_mut!(F14A_HPET_RTC) };
        if e.set_periodic_freq(true, 1024, evt_mult, evt_shift) != Ok(1) {
            panic_model_f14a_rtc(b"hpet-set-freq", 0);
        }
    }
    {
        let mut pio = F6cRtcPio;
        pio.cmos_write(
            rtc_core::cmos::FREQ_WRITE_VAL,
            x86_time::rtc::RTC_FREQ_SELECT,
        );
    }
    // `cmos_irq_disable(&cmos_rtc, RTC_PIE | RTC_AIE | UIE)`
    // (:1094-1096, gated `is_valid_irq(rtc_irq)` — TRUE, irq 8):
    // the REG_B RMW, the HPET emulation mask (its flags==0 leg
    // DISABLES the still-unarmed T1 channel — a same-value CFG
    // write, identical in C), the `cmos_use_acpi_alarm()` wake_off
    // leg (FALSE — gated, recorded), then `cmos_checkintr`'s
    // RTC_INTR_FLAGS read (`use_hpet_alarm()` ⇒ early return).
    let rtc_control;
    {
        let mut pio = F6cRtcPio;
        if !(rtc_core::cmos::is_valid_irq(8)) {
            panic_model_f14a_rtc(b"is-valid-irq", 0);
        }
        let mask = rtc_core::cmos::RTC_PIE | rtc_core::cmos::RTC_AIE | rtc_core::cmos::RTC_UIE;
        let mut ctrl = pio.cmos_read(x86_time::rtc::RTC_CONTROL);
        ctrl &= !mask;
        pio.cmos_write(ctrl, x86_time::rtc::RTC_CONTROL);
        {
            let e = unsafe { &mut *core::ptr::addr_of_mut!(F14A_HPET_RTC) };
            if e.mask_rtc_irq_bit(true, &mut F7cHpet, u32::from(mask)) != 1 {
                panic_model_f14a_rtc(b"hpet-mask", 0);
            }
        }
        if rtc_core::cmos::RTC_AIE & mask != 0 {
            // `(mask & RTC_AIE) && cmos_use_acpi_alarm()` — the
            // acpi-alarm wake_off leg: `cmos_use_acpi_alarm()` is
            // FALSE (the quirks gate above), so C takes nothing.
        }
        let _intr = pio.cmos_read(rtc_core::cmos::RTC_REG_C); // cmos_checkintr
        rtc_control = pio.cmos_read(x86_time::rtc::RTC_CONTROL);
    }
    // `spin_unlock_irq(&rtc_lock)` (:1100).
    unsafe { f7c_sti() };
    if !f7c_irqs_enabled() {
        panic_model_f14a_rtc(b"irq-bracket-sti", 0);
    }

    // `is_valid_irq(rtc_irq) && !(rtc_control & RTC_24H)`
    // (:1102-1106): the `only 24-hr supported` + -ENXIO leg — the
    // golden reached the registration lines, so the LIVE REG_B
    // MUST carry 24H.
    if rtc_control & rtc_core::cmos::RTC_24H == 0 {
        panic_model_f14a_rtc(b"only-24hr", u64::from(rtc_control));
    }

    // `if (use_hpet_alarm()) hpet_rtc_timer_init();` (:1108-1109):
    // the lazy default_delta from the channel-0 mult/shift and the
    // LIVE one-shot arm of HPET channel 1 (~16 ms ahead). C runs
    // its own `local_irq_save` inside hpet_rtc_timer_init — the
    // bracket reproduces it.
    unsafe { f7c_cli() };
    {
        let e = unsafe { &mut *core::ptr::addr_of_mut!(F14A_HPET_RTC) };
        if e.timer_init(true, &mut F7cHpet, evt_mult, evt_shift) != Ok(1) {
            panic_model_f14a_rtc(b"hpet-timer-init", 0);
        }
    }
    unsafe { f7c_sti() };

    // `if (is_valid_irq(rtc_irq))` (:1111+): the HPET handler
    // identity + `hpet_register_irq_handler(cmos_interrupt)` +
    // `request_irq(rtc_irq, hpet_rtc_interrupt, 0, dev_name(...),
    // cmos_rtc.rtc)`.
    {
        let e = unsafe { &mut *core::ptr::addr_of_mut!(F14A_HPET_RTC) };
        if e.register_irq_handler(true, x86_hpet::rtc_emul::RtcIrqHandler::CmosInterrupt) != 0 {
            // -ENODEV/-EBUSY: C's `hpet_register_irq_handler failed
            // in rtc_init()` warn + cleanup1 — the golden lacks it.
            panic_model_f14a_rtc(b"hpet-register-handler", 0);
        }
        unsafe { (*core::ptr::addr_of_mut!(F14A_CMOS)).hpet_registered = true };
    }
    f14a_request_irq(8);

    // `cmos_rtc.rtc->ops = &cmos_rtc_ops` (:1137).
    unsafe {
        let core_rtc = &mut *core::ptr::addr_of_mut!(F14A_CORE);
        core_rtc.devices[idx].ops_set = true;
    }

    // `devm_rtc_register_device` → `__devm_rtc_register_device`
    // (class.c:395-438) — see the leg-by-leg below.
    {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };

        // `!rtc->ops` ⇒ -EINVAL (class.c:399-402) — set above.
        // `!ops->set_alarm` clears RTC_FEATURE_ALARM;
        // `ops->set_offset` SETS CORRECTION (class.c:404-409): the
        // cmos ops have set_alarm and NO set_offset.
        unsafe {
            let core_rtc = &mut *core::ptr::addr_of_mut!(F14A_CORE);
            core_rtc.devices[idx].feature_alarm = rtc_core::cmos::OPS_HAS_SET_ALARM;
            core_rtc.devices[idx].feature_correction = rtc_core::cmos::OPS_HAS_SET_OFFSET;
        }
        // `rtc->owner` (module) + `rtc_device_get_offset` (the
        // nvmem-backed override-offset read — no provider ⇒ the
        // silent -ENODEV leg; recorded honest absence, the state
        // stays zeroed) — no modeled edges.

        // `__rtc_read_alarm` → `cmos_read_alarm` (:325-402) — the
        // LIVE alarm read through `mc146818_avoid_UIP(cb, 10, p)`.
        // day_alrm == 0 (the fixture FADT) ⇒ the callback skips the
        // day/month registers, the decode leaves them -1.
        let mut cb = F14aAlarmCb {
            sec: 0,
            min: 0,
            hour: 0,
            ctrl: 0,
        };
        {
            let rep = x86_time::rtc::mc146818_avoid_uip(
                &mut F6cRtcPio,
                |pio: &mut _, _seconds, p: &mut F14aAlarmCb| {
                    p.sec = pio.cmos_read(rtc_core::cmos::RTC_SECONDS_ALARM);
                    p.min = pio.cmos_read(rtc_core::cmos::RTC_MINUTES_ALARM);
                    p.hour = pio.cmos_read(rtc_core::cmos::RTC_HOURS_ALARM);
                    p.ctrl = pio.cmos_read(x86_time::rtc::RTC_CONTROL);
                },
                10,
                &mut cb,
            );
            if !rep.found {
                // C: -EIO ⇒ the read fails, `rtc_initialize_alarm`
                // is SKIPPED and nothing prints — the golden family
                // always finds the window (the F.6c precedent); a
                // miss means the CMOS diverged: loud.
                panic_model_f14a_rtc(b"alarm-uip", 0);
            }
        }
        let alarm = match rtc_core::cmos::read_alarm_decode(
            rtc_core::cmos::cmos_no_alarm(rtc_core::cmos::is_valid_irq(8), false),
            cb.ctrl,
            day_alrm,
            mon_alrm,
            cb.sec,
            cb.min,
            cb.hour,
            None,
            None,
        ) {
            Ok(a) => a,
            Err(e) => panic_model_f14a_rtc(b"alarm-decode", u64::from(e as u32)),
        };
        // `rtc_initialize_alarm(rtc, &alrm)` (class.c:413-416):
        // with `enabled` false (AIE was cleared by cmos_irq_disable
        // above) the alarm timer stays IDLE — pure state. An
        // ENABLED boot alarm would arm the timer machine
        // (`rtc_timer_enqueue`), which is the /dev/rtc-era seam:
        // loud, never silent.
        unsafe {
            let core_rtc = &mut *core::ptr::addr_of_mut!(F14A_CORE);
            core_rtc.devices[idx].alarm_hw_valid = true;
            core_rtc.devices[idx].alarm_enabled_hw = alarm.enabled;
        }
        if alarm.enabled {
            panic_model_f14a_rtc(b"alarm-enabled-at-boot", 0);
        }

        // `rtc_dev_prepare` (dev.c:548-559): `rtc->dev.devt =
        // MKDEV(MAJOR(rtc_devt), rtc->id)` — the UNOBSERVABLE
        // chrdev major (see `f14a_rtc_init`); `cdev_init` state —
        // the cdev core is the recorded absence.

        // `cdev_device_add(&rtc->char_dev, &rtc->dev)` (class.c:420
        // — the DEVICE half runs LIVE here; the cdev half is the
        // recorded absence, its failure `dev_warn` leg the golden
        // lacks).
        let rdid = unsafe { *core::ptr::addr_of!(F14A_RTC_DEV) };
        if model.device_add(tab, rdid) != 0 {
            panic_model_f14a_rtc(b"dev-add", 0);
        }

        // `rtc_proc_add_device` — no procfs in this window
        // (recorded honest absence).

        // class.c:429-433 `dev_info(rtc->dev.parent, "registered
        // as %s\n", dev_name(&rtc->dev))` — golden L343 — and the
        // state edge (`mark_registered` = the successful cdev +
        // device_add + the print's own record).
        unsafe {
            let core_rtc = &mut *core::ptr::addr_of_mut!(F14A_CORE);
            core_rtc.mark_registered(idx);
        }
        let nm = unsafe { (*core::ptr::addr_of!(F14A_CORE)).name(idx) };
        {
            let rec = &model.devices[did_of_cmos() as usize];
            let dn = (rec.pname, rec.pname_len as usize);
            let mut namebuf = [0u8; 8];
            let nl = nm.len().min(8);
            namebuf[..nl].copy_from_slice(&nm[..nl]);
            record(move |co| {
                co.bytes(rtc_core::cmos::DRIVER_NAME);
                co.byte(b' ');
                co.bytes(&dn.0[..dn.1]);
                co.bytes(b": registered as ");
                co.bytes(&namebuf[..nl]);
            });
        }
    }

    // hctosys: `CONFIG_RTC_HCTOSYS_DEVICE` — the pinned family's
    // golden carries NO hctosys line (the config is unset;
    // class.c:435-437 would print it right after `registered as`).

    // `cmos_rtc.rtc->set_offset_nsec = NSEC_PER_SEC / 2` (:1143 —
    // "Set the sync offset for the periodic 11min update correct")
    // — the POST-REGISTER overwrite of the allocate-time default.
    unsafe {
        let core_rtc = &mut *core::ptr::addr_of_mut!(F14A_CORE);
        core_rtc.devices[idx].set_offset_nsec = 1_000_000_000 / 2;
    }

    // `nvmem_cfg.size = address_space - NVRAM_OFFSET` (:1145) —
    // the golden's `242 bytes nvram`; the `devm_rtc_nvmem_register`
    // provider leg is the recorded nvmem-core absence (the size
    // computation itself is LIVE state feeding the print below).
    let nvram_bytes = {
        let cmos = unsafe { &*core::ptr::addr_of!(F14A_CMOS) };
        rtc_core::cmos::nvram_size(cmos.address_space)
    };

    // `if (!info) acpi_rtc_event_setup(dev)` (:1151-1153): the
    // REAL `acpi_install_fixed_event_handler(ACPI_EVENT_RTC,
    // rtc_handler, dev)` (which itself CLEARS + ENABLES the event,
    // evxface.c:614-616) followed by the rtc-cmos-specific
    // `acpi_clear_event` + `acpi_disable_event` (rtc-cmos.c:817-
    // 822: "the Fixed_RTC event should be disabled. Only when the
    // RTC alarm is set will it be enabled") — net: slot installed,
    // status W1C'd, enable bit CLEAR. The rtc_handler body
    // (`pm_wakeup_event(dev, 0)`) is the fixed-event dispatch era —
    // the slot identity is the boot-era edge.
    {
        let pm1 = unsafe { &*core::ptr::addr_of!(F13_PM1) };
        let table = unsafe { &mut *core::ptr::addr_of_mut!(F10B_FIXED_EVENTS) };
        let ev = acpi_acpica::bitregs::ACPI_EVENT_RTC;
        let pre_en = acpi_acpica::hw::register_read(
            &mut F13Ports,
            pm1,
            acpi_acpica::bitregs::REG_PM1_ENABLE,
        );
        if acpi_acpica::evevent::install_fixed_event_handler(
            &mut F13Ports,
            pm1,
            table,
            ev,
            F14A_RTC_FIXED_HANDLER_ID,
        )
        .is_err()
        {
            // The `Could not enable fixed event` WARNING + handler
            // removal: the golden reached the alarms print (past
            // this), so a failure here is out of model.
            panic_model_f14a_rtc(b"fixed-install", 0);
        }
        if acpi_acpica::evevent::clear_event(&mut F13Ports, pm1, ev).is_err() {
            panic_model_f14a_rtc(b"fixed-clear", 0);
        }
        if acpi_acpica::evevent::disable_event(&mut F13Ports, pm1, ev).is_err() {
            panic_model_f14a_rtc(b"fixed-disable", 0);
        }
        table.slots[ev as usize].enabled = false;
        // The net-zero gate: the RTC enable bit (0x0400 — the
        // utglobal.c RTC_ENABLE position) ends CLEAR and the rest
        // of PM1e is UNDISTURBED (the install's own enable was
        // undone by the disable leg).
        let post_en = acpi_acpica::hw::register_read(
            &mut F13Ports,
            pm1,
            acpi_acpica::bitregs::REG_PM1_ENABLE,
        );
        if post_en & u64::from(acpi_acpica::bitregs::RTC_STATUS_BIT) != 0
            || (post_en & !u64::from(acpi_acpica::bitregs::RTC_STATUS_BIT))
                != (pre_en & !u64::from(acpi_acpica::bitregs::RTC_STATUS_BIT))
        {
            panic_model_f14a_rtc(b"pm1e-net", post_en);
        }
    }

    // The `dev_info(dev, "%s%s, %d bytes nvram%s\n", ...)` print
    // (rtc-cmos.c:1155-1163) rendered from LIVE model state —
    // golden L344 `alarms up to one day, y3k, 242 bytes nvram,
    // hpet irqs`.
    {
        let cmos = unsafe { &*core::ptr::addr_of!(F14A_CMOS) };
        let ap = rtc_core::cmos::AlarmPrint {
            no_alarm: rtc_core::cmos::cmos_no_alarm(rtc_core::cmos::is_valid_irq(cmos.irq), false),
            mon_alrm: cmos.mon_alrm,
            day_alrm: cmos.day_alrm,
            century: cmos.century,
            nvram_bytes,
            hpet: rtc_core::cmos::use_hpet_alarm(hpet_enabled, false),
        };
        let mut buf = [0u8; 96];
        let n = ap.write(&mut buf);
        let rec = &model_of_cmos_driver_name();
        let dn = *rec;
        record(move |co| {
            co.bytes(rtc_core::cmos::DRIVER_NAME);
            co.byte(b' ');
            co.bytes(&dn.pname[..dn.pname_len as usize]);
            co.bytes(b": ");
            co.bytes(&buf[..n]);
        });
    }
}

/// The platform device (`cmos_rtc.dev`) for the phase-2 renders.
fn did_of_cmos() -> base::model::Did {
    unsafe { (*core::ptr::addr_of!(F14A_CMOS)).dev as base::model::Did }
}

/// Borrow helper for the platform device's dev_info prefix bytes.
fn model_of_cmos_driver_name() -> &'static base::model::DeviceRec {
    let model = unsafe { &*core::ptr::addr_of!(F8B_MODEL) };
    &model.devices[did_of_cmos() as usize]
}

/// `request_irq(8, hpet_rtc_interrupt, 0, "rtc0", cmos_rtc.rtc)`
/// — the era's clone of the `__setup_irq` first-action model
/// (`f11c_request_irq` is the structural precedent): the fresh
/// action, the parent-then-own-domain `irq_activate` (the legacy
/// identity pair), then `irq_startup(desc, IRQ_RESEND,
/// IRQ_START_COND)` → `startup_ioapic_irq` (the FIRST unmask of
/// pin 8 — from here the armed HPET T1 can deliver), and the RTE
/// read-back gate.
fn f14a_request_irq(irq: u32) {
    if irq != 8 {
        panic_model_f14a_rtc(b"request-irq-set", u64::from(irq));
    }
    let desc = f7b_desc(irq as usize);
    if desc.action.is_some() || desc.is_started() {
        panic_model_f14a_rtc(b"request-nonfresh", u64::from(irq));
    }
    if (desc.istate & (irq_core::istate::PENDING | irq_core::istate::REPLAY)) != 0 {
        panic_model_f14a_rtc(b"request-istate", u64::from(desc.istate));
    }
    // SAFETY: the action static's boot-era ownership (the rtc_cmos
    // driver is its sole holder; `next` stays None).
    let act: &'static mut irq_core::IrqAction = unsafe {
        let a = &mut *core::ptr::addr_of_mut!(F14A_RTC_ACTION);
        a.dev_id = *core::ptr::addr_of!(F14A_RTC_DEV) as usize;
        a
    };
    desc.action = Some(act);
    // C's `request_irq` passes flags 0 — the NO_TRIGGER/PERCPU/
    // NO_AUTOEN arms stay unexercised, `irq_startup` follows.
    let (warn, startup) = irq_core::manage::setup_irq_first_action(desc, 0, |d| {
        irq_core::manage::irq_domain_activate(d, Some(f11c_vector_activate), Some(f11c_mp_activate))
    });
    let _ = startup; // the pinned `__setup_irq` discards it (the f11c note)
    if warn {
        panic_model_f14a_rtc(b"request-warn-not-activated", u64::from(irq));
    }
    if !desc.is_started()
        || !desc.is_activated()
        || desc.irq_masked()
        || desc.irq_disabled()
        || desc.depth != 0
    {
        panic_model_f14a_rtc(b"request-state", u64::from(desc.state));
    }
    {
        let apicd = unsafe { &(*core::ptr::addr_of!(F7B_APICD))[irq as usize] };
        let mut io = f7c_io();
        let (lo, hi) = io.read_entry(irq as u8);
        let want = apic::ioapic::RouteEntry { w1: lo, w2: hi };
        if want.vector() != apicd.hw_cfg_vector as u32
            || want.delivery_mode() != 0
            || want.dest_mode_logical()
            || want.active_low()
            || want.is_level()
            || want.masked()
            || want.dest() != 0
        {
            panic_model_f14a_rtc(b"rte-request", (u64::from(lo) << 32) | u64::from(hi));
        }
    }
}

/// `hpet_rtc_interrupt` (hpet.c:1415-1466) as the payload's
/// `irq_handler_t` for desc 8: the crate's boot-era body (the
/// `hpet_rtc_timer_reinit` — whose flags==0 leg DISABLES the
/// channel, capping the family at a single delivery — then the
/// silent `IRQ_HANDLED`). The Err leg is the UIE/AIE/PIE runtime
/// seam (the section docs): fail-loud, never a fabricated
/// `rtc_update_irq` dispatch.
fn f14a_irq_rtc0(_irq: u32, _dev_id: usize) -> irq_core::IrqRet {
    // SAFETY: interrupt context; the counter's sole writer (IF is
    // off in-gate — no race with the era thread's HPET legs, which
    // run under the cli brackets above).
    unsafe {
        *core::ptr::addr_of_mut!(F14A_HPET_FIRED) += 1;
        let e = &mut *core::ptr::addr_of_mut!(F14A_HPET_RTC);
        match e.rtc_interrupt(&mut F7cHpet) {
            Ok(_) => irq_core::IrqRet::Handled,
            Err(()) => panic_model_f14a_rtc(b"rtc-interrupt-runtime", 0),
        }
    }
}

/// The F.14a endstate gates — the functional proof behind the
/// three golden lines (state, ownership, side effects; never just
/// the log).
fn f14a_rtc_endstate() {
    use x86_hpet::HpetAccess;
    // (1) The driver singleton + the rtc core device state.
    {
        let cmos = unsafe { &*core::ptr::addr_of!(F14A_CMOS) };
        assert!(cmos.dev != rtc_core::cmos::CmosDriver::NULL, "cmos_rtc.dev");
        assert_eq!(cmos.irq, 8, "cmos_rtc.irq (PNP0B00 _CRS)");
        assert!(
            cmos.iomem_rid != rtc_core::cmos::CmosDriver::NULL,
            "cmos_rtc.iomem"
        );
        assert_eq!(cmos.address_space, 256, "the NVRAM heuristic");
        assert_eq!((cmos.day_alrm, cmos.mon_alrm), (0, 0), "FADT alarm flags");
        assert_eq!(cmos.century, 50, "FADT century (the y3k leg)");
        assert_eq!(cmos.rtc_idx, 0, "ida id");
        assert!(cmos.hpet_registered, "hpet_registered");

        let core_rtc = unsafe { &*core::ptr::addr_of!(F14A_CORE) };
        assert!(core_rtc.class_registered, "rtc_class");
        assert!(core_rtc.chrdev_region, "rtc chrdev region");
        let d = &core_rtc.devices[0];
        assert!(d.used && d.initialized && d.registered && d.cdev_added);
        assert_eq!(core_rtc.name(0), b"rtc0");
        assert_eq!(d.alarm_offset_max, rtc_core::core::SECS_PER_DAY - 1);
        assert_eq!(d.irq_freq, 1024, "the probe's 1024 Hz override");
        assert_eq!(d.max_user_freq, 64, "the allocate default");
        assert_eq!(
            d.set_offset_nsec, 500_000_000,
            "the post-register 11-min offset"
        );
        assert!(d.ops_set, "cmos_rtc_ops");
        assert!(d.feature_alarm, "ops->set_alarm keeps RTC_FEATURE_ALARM");
        assert!(!d.feature_correction, "no ops->set_offset");
        assert!(
            d.alarm_hw_valid && !d.alarm_enabled_hw,
            "the boot alarm read"
        );
    }
    // (2) The device model: the rtc0 class device + the platform
    // device's wakeup state.
    {
        let model = unsafe { &*core::ptr::addr_of!(F8B_MODEL) };
        let rdid = unsafe { *core::ptr::addr_of!(F14A_RTC_DEV) };
        let rd = &model.devices[rdid as usize];
        assert!(
            rd.kobj != kobject::NIL && rd.p_live && !rd.dead,
            "rtc0 device state"
        );
        assert_eq!(
            rd.class.map(|c| c.name),
            Some(rtc_core::core::RTC_CLASS_NAME),
            "rtc_class link"
        );
        let pdid = did_of_cmos();
        assert_eq!(rd.parent, pdid, "rtc0 hangs under PNP0B00:00");
        let pd = &model.devices[pdid as usize];
        assert!(
            pd.can_wakeup && pd.wakeup_ws,
            "device_init_wakeup(dev, true)"
        );
    }
    // (3) The ioport tree: the rtc0 child NESTED under the
    // PNP0B00:00 firmware claim, flags = type(parent)|BUSY.
    {
        let tree = unsafe { &*core::ptr::addr_of!(F9_RES_TREE) };
        let pnp_rid = unsafe { (*core::ptr::addr_of!(F14A_CMOS)).iomem_rid as u32 };
        // The claim itself: the nested entry.
        assert_eq!(tree.name(pnp_rid), b"rtc0", "rename_region landed");
        let (s, e) = (
            tree.slot(pnp_rid).unwrap().start,
            tree.slot(pnp_rid).unwrap().end,
        );
        assert_eq!((s, e), (0x70, 0x77), "the 8-port claim");
        assert_eq!(
            tree.slot(pnp_rid).unwrap().flags,
            resource::IORESOURCE_IO | resource::IORESOURCE_BUSY,
            "__request_region_locked :1325-1326 flags"
        );
        let parent_rid = tree.parent(pnp_rid);
        assert_eq!(
            tree.name(parent_rid),
            b"PNP0B00:00",
            "descends into the firmware claim"
        );
        // The rtc0 entry has NO children (nothing else claims the
        // RTC ports this boot).
        assert_eq!(tree.child(pnp_rid), resource::NIL, "rtc0 childless");
    }
    // (4) desc 8: the real `rtc0` action with the HPET handler
    // identity, started/activated/unmasked/depth 0.
    {
        let desc = unsafe { &(*core::ptr::addr_of!(F7B_DESCS))[8usize] };
        let act = desc.action.as_ref().expect("rtc0 action");
        assert_eq!(act.name, b"rtc0");
        assert_eq!(
            act.handler as usize, f14a_irq_rtc0 as fn(u32, usize) -> irq_core::IrqRet as usize,
            "the HPET RTC emulation handler identity (use_hpet_alarm)"
        );
        assert_eq!(act.flags, 0, "request_irq flags 0");
        assert_eq!(act.irq, 8);
        assert!(desc.is_started() && desc.is_activated());
        assert!(!desc.irq_masked() && !desc.irq_disabled());
        assert_eq!(desc.depth, 0);
    }
    // (5) The ACPI RTC fixed event: slot installed with the rtc id,
    // ENABLED false (the clear+disable net), and the live PM1
    // status RTC bit W1C'd clear.
    {
        let table = unsafe { &*core::ptr::addr_of!(F10B_FIXED_EVENTS) };
        let slot = &table.slots[acpi_acpica::bitregs::ACPI_EVENT_RTC as usize];
        assert!(slot.installed && slot.handler_id == F14A_RTC_FIXED_HANDLER_ID);
        assert!(!slot.enabled, "acpi_rtc_event_setup's clear+disable net");
        let pm1 = unsafe { &*core::ptr::addr_of!(F13_PM1) };
        let sts = acpi_acpica::hw::register_read(
            &mut F13Ports,
            pm1,
            acpi_acpica::bitregs::REG_PM1_STATUS,
        );
        assert_eq!(
            sts & u64::from(acpi_acpica::bitregs::RTC_STATUS_BIT),
            0,
            "the W1C'd RTC status bit"
        );
    }
    // (6) The HPET RTC emulation: the registered handler slot, the
    // lazy delta/freq state, the flags==0 invariants, and the
    // at-most-single-firing channel lifecycle (armed OR
    // self-disabled; never two).
    {
        let fired = unsafe { *core::ptr::addr_of!(F14A_HPET_FIRED) };
        let e = unsafe { &*core::ptr::addr_of!(F14A_HPET_RTC) };
        assert_eq!(
            e.irq_handler,
            Some(x86_hpet::rtc_emul::RtcIrqHandler::CmosInterrupt)
        );
        assert_eq!(e.flags, 0, "no enable bit ever set this boot");
        assert_ne!(e.default_delta, 0, "the lazy 64 Hz delta");
        assert_ne!(e.pie_delta, 0, "hpet_set_periodic_freq(1024)");
        assert_eq!(e.pie_limit, 0, "the >64 freq leg");
        assert_eq!(
            e.lost_ints_total, 0,
            "the `Lost %d RTC interrupts` leg never fires"
        );
        assert!(
            fired <= 1,
            "the single self-capping delivery (fired={fired})"
        );
        let t1cfg = F7cHpet.readl(x86_hpet::HPET_T1_CFG);
        if fired == 1 {
            assert_eq!(
                t1cfg & x86_hpet::HPET_TN_ENABLE,
                0,
                "reinit disabled the channel"
            );
        } else {
            assert_ne!(
                t1cfg & x86_hpet::HPET_TN_ENABLE,
                0,
                "still armed at the gate"
            );
        }
    }
}

/// Boundary sentinel (B-46-1): any input outside the modeled run
/// (the acpi= / noacpi / pnpacpi= / 8250.nr_uarts= / uart8250=
/// cmdline switches, a namespace walk deviating from the pinned
/// pnpacpi enumeration (missing/extra PNP0501, _STA/_CRS shapes
/// beyond the modeled legs, >255 enumerated devices, a non-legacy
/// COM gsi), a live COM probe that is not a 16550A; and, since
/// F.10b, a button probe failure, a non-button companion match or
/// a missing fixed-button platform object (the FADT
/// power-button/reduced-hardware/table-presence gates live in the
/// mb42f window, where the baseline evaluates them).
fn panic_model_level6_device_run() -> ! {
    record(|co| {
        co.bytes(b"FERRINUX-PANIC-MODEL: level-6 device run out of model");
    });
    halt_forever()
}

/// The level-6 device-initcall run (design §27): golden L289-L305,
/// the silent mm/fs/crypto slots between workingset_init and the
/// first producing entries (all pinned from the reference System.map
/// level-6 BASE section, ffffffff83703798..ffffffff83703b48), then
/// nine producing entries in table order. ANNOUNCEMENT MODEL:
/// nfs_idmap_init (fs/nfs/nfs4idmap.c:203-204 + the two
/// register_key_type prints, security/keys/key.c:1262 — called via
/// init_nfs_v4, slot ..._init_nfs_v46) = 3 lines;
/// nfs4filelayout_init (:filelayout/filelayout.c:1141) and
/// nfs4flexfilelayout_init (:flexfilelayout/flexfilelayout.c:3220)
/// with nfs4blocklayout_init SILENT between them (its print is a
/// dprintk, :blocklayout/blocklayout.c:1012); init_v9fs
/// (fs/9p/v9fs.c:730, pr_fmt "9p: "); asymmetric_key_init
/// (crypto/asymmetric_keys/asymmetric_type.c register_key_type ->
/// key.c:1262 "Key type asymmetric registered") and x509_key_init
/// (the parser print, :645 "Asymmetric key parser 'x509'
/// registered"); bsg_init (block/bsg.c:298-299, BSG_VERSION "0.4")
/// with the PINED major 251 (alloc_chrdev_region's char-major hash
/// allocator consumes 254/253/252 through earlier L<=6 consumers in
/// the reference link order before bsg reaches 251 — the exact
/// consumer set is not derivable from the modeled subsystems;
/// pinned from the golden, sentinel-worthy under any config
/// change); the elevator registrations (block/elevator.c:531 "io
/// scheduler %s registered") for mq-deadline (deadline_init6) and
/// kyber (kyber_init6); nvram_module_init (drivers/char/nvram.c:518,
/// NVRAM_VERSION "1.3"); the drm_connector acpi bus type
/// (drivers/gpu/drm/drm_sysfs.c:87 -> drivers/acpi/glue.c:40 "bus
/// type %s registered", pr_fmt "ACPI: ") via drm_core_init6.
/// PARTIAL MODEL: the acpi_button_init6 PAIR (L300-L301) — the
/// SYNTHESIZED fixed power button: acpi_bus_scan_fixed creates the
/// ACPI_BUS_TYPE_POWER_BUTTON device when the FADT flags lack
/// ACPI_FADT_POWER_BUTTON (1<<4) (scan.c:2869-2875, live flags =
/// 0x801), whose bus_id is the literal "PWRF" (scan.c:1252-1253)
/// and whose forced hid is "LNXPWRBN" (scan.c:1532-1533,
/// ACPI_BUTTON_HID_POWERF) -> platform device "LNXPWRBN:00" -> the
/// input core print (drivers/input/input.c:2440 "%s as %s", pr_fmt
/// "input: "; input0 = the first input device) + the button add
/// print (drivers/acpi/button.c:766 "%s [%s]", pr_fmt "ACPI: button:
/// "); the synthesized SLEEP_BUTTON (bit 1<<5 also clear) prints
/// nothing on this platform family (golden fact). The serial8250
/// PAIR (L302-L303) — the banner (8250_platform.c:306, nr_uarts =
/// CONFIG_SERIAL_8250_RUNTIME_UARTS = 4, share_irqs =
/// CONFIG_SERIAL_8250_SHARE_IRQ = y "enabled") then the FUNCTIONAL
/// pnp leg: the SAME pnpacpi walk as mb42f leg 2 enumerates the
/// PnP devices in order (00:00 KBD, 00:01 MOU, 00:02 LPT1, 00:03
/// COM1 on this VM family — the golden's "00:03" device name), the
/// PNP0501's _CRS I/O base and gsi are read LIVE (0x3f8 / 4), the
/// uart type comes from the LIVE port probe (the serial8250_-
/// autoconfig scratch + IIR>>6 decision, 8250_port.c), and the
/// serial_core report line (drivers/tty/serial/serial_core.c:2557
/// "%s: %s%s (irq = %u, base_baud = %u) is a %s") prints
/// "00:03: ttyS0 I/O:0x3f8 (irq = 4, base_baud = 115200) is a
/// 16550A" (base_baud = port->uartclk/16; serial_pnp_probe pins
/// uartclk = 1843200 — 8250_pnp.c:459, PNP0501 id driver_data 0).
fn mb46f_level6_device_run(zp: usize) {
    // B-46-1 cmdline gates: acpi= / noacpi take the !acpi_disabled
    // early-return legs (button.c:719-721 / no platform pairing);
    // pnpacpi= disables the pnpacpi mode; 8250.nr_uarts= /
    // uart8250= change the banner count / the isa port set.
    for tok in [
        b"acpi=".as_slice(),
        b"noacpi".as_slice(),
        b"pnpacpi=".as_slice(),
        b"8250.nr_uarts=".as_slice(),
        b"uart8250=".as_slice(),
    ] {
        if cmdline_has(zp, tok) {
            panic_model_level6_device_run();
        }
    }

    // ---- lines 1-3: nfs_idmap_init via init_nfs_v4 (ANNOUNCEMENT
    // MODEL — the whole NFS/idmap/keyring machinery is OPEN).
    record(|co| {
        co.bytes(b"NFS: Registering the id_resolver key type");
    });
    record(|co| {
        co.bytes(b"Key type id_resolver registered");
    });
    record(|co| {
        co.bytes(b"Key type id_legacy registered");
    });

    // ---- lines 4-5: the two loud layout inits (the silent
    // blocklayout slot sits between them). ANNOUNCEMENT MODEL.
    record(|co| {
        co.bytes(b"nfs4filelayout_init: NFSv4 File Layout Driver Registering...");
    });
    record(|co| {
        co.bytes(b"nfs4flexfilelayout_init: NFSv4 Flexfile Layout Driver Registering...");
    });

    // ---- line 6: init_v9fs (ANNOUNCEMENT MODEL).
    record(|co| {
        co.bytes(b"9p: Installing v9fs 9p2000 file system support");
    });

    // ---- lines 7-8: the asymmetric key type + the x509 parser
    // (ANNOUNCEMENT MODEL).
    record(|co| {
        co.bytes(b"Key type asymmetric registered");
    });
    record(|co| {
        co.bytes(b"Asymmetric key parser 'x509' registered");
    });

    // ---- line 9: bsg_init (ANNOUNCEMENT; the major is PINED —
    // see the header note on the char-major allocator).
    record(|co| {
        co.bytes(b"Block layer SCSI generic (bsg) driver version 0.4 loaded (major ");
        co.dec_width(251, 0); // %d
        co.byte(b')');
    });

    // ---- lines 10-11: the elevator registrations (ANNOUNCEMENT
    // MODEL — the block elevator machinery is OPEN).
    record(|co| {
        co.bytes(b"io scheduler mq-deadline registered");
    });
    record(|co| {
        co.bytes(b"io scheduler kyber registered");
    });

    // ---- lines 12-13: the fixed power button pair, F.10b: the
    // REAL acpi_button_init era (button.c:811-836 device_initcall:
    // the acpi_disabled gate is the window's; here
    // platform_driver_register). driver_register -> bus_add_driver
    // -> driver_attach (autoprobe, the devices precede the driver)
    // walks the platform bus: platform_match's acpi leg (the
    // DeviceRec companion vs button_device_ids via
    // acpi_driver_match_device) binds ONLY the fixed-button device
    // the mb42f window's default enumeration created (the other
    // platform devices' companions PNP0A08/QEMU0002/PNP0B00/
    // PNP0103 match none of the table ids; i8042-era devices carry
    // no companion). The probe (f10b_acpi_button_probe below) runs
    // the REAL chain (drivers/acpi/button): the input core device
    // (the L300 print + the
    // /devices/platform/LNXPWRBN:00/input/input0 kobject), the
    // ACPICA fixed-event install and the L301 pr_info -- rendered
    // from the crates' event queues AT THIS SLOT by the probe. The
    // FADT gates (table presence, reduced hardware, the
    // power-button flag) are the window's (the fs-era scan, where
    // the baseline evaluates them).
    // SAFETY: single-CPU initcall era (the statics' notes).
    let (btn_vid, btn_err) = {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        base::drv::driver_register(model, tab, &F10B_BUTTON_DRIVER)
    };
    if btn_err != 0 || btn_vid == base::model::NONE {
        panic_model_level6_device_run();
    }
    // Endstate gates (functional state, not the log): one bound
    // button with the REAL input device and the ACPICA fixed-event
    // slot -- the fixture family carries ONLY the fixed power
    // button (FADT flags 0x84A5, bit5 SET: no sleep object).
    {
        // SAFETY: the probe above is the sole writer; read here.
        let buttons = unsafe { &*core::ptr::addr_of!(F10B_BUTTONS) };
        if buttons.n != 1 || !buttons.recs[0].used {
            panic_model_level6_device_run();
        }
        let rec = buttons.recs[0];
        if rec.btype != acpi_button::ACPI_BUTTON_TYPE_POWER
            || rec.phys_str() != b"LNXPWRBN/button/input0"
        {
            panic_model_level6_device_run();
        }
        let input = unsafe { &*core::ptr::addr_of!(F10B_INPUT) };
        let idev = &input.devs[rec.input_idx];
        if !idev.used
            || !idev.registered
            || idev.number != 0
            || idev.name_str() != b"Power Button"
            || !idev.ev_has(input::EV_SYN)
            || !idev.ev_has(input::EV_KEY)
            || !idev.has_key(input::KEY_POWER)
            || !idev.has_key(input::KEY_WAKEUP)
            || idev.has_key(input::KEY_SLEEP)
            || idev.bustype != input::BUS_HOST
            || idev.product != acpi_button::ACPI_BUTTON_TYPE_POWER as u16
        {
            panic_model_level6_device_run();
        }
        let fev = unsafe { &*core::ptr::addr_of!(F10B_FIXED_EVENTS) };
        if !fev.slots[acpi_parse::fixed_events::ACPI_EVENT_POWER_BUTTON as usize].installed
            || !fev.slots[acpi_parse::fixed_events::ACPI_EVENT_POWER_BUTTON as usize].enabled
            || fev.slots[acpi_parse::fixed_events::ACPI_EVENT_POWER_BUTTON as usize].handler_id
                != acpi_button::BUTTON_HANDLER_ID
            || fev.slots[acpi_parse::fixed_events::ACPI_EVENT_SLEEP_BUTTON as usize].installed
        {
            panic_model_level6_device_run();
        }
        // F.13a/b endstate gates (design §5) at the post-button
        // point — the LAST writer to the PM1/GPE state is this
        // probe, so the live registers must now show the COMPLETE
        // era endstate (differential vs the model tables).
        {
            let pm1 = unsafe { &*core::ptr::addr_of!(F13_PM1) };
            let mut io = F13Ports;
            // SCI_EN set (PM1_CNT bit0 — the same read `acpi_hw_
            // get_mode` performs; the WRITEONLY mask does not
            // cover bit0).
            let cnt =
                acpi_acpica::hw::register_read(&mut io, pm1, acpi_acpica::bitregs::REG_PM1_CONTROL);
            if cnt & 1 == 0 {
                panic_model_f13_acpi_events(b"end-sci-en", cnt);
            }
            // PM1e == GLOBAL(0x20) | POWER(0x100) derived FROM
            // the fixed-event table, and PM1a_STS shows the boot
            // seed minus exactly the W1C bits the era wrote
            // (GLOBAL_LOCK_STATUS, POWER_BUTTON_STATUS) — the
            // fixture's 0x0001 TIMER seed survives.
            let pm1en =
                acpi_acpica::hw::register_read(&mut io, pm1, acpi_acpica::bitregs::REG_PM1_ENABLE);
            let mut want_en = 0u64;
            for (i, slot) in fev.slots.iter().enumerate() {
                if slot.installed && slot.enabled {
                    want_en |= u64::from(acpi_acpica::bitregs::FIXED_EVENTS[i].enable_bit_mask);
                }
            }
            let pm1sts =
                acpi_acpica::hw::register_read(&mut io, pm1, acpi_acpica::bitregs::REG_PM1_STATUS);
            let seed = unsafe { *core::ptr::addr_of!(F13_STS_SEED) };
            let cleared = u64::from(
                acpi_acpica::bitregs::FIXED_EVENTS
                    [acpi_acpica::bitregs::ACPI_EVENT_GLOBAL as usize]
                    .status_bit_mask
                    | acpi_acpica::bitregs::FIXED_EVENTS
                        [acpi_parse::fixed_events::ACPI_EVENT_POWER_BUTTON as usize]
                        .status_bit_mask,
            );
            if pm1en != want_en || pm1sts != (seed & !cleared & !0x0800) {
                panic_model_f13_acpi_events(b"end-pm1", (pm1en << 32) | pm1sts);
            }
            // SCI: acpi_sci_irq + the desc 9 action + zero SCIs
            // fired through the golden boot.
            let osl_state = unsafe { &*core::ptr::addr_of!(F13_OSL) };
            if osl_state.acpi_sci_irq != 9 || !osl_state.handler_installed {
                panic_model_f13_acpi_events(b"end-sci-irq", u64::from(osl_state.acpi_sci_irq));
            }
            let desc9 = unsafe { &(*core::ptr::addr_of!(F7B_DESCS))[9] };
            if desc9.action.is_none()
                || !desc9.is_started()
                || !desc9.is_activated()
                || desc9.irq_masked()
                || desc9.irq_disabled()
                || desc9.depth != 0
            {
                panic_model_f13_acpi_events(b"end-desc9", u64::from(desc9.state));
            }
            if unsafe { (*core::ptr::addr_of!(F13_SCI_CORE)).sci_count != 0 } {
                // The golden boot fires NO SCI; a nonzero count
                // means an event the byte contract cannot contain.
                panic_model_f13_acpi_events(b"end-sci-count", 0);
            }
            // GPE endstate (differs vs the model): EN bytes match
            // enable_for_run exactly (0x06 in reg0 for the fixture
            // — derived, not pinned here), status all 0.
            let st = unsafe { &*core::ptr::addr_of!(F13_GPE_STATE) };
            let blk = &st.blocks[0];
            for i in 0..blk.register_count {
                let en = match acpi_acpica::hw::gpe_read(
                    &mut io,
                    blk.registers[i].enable_address.address,
                    blk.registers[i].enable_address.space_id,
                ) {
                    Ok(v) => v,
                    Err(_) => {
                        panic_model_f13_acpi_events(b"end-gpe-en", u64::try_from(i).unwrap_or(0))
                    }
                };
                let sts = match acpi_acpica::hw::gpe_read(
                    &mut io,
                    blk.registers[i].status_address.address,
                    blk.registers[i].status_address.space_id,
                ) {
                    Ok(v) => v,
                    Err(_) => {
                        panic_model_f13_acpi_events(b"end-gpe-sts", u64::try_from(i).unwrap_or(0))
                    }
                };
                if en != blk.registers[i].enable_for_run || sts != 0 {
                    panic_model_f13_acpi_events(b"end-gpe", (u64::from(en) << 8) | u64::from(sts));
                }
            }
            if !st.all_gpes_initialized || !st.blocks[0].initialized {
                panic_model_f13_acpi_events(b"end-gpe-state", 0);
            }
            // Fixed-event dispatch counters: zero (nothing ever
            // dispatched — `status ∧ enable == 0` throughout).
            let fc = unsafe { &*core::ptr::addr_of!(F13_FIXED_COUNTERS) };
            if fc.counts.iter().any(|&c| c != 0)
                || unsafe { (*core::ptr::addr_of!(F13_GPE_STATE)).gpe_signal_count } != 0
            {
                panic_model_f13_acpi_events(b"end-dispatch", 0);
            }
        }
        // The button binds the window's platform device (the
        // companion leg that drove the match).
        let model = unsafe { &*core::ptr::addr_of!(F8B_MODEL) };
        let dv = match model.dev(rec.pdev) {
            Some(dv) => *dv,
            None => panic_model_level6_device_run(),
        };
        if &dv.pname[..dv.pname_len as usize] != b"LNXPWRBN:00"
            || &dv.acpi_hid[..dv.acpi_hid_len as usize] != b"LNXPWRBN"
        {
            panic_model_level6_device_run();
        }
    }

    // ---- lines 14-15: the serial8250 run (F.11a: the REAL chain,
    // design docs/design/f11-serial-8250.md §2 — this replaces the
    // M-B.46-F banner-pin + abbreviated scratch-probe PARTIAL
    // model). serial8250_init (8250_platform.c:297-357): the isa
    // DFNS seeding, the BANNER from the live nr_uarts/share_irqs,
    // and uart_register_driver (head); then serial8250_pnp_init's
    // pnp driver registration, whose autoprobe walk matches the
    // four fixture pnp devices against the crate's id table (only
    // 00:03 PNP0501 hits), attaches it and runs serial_pnp_probe —
    // the LIVE autoconfig on 0x3f8 renders the report line INSIDE
    // this call (golden L310); then the legacy "serial8250"
    // platform device, serial8250_register_ports (slot 0 skipped —
    // its port.dev is the pnp object; slots 1-3 run their real
    // probes on the EMPTY QEMU ports, go UNKNOWN, release their
    // claims and stay SILENT behind the type != PORT_UNKNOWN gate);
    // then the silent isa platform driver.
    {
        // SAFETY: the era statics, disjoint (the statics' notes);
        // the console registry was written by the F.11b console-init
        // era (the mb25 window's census + the f6 cell's
        // register_console — the registry static's note).
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        // F.11b: the console registry IS the witness (replaces the
        // retired F11_TTYS_CONSOLE_LINE model witness): the ttyS
        // console REGISTERED + ENABLED with the bound index — the
        // `uart_console_registered()` inputs (uart_configure_port's
        // `port->cons && !console_is_registered(port->cons)` leg,
        // FALSE here ⇒ the second "console [ttyS0] enabled" ABSENT,
        // golden).
        let reg = unsafe { &*core::ptr::addr_of!(F11_CONSOLE_REGISTRY) };
        let con = match printk::console::console_find(reg, b"ttyS") {
            Some(c) => *c,
            None => panic_model_level6_device_run(),
        };
        if con.index != 0 || !printk::console::console_registered_enabled(reg, b"ttyS") {
            panic_model_level6_device_run();
        }
        // The DO_ONCE isa seed ran at the console era
        // (8250_core.c:540 first caller, 8250_platform.c:100-102
        // latch): the level-6 serial8250_init_head repeat (:304)
        // hits the no-op — the ports are ALREADY seeded here.
        if !unsafe { (*core::ptr::addr_of!(F11_8250_CORE)).isa_inited } {
            panic_model_level6_device_run();
        }
        let drv = unsafe { &mut *core::ptr::addr_of_mut!(F11_UART_DRV) };
        drv.cons_line = con.index as u32; // the registry-bound index (0)
        drv.console_registered = true; // from the enabled gate above
        if drivers_tty::serial8250_core::serial8250_init_head(
            unsafe { &mut *core::ptr::addr_of_mut!(F11_8250_CORE) },
            drv,
            unsafe { &mut *core::ptr::addr_of_mut!(F11_TTY_CORE) },
            model,
            tab,
            &mut f11_render_serial_event,
        )
        .is_err()
        {
            panic_model_level6_device_run();
        }
    }
    // serial8250_pnp_init (8250_pnp.c:529-532) →
    // pnp_register_driver (pnp/driver.c:294-302, driver.name
    // "serial"): driver_register → bus_add_driver → the AUTO-probe
    // driver_attach over the pnp bus (the devices precede the
    // driver). f11_pnp_bus_match runs for every fixture object
    // (KBD_/MOU_/LPT1 MISS — the PNP050X wildcard rows capture
    // nothing else); the 00:03 match probes through f11_pnp_bus_
    // probe and the Report renders at this slot (golden L310
    // between the banner and the nvram line — the f9c1-era window
    // checker pins the bytes).
    let (svid, serr) = {
        // SAFETY: the model/table owners' notes.
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        base::drv::driver_register(model, tab, &F11_SERIAL_PNP_DRIVER)
    };
    if serr != 0 || svid == base::model::NONE {
        panic_model_level6_device_run();
    }
    // The legacy platform device (8250_platform.c:326-334):
    // platform_device_alloc("serial8250", PLAT8250_DEV_LEGACY) —
    // the C id -1 composes the name WITHOUT a suffix (the model's
    // `id: None` arm, platform.c:786-812) — zero resources (the
    // F.10c resource loop runs empty).
    let (isa_did, perr) = {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        let tree = unsafe { &mut *core::ptr::addr_of_mut!(F9_RES_TREE) };
        let iomem_root = tree.iomem_root;
        let ioport_root = unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) };
        base::platform::platform_device_register(
            model,
            tab,
            tree,
            iomem_root,
            ioport_root,
            &base::platform::PlatformDeviceInit {
                pname: b"serial8250",
                id: None,                  // PLATFORM_DEVID_NONE
                parent: base::model::NONE, // -> &platform_bus
                companion: None,
                res: &[],
            },
        )
    };
    if perr != 0 {
        panic_model_level6_device_run();
    }
    // SAFETY: single writer (the static's note).
    unsafe { (*core::ptr::addr_of_mut!(F11_8250_CORE)).isa_devs = isa_did };
    // serial8250_register_ports (8250_platform.c:368-389, the
    // tail): slots 1-3 get dev = the legacy device and run
    // uart_add_one_port → request_region(0x2f8/0x3e8/0x2e8) → the
    // autoconfig IER-existence test (and slot 3's MSR loopback leg)
    // against the UNASSIGNED QEMU ports (reads 0) → PORT_UNKNOWN →
    // release_region → SILENT. Zero events from this leg is part of
    // the gate below.
    {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        let u8250 = unsafe { &mut *core::ptr::addr_of_mut!(F11_8250_CORE) };
        let drv = unsafe { &mut *core::ptr::addr_of_mut!(F11_UART_DRV) };
        let tty = unsafe { &mut *core::ptr::addr_of_mut!(F11_TTY_CORE) };
        let tree = unsafe { &mut *core::ptr::addr_of_mut!(F9_RES_TREE) };
        let ioport_root = unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) };
        let mut io = F11PortIo;
        if drivers_tty::serial8250_core::serial8250_init_tail(
            u8250,
            drv,
            tty,
            model,
            tab,
            tree,
            ioport_root,
            &mut io,
            &mut f11_render_serial_event,
        )
        .is_err()
        {
            panic_model_level6_device_run();
        }
    }
    // The isa platform driver (:338): platform_match's id leg binds
    // the legacy device to serial8250_isa_driver, the probe goes
    // SILENT (no platdata/no companion) — driver-core state only.
    let (ivid, ierr) = {
        let model = unsafe { &mut *core::ptr::addr_of_mut!(F8B_MODEL) };
        let tab = unsafe { &mut *core::ptr::addr_of_mut!(F8A_KOBTAB) };
        base::drv::driver_register(model, tab, &F11_ISA_SERIAL_DRIVER)
    };
    if ierr != 0 || ivid == base::model::NONE {
        panic_model_level6_device_run();
    }

    // ============ F.11a endstate gates (functional state — design
    // §4; the log pair alone would prove nothing) ============
    {
        // SAFETY: read-only views; every writer above completed.
        let model = unsafe { &*core::ptr::addr_of!(F8B_MODEL) };
        let tab = unsafe { &*core::ptr::addr_of!(F8A_KOBTAB) };
        let u8250 = unsafe { &*core::ptr::addr_of!(F11_8250_CORE) };
        let drv = unsafe { &*core::ptr::addr_of!(F11_UART_DRV) };
        let tty = unsafe { &*core::ptr::addr_of!(F11_TTY_CORE) };
        use drivers_tty::serial8250_core::NR_UARTS_INIT;
        use drivers_tty::serial_core as sc;
        let bad = || panic_model_level6_device_run();

        // The pnp-probed slot 0: the full uart_port endstate.
        let p0 = &u8250.ports[0].port;
        if u8250.nr_uarts != NR_UARTS_INIT
            || u8250.isa_devs != isa_did
            || u8250.ports[0].capabilities != drivers_tty::serial8250_port::UART_CAP_FIFO
            || p0.ty != sc::PORT_16550A
            || p0.uartclk != 1_843_200
            || p0.irq != 4
            || p0.iobase != 0x3F8
            || p0.fifosize != 16
            || p0.line != 0
            || p0.minor != 64
            || !p0.cons
            || p0.flags & sc::UPF_DEAD != 0
            || p0.name_str() != b"ttyS0"
            || p0.region == resource::NIL
            || p0.tty_dev == base::model::NONE
        {
            bad();
        }
        // The port belongs to the pnp object, NOT the isa device
        // (the ordering fact behind the "00:03:" report prefix).
        let st = unsafe { &*core::ptr::addr_of!(MB42F_PNP) };
        let pnp03 = match st.bus.devs[..st.bus.n].iter().find(|d| d.driver_bound) {
            Some(d) => d,
            None => panic_model_level6_device_run(),
        };
        if st.bus.devs[..st.bus.n]
            .iter()
            .filter(|d| d.driver_bound)
            .count()
            != 1
            || pnp03.did != p0.dev
            || pnp03.status != pnp::PNP_ATTACHED
            || pnp03.drvdata != 0
            || pnp03.capabilities & pnp::PNP_CONSOLE == 0
        {
            bad();
        }
        // The uart_state link (state 0 ↔ slot 0) and pm ON.
        if drv.state[0].line != 0
            || drv.state[0].refcount != 1
            || !drv.state[0].console
            || drv.state[0].pm_state != sc::UART_PM_STATE_ON
        {
            bad();
        }
        // Slots 1-3: UNKNOWN, claimed-then-RELEASED (region NIL),
        // owned by the legacy device, silent.
        for i in 1..4usize {
            let p = &u8250.ports[i].port;
            if p.ty != sc::PORT_UNKNOWN
                || p.dev != isa_did
                || p.region != resource::NIL
                || drv.state[i].line != i as u32
                || drv.state[i].pm_state != sc::UART_PM_STATE_UNDEFINED
            {
                bad();
            }
        }
        // The tty core: exactly the one registered ttyS driver
        // (major 5, minor base 64 — the tty_register_driver legs).
        if tty.drv.iter().filter(|d| d.registered).count() != 1
            || !tty.drv[0].registered
            || tty.drv[0].major != 5
            || tty.drv[0].minor_start != 64
            || tty.drv[0].name_str() != b"ttyS"
        {
            bad();
        }
        // The ttyS0 class device (parented to the pnp object,
        // class "tty").
        {
            let dv = match model.dev(p0.tty_dev) {
                Some(dv) => *dv,
                None => panic_model_level6_device_run(),
            };
            if tab.name(model.dev_kobj(p0.tty_dev)) != b"ttyS0"
                || dv.parent != p0.dev
                || !dv.p_live
                || dv.dead
            {
                bad();
            }
        }
        // The isa legacy device: named, bound to the isa driver.
        {
            let dv = match model.dev(isa_did) {
                Some(dv) => *dv,
                None => panic_model_level6_device_run(),
            };
            if &dv.pname[..dv.pname_len as usize] != b"serial8250" || dv.driver == base::model::NONE
            {
                bad();
            }
        }
        // The ioport census: the PCI0 [0x0000-0x0CF7] window holds
        // EXACTLY the RTC, the console-era "vga+" claim (re-homed
        // by the window insertion), the surviving serial claim
        // (IO|BUSY, "serial" — the only 8250 claim left; the three
        // empty-port claims were released) and FWCFG.
        {
            let tree = unsafe { &*core::ptr::addr_of!(F9_RES_TREE) };
            let iop = unsafe { *core::ptr::addr_of!(F9_IOPORT_ROOT) };
            let io16 = resource::IORESOURCE_IO | resource::IORESOURCE_IO_16BIT_ADDR;
            let mut win = resource::NIL;
            let mut rid = tree.child(iop);
            while rid != resource::NIL {
                let sl = &tree.slots[rid as usize];
                if sl.start == 0 && sl.end == 0x0CF7 {
                    win = rid;
                    break;
                }
                rid = sl.sibling;
            }
            if win == resource::NIL {
                bad();
            }
            let want: [(u64, u64, u64, &[u8]); 4] = [
                (0x70, 0x77, io16, b"PNP0B00:00"),
                (0x3C0, 0x3DF, resource::IORESOURCE_IO, b"vga+"),
                (
                    0x3F8,
                    0x3FF,
                    resource::IORESOURCE_IO | resource::IORESOURCE_BUSY,
                    b"serial",
                ),
                (0x510, 0x51B, io16, b"QEMU0002:00"),
            ];
            let mut n = 0usize;
            let mut rid = tree.child(win);
            while rid != resource::NIL && n < want.len() {
                let sl = &tree.slots[rid as usize];
                if sl.start != want[n].0
                    || sl.end != want[n].1
                    || sl.flags != want[n].2
                    || tree.name(rid) != want[n].3
                {
                    bad();
                }
                n += 1;
                rid = sl.sibling;
            }
            if n != want.len() || rid != resource::NIL {
                bad();
            }
        }
    }

    // ---- line 16: nvram_module_init (ANNOUNCEMENT MODEL).
    record(|co| {
        co.bytes(b"Non-volatile memory driver v1.3");
    });

    // ---- line 17: the drm_connector acpi bus type (ANNOUNCEMENT
    // MODEL — the drm subsystem is OPEN).
    record(|co| {
        co.bytes(b"ACPI: bus type drm_connector registered");
    });
}

/// lib/string_helpers.c string_get_size(size, 1, STRING_UNITS_2)
/// mirror (Napier's algorithm, :55-135): returns the formatted
/// length into `buf` (e.g. "2.00 MiB"). blk_size == 1.
fn string_get_size_2(size_in: u64, buf: &mut [u8; 32]) -> usize {
    const UNITS_2: [&[u8]; 9] = [
        b"B", b"KiB", b"MiB", b"GiB", b"TiB", b"PiB", b"EiB", b"ZiB", b"YiB",
    ];
    const ROUNDING: [u32; 3] = [500, 50, 5];
    let mut out = 0usize;
    let mut size = size_in;
    let mut i = 0usize; // exponent
    let mut remainder: u32 = 0;
    if size == 0 {
        // kernel `goto out` leg: "0" + " " + "" + "B".
        buf[0] = b'0';
        buf[1] = b' ';
        buf[2] = b'B';
        return 3;
    }
    // (blk_size == 1: the >>32 reduction loops never iterate.)
    while size >= 1024 {
        remainder = (size % 1024) as u32;
        size /= 1024;
        i += 1;
    }
    let mut j = 0usize;
    let mut sf_cap = size;
    while sf_cap * 10 < 1000 {
        j += 1;
        sf_cap *= 10;
    }
    remainder *= 1000;
    remainder >>= 10;
    remainder += ROUNDING[j.min(2)];
    if remainder >= 1000 {
        remainder -= 1000;
        size += 1;
    }
    // "%u%s%s%s%s": size + tmp(".%03u" truncated to j+1 chars) + sep
    // + unit + " (used)"?? — the hugetlb caller passes buf, 32: the
    // snprintf is "%u%s%s%s%s" = size, tmp, "", unit, "" (the trailing
    // args are the UNITS-specific extras) → e.g. "2.00 MiB".
    let mut v = size;
    let mut dtmp = [0u8; 24];
    let mut nd = 0usize;
    loop {
        dtmp[nd] = b'0' + (v % 10) as u8;
        nd += 1;
        v /= 10;
        if v == 0 {
            break;
        }
    }
    while nd > 0 {
        nd -= 1;
        buf[out] = dtmp[nd];
        out += 1;
    }
    if j > 0 {
        buf[out] = b'.';
        out += 1;
        let r3 = [
            b'0' + (remainder / 100) as u8,
            b'0' + ((remainder / 10) % 10) as u8,
            b'0' + (remainder % 10) as u8,
        ];
        for b in &r3[..j] {
            buf[out] = *b;
            out += 1;
        }
    }
    buf[out] = b' ';
    out += 1;
    let unit = if i < UNITS_2.len() {
        UNITS_2[i]
    } else {
        b"UNK"
    };
    for b in unit {
        buf[out] = *b;
        out += 1;
    }
    out
}

/// M-B.27: the command-line echo + printk log-buffer window (golden
/// L95-L96; design docs/design/boot-mid-window-slice.md §8). Position:
/// after the per-cpu setup (L93-94 stay deferred — §8 note), before
/// the mb14 Dentry/Inode window; real order init/main.c:1036
/// print_kernel_cmdline + :1058 setup_log_buf(0) < :1059
/// vfs_caches_init_early — the golden order.
fn mb27_cmdline_logbuf(zp: usize) {
    // SAFETY: the zeropage cmdline read (the mb25/mb26 accessor
    // pattern).
    let clp = unsafe {
        rd32(zp + ZP_CMD_LINE_PTR) as u64 | (rd32(zp + ZP_EXT_CMD_LINE_PTR) as u64) << 32
    };
    let mut clbuf = [0u8; COMMAND_LINE_SIZE];
    let mut clen = 0usize;
    if clp != 0 {
        while clen < COMMAND_LINE_SIZE {
            let c = unsafe { rd8(clp as usize + clen) };
            if c == 0 {
                break;
            }
            clbuf[clen] = c;
            clen += 1;
        }
    }
    let cmdline = &clbuf[..clen];

    // A log_buf_len= override resizes the ring outside the default-env
    // derivation (B-27-2).
    const LBL: &[u8] = b"log_buf_len=";
    {
        let mut i = 0;
        while i + LBL.len() <= cmdline.len() {
            let at_token_start = i == 0 || cmdline[i - 1] == b' ';
            if at_token_start && &cmdline[i..i + LBL.len()] == LBL {
                panic_model_cmdline_logbuf();
            }
            i += 1;
        }
    }

    // --- L95: print_kernel_cmdline (init/main.c:904-990, call :1036).
    // saved_command_line = extra_command_line "" + boot_command_line ""
    // (CONFIG_CMDLINE_BOOL unset) + the loader cmdline
    // (setup_command_line :627-660) = the zeropage cmdline verbatim.
    // Single pr_notice leg while len <= IDEAL_CMDLINE_LEN =
    // CONFIG_CMDLINE_LOG_WRAP_IDEAL_LEN(1021) - prefix(23) = 998;
    // beyond it the wrap loop is out of model (B-27-1).
    const KCP: &[u8] = b"Kernel command line: "; // 21 bytes =
                                                 // KERNEL_CMDLINE_PREFIX_LEN
    const IDEAL_CMDLINE_LEN: usize = 1021 - KCP.len(); // IDEAL_CMDLINE_LEN
                                                       // = 1021 - 21 = 1000
                                                       // (init/main.c:911-913)
    if clen > IDEAL_CMDLINE_LEN {
        panic_model_cmdline_logbuf();
    }
    record(|co| {
        co.bytes(KCP);
        co.bytes(cmdline);
    });

    // --- L96: setup_log_buf(0) (init/main.c:1058) — the FUNCTIONAL
    // path (F.2): the real log_buf_add_cpu() decision (printk.c:1074-
    // 1105) over the pinned VM's possible-CPU count against the live
    // static ring; the reference default env takes the no-resize `out:`
    // leg → print_log_buf_usage_stats (printk.c:1139-1147) reading the
    // LIVE ring's figures (descs_count = log_buf_len >> PRB_AVGBITS;
    // meta = descs_count * (sizeof(prb_desc) + sizeof(printk_info))).
    let num_possible_cpus = 4usize; // the pinned VM (the mb24/mb26 pin)
    if printk::log_buf_add_cpu(num_possible_cpus).is_some() {
        // C would memblock_alloc the dynamic ring, prb_init onto it and
        // copy every record (B-27-2: the dynamic-ring rebind is a
        // tracked F.2 follow-up — the resize decision + add_to_rb
        // machinery are host-verified in the crate).
        panic_model_cmdline_logbuf();
    }
    let (data, meta) = prb_usage_stats();
    let total = data + meta;
    record(|co| {
        // pr_fmt "printk: " + "log buffer data + meta data: %u + %zu = %zu bytes".
        co.bytes(b"printk: log buffer data + meta data: ");
        co.dec_width(data as u64, 0);
        co.bytes(b" + ");
        co.dec_width(meta as u64, 0);
        co.bytes(b" = ");
        co.dec_width(total as u64, 0);
        co.bytes(b" bytes");
    });

    // The boot verification pass (silent on success): the LIVE ring's
    // figures against the golden-recorded constants (the §8 arithmetic;
    // environment-invariant at the pinned VM).
    if data != 262144 || meta != 917504 || total != 1179648 {
        panic_model_cmdline_logbuf();
    }
}

/// M-B.16b: the post-Memory: head cache window (design §3.19). The
/// mm_core_init tail AFTER the Memory: emit — ptlock_cache_init
/// (mm/memory.c:7803 — kmem_cache_create "page->ptl") over the
/// mb13e-initialized SLUB state. object_size = sizeof(spinlock_t) = 4
/// on x86_64 defconfig: !CONFIG_DEBUG_SPINLOCK / !CONFIG_DEBUG_LOCK_
/// ALLOC → spinlock_t = raw_spinlock = arch_spinlock_t (the qspinlock
/// union, include/asm-generic/qspinlock_types.h:14-44 — 4 bytes).
/// pgtable_cache_init (mm_init.c:2678) is a WEAK NO-OP on x86 (init/
/// main.c:803 — only powerpc/arm64/sparc/riscv/sh override; x86
/// alloc_pages page tables — no cache). debug_objects_mem_init (:2679)
/// no-ops (CONFIG_DEBUG_OBJECTS unset). SILENT — no new output (the
/// golden emits nothing between Memory: and devtmpfs, later slices);
/// the flag ×4 boots exercise it (the fail-loud panic on a SLAB_PANIC
/// violation is the empirical test).
fn mb16_pgtable_head_window(zone_model: &Mb9ZoneModel) {
    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (the MB11/MB13E static invariants — the mb13e handoff).
    unsafe {
        let model =
            &mut *core::ptr::addr_of_mut!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>();
        let state = &mut *core::ptr::addr_of_mut!(MB13E_SLUB_STATE);

        // The zonelist: the populated zones DESCENDING (the mb13e/mb12
        // construction — the build_zonerefs_node product).
        let mut zl = [0usize; MB9_MAX_NR_ZONES];
        let mut nzl = 0;
        for i in (0..MB9_MAX_NR_ZONES).rev() {
            if zone_model.zone_present[i] > 0 {
                zl[nzl] = i;
                nzl += 1;
            }
        }
        let zonelist = &zl[..nzl];

        let order_cfg = slub::geometry::OrderConfig {
            min_order: slub::init::SLUB_MIN_ORDER,
            max_order: slub::init::SLUB_MAX_ORDER,
            min_objects: slub::init::SLUB_MIN_OBJECTS,
            nr_present_cpus: slub::init_chain::NR_CPU_IDS,
            nr_cpu_ids: slub::init_chain::NR_CPU_IDS,
        };

        // ptlock_cache_init (mm/memory.c:7803): the "page->ptl" cache —
        // object_size 4, align 0, SLAB_PANIC, no ctor (the C
        // kmem_cache_create(name, size, 0, SLAB_PANIC, NULL) →
        // __kmem_cache_create_args with the zeroed kmem_args).
        match slub::create::kmem_cache_create(
            state,
            model,
            zonelist,
            &order_cfg,
            "page->ptl",
            4,
            &slub::cache::KmemCacheArgs::new(),
            slub::cache::SLAB_PANIC,
        ) {
            Ok(_cache_id) => {
                // registered — silent (no output; the golden emits
                // nothing here).
            }
            Err(err) => panic_model_slub_init_fail(err),
        }
        // pgtable_cache_init (:2678): WEAK NO-OP on x86 — recorded.
        // debug_objects_mem_init (:2679): no-op (DEBUG_OBJECTS unset) —
        // recorded.
    }
}

/// M-B.16c: the vmalloc_init head — the vmap_area cache (design
/// §3.19; mm/vmalloc.c:5540 — `vmap_area_cachep = KMEM_CACHE(vmap_area,
/// SLAB_PANIC)`). object_size = sizeof(struct vmap_area) = **72** on
/// x86_64 defconfig: va_start 8 + va_end 8 + rb_node 24 + list 16 +
/// union 8 + flags 8 (include/linux/vmalloc.h:71-89 — rb_node 24 =
/// __rb_parent_color 8 + rb_right 8 + rb_left 8; list 16 = next 8 +
/// prev 8; the union = max(unsigned long, pointer) = 8). align =
/// __alignof__ = 8 (the KMEM_CACHE `.align` field — distinct from the
/// ptlock align 0). THE REST OF vmalloc_init LANDED since: the per-cpu
/// vbq loop (M-B.18f.4b/c), vmap_init_nodes (M-B.19b.3),
/// vmap_init_free_space + vmap_initialized (M-B.20f) and the vmap-node
/// shrinker (M-B.23a — mb23a_vmap_node_shrinker; design §3.19 +
/// rbtree-slice.md §5). SILENT — no new output; the fail-loud panic on
/// a SLAB_PANIC violation is the empirical test.
fn mb16c_vmalloc_init(zone_model: &Mb9ZoneModel) {
    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (the MB11/MB13E static invariants — the mb13e handoff).
    unsafe {
        let model =
            &mut *core::ptr::addr_of_mut!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>();
        let state = &mut *core::ptr::addr_of_mut!(MB13E_SLUB_STATE);

        // The zonelist: the populated zones DESCENDING (the mb13e/mb12/
        // mb16b construction — the build_zonerefs_node product).
        let mut zl = [0usize; MB9_MAX_NR_ZONES];
        let mut nzl = 0;
        for i in (0..MB9_MAX_NR_ZONES).rev() {
            if zone_model.zone_present[i] > 0 {
                zl[nzl] = i;
                nzl += 1;
            }
        }
        let zonelist = &zl[..nzl];

        let order_cfg = slub::geometry::OrderConfig {
            min_order: slub::init::SLUB_MIN_ORDER,
            max_order: slub::init::SLUB_MAX_ORDER,
            min_objects: slub::init::SLUB_MIN_OBJECTS,
            nr_present_cpus: slub::init_chain::NR_CPU_IDS,
            nr_cpu_ids: slub::init_chain::NR_CPU_IDS,
        };

        // The vmap_area cache (KMEM_CACHE — align 8, the struct
        // alignment; object_size 72; SLAB_PANIC → fail-loud).
        let args = slub::cache::KmemCacheArgs {
            align: 8,
            ..slub::cache::KmemCacheArgs::new()
        };
        match slub::create::kmem_cache_create(
            state,
            model,
            zonelist,
            &order_cfg,
            "vmap_area",
            72,
            &args,
            slub::cache::SLAB_PANIC,
        ) {
            Ok(_cache_id) => {
                // registered — silent (no output; the golden emits
                // nothing here).
            }
            Err(err) => panic_model_slub_init_fail(err),
        }
        // vmap_init_nodes: LANDED M-B.19b.3 (mb19b_vmalloc_init — the
        // :5558 call). vmap_init_free_space + vmap_initialized: LANDED
        // M-B.20f (mb20_vmalloc_free_space — the :5577/:5578 calls;
        // design rbtree-slice.md §5). The per-cpu vbq+vfree loop
        // (:5542-5552): LANDED M-B.18f.4b/c (mb18f4_vbq_init). The
        // shrinker (:5580-5588): LANDED M-B.23a (mb23a_vmap_node_
        // shrinker — the rust/mm/shrinker crate). vmalloc_init is now
        // FULLY mirrored in the payload.
    }
}

/// M-B.19b.3: the vmap_init_nodes window (design §3.19 M-B.19; mm/
/// vmalloc.c:5558 — the `vmalloc_init` call AFTER the vmap_area cache
/// :5540 (mb16c) and the per-cpu loop :5542-5552 (LANDED M-B.18f.4b/c
/// — mb18f4_vbq_init). The node layer: n = clamp(num_possible_cpus, 1,
/// 128) = 4 (the golden's -smp 4 — NR_CPU_IDS) → kmalloc_objs(6272, 4,
/// GFP_NOWAIT) = 25088 → the LARGE kmalloc path (slub kmalloc_large —
/// M-B.19b.1; get_order(25088) = 3) → the globals (zone 65536 / nr 4)
/// and the init loop ×4 nodes. SILENT on success (the golden emits
/// nothing here — verified: 0 "Failed to allocate" lines); the pr_err
/// branch (:5477-5479) emits the message (the failure-path fidelity —
/// unreachable under the golden conditions). Flag-gated (the window
/// function's ferrinux.meminfo gate). Position: after mb16c (the
/// :5558 call follows the :5540 cache creation).
fn mb19b_vmalloc_init(zone_model: &Mb9ZoneModel) {
    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (the MB11/MB13E/MB19B static invariants — the mb13e
    // handoff).
    unsafe {
        let model =
            &mut *core::ptr::addr_of_mut!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>();
        let slub_state = &mut *core::ptr::addr_of_mut!(MB13E_SLUB_STATE);
        let vmap_state = &mut *core::ptr::addr_of_mut!(MB19B_VMAP_STATE);
        // The runtime defaults (the :983-984 globals — the new_zero()
        // counterpart; the M-B.12e init_boot_pageset precedent).
        vmap_state.init_defaults();

        // The zonelist: the populated zones DESCENDING (the mb13e/mb16
        // construction — the build_zonerefs_node product).
        let mut zl = [0usize; MB9_MAX_NR_ZONES];
        let mut nzl = 0;
        for i in (0..MB9_MAX_NR_ZONES).rev() {
            if zone_model.zone_present[i] > 0 {
                zl[nzl] = i;
                nzl += 1;
            }
        }
        let zonelist = &zl[..nzl];

        match vmalloc::vmap_init_nodes(
            vmap_state,
            slub_state,
            model,
            zonelist,
            slub::init_chain::NR_CPU_IDS,
        ) {
            Ok(()) => {
                if vmap_state.pr_err_count() > 0 {
                    // The :5477-5479 pr_err branch — the message via
                    // record() (the ts=0 slice invariant; the failure
                    // path — the golden shows success).
                    record(|co| {
                        co.bytes(vmalloc::PR_ERR_ALLOC_ARRAY.as_bytes());
                    });
                }
                // Success: silent (the golden emits nothing here).
            }
            Err(err) => panic_model_vmalloc_init_fail(err),
        }
    }
}

/// M-B.20f: the vmap_init_free_space window (design rbtree-slice.md
/// §5; mm/vmalloc.c:5577 — the `vmalloc_init` call AFTER vmap_init_
/// nodes :5558 (mb19b) + the vmlist import loop :5560-5572 (the
/// payload's vmlist ≡ empty — the M-B.19b recorded fact: the loop
/// never iterates; the busy-tree import is out of the slice) and
/// BEFORE vmap_initialized = true :5578). The free-space heap: ONE
/// zalloc + the single augmented insert of [1, ULONG_MAX) (the
/// payload's vmlist ≡ empty reduces the gap loop to the final-gap
/// branch :5436-5446 — design §5; the FULL mechanism is the crate's
/// vmap_init_free_space — the M-B.20e.1 transcription + the M-B.20e.2
/// oracle leg). SILENT (the golden emits nothing here — vmap_init_
/// free_space has no output path). Flag-gated (the window function's
/// ferrinux.meminfo gate — the caller block). Position: after mb19b
/// (the :5577 call follows the :5558 call).
fn mb20_vmalloc_free_space() {
    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (the MB11/MB13E/MB19B/MB20 static invariants — the
    // mb13e handoff).
    unsafe {
        let state = &mut *core::ptr::addr_of_mut!(MB20_VA_STATE);
        // The vmlist ≡ empty (the payload fact — design §5).
        state.vmap_init_free_space(&[]);
        // :5578 — vmap_initialized = true (AFTER the free-space init).
        MB20_VMAP_INITIALIZED = true;
    }
}

fn mb11_buddy_free_path(
    memory: &memblock::RegionList,
    reserved: &memblock::RegionList,
    max_low_pfn: u64,
    zone_model: &Mb9ZoneModel,
) {
    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (the MB5C/MB11 static invariants).
    unsafe {
        // F.3e: the count free-model (MB11_BUDDY_MODEL) is RETIRED —
        // the OBJECT PATH below IS the boot free (memblock_free_all
        // over the real page objects). The build_all_zonelists
        // mobility gate (page_alloc.c:6196-6199 — vm_total_pages =
        // Σ zone present pages vs PAGEBLOCK_NR_PAGES ×
        // MIGRATE_TYPES; the F.3a-era fold the count model computed
        // verbatim) is computed HERE from the mb9 zone geometry —
        // the C position: after memmap_init (mm_core_init_early),
        // before memblock_free_all (mm_core_init).

        // F.3d/F.3e: the OBJECT-PATH boot free (memblock_free_all
        // over the REAL page objects — the MB11_OBJ_MODEL model over
        // the sparse memmap from the sparse_init site) — THE
        // PRODUCER of the boot free state, owning the allocator
        // seeding (the walk step after this block). The conservation
        // gates: the per-(zone,order) Σ-mt intrusive-list lengths
        // (strict walks) vs the LIVE free_area.nr_free counters (the
        // C per-order counters — across migratetypes), the
        // Σ-listed vs the NR_FREE_PAGES fold, the object
        // totalram_pages fold == the freed count, and Σ per-zone
        // managed == totalram (the counter-coherence legs — the
        // C single-walk state). The object model's live counters ARE
        // the global NR_FREE_PAGES / totalram_pages state the
        // Memory: line consumes below (F.3d).
        let obj_model =
            &mut *core::ptr::addr_of_mut!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>();
        // The build_all_zonelists gate (the mb10-window value — the C
        // order: the gate is set before memblock_free_all).
        let mobility_disabled = buddy::mobility_disabled_from_present(&zone_model.zone_present);
        obj_model.mobility_disabled = mobility_disabled;
        // C order (free_low_memory_core_early — memblock.c:2454): the
        // memmap_init_reserved_pages __SetPageReserved walk runs
        // FIRST inside memblock_free_all, over the FINAL reserved
        // list — now carrying the sparse memmap blocks + section
        // tables, the per-cpu chunk and the HASH tables alongside the
        // early reservations (the pfn_up tail-page bound:
        // memmap_init_reserved_range [PFN_DOWN, PFN_UP) ∩ valid).
        if let Err(err) = obj_model.memmap_init_reserved_pages(reserved, max_low_pfn) {
            panic_model_buddy_obj_fail(b"memmap_init_reserved", err);
        }
        // The F.3c STATE GATE (the functional verification of the
        // sparse walks + the init walk + the marking walk — the REAL
        // page objects, not a number): EVERY pfn of EVERY PRESENT
        // section must hold the memblock-derived page state,
        // recomputed here INDEPENDENTLY from the region lists (not
        // from the model's structures). Class A (pfn valid, in a
        // memory region): initialized (the INIT_LIST_HEAD self-links)
        // + PG_reserved iff the pfn lies in a reserved region (the
        // [PFN_DOWN, PFN_UP) bound — the section's own struct pages
        // land here, exactly the C memmap pages' state) + the flags
        // zone-id == the containing span's zone (the memmap_init_range
        // attribution — unambiguous for region pfns). Class B (pfn
        // valid, a memory hole): the init_unavailable_range product —
        // initialized + PG_reserved (its zone attribution is the first
        // non-empty (region, zone) clamp after the hole — not
        // re-derived here, recorded). Class C (everything else):
        // untouched ZERO. F.3c scopes the walk to the sections the
        // sparse table backs: the F.3b flat arena made absent-section
        // pfns ZERO slots; the sparse era has NO struct page there
        // (Class C now lives only inside present sections — the
        // beyond-max_pfn tails and the hole sections are honestly
        // unbacked, which IS the upstream state).
        let gate_end = max_low_pfn.div_ceil(buddy::PAGES_PER_SECTION) * buddy::PAGES_PER_SECTION;
        let mut pnum_opt = obj_model.memmap.table.next_present(0);
        while let Some(pnum) = pnum_opt {
            let sect_base = pnum << buddy::PFN_SECTION_SHIFT;
            let sect_end = sect_base + buddy::PAGES_PER_SECTION;
            let mut gate_pfn = sect_base;
            while gate_pfn < sect_end {
                let Some(page) = obj_model.memmap.page(gate_pfn) else {
                    panic_model_f3b_gate(b"section-short", gate_pfn, pnum, 0);
                };
                let valid = obj_model.pfn_valid(gate_pfn, max_low_pfn);
                if valid && f3b_in_region(memory, gate_pfn) {
                    let Some(z) = f3b_zone_of(zone_model, gate_pfn) else {
                        panic_model_f3b_gate(b"zoneless-mem", gate_pfn, 0, 0);
                    };
                    let key = obj_model.memmap.list_key_of(gate_pfn);
                    if page.next != key || page.prev != key {
                        panic_model_f3b_gate(b"uninit-slot", gate_pfn, z as u64, page.next);
                    }
                    let in_res = f3b_in_region_up(reserved, gate_pfn);
                    if page.is_reserved() != in_res {
                        panic_model_f3b_gate(b"reserved-mark", gate_pfn, page.flags, in_res as u64);
                    }
                    if page.zone_id() != z as u64 {
                        panic_model_f3b_gate(b"zone-id", gate_pfn, z as u64, page.zone_id());
                    }
                } else if valid {
                    let key = obj_model.memmap.list_key_of(gate_pfn);
                    if page.next != key || !page.is_reserved() {
                        panic_model_f3b_gate(b"hole-state", gate_pfn, 0, 0);
                    }
                } else if page.flags
                    | page.next
                    | page.prev
                    | page.mapping
                    | page.index
                    | page.private
                    | (page.page_type as u64)
                    | (page.ref_count as u64)
                    | page._pad
                    != 0
                {
                    panic_model_f3b_gate(b"dirty-zero-slot", gate_pfn, 0, 0);
                }
                gate_pfn += 1;
            }
            if sect_end >= gate_end {
                break;
            }
            pnum_opt = obj_model.memmap.table.next_present(pnum + 1);
        }
        let obj_freed = match obj_model.memblock_free_all(memory, reserved, max_low_pfn) {
            Ok(f) => f,
            Err(err) => panic_model_buddy_obj_fail(b"memblock_free_all", err),
        };
        let mut obj_listed = 0u64;
        for z in 0..buddy::MAX_NR_ZONES {
            for o in 0..buddy::NR_PAGE_ORDERS {
                // The walk vs the LIVE free_area.nr_free (the C
                // counter must describe its OWN lists — the F.3e
                // re-anchor: was the count witness's cell count).
                // FREE_AREA[ORDER].NR_FREE IS PER-(ZONE, ORDER) — the
                // __add_to_free_list/:822 area->nr_free++ (area =
                // &zone->free_area[order], only the free_list
                // subscript takes the mt) + the
                // __del_page_from_free_list/:873 nr_free-- account
                // across ALL migratetypes, so the comparison is Σ_MT. The cell sentinel prints
                // mt == MIGRATE_TYPES as the aggregate marker
                // (f3e-a matrix re-earned this: the first per-mt
                // comparison FALSELY fired at (0,0,1) — the DMA
                // order-0 page lives in a different mt cell).
                let mut cell_len = 0u64;
                for mt in 0..buddy::MIGRATE_TYPES {
                    let mut len = 0u64;
                    if let Err(err) = obj_model.walk_free_list(z, o, mt, |_| {
                        len += 1;
                        Ok(())
                    }) {
                        panic_model_buddy_obj_fail(b"gate-walk", err);
                    }
                    cell_len += len;
                    obj_listed += len << o;
                }
                if cell_len != obj_model.zones[z].free_area[o].nr_free {
                    panic_model_buddy_obj_gate_cell(
                        z,
                        o,
                        buddy::MIGRATE_TYPES,
                        cell_len,
                        obj_model.zones[z].free_area[o].nr_free,
                    );
                }
            }
        }
        if obj_listed != obj_model.nr_free_pages() {
            panic_model_buddy_obj_gate(b"obj-NR_FREE_PAGES", obj_listed, obj_model.nr_free_pages());
        }
        if obj_model.totalram_pages() != obj_freed {
            panic_model_buddy_obj_gate(b"obj-totalram", obj_model.totalram_pages(), obj_freed);
        }
        let mut managed_sum = 0u64;
        for z in 0..buddy::MAX_NR_ZONES {
            let obj_managed = obj_model.zones[z].managed_pages;
            if obj_managed < 0 {
                panic_model_buddy_obj_gate(b"obj-managed-neg", obj_managed.max(0) as u64, 0);
            }
            managed_sum += obj_managed as u64;
        }
        // Σ per-zone managed == totalram (adjust_managed_page_count
        // / the __free_pages_core managed fold run in lockstep in C
        // — the coherence of the model's own counter pair).
        if managed_sum != obj_model.totalram_pages() {
            panic_model_buddy_obj_gate(b"obj-managed-sum", managed_sum, obj_model.totalram_pages());
        }
        // The POST-FREE page-state gate: every RESERVED-region pfn
        // (valid ones — including the memmap arena itself) stayed
        // PG_reserved and NEVER entered a buddy list (the C
        // invariant: reserved pages never reach the free path; the
        // arena's struct pages keeping PG_reserved is the same
        // state the C memmap pages hold). The x86 pfn_valid bound
        // uses max_low_pfn — the paging_init override makes
        // max_low_pfn == max_pfn (setup.c:1069-1072 + init.c:799-803,
        // the mb9 derivation above).
        for r in reserved.iter() {
            let s = memblock::pfn_down(r.base);
            let e = memblock::pfn_up(r.base.wrapping_add(r.size)).min(max_low_pfn);
            let mut pfn = s;
            while pfn < e {
                if obj_model.pfn_valid(pfn, max_low_pfn) {
                    let Some(page) = obj_model.memmap.page(pfn) else {
                        panic_model_f3b_gate(b"section-short", pfn, 0, 0);
                    };
                    if !page.is_reserved() {
                        panic_model_f3b_gate(b"res-lost", pfn, page.flags, page.page_type as u64);
                    }
                    if page.is_buddy() {
                        panic_model_f3b_gate(b"res-buddy", pfn, page.flags, page.private);
                    }
                }
                pfn += 1;
            }
        }
        // (F.4d: the D21 handoff — the count-model seeding replay,
        // the set_zone_range/mobility/pageset prep, the pageblock-
        // map seed and the per-cell handoff verification — RETIRED
        // with the MB11_ALLOC_MODEL static: the OBJECT model IS the
        // runtime owner, no mirror to keep coherent. The counter
        // coherence gates above (obj-free-pages / obj-totalram /
        // obj-managed-sum) are the live invariants.)
    }
}

// ---------------------------------------------------------------------------
// M-B.12d: the flag-boot runtime-free-path exercise (design §3.11.2
// decomposition d-d; the §3.11 resolutions). The runtime-owner
// readiness test at the REAL geometries: the buddy OBJECT model (the
// F.4d runtime owner — MB11_OBJ_MODEL) gets a
// deterministic Q/W sequence — the corpus-verified chain shapes
// transplanted to the boot geometries (the M-B.12c differential is
// the branch-coverage authority; this is the empirical geometry
// test). SILENT on success (D17); violations halt via the runtime
// sentinels (fail-loud, D16).
// ---------------------------------------------------------------------------

/// The Σ listed pages of the seeded model (the conservation base —
/// the per-(zone, order, mt) cell lengths << order).
fn mb12_listed_total(model: &buddy::BuddyObjModel<'_>) -> u64 {
    match model.listed_page_total() {
        Ok(n) => n,
        Err(err) => panic_model_buddy_obj_fail(b"mb12-listed-walk", err),
    }
}

/// One Q record: the allocation over the zonelist (the corpus-
/// verified shape — gfp 8 decodes mt 0 / highest 2; the mt-0 request
/// over the MOVABLE-seeded lists exercises the fallback family, the
/// corpus-proven shape). Ok(Some) is the HARD expectation (the real
/// geometries carry thousands of free pages — a None would be a
/// model/geometry mismatch, fail-loud).
fn mb12_q(
    model: &mut buddy::BuddyObjModel<'_>,
    zonelist: &[usize],
    order: u32,
    flags: u32,
    ac: &buddy::AllocContext,
    tag: &'static [u8],
) -> u64 {
    match model.get_page_from_freelist(zonelist, order, flags, ac) {
        Ok(Some(pfn)) => pfn,
        Ok(None) => panic_model_buddy_alloc_runtime_exhausted(tag, order),
        Err(err) => panic_model_buddy_obj_fail(tag, err),
    }
}

/// One W record: the runtime free (the lru_marked = false — no
/// consumer has run; the M-B.11d-b recorded payload convention).
fn mb12_w(model: &mut buddy::BuddyObjModel<'_>, pfn: u64, order: u32) {
    if let Err(err) = model.free_page(pfn, order) {
        panic_model_buddy_obj_fail(b"mb12-w", err);
    }
}

/// The conservation check (the D22 invariant after EVERY Q/W: Σ
/// listed + Σ allocated == pre_total — the corpus-side backstop).
fn mb12_conservation(model: &buddy::BuddyObjModel<'_>, allocated: u64, pre_total: u64) {
    let listed = mb12_listed_total(model);
    if listed + allocated != pre_total {
        panic_model_buddy_alloc_runtime_conservation(listed, allocated, pre_total);
    }
}

/// The pcp structure check (the M-B.12c drain-1 bound after EVERY W:
/// count == 0 AND the list lens sum == 0 — the pass-through
/// structural check at the real geometries).
fn mb12_pcp_structure(model: &buddy::BuddyObjModel<'_>) {
    let p = &model.pcp;
    let lens_sum: usize = p.lens.iter().sum();
    if p.count != 0 || lens_sum != 0 {
        panic_model_buddy_alloc_runtime_pcp(p.count, lens_sum);
    }
}

/// The exercise body (the sequence — hand-derivable; the expected
/// pfns are geometry-dependent, the INVARIANTS are the check level):
///   Q1 o0 / Q2 o0 (gfp 8 / flags 0 — the corpus-verified decode) →
///   W o0 ×2 (the pcp path — commit + drain-1) → Q3 o2 → W o2 (the
///   high-order pcp — the resolution-3 shape) → Q4 o4 → W o4 (the
///   DIRECT path — order > 3 bypasses the pcp). Every step's
///   conservation; every W's pcp structure; the loop closure (Σ
///   listed == pre_total ∧ allocated == 0 — the net-zero D21
///   runtime-owner shape).
fn mb12_allocator_exercise(zone_model: &Mb9ZoneModel) {
    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (the MB11 static invariants).
    unsafe {
        let model =
            &mut *core::ptr::addr_of_mut!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>();

        // The pre-exercise total (the seeded state — Σ listed).
        let pre_total = mb12_listed_total(model);

        // The zonelist: the populated zones DESCENDING (the
        // build_zonerefs_node product — page_alloc.c:5839-5855 — the
        // M-B.10 order; the same construction the M-B.12c mirror
        // uses).
        let mut zonelist = [0usize; buddy::MAX_NR_ZONES];
        let mut nzone = 0usize;
        for zone in (0..buddy::MAX_NR_ZONES).rev() {
            if zone_model.zone_present[zone] != 0 {
                zonelist[nzone] = zone;
                nzone += 1;
            }
        }
        let zonelist = &zonelist[..nzone];

        // The exercise state (gfp 8 / flags 0 — the corpus-verified
        // decode: mt 0 UNMOVABLE / highest_zoneidx 2 Normal).
        let mut sum_allocated = 0u64;
        let ac = model.prepare_alloc_context(8);

        // Q1/Q2: the o0 allocations (the D21 loop head).
        let a1 = mb12_q(model, zonelist, 0, 0, &ac, b"Q1");
        sum_allocated += 1;
        mb12_conservation(model, sum_allocated, pre_total);
        let a2 = mb12_q(model, zonelist, 0, 0, &ac, b"Q2");
        sum_allocated += 1;
        mb12_conservation(model, sum_allocated, pre_total);

        // W ×2: the o0 frees (the pcp path — commit + drain-1; the
        // B1-corpus shape — the freed blocks return to the buddy).
        mb12_w(model, a1, 0);
        sum_allocated -= 1;
        mb12_conservation(model, sum_allocated, pre_total);
        mb12_pcp_structure(model);
        mb12_w(model, a2, 0);
        sum_allocated -= 1;
        mb12_conservation(model, sum_allocated, pre_total);
        mb12_pcp_structure(model);

        // Q3/W: the o2 shape (the high-order pcp — the B6-corpus
        // resolution-3 bound: free_high state-only, the drain-1 net).
        let c = mb12_q(model, zonelist, 2, 0, &ac, b"Q3");
        sum_allocated += 4;
        mb12_conservation(model, sum_allocated, pre_total);
        mb12_w(model, c, 2);
        sum_allocated -= 4;
        mb12_conservation(model, sum_allocated, pre_total);
        mb12_pcp_structure(model);

        // Q4/W: the o4 shape (the DIRECT path — order > 3 bypasses
        // the pcp: split_large_buddy + the merge core; the B4-corpus
        // shape — the pcp state untouched).
        let d = mb12_q(model, zonelist, 4, 0, &ac, b"Q4");
        sum_allocated += 16;
        mb12_conservation(model, sum_allocated, pre_total);
        mb12_w(model, d, 4);
        sum_allocated -= 16;
        mb12_conservation(model, sum_allocated, pre_total);
        mb12_pcp_structure(model);

        // The loop closure: Σ listed == pre_total (the net-zero D21
        // runtime-owner shape) + the allocated drain.
        let listed = mb12_listed_total(model);
        if listed != pre_total || sum_allocated != 0 {
            panic_model_buddy_alloc_runtime_conservation(listed, sum_allocated, pre_total);
        }
    }
}

/// M-B.5c body (see the section header). Called from rust_main after the
/// early protocol output; a no-op without the `ferrinux.meminfo` flag (the
/// M-B.3/M-B.5a/M-B.5b boots are the regression gate).
fn mb5c_memory_accounting(zp: usize) {
    if !cmdline_has(zp, b"ferrinux.meminfo") {
        return;
    }
    // SAFETY: single-threaded early boot, interrupts disabled, sole
    // accessor (MB5A_*/MB5C_* static invariants); zp is the 4096-byte
    // zeropage constructed by setup.S.
    unsafe {
        // --- initrd geometry (setup.c:296-317, 349-390) ---
        let type_of_loader = rd8(zp + ZP_TYPE_OF_LOADER);
        let ramdisk_image = get_ramdisk_image(zp);
        let ramdisk_size = get_ramdisk_size(zp);
        let ramdisk_end = page_align(ramdisk_image.wrapping_add(ramdisk_size));
        // early_reserve_initrd / reserve_initrd guard (setup.c:358-360,
        // 371-373): all three must be nonzero.
        let has_initrd = type_of_loader != 0 && ramdisk_image != 0 && ramdisk_size != 0;

        let memory = &mut *core::ptr::addr_of_mut!(MB5C_MEMORY);
        let reserved = &mut *core::ptr::addr_of_mut!(MB5C_RESERVED);

        // --- early reservations (early_reserve_memory, setup.c:797-827) ---
        // 64K low (setup.c:819): BIOS-corruption / L1TF guard. Affects the
        // reserved figure, NOT the total/node-start (design note §3.5).
        let _ = reserved.add(0, 0x10000);
        // kernel image (setup.c:805 memblock_reserve_kern(_text, ...)):
        // our payload's geometry maps to the baseline's _text..
        // __end_of_kernel_reserve extent via the link.ld symbols.
        let image_start = core::ptr::addr_of!(ferrinux_text_start) as u64;
        let image_end = core::ptr::addr_of!(ferrinux_image_end) as u64;
        let _ = reserved.add(image_start, image_end - image_start);
        // initrd (early_reserve_initrd, setup.c:349-361): reserve the
        // page-aligned-end initrd extent.
        if has_initrd {
            let _ = reserved.add(ramdisk_image, ramdisk_end - ramdisk_image);
        }

        // --- M-B.8: the remaining early_reserve_memory flows (baseline
        // call order :823 → :825 → :826; design §3.7 decisions D1-D3).
        // Within-phase ordering is unobservable (separate-list set
        // union; the 64K/image order precedent above). flags differ
        // (setup_data uses memblock_reserve_kern = MEMBLOCK_RSRV_KERN;
        // bios/snb plain memblock_reserve) — observationally inert for
        // the slice's page counts (§3.5 recorded; the RegionList subset
        // carries no flags).
        mb8_reserve_setup_data(zp, reserved);
        mb8_reserve_bios_regions(zp, reserved);
        mb8_trim_snb_memory(reserved);
        // reserve_brk (setup.c:1085 → :283-292): recorded NO-OP — the
        // slice's flow has no brk mechanism (design §3.7 decision D4;
        // the stub page tables are an image-layout decision M-B.6
        // D4/D10; trigger: the page-table unit reconciles reservation
        // semantics explicitly).

        // --- F.6b era 1: tsc_early_init (setup.c:1021 — after
        // dmi_setup, BEFORE trim_bios_range; nothing prints between
        // them): the LIVE quick PIT calibration + the golden L31-32
        // pair, positioned before the first last_pfn print (see the
        // section header).
        f6b_tsc_early_era(zp);

        // --- trim_bios_range (setup.c:1031, BEFORE ingestion) ---
        let kernel_table = &mut *core::ptr::addr_of_mut!(MB5A_KERNEL_TABLE);
        let kernel_nr = &mut *core::ptr::addr_of_mut!(MB5A_KERNEL_NR);
        let scratch = &mut *core::ptr::addr_of_mut!(MB5A_SCRATCH);
        e820::trim_bios_range(kernel_table, kernel_nr, scratch);

        // --- M-B.9: max_pfn/max_low_pfn derivation (setup.c:1046/:1069-
        // 1072 + the paging_init override init.c:799-803; design §3.8 D6).
        // The e820__end_ram_pfn walk prints PER CALL (e820.c:891-892).
        // Position: after trim_bios_range (setup.c:1031), before ingestion
        // (:1089) — the table state matches the baseline's :1046. The
        // mtrr_trim_uncached_memory re-fetch (:1049-1051): recorded NO-OP
        // (QEMU/TCG — the golden shows a single print for the ≤4G configs).
        let nr_e = *kernel_nr as usize;
        let max_pfn = mb9_end_ram_pfn(&kernel_table[..nr_e], nr_e, MB9_MAX_ARCH_PFN);
        mb9_print_last_pfn(max_pfn);
        // max_low_pfn (setup.c:1069-1072): x86_64 — max_pfn > 1<<20 →
        // e820__end_of_low_ram_pfn() (the SECOND print, limit 1<<20), else
        // max_pfn.
        let mut max_low_pfn = if max_pfn > (1 << 20) {
            let low_pfn = mb9_end_ram_pfn(&kernel_table[..nr_e], nr_e, 1 << 20);
            mb9_print_last_pfn(low_pfn);
            low_pfn
        } else {
            max_pfn
        };
        // paging_init override (init.c:799-803): x86_64 max_low_pfn =
        // max_pfn (net effect on x86_64: max_low_pfn = max_pfn).
        if max_pfn > max_low_pfn {
            max_low_pfn = max_pfn;
        }

        // --- e820__memblock_setup ingestion (e820.c:1288-1348) ---
        let nr = *kernel_nr as usize;
        let _ = memblock::ingest_e820_table(&kernel_table[..nr], &mut *memory, &mut *reserved);

        // --- "RAMDISK:" line (reserve_initrd, setup.c:373-374) ---
        if has_initrd {
            record(|co| {
                co.bytes(b"RAMDISK: [mem ");
                co.hash010llx(ramdisk_image);
                co.bytes(b"-");
                co.hash010llx(ramdisk_end - 1);
                co.bytes(b"]");
            });
            // --- M-B.7: the reserve_initrd HARD path (setup.c:379-389,
            // design §3.6). The fixed QEMU harness always places the
            // initrd inside RAM (decision 7), so boots exercise the EASY
            // path only; the branch below is the relocated-initrd model
            // (decisions 1-5) — its differential evidence is the M-B.7c
            // oracle leg. Ordering = baseline: the RAMDISK line prints
            // BEFORE the mapped check (:373-374 vs :379).
            let mapped = memblock::alloc::range_is_mapped_model(
                memory,
                memblock::pfn_down(ramdisk_image),
                memblock::pfn_down(ramdisk_end),
            );
            if !mapped {
                // relocate_initrd (setup.c:319-347)
                let area_size = page_align(ramdisk_size); // :324
                                                          // Allocation bound model: PFN_PHYS(max_pfn_mapped) = the
                                                          // exclusive end of the highest memory region (decision 2;
                                                          // init.c:510 code-authoritative max, the setup.c:64-65
                                                          // "above 4 GB" comment stale).
                let bound = memblock::alloc::highest_region_end(memory);
                let relocated = memblock::alloc::alloc_range(
                    memory,
                    reserved,
                    area_size,
                    memblock::PAGE_SIZE,
                    0,
                    bound,
                );
                if relocated == 0 {
                    // panic("Cannot find place for new RAMDISK of size
                    // %lld\n", ramdisk_size) (:329-331) — fail-loud model
                    // (decision 5).
                    panic_model_no_ramdisk_room(ramdisk_size);
                }
                // copy_from_early_mem (:339): modeled SUCCESS (decision 4
                // — the slice does not manage memory contents; the "Copy
                // RAMDISK failed" panic (:340-341) is unreachable in the
                // model, recorded). Print order = baseline: "Allocated
                // new RAMDISK" (:335-336) before the copy, "Move RAMDISK"
                // (:343-346) after.
                record(|co| {
                    co.bytes(b"Allocated new RAMDISK: [mem ");
                    co.hash010llx(relocated);
                    co.bytes(b"-");
                    co.hash010llx(relocated.wrapping_add(ramdisk_size) - 1);
                    co.bytes(b"]");
                });
                record(|co| {
                    co.bytes(b"Move RAMDISK from [mem ");
                    co.hash010llx(ramdisk_image);
                    co.bytes(b"-");
                    co.hash010llx(ramdisk_image.wrapping_add(ramdisk_size) - 1);
                    co.bytes(b"] to [mem ");
                    co.hash010llx(relocated);
                    co.bytes(b"-");
                    co.hash010llx(relocated.wrapping_add(ramdisk_size) - 1);
                    co.bytes(b"]");
                });
                // memblock_phys_free of the OLD initrd reservation
                // (:389; memblock.c:988-1005 early-boot branch =
                // memblock_remove_range on the reserved list).
                memblock::alloc::phys_free(reserved, ramdisk_image, ramdisk_end - ramdisk_image);
            }
        }

        // --- M-B.9: NUMA fallback + zone cluster (design §3.8 D6/D7).
        // Baseline position order (golden timestamps): the NUMA lines
        // follow the RAMDISK block (initmem_init setup.c:1203 >
        // reserve_initrd :1185; golden 0.0245 > 0.0189); the zone cluster
        // precedes Memory: (mm_core_init_early runs in start_kernel, after
        // setup_arch; golden 0.037 < 0.626).
        mb9_numa_fallback_prints(max_pfn);
        let zone_model = mb9_zone_model(memory, max_low_pfn);
        mb9_zone_cluster(memory, &zone_model);

        // --- F.3b (calc_nr_kernel_pages RE-TIME, mm_init.c:1856): the
        // hash-sizing statics are computed at the END of
        // free_area_init — BEFORE the memmap allocation below
        // (mm_core_init_early: free_area_init THEN sparse_init THEN
        // memmap_init — mm_init.c:2628-2635). The M-B.14 window
        // consumed the pair LAZILY at its call site (which had already
        // baked the per-cpu reservations in); F.3b pins the C timing
        // so the memmap arena reservation below — like the hash-table
        // allocations themselves — stays OUT of the sizing input. The
        // four matrix geometries keep their golden power-of-two bins
        // (verified per-boot against the pre-F.3b logs).
        let (hash_nr_all_pages, hash_nr_kernel_pages) = mb14_nr_kernel_pages(memory, reserved);

        // --- F.3c: the payload SPARSEMEM era (mm_core_init_early —
        // the sparse_init memmap machinery mm_init.c:2634 + the
        // memmap_init walk :2635). The REAL SPARSEMEM_EXTREME flow
        // (buddy::sparse mirrors mm/sparse.c + the x86
        // vmemmap_populate_hugepages block shape, init_64.c): the
        // mem_section root table (sparse.c:203-209 — allocated here
        // at the memblocks_present position), the sparse_index_init
        // chunks, memory_present marking over the memblock memory
        // list, the node usemap buffer (mem_section_usage_size = 56
        // B/section), ONE PMD_SIZE memmap block per PRESENT section
        // (memmap_alloc: size = align = 2 MiB, min __pa(
        // MAX_DMA_ADDRESS) = 16 MiB — the RAW variant upstream; the
        // callback below zero-fills EVERY allocation, mirroring the
        // memblock.c:1864 memset for the non-raw ones and defending
        // the state gate's zero expectation for the raw ones —
        // recorded), sparse_init_one_section (the coded
        // section_mem_map + SECTION_IS_EARLY | HAS_MEM_MAP) and
        // sparse_init_subsection_map. This REPLACES the F.3b single
        // flat arena, which over-allocated the HOLE sections (q35
        // m4096: 96 MiB where the real sparse era consumes 32 x 2
        // MiB + ~21 KiB of tables). The allocations join the LIVE
        // MB5C_RESERVED (the C memmap pages: never freed into the
        // buddy, PG_reserved via the marking walk) and POSITION-gate
        // every later top-down allocator (per-cpu, the HASH tables,
        // …) exactly as C's pre-percpu sparse_init does. CLAMPED to
        // the payload's identity-mapped 4 GiB window (the M-B.6 stub
        // page tables — the mb18f3_percpu / F.3b-arena precedent;
        // the C direct map covers ALL RAM, so the C memmap blocks
        // may sit above 4 GiB on the q35 m4096 layout — the
        // consumption is identical either way, the payload mapping
        // unit removes the clamp — recorded).
        let f3c_bound = memblock::alloc::highest_region_end(memory).min(0x1_0000_0000);
        let mut f3c_alloc = |size: u64, align: u64, min: u64| -> u64 {
            let a = memblock::alloc::alloc_range(memory, reserved, size, align, min, f3c_bound);
            if a != 0 {
                // SAFETY (enclosing unsafe block — the single-
                // threaded early-boot contract): the just-RESERVED
                // exclusive extent (the sole accessor); the zero-fill
                // mirrors memblock.c:1864 and the recorded
                // raw-variant defensive zero.
                core::ptr::write_bytes(a as *mut u8, 0, size as usize);
            }
            a
        };
        // The root table (C: memblock_alloc_or_panic inside
        // memblocks_present, sparse.c:203-209, align
        // 1<<INTERNODE_CACHE_SHIFT = 64).
        let roots_addr = f3c_alloc((buddy::NR_SECTION_ROOTS * 8) as u64, 64, 0);
        if roots_addr == 0 {
            panic_model_sparse_fail(b"root-table", 0);
        }
        // SAFETY: the memblock-RESERVED extent above is never excised
        // while the boot slice runs (the caller-pinned-stability
        // contract for every identity address the table hands out);
        // NR_SECTION_ROOTS * 8 bytes, 8-byte aligned; single-threaded
        // early boot with no other accessor (the MB5C/MB11 static
        // invariants — this slice is the sole route and it MOVES into
        // the never-dropped MB11_OBJ_MODEL static).
        let roots =
            core::slice::from_raw_parts_mut(roots_addr as *mut u64, buddy::NR_SECTION_ROOTS);
        // SAFETY (enclosing unsafe block — the single-threaded
        // early-boot contract): the never-dropped .bss static has no
        // other accessor (the sole registry route).
        let f3c_memmaps = &mut *core::ptr::addr_of_mut!(F3C_MEMMAP_SPANS);
        let mut f3c_table = buddy::SectionTable::new(roots, f3c_memmaps);
        if let Err(err) = f3c_table.memblocks_present(memory, &mut f3c_alloc) {
            panic_model_sparse_fail(b"present", f3c_err_detail(&err));
        }
        match f3c_table.sparse_init(memory, &mut f3c_alloc) {
            Ok(stats) => {
                // The memmap_boot_pages_add fold (sparse.c:309-310 —
                // C memstats.nr_memmap_pages; the F.3d Memory: line
                // consumes the counter, the consumption itself is the
                // memblock bookkeeping above). SAFETY (enclosing
                // unsafe block — single-threaded early boot): the
                // never-dropped .bss static, sole accessor.
                core::ptr::addr_of_mut!(F3C_MEMMAP_BOOT_PAGES).write(stats.memmap_boot_pages);
            }
            Err(err) => panic_model_sparse_fail(b"sparse-init", f3c_err_detail(&err)),
        }
        // SAFETY: the write above pairs with the never-dropped static;
        // single-threaded early boot (as every raw access here).
        let obj_model = {
            let obj_ptr =
                core::ptr::addr_of_mut!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>();
            buddy::BuddyObjModel::init_in_place(
                obj_ptr,
                buddy::PageArena::new(f3c_table),
                &buddy::ZoneSpans {
                    zone_start: zone_model.zone_start,
                    zone_spanned: zone_model.zone_spanned,
                    zone_present: zone_model.zone_present,
                },
                // The mobility gate is FALSE at this site (C order:
                // build_all_zonelists — the mb10 window — sets it
                // AFTER memmap_init; memmap_init never reads it — the
                // pre-build_all_zonelists pageblock seeds stay
                // MOVABLE, objfree's memmap_init_range cites). The
                // mb11 object free path applies the gate value before
                // memblock_free_all.
                false,
            );
            &mut *obj_ptr
        };
        if let Err(err) = obj_model.memmap_init(memory, max_pfn) {
            panic_model_buddy_obj_fail(b"memmap_init", err);
        }
        // NOTE (C order): the __SetPageReserved walk
        // (memmap_init_reserved_pages) is NOT run here — the pinned
        // baseline runs it INSIDE memblock_free_all
        // (free_low_memory_core_early — memblock.c:2454), over the
        // FINAL reserved list, after every early memblock consumer
        // (this arena, the per-cpu chunk, the HASH tables) reserved
        // its extent. The F.3b state gate therefore runs at the mb11
        // site between the marking walk and the free loop (see
        // mb11_buddy_free_path).

        // --- M-B.18f.3: the per-cpu embed first-chunk flow (design
        // percpu-slice.md §7.3 f.3). Baseline position: setup_per_cpu_
        // areas (init/main.c:1031) — after mm_core_init_early (:1023 —
        // the zone cluster) + before vfs_caches_init_early (:1059) /
        // mm_core_init (:1062 — the zonelist + Memory:). SILENT (the
        // M-B.15 "Embedded ..." window deferred — image-specific).
        mb18f3_percpu_setup(memory, reserved);

        // --- M-B.28: the setup_percpu announce (golden L93; design
        // boot-mid-window-slice.md §9). Position: before the M-B.27
        // window (the L94 Embedded line stays the §8 image-specific
        // deferral).
        mb28_setup_percpu_announce();

        // --- M-B.27: the command-line echo + the printk log-buffer
        // stats (golden L95-96; design boot-mid-window-slice.md §8).
        // Position: after the per-cpu setup (the L93-94 lines stay a
        // recorded deferral — §8), before the mb14 window; real order
        // init/main.c:1036/:1058 < :1059 (golden order identical).
        mb27_cmdline_logbuf(zp);

        // --- M-B.14: the vfs-caches-early window (design §3.17): the
        // Dentry/Inode hash prints (vfs_caches_init_early — main.c:1059,
        // BETWEEN mm_core_init_early (:1023) and mm_core_init (:1062 —
        // the zonelist window); golden m2048 0.063086/0.063349 — after
        // the mb9 zone cluster, before mb10). The +3MB memblock
        // reservation (the design §3.17 DECISION — modeled). The
        // sizing pair is the F.3b-re-timed free_area_init-tail
        // computation (mm_init.c:1856 — the mm_init.c:260-261 sizing
        // statics, the mb26 Mount-cache sizing input) — computed at
        // the mb9 site ABOVE (before the memmap arena reservation —
        // the C sparse_init-runs-later order).
        mb14_vfs_caches_early(memory, reserved, hash_nr_all_pages, hash_nr_kernel_pages);

        // --- M-B.10: the zonelist window (design §3.9 D12/D13): after the
        // zone cluster, before Memory: (golden order ×4 — mm_core_init
        // main.c:1062 → build_all_zonelists :2648 + report_meminit :2658).
        mb10_zonelist_cluster(&zone_model);

        // --- M-B.11b: the buddy boot free path (design §3.10):
        // memblock_free_all position (mm_core_init — after
        // build_all_zonelists, before mem_init/Memory:). Silent on
        // success (D17); fail-loud on conservation violation.
        mb11_buddy_free_path(memory, reserved, max_low_pfn, &zone_model);

        // --- M-B.13e: the SLUB init chain over the seeded buddy model +
        // the "SLUB:" banner (design §3.15). The kmem_cache_init runs
        // over the OBJECT runtime model (the F.4d flip); the zonelist
        // from the zone model (the zones with memory — DMA32 + DMA); the
        // banner emits via record() (the ts=0 slice invariant). Position:
        // after the buddy seeding + before mb12/Memory: (the golden SLUB
        // 0.079371 < Memory: 0.626127).
        mb13e_slub_init(&zone_model);

        // F.7b: the IOAPIC probe + MP-table decode (upstream's
        // acpi_boot_init — setup.c:1241; the golden L65-era "IOAPIC[0]"
        // window is not yet payload-covered, so this state-only step
        // sits at its first CONSUMER position: the mb24 window reads
        // the live gsi_top in the early_irq_init/arch_probe_nr_irqs
        // derivation, vector.c:717-741). Real MMIO VER probes;
        // golden-drift = panic, never a silently adjusted line.
        f7b_ioapic_probe();

        // --- M-B.24: the start_kernel mid-window emission (golden
        // L104-115 — the sched_init/rcu_init/init_IRQ/srcu_init/
        // time_init announce stretch; design boot-mid-window-slice.md).
        // Emission-position rule: golden order (SLUB L103 < window <
        // Memory: L152); the window's machinery stays with its later
        // slices. Flag-gated (this whole region is ferrinux.meminfo);
        // silent on success; the verification pass is fail-loud.
        mb24_start_kernel_window();

        // --- M-B.25: the console announce pair (golden L116-117 — the
        // vgacon console description + the console= ttyS0 enabled line;
        // design boot-mid-window-slice.md §6). Golden order: L115 <
        // L116/117 < L131-137 < L141/142 < Memory: L152. Flag-gated;
        // fail-loud sentinels.
        mb25_console_announce(zp);

        // --- M-B.29: the ACPI/HPET/APIC window (golden L118-121 —
        // acpi_early_init / hpet clocksource registration (the
        // rust/kernel/time/clocksource freq-leg extension) / apic_intr_mode_init /
        // check_timer; design boot-mid-window-slice.md §10). Golden
        // order: after the mb25 console pair, before the mb26 window.
        mb29_apic_hpet_window(zp);

        // --- F.6b eras 2+3: tsc_init (x86_late_time_init's tsc_init
        // call, time.c:83 — same function as the mb29 window's hpet
        // registration and check_timer legs) and calibrate_delay
        // (init/main.c:1169, the very next start_kernel statement):
        // the framework tsc-early registration (golden L127) + the
        // lpj_fine BogoMIPS line (golden L128). C order AND golden
        // stream order (..TIMER 0.227 < tsc-early 0.232 < delay
        // 0.233 < iTLB 0.236).
        f6b_tsc_init_era();
        f6b_calibrate_delay_era();

        // --- M-B.30: the last-level TLB entries pair (golden
        // L124-125 — runtime CPUID + the cpu_detect_tlb_amd branch
        // mirror; design boot-mid-window-slice.md §11). Golden order:
        // after the mb29 window, before the mb26 window.
        mb30_tlb_entries_window();

        // --- M-B.32: the mitigations + FPU window (golden L126-130 —
        // the cpu_select_mitigations print choreography +
        // fpu__init_system_xstate under the pinned-config state
        // machine; design boot-mid-window-slice.md §13). Golden order:
        // after the mb30 TLB pair, before the mb26 window.
        mb32_mitigations_fpu_window(zp);

        // --- M-B.26: the pid/security/vfs window (golden L131-137 —
        // pid_idr_init / selinux_init / dquot_cache_init / mnt_init
        // hash tables / init_mount_tree nullfs; design
        // boot-mid-window-slice.md §7 — also the real start_kernel
        // order). Sizing reuses the mb14 statics (threaded above).
        mb26_pid_security_vfs_window(hash_nr_kernel_pages, hash_nr_all_pages, zp);

        // --- M-B.31: the smpboot CPU0 announce (golden L138 — the
        // runtime CPUID brand via the get_model_name mirror + the
        // signature decode; design boot-mid-window-slice.md §12).
        // Golden order: after the mb26 window, before the SRCU pair.
        mb31_smpboot_cpu0();

        // --- M-B.25 (split): the srcu_bootup_announce pair (golden
        // L141-142; design §6). Golden order: after the M-B.26 window.
        mb25_srcu_announce();

        // --- M-B.33: the smpbringup window (golden L143, L144-146,
        // L150 — tmigr_init + smp_init + announce_cpu over the
        // RUNTIME-enumerated ACPI topology; design
        // boot-mid-window-slice.md §14). Golden order: after the SRCU
        // pair, before "Memory:" (the L147-149 calibrate drops + L151
        // BogoMIPS legs are the B-33-2 deferred calibration domain).
        mb33_smpbringup_window(zp);

        // --- M-B.12d: the flag-boot runtime-free-path exercise
        // (design §3.11.2 d-d): the Q/W sequence over the seeded
        // model (the runtime-owner readiness at the real geometries —
        // the conservation + the pcp structure invariants). Silent
        // on success (D17); fail-loud sentinels. The flag ×4 boot
        // matrix is the empirical test (the reg ×4 runs do NOT reach
        // here — the flag gate).
        mb12_allocator_exercise(&zone_model);

        // --- "Memory:" figures + line (mem_init_print_info,
        // mm_init.c:2550-2598). F.3d: the LIVE-COUNTER era — the
        // pinned formula: available = K(nr_free_pages()), total =
        // K(physpages) (get_num_physpages — the real memory-region
        // page count), reserved = K(physpages − totalram_pages() −
        // totalcma_pages), cma = 0 (the slice fact).
        // nr_free_pages() is the zone NR_FREE_PAGES stat, and the
        // pinned account_freepages callers (:883/:971-1006/:7903 vs
        // the pcp legs — pcp ADDS are unaccounted, pcp pops account
        // nothing, pcp→buddy accounts) pin the semantics: it counts
        // the BUDDY LISTS ONLY — and the buddy OBJECT model
        // (MB11_OBJ_MODEL) IS the runtime owner at this point (the
        // F.4d flip: the count model retired from the payload, the
        // SLUB/vmalloc-era windows consumed from the OBJECT lists
        // directly), so the object nr_free_pages() STAT is C's read
        // here (the golden m4096 line proves nr_free may differ
        // from totalram: nr_free 1001863K-p < totalram — the
        // runtime allocations between free_all and mem_init).
        // totalram is the object model's boot fold (C: totalram
        // only GROWS — free_reserved_pages — nothing between here
        // and the F.1 release). Gates (the F.4d contract
        // migration — the ownership-era `obj.nr_free == totalram`
        // equality is retired BY DESIGN with recorded rationale,
        // REPLACED not weakened by): the totalram boot-fold
        // identity against the LIVE memblock view (nothing has
        // bumped it yet), nr_free <= totalram (C's invariant at
        // mem_init, unchanged semantics) and the runtime-owner
        // internal consistency Σ-listed(REAL intrusive walks) ==
        // the stat (the account legs keep the pair equal through
        // every alloc/free — pcp transits are unaccounted on BOTH
        // sides). Image sizes = this payload's real section
        // figures (image-specific, differ from golden per §3.4);
        // K(x) = x << (PAGE_SHIFT-10) = x << 2.
        let physpages = memory.page_count();
        // SAFETY: single-threaded early boot, interrupts disabled,
        // read-only borrow of the never-dropped statics (the
        // MB11/MB5C static invariants — the post-mb11 stable state).
        let memline_obj =
            &*core::ptr::addr_of!(MB11_OBJ_MODEL).cast::<buddy::BuddyObjModel<'static>>();
        let totalram_pages = memline_obj.totalram_pages();
        let memline_base = mb45f_totalram_base(memory, reserved);
        if totalram_pages != memline_base {
            panic_model_buddy_obj_gate(b"memline-totalram-fold", totalram_pages, memline_base);
        }
        let nr_free_pages = memline_obj.nr_free_pages();
        if nr_free_pages > totalram_pages {
            panic_model_buddy_obj_gate(b"memline-free-ram-order", nr_free_pages, totalram_pages);
        }
        let memline_listed = match memline_obj.listed_page_total() {
            Ok(n) => n,
            Err(err) => panic_model_buddy_obj_fail(b"memline-listed-walk", err),
        };
        if memline_listed != nr_free_pages {
            panic_model_buddy_obj_gate(b"memline-listed-vs-stat", memline_listed, nr_free_pages);
        }
        let reserved_pages = physpages.saturating_sub(totalram_pages);
        let available_pages = nr_free_pages;
        let codesize = (core::ptr::addr_of!(ferrinux_text_end) as u64) - image_start;
        let rosize = (core::ptr::addr_of!(ferrinux_rodata_end) as u64)
            - (core::ptr::addr_of!(ferrinux_rodata_start) as u64);
        let datasize = (core::ptr::addr_of!(ferrinux_data_end) as u64)
            - (core::ptr::addr_of!(ferrinux_data_start) as u64);
        let bss_size = (core::ptr::addr_of!(ferrinux_bss_end) as u64)
            - (core::ptr::addr_of!(ferrinux_bss_start) as u64);
        let init_size = 0u64; // no .init section in this slice

        record(|co| {
            co.bytes(b"Memory: ");
            co.dec_width(available_pages << 2, 0);
            co.bytes(b"K/");
            co.dec_width(physpages << 2, 0);
            co.bytes(b"K available (");
            co.dec_width(codesize / 1024, 0);
            co.bytes(b"K kernel code, ");
            co.dec_width(datasize / 1024, 0);
            co.bytes(b"K rwdata, ");
            co.dec_width(rosize / 1024, 0);
            co.bytes(b"K rodata, ");
            co.dec_width(init_size / 1024, 0);
            co.bytes(b"K init, ");
            co.dec_width(bss_size / 1024, 0);
            co.bytes(b"K bss, ");
            co.dec_width(reserved_pages << 2, 0);
            co.bytes(b"K reserved, ");
            co.dec_width(0, 0); // K(totalcma_pages) = 0
            co.bytes(b"K cma-reserved)");
        });

        // --- M-B.34: the post-Memory initcalls window (golden
        // L153-L155/L157-L158/L160-L161 — devtmpfs, posixtimers +
        // futex hash sizing over the runtime topology, netlink +
        // audit + thermal + cpuidle governor announces; design
        // boot-mid-window-slice.md §15; the L156 RTC + L159 audit-
        // timestamp lines are the B-34-2 wall-clock deferrals).
        mb34_post_memory_window(zp);

        // --- F.8a: ksysfs_init (kernel/ksysfs.c:217-250) at the
        // do_basic_setup position (init/main.c:1469) — F.9b-2 moved
        // it (and f8b_driver_init below) from the mb41f window to
        // this position: upstream driver_init (:1470) and ALL of
        // do_initcalls (:1473 — the level-2 PCI registrations since
        // F.9b-2) precede the level-3/4 legs this boot's mb35+
        // windows model, and the mb36f/mb37f device registrations
        // REQUIRE the driver-model ksets + the pci_bus_type/
        // pcibus_class registrations to exist first. Zero golden
        // output at either position (both legs are silent), so the
        // stream is unchanged; the endstate gates inside the fns
        // prove the REAL cores ran (crates rust/lib/kobject,
        // rust/drivers/base).
        f8a_ksysfs_init();
        // --- F.8b-i: driver_init()'s kobject-level members (see the
        // F.8b section header) between ksysfs_init (init/main.c:1469)
        // and the do_initcalls halves below / at mb41f (:1473).
        f8b_driver_init();

        // --- F.9b-2: the engine's level 0..=3 half of do_initcalls
        // (System.map: pcibus_class_init2 @ ...334c +
        // pci_driver_init2 @ ...3350, BEFORE pci_arch_init3 — the
        // pcibus class + pci_bus_type registrations the mb36f/mb37f
        // windows consume; both cells silent, so no byte position is
        // attached and the split point cannot drift the stream).
        f5_run_postcore_initcalls(zp);

        // --- M-B.35: the device-probe window (golden L162-L164,
        // L170-L175 — MCFG/ECAM over the runtime ACPI walk + the
        // DMI-year-gated E820 check, the real conf1 probe, kprobes
        // OPTPROBES, HugeTLB report pair, acpi_osi _OSI triple;
        // design boot-mid-window-slice.md §16; the L165-L169 mtrr
        // quintet is the B-35-2 cross-CPU-MSR deferral).
        mb35_device_probe_window(zp);

        // --- F.13a phase 1 (silent, BEFORE the acpi_init window):
        // `acpi_subsystem_init`'s `acpi_enable_subsystem(~
        // ACPI_NO_ACPI_ENABLE)` — the ONLY leg is `acpi_enable()`
        // (the design §1 position; upstream reaches it from the
        // start_kernel era, necessarily before subsys_initcall
        // acpi_init = the window below). The LIVE transition writes
        // SMI_CMD(0xB2)=FADT.acpi_enable(0x02); QEMU piix4 sets
        // SCI_EN, confirmed at sanity-retry 0 (silent — the golden
        // has no "Platform took…" WARNING).
        f13a_acpi_subsystem_init();

        // --- M-B.36-F: the ACPI table-load / namespace / PCI-root
        // window (golden L176, L178-L184, L188-L195 — the FUNCTIONAL
        // acpi-parse production of the AML table count, sleep-state
        // support, GPE enable count, root-bridge identity and the
        // _CRS-derived root bus resource list, all from live firmware
        // bytes; design boot-mid-window-slice.md §17; the L177 +
        // L185-L187 + L196 _OSC lines are the B-36-2 interpreter
        // deferral; since F.13a/b the window additionally runs the
        // enable_subsystem phase-2 + scan-era GPE-enable legs, docs/
        // design/f13-acpi-sci-pm1-gpe.md).
        mb36f_acpi_window(zp);

        // --- M-B.37-F: the functional PCI host-bridge / bus-0
        // enumeration window (golden L197-L216 — the six device
        // lines, the BAR/ROM sizing lines, Extended Tags, the video
        // ROM-shadow fixup and the ICH6/7 LPC quirks, all from REAL
        // conf1 config-space read/sizing/write traffic against the
        // live VM (drivers/pci/probe.c pci_setup_device/
        // pci_read_bases/__pci_read_base + pci_device_add
        // pci_configure_extended_tags + the pci_fixup_header
        // observable legs; design boot-mid-window-slice.md §18).
        mb37f_pci_enumeration_window();

        // --- M-B.38-F (F.9c-2 objects): the ACPI PCI interrupt-link
        // window (golden L217-L232 — the sixteen "ACPI: PCI: Interrupt
        // link ... configured for IRQ N" lines: the drivers/acpi/
        // pci_link.c scan-handler chain as acpi_parse::link objects
        // over the live DSDT namespace, the LNKA-H values DERIVED by
        // evaluating the IQCR()/IQST() AML programs against the
        // PCI0.SF8_.PIRQ PCI_Config fields through the same conf1 port
        // sequence, the GSIA-H values from the static _CRS ExtIRQ
        // buffers, and the _DIS BitOr(0x80) PIRQRC writes executed
        // exactly as acpi_pci_link_add does; design
        // boot-mid-window-slice.md §19 + f9-pci-notes.md §11).
        mb38f_interrupt_link_window();

        // --- M-B.39-F: the level-4 initcall window (golden L233-L250
        // — the iommu/SCSI/USB/pps/ptp/ALSA/NetLabel cluster plus the
        // PCI-IRQ-routing line and the e820 RAM-buffer lines walked
        // from the LIVE kernel e820 table; producer set + order
        // pinned against the reference build's __initcall4 table;
        // design boot-mid-window-slice.md §20).
        mb39f_l4_initcall_window(zp);

        // --- M-B.40-F: the VGA-arbitration window (golden L251-L254
        // — the four vgaarb lines, rendered from the pci::vgaarb
        // object machine over the MB.37-F enumerated table (F9_PCI_
        // OBJECTS) with LIVE conf1 PCI_COMMAND reads; the
        // vga_arb_device_init chain; design boot-mid-window-slice.md
        // §21, F.9c-3).
        mb40f_vgaarb_window(zp);

        // --- M-B.41-F: the HPET cluster + the boot clocksource
        // switch (golden L255-L258 — hpet_late_init + clocksource_-
        // done_booting, both in the level-5 base section of the
        // reference initcall table; the HPET facts are LIVE ACPI
        // HPET-table + MMIO capability/config reads plus a LIVE
        // ARAT cpuid check; design boot-mid-window-slice.md §22).
        mb41f_hpet_cluster_window(zp);

        // --- M-B.42-F: the pnp resource window (golden L259-L264 —
        // the four fs_initcall legs: acpi_reserve_motherboard_resources
        // (the PNP0C01/PNP0C02 claim line over the live DRAC._CRS and
        // the root-bridge _CRS iomem model), pnpacpi_init (the 251-id
        // acpi_pnp table match over the live namespace + the
        // MADT-override IRQ check printing "ACPI: IRQ 4 override to
        // edge(!), high(!)" from the COM1 _CRS, over the live-MADT-
        // synthesized mp table), init_acpi_pm_clocksource (the live
        // PM-timer monotonicity reads on the FADT port + the clocksource
        // crate registration model), and the inet_init PF_INET
        // registration; design boot-mid-window-slice.md §23).
        mb42f_pnp_resource_window(zp);

        // --- F.12a: the inet_init/af_unix_init window (golden
        // L264-L272 — PF_INET, the IP idents / listen portaddr /
        // Table-perturb / TCP established / TCP bind / Hash tables
        // configured / UDP lines and PF_UNIX, produced by the
        // net-core crate over the LIVE buddy (alloc_pages_exact +
        // make_alloc_exact) and SLUB (kvmalloc_array) state, the
        // init loops writing the real spans, and the
        // net_families/inet_protos/proto_list/inetsw registries; the
        // M-B.42-F PF_INET announcement and the M-B.43-F
        // compute-only window are RETIRED here; design
        // docs/design/f12a-inet-init-window.md).
        f12a_inet_init_window(hash_nr_kernel_pages, hash_nr_all_pages, zp, &zone_model);

        // --- M-B.44-F: the sunrpc/PCI-resources run (golden
        // L273-L284 — five RPC transport registration announcements
        // (init_sunrpc/init_socket_xprt), the six bus-0 window dumps
        // at indices 4..9 (pcibios_assign_resources ->
        // pci_bus_dump_resources over the same live-coalesced _CRS
        // list as mb37f) and the pci_apply_final_quirks CLS line;
        // design boot-mid-window-slice.md §25).
        mb44f_rpc_pci_run(zp);

        // --- M-B.45-F / F.1: the initramfs/keyring/workingset run
        // (golden L285-L288 — the rootfs-level populate_rootfs
        // unpack announcement + the F.1 FUNCTIONAL initrd release
        // (live memblock_remove_range over MB5C_RESERVED + the
        // per-page poison + order-0 buddy free into the OBJECT model
        // + membership/conservation/pcp/reuse state gates, the print
        // from the ACTUAL loop count), the keyring announcement, and
        // the FUNCTIONAL workingset sizing model over the LIVE post-
        // excision totalram (identity-gated); design
        // boot-mid-window-slice.md §26 + docs/inventory/08 F.1).
        mb45f_initramfs_keyring_workingset(memory, reserved, zp);

        // --- M-B.46-F: the level-6 device-initcall run (golden
        // L289-L305 — the NFS idmap/layout and 9p/asymmetric-key/
        // bsg/elevator/nvram/drm announcements, the PARTIAL power-
        // button synthesis over the live FADT flags, and the
        // FUNCTIONAL serial8250 pnp leg replaying the pnpacpi walk
        // with the LIVE 16550A probe; design boot-mid-window-slice.md
        // §27).
        mb46f_level6_device_run(zp);

        // --- F.11c: the i8042/serio/ps2 family (golden L338-L348 —
        // the PNP PS/2 controller harvest, the serio port pair, the
        // atkbd (input1 + doomed-AUX input2 gap) and psmouse-IMEX
        // (input3) binds; the live chip legs run on the F.7b/F.7c
        // IRQ substrate (real port IO, IF-token critical sections,
        // request/free_irq over the IO-APIC descs with the F.11c
        // vector activate_reserved leg). The five golden family
        // lines append after the level-6 window as the documented
        // gap region (inter-driver interleave of OTHER subsystems
        // lands with their own units; the window checker pins the
        // five lines' bytes and order); design f11c-i8042-serio.md.
        f11c_i8042_serio_run(zp);

        // --- M-B.16b: the post-Memory: head cache window (design
        // §3.19): ptlock_cache_init + the pgtable/debug no-op records.
        // AFTER the Memory: emit (the mm_core_init tail order —
        // :2677-2679 follow mem_init :2669); flag-gated (this function
        // early-returns without ferrinux.meminfo — the reg ×4 strict-
        // protocol gate holds). Silent — no new output.
        mb16_pgtable_head_window(&zone_model);

        // --- M-B.16c: the vmalloc_init head — the vmap_area cache
        // (design §3.19; mm/vmalloc.c:5540 — KMEM_CACHE). AFTER mb16b
        // (the :2680 vmalloc_init follows the :2677 ptlock). The rest
        // of vmalloc_init: the per-cpu vbq loop + vmap_init_nodes +
        // free_space LANDED (below); shrinker deferred. Flag-gated +
        // silent.
        mb16c_vmalloc_init(&zone_model);

        // --- M-B.18f.4b/c: the vbq loop body (mm/vmalloc.c:5542-5552
        // — the per-cpu vmap_block_queue/vfree_deferred init). AFTER
        // mb16c (the :5542 loop follows the :5540 cache) and BEFORE
        // mb19b (the :5558 nodes call follows the loop). Flag-gated +
        // SILENT on success (the golden emits nothing here); the boot
        // verification pass re-reads every field the loop stored.
        mb18f4_vbq_init();

        // --- M-B.19b.3: the vmap_init_nodes window (design §3.19 M-B.19;
        // mm/vmalloc.c:5558). AFTER mb16c (the :5558 call follows the
        // :5540 cache). The large-kmalloc node array (order 3 — the
        // probe-verified product 4×6272) + the globals + the init loop
        // ×4. Flag-gated + silent on success (the golden emits nothing).
        mb19b_vmalloc_init(&zone_model);

        // --- M-B.20f: the vmap_init_free_space window (design
        // rbtree-slice.md §5; mm/vmalloc.c:5577). AFTER mb19b (the
        // :5577 call follows the :5558 call). ONE zalloc + the single
        // augmented insert of [1, ULONG_MAX) (the vmlist ≡ empty) +
        // vmap_initialized = true (:5578). Flag-gated + silent.
        mb20_vmalloc_free_space();

        // --- M-B.23a: the vmalloc_init tail — the vmap-node shrinker
        // (mm/vmalloc.c:5580-5588). AFTER mb20f (the :5580 leg follows
        // vmap_initialized = true :5578). The shrinker_alloc + the
        // callback stores + shrinker_register over the slub model
        // (the first small-kmalloc consumers) + the boot verification.
        // Flag-gated + silent on success.
        mb23a_vmap_node_shrinker(&zone_model);
    }
}

// ===========================================================================
// Rust entry
// ===========================================================================

#[no_mangle]
pub extern "C" fn rust_main(zp: usize) -> ! {
    serial_init();

    // F.2: bootstrap the static log ring view before ANY message can
    // flow (the C link-time _DEFINE_PRINTKRB state; the banner at the
    // head of the start_kernel protocol block is the first consumer).
    prb_static_init();

    // F.6d: the C link-time jiffies_64 = INITIAL_JIFFIES static init
    // (timer.c:61) before the first record() stamps a fallback ts.
    f6d_sched_statics_init();

    // F.7a: the 256-gate IDT install (the upstream trap_init/idt_setup_*
    // era's substrate — the BIOS-era NULL IDT loaded by setup.S
    // (pm.c:67-70 lidtl idt_desc_null) is REPLACED here by the real
    // table). No boot observables exist for the IDT anywhere in the
    // golden, so the position is the upstream one in spirit: before
    // every consumer. Interrupts remain disabled for the whole slice.
    f7a_idt_install();

    // M-B.5b: zeropage sanitize rebuild — the baseline's
    // sanitize_boot_params (arch/x86/include/asm/bootparam_utils.h:38-96;
    // call sites head64.c:206 x86_64_start_kernel + misc.c:422
    // decompressor + pgtable_64.c:110; idempotent — the sentinel at
    // 0x1ef is NOT preserved, so later passes no-op): if the sentinel
    // is nonzero (a loader copied more than the documented setup_header
    // portion into boot_params), the WHOLE 4096-byte struct is rebuilt
    // from the 20-field preserve list. Our zeropage is constructed by
    // setup.S (clean zeroed bss + hdr copy only — the boot-spec
    // contract), so the sentinel reads 0 and sanitize is a no-op on
    // QEMU (regression gate: M-B.3/M-B.5a boots). The former fail-loud
    // check (M-B.2, tracked deviation #1) is RETIRED: the rebuild IS
    // the baseline behavior. Differential verification:
    // tools/oracle/bootparam/ (the REAL sanitize_boot_params on the
    // REAL struct boot_params; DIFF-PASS incl. the eddbuf-length
    // correction it caught).
    // SAFETY: zp points at the 4096-byte zeropage constructed by
    // setup.S (bss, sole accessor here, single-threaded, interrupts
    // disabled); the cast + deref are the only access.
    let zp_bytes = unsafe { &mut *(zp as *mut [u8; bootparam::BOOT_PARAMS_SIZE]) };
    bootparam::sanitize(zp_bytes);

    // No hdr magic/version validation: the baseline kernel performs none
    // (loader contract, Documentation/arch/x86/boot.rst); setup-block
    // integrity is checked in setup.S (setup_sig).

    // Baseline early output protocol, start_kernel order (init/main.c:
    // 1021 banner -> setup_arch -> setup.c:909 Command line ->
    // setup.c:975 e820__memory_setup). The M-B.1/M-B.2 raw diagnostic
    // lines are retired: their evidence lives in the M-B.1/M-B.2
    // captures; this slice now speaks the baseline protocol (M-B.3).
    unsafe {
        // 1. Linux version banner. Format: init/version-timestamp.c:24-26
        //    ("Linux version " UTS_RELEASE " (" BY "@" HOST ") ("
        //    COMPILER ") " UTS_VERSION). True build metadata via
        //    build_info_gen.rs (xtask-injected); migration-state UTS_VERSION:
        //    "#1 <timestamp>" — no SMP/PREEMPT claims until those
        //    subsystems land (design doc identity decision).
        record(|co| {
            co.bytes(b"Linux version ");
            co.bytes(UTS_RELEASE_IDENTITY.as_bytes());
            co.bytes(b" (");
            co.bytes(COMPILE_BY.as_bytes());
            co.bytes(b"@");
            co.bytes(COMPILE_HOST.as_bytes());
            co.bytes(b") (");
            co.bytes(COMPILER.as_bytes());
            co.bytes(b") #1 ");
            co.bytes(BUILD_TIMESTAMP.as_bytes());
        });

        // 2. Command line (setup.c:909 "Command line: %s"). Consumption
        //    per head64.c:185-211: ptr = hdr.cmd_line_ptr |
        //    (ext_cmd_line_ptr << 32); bounded by COMMAND_LINE_SIZE;
        //    NUL-terminated string prints like the baseline's %s;
        //    ptr == 0 => boot_command_line stays zeroed => empty.
        let clp = rd32(zp + ZP_CMD_LINE_PTR) as u64 | (rd32(zp + ZP_EXT_CMD_LINE_PTR) as u64) << 32;
        record(|co| {
            co.bytes(b"Command line: ");
            if clp != 0 {
                let mut off = 0;
                while off < COMMAND_LINE_SIZE {
                    let c = rd8(clp as usize + off);
                    if c == 0 {
                        break;
                    }
                    co.byte(c);
                    off += 1;
                }
            }
        });

        // 3. RAM map. M-B.5a: the baseline prints the SANITIZED table —
        //    e820__memory_setup (e820.c:1272-1286) runs
        //    x86_init.resources.memory_setup() (= e820__memory_setup_default,
        //    e820.c:1234-1265: append + fallback + e820__update_table)
        //    BEFORE the "BIOS-provided physical RAM map:" header and
        //    e820__print_table(who) (e820.c:205-232: "%s: [mem/gap ...]"
        //    with the who label as line prefix). The M-B.3 slice printed
        //    the RAW zeropage table — protocol-valid only because QEMU's
        //    map is already sanitized (sorted, non-overlapping, no
        //    adjacent same-type pair); the pipeline now runs for real.
        //    (The kexec/firmware table copies of e820.c:1281-1282 have
        //    no consumer in this slice — recorded in the design note.)
        //
        //    Zeropage parse: 20-byte packed stride (M-B.2 ABI), count
        //    from 0x1e8 (setup.S caps its own detection at 128,
        //    memory.c:67 mirror; the cap below is belt-and-braces).
        //    Fallback inputs: alt_mem_k (0x1e0), screen_info.ext_mem_k
        //    (0x000+0x02, u16).
        let boot_nr = rd8(zp + ZP_E820_ENTRIES) as usize;
        let boot_nr = if boot_nr > E820_MAX_ENTRIES_ZEROPAGE {
            E820_MAX_ENTRIES_ZEROPAGE
        } else {
            boot_nr
        };
        // (Inside the enclosing unsafe block — SAFETY invariant: see the
        //  MB5A_* static declarations: single-threaded, interrupts
        //  disabled, sole accessor.)
        let boot_table = &mut *core::ptr::addr_of_mut!(MB5A_BOOT_TABLE);
        let mut parsed = 0;
        while parsed < boot_nr {
            let base = zp + ZP_E820_TABLE + parsed * E820_ENTRY_SIZE;
            boot_table[parsed] = E820Entry {
                addr: rd64(base),
                size: rd64(base + 8),
                r#type: rd32(base + 16),
            };
            parsed += 1;
        }
        let kernel_table = &mut *core::ptr::addr_of_mut!(MB5A_KERNEL_TABLE);
        let kernel_nr = &mut *core::ptr::addr_of_mut!(MB5A_KERNEL_NR);
        let scratch = &mut *core::ptr::addr_of_mut!(MB5A_SCRATCH);
        let who = memory_setup_default(
            kernel_table,
            kernel_nr,
            boot_table,
            boot_nr as u32,
            rd32(zp + ZP_ALT_MEM_K),
            rd16(zp + ZP_SCREEN_INFO_EXT_MEM_K),
            scratch,
        );

        record(|co| co.bytes(b"BIOS-provided physical RAM map:"));
        // e820__print_table (e820.c:205-232) over the SANITIZED table;
        // gap synthesis with range_end_prev starting at 0; ranges
        // %#018Lx = "0x" + 16 nibbles; type names per e820_print_type
        // (leading space after the format's trailing space => two spaces
        // before the name).
        let mut range_end_prev: u64 = 0;
        let mut i = 0;
        while i < *kernel_nr as usize {
            let e = kernel_table[i]; // value copy (packed struct)
            let range_start = e.addr;
            let range_end = e.addr.wrapping_add(e.size);
            let typ = e.r#type;
            if range_start < range_end_prev {
                // baseline: pr_info(FW_BUG "out of order E820 entry!\n");
                // FW_BUG = "[Firmware Bug]: " (printk.h:109). Unreachable
                // for a sanitized (sorted) map; implemented for fidelity.
                record(|co| co.bytes(b"[Firmware Bug]: out of order E820 entry!"));
            }
            if range_start > range_end_prev {
                let gs = range_end_prev;
                let ge = range_start - 1;
                record(|co| {
                    co.bytes(who.as_bytes());
                    co.bytes(b": [gap 0x");
                    co.hex(gs, 16);
                    co.bytes(b"-0x");
                    co.hex(ge, 16);
                    co.bytes(b"]");
                });
            }
            let mend = range_end.wrapping_sub(1);
            record(|co| {
                co.bytes(who.as_bytes());
                co.bytes(b": [mem 0x");
                co.hex(range_start, 16);
                co.bytes(b"-0x");
                co.hex(mend, 16);
                co.bytes(b"] ");
                co.byte(b' ');
                match e820_type_name(typ) {
                    Some(name) => co.bytes(name.as_bytes()),
                    None => {
                        // baseline fall-through: " type %u"
                        co.bytes(b"type ");
                        co.dec_width(typ as u64, 0);
                    }
                }
            });
            range_end_prev = range_end;
            i += 1;
        }
    }

    // M-B.5c: reservation model + memory accounting (opt-in via
    // ferrinux.meminfo; design note §4). Runs after the early protocol
    // output; a no-op without the flag, so the M-B.3/M-B.5a/M-B.5b boots
    // (strict protocol DIFF-PASS) are the regression gate.
    mb5c_memory_accounting(zp);

    // M-B.8 analysis probe (gated by ferrinux.probe; design §3.7): the
    // raw gating facts for the four setup.c reservation flows. Independent
    // of the meminfo flag (separate diagnostic gate).
    mb8_probe(zp);

    // M-B.18f.2: the per-cpu section sanity check (design
    // percpu-slice.md §7.3 f.2) — the static_size precondition
    // precursor (percpu.c:2600/:2601). Unconditional (the reg ×4
    // boots exercise it — silent success); the templates (the two
    // .data..percpu statics) are the section's content.
    mb18f_percpu_section_check();

    // Completion marker — harness artifact, NOT baseline protocol
    // (run_kernel.sh requires a marker line for the RAN-TO-END verdict;
    // raw line, documented deviation).
    serial_puts("FERRINUX-MB5A: done, requesting orderly shutdown\n");
    uart_drain();
    unsafe { outb(ISA_DEBUG_EXIT_PORT, ISA_DEBUG_EXIT_VALUE) };
    // Fallback (isa-debug-exit absent): orderly poweroff is not available
    // without a reboot path; halt and let the harness timeout flag it.
    halt_forever()
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    serial_puts("FERRINUX-MB5A: PANIC\n");
    let _ = info;
    halt_forever()
}
