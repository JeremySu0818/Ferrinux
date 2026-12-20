//! F.21: the `send_init_sequence` / `wakeup_secondary_cpu_via_init`
//! MMIO trace contract (arch/x86/kernel/smpboot.c:843-953, the
//! design docs/design/f21-ap-bringup.md §2/§5.3 pins). The register
//! order, the exact ICR words, the ICR2-before-ICR pairing, the
//! ×2 SIPI count and the delay legs are pinned per the QEMU
//! v11.1.4 dispatch (hw/intc/apic.c case 0x30: dest = icr[1]>>24,
//! mode = icr[0] bits 8-10, vector = bits 0-7).
//!
//! Run: `cargo test -p apic --test f21_wakeup_tests`.

use apic::apicdef::{
    APIC_DM_INIT, APIC_DM_STARTUP, APIC_ESR, APIC_ICR, APIC_ICR2, APIC_ICR_BUSY,
    APIC_INT_ASSERT, APIC_INT_LEVELTRIG, apic_integrated, get_apic_maxlvt, get_apic_version,
};
use apic::{safe_apic_wait_icr_idle, wakeup_secondary_cpu_via_init, WakeupOutcome};

/// Register-file mock recording the READ/WRITE event sequence (the
/// ICR-idle polls are reads; the ESR legs alternate). The LVR read
/// returns the QEMU local APIC: version 0x10, maxlvt 5.
struct MockApic {
    events: Vec<(&'static str, u16, u32)>,
    /// The pinned LVR (0x00050010 = QEMU's: maxlvt 5, version 0x10).
    lvr: u32,
    /// When set, the ICR read always shows BUSY (the send-stuck arm).
    icr_busy: bool,
    /// The ESR read value (the accept-status arm).
    esr: u32,
}

impl MockApic {
    fn new() -> Self {
        Self {
            events: Vec::new(),
            lvr: 0x0005_0010,
            icr_busy: false,
            esr: 0,
        }
    }
}

impl apic::ApicAccess for MockApic {
    fn read(&mut self, reg: u16) -> u32 {
        self.events.push(("r", reg, 0));
        if reg == APIC_ICR {
            return if self.icr_busy { APIC_ICR_BUSY } else { 0 };
        }
        if reg == APIC_ESR {
            return self.esr;
        }
        self.lvr
    }
    fn write(&mut self, reg: u16, val: u32) {
        self.events.push(("w", reg, val));
    }
}

/// The golden-path trace: integrated APIC (LVR version 0x10 ->
/// `APIC_INTEGRATED` true -> ESR paranoia arms with maxlvt 5 > 3),
/// `init_udelay = 0` (the AMD family 0xF leg), apicid 1, SIPI vector
/// 9 (start_eip 0x9000, the payload trampoline page). Exact
/// smpboot.c statement order.
#[test]
fn wakeup_via_init_golden_trace_is_faithful() {
    assert!(apic_integrated(get_apic_version(0x0005_0010)));
    assert_eq!(get_apic_maxlvt(0x0005_0010), 5);

    let mut apic = MockApic::new();
    let mut delays: Vec<u32> = Vec::new();
    let out = wakeup_secondary_cpu_via_init(
        &mut apic,
        1,
        0x9000,
        true,
        0,
        |us| delays.push(us),
    );
    assert_eq!(
        out,
        WakeupOutcome {
            send_status: 0,
            accept_status: 0
        }
    );

    // The delay legs: send_init_sequence udelay(init_udelay = 0),
    // then per SIPI: udelay(10) / udelay(10) (the init_udelay == 0
    // arms, smpboot.c:923-933).
    assert_eq!(delays, vec![0, 10, 10, 10, 10]);

    // The full register event trace.
    let writes: Vec<(u16, u32)> = apic
        .events
        .iter()
        .filter(|e| e.0 == "w")
        .map(|e| (e.1, e.2))
        .collect();
    assert_eq!(
        writes,
        vec![
            // send_init_sequence: ESR clear (maxlvt > 3), then the
            // INIT-assert pair.
            (APIC_ESR, 0),
            (APIC_ICR2, 1 << 24),
            (APIC_ICR, APIC_INT_LEVELTRIG | APIC_INT_ASSERT | APIC_DM_INIT),
            // INIT-deassert pair.
            (APIC_ICR2, 1 << 24),
            (APIC_ICR, APIC_INT_LEVELTRIG | APIC_DM_INIT),
            // SIPI #1: ESR clear, then the startup pair.
            (APIC_ESR, 0),
            (APIC_ICR2, 1 << 24),
            (APIC_ICR, APIC_DM_STARTUP | 9),
            // SIPI #2.
            (APIC_ESR, 0),
            (APIC_ICR2, 1 << 24),
            (APIC_ICR, APIC_DM_STARTUP | 9),
        ]
    );
    // The exact ICR words (apicdef.h:85/86/96/97 encodings).
    assert_eq!(APIC_INT_LEVELTRIG | APIC_INT_ASSERT | APIC_DM_INIT, 0xC500);
    assert_eq!(APIC_INT_LEVELTRIG | APIC_DM_INIT, 0x8500);
    assert_eq!(APIC_DM_STARTUP | 9, 0x0609);

    // Reads: LVR (maxlvt) x1; ESR legs: the init sequence reads ESR
    // once (after the conditional clear, smpboot.c:852-853), each
    // SIPI iteration reads twice (clear read + accept-status read).
    let esr_reads = apic
        .events
        .iter()
        .filter(|e| e.0 == "r" && e.1 == APIC_ESR)
        .count();
    assert_eq!(esr_reads, 1 + 2 * 2);
    assert_eq!(
        apic.events
            .iter()
            .filter(|e| e.0 == "r" && e.1 != APIC_ESR && e.1 != APIC_ICR)
            .count(),
        1,
        "one LVR read"
    );
}

/// The delivery-error arms (smpboot.c:926-941): a stuck ICR breaks
/// the SIPI loop after the first STARTUP and returns the send
/// status; a pending ESR breaks after the accept read. C renders
/// these as `pr_err("APIC never delivered???")`/
/// `pr_err("APIC delivery error (%lx)")` — the payload fails loud.
#[test]
fn wakeup_via_init_error_arms_report_status_and_stop_the_loop() {
    let mut apic = MockApic {
        icr_busy: true,
        ..MockApic::new()
    };
    let out = wakeup_secondary_cpu_via_init(&mut apic, 2, 0x9000, true, 0, |_| {});
    assert_eq!(out.send_status, APIC_ICR_BUSY);
    assert_eq!(out.accept_status, 0);
    let sipis = apic
        .events
        .iter()
        .filter(|e| e.0 == "w" && e.1 == APIC_ICR && (e.2 & 0x700) == APIC_DM_STARTUP)
        .count();
    assert_eq!(sipis, 1, "the error arm breaks the x2 loop");

    let mut apic = MockApic {
        esr: 0x20,
        ..MockApic::new()
    };
    let out = wakeup_secondary_cpu_via_init(&mut apic, 3, 0x9000, true, 0, |_| {});
    assert_eq!(out.accept_status, 0x20);
    let sipis = apic
        .events
        .iter()
        // The STARTUP writes: vector 0x609 has DM bits 0x600.
        .filter(|e| e.0 == "w" && e.1 == APIC_ICR && e.2 == APIC_DM_STARTUP | 9)
        .count();
    assert_eq!(sipis, 1, "the accept arm breaks the x2 loop");
}

/// The non-integrated APIC (the `APIC_INTEGRATED(version)` false
/// leg, apicdef.h:38): no ESR paranoia, num_starts = 0 — the INIT
/// sequence still runs (C sends it unconditionally) but NO SIPI can
/// be delivered (the payload's fail-loud gate keys on this same
/// `integrated` flag before the wait).
#[test]
fn non_integrated_apic_sends_init_but_no_startup() {
    assert!(!apic_integrated(0x0F));
    let mut apic = MockApic::new();
    let out = wakeup_secondary_cpu_via_init(&mut apic, 1, 0x9000, false, 0, |_| {});
    assert_eq!(
        out,
        WakeupOutcome {
            send_status: 0,
            accept_status: 0
        }
    );
    let writes: Vec<(u16, u32)> = apic
        .events
        .iter()
        .filter(|e| e.0 == "w")
        .map(|e| (e.1, e.2))
        .collect();
    assert_eq!(
        writes,
        vec![
            (APIC_ICR2, 1 << 24),
            (APIC_ICR, APIC_INT_LEVELTRIG | APIC_INT_ASSERT | APIC_DM_INIT),
            (APIC_ICR2, 1 << 24),
            (APIC_ICR, APIC_INT_LEVELTRIG | APIC_DM_INIT),
        ]
    );
}

/// `safe_apic_wait_icr_idle`: idle returns 0 immediately; the
/// always-busy arm exits through the bounded `try_count > 0x20000`
/// give-up with the stuck bit (never an infinite host loop).
#[test]
fn icr_idle_wait_is_bounded_and_faithful() {
    let mut apic = MockApic::new();
    assert_eq!(safe_apic_wait_icr_idle(&mut apic), 0);

    let mut apic = MockApic {
        icr_busy: true,
        ..MockApic::new()
    };
    assert_eq!(safe_apic_wait_icr_idle(&mut apic), APIC_ICR_BUSY);
    let polls = apic
        .events
        .iter()
        .filter(|e| e.0 == "r" && e.1 == APIC_ICR)
        .count();
    assert_eq!(polls, 0x20001 + 1, "C's try_count > 0x20000 bound");
}
