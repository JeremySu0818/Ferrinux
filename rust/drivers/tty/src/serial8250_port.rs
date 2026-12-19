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

use base::model::NONE;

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

// ====================================================================
// F.11b — the set_termios register program + console setup
// (design docs/design/f11b-console-lifecycle.md §2.6).
// ====================================================================

// ---- LCR/LSR/IER/MCR bits (uapi/linux/serial_reg.h) ---------------
pub const UART_DLL: u8 = 0; // :33 (DLAB-aliased slot)
pub const UART_DLM: u8 = 1; // :34
pub const UART_LCR_WLEN5: u8 = 0x00; // :116
#[allow(dead_code)] // the CS6 leg of compute_lcr
pub const UART_LCR_WLEN6: u8 = 0x01; // :117
#[allow(dead_code)] // the CS7 leg of compute_lcr
pub const UART_LCR_WLEN7: u8 = 0x02; // :118
pub const UART_LCR_WLEN8: u8 = 0x03; // :119
pub const UART_LCR_STOP: u8 = 0x04; // :115
pub const UART_LCR_PARITY: u8 = 0x08; // :114
pub const UART_LCR_EPAR: u8 = 0x10; // :113
pub const UART_LCR_SPAR: u8 = 0x20; // :112
pub const UART_LCR_DLAB: u8 = 0x80; // :110
pub const UART_LSR_DR: u8 = 0x01; // :147
pub const UART_LSR_OE: u8 = 0x02; // :146
pub const UART_LSR_PE: u8 = 0x04; // :145
pub const UART_LSR_FE: u8 = 0x08; // :144
pub const UART_LSR_BI: u8 = 0x10; // :143
pub const UART_MCR_AFE: u8 = 0x20; // :132
pub const UART_IER_UUE: u8 = 0x40; // :242
pub const UART_IER_RTOIE: u8 = 0x10; // :244
pub const UART_EFR_CTS: u8 = 0x80; // :175

// ---- UPF_EXAR_EFR (include/linux/serial_core.h:543). --------------
pub const UPF_EXAR_EFR: u64 = 1 << 25;

/// `PORT_16750` (uapi/linux/serial.h:58) — NEVER detected on this
/// fixture (the 16750 probe legs never run, crate module note);
/// carried for the `set_fcr` type test only.
const PORT_16750: u32 = 8;

// ---- capabilities/bugs (drivers/tty/serial/8250/8250.h) -----------
pub const UART_CAP_AFE: u32 = 1 << 11; // :79
pub const UART_CAP_UUE: u32 = 1 << 12; // :80
pub const UART_CAP_RTOIE: u32 = 1 << 13; // :81
pub const UART_CAP_MINI: u32 = 1 << 17; // :85
pub const UART_BUG_QUOT: u32 = 1 << 0; // :90
pub const UART_BUG_NOMSR: u32 = 1 << 2; // :92
/// `UART_NATSEMI` (uapi/linux/serial.h:80 — a uart_config FLAG,
/// never a port capability on this family: caps 0 at console time).
pub const UART_NATSEMI: u32 = 0x08;
/// `UART_DIV_MAX` (uapi/linux/serial_reg.h:168).
pub const UART_DIV_MAX: u32 = 0xFFFF;
/// `UART_FCR_TRIGGER_MASK`/`UART_FCR_TRIGGER_1` (8250-regs.h — the
/// slow-speed trigger program; caps-gated, fixture-inactive).
const UART_FCR_TRIGGER_MASK: u8 = 0xC0;
const UART_FCR_TRIGGER_1: u8 = 0x00;

/// `serial8250_compute_lcr` (8250_port.c:2549-2563): WLEN from
/// `tty_get_char_size`, then CSTOPB/PARENB/**PARODD-absent ⇒
/// EPAR**/CMSPAR — the EPAR leg fires even WITHOUT PARENB (:2556-
/// 2557), which is why the console-era LCR is `0x13` (WLEN8|EPAR),
/// not `0x03` (design §2.6 correction of the §-draft `0x03`).
pub fn serial8250_compute_lcr(c_cflag: u32) -> u8 {
    let mut lcr = UART_LCR_WLEN5 + tty_get_char_size(c_cflag) - 5; // :2551
                                                                   // (UART_LCR_WLEN(csize) is arithmetic-contiguous 0..3,
                                                                   // serial_reg.h:116-119.)
    if c_cflag & CSTOPB != 0 {
        lcr |= UART_LCR_STOP; // :2553
    }
    if c_cflag & PARENB != 0 {
        lcr |= UART_LCR_PARITY; // :2554-2555
    }
    if c_cflag & PARODD == 0 {
        lcr |= UART_LCR_EPAR; // :2556-2557
    }
    if c_cflag & CMSPAR != 0 {
        lcr |= UART_LCR_SPAR; // :2558-2559
    }
    lcr
}

/// `serial8250_get_baud_rate` (8250_port.c:2601-2630): the magic-
/// multiplier vs plain min/max (`UART_DIV_MAX = 0xFFFF`,
/// serial_reg.h:168) over `uart_get_baud_rate`.
pub fn serial8250_get_baud_rate(port: &UartPort, ts: &mut Ktermios, old: Option<&Ktermios>) -> u32 {
    let tolerance = port.uartclk / 100; // :2606
    let (min, max) = if port.flags & UPF_MAGIC_MULTIPLIER != 0 {
        // :2614-2616.
        (
            port.uartclk / 16 / UART_DIV_MAX / 2,
            (port.uartclk + tolerance) / 4,
        )
    } else {
        // :2617-2619: 1843200/16/65535 = 1; (1843200+18432)/16 =
        // 116352.
        (
            port.uartclk / 16 / UART_DIV_MAX,
            (port.uartclk + tolerance) / 16,
        )
    };
    uart_get_baud_rate(port, ts, old, min, max) // :2627
}

/// `serial8250_get_divisor` → `serial8250_do_get_divisor`
/// (8250_port.c:2540-2547 → :2489-2538; `port->get_divisor` NULL —
/// the isa slots set no override, `frac` stays 0 for the default
/// path, :2544-2546).
pub fn serial8250_get_divisor(up: &Uart8250Port, baud: u32) -> (u32, u32) {
    // :2506-2514 the SMSC magic divisors — UPF_MAGIC_MULTIPLIER is
    // not in the fixture flags (0x100000C0/0x10000080).
    let mut quot = if up.port.flags & UPF_MAGIC_MULTIPLIER != 0 && baud >= up.port.uartclk / 6 {
        0x8001
    } else if up.port.flags & UPF_MAGIC_MULTIPLIER != 0 && baud >= up.port.uartclk / 12 {
        0x8002
    } else {
        uart_get_divisor(&up.port, baud) // :2515 → serial_core.c:569
    };
    if up.bugs & UART_BUG_QUOT != 0 && quot & 0xff == 0 {
        quot += 1; // :2531-2532 (Oxford 952 rev B)
    }
    (quot, 0)
}

/// `serial8250_set_mini` (8250_port.c:2666-2680): UART_CAP_MINI-
/// gated (BCM2835 mini-UART); the fixture caps are 0 at console
/// time ⇒ early return with NO termios mutation.
pub fn serial8250_set_mini(up: &Uart8250Port, ts: &mut Ktermios) {
    if up.capabilities & UART_CAP_MINI == 0 {
        return; // :2670-2671
    }
    ts.c_cflag &= !(CSTOPB | PARENB | PARODD | CMSPAR); // :2673
    let csize = ts.c_cflag & CSIZE; // :2675
    if csize == CS5 || csize == CS6 {
        ts.c_cflag &= !CSIZE; // :2676-2678
        ts.c_cflag |= CS7;
    }
}

