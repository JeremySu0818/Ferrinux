// SPDX-License-Identifier: GPL-2.0-only
#![no_std]
//! F.7a — the Local APIC (LAPIC) register substrate + the boot-CPU
//! `setup_local_APIC()` state machine (`arch/x86/kernel/apic/apic.c`).
//!
//! Frozen v7.3.9 `d88db0afbbce` — all cites line-verified 2026-12-19.
//!
//! Scope: the boot-CPU (BSP) **xAPIC** path of `setup_local_APIC()`
//! (apic.c:1509-1642) as it executes on the pinned golden VM family
//! (q35, ACPI-configured APIC_SYMMETRIC_IO, integrated LAPIC, 64-bit):
//!
//! 1. soft-disable: `value = apic_read(APIC_SPIV) & ~APIC_SPIV_APIC_ENABLED;
//!    apic_write(APIC_SPIV, value)` (apic.c:1534-1536);
//! 2. `apic->init_apic_ldr()` = `default_init_apic_ldr()`
//!    (apic_common.c:34-42): DFR ← APIC_DFR_FLAT, LDR logical id ←
//!    `SET_APIC_LOGICAL_ID(1UL << smp_processor_id())` (bits 24-31);
//! 3. `APIC_TASKPRI`: clear `APIC_TPRI_MASK`, set `0x10`
//!    (apic.c:1554-1557 — the initial task priority);
//! 4. `apic_clear_isr()` (apic.c:1456-1469): `apic_check_and_eoi_isr()`
//!    (:1445-1473 — read the 8 ISR regs, one EOI per set bit, re-read;
//!    stale ISR/IRR are the "APIC: Stale ISR/IRR: %256pb" `pr_warn`
//!    legs) — reported through [`LocalApicState`] for the caller's
//!    print/out-of-model decision (never silently dropped);
//! 5. enable: `value = apic_read(APIC_SPIV) & ~APIC_VECTOR_MASK;
//!    value |= APIC_SPIV_APIC_ENABLED | SPURIOUS_APIC_VECTOR;
//!    apic_write(APIC_SPIV, value)` (apic.c:1596-1604; the
//!    `APIC_SPIV_FOCUS_DISABLED` clear is CONFIG_X86_32-only);
//! 6. `perf_events_lapic_init()` (apic.c:1606 → events/core.c:1773-
//!    1781): a boot-time NO-OP here — `x86_pmu_initialized()` is false
//!    at this point in `start_kernel` (PMU init is a later initcall),
//!    so LVTPC is untouched on the golden path (recorded);
//! 7. LVT0 (ExtINT): `value = apic_read(APIC_LVT0) & APIC_LVT_MASKED;
//!    if (!cpu && (pic_mode || !value || ioapic_is_disabled)) value =
//!    APIC_DM_EXTINT; else value = APIC_DM_EXTINT | APIC_LVT_MASKED`
//!    (apic.c:1612-1620);
//! 8. LVT1 (NMI): `if ((!cpu && apic_extnmi != APIC_EXTNMI_NONE) ||
//!    apic_extnmi == APIC_EXTNMI_ALL) value = APIC_DM_NMI; else value
//!    = APIC_DM_NMI | APIC_LVT_MASKED`; the `APIC_LVT_LEVEL_TRIGGER`
//!    addition is `!lapic_is_integrated()` — never on x86-64 (the
//!    frozen `APIC_INTEGRATED(x)` is `1` on 64-bit, apicdef.h:36-38);
//!    `apic_extnmi` is `APIC_EXTNMI_BSP` by default (apic.c:84) → the
//!    golden BSP writes UNMASKED `APIC_DM_NMI` (apic.c:1632-1641).
//!
//! Deliberately OUT of this call (upstream structure, not omission):
//! the `apic_is_disabled` early return (apic.c:1516-1519 — never on
//! this VM family; the caller detects it from the MADT/CPUID leg), the
//! CONFIG_X86_32 ESR-clear block, and everything in
//! `end_local_APIC_setup()` (ESR/`lapic_setup_esr`, the 32-bit LVTT
//! mask, `apic_pm_activate`), `enable_IO_APIC()` / `setup_IO_APIC()` /
//! `check_timer()` and the x2apic `enable_IR_x2apic()` ladder — all
//! F.7b (the IOAPIC + vector-allocation era) territory.
//!
//! The MMIO access rides the [`ApicAccess`] trait (the tsc crate's
//! `PitAccess` pattern): the host tests run a full register-file mock;
//! the payload implements it with volatile 32-bit accesses over the
//! identity-mapped LAPIC page (the boot page tables cover the full
//! low 4 GiB with 2 MiB pages — recorded attribute deviation: the
//! entry is WB by the boot PD, upstream maps the LAPIC through the
//! UC fixmap; QEMU/KVM force MMIO semantics regardless of guest PAT).

/// The I/O-APIC substrate (F.7b): the MP tables, the register-window
/// access, and the enable_IO_APIC/clear_IO_APIC/mp_register_ioapic/
/// find_isa_irq_* legs of arch/x86/kernel/apic/io_apic.c.
pub mod ioapic;
pub mod ioapic_resources;
pub mod vector;

/// Register offsets + bit definitions — frozen
/// `arch/x86/include/asm/apicdef.h` (v7.3.9, line cites inline).
pub mod apicdef {
    /// `APIC_DEFAULT_PHYS_BASE` (apicdef.h:19) — the fallback LAPIC
    /// page when the MADT supplies nothing usable.
    pub const APIC_DEFAULT_PHYS_BASE: usize = 0xfee0_0000;

    pub const APIC_ID: u16 = 0x20; // apicdef.h:27
    pub const APIC_LVR: u16 = 0x30; // apicdef.h:29
    pub const APIC_TASKPRI: u16 = 0x80; // apicdef.h:44
    pub const APIC_TPRI_MASK: u32 = 0xff; // apicdef.h:45
    pub const APIC_EOI: u16 = 0xb0; // apicdef.h:49
    pub const APIC_SPIV: u16 = 0xf0; // apicdef.h:60
    pub const APIC_SPIV_FOCUS_DISABLED: u32 = 1 << 9; // apicdef.h:62
    pub const APIC_SPIV_APIC_ENABLED: u32 = 1 << 8; // apicdef.h:63
    pub const APIC_LDR: u16 = 0xd0; // apicdef.h:52
    pub const APIC_LDR_MASK: u32 = 0xff << 24; // apicdef.h:53
    pub const APIC_DFR: u16 = 0xe0; // apicdef.h:57
    pub const APIC_DFR_FLAT: u32 = 0xffff_ffff; // apicdef.h:59
    pub const APIC_ISR: u16 = 0x100; // apicdef.h:64
    pub const APIC_ISR_NR: usize = 8; // apicdef.h:65 (8 × 32-bit regs)
    pub const APIC_ESR: u16 = 0x280; // apicdef.h:68
    pub const APIC_IRR: u16 = 0x180; // apicdef.h:72 (0x100 + 0x80)
    pub const APIC_LVTT: u16 = 0x320; // apicdef.h:103
    pub const APIC_LVT0: u16 = 0x350; // apicdef.h:106
    pub const APIC_LVTPC: u16 = 0x340; // apicdef.h:105
    pub const APIC_LVT1: u16 = 0x360; // apicdef.h:121
    pub const APIC_LVTERR: u16 = 0x370; // apicdef.h:122

    /// `APIC_DM_FIXED` (apicdef.h:26 via 0): delivery-mode field
    /// bits 8-10.
    pub const APIC_DM_FIXED: u32 = 0x000;
    /// `APIC_DM_INIT` (apicdef.h:96).
    pub const APIC_DM_INIT: u32 = 0x00500;
    /// `APIC_ICR` (apicdef.h:77).
    pub const APIC_ICR: u16 = 0x300;
    /// `APIC_ICR2` (apicdef.h:100) — the high word (destination;
    /// unused by the golden family's all-include ICR write, which
    /// carries the shorthand in the low word).
    pub const APIC_ICR2: u16 = 0x310;
    /// `APIC_ICR_BUSY` (apicdef.h:85) — the DeliveryStatus bit the
    /// ICR-idle waits poll.
    pub const APIC_ICR_BUSY: u32 = 0x01000;
    /// `APIC_DEST_ALLINC` (apicdef.h:79) — all-including-self.
    pub const APIC_DEST_ALLINC: u32 = 0x80000;
    /// `APIC_INT_LEVELTRIG` (apicdef.h:85 via 0x08000).
    pub const APIC_INT_LEVELTRIG: u32 = 0x08000;
    /// `APIC_DM_NMI` (apicdef.h:95).
    pub const APIC_DM_NMI: u32 = 0x00400;
    /// `APIC_DM_EXTINT` (apicdef.h:98).
    pub const APIC_DM_EXTINT: u32 = 0x00700;
    /// `APIC_LVT_MASKED` (apicdef.h:110).
    pub const APIC_LVT_MASKED: u32 = 1 << 16;
    /// `APIC_VECTOR_MASK` (apicdef.h:99).
    pub const APIC_VECTOR_MASK: u32 = 0x000ff;

    /// `SPURIOUS_APIC_VECTOR` (arch/x86/include/asm/irq_vectors.h:54).
    pub const SPURIOUS_APIC_VECTOR: u32 = 0xff;
    /// `ERROR_APIC_VECTOR` (irq_vectors.h:62) — F.7b's LVTERR leg.
    pub const ERROR_APIC_VECTOR: u32 = 0xfe;
    /// `FIRST_EXTERNAL_VECTOR` (irq_vectors.h:36).
    pub const FIRST_EXTERNAL_VECTOR: u32 = 0x20;

    /// `ISA_IRQ_VECTOR(irq)` (irq_vectors.h:44):
    /// `((FIRST_EXTERNAL_VECTOR + 16) & ~15) + irq` — base 0x30.
    pub const fn isa_irq_vector(irq: u32) -> u32 {
        ((FIRST_EXTERNAL_VECTOR + 16) & !15) + irq
    }

    /// The `APIC_LDR` logical-id placement — `SET_APIC_LOGICAL_ID`
    /// (apicdef.h: `((x) << 24)`).
    pub const fn set_apic_logical_id(x: u32) -> u32 {
        x << 24
    }

    /// `GET_APIC_VERSION` (apicdef.h:31).
    pub const fn get_apic_version(lvr: u32) -> u32 {
        lvr & 0xff
    }

    /// `GET_APIC_MAXLVT` (apicdef.h:32).
    pub const fn get_apic_maxlvt(lvr: u32) -> u32 {
        (lvr >> 16) & 0xff
    }

    /// `APIC_INT_ASSERT` (apicdef.h:86) — the ICR0 level bit's
    /// ASSERT encoding used by the INIT-assert write.
    pub const APIC_INT_ASSERT: u32 = 0x04000;
    /// `APIC_DM_STARTUP` (apicdef.h:97) — the SIPI delivery mode
    /// (QEMU v11.1.4 hw/intc/apic.c dispatches `bits8-10 == 6` to
    /// `apic_startup`, the ICR write case).
    pub const APIC_DM_STARTUP: u32 = 0x00600;
    /// `APIC_DEST_PHYSICAL` (apicdef.h:89) — dest-mode bit 11 clear
    /// (the wakeup writes' addressing; the C code spells the leg
    /// through `APIC_DEST_NOSHORT`/physical which are both 0).
    pub const APIC_DEST_PHYSICAL: u32 = 0x00000;

    /// `SET_APIC_DEST_FIELD` (apicdef.h; used by
    /// `native_apic_icr_write`'s ICR2 leg, apic.c:230).
    pub const fn set_xapic_dest_field(x: u32) -> u32 {
        x << 24
    }

    /// `APIC_INTEGRATED(x)` (apicdef.h:38, the !CONFIG_X86_32 form
    /// at :37-38): `(x) & 0xF0` — the `wakeup_secondary_cpu_via_init`
    /// `num_starts` gate (smpboot.c:884-888).
    pub const fn apic_integrated(version: u32) -> bool {
        (version & 0xF0) != 0
    }
}

use apicdef::*;

/// The LAPIC register access provider (the C `apic_read`/`apic_write`
/// over the fixmap — here over the payload's identity-mapped LAPIC
/// page; a register-file mock on the host).
pub trait ApicAccess {
    /// `apic_read(reg)`.
    fn read(&mut self, reg: u16) -> u32;
    /// `apic_write(reg, val)`.
    fn write(&mut self, reg: u16, val: u32);
    /// `apic_eoi()` — `apic_write(APIC_EOI, APIC_EOI_ACK)` (apic.h,
    /// `APIC_EOI_ACK = 0` apicdef.h:50).
    fn eoi(&mut self) {
        self.write(APIC_EOI, 0);
    }
}

/// `enum apic_extnmi` (apic.c:82); the frozen default is
/// `APIC_EXTNMI_BSP` (apic.c:84) — `apic_noextnmi`/`apic_extnmi=`
/// cmdline legs (apic.c:2689-2693) are OUT OF MODEL for the payload
/// (the golden boots no such option).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExtNmi {
    /// `APIC_EXTNMI_NONE`
    None,
    /// `APIC_EXTNMI_BSP` (the default)
    Bsp,
    /// `APIC_EXTNMI_ALL`
    All,
}

/// The `setup_local_APIC()` input configuration (the globals the C
/// function reads).
pub struct LocalApicInit {
    /// `smp_processor_id()` — the boot CPU is 0 throughout this
    /// slice (single-CPU boot era; the secondary `apic_ap_setup()`
    /// re-entry is the CPU bring-up era).
    pub cpu: usize,
    /// `pic_mode` — 32-bit-only concept, false on this path.
    pub pic_mode: bool,
    /// `ioapic_is_disabled` (io_apic.c) — false on the golden VMs.
    pub ioapic_is_disabled: bool,
    /// `apic_extnmi` (apic.c:84).
    pub extnmi: ExtNmi,
}

impl LocalApicInit {
    /// The golden boot-CPU configuration: BSP, no pic_mode, IOAPIC
    /// enabled, `apic_extnmi == APIC_EXTNMI_BSP` (the frozen default).
    pub const fn bsp_default() -> Self {
        LocalApicInit {
            cpu: 0,
            pic_mode: false,
            ioapic_is_disabled: false,
            extnmi: ExtNmi::Bsp,
        }
    }
}

