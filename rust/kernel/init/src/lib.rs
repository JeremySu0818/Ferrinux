// SPDX-License-Identifier: GPL-2.0-only
//! F.5 — the initcall engine (`init/main.c` initcall subset +
//! `include/linux/init.h` entry encoding, pinned v7.3.9; all cites
//! line-verified 2026-12-19).
//!
//! Design: docs/design/f5-initcall-notes.md. This crate is the REAL
//! `do_pre_smp_initcalls()` / `do_initcalls()` / `do_initcall_level()` /
//! `do_one_initcall()` walk over a REAL linker-section table: the
//! payload (arch/x86/kernel/kernel-x86-64) provides the
//! `__initcall_start … __initcall_end` symbols in its link.ld (the
//! INIT_CALLS mirror, include/asm-generic/vmlinux.lds.h:945-963),
//! registers functions with the gcc PREL32 section form
//! (`include/linux/init.h:255-261`, `.long fn - .` into
//! `.initcall<id>.init`), and drives this engine at the boot-stream
//! position where the baseline runs `do_basic_setup()`'s
//! `do_initcalls()` (init/main.c:1473).
//!
//! # The PREL32 entry encoding (x86-64, CONFIG_HAVE_ARCH_PREL32_RELOCATIONS)
//!
//! `typedef int initcall_entry_t` (init.h:113); a table cell stores the
//! PC-RELATIVE 32-bit offset `.long stub - .` (:255-261 — the non-LTO
//! gcc path takes `stub == fn`, :246-248, so no stub alias exists);
//! `initcall_from_entry(entry) = offset_to_ptr(entry)` (:115-117) with
//! `offset_to_ptr(off) = (void *)((unsigned long)off + *off)`
//! (compiler.h:261-264) — a modular (wrapping) add of the cell address
//! and its signed word.
//!
//! # Legs modelled live vs. recorded absent (module inventory)
//!
//! LIVE: the table walks (:1437-1438, :1479-1482, :1451-1455);
//! `initcall_blacklisted` (:1261-1287) incl. the `list_empty` fast path
//! BEFORE any symbolization (:1267-1268) and the strcmp membership loop
//! (:1279-1285); the `-EPERM` blacklist return (:1371-1373); the
//! `preempt_count` imbalance leg + `preempt_count_set` restore
//! (:1378-1381); the `irqs_disabled()` → `local_irq_enable()` leg
//! (:1382-1385); the `WARN(msgbuf[0], "initcall %pS returned with
//! %s\n", fn, msgbuf)` CONDITION (:1386 — the console rendering lives
//! with the caller: the engine has no console, and C's own print is
//! silent whenever `msgbuf[0] == 0`); the per-level `parse_args` hook
//! (:1430-1433); `initcall_blacklist`'s comma-split (:1239-1259).
//!
//! RECORDED ABSENT (each documented at its leg):
//! * `do_trace_initcall_start/finish/level` (:1344-1363): no
//!   tracepoint state exists in either build at this pin.
//! * `add_latent_entropy()` (:1391): CONFIG_LATENT_ENTROPY consumer,
//!   random-era obligation.
//! * `kzalloc`+`strcpy` per-level cmdline copy (:1444-1453): Rust
//!   strings are immutable — the payload's scans are read-only, so the
//!   scratch copy has no observable state to preserve.
//! * kallsyms `sprint_symbol_no_offset` + `strreplace(' ','\0')`
//!   (:1271-1277): the payload injects its own name lookup
//!   (`InitcallEnv::name_of`) covering exactly the functions it
//!   registers; a blacklist entry naming an unregistered function can
//!   never match — observationally identical to C, where such a
//!   function is not in any table this boot.
//! * `memblock_alloc` blacklist storage (:1249-1254): the payload
//!   stores entries in a fixed static buffer (capacity-exceeded is a
//!   loud out-of-model exit there, never a silent drop).
//! * `list_for_each_entry` walk ORDER (:1279: most-recently-added
//!   first): membership — the only observable of this loop — is
//!   order-insensitive.

#![no_std]

/// `typedef int (*initcall_t)(void)` (include/linux/init.h:109).
pub type InitcallFn = fn() -> i32;

/// `typedef int initcall_entry_t` (include/linux/init.h:113, the
/// CONFIG_HAVE_ARCH_PREL32_RELOCATIONS branch — x86-64).
pub type InitcallEntry = i32;

/// `-EPERM` (include/uapi/asm-generic/errno.h: EPERM == 1) — the
/// `initcall_blacklisted` hit return (init/main.c:1372).
pub const EPERM: i32 = 1;

/// `initcall_level_names[]` (init/main.c:1410-1419), index-aligned
/// with `initcall_levels[]` (:1395-1406): level 5 is `fs`
/// (`fs_initcall` → `__define_initcall(fn, 5)`, init.h:303).
pub const LEVEL_NAMES: [&str; 8] = [
    "pure", "core", "postcore", "arch", "subsys", "fs", "device", "late",
];

/// `initcall_from_entry(entry)` (init.h:115-117) = `offset_to_ptr`
/// (compiler.h:261-264): the absolute callee address is the cell
/// address plus its SIGNED word, computed modularly
/// (`(unsigned long)off + *off` converts the int through the unsigned
/// type — wrapping on negative offsets).
///
/// # Safety
///
/// `entry` must be a live, 4-byte-aligned cell of an initcall table
/// whose word was produced by `initcall_to_entry` (or the C
/// `.long fn - .` assembler form) for a valid `fn() -> i32`.
pub unsafe fn initcall_from_entry(entry: *const InitcallEntry) -> InitcallFn {
    // SAFETY: caller guarantees the live-cell invariant above; the
    // read is an aligned 4-byte load.
    let off = unsafe { *entry };
    // (unsigned long)off + *off: the int sign-extends into the
    // unsigned width, then adds modularly — exactly this expression.
    let addr = (entry as isize).wrapping_add(off as isize) as usize;
    // SAFETY: the cell encodes a live function pointer (registration
    // invariant); usize and fn-pointer are the same width on every
    // target this crate builds for (x86-64 payload + host tests).
    unsafe { core::mem::transmute::<usize, InitcallFn>(addr) }
}

/// The registration encoding: the word the assembler form
/// `.long fn - .` (init.h:259) leaves in the cell at `cell`. Public so
/// tests and any future host-side table builder share one encoding with
/// [`initcall_from_entry`].
pub fn initcall_to_entry(cell: *const InitcallEntry, f: InitcallFn) -> InitcallEntry {
    ((f as usize).wrapping_sub(cell as usize)) as i32
}

/// The `blacklisted_initcalls` list (init/main.c:1237) as a fixed
/// entry array (the payload's static-buffer substitute for the
/// memblock list — recorded). The C entry strings are NUL-terminated
/// copies (:1251-1253); Rust `&str` carries its own length.
pub struct Blacklist<'a> {
    entries: &'a [&'a str],
}

impl<'a> Blacklist<'a> {
    /// `list_empty(&blacklisted_initcalls)` (the :1267 test).
    pub const EMPTY: Blacklist<'static> = Blacklist { entries: &[] };

    pub fn new(entries: &'a [&'a str]) -> Self {
        Self { entries }
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The `strcmp(fn_name, entry->buf)` membership loop
    /// (initcall_blacklisted :1279-1285). C walks the list
    /// most-recently-added first (:1254 `list_add`); membership, the
    /// loop's only observable, is order-insensitive (recorded).
    pub fn contains(&self, fn_name: &str) -> bool {
        self.entries.contains(&fn_name)
    }

    pub fn entries(&self) -> &[&'a str] {
        self.entries
    }
}

