# F.7b-live-2 design note — the setup_IO_APIC irq_domain legs (pinned v7.3.9)

Derived 2026-12-19 from the pinned tree; complements
docs/inventory/08 (F.7b-live-2 deferral entry). Scope: land the REAL
ioapic irq_domain machinery at the setup_IO_APIC position, retiring
the F.7b corpus-pinned reserve model and the F.7c
`f7c_bind_timer_chip` CHIP-slice stand-in, and re-anchor the
vector-matrix boot gates to the true call chain.

> **EXPERIMENT RESOLVED (2026-12-19, same day).** The pre-experiment
> draft of this note carried three wrong assumptions: (a) "5 MP_INT
> entries"; (b) `init_IO_APIC_traps` firing `make_8259A_irq` for the
> vectorless legacy irqs; (c) `io_apic_irqs = 0xFFFF0000`. An
> instrumented-reference boot settled the chain — see
> `docs/evidence/f7b-live2-era2-experiment-20261219/README.md`. The
> sections below now record the EXPERIMENT-PROVEN chain; the frozen-C
> oracle corpus + the re-anchored matrix cells encode it.

Goal: replace the F.7b corpus-pinned reserve model + the F.7c CHIP-slice
stand-in with the REAL ioapic irq_domain machinery at the exact
setup_IO_APIC position (io_apic.c:2272-2295):

    io_apic_irqs = nr_legacy_irqs() ? ~PIC_IRQS : ~0UL;   # :2279
    apic_pr_verbose("ENABLING IO-APIC IRQs\n");            # silent
    for_each_ioapic: BUG_ON(mp_irqdomain_create(ioapic));  # :2282-2283
    x86_init.mpparse.setup_ioapic_ids();                   # :2286
    sync_Arb_IDs();                                        # :2288
    setup_IO_APIC_irqs();                                  # :2289
    init_IO_APIC_traps();                                  # :2290
    if (nr_legacy_irqs()) check_timer();                   # :2291-2292
    ioapic_initialized = 1;                                # :2294

## Leg-by-leg (golden q35 family — experiment-verified FEXPR log)

1. io_apic_irqs mask (:2279): `PIC_IRQS = 1UL << PIC_CASCADE_IR = 0x4`
   (io_apic.c:2209) ⇒ mask = `~0x4` = 0xFFFFFFFFFFFFFFFB (ALL bits set
   except bit 2; the earlier "0xFFFF0000" note was wrong).
   FEXPR `setupIOA irqs=0xfffffffffffffffb`. Feeds the
   `IO_APIC_IRQ(x)` gate (io_apic.h:125: `x>=16 || ((1<<x)&io_apic_irqs)`)
   — TRUE for every ISA bit except the cascade. Feeds
   `make_8259A_irq`'s clear leg (never reached on golden, see 6).
2. mp_irqdomain_create (:2211-2256): cfg->type for ACPI-probed ioapic =
   IOAPIC_DOMAIN_LEGACY. fwnode "IO-APIC" named id with param[0]=
   mpc_ioapic_id; parent = the VECTOR domain (irq_find_matching_
   fwspec(..., DOMAIN_BUS_GENERIC_MSI)); irq_domain_create_hierarchy
   (parent, 0, hwirqs=24, ops=&ioapic_domain_ops, token=ioapic_idx);
   LEGACY/STRICT → ioapic_dynirq_base = max(base, gsi_cfg->gsi_end+1)
   = 24. BUG_ON(fail) = loud sentinel. Rust representation: an
   IoApicDomain object in the apic crate (hwirq→virq map, parent = the
   vector matrix already LIVE at F.7b); the fwnode plumbing collapses
   to the recorded representation deviation (single IOAPIC,
   named-domain identity only).
3. setup_ioapic_ids_from_mpc (:1450-1462): GOLDEN = FIRST-LINE
   `if (acpi_ioapic) return;` — the ACPI probe (F.7b, acpi_ioapic
   true) makes the whole body dead on the golden family. Faithful
   port = evaluate the gate live, body = recorded-unexecuted (its
   ID-fixup/phys_id_present_map legs exist for MPC-table machines).
