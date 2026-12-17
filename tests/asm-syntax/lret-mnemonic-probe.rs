#![no_std]
#![no_main]

// Probe: which far-return mnemonics does LLVM's integrated assembler
// (Intel syntax mode, as used by rustc global_asm! for x86_64) accept?
// Each candidate isolated in its own global_asm block.

core::arch::global_asm!(r#"
    .section .probe_a, "ax"
    .code32
    .globl probe_a
probe_a:
    lretl
"#);

core::arch::global_asm!(r#"
    .section .probe_b, "ax"
    .code32
    .globl probe_b
probe_b:
    retf
"#);

core::arch::global_asm!(r#"
    .section .probe_c, "ax"
    .code32
    .globl probe_c
probe_c:
    lretw
"#);

core::arch::global_asm!(r#"
    .section .probe_d, "ax"
    .code32
    .globl probe_d
probe_d:
    lret 0x10
"#);

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }