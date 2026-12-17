#![no_std]
#![no_main]
use core::arch::asm;

// M1: .att_syntax directive + all payload 32-bit mnemonics
core::arch::global_asm!(r#"
    .att_syntax
    .section .probe_m1, "ax"
    .code32
    .globl probe_m1
probe_m1:
    lretl
    lret
    cpuid
    rep stosl
    btsl $8, %eax
    rdmsr
    wrmsr
    lldt %ax
    ltr %ax
    movl %cr4, %eax
    orl $0x20, %eax
    movl %eax, %cr4
    movl %eax, %cr0
    testl $0x20000000, %edx
    leal 0x1007(%edi), %eax
    movl %eax, 0(%edi)
    movl $0, 4(%edi)
    movl $probe_m1, %edi
    pushl $probe_m1
    hlt
    jmp probe_m1
"#);

// M2: .code64 AT&T
core::arch::global_asm!(r#"
    .att_syntax
    .section .probe_m2, "ax"
    .code64
    .globl probe_m2
probe_m2:
    xorl %eax, %eax
    movl %eax, %ds
    movl %eax, %ss
    movabsq $0, %rsp
    movq %rsi, %r15
    movq %r15, %rdi
    call probe_m2
    hlt
    jmp probe_m2
"#);

// Leakage check: Intel asm! AFTER AT&T global_asm blocks
#[no_mangle]
pub extern "C" fn probe_check() -> u32 {
    let mut v: u32 = 0;
    unsafe {
        asm!(
            "mov dx, 0x3f8",
            "in eax, dx",
            "mov {v:e}, eax",
            v = inout(reg) v,
            options(nostack, preserves_flags),
        );
    }
    v
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }
