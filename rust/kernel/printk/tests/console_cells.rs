// F.11b host cells — the console registry decision table
// (kernel/printk/printk.c console subset; design
// docs/design/f11b-console-lifecycle.md §7 items (a)-(c)).

use printk::console::*;

const TTY_S: &[u8] = b"ttyS";

/// The univ8250 console as constructed from the C static
/// (8250_core.c:519-533: flags CON_PRINTBUFFER|CON_ANYTIME|CON_NBCON,
/// index -1).
fn univ8250() -> Console {
    Console::new(b"ttyS", -1, CON_PRINTBUFFER | CON_ANYTIME | CON_NBCON)
}

/// A `register_console` call with the hook pair standing in for
/// `univ8250_console_match` (always `-ENODEV` for name `ttyS`) + a
/// successful `univ8250_console_setup` (whose REAL legs are
/// host-cell-tested in the tty crate; the `co` values pinned there:
/// cflag 0xCBD — the exact `uart_options_termios(9600,'n',8,'n')`
/// result). A block macro because the FnMut closures cannot outlive
/// a returned `RegHooks`.
macro_rules! ok_reg {
    ($reg:expr, $con:expr, $ev:expr) => {{
        let mut m = |_c: &Console, _e: &ConsoleCmdline| MatchOutcome::NotMatched;
        let mut s = |co: &mut Console, _o: Option<&[u8]>| -> i32 {
            co.cflag = 0xCBD;
            co.ispeed = 9600;
            co.ospeed = 9600;
            0
        };
        let mut h = RegHooks {
            con_match: &mut m,
            setup: &mut s,
        };
        register_console($reg, $con, &mut h, $ev)
    }};
}

#[test]
fn console_setup_decodes_ttys0() {
    let mut reg = ConsoleRegistry::new();
    console_setup(&mut reg, b"ttyS0", true).unwrap();
    assert_eq!(reg.n_cmdline, 1);
    let c = &reg.cmdline[0];
    assert_eq!(c.name_str(), b"ttyS");
    assert_eq!(c.index, 0);
    assert_eq!(c.options_len, 0);
    assert!(c.user_specified);
    assert_eq!(reg.preferred_console, 0);
    assert!(reg.console_set_on_cmdline);
}

#[test]
fn console_setup_numeric_rewrites_to_ttys() {
    // :2659-2661: `console=0` ⇒ "ttyS0".
    let mut reg = ConsoleRegistry::new();
    console_setup(&mut reg, b"0", true).unwrap();
    assert_eq!(reg.cmdline[0].name_str(), b"ttyS");
    assert_eq!(reg.cmdline[0].index, 0);
}

#[test]
fn console_setup_options_split() {
    let mut reg = ConsoleRegistry::new();
    console_setup(&mut reg, b"ttyS1,9600n8", true).unwrap();
    assert_eq!(reg.cmdline[0].name_str(), b"ttyS");
    assert_eq!(reg.cmdline[0].index, 1);
    assert_eq!(reg.cmdline[0].options_opt(), Some(&b"9600n8"[..]));
}

#[test]
fn console_setup_out_of_model_legs() {
    let mut reg = ConsoleRegistry::new();
    assert_eq!(
        console_setup(&mut reg, b"", true),
        Err(ConsoleErr::TtynullNotModeled)
    );
    assert_eq!(
        console_setup(&mut reg, b"null", true),
        Err(ConsoleErr::TtynullNotModeled)
    );
    assert_eq!(
        console_setup(&mut reg, b"S10:0.0", true),
        Err(ConsoleErr::DevnameNotModeled)
    );
    assert_eq!(
        console_setup(&mut reg, b":brl:1", true),
        Err(ConsoleErr::BrailleNotModeled)
    );
    assert_eq!(reg.n_cmdline, 0);
}

#[test]
fn add_preferred_twice_updates_preferred_only() {
    let mut reg = ConsoleRegistry::new();
    add_preferred_console(&mut reg, b"ttyS", 0, None, true).unwrap();
    add_preferred_console(&mut reg, b"ttyS", 0, None, true).unwrap();
    assert_eq!(reg.n_cmdline, 1);
    assert_eq!(reg.preferred_console, 0);
}

