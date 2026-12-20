# F.15b — `acpi_boot_init` era (golden L59-L68 cluster)

Derives the golden block between the NUMA lines and CPU topo:
`PM-Timer IO Port` / `LAPIC_NMI` / `IOAPIC[0]` / `INT_SRC_OVR`×5 /
`Using ACPI (MADT)` / `HPET id`. Builds DIRECTLY on F.15a: every
leg reads the INSTALLED descriptors (acpi_table_parse/
acpi_table_parse_madt resolve through acpi_get_table — the
`acpi_find_table` descriptor migration from F.15a already
provides the table lookup).

## 1. The pinned chain (call graph + print producers)

- `early_acpi_boot_init` (setup.c:1198; boot.c:1608):
  `acpi_table_init_complete` (state-only), acpi_table_parse(SBFT)
  (fixture: NO SBFT → silent -ENODEV leg), acpi_blacklisted
  (DMI-era D-15-1 family, fixture no-match),
  `early_acpi_process_madt` (boot.c:1256): `acpi_parse_madt`
  (boot.c:130: lapic_address u32@+4 + flags@+8, silent) +
  `early_acpi_parse_madt_lapic_addr_ovr` (none in fixture) +
  `register_lapic_address` (STATE ONLY — F.7a already lives at
  0xfee00000; the F.15b leg must assert consistency, not remap),
  `acpi_reduced_hw_init` (fixture full-HW ⇒ no-op, gated by the
  pinned fadt model's reduced_hardware==false).
- NUMA lines (already modeled, mb9) bracket the position.
- `acpi_boot_init` (setup.c:1241; boot.c:1643) in C order:
  1. `dmi_check_system(acpi_dmi_table_late)` — D-15-1 family.
  2. acpi_table_parse(SBFT) again (silent, absent fixture).
  3. acpi_table_parse(FADT, `acpi_parse_fadt`) (boot.c:~960-1023):
     i8042/cmos-rtc/vga boot_flags legs are PR_DEBUG +
     `x86_platform.legacy.*` state (F.11c/F.14a consumers already
     pin the fixture values — cross-check, don't re-derive);
     the PM-Timer leg (boot.c:1000-1020): rev >= FADT2_REVISION_ID
     (3) ⇒ Xpti.space_id MUST be ACPI_ADR_SPACE_SYSTEM_IO
     (else `return 0` — no print, no pmtmr), pmtmr_ioport =
     Xpti.address or legacy pm_timer_block if X zero; if nonzero
     `pr_info("PM-Timer IO Port: %#x\n", pmt)` ⇒ L59 (fixture
     0x608, space_id=SystemIO per F.13 forensics).
     STATE: `pmtmr_ioport` — feeds the clocksource acpi_pm era
     (the payload's later `clocksource: acpi_pm:` line must be
     re-earned from THIS static when that era migrates).
  4. `acpi_process_madt` (boot.c:1371): acpi_parse_madt (same as
     early, idempotent) then
     `acpi_parse_madt_lapic_entries` (boot.c:1057): SAPIC scan 0
     (fixture), acpi_check_lapic + LAPIC/X2APIC enumeration
     (printers are **pr_debug — silent**; the golden has NO
     `LAPIC (acpi_id[...]` lines), X2APIC_NMI 0,
     `acpi_parse_lapic_nmi` ⇒ printer `LAPIC_NMI (acpi_id[0x%02x]
     %s %s lint[0x%x])` (tables.c:112-122; fixture entry acpi_id
     0xff dfl dfl lint 1 ⇒ L60) ⇒ L60.
     then `acpi_parse_madt_ioapic_entries` (boot.c:1185): the
     IO_APIC entries → `acpi_parse_ioapic` (boot.c:467):
     BAD_MADT_ENTRY gate, printer pr_debug silent,
     `mp_register_ioapic` ⇒ the L61 line `IOAPIC[0]: apic_id 0,
     version 32, address 0xfec00000, GSI 0-23` (io_apic.c).
     PINNED FACT: the payload's F.7b `f7b_ioapic_probe()` is
     deliberately STATE-ONLY today (main.rs ~22450 comment: "the
     golden L65-era IOAPIC[0] window is not yet payload-covered";
     the line is ABSENT from every current boot) — F.15b hosts
     the covering era: the probe's real `acpi_parse_ioapic` leg
     (MADT subtable walk) drives `mp_register_ioapic` at the
     golden position and owns the print (keeping the existing
     live gsi_top consumers fed unchanged).
     Then INTERRUPT_OVERRIDE entries
     → `acpi_parse_int_src_ovr` (boot.c:525) → printer
     `INT_SRC_OVR (bus %d bus_irq %d global_irq %d %s %s)`
     (tables.c:84-91; polarity table {"dfl","high","res","low"},
     trigger {"dfl","edge","res","level"}) ⇒ L62-66 (fixture: irq0
     gsi2 dfl dfl; 5/9/10/11 high level); then the synthetic-SCI
     leg: fixture HAS the gsi-9 override ⇒
     `acpi_sci_override_gsi` set ⇒ `acpi_sci_ioapic_setup` NOT
     called (assert never-taken); `mp_config_acpi_legacy_irqs`
     (silent mp_save_irq identity entries); NMI_SOURCE entries
     (fixture: none — printer `NMI_SRC` never fires).
     then `acpi_set_irq_model_ioapic` + `smp_found_config` state;
     tail: `acpi_lapic && acpi_ioapic` ⇒
     `pr_info("Using ACPI (MADT) for SMP configuration information")`
     (boot.c:1340) ⇒ L67.
  5. acpi_table_parse(HPET, `acpi_parse_hpet`) (boot.c:897):
     space_id==Memory gate, hpet_address/hpet_blockid state, the
     broken-BIOS legs (0x0 / 0xfed0000000000000) never-taken
     (fixture 0xfed00000), `pr_info("HPET id: %#x base: %#lx")`
     ⇒ L68. **The payload's CURRENT output of this line lives at
     the WRONG position** (main.rs ~11948, post-clocksource-
     switch); F.15b MOVES it to this era (the hpet-era block keeps
     its L260-262 trio).
  6. BGRT (CONFIG unset — absent), `pci_acpi_init` hook install
     (state, F.9 consumers already model the _OSC era), SPCR
     (fixture: no SPCR table — absent leg).

## 2. Fixture facts (probe-pinned via F.15a descriptors)

MADT @0x7FFE2330 len 0x90; subtables in byte order yield exactly:
1× IO_APIC (id 0, addr 0xfec00000, gsi_base 0), 5×
INTERRUPT_OVERRIDE, 4× LOCAL_APIC (enabled, ids 0-3), 1×
LAPIC_NMI (0xff, flags 0, lint 1), + NMI_SOURCE 0 — the F.15a
g1 desc-order gate already pins the MADT descriptor; the
subtable walk is the new coverage.

## 3. Model placement

- Subtable walker + printers = `drivers/acpi/acpica/src/`
  **`tdescriptor`-style new module `tdparser`? NO** — the
  `acpi_table_parse_madt` + `acpi_table_print_madt_entry` mirror
  belongs in the SAME tables.c-mirroring module family: extend
  `tbtables.rs`? The parse legs are x86 (boot.c) — walker goes to
  `drivers/acpi/acpi-parse` (it already owns `tables::walk_root`
  and the MADT structs) as `parse_madt`-style entries with the
  BAD_MADT_ENTRY gates + the EXACT printers.
- Payload: `f15b_acpi_boot_init(zp)` era between the mb9 NUMA
  prints and the zone cluster; consumes F15 descriptors; wires
  `pmtmr_ioport`/`hpet_address`/`hpet_blockid`/`acpi_lapic`/
  `acpi_ioapic` statics; moves the HPET-id print; gates: FADT
  PM-timer leg consistency vs the F.13 fadt capture, MADT
  subtable census endstate (counts + gsi_base + lapic ids vs the
  mb33 topology pins), override table (5 entries, flags decode),
  LAPIC_NMI lint, hpet base/id vs the mb29 hpet facts, Using-ACPI
  state (acpi_lapic && acpi_ioapic from REAL leg results).

## 4. Integration debts recorded (design-time, honest)

- `acpi_parse_lapic` → `generic_processor_info`: the payload's
  CPU enumeration currently lives in the mb33 smpbringup model
  (result-level pins). F.15b's LAPIC legs validate + count; FULL
  migration of processor registration (topology state ownership)
  onto this era is a follow-on unit (same pattern as the F.15a
  consumer migration).
- `mp_irqs`/`mp_save_irq` (the legacy identity mappings +
  override mp_irq entries): F.7b's model owns the IOAPIC pin
  state; wiring the mp_irq TABLE entries here must not duplicate
  the RTE state — decide at implementation (reuse vs extend).
- `hpet_res` resource-tree insertion stays with the hpet
  late-era block (L260 trio already re-earned there).
- DMI late/early blacklists: D-15-1 family (fixture no-match).
- `register_lapic_address` (early): assert-equals the F.7a live
  LAPIC base, never remap.

## 5. Implementation record (2026-12-20)

- Placement: `f15b_acpi_boot_init(zp)` REPLACED `f7b_ioapic_probe`
  (same body, restructured) and is called between
  `mb9_numa_fallback_prints` and `mb9_zone_model` — the exact golden
  bracket (Faking → L59-L68 → refined-jiffies: C's
  register_refined_jiffies :1283 runs after acpi_boot_init :1241 and
  the zone cluster runs after setup_arch).
- PINNED FIXTURE FACT (MADT census probe, evidence
  `madt-census-probe.log`): subtables byte-order
  4×LAPIC(8B) @44, IOAPIC(12B) @76, 5×OVERRIDE(10B) @88-137,
  LAPIC_NMI(6B) @138, mlen 144. FIRST-ATTEMPT MISTAKE caught by the
  probe: MADT type numbers — the `enum acpi_madt_type`
  (actbl2.h:1276-1286) is NMI_SOURCE=**3**, LOCAL_APIC_NMI=**4**,
  LOCAL_APIC_OVERRIDE=**5**, LOCAL_SAPIC=**7**, LOCAL_X2APIC=**9**,
  LOCAL_X2APIC_NMI=10 (NOT the guessed 3/7/11/16). Fixture
  LAPIC_NMI entry is type 4 — the silent-drop of a guessed type-3
  pass emitted NO line and NO panic (a lesson for all future
  table-walk units: always pin the enum, and prefer a census probe
  over inference).
- The era runs 9 type-filtered `f15b_madt_pass` passes (C pass
  structure = print order); the F.7b golden endstate gates
  (ioapic-golden tuple, 15-entry mp_irq expect table, isa_gsi
  state) are carried UNCHANGED, plus the NEW state gates:
  lapic-census (exactly ids {0,1,2,3} enabled), pmt-select
  (raw C-select == F.13 model == 0x608), int-src-ovr bits
  {0,5,9,10,11}, sci-gsi 9 == FADT.sci_interrupt, lapic-base
  0xFEE00000 + PCAT_COMPAT, HPET table/seq/base/id.
- SCI arm modeled FAITHFULLY including the compat rewrite
  (trigger 0→3, polarity 0→3, boot.c:499-503) which the old
  f7b comment glossed ("both arms end in mp_override_legacy_irq")
  — same net irqflag 0xd on the fixture, but the rewrite is now
  real. `acpi_penalize_sci_irq` recorded as pci/link-era debt
  (F.9 _OSC/PnP consumers already pin its observable effects).
- Sentinel family `FERRINUX-PANIC-MODEL: f15b <what> out of model`
  covers: cmdline refusals at the FIRST consumer point (acpi=,
  noacpi, noapic, nolapic, acpi_noirq, acpi_skip_timer_override,
  acpi_sci= — the later mb36f-era gate remains as backstop),
  lapic-base/pcat/sapic/x2apic/x2apic-nmi/lapic-census,
  pmt-space/select, synthetic-sci, timer0-quirk, hpet
  space/zero/bogus/absent, extra-table (BOOT/BGRT/SPCR),
  bogus-subtable, using-acpi arms, sci-zero, nmi/lapic dup.
- The `INT_SRC_OVR unexpected reserved flags` pr_info is MODELED
  (never fires on the fixture family — flags ⊆ 0xf asserted
  implicitly by the print).
- HPET print MOVED from the post-clocksource-switch replay
  (boot.c-era position = golden L68) — boot shows the line
  EXACTLY ONCE (verified), and the hpet-era trio stays.
- Verified: spot f15b-spot{4096,2048} zero sentinels, the 10-line
  cluster window BYTE-EXACT vs reference-m4096 L59-L68 /
  reference-defconfig (`windows/` pairs, diff empty); image
  sha ladder in `docs/evidence/f15b-acpi-boot-init/`;
  workspace 1028/0; payload clippy exactly the 8 baseline sites;
  fmt clean; matrix f15b2 **20/20** (two sanctioned flag2048
  pit-class retries) on the recorded image `5e2dcf64…`.
- `NODE_DATA(0) allocated` (golden between Faking and PM-Timer)
  remains the recorded gap family — the cluster is checked as a
  10-line window, not a position-adjacent full-line diff.
- VERIFICATION-CONTRACT MIGRATION (matrix f15b1 caught this):
  `tools/tests/check_rcu_window.py` section [10] (the M-B.41-F HPET
  cluster window) used the replacement-side anchor
  `ACPI: HPET id:` — an anchor that existed ONLY because the print
  sat at the misplaced post-clocksource replay position. With the
  print moved upstream-correct, the terminator fell BEFORE the
  window start (`FAIL [10] anchors: golden [246]/[249],
  replacement [210]/[48]`) — the historical check was silently
  coupled to the misplacement. The contract was MIGRATED, not
  weakened: BOTH sides now use the identical inclusive window
  `hpet: 3 channels …` → `clocksource: Switched to clocksource
  tsc-early` (the golden's own terminator line, compared
  byte-exact); [10] passes "all 4 hpet-window messages
  byte-identical", and [11] (position-independent HPET-id content
  check) passes unchanged. The superseded launch lives at
  `/tmp/opencode/matrix-f15b1-intermediate` (one legit boot
  `flag-256`, re-verified rc=0 with the migrated checker); the
  clean all-new-checker run is `f15b2`.
