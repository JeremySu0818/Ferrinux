// SPDX-License-Identifier: GPL-2.0-only
//! F.11b — the console registry (`kernel/printk/printk.c` console
//! subset + `kernel/printk/console_cmdline.h`).
//!
//! Mirrors, leg by leg (design `docs/design/f11b-console-lifecycle.md`
//! §2, every line verified against the pinned v7.3.9):
//! - `console_cmdline[]` / `preferred_console` /
//!   `console_set_on_cmdline` (printk.c:365-370, struct
//!   kernel/printk/console_cmdline.h:4-15);
//! - `set_user_specified` (:2547-2559) and
//!   `__add_preferred_console` (:2561-2608);
//! - `console_setup` (:2626-2690, `__setup("console=")`);
//! - `try_enable_preferred_console` (:3908-3949),
//!   `try_enable_default_console` (:3952-3966), `console_call_setup`
//!   (:3888-3900);
//! - `register_console` (:4066-4232) — the registration scan, the
//!   bootcon gates, the preferred-console enable chain, the
//!   CON_ENABLED/CON_CONSDEV transitions, the hlist insertion rules
//!   and the `con_printk` "enabled" event (internal.h:17-21);
//! - the CON_* flag bits (`include/linux/console.h:185-195`).
//!
//! Model notes (recorded deviations, design §3):
//! - C keys the already-registered scan on pointer identity
//!   (:4075-4078); this registry stores values and keys identity on
//!   `name` — the fixture family registers exactly one console per
//!   name, a second *distinct* console under a registered name is
//!   out of model (fail loud), and a same-name+index re-registration
//!   reproduces C's already-registered WARN leg as
//!   `ConsoleErr::AlreadyRegistered` (payload sentinel — a WARN must
//!   never pass silently here).
//! - The `struct console` function-pointer fields (write/setup/exit/
//!   match/device/...) are presence flags here; the payload's caller
//!   provides the setup/match dispatch closures (`RegHooks`), the
//!   same payload-shim pattern as the F.11a `F11_PNP_BUS` shims.
//!   `nbcon_alloc`/`nbcon_seq_force`/`nbcon_free` are reduced to the
//!   success transition + the `seq` state (the nbcon buffers and
//!   printer threads are recorded unmodeled);
//!   `console_sysfs_notify`, `printk_kthreads_check_locked`, SRCU
//!   and the console locks are recorded absent (single boot thread).
//! - `options`/`brl_options` char-pointers become inline byte arrays
//!   (fixed capacity, no allocation). The braille legs are
//!   fixture-dead (defconfig: no CONFIG_A11Y_BRAILLE_CONSOLE →
//!   `braille_set_options`/`_braille_register_console` are stubs).
//! - `get_init_console_seq`: the fixture reaches the
//!   `CON_PRINTBUFFER && !bootcon_registered` leg ⇒ `init_seq =
//!   syslog_seq`; `syslog_seq` is boot-pinned 0 (no userspace reader
//!   at this era) and carried here as `syslog_seq` state.

/// `MAX_CMDLINECONSOLES` (printk.c:365).
pub const MAX_CMDLINECONSOLES: usize = 8;
/// `console_cmdline.name[16]` / `console.name[16]`
/// (console_cmdline.h:6, console.h `struct console` :339).
pub const CONSOLE_NAME_SIZE: usize = 16;
/// `console_cmdline.devname[32]` (console_cmdline.h:8).
pub const CONSOLE_DEVNAME_SIZE: usize = 32;
/// Fixed registry capacity (the C hlist is a linked list; the
/// fixture registers ONE console; capacity exhaustion is fail-loud).
pub const MAX_CONSOLES: usize = 4;
/// `options` inline capacity (fixed-capacity reduction).
pub const CONSOLE_OPT_SIZE: usize = 32;