/// `serial8250_set_trigger_for_slow_speed` (8250_port.c:2682-2701):
/// UART_CAP_FIFO-gated (:2686-2687) — the console-era isa caps are
/// 0 ⇒ return; below 2400 baud it would retarget `up->fcr` to
/// TRIGGER_1 (kept faithful for the armed-cap case).
pub fn serial8250_set_trigger_for_slow_speed(up: &mut Uart8250Port, ts: &Ktermios, baud: u32) {
    let _ = ts;
    if up.capabilities & UART_CAP_FIFO == 0 {
        return; // :2686-2687
    }
    if up.port.fifosize <= 1 {
        return; // :2688-2689
    }
    if baud >= 2400 {
        return; // :2690-2691
    }
    // :2692-2693 `if (up->dma) return;` — the DMA state is not in
    // the model (never armed on ANY fixture port, module note);
    // with UART_CAP_FIFO ports a dma arm would be the out-of-model
    // shape, never reached here (caps 0).
    up.fcr &= !UART_FCR_TRIGGER_MASK; // :2695-2696
    up.fcr |= UART_FCR_TRIGGER_1;
}

/// `serial8250_set_afe` (8250_port.c:2704-2714): UART_CAP_AFE-
/// gated (:2708-2709); CRTSCTS would set `up->mcr |= MCR_AFE`.
pub fn serial8250_set_afe(up: &mut Uart8250Port, ts: &Ktermios) {
    if up.capabilities & UART_CAP_AFE == 0 {
        return; // :2708-2709
    }
    up.mcr &= !UART_MCR_AFE; // :2711
    if ts.c_cflag & CRTSCTS != 0 {
        up.mcr |= UART_MCR_AFE; // :2712-2713
    }
}

/// `serial8250_set_errors_and_ignores` (8250_port.c:2716-2746):
/// the status-mask state transition (runtime LSR filtering —
/// recorded consumer; the CONSOLE-era observable is the VALUES:
/// c_iflag 0 ⇒ read 0x03 (OE|DR), ignore 0, CREAD set keeps DR).
pub fn serial8250_set_errors_and_ignores(port: &mut UartPort, ts: &Ktermios) {
    let mut read_mask = UART_LSR_OE | UART_LSR_DR; // :2723
    if ts.c_iflag & INPCK != 0 {
        read_mask |= UART_LSR_FE | UART_LSR_PE; // :2724-2725
    }
    if ts.c_iflag & (IGNBRK | BRKINT | PARMRK) != 0 {
        read_mask |= UART_LSR_BI; // :2726-2727
    }
    port.read_status_mask = read_mask;
    let mut ignore_mask = 0u8; // :2730
    if ts.c_iflag & IGNPAR != 0 {
        ignore_mask |= UART_LSR_PE | UART_LSR_FE; // :2731-2732
    }
    if ts.c_iflag & IGNBRK != 0 {
        ignore_mask |= UART_LSR_BI; // :2733-2734
        if ts.c_iflag & IGNPAR != 0 {
            ignore_mask |= UART_LSR_OE; // :2739-2740
        }
    }
    if ts.c_cflag & CREAD == 0 {
        ignore_mask |= UART_LSR_DR; // :2743-2744
    }
    port.ignore_status_mask = ignore_mask;
}

/// `serial8250_set_ier` (8250_port.c:2748-2762): the `up->ier`
/// shadow update + the LIVE `out(IER, up->ier)`.
/// `UART_ENABLE_MS` (serial_core.h:1338-1340) is FALSE here
/// (CLOCAL set, no CRTSCTS, no UPF_HARDPPS_CD) ⇒ the MSI leg stays
/// clear; CAP_UUE/CAP_RTOIE caps-gated (fixture 0).
pub fn serial8250_set_ier(up: &mut Uart8250Port, ts: &Ktermios, io: &mut dyn PortIo) {
    up.ier &= !UART_IER_MSI; // :2752
    if up.bugs & UART_BUG_NOMSR == 0 && (ts.c_cflag & CRTSCTS != 0 || ts.c_cflag & CLOCAL == 0) {
        // UART_BUG_NOMSR is BIT(2) (8250.h:92; fixture bugs 0); the
        // UART_ENABLE_MS disjunction (serial_core.h:1338-1340)
        // minus UPF_HARDPPS_CD (never set — the set_ldisc PPS leg).
        up.ier |= UART_IER_MSI; // :2753
    }
    if up.capabilities & UART_CAP_UUE != 0 {
        up.ier |= UART_IER_UUE; // :2754-2755
    }
    if up.capabilities & UART_CAP_RTOIE != 0 {
        up.ier |= UART_IER_RTOIE; // :2756-2757
    }
    serial_out(up, io, UART_IER, up.ier); // :2759
}

