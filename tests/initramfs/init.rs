// Ferrinux differential-test initramfs init.
//
// USERSPACE TEST TOOLING (runs inside the guest under test), not kernel
// logic. The SAME binary must run under the reference C kernel and under the
// Rust replacement so outputs are comparable.
//
// Build: tools/tests/initramfs/build_initramfs.sh
//   rustc --target x86_64-unknown-none -C panic=abort (static, no deps, no CRT)
//
// Behavior:
//   - prints a fixed banner and `uname` fields via raw syscalls
//   - orderly guest shutdown: iopl(3) + QEMU isa-debug-exit (port 0x501,
//     value 0x31 -> QEMU exit code (0x31<<1)|1 = 99, empirically verified
//     on qemu-system-x86_64 11.1.4); fallback: reboot(POWER_OFF)
//     (QEMU -no-reboot then exits); last resort: hlt loop (harness timeout)
//   - UART drain (LSR THRE|TEMT + bounded pause spin) before exiting so the
//     final console write is not truncated by the QEMU exit
//
// Syscall numbers verified 2026-12-17 against pinned baseline v7.3.9
// arch/x86/entry/syscalls/syscall_64.tbl: write=1, uname=63, reboot=169,
// iopl=172. Reboot constants verified against
// include/uapi/linux/reboot.h.

#![no_std]
#![no_main]

use core::arch::asm;

// ---------------------------------------------------------------------------
// raw syscall wrappers (x86_64 SysV ABI: rax=num, rdi/rsi/rdx args)
// ---------------------------------------------------------------------------

unsafe fn syscall1(num: u64, a1: u64) -> i64 {
    let ret: i64;
    asm!(
        "syscall",
        inlateout("rax") num as i64 => ret,
        in("rdi") a1,
        lateout("rcx") _, lateout("r11") _,
        options(nostack),
    );
    ret
}

unsafe fn syscall3(num: u64, a1: u64, a2: u64, a3: u64) -> i64 {
    let ret: i64;
    asm!(
        "syscall",
        inlateout("rax") num as i64 => ret,
        in("rdi") a1, in("rsi") a2, in("rdx") a3,
        lateout("rcx") _, lateout("r11") _,
        options(nostack),
    );
    ret
}

const SYS_WRITE: u64 = 1;
const SYS_UNAME: u64 = 63;
const SYS_REBOOT: u64 = 169;
const SYS_IOPL: u64 = 172;

// ---------------------------------------------------------------------------
// console output
// ---------------------------------------------------------------------------

fn write_stdout(s: &str) {
    let mut off = 0;
    while off < s.len() {
        let r = unsafe {
            syscall3(
                SYS_WRITE,
                1,
                s.as_ptr().add(off) as u64,
                (s.len() - off) as u64,
            )
        };
        if r <= 0 {
            break; // console gone; nothing sensible left to do
        }
        off += r as usize;
    }
}

// ---------------------------------------------------------------------------
// uname observation point
// ---------------------------------------------------------------------------

// struct utsname as defined by the kernel ABI (65-byte NUL-terminated fields).
#[repr(C)]
struct Utsname {
    sysname: [u8; 65],
    nodename: [u8; 65],
    release: [u8; 65],
    version: [u8; 65],
    machine: [u8; 65],
    domainname: [u8; 65],
}

fn cstr_field(f: &[u8; 65]) -> &str {
    let n = f.iter().position(|&b| b == 0).unwrap_or(f.len());
    // SAFETY: kernel guarantees NUL-terminated ASCII within 65 bytes
    core::str::from_utf8(&f[..n]).unwrap_or("<invalid-utf8>")
}

fn report_uname() {
    let mut uts = Utsname {
        sysname: [0; 65],
        nodename: [0; 65],
        release: [0; 65],
        version: [0; 65],
        machine: [0; 65],
        domainname: [0; 65],
    };
    let rc = unsafe { syscall1(SYS_UNAME, &mut uts as *mut Utsname as u64) };
    if rc == 0 {
        write_stdout("FERRINUX-INIT: uname sysname=");
        write_stdout(cstr_field(&uts.sysname));
        write_stdout(" release=");
        write_stdout(cstr_field(&uts.release));
        write_stdout(" machine=");
        write_stdout(cstr_field(&uts.machine));
        write_stdout("\n");
    } else {
        write_stdout("FERRINUX-INIT: uname FAILED\n");
    }
}