// CON_* bits — `enum cons_flags` (include/linux/console.h:185-195).
pub const CON_PRINTBUFFER: u32 = 1 << 0;
pub const CON_CONSDEV: u32 = 1 << 1;
pub const CON_ENABLED: u32 = 1 << 2;
pub const CON_BOOT: u32 = 1 << 3;
pub const CON_ANYTIME: u32 = 1 << 4;
pub const CON_BRL: u32 = 1 << 5;
pub const CON_EXTENDED: u32 = 1 << 6;
pub const CON_SUSPENDED: u32 = 1 << 7;
pub const CON_NBCON: u32 = 1 << 8;
pub const CON_NBCON_ATOMIC_UNSAFE: u32 = 1 << 9;

/// Out-of-model / capacity conditions. None of these may pass
/// silently (functional-first): every one is a payload fail-loud
/// sentinel or a host-cell negative leg.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConsoleErr {
    /// `console_cmdline` full (C -E2BIG, :2595-2596) — capacity.
    TooManyConsoles,
    /// `console=` target was empty or `null` (the ttynull leg
    /// :2641-2645) — ttynull is not modeled.
    TtynullNotModeled,
    /// a `DEVNAME:0.0` style console (`strchr(str, ':')` leg
    /// :2655-2658): the devname matching machinery is out of model.
    DevnameNotModeled,
    /// braille console prefix (`:brl,...`) — CONFIG_A11Y_BRAILLE is
    /// off, the prefix is fixture-dead.
    BrailleNotModeled,
    /// A second, distinct console registering under an already
    /// registered name (deviation note above).
    DuplicateNameNotModeled,
    /// C's `WARN(con == newcon, "console '%s%d' already
    /// registered")` (:4075-4078) — a WARN: the payload must never
    /// pass it silently.
    AlreadyRegistered,
    /// A bootcon registering after a real console (the "Too late to
    /// register bootconsole" leg :4088-4092) — fixture-absent.
    LateBootconsoleNotModeled,
    /// `register_console` completed with no preferred-console match
    /// (C: the console is silently NOT registered, :4140-4145). Two
    /// legitimate golden occurrences: a fixture drift for the
    /// console= target itself (the f6 ttyS0 leg must always match),
    /// and the EXPECTED silent no-op of `register_console(&vt_console_driver)`
    /// (vt.c:3911) on a `console=ttyS0` family (name "tty" never
    /// matches the "ttyS" cmdline entry —
    /// try_enable_preferred_console returns -ENOENT, printk.c:3947).
    NoMatch,
    /// `preferred_console >= 0` yet `try_enable_*` matched nothing
    /// for the only console of the fixture family — the golden
    /// family always matches (a non-match requires sentinel review).
    UnpreferredNotModeled,
    /// `try_enable_default_console` reached (the
    /// `preferred_console < 0` leg :4116-4121): fixture has
    /// `console=ttyS0`, so the default-enable era is out of model.
    DefaultEnableNotModeled,
    /// registry capacity (deviation note).
    OutOfSpace,
    /// `console_cmdline.name` longer than `CONSOLE_NAME_SIZE - 1`
    /// (C `strscpy` truncation :2599-2602 — truncation would change
    /// match outcomes: fail loud instead).
    NameTooLong,
    /// console options longer than the inline capacity.
    OptionsTooLong,
}

/// `struct console_cmdline` (console_cmdline.h:4-15). `name`/`devname`
/// are inline fixed arrays (len = the string length, 0 = empty slot;
/// `devname_len == 0` ≙ `devname[0] == '\0'`).
#[derive(Clone, Copy)]
pub struct ConsoleCmdline {
    pub name: [u8; CONSOLE_NAME_SIZE],
    pub name_len: usize,
    pub devname: [u8; CONSOLE_DEVNAME_SIZE],
    pub devname_len: usize,
    /// `c->index` — the decoded trailing decimal (`-1` only for the
    /// devname form, which is out of model here).
    pub index: i32,
    /// `c->options` ≙ presence + bytes (the C char* reduction).
    pub options: [u8; CONSOLE_OPT_SIZE],
    pub options_len: usize,
    pub user_specified: bool,
}

