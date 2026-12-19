// SPDX-License-Identifier: GPL-2.0
//! Ferrinux x86 HPET legs — the `arch/x86/kernel/hpet.c` substrate
//! the F.7c boot slice consumes (pinned v7.3.9): `hpet_enable`
//! (:991-1101, the REAL MMIO init over the ACPI HPET table),
//! `hpet_enable_legacy_int` (:130-137), the counter helpers
//! (`hpet_{stop,start,reset,restart}_counter`, `hpet_cfg_working`
//! :876-887, `hpet_counting` :889-911), the ch0 legacy clockevent
//! (`hpet_clkevt_set_state_{periodic,oneshot,shutdown}` :299-355,
//! `hpet_clkevt_set_next_event` :357-405, `hpet_init_clockevent`
//! :407-428, `hpet_legacy_clockevent_register` :430-471), the
//! `hpet_print_config` register dump (gated by `hpet_verbose`, :143-
//! 184) and the ACPI HPET table decode (`acpi_parse_hpet`,
//! acpi/boot.c:896-907, struct actbl1.h:2121-2128).
//!
//! # Scope at F.7c (docs/design/f7c-first-live-irq-notes.md)
//!
//! Channel allocation is the FIXED static table in the payload (the
//! `kzalloc_objs(*hc, channels)` hpet.c:1044 equivalent — ≤32
//! channels by the `HPET_ID_NUMBER` 5-bit field). NOT ported
//! (tracked, docs/inventory/08): MSI channels, the `/dev/hpet`
//! driver, RTC emulation (`CONFIG_HPET_EMULATE_RTC` channel-mode
//! marking is implemented, its RTC logic is not), hpet suspend/
//! resume, `hpet_reserve_*`, PC10 errata detection (a caller input —
//! see [`EnableInputs::pc10_damaged`]).
//!
//! # Representation deviations (recorded)
//!
//! * `hpet_readl/hpet_writel` (fixmap global `hpet_virt_address`)
//!   and the `udelay(1)`/`rdtsc()` inputs are the explicit
//!   [`HpetAccess`] trait — the same pattern as the verified
//!   `ioapic::IoApicAccess` (host tests run a mock register file;
//!   the payload runs the identity-mapped boot window; the fixmap
//!   indirection itself is a later-era mapping detail, boot direct
//!   mapping of 0xfed00000 is already established by the MB-era
//!   APIC windows).
//! * The `hpet_base`/`hpet_legacy_int_enabled`/`hpet_freq` file
//!   statics are returned/accepted as data ([`HpetInit`],
//!   [`EnableInputs::capable`]) — the payload stores them beside its
//!   channel table.
//! * `pr_warn`/`pr_info` legs surface as [`HpetWarn`] events for the
//!   caller's byte-exact formatter; none fires on the golden family.
#![no_std]

use clocksource::{CONFIG_HZ, NSEC_PER_SEC};

/// The `CONFIG_HPET_EMULATE_RTC` subset (hpet.c:1180-1465) used by
/// the rtc_cmos era (F.14a).
pub mod rtc_emul;

/// `HPET_MMAP_SIZE` (asm/hpet.h:12).
pub const HPET_MMAP_SIZE: u32 = 1024;

/// `HPET_ID` (asm/hpet.h:14).
pub const HPET_ID: u32 = 0x000;
/// `HPET_PERIOD` (asm/hpet.h:15).
pub const HPET_PERIOD: u32 = 0x004;
/// `HPET_CFG` (asm/hpet.h:16).
pub const HPET_CFG: u32 = 0x010;
/// `HPET_STATUS` (asm/hpet.h:17).
pub const HPET_STATUS: u32 = 0x020;
/// `HPET_COUNTER` (asm/hpet.h:18).
pub const HPET_COUNTER: u32 = 0x0f0;
/// `HPET_T1_CFG` / `HPET_T1_CMP` (asm/hpet.h:24-25) — the RTC
/// emulation channel (hpet.c CONFIG_HPET_EMULATE_RTC).
pub const HPET_T1_CFG: u32 = 0x120;
pub const HPET_T1_CMP: u32 = 0x128;

/// `HPET_Tn_CFG(n)` (asm/hpet.h:20).
#[must_use]
pub const fn hpet_tn_cfg(n: usize) -> u32 {
    0x100 + 0x20 * n as u32
}
/// `HPET_Tn_CMP(n)` (asm/hpet.h:21).
#[must_use]
pub const fn hpet_tn_cmp(n: usize) -> u32 {
    0x108 + 0x20 * n as u32
}
/// `HPET_Tn_ROUTE(n)` (asm/hpet.h:22).
#[must_use]
pub const fn hpet_tn_route(n: usize) -> u32 {
    0x110 + 0x20 * n as u32
}

/// `HPET_ID_NUMBER` (asm/hpet.h:39).
pub const HPET_ID_NUMBER: u32 = 0x0000_1f00;
/// `HPET_ID_64BIT` (asm/hpet.h:40).
pub const HPET_ID_64BIT: u32 = 0x0000_2000;
/// `HPET_ID_LEGSUP` (asm/hpet.h:41).
pub const HPET_ID_LEGSUP: u32 = 0x0000_8000;
/// `HPET_ID_NUMBER_SHIFT` (asm/hpet.h:44).
pub const HPET_ID_NUMBER_SHIFT: u32 = 8;

/// `HPET_CFG_ENABLE` (asm/hpet.h:49).
pub const HPET_CFG_ENABLE: u32 = 0x001;
/// `HPET_CFG_LEGACY` (asm/hpet.h:50).
pub const HPET_CFG_LEGACY: u32 = 0x002;

/// `HPET_TN_LEVEL` (asm/hpet.h:57).
pub const HPET_TN_LEVEL: u32 = 0x0002;
/// `HPET_TN_ENABLE` (asm/hpet.h:58).
pub const HPET_TN_ENABLE: u32 = 0x0004;
/// `HPET_TN_PERIODIC` (asm/hpet.h:59).
pub const HPET_TN_PERIODIC: u32 = 0x0008;
/// `HPET_TN_PERIODIC_CAP` (asm/hpet.h:60).
pub const HPET_TN_PERIODIC_CAP: u32 = 0x0010;
/// `HPET_TN_64BIT_CAP` (asm/hpet.h:61).
pub const HPET_TN_64BIT_CAP: u32 = 0x0020;
/// `HPET_TN_SETVAL` (asm/hpet.h:62).
pub const HPET_TN_SETVAL: u32 = 0x0040;
/// `HPET_TN_32BIT` (asm/hpet.h:63).
pub const HPET_TN_32BIT: u32 = 0x0100;
/// `HPET_TN_ROUTE` (asm/hpet.h:64).
pub const HPET_TN_ROUTE: u32 = 0x3e00;
/// `HPET_TN_FSB` (asm/hpet.h:65).
pub const HPET_TN_FSB: u32 = 0x4000;
/// `HPET_TN_FSB_CAP` (asm/hpet.h:66).
pub const HPET_TN_FSB_CAP: u32 = 0x8000;

/// `Tn_INT_ROUTE_CNF_MASK` (include/linux/hpet.h:73).
pub const TN_INT_ROUTE_CNF_MASK: u32 = 0x3e00;
/// `Tn_INT_ROUTE_CNF_SHIFT` (include/linux/hpet.h:74).
pub const TN_INT_ROUTE_CNF_SHIFT: u32 = 9;

/// `HPET_MAX_PERIOD` (asm/hpet.h:69 — `100000000UL` femtoseconds).
pub const HPET_MAX_PERIOD: u64 = 100_000_000;
/// `HPET_MIN_PERIOD` (asm/hpet.h:74 — `100000UL`).
pub const HPET_MIN_PERIOD: u64 = 100_000;
/// `FSEC_PER_SEC` (include/vdso/time64.h:13 —
/// `1000000000000000LL`).
pub const FSEC_PER_SEC: u64 = 1_000_000_000_000_000;

/// `HPET_MIN_CYCLES` (hpet.c:47).
pub const HPET_MIN_CYCLES: u32 = 128;
/// `HPET_MIN_PROG_DELTA` (`HPET_MIN_CYCLES + (HPET_MIN_CYCLES >> 1)`,
/// hpet.c:48) — `192`.
pub const HPET_MIN_PROG_DELTA: u64 = (HPET_MIN_CYCLES + (HPET_MIN_CYCLES >> 1)) as u64;
/// The `max_delta` argument of the legacy clockevent registration
/// (`0x7FFFFFFF`, hpet.c:465).
pub const HPET_LEGACY_MAX_DELTA: u64 = 0x7FFF_FFFF;

/// `-ETIME` (uapi asm-generic/errno.h).
pub const ETIME: i32 = 62;

/// The MMIO + timing substrate (module docs).
pub trait HpetAccess {
    /// `hpet_readl(offset)`.
    fn readl(&mut self, offset: u32) -> u32;
    /// `hpet_writel(value, offset)`.
    fn writel(&mut self, value: u32, offset: u32);
    /// `udelay(us)`.
    fn udelay(&mut self, us: u32);
    /// `rdtsc()`.
    fn rdtsc(&mut self) -> u64;
}

/// `hpet_stop_counter()` (hpet.c:236-242 shape).
pub fn stop_counter<A: HpetAccess + ?Sized>(hpet: &mut A) {
    let mut cfg = hpet.readl(HPET_CFG);
    cfg &= !HPET_CFG_ENABLE;
    hpet.writel(cfg, HPET_CFG);
}

/// `hpet_reset_counter()` (writes 0 to both counter words).
pub fn reset_counter<A: HpetAccess + ?Sized>(hpet: &mut A) {
    hpet.writel(0, HPET_COUNTER);
    hpet.writel(0, HPET_COUNTER + 4);
}

/// `hpet_start_counter()`.
pub fn start_counter<A: HpetAccess + ?Sized>(hpet: &mut A) {
    let mut cfg = hpet.readl(HPET_CFG);
    cfg |= HPET_CFG_ENABLE;
    hpet.writel(cfg, HPET_CFG);
}

/// `hpet_restart_counter()` = stop + reset + start.
pub fn restart_counter<A: HpetAccess + ?Sized>(hpet: &mut A) {
    stop_counter(hpet);
    reset_counter(hpet);
    start_counter(hpet);
}

/// `hpet_enable_legacy_int()` (hpet.c:130-137): `HPET_CFG |=
/// HPET_CFG_LEGACY` — the REAL route-into-8259-pin wiring — plus the
/// `hpet_legacy_int_enabled` state transition (returned for the
/// payload's copy).
pub fn enable_legacy_int<A: HpetAccess + ?Sized>(hpet: &mut A) -> bool {
    let mut cfg = hpet.readl(HPET_CFG);
    cfg |= HPET_CFG_LEGACY;
    hpet.writel(cfg, HPET_CFG);
    true // `hpet_legacy_int_enabled = true`
}

/// `hpet_cfg_working()` (hpet.c:876-887): 1000 config-register reads
/// until one is not all-ones.
pub fn cfg_working<A: HpetAccess + ?Sized>(hpet: &mut A) -> bool {
    for _ in 0..1000 {
        if hpet.readl(HPET_CFG) != 0xFFFF_FFFF {
            return true;
        }
    }
    false
}

/// `hpet_counting()` (hpet.c:889-911): restart the counter, then
/// poll for movement within 200000 TSC cycles.
pub fn counting<A: HpetAccess + ?Sized>(hpet: &mut A) -> bool {
    restart_counter(hpet);

    let t1 = u64::from(hpet.readl(HPET_COUNTER));
    let start = hpet.rdtsc();

    // "We don't know the TSC frequency yet, but waiting for 200000
    // TSC cycles is safe" (:897-900)
    loop {
        if t1 != u64::from(hpet.readl(HPET_COUNTER)) {
            return true;
        }
        let now = hpet.rdtsc();
        if now.wrapping_sub(start) >= 200_000 {
            return false;
        }
    }
}