/// The `setup_local_APIC()` result state — every value the C function
/// composed, PLUS the readbacks the payload's substrate gate verifies
/// against (the C relies on the hardware; we verify). The stale-ISR /
/// stale-IRR maps carry the "APIC: Stale ISR/IRR: %256pb" trigger
/// evidence (the golden never has them; a non-empty map is an
/// explicitly-detected out-of-model condition, never a silent pass).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct LocalApicState {
    /// The step-1 SPIV soft-disable value (ENABLED bit cleared).
    pub spiv_soft_off: u32,
    /// The DFR value written (always APIC_DFR_FLAT here).
    pub dfr: u32,
    /// The LDR value written (logical id `1 << cpu` at bits 24-31,
    /// the lower bits preserved from the read).
    pub ldr: u32,
    /// The TASKPRI value written (`0x10` on the golden path).
    pub taskpri: u32,
    /// The 8 ISR registers as re-read after the EOI sweep
    /// (all zero = the "not stale" leg).
    pub isr_after_eoi: [u32; APIC_ISR_NR],
    /// The 8 IRR registers (apic_clear_isr's stale-IRR check).
    pub irr: [u32; APIC_ISR_NR],
    /// The final SPIV value written (`ENABLED | SPURIOUS_APIC_VECTOR`,
    /// the FOCUS bit whatever the hardware had).
    pub svr: u32,
    /// `apic_read(APIC_LVT0) & APIC_LVT_MASKED` as the C branch
    /// condition read it (pre-write).
    pub lvt0_pre_mask: u32,
    /// The LVT0 value written (ExtINT, masked or not per the branch).
    pub lvt0: u32,
    /// True when the ExtINT leg took the UNMASKED branch
    /// (`cpu == 0 && (pic_mode || !pre_mask || ioapic_disabled)`).
    pub extint_enabled: bool,
    /// The LVT1 value written (DM_NMI, masked per `extnmi`).
    pub lvt1: u32,
}

impl LocalApicState {
    /// The stale-ISR map (the C `bitmap_empty(isr.map, APIC_IR_BITS)`
    /// leg) — true when any EOI-sweep ISR bit survived.
    pub fn isr_stale(&self) -> bool {
        self.isr_after_eoi.iter().any(|&r| r != 0)
    }
    /// The stale-IRR map (the C `bitmap_empty` leg after the ISR
    /// sweep).
    pub fn irr_stale(&self) -> bool {
        self.irr.iter().any(|&r| r != 0)
    }
}

/// The C `for_each_set_bit(bit, isr.map, APIC_IR_BITS) apic_eoi()`
/// — the EOI count equals the number of set ISR bits.
fn popcount_regs(regs: &[u32; APIC_ISR_NR]) -> u32 {
    regs.iter().map(|r| r.count_ones()).sum()
}

