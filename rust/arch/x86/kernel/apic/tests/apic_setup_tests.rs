//! F.7a — the `setup_local_APIC()` state-machine cells over the full
//! LAPIC register-file mock (the boot-CPU xAPIC golden sequence, the
//! C branch legs, and the ISR/EOI sweep).

use apic::apicdef::*;
use apic::{setup_local_apic, ApicAccess, ExtNmi, LocalApicInit};

/// A full LAPIC register file (offset-indexed u32 regs over
/// 0x00..0x3ff with the C 0x10 stride) seeded with the QEMU xAPIC
/// values the golden BSP boots with: SPIV 0xff (interface DISABLED —
/// the firmware never enabled it), LVT0/LVT1 reset MASKED,
/// LDR/DFR/TASKPRI 0, ISR/IRR clean. Stale ISR bits are held by the
/// mock and clear on the first EOI (hardware semantics).
struct MockApic {
    regs: [u32; 0x400 / 4],
    pub eoi_count: u32,
    pub log: Vec<(u16, u32)>,
    pending_isr: [u32; APIC_ISR_NR],
    isr_cleared: bool,
}

impl MockApic {
    fn qemu_reset() -> Self {
        let mut m = MockApic {
            regs: [0; 0x400 / 4],
            eoi_count: 0,
            log: Vec::new(),
            pending_isr: [0; APIC_ISR_NR],
            isr_cleared: false,
        };
        m.regs[APIC_SPIV as usize / 4] = 0x0ff;
        m.regs[APIC_LVT0 as usize / 4] = APIC_LVT_MASKED;
        m.regs[APIC_LVT1 as usize / 4] = APIC_LVT_MASKED;
        m
    }
    fn with_stale_isr(mut self, reg: usize, bits: u32) -> Self {
        self.pending_isr[reg] = bits;
        self
    }
    fn set(&mut self, reg: u16, val: u32) {
        self.regs[reg as usize / 4] = val;
    }
}

impl ApicAccess for MockApic {
    fn read(&mut self, reg: u16) -> u32 {
        let r = reg as usize;
        if (APIC_ISR as usize..APIC_ISR as usize + APIC_ISR_NR * 0x10).contains(&r) {
            let i = (r - APIC_ISR as usize) / 0x10;
            return if self.isr_cleared {
                0
            } else {
                self.pending_isr[i]
            };
        }
        self.regs[reg as usize / 4]
    }
    fn write(&mut self, reg: u16, val: u32) {
        self.log.push((reg, val));
        self.regs[reg as usize / 4] = val;
    }
    fn eoi(&mut self) {
        self.eoi_count += 1;
        self.isr_cleared = true;
    }
}

#[test]
fn golden_bsp_sequence_and_state() {
    let mut m = MockApic::qemu_reset();
    let st = setup_local_apic(&mut m, &LocalApicInit::bsp_default());
    // The write ORDER mirrors apic.c:1534-1641: SPIV, DFR, LDR,
    // TASKPRI, SPIV, LVT0, LVT1.
    let regs: Vec<u16> = m.log.iter().map(|(r, _)| *r).collect();
    assert_eq!(
        regs,
        vec![
            APIC_SPIV,
            APIC_DFR,
            APIC_LDR,
            APIC_TASKPRI,
            APIC_SPIV,
            APIC_LVT0,
            APIC_LVT1
        ]
    );
    // Step 1: the ENABLED bit cleared from the 0xff reset value.
    assert_eq!(st.spiv_soft_off, 0x0ff);
    assert_eq!(m.log[0].1, 0x0ff);
    // LDR/DFR: flat mode, logical id 1<<0 at bits 24-31
    // (default_init_apic_ldr, apic_common.c:34-42).
    assert_eq!(st.dfr, APIC_DFR_FLAT);
    assert_eq!(st.ldr, 1 << 24);
    // TASKPRI = 0x10 (the C initial value, apic.c:1554-1557).
    assert_eq!(st.taskpri, 0x10);
    // SVR: the FOCUS bit preserved from the read (0 here), ENABLED
    // + the spurious vector 0xff.
    assert_eq!(st.svr, 0x1ff);
    // LVT0: the reset value WAS masked (pre_mask != 0), pic_mode
    // off, IOAPIC enabled → the MASKED-ExtINT branch (apic.c:1612).
    assert_eq!(st.lvt0_pre_mask, APIC_LVT_MASKED);
    assert!(!st.extint_enabled);
    assert_eq!(st.lvt0, APIC_DM_EXTINT | APIC_LVT_MASKED); // 0x10700
                                                           // LVT1: extnmi == BSP at cpu 0 → UNMASKED NMI (apic.c:1632).
    assert_eq!(st.lvt1, APIC_DM_NMI); // 0x400
    assert!(!st.isr_stale() && !st.irr_stale());
    assert_eq!(m.eoi_count, 0);
}