/// The `struct acpi_table_hpet` decode (actbl1.h:2121-2128 over the
/// 36-byte `acpi_table_header`): `id` @36,
/// `struct acpi_generic_address address` @40 (`space_id` u8 @40,
/// reserved 3 bytes, `u64 address` @44), `sequence` @52,
/// `minimum_tick` @53, `flags` @55.
pub struct AcpiHpetTable {
    /// `hpet_tbl->id` (printed by the invalid-base warnings).
    pub id: u32,
    /// `address.space_id` (`ACPI_SPACE_MEM == 0`).
    pub space_id: u8,
    /// `address.address` — `hpet_address` (acpi/boot.c:910).
    pub address: u64,
    /// `sequence` — `hpet_blockid` (acpi/boot.c:911).
    pub sequence: u8,
    /// `minimum_tick`.
    pub minimum_tick: u16,
    /// `flags`.
    pub flags: u8,
}

/// `ACPI_ADR_SPACE_MEMORY` (include/acpi/actypes.h `ACPI_SPACE_MEM`).
pub const ACPI_SPACE_MEM: u8 = 0x00;

impl AcpiHpetTable {
    /// Parse a raw ACPI "HPET" table (the payload's
    /// `acpi_find_table(b"HPET")` bytes). `None` when the table is
    /// shorter than the struct (a malformed-table condition the
    /// payload treats as out-of-model, never a silent pass).
    #[must_use]
    pub fn parse(table: &[u8]) -> Option<Self> {
        if table.len() < 56 {
            return None;
        }
        let u32le = |o: usize| -> u32 {
            u32::from_le_bytes([table[o], table[o + 1], table[o + 2], table[o + 3]])
        };
        let u16le = |o: usize| -> u16 { u16::from_le_bytes([table[o], table[o + 1]]) };
        Some(Self {
            id: u32le(36),
            space_id: table[40],
            address: u64::from_le_bytes(table[44..52].try_into().ok()?),
            sequence: table[52],
            minimum_tick: u16le(53),
            flags: table[55],
        })
    }
}

/// The inputs of `hpet_enable` that live OUTSIDE the MMIO window
/// (module docs: capability = `!boot_hpet_disable && hpet_address`
/// from cmdline + ACPI table; PC10 errata = CPUID/MSR era legs).
pub struct EnableInputs {
    /// `is_hpet_capable()` (hpet.c:129-132).
    pub capable: bool,
    /// `hpet_is_pc10_damaged()` (hpet.c:923-946) — the caller
    /// evaluates the `mwait_pc10_supported()` CPUID leg + the
    /// `MSR_PKG_CST_CONFIG_CONTROL` read; false on the golden
    /// family (the MWAIT PC10 substate leaf is absent).
    pub pc10_damaged: bool,
    /// `hpet_set_mapping()` succeeded (`hpet_virt_address != 0`).
    pub mapped: bool,
}

/// The `hpet_enable` outcome's data (`hpet_base` fields +
/// `hpet_freq`, hpet.c:1023-1080).
#[derive(Clone, Copy, Debug)]
pub struct HpetChannelInfo {
    /// `hc->num`.
    pub num: usize,
    /// `hc->irq` — the sanitized `Tn_INT_ROUTE` field (hpet.c:1063).
    pub irq: u32,
    /// `hc->boot_cfg` — the RAW per-channel config at boot
    /// (hpet.c:1061; gates the PERIODIC capability).
    pub boot_cfg: u32,
}

/// The `hpet_enable` data outcome (the caller stores the channel
/// table; `HPET_MAX_CHANNELS` bounds the fixed array).
#[derive(Clone, Copy, Debug)]
pub struct HpetInit {
    /// `hpet_freq = FSEC_PER_SEC / hpet_period` (hpet.c:1019-1022).
    pub freq: u64,
    /// The raw `HPET_ID` (hpet.c:1027).
    pub id: u32,
    /// `hpet_base.nr_channels` (hpet.c:1032).
    pub nr_channels: usize,
    /// `hpet_base.boot_cfg` (hpet.c:1051).
    pub boot_cfg: u32,
    /// `id & HPET_ID_LEGSUP` (hpet.c:1088) — the legacy clockevent
    /// gate.
    pub legacy: bool,
    /// Per-channel `{ num, irq, boot_cfg }`.
    pub channels: [HpetChannelInfo; HPET_MAX_CHANNELS],
}

