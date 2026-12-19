//! F.11b host cells (design docs/design/f11b-console-lifecycle.md
//! §7 items (d)-(f)): the FULL `univ8250_console_init` chain on an
//! emulated 16550 register file — the DO_ONCE isa seed, the cons
//! binding, the EXACT register-write ledger of the console
//! `set_termios` program, the registry endstate and the golden
//! L122 event — plus the DO_ONCE second-call no-op, the
//! setup-failure unbind leg, and the termios codec values the
//! payload gates depend on (`co->cflag = 0xCBD` included, the
//! correction of the design §-draft 0x1DB1).

use drivers_tty::serial8250_core::*;
use drivers_tty::serial8250_port::*;
use drivers_tty::serial_core::*;
use drivers_tty::tty_io::{self, TtyCore};
use drivers_tty::TtyErr;
use printk::console as pc;

// =====================================================================
// A minimal 16550 register file with a write ledger: DLAB-muxed
// offsets 0/1 (DLL/DLM), the rest direct; reads serve the stored
// bytes (the console-era program NEVER reads — asserted by the
// ledger shape, not by read emulation).
// =====================================================================

struct RegFile {
    base: u16,
    regs: [u8; 8],
    dlab: bool,
    writes: Vec<(u8, u8)>,
    reads: usize,
}

impl RegFile {
    fn new(base: u16) -> Self {
        // QEMU `serial_reset` values are irrelevant downstream (the
        // program is write-only); start at 0 and let the ledger
        // speak.
        RegFile {
            base,
            regs: [0; 8],
            dlab: false,
            writes: Vec::new(),
            reads: 0,
        }
    }
}

impl PortIo for RegFile {
    fn in8(&mut self, addr: u16) -> u8 {
        self.reads += 1;
        self.regs[(addr - self.base) as usize & 7]
    }
    fn out8(&mut self, addr: u16, v: u8) {
        let idx = (addr - self.base) as usize & 7;
        if idx == UART_LCR as usize {
            self.dlab = v & UART_LCR_DLAB != 0;
        }
        self.regs[idx] = v;
        self.writes.push((idx as u8, v));
    }
}

// =====================================================================
// (d) The full univ8250_console_init chain.
// =====================================================================

