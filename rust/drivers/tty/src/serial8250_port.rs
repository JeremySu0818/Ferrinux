//! drivers/tty/serial/8250/8250_port.c subset: `serial8250_config_port`
//! (8250_port.c:3130-3161), the std-resource claim/release
//! (:2951-2991 via :2911-2919), the LIVE-hardware `autoconfig`
//! (:1085-1228) with `autoconfig_16550a` (:925-938),
//! `autoconfig_8250` (the SCR 8250-vs-16450 test), the RSA chain
//! (8250_rsa.c:51-73/:191-201, the fixture never arms `probe_rsa`),
//! the MCR helpers (8250.h:288-308, `gpios = NULL` — GPIOLIB=n) and
//! the `set_mctrl`/`pm` configure legs (:1951-1973/:2899-2913).
//!
//! ALL register access goes through the injected `PortIo` — the
//! payload implements it with the real `inb`/`outb` (the crate's
//! only unsafe is THERE), host cells drive an emulated 16550A
//! register file. The `serial_in/serial_out` address model is
//! `iobase + (offset << regshift)` with regshift 0 throughout the
//! fixture (UPIO_PORT).
//!
//! Recorded-absent legs (design docs/design/f11-serial-8250.md
//! §5-§6): the `#if defined(__i386__)` `outb(0xff,0x80)` ISA-float
//! guards (x86-64 — NOT compiled upstream either), the MMIO
//! request/ioremap legs, `autoconfig_irq` (provably never reached
//! on this family — explicit `TtyErr::AutoIrqLeg` if it ever is),
//! the RSA register-access legs (`uart8250=` cmdline sentinel in
//! the payload; `probe_rsa` empty here ⇒ `rsa_autoconfig` returns
//! after the type check — the golden boots identically), the
//! fintek probe (CONFIG_SERIAL_8250_FINTEK not set — the inline
//! `return 0` upstream), the `UPF_MAGIC_MULTIPLIER` extra print,
//! the "detected caps" `dev_warn` (a caps mismatch is a
//! fixture-out-of-model condition: explicit error).

use crate::serial8250_core::{uart_config, Uart8250Port};
use crate::serial_core::*;
use crate::TtyErr;

/// Register offsets (include/uapi/linux/serial_reg.h).
pub const UART_RX: u8 = 0; // :33 (RBR/THR/DLL at DLAB)
pub const UART_IER: u8 = 1; // :34
pub const UART_FCR: u8 = 2; // :37 (FCR write / IIR read)
pub const UART_IIR: u8 = 2; // :36
pub const UART_LCR: u8 = 3; // :38
pub const UART_MCR: u8 = 4; // :39
pub const UART_LSR: u8 = 5; // :40
pub const UART_MSR: u8 = 6; // :41
pub const UART_SCR: u8 = 7; // :161
pub const UART_EFR: u8 = 4; // DLAB-aliased (LCR 0xBF), :39 same slot

// UART_IER bits (:25-28) + UART_IER_ALL_INTR (include/linux/serial.h:15-18).
pub const UART_IER_MSI: u8 = 0x08;
pub const UART_IER_RLSI: u8 = 0x04;
pub const UART_IER_THRI: u8 = 0x02;
pub const UART_IER_RDI: u8 = 0x01;
pub const UART_IER_ALL_INTR: u8 = UART_IER_MSI | UART_IER_RLSI | UART_IER_THRI | UART_IER_RDI; // 0x0F

// UART_FCR (:55-58).
pub const UART_FCR_ENABLE_FIFO: u8 = 0x01;
pub const UART_FCR_RCVR_RESET: u8 = 0x02;
pub const UART_FCR_XMIT_RESET: u8 = 0x04;
/// `uart_config[PORT_16550A].fcr` (8250_port.c:70):
/// `UART_FCR_ENABLE_FIFO | UART_FCR_R_TRIG_10`.
pub const UART_FCR_R_TRIG_10: u8 = 0x80; // :76

// UART_MCR (:133-137).
pub const UART_MCR_DTR: u8 = 0x01;
pub const UART_MCR_RTS: u8 = 0x02;
pub const UART_MCR_OUT1: u8 = 0x04;
pub const UART_MCR_OUT2: u8 = 0x08;
pub const UART_MCR_LOOP: u8 = 0x10;