/// The maximum channel count (`HPET_ID_NUMBER` 5 bits → up to
/// 32 channels; upstream `kzalloc_objs(*hc, channels)`).
pub const HPET_MAX_CHANNELS: usize = 32;

/// The `hpet_enable` failure legs (each an honest `goto out_nohpet`
/// or early return — the payload's PIT-fallback decision, never a
/// silent success).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HpetFail {
    /// `!is_hpet_capable()` (hpet.c:998-1000).
    NotCapable,
    /// `hpet_is_pc10_damaged()` (hpet.c:1002-1004).
    Pc10Damaged,
    /// `!hpet_virt_address` after mapping (hpet.c:1007-1009).
    NoMapping,
    /// `!hpet_cfg_working()` (hpet.c:1011-1012).
    CfgNotWorking,
    /// `HPET_PERIOD` outside `[HPET_MIN_PERIOD, HPET_MAX_PERIOD]`
    /// (hpet.c:1015-1017).
    BadPeriod,
    /// `CONFIG_HPET_EMULATE_RTC=y && channels < 2` (hpet.c:1038-1040,
    /// pinned config).
    TooFewChannels,
    /// `!hpet_counting()` (hpet.c:1082-1083).
    NotCounting,
}

/// The print legs (caller formats byte-exactly; none fires on the
/// golden family).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HpetWarn {
    /// `hpet_cfg_working`: "Config register invalid. Disabling
    /// HPET\n" (hpet.c:884).
    CfgInvalid,
    /// `hpet_counting`: "Counter not counting. HPET disabled\n"
    /// (hpet.c:909).
    NotCounting,
    /// `hpet_enable`: "Global config: Unknown bits %#x\n"
    /// (hpet.c:1055).
    GlobalUnknownBits(u32),
    /// `hpet_enable`: "Channel #%u config: Unknown bits %#x\n"
    /// (hpet.c:1070).
    ChannelUnknownBits(usize, u32),
    /// `hpet_enable`: "Disabling HPET.\n" (`kzalloc` failed — the
    /// fixed-table representation cannot fail this way; the variant
    /// exists so the payload maps any future allocation failure
    /// honestly.)
    AllocationFailed,
}