/// `setup_local_APIC()` (apic.c:1509-1642) for the boot-CPU xAPIC
/// configuration documented on the module header. Every hardware
/// read rides the [`ApicAccess`] provider; the function is pure with
/// respect to it (fully host-testable).
///
/// NOT implemented (faithful to the golden path, NOT silent): the
/// `apic_is_disabled` early return (the caller gates it), `apic->setup`
/// (the genapic hooks are no-ops for the flat 64-bit `xapic_apic` in
/// this configuration), the CONFIG_X86_32 legs, `perf_events_lapic_init`
/// (a no-op here — module header step 6) and `cmci_recheck`
/// (CONFIG_X86_MCE_INTEL, apic.c:1675-1678 — outside the frozen
/// golden config's reachability at this pin; recorded in
/// docs/design/interrupt-subsystem-notes.md).
pub fn setup_local_apic<A: ApicAccess + ?Sized>(
    apic: &mut A,
    init: &LocalApicInit,
) -> LocalApicState {
    // Step 1 (apic.c:1534-1536): soft-disable the APIC interface.
    let spiv_off = apic.read(APIC_SPIV) & !APIC_SPIV_APIC_ENABLED;
    apic.write(APIC_SPIV, spiv_off);

    // Step 2: default_init_apic_ldr (apic_common.c:34-42).
    apic.write(APIC_DFR, APIC_DFR_FLAT);
    let ldr =
        (apic.read(APIC_LDR) & !APIC_LDR_MASK) | set_apic_logical_id(1u32 << (init.cpu as u32));
    apic.write(APIC_LDR, ldr);

    // Step 3 (apic.c:1554-1557): task priority 0x10.
    let taskpri = (apic.read(APIC_TASKPRI) & !APIC_TPRI_MASK) | 0x10;
    apic.write(APIC_TASKPRI, taskpri);

    // Step 4: apic_clear_isr (apic.c:1456-1469) with
    // apic_check_and_eoi_isr (:1445-1473).
    let mut isr = [0u32; APIC_ISR_NR];
    for (i, r) in isr.iter_mut().enumerate() {
        *r = apic.read(APIC_ISR + (i as u16) * 0x10);
    }
    let eois = popcount_regs(&isr);
    if eois > 0 {
        for _ in 0..eois {
            apic.eoi();
        }
        for (i, r) in isr.iter_mut().enumerate() {
            *r = apic.read(APIC_ISR + (i as u16) * 0x10);
        }
    }
    let mut irr = [0u32; APIC_ISR_NR];
    for (i, r) in irr.iter_mut().enumerate() {
        *r = apic.read(APIC_IRR + (i as u16) * 0x10);
    }

    // Step 5 (apic.c:1596-1604): enable with the spurious vector.
    let svr =
        (apic.read(APIC_SPIV) & !APIC_VECTOR_MASK) | APIC_SPIV_APIC_ENABLED | SPURIOUS_APIC_VECTOR;
    apic.write(APIC_SPIV, svr);

    // Step 7 (apic.c:1612-1620): LVT0 ExtINT.
    let lvt0_pre = apic.read(APIC_LVT0) & APIC_LVT_MASKED;
    let extint_enabled =
        init.cpu == 0 && (init.pic_mode || lvt0_pre == 0 || init.ioapic_is_disabled);
    let lvt0 = if extint_enabled {
        APIC_DM_EXTINT
    } else {
        APIC_DM_EXTINT | APIC_LVT_MASKED
    };
    apic.write(APIC_LVT0, lvt0);

    // Step 8 (apic.c:1632-1641): LVT1 NMI (integrated → no level bit).
    let lvt1 = if (init.cpu == 0 && init.extnmi != ExtNmi::None) || init.extnmi == ExtNmi::All {
        APIC_DM_NMI
    } else {
        APIC_DM_NMI | APIC_LVT_MASKED
    };
    apic.write(APIC_LVT1, lvt1);

    LocalApicState {
        spiv_soft_off: spiv_off,
        dfr: APIC_DFR_FLAT,
        ldr,
        taskpri,
        isr_after_eoi: isr,
        irr,
        svr,
        lvt0_pre_mask: lvt0_pre,
        lvt0,
        extint_enabled,
        lvt1,
    }
}

/// `lapic_get_maxlvt()` (apic.h) — the max-LVT count from LVR; F.7b's
/// LVTERR leg consumer.
pub fn lapic_get_maxlvt<A: ApicAccess + ?Sized>(apic: &mut A) -> u32 {
    get_apic_maxlvt(apic.read(APIC_LVR))
}

/// `boot_cpu_data.x86_vendor` values consumed by `modern_apic()`
/// (apic.c:202-213) — the CPUID leaf-0 vendor identity as decoded by
/// the caller (leaf 0 EBX/EDX/ECX). `Other` covers every vendor the
/// golden families do not hit; `Unknown` makes the caller's decode
/// failure loud (a sentinel) rather than silently non-AMD.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CpuVendor {
    /// `X86_VENDOR_INTEL` ("GenuineIntel").
    Intel,
    /// `X86_VENDOR_AMD` ("AuthenticAMD") — the golden q35 family
    /// (qemu64 IS an AMD-family CPU: the golden boot line `smpboot:
    /// CPU0: AMD QEMU Virtual CPU ... (family: 0xf ...)`).
    Amd,
    /// `X86_VENDOR_HYGON` ("HygonGenuine").
    Hygon,
    /// Any other decoded vendor — neither modern_apic arm applies.
    Other,
}

/// `modern_apic()` (apic.c:202-213): AMD with family `>= 0xf`,
/// Hygon, or `lapic_get_version() >= 0x14`. The live LAPIC version
/// comes from the caller's `get_apic_version(apic.read(APIC_LVR))`
/// (the recorded QEMU vLAPIC LVR is `0x0005_0014`, i.e. version
/// 0x14 — so BOTH arms the golden family can take already return
/// true, making `sync_Arb_IDs` a dead leg — the
/// pre-experiment "VER 0x10 ⇒ leg runs" note in docs/design/
/// f7b-live2-ioapic-irqdomain-notes.md is superseded).
#[must_use]
pub const fn modern_apic(vendor: CpuVendor, x86_family: u8, lapic_version: u32) -> bool {
    matches!(vendor, CpuVendor::Amd) && x86_family >= 0xf
        || matches!(vendor, CpuVendor::Hygon)
        || lapic_version >= 0x14
}

/// The `sync_Arb_IDs()` (apic.c:1232-1249) outcome.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SyncArbOutcome {
    /// `modern_apic() || vendor == AMD` — the golden family takes
    /// this return at :1238-1239; no ICR traffic.
    SkippedModern,
    /// The leg RAN: the ICR-idle wait plus the
    /// `APIC_DEST_ALLINC | APIC_INT_LEVELTRIG | APIC_DM_INIT`
    /// broadcast write at :1247 (first-generation APICs only).
    IcrBroadcast,
}