/// `serial8250_set_efr` (8250_port.c:2764-2786): UART_CAP_EFR-
/// gated (:2769-2770) — the fixture returns before ANY register
/// access (the LCR 0xBF/EFR pair stays fixture-untouched).
pub fn serial8250_set_efr(up: &mut Uart8250Port, ts: &Ktermios, io: &mut dyn PortIo) {
    if up.capabilities & UART_CAP_EFR == 0 {
        return; // :2769-2770
    }
    let mut efr_reg = UART_EFR; // :2772
    let mut efr = 0u8; // :2773
    if ts.c_cflag & CRTSCTS != 0 {
        efr |= UART_EFR_CTS; // :2776
    }
    if up.port.flags & UPF_EXAR_EFR != 0 {
        efr_reg = 7; // :2778-2779
    }
    serial_out(up, io, UART_LCR, UART_LCR_CONF_MODE_B); // :2781
    serial_out(up, io, efr_reg, efr); // :2782
}

/// `serial8250_set_divisor` → `serial8250_do_set_divisor`
/// (8250_port.c:2593-2599 → :2565-2591; `port->set_divisor` NULL):
/// NATSEMI (a uart_config flag; fixture caps 0) ⇒ the plain
/// `out(LCR, up->lcr | DLAB)` (:2586), then `serial_dl_write` ≙
/// `default_serial_dl_write` (:335-339, armed by
/// `set_io_from_upio` :434): DLL = lo, DLM = hi.
pub fn serial8250_set_divisor(up: &mut Uart8250Port, quot: u32, io: &mut dyn PortIo) {
    if up.capabilities & UART_NATSEMI != 0 {
        serial_out(up, io, UART_LCR, 0xe0); // :2583-2584
    } else {
        serial_out(up, io, UART_LCR, up.lcr | UART_LCR_DLAB); // :2586
    }
    serial_out(up, io, UART_DLL, (quot & 0xff) as u8); // :337
    serial_out(up, io, UART_DLM, ((quot >> 8) & 0xff) as u8); // :338
}

/// `serial8250_set_fcr` (8250_port.c:2788-2810): PORT_16750-gated
/// early FCR write (:2792-2794 — type UNKNOWN at console time);
/// `out(LCR, up->lcr)` clears DLAB (:2799); the Venus two-step is
/// FCR_ENABLE_FIFO-gated (:2803-2805, up->fcr 0 ⇒ skipped);
/// `out(FCR, up->fcr)` (:2807).
pub fn serial8250_set_fcr(up: &mut Uart8250Port, ts: &Ktermios, io: &mut dyn PortIo) {
    let _ = ts;
    let is_16750 = up.port.ty == PORT_16750; // :2790
    if is_16750 {
        serial_out(up, io, UART_FCR, up.fcr); // :2792-2794
    }
    serial_out(up, io, UART_LCR, up.lcr); // :2799
    if is_16750 {
        return; // :2801
    }
    if up.fcr & UART_FCR_ENABLE_FIFO != 0 {
        serial_out(up, io, UART_FCR, UART_FCR_ENABLE_FIFO); // :2804-2805
    }
    serial_out(up, io, UART_FCR, up.fcr); // :2807
}