// ---------------------------------------------------------------------------
// orderly shutdown
// ---------------------------------------------------------------------------

const ISA_DEBUG_EXIT_PORT: u16 = 0x501;
// QEMU isa-debug-exit semantics (empirically verified 2026-12-17 on
// qemu-system-x86_64 11.1.4 with two probe values): guest exit code is
// (value << 1) | 1. 0x31 -> 99.
const ISA_DEBUG_EXIT_VALUE: u8 = 0x31;

// Verified 2026-12-17 against baseline include/uapi/linux/reboot.h (v7.3.9):
const LINUX_REBOOT_MAGIC1: u64 = 0xfee1_dead;
const LINUX_REBOOT_MAGIC2: u64 = 672_274_793; // 0x2812_1969
const LINUX_REBOOT_CMD_POWER_OFF: u64 = 0x4321_FEDC;

fn halt_forever() -> ! {
    loop {
        unsafe {
            // NOTE: numeric label starts at 2 (LLVM rejects 0/1-only labels
            // in inline asm — see rustc binary_asm_labels lint).
            asm!("cli", "2: hlt", "jmp 2b", options(noreturn));
        }
    }
}

// COM1 16550 registers (baseline: arch/x86/include/uapi/asm/io.h era constants;
// standard PC UART layout).
const COM1_LSR: u16 = 0x3fd;
const LSR_THRE: u8 = 0x20; // transmitter holding register empty
const LSR_TEMT: u8 = 0x40; // transmitter (shift register) empty

// Wait until the emulated UART has handed every byte to the chardev backend
// before requesting QEMU exit — otherwise the tail of the final console write
// can be truncated by the exit (observed 2026-12-17, golden capture).
// Bounded spin: never hang the guest even if no UART is present.
fn uart_drain() {
    unsafe {
        let mut spins: u64 = 0;
        loop {
            let lsr: u8;
            asm!("in al, dx", in("dx") COM1_LSR, out("al") lsr,
                 options(nostack, preserves_flags));
            if lsr & (LSR_THRE | LSR_TEMT) == (LSR_THRE | LSR_TEMT) {
                break;
            }
            spins += 1;
            if spins > 50_000_000 {
                break;
            }
        }
        // Small extra drain for chardev-level buffering.
        let mut i: u64 = 0;
        while i < 1_000_000 {
            asm!("pause", options(nostack, preserves_flags));
            i += 1;
        }
    }
}

fn shutdown() -> ! {
    // Grant raw port I/O privilege (we are PID 1, root).
    unsafe { syscall1(SYS_IOPL, 3) };
    uart_drain();
    unsafe {
        let port: u16 = ISA_DEBUG_EXIT_PORT;
        let val: u16 = ISA_DEBUG_EXIT_VALUE as u16;
        asm!(
            "mov dx, {port:x}",
            "mov ax, {val:x}",
            "out dx, al",
            port = in(reg) port,
            val = in(reg) val,
            options(nostack, preserves_flags),
        );
    }
    // Fallback 1: poweroff request (QEMU -no-reboot exits on reboot).
    unsafe {
        syscall3(
            SYS_REBOOT,
            LINUX_REBOOT_MAGIC1,
            LINUX_REBOOT_MAGIC2,
            LINUX_REBOOT_CMD_POWER_OFF,
        )
    };
    // Last resort: halt loop; harness timeout flags it.
    halt_forever()
}

// ---------------------------------------------------------------------------
// entry
// ---------------------------------------------------------------------------

// Bare-metal Linux process entry: the kernel's ELF loader jumps here with
// rsp pointing at the initial process stack. No CRT (x86_64-unknown-none).
#[no_mangle]
pub extern "C" fn _start() -> ! {
    write_stdout("FERRINUX-INIT: initramfs init started\n");
    report_uname();
    write_stdout("FERRINUX-INIT: done, requesting orderly shutdown\n");
    shutdown()
}

#[panic_handler]
fn panic(_info: &core::panic::PanicInfo) -> ! {
    write_stdout("FERRINUX-INIT: PANIC\n");
    shutdown()
}