/// `sync_Arb_IDs()` (apic.c:1232-1249) + the `apic_wait_icr_idle`
/// it enters (apic.h:458-462 → `apic->wait_icr_idle` → the native
/// loop until `APIC_ICR`'s `APIC_ICR_BUSY` clears, with the 0x20000
/// spin bound of the `safe_apic_wait_icr_idle` shape). The bounded
/// wait reports `Err(false)` — upstream's unbounded spin is a hang,
/// the payload reports it as an explicit out-of-model boundary.
/// `apic_pr_debug` is silent at this loglevel (recorded).
pub fn sync_arb_ids<A: ApicAccess + ?Sized>(
    apic: &mut A,
    modern: bool,
) -> Result<SyncArbOutcome, bool> {
    if modern {
        return Ok(SyncArbOutcome::SkippedModern);
    }
    // apic_wait_icr_idle (:1244).
    let mut idle = false;
    for _ in 0..0x20000u32 {
        if apic.read(APIC_ICR) & APIC_ICR_BUSY == 0 {
            idle = true;
            break;
        }
    }
    if !idle {
        return Err(false);
    }
    apic.write(
        APIC_ICR,
        APIC_DEST_ALLINC | APIC_INT_LEVELTRIG | APIC_DM_INIT,
    );
    Ok(SyncArbOutcome::IcrBroadcast)
}

/// The outcome of `end_local_APIC_setup()` (apic.c:1650-1667) on the
/// 64-bit configuration: `lapic_setup_esr()` (:1396-1432) plus the
/// two legs that compile OUT on x86_64 — the APIC_LVTT mask block
/// (`#ifdef CONFIG_X86_32`, :1653-1662) and `apic_pm_activate()`
/// (the empty 64-bit form, :2552). The `lapic_is_integrated()` and
/// `apic->disable_esr` early-return legs (both pr_info) are pinned
/// absent at this baseline (integrated 64-bit LAPIC,
/// `disable_esr = 0`), so the ESR sequence always runs.
pub struct EndLocalApic {
    /// `oldvalue` — the first ESR read (pre-enable).
    pub esr_before: u32,
    /// `value` — the post-enable ESR read; the golden VM's clean
    /// controller keeps it at 0.
    pub esr_after: u32,
    /// The LVTERR register read-back (must be `ERROR_APIC_VECTOR`).
    pub lvterr: u32,
    /// The maxlvt (>3 gate for the Pentium erratum 3AP ESR clears).
    pub maxlvt: u32,
}

/// `lapic_setup_esr()` (apic.c:1396-1432): the erratum-3AP clears,
/// the `ERROR_APIC_VECTOR` LVTERR enable ("enables sending errors"),
/// and the before/after ESR reads. Upstream prints only on
/// `value != oldvalue` (pr_verbose — silent on the golden VM).
pub fn lapic_setup_esr<A: ApicAccess + ?Sized>(apic: &mut A) -> EndLocalApic {
    let maxlvt = lapic_get_maxlvt(apic);
    if maxlvt > 3 {
        /* Due to the Pentium erratum 3AP. */
        apic.write(APIC_ESR, 0);
    }
    let esr_before = apic.read(APIC_ESR);

    // "enables sending errors"
    apic.write(APIC_LVTERR, ERROR_APIC_VECTOR);

    // "spec says clear errors after enabling vector."
    if maxlvt > 3 {
        apic.write(APIC_ESR, 0);
    }
    let esr_after = apic.read(APIC_ESR);
    // Verification readback (NOT an upstream read — upstream never
    // re-reads LVTERR here; the payload's state-gate pattern
    // established in F.7a verifies the write against the register
    // file. A pure read, no side effects).
    let lvterr = apic.read(APIC_LVTERR);
    EndLocalApic {
        esr_before,
        esr_after,
        lvterr,
        maxlvt,
    }
}

/// `end_local_APIC_setup()` (apic.c:1650-1667) — see [`EndLocalApic`]
/// for the x86_64 reduction.
pub fn end_local_apic_setup<A: ApicAccess + ?Sized>(apic: &mut A) -> EndLocalApic {
    // No hardware leg remains besides lapic_setup_esr() on this
    // baseline (see the struct docs).
    lapic_setup_esr(apic)
}

// ---------------------------------------------------------------------------
// F.7c: `handle_spurious_interrupt` (apic.c:2110-2146) — the shared
// body of the `spurious_interrupt` (vector from the IDT gate) and
// `spurious_vector` (0xFF) entries; the F.7a IDT contract routes
// vectors 0xEC-0xFF here (docs/design/f7c-first-live-irq-notes.md).
// `irq_stat_inc_and_enable(IRQ_COUNT_SPURIOUS)` is the real counter
// leg (`spurious_count` is the payload's per-cpu `__irq_stat`
// slot); the three `pr_info` legs surface as `SpuriousEvent` for the
// caller's byte-exact formatter. `trace_spurious_apic_entry/exit`
// are compile-time-absent ftrace legs (recorded).
// ---------------------------------------------------------------------------

