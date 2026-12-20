//! Tail-initcall registration subset — the late_initcall
//! prints that close the boot-log window (golden L366-L380,
//! pinned v7.3.9):
//!
//! - `print_ipi_mode` (arch/x86/kernel/apic/ipi.c:26):
//!   `IPI shorthand broadcast: %s` (enabled unless the
//!   `no_ipi_broadcast=` early param set it).
//! - `__set_sched_clock_stable` (kernel/sched/clock.c:136):
//!   `sched_clock: Marking stable (%lld, %lld)->(%lld, %lld)`
//!   with the tick_gtod/__gtod_offset -> tick_raw/
//!   __sched_clock_offset transition. The values are TSC
//!   measurements (permitted-drift class).
//! - `taskstats_init` (kernel/taskstats.c:697):
//!   `registered taskstats version 1` (TASKSTATS_GENL_VERSION).
//! - `load_system_certificate_list` (certs/system_keyring.c:284):
//!   `Loading compiled-in X.509 certificates` (the system list
//!   load; the Loaded prints come from the regdb loader below).
//! - `dump_demotion_targets` (mm/memory-tiers.c:412): single
//!   node, no demotion tier → `Demotion targets for Node 0:
//!   null`.
//! - `early_resume_init` + `late_resume_init`
//!   (drivers/base/power/trace.c:279/286): the RTC read
//!   (`RTC time: %ptRt, date: %ptRd`) and the magic-number hash
//!   (`USERHASH` 16 / `FILEHASH` 997 / `DEVHASH` 1009).
//! - `netconsole_init` (drivers/net/netconsole.c:2768):
//!   `network logging started`.
//! - `reg_init` (net/wireless/reg.c:749): the regulatory
//!   database Loading print + the two shipped regdb cert prints
//!   + the failed `regulatory.db` firmware load print.
//! - `check_stack_usage` (kernel/exit.c:867) + `snd_last_device_init`
//!   (sound/last.c) + the firmware-loader failure print
//!   (drivers/base/firmware_loader/main.c:895).
//!
//! Scope: registration state + print rendering. The
//! timekeeping/sched-clock internals, the cert parsing, the
//! firmware load machinery and the demotion-tier engine are
//! out of scope (the prints re-earn from the registration
//! state transitions).

#![no_std]

/// `TASKSTATS_GENL_VERSION` (include/uapi/linux/taskstats.h).
pub const TASKSTATS_GENL_VERSION: u32 = 1;
/// `USERHASH` (drivers/base/power/trace.c:75).
pub const USERHASH: u32 = 16;
/// `FILEHASH` (drivers/base/power/trace.c:76).
pub const FILEHASH: u32 = 997;
/// `DEVHASH` (drivers/base/power/trace.c:77).
pub const DEVHASH: u32 = 1009;

/// `print_ipi_mode` (arch/x86/kernel/apic/ipi.c:26):
/// `str_disabled_enabled(apic_ipi_shorthand_off)`.
pub fn ipi_shorthand_line(no_ipi_broadcast: bool) -> &'static str {
    if no_ipi_broadcast {
        "IPI shorthand broadcast: disabled"
    } else {
        "IPI shorthand broadcast: enabled"
    }
}

/// `__set_sched_clock_stable` (kernel/sched/clock.c:133-137):
/// `__sched_clock_offset = (tick_gtod + __gtod_offset) -
/// tick_raw`, then the print. Returns the rendered line and
/// the new offset.
pub fn sched_clock_marking_stable(
    tick_gtod: i64,
    gtod_offset: i64,
    tick_raw: i64,
) -> (i64, [u8; 128], usize) {
    let offset = tick_gtod.wrapping_add(gtod_offset).wrapping_sub(tick_raw);
    let mut b = [0u8; 128];
    let mut n = 0usize;
    let put = |buf: &mut [u8; 128], n: &mut usize, bytes: &[u8]| {
        buf[*n..*n + bytes.len()].copy_from_slice(bytes);
        *n += bytes.len();
    };
    put(&mut b, &mut n, b"sched_clock: Marking stable (");
    put_dec(&mut b, &mut n, tick_gtod);
    put(&mut b, &mut n, b", ");
    put_dec(&mut b, &mut n, gtod_offset);
    put(&mut b, &mut n, b")->(");
    put_dec(&mut b, &mut n, tick_raw);
    put(&mut b, &mut n, b", ");
    put_dec(&mut b, &mut n, offset);
    put(&mut b, &mut n, b")");
    (offset, b, n)
}

fn put_dec(buf: &mut [u8; 128], n: &mut usize, v: i64) {
    let mut digits = [0u8; 20];
    let mut nd = 0usize;
    let mut x = v.unsigned_abs();
    loop {
        digits[nd] = b'0' + (x % 10) as u8;
        x /= 10;
        nd += 1;
        if x == 0 {
            break;
        }
    }
    if v < 0 {
        buf[*n] = b'-';
        *n += 1;
    }
    for d in digits[..nd].iter().rev() {
        buf[*n] = *d;
        *n += 1;
    }
}