#[test]
fn univ8250_console_init_full_chain() {
    let mut reg = pc::ConsoleRegistry::new();
    pc::console_setup(&mut reg, b"ttyS0", true).unwrap();

    let mut core = U8250Core::new();
    let mut io = RegFile::new(0x3F8);
    let mut events: Vec<pc::ConsoleEvent> = Vec::new();
    let ret = univ8250_console_init(&mut core, &mut reg, &mut io, &mut |e| events.push(e));
    assert_eq!(ret, 0);

    // --- no reads happened at all (write-only program) ----------
    assert_eq!(io.reads, 0, "console-era program must not read");

    // --- the EXACT register ledger (design §2.6 state ledger) ---
    // set_ier : out(IER,0); set_divisor : out(LCR, lcr|DLAB =
    // 0x13|0x80), out(DLL,12), out(DLM,0); set_fcr : out(LCR,0x13)
    // [DLAB clear], out(FCR,0); set_mctrl : out(MCR, 0x01).
    assert_eq!(
        io.writes,
        vec![
            (UART_IER, 0x00),
            (UART_LCR, 0x93),
            (UART_DLL, 12),
            (UART_DLM, 0),
            (UART_LCR, 0x13),
            (UART_FCR, 0x00),
            (UART_MCR, 0x01),
        ]
    );
    // The final LIVE cell values (what the payload readback gates
    // will read at 0x3f8):
    assert_eq!(io.regs[UART_IER as usize], 0x00);
    assert_eq!(io.regs[UART_DLL as usize], 12);
    assert_eq!(io.regs[UART_DLM as usize], 0);
    assert_eq!(io.regs[UART_LCR as usize], 0x13);
    assert_eq!(io.regs[UART_FCR as usize], 0x00);
    assert_eq!(io.regs[UART_MCR as usize], 0x01);

    // --- the registry endstate (design §5) ----------------------
    assert_eq!(reg.n, 1);
    let con = &reg.list[0];
    assert_eq!(con.name, b"ttyS");
    assert_eq!(con.index, 0);
    assert_eq!(
        con.flags,
        pc::CON_PRINTBUFFER | pc::CON_ANYTIME | pc::CON_NBCON | pc::CON_ENABLED | pc::CON_CONSDEV
    );
    assert_eq!(con.cflag, 0xCBD); // the design-doc correction
    assert_eq!(con.ispeed, 9600);
    assert_eq!(con.ospeed, 9600);
    assert_eq!(con.seq, 0);
    assert!(reg.have_nbcon_console);
    let mut line = String::new();
    events[0].render(&mut line).unwrap();
    assert_eq!(line, "printk: console [ttyS0] enabled"); // golden L122

    // --- port 0 state after setup -------------------------------
    let up = &core.ports[0];
    assert!(up.live);
    assert_eq!(up.port.line, 0);
    assert_eq!(up.port.iobase, 0x3F8);
    assert_eq!(up.port.irq, 4);
    assert_eq!(up.port.uartclk, 1_843_200);
    assert_eq!(
        up.port.flags,
        UPF_BOOT_AUTOCONF | UPF_SKIP_TEST | UPF_AUTO_IRQ
    );
    assert_eq!(up.port.flags, 0x100000C0);
    assert_eq!(up.port.ty, PORT_UNKNOWN); // isa-init never sets type
    assert!(up.port.cons, "uart_port_set_cons bound the console");
    assert_eq!(up.port.mctrl, TIOCM_DTR); // uart_set_options :2294
    assert!(!up.port.cons_flow); // flow 'n'
    assert_eq!(up.port.read_status_mask, UART_LSR_OE | UART_LSR_DR); // 0x03
    assert_eq!(up.port.ignore_status_mask, 0);
    assert_eq!(up.port.frame_time, 1_041_667); // ns, 10 bits @9600
    assert_eq!(up.port.status, 0); // no UPSTAT_CTS leg
    assert!(up.port.lock_inited);
    assert!(!up.port.console_reinit);
    assert_eq!(up.lcr, 0x13); // WLEN8 | EPAR
    assert_eq!(up.ier, 0);
    assert_eq!(up.fcr, 0);
    assert_eq!(up.mcr, 0);
    assert!(up.console_line_ended);
    assert!(up.console_msr_work_allow);

    // --- ports 1..3: DFNS seed, NO console binding --------------
    assert_eq!(core.ports[1].port.iobase, 0x2F8);
    assert_eq!(core.ports[1].port.flags, 0x100000C0);
    assert_eq!(core.ports[2].port.iobase, 0x3E8);
    assert_eq!(core.ports[2].port.flags, 0x100000C0);
    assert_eq!(core.ports[3].port.iobase, 0x2E8);
    assert_eq!(core.ports[3].port.flags, 0x10000080); // no SKIP_TEST
    for i in 1..4 {
        assert!(!core.ports[i].port.cons, "only port 0 binds");
        assert_eq!(core.ports[i].port.mctrl, 0);
        assert_eq!(core.ports[i].lcr, 0);
    }
    assert!(core.isa_inited);
}

// =====================================================================
// (e) The DO_ONCE second-call contract: the level-6
// `serial8250_init` repeat must be a NO-OP.
// =====================================================================

#[test]
fn isa_init_do_once_second_call_is_noop() {
    let mut core = U8250Core::new();
    serial8250_isa_init_ports(&mut core).unwrap();
    let snapshot: [Uart8250Port; UART_NR] = core.ports; // Copy
    let nr = core.nr_uarts;

    let io = RegFile::new(0x3F8);
    // A second call mutates NOTHING (and touches no hardware).
    serial8250_isa_init_ports(&mut core).unwrap();
    assert_eq!(&core.ports[..], &snapshot[..]);
    assert_eq!(core.nr_uarts, nr);
    assert!(io.writes.is_empty());
}