/// The `strsep(&str, ",")` loop of `initcall_blacklist`
/// (init/main.c:1245-1256): splits `input` on commas into `out`,
/// returning the TOTAL token count. Every token is kept, INCLUDING
/// empty ones — the C loop's `if (str_entry)` test is non-NULL, not
/// non-empty (:1247), so `initcall_blacklist=a,` yields the entries
/// `["a", ""]`. When the total exceeds `out.len()` nothing more is
/// stored (the caller detects the overflow from the count and treats
/// it out-of-model — the C list is memblock-backed and unbounded,
/// recorded).
pub fn parse_blacklist_entries<'a>(input: &'a str, out: &mut [&'a str]) -> usize {
    let mut n = 0usize;
    for tok in input.split(',') {
        if n < out.len() {
            out[n] = tok;
        }
        n += 1;
    }
    n
}

/// The environment each `do_one_initcall` leg reaches into: the C
/// globals the boot payload substitutes one by one (design note §3).
pub struct InitcallEnv<'a> {
    /// `blacklisted_initcalls` (:1237).
    pub blacklist: Blacklist<'a>,
    /// The kallsyms substitute for `sprint_symbol_no_offset`
    /// (:1271-1277) and the WARN's `%pS` operand (:1386): maps a
    /// decoded callee to its C function name.
    pub name_of: &'a dyn Fn(InitcallFn) -> Option<&'static str>,
    /// `irqs_disabled()` (:1382) — the caller owns the truth (the
    /// payload reads the live `rflags.IF`).
    pub irqs_enabled: &'a dyn Fn() -> bool,
    /// `local_irq_enable()` (:1384).
    pub local_irq_enable: &'a dyn Fn(),
    /// `preempt_count()` (:1367, :1378). The payload passes a
    /// structural zero (no preemption model at this era — the leg is
    /// present and host-tested, but cannot fire there; recorded).
    pub preempt_count: &'a dyn Fn() -> i32,
    /// `preempt_count_set(count)` (:1380).
    pub preempt_count_set: &'a dyn Fn(i32),
}

/// The outcome of one `do_one_initcall` (:1365-1393), incl. the
/// `msgbuf` imbalance state (:1375-1386).
#[derive(Debug, Clone, Copy)]
pub struct OneReport {
    /// `ret` — the callee's return (C ignores it in the level walk: a
    /// nonzero initcall return prints NOTHING, :1437-1438).
    pub ret: i32,
    /// The `-EPERM` blacklist leg fired (the callee was NOT called).
    pub blacklisted: bool,
    /// The `preempt_count() != count` leg fired (and restored).
    pub preempt_imbalance: bool,
    /// The `irqs_disabled()` leg fired (and `local_irq_enable()` ran).
    pub irq_imbalance: bool,
    /// The `%pS` operand for the WARN line — resolved (the only two C
    /// symbolization sites are `initcall_blacklisted` with a non-empty
    /// list, :1271, and the WARN itself, :1386) so the fast-path
    /// never consults `name_of`.
    pub name: Option<&'static str>,
}

impl OneReport {
    /// The C `msgbuf` content: `sprintf("preemption imbalance ")` then
    /// `strlcat("disabled interrupts ")` (:1379, :1383) — the exact
    /// byte order for the caller's WARN rendering.
    pub fn msgbuf(&self) -> (&'static str, &'static str) {
        (
            if self.preempt_imbalance {
                "preemption imbalance "
            } else {
                ""
            },
            if self.irq_imbalance {
                "disabled interrupts "
            } else {
                ""
            },
        )
    }

    /// `WARN(msgbuf[0], ...)`'s condition (:1386): C prints exactly
    /// when the imbalance message is non-empty.
    pub fn warned(&self) -> bool {
        self.preempt_imbalance || self.irq_imbalance
    }
}

