// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
//! F.6b — the x86 TSC era (`arch/x86/kernel/tsc.c` + `tsc_msr.c`).
//!
//! Frozen v7.3.9 `d88db0afbbce` — all cites line-verified 2026-12-19.
//! The boot-visible chain:
//!
//! - `tsc_early_init` (:1503-1516, called DIRECTLY from setup_arch
//!   :1021 — the golden L31-32 era position between the DMI prints
//!   and the first `last_pfn =` print): the TSC feature gate, the
//!   UV/SNP skips, `determine_cpu_tsc_frequencies(true)` and
//!   `tsc_enable_sched_clock`.
//! - `determine_cpu_tsc_frequencies` (:1442-1490): `cpu_khz =
//!   native_calibrate_cpu_early()` (:899-911 — `cpu_khz_from_cpuid`
//!   CPUID 0x16 Intel-only (:726-742), `cpu_khz_from_msr` the 7-entry
//!   Atom VFM table (tsc_msr.c:154-160, matched BEFORE any RDMSR),
//!   `quick_pit_calibrate` LIVE), the `tsc_early_khz` early_param
//!   leg, `tsc_khz = native_calibrate_tsc()` (CPUID 0x15
//!   crystal-ratio, Intel-only, :649-724), the sanity block
//!   (`tsc_khz==0 → tsc_khz = cpu_khz; abs diff > 10% → cpu = tsc`)
//!   and the `pr_info("Detected %lu.%03lu MHz processor")` print;
//!   the `cpu_khz != tsc_khz` second print (:1476-1479) carries NO
//!   trailing newline (a frozen-C oddity; unreachable when the two
//!   calibrators agree — the payload gates it).
//! - `quick_pit_calibrate` (:556-647): the full PIT channel-2
//!   protocol (gate high/speaker off `0x61`, counter 2 mode 0 binary
//!   `0x43 <- 0xb0`, preload 0xFFFF on `0x42`, `pit_verify_msb`/
//!   `pit_expect_msb` (:521-546, the 50000-read bound, `count > 5`),
//!   the fail-fast extrapolation `i == 1 && d1+d2 >= (delta *
//!   MAX_QUICK_PIT_ITERATIONS) >> 11`, the 500 ppm quality gate
//!   `d1+d2 >= delta >> 11` continue, the `pit_verify_msb(0xfe - i)`
//!   serialization recheck, `delta *= PIT_TICK_RATE; do_div(delta,
//!   i*256*1000)`) + the success print `"Fast TSC calibration using
//!   PIT"` / failure `"Fast TSC calibration failed"`.
//!   `MAX_QUICK_PIT_ITERATIONS = 50 * 1193182 / 1000 / 256 = 233`
//!   (:553-554).
//! - `tsc_init` (:1518-…): `lpj_fine = get_loops_per_jiffy()` (:1486:
//!   `tsc_khz * 1000 / HZ`), `check_system_tsc_reliable` (:1218-1248
//!   — the TSC_RELIABLE feature, the constant+nonstop+tsc_adjust+
//!   packages≤4 watchdog-disable condition), `unsynchronized_tsc`
//!   (:1254-1282 — the clustered-box/CONSTANT_TSC/reliable/
//!   non-Intel-multi-package decision table), then
//!   `clocksource_register_khz(&clocksource_tsc_early, tsc_khz)`
//!   (:1560 → `__clocksource_register_scale(cs, 1000, khz)`,
//!   include/linux/clocksource.h:281-284) — the golden L127 line.
//! - `calibrate_delay` (init/calibrate.c:278-322): the `lpj_fine`
//!   "skipped" leg + the `pr_cont("%lu.%02lu BogoMIPS (lpj=%lu)")`
//!   tail (bogo = `lpj/(500000/HZ)`, frac = `(lpj/(5000/HZ)) % 100`).
//! - `clocksource_tsc_early` (:1155-1168): rating 299, mask 64,
//!   IS_CONTINUOUS | MUST_VERIFY, vdso TSC, the enable/resume/
//!   mark_unstable/tick_stable legs (runtime — the F.6c era).
//!
//! Slice model (docs/inventory/08 F.6): the matrix/QEMU environment
//! is the qemu64 (AuthenticAMD) VM — the golden capture model — where
//! BOTH Intel CPUID legs return 0 (vendor gate) and the Atom MSR
//! table never matches, so the LIVE PIT calibration produces the
//! frequency (the golden's own proof that this leg succeeds in this
//! VM family). The `tsc=`/`tsc_early_khz=`/`lpj=` cmdline legs are
//! payload sentinels (B-F6B-1).