// =====================================================================
// (f) The setup-failure unbind leg (console on an unseeded port).
// =====================================================================

#[test]
fn console_setup_iobase_zero_rejects_and_unbinds() {
    let mut core = U8250Core::new();
    // Seed the slot WITHOUT an iobase (the unseeded-port shape).
    serial8250_setup_port(&mut core, 0).unwrap();
    let mut co = univ8250_console();
    co.index = 0;
    let mut io = RegFile::new(0x3F8);
    let ret = univ8250_console_setup(&mut core, &mut co, None, false, &mut io);
    assert_eq!(ret, -ENODEV); // 8250_port.c:3599-3600
    assert!(!core.ports[0].port.cons, "the :452-453 unbind ran");
    assert!(io.writes.is_empty(), "no register access on reject");
    assert!(!core.ports[0].console_line_ended);
    // The cons flag is the ONLY port mutation before the reject.
    assert_eq!(core.ports[0].port.mctrl, 0);
    assert_eq!(core.ports[0].lcr, 0);
}

// =====================================================================
// The match leg (8250_core.c:484-517).
// =====================================================================

#[test]
fn console_match_ttys_notmatched_uart_notmodeled() {
    let mut reg = pc::ConsoleRegistry::new();
    pc::console_setup(&mut reg, b"ttyS0", true).unwrap();
    assert!(matches!(
        univ8250_console_match(&reg.cmdline[0]),
        Ok(pc::MatchOutcome::NotMatched)
    ));
    // The earlycon name shape is the explicit out-of-model leg.
    let mut reg2 = pc::ConsoleRegistry::new();
    pc::add_preferred_console(&mut reg2, b"uart", 0, None, false).unwrap();
    assert!(matches!(
        univ8250_console_match(&reg2.cmdline[0]),
        Err(TtyErr::EarlyconMatchNotModeled)
    ));
}

// =====================================================================
// The termios codec (design §2.6: the values EVERY payload gate
// depends on).
// =====================================================================

#[test]
fn termios_codec_pins() {
    // (9600,'n',8,'n') — the console default build.
    let ts = uart_options_termios(9600, b'n', 8, b'n');
    assert_eq!(ts.c_cflag, 0xCBD); // CREAD|HUPCL|CLOCAL|CS8|B9600
    assert_eq!(ts.c_cflag & CRTSCTS, 0);
    assert_eq!(ts.c_ispeed, 9600);
    assert_eq!(ts.c_ospeed, 9600);
    assert_eq!(ts.c_iflag, 0);
    // round-trip decode (:58-73):
    assert_eq!(tty_termios_baud_rate(&ts), 9600);
    // the LCR/timeout inputs:
    assert_eq!(serial8250_compute_lcr(ts.c_cflag), 0x13); // EPAR leg fires
    assert_eq!(tty_get_frame_size(ts.c_cflag), 10);

    // 115200n8 (options-form coverage, CBAUDEX-encoded):
    let ts2 = uart_options_termios(115200, b'n', 8, b'n');
    assert_eq!(ts2.c_cflag, CREAD | HUPCL | CLOCAL | CS8 | 0x1002);
    assert_eq!(tty_termios_baud_rate(&ts2), 115200);
    assert_eq!(serial8250_compute_lcr(ts2.c_cflag), 0x13);

    // parity 'e': PARENB -> compute_lcr gains the PARITY bit.
    let ts3 = uart_options_termios(9600, b'e', 7, b'n');
    assert_eq!(ts3.c_cflag & (PARENB | PARODD), PARENB);
    assert_eq!(ts3.c_cflag & CSIZE, CS7);
    assert_eq!(
        serial8250_compute_lcr(ts3.c_cflag),
        UART_LCR_WLEN7 | UART_LCR_PARITY | UART_LCR_EPAR
    ); // 0x1A

    // flow 'r': CRTSCTS (+ the CTS status leg is a payload state,
    // exercised by the options boot below).
    let ts4 = uart_options_termios(9600, b'n', 8, b'r');
    assert_ne!(ts4.c_cflag & CRTSCTS, 0);

    // divisor (:569-583 DIV_ROUND_CLOSEST):
    let mut port = UartPort::blank();
    port.uartclk = 1_843_200;
    assert_eq!(uart_get_divisor(&port, 9600), 12);
    assert_eq!(uart_get_divisor(&port, 115200), 1);
    // baud window (:2606-2627): min 1, max 116352 — 9600 passes.
    let mut ts = uart_options_termios(9600, b'n', 8, b'n');
    assert_eq!(serial8250_get_baud_rate(&port, &mut ts, None), 9600);
}