impl ConsoleCmdline {
    pub const fn empty() -> Self {
        ConsoleCmdline {
            name: [0; CONSOLE_NAME_SIZE],
            name_len: 0,
            devname: [0; CONSOLE_DEVNAME_SIZE],
            devname_len: 0,
            index: 0,
            options: [0; CONSOLE_OPT_SIZE],
            options_len: 0,
            user_specified: false,
        }
    }
    pub fn name_str(&self) -> &[u8] {
        &self.name[..self.name_len]
    }
    pub fn options_opt(&self) -> Option<&[u8]> {
        if self.options_len > 0 {
            Some(&self.options[..self.options_len])
        } else {
            None
        }
    }
}

/// The state fields of `struct console` (include/linux/console.h
/// :338+). The fn-ptr fields become presence flags; the payload's
/// `RegHooks` dispatch on identity (module note).
#[derive(Clone, Copy)]
pub struct Console {
    pub name: &'static [u8],
    /// `.index` — `-1` until bound by the preferred-console match
    /// (:3930-3931) or `try_enable_default_console` (:3954).
    pub index: i32,
    pub flags: u32,
    pub cflag: u32,
    pub ispeed: u32,
    pub ospeed: u32,
    /// `con->seq` / (nbcon) `nbcon_seq` — the model keeps one field
    /// (set at `init_seq` time, :4165-4173).
    pub seq: u64,
    pub dropped: u32,
    /// `con->device` presence (the `try_enable_default_console`
    /// CON_CONSDEV leg :3963-3964; C tests the non-NULL fn).
    pub has_device: bool,
    /// `con->setup` presence (`console_call_setup` :3893-3894).
    pub has_setup: bool,
    /// `con->match` presence (:3920-3922).
    pub has_match: bool,
}

impl Console {
    pub const fn new(name: &'static [u8], index: i32, flags: u32) -> Self {
        Console {
            name,
            index,
            flags,
            cflag: 0,
            ispeed: 0,
            ospeed: 0,
            seq: 0,
            dropped: 0,
            has_device: true,
            has_setup: true,
            has_match: true,
        }
    }
}

/// The registry globals (module note: the C hlist is stored
/// registration-ordered, head at index 0; the CON_CONSDEV
/// head-transfer rules of :4183-4199 keep `list[0]` the CONSDEV).
#[derive(Clone, Copy)]
pub struct ConsoleRegistry {
    pub list: [Console; MAX_CONSOLES],
    pub n: usize,
    pub cmdline: [ConsoleCmdline; MAX_CMDLINECONSOLES],
    pub n_cmdline: usize,
    /// `preferred_console` (printk.c:369) — `-1` until set.
    pub preferred_console: i32,
    /// `console_set_on_cmdline` (:370).
    pub console_set_on_cmdline: bool,
    /// `have_nbcon_console` / `have_legacy_console` /
    /// `have_boot_console` (:4167-4176).
    pub have_nbcon_console: bool,
    pub have_legacy_console: bool,
    pub have_boot_console: bool,
    /// `syslog_seq` (pinned 0 at this era — see module note).
    pub syslog_seq: u64,
}

impl ConsoleRegistry {
    pub const fn new() -> Self {
        ConsoleRegistry {
            // SAFETY of the zero Console: `name: b""` is a valid
            // placeholder; only entries `[..n]` are ever read.
            list: [Console {
                name: b"",
                index: 0,
                flags: 0,
                cflag: 0,
                ispeed: 0,
                ospeed: 0,
                seq: 0,
                dropped: 0,
                has_device: false,
                has_setup: false,
                has_match: false,
            }; MAX_CONSOLES],
            n: 0,
            cmdline: [ConsoleCmdline::empty(); MAX_CMDLINECONSOLES],
            n_cmdline: 0,
            preferred_console: -1,
            console_set_on_cmdline: false,
            have_nbcon_console: false,
            have_legacy_console: false,
            have_boot_console: false,
            syslog_seq: 0,
        }
    }
}

impl Default for ConsoleRegistry {
    fn default() -> Self {
        Self::new()
    }
}