use clocksource::framework::{
    Clocksource, CsName, CLOCK_SOURCE_IS_CONTINUOUS,
    CLOCK_SOURCE_MUST_VERIFY,
};

/// `PIT_TICK_RATE` (asm/i8254.h — 1193182 Hz).
pub const PIT_TICK_RATE: u64 = 1_193_182;

/// `CONFIG_HZ` (pinned reference .config).
pub const CONFIG_HZ: u64 = 1000;

/// `KHZ` (math64.h — 1000).
pub const KHZ: u64 = 1000;

/// `CPUID_LEAF_TSC` / `CPUID_LEAF_FREQ` (asm/cpuid/types.h:31-32).
pub const CPUID_LEAF_TSC: u32 = 0x15;
pub const CPUID_LEAF_FREQ: u32 = 0x16;

/// The PIT ports of the quick calibration (asm/time.h: PIT2_PORT
/// 0x42, PIT_MODE 0x43, the speaker/gate port 0x61 — the C's literal
/// 0x61/0x42/0x43 uses in quick_pit_calibrate).
pub const PIT2_PORT: u16 = 0x42;
pub const PIT_MODE_PORT: u16 = 0x43;
pub const PIT_GATE_PORT: u16 = 0x61;

/// `MAX_QUICK_PIT_ITERATIONS` (:553-554): 50 * 1193182 / 1000 / 256.
pub const MAX_QUICK_PIT_ITERATIONS: u64 = 50 * PIT_TICK_RATE / 1000 / 256;

/// The CPUID feature bits this era reads (cpufeatures.h words:
/// word 0 = CPUID 1.EDX, word 3 = CPUID 0x80000007.EDX, word 9 =
/// CPUID 7.0.EBX).
pub const FEAT_TSC: u32 = 1 << 4; // X86_FEATURE_TSC (0*32+4)
pub const FEAT_CONSTANT_TSC: u32 = 1 << 8; // 3*32+8 (0x80000007.EDX)
pub const FEAT_NONSTOP_TSC: u32 = 1 << 24; // 3*32+24
pub const FEAT_TSC_RELIABLE: u32 = 1 << 23; // 3*32+23
pub const FEAT_TSC_KNOWN_FREQ: u32 = 1 << 31; // 3*32+31
pub const FEAT_TSC_ADJUST: u32 = 1 << 1; // 9*32+1 (CPUID 7.0.EBX)

/// The era's I/O provider (port I/O + the raw `get_cycles()` leg —
/// the C's `local_irq_save` context is inherent: this era runs at
/// early-boot interrupts-off in the payload).
pub trait PitAccess {
    fn inb(&mut self, port: u16) -> u8;
    fn outb(&mut self, port: u16, val: u8);
    /// `get_cycles()` (the TSC read of the calibration loop).
    fn tsc(&mut self) -> u64;
}

/// The `quick_pit_calibrate()` outcome (khz on success; the two
/// print events ride with it).
pub enum QuickPit {
    /// success: the frequency + the `"Fast TSC calibration using
    /// PIT"` print.
    Calibrated(u64),
    /// the `"Fast TSC calibration failed"` print (or the
    /// `!has_legacy_pic()` silent bail — modeled by the caller).
    Failed,
}