/// `serial8250_set_termios` (8250_port.c:2857-2865):
/// `port->set_termios` is NULL for the isa/pnp family (only
/// platform drivers assign it) ⇒ `serial8250_do_set_termios`.
/// The `uart_console(port)` predicate (serial_core.c,
/// `port->cons && port->line == port->cons->index`) arrives as
/// `cons_index` (the bound console's index — the module-header
/// direct-call deviation).
#[allow(clippy::too_many_arguments)]
pub fn serial8250_set_termios(
    up: &mut Uart8250Port,
    ts: &Ktermios,
    old: Option<&Ktermios>,
    cons_index: i32,
    io: &mut dyn PortIo,
) -> Result<(), TtyErr> {
    serial8250_do_set_termios(up, ts, old, cons_index, io);
    Ok(())
}

/// `serial8250_do_set_termios` (8250_port.c:2812-2854) — the FULL
/// program runs on the UNKNOWN-type isa port (NO type guard in the
/// body; design §2.6): set_mini, compute_lcr, get_baud_rate,
/// get_divisor, then under the (modeled-silent, single-writer)
/// rpm+port locks: `up->lcr`, slow-speed trigger, AFE,
/// `uart_update_timeout`, errors/ignores, IER, EFR, divisor, FCR,
/// the console-CRTSCTS RTS leg (:2843-2847) and
/// `serial8250_set_mctrl(port, port->mctrl)` (:2848).
/// `port->set_termios`-override and the B0 rewrite (:2851-2852,
/// termios write-back — the caller owns the struct) are recorded.
pub fn serial8250_do_set_termios(
    up: &mut Uart8250Port,
    ts_in: &Ktermios,
    old: Option<&Ktermios>,
    cons_index: i32,
    io: &mut dyn PortIo,
) {
    let mut ts = *ts_in; // :2812 (C mutates the caller's termios)
    serial8250_set_mini(up, &mut ts); // :2819
    let lcr = serial8250_compute_lcr(ts.c_cflag); // :2820
    let baud = serial8250_get_baud_rate(&up.port, &mut ts, old); // :2821
    let (quot, _frac) = serial8250_get_divisor(up, baud); // :2822
                                                          // scoped_guard(serial8250_rpm) :2829 — port->dev NONE (isa),
                                                          // pm runtime recorded; guard(uart_port_lock_irqsave) :2830 —
                                                          // single writer (module note).
    up.lcr = lcr; // :2832
    serial8250_set_trigger_for_slow_speed(up, &ts, baud); // :2833
    serial8250_set_afe(up, &ts); // :2834
    uart_update_timeout(&mut up.port, ts.c_cflag, baud); // :2835
    serial8250_set_errors_and_ignores(&mut up.port, &ts); // :2836
    serial8250_set_ier(up, &ts, io); // :2837
    serial8250_set_efr(up, &ts, io); // :2838
    serial8250_set_divisor(up, quot, io); // :2839
    serial8250_set_fcr(up, &ts, io); // :2840
    if up.port.cons && up.port.line as i32 == cons_index && ts.c_cflag & CRTSCTS != 0 {
        // :2842-2847 (`rs485.flags & SER_RS485_ENABLED` — never).
        up.port.mctrl |= TIOCM_RTS;
    }
    serial8250_set_mctrl(up, up.port.mctrl, io).expect("set_mctrl is infallible for UPIO_PORT"); // :2848
                                                                                                 // :2851-2852 `tty_termios_baud_rate`/encode write-back onto the
                                                                                                 // CALLER's termios: the fixture caller (uart_set_options)
                                                                                                 // re-encodes the same 9600 it passed in — state identity,
                                                                                                 // recorded.
    let _ = baud;
}