/// `hpet_enable` (hpet.c:991-1101) minus the mapping/allocation
/// legs (caller inputs, module docs). The full MMIO sequence:
/// cfg_working → PERIOD sanity + freq → ID + channel count →
/// legacy-channel-count gate → global cfg sanitize WRITE →
/// per-channel cfg sanitize WRITES (boot_cfg capture, route decode)
/// → counting.
pub fn hpet_enable<A: HpetAccess + ?Sized>(
    hpet: &mut A,
    inputs: &EnableInputs,
    emit: &mut dyn FnMut(HpetWarn),
) -> Result<HpetInit, HpetFail> {
    if !inputs.capable {
        return Err(HpetFail::NotCapable);
    }
    if inputs.pc10_damaged {
        return Err(HpetFail::Pc10Damaged);
    }
    if !inputs.mapped {
        return Err(HpetFail::NoMapping);
    }

    if !cfg_working(hpet) {
        emit(HpetWarn::CfgInvalid);
        return Err(HpetFail::CfgNotWorking);
    }

    let hpet_period = u64::from(hpet.readl(HPET_PERIOD));
    if !(HPET_MIN_PERIOD..=HPET_MAX_PERIOD).contains(&hpet_period) {
        return Err(HpetFail::BadPeriod);
    }
    let freq = FSEC_PER_SEC / hpet_period;

    let id = hpet.readl(HPET_ID);

    let channels = ((id & HPET_ID_NUMBER) >> HPET_ID_NUMBER_SHIFT) + 1;

    if channels > HPET_MAX_CHANNELS as u32 {
        return Err(HpetFail::TooFewChannels); // out-of-table (loud)
    }
    let channels = channels as usize;

    // CONFIG_HPET_EMULATE_RTC=y (pinned .config): "The legacy
    // routing mode needs at least two channels" (hpet.c:1034-1040).
    if channels < 2 {
        return Err(HpetFail::TooFewChannels);
    }

    // "Read, store and sanitize the global configuration"
    // (hpet.c:1049-1056): boot_cfg capture, strip ENABLE|LEGACY,
    // WRITE BACK, unknown-bit warning.
    let boot_cfg = hpet.readl(HPET_CFG);
    let cfg = boot_cfg & !(HPET_CFG_ENABLE | HPET_CFG_LEGACY);
    hpet.writel(cfg, HPET_CFG);
    if cfg != 0 {
        emit(HpetWarn::GlobalUnknownBits(cfg));
    }

    // "Read, store and sanitize the per channel configuration"
    // (hpet.c:1058-1072).
    let mut chan_info = [HpetChannelInfo {
        num: 0,
        irq: 0,
        boot_cfg: 0,
    }; HPET_MAX_CHANNELS];
    for (i, info) in chan_info.iter_mut().enumerate().take(channels) {
        let raw = hpet.readl(hpet_tn_cfg(i));
        let irq = (raw & TN_INT_ROUTE_CNF_MASK) >> TN_INT_ROUTE_CNF_SHIFT;
        let mut cfg = raw & !(HPET_TN_ENABLE | HPET_TN_LEVEL | HPET_TN_FSB);
        hpet.writel(cfg, hpet_tn_cfg(i));

        cfg &= !(HPET_TN_PERIODIC
            | HPET_TN_PERIODIC_CAP
            | HPET_TN_64BIT_CAP
            | HPET_TN_32BIT
            | HPET_TN_ROUTE
            | HPET_TN_FSB
            | HPET_TN_FSB_CAP);
        if cfg != 0 {
            emit(HpetWarn::ChannelUnknownBits(i, cfg));
        }
        *info = HpetChannelInfo {
            num: i,
            irq,
            boot_cfg: raw,
        };
    }

    // "Validate that the counter is counting. This needs to be done
    // after sanitizing the config registers" (hpet.c:1075-1083).
    if !counting(hpet) {
        emit(HpetWarn::NotCounting);
        return Err(HpetFail::NotCounting);
    }

    Ok(HpetInit {
        freq,
        id,
        nr_channels: channels,
        boot_cfg,
        legacy: id & HPET_ID_LEGSUP != 0,
        channels: chan_info,
    })
}

/// The `hpet_print_config()` register dump (`hpet_verbose` gate is
/// the caller's; `_hpet_print_config`'s raw reads, hpet.c:143-175).
/// The caller formats the `pr_info` lines byte-exactly.
#[derive(Clone, Copy, Debug)]
pub struct HpetConfigDump {
    /// `ID` register.
    pub id: u32,
    /// `PERIOD` register.
    pub period: u32,
    /// `CFG` register.
    pub cfg: u32,
    /// `STATUS` register.
    pub status: u32,
    /// `COUNTER` low word.
    pub counter_lo: u32,
    /// `COUNTER` high word.
    pub counter_hi: u32,
    /// Per-channel `{ CFG lo, CFG hi, CMP lo, CMP hi, ROUTE lo,
    /// ROUTE hi }` for `nr_channels`.
    pub channels: [(u32, u32, u32, u32, u32, u32); HPET_MAX_CHANNELS],
}

/// Read the `_hpet_print_config` register set.
pub fn config_dump<A: HpetAccess + ?Sized>(hpet: &mut A) -> HpetConfigDump {
    let id = hpet.readl(HPET_ID);
    let period = hpet.readl(HPET_PERIOD);
    let cfg = hpet.readl(HPET_CFG);
    let status = hpet.readl(HPET_STATUS);
    let counter_lo = hpet.readl(HPET_COUNTER);
    let counter_hi = hpet.readl(HPET_COUNTER + 4);
    let channels = ((id & HPET_ID_NUMBER) >> HPET_ID_NUMBER_SHIFT) as usize + 1;
    let channels = channels.min(HPET_MAX_CHANNELS);
    let mut chans = [(0u32, 0u32, 0u32, 0u32, 0u32, 0u32); HPET_MAX_CHANNELS];
    for (i, ch) in chans.iter_mut().enumerate().take(channels) {
        *ch = (
            hpet.readl(hpet_tn_cfg(i)),
            hpet.readl(hpet_tn_cfg(i) + 4),
            hpet.readl(hpet_tn_cmp(i)),
            hpet.readl(hpet_tn_cmp(i) + 4),
            hpet.readl(hpet_tn_route(i)),
            hpet.readl(hpet_tn_route(i) + 4),
        );
    }
    HpetConfigDump {
        id,
        period,
        cfg,
        status,
        counter_lo,
        counter_hi,
        channels: chans,
    }
}