/// `pit_verify_msb` (:521-525) + `pit_expect_msb` (:528-546) +
/// `quick_pit_calibrate` (:556-647) — the full frozen protocol.
pub fn quick_pit_calibrate<P: PitAccess>(io: &mut P) -> QuickPit {
    // C: `if (!has_legacy_pic()) return 0;` — the q35 PIC is live
    // (the payload gates the clustered/absent-PIC legs).

    // Set the Gate high, disable speaker (:566).
    let v = io.inb(PIT_GATE_PORT);
    io.outb(PIT_GATE_PORT, (v & !0x02) | 0x01);
    // Counter 2, mode 0 (one-shot), binary count (:575).
    io.outb(PIT_MODE_PORT, 0xb0);
    // Start at 0xffff (:578-579).
    io.outb(PIT2_PORT, 0xff);
    io.outb(PIT2_PORT, 0xff);

    // The PIT starts counting at the next edge — the one-shot delay
    // read (:586).
    pit_verify_msb(io, 0);

    let (tsc, d1) = match pit_expect_msb(io, 0xff) {
        Some(v) => v,
        None => return QuickPit::Failed,
    };
    let mut i: u64 = 1;
    while i <= MAX_QUICK_PIT_ITERATIONS {
        let (delta, d2) = match pit_expect_msb(io, (0xff - i) as u8) {
            Some(v) => v,
            None => break,
        };
        let delta = delta - tsc;

        // Extrapolate the error and fail fast (:596-600).
        if i == 1
            && d1 + d2 >= (delta * MAX_QUICK_PIT_ITERATIONS) >> 11
        {
            return QuickPit::Failed;
        }
        // Iterate until the error is below 500 ppm (:604-606).
        if d1 + d2 >= delta >> 11 {
            i += 1;
            continue;
        }
        // Serialization recheck (:613-616).
        if !pit_verify_msb(io, (0xfe - i) as u8) {
            break;
        }
        // success: kHz = ((t2 - t1) * PIT_TICK_RATE) / (i*256*1000)
        // (:637-639).
        let mut khz = delta * PIT_TICK_RATE;
        khz /= i * 256 * 1000;
        return QuickPit::Calibrated(khz);
    }
    QuickPit::Failed
}

/// `pit_verify_msb` (:521-525): discard LSB, compare MSB.
fn pit_verify_msb<P: PitAccess>(io: &mut P, val: u8) -> bool {
    io.inb(PIT2_PORT); // Ignore LSB
    io.inb(PIT2_PORT) == val
}

/// `pit_expect_msb` (:528-546): spin until the MSB leaves `val`;
/// returns (`tsc_at_transition`, the last single-read `delta`). The
/// `count > 5` requirement (:545) — `None` is C's `0` return.
fn pit_expect_msb<P: PitAccess>(
    io: &mut P,
    val: u8,
) -> Option<(u64, u64)> {
    let mut tsc = 0u64;
    let mut prev_tsc = 0u64;
    let mut count = 0u32;
    while count < 50000 {
        if !pit_verify_msb(io, val) {
            break;
        }
        prev_tsc = tsc;
        tsc = io.tsc();
        count += 1;
    }
    let delta = io.tsc() - prev_tsc;
    if count > 5 {
        Some((tsc, delta))
    } else {
        None
    }
}

/// `cpu_khz_from_cpuid` (tsc.c:726-742): Intel-only, leaf 0x16
/// model-base MHz. Inputs: the LIVE vendor/level/leaf values.
pub fn cpu_khz_from_cpuid(
    vendor_is_intel: bool,
    cpuid_level: u32,
    leaf16_eax: u32,
) -> u64 {
    if !vendor_is_intel || cpuid_level < CPUID_LEAF_FREQ {
        return 0;
    }
    (leaf16_eax as u64) * 1000
}

/// The `tsc_msr_cpu_ids` table (tsc_msr.c:154-160 — the seven Intel
/// Atom VFMs; VFM = vendor(8)<<16 | family(8)<<8 | model(8) with
/// X86_VENDOR_INTEL = 0, family/models from asm/intel-family.h:
/// 168-177). A MATCH is out of model for this slice (the RDMSR
/// legs): the payload sentinel-gates it. The boot VM is qemu64
/// (AuthenticAMD) — never a match.
pub fn tsc_msr_vfm_match(vfm: u32) -> bool {
    const ATOMS: [u32; 7] = [
        0x00_06_27, // INTEL_ATOM_SALTWELL_MID    IFM(6, 0x27)
        0x00_06_35, // INTEL_ATOM_SALTWELL_TABLET IFM(6, 0x35)
        0x00_06_37, // INTEL_ATOM_SILVERMONT      IFM(6, 0x37)
        0x00_06_4a, // INTEL_ATOM_SILVERMONT_MID  IFM(6, 0x4A)
        0x00_06_4c, // INTEL_ATOM_AIRMONT         IFM(6, 0x4C)
        0x00_06_5a, // INTEL_ATOM_SILVERMONT_MID2 IFM(6, 0x5A)
        0x00_06_75, // INTEL_ATOM_AIRMONT_NP      IFM(6, 0x75)
    ];
    ATOMS.contains(&vfm)
}