// UART_MSR (:151-154) + UART_MSR_STATUS_BITS (include/linux/serial.h:31-34).
pub const UART_MSR_DCD: u8 = 0x80;
pub const UART_MSR_RI: u8 = 0x40;
pub const UART_MSR_DSR: u8 = 0x20;
pub const UART_MSR_CTS: u8 = 0x10;
pub const UART_MSR_STATUS_BITS: u8 = UART_MSR_DCD | UART_MSR_RI | UART_MSR_DSR | UART_MSR_CTS; // 0xF0

pub const UART_LCR_CONF_MODE_B: u8 = 0xBF; // :126

/// `UART_IIR_FIFO_ENABLED` and its interpretations
/// (serial_reg.h:48-51).
pub const UART_IIR_FIFO_ENABLED: u8 = 0xC0;
pub const UART_IIR_FIFO_ENABLED_8250: u8 = 0x00;
pub const UART_IIR_FIFO_ENABLED_16550: u8 = 0x80;
pub const UART_IIR_FIFO_ENABLED_16550A: u8 = 0xC0;

/// `UART_CAP_FIFO` (8250.h:76) — the only capability the fixture's
/// 16550A `uart_config` carries (:72).
pub const UART_CAP_FIFO: u32 = 1 << 8;
#[allow(dead_code)] // the uart_config[16650] entry legs
pub const UART_CAP_EFR: u32 = 1 << 9; // 8250.h:77
#[allow(dead_code)] // the serial8250_set_sleep guard (:1998)
pub const UART_CAP_SLEEP: u32 = 1 << 10; // :78

/// `UART_PROBE_RSA` (include/linux/serial_8250.h:143).
pub const UART_PROBE_RSA: u32 = 1 << 0;

/// The hardware access seam: the payload implements these with the
/// real `inb`/`outb`; host cells drive an emulated register file.
pub trait PortIo {
    fn in8(&mut self, addr: u16) -> u8;
    fn out8(&mut self, addr: u16, val: u8);
}

/// ≙ `serial_in(up, reg)` / `serial_out(up, reg, v)` for the
/// UPIO_PORT era: `iobase + (reg << regshift)`.
fn reg_addr(up: &Uart8250Port, reg: u8) -> u16 {
    (up.port.iobase + ((reg as u64) << up.port.regshift)) as u16
}
fn serial_in(up: &Uart8250Port, io: &mut dyn PortIo, reg: u8) -> u8 {
    io.in8(reg_addr(up, reg))
}
fn serial_out(up: &mut Uart8250Port, io: &mut dyn PortIo, reg: u8, v: u8) {
    io.out8(reg_addr(up, reg), v);
    let _ = &up.port; // (address computation already read the port)
}

/// `serial8250_in_MCR` (8250.h:296-308): the plain register read
/// (`up->gpios` is NULL — GPIOLIB=n, serial_mctrl_gpio.h:130-135
/// inline NULL, NOT an error; `hub6 = 0`).
fn in_mcr(up: &Uart8250Port, io: &mut dyn PortIo) -> u8 {
    serial_in(up, io, UART_MCR)
}
/// `serial8250_out_MCR` (8250.h:288-294): the plain write
/// (`gpios = NULL`).
fn out_mcr(up: &mut Uart8250Port, io: &mut dyn PortIo, v: u8) {
    serial_out(up, io, UART_MCR, v);
}

/// `serial8250_port_size` (8250_port.c:2911-2919): `mapsize` (0 for
/// the io legs), omap1 (ARCH_OMAP1=n) ⇒ `8 << regshift`.
pub fn serial8250_port_size(up: &Uart8250Port) -> u64 {
    if up.port.mapsize != 0 {
        return up.port.mapsize;
    }
    8u64 << up.port.regshift
}

/// errno magnitudes (asm-generic/errno.h), negated as upstream
/// returns -EBUSY / -EINVAL from the request legs.
const EBUSY: i32 = 16;
const EINVAL: i32 = 22;