/// `hpet_clkevt_set_state_periodic(evt)` (hpet.c:299-330) — the
/// FULL periodic program: stop counter,
/// `delta = (NSEC_PER_SEC/HZ) * mult >> shift`, read now,
/// `cmp = now + delta`, cfg |= ENABLE|PERIODIC|SETVAL|32BIT WRITE,
/// FIRST CMP WRITE (`cmp`), `udelay(1)`, SECOND CMP WRITE (`delta` —
/// the AMD 81xx period leg), start counter. Returns 0 as upstream
/// (the `hpet_print_config()` inside is the caller's verbose gate).
pub fn clkevt_set_state_periodic<A: HpetAccess + ?Sized>(
    hpet: &mut A,
    channel: usize,
    mult: u32,
    shift: u32,
) -> i32 {
    stop_counter(hpet);
    let mut delta = NSEC_PER_SEC / u64::from(CONFIG_HZ);
    delta *= u64::from(mult);
    delta >>= shift;
    let now = hpet.readl(HPET_COUNTER);
    let cmp = now.wrapping_add(delta as u32);
    let mut cfg = hpet.readl(hpet_tn_cfg(channel));
    cfg |= HPET_TN_ENABLE | HPET_TN_PERIODIC | HPET_TN_SETVAL | HPET_TN_32BIT;
    hpet.writel(cfg, hpet_tn_cfg(channel));
    hpet.writel(cmp, hpet_tn_cmp(channel));
    hpet.udelay(1);
    // "HPET on AMD 81xx needs a second write (with HPET_TN_SETVAL
    // cleared) to T0_CMP to set the period. The HPET_TN_SETVAL bit
    // is automatically cleared after the first write." (:319-324)
    hpet.writel(delta as u32, hpet_tn_cmp(channel));
    start_counter(hpet);
    // hpet_print_config() — the verbose gate is the caller's.
    0
}

/// `hpet_clkevt_set_state_oneshot(evt)` (hpet.c:332-345).
pub fn clkevt_set_state_oneshot<A: HpetAccess + ?Sized>(
    hpet: &mut A,
    channel: usize,
) -> i32 {
    let mut cfg = hpet.readl(hpet_tn_cfg(channel));
    cfg &= !HPET_TN_PERIODIC;
    cfg |= HPET_TN_ENABLE | HPET_TN_32BIT;
    hpet.writel(cfg, hpet_tn_cfg(channel));
    0
}

/// `hpet_clkevt_set_state_shutdown(evt)` (hpet.c:347-356).
pub fn clkevt_set_state_shutdown<A: HpetAccess + ?Sized>(
    hpet: &mut A,
    channel: usize,
) -> i32 {
    let mut cfg = hpet.readl(hpet_tn_cfg(channel));
    cfg &= !HPET_TN_ENABLE;
    hpet.writel(cfg, hpet_tn_cfg(channel));
    0
}

/// `hpet_clkevt_legacy_resume(evt)` (hpet.c:358-363): re-enable the
/// legacy route (PM resume era).
pub fn clkevt_legacy_resume<A: HpetAccess + ?Sized>(hpet: &mut A) -> i32 {
    enable_legacy_int(hpet);
    // hpet_print_config() — caller gate.
    0
}