/// One print leg of `handle_spurious_interrupt` (the payload formats
/// byte-exactly: `"Spurious APIC interrupt (vector 0xFF) on CPU#%d,
/// should never happen.\n"` / `"Spurious interrupt (vector 0x%02x)
/// on CPU#%d. Acked\n"` / `"Spurious interrupt (vector 0x%02x) on
/// CPU#%d. Not pending!\n"`, apic.c:2126-2143).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SpuriousEvent {
    /// `vector == SPURIOUS_APIC_VECTOR` — NO EOI ("If this is a
    /// spurious interrupt then do not acknowledge", :2122-2124).
    SpuriousVector {
        /// `smp_processor_id()`.
        cpu: usize,
    },
    /// ISR bit set — `pr_info(… "Acked")` + `apic_eoi()`.
    Acked {
        /// The vector.
        vector: u32,
        /// `smp_processor_id()`.
        cpu: usize,
    },
    /// Not in ISR — `pr_info(… "Not pending!")`, no EOI.
    NotPending {
        /// The vector.
        vector: u32,
        /// `smp_processor_id()`.
        cpu: usize,
    },
}

/// `handle_spurious_interrupt(vector)` (apic.c:2113-2147) for the
/// single boot CPU. The `apic_read(APIC_ISR + ((vector & ~0x1f)
/// >> 1))` ISR word check is real hardware state.
pub fn handle_spurious_interrupt<A: ApicAccess + ?Sized>(
    apic: &mut A,
    vector: u32,
    cpu: usize,
    spurious_count: &mut u64,
    event: &mut dyn FnMut(SpuriousEvent),
) {
    // `irq_stat_inc_and_enable(IRQ_COUNT_SPURIOUS)` (:2119) — the
    // per-cpu counter leg (the "enable" part is the resume path's
    // check; single-boot era).
    *spurious_count += 1;

    if vector == crate::apicdef::SPURIOUS_APIC_VECTOR {
        event(SpuriousEvent::SpuriousVector { cpu });
        return; // `goto out` — no acknowledge
    }

    // "If it is a vectored one, verify it's set in the ISR. If set,
    // acknowledge it." (:2133-2135)
    let v = apic.read(crate::apicdef::APIC_ISR + ((vector & !0x1f) >> 1) as u16);
    if v & (1 << (vector & 0x1f)) != 0 {
        event(SpuriousEvent::Acked { vector, cpu });
        apic.eoi();
    } else {
        event(SpuriousEvent::NotPending { vector, cpu });
    }
}

// ===========================================================================
// F.21: the secondary-CPU kick (arch/x86/kernel/smpboot.c).
// ===========================================================================

/// `native_safe_wait_icr_idle` (the `safe_wait_icr_idle` static_call
/// target, apic.c; the `safe_apic_wait_icr_idle` wrapper at
/// asm/apic.h:463-466): poll `APIC_ICR & APIC_ICR_BUSY` with the
/// bounded `try_count > 0x20000` give-up (the crate's
/// `sync_arb_ids` documents the same spin bound); returns the stuck
/// BUSY bit (C's `return apic_icr`) or 0 when idle.
pub fn safe_apic_wait_icr_idle<A: ApicAccess + ?Sized>(apic: &mut A) -> u32 {
    let mut try_count: u64 = 0;
    loop {
        let apic_icr = apic.read(apicdef::APIC_ICR) & apicdef::APIC_ICR_BUSY;
        if apic_icr != 0 {
            // C: `if (try_count++ > 0x20000) return apic_icr;`
            if try_count > 0x20000 {
                return apic_icr;
            }
            try_count += 1;
        } else {
            break;
        }
    }
    0
}

/// `native_apic_icr_write(low, id)` (apic.c:225-233): the xAPIC
/// memory-driver ICR pair — ICR2 = `SET_XAPIC_DEST_FIELD(id)` FIRST,
/// then ICR = `low` (the write that starts delivery; QEMU v11.1.4
/// apic.c case 0x30 reads `dest = (icr[1] >> 24) & 0xff`). The
/// `local_irq_save` critical section is the payload's
/// single-BSP-boot context (recorded; the AP never kicks).
pub fn apic_icr_write<A: ApicAccess + ?Sized>(apic: &mut A, low: u32, id: u32) {
    apic.write(apicdef::APIC_ICR2, apicdef::set_xapic_dest_field(id));
    apic.write(apicdef::APIC_ICR, low);
}