/// `serial8250_request_std_resource` (:2951-2975) — the LIVE
/// `request_region(iobase, size, "serial")` against the ioport tree
/// (the F.9a `__request_region` descent nests it under the PCI0
/// [0x0000-0x0CF7] window; parent-type flags IO|BUSY, no IO_16BIT
/// inheritance). The MMIO legs are fixture-absent (explicit error);
/// an EBUSY overlap leaves NOTHING claimed (`__request_region`'s
/// free-on-failure, resource.c:1389-1391).
pub fn request_std_resource(
    up: &mut Uart8250Port,
    tree: &mut resource::ResourceTree,
    ioport_root: resource::Rid,
) -> Result<(), i32> {
    if uart_iotype_mmio(up.port.iotype) || !uart_iotype_io(up.port.iotype) {
        // The request_mem_region/ioremap legs (UPF_IOREMAP) are the
        // fixture-absent MMIO shape.
        return Err(-EINVAL);
    }
    let size = serial8250_port_size(up);
    let rid = tree.__request_region(ioport_root, up.port.iobase, size, b"serial", 0);
    if rid == resource::NIL {
        return Err(-EBUSY);
    }
    up.port.region = rid;
    up.port.region_start = up.port.iobase;
    up.port.region_size = size;
    Ok(())
}

/// `serial8250_release_std_resource` (:2977-2991): the LIVE
/// `release_region(iobase, size)` (≙ `__release_region` unlink +
/// free); the slot record resets.
pub fn release_std_resource(
    up: &mut Uart8250Port,
    tree: &mut resource::ResourceTree,
    ioport_root: resource::Rid,
) {
    if uart_iotype_io(up.port.iotype) && up.port.region != resource::NIL {
        tree.__release_region(ioport_root, up.port.region_start, up.port.region_size);
        up.port.region = resource::NIL;
        up.port.region_start = 0;
        up.port.region_size = 0;
    }
}

/// `serial8250_config_port` (8250_port.c:3130-3161): the LIVE
/// std-resource claim (:3137-3141, the upstream silent `ret < 0 ⇒
/// return` leg when the region overlaps — the claim already left
/// nothing behind), the `UART_CONFIG_TYPE` hardware probe, the
/// `autoconfig_irq` leg (:3153, provably never reached here —
/// explicit `TtyErr::AutoIrqLeg`), the type-UNKNOWN RELEASE
/// (:3157-3158) and `up->fcr = uart_config[type].fcr` (:3160).
/// `port->iotype != up->cur_iotype ⇒ set_io_from_upio`
/// (:3143-3144): `cur_iotype` mirrors `iotype` in the model (the io
/// ops are direct), so this is state identity. PORT_TEGRA
/// (:3149-3151) and `register_dev_spec_attr_grp` (:3159, sysfs) are
/// absent legs.
pub fn serial8250_config_port(
    up: &mut Uart8250Port,
    flags: u32,
    io: &mut dyn PortIo,
    tree: &mut resource::ResourceTree,
    ioport_root: resource::Rid,
) -> Result<(), TtyErr> {
    if request_std_resource(up, tree, ioport_root).is_err() {
        // :3139-3141 — claim failed: return (no probe, no release:
        // nothing was claimed). The caller's `type != PORT_UNKNOWN`
        // gate then keeps the port silent, exactly upstream.
        return Ok(());
    }
    if flags & UART_CONFIG_TYPE != 0 {
        autoconfig(up, io)?;
    }
    if up.port.ty != PORT_UNKNOWN && flags & UART_CONFIG_IRQ != 0 {
        // :3153 `autoconfig_irq(up)` — provably unreachable on this
        // family (design §2 step 7): the pnp-copied slot-0 flags
        // carry NO UPF_AUTO_IRQ, and the isa slots that DO carry it
        // never get a LIVE type. Explicit out-of-model.
        return Err(TtyErr::AutoIrqLeg);
    }
    if up.port.ty == PORT_UNKNOWN {
        // :3157-3158 — nothing there: release the claimed region
        // (the ISA slots' [0x2f8-7]/[0x3e8-ef]/[0x2e8-f] claims are
        // claimed-then-released here; only the LIVE 0x3f8 claim
        // survives the family).
        release_std_resource(up, tree, ioport_root);
    }
    up.fcr = uart_config(up.port.ty).fcr; // :3160
    Ok(())
}