/// `hpet_clkevt_set_next_event(delta, evt)` (hpet.c:365-405): read
/// the counter, `cnt += delta`, CMP write, then the wrap-aware
/// `-ETIME` decision `res = (s32)(cnt - counter_after) <
/// HPET_MIN_CYCLES`.
pub fn clkevt_set_next_event<A: HpetAccess + ?Sized>(
    hpet: &mut A,
    channel: usize,
    delta: u32,
) -> i32 {
    let mut cnt = hpet.readl(HPET_COUNTER);
    cnt = cnt.wrapping_add(delta);
    hpet.writel(cnt, hpet_tn_cmp(channel));

    // The long disaster comment (:384-398) on comparator-delay
    // chipsets is preserved as the reason for the read-back-based
    // decision below.
    let res = cnt.wrapping_sub(hpet.readl(HPET_COUNTER)) as i32;

    if res < HPET_MIN_CYCLES as i32 {
        -ETIME
    } else {
        0
    }
}

/// `hpet_init_clockevent(hc, rating)` (hpet.c:407-428): rating, irq,
/// name, `cpumask_of(hc->cpu)`, the oneshot callback trio,
/// `features = CLOCK_EVT_FEAT_ONESHOT` plus the `boot_cfg &
/// HPET_TN_PERIODIC` capability leg. The `evt->tick_resume` slot
/// (`hpet_clkevt_legacy_resume`) belongs to the PM-resume era and
/// has no `ClockEventDevice` slot yet (recorded).
#[allow(clippy::too_many_arguments)]
pub fn init_clockevent(
    evt: &mut clockevents::ClockEventDevice,
    rating: i32,
    irq: u32,
    name: &'static [u8],
    cpu: usize,
    boot_cfg: u32,
    backend_idx: usize,
    set_state_periodic: Option<clockevents::CeSetState>,
    set_state_oneshot: Option<clockevents::CeSetState>,
    set_next_event: Option<clockevents::CeSetNextEvent>,
    set_state_shutdown: Option<clockevents::CeSetState>,
) {
    evt.rating = rating;
    evt.irq = irq as i32;
    evt.name = name;
    evt.cpumask = clockevents::cpumask_of(cpu);
    evt.backend_idx = backend_idx;
    evt.set_state_oneshot = set_state_oneshot;
    evt.set_next_event = set_next_event;
    evt.set_state_shutdown = set_state_shutdown;

    evt.features = clockevents::feat::ONESHOT;
    if boot_cfg & HPET_TN_PERIODIC != 0 {
        evt.features |= clockevents::feat::PERIODIC;
        evt.set_state_periodic = set_state_periodic;
    }
}

/// The `hpet_legacy_clockevent_register(hc)` device-shape legs
/// (hpet.c:430-471) on top of `hpet_init_clockevent(hc, 50)`: the
/// "start HPET with the boot CPU's cpumask" setup, then the
/// recorded "Legacy horrors and sins from the past" FORCE leg —
/// "Both Qemu and the failing hardware machine support periodic
/// mode despite the fact that both don't advertise it in the
/// configuration register" (:446-461): `features |=
/// CLOCK_EVT_FEAT_PERIODIC; set_state_periodic = ...`
/// UNCONDITIONALLY. Registration itself
/// (`clockevents_config_and_register(&hc->evt, hpet_freq,
/// HPET_MIN_PROG_DELTA, 0x7FFFFFFF)` :464-465) runs in the clockevents
/// crate at the payload.
#[allow(clippy::too_many_arguments)]
pub fn legacy_clockevent_setup(
    evt: &mut clockevents::ClockEventDevice,
    cpu: usize,
    irq: u32,
    boot_cfg: u32,
    backend_idx: usize,
    set_state_periodic: Option<clockevents::CeSetState>,
    set_state_oneshot: Option<clockevents::CeSetState>,
    set_next_event: Option<clockevents::CeSetNextEvent>,
    set_state_shutdown: Option<clockevents::CeSetState>,
) {
    // strscpy(hc->name, "hpet", …) + hc->cpu = boot_cpu (hpet.c:436-437)
    init_clockevent(
        evt,
        50, // rating (hpet.c:438)
        irq,
        b"hpet",
        cpu,
        boot_cfg,
        backend_idx,
        set_state_periodic,
        set_state_oneshot,
        set_next_event,
        set_state_shutdown,
    );
    evt.features |= clockevents::feat::PERIODIC;
    evt.set_state_periodic = set_state_periodic;
}