/// `do_one_initcall` (init/main.c:1365-1393). The console side of the
/// WARN (:1386) is rendered by the caller from the report (this crate
/// has no console); `do_trace_initcall_*` (:1375-1377) and
/// `add_latent_entropy()` (:1391) are the recorded-absent legs.
///
/// # Safety
///
/// `entry` must be a live, 4-byte-aligned initcall table cell (the
/// same invariant [`initcall_from_entry`] requires; the `walk` sites
/// derive it from the linker-bounded table slices).
pub unsafe fn do_one_initcall(entry: *const InitcallEntry, env: &InitcallEnv) -> OneReport {
    // SAFETY: the documented cell invariant, upheld by the caller.
    let f = unsafe { initcall_from_entry(entry) };

    // initcall_blacklisted(fn) (:1371-1373 -> :1261-1287): the
    // `list_empty` fast path (:1267-1268) short-circuits BEFORE any
    // symbolization, so `name_of` is consulted exactly at C's
    // sprint_symbol_no_offset sites.
    if !env.blacklist.is_empty() {
        if let Some(n) = (env.name_of)(f) {
            if env.blacklist.contains(n) {
                // pr_debug("initcall %s blacklisted\n") (:1281) is
                // dynamic-debug-off: silent.
                return OneReport {
                    ret: -EPERM,
                    blacklisted: true,
                    preempt_imbalance: false,
                    irq_imbalance: false,
                    name: Some(n),
                };
            }
        }
    }

    let count = (env.preempt_count)();
    // do_trace_initcall_start(fn) (:1376) — recorded absent.
    let ret = f();
    // do_trace_initcall_finish(fn, ret) (:1377) — recorded absent.

    // msgbuf[0] = 0 (:1379 region).
    let mut preempt_imbalance = false;
    if (env.preempt_count)() != count {
        // sprintf(msgbuf, "preemption imbalance "); preempt_count_set(count)
        preempt_imbalance = true;
        (env.preempt_count_set)(count);
    }
    let mut irq_imbalance = false;
    if !(env.irqs_enabled)() {
        // strlcat(msgbuf, "disabled interrupts "); local_irq_enable()
        irq_imbalance = true;
        (env.local_irq_enable)();
    }
    // WARN(msgbuf[0], "initcall %pS returned with %s\n", fn, msgbuf)
    // (:1386): the condition only — resolve %pS through the
    // substitute when (and only when) the print would fire.
    let name = if preempt_imbalance || irq_imbalance {
        (env.name_of)(f)
    } else {
        None
    };
    // add_latent_entropy() (:1391) — recorded absent.
    OneReport {
        ret,
        blacklisted: false,
        preempt_imbalance,
        irq_imbalance,
        name,
    }
}

/// Aggregate of one engine run for the caller's verification gates.
/// (C keeps no aggregate — the caller's own boot-state assertions
/// live in the payload; this is the evidence surface they read.)
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct EngineReport {
    /// Number of callees entered (blacklist skips are NOT calls).
    pub calls: usize,
    /// `-EPERM` blacklist hits.
    pub blacklisted: usize,
    /// Calls that returned nonzero — SILENT in C (:1437-1438), still
    /// an auditable state here.
    pub failed: usize,
    /// `preempt_count` imbalance legs that fired.
    pub preempt_imbalance: usize,
    /// IF-imbalance legs that fired.
    pub irq_imbalance: usize,
}

impl EngineReport {
    /// Fold one call outcome in. Public as the aggregate evidence
    /// surface (the payload's boot gates read the counters the same
    /// way the walk does).
    pub fn absorb(&mut self, r: &OneReport) {
        if !r.blacklisted {
            self.calls += 1;
            if r.ret != 0 {
                self.failed += 1;
            }
        } else {
            self.blacklisted += 1;
        }
        self.preempt_imbalance += r.preempt_imbalance as usize;
        self.irq_imbalance += r.irq_imbalance as usize;
    }
}

/// The table walk shared by every level and the early section:
/// `for (fn = ...; fn < ...; fn++) do_one_initcall(initcall_from_entry(fn))`
/// (:1437-1438, :1481-1482). `on_warn` receives every report whose
/// `warned()` holds (the C WARN :1386 render site); `do_trace_initcall_level`
/// (:1435) is recorded absent.
fn walk(
    table: &[InitcallEntry],
    env: &InitcallEnv,
    on_warn: &dyn Fn(&OneReport),
    report: &mut EngineReport,
) {
    for cell in table {
        // SAFETY: every cell of the table slices is a live, aligned
        // initcall cell — the linker-script (payload) or fixture
        // (host) invariant documented at the entry points.
        let r = unsafe { do_one_initcall(cell as *const InitcallEntry, env) };
        if r.warned() {
            on_warn(&r);
        }
        report.absorb(&r);
    }
}