/// `serial8250_console_setup` (8250_port.c:3590-3622) + the
/// `uart_set_options` (serial_core.c:2246-2318) body composed at
/// the 8250 call site (the `port->ops->set_termios` indirection
/// resolves statically to `serial8250_set_termios` — module-header
/// deviation; every leg, value and state transition per the pinned
/// line numbers, in order):
/// - `!iobase && !membase ⇒ -ENODEV` (:3599-3600);
/// - `console_line_ended`/`console_msr_work_allow` (:3602-3603;
///   the `console_msr_work` irq_work EXECUTION is runtime —
///   recorded);
/// - defaults 9600/'n'/8/'n' (:3593-3596) or
///   `uart_parse_options` (:3606-3607); the `probe` leg (:3608-
///   3609 `probe_baud`) belongs to the `uart8250=` earlycon-match
///   path — explicit error (fixture: probe=false, options from the
///   console= entry).
/// - uart_set_options legs: the spin-lock-init condition (:2268-
///   2269; `uart_console_registered_locked` = the pre-insertion
///   console_list membership, FALSE at first setup — the caller's
///   snapshot), termios build (:2261-2290), `mctrl |= TIOCM_DTR`
///   (:2294), set_termios (:2296), the UPSTAT_CTS leg (:2300-
///   2304), the `co->cflag/ispeed/ospeed` write-back (:2310-2314);
/// - `uart_set_cons_flow_enabled(port, flow == 'r')` (:3616);
/// - `port->dev` NONE ⇒ NO pm_runtime leg (:3618-3619).
pub fn serial8250_console_setup(
    up: &mut Uart8250Port,
    co: Option<&mut printk::console::Console>,
    options: Option<&[u8]>,
    probe: bool,
    console_registered_locked: bool,
    cons_index: i32,
    io: &mut dyn PortIo,
) -> i32 {
    if up.port.iobase == 0 && up.port.mapbase == 0 {
        return -ENODEV; // :3599-3600 (`port->membase` = mapbase)
    }
    up.console_line_ended = true; // :3602
    up.console_msr_work_allow = true; // :3603
    let mut baud: u32 = 9600; // :3593-3596
    let mut parity: u8 = b'n';
    let mut bits: u8 = 8;
    let mut flow: u8 = b'n';
    match options {
        Some(o) => uart_parse_options(o, &mut baud, &mut parity, &mut bits, &mut flow), // :3606-3607
        None if probe => {
            // :3608-3609 `probe_baud(port)` — the uart8250= earlycon
            // shape; the fixture's probe path can never reach here
            // (match leg fail-louds first). Out-of-model.
            return -ENODEV;
        }
        None => {}
    }
    // uart_set_options (serial_core.c:2246-2318) — leg by leg:
    if !console_registered_locked && !up.port.console_reinit {
        up.port.lock_inited = true; // :2268-2269 (POD)
    }
    let ts = uart_options_termios(baud, parity, bits, flow); // :2261-2290
    up.port.mctrl |= TIOCM_DTR; // :2294
    serial8250_set_termios(up, &ts, None, cons_index, io)
        .expect("set_termios failure is unexpressed"); // :2296
    if flow == b'r' && ts.c_cflag & CRTSCTS != 0 {
        up.port.status |= UPSTAT_CTS_ENABLE; // :2300-2304
    }
    if let Some(co) = co {
        co.cflag = ts.c_cflag; // :2309-2313
        co.ispeed = ts.c_ispeed;
        co.ospeed = ts.c_ospeed;
    }
    // :2316 `return 0` — and back in console_setup:
    if flow == b'r' && ts.c_cflag & CRTSCTS != 0 {
        uart_set_cons_flow_enabled(&mut up.port, true); // :3616
    } else {
        uart_set_cons_flow_enabled(&mut up.port, false);
    }
    if up.port.dev != NONE {
        // :3618-3619 `pm_runtime_get_sync(port->dev)` — the isa
        // slots carry dev NONE at console time (the pnp Did arrives
        // with the level-6 registration); reaching a bound dev
        // here is the out-of-model shape, silently faithful-skipped
        // is WRONG so it is asserted instead (design §6).
        panic!("B-F11B-PM: console setup on a port with a bound device");
    }
    0 // :3621
}