/// `INTEL_ATOM_GOLDMONT_D` (intel-family.h:180, IFM(6, 0x5F)) — the
/// Denverton VFM for the `native_calibrate_tsc` crystal pin.
pub const VFM_INTEL_ATOM_GOLDMONT_D: u32 = 0x00_06_5f;

/// `INTEL_ATOM_GOLDMONT` (intel-family.h:179, IFM(6, 0x5C)) — the
/// Apollo Lake VFM for the TSC_RELIABLE-marking leg (:705-707,
/// print-inert here).
pub const VFM_INTEL_ATOM_GOLDMONT: u32 = 0x00_06_5c;

/// The leaf-0x15 inputs of `native_calibrate_tsc` (:649-724) —
/// (eax_denominator, ebx_numerator, ecx_crystal_hz) plus the leaf
/// 0x16 base MHz for the SKL/KBL derivation, and the
/// INTEL_ATOM_GOLDMONT_D (Denverton) pin.
pub fn native_calibrate_tsc(
    vendor_is_intel: bool,
    cpuid_level: u32,
    l15_eax: u32,
    l15_ebx: u32,
    l15_ecx: u32,
    l16_eax: u32,
    atom_goldmont_d: bool,
) -> u64 {
    if !vendor_is_intel || cpuid_level < CPUID_LEAF_TSC {
        return 0;
    }
    if l15_ebx == 0 || l15_eax == 0 {
        return 0;
    }
    let mut crystal_khz = (l15_ecx / 1000) as u64;
    if crystal_khz == 0 && atom_goldmont_d {
        crystal_khz = 25000; // the Denverton pin (:679-683)
    }
    // (crystal_khz != 0 → X86_FEATURE_TSC_KNOWN_FREQ — the payload
    // reads the KNOWN_FREQ leg's effects from the returned state.)
    if crystal_khz == 0 && cpuid_level >= CPUID_LEAF_FREQ {
        crystal_khz =
            (l16_eax as u64) * 1000 * (l15_eax as u64) / (l15_ebx as u64);
    }
    if crystal_khz == 0 {
        return 0;
    }
    crystal_khz * (l15_ebx as u64) / (l15_eax as u64)
}

/// `determine_cpu_tsc_frequencies` (tsc.c:1442-1490) — the sanity
/// block + the `tsc_khz == 0` failure gate. Returns (cpu_khz,
/// tsc_khz); `Some` means the Detected prints happen (cpu_khz may
/// differ — the caller renders per C). `tsc_early_khz` (the
/// early_param leg :1449-1452) is the caller's input (sentinel-
/// gated to 0 in the slice).
pub fn determine_cpu_tsc_frequencies(
    cpu_khz_in: u64,
    tsc_khz_in: u64,
    tsc_early_khz: u64,
) -> Option<(u64, u64)> {
    let (mut cpu_khz, mut tsc_khz) = (cpu_khz_in, tsc_khz_in);
    if tsc_early_khz != 0 {
        tsc_khz = tsc_early_khz;
    }
    // Trust non-zero tsc_khz as authoritative (:1460-1466).
    if tsc_khz == 0 {
        tsc_khz = cpu_khz;
    } else if cpu_khz.abs_diff(tsc_khz) * 10 > tsc_khz {
        cpu_khz = tsc_khz;
    }
    if tsc_khz == 0 {
        return None;
    }
    Some((cpu_khz, tsc_khz))
}

/// `get_loops_per_jiffy` (tsc.c:1486-1492): `tsc_khz * 1000 / HZ`.
pub const fn get_loops_per_jiffy(tsc_khz: u64) -> u64 {
    tsc_khz * 1000 / CONFIG_HZ
}

/// The calibrate_delay BogoMIPS split (init/calibrate.c:312-316):
/// `%lu.%02lu` = `lpj/(500000/HZ)` + `(lpj/(5000/HZ)) % 100`.
pub const fn bogo_split(lpj: u64) -> (u64, u64) {
    (
        lpj / (500_000 / CONFIG_HZ),
        (lpj / (5_000 / CONFIG_HZ)) % 100,
    )
}