/// `autoconfig_8250` (8250_port.c:~1000-1030 — the SCR test
/// distinguishing 8250 from 16450; the design §6 "deep legs" note
/// is corrected: this body is COMPLETE here).
fn autoconfig_8250(up: &mut Uart8250Port, io: &mut dyn PortIo) {
    up.port.ty = PORT_8250;
    let scratch = serial_in(up, io, UART_SCR);
    serial_out(up, io, UART_SCR, 0xa5);
    let status1 = serial_in(up, io, UART_SCR);
    serial_out(up, io, UART_SCR, 0x5a);
    let status2 = serial_in(up, io, UART_SCR);
    serial_out(up, io, UART_SCR, scratch);
    if status1 == 0xa5 && status2 == 0x5a {
        up.port.ty = PORT_16450;
    }
}

/// `autoconfig_16550a` (8250_port.c:925-938): type + CAP_FIFO, then
/// the `!16550A_VARIANTS && !UPF_FULL_PROBE` EARLY RETURN (:936-938
/// — none of the EFR/16650/16750/SuperIO probes run; the LCR 0xE0 /
/// EXCR accesses NEVER touch the fixture hardware).
fn autoconfig_16550a(up: &mut Uart8250Port) {
    up.port.ty = PORT_16550A;
    up.capabilities |= UART_CAP_FIFO;
}

/// `rsa_autoconfig` (8250_rsa.c:191-201): returns after the type
/// check unless `probe & UART_PROBE_RSA` — the chained
/// `univ8250_config_port` (:51-73) only arms the probe when
/// `iobase` is in the `probe_rsa[]` module-param table, EMPTY
/// without `uart8250=` (the token is fail-loud-gated by the payload
/// B-46-1 sentinel) ⇒ the fixture NEVER runs the `__rsa_enable`
/// register leg (the port-8 = 0x3f0 access). An ARMED probe is the
/// explicit out-of-model condition.
fn rsa_autoconfig(up: &mut Uart8250Port) -> Result<(), TtyErr> {
    if up.port.ty != PORT_16550A {
        return Ok(());
    }
    if up.probe & UART_PROBE_RSA == 0 {
        return Ok(());
    }
    Err(TtyErr::RsaProbeLeg)
}

/// `rsa_reset` (8250_rsa.c:203-208): only PORT_RSA touches
/// UART_RSA_FRR — the fixture never has it.
fn rsa_reset(up: &Uart8250Port) -> Result<(), TtyErr> {
    if up.port.ty != PORT_RSA {
        return Ok(());
    }
    // PORT_RSA is unreachable (rsa_autoconfig above); reaching the
    // FRR write would be the same out-of-model leg.
    Err(TtyErr::RsaProbeLeg)
}

/// `__serial8250_clear_IER` (8250_port.c:720-726): no CAP_UUE ⇒
/// `out(IER, 0)`.
fn clear_ier(up: &mut Uart8250Port, io: &mut dyn PortIo) {
    if up.capabilities & (1 << 12) != 0 {
        // UART_CAP_UUE — Xscale only; fixture-absent.
        return;
    }
    serial_out(up, io, UART_IER, 0);
}

/// `serial8250_clear_fifos` (8250_port.c:496-505): with CAP_FIFO,
/// `out(FCR, ENABLE_FIFO | RCVR_RESET | XMIT_RESET)`.
fn clear_fifos(up: &mut Uart8250Port, io: &mut dyn PortIo) {
    if up.capabilities & UART_CAP_FIFO != 0 {
        serial_out(
            up,
            io,
            UART_FCR,
            UART_FCR_ENABLE_FIFO | UART_FCR_RCVR_RESET | UART_FCR_XMIT_RESET,
        );
    }
}

/// `serial8250_TIOCM_to_MCR` (8250_port.c:~1920-1935).
fn tiocm_to_mcr(tiocm: u32) -> u8 {
    let mut mcr = 0u8;
    if tiocm & TIOCM_DTR != 0 {
        mcr |= UART_MCR_DTR;
    }
    if tiocm & TIOCM_RTS != 0 {
        mcr |= UART_MCR_RTS;
    }
    if tiocm & TIOCM_OUT1 != 0 {
        mcr |= UART_MCR_OUT1;
    }
    if tiocm & TIOCM_OUT2 != 0 {
        mcr |= UART_MCR_OUT2;
    }
    if tiocm & TIOCM_LOOP != 0 {
        mcr |= UART_MCR_LOOP;
    }
    mcr
}