/// The `newcon->match(newcon, c->name, c->index, c->options)` result
/// reduced to the two outcomes the core logic distinguishes (:3920-
/// 3922): nonzero (`-ENODEV` for `univ8250_console_match` on a plain
/// `ttyS` name, 8250_core.c:493-494) ⇒ fall back to default matching;
/// zero ⇒ the match configured the console (the `uart8250=` form —
/// out of the fixture family; the payload's hook must fail loud on
/// it).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MatchOutcome {
    /// `match(...) != 0` (fixture: always for name `ttyS`).
    NotMatched,
    /// `match(...) == 0` — default matching skipped; the console is
    /// considered configured by the match itself.
    Handled,
}

/// The per-registration hooks (module note: the fn-ptr reduction).
/// `FnMut`: the C legs mutate driver state — `con_match` can run a
/// full console setup on a match (8250_core.c:505-512), `setup` is
/// the driver's console setup.
pub struct RegHooks<'a> {
    pub con_match: &'a mut dyn FnMut(&Console, &ConsoleCmdline) -> MatchOutcome,
    /// `console_call_setup` (:3888-3900) — the callee runs the
    /// console's `.setup` (payload-dispatched; e.g.
    /// `univ8250_console_setup`) and returns its int result.
    pub setup: &'a mut dyn FnMut(&mut Console, Option<&[u8]>) -> i32,
}

/// The `con_printk` event (kernel/printk/internal.h:17-21):
/// `printk(lvl pr_fmt("%s%sconsole [%s%d] " fmt))` — the leading
/// `legacy `/`boot ` presence comes from the flags at EVENT TIME
/// (post-enable: CON_ENABLED set, but the macro prefixes only on
/// NBCON/BOOT — nbcon real consoles print no prefix).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConsoleEvent {
    Enabled { name: &'static [u8], index: i32 },
}

impl ConsoleEvent {
    /// Render the exact line bytes WITHOUT the timestamp prefix (the
    /// payload's `record()` adds `[ 0.205168] `). The `printk: `
    /// prefix is the printk.c `pr_fmt` (same producer file as
    /// `con_printk`).
    pub fn render(&self, w: &mut impl core::fmt::Write) -> core::fmt::Result {
        match self {
            ConsoleEvent::Enabled { name, index } => {
                w.write_str("printk: console [")?;
                for &b in *name {
                    // name bytes are ASCII by the console_setup
                    // decode (digits/letters).
                    w.write_char(b as char)?;
                }
                let mut tmp = [0u8; 12];
                let mut n = tmp.len();
                let mut x = *index;
                let neg = x < 0;
                if neg {
                    x = -x;
                }
                loop {
                    n -= 1;
                    tmp[n] = b'0' + (x % 10) as u8;
                    x /= 10;
                    if x == 0 {
                        break;
                    }
                }
                if neg {
                    n -= 1;
                    tmp[n] = b'-';
                }
                for &b in &tmp[n..] {
                    w.write_char(b as char)?;
                }
                w.write_str("] enabled")
            }
        }
    }
}

/// `console_setup` (printk.c:2626-2690) for the fixture decode:
/// no `:` (devname/braille are out of model), optional options after
/// the first `,`, a leading-digit rewrite `console=0` → `ttyS0`
/// (:2659-2661), then the trailing-decimal split (:2674-2685).
pub fn console_setup(
    reg: &mut ConsoleRegistry,
    val: &[u8],
    user_specified: bool,
) -> Result<(), ConsoleErr> {
    if val.is_empty() || val == b"null" {
        // :2640-2645 (`console=""`/`null` ⇒ ttynull).
        return Err(ConsoleErr::TtynullNotModeled);
    }
    if val[0] == b':' {
        // _braille_console_setup prefix leg (A11Y off ⇒ C would
        // return false and continue; a leading ':' is otherwise a
        // fixture-dead shape here).
        return Err(ConsoleErr::BrailleNotModeled);
    }
    let devname_form = val.contains(&b':');
    if devname_form {
        return Err(ConsoleErr::DevnameNotModeled); // :2655-2656
    }

    // Options split (:2663-2666): FIRST ',' of the raw val.
    let (base, options) = match val.iter().position(|&c| c == b',') {
        Some(k) => (&val[..k], Some(&val[k + 1..])),
        None => (val, None),
    };

    // buf: leading-digit rewrite to "ttyS%s" (:2659-2661).
    let mut buf = [0u8; CONSOLE_NAME_SIZE];
    let mut blen = 0usize;
    let rewritten = matches!(base.first(), Some(c) if c.is_ascii_digit());
    let src: &[u8] = if rewritten {
        buf[0] = b't';
        buf[1] = b't';
        buf[2] = b'y';
        buf[3] = b'S';
        blen = 4;
        base
    } else {
        base
    };
    for &c in src {
        if blen >= CONSOLE_NAME_SIZE {
            return Err(ConsoleErr::NameTooLong); // strscpy truncation
        }
        buf[blen] = c;
        blen += 1;
    }

    // Scan for the first digit (:2674-2677: `isdigit(*s) || *s ==
    // ','` — ',' is already split, so only digits here) → idx.
    let mut s = 0usize;
    while s < blen && !buf[s].is_ascii_digit() {
        s += 1;
    }
    if s == 0 {
        // `simple_strtoul("")` would be 0 with an EMPTY name — the
        // console_cmdline slots key on `name[0]`; an empty name is
        // the ttynull/devname shape only.
        return Err(ConsoleErr::TtynullNotModeled);
    }
    let mut idx: i32 = 0;
    let mut ndig = 0usize;
    let name_end = s; // C's `*s = 0` boundary (:2684) — BEFORE the
                      // digits are consumed.
    while s < blen && buf[s].is_ascii_digit() {
        idx = idx * 10 + (buf[s] - b'0') as i32;
        s += 1;
        ndig += 1;
    }
    if ndig == 0 {
        // No trailing index at all (`console=ttyS`): C would take
        // idx = 0 via simple_strtoul("") == 0 with an empty
        // remainder — that shape never appears in this family;
        // sentinel.
        return Err(ConsoleErr::DevnameNotModeled);
    }
    // The name is the prefix before the digits (`*s = 0`, :2684).
    let name = &buf[..name_end];

    add_preferred_console(reg, name, idx, options, user_specified)
}

/// `__add_preferred_console` (printk.c:2561-2608) with `devname =
/// NULL`, `brl_options = NULL` (A11Y off).
pub fn add_preferred_console(
    reg: &mut ConsoleRegistry,
    name: &[u8],
    idx: i32,
    options: Option<&[u8]>,
    user_specified: bool,
) -> Result<(), ConsoleErr> {
    if name.is_empty() || name.len() >= CONSOLE_NAME_SIZE {
        return Err(ConsoleErr::NameTooLong);
    }
    // `if (name && idx < 0) return -EINVAL` (:2577-2579).
    if idx < 0 {
        return Err(ConsoleErr::DevnameNotModeled);
    }
    let mut found: Option<usize> = None;
    for (i, c) in reg.cmdline[..reg.n_cmdline].iter().enumerate() {
        // occupied scan (:2584-2585 walks while name[0]||devname[0])
        if c.name_len > 0 && c.name_str() == name && c.index == idx {
            found = Some(i);
            break;
        }
    }
    if let Some(i) = found {
        // :2586-2592 (brl_options NULL ⇒ preferred_console = i).
        reg.preferred_console = i as i32;
        set_user_specified(reg, i, user_specified);
        return Ok(());
    }
    if reg.n_cmdline >= MAX_CMDLINECONSOLES {
        return Err(ConsoleErr::TooManyConsoles); // :2595-2596
    }
    let i = reg.n_cmdline;
    reg.preferred_console = i as i32; // :2597-2598 (brl NULL)
    let mut slot = ConsoleCmdline::empty();
    slot.name[..name.len()].copy_from_slice(name);
    slot.name_len = name.len();
    slot.index = idx;
    if let Some(o) = options {
        if o.len() > CONSOLE_OPT_SIZE {
            return Err(ConsoleErr::OptionsTooLong);
        }
        slot.options[..o.len()].copy_from_slice(o);
        slot.options_len = o.len();
    }
    reg.cmdline[i] = slot;
    reg.n_cmdline = i + 1;
    set_user_specified(reg, i, user_specified);
    Ok(())
}