/// `check_system_tsc_reliable` (:1218-1248) state outputs (the
/// Geode MSR leg is pinned OFF: CONFIG_X86_GENERIC's is_geode_lx()
/// tests the National Semi Cx550/Cx551 VFMs — never on this VM
/// family; recorded).
pub struct TscReliability {
    /// `tsc_clocksource_reliable` — set ONLY by the TSC_RELIABLE
    /// feature leg (:1231-1232; consumed by `unsynchronized_tsc`
    /// and the registration gate :1556).
    pub clocksource_reliable: bool,
    /// the QUAD leg (:1244-1247: CONSTANT_TSC && NONSTOP_TSC &&
    /// TSC_ADJUST && packages ≤ 4) called
    /// `tsc_disable_clocksource_watchdog()` (:1210-1216): with
    /// `tsc_watchdog == TSC_WATCHDOG_AUTO` (the no-`tsc=` default)
    /// it CLEARS `clocksource_tsc_early.flags & MUST_VERIFY` — it
    /// does NOT set `tsc_clocksource_reliable` (the two legs are
    /// distinct in v7.3.9).
    pub watchdog_disabled: bool,
}

/// `check_system_tsc_reliable` (:1218-1248) + the
/// `tsc_watchdog == TSC_WATCHDOG_OFF` leg (the `tsc=` cmdline param
/// — sentinel-gated, modeled OFF).
pub fn check_system_tsc_reliable(
    edx87: u32, // CPUID 0x80000007.EDX
    ebx7: u32,  // CPUID (7,0).EBX
    max_packages: u32,
) -> TscReliability {
    let mut r = TscReliability {
        clocksource_reliable: false,
        watchdog_disabled: false,
    };
    if edx87 & FEAT_TSC_RELIABLE != 0 {
        r.clocksource_reliable = true;
    }
    if edx87 & FEAT_CONSTANT_TSC != 0
        && edx87 & FEAT_NONSTOP_TSC != 0
        && ebx7 & FEAT_TSC_ADJUST != 0
        && max_packages <= 4
    {
        // tsc_disable_clocksource_watchdog(): flag-clear only
        // (tsc_watchdog AUTO), NOT the reliable bit.
        r.watchdog_disabled = true;
    }
    r
}

/// `unsynchronized_tsc` (:1254-1282) — the decision table. The
/// clustered-box leg (apic_is_clustered_box, Summit extended-
/// mode APIC) is pinned false for the q35 VM family (recorded).
#[allow(clippy::too_many_arguments)]
pub fn unsynchronized_tsc(
    has_tsc: bool,
    tsc_unstable: bool,
    edx87: u32,
    tsc_clocksource_reliable: bool,
    vendor_is_intel: bool,
    max_packages: u32,
) -> bool {
    if !has_tsc || tsc_unstable {
        return true;
    }
    if edx87 & FEAT_CONSTANT_TSC != 0 {
        return false;
    }
    if tsc_clocksource_reliable {
        return false;
    }
    if !vendor_is_intel && max_packages > 1 {
        return true;
    }
    false
}

/// `clocksource_tsc_early.flags` at the registration instant
/// (tsc.c:1159-1161 IS_CONTINUOUS | MUST_VERIFY base):
/// `tsc_disable_clocksource_watchdog()` (:1210-1216) clears
/// MUST_VERIFY when `tsc_watchdog != TSC_WATCHDOG_ON` — the callers
/// pass `must_verify_off = TscReliability::watchdog_disabled` (the
/// quad's direct :1247 call) `|| clocksource_reliable || the
/// tsc_watchdog == OFF` cmdline leg (:1556-1558; sentinel-gated to
/// AUTO in the slice).
pub fn tsc_early_flags(must_verify_off: bool) -> u32 {
    let mut f = CLOCK_SOURCE_IS_CONTINUOUS;
    if !must_verify_off {
        f |= CLOCK_SOURCE_MUST_VERIFY;
    }
    f
}

/// `clocksource_tsc_early` (tsc.c:1155-1168) — the pre-registration
/// identity (the freq path re-derives mult/shift/maxadj/max_cycles/
/// max_idle_ns; `.id = CSID_X86_TSC_EARLY` is the inert clamp-leg
/// input — the enum's exact value cannot reach any print here; the
/// enable/resume/mark_unstable/tick_stable legs are the F.6c+
/// runtime era).
pub fn clocksource_tsc_early(must_verify_off: bool) -> Clocksource {
    let mut cs = Clocksource::new(
        CsName::new(b"tsc-early"),
        299,
        0xffff_ffff_ffff_ffff, // CLOCKSOURCE_MASK(64)
        tsc_early_flags(must_verify_off),
    );
    cs.vdso_clock_mode = 1; // VDSO_CLOCKMODE_TSC (asm/vdso/clocksource.h)
    cs
}