/// `autoconfig` (8250_port.c:1085-1228) — the LIVE hardware probe,
/// line-faithful (design §3):
/// 1. IER-existence test (:1121-1143): read; `out 0`; read &
///    UART_IER_ALL_INTR must be 0; `out ALL`; read must be ALL;
///    RESTORE (:1136). Any deviation ⇒ return with the UNKNOWN
///    that `serial8250_config_port`'s caller already set (this is
///    what kills the empty 0x2f8/0x3e8/0x2e8 QEMU probes — QEMU
///    unassigned IO reads 0, so `scratch3 != ALL`).
///    (`up->bugs = 0` :1100; the `#if defined(__i386__)` 0x80
///    strobes are NOT compiled on x86-64.)
/// 2. `save_mcr = serial8250_in_MCR` (:1146) + `save_lcr` (:1147).
/// 3. MSR loopback (:1158-1166, SKIPPED under UPF_SKIP_TEST — slots
///    0-2 via STD_COMX_FLAGS; the 0x2E8 slot 3 runs it): `out
///    MCR(LOOP|OUT2|RTS)`; `in MSR & 0xF0` must be DCD|CTS (QEMU's
///    empty port reads 0 ⇒ FAIL); MCR RESTORED (:1161).
/// 4. `LCR = 0xBF`; `EFR = 0`; `LCR = 0` (:1177-1179 — QEMU ignores
///    the EFR write); `FCR = ENABLE_FIFO` (:1181).
/// 5. `IIR & 0xC0` dispatch (:1183-1197).
/// 6. `rsa_autoconfig` (:1199, the no-op chain case above).
/// 7. `LCR = save_lcr` (:1200); `fifosize`/`capabilities`/
///    `tx_loadsz` from `uart_config[type]` (:1201-1204) — caps are
///    ASSIGNED (`old_capabilities` compare :1226-1229: a mismatch
///    is the `dev_warn "detected caps"` leg, a fixture-out-of-model
///    condition here).
/// 8. post-detect reset (:1206-1216, type != UNKNOWN): `rsa_reset`
///    (no-op), `out MCR(save_mcr)` — the MCR RESTORE is on the
///    SUCCESS path (design §3 step 8 correction), `clear_fifos`,
///    `in RX`, `clear_IER`.
/// 9. the fintek probe (:1222-1224): CONFIG_SERIAL_8250_FINTEK is
///    NOT set — the inline `return 0` (8250.h:345), no 0x2e/0x2f
///    access on the golden family either.
fn autoconfig(up: &mut Uart8250Port, io: &mut dyn PortIo) -> Result<(), TtyErr> {
    // :1091-1093 — no address at all: return untouched.
    if up.port.iobase == 0 && up.port.mapbase == 0 {
        return Ok(());
    }
    up.capabilities = 0; // :1098
    up.bugs = 0; // :1099

    // 1. IER existence (:1121-1143) unless UPF_BUGGY_UART.
    if up.port.flags & UPF_BUGGY_UART == 0 {
        let scratch = serial_in(up, io, UART_IER);
        serial_out(up, io, UART_IER, 0);
        let scratch2 = serial_in(up, io, UART_IER) & UART_IER_ALL_INTR;
        serial_out(up, io, UART_IER, UART_IER_ALL_INTR);
        let scratch3 = serial_in(up, io, UART_IER) & UART_IER_ALL_INTR;
        serial_out(up, io, UART_IER, scratch); // restore :1136
        if scratch2 != 0 || scratch3 != UART_IER_ALL_INTR {
            return Ok(()); // :1137-1142 — "nothing here"
        }
    }

    // 2. save_mcr/save_lcr (:1146-1147).
    let save_mcr = in_mcr(up, io);
    let save_lcr = serial_in(up, io, UART_LCR);

    // 3. the MSR loopback test (:1158-1166).
    if up.port.flags & UPF_SKIP_TEST == 0 {
        out_mcr(up, io, UART_MCR_LOOP | UART_MCR_OUT2 | UART_MCR_RTS);
        let status1 = serial_in(up, io, UART_MSR) & UART_MSR_STATUS_BITS;
        out_mcr(up, io, save_mcr);
        if status1 != (UART_MSR_DCD | UART_MSR_CTS) {
            return Ok(());
        }
    }

    // 4. configuration mode B + EFR=0 + FCR FIFO-enable
    //    (:1177-1181).
    serial_out(up, io, UART_LCR, UART_LCR_CONF_MODE_B);
    serial_out(up, io, UART_EFR, 0);
    serial_out(up, io, UART_LCR, 0);
    serial_out(up, io, UART_FCR, UART_FCR_ENABLE_FIFO);

    // 5. the IIR top-two-bits dispatch (:1183-1197).
    match serial_in(up, io, UART_IIR) & UART_IIR_FIFO_ENABLED {
        UART_IIR_FIFO_ENABLED_8250 => autoconfig_8250(up, io),
        UART_IIR_FIFO_ENABLED_16550 => up.port.ty = PORT_16550,
        UART_IIR_FIFO_ENABLED_16550A => autoconfig_16550a(up),
        // (IIR & 0xC0 == 0x40 — QEMU's 16550A never returns it, and
        // upstream's default lands on PORT_UNKNOWN.)
        _ => up.port.ty = PORT_UNKNOWN,
    }

    // 6. rsa_autoconfig (:1199).
    rsa_autoconfig(up)?;

    // 7. LCR restore + the uart_config merge (:1200-1204).
    serial_out(up, io, UART_LCR, save_lcr);
    up.port.fifosize = uart_config(up.port.ty).fifo_size;
    let old_capabilities = up.capabilities;
    up.capabilities = uart_config(up.port.ty).flags;
    up.tx_loadsz = uart_config(up.port.ty).tx_loadsz;

    // 8. the post-detect reset (:1206-1216).
    if up.port.ty != PORT_UNKNOWN {
        rsa_reset(up)?;
        out_mcr(up, io, save_mcr);
        clear_fifos(up, io);
        let _rx = serial_in(up, io, UART_RX);
        clear_ier(up, io);
    }

    // 9. fintek (:1222-1224 — FINTEK=n ⇒ inline no-op upstream).
    // caps-compare (:1226-1229): the `dev_warn "detected caps
    // %08x should be %08x"` leg is a fixture-out-of-model print.
    if up.capabilities != old_capabilities {
        return Err(TtyErr::DetectedCapsMismatch);
    }
    Ok(())
}