/// The `taskstats` genl family (kernel/taskstats.c:666):
/// name `TASKSTATS`, version `TASKSTATS_GENL_VERSION` (1),
/// ops `TASKSTATS_CMD_GET` (1) + `CGROUPSTATS_CMD_GET` (2),
/// both `GENL_ADMIN_PERM | GENL_CMD_CAP_DO` with
/// `GENL_DONT_VALIDATE_STRICT | GENL_DONT_VALIDATE_DUMP`,
/// `resv_start_op = CGROUPSTATS_CMD_GET + 1`, `netnsok`.
pub const fn taskstats_family() -> net_core::genetlink::GenlFamily {
    use net_core::genetlink::{
        GenlFamily, GenlOp, GENL_ADMIN_PERM, GENL_CMD_CAP_DO, GENL_DONT_VALIDATE_DUMP,
        GENL_DONT_VALIDATE_STRICT,
    };
    let mut fam = GenlFamily::empty();
    let name = b"TASKSTATS";
    let mut i = 0;
    while i < name.len() {
        fam.name[i] = name[i];
        i += 1;
    }
    fam.name_len = name.len();
    fam.version = TASKSTATS_GENL_VERSION;
    fam.resv_start_op = 3;
    fam.netnsok = true;
    fam.ops[0] = GenlOp::new(
        1,
        GENL_ADMIN_PERM | GENL_CMD_CAP_DO,
        GENL_DONT_VALIDATE_STRICT | GENL_DONT_VALIDATE_DUMP,
        true,
        false,
    );
    fam.ops[1] = GenlOp::new(
        2,
        GENL_ADMIN_PERM | GENL_CMD_CAP_DO,
        GENL_DONT_VALIDATE_STRICT | GENL_DONT_VALIDATE_DUMP,
        true,
        false,
    );
    fam.n_ops = 2;
    fam
}

/// `taskstats_init` (kernel/taskstats.c:688): register the
/// family in the live genl registry and print only on
/// success (`family_registered = 1` is the assigned id).
pub fn taskstats_init(
    reg: &mut net_core::genetlink::GenlRegistry,
    family: &mut net_core::genetlink::GenlFamily,
) -> Option<&'static str> {
    if family.id >= 0 {
        return None;
    }
    match reg.genl_register_family(family) {
        Ok(_) => Some("registered taskstats version 1"),
        Err(_) => None,
    }
}

/// `load_system_certificate_list` (certs/system_keyring.c:284):
/// the system list Loading print (the system list load; the
/// Loaded prints come from the regdb loader).
pub fn certs_init(state: &mut CertsState) -> Option<&'static str> {
    if state.loaded {
        return None;
    }
    state.loaded = true;
    Some("Loading compiled-in X.509 certificates")
}

/// `dump_demotion_targets` (mm/memory-tiers.c:412): a single
/// node with no memory tier → `null` for Node 0.
pub fn demotion_targets_line(numa_nodes: usize) -> Option<&'static str> {
    if numa_nodes != 1 {
        return None;
    }
    Some("Demotion targets for Node 0: null")
}

/// `read_magic_time` (drivers/base/power/trace.c:226-249): the
/// RTC-derived hash value (tm_year ≤100 fold, months ×100,
/// days ×1200, hours ×33600, 3-minute intervals ×806400).
/// `tm_mon` is 0-based (mc146818_get_time's `tm_mon--`).
pub fn read_magic_time(tm_year: i32, tm_mon: i32, tm_mday: i32, tm_hour: i32, tm_min: i32) -> u32 {
    let mut val = tm_year as u32;
    if val > 100 {
        val -= 100;
    }
    val += (tm_mon as u32) * 100;
    val += ((tm_mday - 1) as u32) * 100 * 12;
    val += (tm_hour as u32) * 100 * 12 * 28;
    val += ((tm_min / 3) as u32) * 100 * 12 * 28 * 24;
    val
}

/// `late_resume_init` (drivers/base/power/trace.c:286-303):
/// `  Magic number: %d:%d:%d` from user/file/dev (the `PM:`
/// pr_fmt prefix is added by the payload's record).
pub fn magic_number_line(hash_value: u32) -> ([u8; 128], usize) {
    let user = hash_value % USERHASH;
    let mut v = hash_value / USERHASH;
    let file = v % FILEHASH;
    v /= FILEHASH;
    let dev = v; // % DEVHASH is a no-op for this range
    let mut b = [0u8; 128];
    let mut n = 0usize;
    b[..2].copy_from_slice(b"  ");
    n += 2;
    b[n..n + 14].copy_from_slice(b"Magic number: ");
    n += 14;
    put_dec(&mut b, &mut n, user as i64);
    b[n] = b':';
    n += 1;
    put_dec(&mut b, &mut n, file as i64);
    b[n] = b':';
    n += 1;
    put_dec(&mut b, &mut n, dev as i64);
    (b, n)
}