// ===========================================================================
// F.6d — sched_clock / cyc2ns (asm/timer.h:28-33 + tsc.c:52-257 +
// 1492-1501).
// ===========================================================================

/// `NSEC_PER_MSEC` (include/linux/time64.h — 1000000).
pub const NSEC_PER_MSEC: u32 = 1_000_000;

/// `INITIAL_JIFFIES` (jiffies.h:316): `(unsigned long)(unsigned int)
/// (-300*HZ)` — the 64-bit truncation to the u32 range kept; `jiffies_64`
/// is statically initialized to it (kernel/time/timer.c:61), so the
/// pre-tick value equals it and the `native_sched_clock` fallback
/// (below) returns 0 exactly as the golden's all-`0.000000` prefix.
pub const INITIAL_JIFFIES: u64 = (-300i64 * CONFIG_HZ as i64) as u32 as u64;

/// `struct cyc2ns_data` (asm/timer.h:28-33 — the `cyc2ns.data[2]`
/// payload, tsc.c:64).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Cyc2nsData {
    /// `u32 cyc2ns_mul`.
    pub cyc2ns_mul: u32,
    /// `u32 cyc2ns_shift`.
    pub cyc2ns_shift: u32,
    /// `u64 cyc2ns_offset`.
    pub cyc2ns_offset: u64,
}

impl Cyc2nsData {
    /// The zeroed `seqcount_latch_init`-era table (a const form of
    /// `Default::default()` for `SchedClock::new`).
    pub const ZERO: Cyc2nsData =
        Cyc2nsData { cyc2ns_mul: 0, cyc2ns_shift: 0, cyc2ns_offset: 0 };
}

/// `mul_u64_u32_shr` (include/linux/math64.h — the
/// `CONFIG_ARCH_SUPPORTS_INT128` form compiled for x86_64):
/// `(u64)(((unsigned __int128)a * mul) >> shift)` — the truncation
/// above bit 63 is the C u64 cast (wrapping `as`).
pub const fn mul_u64_u32_shr(a: u64, mul: u32, shift: u32) -> u64 {
    ((a as u128 * mul as u128) >> shift) as u64
}

/// The per-cpu `struct cyc2ns` (tsc.c:63-66) for the boot era, plus
/// the `__use_tsc` static key (tsc.c:52) it feeds.
///
/// The C double-buffer + `seqcount_latch_t` exists for concurrent
/// readers across scale changes; `cyc2ns_init_boot_cpu` (:205-211)
/// runs `seqcount_latch_init` (seq = 0, idx 0) followed by exactly
/// ONE `__set_cyc2ns_scale` (:149-187) on the boot CPU with the arch
/// invariant that boot-era writers hold `local_irq_save` and no other
/// CPU runs. Under that invariant the latch degenerates: a reader
/// always takes the even-index copy, and a latch write leaves both
/// copies equal with the even copy current. That is the state
/// transition modeled here (`set_cyc2ns_scale` writes BOTH copies and
/// keeps the readable index at 0) — the CPU-hotplug/CPUPIN legs of
/// `set_cyc2ns_scale` (the sched-clock re-register era, secondary-CPU
/// scale changes) are the tracked F.6c/F.7+ extension; the `__set_
/// cyc2ns_scale` math itself is shared.
pub struct SchedClock {
    /// `cyc2ns.data[2]` (equal after every boot-era latch write).
    data: [Cyc2nsData; 2],
    /// `seq & 1` — the reader's stable index (boot era: always 0).
    idx: usize,
    /// `__use_tsc` (tsc.c:52 `DEFINE_STATIC_KEY_FALSE_RO`).
    use_tsc: bool,
}

impl SchedClock {
    /// The `.bss` image: zeroed data, `use_tsc` OFF (the static key
    /// false), idx 0 — `cyc2ns_init_boot_cpu`'s pre-state.
    pub const fn new() -> Self {
        SchedClock {
            data: [Cyc2nsData::ZERO, Cyc2nsData::ZERO],
            idx: 0,
            use_tsc: false,
        }
    }
}

