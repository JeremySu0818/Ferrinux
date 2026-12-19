//! F.13b host cells: the GPE block create (the 16-write disable +
//! clear ledger), `_Lxx/_Exx` match decode legs, the
//! `acpi_ev_initialize_gpe_block` enable RMWs + the polling detect
//! ledger, the `all_gpes_initialized` latch, and the live full
//! event-init → scan-era LEDGER ORDER.

#[path = "emu.rs"]
mod emu;

use acpi_acpica::evgpe::{self, CreateGpeBlock, GpeState};
use acpi_acpica::evgpeinit::{self, MatchOutcome};
use acpi_acpica::hw;
use emu::{live_fixture, w8, EmuDev};

fn fixture_fadt() -> acpi_parse::fadt::Fadt {
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../tests/fixtures/acpi/fadt-2048.bin"
    ));
    acpi_parse::fadt::Fadt::parse(bytes).unwrap()
}

fn fadt_gpe_info() -> evgpeinit::FadtGpeInfo {
    let f = fixture_fadt();
    evgpeinit::FadtGpeInfo {
        gpe0_addr: f.gpe0_blk,
        gpe0_len: f.gpe0_blk_len as u32,
        gpe0_space_id: f.gpe0_space_id,
        gpe1_addr: f.gpe1_blk,
        gpe1_len: f.gpe1_blk_len as u32,
        gpe1_base: f.gpe1_base,
        gpe1_space_id: f.gpe1_space_id,
        sci_interrupt: f.sci_interrupt as u32,
        osi_win_xp: false,
    }
}

fn boot_methods() -> [&'static [u8; 4]; 2] {
    [b"_E01", b"_E02"]
}

/// The live create: 8×(out8(enable,0x00) + out8(status,0xFF)) —
/// the exact disable-and-clear ledger (evgpeblk.c:250-258).
#[test]
fn create_gpe_block_ledger() {
    let mut d = live_fixture();
    let mut st = GpeState::default();
    let created =
        evgpeinit::create_fadt_gpe_blocks(&mut d, &mut st, &fadt_gpe_info(), &boot_methods());
    let blk = created.created[0].expect("block 0 created");
    assert_eq!(created.matched[0], 2);
    let want: Vec<_> = (0..8)
        .flat_map(|i| {
            [
                w8(0x628 + i as u16, 0x00), // enable := 0
                w8(0x620 + i as u16, 0xFF), // status := W1C all
            ]
        })
        .collect();
    // Two method-match DISABLE RMWs follow the create ledger.
    let mut expect = want;
    expect.extend([
        emu::r8(0x628, 0x00),
        w8(0x628, 0x00), // _E01: low_set_gpe(DISABLE) RMW
        emu::r8(0x628, 0x00),
        w8(0x628, 0x00), // _E02: low_set_gpe(DISABLE) RMW
    ]);
    assert_eq!(d.ledger, expect);

    // Block model facts.
    let b = &st.blocks[blk];
    assert!(b.in_use && !b.initialized);
    assert_eq!(
        (
            b.address,
            b.register_count,
            b.gpe_count,
            b.block_base_number
        ),
        (0x620, 8, 64, 0)
    );
    assert_eq!(b.interrupt_number, 9);
    for (i, r) in b.registers[..8].iter().enumerate() {
        assert_eq!(r.base_gpe_number, (i * 8) as u16);
        assert_eq!(r.status_address.address, 0x620 + i as u64);
        assert_eq!(r.enable_address.address, 0x628 + i as u64);
    }
    assert_eq!(st.current_gpe_count, 64);
    assert!(!st.all_gpes_initialized);
    // The two method associations: DISPATCH_METHOD | EDGE.
    for (idx, name) in [(1usize, b"_E01"), (2usize, b"_E02")] {
        let e = b.events[idx];
        assert_eq!(
            e.flags & evgpe::ACPI_GPE_DISPATCH_MASK,
            evgpe::ACPI_GPE_DISPATCH_METHOD
        );
        assert_eq!(
            e.flags & evgpe::ACPI_GPE_XRUPT_TYPE_MASK,
            evgpe::ACPI_GPE_EDGE_TRIGGERED
        );
        assert_eq!(&e.method_name, name);
        assert!(e.has_method);
    }
}

/// The FULL live boot ledger in C order: fixed-init sweep, GPE
/// create + walk (as above), then the scan-era `update_all_gpes`
/// enable RMWs (EN[0] 0→2→6) and the 16 polling reads (per-GPE
/// enable then status), then the idempotence latch.
#[test]
fn update_all_gpes_live_ledger() {
    let pm1 = hw::pm1_gas_from_fadt(&fixture_fadt());
    let mut d = live_fixture();
    let mut st = GpeState::default();
    let mut table = acpi_parse::fixed_events::FixedEventTable::NEW;

    // ---- acpi_enable_subsystem phase 2: fixed events.
    acpi_acpica::evevent::fixed_event_initialize(&mut d, &pm1).unwrap();
    d.ledger.clear();

    // ---- GPE create + walk.
    let _created =
        evgpeinit::create_fadt_gpe_blocks(&mut d, &mut st, &fadt_gpe_info(), &boot_methods());
    d.ledger.clear();

    // ---- global lock (handlers half).
    let mut gl = acpi_acpica::evevent::GlobalLock::default();
    acpi_acpica::evevent::init_global_lock_handler(&mut d, &pm1, &mut table, &mut gl).unwrap();
    d.ledger.clear();

    // ---- scan era: acpi_update_all_gpes.
    let res = evgpe::update_all_gpes(&mut d, &mut st, |_, _, _, gpe| {
        panic!("dispatch seam unreachable: GPE status is 0 (probe-captured); got GPE {gpe}")
    });
    assert!(!res.skipped_latch);
    assert_eq!(
        res.block_outcomes[0],
        (2, true),
        "Enabled 2 GPEs; EDGE ⇒ polling"
    );
    assert_eq!(res.block_outcomes[1], (0, false), "no block 1");
    assert!(res.detect_polled);

    let mut want = vec![
        emu::r8(0x628, 0x00),
        w8(0x628, 0x02), // GPE1 enable RMW
        emu::r8(0x628, 0x02),
        w8(0x628, 0x06), // GPE2 enable RMW
    ];
    for _j in 0..8 {
        want.push(emu::r8(0x628, 0x06)); // detect: enable byte
        want.push(emu::r8(0x620, 0x00)); // detect: status byte (0 ⇒ no dispatch)
    }
    assert_eq!(d.ledger, want);

    // ---- state endstates (the payload's §5 gate counterparts).
    assert_eq!(d.gpe_en[0], 0x06);
    assert!(d.gpe_en[1..].iter().all(|&v| v == 0));
    assert!(d.gpe_sts.iter().all(|&v| v == 0));
    assert!(st.blocks[0].initialized);
    assert!(st.all_gpes_initialized);
    for i in 0..64 {
        let e = st.blocks[0].events[i];
        assert_ne!(
            e.flags & evgpe::ACPI_GPE_INITIALIZED,
            0,
            "INITIALIZED flag on GPE {i}"
        );
        assert_eq!(e.runtime_count, if i == 1 || i == 2 { 1 } else { 0 });
        if i == 1 || i == 2 {
            assert_ne!(e.flags & evgpe::ACPI_GPE_AUTO_ENABLED, 0);
        } else {
            assert_eq!(
                e.flags & evgpe::ACPI_GPE_DISPATCH_MASK,
                evgpe::ACPI_GPE_DISPATCH_NONE
            );
        }
    }
    assert_eq!(st.blocks[0].registers[0].enable_for_run, 0x06);
    assert_eq!(st.blocks[0].registers[0].enable_mask, 0x06);

    // ---- the latch: a second run is fully silent.
    d.ledger.clear();
    let res2 = evgpe::update_all_gpes(&mut d, &mut st, |_, _, _, _| panic!("unreachable"));
    assert!(res2.skipped_latch);
    assert!(d.ledger.is_empty());
}

/// `acpi_ev_detect_gpe` with an ACTIVE GPE (status ∧ enable):
/// signal counter bump, per-GPE enable/status read pair, and the
/// dispatch sink reached with the GPE number.
#[test]
fn gpe_detect_active_legs() {
    let mut d = live_fixture();
    let mut st = GpeState::default();
    evgpe::create_gpe_block(
        &mut d,
        &mut st,
        &CreateGpeBlock {
            address: 0x620,
            space_id: 1,
            register_count: 8,
            gpe_block_base_number: 0,
            interrupt_number: 9,
            osi_win_xp: false,
            methods: &[b"_L03"],
        },
    )
    .unwrap();
    d.ledger.clear();
    // Hardware: register 0 enabled bits 0..4, status bit3 active.
    st.blocks[0].registers[0].enable_for_run = 0x1F;
    st.blocks[0].registers[0].enable_for_wake = 0;
    d.gpe_en[0] = 0x1F;
    d.gpe_sts[0] = 0x08;

    let mut dispatched = Vec::new();
    let handled = evgpe::gpe_detect(&mut d, &mut st, &mut |_, _, evt, gpe| {
        dispatched.push((evt, gpe));
        acpi_acpica::ACPI_INTERRUPT_HANDLED
    });
    assert_eq!(handled, acpi_acpica::ACPI_INTERRUPT_HANDLED);
    assert_eq!(dispatched, vec![(3, 3)]);
    assert_eq!(st.gpe_signal_count, 1);
    // Only register 0 examined: 8×(en,st) reads.
    assert_eq!(d.ledger.len(), 16);
    assert!(d
        .ledger
        .iter()
        .all(|o| !o.write && (o.port == 0x628 || o.port == 0x620)));
}

/// The `remove_gpe_reference` mirror: 1→0 disables in hardware.
#[test]
fn remove_gpe_reference_disables() {
    let mut d = live_fixture();
    let mut st = GpeState::default();
    evgpe::create_gpe_block(
        &mut d,
        &mut st,
        &CreateGpeBlock {
            address: 0x620,
            space_id: 1,
            register_count: 8,
            gpe_block_base_number: 0,
            interrupt_number: 9,
            osi_win_xp: false,
            methods: &[],
        },
    )
    .unwrap()
    .expect("created");
    evgpe::add_gpe_reference(&mut d, &mut st, 0, 5, true).unwrap(); // clear_on_enable
    d.ledger.clear();
    evgpe::remove_gpe_reference(&mut d, &mut st, 0, 5).unwrap();
    assert_eq!(
        d.ledger,
        vec![
            emu::r8(0x628, 0x20),
            w8(0x628, 0x00), // DISABLE RMW
        ]
    );
    assert_eq!(st.blocks[0].registers[0].enable_for_run, 0);
    // Reference underflow ⇒ AE_LIMIT.
    assert!(matches!(
        evgpe::remove_gpe_reference(&mut d, &mut st, 0, 5),
        Err(acpi_acpica::AStatus::Limit)
    ));
}

/// `acpi_ev_match_gpe_method` decode legs (evgpeinit.c:313-421).
#[test]
fn match_gpe_method_decode_legs() {
    let mut d = live_fixture();
    let mut st = GpeState::default();
    evgpe::create_gpe_block(
        &mut d,
        &mut st,
        &CreateGpeBlock {
            address: 0x620,
            space_id: 1,
            register_count: 8,
            gpe_block_base_number: 0,
            interrupt_number: 9,
            osi_win_xp: false,
            methods: &[],
        },
    )
    .unwrap();
    d.ledger.clear();
    macro_rules! m {
        ($n:expr) => {
            evgpeinit::match_gpe_method(&mut d, &mut st, 0, $n).unwrap()
        };
    }

    // lowercase hex decodes (acpi_ut_ascii_to_hex_byte: a-f ok).
    assert_eq!(m!(b"_E1a"), MatchOutcome::Registered);
    assert_eq!(
        st.blocks[0].events[0x1A].flags & evgpe::ACPI_GPE_DISPATCH_MASK,
        evgpe::ACPI_GPE_DISPATCH_METHOD
    );
    d.ledger.clear();

    // Not underscore / wrong type char / non-hex: ignored, zero io.
    assert_eq!(m!(b"S3__"), MatchOutcome::Ignored);
    assert_eq!(m!(b"_HID"), MatchOutcome::Ignored);
    assert_eq!(m!(b"_Ezz"), MatchOutcome::Ignored);
    assert!(d.ledger.is_empty());

    // Out-of-range GPE number for this block: ignored (may belong
    // to another block).
    assert_eq!(m!(b"_E7F"), MatchOutcome::Ignored);
    assert!(d.ledger.is_empty());

    // Fresh level method registers; both _L and _E for one GPE:
    // the SECOND association attempt takes the ACPI_ERROR leg
    // (already METHOD, type mismatch); a same-type repeat is the
    // plain skip (lowercase/uppercase hex coincide).
    assert_eq!(m!(b"_L02"), MatchOutcome::Registered);
    assert_eq!(m!(b"_L02"), MatchOutcome::Ignored);
    assert_eq!(m!(b"_E02"), MatchOutcome::TypeMismatchError);
    assert_eq!(m!(b"_E1A"), MatchOutcome::Ignored);
    d.ledger.clear();

    // A HANDLER-dispatch GPE ignores methods.
    st.blocks[0].events[6].flags = (st.blocks[0].events[6].flags & !evgpe::ACPI_GPE_DISPATCH_MASK)
        | evgpe::ACPI_GPE_DISPATCH_HANDLER;
    assert_eq!(m!(b"_E06"), MatchOutcome::HandlerInstalled);
    assert!(d.ledger.is_empty());

    // A fresh association runs the defensive DISABLE RMW.
    assert_eq!(m!(b"_L07"), MatchOutcome::Registered);
    assert_eq!(d.ledger, vec![emu::r8(0x628, 0x00), w8(0x628, 0x00)]);
    assert_eq!(
        st.blocks[0].events[7].flags & evgpe::ACPI_GPE_XRUPT_TYPE_MASK,
        evgpe::ACPI_GPE_LEVEL_TRIGGERED
    );
}

/// `_Lxx/_Exx` numbers valid only for a SECOND block still get
/// associated by that block's create-walk (the GPE0/GPE1 both-live
/// shape; fixture-independent leg).
#[test]
fn two_block_create_walks() {
    // Block 1 at 0x640: status 0x640-0x641, enable 0x642-0x643
    // (register_count 2 ⇒ enable = addr + i + 2), served by fresh
    // bytes around the shared PM1/GPE0 emulator.
    struct Ex(EmuDev, [u8; 2], [u8; 2]);
    impl hw::AcpiIo for Ex {
        fn read(&mut self, g: &hw::Gas) -> u64 {
            match (g.address as u16, g.bit_width) {
                (0x640..=0x641, 8) => self.1[(g.address as u16 - 0x640) as usize] as u64,
                (0x642..=0x643, 8) => self.2[(g.address as u16 - 0x642) as usize] as u64,
                _ => self.0.read(g),
            }
        }
        fn write(&mut self, g: &hw::Gas, v: u64) {
            match (g.address as u16, g.bit_width) {
                (0x640..=0x641, 8) => self.1[(g.address as u16 - 0x640) as usize] = v as u8,
                (0x642..=0x643, 8) => self.2[(g.address as u16 - 0x642) as usize] = v as u8,
                _ => self.0.write(g, v),
            }
        }
    }
    let mut st = GpeState::default();
    let info = evgpeinit::FadtGpeInfo {
        gpe0_addr: 0x620,
        gpe0_len: 16,
        gpe0_space_id: 1,
        gpe1_addr: 0x640,
        gpe1_len: 4,
        gpe1_base: 64,
        gpe1_space_id: 1,
        sci_interrupt: 9,
        osi_win_xp: false,
    };
    let mut ex = Ex(live_fixture(), [0; 2], [0; 2]);
    let out = evgpeinit::create_fadt_gpe_blocks(&mut ex, &mut st, &info, &[b"_E01", b"_E41"]);
    assert!(out.created[0].is_some() && out.created[1].is_some());
    assert_eq!(
        out.matched,
        [1, 1],
        "_E01 in block 0; _E41 (GPE 0x41) only in block 1"
    );
    assert_eq!(st.blocks[out.created[1].unwrap()].block_base_number, 64);
    assert_eq!(st.current_gpe_count, 64 + 16);
    assert_eq!(st.blocks[out.created[1].unwrap()].events[1].gpe_number, 65);
}

/// The GPE0/GPE1 OVERLAP error leg (evgpeinit.c:140-149): GPE1
/// ignored when its base lands inside GPE0's range.
#[test]
fn gpe_overlap_leg() {
    let mut st = GpeState::default();
    let mut d = live_fixture();
    let info = evgpeinit::FadtGpeInfo {
        gpe0_addr: 0x620,
        gpe0_len: 16,
        gpe0_space_id: 1,
        gpe1_addr: 0x640,
        gpe1_len: 4,
        gpe1_base: 60, // inside GPE0's 0..63
        gpe1_space_id: 1,
        sci_interrupt: 9,
        osi_win_xp: false,
    };
    let out = evgpeinit::create_fadt_gpe_blocks(&mut d, &mut st, &info, &[]);
    assert!(out.gpe1_overlap_error);
    assert!(out.created[0].is_some() && out.created[1].is_none());
    assert_eq!(out.register_count[1], 0, "Ignoring GPE1");
}

/// FADT-declared blocks beyond the model capacity fail as
/// create errors (the AE_NO_MEMORY analogue) — never a silent
/// truncation.
#[test]
fn gpe_capacity_is_loud() {
    let mut st = GpeState::default();
    let mut d = live_fixture();
    let r = evgpe::create_gpe_block(
        &mut d,
        &mut st,
        &CreateGpeBlock {
            address: 0x620,
            space_id: 1,
            register_count: 17, // > MAX_REGISTERS_PER_BLOCK
            gpe_block_base_number: 0,
            interrupt_number: 9,
            osi_win_xp: false,
            methods: &[],
        },
    );
    assert!(matches!(r, Err(acpi_acpica::AStatus::NoMemory)));
    assert!(d.ledger.is_empty(), "no partial hardware writes");

    // Unsupported address space ⇒ AE_SUPPORT.
    let r = evgpe::create_gpe_block(
        &mut d,
        &mut st,
        &CreateGpeBlock {
            address: 0x1000,
            space_id: 2,
            register_count: 1,
            gpe_block_base_number: 0,
            interrupt_number: 9,
            osi_win_xp: false,
            methods: &[],
        },
    );
    assert!(matches!(r, Err(acpi_acpica::AStatus::Support)));

    // register_count == 0 ⇒ AE_OK, NO block (fixture shape).
    let r = evgpe::create_gpe_block(
        &mut d,
        &mut st,
        &CreateGpeBlock {
            address: 0,
            space_id: 1,
            register_count: 0,
            gpe_block_base_number: 0,
            interrupt_number: 9,
            osi_win_xp: false,
            methods: &[],
        },
    )
    .unwrap();
    assert!(r.is_none());
    assert!(d.ledger.is_empty());
}

/// The CAN_WAKE skip leg (initialize_gpe_block ignores CAN_WAKE
/// GPEs even with a method — never reachable at boot, exercised
/// here so the branch is real).
#[test]
fn can_wake_gpes_are_not_auto_enabled() {
    let mut st = GpeState::default();
    let mut d = live_fixture();
    evgpe::create_gpe_block(
        &mut d,
        &mut st,
        &CreateGpeBlock {
            address: 0x620,
            space_id: 1,
            register_count: 8,
            gpe_block_base_number: 0,
            interrupt_number: 9,
            osi_win_xp: false,
            methods: &[b"_E01"],
        },
    )
    .unwrap();
    st.blocks[0].events[1].flags |= evgpe::ACPI_GPE_CAN_WAKE;
    d.ledger.clear();
    let out = evgpe::initialize_gpe_block(&mut d, &mut st, 0).unwrap();
    assert_eq!(out.gpe_enabled_count, 0, "CAN_WAKE ⇒ not auto-enabled");
    assert!(!out.is_polling_needed);
    assert!(d.ledger.is_empty(), "no hardware legs");
    assert_eq!(st.blocks[0].events[1].runtime_count, 0);
    assert_eq!(
        st.blocks[0].events[1].flags & evgpe::ACPI_GPE_INITIALIZED,
        evgpe::ACPI_GPE_INITIALIZED
    );
}