/// `do_initcall_level(level, command_line)` (:1425-1439). The
/// level-scoped `parse_args` pass (:1430-1433 — `__start___param ..
/// __stop___param` bounded to `level..level`, unknown options ignored)
/// runs FIRST, through the caller's hook (the payload's level-scoped
/// boot-param table is honestly EMPTY for 0..7 at this era — recorded;
/// the hook still fires per level exactly when C's parse_args call
/// runs).
pub fn do_initcall_level(
    level: usize,
    table: &[InitcallEntry],
    env: &InitcallEnv,
    parse_params: &dyn Fn(&'static str),
    on_warn: &dyn Fn(&OneReport),
    report: &mut EngineReport,
) {
    parse_params(LEVEL_NAMES[level]);
    walk(table, env, on_warn, report);
}

/// `do_initcalls()` (:1441-1458): levels 0..ARRAY_SIZE-1 == 0..7 in
/// order, the whole level table set. The C `kzalloc` + per-level
/// `strcpy(command_line, saved_command_line)` scratch ("Parser modifies
/// command_line", :1444-1453) has no Rust analogue — recorded absent.
pub fn do_initcalls(
    levels: &[&[InitcallEntry]; 8],
    env: &InitcallEnv,
    parse_params: &dyn Fn(&'static str),
    on_warn: &dyn Fn(&OneReport),
) -> EngineReport {
    let mut report = EngineReport::default();
    for (level, table) in levels.iter().enumerate() {
        do_initcall_level(level, table, env, parse_params, on_warn, &mut report);
    }
    report
}

/// `do_pre_smp_initcalls()` (:1476-1483): walks the EARLY section —
/// `__initcall_start .. __initcall0_start` — NOT level 0 (a common
/// misreading; the `early_initcall` id, init.h:284, lands the cells
/// there). Called by the caller before its smp_init-era work
/// (kernel_init_freeable :1677).
pub fn do_pre_smp_initcalls(
    early: &[InitcallEntry],
    env: &InitcallEnv,
    on_warn: &dyn Fn(&OneReport),
) -> EngineReport {
    let mut report = EngineReport::default();
    walk(early, env, on_warn, &mut report);
    report
}

/// The `console_init()` CON_INITCALL walk
/// (kernel/printk/printk.c:4412-4438): the
/// `__con_initcall_start .. __con_initcall_end` section with its OWN
/// loop — `trace_initcall_level("console")` then
/// `while (ce < end) { trace_start; ret = call(); trace_finish; }`.
/// This is the one initcall-like walk that BYPASSES
/// `do_one_initcall` (no blacklist test, no preempt/irq imbalance
/// WARNs) — reproduced faithfully as DIRECT calls. The tracepoints
/// are recorded absent (as engine-wide). The `n_tty_init()` leg and
/// the CONFIG_NULL_TTY leg live in the CALLER (the payload's
/// console-era orchestration).
pub fn do_console_initcalls(section: &[InitcallEntry]) -> ConsoleWalkReport {
    let mut report = ConsoleWalkReport::default();
    for cell in section {
        // SAFETY: the live-cell invariant of the caller's section
        // (the payload's `.con_initcall.init` block), as at every
        // `initcall_from_entry` site in this crate.
        let f = unsafe { initcall_from_entry(cell as *const InitcallEntry) };
        // do_trace_initcall_start/finish (:4432-4435) — recorded
        // absent.
        let ret = f();
        if report.n < report.rets.len() {
            report.rets[report.n] = ret;
        }
        report.n += 1;
    }
    report
}

/// The per-section returns of [`do_console_initcalls`] (C keeps only
/// the local `ret`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct ConsoleWalkReport {
    pub n: usize,
    pub rets: [i32; 8],
}