impl Default for SchedClock {
    fn default() -> Self {
        Self::new()
    }
}

impl SchedClock {

    /// `__cyc2ns_read` (tsc.c:82-96): the seqlock retry loop reduces
    /// to copying the even-index copy under the boot-era invariant.
    pub fn cyc2ns_read(&self) -> Cyc2nsData {
        self.data[self.idx]
    }

    /// `__cycles_2_ns` (tsc.c:127-138): `ns = offset +
    /// mul_u64_u32_shr(cyc, mul, shift)` — the `+` is u64 wrapping
    /// exactly like C.
    pub fn cycles_2_ns(&self, cyc: u64) -> u64 {
        let d = self.cyc2ns_read();
        d.cyc2ns_offset
            .wrapping_add(mul_u64_u32_shr(cyc, d.cyc2ns_mul, d.cyc2ns_shift))
    }

    /// `__set_cyc2ns_scale` (tsc.c:149-187) for one CPU's table:
    /// `ns_now = cycles_2_ns(tsc_now)` on the CURRENT table (the boot
    /// first call: zeros → 0), `clocks_calc_mult_shift(khz,
    /// NSEC_PER_MSEC, 0)`, the shift==32 → 31 clamp WITH `mul >>= 1`
    /// (the arch_perf_update_userpage ≤31 contract, :171-175), then
    /// `offset = ns_now - mul_u64_u32_shr(tsc_now, ...)` and the
    /// latch write (see the struct doc: both copies, idx back to 0).
    pub fn set_cyc2ns_scale(&mut self, khz: u64, tsc_now: u64) {
        // ns_now = cycles_2_ns(tsc_now) on the CURRENT table (:155).
        let ns_now = self.cycles_2_ns(tsc_now);
        let (mut mul, mut shift) =
            clocksource::clocks_calc_mult_shift(khz as u32, NSEC_PER_MSEC, 0);
        if shift == 32 {
            shift = 31;
            mul >>= 1;
        }
        let data = Cyc2nsData {
            cyc2ns_mul: mul,
            cyc2ns_shift: shift,
            cyc2ns_offset: ns_now.wrapping_sub(mul_u64_u32_shr(
                tsc_now, mul, shift,
            )),
        };
        // write_seqcount_latch_begin/…/end (tsc.c:181-186): both
        // copies written, seq back to even.
        self.data = [data, data];
        self.idx = 0;
    }

    /// `cyc2ns_init_boot_cpu` (tsc.c:205-211): `seqcount_latch_init`
    /// (the `new()` state) + `__set_cyc2ns_scale(tsc_khz, cpu,
    /// rdtsc())`.
    pub fn cyc2ns_init_boot_cpu(&mut self, tsc_khz: u64, tsc_now: u64) {
        self.set_cyc2ns_scale(tsc_khz, tsc_now);
    }

    /// `tsc_enable_sched_clock`'s key leg (tsc.c:1492-1501:
    /// `static_branch_enable(&__use_tsc)` AFTER the cyc2ns init; the
    /// loops_per_jiffy/use_tsc_delay/tsc_adjust legs are the
    /// caller's — the payload keeps those beside its own state).
    pub fn enable_sched_clock_key(&mut self) {
        self.use_tsc = true;
    }

    pub fn use_tsc(&self) -> bool {
        self.use_tsc
    }

    /// `native_sched_clock` (tsc.c:237-257): with `__use_tsc` on,
    /// `__cycles_2_ns(rdtsc())`; else the jiffies fallback
    /// `(jiffies_64 - INITIAL_JIFFIES) * (1000000000 / HZ)` — u64
    /// wrapping arithmetic (the C unsigned wrap) — which equals 0
    /// pre-tick since `jiffies_64 == INITIAL_JIFFIES` (timer.c:61).
    pub fn native_sched_clock(&self, tsc_now: u64, jiffies_64: u64) -> u64 {
        if self.use_tsc {
            self.cycles_2_ns(tsc_now)
        } else {
            jiffies_64
                .wrapping_sub(INITIAL_JIFFIES)
                .wrapping_mul(1_000_000_000 / CONFIG_HZ)
        }
    }
}