#[test]
fn register_console_enables_preferred_ttys() {
    let mut reg = ConsoleRegistry::new();
    console_setup(&mut reg, b"ttyS0", true).unwrap();

    use std::cell::Cell;
    use std::cell::RefCell;
    let events = RefCell::new(Vec::<ConsoleEvent>::new());
    let calls = Cell::new(0usize);
    let bound_index = Cell::new(-7i32);
    let mut setup = |co: &mut Console, _o: Option<&[u8]>| -> i32 {
        calls.set(calls.get() + 1);
        // The :3930-3931 index bind happened BEFORE setup ran.
        bound_index.set(co.index);
        co.cflag = 0xCBD;
        co.ispeed = 9600;
        co.ospeed = 9600;
        0
    };
    let mut m = |_c: &Console, _e: &ConsoleCmdline| MatchOutcome::NotMatched;
    let mut hooks = RegHooks {
        con_match: &mut m,
        setup: &mut setup,
    };
    register_console(&mut reg, univ8250(), &mut hooks, &mut |e| {
        events.borrow_mut().push(e)
    })
    .unwrap();
    assert_eq!(calls.get(), 1);
    assert_eq!(bound_index.get(), 0); // the preferred entry's idx
    assert_eq!(reg.n, 1);
    let con = &reg.list[0];
    assert_eq!(con.name, TTY_S);
    assert_eq!(con.index, 0);
    // CON_ENABLED (try_enable :3942) | CON_CONSDEV (i ==
    // preferred :3943-3944 + the empty-list head rule :4183-4186)
    // on top of the original PRINTBUFFER|ANYTIME|NBCON.
    assert_eq!(
        con.flags,
        CON_PRINTBUFFER | CON_ANYTIME | CON_NBCON | CON_ENABLED | CON_CONSDEV
    );
    // The co->cflag write-back (serial_core.c:2310-2313).
    assert_eq!(con.cflag, 0xCBD);
    assert_eq!(con.ispeed, 9600);
    assert_eq!(con.ospeed, 9600);
    // get_init_console_seq: the PRINTBUFFER leg ⇒ syslog_seq (0).
    assert_eq!(con.seq, 0);
    assert!(reg.have_nbcon_console);
    assert!(!reg.have_legacy_console);
    assert_eq!(
        *events.borrow(),
        vec![ConsoleEvent::Enabled {
            name: b"ttyS",
            index: 0
        }]
    );
    assert!(console_registered_enabled(&reg, b"ttyS"));
    assert!(!console_registered_enabled(&reg, b"ttyV"));

    // Byte shape vs golden L122 (internal.h:17-21: nbcon ⇒ no
    // "legacy "/"boot " prefix; pr_fmt "printk: ").
    let mut s = String::new();
    events.borrow()[0].render(&mut s).unwrap();
    assert_eq!(s, "printk: console [ttyS0] enabled");
}

#[test]
fn register_console_reregisters_same_console_fails() {
    let mut reg = ConsoleRegistry::new();
    console_setup(&mut reg, b"ttyS0", true).unwrap();
    let mut events = Vec::new();
    ok_reg!(&mut reg, univ8250(), &mut |e| events.push(e)).unwrap();
    // The same name+bound index: C's pointer-identity WARN leg.
    // (The first registration bound index -1 → 0; passing -1 again
    // would MISS the identity scan by design — the payload never
    // re-registers a value-copied stale console; the stale-bound
    // value reproduces C's same-pointer repeat.)
    let again = Console::new(
        b"ttyS",
        0,
        CON_PRINTBUFFER | CON_ANYTIME | CON_NBCON | CON_ENABLED | CON_CONSDEV,
    );
    let r = ok_reg!(&mut reg, again, &mut |e| events.push(e));
    assert_eq!(r, Err(ConsoleErr::AlreadyRegistered));
}

#[test]
fn register_console_default_enable_leg_is_out_of_model() {
    let mut reg = ConsoleRegistry::new(); // preferred_console -1
    let mut events = Vec::new();
    assert_eq!(
        ok_reg!(&mut reg, univ8250(), &mut |e| events.push(e)),
        Err(ConsoleErr::DefaultEnableNotModeled)
    );
    assert_eq!(reg.n, 0);
}

#[test]
fn register_console_no_match_rejects() {
    let mut reg = ConsoleRegistry::new();
    // A console= target the registered console cannot match.
    add_preferred_console(&mut reg, b"hvc", 0, None, true).unwrap();
    let mut events = Vec::new();
    let mut setup = |_co: &mut Console, _o: Option<&[u8]>| -> i32 {
        panic!("setup must not run for a name-mismatched entry");
    };
    let mut m = |_c: &Console, _e: &ConsoleCmdline| MatchOutcome::NotMatched;
    let mut hooks = RegHooks {
        con_match: &mut m,
        setup: &mut setup,
    };
    assert_eq!(
        register_console(&mut reg, univ8250(), &mut hooks, &mut |e| events.push(e)),
        Err(ConsoleErr::NoMatch)
    );
    assert_eq!(reg.n, 0); // C: goto unlock, NOT registered
    assert!(events.is_empty());
}