#[test]
fn unmasked_lvt0_reset_enables_extint() {
    // The other C branch: firmware left LVT0 UNMASKED → the `!value`
    // condition takes the enabled-ExtINT write.
    let mut m = MockApic::qemu_reset();
    m.set(APIC_LVT0, 0);
    let st = setup_local_apic(&mut m, &LocalApicInit::bsp_default());
    assert_eq!(st.lvt0_pre_mask, 0);
    assert!(st.extint_enabled);
    assert_eq!(st.lvt0, APIC_DM_EXTINT);
}

#[test]
fn non_bsp_cpu_always_masks_lvt0_and_nmi() {
    let mut m = MockApic::qemu_reset();
    let init = LocalApicInit {
        cpu: 1,
        pic_mode: false,
        ioapic_is_disabled: false,
        extnmi: ExtNmi::Bsp,
    };
    let st = setup_local_apic(&mut m, &init);
    assert!(!st.extint_enabled); // the `!cpu` term of the C condition
    assert_eq!(st.lvt0, APIC_DM_EXTINT | APIC_LVT_MASKED);
    // BSP-only extnmi: cpu 1 gets the MASKED NMI.
    assert_eq!(st.lvt1, APIC_DM_NMI | APIC_LVT_MASKED);
    assert_eq!(st.ldr, 1 << 25); // SET_APIC_LOGICAL_ID(1 << cpu)
}

#[test]
fn extnmi_all_and_none_legs() {
    let init_all = LocalApicInit {
        extnmi: ExtNmi::All,
        ..LocalApicInit::bsp_default()
    };
    let init_none = LocalApicInit {
        extnmi: ExtNmi::None,
        ..LocalApicInit::bsp_default()
    };
    let mut m = MockApic::qemu_reset();
    assert_eq!(setup_local_apic(&mut m, &init_all).lvt1, APIC_DM_NMI);
    let mut m = MockApic::qemu_reset();
    assert_eq!(
        setup_local_apic(&mut m, &init_none).lvt1,
        APIC_DM_NMI | APIC_LVT_MASKED
    );
}

#[test]
fn ioapic_disabled_enables_extint_on_bsp() {
    // The third branch term: `ioapic_is_disabled` → ExtINT enabled
    // even though the reset LVT0 was masked.
    let mut m = MockApic::qemu_reset();
    let init = LocalApicInit {
        ioapic_is_disabled: true,
        ..LocalApicInit::bsp_default()
    };
    let st = setup_local_apic(&mut m, &init);
    assert!(st.extint_enabled);
    assert_eq!(st.lvt0, APIC_DM_EXTINT);
}

#[test]
fn stale_isr_gets_one_eoi_per_bit() {
    // Two ISR bits in one reg → exactly TWO EOIs and a clean
    // re-read (C for_each_set_bit + the re-read leg, apic.c:
    // 1445-1473).
    let mut m = MockApic::qemu_reset().with_stale_isr(5, (1 << 3) | (1 << 9));
    let st = setup_local_apic(&mut m, &LocalApicInit::bsp_default());
    assert_eq!(m.eoi_count, 2);
    assert!(!st.isr_stale());
    assert_eq!(st.irr, [0u32; APIC_ISR_NR]);
}

#[test]
fn focus_bit_survives_the_spiv_rewrites() {
    // The X86_32-only FOCUS_DISABLED clear must NOT happen: bit 9
    // carries through both SPIV read-modify-writes.
    let mut m = MockApic::qemu_reset();
    m.set(APIC_SPIV, 0xff | APIC_SPIV_FOCUS_DISABLED);
    let st = setup_local_apic(&mut m, &LocalApicInit::bsp_default());
    assert_eq!(st.svr, 0x1ff | APIC_SPIV_FOCUS_DISABLED);
    assert_eq!(st.spiv_soft_off, 0xff | APIC_SPIV_FOCUS_DISABLED);
}

#[test]
fn lapic_version_and_maxlvt_decode_lvr() {
    // The QEMU LAPIC LVR: version 0x14, maxlvt 5 (0x00050014).
    let mut m = MockApic::qemu_reset();
    m.set(APIC_LVR, 0x0005_0014);
    assert_eq!(apic::lapic_get_maxlvt(&mut m), 5);
    assert_eq!(get_apic_version(0x0005_0014), 0x14);
}
