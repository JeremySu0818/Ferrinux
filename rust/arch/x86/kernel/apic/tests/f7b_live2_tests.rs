// SPDX-License-Identifier: GPL-2.0-only
//! F.7b-live-2 — host cells for the LIVE `setup_IO_APIC` legs the
//! payload runs over the real `IrqMatrix`: the MADT-era probe
//! bookkeeping (five INT_SRC_OVRs + `mp_config_acpi_legacy_irqs`'
//! ten identity entries = the golden 15-entry `mp_irqs`, the
//! `isa_irq_to_gsi` INVALIDation of the cascade line), the
//! `setup_IO_APIC` :2279 `io_apic_irqs` mask, `mp_irqdomain_create`'s
//! `ioapic_dynirq_base` raise, the `pin_2_irq` legacy mapping for
//! every golden pin, and the era-2 vector legs (virq0 PINNED at 0x30
//! with ZERO matrix ops; the fourteen identity pins each
//! free(0x30+irq)+reserve() — the re-anchored corpus op stream,
//! docs/evidence/f7b-live2-era2-experiment-20261219/) driven through
//! the REAL crate functions, plus the check_timer-era
//! `x86_vector_activate` pinned pair, `modern_apic()` and the
//! dead-leg `sync_Arb_IDs()`.
use std::path::Path;

use apic::apicdef::{APIC_DEST_ALLINC, APIC_DM_INIT, APIC_ICR, APIC_ICR_BUSY, APIC_INT_LEVELTRIG};
use apic::ioapic::*;
use apic::vector::*;
use apic::{modern_apic, sync_arb_ids, ApicAccess, CpuVendor, SyncArbOutcome};
use irq_matrix::{Cpumask, IrqMatrix, MatrixError};
use x86_irq::{VectorTable, VECTOR_SHUTDOWN, VECTOR_UNUSED};

const CPUS: usize = 4;
const WORDS: usize = 256 / 64;

fn scenarios_path() -> Option<String> {
    let p = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../../tools/oracle/irq-matrix/out/boot_scenarios.txt"
    );
    if Path::new(p).exists() {
        Some(p.to_string())
    } else {
        None
    }
}

/// The frozen QEMU q35 IOAPIC (id 0 @ 0xFEC00000, version 0x20,
/// 24 entries → GSI 0-23) — the same device shape as
/// `ioapic_tests.rs`, kept minimal here (the era-2 legs touch no
/// RTEs).
struct MockIoapic {
    id_reg: u32,
    ver_reg: u32,
}

impl IoApicAccess for MockIoapic {
    fn read_reg(&mut self, reg: u8) -> u32 {
        match reg {
            IOAPIC_REG_ID => self.id_reg,
            IOAPIC_REG_VER => self.ver_reg,
            0x02 => 0,
            _ => 0,
        }
    }
    fn write_reg(&mut self, _reg: u8, _value: u32) {}
    fn eoi(&mut self, _vector: u32) {}
    fn data_read(&mut self) {}
}

/// The golden probe sequence: `mp_register_ioapic` + the five MADT
/// `acpi_parse_int_src_ovr` legs (bus_irq/GSI/`inti_flags` from the
/// f7b-live debug dump; the `isa_irq_to_gsi` bookkeeping of
/// `mp_override_legacy_irq` boot.c:399-401 rides with each) +
/// `mp_config_acpi_legacy_irqs` (boot.c:1236, AFTER the override
/// pass) — the state the FEXPR experiment recorded as the 15-entry
/// `mp_irqs` table.
fn golden_probe_tables() -> MpTables<1, 16> {
    let mut io = MockIoapic {
        id_reg: 0,
        ver_reg: (23 << 16) | 0x20,
    };
    let mut t = MpTables::<1, 16>::new();
    t.isa_bus_not_pci = true; // boot.c:1124 (MADT walk)
    t.mp_register_ioapic(&mut io, 0, 0xFEC0_0000, 0).unwrap();
    for (src, gsi, flags) in [
        (0u32, 2u32, 0x0u16),
        (5, 5, 0xd),
        (9, 9, 0xd),
        (10, 10, 0xd),
        (11, 11, 0xd),
    ] {
        t.mp_override_legacy_irq_map(src, gsi);
        t.mp_register_irq(MpIrq {
            srcbus: MP_ISA_BUS,
            srcbusirq: src as u8,
            dstapic: 0,
            dstirq: gsi as u8,
            irqtype: MP_INT,
            irqflag: flags,
        })
        .unwrap();
    }
    t.mp_config_acpi_legacy_irqs().unwrap();
    t
}

/// The era-2 finding 1: the golden `mp_irqs` is FIFTEEN entries —
/// five MADT overrides (MADT order) plus ten `mp_config_acpi_legacy_irqs`
/// identity lines (ascending ISA order, `irqflag = 0` "Conforming",
/// boot.c:1169) — NOT the five the pre-experiment model pinned. The
/// cascade line 2 is the discriminator: the 0→2 override INVALIDated
/// `isa_irq_to_gsi[2]`, so `acpi_isa_irq_to_gsi(2)` fails and NO
/// ISA-2 entry is ever registered.
#[test]
fn golden_probe_builds_the_fifteen_entry_mp_irqs() {
    let t = golden_probe_tables();
    assert_eq!(t.mp_irq_entries, 15);
    let golden: [(u8, u8, u16); 15] = [
        // the five INT_SRC_OVRs, MADT order:
        (0, 2, 0x0),
        (5, 5, 0xd),
        (9, 9, 0xd),
        (10, 10, 0xd),
        (11, 11, 0xd),
        // the ten identity lines, ascending (isa 2 MISSING —
        // INVALIDated by the timer override):
        (1, 1, 0),
        (3, 3, 0),
        (4, 4, 0),
        (6, 6, 0),
        (7, 7, 0),
        (8, 8, 0),
        (12, 12, 0),
        (13, 13, 0),
        (14, 14, 0),
        (15, 15, 0),
    ];
    for (i, (isa, pin, flag)) in golden.into_iter().enumerate() {
        let e = t.mp_irqs[i];
        assert_eq!(
            (
                e.srcbus,
                e.srcbusirq,
                e.dstapic,
                e.dstirq,
                e.irqtype,
                e.irqflag
            ),
            (MP_ISA_BUS, isa, 0, pin, MP_INT, flag),
            "mp_irqs[{i}]"
        );
    }
    // The isa_irq_to_gsi end state (boot.c:104-106 identity minus
    // the override bookkeeping): line 0 → GSI 2, line 2 INVALID,
    // the rest identity (the 5/9/10/11 identity overrides re-stamp
    // their own line after the INVALIDate, ending unchanged).
    let expect = [
        2u32,
        1,
        INVALID_ACPI_IRQ,
        3,
        4,
        5,
        6,
        7,
        8,
        9,
        10,
        11,
        12,
        13,
        14,
        15,
    ];
    assert_eq!(t.isa_irq_to_gsi, expect);
    assert_eq!(t.acpi_isa_irq_to_gsi(0), Some(2));
    assert_eq!(
        t.acpi_isa_irq_to_gsi(2),
        None,
        "the cascade line is INVALID"
    );
    assert_eq!(t.acpi_isa_irq_to_gsi(16), None);
    // The golden `..TIMER` inputs survive the full probe unchanged
    // (io_apic.c:2080-2081).
    assert_eq!(t.find_isa_irq_pin(0, MP_INT), 2);
    assert_eq!(t.find_isa_irq_apic(0, MP_INT), 0);
    assert_eq!(t.find_isa_irq_pin(0, MP_EXTINT), -1, "no ExtINT source");
}

/// The FEXPR pin→idx map: `find_irq_entry`'s first-match scan over
/// the fifteen entries, per pin — the era-2 README table. Pin 0 is
/// NOT connected (the "apic 0 pin 0 not connected" verbose leg), and
/// pins 16-23 have no `mp_irqs` entry (the 24-pin loop skips them).
#[test]
fn golden_pin_to_entry_map_and_unconnected_pins() {
    let t = golden_probe_tables();
    let map: [(u8, i32); 15] = [
        (1, 5),
        (2, 0),
        (3, 6),
        (4, 7),
        (5, 1),
        (6, 8),
        (7, 9),
        (8, 10),
        (9, 2),
        (10, 3),
        (11, 4),
        (12, 11),
        (13, 12),
        (14, 13),
        (15, 14),
    ];
    for (pin, idx) in map {
        assert_eq!(t.find_irq_entry(0, pin, MP_INT), idx, "pin {pin}");
    }
    assert_eq!(t.find_irq_entry(0, 0, MP_INT), -1, "pin 0 not connected");
    for pin in 16..24u8 {
        assert_eq!(t.find_irq_entry(0, pin, MP_INT), -1, "pin {pin}");
    }
}

/// `pin_2_irq` + `mp_map_pin_to_irq`'s legacy arm per golden pin:
/// `virq = srcbusirq` (pin2 → ISA 0 — the override), `gsi = pin`
/// (identity GSI range), the attr decode through
/// `irq_is_level`/`irq_active_low` (`is_level` TRUE only on the four
/// 0xd entries — pins 5/9/10/11; `active_low` false everywhere, the
/// 0xd polarity is ACTIVE_HIGH and the 0x0 ISA default on a NOT-PCI
/// bus is high-active), and the unconnected pins as `Ok(None)`.
#[test]
fn pin_2_irq_legacy_maps_the_golden_pins() {
    let t = golden_probe_tables();
    let map: [(u8, usize); 15] = [
        (1, 5),
        (2, 0),
        (3, 6),
        (4, 7),
        (5, 1),
        (6, 8),
        (7, 9),
        (8, 10),
        (9, 2),
        (10, 3),
        (11, 4),
        (12, 11),
        (13, 12),
        (14, 13),
        (15, 14),
    ];
    for (pin, idx) in map {
        let m = t
            .pin_2_irq_legacy(0, pin)
            .expect("golden pin maps")
            .expect("golden pin connected");
        assert_eq!(m.idx, idx, "pin {pin} entry index");
        assert_eq!(m.virq, t.mp_irqs[idx].srcbusirq as u32, "pin {pin} virq");
        assert_eq!(m.gsi, u32::from(pin), "pin {pin} gsi");
        assert_eq!(
            m.is_level,
            matches!(pin, 5 | 9 | 10 | 11),
            "pin {pin} trigger"
        );
        assert!(!m.active_low, "pin {pin} polarity");
        assert!(!m.trig_warn && !m.pol_warn, "no reserved-flag warnings");
    }
    // Pin 2 is the TIMER pin and maps to virq 0 (the override).
    let m = t.pin_2_irq_legacy(0, 2).unwrap().unwrap();
    assert_eq!(m.virq, 0);
    // Unconnected: the `mp_map_pin_to_irq` `idx < 0` verbose leg.
    assert!(t.pin_2_irq_legacy(0, 0).unwrap().is_none());
    assert!(t.pin_2_irq_legacy(0, 17).unwrap().is_none());
}

/// The `PIC_CASCADE_IR` refusal (`mp_map_pin_to_irq` :971-978
/// -EINVAL): only reachable on a table where an ISA-2 entry EXISTS
/// (no 0→2 override INVALIDation) — modeled on a synthetic
/// no-override probe; the golden table can never take it (verified
/// by the pin-2 cell above resolving to virq 0).
#[test]
fn cascade_pin_entry_refuses_with_einval_model() {
    let mut io = MockIoapic {
        id_reg: 0,
        ver_reg: (23 << 16) | 0x20,
    };
    let mut t = MpTables::<1, 16>::new();
    t.isa_bus_not_pci = true;
    t.mp_register_ioapic(&mut io, 0, 0xFEC0_0000, 0).unwrap();
    // NO mp_override_legacy_irq_map — a raw identity ISA-2 entry
    // (an MPC-table-style BIOS without the timer override).
    t.mp_register_irq(MpIrq {
        srcbus: MP_ISA_BUS,
        srcbusirq: 2,
        dstapic: 0,
        dstirq: 2,
        irqtype: MP_INT,
        irqflag: 0,
    })
    .unwrap();
    assert!(
        matches!(
            t.pin_2_irq_legacy(0, 2),
            Err(IoApicError::GsiRangeOverlap) // models the -EINVAL
        ),
        "the cascade entry must refuse"
    );
}

/// `setup_IO_APIC` :2279 + `IO_APIC_IRQ()` (io_apic.h:125): zero
/// before setup (every legacy irq FALSE — the static's initial
/// state); `~PIC_IRQS` with legacy irqs present (cascade bit 2
/// excluded, everything else included); `~0UL` with
/// `nr_legacy_irqs() == 0` (the PIC-less arm).
#[test]
fn io_apic_irqs_mask_arms() {
    let mut t = golden_probe_tables();
    // Pre-setup: the zero static — legacy lines are NOT ioapic irqs.
    for irq in 0..16u32 {
        assert!(!t.io_apic_irq(irq), "pre-mask {irq}");
    }
    t.setup_io_apic_irq_mask(16);
    assert_eq!(t.io_apic_irqs, !(1u64 << PIC_CASCADE_IR));
    assert!(t.io_apic_irq(0) && t.io_apic_irq(1));
    assert!(!t.io_apic_irq(2), "the cascade is excluded");
    for irq in 3..16 {
        assert!(t.io_apic_irq(irq), "{irq}");
    }
    assert!(t.io_apic_irq(16) && t.io_apic_irq(64), "the >= 16 arm");
    t.setup_io_apic_irq_mask(0);
    assert_eq!(t.io_apic_irqs, u64::MAX);
    assert!(t.io_apic_irq(2), "PIC-less arm includes the cascade");
}

/// `mp_irqdomain_create` (io_apic.c:2211-2256) LEGACY cfg: the
/// domain is marked created and `ioapic_dynirq_base` raises to
/// `gsi_end + 1 = 24` (:2252-2254 — the golden dynamic-allocation
/// floor); an INVALID-cfg ioapic returns 0 without raising (:2220);
/// the raise is a max, so a repeat is idempotent.
#[test]
fn mp_irqdomain_create_raises_dynirq_base() {
    let mut t = golden_probe_tables();
    assert_eq!(t.ioapic_dynirq_base, 0);
    t.mp_irqdomain_create(0).unwrap();
    assert!(t.ioapics[0].irqdomain_created);
    assert_eq!(t.ioapic_dynirq_base, 24);
    t.mp_irqdomain_create(0).unwrap();
    assert_eq!(t.ioapic_dynirq_base, 24, "max-raise is idempotent");

    // The IOAPIC_DOMAIN_INVALID arm: Ok without state effect.
    let mut io = MockIoapic {
        id_reg: 0,
        ver_reg: (23 << 16) | 0x20,
    };
    let mut t2 = MpTables::<2, 16>::new();
    t2.mp_register_ioapic(&mut io, 0, 0xFEC0_0000, 0).unwrap();
    t2.ioapics[0].domain_legacy = false;
    t2.mp_irqdomain_create(0).unwrap();
    assert!(!t2.ioapics[0].irqdomain_created);
    assert_eq!(t2.ioapic_dynirq_base, 0);
}

/// Replay the corpus boot prefix (the frozen oracle stream) directly
/// on the matrix: `alloc_irq_matrix(256, 32, 235)`, the 32
/// `lapic_assign_system_vectors` assigns, `online`, then the 15
/// legacy assigns (0x30..0x3f minus the 0x32 cascade) that the
/// era-2 `setup_IO_APIC_irqs` frees later release.
fn replay_boot_prefix(m: &mut IrqMatrix<CPUS, WORDS>) {
    let path = match scenarios_path() {
        Some(p) => p,
        None => {
            eprintln!(
                "SKIP: tools/oracle/irq-matrix/out/boot_scenarios.txt absent — \
                 run tools/oracle/irq-matrix/run.sh first"
            );
            return;
        }
    };
    let text = std::fs::read_to_string(&path).unwrap();
    for line in text.lines() {
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let mut it = line.split_whitespace();
        match it.next().unwrap() {
            "cpus" => {
                let n: usize = it.next().unwrap().parse().unwrap();
                assert_eq!(n, CPUS);
            }
            "alloc_matrix" => (), // the fixture IS the alloc
            "assign_system" => {
                let v: usize = it.next().unwrap().parse().unwrap();
                let replace = it.next().unwrap_or("replace=0") == "replace=1";
                m.assign_system(0, v, replace);
            }
            "online" => m.online(0),
            "assign" => {
                let v: usize = it.next().unwrap().parse().unwrap();
                m.assign(0, v);
            }
            // The era-2 setup_IO_APIC_irqs stream is driven HERE by
            // the crate functions, not by the corpus ops:
            "free" | "reserve" | "dump" => (),
            op => panic!("unexpected boot-scenario op {op:?}"),
        }
    }
}

/// The era-2 ground truth, driven by the REAL crate functions:
/// replay the boot prefix, then run `x86_vector_alloc_legacy` for
/// the fifteen mapped pins in `setup_IO_APIC_irqs` order — virq0
/// (pin2, `irqd_is_activated`) takes the PINNED arm with ZERO
/// matrix ops and no `vector_irq` write; each of the fourteen
/// identity pins takes `vector_configure_legacy`'s clear arm
/// (`free(0x30+irq, cpu0)` + the SHUTDOWN slot mark) followed by
/// `reserve_irq_vector_locked`'s global reservation + the
/// MANAGED_IRQ_SHUTDOWN hw-config (the FEXPR `cfgvec=239` that
/// makes `init_IO_APIC_traps` a NO-OP). The end folds equal the
/// era-2 re-anchored oracle: allocated 1, available 200, reserved
/// 14, AMAP word0 = bit 0x30 only.
#[test]
fn era2_setup_io_apic_irqs_replays_through_the_crate() {
    let mut m = IrqMatrix::<CPUS, WORDS>::new(256, 0x20, 0xeb);
    replay_boot_prefix(&mut m);
    if m.total_allocated == 0 {
        return; // corpus absent (replay_boot_prefix printed the SKIP)
    }
    // The boot prefix end state (era-1 oracle fold, pre-traps):
    // `allocated(0)` counts ONLY the 15 legacy assigns — the
    // `assign_system` legs are system-vector restorations that
    // never enter the per-cpu allocated stat (and 0x30 itself is
    // NOT system-marked; it enters via the plain `assign` op).
    assert_eq!(m.allocated(0), 15);
    assert_eq!(m.reserved(), 0);

    let mut vtable = VectorTable::new();
    let mut apicds = [ApicChipData::new(); 16];
    let mut can_reserve = [false; 16];

    // The pin order of the golden 24-pin loop (pin 0 unconnected,
    // pin 2 = virq 0 pinned, pins 3..15 = identity virq 3..15).
    let pins: [u8; 15] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];
    for &pin in &pins {
        let virq = if pin == 2 { 0 } else { u32::from(pin) };
        let activated = virq == 0; // the pre-MAP timer desc (FEXPR act=1)
        let (alloc_b, avail_b, resv_b, tot_b) = (
            m.allocated(0),
            m.available(0, false),
            m.reserved(),
            m.total_allocated,
        );
        let out = x86_vector_alloc_legacy(
            virq,
            activated,
            &mut apicds[virq as usize],
            &mut can_reserve[virq as usize],
            &mut m,
            &mut vtable,
        );
        if activated {
            // Era-2 finding 1/5: the PINNED arm is hardware-config
            // only — ZERO matrix ops and no slot write.
            assert!(!out.realloc, "virq0 pinned: no policy call");
            assert_eq!(m.allocated(0), alloc_b);
            assert_eq!(m.available(0, false), avail_b);
            assert_eq!(m.reserved(), resv_b);
            assert_eq!(m.total_allocated, tot_b);
            let a = apicds[0];
            assert_eq!(
                (a.vector, a.cpu, a.hw_cfg_vector, a.hw_cfg_dest_apicid),
                (0x30, 0, 0x30, 0)
            );
            assert!(!a.can_reserve && !a.has_reserved, "pinned never reserves");
            assert!(!can_reserve[0], "no IRQD_CAN_RESERVE stamp");
        } else {
            // The clear+reserve arm: exactly one free and one global
            // reservation per identity pin.
            assert!(out.realloc);
            assert_eq!(m.allocated(0), alloc_b - 1, "pin {pin} freed");
            assert_eq!(m.reserved(), resv_b + 1, "pin {pin} reserved");
            assert_eq!(m.total_allocated, tot_b - 1);
            let a = apicds[virq as usize];
            assert_eq!(a.vector, 0, "cleared");
            assert!(a.can_reserve && a.has_reserved && can_reserve[virq as usize]);
            assert_eq!(
                (a.hw_cfg_vector, a.hw_cfg_dest_apicid),
                (MANAGED_IRQ_SHUTDOWN_VECTOR, 0),
                "the init_IO_APIC_traps gate value"
            );
            assert_eq!(
                vtable.get(0x30 + usize::try_from(virq).unwrap()),
                VECTOR_SHUTDOWN
            );
        }
    }

    // The era-2 end folds (the FEXPR post_traps line, docs/evidence/
    // f7b-live2-era2-experiment-20261219/): ONLY 0x30 stays
    // allocated; the reservation pool holds the fourteen.
    assert_eq!(m.systembits_inalloc, 2);
    assert_eq!(m.allocated(0), 1);
    assert_eq!(m.reserved(), 14);
    assert_eq!(m.available(0, false), 200);
    assert_eq!(m.maps[0].alloc_map()[0], 0x0001_0000_0000_0000);
    // The cascade bit is SYSTEM-marked, never allocated; the
    // fourteen released vectors carry neither bit.
    assert_eq!(m.system_map()[0] >> 50 & 1, 1);
    assert_eq!(m.maps[0].alloc_map()[0] >> 50 & 1, 0);
    for irq in [1u8, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15] {
        let bit = 0x30 + usize::from(irq);
        assert_eq!(m.maps[0].alloc_map()[0] >> bit & 1, 0);
        assert_eq!(m.system_map()[0] >> bit & 1, 0);
    }
    // The vector_irq host-fixture state: the fourteen cleared
    // vectors carry SHUTDOWN; 0x30 was NEVER written by the crate
    // legs (the payload's init_IRQ prefill owns that slot — here the
    // host table is fresh, so it stays UNUSED) and 0x32 was never
    // touched (no entry, no cascade dispatch).
    for irq in [1u8, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15] {
        assert_eq!(vtable.get(0x30 + usize::from(irq)), VECTOR_SHUTDOWN);
    }
    assert_eq!(vtable.get(0x30), VECTOR_UNUSED);
    assert_eq!(vtable.get(0x32), VECTOR_UNUSED);
    // `init_IO_APIC_traps` NO-OP gate: every reserved pin's hw
    // config vector is 0xEF — `!cfg->vector` is FALSE, so
    // `make_8259A_irq` / `lapic_assign_legacy_vector` never run.
    for irq in [1u8, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15] {
        assert_eq!(apicds[usize::from(irq)].hw_cfg_vector, 0xEF);
    }
}

/// `modern_apic()` (apic.c:202-213) truth table. The golden q35
// family is AMD-family 0xf with the vLAPIC LVR version 0x14, so BOTH
/// arms return true and `sync_Arb_IDs` is DEAD on every boot of this
/// family (the pre-experiment "VER 0x10 ⇒ the leg runs" model is
/// superseded — the golden LVR is 0x0005_0014).
#[test]
fn modern_apic_truth_table() {
    // The golden family (both arms).
    assert!(modern_apic(CpuVendor::Amd, 0xf, 0x14));
    assert!(modern_apic(CpuVendor::Amd, 0xf, 0x10)); // family arm alone
    assert!(modern_apic(CpuVendor::Amd, 0xe, 0x14)); // version arm alone
    assert!(!modern_apic(CpuVendor::Amd, 0xe, 0x13)); // neither arm
    assert!(modern_apic(CpuVendor::Hygon, 0x0, 0x0));
    assert!(modern_apic(CpuVendor::Intel, 0x6, 0x14)); // version arm
    assert!(!modern_apic(CpuVendor::Intel, 0x6, 0x10)); // the OLD model's arm
    assert!(!modern_apic(CpuVendor::Other, 0x0, 0x13));
    assert!(modern_apic(CpuVendor::Other, 0x0, 0x1f));
}

/// A minimal LAPIC register stand-in for the `sync_Arb_IDs` cells.
struct MockApic {
    writes: Vec<(u16, u32)>,
    /// When set, the ICR read always shows BUSY (the bounded-wait
    /// out-of-model arm).
    icr_busy: bool,
}

impl MockApic {
    fn new() -> Self {
        Self {
            writes: Vec::new(),
            icr_busy: false,
        }
    }
}

impl ApicAccess for MockApic {
    fn read(&mut self, reg: u16) -> u32 {
        if reg == APIC_ICR && self.icr_busy {
            return APIC_ICR_BUSY;
        }
        0
    }
    fn write(&mut self, reg: u16, val: u32) {
        self.writes.push((reg, val));
    }
}

/// `sync_Arb_IDs()` (apic.c:1232-1249): the golden family's live
/// outcome is `SkippedModern` with ZERO register traffic (the
/// :1238-1239 `modern_apic() || vendor == AMD` return — both arms
/// hold, see the truth-table cell); the first-generation arm (only
/// reachable on hardware this family is not) is the ICR-idle wait
/// then the `ALLINC | LEVELTRIG | DM_INIT` broadcast; an always-busy
/// ICR reports the explicit out-of-model `Err`, never a silent skip.
#[test]
fn sync_arb_ids_live_leg_is_skipped_and_the_dead_leg_is_faithful() {
    // The golden position: setup_IO_APIC :2287 runs it only when
    // !modern_apic() — impossible here (modern_apic is const-true
    // for the family), so the payload's live gate reports Skipped.
    let mut apic = MockApic::new();
    let modern = modern_apic(CpuVendor::Amd, 0xf, 0x14);
    assert_eq!(
        sync_arb_ids(&mut apic, modern),
        Ok(SyncArbOutcome::SkippedModern)
    );
    assert!(apic.writes.is_empty(), "the dead leg never touches the ICR");

    // The first-generation arm (non-modern input — hardware the
    // golden family is not): the broadcast word
    // APIC_DEST_ALLINC | APIC_INT_LEVELTRIG | APIC_DM_INIT
    // (apic.c:1247 with apicdef.h:79/85/96 = 0x88500).
    let mut apic = MockApic::new();
    assert_eq!(
        sync_arb_ids(&mut apic, false),
        Ok(SyncArbOutcome::IcrBroadcast)
    );
    assert_eq!(
        apic.writes,
        vec![(
            APIC_ICR,
            APIC_DEST_ALLINC | APIC_INT_LEVELTRIG | APIC_DM_INIT
        )]
    );
    assert_eq!(
        APIC_DEST_ALLINC | APIC_INT_LEVELTRIG | APIC_DM_INIT,
        0x0008_8500
    );

    // Always-busy ICR: the bounded wait reports the hang boundary.
    let mut apic = MockApic {
        icr_busy: true,
        ..MockApic::new()
    };
    assert_eq!(sync_arb_ids(&mut apic, false), Err(false));
    assert!(apic.writes.is_empty(), "no broadcast after a failed wait");
}

/// The check_timer-post `x86_vector_activate` (vector.c:461-482)
/// pinned-desc pair: attempt 1 (empty node∩affinity mask) gets
/// `-EINVAL` from `irq_matrix_alloc` with ZERO state change (the
/// return is DISCARDED upstream at :473), attempt 2 takes the
/// `assign_vector_locked` early-return — the call returns Ok with
/// ZERO matrix ops, keeping 0x30 allocated and the prefill slot.
/// The `Err` arms model states the era-2 chain cannot reach (a
/// can_reserve pinned desc, a dead cpu) and are the payload's
/// sentinels.
#[test]
fn x86_vector_activate_pinned_ok_with_zero_change_and_loud_err_arms() {
    let mut m = IrqMatrix::<CPUS, WORDS>::new(256, 0x20, 0xeb);
    // The corpus position: 0x30 is NOT a system vector — it enters
    // the map through a plain `assign` AFTER `online` (the
    // `lapic_assign_system_vectors`-era leg).
    m.online(0);
    m.assign(0, 0x30);
    let apicd = ApicChipData {
        vector: 0x30,
        cpu: 0,
        hw_cfg_vector: 0x30,
        hw_cfg_dest_apicid: 0,
        can_reserve: false,
        has_reserved: false,
    };
    let (alloc_b, avail_b, resv_b, tot_b) = (
        m.allocated(0),
        m.available(0, false),
        m.reserved(),
        m.total_allocated,
    );
    assert_eq!(x86_vector_activate_pinned(&apicd, &mut m), Ok(()));
    assert_eq!(
        (
            m.allocated(0),
            m.available(0, false),
            m.reserved(),
            m.total_allocated
        ),
        (alloc_b, avail_b, resv_b, tot_b),
        "the FEXPR zero-op observation"
    );
    assert_eq!(m.maps[0].alloc_map()[0], 1usize << 0x30);

    // A can_reserve desc cannot be the pinned one (the :472 gate).
    let bad = ApicChipData {
        can_reserve: true,
        ..apicd
    };
    assert_eq!(
        x86_vector_activate_pinned(&bad, &mut m),
        Err(MatrixError::Invalid)
    );

    // A cpu-out-of-range / offline pair fails the early-return
    // preconditions (no era state can produce it — sentinel arms).
    let off = ApicChipData { cpu: 3, ..apicd };
    assert_eq!(
        x86_vector_activate_pinned(&off, &mut m),
        Err(MatrixError::NoSpace)
    );
    let unvectored = ApicChipData { vector: 0, ..apicd };
    assert_eq!(
        x86_vector_activate_pinned(&unvectored, &mut m),
        Err(MatrixError::NoSpace)
    );

    // The empty-mask arm in isolation: alloc(∅) is Invalid and
    // mutates NOTHING (the discarded attempt-1 contract).
    let empty = Cpumask::<WORDS>::new();
    let before = m.total_allocated;
    assert_eq!(m.alloc(&empty, false).err(), Some(MatrixError::Invalid));
    assert_eq!(m.total_allocated, before);
}