/// F.VTc: the EXACT golden `register_console(&vt_console_driver)`
/// shape (vt.c:3540-3548: name "tty", index -1, flags
/// CON_PRINTBUFFER, .setup/.device present, NO .match) against the
/// family's real console=ttyS0 cmdline entry — the default-matching
/// strcmp leg (:3926-3927) continues past "ttyS", try_enable returns
/// -ENOENT and the VT console is silently NOT registered. This is
/// the payload f7 cell's expected path.
#[test]
fn vt_console_driver_nomatch_is_silent_noop() {
    let mut reg = ConsoleRegistry::new();
    console_setup(&mut reg, b"ttyS0", true).unwrap();
    let vt_console = Console {
        has_setup: true,  // .setup = vt_console_setup
        has_device: true, // .device = vt_console_device
        has_match: false, // NO .match — default matching only
        ..Console::new(b"tty", -1, CON_PRINTBUFFER)
    };
    let mut events = Vec::new();
    let mut setup = |_co: &mut Console, _o: Option<&[u8]>| -> i32 {
        panic!("setup must not run for a name-mismatched entry");
    };
    let mut m = |_c: &Console, _e: &ConsoleCmdline| MatchOutcome::NotMatched;
    let mut hooks = RegHooks {
        con_match: &mut m,
        setup: &mut setup,
    };
    assert_eq!(
        register_console(&mut reg, vt_console, &mut hooks, &mut |e| events.push(e)),
        Err(ConsoleErr::NoMatch)
    );
    assert_eq!(reg.n, 0); // C: goto unlock, the VT console never enters the list
    assert!(events.is_empty());
    // The cmdline census is untouched (the f6 leg still sees its
    // ttyS0 entry after the f7 no-op).
    assert_eq!(reg.n_cmdline, 1);
    assert_eq!(reg.cmdline[0].name_str(), TTY_S);
}

#[test]
fn register_console_setup_error_rejects() {
    let mut reg = ConsoleRegistry::new();
    console_setup(&mut reg, b"ttyS0", true).unwrap();
    let mut events = Vec::new();
    let mut setup = |_co: &mut Console, _o: Option<&[u8]>| -> i32 { -19 };
    let mut m = |_c: &Console, _e: &ConsoleCmdline| MatchOutcome::NotMatched;
    let mut hooks = RegHooks {
        con_match: &mut m,
        setup: &mut setup,
    };
    assert_eq!(
        register_console(&mut reg, univ8250(), &mut hooks, &mut |e| events.push(e)),
        Err(ConsoleErr::NoMatch)
    );
    assert_eq!(reg.n, 0);
}

#[test]
fn bootconsole_after_real_console_is_sentinel() {
    let mut reg = ConsoleRegistry::new();
    console_setup(&mut reg, b"ttyS0", true).unwrap();
    let mut events = Vec::new();
    ok_reg!(&mut reg, univ8250(), &mut |e| events.push(e)).unwrap();
    // A bootcon registering after the real one (:4087-4092).
    let boot = Console::new(b"earlyS", 0, CON_BOOT | CON_NBCON);
    assert_eq!(
        ok_reg!(&mut reg, boot, &mut |e| events.push(e)),
        Err(ConsoleErr::LateBootconsoleNotModeled)
    );
}

#[test]
fn user_specified_pass_order_binds_the_user_entry() {
    // Entry 0 = a platform-added ttyS1 (user_specified false),
    // entry 1 = the cmdline console=ttyS0. C's double call tries
    // user-specified FIRST ⇒ entry 1 matches: index binds to 0 and
    // CONSDEV comes from `i == preferred_console` (1).
    let mut reg = ConsoleRegistry::new();
    add_preferred_console(&mut reg, b"ttyS", 1, None, false).unwrap();
    add_preferred_console(&mut reg, b"ttyS", 0, None, true).unwrap();
    assert_eq!(reg.preferred_console, 1);
    let mut events = Vec::new();
    ok_reg!(&mut reg, univ8250(), &mut |e| events.push(e)).unwrap();
    assert_eq!(reg.list[0].index, 0); // bound to the USER entry's idx
    assert!(reg.list[0].flags & CON_CONSDEV != 0);
}

#[test]
fn consdev_head_transfer_on_second_consent() {
    // A second, DIFFERENT-name console that becomes the preferred
    // one loses CONSDEV on the old head and takes the head
    // (:4188-4192).
    let mut reg = ConsoleRegistry::new();
    add_preferred_console(&mut reg, b"ttyS", 0, None, true).unwrap();
    let mut events = Vec::new();
    ok_reg!(&mut reg, univ8250(), &mut |e| events.push(e)).unwrap();
    assert!(reg.list[0].flags & CON_CONSDEV != 0);
    // A second cmdline entry (platform pass) makes "brl" the newest
    // preferred_console (index 1); its console now matches with
    // CONSDEV set ⇒ the head transfer leg.
    add_preferred_console(&mut reg, b"brl", 0, None, false).unwrap();
    assert_eq!(reg.preferred_console, 1);
    let other = Console::new(b"brl", -1, CON_PRINTBUFFER | CON_NBCON);
    ok_reg!(&mut reg, other, &mut |e| events.push(e)).unwrap();
    assert_eq!(reg.n, 2);
    assert_eq!(reg.list[0].name, b"brl");
    assert!(reg.list[0].flags & CON_CONSDEV != 0);
    // The old head LOST CON_CONSDEV (:4189-4190) but keeps ENABLED.
    assert_eq!(reg.list[1].name, TTY_S);
    assert_eq!(reg.list[1].flags & CON_CONSDEV, 0);
    assert!(reg.list[1].flags & CON_ENABLED != 0);
}
