# F.11b — console registry + univ8250 console lifecycle (2026-12-19)

Unit: F.11b of the functional track (docs/inventory/08); design
docs/design/f11b-console-lifecycle.md; baseline Linux v7.3.9 @
d88db0afb (/home/jeremy/ferrinux-ref/linux).

## What replaced what

- `printk: console [ttyS0] enabled` (golden L122; flag-boot window
  position L70) was the M-B.25-era MODEL print (an `if
  console=ttyS<idx>` token → record() synthesis) feeding the
  F11_TTYS_CONSOLE_LINE i32 witness. It is now PRODUCED BY THE REAL
  `register_console` con_printk site
  (kernel/printk/printk.c:4219, internal.h:17-21) inside the REAL
  CON_INITCALL walk:
  - new `rust/kernel/printk/src/console.rs`: `console_setup`
    (printk.c:2626-2690), `__add_preferred_console` (:2561-2608),
    `set_user_specified` (:2547-2559), `register_console`
    (:4066-4232, fixture-relevant legs), `console_is_registered`
    (:4247+), the `Enabled` ConsoleEvent + byte-exact renderer;
  - `rust/kernel/init`: `do_console_initcalls` (printk.c:4412-4438
    — the one initcall-like walk that BYPASSES do_one_initcall:
    direct calls, no blacklist, no imbalance WARNs);
  - `rust/drivers/tty`: `univ8250_console` (8250_core.c:519-533),
    `univ8250_console_match` (:484-517), `univ8250_console_setup`
    (:423-452), `univ8250_console_init` (:535-543, the
    console_initcall cell), the isa-seed DO_ONCE latch
    (8250_platform.c:100-102), `uart_set_options`
    (serial_core.c:2248-2309) + `uart_port_set_cons` (:2236), the
    full termios program (uart_options_termios /
    serial8250_console_setup → do_set_termios: set_ier, set_divisor,
    set_fcr, set_mctrl; tty_termios_encode_baud_rate
    tty_baudrate.c:129-197; uart_get_baud_rate :2601-2630;
    uart_get_divisor; uart_update_timeout; uart_handle_cts_change
    legs), the tty ldisc table + `n_tty_init` (n_tty.c:2532-2535,
    tty_ldisc.c:58-70);
  - payload: the link.ld CON_INITCALL mirror
    (include/asm-generic/vmlinux.lds.h:965-966/:1179-1180), the ONE
    `.con_initcall.init` cell (`f6_univ8250_console_init`), the
    `console_setup` census + walk + functional end-state gates in
    the console window, and the mb46f witness re-anchor onto the
    registry (`console_find`/`console_registered_enabled`) — the
    F11_TTYS_CONSOLE_LINE model witness is RETIRED.
- Golden L121 `Console: colour VGA+ 80x25` STAYS the M-B.25 modeled
  con_init stand-in (the con_init CON_INITCALL cell, vt.c:3915, is
  the open obligation F.VT recorded in inventory 08).

## Key derived values (design corrections landed in code)

- console cflag `0xCBD` = CREAD|HUPCL|CLOCAL(0xCB0) | CS8(0x30) |
  B9600(0x0d) — the tty_termios_encode_baud_rate walk with the
  IBSHIFT leg SKIPPED (`ofound == i && !ibinput`,
  tty_baudrate.c:180-182).
- final LCR `0x13` = WLEN8|EPAR — upstream
  serial8250_compute_lcr (8250_port.c:2552-2563): the
  `if (!(c_cflag & PARODD)) lcr |= UART_LCR_EPAR` leg is TOP-LEVEL
  (:2559-2560), so EPAR sets without PARENB. The pre-implementation
  design draft (LCR 0x03, cflag 0x1DB1-class) is superseded; the
  design doc carries the correction note.
- divisor 12 = DIV_ROUND_CLOSEST(1843200, 16*9600); baud window
  [1, 116352] (UART_DIV_MAX 0xFFFF); frame_time 1041667 ns
  (10 bits @ 9600); register ledger (host-cell-pinned, exact):
  IER 0 → LCR 0x93 (DLAB) → DLL 12 → DLM 0 → LCR 0x13 → FCR 0 →
  MCR 0x01 (DTR); READS 0 (write-only program).

## Verification

1. HOST cells (this tree): `rust/drivers/tty/tests/
   f11b_console_cells.rs` 8 green (full chain + exact ledger +
   registry endstate + DO_ONCE no-op + iobase-0 unbind + match legs
   + termios codec + parse_options table + n_tty_init + options
   115200 path); `rust/kernel/printk/tests/console_cells.rs` 13
   green (console_setup decode table, register_console state
   machine, CONSDEV rules, event render); init crate 10
   (do_console_initcalls direct-walk shape); workspace 151/151 test
   blocks ok; touched crates clippy 0 (`--all-targets`) + fmt clean
   (printk keeps its 33 recorded pre-existing fmt diffs OUTSIDE
   console.rs/console_cells.rs — zero in the new files).
2. PAYLOAD clippy: exactly the 8 baseline sites (103, 2285, 3003,
   3004, 3785, 3871, 3978, 4359), fmt clean in the new hunks.
3. BOOT MATRIX `f11b1`: **pass=20 fail=0 (of 20)** (matrix-f11b1.out)
   — image `dist/ferrinux-mb1-x86_64.bin` sha256
   cde08391c66807a1856dba7094055af7efc4f078d784356c7bc30bdf7dba75e1
   (image-sha256.txt; build-record-f11b.json). reg boots ×4 goldens
   (compare_boot protocol subset) + flag boots ×4 goldens ×4
   comparators (check_meminfo/check_zonemap/check_rcu_window/
   check_cmdline_logbuf): all DIFF-PASS (cmp-*.txt). The L122 line
   in the flag logs (L70, all four mem sizes) is now rendered by
   `f11_render_console_event` from the ConsoleEvent produced inside
   register_console — byte-identical at the same position as the
   historical model-era captures.
   Attempts ledger: one platform retry (flag256, pit-flake policy);
   no gate sentinel fired (no FERRINUX-PANIC-MODEL line in any log).
4. IN-PAYLOAD FUNCTIONAL GATES (fail-loud `f11b console lifecycle
   gate 0xNNNN`, never emitted on the golden path): console= census
   (B-F11B-1), table cell-decode + walk returns, registry endstate
   (1 console; ttyS/0; PRINTBUFFER|ANYTIME|NBCON|ENABLED|CONSDEV;
   cflag 0xCBD; 9600/9600; seq 0; preferred_console 0;
   console_set_on_cmdline; have_nbcon_console), ldisc[0] n_tty,
   isa_inited + nr_uarts 4, port0 cons/mctrl=TIOCM_DTR/lcr 0x13/ier
   0/read masks/frame_time, DFNS seed ×4 + no secondary console
   binding, and the LIVE 0x3f8 readback (IER 0, LCR 0x13, MCR 0x01;
   DLL 12/DLM 0 via the DLAB save-restore dance). The mb46f level-6
   run additionally gates isa_inited ALREADY TRUE (DO_ONCE latch)
   and derives uart_console_registered() from the registry.

## Historical migration

The model-era witnesses remain in git history (F.11a-era evidence
dirs docs/evidence/f11a-serial-8250-20261219/ and the M-B.25-era
console captures); the verification contract migrated from
"model print + i32 witness" to "registry state + event producer +
live port readback" WITHOUT weakening any comparator (all 20 verdicts
byte-identical checks unmodified).