/// `PM: RTC time: %ptRt, date: %ptRd` (drivers/base/power/
/// trace.c:239, `read_magic_time`'s print).
pub fn rtc_time_line(
    tm_year: i32,
    tm_mon: i32,
    tm_mday: i32,
    tm_hour: i32,
    tm_min: i32,
    tm_sec: i32,
) -> ([u8; 128], usize) {
    let mut b = [0u8; 128];
    let mut n = 0usize;
    b[..4].copy_from_slice(b"RTC ");
    n += 4;
    b[n..n + 6].copy_from_slice(b"time: ");
    n += 6;
    put_pad2(&mut b, &mut n, tm_hour);
    b[n] = b':';
    n += 1;
    put_pad2(&mut b, &mut n, tm_min);
    b[n] = b':';
    n += 1;
    put_pad2(&mut b, &mut n, tm_sec);
    b[n..n + 8].copy_from_slice(b", date: ");
    n += 8;
    put_dec(&mut b, &mut n, (tm_year + 1900) as i64);
    b[n] = b'-';
    n += 1;
    put_pad2(&mut b, &mut n, tm_mon + 1);
    b[n] = b'-';
    n += 1;
    put_pad2(&mut b, &mut n, tm_mday);
    (b, n)
}

fn put_pad2(buf: &mut [u8; 128], n: &mut usize, v: i32) {
    let v = v.rem_euclid(100);
    buf[*n] = b'0' + (v / 10) as u8;
    *n += 1;
    buf[*n] = b'0' + (v % 10) as u8;
    *n += 1;
}

/// `netconsole_init` (drivers/net/netconsole.c:2768, pr_fmt
/// "netconsole: "): `network logging started`.
pub fn netconsole_init(state: &mut NetconsoleState) -> Option<&'static str> {
    if state.started {
        return None;
    }
    state.started = true;
    Some("netconsole: network logging started")
}

/// `reg_init` (net/wireless/reg.c:749): the regulatory
/// database Loading print + the two shipped regdb cert prints
/// (the reference build's compiled-in certs: sforshee + wens).
/// The failed `regulatory.db` firmware load print comes from
/// the later `reg_load` (F.26b).
pub fn cfg80211_reg_init(state: &mut Cfg80211State) -> Option<[&'static str; 3]> {
    if state.initialized {
        return None;
    }
    state.initialized = true;
    Some([
        "cfg80211: Loading compiled-in X.509 certificates for regulatory database",
        "Loaded X.509 cert 'sforshee: 00b28ddf47aef9cea7'",
        "Loaded X.509 cert 'wens: 61c038651aabdcf94bd0ac7ff06c7248db18c600'",
    ])
}

/// `reg_load` (net/wireless/reg.c:1003): the failed
/// `regulatory.db` firmware load print (the fixture has no
/// regulatory.db in its initramfs).
pub fn cfg80211_reg_load_failed() -> &'static str {
    "cfg80211: failed to load regulatory.db"
}

/// `check_stack_usage` (kernel/exit.c:867, CONFIG_DEBUG_STACK_USAGE):
/// the low-water stack report. The golden's kworker/u16:1 (89)
/// with 15128 bytes left is a runtime measurement (the first
/// kworker to exit with the lowest free stack); pinned as a
/// measurement class (like the sched_clock stamps).
pub fn check_stack_usage_line(comm: &str, pid: u32, free_bytes: u64) -> ([u8; 128], usize) {
    let mut b = [0u8; 128];
    let mut n = 0usize;
    b[..comm.len()].copy_from_slice(comm.as_bytes());
    n += comm.len();
    b[n..n + 2].copy_from_slice(b" (");
    n += 2;
    put_dec(&mut b, &mut n, pid as i64);
    b[n..n + 29].copy_from_slice(b") used greatest stack depth: ");
    n += 29;
    put_dec(&mut b, &mut n, free_bytes as i64);
    b[n..n + 11].copy_from_slice(b" bytes left");
    n += 11;
    (b, n)
}

/// `snd_last_device_init` (sound/last.c:15-25): the ALSA device
/// list print. With no soundcards registered, the second line
/// is `  No soundcards found.`.
pub fn alsa_device_list_lines() -> [&'static str; 2] {
    ["ALSA device list:", "  No soundcards found."]
}

/// `request_firmware` failure print (drivers/base/firmware_loader/
/// main.c:895): `Direct firmware load for %s failed with error
/// %d` — the regulatory.db request finds no firmware on this
/// fixture (error -2, ENOENT). The `faux_driver regulatory:`
/// prefix is the dev_warn device name.
pub fn firmware_load_failed_line(name: &str, err: i32) -> ([u8; 128], usize) {
    let mut b = [0u8; 128];
    let mut n = 0usize;
    b[..24].copy_from_slice(b"faux_driver regulatory: ");
    n += 24;
    b[n..n + 25].copy_from_slice(b"Direct firmware load for ");
    n += 25;
    b[n..n + name.len()].copy_from_slice(name.as_bytes());
    n += name.len();
    b[n..n + 19].copy_from_slice(b" failed with error ");
    n += 19;
    put_dec(&mut b, &mut n, err as i64);
    (b, n)
}

#[derive(Clone, Copy, Debug, Default)]
pub struct CertsState {
    pub loaded: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct NetconsoleState {
    pub started: bool,
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Cfg80211State {
    pub initialized: bool,
}