/// `serial8250_set_mctrl` (:1964-1973; rs485 not enabled, no
/// `port->set_mctrl` override) → `serial8250_do_set_mctrl`
/// (:1951-1962): `mcr = serial8250_TIOCM_to_MCR(mctrl) | up->mcr;
/// serial8250_out_MCR(up, mcr)`. The configure-time value is
/// `up->mcr = 0` — `serial8250_do_startup` (:2317 `up->mcr = 0`)
/// has NOT run and `init_mctrl`'s `mctrl |= TIOCM_OUT2`
/// (:2248-2259) is a STARTUP-era transition (design §2 step 7
/// correction): the LIVE byte on 0x3f8 at this point is `0`, and
/// `mctrl` state stays 0.
pub fn serial8250_set_mctrl(
    up: &mut Uart8250Port,
    mctrl: u32,
    io: &mut dyn PortIo,
) -> Result<(), TtyErr> {
    let mcr = tiocm_to_mcr(mctrl) | up.mcr;
    out_mcr(up, io, mcr);
    Ok(())
}

/// `serial8250_pm` (8250_port.c:2899-2908) → `serial8250_do_pm`
/// (:2893-2897) → `serial8250_set_sleep` (:1993-2016): the fixture
/// 16550A caps carry NO `UART_CAP_SLEEP` ⇒ the guard returns before
/// ANY register access (`uart_change_pm`'s state transition is the
/// only observable, owned by the caller).
pub fn serial8250_pm(up: &Uart8250Port, _state: u32) -> Result<(), TtyErr> {
    if up.capabilities & UART_CAP_SLEEP == 0 {
        return Ok(());
    }
    // CAP_SLEEP hardware (IERX_SLEEP) is a fixture-absent shape.
    Err(TtyErr::IoTypeNotModeled)
}
