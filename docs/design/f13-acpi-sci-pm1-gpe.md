# F.13 — ACPI SCI / PM1 / GPE runtime (the F.10 remainder)

Status: DESIGN LANDED 2026-12-20 (all research questions resolved
against the pinned tree + live probe `docs/evidence/
f13-sci-pm1-gpe/probe-capture-boot.log`). Implementation sequenced
as F.13a/b/c below.

Closes the "STILL OPEN in F.10: SCI/PM1 event RUNTIME (acpi_ev_*
dispatch, GPEs)" obligation (docs/inventory/08). The L178
"Interpreter enabled", L179 "PM: (supports S0 S3 S4 S5)" and L183
"Enabled 2 GPEs in block 00 to 3F" producers are re-earned from
real subsystem state; the synthetic `record()` derivations in the
mb36 window retire with the slices that own each line.

## 1. Boot chain — fully sourced (pinned line numbers)

Order of the two `acpi_enable_subsystem` halves resolved:
actypes.h:561-565 flags (`~ACPI_NO_ACPI_ENABLE` = ALL bits SET
except bit1 → the FIRST call does acpi_enable ONLY; the SECOND
call (flags=ACPI_NO_ACPI_ENABLE) does FACS + events + handlers).

1. `start_kernel` (init/main.c:1198) → `acpi_subsystem_init`
   (bus.c:1335) → `acpi_enable_subsystem(~ACPI_NO_ACPI_ENABLE)`:
   - `acpi_enable` (evxfevnt.c:31): `acpi_hw_get_mode`
     (hwacpi.c:114 — PM1_CONTROL register read, SCI_ENABLE bit0);
     LIVE fact: SCI_EN = 0 at boot (probe cnt=0000) ⇒ the
     transition leg RUNS: `acpi_hw_set_mode(ACPI_SYS_MODE_ACPI)`
     (legacy: read PM1a_CNT, ACPI_INSERT_BITS preserved-mask,
     OR SCI_ENABLE 0x0001, `acpi_hw_write_pm1_control`
     (hwregs.c:457 — pm1a_cnt GAS write; pm1b addr 0 ⇒ skip)) +
     the 30000×100us `acpi_os_stall(100)` sanity loop re-reading
     mode (retry 0 ⇒ silent OK; >0 would print a WARNING —
     sentinel). Silent on the golden path.
2. `subsys_initcall acpi_init` (bus.c:1510) → `acpi_bus_init`
   (bus.c:1367):
   - `acpi_load_tables` (tbxfload.c:32): install default region
     handlers + `acpi_tb_load_namespace` (the L176 line) +
     `acpi_ns_initialize_objects`. NOT `acpi_tb_load_table` —
     NO `acpi_ev_update_gpes` here (that print "Enabled %u new
     GPEs" exists only for dynamic Load(); correctly ABSENT in
     the golden).
   - `acpi_ec_ecdt_probe` (no ECDT in fixture — silent).
   - `acpi_enable_subsystem(ACPI_NO_ACPI_ENABLE)`:
     a. `acpi_tb_initialize_facs` (FACS signature validate/map).
     b. events: `acpi_ev_initialize_events` (evevent.c:34):
        * `acpi_ev_fixed_event_initialize` (evevent.c:126): for
          i in 0..5 slots {handler=NULL} + `acpi_write_bit_
          register(enable_reg_id, 0)` × 5 — fixed_event_info
          (utglobal.c:168): events PMTIMER/GLOBAL/POWER/ SLEEP/
          RTC → enable bitregs TIMER_ENABLE (bit0 0x0001),
          GLOBAL_LOCK_ENABLE (bit5 0x0020), POWER_BUTTON_ENABLE
          (bit8 0x0100), SLEEP_BUTTON_ENABLE (bit9 0x0200),
          RT_CLOCK_ENABLE (bit10 0x0400) (aclocal.h:1017-1021,
          1043-1047) → PM1_ENABLE RMW: read 16-bit at the SPLIT
          enable GAS, clear all five bits, write back. PM1b
          absent (addr 0 — `acpi_hw_read/write_multiple` legs).
        * `acpi_ev_gpe_initialize` (evgpeinit.c:56): register_
          count0 = gpe0_block_length/2; `acpi_ev_create_gpe_
          block(fadt_gpe_device, address, space_id IO, 8, 0,
          sci 9, &fadt_blocks[0])` (evgpeblk.c:296): space
          check; `acpi_hw_validate_io_block` (8-bit regs, count
          8); block fields (address 0x620, gpe_count 64,
          register_count 8, base 0, initialized=FALSE);
          `acpi_ev_create_gpe_info_blocks`: per register i:
          base_gpe=i*8, status_address = 0x620+i, enable_address
          = 0x620+i+8, then the LEDGER: `out8(0x00, enable)` +
          `out8(0xFF, status)` for i in 0..8 (16 io writes —
          "disables and clears all GPEs"); `acpi_ev_install_
          gpe_block(9)` (new xrupt list head, block appended);
          then the ROOT-SCOPE method walk (owner-less):
          `acpi_ns_walk_namespace(METHOD, NULL→root, MAX,
          match_gpe_method)` — match (evgpeinit.c:290-420):
          4-char name, `_` + `L`/`E` + HEX byte (both cases
          via acpi_ut_ascii_to_hex_byte), valid GPE number in
          block; handler-dispatch GPEs skip; already-METHOD
          skip + the both-_L_and-_E type-mismatch ACPI_ERROR
          leg; `acpi_hw_low_set_gpe(DISABLE)` (in8+out8 per
          match); set DISPATCH_METHOD + type. LIVE: exactly
          `_GPE._E01`, `_GPE._E02` (edge, GPE 1/2) — C does
          NOT restrict to \_GPE scope (root walk, names only;
          the current mb36 model's `_GPE.` prefix restriction
          is an artifact to DROP — verified no other _[LE]xx
          names exist in the fixture, so counts coincide).
        `acpi_ev_create_gpe_block` re-run guard: the bus.c
        call is the ONLY events init (phase 1 skipped it) —
        single creation ✓.
     c. handlers: `acpi_ev_install_xrupt_handlers` (evevent.c:80,
        NOT called by phase 1): `acpi_ev_install_sci_handler`
        (evsci.c:135) → `acpi_os_install_interrupt_handler(9,
        acpi_ev_sci_xrupt_handler, gpe_xrupt_list_head)`
        (osl.c:563): gsi==FADT sci (FADT sci already =
        acpi_sci_override_gsi 9 via setup_acpi_sci — payload
        mb42f era models the copy) ✓; handler slot free ✓;
        `acpi_gsi_to_irq(9)` → 9; `request_threaded_irq(9,
        NULL, acpi_irq, IRQF_SHARED|IRQF_ONESHOT, "acpi",
        acpi_irq)`; `acpi_sci_irq = 9` (osl.c:72
        INVALID_ACPI_IRQ initial). Then the global-lock handler
        (evglock; no boot-visible legs — model as slot state).
   - `acpi_initialize_objects(ACPI_FULL_INITIALIZATION)`
     (utxfinit.c:211): `acpi_ns_initialize_devices` (nsinit.c:
     105): the _STA/_INI/_REG phase walks. Fixture inventory
     (probe): _STA methods on LNKA-H/HPET/C000-3/GPE0/PHPR/
     FWCF/KBD_/MOU_/LPT1/COM1; `_REG` methods: NONE in the
     fixture. The object-init legs already consumed by F.10a/F.9
     era consumers stay; the phase walk itself is OUT OF SCOPE
     here (it is the namespace-runtime obligation — recorded;
     this unit does not re-run it, no golden line between L176
     and L177 depends on it).
   - OSC (L177, LANDED F.9c-1), then L178 `pr_info("Interpreter
     enabled")` (bus.c:1426) — re-earned: the print site moves
     to a functional gate asserting ACPI-mode enabled +
     events initialized + SCI handler live.
   - `acpi_sleep_init` (sleep.c:1105) → L179 (§3).
   - `acpi_bus_init_irq` → L180 (LANDED, unchanged); mb36's
     L181/182 legs stay (already functional derivations).
3. `acpi_init` then runs `acpi_scan_init` (scan.c:2896) — the
   mb42f era already implements the scan/pnp body. The new legs:
   - `acpi_gpe_apply_masked_gpes` (no masked GPE list fixture —
     no-op with state gate).
   - `acpi_update_all_gpes` (evxfgpe.c:46, scan.c:2934):
     `acpi_ev_walk_gpe_list(acpi_ev_initialize_gpe_block)`
     (evgpeblk.c:416): for the one block: per index 64: flags
     |= INITIALIZED; skip DISPATCH_METHOD ∧ CAN_WAKE (LIVE:
     CAN_WAKE NEVER set at boot — `acpi_setup_gpe_for_wake`
     has no boot caller in this tree; GPE 1/2 both auto-enable)
     → `acpi_ev_add_gpe_reference(clear_on_enable=FALSE)`
     (evgpe.c:159): runtime_count 0→1 → `acpi_ev_update_gpe_
     enable_mask` (evgpe.c:37: enable_for_run |= bit;
     enable_mask = enable_for_run) → `acpi_ev_enable_gpe` →
     `acpi_hw_low_set_gpe(ENABLE)` (hwgpe.c:134): in8
     (enable byte 0x628+i), set bit, out8 (skip write iff
     register_bit ∈ mask_for_run — never set here).
     `gpe_enabled_count=2` → **L183** `ACPI_INFO("Enabled %u
     GPEs in block %02X to %02X", 2, 0, 63)` at evgpeblk.c:490;
     `initialized=TRUE`; `all_gpes_initialized=TRUE`; the
     polling leg: `ACPI_GPE_IS_POLLING_NEEDED` (acevents.h:19)
     = runtime_count==1 ∧ INITIALIZED ∧ EDGE_TRIGGERED — \_E01/
     \_E02 ARE EDGE ⇒ **is_polling_needed=TRUE** ⇒ the post-
     unlock `acpi_ev_gpe_detect(gpe_xrupt_list_head)` run
     (evgpe.c: reads each register's status byte ∧
     enable_mask; LIVE status bytes are 0 (probe gpe=00×16,
     cleared by creation's 0xFF writes) ⇒ nothing dispatched —
     the LEDGER includes 8 status reads).
   - the block's second-pass idempotence: `acpi_update_all_gpes`
     runs once (all_gpes_initialized latch).

## 2. Live fixture contract (probe capture — evidence dir)

- FADT (fixture + live identical): pm1a_evt=0x600 len=4 →
  STATUS GAS 0x600/16-bit, ENABLE GAS 0x602/16-bit
  (pm1_register_byte_width = bit_width/16 = 2, tbfadt.c:697-723);
  pm1b_evt=0; pm1a_cnt=0x604 cnt_len=2 (16-bit); pm_tmr=0x608
  (golden "PM-Timer IO Port: 0x608" ✓); gpe0=0x620 len=0x10 →
  8 status bytes 0x620-0x627 + 8 enable 0x628-0x62F, GPE "00 to
  3F"; gpe1 absent; sci=9.
- Port seeds at probe time (SeaBIOS era, pre-kernel-legs):
  PM1a_STS=0x0001 (bit0 — the ACPICA TIMER_STATUS bit live; NOT
  consumed: fixed_event_detect needs status ∧ enable), PM1a_EN
  =0x0000, PM1_CNT=0x0000 (SCI_EN=0 ⇒ transition leg taken),
  GPE0 status+enable all 0x00.
- Namespace: exactly `_GPE._E01`, `_GPE._E02` (Methods, edge
  type by name); `_S3_`/`_S4_`/`_S5_` Name-Packages present
  (4 elements each; \_S3={1,1,0,0} \_S4={2,2,0,0} \_S5=
  {0,0,0,0} via One/Zero/BytePrefix encodings — PkgView decodes
  verified); NO \_S0 (S0 set unconditionally), no \_S1/\_S2,
  no \_REG methods.

## 3. L179 `(supports S0 S3 S4 S5)` (sleep.c, all pinned)

`acpi_sleep_init`: `sleep_states[0]=1`; `acpi_sleep_dmi_check`
(no fixture DMI match — mb35 precedent); CONFIG_SUSPEND=y:
`acpi_sleep_suspend_setup` (sleep.c:864): i in S1..S3:
`acpi_sleep_state_supported(i)` (sleep.c:87) =
`acpi_get_sleep_type_data(i, &a, &b)` (hwxface.c:335) success —
evaluates the `\_Sx` Name package: NOT_FOUND ⇒ optional/invalid;
package count 0 ⇒ AE_AML_PACKAGE_LIMIT, 1 ⇒ (e0, e0>>8), 2+ ⇒
(e0, e1) with INTEGER element checks. LIVE: \_S1/\_S2 absent ⇒
invalid; \_S3 valid ⇒ sleep_states[3]=1. CONFIG_HIBERNATION=y:
`acpi_sleep_hibernate_setup` (:1051): \_S4 valid ⇒
sleep_states[4]=1 (+ FACS s4-hardware-signature legs gated by
`acpi_check_s4_hw_signature` — config default; record the FACS
field capture). S5 valid ⇒ sleep_states[5]=1 + the three
`register_sys_off_handler` legs (modelled as sys-off registry
entries — real objects, consumed at shutdown era). Print
`pr_info("(supports%s)\n", supported)` at sleep.c:1144 renders
" S0 S3 S4 S5".

## 4. Crate placement + Rust design

New crate `rust/drivers/acpi/acpica/` (name `acpi-acpica`,
upstream dir drivers/acpi/acpica) — modules mirroring the
upstream files:
- `bitregs.rs` — `acpi_gbl_bit_register_info` + `fixed_event_
  info` tables (utglobal.c:100-191) + the PM1 GAS derivation
  (tbfadt.c split math) from `acpi_parse::fadt::Fadt` (extended:
  pm1b_evt_blk, pm1_cnt_len, sci_interrupt, sleep GAS fields).
- `hw.rs` — `AcpiHwIo` seam (read/write {u8,u16} port/memory);
  `hw_read_multiple`/`write_multiple` (PM1 pairing, pm1b skip);
  `read/write_bit_register`; `hw_get_mode`; `acpi_enable` +
  stall-loop (stall = the payload's delay primitive);
  `hw_gpe_read/write`, `hw_low_set_gpe`, `hw_clear_gpe`,
  `hw_get_gpe_register_bit`.
- `evevent.rs` — fixed event slots + `fixed_event_initialize`
  + `fixed_event_detect` + `install_xrupt_handlers` (delegates
  the SCI request to an `OslHooks` seam), global-lock slot.
- `evgpeblk.rs`/`evgpeinit.rs`/`evgpe.rs` — the GPE block/
  register/event_info model, create (with the disable+clear io
  ledger), install (xrupt list), `create_gpe_info_blocks`,
  `update_gpes`/`match_gpe_method` over the acpi-parse
  namespace root walk, `add/remove_gpe_reference`,
  `update_gpe_enable_mask`, `initialize_gpe_block` (the L183
  count + line pieces), `gpe_detect` (runtime detect legs;
  dispatch → the crate's `GpeDispatch` sink; method EXEC +
  Notify routing are F.13d, the sink fail-louds until then —
  boot-era live status is provably 0 so it never fires).
- `evsci.rs` — `sci_xrupt_handler` core (fixed detect + gpe
  detect + host-sci-list dispatch + `acpi_sci_count++`),
  `install/remove_sci_handler`.
- `osl.rs` — `acpi_os_install/remove_interrupt_handler`
  (the exact osl.c:563-610 legs incl. both pr_err strings as
  sentinel paths, AE_ALREADY_ACQUIRED, acpi_sci_irq =
  INVALID_ACPI_IRQ initial) over an `SciIrqOps` seam
  (gsi_to_irq + request_irq, payload-supplied).
Fixed-event enum CORRECTION (latent mispin): the acpi-parse
`fixed_events.rs` doc claims POWER=0/SLEEP=1 — the pinned
actypes.h:721-726 order is PMTIMER 0, GLOBAL 1, POWER_BUTTON 2,
SLEEP_BUTTON 3, RTC 4 (NUM=5). Crate constants + the F.10b
button trampoline + host cells are re-pinned (visible behavior
unchanged; the bit masks 0x0100/0x0200 now bind to real PM1e
bits when the button enable leg routes through hw.rs).

Payload (arch/x86/kernel/kernel-x86-64): `f13a` cells in the
start_kernel-era position (acpi_enable only), `f13b` legs inside
the existing acpi-init window era (FACS, fixed events, GPE
create + method walk, SCI request via the f7b/f11c irq layer:
desc 9, action "acpi" SHARED|ONESHOT flag set — RECORDED
DEVIATION: threaded primary=action-on-thread lands as the
primary handler; no threads exist at this era; F.11c precedent),
button-enable re-route (acpi_enable_event → write_bit_register
0x0100), `f13c` sleep-init cell (L179 moved from mb36's
synthesis), and the scan-era `acpi_update_all_gpes` cell next to
the mb42f scan legs (L183 moved). mb36's L178/L179/L183
synthetic producers retire; its L180-182 legs stay.

## 5. Endstate gates (payload, live readback)

- PM1_CNT 0x604 word bit0 (SCI_EN) == 1.
- PM1a_EN 0x602 word == the fixed-event endstate (0 at the
  post-init gate; == 0x0100 if/where the button era's real
  enable leg lands in the same boot).
- PM1a_STS untouched (0x0001 seed preserved — no clears before
  F.13d).
- GPE0: bytes 0x628-0x62F == {0x02|0x04 at reg0 bits 1,2} →
  enable byte 0 == 0x06, rest 0; status bytes all 0.
- irq desc 9: action name "acpi", started+activated, unmasked;
  IOAPIC RTE pin9 readback: present, level, high (OVR-derived),
  vector in the allocated range; `acpi_sci_irq == 9`.
- GPE block state: 8 register_info (base_gpe/addresses/masks),
  64 event_info, DISPATCH_METHOD on 1/2 (edge), runtime_count 1
  each, INITIALIZED|AUTO_ENABLED flags, block initialized,
  all_gpes_initialized, acpi_current_gpe_count == 64.
- sleep_states == {0,3,4,5}; the sys-off registry holds the
  power-off/power-off-prepare/restart-prepare firmware entries.
- Fixed-event slots: 5 slots zeroed at init; POWER_BUTTON slot
  holds the F.10b button handler identity post-probe.
- Registry/console/serial censuses unchanged (regression).

## 6. Verification

1. Host cells (`rust/drivers/acpi/acpica/tests/`): an emulated
   QEMU-faithful PM1/GPE device (reset: STS=0x0001, EN=0,
   CNT=0, GPE=0; word/byte io) — exact io LEDGERS for: the
   enable transition (in+out of 0x604), fixed-event disable ×5
   (one RMW pair), gpe-create (16 writes), method-walk DISABLE
   (2 RMW pairs), update_all_gpes enable (2 RMW pairs) +
   polling (8 status reads); state endstates; match_gpe_method
   decode legs (lowercase hex, out-of-range, both _L/_E ERROR
   leg); sleep-state package validity table from the LIVE
   fixtures (all 4 mibs); osl legs (AE_ALREADY_ACQUIRED, gsi
   mismatch, acpi_sci_irq).
2. Fixtures: reuse tests/fixtures/acpi/ (dsdt-{256,512,2048,
   4096}.aml + fadt-2048.bin) — per-size gate tables.
3. Live: the §5 gates; golden lines L178/L179/L183 byte-exact
   at their real sites (window checkers re-anchored, no new
   windows); matrix per slice; spot boots.
4. `fvt`/serial/input regression untouched (no console paths).

## 7. Recorded deviations / out-of-scope (explicit)

- D-1 threaded SCI handler as primary (no kthreads era) —
  recorded, F.11c precedent; flags still carry ONESHOT.
- D-2 GPE DISPATCH_METHOD runtime EXEC — GPE LEG CLOSED by F.13d
  (§9: real dispatch + method EXEC over the live namespace; the
  remaining open leg is the FIXED-EVENT handler bodies
  `acpi_button_event`/`acpi_rtc_event_interrupt`, still fail-loud
  at `sci-fixed-dispatch`).
- D-3 `acpi_ns_initialize_devices` phase walk stays where the
  F.9/F.10 eras consumed it (not re-run here).
- D-4 PM1b legs compiled-but-never-taken (addr 0, fixture);
  GPE1 same; `acpi_hw_validate_io_block` kept fail-loud.
- D-5 S4 FACS hardware-signature capture recorded without
  swsusp consumers (no hibernation runtime).
- D-6 fixed-button PM1e enable endstate couples to the F.10b
  button trampoline re-route in F.13a (same commit).

## 8. Sequencing

- F.13a: crate hw+events core + acpi_enable + fixed-init + SCI
  request (L178 re-earn, enum correction, button enable reroute).
- F.13b: GPE runtime (create/walk/enable/polling; L183 re-earn).
- F.13c: sleep init (L179 re-earn, sys-off registry).
Each: host cells + clippy/fmt + spot boot; payload-touching →
matrix (own label) before commit.

## 9. F.13d — GPE DISPATCH_METHOD EXEC (D-2 GPE leg closed)

Derived from the fixture forensics (`tests/fixtures/acpi/
dsdt-2048.aml`): `\_GPE._E01` is an EMPTY program; `\_GPE._E02`'s
body is the 15-byte term `5c 2f 03 _SB_ CPUS CSCN` — in real
ACPICA a bare NameString at TermList level is a MethodData CALL
(psloop.c: the callee NameString is followed immediately by its
serialized TermArgs, there is no Call opcode), so `_E02`
EVALUATES `\_SB_.CPUS.CSCN` (0-arg, Serialized). QEMU's
`build_ged_aml` wires this to the CPU-hotplug scan; the fixture
has no hotplug slots and the GPE STS bits are not self-
triggerable, so no differential golden exists for this leg and
boot provably never dispatches (status ∧ enable == 0).

Implementation (all three layers):
- `acpi-acpica/evgpe`: `acpi_ev_gpe_dispatch` (evgpe.c:748-849)
  pinned order — (1) always hw DISABLE, (2) EDGE W1C NOW (LEVEL
  clears in finish), (3) `disable_for_dispatch = TRUE`, (4) type
  switch: METHOD runs the method then `acpi_ev_finish_gpe`
  REGARDLESS of evaluation status (C's ACPI_EXCEPTION posture,
  evgpe.c:598-612); NOTIFY/HANDLER/RAW/NONE reach the explicit
  out-of-model seam (structurally unreachable:
  `initialize_gpe_block` auto-enables only DISPATCH_METHOD and no
  kernel GPE handler exists on this family). `acpi_ev_finish_gpe`
  (:655-687): LEVEL clear-after → `GPE_CONDITIONAL_ENABLE`
  (hwgpe.c:265-272 `enable_mask` gate, AE_BAD_PARAMETER + no
  write when the mask bit is clear — new `low_set_gpe` action) →
  latch release. `acpi_ev_detect_gpe`'s active leg routes to the
  full dispatch (`gpe_detect`/`update_all_gpes`/
  `evsci::sci_xrupt_handler` now take `&mut dyn GpeExec`).
- `acpi-parse/exec`: term-level bare-NameString arm (0x5c/0x5e/
  0x5f/0x41-0x5a) = call (args parsed serialized, return
  discarded) / Field → real region read / data object →
  resolve+discard / unresolvable → AE_NOT_FOUND; `ns_lookup`
  rooted-or-scope-climb multi-segment resolution;
  `eval_method_gpe` = the evgpe.c:583-596
  `ACPI_IGNORE_RETURN_VALUE` GPE context (unlike
  `eval_method_with`, a missing `Return` is success).
- payload (`main.rs`): `F13GpeExec` implements the seam over the
  LIVE namespace — `\_GPE.<name>` (evgpeblk.c resolves a NULL
  GpeDevice to `ACPI_GPE_DEVICE_NAME`) → `eval_method_gpe`;
  boot-never-dispatches is re-earned by the §5 polling endstate
  gates (`gpe-signal`, `gpe-endstate`) every boot.

### Deviations recorded at F.13d
- D-11 deferred-execution INLINE (numbered to match the code
  comment in evgpe.rs; D-7..D-10 unassigned in this lineage): C
  queues the method run via
  `acpi_os_execute(OSL_GPE_HANDLER)` and the re-enable via
  `OSL_NOTIFY_HANDLER`; this boot era has no workqueue and the
  SCI/polling legs run to completion single-threaded (F.11c D-1
  precedent), so both execute INLINE — the disable→exec→finish
  ordering against the registers is preserved exactly; the
  deferred-context error legs (queue failure → "event disabled")
  are the honest absence.
- D-8 pinned INTERPRETER COVERAGE GAP: `CSCN`'s body
  (Acquire 0x5b23 / While / PRES SystemIO fields / Notify) is the
  CPU-hotplug device era, NOT implemented. Both layers make the
  boundary LOUD, never a fake AE_OK: the crate returns
  `AmlBadOpcode(0x5b23)` (host cell
  `e02_cpu_scan_call_hits_the_pinned_gap` pins the exact opcode),
  the payload turns any `AmlBadOpcode` from GPE exec into
  `FERRINUX-PANIC-MODEL: gpe-exec-gap`. Boot-unreachable (the
  matrix re-proves it); the leg lands with the hotplug era.
- D-9 GPE-context region access fail-loud (`gpe-exec-region`):
  no boot-reachable GPE method on this firmware touches an
  OperationRegion (`_E01` empty; `_E02` hits D-8 at its first
  term), so a speculative generic accessor would be untested
  kernel logic — explicit detection instead.
- Fixed-event handler BODIES (`acpi_button_event`,
  `acpi_rtc_event_interrupt`) remain the open D-2 leg
  (`sci-fixed-dispatch` fail-loud): they need the button/rtc
  driver eras (input subsystem routing, `rtc_update_irq`),
  sequenced as a separate unit.

### Verification
- `acpi-acpica`: 34 cells (gpe_cells 11: +
  `gpe_dispatch_edge_sequence`, `gpe_dispatch_not_modeled_leg`;
  `gpe_detect_active_legs` rewritten to the FULL LEVEL dispatch
  ledger — DISABLE RMW, EXEC, clear-after, CONDITIONAL_ENABLE).
- `acpi-parse`: `tests/f13d_gpe_exec.rs` (3): `_E01` Ok under
  the GPE posture; `_E02` → pinned `AmlBadOpcode(0x5b23)`;
  CSCN 0-arg/Serialized signature pin.
- Payload: workspace 1015 host cells, clippy exactly the 8
  baseline sites, boot gates `gpe-signal`/`gpe-endstate` intact,
  golden L120 ("ACPI: Enabled 2 GPEs in block 00 to 3F")
  byte-exact; spot boots 2048/4096 RAN-TO-END; matrix `f13d1`
  (image sha256 d66d8b1ec85155905f32646723d8a2e392c64d9a31c67645b9c6ab9aa514e4be).