/// `set_user_specified` (printk.c:2547-2559).
fn set_user_specified(reg: &mut ConsoleRegistry, i: usize, user_specified: bool) {
    if !user_specified {
        return;
    }
    reg.cmdline[i].user_specified = true;
    reg.console_set_on_cmdline = true;
}

/// `register_console` (printk.c:4066-4232) reduced to the
/// fixture-relevant legs (module note). `newcon` is the console
/// value AFTER the caller's own state (e.g. a prior index bind); on
/// success the enabled console is in `reg.list`, the `Enabled` event
/// was emitted, and `newcon_out` is the enabled copy.
pub fn register_console(
    reg: &mut ConsoleRegistry,
    mut newcon: Console,
    hooks: &mut RegHooks,
    ev: &mut dyn FnMut(ConsoleEvent),
) -> Result<(), ConsoleErr> {
    if newcon.name.len() >= CONSOLE_NAME_SIZE {
        return Err(ConsoleErr::NameTooLong);
    }
    // 1. The registration scan (:4074-4085) + bootcon bookkeeping.
    let mut bootcon_registered = false;
    let mut realcon_registered = false;
    for con in &reg.list[..reg.n] {
        if con.name == newcon.name {
            if con.index == newcon.index {
                // C's pointer identity at this name ⇒ the
                // already-registered WARN (:4075-4078).
                return Err(ConsoleErr::AlreadyRegistered);
            }
            return Err(ConsoleErr::DuplicateNameNotModeled);
        }
        if con.flags & CON_BOOT != 0 {
            bootcon_registered = true;
        } else {
            realcon_registered = true;
        }
    }
    // 2. "Too late to register bootconsole" (:4087-4092).
    if newcon.flags & CON_BOOT != 0 && realcon_registered {
        return Err(ConsoleErr::LateBootconsoleNotModeled);
    }
    // 3. nbcon_alloc (:4094-4101): success transition only (buffers
    //    recorded unmodeled).
    // 4. try_enable_default_console (:4116-4121): fixture has a
    //    preferred console ⇒ reaching it is out of model.
    if reg.preferred_console < 0 {
        return Err(ConsoleErr::DefaultEnableNotModeled);
    }
    // 5. try_enable_preferred_console(newcon, true), then false
    //    (:4123-4127): two full passes over the entries,
    //    user-specified first (the C `c->user_specified !=
    //    user_specified` filter, :3918-3919).
    let mut enabled_here = false;
    for want_user in [true, false] {
        let mut done = false;
        for (i, c) in reg.cmdline[..reg.n_cmdline].iter().enumerate() {
            if c.user_specified != want_user {
                continue;
            }
            // :3920-3922: the console's own match.
            if newcon.has_match && (hooks.con_match)(&newcon, c) == MatchOutcome::Handled {
                newcon.flags |= CON_ENABLED; // :3942
                if i as i32 == reg.preferred_console {
                    newcon.flags |= CON_CONSDEV; // :3943-3944
                }
                enabled_here = true;
                done = true;
                break;
            }
            // != 0 ⇒ default matching (:3924-3931):
            if c.name_str() != newcon.name {
                continue;
            }
            if newcon.index >= 0 && newcon.index != c.index {
                continue;
            }
            if newcon.index < 0 {
                newcon.index = c.index; // :3930-3931
            }
            // _braille_register_console: dead (A11Y off).
            // console_call_setup (:3936-3939): on error the WHOLE
            // try_enable returns err (the console is not registered).
            let err = (hooks.setup)(&mut newcon, c.options_opt());
            if err != 0 {
                return Err(ConsoleErr::NoMatch);
            }
            newcon.flags |= CON_ENABLED;
            if i as i32 == reg.preferred_console {
                newcon.flags |= CON_CONSDEV;
            }
            enabled_here = true;
            done = true;
            break;
        }
        let _ = done;
        if enabled_here {
            break;
        }
    }
    if !enabled_here {
        if newcon.flags & CON_ENABLED != 0 {
            // :4134-4136: self-enabled consoles (netconsole,
            // pstore) are accepted without a cmdline match.
        } else {
            // :4140-4145: err ⇒ nbcon_free + goto unlock — NOT
            // registered, silent in C (the vt_console_driver no-op on a
            // console=ttyS0 family; a diverged match chain for the
            // console= target itself).
            return Err(ConsoleErr::NoMatch);
        }
    }
    // 6. bootcon ⇒ clear CON_PRINTBUFFER (:4153-4157): fixture has
    //    no bootcon ⇒ CON_PRINTBUFFER stays.
    // 7. dropped = 0 (:4159); init_seq (:4160): the
    //    CON_PRINTBUFFER|CON_BOOT leg ⇒ syslog_seq (:3963-3968).
    newcon.dropped = 0;
    let init_seq = if newcon.flags & (CON_PRINTBUFFER | CON_BOOT) != 0 {
        reg.syslog_seq
    } else {
        // The `prb_next_seq(prb)` leg: the payload's ring state is
        // not this crate's — the fixture never reaches it (the
        // univ8250 console carries CON_PRINTBUFFER).
        return Err(ConsoleErr::UnpreferredNotModeled);
    };
    // 8. nbcon/legacy seq state (:4162-4173).
    if newcon.flags & CON_NBCON != 0 {
        reg.have_nbcon_console = true; // nbcon_seq_force(newcon, init_seq)
    } else {
        reg.have_legacy_console = true;
    }
    newcon.seq = init_seq;
    if newcon.flags & CON_BOOT != 0 {
        reg.have_boot_console = true;
    }
    // 9. device_lock/unlock (:4181-4183, :4207-4208): single-thread
    //    no-op (recorded).
    // 10. The hlist insertion (:4183-4199).
    if reg.n >= MAX_CONSOLES {
        return Err(ConsoleErr::OutOfSpace);
    }
    if reg.n == 0 {
        newcon.flags |= CON_CONSDEV; // :4183-4186 "always set for the head"
        reg.list[0] = newcon;
        reg.n = 1;
    } else if newcon.flags & CON_CONSDEV != 0 {
        // :4188-4192: clear CONSDEV on the old head, insert new head.
        reg.list[..=reg.n].copy_within(0..reg.n, 1);
        reg.list[1].flags &= !CON_CONSDEV;
        reg.list[0] = newcon;
        reg.n += 1;
    } else {
        // :4193-4195: hlist_add_behind(console_list.first) — insert
        // at position 1.
        if reg.n > 1 {
            reg.list[..=reg.n].copy_within(1..reg.n, 2);
        }
        reg.list[1] = newcon;
        reg.n += 1;
    }
    // 11. console_sysfs_notify (:4211): recorded absent.
    // 12. con_printk "enabled" (:4219) — the event.
    ev(ConsoleEvent::Enabled {
        name: newcon.name,
        index: newcon.index,
    });
    // 13. bootcon de-registration (:4220-4230): dead (no bootcon).
    let _ = bootcon_registered;
    Ok(())
}

/// `console_is_registered` (kernel/printk/printk.c:4247+ — the hlist
/// presence test): the registry entry for `name` (registered
/// consoles only).
pub fn console_find<'a>(reg: &'a ConsoleRegistry, name: &[u8]) -> Option<&'a Console> {
    reg.list[..reg.n].iter().find(|c| c.name == name)
}

/// `console_is_registered`'s boolean used by the payload's
/// `uart_console_registered` gate (serial_core's `port->cons &&
/// !console_is_registered` leg): name present AND enabled.
pub fn console_registered_enabled(reg: &ConsoleRegistry, name: &[u8]) -> bool {
    console_find(reg, name).is_some_and(|c| c.flags & CON_ENABLED != 0)
}