4. sync_Arb_IDs (apic.c:1232-1248): gate
   `modern_apic() || vendor==AMD`. **Correction (implementation
   era): the earlier "QEMU vLAPIC VER = 0x10 ⇒ gate FALSE ⇒ leg RUNS"
   reading was wrong on both arms.** The live LVR on this family is
   `0x0005_0014` (`GET_APIC_VERSION` = 0x14, so `modern_apic()`
   (:202-213) is TRUE via the version arm) AND the golden CPU is
   qemu64 — AMD family 0xf (golden `smpboot: CPU0: AMD QEMU Virtual
   CPU … (family: 0xf …)`), so `boot_cpu_data.x86_vendor ==
   X86_VENDOR_AMD` independently returns at :1238-1239. The leg is
   DEAD on every golden boot: zero ICR traffic. The crate still
   implements the full first-generation body (bounded
   `apic_wait_icr_idle` + the `APIC_DEST_ALLINC | APIC_INT_LEVELTRIG
   | APIC_DM_INIT` = 0x88500 broadcast, apicdef.h:79/85/96, verified
   against apic.c:1247) with the live `modern=true` returning
   `SkippedModern` — the `sync_arb_ids_live_leg_is_skipped_and_the_
   dead_leg_is_faithful` cell pins both. apic_pr_debug silent.
5. setup_IO_APIC_irqs (:1126-1142): for each ioapic pin 0..maxredtbl:
   idx = find_irq_entry(ioapic, pin, mp_INT); idx<0 → VERBOSE "apic %d
   pin %d not connected" (loglevel-gated; on golden pin0 + pins 16..23
   are the nine not-connected pins); else
   pin_2_irq(idx, ioapic, pin, ioapic?0:IOAPIC_MAP_ALLOC).
   **Platform fact (experiment): the SeaBIOS MP table carries
   FIFTEEN mp_INT entries (the era-2 README's "SIXTEEN" is a prose
   typo, corrected there with a dated note; the raw `sioai` prints
   top out at `pin=15 idx=14`) — isa0→gsi2 (idx0) + identity
   isa1..isa15 → same-numbered pins (table order
   0,5,9,10,11,1,3,4,6,7,8,12,13,14,15; provenance = the five MADT
   INT_SRC_OVRs + the ten `mp_config_acpi_legacy_irqs` identity
   entries, boot.c:1113-1178; confirmed via sioai idx prints).**
   Fifteen pins map (pin1..pin15);
   pin2 uses the isa0 override entry (find_irq_entry first-match; the
   cascade isa2 is never reached — trap snapshot shows irq2 chip=XT-PIC
   cfg=NULL). Chain per pin (FEXPR: `sioai` → `mmpin gsi=N pin=N ->
   irq=N`): pin_2_irq (:1004) → mp_map_pin_to_irq (:952-1001): ISA
   branch → legacy, virq=srcbusirq (cascade -EINVAL leg NEVER fires on
   this platform) → `alloc_isa_irq_from_domain` (:925-950): early-pool
   desc EXISTS but has NO parent_data → ELSE leg:
   `__irq_domain_alloc_irqs(ioapic_domain, virq=isa, 1, node, info|
   X86_IRQ_ALLOC_LEGACY, realloc=true, NULL)`; the generic layer
   (`realloc && irq_base>=0` ⇒ `virq = irq_base`,
   kernel/irq/irqdomain.c `irq_domain_alloc_irqs_locked`) REUSES the
   early-pool desc (no __irq_alloc_descs). Parent FIRST:
   `x86_vector_alloc_irqs` (:547-616: apicd install,
   `lapic_controller` chip, then the X86_IRQ_ALLOC_LEGACY branch
   :599-603 → `vector_configure_legacy` (:520-546)):
   - **pin2/virq0** — `vconf virq=0 vec=30 act=1` (desc0 was
     ACTIVATED pre-setup_IO_APIC by F.7c's `setup_default_timer_irq`):
     PINNED leg — keeps the era-1 pre-assigned 0x30, ZERO matrix ops
     ("Legacy vectors are already assigned when the IOAPIC takes them
     over", :592-597).
   - **the 14 identity virqs** — `vconf act=0`: apicd->vector is
     PRE-SET to 0x30+virq at :526 so the ELSE leg's
     `clear_irq_vector` (:351-377) FREES the era-1 bit
     (`mfree bit=3x` → `irq_matrix_free(cpu0, 0x30+virq)` + the
     `vector_irq[0x30+virq] = VECTOR_SHUTDOWN` slot mark), then
     `assign_irq_vector_policy` (:314-325) → `reserve_irq_vector` →
     `vector_assign_managed_shutdown` (:195-201 via
     `reserve_irq_vector_locked` :217-227: `irq_matrix_reserve` +
     can_reserve/has_reserved + `apic_update_irq_cfg(irqd,
     MANAGED_IRQ_SHUTDOWN_VECTOR, cpumask_first(cpu_online_mask))`)
     — sets ONLY `hw_irq_cfg.vector = 0xEF` / `hw_irq_cfg.dest_apicid`,
     ZERO matrix ops and **NO `vector_irq` slot write** — that write
     lives in `chip_data_update` (:150-193), which this leg does NOT
     run; the pre-implementation "0xEF slot write ×14" note is
     superseded (the era-2 vector_irq end state is 0x30→desc0 from
     the init_IRQ prefill, 0x32→desc2 never cleared/dispatched, the
     fourteen freed legacy slots VECTOR_SHUTDOWN from
     `clear_irq_vector`).
     Then `mp_irqdomain_alloc` (:2857-2913, = the F.7c CHIP slice:
     MpChipData, ioapic_chip bind, add_pin, mp_preconfigure_entry,
     mp_register_handler, legacy_pic->mask(virq), verbose
     Preconfigured) — THIS is where desc0's chip becomes IO-APIC
     (trap snapshot: `post irq=0 chip=IO-APIC vec=48`); per-pin it
     binds chip=IO-APIC vec=0xEF for the fourteen reserves.
   Fold after setup_IO_APIC_irqs (FEXPR `post_sioai` == oracle EV-83
   dump): **total_allocated=1 cpu0 allocated=1 available=200
   global_reserved=14 systembits_inalloc=2 amap[0]=0x0001000000000000**.
6. init_IO_APIC_traps (:1880-1899): TRUE NO-OP on golden. The gate is
   `IO_APIC_IRQ(irq) && cfg && !cfg->vector`; every reserved legacy
   cfg carries `hw_irq_cfg.vector = 0xEF != 0` (FEXPR `traploop
   cfgvec=239` for irq 1..15), irq0 has 0x30, irq2 has no cfg. ZERO
   make_8259A_irq, ZERO lapic_assign_legacy_vector, chips stay
   IO-APIC. (This 0xEF gate is precisely what keeps
   `make_8259A_irq`'s `lapic_assign_legacy_vector(irq,true)` from
   hitting `BUG_ON(!test_and_clear_bit)` in matrix.c over a freed
   legacy vector.) `post_traps == post_sioai` byte-identical.
7. check_timer then ioapic_initialized=1. FEXPR note for the
   post-print legs: immediately AFTER the `..TIMER: vector=0x30` line
   the golden attempts `assign_vector_locked(virq0)` with an empty
   dest mask → `irq_matrix_alloc` returns **-22 (-EINVAL)** with ZERO
   state change (0.211641 vs ..TIMER 0.211446) — the F.7c-era model's
   post-print activate legs must reproduce that real failed attempt,
   not skip it. Identify the exact caller leg when wiring the
   payload's real matrix (F.7c check_timer cycle).

## Vector-domain findings (7.3.9 exact, experiment-confirmed)

- vector_configure_legacy EXISTS at vector.c:520-546: sets
  `apicd->vector = ISA_IRQ_VECTOR(virq)`, `apicd->cpu = 0` FIRST
  (:526-527), then branches on `irqd_is_activated` ("usually the timer
  interrupt (0)" — FEXPR act=1 for virq0, act=0 for the rest).
- x86_vector_alloc_irqs (vector.c:547-616): per-irq apic_chip_data +
  lapic_controller chip install, the X86_IRQ_ALLOC_LEGACY branch at
  :599-603 (`if (!vector_configure_legacy(...)) continue;`).
- mp_irqdomain_alloc FULL body (io_apic.c:2857-2913): EEXIST dedup,
  MpChipData alloc, PARENT alloc FIRST (vector side), hwirq=pin,
  chip = ioapic_chip (parent==x86_vector_domain), add_pin,
  mp_preconfigure_entry, mp_register_handler(virq, is_level) (:844),
  legacy_pic->mask(virq) for virq<16, verbose Preconfigured line.
  The F.7c CHIP slice implemented exactly this slice for pin2;
  F.7b-live-2 runs it for ALL 15 mapped pins.
- alloc_irq_from_domain (io_apic.c:883-910, incl. the
  `!ioapic_initialized || gsi >= nr_legacy_irqs()` leg at :895): only
  RELEVANT for non-mp-INT pins (never mapped during setup_IO_APIC_irqs
  on golden — they're allocated later via mp_register_gsi).
- lapic_update_legacy_vectors (vector.c:754-774): EARLY RETURN while
  nr_ioapics > 0 — confirmed NOT the golden path (zero mass 0x3x
  prints in the era-2 window).
- modern_apic() (apic.c:202-213): AMD family >= 0xf, Hygon, or
  lapic_get_version() >= 0x14. The golden family satisfies TWO arms
  (qemu64 = AMD family 0xf; live LVR version 0x14), so
  `sync_Arb_IDs` is a dead leg there — see the corrected section 4.

## Gate re-anchor — RESOLVED (corpus + cells updated)

The frozen-C oracle corpus (`tools/oracle/irq-matrix/
generate_oracle.py` era-2 block) now replays the 14×(free+reserve)
sequence; run.sh DIFF-PASS 293 lines ×8 with the warn set unchanged.
`rust/kernel/irq/matrix/tests/boot_replay_geometry.rs` and
`semantics.rs` (boot_era + 4 dependent cells) re-anchored to the
dump-point folds {allocated=1, available=200, reserved=14,
systembits=2, amap=0x0001000000000000}. The F7B_MATRIX payload boot
gate must move from the old {15/15/186} figures to these.

## Consequences to reconcile in-design

- f7c_bind_timer_chip stand-in RETIRED: desc0's IO-APIC bind +
  preconfigure + 0x30 pinning all come from the REAL pin2 leg inside
  setup_IO_APIC_irqs (FEXPR snapshot proves the end state).
- ioapic_dynirq_base = 24 state; io_apic_irqs = ~0x4 state; chip
  end-state after setup_IO_APIC: irq0 IO-APIC vec 0x30; irq
  1,3..15 IO-APIC vec 0xEF (reserve, can_reserve); irq2 XT-PIC
  (early-pool, untouched) — NOT i8259A (the traps leg never fires).
- **Correction (implementation era):** NO `vector_irq[cpu0][0xEF]`
  slot writes occur — `vector_assign_managed_shutdown` is
  `apic_update_irq_cfg` only (the slot write is `chip_data_update`'s,
  never reached on these legs; the era-2 FEXPR observed
  `vector_irq[0xEF]` untouched). The vector_irq end state is:
  0x30→desc0 (the init_IRQ prefill, surviving because the pinned
  arm performs no clear), 0x32→desc2 (the cascade's prefill slot,
  never cleared nor dispatched on the ACPI boot), the fourteen freed
  legacy slots VECTOR_SHUTDOWN (from `clear_irq_vector`).
- sync_Arb_IDs REAL INIT ICR broadcast (wait_icr_idle + ICR write):
  needs the ICR MMIO legs (new: apic crate ICR accessors).
- mp_irqdomain_free/remove never runs on golden (no teardown era).
- Era-1 SYSMAP fidelity follow-up (recorded in docs/inventory/08):
  the live reference marks vectors 3/14/20 SYSTEM additionally
  (word0 0x2fffff vs corpus 0x2fbff7 — deltas below alloc_start, zero
  impact on any compared fold); corpus derivation to be widened in a
  corpus-maintenance pass.

## Implementation-era corrections (2026-12-19, this unit landing)

- **Chip timeline (supersedes the F.7c "no_irq_chip through
  request_irq" model)**: `init_ISA_irqs` (irqinit.c:54-74, run by
  `pre_vector_init` BEFORE `native_init_IRQ` and before `time_init`)
  binds `i8259A_chip` (name "XT-PIC") + `handle_level_irq` +
  IRQ_LEVEL to ALL 16 legacy descs. So at `setup_default_timer_irq`'s
  `request_irq(0, …)` desc0 is XT-PIC: `__irq_startup` (chip.c:254-
  272) takes the no-`.irq_startup` branch → `irq_enable` →
  `unmask_irq` → `enable_8259A_irq(0)` — a REAL PIC unmask port
  write (cached 0xffff→0xfffe, master IMR byte 0xfe), then
  `mp_irqdomain_alloc`'s pin2 leg swaps in the IO-APIC chip. The
  payload gates this at `timer-startup-masked` + `pic-unmask-irq0`.
  Fresh descs additionally carry `IRQD_IRQ_MASKED` alongside
  DISABLED (irqdesc.c:131-134) — what makes the unmask branch
  reachable (the `IrqDesc::new` model was corrected accordingly).
- **Flows**: `mp_register_handler` (io_apic.c:858) binds
  `handle_edge_irq` for edge pins and `handle_fasteoi_irq` for the
  LEVEL pins (the four golden 0xd overrides get fasteoi — bound-and-
  unrun in this era; exercised in the irq-core `flow_tests`
  `fasteoi_flow_eoi_tail` cell). The `i8259A_chip` combined
  `.irq_mask_ack` is inexpressible in the `IrqChip` shape and is
  carried as the `has_irq_mask_ack` presence marker: any flow leg
  reaching it returns the loud `FlowOutOfModel::MaskAckCombined`
  (never a silent mask/ack degradation) — the level-flow
  `mask_ack_combined_is_loud` cell pins this.
- `IrqChip` callbacks take the DESC (`fn(&mut IrqDesc<D>)`,
  mirroring upstream's `fn(struct irq_data *)`), retiring the F.7c
  era's chip-data-constant workaround for the PIC legs (which need
  only the irq number).
- The check_timer-post vector activate is the crate's
  `x86_vector_activate_pinned` (the FEXPR pair: empty-mask attempt
  with the DISCARDED -EINVAL at :473 + the `assign_vector_locked`
  early-return) replacing the old "slot install at check_timer"
  model; `ioapic_initialized = 1` (io_apic.c:2294) lands AFTER
  check_timer in the payload.