/// `send_init_sequence` (smpboot.c:843-865): the ESR paranoia legs,
/// the INIT-assert write (`APIC_INT_LEVELTRIG | APIC_INT_ASSERT |
/// APIC_DM_INIT`), `safe_apic_wait_icr_idle`,
/// `udelay(init_udelay)` (0 on the fixture — the AMD family 0xF leg
/// of `smp_set_init_udelay`, smpboot.c:823-839), the INIT-deassert
/// write (LEVELTRIG without ASSERT — QEMU v11.1.4 apic.c:676-686
/// recognizes the falling edge and only re-syncs arb ids) and the
/// final idle wait. The delay is injected (the payload's LIVE
/// `delay_tsc` over the F.6b `loops_per_jiffy`).
pub fn send_init_sequence<A: ApicAccess + ?Sized, D: FnMut(u32)>(
    apic: &mut A,
    phys_apicid: u32,
    maxlvt: u32,
    integrated: bool,
    init_udelay: u32,
    mut udelay: D,
) {
    // :848-854 `if (APIC_INTEGRATED(boot_cpu_apic_version))` with the
    // maxlvt > 3 Pentium-3AP arm.
    if integrated {
        if maxlvt > 3 {
            apic.write(apicdef::APIC_ESR, 0);
        }
        apic.read(apicdef::APIC_ESR);
    }

    // :856-857 assert INIT on the target CPU.
    apic_icr_write(
        apic,
        apicdef::APIC_INT_LEVELTRIG | apicdef::APIC_INT_ASSERT | apicdef::APIC_DM_INIT,
        phys_apicid,
    );
    safe_apic_wait_icr_idle(apic);

    // :862 udelay(init_udelay) — a no-op delay at init_udelay == 0.
    udelay(init_udelay);

    // :864-865 deassert INIT.
    apic_icr_write(
        apic,
        apicdef::APIC_INT_LEVELTRIG | apicdef::APIC_DM_INIT,
        phys_apicid,
    );
    safe_apic_wait_icr_idle(apic);
}

/// The `wakeup_secondary_cpu_via_init` return (smpboot.c:953): the
/// C `send_status | accept_status` delivery-error pair — 0 on the
/// golden path; a nonzero leg is C's
/// `pr_err("APIC never delivered???")`/`pr_err("APIC delivery
/// error (%lx)")` domain (payload: fail-loud, never a silent boot).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct WakeupOutcome {
    pub send_status: u32,
    pub accept_status: u32,
}

/// `wakeup_secondary_cpu_via_init(phys_apicid, start_eip, cpu)`
/// (smpboot.c:868-953): the INIT sequence, the
/// `APIC_INTEGRATED(boot_cpu_apic_version)` num_starts gate
/// (:884-888), and the STARTUP loop writing
/// `APIC_DM_STARTUP | (start_eip >> 12)` with the `init_udelay == 0`
/// `udelay(10)`/`udelay(10)` timing legs (:920-937) and the ESR
/// accept-status read `& 0xEF` (:938). `preempt_disable`/`mb` are
/// the payload's single-BSP MMIO-ordered context (recorded).
pub fn wakeup_secondary_cpu_via_init<A: ApicAccess + ?Sized, D: FnMut(u32)>(
    apic: &mut A,
    phys_apicid: u32,
    start_eip: u64,
    integrated: bool,
    init_udelay: u32,
    mut udelay: D,
) -> WakeupOutcome {
    let maxlvt = apicdef::get_apic_maxlvt(apic.read(apicdef::APIC_LVR));
    send_init_sequence(
        apic,
        phys_apicid,
        maxlvt,
        integrated,
        init_udelay,
        &mut udelay,
    );

    let num_starts: u32 = if integrated { 2 } else { 0 };

    let mut send_status = 0u32;
    let mut accept_status = 0u32;
    for _j in 1..=num_starts {
        // :899-902 the per-loop ESR paranoia.
        if maxlvt > 3 {
            apic.write(apicdef::APIC_ESR, 0);
        }
        apic.read(apicdef::APIC_ESR);

        // :919-921 the STARTUP IPI: vector = start_eip >> 12.
        apic_icr_write(
            apic,
            apicdef::APIC_DM_STARTUP | ((start_eip >> 12) as u32 & apicdef::APIC_VECTOR_MASK),
            phys_apicid,
        );

        // :926 + :923/:925 `send_status = safe_apic_wait_icr_idle()`
        // bracketed by the accept-window delays.
        udelay(if init_udelay == 0 { 10 } else { 300 });
        send_status = safe_apic_wait_icr_idle(apic);
        udelay(if init_udelay == 0 { 10 } else { 200 });

        accept_status = apic.read(apicdef::APIC_ESR) & 0xEF;
        if send_status != 0 || accept_status != 0 {
            break;
        }
    }
    WakeupOutcome {
        send_status,
        accept_status,
    }
}
