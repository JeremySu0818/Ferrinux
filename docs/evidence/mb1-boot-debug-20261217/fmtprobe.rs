#![no_std]
#![no_main]
use core::arch::asm;

// P1: what does {port:x} generate? (u16 in(reg))
#[no_mangle]
pub extern "C" fn fmt_probe_dx(port: u16) {
    unsafe {
        asm!("mov dx, {port:x}", port = in(reg) port,
             options(nostack, preserves_flags));
    }
}

// P2: the exact inb_masked template
#[no_mangle]
pub extern "C" fn fmt_probe_inb(port: u16) -> u8 {
    let mut val: u32 = 0;
    unsafe {
        asm!(
            "mov dx, {port:x}",
            "in al, dx",
            "movzx {val:e}, al",
            port = in(reg) port,
            val = inout(reg) val,
            options(nostack, preserves_flags),
        );
    }
    val as u8
}

// P3: the exact outb template
#[no_mangle]
pub extern "C" fn fmt_probe_outb(port: u16, val: u8) {
    let v: u16 = val as u16;
    unsafe {
        asm!(
            "mov dx, {port:x}",
            "mov ax, {v:x}",
            "out dx, al",
            port = in(reg) port,
            v = in(reg) v,
            options(nostack, preserves_flags),
        );
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! { loop {} }
