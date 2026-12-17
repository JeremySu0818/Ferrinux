// Ferrinux differential-test initramfs init.
//
// This is USERSPACE TEST TOOLING (runs inside the guest under test), not
// kernel logic; it must behave identically when run by the reference C kernel
// and by the Rust replacement so outputs are comparable.
//
// Build: tools/tests/initramfs/build_initramfs.sh (static musl binary).
//
// Behavior:
//   - prints a fixed banner and `uname` release (syscall-level observation)
//   - orderly guest shutdown via QEMU isa-debug-exit (port 0x501, value 0x31
//     -> QEMU exit code 0x62 = 98). Fallback: poweroff syscall, then hlt loop.
//
// The runner (tools/qemu/run_kernel.sh) maps QEMU exit code 98 to
// "guest ran to completion"; anything else is a failure.

use std::ffi::CStr;
use std::os::raw::c_char;

const ISA_DEBUG_EXIT_PORT: u16 = 0x501;
const ISA_DEBUG_EXIT_VALUE: u8 = 0x31; // QEMU exits with (value << 1) = 98

fn write_stdout(s: &str) {
    // raw write(1, ...) via libc to avoid std buffering surprises on a
    // freshly mounted rootfs
    unsafe {
        libc::write(
            1,
            s.as_ptr() as *const c_char,
            s.len(),
        );
    }
}

fn qemu_orderly_shutdown() -> ! {
    unsafe {
        // ioperm is not needed for isa-debug-exit under QEMU's default
        // permission model only if we have IOPL; as PID 1 in the guest we
        // hold full privileges, but iopl/ioperm may still be required by
        // the kernel's port IO permission checks. Use iopl(3) first.
        libc::iopl(3);
        core::arch::asm!(
            "mov dx, {port}",
            "mov al, {val}",
            "out dx, al",
            port = in(reg) ISA_DEBUG_EXIT_PORT,
            val = in(reg) ISA_DEBUG_EXIT_VALUE,
            options(nostack, preserves_flags),
        );
    }
    // If the device is absent, fall through to poweroff.
    poweroff_fallback();
}

fn poweroff_fallback() -> ! {
    // LINUX_REBOOT_MAGIC1/MAGIC2 + LINUX_REBOOT_CMD_POWER_OFF via raw syscall
    unsafe {
        libc::syscall(
            libc::SYS_reboot,
            0xfee1dead_i64,
            0x28121969_i64,
            0x40000000_i64, // LINUX_REBOOT_CMD_POWER_OFF
            std::ptr::null::<libc::c_void>(),
        );
    }
    // Last resort: halt loop; harness timeout will flag it.
    loop {
        unsafe {
            core::arch::asm!("cli", "1: hlt", "jmp 1b", options(noreturn));
        }
    }
}

fn main() {
    write_stdout("FERRINUX-INIT: initramfs init started\n");

    // uname(2) — observation point that must match between reference and
    // replacement kernels (field-by-field comparison is done by the harness).
    let mut uts: libc::utsname = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::uname(&mut uts) };
    if rc == 0 {
        let release = unsafe { CStr::from_bytes_with_nul_unchecked(&uts.release) }
            .to_string_lossy();
        let sysname = unsafe { CStr::from_bytes_with_nul_unchecked(&uts.sysname) }
            .to_string_lossy();
        let machine =
            unsafe { CStr::from_bytes_with_nul_unchecked(&uts.machine) }
                .to_string_lossy();
        write_stdout(&format!(
            "FERRINUX-INIT: uname sysname={} release={} machine={}\n",
            sysname, release, machine
        ));
    } else {
        write_stdout("FERRINUX-INIT: uname FAILED\n");
    }

    write_stdout("FERRINUX-INIT: done, requesting orderly shutdown\n");
    qemu_orderly_shutdown()
}