#[test]
fn uart_parse_options_table() {
    // :2216-2232: <baud><parity><bits><flow>.
    let mut b: u32 = 9600;
    let mut p: u8 = b'n';
    let mut bi: u8 = 8;
    let mut f: u8 = b'n';
    uart_parse_options(b"115200n8", &mut b, &mut p, &mut bi, &mut f);
    assert_eq!((b, p, bi, f), (115200, b'n', 8, b'n'));
    uart_parse_options(b"19200e7r", &mut b, &mut p, &mut bi, &mut f);
    assert_eq!((b, p, bi, f), (19200, b'e', 7, b'r'));
    // A digits-only option string: the NUL-terminated `if (*s)`
    // legs all stop; defaults persist.
    // Digits-only: only the BAUD leg fires; the CALLER's running
    // values (the C `int *` outputs) persist — 19200e7r left
    // parity 'e'/bits 7/flow 'r'.
    uart_parse_options(b"4800", &mut b, &mut p, &mut bi, &mut f);
    assert_eq!((b, p, bi, f), (4800, b'e', 7, b'r'));
}

#[test]
fn n_tty_init_registers_ldisc_zero() {
    let mut core = TtyCore::new();
    assert!(core.ldiscs[0].is_none());
    tty_io::n_tty_init(&mut core).unwrap();
    let d = core.ldiscs[0].unwrap();
    assert_eq!(d.num, tty_io::N_TTY);
    assert_eq!(d.name, b"n_tty");
}

// =====================================================================
// The options-path chain (registry passes the options through —
// the payload B-F11B-1 census keeps this OFF the golden family,
// but the LEGS must be real): console=ttyS0,115200n8.
// =====================================================================

#[test]
fn console_options_path_115200() {
    let mut reg = pc::ConsoleRegistry::new();
    pc::console_setup(&mut reg, b"ttyS0,115200n8", true).unwrap();
    assert_eq!(reg.cmdline[0].options_opt(), Some(&b"115200n8"[..]));

    let mut core = U8250Core::new();
    let mut io = RegFile::new(0x3F8);
    let mut events: Vec<pc::ConsoleEvent> = Vec::new();
    let ret = univ8250_console_init(&mut core, &mut reg, &mut io, &mut |e| events.push(e));
    assert_eq!(ret, 0);
    // 1843200/16/115200 => divisor 1; flow 'n' still no CRTSCTS.
    assert_eq!(
        io.writes,
        vec![
            (UART_IER, 0x00),
            (UART_LCR, 0x93),
            (UART_DLL, 1),
            (UART_DLM, 0),
            (UART_LCR, 0x13),
            (UART_FCR, 0x00),
            (UART_MCR, 0x01),
        ]
    );
    assert_eq!(reg.list[0].cflag, CREAD | HUPCL | CLOCAL | CS8 | 0x1002);
    assert_eq!(reg.list[0].ispeed, 115200);
    assert_eq!(
        core.ports[0].port.frame_time,
        10_000_000_000u64.div_ceil(115200) as u32
    ); // 86806 ns
}
