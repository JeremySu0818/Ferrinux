// Ferrinux x86_64 kernel payload — M-B.1 boot slice.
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

// ===========================================================================
// Boot assembly (E-001 exception; constants verified against baseline v7.3.9)
// ===========================================================================
core::arch::global_asm!(r#"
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

# ---- Boot stack (4 KiB) ----
    .section .boot_bss, "aw", @nobits
    .balign 16
boot_stack:
    .fill   4096, 1, 0
    .globl  boot_stack_top
boot_stack_top:
"#);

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

fn put_hex(v: u64, digits: usize) {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut i = digits;
    while i > 0 {
        i -= 1;
        serial_putc(HEX[((v >> (i * 4)) & 0xf) as usize]);
    }
}

fn put_dec(v: u64) {
    // no-alloc decimal output via a fixed 20-digit buffer on the stack
    let mut buf = [0u8; 20];
    if v == 0 {
        serial_putc(b'0');
        return;
    }
    let mut i = buf.len();
    let mut x = v;
    while x > 0 && i > 0 {
        i -= 1;
        buf[i] = b'0' + (x % 10) as u8;
        x /= 10;
    }
    serial_puts(unsafe { core::str::from_utf8_unchecked(&buf[i..]) });
}

// ---- zeropage observation (offsets verified: bootparam.h, setup_header
// field table; see docs/design/x86-boot-slice.md) ----

const ZP_HDR_VERSION: usize = 0x206;
const ZP_TYPE_OF_LOADER: usize = 0x210;
const ZP_LOADFLAGS: usize = 0x211;
const ZP_RAMDISK_IMAGE: usize = 0x218;
const ZP_RAMDISK_SIZE: usize = 0x21c;
const ZP_CMD_LINE_PTR: usize = 0x228;
const ZP_ALT_MEM_K: usize = 0x1e0;
const ZP_E820_ENTRIES: usize = 0x1e8;
const ZP_KBD_STATUS: usize = 0x1eb;
const ZP_E820_TABLE: usize = 0x2d0;
const E820_ENTRY_SIZE: usize = 24;

// e820 type numbers (include/uapi/asm-generic/e820.h); names are the
// conventional short forms.
fn e820_type_name(t: u32) -> &'static str {
    match t {
        1 => "RAM",
        2 => "reserved",
        3 => "ACPI",
        4 => "NVS",
        5 => "UNUSABLE",
        _ => "OTHER",
    }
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

fn print_cstr_at(addr: usize) {
    let mut off = 0;
    while off < 4096 {
        let c = unsafe { rd8(addr + off) };
        if c == 0 {
            break;
        }
        serial_putc(c);
        off += 1;
    }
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
    // M-B.1 installs no IDT and never enables interrupts), so HLT hangs
    // permanently. The Rust loop is a safety net should control ever
    // return; no asm labels are needed (label syntax inside asm!
    // templates is a duplication hazard when inlined twice).
    loop {
        unsafe { asm!("hlt", options(nostack, preserves_flags)) };
    }
}

// ===========================================================================
// Rust entry
// ===========================================================================

#[no_mangle]
pub extern "C" fn rust_main(zp: usize) -> ! {
    serial_init();
    serial_puts("FERRINUX-MB1: rust entry (long mode) reached\n");

    // zeropage location observed by the setup block handoff
    serial_puts("FERRINUX-MB1: zeropage=0x");
    put_hex(zp as u64, 8);
    serial_putc(b'\n');

    // header facts (loader-patched values must be visible)
    unsafe {
        serial_puts("FERRINUX-MB1: hdr protocol=0x");
        put_hex(rd16(zp + ZP_HDR_VERSION) as u64, 4);
        serial_puts(" type_of_loader=0x");
        put_hex(rd8(zp + ZP_TYPE_OF_LOADER) as u64, 2);
        serial_puts(" loadflags=0x");
        put_hex(rd8(zp + ZP_LOADFLAGS) as u64, 2);
        serial_putc(b'\n');

        // command line
        let clp = rd32(zp + ZP_CMD_LINE_PTR) as usize;
        serial_puts("FERRINUX-MB1: cmdline=");
        if clp != 0 {
            print_cstr_at(clp);
        }
        serial_putc(b'\n');

        // ramdisk
        let rimg = rd32(zp + ZP_RAMDISK_IMAGE) as u64;
        let rsize = rd32(zp + ZP_RAMDISK_SIZE) as u64;
        serial_puts("FERRINUX-MB1: ramdisk=");
        if rimg != 0 {
            serial_puts("addr=0x");
            put_hex(rimg, 8);
            serial_puts(" size=");
            put_dec(rsize);
        } else {
            serial_puts("none");
        }
        serial_putc(b'\n');

        // legacy memory fields (e801 / 0x88 probes, keyboard status)
        serial_puts("FERRINUX-MB1: alt_mem_k=");
        put_dec(rd16(zp + ZP_ALT_MEM_K) as u64);
        serial_puts(" kbd_status=0x");
        put_hex(rd8(zp + ZP_KBD_STATUS) as u64, 2);
        serial_putc(b'\n');

        // e820 map (raw entries; semantic comparison against the golden
        // capture's processed "BIOS-e820:" lines is done by the test tooling)
        let n = rd8(zp + ZP_E820_ENTRIES) as usize;
        serial_puts("FERRINUX-MB1: e820 entries=");
        put_dec(n as u64);
        serial_putc(b'\n');
        let mut i = 0;
        while i < n && i < 128 {
            let base = rd64(zp + ZP_E820_TABLE + i * E820_ENTRY_SIZE);
            let size = rd64(zp + ZP_E820_TABLE + i * E820_ENTRY_SIZE + 8);
            let typ = rd32(zp + ZP_E820_TABLE + i * E820_ENTRY_SIZE + 16);
            serial_puts("FERRINUX-MB1: e820[");
            put_dec(i as u64);
            serial_puts("] base=0x");
            put_hex(base, 16);
            serial_puts(" size=0x");
            put_hex(size, 8);
            serial_puts(" type=");
            put_dec(typ as u64);
            serial_putc(b' ');
            serial_puts(e820_type_name(typ));
            serial_putc(b'\n');
            i += 1;
        }
    }

    serial_puts("FERRINUX-MB1: done, requesting orderly shutdown\n");
    uart_drain();
    unsafe { outb(ISA_DEBUG_EXIT_PORT, ISA_DEBUG_EXIT_VALUE) };
    // Fallback (isa-debug-exit absent): orderly poweroff is not available
    // without a reboot path; halt and let the harness timeout flag it.
    halt_forever()
}

#[panic_handler]
fn panic(info: &PanicInfo) -> ! {
    serial_puts("FERRINUX-MB1: PANIC\n");
    let _ = info;
    halt_forever()
}