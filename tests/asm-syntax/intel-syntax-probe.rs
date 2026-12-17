#![no_std]
#![no_main]
use core::arch::asm;

// T1: global_asm in INTEL syntax
core::arch::global_asm!(r#"
    .section .entry32, "ax"
    .code32
    .globl t1_entry
t1_entry:
    mov eax, 0x18
    mov ds, ax
    lgdt gdtr_t1
    cli
    hlt
    jmp .
gdtr_t1:
    .word 0
    .long 0
"#);

#[no_mangle]
pub extern "C" fn rust_test() -> u32 {
    // T2: asm! with :e formatting (32-bit reg name)
    let mut val: u32 = 0;
    unsafe {
        asm!(
            "mov dx, {port:x}",
            "in eax, dx",
            "movzx {val:e}, eax",
            port = in(reg) 0x3f8u16,
            val = inout(reg) val,
            options(nostack, preserves_flags),
        );
    }
    // T3: u64 val, mov from rax
    let mut val64: u64 = 0;
    unsafe {
        asm!(
            "mov dx, {port:x}",
            "in eax, dx",
            "mov {val}, rax",
            port = in(reg) 0x3f8u16,
            val = inout(reg) val64,
            options(nostack, preserves_flags),
        );
    }
    val + val64 as u32
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }
