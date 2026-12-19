//! F.13a host cells: PM1 GAS derivation from the LIVE fixture, the
//! `acpi_enable` transition ledger, the fixed-event init/detect/
//! install ledgers, global-lock install, and the osl SCI-install
//! legs. Exact-ledger assertions throughout (the design's §6.1
//! contract).

#[path = "emu.rs"]
mod emu;

use acpi_acpica::bitregs;
use acpi_acpica::evevent;
use acpi_acpica::hw;
use acpi_acpica::osl;
use emu::{live_fixture, w16, w8, Op};

fn fixture_fadt() -> &'static [u8] {
    include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../tests/fixtures/acpi/fadt-2048.bin"
    ))
}

/// `pm1_gas_from_fadt`: the tbfadt split for the LIVE q35 FADT —
/// STS 0x600/16, EN 0x602/16, CNT 0x604/16, PM1B absent, widths at
/// the defaults (no fix-up).
#[test]
fn pm1_gas_from_live_fixture() {
    let f = acpi_parse::fadt::Fadt::parse(fixture_fadt()).unwrap();
    assert_eq!(f.pm1a_evt_bit_width, 32);
    assert_eq!(f.pm1a_cnt_bit_width, 16);
    assert_eq!(f.sci_interrupt, 9);
    assert_eq!(f.smi_command, 0xB2);
    assert_eq!(f.acpi_enable, 0x02);
    assert_eq!(f.acpi_disable, 0x03);
    assert_eq!(f.gpe0_blk, 0x620);
    assert_eq!(f.gpe0_blk_len, 16);
    assert_eq!(f.gpe0_space_id, 1);
    assert_eq!(f.pm1b_evt_blk, 0);
    assert!(!f.pm_width_fixed_up);
    let pm1 = hw::pm1_gas_from_fadt(&f);
    assert_eq!((pm1.sts_a.address, pm1.sts_a.bit_width), (0x600, 16));
    assert_eq!((pm1.en_a.address, pm1.en_a.bit_width), (0x602, 16));
    assert_eq!((pm1.cnt_a.address, pm1.cnt_a.bit_width), (0x604, 16));
    assert_eq!(pm1.sts_b.address, 0);
    assert_eq!(pm1.en_b.address, 0);
    assert_eq!(pm1.cnt_b.address, 0);
}

/// Fixture widths DISAGREEING with the tbfadt defaults are replaced
/// (`use_default_register_widths`) and flagged (the "Invalid length
/// for FADT/%s" BIOS warning — golden-absent ⇒ the payload asserts
/// the flag false).
#[test]
fn pm_width_default_replacement_leg() {
    let mut f = fixture_fadt().to_vec();
    // xpm1a_event_block.bit_width (0x94+1) := 64 (bogus).
    f[0x95] = 64;
    let p = acpi_parse::fadt::Fadt::parse(&f).unwrap();
    assert_eq!(p.pm1a_evt_bit_width, 32, "replaced by the default");
    assert!(p.pm_width_fixed_up);
}

/// The LIVE enable: mode-read (SCI_EN=0), the SMI write
/// outb(0xB2, FADT.acpi_enable=2), retry-0 confirm ⇒ EXACTLY three
/// ledger ops, Transitioned.
#[test]
fn enable_transition_live_ledger() {
    let f = acpi_parse::fadt::Fadt::parse(fixture_fadt()).unwrap();
    let pm1 = hw::pm1_gas_from_fadt(&f);
    let mut d = live_fixture();
    let mut stalls = 0u64;
    let out = hw::acpi_enable(
        &mut d,
        &pm1,
        f.smi_command,
        f.acpi_enable,
        f.acpi_enable == 0 && f.acpi_disable == 0,
        &mut |us| stalls += us,
    )
    .unwrap();
    assert_eq!(out, hw::AcpiEnableOutcome::Transitioned);
    assert_eq!(stalls, 0, "retry-0 success — no stalls");
    assert_eq!(
        d.ledger,
        vec![
            emu::r16(emu::PM1A_CNT, 0x0000), // mode read (Legacy)
            w8(0x00B2, 0x02),                // acpi_hw_write_port(smi_cmd, acpi_enable)
            emu::r16(emu::PM1A_CNT, 0x0001), // mode read (ACPI) at retry 0
        ]
    );
    assert_eq!(d.pm1_cnt & 1, 1, "SCI_EN live");
}

/// get_mode already ACPI (SCI_EN=1 seed): NO transition, one read.
#[test]
fn enable_already_acpi() {
    let f = acpi_parse::fadt::Fadt::parse(fixture_fadt()).unwrap();
    let pm1 = hw::pm1_gas_from_fadt(&f);
    let mut d = live_fixture();
    d.pm1_cnt = 1;
    let out = hw::acpi_enable(
        &mut d,
        &pm1,
        f.smi_command,
        f.acpi_enable,
        false,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(out, hw::AcpiEnableOutcome::Already);
    assert_eq!(d.ledger, vec![emu::r16(emu::PM1A_CNT, 0x0001)]);
}

/// The WARNING leg the golden LACKS: QEMU-with-lag (knob) confirms
/// the outcome flags it (payload fails loud on it).
#[test]
fn enable_slow_is_flagged() {
    let f = acpi_parse::fadt::Fadt::parse(fixture_fadt()).unwrap();
    let pm1 = hw::pm1_gas_from_fadt(&f);
    let mut d = live_fixture();
    d.smi_pending_reads = 3; // SCI_EN lands on the 3rd mode read
    let out = hw::acpi_enable(
        &mut d,
        &pm1,
        f.smi_command,
        f.acpi_enable,
        false,
        &mut |_| {},
    )
    .unwrap();
    assert_eq!(out, hw::AcpiEnableOutcome::TransitionedSlow(2));
}

/// enable+disable BOTH zero: C skips the transition write and the
/// sanity loop times out to AE_NO_HARDWARE_RESPONSE (no golden
/// counterpart — must be fail-loud at the payload).
#[test]
fn enable_both_zero_times_out() {
    let f = acpi_parse::fadt::Fadt::parse(fixture_fadt()).unwrap();
    let pm1 = hw::pm1_gas_from_fadt(&f);
    let mut d = live_fixture();
    let out = hw::acpi_enable(&mut d, &pm1, f.smi_command, 0, true, &mut |_| {});
    assert!(matches!(out, Err(acpi_acpica::AStatus::NoHwResponse)));
    // 1 mode read + 30000 loop reads, NO SMI write.
    assert_eq!(d.ledger.len(), 30001);
    assert!(!d.ledger.iter().any(|o| o.port == 0xB2));
}

/// `acpi_ev_fixed_event_initialize`: five PM1e RMW pairs, in
/// PMTIMER/GLOBAL/POWER/SLEEP/RTC order, endstate EN=0.
#[test]
fn fixed_event_initialize_ledger() {
    let f = acpi_parse::fadt::Fadt::parse(fixture_fadt()).unwrap();
    let pm1 = hw::pm1_gas_from_fadt(&f);
    let mut d = live_fixture();
    d.pm1_en = 0x0721; // dirty EN (bits of all five events) — the C sweep clears them all
    evevent::fixed_event_initialize(&mut d, &pm1).unwrap();
    let mut want = Vec::new();
    let mut en = 0x0721u16;
    for bit in [0u16, 5, 8, 9, 10] {
        want.push(emu::r16(emu::PM1A_EN, en));
        en &= !(1 << bit);
        want.push(w16(emu::PM1A_EN, en));
    }
    assert_eq!(d.ledger, want);
    assert_eq!(d.pm1_en, 0);
}

/// The global-lock install (evglock.c, `use_global_lock` TRUE):
/// STATUS bit5 W1C (no read — the STATUS write leg), then the
/// GLOBAL_LOCK_ENABLE write + read-back ⇒ the QEMU-faithful bit
/// sticks (the golden has NO "No response from Global Lock
/// hardware" line).
#[test]
fn global_lock_install_ledger() {
    let f = acpi_parse::fadt::Fadt::parse(fixture_fadt()).unwrap();
    let pm1 = hw::pm1_gas_from_fadt(&f);
    let mut d = live_fixture();
    let mut table = acpi_parse::fixed_events::FixedEventTable::NEW;
    evevent::fixed_event_initialize(&mut d, &pm1).unwrap();
    d.ledger.clear();
    let mut gl = evevent::GlobalLock::default();
    evevent::init_global_lock_handler(&mut d, &pm1, &mut table, &mut gl).unwrap();
    assert!(gl.present && gl.initialized);
    assert_eq!(
        d.ledger,
        vec![
            w16(emu::PM1A_STS, 0x0020), // acpi_clear_event(GLOBAL): W1C bit5
            emu::r16(emu::PM1A_EN, 0x0000),
            w16(emu::PM1A_EN, 0x0020),      // acpi_enable_event(GLOBAL)
            emu::r16(emu::PM1A_EN, 0x0020), // read-back == 1
        ]
    );
    // The STATUS write-1-to-clear must NOT disturb the 0x0001 seed.
    assert_eq!(d.pm1_sts, 0x0001);
    let slot = table.slots[bitregs::ACPI_EVENT_GLOBAL as usize];
    assert!(slot.installed && slot.enabled);
    assert_eq!(slot.handler_id, evevent::GLOBAL_LOCK_HANDLER_ID);
}

/// The button re-route (D-6): `install_fixed_event_handler(
/// POWER_BUTTON)` = W1C status bit8 + enable write + read-back;
/// EN endstate 0x0120 with the global lock already up. The slot
/// BOUND at index 2 (the corrected enum).
#[test]
fn button_install_ledger_and_enum() {
    assert_eq!(acpi_parse::fixed_events::ACPI_EVENT_POWER_BUTTON, 2);
    assert_eq!(acpi_parse::fixed_events::ACPI_EVENT_SLEEP_BUTTON, 3);
    assert_eq!(bitregs::ACPI_EVENT_POWER_BUTTON, 2);

    let f = acpi_parse::fadt::Fadt::parse(fixture_fadt()).unwrap();
    let pm1 = hw::pm1_gas_from_fadt(&f);
    let mut d = live_fixture();
    let mut table = acpi_parse::fixed_events::FixedEventTable::NEW;
    evevent::fixed_event_initialize(&mut d, &pm1).unwrap();
    let mut gl = evevent::GlobalLock::default();
    evevent::init_global_lock_handler(&mut d, &pm1, &mut table, &mut gl).unwrap();
    assert_eq!(d.pm1_en, 0x0020);
    d.ledger.clear();

    evevent::install_fixed_event_handler(
        &mut d,
        &pm1,
        &mut table,
        acpi_parse::fixed_events::ACPI_EVENT_POWER_BUTTON,
        1, // acpi_button::BUTTON_HANDLER_ID
    )
    .unwrap();
    assert_eq!(
        d.ledger,
        vec![
            w16(emu::PM1A_STS, 0x0100), // clear_event(POWER): W1C bit8
            emu::r16(emu::PM1A_EN, 0x0020),
            w16(emu::PM1A_EN, 0x0120), // enable bit8 OR-ed with bit5
            emu::r16(emu::PM1A_EN, 0x0120),
        ]
    );
    assert_eq!(d.pm1_en, 0x0120);
    assert_eq!(d.pm1_sts, 0x0001, "bit8 W1C does not disturb the bit0 seed");
    assert!(table.slots[2].installed && table.slots[2].enabled);
}

/// Re-install of a live slot = AE_ALREADY_EXISTS, zero io.
#[test]
fn button_install_already_exists() {
    let f = acpi_parse::fadt::Fadt::parse(fixture_fadt()).unwrap();
    let pm1 = hw::pm1_gas_from_fadt(&f);
    let mut d = live_fixture();
    let mut table = acpi_parse::fixed_events::FixedEventTable::NEW;
    evevent::install_fixed_event_handler(&mut d, &pm1, &mut table, 2, 1).unwrap();
    d.ledger.clear();
    let again = evevent::install_fixed_event_handler(&mut d, &pm1, &mut table, 2, 1);
    assert!(matches!(again, Err(acpi_acpica::AStatus::Already)));
    assert!(d.ledger.is_empty());
    // Out-of-range event id (C's `event > ACPI_EVENT_MAX`).
    assert!(matches!(
        evevent::install_fixed_event_handler(&mut d, &pm1, &mut table, 5, 1),
        Err(acpi_acpica::AStatus::BadParameter)
    ));
}

/// An enable bit that does NOT stick ⇒ AE_NO_HARDWARE_RESPONSE and
/// the slot rollback (C's "Could not enable fixed event" leg); the
/// global-lock caller maps it to "absent lock" instead.
#[test]
fn enable_no_hw_response_rolls_back() {
    struct StuckEn(emu::EmuDev);
    impl hw::AcpiIo for StuckEn {
        fn read(&mut self, gas: &hw::Gas) -> u64 {
            self.0.read(gas)
        }
        fn write(&mut self, gas: &hw::Gas, v: u64) {
            // PM1 ENABLE writes never stick.
            if gas.address == emu::PM1A_EN as u64 {
                self.0.ledger.push(Op {
                    write: true,
                    port: gas.address as u16,
                    width: gas.bit_width,
                    val: v,
                });
                return;
            }
            self.0.write(gas, v);
        }
    }
    let f = acpi_parse::fadt::Fadt::parse(fixture_fadt()).unwrap();
    let pm1 = hw::pm1_gas_from_fadt(&f);
    let mut d = StuckEn(live_fixture());
    let mut table = acpi_parse::fixed_events::FixedEventTable::NEW;
    let r = evevent::install_fixed_event_handler(&mut d, &pm1, &mut table, 2, 1);
    assert!(matches!(r, Err(acpi_acpica::AStatus::NoHwResponse)));
    assert!(!table.slots[2].installed, "slot rolled back");

    // The global-lock mapping: the lock is marked ABSENT, AE_OK.
    let mut d2 = StuckEn(live_fixture());
    let mut table2 = acpi_parse::fixed_events::FixedEventTable::NEW;
    let mut gl = evevent::GlobalLock::default();
    evevent::init_global_lock_handler(&mut d2, &pm1, &mut table2, &mut gl).unwrap();
    assert!(!gl.present);
}

/// `acpi_ev_fixed_event_detect`: status ∧ enable gating, the
/// counter bump, the status-bit clear leg, the handler invoke, and
/// the NO-HANDLER disable leg.
#[test]
fn fixed_event_detect_legs() {
    let f = acpi_parse::fadt::Fadt::parse(fixture_fadt()).unwrap();
    let pm1 = hw::pm1_gas_from_fadt(&f);
    let mut d = live_fixture();
    let mut table = acpi_parse::fixed_events::FixedEventTable::NEW;
    let mut counters = evevent::FixedEventCounters::default();

    // Live boot state: STS bit0 (timer) set but EN == 0 ⇒ NOTHING.
    let handled = evevent::fixed_event_detect(&mut d, &pm1, &table, &mut counters, |_, _| {
        panic!("no dispatch at boot")
    });
    assert_eq!(handled, acpi_acpica::ACPI_INTERRUPT_NOT_HANDLED);
    assert_eq!(
        d.ledger,
        vec![
            emu::r16(emu::PM1A_STS, 0x0001),
            emu::r16(emu::PM1A_EN, 0x0000),
        ]
    );
    assert_eq!(counters.counts, [0; 5]);

    // Power button active + installed: status clear + invoke.
    d.pm1_en = 0x0100;
    d.pm1_sts = 0x0101;
    d.ledger.clear();
    table.slots[2] = acpi_parse::fixed_events::FixedEventSlot {
        installed: true,
        handler_id: 1,
        enabled: true,
    };
    let mut seen = Vec::new();
    let handled = evevent::fixed_event_detect(&mut d, &pm1, &table, &mut counters, |ev, _| {
        seen.push(ev);
        acpi_acpica::ACPI_INTERRUPT_HANDLED
    });
    assert_eq!(handled, acpi_acpica::ACPI_INTERRUPT_HANDLED);
    assert_eq!(seen, vec![2]);
    assert_eq!(counters.counts[2], 1);
    assert_eq!(
        d.ledger,
        vec![
            emu::r16(emu::PM1A_STS, 0x0101),
            emu::r16(emu::PM1A_EN, 0x0100),
            w16(emu::PM1A_STS, 0x0100), // dispatch: clear the status bit
        ]
    );

    // Active but NOT installed: disable the event (RMW), no invoke.
    let table2 = acpi_parse::fixed_events::FixedEventTable::NEW;
    d.pm1_en = 0x0100;
    d.pm1_sts = 0x0101;
    d.ledger.clear();
    counters.counts = [0; 5];
    let handled = evevent::fixed_event_detect(&mut d, &pm1, &table2, &mut counters, |_, _| {
        panic!("no handler installed")
    });
    assert_eq!(handled, acpi_acpica::ACPI_INTERRUPT_NOT_HANDLED);
    assert_eq!(
        d.ledger,
        vec![
            emu::r16(emu::PM1A_STS, 0x0101),
            emu::r16(emu::PM1A_EN, 0x0100),
            w16(emu::PM1A_STS, 0x0100),     // clear first...
            emu::r16(emu::PM1A_EN, 0x0100), // ...then disable (RMW)
            w16(emu::PM1A_EN, 0x0000),
        ]
    );
    assert_eq!(d.pm1_en, 0);
}

/// PM1 A/B PAIRING (`read/write_multiple`): pm1b present ⇒ OR on
/// reads, both-written on writes.
#[test]
fn pm1b_pairing_legs() {
    let mut d = live_fixture();
    d.pm1b_evt_port = Some(0x0700);
    let pm1 = hw::Pm1Gas {
        sts_a: hw::Gas {
            space_id: 1,
            bit_width: 16,
            address: emu::PM1A_STS as u64,
        },
        en_a: hw::Gas {
            space_id: 1,
            bit_width: 16,
            address: emu::PM1A_EN as u64,
        },
        cnt_a: hw::Gas {
            space_id: 1,
            bit_width: 16,
            address: emu::PM1A_CNT as u64,
        },
        sts_b: hw::Gas {
            space_id: 1,
            bit_width: 16,
            address: 0x0700,
        },
        en_b: hw::Gas {
            space_id: 1,
            bit_width: 16,
            address: 0x0702,
        },
        cnt_b: hw::Gas::default(), // addr 0 ⇒ skipped by the pairing
    };
    d.pm1b_sts = 0x0100;
    let v = hw::register_read(&mut d, &pm1, bitregs::REG_PM1_STATUS);
    assert_eq!(v, 0x0001 | 0x0100, "OR of A and B");
    hw::register_write(&mut d, &pm1, bitregs::REG_PM1_ENABLE, 0x0001);
    assert_eq!(
        (d.pm1_en, d.pm1b_en),
        (0x0001, 0x0001),
        "both halves written"
    );
    assert_eq!(
        &d.ledger[d.ledger.len() - 2..],
        &[w16(emu::PM1A_EN, 0x0001), w16(0x0702, 0x0001)]
    );
}

// ---- osl SCI legs ---------------------------------------------------------

struct MockIrq {
    ok: bool,
    mapped: Option<u32>,
    requested: Vec<u32>,
    freed: Vec<u32>,
}

impl osl::SciIrqOps for MockIrq {
    fn acpi_gsi_to_irq(&mut self, _gsi: u32) -> Option<u32> {
        self.mapped
    }
    fn request_sci_irq(&mut self, irq: u32) -> bool {
        self.requested.push(irq);
        self.ok
    }
    fn free_sci_irq(&mut self, irq: u32) {
        self.freed.push(irq);
    }
}

#[test]
fn osl_install_remove_legs() {
    let mut st = osl::OslSciState::default();
    assert_eq!(st.acpi_sci_irq, osl::INVALID_ACPI_IRQ);

    // gsi != FADT.sci ⇒ AE_BAD_PARAMETER.
    let mut ops = MockIrq {
        ok: true,
        mapped: Some(9),
        requested: vec![],
        freed: vec![],
    };
    let r = osl::install_interrupt_handler(5, 9, &mut st, &mut ops);
    assert!(matches!(r, Err(acpi_acpica::AStatus::BadParameter)));

    // gsi_to_irq failure ⇒ AE_OK WITHOUT a handler (pr_err leg).
    let mut ops2 = MockIrq {
        ok: true,
        mapped: None,
        requested: vec![],
        freed: vec![],
    };
    let r = osl::install_interrupt_handler(9, 9, &mut st, &mut ops2).unwrap();
    assert_eq!(r, osl::InstallSciOutcome::GsiNotRegistered);
    assert!(!st.handler_installed);
    assert_eq!(st.acpi_sci_irq, osl::INVALID_ACPI_IRQ);

    // The live path: request(9) ok ⇒ acpi_sci_irq = 9.
    let r = osl::install_interrupt_handler(9, 9, &mut st, &mut ops).unwrap();
    assert_eq!(r, osl::InstallSciOutcome::Installed(9));
    assert_eq!(ops.requested, vec![9]);
    assert_eq!(st.acpi_sci_irq, 9);

    // Re-install ⇒ AE_ALREADY_ACQUIRED.
    let r = osl::install_interrupt_handler(9, 9, &mut st, &mut ops);
    assert!(matches!(r, Err(acpi_acpica::AStatus::Already)));

    // The request FAILS ⇒ AE_NOT_ACQUIRED + handler rollback.
    let mut st2 = osl::OslSciState::default();
    let mut bad = MockIrq {
        ok: false,
        mapped: Some(9),
        requested: vec![],
        freed: vec![],
    };
    let r = osl::install_interrupt_handler(9, 9, &mut st2, &mut bad);
    assert!(matches!(r, Err(acpi_acpica::AStatus::NotAcquired)));
    assert!(!st2.handler_installed && st2.acpi_sci_irq == osl::INVALID_ACPI_IRQ);

    // remove: frees + resets.
    osl::remove_interrupt_handler(9, 9, &mut st, &mut ops).unwrap();
    assert_eq!(ops.freed, vec![9]);
    assert_eq!(st.acpi_sci_irq, osl::INVALID_ACPI_IRQ);
    // remove without a valid irq ⇒ AE_BAD_PARAMETER.
    let r = osl::remove_interrupt_handler(9, 9, &mut st, &mut ops);
    assert!(matches!(r, Err(acpi_acpica::AStatus::BadParameter)));
}

// ---- hwvalid legs ---------------------------------------------------------

#[test]
fn validate_io_block_legs() {
    // The LIVE GPE0 block passes.
    assert!(hw::validate_io_block(0x620, 8, 8, false).is_ok());
    // PIC1 (0xA0-0xA1) is ALWAYS_ILLEGAL.
    assert!(hw::validate_io_block(0x00A0, 8, 1, false).is_err());
    // RTC (0x70) is illegal ONLY under Win-XP _OSI.
    assert!(hw::validate_io_block(0x0070, 8, 1, false).is_ok());
    assert!(hw::validate_io_block(0x0070, 8, 1, true).is_err());
    // Beyond 64K ⇒ AE_LIMIT.
    assert!(hw::validate_io_block(0xFFFF, 16, 1, false).is_err());
    // Bad width (the `acpi_hw_validate_io_request` gate).
    assert!(hw::validate_io_block(0x620, 24, 1, false).is_err());
    // Multi-register block crossing a protected port (RTC start).
    assert!(hw::validate_io_block(0x6E, 8, 4, false).is_ok());
    assert!(hw::validate_io_block(0x6E, 8, 4, true).is_err());
}

/// The `write_bit_register` PM1-STATUS leg takes NO read (the
/// W1C special case) while the ENABLE leg is a read-modify-write.
#[test]
fn bit_register_leg_shapes() {
    let f = acpi_parse::fadt::Fadt::parse(fixture_fadt()).unwrap();
    let pm1 = hw::pm1_gas_from_fadt(&f);
    let mut d = live_fixture();
    hw::write_bit_register(&mut d, &pm1, bitregs::BITREG_POWER_BUTTON_STATUS, 1).unwrap();
    assert_eq!(d.ledger, vec![w16(emu::PM1A_STS, 0x0100)]);
    d.ledger.clear();
    hw::write_bit_register(&mut d, &pm1, bitregs::BITREG_SLEEP_BUTTON_ENABLE, 1).unwrap();
    assert_eq!(
        d.ledger,
        vec![emu::r16(emu::PM1A_EN, 0x0000), w16(emu::PM1A_EN, 0x0200)]
    );
}
